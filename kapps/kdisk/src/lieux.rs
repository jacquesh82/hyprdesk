//! Les volumes montés du poste et leur espace, lus dans
//! `/proc/self/mountinfo` : sans programme externe.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use hyprdesk_i18n::tr;

/// Un endroit à analyser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lieu {
    pub nom: String,
    pub chemin: PathBuf,
    pub espace: Option<Espace>,
}

pub use hyprdesk_partitions::espace::Espace;

/// Le dossier personnel, puis un lieu par volume monté, le système d'abord.
pub fn lire(maison: &Path) -> Vec<Lieu> {
    let mounts = std::fs::read("/proc/self/mountinfo").unwrap_or_default();
    let mut v = vec![(tr("Dossier personnel").to_string(), maison.to_path_buf())];
    let noms = etiquettes();
    for (appareil, point) in volumes(&mounts) {
        let nom = match noms.get(&reel(&appareil)) {
            _ if point == Path::new("/") => tr("Système").to_string(),
            Some(n) => n.clone(),
            None => point.file_name().map_or_else(
                || point.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
        };
        v.push((nom, point));
    }
    v.into_iter()
        .map(|(nom, chemin)| Lieu {
            espace: Espace::de(&chemin),
            nom,
            chemin,
        })
        .collect()
}

/// (périphérique, point de montage) de chaque disque monté : un seul point
/// par périphérique (sous-volumes btrfs, montages liés), le plus court ;
/// ni démarrage, ni images montées.
fn volumes(mountinfo: &[u8]) -> Vec<(PathBuf, PathBuf)> {
    let mut v: Vec<(PathBuf, PathBuf)> = Vec::new();
    for l in mountinfo.split(|b| *b == b'\n') {
        let champs: Vec<&[u8]> = l.split(|b| *b == b' ').collect();
        let Some(tiret) = champs.iter().position(|c| *c == b"-") else {
            continue;
        };
        let (Some(point), Some(genre), Some(source)) =
            (champs.get(4), champs.get(tiret + 1), champs.get(tiret + 2))
        else {
            continue;
        };
        let (point, source) = (octal(point), octal(source));
        let disque = source.starts_with("/dev/") || *genre == b"zfs";
        if !disque
            || source.as_os_str().as_bytes().starts_with(b"/dev/loop")
            || point.starts_with("/boot")
            || point.starts_with("/efi")
        {
            continue;
        }
        match v.iter_mut().find(|(s, _)| *s == source) {
            Some((_, p)) if point.as_os_str().len() < p.as_os_str().len() => *p = point,
            Some(_) => {}
            None => v.push((source, point)),
        }
    }
    v.sort_by(|a, b| (a.1 != Path::new("/"), &a.1).cmp(&(b.1 != Path::new("/"), &b.1)));
    v
}

/// Les échappements `\040` du noyau.
fn octal(s: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let code = (s[i] == b'\\')
            .then(|| s.get(i + 1..i + 4))
            .flatten()
            .and_then(|c| std::str::from_utf8(c).ok())
            .and_then(|c| u8::from_str_radix(c, 8).ok());
        match code {
            Some(c) => {
                out.push(c);
                i += 4;
            }
            None => {
                out.push(s[i]);
                i += 1;
            }
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

fn reel(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Périphérique → étiquette du volume (`/dev/disk/by-label`).
fn etiquettes() -> HashMap<PathBuf, String> {
    std::fs::read_dir("/dev/disk/by-label")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (reel(&e.path()), hexa(e.file_name().as_bytes())))
        .collect()
}

/// Les échappements `\x20` de udev.
fn hexa(s: &[u8]) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let code = s[i..]
            .strip_prefix(b"\\x")
            .and_then(|r| r.get(..2))
            .and_then(|c| std::str::from_utf8(c).ok())
            .and_then(|c| u8::from_str_radix(c, 16).ok());
        match code {
            Some(c) => {
                out.push(c);
                i += 4;
            }
            None => {
                out.push(s[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_montes() {
        let m = br"24 1 0:30 /@ / rw shared:1 - btrfs /dev/nvme0n1p2 rw
25 24 0:30 /@home /home rw shared:2 - btrfs /dev/nvme0n1p2 rw
26 24 259:1 / /boot rw - vfat /dev/nvme0n1p1 rw
27 24 0:33 / /dev/shm rw - tmpfs tmpfs rw
28 24 7:0 / /snap/x rw - squashfs /dev/loop0 rw
29 24 8:2 / /run/media/moi/T7\040Shield rw shared:9 master:1 - ext4 /dev/sdb2 rw";
        assert_eq!(
            volumes(m),
            [
                ("/dev/nvme0n1p2".into(), "/".into()),
                (
                    "/dev/sdb2".into(),
                    PathBuf::from("/run/media/moi/T7 Shield")
                ),
            ]
        );
        assert!(volumes(b"").is_empty());
    }

    #[test]
    fn echappements() {
        assert_eq!(hexa(br"T7\x20Shield"), "T7 Shield");
        assert_eq!(octal(br"a\040b\q"), PathBuf::from(r"a b\q"));
    }
}
