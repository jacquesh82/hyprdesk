//! Touches d'iced → touches de kitty, puis octets pour le programme.

use hyprterm_vt::keys::{KeyAction, KeyEvent, KeyOutput, encode_key_event, fkey, mods};
use hyprterm_vt::screen::Screen;
use iced::keyboard::{self, Key, Location, Modifiers, key::Named};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Press,
    Repeat,
    Release,
}

/// Code kitty d'une touche nommée (`None` : pas une touche fonctionnelle).
fn named(n: &Named, location: Location) -> Option<u32> {
    use fkey::*;
    let kp = location == Location::Numpad;
    let right = location == Location::Right;
    Some(match n {
        Named::Escape => ESCAPE,
        Named::Enter => {
            if kp {
                KP_ENTER
            } else {
                ENTER
            }
        }
        Named::Tab => TAB,
        Named::Backspace => BACKSPACE,
        Named::Insert => {
            if kp {
                KP_INSERT
            } else {
                INSERT
            }
        }
        Named::Delete => {
            if kp {
                KP_DELETE
            } else {
                DELETE
            }
        }
        Named::ArrowLeft => {
            if kp {
                KP_LEFT
            } else {
                LEFT
            }
        }
        Named::ArrowRight => {
            if kp {
                KP_RIGHT
            } else {
                RIGHT
            }
        }
        Named::ArrowUp => {
            if kp {
                KP_UP
            } else {
                UP
            }
        }
        Named::ArrowDown => {
            if kp {
                KP_DOWN
            } else {
                DOWN
            }
        }
        Named::PageUp => {
            if kp {
                KP_PAGE_UP
            } else {
                PAGE_UP
            }
        }
        Named::PageDown => {
            if kp {
                KP_PAGE_DOWN
            } else {
                PAGE_DOWN
            }
        }
        Named::Home => {
            if kp {
                KP_HOME
            } else {
                HOME
            }
        }
        Named::End => {
            if kp {
                KP_END
            } else {
                END
            }
        }
        Named::CapsLock => CAPS_LOCK,
        Named::ScrollLock => SCROLL_LOCK,
        Named::NumLock => NUM_LOCK,
        Named::PrintScreen => PRINT_SCREEN,
        Named::Pause => PAUSE,
        Named::ContextMenu => MENU,
        Named::Shift => {
            if right {
                RIGHT_SHIFT
            } else {
                LEFT_SHIFT
            }
        }
        Named::Control => {
            if right {
                RIGHT_CONTROL
            } else {
                LEFT_CONTROL
            }
        }
        Named::Alt => {
            if right {
                RIGHT_ALT
            } else {
                LEFT_ALT
            }
        }
        Named::Super | Named::Meta => {
            if right {
                RIGHT_SUPER
            } else {
                LEFT_SUPER
            }
        }
        Named::Space => ' ' as u32,
        Named::F1 => F1,
        Named::F2 => F2,
        Named::F3 => F3,
        Named::F4 => F4,
        Named::F5 => F5,
        Named::F6 => F6,
        Named::F7 => F7,
        Named::F8 => F8,
        Named::F9 => F9,
        Named::F10 => F10,
        Named::F11 => F11,
        Named::F12 => F12,
        Named::F13 => F13,
        Named::F14 => F14,
        Named::F15 => F15,
        Named::F16 => F16,
        Named::F17 => F17,
        Named::F18 => F18,
        Named::F19 => F19,
        Named::F20 => F20,
        Named::F21 => F21,
        Named::F22 => F22,
        Named::F23 => F23,
        Named::F24 => F24,
        _ => return None,
    })
}

/// Code d'un chiffre ou d'un signe du pavé numérique.
fn keypad_char(c: char) -> Option<u32> {
    use fkey::*;
    Some(match c {
        '0'..='9' => KP_0 + (c as u32 - '0' as u32),
        '.' | ',' => KP_DECIMAL,
        '/' => KP_DIVIDE,
        '*' => KP_MULTIPLY,
        '-' => KP_SUBTRACT,
        '+' => KP_ADD,
        '=' => KP_EQUAL,
        _ => return None,
    })
}

fn single_char(key: &Key) -> Option<char> {
    match key.as_ref() {
        keyboard::Key::Character(s) => {
            let mut it = s.chars();
            let c = it.next()?;
            it.next().is_none().then_some(c)
        }
        _ => None,
    }
}

/// Octets d'une touche, selon le mode des curseurs et le protocole clavier
/// actifs de l'écran. `None` : rien à envoyer.
pub fn encode(
    screen: &Screen,
    key: &Key,
    modified_key: &Key,
    modifiers: Modifiers,
    text: Option<&str>,
    location: Location,
    action: Action,
) -> Option<Vec<u8>> {
    let base = match key.as_ref() {
        keyboard::Key::Character(_) => {
            let c = single_char(key)?;
            if location == Location::Numpad
                && let Some(k) = keypad_char(c)
            {
                k
            } else {
                c.to_lowercase().next().unwrap_or(c) as u32
            }
        }
        // Sous Windows, une touche peut avoir un nom fonctionnel alors que
        // l'événement fournit un caractère imprimable (observé sous Wine).
        _ if cfg!(windows)
            && !modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::LOGO)
            && let Some(c) = text
                .and_then(|s| s.chars().next())
                .filter(|c| !c.is_control()) =>
        {
            c.to_lowercase().next().unwrap_or(c) as u32
        }
        keyboard::Key::Named(n) => named(&n, location)?,
        _ => return None,
    };
    let shifted = single_char(modified_key)
        .map(|c| c as u32)
        .filter(|&c| c != base)
        .unwrap_or(0);
    let mut m = 0;
    if modifiers.shift() {
        m |= mods::SHIFT;
    }
    if modifiers.control() {
        m |= mods::CONTROL;
    }
    if modifiers.alt() {
        m |= mods::ALT;
    }
    if modifiers.logo() {
        m |= mods::SUPER;
    }
    let ev = KeyEvent {
        key: base,
        shifted_key: shifted,
        alternate_key: 0,
        mods: m,
        action: match action {
            Action::Press => KeyAction::Press,
            Action::Repeat => KeyAction::Repeat,
            Action::Release => KeyAction::Release,
        },
        // Avec Ctrl ou Alt, le texte de la disposition n'est pas envoyé tel
        // quel : la touche est encodée.
        text: text.filter(|_| !modifiers.control() && !modifiers.alt()),
    };
    match encode_key_event(&ev, screen.modes.decckm, screen.key_encoding_flags() as u32) {
        KeyOutput::Nothing => None,
        KeyOutput::Bytes(b) => Some(b),
        KeyOutput::Text => ev.text.map(|t| t.as_bytes().to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(key: Key, modified: Key, m: Modifiers, text: Option<&str>) -> Option<Vec<u8>> {
        let s = Screen::new(2, 4, 0);
        encode(
            &s,
            &key,
            &modified,
            m,
            text,
            Location::Standard,
            Action::Press,
        )
    }

    fn ch(c: &str) -> Key {
        Key::Character(c.into())
    }

    #[test]
    fn common_keys() {
        assert_eq!(
            enc(ch("a"), ch("a"), Modifiers::empty(), Some("a")),
            Some(b"a".to_vec())
        );
        assert_eq!(
            enc(ch("a"), ch("A"), Modifiers::SHIFT, Some("A")),
            Some(b"A".to_vec())
        );
        assert_eq!(
            enc(ch("c"), ch("c"), Modifiers::CTRL, Some("\x03")),
            Some(vec![3])
        );
        assert_eq!(
            enc(ch("b"), ch("b"), Modifiers::ALT, Some("b")),
            Some(b"\x1bb".to_vec())
        );
        assert_eq!(
            enc(ch("é"), ch("é"), Modifiers::empty(), Some("é")),
            Some("é".as_bytes().to_vec())
        );
        let n = |n| Key::Named(n);
        assert_eq!(
            enc(
                n(Named::Enter),
                n(Named::Enter),
                Modifiers::empty(),
                Some("\r")
            ),
            Some(b"\r".to_vec())
        );
        assert_eq!(
            enc(
                n(Named::ArrowUp),
                n(Named::ArrowUp),
                Modifiers::empty(),
                None
            ),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            enc(n(Named::ArrowUp), n(Named::ArrowUp), Modifiers::CTRL, None),
            Some(b"\x1b[1;5A".to_vec())
        );
        assert_eq!(
            enc(
                n(Named::Backspace),
                n(Named::Backspace),
                Modifiers::empty(),
                None
            ),
            Some(b"\x7f".to_vec())
        );
        assert_eq!(
            enc(n(Named::Shift), n(Named::Shift), Modifiers::SHIFT, None),
            None
        );
        assert_eq!(
            enc(n(Named::F5), n(Named::F5), Modifiers::empty(), None),
            Some(b"\x1b[15~".to_vec())
        );
        assert_eq!(
            enc(n(Named::Space), n(Named::Space), Modifiers::CTRL, Some(" ")),
            Some(vec![0])
        );
    }

    #[cfg(windows)]
    #[test]
    fn printable_windows_text_with_a_named_key() {
        for (named, text) in [(Named::AudioVolumeDown, "c"), (Named::F21, "f")] {
            assert_eq!(
                enc(
                    Key::Named(named),
                    Key::Named(named),
                    Modifiers::empty(),
                    Some(text)
                ),
                Some(text.as_bytes().to_vec())
            );
        }
    }

    #[test]
    fn kitty_protocol_when_asked() {
        let mut s = Screen::new(2, 4, 0);
        let mut p = hyprterm_vt::Parser::new();
        p.feed(b"\x1b[>1u", &mut s);
        let e = encode(
            &s,
            &ch("a"),
            &ch("a"),
            Modifiers::CTRL,
            Some("\x01"),
            Location::Standard,
            Action::Press,
        );
        assert_eq!(e, Some(b"\x1b[97;5u".to_vec()));
    }
}
