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
            PeekAction::QuickLook => return self.quicklook(id, browser),
            PeekAction::RefreshOccupancy => return self.refresh_occupancy(id, browser),
            PeekAction::Play => {
                self.play(id, browser);
                return Task::none();
            }
            PeekAction::Zoom(_)
            | PeekAction::Rotate
            | PeekAction::Fullscreen
            | PeekAction::LookStep(_)
            | PeekAction::PreviewPage(_) => {}
        }
        Task::none()
    }
}
