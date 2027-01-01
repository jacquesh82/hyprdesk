//! Parcours d'un dossier et l'arbre complet qu'il laisse en mémoire.
//!
//! Comme `du -x`, il reste sur le système de fichiers de la racine, ne suit
//! aucun lien symbolique et compte une fois un fichier à plusieurs liens
//! durs. Plusieurs fils lisent les dossiers en même temps. Rien ne le borne :
//! c'est l'utilisateur qui l'arrête ([`Suivi::annuler`]).
//!
//! Les dossiers sont rangés en ordre préfixe : un dossier et tout ce qu'il
//! contient forment une plage continue. Les types de fichiers et les gros
//! fichiers suivent le même ordre, si bien que le détail de n'importe quel
//! sous-dossier se lit sans revenir au disque.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::ops::{AddAssign, SubAssign};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use hyprdesk_preview::dirstats::{ARBRE_ENFANTS_MAX, ARBRE_PART_MIN, Arbre, category_of};
pub use hyprdesk_preview::dirstats::{CATEGORIES, Category};

/// Un fichier au moins aussi gros est gardé par son nom.
pub const GROS: u64 = 1 << 20;

/// Fils de lecture au plus : au-delà, un disque ne va pas plus vite.
const FILS: usize = 8;

/// Ce qu'on mesure d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mesure {
    /// La place prise sur le disque (blocs) : ce qu'un ménage rendrait.
    #[default]
    Disque,
    /// La longueur des fichiers, trous compris.
    Apparente,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Poids {
    pub apparent: u64,
    pub disque: u64,
    pub fichiers: u64,
}

impl Poids {
    pub fn taille(&self, m: Mesure) -> u64 {
        match m {
            Mesure::Disque => self.disque,
            Mesure::Apparente => self.apparent,
        }
    }
}

impl AddAssign for Poids {
    fn add_assign(&mut self, o: Self) {
        self.apparent += o.apparent;
        self.disque += o.disque;
        self.fichiers += o.fichiers;
    }
}

impl SubAssign for Poids {
    fn sub_assign(&mut self, o: Self) {
        self.apparent = self.apparent.saturating_sub(o.apparent);
        self.disque = self.disque.saturating_sub(o.disque);
        self.fichiers = self.fichiers.saturating_sub(o.fichiers);
    }
}

/// Un dossier de l'arbre.
#[derive(Debug, Clone)]
pub struct Dossier {
    /// Son nom ; pour la racine, son chemin.
    pub nom: Box<OsStr>,
    parent: u32,
    /// Fin (exclue) de la plage de ses descendants.
    fin: u32,
    /// Tout ce qu'il contient.
    pub total: Poids,
    /// Les fichiers posés directement dedans.
    pub propre: Poids,
    retire: bool,
}

/// Ce que pèse un type de fichiers directement dans un dossier.
#[derive(Debug, Clone, Copy)]
struct ParType {
    dossier: u32,
    /// Rang dans [`CATEGORIES`].
    genre: u8,
    poids: Poids,
}

/// Un gros fichier ([`GROS`]).
#[derive(Debug, Clone)]
pub struct Fichier {
    pub dossier: u32,
    pub nom: Box<OsStr>,
    /// Rang dans [`CATEGORIES`].
    pub genre: u8,
    pub apparent: u64,
    pub disque: u64,
}

impl Fichier {
    pub fn taille(&self, m: Mesure) -> u64 {
        match m {
            Mesure::Disque => self.disque,
            Mesure::Apparente => self.apparent,
        }
    }
}

/// L'avancement d'un parcours, lu par la fenêtre ; et de quoi l'arrêter.
#[derive(Debug, Default)]
pub struct Suivi {
    fichiers: AtomicU64,
    disque: AtomicU64,
    annule: AtomicBool,
    courant: Mutex<PathBuf>,
}

impl Suivi {
    pub fn fichiers(&self) -> u64 {
        self.fichiers.load(Ordering::Relaxed)
    }

    /// Place déjà comptée sur le disque.
    pub fn disque(&self) -> u64 {
        self.disque.load(Ordering::Relaxed)
    }

    /// Un dossier en cours de lecture.
    pub fn courant(&self) -> PathBuf {
        verrou(&self.courant).clone()
    }

    pub fn annuler(&self) {
        self.annule.store(true, Ordering::Relaxed);
    }

    pub fn annule(&self) -> bool {
        self.annule.load(Ordering::Relaxed)
    }
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// L'occupation complète d'un dossier.
#[derive(Debug, Clone)]
pub struct Analyse {
    /// En ordre préfixe, la racine d'abord.
    dossiers: Vec<Dossier>,
    /// Par dossier croissant.
    types: Vec<ParType>,
    /// Par dossier croissant.
    gros: Vec<Fichier>,
    /// Dossiers ou fichiers illisibles : les chiffres sont des minimums.
    pub illisibles: u64,
    /// Dossiers d'un autre système de fichiers, laissés de côté.
    pub autres_disques: u64,
}

/// Un dossier tel que les fils de lecture le déposent.
struct Brut {
    nom: Box<OsStr>,
    parent: u32,
    propre: Poids,
}

#[derive(Default)]
struct Chantier {
    /// Dossiers à lire ; le dernier d'abord, pour garder la pile courte.
    pile: Vec<(PathBuf, u32)>,
    actifs: usize,
    bruts: Vec<Brut>,
    types: Vec<ParType>,
    gros: Vec<Fichier>,
    illisibles: u64,
    autres_disques: u64,
}

/// Ce qu'a donné la lecture d'un dossier.
#[derive(Default)]
struct Lu {
    sous: Vec<OsString>,
    types: [Poids; CATEGORIES.len()],
    gros: Vec<Fichier>,
    illisibles: u64,
    autres_disques: u64,
}

impl Analyse {
    /// Parcourt `racine`. `Ok(None)` : arrêté par [`Suivi::annuler`].
    pub fn parcourir(racine: &Path, suivi: &Suivi) -> io::Result<Option<Self>> {
        let meta = std::fs::metadata(racine)?;
        // Illisible : le dire, plutôt qu'un dossier vide.
        std::fs::read_dir(racine)?;
        let dev = meta.dev();
        let chantier = Mutex::new(Chantier {
            pile: vec![(racine.to_path_buf(), 0)],
            bruts: vec![Brut {
                nom: racine.as_os_str().into(),
                parent: 0,
                propre: Poids::default(),
            }],
            ..Default::default()
        });
        let reveil = Condvar::new();
        let liens = Mutex::new(HashSet::new());
        let fils = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, FILS));
        std::thread::scope(|s| {
            for _ in 0..fils {
                s.spawn(|| ouvrier(&chantier, &reveil, &liens, dev, suivi));
            }
        });
        if suivi.annule() {
            return Ok(None);
        }
        let c = chantier
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(Some(Self::ranger(c)))
    }

    /// Passe de l'ordre d'arrivée à l'ordre préfixe, et additionne.
    fn ranger(c: Chantier) -> Self {
        let n = c.bruts.len();
        // Enfants de chaque dossier, en listes chaînées.
        let mut premier = vec![u32::MAX; n];
        let mut suivant = vec![u32::MAX; n];
        for i in (1..n).rev() {
            let p = c.bruts[i].parent as usize;
            suivant[i] = premier[p];
            premier[p] = i as u32;
        }
        let mut rang = vec![0u32; n];
        let mut ordre = Vec::with_capacity(n);
        let mut pile = vec![0u32];
        while let Some(i) = pile.pop() {
            rang[i as usize] = ordre.len() as u32;
            ordre.push(i);
            let mut e = premier[i as usize];
            while e != u32::MAX {
                pile.push(e);
                e = suivant[e as usize];
            }
        }
        drop((premier, suivant));
        let mut bruts: Vec<Option<Brut>> = c.bruts.into_iter().map(Some).collect();
        let mut dossiers: Vec<Dossier> = ordre
            .iter()
            .enumerate()
            .filter_map(|(r, &i)| {
                let b = bruts[i as usize].take()?;
                Some(Dossier {
                    nom: b.nom,
                    parent: rang[b.parent as usize],
                    fin: r as u32 + 1,
                    total: b.propre,
                    propre: b.propre,
                    retire: false,
                })
            })
            .collect();
        // Les descendants d'abord : chacun est complet avant son parent.
        for i in (1..dossiers.len()).rev() {
            let (p, total, fin) = (
                dossiers[i].parent as usize,
                dossiers[i].total,
                dossiers[i].fin,
            );
            dossiers[p].total += total;
            dossiers[p].fin = dossiers[p].fin.max(fin);
        }
        let mut types = c.types;
        types
            .iter_mut()
            .for_each(|t| t.dossier = rang[t.dossier as usize]);
        types.sort_unstable_by_key(|t| t.dossier);
        let mut gros = c.gros;
        gros.iter_mut()
            .for_each(|f| f.dossier = rang[f.dossier as usize]);
        gros.sort_unstable_by_key(|f| f.dossier);
        Self {
            dossiers,
            types,
            gros,
            illisibles: c.illisibles,
            autres_disques: c.autres_disques,
        }
    }

    /// Tout ce qui existe a été compté.
    pub fn complete(&self) -> bool {
        self.illisibles == 0
    }

    pub fn racine(&self) -> &Path {
        Path::new(&*self.dossiers[0].nom)
    }

    pub fn dossier(&self, i: u32) -> &Dossier {
        &self.dossiers[i as usize]
    }

    /// Dossiers sous `i`, à tous les niveaux.
    pub fn sous_dossiers(&self, i: u32) -> u64 {
        self.plage(i)
            .skip(1)
            .filter(|&j| !self.dossiers[j].retire)
            .count() as u64
    }

    fn plage(&self, i: u32) -> std::ops::Range<usize> {
        i as usize..self.dossiers[i as usize].fin as usize
    }

    /// Le dossier au-dessus ; aucun pour la racine.
    pub fn parent(&self, i: u32) -> Option<u32> {
        (i != 0).then(|| self.dossiers[i as usize].parent)
    }

    /// Les sous-dossiers directs, du plus gros au plus petit.
    pub fn enfants(&self, i: u32, m: Mesure) -> Vec<u32> {
        let mut v = Vec::new();
        let fin = self.dossiers[i as usize].fin;
        let mut e = i + 1;
        while e < fin {
            let d = &self.dossiers[e as usize];
            if !d.retire {
                v.push(e);
            }
            e = d.fin;
        }
        v.sort_by(|&a, &b| {
            let (a, b) = (self.dossier(a), self.dossier(b));
            (b.total.taille(m).cmp(&a.total.taille(m))).then_with(|| a.nom.cmp(&b.nom))
        });
        v
    }

    pub fn chemin(&self, i: u32) -> PathBuf {
        let mut noms = Vec::new();
        let mut j = i;
        while let Some(p) = self.parent(j) {
            noms.push(&self.dossiers[j as usize].nom);
            j = p;
        }
        let mut c = self.racine().to_path_buf();
        c.extend(noms.iter().rev().map(|n| Path::new(&***n)));
        c
    }

    pub fn chemin_fichier(&self, f: &Fichier) -> PathBuf {
        self.chemin(f.dossier).join(&*f.nom)
    }

    /// Le dossier `chemin` s'il est dans l'analyse.
    pub fn trouver(&self, chemin: &Path) -> Option<u32> {
        let reste = chemin.strip_prefix(self.racine()).ok()?;
        reste.components().try_fold(0, |i, c| {
            let fin = self.dossiers[i as usize].fin;
            let mut e = i + 1;
            while e < fin {
                let d = &self.dossiers[e as usize];
                if !d.retire && *d.nom == *c.as_os_str() {
                    return Some(e);
                }
                e = d.fin;
            }
            None
        })
    }

    /// Ce que pèse chaque type sous `i`, dans l'ordre de [`CATEGORIES`].
    pub fn types(&self, i: u32) -> [Poids; CATEGORIES.len()] {
        let p = self.plage(i);
        let debut = self
            .types
            .partition_point(|t| (t.dossier as usize) < p.start);
        let mut out = [Poids::default(); CATEGORIES.len()];
        for t in self.types[debut..]
            .iter()
            .take_while(|t| (t.dossier as usize) < p.end)
        {
            out[t.genre as usize] += t.poids;
        }
        out
    }

    /// Les `n` plus gros fichiers sous `i`, d'un seul type si `genre` est
    /// donné.
    pub fn gros(&self, i: u32, genre: Option<u8>, m: Mesure, n: usize) -> Vec<&Fichier> {
        let p = self.plage(i);
        let debut = self
            .gros
            .partition_point(|f| (f.dossier as usize) < p.start);
        let mut v: Vec<&Fichier> = self.gros[debut..]
            .iter()
            .take_while(|f| (f.dossier as usize) < p.end)
            .filter(|f| genre.is_none_or(|g| g == f.genre))
            .collect();
        v.sort_by(|a, b| {
            b.taille(m)
                .cmp(&a.taille(m))
                .then_with(|| a.nom.cmp(&b.nom))
        });
        v.truncate(n);
        v
    }

    /// L'arbre des graphiques sous `i`, sur `niveaux` niveaux, élagué comme
    /// celui de `hyprdesk dirstats`.
    pub fn arbre(&self, i: u32, niveaux: usize, m: Mesure) -> Arbre {
        let seuil = (self.dossier(i).total.taille(m) / ARBRE_PART_MIN).max(1);
        self.branche(i, niveaux, m, seuil)
    }

    fn branche(&self, i: u32, niveaux: usize, m: Mesure, seuil: u64) -> Arbre {
        let d = self.dossier(i);
        let enfants = if niveaux == 0 {
            Vec::new()
        } else {
            self.enfants(i, m)
                .into_iter()
                .take_while(|&e| self.dossier(e).total.taille(m) >= seuil)
                .take(ARBRE_ENFANTS_MAX)
                .map(|e| self.branche(e, niveaux - 1, m, seuil))
                .collect()
        };
        Arbre {
            name: d.nom.to_string_lossy().into_owned(),
            size: d.total.taille(m),
            enfants,
        }
    }

    /// Le sous-dossier au bout des `noms` d'un graphique de `i`.
    pub fn suivre(&self, i: u32, noms: &[String], m: Mesure) -> Option<u32> {
        noms.iter().try_fold(i, |i, n| {
            self.enfants(i, m)
                .into_iter()
                .find(|&e| self.dossier(e).nom.to_string_lossy() == n.as_str())
        })
    }

    fn alleger(&mut self, mut i: u32, p: Poids) {
        loop {
            self.dossiers[i as usize].total -= p;
            match self.parent(i) {
                Some(j) => i = j,
                None => return,
            }
        }
    }

    /// Le dossier `i` n'est plus là : ses ancêtres s'allègent d'autant. La
    /// racine ne se retire pas.
    pub fn retirer(&mut self, i: u32) {
        let Some(parent) = self.parent(i) else { return };
        if self.dossier(i).retire {
            return;
        }
        self.alleger(parent, self.dossier(i).total);
        let p = self.plage(i);
        for d in &mut self.dossiers[p.clone()] {
            d.retire = true;
        }
        self.types.retain(|t| !p.contains(&(t.dossier as usize)));
        self.gros.retain(|f| !p.contains(&(f.dossier as usize)));
    }

    /// Le gros fichier `chemin` n'est plus là.
    pub fn retirer_fichier(&mut self, chemin: &Path) {
        let Some((dossier, nom)) = chemin
            .parent()
            .and_then(|p| self.trouver(p))
            .zip(chemin.file_name())
        else {
            return;
        };
        let Some(k) = self
            .gros
            .iter()
            .position(|f| f.dossier == dossier && *f.nom == *nom)
        else {
            return;
        };
        let f = self.gros.remove(k);
        let p = Poids {
            apparent: f.apparent,
            disque: f.disque,
            fichiers: 1,
        };
        self.dossiers[dossier as usize].propre -= p;
        self.alleger(dossier, p);
        if let Some(t) = self
            .types
            .iter_mut()
            .find(|t| t.dossier == dossier && t.genre == f.genre)
        {
            t.poids -= p;
        }
    }
}

fn ouvrier(
    chantier: &Mutex<Chantier>,
    reveil: &Condvar,
    liens: &Mutex<HashSet<(u64, u64)>>,
    dev: u64,
    suivi: &Suivi,
) {
    let mut c = verrou(chantier);
    loop {
        if suivi.annule() {
            reveil.notify_all();
            return;
        }
        let Some((chemin, i)) = c.pile.pop() else {
            if c.actifs == 0 {
                reveil.notify_all();
                return;
            }
            c = reveil.wait(c).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        c.actifs += 1;
        drop(c);
        if let Ok(mut p) = suivi.courant.try_lock() {
            p.clone_from(&chemin);
        }
        let lu = lire(&chemin, i, liens, dev, suivi);
        c = verrou(chantier);
        c.actifs -= 1;
        c.illisibles += lu.illisibles;
        c.autres_disques += lu.autres_disques;
        c.gros.extend(lu.gros);
        for (g, poids) in lu.types.into_iter().enumerate() {
            if poids.fichiers > 0 {
                c.bruts[i as usize].propre += poids;
                c.types.push(ParType {
                    dossier: i,
                    genre: g as u8,
                    poids,
                });
            }
        }
        for nom in lu.sous {
            let j = c.bruts.len() as u32;
            c.pile.push((chemin.join(&nom), j));
            c.bruts.push(Brut {
                nom: nom.into_boxed_os_str(),
                parent: i,
                propre: Poids::default(),
            });
        }
        if c.pile.len() > 1 || c.actifs == 0 {
            reveil.notify_all();
        }
    }
}

fn lire(chemin: &Path, i: u32, liens: &Mutex<HashSet<(u64, u64)>>, dev: u64, suivi: &Suivi) -> Lu {
    let mut lu = Lu::default();
    // Effacé entre-temps : rien à compter, donc rien d'illisible.
    let parti = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
    let rd = match std::fs::read_dir(chemin) {
        Ok(rd) => rd,
        Err(e) => {
            lu.illisibles = u64::from(!parti(&e));
            return lu;
        }
    };
    let mut vus = Poids::default();
    for e in rd {
        if suivi.annule() {
            break;
        }
        // `DirEntry::metadata` ne suit pas les liens symboliques.
        let lecture = e.and_then(|e| {
            let t = e.file_type()?;
            let m = (t.is_dir() || t.is_file()).then(|| e.metadata());
            Ok((e, t, m.transpose()?))
        });
        let (e, t, m) = match lecture {
            Ok((e, t, Some(m))) => (e, t, m),
            // Lien, tube, périphérique : rien à peser.
            Ok(_) => continue,
            Err(e) => {
                lu.illisibles += u64::from(!parti(&e));
                continue;
            }
        };
        if t.is_dir() {
            if m.dev() == dev {
                lu.sous.push(e.file_name());
            } else {
                lu.autres_disques += 1;
            }
            continue;
        }
        if m.nlink() > 1 && !verrou(liens).insert((m.dev(), m.ino())) {
            continue;
        }
        let nom = e.file_name();
        let poids = Poids {
            apparent: m.len(),
            disque: m.blocks() * 512,
            fichiers: 1,
        };
        let genre = category_of(&nom, m.len());
        let genre = CATEGORIES
            .iter()
            .position(|c| *c == genre)
            .unwrap_or(CATEGORIES.len() - 1);
        lu.types[genre] += poids;
        vus += poids;
        if poids.apparent.max(poids.disque) >= GROS {
            lu.gros.push(Fichier {
                dossier: i,
                nom: nom.into_boxed_os_str(),
                genre: genre as u8,
                apparent: poids.apparent,
                disque: poids.disque,
            });
        }
    }
    suivi.fichiers.fetch_add(vus.fichiers, Ordering::Relaxed);
    suivi.disque.fetch_add(vus.disque, Ordering::Relaxed);
    lu
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Mesure = Mesure::Apparente;

    /// `films/` (3 Mio, 2 Mio), `films/vieux/` (1,5 Mio), `notes/` (500
    /// octets), un fichier posé là, un lien symbolique et un lien dur.
    fn essai() -> (tempfile::TempDir, Analyse) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let f = |p: &str, n: usize| std::fs::write(r.join(p), vec![1u8; n]).unwrap();
        std::fs::create_dir_all(r.join("films/vieux")).unwrap();
        std::fs::create_dir_all(r.join("notes")).unwrap();
        f("films/a.mkv", 3 << 20);
        f("films/b.mkv", 2 << 20);
        f("films/vieux/c.zip", 3 << 19);
        f("notes/n.md", 500);
        f("seul.jpg", 100);
        std::os::unix::fs::symlink("/usr", r.join("ailleurs")).unwrap();
        std::fs::hard_link(r.join("films/a.mkv"), r.join("films/a2.mkv")).unwrap();
        let a = Analyse::parcourir(r, &Suivi::default()).unwrap().unwrap();
        (t, a)
    }

    fn noms(a: &Analyse, v: &[u32]) -> Vec<String> {
        v.iter()
            .map(|&i| a.dossier(i).nom.to_string_lossy().into_owned())
            .collect()
    }

    const FILMS: u64 = (5 << 20) + (3 << 19);

    #[test]
    fn parcours_complet() {
        let (t, a) = essai();
        assert!(a.complete());
        assert_eq!(a.racine(), t.path());
        let r = a.dossier(0);
        assert_eq!(r.total.apparent, FILMS + 600);
        assert_eq!(r.total.fichiers, 5, "le lien dur compte une fois");
        assert_eq!(r.propre.apparent, 100);
        assert_eq!(a.sous_dossiers(0), 3);
        let e = a.enfants(0, A);
        assert_eq!(noms(&a, &e), ["films", "notes"]);
        let vieux = a.trouver(&t.path().join("films/vieux")).unwrap();
        assert_eq!(a.chemin(vieux), t.path().join("films/vieux"));
        assert_eq!(a.parent(vieux), Some(e[0]));
        assert_eq!(a.trouver(t.path()), Some(0));
        assert_eq!(a.trouver(Path::new("/absent")), None);
    }

    /// Le détail d'un sous-dossier ne compte que lui.
    #[test]
    fn detail_d_un_sous_dossier() {
        let (t, a) = essai();
        let rang = |c: Category| CATEGORIES.iter().position(|x| *x == c).unwrap();
        let films = a.trouver(&t.path().join("films")).unwrap();
        let ty = a.types(films);
        assert_eq!(ty[rang(Category::Videos)].apparent, 5 << 20);
        assert_eq!(ty[rang(Category::Archives)].apparent, 3 << 19);
        assert_eq!(ty[rang(Category::Documents)].fichiers, 0);
        assert_eq!(a.types(0)[rang(Category::Documents)].fichiers, 1);
        let g =
            |i, genre| -> Vec<u64> { a.gros(i, genre, A, 10).iter().map(|f| f.apparent).collect() };
        assert_eq!(g(0, None), [3 << 20, 2 << 20, 3 << 19]);
        assert_eq!(g(films, Some(rang(Category::Archives) as u8)), [3 << 19]);
        let notes = a.trouver(&t.path().join("notes")).unwrap();
        assert!(g(notes, None).is_empty());
    }

    #[test]
    fn arbre_des_graphiques() {
        let (_t, a) = essai();
        let b = a.arbre(0, 5, A);
        // « notes » pèse moins d'un deux-millième : élagué.
        assert_eq!(b.enfants.len(), 1);
        assert_eq!(b.enfants[0].enfants[0].name, "vieux");
        assert_eq!(b.reste(), 600);
        assert!(a.arbre(0, 1, A).enfants[0].enfants.is_empty());
        let v = a.suivre(0, &["films".into(), "vieux".into()], A).unwrap();
        assert_eq!(*a.dossier(v).nom, *OsStr::new("vieux"));
        assert_eq!(a.suivre(0, &["absent".into()], A), None);
    }

    /// Après un passage à la corbeille, les chiffres suivent sans relecture.
    #[test]
    fn retirer_allege_les_ancetres() {
        let (t, mut a) = essai();
        let vieux = a.trouver(&t.path().join("films/vieux")).unwrap();
        a.retirer(vieux);
        a.retirer(vieux);
        assert_eq!(a.dossier(0).total.apparent, (5 << 20) + 600);
        assert_eq!(a.trouver(&t.path().join("films/vieux")), None);
        assert_eq!(a.sous_dossiers(0), 2);
        assert_eq!(a.gros(0, None, A, 10).len(), 2);
        a.retirer_fichier(&t.path().join("films/b.mkv"));
        assert_eq!(a.dossier(0).total.apparent, (3 << 20) + 600);
        assert_eq!(a.dossier(0).total.fichiers, 3);
        let somme: u64 = a.types(0).iter().map(|p| p.apparent).sum();
        assert_eq!(somme, (3 << 20) + 600);
        a.retirer(0);
        assert_eq!(a.dossier(0).total.fichiers, 3, "la racine reste");
    }

    #[test]
    fn arrete_et_illisible() {
        let t = tempfile::tempdir().unwrap();
        let s = Suivi::default();
        s.annuler();
        assert!(Analyse::parcourir(t.path(), &s).unwrap().is_none());
        assert!(Analyse::parcourir(&t.path().join("absent"), &Suivi::default()).is_err());
    }
}
