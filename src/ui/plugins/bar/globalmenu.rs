//! Menu global dans la barre (MLG-367) : les titres du premier niveau du menu
//! que l'application active exporte (Fichier, Édition…), après le menu de
//! l'application (`appmenu`, MLG-366), et leur carte. Le registrar et le
//! client dbusmenu vivent dans le cœur (`crate::globalmenu`, `crate::tray`) :
//! ce fichier n'en est que l'affichage.

use iced::Task;

use crate::globalmenu::{Notice, TopMenu};
use crate::ui::plugins::bar::popover;
use crate::ui::{App, Msg};

/// Préfixe des clefs d'ancre des titres du menu global : `menus:global:<id>`.
/// Il commence par `menus:` : le survol d'un titre à l'autre vaut pour eux.
pub(in crate::ui) const KEY: &str = "menus:global:";

/// Titres du menu exporté par l'application active : clef, libellé, carte.
pub(in crate::ui) fn titles(app: &App) -> Vec<(String, String, popover::Request)> {
    let Some(menu) = app.global_menu.as_ref() else {
        return Vec::new();
    };
    app.global_titles()
        .iter()
        .map(|t| {
            (
                format!("{KEY}{}", t.id),
                t.label.clone(),
                popover::Request::Global {
                    service: menu.service.clone(),
                    path: menu.path.clone(),
                    id: t.id,
                },
            )
        })
        .collect()
}

impl App {
    /// Menu global actif : hyprdesk tient le registrar. Le réglage
    /// `bar.global_menu`, automatique par défaut, suit le focus de Hyprland
    /// (MLG-418, `crate::globalmenu::active`).
    pub(in crate::ui) fn global_menu_enabled(&self) -> bool {
        self.cfg
            .bar
            .as_ref()
            .is_some_and(|b| crate::globalmenu::active(b.global_menu, self.follow_mouse))
    }

    /// Relit `input:follow_mouse` hors du fil de l'interface (démarrage,
    /// relecture de la configuration de Hyprland).
    pub(in crate::ui) fn read_follow_mouse(&self) -> Task<Msg> {
        Task::perform(
            async {
                tokio::task::spawn_blocking(crate::globalmenu::follow_mouse)
                    .await
                    .ok()
                    .flatten()
            },
            Msg::FollowMouse,
        )
    }

    /// Valeur de `input:follow_mouse` connue : le menu global automatique
    /// s'ouvre ou se ferme avec elle.
    pub(in crate::ui) fn follow_mouse_known(&mut self, f: Option<i64>) -> Task<Msg> {
        if self.follow_mouse == f {
            return Task::none();
        }
        self.follow_mouse = f;
        self.global_menu_refresh()
    }

    /// Titres du menu exporté, s'il est celui de la fenêtre active et que le
    /// réglage est activé ; aucun sinon (jamais un titre vide).
    pub(in crate::ui) fn global_titles(&self) -> &[TopMenu] {
        let active = self
            .active_window
            .as_ref()
            .map(|(c, _)| c.as_str())
            .filter(|c| !c.is_empty());
        match &self.global_menu {
            Some(m)
                if self.global_menu_enabled()
                    && self.global_registry.is_some()
                    && active == Some(m.class.as_str()) =>
            {
                &m.titles
            }
            _ => &[],
        }
    }

    /// Titre du menu global `id` actif : l'application ne l'a pas grisé.
    pub(in crate::ui) fn global_title_live(&self, id: i32) -> bool {
        self.global_titles().iter().any(|t| t.id == id && t.enabled)
    }

    /// État du menu global pour Réglages → Barre : le texte, et vrai s'il
    /// mérite l'attention (registrar tenu ailleurs, module GTK 3 absent).
    pub(in crate::ui) fn global_menu_status(&self) -> (String, bool) {
        use crate::globalmenu::Owner;
        let (mut text, mut warn) = match (&self.global_registry, &self.global_taken) {
            (Some(r), _) => {
                let n = r.lock().map(|r| r.len()).unwrap_or(0);
                (
                    crate::tr!(
                        "Registrar tenu par hyprdesk : {n} fenêtre(s) inscrite(s).",
                        n = n
                    )
                    .to_string(),
                    false,
                )
            }
            (None, Some(Owner::Other(name))) => (
                crate::tr!(
                    "Le registrar est tenu par {name} : hyprdesk ne montre pas ses menus.",
                    name = name.clone().unwrap_or_else(|| "?".into())
                )
                .to_string(),
                true,
            ),
            _ => (
                crate::i18n::tr("Registrar en cours de mise en place…").to_string(),
                false,
            ),
        };
        if !crate::globalmenu::gtk3_module_installed() {
            text.push(' ');
            text.push_str(crate::i18n::tr(
                "Applications GTK 3 : le module appmenu-gtk-module n'est pas installé.",
            ));
            warn = true;
        }
        (text, warn)
    }

    /// Message du registrar.
    pub(in crate::ui) fn global_menu_notice(&mut self, n: Notice) -> Task<Msg> {
        match n {
            Notice::Ready(registry) => {
                self.global_registry = Some(registry);
                self.global_taken = None;
                self.global_menu_refresh()
            }
            Notice::Changed => self.global_menu_refresh(),
            Notice::Taken(owner) => {
                tracing::info!(
                    "{}",
                    crate::i18n::tr("menu global : un autre programme tient le registrar")
                );
                self.global_registry = None;
                self.global_menu = None;
                self.global_taken = Some(owner);
                Task::none()
            }
            Notice::Failed(e) => {
                tracing::warn!("{}", crate::tr!("menu global : {e}", e = e));
                self.global_registry = None;
                self.global_menu = None;
                Task::none()
            }
        }
    }

    /// Relit le menu exporté par la fenêtre active (hors du fil de
    /// l'interface) ; réglage coupé ou registrar absent, l'oublie.
    pub(in crate::ui) fn global_menu_refresh(&mut self) -> Task<Msg> {
        let Some(registry) = self
            .global_registry
            .clone()
            .filter(|_| self.global_menu_enabled())
        else {
            self.global_menu = None;
            return Task::none();
        };
        Task::perform(
            crate::globalmenu::read_active(registry),
            Msg::GlobalMenuRead,
        )
    }

    /// Ouvre la carte du titre `id` : ses entrées relues à l'application
    /// (coches, grisés, raccourcis).
    pub(in crate::ui) fn global_menu_open(
        &self,
        request: u64,
        bar: iced::window::Id,
        key: String,
        service: String,
        path: String,
        id: i32,
    ) -> Task<Msg> {
        let (s, p) = (service.clone(), path.clone());
        Task::perform(
            async move { crate::globalmenu::entries(&s, &p, id).await },
            move |r| match r {
                Ok(entries) if !entries.is_empty() => Msg::PopoverReady(
                    request,
                    bar,
                    key.clone(),
                    popover::Kind::Menu {
                        entries,
                        source: popover::MenuSource::Global {
                            service: service.clone(),
                            path: path.clone(),
                        },
                    },
                ),
                Ok(_) => Msg::Noop,
                Err(e) => {
                    tracing::warn!("{}", crate::tr!("menu global : {e}", e = e));
                    Msg::Noop
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globalmenu::Menu;

    fn app() -> App {
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-globalmenu-tests/config.lua"),
            true,
        )
        .0;
        let bar = std::sync::Arc::make_mut(&mut app.cfg)
            .bar
            .get_or_insert_with(|| crate::config::BarDef {
                global_menu: crate::config::GlobalMenu::Off,
                shape: Default::default(),
                monitors: None,
                position: crate::config::BarPosition::Top,
                height: 40,
                margin: 0,
                zones: Default::default(),
                portrait: None,
                compact: crate::config::BarCompact::Auto,
                style: crate::config::BarStyle::Continuite,
                colors: Default::default(),
                convex: Default::default(),
            });
        bar.global_menu = crate::config::GlobalMenu::On;
        app.global_registry = Some(Default::default());
        app
    }

    fn kate() -> Menu {
        let top = |id: i32, label: &str, enabled: bool| TopMenu {
            id,
            label: label.into(),
            enabled,
        };
        Menu {
            class: "org.kde.kate".into(),
            service: ":1.42".into(),
            path: "/MenuBar/1".into(),
            titles: vec![
                top(1, "Fichier", true),
                top(2, "Édition", true),
                top(3, "Outils", false),
            ],
        }
    }

    fn labels(app: &App) -> Vec<String> {
        crate::ui::plugins::bar::menus::live_titles(app)
            .into_iter()
            .map(|(_, l, _)| l)
            .collect()
    }

    /// Les titres exportés suivent le menu de l'application, dans l'ordre de
    /// l'application ; « Fenêtres » et la suite après eux.
    #[test]
    fn titres_apres_le_menu_de_l_application() {
        let mut app = app();
        app.active_window = Some(("org.kde.kate".into(), "Sans titre".into()));
        let before = labels(&app);
        app.global_menu = Some(kate());
        let t = crate::ui::plugins::bar::menus::live_titles(&app);
        assert_eq!(t.len(), before.len() + 3);
        assert_eq!(t[1].0, crate::ui::plugins::bar::menus::APP);
        assert_eq!(
            t[2..5].iter().map(|x| x.1.as_str()).collect::<Vec<_>>(),
            ["Fichier", "Édition", "Outils"]
        );
        assert_eq!(t[2].0, "menus:global:1");
        assert!(matches!(
            &t[3].2,
            popover::Request::Global { service, path, id: 2 }
                if service == ":1.42" && path == "/MenuBar/1"
        ));
        assert_eq!(t[5].0, "menus:windows");
        // Grisé par l'application : affiché, inactif.
        assert!(app.bar_title_live(&t[2].2));
        assert!(!app.bar_title_live(&t[4].2));
        // Les clefs restent distinctes.
        let keys: std::collections::HashSet<_> = t.iter().map(|x| x.0.clone()).collect();
        assert_eq!(keys.len(), t.len());
    }

    /// Sans menu inscrit, fenêtre changée ou réglage coupé : rien de plus
    /// que le menu de l'application, aucun titre vide.
    #[test]
    fn rien_sans_menu_de_la_fenetre_active() {
        let mut app = app();
        app.active_window = Some(("org.kde.kate".into(), "Sans titre".into()));
        let plain = labels(&app);
        assert!(app.global_titles().is_empty());
        app.global_menu = Some(kate());
        assert_eq!(app.global_titles().len(), 3);
        // Une autre fenêtre active : le menu lu n'est plus le sien.
        app.active_window = Some(("kitty".into(), "~".into()));
        assert!(app.global_titles().is_empty());
        assert_eq!(labels(&app).len(), plain.len());
        // Réglage coupé : rien, et la relecture l'oublie.
        app.active_window = Some(("org.kde.kate".into(), "Sans titre".into()));
        std::sync::Arc::make_mut(&mut app.cfg)
            .bar
            .as_mut()
            .unwrap()
            .global_menu = crate::config::GlobalMenu::Off;
        assert!(app.global_titles().is_empty());
        let _ = app.global_menu_refresh();
        assert_eq!(app.global_menu, None);
        // Sans fenêtre active, ni menu de l'application ni menu exporté.
        app.active_window = None;
        assert!(labels(&app).iter().all(|l| l != "Fichier"));
    }

    /// Automatique (MLG-418) : le menu suit le focus de Hyprland, en direct.
    #[test]
    fn automatique_suit_le_focus() {
        let mut app = app();
        std::sync::Arc::make_mut(&mut app.cfg)
            .bar
            .as_mut()
            .unwrap()
            .global_menu = crate::config::GlobalMenu::Auto;
        app.active_window = Some(("org.kde.kate".into(), "notes.md — Kate".into()));
        app.global_menu = Some(kate());
        // focus inconnu, puis focus qui suit la souris : inactif
        assert!(!app.global_menu_enabled());
        let _ = app.follow_mouse_known(Some(1));
        assert!(!app.global_menu_enabled() && app.global_titles().is_empty());
        assert_eq!(app.global_menu, None, "relecture : menu oublié");
        // focus au clic : actif
        let _ = app.follow_mouse_known(Some(0));
        assert!(app.global_menu_enabled());
        app.global_menu = Some(kate());
        assert_eq!(app.global_titles().len(), 3);
        // choix explicite : le focus n'y fait rien
        std::sync::Arc::make_mut(&mut app.cfg)
            .bar
            .as_mut()
            .unwrap()
            .global_menu = crate::config::GlobalMenu::On;
        let _ = app.follow_mouse_known(Some(1));
        assert!(app.global_menu_enabled());
    }

    /// Un autre programme tient le registrar : la table est oubliée.
    #[test]
    fn registrar_tenu_ailleurs() {
        let mut app = app();
        app.global_menu = Some(kate());
        let _ = app.global_menu_notice(Notice::Taken(crate::globalmenu::Owner::Other(Some(
            "plasmashell".into(),
        ))));
        assert!(app.global_registry.is_none() && app.global_menu.is_none());
        assert!(matches!(
            app.global_taken,
            Some(crate::globalmenu::Owner::Other(Some(ref n))) if n == "plasmashell"
        ));
    }
}
