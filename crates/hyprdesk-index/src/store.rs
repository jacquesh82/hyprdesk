//! Persistance de l'index : snapshot binaire compressé.
//!
//! Format « HDI1 » : volumes, blob des chemins, métadonnées par entrée —
//! rien de dérivé (les postings sont reconstruites au chargement, une seule
//! représentation du même invariant). Le tout passe à la moulinette gzip et
//! s'écrit de façon atomique (fichier temporaire puis renommage) : un crash
//! laisse l'ancien snapshot intact, un snapshot corrompu renvoie à un
//! simple rescan.

use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use thiserror::Error;

use super::index::{Index, Volume};

/// Étiquette de format ; un changement cassant passera en « HDI2 ».
const MAGIC: &[u8; 4] = b"HDI1";
const VERSION: u32 = 1;

/// Erreurs de chargement du snapshot.
#[derive(Debug, Error)]
pub enum StoreError {
    /// Pas encore de snapshot (premier lancement).
    #[error("aucun snapshot")]
    Absent,
    /// Snapshot illisible ou d'une autre époque.
    #[error("snapshot corrompu : {0}")]
    Corrupt(String),
    /// Erreur d'entrée/sortie.
    #[error("E/S : {0}")]
    Io(#[from] std::io::Error),
}

impl StoreError {
    /// Vrai si c'est juste « pas de snapshot encore ».
    pub fn is_absent(&self) -> bool {
        matches!(self, StoreError::Absent)
    }
}

/// `$XDG_CACHE_HOME/hyprdesk/index/` (défaut `~/.cache`), ou
/// `HYPRDESK_INDEX_DIR` s'il est posé : l'index d'une session imbriquée
/// garde là son propre état ([`dossier_imbrique`]).
pub fn snapshot_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("HYPRDESK_INDEX_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    cache_hyprdesk().join("index")
}

/// État de l'index d'une session Hyprland imbriquée, à part de celui de la
/// vraie session : `$XDG_CACHE_HOME/hyprdesk/index-imbrique/`.
pub fn dossier_imbrique() -> PathBuf {
    cache_hyprdesk().join("index-imbrique")
}

fn cache_hyprdesk() -> PathBuf {
    let base = match std::env::var_os("XDG_CACHE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let mut p = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/tmp"));
            p.push(".cache");
            p
        }
    };
    base.join("hyprdesk")
}

/// Chemin du snapshot.
pub fn snapshot_path() -> PathBuf {
    snapshot_dir().join("snapshot.bin")
}

/// Base de l'index sur fichier (MLG-501, [`crate::disque`]).
pub fn chemin_base() -> PathBuf {
    snapshot_dir().join("base.hdb")
}

/// Base d'un scan parti de zéro (aucune sauvegarde utilisable), tant qu'il
/// n'est pas fini : la sauvegarde précédente reste intacte jusqu'à ce que
/// la nouvelle base, complète, la remplace (MLG-523).
pub fn chemin_construction() -> PathBuf {
    snapshot_dir().join(NOM_CONSTRUCTION)
}

const NOM_CONSTRUCTION: &str = "base-construction.hdb";

/// Recouvrement de la base d'un scan parti de zéro, écrit à chaque point
/// de reprise (MLG-551).
pub fn chemin_recouvrement_construction() -> PathBuf {
    snapshot_dir().join("overlay-construction.bin")
}

/// Index partiel d'un scan parti de zéro encore tenu en mémoire, écrit à
/// chaque point de reprise (MLG-551).
pub fn chemin_snapshot_construction() -> PathBuf {
    snapshot_dir().join("snapshot-construction.bin")
}

/// Point de reprise d'un scan interrompu (MLG-551, [`crate::reprise`]).
pub fn chemin_reprise() -> PathBuf {
    snapshot_dir().join("reprise.bin")
}

/// Sauvegarde l'index partiel d'un scan parti de zéro, à côté de la
/// sauvegarde (qu'il ne remplace pas avant d'être complet) : le
/// recouvrement de sa base sur fichier, ou tout l'index s'il est en
/// mémoire. Renvoie le fichier écrit.
pub fn save_construction(index: &Index) -> std::io::Result<PathBuf> {
    preparer_dossier()?;
    if index.sur_disque() {
        let p = chemin_recouvrement_construction();
        save_recouvrement_to(&p, index)?;
        let _ = fs::remove_file(chemin_snapshot_construction());
        Ok(p)
    } else {
        let p = chemin_snapshot_construction();
        save_to(&p, index)?;
        let _ = fs::remove_file(chemin_recouvrement_construction());
        let _ = fs::remove_file(chemin_construction());
        Ok(p)
    }
}

/// Relit l'index partiel d'un scan parti de zéro ([`save_construction`]).
pub fn load_construction() -> Result<Index, StoreError> {
    let base = chemin_construction();
    if base.exists() {
        return load_disque(&base, &chemin_recouvrement_construction());
    }
    load_from(&chemin_snapshot_construction())
}

/// Retire le point de reprise et l'index partiel d'un scan parti de zéro
/// (scan fini, ou point inutilisable). La base de construction promue
/// en `base.hdb` n'est plus là.
pub fn retirer_reprise() {
    for p in [
        chemin_reprise(),
        chemin_construction(),
        chemin_recouvrement_construction(),
        chemin_snapshot_construction(),
    ] {
        let _ = fs::remove_file(p);
    }
}

/// Fichiers d'un scan parti de zéro, retirés au démarrage faute de point
/// de reprise pour les reprendre.
const NOMS_CONSTRUCTION: [&str; 3] = [
    NOM_CONSTRUCTION,
    "overlay-construction.bin",
    "snapshot-construction.bin",
];

/// Recouvrement d'un index sur fichier : ce que la veille a changé depuis
/// l'écriture de la base.
pub fn chemin_recouvrement() -> PathBuf {
    snapshot_dir().join("overlay.bin")
}

/// Crée le dossier de l'index. Les chemins de tout le home (et des
/// supports indexés) : dossier fermé aux autres comptes, même si le home
/// est lisible.
pub fn preparer_dossier() -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = snapshot_dir();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    Ok(())
}

/// Sauvegarde l'index au chemin par défaut (écriture atomique) : le
/// snapshot d'un index en mémoire, ou le seul recouvrement d'un index sur
/// fichier (sa base est déjà écrite). Les fichiers de l'autre mode sont
/// retirés.
pub fn save(index: &Index) -> std::io::Result<()> {
    preparer_dossier()?;
    if index.sur_disque() {
        save_recouvrement_to(&chemin_recouvrement(), index)?;
        let _ = fs::remove_file(snapshot_path());
    } else {
        save_to(&snapshot_path(), index)?;
        let _ = fs::remove_file(chemin_base());
        let _ = fs::remove_file(chemin_recouvrement());
    }
    Ok(())
}

/// Étiquette du recouvrement.
const MAGIC_REC: &[u8; 4] = b"HDO1";

/// Écrit le recouvrement d'un index sur fichier : identifiant de sa base,
/// entrées de la base retirées, attributs retouchés, puis la partie en
/// mémoire au format du snapshot. Petit : la veille d'une session.
pub fn save_recouvrement_to(path: &std::path::Path, index: &Index) -> std::io::Result<()> {
    crate::systeme::write_private_avec(path, |f| {
        let gz = GzEncoder::new(BufWriter::with_capacity(1 << 16, f), Compression::default());
        let mut w = BufWriter::with_capacity(1 << 16, gz);
        w.write_all(MAGIC_REC)?;
        w.write_all(&VERSION.to_le_bytes())?;
        let (ident, mortes, retouches) = match &index.base {
            Some(b) => (
                b.base.ident,
                (0..b.base.len())
                    .filter(|&i| crate::index::bit(&b.mortes, i))
                    .map(|i| i as u32)
                    .collect::<Vec<_>>(),
                b.retouches
                    .iter()
                    .map(|(i, m)| (*i, *m))
                    .collect::<Vec<_>>(),
            ),
            None => (0, Vec::new(), Vec::new()),
        };
        w.write_all(&ident.to_le_bytes())?;
        w.write_all(&(mortes.len() as u64).to_le_bytes())?;
        for i in &mortes {
            w.write_all(&i.to_le_bytes())?;
        }
        w.write_all(&(retouches.len() as u64).to_le_bytes())?;
        for (i, m) in &retouches {
            w.write_all(&i.to_le_bytes())?;
            w.write_all(&[m.kind, m.vol])?;
            w.write_all(&m.size.to_le_bytes())?;
            w.write_all(&(m.mtime as u64).to_le_bytes())?;
        }
        encoder(index, &mut w)?;
        let gz = w.into_inner().map_err(|e| e.into_error())?;
        gz.finish()?.flush()
    })
}

/// Charge un index sur fichier : la base projetée, et son recouvrement
/// s'il est le sien. Un recouvrement d'une autre base (arrêt entre
/// l'écriture d'une base fusionnée et celle de son recouvrement) est
/// ignoré : la base fusionnée contient déjà tout ce qu'il portait.
pub fn load_disque(base: &std::path::Path, rec: &std::path::Path) -> Result<Index, StoreError> {
    let b = crate::disque::Base::ouvrir(base).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    let mut bv = crate::index::BaseVive::new(b);
    let mut idx = match fs::File::open(rec) {
        Ok(f) => {
            let mut r = BufReader::with_capacity(1 << 16, GzDecoder::new(BufReader::new(f)));
            match lire_recouvrement(&mut r, bv.base.ident, bv.base.len()) {
                Ok(Some((mortes, retouches, idx))) => {
                    for i in mortes {
                        bv.enterrer(i as usize);
                    }
                    bv.retouches = retouches.into_iter().collect();
                    idx
                }
                Ok(None) => Index::new(),
                Err(e) => {
                    tracing::warn!(
                        "{}",
                        crate::tr!("recouvrement de l'index illisible, ignoré : {e}", e = e)
                    );
                    Index::new()
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Index::new(),
        Err(e) => return Err(StoreError::Io(e)),
    };
    if idx.volumes.is_empty() {
        idx.volumes = bv.base.volumes.clone();
    }
    idx.attacher_base(bv, base.to_path_buf());
    Ok(idx)
}

/// Recouvrement lu : `None` s'il appartient à une autre base.
type Recouvrement = (Vec<u32>, Vec<(u32, crate::index::EntryMeta)>, Index);

fn lire_recouvrement(
    r: &mut impl Read,
    ident: u64,
    n_base: usize,
) -> Result<Option<Recouvrement>, String> {
    let es = |e: std::io::Error| e.to_string();
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic).map_err(es)?;
    if &magic != MAGIC_REC || u32_de(r).map_err(es)? != VERSION {
        return Err("étiquette inconnue".into());
    }
    let mut b8 = [0u8; 8];
    r.read_exact(&mut b8).map_err(es)?;
    if u64::from_le_bytes(b8) != ident {
        return Ok(None);
    }
    r.read_exact(&mut b8).map_err(es)?;
    let n = u64::from_le_bytes(b8) as usize;
    if n > n_base {
        return Err(format!("{n} entrées retirées sur {n_base}"));
    }
    let mortes = nombres_de(r, n, u32::from_le_bytes)?;
    r.read_exact(&mut b8).map_err(es)?;
    let n = u64::from_le_bytes(b8) as usize;
    if n > n_base {
        return Err(format!("{n} retouches sur {n_base}"));
    }
    let mut retouches = Vec::with_capacity(n);
    for _ in 0..n {
        let i = u32_de(r).map_err(es)?;
        let mut kv = [0u8; 2];
        r.read_exact(&mut kv).map_err(es)?;
        r.read_exact(&mut b8).map_err(es)?;
        let size = u64::from_le_bytes(b8);
        r.read_exact(&mut b8).map_err(es)?;
        let mtime = u64::from_le_bytes(b8) as i64;
        retouches.push((
            i,
            crate::index::EntryMeta {
                kind: kv[0],
                vol: kv[1],
                size,
                mtime,
            },
        ));
    }
    let idx = lire(r)?;
    std::io::copy(r, &mut std::io::sink()).map_err(es)?;
    Ok(Some((mortes, retouches, idx)))
}

/// Écrit le snapshot dans un fichier précis (utile aux tests). En flux :
/// chaque section passe par gzip vers le fichier temporaire à mesure, sans
/// copie du blob ni tampon du snapshot entier en mémoire (MLG-497 : ~450 Mo
/// de pic à chaque sauvegarde sur un home de 1,6 M entrées).
pub fn save_to(path: &std::path::Path, index: &Index) -> std::io::Result<()> {
    // Fichier 0600 créé à neuf, puis renommage atomique : un crash laisse
    // l'ancien snapshot intact.
    crate::systeme::write_private_avec(path, |f| {
        let gz = GzEncoder::new(BufWriter::with_capacity(1 << 16, f), Compression::default());
        // petites écritures (u32, u64) regroupées avant la compression
        let mut w = BufWriter::with_capacity(1 << 16, gz);
        encoder(index, &mut w)?;
        let gz = w.into_inner().map_err(|e| e.into_error())?;
        gz.finish()?.flush()
    })
}

/// Retire les snapshots à demi écrits (`snapshot.tmp<pid>`) laissés par un
/// démon mort pendant son écriture (arrêté comme doublon, tué par une
/// réinstallation) : plusieurs centaines de Mo que rien d'autre ne reprend
/// (MLG-477). Celui d'un processus vivant reste. L'index partiel d'un scan
/// parti de zéro et interrompu part aussi, sauf s'il a un point de reprise
/// : il sera repris (MLG-523, MLG-551). Appelé par le seul démon de la
/// session, au démarrage, aucun scan n'est en cours. Renvoie le nombre
/// retiré.
pub fn nettoyer_temporaires() -> usize {
    nettoyer_temporaires_dans(&snapshot_dir(), |pid| {
        // SAFETY : signal 0, aucun effet ; ESRCH = processus absent
        let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    })
}

fn nettoyer_temporaires_dans(dir: &std::path::Path, vivant: impl Fn(u32) -> bool) -> usize {
    let Ok(lecture) = fs::read_dir(dir) else {
        return 0;
    };
    let moi = std::process::id();
    let reprise = dir.join("reprise.bin").exists();
    let mut n = 0;
    for e in lecture.flatten() {
        let nom = e.file_name();
        if NOMS_CONSTRUCTION.iter().any(|c| nom == *c) {
            // repris par le scan qui reprend, s'il y a un point (MLG-551)
            if !reprise && fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
            continue;
        }
        let Some(pid) = nom
            .to_str()
            .and_then(|n| {
                [
                    "snapshot.tmp",
                    "base.tmp",
                    "overlay.tmp",
                    "base-construction.tmp",
                    "overlay-construction.tmp",
                    "snapshot-construction.tmp",
                    "reprise.tmp",
                ]
                .iter()
                .find_map(|p| n.strip_prefix(p))
            })
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != moi && !vivant(pid) && fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// Charge l'index par défaut : sur fichier si sa base existe, sinon le
/// snapshot.
pub fn load() -> Result<Index, StoreError> {
    let base = chemin_base();
    if base.exists() {
        return load_disque(&base, &chemin_recouvrement());
    }
    load_from(&snapshot_path())
}

/// Charge un snapshot depuis un fichier précis, en flux : chaque section
/// est décompressée directement dans son tableau définitif (ni le fichier
/// ni le snapshot décompressé ne sont tenus en mémoire, MLG-497).
pub fn load_from(path: &std::path::Path) -> Result<Index, StoreError> {
    let f = fs::File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => StoreError::Absent,
        _ => StoreError::Io(e),
    })?;
    let mut r = BufReader::with_capacity(1 << 16, GzDecoder::new(BufReader::new(f)));
    let idx = lire(&mut r).map_err(StoreError::Corrupt)?;
    // fin du flux : gzip y vérifie sa somme de contrôle
    std::io::copy(&mut r, &mut std::io::sink()).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    Ok(idx)
}

// ——————————————————————— encodage ———————————————————————

fn encoder(index: &Index, out: &mut impl Write) -> std::io::Result<()> {
    // entrées vivantes seulement : le snapshot ne conserve pas les pierres
    // tombales, un chargement repart propre. Plusieurs passes sur l'index,
    // aucune copie.
    let vivantes = || (0..index.starts.len()).filter(|&i| index.alive[i]);
    let n = vivantes().count();
    let blob_len: usize = vivantes()
        .map(|i| {
            let (s, e) = bornes(index, i);
            e - s
        })
        .sum();

    out.write_all(MAGIC)?;
    out.write_all(&VERSION.to_le_bytes())?;

    out.write_all(&(index.volumes.len() as u32).to_le_bytes())?;
    for v in &index.volumes {
        chaine(out, &v.root)?;
        chaine(out, &v.fs)?;
    }

    out.write_all(&(n as u32).to_le_bytes())?;
    out.write_all(&(blob_len as u32).to_le_bytes())?;
    for i in vivantes() {
        let (s, e) = bornes(index, i);
        out.write_all(&index.blob[s..e])?;
    }
    let mut debut = 0u32;
    for i in vivantes() {
        out.write_all(&debut.to_le_bytes())?;
        let (s, e) = bornes(index, i);
        debut += (e - s) as u32;
    }
    for i in vivantes() {
        out.write_all(&[index.kinds[i]])?;
    }
    for i in vivantes() {
        out.write_all(&[index.vols[i]])?;
    }
    for i in vivantes() {
        out.write_all(&index.sizes[i].to_le_bytes())?;
    }
    for i in vivantes() {
        out.write_all(&(index.mtimes[i] as u64).to_le_bytes())?;
    }
    Ok(())
}

fn chaine(out: &mut impl Write, s: &str) -> std::io::Result<()> {
    out.write_all(&(s.len() as u32).to_le_bytes())?;
    out.write_all(s.as_bytes())
}

fn bornes(index: &Index, i: usize) -> (usize, usize) {
    let s = index.starts[i] as usize;
    let e = if i + 1 < index.starts.len() {
        index.starts[i + 1] as usize
    } else {
        index.blob.len()
    };
    (s, e)
}

// ——————————————————————— décodage ———————————————————————

fn lire(r: &mut impl Read) -> Result<Index, String> {
    let es = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => "fin de données inattendue".to_string(),
        _ => e.to_string(),
    };
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic).map_err(es)?;
    if &magic != MAGIC {
        return Err("étiquette inconnue".into());
    }
    let version = u32_de(r).map_err(es)?;
    if version != VERSION {
        return Err(format!("version {version} non gérée"));
    }

    let n_vols = u32_de(r).map_err(es)? as usize;
    if n_vols > 256 {
        return Err(format!("{n_vols} volumes"));
    }
    let mut volumes = Vec::with_capacity(n_vols);
    for _ in 0..n_vols {
        let root = chaine_de(r)?;
        let fs = chaine_de(r)?;
        volumes.push(Volume { root, fs });
    }

    let n = u32_de(r).map_err(es)? as usize;
    let blob_len = u32_de(r).map_err(es)? as usize;
    // un chemin fait au moins un octet : un en-tête qui annonce plus
    // d'entrées que d'octets est corrompu (et ne réserve rien d'absurde)
    if n > blob_len {
        return Err(format!("{n} entrées pour {blob_len} octets"));
    }
    let blob = octets_de(r, blob_len)?;
    let starts: Vec<u32> = nombres_de(r, n, u32::from_le_bytes)?;
    // bornes croissantes, dans le blob : la recherche découpe le blob sans
    // revérifier
    if starts.first().is_some_and(|&s| s != 0)
        || starts.windows(2).any(|w| w[0] > w[1])
        || starts.last().is_some_and(|&s| s as usize > blob_len)
    {
        return Err("débuts de chemins incohérents".into());
    }
    let kinds = octets_de(r, n)?;
    let vols = octets_de(r, n)?;
    let sizes: Vec<u64> = nombres_de(r, n, u64::from_le_bytes)?;
    let mtimes: Vec<i64> = nombres_de(r, n, |b| u64::from_le_bytes(b) as i64)?;
    Ok(Index::from_parts(
        blob, starts, kinds, sizes, mtimes, vols, volumes,
    ))
}

fn u32_de(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn chaine_de(r: &mut impl Read) -> Result<String, String> {
    let n = u32_de(r).map_err(|e| e.to_string())? as usize;
    if n > 64 * 1024 {
        return Err(format!("chaîne de {n} octets"));
    }
    Ok(String::from_utf8_lossy(&octets_de(r, n)?).into_owned())
}

/// `n` octets, lus dans un tableau réservé à sa taille exacte.
fn octets_de(r: &mut impl Read, n: usize) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|e| e.to_string())?;
    r.take(n as u64)
        .read_to_end(&mut v)
        .map_err(|e| e.to_string())?;
    if v.len() != n {
        return Err(format!("fin de données inattendue ({n} octets)"));
    }
    Ok(v)
}

/// `n` nombres de `N` octets (petit-boutistes), lus par paquets dans un
/// tableau réservé à sa taille exacte.
fn nombres_de<T, const N: usize>(
    r: &mut impl Read,
    n: usize,
    conv: impl Fn([u8; N]) -> T,
) -> Result<Vec<T>, String> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|e| e.to_string())?;
    let mut tampon = vec![0u8; N * 8192];
    let mut reste = n;
    while reste > 0 {
        let k = reste.min(8192);
        r.read_exact(&mut tampon[..k * N])
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::UnexpectedEof => "fin de données inattendue".to_string(),
                _ => e.to_string(),
            })?;
        let (paquets, _) = tampon[..k * N].as_chunks::<N>();
        v.extend(paquets.iter().map(|c| conv(*c)));
        reste -= k;
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{EntryMeta, KIND_DIR, KIND_FILE};

    #[test]
    fn temporaires_des_demons_morts_retires() {
        let dir = std::env::temp_dir().join(format!("hd-index-tmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for nom in [
            "snapshot.bin",
            "snapshot.tmp111",
            "snapshot.tmp222",
            "snapshot.tmpx",
            NOM_CONSTRUCTION,
        ] {
            fs::write(dir.join(nom), b"x").unwrap();
        }
        let moi = format!("snapshot.tmp{}", std::process::id());
        fs::write(dir.join(&moi), b"x").unwrap();
        // 222 vit encore : son écriture est peut-être en cours ; la base
        // d'un scan interrompu part (MLG-523)
        assert_eq!(nettoyer_temporaires_dans(&dir, |pid| pid == 222), 2);
        assert!(!dir.join("snapshot.tmp111").exists());
        assert!(!dir.join(NOM_CONSTRUCTION).exists());
        for reste in [
            "snapshot.bin",
            "snapshot.tmp222",
            "snapshot.tmpx",
            moi.as_str(),
        ] {
            assert!(dir.join(reste).exists(), "{reste}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// MLG-551 : l'index partiel d'un scan interrompu reste s'il a un
    /// point de reprise ; ses fichiers à demi écrits partent.
    #[test]
    fn construction_gardee_avec_son_point_de_reprise() {
        let dir = std::env::temp_dir().join(format!("hd-index-rep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for nom in NOMS_CONSTRUCTION.iter().copied().chain([
            "reprise.bin",
            "reprise.tmp111",
            "base-construction.tmp111",
        ]) {
            fs::write(dir.join(nom), b"x").unwrap();
        }
        assert_eq!(nettoyer_temporaires_dans(&dir, |_| false), 2);
        for reste in NOMS_CONSTRUCTION.iter().copied().chain(["reprise.bin"]) {
            assert!(dir.join(reste).exists(), "{reste}");
        }
        // sans point de reprise : plus rien à reprendre
        fs::remove_file(dir.join("reprise.bin")).unwrap();
        assert_eq!(nettoyer_temporaires_dans(&dir, |_| false), 3);
        let _ = fs::remove_dir_all(&dir);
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
            ("/home/test/docs", KIND_DIR),
            ("/home/test/docs/lisez-moi.md", KIND_FILE),
        ] {
            idx.push(
                p,
                EntryMeta {
                    kind: k,
                    size: 1024,
                    mtime: 1_700_000_123,
                    vol: 0,
                },
            );
        }
        idx
    }

    fn chemin_test(nom: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "hyprdesk-index-test-{nom}-{}.bin",
            std::process::id()
        ));
        p
    }

    #[test]
    fn roundtrip_snapshot() {
        let idx = index_exemple();
        let path = chemin_test("roundtrip");
        save_to(&path, &idx).expect("sauvegarde");
        let charge = load_from(&path).expect("chargement");
        let _ = fs::remove_file(&path);

        assert_eq!(charge.len(), 4);
        assert_eq!(charge.volumes().len(), 1);
        assert_eq!(charge.volumes()[0].root, "/home/test");
        assert_eq!(charge.volumes()[0].fs, "ext4");
        // mêmes résultats qu'avant la sauvegarde
        let avant = idx.search("hyprdesk", 10, None, None);
        let apres = charge.search("hyprdesk", 10, None, None);
        assert_eq!(avant, apres);
        let hit = apres
            .iter()
            .find(|h| h.name == "hyprdesk.lua")
            .expect("hyprdesk.lua");
        assert_eq!(hit.path, "/home/test/hyprdesk.lua");
        assert_eq!(hit.size, 1024);
    }

    #[test]
    fn snapshot_oublie_les_entrees_mortes() {
        let mut idx = index_exemple();
        idx.remove_path("/home/test/HyprDesk.rs");
        let path = chemin_test("mortes");
        save_to(&path, &idx).expect("sauvegarde");
        let charge = load_from(&path).expect("chargement");
        let _ = fs::remove_file(&path);
        assert_eq!(charge.len(), 3);
        assert!(charge.search("HyprDesk.rs", 10, None, None).is_empty());
        assert_eq!(charge.search("lisez", 10, None, None).len(), 1);
    }

    #[test]
    fn snapshot_absent_et_corrompu() {
        assert!(matches!(
            load_from(std::path::Path::new("/tmp/hyprdesk-index-inexistant.bin")),
            Err(StoreError::Absent)
        ));
        let path = chemin_test("corrompu");
        fs::write(&path, b"pas du gzip").expect("écriture");
        assert!(matches!(load_from(&path), Err(StoreError::Corrupt(_))));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn snapshot_tronque_ou_incoherent_refuse() {
        let idx = index_exemple();
        let mut brut = Vec::new();
        encoder(&idx, &mut brut).unwrap();
        let gz = |b: &[u8]| {
            let mut e = GzEncoder::new(Vec::new(), Compression::fast());
            e.write_all(b).unwrap();
            e.finish().unwrap()
        };
        let essai = |nom: &str, b: &[u8]| {
            let path = chemin_test(nom);
            fs::write(&path, gz(b)).unwrap();
            let r = load_from(&path);
            let _ = fs::remove_file(&path);
            r
        };
        assert_eq!(essai("entier", &brut).expect("intact").len(), 4);
        // tronqué au milieu des tailles
        assert!(matches!(
            essai("tronque", &brut[..brut.len() - 5]),
            Err(StoreError::Corrupt(_))
        ));
        // en-tête : plus d'entrées que d'octets de chemins
        let pos_n = 4 + 4 + 4 + (4 + "/home/test".len()) + (4 + "ext4".len());
        let mut faux = brut.clone();
        faux[pos_n..pos_n + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            essai("entete", &faux),
            Err(StoreError::Corrupt(_))
        ));
        // débuts de chemins décroissants
        let blob_len = u32::from_le_bytes(brut[pos_n + 4..pos_n + 8].try_into().unwrap());
        let pos_starts = pos_n + 8 + blob_len as usize;
        let mut faux = brut.clone();
        faux[pos_starts + 4..pos_starts + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            essai("debuts", &faux),
            Err(StoreError::Corrupt(_))
        ));
        // somme de contrôle gzip fausse : refusé aussi
        let path = chemin_test("crc");
        let mut g = gz(&brut);
        let l = g.len();
        g[l - 8] ^= 0xff;
        fs::write(&path, g).unwrap();
        assert!(matches!(load_from(&path), Err(StoreError::Corrupt(_))));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn chemin_par_defaut_dans_le_cache() {
        let p = snapshot_path();
        assert!(
            p.ends_with(
                std::path::Path::new("hyprdesk")
                    .join("index")
                    .join("snapshot.bin")
            )
        );
    }

    /// MLG-551 : un relevé interrompu reprend sur l'index relu de sa
    /// sauvegarde (base, recouvrement avec pierre tombale), et retire à la
    /// fin exactement ce que le parcours n'a revu ni avant ni après.
    #[test]
    fn releve_repris_apres_sauvegarde() {
        let dir = std::env::temp_dir().join(format!("hd-index-releve-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (base, rec) = (dir.join("base.hdb"), dir.join("overlay.bin"));
        let m = EntryMeta {
            kind: KIND_FILE,
            size: 1,
            mtime: 3,
            vol: 0,
        };
        let vols = || {
            vec![Volume {
                root: "/r".into(),
                fs: "ext4".into(),
            }]
        };
        let mut idx = Index::new();
        idx.volumes = vols();
        for n in ["alpha", "bravo", "charlie", "delta"] {
            idx.push(&format!("/r/{n}.txt"), m);
        }
        idx.passer_sur_disque(base.clone()).unwrap();
        for n in ["echo", "foxtrot"] {
            idx.push(&format!("/r/{n}.txt"), m);
        }
        idx.remove_path("/r/echo.txt");
        idx.push("/r/golf.txt", m);

        idx.debut_releve();
        // avant l'arrêt : le parcours a revu alpha, foxtrot, trouvé hotel
        for n in ["alpha", "foxtrot", "hotel"] {
            idx.push(&format!("/r/{n}.txt"), m);
        }
        let marques = idx.marques_releve().unwrap();
        save_recouvrement_to(&rec, &idx).unwrap();

        let mut relu = load_disque(&base, &rec).unwrap();
        // marques d'un autre index : refusées
        let mut autres = marques.clone();
        autres.n_rec += 1;
        assert!(!relu.reprendre_releve(Some(&autres)));
        assert!(!relu.en_releve());
        assert!(relu.reprendre_releve(Some(&marques)));
        // après la reprise : charlie
        relu.push("/r/charlie.txt", m);
        assert_eq!(relu.fin_releve(vols()), 3);
        let noms: Vec<&str> = [
            "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
        ]
        .into_iter()
        .filter(|n| !relu.search(n, 5, None, None).is_empty())
        .collect();
        assert_eq!(noms, ["alpha", "charlie", "foxtrot", "hotel"]);

        // en mémoire, sans base : même chose
        let snap = dir.join("snapshot.bin");
        let mut idx = Index::new();
        idx.volumes = vols();
        for n in ["alpha", "bravo", "charlie"] {
            idx.push(&format!("/r/{n}.txt"), m);
        }
        idx.remove_path("/r/alpha.txt");
        idx.debut_releve();
        idx.push("/r/charlie.txt", m);
        let marques = idx.marques_releve().unwrap();
        save_to(&snap, &idx).unwrap();
        let mut relu = load_from(&snap).unwrap();
        assert!(relu.reprendre_releve(Some(&marques)));
        assert_eq!(relu.fin_releve(vols()), 1);
        assert!(relu.search("bravo", 5, None, None).is_empty());
        assert!(!relu.search("charlie", 5, None, None).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recouvrement_aller_retour() {
        let dir = std::env::temp_dir().join(format!("hd-index-rec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (base, rec) = (dir.join("base.hdb"), dir.join("overlay.bin"));
        let m = |kind, size| EntryMeta {
            kind,
            size,
            mtime: 3,
            vol: 0,
        };
        let mut idx = Index::new();
        idx.volumes = vec![crate::index::Volume {
            root: "/r".into(),
            fs: "ext4".into(),
        }];
        for (p, k) in [
            ("/r/docs", KIND_DIR),
            ("/r/docs/alpha.txt", KIND_FILE),
            ("/r/beta.txt", KIND_FILE),
        ] {
            idx.push(p, m(k, 1));
        }
        idx.passer_sur_disque(base.clone()).unwrap();
        idx.push("/r/beta.txt", m(KIND_FILE, 99));
        idx.push("/r/gamma.txt", m(KIND_FILE, 5));
        idx.remove_path("/r/docs/alpha.txt");
        save_recouvrement_to(&rec, &idx).unwrap();

        let relu = load_disque(&base, &rec).unwrap();
        assert!(relu.sur_disque());
        assert_eq!(relu.len(), 3);
        assert_eq!(relu.volumes()[0].fs, "ext4");
        assert!(relu.search("alpha", 5, None, None).is_empty());
        assert_eq!(relu.search("beta", 5, None, None)[0].size, 99);
        assert_eq!(relu.search("gamma", 5, None, None)[0].size, 5);

        // recouvrement d'une autre base (fusion puis arrêt avant sa
        // sauvegarde) : ignoré, la base fusionnée porte déjà tout
        let mut idx = relu;
        idx.fusionner().unwrap();
        let relu = load_disque(&base, &rec).unwrap();
        assert_eq!(relu.len(), 3);
        assert_eq!(relu.search("beta", 5, None, None)[0].size, 99);
        assert!(relu.search("alpha", 5, None, None).is_empty());
        // recouvrement abîmé : ignoré aussi, la base reste servie
        fs::write(&rec, b"pas un recouvrement").unwrap();
        assert_eq!(load_disque(&base, &rec).unwrap().len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }
}
