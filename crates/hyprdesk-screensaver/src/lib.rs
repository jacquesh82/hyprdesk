//! HyprScene, l'économiseur d'écran autonome `hyprdesk-screensaver` :
//! format `.hyprscene` v1, un ZIP stocké canonique, sans extraction ni code,
//! et dossier des scènes de l'utilisateur (MLG-489).
//!
//! Bibliothèque du binaire, reprise par hyprdesk (sans la fonction « ui »)
//! pour son volet Réglages : un seul lecteur valide les paquets.
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};

const ENTRY: &[u8] = b"manifest.json";
const MAX_JSON: usize = 16 * 1024;
const MAX_ARCHIVE: usize = MAX_JSON + 256;
/// Extension des paquets de scène.
pub const EXT: &str = "hyprscene";
/// Scènes intégrées au moteur : aucun paquet installé ne prend leur identifiant.
pub const BUILTIN: &[&str] = &["hyprdream", "hyprflow"];
/// Au-delà, le dossier n'est plus lu (un dossier rempli par erreur ne fige
/// pas Réglages).
const MAX_LISTED: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Dream,
    Flow,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub accent: [u8; 3],
    pub rain: bool,
    pub fps: u32,
}

impl Scene {
    pub fn from_json(json: &[u8]) -> anyhow::Result<Self> {
        anyhow::ensure!(json.len() <= MAX_JSON, "manifest too large");
        let s: Self = serde_json::from_slice(json)?;
        anyhow::ensure!(s.version == 1, "unsupported scene version");
        anyhow::ensure!(valid_id(&s.id), "invalid scene id");
        anyhow::ensure!(
            !s.name.trim().is_empty()
                && s.name.len() <= 96
                && !s.name.chars().any(char::is_control),
            "invalid scene name"
        );
        anyhow::ensure!((1..=60).contains(&s.fps), "fps must be 1..60");
        Ok(s)
    }

    /// Une scène intégrée, par son identifiant.
    pub fn builtin(id: &str) -> Option<Self> {
        let json: &[u8] = match id {
            "hyprdream" => include_bytes!("../assets/hyprdream.json"),
            "hyprflow" => include_bytes!("../assets/hyprflow.json"),
            _ => return None,
        };
        Self::from_json(json).ok()
    }

    /// `name` : une scène intégrée, l'identifiant d'une scène installée dans
    /// [`user_dir`], ou le chemin d'un paquet.
    pub fn load(name: &str) -> anyhow::Result<Self> {
        if let Some(s) = Self::builtin(name) {
            return Ok(s);
        }
        if valid_id(name) {
            let dir = user_dir().ok_or_else(|| anyhow::anyhow!("no data directory (HOME)"))?;
            let path = dir.join(format!("{name}.{EXT}"));
            anyhow::ensure!(
                path.is_file(),
                "no installed scene {name} in {}",
                dir.display()
            );
            return read_file(&path);
        }
        read_file(Path::new(name))
    }
}

/// Socket de l'instance pour cette session Wayland
/// (`$XDG_RUNTIME_DIR/hyprscene-$WAYLAND_DISPLAY.sock`) : une connexion
/// l'arrête ; son verrou d'instance est le même chemin en `.lock`.
pub fn socket_path() -> anyhow::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("XDG_RUNTIME_DIR is required"))?;
    anyhow::ensure!(
        dir.is_absolute() && dir.is_dir(),
        "invalid runtime directory"
    );
    let session = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland".into());
    anyhow::ensure!(
        !session.is_empty()
            && session.len() <= 32
            && session
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "unsupported WAYLAND_DISPLAY"
    );
    Ok(dir.join(format!("hyprscene-{session}.sock")))
}

/// L'économiseur tourne dans cette session : son verrou d'instance est
/// tenu. Lu dans /proc/locks, sans prendre le verrou (un essai de verrou
/// pourrait faire échouer un économiseur qui démarre au même instant).
pub fn running() -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(sock) = socket_path() else {
        return false;
    };
    let Ok(m) = std::fs::symlink_metadata(sock.with_extension("lock")) else {
        return false;
    };
    locks_hold(
        &std::fs::read_to_string("/proc/locks").unwrap_or_default(),
        m.dev(),
        m.ino(),
    )
}

/// Un verrou FLOCK tenu (pas une attente, `->`) sur le fichier `dev`/`ino`,
/// d'après le texte de /proc/locks (`1: FLOCK ADVISORY WRITE pid maj:min:ino 0 EOF`).
pub fn locks_hold(locks: &str, dev: u64, ino: u64) -> bool {
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    let want = format!("{major:02x}:{minor:02x}:{ino}");
    locks.lines().any(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        w.get(1) == Some(&"FLOCK") && w.get(5) == Some(&want.as_str())
    })
}

/// Identifiant de scène : minuscules, chiffres et tirets, 48 octets au plus.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Lit et valide un paquet `.hyprscene`.
pub fn read_file(path: &Path) -> anyhow::Result<Scene> {
    decode(&read_bounded(path, MAX_ARCHIVE)?)
}

/// Dossier des scènes de l'utilisateur : `$XDG_DATA_HOME/hyprdesk/scenes`,
/// soit `~/.local/share/hyprdesk/scenes`.
pub fn user_dir() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".local/share"))
        })?;
    Some(data.join("hyprdesk/scenes"))
}

/// Un paquet trouvé dans le dossier des scènes : sa scène, ou la raison de
/// son refus.
#[derive(Debug, Clone)]
pub struct Installed {
    pub path: PathBuf,
    pub scene: Result<Scene, String>,
}

/// Les paquets `*.hyprscene` de `dir`, triés par nom de fichier. Un dossier
/// absent n'a aucune scène ; les liens symboliques et les autres fichiers
/// sont ignorés.
pub fn list(dir: &Path) -> Vec<Installed> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXT))
        .collect();
    paths.sort();
    paths.truncate(MAX_LISTED);
    paths
        .into_iter()
        .map(|path| {
            let scene = read_file(&path).and_then(|s| {
                anyhow::ensure!(
                    !BUILTIN.contains(&s.id.as_str()),
                    "id {} is reserved by a built-in scene",
                    s.id
                );
                Ok(s)
            });
            Installed {
                path,
                scene: scene.map_err(|e| e.to_string()),
            }
        })
        .collect()
}

/// Installe le paquet `src` dans `dir` sous `<id>.hyprscene`, après
/// validation. Jamais d'écrasement ; l'identifiant d'une scène intégrée est
/// refusé.
pub fn install(src: &Path, dir: &Path) -> anyhow::Result<(Scene, PathBuf)> {
    let bytes = read_bounded(src, MAX_ARCHIVE)?;
    let scene = decode(&bytes)?;
    anyhow::ensure!(
        !BUILTIN.contains(&scene.id.as_str()),
        "id {} is reserved by a built-in scene",
        scene.id
    );
    std::fs::create_dir_all(dir)?;
    let dst = dir.join(format!("{}.{EXT}", scene.id));
    use std::io::Write;
    let mut out = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dst)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            anyhow::bail!("a scene with id {} is already installed", scene.id)
        }
        Err(e) => return Err(e.into()),
    };
    if let Err(e) = out.write_all(&bytes).and_then(|()| out.sync_all()) {
        let _ = std::fs::remove_file(&dst);
        return Err(e.into());
    }
    Ok((scene, dst))
}

/// Retire un paquet du dossier des scènes : seulement un fichier
/// `*.hyprscene` posé directement dans `dir`.
pub fn remove(path: &Path, dir: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(path.parent() == Some(dir), "not in the scenes directory");
    anyhow::ensure!(
        path.extension().is_some_and(|x| x == EXT),
        "not a .{EXT} package"
    );
    anyhow::ensure!(
        std::fs::symlink_metadata(path)?.is_file(),
        "not a regular file"
    );
    std::fs::remove_file(path)?;
    Ok(())
}

pub fn read_bounded(path: &Path, max: usize) -> anyhow::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    anyhow::ensure!(file.metadata()?.is_file(), "not a regular file");
    let mut buf = Vec::new();
    file.take((max + 1) as u64).read_to_end(&mut buf)?;
    anyhow::ensure!(buf.len() <= max, "file too large");
    Ok(buf)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn u16le(out: &mut Vec<u8>, v: u16) {
    out.extend(v.to_le_bytes());
}
fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_le_bytes());
}

/// Profil v1 volontairement strict : un seul membre, STORE, sans extra,
/// commentaire, attribut externe ni descripteur. Le lecteur ne décompresse
/// et n'écrit jamais de données issues du ZIP.
pub fn encode(json: &[u8]) -> anyhow::Result<Vec<u8>> {
    Scene::from_json(json)?;
    let len = json.len() as u32;
    let crc = crc32(json);
    let mut out = Vec::new();
    u32le(&mut out, 0x04034b50);
    u16le(&mut out, 20);
    for v in [0, 0, 0, 33] {
        u16le(&mut out, v);
    }
    for v in [crc, len, len] {
        u32le(&mut out, v);
    }
    u16le(&mut out, ENTRY.len() as u16);
    u16le(&mut out, 0);
    out.extend(ENTRY);
    out.extend(json);
    let central = out.len() as u32;
    u32le(&mut out, 0x02014b50);
    for v in [20, 20, 0, 0, 0, 33] {
        u16le(&mut out, v);
    }
    for v in [crc, len, len] {
        u32le(&mut out, v);
    }
    for v in [ENTRY.len() as u16, 0, 0, 0, 0] {
        u16le(&mut out, v);
    }
    u32le(&mut out, 0);
    u32le(&mut out, 0);
    out.extend(ENTRY);
    let central_len = out.len() as u32 - central;
    u32le(&mut out, 0x06054b50);
    for v in [0, 0, 1, 1] {
        u16le(&mut out, v);
    }
    u32le(&mut out, central_len);
    u32le(&mut out, central);
    u16le(&mut out, 0);
    Ok(out)
}

pub fn decode(bytes: &[u8]) -> anyhow::Result<Scene> {
    anyhow::ensure!(bytes.len() <= MAX_ARCHIVE, "archive too large");
    let raw: [u8; 4] = bytes
        .get(18..22)
        .ok_or_else(|| anyhow::anyhow!("truncated ZIP"))?
        .try_into()?;
    let len = u32::from_le_bytes(raw) as usize;
    anyhow::ensure!(len <= MAX_JSON, "manifest too large");
    let start = 30 + ENTRY.len();
    let json = bytes
        .get(start..start + len)
        .ok_or_else(|| anyhow::anyhow!("truncated manifest"))?;
    let canonical = encode(json)?;
    anyhow::ensure!(canonical == bytes, "non-canonical or corrupt ZIP; use pack");
    Scene::from_json(json)
}

pub fn pack(src: &Path, dst: &Path) -> anyhow::Result<()> {
    let json = read_bounded(src, MAX_JSON)?;
    let bytes = encode(&json)?;
    // Ne jamais écraser silencieusement un package.
    use std::io::Write;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)?;
    output.write_all(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verrou_de_l_economiseur_lu() {
        let locks = "1: FLOCK  ADVISORY  WRITE 4242 00:2d:123456 0 EOF\n\
                     1: -> FLOCK  ADVISORY  WRITE 4343 00:2d:777 0 EOF\n\
                     2: POSIX  ADVISORY  WRITE 99 fd:01:123456 0 EOF\n";
        // dev 0x2d (00:2d) : majeur 0, mineur 0x2d.
        assert!(locks_hold(locks, 0x2d, 123456));
        assert!(!locks_hold(locks, 0x2d, 777), "attente, pas un verrou tenu");
        assert!(
            !locks_hold(locks, 0xfd01, 123456),
            "verrou POSIX d'un autre fichier"
        );
        assert!(!locks_hold(locks, 0x2d, 1));
        // Majeur et mineur de plus d'un octet (encodage de dev_t).
        let dev = (0x103u64 << 8) | 0x45 | (0x1u64 << 20);
        let l = "3: FLOCK  ADVISORY  WRITE 1 103:145:9 0 EOF";
        assert!(locks_hold(l, dev, 9));
    }

    const DREAM: &[u8] = include_bytes!("../assets/hyprdream.json");

    #[test]
    fn roundtrip() {
        let zip = encode(DREAM).unwrap();
        assert_eq!(decode(&zip).unwrap(), Scene::from_json(DREAM).unwrap());
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
    }

    #[test]
    fn rejects_corruption() {
        let zip = encode(DREAM).unwrap();
        for n in 0..zip.len() {
            assert!(decode(&zip[..n]).is_err(), "accepted truncation at {n}");
        }
        let mut bad = zip.clone();
        bad[30] = b'/';
        assert!(decode(&bad).is_err());
        let mut bad = zip.clone();
        bad[18..22].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&bad).is_err());
        let mut bad = zip;
        bad.push(0);
        assert!(decode(&bad).is_err());
    }

    #[test]
    fn validates_schema() {
        let mut s = Scene::from_json(DREAM).unwrap();
        s.fps = 0;
        assert!(Scene::from_json(&serde_json::to_vec(&s).unwrap()).is_err());
        s.fps = 30;
        s.id = "../bad".into();
        assert!(Scene::from_json(&serde_json::to_vec(&s).unwrap()).is_err());
        let mut v: serde_json::Value = serde_json::from_slice(DREAM).unwrap();
        v["command"] = serde_json::json!("untrusted");
        assert!(Scene::from_json(&serde_json::to_vec(&v).unwrap()).is_err());
    }

    /// Dossier de test propre, vidé à la fin.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("hyprscene-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn package(tmp: &Path, id: &str) -> PathBuf {
        let mut v: serde_json::Value = serde_json::from_slice(DREAM).unwrap();
        v["id"] = serde_json::json!(id);
        let p = tmp.join(format!("src-{id}.{EXT}"));
        std::fs::write(&p, encode(&serde_json::to_vec(&v).unwrap()).unwrap()).unwrap();
        p
    }

    #[test]
    fn builtins_load() {
        for id in BUILTIN {
            assert_eq!(Scene::builtin(id).unwrap().id, *id);
        }
        assert!(Scene::builtin("nope").is_none());
    }

    #[test]
    fn installs_lists_and_removes() {
        let tmp = Tmp::new("install");
        let dir = tmp.0.join("scenes");
        assert!(list(&dir).is_empty(), "absent directory");

        let (scene, dst) = install(&package(&tmp.0, "ma-scene"), &dir).unwrap();
        assert_eq!(scene.id, "ma-scene");
        assert_eq!(dst, dir.join("ma-scene.hyprscene"));
        // Pas d'écrasement.
        assert!(install(&package(&tmp.0, "ma-scene"), &dir).is_err());
        // Identifiant d'une scène intégrée refusé.
        assert!(install(&package(&tmp.0, "hyprdream"), &dir).is_err());
        // Paquet corrompu refusé, rien n'est posé.
        let bad = tmp.0.join("bad.hyprscene");
        std::fs::write(&bad, b"PK not a scene").unwrap();
        assert!(install(&bad, &dir).is_err());

        // Un paquet invalide posé à la main est listé avec sa raison ; les
        // autres extensions sont ignorées.
        std::fs::copy(&bad, dir.join("casse.hyprscene")).unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        let found = list(&dir);
        assert_eq!(found.len(), 2);
        assert!(found[0].scene.is_err(), "casse.hyprscene first");
        assert_eq!(found[1].scene.as_ref().unwrap().id, "ma-scene");

        // Retrait : seulement un paquet du dossier.
        assert!(remove(&bad, &dir).is_err());
        assert!(remove(&dir.join("notes.txt"), &dir).is_err());
        remove(&dst, &dir).unwrap();
        assert_eq!(list(&dir).len(), 1);
    }

    #[test]
    fn ids() {
        assert!(valid_id("hyprdream"));
        assert!(valid_id("ma-scene-2"));
        for bad in ["", "Maj", "a/b", "../x", "a.hyprscene", &"x".repeat(49)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
