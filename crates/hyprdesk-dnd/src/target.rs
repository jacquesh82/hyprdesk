//! Fichiers lâchés sur les fenêtres (MLG-562, MLG-599), reçus par le
//! presse-papiers de iced (copie complétée de smithay-clipboard, `dnd`).
//!
//! La source écrit le type qu'elle préfère parmi ceux acceptés : liste
//! d'URI (freedesktop, KDE), lien de Firefox (`text/x-moz-url`, UTF-16),
//! clé du portail (Flatpak), ou texte (chemins ou URI, un par ligne :
//! éditeurs, terminaux). Tous deviennent ici des chemins locaux ; un texte
//! qui n'en est pas un est rendu tel quel.

use crate::{Event, portal, registry, trace};
use smithay_clipboard::dnd::{self, DndEvent};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// Pose le crochet, une fois par processus.
pub fn init() {
    // Chemins d'un bac à sable : la clé du portail, si la source l'offre.
    dnd::set_more_hook(|mime, data, offered| {
        let list = matches!(mime, "text/uri-list" | "application/x-kde4-urilist");
        (list && has_file_uri(data) && portal::needed(&paths_of(mime, data)))
            .then_some([portal::MIME, portal::MIME_GTK3])?
            .into_iter()
            .find(|m| offered.iter().any(|o| o == m))
            .map(String::from)
    });
    dnd::set_dnd_hook(|event| match event {
        DndEvent::Enter {
            offered,
            chosen,
            actions,
            ..
        } => trace(&format!(
            "cible : entrée, offert {offered:?}, lu {chosen:?}, actions {actions:#x}"
        )),
        DndEvent::Drop {
            surface,
            x,
            y,
            mime,
            data,
            action,
        } => {
            let paths = paths_of(&mime, &data);
            trace(&format!(
                "cible : dépôt {mime}, {} octets, action {action:#x} → {paths:?}",
                data.len()
            ));
            let Some(window) = registry::window(surface) else {
                return;
            };
            let at = iced::Point::new(x as f32, y as f32);
            if !paths.is_empty() {
                registry::emit(Event::Received { window, at, paths });
            } else if let Some(text) = text_of(&mime, &data) {
                registry::emit(Event::Text { window, at, text });
            }
        }
        _ => {}
    });
}

fn has_file_uri(data: &[u8]) -> bool {
    String::from_utf8_lossy(data)
        .lines()
        .any(|l| l.starts_with("file:"))
}

/// Un lien de Firefox (`text/x-moz-url`) : UTF-16 petit-boutiste, BOM
/// permise ; URL, titre, URL, titre… Ici, les URL.
fn moz_urls(data: &[u8]) -> String {
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let text = String::from_utf16_lossy(&units);
    let text = text.trim_start_matches('\u{feff}');
    text.lines().step_by(2).collect::<Vec<_>>().join("\n")
}

/// Le texte d'un dépôt qui ne porte pas de fichiers : une sélection, ou les
/// adresses d'une liste de liens. `None` s'il n'y a rien à insérer.
pub fn text_of(mime: &str, data: &[u8]) -> Option<String> {
    let text = match mime {
        portal::MIME | portal::MIME_GTK3 => return None,
        "text/x-moz-url" => moz_urls(data),
        "text/uri-list" | "application/x-kde4-urilist" => String::from_utf8_lossy(data)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n"),
        // `STRING` des applications X11 : Latin-1 si ce n'est pas de l'UTF-8.
        "STRING" | "TEXT" => std::str::from_utf8(data).map_or_else(
            |_| data.iter().copied().map(char::from).collect(),
            String::from,
        ),
        _ => String::from_utf8_lossy(data).into_owned(),
    };
    let text = text.trim_end_matches('\0').replace("\r\n", "\n");
    (!text.is_empty()).then_some(text)
}

/// Les chemins locaux d'un dépôt de type `mime`.
pub fn paths_of(mime: &str, data: &[u8]) -> Vec<PathBuf> {
    let text = match mime {
        portal::MIME | portal::MIME_GTK3 => return portal::files(data).unwrap_or_default(),
        "text/x-moz-url" => moz_urls(data),
        _ => String::from_utf8_lossy(data).into_owned(),
    };
    let from_text = mime.starts_with("text/plain") || !mime.contains('/');
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let line = line.trim().trim_end_matches('\0');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = if line.starts_with("file://") {
            hyprdesk_files::uri::to_path(line)
        } else if line.starts_with('/') {
            Some(PathBuf::from(line))
        } else if let (Some(rest), Some(home)) = (line.strip_prefix("~/"), &home) {
            Some(home.join(rest))
        } else {
            None
        };
        // Du texte quelconque n'est pas une liste de fichiers : seuls les
        // chemins qui existent sont gardés.
        if let Some(path) = path
            && !path.as_os_str().as_bytes().contains(&0)
            && (!from_text || path.exists())
            && seen.insert(path.clone())
        {
            out.push(path);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_recus() {
        assert_eq!(
            paths_of(
                "text/uri-list",
                b"# commentaire\r\nfile:///tmp/a%20b\r\nhttps://x.org/\r\n"
            ),
            vec![PathBuf::from("/tmp/a b")]
        );
        let moz: Vec<u8> = "file:///tmp/c\nTitre\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            paths_of("text/x-moz-url", &moz),
            vec![PathBuf::from("/tmp/c")]
        );
        // Du texte : seuls les chemins qui existent.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        std::fs::write(&file, "").unwrap();
        let text = format!("{}\n/nexiste/pas\nbonjour", file.display());
        assert_eq!(
            paths_of("text/plain;charset=utf-8", text.as_bytes()),
            vec![file]
        );
    }

    #[test]
    fn texte_recu() {
        assert_eq!(text_of("text/plain", b"a\r\nb").as_deref(), Some("a\nb"));
        assert_eq!(text_of("STRING", b"\xe9").as_deref(), Some("é"));
        assert_eq!(text_of("text/plain", b""), None);
        // Un lien de navigateur : pas de fichier, son adresse.
        let link = b"https://x.org/\r\n";
        assert!(paths_of("text/uri-list", link).is_empty());
        assert_eq!(
            text_of("text/uri-list", link).as_deref(),
            Some("https://x.org/")
        );
        // Octet nul dans un chemin : écarté.
        assert!(paths_of("text/uri-list", b"file:///a%00b\r\n").is_empty());
        assert!(paths_of("text/plain", b"/tmp\0/x").is_empty());
    }
}
