//! Habillage de la fenêtre : barre latérale, inspecteur, mode Disposition, favoris.

use super::*;

impl App {
    pub(super) fn shell_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: ShellAction,
    ) -> Task<Message> {
        match action {
            ShellAction::Sidebar => {
                self.settings.sidebar = !self.settings.sidebar;
                return self.save_settings(id);
            }
            ShellAction::Inspector => {
                browser.dialog = None;
                self.settings.inspector = !self.settings.inspector;
                return Task::batch([
                    self.save_settings(id),
                    self.update_preview(id, browser, false),
                ]);
            }
            ShellAction::Arrange(on) => {
                browser.dialog = None;
                browser.drag = None;
                browser.arrange = on.then(crate::layout::Arrange::default);
            }
            ShellAction::ArrangeGrab(piece) => {
                if let Some(arrange) = &mut browser.arrange {
                    arrange.grab = Some(crate::layout::Grab {
                        piece,
                        origin: browser.press,
                        at: browser.press,
                        active: false,
                        target: None,
                    });
                }
            }
            ShellAction::ArrangeHover(spot) => {
                if let Some(grab) = browser
                    .arrange
                    .as_mut()
                    .and_then(|arrange| arrange.grab.as_mut())
                    .filter(|grab| grab.piece.accepts(spot))
                {
                    grab.target = Some(spot);
                }
            }
            ShellAction::ArrangeLeave(spot) => {
                if let Some(grab) = browser
                    .arrange
                    .as_mut()
                    .and_then(|arrange| arrange.grab.as_mut())
                    .filter(|grab| grab.target == Some(spot))
                {
                    grab.target = None;
                }
            }
            ShellAction::ArrangeDrop(spot) => {
                let Some(grab) = browser
                    .arrange
                    .as_mut()
                    .and_then(|arrange| arrange.grab.take())
                else {
                    return Task::none();
                };
                if grab.active && self.settings.layout.place(grab.piece, spot) {
                    return self.save_settings(id);
                }
            }
            ShellAction::ArrangeReset => {
                // Celle du profil de comportement (MLG-647).
                let origin = self.settings.behavior.preset().layout;
                if self.settings.layout != origin {
                    self.settings.layout = origin;
                    return self.save_settings(id);
                }
            }
            ShellAction::Section(index) => {
                if let Some(section) = browser.sidebar_sections.get_mut(index) {
                    *section = !*section;
                }
            }
            ShellAction::AddFavorite => {
                browser.dialog = None;
                let location = browser
                    .tab()
                    .slot()
                    .current()
                    .filter(|entry| entry.is_dir() && entry.trash.is_none())
                    .map(|entry| entry.path.clone())
                    .or_else(|| browser.tab().place().root().map(Path::to_path_buf));
                if let Some(location) = location {
                    let path = encode_path(&location);
                    if !self.settings.favorites.contains(&path) {
                        self.settings.favorites.push(path);
                        return self.save_settings(id);
                    }
                }
            }
            ShellAction::RemoveFavorite(path) => {
                self.settings
                    .favorites
                    .retain(|favorite| *favorite != encode_path(&path));
                return self.save_settings(id);
            }
            // Un menu sous le bouton ⋯, en haut à droite (MLG-583) ; il se
            // recale dans la fenêtre.
            ShellAction::Actions => {
                browser.dialog = Some(Dialog::Context {
                    at: iced::Point::new(browser.size.width, 50.),
                    menu: Menu::Actions,
                });
            }
        }
        Task::none()
    }
}
