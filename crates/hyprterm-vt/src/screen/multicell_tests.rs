// Tests traduits de kitty_tests/multicell.py — Copyright (C) 2024-2026
// Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

use super::*;
use crate::Parser;
use crate::ansi::{AnsiWriter, Neighbour};
use crate::selection::{Mode, Point, Selection};
use std::ops::Range;

/// Réglages d'un `draw_multicell` de kitty.
#[derive(Clone, Copy, Default)]
struct Mc {
    w: u32,
    /// 0 vaut 1.
    s: u32,
    n: u32,
    d: u32,
    v: u32,
    h: u32,
    part: Option<PartArgs>,
}

fn sc(s: u32) -> Mc {
    Mc { s, ..Mc::default() }
}

fn wd(w: u32) -> Mc {
    Mc { w, ..Mc::default() }
}

fn part(w: u32, s: u32, part: PartArgs) -> Mc {
    Mc {
        w,
        s,
        part: Some(part),
        ..Mc::default()
    }
}

fn mc(s: &mut Screen, text: &str, m: Mc) {
    let p = m
        .part
        .map(|(x, y, c, r)| format!(":x={x}:y={y}:c={c}:r={r}"))
        .unwrap_or_default();
    let Mc { w, n, d, v, h, .. } = m;
    let scale = m.s.max(1);
    feed(
        s,
        format!("\x1b]66;w={w}:s={scale}:n={n}:d={d}:v={v}:h={h}{p};{text}\x07"),
    );
}

fn at(s: &mut Screen, y: usize, x: usize, text: &str, m: Mc) {
    (s.cursor.y, s.cursor.x) = (y, x);
    mc(s, text, m);
}

fn feed(s: &mut Screen, b: impl AsRef<[u8]>) {
    Parser::new().feed(b.as_ref(), s);
}

fn draw(s: &mut Screen, t: &str) {
    let chars: Vec<u32> = t.chars().map(|c| c as u32).collect();
    s.draw(&chars);
}

fn goto(s: &mut Screen, x: usize, y: usize) {
    (s.cursor.x, s.cursor.y) = (x, y);
}

fn pos(s: &Screen) -> (usize, usize) {
    (s.cursor.x, s.cursor.y)
}

fn screen(columns: usize, lines: usize, scrollback: usize) -> Screen {
    Screen::new(lines, columns, scrollback)
}

/// Première ligne de l'historique et de l'écran.
fn first_row(s: &Screen) -> i64 {
    if s.on_alt {
        0
    } else {
        -(s.history.count() as i64)
    }
}

fn cell(s: &Screen, y: i64, x: usize) -> Cell {
    let row = s.range_row(y).expect("ligne hors limites");
    row.get(x).copied().unwrap_or_default()
}

/// (x, y, échelle, largeur) de la cellule, si elle est multicell.
fn q(s: &Screen, y: i64, x: usize) -> Option<(u8, u8, u8, u8)> {
    let c = cell(s, y, x);
    c.is_multicell().then_some((c.x, c.y, c.scale, c.width))
}

fn qs(s: &Screen, y: i64, xs: Range<usize>) -> Vec<Option<(u8, u8, u8, u8)>> {
    xs.map(|x| q(s, y, x)).collect()
}

/// (échelle, largeur) des cellules de la ligne.
fn sizes(s: &Screen, y: i64, xs: Range<usize>) -> Vec<Option<(u8, u8)>> {
    xs.map(|x| q(s, y, x).map(|c| (c.2, c.3))).collect()
}

/// Texte de la cellule, vide hors de la première d'un caractère.
fn text(s: &Screen, y: i64, x: usize) -> String {
    let c = cell(s, y, x);
    if c.is_multicell() && (c.x > 0 || c.y > 0) || !c.has_text() {
        return String::new();
    }
    let mut lc = Vec::new();
    line::cell_text(&c, &s.store.text, &mut lc);
    lc.iter().filter_map(|&c| char::from_u32(c)).collect()
}

fn line_text(s: &Screen, y: i64) -> String {
    (0..s.columns())
        .map(|x| match (text(s, y, x), q(s, y, x)) {
            (t, _) if !t.is_empty() => t,
            (_, Some(_)) => "_".into(),
            _ => "\0".into(),
        })
        .collect()
}

#[track_caller]
fn assert_line(s: &Screen, y: i64, expected: &str) {
    assert_eq!(line_text(s, y), expected, "ligne {y}");
}

fn cell_y(s: &Screen, y: i64, x: usize) -> Option<u8> {
    q(s, y, x).map(|c| c.1)
}

/// Le `cell_y` de la colonne 0 de chaque ligne de l'écran.
fn ys(s: &Screen) -> Vec<Option<u8>> {
    (0..s.lines() as i64).map(|y| cell_y(s, y, 0)).collect()
}

fn wraps(s: &Screen, y: i64) -> bool {
    s.range_row(y).is_some_and(|cells| {
        cells.len() == s.columns() && cells.last().is_some_and(Cell::next_char_was_wrapped)
    })
}

/// `as_text(as_ansi=True)` de kitty.
fn as_ansi(s: &Screen, add_history: bool) -> String {
    let first = if add_history { first_row(s) } else { 0 };
    let mut out = String::new();
    let mut w = AnsiWriter::default();
    for y in first..s.lines() as i64 {
        let neighbours = |dy: i64| match s.range_row(y + dy) {
            Some(row) if y + dy >= first => Neighbour::Row(row),
            _ => Neighbour::Absent,
        };
        w.prev = CellStyle::default();
        let mut t = String::new();
        let cells = s.range_row(y).unwrap();
        w.line(&cells, s.columns(), &s.store, &neighbours, true, &mut t);
        if !t.is_empty() {
            out += "\x1b[m";
            out += &t;
        }
        if !wraps(s, y) && y + 1 < s.lines() as i64 {
            out.push('\n');
        }
    }
    out
}

/// Texte de l'historique, comme `str(s.historybuf)`.
fn history_text(s: &Screen) -> String {
    (0..s.history.count())
        .map(|i| s.history.line_as_string(i, &s.store))
        .collect::<Vec<_>>()
        .join("\n")
}

type PartArgs = (u32, u32, u32, u32);
type Desc = (String, Option<(u8, u8, u8, u8, u8, u8)>);

/// Cellules de toutes les lignes, sans les lignes vides du début et de la
/// fin.
fn cells(s: &Screen, with_history: bool) -> Vec<Vec<Desc>> {
    let first = if with_history { first_row(s) } else { 0 };
    let mut rows: Vec<Vec<Desc>> = (first..s.lines() as i64)
        .map(|y| {
            (0..s.columns())
                .map(|x| {
                    let c = cell(s, y, x);
                    if c.is_multicell() {
                        let t = (c.x, c.y, c.scale, c.width, c.subscale_n, c.subscale_d);
                        (String::new(), Some(t))
                    } else {
                        (text(s, y, x).trim().to_string(), None)
                    }
                })
                .collect()
        })
        .collect();
    let empty = |r: &Vec<Desc>| r.iter().all(|c| c.0.is_empty() && c.1.is_none());
    while rows.last().is_some_and(empty) {
        rows.pop();
    }
    let n = rows.iter().take_while(|r| empty(r)).count();
    rows.drain(..n);
    rows
}

fn replay(s: &Screen, ansi: &str) -> Screen {
    let mut r = screen(s.columns(), s.lines(), 50);
    feed(&mut r, ansi.replace('\n', "\r\n"));
    r
}

/// Le texte ANSI, relu, redonne les mêmes cellules.
#[track_caller]
fn round_trip(s: &Screen, add_history: bool) -> String {
    let ansi = as_ansi(s, add_history);
    let r = replay(s, &ansi);
    assert_eq!(cells(&r, true), cells(s, add_history), "{ansi:?}");
    ansi
}

/// Suites de lignes des caractères de plusieurs lignes : (x, première ligne,
/// `y` de celle-ci, nombre de lignes, échelle).
fn char_runs(s: &Screen) -> Vec<(usize, i64, u8, u8, u8)> {
    let (first, lines) = (first_row(s), s.lines() as i64);
    let mut out = Vec::new();
    for y in first..lines {
        for x in 0..s.columns() {
            let Some((cx, cy, scale, _)) = q(s, y, x).filter(|c| c.2 > 1) else {
                continue;
            };
            let same = |r: i64, ry: i64| {
                r >= first
                    && r < lines
                    && q(s, r, x).is_some_and(|o| o.2 == scale && o.0 == cx && i64::from(o.1) == ry)
            };
            if same(y - 1, i64::from(cy) - 1) {
                continue;
            }
            let mut n = 1;
            while same(y + n, i64::from(cy) + n) {
                n += 1;
            }
            assert!(i64::from(cy) + n <= i64::from(scale));
            out.push((x, y, cy, n as u8, scale));
        }
    }
    out
}

/// Les caractères sont entiers, ou coupés par un bord de l'écran ou de
/// l'historique.
#[track_caller]
fn assert_not_torn(s: &Screen, msg: &str) {
    for (x, y, cy, n, scale) in char_runs(s) {
        if cy > 0 {
            assert_eq!(y, first_row(s), "{msg} : caractère déchiré en ({x}, {y})");
        }
        if cy + n < scale {
            let end = y + i64::from(n);
            assert_eq!(
                end,
                s.lines() as i64,
                "{msg} : caractère déchiré en ({x}, {y})"
            );
        }
    }
}

/// Aucune cellule de l'écran `lines` n'est multicell.
#[track_caller]
fn no_multicell(s: &Screen, lines: Range<i64>) {
    for y in lines {
        for x in 0..s.columns() {
            assert_eq!(q(s, y, x), None, "({x}, {y})");
        }
    }
}

fn count_multicells(s: &Screen) -> usize {
    (0..s.lines() as i64)
        .flat_map(|y| (0..s.columns()).map(move |x| (y, x)))
        .filter(|&(y, x)| q(s, y, x).is_some())
        .count()
}

fn contains(s: &Screen, t: &str) -> bool {
    (0..s.lines()).any(|y| s.line_text(y).contains(t))
}

/// `(x, y)` sur l'écran ; `y` négatif dans l'historique.
fn selected(s: &Screen, a: (usize, i64), b: (usize, i64)) -> String {
    let p = |(x, y): (usize, i64)| Point {
        y: s.absolute_line_of_visible(0) + y,
        x,
    };
    let mut sel = Selection::new(p(a), Mode::Char, s);
    sel.cursor = p(b);
    sel.text(s)
}

#[test]
fn below_bottom_margin() {
    let mut s = screen(10, 6, 0);
    s.set_margins(1, 3);
    at(&mut s, 5, 0, "A", sc(2));
    assert_eq!(pos(&s), (2, 4));
    for y in 4..6 {
        for x in 0..2 {
            assert_eq!(q(&s, y, x), Some((x as u8, (y - 4) as u8, 2, 1)));
        }
    }
}

#[test]
fn no_infinite_loops_making_space_for_chars() {
    let mut s = screen(5, 6, 0);
    feed(
        &mut s,
        "\x1b[1;3r\x1b[5;1H\x1b]66;s=2;A\x07\x1b[6;1H\x1b]66;s=2:w=2;B\x07",
    );
    let b = Some((2, 2));
    for y in 4..6 {
        assert_eq!(sizes(&s, y, 0..5), [None, b, b, b, b]);
    }
    assert_eq!(s.line_text(4), " B");
    // Un caractère large sans renvoi à la ligne.
    let mut s = screen(4, 6, 0);
    feed(
        &mut s,
        "\x1b[1;3r\x1b[5;3H\x1b]66;s=2;A\x07\x1b[?7l\x1b[6;1H\x1b[3C好",
    );
    let w = Some((1, 2));
    assert_eq!(sizes(&s, 4, 0..4), [None; 4]);
    assert_eq!(sizes(&s, 5, 0..4), [None, None, w, w]);

    // Un caractère élargi par VS16 au bout d'une ligne.
    let mut s = screen(8, 6, 0);
    feed(
        &mut s,
        "\x1b[2;2H\x1b]66;s=2;A\x07\x1b[1;8H\u{2600}\u{fe0f}",
    );
    assert_eq!(sizes(&s, 1, 0..4), [w, w, None, None]);
    assert_eq!(sizes(&s, 2, 0..4), [None; 4]);
    feed(&mut s, "\x1b[2;3H\x1b[@");
    // Un caractère large qui passe les lignes basses d'un autre.
    let mut s = screen(8, 6, 0);
    feed(
        &mut s,
        "\x1b[1;2H\x1b]66;s=2;P\x07\x1b[2;5H\x1b]66;s=2;Q\x07\x1b[2;1H好",
    );
    let p = Some((2, 1));
    assert_eq!(sizes(&s, 1, 0..8), [None, p, p, w, w, None, None, None]);
    assert_eq!(sizes(&s, 2, 0..8), [None; 8]);
    feed(&mut s, "\x1b[2;6H\x1b[@");
}

#[test]
fn multiline_chars_not_torn() {
    // SARA AM n'élargit pas ici : un caractère large, au même endroit.
    let mut s = screen(3, 6, 0);
    feed(&mut s, "\x1b]66;s=2;L\x07\u{2600}\u{fe0f}\x1bD\x1b[3M");
    s.resize(10, 7);
    assert_not_torn(&s, "");
    feed(&mut s, "\x1b[1;1H\x1b[2K");
    assert_not_torn(&s, "");
    assert_eq!([q(&s, 0, 0), q(&s, 1, 0)], [None, None]);

    let mut s = screen(10, 9, 0);
    feed(
        &mut s,
        "\x1b]66;s=2:w=3;X\x07\x1b[1K\x1b]66;s=2;L\x07\x1b]66;s=2;\u{1f600}\x07",
    );
    let (e, l) = (Some((2, 2)), Some((2, 1)));
    assert_eq!(
        sizes(&s, 1, 0..10),
        [e, e, e, e, None, None, l, l, None, None]
    );
    s.resize(4, 10);
    assert_not_torn(&s, "");

    let mut s = screen(5, 4, 10);
    feed(
        &mut s,
        format!("a{}\x1b[H\x1b]66;s=2;L\x07", "\r\n".repeat(7)),
    );
    feed(&mut s, "\x1b[22J");
    assert_not_torn(&s, "");
    assert_eq!(
        [q(&s, -2, 0), q(&s, -1, 0), q(&s, 0, 0)].map(|c| c.map(|c| c.2)),
        [Some(2), Some(2), None]
    );
    assert_eq!(s.history.line_as_string(5, &s.store), "a");
}

#[test]
fn rewrap_multiline_char_followed_by_continuation() {
    for cols in [3, 4, 6] {
        let mut s = screen(5, 8, 0);
        feed(&mut s, "\x1b]66;s=3;AB\x07\x1b[4;1HX");
        s.resize(8, cols);
        for y in 0..3 {
            assert_eq!(cell_y(&s, y, 0), Some(y as u8), "{cols} colonnes");
        }
        assert_eq!(s.line_text(0), if cols == 3 { "A" } else { "AX" });
    }
}

#[test]
fn parts() {
    let c = |x, y, s, w| Some((x, y, s, w));
    // Ligne basse d'un caractère double, sur la ligne du curseur.
    let mut s = screen(6, 3, 0);
    goto(&mut s, 1, 1);
    draw(&mut s, "ab");
    at(&mut s, 1, 1, "A", part(1, 2, (0, 1, 0, 1)));
    assert_eq!(pos(&s), (3, 1));
    assert_eq!(qs(&s, 1, 1..3), [c(0, 1, 2, 1), c(1, 1, 2, 1)]);
    assert_eq!(qs(&s, 0, 1..3), [None, None]);
    assert_eq!(qs(&s, 2, 1..3), [None, None]);
    // Colonne droite du quart haut droit d'un caractère large triple.
    let mut s = screen(8, 4, 0);
    at(&mut s, 0, 2, "好", part(2, 3, (4, 0, 2, 2)));
    assert_eq!(pos(&s), (4, 0));
    for y in 0..2 {
        let cy = y as u8;
        assert_eq!(
            qs(&s, y, 1..5),
            [None, c(4, cy, 3, 2), c(5, cy, 3, 2), None]
        );
    }
    assert_eq!(qs(&s, 2, 2..4), [None, None]);
    // Une cellule d'un caractère large.
    let mut s = screen(4, 2, 0);
    mc(&mut s, "好", part(2, 1, (1, 0, 1, 0)));
    assert_eq!(s.cursor.x, 1);
    assert_eq!(qs(&s, 0, 0..2), [c(1, 0, 1, 2), None]);
    // Une partie sans ligne sous le curseur tient sans défilement.
    let mut s = screen(4, 2, 5);
    at(&mut s, 1, 0, "A", part(1, 2, (0, 0, 0, 1)));
    assert_eq!(s.history.count(), 0);
    assert_eq!(qs(&s, 1, 0..2), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);
    // Renvoyée à la ligne comme un caractère de sa largeur.
    let mut s = screen(4, 3, 0);
    at(&mut s, 0, 3, "A", part(1, 2, (0, 0, 2, 1)));
    assert_eq!(pos(&s), (2, 1));
    assert_eq!(qs(&s, 1, 0..2), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);

    // Parties invalides, ignorées.
    for m in [
        part(0, 1, (1, 0, 0, 0)),
        part(1, 2, (2, 0, 0, 0)),
        part(1, 2, (0, 2, 0, 0)),
        part(1, 2, (1, 0, 2, 0)),
        part(1, 2, (0, 1, 0, 2)),
        part(8, 1, (1, 0, 0, 0)),
        part(1, 8, (1, 0, 0, 0)),
    ] {
        let mut s = screen(20, 8, 0);
        mc(&mut s, "A", m);
        assert_eq!((pos(&s), q(&s, 0, 0)), ((0, 0), None));
    }

    // Des parties voisines forment un seul caractère, effacé d'un bloc.
    let mut s = screen(6, 4, 0);
    at(&mut s, 2, 1, "A", part(1, 2, (0, 1, 0, 1)));
    at(&mut s, 1, 1, "A", part(1, 2, (0, 0, 1, 1)));
    at(&mut s, 1, 2, "A", part(1, 2, (1, 0, 1, 1)));
    assert_eq!(qs(&s, 1, 1..3), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);
    assert_eq!(qs(&s, 2, 1..3), [c(0, 1, 2, 1), c(1, 1, 2, 1)]);
    feed(&mut s, "\x1b[3;3H\x1b[X");
    no_multicell(&s, 0..4);
    // Pas celles de caractères différents.
    let mut s = screen(6, 4, 0);
    at(&mut s, 1, 0, "A", part(1, 2, (0, 0, 0, 1)));
    at(&mut s, 2, 0, "B", part(1, 2, (0, 1, 0, 1)));
    feed(&mut s, "\x1b[3;1H\x1b[X");
    assert_eq!(qs(&s, 1, 0..2), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);
    no_multicell(&s, 2..3);
    // Ni celles qui ne s'alignent pas.
    let mut s = screen(6, 4, 0);
    at(&mut s, 1, 0, "A", part(1, 2, (0, 0, 0, 1)));
    at(&mut s, 2, 1, "A", part(1, 2, (0, 1, 0, 1)));
    feed(&mut s, "\x1b[3;2H\x1b[X");
    assert_eq!(qs(&s, 1, 0..2), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);
    no_multicell(&s, 2..3);

    // Redessiner les mêmes cellules garde les autres.
    let mut s = screen(6, 4, 0);
    at(&mut s, 1, 1, "A", sc(2));
    at(&mut s, 2, 1, "A", part(1, 2, (0, 1, 0, 1)));
    at(&mut s, 1, 2, "A", part(1, 2, (1, 0, 1, 2)));
    assert_eq!(qs(&s, 1, 1..3), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);
    assert_eq!(qs(&s, 2, 1..3), [c(0, 1, 2, 1), c(1, 1, 2, 1)]);
    // Avec le nouveau style.
    s.cursor.style.attrs.set_bold(true);
    at(&mut s, 2, 1, "A", part(1, 2, (0, 1, 0, 1)));
    assert!(!s.cell_style(1, 1).attrs.bold());
    assert!(s.cell_style(2, 1).attrs.bold());
    // Une partie d'un autre caractère retire celui qui est dessous.
    at(&mut s, 2, 1, "B", part(1, 2, (0, 1, 0, 1)));
    assert_eq!(s.cursor.x, 3);
    assert_eq!(qs(&s, 2, 1..5), [c(0, 1, 2, 1), c(1, 1, 2, 1), None, None]);
    assert_eq!(qs(&s, 1, 1..5), [None; 4]);
    assert!(s.cell_style(2, 1).attrs.bold());
    assert!(!s.line_text(1).contains('A'));
    // De même à une autre place du bloc.
    at(&mut s, 1, 1, "B", part(1, 2, (0, 0, 0, 1)));
    assert_eq!(qs(&s, 1, 1..3), [c(0, 0, 2, 1), c(1, 0, 2, 1)]);
    at(&mut s, 2, 1, "B", part(1, 2, (1, 1, 1, 1)));
    assert_eq!(s.cursor.x, 2);
    assert_eq!(qs(&s, 1, 1..3), [None, None]);
    assert_eq!(qs(&s, 2, 1..3), [c(1, 1, 2, 1), None]);
    // Un caractère entier passe toujours les lignes basses des autres.
    let mut s = screen(6, 4, 0);
    at(&mut s, 1, 1, "A", sc(2));
    at(&mut s, 2, 1, "C", sc(1));
    assert_eq!(
        qs(&s, 2, 1..4),
        [c(0, 1, 2, 1), c(1, 1, 2, 1), c(0, 0, 1, 1)]
    );
    assert_eq!(text(&s, 2, 3), "C");
}

/// Un écran où se côtoient des caractères entiers et des parties.
fn parts_setup(scrollback: usize) -> Screen {
    let mut s = screen(8, 6, scrollback);
    at(&mut s, 0, 0, "A", part(1, 2, (0, 1, 0, 1)));
    draw(&mut s, "ab");
    at(&mut s, 2, 0, "B", part(1, 2, (0, 0, 0, 1)));
    goto(&mut s, 0, 3);
    draw(&mut s, "cdefgh");
    at(&mut s, 2, 4, "C", sc(2));
    at(&mut s, 3, 1, "D", part(1, 3, (1, 1, 2, 2)));
    at(&mut s, 5, 0, "好", part(2, 1, (1, 0, 1, 0)));
    at(&mut s, 5, 7, "猫", part(2, 1, (0, 0, 1, 0)));
    at(&mut s, 5, 3, "E", part(1, 2, (0, 0, 0, 1)));
    s
}

#[test]
fn parts_as_ansi() {
    let s = parts_setup(0);
    let ansi = round_trip(&s, false);
    for expected in [
        "\x1b]66;w=1:s=2:y=1;A\x07",
        "\x1b]66;w=1:s=2:r=1;B\x07",
        "\x1b]66;s=2;C\x07",
        "\x1b]66;w=1:s=3:x=1:y=1;D\x07",
        "\x1b]66;w=2:x=1;好\x07",
        "\x1b]66;w=2:c=1;猫\x07",
    ] {
        assert!(ansi.contains(expected), "{expected:?} dans {ansi:?}");
    }
    let mut all = String::new();
    s.linebuf().as_ansi(&s.store, |l| all += &l);
    assert_eq!(cells(&replay(&s, &all), true), cells(&s, false), "{all:?}");
    // Choisir une ligne basse prend le texte de la ligne du haut.
    assert_eq!(selected(&s, (0, 4), (7, 4)), "D");
    assert_eq!(selected(&s, (0, 3), (7, 4)), "C\ncDf");

    // Après des cellules du même caractère, qui ne sont pas écrites.
    let mut s = screen(6, 3, 0);
    at(&mut s, 0, 0, "A", part(1, 3, (1, 0, 2, 0)));
    at(&mut s, 2, 2, "A", part(1, 3, (1, 2, 2, 1)));
    let ansi = round_trip(&s, false);
    assert!(
        ansi.contains(" \x1b[D\x1b]66;w=1:s=3:x=1:y=2;A\x07"),
        "{ansi:?}"
    );
    let mut s = screen(8, 4, 0);
    at(&mut s, 0, 3, "X", sc(2));
    at(&mut s, 1, 5, "P", part(1, 2, (0, 1, 0, 1)));
    at(&mut s, 1, 0, "Y", sc(2));
    at(&mut s, 2, 2, "Q", part(1, 2, (0, 1, 0, 1)));
    let ansi = round_trip(&s, false);
    assert!(
        ansi.contains(" \x1b[D\x1b]66;w=1:s=2:y=1;P\x07"),
        "{ansi:?}"
    );
    assert!(
        ansi.contains(" \x1b[D\x1b]66;w=1:s=2:y=1;Q\x07"),
        "{ansi:?}"
    );

    // À cheval sur l'historique et l'écran.
    let mut s = parts_setup(20);
    feed(&mut s, "\x1b[6;1H\n\n\n\n");
    assert_eq!(s.history.count(), 4);
    round_trip(&s, true);
    assert_eq!(cell_y(&s, 0, 1), Some(2));
    let ansi = round_trip(&s, false);
    assert!(ansi.contains("\x1b]66;w=1:s=3:x=1:y=2;D\x07"), "{ansi:?}");

    let mut s = screen(4, 2, 5);
    draw(&mut s, "x");
    at(&mut s, 0, 1, "F", sc(2));
    feed(&mut s, "\x1b[2;1H\n");
    let ansi = round_trip(&s, true);
    assert!(ansi.contains("\x1b]66;s=2;F\x07"), "{ansi:?}");
    assert!(!ansi.contains("y=1"), "{ansi:?}");
}

#[test]
fn parts_and_line_operations() {
    let with = |parts: &[(usize, PartArgs)]| {
        let mut s = screen(5, 6, 0);
        for &(y, p) in parts {
            at(&mut s, y, 0, "A", part(1, 2, p));
        }
        s
    };
    let (top, bottom) = ((0, 0, 0, 1), (0, 1, 0, 1));
    let n = None;
    for (seq, expected) in [
        ("\x1b[2;5r\x1b[S", [n, n, n, Some(0), n, n]),
        ("\x1b[2;5r\x1b[T", [n, n, Some(1), n, n, n]),
        ("\x1b[2;5r\x1b[5;1H\n", [n, n, n, Some(0), n, n]),
        ("\x1b[2;5r\x1b[2;1H\x1bM", [n, n, Some(1), n, n, n]),
    ] {
        let mut s = with(&[(4, top), (1, bottom)]);
        feed(&mut s, seq);
        assert_eq!(ys(&s), expected, "{seq:?}");
    }
    let mut s = with(&[(2, bottom)]);
    feed(&mut s, "\x1b[3;1H\x1b[L");
    assert_eq!(ys(&s), [n, n, n, Some(1), n, n]);
    let mut s = with(&[(3, top)]);
    feed(&mut s, "\x1b[2;1H\x1b[2M");
    assert_eq!(ys(&s), [n, Some(0), n, n, n, n]);
    // Un caractère entier sous les lignes supprimées monte intact.
    let mut s = screen(5, 6, 0);
    at(&mut s, 3, 0, "A", sc(2));
    feed(&mut s, "\x1b[2;1H\x1b[2M");
    assert_eq!(ys(&s), [n, Some(0), Some(1), n, n, n]);

    // Le réagencement garde les parties.
    let mut s = screen(8, 6, 10);
    draw(&mut s, "abcdef");
    at(&mut s, 1, 6, "A", part(1, 2, bottom));
    at(&mut s, 2, 0, "B", part(1, 3, (1, 1, 2, 2)));
    draw(&mut s, "x");
    mc(&mut s, "好", part(2, 1, (1, 0, 1, 0)));
    mc(&mut s, "猫", part(2, 1, (0, 0, 1, 0)));
    let parts = |s: &Screen| {
        let mut all: Vec<_> = (first_row(s)..s.lines() as i64)
            .flat_map(|y| qs(s, y, 0..s.columns()))
            .flatten()
            .collect();
        all.sort_unstable();
        all
    };
    let before = parts(&s);
    for (lines, cols) in [(6, 4), (8, 10)] {
        s.resize(lines, cols);
        assert_eq!(parts(&s), before, "{lines}×{cols}");
        for y in first_row(&s) + 1..lines as i64 {
            for x in 0..cols {
                if let Some((cx, 2, 3, _)) = q(&s, y, x) {
                    assert_eq!(q(&s, y - 1, x).map(|c| (c.0, c.1)), Some((cx, 1)));
                }
            }
        }
    }

    // Les caractères coupés s'en vont.
    for seq in [
        "\x1b[4;1H\x1b[L",
        "\x1b[3;1H\x1b[2M",
        "\x1b[1;3r\x1b[S",
        "\x1b[4;6r\x1b[T",
    ] {
        let mut s = screen(5, 6, 0);
        at(&mut s, 2, 0, "A", sc(2));
        feed(&mut s, seq);
        assert_eq!(ys(&s), [None; 6], "{seq:?}");
    }
}

#[test]
fn chars_in_scrollback() {
    let setup = |scrollback, n: usize| {
        let mut s = screen(6, 5, scrollback);
        draw(&mut s, "top");
        at(&mut s, 1, 0, "A", sc(3));
        draw(&mut s, "x");
        feed(&mut s, format!("\x1b[5;1H{}", "\n".repeat(n)));
        s
    };
    let s = setup(5, 2);
    assert_eq!(
        [-1, 0, 1].map(|y| cell_y(&s, y, 0)),
        [Some(0), Some(1), Some(2)]
    );
    let all = as_ansi(&s, true);
    assert_eq!(all.matches('A').count(), 1);
    assert!(all.contains("\x1b]66;s=3;A\x07x"));
    assert!(as_ansi(&s, false).contains("\x1b]66;w=1:s=3:y=1;A\x07"));
    assert_eq!(selected(&s, (0, -1), (3, 1)), "Ax");
    assert_eq!(selected(&s, (0, 1), (3, 1)), "A");

    // La ligne du haut est sortie de l'historique.
    let s = setup(5, 7);
    let top = first_row(&s);
    assert_eq!([top, top + 1].map(|y| cell_y(&s, y, 0)), [Some(1), Some(2)]);
    let all = as_ansi(&s, true);
    assert_eq!(all.matches('A').count(), 1);
    assert!(all.contains("\x1b]66;w=1:s=3:y=1;A\x07"));
    assert_eq!(selected(&s, (0, top), (3, top)), "A");
}

#[test]
fn parts_edge_cases() {
    let mut s = screen(6, 5, 0);
    feed(&mut s, "\x1b]66;s=3;A\x07x");
    assert_eq!(selected(&s, (0, 2), (5, 2)), "A");

    for setup in [
        "\x1b]66;s=2;A\x07bcdeZ\x1b[2;3H\x1b]66;w=2:c=1;猫\x07",
        "\x1b[1;5H\x1b]66;s=2;A\x07\x1b[2;1Hab\x1b[2;7H\x1b]66;w=1:s=2:y=1;B\x07",
        "\x1b]66;s=5:w=1;A\x07Z\x1b[2;6H\x1b]66;w=2:c=1;猫\x07",
    ] {
        let mut s = screen(6, 6, 0);
        feed(&mut s, setup);
        round_trip(&s, false);
    }

    let mut s = screen(6, 3, 0);
    feed(&mut s, "\x1b]66;w=1:s=2:y=1;A\x07x");
    assert_eq!(selected(&s, (0, 0), (5, 0)), "Ax");

    // Deux alignements font deux caractères.
    let mut s = screen(6, 3, 0);
    feed(
        &mut s,
        "\x1b[2;1H\x1b]66;w=1:s=2:y=1:r=1;A\x07\x1b[1;1H\x1b]66;w=1:s=2:v=1:r=2;A\x07",
    );
    assert_eq!(
        [0, 1].map(|y| (cell(&s, y, 0).y, cell(&s, y, 0).valign)),
        [(0, 1), (1, 1)]
    );
    let mut s = screen(6, 3, 0);
    feed(
        &mut s,
        "\x1b]66;s=2;A\x07\x1b[1;1H\x1b]66;w=1:s=2:v=1:r=1;A\x07",
    );
    assert_eq!([0, 1].map(|y| q(&s, y, 0).is_some()), [true, false]);
}

#[test]
fn soft_wrapped_lines_as_ansi() {
    let mut s = screen(5, 5, 0);
    feed(&mut s, "aaaa\u{1f61b}bb");
    assert_eq!(
        round_trip(&s, false).trim_end(),
        "\x1b[maaaa\x1b[m\u{1f61b}bb"
    );
    for (cols, lines, with_history, data) in [
        (
            7,
            7,
            false,
            "\x1b[4;6H好\
             \x1b[4;5H\x1b]66;w=1:s=2:x=1:y=0:c=0:r=2;好\x07\
             \x1b[6;7H\x1b]66;w=3:s=1:x=0:y=0:c=3:r=0;A\x07\
             \x1b[5;6H\x1b]66;w=3:s=1:x=1:y=0:c=1:r=1;B\x07\
             \x1b[1;2H\x1b]66;w=2:s=2:x=3:y=0:c=1:r=0;B\x07\
             \x1b[5;3H\x1b]66;w=3:s=2:x=5:y=1:c=1:r=1;好\x07",
        ),
        (
            10,
            7,
            false,
            "\x1b[1;3H\x1b]66;w=3:s=3:x=8:y=0:c=0:r=1;A\x07\
             \x1b[1;3H\x1b]66;w=1:s=3:x=0:y=2:c=1:r=1;B\x07\
             \x1b[3;10H好\
             \x1b[7;1H\x1b]66;w=3:s=3:x=6:y=2:c=0:r=1;好\x07\
             \x1b[2;4H\x1b]66;w=3:s=1:x=0:y=0:c=0:r=0;A\x07\
             \x1b[7;9H\x1b]66;w=3:s=3:x=8:y=1:c=0:r=0;A\x07\
             \x1b[1;7H\x1b]66;w=1:s=3:x=0:y=1:c=1:r=0;B\x07\
             \x1b[1;8H\x1b]66;w=3:s=3:x=4:y=1:c=4:r=2;好\x07\
             \x1b[5;7H\x1b]66;w=2:s=1:x=1:y=0:c=1:r=1;好\x07",
        ),
        (
            11,
            7,
            false,
            "\x1b[5;4H\x1b]66;w=1:s=2:x=1:y=0:c=1:r=2;好\x07\
             \x1b[1;8H\x1b]66;w=1:s=2:x=1:y=0:c=1:r=0;好\x07\
             \x1b[2;3H\x1b]66;w=3:s=1:x=1:y=0:c=1:r=0;B\x07\
             \x1b[5;8H好\
             \x1b[2;7H\x1b]66;w=2:s=3:x=3:y=2:c=1:r=1;A\x07\
             \x1b[2;7H\x1b]66;w=1:s=2:x=1:y=0:c=1:r=0;A\x07\
             \x1b[6;11H\x1b]66;w=2:s=2:x=3:y=0:c=0:r=0;好\x07\
             \x1b[2;10H\x1b]66;w=2:s=2:x=0:y=1:c=4:r=0;好\x07",
        ),
        (
            5,
            7,
            false,
            "\x1b[3;4H\x1b]66;w=1:s=2:x=1:y=1:c=0:r=1;好\x07\
             \x1b[4;1Hx\
             \x1b[2;5H\x1b]66;w=2:s=2:x=2:y=1:c=2:r=0;好\x07\
             \x1b[1;3H\x1b]66;w=1:s=1:x=0:y=0:c=1:r=0;A\x07\
             \x1b[4;4H好\
             \x1b[4;5Hab\
             \x1b[6;1H好\
             \x1b[3;4H\x1b]66;w=1:s=3:x=1:y=2:c=2:r=0;好\x07\
             \x1b[2;4H\x1b]66;w=1:s=1:x=0:y=0:c=0:r=0;A\x07",
        ),
        (
            7,
            7,
            true,
            "\x1b[6;1Hab\
             \x1b[5;2H\x1b]66;w=1:s=1:x=0:y=0:c=1:r=0;A\x07\
             \x1b[3;1H\x1b]66;w=1:s=1:x=0:y=0:c=0:r=0;B\x07\
             \x1b[3;3H\x1b]66;w=1:s=1:x=0:y=0:c=0:r=1;好\x07\
             \x1b[6;4H\x1b]66;w=1:s=1:x=0:y=0:c=1:r=0;A\x07\
             \x1b[3;5H\x1b]66;w=3:s=2:x=2:y=0:c=0:r=1;好\x07\
             \x1b[2;7H\x1b]66;w=2:s=3:x=2:y=0:c=2:r=0;B\x07\
             \x1b[6;4H\x1b]66;w=3:s=2:x=4:y=0:c=1:r=2;好\x07\
             \x1b[7;1H\n\n",
        ),
        (
            7,
            3,
            true,
            "\x1b[2;4H\x1b]66;w=2:s=3:x=5:y=0:c=1:r=1;B\x07\
             \x1b[1;1Hab\
             \x1b[2;1H\x1b]66;w=3:s=2:x=1:y=1:c=4:r=1;B\x07\
             \x1b[3;6H\x1b]66;w=2:s=1:x=1:y=0:c=1:r=1;B\x07\
             \x1b[2;6H\x1b]66;w=3:s=2:x=3:y=0:c=0:r=0;A\x07\
             \x1b[1;7H\x1b]66;w=1:s=2:x=0:y=0:c=1:r=2;A\x07\
             \x1b[3;1H\x1b]66;w=3:s=2:x=5:y=1:c=0:r=1;好\x07\
             \x1b[2;6H\x1b]66;w=3:s=2:x=1:y=1:c=4:r=0;B\x07\
             \x1b[3;1H\x1b]66;w=1:s=2:x=1:y=0:c=1:r=2;B\x07\
             \x1b[3;1H\n",
        ),
    ] {
        let mut s = screen(cols, lines, if with_history { lines } else { 0 });
        feed(&mut s, data);
        round_trip(&s, with_history);
    }
}

#[test]
fn partial_multiline_chars() {
    let n = None;
    let prefix = "\x1b[3;1H\x1b]66;s=2;A\x07";
    let cut = format!("{prefix}\x1b[2T");
    let new = |alt: bool, scrollback: usize| {
        let mut s = screen(5, 5, scrollback);
        if alt {
            s.toggle_screen_buffer(true, true);
        }
        s
    };
    let mut s = new(false, 0);
    feed(&mut s, &cut);
    assert_not_torn(&s, "");
    assert_eq!(ys(&s), [n, n, n, n, Some(0)]);
    // Une marque combinante y reste dans les bornes.
    feed(&mut s, "\x1b[5;3H\u{64b}");
    assert_not_torn(&s, "");
    assert_eq!(s.line_text(4), "A\u{64b}");
    feed(&mut s, "\x1b[S");
    assert_eq!(ys(&s), [n, n, n, Some(0), n]);
    for (lines, columns) in [(3, 8), (7, 5), (5, 3)] {
        let mut s = new(false, 0);
        feed(&mut s, &cut);
        s.resize(lines, columns);
        let runs: Vec<_> = char_runs(&s).iter().map(|r| (r.2, r.3, r.4)).collect();
        assert_eq!(runs, [(0, 1, 2); 2], "{lines}×{columns}");
    }
    let mut s = new(false, 0);
    feed(&mut s, format!("{prefix}\x1b[T"));
    assert_not_torn(&s, "");
    assert_eq!(ys(&s), [n, n, n, Some(0), Some(1)]);
    // Sur l'écran secondaire, la ligne du haut sort.
    let mut s = new(true, 0);
    feed(&mut s, "\x1b]66;s=3;A\x07\x1b[S");
    assert_not_torn(&s, "");
    assert_eq!(ys(&s), [Some(1), Some(2), n, n, n]);
    feed(&mut s, "\x1b[T");
    char_runs(&s);
    assert_eq!(ys(&s), [n, Some(1), Some(2), n, n]);
    // Lignes sorties de l'historique.
    let mut s = screen(3, 3, 3);
    feed(&mut s, format!("\x1b]66;s=3;A\x07{}", "\r\n".repeat(6)));
    assert_not_torn(&s, "");
    let all: Vec<_> = (-3..3).map(|y| cell_y(&s, y, 0)).collect();
    assert_eq!(all, [Some(1), Some(2), n, n, n, n]);
    s.reverse_scroll_impl(3, true);
    assert_not_torn(&s, "");
    assert_eq!(ys(&s), [Some(1), Some(2), n]);
    s.resize(4, 3);
    assert_not_torn(&s, "");
    // Caractères à cheval sur les marges.
    for (margins, top, bottom) in [
        ("\x1b[3;5r", 3, 5),
        ("\x1b[1;3r", 1, 3),
        ("\x1b[4;5r", 4, 5),
    ] {
        for scroll in [
            "\x1b[T", "\x1b[S", "\x1bM", "\x1bD", "\x1b[L", "\x1b[M", "\x1b[2L", "\x1b[2M",
        ] {
            for alt in [false, true] {
                let mut s = new(alt, 0);
                feed(&mut s, format!("{prefix}{margins}"));
                if !["\x1b[S", "\x1b[T"].contains(&scroll) {
                    let y = if scroll == "\x1bD" { bottom } else { top };
                    feed(&mut s, format!("\x1b[{y};1H"));
                }
                feed(&mut s, scroll);
                assert_not_torn(&s, &format!("{margins:?} {scroll:?} {alt}"));
                s.resize(3, 8);
                char_runs(&s);
                s.resize(7, 4);
                char_runs(&s);
            }
        }
    }
    // Opérations sur des caractères incomplets.
    for setup in [
        &cut[..],
        "\x1b[1;1H\x1b]66;s=3;A\x07\x1b[2S",
        "\x1b[1;1H\x1b]66;s=3;AB\x07\x1b[2S",
        "\x1b[1;1H\x1b]66;s=3;A\x07\x1b[3;4H\x1b]66;s=2;B\x07\x1b[4T",
    ] {
        for op in [
            "\x1b[5;1HX",
            "\x1b[1;1HX",
            "\x1b[5;1H\u{64b}",
            "\x1b[1;2H\u{64b}",
            "\x1b[5;1H\x1b[2P",
            "\x1b[1;1H\x1b[2@",
            "\x1b[J",
            "\x1b[1J",
            "\x1b[2J",
            "\x1b[3J",
            "\x1b[5;1H\x1b[K",
            "\x1b[1;1H\x1b[L",
            "\x1b[1;1H\x1b[M",
            "\x1b[5;1H\x1b[M",
            "\x1b[S",
            "\x1b[T",
            "\x1b[5;1H\n",
            "\x1b[1;1H\x1bM",
            "\x1b[5;1H\x1b]66;s=2;C\x07",
            "\x1b[5;1H\u{2764}\u{fe0e}",
        ] {
            for op2 in ["", "\x1b[S", "\x1b[T"] {
                for alt in [false, true] {
                    let mut s = new(alt, 5);
                    feed(&mut s, format!("{setup}{op}{op2}"));
                    char_runs(&s);
                    s.resize(6, 4);
                    char_runs(&s);
                }
            }
        }
    }
    // Coupé par le bas de l'écran secondaire, il le reste si le nombre de
    // lignes ne change pas.
    let mut s = new(true, 0);
    feed(&mut s, &cut);
    s.resize(5, 7);
    assert_eq!(ys(&s), [n, n, n, n, Some(0)]);
    feed(&mut s, "\x1b[S");
    assert_eq!(ys(&s), [n, n, n, Some(0), n]);
    for alt in [false, true] {
        let mut s = new(alt, 0);
        feed(&mut s, "\x1b[4;1H\x1b]66;s=2;A\x07\x1b[1;1H\x1b[L");
        assert_not_torn(&s, "");
        assert_eq!(ys(&s), [n, n, n, n, Some(0)]);
        feed(&mut s, "\x1b[5;1H\n");
        assert_eq!(ys(&s), [n, n, n, Some(0), n]);
    }
    // Le curseur reste sur le caractère que le réagencement déplace.
    let mut s = screen(5, 6, 20);
    feed(
        &mut s,
        "abcdefghij\x1b[4;1H\x1b]66;s=2;A\x07\x1b[2T\x1b[6;3HZ\x1b[6;2H",
    );
    assert_eq!(s.line_text(5), "AZ");
    s.resize(6, 3);
    assert_eq!(s.line_text(5), "AZ");
    assert_eq!(pos(&s), (1, 5));
    // Et après lui, à la même distance.
    let mut s = screen(5, 6, 20);
    feed(
        &mut s,
        "abcdefghij\r\nk\r\n\x1b[4;1H\x1b]66;s=2;A\x07\x1b[2T\x1b[6;4H",
    );
    s.resize(9, 3);
    assert_eq!(s.line_text(7), "A");
    // (kitty le ramène sur la dernière colonne.)
    assert_eq!(pos(&s), (3, 7));
    // La remise à zéro vide aussi l'écran secondaire.
    let mut s = new(false, 0);
    feed(&mut s, format!("\x1b[?47h{prefix}\x1b[?47l\x1bc\x1b[?47h"));
    no_multicell(&s, 0..5);
}

// Suite de test_multicell(), par sujets {{{

#[test]
fn basic_drawing() {
    let mut s = screen(8, 4, 0);
    draw(&mut s, "飛青進服三上");
    s.resize(4, 5);
    assert_eq!(s.line_text(0), "飛青");

    let mut s = screen(6, 6, 0);
    mc(&mut s, "a", sc(1));
    assert_eq!(q(&s, 0, 0), Some((0, 0, 1, 1)));
    assert_eq!(text(&s, 0, 0), "a");
    assert!(cell(&s, 0, 0).natural_width());
    assert_eq!(pos(&s), (1, 0));
    assert_eq!(count_multicells(&s), 1);
    draw(&mut s, "莊");
    assert_eq!(q(&s, 0, 1), Some((0, 0, 1, 2)));
    assert_eq!(q(&s, 0, 2), Some((1, 0, 1, 2)));
    assert_eq!(text(&s, 0, 1), "莊");
    assert!(cell(&s, 0, 1).natural_width());
    assert_eq!(pos(&s), (3, 0));
    no_multicell(&s, 1..6);
    s.cursor.x = 0;
    let m = Mc {
        w: 2,
        s: 2,
        n: 3,
        ..Mc::default()
    };
    mc(&mut s, "a", m);
    assert_eq!(pos(&s), (4, 0));
    for y in 0..2 {
        for x in 0..4 {
            assert_eq!(q(&s, y, x), Some((x as u8, y as u8, 2, 2)));
            let c = cell(&s, y, x);
            assert!(c.subscale_n == 3 && !c.natural_width());
        }
    }

    for (x, y) in [(1, 0), (2, 0), (0, 1), (1, 1), (2, 1)] {
        s.reset();
        mc(&mut s, "a", sc(2));
        goto(&mut s, x, y);
        draw(&mut s, "\u{301}");
        assert_eq!(pos(&s), (x, y));
        let expected = if y == 0 { "a\u{301}" } else { "a" };
        assert_eq!(text(&s, 0, 0), expected, "({x}, {y})");
    }

    // Au plus 24 points de code par caractère.
    let capped = |c: char, n: usize| format!("{c}{}", "\u{301}".repeat(n));
    s.reset();
    mc(&mut s, &(capped('a', 32) + &capped('b', 48)), sc(1));
    assert_eq!(q(&s, 0, 0), Some((0, 0, 1, 1)));
    assert_eq!(text(&s, 0, 0), capped('a', 23));
    assert_eq!(text(&s, 0, 1), capped('b', 23));

    s.reset();
    mc(&mut s, "aüa", sc(2));
    assert_eq!(s.cursor.x, 6);
    let mut s = screen(49, 7, 0);
    mc(
        &mut s,
        "a",
        Mc {
            w: 7,
            s: 7,
            ..Mc::default()
        },
    );
    for y in 0..7 {
        for x in 0..49 {
            assert_eq!(q(&s, y, x), Some((x as u8, y as u8, 7, 7)));
        }
    }

    // Les caractères de largeur nulle sont gardés.
    for c in ['\u{ad}', '\u{200b}', '\u{2060}'] {
        s.reset();
        mc(&mut s, &format!("|{c}|"), sc(2));
        assert_eq!(pos(&s), (4, 0), "{c:?}");
        assert_eq!(text(&s, 0, 0), format!("|{c}"));
    }
}

#[test]
fn wrapping_and_cursor_in_a_block() {
    let mut s = screen(6, 6, 0);
    draw(&mut s, "xxxxx");
    mc(&mut s, "a", sc(2));
    assert_eq!(q(&s, 0, 5), None);
    assert!(cell(&s, 0, 5).next_char_was_wrapped());
    s.reset();
    mc(&mut s, "a", sc(2));
    draw(&mut s, "xxxxxx");
    let (x, y) = (s.cursor.x - 1, s.cursor.y as i64);
    assert_eq!(text(&s, y, x), "x");
    assert!(!cell(&s, y, x).next_char_was_wrapped());
    assert_line(&s, 0, "a_xxxx");
    assert_line(&s, 1, "__xx\0\0");

    s.reset();
    mc(&mut s, "12", sc(2));
    feed(&mut s, "\rx");
    assert_line(&s, 0, "x\u{0}2_\0\0");
    assert_line(&s, 1, "\0\0__\0\0");
    for (x, expected) in [(1, " a\0\0\0\0"), (0, "a\0\0\0\0\0")] {
        s.reset();
        draw(&mut s, "莊");
        s.cursor.x = x;
        draw(&mut s, "a");
        assert_line(&s, 0, expected);
    }
    s.reset();
    let m = Mc {
        w: 2,
        s: 2,
        n: 3,
        d: 4,
        ..Mc::default()
    };
    mc(&mut s, "a", m);
    goto(&mut s, 1, 1);
    draw(&mut s, "b");
    assert_eq!(count_multicells(&s), 8);
    assert_eq!(pos(&s), (5, 1));
    assert!(contains(&s, "b"));
    s.reset();
    s.cursor.x = 1;
    draw(&mut s, "莊");
    s.cursor.x = 0;
    draw(&mut s, "莊");
    assert_eq!((q(&s, 0, 2), text(&s, 0, 2)), (None, " ".into()));
    for (after, p) in [("莊", (2, 2)), ("\u{2716}\u{fe0f}", (2, 2))] {
        s.reset();
        mc(&mut s, "a", sc(2));
        s.cursor.x += 1;
        mc(&mut s, "b", sc(2));
        assert_eq!(pos(&s), (5, 0));
        draw(&mut s, after);
        assert_eq!(pos(&s), p, "{after:?}");
        assert!(contains(&s, after));
    }

    // Un bloc dessiné dans un autre.
    for (x, y, skip, spaces) in [
        (0, 0, false, false),
        (1, 0, false, false),
        (2, 0, false, true),
        (0, 1, false, false),
        (1, 1, false, false),
        (2, 1, false, true),
        (2, 2, true, false),
        (5, 1, true, false),
    ] {
        s.reset();
        at(&mut s, 1, 1, "a", sc(4));
        assert_eq!(q(&s, 1, 1), Some((0, 0, 4, 1)));
        at(&mut s, y, x, "b", sc(2));
        if skip {
            assert_eq!(count_multicells(&s), 20, "({x}, {y})");
            assert_eq!(pos(&s), (2, 4));
            assert!(contains(&s, "a"));
        } else {
            assert_eq!(text(&s, y as i64, x), "b");
            assert_eq!(count_multicells(&s), 4, "({x}, {y})");
            let blank = if spaces { " " } else { "" };
            for x in 1..5 {
                assert_eq!(text(&s, 4, x), blank, "({x}, {y})");
            }
        }
    }

    // Graphèmes en largeur naturelle.
    let flag = "\u{1f1ee}\u{1f1f3}";
    let with_flag = format!("{flag}CD");
    for (t, expected) in [
        ("ab", vec![("a", 1), ("b", 1)]),
        (&with_flag[..], vec![(flag, 2), ("C", 1), ("D", 1)]),
        (
            "a\u{300}n\u{302}X",
            vec![("a\u{300}", 1), ("n\u{302}", 1), ("X", 1)],
        ),
        ("\u{1f1ee}a", vec![("\u{1f1ee}", 2), ("a", 1)]),
    ] {
        s.reset();
        mc(&mut s, t, sc(1));
        let got: Vec<_> = (0..s.cursor.x)
            .filter(|&x| cell(&s, 0, x).x == 0)
            .map(|x| (text(&s, 0, x), cell(&s, 0, x).width))
            .collect();
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(t, w)| (t.to_string(), w))
            .collect();
        assert_eq!(got, expected);
    }
}

#[test]
fn insert_and_delete_characters() {
    let mut s = screen(6, 6, 0);
    let run = |s: &mut Screen, x: usize, f: &dyn Fn(&mut Screen)| {
        s.cursor.x = x;
        f(s);
    };
    let insert = |n| move |s: &mut Screen| s.insert_characters(n);
    let delete = |n| move |s: &mut Screen| s.delete_characters(n);
    s.reset();
    draw(&mut s, "a");
    run(&mut s, 0, &insert(1));
    assert_line(&s, 0, "\0a\0\0\0\0");
    for (start, x, n, expected) in [
        (0, 0, 1, "\0a_\0\0\0"),
        (0, 0, 2, "\0\0a_\0\0"),
        (0, 1, 1, "\0\0\0\0\0\0"),
        (3, 0, 1, "\0\0\0\0a_"),
        (4, 0, 1, "\0\0\0\0\0\0"),
    ] {
        s.reset();
        s.cursor.x = start;
        mc(&mut s, "a", wd(2));
        run(&mut s, x, &insert(n));
        assert_line(&s, 0, expected);
    }
    s.reset();
    draw(&mut s, "a");
    mc(&mut s, "b", sc(2));
    assert_line(&s, 0, "ab_\0\0\0");
    assert_line(&s, 1, "\0__\0\0\0");
    run(&mut s, 0, &insert(1));
    assert_line(&s, 0, "\0a\0\0\0\0");
    assert_line(&s, 1, "\0\0\0\0\0\0");
    s.reset();
    mc(&mut s, "a", sc(2));
    run(&mut s, 3, &insert(1));
    assert_line(&s, 0, "a_\0\0\0\0");
    assert_line(&s, 1, "__\0\0\0\0");

    s.reset();
    draw(&mut s, " 允许");
    run(&mut s, 0, &delete(1));
    for x in 0..4 {
        assert_eq!(cell(&s, 0, x).width, 2);
    }
    for x in [0, 1] {
        s.reset();
        mc(&mut s, "a", wd(2));
        run(&mut s, x, &delete(1));
        assert_line(&s, 0, "\0\0\0\0\0\0");
    }
    s.reset();
    draw(&mut s, "ab");
    mc(&mut s, "a", wd(2));
    run(&mut s, 0, &delete(2));
    assert_line(&s, 0, "a_\0\0\0\0");
    for (x, n, expected) in [
        (0, 1, "b_c\0\0\0"),
        (0, 2, "\0c\0\0\0\0"),
        (1, 1, "a\0c\0\0\0"),
        (2, 1, "a\0c\0\0\0"),
    ] {
        s.reset();
        draw(&mut s, "a");
        mc(&mut s, "b", wd(2));
        draw(&mut s, "c");
        run(&mut s, x, &delete(n));
        assert_line(&s, 0, expected);
    }
    s.reset();
    draw(&mut s, "a");
    mc(&mut s, "b", sc(2));
    draw(&mut s, "c");
    assert_line(&s, 0, "ab_c\0\0");
    run(&mut s, 0, &delete(1));
    assert_line(&s, 0, "\0\0c\0\0\0");
    assert_line(&s, 1, "\0\0\0\0\0\0");
    s.reset();
    mc(&mut s, "a", sc(2));
    run(&mut s, 3, &delete(1));
    assert_line(&s, 0, "a_\0\0\0\0");
    assert_line(&s, 1, "__\0\0\0\0");
}

/// « abc », le b dans un bloc.
fn abc(s: &mut Screen, m: Mc) {
    s.reset();
    s.clear_scrollback();
    draw(s, "a");
    mc(s, "b", m);
    draw(s, "c");
}

#[test]
fn erase() {
    let empty = "\0\0\0\0\0\0";
    let mut s = screen(6, 6, 20);
    s.cursor.x = 1;
    draw(&mut s, "a");
    mc(&mut s, "b", sc(2));
    draw(&mut s, "c");
    s.cursor.x = 0;
    s.erase_characters(1);
    assert_line(&s, 0, "\0ab_c\0");
    s.erase_characters(2);
    assert_line(&s, 0, "\0\0b_c\0");
    assert_line(&s, 1, "\0\0__\0\0");
    s.erase_characters(3);
    assert_line(&s, 0, "\0\0\0\0c\0");
    assert_line(&s, 1, empty);

    for x in [1, 2] {
        abc(&mut s, sc(2));
        s.cursor.x = x;
        s.erase_in_line(0, false);
        assert_line(&s, 0, "a\0\0\0\0\0");
        abc(&mut s, wd(2));
        s.cursor.x = x;
        s.erase_in_line(1, false);
        assert_line(&s, 0, "\0\0\0c\0\0");
        abc(&mut s, sc(2));
        s.cursor.x = x;
        s.erase_in_display(0, false);
        assert_line(&s, 0, "a\0\0\0\0\0");
    }
    abc(&mut s, sc(2));
    s.erase_in_line(2, false);
    assert_line(&s, 0, empty);
    assert_line(&s, 1, empty);
    abc(&mut s, sc(2));
    s.cursor.y = 1;
    s.erase_in_line(2, false);
    assert_line(&s, 0, "a\0\0c\0\0");
    assert_line(&s, 1, empty);

    // Historique vidé : le bas du caractère s'en va.
    abc(&mut s, sc(2));
    feed(&mut s, "\x1bD".repeat(6));
    assert_line(&s, 0, "\0__\0\0\0");
    s.clear_scrollback();
    assert_line(&s, 0, empty);

    // Curseur dans la moitié droite.
    s.reset();
    at(&mut s, 0, 4, "b", wd(2));
    s.cursor.x = 5;
    s.erase_in_line(0, false);
    no_multicell(&s, 0..1);
    for cx in [3, 4, 5] {
        s.reset();
        at(&mut s, 0, cx - 1, "b", sc(2));
        s.cursor.x = cx;
        s.erase_in_line(0, false);
        no_multicell(&s, 0..2);
    }

    abc(&mut s, sc(2));
    goto(&mut s, 2, 1);
    s.erase_in_display(0, false);
    assert_line(&s, 0, "a\0\0c\0\0");
    assert_line(&s, 1, empty);
    abc(&mut s, sc(2));
    feed(&mut s, "\x1bD".repeat(6));
    s.erase_in_display(22, false);
    assert_line(&s, -2, "ab_c\0\0");
    assert_line(&s, -1, "\0__\0\0\0");

    // Effacement qui coupe un caractère.
    for private in [false, true] {
        for (how, p) in [(0, (4, 1)), (1, (0, 2))] {
            s.reset();
            at(&mut s, 1, 2, "a", sc(2));
            goto(&mut s, p.0, p.1);
            s.erase_in_display(how, private);
            no_multicell(&s, 0..3);
        }
        // À cheval sur l'historique et l'écran.
        for (how, y) in [(1, 2), (2, 0)] {
            s.reset();
            s.clear_scrollback();
            at(&mut s, 4, 2, "a", sc(2));
            s.cursor.y = 5;
            feed(&mut s, "\x1bD".repeat(5));
            assert_eq!(s.history.count(), 5);
            assert!(q(&s, 0, 2).is_some());
            goto(&mut s, 0, y);
            s.erase_in_display(how, private);
            no_multicell(&s, 0..1);
            no_multicell(&s, -1..0);
        }
    }
}

#[test]
fn insert_and_delete_lines() {
    let empty = "\0\0\0\0\0\0";
    let top = "b_\0\0\0\0";
    let mut s = screen(6, 6, 0);
    mc(&mut s, "a", sc(2));
    at(&mut s, 4, 0, "b", sc(2));
    goto(&mut s, 0, 1);
    s.insert_lines(1);
    for y in 0..5 {
        assert_line(&s, y, empty);
    }
    assert_line(&s, 5, top);
    assert_eq!(q(&s, 5, 0), Some((0, 0, 2, 1)));
    s.cursor.y = 5;
    s.index();
    for y in 0..6 {
        assert_line(&s, y, if y == 4 { top } else { empty });
    }
    s.reset();
    mc(&mut s, "a", sc(2));
    s.insert_lines(2);
    assert_line(&s, 0, empty);
    assert_line(&s, 2, "a_\0\0\0\0");

    s.reset();
    mc(&mut s, "a", sc(2));
    s.cursor.y = 1;
    mc(&mut s, "b", sc(2));
    s.delete_lines(1);
    for y in 0..6 {
        assert_line(&s, y, empty);
    }
}

#[test]
fn ansi_output() {
    let white = "\x1b[38:2:255:255:255m";
    let mut s = screen(6, 6, 0);
    let mut check = |draw_it: &dyn Fn(&mut Screen), expected: &str| {
        s.reset();
        draw_it(&mut s);
        for _ in 0..2 {
            let ansi = as_ansi(&s, false);
            assert_eq!(&ansi.trim_end()[3..], expected);
            s.reset();
            feed(&mut s, expected.replace('\n', "\r\n"));
        }
    };
    let full = Mc {
        w: 2,
        s: 3,
        n: 1,
        d: 2,
        v: 3,
        h: 3,
        part: None,
    };
    check(
        &|s| mc(s, "a", full),
        "\x1b]66;w=2:s=3:n=1:d=2:v=3:h=3;a\x07",
    );
    check(&|s| abc(s, wd(2)), "a\x1b]66;w=2;b\x07c");
    check(
        &|s| {
            mc(s, "a", sc(1));
            feed(s, white);
            mc(s, "b", sc(1));
        },
        &format!("a{white}b"),
    );
    check(
        &|s| {
            mc(s, "a", sc(2));
            mc(s, "b", sc(2));
        },
        "\x1b]66;s=2;ab\x07",
    );
    check(
        &|s| mc(s, "\u{1f600}a", sc(2)),
        "\x1b]66;s=2;\u{1f600}a\x07",
    );
    check(
        &|s| {
            mc(s, "\u{1f600}", sc(2));
            mc(s, "b", Mc { w: 1, ..sc(2) });
        },
        "\x1b]66;s=2;\u{1f600}\x07\x1b]66;w=1:s=2;b\x07",
    );
    check(
        &|s| {
            mc(s, "a", sc(2));
            feed(s, white);
            mc(s, "b", sc(2));
        },
        &format!("\x1b]66;s=2;a\x07{white}\x1b]66;s=2;b\x07\n\x1b[m{white}"),
    );
    check(
        &|s| {
            mc(s, "a", sc(3));
            mc(s, "b", sc(2));
        },
        "\x1b]66;s=3;a\x07\x1b]66;s=2;b\x07",
    );
}

/// Redimensionne : le curseur reste sur la même cellule.
#[track_caller]
fn resize(s: &mut Screen, lines: usize, cols: usize, x: usize, y: usize) {
    let under = |s: &Screen| {
        let mut c = cell(s, s.cursor.y as i64, s.cursor.x);
        c.set_next_char_was_wrapped(false);
        c
    };
    goto(s, x, y);
    let before = under(s);
    s.resize(lines, cols);
    assert_eq!(under(s), before, "curseur en {:?}", pos(s));
}

#[test]
fn rewrap() {
    let new = || screen(6, 6, 20);
    let ansi = |s: &Screen| as_ansi(s, false).trim_end().to_string();
    let mut s = new();
    mc(&mut s, "a", sc(2));
    let before = ansi(&s);
    s.resize(7, 6);
    assert_eq!(ansi(&s), before);

    let e = "\u{1f61b}";
    for (cols, (x, y), expected, p) in [
        (5, (4, 0), format!("\x1b[maaaa\x1b[m{e}bb"), (0, 1)),
        (4, (0, 1), format!("\x1b[maaaa\x1b[m{e}bb"), (2, 1)),
        (3, (5, 0), format!("\x1b[maaa\x1b[ma{e}\x1b[mbb"), (2, 1)),
    ] {
        let mut s = new();
        draw(&mut s, &format!("aaaa{e}bb"));
        goto(&mut s, x, y);
        s.resize(6, cols);
        assert_eq!(ansi(&s), expected);
        assert_eq!(pos(&s), p, "{cols} colonnes");
    }

    let mut s = new();
    mc(&mut s, "a", sc(3));
    draw(&mut s, "bbb");
    resize(&mut s, 6, 5, 5, 0);
    assert_eq!(ansi(&s), "\x1b[m\x1b]66;s=3;a\x07bb\x1b[mb");
    assert!(q(&s, 0, 0).is_some() && q(&s, 1, 0).is_some());
    assert_eq!((q(&s, 1, 3), text(&s, 1, 3)), (None, "b".into()));
    let mut s = new();
    draw(&mut s, "X");
    mc(&mut s, "a", sc(3));
    draw(&mut s, "12345");
    resize(&mut s, 6, 5, 4, 0);
    assert_eq!(ansi(&s), "\x1b[mX\x1b]66;s=3;a\x071\x1b[m23\x1b[m45");
    assert_line(&s, 1, "2___3");

    let mut s = new();
    draw(&mut s, &format!("aaaa{e}"));
    feed(&mut s, "\r\n123");
    resize(&mut s, 6, 5, 5, 0);
    assert_eq!(ansi(&s), format!("\x1b[maaaa\x1b[m{e}\n\x1b[m123"));

    let mut s = new();
    draw(&mut s, &format!("aaaaa{e}bcd"));
    resize(&mut s, 6, 7, 0, 1);
    assert_eq!(ansi(&s), format!("\x1b[maaaaa{e}\x1b[mbcd"));

    let mut s = new();
    draw(&mut s, &format!("aaaaaa{e}bcd"));
    resize(&mut s, 6, 7, 0, 1);
    assert_eq!(ansi(&s), format!("\x1b[maaaaaa\x1b[m{e}bcd"));
    assert!(wraps(&s, 0));
    s.resize(6, 8);
    assert_eq!(ansi(&s), format!("\x1b[maaaaaa{e}\x1b[mbcd"));

    let mut s = new();
    draw(&mut s, "aaaaa");
    mc(&mut s, "X", sc(2));
    draw(&mut s, "bcd");
    resize(&mut s, 6, 7, 0, 2);
    assert_eq!(ansi(&s), "\x1b[maaaaa\x1b]66;s=2;X\x07\x1b[mbcd");
    for y in 0..2 {
        assert!(q(&s, y, 5).is_some() && q(&s, y, 6).is_some());
        assert!(q(&s, y, 0).is_none() && q(&s, y, 1).is_none());
    }
    let mut s = new();
    draw(&mut s, "aaaaa");
    mc(&mut s, "X", sc(2));
    draw(&mut s, "bcd1234!");
    s.resize(6, 8);
    assert_eq!(ansi(&s), "\x1b[maaaaa\x1b]66;s=2;X\x07b\x1b[mcd1234\x1b[m!");
    for y in 0..2 {
        assert!(q(&s, y, 5).is_some() && q(&s, y, 6).is_some());
        assert!(q(&s, y, 0).is_none() && q(&s, y, 1).is_none());
    }

    // Trop large pour l'écran : abandonné.
    for (first, m, x, expected) in [
        ("", sc(4), 5, "\x1b[mabc"),
        ("", wd(4), 4, "\x1b[mabc"),
        ("1", wd(4), 5, "\x1b[m1ab\x1b[mc"),
    ] {
        let mut s = new();
        draw(&mut s, first);
        mc(&mut s, "X", m);
        draw(&mut s, "abc");
        resize(&mut s, 3, 3, x, 0);
        assert_eq!(ansi(&s), expected);
    }

    // À cheval sur l'historique et l'écran.
    let suffix = "112233445555556666667";
    let split = || {
        let mut s = new();
        mc(&mut s, "X", sc(4));
        draw(&mut s, suffix);
        assert_eq!(history_text(&s), "X11");
        s
    };
    let mut s = split();
    resize(&mut s, 6, 7, 0, 5);
    assert_eq!(history_text(&s), "X112");
    assert_eq!(s.line_text(0), "233");
    for y in 0..3 {
        for x in 0..4 {
            assert_eq!(q(&s, y, x), Some((x as u8, y as u8 + 1, 4, 1)));
        }
    }
    let mut s = split();
    resize(&mut s, 6, 5, 0, 5);
    assert_eq!(history_text(&s), "1\nX1");
    assert_eq!(s.line_text(0), "2");
    for y in -2..2 {
        for x in 0..4 {
            assert_eq!(q(&s, y, x), Some((x as u8, (y + 2) as u8, 4, 1)));
        }
    }
    assert_eq!(text(&s, -2, 0), "X");
    let all: String = (first_row(&s)..6)
        .map(|y| line_text(&s, y).replace(['_', '\0'], ""))
        .collect();
    assert_eq!(all, format!("X{suffix}"));

    let mut s = new();
    mc(&mut s, "AB", sc(2));
    draw(&mut s, "11223333334444445555556666667");
    assert_eq!(history_text(&s), "AB11");
    resize(&mut s, 6, 7, 0, 5);
    assert_eq!(history_text(&s), "AB112");
    assert_eq!(s.line_text(0), "233");
    assert_line(&s, -1, "A_B_112");
    for x in 0..4 {
        assert_eq!(q(&s, 0, x), Some((x as u8 % 2, 1, 2, 1)));
    }

    // Sans réagencement : écran secondaire.
    let alt = || {
        let mut s = screen(6, 6, 0);
        s.toggle_screen_buffer(true, true);
        mc(&mut s, "XY", sc(3));
        s
    };
    let mut s = alt();
    s.resize(6, 5);
    assert_line(&s, 0, "X__\0\0");
    assert_line(&s, 1, "___\0\0");
    assert_line(&s, 2, "___\0\0");
    let mut s = alt();
    s.resize(2, 6);
    no_multicell(&s, 0..2);
}

#[test]
fn selections() {
    let columns = |s: &Screen, a: (usize, i64), b: (usize, i64)| {
        let first = s.absolute_line_of_visible(0);
        let mut sel = Selection::new(
            Point {
                y: first + a.1,
                x: a.0,
            },
            Mode::Char,
            s,
        );
        sel.cursor = Point {
            y: first + b.1,
            x: b.0,
        };
        sel.columns_in(s, first + a.1)
    };
    let mut s = screen(8, 5, 0);
    abc(&mut s, wd(2));
    assert_eq!(selected(&s, (0, 0), (1, 0)), "ab");
    assert_eq!(columns(&s, (0, 0), (1, 0)), Some((0, 3)));
    assert_eq!(selected(&s, (2, 0), (3, 0)), "bc");
    assert_eq!(columns(&s, (2, 0), (3, 0)), Some((1, 4)));

    abc(&mut s, sc(2));
    mc(&mut s, "d", sc(2));
    assert_eq!(selected(&s, (0, 0), (4, 0)), "abcd");
    assert_eq!(columns(&s, (0, 0), (4, 0)), Some((0, 6)));
    assert_eq!(selected(&s, (1, 1), (1, 1)), "b");
    assert_eq!(selected(&s, (0, 1), (1, 1)), "b");

    s.reset();
    mc(&mut s, "X", sc(2));
    draw(&mut s, "123456abcd");
    for x in 0..3 {
        // Même en partant après le X, dont la ligne basse est prise.
        assert_eq!(selected(&s, (x, 0), (3, 1)), "X123456ab");
    }
    assert_eq!(selected(&s, (0, 1), (3, 1)), "X\nab");

    let mut s = screen(24, 5, 0);
    mc(&mut s, "ab cd ef", sc(2));
    assert_eq!(selected(&s, (6, 1), (9, 0)), "cd");
    s.reset();
    mc(&mut s, "ab", sc(2));
    draw(&mut s, "  ");
    mc(&mut s, "cd", sc(2));
    draw(&mut s, "  ");
    mc(&mut s, "ef", sc(2));
    assert_eq!(selected(&s, (6, 1), (9, 0)), "cd");
}

#[test]
fn hyperlinks() {
    let mut s = screen(8, 5, 0);
    feed(&mut s, "\x1b]8;id=a;url-a\x1b\\");
    mc(&mut s, "ab", sc(2));
    for y in 0..2 {
        for x in 0..8 {
            let link = s.hyperlinks.url(cell(&s, y, x).hyperlink);
            assert_eq!(link, (x < 4).then_some("url-a"));
        }
    }
    assert_eq!(s.text_blocks(0)[1].hyperlink, cell(&s, 0, 2).hyperlink);
}

// }}}

// Tests propres à ce portage {{{

/// Ce que reçoit l'affichage.
#[test]
fn text_blocks() {
    let mut s = screen(10, 5, 10);
    feed(
        &mut s,
        "a好\x1b]66;w=1;b\x07\x1b[2;3H\x1b]66;s=2:w=3:n=1:d=2:v=2:h=1;xy\x07\x1b[2;1H\x1b]66;s=2;Z\x07",
    );
    let blocks = s.text_blocks(0);
    let texts: Vec<_> = blocks.iter().map(|b| b.text.as_str()).collect();
    // Ni le texte ordinaire, ni les caractères larges.
    assert_eq!(texts, ["b", "Z", "xy"]);
    let b = &blocks[2];
    assert_eq!((b.row, b.column), (1, 2));
    assert_eq!((b.rows.clone(), b.columns.clone()), (1..3, 2..8));
    assert_eq!((b.scale, b.width), (2, 3));
    assert_eq!((b.subscale_n, b.subscale_d), (1, 2));
    assert_eq!((b.valign, b.halign), (2, 1));
    assert_eq!(s.text_block_at(0, 2, 7).as_ref(), Some(b));
    assert_eq!(s.text_block_at(0, 0, 1), None);
    assert_eq!(s.text_block_at(9, 99, 99), None);

    // Coupé par le haut, puis rendu entier en remontant dans l'historique.
    feed(&mut s, "\x1b[5;1H\n\n");
    let blocks = s.text_blocks(0);
    assert_eq!(blocks.len(), 2);
    assert_eq!((blocks[1].row, blocks[1].rows.clone()), (-1, 0..1));
    assert_eq!(blocks[1].text, "xy");
    let blocks = s.text_blocks(1);
    assert_eq!((blocks[1].row, blocks[1].rows.clone()), (0, 0..2));
    assert_eq!(s.text_blocks(usize::MAX).len(), 3);

    // Une partie seule.
    let mut s = screen(10, 5, 0);
    at(&mut s, 2, 1, "P", part(2, 2, (2, 1, 2, 1)));
    let blocks = s.text_blocks(0);
    assert_eq!(blocks.len(), 1);
    assert_eq!((blocks[0].row, blocks[0].column), (1, -1));
    assert_eq!(
        (blocks[0].rows.clone(), blocks[0].columns.clone()),
        (2..3, 1..3)
    );
}

#[test]
fn control_chars_and_errors() {
    let mut s = screen(10, 3, 0);
    feed(&mut s, b"\x1b]66;;a\xffb\xc2\x85c\x07");
    assert_eq!(s.line_text(0), "abc");
    feed(
        &mut s,
        "\r\x1b]66;s=2;\x07\x1b]66;q=1;no\x07\x1b]66;w=2\x07",
    );
    assert_eq!(pos(&s), (0, 0));
    assert_eq!(s.line_text(0), "abc");
}

/// Suites d'OSC 66, d'opérations et de redimensionnements au hasard : aucun
/// panic, des cellules cohérentes.
#[test]
fn random_operations() {
    for seed in 1..400u32 {
        let mut state = seed.wrapping_mul(0x9e37_79b9) | 1;
        let mut rnd = |n: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % n
        };
        let (cols, lines) = (rnd(11) as usize + 1, rnd(7) as usize + 1);
        let mut s = screen(cols, lines, rnd(3) as usize * 5);
        let mut log = String::new();
        for _ in 0..60 {
            let (x, y) = (rnd(13), rnd(9));
            let text = [
                "A",
                "好",
                "e\u{301}",
                "ab c",
                "\u{2600}\u{fe0f}",
                "\u{1f1eb}",
            ][rnd(6) as usize];
            let op = match rnd(24) {
                0..=5 => format!("\x1b]66;s={}:w={};{text}\x07", rnd(5), rnd(4)),
                6 | 7 => format!(
                    "\x1b]66;s={}:w={}:x={}:y={}:c={}:r={};{text}\x07",
                    rnd(4),
                    rnd(4),
                    rnd(5),
                    rnd(4),
                    rnd(4),
                    rnd(4)
                ),
                8 => text.repeat(rnd(5) as usize),
                9 => format!("\x1b[{}r", ["", "2;4", "1;3", "3"][rnd(4) as usize]),
                10 => format!("\x1b[{}{}", rnd(5), ["L", "M"][rnd(2) as usize]),
                11 => format!("\x1b[{}{}", rnd(5), ["@", "P", "X"][rnd(3) as usize]),
                12 => format!("\x1b[{}{}", rnd(4), ["S", "T", "+T"][rnd(3) as usize]),
                13 => format!("\x1b[{}J", [0, 1, 2, 3, 22][rnd(5) as usize]),
                14 => format!("\x1b[{}K", rnd(3)),
                15 => ["\x1bM", "\x1bD", "\n", "\r\n\n"][rnd(4) as usize].into(),
                16 => ["\x1b[4h", "\x1b[4l", "\x1b[?7l", "\x1b[?7h"][rnd(4) as usize].into(),
                17 => ["\x1b[?1049h", "\x1b[?1049l", "\t", "\x1b#8"][rnd(4) as usize].into(),
                18 => ["\u{fe0e}", "\u{fe0f}", "\u{301}", "\u{903}"][rnd(4) as usize].into(),
                19 => {
                    let (l, c) = (rnd(9) as usize + 1, rnd(13) as usize + 1);
                    log += &format!("[{l}×{c}]");
                    s.resize(l, c);
                    String::new()
                }
                _ => format!("\x1b[{y};{x}H"),
            };
            log += &op;
            feed(&mut s, &op);
            char_runs(&s);
            for y in first_row(&s)..s.lines() as i64 {
                let cells = s.range_row(y).unwrap();
                for (x, c) in cells.iter().enumerate() {
                    if !c.is_multicell() {
                        assert_eq!(
                            (c.x, c.y, c.width, c.scale),
                            (0, 0, 0, 0),
                            "graine {seed} : {log:?}"
                        );
                        continue;
                    }
                    assert!((c.x as usize) < x_limit(c) && c.y < c.scale);
                    assert!(char_columns(&cells, x).contains(&x));
                }
            }
            s.text_blocks(rnd(8) as usize);
            selected(&s, (0, 0), (s.columns() - 1, s.lines() as i64 - 1));
            as_ansi(&s, true);
        }
    }
}

/// Le ménage du cache de texte garde les textes encore à l'écran, dans
/// l'autre écran et dans l'historique.
#[test]
fn text_cache_is_collected() {
    let mut s = screen(10, 3, 5);
    mc(&mut s, "ab", wd(2));
    feed(&mut s, "\n\n\n\r");
    mc(&mut s, "cd", wd(2));
    s.toggle_screen_buffer(true, true);
    mc(&mut s, "ef", wd(2));
    for i in 0..20_000 {
        s.cursor.x = 2;
        mc(&mut s, &format!("{i}"), wd(5));
    }
    assert!(s.store.text.len() < 10_000, "{}", s.store.text.len());
    assert_eq!(text(&s, 0, 0), "ef");
    assert!(s.line_text(s.cursor.y).starts_with("ef1999"));
    s.toggle_screen_buffer(true, true);
    assert!(contains(&s, "cd"));
    assert_eq!(text(&s, first_row(&s), 0), "ab");
}

#[test]
fn styles_are_collected() {
    use crate::cell::color;
    let mut s = screen(10, 3, 5);
    let fg = |s: &Screen, y: i64| s.store.styles.get(s.range_row(y).unwrap()[0].style).fg;
    for i in 0..40_000u32 {
        s.cursor.style.fg = color::rgb((i >> 16) as u8, (i >> 8) as u8, i as u8);
        feed(&mut s, "x\r\n");
    }
    assert!(s.store.styles.len() < 20_000, "{}", s.store.styles.len());
    // Écran et historique gardent leurs couleurs.
    for y in -5..2i64 {
        let i = (39_998 + y) as u32;
        assert_eq!(fg(&s, y), color::rgb(0, (i >> 8) as u8, i as u8), "{y}");
    }
}

// }}}
