//! Raccourcis de l'application (MLG-452), vus avant que la touche parte au
//! programme : ceux de kitty (`kitty_mod` = Ctrl+Maj) et de gnome-terminal,
//! les deux à la fois. Quand ils divergent, kitty l'emporte pour les
//! panneaux et les onglets (Ctrl+Maj+Q ferme l'onglet), gnome-terminal pour
//! ce que kitty n'a pas (Alt+chiffre, Ctrl+Maj+PgSuiv déplace l'onglet,
//! Maj+F10 ouvre le menu). Les chiffres et les crochets se lisent à leur
//! place physique, pour qu'ils marchent aussi en AZERTY. Ceux-là sont les
//! raccourcis de départ : [`Keymap`] y ajoute ceux des réglages et des
//! plugins (MLG-453).

use hyprdesk_i18n::tr;
use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::pane_grid::Axis;
use std::collections::BTreeMap;

/// Ce qu'on peut faire d'une fenêtre, au clavier ou par les menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewTab,
    NewWindow,
    /// Partager le panneau : côte à côte (`Vertical`) ou l'un sous l'autre.
    Split(Axis),
    /// Nouveau panneau, selon le côté le plus long (`new_window` de kitty).
    SplitAuto,
    ClosePane,
    CloseTab,
    NextTab,
    PrevTab,
    /// Onglet n (0 : le premier).
    GotoTab(usize),
    MoveTab(isize),
    NextPane,
    PrevPane,
    /// Panneau n de l'onglet (0 : le premier), `first_window`… de kitty.
    GotoPane(usize),
    /// Le panneau prend tout l'onglet, ou rend la place (disposition
    /// « stack » de kitty).
    Zoom,
    Fullscreen,
    Maximize,
    /// Défilement de l'historique : lignes, pages, début et fin.
    ScrollLines(i32),
    ScrollPages(i32),
    ScrollTop,
    ScrollBottom,
    /// Taille du texte : plus grand, plus petit, celle de départ.
    FontBigger,
    FontSmaller,
    FontReset,
    /// Menu contextuel au clavier.
    ContextMenu,
    /// Palette : tout ce qu'on peut faire, profils et plugins compris.
    Palette,
    /// Nouvel onglet avec un profil choisi.
    ChooseProfile,
    /// Enregistrer la composition de la fenêtre, en rouvrir une.
    SaveLayout,
    OpenLayout,
    Preferences,
}

/// Actions réglables : nom dans les réglages, libellé.
pub const ACTIONS: &[(Action, &str, &str)] = &[
    (Action::NewTab, "new_tab", "Nouvel onglet"),
    (Action::NewWindow, "new_window", "Nouvelle fenêtre"),
    (
        Action::ChooseProfile,
        "choose_profile",
        "Nouvel onglet avec un profil…",
    ),
    (Action::SplitAuto, "split", "Nouveau panneau"),
    (
        Action::Split(Axis::Vertical),
        "split_right",
        "Partager à droite",
    ),
    (
        Action::Split(Axis::Horizontal),
        "split_bottom",
        "Partager en bas",
    ),
    (Action::ClosePane, "close_pane", "Fermer le panneau"),
    (Action::CloseTab, "close_tab", "Fermer l'onglet"),
    (Action::NextTab, "next_tab", "Onglet suivant"),
    (Action::PrevTab, "previous_tab", "Onglet précédent"),
    (
        Action::MoveTab(1),
        "move_tab_right",
        "Déplacer l'onglet à droite",
    ),
    (
        Action::MoveTab(-1),
        "move_tab_left",
        "Déplacer l'onglet à gauche",
    ),
    (Action::NextPane, "next_pane", "Panneau suivant"),
    (Action::PrevPane, "previous_pane", "Panneau précédent"),
    (Action::Zoom, "zoom", "Agrandir le panneau"),
    (Action::Fullscreen, "fullscreen", "Plein écran"),
    (Action::Maximize, "maximize", "Agrandir la fenêtre"),
    (Action::ScrollTop, "scroll_top", "Début de l'historique"),
    (Action::ScrollBottom, "scroll_bottom", "Fin de l'historique"),
    (Action::FontBigger, "font_bigger", "Agrandir le texte"),
    (Action::FontSmaller, "font_smaller", "Réduire le texte"),
    (Action::FontReset, "font_reset", "Taille normale"),
    (Action::ContextMenu, "context_menu", "Menu contextuel"),
    (Action::Palette, "palette", "Palette de commandes"),
    (
        Action::SaveLayout,
        "save_layout",
        "Enregistrer la composition…",
    ),
    (Action::OpenLayout, "open_layout", "Ouvrir une composition…"),
    (Action::Preferences, "preferences", "Préférences"),
];

impl Action {
    pub fn name(self) -> Option<&'static str> {
        ACTIONS
            .iter()
            .find(|(a, ..)| *a == self)
            .map(|(_, n, _)| *n)
    }
}

/// Une touche avec ses modificateurs, telle qu'on l'écrit dans les réglages :
/// `ctrl+shift+t`, `alt+1`, `f11`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    mods: Modifiers,
    key: String,
}

/// Touches nommées, et leur nom affiché.
const NAMED: &[(&str, Named, &str)] = &[
    ("enter", Named::Enter, "Entrée"),
    ("tab", Named::Tab, "Tab"),
    ("space", Named::Space, "Espace"),
    ("backspace", Named::Backspace, "Retour arrière"),
    ("escape", Named::Escape, "Échap"),
    ("insert", Named::Insert, "Inser"),
    ("delete", Named::Delete, "Suppr"),
    ("home", Named::Home, "Début"),
    ("end", Named::End, "Fin"),
    ("pageup", Named::PageUp, "PgPréc"),
    ("pagedown", Named::PageDown, "PgSuiv"),
    ("up", Named::ArrowUp, "Haut"),
    ("down", Named::ArrowDown, "Bas"),
    ("left", Named::ArrowLeft, "Gauche"),
    ("right", Named::ArrowRight, "Droite"),
    ("menu", Named::ContextMenu, "Menu"),
    ("f1", Named::F1, "F1"),
    ("f2", Named::F2, "F2"),
    ("f3", Named::F3, "F3"),
    ("f4", Named::F4, "F4"),
    ("f5", Named::F5, "F5"),
    ("f6", Named::F6, "F6"),
    ("f7", Named::F7, "F7"),
    ("f8", Named::F8, "F8"),
    ("f9", Named::F9, "F9"),
    ("f10", Named::F10, "F10"),
    ("f11", Named::F11, "F11"),
    ("f12", Named::F12, "F12"),
];

/// Noms affichés des touches (contrôle des traductions).
#[cfg(test)]
pub fn key_labels() -> impl Iterator<Item = &'static str> {
    NAMED.iter().map(|(_, _, l)| *l)
}

/// Touches lues à leur place physique, quelle que soit la disposition.
const PLACES: &[(&str, Code)] = &[
    ("0", Code::Digit0),
    ("1", Code::Digit1),
    ("2", Code::Digit2),
    ("3", Code::Digit3),
    ("4", Code::Digit4),
    ("5", Code::Digit5),
    ("6", Code::Digit6),
    ("7", Code::Digit7),
    ("8", Code::Digit8),
    ("9", Code::Digit9),
    ("[", Code::BracketLeft),
    ("]", Code::BracketRight),
];

impl Combo {
    pub fn parse(s: &str) -> Option<Combo> {
        let mut mods = Modifiers::empty();
        // « ctrl++ » : la touche « + ».
        let (list, key) = match s.strip_suffix('+') {
            Some(rest) => (rest.strip_suffix('+').unwrap_or(rest), "+"),
            None => s.rsplit_once('+').unwrap_or(("", s)),
        };
        for m in list.split('+').filter(|m| !m.is_empty()) {
            mods |= match m.trim().to_lowercase().as_str() {
                "ctrl" | "control" => Modifiers::CTRL,
                "shift" | "maj" => Modifiers::SHIFT,
                "alt" => Modifiers::ALT,
                "super" | "logo" => Modifiers::LOGO,
                _ => return None,
            };
        }
        let key = key.trim().to_lowercase();
        let known = NAMED.iter().any(|(n, ..)| *n == key) || key.chars().count() == 1;
        let function = key.len() > 1 && key.starts_with('f');
        // Une lettre sans Ctrl, Alt ni Super se tape : jamais un raccourci.
        let command = mods.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::LOGO);
        (known && (command || function || key == "menu" || mods.shift() && key.len() > 1))
            .then_some(Combo { mods, key })
    }

    /// La combinaison d'une touche pressée (enregistrée dans les préférences).
    pub fn pressed(key: &Key, physical: Physical, m: Modifiers) -> Option<Combo> {
        let place = match physical {
            Physical::Code(c) => PLACES.iter().find(|(_, p)| *p == c).map(|(n, _)| *n),
            Physical::Unidentified(_) => None,
        };
        let name = match key.as_ref() {
            Key::Named(n) => NAMED.iter().find(|(_, k, _)| *k == n)?.0.to_owned(),
            Key::Character(c) => place.map_or_else(|| c.to_lowercase(), str::to_owned),
            _ => return None,
        };
        Combo::parse(&Combo { mods: m, key: name }.text())
    }

    fn matches(&self, key: &Key, physical: Physical, m: Modifiers) -> bool {
        if m != self.mods {
            return false;
        }
        match key.as_ref() {
            Key::Named(n) => NAMED.iter().any(|(s, k, _)| *k == n && *s == self.key),
            Key::Character(c) if c.to_lowercase() == self.key => true,
            _ => PLACES
                .iter()
                .any(|(s, c)| *s == self.key && physical == Physical::Code(*c)),
        }
    }

    fn prefix(&self, names: [&str; 4]) -> String {
        let set = [
            (Modifiers::CTRL, names[0]),
            (Modifiers::ALT, names[1]),
            (Modifiers::SHIFT, names[2]),
            (Modifiers::LOGO, names[3]),
        ];
        set.iter()
            .filter(|(m, _)| self.mods.contains(*m))
            .map(|(_, n)| format!("{n}+"))
            .collect()
    }

    /// Comme dans les réglages.
    pub fn text(&self) -> String {
        self.prefix(["ctrl", "alt", "shift", "super"]) + &self.key
    }

    /// Comme dans les menus.
    pub fn label(&self) -> String {
        let key = NAMED
            .iter()
            .find(|(n, ..)| *n == self.key)
            .map_or_else(|| self.key.to_uppercase(), |(.., l)| tr(l).to_owned());
        self.prefix(["Ctrl", "Alt", tr("Maj"), "Super"]) + &key
    }
}

/// Ce que fait une combinaison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    Action(Action),
    /// Plugin, action.
    Plugin(String, String),
}

/// Place physique d'une touche, quand elle compte : assez pour relire une
/// combinaison comme si elle était tapée.
fn place(key: &str) -> Physical {
    PLACES.iter().find(|(n, _)| *n == key).map_or(
        Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified),
        |(_, c)| Physical::Code(*c),
    )
}

/// Raccourcis en vigueur : ceux des réglages, des plugins, puis ceux de
/// départ.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    custom: Vec<(Combo, Bound)>,
    /// Actions dont les réglages disent les raccourcis : ceux de départ ne
    /// valent plus.
    replaced: Vec<&'static str>,
    plugins: Vec<(Combo, Bound)>,
    /// Raccourcis des réglages qui n'ont pas pu être lus.
    pub errors: Vec<String>,
}

impl Keymap {
    /// `shortcuts` : les réglages (`new_tab`, ou `plugin.action`) ;
    /// `plugins` : (plugin, action, raccourci proposé).
    pub fn new(
        shortcuts: &BTreeMap<String, Vec<String>>,
        plugins: &[(String, String, Option<String>)],
    ) -> Keymap {
        let mut map = Keymap::default();
        for (name, keys) in shortcuts {
            let bound = match ACTIONS.iter().find(|(_, n, _)| n == name) {
                Some((a, n, _)) => {
                    map.replaced.push(n);
                    Bound::Action(*a)
                }
                None => match name.split_once('.') {
                    Some((p, a)) => Bound::Plugin(p.into(), a.into()),
                    None => {
                        map.errors.push(hyprdesk_i18n::tr!(
                            "raccourci d'une action inconnue : {k}",
                            k = name
                        ));
                        continue;
                    }
                },
            };
            for k in keys {
                match Combo::parse(k) {
                    Some(c) => map.custom.push((c, bound.clone())),
                    None => map
                        .errors
                        .push(hyprdesk_i18n::tr!("raccourci illisible : {k}", k = k)),
                }
            }
        }
        for (p, a, key) in plugins {
            if shortcuts.contains_key(&format!("{p}.{a}")) {
                continue;
            }
            if let Some(c) = key.as_deref().and_then(Combo::parse) {
                map.plugins.push((c, Bound::Plugin(p.clone(), a.clone())));
            }
        }
        map
    }

    /// Ce que fait déjà cette combinaison.
    pub fn taken(&self, c: &Combo) -> Option<Bound> {
        let key = NAMED.iter().find(|(n, ..)| *n == c.key).map_or_else(
            || Key::Character(c.key.as_str().into()),
            |(_, n, _)| Key::Named(*n),
        );
        self.find(&key, place(&c.key), c.mods)
    }

    pub fn find(&self, key: &Key, physical: Physical, m: Modifiers) -> Option<Bound> {
        let hit = |l: &[(Combo, Bound)]| {
            l.iter()
                .find(|(c, _)| c.matches(key, physical, m))
                .map(|(_, b)| b.clone())
        };
        hit(&self.custom)
            .or_else(|| hit(&self.plugins))
            .or_else(|| {
                action(key, physical, m)
                    .filter(|a| !a.name().is_some_and(|n| self.replaced.contains(&n)))
                    .map(Bound::Action)
            })
    }

    /// Raccourci montré pour cette action.
    pub fn label(&self, b: &Bound) -> Option<String> {
        if let Some((c, _)) = self
            .custom
            .iter()
            .chain(&self.plugins)
            .find(|(_, x)| x == b)
        {
            return Some(c.label());
        }
        match b {
            Bound::Action(a) if !a.name().is_some_and(|n| self.replaced.contains(&n)) => {
                Some(Combo::parse(shown(*a)?)?.label())
            }
            _ => None,
        }
    }
}

const DIGITS: [Code; 9] = [
    Code::Digit1,
    Code::Digit2,
    Code::Digit3,
    Code::Digit4,
    Code::Digit5,
    Code::Digit6,
    Code::Digit7,
    Code::Digit8,
    Code::Digit9,
];

pub fn action(key: &Key, physical: Physical, m: Modifiers) -> Option<Action> {
    use Action::*;
    let only = |want: Modifiers| m == want;
    let cs = Modifiers::CTRL | Modifiers::SHIFT;
    let code = match physical {
        Physical::Code(c) => Some(c),
        Physical::Unidentified(_) => None,
    };
    let digit = code.and_then(|c| DIGITS.iter().position(|d| *d == c));
    let named = match key {
        Key::Named(n) => Some(*n),
        _ => None,
    };
    let ch = match key.as_ref() {
        Key::Character(c) => Some(c.to_lowercase()),
        _ => None,
    };
    let ch = ch.as_deref();

    // gnome-terminal : Alt+1…9.
    if only(Modifiers::ALT) {
        return digit.map(GotoTab);
    }
    if m.is_empty() {
        return match named {
            Some(Named::F11) => Some(Fullscreen),
            Some(Named::ContextMenu) => Some(ContextMenu),
            _ => None,
        };
    }
    if only(Modifiers::SHIFT) {
        return match named {
            Some(Named::F10) => Some(ContextMenu),
            Some(Named::PageUp) => Some(ScrollPages(1)),
            Some(Named::PageDown) => Some(ScrollPages(-1)),
            Some(Named::Home) => Some(ScrollTop),
            Some(Named::End) => Some(ScrollBottom),
            _ => None,
        };
    }
    if only(Modifiers::CTRL) {
        return match (named, ch) {
            (_, Some(",")) => Some(Preferences),
            (Some(Named::PageDown | Named::Tab), _) => Some(NextTab),
            (Some(Named::PageUp), _) => Some(PrevTab),
            // gnome-terminal : Ctrl++, Ctrl+-, Ctrl+0.
            (_, Some("+" | "=")) => Some(FontBigger),
            (_, Some("-")) => Some(FontSmaller),
            _ if code == Some(Code::Digit0) || code == Some(Code::Numpad0) => Some(FontReset),
            _ if code == Some(Code::NumpadAdd) => Some(FontBigger),
            _ if code == Some(Code::NumpadSubtract) => Some(FontSmaller),
            _ => None,
        };
    }
    if !only(cs) {
        return None;
    }
    // kitty : Ctrl+Maj+1…9, Ctrl+Maj+] et [.
    if let Some(i) = digit {
        return Some(GotoPane(i));
    }
    match code {
        Some(Code::BracketRight) => return Some(NextPane),
        Some(Code::BracketLeft) => return Some(PrevPane),
        Some(Code::Period) => return Some(MoveTab(1)),
        Some(Code::Comma) => return Some(MoveTab(-1)),
        Some(Code::Equal | Code::NumpadAdd) => return Some(FontBigger),
        Some(Code::Minus | Code::NumpadSubtract) => return Some(FontSmaller),
        _ => {}
    }
    if let Some(n) = named {
        return match n {
            Named::Enter => Some(SplitAuto),
            Named::Tab | Named::ArrowLeft => Some(PrevTab),
            Named::ArrowRight => Some(NextTab),
            Named::PageDown => Some(MoveTab(1)),
            Named::PageUp => Some(MoveTab(-1)),
            Named::ArrowUp => Some(ScrollLines(1)),
            Named::ArrowDown => Some(ScrollLines(-1)),
            Named::Home => Some(ScrollTop),
            Named::End => Some(ScrollBottom),
            Named::Backspace => Some(FontReset),
            Named::F11 => Some(Fullscreen),
            Named::F10 => Some(Maximize),
            _ => None,
        };
    }
    match ch? {
        "t" => Some(NewTab),
        "n" => Some(NewWindow),
        "w" => Some(ClosePane),
        "q" => Some(CloseTab),
        "l" => Some(Zoom),
        "p" => Some(Palette),
        "o" => Some(ChooseProfile),
        "+" => Some(FontBigger),
        _ => None,
    }
}

/// Raccourci de départ montré dans les menus, écrit comme dans les réglages.
fn shown(a: Action) -> Option<&'static str> {
    use Action::*;
    Some(match a {
        NewTab => "ctrl+shift+t",
        NewWindow => "ctrl+shift+n",
        SplitAuto => "ctrl+shift+enter",
        ClosePane => "ctrl+shift+w",
        CloseTab => "ctrl+shift+q",
        NextTab => "ctrl+pagedown",
        PrevTab => "ctrl+pageup",
        MoveTab(1) => "ctrl+shift+pagedown",
        MoveTab(-1) => "ctrl+shift+pageup",
        NextPane => "ctrl+shift+]",
        PrevPane => "ctrl+shift+[",
        Zoom => "ctrl+shift+l",
        Fullscreen => "f11",
        Maximize => "ctrl+shift+f10",
        FontBigger => "ctrl++",
        FontSmaller => "ctrl+-",
        FontReset => "ctrl+0",
        ContextMenu => "shift+f10",
        Palette => "ctrl+shift+p",
        ChooseProfile => "ctrl+shift+o",
        Preferences => "ctrl+,",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(c: &str) -> Key {
        Key::Character(c.into())
    }
    fn n(k: Named) -> Key {
        Key::Named(k)
    }
    const CS: Modifiers = Modifiers::CTRL.union(Modifiers::SHIFT);
    const A: Physical = Physical::Code(Code::KeyA);

    #[test]
    fn raccourcis_de_kitty() {
        assert_eq!(action(&ch("t"), A, CS), Some(Action::NewTab));
        assert_eq!(action(&ch("T"), A, CS), Some(Action::NewTab));
        assert_eq!(action(&ch("n"), A, CS), Some(Action::NewWindow));
        assert_eq!(action(&n(Named::Enter), A, CS), Some(Action::SplitAuto));
        assert_eq!(action(&ch("w"), A, CS), Some(Action::ClosePane));
        assert_eq!(action(&ch("q"), A, CS), Some(Action::CloseTab));
        assert_eq!(action(&ch("l"), A, CS), Some(Action::Zoom));
        assert_eq!(action(&n(Named::ArrowRight), A, CS), Some(Action::NextTab));
        assert_eq!(action(&n(Named::ArrowLeft), A, CS), Some(Action::PrevTab));
        assert_eq!(action(&n(Named::Tab), A, CS), Some(Action::PrevTab));
        assert_eq!(
            action(&ch("."), Physical::Code(Code::Period), CS),
            Some(Action::MoveTab(1))
        );
        assert_eq!(
            action(&n(Named::ArrowUp), A, CS),
            Some(Action::ScrollLines(1))
        );
        assert_eq!(action(&n(Named::F10), A, CS), Some(Action::Maximize));
        assert_eq!(action(&n(Named::Backspace), A, CS), Some(Action::FontReset));
        // Crochets et chiffres par leur place : « $ » et « & » en AZERTY.
        assert_eq!(
            action(&ch("$"), Physical::Code(Code::BracketRight), CS),
            Some(Action::NextPane)
        );
        assert_eq!(
            action(&ch("&"), Physical::Code(Code::Digit1), CS),
            Some(Action::GotoPane(0))
        );
    }

    #[test]
    fn raccourcis_de_gnome_terminal() {
        assert_eq!(
            action(&n(Named::PageDown), A, Modifiers::CTRL),
            Some(Action::NextTab)
        );
        assert_eq!(
            action(&n(Named::PageUp), A, Modifiers::CTRL),
            Some(Action::PrevTab)
        );
        assert_eq!(action(&n(Named::PageDown), A, CS), Some(Action::MoveTab(1)));
        assert_eq!(
            action(&ch("ç"), Physical::Code(Code::Digit9), Modifiers::ALT),
            Some(Action::GotoTab(8))
        );
        assert_eq!(
            action(&n(Named::F11), A, Modifiers::empty()),
            Some(Action::Fullscreen)
        );
        assert_eq!(
            action(&n(Named::F10), A, Modifiers::SHIFT),
            Some(Action::ContextMenu)
        );
        assert_eq!(
            action(&ch("+"), Physical::Code(Code::Equal), Modifiers::CTRL),
            Some(Action::FontBigger)
        );
        assert_eq!(
            action(&ch("à"), Physical::Code(Code::Digit0), Modifiers::CTRL),
            Some(Action::FontReset)
        );
        assert_eq!(
            action(&n(Named::PageUp), A, Modifiers::SHIFT),
            Some(Action::ScrollPages(1))
        );
    }

    #[test]
    fn raccourcis_montres() {
        let map = Keymap::default();
        for (a, ..) in ACTIONS {
            assert_eq!(
                map.label(&Bound::Action(*a)).is_some(),
                shown(*a).is_some(),
                "{a:?}"
            );
        }
        // Ce que le menu annonce est ce que la touche fait.
        for (a, ..) in ACTIONS {
            let Some(c) = shown(*a).and_then(Combo::parse) else {
                continue;
            };
            let key = NAMED
                .iter()
                .find(|(n, ..)| *n == c.key)
                .map_or_else(|| ch(&c.key), |(_, k, _)| n(*k));
            assert_eq!(action(&key, place(&c.key), c.mods).as_ref(), Some(a));
        }
    }

    #[test]
    fn combinaisons() {
        for (s, l) in [
            ("ctrl+shift+t", "Ctrl+Maj+T"),
            ("ctrl++", "Ctrl++"),
            ("alt+1", "Alt+1"),
            ("f11", "F11"),
            ("ctrl+alt+pageup", "Ctrl+Alt+PgPréc"),
        ] {
            let c = Combo::parse(s).unwrap_or_else(|| panic!("{s}"));
            if hyprdesk_i18n::current() == hyprdesk_i18n::Lang::Fr {
                assert_eq!(c.label(), l);
            }
            assert_eq!(Combo::parse(&c.text()), Some(c));
        }
        for s in ["t", "shift+t", "hyper+t", "ctrl+", "ctrl+nimporte", ""] {
            assert_eq!(Combo::parse(s).filter(|c| c.key != "+"), None, "{s}");
        }
        // Enregistrée à sa place : « & » en AZERTY est la touche 1.
        let c = Combo::pressed(&ch("&"), Physical::Code(Code::Digit1), Modifiers::ALT).unwrap();
        assert_eq!(c.text(), "alt+1");
        assert_eq!(Combo::pressed(&ch("a"), A, Modifiers::empty()), None);
    }

    #[test]
    fn raccourcis_des_reglages_et_des_plugins() {
        let set = |l: &[(&str, &[&str])]| -> BTreeMap<String, Vec<String>> {
            l.iter()
                .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
                .collect()
        };
        let plugins = [
            (
                "search".to_owned(),
                "open".to_owned(),
                Some("ctrl+shift+f".to_owned()),
            ),
            (
                "ssh".to_owned(),
                "connect".to_owned(),
                Some("ctrl+shift+s".to_owned()),
            ),
        ];
        let map = Keymap::new(
            &set(&[
                ("new_tab", &["ctrl+alt+t"]),
                ("zoom", &[]),
                ("ssh.connect", &["f9"]),
                ("inconnue", &["f8"]),
                ("close_tab", &["t"]),
            ]),
            &plugins,
        );
        assert_eq!(map.errors.len(), 2, "{:?}", map.errors);
        let alt = Modifiers::CTRL | Modifiers::ALT;
        assert_eq!(
            map.find(&ch("t"), A, alt),
            Some(Bound::Action(Action::NewTab))
        );
        // Remplacés ou retirés : la touche revient au programme.
        assert_eq!(map.find(&ch("t"), A, CS), None);
        assert_eq!(map.find(&ch("l"), A, CS), None);
        assert_eq!(
            map.find(&ch("n"), A, CS),
            Some(Bound::Action(Action::NewWindow))
        );
        let search = Bound::Plugin("search".into(), "open".into());
        assert_eq!(map.find(&ch("f"), A, CS), Some(search.clone()));
        assert!(map.label(&search).is_some());
        assert_eq!(map.find(&ch("s"), A, CS), None);
        let ssh = Bound::Plugin("ssh".into(), "connect".into());
        assert_eq!(map.find(&n(Named::F9), A, Modifiers::empty()), Some(ssh));
        assert_eq!(map.label(&Bound::Action(Action::Zoom)), None);
        // Combinaisons déjà prises.
        let taken = |s: &str| map.taken(&Combo::parse(s).unwrap());
        assert_eq!(taken("ctrl+shift+f"), Some(search));
        assert_eq!(taken("alt+3"), Some(Bound::Action(Action::GotoTab(2))));
        assert_eq!(taken("ctrl+shift+]"), Some(Bound::Action(Action::NextPane)));
        assert_eq!(taken("ctrl+shift+t"), None);
    }

    #[test]
    fn touches_laissées_au_programme() {
        // Ctrl+Maj+C et V : la vue ; Ctrl+lettre, lettre seule : le programme.
        assert_eq!(action(&ch("c"), A, CS), None);
        assert_eq!(action(&ch("v"), A, CS), None);
        assert_eq!(action(&ch("t"), A, Modifiers::CTRL), None);
        assert_eq!(action(&ch("t"), A, Modifiers::empty()), None);
        assert_eq!(action(&n(Named::ArrowLeft), A, Modifiers::ALT), None);
        assert_eq!(action(&ch("b"), A, Modifiers::ALT), None);
    }
}
