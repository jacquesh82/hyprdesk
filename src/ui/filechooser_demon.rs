//! Le dialogue de fichiers monté par le démon (MLG-462) : le composant
//! `filechooser::Dialogue` tient la carte, la file des demandes, ses
//! messages, ses touches et sa vue ; le démon lui prête son contexte
//! (thème d'icônes, index, touches tenues, largeur de la fenêtre, Coup d'œil
//! ouvert) et son apparence, et fait ce qu'il lui rend (`Sortie`).

use iced::window::Id;
use iced::{Element, Task};

use super::filechooser::{Contexte, FcMsg, Sortie};
use super::{App, Msg};

impl App {
    /// Le contexte de la carte, tiré des champs du démon.
    fn filechooser_ctx(&self) -> Contexte {
        Contexte {
            icon_theme: self.cfg.general.icon_theme.clone(),
            index: crate::fileindex::IndexConfig::depuis_general(&self.cfg.general),
            mods: self.mods,
            largeur: self.filechooser_window_w(),
            coup_d_oeil: self.quicklook.is_some(),
        }
    }

    /// Largeur de la fenêtre du dialogue, si Hyprland l'a déjà dite.
    fn filechooser_window_w(&self) -> Option<f32> {
        let win = self.filechooser.fenêtre()?;
        self.sizes.get(&win).map(|s| s.width)
    }

    /// Ce que la carte rend au démon, après sa tâche.
    fn filechooser_suite(&mut self, t: Task<FcMsg>) -> Task<Msg> {
        let mut out = vec![t.map(Msg::FileChooser)];
        for s in self.filechooser.sorties() {
            out.push(match s {
                Sortie::Ouvrir { settings, id } => Task::batch([
                    self.close_switcher(),
                    self.close_force_quit(),
                    Task::done(Msg::NewBaseWindow { settings, id }),
                ]),
                Sortie::CoupDOeil { paths, at, ancre } => self.quicklook_open(paths, at, ancre),
                Sortie::FermerCoupDOeil => self.close_quicklook(),
                Sortie::Icônes(noms) => {
                    Task::batch(noms.iter().map(|n| self.want_icon(n)).collect::<Vec<_>>())
                }
            });
        }
        Task::batch(out)
    }

    /// Un message de la carte ou du service.
    pub(super) fn filechooser_update(&mut self, m: FcMsg) -> Task<Msg> {
        let ctx = self.filechooser_ctx();
        let t = self.filechooser.update(m, ctx);
        self.filechooser_suite(t)
    }

    /// Une touche dans la fenêtre du dialogue.
    pub(super) fn filechooser_key(&mut self, key: &iced::keyboard::Key) -> Task<Msg> {
        let ctx = self.filechooser_ctx();
        let t = self.filechooser.touche(key, ctx);
        self.filechooser_suite(t)
    }

    /// La fenêtre élargie : le panneau d'aperçu replié par la fenêtre
    /// étroite reparaît, sur la ligne choisie (MLG-415).
    pub(super) fn filechooser_panel_follow(&mut self) -> Task<Msg> {
        let ctx = self.filechooser_ctx();
        let t = self.filechooser.suivre(ctx);
        self.filechooser_suite(t)
    }

    /// La surface de la carte s'est fermée sans réponse : annulé, et la
    /// suivante s'ouvre. `None` : pas la surface de la carte.
    pub(super) fn filechooser_closed(&mut self, id: Id) -> Option<Task<Msg>> {
        let ctx = self.filechooser_ctx();
        let t = self.filechooser.fermée(id, ctx)?;
        Some(self.filechooser_suite(t))
    }

    /// Le panneau d'aperçu est-il montré (voulu, fenêtre assez large) ?
    #[cfg(test)]
    pub(super) fn filechooser_panel_shown(&self) -> bool {
        self.filechooser.carte.as_ref().is_some_and(|f| {
            super::filechooser::panel_shown(f.panel.wanted, self.filechooser_window_w())
        })
    }

    /// L'horloge du panneau tourne : un rendu en cours (seuil, animation de
    /// l'indicateur, délai) ou le fondu du dépli.
    pub(super) fn filechooser_panel_animating(&self) -> bool {
        self.filechooser.animé(self.filechooser_window_w())
    }

    /// Titre de la fenêtre du dialogue (aucun pour les autres surfaces).
    pub(in crate::ui) fn filechooser_title(&self, id: Id) -> Option<String> {
        self.filechooser.titre(id)
    }

    /// La fenêtre du dialogue (MLG-434) : la carte seule, qui la remplit.
    pub(in crate::ui) fn view_filechooser(&self) -> Element<'_, Msg> {
        self.filechooser
            .vue(self, self.filechooser_window_w(), false)
            .map(Msg::FileChooser)
    }

    /// L'aperçu (`hyprdesk preview`) : la carte encadrée comme la fenêtre
    /// l'est par Hyprland (coins, bordure, ombre), centrée dans sa scène.
    pub(in crate::ui) fn view_filechooser_framed(&self) -> Element<'_, Msg> {
        self.filechooser
            .vue(self, self.filechooser_window_w(), true)
            .map(Msg::FileChooser)
    }

    /// Aperçu (`hyprdesk preview`) : la carte d'une demande, son dossier lu
    /// aussitôt (les scènes n'exécutent pas les tâches).
    pub(in crate::ui) fn filechooser_preview(
        &mut self,
        req: crate::filechooser::Request,
        at: std::path::PathBuf,
        bookmarks: &str,
        confirm: bool,
        choisi: Option<std::path::PathBuf>,
    ) {
        let theme = self.cfg.general.icon_theme.clone();
        self.filechooser
            .exemple(theme.as_deref(), req, at, bookmarks, confirm, choisi);
    }
}
