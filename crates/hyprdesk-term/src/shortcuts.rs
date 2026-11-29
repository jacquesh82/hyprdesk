//! Raccourcis de l'application (MLG-452), vus avant que la touche parte au
//! programme : ceux de kitty (`kitty_mod` = Ctrl+Maj) et de gnome-terminal,
//! les deux à la fois. Quand ils divergent, kitty l'emporte pour les
//! panneaux et les onglets (Ctrl+Maj+Q ferme l'onglet), gnome-terminal pour
//! ce que kitty n'a pas (Alt+chiffre, Ctrl+Maj+PgSuiv déplace l'onglet,
//! Maj+F10 ouvre le menu). Les chiffres et les crochets se lisent à leur
//! place physique, pour qu'ils marchent aussi en AZERTY. Les profils
//! (MLG-453) les rendront réglables.

use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::pane_grid::Axis;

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
        "+" => Some(FontBigger),
        _ => None,
    }
}

/// Raccourci affiché dans les menus.
pub fn label(a: Action) -> Option<&'static str> {
    use Action::*;
    Some(match a {
        NewTab => "Ctrl+Maj+T",
        NewWindow => "Ctrl+Maj+N",
        SplitAuto => "Ctrl+Maj+Entrée",
        ClosePane => "Ctrl+Maj+W",
        CloseTab => "Ctrl+Maj+Q",
        NextTab => "Ctrl+PgSuiv",
        PrevTab => "Ctrl+PgPréc",
        MoveTab(1) => "Ctrl+Maj+PgSuiv",
        MoveTab(-1) => "Ctrl+Maj+PgPréc",
        NextPane => "Ctrl+Maj+]",
        PrevPane => "Ctrl+Maj+[",
        Zoom => "Ctrl+Maj+L",
        Fullscreen => "F11",
        Maximize => "Ctrl+Maj+F10",
        FontBigger => "Ctrl++",
        FontSmaller => "Ctrl+-",
        FontReset => "Ctrl+0",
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
