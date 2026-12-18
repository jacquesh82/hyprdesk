//! Ce que des fichiers offrent aux autres applications, par glissé ou par le
//! presse-papiers : les mêmes types dans les deux cas.

use crate::portal;
use std::path::PathBuf;

/// Liste d'URI (RFC 2483) : navigateurs, GTK, Qt, gestionnaires de fichiers.
pub const URI_LIST: &str = "text/uri-list";
/// La même pour KDE.
const KDE_URI_LIST: &str = "application/x-kde4-urilist";
/// `copy` ou `cut` et les URI : Nautilus, Nemo, Caja, Thunar.
const GNOME: &str = hyprdesk_files::clipboard::GNOME;
/// `1` pour des fichiers coupés : Dolphin.
const KDE_CUT: &str = hyprdesk_files::clipboard::KDE_CUT;
/// Texte : les chemins, un par ligne (éditeurs, terminaux, messageries) ;
/// les trois derniers noms pour les applications X11.
const TEXTS: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];

/// Fichiers offerts ; `cut` : à déplacer (presse-papiers seulement).
#[derive(Debug, Clone)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    /// Offerts par le presse-papiers : « copier » ou « couper » se dit aussi.
    pub clipboard: bool,
}

impl Files {
    /// Types offerts, du plus parlant au plus général.
    pub fn types(&self) -> Vec<&'static str> {
        let mut types = vec![URI_LIST, KDE_URI_LIST];
        if self.clipboard {
            types.extend([GNOME, KDE_CUT]);
        }
        types.extend([portal::MIME, portal::MIME_GTK3]);
        types.extend(TEXTS);
        types
    }

    /// Les octets d'un type offert. Une clé du portail attend le bus : à
    /// appeler hors du fil de l'interface.
    pub fn bytes(&self, mime: &str) -> Option<Vec<u8>> {
        match mime {
            URI_LIST | KDE_URI_LIST => Some(hyprdesk_files::uri::list(&self.paths).into_bytes()),
            GNOME => {
                Some(hyprdesk_files::clipboard::gnome_text(&self.paths, self.cut).into_bytes())
            }
            KDE_CUT => Some(if self.cut { b"1" } else { b"0" }.to_vec()),
            portal::MIME | portal::MIME_GTK3 => portal::key(&self.paths).map(|key| {
                let mut bytes = key.into_bytes();
                bytes.push(0);
                bytes
            }),
            _ if TEXTS.contains(&mime) => Some(text_of(&self.paths).into_bytes()),
            _ => None,
        }
    }
}

/// Les chemins, un par ligne : ce qu'un éditeur ou un terminal insère.
fn text_of(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(cut: bool, clipboard: bool) -> Files {
        Files {
            paths: vec!["/a b/c".into(), "/d".into()],
            cut,
            clipboard,
        }
    }

    #[test]
    fn types_et_octets() {
        let f = files(true, true);
        for (mime, want) in [
            (URI_LIST, "file:///a%20b/c\r\nfile:///d\r\n"),
            (GNOME, "cut\nfile:///a%20b/c\nfile:///d"),
            (KDE_CUT, "1"),
            ("UTF8_STRING", "/a b/c\n/d"),
        ] {
            assert!(f.types().contains(&mime), "{mime}");
            assert_eq!(f.bytes(mime).unwrap(), want.as_bytes(), "{mime}");
        }
        assert_eq!(files(false, true).bytes(KDE_CUT).unwrap(), b"0");
        assert_eq!(f.bytes("image/png"), None);
        // Un glissé ne dit ni copier ni couper : l'action s'en charge.
        assert!(!files(false, false).types().contains(&GNOME));
    }
}
