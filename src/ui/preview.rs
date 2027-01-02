//! Aperçu interactif isolé : mêmes vues, données locales, aucun IPC ni lancement.
use super::panel::SliderEdit;
use super::plugins::{PluginMsg, desktop, icons};
use super::*;
use crate::config::{Anchor, BarDef, BarItem, BarPosition, Origin, Selector, WidgetDef};
use iced::widget::{Stack, container, pin};

mod demo;

#[derive(Debug, Clone)]
enum PreviewMsg {
    Ui(Box<Msg>),
    Capture,
    Captured(iced::window::Screenshot),
    Inspect,
    Inspected(iced::window::Screenshot),
    BarGesture,
}

struct Preview {
    app: App,
    desktop: Id,
    bar: Id,
    output: Option<PathBuf>,
    scene: usize,
    remaining_scenes: std::collections::VecDeque<usize>,
    size: Size,
    /// La boîte d'impression du portail Print (MLG-425), une vraie fenêtre
    /// hors de l'`App` : montrée au centre dans ses scènes.
    impression: Option<crate::portal_impression_carte::Boîte>,
    /// La carte « Ajouter un lanceur » du portail DynamicLauncher (MLG-430),
    /// une vraie fenêtre elle aussi.
    lanceur: Option<crate::portal_lanceur_carte::Carte>,
    /// La carte « Informations personnelles » du portail Account (MLG-426),
    /// pour le compte factice des scènes.
    compte: Option<crate::portal_compte_carte::Carte>,
    /// La carte « Accès à un périphérique USB » du portail Usb (MLG-433),
    /// pour deux périphériques factices.
    usb: Option<crate::portal_usb_carte::Carte>,
    /// La carte « Contrôle à distance » du portail RemoteDesktop (MLG-429),
    /// pour une application d'assistance factice.
    bureau_distant: Option<crate::portal_bureau_distant_carte::Carte>,
    /// Le dialogue de fichiers du portail (MLG-462 : montré par le socle,
    /// hors de l'`App`), dessiné ici à l'apparence du démon.
    dialogue: super::filechooser::Dialogue,
}

const SCENES: [&str; 287] = [
    "desktop",
    "typography",
    "icons",
    "wallpaper",
    "widgets",
    "bar",
    "effects",
    "volume",
    "calendar",
    "workspaces",
    "screens",
    "launcher",
    "apps",
    "assistant",
    "plugins",
    "share",
    "launcher-idle",
    "launcher-hover",
    "launcher-top",
    "launcher-left",
    "launcher-right",
    "launcher-popup",
    "chat",
    "theme",
    "bureau",
    "launcher-opening",
    "launcher-menu-opening",
    "launcher-launching",
    "launcher-bright",
    "launcher-dark",
    "launcher-menu-long",
    "layouts",
    "tour",
    "veille",
    "mode-launcher",
    "mode-hidden",
    "osd",
    "animations",
    "animations-effets",
    "polkit",
    "impression",
    "impression-sans-cups",
    "lanceur",
    "compte",
    "usb",
    "bureau-distant",
    "notifications",
    // Résumé du Silence (HIG PAT-20).
    "notifications-resume",
    "probleme",
    "recherche",
    "presse-papiers",
    "caracteres",
    "caracteres-recherche",
    "reglages",
    "son",
    "energie",
    "date-heure",
    "reseau",
    "bluetooth",
    "menu-icone",
    "proprietes",
    "menu-dock",
    "menu-dock-long",
    "menu-edition",
    "fenetres",
    "connexion",
    "luminosite",
    "plugin-config",
    "applications",
    "lanceur-central",
    "clavier-souris",
    "raccourcis-applications",
    "ecran-connexion",
    "mots-de-passe",
    "coffre-creation",
    "coffre-sauvegarde",
    "coffre-pret",
    "launcher-keyboard",
    "mymfa-fenetre",
    "mymfa-mots-de-passe",
    "mymfa-activite",
    "ia-services",
    "smartui",
    "a-propos",
    // Réglages → Stockage (MLG-467) : disques, occupation, ménage.
    "stockage",
    "stockage-occupation",
    "stockage-carte",
    "stockage-menage",
    // Réglages → Langue et région (MLG-469).
    "langue-region",
    "chat-welcome",
    "chat-writing",
    "chat-waiting",
    "chat-offline",
    "chat-still",
    "raccourcis",
    "raccourcis-essentiels",
    "raccourcis-ajout",
    "raccourcis-personnels",
    "bar-idle",
    "bar-hover",
    "bar-pressed",
    "bar-workspace-switch",
    "bar-controls",
    "bar-menu-switch",
    "bar-menu-closing",
    "bar-menu-shell",
    "bar-menu-workspaces",
    "bar-menu-window",
    "bar-menu-help",
    "bar-menu-desktop",
    "bar-menu-global",
    "bar-bottom",
    "bar-overflow",
    "bar-majs-progression",
    // Module Sauvegarde (MLG-374) : à jour, copie en cours (42 %), échec.
    "bar-sauvegarde",
    // Module Partage d'écran (MLG-428) : un partage en cours, à l'accent.
    "bar-partage",
    "bar-still",
    "bar-graphite-idle",
    "bar-graphite-pressed",
    "bar-graphite-switch",
    "bar-graphite-bottom",
    "bar-graphite-urgent",
    "controls-desktop",
    "overview",
    "menu-fenetre",
    "bar-selector-relief",
    "bar-selector-rail",
    "bar-selector-miniatures",
    "bar-selector-icones",
    "bar-selector-notif",
    "bar-graphite-edit",
    "bar-island-idle",
    "bar-island-hover",
    "bar-island-bottom",
    "bar-island-still",
    "bar-island-pressed",
    "bar-island-switch",
    "bar-island-notif",
    "bar-island-activity",
    "bar-island-urgent",
    "bar-convex-idle",
    "bar-convex-pressed",
    "bar-convex-switch",
    "bar-convex-urgent",
    "bar-convex-controls",
    "bar-convex-calendar",
    "bar-convex-opening",
    "bar-convex-bottom",
    "bar-convex-still",
    "bar-convex-merge",
    "bar-convex-settings",
    "bar-convex-launcher",
    "bar-convex-sides",
    "bar-convex-dock-shown",
    "bar-convex-notification",
    "wizard-1",
    "wizard-2",
    "wizard-3",
    "wizard-4",
    "wizard-5",
    "wizard-6",
    "wizard-7",
    "wizard-8",
    "wizard-9",
    "wizard-10",
    "performance",
    "fenetres-style",
    "fenetres-style-windows",
    "fenetres-style-macos",
    "fenetres-style-kinesis",
    "fenetres-assistant-modele",
    "fenetres-assistant-fenetres",
    "fenetres-assistant-mosaique",
    "fenetres-assistant-gestes",
    "fenetres-assistant-resume",
    "fenetres-assistant-fait",
    "fenetres-apparence",
    "fenetres-regles",
    "curseur",
    // Réglages → Gestes avec les gestes système par défaut (HIG ENT-03).
    "gestes",
    "environnement",
    "panorama-media",
    "panorama-system",
    "panorama-clock",
    "panorama-split",
    "panorama-video",
    "panorama-video-veil",
    "panorama-still",
    "panorama-forest",
    "panorama-telemetry",
    "panorama-studio",
    "panorama-applications",
    "panorama-webradio",
    "panorama-meteo",
    "panorama-youtube",
    "panorama-youtube-bande",
    "panorama-meteo-accueil",
    "panorama-meteo-reglages",
    "panorama-notes-reglages",
    // StreamDeck : le pavé dans la zone d'accueil du côte à côte (deux pages),
    // vide, seul dans la bande du profil Raccourcis, puis son panneau.
    "panorama-quicklook",
    "panorama-quicklook-seul",
    "panorama-quicklook-vide",
    "panorama-streamdeck",
    "panorama-streamdeck-vide",
    "panorama-streamdeck-bande",
    "panorama-streamdeck-reglages",
    "panorama-indicateurs",
    "panorama-plateformes",
    "panorama-lecture",
    "panorama-musique",
    "panorama-musique-lecture",
    "panorama-raccourcis",
    "panorama-raccourcis-lecture",
    "panorama-catalogue",
    "panorama-a-jour",
    "panorama-paquets",
    "panorama-maj",
    "panorama-config-style",
    "panorama-config-composition",
    "panorama-config-shortcuts",
    "panorama-config-modules",
    "panorama-config-lecteur",
    "panorama-config-video",
    "bar-notifications",
    // Carte Notifications au clavier : la deuxième carte porte l'anneau
    // (HIG ENT-01).
    "bar-notifications-clavier",
    // Accès clavier complet (HIG ENT-01) : Réglages → Clavier et souris, la
    // première commande du contenu porte l'anneau.
    "acces-clavier",
    "bar-unread",
    "bar-island-unread",
    "reglages-valeur-saisie",
    // Menus contextuels (HIG ENT-07) : carte d'espace, carte de notification,
    // module de barre.
    "menu-espace",
    "bar-menu-notification",
    "bar-menu-module",
    // Paquet « Notifications » des Réglages (HIG PAT-07).
    "reglages-notifications",
    // Boîte « Forcer à quitter » et sa confirmation (HIG ENT-10).
    "forcer-quitter",
    "forcer-quitter-confirmation",
    // Carte des îlots (MLG-894) : un nouveau, puis un connu avec un refus.
    "ilots",
    "ilots-connu",
    // Échelle des curseurs des Réglages (HIG SEL-09) : Thème → Composants,
    // bornes sous chaque curseur, graduations sous ceux de dix pas au plus.
    "reglages-echelle",
    // Tailles des widgets du bureau (HIG SYS-15) : horloge très grande et
    // calendrier grand, puis les deux en petit.
    "widgets-tailles",
    "widgets-petits",
    // Apparence des icônes d'application (HIG ICO-10) : sombre, puis teintée.
    "icones-sombres",
    "icones-teintees",
    // Réglages → Thème → Couleurs : l'apparence des icônes (HIG ICO-10).
    "reglages-icones",
    // Réglages → Thème → Composants, onglet Fond d'écran : onglets internes
    // et sections (images, cadrage, retouche, fonds animés, verre).
    "reglages-composants",
    // Réglages → Thème → Surfaces (MLG-336) : matériau et transparence de
    // chaque surface, le dock en verre clair.
    "reglages-surfaces",
    // Réglages → Bureau → Coins actifs (MLG-412) : sous l'action de chaque
    // coin réglé, la touche à tenir ; le coin bas-gauche demande ⌃ Ctrl.
    "reglages-coins",
    // Réglages → Applications → Permissions des applications (MLG-388) : qui
    // répond, la caméra accordée à Firefox, refusée à Signal, la position à
    // la ville.
    "reglages-permissions",
    // Coup d'œil (MLG-362) : un code coloré, une image, la fiche d'un dossier.
    "expose",
    "expose-filtre",
    "coup-doeil-texte",
    "coup-doeil-image",
    // L'occupation d'un dossier (MLG-417), puis pendant son calcul.
    "coup-doeil-dossier",
    "coup-doeil-dossier-calcul",
    // Coup d'œil : la première page d'un PDF, la vignette d'une vidéo, un son
    // et sa pochette (fiches, avec l'outil manquant, sans poppler ou ffmpeg).
    "coup-doeil-pdf",
    "coup-doeil-video",
    "coup-doeil-son",
    // Coup d'œil (MLG-437) : un son sans pochette, sa forme d'onde jouée en
    // partie.
    "coup-doeil-onde",
    // Coup d'œil : le menu « Ouvrir avec… » d'un code source.
    "coup-doeil-ouvrir-avec",
    // Coup d'œil (MLG-436) : une page HTML rendue par Firefox, image et CSS
    // relatifs compris ; sa source au bouton « Source ».
    "coup-doeil-page",
    "coup-doeil-page-source",
    // Coup d'œil (MLG-416) : un document de bureautique converti par
    // LibreOffice, ses pages qui défilent.
    "coup-doeil-document",
    "coup-doeil-modele",
    // Dialogue de fichiers hyprdesk (MLG-380) : ouvrir, filtres et options
    // de l'application ; enregistrer, la confirmation avant d'écraser.
    "dialogue-fichiers-ouvrir",
    "dialogue-fichiers-enregistrer",
    // Un dossier choisi : son occupation dans le panneau (MLG-417).
    "dialogue-fichiers-dossier",
    // Réglages → Sauvegarde (MLG-374) : disque externe choisi, copie d'il y
    // a 12 min, un second disque branché.
    "sauvegarde",
    // Réglages → Sauvegarde : une copie parcourue, un fichier supprimé depuis.
    "sauvegarde-restaurer",
    // Réglages → Sauvegarde : profil actif tout neuf et débranché, les copies
    // sont sur un autre disque ; puis les destinations, et les dossiers.
    "sauvegarde-a-faire",
    "sauvegarde-destinations",
    "sauvegarde-dossiers",
    // Réglages → Sauvegarde (MLG-460) : copie du minuteur suivie en direct,
    // dossiers effectifs (une sélection de HyprFiles), historique.
    "sauvegarde-en-cours",
    // Assistant d'installation iced (MLG-423) : le choix du mode, puis
    // l'avancement des étapes (une en cours, un avertissement, le journal).
    "installation",
    "installation-avancement",
    // Lanceur (MLG-443) : « scout » trouve HyprFiles par un mot-clé, une
    // autre par son programme ; sous-titre dans la liste, puis dans la grille.
    "recherche-mots",
    "applications-mots",
    // Paquet « Concentration » (MLG-479) : Travail en service, ses réglages
    // ouverts, une application qui demande le silence.
    "reglages-concentration",
    // Temps d'écran, Accessibilité, Confidentialité et sécurité (MLG-482 à
    // MLG-484) : une journée d'exemple, Orca installé, des permissions.
    "reglages-temps-ecran",
    "reglages-accessibilite",
    "reglages-confidentialite",
    "reglages-confidentialite-capture",
    // Utilisateurs et groupes (MLG-486) : des comptes d'exemple, l'un
    // ouvert. Comptes Internet (MLG-487) : Mindlog.ID connecté, puis sans
    // compte.
    "reglages-utilisateurs",
    "reglages-comptes-internet",
    "reglages-comptes-internet-connexion",
    // Imprimantes et scanners (MLG-488) : une imprimante et ses encres, une
    // découverte, un travail, une recherche sur le réseau, un scanner.
    "reglages-imprimantes",
    // Thème → Thèmes, section Icônes (MLG-519, MLG-520) : thème d'icônes,
    // import, pack SmartUI et son aperçu.
    "reglages-themes-icones",
    // Carte des workspaces, à mi-chemin : en grille, et au bord du globe.
    "carte-workspaces",
    "carte-workspaces-globe",
];

pub fn run(output: Option<PathBuf>) -> iced::Result {
    // Les chemins montrés partent du dossier de démonstration, comme d'un
    // dossier personnel : rien du poste dans une capture (MLG-457).
    super::quicklook::show_home_as(demo::home().to_path_buf());
    let panorama_only = std::env::var("HYPRDESK_PREVIEW_SCENES").is_ok_and(|s| {
        !s.is_empty()
            && s.split(',')
                .all(|name| name.trim().starts_with("panorama-"))
    });
    let scale = std::env::var("HYPRDESK_PREVIEW_SCALE")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(1.0)
        .clamp(1.0, 3.0);
    let width = std::env::var("HYPRDESK_PREVIEW_WIDTH")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(1440.0)
        .clamp(640.0, 2560.0);
    let height = std::env::var("HYPRDESK_PREVIEW_HEIGHT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(900.0)
        .clamp(if panorama_only { 240.0 } else { 480.0 }, 2560.0);
    iced::application(
        move || Preview::boot(output.clone(), Size::new(width, height)),
        Preview::update,
        Preview::view,
    )
    .settings(iced::Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        ..Default::default()
    })
    .title(crate::i18n::tr("hyprdesk · aperçu isolé"))
    .window_size(Size::new(width, height))
    .scale_factor(move |_: &Preview| scale)
    .theme(|p: &Preview| p.app.theme.clone())
    .subscription(|p: &Preview| {
        let frames = if p.app.launcher_animating() && p.app.convex_options().is_none() {
            iced::window::frames().map(|_| PreviewMsg::Ui(Box::new(Msg::Frame)))
        } else if p.app.animating() {
            iced::time::every(Duration::from_millis(16))
                .map(|_| PreviewMsg::Ui(Box::new(Msg::Frame)))
        } else {
            Subscription::none()
        };
        let capture = iced::event::listen_with(|event, _, _| match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::F12),
                ..
            }) => Some(PreviewMsg::Inspect),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                Some(PreviewMsg::Ui(Box::new(Msg::Released)))
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => Some(PreviewMsg::Ui(Box::new(Msg::BarDragCancel))),
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => {
                Some(PreviewMsg::Ui(Box::new(Msg::Key(Id::unique(), key))))
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                Some(PreviewMsg::Ui(Box::new(Msg::Modifiers(modifiers))))
            }
            _ => None,
        });
        Subscription::batch([frames, capture])
    })
    .run()
}

/// Relevé simulé du widget système de l'aperçu, à sa taille (HIG SYS-15) :
/// les lignes que le démon relèverait, avec des valeurs fixes.
fn preview_system(family: config::WidgetFamily) -> widgets::Value {
    use config::SysItem;
    let items = widgets::system_items(&[SysItem::Cpu, SysItem::Ram], family);
    widgets::Value::Sys(
        items
            .iter()
            .map(|item| {
                let (label, value, ratio) = match item {
                    SysItem::Cpu => (crate::i18n::tr("CPU").to_string(), "12 %", Some(0.12)),
                    SysItem::Ram => (
                        crate::i18n::tr("RAM").to_string(),
                        "4,2 / 16 Gio",
                        Some(0.26),
                    ),
                    SysItem::Load => (
                        crate::i18n::tr("Charge").to_string(),
                        "0.42 0.38 0.31",
                        None,
                    ),
                    SysItem::Uptime => (crate::i18n::tr("Allumé").to_string(), "3 h 12", None),
                    SysItem::Disk(mount) => (mount.clone(), "182 / 476 Gio", Some(0.38)),
                };
                widgets::SysLine {
                    label,
                    value: value.into(),
                    ratio,
                }
            })
            .collect(),
    )
}

fn widget(id: &str, kind: WidgetKind, anchor: Anchor) -> WidgetDef {
    WidgetDef {
        family: Default::default(),
        origin: Origin::User,
        sel: Selector::default(),
        id: id.into(),
        type_id: id.into(),
        kind,
        anchor,
        x: 0.0,
        y: 0.0,
        size: 0.0,
        interval: Duration::from_secs(1),
        card: true,
        in_bar: false,
        screen: Default::default(),
        if_missing: Default::default(),
    }
}

impl Preview {
    fn boot(output: Option<PathBuf>, size: Size) -> (Self, Task<PreviewMsg>) {
        let (mut app, _) = App::boot_with(PathBuf::from("/tmp/hyprdesk-preview/config.lua"), true);
        let (desktop, bar) = (Id::unique(), Id::unique());
        app.font = crate::fonts::DEFAULT;
        app.monitors = vec![Monitor {
            dpms_off: false,
            name: crate::i18n::tr("APERÇU").into(),
            width: size.width as u32,
            height: size.height as u32,
            workspace: "1".into(),
            base: String::new(),
            focused: true,
            reserved: (0.0, 44.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
            scale: 1.0,
        }];
        app.surfaces
            .insert(desktop, crate::i18n::tr("APERÇU").into());
        app.sizes.insert(desktop, size);
        app.raised.insert(desktop);
        app.visible = true;
        // Plein bureau sur l'écran d'aperçu (workspace 1).
        app.ws_modes.insert("1".into(), DesktopMode::FullDesktop);
        app.applied.insert(
            crate::i18n::tr("APERÇU").into(),
            (DesktopMode::FullDesktop, "1".into()),
        );
        app.volume = Some((0.64, false));
        let dev = |id: u32, name: &str, default: bool| bar::AudioDevice {
            id,
            name: name.into(),
            default,
        };
        app.audio = bar::Audio {
            mic: Some((0.9, false)),
            outputs: vec![
                dev(61, "Arctis Nova Pro Wireless Analog Stereo", true),
                dev(71, "Built-in Audio Digital Stereo (HDMI)", false),
            ],
            inputs: vec![
                dev(54, "Arctis Nova Pro Wireless Mono", true),
                dev(59, "HD Webcam eMeet C960 Analog Stereo", false),
                dev(60, "Built-in Audio Analog Stereo", false),
            ],
        };
        app.screens = crate::screens::parse(&serde_json::json!([
            { "name": "HDMI-A-2", "description": "ROG PG279Q", "width": 2560, "height": 1440,
              "refreshRate": 59.951, "x": 0, "y": 0, "scale": 1.0, "transform": 0,
              "availableModes": ["2560x1440@59.95Hz", "1920x1080@60.00Hz"],
              // Couleur et HDR (MLG-373) : un écran qui les gère.
              "currentFormat": "XRGB2101010", "colorManagementPreset": "hdr",
              "sdrBrightness": 1.2, "sdrSaturation": 1.0,
              "hardwareDetails": { "hdr": true, "bt2020": true } },
            { "name": "DP-1", "description": "PX7 Prime", "width": 2560, "height": 1440,
              "refreshRate": 59.951, "x": 2560, "y": -560, "scale": 1.0, "transform": 1,
              "availableModes": ["2560x1440@59.95Hz", "2560x1440@165.00Hz"] },
            { "name": "HDMI-A-1", "description": crate::i18n::tr("Vidéoprojecteur"), "width": 1920, "height": 1080,
              "refreshRate": 60.0, "x": 0, "y": 0, "scale": 1.0, "transform": 0, "disabled": true }
        ]));
        app.settings.primary = Some("HDMI-A-2".into());
        app.settings.workspaces = Some(7);
        app.settings
            .set_assign(config::AppMatch::App("firefox".into()), "2", false);
        app.settings
            .set_assign(config::AppMatch::Class("^(discord)$".into()), "6", true);
        app.active_window = Some((
            "hyprdesk".into(),
            crate::i18n::tr("Un espace à vous").into(),
        ));
        app.bar_surfaces.insert(
            bar,
            bar::BarSurface {
                monitor: crate::i18n::tr("APERÇU").into(),
                position: BarPosition::Top,
                height: 44,
                margin: 0,
                ..Default::default()
            },
        );
        let mut cfg = Config::default();
        cfg.general.running_apps = RunningApps::All;
        cfg.catalog = widgets::builtin_types();
        for (index, (label, id)) in [
            ("Navigateur", "firefox"),
            ("Fichiers", "org.gnome.Nautilus"),
            ("Terminal", "kitty"),
            (crate::i18n::tr("Éditeur"), "code"),
        ]
        .iter()
        .enumerate()
        {
            cfg.icons.push(IconDef {
                origin: Origin::User,
                sel: Selector::default(),
                id: id.to_string(),
                label: Some(label.to_string()),
                kind: config::IconKind::App(id.to_string()),
                icon: None,
                pos: Some((0, index as u16)),
            });
        }
        let mut clock = widget(
            "clock",
            WidgetKind::Clock {
                format: "%H:%M".into(),
            },
            Anchor::TopRight,
        );
        clock.size = 80.0;
        clock.card = false;
        let mut calendar = widget("calendar", WidgetKind::Calendar, Anchor::Right);
        calendar.y = -20.0;
        let system = widget(
            "system",
            WidgetKind::System {
                show: vec![config::SysItem::Cpu, config::SysItem::Ram],
            },
            Anchor::BottomRight,
        );
        cfg.widgets = vec![clock, calendar, system];
        let mut barclock = widget(
            "barclock",
            WidgetKind::Clock {
                format: "%a %-d %b  ·  %H:%M".into(),
            },
            Anchor::Top,
        );
        barclock.in_bar = true;
        barclock.type_id = "clock".into();
        cfg.widgets.push(barclock);
        let mut controls = widget("barcontrols", WidgetKind::Controls, Anchor::TopRight);
        controls.type_id = "controls".into();
        controls.in_bar = true;
        cfg.widgets.push(controls);
        cfg.bar = Some(BarDef {
            shape: Default::default(),
            global_menu: crate::config::GlobalMenu::Off,
            monitors: None,
            position: BarPosition::Top,
            height: 44,
            margin: 0,
            zones: [
                // Pose macOS du style par défaut, l'horloge en bout de barre ; les
                // numéros d'espaces ajoutés pour les scènes du sélecteur.
                vec![BarItem::Menus],
                vec![BarItem::Window],
                vec![
                    BarItem::Workspaces,
                    BarItem::Brightness,
                    BarItem::Volume,
                    BarItem::Desktop,
                    BarItem::Widget("barcontrols".into()),
                    BarItem::Widget("barclock".into()),
                ],
            ],
            portrait: None,
            compact: Default::default(),
            style: Default::default(),
            colors: Default::default(),
            convex: Default::default(),
        });
        for (type_id, icon, detail) in [
            (
                "network",
                "network-wireless-signal-excellent-symbolic",
                "Maison",
            ),
            ("bluetooth", "bluetooth-active-symbolic", "Activé"),
        ] {
            let mut source = widget(
                &format!("bar:controls:{type_id}"),
                WidgetKind::Lua {
                    func: 0,
                    click: None,
                    scroll: None,
                    menu: Some(0),
                    toggle: Some(0),
                },
                Anchor::TopRight,
            );
            source.type_id = type_id.into();
            source.in_bar = true;
            app.values.insert(
                source.id.clone(),
                widgets::Value::Rich(config::Rendered {
                    icon: Some(icon.into()),
                    tooltip: Some(detail.into()),
                    toggled: Some(true),
                    ..Default::default()
                }),
            );
            cfg.widgets.push(source);
            let img = app.builtin_icon(icon);
            app.named_icons.insert(icon.into(), img);
        }
        app.desk.icons = cfg
            .icons
            .iter()
            .map(|d| launch::resolve(d, None, 48, "kitty"))
            .collect();
        let paths: Vec<_> = app.desk.icons.iter().map(|r| r.image.clone()).collect();
        app.desk.imgs = paths
            .iter()
            .map(|p| app.app_handle_for(p.as_deref()))
            .collect();
        app.ui_imgs = UI_ICONS.iter().map(|n| app.builtin_icon(n)).collect();
        for (index, icon) in cfg.icons.iter().enumerate() {
            app.clients.push(Client {
                address: format!("preview-{index}"),
                class: icon.id.clone(),
                title: icon.label.clone().unwrap_or_default(),
                workspace: "1".into(),
                monitor: crate::i18n::tr("APERÇU").into(),
            });
            app.class_imgs.insert(icon.id.clone(), app.desk.imgs[index]);
        }
        // Fichier dont le thème n'a pas l'icône du type (HIG ICO-11) : l'icône
        // de l'éditeur, son extension en capsule. Écrit en dur : l'aperçu ne
        // lit ni la base MIME ni `xdg-mime`.
        let file = "notes.md"; // nom de fichier, pas à traduire
        let editor = cfg
            .icons
            .iter()
            .position(|d| d.id == "code")
            .expect("éditeur d'aperçu");
        cfg.icons.push(IconDef {
            origin: Origin::User,
            sel: Selector::default(),
            id: "apercu-notes".into(),
            label: Some(file.into()),
            kind: config::IconKind::Path("/tmp/notes.md".into()),
            icon: None,
            pos: Some((0, 4)),
        });
        // L'éditeur d'abord ; sans icône dans le thème de l'hôte, la première
        // application qui en a une, pour que la capsule se pose sur une image.
        let image = app.desk.icons[editor]
            .image
            .clone()
            .or_else(|| app.desk.icons.iter().find_map(|r| r.image.clone()));
        // Image non masquée, comme un fichier réel (`handle_for`).
        let handle = app.handle_for(image.as_deref());
        app.desk.icons.push(launch::Resolved {
            label: file.into(),
            image,
            command: "xdg-open /tmp/notes.md".into(),
            badge: Some("MD".into()),
        });
        app.desk.imgs.push(handle);
        for name in bar::STATIC_ICONS {
            let icon = app.builtin_icon(name);
            app.named_icons.insert(name.to_string(), icon);
        }
        app.values
            .insert("system".into(), preview_system(Default::default()));
        app.workspaces = (1..=4)
            .map(|id| hypr::Workspace {
                id,
                name: id.to_string(),
                monitor: crate::i18n::tr("APERÇU").into(),
                windows: if id == 1 { 2 } else { 0 },
                fullscreen: false,
                layout: "master".into(),
                local: None,
            })
            .collect();
        if let Ok(name) = std::env::var("HYPRDESK_PREVIEW_THEME") {
            let name = if name == "light" { "Clair" } else { &name };
            if let Some(preset) = crate::theme::PRESETS
                .iter()
                .find(|preset| preset.name.eq_ignore_ascii_case(name))
            {
                app.settings.apply_preset(preset);
            }
        }
        // `HYPRDESK_PREVIEW_PACK=verre [HYPRDESK_PREVIEW_VARIANT=light]` : le
        // pack du moteur (palette, effets, jetons, verre) habille les scènes.
        if let Ok(id) = std::env::var("HYPRDESK_PREVIEW_PACK") {
            let roots = crate::theme_engine::paths::Roots::from_env();
            let variant =
                std::env::var("HYPRDESK_PREVIEW_VARIANT").unwrap_or_else(|_| "dark".into());
            match crate::theme_engine::bridge::resolve_pack(&roots, &id, &variant) {
                Ok((r, _)) => {
                    app.settings
                        .apply_theme(&crate::theme_engine::bridge::to_theme(&r));
                    // Forme du pack (MLG-276).
                    for (k, v) in &r.shape {
                        if let Err(e) =
                            crate::cli_config::apply_pack_value(&mut app.settings, k, v, &cfg)
                        {
                            eprintln!("{k} = {v} : {e}");
                        }
                    }
                    super::tokens::set_palette(r.palette);
                    super::tokens::set(r.design);
                }
                Err(e) => eprintln!("HYPRDESK_PREVIEW_PACK={id} : {e}"),
            }
        }
        let mut cfg = app.settings.apply_to(&cfg);
        // `HYPRDESK_PREVIEW_TEXT_SCALE=2` : l'échelle de texte de l'utilisateur
        // (75 à 200 %), pour voir une scène en texte agrandi (HIG TYP-08).
        if let Some(scale) = std::env::var("HYPRDESK_PREVIEW_TEXT_SCALE")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|s| s.is_finite())
        {
            cfg.general.text_scale = scale;
        }
        // Les réglages d'accessibilité de l'utilisateur, posés aux jetons comme
        // le démon le fait après chaque configuration (`sync_theme_engine`).
        super::tokens::set_user(
            cfg.general.reduced_transparency,
            cfg.general.reduced_motion,
            cfg.general.increase_contrast,
            cfg.general.text_scale,
        );
        // La barre de l'aperçu est posée en dur : sa forme vient des réglages
        // (pack essayé, MLG-277).
        if let (Some(b), Some(sb)) = (cfg.bar.as_mut(), app.settings.bar.as_ref()) {
            b.shape = sb.shape;
        }
        app.theme = make_theme(&cfg);
        app.cfg = Arc::new(cfg);
        // Permet de vérifier une surface sans recapturer tous les réglages.
        let mut scenes: std::collections::VecDeque<usize> =
            std::env::var("HYPRDESK_PREVIEW_SCENES")
                .ok()
                .map(|s| {
                    s.split(',')
                        .filter_map(|name| SCENES.iter().position(|scene| *scene == name.trim()))
                        .collect()
                })
                .unwrap_or_default();
        if scenes.is_empty() {
            scenes.extend(0..SCENES.len());
        }
        let scene = scenes.pop_front().unwrap_or(0);
        let mut preview = Self {
            app,
            desktop,
            bar,
            output,
            scene,
            remaining_scenes: scenes,
            size,
            impression: None,
            lanceur: None,
            compte: None,
            usb: None,
            bureau_distant: None,
            dialogue: Default::default(),
        };
        if scene != 0 {
            preview.set_scene();
        }
        let task = preview.next_capture();
        (preview, task)
    }

    /// Les réglages en cours du Panorama et de ses modules, pris dans la
    /// configuration de la scène comme au chargement chez le démon
    /// (`DeskSettings::from_config`). À l'enregistrement, `apply_to` les
    /// remet toujours dans la configuration, même vides : sans rien d'amorcé,
    /// un réglage posé depuis le panneau d'un module (la ville de Météo, une
    /// touche du Stream Deck) rendait au Panorama sa composition par défaut,
    /// et l'écran sous le panneau changeait de page.
    fn seed_panorama_settings(&mut self) {
        let g = &self.app.cfg.general;
        let (panorama, plugin_options) = (g.panorama.clone(), g.plugin_options.clone());
        let s = &mut self.app.settings;
        s.panorama = Some(panorama);
        s.plugin_options = Some(plugin_options);
    }

    /// La carte des workspaces en chemin : du premier au cinquième d'une
    /// grille, ou du dernier au premier d'un globe, par-dessus le bord.
    fn show_space_map(&mut self, globe: bool) {
        use crate::univers::{Shape, Space};
        let (shape, from, to) = if globe {
            (Shape::Globe, "6", "1")
        } else {
            (Shape::Grid, "1", "5")
        };
        let m = &mut self.app.monitors[0];
        m.universe = Some(Space {
            shape: Some(shape),
            count: Some(6),
        });
        let (name, w, h) = (m.name.clone(), m.width as i32, m.height as i32);
        let list: Vec<_> = (1..=6)
            .map(|n| {
                serde_json::json!({
                    "id": n, "name": n.to_string(), "monitor": name, "localId": n
                })
            })
            .collect();
        self.app.workspaces = crate::hypr::parse_workspaces(&serde_json::json!(list));
        let window = |workspace: &str, rect| crate::hypr::WindowGeo {
            address: String::new(),
            class: String::new(),
            title: String::new(),
            workspace: workspace.into(),
            floating: false,
            rect,
            fullscreen: false,
        };
        self.app.window_geos = vec![
            window("1", (16, 60, w / 2 - 24, h - 76)),
            window("1", (w / 2 + 8, 60, w / 2 - 24, h / 2 - 46)),
            window("1", (w / 2 + 8, h / 2 + 30, w / 2 - 24, h / 2 - 46)),
            window("3", (16, 60, w - 32, h - 76)),
            window("5", (w / 4, h / 4, w / 2, h / 2)),
        ];
        self.app.space_map_pose(&name, from, to, 0.5);
    }

    fn next_capture(&self) -> Task<PreviewMsg> {
        if self.output.is_none() {
            return Task::none();
        }
        let gesture = matches!(
            SCENES[self.scene],
            "bar-hover"
                | "bar-pressed"
                | "bar-workspace-switch"
                | "bar-menu-switch"
                | "bar-menu-closing"
                | "bar-graphite-pressed"
                | "bar-graphite-switch"
                | "bar-island-pressed"
                | "bar-island-switch"
                | "bar-convex-pressed"
                | "bar-convex-switch"
        );
        // L'anneau de focus se pose une fois la carte ou le tiroir affiché,
        // puis la capture (HIG ENT-01).
        if matches!(
            SCENES[self.scene],
            "bar-notifications-clavier" | "acces-clavier"
        ) {
            return Task::batch([
                Task::perform(tokio::time::sleep(Duration::from_millis(250)), |_| {
                    PreviewMsg::BarGesture
                }),
                Task::perform(tokio::time::sleep(Duration::from_millis(600)), |_| {
                    PreviewMsg::Capture
                }),
            ]);
        }
        let capture = Task::perform(
            tokio::time::sleep(Duration::from_millis(
                if SCENES[self.scene].starts_with("panorama-") {
                    1100
                } else if gesture {
                    150
                } else {
                    500
                },
            )),
            |_| PreviewMsg::Capture,
        );
        if gesture {
            Task::batch([
                capture,
                Task::perform(tokio::time::sleep(Duration::from_millis(65)), |_| {
                    PreviewMsg::BarGesture
                }),
            ])
        } else {
            capture
        }
    }

    fn set_scene(&mut self) {
        self.app.panorama = Default::default();
        self.app.panel = None;
        self.app.chat = None;
        // La vue d'ensemble restait ouverte sur les scènes suivantes.
        self.app.overview = None;
        self.app.expose = None;
        self.app.bar_preview = None;
        self.app.convex_runtime = Default::default();
        self.app
            .toasts
            .history
            .retain(|notification| notification.id < u32::MAX - 1);
        self.app.workspaces.retain(|w| w.id <= 4);
        let cfg = Arc::make_mut(&mut self.app.cfg);
        cfg.widgets
            .retain(|w| !w.id.starts_with("preview-module-") && w.id != "barlauncher");
        cfg.general.clipboard_history = SCENES[self.scene] == "bar-controls";
        // Apparence des icônes d'application (HIG ICO-10) : imposée dans ses
        // scènes ; ailleurs, l'icône telle quelle (le fond sombre de l'aperçu
        // ferait suivre l'apparence sombre à « auto » partout) ; les icônes
        // sont relues quand elle change.
        let look = crate::tiling::OptValue::Str(
            match SCENES[self.scene] {
                "icones-sombres" => "dark",
                "icones-teintees" => "tinted",
                _ => "default",
            }
            .into(),
        );
        let icons_opts = cfg
            .general
            .plugin_options
            .entry(crate::design_options::store("icons"))
            .or_default();
        if icons_opts.get("appearance") != Some(&look) {
            icons_opts.insert("appearance".into(), look);
            let paths: Vec<_> = self
                .app
                .desk
                .icons
                .iter()
                .map(|r| r.image.clone())
                .collect();
            self.app.desk.imgs = paths
                .iter()
                .map(|p| self.app.app_handle_for(p.as_deref()))
                .collect();
            for (index, icon) in self.app.cfg.icons.clone().iter().enumerate() {
                self.app
                    .class_imgs
                    .insert(icon.id.clone(), self.app.desk.imgs[index]);
            }
        }
        let cfg = Arc::make_mut(&mut self.app.cfg);
        // Tailles des widgets (HIG SYS-15) : moyenne partout ailleurs.
        for w in cfg.widgets.iter_mut().filter(|w| !w.in_bar) {
            use crate::config::WidgetFamily as F;
            w.family = match (SCENES[self.scene], w.id.as_str()) {
                ("widgets-tailles", "clock" | "system") => F::XLarge,
                ("widgets-tailles", "calendar") => F::Large,
                ("widgets-petits", "clock" | "calendar" | "system") => F::Small,
                _ => F::Medium,
            };
            if w.id == "system" {
                self.app
                    .values
                    .insert(w.id.clone(), preview_system(w.family));
            }
        }
        // Le média, à la taille de la scène : lecture simulée, sans pochette.
        if let Some(family) = match SCENES[self.scene] {
            "widgets-tailles" => Some(crate::config::WidgetFamily::XLarge),
            "widgets-petits" => Some(crate::config::WidgetFamily::Small),
            _ => None,
        } {
            let id = "preview-module-media";
            let mut media = widget(
                id,
                WidgetKind::Media { player: "*".into() },
                Anchor::BottomLeft,
            );
            media.family = family;
            cfg.widgets.push(media);
            self.app.values.insert(
                id.into(),
                widgets::Value::Media(Some(widgets::MediaInfo {
                    bus: "org.mpris.MediaPlayer2.spotify".into(),
                    title: "Clair de lune".into(),
                    artist: "Claude Debussy".into(),
                    playing: true,
                    art: None,
                    tint: None,
                    album: "Suite bergamasque".into(),
                    position: Some(83),
                    length: Some(301),
                })),
            );
        }
        if let Some(w) = cfg.widgets.iter_mut().find(|w| w.id == "barclock") {
            w.kind = WidgetKind::Clock {
                format: "%a %-d %b  ·  %H:%M".into(),
            };
        }
        if let Some(w) = cfg.widgets.iter_mut().find(|w| w.id == "barcontrols") {
            w.in_bar = true;
            w.y = 0.0;
        }
        if let Some(bar) = cfg.bar.as_mut() {
            bar.zones = [
                // Pose macOS du style par défaut, l'horloge en bout de barre ; les
                // numéros d'espaces ajoutés pour les scènes du sélecteur.
                vec![BarItem::Menus],
                vec![BarItem::Window],
                vec![
                    BarItem::Workspaces,
                    BarItem::Brightness,
                    BarItem::Volume,
                    BarItem::Desktop,
                    BarItem::Widget("barcontrols".into()),
                    BarItem::Widget("barclock".into()),
                ],
            ];
            // Retour à la pose de référence : les scènes Graphite se règlent
            // ensuite elles-mêmes (style, pose en bas, marge).
            bar.style = config::BarStyle::Continuite;
            bar.position = BarPosition::Top;
            bar.height = 44;
            bar.margin = 0;
        }
        self.app.urgent.clear();
        self.app.clients.retain(|c| c.address != "preview-urgent");
        if let Some(bar) = self.app.bar_surfaces.get_mut(&self.bar) {
            bar.position = BarPosition::Top;
            bar.height = 44;
            bar.margin = 0;
        }
        self.app.monitors[0].reserved = (0.0, 44.0, 0.0, 0.0);
        self.app.monitors[0].workspace = "1".into();
        self.app.popover = None;
        self.app.launcher_popup = None;
        self.app.launcher_runtime.docks.clear();
        self.app.launcher_runtime.launches.clear();
        self.app.launcher_runtime.focus = None;
        if self.scene >= 16 {
            use crate::config::{LauncherGroup, LauncherPosition};
            let cfg = Arc::make_mut(&mut self.app.cfg);
            cfg.general.launcher.position = match self.scene {
                18 => LauncherPosition::Top,
                19 => LauncherPosition::Left,
                20 => LauncherPosition::Right,
                _ => LauncherPosition::Bottom,
            };
            cfg.general.launcher.pinned = vec!["kitty".into(), "firefox".into()];
            cfg.general.launcher_group = LauncherGroup::App;
            if self.scene == 27 {
                cfg.general.launcher.pinned.push("preview-launch".into());
            }
            if matches!(self.scene, 28 | 29) {
                cfg.general.background = if self.scene == 28 {
                    config::Rgba(255, 255, 255, 255)
                } else {
                    config::Rgba(0, 0, 0, 255)
                };
                let mut effect = cfg.general.theme.effect(config::Place::Launcher);
                effect.opacity = 0.25;
                cfg.general
                    .theme
                    .effects
                    .insert(config::Place::Launcher, effect);
            } else {
                // Les scènes suivantes repartent du fond par défaut : sinon le
                // noir de launcher-dark reste sous toutes les captures d'après.
                cfg.general.background = config::General::default().background;
                cfg.general.theme.effects.remove(&config::Place::Launcher);
            }
            let thickness = plugins::dock::thickness(cfg.general.launcher.size) as f32;
            self.app.monitors[0].reserved = match cfg.general.launcher.position {
                LauncherPosition::Bottom => (0.0, 44.0, 0.0, thickness),
                LauncherPosition::Top => (0.0, 44.0 + thickness, 0.0, 0.0),
                LauncherPosition::Left => (thickness, 44.0, 0.0, 0.0),
                LauncherPosition::Right => (0.0, 44.0, thickness, 0.0),
            };
            self.app.active_window = Some(("firefox".into(), "Navigateur".into()));
            if !self
                .app
                .clients
                .iter()
                .any(|c| c.address == "preview-browser-2")
            {
                self.app.clients.push(Client {
                    address: "preview-browser-2".into(),
                    class: "firefox".into(),
                    title: crate::i18n::tr("Mindlog · Notes du jour").into(),
                    workspace: "2".into(),
                    monitor: crate::i18n::tr("APERÇU").into(),
                });
            }
            self.app.hover_fades.clear();
            if self.scene == 17 {
                let _ = self
                    .app
                    .launcher_pointer(crate::i18n::tr("APERÇU"), Some(1.15));
            }
            if matches!(self.scene, 21 | 26 | 30) {
                self.app.launcher_popup = Some(plugins::dock::Popup {
                    shown: true,
                    id: Id::unique(),
                    monitor: crate::i18n::tr("APERÇU").into(),
                    key: "dock-pin:firefox".into(),
                    content: plugins::dock::PopupContent::Windows("firefox".into()),
                    tip: None,
                    fade: self.app.launcher_transition(
                        if self.scene == 26 { 0.5 } else { 1.0 },
                        if self.scene == 26 { 0.5 } else { 1.0 },
                        0,
                    ),
                    max_height: self.size.height - 160.0,
                    placement: plugins::dock::Placement {
                        bounds: iced::Rectangle::new(
                            Point::new((self.size.width - 416.0) / 2.0, self.size.height - 204.0),
                            Size::new(416.0, 102.0),
                        ),
                        pivot: Point::new(0.5, 1.0),
                    },
                });
            }
            if self.scene == 25 {
                self.app.launcher_runtime.docks.insert(
                    crate::i18n::tr("APERÇU").into(),
                    self.app.launcher_transition(0.5, 0.5, 0),
                );
            }
            if self.scene == 27 {
                let _ = self.app.launcher_launch_started("preview-launch".into());
            }
            // Dock tenu au clavier : deuxième case choisie (anneau + vague).
            if SCENES[self.scene] == "launcher-keyboard" {
                let monitor = crate::i18n::tr("APERÇU").to_string();
                self.app.launcher_runtime.focus = Some((monitor.clone(), 1));
                let _ = self.app.launcher_pointer(&monitor, Some(1.0));
            }
            if self.scene == 30 {
                for index in 0..40 {
                    self.app.clients.push(Client {
                        address: format!("preview-many-{index}"),
                        class: "firefox".into(),
                        title: format!("Document {} — Notes de travail", index + 1),
                        workspace: "2".into(),
                        monitor: crate::i18n::tr("APERÇU").into(),
                    });
                }
            }
        }
        // Scènes des modes du bureau (captures) : fenêtres visibles, bureau masqué.
        // Les champs sont posés directement : les transitions réelles font de l'IPC.
        let apercu = crate::i18n::tr("APERÇU").to_string();
        let mode = match SCENES[self.scene] {
            "mode-launcher" => DesktopMode::LauncherOnly,
            "mode-hidden" => {
                self.app.visible = false;
                self.app.raised.remove(&self.desktop);
                DesktopMode::NoDesktop
            }
            _ => {
                // Bureau remis après mode-hidden : sans cela, les scènes
                // suivantes perdent icônes et widgets.
                self.app.visible = true;
                self.app.raised.insert(self.desktop);
                DesktopMode::FullDesktop
            }
        };
        self.app.ws_modes.insert("1".into(), mode);
        self.app.applied.insert(apercu, (mode, "1".into()));
        let tab = match self.scene {
            1 => Some("theme"),
            2 => Some("icons"),
            3 => Some("wallpaper"),
            4 => Some("widgets"),
            5 => Some("bar"),
            6 => Some("animations"),
            9 => Some("workspaces"),
            10 => Some("screens"),
            11 => Some("launcher"),
            12 => Some("apps"),
            13 => Some("assistant"),
            14 => Some("plugins"),
            15 => Some("share"),
            23 => Some("theme"),
            24 => Some("desktop"),
            31 => Some("layouts"),
            32 => Some("wallpaper"),
            33 => Some("lock"),
            _ => None,
        };
        // Scènes repérées par leur nom (et non leur rang).
        let tab = tab.or(match SCENES[self.scene] {
            name if name.starts_with("panorama-config-") => Some("panorama"),
            "animations" | "animations-effets" => Some("animations"),
            "son" => Some("sound"),
            "energie" => Some("energy"),
            "performance" => Some("performance"),
            "fenetres-style"
            | "fenetres-style-windows"
            | "fenetres-style-macos"
            | "fenetres-style-kinesis"
            | "fenetres-assistant-modele"
            | "fenetres-assistant-fenetres"
            | "fenetres-assistant-mosaique"
            | "fenetres-assistant-gestes"
            | "fenetres-assistant-resume"
            | "fenetres-assistant-fait"
            | "fenetres-apparence"
            | "fenetres-regles" => Some("windows"),
            "curseur" | "gestes" => Some("input"),
            "environnement" => Some("hyprconfig"),
            "date-heure" => Some("datetime"),
            "reseau" => Some("network"),
            "bluetooth" => Some("bt"),
            "plugin-config" => Some("plugins"),
            "clavier-souris" | "acces-clavier" | "raccourcis-applications" => Some("input"),
            "ecran-connexion" => Some("login"),
            "mots-de-passe" => Some("passwords"),
            s if s.starts_with("sauvegarde") => Some("backup"),
            "ia-services" | "smartui" => Some("assistant"),
            "a-propos" => Some("about"),
            "stockage" | "stockage-occupation" | "stockage-carte" | "stockage-menage" => {
                Some("storage")
            }
            "langue-region" => Some("language"),
            "raccourcis"
            | "raccourcis-essentiels"
            | "raccourcis-ajout"
            | "raccourcis-personnels" => Some("keys"),
            "reglages-valeur-saisie" => Some("dock"),
            "reglages-echelle"
            | "reglages-icones"
            | "reglages-composants"
            | "reglages-surfaces"
            | "reglages-themes-icones" => Some("theme"),
            "reglages-notifications" => Some("notifications"),
            "reglages-concentration" => Some("focus"),
            "reglages-temps-ecran" => Some("screentime"),
            "reglages-accessibilite" => Some("accessibility"),
            "reglages-confidentialite" | "reglages-confidentialite-capture" => Some("privacy"),
            "reglages-utilisateurs" => Some("users"),
            "reglages-comptes-internet" | "reglages-comptes-internet-connexion" => Some("accounts"),
            "reglages-imprimantes" => Some("printers"),
            "reglages-coins" => Some("desktop"),
            "reglages-permissions" => Some("apps"),
            "bar-graphite-edit" => Some("bar"),
            _ => None,
        });
        // Onglet de chaque paquet : le premier, sauf « typography » (Thème → Texte)
        // et HYPRDESK_PREVIEW_SUBTAB (ex. `bar=modules,theme=transparence`) pour les essais.
        self.app.subtabs.clear();
        // Configuration avancée par défaut (toutes les vues) ; HYPRDESK_PREVIEW_BASIC : l'essentiel.
        Arc::make_mut(&mut self.app.cfg).general.advanced_settings =
            std::env::var_os("HYPRDESK_PREVIEW_BASIC").is_none();
        // Visite guidée : proposée seulement dans sa scène.
        Arc::make_mut(&mut self.app.cfg).general.tour_seen = SCENES[self.scene] != "tour";
        if self.scene == 1 {
            self.app.subtabs.insert("theme", "texte");
        }
        // Ancien paquet Effets : Animations → Bureau.
        if SCENES[self.scene] == "effects" {
            self.app.subtabs.insert("animations", "bureau");
        }
        // Raccourcis personnels (MLG-445) : une application, une commande en
        // conflit avec hyprland.lua (SUPER + Return), une action désactivée.
        if matches!(
            SCENES[self.scene],
            "raccourcis-ajout" | "raccourcis-personnels"
        ) {
            use crate::custom_keys::{Custom, Kind};
            let mut off = Custom::new("SUPER + ALT + X", Kind::Hyprdesk, "capture zone");
            off.off = true;
            Arc::make_mut(&mut self.app.cfg).general.keys.custom = vec![
                Custom::new("SUPER + B", Kind::App, "firefox"),
                Custom::new("SUPER + Return", Kind::Command, "foot"),
                Custom::new("SUPER + N", Kind::Open, "~/Documents/notes.md"),
                off,
            ];
            let app = |id: &str, name: &str, kw: &[&str]| crate::launch::AppInfo {
                id: id.into(),
                name: name.into(),
                icon: None,
                wm_class: None,
                mime_types: Vec::new(),
                categories: Vec::new(),
                available: true,
                generic_name: None,
                keywords: kw.iter().map(|k| k.to_string()).collect(),
                program: Some(id.into()),
            };
            self.app.apps = Arc::new(vec![
                app("firefox", "Firefox", &["web", "navigateur"]),
                app("org.gnome.Fractal", "Fractal", &["matrix"]),
                app("thunderbird", "Thunderbird", &["mail"]),
                app(
                    "io.github.jacquesh82.HyprFiles",
                    "KFiles",
                    &["scout", "fichiers"],
                ),
            ]);
        }
        // Bureau → Raccourcis : des conflits d'exemple, et SUPER + R pris à rofi.
        self.app.key_report = if SCENES[self.scene] == "bureau" {
            let source = crate::keymap::parse_source(
                "local mainMod = \"SUPER\"\nlocal menu = \"rofi -show drun\"\n\
                 hl.bind(mainMod .. \" + R\", hl.dsp.exec_cmd(menu))\n\
                 hl.bind(mainMod .. \" + Tab\", hl.dsp.workspace.toggle_special(\"magic\"))\n\
                 hl.bind(\"SUPER + SHIFT + D\", hl.dsp.exec_cmd(\"discord\"), { submap_universal = true })\n",
            );
            let binds = serde_json::json!([
                { "modmask": 64, "key": "R", "submap": "", "submap_universal": "false", "description": "", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "Tab", "submap": "", "submap_universal": "false", "description": "", "dispatcher": "HL.Dispatcher(workspace)" },
                { "modmask": 65, "key": "D", "submap": "", "submap_universal": "true", "description": "", "dispatcher": "HL.Dispatcher(exec_cmd)" },
            ]);
            crate::keymap::analyse(&self.app.cfg.general.keys, true, &binds, &source).0
        } else if SCENES[self.scene].starts_with("raccourcis") {
            // Raccourcis : un hyprland.lua d'exemple (AZERTY, workspaces 1 à 7,
            // molette du layout scrolling en dwindle) et la submap de hyprdesk.
            let lua = "local mainMod = \"SUPER\"\n\
                 hl.bind(\"Print\", hl.dsp.exec_cmd(\"hyprshot -m region\"), { submap_universal = true })\n\
                 hl.bind(mainMod .. \" + Return\", hl.dsp.exec_cmd(\"kitty\"))\n\
                 hl.bind(mainMod .. \" + Q\", hl.dsp.window.close())\n\
                 hl.bind(mainMod .. \" + F\", hl.dsp.window.fullscreen())\n\
                 hl.bind(mainMod .. \" + h\", hl.dsp.focus({ direction = \"left\" }))\n\
                 hl.bind(mainMod .. \" + m\", hl.dsp.focus({ direction = \"right\" }))\n\
                 hl.bind(mainMod .. \" + ampersand\", hl.dsp.focus({ workspace = 1 }))\n\
                 hl.bind(mainMod .. \" + eacute\", hl.dsp.focus({ workspace = 2 }))\n\
                 hl.bind(mainMod .. \" + ALT + ampersand\", hl.dsp.window.move({ workspace = 1 }))\n\
                 hl.bind(mainMod .. \" + SHIFT + 1\", hl.dsp.window.move({ monitor = \"DP-1\" }))\n\
                 hl.bind(mainMod .. \" + mouse_down\", hl.dsp.layout(\"move +col\"))\n\
                 hl.bind(\"XF86AudioMute\", hl.dsp.exec_cmd(\"wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle\"))\n";
            let source = crate::keymap::parse_source(lua);
            let binds = serde_json::json!([
                { "modmask": 0, "key": "Print", "submap": "", "submap_universal": "true", "description": "", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "Return", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "Q", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(close)" },
                { "modmask": 64, "key": "F", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(fullscreen)" },
                { "modmask": 64, "key": "h", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 64, "key": "m", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 64, "key": "ampersand", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 64, "key": "eacute", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 72, "key": "ampersand", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(move)" },
                { "modmask": 65, "key": "1", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(move)" },
                { "modmask": 64, "key": "mouse_down", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(layout)" },
                { "modmask": 0, "key": "XF86AudioMute", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "D", "submap": "", "description": "hyprdesk : changer de mode", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "R", "submap": "", "description": "hyprdesk : lanceur d'applications", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "", "keycode": 49, "submap": "", "description": "hyprdesk : Workspace précédent (aller-retour)", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 68, "key": "h", "submap": "", "description": "hyprdesk : Échanger avec la fenêtre voisine (gauche)", "dispatcher": "HL.Dispatcher(swap)" },
                { "modmask": 64, "key": "D", "submap": "hyprdesk", "description": "hyprdesk : no-desktop", "dispatcher": "HL.Dispatcher(exec_cmd)" },
                { "modmask": 64, "key": "", "keycode": 10, "submap": "hyprdesk", "description": "hyprdesk : workspace 1", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 64, "key": "", "keycode": 49, "submap": "hyprdesk", "description": "hyprdesk : Workspace précédent (aller-retour)", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 0, "key": "XF86AudioMute", "submap": "hyprdesk", "description": "hyprdesk : touche multimédia", "dispatcher": "HL.Dispatcher(exec_cmd)" },
            ]);
            let keys = &self.app.cfg.general.keys;
            let mut r = crate::keymap::analyse(keys, true, &binds, &source).0;
            r.essentials = crate::essentials::plan(
                keys,
                &binds,
                &source,
                &["dwindle".into()],
                crate::window_profile::style(&self.app.cfg),
            );
            r.hyprland = crate::essentials::inventory(&binds, &source);
            if SCENES[self.scene] == "raccourcis-essentiels" {
                self.app.subtabs.insert("keys", "essentiels");
            }
            r
        } else {
            Default::default()
        };
        // Verrouillage → Veille, hyprdesk gérant la veille (délais par défaut).
        // Agent polkit : la carte de saisie, une tentative refusée.
        if SCENES[self.scene] == "polkit" {
            self.app.polkit = Some(super::polkit::Dialog {
                win: iced::window::Id::unique(),
                req: crate::polkit::Request {
                    action: "org.freedesktop.udisks2.filesystem-mount".into(),
                    message: crate::i18n::tr("Authentification requise pour monter un disque")
                        .into(),
                    user: demo::USER.into(),
                    cookie: String::new(),
                    attempt: 2,
                    details: vec![("program".into(), "/usr/bin/udisksctl".into())],
                },
                text: "Mot de passe :".into(),
                echo: false,
                input: zeroize::Zeroizing::new("secret".into()),
                message: Some((
                    crate::i18n::tr("Mot de passe refusé, réessayez.").into(),
                    true,
                )),
                reply: Some(super::polkit::Responder::detached()),
                show_details: false,
            });
        }
        // Les bulles n'appartiennent qu'à leur scène.
        if !matches!(SCENES[self.scene], "notifications" | "notifications-resume") {
            self.app.toasts.list.clear();
            self.app.toasts.explain.clear();
        }
        // Bulles de notifications : une ordinaire, une critique avec actions.
        if matches!(SCENES[self.scene], "notifications" | "notifications-resume") {
            let mut crit = std::collections::HashMap::new();
            crit.insert("urgency".to_string(), zbus::zvariant::OwnedValue::from(2u8));
            // La seconde action est destructrice : bouton en rouge (HIG SYS-17).
            let acts: Vec<String> = [
                "default",
                "Ouvrir",
                "later",
                "Plus tard",
                "destructive:dismiss",
                "Ne plus m'avertir",
            ]
            .map(String::from)
            .to_vec();
            let _ = self
                .app
                .want_icon("preferences-system-notifications-symbolic");
            // Repère de la bulle critique : un dessin de hyprdesk, posé tout de suite.
            let _ = self
                .app
                .want_icon(crate::ui::plugins::bar::surface::URGENT_ICON);
            // Icône de l'application de la bulle, résolue tout de suite
            // (pas de tâche dans l'aperçu).
            for app in ["firefox", "thunderbird"] {
                if !self.app.named_icons.contains_key(app) {
                    let path = launch::lookup_icon(app, None, 32)
                        .or_else(|| launch::lookup_icon(app, Some("Adwaita"), 32));
                    let gen_ = self.app.icons_gen;
                    let _ = self
                        .app
                        .update_inner(Msg::IconResolved(gen_, app.into(), path));
                }
            }
            self.app.toasts.list = vec![
                super::toasts::Toast {
                    n: crate::notifications::build(
                        2,
                        "Batterie",
                        "",
                        "Batterie faible : 9 %",
                        "Branchez l'ordinateur pour continuer à travailler.",
                        &acts,
                        &crit,
                        -1,
                    ),
                    since: std::time::Instant::now(),
                    request: None,
                    alert: false,
                    summary: false,
                },
                super::toasts::Toast {
                    n: crate::notifications::build(
                        1,
                        "Firefox",
                        "firefox",
                        "Téléchargement terminé",
                        "rapport-annuel.pdf (2,4 Mo)",
                        &[],
                        &Default::default(),
                        -1,
                    ),
                    since: std::time::Instant::now(),
                    request: None,
                    alert: false,
                    summary: false,
                },
                // Demande d'autorisation (HIG PAT-02) : la bulle de la première
                // notification d'une application, « Refuser » et « Autoriser »
                // au-dessus de son contenu.
                super::toasts::Toast {
                    n: crate::notifications::build(
                        3,
                        "Thunderbird",
                        "thunderbird",
                        "Nouveau message",
                        "Alice : on déjeune ?",
                        &[],
                        &Default::default(),
                        -1,
                    ),
                    since: std::time::Instant::now(),
                    request: Some("thunderbird".into()),
                    alert: false,
                    summary: false,
                },
            ];
            // Première critique de son application : sa bulle explique le
            // passage du Silence et permet de le refuser (HIG PAT-05).
            self.app.toasts.explain = vec![super::toasts::Explain {
                key: "Batterie".into(),
                id: 2,
            }];
            // Résumé du Silence (HIG PAT-20) : sa scène garde l'unique résumé,
            // en tête, au-dessus d'une bulle ordinaire ; son historique tient
            // ses cinq retenues, de trois applications.
            if SCENES[self.scene] == "notifications-resume" {
                let bulle = self.app.toasts.list.swap_remove(1);
                self.app.toasts.explain.clear();
                self.app.toasts.history = [1, 2, 3, 4, 5]
                    .into_iter()
                    .map(|id| {
                        crate::notifications::build(
                            id,
                            ["Firefox", "Thunderbird", "Batterie"][(id as usize) % 3],
                            "",
                            "s",
                            "",
                            &[],
                            &Default::default(),
                            -1,
                        )
                    })
                    .collect();
                self.app.toasts.list = vec![
                    super::toasts::Toast {
                        n: super::toasts::resume_notification(
                            &[1, 2, 3, 4, 5],
                            &self.app.toasts.history,
                        )
                        .expect("cinq retenues : un résumé"),
                        since: std::time::Instant::now(),
                        request: None,
                        alert: false,
                        summary: true,
                    },
                    bulle,
                ];
            }
        }
        // Fenêtre de détail d'un problème (mise à jour échouée, sans assistant).
        if SCENES[self.scene] == "probleme" {
            self.app.problem = Some(super::problem::Problem {
                win: iced::window::Id::unique(),
                text: crate::updates::report(&crate::updates::Step {
                    source: "aur",
                    command: "yay -Syu --noconfirm --sudo pkexec".into(),
                    ok: false,
                    code: Some(1),
                    tail: ":: Processing package changes...\nerror: failed to commit transaction (conflicting files)\npython-foo: /usr/lib/python3.13/site-packages/foo/__init__.py exists in filesystem\nErrors occurred, no packages were upgraded.".into(),
                }),
                origin: crate::i18n::tr("Mises à jour").to_string(),
                copied: false,
            });
        } else {
            self.app.problem = None;
        }
        // Assistant de configuration, étape N.
        match SCENES[self.scene]
            .strip_prefix("wizard-")
            .and_then(|n| n.parse::<usize>().ok())
        {
            Some(n) => self.wizard_scene(n - 1),
            None => self.app.wizard = None,
        }
        // Lanceur : grande feuille (« applications ») ou carte centrée
        // (« lanceur-central ») ; quelques applications, par catégorie, et
        // des suggestions fixes (l'aperçu ne lit pas l'usage réel).
        if matches!(
            SCENES[self.scene],
            "applications" | "lanceur-central" | "bar-convex-launcher"
        ) {
            let app = |id: &str, name: &str, icon: &str, cat: &str| crate::launch::AppInfo {
                generic_name: None,
                keywords: Vec::new(),
                program: None,
                id: id.into(),
                name: name.into(),
                icon: Some(icon.into()),
                wm_class: None,
                mime_types: Vec::new(),
                categories: vec![cat.into()],
                available: true,
            };
            self.app.apps = Arc::new(vec![
                app("firefox", "Firefox", "firefox", "Network"),
                app(
                    "org.gnome.Nautilus",
                    "Fichiers",
                    "system-file-manager-symbolic",
                    "FileManager",
                ),
                app(
                    "kitty",
                    "Terminal",
                    "utilities-terminal",
                    "TerminalEmulator",
                ),
                app(
                    "libreoffice-writer",
                    "LibreOffice Writer",
                    "libreoffice-writer",
                    "Office",
                ),
                app(
                    "libreoffice-calc",
                    "LibreOffice Calc",
                    "libreoffice-calc",
                    "Office",
                ),
                app("gimp", "GIMP", "gimp", "Graphics"),
                app("inkscape", "Inkscape", "inkscape", "Graphics"),
                app("vlc", "VLC", "vlc", "AudioVideo"),
                app("code", "Visual Studio Code", "vscode", "Development"),
                app("steam", "Steam", "steam", "Game"),
                app(
                    "org.gnome.Settings",
                    "Paramètres",
                    "preferences-system-symbolic",
                    "Settings",
                ),
                app("filezilla", "FileZilla", "filezilla", "Network"),
                app("thunderbird", "Thunderbird", "thunderbird", "Email"),
                app("obs", "OBS Studio", "com.obsproject.Studio", "AudioVideo"),
            ]);
            Arc::make_mut(&mut self.app.cfg).general.apps_launcher.style =
                if SCENES[self.scene] == "applications" {
                    crate::config::AppsStyle::Sheet
                } else {
                    crate::config::AppsStyle::Spotlight
                };
            self.app.search = None;
            let _ = self.app.toggle_apps();
            if let Some(s) = self.app.search.as_mut() {
                s.suggested = vec![0, 2, 8, 4, 5, 7, 12, 1];
            }
        } else if SCENES[self.scene] == "recherche" {
            // Lanceur avec recherche : « fi » parmi quelques applications.
            let app = |id: &str, name: &str, icon: &str| crate::launch::AppInfo {
                generic_name: None,
                keywords: Vec::new(),
                program: None,
                id: id.into(),
                name: name.into(),
                icon: Some(icon.into()),
                wm_class: None,
                mime_types: Vec::new(),
                categories: Vec::new(),
                available: true,
            };
            self.app.apps = Arc::new(vec![
                app("firefox", "Firefox", "firefox"),
                app(
                    "org.gnome.Nautilus",
                    "Fichiers",
                    "system-file-manager-symbolic",
                ),
                app("kitty", "Terminal", "utilities-terminal"),
                app(
                    "libreoffice-writer",
                    "LibreOffice Writer",
                    "libreoffice-writer",
                ),
                app(
                    "org.gnome.Settings",
                    "Paramètres du profil",
                    "preferences-system-symbolic",
                ),
                app("filezilla", "FileZilla", "filezilla"),
            ]);
            Arc::make_mut(&mut self.app.cfg).general.apps_launcher.style =
                crate::config::AppsStyle::Spotlight;
            self.app.search = None;
            let _ = self.app.toggle_search();
            let _ = self
                .app
                .search_update(super::search::SMsg::Query("fi".into()));
        } else if matches!(SCENES[self.scene], "recherche-mots" | "applications-mots") {
            // « scout » : HyprFiles par un mot-clé, un autre par sa commande,
            // un troisième par son nom (devant).
            let app = |id: &str, name: &str, icon: &str, kw: &[&str], prog: &str| {
                crate::launch::AppInfo {
                    generic_name: None,
                    keywords: kw.iter().map(|k| k.to_string()).collect(),
                    program: Some(prog.into()),
                    id: id.into(),
                    name: name.into(),
                    icon: Some(icon.into()),
                    wm_class: None,
                    mime_types: Vec::new(),
                    categories: vec!["Utility".into()],
                    available: true,
                }
            };
            self.app.apps = Arc::new(vec![
                app(
                    "io.github.jacquesh82.HyprFiles",
                    "KFiles",
                    "system-file-manager-symbolic",
                    &["scout", "fichiers", "dossiers", "explorateur"],
                    "kinesis-scout",
                ),
                app("firefox", "Firefox", "firefox", &[], "firefox"),
                app(
                    "org.example.Releve",
                    "Relevé",
                    "utilities-terminal",
                    &[],
                    "scoutd",
                ),
                app("scout-radar", "Scout Radar", "vlc", &[], "scout-radar"),
            ]);
            Arc::make_mut(&mut self.app.cfg).general.apps_launcher.style =
                if SCENES[self.scene] == "applications-mots" {
                    crate::config::AppsStyle::Sheet
                } else {
                    crate::config::AppsStyle::Spotlight
                };
            self.app.search = None;
            let _ = self.app.toggle_search();
            let _ = self
                .app
                .search_update(super::search::SMsg::Query("scout".into()));
        } else if SCENES[self.scene] == "caracteres" || SCENES[self.scene] == "caracteres-recherche"
        {
            // Visualiseur de caractères (MLG-365) : les récents, puis « :e coeur ».
            self.app.search = None;
            let _ = self.app.toggle_search();
            let _ = self
                .app
                .search_update(super::search::SMsg::Query(":e ".into()));
            if SCENES[self.scene] == "caracteres-recherche" {
                let _ = self.app.search_update(super::search::SMsg::CharTone(3));
                let _ = self
                    .app
                    .search_update(super::search::SMsg::Query(":e main".into()));
                let _ = self.app.search_step(2);
            }
        } else if SCENES[self.scene] == "presse-papiers" {
            // Recherche dans l'historique du presse-papiers : « :clip ».
            self.app.search = None;
            let _ = self.app.toggle_search();
            if let Some(s) = self.app.search.as_mut() {
                s.query = ":clip".into();
                s.clips = Some(Vec::new());
            }
            let entry = |id: u32, preview: &str| crate::clipboard::Entry {
                line: format!("{id}\t{preview}"),
                preview: preview.into(),
            };
            let _ = self.app.search_update(super::search::SMsg::Clips(vec![
                entry(42, "https://example.com/lists/13"),
                entry(41, "cargo test --release -- --nocapture"),
                entry(40, "Rendez-vous jeudi 14 h, salle B"),
                entry(39, "[[ binary data 48 KiB png 640x480 ]]"),
                entry(38, "fn main() { println!(\"bonjour\"); }"),
            ]));
        } else if SCENES[self.scene] == "reglages" {
            // Lanceur, mode réglages : « :r fond » dans l'index du tiroir.
            self.app.search = None;
            let _ = self.app.toggle_search();
            let _ = self
                .app
                .search_update(super::search::SMsg::Query(":r fond".into()));
        } else {
            self.app.search = None;
        }
        // Coffre myMFA : création (saisie en cours, confirmation fausse),
        // reprise de la sauvegarde du web, coffre prêt, fenêtre myMFA.
        self.app.mfa_dialog = None;
        self.app.mfa_fenetre = None;
        if SCENES[self.scene].starts_with("mymfa-") {
            self.app.mfa = crate::mymfa::State {
                installed: true,
                vault: true,
                sealed: true,
                ..Default::default()
            };
            let mut fenetre = super::mymfa_fenetre::Fenetre::apercu(iced::window::Id::unique());
            if SCENES[self.scene] == "mymfa-mots-de-passe" {
                fenetre.onglet = super::mymfa_fenetre::Onglet::MotsDePasse;
                fenetre.detail = Some("l1".to_string());
            }
            if SCENES[self.scene] == "mymfa-activite" {
                fenetre.onglet = super::mymfa_fenetre::Onglet::Activite;
            }
            self.app.mfa_fenetre = Some(fenetre);
        }
        if let Some(kind) = match SCENES[self.scene] {
            "coffre-creation" => Some(super::mymfa::Kind::Create),
            "coffre-sauvegarde" => Some(super::mymfa::Kind::Install(
                PathBuf::from(demo::SHOWN_HOME).join("Downloads/mymfa-vault-2026-11-11.json"),
            )),
            "coffre-pret" => Some(super::mymfa::Kind::Ready { sealed: true }),
            _ => None,
        } {
            let creating = kind == super::mymfa::Kind::Create;
            self.app.mfa = crate::mymfa::State {
                installed: true,
                session_key: true,
                ..Default::default()
            };
            self.app.mfa_dialog = Some(super::mymfa::Dialog {
                win: iced::window::Id::unique(),
                kind,
                app: String::new(),
                input: if creating {
                    "correct horse".into()
                } else {
                    String::new()
                },
                confirm: if creating {
                    "correct hor".into()
                } else {
                    String::new()
                },
                backup: None,
                sealing: false,
                message: None,
                busy: false,
            });
        }
        // La carte polkit n'appartient qu'à sa scène.
        if SCENES[self.scene] != "polkit" {
            self.app.polkit = None;
        }
        // La boîte d'impression (MLG-425) : une file au salon, ou CUPS absent.
        self.impression = match SCENES[self.scene] {
            "impression" | "impression-sans-cups" => {
                let th = &self.app.cfg.general.theme;
                let look = crate::portal_carte::Look {
                    fg: th.fg,
                    bg: th.bg,
                    accent: th.accent,
                    font: self.app.font,
                    title_font: self.app.title_font(),
                };
                Some(crate::portal_impression_carte::exemple(
                    look,
                    SCENES[self.scene] == "impression-sans-cups",
                ))
            }
            _ => None,
        };
        // La carte « Ajouter un lanceur » (MLG-430) : une application web.
        self.lanceur = (SCENES[self.scene] == "lanceur").then(|| {
            let th = &self.app.cfg.general.theme;
            crate::portal_lanceur_carte::exemple(crate::portal_carte::Look {
                fg: th.fg,
                bg: th.bg,
                accent: th.accent,
                font: self.app.font,
                title_font: self.app.title_font(),
            })
        });
        // La carte « Informations personnelles » (MLG-426) : le compte
        // factice des scènes, jamais celui du poste.
        self.compte = (SCENES[self.scene] == "compte").then(|| {
            let th = &self.app.cfg.general.theme;
            crate::portal_compte_carte::exemple(
                crate::portal_carte::Look {
                    fg: th.fg,
                    bg: th.bg,
                    accent: th.accent,
                    font: self.app.font,
                    title_font: self.app.title_font(),
                },
                demo::USER,
            )
        });
        // La carte « Accès à un périphérique USB » (MLG-433) : deux
        // périphériques factices, jamais ceux du poste.
        self.usb = (SCENES[self.scene] == "usb").then(|| {
            let th = &self.app.cfg.general.theme;
            crate::portal_usb_carte::exemple(crate::portal_carte::Look {
                fg: th.fg,
                bg: th.bg,
                accent: th.accent,
                font: self.app.font,
                title_font: self.app.title_font(),
            })
        });
        // La carte « Contrôle à distance » (MLG-429) : une application
        // factice, clavier et pointeur, l'écran DP-1.
        self.bureau_distant = (SCENES[self.scene] == "bureau-distant").then(|| {
            let th = &self.app.cfg.general.theme;
            crate::portal_bureau_distant_carte::exemple(crate::portal_carte::Look {
                fg: th.fg,
                bg: th.bg,
                accent: th.accent,
                font: self.app.font,
                title_font: self.app.title_font(),
            })
        });
        // La boîte « Forcer à quitter » n'appartient qu'à ses scènes (HIG ENT-10) :
        // quatre applications, l'active en tête ; armée dans la seconde.
        let scene = SCENES[self.scene];
        self.app.force_quit = if matches!(scene, "forcer-quitter" | "forcer-quitter-confirmation") {
            let client = |class: &str, address: &str, workspace: &str| Client {
                address: address.into(),
                class: class.into(),
                title: String::new(),
                workspace: workspace.into(),
                monitor: "DP-1".into(),
            };
            self.app.clients = vec![
                client("foot", "0x60a1", "2"),
                client("firefox", "0x60a2", "1"),
                client("org.gnome.Nautilus", "0x60a3", "1"),
                client("firefox", "0x60a4", "3"),
                client("org.gnome.TextEditor", "0x60a5", crate::hypr::STASH),
                client("foot", "0x60a6", "2"),
            ];
            // Une icône par classe, résolue aussitôt (les scènes d'aperçu
            // n'exécutent pas les tâches) ; à défaut, une image de bureau.
            let stand_ins = self.app_stand_ins();
            for (i, c) in self.app.clients.clone().iter().enumerate() {
                let p = crate::launch::icon_for_class(&c.class, &self.app.apps, None, 48);
                let img = match self.app.app_handle_for(p.as_deref()) {
                    IconImg::None => stand_ins.get(i).copied().unwrap_or(IconImg::None),
                    img => img,
                };
                self.app.class_imgs.insert(c.class.clone(), img);
            }
            Some(super::force_quit::ForceQuit {
                win: Id::unique(),
                apps: super::force_quit::group(&self.app.clients, Some("firefox")),
                selected: Some(0),
                confirm: scene == "forcer-quitter-confirmation",
            })
        } else {
            None
        };
        self.app.islands = matches!(scene, "ilots" | "ilots-connu")
            .then(|| super::islands::Islands::demo(scene == "ilots-connu"));
        // Coup d'œil (MLG-362) : l'aperçu est lu aussitôt (les scènes
        // n'exécutent pas les tâches), sur le dossier de démonstration.
        self.app.quicklook = {
            demo::quicklook(scene).map(|p| {
                let theme = self.app.cfg.general.icon_theme.clone();
                let content = super::quicklook::load(&p, theme.as_deref(), true);
                let now = std::time::Instant::now();
                super::quicklook::QuickLook {
                    win: Id::unique(),
                    paths: vec![p.clone(), demo::quicklook_next()],
                    index: 0,
                    content: Some(content),
                    opening: super::Fade {
                        from: 1.0,
                        to: 1.0,
                        start: now,
                        dur: std::time::Duration::ZERO,
                    },
                    anim_start: now,
                    open_with: (scene == "coup-doeil-ouvrir-avec").then_some(Some(0)),
                    par_défaut: false,
                    // L'aperçu encadre la carte comme Hyprland la fenêtre.
                    fenetre: false,
                    rendus: Default::default(),
                    source: scene == "coup-doeil-page-source",
                    // Un son ou une vidéo qui lit (MLG-437) : la barre des
                    // commandes, à mi-course, la vignette tenant lieu d'image.
                    média: super::quicklook::Média {
                        lecture: matches!(
                            scene,
                            "coup-doeil-video" | "coup-doeil-son" | "coup-doeil-onde"
                        )
                        .then(|| super::quicklook::Lecture {
                            demande: super::quicklook::Demande {
                                chemin: p.clone(),
                                numéro: 0,
                                boîte: (784, 444),
                                volume: 60.0,
                                muet: false,
                                veille: false,
                            },
                            commandes: None,
                            état: Some(crate::media_player::État {
                                prêt: true,
                                durée: Some(match scene {
                                    "coup-doeil-son" => 3.0,
                                    "coup-doeil-onde" => 8.0,
                                    _ => 12.0,
                                }),
                                position: match scene {
                                    "coup-doeil-son" => 1.2,
                                    "coup-doeil-onde" => 3.1,
                                    _ => 4.6,
                                },
                                pause: scene == "coup-doeil-son",
                                volume: 60.0,
                                ..Default::default()
                            }),
                            trame: None,
                            arrêté: false,
                            glisse: None,
                        }),
                        volume: 60.0,
                        muet: false,
                    },
                    // Un dossier (MLG-417) : son occupation calculée sur
                    // place, hors du cache ; en calcul, l'ancien chiffre et
                    // l'indicateur passé le seuil.
                    occupation: scene.starts_with("coup-doeil-dossier").then(|| {
                        let st =
                            crate::dirstats::scan(&p, &crate::dirstats::Limits::default(), &|| {
                                true
                            })
                            .map(|mut st| {
                                st.computed -= 3 * 3600;
                                std::sync::Arc::new(st)
                            });
                        let mut o = super::dirstats::Occupation::de(p.clone(), None);
                        o.stats = st;
                        if scene == "coup-doeil-dossier-calcul" {
                            o.calcul.commence(
                                crate::quicklook::Étape::Chargement,
                                now - std::time::Duration::from_secs(1),
                            );
                        }
                        o
                    }),
                    taille: None,
                }
            })
        };
        // Icônes du menu « Ouvrir avec… », résolues tout de suite.
        if self
            .app
            .quicklook
            .as_ref()
            .is_some_and(|q| q.open_with.is_some())
        {
            for name in super::menu::icons(&self.app.quicklook_open_with_lines()) {
                if !self.app.named_icons.contains_key(&name) {
                    let path = launch::lookup_icon(&name, None, 32)
                        .or_else(|| launch::lookup_icon(&name, Some("Adwaita"), 32));
                    let gen_ = self.app.icons_gen;
                    let _ = self.app.update_inner(Msg::IconResolved(gen_, name, path));
                }
            }
        }
        // Dialogue de fichiers (MLG-380) : sur le dossier de démonstration,
        // ses signets factices.
        self.dialogue = Default::default();
        if let Some(demo::Chooser {
            at,
            chosen,
            current_name,
        }) = demo::chooser(scene)
        {
            use crate::filechooser::{Choice, Filter, Method, Request, Rule};
            let save = scene == "dialogue-fichiers-enregistrer";
            // Un dossier choisi : son occupation dans le panneau (MLG-417).
            let dossier = scene == "dialogue-fichiers-dossier";
            let req = Request {
                method: if save { Method::Save } else { Method::Open },
                app_id: "org.mozilla.firefox".into(),
                parent_window: String::new(),
                title: if save {
                    crate::i18n::tr("Enregistrer la page").into()
                } else {
                    crate::i18n::tr("Envoyer un fichier").into()
                },
                accept_label: None,
                modal: true,
                multiple: !save,
                directory: false,
                filters: vec![
                    Filter {
                        name: crate::i18n::tr("Images").into(),
                        rules: vec![Rule::Mime("image/*".into())],
                    },
                    Filter {
                        name: crate::i18n::tr("Tous les fichiers").into(),
                        rules: vec![Rule::Glob("*".into())],
                    },
                ],
                current_filter: Some(if save || dossier { 1 } else { 0 }),
                choices: if save {
                    Vec::new()
                } else {
                    vec![Choice {
                        id: "ro".into(),
                        label: crate::i18n::tr("Lecture seule").into(),
                        options: Vec::new(),
                        value: "true".into(),
                    }]
                },
                current_name,
                current_folder: Some(at.clone()),
                current_file: None,
                files: Vec::new(),
                caller: None,
            };
            let theme = self.app.cfg.general.icon_theme.clone();
            self.dialogue
                .exemple(theme.as_deref(), req, at, &demo::bookmarks(), save, chosen);
            for name in [
                "user-home",
                "document-open-recent",
                "folder",
                "drive-harddisk",
                "text-x-generic",
            ] {
                if !self.app.named_icons.contains_key(name) {
                    let path = launch::lookup_icon(name, None, 32)
                        .or_else(|| launch::lookup_icon(name, Some("Adwaita"), 32));
                    let gen_ = self.app.icons_gen;
                    let _ = self
                        .app
                        .update_inner(Msg::IconResolved(gen_, name.to_string(), path));
                }
            }
        }
        // L'affichage à l'écran n'appartient qu'à sa scène.
        if SCENES[self.scene] != "osd" {
            self.app.osd = None;
        }
        self.app.space_map = None;
        if SCENES[self.scene] == "animations-effets" {
            self.app.subtabs.insert("animations", "effets");
        }
        // Animations : quelques éléments personnalisés, pour voir les contrôles.
        if SCENES[self.scene].starts_with("animations") {
            let fx = &mut Arc::make_mut(&mut self.app.cfg).general.fx;
            fx.anims.insert(
                "windowsIn".into(),
                crate::fx::Anim {
                    enabled: true,
                    speed: 4.0,
                    curve: "spring".into(),
                    style: Some("popin".into()),
                },
            );
            fx.anims.insert(
                "workspaces".into(),
                crate::fx::Anim {
                    enabled: true,
                    speed: 6.0,
                    curve: "ease-out".into(),
                    style: Some("slidefade".into()),
                },
            );
            fx.options.insert(
                "decoration.blur.variant".into(),
                crate::tiling::OptValue::Num(9.0),
            );
            fx.options.insert(
                "decoration.rounding".into(),
                crate::tiling::OptValue::Num(12.0),
            );
        }
        // IA → Assistant : l'abonnement Claude Code choisi.
        if SCENES[self.scene] == "assistant" {
            Arc::make_mut(&mut self.app.cfg)
                .general
                .apps
                .insert("ai".into(), "claude".into());
        }
        // IA : deux fournisseurs ajoutés, SmartUI par LYRA (par défaut).
        if matches!(SCENES[self.scene], "ia-services" | "smartui") {
            use crate::ai_services::{Provider, Service};
            let g = &mut Arc::make_mut(&mut self.app.cfg).general;
            g.ai.services = vec![
                Service {
                    id: "anthropic".into(),
                    name: "Claude (perso)".into(),
                    kind: Provider::Anthropic,
                    endpoint: String::new(),
                    model: String::new(),
                },
                Service {
                    id: "compatible".into(),
                    name: "Ollama (ce poste)".into(),
                    kind: Provider::Compatible,
                    endpoint: String::new(),
                    model: "qwen2.5-vl".into(),
                },
            ];
            g.launcher.smartui = true;
            g.launcher.smartui_auto = Some(true);
            self.app.subtabs.insert(
                "assistant",
                if SCENES[self.scene] == "smartui" {
                    "smartui"
                } else {
                    "services"
                },
            );
        }
        // Gestes (HIG ENT-03) : celui de Hyprland pour les espaces, puis les
        // gestes système par défaut.
        if SCENES[self.scene] == "gestes" {
            let h = &mut Arc::make_mut(&mut self.app.cfg).general.hypr;
            h.gestures = vec![serde_json::json!({
                "fingers": 3,
                "direction": "horizontal",
                "action": "workspace",
            })];
            h.gestures_seeded = false;
            h.gestures_added.clear();
            crate::hyprset::seed_gestures(h);
            self.app.subtabs.insert("input", "gestes");
        }
        // Style des fenêtres (MLG-631) : chaque profil, macOS retouché.
        if SCENES[self.scene].starts_with("fenetres-style") {
            use crate::window_profile::Profile;
            self.app.subtabs.insert("windows", "style");
            let g = &mut Arc::make_mut(&mut self.app.cfg).general;
            match SCENES[self.scene] {
                "fenetres-style-windows" => g.window_profile = Profile::Windows,
                "fenetres-style-macos" => {
                    g.window_profile = Profile::Macos;
                    g.desktop_styles.macos.edges = false;
                }
                _ => {}
            }
            // Ses raccourcis : deux déjà pris par un hyprland.lua d'exemple.
            let source = crate::keymap::parse_source(
                "hl.bind(\"SUPER + left\", hl.dsp.focus({ workspace = \"e-1\" }))\n\
                 hl.bind(\"SUPER + H\", hl.dsp.focus({ direction = \"left\" }))\n",
            );
            let binds = serde_json::json!([
                { "modmask": 64, "key": "left", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(focus)" },
                { "modmask": 64, "key": "H", "submap": "", "description": "", "dispatcher": "HL.Dispatcher(focus)" },
            ]);
            self.app.key_report.essentials = crate::essentials::plan(
                &self.app.cfg.general.keys,
                &binds,
                &source,
                &[],
                crate::window_profile::style(&self.app.cfg),
            );
            // Les raccourcis d'origine de Kinesis : le zoom du workspace.
            if SCENES[self.scene] == "fenetres-style-kinesis" {
                let bind = |m: u32, key: &str, code: u32, d: &str| {
                    serde_json::json!({ "submap": "", "description": "", "modmask": m,
                        "key": key, "keycode": code, "dispatcher": format!("HL.Dispatcher({d})") })
                };
                let mut binds = vec![
                    bind(8, "", 20, "scale"),
                    bind(8, "", 21, "scale"),
                    bind(8, "", 19, "scale"),
                    bind(8, "A", 0, "atlas"),
                    bind(8, "mouse:272", 0, "pan"),
                    bind(8, "Right", 0, "focus"),
                    bind(8, "Left", 0, "focus"),
                ];
                for c in 10..19 {
                    binds.push(bind(8, "", c, "focus"));
                    binds.push(bind(9, "", c, "move"));
                }
                let binds = serde_json::Value::from(binds);
                let source: Vec<_> = binds
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| {
                        Some(crate::keymap::SourceBind {
                            combo: (b["modmask"].as_u64()? as u32, crate::hypr::bind_key(b)?),
                            line: 0,
                            action: String::new(),
                            call: String::new(),
                            file: crate::declarations::raccourcis::ORIGINE.into(),
                        })
                    })
                    .collect();
                self.app.key_report.essentials = crate::essentials::plan(
                    &self.app.cfg.general.keys,
                    &binds,
                    &source,
                    &[],
                    crate::window_profile::style(&self.app.cfg),
                );
                self.app.key_report.hyprland = crate::essentials::inventory(&binds, &source);
            }
        }
        // Fenêtres, curseur, environnement (MLG-141, 142, 144) : valeurs
        // d'exemple, l'aperçu ne lit pas Hyprland.
        if matches!(
            SCENES[self.scene],
            "fenetres-apparence" | "fenetres-regles" | "curseur" | "environnement"
        ) {
            use crate::tiling::OptValue;
            let h = &mut Arc::make_mut(&mut self.app.cfg).general.hypr;
            h.options
                .insert("general.gaps_in".into(), OptValue::Sides([5; 4]));
            h.options
                .insert("general.border_size".into(), OptValue::Num(2.0));
            h.options.insert(
                "general.col.active_border".into(),
                OptValue::Gradient(
                    vec![
                        crate::config::Rgba(0x45, 0x41, 0x58, 0xff),
                        crate::config::Rgba(0x95, 0x80, 0xff, 0xff),
                    ],
                    90,
                ),
            );
            h.env = vec![
                ("XCURSOR_THEME".into(), "Adwaita".into()),
                ("XCURSOR_SIZE".into(), "24".into()),
                ("QT_QPA_PLATFORM".into(), "wayland;xcb".into()),
            ];
            h.rules = vec![crate::hyprset::Rule {
                kind: crate::hyprset::RuleKind::Window,
                body: serde_json::json!({
                    "name": "float-pavucontrol",
                    "match": { "class": "^(pavucontrol)$" },
                    "float": true
                }),
            }];
            let tab = match SCENES[self.scene] {
                "fenetres-regles" => ("windows", "regles"),
                "curseur" => ("input", "curseur"),
                "environnement" => ("hyprconfig", "environnement"),
                _ => ("windows", "apparence"),
            };
            self.app.subtabs.insert(tab.0, tab.1);
        }
        if SCENES[self.scene] == "veille" {
            self.app.subtabs.insert("lock", "veille");
            Arc::make_mut(&mut self.app.cfg).general.idle.manage = true;
        }
        if let Ok(spec) = std::env::var("HYPRDESK_PREVIEW_SUBTAB") {
            for pair in spec.split(',') {
                if let Some((pkg, sub)) = pair.split_once('=')
                    && let Some(info) = plugins::find(pkg.trim())
                    && let Some(sub) = plugins::find_tab(info.id, sub)
                {
                    self.app.subtabs.insert(info.id, sub);
                }
            }
        }
        // Disposition des Réglages (MLG-616) : HYPRDESK_PREVIEW_SETTINGS_LAYOUT=
        // grille, et la page montrée : HYPRDESK_PREVIEW_SETTINGS_VUE=accueil |
        // <id de catégorie> (volet sinon), une recherche :
        // HYPRDESK_PREVIEW_SETTINGS_SEARCH=clavier.
        if let Ok(d) = std::env::var("HYPRDESK_PREVIEW_SETTINGS_LAYOUT") {
            Arc::make_mut(&mut self.app.cfg).general.settings_layout = d;
        }
        if let Some(tab) = tab {
            self.app.panel = Some(Panel::new(self.desktop));
            // En configuration de base : les seuls réglages modifiés (MLG-620).
            self.app.adv_reset();
            let _ = self.app.panel_update(PanelMsg::Tab(tab));
            if let Ok(v) = std::env::var("HYPRDESK_PREVIEW_SETTINGS_VUE") {
                let vue = match v.trim() {
                    "accueil" => Some(super::panel::Vue::Accueil),
                    id => crate::settings_layout::categorie(id)
                        .map(|c| super::panel::Vue::Categorie(c.id)),
                };
                if let Some(vue) = vue {
                    let _ = self.app.panel_update(PanelMsg::Vue(vue));
                }
            }
            if let Ok(q) = std::env::var("HYPRDESK_PREVIEW_SETTINGS_SEARCH") {
                let _ = self.app.panel_update(PanelMsg::Search(q));
            }
            let _ =
                self.app
                    .panel_update(PanelMsg::Plugin(PluginMsg::Desktop(desktop::Msg::Fonts(
                        launch::font_families(),
                    ))));
            let _ = self
                .app
                .panel_update(PanelMsg::Plugin(PluginMsg::Icons(icons::Msg::Themes(
                    launch::icon_themes(),
                ))));
            // Échelle des curseurs (HIG SEL-09) : les options des composants
            // du thème, onglet Réglages rapides : curseurs gradués (colonnes).
            if SCENES[self.scene] == "reglages-echelle" {
                self.app.subtabs.insert("theme", "composants");
                if let Some(p) = self.app.panel.as_mut() {
                    p.theme.components_tab = "controls";
                }
            }
            if SCENES[self.scene] == "reglages-surfaces" {
                self.app.subtabs.insert("theme", "transparence");
                // Section avancée dépliée (MLG-620).
                self.app.adv_open.insert(
                    "theme\u{1}transparence\u{1}Matériau, opacité et flou de chaque surface".into(),
                );
                Arc::make_mut(&mut self.app.cfg)
                    .general
                    .theme
                    .effects
                    .insert(config::Place::Dock, config::Material::GlassClear.effect());
            }
            if SCENES[self.scene] == "reglages-composants" {
                self.app.subtabs.insert("theme", "composants");
                if let Some(p) = self.app.panel.as_mut() {
                    p.theme.components_tab = "wallpaper";
                }
            }
            if SCENES[self.scene] == "reglages-icones" {
                self.app.subtabs.insert("theme", "couleurs");
            }
            // État lu tout de suite (la scène ne joue pas les tâches) : le
            // vrai pack, les vrais thèmes installés.
            if SCENES[self.scene] == "reglages-themes-icones" {
                self.app.subtabs.insert("theme", "themes");
                if let Some(p) = self.app.panel.as_mut() {
                    let (drawn, total, files) = crate::smartui_pack::status(usize::MAX);
                    let st = &mut p.theme.icons;
                    st.themes = launch::icon_themes();
                    st.system = hyprdesk_files::icons::system_theme();
                    st.drawn = drawn;
                    st.total = total;
                    st.preview = files
                        .iter()
                        .filter_map(|f| std::fs::read(f).ok())
                        .map(iced::widget::svg::Handle::from_memory)
                        .collect();
                    st.job = Some("12/57 text-x-python3…".into());
                }
            }
            // Ajouter un raccourci (MLG-445) : l'éditeur ouvert, une
            // application cherchée et choisie, une combinaison en conflit.
            if SCENES[self.scene] == "raccourcis-ajout"
                && let Some(p) = self.app.panel.as_mut()
            {
                use plugins::keys::{Clash, Draft, Target};
                p.keys.draft = Some(Draft {
                    combo: "SUPER + T".into(),
                    app: "firefox".into(),
                    query: "fi".into(),
                    ..Default::default()
                });
                p.keys.clash = Some(Clash {
                    target: Target::New,
                    combo: "SUPER + Q".into(),
                    other: None,
                    what: "hl.dsp.window.close()".into(),
                    origin: "hyprland.lua:3".into(),
                    hyprdesk: false,
                });
            }
            if SCENES[self.scene] == "reglages-coins" {
                self.app.subtabs.insert("desktop", "coins");
                let cfg = config::Config::default();
                let mut s = crate::settings::Settings::default();
                for (k, v) in [
                    ("corners.top_right", "launcher"),
                    ("corners.bottom_left_modifier", "ctrl"),
                ] {
                    let _ = crate::design_options::set(&mut s, &cfg, k, v);
                }
                Arc::make_mut(&mut self.app.cfg).general.plugin_options =
                    s.plugin_options.unwrap_or_default();
            }
            // Valeur d'un curseur saisie (HIG SEL-08) : « Taille des icônes »,
            // Dock → Apparence ; l'aperçu ne peut pas cliquer la valeur.
            if SCENES[self.scene] == "reglages-valeur-saisie"
                && let Some(p) = self.app.panel.as_mut()
            {
                self.app.subtabs.insert("dock", "apparence");
                p.slider = Some(SliderEdit::new(
                    plugins::dock::size_spec(),
                    f64::from(self.app.cfg.general.launcher.size),
                ));
            }
        }
        // L'assistant du style : chaque étape, vers macOS (ou en mosaïque).
        self.app.fenetres_assistant = None;
        if let Some(etape) = SCENES[self.scene].strip_prefix("fenetres-assistant-") {
            use crate::window_profile::Profile;
            use plugins::windows::assistant::{Etape, Msg as A};
            self.app.subtabs.insert("windows", "style");
            if let Some(p) = self.app.panel.as_mut() {
                p.input.cur = Some(Default::default());
                p.input.touchpad = true;
            }
            let _ = self.app.style_assistant_update(A::Ouvrir);
            if etape != "mosaique" {
                let _ = self.app.style_assistant_update(A::Modele(Profile::Macos));
            }
            let _ = self.app.style_assistant_update(A::Aller(match etape {
                "modele" => Etape::Modele,
                "fenetres" | "mosaique" => Etape::Fenetres,
                "gestes" => Etape::Gestes,
                "resume" => Etape::Resume,
                _ => Etape::Fait,
            }));
        }
        // Clavier et souris : la configuration de l'utilisateur (l'aperçu ne
        // lit pas Hyprland) et les dispositions de xkeyboard-config.
        if matches!(
            SCENES[self.scene],
            "clavier-souris" | "acces-clavier" | "raccourcis-applications"
        ) && let Some(p) = self.app.panel.as_mut()
        {
            let (layouts, variants) = crate::inputs::layouts();
            // Raccourcis des applications (MLG-431) : une liée, une sans
            // touche, une dont la touche est prise par Hyprland.
            let apps = if SCENES[self.scene] == "raccourcis-applications" {
                use crate::portal_raccourcis::{Liaison, LigneRéglages, Pris};
                let l =
                    |app: &str, id: &str, d: &str, c: &str, conflit: Option<Pris>| LigneRéglages {
                        liaison: Liaison {
                            app: app.into(),
                            id: id.into(),
                            description: d.into(),
                            combo: c.into(),
                            quand: 0,
                        },
                        conflit,
                    };
                vec![
                    (
                        "com.obsproject.Studio".to_string(),
                        "OBS Studio".to_string(),
                        vec![
                            l(
                                "com.obsproject.Studio",
                                "record",
                                "Démarrer l'enregistrement",
                                "SUPER + F9",
                                None,
                            ),
                            l("com.obsproject.Studio", "pause", "Pause", "", None),
                        ],
                    ),
                    (
                        "programme:brave".to_string(),
                        "brave".to_string(),
                        vec![l(
                            "programme:brave",
                            "play",
                            "Lecture/pause",
                            "SUPER + Return",
                            Some(Pris::Hyprland("exec_cmd".into())),
                        )],
                    ),
                ]
            } else {
                Vec::new()
            };
            p.input = super::plugins::input::State {
                apps,
                loaded: true,
                cur: Some(crate::inputs::Inputs {
                    kb_layout: "fr".into(),
                    kb_variant: "azerty".into(),
                    tp_natural_scroll: true,
                    ..Default::default()
                }),
                layouts,
                variants,
                ..Default::default()
            };
        }
        // IA → Assistant : LYRA installée, service actif (l'aperçu ne sonde rien).
        if SCENES[self.scene] == "assistant"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.assistant.status = Some(super::plugins::assistant::Status {
                installed: true,
                service: true,
                provider_flag: true,
                context_dir: true,
            });
        }
        // Autres services IA : clé Anthropic au trousseau, Ollama sans clé.
        if SCENES[self.scene] == "ia-services"
            && let Some(p) = self.app.panel.as_mut()
        {
            use crate::ai_services::KeySource;
            let keys = &mut p.assistant.services.providers.keys;
            keys.insert("anthropic".into(), KeySource::Keyring);
            keys.insert("compatible".into(), KeySource::Missing);
        }
        // SmartUI design : icônes du dépôt (assets/preview/smartui), une
        // proposition à valider, une génération en cours.
        if SCENES[self.scene] == "smartui"
            && let Some(p) = self.app.panel.as_mut()
        {
            use super::plugins::assistant::services::Row;
            let demo = |key: &str| {
                std::fs::read(format!(
                    "{}/assets/preview/smartui/{key}.svg",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .ok()
                .map(iced::widget::svg::Handle::from_memory)
            };
            let row = |key: &str, class: &str, name: &str, state: u8| {
                let icon = demo(key);
                Row {
                    key: key.into(),
                    class: class.into(),
                    name: name.into(),
                    original: crate::smartui::original_icon(class, &[], None),
                    proposal: if state == 1 { icon.clone() } else { None },
                    validated: if state == 0 { icon } else { None },
                }
            };
            let s = &mut p.assistant.services;
            s.rows = vec![
                row("firefox", "firefox", "Firefox", 0),
                row("kitty", "kitty", "kitty", 0),
                row("org.xfce.thunar", "thunar", "Thunar", 0),
                row("zcode", "zcode", "Zcode", 0),
                row("brave-desktop", "brave-browser", "Brave", 1),
                row("marktext", "marktext", "MarkText", 2),
            ];
            s.busy = Some("marktext".into());
        }
        // Stockage : des disques, un dossier et un ménage d'exemple (l'aperçu
        // ne lit ni les disques ni le dossier personnel).
        if SCENES[self.scene].starts_with("stockage")
            && let Some(p) = self.app.panel.as_mut()
        {
            super::plugins::storage::demo(&mut p.storage);
            match SCENES[self.scene] {
                "stockage-occupation" => {
                    self.app.subtabs.insert("storage", "occupation");
                }
                "stockage-carte" => {
                    self.app.subtabs.insert("storage", "occupation");
                    p.storage.forme = super::occupation_graphe::Forme::Carte;
                }
                "stockage-menage" => {
                    self.app.subtabs.insert("storage", "menage");
                }
                _ => {}
            }
        }
        // À propos : un poste de démonstration.
        if SCENES[self.scene] == "a-propos"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.about.facts = Some(super::plugins::about::Facts {
                base: false,
                os: "Arch Linux".into(),
                kernel: "7.2.15-arch1-1".into(),
                hyprland: "v0.57.0 (3f1a2c4)".into(),
                install: "bureau complet · écran de connexion de hyprdesk".into(),
                lyra: Some("~/.local/bin/hyprpanel-chat".into()),
                deps: (21, 23),
                smartui_icons: 6,
                files: [
                    ("autostart.lua", false),
                    ("binds.lua", false),
                    ("hyprland.lua", false),
                    ("animations.lua", true),
                    ("appearance.lua", true),
                    ("env.lua", true),
                    ("inputs.lua", true),
                    ("layouts.lua", true),
                    ("monitors.lua", true),
                    ("rules.lua", true),
                    ("system.lua", true),
                ]
                .into_iter()
                .map(|(n, g)| (n.to_string(), g))
                .collect(),
                adopted: 99,
                history: (14, Some("16/11 09:42 · Réglages".into())),
            });
        }
        // Sauvegarde : dépôt sur un disque externe, à jour, un second disque.
        if SCENES[self.scene].starts_with("sauvegarde") {
            let disk = std::path::PathBuf::from(demo::BACKUP_DISK);
            Arc::make_mut(&mut self.app.cfg)
                .general
                .plugin_options
                .entry("ui.backup".to_string())
                .or_default()
                .insert(
                    "destination".to_string(),
                    crate::tiling::OptValue::Str(crate::backup::disk_destination(&disk)),
                );
            let last = chrono::Utc::now().timestamp() - 12 * 60;
            super::plugins::backup::init_fields(&mut self.app);
            if let Some(tab) = match SCENES[self.scene] {
                "sauvegarde-restaurer" => Some("restaurer"),
                "sauvegarde-destinations" => Some("destinations"),
                "sauvegarde-dossiers" => Some("contenu"),
                _ => None,
            } {
                self.app.subtabs.insert("backup", tab);
            }
            // Deux dépôts : le disque de tous les jours, et un ancien.
            let now = last + 12 * 60;
            let fresh = matches!(
                SCENES[self.scene],
                "sauvegarde-a-faire" | "sauvegarde-destinations"
            );
            let depots = {
                use crate::backup::live::Keyring;
                use crate::backup::tableau::Depot;
                use crate::backup::{
                    Availability, Destination, PHASE_BACKUP, PHASE_CHECK, RESULT_OK,
                    RESULT_PARTIAL, Record, State, Summary,
                };
                let record = |started: i64, kind: &str, result: &str| Record {
                    started,
                    ended: started + 95,
                    kind: kind.into(),
                    origin: "timer".into(),
                    result: result.into(),
                    added: 12_100_000,
                    files: 112_000,
                    message: String::new(),
                };
                let state = |last: i64| State {
                    last_success: Some(last),
                    last_added: 48_300_000,
                    history: (0..24)
                        .rev()
                        .map(|i| {
                            let at = last - i * 3600;
                            match i {
                                9 => record(at, PHASE_CHECK, RESULT_OK),
                                4 | 15 => record(at, PHASE_BACKUP, RESULT_PARTIAL),
                                _ => record(at, PHASE_BACKUP, RESULT_OK),
                            }
                        })
                        .collect(),
                    ..Default::default()
                };
                let depot = |mount: &std::path::Path, active: bool, last: Option<i64>| {
                    let repo = crate::backup::disk_destination(mount);
                    let there = last.is_some();
                    Depot {
                        dest: Destination::Disk(repo.clone().into()),
                        repo,
                        active,
                        availability: if there {
                            Availability::Ready
                        } else {
                            Availability::DiskAbsent
                        },
                        keyring: if there {
                            Keyring::Present
                        } else {
                            Keyring::Missing
                        },
                        summary: last.map_or(Summary::Never, |last| Summary::UpToDate { last }),
                        state: last.map(state).unwrap_or_default(),
                        exists: there.then_some(true),
                        copies: there.then_some(106),
                        space: there.then_some(crate::volumes::Espace {
                            total: 2_000_000_000_000,
                            used: 1_240_000_000_000,
                            avail: 760_000_000_000,
                        }),
                    }
                };
                let other = std::path::Path::new(demo::OTHER_DISK);
                if fresh {
                    vec![
                        depot(&disk, true, None),
                        depot(other, false, Some(now - 13 * 86_400)),
                    ]
                } else {
                    vec![depot(&disk, true, Some(last))]
                }
            };
            if let Some(p) = self.app.panel.as_mut() {
                p.backup.loaded = true;
                p.backup.probe = super::plugins::backup::Probe {
                    restic: Some("0.20.0".into()),
                    secret_tool: true,
                    password: true,
                    availability: Some(crate::backup::Availability::Ready),
                    disks: vec![disk, demo::OTHER_DISK.into()],
                    depots,
                    state: crate::backup::State {
                        last_success: Some(last),
                        last_added: 48_300_000,
                        ..Default::default()
                    },
                    summary: crate::backup::Summary::UpToDate { last },
                    foreign_repo: false,
                    keyring: crate::backup::live::Keyring::Present,
                    keyring_owner: None,
                    next: Some(last + 60 * 60),
                    sources: if fresh {
                        Vec::new()
                    } else {
                        vec![crate::backup::live::Source {
                            path: demo::SHOWN_HOME.into(),
                            origin: crate::backup::live::SourceOrigin::Settings,
                            covered_by: None,
                            missing: false,
                            excluded: false,
                        }]
                    },
                    sources_error: None,
                };
                if fresh {
                    let b = &mut p.backup.probe;
                    b.availability = Some(crate::backup::Availability::DiskAbsent);
                    b.password = false;
                    b.keyring = crate::backup::live::Keyring::Missing;
                    b.summary = crate::backup::Summary::Never;
                    b.state = Default::default();
                    b.next = None;
                }
                if SCENES[self.scene] == "sauvegarde-en-cours" {
                    use crate::backup::live::{Source, SourceOrigin};
                    use crate::backup::{RESULT_FAILED, RESULT_OK, Record, Running};
                    let home = std::path::PathBuf::from(demo::SHOWN_HOME);
                    let now = chrono::Utc::now().timestamp();
                    let b = &mut p.backup.probe;
                    b.sources = vec![
                        Source {
                            path: home.clone(),
                            origin: SourceOrigin::Settings,
                            covered_by: None,
                            missing: false,
                            excluded: false,
                        },
                        Source {
                            path: home.join("Pictures"),
                            origin: SourceOrigin::HyprFiles,
                            covered_by: Some(home.clone()),
                            missing: false,
                            excluded: false,
                        },
                        Source {
                            path: "/srv/photos".into(),
                            origin: SourceOrigin::HyprFiles,
                            covered_by: None,
                            missing: false,
                            excluded: false,
                        },
                    ];
                    b.state.running = Some(Running {
                        pid: std::process::id(),
                        started: now - 263,
                        percent: 0.42,
                        phase: crate::backup::PHASE_BACKUP.into(),
                        origin: "timer".into(),
                        files_done: 48_210,
                        total_files: 112_400,
                        bytes_done: 19_800_000_000,
                        total_bytes: 47_100_000_000,
                        seconds_remaining: Some(362),
                        current: Some(
                            home.join("Pictures/2026/vacances/IMG_4182.jpg")
                                .to_string_lossy()
                                .into_owned(),
                        ),
                        ..Default::default()
                    });
                    b.summary = crate::backup::Summary::Running { percent: 0.42 };
                    for (i, (result, added, msg)) in [
                        (RESULT_OK, 48_300_000, ""),
                        (
                            RESULT_FAILED,
                            0,
                            "Aucun mot de passe au trousseau pour le dépôt /run/media/u/T7/hyprdesk-sauvegarde",
                        ),
                        (RESULT_OK, 12_100_000, ""),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let at = last - (3 - i as i64) * 3600;
                        b.state.record(Record {
                            started: at,
                            ended: at + 95,
                            kind: crate::backup::PHASE_BACKUP.into(),
                            origin: "timer".into(),
                            result: result.into(),
                            added,
                            files: 112_000,
                            message: msg.into(),
                        });
                    }
                    if let Some(d) = b.depots.first_mut() {
                        d.state = b.state.clone();
                        d.summary = b.summary.clone();
                    }
                    p.backup.expanded = b.state.history.get(1).map(|r| r.started);
                }
                if SCENES[self.scene] == "sauvegarde-restaurer" {
                    use crate::backup::{Node, NodeKind, Snapshot};
                    let home = std::path::PathBuf::from(demo::SHOWN_HOME);
                    let snaps: Vec<Snapshot> = (0..30)
                        .map(|i| Snapshot {
                            id: format!("{i:08x}"),
                            short_id: format!("{i:08x}"),
                            time: chrono::DateTime::from_timestamp(last - (29 - i) * 3600, 0)
                                .unwrap_or_default()
                                .fixed_offset(),
                            paths: vec![home.to_string_lossy().into_owned()],
                            hostname: "poste".into(),
                            files: 120_000,
                            bytes: 0,
                        })
                        .collect();
                    let docs = home.join("Documents");
                    let node = |name: &str, kind: NodeKind, size: u64| Node {
                        name: name.into(),
                        kind,
                        path: docs.join(name),
                        size,
                        mtime: None,
                    };
                    let b = &mut p.backup;
                    b.snapshot = snaps.last().cloned();
                    b.snapshots = Some(snaps);
                    b.root = home;
                    b.dir = docs.clone();
                    b.nodes = Some(vec![
                        (node("Factures", NodeKind::Dir, 0), true),
                        (node("Projets", NodeKind::Dir, 0), true),
                        (node("contrat.pdf", NodeKind::File, 412_000), true),
                        (node("rapport.odt", NodeKind::File, 1_830_000), false),
                    ]);
                    b.restored = Some(docs.join("notes (sauvegarde du 2026-11-28 18h04).md"));
                }
            }
        }
        // Mots de passe : coffre ouvert, gnome-keyring encore là, reprise à confirmer.
        if SCENES[self.scene] == "mots-de-passe"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.passwords = super::plugins::passwords::State {
                loaded: true,
                gnome_keyring: true,
                holder: Some(("gnome-keyring-daemon".into(), 1834)),
                pam_mymfa: true,
                mymfa_module: true,
                confirm: true,
                ..Default::default()
            };
            self.app.mfa = crate::mymfa::State {
                installed: true,
                vault: true,
                locked: false,
                sealed: true,
                session_key: false,
                secret_service: false,
            };
        }
        // Écran de connexion : GDM en service, greetd installé, configuration
        // écrite, bascule à confirmer.
        if SCENES[self.scene] == "ecran-connexion"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.login = super::plugins::login::State {
                status: crate::greeter_setup::Status {
                    dm: Some("gdm.service".into()),
                    dm_active: true,
                    greetd: true,
                    cage: true,
                    greeter_user: true,
                    binary: Some(crate::greeter_setup::SYSTEM_BIN.into()),
                    command: Some(crate::greeter_setup::greeter_command(
                        crate::greeter_setup::SYSTEM_BIN,
                        &crate::greeter_setup::Profile {
                            layout: "fr".into(),
                            variant: "azerty".into(),
                            ..Default::default()
                        },
                        crate::greeter_setup::Compositor::Hyprland("start-hyprland"),
                    )),
                    hyprland: true,
                    fprintd: true,
                    ours: true,
                    loaded: true,
                    ..Default::default()
                },
                confirm: true,
                keyboard: ("fr".into(), "azerty".into(), String::new()),
                ..Default::default()
            };
        }
        // Plugins → Mises à jour → Configurer : options et commandes d'exemple.
        if SCENES[self.scene] == "plugin-config" {
            use crate::tiling::OptValue;
            Arc::make_mut(&mut self.app.cfg)
                .catalog
                .push(crate::config::WidgetType {
                    id: "updates".into(),
                    name: crate::i18n::tr("Mises à jour").into(),
                    description: crate::i18n::tr("Paquets à mettre à jour ; mise à jour en un clic. Tout à jour : une coche discrète (option masquer_a_jour pour la cacher).").into(),
                    source: crate::config::WidgetSource::Bundled,
                    anchor: crate::config::Anchor::TopRight,
                    toggleable: true,
                    error: None,
                    options: vec![
                        ("detaille".into(), OptValue::Bool(true)),
                        ("masquer_a_jour".into(), OptValue::Bool(false)),
                        ("texte".into(), OptValue::Bool(true)),
                    ],
                });
        }
        if SCENES[self.scene] == "plugin-config"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.plugins.tab = super::plugins::plugins::Tab::Widgets;
            p.plugins.configuring = Some("updates".into());
            p.plugins.polkit_keep = true;
            p.plugins.update_sources = vec![
                (
                    "pacman".into(),
                    "Dépôts Arch".into(),
                    "checkupdates".into(),
                    String::new(),
                ),
                (
                    "aur".into(),
                    "AUR".into(),
                    "yay -Qua".into(),
                    "yay -Syu --noconfirm --sudo pkexec --answerclean None --answerdiff None"
                        .into(),
                ),
            ];
        }
        // Son : appareils et applications d'exemple (l'aperçu ne lit pas PipeWire).
        if SCENES[self.scene] == "son"
            && let Some(p) = self.app.panel.as_mut()
        {
            let n = |id: u32, name: &str, default: bool, volume: f32, muted: bool| {
                super::plugins::sound::Node {
                    id,
                    name: name.into(),
                    default,
                    volume,
                    muted,
                }
            };
            p.sound = super::plugins::sound::State {
                outputs: vec![
                    n(46, "Audio intégré (IEC958)", false, 1.0, false),
                    n(55, "Arctis Nova Pro Wireless", true, 0.45, false),
                ],
                inputs: vec![n(56, "Arctis Nova Pro Wireless Mono", true, 0.9, false)],
                streams: vec![
                    n(78, "Firefox", false, 0.8, false),
                    n(91, "Spotify", false, 0.6, true),
                ],
                loaded: true,
            };
        }
        // Énergie et Date et heure : états d'exemple (l'aperçu ne lit pas le système).
        if SCENES[self.scene] == "energie"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.energy = super::plugins::energy::State {
                profiles: vec![
                    ("performance".into(), false),
                    ("balanced".into(), true),
                    ("power-saver".into(), false),
                ],
                batteries: vec![("BAT0".into(), 76, "Discharging".into())],
                loaded: true,
            };
            Arc::make_mut(&mut self.app.cfg).general.idle.manage = true;
        }
        // Performance : profil Équilibré posé (l'aperçu ne lit pas Hyprland).
        if SCENES[self.scene] == "performance" {
            crate::perf::Profile::Balanced
                .apply(&mut Arc::make_mut(&mut self.app.cfg).general.fx.options);
        }
        // Langue et région : des locales d'exemple, anglais pour les
        // applications et formats français (l'aperçu ne lit pas le système).
        if SCENES[self.scene] == "langue-region" {
            let g = &mut Arc::make_mut(&mut self.app.cfg).general;
            g.locale_apps = "en_US.UTF-8".into();
            g.locale_formats = "fr_FR.UTF-8".into();
            if let Some(p) = self.app.panel.as_mut() {
                super::plugins::language::demo(&mut p.language);
            }
        }
        if SCENES[self.scene] == "date-heure"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.datetime = super::plugins::datetime::State {
                timezone: "Europe/Paris".into(),
                ntp: true,
                can_ntp: true,
                synced: true,
                local_rtc: false,
                zones: vec!["Europe/London".into(), "Europe/Paris".into()],
                loaded: true,
                can_set: true,
                error: None,
            };
        }
        // Paquet « Notifications » (HIG PAT-07) : l'aperçu ne lit pas l'état
        // gardé. Trois applications ont demandé (un style chacune) et figurent
        // à l'historique, qui leur donne nom et icône ; une quatrième, refusée,
        // n'y est pas et garde sa clé. Même idiome : icônes résolues tout de
        // suite (pas de tâche dans l'aperçu).
        // Permissions des applications (MLG-388) : l'aperçu ne lit ni le
        // magasin du portail ni ses préférences.
        if SCENES[self.scene] == "reglages-permissions" {
            use crate::permission_store::Permission;
            let app = |id: &str, name: &str| crate::launch::AppInfo {
                generic_name: None,
                keywords: Vec::new(),
                program: None,
                id: id.into(),
                name: name.into(),
                icon: Some(id.into()),
                wm_class: None,
                mime_types: Vec::new(),
                categories: Vec::new(),
                available: true,
            };
            self.app.apps = Arc::new(vec![
                app("org.mozilla.firefox", "Firefox"),
                app("org.signal.Signal", "Signal"),
            ]);
            let perm = |table: &str, id: &str, a: &str, v: &[&str]| Permission {
                table: table.into(),
                id: id.into(),
                app: a.into(),
                valeurs: v.iter().map(|s| s.to_string()).collect(),
            };
            if let Some(p) = self.app.panel.as_mut() {
                p.apps.permissions = Some(plugins::apps::Permissions {
                    répondants: vec![
                        ("Permissions (caméra, position…)", Some("hyprdesk".into())),
                        ("Ouvrir avec (choix d'application)", Some("gtk".into())),
                    ],
                    liste: Ok(vec![
                        perm("devices", "camera", "org.mozilla.firefox", &["yes"]),
                        perm("devices", "camera", "org.signal.Signal", &["no"]),
                        perm(
                            "location",
                            "location",
                            "org.mozilla.firefox",
                            &["CITY", "1795900000"],
                        ),
                    ]),
                });
            }
        }
        if matches!(
            SCENES[self.scene],
            "reglages-notifications" | "reglages-concentration"
        ) {
            use crate::notifications::{Authorization, Delivery};
            let app = |id: &str, name: &str, icon: &str| crate::launch::AppInfo {
                generic_name: None,
                keywords: Vec::new(),
                program: None,
                id: id.into(),
                name: name.into(),
                icon: Some(icon.into()),
                wm_class: None,
                mime_types: Vec::new(),
                categories: Vec::new(),
                available: true,
            };
            self.app.apps = Arc::new(vec![
                app("firefox", "Firefox", "firefox"),
                app("thunderbird", "Thunderbird", "thunderbird"),
                app("signal", "Signal", "signal"),
            ]);
            self.app.toasts.history = [
                (
                    1,
                    "Firefox",
                    "Téléchargement terminé",
                    "rustbook.pdf — 4,2 Mo",
                ),
                (
                    2,
                    "Thunderbird",
                    "Nouveau message",
                    "Anna : on se voit à 19 h ?",
                ),
                (3, "Signal", "Nouveau message", "Marc a rejoint le groupe"),
            ]
            .into_iter()
            .map(|(id, app, title, body)| {
                crate::notifications::build(
                    id,
                    app,
                    "",
                    crate::i18n::tr(title),
                    crate::i18n::tr(body),
                    &[],
                    &Default::default(),
                    -1,
                )
            })
            .collect();
            let granted = |delivery| Authorization {
                granted: true,
                delivery,
            };
            if let Some(p) = self.app.panel.as_mut() {
                p.notifications = super::plugins::notifications::State {
                    apps: vec![
                        ("Firefox".into(), granted(Delivery::Banner)),
                        ("Thunderbird".into(), granted(Delivery::Alert)),
                        ("Signal".into(), granted(Delivery::Silent)),
                        (
                            "org.example.Minuteur".into(),
                            Authorization {
                                granted: false,
                                delivery: Delivery::default(),
                            },
                        ),
                    ],
                    loaded: true,
                    confirm_clear: false,
                };
            }
            // La cloche de repli : un dessin de hyprdesk, posé tout de suite.
            let _ = self.app.want_icon(crate::ui::toasts::ICON);
            let gen_ = self.app.icons_gen;
            for icon in ["firefox", "thunderbird", "signal"] {
                if !self.app.named_icons.contains_key(icon) {
                    let path = launch::lookup_icon(icon, None, 32)
                        .or_else(|| launch::lookup_icon(icon, Some("Adwaita"), 32));
                    let _ = self
                        .app
                        .update_inner(Msg::IconResolved(gen_, icon.into(), path));
                }
            }
        }
        // Concentration (MLG-479) : Travail en service jusqu'à 18:00,
        // programmé en semaine, Thunderbird autorisé ; une présentation
        // demande le silence.
        if SCENES[self.scene] == "reglages-concentration"
            && let Some(p) = self.app.panel.as_mut()
        {
            use crate::focus::{Modes, WEEKDAYS};
            let mut modes = Modes::default();
            if let Some(m) = modes.get_mut("travail") {
                m.allowed = vec!["Thunderbird".into()];
                m.schedule.on = true;
                m.schedule.start = 9 * 60;
                m.schedule.end = 18 * 60;
                m.schedule.days = WEEKDAYS;
            }
            if let Some(m) = modes.get_mut("nuit") {
                m.schedule.on = true;
            }
            modes.share = Some(crate::focus::DND.into());
            p.focus = super::plugins::focus::State {
                modes,
                apps: vec!["Firefox".into(), "Thunderbird".into(), "Signal".into()],
                passage: crate::notifications::Passage::default().set("Signal", true),
                installed: Vec::new(),
                loaded: true,
                editing: Some("travail".into()),
                confirm_delete: false,
            };
            self.app.toasts.dnd = true;
            self.app.toasts.dnd_mode = Some("travail".into());
            self.app.toasts.dnd_label = Some(crate::i18n::tr("Travail").to_string());
            self.app.toasts.dnd_until = chrono::Local::now()
                .date_naive()
                .and_hms_opt(18, 0, 0)
                .and_then(|t| t.and_local_timezone(chrono::Local).single())
                .map(|t| t.timestamp());
            self.app.toasts.inhibitors = vec![(
                "org.kde.okular".into(),
                crate::i18n::tr("Présentation en cours").to_string(),
            )];
        }
        // Temps d'écran (MLG-482) : une journée d'exemple et la semaine.
        if SCENES[self.scene] == "reglages-temps-ecran"
            && let Some(p) = self.app.panel.as_mut()
        {
            let today = chrono::Local::now().date_naive();
            let mut day = crate::screentime::Day::default();
            for (h, app, secs) in [
                (8, "org.mozilla.firefox", 1500),
                (9, "kitty", 3000),
                (9, "org.mozilla.firefox", 420),
                (10, "code", 3300),
                (11, "code", 2400),
                (11, "org.mozilla.thunderbird", 600),
                (13, "org.mozilla.firefox", 1800),
                (14, "code", 3200),
                (15, "kitty", 1500),
                (15, "signal", 300),
                (16, "code", 2100),
                (17, "org.mozilla.firefox", 900),
                (17, "", 240),
            ] {
                day.add(h, app, secs);
            }
            self.app.screentime.resume(today, day);
            self.app.screentime.recording = true;
            self.app.screentime.prefs = crate::screentime::Prefs {
                pause: 45,
                limit: 480,
            };
            let names = [
                ("org.mozilla.firefox", "Firefox", "firefox"),
                ("kitty", "kitty", "kitty"),
                ("code", "Visual Studio Code", "vscode"),
                ("org.mozilla.thunderbird", "Thunderbird", "thunderbird"),
                ("signal", "Signal", "signal-desktop"),
            ]
            .into_iter()
            .map(|(c, n, i)| (c.to_string(), (n.to_string(), Some(i.to_string()))))
            .chain(std::iter::once((
                String::new(),
                (crate::i18n::tr("Bureau").to_string(), None),
            )))
            .collect();
            p.screentime = super::plugins::screentime::State {
                loaded: true,
                past: (1..7)
                    .rev()
                    .map(|i| {
                        (
                            today - chrono::Duration::days(i),
                            [21600u64, 25200, 18000, 0, 27000, 9000][i as usize - 1],
                        )
                    })
                    .collect(),
                names,
                no_gsettings: false,
                confirm_clear: false,
            };
        }
        // Accessibilité (MLG-483) : Orca installé et en marche.
        if SCENES[self.scene] == "reglages-accessibilite"
            && let Some(p) = self.app.panel.as_mut()
        {
            Arc::make_mut(&mut self.app.cfg).general.screen_reader = true;
            p.accessibility.status = Some(crate::a11y::desktop::Status {
                orca: true,
                running: true,
                announced: Some(true),
                toolkits: Some(true),
            });
        }
        // Confidentialité et sécurité (MLG-484) : des permissions, la
        // localisation coupée, un disque chiffré sans pare-feu.
        // Capture de l'écran contrôlée (MLG-485) : allumé pour la prochaine
        // session, les règles conseillées et un programme refusé.
        if SCENES[self.scene] == "reglages-confidentialite-capture" {
            let h = &mut Arc::make_mut(&mut self.app.cfg).general.hypr;
            h.options.insert(
                "ecosystem.enforce_permissions".into(),
                crate::tiling::OptValue::Bool(true),
            );
            h.permissions = crate::hyprset::PERMISSION_PRESETS
                .iter()
                .map(|(t, k, m)| crate::hyprset::Permission {
                    target: (*t).into(),
                    kind: (*k).into(),
                    mode: (*m).into(),
                })
                .collect();
            h.permissions.push(crate::hyprset::Permission {
                target: "/usr/bin/obs".into(),
                kind: "screencopy".into(),
                mode: "deny".into(),
            });
        }
        if matches!(
            SCENES[self.scene],
            "reglages-confidentialite" | "reglages-confidentialite-capture"
        ) && let Some(p) = self.app.panel.as_mut()
        {
            use crate::fdo_services::Holder;
            use crate::permission_store::Permission;
            use crate::privacy::{Check, History, Security};
            let perm = |table: &str, id: &str, app: &str, v: &str| Permission {
                table: table.into(),
                id: id.into(),
                app: app.into(),
                valeurs: vec![v.into()],
            };
            p.privacy = super::plugins::privacy::State {
                loaded: true,
                perms: Some(Ok(vec![
                    perm("devices", "camera", "org.mozilla.firefox", "yes"),
                    perm("devices", "camera", "com.discordapp.Discord", "no"),
                    perm("devices", "microphone", "org.mozilla.firefox", "yes"),
                    perm("screenshot", "screenshot", "com.obsproject.Studio", "yes"),
                    perm("background", "background", "org.signal.Signal", "yes"),
                ])),
                locks: vec![
                    ("camera", Some(true)),
                    ("microphone", Some(true)),
                    ("location", Some(false)),
                ],
                history: History {
                    remember_recent: Some(true),
                    recent_max_age: Some(30),
                    recent_count: 214,
                    trash_auto: Some(true),
                    trash_age: Some(30),
                    trash_items: 12,
                    trash_bytes: 48_300_000,
                },
                security: Some(Security {
                    disk: Check::On("dm-crypt".into()),
                    firewall: Check::Off,
                    secure_boot: Check::On("UEFI".into()),
                }),
                polkit: Some(Holder::Hyprdesk("hyprdesk-polkit".into())),
                secrets: Some(Holder::Other("gnome-keyring-d".into())),
                confirm_clear: false,
                in_use: Some(crate::media_use::InUse {
                    camera: vec![crate::media_use::User {
                        pid: Some(4242),
                        program: "brave".into(),
                        label: Some("Brave".into()),
                        icon: None,
                    }],
                    microphone: vec![crate::media_use::User {
                        pid: Some(4242),
                        program: "brave".into(),
                        label: Some("Brave".into()),
                        icon: None,
                    }],
                    screen: Vec::new(),
                }),
                capture_live: Some(false),
            };
        }
        // Utilisateurs et groupes : trois comptes, le premier ouvert.
        if SCENES[self.scene] == "reglages-utilisateurs"
            && let Some(p) = self.app.panel.as_mut()
        {
            use crate::users::{Etat, Groupe, Source, Utilisateur};
            let u = |uid: u32, id: &str, nom: &str, admin: bool| Utilisateur {
                uid,
                identifiant: id.into(),
                nom: nom.into(),
                admin,
                dossier: format!("/home/{id}").into(),
                shell: "/bin/bash".into(),
                chemin: Some(format!("/org/freedesktop/Accounts/User{uid}")),
                ..Default::default()
            };
            let g = |nom: &str, gid: u32, m: &[&str]| Groupe {
                nom: nom.into(),
                gid,
                membres: m.iter().map(|s| s.to_string()).collect(),
                système: gid < 1000,
            };
            let mut moi = u(1000, "camille", "Camille Martin", true);
            moi.courant = true;
            moi.connecté = true;
            moi.dernière_connexion = Some(1_796_100_000);
            moi.groupes = vec!["wheel".into(), "famille".into(), "lp".into()];
            let mut sam = u(1001, "sam", "Sam Martin", false);
            sam.groupes = vec!["famille".into()];
            sam.dernière_connexion = Some(1_795_900_000);
            let mut invité = u(1002, "atelier", "", false);
            invité.verrouillé = true;
            p.users = super::plugins::users::State {
                loaded: true,
                etat: Etat {
                    source: Source::AccountsService,
                    utilisateurs: vec![moi, sam, invité],
                    groupes: vec![
                        g("famille", 1003, &["camille", "sam"]),
                        g("wheel", 998, &["camille"]),
                        g("lp", 991, &["camille"]),
                        g("uucp", 986, &[]),
                        g("docker", 970, &[]),
                    ],
                    groupe_admin: Some("wheel".into()),
                    connexion_auto: Vec::new(),
                },
                selected: Some(1000),
                name: "Camille Martin".into(),
                ..Default::default()
            };
        }
        // Comptes Internet : Mindlog.ID connecté, ou rien sur ce poste.
        if matches!(
            SCENES[self.scene],
            "reglages-comptes-internet" | "reglages-comptes-internet-connexion"
        ) && let Some(p) = self.app.panel.as_mut()
        {
            use crate::mindlog_id::{Compte, Etat};
            let etat = if SCENES[self.scene] == "reglages-comptes-internet" {
                Etat::Connecté(Compte {
                    émetteur: crate::mindlog_id::ÉMETTEUR.into(),
                    client_id: "mc_exemple".into(),
                    client_servi: true,
                    sub: "42".into(),
                    handle: "camille".into(),
                    email: Some("camille@exemple.fr".into()),
                    email_vérifié: true,
                    scope: "openid mindlog:profile".into(),
                    connecté_le: 1_796_100_000,
                })
            } else {
                Etat::Déconnecté
            };
            p.accounts = super::plugins::accounts::State {
                loaded: true,
                etat,
                keyring: true,
                curl: true,
                ..Default::default()
            };
        }
        // Imprimantes et scanners : la HP du bureau et ses cartouches.
        if SCENES[self.scene] == "reglages-imprimantes"
            && let Some(p) = self.app.panel.as_mut()
        {
            use crate::cups::{Cups, Encre, Travail, État};
            use crate::printers::{Etat, Scanner, Scanners, Trouvée};
            let attrs = |info: &str, modèle: &str| {
                let mut a = std::collections::HashMap::new();
                for (k, g, v) in [
                    ("printer-info", "textWithoutLanguage", info),
                    ("printer-make-and-model", "textWithoutLanguage", modèle),
                    ("printer-state", "enum", "idle"),
                    ("media-supported", "1setOf keyword", "iso_a4_210x297mm"),
                ] {
                    a.insert(k.to_string(), (g.to_string(), v.to_string()));
                }
                a
            };
            let mut hp =
                crate::cups::lire_imprimante("HP-Tango", &attrs("HP Tango", "HP Tango, hpcups"));
            hp.lieu = "Bureau".into();
            hp.adresse = "hp:/net/Tango?ip=192.168.1.125".into();
            hp.encres = vec![
                Encre {
                    nom: "Noir".into(),
                    niveau: Some(62),
                    couleur: Some("#000000".into()),
                },
                Encre {
                    nom: "Trois couleurs".into(),
                    niveau: Some(18),
                    couleur: Some("#00A0E0".into()),
                },
            ];
            let mut salon = crate::cups::lire_imprimante(
                "Brother_HL_L2350",
                &attrs("Brother HL-L2350DW", "Brother HL-L2350DW"),
            );
            salon.adresse = "dnssd://Brother%20HL-L2350DW._ipp._tcp.local/".into();
            p.printers = super::plugins::printers::State {
                loaded: true,
                etat: Some(Etat {
                    cups: Cups {
                        état: État::Prêt,
                        imprimantes: vec![hp, salon],
                        défaut: Some("HP-Tango".into()),
                    },
                    permanentes: vec!["HP-Tango".into()],
                    travaux: vec![Travail {
                        id: "HP-Tango-42".into(),
                        file: "HP-Tango".into(),
                        propriétaire: "camille".into(),
                        octets: 248_000,
                        date: "Tue 01 Dec 2026 10:12:03 AM CET".into(),
                    }],
                    avahi: Some(true),
                    ippfind: true,
                    scanners: Scanners::Inconnu,
                }),
                scanners: Scanners::Liste(vec![Scanner {
                    id: "airscan:e0:HP Tango".into(),
                    description: "eSCL HP Tango ip=192.168.1.125".into(),
                }]),
                found: Some(Ok(vec![Trouvée {
                    uri: "ipps://Canon-TS5350.local:443/ipp/print".into(),
                    nom: "Canon TS5350i series".into(),
                    modèle: "Canon TS5350i series".into(),
                }])),
                ..Default::default()
            };
        }
        // Réseau et Bluetooth : états d'exemple.
        if SCENES[self.scene] == "reseau"
            && let Some(p) = self.app.panel.as_mut()
        {
            use super::plugins::network::{Conn, Net, State};
            let c = |name: &str, kind: &str, active: bool| Conn {
                name: name.into(),
                kind: kind.into(),
                active,
            };
            let n = |ssid: &str, signal: u8, secure: bool, in_use: bool| Net {
                ssid: ssid.into(),
                signal,
                secure,
                in_use,
            };
            p.network = State {
                wifi: true,
                airplane: false,
                conns: vec![
                    c("Maison", "802-11-wireless", true),
                    c("Bureau VPN", "vpn", false),
                    c("Filaire", "802-3-ethernet", false),
                ],
                nets: vec![
                    n("Maison", 82, true, true),
                    n("Gare-Libre", 61, false, false),
                    n("Voisin 5G", 44, true, false),
                ],
                loaded: true,
                confirm: Some("Filaire".into()),
                error: None,
            };
        }
        if SCENES[self.scene] == "bluetooth"
            && let Some(p) = self.app.panel.as_mut()
        {
            use super::plugins::bluetooth::{Device, State};
            let d = |mac: &str, name: &str, connected: bool, battery: Option<u8>| Device {
                mac: mac.into(),
                name: name.into(),
                connected,
                battery,
            };
            p.bluetooth = State {
                powered: Some(true),
                paired: vec![
                    d("AA:00:00:00:00:01", "MX Vertical", true, Some(85)),
                    d("AA:00:00:00:00:02", "Air75", false, None),
                ],
                nearby: vec![d("AA:00:00:00:00:03", "JBL Flip 5", false, None)],
                loaded: true,
                ..Default::default()
            };
        }
        // Menu contextuel d'une icône (fichier du Bureau), corbeille à confirmer.
        if SCENES[self.scene] == "proprietes" {
            // Propriétés d'un vrai fichier (le binaire lui-même).
            let exe = std::env::current_exe().unwrap_or_else(|_| "/etc/hostname".into());
            let mut m = super::context::IconMenu::new(
                super::context::MenuTarget::Icon,
                iced::window::Id::unique(),
            );
            m.icon = 1;
            m.path = Some(exe.clone());
            m.props = Some(super::context::path_properties(&exe));
            self.app.icon_menu = Some(m);
        } else if SCENES[self.scene] == "menu-icone" {
            let mut m = super::context::IconMenu::new(
                super::context::MenuTarget::Icon,
                iced::window::Id::unique(),
            );
            m.icon = 1;
            m.path = Some("/home/u/Bureau/Rapport.pdf".into());
            m.confirm = true;
            m.hover = Some(3);
            self.app.icon_menu = Some(m);
        } else if SCENES[self.scene] == "menu-dock" {
            // Menu d'une application du dock (MLG-307) : ses fenêtres, ses
            // actions `.desktop`, l'épingler, la fermer.
            // Dock en bas dans l'aperçu : la carte s'ouvre vers le haut et ses
            // groupes s'inversent (HIG MENU-09).
            let mut m = Self::menu_dock_app();
            m.upward = true;
            let launch = crate::i18n::tr("Nouvelle fenêtre").to_string();
            m.hover = self
                .app
                .icon_menu_lines(&m)
                .iter()
                .position(|l| matches!(l, super::menu::Line::Item(i) if i.label == launch));
            self.app.icon_menu = Some(m);
        } else if SCENES[self.scene] == "menu-dock-long" {
            // Le même menu, plus haut que l'écran (HIG MENU-02) : la carte est
            // plafonnée à l'écran et ses lignes défilent à l'intérieur.
            let monitor = self.app.monitors[0].name.clone();
            self.app.clients = (1..=60)
                .map(|k| crate::hypr::Client {
                    address: format!("0x{k:x}"),
                    class: "firefox".into(),
                    title: format!("Fenêtre {k}"),
                    workspace: "1".into(),
                    monitor: monitor.clone(),
                })
                .collect();
            let mut m = Self::menu_dock_app();
            m.monitor = monitor;
            let full = self.app.icon_menu_height(&m) + 2.0 * super::context::SHADOW;
            let screen = self.app.monitors[0].height as f32;
            m.cap(full, Some(screen));
            self.app.icon_menu = Some(m);
        } else if SCENES[self.scene] == "menu-edition" {
            // Menu d'édition d'un champ (MLG-309), sélection faite.
            let mut m = super::context::IconMenu::new(
                super::context::MenuTarget::Edit(super::context::EditRef {
                    surface: iced::window::Id::unique(),
                    can_copy: true,
                    editable: true,
                    can_paste: true,
                }),
                iced::window::Id::unique(),
            );
            m.hover = Some(1);
            self.app.icon_menu = Some(m);
        } else {
            self.app.icon_menu = None;
        }
        // Icônes des menus, résolues tout de suite (pas de tâche dans l'aperçu).
        if let Some(m) = &self.app.icon_menu {
            for name in super::menu::icons(&self.app.icon_menu_lines(m)) {
                if !self.app.named_icons.contains_key(&name) {
                    let path = launch::lookup_icon(&name, None, 32)
                        .or_else(|| launch::lookup_icon(&name, Some("Adwaita"), 32));
                    let gen_ = self.app.icons_gen;
                    let _ = self.app.update_inner(Msg::IconResolved(gen_, name, path));
                }
            }
        }
        // Sélecteur de fenêtres (Alt+Tab), la deuxième choisie.
        if SCENES[self.scene] == "fenetres" {
            let w = |a: &str, class: &str, title: &str, ws: &str| crate::switcher::Win {
                address: a.into(),
                class: class.into(),
                title: title.into(),
                workspace: ws.into(),
                focus: 0,
                stashed: ws == crate::hypr::STASH,
                minimized: false,
            };
            self.app.switcher = Some(super::switcher::Switcher {
                win: iced::window::Id::unique(),
                wins: vec![
                    w("0x1", "kitty", "~/projets/hyprdesk — cargo test", "1"),
                    w(
                        "0x2",
                        "firefox",
                        "Plane — MLG-22 Fenêtres",
                        crate::hypr::STASH,
                    ),
                    w("0x3", "org.gnome.Nautilus", "Téléchargements", "2"),
                    w(
                        "0x4",
                        "libreoffice-writer",
                        "Rapport.odt — LibreOffice Writer",
                        "3",
                    ),
                ],
                selected: 1,
                loading: false,
                back: false,
            });
        } else {
            self.app.switcher = None;
        }
        if SCENES[self.scene] == "tour"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.tour = Some(2);
        }
        // Layouts : raccourcis d'un hyprland.lua d'exemple (l'aperçu ne lit aucun fichier).
        if SCENES[self.scene] == "layouts"
            && let Some(p) = self.app.panel.as_mut()
        {
            p.layouts.binds = crate::tiling::parse_binds(
                "local mainMod = \"SUPER\"\n\
                 hl.bind(mainMod .. \" + h\", hl.dsp.focus({ direction = \"left\" }))\n\
                 hl.bind(mainMod .. \" + l\", hl.dsp.focus({ direction = \"right\" }))\n\
                 hl.bind(mainMod .. \" + SHIFT + left\", hl.dsp.window.move({ direction = \"left\" }))\n\
                 hl.bind(mainMod .. \" + SHIFT + right\", hl.dsp.window.move({ direction = \"right\" }))\n\
                 hl.bind(mainMod .. \" + F\", hl.dsp.window.fullscreen())\n\
                 hl.bind(mainMod .. \" + S\", hl.dsp.layout(\"togglesplit\"))\n\
                 hl.bind(\"SUPER + ALT + F\", hl.dsp.exec_cmd(\"firefox\"))\n",
            );
        }
        if SCENES[self.scene] == "chat" || SCENES[self.scene].starts_with("chat-") {
            self.app.chat_demo(self.desktop);
            if let Some(chat) = self.app.chat.as_mut() {
                let c = chat.cur_mut();
                match SCENES[self.scene] {
                    "chat-welcome" => {
                        c.entries.clear();
                        c.input.clear();
                        c.busy = false;
                        c.thinking = false;
                    }
                    "chat-writing" => {
                        c.entries.truncate(4);
                        c.thinking = false;
                        let raw = crate::i18n::tr("Je prépare un bureau plus aéré, avec des marges et des couleurs qui vous ressemblent.").to_string();
                        c.entries.push(chat::Entry::Assistant {
                            md: iced::widget::markdown::Content::parse(&raw),
                            raw,
                        });
                    }
                    "chat-waiting" => {
                        c.busy = false;
                        c.thinking = false;
                    }
                    "chat-offline" => {
                        c.busy = false;
                        c.thinking = false;
                        c.ready = false;
                        c.ended = Some(
                            crate::i18n::tr("La connexion avec LYRA a été interrompue.").into(),
                        );
                    }
                    _ => {}
                }
            }
            if SCENES[self.scene] == "chat-still" {
                Arc::make_mut(&mut self.app.cfg).general.transition = Transition::None;
            }
        }
        if self.scene == 8 {
            let _ = self
                .app
                .open_popover(self.bar, "calendar".into(), popover::Kind::Calendar);
        }
        if self.scene == 7 {
            let _ = self
                .app
                .open_popover(self.bar, "volume".into(), popover::Kind::Volume);
        }
        // Module Luminosité : un portable (écran, clavier) et un écran externe.
        if SCENES[self.scene] == "luminosite" {
            use crate::brightness::{Device, Display};
            self.app.light = crate::ui::plugins::bar::surface::Light {
                screen: Some(Device {
                    subsystem: "backlight",
                    name: "intel_backlight".into(),
                    current: 720,
                    max: 1200,
                }),
                kbd: Some(Device {
                    subsystem: "leds",
                    name: "kbd_backlight".into(),
                    current: 1,
                    max: 3,
                }),
                displays: vec![Display {
                    connector: "DP-1".into(),
                    bus: 12,
                    current: 40,
                    max: 100,
                }],
            };
            let _ = self
                .app
                .open_popover(self.bar, "brightness".into(), popover::Kind::Brightness);
        }
        if SCENES[self.scene] == "controls-desktop" {
            let controls = Arc::make_mut(&mut self.app.cfg)
                .widgets
                .iter_mut()
                .find(|w| w.id == "barcontrols")
                .unwrap();
            controls.in_bar = false;
            controls.anchor = Anchor::TopRight;
            controls.y = 40.0;
            self.app.light.screen = Some(crate::brightness::Device {
                subsystem: "backlight",
                name: "preview".into(),
                current: 72,
                max: 100,
            });
        }
        if SCENES[self.scene].starts_with("bar-") {
            // Une scène isolée et une capture après le parcours complet doivent
            // partir du même bureau, indépendamment des scènes noir/blanc ou masqué.
            self.app.visible = true;
            self.app.raised.insert(self.desktop);
            self.app.fade = None;
            let general = &mut Arc::make_mut(&mut self.app.cfg).general;
            general.background = config::General::default().background;
            general.theme.effects.remove(&config::Place::Launcher);
            Arc::make_mut(&mut self.app.cfg).general.transition =
                if SCENES[self.scene] == "bar-still" {
                    Transition::None
                } else {
                    Transition::Fade
                };
            self.app.light.screen = Some(crate::brightness::Device {
                subsystem: "backlight",
                name: "preview".into(),
                current: 72,
                max: 100,
            });
            if SCENES[self.scene] == "bar-bottom" {
                self.app.bar_surfaces.get_mut(&self.bar).unwrap().position = BarPosition::Bottom;
                self.app.monitors[0].reserved = (0.0, 0.0, 0.0, 44.0);
            }
            if SCENES[self.scene].starts_with("bar-graphite-") {
                // La composition du préréglage : le titre de l'application au
                // premier plan à gauche, les espaces centrés, et à droite les
                // indicateurs du quotidien, l'horloge courte et le seul
                // panneau de réglages rapides.
                let cfg = Arc::make_mut(&mut self.app.cfg);
                for (id, type_id, icon) in [
                    (
                        "preview-module-network",
                        "network",
                        "network-wireless-signal-excellent-symbolic",
                    ),
                    (
                        "preview-module-battery",
                        "battery",
                        "battery-level-good-symbolic",
                    ),
                ] {
                    let mut w = widget(
                        id,
                        WidgetKind::Lua {
                            func: 0,
                            click: None,
                            scroll: None,
                            menu: None,
                            toggle: None,
                        },
                        Anchor::TopRight,
                    );
                    w.type_id = type_id.into();
                    w.in_bar = true;
                    self.app.values.insert(
                        id.to_string(),
                        widgets::Value::Rich(config::Rendered {
                            icon: Some(icon.into()),
                            ..Default::default()
                        }),
                    );
                    cfg.widgets.push(w);
                }
                let bar = cfg.bar.as_mut().unwrap();
                bar.style = config::BarStyle::Graphite;
                if let Some(w) = cfg.widgets.iter_mut().find(|w| w.id == "barclock") {
                    w.kind = WidgetKind::Clock {
                        format: "%H:%M".into(),
                    };
                }
                let mut launcher = widget("barlauncher", WidgetKind::Launcher, Anchor::Bottom);
                launcher.type_id = "launcher".into();
                launcher.in_bar = true;
                cfg.widgets.retain(|w| w.id != "barlauncher");
                cfg.widgets.push(launcher);
                bar.zones = [
                    vec![],
                    vec![BarItem::Widget("barlauncher".into())],
                    vec![
                        BarItem::Widget("preview-module-network".into()),
                        BarItem::Volume,
                        BarItem::Widget("preview-module-battery".into()),
                        BarItem::Widget("barclock".into()),
                    ],
                ];
                bar.position = BarPosition::Bottom;
                bar.height = 48;
                bar.margin = 0;
                let surface = self.app.bar_surfaces.get_mut(&self.bar).unwrap();
                surface.position = BarPosition::Bottom;
                surface.height = 48;
                surface.margin = 0;
                self.app.monitors[0].reserved = (0.0, 0.0, 0.0, 48.0);
            }

            if SCENES[self.scene].starts_with("bar-island-") {
                // Capsule de référence : vide au repos, commandes révélées.
                let cfg = Arc::make_mut(&mut self.app.cfg);
                let bar = cfg.bar.as_mut().unwrap();
                bar.style = config::BarStyle::Island;
                bar.height = 36;
                bar.margin = 8;
                bar.position = if SCENES[self.scene] == "bar-island-bottom" {
                    BarPosition::Bottom
                } else {
                    BarPosition::Top
                };
                let surface = self.app.bar_surfaces.get_mut(&self.bar).unwrap();
                surface.position = bar.position;
                surface.height = 36;
                surface.margin = 8;
                self.app.monitors[0].reserved = (0.0, 44.0, 0.0, 0.0);
                // L'ovale des non-lues (HIG SYS-02) se pose sur l'horloge :
                // la pilule la montre, commandes révélées.
                if !matches!(
                    SCENES[self.scene],
                    "bar-island-idle"
                        | "bar-island-notif"
                        | "bar-island-activity"
                        | "bar-island-bottom"
                ) {
                    self.app.bar_preview = Some((6, false));
                }
                if SCENES[self.scene] == "bar-island-bottom" {
                    self.app.monitors[0].reserved = (0.0, 0.0, 0.0, 44.0);
                }
                if SCENES[self.scene] == "bar-island-still" {
                    Arc::make_mut(&mut self.app.cfg).general.transition = config::Transition::None;
                }
                if SCENES[self.scene] == "bar-island-urgent" {
                    self.app.clients.push(Client {
                        address: "preview-urgent".into(),
                        class: "firefox".into(),
                        title: crate::i18n::tr("Mindlog · Notes du jour").into(),
                        workspace: "2".into(),
                        monitor: crate::i18n::tr("APERÇU").into(),
                    });
                    self.app.urgent.insert("preview-urgent".into());
                }
                if matches!(
                    SCENES[self.scene],
                    "bar-island-notif" | "bar-island-activity"
                ) {
                    // Prise de main : une bulle vivante remplace l'heure de
                    // la pilule centrale. Sa vue étendue (HIG SYS-13) montre
                    // un corps et des actions.
                    let activity = SCENES[self.scene] == "bar-island-activity";
                    let _ = self.app.want_icon("firefox");
                    self.app.toasts.list = vec![super::toasts::Toast {
                        n: crate::notifications::build(
                            1,
                            "Firefox",
                            "firefox",
                            "Téléchargement terminé",
                            if activity {
                                "rapport-annuel.pdf (2,4 Mo) est dans le dossier Téléchargements."
                            } else {
                                "rapport-annuel.pdf (2,4 Mo)"
                            },
                            &if activity {
                                [
                                    "default",
                                    "Ouvrir",
                                    "show",
                                    "Afficher le dossier",
                                    "share",
                                    "Partager",
                                ]
                                .map(String::from)
                                .to_vec()
                            } else {
                                vec![]
                            },
                            &Default::default(),
                            -1,
                        ),
                        since: std::time::Instant::now(),
                        request: None,
                        alert: false,
                        summary: false,
                    }];
                }
            }

            if SCENES[self.scene].starts_with("bar-convex-") {
                // Lame à niches : bord à bord en haut, 48 d'air (44 de
                // silhouette + 4 sous la lame).
                let cfg = Arc::make_mut(&mut self.app.cfg);
                cfg.bar.as_mut().unwrap().style = config::BarStyle::Convexe;
                cfg.bar.as_mut().unwrap().height = 48;
                cfg.bar.as_mut().unwrap().margin = 0;
                if SCENES[self.scene] == "bar-convex-bottom" {
                    cfg.bar.as_mut().unwrap().position = BarPosition::Bottom;
                }
                if SCENES[self.scene] == "bar-convex-still" {
                    cfg.general.transition = config::Transition::None;
                }

                let surface = self.app.bar_surfaces.get_mut(&self.bar).unwrap();
                surface.position = BarPosition::Top;
                surface.height = 48;
                surface.margin = 0;
                self.app.monitors[0].reserved = (0.0, 48.0, 0.0, 0.0);
                if SCENES[self.scene] == "bar-convex-urgent" {
                    self.app.clients.push(Client {
                        address: "preview-urgent".into(),
                        class: "firefox".into(),
                        title: crate::i18n::tr("Mindlog · Notes du jour").into(),
                        workspace: "2".into(),
                        monitor: crate::i18n::tr("APERÇU").into(),
                    });
                    self.app.urgent.insert("preview-urgent".into());
                }
            }

            if SCENES[self.scene] == "bar-convex-bottom" {
                self.app.bar_surfaces.get_mut(&self.bar).unwrap().position = BarPosition::Bottom;
                self.app.monitors[0].reserved = (0.0, 0.0, 0.0, 48.0);
            }
            if matches!(
                SCENES[self.scene],
                "bar-convex-controls" | "bar-convex-opening" | "bar-convex-still"
            ) {
                self.app.bar_anchors.insert(
                    (self.bar, "barcontrols".into()),
                    iced::Rectangle::new(
                        iced::Point::new(self.size.width - 40.0, 0.0),
                        Size::new(32.0, 48.0),
                    ),
                );
                let _ = self.app.open_popover(
                    self.bar,
                    "barcontrols".into(),
                    popover::Kind::Widget("barcontrols".into()),
                );
            }
            if SCENES[self.scene] == "bar-convex-calendar" {
                let _ = self
                    .app
                    .open_popover(self.bar, "barclock".into(), popover::Kind::Calendar);
            }
            if SCENES[self.scene] == "bar-convex-sides" {
                let m = self.app.monitors[0].name.clone();
                let _ = self
                    .app
                    .convex_hover(m.clone(), super::convex::Part::Left, true);
                let _ = self.app.convex_hover(m, super::convex::Part::Right, true);
            }
            if SCENES[self.scene] == "bar-convex-dock-shown" {
                let _ = self.app.convex_hover(
                    self.app.monitors[0].name.clone(),
                    super::convex::Part::Dock,
                    true,
                );
            }
            if SCENES[self.scene] == "bar-convex-notification" {
                let n = crate::notifications::build(
                    42,
                    "Hyprdesk",
                    "",
                    "Téléchargement terminé",
                    "Votre fichier est prêt.",
                    &[],
                    &Default::default(),
                    -1,
                );
                let _ = self.app.toasts_update(super::toasts::TMsg::Event(
                    crate::notifications::Event::Shown(n),
                ));
            }
            if SCENES[self.scene] == "bar-convex-launcher" {
                self.app.search = None;
                let _ = self.app.toggle_search();
                if let Some(s) = self.app.search.as_mut() {
                    s.visibility = Some(Fade {
                        from: 1.0,
                        to: 1.0,
                        start: Instant::now(),
                        dur: Duration::ZERO,
                    });
                }
            }
            if SCENES[self.scene] == "bar-convex-settings" {
                self.app.settings.bar =
                    Some(crate::settings::BarSettings::from_config(&self.app.cfg));
                self.app.panel = Some(Panel::new(self.desktop));
                let _ = self.app.panel_update(PanelMsg::Tab("bar"));
            }

            if SCENES[self.scene] == "bar-graphite-urgent" {
                // Une fenêtre marquée urgente sur un espace non actif : le
                // losange se pose à côté de son numéro.
                self.app.clients.push(Client {
                    address: "preview-urgent".into(),
                    class: "firefox".into(),
                    title: crate::i18n::tr("Mindlog · Notes du jour").into(),
                    workspace: "2".into(),
                    monitor: crate::i18n::tr("APERÇU").into(),
                });
                self.app.urgent.insert("preview-urgent".into());
            }
            if matches!(
                SCENES[self.scene],
                "bar-controls"
                    | "bar-menu-switch"
                    | "bar-menu-closing"
                    | "bar-bottom"
                    | "bar-still"
            ) {
                let _ = self.app.open_popover(
                    self.bar,
                    "barcontrols".into(),
                    popover::Kind::Widget("barcontrols".into()),
                );
                self.demo_controls();
            }
            // Menu « hyprdesk » ouvert (HIG MENU-01) : son rendu se vérifie sans
            // session. Les scènes d'aperçu n'exécutent pas les tâches : les
            // icônes du menu sont résolues tout de suite. L'ancre est
            // provisoire ; le rendu du titre pose la sienne.
            if SCENES[self.scene] == "bar-menu-shell" {
                // Une icône de fichier du bureau est sélectionnée : « Mettre à
                // la corbeille » y est active (HIG MENU-04).
                let file = crate::config::IconDef {
                    origin: Default::default(),
                    sel: Default::default(),
                    id: "apercu-notes".into(),
                    label: Some("notes.txt".into()),
                    kind: crate::config::IconKind::Path(std::path::PathBuf::from("/tmp/notes.txt")),
                    icon: None,
                    pos: None,
                };
                for entry in super::plugins::bar::menus::entries(Some(&file)) {
                    if let crate::config::MenuEntry::Item {
                        icon: Some(icon), ..
                    } = entry
                    {
                        let image = self.app.builtin_icon(&icon);
                        self.app.named_icons.insert(icon, image);
                    }
                }
                self.app.bar_anchors.insert(
                    (self.bar, "menus:hyprdesk".into()),
                    iced::Rectangle::new(iced::Point::new(8.0, 0.0), Size::new(76.0, 44.0)),
                );
                let _ = self.app.open_popover(
                    self.bar,
                    "menus:hyprdesk".into(),
                    popover::Kind::Menu {
                        entries: super::plugins::bar::menus::entries(Some(&file)),
                        source: popover::MenuSource::Shell,
                    },
                );
            }
            // Carte des espaces ouverte du titre « Espaces » (HIG MENU-19) : la
            // rangée « Organiser les fenêtres… » est celle du composant commun,
            // après un séparateur. Même idiome : icône résolue tout de suite,
            // ancre provisoire.
            if SCENES[self.scene] == "bar-menu-workspaces" {
                let image = self.app.builtin_icon("workspace-switcher");
                self.app
                    .named_icons
                    .insert("workspace-switcher".into(), image);
                self.app.bar_anchors.insert(
                    (self.bar, "menus:workspaces".into()),
                    iced::Rectangle::new(iced::Point::new(104.0, 0.0), Size::new(96.0, 44.0)),
                );
                let _ = self.app.open_popover(
                    self.bar,
                    "menus:workspaces".into(),
                    popover::Kind::Workspaces,
                );
            }
            // Menu « Fenêtre », « Déplacer vers l'espace » ouvert (HIG
            // MENU-03) : la colonne liste les autres espaces, à côté d'une
            // liste qui garde sa largeur et sa place. Même idiome : icône
            // résolue tout de suite, ancre provisoire.
            if SCENES[self.scene] == "bar-menu-window" {
                let image = self.app.builtin_icon(crate::ui::menu::CHEVRON);
                self.app
                    .named_icons
                    .insert(crate::ui::menu::CHEVRON.into(), image);
                self.app.bar_anchors.insert(
                    (self.bar, "menus:window".into()),
                    iced::Rectangle::new(iced::Point::new(104.0, 0.0), Size::new(96.0, 44.0)),
                );
                let window: serde_json::Value =
                    serde_json::from_str(r#"{"address":"0xabc","workspace":{"id":2,"name":"2"}}"#)
                        .unwrap();
                let spaces: Vec<crate::hypr::Workspace> = (1..=5)
                    .map(|i| crate::hypr::Workspace {
                        id: i,
                        name: i.to_string(),
                        monitor: crate::i18n::tr("APERÇU").into(),
                        windows: 1,
                        fullscreen: false,
                        layout: String::new(),
                        local: None,
                    })
                    .collect();
                if let Some((_, entries)) =
                    super::plugins::bar::window::entries(&window, &spaces, 2)
                {
                    let sub = entries
                        .iter()
                        .position(|e| matches!(e, crate::config::MenuEntry::Submenu { .. }));
                    let _ = self.app.open_popover(
                        self.bar,
                        "menus:window".into(),
                        popover::Kind::Menu {
                            entries,
                            source: popover::MenuSource::Window {
                                address: "0xabc".into(),
                            },
                        },
                    );
                    if let Some(p) = self.app.popover.as_mut()
                        && let Some(sub) = sub
                    {
                        p.sub = Some(sub);
                    }
                    let _ = self.app.refresh_popover_anchor();
                }
            }
            // Menu contextuel d'un module de barre (HIG ENT-07) : celui de
            // l'horloge, ancré au module comme la carte de son clic gauche.
            // Même idiome : icônes résolues tout de suite.
            if SCENES[self.scene] == "bar-menu-module" {
                let entries = super::plugins::bar::menus::module_entries(&self.app, "barclock");
                let gen_ = self.app.icons_gen;
                for e in &entries {
                    if let crate::config::MenuEntry::Item {
                        icon: Some(name), ..
                    } = e
                        && !self.app.named_icons.contains_key(name)
                    {
                        let path = launch::lookup_icon(name, None, 32)
                            .or_else(|| launch::lookup_icon(name, Some("Adwaita"), 32));
                        let _ = self
                            .app
                            .update_inner(Msg::IconResolved(gen_, name.clone(), path));
                    }
                }
                let _ = self.app.open_popover(
                    self.bar,
                    popover::menu_key("barclock"),
                    popover::Kind::Menu {
                        entries,
                        source: popover::MenuSource::Module,
                    },
                );
                let _ = self.app.refresh_popover_anchor();
            }
            // Menu du module « bureau » : modes et rangements, ceux en place
            // cochés. Ancré au module, comme son clic.
            if SCENES[self.scene] == "bar-menu-desktop" {
                let monitor = self.app.bar_surfaces[&self.bar].monitor.clone();
                // Comme sur Kinesis : l'écran a son univers.
                for m in &mut self.app.monitors {
                    m.universe = Some(crate::univers::Space {
                        shape: Some(crate::univers::Shape::Globe),
                        count: Some(6),
                    });
                }
                let entries = super::plugins::bar::menus::desktop_entries(&self.app, &monitor);
                let _ = self.app.open_popover(
                    self.bar,
                    "desktop".into(),
                    popover::Kind::Menu {
                        entries,
                        source: popover::MenuSource::Module,
                    },
                );
                let _ = self.app.refresh_popover_anchor();
            }
            // Menu « Aide » ouvert (HIG MENU-05) : le champ de recherche en
            // tête, l'aide du shell, « À propos de hyprdesk ». Même idiome :
            // icône résolue tout de suite, ancre provisoire (quatrième titre).
            if SCENES[self.scene] == "bar-menu-help" {
                let image = self.app.builtin_icon("help-about");
                self.app.named_icons.insert("help-about".into(), image);
                self.app.bar_anchors.insert(
                    (self.bar, "menus:help".into()),
                    iced::Rectangle::new(iced::Point::new(208.0, 0.0), Size::new(52.0, 44.0)),
                );
                let _ = self.app.open_popover(
                    self.bar,
                    "menus:help".into(),
                    popover::Kind::Menu {
                        entries: super::plugins::bar::menus::help_entries(),
                        source: popover::MenuSource::Shell,
                    },
                );
            }
            // Menu global (MLG-367) : l'application active exporte son menu ;
            // ses titres suivent le menu de l'application, « Fichier » est
            // ouvert (raccourcis à droite, une coche, une entrée grisée).
            // Même idiome : contenu posé tel que le client dbusmenu le rend,
            // ancre provisoire.
            if SCENES[self.scene] == "bar-menu-global" {
                if let Some(b) = Arc::make_mut(&mut self.app.cfg).bar.as_mut() {
                    b.global_menu = crate::config::GlobalMenu::On;
                }
                self.app.active_window = Some(("kate".into(), "notes.md — Kate".into()));
                self.app.global_registry = Some(Default::default());
                let top = |id: i32, label: &str| crate::globalmenu::TopMenu {
                    id,
                    label: crate::i18n::tr(label).into(),
                    enabled: true,
                };
                self.app.global_menu = Some(crate::globalmenu::Menu {
                    class: "kate".into(),
                    service: ":1.42".into(),
                    path: "/MenuBar/1".into(),
                    titles: vec![
                        top(1, "Fichier"),
                        top(2, "Édition"),
                        top(3, "Affichage"),
                        top(4, "Outils"),
                    ],
                });
                let item = |label: &str, detail: &str, checked, enabled, action| {
                    crate::config::MenuEntry::Item {
                        label: crate::i18n::tr(label).into(),
                        detail: (!detail.is_empty()).then(|| detail.to_string()),
                        icon: None,
                        checked,
                        enabled,
                        action: Some(action),
                        confirm: None,
                    }
                };
                let entries = vec![
                    item("Nouveau", "Ctrl+N", None, true, 10),
                    item("Ouvrir…", "Ctrl+O", None, true, 11),
                    item("Enregistrer", "Ctrl+S", None, false, 12),
                    crate::config::MenuEntry::Separator,
                    item("Barre d'état", "", Some(true), true, 13),
                    crate::config::MenuEntry::Separator,
                    item("Quitter", "Ctrl+Q", None, true, 14),
                ];
                self.app.bar_anchors.insert(
                    (self.bar, "menus:global:1".into()),
                    iced::Rectangle::new(iced::Point::new(96.0, 0.0), Size::new(64.0, 44.0)),
                );
                let _ = self.app.open_popover(
                    self.bar,
                    "menus:global:1".into(),
                    popover::Kind::Menu {
                        entries,
                        source: popover::MenuSource::Global {
                            service: ":1.42".into(),
                            path: "/MenuBar/1".into(),
                        },
                    },
                );
            }
            // Vue étendue d'une activité de la pilule Island (HIG SYS-13) :
            // le corps et les actions de la bulle vivante, puis la carte des
            // notifications et le calendrier en pied. Même idiome : l'icône
            // de l'application résolue tout de suite ; sans ancre relevée,
            // la carte se centre sous la pilule.
            if SCENES[self.scene] == "bar-island-activity" {
                let gen_ = self.app.icons_gen;
                if !self.app.named_icons.contains_key("firefox") {
                    let path = launch::lookup_icon("firefox", None, 32)
                        .or_else(|| launch::lookup_icon("firefox", Some("Adwaita"), 32));
                    let _ = self
                        .app
                        .update_inner(Msg::IconResolved(gen_, "firefox".into(), path));
                }
                let _ = self
                    .app
                    .open_popover(self.bar, "clock".into(), popover::Kind::Activity(1));
            }
            // Carte Notifications de la barre (HIG LAY-02) : l'historique est
            // groupé par application, une boîte par application. Même idiome :
            // icônes résolues tout de suite (pas de tâche dans l'aperçu). La
            // carte se passe d'ancre : elle se centre.
            if matches!(
                SCENES[self.scene],
                "bar-notifications" | "bar-menu-notification" | "bar-notifications-clavier"
            ) {
                let gen_ = self.app.icons_gen;
                for icon in ["firefox", "signal"] {
                    if !self.app.named_icons.contains_key(icon) {
                        let path = launch::lookup_icon(icon, None, 32)
                            .or_else(|| launch::lookup_icon(icon, Some("Adwaita"), 32));
                        let _ = self
                            .app
                            .update_inner(Msg::IconResolved(gen_, icon.into(), path));
                    }
                }
                self.app.toasts.history = [
                    (
                        1,
                        "Firefox",
                        "firefox",
                        "Téléchargement terminé",
                        "rustbook.pdf — 4,2 Mo",
                    ),
                    (
                        2,
                        "Signal",
                        "signal",
                        "Nouveau message",
                        "Anna : on se voit à 19 h ?",
                    ),
                    (
                        3,
                        "Firefox",
                        "firefox",
                        "Mise à jour disponible",
                        "Redémarrez pour installer la version 143.",
                    ),
                    (
                        4,
                        "Hyprdesk",
                        "",
                        "Capture enregistrée",
                        "Copiée dans le presse-papiers",
                    ),
                    (5, "Signal", "signal", "Marc a rejoint le groupe", ""),
                ]
                .into_iter()
                .map(|(id, app, icon, title, body)| {
                    crate::notifications::build(
                        id,
                        app,
                        icon,
                        crate::i18n::tr(title),
                        crate::i18n::tr(body),
                        &[],
                        &Default::default(),
                        -1,
                    )
                })
                .collect();
                let _ = self.app.open_popover(
                    self.bar,
                    "notifications".into(),
                    popover::Kind::Notifications,
                );
            }
            // Clic droit sur une carte du centre de notifications (HIG ENT-07) :
            // son menu court, « Ouvrir » quand la carte mène quelque part. Même
            // idiome : icônes résolues tout de suite.
            if SCENES[self.scene] == "bar-menu-notification" {
                let mut m = super::context::IconMenu::new(
                    super::context::MenuTarget::Notification(super::context::NotificationRef {
                        id: 2,
                        openable: true,
                    }),
                    Id::unique(),
                );
                m.hover = Some(0);
                for name in super::menu::icons(&self.app.icon_menu_lines(&m)) {
                    if !self.app.named_icons.contains_key(&name) {
                        let path = launch::lookup_icon(&name, None, 32)
                            .or_else(|| launch::lookup_icon(&name, Some("Adwaita"), 32));
                        let gen_ = self.app.icons_gen;
                        let _ = self.app.update_inner(Msg::IconResolved(gen_, name, path));
                    }
                }
                self.app.icon_menu = Some(m);
            }
            // Ovale des non-lues sur l'horloge (HIG SYS-02) : trois non lues,
            // aucune liste ouverte.
            if matches!(SCENES[self.scene], "bar-unread" | "bar-island-unread") {
                self.app.toasts.history = ["Firefox", "Signal", "Firefox"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, app)| {
                        crate::notifications::build(
                            i as u32 + 1,
                            app,
                            "",
                            "Nouveau message",
                            "",
                            &[],
                            &Default::default(),
                            -1,
                        )
                    })
                    .collect();
            }
            // Mise à jour en cours (MLG-161) : mode compact (« 42 % ») puis
            // mode détaillé (jauge et %), côte à côte.
            if SCENES[self.scene] == "bar-majs-progression" {
                for (id, progress) in [
                    ("preview-majs-compact", None),
                    ("preview-majs-detaille", Some(0.42)),
                ] {
                    let mut w = widget(
                        id,
                        WidgetKind::Lua {
                            func: 0,
                            click: None,
                            scroll: None,
                            menu: Some(0),
                            toggle: None,
                        },
                        Anchor::TopRight,
                    );
                    w.in_bar = true;
                    self.app.values.insert(
                        id.to_string(),
                        widgets::Value::Rich(config::Rendered {
                            icon: Some("software-update-available-symbolic".into()),
                            text: "42 %".into(),
                            state: config::RenderState::Active,
                            progress,
                            ..Default::default()
                        }),
                    );
                    let cfg = Arc::make_mut(&mut self.app.cfg);
                    cfg.widgets.push(w);
                    let bar = cfg.bar.as_mut().unwrap();
                    // Seuls ces deux modules à droite : rien ne part dans « … ».
                    bar.zones[2].retain(
                        |i| matches!(i, BarItem::Widget(w) if w.starts_with("preview-majs")),
                    );
                    bar.zones[2].push(BarItem::Widget(id.into()));
                    if let Some(p) = bar.portrait.as_mut() {
                        p[2].retain(
                            |i| matches!(i, BarItem::Widget(w) if w.starts_with("preview-majs")),
                        );
                        p[2].push(BarItem::Widget(id.into()));
                    }
                }
            }
            // Module Sauvegarde (MLG-374) : à jour, copie en cours, échec,
            // côte à côte.
            if SCENES[self.scene] == "bar-sauvegarde" {
                let icon = "hyprdesk-backup-symbolic";
                let img = self.app.builtin_icon(icon);
                self.app.named_icons.insert(icon.into(), img);
                for (id, text, state, progress) in [
                    (
                        "preview-sauvegarde-ok",
                        "",
                        config::RenderState::Normal,
                        None,
                    ),
                    (
                        "preview-sauvegarde-copie",
                        "42 %",
                        config::RenderState::Active,
                        Some(0.42),
                    ),
                    (
                        "preview-sauvegarde-echec",
                        "",
                        config::RenderState::Critical,
                        None,
                    ),
                ] {
                    let mut w = widget(
                        id,
                        WidgetKind::Lua {
                            func: 0,
                            click: None,
                            scroll: None,
                            menu: Some(0),
                            toggle: None,
                        },
                        Anchor::TopRight,
                    );
                    w.in_bar = true;
                    self.app.values.insert(
                        id.to_string(),
                        widgets::Value::Rich(config::Rendered {
                            icon: Some(icon.into()),
                            text: text.into(),
                            state,
                            progress,
                            ..Default::default()
                        }),
                    );
                    let cfg = Arc::make_mut(&mut self.app.cfg);
                    cfg.widgets.push(w);
                    let bar = cfg.bar.as_mut().unwrap();
                    // Seuls ces trois modules à droite : rien ne part dans « … ».
                    bar.zones[2].retain(
                        |i| matches!(i, BarItem::Widget(w) if w.starts_with("preview-sauvegarde")),
                    );
                    bar.zones[2].push(BarItem::Widget(id.into()));
                    if let Some(p) = bar.portrait.as_mut() {
                        p[2].retain(
                            |i| matches!(i, BarItem::Widget(w) if w.starts_with("preview-sauvegarde")),
                        );
                        p[2].push(BarItem::Widget(id.into()));
                    }
                }
            }
            // Module Partage d'écran (MLG-428) : visible pendant un partage
            // seulement, à l'accent, en tête des modules de droite.
            if SCENES[self.scene] == "bar-partage" {
                let icon = "screen-shared-symbolic";
                let img = self.app.builtin_icon(icon);
                self.app.named_icons.insert(icon.into(), img);
                let id = "preview-partage";
                let mut w = widget(
                    id,
                    WidgetKind::Lua {
                        func: 0,
                        click: None,
                        scroll: None,
                        menu: Some(0),
                        toggle: None,
                    },
                    Anchor::TopRight,
                );
                w.in_bar = true;
                self.app.values.insert(
                    id.to_string(),
                    widgets::Value::Rich(config::Rendered {
                        icon: Some(icon.into()),
                        state: config::RenderState::Active,
                        tooltip: Some(
                            crate::i18n::tr("Partage en cours : %s").replace("%s", "Réunion"),
                        ),
                        ..Default::default()
                    }),
                );
                let cfg = Arc::make_mut(&mut self.app.cfg);
                cfg.widgets.push(w);
                let bar = cfg.bar.as_mut().unwrap();
                bar.zones[2].insert(0, BarItem::Widget(id.into()));
                if let Some(p) = bar.portrait.as_mut() {
                    p[2].insert(0, BarItem::Widget(id.into()));
                }
            }
            if SCENES[self.scene] == "bar-overflow" {
                self.app
                    .workspaces
                    .extend((5..=40).map(|id| hypr::Workspace {
                        id,
                        name: id.to_string(),
                        monitor: self.app.monitors[0].name.clone(),
                        windows: 0,
                        fullscreen: false,
                        layout: String::new(),
                        local: None,
                    }));
                for i in 0..10 {
                    let id = format!("preview-module-{i}");
                    let mut w = widget(
                        &id,
                        WidgetKind::Lua {
                            func: 0,
                            click: None,
                            scroll: None,
                            menu: Some(0),
                            toggle: None,
                        },
                        Anchor::TopRight,
                    );
                    w.in_bar = true;
                    self.app.values.insert(
                        id.clone(),
                        widgets::Value::Rich(config::Rendered {
                            text: format!("Module {}", i + 1),
                            ..Default::default()
                        }),
                    );
                    let cfg = Arc::make_mut(&mut self.app.cfg);
                    cfg.widgets.push(w);
                    cfg.bar.as_mut().unwrap().zones[2].push(BarItem::Widget(id));
                }
            }
        }
        // Exposé (MLG-363) : les fenêtres de démonstration de l'espace 1 en
        // vignettes (icônes : l'aperçu ne capture rien), la deuxième choisie ;
        // `expose-filtre` : une frappe en cours.
        if matches!(SCENES[self.scene], "expose" | "expose-filtre") {
            self.demo_window_data();
            let win = Id::unique();
            let mut e = super::expose::Expose::new(
                win,
                self.app.monitors[0].name.clone(),
                false,
                Fade {
                    from: 1.0,
                    to: 1.0,
                    start: Instant::now(),
                    dur: Duration::ZERO,
                },
            );
            let ws = self.app.monitors[0].workspace.clone();
            e.wins = self
                .app
                .ws_geos
                .iter()
                .enumerate()
                .map(|(i, g)| crate::expose::Win {
                    address: g.address.clone(),
                    stable_id: String::new(),
                    class: g.class.clone(),
                    title: g.title.clone(),
                    // Toutes sur l'espace affiché : la disposition se voit.
                    workspace: ws.clone(),
                    monitor: 0,
                    rect: g.rect,
                    focus: i as i64,
                })
                .collect();
            e.loading = false;
            e.selected = Some(1);
            if SCENES[self.scene] == "expose-filtre" {
                e.query = "rust".into();
                e.selected = Some(0);
            }
            self.app.expose = Some(e);
            self.app.sizes.insert(win, self.size);
        }
        if matches!(
            SCENES[self.scene],
            "overview"
                | "menu-fenetre"
                | "menu-espace"
                | "bar-selector-relief"
                | "bar-selector-rail"
                | "bar-selector-miniatures"
                | "bar-selector-icones"
                | "bar-selector-notif"
        ) {
            self.demo_window_data();
        }
        if matches!(
            SCENES[self.scene],
            "overview" | "menu-fenetre" | "menu-espace"
        ) {
            let win = Id::unique();
            self.app.overview = Some(overview::Overview::new(
                win,
                self.app.monitors[0].name.clone(),
                Fade {
                    from: 1.0,
                    to: 1.0,
                    start: Instant::now(),
                    dur: Duration::ZERO,
                },
            ));
            self.app.sizes.insert(win, self.size);
            self.app.overview.as_mut().unwrap().selected = 1;
            // Une fenêtre en cours de glissement, saisie dans la carte 0.
            self.app.overview.as_mut().unwrap().press = Some(overview::Press {
                card: 0,
                window: Some(overview::Win {
                    address: "0x6".into(),
                    class: "kitty".into(),
                    title: "cargo run — zsh".into(),
                }),
                start: Point::new(420.0, 300.0),
                title: false,
            });
            self.app.cursor.insert(win, Point::new(560.0, 560.0));
        }
        if matches!(SCENES[self.scene], "menu-fenetre" | "menu-espace") {
            // Clic droit dans une carte de l'aperçu des espaces : sur une
            // fenêtre, son menu, celui de la barre (HIG MENU-06) ; sur le titre
            // ou le fond de la carte, celui de l'espace (HIG ENT-07).
            if let Some(o) = self.app.overview.as_mut() {
                o.press = None;
            }
            self.app.workspaces = (1..=3)
                .map(|id| crate::hypr::Workspace {
                    id,
                    name: format!("Projet {id}"),
                    monitor: self.app.monitors[0].name.clone(),
                    windows: 1,
                    fullscreen: false,
                    layout: String::new(),
                    local: None,
                })
                .collect();
            let mut m = if SCENES[self.scene] == "menu-espace" {
                super::context::IconMenu::new(
                    super::context::MenuTarget::Space(super::context::SpaceRef {
                        card: 1,
                        name: "Projet 2".into(),
                    }),
                    Id::unique(),
                )
            } else {
                super::context::IconMenu::new(
                    super::context::MenuTarget::Window(super::context::WindowRef {
                        address: "0x6".into(),
                        state: serde_json::json!({
                            "address": "0x6",
                            "class": "kitty",
                            "floating": false,
                            "pinned": false,
                            "fullscreen": 0,
                            "workspace": { "id": 1, "name": "1" }
                        }),
                        same_app: 1,
                    }),
                    Id::unique(),
                )
            };
            m.monitor = self.app.monitors[0].name.clone();
            m.hover = Some(0);
            // Icônes résolues tout de suite (pas de tâche dans l'aperçu).
            for name in super::menu::icons(&self.app.icon_menu_lines(&m)) {
                if !self.app.named_icons.contains_key(&name) {
                    let path = launch::lookup_icon(&name, None, 32)
                        .or_else(|| launch::lookup_icon(&name, Some("Adwaita"), 32));
                    let gen_ = self.app.icons_gen;
                    let _ = self.app.update_inner(Msg::IconResolved(gen_, name, path));
                }
            }
            self.app.icon_menu = Some(m);
        }
        if matches!(
            SCENES[self.scene],
            "bar-selector-relief"
                | "bar-selector-rail"
                | "bar-selector-miniatures"
                | "bar-selector-icones"
                | "bar-selector-notif"
        ) {
            let mode = match SCENES[self.scene] {
                "bar-selector-relief" => crate::config::WsSelector::Relief,
                "bar-selector-miniatures" | "bar-selector-notif" => {
                    crate::config::WsSelector::Miniatures
                }
                "bar-selector-icones" => crate::config::WsSelector::Icones,
                _ => crate::config::WsSelector::Rail,
            };
            Arc::make_mut(&mut self.app.cfg).general.workspace_selector = mode;
            // Une notification d'une application de l'espace 2 : le bord de la
            // miniature passe à la couleur d'alerte (comme sur la maquette).
            // L'icône « Éditeur » du bureau (posée en fausse fenêtre sur
            // l'espace 1, même classe `code`) ferait tousser l'espace 1.
            if SCENES[self.scene] == "bar-selector-notif" {
                self.app
                    .clients
                    .retain(|c| !(c.workspace == "1" && c.class == "code"));
                self.app.toasts.list.push(toasts::Toast {
                    n: crate::notifications::Notification {
                        action_icons: Vec::new(),
                        id: 1,
                        app: "Visual Studio Code".into(),
                        icon: String::new(),
                        summary: "Compilation terminée".into(),
                        body: "0 erreur, 2 avertissements (2,4 s).".into(),
                        actions: Vec::new(),
                        urgency: crate::notifications::Urgency::Normal,
                        timeout_ms: -1,
                        resident: false,
                        transient: false,
                        desktop_entry: Some("code".into()),
                        category: None,
                        // Entre par la liste des bulles, pas par l'historique.
                        unread: false,
                    },
                    since: Instant::now(),
                    request: None,
                    alert: false,
                    summary: false,
                });
            }
        }

        // Panorama isolé : les vraies vues, sans surface Wayland ni navigateur.
        if SCENES[self.scene].starts_with("panorama-") {
            use crate::panorama::config::Layout;
            for name in [
                "media-skip-backward-symbolic",
                "media-skip-forward-symbolic",
                "media-playback-start-symbolic",
                "media-playback-pause-symbolic",
                "go-down-symbolic",
                "window-close-symbolic",
            ] {
                let icon = self.app.builtin_icon(name);
                self.app.named_icons.insert(name.into(), icon);
            }
            let cfg = Arc::make_mut(&mut self.app.cfg);
            cfg.general.panorama = Default::default();
            cfg.general.panorama.sleep_minutes = 0;
            let veil = SCENES[self.scene] == "panorama-video-veil";
            cfg.general.panorama.layout = if SCENES[self.scene] == "panorama-split" || veil {
                Layout::Split3
            } else {
                Layout::Single
            };
            cfg.general.panorama.set_panes(
                Layout::Split3,
                if veil {
                    vec!["clock".into(), "video".into(), "system".into()]
                } else {
                    vec!["media".into(), "clock".into(), "system".into()]
                },
            );
            cfg.general.transition = if SCENES[self.scene] == "panorama-still" {
                config::Transition::None
            } else {
                config::Transition::Fade
            };
            self.app.panorama.preview = Some(panorama::Preview {
                win: self.desktop,
                virtual_size: (self.size.width as u32, self.size.height as u32),
                scale: 1.0,
            });
            self.app.sizes.insert(self.desktop, self.size);
            let page = match SCENES[self.scene] {
                "panorama-system" | "panorama-indicateurs" => 1,
                "panorama-clock" => 2,
                "panorama-video" => 3,
                _ => 0,
            };
            self.app
                .panorama
                .page
                .insert(panorama::PREVIEW.into(), page);
            self.app.panorama.media = Some(crate::widgets::media::Status {
                player: "Spotify".into(),
                playing: true,
                title: "Midnight City".into(),
                artist: "M83".into(),
                album: "Hurry Up, We're Dreaming".into(),
                position: Some(127),
                length: Some(244),
                ..Default::default()
            });
            // Vidéo posée et lecture en cours : le voile entoure sa zone.
            self.app.panorama.video = veil.then(|| panorama::preview_video("Arte"));
            // Mesures fictives, écrites comme le relevé réel (widgets::system) :
            // unités et libellés dans la langue de l'interface.
            let gib = match crate::i18n::current() {
                crate::i18n::Lang::Fr => "Gio",
                crate::i18n::Lang::En => "GiB",
            };
            self.app.panorama.sys = [
                ("CPU".to_string(), "12 %".to_string(), Some(0.12)),
                ("RAM".into(), format!("6.4 {gib} / 32.0 {gib}"), Some(0.2)),
                ("/".into(), format!("128.0 {gib} / 512.0 {gib}"), Some(0.25)),
                (
                    crate::i18n::tr("Charge").into(),
                    "0.42 0.38 0.35".into(),
                    None,
                ),
                (crate::i18n::tr("Allumé").into(), "3 h 24".into(), None),
            ]
            .into_iter()
            .map(|(label, value, ratio)| crate::widgets::SysLine {
                label,
                value,
                ratio,
            })
            .collect();
            // Les tuiles d'une seule mesure ; la température de la carte
            // graphique manque, comme sur un poste qui ne la donne pas : sa
            // case reste vide et les suivantes s'affichent.
            let one = |label: &str, value: String, ratio: Option<f32>| crate::widgets::SysLine {
                label: label.into(),
                value,
                ratio,
            };
            self.app.panorama.sys_ids = [
                ("cpu", one("CPU", "12 %".into(), Some(0.12))),
                (
                    "ram",
                    one("RAM", format!("6.4 {gib} / 32.0 {gib}"), Some(0.2)),
                ),
                ("gpu", one("GPU", "35 %".into(), Some(0.35))),
                (
                    "vram",
                    one("VRAM", format!("1.3 {gib} / 8.0 {gib}"), Some(0.16)),
                ),
                ("cpu_temp", one("CPU °C", "47.4 °C".into(), Some(0.47))),
                (
                    "disk",
                    one("/", format!("128.0 {gib} / 512.0 {gib}"), Some(0.25)),
                ),
                (
                    "load",
                    one(crate::i18n::tr("Charge"), "0.42 0.38 0.35".into(), None),
                ),
            ]
            .map(|(id, line)| (id.to_string(), line))
            .into();
            for line in self.app.panorama.sys_ids.values() {
                if let Some(v) = line.ratio {
                    self.app.panorama.history.insert(
                        line.label.clone(),
                        (0..60)
                            .map(|n| (v + ((n as f32 * 0.31).sin() * 0.08)).clamp(0.0, 1.0))
                            .collect(),
                    );
                }
            }
            let preset = SCENES[self.scene].trim_start_matches("panorama-");
            if crate::panorama::design::PRESETS.contains(&preset) {
                let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                c.design.apply_preset(preset).unwrap();
                c.layout = Layout::Dashboard;
                for line in &self.app.panorama.sys {
                    if let Some(v) = line.ratio {
                        self.app.panorama.history.insert(
                            line.label.clone(),
                            (0..60)
                                .map(|n| (v + ((n as f32 * 0.31).sin() * 0.08)).clamp(0.0, 1.0))
                                .collect(),
                        );
                    }
                }
            }
            for shortcut in &self.app.cfg.general.panorama.design.shortcuts.clone() {
                let icon = self.app.builtin_icon(&shortcut.icon);
                self.app.named_icons.insert(shortcut.icon.clone(), icon);
            }
            // Page Système et choix de ses indicateurs ; profil Vidéo, sans rien
            // de lancé puis pendant une lecture.
            panorama::perf::demo(&mut self.app);
            self.app.panorama.perf.editing = SCENES[self.scene] == "panorama-indicateurs";
            if matches!(
                SCENES[self.scene],
                "panorama-plateformes" | "panorama-lecture"
            ) {
                let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                c.layout = Layout::Dashboard;
                c.design.shortcut_profile = "video".into();
                self.app.volume = Some((0.42, false));
                if SCENES[self.scene] == "panorama-lecture" {
                    self.app.panorama.video = Some(panorama::preview_video("Netflix"));
                }
            }
            // Les autres volets du sélecteur : Musique (rien, puis un lecteur
            // du bureau), Raccourcis (touches, média logé, catalogue des
            // modules), Système (à jour, paquets en attente, mise à jour).
            let volet = match SCENES[self.scene] {
                "panorama-musique" | "panorama-musique-lecture" => Some("audio"),
                "panorama-raccourcis" | "panorama-raccourcis-lecture" | "panorama-catalogue" => {
                    Some("system")
                }
                "panorama-a-jour" | "panorama-paquets" | "panorama-maj" => Some("power"),
                _ => None,
            };
            self.app.panorama.modules_edit = SCENES[self.scene] == "panorama-catalogue";
            if let Some(profile) = volet {
                let scene = SCENES[self.scene];
                let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                c.layout = Layout::Dashboard;
                c.design.shortcut_profile = profile.into();
                c.radios = crate::panorama::radio::default_radios();
                if scene == "panorama-raccourcis-lecture" {
                    c.design.tiles = ["clock", "calendar"]
                        .iter()
                        .zip([0.0, 0.5])
                        .map(|(w, x)| crate::panorama::design::Tile::new(w, x, 0.0, 0.5, 1.0))
                        .collect();
                }
                self.app.volume = Some((0.42, false));
                let p = &mut self.app.panorama;
                p.music_tab = "playlist";
                p.radio = None;
                p.radio_results = None;
                if !scene.ends_with("-lecture") {
                    p.media = None;
                }
                p.updates = (profile == "power").then(|| panorama::demo_updates(scene));
            }
            // Webradio : profil Musique, onglet Webradio, une radio qui se
            // connecte et une recherche par genre (Panorama et Réglages).
            if matches!(
                SCENES[self.scene],
                "panorama-webradio" | "panorama-config-lecteur"
            ) {
                let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                c.layout = Layout::Dashboard;
                c.design.shortcut_profile = "audio".into();
                c.radios = crate::panorama::radio::default_radios();
                c.webradio = "tunein".into();
                let p = &mut self.app.panorama;
                p.music_tab = "radio";
                p.sources_kind = "radio";
                p.radio_query = "jazz".into();
                p.radio = Some((c.radios[1].name.clone(), c.radios[1].url.clone()));
                p.radio_connecting = true;
                p.radio_results = Some((
                    "#jazz".into(),
                    [
                        "101 Smooth Jazz",
                        "Jazz Radio",
                        "BBC Radio 6 Music",
                        "Radio Swiss Jazz",
                    ]
                    .iter()
                    .enumerate()
                    .map(|(i, n)| crate::panorama::config::Source {
                        name: n.to_string(),
                        url: format!("https://stream.example/jazz-{i}.mp3"),
                        ..Default::default()
                    })
                    .collect(),
                ));
            }
            // Météo : la bande du profil Raccourcis, le module Météo seul (la
            // bande défile : sinon, il vient après les modules par défaut), un
            // bulletin d'exemple (aucune requête au service).
            if SCENES[self.scene] == "panorama-meteo" {
                let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                c.layout = Layout::Dashboard;
                c.design.tiles = vec![crate::panorama::design::Tile::new(
                    "meteo", 0.0, 0.0, 1.0, 1.0,
                )];
                let p = &mut self.app.panorama;
                p.meteo = Some(crate::panorama::modules::meteo::sample());
                p.meteo_read = true;
            }
            // YouTube : le suivi d'une chaîne d'exemple (aucune requête), en
            // grand, puis en tuile dans la zone d'accueil.
            if let Some(scene) = SCENES[self.scene].strip_prefix("panorama-youtube") {
                use crate::panorama::modules::youtube;
                let g = &mut Arc::make_mut(&mut self.app.cfg).general;
                g.panorama.layout = Layout::Dashboard;
                g.plugin_options = crate::panorama::modules::with_option(
                    g.plugin_options.clone(),
                    youtube::ID,
                    youtube::CHANNEL,
                    "@exemple",
                );
                let p = &mut self.app.panorama;
                p.youtube = Some(youtube::sample(chrono::Utc::now()));
                p.youtube_channel = "@exemple".into();
                p.youtube_at = Some(Instant::now());
                if scene.is_empty() {
                    g.panorama.design.tiles = vec![crate::panorama::design::Tile::new(
                        youtube::ID,
                        0.0,
                        0.0,
                        1.0,
                        1.0,
                    )];
                } else {
                    g.panorama.design.shortcut_profile = "audio".into();
                    let sp = p.split.insert(Default::default());
                    sp.modules = vec!["notes".into(), youtube::ID.into(), "meteo".into()];
                }
            }
            // Météo dans la zone d'accueil du côte à côte (profil Musique) :
            // quatre modules, des tuiles plus petites.
            if SCENES[self.scene] == "panorama-meteo-accueil" {
                let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                c.layout = Layout::Dashboard;
                c.design.shortcut_profile = "audio".into();
                let p = &mut self.app.panorama;
                p.meteo = Some(crate::panorama::modules::meteo::sample());
                p.meteo_read = true;
                let sp = p.split.insert(Default::default());
                sp.modules = vec!["notes".into(), "meteo".into(), "hue".into(), "voice".into()];
            }
            // Coup d'œil (MLG-735) dans la zone d'accueil : la mosaïque à côté
            // d'un autre module, un seul fichier en grand, aucun.
            if let Some(scene) = SCENES[self.scene].strip_prefix("panorama-quicklook") {
                use crate::panorama::modules::quicklook;
                let g = &mut Arc::make_mut(&mut self.app.cfg).general;
                g.panorama.layout = Layout::Dashboard;
                g.panorama.design.shortcut_profile = "audio".into();
                let theme = g.icon_theme.clone();
                let mut paths = demo::selection();
                match scene {
                    "-seul" => paths.truncate(1),
                    "-vide" => paths.clear(),
                    _ => {}
                }
                let p = &mut self.app.panorama;
                p.look = panorama::Look::sample(paths, theme.as_deref());
                let sp = p.split.insert(Default::default());
                sp.modules = vec![quicklook::ID.into()];
            }
            // StreamDeck : le pavé dans la zone d'accueil du côte à côte
            // (profil Musique) — deux pages de touches de la bibliothèque —,
            // vide (par où commencer), seul dans la bande du profil Raccourcis,
            // puis son panneau (l'appui long sur une touche).
            if let Some(scene) = SCENES[self.scene].strip_prefix("panorama-streamdeck") {
                use crate::panorama::modules::streamdeck;
                let g = &mut Arc::make_mut(&mut self.app.cfg).general;
                g.panorama.layout = Layout::Dashboard;
                let bande = scene == "-bande";
                g.panorama.design.shortcut_profile = if bande { "system" } else { "audio" }.into();
                if bande {
                    g.panorama.design.tiles = vec![crate::panorama::design::Tile::new(
                        "streamdeck",
                        0.0,
                        0.0,
                        1.0,
                        1.0,
                    )];
                }
                // Douze touches en première page, trois en seconde : le
                // glisser a lieu ; pavé vide : rien (une scène peut en avoir
                // laissé).
                let mut keys = Vec::new();
                if scene != "-vide" {
                    let picks = [
                        0, 1, 2, 4, 5, 6, 7, 9, 13, 20, 21, 24, 11, 12, 3, 10, 19, 16,
                    ];
                    for (slot, i) in picks.into_iter().enumerate() {
                        if let Some(k) = streamdeck::preset(i) {
                            streamdeck::put(&mut keys, slot, k);
                        }
                    }
                }
                g.plugin_options = crate::panorama::modules::with_option(
                    g.plugin_options.clone(),
                    streamdeck::ID,
                    streamdeck::KEYS,
                    &streamdeck::encode(&keys),
                );
                let p = &mut self.app.panorama;
                if !bande {
                    let sp = p.split.insert(Default::default());
                    sp.modules = vec!["streamdeck".into()];
                }
                if scene == "-reglages" {
                    let _ = self.app.panorama_update(panorama::PMsg::StreamDeckEdit(
                        panorama::PREVIEW.into(),
                        2,
                    ));
                }
                // Les icônes des touches, comme au démarrage.
                let names: Vec<String> = streamdeck::keys(&self.app.cfg)
                    .iter()
                    .map(|k| k.icon().to_string())
                    .chain(streamdeck::GALLERY.iter().map(|(_, i, _)| i.to_string()))
                    .collect();
                for name in names {
                    let _ = self.app.want_icon(&name);
                }
            }
            // Réglages d'un module sur le Panorama (appui long sur sa tuile) :
            // le panneau de la météo — une ville enregistrée, le clavier
            // rendu, la réponse du service —, puis celui de Notes (commande,
            // écran).
            if let Some(module) = match SCENES[self.scene] {
                "panorama-meteo-reglages" => Some("meteo"),
                "panorama-notes-reglages" => Some("notes"),
                _ => None,
            } {
                let g = &mut Arc::make_mut(&mut self.app.cfg).general;
                g.panorama.layout = Layout::Dashboard;
                g.panorama.design.tiles = vec![crate::panorama::design::Tile::new(
                    module, 0.0, 0.0, 1.0, 1.0,
                )];
                let p = &mut self.app.panorama;
                p.module_sheet = Some((panorama::PREVIEW.into(), module.into()));
                p.module_sheet_at = Some(Instant::now());
                if module == "meteo" {
                    // La ville enregistrée : celle du bulletin d'exemple.
                    g.plugin_options
                        .entry("panorama".to_string())
                        .or_default()
                        .insert(
                            "meteo.city".to_string(),
                            crate::tiling::OptValue::Str("Lyon".into()),
                        );
                    let bulletin = crate::panorama::modules::meteo::sample();
                    p.meteo = Some(bulletin.clone());
                    p.meteo_read = true;
                    p.module_sheet_status =
                        Some(Ok(crate::panorama::modules::meteo::summary(&bulletin)));
                }
            }
            if let Some(tab) = SCENES[self.scene].strip_prefix("panorama-config-") {
                self.app.subtabs.insert(
                    "panorama",
                    match tab {
                        "shortcuts" => "raccourcis",
                        "composition" => "pages",
                        // Lecteur, sous-vue Vidéo : sortie du plein écran, voile.
                        "video" => "lecteur",
                        t => t,
                    },
                );
                // Modules : le pont Hue y est « lu » (sans pont) — sans quoi la
                // page reste sur « Lecture… » et ne montre ni Notes ni StreamDeck.
                if tab == "modules"
                    && let Some(p) = self.app.panel.as_mut()
                {
                    p.panorama_modules.hue_loaded = true;
                }
            }
        }
        if let Some(globe) = match SCENES[self.scene] {
            "carte-workspaces" => Some(false),
            "carte-workspaces-globe" => Some(true),
            _ => None,
        } {
            self.show_space_map(globe);
        }
        // Touche de volume : la carte d'affichage à l'écran.
        if SCENES[self.scene] == "osd" {
            let _ = self.app.show_osd(crate::osd::Kind::Volume, 0.62, false);
        }
        // Les scènes statiques sont des poses finales. Un rendu logiciel lent
        // ne doit pas transformer leur capture en une image d'apparition.
        // Les gestes suivants partent de cette pose puis jouent leurs vrais fades.
        if self.output.is_some()
            && let Some(p) = self.app.popover.as_mut()
        {
            let progress = if SCENES[self.scene] == "bar-convex-opening" {
                0.5
            } else {
                1.0
            };
            p.visibility = Fade {
                from: progress,
                to: progress,
                start: Instant::now(),
                dur: Duration::ZERO,
            };
        }
    }

    /// Menu d'une application du dock (MLG-307) : ses fenêtres, ses actions
    /// `.desktop`, l'épingler, la fermer.
    fn menu_dock_app() -> super::context::IconMenu {
        let mut m = super::context::IconMenu::new(
            super::context::MenuTarget::App(super::context::AppRef {
                id: Some("firefox".into()),
                class: Some("firefox".into()),
                name: "Firefox".into(),
            }),
            iced::window::Id::unique(),
        );
        m.entry = crate::launch::parse_desktop_entry(
            "[Desktop Entry]\nName=Firefox\nExec=firefox %u\n\
             Actions=new-window;new-private-window;\n\
             [Desktop Action new-window]\nName=Nouvelle fenêtre\nExec=firefox --new-window %u\n\
             [Desktop Action new-private-window]\nName=Nouvelle fenêtre de navigation privée\n\
             Exec=firefox --private-window %u\n",
            "fr_FR",
        );
        m.hover = Some(3);
        m
    }

    /// Images d'application du bureau d'aperçu, prêtes à tenir lieu
    /// d'icône de fenêtre : le fichier à capsule (HIG ICO-11) n'en est pas.
    fn app_stand_ins(&self) -> Vec<IconImg> {
        self.app
            .desk
            .imgs
            .iter()
            .zip(&self.app.desk.icons)
            .filter(|(_, r)| r.badge.is_none())
            .map(|(img, _)| *img)
            .collect()
    }

    fn demo_controls(&mut self) {
        let Some(dashboard) = self.app.popover.as_mut().and_then(|p| p.dashboard.as_mut()) else {
            return;
        };
        dashboard.update(popover::continuity::Sample {
            media: Some(crate::widgets::media::Status {
                title: "Night Walk".into(),
                artist: "Kudasai".into(),
                playing: true,
                position: Some(84),
                length: Some(237),
                ..Default::default()
            }),
        });
        if SCENES[self.scene] != "bar-controls" {
            return;
        }
        let cfg = Arc::make_mut(&mut self.app.cfg);
        // Les tuiles carrées du centre : l'éclairage nocturne allumé, la
        // capture.
        for (type_id, value) in [
            (
                "nightlight",
                widgets::Value::Rich(config::Rendered {
                    icon: Some("night-light-symbolic".into()),
                    toggled: Some(true),
                    ..Default::default()
                }),
            ),
            (
                "capture",
                widgets::Value::Rich(config::Rendered {
                    icon: Some("camera-photo-symbolic".into()),
                    ..Default::default()
                }),
            ),
        ] {
            let id = format!("preview-module-controls-{type_id}");
            let mut source = widget(&id, WidgetKind::Calendar, Anchor::TopLeft);
            source.type_id = type_id.into();
            source.in_bar = true;
            cfg.widgets.push(source);
            self.app.values.insert(id, value);
        }
        self.app.toasts.history = [
            (u32::MAX - 1, "Mise à jour disponible", "Hyprdesk"),
            (u32::MAX, "Capture enregistrée", "Hyprland"),
        ]
        .into_iter()
        .map(|(id, title, app)| {
            crate::notifications::build(
                id,
                app,
                "",
                crate::i18n::tr(title),
                "",
                &[],
                &Default::default(),
                -1,
            )
        })
        .collect();
    }

    /// Fenêtres de démonstration sur les espaces 1 à 3 : clients (icônes
    /// d'activité) et géométries (miniatures du sélecteur, écran d'organisation).
    #[allow(clippy::type_complexity)]
    fn demo_window_data(&mut self) {
        let mon = self.app.monitors[0].name.clone();
        let wins: [(&str, &str, &str, &str, (i32, i32, i32, i32), bool); 6] = [
            (
                "0x1",
                "firefox",
                "The Rust Programming Language — Mozilla Firefox",
                "1",
                (0, 44, 700, 856),
                false,
            ),
            (
                "0x2",
                "discord",
                "Hyprdesk · #général — Discord",
                "1",
                (700, 44, 740, 856),
                false,
            ),
            (
                "0x3",
                "code",
                "main.rs — hyprdesk — Visual Studio Code",
                "2",
                (0, 44, 960, 856),
                false,
            ),
            (
                "0x4",
                "kitty",
                "hyprdesk on  main — zsh",
                "2",
                (1010, 180, 400, 260),
                true,
            ),
            (
                "0x5",
                "gimp",
                "Affiche — GIMP",
                "3",
                (0, 44, 860, 856),
                false,
            ),
            (
                "0x6",
                "kitty",
                "cargo run — zsh",
                "3",
                (880, 44, 560, 420),
                true,
            ),
        ];
        for (i, (addr, class, title, ws, rect, floating)) in wins.into_iter().enumerate() {
            self.app.clients.push(Client {
                address: addr.into(),
                class: class.into(),
                title: title.into(),
                workspace: ws.into(),
                monitor: mon.clone(),
            });
            self.app.ws_geos.push(hypr::WindowGeo {
                address: addr.into(),
                class: class.into(),
                title: title.into(),
                workspace: ws.into(),
                floating,
                rect,
                fullscreen: false,
            });
            // Une icône plausible pour chaque classe (les images de bureau
            // résolues de l'aperçu, prises en rond).
            let stand_ins = self.app_stand_ins();
            if !stand_ins.is_empty() {
                let img = stand_ins[i % stand_ins.len()];
                self.app.class_imgs.entry(class.into()).or_insert(img);
            }
        }
        for w in self.app.workspaces.iter_mut() {
            w.windows = self
                .app
                .ws_geos
                .iter()
                .filter(|g| g.workspace == w.name)
                .count() as u32;
        }
    }

    fn update(&mut self, msg: PreviewMsg) -> Task<PreviewMsg> {
        match msg {
            PreviewMsg::BarGesture => {
                match SCENES[self.scene] {
                    "bar-hover" => self.app.bar_preview = Some((6, false)),
                    "bar-pressed" => self.app.bar_preview = Some((6, true)),
                    "bar-workspace-switch" => self.app.monitors[0].workspace = "3".into(),
                    "bar-graphite-pressed" => self.app.bar_preview = Some((6, true)),
                    "bar-graphite-switch" => self.app.monitors[0].workspace = "3".into(),
                    "bar-island-pressed" | "bar-convex-pressed" => {
                        self.app.bar_preview = Some((6, true))
                    }
                    "bar-island-switch" | "bar-convex-switch" => {
                        self.app.monitors[0].workspace = "3".into()
                    }
                    "bar-menu-switch" => {
                        let _ =
                            self.app
                                .open_popover(self.bar, "volume".into(), popover::Kind::Volume);
                    }
                    "bar-menu-closing" => {
                        let _ = self.app.close_popover();
                    }
                    "bar-notifications-clavier" => {
                        let scope =
                            || iced::advanced::widget::Id::new(super::toasts::POPOVER_SCOPE);
                        return Task::batch([
                            super::focus::step(scope(), false),
                            super::focus::step(scope(), false),
                        ])
                        .map(|m| PreviewMsg::Ui(Box::new(m)));
                    }
                    // Ctrl+Maj + Tab sans focus : la première commande du
                    // dernier groupe du tiroir, le contenu (« Configuration
                    // avancée »).
                    "acces-clavier" => {
                        return self
                            .app
                            .panel_focus_jump(true)
                            .map(|m| PreviewMsg::Ui(Box::new(m)));
                    }
                    _ => {}
                }
                Task::none()
            }
            PreviewMsg::Inspect => iced::window::oldest()
                .and_then(iced::window::screenshot)
                .map(PreviewMsg::Inspected),
            PreviewMsg::Inspected(shot) => {
                if let Err(e) = ::image::save_buffer(
                    "/tmp/hyprdesk-preview.png",
                    &shot.rgba,
                    shot.size.width,
                    shot.size.height,
                    ::image::ColorType::Rgba8,
                ) {
                    eprintln!("capture : {e}");
                }
                Task::none()
            }
            PreviewMsg::Capture => iced::window::oldest()
                .and_then(iced::window::screenshot)
                .map(PreviewMsg::Captured),
            PreviewMsg::Captured(shot) => {
                if let Some(dir) = &self.output {
                    let result = std::fs::create_dir_all(dir).and_then(|()| {
                        ::image::save_buffer(
                            dir.join(format!("{}.png", SCENES[self.scene])),
                            &shot.rgba,
                            shot.size.width,
                            shot.size.height,
                            ::image::ColorType::Rgba8,
                        )
                        .map_err(std::io::Error::other)
                    });
                    if let Err(e) = result {
                        eprintln!("capture : {e}");
                        return iced::exit();
                    }
                }
                let Some(next) = self.remaining_scenes.pop_front() else {
                    return iced::exit();
                };
                self.scene = next;
                self.set_scene();
                self.next_capture()
            }
            PreviewMsg::Ui(message) => self.update_ui(*message),
        }
    }

    fn update_ui(&mut self, message: Msg) -> Task<PreviewMsg> {
        match message {
            Msg::Key(_, key)
                if self
                    .app
                    .popover
                    .as_ref()
                    .is_some_and(|p| p.dashboard.is_some()) =>
            {
                popover::continuity::handle_key(
                    &key,
                    self.app.mods.shift(),
                    self.app.mods.control(),
                )
                .map(|m| PreviewMsg::Ui(Box::new(m)))
            }
            Msg::Modifiers(modifiers) => {
                self.app.mods = modifiers;
                Task::none()
            }
            Msg::Panorama(m) => {
                use panorama::PMsg;
                match m {
                    m @ (PMsg::Swipe(..) | PMsg::Goto(..) | PMsg::Pressed | PMsg::Seek(_)) => {
                        return self
                            .app
                            .panorama_update(m)
                            .map(|m| PreviewMsg::Ui(Box::new(m)));
                    }
                    // Réglages d'un module (appui long sur sa tuile) : le
                    // panneau se pilote dans l'aperçu comme sur la bande. Le
                    // Stream Deck y règle ses touches et tourne ses pages ; ses
                    // commandes ne partent pas.
                    m @ (PMsg::ModuleSettings(..)
                    | PMsg::ModuleSheetTouched
                    | PMsg::ModuleSheetFocus
                    | PMsg::ModuleSheetDraft(..)
                    | PMsg::ModuleSetting(..)
                    | PMsg::ModuleSettingChecked(_)
                    | PMsg::StreamDeckEdit(..)
                    | PMsg::StreamDeckPick(_)
                    | PMsg::StreamDeckDraft(..)
                    | PMsg::StreamDeckPreset(_)
                    | PMsg::StreamDeckSave
                    | PMsg::StreamDeckClear
                    | PMsg::StreamDeckPage(_)) => {
                        // Un réglage posé depuis ce panneau s'enregistre :
                        // les réglages en cours du Panorama et de ses modules
                        // repartent de la configuration de la scène.
                        self.seed_panorama_settings();
                        return self
                            .app
                            .panorama_update(m)
                            .map(|m| PreviewMsg::Ui(Box::new(m)));
                    }
                    PMsg::Layout(layout) => {
                        Arc::make_mut(&mut self.app.cfg).general.panorama.layout = layout
                    }
                    PMsg::Pane(i, d) => {
                        let c = &mut Arc::make_mut(&mut self.app.cfg).general.panorama;
                        let ids = crate::panorama::PAGES;
                        let cur =
                            ids.iter().position(|(id, _)| *id == c.pane(i)).unwrap_or(0) as i32;
                        let next = ids[(cur + d).rem_euclid(ids.len() as i32) as usize].0;
                        let l = c.layout;
                        c.set_pane(l, i, next);
                    }
                    // Pas de lecteur derrière : la barre reste où on la laisse.
                    PMsg::SeekEnd => {
                        let at = self.app.panorama.seek.take();
                        if let (Some(at), Some(m)) = (at, self.app.panorama.media.as_mut()) {
                            m.position = Some(at.round() as i64);
                        }
                    }
                    PMsg::Control("PlayPause") => {
                        if let Some(m) = self.app.panorama.media.as_mut() {
                            m.playing = !m.playing;
                        }
                    }
                    _ => {}
                }
                Task::none()
            }
            Msg::BarDragEnd | Msg::Released if self.app.bar_drag.is_some() => {
                let drag = self.app.bar_drag;
                if self.app.finish_bar_drag()
                    && let Some(((fz, fi), Some((tz, ti)))) = drag
                    && let Some(bar) = Arc::make_mut(&mut self.app.cfg).bar.as_mut()
                {
                    let zones = if fz < 3 {
                        &mut bar.zones
                    } else {
                        bar.portrait.get_or_insert_with(|| bar.zones.clone())
                    };
                    let item = zones[fz % 3].remove(fi);
                    let i = if fz == tz && ti > fi { ti - 1 } else { ti };
                    zones[tz % 3].insert(i, item);
                }
                Task::none()
            }
            m @ (Msg::BarDragStart(..) | Msg::BarDragOver(..) | Msg::BarDragLeave(..)) => self
                .app
                .update_inner(m)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::BarDragCancel => {
                if self.app.bar_drag.take().is_none() {
                    let _ = self.app.close_popover();
                }
                Task::none()
            }
            Msg::OpenPanel => {
                self.scene = 1;
                self.set_scene();
                Task::none()
            }
            Msg::Panel(PanelMsg::Tab(t)) => {
                let _ = self.app.panel_update(PanelMsg::Tab(t));
                Task::none()
            }
            Msg::Panel(PanelMsg::Close) => {
                self.app.panel = None;
                Task::none()
            }
            Msg::Panel(PanelMsg::Plugin(PluginMsg::Desktop(desktop::Msg::Font(f)))) => {
                self.app.font = Font::with_name(intern_font(&f));
                self.app.ui_family = intern_font(&f);
                Arc::make_mut(&mut self.app.cfg).general.font = Some(f);
                Task::none()
            }
            Msg::Panel(PanelMsg::Plugin(PluginMsg::Desktop(desktop::Msg::FontSize(v)))) => {
                Arc::make_mut(&mut self.app.cfg).general.font_size = v;
                Task::none()
            }
            Msg::OpenPopover(_, key, request) => {
                if self
                    .app
                    .popover
                    .as_ref()
                    .is_some_and(|p| p.key == key && !p.closing())
                {
                    let _ = self.app.close_popover();
                    return Task::none();
                }
                let kind = match request {
                    popover::Request::Volume => popover::Kind::Volume,
                    popover::Request::Brightness => popover::Kind::Brightness,
                    popover::Request::Calendar => popover::Kind::Calendar,
                    popover::Request::Widget(id) => popover::Kind::Widget(id),
                    popover::Request::Workspaces => popover::Kind::Workspaces,
                    popover::Request::Desktop => popover::Kind::Menu {
                        entries: super::plugins::bar::menus::desktop_entries(
                            &self.app,
                            &self.app.bar_surfaces[&self.bar].monitor,
                        ),
                        source: popover::MenuSource::Module,
                    },
                    popover::Request::Overflow => {
                        popover::Kind::Overflow(self.app.bar_overflow_items(self.bar))
                    }
                    popover::Request::LuaMenu { widget, .. } => popover::Kind::Menu {
                        entries: vec![config::MenuEntry::Header(widget)],
                        source: popover::MenuSource::Lua {
                            widget: "preview".into(),
                        },
                    },
                    _ => return Task::none(),
                };
                let _ = self.app.open_popover(self.bar, key, kind);
                Task::none()
            }
            Msg::On(_, inner) => self.update_ui(*inner),
            Msg::Control(command) => {
                let mode = match command {
                    control::Command::Show => DesktopMode::FullDesktop,
                    control::Command::Hide => DesktopMode::NoDesktop,
                    control::Command::LauncherOnly => DesktopMode::LauncherOnly,
                    control::Command::Notifications(action) => {
                        self.app.toasts.command(&action);
                        return Task::none();
                    }
                    _ => return Task::none(),
                };
                self.app
                    .ws_modes
                    .insert(self.app.monitors[0].workspace.clone(), mode);
                Task::none()
            }
            Msg::BarWorkspace(_, name) => {
                self.app.monitors[0].workspace = name;
                let _ = self.app.close_popover();
                Task::none()
            }
            Msg::VolumeSet(value) => {
                self.app.volume = Some((value, false));
                Task::none()
            }
            Msg::VolumeMute => {
                if let Some((_, muted)) = self.app.volume.as_mut() {
                    *muted = !*muted;
                }
                Task::none()
            }
            Msg::MicSet(value) => {
                if let Some((volume, _)) = self.app.audio.mic.as_mut() {
                    *volume = value;
                }
                Task::none()
            }
            Msg::MicMute => {
                if let Some((_, muted)) = self.app.audio.mic.as_mut() {
                    *muted = !*muted;
                }
                Task::none()
            }
            Msg::Media(_, "PlayPause") => {
                if let Some(media) = self
                    .app
                    .popover
                    .as_mut()
                    .and_then(|p| p.dashboard.as_mut())
                    .and_then(|dashboard| dashboard.media.as_mut())
                {
                    media.playing = !media.playing;
                }
                Task::none()
            }
            Msg::LightSet(target, value) => {
                self.app.light.set_level(target, value);
                Task::none()
            }
            Msg::AudioDefault(id) => {
                for device in &mut self.app.audio.outputs {
                    device.default = device.id == id;
                }
                Task::none()
            }
            Msg::ControlToggle(id) => {
                if let Some(widgets::Value::Rich(r)) = self.app.values.get_mut(&id) {
                    r.toggled = r.toggled.map(|v| !v);
                    r.tooltip = Some(
                        if r.toggled == Some(true) {
                            "Activé"
                        } else {
                            "Désactivé"
                        }
                        .into(),
                    );
                }
                Task::none()
            }
            Msg::Search(super::search::SMsg::Close) => {
                let _ = self.app.close_search();
                Task::none()
            }
            Msg::Search(super::search::SMsg::Query(q)) if !q.starts_with(':') => self
                .app
                .search_update(super::search::SMsg::Query(q))
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            m @ (Msg::ConvexHover(..)
            | Msg::ConvexHide(..)
            | Msg::ConvexWake(..)
            | Msg::ConvexClose(..)
            | Msg::PopoverShown(..)
            | Msg::MotionSettled
            | Msg::Cursor(..)) => self
                .app
                .update_inner(m)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::Search(super::search::SMsg::Shown) => self
                .app
                .search_update(super::search::SMsg::Shown)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::Toasts(m) => self
                .app
                .toasts_update(m)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::ClosePopover => {
                let _ = self.app.close_popover();
                Task::none()
            }
            m @ (Msg::BarAnchor(..) | Msg::BarLayout(..) | Msg::CalendarMonth(_)) => self
                .app
                .update_inner(m)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::Desk(super::desktop::DMsg::IconHover(h)) => self
                .app
                .update_inner(Msg::Desk(super::desktop::DMsg::IconHover(h)))
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::Hover(k, on) => self
                .app
                .update_inner(Msg::Hover(k, on))
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::LauncherPointer(monitor, position) => {
                let _ = self.app.launcher_pointer(&monitor, position);
                Task::none()
            }
            Msg::LauncherAnchor(monitor, key, bounds) => {
                let m = &self.app.monitors[0];
                let origin = self
                    .app
                    .launcher_screen_anchor(m, iced::Rectangle::default())
                    .position();
                self.app
                    .launcher_anchor(monitor, key, bounds - iced::Vector::new(origin.x, origin.y))
                    .map(|m| PreviewMsg::Ui(Box::new(m)))
            }
            m @ (Msg::LauncherHover(_)
            | Msg::LauncherPopupOpen(_)
            | Msg::LauncherPopupClose(_)
            | Msg::LauncherPopupHover(_)
            | Msg::LauncherPopupMeasured(..)
            | Msg::LauncherPopupShown(..)
            | Msg::LauncherShown(_)
            | Msg::LauncherLaunchExpired(..)) => self
                .app
                .update_inner(m)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::LauncherActivate(inner) => self.update_ui(*inner),
            Msg::LauncherLaunch(id) => self
                .app
                .launcher_launch_started(id)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::PopoverMeasured(win, height) => self
                .app
                .fit_popover(win, height)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::Chat(chat::ChatMsg::NewConversation) => {
                if let Some(panel) = self.app.chat.as_mut() {
                    let mut fresh = chat::Conversation::new(
                        panel.convs.iter().map(|c| c.session).max().unwrap_or(0) + 1,
                        Vec::new(),
                        crate::tr!("Conversation {n}", n = panel.convs.len() + 1),
                    );
                    fresh.ready = true;
                    fresh.provider = panel.cur().provider.clone();
                    fresh.providers = panel.cur().providers.clone();
                    let i = panel.push(fresh);
                    panel.active = i;
                }
                Task::none()
            }
            Msg::Chat(chat::ChatMsg::Close) => {
                self.app.chat = None;
                Task::none()
            }
            Msg::Chat(
                m @ (chat::ChatMsg::Input(_)
                | chat::ChatMsg::Suggest(_)
                | chat::ChatMsg::Switch(_)
                | chat::ChatMsg::ToggleSteps(_)
                | chat::ChatMsg::Geste(_)
                | chat::ChatMsg::CopySelection
                | chat::ChatMsg::Provider(_)),
            ) => self.app.chat_update(m).map(|m| PreviewMsg::Ui(Box::new(m))),
            Msg::Frame => self
                .app
                .update_inner(Msg::Frame)
                .map(|m| PreviewMsg::Ui(Box::new(m))),
            _ => Task::none(),
        }
    }

    fn view(&self) -> Element<'_, PreviewMsg> {
        if SCENES[self.scene].starts_with("panorama-")
            && !SCENES[self.scene].starts_with("panorama-config-")
        {
            // Comme sur la bande (`App::view_surface`) : la surface se nomme,
            // le focus du champ des réglages d'un module y est borné.
            let pane: Element<'_, Msg> = container(self.app.view_panorama(self.desktop))
                .id(panorama::scope(self.desktop))
                .into();
            return pane.map(|m| PreviewMsg::Ui(Box::new(m)));
        }
        // La barre prend sa hauteur et sa marge réelles : une lame flottante
        // (Graphite) montre son jour au-dessus du bord.
        let bar_def = self.app.cfg.bar.as_ref();
        let bh = bar_def.map(|b| b.height as f32).unwrap_or(44.0);
        let bm = bar_def.map(|b| b.margin as f32).unwrap_or(0.0);
        let bottom = self.app.bar_surfaces[&self.bar].position == BarPosition::Bottom;
        let mut layers: Vec<Element<'_, Msg>> = vec![
            self.app.view(self.desktop),
            pin(container(self.app.view_bar(self.bar))
                .height(bh)
                .width(self.size.width))
            .y(if bottom {
                self.size.height - bh - bm
            } else {
                bm
            })
            .into(),
        ];
        // Le lanceur a sa propre surface : par-dessus le bureau, sous la barre.
        // Bureau masqué : le dock n'existe plus.
        if let Some(m) = self.app.monitors.first()
            && SCENES[self.scene] != "mode-hidden"
            && !self.app.launcher_in_bar(&m.name)
        {
            // Le compositeur tient compte de la barre avant de placer le dock.
            layers.insert(
                1,
                container(self.app.view_launcher(m, 1.0))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(Padding {
                        top: if self.app.bar_surfaces[&self.bar].position == BarPosition::Top {
                            44.0
                        } else {
                            0.0
                        },
                        bottom: if self.app.bar_surfaces[&self.bar].position == BarPosition::Bottom
                        {
                            44.0
                        } else {
                            0.0
                        },
                        ..Padding::ZERO
                    })
                    .into(),
            );
        }
        if self.app.convex_options().is_some() {
            layers.push(self.app.view_convex_frame());
        }
        // Les scènes de modes posent deux fenêtres fictives entre le bureau et le dock.
        if matches!(SCENES[self.scene], "mode-launcher" | "mode-hidden") {
            layers.insert(1, self.demo_windows());
        }
        // Les tiroirs ont leur propre surface : à droite, sous la barre.
        if self.app.chat.is_some() {
            layers.push(
                container(
                    container(self.app.view_chat())
                        .width(self.app.panel_width())
                        .height(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::Alignment::End)
                .padding(iced::Padding {
                    top: 44.0,
                    ..iced::Padding::ZERO
                })
                .into(),
            );
        }
        if self.app.panel.is_some() {
            layers.push(
                container(
                    container(self.app.view_panel())
                        .width(self.app.panel_width())
                        .height(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::Alignment::End)
                .padding(iced::Padding {
                    top: if bottom { 0.0 } else { bh },
                    bottom: if bottom { bh } else { 0.0 },
                    ..iced::Padding::ZERO
                })
                .into(),
            );
        }
        if let Some(p) = &self.app.popover {
            layers.push(
                pin(container(self.app.view_catcher())
                    .width(self.size.width)
                    .height(self.size.height - 44.0))
                .y(if p.position == BarPosition::Top {
                    44.0
                } else {
                    0.0
                })
                .into(),
            );
            layers.push(
                pin(container(self.app.view_popover())
                    .width(p.size.width)
                    .height(p.size.height))
                .x(p.left)
                .y(if let Some(a) = p.attached {
                    a.top
                } else if p.position == BarPosition::Top {
                    bh + popover::GAP - popover::SHADOW
                } else {
                    self.size.height - 44.0 - popover::GAP + popover::SHADOW - p.size.height
                })
                .into(),
            );
        }
        // Écran de connexion (greetd), par-dessus tout : application à part.
        if SCENES[self.scene] == "connexion" {
            layers.push(crate::greeter_ui::preview_view().map(|_| Msg::Noop));
        }
        // Assistant d'installation : sa fenêtre, au centre du bureau.
        if let Some(running) = match SCENES[self.scene] {
            "installation" => Some(false),
            "installation-avancement" => Some(true),
            _ => None,
        } {
            layers.push(super::install_wizard::preview_view(running).map(|_| Msg::Noop));
        }
        if self.app.overview.is_some() {
            layers.push(
                container(self.app.view_overview())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        if self.app.switcher.is_some() {
            layers.push(
                container(self.app.view_switcher())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_y(Length::Fill)
                    .into(),
            );
        }
        if self.app.icon_menu.is_some() {
            layers.push(
                container(self.app.view_icon_menu())
                    .padding(iced::Padding {
                        top: 150.0,
                        left: 120.0,
                        ..Default::default()
                    })
                    .into(),
            );
        }
        if self.app.search.is_some() {
            layers.push(
                container(self.app.view_search())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into(),
            );
        }
        if self.app.wizard.is_some() {
            layers.push(
                container(self.app.view_wizard())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        if self.app.problem.is_some() {
            layers.push(
                container(self.app.view_problem())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into(),
            );
        }
        if !self.app.toasts.list.is_empty() || self.app.toasts.win.is_some() {
            if self.app.convex_options().is_some() {
                layers.push(
                    container(container(self.app.view_toasts()).width(452).height(196))
                        .width(Length::Fill)
                        .align_x(iced::Alignment::Center)
                        .into(),
                );
            } else {
                layers.push(
                    container(self.app.view_toasts())
                        .width(Length::Fill)
                        .align_x(iced::Alignment::End)
                        .padding(Padding {
                            top: 44.0,
                            ..Padding::ZERO
                        })
                        .into(),
                );
            }
        }
        if self.app.mfa_dialog.is_some() {
            layers.push(
                container(self.app.view_mfa_dialog())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into(),
            );
        }
        if self.app.mfa_fenetre.is_some() {
            layers.push(
                container(self.app.view_mfa_fenetre())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into(),
            );
        }
        if self.app.polkit.is_some() {
            layers.push(
                container(self.app.view_polkit())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into(),
            );
        }
        if let Some(b) = &self.impression {
            let (w, h) = crate::portal_impression_carte::TAILLE;
            let edge = self.app.cfg.general.theme.fg;
            layers.push(
                container(
                    container(b.view(std::time::Instant::now()).map(|_| Msg::Noop))
                        .width(w as f32)
                        .height(h as f32)
                        .style(move |_| container::Style {
                            border: iced::Border::default()
                                .rounded(12)
                                .width(1)
                                .color(iced::Color::from_rgba8(edge.0, edge.1, edge.2, 0.25)),
                            ..Default::default()
                        })
                        .clip(true),
                )
                .center(Length::Fill)
                .into(),
            );
        }
        if let Some(c) = &self.lanceur {
            let (w, h) = crate::portal_lanceur::taille(&crate::portal_lanceur::Options {
                cible: Some(String::new()),
                ..Default::default()
            });
            let edge = self.app.cfg.general.theme.fg;
            layers.push(
                container(
                    container(c.vue().map(|_| Msg::Noop))
                        .width(w as f32)
                        .height(h as f32)
                        .style(move |_| container::Style {
                            border: iced::Border::default()
                                .rounded(12)
                                .width(1)
                                .color(iced::Color::from_rgba8(edge.0, edge.1, edge.2, 0.25)),
                            ..Default::default()
                        })
                        .clip(true),
                )
                .center(Length::Fill)
                .into(),
            );
        }
        if let Some(c) = &self.usb {
            let (w, h) = crate::portal_usb::taille(
                crate::portal_usb_carte::périphériques_d_exemple().len(),
                true,
            );
            let edge = self.app.cfg.general.theme.fg;
            layers.push(
                container(
                    container(c.vue().map(|_| Msg::Noop))
                        .width(w as f32)
                        .height(h as f32)
                        .style(move |_| container::Style {
                            border: iced::Border::default()
                                .rounded(12)
                                .width(1)
                                .color(iced::Color::from_rgba8(edge.0, edge.1, edge.2, 0.25)),
                            ..Default::default()
                        })
                        .clip(true),
                )
                .center(Length::Fill)
                .into(),
            );
        }
        if let Some(c) = &self.bureau_distant {
            let (w, h) = crate::portal_bureau_distant_carte::taille_d_exemple();
            let edge = self.app.cfg.general.theme.fg;
            layers.push(
                container(
                    container(c.vue().map(|_| Msg::Noop))
                        .width(w as f32)
                        .height(h as f32)
                        .style(move |_| container::Style {
                            border: iced::Border::default()
                                .rounded(12)
                                .width(1)
                                .color(iced::Color::from_rgba8(edge.0, edge.1, edge.2, 0.25)),
                            ..Default::default()
                        })
                        .clip(true),
                )
                .center(Length::Fill)
                .into(),
            );
        }
        if let Some(c) = &self.compte {
            let (w, h) = crate::portal_compte::taille(Some(
                "Pour signer de votre nom les recettes que vous partagez avec vos amis.",
            ));
            let edge = self.app.cfg.general.theme.fg;
            layers.push(
                container(
                    container(c.vue().map(|_| Msg::Noop))
                        .width(w as f32)
                        .height(h as f32)
                        .style(move |_| container::Style {
                            border: iced::Border::default()
                                .rounded(12)
                                .width(1)
                                .color(iced::Color::from_rgba8(edge.0, edge.1, edge.2, 0.25)),
                            ..Default::default()
                        })
                        .clip(true),
                )
                .center(Length::Fill)
                .into(),
            );
        }
        if self.app.space_map.is_some() {
            layers.push(
                container(self.app.view_space_map())
                    .center(Length::Fill)
                    .into(),
            );
        }
        if self.app.osd.is_some() {
            layers.push(
                container(self.app.view_osd())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::Alignment::Center)
                    .align_y(iced::Alignment::End)
                    .padding(Padding {
                        bottom: 140.0,
                        ..Padding::ZERO
                    })
                    .into(),
            );
        }
        if let Some(p) = &self.app.launcher_popup {
            layers.push(
                pin(container(self.app.view_launcher_popup())
                    .width(p.placement.bounds.width)
                    .height(p.placement.bounds.height))
                .x(p.placement.bounds.x)
                .y(p.placement.bounds.y)
                .into(),
            );
        }
        // Boîte « Forcer à quitter » (HIG ENT-10) : carte du calque overlay, au-dessus.
        if self.app.force_quit.is_some() {
            layers.push(
                container(self.app.view_force_quit())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        if self.app.islands.is_some() {
            layers.push(
                container(self.app.view_islands())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        // Coup d'œil (MLG-362) : carte du calque overlay, au-dessus.
        if self.app.quicklook.is_some() {
            layers.push(
                container(self.app.view_quicklook())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        // Dialogue de fichiers (MLG-380) : carte du calque overlay, au-dessus.
        if self.dialogue.carte.is_some() {
            layers.push(
                container(self.dialogue.vue(&self.app, None, true).map(|_| Msg::Noop))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        // Exposé (MLG-363) : plein écran sur le calque overlay, par-dessus la
        // barre et le dock.
        if self.app.expose.is_some() {
            layers.push(
                container(self.app.view_expose())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
            );
        }
        let view: Element<'_, Msg> = Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        view.map(|m| PreviewMsg::Ui(Box::new(m)))
    }

    /// Assistant de configuration à l'étape `step` : clavier, fonds, applications
    /// et veille fictifs (rien n'est lu ni écrit sur la machine, sauf les
    /// images livrées et les icônes du thème).
    fn wizard_scene(&mut self, step: usize) {
        let win = Id::unique();
        self.app.sizes.insert(win, self.size);
        let app = |id: &str, name: &str, icon: &str, cat: &str| crate::launch::AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: name.into(),
            icon: Some(icon.into()),
            wm_class: None,
            mime_types: Vec::new(),
            categories: vec![cat.into()],
            available: true,
        };
        self.app.apps = Arc::new(vec![
            app("kitty", "kitty", "kitty", "TerminalEmulator"),
            app("Alacritty", "Alacritty", "Alacritty", "TerminalEmulator"),
            app(
                "org.gnome.Console",
                "Console",
                "org.gnome.Console",
                "TerminalEmulator",
            ),
            app("firefox", "Firefox", "firefox", "WebBrowser"),
            app("chromium", "Chromium", "chromium", "WebBrowser"),
            app("brave-browser", "Brave", "brave-browser", "WebBrowser"),
            app(
                "org.gnome.Nautilus",
                "Fichiers",
                "org.gnome.Nautilus",
                "FileManager",
            ),
            app("thunar", "Thunar", "org.xfce.thunar", "FileManager"),
        ]);
        for a in self.app.apps.clone().iter() {
            let p = crate::launch::icon_for_class(&a.id, &self.app.apps, None, 48);
            let img = self.app.app_handle_for(p.as_deref());
            self.app.class_imgs.insert(a.id.clone(), img);
        }
        // État d'ouverture identique pour chaque scène (les choix d'une scène
        // précédente ne doivent pas passer pour l'état d'avant).
        let cfg = Arc::make_mut(&mut self.app.cfg);
        cfg.general.apps.remove("terminal");
        cfg.general.idle = Default::default();
        let mut w = wizard::Wizard::new(win, self.app.settings.clone(), self.app.cfg.clone());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/screenshots");
        w.walls = [
            "Turquoise Twilight Over a Futuristic City.png",
            "Turquoise Anime Girl at Sunset Overlook.png",
            "Teal Siren Over a Neon Spring City.png",
        ]
        .iter()
        .map(|n| root.join(n))
        .collect();
        for p in &w.walls {
            if let Some(h) = wizard::scene_thumb(p) {
                w.thumbs.insert(p.clone(), h);
            }
        }
        let first = w.walls[0].clone();
        let fit = self.app.current_fit(&Selector::default());
        self.app
            .settings
            .set_wallpaper(Selector::default(), WallSource::Path(first), fit);
        let inputs = crate::inputs::Inputs {
            kb_layout: "fr,us".into(),
            ..Default::default()
        };
        w.kb = wizard::Keyboard {
            layouts: [
                ("fr", "French"),
                ("be", "Belgian"),
                ("us", "English (US)"),
                ("gb", "English (UK)"),
                ("de", "German"),
                ("ch", "Switzerland"),
                ("es", "Spanish"),
                ("it", "Italian"),
            ]
            .iter()
            .map(|(c, d)| (c.to_string(), d.to_string()))
            .collect(),
            before: Some(inputs.clone()),
            cur: Some(inputs),
            try_text: "Bonjour, à bientôt !".into(),
        };
        for i in 0..step {
            w.go(i);
        }
        w.go(step);
        self.app.wizard = Some(w);
        // Quelques choix déjà faits : le récapitulatif les marque, la veille
        // montre l'avertissement (verrouillage après l'extinction).
        let cfg = Arc::make_mut(&mut self.app.cfg);
        cfg.general.apps.insert("terminal".into(), "kitty".into());
        cfg.general.idle = config::IdleCfg {
            manage: true,
            dim: 240,
            lock: 480,
            dpms: 360,
            suspend: 1800,
            ..Default::default()
        };
    }

    /// Deux fenêtres fictives en mosaïque : illustrer les modes du bureau
    /// (lanceur seul, bureau masqué) dans les captures de l'aperçu.
    /// L'aperçu étant une seule surface, les vraies fenêtres ne peuvent pas
    /// y apparaître ; celles-ci occupent la place qu'Hyprland leur laisse.
    fn demo_windows(&self) -> Element<'_, Msg> {
        let g = &self.app.cfg.general;
        let fg = g.theme.fg;
        let title_bg = color(fg, 0.06);
        let placeholder = color(fg, 0.08);
        let outline = color(fg, 0.14);
        let card_bg = color(g.theme.bg, 1.0);
        // La mosaïque laisse au dock la place que le compositeur lui réserve.
        let bottom = plugins::dock::thickness(g.launcher.size) as f32 + 16.0;
        let card = move |title: &'static str| -> Element<'_, Msg> {
            let mut body = column([]).spacing(10).width(Length::Fill);
            for portion in [92u16, 68, 45] {
                body = body.push(
                    container(
                        Space::new()
                            .width(Length::FillPortion(portion))
                            .height(Length::Fixed(10.0)),
                    )
                    .style(move |_| container::Style {
                        background: Some(Background::Color(placeholder)),
                        border: Border {
                            color: Color::TRANSPARENT,
                            width: 0.0,
                            radius: 5.0.into(),
                        },
                        ..Default::default()
                    }),
                );
            }
            container(column(vec![
                container(text(title).size(crate::ui::tokens::ts(13.0)))
                    .padding(Padding {
                        top: 9.0,
                        left: 12.0,
                        right: 12.0,
                        bottom: 9.0,
                    })
                    .style(move |_| container::Style {
                        background: Some(Background::Color(title_bg)),
                        ..Default::default()
                    })
                    .into(),
                body.padding(16).into(),
            ]))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(card_bg)),
                border: Border {
                    color: outline,
                    width: 1.0,
                    radius: 12.0.into(),
                },
                ..Default::default()
            })
            .into()
        };
        container(iced::widget::row(vec![
            card(crate::i18n::tr("Mindlog · Notes du jour")),
            card("hyprdesk.lua — kitty"),
        ]))
        .padding(Padding {
            top: 44.0 + 12.0,
            left: 12.0,
            right: 12.0,
            bottom,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

/// Page HTML d'essai du Coup d'œil (MLG-436) : CSS et image relatifs, un
/// script (coupé : le fond ne devient pas rouge), une image distante (le
/// réseau est coupé).
/// Document du Coup d'œil (MLG-416) : un ODT plat de deux pages.
const SAMPLE_FODT: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<office:document xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" office:version=\"1.3\" office:mimetype=\"application/vnd.oasis.opendocument.text\">
 <office:automatic-styles>
  <style:style style:name=\"T\" style:family=\"paragraph\"><style:text-properties fo:font-size=\"28pt\" fo:font-weight=\"bold\" fo:color=\"#2050c0\"/></style:style>
  <style:style style:name=\"S\" style:family=\"paragraph\"><style:paragraph-properties fo:break-before=\"page\"/><style:text-properties fo:font-size=\"20pt\" fo:font-weight=\"bold\"/></style:style>
 </office:automatic-styles>
 <office:body><office:text>
  <text:p text:style-name=\"T\">Rapport trimestriel</text:p>
  <text:p>Un document de bureautique montré par le Coup d'œil : LibreOffice le convertit en PDF, puis ses pages défilent.</text:p>
  <text:p text:style-name=\"S\">Deuxième page</text:p>
  <text:p>La suite du document.</text:p>
 </office:text></office:body>
</office:document>
";

const SAMPLE_HTML: &str = "<!doctype html><html lang=fr><head><meta charset=utf-8>\n\
<link rel=stylesheet href=page.css><title>Coup d'œil</title></head><body>\n\
<h1>Coup d'œil</h1><p>Une page HTML montrée rendue, pas en source : \
feuille de style et image relatives comprises.</p>\n<img src=photo.jpg alt=''>\n\
<p>JavaScript et réseau coupés : <img src=https://example.com/x.png alt=distante></p>\n\
<script>document.body.style.background = 'red';</script>\n</body></html>\n";
const SAMPLE_CSS: &str = "body { font-family: sans-serif; margin: 40px; \
background: #f6f2ea; color: #222; } h1 { color: #2a5bb0; } \
img { max-width: 100%; border-radius: 12px; }";

/// Un modèle 3D de démonstration (GLB) : un anneau à facettes, ses couleurs
/// portées par ses sommets.
fn sample_glb() -> Vec<u8> {
    use std::f32::consts::TAU;
    const TOUR: u16 = 36;
    const TUBE: u16 = 14;
    let (mut positions, mut couleurs, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..TOUR {
        let (sa, ca) = (TAU * f32::from(i) / f32::from(TOUR)).sin_cos();
        for j in 0..TUBE {
            let (sb, cb) = (TAU * f32::from(j) / f32::from(TUBE)).sin_cos();
            let r = 1.0 + 0.42 * cb;
            for x in [r * ca, 0.42 * sb, -r * sa] {
                positions.extend(x.to_le_bytes());
            }
            for x in [0.15 + 0.35 * (1.0 + ca), 0.35, 0.3 + 0.35 * (1.0 + sa)] {
                couleurs.extend(x.to_le_bytes());
            }
            let s = |i: u16, j: u16| (i % TOUR) * TUBE + j % TUBE;
            let (a, b, c, d) = (s(i, j), s(i + 1, j), s(i, j + 1), s(i + 1, j + 1));
            for k in [a, b, c, c, b, d] {
                indices.extend(k.to_le_bytes());
            }
        }
    }
    let (n, k) = (positions.len(), indices.len());
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"COLOR_0":1}},"indices":2}}]}}],
"buffers":[{{"byteLength":{total}}}],"bufferViews":[{{"buffer":0,"byteLength":{n}}},
{{"buffer":0,"byteOffset":{n},"byteLength":{n}}},{{"buffer":0,"byteOffset":{suite},"byteLength":{k}}}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":{sommets},"type":"VEC3"}},
{{"bufferView":1,"componentType":5126,"count":{sommets},"type":"VEC3"}},
{{"bufferView":2,"componentType":5123,"count":{coins},"type":"SCALAR"}}]}}"#,
        total = 2 * n + k,
        suite = 2 * n,
        sommets = n / 12,
        coins = k / 2,
    )
    .into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let bin = [positions, couleurs, indices].concat();
    let mot = |n: usize| (n as u32).to_le_bytes();
    let mut out = b"glTF".to_vec();
    out.extend(mot(2));
    out.extend(mot(28 + json.len() + bin.len()));
    out.extend(mot(json.len()));
    out.extend(b"JSON");
    out.extend(json);
    out.extend(mot(bin.len()));
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

/// Un PDF d'une page A5, un titre et deux lignes, à la table de renvois
/// calculée.
fn sample_pdf() -> Vec<u8> {
    let content = "BT /F1 28 Tf 60 500 Td (Coup d'oeil) Tj /F1 14 Tf 0 -40 Td \
                   (La premiere page d'un PDF, sans l'ouvrir.) Tj 0 -22 Td \
                   (Espace ou Echap referme, Entree ouvre.) Tj ET";
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 420 595] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objs.len() + 1
    ));
    for o in offsets {
        pdf.push_str(&format!("{o:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objs.len() + 1
    ));
    pdf.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panorama::modules::streamdeck;

    fn scene(name: &str) -> usize {
        SCENES
            .iter()
            .position(|s| *s == name)
            .expect("scène connue")
    }

    /// Un message du Panorama, comme la fenêtre d'aperçu le lui rend.
    fn send(p: &mut Preview, m: panorama::PMsg) {
        let _ = p.update(PreviewMsg::Ui(Box::new(Msg::Panorama(m))));
    }

    /// Dans l'aperçu, un réglage posé depuis le panneau d'un module
    /// s'enregistre sans toucher au reste : les réglages en cours y sont
    /// amorcés depuis la configuration de la scène, comme au chargement chez
    /// le démon. Sans cela, la touche posée (la ville enregistrée), le
    /// Panorama reprenait sa composition par défaut sous le panneau.
    #[test]
    fn enregistrer_du_panneau_garde_le_panorama_de_la_scene() {
        let (mut p, _) = Preview::boot(None, Size::new(2560.0, 720.0));
        p.scene = scene("panorama-streamdeck-reglages");
        p.set_scene();
        let before = p.app.cfg.general.panorama.clone();
        assert_eq!(before.design.shortcut_profile, "audio");
        assert!(
            p.app.panorama.split.is_some(),
            "la zone d'accueil du côte à côte"
        );
        assert_eq!(
            streamdeck::keys(&p.app.cfg).len(),
            18,
            "les touches de la scène"
        );
        assert!(
            p.app.settings.panorama.is_none(),
            "rien d'amorcé dans l'aperçu"
        );

        send(
            &mut p,
            panorama::PMsg::StreamDeckDraft(2, "hyprdesk lock".into()),
        );
        send(&mut p, panorama::PMsg::StreamDeckSave);

        // La touche est posée, le panneau refermé…
        assert_eq!(streamdeck::keys(&p.app.cfg)[2].command, "hyprdesk lock");
        assert!(p.app.panorama.module_sheet.is_none());
        // …et l'écran dessous n'a pas bougé.
        assert_eq!(p.app.cfg.general.panorama, before);
        assert!(p.app.panorama.split.is_some());

        // Même la ville de Météo, depuis son panneau.
        p.scene = scene("panorama-meteo-reglages");
        p.set_scene();
        let before = p.app.cfg.general.panorama.clone();
        assert_eq!(before.design.tiles[0].widget, "meteo");
        send(
            &mut p,
            panorama::PMsg::ModuleSetting("meteo".into(), "city".into(), "Nantes".into()),
        );
        assert_eq!(crate::panorama::modules::meteo::city(&p.app.cfg), "Nantes");
        assert_eq!(p.app.cfg.general.panorama, before);
    }
}
