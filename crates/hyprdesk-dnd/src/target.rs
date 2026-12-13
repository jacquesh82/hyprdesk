//! Fichiers lâchés sur les fenêtres (MLG-562, MLG-599), reçus par le
//! presse-papiers de iced (copie complétée de smithay-clipboard, `dnd`).
//!
//! La source écrit le type qu'elle préfère parmi ceux acceptés : liste
//! d'URI (freedesktop, KDE), lien de Firefox (`text/x-moz-url`, UTF-16),
//! ou texte (chemins ou URI, un par ligne : éditeurs, terminaux). Tous
//! deviennent ici des chemins locaux.

use crate::{Event, registry, trace};
use smithay_clipboard::dnd::{self, DndEvent};
use std::path::PathBuf;

/// Pose le crochet, une fois par processus.
pub fn init() {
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
            if let Some(window) = registry::window(surface)
                && !paths.is_empty()
            {
                registry::emit(Event::Received {
                    window,
                    at: iced::Point::new(x as f32, y as f32),
                    paths,
                });
            }
        }
        _ => {}
    });
}

/// Les chemins locaux d'un dépôt de type `mime`.
pub fn paths_of(mime: &str, data: &[u8]) -> Vec<PathBuf> {
    let text = if mime == "text/x-moz-url" {
        // UTF-16 (petit-boutiste, BOM permise) : URL, titre, URL, titre…
        let units: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let text = String::from_utf16_lossy(&units);
        let text = text.trim_start_matches('\u{feff}');
        text.lines().step_by(2).collect::<Vec<_>>().join("\n")
    } else {
        String::from_utf8_lossy(data).into_owned()
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut out = Vec::new();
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
            && (!mime.starts_with("text/plain") && mime != "UTF8_STRING" || path.exists())
            && !out.contains(&path)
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
}
