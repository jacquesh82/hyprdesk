// Tests traduits de kitty_tests/parser.py — Copyright (C) 2016 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.
//
// Seule la partie « commandes reçues par l'écran » est traduite ici ; les
// vérifications sur l'état de l'écran (lignes, curseur, réponses) le seront
// avec le portage de screen.c (MLG-449).

use hyprterm_vt::{Handler, Parser, Region};

/// Argument d'une commande, comme le vidage de kitty le donne à Python.
#[derive(Debug, Clone, PartialEq)]
enum A {
    S(String),
    I(i64),
    N,
}

impl From<&str> for A {
    fn from(s: &str) -> Self {
        A::S(s.to_owned())
    }
}
impl From<String> for A {
    fn from(s: String) -> Self {
        A::S(s)
    }
}
impl From<i64> for A {
    fn from(n: i64) -> Self {
        A::I(n)
    }
}
impl From<i32> for A {
    fn from(n: i32) -> Self {
        A::I(n as i64)
    }
}
impl From<u32> for A {
    fn from(n: u32) -> Self {
        A::I(n as i64)
    }
}
impl From<bool> for A {
    fn from(b: bool) -> Self {
        A::I(b as i64)
    }
}

type Cmd = Vec<A>;

macro_rules! cmd {
    ($($x:expr),* $(,)?) => { vec![$(A::from($x)),*] };
}

fn d(s: &str) -> Cmd {
    cmd!["draw", s]
}

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn opt(b: Option<&[u8]>) -> A {
    b.map_or(A::N, |b| A::S(s(b)))
}

/// Vidage des commandes, comme `CmdDump` des tests de kitty.
#[derive(Default)]
struct Dump(Vec<Cmd>);

impl Dump {
    fn push(&mut self, c: Cmd) {
        self.0.push(c);
    }

    /// Fusionne les `draw` consécutifs.
    fn result(&self) -> Vec<Cmd> {
        let mut out = Vec::new();
        let mut current = String::new();
        for c in &self.0 {
            if c[0] == A::from("draw") {
                if let A::S(t) = &c[1] {
                    current.push_str(t);
                }
            } else {
                if !current.is_empty() {
                    out.push(d(&current));
                    current.clear();
                }
                out.push(c.clone());
            }
        }
        if !current.is_empty() {
            out.push(d(&current));
        }
        out
    }
}

fn sgr_params(params: &[i32], is_group: bool, region: Option<Region>) -> String {
    let mut s = String::new();
    if let Some(r) = region {
        s += &format!("{};{};{};{};", r.top, r.left, r.bottom, r.right);
    }
    let sep = if is_group { ":" } else { ";" };
    s += &params
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(sep);
    s
}

impl Handler for Dump {
    fn report_error(&mut self, msg: &str) {
        self.push(cmd![msg]);
    }
    fn draw_text(&mut self, chars: &[u32]) {
        for &ch in chars {
            match ch {
                0x07 => self.push(cmd!["screen_bell"]),
                0x08 => self.push(cmd!["screen_backspace"]),
                0x09 => self.push(cmd!["screen_tab"]),
                0x0f => self.push(cmd!["screen_change_charset", 0]),
                0x0e => self.push(cmd!["screen_change_charset", 1]),
                0x0a..=0x0c => self.push(cmd!["screen_linefeed"]),
                0x0d => self.push(cmd!["screen_carriage_return"]),
                c if c >= 0x20 => self.push(d(&char::from_u32(c).unwrap().to_string())),
                _ => {}
            }
        }
    }
    fn reset(&mut self) {
        self.push(cmd!["screen_reset"]);
    }
    fn index(&mut self) {
        self.push(cmd!["screen_index"]);
    }
    fn nel(&mut self) {
        self.push(cmd!["screen_nel"]);
    }
    fn reverse_index(&mut self) {
        self.push(cmd!["screen_reverse_index"]);
    }
    fn set_tab_stop(&mut self) {
        self.push(cmd!["screen_set_tab_stop"]);
    }
    fn save_cursor(&mut self) {
        self.push(cmd!["screen_save_cursor"]);
    }
    fn restore_cursor(&mut self) {
        self.push(cmd!["screen_restore_cursor"]);
    }
    fn normal_keypad_mode(&mut self) {
        self.push(cmd!["screen_normal_keypad_mode"]);
    }
    fn alternate_keypad_mode(&mut self) {
        self.push(cmd!["screen_alternate_keypad_mode"]);
    }
    fn align(&mut self) {
        self.push(cmd!["screen_align"]);
    }
    fn designate_charset(&mut self, which: u32, charset: u32) {
        self.push(cmd!["screen_designate_charset", which, charset]);
    }
    fn set_title(&mut self, t: &[u8]) {
        self.push(cmd!["set_title", s(t)]);
    }
    fn set_icon(&mut self, t: &[u8]) {
        self.push(cmd!["set_icon", s(t)]);
    }
    fn set_color_table_color(&mut self, code: i32, p: &[u8]) {
        self.push(cmd!["set_color_table_color", code, s(p)]);
    }
    fn process_cwd_notification(&mut self, code: i32, p: &[u8]) {
        self.push(cmd!["process_cwd_notification", code, s(p)]);
    }
    fn set_active_hyperlink(&mut self, id: Option<&[u8]>, url: Option<&[u8]>) {
        self.push(vec![A::from("set_active_hyperlink"), opt(id), opt(url)]);
    }
    fn desktop_notify(&mut self, code: i32, p: &[u8]) {
        self.push(cmd!["desktop_notify", code, s(p)]);
    }
    fn set_dynamic_color(&mut self, code: i32, p: &[u8]) {
        self.push(cmd!["set_dynamic_color", code, s(p)]);
    }
    fn color_control(&mut self, code: i32, p: &[u8]) {
        self.push(cmd!["color_control", code, s(p)]);
    }
    fn clipboard_control(&mut self, code: i32, p: &[u8]) {
        self.push(cmd!["clipboard_control", code, s(p)]);
    }
    fn shell_prompt_marking(&mut self, p: &[u8]) {
        self.push(cmd!["shell_prompt_marking", 133, s(p)]);
    }
    fn file_transmission(&mut self, p: &[u8]) {
        self.push(cmd!["file_transmission", s(p)]);
    }
    fn push_dynamic_colors(&mut self) {
        self.push(cmd!["screen_push_dynamic_colors"]);
    }
    fn pop_dynamic_colors(&mut self) {
        self.push(cmd!["screen_pop_dynamic_colors"]);
    }
    fn osc_context(&mut self, p: &[u8]) {
        self.push(cmd!["osc_context", s(p)]);
    }
    fn program_status_report(&mut self, p: &[u8]) {
        self.push(cmd!["program_status_report", s(p)]);
    }
    fn activation_token_request(&mut self, p: &[u8]) {
        self.push(cmd!["activation_token_request", s(p)]);
    }
    fn request_capabilities(&mut self, kind: u8, q: &[u8]) {
        self.push(cmd!["screen_request_capabilities", kind as i64, s(q)]);
    }
    fn start_pending_mode(&mut self) -> bool {
        self.push(cmd!["screen_start_pending_mode"]);
        true
    }
    fn stop_pending_mode(&mut self) -> bool {
        self.push(cmd!["screen_stop_pending_mode"]);
        true
    }
    fn kitty_dcs(&mut self, name: &'static str, p: &[u8]) {
        self.push(cmd![name, s(p)]);
    }
    fn insert_characters(&mut self, n: u32) {
        self.push(cmd!["screen_insert_characters", n]);
    }
    fn repeat_character(&mut self, n: u32) {
        self.push(cmd!["screen_repeat_character", n]);
    }
    fn cursor_up2(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_up2", n]);
    }
    fn cursor_down(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_down", n]);
    }
    fn cursor_forward(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_forward", n]);
    }
    fn cursor_back1(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_back1", n]);
    }
    fn cursor_down1(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_down1", n]);
    }
    fn cursor_up1(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_up1", n]);
    }
    fn cursor_to_column(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_to_column", n]);
    }
    fn cursor_to_line(&mut self, n: u32) {
        self.push(cmd!["screen_cursor_to_line", n]);
    }
    fn backtab(&mut self, n: u32) {
        self.push(cmd!["screen_backtab", n]);
    }
    fn tabn(&mut self, n: u32) {
        self.push(cmd!["screen_tabn", n]);
    }
    fn cursor_position(&mut self, l: u32, c: u32) {
        self.push(cmd!["screen_cursor_position", l, c]);
    }
    fn erase_in_display(&mut self, n: u32, p: bool) {
        self.push(cmd!["screen_erase_in_display", n, p]);
    }
    fn erase_in_line(&mut self, n: u32, p: bool) {
        self.push(cmd!["screen_erase_in_line", n, p]);
    }
    fn insert_lines(&mut self, n: u32) {
        self.push(cmd!["screen_insert_lines", n]);
    }
    fn delete_lines(&mut self, n: u32) {
        self.push(cmd!["screen_delete_lines", n]);
    }
    fn delete_characters(&mut self, n: u32) {
        self.push(cmd!["screen_delete_characters", n]);
    }
    fn erase_characters(&mut self, n: u32) {
        self.push(cmd!["screen_erase_characters", n]);
    }
    fn push_colors(&mut self, n: u32) {
        self.push(cmd!["screen_push_colors", n]);
    }
    fn pop_colors(&mut self, n: u32) {
        self.push(cmd!["screen_pop_colors", n]);
    }
    fn report_color_stack(&mut self) {
        self.push(cmd!["screen_report_color_stack"]);
    }
    fn reset_tab_stops(&mut self) {
        self.push(cmd!["screen_reset_tab_stops"]);
    }
    fn report_device_attributes(&mut self, n: u32, sm: u8) {
        self.push(cmd!["report_device_attributes", n, sm as i64]);
    }
    fn clear_tab_stop(&mut self, n: u32) {
        self.push(cmd!["screen_clear_tab_stop", n]);
    }
    fn set_mode(&mut self, m: u32, p: bool) {
        self.push(cmd!["screen_set_mode", m, p]);
    }
    fn reset_mode(&mut self, m: u32, p: bool) {
        self.push(cmd!["screen_reset_mode", m, p]);
    }
    fn save_mode(&mut self, m: u32, p: bool) {
        self.push(cmd!["screen_save_mode", m, p]);
    }
    fn restore_mode(&mut self, m: u32, p: bool) {
        self.push(cmd!["screen_restore_mode", m, p]);
    }
    fn save_modes(&mut self) {
        self.push(cmd!["screen_save_modes"]);
    }
    fn restore_modes(&mut self) {
        self.push(cmd!["screen_restore_modes"]);
    }
    fn report_device_status(&mut self, n: u32, p: bool) {
        self.push(cmd!["report_device_status", n, p]);
    }
    fn report_size(&mut self, a: u32, b: u32) {
        self.push(cmd!["screen_report_size", a, b]);
    }
    fn manipulate_title_stack(&mut self, a: u32, b: u32) {
        self.push(cmd!["screen_manipulate_title_stack", a, b]);
    }
    fn report_key_encoding_flags(&mut self) {
        self.push(cmd!["screen_report_key_encoding_flags"]);
    }
    fn set_key_encoding_flags(&mut self, a: u32, b: u32) {
        self.push(cmd!["screen_set_key_encoding_flags", a, b]);
    }
    fn push_key_encoding_flags(&mut self, n: u32) {
        self.push(cmd!["screen_push_key_encoding_flags", n]);
    }
    fn pop_key_encoding_flags(&mut self, n: u32) {
        self.push(cmd!["screen_pop_key_encoding_flags", n]);
    }
    fn set_margins(&mut self, a: u32, b: u32) {
        self.push(cmd!["screen_set_margins", a, b]);
    }
    fn select_graphic_rendition(&mut self, params: &[i32], is_group: bool, region: Option<Region>) {
        let name = if region.is_some() {
            "deccara"
        } else {
            "select_graphic_rendition"
        };
        self.push(cmd![name, sgr_params(params, is_group, region)]);
    }
    fn decsace(&mut self, n: u32) {
        self.push(cmd!["screen_decsace", n]);
    }
    fn set_bidi_direction(&mut self, a: u32, b: u32) {
        self.push(cmd!["screen_set_bidi_direction", a, b]);
    }
    fn set_cursor(&mut self, n: u32, sec: u8) {
        self.push(cmd!["screen_set_cursor", n, sec as i64]);
    }
    fn multi_cursor(&mut self, kind: i32, params: &[i32]) {
        let mut v = kind.to_string();
        for (i, p) in params.iter().enumerate() {
            v += &format!("{}{p}", if i == 0 { ";" } else { ":" });
        }
        self.push(cmd!["screen_multi_cursor", v]);
    }
    fn xtversion(&mut self, n: u32) {
        self.push(cmd!["screen_xtversion", n]);
    }
    fn scroll(&mut self, n: u32) {
        self.push(cmd!["screen_scroll", n]);
    }
    fn reverse_scroll_and_fill_from_scrollback(&mut self, n: u32) {
        self.push(cmd!["screen_reverse_scroll_and_fill_from_scrollback", n]);
    }
    fn reverse_scroll(&mut self, n: u32) {
        self.push(cmd!["screen_reverse_scroll", n]);
    }
    fn report_mode_status(&mut self, n: u32, p: bool) {
        self.push(cmd!["report_mode_status", n, p]);
    }
    fn soft_reset(&mut self) {
        self.push(cmd!["screen_soft_reset"]);
    }
    fn modify_other_keys(&mut self, a: u32, b: u32) {
        self.push(cmd!["screen_modify_other_keys", a, b]);
    }
}

/// Analyse `x` et compare les commandes reçues à `expected`.
#[track_caller]
fn pb(p: &mut Parser, x: impl AsRef<[u8]>, expected: &[Cmd]) {
    let mut dump = Dump::default();
    p.feed(x.as_ref(), &mut dump);
    assert_eq!(
        dump.result(),
        expected,
        "entrée : {:?}",
        String::from_utf8_lossy(x.as_ref())
    );
}

fn sgr(params: &[&str]) -> Vec<Cmd> {
    params
        .iter()
        .map(|p| cmd!["select_graphic_rendition", *p])
        .collect()
}

#[test]
fn charsets() {
    let mut p = Parser::new();
    pb(&mut p, b"\xc3", &[]);
    pb(&mut p, b"\xa1", &[d("á")]);
    let mut p = Parser::new();
    pb(
        &mut p,
        "\x1b)0\x0e/_",
        &[
            cmd!["screen_designate_charset", 1, '0' as i64],
            cmd!["screen_change_charset", 1],
            d("/_"),
        ],
    );
    let mut p = Parser::new();
    pb(
        &mut p,
        "\x1b(0/_",
        &[cmd!["screen_designate_charset", 0, '0' as i64], d("/_")],
    );
}

#[test]
fn parser_threading() {
    // Séquences coupées entre deux lectures.
    let mut p = Parser::new();
    pb(&mut p, "a\x1b]2;some title", &[d("a")]);
    pb(
        &mut p,
        " full\x1b\\",
        &[cmd!["set_title", "some title full"]],
    );
    pb(&mut p, "a\x1b]", &[d("a")]);
    pb(&mut p, "2;title\x1b\\", &[cmd!["set_title", "title"]]);
    pb(&mut p, "a\x1b", &[d("a")]);
    pb(&mut p, "]2;title\x1b\\", &[cmd!["set_title", "title"]]);
    pb(&mut p, "a\x1b]2;some title\x1b", &[d("a")]);
    pb(&mut p, "\\b", &[cmd!["set_title", "some title"], d("b")]);
    pb(&mut p, "1\x1b", &[d("1")]);
    pb(&mut p, "E2", &[cmd!["screen_nel"], d("2")]);
    pb(&mut p, "1\x1b[2", &[d("1")]);
    pb(
        &mut p,
        "3mx",
        &[cmd!["select_graphic_rendition", "23"], d("x")],
    );
    pb(&mut p, "1\x1b", &[d("1")]);
    pb(
        &mut p,
        "[23mx",
        &[cmd!["select_graphic_rendition", "23"], d("x")],
    );
    pb(&mut p, "1\x1b[", &[d("1")]);
    pb(
        &mut p,
        "23mx",
        &[cmd!["select_graphic_rendition", "23"], d("x")],
    );
    assert_eq!(p.pending(), 0);
}

#[test]
fn simple_parsing() {
    let mut p = Parser::new();
    pb(&mut p, "12", &[d("12")]);
    pb(&mut p, "3456", &[d("3456")]);
    pb(
        &mut p,
        b"\n123\n\r45",
        &[
            cmd!["screen_linefeed"],
            d("123"),
            cmd!["screen_linefeed"],
            cmd!["screen_carriage_return"],
            d("45"),
        ],
    );
    pb(
        &mut p,
        b"\rabcde",
        &[cmd!["screen_carriage_return"], d("abcde")],
    );
    pb(
        &mut p,
        "\rßxyz1",
        &[cmd!["screen_carriage_return"], d("ßxyz1")],
    );
    pb(&mut p, "ニチ ", &[d("ニチ ")]);
    let c1 = "\u{84}\u{85}\u{88}\u{8d}\u{8e}\u{8f}\u{90}\u{96}\u{97}\u{98}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}";
    pb(&mut p, c1, &[d(c1)]);
    pb(&mut p, &"😀".as_bytes()[..3], &[]);
    pb(
        &mut p,
        "\x1b\x1b%a",
        &[d("\u{fffd}"), cmd!["Unknown char after ESC: 0x1b"], d("%a")],
    );
}

#[test]
fn esc_codes() {
    let mut p = Parser::new();
    pb(&mut p, "12\x1bDa", &[d("12"), cmd!["screen_index"], d("a")]);
    pb(
        &mut p,
        "\x1bxa",
        &[
            cmd![format!("Unknown char after ESC: 0x{:x}", b'x')],
            d("a"),
        ],
    );
    pb(&mut p, "\x1bc123", &[cmd!["screen_reset"], d("123")]);
    pb(
        &mut p,
        "\x1b.\x1ba",
        &[
            cmd!["Unhandled charset related escape code: 0x2e 0x1b"],
            d("a"),
        ],
    );
}

#[test]
fn csi_codes() {
    let mut p = Parser::new();
    pb(&mut p, "abcde", &[d("abcde")]);
    pb(
        &mut p,
        "x\x1b[2@y",
        &[d("x"), cmd!["screen_insert_characters", 2], d("y")],
    );
    pb(
        &mut p,
        "x\x1b[2;7@y",
        &[d("x"), cmd!["CSI code @ has 2 > 1 parameters"], d("y")],
    );
    pb(
        &mut p,
        "x\x1b[2;-7@y",
        &[d("x"), cmd!["CSI code @ has 2 > 1 parameters"], d("y")],
    );
    pb(
        &mut p,
        "x\x1b[-0001234567890@y",
        &[
            d("x"),
            cmd!["CSI code @ is not allowed to have negative parameter (-1234567890)"],
            d("y"),
        ],
    );
    pb(
        &mut p,
        "x\x1b[2-3@y",
        &[
            d("x"),
            cmd!["Invalid character in CSI: 3 (0x33), ignoring the sequence"],
            d("@y"),
        ],
    );
    pb(
        &mut p,
        "x\x1b[@y",
        &[d("x"), cmd!["screen_insert_characters", 1], d("y")],
    );
    pb(
        &mut p,
        "x\x1b[345@y",
        &[d("x"), cmd!["screen_insert_characters", 345], d("y")],
    );
    pb(
        &mut p,
        "x\x1b[345;@y",
        &[d("x"), cmd!["screen_insert_characters", 345], d("y")],
    );
    pb(&mut p, "\x1b[H", &[cmd!["screen_cursor_position", 1, 1]]);
    pb(&mut p, "\x1b[4H", &[cmd!["screen_cursor_position", 4, 1]]);
    pb(&mut p, "\x1b[4;0H", &[cmd!["screen_cursor_position", 4, 0]]);
    pb(&mut p, "\x1b[3;2H", &[cmd!["screen_cursor_position", 3, 2]]);
    pb(
        &mut p,
        "\x1b[3;2;H",
        &[cmd!["screen_cursor_position", 3, 2]],
    );
    pb(
        &mut p,
        "\x1b[00000000003;0000000000000002H",
        &[cmd!["screen_cursor_position", 3, 2]],
    );
    pb(
        &mut p,
        "\x1b[0001234567890H",
        &[cmd!["screen_cursor_position", 1234567890, 1]],
    );
    pb(&mut p, "\x1b[J", &[cmd!["screen_erase_in_display", 0, 0]]);
    pb(&mut p, "\x1b[?J", &[cmd!["screen_erase_in_display", 0, 1]]);
    pb(&mut p, "\x1b[?2J", &[cmd!["screen_erase_in_display", 2, 1]]);
    pb(&mut p, "\x1b[h", &[]);
    pb(
        &mut p,
        "\x1b[20;4h",
        &[
            cmd!["screen_set_mode", 20, 0],
            cmd!["screen_set_mode", 4, 0],
        ],
    );
    pb(
        &mut p,
        "\x1b[?1000;1004h",
        &[
            cmd!["screen_set_mode", 1000, 1],
            cmd!["screen_set_mode", 1004, 1],
        ],
    );
    pb(
        &mut p,
        "\x1b[20;4;20l",
        &[
            cmd!["screen_reset_mode", 20, 0],
            cmd!["screen_reset_mode", 4, 0],
            cmd!["screen_reset_mode", 20, 0],
        ],
    );
    pb(
        &mut p,
        "\x1b[=c",
        &[cmd!["report_device_attributes", 0, 61]],
    );

    pb(
        &mut p,
        "\x1b[1;2;3;4;7;9;34;44m",
        &sgr(&["1;2;3;4;7;9;34;44"]),
    );
    pb(&mut p, "\x1b[38;5;1;48;5;7m", &sgr(&["38:5:1", "48:5:7"]));
    pb(
        &mut p,
        "\x1b[38;2;1;2;3;48;2;7;8;9m",
        &sgr(&["38:2:1:2:3", "48:2:7:8:9"]),
    );
    pb(&mut p, "\x1b[0;2m", &sgr(&["0;2"]));
    pb(&mut p, "\x1b[;2m", &sgr(&["0;2"]));
    pb(&mut p, "\x1b[m", &sgr(&["0"]));
    pb(&mut p, "\x1b[1;;2m", &sgr(&["1;0;2"]));
    pb(&mut p, "\x1b[38;5;1m", &sgr(&["38:5:1"]));
    pb(&mut p, "\x1b[58;2;1;2;3m", &sgr(&["58:2:1:2:3"]));
    pb(&mut p, "\x1b[38;2;1;2;3m", &sgr(&["38:2:1:2:3"]));
    pb(&mut p, "\x1b[1001:2:1:2:3m", &sgr(&["1001:2:1:2:3"]));
    pb(
        &mut p,
        "\x1b[38:2:1:2:3;48:5:9;58;5;7m",
        &sgr(&["38:2:1:2:3", "48:5:9", "58:5:7"]),
    );
    pb(
        &mut p,
        "\x1b[1;2;3;4:5;7;9;34;44m",
        &sgr(&["1;2;3", "4:5", "7;9;34;44"]),
    );
    pb(&mut p, "\x1b[5n", &[cmd!["report_device_status", 5, 0]]);
    pb(&mut p, "\x1b[6n", &[cmd!["report_device_status", 6, 0]]);
    pb(&mut p, "\x1b[?1$p", &[cmd!["report_mode_status", 1, 1]]);
    pb(&mut p, "\x1b[?1l", &[cmd!["screen_reset_mode", 1, 1]]);
    pb(&mut p, "\x1b[2;4r", &[cmd!["screen_set_margins", 2, 4]]);
    pb(&mut p, "\x1b[14t", &[cmd!["screen_report_size", 14, 0]]);
    pb(&mut p, "\x1b[14;2t", &[cmd!["screen_report_size", 14, 2]]);
    pb(&mut p, "\x1b[r", &[cmd!["screen_set_margins", 0, 0]]);
    pb(
        &mut p,
        "\x1b[1 q",
        &[cmd!["screen_set_cursor", 1, ' ' as i64]],
    );

    pb(
        &mut p,
        "\x1b[3 @",
        &[cmd!["Shift left escape code not implemented"]],
    );
    pb(
        &mut p,
        "\x1b[3 A",
        &[cmd!["Shift right escape code not implemented"]],
    );
    pb(
        &mut p,
        "\x1b[3;4 S",
        &[cmd![
            "Select presentation directions escape code not implemented"
        ]],
    );
    pb(&mut p, "\x1b[1T", &[cmd!["screen_reverse_scroll", 1]]);
    pb(&mut p, "\x1b[T", &[cmd!["screen_reverse_scroll", 1]]);
    pb(
        &mut p,
        "\x1b[+T",
        &[cmd!["screen_reverse_scroll_and_fill_from_scrollback", 1]],
    );

    pb(
        &mut p,
        "\x1b[?2026$p",
        &[cmd!["report_mode_status", 2026, 1]],
    );
    pb(&mut p, "\x1b[?2026h", &[cmd!["screen_set_mode", 2026, 1]]);
    pb(&mut p, "\x1b[?2026l", &[cmd!["screen_reset_mode", 2026, 1]]);
    pb(
        &mut p,
        "\x1b[?998n",
        &[cmd!["report_device_status", 998, 1]],
    );
    pb(&mut p, "\x1b[?2033h", &[cmd!["screen_set_mode", 2033, 1]]);
    pb(
        &mut p,
        "\x1b[?2033$p",
        &[cmd!["report_mode_status", 2033, 1]],
    );
}

#[test]
fn malformed_csi_subparam_does_not_corrupt_sgr() {
    // kitty #10434 : `\e[?:m` marque is_sub_param[0] ; la SGR suivante ne
    // doit pas être refusée.
    let mut p = Parser::new();
    let mut dump = Dump::default();
    p.feed(b"\x1b[?:m\x1b[31m", &mut dump);
    assert_eq!(
        dump.result().last(),
        Some(&cmd!["select_graphic_rendition", "31"])
    );
}

#[test]
fn csi_separator_after_max_params() {
    let mut p = Parser::new();
    let too_many = cmd!["CSI escape code has too many parameters, ignoring it"];
    pb(
        &mut p,
        format!("\x1b[{}1:2m\x1b[31m", "1;".repeat(255)),
        &[too_many, cmd!["select_graphic_rendition", "31"]],
    );
    pb(
        &mut p,
        format!("\x1b[{}m\x1b[31m", "1;".repeat(256)),
        &[
            cmd!["select_graphic_rendition", vec!["1"; 256].join(";")],
            cmd!["select_graphic_rendition", "31"],
        ],
    );
}

/// Générateur pseudo-aléatoire reproductible (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9e3779b97f4a7c15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545f4914f6cdd1d)
    }
    fn random(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn randint(&mut self, a: u64, b: u64) -> u64 {
        a + self.next() % (b - a + 1)
    }
    fn choice<'a>(&mut self, s: &'a [&'a str]) -> &'a str {
        s[self.next() as usize % s.len()]
    }
}

#[test]
fn csi_parse_simple() {
    // Le chemin rapide doit donner exactement le même résultat que l'analyse
    // octet par octet, y compris pour les séquences qu'il ne prend pas.
    fn param(rng: &mut Rng) -> String {
        let r = rng.random();
        if r < 0.7 {
            rng.randint(0, 300).to_string()
        } else if r < 0.8 {
            String::new()
        } else if r < 0.85 {
            "9".repeat(rng.randint(15, 20) as usize)
        } else if r < 0.9 {
            format!("-{}", rng.randint(0, 9))
        } else {
            format!(
                "{}{}",
                rng.choice(&["\n", "\x08", "\r", " ", "$", "\x07"]),
                rng.randint(0, 9)
            )
        }
    }
    fn csi(rng: &mut Rng) -> String {
        let mut ans = String::from("\x1b[");
        if rng.random() < 0.3 {
            ans += rng.choice(&["?", ">", "<", "="]);
        }
        let n = if rng.random() < 0.99 {
            [0, 1, 1, 2, 3, 5, 8][rng.next() as usize % 7]
        } else {
            rng.randint(250, 260) as usize
        };
        for i in 0..n {
            if i > 0 {
                ans += rng.choice(&[";", ";", ";", ":"]);
            }
            ans += &param(rng);
        }
        if rng.random() < 0.05 {
            ans += rng.choice(&[" ", "$", "\"", "!"]);
        }
        let trailers: Vec<String> = "mmmHJKABCDEGbrhlsun@`dXPLMSTx~q"
            .chars()
            .map(String::from)
            .collect();
        let trailers: Vec<&str> = trailers.iter().map(String::as_str).collect();
        ans + rng.choice(&trailers)
    }
    fn run(data: &[u8], chunks: &[usize], simple: bool) -> Vec<Cmd> {
        let mut p = Parser::new();
        p.set_csi_parse_simple(simple);
        let mut dump = Dump::default();
        let mut pos = 0;
        for &sz in chunks {
            let end = (pos + sz).min(data.len());
            p.feed(&data[pos..end], &mut dump);
            pos = end;
        }
        p.feed(&data[pos..], &mut dump);
        dump.result()
    }
    for seed in 0..500 {
        let mut rng = Rng::new(seed);
        let mut data = String::new();
        for _ in 0..rng.randint(1, 60) {
            if rng.random() < 0.7 {
                data += &csi(&mut rng);
            } else {
                data += &"ab日".repeat(rng.randint(0, 3) as usize);
            }
        }
        let chunks: Vec<usize> = (0..rng.randint(0, 8))
            .map(|_| rng.randint(1, 16) as usize)
            .collect();
        let a = run(data.as_bytes(), &chunks, true);
        let b = run(data.as_bytes(), &chunks, false);
        assert_eq!(a, b, "seed={seed} data={data:?}");
    }
}

#[test]
fn csi_code_rep() {
    let mut p = Parser::new();
    pb(&mut p, "\x1b[1b", &[cmd!["screen_repeat_character", 1]]);
    pb(
        &mut p,
        "x\x1b[7b",
        &[d("x"), cmd!["screen_repeat_character", 7]],
    );
    pb(&mut p, "\x1b[1;3H", &[cmd!["screen_cursor_position", 1, 3]]);
    pb(
        &mut p,
        "\x1b[byz\x1b[b",
        &[
            cmd!["screen_repeat_character", 1],
            d("yz"),
            cmd!["screen_repeat_character", 1],
        ],
    );
    pb(
        &mut p,
        " \x1b[3b",
        &[d(" "), cmd!["screen_repeat_character", 3]],
    );
    pb(
        &mut p,
        "\t\x1b[b",
        &[cmd!["screen_tab"], cmd!["screen_repeat_character", 1]],
    );
}

#[test]
fn osc_codes() {
    let mut p = Parser::new();
    pb(
        &mut p,
        "a\x1b]2;x\\ryz\x1b\\bcde",
        &[d("a"), cmd!["set_title", "x\\ryz"], d("bcde")],
    );
    pb(
        &mut p,
        "\x1b]\x07",
        &[cmd!["set_title", ""], cmd!["set_icon", ""]],
    );
    pb(
        &mut p,
        "1\x1b]ab\x072",
        &[
            d("1"),
            cmd!["set_title", "ab"],
            cmd!["set_icon", "ab"],
            d("2"),
        ],
    );
    pb(&mut p, "\x1b]2;;;;\x07", &[cmd!["set_title", ";;;"]]);
    pb(&mut p, "\x1b]2;\x07", &[cmd!["set_title", ""]]);
    pb(
        &mut p,
        "\x1b]110\x07",
        &[cmd!["set_dynamic_color", 110, ""]],
    );
    pb(&mut p, "\x1b]9;\x07", &[cmd!["desktop_notify", 9, ""]]);
    pb(
        &mut p,
        "\x1b]9;test it with a nice long string\x07",
        &[cmd!["desktop_notify", 9, "test it with a nice long string"]],
    );
    pb(
        &mut p,
        "\x1b]99;moo=foo;test it\x07",
        &[cmd!["desktop_notify", 99, "moo=foo;test it"]],
    );
    pb(
        &mut p,
        "\x1b]8;;\x07",
        &[vec![A::from("set_active_hyperlink"), A::N, A::N]],
    );
    pb(
        &mut p,
        "\x1b]8moo\x07",
        &[cmd!["Ignoring malformed OSC 8 code"]],
    );
    pb(
        &mut p,
        "\x1b]8;moo\x07",
        &[cmd!["Ignoring malformed OSC 8 code"]],
    );
    pb(
        &mut p,
        "\x1b]8;id=xyz;\x07",
        &[vec![A::from("set_active_hyperlink"), A::from("xyz"), A::N]],
    );
    pb(
        &mut p,
        "\x1b]8;moo:x=z:id=xyz:id=abc;http://yay;.com\x07",
        &[cmd!["set_active_hyperlink", "xyz", "http://yay;.com"]],
    );
    pb(
        &mut p,
        b"\x1b]8;id=a\xffb;http://x/\xffa\xe4\xb8b\xe4\xb8\x07",
        &[cmd![
            "set_active_hyperlink",
            "a\u{fffd}b",
            "http://x/\u{fffd}a\u{fffd}b\u{fffd}"
        ]],
    );
    let payload = "1".repeat(1024);
    pb(
        &mut p,
        format!("\x1b]52;p;{payload}\x07"),
        &[cmd!["clipboard_control", 52, format!("p;{payload}")]],
    );
    pb(
        &mut p,
        "\x1b]52;p;xyz\x07",
        &[cmd!["clipboard_control", 52, "p;xyz"]],
    );
    pb(
        &mut p,
        "\x1b]22;?__current__\x07",
        &[cmd!["set_dynamic_color", 22, "?__current__"]],
    );
    pb(
        &mut p,
        "\x1b]7501;?\x1b\\",
        &[cmd!["program_status_report", "?"]],
    );
    pb(
        &mut p,
        "\x1b]7501;state=working:progress=40\x07",
        &[cmd!["program_status_report", "state=working:progress=40"]],
    );
    pb(
        &mut p,
        "\x1b]5524;i=x1\x1b\\",
        &[cmd!["activation_token_request", "i=x1"]],
    );
    pb(
        &mut p,
        "\x1b]5524;i=x2:p=?\x07",
        &[cmd!["activation_token_request", "i=x2:p=?"]],
    );
}

#[test]
fn osc_52_too_long_is_split() {
    // Au-delà de la limite, OSC 52 arrive par morceaux (code -52), le reste
    // comme une nouvelle séquence 52 ; aucun octet n'est perdu.
    let n = hyprterm_vt::parser::MAX_ESCAPE_CODE_LENGTH + 100;
    let data = "A".repeat(n);
    let mut p = Parser::new();
    let mut dump = Dump::default();
    p.feed(format!("\x1b]52;c;{data}").as_bytes(), &mut dump);
    p.feed(b"\x07z", &mut dump);
    let r = dump.result();
    assert_eq!(
        r.len(),
        3,
        "{:?}",
        r.iter().map(|c| c.len()).collect::<Vec<_>>()
    );
    let mut total = 0;
    for (i, c) in r[..2].iter().enumerate() {
        assert_eq!(c[0], A::from("clipboard_control"));
        assert_eq!(c[1], A::I(if i == 0 { -52 } else { 52 }));
        let A::S(t) = &c[2] else { panic!() };
        total += t.trim_start_matches("c;").trim_start_matches(';').len();
    }
    assert_eq!(total, n);
    assert_eq!(r[2], d("z"));
}

#[test]
fn too_long_escape_code_is_dropped() {
    let mut p = Parser::new();
    let mut dump = Dump::default();
    let n = hyprterm_vt::parser::MAX_ESCAPE_CODE_LENGTH + 1;
    p.feed(format!("\x1b]2;{}", "x".repeat(n)).as_bytes(), &mut dump);
    assert_eq!(
        dump.result(),
        vec![cmd![format!(
            "VTE_OSC escape code too long ({} bytes), ignoring it",
            n + 2
        )]]
    );
    assert_eq!(p.state(), hyprterm_vt::VteState::Normal);
}

#[test]
fn dcs_codes() {
    let mut p = Parser::new();
    let q = "6b696e64"; // hexlify(b'kind')
    pb(
        &mut p,
        format!("a\x1bP+q{q}\x1b\\bcde"),
        &[
            d("a"),
            cmd!["screen_request_capabilities", 43, q],
            d("bcde"),
        ],
    );
    pb(
        &mut p,
        "\x1bP$q q\x1b\\",
        &[cmd!["screen_request_capabilities", '$' as i64, " q"]],
    );
    pb(
        &mut p,
        "\x1bP$qm\x1b\\",
        &[cmd!["screen_request_capabilities", '$' as i64, "m"]],
    );
    pb(
        &mut p,
        "\x1bP$qr\x1b\\",
        &[cmd!["screen_request_capabilities", '$' as i64, "r"]],
    );
    pb(
        &mut p,
        "\x1bP$qm\x1b[6n\x1b\\",
        &[cmd!["screen_request_capabilities", '$' as i64, "m\x1b[6n"]],
    );
    pb(
        &mut p,
        "\x1bP@kitty-cmd{abc\x1b\\",
        &[cmd!["handle_remote_cmd", "{abc"]],
    );
    pb(
        &mut p,
        "\x1bP@kitty-print|YWJjZA\x1b\\",
        &[cmd!["handle_remote_print", "YWJjZA"]],
    );
    pb(
        &mut p,
        "\x1bP=1s\x1b\\",
        &[cmd!["screen_start_pending_mode"]],
    );
    pb(
        &mut p,
        "\x1bP=2s\x1b\\",
        &[cmd!["screen_stop_pending_mode"]],
    );
}

#[test]
fn oth_codes() {
    let mut p = Parser::new();
    pb(
        &mut p,
        "a\x1b_+\\+\x1b\\bcde",
        &[d("a"), cmd!["Unrecognized APC code: 0x2b"], d("bcde")],
    );
    pb(
        &mut p,
        "a\x1b^+\\+\x1b\\bcde",
        &[d("a"), cmd!["Unrecognized PM code: 0x2b"], d("bcde")],
    );
    pb(
        &mut p,
        "a\x1bX+\\+\x1b\\bcde",
        &[d("a"), cmd!["Unrecognized SOS code: 0x2b"], d("bcde")],
    );
}

#[test]
fn deccara() {
    let mut p = Parser::new();
    pb(&mut p, "\x1b[$r", &[cmd!["deccara", "0;0;0;0;0"]]);
    pb(
        &mut p,
        "\x1b[;;;;4:3;38:5:10;48:2:1:2:3;1$r",
        &[
            cmd!["deccara", "0;0;0;0;4:3"],
            cmd!["deccara", "0;0;0;0;38:5:10"],
            cmd!["deccara", "0;0;0;0;48:2:1:2:3"],
            cmd!["deccara", "0;0;0;0;1"],
        ],
    );
    pb(
        &mut p,
        "\x1b[1;2;2;3;22;39$r",
        &[cmd!["deccara", "1;2;2;3;22;39"]],
    );
    pb(
        &mut p,
        "\x1b[2*x\x1b[3;2;4;3;34$r\x1b[*x",
        &[
            cmd!["screen_decsace", 2],
            cmd!["deccara", "3;2;4;3;34"],
            cmd!["screen_decsace", 0],
        ],
    );
}

#[test]
fn bidi_controls() {
    let mut p = Parser::new();
    pb(
        &mut p,
        "\x1b[2 k\x1b[ k",
        &[
            cmd!["screen_set_bidi_direction", 2, 0],
            cmd!["screen_set_bidi_direction", 0, 0],
        ],
    );
    pb(
        &mut p,
        "\x1b[2;5 k\x1b[;1 k",
        &[
            cmd!["screen_set_bidi_direction", 2, 5],
            cmd!["screen_set_bidi_direction", 0, 1],
        ],
    );
    pb(
        &mut p,
        "\x1b[1;2;3 k",
        &[cmd!["CSI code k has 3 > 2 parameters"]],
    );
    pb(
        &mut p,
        "\x1b[?1 k",
        &[cmd![
            "Unknown CSI k sequence with start and end modifiers: '?' ' '"
        ]],
    );
    pb(
        &mut p,
        "\x1b[4;8h\x1b[?2501l",
        &[
            cmd!["screen_set_mode", 4, 0],
            cmd!["screen_set_mode", 8, 0],
            cmd!["screen_reset_mode", 2501, 1],
        ],
    );
}

#[test]
fn byte_by_byte_matches_whole() {
    // Coupé octet par octet, le flux donne les mêmes commandes.
    let data = "a\x1b[1;31mb\x1b]2;titre\x07c\x1bP$qm\x1b\\日本\x1b[?25l\x1b(0q\x1b(B";
    let mut whole = Dump::default();
    Parser::new().feed(data.as_bytes(), &mut whole);
    let mut p = Parser::new();
    let mut split = Dump::default();
    for b in data.as_bytes() {
        p.feed(std::slice::from_ref(b), &mut split);
    }
    assert_eq!(whole.result(), split.result());
}
