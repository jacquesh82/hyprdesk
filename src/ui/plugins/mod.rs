//! Paquets de réglages intégrés (built-in packages).
//!
//! Chaque entrée de l'écran Réglages est un paquet autonome : un manifeste
//! ([`PluginInfo`]), ses messages, son état, sa vue et sa mise à jour. La
//! coquille du tiroir (`panel.rs`) ne connaît que ce registre : la navigation
//! se construit depuis [`BUILTIN`], chaque message est routé vers son paquet.
//! Ajouter un paquet : un module ici, une ligne dans `BUILTIN`, une variante
//! dans [`PluginMsg`] et un bras dans `update` / `view`. Conception complète :
//! `docs/PLUGINS.md`.

use iced::{Element, Task};

use super::panel::Panel;
use super::{App, Msg};
use crate::compositeur::Compositeur;

pub mod about;
pub mod accessibility;
pub mod accounts;
pub mod animations;
pub mod apps;
pub mod apptheme;
pub mod assistant;
pub mod autostart;
pub mod avance;
pub mod backup;
pub mod bar;
pub mod bluetooth;
pub mod colors;
pub mod datetime;
pub mod desktop;
pub mod dock;
pub mod effects;
pub mod energy;
pub mod focus;
pub mod history;
pub mod hyprconfig;
pub mod icons;
pub mod index;
pub mod input;
pub mod keys;
pub mod language;
pub mod launcher;
pub mod layouts;
pub mod lock;
pub mod login;
pub mod modules;
pub mod network;
pub mod notifications;
pub mod panorama;
pub mod passwords;
pub mod performance;
#[allow(clippy::module_inception)]
pub mod plugins;
pub mod printers;
pub mod privacy;
pub mod remote;
pub mod screens;
pub mod screensaver;
pub mod screentime;
pub mod share;
pub mod sound;
pub mod storage;
pub mod terminal;
pub mod theme;
pub mod theme_icons;
pub mod users;
pub mod wallpaper;
pub mod widgets;
pub mod windows;
pub mod workspaces;

/// Manifeste d'un paquet de réglages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginInfo {
    /// Identifiant stable (onglet, `hyprdesk settings <id>`).
    pub id: &'static str,
    /// Libellé de la navigation.
    pub label: &'static str,
    /// Icône (nom freedesktop ; glyphe intégré dans `ui/icons.rs`).
    pub icon: &'static str,
    /// Une phrase : ce que le paquet règle.
    pub summary: &'static str,
    /// Livré avec hyprdesk (statut « build-in package »).
    pub builtin: bool,
}

/// Paquets intégrés, dans l'ordre de la navigation ([`GROUPS`]) : la
/// recherche, `hyprdesk config` et le prompt de LYRA suivent le tiroir.
pub const BUILTIN: &[PluginInfo] = &[
    network::INFO,
    bluetooth::INFO,
    energy::INFO,
    notifications::INFO,
    sound::INFO,
    focus::INFO,
    screentime::INFO,
    about::INFO,
    storage::INFO,
    autostart::INFO,
    language::INFO,
    datetime::INFO,
    backup::INFO,
    history::INFO,
    share::INFO,
    remote::INFO,
    theme::INFO,
    apptheme::INFO,
    animations::INFO,
    accessibility::INFO,
    bar::INFO,
    panorama::INFO,
    modules::INFO,
    assistant::INFO,
    launcher::INFO,
    index::INFO,
    privacy::INFO,
    desktop::INFO,
    dock::INFO,
    icons::INFO,
    widgets::INFO,
    apps::INFO,
    terminal::INFO,
    windows::INFO,
    workspaces::INFO,
    layouts::INFO,
    screens::INFO,
    colors::INFO,
    wallpaper::INFO,
    screensaver::INFO,
    lock::INFO,
    passwords::INFO,
    login::INFO,
    users::INFO,
    accounts::INFO,
    input::INFO,
    keys::INFO,
    printers::INFO,
    plugins::INFO,
    performance::INFO,
    hyprconfig::INFO,
];

/// Ce qu'il faut à un compositeur pour qu'un réglage s'y montre.
pub type Capacite = fn(Compositeur) -> bool;

/// Paquets sans objet chez un compositeur, avec ce qu'il leur faut (MLG-800) :
/// ni dans la navigation, ni dans la recherche, ni en ligne de commande.
const SELON_COMPOSITEUR: &[(&str, Capacite)] = &[
    // Le ménage de hyprland.lua, hyprpm et les options brutes de Hyprland.
    ("hyprconfig", Compositeur::menage),
];

/// Le paquet a un objet chez ce compositeur.
fn present_chez(id: &str, c: Compositeur) -> bool {
    SELON_COMPOSITEUR
        .iter()
        .all(|(p, sait)| *p != id || sait(c))
}

/// Le paquet a un objet ici. Demandé pour chaque entrée de la navigation et de
/// la recherche : le compositeur est relevé une fois.
pub fn present(id: &str) -> bool {
    static ICI: std::sync::OnceLock<Compositeur> = std::sync::OnceLock::new();
    present_chez(id, *ICI.get_or_init(crate::compositeur::actuel))
}

/// Les paquets qui ont un objet ici, dans l'ordre des Réglages.
pub fn presents() -> impl Iterator<Item = &'static PluginInfo> {
    BUILTIN.iter().filter(|p| present(p.id))
}

/// Groupe de la navigation des Réglages : titre, paquets dans l'ordre.
pub struct Group {
    pub label: &'static str,
    pub ids: &'static [&'static str],
}

/// Navigation des Réglages, par groupes (chaque paquet dans un seul groupe,
/// libellés uniques) : l'organisation suit la barre latérale des Réglages
/// Système de macOS — réseau d'abord, énergie et notifications, Général,
/// Apparence, Accessibilité, Centre de contrôle, IA, Spotlight,
/// Confidentialité et sécurité, Bureau et Dock, écrans, verrouillage et
/// comptes, clavier, imprimantes — puis ce qui n'a pas d'équivalent macOS
/// (fenêtres tuilées de Hyprland) et, en fin de navigation, la configuration
/// de hyprdesk elle-même. Les volets de macOS sans contenu encore
/// ([`a_venir`]) sont annoncés à leur place : ils se rempliront dans une
/// version future.
pub const GROUPS: &[Group] = &[
    // Les volets réseau de macOS : Wi‑Fi, Bluetooth, Réseau, VPN.
    Group {
        label: "Réseau et Bluetooth",
        ids: &["network", "bt"],
    },
    // Les volets d'attention : Batterie, Notifications, Son, Concentration,
    // Temps d'écran.
    Group {
        label: "Énergie et notifications",
        ids: &["energy", "notifications", "sound", "focus", "screentime"],
    },
    // Le volet Général de macOS : À propos, Stockage, éléments d'ouverture,
    // Langue et région, date et heure, Time Machine, Partage.
    Group {
        label: "Général",
        ids: &[
            "about",
            "storage",
            "autostart",
            "language",
            "datetime",
            "backup",
            "history",
            "share",
            "remote",
        ],
    },
    // Apparence, modules du thème, animations.
    Group {
        label: "Apparence",
        ids: &["theme", "apptheme", "animations"],
    },
    // Accessibilité : volet propre de macOS, entre Apparence et Centre de
    // contrôle ; le contenu est à venir.
    Group {
        label: "Accessibilité",
        ids: &["accessibility"],
    },
    // Centre de contrôle : la barre de menus et ce qui s'y pose (Panorama et
    // ses modules).
    Group {
        label: "Centre de contrôle",
        ids: &["bar", "panorama", "modules"],
    },
    // Apple Intelligence & Siri.
    Group {
        label: "Assistant",
        ids: &["assistant"],
    },
    // Spotlight : le lanceur et l'index de fichiers qui le nourrit.
    Group {
        label: "Spotlight",
        ids: &["launcher", "index"],
    },
    // Confidentialité et sécurité : volet propre de macOS, entre Spotlight
    // et Bureau et Dock ; le contenu est à venir.
    Group {
        label: "Confidentialité et sécurité",
        ids: &["privacy"],
    },
    // Bureau et Dock : le bureau (coins actifs, widgets, icônes), le dock,
    // les applications par défaut.
    Group {
        label: "Bureau et Dock",
        ids: &["desktop", "dock", "icons", "widgets", "apps", "terminal"],
    },
    // macOS range le tuilage dans Bureau et Dock ; le tuilage de Hyprland
    // mérite son groupe.
    Group {
        label: "Fenêtres",
        ids: &["windows", "workspaces", "layouts"],
    },
    // Écrans, fond d'écran puis économiseur d'écran : volets voisins de
    // macOS.
    Group {
        label: "Écrans et fond d’écran",
        ids: &["screens", "colors", "wallpaper", "screensaver"],
    },
    // Écran verrouillé, Touch ID et mot de passe, Utilisateurs et groupes,
    // Comptes Internet — le bloc des comptes de macOS.
    Group {
        label: "Verrouillage et comptes",
        ids: &["lock", "passwords", "login", "users", "accounts"],
    },
    // Clavier, Trackpad, Souris.
    Group {
        label: "Clavier et souris",
        ids: &["input", "keys"],
    },
    // Imprimantes et scanners : dernier volet de la barre latérale de
    // macOS (MLG-488).
    Group {
        label: "Imprimantes et scanners",
        ids: &["printers"],
    },
    // La configuration de hyprdesk elle-même, en fin de navigation.
    Group {
        label: "Configuration",
        ids: &["plugins", "performance", "hyprconfig"],
    },
];

/// Paquets « à venir » : les volets des Réglages Système de macOS sans
/// contenu encore — entrée gris clair dans la navigation, corps [`a_venir`].
/// Quand un volet se remplit, il sort de cette liste en même temps que son
/// module écrit sa vraie page (le test `paquets_a_venir` verrouille la
/// liste).
pub const A_VENIR: &[&str] = &[];

/// Paquets affichés seulement en configuration avancée.
pub const ADVANCED_ONLY: &[&str] = &["share", "hyprconfig"];

/// Onglets affichés seulement en configuration avancée : (paquet, onglet).
///
/// Règle : un onglet fait seulement d'options brutes de Hyprland, de
/// fichiers ou de réglages d'expert est avancé ; sur une page de base, les
/// options brutes de Hyprland sont repliées (`App::hyprset_tab`).
///
/// Un réglage est d'expert (MLG-620) s'il s'exprime en pixels, en
/// millisecondes, en motif ou en commande, s'il affine un réglage déjà
/// présent, s'il dépend du matériel ou d'un cas rare, ou s'il peut casser la
/// session. L'accessibilité et la sécurité restent de base.
pub const ADVANCED_TABS: &[(&str, &str)] = &[
    ("desktop", "modes"),
    ("desktop", "session"),
    ("desktop", "dependances"),
    ("assistant", "services"),
    ("performance", "hyprdesk"),
    ("animations", "courbes"),
    ("layouts", "custom"),
    ("windows", "comportement"),
    ("windows", "groupes"),
    ("input", "peripheriques"),
    ("hyprconfig", "environnement"),
    ("hyprconfig", "plugins"),
    ("hyprconfig", "permissions"),
    ("hyprconfig", "avance"),
    // Carte graphique de rendu (Hyprland, hyprdesk) : MLG-211.
    ("performance", "gpu"),
    // Dimensions, effets et couleurs fines : MLG-620.
    ("bar", "colors"),
    ("launcher", "forme"),
];

/// Options avancées de Hyprland (registre `hyprset`) rangées sous une page
/// existante, là où on les cherche : (paquet, onglet — vide : la page sans
/// onglet —, clé de groupe de `hyprset::GROUPS`). Affichées en configuration
/// avancée seulement.
pub const ADVANCED_PLACES: &[(&str, &str, &str)] = &[
    ("input", "souris", "souris"),
    ("input", "pave", "pave"),
    ("workspaces", "ecrans", "workspaces"),
    ("keys", "ensemble", "raccourcis"),
    ("wallpaper", "", "fond"),
];

/// Options avancées de Hyprland rangées dans la section avancée que la page a
/// déjà, pour n'avoir qu'un repli par onglet (MLG-620) : (clé de groupe de
/// `hyprset::GROUPS`, paquet, onglet, intitulé de la section). La page les
/// affiche elle-même (`App::hyprset_groups`).
pub const MERGED_GROUPS: &[(&str, &str, &str, &str)] = &[
    ("flou", "animations", "effets", "Réglages fins des effets"),
    (
        "veille",
        "lock",
        "veille",
        "Gestion par hyprdesk et réveil par le volume",
    ),
];

/// Sections du registre `hyprset` repliées dans la page d'un paquet, chacune
/// derrière un triangle de divulgation (`App::hyprset_folded`, HIG LAY-01) :
/// (clé de groupe de `hyprset::GROUPS`, paquet, onglet).
pub const FOLDED_GROUPS: &[(&str, &str, &str)] = &[
    ("fenetres-details", "windows", "apparence"),
    ("curseur", "input", "curseur"),
    ("gestes", "input", "gestes"),
];

/// Couleur des repères de la configuration avancée (fiole, pastille,
/// point et compte dans le menu) : distincte de l'accent et de l'orange des
/// avertissements.
pub const ADV_COLOR: iced::Color = iced::Color::from_rgb(0.545, 0.914, 0.992);

/// Icône de la configuration avancée (fiole), dans la couleur donnée.
pub fn adv_glyph<'a>(size: f32, color: iced::Color) -> Element<'a, Msg> {
    match super::icons::get("hyprdesk-advanced") {
        Some(handle) => iced::widget::svg(handle)
            .width(size)
            .height(size)
            .style(move |_, _| iced::widget::svg::Style { color: Some(color) })
            .into(),
        None => iced::widget::Space::new().width(0).height(0).into(),
    }
}

/// Repère d'un paquet ou d'un onglet avancé : la fiole en cyan.
pub fn adv_icon<'a>(size: f32) -> Element<'a, Msg> {
    adv_glyph(size, ADV_COLOR)
}

/// Sources des paquets, pour compter leurs sections avancées
/// (`self.adv(…)`, repliées derrière un triangle) ; un fichier qui en contient
/// doit y figurer (test).
const ADV_SOURCES: &[(&str, &str)] = &[
    ("animations", include_str!("animations.rs")),
    ("animations", include_str!("effects.rs")),
    ("apps", include_str!("apps.rs")),
    ("assistant", include_str!("assistant.rs")),
    ("backup", include_str!("backup.rs")),
    ("bar", include_str!("bar.rs")),
    ("colors", include_str!("colors.rs")),
    ("desktop", include_str!("desktop.rs")),
    ("index", include_str!("index.rs")),
    ("input", include_str!("input.rs")),
    ("keys", include_str!("keys.rs")),
    ("launcher", include_str!("launcher.rs")),
    ("layouts", include_str!("layouts.rs")),
    ("lock", include_str!("lock.rs")),
    ("panorama", include_str!("panorama.rs")),
    ("panorama", include_str!("panorama/design.rs")),
    ("modules", include_str!("panorama/modules.rs")),
    ("performance", include_str!("performance.rs")),
    ("plugins", include_str!("plugins.rs")),
    ("screens", include_str!("screens.rs")),
    ("theme", include_str!("theme.rs")),
    ("widgets", include_str!("widgets.rs")),
    ("windows", include_str!("windows.rs")),
    ("windows", include_str!("windows/style.rs")),
    ("windows", include_str!("../hyprlists.rs")),
    ("workspaces", include_str!("workspaces.rs")),
];

/// Sections avancées écrites dans un source (hors tests).
fn adv_calls(src: &str) -> usize {
    src.split("#[cfg(test)]")
        .next()
        .unwrap_or("")
        .matches("self.adv(")
        .count()
}

/// Nombre de réglages avancés d'un paquet : onglets avancés, sections
/// d'options de Hyprland ajoutées à ses pages ou repliées dans ses pages de
/// base (`FOLDED_GROUPS`), sections repliées écrites dans ses sources.
pub fn adv_count(id: &str) -> usize {
    let folded = FOLDED_GROUPS.iter().filter(|(_, p, _)| *p == id).count();
    let tabs = tabs(id)
        .iter()
        .filter(|(t, _)| ADVANCED_TABS.contains(&(id, *t)))
        .count();
    let places = ADVANCED_PLACES.iter().filter(|(p, _, _)| *p == id).count();
    let sections: usize = ADV_SOURCES
        .iter()
        .filter(|(p, _)| *p == id)
        .map(|(_, s)| adv_calls(s))
        .sum();
    tabs + places + folded + sections
}

/// Intitulés des sections avancées écrites dans un source (hors tests) :
/// ceux donnés en littéral simple.
fn adv_titles(src: &str) -> Vec<String> {
    let body = src.split("#[cfg(test)]").next().unwrap_or("");
    body.match_indices("self.adv(")
        .filter_map(|(i, call)| {
            let start = i + call.len();
            let start = start + body[start..].len() - body[start..].trim_start().len();
            super::settings_search::literal(body, start).map(|(t, _)| t)
        })
        .collect()
}

/// Un endroit que la configuration de base masque : son identifiant (onglet,
/// ou intitulé de la section) et son libellé (français ; traduit à l'affichage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hidden {
    pub id: &'static str,
    pub label: &'static str,
}

/// Ce que la configuration de base masque dans un paquet : onglets avancés,
/// puis sections repliées. Relu une fois.
pub fn adv_hidden(id: &str) -> &'static [Hidden] {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static HIDDEN: LazyLock<HashMap<&'static str, Vec<Hidden>>> = LazyLock::new(|| {
        let same = |t: &'static str| Hidden { id: t, label: t };
        BUILTIN
            .iter()
            .map(|p| {
                let mut v: Vec<Hidden> = tabs(p.id)
                    .iter()
                    .filter(|(t, _)| ADVANCED_TABS.contains(&(p.id, *t)))
                    .map(|(id, label)| Hidden { id, label })
                    .collect();
                for (_, src) in ADV_SOURCES.iter().filter(|(pkg, _)| *pkg == p.id) {
                    v.extend(adv_titles(src).into_iter().map(|t| same(t.leak())));
                }
                v.extend(avance::hypr_folds(p.id).map(|(title, _)| same(title)));
                let mut seen = std::collections::HashSet::new();
                v.retain(|h| seen.insert(h.id));
                (p.id, v)
            })
            .collect()
    });
    HIDDEN.get(id).map_or(&[], Vec::as_slice)
}

/// Clé d'une section dépliable : « paquet · onglet · titre ».
pub fn adv_key(pkg: &str, tab: &str, title: &str) -> String {
    format!("{pkg}\u{1}{tab}\u{1}{title}")
}

/// Pastille « Avancé » en tête d'une page ou d'un onglet avancé.
pub fn adv_badge<'a>(font: iced::Font) -> Element<'a, Msg> {
    use iced::widget::container;
    let ink = iced::Color::from_rgb8(0x14, 0x14, 0x1c);
    container(
        iced::widget::row![
            adv_glyph(12.0, ink),
            crate::i18n::text("Avancé")
                .font(font)
                .size(crate::ui::tokens::ts(11.0))
                .color(ink),
        ]
        .spacing(4)
        .align_y(iced::Alignment::Center),
    )
    .padding([2, 8])
    .style(|_| container::Style {
        background: Some(ADV_COLOR.into()),
        border: iced::Border::default().rounded(999),
        ..Default::default()
    })
    .into()
}

/// Paquet ou onglet réservé à la configuration avancée.
pub fn is_advanced(id: &str, tab: Option<&str>) -> bool {
    ADVANCED_ONLY.contains(&id) || tab.is_some_and(|t| ADVANCED_TABS.contains(&(id, t)))
}

/// Le paquet est affiché (configuration de base ou avancée).
pub fn visible(id: &str, advanced: bool) -> bool {
    advanced || !ADVANCED_ONLY.contains(&id)
}

/// Onglets d'un paquet en configuration de base ou avancée, sans ce qui reste
/// visible parce que modifié ou cherché (`App::subtabs_shown`).
#[cfg(test)]
pub fn visible_tabs(id: &str, advanced: bool) -> Vec<SubTab> {
    tabs(id)
        .iter()
        .filter(|(t, _)| advanced || !ADVANCED_TABS.contains(&(id, *t)))
        .copied()
        .collect()
}

/// Onglet d'un paquet : (identifiant stable, libellé).
pub type SubTab = (&'static str, &'static str);

/// Onglets d'un paquet chargé (aucun : une seule page). Chaque paquet
/// concerné déclare les siens dans sa constante `TABS`.
pub fn tabs(id: &str) -> &'static [SubTab] {
    match id {
        "desktop" => desktop::TABS,
        "keys" => keys::TABS,
        "theme" => theme::TABS,
        "screens" => screens::TABS,
        "dock" => dock::TABS,
        "launcher" => launcher::TABS,
        "bar" => bar::TABS,
        "panorama" => panorama::TABS,
        "workspaces" => workspaces::TABS,
        "layouts" => layouts::TABS,
        "animations" => animations::TABS,
        "windows" => windows::TABS,
        "performance" => performance::TABS,
        "widgets" => widgets::TABS,
        "lock" => lock::TABS,
        "input" => input::TABS,
        "autostart" => autostart::TABS,
        "assistant" => assistant::TABS,
        "hyprconfig" => hyprconfig::TABS,
        "storage" => storage::TABS,
        "backup" => backup::TABS,
        _ => &[],
    }
}

/// Onglet d'un paquet désigné en ligne de commande (`bureau/raccourcis`) :
/// identifiant ou libellé, sans casse ni accents.
pub fn find_tab(pkg: &str, name: &str) -> Option<&'static str> {
    let fold = |s: &str| {
        s.to_lowercase()
            .chars()
            .map(|c| match c {
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'à' | 'â' => 'a',
                'î' | 'ï' => 'i',
                'ô' => 'o',
                'û' | 'ù' => 'u',
                'ç' => 'c',
                other => other,
            })
            .collect::<String>()
    };
    let want = fold(name.trim());
    // Onglets renommés : l'ancien nom mène au nouveau.
    let want = match (pkg, want.as_str()) {
        ("theme", "effets" | "effects") => "transparence".to_string(),
        ("dock", "epinglees" | "pinned") => "modules".to_string(),
        _ => want,
    };
    tabs(pkg)
        .iter()
        .find(|(id, label)| {
            // Identifiant, libellé français ou anglais (`bureau/raccourcis`, `desktop/shortcuts`).
            fold(id) == want
                || fold(label) == want
                || fold(crate::i18n::tr_in(crate::i18n::Lang::En, label)) == want
        })
        .map(|(id, _)| *id)
}

impl App {
    /// Onglet affiché d'un paquet : le dernier choisi, sinon le premier.
    pub(in crate::ui) fn subtab(&self, pkg: &str) -> &'static str {
        let t = self.subtabs_shown(pkg);
        self.subtabs
            .get(pkg)
            .copied()
            .filter(|s| t.iter().any(|(id, _)| id == s))
            .or_else(|| t.first().map(|(id, _)| *id))
            .unwrap_or("")
    }

    /// Configuration avancée : tous les détails de l'écran Réglages.
    pub(in crate::ui) fn advanced(&self) -> bool {
        self.cfg.general.advanced_settings
    }

    /// Pied d'un volet en configuration de base : ce qui y est masqué, et le
    /// bouton qui l'affiche. Rien si le volet n'a pas d'avancé (MLG-620).
    fn adv_footer<'a>(&self, id: &str) -> Option<Element<'a, Msg>> {
        use iced::widget::{button, column, row};
        /// Intitulés nommés ; au-delà, « … ».
        const NAMED: usize = 4;
        // Ce qui est affiché quand même (modifié, cherché) n'est plus masqué.
        let mut hidden: Vec<&Hidden> = adv_hidden(id)
            .iter()
            .filter(|h| !self.adv_visible(id, h.id))
            .collect();
        // La section de l'onglet affiché d'abord : c'est elle qu'on cherche là.
        let here = self.subtab(id);
        hidden.sort_by_key(|h| crate::ui::settings_search::fold_tab(id, h.id) != Some(here));
        if hidden.is_empty() {
            return None;
        }
        let mut names: Vec<&str> = hidden
            .iter()
            .take(NAMED)
            .map(|h| crate::i18n::tr(h.label))
            .collect();
        if hidden.len() > NAMED {
            names.push("…");
        }
        let dim = self.ink().dim;
        Some(
            column![
                iced::widget::text(crate::tr!(
                    "Réglages avancés de ce volet : {l}",
                    l = names.join(" · ")
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
                .width(iced::Length::Fill),
                self.focusable(
                    button(
                        row![
                            adv_icon(13.0),
                            crate::i18n::text("Afficher les réglages avancés")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        ]
                        .spacing(6)
                        .align_y(iced::Alignment::Center),
                    )
                    .padding([5, 12])
                    .style(button::secondary)
                    .on_press(Msg::Panel(super::panel::PanelMsg::Advanced(true))),
                ),
            ]
            .spacing(8)
            .into(),
        )
    }

    /// Section avancée : triangle de divulgation intitulé, replié par défaut,
    /// qui déploie son contenu dans la page (HIG LAY-01). Le contenu est une
    /// fermeture, appelée seulement déplié : ce qui n'est pas dessiné ne se
    /// construit pas et n'entre pas dans l'arbre d'accessibilité (ACC-01). Sans la
    /// configuration avancée : rien, sans laisser d'espace dans la colonne.
    /// Pendant une recherche, la section est dépliée : ses correspondances
    /// surlignées doivent se voir.
    pub(in crate::ui) fn adv<'a, E>(&self, title: &str, e: impl FnOnce() -> E) -> Element<'a, Msg>
    where
        E: Into<Element<'a, Msg>>,
    {
        use iced::widget::{button, column, container, row, text};
        // Les intitulés d'une page sont uniques.
        let (pkg, tab) = self
            .panel
            .as_ref()
            .map_or(("", ""), |p| (p.tab, self.subtab(p.tab)));
        if !self.adv_visible(pkg, title) {
            return iced::widget::Space::new().width(0).height(0).into();
        }
        let key = adv_key(pkg, tab, title);
        let searching = self
            .panel
            .as_ref()
            .is_some_and(|p| !p.search.trim().is_empty());
        let open = searching || self.adv_open.contains(&key);
        let ink = self.ink();
        // Le triangle pointe vers l'intérieur replié, vers le bas déplié.
        let mut label = row![
            text(if open { "▾" } else { "▸" })
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.fg)
                .width(iced::Length::Fixed(12.0)),
            self.marked(crate::i18n::tr(title), 13, ink.fg, self.font),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        // Affichée malgré la configuration de base : la fiole le dit, et le
        // mot si c'est parce qu'un réglage y est modifié (MLG-620).
        if !self.advanced() {
            label = label.push(adv_icon(13.0));
            if self.adv_mark(pkg, title) == Some(true) {
                label = label.push(
                    crate::i18n::text("modifié")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(11.0))
                        .color(ink.dim),
                );
            }
        }
        let head: Element<'_, Msg> = button(label)
            .padding([2, 4])
            .style(button::text)
            .on_press(Msg::Panel(super::panel::PanelMsg::AdvToggle(key)))
            .into();
        // Arbre d'accessibilité (HIG ACC-01) : le triangle, déposé avant
        // le contenu ; replié, le contenu n'est pas dessiné, donc absent.
        let noted = self.a11y_note(|| {
            use crate::a11y::model::{Node, Role, State};
            let n = Node::new(Role::ToggleButton, crate::i18n::tr(title))
                .key(format!("adv:{title}"))
                .state(State::Expandable)
                .state(State::Focusable);
            if open { n.state(State::Expanded) } else { n }
        });
        self.a11y_bound();
        if !open {
            return crate::ui::accessible::keep(noted, head);
        }
        // Le contenu se déploie sous le libellé, en retrait du triangle :
        // construit seulement déplié.
        let body: Element<'a, Msg> = column![
            head,
            container(e()).padding(iced::Padding {
                left: 24.0,
                ..iced::Padding::ZERO
            })
        ]
        .spacing(8)
        .into();
        crate::ui::accessible::keep(noted, body)
    }

    /// Suppression en deux temps : « × », puis « Supprimer ? » (armé) qui
    /// confirme. Le même message arme puis confirme ; le paquet retient
    /// l'élément armé.
    pub(in crate::ui) fn delete_button<'a>(&self, armed: bool, msg: Msg) -> Element<'a, Msg> {
        use iced::widget::button;
        let warn = crate::ui::tone::danger();
        let fg = super::color(self.cfg.general.theme.fg, 1.0);
        // Au repos, le glyphe de fermeture du jeu (HIG ICO-07) ; armé, la question.
        let content: Element<'_, Msg> = if armed {
            crate::i18n::text(crate::i18n::tr("Supprimer ?"))
                .font(self.font)
                .size(12.0)
                .into()
        } else {
            crate::ui::icons::glyph("window-close", 14.0, fg).expect("glyphe de fermeture")
        };
        let b = button(content)
            .padding(if armed { [3, 10] } else { [4, 8] })
            .on_press(msg)
            .style(move |_, status| button::Style {
                background: Some(
                    if armed {
                        iced::Color { a: 0.85, ..warn }
                    } else if matches!(status, button::Status::Hovered) {
                        iced::Color { a: 0.25, ..warn }
                    } else {
                        iced::Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: if armed { iced::Color::BLACK } else { fg },
                border: iced::Border::default().rounded(999),
                ..Default::default()
            });
        // Glyphe seul : une infobulle nomme l'action (HIG LAY-12) ; armé, le
        // bouton porte déjà sa question.
        // L'enveloppe de focus au-dehors (HIG ENT-01) : armé ou non, la
        // même commande garde le focus.
        let control: Element<'a, Msg> = if armed {
            b.into()
        } else {
            iced::widget::tooltip(
                b,
                crate::i18n::text("Supprimer").font(self.font),
                iced::widget::tooltip::Position::Bottom,
            )
            .into()
        };
        self.focusable(control)
    }

    /// L'onglet `tab` du paquet `pkg` est affiché.
    pub(in crate::ui) fn on_subtab(&self, pkg: &str, tab: &str) -> bool {
        self.subtab(pkg) == tab
    }
}

/// Paquet d'identifiant donné (ou d'alias de ligne de commande).
pub fn find(id: &str) -> Option<&'static PluginInfo> {
    let id = match id {
        "bureau" => "desktop",
        "raccourcis" | "shortcuts" | "touches" | "binds" | "keybinds" | "keys" => "keys",
        "icones" | "icônes" => "icons",
        "fond" => "wallpaper",
        "barre" => "bar",
        "bandeau" | "edge" | "tactile" | "touch" | "ecran-tactile" | "écran-tactile" => "panorama",
        // Ancien paquet Effets : onglet Animations → Bureau.
        "effets" | "effects" | "transitions" => "animations",
        "thème" | "themes" | "thèmes" | "couleurs" | "apparence" => "theme",
        "kitty"
        | "theme-apps"
        | "thème-applications"
        | "modules-theme"
        | "modules-thème"
        | "theme-modules" => "apptheme",
        "ecrans" | "écrans" => "screens",
        "couleurs-ecrans" | "couleurs-écrans" | "calibration" | "gamma" | "icc" | "mire" => {
            "colors"
        }
        "lanceur" | "apps-launcher" => "launcher",
        "layout" | "tiling" | "agencement" | "agencements" => "layouts",
        "fx" | "animation" | "anim" => "animations",
        "perf" | "performances" | "rendu" | "gpu" | "cpu" => "performance",
        "applications" | "defaults" => "apps",
        "hyprland" | "hyprland.lua" | "menage" | "ménage" | "conflits" => "hyprconfig",
        "historique" | "history" | "rollback" | "retour" => "history",
        "demarrage"
        | "démarrage"
        | "demarrage-automatique"
        | "démarrage-automatique"
        | "exec-once"
        | "startup" => "autostart",
        "extensions" | "paquets" => "plugins",
        "ia" | "ai" | "lyra" | "smartui" | "services-ia" => "assistant",
        "partage" | "export" | "import" => "share",
        "distance" | "bureau-distant" | "bureau-à-distance" | "prise-en-main" | "vnc"
        | "wayvnc" | "rustdesk" | "remote-desktop" => "remote",
        "a-propos" | "à-propos" | "apropos" | "version" | "info" => "about",
        "verrouillage" | "verrou" => "lock",
        "son" | "audio" | "volume" => "sound",
        "reseau" | "réseau" | "wifi" | "wi-fi" | "vpn" => "network",
        "bluetooth" => "bt",
        "energie" | "énergie" | "power" | "batterie" => "energy",
        "hue" | "lumieres" | "lumières" | "lights" | "philips-hue" | "notes" | "meteo"
        | "météo" | "weather" | "module" | "streamdeck" | "stream-deck" | "stream" | "deck"
        | "youtube" | "chaine" | "chaîne" => "modules",
        "installes" | "installés" | "installed" => "plugins",
        "date" | "heure" | "date-heure" | "time" | "fuseau" => "datetime",
        "notification" => "notifications",
        "clavier" | "souris" | "keyboard" | "mouse" | "touchpad" | "pave" | "pavé" | "entrees"
        | "entrées" => "input",
        "connexion" | "ecran-connexion" | "écran-connexion" | "greeter" | "greetd" | "gdm"
        | "display-manager" => "login",
        "mots-de-passe" | "mdp" | "mymfa" | "trousseau" | "keyring" | "2fa" => "passwords",
        "concentration" | "dnd" | "ne-pas-deranger" => "focus",
        "screen-time" | "temps-ecran" => "screentime",
        "securite" | "security" | "permissions" => "privacy",
        "a11y" | "accessibilite" => "accessibility",
        "economiseur" | "saver" => "screensaver",
        "compte" | "utilisateur" | "utilisateurs" => "users",
        "goa" | "internet" => "accounts",
        "hyprterm" | "console" | "shell" => "terminal",
        "imprimante" | "cups" => "printers",
        "disque" | "stockage" => "storage",
        "langue" | "region" | "locale" => "language",
        "sauvegarde" | "sauvegardes" | "backups" | "restic" | "time-machine" => "backup",
        other => other,
    };
    presents().find(|p| p.id == id)
}

/// Message d'un paquet, enveloppé dans `PanelMsg::Plugin`.
#[derive(Debug, Clone)]
pub enum PluginMsg {
    Desktop(desktop::Msg),
    Keys(keys::Msg),
    Icons(icons::Msg),
    Dock(dock::Msg),
    Launcher(launcher::Msg),
    Index(index::Msg),
    Apps(apps::Msg),
    Assistant(assistant::Msg),
    Plugins(plugins::Msg),
    Share(share::Msg),
    Remote(remote::Msg),
    Terminal(terminal::Msg),
    Lock(lock::Msg),
    Screensaver(screensaver::Msg),
    Wallpaper(wallpaper::Msg),
    Widgets(widgets::Msg),
    Bar(bar::Msg),
    Screens(screens::Msg),
    Windows(windows::style::Msg),
    Workspaces(workspaces::Msg),
    Layouts(layouts::Msg),
    Animations(animations::Msg),
    Performance(performance::Msg),
    Sound(sound::Msg),
    Energy(energy::Msg),
    Network(network::Msg),
    Bluetooth(bluetooth::Msg),
    DateTime(datetime::Msg),
    Notifications(notifications::Msg),
    Focus(focus::Msg),
    Input(input::Msg),
    Autostart(autostart::Msg),
    HyprConfig(hyprconfig::Msg),
    Colors(colors::Msg),
    Login(login::Msg),
    Passwords(passwords::Msg),
    Backup(backup::Msg),
    Effects(effects::Msg),
    Theme(theme::Msg),
    AppTheme(apptheme::Msg),
    About(about::Msg),
    Panorama(panorama::Msg),
    Storage(storage::Msg),
    Language(language::Msg),
    Accessibility(accessibility::Msg),
    Privacy(privacy::Msg),
    ScreenTime(screentime::Msg),
    Users(users::Msg),
    Accounts(accounts::Msg),
    Printers(printers::Msg),
}

pub(in crate::ui) fn update(app: &mut App, m: PluginMsg) -> Task<Msg> {
    match m {
        PluginMsg::Desktop(m) => app.desktop_update(m),
        PluginMsg::Keys(m) => app.keys_update(m),
        PluginMsg::Icons(m) => app.icons_update(m),
        PluginMsg::Dock(m) => app.dock_update(m),
        PluginMsg::Launcher(m) => app.launcher_update(m),
        PluginMsg::Index(m) => app.index_update(m),
        PluginMsg::Apps(m) => app.apps_update(m),
        PluginMsg::Assistant(m) => app.assistant_update(m),
        PluginMsg::Plugins(m) => app.plugins_update(m),
        PluginMsg::Share(m) => app.share_update(m),
        PluginMsg::Remote(m) => app.remote_update(m),
        PluginMsg::Terminal(m) => app.terminal_update(m),
        PluginMsg::Lock(m) => app.lock_update(m),
        PluginMsg::Screensaver(m) => app.screensaver_update(m),
        PluginMsg::Wallpaper(m) => app.wallpaper_update(m),
        PluginMsg::Widgets(m) => app.widgets_update(m),
        PluginMsg::Bar(m) => app.bar_update(m),
        PluginMsg::Screens(m) => app.screens_update(m),
        PluginMsg::Windows(m) => app.windows_update(m),
        PluginMsg::Workspaces(m) => app.workspaces_update(m),
        PluginMsg::Layouts(m) => app.layouts_update(m),
        PluginMsg::Animations(m) => app.animations_update(m),
        PluginMsg::Performance(m) => app.performance_update(m),
        PluginMsg::Sound(m) => app.sound_update(m),
        PluginMsg::Energy(m) => app.energy_update(m),
        PluginMsg::Network(m) => app.network_update(m),
        PluginMsg::Bluetooth(m) => app.bluetooth_update(m),
        PluginMsg::DateTime(m) => app.datetime_update(m),
        PluginMsg::Notifications(m) => app.notifications_update(m),
        PluginMsg::Focus(m) => app.focus_update(m),
        PluginMsg::Accessibility(m) => app.accessibility_update(m),
        PluginMsg::Privacy(m) => app.privacy_update(m),
        PluginMsg::ScreenTime(m) => app.screentime_update(m),
        PluginMsg::Users(m) => app.users_update(m),
        PluginMsg::Accounts(m) => app.accounts_update(m),
        PluginMsg::Printers(m) => app.printers_update(m),
        PluginMsg::Input(m) => app.input_update(m),
        PluginMsg::Autostart(m) => app.autostart_update(m),
        PluginMsg::HyprConfig(m) => app.hyprconfig_update(m),
        PluginMsg::Colors(m) => app.colors_update(m),
        PluginMsg::Login(m) => app.login_update(m),
        PluginMsg::Passwords(m) => app.passwords_update(m),
        PluginMsg::Backup(m) => app.backup_update(m),
        PluginMsg::Effects(m) => app.effects_update(m),
        PluginMsg::Theme(m) => app.theme_update(m),
        PluginMsg::Language(m) => app.language_update(m),
        PluginMsg::AppTheme(m) => app.apptheme_update(m),
        PluginMsg::About(m) => app.about_update(m),
        PluginMsg::Panorama(m) => app.panorama_settings_update(m),
        PluginMsg::Storage(m) => app.storage_update(m),
    }
}

pub(in crate::ui) fn view<'a>(app: &'a App, p: &'a Panel, id: &str) -> Element<'a, Msg> {
    let tab = app.subtab(id);
    let mut page = page(app, p, id);
    // Page ou onglet avancé : pastille en tête.
    if is_advanced(id, Some(tab)) {
        page = iced::widget::column![adv_badge(app.font), page]
            .spacing(10)
            .into();
    }
    let extra: Vec<&str> = ADVANCED_PLACES
        .iter()
        .filter(|(pkg, t, _)| *pkg == id && (t.is_empty() || *t == tab))
        .map(|(_, _, k)| *k)
        .collect();
    // En configuration de base, `adv` n'y montre que ce qui est modifié.
    if !extra.is_empty() {
        let mut col = iced::widget::column![page].spacing(14);
        for k in extra {
            col = col.push(app.hyprset_folded(k));
        }
        page = col.into();
    }
    if app.advanced() {
        return page;
    }
    match app.adv_footer(id) {
        Some(foot) => iced::widget::column![page, foot].spacing(22).into(),
        None => page,
    }
}

/// Le corps commun des paquets « à venir » : un volet des Réglages Système
/// de macOS sans contenu encore — un bandeau qui le dit, puis ce que le
/// paquet couvrira. Chacun se remplit dans une version future : le module du
/// paquet remplace simplement l'appel par sa vraie page.
// Depuis MLG-489, plus aucun volet n'est annoncé (`A_VENIR` vide) : le
// gabarit reste pour le prochain.
#[allow(dead_code)]
pub(in crate::ui) fn a_venir<'a>(app: &'a App, points: &'a [&'static str]) -> Element<'a, Msg> {
    let dim = app.ink().dim;
    let mut col = iced::widget::column![
        crate::i18n::text("Ce volet arrive dans une version future de hyprdesk.")
            .font(app.font)
            .size(crate::ui::tokens::ts(13.0))
            .color(dim)
            .width(iced::Length::Fill),
        app.section("Ce qu'il couvrira"),
    ]
    .spacing(10);
    for point in points {
        col = col.push(
            iced::widget::text(format!("·  {}", crate::i18n::tr(point)))
                .font(app.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
                .width(iced::Length::Fill),
        );
    }
    col.into()
}

fn page<'a>(app: &'a App, p: &'a Panel, id: &str) -> Element<'a, Msg> {
    match id {
        "icons" => app.tab_icons(p),
        "keys" => app.keys_page(),
        "dock" => app.dock_page(),
        "launcher" => app.launcher_page(),
        "index" => app.index_page(),
        "apps" => app.apps_page(),
        "assistant" => app.assistant_page(),
        "plugins" => app.plugins_page(),
        "about" => app.about_page(),
        "share" => app.share_page(),
        "remote" => app.remote_page(),
        "terminal" => app.terminal_page(),
        "lock" => app.lock_page(),
        "wallpaper" => app.tab_wallpaper(p),
        "widgets" => app.tab_widgets(p),
        "modules" => app.modules_page(),
        "bar" => app.tab_bar(),
        "panorama" => app.panorama_page(),
        "screens" => app.tab_screens(),
        "workspaces" => app.tab_workspaces(p),
        "layouts" => app.layouts_page(),
        "windows" => app.windows_page(),
        "animations" => app.animations_page(),
        "performance" => app.performance_page(),
        "sound" => app.sound_page(),
        "energy" => app.energy_page(),
        "network" => app.network_page(),
        "bt" => app.bluetooth_page(),
        "datetime" => app.datetime_page(),
        "notifications" => app.notifications_page(),
        "input" => app.input_page(),
        "autostart" => app.autostart_page(),
        "hyprconfig" => app.hyprconfig_page(),
        "history" => app.hyprconfig_history(),
        "colors" => app.colors_page(),
        "login" => app.login_page(),
        "passwords" => app.passwords_page(),
        "backup" => app.backup_page(),
        "theme" => app.theme_page(),
        "apptheme" => app.apptheme_page(),
        "focus" => app.focus_page(),
        "screentime" => app.screentime_page(),
        "privacy" => app.privacy_page(),
        "accessibility" => app.accessibility_page(),
        "screensaver" => app.screensaver_page(),
        "users" => app.users_page(),
        "accounts" => app.accounts_page(),
        "printers" => app.printers_page(),
        "storage" => app.storage_page(),
        "language" => app.language_page(),
        _ => {
            let (_, ws) = app.panel_ctx().unwrap_or_default();
            app.tab_desktop(&ws)
        }
    }
}

/// Un paquet devient visible : de quoi se remplir (détection, vignettes…).
pub(in crate::ui) fn on_show(app: &mut App, id: &str) -> Task<Msg> {
    match id {
        "desktop" => Task::batch([
            desktop::load_places(),
            desktop::load_hyprbars(app.cfg.general.hyprbars_path.clone()),
        ]),
        "windows" => desktop::load_hyprbars(app.cfg.general.hyprbars_path.clone()),
        "screens" => Task::batch([App::detect_screens(), app.scaling_load()]),
        "panorama" => Task::batch([panorama::load(), panorama::modules::load()]),
        "modules" => panorama::modules::load(),
        "keys" => app.keys_load(),
        "index" => {
            index::init_fields(app);
            index::load()
        }
        "layouts" => Task::batch([
            layouts::load_current(),
            layouts::load_binds(app.config_path.clone()),
        ]),
        "apps" => Task::batch([
            apps::load_system(),
            apps::load_dialog(),
            apps::load_fm(app.cfg.clone(), app.apps.clone()),
            apps::load_permissions(),
        ]),
        "widgets" => app.widgets_tip(),
        "animations" => animations::load_current(),
        "performance" => Task::batch([animations::load_current(), performance::load()]),
        "sound" => sound::load(),
        "energy" => energy::load(),
        "network" => network::load(),
        "bt" => bluetooth::load(),
        "datetime" => datetime::load(),
        "language" => language::load(),
        "notifications" => notifications::load(app),
        "focus" => focus::load(app),
        "accessibility" => accessibility::load(),
        "privacy" => privacy::load(),
        "screentime" => screentime::load_for(app),
        "users" => users::load(),
        "accounts" => accounts::load(),
        "printers" => printers::load(),
        "remote" => remote::load(),
        "terminal" => terminal::load(),
        "input" => input::load(),
        "autostart" => autostart::load(app.config_path.clone()),
        "hyprconfig" => Task::batch([hyprconfig::load(app), hyprconfig::load_hyprpm(app)]),
        "history" => hyprconfig::load_history(app),
        "colors" => colors::load(),
        "workspaces" => workspaces::load_foreign(app.config_path.clone()),
        "login" => login::load(),
        "lock" => lock::load(),
        "passwords" => passwords::load(),
        "backup" => {
            backup::init_fields(app);
            backup::load(app)
        }
        "assistant" => assistant::on_show(app),
        "about" => about::load(app.config_path.clone()),
        "storage" => storage::on_show(app),
        "screensaver" => screensaver::load(),
        "theme" => Task::batch([
            theme::load_library(app.config_path.clone()),
            theme_icons::load(),
            app.text_render_load(),
        ]),
        // Relu à chaque arrivée sur l'onglet : les images ajoutées ou retirées
        // apparaissent (vignettes déjà faites gardées, seules les nouvelles se chargent).
        "wallpaper" => match &app.panel {
            Some(p) => wallpaper::load_images(p.wallpaper.folder.clone()),
            None => Task::none(),
        },
        _ => Task::none(),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn placements_avances_coherents() {
        // Chaque groupe du registre a sa place : un onglet propre ou une page.
        let own = [
            "fenetres",
            "fenetres-details",
            "comportement-fenetres",
            "groupes",
            "curseur",
            "gestes",
            "avance",
            "permissions",
        ];
        for (k, title, _) in crate::hyprset::GROUPS {
            assert!(
                own.contains(k)
                    || ADVANCED_PLACES.iter().any(|(_, _, p)| p == k)
                    || MERGED_GROUPS.iter().any(|(p, ..)| p == k),
                "groupe « {title} » ({k}) sans place"
            );
        }
        for (pkg, tab, _) in ADVANCED_PLACES {
            assert!(BUILTIN.iter().any(|p| p.id == *pkg), "paquet {pkg}");
            assert!(
                tab.is_empty() || tabs(pkg).iter().any(|(t, _)| t == tab),
                "onglet {pkg}/{tab}"
            );
        }
    }

    /// Options brutes de Hyprland : sur un onglet avancé, ou repliées derrière
    /// un triangle sur un onglet de base ; seuls les groupes de base restent
    /// visibles sans la configuration avancée.
    #[test]
    fn options_brutes_marquees_avancees() {
        // Groupe du registre → onglet qui l'affiche, et s'il y est replié.
        let places: &[(&str, &str, &str, bool)] = &[
            ("fenetres", "windows", "apparence", false),
            ("fenetres-details", "windows", "apparence", true),
            ("comportement-fenetres", "windows", "comportement", false),
            ("groupes", "windows", "groupes", false),
            ("curseur", "input", "curseur", true),
            ("gestes", "input", "gestes", true),
            ("avance", "hyprconfig", "avance", false),
            ("permissions", "hyprconfig", "permissions", false),
        ];
        for (k, title, _) in crate::hyprset::GROUPS {
            if ADVANCED_PLACES.iter().any(|(_, _, p)| p == k) {
                continue;
            }
            // Dans une section avancée de la page.
            if let Some((_, pkg, tab, fold)) = MERGED_GROUPS.iter().find(|(g, ..)| g == k) {
                assert!(tabs(pkg).iter().any(|(t, _)| t == tab), "{pkg}/{tab}");
                assert!(adv_hidden(pkg).iter().any(|h| h.id == *fold), "{fold}");
                assert!(
                    ADV_SOURCES
                        .iter()
                        .any(|(p, s)| p == pkg && s.contains(&format!("hyprset_groups(\"{k}\")"))),
                    "{k} : absent de {pkg}"
                );
                continue;
            }
            let (_, pkg, tab, framed) = places
                .iter()
                .find(|(g, ..)| g == k)
                .unwrap_or_else(|| panic!("groupe « {title} » ({k}) sans onglet"));
            assert!(tabs(pkg).iter().any(|(t, _)| t == tab), "{pkg}/{tab}");
            let basic = crate::hyprset::BASIC_GROUPS.contains(k);
            assert!(
                basic || *framed || is_advanced(pkg, Some(tab)),
                "{k} : options brutes sur {pkg}/{tab}, ni avancé ni replié"
            );
            assert!(!(basic && *framed), "{k} : groupe de base replié");
        }
        // Onglets nouveaux de Hyprland : marqués.
        for (p, t) in [
            ("input", "peripheriques"),
            ("hyprconfig", "plugins"),
            ("hyprconfig", "permissions"),
            ("hyprconfig", "environnement"),
            ("animations", "courbes"),
        ] {
            assert!(is_advanced(p, Some(t)), "{p}/{t}");
        }
        // Thème → Surfaces : l'onglet porte l'accessibilité, il reste de base ;
        // matériau et opacité de chaque surface y sont repliés (MLG-620).
        assert!(!is_advanced("theme", Some("transparence")));
        // Ancien paquet Effets : Animations → Bureau ; ancien onglet Thème → Effets.
        assert_eq!(find("effets").map(|p| p.id), Some("animations"));
        assert_eq!(find_tab("theme", "effets"), Some("transparence"));
        assert!(BUILTIN.iter().all(|p| p.id != "effects"));
    }

    /// Chaque fichier de paquet qui replie une section avancée est compté.
    #[test]
    fn sections_avancees_comptees() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let mut files = Vec::new();
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        walk(&dir, &mut files);
        let counted: usize = ADV_SOURCES.iter().map(|(_, s)| adv_calls(s)).sum();
        let total: usize = files
            .iter()
            // mod.rs : `adv` lui-même ; ui/hyprset.rs : le repli de
            // `hyprset_tab`, dont les appelants encadrent eux-mêmes ;
            // ui/settings_search.rs : le motif que l'index recherche.
            .filter(|f| {
                !f.ends_with("plugins/mod.rs")
                    && !f.ends_with("ui/hyprset.rs")
                    && !f.ends_with("ui/settings_search.rs")
            })
            .map(|f| adv_calls(&std::fs::read_to_string(f).unwrap()))
            .sum();
        assert_eq!(
            counted, total,
            "un fichier avec self.adv( manque à ADV_SOURCES"
        );
        assert!(adv_count("input") >= 2);
        assert!(icons_ok());
    }

    /// Chaque section avancée est un triangle de divulgation intitulé (HIG
    /// LAY-01) : l'appel donne son titre en littéral, que couvre la
    /// traduction anglaise (`i18n::tests::catalogue_complet`).
    #[test]
    fn sections_avancees_intitulees() {
        for (name, src) in ADV_SOURCES {
            let body = src.split("#[cfg(test)]").next().unwrap_or("");
            for after in body
                .match_indices("self.adv(")
                .map(|(i, _)| body[i + "self.adv(".len()..].trim_start())
            {
                assert!(
                    after.starts_with('\"')
                        || after.starts_with("&crate::tr!(")
                        || after.starts_with("crate::tr!("),
                    "{name} : section avancée sans intitulé littéral : {after}"
                );
            }
        }
    }

    /// Pied de volet (MLG-620) : chaque paquet qui a de l'avancé le nomme ;
    /// un paquet sans avancé n'a pas de pied.
    #[test]
    fn avance_masque_nomme() {
        for p in BUILTIN {
            assert_eq!(
                adv_hidden(p.id).is_empty(),
                adv_count(p.id) == 0,
                "{} : {:?}",
                p.id,
                adv_hidden(p.id)
            );
        }
        for id in ["bar", "launcher", "theme", "backup"] {
            assert!(!adv_hidden(id).is_empty(), "{id} : rien d'avancé");
        }
        assert!(adv_hidden("bar").iter().any(|h| h.label == "Couleurs"));
        assert!(adv_hidden("sound").is_empty());
    }

    /// Les groupes du registre repliés dans une page existent, ne sont pas de
    /// base et se replient sur un onglet de base du paquet.
    #[test]
    fn groupes_replies_coherents() {
        for (k, pkg, tab) in FOLDED_GROUPS {
            assert!(
                crate::hyprset::GROUPS.iter().any(|(g, _, _)| g == k),
                "groupe {k}"
            );
            assert!(
                !crate::hyprset::BASIC_GROUPS.contains(k),
                "{k} : groupe de base replié"
            );
            assert!(
                tabs(pkg).iter().any(|(t, _)| t == tab),
                "onglet {pkg}/{tab}"
            );
            assert!(!is_advanced(pkg, Some(tab)), "{pkg}/{tab} : onglet avancé");
        }
    }

    fn icons_ok() -> bool {
        crate::ui::icons::get("hyprdesk-advanced").is_some()
    }

    #[test]
    fn chaque_paquet_a_son_icone() {
        let missing: Vec<&str> = BUILTIN
            .iter()
            .filter(|p| crate::ui::icons::get(p.icon).is_none())
            .map(|p| p.id)
            .collect();
        assert!(missing.is_empty(), "paquets sans glyphe : {missing:?}");
    }

    use super::*;

    #[test]
    fn registre() {
        let ids: Vec<&str> = BUILTIN.iter().map(|p| p.id).collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "identifiants uniques");
        assert!(BUILTIN.iter().all(|p| p.builtin && !p.label.is_empty()));
        assert_eq!(find("fond").map(|p| p.id), Some("wallpaper"));
        assert_eq!(find("thème").map(|p| p.id), Some("theme"));
        assert_eq!(find("screens").map(|p| p.id), Some("screens"));
        assert!(find("inconnu").is_none());
    }

    /// Textes des registres (constantes, traduites à l'affichage) : chacun a
    /// sa traduction anglaise. HYPRDESK_I18N_TODO2=fichier écrit les manquants.
    #[test]
    fn registres_traduits() {
        let mut all: Vec<&str> = Vec::new();
        all.extend(GROUPS.iter().map(|g| g.label));
        // Dispositions des Réglages et leurs catégories (MLG-616).
        all.extend(crate::settings_layout::CATEGORIES.iter().map(|c| c.label));
        all.extend(
            crate::settings_layout::Disposition::ALL
                .iter()
                .map(|d| d.label()),
        );
        all.extend(
            crate::ui::tour::STEPS
                .iter()
                .flat_map(|s| [s.title, s.intro]),
        );
        all.extend(
            crate::ui::tour::STEPS
                .iter()
                .flat_map(|s| s.items.iter().flat_map(|i| [i.title, i.body])),
        );
        for p in BUILTIN {
            all.extend([p.label, p.summary]);
            all.extend(tabs(p.id).iter().map(|(_, l)| *l));
        }
        for w in crate::widgets::BUILTINS {
            all.extend([w.name, w.description]);
        }
        all.extend(crate::ui::hyprlists::texts());
        all.extend(crate::config::BAR_ITEMS.iter().map(|(_, l)| *l));
        all.extend(crate::config::BAR_COLOR_SLOTS.iter().map(|(_, l)| *l));
        all.extend(crate::tiling::ACTIONS.iter().map(|a| a.label));
        all.extend(
            crate::tiling::CUSTOM
                .iter()
                .flat_map(|c| [c.label, c.summary]),
        );
        all.extend(crate::tiling::OPTIONS.iter().map(|o| o.label));
        for o in crate::tiling::OPTIONS {
            match &o.kind {
                crate::tiling::Kind::IntChoice(l) => all.extend(l.iter().map(|(_, s)| *s)),
                crate::tiling::Kind::Choice(l) => all.extend(l.iter().map(|(_, s)| *s)),
                _ => {}
            }
        }
        let missing = crate::i18n::untranslated("registres", all);
        assert!(missing.is_empty(), "sans traduction : {missing:?}");
    }

    /// Chaque paquet est dans un seul groupe de la navigation ; les libellés
    /// de groupes sont uniques (deux « Système » se confondraient) ; les
    /// paquets et onglets avancés existent.
    #[test]
    fn groupes() {
        let mut labels: Vec<&str> = GROUPS.iter().map(|g| g.label).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), GROUPS.len(), "libellés de groupes uniques");
        for p in BUILTIN {
            let n = GROUPS.iter().filter(|g| g.ids.contains(&p.id)).count();
            assert_eq!(n, 1, "{} : dans {n} groupe(s)", p.id);
        }
        for g in GROUPS {
            assert!(g.ids.iter().all(|id| find(id).is_some()), "{}", g.label);
        }
        assert!(ADVANCED_ONLY.iter().all(|id| find(id).is_some()));
        for (p, t) in ADVANCED_TABS {
            assert!(tabs(p).iter().any(|(id, _)| id == t), "{p}/{t}");
        }
        assert!(!visible("share", false) && visible("share", true));
        // Premier groupe : les volets réseau de macOS — Réseau (Wi‑Fi, VPN)
        // puis Bluetooth, tous deux visibles sans le mode avancé.
        assert_eq!(GROUPS[0].label, "Réseau et Bluetooth");
        let g = GROUPS
            .iter()
            .find(|g| g.label == "Réseau et Bluetooth")
            .unwrap();
        assert_eq!(g.ids, &["network", "bt"]);
        assert!(g.ids.iter().all(|id| visible(id, false)));
        assert_eq!(find("hue").map(|p| p.id), Some("modules"));
        // La lecture des groupes pilote tout : la recherche, `hyprdesk
        // config` et le prompt de LYRA suivent l'ordre de BUILTIN.
        let navigation: Vec<&str> = GROUPS.iter().flat_map(|g| g.ids.iter().copied()).collect();
        let registre: Vec<&str> = BUILTIN.iter().map(|p| p.id).collect();
        assert_eq!(navigation, registre, "BUILTIN suit l'ordre des groupes");
        // Coins actifs (MLG-364) : visibles sans le mode avancé.
        assert_eq!(visible_tabs("desktop", false).len(), 3);
        assert_eq!(visible_tabs("desktop", true).len(), 6);
        assert!(
            visible_tabs("desktop", false)
                .iter()
                .any(|(t, _)| *t == "coins")
        );
    }

    /// Les paquets « à venir » : volets des Réglages Système de macOS sans
    /// contenu encore, gris clair dans la navigation et corps [`a_venir`].
    /// La liste est verrouillée : quand un volet se remplit, il sort de
    /// `A_VENIR` en même temps que son module écrit sa vraie page.
    #[test]
    fn paquets_a_venir() {
        for id in A_VENIR {
            assert!(find(id).is_some(), "{id} : inconnu");
            assert!(
                tabs(id).is_empty(),
                "{id} : un volet à venir n'a pas d'onglet"
            );
        }
        assert_eq!(A_VENIR.len(), 0);
        // Volets remplis : sortis de la liste (gris sinon dans la navigation).
        for id in [
            "storage",
            "language",
            "focus",
            "screentime",
            "accessibility",
            "privacy",
            "users",
            "accounts",
            "printers",
            "screensaver",
        ] {
            assert!(!A_VENIR.contains(&id), "{id} : rempli, pas à venir");
        }
    }

    /// Onglets : identifiants uniques, désignables sans casse ni accents.
    #[test]
    fn onglets() {
        for p in BUILTIN {
            let t = tabs(p.id);
            let mut ids: Vec<&str> = t.iter().map(|(id, _)| *id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), t.len(), "{} : onglets uniques", p.id);
            assert!(
                t.is_empty() || t.len() >= 2,
                "{} : au moins deux onglets",
                p.id
            );
        }
        assert_eq!(
            find_tab("keys", "Fenetres et workspaces"),
            Some("essentiels")
        );
        assert_eq!(find_tab("dock", "épinglées"), Some("modules"));
        assert_eq!(find_tab("launcher", "forme"), Some("forme"));
        assert_eq!(find_tab("screens", "ÉCRAN"), Some("ecran"));
        assert_eq!(find_tab("theme", "texte"), Some("texte"));
        assert_eq!(find_tab("keys", "overview"), Some("ensemble"));
        assert_eq!(find_tab("desktop", "inconnu"), None);
        assert_eq!(find_tab("apps", "x"), None);
    }
}
