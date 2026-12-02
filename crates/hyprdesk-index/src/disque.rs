//! L'index sur fichier (MLG-501) : quand l'index est trop gros au regard
//! de la mémoire, sa base vit dans un fichier projeté (`mmap`) et la
//! recherche l'interroge en place.
//!
//! Format « HDB1 », petit-boutiste, sections alignées sur 8 octets :
//!
//! | section  | contenu                                                   |
//! |----------|-----------------------------------------------------------|
//! | en-tête  | étiquette, version, identifiant, tailles, décalages       |
//! | volumes  | racine et type de FS de chaque volume                     |
//! | blob     | chemins concaténés, **triés** (ordre des octets)          |
//! | débuts   | `u64[n + 1]` : bornes de chaque chemin dans le blob       |
//! | natures, volumes | `u8[n]` chacun                                    |
//! | tailles, dates   | `u64[n]`, `i64[n]`                                |
//! | trigrammes | table triée de `(trigramme, nombre, début)` (16 octets) |
//! | postings | `u32[]` à plat, chaque liste croissante                    |
//!
//! Les entrées triées par chemin rendent la table chemin → indice inutile :
//! un chemin se retrouve par dichotomie, et un dossier et tout son
//! sous-arbre forment une plage contiguë. Rien de ce fichier n'est copié en
//! mémoire : ses pages vivent dans le cache du noyau, qui les reprend sous
//! pression (le cgroup du démon est plafonné, MLG-500) et les relit au
//! besoin.
//!
//! La base est immuable. Les changements de la veille vont au recouvrement
//! en mémoire de [`crate::index::Index`] ; quand il grossit, base et
//! recouvrement sont fusionnés dans un nouveau fichier ([`ecrire`]), écrit
//! en passes successives sur les entrées fusionnées (aucune n'est tenue en
//! mémoire), puis renommé sur l'ancien : un index projeté sur l'ancien
//! fichier garde son inode jusqu'à la bascule.
//!
//! Un fichier corrompu ne fait jamais paniquer : les accès hors bornes
//! rendent des valeurs vides, l'en-tête est vérifié à l'ouverture.

use std::collections::HashMap;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use crate::index::{EntryMeta, Volume};

const MAGIC: &[u8; 4] = b"HDB1";
const VERSION: u32 = 1;
const ENTETE: usize = 128;
/// Octets d'une ligne de la table des trigrammes.
const LIGNE_TRI: usize = 16;

// ——————————————————————— projection ———————————————————————

/// Un fichier projeté en mémoire (`mmap` partagé), démonté à la fin.
pub(crate) struct Carte {
    ptr: *mut u8,
    len: usize,
}

// SAFETY : la projection en lecture n'est jamais modifiée ; celle en
// écriture n'est tenue que par le fil qui écrit le fichier.
unsafe impl Send for Carte {}
unsafe impl Sync for Carte {}

impl Carte {
    fn projeter(f: &std::fs::File, len: usize, ecriture: bool) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;
        if len == 0 {
            return Err(std::io::Error::other("fichier vide"));
        }
        let prot = if ecriture {
            libc::PROT_READ | libc::PROT_WRITE
        } else {
            libc::PROT_READ
        };
        // SAFETY : projection d'un descripteur ouvert, sur sa longueur ;
        // le résultat est vérifié avant usage.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                prot,
                libc::MAP_SHARED,
                f.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self {
            ptr: ptr.cast(),
            len,
        })
    }

    fn octets(&self) -> &[u8] {
        // SAFETY : projection valide de `len` octets jusqu'au Drop.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }

    fn octets_mut(&mut self) -> &mut [u8] {
        // SAFETY : idem, et `&mut self` garantit l'exclusivité.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Carte {
    fn drop(&mut self) {
        // SAFETY : démonte la projection créée par `projeter`.
        unsafe {
            libc::munmap(self.ptr.cast(), self.len);
        }
    }
}

impl std::fmt::Debug for Carte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Carte({} octets)", self.len)
    }
}

// ——————————————————————— lecture ———————————————————————

fn u64_a(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8)
        .map_or(0, |s| u64::from_le_bytes(s.try_into().expect("8 octets")))
}

fn u32_a(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4)
        .map_or(0, |s| u32::from_le_bytes(s.try_into().expect("4 octets")))
}

/// Liste de postings : en mémoire, ou lue dans le fichier.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Liste<'a> {
    Ram(&'a [u32]),
    /// `u32` petit-boutistes, croissants.
    Disque(&'a [u8]),
}

impl Liste<'_> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Liste::Ram(l) => l.len(),
            Liste::Disque(b) => b.len() / 4,
        }
    }

    pub(crate) fn get(&self, k: usize) -> u32 {
        match self {
            Liste::Ram(l) => l[k],
            Liste::Disque(b) => u32_a(b, 4 * k),
        }
    }

    pub(crate) fn contient(&self, x: u32) -> bool {
        match self {
            Liste::Ram(l) => l.binary_search(&x).is_ok(),
            Liste::Disque(_) => {
                let (mut bas, mut haut) = (0, self.len());
                while bas < haut {
                    let m = (bas + haut) / 2;
                    match self.get(m).cmp(&x) {
                        std::cmp::Ordering::Equal => return true,
                        std::cmp::Ordering::Less => bas = m + 1,
                        std::cmp::Ordering::Greater => haut = m,
                    }
                }
                false
            }
        }
    }
}

/// Une base ouverte : le fichier projeté et ses décalages.
#[derive(Debug)]
pub struct Base {
    carte: Carte,
    pub(crate) ident: u64,
    n: usize,
    blob: (usize, usize),
    debuts: usize,
    natures: usize,
    vols: usize,
    tailles: usize,
    dates: usize,
    tris: (usize, usize),
    post: (usize, usize),
    pub(crate) volumes: Vec<Volume>,
}

impl Base {
    /// Ouvre et vérifie l'en-tête d'une base.
    pub fn ouvrir(chemin: &Path) -> std::io::Result<Self> {
        let f = std::fs::File::open(chemin)?;
        let len = f.metadata()?.len() as usize;
        let carte = Carte::projeter(&f, len, false)?;
        Self::depuis(carte).map_err(std::io::Error::other)
    }

    fn depuis(carte: Carte) -> Result<Self, String> {
        let b = carte.octets();
        if b.len() < ENTETE || &b[..4] != MAGIC {
            return Err("étiquette inconnue".into());
        }
        if u32_a(b, 4) != VERSION {
            return Err("version non gérée".into());
        }
        let champ = |k: usize| u64_a(b, 8 + 8 * k) as usize;
        let (ident, n, blob_len, ntri, npost) =
            (u64_a(b, 8), champ(1), champ(2), champ(3), champ(4));
        let (o_vol_txt, o_blob, o_debuts, o_natures, o_vols, o_tailles, o_dates, o_tris, o_post) = (
            champ(5),
            champ(6),
            champ(7),
            champ(8),
            champ(9),
            champ(10),
            champ(11),
            champ(12),
            champ(13),
        );
        // chaque section dans le fichier, à sa taille annoncée
        let dans = |o: usize, l: Option<usize>| {
            l.and_then(|l| o.checked_add(l))
                .is_some_and(|fin| fin <= b.len())
        };
        if !(dans(o_blob, Some(blob_len))
            && dans(o_debuts, n.checked_add(1).and_then(|k| k.checked_mul(8)))
            && dans(o_natures, Some(n))
            && dans(o_vols, Some(n))
            && dans(o_tailles, n.checked_mul(8))
            && dans(o_dates, n.checked_mul(8))
            && dans(o_tris, ntri.checked_mul(LIGNE_TRI))
            && dans(o_post, npost.checked_mul(4)))
            || n > u32::MAX as usize
        {
            return Err("sections hors du fichier".into());
        }
        let mut p = o_vol_txt;
        let nv = u32_a(b, p) as usize;
        p += 4;
        let mut volumes = Vec::new();
        for _ in 0..nv.min(256) {
            let mut chaine = || {
                let l = u32_a(b, p) as usize;
                let s = b.get(p + 4..p + 4 + l).unwrap_or_default();
                p += 4 + l;
                String::from_utf8_lossy(s).into_owned()
            };
            let root = chaine();
            let fs = chaine();
            volumes.push(Volume { root, fs });
        }
        Ok(Self {
            ident,
            n,
            blob: (o_blob, blob_len),
            debuts: o_debuts,
            natures: o_natures,
            vols: o_vols,
            tailles: o_tailles,
            dates: o_dates,
            tris: (o_tris, ntri),
            post: (o_post, npost),
            volumes,
            carte,
        })
    }

    fn b(&self) -> &[u8] {
        self.carte.octets()
    }

    /// Nombre d'entrées (vivantes ou non pour l'index : la base n'en sait
    /// rien).
    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Octets de chemins.
    pub fn octets_chemins(&self) -> usize {
        self.blob.1
    }

    /// Chemin de l'entrée `i` (vide si le fichier ment).
    pub fn chemin(&self, i: usize) -> &[u8] {
        if i >= self.n {
            return &[];
        }
        let s = u64_a(self.b(), self.debuts + 8 * i) as usize;
        let e = u64_a(self.b(), self.debuts + 8 * (i + 1)) as usize;
        if s > e || e > self.blob.1 {
            return &[];
        }
        &self.b()[self.blob.0 + s..self.blob.0 + e]
    }

    pub fn meta(&self, i: usize) -> EntryMeta {
        let b = self.b();
        EntryMeta {
            kind: b.get(self.natures + i).copied().unwrap_or_default(),
            vol: b.get(self.vols + i).copied().unwrap_or_default(),
            size: u64_a(b, self.tailles + 8 * i),
            mtime: u64_a(b, self.dates + 8 * i) as i64,
        }
    }

    /// Premier indice dont le chemin n'est pas avant `cle`.
    fn borne_basse(&self, cle: &[u8]) -> usize {
        let (mut bas, mut haut) = (0, self.n);
        while bas < haut {
            let m = (bas + haut) / 2;
            if self.chemin(m) < cle {
                bas = m + 1;
            } else {
                haut = m;
            }
        }
        bas
    }

    /// Indice d'un chemin, par dichotomie.
    pub fn chercher(&self, path: &[u8]) -> Option<usize> {
        let i = self.borne_basse(path);
        (i < self.n && self.chemin(i) == path).then_some(i)
    }

    /// Indices des chemins qui commencent par `prefixe` : une plage
    /// contiguë dans l'ordre des chemins.
    pub fn plage(&self, prefixe: &[u8]) -> std::ops::Range<usize> {
        let debut = self.borne_basse(prefixe);
        let mut fin = debut;
        while fin < self.n && self.chemin(fin).starts_with(prefixe) {
            fin += 1;
        }
        debut..fin
    }

    /// Liste du trigramme `t`, par dichotomie dans la table.
    pub(crate) fn liste(&self, t: &[u8; 3]) -> Option<Liste<'_>> {
        let cle = cle_tri(t);
        let (o, ntri) = self.tris;
        let b = self.b();
        let (mut bas, mut haut) = (0, ntri);
        while bas < haut {
            let m = (bas + haut) / 2;
            let l = o + m * LIGNE_TRI;
            match u32_a(b, l).cmp(&cle) {
                std::cmp::Ordering::Equal => {
                    let nombre = u32_a(b, l + 4) as usize;
                    let debut = u64_a(b, l + 8) as usize;
                    let (op, npost) = self.post;
                    if debut.checked_add(nombre).is_none_or(|f| f > npost) {
                        return None;
                    }
                    return Some(Liste::Disque(&b[op + 4 * debut..op + 4 * (debut + nombre)]));
                }
                std::cmp::Ordering::Less => bas = m + 1,
                std::cmp::Ordering::Greater => haut = m,
            }
        }
        None
    }

    /// Les entrées dans l'ordre du fichier.
    pub fn entrees(&self) -> impl Iterator<Item = (&[u8], EntryMeta)> + '_ {
        (0..self.n).map(|i| (self.chemin(i), self.meta(i)))
    }
}

fn cle_tri(t: &[u8; 3]) -> u32 {
    (u32::from(t[0]) << 16) | (u32::from(t[1]) << 8) | u32::from(t[2])
}

// ——————————————————————— écriture ———————————————————————

/// Trigrammes du nom d'un chemin, posés dans le tampon.
pub type Trigrammes = dyn Fn(&[u8], &mut Vec<[u8; 3]>);

/// Écrit une base depuis des entrées **triées par chemin et sans
/// doublon**, livrées par `entrees` autant de fois qu'il le faut (une passe
/// par section : rien n'est tenu en mémoire, sinon la table des
/// trigrammes). `trigrammes` donne ceux du nom d'un chemin. Écriture
/// atomique (fichier temporaire 0600, renommage). Renvoie l'identifiant de
/// la base écrite.
pub fn ecrire<'a, I>(
    chemin: &Path,
    entrees: &dyn Fn() -> I,
    trigrammes: &Trigrammes,
    volumes: &[Volume],
) -> std::io::Result<u64>
where
    I: Iterator<Item = (&'a [u8], EntryMeta)>,
{
    // passe 1 : tailles et comptes de trigrammes
    let mut tris = Vec::new();
    let mut comptes: HashMap<[u8; 3], u64> = HashMap::new();
    let (mut n, mut blob_len) = (0usize, 0usize);
    for (p, _) in entrees() {
        n += 1;
        blob_len += p.len();
        trigrammes(p, &mut tris);
        for t in &tris {
            *comptes.entry(*t).or_default() += 1;
        }
    }
    if n > u32::MAX as usize {
        return Err(std::io::Error::other("trop d'entrées pour une base"));
    }
    let mut table: Vec<([u8; 3], u64)> = comptes.into_iter().collect();
    table.sort_unstable_by_key(|(t, _)| cle_tri(t));
    let npost: u64 = table.iter().map(|(_, c)| c).sum();

    let mut vol_txt = Vec::new();
    vol_txt.extend_from_slice(&(volumes.len() as u32).to_le_bytes());
    for v in volumes {
        for s in [&v.root, &v.fs] {
            vol_txt.extend_from_slice(&(s.len() as u32).to_le_bytes());
            vol_txt.extend_from_slice(s.as_bytes());
        }
    }
    let aligne = |o: usize| o.div_ceil(8) * 8;
    let o_vol_txt = ENTETE;
    let o_blob = o_vol_txt + vol_txt.len();
    let o_debuts = aligne(o_blob + blob_len);
    let o_natures = o_debuts + 8 * (n + 1);
    let o_vols = o_natures + n;
    let o_tailles = aligne(o_vols + n);
    let o_dates = o_tailles + 8 * n;
    let o_tris = o_dates + 8 * n;
    let o_post = o_tris + LIGNE_TRI * table.len();
    let total = o_post + 4 * npost as usize;
    let ident = identifiant();

    crate::systeme::write_private_avec(chemin, |f| {
        f.set_len(total as u64)?;
        {
            let mut w = BufWriter::with_capacity(1 << 16, &mut *f);
            let mut entete = Vec::with_capacity(ENTETE);
            entete.extend_from_slice(MAGIC);
            entete.extend_from_slice(&VERSION.to_le_bytes());
            for v in [
                ident,
                n as u64,
                blob_len as u64,
                table.len() as u64,
                npost,
                o_vol_txt as u64,
                o_blob as u64,
                o_debuts as u64,
                o_natures as u64,
                o_vols as u64,
                o_tailles as u64,
                o_dates as u64,
                o_tris as u64,
                o_post as u64,
            ] {
                entete.extend_from_slice(&v.to_le_bytes());
            }
            entete.resize(ENTETE, 0);
            w.write_all(&entete)?;
            w.write_all(&vol_txt)?;
            for (p, _) in entrees() {
                w.write_all(p)?;
            }
            w.seek(SeekFrom::Start(o_debuts as u64))?;
            let mut d = 0u64;
            w.write_all(&d.to_le_bytes())?;
            for (p, _) in entrees() {
                d += p.len() as u64;
                w.write_all(&d.to_le_bytes())?;
            }
            for (_, m) in entrees() {
                w.write_all(&[m.kind])?;
            }
            for (_, m) in entrees() {
                w.write_all(&[m.vol])?;
            }
            w.seek(SeekFrom::Start(o_tailles as u64))?;
            for (_, m) in entrees() {
                w.write_all(&m.size.to_le_bytes())?;
            }
            for (_, m) in entrees() {
                w.write_all(&(m.mtime as u64).to_le_bytes())?;
            }
            let mut debut = 0u64;
            for (t, c) in &table {
                w.write_all(&cle_tri(t).to_le_bytes())?;
                w.write_all(&(*c as u32).to_le_bytes())?;
                w.write_all(&debut.to_le_bytes())?;
                debut += c;
            }
            w.flush()?;
        }
        // postings : chaque entrée écrit son indice à la position courante
        // de chacun de ses trigrammes, par la projection du fichier (ses
        // pages sales repartent au disque, rien en mémoire anonyme)
        if npost > 0 {
            let mut curseurs: HashMap<[u8; 3], u64> = HashMap::with_capacity(table.len());
            let mut debut = 0u64;
            for (t, c) in &table {
                curseurs.insert(*t, debut);
                debut += c;
            }
            let mut carte = Carte::projeter(f, total, true)?;
            let post = &mut carte.octets_mut()[o_post..];
            for (i, (p, _)) in entrees().enumerate() {
                trigrammes(p, &mut tris);
                for t in &tris {
                    if let Some(k) = curseurs.get_mut(t) {
                        let o = 4 * *k as usize;
                        post[o..o + 4].copy_from_slice(&(i as u32).to_le_bytes());
                        *k += 1;
                    }
                }
            }
        }
        Ok(())
    })?;
    Ok(ident)
}

/// Identifiant d'une base : relie le recouvrement sauvegardé à la base
/// dont il dépend.
fn identifiant() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    (t ^ (u64::from(std::process::id()) << 32)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{KIND_DIR, KIND_FILE};

    fn tris_simples(p: &[u8], out: &mut Vec<[u8; 3]>) {
        out.clear();
        let nom = p.rsplit(|b| *b == b'/').next().unwrap_or_default();
        out.extend(nom.windows(3).map(|w| [w[0], w[1], w[2]]));
        out.sort_unstable();
        out.dedup();
    }

    fn base_test(nom: &str, entrees: &[(&str, u8, u64)]) -> (std::path::PathBuf, Base) {
        let chemin =
            std::env::temp_dir().join(format!("hdb-test-{nom}-{}.hdb", std::process::id()));
        let v: Vec<(Vec<u8>, EntryMeta)> = entrees
            .iter()
            .map(|(p, k, s)| {
                (
                    p.as_bytes().to_vec(),
                    EntryMeta {
                        kind: *k,
                        size: *s,
                        mtime: -5,
                        vol: 1,
                    },
                )
            })
            .collect();
        ecrire(
            &chemin,
            &|| v.iter().map(|(p, m)| (p.as_slice(), *m)),
            &tris_simples,
            &[Volume {
                root: "/r".into(),
                fs: "ext4".into(),
            }],
        )
        .expect("écriture");
        let b = Base::ouvrir(&chemin).expect("ouverture");
        (chemin, b)
    }

    #[test]
    fn aller_retour_et_dichotomies() {
        let (chemin, b) = base_test(
            "aller",
            &[
                ("/r/a", KIND_DIR, 0),
                ("/r/a/abcd.txt", KIND_FILE, 10),
                ("/r/a/zbcd", KIND_FILE, 11),
                ("/r/ab", KIND_FILE, 12),
                ("/r/b", KIND_FILE, 13),
            ],
        );
        assert_eq!(b.len(), 5);
        assert_eq!(b.volumes[0].fs, "ext4");
        assert_eq!(b.chemin(1), b"/r/a/abcd.txt");
        assert_eq!(b.meta(2).size, 11);
        assert_eq!(b.meta(2).mtime, -5);
        assert_eq!(b.meta(2).vol, 1);
        assert_eq!(b.chercher(b"/r/ab"), Some(3));
        assert_eq!(b.chercher(b"/r/abc"), None);
        // sous-arbre de /r/a : contigu, sans /r/ab
        assert_eq!(b.plage(b"/r/a/"), 1..3);
        // « bcd » : dans abcd.txt et zbcd
        let l = b.liste(b"bcd").expect("liste");
        assert_eq!((0..l.len()).map(|k| l.get(k)).collect::<Vec<_>>(), [1, 2]);
        assert!(l.contient(2) && !l.contient(3));
        assert!(b.liste(b"xyz").is_none());
        assert_eq!(b.chemin(99), b"");
        let _ = std::fs::remove_file(chemin);
    }

    #[test]
    fn base_vide_et_fichier_corrompu() {
        let (chemin, b) = base_test("vide", &[]);
        assert_eq!(b.len(), 0);
        assert_eq!(b.chercher(b"/x"), None);
        drop(b);
        // tronqué : les sections débordent, refusé sans paniquer
        let octets = std::fs::read(&chemin).unwrap();
        std::fs::write(&chemin, &octets[..ENTETE - 1]).unwrap();
        assert!(Base::ouvrir(&chemin).is_err());
        let (chemin2, b) = base_test("tronque", &[("/r/abc", KIND_FILE, 1)]);
        drop(b);
        let octets = std::fs::read(&chemin2).unwrap();
        std::fs::write(&chemin2, &octets[..octets.len() - 2]).unwrap();
        assert!(Base::ouvrir(&chemin2).is_err());
        let _ = std::fs::remove_file(chemin);
        let _ = std::fs::remove_file(chemin2);
    }
}
