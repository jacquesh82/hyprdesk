//! Fichiers lâchés sur les fenêtres (MLG-562), reçus par le presse-papiers
//! de iced (copie complétée de smithay-clipboard, `dnd`).

use crate::{Event, registry};
use smithay_clipboard::dnd::{self, DndEvent};

/// Pose le crochet, une fois par processus.
pub fn init() {
    dnd::set_dnd_hook(|event| {
        if let DndEvent::Drop {
            surface,
            x,
            y,
            uri_list,
        } = event
            && let Some(window) = registry::window(surface)
        {
            let paths = hyprdesk_files::uri::parse_list(&uri_list);
            if !paths.is_empty() {
                registry::emit(Event::Received {
                    window,
                    at: iced::Point::new(x as f32, y as f32),
                    paths,
                });
            }
        }
    });
}
