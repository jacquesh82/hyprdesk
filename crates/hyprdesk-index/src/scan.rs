//! Parcours des volumes : un parcours parallèle par racine.
//!
//! Chaque racine configurée (home, volumes montés — clés USB, partitions
//! Windows NTFS…) est un volume : on ne traverse pas les frontières de
//! montage (`same_file_system`), les squashfs de snap et autres boucles
//! restent dehors. Le moteur est `ignore::WalkParallel` (celui de
//! ripgrep/fd) : multithreadé, respecte `.gitignore`/`.ignore`, et les
//! exclusions par nom (`.git`, `node_modules`, `target`…) sont posées en
//! filtre d'entrée pour ne pas descendre du tout.
//!
//! Le scan complet du démon parcourt chaque volume par tranches
//! ([`scan_tranches`], MLG-551) : des tours de sous-arbres peu profonds,
//! les dossiers plus profonds rejoignant une frontière. Entre deux tours,
//! la frontière dit exactement ce qui reste : un scan interrompu reprend de
//! là ([`crate::reprise`]).

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ignore::{DirEntry, WalkBuilder, WalkState};
use regex::RegexSet;

use crate::IndexConfig;
use crate::index::{EntryMeta, KIND_DIR, KIND_FILE, KIND_LINK};

/// Filtres d'indexation appliqués pendant le parcours et à la veille :
/// noms exclus (composants exacts), expressions régulières sur le chemin
/// complet, sous-arbres exclus par chemin, extensions écartées et taille
/// maximale (fichiers seulement).
#[derive(Debug, Clone, Default)]
pub struct Filtres {
    pub excludes: std::collections::HashSet<String>,
    pub regexes: RegexSet,
    pub ext_excl: std::collections::HashSet<String>,
    /// Catégories exclues (codes, fichiers seulement).
    pub cat_excl: std::collections::HashSet<u8>,
    /// Octets (0 : illimité).
    pub max_size: u64,
    /// Sous-arbres exclus par chemin absolu : le dossier du snapshot, dont
    /// l'écriture ne doit ni s'indexer ni réveiller la veille.
    pub chemins_exclus: Vec<PathBuf>,
    /// Profil de consommation (`index.resources`) : fils et rythme des
    /// parcours (scan et pose de la veille).
    pub ressources: crate::Ressources,
}

impl Filtres {
    /// Filtres d'un démon : réglages de l'utilisateur compilés une fois,
    /// plus le dossier du snapshot (`$XDG_CACHE_HOME` peut sortir de
    /// `~/.cache`, exclu par nom, et retomber dans une racine surveillée).
    pub fn depuis_config(config: &IndexConfig) -> Self {
        Self {
            excludes: config.excludes().into_iter().collect(),
            regexes: compile_regexes(&config.exclude_regex),
            ext_excl: config
                .exclude_ext
                .iter()
                .map(|x| x.trim().trim_start_matches('.').to_lowercase())
                .filter(|x| !x.is_empty())
                .collect(),
            max_size: config.max_size.saturating_mul(1024 * 1024),
            cat_excl: config
                .exclude_cat
                .iter()
                .filter_map(|n| crate::index::categorie_code(n))
                .collect(),
            chemins_exclus: vec![crate::store::snapshot_dir()],
            ressources: config.ressources,
        }
    }

    /// Même jugement que le parcours, pour un chemin arrivé par la veille.
    /// Le parcours ne descend pas dans un dossier écarté : chaque composant
    /// entre la racine et `p` passe donc au filtre de nom et de regex (un
    /// ancêtre écarté écarte tout son sous-arbre). Extension et catégorie
    /// ne jugent que le dernier composant, et seulement si c'est un fichier
    /// (`est_fichier` : `None` pour un chemin disparu, nature inconnue).
    /// Hors de `racine` : écarté.
    pub fn ecarte_chemin(&self, racine: &Path, p: &Path, est_fichier: Option<bool>) -> bool {
        if self.chemins_exclus.iter().any(|x| p.starts_with(x)) {
            return true;
        }
        let Ok(rel) = p.strip_prefix(racine) else {
            return true;
        };
        let mut courant = racine.to_path_buf();
        for c in rel.components() {
            let Component::Normal(nom) = c else {
                return true; // « .. » ou autre bizarrerie : pas pour nous
            };
            courant.push(nom);
            if exclu(nom, &self.excludes) || self.regex_ecarte(&courant) {
                return true;
            }
        }
        if est_fichier == Some(true)
            && let Some(nom) = p.file_name().and_then(|n| n.to_str())
        {
            return self.ext_ou_cat_ecartee(nom);
        }
        false
    }

    /// Empreinte de ce qui décide du contenu de l'index (exclusions,
    /// taille max, sous-arbres exclus) : un point de reprise pris avec
    /// d'autres filtres n'est pas repris (MLG-551). Le profil de
    /// ressources n'en fait pas partie.
    pub fn empreinte(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        fn trie<T: Ord + Clone>(s: &std::collections::HashSet<T>) -> Vec<T> {
            let mut v: Vec<T> = s.iter().cloned().collect();
            v.sort();
            v
        }
        let mut h = std::hash::DefaultHasher::new();
        trie(&self.excludes).hash(&mut h);
        self.regexes.patterns().hash(&mut h);
        trie(&self.ext_excl).hash(&mut h);
        trie(&self.cat_excl).hash(&mut h);
        self.max_size.hash(&mut h);
        self.chemins_exclus.hash(&mut h);
        h.finish()
    }

    /// Fichier au-delà de la taille maximale (non indexé).
    pub fn trop_gros(&self, kind: u8, taille: u64) -> bool {
        self.max_size > 0 && kind == KIND_FILE && taille > self.max_size
    }

    fn regex_ecarte(&self, p: &Path) -> bool {
        !self.regexes.is_empty() && self.regexes.is_match(p.to_string_lossy().as_ref())
    }

    /// Extension ou catégorie exclue, jugée sur le nom d'un fichier.
    fn ext_ou_cat_ecartee(&self, nom: &str) -> bool {
        if !self.ext_excl.is_empty()
            && Path::new(nom)
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| self.ext_excl.contains(&x.to_lowercase()))
        {
            return true;
        }
        // catégorie déduite du nom au vol
        !self.cat_excl.is_empty() && self.cat_excl.contains(&super::index::categorie_de(nom))
    }
}

/// Parcours d'un sous-arbre avec les options et le filtre d'entrée du scan
/// (cachés inclus, `.gitignore` respecté, pas de traversée de montage ni de
/// lien). `dossiers_seuls` : ne livre que les dossiers (pose des watches de
/// la veille), sans stat des fichiers.
pub fn parcours(root: &Path, filtres: Arc<Filtres>, dossiers_seuls: bool) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    options(&mut builder).filter_entry(move |e: &DirEntry| {
        if e.depth() == 0 {
            return true;
        }
        if dossiers_seuls && !e.file_type().is_some_and(|t| t.is_dir()) {
            return false;
        }
        // parcours de la veille : magasins de paquets et profils
        // d'applications indexés mais pas veillés
        if dossiers_seuls && e.file_name().to_str().is_some_and(crate::watch::non_veille) {
            return false;
        }
        !ecarte(e, &filtres)
    });
    builder
}

/// Options communes des parcours : fichiers cachés inclus (tout ce qui
/// n'est pas exclu sert la recherche ; les caches massifs sont dans la
/// liste d'exclusions), `.gitignore` et `.ignore` respectés, y compris
/// ceux des dossiers parents de la racine, ni montage traversé ni lien
/// suivi.
fn options(builder: &mut WalkBuilder) -> &mut WalkBuilder {
    builder
        .hidden(false)
        .git_ignore(true)
        .ignore(true)
        .parents(true)
        .same_file_system(true)
        .follow_links(false)
}

/// Profondeur d'une tranche : un parcours par tranches descend d'autant
/// sous chaque dossier de la frontière ; les dossiers plus profonds
/// deviennent des tranches à leur tour (MLG-551).
pub const PROFONDEUR_TRANCHE: usize = 2;
/// Tranches parcourues ensemble (un tour) : le parcours parallèle les
/// prend comme autant de racines ; la frontière n'est cohérente qu'entre
/// deux tours.
const TRANCHES_PAR_TOUR: usize = 64;

/// Ce qui reste à parcourir d'un volume : des dossiers dont tout le
/// sous-arbre reste à voir (MLG-551). Pile : le dernier ajouté passe
/// d'abord, la frontière reste courte (parcours en profondeur).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frontiere {
    pub a_faire: Vec<PathBuf>,
}

impl Frontiere {
    /// Tout un volume à parcourir.
    pub fn depuis(racine: &Path) -> Self {
        Self {
            a_faire: vec![racine.to_path_buf()],
        }
    }
}

/// Fin d'un parcours par tranches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinParcours {
    /// Frontière vide : tout le volume a été vu.
    Fini,
    /// Arrêt demandé : la frontière dit ce qui reste (les tranches du tour
    /// interrompu y sont remises, à revoir en entier).
    Interrompu,
}

/// Conduite d'un parcours par tranches ([`scan_tranches`]).
pub struct Pilote<'a> {
    /// Arrête le tour en cours au plus vite.
    pub interrompre: &'a AtomicBool,
    /// Appelé après chaque tour complet avec la frontière : tout ce qu'elle
    /// ne contient plus est dans le puits, c'est un point de reprise.
    pub apres_tour: &'a mut dyn FnMut(&Frontiere),
}

/// Parcourt ce qui reste d'un volume (`frontiere`), par tours de
/// tranches, et livre ses entrées au `puits` comme [`scan_volume`] ; le
/// `pilote` l'interrompt et reçoit les points de reprise (MLG-551).
///
/// Mêmes entrées qu'un parcours d'une traite : chaque tranche relit les
/// `.gitignore` de ses parents, ne sort pas du système de fichiers de
/// `racine`, et le dossier d'une tranche est livré par sa propre tranche.
pub fn scan_tranches(
    racine: &Path,
    frontiere: &mut Frontiere,
    filtres: &Filtres,
    vol: u8,
    progress: Option<Arc<AtomicUsize>>,
    puits: &(dyn Fn(Lot) + Sync),
    pilote: Pilote<'_>,
) -> (ScanStats, FinParcours) {
    let Pilote {
        interrompre,
        apres_tour,
    } = pilote;
    use std::os::unix::fs::MetadataExt;
    let scanned = AtomicUsize::new(0);
    let retenues = AtomicUsize::new(0);
    let errors = AtomicUsize::new(0);
    let filtres = Arc::new(filtres.clone());
    let appareil = std::fs::metadata(racine).ok().map(|m| m.dev());
    let stats = |fin| {
        (
            ScanStats {
                scanned: scanned.load(Ordering::Relaxed),
                retenues: retenues.load(Ordering::Relaxed),
                errors: errors.load(Ordering::Relaxed),
            },
            fin,
        )
    };
    while !frontiere.a_faire.is_empty() {
        if interrompre.load(Ordering::Relaxed) {
            return stats(FinParcours::Interrompu);
        }
        let reste = frontiere.a_faire.len().saturating_sub(TRANCHES_PAR_TOUR);
        let tour = frontiere.a_faire.split_off(reste);
        let nouvelles = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
        let mut builder = WalkBuilder::new(&tour[0]);
        for t in &tour[1..] {
            builder.add(t);
        }
        let (f, n) = (filtres.clone(), nouvelles.clone());
        options(&mut builder).filter_entry(move |e: &DirEntry| {
            if e.depth() == 0 {
                return true;
            }
            if ecarte(e, &f) {
                return false;
            }
            if e.depth() >= PROFONDEUR_TRANCHE && e.file_type().is_some_and(|t| t.is_dir()) {
                // un point de montage reste livré sans être parcouru, comme
                // dans un parcours d'une traite (`same_file_system`)
                let meme_fs = match (appareil, e.metadata()) {
                    (Some(a), Ok(m)) => m.dev() == a,
                    _ => true,
                };
                if !meme_fs {
                    return true;
                }
                // tranche suivante : livrée par son propre parcours
                n.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(e.path().to_path_buf());
                return false;
            }
            true
        });
        builder
            .threads(filtres.ressources.fils_ici())
            .build_parallel()
            .run(|| {
                let (scanned, retenues, errors) = (&scanned, &retenues, &errors);
                let prog = progress.clone();
                let filtres = filtres.clone();
                let mut rythme = crate::ressources::Rythme::new(filtres.ressources);
                let mut collecte = Collecte {
                    lot: Lot::neuf(),
                    puits,
                };
                Box::new(move |res: Result<DirEntry, ignore::Error>| {
                    if interrompre.load(Ordering::Relaxed) {
                        return WalkState::Quit;
                    }
                    match res {
                        Ok(e) => {
                            rythme.tic();
                            scanned.fetch_add(1, Ordering::Relaxed);
                            if let Some(p) = &prog {
                                p.fetch_add(1, Ordering::Relaxed);
                            }
                            if let Some(meta) = vers_meta(&e, vol, &filtres) {
                                collecte.pousser(&e.path().to_string_lossy(), meta);
                                retenues.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Err(_) => {
                            errors.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    WalkState::Continue
                })
            });
        if interrompre.load(Ordering::Relaxed) {
            // tour inachevé : ses tranches seront revues en entier (pousser
            // une entrée déjà là ne fait que la mettre à jour)
            frontiere.a_faire.extend(tour);
            return stats(FinParcours::Interrompu);
        }
        let nouvelles = std::mem::take(&mut *nouvelles.lock().unwrap_or_else(|e| e.into_inner()));
        frontiere.a_faire.extend(nouvelles);
        apres_tour(frontiere);
    }
    stats(FinParcours::Fini)
}

/// Compile les motifs utilisateur ; une regex invalide est signalée puis
/// écartée (elle ne bloque jamais tout l'index).
pub fn compile_regexes(motifs: &[String]) -> RegexSet {
    let mut valides = Vec::new();
    for m in motifs {
        if m.trim().is_empty() {
            continue;
        }
        match regex::Regex::new(m) {
            Ok(_) => valides.push(m.clone()),
            Err(e) => tracing::warn!(
                "{}",
                crate::tr!(
                    "exclusion ignorée, expression régulière invalide : {m} ({e})",
                    m = m,
                    e = e
                )
            ),
        }
    }
    RegexSet::new(valides).unwrap_or_else(|_| RegexSet::empty())
}

/// Bilan d'un parcours de volume.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ScanStats {
    /// Entrées vues (fichiers, dossiers, liens).
    pub scanned: usize,
    /// Entrées retenues pour l'index (les fichiers trop gros sont vus, pas
    /// retenus).
    pub retenues: usize,
    /// Entrées illisibles (permissions, E/S) : comptées, jamais fatales.
    pub errors: usize,
}

/// Entrées d'un parcours, rangées serré : chemins concaténés et
/// métadonnées côte à côte (MLG-498). Une `String` par entrée coûtait
/// 1,6 M petites allocations sur un gros home, faites dans les arènes des
/// fils du parcours et libérées par un autre : la fragmentation qui
/// gardait le démon au-dessus du Go. Un lot tient [`Lot::CAPACITE`] octets
/// de chemins, réservés d'un coup : il ne se réalloue jamais.
#[derive(Debug, Default)]
pub struct Lot {
    blob: Vec<u8>,
    debuts: Vec<u32>,
    metas: Vec<EntryMeta>,
}

impl Lot {
    /// Octets de chemins par lot (~9 000 entrées sur un home).
    pub const CAPACITE: usize = 1 << 20;

    fn neuf() -> Self {
        Self {
            blob: Vec::with_capacity(Self::CAPACITE),
            ..Default::default()
        }
    }

    /// Ajoute une entrée.
    pub fn pousser(&mut self, path: &str, meta: EntryMeta) {
        self.debuts.push(self.blob.len() as u32);
        self.blob.extend_from_slice(path.as_bytes());
        self.metas.push(meta);
    }

    /// Le chemin `path` ne tient plus dans la réserve du lot.
    fn plein_pour(&self, path: &str) -> bool {
        !self.metas.is_empty() && self.blob.len() + path.len() > self.blob.capacity()
    }

    /// Nombre d'entrées.
    pub fn len(&self) -> usize {
        self.metas.len()
    }

    /// Aucune entrée.
    pub fn is_empty(&self) -> bool {
        self.metas.is_empty()
    }

    /// Octets de chemins.
    pub fn octets(&self) -> usize {
        self.blob.len()
    }

    /// Les entrées, dans l'ordre d'ajout.
    pub fn iter(&self) -> impl Iterator<Item = (&str, EntryMeta)> + '_ {
        (0..self.metas.len()).map(move |i| {
            let s = self.debuts[i] as usize;
            let e = self
                .debuts
                .get(i + 1)
                .map_or(self.blob.len(), |&e| e as usize);
            // poussé depuis un &str, découpé à ses bornes : toujours UTF-8
            (
                std::str::from_utf8(&self.blob[s..e]).unwrap_or_default(),
                self.metas[i],
            )
        })
    }
}

/// Lot en cours d'un fil du parcours : livré au puits quand il est plein,
/// et à la fin du fil (le parcours lâche le visiteur de chaque fil avant de
/// rendre la main).
struct Collecte<'a> {
    lot: Lot,
    puits: &'a (dyn Fn(Lot) + Sync),
}

impl Collecte<'_> {
    fn pousser(&mut self, path: &str, meta: EntryMeta) {
        if self.lot.plein_pour(path) {
            (self.puits)(std::mem::replace(&mut self.lot, Lot::neuf()));
        }
        self.lot.pousser(path, meta);
    }
}

impl Drop for Collecte<'_> {
    fn drop(&mut self) {
        if !self.lot.is_empty() {
            (self.puits)(std::mem::take(&mut self.lot));
        }
    }
}

/// Parcourt un volume et livre ses entrées au `puits` par [`Lot`]s, toutes
/// estampillées du volume `vol`. Le puits est appelé depuis les fils du
/// parcours, à mesure (le démon y applique chaque lot à l'index vivant,
/// sans tenir tout le volume en mémoire). `progress`, s'il existe, compte
/// les entrées vues (barre d'état du démon pendant le scan initial).
pub fn scan_volume(
    root: &Path,
    filtres: &Filtres,
    vol: u8,
    progress: Option<Arc<AtomicUsize>>,
    puits: &(dyn Fn(Lot) + Sync),
) -> ScanStats {
    let scanned = AtomicUsize::new(0);
    let retenues = AtomicUsize::new(0);
    let errors = AtomicUsize::new(0);
    let filtres = Arc::new(filtres.clone());

    parcours(root, filtres.clone(), false)
        .threads(filtres.ressources.fils_ici())
        .build_parallel()
        .run(|| {
            // état par fil : son lot et son rythme ; compteurs communs
            let (scanned, retenues, errors) = (&scanned, &retenues, &errors);
            let prog = progress.clone();
            let filtres = filtres.clone();
            let mut rythme = crate::ressources::Rythme::new(filtres.ressources);
            let mut collecte = Collecte {
                lot: Lot::neuf(),
                puits,
            };
            Box::new(move |res: Result<DirEntry, ignore::Error>| match res {
                Ok(e) => {
                    rythme.tic();
                    scanned.fetch_add(1, Ordering::Relaxed);
                    if let Some(p) = &prog {
                        p.fetch_add(1, Ordering::Relaxed);
                    }
                    if let Some(meta) = vers_meta(&e, vol, &filtres) {
                        collecte.pousser(&e.path().to_string_lossy(), meta);
                        retenues.fetch_add(1, Ordering::Relaxed);
                    }
                    WalkState::Continue
                }
                Err(_) => {
                    errors.fetch_add(1, Ordering::Relaxed);
                    WalkState::Continue
                }
            })
        });

    ScanStats {
        scanned: scanned.into_inner(),
        retenues: retenues.into_inner(),
        errors: errors.into_inner(),
    }
}

/// [`scan_volume`] qui garde les lots : premier scan (l'index est construit
/// d'un coup, [`crate::index::Index::depuis_lots`]) et sous-arbres apparus.
pub fn scan_lots(
    root: &Path,
    filtres: &Filtres,
    vol: u8,
    progress: Option<Arc<AtomicUsize>>,
) -> (Vec<Lot>, ScanStats) {
    let lots = Mutex::new(Vec::new());
    let stats = scan_volume(root, filtres, vol, progress, &|l| {
        lots.lock().unwrap_or_else(|e| e.into_inner()).push(l);
    });
    (lots.into_inner().unwrap_or_else(|e| e.into_inner()), stats)
}

/// DirEntry → méta de l'entrée indexée (None : rien d'utile à retenir, ou
/// fichier trop gros pour la limite de taille).
fn vers_meta(e: &DirEntry, vol: u8, filtres: &Filtres) -> Option<EntryMeta> {
    let ft = e.file_type()?;
    let meta = e.metadata().ok()?;
    let kind = if ft.is_dir() {
        KIND_DIR
    } else if ft.is_symlink() {
        KIND_LINK
    } else {
        KIND_FILE
    };
    if filtres.trop_gros(kind, meta.len()) {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Some(EntryMeta {
        kind,
        size: meta.len(),
        mtime,
        vol,
    })
}

/// L'entrée est-elle écartée ? Par nom de composant (exclusion exacte),
/// par regex sur le chemin complet, par sous-arbre exclu, ou — fichiers
/// seulement — par extension ou catégorie exclue.
fn ecarte(e: &DirEntry, filtres: &Filtres) -> bool {
    if exclu(e.file_name(), &filtres.excludes) || filtres.regex_ecarte(e.path()) {
        return true;
    }
    if filtres.chemins_exclus.iter().any(|x| e.path() == x) {
        return true; // le parcours n'y descend pas : l'égalité suffit
    }
    e.file_type().is_some_and(|t| t.is_file())
        && e.file_name()
            .to_str()
            .is_some_and(|n| filtres.ext_ou_cat_ecartee(n))
}

/// Le nom d'entrée est-il exclu ? (composant exact, insensible à la casse)
fn exclu(nom: &std::ffi::OsStr, excl: &HashSet<String>) -> bool {
    nom.to_str()
        .map(|n| excl.contains(&n.to_lowercase()))
        .unwrap_or(false)
}

/// Type de système de fichiers d'un point de montage, via
/// `/proc/self/mounts` (le plus précis : `fuseblk` pour ntfs-3g, `ntfs3`
/// pour le pilote noyau, `exfat`…) avec repli sur `statfs`.
pub fn fs_type(root: &Path) -> String {
    fstype_de_mounts(root)
        .or_else(|| fstype_de_statfs(root))
        .unwrap_or_else(|| "autre".to_string())
}

/// Cherche dans `/proc/self/mounts` le point de montage le plus long qui
/// contient `root`, et renvoie son type.
fn fstype_de_mounts(root: &Path) -> Option<String> {
    let contenu = std::fs::read_to_string("/proc/self/mounts").ok()?;
    let cible = root.to_string_lossy();
    let mut meilleur: Option<(usize, String)> = None;
    for ligne in contenu.lines() {
        let mut champs = ligne.split_whitespace();
        let (Some(_dev), Some(mp), Some(fs)) = (champs.next(), champs.next(), champs.next()) else {
            continue;
        };
        let mp = deechapper(mp);
        if (cible == mp || cible.starts_with(&format!("{mp}/")))
            && meilleur
                .as_ref()
                .map(|(l, _)| mp.len() > *l)
                .unwrap_or(true)
        {
            meilleur = Some((mp.len(), fs.to_string()));
        }
    }
    meilleur.map(|(_, fs)| fs)
}

/// `\040` (espace), `\011`, `\012`, `\134` — encodage de /proc/mounts.
fn deechapper(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

/// Repli : magie `statfs` pour les types courants.
fn fstype_de_statfs(root: &Path) -> Option<String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(root.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some(
        match st.f_type {
            0xef53 => "ext4", // EXT2/3/4 partagent la magie
            0x9123683e => "btrfs",
            0x58465342 => "xfs",
            0x5346544e => "ntfs", // pilote noyau ntfs3
            0x4d44 => "vfat",
            0x2011bab => "exfat",
            0x65735546 => "fuse", // ntfs-3g, sshfs… (précisé par /proc/mounts)
            0x6969 => "nfs",
            0xff534d42 => "cifs",
            0x958458f2 => "tmpfs",
            _ => "autre",
        }
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chemins_de(lots: &[Lot]) -> HashSet<String> {
        lots.iter()
            .flat_map(|l| l.iter().map(|(p, _)| p.to_string()))
            .collect()
    }

    #[test]
    fn lot_serre_sans_reallocation() {
        let meta = EntryMeta {
            kind: KIND_FILE,
            size: 1,
            mtime: 2,
            vol: 3,
        };
        let livres = Mutex::new(Vec::new());
        let puits = |l: Lot| livres.lock().unwrap().push(l);
        {
            let mut c = Collecte {
                lot: Lot::neuf(),
                puits: &puits,
            };
            // un chemin de 100 Kio : dix tiennent dans un lot, pas onze
            let long = "é".repeat(50 * 1024);
            for _ in 0..11 {
                c.pousser(&long, meta);
            }
            c.pousser("/court", meta);
        }
        let livres = livres.into_inner().unwrap();
        assert_eq!(livres.iter().map(Lot::len).collect::<Vec<_>>(), [10, 2]);
        assert!(livres.iter().all(|l| l.blob.capacity() == Lot::CAPACITE));
        let (p, m) = livres[1].iter().last().unwrap();
        assert_eq!((p, m), ("/court", meta));
        assert_eq!(
            livres[0].iter().next().unwrap().0.chars().count(),
            50 * 1024
        );
    }

    /// MLG-551 : le parcours par tranches livre les mêmes entrées qu'un
    /// parcours d'une traite, `.gitignore` d'un parent de tranche compris,
    /// et un parcours interrompu puis repris aussi.
    #[test]
    fn tranches_comme_d_une_traite_et_reprise() {
        let base = std::env::temp_dir().join(format!("hyprdesk-tranches-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let profond = base.join("a/b/c/d/e/f/g/h/i");
        std::fs::create_dir_all(&profond).unwrap();
        std::fs::write(profond.join("tout-au-fond.txt"), b"x").unwrap();
        for d in ["a", "a/b/c/d", "a/b/c/d/e/f", "x/y/z/w/v"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
            std::fs::write(base.join(d).join("f.txt"), b"x").unwrap();
        }
        // dépôt git : son .gitignore vaut sous une tranche profonde
        std::fs::create_dir_all(base.join(".git")).unwrap();
        std::fs::write(base.join(".gitignore"), b"cache/\n").unwrap();
        let cache = base.join("a/b/c/d/e/cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("jete.bin"), b"x").unwrap();
        std::fs::create_dir_all(base.join("node_modules/p/q/r/s/t")).unwrap();

        let filtres = Filtres {
            excludes: crate::DEFAULT_EXCLUDES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        };
        let (lots, _) = scan_lots(&base, &filtres, 0, None);
        let attendu = chemins_de(&lots);
        assert!(attendu.contains(&profond.join("tout-au-fond.txt").display().to_string()));
        assert!(!attendu.iter().any(|p| p.contains("/cache")), "{attendu:?}");
        assert!(!attendu.iter().any(|p| p.contains("node_modules")));

        let vus = Mutex::new(HashSet::new());
        let puits = |l: Lot| {
            vus.lock()
                .unwrap()
                .extend(l.iter().map(|(p, _)| p.to_string()))
        };
        // d'une traite, par tranches
        let mut fr = Frontiere::depuis(&base);
        let non = AtomicBool::new(false);
        let mut tours = 0;
        let (_, fin) = scan_tranches(
            &base,
            &mut fr,
            &filtres,
            0,
            None,
            &puits,
            Pilote {
                interrompre: &non,
                apres_tour: &mut |_| tours += 1,
            },
        );
        assert_eq!(fin, FinParcours::Fini);
        assert!(tours >= 2, "{tours} tours");
        assert_eq!(*vus.lock().unwrap(), attendu);

        // interrompu après le premier tour, puis repris
        vus.lock().unwrap().clear();
        let mut fr = Frontiere::depuis(&base);
        let stop = AtomicBool::new(false);
        let (_, fin) = scan_tranches(
            &base,
            &mut fr,
            &filtres,
            0,
            None,
            &puits,
            Pilote {
                interrompre: &stop,
                apres_tour: &mut |_| stop.store(true, Ordering::SeqCst),
            },
        );
        assert_eq!(fin, FinParcours::Interrompu);
        assert!(!fr.a_faire.is_empty());
        assert!(vus.lock().unwrap().len() < attendu.len());
        let (_, fin) = scan_tranches(
            &base,
            &mut fr,
            &filtres,
            0,
            None,
            &puits,
            Pilote {
                interrompre: &non,
                apres_tour: &mut |_| {},
            },
        );
        assert_eq!(fin, FinParcours::Fini);
        assert_eq!(*vus.lock().unwrap(), attendu);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn dechappement_des_monts() {
        assert_eq!(deechapper("/mnt/un\\040deux"), "/mnt/un deux");
        assert_eq!(deechapper("/a\\134b"), "/a\\b");
    }

    #[test]
    fn type_de_fs_non_vide() {
        // /tmp est monté d'une façon ou d'une autre sur toute distribution
        assert!(!fs_type(Path::new("/tmp")).is_empty());
    }

    #[test]
    fn parcours_d_un_petit_arbre() {
        let base = std::env::temp_dir().join(format!("hyprdesk-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let docs = base.join("docs");
        std::fs::create_dir_all(&docs).expect("mkdir");
        std::fs::write(docs.join("a.txt"), b"hello").expect("write");
        std::fs::write(base.join(".fichier_cache"), b"x").expect("write");
        std::fs::create_dir_all(base.join("node_modules")).expect("mkdir");
        std::fs::write(base.join("node_modules").join("gros.js"), b"x").expect("write");

        let filtres = Filtres {
            excludes: crate::DEFAULT_EXCLUDES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        };
        let (lots, stats) = scan_lots(&base, &filtres, 0, None);

        let chemins = chemins_de(&lots);
        assert!(chemins.contains(&base.to_string_lossy().to_string()));
        assert!(chemins.contains(&docs.to_string_lossy().to_string()));
        assert!(chemins.contains(&docs.join("a.txt").to_string_lossy().to_string()));
        // fichiers cachés inclus, exclusions évitées
        assert!(chemins.contains(&base.join(".fichier_cache").to_string_lossy().to_string()));
        assert!(!chemins.iter().any(|p| p.contains("node_modules")));
        assert!(stats.scanned >= 4);
        assert_eq!(stats.retenues, chemins.len());
        assert_eq!(stats.errors, 0);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn filtres_regex_extensions_et_taille() {
        let base = std::env::temp_dir().join(format!("hyprdesk-filtres-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("mkdir");
        std::fs::write(base.join("garde.txt"), b"x").expect("write");
        std::fs::write(base.join("vieux.bak"), b"x").expect("write");
        std::fs::write(base.join("disque.iso"), b"x").expect("write");
        std::fs::write(base.join("gros.bin"), vec![0u8; 64]).expect("write");

        let filtres = Filtres {
            regexes: compile_regexes(&["\\.bak$".to_string()]),
            ext_excl: ["iso".to_string()].into_iter().collect(),
            max_size: 16,
            ..Default::default()
        };
        let (lots, _) = scan_lots(&base, &filtres, 0, None);
        let chemins = chemins_de(&lots);

        assert!(chemins.contains(&base.join("garde.txt").to_string_lossy().to_string()));
        // regex sur le chemin complet
        assert!(!chemins.iter().any(|p| p.ends_with("vieux.bak")));
        // extension exclue (fichiers seulement)
        assert!(!chemins.iter().any(|p| p.ends_with("disque.iso")));
        // trop gros : non indexé
        assert!(!chemins.iter().any(|p| p.ends_with("gros.bin")));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn filtre_de_chemin_comme_le_parcours() {
        let filtres = Filtres {
            excludes: crate::DEFAULT_EXCLUDES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            regexes: compile_regexes(&["/build$".to_string()]),
            ext_excl: ["iso".to_string()].into_iter().collect(),
            chemins_exclus: vec![PathBuf::from("/home/u/.local/cache/hyprdesk/index")],
            ..Default::default()
        };
        let r = Path::new("/home/u");
        let ecarte = |p: &str, f: Option<bool>| filtres.ecarte_chemin(r, Path::new(p), f);
        // ancêtre exclu par nom : tout le sous-arbre
        assert!(ecarte("/home/u/projet/.git/objects/ab/cd", Some(true)));
        assert!(ecarte("/home/u/projet/target/debug/deps", None));
        assert!(ecarte("/home/u/projet/target", None));
        // ancêtre écarté par regex (le fichier seul ne correspond pas)
        assert!(ecarte("/home/u/projet/build/sortie.o", Some(true)));
        // extension : fichiers seulement
        assert!(ecarte("/home/u/disque.iso", Some(true)));
        assert!(!ecarte("/home/u/dossier.iso", Some(false)));
        // sous-arbre exclu par chemin (snapshot)
        assert!(ecarte(
            "/home/u/.local/cache/hyprdesk/index/snapshot.tmp",
            Some(true)
        ));
        assert!(!ecarte("/home/u/.local/cache/autre", Some(true)));
        // hors racine
        assert!(ecarte("/ailleurs/a.txt", Some(true)));
        // admis
        assert!(!ecarte("/home/u/projet/src/main.rs", Some(true)));
        assert!(!ecarte("/home/u", None));
    }

    #[test]
    fn filtres_du_demon_excluent_le_snapshot() {
        let f = Filtres::depuis_config(&IndexConfig {
            roots: vec![],
            ..Default::default()
        });
        let dir = crate::store::snapshot_dir();
        assert!(f.chemins_exclus.contains(&dir));
        assert!(f.ecarte_chemin(Path::new("/"), &dir.join("snapshot.tmp"), Some(true)));
        assert!(f.excludes.contains(".git"));
    }

    #[test]
    fn parcours_exclut_le_dossier_du_snapshot() {
        let base = std::env::temp_dir().join(format!("hyprdesk-snapexcl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let snap = base.join("cache").join("hyprdesk").join("index");
        std::fs::create_dir_all(&snap).expect("mkdir");
        std::fs::write(snap.join("snapshot.bin"), b"x").expect("write");
        std::fs::write(base.join("garde.txt"), b"x").expect("write");
        let filtres = Filtres {
            chemins_exclus: vec![snap.clone()],
            ..Default::default()
        };
        let (lots, _) = scan_lots(&base, &filtres, 0, None);
        let chemins = chemins_de(&lots);
        assert!(chemins.contains(&base.join("garde.txt").to_string_lossy().to_string()));
        assert!(!chemins.iter().any(|p| p.contains("snapshot")));
        assert!(!chemins.contains(&snap.to_string_lossy().to_string()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn regex_invalide_ecartee_sans_bloquer() {
        let set = compile_regexes(&["([(".to_string(), "ok".to_string()]);
        assert!(set.is_match("c'est ok"));
        assert_eq!(set.len(), 1);
        assert_eq!(compile_regexes(&["  ".to_string()]).len(), 0);
    }
}
