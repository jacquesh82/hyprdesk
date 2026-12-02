//! Le moteur : index inversé de trigrammes sur les noms de fichiers.
//!
//! Même idée que plocate ou le code search de GitHub : chaque nom, replié en
//! minuscules, alimente un index `trigramme → indices d'entrées` ; une
//! requête ne consulte que les postings des trigrammes qu'elle contient —
//! le plus rare prune déjà presque tout — puis vérifie exactement les
//! candidats survivants. Recherche « par nom » par défaut ; une requête avec
//! `/` (ex. `docs/hypr`) cherche dans le chemin complet.
//!
//! Mises à jour incrémentales par ajout en bout (les indices restent
//! croissants, les postings restent triés pour la recherche dichotomique) ;
//! les suppressions posent des pierres tombales (entrée marquée morte, ses
//! postings laissés en place et filtrés à la recherche), compactées sur
//! place quand elles s'accumulent.
//!
//! Mémoire (MLG-498) : un rescan ne construit plus un second index à côté
//! du premier. Il relève le volume sur l'index vivant ([`Index::debut_releve`]) :
//! chaque entrée revue est marquée, les nouvelles ajoutées, et celles que
//! le parcours n'a pas revues deviennent des pierres tombales à la fin
//! ([`Index::fin_releve`]). Les postings d'un index construit d'un coup
//! (chargement, premier scan) sont comptées avant d'être remplies : chaque
//! liste a sa taille exacte, sans doublement de capacité ni recopie.

use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::scan::Lot;

pub const KIND_FILE: u8 = 0;
pub const KIND_DIR: u8 = 1;
pub const KIND_LINK: u8 = 2;

// Catégories de fichiers : déduites de l'extension du nom au vol (rien
// n'est stocké — pas de réindexation à ajouter une catégorie). Leur seule
// source est la crate commune des aperçus (MLG-462).
pub use hyprdesk_preview::categories::*;

/// Un résultat de recherche, servi au lanceur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// Chemin complet du volume (ex. `/media/jacques/SAUVEGARDES/x.ntfs`).
    pub path: String,
    /// Dernier composant du chemin.
    pub name: String,
    /// [`KIND_FILE`], [`KIND_DIR`] ou [`KIND_LINK`].
    pub kind: u8,
    /// Octets (taille logique du lien pour les liens).
    pub size: u64,
    /// Époque en secondes (0 si inconnue).
    pub mtime: i64,
    /// Type du système de fichiers du volume (ext4, ntfs, vfat…).
    pub fs: String,
}

/// Un volume indexé : une racine de parcours et son type de FS.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Volume {
    pub root: String,
    pub fs: String,
}

/// Méta d'une entrée à pousser dans l'index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntryMeta {
    pub kind: u8,
    pub size: u64,
    pub mtime: i64,
    pub vol: u8,
}

/// L'index en mémoire : un blob de chemins concaténés (localité cache),
/// les métadonnées par entrée et les postings de trigrammes.
/// Champs visibles au crate : `store` sérialise les parties directement.
#[derive(Debug, Default)]
pub struct Index {
    /// Tous les chemins, concaténés (UTF-8, pertes tolérées au scan).
    pub(crate) blob: Vec<u8>,
    /// Début de chaque chemin dans le blob.
    pub(crate) starts: Vec<u32>,
    pub(crate) kinds: Vec<u8>,
    pub(crate) sizes: Vec<u64>,
    pub(crate) mtimes: Vec<i64>,
    pub(crate) vols: Vec<u8>,
    /// Faux après `remove_path` jusqu'à la prochaine compaction.
    pub(crate) alive: Vec<bool>,
    /// `trigramme → indices`, triés croissants. Une entrée retirée y reste
    /// jusqu'à la compaction (pierre tombale : `alive` la filtre).
    pub(crate) postings: HashMap<[u8; 3], Vec<u32>>,
    /// Empreinte du chemin complet → indice, pour les mises à jour
    /// incrémentales. Le chemin n'est pas dupliqué : il est relu dans le
    /// blob pour confirmer la correspondance.
    pub(crate) by_path: HashMap<u64, u32>,
    /// Chemins dont l'empreinte est déjà prise par un autre (collision de
    /// hachage 64 bits : vide en pratique).
    pub(crate) collisions: HashMap<Box<[u8]>, u32>,
    pub(crate) volumes: Vec<Volume>,
    pub(crate) tombstones: usize,
    /// Relevé en cours (rescan sur l'index vivant) : vrai pour chaque
    /// entrée revue ou ajoutée depuis [`Index::debut_releve`].
    pub(crate) releve: Option<Vec<bool>>,
}

/// Compacter quand les pierres tombales dépassent un tiers des entrées
/// vivantes (et au moins quelques dizaines, pour éviter les rebuilds pour rien).
const COMPACT_RATIO: usize = 3;
const COMPACT_MIN: usize = 64;
/// Plafond de candidats collectés avant classement.
const MAX_COLLECT: usize = 20_000;

/// Un trigramme n'existe que pour un nom d'au moins 3 octets repliés ; en
/// dessous, la requête tombe sur un parcours linéaire (rare et plafonné).
const MIN_TRIGRAM: usize = 3;

/// Empreinte d'un chemin pour `by_path` : SipHash à clés fixes (rien n'est
/// persisté, seule compte la stabilité au sein du processus).
fn empreinte(path: &[u8]) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(path)
}

/// Caractères qui bornent un « mot » dans un nom de fichier.
fn borne(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'/' | b'-' | b'_' | b'.' | b'(' | b'[' | b'{' | b'\'' | b'@' | b'+' | b'#'
        )
}

/// Trigrammes uniques d'une chaîne repliée, sur les octets (le repli est le
/// même à l'indexation et à la requête, donc un trigramme à cheval sur un
/// caractère multi-octets reste cohérent).
fn trigrammes(folded: &str) -> Vec<[u8; 3]> {
    let mut out = Vec::new();
    trigrammes_dans(folded.as_bytes(), &mut out);
    out
}

/// [`trigrammes`] dans un tampon réutilisé : aucune allocation par entrée
/// à l'indexation.
fn trigrammes_dans(b: &[u8], out: &mut Vec<[u8; 3]>) {
    out.clear();
    if b.len() < MIN_TRIGRAM {
        return;
    }
    out.extend(b.windows(MIN_TRIGRAM).map(|w| [w[0], w[1], w[2]]));
    out.sort_unstable();
    out.dedup();
}

/// Nom replié en minuscules dans un tampon réutilisé : copie et repli ASCII
/// sur place pour l'immense majorité des noms, `to_lowercase` (sigma final
/// compris, comme à la requête) pour les autres.
fn replier<'a>(nom: &str, tampon: &'a mut String) -> &'a str {
    if nom.is_ascii() {
        tampon.clear();
        tampon.push_str(nom);
        tampon.make_ascii_lowercase();
    } else {
        *tampon = nom.to_lowercase();
    }
    tampon
}

/// Trigrammes du nom (dernier composant replié) d'un chemin.
fn trigrammes_du_chemin(path: &str, tampon: &mut String, out: &mut Vec<[u8; 3]>) {
    let plie = replier(&dernier_composant(path), tampon);
    trigrammes_dans(plie.as_bytes(), out);
}

impl Index {
    /// Index vide, prêt à recevoir les volumes et les entrées.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconstruit un index depuis ses parties (chargement du snapshot,
    /// compaction) : les postings et la table chemin→indice sont recalculés.
    pub fn from_parts(
        blob: Vec<u8>,
        starts: Vec<u32>,
        kinds: Vec<u8>,
        sizes: Vec<u64>,
        mtimes: Vec<i64>,
        vols: Vec<u8>,
        volumes: Vec<Volume>,
    ) -> Self {
        let n = starts.len();
        let mut idx = Self {
            blob,
            starts,
            kinds,
            sizes,
            mtimes,
            vols,
            alive: vec![true; n],
            postings: HashMap::new(),
            by_path: HashMap::with_capacity(n),
            collisions: HashMap::new(),
            volumes,
            tombstones: 0,
            releve: None,
        };
        for i in 0..n {
            // le chemin est relu dans le blob : copié seulement en cas de
            // collision (même règle que `inscrire`)
            let (s, e) = idx.bounds(i);
            let h = empreinte(&idx.blob[s..e]);
            match idx.by_path.entry(h) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(i as u32);
                }
                std::collections::hash_map::Entry::Occupied(_) => {
                    let path = idx.blob[s..e].to_vec().into_boxed_slice();
                    idx.collisions.insert(path, i as u32);
                }
            }
        }
        idx.postings_exactes();
        idx
    }

    /// Construit un index complet depuis les lots d'un parcours (premier
    /// scan, rescan sans index en mémoire). Chaque lot est recopié dans les
    /// tableaux définitifs, réservés d'un coup, puis rendu : le volume n'est
    /// jamais en mémoire deux fois. Un chemin déjà vu (racines imbriquées)
    /// garde sa première entrée et prend les attributs de la dernière,
    /// comme [`Index::push`].
    pub fn depuis_lots(lots: Vec<Lot>, volumes: Vec<Volume>) -> Self {
        let n: usize = lots.iter().map(Lot::len).sum();
        let octets: usize = lots.iter().map(Lot::octets).sum();
        let mut idx = Self {
            blob: Vec::with_capacity(octets),
            starts: Vec::with_capacity(n),
            kinds: Vec::with_capacity(n),
            sizes: Vec::with_capacity(n),
            mtimes: Vec::with_capacity(n),
            vols: Vec::with_capacity(n),
            alive: Vec::with_capacity(n),
            by_path: HashMap::with_capacity(n),
            volumes,
            ..Self::default()
        };
        for lot in lots {
            for (path, meta) in lot.iter() {
                let h = empreinte(path.as_bytes());
                if let Some(i) = idx.chercher(h, path.as_bytes()) {
                    idx.touch(i, meta);
                    continue;
                }
                let i = idx.ajouter_sans_postings(path, meta);
                idx.inscrire(h, path.as_bytes(), i);
            }
            // `lot` rendu ici : sa place sert aux suivants
        }
        idx.postings_exactes();
        idx
    }

    /// Postings de toutes les entrées vivantes, en deux passes : compter
    /// chaque trigramme, puis remplir des listes réservées à leur taille
    /// exacte (ni doublement de capacité pendant la construction, ni
    /// recopie par `shrink_to_fit` après).
    fn postings_exactes(&mut self) {
        let mut tampon = String::new();
        let mut tris = Vec::new();
        let mut comptes: HashMap<[u8; 3], u32> = HashMap::new();
        for i in 0..self.starts.len() {
            if !self.alive[i] {
                continue;
            }
            trigrammes_du_chemin(&self.path(i), &mut tampon, &mut tris);
            for t in &tris {
                *comptes.entry(*t).or_default() += 1;
            }
        }
        let mut postings: HashMap<[u8; 3], Vec<u32>> = HashMap::with_capacity(comptes.len());
        for (t, c) in comptes {
            postings.insert(t, Vec::with_capacity(c as usize));
        }
        for i in 0..self.starts.len() {
            if !self.alive[i] {
                continue;
            }
            trigrammes_du_chemin(&self.path(i), &mut tampon, &mut tris);
            for t in &tris {
                if let Some(l) = postings.get_mut(t) {
                    l.push(i as u32);
                }
            }
        }
        self.postings = postings;
    }

    /// Construit un index complet depuis un scan (une entrée par fichier).
    pub fn build(
        entries: impl IntoIterator<Item = (String, EntryMeta)>,
        volumes: Vec<Volume>,
    ) -> Self {
        let mut idx = Self::new();
        idx.volumes = volumes;
        for (path, meta) in entries {
            idx.push(&path, meta);
        }
        idx.ajuster();
        idx
    }

    /// Rend la capacité excédentaire une fois la construction finie (un
    /// `Vec` double en grandissant : jusqu'à moitié de vide par posting).
    fn ajuster(&mut self) {
        for l in self.postings.values_mut() {
            l.shrink_to_fit();
        }
        self.postings.shrink_to_fit();
        self.blob.shrink_to_fit();
    }

    // ——— table chemin → indice (empreinte, confirmée dans le blob) ———

    /// Indice d'un chemin indexé (vivant).
    fn indice_de(&self, path: &[u8]) -> Option<u32> {
        self.chercher(empreinte(path), path)
    }

    fn chercher(&self, h: u64, path: &[u8]) -> Option<u32> {
        if let Some(&i) = self.by_path.get(&h)
            && self.chemin_brut(i as usize) == path
        {
            return Some(i);
        }
        if self.collisions.is_empty() {
            return None;
        }
        self.collisions.get(path).copied()
    }

    /// Inscrit un chemin encore absent de la table.
    fn inscrire(&mut self, h: u64, path: &[u8], i: u32) {
        match self.by_path.entry(h) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(i);
            }
            std::collections::hash_map::Entry::Occupied(_) => {
                self.collisions.insert(path.to_vec().into_boxed_slice(), i);
            }
        }
    }

    /// Désinscrit le chemin d'indice `i`.
    fn desinscrire(&mut self, h: u64, path: &[u8], i: u32) {
        if self.by_path.get(&h) == Some(&i) {
            self.by_path.remove(&h);
        } else {
            self.collisions.remove(path);
        }
    }

    /// Volumes enregistrés.
    pub fn volumes(&self) -> &[Volume] {
        &self.volumes
    }

    /// Nombre d'entrées vivantes.
    pub fn len(&self) -> usize {
        self.alive.len() - self.tombstones
    }

    /// Aucune entrée vivante.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Faut-il compacter ? Jamais pendant un relevé.
    pub fn needs_compaction(&self) -> bool {
        self.releve.is_none()
            && self.tombstones > COMPACT_MIN
            && self.tombstones * COMPACT_RATIO > self.alive.len()
    }

    /// Compaction sur place : les entrées vivantes glissent vers le début
    /// de chaque tableau, les postings et la table des chemins sont
    /// renumérotés. Aucun second index n'est construit à côté (MLG-498) :
    /// seule une table de renumérotation (4 octets par entrée) s'ajoute le
    /// temps de l'opération. Renvoie vrai si la compaction a eu lieu.
    pub fn compact(&mut self) -> bool {
        if !self.needs_compaction() {
            return false;
        }
        let n = self.starts.len();
        let mut nouveau = vec![u32::MAX; n];
        let (mut w, mut wb) = (0usize, 0usize);
        for i in 0..n {
            if !self.alive[i] {
                continue;
            }
            // bornes lues avant d'écrire : les écritures ne touchent que des
            // positions ≤ i, les bornes de i et des suivants sont intactes
            let (s, e) = self.bounds(i);
            self.blob.copy_within(s..e, wb);
            self.starts[w] = wb as u32;
            self.kinds[w] = self.kinds[i];
            self.sizes[w] = self.sizes[i];
            self.mtimes[w] = self.mtimes[i];
            self.vols[w] = self.vols[i];
            nouveau[i] = w as u32;
            wb += e - s;
            w += 1;
        }
        self.blob.truncate(wb);
        self.starts.truncate(w);
        self.kinds.truncate(w);
        self.sizes.truncate(w);
        self.mtimes.truncate(w);
        self.vols.truncate(w);
        self.alive.truncate(w);
        self.alive.fill(true);
        self.tombstones = 0;
        // renumérotation croissante : les listes restent triées
        self.postings.retain(|_, l| {
            l.retain_mut(|x| {
                let m = nouveau[*x as usize];
                *x = m;
                m != u32::MAX
            });
            if l.capacity() > 2 * l.len() + 16 {
                l.shrink_to_fit();
            }
            !l.is_empty()
        });
        for v in self
            .by_path
            .values_mut()
            .chain(self.collisions.values_mut())
        {
            *v = nouveau[*v as usize];
        }
        self.blob.shrink_to_fit();
        self.starts.shrink_to_fit();
        self.kinds.shrink_to_fit();
        self.sizes.shrink_to_fit();
        self.mtimes.shrink_to_fit();
        self.vols.shrink_to_fit();
        self.alive.shrink_to_fit();
        true
    }

    /// Ouvre un relevé : rescan sur l'index vivant. Les entrées poussées
    /// ensuite (par le parcours, ou par la veille entre-temps) sont
    /// marquées revues ; [`Index::fin_releve`] enterre les autres. La
    /// compaction attend la fin du relevé (elle renumérote les entrées).
    pub fn debut_releve(&mut self) {
        self.releve = Some(vec![false; self.starts.len()]);
    }

    /// Ferme le relevé : les entrées vivantes que ni le parcours ni la
    /// veille n'ont revues sont retirées, les volumes remplacés par ceux du
    /// parcours. Renvoie le nombre d'entrées retirées.
    pub fn fin_releve(&mut self, volumes: Vec<Volume>) -> usize {
        let Some(vus) = self.releve.take() else {
            return 0;
        };
        let mut n = 0;
        for (i, vu) in vus.into_iter().enumerate() {
            if !vu && self.alive[i] {
                self.enterrer(i);
                n += 1;
            }
        }
        self.volumes = volumes;
        n
    }

    /// Un relevé est-il ouvert ?
    pub fn en_releve(&self) -> bool {
        self.releve.is_some()
    }

    /// Pousse toutes les entrées d'un lot ([`Index::push`]).
    pub fn pousser_lot(&mut self, lot: &Lot) {
        for (path, meta) in lot.iter() {
            self.push(path, meta);
        }
    }

    /// Ajoute l'entrée en bout de tableaux, sans postings ni table des
    /// chemins ; renvoie son indice.
    fn ajouter_sans_postings(&mut self, path: &str, meta: EntryMeta) -> u32 {
        let i = self.starts.len() as u32;
        self.starts.push(self.blob.len() as u32);
        self.blob.extend_from_slice(path.as_bytes());
        self.kinds.push(meta.kind);
        self.sizes.push(meta.size);
        self.mtimes.push(meta.mtime);
        self.vols.push(meta.vol);
        self.alive.push(true);
        if let Some(vus) = &mut self.releve {
            vus.push(true);
        }
        i
    }

    /// Ajoute une entrée (append en bout : les postings restent triés).
    pub fn push(&mut self, path: &str, meta: EntryMeta) {
        let h = empreinte(path.as_bytes());
        if let Some(i) = self.chercher(h, path.as_bytes()) {
            // déjà présent : mise à jour des attributs suffit
            self.touch(i, meta);
            if let Some(vus) = &mut self.releve {
                vus[i as usize] = true;
            }
            return;
        }
        let i = self.ajouter_sans_postings(path, meta);
        let mut tampon = String::new();
        let mut tris = Vec::new();
        trigrammes_du_chemin(path, &mut tampon, &mut tris);
        for t in tris {
            self.postings.entry(t).or_default().push(i);
        }
        self.inscrire(h, path.as_bytes(), i);
    }

    /// Mise à jour d'attributs sans changement de nom (taille, mtime…).
    pub fn touch(&mut self, i: u32, meta: EntryMeta) {
        let i = i as usize;
        if i >= self.kinds.len() || !self.alive[i] {
            return;
        }
        self.kinds[i] = meta.kind;
        self.sizes[i] = meta.size;
        self.mtimes[i] = meta.mtime;
    }

    /// Nature ([`KIND_FILE`], [`KIND_DIR`], [`KIND_LINK`]) d'une entrée
    /// indexée.
    pub fn kind_of(&self, path: &str) -> Option<u8> {
        self.indice_de(path.as_bytes())
            .map(|i| self.kinds[i as usize])
    }

    /// Retire une entrée disparue (veille) ; renvoie le nombre d'entrées
    /// retirées. Seul un dossier emporte ses descendants : la nature est
    /// lue dans l'index avant la suppression (le chemin n'existe plus, on
    /// ne peut plus le stat-iser). Un fichier ne coûte qu'une recherche
    /// dans la table, jamais un parcours de l'index.
    pub fn remove(&mut self, path: &str) -> usize {
        let Some(kind) = self.kind_of(path) else {
            return 0;
        };
        self.remove_path(path);
        if kind == KIND_DIR {
            1 + self.remove_prefix(path)
        } else {
            1
        }
    }

    /// Retire tout ce qui se trouve sous `dir` (dossier supprimé ou déplacé
    /// hors d'un volume indexé), `dir` lui-même exclu. Les enfants ont
    /// chacun leur entrée ; un dossier déplacé hors du volume ne génère pas
    /// d'événement par fichier, d'où la purge en bloc. Parcourt le blob une
    /// fois, sans allocation par entrée : réservé aux dossiers (voir
    /// [`Index::remove`]).
    pub fn remove_prefix(&mut self, dir: &str) -> usize {
        let prefix = if dir.ends_with('/') {
            dir.to_string()
        } else {
            format!("{dir}/")
        };
        let sous = prefix.as_bytes();
        let touches: Vec<usize> = (0..self.starts.len())
            .filter(|&i| self.alive[i] && self.chemin_brut(i).starts_with(sous))
            .collect();
        for &i in &touches {
            self.enterrer(i);
        }
        touches.len()
    }

    /// Retire une entrée par chemin (renvoie vrai si elle était indexée).
    /// Pierre tombale : l'entrée est marquée morte et quitte la table des
    /// chemins ; ses postings restent jusqu'à la compaction (la recherche
    /// filtre `alive`), plutôt que des `Vec::remove` en O(longueur) sur
    /// chacun de ses trigrammes.
    pub fn remove_path(&mut self, path: &str) -> bool {
        let Some(i) = self.indice_de(path.as_bytes()) else {
            return false;
        };
        self.enterrer(i as usize);
        true
    }

    /// Pose la pierre tombale de l'entrée vivante `i`.
    fn enterrer(&mut self, i: usize) {
        // copie du chemin (courte) : `desinscrire` emprunte `self` en écriture
        let path = self.chemin_brut(i).to_vec();
        self.desinscrire(empreinte(&path), &path, i as u32);
        self.alive[i] = false;
        self.tombstones += 1;
    }

    /// Recherche : trigrammes du needle → intersection des postings →
    /// vérification exacte → classement heuristique (préfixe de nom d'abord).
    /// Recherche, éventuellement restreinte à certaines natures
    /// ([`KIND_FILE`], [`KIND_DIR`], [`KIND_LINK`]) et à une catégorie
    /// ([`categorie_de`]) — `None` : tout.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
        kinds: Option<&[u8]>,
        cat: Option<u8>,
    ) -> Vec<Hit> {
        self.search_candidates(query, limit, kinds, cat, None)
    }

    pub fn search_in(
        &self,
        query: &str,
        limit: usize,
        kinds: Option<&[u8]>,
        cat: Option<u8>,
        root: &Path,
    ) -> Vec<Hit> {
        self.search_candidates(query, limit, kinds, cat, Some(root))
    }

    fn search_candidates(
        &self,
        query: &str,
        limit: usize,
        kinds: Option<&[u8]>,
        cat: Option<u8>,
        root: Option<&Path>,
    ) -> Vec<Hit> {
        let fq = query.trim().to_lowercase();
        if fq.is_empty() || limit == 0 {
            return Vec::new();
        }
        let path_mode = fq.contains('/');
        // Les trigrammes portent sur les noms : une requête avec « / »
        // s'appuie sur son dernier composant s'il est assez long
        // (« docs/lisez » → trigrammes de « lisez », vérification sur le
        // chemin) ; un préfixe de dossier (« docs/ ») tombe sur le repli
        // linéaire, les noms ne contiennent jamais de « / ».
        let (needle, chemin_seul) = if path_mode {
            match fq.rsplit_once('/') {
                Some((_, tail)) if tail.len() >= MIN_TRIGRAM => (tail.to_string(), false),
                _ => (fq.clone(), true),
            }
        } else {
            (fq.clone(), false)
        };

        let candidats = if !chemin_seul && needle.len() >= MIN_TRIGRAM {
            self.candidats_trigrammes(&needle)
        } else {
            self.candidats_lineaires(&fq, path_mode)
        };

        let mut marques: Vec<(u8, usize, String, Hit)> = Vec::new();
        for i in candidats {
            if !self.alive[i as usize] {
                continue;
            }
            if let Some(ks) = kinds
                && !ks.contains(&self.kinds[i as usize])
            {
                continue;
            }
            if let Some(root) = root {
                let bytes = self.chemin_brut(i as usize);
                let path = Path::new(std::ffi::OsStr::from_bytes(bytes));
                if path == root || !path.starts_with(root) {
                    continue;
                }
            }
            let raw = self.path(i as usize);
            let name = dernier_composant(&raw);
            if let Some(c) = cat
                && categorie_de(&name) != c
            {
                continue;
            }
            let name = dernier_composant(&raw);
            let cible: &str = if path_mode {
                raw.as_ref()
            } else {
                name.as_ref()
            };
            let folded_name = name.to_lowercase();
            if !cible.to_lowercase().contains(&fq) {
                continue;
            }
            let score = score_nom(&folded_name, &needle, path_mode);
            marques.push((score, name.len(), folded_name, self.hit(i as usize)));
        }
        // départage déterministe : score, longueur du nom, ordre alphabétique
        // replié (les ex æquo sont fréquents sur les préfixes courts)
        marques.sort_unstable_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
        marques.truncate(limit);
        marques.into_iter().map(|(_, _, _, h)| h).collect()
    }

    /// Candidats par intersection de postings : on itère la liste du
    /// trigramme le plus rare et on vérifie les autres par dichotomie.
    fn candidats_trigrammes(&self, needle: &str) -> Vec<u32> {
        let tris = trigrammes(needle);
        if tris.is_empty() {
            return Vec::new();
        }
        let mut listes: Vec<&[u32]> = Vec::with_capacity(tris.len());
        for t in &tris {
            match self.postings.get(t) {
                Some(l) if !l.is_empty() => listes.push(l),
                _ => return Vec::new(), // un trigramme absent : rien ne peut correspondre
            }
        }
        listes.sort_by_key(|l| l.len());
        let (premiere, autres) = listes.split_first().expect("au moins une liste");
        let mut out = Vec::new();
        for &i in *premiere {
            // pierre tombale : ne prend pas de place sous le plafond
            if !self.alive[i as usize] {
                continue;
            }
            if autres.iter().all(|l| l.binary_search(&i).is_ok()) {
                out.push(i);
                if out.len() >= MAX_COLLECT {
                    break;
                }
            }
        }
        out
    }

    /// Repli pour les requêtes courtes (< 3 octets) : parcours linéaire
    /// plafonné. Coûteux sur un gros index, mais ces requêtes sont rares.
    fn candidats_lineaires(&self, fq: &str, path_mode: bool) -> Vec<u32> {
        let mut out = Vec::new();
        for i in 0..self.starts.len() {
            if !self.alive[i] {
                continue;
            }
            let raw = self.path(i);
            let name = dernier_composant(&raw);
            let cible: &str = if path_mode {
                raw.as_ref()
            } else {
                name.as_ref()
            };
            if cible.to_lowercase().contains(fq) {
                out.push(i as u32);
                if out.len() >= MAX_COLLECT {
                    break;
                }
            }
        }
        out
    }

    /// Construit le résultat d'un indice.
    fn hit(&self, i: usize) -> Hit {
        let raw = self.path(i);
        Hit {
            name: dernier_composant(&raw).into_owned(),
            path: raw.into_owned(),
            kind: self.kinds[i],
            size: self.sizes[i],
            mtime: self.mtimes[i],
            fs: self
                .volumes
                .get(self.vols[i] as usize)
                .map(|v| v.fs.clone())
                .unwrap_or_default(),
        }
    }

    /// Chemin d'une entrée, lu dans le blob.
    fn path(&self, i: usize) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(self.chemin_brut(i))
    }

    /// Octets du chemin d'une entrée, tels que dans le blob.
    fn chemin_brut(&self, i: usize) -> &[u8] {
        let (s, e) = self.bounds(i);
        &self.blob[s..e]
    }

    fn bounds(&self, i: usize) -> (usize, usize) {
        let s = self.starts[i] as usize;
        let e = if i + 1 < self.starts.len() {
            self.starts[i + 1] as usize
        } else {
            self.blob.len()
        };
        (s, e)
    }
}

/// Dernier composant d'un chemin.
fn dernier_composant(p: &str) -> std::borrow::Cow<'_, str> {
    match p.rfind('/') {
        Some(i) => std::borrow::Cow::Borrowed(&p[i + 1..]),
        None => std::borrow::Cow::Borrowed(p),
    }
}

/// Score de classement : préfixe du nom (0) > début de mot (1) >
/// sous-chaîne du nom (2) > correspondance de chemin seulement (3).
fn score_nom(folded_name: &str, needle: &str, path_mode: bool) -> u8 {
    if path_mode && !folded_name.contains(needle) {
        return 3;
    }
    if folded_name.starts_with(needle) {
        return 0;
    }
    if folded_name
        .bytes()
        .enumerate()
        .any(|(i, b)| b == needle.as_bytes()[0] && (i == 0 || borne(folded_name.as_bytes()[i - 1])))
        && folded_name.contains(needle)
    {
        return 1;
    }
    if folded_name.contains(needle) {
        return 2;
    }
    3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(kind: u8) -> EntryMeta {
        EntryMeta {
            kind,
            size: 42,
            mtime: 1_700_000_000,
            vol: 0,
        }
    }

    fn index_exemple() -> Index {
        let mut idx = Index::new();
        idx.volumes = vec![Volume {
            root: "/home/test".into(),
            fs: "ext4".into(),
        }];
        for (p, k) in [
            ("/home/test/hyprdesk.lua", KIND_FILE),
            ("/home/test/HyprDesk.rs", KIND_FILE),
            ("/home/test/docs/lisez-moi.md", KIND_FILE),
            ("/home/test/docs", KIND_DIR),
            ("/home/test/lien-linux", KIND_LINK),
        ] {
            idx.push(p, meta(k));
        }
        idx
    }

    #[test]
    fn recherche_nom_insensible_a_la_casse() {
        let idx = index_exemple();
        let hits = idx.search("hyprdesk", 10, None, None);
        assert_eq!(hits.len(), 2); // hyprdesk.lua + HyprDesk.rs (ex æquo : préfixes)
        assert_eq!(hits[0].size, 42);
        assert_eq!(hits[0].fs, "ext4");
        let noms: std::collections::HashSet<&str> = hits.iter().map(|h| h.name.as_str()).collect();
        assert!(noms.contains("hyprdesk.lua"));
        assert!(noms.contains("HyprDesk.rs"));
    }

    #[test]
    fn recherche_limitee_au_dossier_avant_le_classement() {
        let mut idx = Index::new();
        idx.push("/home/projet", meta(KIND_DIR));
        idx.push("/home/projet-archive/projet.txt", meta(KIND_FILE));
        idx.push("/home/projet/rapport-projet.md", meta(KIND_FILE));
        let hits = idx.search_in("projet", 1, None, None, Path::new("/home/projet"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "/home/projet/rapport-projet.md");
    }

    #[test]
    fn recherche_prefixe_classe_en_premier() {
        let mut idx = index_exemple();
        // un concurrent qui ne fait que contenir « hy » doit perdre face
        // aux deux préfixes
        idx.push("/home/test/essai-hy.txt", meta(KIND_FILE));
        let hits = idx.search("hy", 10, None, None);
        assert!(hits.iter().any(|h| h.name == "essai-hy.txt"));
        // « HyprDesk.rs » comme « hyprdesk.lua » : préfixes, repliés
        assert!(hits[0].name.to_lowercase().starts_with("hy"));
    }

    #[test]
    fn recherche_par_mot_dans_le_nom() {
        let idx = index_exemple();
        // « moi » commence un mot dans lisez-moi.md
        let hits = idx.search("moi", 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "lisez-moi.md");
    }

    #[test]
    fn recherche_chemin_avec_slash() {
        let idx = index_exemple();
        let hits = idx.search("docs/lisez", 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "/home/test/docs/lisez-moi.md");
        // rien ne correspond dans le nom seul : le slash cible le chemin
        assert!(idx.search("docs/inconnu", 10, None, None).is_empty());
    }

    #[test]
    fn requete_courte_repli_lineaire() {
        let idx = index_exemple();
        let hits = idx.search("md", 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "lisez-moi.md");
    }

    #[test]
    fn suppression_et_compaction() {
        let mut idx = index_exemple();
        assert!(idx.remove_path("/home/test/HyprDesk.rs"));
        assert!(!idx.remove_path("/home/test/absent.rs"));
        assert!(idx.search("HyprDesk.rs", 10, None, None).is_empty());
        assert_eq!(idx.len(), 4);
        // beaucoup de suppressions pour déclencher la compaction
        for i in 0..200 {
            idx.push(&format!("/home/test/tmp{i}.txt"), meta(KIND_FILE));
        }
        for i in 0..200 {
            assert!(idx.remove_path(&format!("/home/test/tmp{i}.txt")));
        }
        assert!(idx.needs_compaction());
        idx.compact();
        assert_eq!(idx.tombstones, 0);
        assert_eq!(idx.len(), 4);
        // l'index reste fonctionnel après compaction
        assert_eq!(idx.search("hyprdesk", 10, None, None).len(), 1);
        assert!(idx.search("lisez", 10, None, None).len() == 1);
    }

    #[test]
    fn prefixe_de_dossier_en_repli_lineaire() {
        let idx = index_exemple();
        // Pas de composant final exploitable (« docs/ ») : repli linéaire sur
        // le chemin. Le dossier « docs » lui-même ne correspond pas (son
        // chemin stocké n'a pas de « / » final), les fichiers dedans oui.
        let hits = idx.search("home/test/docs/", 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "lisez-moi.md");
    }

    #[test]
    fn categories_par_extension() {
        assert_eq!(categorie_de("rapport.pdf"), CAT_DOCUMENTS);
        assert_eq!(categorie_de("PHOTO.JPG"), CAT_IMAGES);
        assert_eq!(categorie_de("film.mkv"), CAT_VIDEOS);
        assert_eq!(categorie_de("installeur.AppImage"), CAT_PROGRAMMES);
        assert_eq!(categorie_de("musique.flac"), CAT_AUDIO);
        assert_eq!(categorie_de("archive.tar.gz"), CAT_ARCHIVES); // dernier suffixe
        assert_eq!(categorie_de("Makefile"), CAT_AUTRES);
        assert_eq!(categorie_de("inconnu.xyz"), CAT_AUTRES);
        // Chaque extension n'appartient qu'à une catégorie, et y revient.
        for (cat, exts) in EXTENSIONS {
            assert_eq!(extensions_de(*cat), *exts);
            for e in *exts {
                assert_eq!(categorie_de(&format!("x.{e}")), *cat, "{e}");
                assert_eq!(*e, e.to_lowercase(), "{e}");
            }
        }
        assert!(extensions_de(CAT_AUTRES).is_empty());
    }

    #[test]
    fn filtre_par_categorie() {
        let idx = index_exemple();
        // l'exemple ne contient que .lua, .rs, .md et un lien
        let hits = idx.search("lisez", 10, None, Some(CAT_DOCUMENTS));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "lisez-moi.md");
        assert!(idx.search("lisez", 10, None, Some(CAT_IMAGES)).is_empty());
        // le filtre de catégorie implique fichiers : le dossier est écarté
        let hits = idx.search("docs", 10, Some(&[KIND_DIR]), Some(CAT_DOCUMENTS));
        assert!(hits.is_empty());
    }

    #[test]
    fn filtre_par_nature() {
        let idx = index_exemple();
        // dossiers seuls
        let hits = idx.search("docs", 10, Some(&[KIND_DIR]), None);
        assert!(hits.iter().all(|h| h.kind == KIND_DIR));
        assert_eq!(hits.len(), 1);
        // fichiers seuls : le dossier « docs » est écarté
        let hits = idx.search("docs", 10, Some(&[KIND_FILE]), None);
        assert!(hits.iter().all(|h| h.kind == KIND_FILE));
        // liens seuls
        let hits = idx.search("linux", 10, Some(&[KIND_LINK]), None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, KIND_LINK);
        // nature sans résultat
        assert!(
            idx.search("hyprdesk", 10, Some(&[KIND_DIR]), None)
                .is_empty()
        );
    }

    #[test]
    fn mise_a_jour_sans_dupliquer() {
        let mut idx = index_exemple();
        idx.push(
            "/home/test/hyprdesk.lua",
            EntryMeta {
                size: 99,
                ..meta(KIND_FILE)
            },
        );
        assert_eq!(idx.len(), 5);
        let hits = idx.search("hyprdesk.lua", 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].size, 99);
    }

    #[test]
    fn suppression_d_un_fichier_sans_purge_de_prefixe() {
        let mut idx = index_exemple();
        // entrée fantôme « sous » un fichier : impossible sur disque, elle
        // ne survit que si la suppression du fichier ne purge aucun préfixe
        idx.push("/home/test/hyprdesk.lua/fantome", meta(KIND_FILE));
        assert_eq!(idx.kind_of("/home/test/hyprdesk.lua"), Some(KIND_FILE));
        assert_eq!(idx.remove("/home/test/hyprdesk.lua"), 1);
        assert_eq!(idx.kind_of("/home/test/hyprdesk.lua"), None);
        assert_eq!(idx.search("fantome", 10, None, None).len(), 1);
        // chemin inconnu : rien, et surtout pas de purge
        assert_eq!(idx.remove("/home/test/absent"), 0);
        assert_eq!(idx.search("fantome", 10, None, None).len(), 1);
    }

    #[test]
    fn suppression_d_un_dossier_emporte_ses_enfants() {
        let mut idx = index_exemple();
        idx.push("/home/test/docs/sous/profond.txt", meta(KIND_FILE));
        // voisin au nom proche : hors du sous-arbre
        idx.push("/home/test/docs-bis.txt", meta(KIND_FILE));
        let avant = idx.len();
        // docs + lisez-moi.md + sous/profond.txt (sous/ n'a pas d'entrée)
        assert_eq!(idx.remove("/home/test/docs"), 3);
        assert_eq!(idx.len(), avant - 3);
        assert!(idx.search("lisez", 10, None, None).is_empty());
        assert!(idx.search("profond", 10, None, None).is_empty());
        assert_eq!(idx.search("docs-bis", 10, None, None).len(), 1);
    }

    #[test]
    fn pierre_tombale_sans_toucher_aux_postings() {
        let mut idx = index_exemple();
        let postings_avant: usize = idx.postings.values().map(Vec::len).sum();
        assert!(idx.remove_path("/home/test/hyprdesk.lua"));
        let postings_apres: usize = idx.postings.values().map(Vec::len).sum();
        assert_eq!(postings_avant, postings_apres);
        let hits = idx.search("hyprdesk", 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "HyprDesk.rs");
        // recréé : nouvelle entrée, retrouvée
        idx.push("/home/test/hyprdesk.lua", meta(KIND_FILE));
        assert_eq!(idx.search("hyprdesk", 10, None, None).len(), 2);
        assert_eq!(idx.len(), 5);
    }

    #[test]
    fn collision_d_empreintes_resolue() {
        let mut idx = index_exemple();
        let a = b"/home/test/hyprdesk.lua";
        let b = b"/home/test/HyprDesk.rs";
        let ia = idx.indice_de(a).expect("a");
        let ib = idx.indice_de(b).expect("b");
        // même empreinte forcée pour deux chemins distincts
        idx.by_path.clear();
        idx.inscrire(7, a, ia);
        idx.inscrire(7, b, ib);
        assert_eq!(idx.chercher(7, a), Some(ia));
        assert_eq!(idx.chercher(7, b), Some(ib));
        idx.desinscrire(7, a, ia);
        assert_eq!(idx.chercher(7, a), None);
        assert_eq!(idx.chercher(7, b), Some(ib));
        idx.desinscrire(7, b, ib);
        assert_eq!(idx.chercher(7, b), None);
        assert!(idx.collisions.is_empty());
    }

    #[test]
    fn requete_vide_et_limites() {
        let idx = index_exemple();
        assert!(idx.search("", 10, None, None).is_empty());
        assert!(idx.search("   ", 10, None, None).is_empty());
        assert_eq!(idx.search("hyprdesk", 1, None, None).len(), 1);
    }

    fn lot_de(entrees: &[(&str, u8)]) -> Lot {
        let mut l = Lot::default();
        for (p, k) in entrees {
            l.pousser(p, meta(*k));
        }
        l
    }

    fn chemins(idx: &Index, q: &str) -> Vec<String> {
        let mut v: Vec<String> = idx
            .search(q, 100, None, None)
            .into_iter()
            .map(|h| h.path)
            .collect();
        v.sort();
        v
    }

    #[test]
    fn releve_sur_place_retire_les_absents_et_garde_la_veille() {
        let mut idx = index_exemple();
        idx.debut_releve();
        // le parcours revoit deux entrées (dont une modifiée) et en trouve
        // une nouvelle
        idx.pousser_lot(&lot_de(&[
            ("/home/test/hyprdesk.lua", KIND_FILE),
            ("/home/test/docs", KIND_DIR),
            ("/home/test/nouveau-hyprdesk.txt", KIND_FILE),
        ]));
        // la veille crée un fichier pendant le scan : il n'est pas retiré
        idx.push("/home/test/docs/pendant-le-scan.md", meta(KIND_FILE));
        // pas de compaction tant que le relevé est ouvert
        assert!(!idx.needs_compaction());
        assert!(idx.en_releve());
        let retirees = idx.fin_releve(vec![Volume {
            root: "/home/test".into(),
            fs: "btrfs".into(),
        }]);
        // HyprDesk.rs, lisez-moi.md et lien-linux n'ont pas été revus
        assert_eq!(retirees, 3);
        assert!(!idx.en_releve());
        assert_eq!(idx.len(), 4);
        assert_eq!(
            chemins(&idx, "hyprdesk"),
            ["/home/test/hyprdesk.lua", "/home/test/nouveau-hyprdesk.txt"]
        );
        assert_eq!(
            chemins(&idx, "pendant"),
            ["/home/test/docs/pendant-le-scan.md"]
        );
        assert!(chemins(&idx, "lisez").is_empty());
        assert_eq!(idx.volumes()[0].fs, "btrfs");
        // sans relevé ouvert, la fin ne retire rien
        assert_eq!(idx.fin_releve(Vec::new()), 0);
    }

    #[test]
    fn compaction_sur_place_renumerote_tout() {
        let mut idx = Index::new();
        for i in 0..300 {
            idx.push(
                &format!("/v/dossier{}/fichier-{i}.txt", i % 7),
                EntryMeta {
                    kind: KIND_FILE,
                    size: i,
                    mtime: i as i64,
                    vol: 0,
                },
            );
        }
        for i in (0..300).filter(|i| i % 3 != 0) {
            assert!(idx.remove_path(&format!("/v/dossier{}/fichier-{i}.txt", i % 7)));
        }
        assert!(idx.compact());
        assert!(!idx.compact()); // plus rien à faire
        assert_eq!(idx.len(), 100);
        assert_eq!(idx.starts.len(), 100);
        assert!(idx.alive.iter().all(|&a| a));
        // postings triées, toutes vers des entrées existantes
        for l in idx.postings.values() {
            assert!(!l.is_empty());
            assert!(l.windows(2).all(|w| w[0] < w[1]));
            assert!(l.iter().all(|&i| (i as usize) < idx.starts.len()));
        }
        for i in (0..300).step_by(3) {
            let p = format!("/v/dossier{}/fichier-{i}.txt", i % 7);
            assert_eq!(idx.kind_of(&p), Some(KIND_FILE), "{p}");
            let hits = idx.search(&format!("fichier-{i}.txt"), 5, None, None);
            assert_eq!(hits.len(), 1, "{p}");
            assert_eq!((hits[0].path.as_str(), hits[0].size), (p.as_str(), i));
        }
        assert_eq!(idx.kind_of("/v/dossier1/fichier-1.txt"), None);
        // l'index compacté reste vivant : ajout, retrait
        idx.push("/v/apres.txt", meta(KIND_FILE));
        assert_eq!(idx.search("apres", 5, None, None).len(), 1);
        assert!(idx.remove_path("/v/dossier0/fichier-0.txt"));
    }

    #[test]
    fn depuis_lots_comme_par_ajouts() {
        let entrees = [
            ("/home/test/hyprdesk.lua", KIND_FILE),
            ("/home/test/HyprDesk.rs", KIND_FILE),
            ("/home/test/docs", KIND_DIR),
            ("/home/test/docs/lisez-moi.md", KIND_FILE),
            ("/home/test/Ωmega-ΣΑΣ.txt", KIND_FILE),
        ];
        let volumes = vec![Volume {
            root: "/home/test".into(),
            fs: "ext4".into(),
        }];
        let lots = vec![
            lot_de(&entrees[..2]),
            lot_de(&entrees[2..]),
            // racines imbriquées : la même entrée revue, pas de doublon
            lot_de(&entrees[..1]),
        ];
        let idx = Index::depuis_lots(lots, volumes.clone());
        let reference = Index::build(
            entrees.iter().map(|(p, k)| (p.to_string(), meta(*k))),
            volumes,
        );
        assert_eq!(idx.len(), 5);
        for q in ["hyprdesk", "lisez", "docs", "σασ", "ΣΑΣ", "ΩMEGA", "md"] {
            assert_eq!(chemins(&idx, q), chemins(&reference, q), "{q}");
        }
        // « ΣΑΣ.txt » se replie en « σασ.txt » (le point est ignorable, suivi
        // d'une lettre : pas de sigma final)
        assert_eq!(chemins(&idx, "σασ").len(), 1);
    }

    #[test]
    fn postings_a_taille_exacte_apres_chargement() {
        let src = index_exemple();
        let n = src.starts.len();
        let (s, e) = (src.blob.clone(), src.starts.clone());
        let idx = Index::from_parts(
            s,
            e,
            src.kinds.clone(),
            src.sizes.clone(),
            src.mtimes.clone(),
            src.vols.clone(),
            src.volumes.clone(),
        );
        assert_eq!(idx.len(), n);
        for (t, l) in &idx.postings {
            assert_eq!(l.capacity(), l.len(), "{t:?}");
            assert_eq!(Some(l), src.postings.get(t));
        }
        assert_eq!(idx.postings.len(), src.postings.len());
    }
}
