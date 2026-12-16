// Portage de kitty/line.c et kitty/lineops.h
// Copyright (C) 2016-2024 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Opérations sur une ligne de cellules.
//!
//! Une ligne est une tranche de [`Cell`] ; les tampons ([`crate::linebuf`],
//! [`crate::history`]) les rangent. [`Line`] est une copie autonome.

use crate::ansi::{AnsiWriter, Neighbour};
use crate::cell::{Cell, CellStyle, LineAttrs};
use crate::multicell::{char_columns, continues_from_above};
use crate::store::{MAX_NUM_CODEPOINTS_PER_CELL, Store, TextCache};
use std::ops::Range;

/// Copie d'une ligne.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub cells: Vec<Cell>,
    pub attrs: LineAttrs,
}

impl Line {
    pub fn new(xnum: usize) -> Self {
        Line {
            cells: vec![Cell::default(); xnum],
            attrs: LineAttrs::default(),
        }
    }
}

/// Points de code d'une cellule (vide si elle n'a pas de texte).
pub fn cell_text(cell: &Cell, text: &TextCache, out: &mut Vec<u32>) {
    out.clear();
    if let Some(i) = cell.text_index() {
        out.extend_from_slice(text.get(i));
    } else if cell.has_text() {
        out.push(cell.raw_text());
    }
}

/// Premier point de code d'une cellule (0 pour une cellule vide ou la suite
/// d'un caractère multicell).
pub fn cell_char(cell: &Cell, text: &TextCache) -> u32 {
    if !cell.is_char_start() {
        return 0;
    }
    match cell.text_index() {
        Some(i) => text.get(i).first().copied().unwrap_or(0),
        None => cell.raw_text(),
    }
}

/// Colonne qui suit la dernière cellule portant du texte.
pub fn xlimit(cells: &[Cell]) -> usize {
    cells.iter().rposition(Cell::has_text).map_or(0, |i| i + 1)
}

/// Texte de `cells[start..limit]` (`unicode_in_range` de kitty) : une
/// cellule vide donne une espace (ou rien avec `skip_zero_cells`), la suite
/// d'un caractère multicell rien, une tabulation garde les espaces qu'elle a
/// sautées.
pub fn text_in_range(
    cells: &[Cell],
    text: &TextCache,
    start: usize,
    limit: usize,
    include_cc: bool,
    skip_zero_cells: bool,
    out: &mut String,
) {
    let skip = |_: usize, _: &Cell| true;
    range_text(
        cells,
        text,
        start..limit,
        include_cc,
        skip_zero_cells,
        skip,
        out,
    );
}

/// [`text_in_range`] quand la rangée du dessus est connue : un caractère dont
/// elle n'a rien donne son texte ici, par la première rangée qui en reste.
pub(crate) fn text_in_range_below(
    cells: &[Cell],
    above: Option<&[Cell]>,
    text: &TextCache,
    range: Range<usize>,
    out: &mut String,
) {
    let skip = |x: usize, c: &Cell| continues_from_above(c, above, x);
    range_text(cells, text, range, true, false, skip, out);
}

fn range_text(
    cells: &[Cell],
    text: &TextCache,
    Range { start, end: limit }: Range<usize>,
    include_cc: bool,
    skip_zero_cells: bool,
    skip_lower_row: impl Fn(usize, &Cell) -> bool,
    out: &mut String,
) {
    let mut lc = Vec::new();
    let limit = limit.min(cells.len());
    let mut i = start;
    while i < limit {
        let c = &cells[i];
        if c.is_multicell()
            && (c.x > 0 && char_columns(cells, i).start != i || c.y > 0 && skip_lower_row(i, c))
        {
            i += 1;
            continue;
        }
        cell_text(c, text, &mut lc);
        if lc.is_empty() {
            if !skip_zero_cells {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if lc[0] == '\t' as u32 {
            out.push('\t');
            let mut skip = lc.get(1).copied().unwrap_or(0);
            while skip > 0 && i + 1 < limit && cells[i + 1].single_char() == Some(' ' as u32) {
                i += 1;
                skip -= 1;
            }
        } else {
            let n = if include_cc { lc.len() } else { 1 };
            out.extend(lc[..n].iter().filter_map(|&c| char::from_u32(c)));
        }
        i += 1;
    }
}

/// Texte de la ligne sans les cellules vides de la fin (`str(line)` chez
/// kitty).
pub fn line_as_string(cells: &[Cell], text: &TextCache) -> String {
    let mut out = String::new();
    text_in_range(cells, text, 0, xlimit(cells), true, false, &mut out);
    out
}

/// Efface le texte de `num` cellules à partir de `at` en gardant leur style.
pub fn clear_text(cells: &mut [Cell], at: usize, num: usize, ch: u32) {
    let end = (at + num).min(cells.len());
    for c in cells.get_mut(at..end).into_iter().flatten() {
        let style = c.style;
        *c = Cell::blank(style);
        c.set_char(ch);
    }
}

/// Pose un style sur `num` cellules à partir de `at`, en vidant leur texte
/// si `clear_char`.
pub fn apply_style(cells: &mut [Cell], at: usize, num: usize, style: u32, clear_char: bool) {
    let end = (at + num).min(cells.len());
    for c in cells.get_mut(at..end).into_iter().flatten() {
        if clear_char {
            *c = Cell::blank(style);
        } else {
            c.style = style;
        }
    }
}

/// Pose un caractère seul dans une cellule, avec le style `style` (ou celui
/// qu'elle a déjà) et un lien.
pub fn set_char(cells: &mut [Cell], at: usize, ch: u32, style: Option<u32>, hyperlink: u16) {
    let c = &mut cells[at];
    let style = style.unwrap_or(c.style);
    *c = Cell::blank(style);
    c.set_char(ch);
    c.hyperlink = hyperlink;
}

/// Ajoute une marque combinante au texte d'une cellule (au plus
/// [`MAX_NUM_CODEPOINTS_PER_CELL`] points de code).
pub fn add_combining_char(cells: &mut [Cell], x: usize, ch: u32, text: &mut TextCache) {
    let c = &mut cells[x];
    if !c.has_text() {
        return;
    }
    let mut lc = Vec::new();
    cell_text(c, text, &mut lc);
    if lc.len() >= MAX_NUM_CODEPOINTS_PER_CELL {
        return;
    }
    lc.push(ch);
    c.set_text_index(text.get_or_insert(&lc));
}

/// Copie le texte de `chars` dans les cellules à partir de `x`, une cellule
/// par caractère, avec le style `style` (aide des tests, `set_text` de
/// kitty).
pub fn set_text(cells: &mut [Cell], x: usize, chars: &str, style: u32) {
    for (i, ch) in chars.chars().enumerate() {
        if x + i >= cells.len() {
            break;
        }
        set_char(cells, x + i, ch as u32, Some(style), 0);
    }
}

/// Texte de la ligne avec ses SGR et ses tailles de texte, en partant du
/// style `prev` (mis à jour) : pas de remise à zéro à la fin, comme
/// `line_as_ansi` de kitty. Les rangées voisines ne sont pas connues : les
/// caractères de plusieurs lignes sont censés être entiers.
pub fn line_as_ansi(cells: &[Cell], store: &Store, prev: &mut CellStyle, out: &mut String) {
    let mut w = AnsiWriter::default();
    w.prev = *prev;
    let neighbours = |_| Neighbour::Unknown;
    w.line(cells, cells.len(), store, &neighbours, true, out);
    *prev = w.prev;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_text() {
        // test_line de kitty_tests/datatypes.py
        let mut store = Store::default();
        let mut l = Line::new(3);
        assert_eq!(line_as_string(&l.cells, &store.text), "");
        set_text(&mut l.cells, 0, " ", 0);
        for ch in ['\u{300}', '\u{e0100}', '\u{302}', '\u{301}'] {
            add_combining_char(&mut l.cells, 0, ch as u32, &mut store.text);
        }
        assert_eq!(
            line_as_string(&l.cells, &store.text),
            " \u{300}\u{e0100}\u{302}\u{301}"
        );
        assert!(!l.cells[1].has_text());

        let t = "Testing with simple text";
        let mut l = Line::new(t.chars().count());
        set_text(&mut l.cells, 0, t, 0);
        assert_eq!(line_as_string(&l.cells, &store.text), t);
        set_text(&mut l.cells, 0, "a", 0);
        assert_eq!(
            line_as_string(&l.cells, &store.text),
            format!("a{}", &t[1..])
        );

        let mut l = Line::new(10);
        set_text(&mut l.cells, 0, "0123456789", 0);
        set_text(&mut l.cells, 3, "xy", 0);
        assert_eq!(line_as_string(&l.cells, &store.text), "012xy56789");
    }

    #[test]
    fn clear_and_style() {
        let store = Store::default();
        let mut l = Line::new(5);
        set_text(&mut l.cells, 0, "00000", 7);
        clear_text(&mut l.cells, 1, 2, 0);
        assert_eq!(line_as_string(&l.cells, &store.text), "0  00");
        assert_eq!(l.cells[1].style, 7);
        apply_style(&mut l.cells, 3, 10, 2, false);
        assert_eq!(
            (l.cells[3].style, l.cells[4].style, l.cells[2].style),
            (2, 2, 7)
        );
        apply_style(&mut l.cells, 4, 1, 3, true);
        assert!(!l.cells[4].has_text());
        assert_eq!(line_as_string(&l.cells, &store.text), "0  0");
    }

    #[test]
    fn ansi() {
        let mut store = Store::default();
        let mut c = CellStyle::default();
        c.attrs.set_bold(true);
        c.attrs.set_italic(true);
        c.attrs.set_reverse(true);
        c.attrs.set_strike(true);
        c.attrs.set_dim(true);
        c.fg = 4 << 8 | 1;
        c.bg = 1 << 24 | 2 << 16 | 3 << 8 | 2;
        c.decoration_fg = 5 << 8 | 1;
        let s = store.styles.intern(&c);
        let mut l = Line::new(5);
        set_text(&mut l.cells, 0, "00000", 0);
        let ansi = |l: &Line, store: &Store| {
            let mut out = String::new();
            line_as_ansi(&l.cells, store, &mut CellStyle::default(), &mut out);
            out
        };
        assert_eq!(ansi(&l, &store), "00000");
        set_text(&mut l.cells, 0, "1", s);
        assert_eq!(
            ansi(&l, &store),
            "\x1b[1;2;3;7;9;34;48:2:1:2:3;58:5:5m1\x1b[22;23;27;29;39;49;59m0000"
        );
    }
}
