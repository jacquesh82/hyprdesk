// Tests traduits de kitty_tests/keys.py (test_encode_key_event) —
// Copyright (C) 2016 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

use hyprterm_vt::keys::mods::{ALT, CAPS_LOCK, CONTROL, HYPER, META, NUM_LOCK, SHIFT, SUPER};
use hyprterm_vt::keys::{KeyAction, KeyEvent, KeyOutput, encode_key_event, fkey};

#[derive(Default, Clone, Copy)]
struct E<'a> {
    key: u32,
    shifted_key: u32,
    alternate_key: u32,
    mods: u32,
    action: KeyAction,
    flags: u32,
    text: Option<&'a str>,
    cursor_key_mode: bool,
}

/// `encode_key_for_tty` de kitty : le texte tel quel, ou la séquence.
fn enc(e: E) -> Vec<u8> {
    let ev = KeyEvent {
        key: e.key,
        shifted_key: e.shifted_key,
        alternate_key: e.alternate_key,
        mods: e.mods,
        action: e.action,
        text: e.text,
    };
    match encode_key_event(&ev, e.cursor_key_mode, e.flags) {
        KeyOutput::Nothing => Vec::new(),
        KeyOutput::Bytes(b) => b,
        KeyOutput::Text => e.text.unwrap_or_default().as_bytes().to_vec(),
    }
}

fn k(key: u32) -> E<'static> {
    E {
        key,
        ..Default::default()
    }
}

fn enc_l(key: u32, shifted_key: u32, mods: u32) -> Vec<u8> {
    enc(E {
        key,
        shifted_key,
        mods,
        ..Default::default()
    })
}

#[derive(Default, Clone, Copy)]
struct Csi<'a> {
    mods: u32,
    num: u32,
    action: u32,
    shifted_key: u32,
    alternate_key: u32,
    text: Option<&'a str>,
    trailer: char,
}

/// Séquence attendue, comme la fonction `csi` des tests de kitty.
fn csi(c: Csi) -> Vec<u8> {
    let num = if c.num == 0 { 1 } else { c.num };
    let action = if c.action == 0 { 1 } else { c.action };
    let trailer = if c.trailer == '\0' { 'u' } else { c.trailer };
    let text = c.text.filter(|t| !t.is_empty());
    let mut ans = String::from("\x1b[");
    if num != 1 || c.mods != 0 || c.shifted_key != 0 || c.alternate_key != 0 || text.is_some() {
        ans += &num.to_string();
    }
    if c.shifted_key != 0 || c.alternate_key != 0 {
        ans.push(':');
        if c.shifted_key != 0 {
            ans += &c.shifted_key.to_string();
        }
        if c.alternate_key != 0 {
            ans += &format!(":{}", c.alternate_key);
        }
    }
    if c.mods != 0 || action > 1 || text.is_some() {
        let mut m = 0;
        for (bit, v) in [
            (SHIFT, 1),
            (ALT, 2),
            (CONTROL, 4),
            (SUPER, 8),
            (HYPER, 16),
            (META, 32),
        ] {
            if c.mods & bit != 0 {
                m |= v;
            }
        }
        if action > 1 || m != 0 {
            ans += &format!(";{}", m + 1);
            if action > 1 {
                ans += &format!(":{action}");
            }
        } else if text.is_some() {
            ans.push(';');
        }
    }
    if let Some(t) = text {
        ans += &format!(
            ";{}",
            t.chars()
                .map(|c| (c as u32).to_string())
                .collect::<Vec<_>>()
                .join(":")
        );
    }
    ans.push(trailer);
    ans.into_bytes()
}

fn c(mods: u32, num: u32) -> Vec<u8> {
    csi(Csi {
        mods,
        num,
        ..Default::default()
    })
}

#[allow(clippy::too_many_arguments)]
#[track_caller]
fn mods_test(
    key: u32,
    plain: Option<&[u8]>,
    shift: Option<&[u8]>,
    ctrl: Option<&[u8]>,
    alt: Option<&[u8]>,
    calt: Option<&[u8]>,
    cshift: Option<&[u8]>,
    ashift: Option<&[u8]>,
    csi_num: u32,
    trailer: char,
) {
    let num = if csi_num == 0 { key } else { csi_num };
    let expected = |mods: u32| {
        csi(Csi {
            mods,
            num,
            trailer,
            ..Default::default()
        })
    };
    let w = |a: Option<&[u8]>, mods: u32| a.map(<[u8]>::to_vec).unwrap_or_else(|| expected(mods));
    let e = |mods: u32| {
        enc(E {
            key,
            mods,
            ..Default::default()
        })
    };
    let show = |b: &[u8]| String::from_utf8_lossy(b).escape_debug().to_string();
    for (mods, want) in [
        (0, plain.map(<[u8]>::to_vec).unwrap_or_else(|| expected(0))),
        (SHIFT, w(shift, SHIFT)),
        (CONTROL, w(ctrl, CONTROL)),
        (ALT, w(alt, ALT)),
        (ALT | CONTROL, w(calt, ALT | CONTROL)),
        (SHIFT | CONTROL, w(cshift, SHIFT | CONTROL)),
        (SHIFT | ALT, w(ashift, SHIFT | ALT)),
    ] {
        let got = e(mods);
        assert_eq!(
            got,
            want,
            "touche {key:#x} mods {mods}: {} != {}",
            show(&got),
            show(&want)
        );
    }
}

#[track_caller]
fn simple_mods(key: u32, plain: Option<&[u8]>, csi_num: u32, trailer: char) {
    mods_test(
        key, plain, None, None, None, None, None, None, csi_num, trailer,
    );
}

#[test]
fn encode_key_event_functional() {
    use fkey::*;
    let some = |b: &'static [u8]| Some(b);
    for key in [ENTER, KP_ENTER] {
        mods_test(
            key,
            some(b"\x0d"),
            some(b"\x0d"),
            some(b"\x0d"),
            some(b"\x1b\x0d"),
            some(b"\x1b\x0d"),
            some(b"\x0d"),
            some(b"\x1b\x0d"),
            0,
            'u',
        );
    }
    mods_test(
        ESCAPE,
        some(b"\x1b"),
        some(b"\x1b"),
        some(b"\x1b"),
        some(b"\x1b\x1b"),
        some(b"\x1b\x1b"),
        some(b"\x1b"),
        some(b"\x1b\x1b"),
        0,
        'u',
    );
    mods_test(
        BACKSPACE,
        some(b"\x7f"),
        some(b"\x7f"),
        some(b"\x08"),
        some(b"\x1b\x7f"),
        some(b"\x1b\x08"),
        some(b"\x08"),
        some(b"\x1b\x7f"),
        0,
        'u',
    );
    mods_test(
        TAB,
        some(b"\t"),
        some(b"\x1b[Z"),
        some(b"\t"),
        some(b"\x1b\t"),
        some(b"\x1b\t"),
        some(b"\x1b[Z"),
        some(b"\x1b\x1b[Z"),
        0,
        'u',
    );
    for (pair, num, trailer) in [
        ([INSERT, KP_INSERT], 2, '~'),
        ([DELETE, KP_DELETE], 3, '~'),
        ([PAGE_UP, KP_PAGE_UP], 5, '~'),
        ([PAGE_DOWN, KP_PAGE_DOWN], 6, '~'),
        ([HOME, KP_HOME], 1, 'H'),
        ([END, KP_END], 1, 'F'),
        ([UP, KP_UP], 1, 'A'),
        ([DOWN, KP_DOWN], 1, 'B'),
        ([RIGHT, KP_RIGHT], 1, 'C'),
        ([LEFT, KP_LEFT], 1, 'D'),
    ] {
        for key in pair {
            simple_mods(key, None, num, trailer);
        }
    }
    simple_mods(F1, some(b"\x1bOP"), 1, 'P');
    simple_mods(F2, some(b"\x1bOQ"), 1, 'Q');
    simple_mods(F3, some(b"\x1bOR"), 13, '~');
    simple_mods(F4, some(b"\x1bOS"), 1, 'S');
    for (key, num) in [
        (F5, 15),
        (F6, 17),
        (F7, 18),
        (F8, 19),
        (F9, 20),
        (F10, 21),
        (F11, 23),
        (F12, 24),
    ] {
        simple_mods(key, None, num, '~');
    }
}

#[test]
fn encode_key_event_legacy_letters() {
    legacy_letters();
}

#[test]
fn encode_key_event_misc() {
    let ch = |c: char| c as u32;
    assert_eq!(
        enc(E {
            key: ch(':'),
            shifted_key: ch('/'),
            mods: SHIFT | ALT,
            ..Default::default()
        }),
        b"\x1b/"
    );
    for key in "~!@#$%^&*()_+{}|:\"<>?".chars() {
        let mut want = vec![0x1b];
        want.extend(key.to_string().bytes());
        assert_eq!(
            enc(E {
                key: ch(key),
                mods: ALT,
                ..Default::default()
            }),
            want
        );
    }
    let sp = |mods| {
        enc(E {
            key: ch(' '),
            mods,
            ..Default::default()
        })
    };
    assert_eq!(sp(0), b" ");
    assert_eq!(sp(CONTROL | NUM_LOCK | CAPS_LOCK), b"\0");
    assert_eq!(sp(CONTROL), b"\0");
    assert_eq!(sp(ALT), b"\x1b ");
    assert_eq!(sp(SHIFT), b" ");
    assert_eq!(sp(CONTROL | ALT), b"\x1b\0");
    assert_eq!(sp(CONTROL | SHIFT), b"\0");
    assert_eq!(sp(ALT | SHIFT), b"\x1b ");
    assert_eq!(
        enc(E {
            key: ch('i'),
            mods: CONTROL | SHIFT,
            ..Default::default()
        }),
        c(CONTROL | SHIFT, ch('i'))
    );
    assert_eq!(enc(k(fkey::LEFT_SHIFT)), b"");
    assert_eq!(enc(k(fkey::CAPS_LOCK)), b"");

    let q = |text: Option<&'static str>, action| {
        enc(E {
            key: ch('a'),
            text,
            action,
            ..Default::default()
        })
    };
    assert_eq!(q(None, KeyAction::Press), b"a");
    assert_eq!(q(Some("a"), KeyAction::Press), b"a");
    assert_eq!(q(None, KeyAction::Repeat), b"a");
    assert_eq!(q(None, KeyAction::Release), b"");
}

#[test]
fn encode_key_event_disambiguate() {
    let ch = |c: char| c as u32;
    let dq = |key, mods| {
        enc(E {
            key,
            mods,
            flags: 1,
            ..Default::default()
        })
    };
    assert_eq!(dq(ch('a'), 0), b"a");
    assert_eq!(dq(fkey::ESCAPE, 0), c(0, 27));
    assert_eq!(dq(fkey::ENTER, 0), b"\r");
    assert_eq!(dq(fkey::ENTER, SHIFT), c(SHIFT, 13));
    assert_eq!(dq(fkey::TAB, 0), b"\t");
    assert_eq!(dq(fkey::BACKSPACE, 0), b"\x7f");
    assert_eq!(dq(fkey::TAB, SHIFT), c(SHIFT, 9));
    for mods in [CONTROL, ALT, CONTROL | SHIFT, ALT | SHIFT] {
        assert_eq!(dq(ch('a'), mods), c(mods, ch('a')));
    }
    assert_eq!(dq(ch(' '), CONTROL), c(CONTROL, ch(' ')));
    for key in [fkey::KP_PAGE_UP, fkey::KP_0] {
        assert_eq!(dq(key, 0), c(0, key));
        assert_eq!(dq(key, CONTROL), c(CONTROL, key));
    }
    assert_eq!(dq(fkey::UP, 0), b"\x1b[A");
    assert_eq!(
        dq(fkey::UP, CONTROL),
        csi(Csi {
            mods: CONTROL,
            num: 1,
            trailer: 'A',
            ..Default::default()
        })
    );
}

#[test]
fn encode_key_event_event_types() {
    let ch = |c: char| c as u32;
    let tq = |key, action, mods, flags| {
        enc(E {
            key,
            action,
            mods,
            flags,
            ..Default::default()
        })
    };
    let a = ch('a');
    assert_eq!(tq(a, KeyAction::Press, 0, 0b10), b"a");
    assert_eq!(
        tq(a, KeyAction::Repeat, 0, 0b10),
        csi(Csi {
            num: a,
            action: 2,
            ..Default::default()
        })
    );
    assert_eq!(
        tq(a, KeyAction::Release, 0, 0b10),
        csi(Csi {
            num: a,
            action: 3,
            ..Default::default()
        })
    );
    assert_eq!(
        tq(a, KeyAction::Release, SHIFT, 0b10),
        csi(Csi {
            mods: SHIFT,
            num: a,
            action: 3,
            ..Default::default()
        })
    );
    assert_eq!(tq(fkey::BACKSPACE, KeyAction::Press, 0, 0b11), b"\x7f");
    assert_eq!(tq(fkey::BACKSPACE, KeyAction::Release, 0, 0b11), b"");
    assert_eq!(
        tq(fkey::ENTER, KeyAction::Press, NUM_LOCK | CAPS_LOCK, 0b11),
        b"\r"
    );
    assert_eq!(
        tq(fkey::ENTER, KeyAction::Release, NUM_LOCK | CAPS_LOCK, 0b11),
        b""
    );
}

#[test]
fn encode_key_event_alternates() {
    let ch = |c: char| c as u32;
    let aq = |mods, shifted_key, alternate_key| {
        enc(E {
            key: ch('a'),
            mods,
            shifted_key,
            alternate_key,
            flags: 0b100,
            ..Default::default()
        })
    };
    assert_eq!(aq(0, 0, 0), b"a");
    assert_eq!(aq(0, ch('A'), 0), b"a");
    assert_eq!(
        aq(SHIFT, ch('A'), 0),
        csi(Csi {
            mods: SHIFT,
            num: ch('a'),
            shifted_key: ch('A'),
            ..Default::default()
        })
    );
    assert_eq!(
        aq(0, 0, ch('A')),
        csi(Csi {
            num: ch('a'),
            alternate_key: ch('A'),
            ..Default::default()
        })
    );
    assert_eq!(
        aq(SHIFT, ch('A'), ch('b')),
        csi(Csi {
            mods: SHIFT,
            num: ch('a'),
            shifted_key: ch('A'),
            alternate_key: ch('b'),
            ..Default::default()
        })
    );
}

#[test]
fn encode_key_event_report_all_and_text() {
    let ch = |c: char| c as u32;
    let kq = |key, action, mods| {
        enc(E {
            key,
            action,
            mods,
            flags: 0b1000,
            ..Default::default()
        })
    };
    let a = ch('a');
    assert_eq!(kq(a, KeyAction::Press, 0), c(0, a));
    assert_eq!(kq(a, KeyAction::Repeat, 0), c(0, a));
    assert_eq!(kq(a, KeyAction::Press, CONTROL), c(CONTROL, a));
    assert_eq!(kq(fkey::UP, KeyAction::Press, 0), b"\x1b[A");
    assert_eq!(
        kq(fkey::LEFT_SHIFT, KeyAction::Press, 0),
        c(0, fkey::LEFT_SHIFT)
    );
    assert_eq!(kq(fkey::ENTER, KeyAction::Press, 0), b"\x1b[13u");
    assert_eq!(kq(fkey::ENTER, KeyAction::Press, CONTROL), b"\x1b[13;5u");
    assert_eq!(kq(fkey::TAB, KeyAction::Press, 0), b"\x1b[9u");
    assert_eq!(kq(fkey::BACKSPACE, KeyAction::Press, 0), b"\x1b[127u");

    let eq = |mods, text| {
        enc(E {
            key: a,
            mods,
            text: Some(text),
            flags: 0b11000,
            ..Default::default()
        })
    };
    assert_eq!(
        eq(0, "a"),
        csi(Csi {
            num: a,
            text: Some("a"),
            ..Default::default()
        })
    );
    assert_eq!(
        eq(SHIFT, "A"),
        csi(Csi {
            mods: SHIFT,
            num: a,
            text: Some("A"),
            ..Default::default()
        })
    );
    assert_eq!(
        eq(SHIFT, "AB"),
        csi(Csi {
            mods: SHIFT,
            num: a,
            text: Some("AB"),
            ..Default::default()
        })
    );
}

#[test]
fn cursor_key_mode() {
    let e = |key| {
        enc(E {
            key,
            cursor_key_mode: true,
            ..Default::default()
        })
    };
    assert_eq!(e(fkey::UP), b"\x1bOA");
    assert_eq!(e(fkey::HOME), b"\x1bOH");
    assert_eq!(
        enc(E {
            key: fkey::UP,
            mods: SHIFT,
            cursor_key_mode: true,
            ..Default::default()
        }),
        b"\x1b[1;2A"
    );
}

// Généré depuis kitty_tests/keys.py (« legacy letter tests »).
fn legacy_letters() {
    assert_eq!(enc_l(96, 126, 0), b"`");
    assert_eq!(enc_l(96, 126, SHIFT), b"~");
    assert_eq!(enc_l(96, 126, ALT), b"\x1b`");
    assert_eq!(enc_l(96, 126, SHIFT | ALT), b"\x1b~");
    assert_eq!(enc_l(96, 126, CONTROL), b"`");
    assert_eq!(enc_l(96, 126, CONTROL | ALT), b"\x1b`");
    assert_eq!(enc_l(49, 33, 0), b"1");
    assert_eq!(enc_l(49, 33, SHIFT), b"!");
    assert_eq!(enc_l(49, 33, ALT), b"\x1b1");
    assert_eq!(enc_l(49, 33, SHIFT | ALT), b"\x1b!");
    assert_eq!(enc_l(49, 33, CONTROL), b"1");
    assert_eq!(enc_l(49, 33, CONTROL | ALT), b"\x1b1");
    assert_eq!(enc_l(50, 64, 0), b"2");
    assert_eq!(enc_l(50, 64, SHIFT), b"@");
    assert_eq!(enc_l(50, 64, ALT), b"\x1b2");
    assert_eq!(enc_l(50, 64, SHIFT | ALT), b"\x1b@");
    assert_eq!(enc_l(50, 64, CONTROL), b"\x00");
    assert_eq!(enc_l(50, 64, CONTROL | ALT), b"\x1b\x00");
    assert_eq!(enc_l(51, 35, 0), b"3");
    assert_eq!(enc_l(51, 35, SHIFT), b"#");
    assert_eq!(enc_l(51, 35, ALT), b"\x1b3");
    assert_eq!(enc_l(51, 35, SHIFT | ALT), b"\x1b#");
    assert_eq!(enc_l(51, 35, CONTROL), b"\x1b");
    assert_eq!(enc_l(51, 35, CONTROL | ALT), b"\x1b\x1b");
    assert_eq!(enc_l(52, 36, 0), b"4");
    assert_eq!(enc_l(52, 36, SHIFT), b"$");
    assert_eq!(enc_l(52, 36, ALT), b"\x1b4");
    assert_eq!(enc_l(52, 36, SHIFT | ALT), b"\x1b$");
    assert_eq!(enc_l(52, 36, CONTROL), b"\x1c");
    assert_eq!(enc_l(52, 36, CONTROL | ALT), b"\x1b\x1c");
    assert_eq!(enc_l(53, 37, 0), b"5");
    assert_eq!(enc_l(53, 37, SHIFT), b"%");
    assert_eq!(enc_l(53, 37, ALT), b"\x1b5");
    assert_eq!(enc_l(53, 37, SHIFT | ALT), b"\x1b%");
    assert_eq!(enc_l(53, 37, CONTROL), b"\x1d");
    assert_eq!(enc_l(53, 37, CONTROL | ALT), b"\x1b\x1d");
    assert_eq!(enc_l(54, 94, 0), b"6");
    assert_eq!(enc_l(54, 94, SHIFT), b"^");
    assert_eq!(enc_l(54, 94, ALT), b"\x1b6");
    assert_eq!(enc_l(54, 94, SHIFT | ALT), b"\x1b^");
    assert_eq!(enc_l(54, 94, CONTROL), b"\x1e");
    assert_eq!(enc_l(54, 94, CONTROL | ALT), b"\x1b\x1e");
    assert_eq!(enc_l(55, 38, 0), b"7");
    assert_eq!(enc_l(55, 38, SHIFT), b"&");
    assert_eq!(enc_l(55, 38, ALT), b"\x1b7");
    assert_eq!(enc_l(55, 38, SHIFT | ALT), b"\x1b&");
    assert_eq!(enc_l(55, 38, CONTROL), b"\x1f");
    assert_eq!(enc_l(55, 38, CONTROL | ALT), b"\x1b\x1f");
    assert_eq!(enc_l(56, 42, 0), b"8");
    assert_eq!(enc_l(56, 42, SHIFT), b"*");
    assert_eq!(enc_l(56, 42, ALT), b"\x1b8");
    assert_eq!(enc_l(56, 42, SHIFT | ALT), b"\x1b*");
    assert_eq!(enc_l(56, 42, CONTROL), b"\x7f");
    assert_eq!(enc_l(56, 42, CONTROL | ALT), b"\x1b\x7f");
    assert_eq!(enc_l(57, 40, 0), b"9");
    assert_eq!(enc_l(57, 40, SHIFT), b"(");
    assert_eq!(enc_l(57, 40, ALT), b"\x1b9");
    assert_eq!(enc_l(57, 40, SHIFT | ALT), b"\x1b(");
    assert_eq!(enc_l(57, 40, CONTROL), b"9");
    assert_eq!(enc_l(57, 40, CONTROL | ALT), b"\x1b9");
    assert_eq!(enc_l(48, 41, 0), b"0");
    assert_eq!(enc_l(48, 41, SHIFT), b")");
    assert_eq!(enc_l(48, 41, ALT), b"\x1b0");
    assert_eq!(enc_l(48, 41, SHIFT | ALT), b"\x1b)");
    assert_eq!(enc_l(48, 41, CONTROL), b"0");
    assert_eq!(enc_l(48, 41, CONTROL | ALT), b"\x1b0");
    assert_eq!(enc_l(45, 95, 0), b"-");
    assert_eq!(enc_l(45, 95, SHIFT), b"_");
    assert_eq!(enc_l(45, 95, ALT), b"\x1b-");
    assert_eq!(enc_l(45, 95, SHIFT | ALT), b"\x1b_");
    assert_eq!(enc_l(45, 95, CONTROL), b"-");
    assert_eq!(enc_l(45, 95, CONTROL | ALT), b"\x1b-");
    assert_eq!(enc_l(61, 43, 0), b"=");
    assert_eq!(enc_l(61, 43, SHIFT), b"+");
    assert_eq!(enc_l(61, 43, ALT), b"\x1b=");
    assert_eq!(enc_l(61, 43, SHIFT | ALT), b"\x1b+");
    assert_eq!(enc_l(61, 43, CONTROL), b"=");
    assert_eq!(enc_l(61, 43, CONTROL | ALT), b"\x1b=");
    assert_eq!(enc_l(91, 123, 0), b"[");
    assert_eq!(enc_l(91, 123, SHIFT), b"{");
    assert_eq!(enc_l(91, 123, ALT), b"\x1b[");
    assert_eq!(enc_l(91, 123, SHIFT | ALT), b"\x1b{");
    assert_eq!(enc_l(91, 123, CONTROL), b"\x1b");
    assert_eq!(enc_l(91, 123, CONTROL | ALT), b"\x1b\x1b");
    assert_eq!(enc_l(93, 125, 0), b"]");
    assert_eq!(enc_l(93, 125, SHIFT), b"}");
    assert_eq!(enc_l(93, 125, ALT), b"\x1b]");
    assert_eq!(enc_l(93, 125, SHIFT | ALT), b"\x1b}");
    assert_eq!(enc_l(93, 125, CONTROL), b"\x1d");
    assert_eq!(enc_l(93, 125, CONTROL | ALT), b"\x1b\x1d");
    assert_eq!(enc_l(92, 124, 0), b"\\");
    assert_eq!(enc_l(92, 124, SHIFT), b"|");
    assert_eq!(enc_l(92, 124, ALT), b"\x1b\\");
    assert_eq!(enc_l(92, 124, SHIFT | ALT), b"\x1b|");
    assert_eq!(enc_l(92, 124, CONTROL), b"\x1c");
    assert_eq!(enc_l(92, 124, CONTROL | ALT), b"\x1b\x1c");
    assert_eq!(enc_l(59, 58, 0), b";");
    assert_eq!(enc_l(59, 58, SHIFT), b":");
    assert_eq!(enc_l(59, 58, ALT), b"\x1b;");
    assert_eq!(enc_l(59, 58, SHIFT | ALT), b"\x1b:");
    assert_eq!(enc_l(59, 58, CONTROL), b";");
    assert_eq!(enc_l(59, 58, CONTROL | ALT), b"\x1b;");
    assert_eq!(enc_l(39, 34, 0), b"'");
    assert_eq!(enc_l(39, 34, SHIFT), b"\"");
    assert_eq!(enc_l(39, 34, ALT), b"\x1b'");
    assert_eq!(enc_l(39, 34, SHIFT | ALT), b"\x1b\"");
    assert_eq!(enc_l(39, 34, CONTROL), b"'");
    assert_eq!(enc_l(39, 34, CONTROL | ALT), b"\x1b'");
    assert_eq!(enc_l(44, 60, 0), b",");
    assert_eq!(enc_l(44, 60, SHIFT), b"<");
    assert_eq!(enc_l(44, 60, ALT), b"\x1b,");
    assert_eq!(enc_l(44, 60, SHIFT | ALT), b"\x1b<");
    assert_eq!(enc_l(44, 60, CONTROL), b",");
    assert_eq!(enc_l(44, 60, CONTROL | ALT), b"\x1b,");
    assert_eq!(enc_l(46, 62, 0), b".");
    assert_eq!(enc_l(46, 62, SHIFT), b">");
    assert_eq!(enc_l(46, 62, ALT), b"\x1b.");
    assert_eq!(enc_l(46, 62, SHIFT | ALT), b"\x1b>");
    assert_eq!(enc_l(46, 62, CONTROL), b".");
    assert_eq!(enc_l(46, 62, CONTROL | ALT), b"\x1b.");
    assert_eq!(enc_l(47, 63, 0), b"/");
    assert_eq!(enc_l(47, 63, SHIFT), b"?");
    assert_eq!(enc_l(47, 63, ALT), b"\x1b/");
    assert_eq!(enc_l(47, 63, SHIFT | ALT), b"\x1b?");
    assert_eq!(enc_l(47, 63, CONTROL), b"\x1f");
    assert_eq!(enc_l(47, 63, CONTROL | ALT), b"\x1b\x1f");
    assert_eq!(enc_l(97, 65, 0), b"a");
    assert_eq!(enc_l(97, 65, SHIFT), b"A");
    assert_eq!(enc_l(97, 65, ALT), b"\x1ba");
    assert_eq!(enc_l(97, 65, SHIFT | ALT), b"\x1bA");
    assert_eq!(enc_l(97, 65, CONTROL), b"\x01");
    assert_eq!(enc_l(97, 65, CONTROL | ALT), b"\x1b\x01");
    assert_eq!(enc_l(98, 66, 0), b"b");
    assert_eq!(enc_l(98, 66, SHIFT), b"B");
    assert_eq!(enc_l(98, 66, ALT), b"\x1bb");
    assert_eq!(enc_l(98, 66, SHIFT | ALT), b"\x1bB");
    assert_eq!(enc_l(98, 66, CONTROL), b"\x02");
    assert_eq!(enc_l(98, 66, CONTROL | ALT), b"\x1b\x02");
    assert_eq!(enc_l(99, 67, 0), b"c");
    assert_eq!(enc_l(99, 67, SHIFT), b"C");
    assert_eq!(enc_l(99, 67, ALT), b"\x1bc");
    assert_eq!(enc_l(99, 67, SHIFT | ALT), b"\x1bC");
    assert_eq!(enc_l(99, 67, CONTROL), b"\x03");
    assert_eq!(enc_l(99, 67, CONTROL | ALT), b"\x1b\x03");
    assert_eq!(enc_l(100, 68, 0), b"d");
    assert_eq!(enc_l(100, 68, SHIFT), b"D");
    assert_eq!(enc_l(100, 68, ALT), b"\x1bd");
    assert_eq!(enc_l(100, 68, SHIFT | ALT), b"\x1bD");
    assert_eq!(enc_l(100, 68, CONTROL), b"\x04");
    assert_eq!(enc_l(100, 68, CONTROL | ALT), b"\x1b\x04");
    assert_eq!(enc_l(101, 69, 0), b"e");
    assert_eq!(enc_l(101, 69, SHIFT), b"E");
    assert_eq!(enc_l(101, 69, ALT), b"\x1be");
    assert_eq!(enc_l(101, 69, SHIFT | ALT), b"\x1bE");
    assert_eq!(enc_l(101, 69, CONTROL), b"\x05");
    assert_eq!(enc_l(101, 69, CONTROL | ALT), b"\x1b\x05");
    assert_eq!(enc_l(102, 70, 0), b"f");
    assert_eq!(enc_l(102, 70, SHIFT), b"F");
    assert_eq!(enc_l(102, 70, ALT), b"\x1bf");
    assert_eq!(enc_l(102, 70, SHIFT | ALT), b"\x1bF");
    assert_eq!(enc_l(102, 70, CONTROL), b"\x06");
    assert_eq!(enc_l(102, 70, CONTROL | ALT), b"\x1b\x06");
    assert_eq!(enc_l(103, 71, 0), b"g");
    assert_eq!(enc_l(103, 71, SHIFT), b"G");
    assert_eq!(enc_l(103, 71, ALT), b"\x1bg");
    assert_eq!(enc_l(103, 71, SHIFT | ALT), b"\x1bG");
    assert_eq!(enc_l(103, 71, CONTROL), b"\x07");
    assert_eq!(enc_l(103, 71, CONTROL | ALT), b"\x1b\x07");
    assert_eq!(enc_l(104, 72, 0), b"h");
    assert_eq!(enc_l(104, 72, SHIFT), b"H");
    assert_eq!(enc_l(104, 72, ALT), b"\x1bh");
    assert_eq!(enc_l(104, 72, SHIFT | ALT), b"\x1bH");
    assert_eq!(enc_l(104, 72, CONTROL), b"\x08");
    assert_eq!(enc_l(104, 72, CONTROL | ALT), b"\x1b\x08");
    assert_eq!(enc_l(105, 73, 0), b"i");
    assert_eq!(enc_l(105, 73, SHIFT), b"I");
    assert_eq!(enc_l(105, 73, ALT), b"\x1bi");
    assert_eq!(enc_l(105, 73, SHIFT | ALT), b"\x1bI");
    assert_eq!(enc_l(105, 73, CONTROL), b"\x09");
    assert_eq!(enc_l(105, 73, CONTROL | ALT), b"\x1b\x09");
    assert_eq!(enc_l(106, 74, 0), b"j");
    assert_eq!(enc_l(106, 74, SHIFT), b"J");
    assert_eq!(enc_l(106, 74, ALT), b"\x1bj");
    assert_eq!(enc_l(106, 74, SHIFT | ALT), b"\x1bJ");
    assert_eq!(enc_l(106, 74, CONTROL), b"\x0a");
    assert_eq!(enc_l(106, 74, CONTROL | ALT), b"\x1b\x0a");
    assert_eq!(enc_l(107, 75, 0), b"k");
    assert_eq!(enc_l(107, 75, SHIFT), b"K");
    assert_eq!(enc_l(107, 75, ALT), b"\x1bk");
    assert_eq!(enc_l(107, 75, SHIFT | ALT), b"\x1bK");
    assert_eq!(enc_l(107, 75, CONTROL), b"\x0b");
    assert_eq!(enc_l(107, 75, CONTROL | ALT), b"\x1b\x0b");
    assert_eq!(enc_l(108, 76, 0), b"l");
    assert_eq!(enc_l(108, 76, SHIFT), b"L");
    assert_eq!(enc_l(108, 76, ALT), b"\x1bl");
    assert_eq!(enc_l(108, 76, SHIFT | ALT), b"\x1bL");
    assert_eq!(enc_l(108, 76, CONTROL), b"\x0c");
    assert_eq!(enc_l(108, 76, CONTROL | ALT), b"\x1b\x0c");
    assert_eq!(enc_l(109, 77, 0), b"m");
    assert_eq!(enc_l(109, 77, SHIFT), b"M");
    assert_eq!(enc_l(109, 77, ALT), b"\x1bm");
    assert_eq!(enc_l(109, 77, SHIFT | ALT), b"\x1bM");
    assert_eq!(enc_l(109, 77, CONTROL), b"\x0d");
    assert_eq!(enc_l(109, 77, CONTROL | ALT), b"\x1b\x0d");
    assert_eq!(enc_l(110, 78, 0), b"n");
    assert_eq!(enc_l(110, 78, SHIFT), b"N");
    assert_eq!(enc_l(110, 78, ALT), b"\x1bn");
    assert_eq!(enc_l(110, 78, SHIFT | ALT), b"\x1bN");
    assert_eq!(enc_l(110, 78, CONTROL), b"\x0e");
    assert_eq!(enc_l(110, 78, CONTROL | ALT), b"\x1b\x0e");
    assert_eq!(enc_l(111, 79, 0), b"o");
    assert_eq!(enc_l(111, 79, SHIFT), b"O");
    assert_eq!(enc_l(111, 79, ALT), b"\x1bo");
    assert_eq!(enc_l(111, 79, SHIFT | ALT), b"\x1bO");
    assert_eq!(enc_l(111, 79, CONTROL), b"\x0f");
    assert_eq!(enc_l(111, 79, CONTROL | ALT), b"\x1b\x0f");
    assert_eq!(enc_l(112, 80, 0), b"p");
    assert_eq!(enc_l(112, 80, SHIFT), b"P");
    assert_eq!(enc_l(112, 80, ALT), b"\x1bp");
    assert_eq!(enc_l(112, 80, SHIFT | ALT), b"\x1bP");
    assert_eq!(enc_l(112, 80, CONTROL), b"\x10");
    assert_eq!(enc_l(112, 80, CONTROL | ALT), b"\x1b\x10");
    assert_eq!(enc_l(113, 81, 0), b"q");
    assert_eq!(enc_l(113, 81, SHIFT), b"Q");
    assert_eq!(enc_l(113, 81, ALT), b"\x1bq");
    assert_eq!(enc_l(113, 81, SHIFT | ALT), b"\x1bQ");
    assert_eq!(enc_l(113, 81, CONTROL), b"\x11");
    assert_eq!(enc_l(113, 81, CONTROL | ALT), b"\x1b\x11");
    assert_eq!(enc_l(114, 82, 0), b"r");
    assert_eq!(enc_l(114, 82, SHIFT), b"R");
    assert_eq!(enc_l(114, 82, ALT), b"\x1br");
    assert_eq!(enc_l(114, 82, SHIFT | ALT), b"\x1bR");
    assert_eq!(enc_l(114, 82, CONTROL), b"\x12");
    assert_eq!(enc_l(114, 82, CONTROL | ALT), b"\x1b\x12");
    assert_eq!(enc_l(115, 83, 0), b"s");
    assert_eq!(enc_l(115, 83, SHIFT), b"S");
    assert_eq!(enc_l(115, 83, ALT), b"\x1bs");
    assert_eq!(enc_l(115, 83, SHIFT | ALT), b"\x1bS");
    assert_eq!(enc_l(115, 83, CONTROL), b"\x13");
    assert_eq!(enc_l(115, 83, CONTROL | ALT), b"\x1b\x13");
    assert_eq!(enc_l(116, 84, 0), b"t");
    assert_eq!(enc_l(116, 84, SHIFT), b"T");
    assert_eq!(enc_l(116, 84, ALT), b"\x1bt");
    assert_eq!(enc_l(116, 84, SHIFT | ALT), b"\x1bT");
    assert_eq!(enc_l(116, 84, CONTROL), b"\x14");
    assert_eq!(enc_l(116, 84, CONTROL | ALT), b"\x1b\x14");
    assert_eq!(enc_l(117, 85, 0), b"u");
    assert_eq!(enc_l(117, 85, SHIFT), b"U");
    assert_eq!(enc_l(117, 85, ALT), b"\x1bu");
    assert_eq!(enc_l(117, 85, SHIFT | ALT), b"\x1bU");
    assert_eq!(enc_l(117, 85, CONTROL), b"\x15");
    assert_eq!(enc_l(117, 85, CONTROL | ALT), b"\x1b\x15");
    assert_eq!(enc_l(118, 86, 0), b"v");
    assert_eq!(enc_l(118, 86, SHIFT), b"V");
    assert_eq!(enc_l(118, 86, ALT), b"\x1bv");
    assert_eq!(enc_l(118, 86, SHIFT | ALT), b"\x1bV");
    assert_eq!(enc_l(118, 86, CONTROL), b"\x16");
    assert_eq!(enc_l(118, 86, CONTROL | ALT), b"\x1b\x16");
    assert_eq!(enc_l(119, 87, 0), b"w");
    assert_eq!(enc_l(119, 87, SHIFT), b"W");
    assert_eq!(enc_l(119, 87, ALT), b"\x1bw");
    assert_eq!(enc_l(119, 87, SHIFT | ALT), b"\x1bW");
    assert_eq!(enc_l(119, 87, CONTROL), b"\x17");
    assert_eq!(enc_l(119, 87, CONTROL | ALT), b"\x1b\x17");
    assert_eq!(enc_l(120, 88, 0), b"x");
    assert_eq!(enc_l(120, 88, SHIFT), b"X");
    assert_eq!(enc_l(120, 88, ALT), b"\x1bx");
    assert_eq!(enc_l(120, 88, SHIFT | ALT), b"\x1bX");
    assert_eq!(enc_l(120, 88, CONTROL), b"\x18");
    assert_eq!(enc_l(120, 88, CONTROL | ALT), b"\x1b\x18");
    assert_eq!(enc_l(121, 89, 0), b"y");
    assert_eq!(enc_l(121, 89, SHIFT), b"Y");
    assert_eq!(enc_l(121, 89, ALT), b"\x1by");
    assert_eq!(enc_l(121, 89, SHIFT | ALT), b"\x1bY");
    assert_eq!(enc_l(121, 89, CONTROL), b"\x19");
    assert_eq!(enc_l(121, 89, CONTROL | ALT), b"\x1b\x19");
    assert_eq!(enc_l(122, 90, 0), b"z");
    assert_eq!(enc_l(122, 90, SHIFT), b"Z");
    assert_eq!(enc_l(122, 90, ALT), b"\x1bz");
    assert_eq!(enc_l(122, 90, SHIFT | ALT), b"\x1bZ");
    assert_eq!(enc_l(122, 90, CONTROL), b"\x1a");
    assert_eq!(enc_l(122, 90, CONTROL | ALT), b"\x1b\x1a");
}
