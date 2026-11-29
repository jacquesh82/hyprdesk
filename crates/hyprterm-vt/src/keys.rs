// Portage de kitty/key_encoding.c — Copyright (C) 2021 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Encodage d'un évènement clavier pour le programme du terminal : séquences
//! historiques (xterm) et protocole clavier progressif de kitty
//! (<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>).
//!
//! Les touches sont celles de kitty : un point de code Unicode pour une
//! touche de texte, un code de [`fkey`] (zone d'usage privé) pour une touche
//! fonctionnelle.

use crate::utf8::encode_utf8;

/// Codes des touches fonctionnelles.
pub mod fkey {
    include!("keys_fkeys.rs");
}

/// Modificateurs (valeurs de GLFW chez kitty).
pub mod mods {
    pub const SHIFT: u32 = 0x01;
    pub const ALT: u32 = 0x02;
    pub const CONTROL: u32 = 0x04;
    pub const SUPER: u32 = 0x08;
    pub const HYPER: u32 = 0x10;
    pub const META: u32 = 0x20;
    pub const CAPS_LOCK: u32 = 0x40;
    pub const NUM_LOCK: u32 = 0x80;
    pub const LOCK_MASK: u32 = NUM_LOCK | CAPS_LOCK;
}

/// Drapeaux du protocole clavier (`CSI > flags u`).
pub mod flags {
    pub const DISAMBIGUATE: u32 = 1;
    pub const REPORT_EVENT_TYPES: u32 = 2;
    pub const REPORT_ALTERNATE_KEYS: u32 = 4;
    pub const REPORT_ALL_KEYS_AS_ESCAPE_CODES: u32 = 8;
    pub const REPORT_ASSOCIATED_TEXT: u32 = 16;
}

const KEY_BUFFER_SIZE: usize = 128;

// Bits des modificateurs dans le protocole.
const SHIFT: u32 = 1;
const ALT: u32 = 2;
const CTRL: u32 = 4;
const SUPER: u32 = 8;
const HYPER: u32 = 16;
const META: u32 = 32;
const CAPS_LOCK: u32 = 64;
const NUM_LOCK: u32 = 128;
const LOCK_MASK: u32 = CAPS_LOCK | NUM_LOCK;

/// Nature de l'évènement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyAction {
    #[default]
    Press,
    Repeat,
    Release,
}

impl KeyAction {
    fn number(self) -> u32 {
        match self {
            Self::Press => 0,
            Self::Repeat => 1,
            Self::Release => 2,
        }
    }
}

/// Une touche pressée, répétée ou relâchée.
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyEvent<'a> {
    /// Touche sans modificateur (minuscule pour une lettre).
    pub key: u32,
    /// Touche avec Maj, si la disposition en donne une autre.
    pub shifted_key: u32,
    /// Touche de la disposition de base (US) au même emplacement.
    pub alternate_key: u32,
    /// Modificateurs ([`mods`]).
    pub mods: u32,
    pub action: KeyAction,
    /// Texte produit par la touche.
    pub text: Option<&'a str>,
}

/// Ce qu'il faut écrire au programme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyOutput {
    /// Rien.
    Nothing,
    /// Une séquence.
    Bytes(Vec<u8>),
    /// Le texte de l'évènement, tel quel.
    Text,
}

/// Touche de modification (Maj, Ctrl, verrouillages…).
pub fn is_modifier_key(key: u32) -> bool {
    (fkey::LEFT_SHIFT..=fkey::ISO_LEVEL5_SHIFT).contains(&key)
        || key == fkey::CAPS_LOCK
        || key == fkey::SCROLL_LOCK
        || key == fkey::NUM_LOCK
}

struct Ev<'a> {
    key: u32,
    shifted_key: u32,
    alternate_key: u32,
    mods_value: u32,
    shift: bool,
    action: KeyAction,
    cursor_key_mode: bool,
    disambiguate: bool,
    report_all_event_types: bool,
    report_alternate_key: bool,
    report_text: bool,
    embed_text: bool,
    text: Option<&'a str>,
}

struct EncodingData<'a> {
    key: u32,
    shifted_key: u32,
    alternate_key: u32,
    add_alternates: bool,
    has_mods: bool,
    add_actions: bool,
    add_text: bool,
    mods_value: u32,
    text: Option<&'a str>,
    action: KeyAction,
}

fn convert_mods(mut m: u32, flags: u32, ev: &mut Ev) {
    if flags == 0 {
        m &= !mods::LOCK_MASK;
    }
    let mut v = 0;
    for (glfw, bit) in [
        (mods::SHIFT, SHIFT),
        (mods::ALT, ALT),
        (mods::CONTROL, CTRL),
        (mods::SUPER, SUPER),
        (mods::HYPER, HYPER),
        (mods::META, META),
        (mods::CAPS_LOCK, CAPS_LOCK),
        (mods::NUM_LOCK, NUM_LOCK),
    ] {
        if m & glfw != 0 {
            v |= bit;
        }
    }
    ev.shift = m & mods::SHIFT != 0;
    ev.mods_value = v;
}

fn init_encoding_data<'a>(ev: &Ev<'a>) -> EncodingData<'a> {
    let add_alternates =
        ev.report_alternate_key && ((ev.shifted_key > 0 && ev.shift) || ev.alternate_key > 0);
    EncodingData {
        key: ev.key,
        shifted_key: if add_alternates && ev.shift {
            ev.shifted_key
        } else {
            0
        },
        alternate_key: if add_alternates { ev.alternate_key } else { 0 },
        add_alternates,
        has_mods: ev.mods_value != 0,
        add_actions: ev.report_all_event_types && ev.action != KeyAction::Press,
        add_text: ev.embed_text && ev.text.is_some_and(|t| !t.is_empty()),
        mods_value: ev.mods_value,
        text: ev.text,
        action: ev.action,
    }
}

/// `CSI key[:shifted[:alternate]] ; mods[:action] ; text trailer`.
fn serialize(d: &EncodingData, trailer: u8) -> Vec<u8> {
    use std::fmt::Write;
    let mut s = String::from("\x1b[");
    let second = d.has_mods || d.add_actions;
    let third = d.add_text;
    if d.key != 1 || d.add_alternates || second || third {
        let _ = write!(s, "{}", d.key);
    }
    if d.add_alternates {
        s.push(':');
        if d.shifted_key != 0 {
            let _ = write!(s, "{}", d.shifted_key);
        }
        if d.alternate_key != 0 {
            let _ = write!(s, ":{}", d.alternate_key);
        }
    }
    if second || third {
        s.push(';');
        if second {
            let _ = write!(s, "{}", d.mods_value + 1);
        }
        if d.add_actions {
            let _ = write!(s, ":{}", d.action.number() + 1);
        }
    }
    if third {
        for (i, ch) in d.text.unwrap_or_default().chars().enumerate() {
            let _ = write!(s, "{}{}", if i == 0 { ';' } else { ':' }, ch as u32);
        }
    }
    let mut out = s.into_bytes();
    // Borne du tampon de kitty (texte très long).
    out.truncate(KEY_BUFFER_SIZE - 2);
    out.push(trailer);
    out
}

fn convert_kp_key_to_normal_key(key: u32) -> u32 {
    use fkey::*;
    match key {
        KP_ENTER => ENTER,
        KP_HOME => HOME,
        KP_END => END,
        KP_INSERT => INSERT,
        KP_DELETE => DELETE,
        KP_PAGE_UP => PAGE_UP,
        KP_PAGE_DOWN => PAGE_DOWN,
        KP_UP => UP,
        KP_DOWN => DOWN,
        KP_LEFT => LEFT,
        KP_RIGHT => RIGHT,
        // kitty n'écrit que KP_0 et KP_9 (plage perdue au formatage) ; les
        // chiffres du pavé suivent ici tous le même chemin.
        KP_0..=KP_9 => '0' as u32 + (key - KP_0),
        KP_DECIMAL => '.' as u32,
        KP_DIVIDE => '/' as u32,
        KP_MULTIPLY => '*' as u32,
        KP_SUBTRACT => '-' as u32,
        KP_ADD => '+' as u32,
        KP_EQUAL => '=' as u32,
        _ => key,
    }
}

fn legacy_functional_key_encoding_with_modifiers(key: u32, ev: &Ev) -> Option<Vec<u8>> {
    let mut prefix: &[u8] = if ev.mods_value & ALT != 0 {
        b"\x1b"
    } else {
        b""
    };
    let main: &[u8] = match key {
        fkey::ENTER => b"\x0d",
        fkey::ESCAPE => b"\x1b",
        fkey::BACKSPACE => {
            if ev.mods_value & CTRL != 0 {
                b"\x08"
            } else {
                b"\x7f"
            }
        }
        fkey::TAB => {
            if ev.mods_value & SHIFT != 0 {
                prefix = if ev.mods_value & ALT != 0 {
                    b"\x1b\x1b"
                } else {
                    b"\x1b"
                };
                b"[Z"
            } else {
                b"\t"
            }
        }
        _ => return None,
    };
    Some([prefix, main].concat())
}

/// Rend `None` quand il ne faut rien envoyer.
fn encode_function_key(ev: &Ev) -> Option<Vec<u8>> {
    use fkey::*;
    let simple = |s: &[u8]| Some(s.to_vec());
    let mut trailer = b'u';
    let mut key = ev.key;
    let legacy_mode = !ev.report_all_event_types && !ev.disambiguate && !ev.report_text;
    let release = ev.action == KeyAction::Release;

    if ev.cursor_key_mode && legacy_mode && ev.mods_value == 0 {
        match key {
            UP => return simple(b"\x1bOA"),
            DOWN => return simple(b"\x1bOB"),
            RIGHT => return simple(b"\x1bOC"),
            LEFT => return simple(b"\x1bOD"),
            KP_BEGIN => return simple(b"\x1bOE"),
            END => return simple(b"\x1bOF"),
            HOME => return simple(b"\x1bOH"),
            _ => {}
        }
    }
    if ev.mods_value == 0 {
        if !ev.disambiguate && !ev.report_text && key == ESCAPE {
            return simple(b"\x1b");
        }
        if legacy_mode {
            match key {
                F1 => return simple(b"\x1bOP"),
                F2 => return simple(b"\x1bOQ"),
                F3 => return simple(b"\x1bOR"),
                F4 => return simple(b"\x1bOS"),
                _ => {}
            }
        }
        if !ev.report_text {
            match key {
                ENTER => return if release { None } else { simple(b"\r") },
                BACKSPACE => return if release { None } else { simple(b"\x7f") },
                TAB => return if release { None } else { simple(b"\t") },
                _ => {}
            }
        }
    } else if legacy_mode && let Some(out) = legacy_functional_key_encoding_with_modifiers(key, ev)
    {
        return Some(out);
    }
    if ev.mods_value & !LOCK_MASK == 0 && !ev.report_text {
        match key {
            ENTER => return if release { None } else { simple(b"\r") },
            BACKSPACE => return if release { None } else { simple(b"\x7f") },
            TAB => return if release { None } else { simple(b"\t") },
            _ => {}
        }
    }
    let mut set = |n: u32, t: u8| {
        key = n;
        trailer = t;
    };
    match ev.key {
        ESCAPE => set(27, b'u'),
        ENTER => set(13, b'u'),
        TAB => set(9, b'u'),
        BACKSPACE => set(127, b'u'),
        INSERT => set(2, b'~'),
        DELETE => set(3, b'~'),
        LEFT => set(1, b'D'),
        RIGHT => set(1, b'C'),
        UP => set(1, b'A'),
        DOWN => set(1, b'B'),
        PAGE_UP => set(5, b'~'),
        PAGE_DOWN => set(6, b'~'),
        HOME => set(1, b'H'),
        END => set(1, b'F'),
        F1 => set(1, b'P'),
        F2 => set(1, b'Q'),
        F3 => set(13, b'~'),
        F4 => set(1, b'S'),
        F5 => set(15, b'~'),
        F6 => set(17, b'~'),
        F7 => set(18, b'~'),
        F8 => set(19, b'~'),
        F9 => set(20, b'~'),
        F10 => set(21, b'~'),
        F11 => set(23, b'~'),
        F12 => set(24, b'~'),
        KP_BEGIN => set(1, b'E'),
        // Comme xterm en mode historique (F16).
        MENU if legacy_mode => set(29, b'~'),
        _ => {}
    }
    let mut ed = init_encoding_data(ev);
    ed.key = key;
    ed.add_alternates = false;
    Some(serialize(&ed, trailer))
}

/// Caractère de contrôle produit par Ctrl + touche.
fn ctrled_key(key: u8) -> u8 {
    match key {
        b' ' => 0,
        b'/' => 31,
        b'0' => 48,
        b'1' => 49,
        b'2' => 0,
        b'3' => 27,
        b'4' => 28,
        b'5' => 29,
        b'6' => 30,
        b'7' => 31,
        b'8' => 127,
        b'9' => 57,
        b'?' => 127,
        b'@' => 0,
        b'[' => 27,
        b'\\' => 28,
        b']' => 29,
        b'^' => 30,
        b'_' => 31,
        b'a'..=b'z' => key - b'a' + 1,
        b'~' => 30,
        _ => key,
    }
}

fn encode_printable_ascii_key_legacy(ev: &Ev) -> Option<Vec<u8>> {
    let mut m = ev.mods_value;
    if m == 0 {
        return Some(vec![ev.key as u8]);
    }
    let mut key = ev.key as u8;
    if m & SHIFT != 0 {
        let shifted = ev.shifted_key as u8;
        if shifted != 0 && shifted != key && (m & CTRL == 0 || !key.is_ascii_lowercase()) {
            key = shifted;
            m &= !SHIFT;
        }
    }
    if ev.mods_value == SHIFT {
        return Some(vec![key]);
    }
    if m == ALT {
        return Some(vec![0x1b, key]);
    }
    if m == CTRL {
        return Some(vec![ctrled_key(key)]);
    }
    if m == CTRL | ALT {
        return Some(vec![0x1b, ctrled_key(key)]);
    }
    if key == b' ' {
        if m == CTRL | SHIFT {
            return Some(vec![ctrled_key(key)]);
        }
        if m == ALT | SHIFT {
            return Some(vec![0x1b, key]);
        }
    }
    None
}

fn is_legacy_ascii_key(key: u32) -> bool {
    char::from_u32(key).is_some_and(|c| {
        c.is_ascii_lowercase()
            || c.is_ascii_digit()
            || "!@#$%^&*()`~-_=+[{]}\\|;:'\",<.>/? ".contains(c)
    })
}

fn encode_key(ev: &Ev) -> Option<Vec<u8>> {
    if !ev.report_all_event_types && ev.action == KeyAction::Release {
        return None;
    }
    if (fkey::FIRST..=fkey::LAST).contains(&ev.key) {
        return encode_function_key(ev);
    }
    let ed = init_encoding_data(ev);
    let simple_encoding_ok = !ed.add_actions && !ed.add_alternates && !ed.add_text;
    if simple_encoding_ok {
        if !ed.has_mods {
            if ev.report_text {
                return Some(serialize(&ed, b'u'));
            }
            let mut out = Vec::new();
            encode_utf8(ev.key, &mut out);
            return Some(out);
        }
        if !ev.disambiguate && !ev.report_text {
            if (is_legacy_ascii_key(ev.key)
                || (ev.shifted_key != 0 && is_legacy_ascii_key(ev.shifted_key)))
                && let Some(out) = encode_printable_ascii_key_legacy(ev)
            {
                return Some(out);
            }
            let m = ev.mods_value;
            if (m == CTRL || m == ALT || m == CTRL | ALT)
                && ev.alternate_key != 0
                && !is_legacy_ascii_key(ev.key)
                && is_legacy_ascii_key(ev.alternate_key)
            {
                let alternate = Ev {
                    key: ev.alternate_key,
                    alternate_key: 0,
                    shifted_key: 0,
                    text: ev.text,
                    ..*ev
                };
                if let Some(out) = encode_printable_ascii_key_legacy(&alternate) {
                    return Some(out);
                }
            }
        }
    }
    Some(serialize(&ed, b'u'))
}

fn starts_with_ascii_control_char(text: &str) -> bool {
    text.chars()
        .next()
        .is_none_or(|c| (c as u32) < 32 || c as u32 == 127)
}

/// Encode `ev` selon le mode des curseurs (DECCKM) et les drapeaux du
/// protocole clavier actifs ([`flags`]).
pub fn encode_key_event(
    ev: &KeyEvent,
    cursor_key_mode: bool,
    key_encoding_flags: u32,
) -> KeyOutput {
    let mut e = Ev {
        key: ev.key,
        shifted_key: ev.shifted_key,
        alternate_key: ev.alternate_key,
        mods_value: 0,
        shift: false,
        action: ev.action,
        cursor_key_mode,
        disambiguate: key_encoding_flags & flags::DISAMBIGUATE != 0,
        report_all_event_types: key_encoding_flags & flags::REPORT_EVENT_TYPES != 0,
        report_alternate_key: key_encoding_flags & flags::REPORT_ALTERNATE_KEYS != 0,
        report_text: key_encoding_flags & flags::REPORT_ALL_KEYS_AS_ESCAPE_CODES != 0,
        embed_text: key_encoding_flags & flags::REPORT_ASSOCIATED_TEXT != 0,
        text: ev.text,
    };
    if !e.report_text && is_modifier_key(e.key) {
        return KeyOutput::Nothing;
    }
    let has_text = ev.text.is_some_and(|t| !starts_with_ascii_control_char(t));
    if e.key == 0 && !has_text {
        return KeyOutput::Nothing;
    }
    let send_text_standalone = !e.report_text;
    if !e.disambiguate && !e.report_text && (fkey::KP_0..=fkey::KP_BEGIN).contains(&e.key) {
        e.key = convert_kp_key_to_normal_key(e.key);
    }
    if send_text_standalone && has_text && e.action != KeyAction::Release {
        return KeyOutput::Text;
    }
    convert_mods(ev.mods, key_encoding_flags, &mut e);
    match encode_key(&e) {
        Some(out) if !out.is_empty() => KeyOutput::Bytes(out),
        _ => KeyOutput::Nothing,
    }
}
