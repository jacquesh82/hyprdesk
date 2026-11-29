// Portage de kitty/mouse.c (encode_mouse_event) — Copyright (C) 2017 Kovid
// Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Évènements souris envoyés au programme quand il les demande (modes 1000,
//! 1002, 1003 ; protocoles X10, UTF-8 1005, SGR 1006, urxvt 1015, SGR en
//! pixels 1016).

use crate::screen::{MouseProtocol, MouseTracking};
use crate::utf8::encode_utf8;

/// Bouton : 1 gauche, 2 milieu, 3 droit, 4/5 molette haut/bas, 6/7 molette
/// gauche/droite, 8 à 11 boutons supplémentaires ; 0 aucun (déplacement).
pub type Button = u32;

pub const LEFT: Button = 1;
pub const MIDDLE: Button = 2;
pub const RIGHT: Button = 3;
pub const WHEEL_UP: Button = 4;
pub const WHEEL_DOWN: Button = 5;

/// Nature de l'évènement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Press,
    Release,
    /// Déplacement bouton enfoncé.
    Drag,
    /// Déplacement sans bouton.
    Move,
}

/// Modificateurs (bits de [`crate::keys::mods`]).
pub type Mods = u32;

const SHIFT_INDICATOR: u32 = 1 << 2;
const ALT_INDICATOR: u32 = 1 << 3;
const CONTROL_INDICATOR: u32 = 1 << 4;
const MOTION_INDICATOR: u32 = 1 << 5;
const SCROLL_BUTTON_INDICATOR: u32 = 1 << 6;
const EXTRA_BUTTON_INDICATOR: u32 = 1 << 7;

fn encode_button(button: Button) -> Option<u32> {
    match button {
        8..=11 => Some((button - 8) | EXTRA_BUTTON_INDICATOR),
        4..=7 => Some((button - 4) | SCROLL_BUTTON_INDICATOR),
        1..=3 => Some(button - 1),
        _ => None,
    }
}

/// Le mode de suivi demandé par le programme veut-il cet évènement ?
pub fn wanted(tracking: MouseTracking, action: Action) -> bool {
    match (tracking, action) {
        (MouseTracking::None, _) => false,
        (_, Action::Press | Action::Release) => true,
        (MouseTracking::Button, _) => false,
        (MouseTracking::Motion, Action::Drag) => true,
        (MouseTracking::Motion, Action::Move) => false,
        (MouseTracking::Any, _) => true,
    }
}

/// Séquence d'un évènement en cellule (`cell_x`, `cell_y` depuis 0) ou en
/// pixels (protocole 1016). `None` : rien à envoyer.
pub fn encode(
    protocol: MouseProtocol,
    button: Button,
    action: Action,
    mods: Mods,
    cell: (u32, u32),
    pixel: (u32, u32),
) -> Option<Vec<u8>> {
    use crate::keys::mods::{ALT, CONTROL, SHIFT};
    let mut cb = match action {
        Action::Move => encode_button(button).unwrap_or(3) + 32,
        _ => encode_button(button)?,
    };
    if matches!(action, Action::Drag | Action::Move) {
        cb |= MOTION_INDICATOR;
    } else if action == Action::Release
        && !matches!(protocol, MouseProtocol::Sgr | MouseProtocol::SgrPixel)
    {
        cb = 3;
    }
    if mods & SHIFT != 0 {
        cb |= SHIFT_INDICATOR;
    }
    if mods & ALT != 0 {
        cb |= ALT_INDICATOR;
    }
    if mods & CONTROL != 0 {
        cb |= CONTROL_INDICATOR;
    }
    let (mut x, mut y) = (cell.0 + 1, cell.1 + 1);
    let mut out = b"\x1b[".to_vec();
    match protocol {
        MouseProtocol::Sgr | MouseProtocol::SgrPixel => {
            if protocol == MouseProtocol::SgrPixel {
                (x, y) = pixel;
            }
            let end = if action == Action::Release { 'm' } else { 'M' };
            out.extend(format!("<{cb};{x};{y}{end}").bytes());
        }
        MouseProtocol::Urxvt => out.extend(format!("{};{x};{y}M", cb + 32).bytes()),
        MouseProtocol::Utf8 => {
            out.push(b'M');
            out.push((cb + 32) as u8);
            encode_utf8(x + 32, &mut out);
            encode_utf8(y + 32, &mut out);
        }
        MouseProtocol::Normal => {
            if x > 223 || y > 223 {
                return None;
            }
            out.extend([b'M', (cb + 32) as u8, (x + 32) as u8, (y + 32) as u8]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    // Traduit de test_encode_mouse_event (kitty_tests/keys.py).
    use super::*;
    use crate::keys::mods::{ALT, CONTROL, SHIFT};

    fn enc(button: Button, action: Action, mods: Mods, x: u32, y: u32) -> String {
        let out = encode(
            MouseProtocol::Sgr,
            button,
            action,
            mods,
            (x - 1, y - 1),
            (0, 0),
        )
        .unwrap_or_default();
        String::from_utf8(out)
            .unwrap()
            .trim_start_matches("\x1b[")
            .to_owned()
    }

    #[test]
    fn sgr() {
        assert_eq!(enc(LEFT, Action::Press, 0, 1, 1), "<0;1;1M");
        assert_eq!(enc(LEFT, Action::Release, 0, 1, 1), "<0;1;1m");
        assert_eq!(enc(0, Action::Move, 0, 1, 1), "<35;1;1M");
        assert_eq!(enc(LEFT, Action::Drag, 0, 1, 1), "<32;1;1M");
        assert_eq!(enc(RIGHT, Action::Press, 0, 1, 1), "<2;1;1M");
        assert_eq!(enc(RIGHT, Action::Release, 0, 1, 1), "<2;1;1m");
        assert_eq!(enc(RIGHT, Action::Drag, 0, 1, 1), "<34;1;1M");
        assert_eq!(enc(MIDDLE, Action::Press, 0, 1, 1), "<1;1;1M");
        assert_eq!(enc(MIDDLE, Action::Release, 0, 1, 1), "<1;1;1m");
        assert_eq!(enc(MIDDLE, Action::Drag, 0, 1, 1), "<33;1;1M");
        assert_eq!(enc(LEFT, Action::Press, 0, 1234, 5678), "<0;1234;5678M");
        assert_eq!(enc(LEFT, Action::Press, SHIFT, 1, 1), "<4;1;1M");
        assert_eq!(enc(LEFT, Action::Press, ALT, 1, 1), "<8;1;1M");
        assert_eq!(enc(LEFT, Action::Press, CONTROL, 1, 1), "<16;1;1M");
        assert_eq!(enc(WHEEL_UP, Action::Press, 0, 1, 1), "<64;1;1M");
        assert_eq!(enc(WHEEL_DOWN, Action::Press, 0, 1, 1), "<65;1;1M");
    }

    #[test]
    fn legacy_protocols() {
        let e = |p, a| encode(p, LEFT, a, 0, (0, 0), (0, 0)).unwrap();
        assert_eq!(e(MouseProtocol::Normal, Action::Press), b"\x1b[M !!");
        assert_eq!(e(MouseProtocol::Normal, Action::Release), b"\x1b[M#!!");
        assert_eq!(e(MouseProtocol::Urxvt, Action::Press), b"\x1b[32;1;1M");
        assert!(
            encode(
                MouseProtocol::Normal,
                LEFT,
                Action::Press,
                0,
                (300, 0),
                (0, 0)
            )
            .is_none()
        );
        let u = encode(
            MouseProtocol::Utf8,
            LEFT,
            Action::Press,
            0,
            (300, 0),
            (0, 0),
        )
        .unwrap();
        assert_eq!(u, [b"\x1b[M ".as_slice(), "ō".as_bytes(), b"!"].concat());
        assert_eq!(
            encode(
                MouseProtocol::SgrPixel,
                LEFT,
                Action::Press,
                0,
                (1, 1),
                (17, 42)
            )
            .unwrap(),
            b"\x1b[<0;17;42M"
        );
    }

    #[test]
    fn modes() {
        assert!(!wanted(MouseTracking::None, Action::Press));
        assert!(wanted(MouseTracking::Button, Action::Release));
        assert!(!wanted(MouseTracking::Button, Action::Drag));
        assert!(wanted(MouseTracking::Motion, Action::Drag));
        assert!(!wanted(MouseTracking::Motion, Action::Move));
        assert!(wanted(MouseTracking::Any, Action::Move));
    }
}
