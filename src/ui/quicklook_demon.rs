//! Le Coup d'œil monté par le démon (MLG-462) : le composant
//! `quicklook::QuickLook` tient son état, ses messages, sa vue et ses
//! abonnements ; le démon lui prête son apparence (polices, thème, icônes,
//! menu commun) et son contexte (thème d'icônes, applications, échelle des
//! écrans, veille), ouvre et ferme sa surface, et fait ce qu'il lui rend
//! (`Sortie`) : fermer en rendant le clavier (recherche `:f`, dialogue de
//! fichiers, bureau levé), afficher dans le dossier, lancer une application.

use std::convert::Infallible;
use std::path::PathBuf;

use iced::window::Id;
use iced::{Color, Element, Font, Task};

use super::menu::Line;
use super::quicklook::{self, Apparence, Contexte, QlMsg, QuickLook, Sortie, Surface};
use super::{App, Monitor, Msg};
use crate::config::Config;

/// Le contexte du Coup d'œil, tiré des champs du démon (empruntés à part :
/// la carte, elle, est empruntée en écriture).
fn contexte<'a>(
    cfg: &'a Config,
    apps: &'a [crate::launch::AppInfo],
    monitors: &[Monitor],
) -> Contexte<'a> {
    Contexte {
        icon_theme: cfg.general.icon_theme.as_deref(),
        apps,
        échelle: quicklook::plus_haute_échelle(monitors.iter().map(|m| m.scale)),
        veille: crate::idle_video::coup_d_oeil_retient(&cfg.general.idle, crate::policy::get()),
    }
}

impl Apparence for App {
    fn police(&self) -> Font {
        self.font
    }

    fn police_titre(&self) -> Font {
        self.title_font()
    }

    fn thème(&self) -> &crate::config::Theme {
        &self.cfg.general.theme
    }

    fn icône(
        &self,
        nom: &str,
        taille: f32,
        teinte: Color,
    ) -> Option<Element<'static, Infallible>> {
        self.icon_named_as(nom, taille, teinte)
    }

    fn menu<'a>(
        &'a self,
        lignes: &[Line<QlMsg>],
        choisie: Option<usize>,
        alpha: f32,
    ) -> Element<'a, QlMsg> {
        self.menu_lines(self.menu_ink(alpha), lignes, choisie, |m| m)
            .into()
    }
}

impl App {
    /// `hyprdesk quicklook <chemin>…` : ouvre la carte sur le premier chemin
    /// (les autres sont ses voisins), ou la reprend s'il y en a une : la
    /// fenêtre garde alors sa taille et sa place. Le commutateur et « Forcer
    /// à quitter » se referment. `ancre` : sur quoi centrer la fenêtre.
    pub(super) fn quicklook_open(
        &mut self,
        paths: Vec<PathBuf>,
        index: usize,
        ancre: crate::portal_fenetre::Ancre,
    ) -> Task<Msg> {
        if paths.is_empty() {
            return Task::none();
        }
        let ctx = contexte(&self.cfg, &self.apps, &self.monitors);
        if let Some(q) = self.quicklook.as_mut() {
            return q.reprendre(paths, index, &ctx).map(Msg::QuickLook);
        }
        // Depuis le lanceur, un calque : son voile plein écran, au-dessus de
        // toutes les fenêtres et au clavier exclusif, cacherait une fenêtre.
        let mut q = QuickLook::nouveau(paths, index, self.search.is_none());
        let win = q.win;
        let surface = q.surface(ancre);
        let load = q.charger(&ctx).map(Msg::QuickLook);
        self.quicklook = Some(q);
        match surface {
            Surface::Fenêtre(settings) => Task::batch([
                self.close_switcher(),
                self.close_force_quit(),
                Task::done(Msg::NewBaseWindow { settings, id: win }),
                self.sync_modes(),
                load,
            ]),
            Surface::Calque(settings) => Task::batch([
                self.close_switcher(),
                self.close_force_quit(),
                Task::done(Msg::NewLayerShell { settings, id: win }),
                load,
            ]),
        }
    }

    /// Un message du Coup d'œil : la carte le traite, le démon fait ce
    /// qu'elle lui rend.
    pub(super) fn quicklook_update(&mut self, m: QlMsg) -> Task<Msg> {
        // La commande d'une application choisie arrive carte fermée.
        if let QlMsg::Run(cmd) = m {
            return self.run_from_desktop(cmd, false);
        }
        let ctx = contexte(&self.cfg, &self.apps, &self.monitors);
        let Some(q) = self.quicklook.as_mut() else {
            return Task::none();
        };
        let (t, sortie) = q.update(m, &ctx);
        let t = t.map(Msg::QuickLook);
        match sortie {
            None => t,
            Some(Sortie::Fermer) => Task::batch([t, self.close_quicklook()]),
            Some(Sortie::Révéler(p)) => {
                Task::batch([t, self.close_quicklook(), self.reveal_path(p)])
            }
            Some(Sortie::Lancer(cmd)) => Task::batch([t, self.run_from_desktop(cmd, false)]),
            Some(Sortie::Icônes(noms)) => Task::batch(
                std::iter::once(t)
                    .chain(noms.iter().map(|n| self.want_icon(n)))
                    .collect::<Vec<_>>(),
            ),
        }
    }

    /// Une touche dans la fenêtre du Coup d'œil (MLG-362).
    pub(super) fn quicklook_key(&mut self, key: &iced::keyboard::Key) -> Task<Msg> {
        match self
            .quicklook
            .as_ref()
            .and_then(|q| q.touche(key, self.mods.control()))
        {
            Some(m) => self.quicklook_update(m),
            None => Task::none(),
        }
    }

    /// Afficher dans le dossier (MLG-369) : le gestionnaire de fichiers
    /// choisi ouvre le dossier de `path`, le fichier sélectionné ; l'échec
    /// est montré.
    pub(super) fn reveal_path(&self, path: PathBuf) -> Task<Msg> {
        let apps = self.cfg.general.apps.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::filemanager::reveal(&apps, &path))
                    .await
                    .unwrap_or(Err("tâche interrompue".into()))
            },
            |r| {
                if let Err(e) = r {
                    tracing::warn!("{}", crate::tr!("afficher dans le dossier : {e}", e = e));
                    crate::hypr::notify(
                        0,
                        8000,
                        &crate::tr!("Affichage dans le dossier impossible : {e}", e = e),
                    );
                }
                Msg::Noop
            },
        )
    }

    pub(super) fn close_quicklook(&mut self) -> Task<Msg> {
        let was_window = self.quicklook.as_ref().is_some_and(|q| q.fenetre);
        let close = self.close_quicklook_surface();
        if was_window {
            // Le bureau levé reprend son clavier exclusif, s'il l'avait.
            Task::batch([close, self.sync_modes()])
        } else {
            close
        }
    }

    /// La surface du Coup d'œil est fermée (par Hyprland pour la fenêtre) :
    /// la suite de `close_quicklook`, sans fermer de nouveau la surface.
    pub(super) fn quicklook_closed(&mut self) -> Task<Msg> {
        let Some(q) = self.quicklook.take() else {
            return Task::none();
        };
        let fenetre = q.fenetre;
        q.fermer();
        if !fenetre {
            return Task::none();
        }
        self.rendre_clavier_au_dialogue();
        self.sync_modes()
    }

    /// Ouvert depuis le dialogue de fichiers (MLG-380) : sa fenêtre reprend
    /// le clavier de Hyprland (MLG-434 : sinon il va à la fenêtre sous la
    /// souris).
    fn rendre_clavier_au_dialogue(&self) {
        if let Some(titre) = self
            .filechooser
            .carte
            .as_ref()
            .map(|f| super::filechooser::window_title(&f.req))
            .filter(|_| !cfg!(test))
        {
            std::thread::spawn(move || crate::portal_fenetre::focaliser(&titre));
        }
    }

    fn close_quicklook_surface(&mut self) -> Task<Msg> {
        // Une conversion en cours est abandonnée, son outil tué.
        let Some(win) = self.quicklook.take().map(QuickLook::fermer) else {
            return Task::none();
        };
        if self.search.is_some() {
            // La recherche de `:f` reprend la saisie là où elle était.
            return Task::batch([
                iced::window::close(win),
                iced::widget::operation::focus(super::search::INPUT_ID),
            ]);
        }
        if self.filechooser.carte.is_some() {
            // Le dialogue de fichiers : sa fenêtre reprend le clavier de
            // Hyprland, son champ celui de la carte.
            self.rendre_clavier_au_dialogue();
            return Task::batch([
                iced::window::close(win),
                iced::widget::operation::focus(super::filechooser::INPUT_ID),
            ]);
        }
        iced::window::close(win)
    }

    /// Place laissée à l'image du Coup d'œil ouvert, en pixels de l'écran.
    #[cfg(test)]
    pub(super) fn quicklook_boîte(&self) -> Option<(u32, u32)> {
        let échelle = quicklook::plus_haute_échelle(self.monitors.iter().map(|m| m.scale));
        self.quicklook.as_ref().map(|q| q.boîte(échelle))
    }

    /// Une fenêtre a changé de taille : celle du Coup d'œil fait suivre la
    /// trame de la vidéo (MLG-437).
    pub(super) fn quicklook_resized(&mut self, id: Id, size: iced::Size) {
        let échelle = quicklook::plus_haute_échelle(self.monitors.iter().map(|m| m.scale));
        if let Some(q) = self.quicklook.as_mut().filter(|q| q.win == id) {
            q.redimensionner((size.width, size.height), échelle);
        }
    }

    /// Titre de la fenêtre du Coup d'œil (aucun pour les autres surfaces).
    pub(in crate::ui) fn quicklook_title(&self, id: Id) -> Option<String> {
        self.quicklook
            .as_ref()
            .filter(|q| q.win == id && q.fenetre)
            .map(|_| quicklook::window_title())
    }

    /// Lignes du menu « Ouvrir avec… » de la carte ouverte.
    pub(super) fn quicklook_open_with_lines(&self) -> Vec<Line<QlMsg>> {
        self.quicklook
            .as_ref()
            .map(|q| q.open_with_lines(&self.apps))
            .unwrap_or_default()
    }

    /// Abonnements du Coup d'œil ouvert.
    pub(super) fn quicklook_subscription(&self) -> Option<iced::Subscription<Msg>> {
        self.quicklook
            .as_ref()
            .map(|q| q.abonnement().map(Msg::QuickLook))
    }

    pub(in crate::ui) fn view_quicklook(&self) -> Element<'_, Msg> {
        match &self.quicklook {
            Some(q) => q.view(self, &self.apps).map(Msg::QuickLook),
            None => iced::widget::Space::new().into(),
        }
    }
}
