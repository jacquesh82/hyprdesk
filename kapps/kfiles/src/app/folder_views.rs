//! La vue retenue pour chaque dossier (voir `crate::folder_views`).

use super::*;
use crate::{
    folder_views::{FolderView, FolderViews, Order, key},
    model::Sort,
};

impl App {
    /// Cette fenêtre retient les vues. Pas une fenêtre de choix (MLG-597) :
    /// la vue prise pour enregistrer un fichier n'est pas celle du dossier.
    pub(super) fn remembers(&self, browser: &Browser) -> bool {
        self.settings.remember_views && browser.chooser.is_none()
    }

    /// Le dossier dont l'onglet montre la vue : en colonnes, celui d'où elles
    /// partent.
    fn viewed(tab: &Tab) -> Option<PathBuf> {
        key(&tab.slots[0].place)
    }

    /// Une vue est retenue pour le dossier de l'onglet.
    pub fn view_kept(&self, tab: &Tab) -> bool {
        self.settings.remember_views
            && Self::viewed(tab).is_some_and(|path| self.views.get(&path).is_some())
    }

    /// Le mode de l'onglet a été choisi pour son dossier.
    pub(super) fn mode_kept(&self, tab: &Tab) -> bool {
        self.settings.remember_views
            && Self::viewed(tab)
                .and_then(|path| self.views.get(&path))
                .is_some_and(|view| view.mode.is_some())
    }

    /// Mode d'un dossier ouvert à part depuis `browser` : le sien ou celui
    /// par défaut ; sans mémoire des vues, celui de l'onglet d'où il part.
    pub(super) fn mode_elsewhere(&self, browser: &Browser) -> Mode {
        if self.settings.remember_views {
            self.settings.default_mode
        } else {
            browser.tab().mode
        }
    }

    /// Note un choix fait dans l'onglet actif pour son dossier.
    pub(super) fn keep_view(
        &mut self,
        id: window::Id,
        browser: &Browser,
        change: impl FnOnce(&mut FolderView),
    ) -> Task<Message> {
        self.keep_tab_view(id, self.remembers(browser), browser.tab(), change)
    }

    pub(super) fn keep_tab_view(
        &mut self,
        id: window::Id,
        remembers: bool,
        tab: &Tab,
        change: impl FnOnce(&mut FolderView),
    ) -> Task<Message> {
        let Some(path) = Self::viewed(tab).filter(|_| remembers) else {
            return Task::none();
        };
        let known = self.views.get(&path).copied().unwrap_or_default();
        let mut view = known;
        change(&mut view);
        if view == known {
            return Task::none();
        }
        self.views.set(path, view);
        self.save_views(Some(id))
    }

    pub(super) fn save_views(&mut self, id: Option<window::Id>) -> Task<Message> {
        // Un fichier illisible (abîmé, ou d'une version suivante) reste tel
        // quel : les vues ne valent alors que jusqu'à la fermeture.
        if !self.views_valid {
            return Task::none();
        }
        let sequence = self.id();
        persist(
            FolderViews::file(&self.roots.state),
            self.views.saved(),
            sequence,
            self.views_revision.clone(),
            id,
        )
    }

    /// Donne à l'onglet la vue de son dossier, et `mode` s'il n'en a pas.
    pub(super) fn recall_view(&self, tab: &mut Tab, mode: Mode) {
        let Some(path) = Self::viewed(tab).filter(|_| self.settings.remember_views) else {
            return;
        };
        let view = self.views.get(&path).copied().unwrap_or_default();
        let order = view.order.unwrap_or(Order {
            by: Sort::Name,
            descending: false,
        });
        tab.mode = view.mode.unwrap_or(mode);
        (tab.sort, tab.descending) = (order.by, order.descending);
        (tab.icon_size, tab.row_size) = (view.icon_size, view.row_size);
    }

    /// L'onglet vient d'arriver dans un dossier ; `columns` : celui d'où
    /// partaient ses colonnes. Un dossier de ces colonnes sans vue à lui y
    /// reste, tri compris : elles servent à en parcourir plusieurs.
    pub(super) fn enter_folder(&self, tab: &mut Tab, columns: Option<&Path>) {
        let Some(path) = Self::viewed(tab) else {
            return;
        };
        let inside = columns.is_some_and(|root| path.starts_with(root));
        if !inside || self.views.get(&path).is_some() {
            self.recall_view(tab, self.settings.default_mode);
        }
    }

    /// Taille des icônes et des lignes d'un onglet.
    pub fn sizes(&self, tab: &Tab) -> (f32, f32) {
        tab.sizes((self.settings.icon_size, self.settings.row_size))
    }

    /// Rend au dossier affiché la vue par défaut.
    pub(super) fn forget_view(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        browser.dialog = None;
        let forgotten = Self::viewed(browser.tab()).is_some_and(|path| self.views.forget(&path));
        if !forgotten {
            return Task::none();
        }
        let view = self.set_mode(id, browser, self.settings.default_mode);
        self.recall_view(browser.tab_mut(), self.settings.default_mode);
        Task::batch([view, self.refresh(id, browser), self.save_views(Some(id))])
    }

    /// Oublie toutes les vues ; ce qui est à l'écran ne bouge pas, hors les
    /// tailles, que les Réglages gouvernent de nouveau.
    pub(super) fn forget_views(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        self.views = FolderViews::default();
        let sizes = self.release_sizes(id, browser);
        Task::batch([sizes, self.save_views(Some(id))])
    }

    pub(super) fn release_sizes(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        let release = |app: &mut App, id, browser: &mut Browser| {
            for tab in browser.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
                (tab.icon_size, tab.row_size) = (None, None);
            }
            app.refresh(id, browser)
        };
        let mut tasks = vec![release(self, id, browser)];
        let others: Vec<_> = self.browsers.keys().copied().filter(|o| *o != id).collect();
        for other in others {
            tasks.push(self.with_browser(other, |app, browser| release(app, other, browser)));
        }
        Task::batch(tasks)
    }
}
