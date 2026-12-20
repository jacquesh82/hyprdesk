// Tests traduits de kitty_tests/screen.py et des vérifications d'écran de
// kitty_tests/parser.py — Copyright (C) 2016 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

use super::*;
use crate::Parser;
use crate::multicell::columns_are_complete;

fn screen() -> Screen {
    Screen::new(5, 5, 5)
}

fn draw(s: &mut Screen, t: &str) {
    let chars: Vec<u32> = t.chars().map(|c| c as u32).collect();
    s.draw(&chars);
}

fn parse(s: &mut Screen, b: impl AsRef<[u8]>) {
    Parser::new().feed(b.as_ref(), s);
}

fn pos(s: &Screen) -> (usize, usize) {
    (s.cursor.x, s.cursor.y)
}

fn lines(s: &Screen) -> Vec<String> {
    (0..s.lines()).map(|y| s.line_text(y)).collect()
}

fn wrapped(s: &Screen) -> Vec<bool> {
    (0..s.lines())
        .map(|y| {
            s.linebuf()
                .line(y)
                .last()
                .is_some_and(Cell::next_char_was_wrapped)
        })
        .collect()
}

fn set_bold(s: &mut Screen, v: bool) {
    s.cursor.style.attrs.set_bold(v);
}

fn bold(s: &Screen, y: usize, x: usize) -> bool {
    s.cell_style(y, x).attrs.bold()
}

#[test]
fn draw_fast() {
    let mut s = screen();
    draw(&mut s, "aaaaa");
    assert_eq!(s.line_text(0), "aaaaa");
    assert_eq!(pos(&s), (5, 0));
    draw(&mut s, &"b".repeat(7));
    assert!(s.linebuf().is_continued(1));
    assert!(s.linebuf().is_continued(2));
    assert_eq!(s.line_text(1), "bbbbb");
    assert_eq!(s.line_text(2), "bb");
    assert_eq!(pos(&s), (2, 2));
    draw(&mut s, &"c".repeat(15));
    assert_eq!(s.line_text(0), "bbbbb");
    assert_eq!(s.line_text(1), "bbccc");

    // Sans renvoi à la ligne.
    s.reset();
    s.modes.decawm = false;
    draw(&mut s, "0123456789");
    assert_eq!(s.line_text(0), "01239");
    assert_eq!(pos(&s), (5, 0));
    draw(&mut s, "ab");
    assert_eq!(s.line_text(0), "0123b");
    assert_eq!(pos(&s), (5, 0));

    // En mode insertion.
    s.reset();
    s.modes.irm = true;
    draw(&mut s, &"12345".repeat(5));
    s.cursor_move(5, -1, true);
    assert_eq!(pos(&s), (0, 4));
    draw(&mut s, "ab");
    assert_eq!(s.line_text(4), "ab123");
    assert_eq!(pos(&s), (2, 4));
}

#[test]
fn draw_char() {
    let mut s = screen();
    draw(&mut s, "ココx");
    assert_eq!(s.line_text(0), "ココx");
    let widths: Vec<usize> = (0..5).map(|x| s.cell_width_at(0, x)).collect();
    assert_eq!(widths, [2, 0, 2, 0, 1]);
    assert_eq!(pos(&s), (5, 0));
    draw(&mut s, "ニチハ");
    assert_eq!(s.line_text(0), "ココx");
    assert_eq!(s.line_text(1), "ニチ");
    assert_eq!(s.line_text(2), "ハ");
    assert_eq!(pos(&s), (2, 2));
    draw(&mut s, "Ƶ̧\u{308}");
    assert_eq!(s.line_text(2), "ハƵ̧\u{308}");
    assert_eq!(pos(&s), (3, 2));
    draw(&mut s, "xy");
    draw(&mut s, "\u{306}");
    assert_eq!(s.line_text(2), "ハƵ̧\u{308}xy\u{306}");
    assert_eq!(pos(&s), (5, 2));
    draw(&mut s, &"c".repeat(15));
    assert_eq!(s.line_text(0), "ニチ");
    s.reset();
    let qt = format!("{}\u{306}", "a".repeat(s.columns()));
    draw(&mut s, &qt);
    assert_eq!(s.line_text(0), qt);
    s.reset();
    draw(&mut s, &"a".repeat(5));
    draw(&mut s, "\u{306}");
    assert_eq!(s.line_text(0), qt);
    s.reset();
    draw(&mut s, &"a".repeat(5));
    s.linefeed();
    s.carriage_return();
    draw(&mut s, "\u{306}");
    assert_eq!(s.line_text(0), "aaaaa");

    // Sans renvoi à la ligne.
    s.reset();
    s.modes.decawm = false;
    draw(&mut s, "0\u{306}12345\u{306}6789\u{306}");
    assert_eq!(s.line_text(0), "0\u{306}1239\u{306}");
    assert_eq!(pos(&s), (5, 0));
    draw(&mut s, "ab\u{306}");
    assert_eq!(s.line_text(0), "0\u{306}123b\u{306}");
    assert_eq!(pos(&s), (5, 0));

    // En mode insertion.
    s.reset();
    let text = "1\u{306}2345";
    s.modes.irm = true;
    draw(&mut s, &text.repeat(5));
    assert_eq!(s.line_text(0), text);
    s.cursor_move(5, -1, true);
    assert_eq!(pos(&s), (0, 4));
    draw(&mut s, "a\u{306}b");
    assert_eq!(s.line_text(4), "a\u{306}b1\u{306}23");
    assert_eq!(pos(&s), (2, 4));

    // Tabulation gardée dans le texte.
    let mut s = Screen::new(5, 32, 5);
    draw(&mut s, "a\tb");
    let mut out = String::new();
    line::line_as_ansi(
        s.linebuf().line(0),
        &s.store,
        &mut CellStyle::default(),
        &mut out,
    );
    assert_eq!(out, "a\tb");
}

#[test]
fn rep() {
    let mut s = screen();
    draw(&mut s, "a");
    parse(&mut s, b"\x1b[b");
    assert_eq!(s.line_text(0), "aa");
    parse(&mut s, b"\x1b[3b");
    assert_eq!(s.line_text(0), "aaaaa");
    draw(&mut s, " ");
    parse(&mut s, b"\x1b[3b");
    assert_eq!(s.line_text(1), "    ");
}

#[test]
fn scroll_huge_count() {
    let mut s = screen();
    for i in 0..s.lines() {
        draw(&mut s, &i.to_string());
        if i + 1 < s.lines() {
            parse(&mut s, b"\r\n");
        }
    }
    parse(&mut s, b"\x1b[2147483647S");
    assert!(lines(&s).iter().all(|l| l.trim().is_empty()));
}

#[test]
fn graphemes() {
    let mut s = screen();
    let q = "\u{1f469}\u{1f3fd}";
    draw(&mut s, q);
    assert_eq!(s.line_text(0), q);
    assert_eq!(s.cursor.x, 2);

    let flag = "\u{1f1ee}\u{1f1f3}";
    let mut s = screen();
    draw(&mut s, flag);
    assert_eq!(s.line_text(0), flag);
    assert_eq!(s.cursor.x, 2);
    let mut s = screen();
    draw(&mut s, "a");
    draw(&mut s, "\u{1f1ee}");
    draw(&mut s, "b");
    assert_eq!(s.line_text(0), "a\u{1f1ee}b");
    assert_eq!(s.cursor.x, 4);

    let mut s = Screen::new(5, 20, 5);
    let q = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}";
    draw(&mut s, q);
    assert_eq!(s.line_text(0), q);
    assert_eq!(s.cursor.x, 2);
    for z in ['\u{200b}', '\u{200c}', '\u{200d}'] {
        s.reset();
        let q = format!("X{z}Y");
        draw(&mut s, &q);
        assert_eq!(s.line_text(0), q);
        assert_eq!(s.cursor.x, 2);
    }

    // 23 marques au plus par cellule, en plus du caractère.
    let mut s = Screen::new(2, 300, 0);
    let q = format!("e{}", "\u{301}".repeat(23)).repeat(300);
    draw(&mut s, &q);
    assert_eq!(s.line_text(0), q);
}

#[test]
fn char_manipulation() {
    let mut s = screen();
    let init = |s: &mut Screen| {
        s.reset();
        draw(s, "abcde");
        set_bold(s, true);
        s.cursor_move(4, -1, true);
        assert_eq!(s.cursor.x, 1);
    };
    init(&mut s);
    s.insert_characters(2);
    assert_eq!(s.line_text(0), "a  bc");
    assert!(bold(&s, 0, 1));
    s.cursor_move(1, -1, true);
    s.insert_characters(20);
    assert_eq!(s.line_text(0), "");
    draw(&mut s, "xココ");
    s.cursor_move(5, -1, true);
    s.insert_characters(1);
    assert_eq!(s.line_text(0), " xコ");
    assert_eq!(s.cell_width_at(0, 2), 2);

    init(&mut s);
    s.delete_characters(2);
    assert_eq!(s.line_text(0), "ade");
    assert!(bold(&s, 0, 4));
    assert!(!bold(&s, 0, 2));
    let mut s = screen();
    s.set_margins(1, 2);
    s.cursor.y = 3;
    draw(&mut s, "abcde");
    s.cursor.x = 0;
    s.delete_characters(2);
    assert_eq!(s.line_text(s.cursor.y), "cde");

    // ICH et DCH sans effet en attente de renvoi à la ligne.
    for op in [
        Screen::insert_characters as fn(&mut Screen, u32),
        Screen::delete_characters,
    ] {
        s.reset();
        Handler::cursor_position(&mut s, 2, 1);
        draw(&mut s, "xy");
        Handler::cursor_position(&mut s, 1, 1);
        draw(&mut s, "ab界c");
        assert_eq!(s.cursor.x, s.columns());
        op(&mut s, 1);
        assert_eq!(s.line_text(0), "ab界c");
        assert_eq!(s.line_text(1), "xy");
    }

    init(&mut s);
    s.erase_characters(2);
    assert_eq!(s.line_text(0), "a  de");
    assert!(bold(&s, 0, 1));
    assert!(!bold(&s, 0, 4));
    s.erase_characters(20);
    assert_eq!(s.line_text(0), "a");

    init(&mut s);
    s.erase_in_line_impl(0, false);
    assert_eq!(s.line_text(0), "a");
    assert!(bold(&s, 0, 1));
    assert!(!bold(&s, 0, 0));
    init(&mut s);
    s.erase_in_line_impl(1, false);
    assert_eq!(s.line_text(0), "  cde");
    init(&mut s);
    s.erase_in_line_impl(2, false);
    assert_eq!(s.line_text(0), "");
    init(&mut s);
    s.erase_in_line_impl(2, true);
    assert!((0..5).all(|x| !bold(&s, 0, x)));
}

#[test]
fn erase_in_screen() {
    let mut s = screen();
    let init = |s: &mut Screen| {
        s.reset();
        draw(s, &"12345".repeat(5));
        s.cursor.x = 2;
        s.cursor.y = 1;
        set_bold(s, true);
        assert_eq!(wrapped(s), [true, true, true, true, false]);
    };
    init(&mut s);
    s.erase_in_display_impl(0, false);
    assert_eq!(lines(&s), ["12345", "12", "", "", ""]);
    assert_eq!(wrapped(&s), [true, false, false, false, false]);
    init(&mut s);
    s.erase_in_display_impl(1, false);
    assert_eq!(lines(&s), ["", "   45", "12345", "12345", "12345"]);
    assert_eq!(wrapped(&s), [false, true, true, true, false]);
    init(&mut s);
    s.erase_in_display_impl(2, false);
    assert!(lines(&s).iter().all(String::is_empty));
    assert!(bold(&s, 0, 1));
    assert_eq!(wrapped(&s), [false; 5]);
    init(&mut s);
    s.erase_in_display_impl(2, true);
    assert!(lines(&s).iter().all(String::is_empty));
    assert_eq!(wrapped(&s), [false; 5]);
    assert!(!bold(&s, 0, 1));
}

#[test]
fn cursor_movement() {
    let mut s = screen();
    draw(&mut s, &"12345".repeat(5));
    s.cursor_up(2, false, -1);
    assert_eq!(pos(&s), (4, 2));
    s.cursor_up(1, true, -1);
    assert_eq!(pos(&s), (0, 1));
    s.cursor_forward(3);
    assert_eq!(pos(&s), (3, 1));
    s.cursor_move(1, -1, true);
    assert_eq!(pos(&s), (2, 1));
    s.cursor_up(1, false, 1);
    assert_eq!(pos(&s), (2, 2));
    s.cursor_up(5, true, 1);
    assert_eq!(pos(&s), (0, 4));

    let mut s = screen();
    draw(&mut s, &"12345".repeat(5));
    s.index_down();
    assert_eq!(s.line_text(4), "");
    for i in 0..4 {
        assert_eq!(s.line_text(i), "12345");
    }
    draw(&mut s, &"12345".repeat(5));
    s.cursor_up(5, false, -1);
    Handler::reverse_index(&mut s);
    assert_eq!(s.line_text(0), "");
    for i in 1..5 {
        assert_eq!(s.line_text(i), "12345");
    }
}

#[test]
fn backspace_wide_characters() {
    let mut s = screen();
    draw(&mut s, "⛅");
    assert_eq!(s.cursor.x, 2);
    s.backspace();
    draw(&mut s, " ");
    s.backspace();
    assert_eq!(s.cursor.x, 1);
}

#[test]
fn history_receives_scrolled_lines() {
    let mut s = Screen::new(2, 5, 4);
    for i in 0..7 {
        draw(&mut s, &i.to_string().repeat(7));
        s.carriage_return();
        s.linefeed();
    }
    // test_historybuf_continued_after_wraparound
    let h = &s.history;
    let cont: Vec<bool> = (0..h.count()).map(|y| h.line_wraps(y)).collect();
    assert_eq!(cont, [true, false, true, false]);
}

#[test]
fn parser_charsets_and_simple() {
    let mut s = screen();
    parse(&mut s, "\x1b)0\x0e/_");
    assert_eq!(s.line_text(0), "/\u{a0}");
    let mut s = screen();
    parse(&mut s, "\x1b(0/_");
    assert_eq!(s.line_text(0), "/\u{a0}");

    let mut s = screen();
    parse(&mut s, "12");
    assert_eq!((s.line_text(0).as_str(), s.cursor.x), ("12", 2));
    parse(&mut s, "3456");
    assert_eq!(s.line_text(0), "12345");
    assert_eq!(s.line_text(1), "6");
    parse(&mut s, b"\n123\n\r45");
    assert_eq!(s.line_text(1), "6");
    assert_eq!(s.line_text(2), " 123");
    assert_eq!(s.line_text(3), "45");
    parse(&mut s, b"\rabcde");
    assert_eq!(s.line_text(3), "abcde");
    parse(&mut s, "\rßxyz1");
    assert_eq!(s.line_text(3), "ßxyz1");
    parse(&mut s, "ニチ ");
    assert_eq!(s.line_text(4), "ニチ ");
    s.reset();
    parse(&mut s, "\u{84}\u{85}\u{88}\u{8d}\u{9b}\u{9c}");
    assert!((1..4).all(|y| s.line_text(y).is_empty()));
}

#[test]
fn parser_esc_and_csi_effects() {
    let mut s = screen();
    parse(&mut s, "12\x1bDa");
    assert_eq!(s.line_text(0), "12");
    assert_eq!(s.line_text(1), "  a");
    parse(&mut s, "\x1bc123");
    assert_eq!(s.line_text(0), "123");

    let mut s = screen();
    parse(&mut s, "abcde");
    s.cursor_move(5, -1, true);
    parse(&mut s, "x\x1b[2@y");
    assert_eq!(s.line_text(0), "xy bc");
    parse(&mut s, "\x1b[H");
    assert_eq!(pos(&s), (0, 0));
    parse(&mut s, "\x1b[00000000003;0000000000000002H");
    assert_eq!(pos(&s), (1, 2));
    s.reset();
    parse(&mut s, "\x1b[1;2;3;4;7;9;34;44m");
    let a = s.cursor.style.attrs;
    assert!(a.bold() && a.italic() && a.reverse() && a.strike() && a.dim());
    assert_eq!(a.decoration(), 1);
    assert_eq!(
        (s.cursor.style.fg, s.cursor.style.bg),
        (4 << 8 | 1, 4 << 8 | 1)
    );
    parse(&mut s, "\x1b[38;5;1;48;5;7m");
    assert_eq!(
        (s.cursor.style.fg, s.cursor.style.bg),
        (1 << 8 | 1, 7 << 8 | 1)
    );
    parse(&mut s, "\x1b[38;2;1;2;3;48;2;7;8;9m");
    assert_eq!(s.cursor.style.fg, 1 << 24 | 2 << 16 | 3 << 8 | 2);
    assert_eq!(s.cursor.style.bg, 7 << 24 | 8 << 16 | 9 << 8 | 2);
    s.reset();
    parse(&mut s, "\x1b[1;2;3;4:5;7;9;34;44m");
    assert_eq!(s.cursor.style.attrs.decoration(), 5);
    // test_malformed_csi_subparam_does_not_corrupt_sgr
    let mut s = screen();
    parse(&mut s, b"\x1b[?:m\x1b[31m");
    assert_eq!(s.cursor.style.fg, 1 << 8 | 1);
}

#[test]
fn parser_reports() {
    let mut s = screen();
    parse(&mut s, "\x1b[5n");
    assert_eq!(s.take_response(), b"\x1b[0n");
    parse(&mut s, "\x1b[6n");
    assert_eq!(s.take_response(), b"\x1b[1;1R");
    parse(&mut s, "12345\x1b[6n");
    assert_eq!(s.take_response(), b"\x1b[2;1R");
    s.modes.decckm = true;
    parse(&mut s, "\x1b[?1$p");
    assert_eq!(s.take_response(), b"\x1b[?1;1$y");
    parse(&mut s, "\x1b[?1l");
    assert!(!s.modes.decckm);
    parse(&mut s, "\x1b[?1$p");
    assert_eq!(s.take_response(), b"\x1b[?1;2$y");
    parse(&mut s, "\x1b[2;4r");
    parse(&mut s, "\x1b[14t\x1b[14;2t");
    assert_eq!(s.take_response(), b"\x1b[4;100;50t\x1b[4;100;50t");
    assert_eq!(s.margins(), (1, 3));
    parse(&mut s, "\x1b[r");
    assert_eq!(s.margins(), (0, 4));
    parse(&mut s, "\x1b[1 q");
    assert!(!s.cursor.non_blinking);
    assert_eq!(s.cursor.shape, CursorShape::Block);

    parse(&mut s, "\x1b[?2026$p");
    assert_eq!(s.take_response(), b"\x1b[?2026;2$y");
    parse(&mut s, "\x1b[?2026h\x1b[?2026$p");
    assert_eq!(s.take_response(), b"\x1b[?2026;1$y");
    parse(&mut s, "\x1b[?2026l\x1b[?2026$p");
    assert_eq!(s.take_response(), b"\x1b[?2026;2$y");
    parse(&mut s, "\x1bP=1s\x1b\\\x1b[?2026$p");
    assert_eq!(s.take_response(), b"\x1b[?2026;1$y");
    parse(&mut s, "\x1bP=2s\x1b\\\x1b[?2026$p");
    assert_eq!(s.take_response(), b"\x1b[?2026;2$y");

    parse(&mut s, "\x1b[?998n");
    assert_eq!(s.take_response(), b"\x1b[?999;1n");
    parse(&mut s, "\x1b[?2033h");
    assert_eq!(s.take_response(), b"\x1b[?999;1n");
    parse(&mut s, "\x1b[?2033$p");
    assert_eq!(s.take_response(), b"\x1b[?2033;1$y");

    // test_da1
    parse(&mut s, "\x1b[c\x1b[0c");
    assert_eq!(s.take_response(), b"\x1b[?62;52;c\x1b[?62;52;c");
}

#[test]
fn parser_dcs_replies() {
    let mut s = screen();
    let q = "6b696e64"; // hexlify(b'kind')
    parse(&mut s, format!("a\x1bP+q{q}\x1b\\bcde"));
    assert_eq!(s.line_text(0), "abcde");
    assert_eq!(
        s.take_response(),
        format!("\x1bP1+r{q}=1b5b313b3242\x1b\\").as_bytes()
    );
    parse(&mut s, "\x1bP$q q\x1b\\");
    assert_eq!(s.take_response(), b"\x1bP1$r1 q\x1b\\");
    parse(&mut s, "\x1bP$qm\x1b\\");
    assert_eq!(s.take_response(), b"\x1bP1$rm\x1b\\");
    for sgr in ["0;34;102;1;2;3;4", "0;38:5:200;58:2:10:11:12"] {
        parse(&mut s, format!("\x1b[{sgr}m\x1bP$qm\x1b\\"));
        let r = String::from_utf8(s.take_response()).unwrap();
        let got = r
            .split_once('r')
            .unwrap()
            .1
            .split_once('m')
            .unwrap()
            .0
            .to_owned();
        let mut want: Vec<&str> = sgr.split(';').collect();
        let mut got: Vec<&str> = got.split(';').collect();
        want.sort();
        got.sort();
        assert_eq!(got, want);
    }
    parse(&mut s, "\x1bP$qr\x1b\\");
    let (t, b) = s.margins();
    assert_eq!(
        s.take_response(),
        format!("\x1bP1$r{};{}r\x1b\\", t + 1, b + 1).as_bytes()
    );
    // Une requête DECRQSS invalide n'est jamais renvoyée (CVE-2008-2383).
    parse(&mut s, "\x1bP$qm\x1b[6n\x1b\\");
    assert_eq!(s.take_response(), b"\x1bP0$r\x1b\\");
}

#[test]
fn parser_rep_and_deccara() {
    let mut s = Screen::new(5, 8, 5);
    parse(&mut s, "\x1b[1b");
    assert_eq!(s.line_text(0), "");
    parse(&mut s, "x\x1b[7b");
    assert_eq!(s.line_text(0), "xxxxxxxx");
    parse(&mut s, "\x1b[1;3H\x1b[byz\x1b[b");
    assert_eq!(s.line_text(0), "xxxyzzxx");
    s.reset();
    parse(&mut s, " \x1b[3b");
    assert_eq!(s.line_text(0), "    ");

    // test_deccara
    let mut s = screen();
    parse(&mut s, "\x1b[$r\x1b[;;;;4:3;38:5:10;48:2:1:2:3;1$r");
    for y in 0..5 {
        for x in 0..5 {
            let st = s.cell_style(y, x);
            assert!(st.attrs.bold() && !st.attrs.italic());
            assert_eq!(st.attrs.decoration(), 3);
            assert_eq!(st.fg, 10 << 8 | 1);
            assert_eq!(st.bg, 1 << 24 | 2 << 16 | 3 << 8 | 2);
        }
    }
    parse(&mut s, "\x1b[1;2;2;3;22;39$r");
    assert!(bold(&s, 0, 0));
    for x in 1..5 {
        assert!(!bold(&s, 0, x));
        assert_eq!(s.cell_style(0, x).fg, 0);
    }
    for x in 0..3 {
        assert!(!bold(&s, 1, x));
    }
    assert!(bold(&s, 1, 3));
    parse(&mut s, "\x1b[2*x\x1b[3;2;4;3;34$r\x1b[*x");
    for y in 2..4 {
        for x in 0..5 {
            let want = if !(1..=2).contains(&x) {
                10 << 8 | 1
            } else {
                4 << 8 | 1
            };
            assert_eq!(s.cell_style(y, x).fg, want, "{y} {x}");
        }
    }
    let before: Vec<Vec<bool>> = (0..5)
        .map(|y| (0..5).map(|x| bold(&s, y, x)).collect())
        .collect();
    for seq in [
        "\x1b[100;1;100;5;22$r",
        "\x1b[99999999;1;99999999;5;22$r",
        "\x1b[10;20;10;2;22$r",
        "\x1b[3;4;3;2;22$r",
    ] {
        parse(&mut s, seq);
        let after: Vec<Vec<bool>> = (0..5)
            .map(|y| (0..5).map(|x| bold(&s, y, x)).collect())
            .collect();
        assert_eq!(before, after, "{seq:?}");
    }
}

#[test]
fn alternate_screen_and_saved_cursor() {
    let mut s = screen();
    parse(&mut s, "main\x1b[?1049h");
    assert!(!s.is_main_screen());
    assert_eq!(s.line_text(0), "");
    assert_eq!(pos(&s), (0, 0));
    parse(&mut s, "alt\x1b[?1049l");
    assert!(s.is_main_screen());
    assert_eq!(s.line_text(0), "main");
    assert_eq!(pos(&s), (4, 0));
    parse(&mut s, "\x1b[?1049$p");
    assert_eq!(s.take_response(), b"\x1b[?1049;2$y");
    // Les lignes de l'écran alternatif ne vont pas dans l'historique.
    let mut s = Screen::new(2, 5, 10);
    parse(&mut s, "\x1b[?1049h1\r\n2\r\n3\r\n4");
    assert_eq!(s.history.count(), 0);
    parse(&mut s, "\x1b[?1049l1\r\n2\r\n3");
    assert_eq!(s.history.count(), 1);
}

#[test]
fn key_encoding_flags_stack() {
    let mut s = screen();
    let flags = |s: &mut Screen| {
        parse(s, "\x1b[?u");
        String::from_utf8(s.take_response()).unwrap()
    };
    assert_eq!(flags(&mut s), "\x1b[?0u");
    parse(&mut s, "\x1b[>1u");
    assert_eq!(flags(&mut s), "\x1b[?1u");
    parse(&mut s, "\x1b[>3u");
    assert_eq!(s.key_encoding_flags(), 3);
    parse(&mut s, "\x1b[=8;2u");
    assert_eq!(s.key_encoding_flags(), 11);
    parse(&mut s, "\x1b[<u");
    assert_eq!(s.key_encoding_flags(), 1);
    parse(&mut s, "\x1b[?1049h");
    assert_eq!(s.key_encoding_flags(), 0);
    parse(&mut s, "\x1b[?1049l");
    assert_eq!(s.key_encoding_flags(), 1);
    parse(&mut s, "\x1b[<10u");
    assert_eq!(s.key_encoding_flags(), 0);
}

#[test]
fn tab_stops() {
    // D'après vttest/main.c.
    let mut s = Screen::new(2, 80, 5);
    Handler::cursor_position(&mut s, 1, 1);
    s.clear_tab_stop(3);
    for _ in (1..s.columns() - 1).step_by(3) {
        s.cursor_forward(3);
        s.set_tab_stop();
    }
    Handler::cursor_position(&mut s, 1, 4);
    for _ in (4..s.columns() - 1).step_by(6) {
        s.clear_tab_stop(0);
        s.cursor_forward(6);
    }
    Handler::cursor_position(&mut s, 1, 7);
    s.clear_tab_stop(2);
    Handler::cursor_position(&mut s, 1, 1);
    for _ in (1..s.columns() - 1).step_by(6) {
        s.tab();
        draw(&mut s, "*");
    }
    assert_eq!(s.line_text(0), "\t*".repeat(13));

    let mut s = Screen::new(2, 4, 5);
    draw(&mut s, "aaaX\tbbbb");
    assert_eq!(s.line_text(0) + &s.line_text(1), "aaaXbbbb");

    // DECST8C
    let mut s = Screen::new(2, 20, 5);
    s.clear_tab_stop(3);
    s.reset_tab_stops();
    Handler::cursor_position(&mut s, 1, 1);
    s.tab();
    assert_eq!(s.cursor.x, 8);
    s.tab();
    assert_eq!(s.cursor.x, 16);
    let mut s = Screen::new(2, 20, 5);
    s.clear_tab_stop(3);
    parse(&mut s, b"\x1b[?5W");
    Handler::cursor_position(&mut s, 1, 1);
    s.tab();
    assert_eq!(s.cursor.x, 8);
}

#[test]
fn backspace() {
    let mut s = screen();
    let q = "a".repeat(s.columns());
    for use_bs in [true, false] {
        let bs = |s: &mut Screen| {
            if use_bs {
                // Comme le noyau.
                draw(s, "\x08 \x08");
            } else {
                s.cursor_move(1, -1, true);
                draw(s, " ");
                s.cursor_move(1, -1, true);
            }
        };
        s.reset();
        draw(&mut s, &q);
        draw(&mut s, "b");
        bs(&mut s);
        assert_eq!(s.line_text(0), q);
        assert_eq!(s.line_text(1), " ");
        assert_eq!(s.cursor.x, 0);
        bs(&mut s);
        assert_eq!(s.line_text(0), format!("{} ", &q[..q.len() - 1]));
        assert_eq!(s.line_text(1), " ");
    }
    // CUB ne remonte pas sur la ligne précédente.
    s.reset();
    draw(&mut s, &format!("{q}b"));
    assert_eq!(pos(&s), (1, 1));
    parse(&mut s, b"\x1b[100D");
    assert_eq!(pos(&s), (0, 1));
}

#[test]
fn margins() {
    // D'après vttest/main.c (sans DECCOLM, qui demande le redimensionnement).
    let mut s = Screen::new(24, 80, 5);
    let nl = |s: &mut Screen| {
        s.carriage_return();
        s.linefeed();
    };
    let at = |s: &mut Screen, l: usize, c: usize| Handler::cursor_position(s, l as u32, c as u32);
    let cols = s.columns();
    let region = s.lines() - 6;
    s.set_margins(3, (region + 3) as u32);
    s.set_mode(6, true);
    for i in 0..26u8 {
        let ch = (b'A' + i) as char;
        let lower = ch.to_ascii_lowercase().to_string();
        let ch = ch.to_string();
        match i % 4 {
            0 => {
                at(&mut s, region + 1, 1);
                draw(&mut s, &ch);
                at(&mut s, region + 1, cols);
                draw(&mut s, &lower);
                nl(&mut s);
            }
            1 => {
                at(&mut s, region, cols);
                draw(
                    &mut s,
                    &format!("{}{ch}", ((b'A' + i - 1) as char).to_ascii_lowercase()),
                );
                at(&mut s, region + 1, cols);
                draw(&mut s, &ch);
                s.backspace();
                draw(&mut s, &lower);
                nl(&mut s);
            }
            2 => {
                at(&mut s, region + 1, cols);
                draw(&mut s, &ch);
                s.backspace();
                s.backspace();
                s.tab();
                s.tab();
                draw(&mut s, &lower);
                at(&mut s, region + 1, 2);
                s.backspace();
                draw(&mut s, &ch);
                nl(&mut s);
            }
            _ => {
                at(&mut s, region + 1, 1);
                nl(&mut s);
                at(&mut s, region, 1);
                draw(&mut s, &ch);
                at(&mut s, region, cols);
                draw(&mut s, &lower);
            }
        }
    }
    for ln in 2..region + 2 {
        let c = (b'I' + (ln - 2) as u8) as char;
        let before = if ln % 4 == 0 { '\t' } else { ' ' };
        assert_eq!(
            s.line_text(ln),
            format!(
                "{c}{}{before}{}",
                " ".repeat(cols - 3),
                c.to_ascii_lowercase()
            ),
            "ligne {ln}"
        );
    }
    s.reset_mode(6, true);

    // Hors des marges.
    let mut s = Screen::new(10, 10, 5);
    s.set_margins(4, 6);
    Handler::cursor_position(&mut s, 0, 0);
    assert_eq!(s.cursor.y, 0);
    nl(&mut s);
    assert_eq!(s.cursor.y, 1);
    s.cursor.y = s.lines() - 1;
    Handler::reverse_index(&mut s);
    assert_eq!(s.cursor.y, 8);
}

fn buf_text(s: &Screen) -> String {
    lines(s).join("\n")
}

fn history_text(s: &Screen) -> String {
    (0..s.history.count())
        .map(|i| s.history.line_as_string(i, &s.store))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn scroll_margins_and_history() {
    for (top, bottom, screen_text, hist) in [
        (0, 5, "4\n5\n6\n7\n\n", "3\n2\n1\n0"),
        (2, 6, "0\n4\n5\n6\n7\n", ""),
        (2, 5, "0\n5\n6\n7\n\n", ""),
    ] {
        let mut s = Screen::new(6, 80, 4);
        s.set_margins(top, bottom);
        for i in 0..8 {
            draw(&mut s, &i.to_string());
            s.linefeed();
            s.carriage_return();
        }
        assert_eq!(buf_text(&s), screen_text, "marges {top} {bottom}");
        assert_eq!(history_text(&s), hist, "marges {top} {bottom}");
    }
}

#[test]
fn reverse_scroll_from_scrollback() {
    let mut s = Screen::new(3, 5, 10);
    parse(&mut s, "1\r\n2\r\n3\r\n4\r\n5");
    assert_eq!(buf_text(&s), "3\n4\n5");
    assert_eq!(s.history.count(), 2);
    parse(&mut s, "\x1b[+T");
    assert_eq!(buf_text(&s), "2\n3\n4");
    assert_eq!(s.history.count(), 1);
    parse(&mut s, "\x1b[T");
    assert_eq!(buf_text(&s), "\n2\n3");
    assert_eq!(s.history.count(), 1);
}

/// `as_text(screen, add_history=True)` de kitty : historique puis écran, un
/// `\n` entre deux lignes sauf après une ligne renvoyée.
fn as_text(s: &Screen) -> String {
    let mut parts: Vec<(String, bool)> = (0..s.history.count())
        .rev()
        .map(|i| {
            (
                s.history.line_as_string(i, &s.store),
                s.history.line_wraps(i),
            )
        })
        .collect();
    for y in 0..s.lines() {
        let wraps = s
            .linebuf()
            .line(y)
            .last()
            .is_some_and(Cell::next_char_was_wrapped);
        parts.push((s.line_text(y), wraps));
    }
    let mut out = String::new();
    let n = parts.len();
    for (i, (t, wraps)) in parts.into_iter().enumerate() {
        out += &t;
        if i + 1 < n && !wraps {
            out.push('\n');
        }
    }
    out
}

fn history_str(s: &Screen) -> String {
    history_text(s)
}

fn char_at_cursor(s: &Screen) -> String {
    let mut out = String::new();
    s.cell_string(s.cursor.y, s.cursor.x, &mut out);
    out
}

#[test]
fn resize_rewraps() {
    // Une ligne coupée entre l'historique et l'écran est recousue.
    let mut s = Screen::new(4, 4, 4);
    let mut text = String::new();
    for i in 0..5 {
        text += &if i == 2 {
            "abcd".to_owned()
        } else {
            (i + 1).to_string().repeat(4)
        };
    }
    draw(&mut s, &text);
    assert!(s.history.line_wraps(0));
    s.cursor.x = 1;
    s.cursor.y = 1;
    assert_eq!(char_at_cursor(&s), "b");
    s.resize(4, 6);
    assert!(s.history.line_wraps(0));
    assert_eq!(history_str(&s), "111122");
    assert_eq!(as_text(&s), format!("{text}\n"));
    assert_eq!(pos(&s), (3, 0));
    assert_eq!(char_at_cursor(&s), "b");

    let mut s = Screen::new(4, 4, 4);
    draw(&mut s, "1111222");
    s.linefeed();
    s.carriage_return();
    draw(&mut s, "333344445555");
    s.resize(4, 6);
    assert_eq!(history_str(&s), "111122");
    assert_eq!(s.line_text(0), "2");
    assert_eq!(as_text(&s), "1111222\n333344445555\n");

    let mut s = Screen::new(4, 4, 4);
    draw(&mut s, "1111😸2");
    s.linefeed();
    s.carriage_return();
    s.index_down();
    s.index_down();
    s.resize(4, 5);
    assert_eq!(history_str(&s), "1111");
    assert!(s.history.line_wraps(0));
    assert_eq!(as_text(&s), "1111😸2\n\n\n");

    let mut s = Screen::new(4, 4, 4);
    draw(&mut s, &text);
    s.cursor.x = 1;
    s.cursor.y = 1;
    s.resize(4, 8);
    assert_eq!(char_at_cursor(&s), "b");
    assert_eq!(history_str(&s), "11112222");
    assert_eq!(as_text(&s), format!("{text}\n\n"));
    assert_eq!(pos(&s), (1, 0));
}

#[test]
fn resize_keeps_trailing_blank_line() {
    let mut s = Screen::new(5, 5, 15);
    for i in 0..3 {
        draw(&mut s, &format!("oo{i}"));
        s.index_down();
        s.carriage_return();
    }
    draw(&mut s, "$ pp");
    s.index_down();
    s.carriage_return();
    s.resize(5, 2);
    assert!(s.line_text(s.cursor.y).is_empty());
    assert_eq!(s.cursor.x, 0);

    let mut s = Screen::new(5, 5, 15);
    for i in 0..3 {
        draw(&mut s, &format!("oo{i}"));
        s.index_down();
        s.carriage_return();
    }
    draw(&mut s, &"p".repeat(7));
    s.carriage_return();
    s.resize(5, 2);
    assert!(!s.line_text(s.cursor.y).is_empty());

    let mut s = screen();
    draw(&mut s, "12345");
    s.carriage_return();
    s.index_down();
    s.resize(5, 4);
    let got: Vec<String> = (0..=s.cursor.y).map(|y| s.line_text(y)).collect();
    assert_eq!(got, ["1234", "5", ""]);
}

#[test]
fn resize_height_and_width() {
    let mut s = Screen::new(5, 5, 6);
    draw(
        &mut s,
        &(0..5).map(|i| i.to_string().repeat(5)).collect::<String>(),
    );
    s.resize(3, 10);
    assert_eq!(s.line_text(0), "0000011111");
    assert_eq!(s.line_text(1), "2222233333");
    assert_eq!(s.line_text(2), "44444");
    s.resize(5, 1);
    assert_eq!(s.line_text(0), "4");
    assert_eq!(history_str(&s), "3\n3\n3\n3\n3\n2");

    let mut s = Screen::new(5, 5, 20);
    draw(
        &mut s,
        &(0..10).map(|i| i.to_string().repeat(5)).collect::<String>(),
    );
    assert_eq!(buf_text(&s), "55555\n66666\n77777\n88888\n99999");
    let before = as_text(&s);
    s.resize(5, 2);
    assert_eq!(as_text(&s), before);
    assert_eq!(buf_text(&s), "88\n88\n89\n99\n99");

    let mut s = screen();
    draw(&mut s, "aaaaa");
    s.carriage_return();
    s.linefeed();
    draw(&mut s, "bb");
    s.resize(5, 3);
    assert_eq!(buf_text(&s), "aaa\naa\nbb\n\n");
    s.cursor.x = 0;
    s.cursor.y = 0;
    draw(&mut s, "xxx");
    s.carriage_return();
    s.linefeed();
    draw(&mut s, "xx");
    s.resize(5, 7);
    assert_eq!(buf_text(&s), "xxx\nxx\nbb\n\n");
}

#[test]
fn cursor_after_resize() {
    let line = |s: &mut Screen, t: &str| {
        draw(s, t);
        s.linefeed();
        s.carriage_return();
    };
    let mut s = screen();
    line(&mut s, "123");
    line(&mut s, "123");
    let y = s.cursor.y;
    s.resize(5, 4);
    assert_eq!(s.cursor.y, y);

    let mut s = Screen::new(8, 5, 5);
    line(&mut s, "one");
    draw(&mut s, "two three four five |||");
    s.resize(10, 7);
    assert!(s.line_text(s.cursor.y).contains('|'));

    let mut s = screen();
    line(&mut s, "a");
    let x = s.cursor.x;
    s.resize(4, 5);
    assert_eq!(s.cursor.x, x);

    let mut s = screen();
    draw(&mut s, "abc");
    let x = s.cursor.x;
    s.resize(7, 5);
    assert_eq!(s.cursor.x, x);
    s.cursor.x = 0;
    s.resize(5, 5);
    assert_eq!(s.cursor.x, 0);
}

#[test]
fn scrollback_fill_after_resize() {
    let prepare = |content: &[&str]| {
        let mut s = screen();
        s.fill_enlarged_window = true;
        for l in content {
            draw(&mut s, l);
            s.linefeed();
            s.carriage_return();
        }
        s
    };
    let digits: Vec<String> = (0..6).map(|i| i.to_string()).collect();
    let digits: Vec<&str> = digits.iter().map(String::as_str).collect();
    let mut s = prepare(&digits);
    assert_eq!(lines(&s), ["2", "3", "4", "5", ""]);
    s.reverse_scroll_impl(2, true);
    assert_eq!(lines(&s), ["0", "1", "2", "3", "4"]);

    let mut s = prepare(&digits);
    let dist = s.lines() - s.cursor.y;
    s.resize(7, 5);
    assert_eq!(lines(&s), ["0", "1", "2", "3", "4", "5", ""]);
    assert_eq!(s.lines() - s.cursor.y, dist);

    let threes = "3".repeat(15);
    let mut s = prepare(&["0", "1", "2", &threes]);
    assert_eq!(lines(&s), ["2", "33333", "33333", "33333", ""]);
    s.resize(7, 12);
    assert_eq!(lines(&s), ["0", "1", "2", "333333333333", "333", "", ""]);

    let mut s = prepare(&["0", "1", "2", "33333"]);
    assert_eq!(lines(&s), ["0", "1", "2", "33333", ""]);
    s.resize(6, 4);
    assert_eq!(lines(&s), ["0", "1", "2", "3333", "3", ""]);

    let mut s = prepare(&["0", "1", "2", &threes]);
    s.resize(5, 12);
    assert_eq!(lines(&s), ["1", "2", "333333333333", "333", ""]);

    let mut s = prepare(&["0", "1", "2", &threes]);
    s.resize(4, 12);
    assert_eq!(lines(&s), ["2", "333333333333", "333", ""]);

    let mut s = screen();
    s.fill_enlarged_window = true;
    draw(&mut s, &format!("{}abcde", "x".repeat(5 * 5 * 2)));
    s.carriage_return();
    s.linefeed();
    draw(&mut s, ">");
    assert_eq!(lines(&s), ["xxxxx", "xxxxx", "xxxxx", "abcde", ">"]);
    s.resize(7, 5);
    assert_eq!(
        lines(&s),
        ["xxxxx", "xxxxx", "xxxxx", "xxxxx", "xxxxx", "abcde", ">"]
    );
}

#[test]
fn resize_keeps_custom_tab_stops() {
    let mut s = Screen::new(2, 20, 5);
    s.clear_tab_stop(3);
    Handler::cursor_position(&mut s, 1, 5);
    s.set_tab_stop();
    Handler::cursor_position(&mut s, 1, 13);
    s.set_tab_stop();
    s.resize(2, 30);
    Handler::cursor_position(&mut s, 1, 1);
    for want in [4, 12, 24] {
        s.tab();
        assert_eq!(s.cursor.x, want);
    }
    s.resize(2, 15);
    Handler::cursor_position(&mut s, 1, 1);
    for want in [4, 12] {
        s.tab();
        assert_eq!(s.cursor.x, want);
    }
}

#[test]
fn random_resizes_keep_invariants() {
    // Générateur reproductible (xorshift).
    let mut state = 0x2545f4914f6cdd1du64;
    let mut next = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    let pieces = [
        "abc",
        "日本",
        "😸",
        "e\u{301}",
        "\t",
        "\r\n",
        "\x1b[2J",
        "\x1b[3;1H",
        "\x1b[1;31mrouge\x1b[m",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b7",
        "\x1b8",
        "\x1b[5S",
        "\x1b[2@",
        "\x1b[3P",
        "\x1b[2L",
        "\x1b[M",
    ];
    for seed in 0..200 {
        let mut s = Screen::new(
            1 + next(8) as usize,
            1 + next(12) as usize,
            next(30) as usize,
        );
        s.fill_enlarged_window = seed % 2 == 0;
        let mut p = Parser::new();
        for _ in 0..40 {
            if next(5) == 0 {
                s.resize(1 + next(10) as usize, 1 + next(14) as usize);
            } else {
                p.feed(
                    pieces[next(pieces.len() as u64) as usize].as_bytes(),
                    &mut s,
                );
            }
            assert!(s.cursor.y < s.lines(), "seed {seed}");
            assert!(s.cursor.x <= s.columns(), "seed {seed}");
            for y in 0..s.lines() {
                let cells = s.linebuf().line(y);
                assert_eq!(cells.len(), s.columns());
                for x in 0..cells.len() {
                    assert!(
                        !cells[x].is_multicell()
                            || columns_are_complete(cells, &char_columns(cells, x)),
                        "seed {seed} : caractère large incomplet ligne {y}"
                    );
                }
            }
            for i in 0..s.history.count() {
                assert!(s.history.line(i).len() <= s.columns());
            }
        }
    }
}

#[test]
fn hyperlinks() {
    let mut s = Screen::new(3, 10, 5);
    parse(&mut s, "a\x1b]8;;https://a.example\x1b\\bc\x1b]8;;\x1b\\d");
    let link = |s: &Screen, x: usize| s.linebuf().line(0)[x].hyperlink;
    assert_eq!(link(&s, 0), 0);
    assert_ne!(link(&s, 1), 0);
    assert_eq!(link(&s, 1), link(&s, 2));
    assert_eq!(link(&s, 3), 0);
    assert_eq!(s.hyperlinks.url(link(&s, 1)), Some("https://a.example"));
    // Même identifiant et même adresse : même lien ; autre identifiant : autre lien.
    parse(
        &mut s,
        "\x1b]8;id=x;https://a.example\x1b\\e\x1b]8;id=x;https://a.example\x1b\\f\x1b]8;id=y;https://a.example\x1b\\g\x1b]8;;\x1b\\",
    );
    assert_eq!(link(&s, 4), link(&s, 5));
    assert_ne!(link(&s, 5), link(&s, 6));
    // L'écran alternatif repart sans lien actif.
    parse(&mut s, "\x1b]8;;https://b.example\x1b\\\x1b[?1049h");
    assert_eq!(s.active_hyperlink(), 0);
    s.reset();
    assert_eq!(s.hyperlinks.url(1), None);
}

#[test]
fn dynamic_colors() {
    let mut s = screen();
    parse(&mut s, "\x1b]4;1;?\x07");
    assert_eq!(s.take_response(), b"\x1b]4;1;rgb:cccc/0404/0303\x1b\\");
    parse(
        &mut s,
        "\x1b]4;1;#102030;2;rgb:ff/00/00\x07\x1b]4;1;?;2;?\x07",
    );
    assert_eq!(
        s.take_response(),
        b"\x1b]4;1;rgb:1010/2020/3030\x1b\\\x1b]4;2;rgb:ffff/0000/0000\x1b\\"
    );
    assert!(s.take_events().contains(&ScreenEvent::ColorsChanged));
    parse(&mut s, "\x1b]104;1\x07");
    assert_eq!(s.colors.table(1), 0xcc0403);
    assert_eq!(s.colors.table(2), 0xff0000);
    parse(&mut s, "\x1b]104\x07");
    assert_eq!(s.colors.table(2), 0x19cb00);

    parse(&mut s, "\x1b]10;?\x07\x1b]11;?\x07");
    assert_eq!(
        s.take_response(),
        b"\x1b]10;rgb:dddd/dddd/dddd\x1b\\\x1b]11;rgb:0000/0000/0000\x1b\\"
    );
    // Plusieurs valeurs : codes successifs.
    parse(&mut s, "\x1b]10;#ffffff;#202020\x07");
    assert_eq!(
        (s.colors.foreground(), s.colors.background()),
        (0xffffff, 0x202020)
    );
    parse(&mut s, "\x1b]110\x07");
    assert_eq!(s.colors.foreground(), 0xdddddd);
    assert_eq!(s.colors.background(), 0x202020);
    parse(&mut s, "\x1b]111\x07\x1b]12;red\x07");
    assert_eq!(s.colors.background(), 0);
    assert_eq!(s.colors.dynamic(Dynamic::Cursor), Some(0xff0000));

    // Piles : CSI # P / # Q, OSC 30001 / 30101.
    parse(&mut s, "\x1b[#P\x1b]4;5;#010101\x07\x1b[#R");
    assert_eq!(s.take_response(), b"\x1b[1;1#Q");
    assert_eq!(s.colors.table(5), 0x010101);
    parse(&mut s, "\x1b[#Q");
    assert_eq!(s.colors.table(5), 0xcb1ed1);
    parse(&mut s, "\x1b]30001\x07\x1b]11;#333333\x07\x1b]30101\x07");
    assert_eq!(s.colors.background(), 0);
    // RIS oublie les changements du programme.
    parse(&mut s, "\x1b]4;5;#010101\x07\x1bc");
    assert_eq!(s.colors.table(5), 0xcb1ed1);
}

#[test]
fn shell_integration() {
    let mut s = Screen::new(5, 20, 5);
    parse(
        &mut s,
        "\x1b]133;A\x07$ \x1b]133;C;cmdline=ls\x07\r\nfichier\r\n\x1b]133;D;0\x07\x1b]133;A;k=s\x07",
    );
    assert_eq!(s.linebuf().attrs(0).prompt_kind, PromptKind::OutputStart);
    assert_eq!(
        s.linebuf().attrs(2).prompt_kind,
        PromptKind::SecondaryPrompt
    );
    let ev: Vec<ScreenEvent> = s.take_events();
    assert_eq!(
        ev,
        [
            ScreenEvent::PromptStart { secondary: false },
            ScreenEvent::CommandStart {
                cmdline: "ls".into()
            },
            ScreenEvent::CommandFinished { status: "0".into() },
            ScreenEvent::PromptStart { secondary: true },
        ]
    );
    assert!(!s.command_running());
    parse(&mut s, "\x1b]133;C\x07");
    assert!(s.command_running());
}

#[test]
fn osc_events() {
    let mut s = screen();
    parse(
        &mut s,
        "\x1b]0;titre\x07\x1b]7;file://hote/home/moi\x07\x1b]9;fini\x07\x1b]52;c;YWJj\x07\x1b]7501;state=working\x07\x07",
    );
    assert_eq!(
        s.take_events(),
        [
            ScreenEvent::Title("titre".into()),
            ScreenEvent::Icon("titre".into()),
            ScreenEvent::Cwd("file://hote/home/moi".into()),
            ScreenEvent::Notification {
                code: 9,
                payload: b"fini".to_vec()
            },
            ScreenEvent::Clipboard {
                code: 52,
                payload: b"c;YWJj".to_vec()
            },
            ScreenEvent::ProgramStatus("state=working".into()),
            ScreenEvent::Bell,
        ]
    );
}

#[test]
fn osc_133_début_de_saisie_et_ligne_encodée() {
    let mut s = Screen::new(4, 20, 10);
    assert_eq!(s.input_start(), None);
    parse(&mut s, "\x1b]133;A\x07moi $ \x1b]133;B\x07ls");
    let abs = s.absolute_line_of_visible(0);
    assert_eq!(s.input_start(), Some((abs, 6)));
    // La commande part : plus de saisie, ligne décodée.
    s.take_events();
    parse(
        &mut s,
        "\x1b]133;C;cmdline_url=echo%20%C3%A9t%C3%A9%25%0Afin\x07",
    );
    assert_eq!(s.input_start(), None);
    assert!(s.take_events().contains(&ScreenEvent::CommandStart {
        cmdline: "echo été%\nfin".into()
    }));
    // Un « % » qui n'encode rien reste tel quel.
    parse(&mut s, "\x1b]133;C;cmdline_url=50%\x07");
    assert!(s.take_events().contains(&ScreenEvent::CommandStart {
        cmdline: "50%".into()
    }));
    // Nouvelle invite après défilement : la marque suit la ligne absolue.
    parse(
        &mut s,
        "\r\na\r\nb\r\nc\r\nd\r\n\x1b]133;A\x07$ \x1b]133;B\x07",
    );
    let abs = s.absolute_line_of_visible(s.cursor.y);
    assert_eq!(s.input_start(), Some((abs, 2)));
    // Écran alternatif, changement de taille : plus de marque.
    parse(&mut s, "\x1b[?1049h");
    assert_eq!(s.input_start(), None);
    parse(&mut s, "\x1b[?1049l");
    assert_eq!(s.input_start(), Some((abs, 2)));
    s.resize(4, 30);
    assert_eq!(s.input_start(), None);
}
