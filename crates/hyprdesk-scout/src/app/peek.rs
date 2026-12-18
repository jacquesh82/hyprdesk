//! Aperçu et Coup d'œil.

use super::*;

impl App {
    pub(super) fn peek_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: PeekAction,
    ) -> Task<Message> {
        match action {
            PeekAction::OpenArchive(path) => return self.open_archive(id, path),
            PeekAction::QuickLook => return self.quicklook(id, browser),
            PeekAction::RefreshOccupancy => return self.refresh_occupancy(id, browser),
            PeekAction::Checksum => return self.compute_checksums(id, browser),
            PeekAction::ChecksumExpected(value) => {
                let Some(entry) = browser.tab().slot().current().cloned() else {
                    return Task::none();
                };
                let tab = browser.tab_mut();
                let state = tab
                    .checksums
                    .get_or_insert_with(|| crate::browser::Checksums {
                        path: entry.path.clone(),
                        ..Default::default()
                    });
                state.expected = value;
                // Une somme valide collée : le calcul part de lui-même.
                if crate::checksum::normalize(&state.expected).is_some() {
                    return self.compute_checksums(id, browser);
                }
            }
            PeekAction::CopyChecksum(sum) => return iced::clipboard::write(sum),
            PeekAction::Play => {
                self.play(id, browser);
                return Task::none();
            }
            PeekAction::Magnify(tab, action) => {
                if let Some(tab) = browser.find(tab) {
                    return super::zoom::magnify(&mut tab.magnifier, action);
                }
            }
            PeekAction::Rotate
            | PeekAction::Fullscreen
            | PeekAction::LookStep(_)
            | PeekAction::PreviewPage(_) => {}
        }
        Task::none()
    }
}
