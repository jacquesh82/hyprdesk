//! Chemins locaux en URI `file://` (RFC 8089) et retour, octet par octet :
//! un nom de fichier Linux n'est pas forcément de l'UTF-8.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// `file:///chemin/encod%C3%A9`, pour un chemin absolu.
pub fn from_path(path: &Path) -> Option<String> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.first() != Some(&b'/') {
        return None;
    }
    let mut out = String::with_capacity(7 + bytes.len());
    out.push_str("file://");
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

/// Chemin d'une URI `file://` locale (`file:///…` ou `file://localhost/…`) ;
/// toute autre URI (sftp, smb, un autre hôte) est écartée.
pub fn to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.trim().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let src = rest.as_bytes();
    let mut bytes = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        if src[i] == b'%' {
            // Un « % » sans ses deux chiffres : URI invalide.
            let hex = src.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            bytes.push(src[i]);
            i += 1;
        }
    }
    // Aucun nom de fichier ne porte d'octet nul.
    (!bytes.contains(&0)).then(|| PathBuf::from(OsString::from_vec(bytes)))
}

/// Liste `text/uri-list` (RFC 2483) : une URI par ligne, `#` commente.
pub fn parse_list(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(to_path)
        .collect()
}

/// `text/uri-list` des chemins, lignes terminées par CRLF comme le veut la
/// RFC.
pub fn list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .filter_map(|path| from_path(path))
        .map(|uri| uri + "\r\n")
        .collect()
}
