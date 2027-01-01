//! Informations en onglets (MLG-732) : ce que contient une sélection, type
//! par type ; ses droits, à ajuster ; sa compression transparente (Btrfs).
//!
//! Rien ici ne touche à l'interface : la fenêtre Informations lit l'état
//! [`Info`] du navigateur, les calculs tournent hors du fil de l'interface.

use crate::{
    fs::cancelled,
    occupancy::{Child, Occupancy, Share, Tally},
};
use std::{
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// Les onglets de la fenêtre Informations, dans leur ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    General,
    Contents,
    Permissions,
    Compression,
    Backup,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Contents => "Contents",
            Page::Permissions => "Access rights",
            Page::Compression => "Compression",
            Page::Backup => "Backup",
        }
    }
}

/// Ce que la fenêtre Informations retient entre deux images : l'onglet,
/// les droits en cours de retouche, le contenu d'une sélection multiple et
/// l'état de compression, tous pour la sélection `paths`.
#[derive(Debug, Default)]
pub struct Info {
    pub page: Page,
    pub paths: Vec<PathBuf>,
    /// Droits retouchés (bits 0o777), et ceux d'origine.
    pub mode: u32,
    pub original: u32,
    /// Les éléments n'ont pas tous les mêmes droits.
    pub mixed: bool,
    /// Appliquer aussi au contenu des dossiers.
    pub recursive: bool,
    pub busy: bool,
    /// Le compte rendu du dernier geste : Ok (fait) ou Err (refusé).
    pub message: Option<Result<String, String>>,
    /// Contenu d'une sélection multiple ; `None` pendant le calcul.
    pub summary: Option<Occupancy>,
    pub generation: u64,
    pub cancel: Option<crate::fs::Cancel>,
    pub compression: Option<Compression>,
    /// Propriétaire et groupe du premier élément : « jacques (1000) ».
    pub owner: String,
    pub group: String,
}

impl Info {
    /// Repart de la sélection `paths` : droits du premier élément, rien de
    /// retouché, compression relue. L'onglet reste.
    pub fn reset(&mut self, paths: Vec<PathBuf>) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let metas: Vec<_> = paths
            .iter()
            .filter_map(|path| std::fs::symlink_metadata(path).ok())
            .collect();
        let modes: Vec<u32> = metas.iter().map(|meta| meta.mode() & 0o777).collect();
        let named = |name: Option<String>, id: u32| match name {
            Some(name) => format!("{name} ({id})"),
            None => id.to_string(),
        };
        let (owner, group) = metas.first().map_or_else(Default::default, |meta| {
            (
                named(user_name(meta.uid()), meta.uid()),
                named(group_name(meta.gid()), meta.gid()),
            )
        });
        let first = modes.first().copied().unwrap_or(0);
        *self = Self {
            page: self.page,
            mode: first,
            original: first,
            mixed: modes.iter().any(|mode| *mode != first),
            compression: paths.first().map(|path| Compression::probe(path)),
            owner,
            group,
            paths,
            ..Self::default()
        };
    }

    /// Les droits ont été retouchés (ou un dossier est à reprendre).
    pub fn changed(&self) -> bool {
        self.mode != self.original || self.mixed || self.recursive
    }
}

/// `rwxr-x---` : les droits en lettres.
pub fn symbolic(mode: u32) -> String {
    (0..9)
        .map(|i| {
            let bit = 0o400 >> i;
            match (mode & bit != 0, i % 3) {
                (false, _) => '-',
                (true, 0) => 'r',
                (true, 1) => 'w',
                (true, _) => 'x',
            }
        })
        .collect()
}

/// Le nom d'un utilisateur, à défaut son numéro.
pub fn user_name(uid: u32) -> Option<String> {
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out = std::ptr::null_mut();
    // SAFETY: tampons à nous, taille donnée ; `out` dit si l'entrée existe.
    let code = unsafe { libc::getpwuid_r(uid, &mut entry, buf.as_mut_ptr(), buf.len(), &mut out) };
    if code != 0 || out.is_null() {
        return None;
    }
    // SAFETY: `pw_name` pointe dans `buf`, terminé par un nul.
    let name = unsafe { std::ffi::CStr::from_ptr(entry.pw_name) };
    Some(name.to_string_lossy().into_owned())
}

/// Le nom d'un groupe, à défaut son numéro.
pub fn group_name(gid: u32) -> Option<String> {
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut entry: libc::group = unsafe { std::mem::zeroed() };
    let mut out = std::ptr::null_mut();
    // SAFETY: comme `user_name`.
    let code = unsafe { libc::getgrgid_r(gid, &mut entry, buf.as_mut_ptr(), buf.len(), &mut out) };
    if code != 0 || out.is_null() {
        return None;
    }
    // SAFETY: `gr_name` pointe dans `buf`, terminé par un nul.
    let name = unsafe { std::ffi::CStr::from_ptr(entry.gr_name) };
    Some(name.to_string_lossy().into_owned())
}

/// L'utilisateur qui fait tourner HyprFiles.
pub fn me() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Ce que donnent les droits retouchés : combien d'éléments changés, et le
/// premier refus s'il y en a eu.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub changed: u64,
    pub failed: u64,
    pub error: Option<String>,
}

/// Pose les droits `mode` (bits 0o777) sur `paths` ; les bits spéciaux
/// (setuid, setgid, sticky) de chacun restent. `recursive` : le contenu
/// des dossiers aussi — les dossiers prennent `mode`, les fichiers sa
/// lecture et son écriture en gardant leur exécution. Les liens ne sont ni
/// suivis ni changés.
pub fn apply_mode(paths: &[PathBuf], mode: u32, recursive: bool, cancel: &AtomicBool) -> Applied {
    let mut done = Applied::default();
    for path in paths {
        set_mode(path, mode, true, &mut done);
        if recursive
            && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
            && walk(path, mode, cancel, &mut done).is_err()
        {
            break;
        }
    }
    done
}

fn walk(dir: &Path, mode: u32, cancel: &AtomicBool, done: &mut Applied) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            done.failed += 1;
            done.error
                .get_or_insert_with(|| format!("{}: {error}", dir.display()));
            return Ok(());
        }
    };
    for entry in entries.flatten() {
        cancelled(cancel)?;
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        set_mode(&path, mode, kind.is_dir(), done);
        if kind.is_dir() {
            walk(&path, mode, cancel, done)?;
        }
    }
    Ok(())
}

fn set_mode(path: &Path, mode: u32, whole: bool, done: &mut Applied) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    let old = meta.mode() & 0o7777;
    let wanted = if whole {
        (old & 0o7000) | (mode & 0o777)
    } else {
        (old & 0o7111) | (mode & 0o666)
    };
    if wanted == old {
        return;
    }
    match std::fs::set_permissions(path, std::fs::Permissions::from_mode(wanted)) {
        Ok(()) => done.changed += 1,
        Err(error) => {
            done.failed += 1;
            done.error
                .get_or_insert_with(|| format!("{}: {error}", path.display()));
        }
    }
}

/// Ce que contient une sélection de plusieurs éléments, lu comme
/// l'occupation d'un dossier : chaque dossier choisi par la crate commune
/// (cache compris), chaque fichier d'après son nom. Les dossiers choisis
/// sont les « sous-dossiers », les fichiers choisis ceux « posés là ».
/// `None` : abandonné.
pub fn summarize(paths: &[PathBuf], cancel: &AtomicBool) -> Option<Occupancy> {
    use hyprdesk_preview::dirstats::{CATEGORIES, category_of};
    let mut shares: Vec<Share> = crate::occupancy::CATEGORIES
        .iter()
        .map(|category| Share {
            category: (*category).into(),
            size: 0,
            files: 0,
        })
        .collect();
    let mut out = Occupancy {
        computed: crate::occupancy::now(),
        files: 0,
        dirs: 0,
        size: 0,
        categories: Vec::new(),
        children: Vec::new(),
        loose: Tally::default(),
        stop: None,
        too_deep: 0,
        unreadable: 0,
    };
    for path in paths {
        cancelled(cancel).ok()?;
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            out.unreadable += 1;
            continue;
        };
        let name = path.file_name().unwrap_or(path.as_os_str());
        if meta.is_dir() {
            out.dirs += 1;
            let o = match crate::occupancy::load(path, false, cancel) {
                Ok(o) => o,
                Err(crate::occupancy::Failure::Cancelled) => return None,
                Err(crate::occupancy::Failure::Failed(_)) => {
                    out.unreadable += 1;
                    continue;
                }
            };
            out.files += o.files;
            out.dirs += o.dirs;
            out.size += o.size;
            out.too_deep += o.too_deep;
            out.unreadable += o.unreadable;
            if o.stop.is_some() {
                out.stop = o.stop.clone();
            }
            for share in &o.categories {
                if let Some(total) = shares.iter_mut().find(|s| s.category == share.category) {
                    total.size += share.size;
                    total.files += share.files;
                }
            }
            out.children.push(Child {
                name: name.to_string_lossy().into_owned(),
                size: o.size,
                files: o.files,
            });
        } else {
            let size = meta.len();
            let category = category_of(name, size);
            let index = CATEGORIES.iter().position(|c| *c == category).unwrap_or(6);
            shares[index].size += size;
            shares[index].files += 1;
            out.files += 1;
            out.size += size;
            out.loose.size += size;
            out.loose.files += 1;
        }
    }
    out.categories = shares;
    Some(out)
}

/// Les algorithmes que Btrfs sait appliquer à un fichier ou un dossier.
pub const ALGORITHMS: [&str; 3] = ["zstd", "lzo", "zlib"];

const BTRFS_MAGIC: i64 = 0x9123_683E;
const PROPERTY: &str = "btrfs.compression";

/// La compression d'un élément : son système de fichiers, et sur Btrfs, le
/// réglage propre à l'élément et celui du volume (option de montage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compression {
    /// Nom du système de fichiers (« btrfs », « ext4 »…).
    pub fs: String,
    /// Propre à l'élément : `zstd`, `none`… ; `None` : suit le volume.
    pub property: Option<String>,
    /// Option de montage du volume : `zstd:3`… ; `None` : aucune.
    pub volume: Option<String>,
    /// `btrfs` est là pour récrire les données existantes.
    pub tool: bool,
}

impl Compression {
    pub fn probe(path: &Path) -> Self {
        let fs = match rustix::fs::statfs(path) {
            // Les nombres magiques tiennent sur 32 bits, quel que soit le type.
            Ok(stat) => fs_name(i64::from(stat.f_type as u32)),
            Err(_) => "?".into(),
        };
        let btrfs = fs == "btrfs";
        Self {
            property: btrfs.then(|| property(path)).flatten(),
            volume: btrfs
                .then(|| {
                    std::fs::read_to_string("/proc/self/mountinfo")
                        .ok()
                        .and_then(|info| mount_compression(&info, path))
                })
                .flatten(),
            tool: btrfs && btrfs_tool(),
            fs,
        }
    }

    pub fn btrfs(&self) -> bool {
        self.fs == "btrfs"
    }

    /// L'algorithme qui s'applique vraiment : celui de l'élément, sinon
    /// celui du volume, sans son niveau ; `None` : pas de compression.
    pub fn effective(&self) -> Option<&str> {
        let algo = match &self.property {
            Some(algo) => algo.as_str(),
            None => self.volume.as_deref()?,
        };
        let algo = algo.split(':').next().unwrap_or(algo);
        (!algo.is_empty() && !matches!(algo, "none" | "no")).then_some(algo)
    }
}

fn property(path: &Path) -> Option<String> {
    let mut buf = [0u8; 64];
    let n = rustix::fs::getxattr(path, PROPERTY, &mut buf[..]).ok()?;
    let value = String::from_utf8_lossy(&buf[..n]).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

/// Le nom d'un système de fichiers d'après son nombre magique.
fn fs_name(magic: i64) -> String {
    match magic {
        BTRFS_MAGIC => "btrfs",
        0xEF53 => "ext4",
        0x5846_5342 => "xfs",
        0x0102_1994 => "tmpfs",
        0xF2F5_2010 => "f2fs",
        0x2FC1_2FC1 => "zfs",
        0x6969 => "nfs",
        0xFF53_4D42 | 0xFE53_4D42 => "cifs",
        0x6573_5546 => "fuse",
        0x4D44 => "vfat",
        0x2011_BAB0 => "exfat",
        0x5346_544E => "ntfs",
        0x7366_746E => "ntfs3",
        0x794C_7630 => "overlay",
        _ => return format!("{magic:#x}"),
    }
    .into()
}

/// L'option `compress=` (ou `compress-force=`) du montage qui porte
/// `path`, lue dans `/proc/self/mountinfo` : le point de montage le plus
/// long qui le contient.
pub fn mount_compression(mountinfo: &str, path: &Path) -> Option<String> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut best: Option<(usize, Option<String>)> = None;
    for line in mountinfo.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let Some(point) = fields.get(4) else {
            continue;
        };
        let point = unescape(point);
        if !path.starts_with(&point) {
            continue;
        }
        let depth = point.len();
        if best.as_ref().is_some_and(|(longest, _)| *longest > depth) {
            continue;
        }
        let Some(dash) = fields.iter().position(|field| *field == "-") else {
            continue;
        };
        let options = fields.get(dash + 3).copied().unwrap_or("");
        let algo = options.split(',').find_map(|option| {
            option
                .strip_prefix("compress-force=")
                .or_else(|| option.strip_prefix("compress="))
                .map(str::to_owned)
        });
        best = Some((depth, algo));
    }
    best.and_then(|(_, algo)| algo)
}

/// `\040` des points de montage : l'espace (et les autres octets échappés).
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && let Ok(code) = u8::from_str_radix(&field[i + 1..i + 4], 8)
        {
            out.push(code);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Règle la compression propre à chaque élément : `Some(algo)` (ou
/// `"none"`), `None` pour suivre le volume. Ne vaut que pour les données
/// écrites ensuite ; un dossier la transmet aux éléments qu'on y crée.
pub fn set_compression(paths: &[PathBuf], algo: Option<&str>) -> Result<u64, String> {
    let mut done = 0;
    for path in paths {
        let result = match algo {
            Some(algo) => rustix::fs::setxattr(
                path,
                PROPERTY,
                algo.as_bytes(),
                rustix::fs::XattrFlags::empty(),
            ),
            None => match rustix::fs::removexattr(path, PROPERTY) {
                Err(rustix::io::Errno::NODATA) => Ok(()),
                other => other,
            },
        };
        result.map_err(|error| format!("{}: {error}", path.display()))?;
        done += 1;
    }
    Ok(done)
}

/// `btrfs` (btrfs-progs), qui récrit les données existantes compressées.
pub fn btrfs_tool() -> bool {
    crate::apps::which("btrfs")
}

/// Récrit les données déjà là avec `algo` : `btrfs filesystem defragment
/// -r -c<algo>`. Long sur un gros dossier ; la place partagée avec des
/// instantanés est dupliquée.
pub async fn recompress(paths: Vec<PathBuf>, algo: String) -> Result<(), String> {
    let mut command = tokio::process::Command::new("btrfs");
    command
        .args(["filesystem", "defragment", "-r"])
        .arg(format!("-c{algo}"))
        .arg("--")
        .args(&paths)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = command.output().await.map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr);
        let message = message.lines().find(|line| !line.trim().is_empty());
        Err(message.unwrap_or("btrfs filesystem defragment").to_owned())
    }
}

/// `path` est dans la sauvegarde : lui-même ou un dossier qui le contient
/// fait partie des sources ; la source qui le couvre.
pub fn backed_up<'a>(sources: &'a [PathBuf], path: &Path) -> Option<&'a PathBuf> {
    sources
        .iter()
        .filter(|source| path.starts_with(source))
        .max_by_key(|source| source.as_os_str().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn droits_en_lettres() {
        assert_eq!(symbolic(0o755), "rwxr-xr-x");
        assert_eq!(symbolic(0o640), "rw-r-----");
        assert_eq!(symbolic(0), "---------");
    }

    #[test]
    fn les_droits_se_posent_et_se_propagent() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("d");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("run.sh"), "#!").unwrap();
        std::fs::set_permissions(dir.join("run.sh"), PermissionsExt::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("a.txt", dir.join("lien")).unwrap();
        let mode = |p: &str| std::fs::metadata(dir.join(p)).unwrap().mode() & 0o7777;
        let cancel = AtomicBool::new(false);

        // Seul le dossier, sans son contenu.
        let done = apply_mode(std::slice::from_ref(&dir), 0o750, false, &cancel);
        assert_eq!(done.changed, 1);
        assert_eq!(mode(""), 0o750);
        assert_eq!(mode("a.txt"), 0o644);

        // Récursif : dossiers en 0o750, fichiers en lecture et écriture de
        // 0o750 (0o640), l'exécution de chacun gardée.
        let done = apply_mode(std::slice::from_ref(&dir), 0o750, true, &cancel);
        assert_eq!(done.error, None);
        assert_eq!(mode("sub"), 0o750);
        assert_eq!(mode("a.txt"), 0o640);
        assert_eq!(mode("run.sh"), 0o751);
        // Le lien n'est ni suivi deux fois ni changé : a.txt une seule fois.
        assert!(
            std::fs::symlink_metadata(dir.join("lien"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn une_selection_se_compte_par_type() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir_all(root.join("Photos/2024")).unwrap();
        std::fs::write(root.join("Photos/a.jpg"), vec![0u8; 3000]).unwrap();
        std::fs::write(root.join("Photos/2024/b.png"), vec![0u8; 1000]).unwrap();
        std::fs::write(root.join("notes.md"), vec![b'x'; 500]).unwrap();
        std::fs::write(root.join("son.mp3"), vec![0u8; 200]).unwrap();
        let cancel = AtomicBool::new(false);
        let paths = vec![
            root.join("Photos"),
            root.join("notes.md"),
            root.join("son.mp3"),
        ];
        let o = summarize(&paths, &cancel).unwrap();
        assert_eq!((o.files, o.size), (4, 4700));
        // Photos et 2024.
        assert_eq!(o.dirs, 2);
        let share = |c: &str| {
            let s = o.categories.iter().find(|s| s.category == c).unwrap();
            (s.files, s.size)
        };
        assert_eq!(share("images"), (2, 4000));
        assert_eq!(share("documents"), (1, 500));
        assert_eq!(share("audio"), (1, 200));
        assert_eq!(o.children.len(), 1);
        assert_eq!((o.loose.files, o.loose.size), (2, 700));
        assert!(o.complete());

        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(summarize(&paths, &cancel).is_none());
    }

    #[test]
    fn option_de_montage_du_volume() {
        let info = "\
22 1 0:21 /@ / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,compress=zstd:3,ssd,subvol=/@
23 22 0:21 /@home /home rw,relatime shared:2 - btrfs /dev/nvme0n1p2 rw,compress-force=lzo,ssd,subvol=/@home
24 22 0:22 / /mnt/sans\\040nom rw - ext4 /dev/sda1 rw
";
        assert_eq!(
            mount_compression(info, Path::new("/home/jacques/x")).as_deref(),
            Some("lzo")
        );
        assert_eq!(
            mount_compression(info, Path::new("/etc/passwd")).as_deref(),
            Some("zstd:3")
        );
        assert_eq!(mount_compression(info, Path::new("/mnt/sans nom/a")), None);
    }

    #[test]
    fn compression_effective() {
        let c = |property: Option<&str>, volume: Option<&str>| Compression {
            fs: "btrfs".into(),
            property: property.map(Into::into),
            volume: volume.map(Into::into),
            tool: false,
        };
        assert_eq!(c(None, Some("zstd:3")).effective(), Some("zstd"));
        assert_eq!(c(Some("lzo"), Some("zstd:3")).effective(), Some("lzo"));
        assert_eq!(c(Some("none"), Some("zstd:3")).effective(), None);
        assert_eq!(c(None, None).effective(), None);
    }

    #[test]
    fn sauvegarde_par_un_dossier_parent() {
        let sources = vec![PathBuf::from("/home/j/Documents"), PathBuf::from("/home/j")];
        assert_eq!(
            backed_up(&sources, Path::new("/home/j/Documents/a")),
            Some(&sources[0])
        );
        assert_eq!(
            backed_up(&sources, Path::new("/home/j/b")),
            Some(&sources[1])
        );
        assert_eq!(backed_up(&sources, Path::new("/tmp/c")), None);
    }

    #[test]
    fn la_compression_se_lit_sur_le_dossier_temporaire() {
        let temp = tempfile::tempdir().unwrap();
        let c = Compression::probe(temp.path());
        assert!(!c.fs.is_empty());
        if c.btrfs() {
            let paths = vec![temp.path().to_path_buf()];
            set_compression(&paths, Some("zstd")).unwrap();
            assert_eq!(
                Compression::probe(temp.path()).property.as_deref(),
                Some("zstd")
            );
            set_compression(&paths, None).unwrap();
            assert_eq!(Compression::probe(temp.path()).property, None);
        }
    }
}
