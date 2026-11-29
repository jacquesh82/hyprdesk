//! Occupation d'un dossier (MLG-417) : ce qu'il contient, par catégorie de
//! fichiers et par sous-dossier, en taille et en nombre ; gardé dans un cache
//! daté que le Coup d'œil, le dialogue de fichiers et les gestionnaires de
//! fichiers partagent (`hyprdesk dirstats`).
//!
//! Le parcours est fait ici, en Rust, plutôt que par `du` : `du -s` ne donne
//! que des totaux par dossier, sans catégories, et `du -a` une ligne par
//! fichier à relire, pour le même coût d'appels système (mesures au plan
//! MLG-417). Comme `du -x`, il ne quitte pas le système de fichiers de la
//! racine ; comme `du`, il compte une fois les liens durs ; il ne suit aucun
//! lien symbolique. Il est borné en entrées, en temps et en profondeur, et
//! s'abandonne dès que `garder` répond non.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Catégorie d'un fichier, d'après son extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Images,
    Videos,
    Audio,
    Documents,
    Code,
    Archives,
    Other,
}

/// Toutes les catégories, dans l'ordre du graphique et de la légende.
pub const CATEGORIES: [Category; 7] = [
    Category::Images,
    Category::Videos,
    Category::Audio,
    Category::Documents,
    Category::Code,
    Category::Archives,
    Category::Other,
];

impl Category {
    /// Nom affiché (à traduire par `crate::i18n::tr`).
    pub fn label(self) -> &'static str {
        match self {
            Category::Images => "Images",
            Category::Videos => "Vidéos",
            Category::Audio => "Sons",
            Category::Documents => "Documents",
            Category::Code => "Code",
            Category::Archives => "Archives",
            Category::Other => "Autres",
        }
    }

    fn index(self) -> usize {
        CATEGORIES.iter().position(|c| *c == self).unwrap_or(6)
    }
}

/// Au-delà, un `.ts` est une vidéo (flux MPEG-TS) et non du TypeScript.
const TS_VIDEO: u64 = 1 << 20;

/// La catégorie d'un nom de fichier de `size` octets : les extensions de
/// l'index de fichiers (celles des filtres du dialogue, MLG-414), puis les
/// familles de code du Coup d'œil ; les programmes de l'index vont dans
/// Autres.
pub fn category_of(name: &OsStr, size: u64) -> Category {
    use crate::categories as ix;
    let b = name.as_bytes();
    let Some(dot) = b.iter().rposition(|&c| c == b'.').filter(|&i| i > 0) else {
        return Category::Other;
    };
    let raw = &b[dot + 1..];
    if raw.is_empty() || raw.len() > 12 {
        return Category::Other;
    }
    let mut buf = [0u8; 12];
    for (d, s) in buf.iter_mut().zip(raw) {
        *d = s.to_ascii_lowercase();
    }
    let Ok(ext) = std::str::from_utf8(&buf[..raw.len()]) else {
        return Category::Other;
    };
    if ext == "ts" {
        return if size >= TS_VIDEO {
            Category::Videos
        } else {
            Category::Code
        };
    }
    match ix::EXTENSIONS
        .iter()
        .find(|(_, e)| e.contains(&ext))
        .map(|(c, _)| *c)
    {
        Some(ix::CAT_IMAGES) => Category::Images,
        Some(ix::CAT_VIDEOS) => Category::Videos,
        Some(ix::CAT_AUDIO) => Category::Audio,
        Some(ix::CAT_DOCUMENTS) => Category::Documents,
        Some(ix::CAT_ARCHIVES) => Category::Archives,
        Some(_) => Category::Other,
        None if crate::quicklook::is_code_ext(ext) => Category::Code,
        None => Category::Other,
    }
}

/// Bornes d'un parcours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Entrées lues au plus (fichiers, dossiers, liens).
    pub entries: u64,
    /// Durée au plus.
    pub time: Duration,
    /// Niveaux de dossiers sous la racine au plus.
    pub depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 10_000_000,
            time: Duration::from_secs(60),
            depth: 64,
        }
    }
}

/// Ce qui a arrêté un parcours avant la fin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stop {
    /// Plus d'entrées que [`Limits::entries`].
    Entries,
    /// Plus long que [`Limits::time`].
    Time,
}

/// Taille et nombre de fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Tally {
    pub size: u64,
    pub files: u64,
}

impl Tally {
    fn add(&mut self, size: u64) {
        self.size += size;
        self.files += 1;
    }
}

/// Une catégorie et ce qu'elle pèse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub category: Category,
    #[serde(flatten)]
    pub tally: Tally,
}

/// Un sous-dossier direct de la racine, tout son contenu compris.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Child {
    pub name: String,
    #[serde(flatten)]
    pub tally: Tally,
}

/// Les sous-dossiers directs gardés au plus ; le reste est agrégé.
pub const MAX_CHILDREN: usize = 64;

/// L'occupation d'un dossier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    /// Chemin de la racine.
    pub root: String,
    /// Date du calcul, en secondes Unix.
    pub computed: i64,
    /// Durée du calcul, en millisecondes.
    pub took_ms: u64,
    /// Date de modification de la racine au moment du calcul.
    pub root_mtime: i64,
    /// Fichiers, sous-dossiers compris (un lien dur compte une fois).
    pub files: u64,
    /// Dossiers sous la racine.
    pub dirs: u64,
    /// Taille apparente cumulée des fichiers.
    pub size: u64,
    /// Place occupée sur le disque (blocs).
    pub disk: u64,
    /// Une part par catégorie, dans l'ordre de [`CATEGORIES`].
    pub categories: Vec<Share>,
    /// Les plus gros sous-dossiers directs, du plus gros au plus petit.
    pub children: Vec<Child>,
    /// Les sous-dossiers directs au-delà de [`MAX_CHILDREN`] : leur nombre
    /// et ce qu'ils pèsent ensemble.
    pub other_children: Option<(u64, Tally)>,
    /// Les fichiers posés directement dans la racine.
    pub loose: Tally,
    /// Parcours arrêté avant la fin.
    pub stop: Option<Stop>,
    /// Dossiers non parcourus, trop profonds.
    pub too_deep: u64,
    /// Dossiers d'un autre système de fichiers, non parcourus.
    pub other_fs: u64,
    /// Entrées ou dossiers illisibles.
    pub unreadable: u64,
    /// Liens symboliques, jamais suivis.
    pub links: u64,
}

impl Stats {
    /// Tout a été compté : sinon les chiffres sont des minimums.
    pub fn complete(&self) -> bool {
        self.stop.is_none() && self.too_deep == 0 && self.unreadable == 0
    }

    /// La part d'une catégorie.
    pub fn share(&self, c: Category) -> Tally {
        self.categories
            .iter()
            .find(|s| s.category == c)
            .map(|s| s.tally)
            .unwrap_or_default()
    }
}

/// Secondes Unix de maintenant.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Parcourt `root` dans les bornes `lim`. `None` : ce n'est pas un dossier
/// lisible, ou le parcours a été abandonné (`garder` a répondu non, vérifié
/// toutes les 256 entrées).
pub fn scan(root: &Path, lim: &Limits, garder: &dyn Fn() -> bool) -> Option<Stats> {
    scan_arbre(root, lim, garder, 0).map(|(st, _)| st)
}

/// Un dossier et ses sous-dossiers, chacun avec tout ce qu'il contient :
/// l'arbre des graphiques d'occupation (anneaux, carte). Ce qui n'est pas
/// dans `enfants` (fichiers posés là, sous-dossiers trop petits) est la
/// différence entre `size` et la somme des enfants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arbre {
    pub name: String,
    /// Taille apparente cumulée.
    pub size: u64,
    /// Sous-dossiers gardés, du plus gros au plus petit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enfants: Vec<Arbre>,
}

impl Arbre {
    /// Ce qui n'est pas dans les enfants gardés.
    pub fn reste(&self) -> u64 {
        self.size
            .saturating_sub(self.enfants.iter().map(|e| e.size).sum())
    }
}

/// Un sous-dossier plus petit que cette part de la racine (1/n) n'est pas
/// gardé dans l'arbre : il ne se verrait pas.
pub const ARBRE_PART_MIN: u64 = 2000;

/// Sous-dossiers gardés au plus par dossier de l'arbre.
pub const ARBRE_ENFANTS_MAX: usize = 48;

/// Comme [`scan`], et l'arbre des sous-dossiers sur `profondeur` niveaux
/// (aucun à 0), élagué ([`ARBRE_PART_MIN`], [`ARBRE_ENFANTS_MAX`]). Un
/// seul parcours pour les deux.
pub fn scan_arbre(
    root: &Path,
    lim: &Limits,
    garder: &dyn Fn() -> bool,
    profondeur: u32,
) -> Option<(Stats, Option<Arbre>)> {
    let start = Instant::now();
    let meta = std::fs::metadata(root).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let dev = meta.dev();
    let mut st = Stats {
        root: root.to_string_lossy().into_owned(),
        computed: now(),
        took_ms: 0,
        root_mtime: meta.mtime(),
        files: 0,
        dirs: 0,
        size: 0,
        disk: 0,
        categories: CATEGORIES
            .iter()
            .map(|&category| Share {
                category,
                tally: Tally::default(),
            })
            .collect(),
        children: Vec::new(),
        other_children: None,
        loose: Tally::default(),
        stop: None,
        too_deep: 0,
        other_fs: 0,
        unreadable: 0,
        links: 0,
    };
    let mut children: Vec<Child> = Vec::new();
    let mut seen: HashSet<(u64, u64)> = HashSet::new();
    // Dossier à lire, sa profondeur, et le sous-dossier direct qu'il compte.
    let mut stack: Vec<(PathBuf, u32, Option<usize>, usize)> =
        vec![(root.to_path_buf(), 0, None, 0)];
    // Nœuds de l'arbre (nom, parent, taille des fichiers posés là) : un
    // parent est toujours rangé avant ses enfants.
    let mut nœuds: Vec<(String, usize, u64)> = vec![(String::new(), 0, 0)];
    let mut n = 0u64;
    let tick = |n: &mut u64, st: &mut Stats| -> Result<(), bool> {
        *n += 1;
        if *n > lim.entries {
            st.stop = Some(Stop::Entries);
            return Err(true);
        }
        if n.is_multiple_of(256) {
            if !garder() {
                return Err(false);
            }
            if start.elapsed() > lim.time {
                st.stop = Some(Stop::Time);
                return Err(true);
            }
        }
        Ok(())
    };
    'walk: while let Some((dir, depth, child, nœud)) = stack.pop() {
        match tick(&mut n, &mut st) {
            Ok(()) => {}
            Err(true) => break 'walk,
            Err(false) => return None,
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            st.unreadable += 1;
            continue;
        };
        for e in rd {
            match tick(&mut n, &mut st) {
                Ok(()) => {}
                Err(true) => break 'walk,
                Err(false) => return None,
            }
            let Ok(e) = e else {
                st.unreadable += 1;
                continue;
            };
            let Ok(t) = e.file_type() else {
                st.unreadable += 1;
                continue;
            };
            if t.is_symlink() {
                st.links += 1;
                continue;
            }
            if t.is_dir() {
                // `DirEntry::metadata` ne suit pas les liens.
                let Ok(m) = e.metadata() else {
                    st.unreadable += 1;
                    continue;
                };
                if m.dev() != dev {
                    st.other_fs += 1;
                    continue;
                }
                st.dirs += 1;
                let idx = child.unwrap_or_else(|| {
                    children.push(Child {
                        name: e.file_name().to_string_lossy().into_owned(),
                        tally: Tally::default(),
                    });
                    children.len() - 1
                });
                if depth + 1 > lim.depth {
                    st.too_deep += 1;
                    continue;
                }
                let sous = if depth < profondeur {
                    nœuds.push((e.file_name().to_string_lossy().into_owned(), nœud, 0));
                    nœuds.len() - 1
                } else {
                    nœud
                };
                stack.push((e.path(), depth + 1, Some(idx), sous));
            } else if t.is_file() {
                let Ok(m) = e.metadata() else {
                    st.unreadable += 1;
                    continue;
                };
                if m.nlink() > 1 && !seen.insert((m.dev(), m.ino())) {
                    continue;
                }
                let len = m.len();
                st.files += 1;
                st.size += len;
                st.disk += m.blocks() * 512;
                nœuds[nœud].2 += len;
                st.categories[category_of(&e.file_name(), len).index()]
                    .tally
                    .add(len);
                match child {
                    Some(i) => children[i].tally.add(len),
                    None => st.loose.add(len),
                }
            }
            // Tubes, sockets, périphériques : rien à peser.
        }
    }
    children.sort_by(|a, b| b.tally.size.cmp(&a.tally.size).then(a.name.cmp(&b.name)));
    if children.len() > MAX_CHILDREN {
        let rest = children.split_off(MAX_CHILDREN);
        let mut t = Tally::default();
        for c in &rest {
            t.size += c.tally.size;
            t.files += c.tally.files;
        }
        st.other_children = Some((rest.len() as u64, t));
    }
    st.children = children;
    st.took_ms = start.elapsed().as_millis() as u64;
    let arbre = (profondeur > 0).then(|| arbre_de(&nœuds, &st.root));
    Some((st, arbre))
}

/// L'arbre élagué des nœuds d'un parcours.
fn arbre_de(nœuds: &[(String, usize, u64)], root: &str) -> Arbre {
    let mut tailles: Vec<u64> = nœuds.iter().map(|n| n.2).collect();
    let mut enfants: Vec<Vec<usize>> = vec![Vec::new(); nœuds.len()];
    for i in (1..nœuds.len()).rev() {
        let p = nœuds[i].1;
        tailles[p] += tailles[i];
        enfants[p].push(i);
    }
    let seuil = (tailles[0] / ARBRE_PART_MIN).max(1);
    fn bâtir(
        i: usize,
        name: String,
        nœuds: &[(String, usize, u64)],
        tailles: &[u64],
        enfants: &[Vec<usize>],
        seuil: u64,
    ) -> Arbre {
        let mut e: Vec<usize> = enfants[i]
            .iter()
            .copied()
            .filter(|&j| tailles[j] >= seuil)
            .collect();
        e.sort_by(|&a, &b| {
            tailles[b]
                .cmp(&tailles[a])
                .then(nœuds[a].0.cmp(&nœuds[b].0))
        });
        e.truncate(ARBRE_ENFANTS_MAX);
        Arbre {
            name,
            size: tailles[i],
            enfants: e
                .into_iter()
                .map(|j| bâtir(j, nœuds[j].0.clone(), nœuds, tailles, enfants, seuil))
                .collect(),
        }
    }
    bâtir(0, root.to_string(), nœuds, &tailles, &enfants, seuil)
}

// Cache daté : un fichier JSON par dossier, sous `$XDG_CACHE_HOME`.

/// Révision du format : la changer écarte les anciens fichiers.
pub const CACHE_REV: u32 = 1;

/// Fichiers de cache gardés au plus : les plus anciens sont retirés.
pub const CACHE_MAX: usize = 512;

/// Au-delà, un calcul est périmé.
pub const MAX_AGE: i64 = 24 * 3600;

#[derive(Serialize, Deserialize)]
struct CacheFile {
    rev: u32,
    stats: Stats,
}

/// Dossier du cache.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
        })
        .join("hyprdesk/dirstats")
}

/// Empreinte FNV-1a d'un chemin : stable d'une version à l'autre, pour que
/// d'autres programmes retrouvent le fichier.
pub fn fnv1a(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Fichier de cache du dossier `root`.
pub fn cache_file(dir: &Path, root: &Path) -> PathBuf {
    dir.join(format!("{:016x}.json", fnv1a(root.as_os_str().as_bytes())))
}

/// Le calcul gardé pour `root`, s'il est du format en cours et bien le sien.
pub fn read_cache(dir: &Path, root: &Path) -> Option<Stats> {
    let s = std::fs::read(cache_file(dir, root)).ok()?;
    let f: CacheFile = serde_json::from_slice(&s).ok()?;
    (f.rev == CACHE_REV && Path::new(&f.stats.root) == root).then_some(f.stats)
}

/// Garde un calcul (écrit à côté puis renommé : jamais de fichier à moitié
/// écrit), puis retire les plus anciens au-delà de [`CACHE_MAX`].
pub fn write_cache(dir: &Path, st: &Stats) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = cache_file(dir, Path::new(&st.root));
    let tmp = path.with_extension(format!("json.{}", std::process::id()));
    let body = serde_json::to_vec(&CacheFile {
        rev: CACHE_REV,
        stats: st.clone(),
    })
    .map_err(io::Error::other)?;
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &path)?;
    prune(dir, CACHE_MAX);
    Ok(())
}

/// Ne garde que les `keep` fichiers de cache les plus récents.
pub fn prune(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.drain(keep..) {
        let _ = std::fs::remove_file(p);
    }
}

/// Pourquoi un calcul gardé est à refaire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stale {
    /// Plus vieux que [`MAX_AGE`].
    Old,
    /// Daté dans le futur (horloge reculée).
    Future,
    /// La racine a changé depuis (un élément direct ajouté ou retiré).
    Changed,
}

/// Le calcul `st` est-il encore bon à `now`, la racine ayant aujourd'hui la
/// date de modification `root_mtime` (`None` : inconnue) ?
pub fn staleness(st: &Stats, now: i64, root_mtime: Option<i64>) -> Option<Stale> {
    if st.computed > now + 60 {
        Some(Stale::Future)
    } else if now - st.computed > MAX_AGE {
        Some(Stale::Old)
    } else if root_mtime.is_some_and(|m| m != st.root_mtime) {
        Some(Stale::Changed)
    } else {
        None
    }
}

/// D'où vient un calcul rendu par [`get`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Lu du cache, encore bon.
    Cache,
    /// Calculé à l'instant.
    Scan,
}

/// L'occupation de `root` : celle du cache si elle est encore bonne et que
/// `refresh` n'est pas demandé, sinon un parcours, gardé ensuite (même
/// arrêté par une borne : le refaire buterait sur la même). `None` : pas un
/// dossier, ou parcours abandonné.
pub fn get(
    dir: &Path,
    root: &Path,
    refresh: bool,
    lim: &Limits,
    garder: &dyn Fn() -> bool,
) -> Option<(Stats, Source)> {
    if !refresh && let Some(st) = read_cache(dir, root) {
        let mtime = std::fs::metadata(root).ok().map(|m| m.mtime());
        if staleness(&st, now(), mtime).is_none() {
            return Some((st, Source::Cache));
        }
    }
    let st = scan(root, lim, garder)?;
    if let Err(e) = write_cache(dir, &st) {
        tracing::warn!("occupation : cache non écrit : {e}");
    }
    Some((st, Source::Scan))
}

// Textes : l'âge du calcul, et l'équivalent texte du graphique.

/// L'âge d'un calcul : « calculé à l'instant », « calculé il y a 3 h »…
pub fn age(now: i64, computed: i64) -> String {
    let s = (now - computed).max(0);
    if s < 60 {
        crate::tr!("calculé à l'instant").to_string()
    } else if s < 3600 {
        crate::tr!("calculé il y a {n} min", n = s / 60)
    } else if s < 86_400 {
        crate::tr!("calculé il y a {n} h", n = s / 3600)
    } else {
        crate::tr!("calculé il y a {n} j", n = s / 86_400)
    }
}

/// Une taille courte : « 1,2 Go ».
pub fn short_size(n: u64) -> String {
    let units = ["octets", "Ko", "Mo", "Go", "To"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} {}", crate::i18n::tr("octets"))
    } else {
        format!(
            "{} {}",
            format!("{v:.1}").replace('.', crate::i18n::tr(",")),
            crate::i18n::tr(units[u])
        )
    }
}

/// « 1 fichier », « 12 fichiers ».
pub fn files_label(n: u64) -> String {
    if n == 1 {
        crate::tr!("1 fichier").to_string()
    } else {
        crate::tr!("{n} fichiers", n = n)
    }
}

/// Part de `part` dans `total`, en pour cent arrondi (« < 1 % » à part).
pub fn percent(part: u64, total: u64) -> String {
    if total == 0 || part == 0 {
        return "0 %".into();
    }
    let p = part as f64 * 100.0 / total as f64;
    if p < 1.0 {
        "< 1 %".into()
    } else {
        format!("{} %", p.round() as u64)
    }
}

/// Le total : « 1 234 fichiers · 5,6 Go », « au moins … » s'il manque
/// quelque chose au compte.
pub fn total_line(st: &Stats) -> String {
    if st.complete() {
        crate::tr!(
            "{files} · {size}",
            files = files_label(st.files),
            size = short_size(st.size)
        )
    } else {
        crate::tr!(
            "au moins {files} · {size}",
            files = files_label(st.files),
            size = short_size(st.size)
        )
    }
}

/// Ce que le graphique montre, en lignes de texte : ce que lit le lecteur
/// d'écran, et ce qu'imprime `hyprdesk dirstats`.
pub fn text_lines(st: &Stats, now: i64) -> Vec<String> {
    let mut out = vec![total_line(st)];
    for c in CATEGORIES {
        let t = st.share(c);
        if t.files == 0 {
            continue;
        }
        out.push(crate::tr!(
            "{cat} : {size}, {files} ({pc})",
            cat = crate::i18n::tr(c.label()),
            size = short_size(t.size),
            files = files_label(t.files),
            pc = percent(t.size, st.size)
        ));
    }
    if !st.children.is_empty() {
        out.push(crate::tr!("Plus gros sous-dossiers :").to_string());
        for c in st.children.iter().take(8) {
            out.push(crate::tr!(
                "{name} : {size} ({pc})",
                name = c.name,
                size = short_size(c.tally.size),
                pc = percent(c.tally.size, st.size)
            ));
        }
    }
    out.extend(notes(st));
    out.push(age(now, st.computed));
    out
}

/// Ce qui manque au compte : parcours arrêté, dossiers d'un autre disque,
/// illisibles ou trop profonds (le graphique les dit sous lui).
pub fn notes(st: &Stats) -> Vec<String> {
    let mut out = Vec::new();
    match st.stop {
        Some(Stop::Time) => out.push(crate::tr!("Calcul arrêté : trop long.").to_string()),
        Some(Stop::Entries) => out.push(crate::tr!("Calcul arrêté : trop d'éléments.").to_string()),
        None => {}
    }
    if st.other_fs > 0 {
        out.push(crate::tr!(
            "{n} dossier(s) d'un autre disque non comptés",
            n = st.other_fs
        ));
    }
    if st.unreadable > 0 {
        out.push(crate::tr!(
            "{n} élément(s) illisible(s) non comptés",
            n = st.unreadable
        ));
    }
    if st.too_deep > 0 {
        out.push(crate::tr!(
            "{n} dossier(s) trop profond(s) non comptés",
            n = st.too_deep
        ));
    }
    out
}

/// `hyprdesk dirstats <dossier> [--refresh] [--json]`.
pub fn cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    let mut refresh = false;
    let mut json = false;
    let mut path = None;
    for a in args {
        match a.as_str() {
            "--refresh" => refresh = true,
            "--json" => json = true,
            p if path.is_none() && !p.starts_with("--") => path = Some(p),
            _ => {
                eprintln!("hyprdesk dirstats <dossier> [--refresh] [--json]");
                return ExitCode::from(2);
            }
        }
    }
    let Some(p) = path else {
        eprintln!("hyprdesk dirstats <dossier> [--refresh] [--json]");
        return ExitCode::from(2);
    };
    let root = match std::fs::canonicalize(p) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("hyprdesk dirstats : {p} : {e}");
            return ExitCode::FAILURE;
        }
    };
    let Some((st, _)) = get(&cache_dir(), &root, refresh, &Limits::default(), &|| true) else {
        eprintln!(
            "{}",
            crate::tr!(
                "hyprdesk dirstats : {p} n'est pas un dossier lisible",
                p = p
            )
        );
        return ExitCode::FAILURE;
    };
    if json {
        match serde_json::to_string_pretty(&st) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("hyprdesk dirstats : {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        for l in text_lines(&st, now()) {
            println!("{l}");
        }
    }
    ExitCode::SUCCESS
}

/// Un calcul lu du cache, et pourquoi il est à refaire s'il l'est.
#[derive(Debug, Clone)]
pub struct Gardé {
    pub stats: std::sync::Arc<Stats>,
    pub périmé: Option<Stale>,
}

/// Le calcul gardé pour `root` dans le cache `dossier` (hors du fil de
/// l'interface : une lecture de fichier et un `stat`).
pub fn lire_gardé(dossier: &Path, root: &Path) -> Option<Gardé> {
    let st = read_cache(dossier, root)?;
    let mtime = std::fs::metadata(root).ok().map(|m| m.mtime());
    let périmé = staleness(&st, now(), mtime);
    Some(Gardé {
        stats: std::sync::Arc::new(st),
        périmé,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn tmp(tag: &str) -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!(
            "hyprdesk-dirstats-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(p: &Path, n: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![0u8; n]).unwrap();
    }

    fn no_limit() -> Limits {
        Limits {
            entries: u64::MAX,
            time: Duration::from_secs(60),
            depth: 64,
        }
    }

    /// L'arbre : tailles cumulées, profondeur bornée (le plus profond compté
    /// dans son ancêtre), petits dossiers élagués, le même total que les
    /// chiffres du parcours.
    #[test]
    fn arbre_des_sous_dossiers() {
        let d = tmp("arbre");
        put(&d.join("a/b/c/gros"), 6000);
        put(&d.join("a/b/f"), 1000);
        put(&d.join("a/g"), 1000);
        put(&d.join("x/h"), 2000);
        put(&d.join("x/minuscule/i"), 1);
        put(&d.join("racine.txt"), 500);
        let (st, a) = scan_arbre(&d, &no_limit(), &|| true, 2).unwrap();
        let a = a.unwrap();
        assert_eq!(a.size, st.size);
        assert_eq!(a.size, 10_501);
        assert_eq!(a.reste(), 500);
        let noms: Vec<&str> = a.enfants.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(noms, ["a", "x"]);
        assert_eq!(a.enfants[0].size, 8000);
        // a/b au deuxième niveau, a/b/c compté dans a/b.
        assert_eq!(a.enfants[0].enfants[0].name, "b");
        assert_eq!(a.enfants[0].enfants[0].size, 7000);
        assert!(a.enfants[0].enfants[0].enfants.is_empty());
        // 1 octet sur 10 501 : sous le seuil de 1/2000, élagué.
        assert!(a.enfants[1].enfants.is_empty());
        assert_eq!(a.enfants[1].reste(), 2001);
        // Sans profondeur, pas d'arbre, et les mêmes chiffres que `scan`.
        let (st0, rien) = scan_arbre(&d, &no_limit(), &|| true, 0).unwrap();
        assert!(rien.is_none());
        assert_eq!(st0.size, st.size);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn categories_par_extension() {
        let c = |n: &str| category_of(OsStr::new(n), 10);
        assert_eq!(c("a.JPG"), Category::Images);
        assert_eq!(c("film.mkv"), Category::Videos);
        assert_eq!(c("chanson.flac"), Category::Audio);
        assert_eq!(c("lettre.odt"), Category::Documents);
        assert_eq!(c("notes.md"), Category::Documents);
        assert_eq!(c("main.rs"), Category::Code);
        assert_eq!(c("conf.toml"), Category::Code);
        assert_eq!(c("page.html"), Category::Code);
        assert_eq!(c("data.tar.zst"), Category::Archives);
        assert_eq!(c("setup.exe"), Category::Other);
        assert_eq!(c("README"), Category::Other);
        assert_eq!(c(".bashrc"), Category::Other);
        assert_eq!(c("x."), Category::Other);
        // `.ts` : TypeScript s'il est petit, flux vidéo s'il est gros.
        assert_eq!(c("app.ts"), Category::Code);
        assert_eq!(
            category_of(OsStr::new("enreg.ts"), TS_VIDEO),
            Category::Videos
        );
        // Nom qui n'est pas de l'UTF-8 : une extension tout de même lue.
        assert_eq!(
            category_of(OsStr::from_bytes(b"\xff\xfe.png"), 1),
            Category::Images
        );
    }

    #[test]
    fn agregation_par_categorie_et_sous_dossier() {
        let d = tmp("agr");
        put(&d.join("photo.png"), 100);
        put(&d.join("a/film.mkv"), 1000);
        put(&d.join("a/b/c/code.rs"), 10);
        put(&d.join("z/doc.pdf"), 50);
        put(&d.join("z/inconnu"), 5);
        std::fs::create_dir_all(d.join("vide")).unwrap();
        let st = scan(&d, &no_limit(), &|| true).unwrap();
        assert!(st.complete());
        assert_eq!(st.files, 5);
        assert_eq!(st.dirs, 5);
        assert_eq!(st.size, 1165);
        assert_eq!(st.root, d.to_string_lossy());
        assert_eq!(
            st.share(Category::Images),
            Tally {
                size: 100,
                files: 1
            }
        );
        assert_eq!(st.share(Category::Videos).size, 1000);
        assert_eq!(st.share(Category::Code).size, 10);
        assert_eq!(st.share(Category::Documents).size, 50);
        assert_eq!(st.share(Category::Other).size, 5);
        assert_eq!(st.categories.len(), CATEGORIES.len());
        // Sous-dossiers directs, du plus gros au plus petit ; le vide aussi.
        let names: Vec<_> = st.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "z", "vide"]);
        assert_eq!(
            st.children[0].tally,
            Tally {
                size: 1010,
                files: 2
            }
        );
        assert_eq!(
            st.loose,
            Tally {
                size: 100,
                files: 1
            }
        );
        assert!(st.disk > 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn liens_jamais_suivis_liens_durs_une_fois() {
        let d = tmp("liens");
        let ailleurs = tmp("ailleurs");
        put(&ailleurs.join("gros.bin"), 4000);
        put(&d.join("a.txt"), 10);
        std::os::unix::fs::symlink(&ailleurs, d.join("vers-ailleurs")).unwrap();
        std::os::unix::fs::symlink(d.join("a.txt"), d.join("lien.txt")).unwrap();
        std::fs::hard_link(d.join("a.txt"), d.join("dur.txt")).unwrap();
        let st = scan(&d, &no_limit(), &|| true).unwrap();
        assert_eq!(st.links, 2);
        assert_eq!(st.files, 1);
        assert_eq!(st.size, 10);
        assert!(st.children.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_dir_all(&ailleurs).unwrap();
    }

    #[test]
    fn bornes_de_profondeur_et_d_entrees() {
        let d = tmp("bornes");
        put(&d.join("a/b/c/d/profond.txt"), 7);
        put(&d.join("a/haut.txt"), 3);
        let st = scan(
            &d,
            &Limits {
                depth: 2,
                ..no_limit()
            },
            &|| true,
        )
        .unwrap();
        assert_eq!(st.too_deep, 1);
        assert!(!st.complete());
        assert_eq!(st.size, 3);
        assert_eq!(st.stop, None);
        // Trois entrées au plus : arrêté, des minimums.
        for i in 0..10 {
            put(&d.join(format!("f{i}")), 1);
        }
        let st = scan(
            &d,
            &Limits {
                entries: 3,
                ..no_limit()
            },
            &|| true,
        )
        .unwrap();
        assert_eq!(st.stop, Some(Stop::Entries));
        assert!(!st.complete());
        assert!(st.files <= 3);
        // Durée nulle : arrêté au premier contrôle (256 entrées).
        for i in 0..300 {
            put(&d.join(format!("g{i}")), 1);
        }
        let st = scan(
            &d,
            &Limits {
                time: Duration::ZERO,
                ..no_limit()
            },
            &|| true,
        )
        .unwrap();
        assert_eq!(st.stop, Some(Stop::Time));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn abandon_et_pas_un_dossier() {
        let d = tmp("abandon");
        for i in 0..300 {
            put(&d.join(format!("f{i}")), 1);
        }
        assert!(scan(&d, &no_limit(), &|| false).is_none());
        assert!(scan(&d.join("f1"), &no_limit(), &|| true).is_none());
        assert!(scan(&d.join("absent"), &no_limit(), &|| true).is_none());
        // Un sous-dossier illisible : compté comme tel, des minimums.
        let fermé = d.join("ferme");
        put(&fermé.join("x"), 1);
        std::fs::set_permissions(&fermé, std::os::unix::fs::PermissionsExt::from_mode(0o000))
            .unwrap();
        let st = scan(&d, &no_limit(), &|| true).unwrap();
        std::fs::set_permissions(&fermé, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        // En root, rien n'est illisible : rien à vérifier.
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(st.unreadable, 1);
            assert!(!st.complete());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sous_dossiers_au_dela_du_plafond_agreges() {
        let d = tmp("plafond");
        for i in 0..(MAX_CHILDREN + 3) {
            put(&d.join(format!("d{i:03}/f")), i + 1);
        }
        let st = scan(&d, &no_limit(), &|| true).unwrap();
        assert_eq!(st.children.len(), MAX_CHILDREN);
        assert_eq!(st.children[0].name, format!("d{:03}", MAX_CHILDREN + 2));
        // Les trois plus petits : 1 + 2 + 3 octets.
        assert_eq!(st.other_children, Some((3, Tally { size: 6, files: 3 })));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cache_aller_retour_et_refus() {
        let c = tmp("cache");
        let d = tmp("racine");
        put(&d.join("a.png"), 10);
        let st = scan(&d, &no_limit(), &|| true).unwrap();
        write_cache(&c, &st).unwrap();
        assert_eq!(read_cache(&c, &d), Some(st.clone()));
        // Aucun fichier temporaire laissé.
        assert_eq!(std::fs::read_dir(&c).unwrap().count(), 1);
        // Un autre dossier n'a rien ; un fichier qui n'est pas le sien
        // (collision) ni d'une autre révision n'est pas lu.
        assert_eq!(read_cache(&c, &d.join("autre")), None);
        let f = cache_file(&c, &d);
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        v["stats"]["root"] = "/ailleurs".into();
        std::fs::write(&f, v.to_string()).unwrap();
        assert_eq!(read_cache(&c, &d), None);
        v["stats"]["root"] = d.to_string_lossy().into_owned().into();
        v["rev"] = (CACHE_REV + 1).into();
        std::fs::write(&f, v.to_string()).unwrap();
        assert_eq!(read_cache(&c, &d), None);
        std::fs::write(&f, "pas du json").unwrap();
        assert_eq!(read_cache(&c, &d), None);
        std::fs::remove_dir_all(&c).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn empreinte_stable() {
        // Valeurs de référence de FNV-1a 64 bits.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(
            cache_file(Path::new("/c"), Path::new("/home")),
            PathBuf::from(format!("/c/{:016x}.json", fnv1a(b"/home")))
        );
    }

    #[test]
    fn peremption() {
        let d = tmp("perime");
        let mut st = scan(&d, &no_limit(), &|| true).unwrap();
        st.computed = 1_000_000;
        st.root_mtime = 42;
        let t = st.computed;
        assert_eq!(staleness(&st, t + 10, Some(42)), None);
        assert_eq!(staleness(&st, t + MAX_AGE, None), None);
        assert_eq!(staleness(&st, t + MAX_AGE + 1, Some(42)), Some(Stale::Old));
        assert_eq!(staleness(&st, t - 3600, Some(42)), Some(Stale::Future));
        assert_eq!(staleness(&st, t + 10, Some(43)), Some(Stale::Changed));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn get_lit_le_cache_puis_recalcule() {
        let c = tmp("get-cache");
        let d = tmp("get-racine");
        put(&d.join("a.png"), 10);
        let (st, src) = get(&c, &d, false, &no_limit(), &|| true).unwrap();
        assert_eq!((src, st.size), (Source::Scan, 10));
        // Le contenu change sans toucher la racine : le cache répond.
        std::fs::write(d.join("a.png"), [0u8; 20]).unwrap();
        let (st, src) = get(&c, &d, false, &no_limit(), &|| true).unwrap();
        assert_eq!((src, st.size), (Source::Cache, 10));
        // Rafraîchir recalcule toujours.
        let (st, src) = get(&c, &d, true, &no_limit(), &|| true).unwrap();
        assert_eq!((src, st.size), (Source::Scan, 20));
        // Racine modifiée (élément ajouté) : recalculé de lui-même.
        let mut vieux = st.clone();
        vieux.root_mtime -= 1;
        write_cache(&c, &vieux).unwrap();
        let (_, src) = get(&c, &d, false, &no_limit(), &|| true).unwrap();
        assert_eq!(src, Source::Scan);
        // Abandonné : rien rendu, rien gardé de nouveau.
        for i in 0..300 {
            put(&d.join(format!("f{i}")), 1);
        }
        assert!(get(&c, &d, true, &no_limit(), &|| false).is_none());
        assert_eq!(read_cache(&c, &d).unwrap().size, 20);
        std::fs::remove_dir_all(&c).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn elagage_garde_les_plus_recents() {
        let c = tmp("elague");
        for i in 0..5u64 {
            let p = c.join(format!("{i}.json"));
            std::fs::write(&p, "{}").unwrap();
            let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + i);
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        std::fs::write(c.join("autre.txt"), "").unwrap();
        prune(&c, 2);
        let mut left: Vec<_> = std::fs::read_dir(&c)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["3.json", "4.json", "autre.txt"]);
        std::fs::remove_dir_all(&c).unwrap();
    }

    #[test]
    fn age_et_texte() {
        assert_eq!(age(100, 100), "calculé à l'instant");
        assert_eq!(age(100, 200), "calculé à l'instant");
        assert_eq!(age(400, 100), "calculé il y a 5 min");
        assert_eq!(age(3 * 3600 + 5, 0), "calculé il y a 3 h");
        assert_eq!(age(2 * 86_400 + 5, 0), "calculé il y a 2 j");
        assert_eq!(percent(0, 10), "0 %");
        assert_eq!(percent(1, 1000), "< 1 %");
        assert_eq!(percent(1, 3), "33 %");
        assert_eq!(files_label(1), "1 fichier");
        assert_eq!(short_size(512), "512 octets");
        assert_eq!(short_size(1536), "1,5 Ko");
        let d = tmp("texte");
        put(&d.join("a/photo.png"), 3000);
        put(&d.join("note.md"), 1000);
        let st = scan(&d, &no_limit(), &|| true).unwrap();
        let l = text_lines(&st, st.computed + 7200);
        assert_eq!(l[0], "2 fichiers · 3,9 Ko");
        assert!(l.contains(&"Images : 2,9 Ko, 1 fichier (75 %)".to_string()));
        assert!(l.contains(&"Documents : 1000 octets, 1 fichier (25 %)".to_string()));
        assert!(!l.iter().any(|x| x.starts_with("Vidéos")));
        assert!(l.contains(&"a : 2,9 Ko (75 %)".to_string()));
        assert_eq!(l.last().unwrap(), "calculé il y a 2 h");
        let mut partiel = st.clone();
        partiel.stop = Some(Stop::Time);
        let l = text_lines(&partiel, st.computed);
        assert!(l[0].starts_with("au moins "));
        assert!(l.contains(&"Calcul arrêté : trop long.".to_string()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
