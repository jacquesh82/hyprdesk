//! Format .hyprscene v1 : un ZIP stocké canonique, sans extraction ni code.
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;

const ENTRY: &[u8] = b"manifest.json";
const MAX_JSON: usize = 16 * 1024;
const MAX_ARCHIVE: usize = MAX_JSON + 256;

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
        anyhow::ensure!(
            !s.id.is_empty()
                && s.id.len() <= 48
                && s.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "invalid scene id"
        );
        anyhow::ensure!(
            !s.name.trim().is_empty()
                && s.name.len() <= 96
                && !s.name.chars().any(char::is_control),
            "invalid scene name"
        );
        anyhow::ensure!((1..=60).contains(&s.fps), "fps must be 1..60");
        Ok(s)
    }

    pub fn load(name: &str) -> anyhow::Result<Self> {
        match name {
            "hyprdream" => Self::from_json(include_bytes!("../../../assets/screensavers/hyprdream.json")),
            "hyprflow" => Self::from_json(include_bytes!("../../../assets/screensavers/hyprflow.json")),
            p => decode(&read_bounded(Path::new(p), MAX_ARCHIVE)?),
        }
    }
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
    let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    output.write_all(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DREAM: &[u8] = include_bytes!("../../../assets/screensavers/hyprdream.json");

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
}
