// D'après la sélection de kitty (screen.c, Selection) — Copyright (C)
// 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Sélection de texte à la souris.
//!
//! Les lignes sont repérées par un numéro absolu
//! ([`Screen::absolute_line`]) : la sélection suit le texte quand l'écran
//! défile. Elle ne vaut que pour la [`Screen::generation`] où elle a été
//! faite (contenu remplacé : effacement, écran alternatif, taille).

use crate::line;
use crate::multicell::{char_columns, continues_from_above};
use crate::screen::Screen;
use std::collections::VecDeque;

/// Caractères qui font partie d'un mot au double clic, en plus des lettres
/// et des chiffres (`select_by_word_characters` de kitty).
pub const WORD_CHARS: &str = "@-./_~?&=%+#";

/// Façon de sélectionner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Glisser : caractère par caractère.
    Char,
    /// Double clic : par mots.
    Word,
    /// Triple clic : par lignes logiques (renvois compris).
    Line,
    /// Ctrl + Alt + glisser : rectangle.
    Rect,
}

/// Position : colonne et ligne absolue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub y: i64,
    pub x: usize,
}

/// Une sélection en cours ou finie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Point,
    pub cursor: Point,
    pub mode: Mode,
    pub generation: u64,
}

impl Selection {
    pub fn new(at: Point, mode: Mode, screen: &Screen) -> Self {
        Selection {
            anchor: at,
            cursor: at,
            mode,
            generation: screen.generation(),
        }
    }

    /// Toujours valable pour cet écran ?
    pub fn is_valid(&self, screen: &Screen) -> bool {
        self.generation == screen.generation()
    }

    /// Début et fin (comprise), étendus aux mots ou aux lignes.
    pub fn bounds(&self, screen: &Screen) -> (Point, Point) {
        let cursor = self.cursor_in_tall_text(screen);
        let (mut a, mut b) = if self.anchor <= cursor {
            (self.anchor, cursor)
        } else {
            (cursor, self.anchor)
        };
        match self.mode {
            Mode::Char => {}
            Mode::Rect => {
                let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
                a.x = x0;
                b.x = x1;
            }
            Mode::Word => {
                a.x = word_bounds(screen, a).0;
                b.x = word_bounds(screen, b).1;
            }
            Mode::Line => {
                while screen.absolute_line_is_continued(a.y) {
                    a.y -= 1;
                }
                while screen.absolute_line_wraps(b.y) {
                    b.y += 1;
                }
                a.x = 0;
                b.x = screen.columns().saturating_sub(1);
            }
        }
        (a, b)
    }

    /// Fin de la sélection : dans du texte agrandi, glisser d'une rangée à
    /// l'autre des mêmes caractères reste sur la même ligne de texte.
    fn cursor_in_tall_text(&self, screen: &Screen) -> Point {
        let cell = |p: Point| screen.absolute_line(p.y)?.get(p.x).copied();
        match (cell(self.anchor), cell(self.cursor)) {
            (Some(a), Some(c))
                if a.scale > 1
                    && (a.scale, a.subscale_n, a.subscale_d)
                        == (c.scale, c.subscale_n, c.subscale_d)
                    && self.anchor.y - i64::from(a.y) == self.cursor.y - i64::from(c.y) =>
            {
                Point {
                    y: self.anchor.y,
                    ..self.cursor
                }
            }
            _ => self.cursor,
        }
    }

    /// Colonnes sélectionnées de la ligne `y` (`start..end`), s'il y en a.
    pub fn columns_in(&self, screen: &Screen, y: i64) -> Option<(usize, usize)> {
        let (a, b) = self.bounds(screen);
        if y < a.y || y > b.y {
            return None;
        }
        let cols = screen.columns();
        let (mut start, mut end) = match self.mode {
            Mode::Rect => (a.x, (b.x + 1).min(cols)),
            _ => {
                let start = if y == a.y { a.x } else { 0 };
                let end = if y == b.y { (b.x + 1).min(cols) } else { cols };
                (start, end)
            }
        };
        // Les caractères larges ou agrandis des bords sont pris en entier.
        if start < end
            && let Some(cells) = screen.absolute_line(y)
        {
            start = char_columns(&cells, start).start;
            end = end.max(char_columns(&cells, end - 1).end);
        }
        Some((start, end))
    }

    /// La sélection est-elle vide (un simple clic) ?
    pub fn is_empty(&self) -> bool {
        self.mode == Mode::Char && self.anchor == self.cursor
    }

    /// Texte sélectionné : espaces de fin de ligne retirés, lignes renvoyées
    /// recollées sans saut de ligne.
    pub fn text(&self, screen: &Screen) -> String {
        let (a, b) = self.bounds(screen);
        let multiline = |y| {
            screen
                .absolute_line(y)
                .is_some_and(|cells| cells.iter().any(|c| c.scale > 1))
        };
        if (a.y..=b.y).any(multiline) {
            return self.text_with_multiline_chars(screen, a.y, b.y);
        }
        let mut out = String::new();
        for y in a.y..=b.y {
            let Some(cells) = screen.absolute_line(y) else {
                continue;
            };
            let Some((start, end)) = self.columns_in(screen, y) else {
                continue;
            };
            let end = end.min(cells.len());
            let mut s = String::new();
            if start < end {
                line::text_in_range(&cells, &screen.store.text, start, end, true, false, &mut s);
            }
            let wraps =
                self.mode != Mode::Rect && end == screen.columns() && screen.absolute_line_wraps(y);
            if wraps && y != b.y {
                out.push_str(&s);
            } else {
                out.push_str(s.trim_end());
                if y != b.y {
                    out.push('\n');
                }
            }
        }
        out
    }

    /// [`Self::text`] quand des caractères agrandis occupent plusieurs des
    /// lignes `first..=last` : choisir une de leurs rangées, c'est choisir
    /// leur texte, qui va avec la plus haute de celles qui sont présentes.
    fn text_with_multiline_chars(&self, screen: &Screen, first: i64, last: i64) -> String {
        let cols = screen.columns();
        let mut selected: VecDeque<Vec<bool>> = VecDeque::new();
        // Ligne de `selected[0]`.
        let mut top = first;
        for y in first..=last {
            selected.push_back(vec![false; cols]);
            let (Some(cells), Some((start, end))) =
                (screen.absolute_line(y), self.columns_in(screen, y))
            else {
                continue;
            };
            for x in start..end.min(cols) {
                let mut row = y;
                selected[(row - top) as usize][x] = true;
                let mut c = cells.get(x).copied();
                while let Some(cell) = c {
                    let above = screen.absolute_line(row - 1);
                    if !continues_from_above(&cell, above.as_deref(), x) {
                        break;
                    }
                    row -= 1;
                    if row < top {
                        selected.push_front(vec![false; cols]);
                        top = row;
                    }
                    selected[(row - top) as usize][x] = true;
                    c = above.and_then(|a| a.get(x).copied());
                }
            }
        }
        // Les dernières lignes n'ont rien en propre si elles ne font que
        // continuer des caractères.
        while let Some(row) = selected.back() {
            let y = top + selected.len() as i64 - 1;
            let above = screen.absolute_line(y - 1);
            let own_text = screen.absolute_line(y).is_some_and(|cells| {
                cells.iter().enumerate().any(|(x, c)| {
                    row[x] && c.has_text() && !continues_from_above(c, above.as_deref(), x)
                })
            });
            if own_text {
                break;
            }
            selected.pop_back();
        }
        let mut out = String::new();
        let n = selected.len();
        for (i, row) in selected.iter().enumerate() {
            let y = top + i as i64;
            let cells = screen.absolute_line(y).unwrap_or_default();
            let above = (i > 0).then(|| screen.absolute_line(y - 1)).flatten();
            let mut s = String::new();
            let mut x = 0;
            while x < cells.len() {
                let end = row[x..]
                    .iter()
                    .position(|&v| v != row[x])
                    .map_or(cols, |n| x + n);
                if row[x] {
                    let range = x..end.min(cells.len());
                    line::text_in_range_below(
                        &cells,
                        above.as_deref(),
                        &screen.store.text,
                        range,
                        &mut s,
                    );
                }
                x = end;
            }
            let wraps = self.mode != Mode::Rect
                && row.last() == Some(&true)
                && screen.absolute_line_wraps(y);
            if wraps && i + 1 < n {
                out.push_str(&s);
            } else {
                out.push_str(s.trim_end());
                if i + 1 < n {
                    out.push('\n');
                }
            }
        }
        out
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || WORD_CHARS.contains(c)
}

/// Bornes (comprises) du mot sous `p` ; la cellule seule si ce n'est pas
/// un caractère de mot.
pub fn word_bounds(screen: &Screen, p: Point) -> (usize, usize) {
    let Some(cells) = screen.absolute_line(p.y) else {
        return (p.x, p.x);
    };
    // Une cellule vaut par le caractère qui l'occupe, même large ou agrandi.
    let in_word = |x: usize| {
        cells.get(x).is_some_and(|c| {
            let first = match c.text_index() {
                Some(i) => screen.store.text.get(i).first().copied(),
                None => Some(c.raw_text()),
            };
            first.and_then(char::from_u32).is_some_and(is_word_char)
        })
    };
    if !in_word(p.x) {
        return (p.x, p.x);
    }
    let (mut s, mut e) = (p.x, p.x);
    while s > 0 && in_word(s - 1) {
        s -= 1;
    }
    while in_word(e + 1) {
        e += 1;
    }
    (s, e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Parser;

    fn screen(text: &str, lines: usize, cols: usize) -> Screen {
        let mut s = Screen::new(lines, cols, 100);
        Parser::new().feed(text.as_bytes(), &mut s);
        s
    }

    fn pt(s: &Screen, x: usize, y: usize) -> Point {
        Point {
            x,
            y: s.absolute_line_of_visible(y),
        }
    }

    #[test]
    fn char_selection() {
        let s = screen("bonjour le monde\r\nseconde ligne   \r\nfin", 4, 20);
        let mut sel = Selection::new(pt(&s, 8, 0), Mode::Char, &s);
        sel.cursor = pt(&s, 6, 1);
        assert_eq!(sel.text(&s), "le monde\nseconde");
        // À l'envers : même texte.
        let mut rev = Selection::new(pt(&s, 6, 1), Mode::Char, &s);
        rev.cursor = pt(&s, 8, 0);
        assert_eq!(rev.text(&s), "le monde\nseconde");
        // Espaces de fin retirés.
        let mut all = Selection::new(pt(&s, 0, 1), Mode::Char, &s);
        all.cursor = pt(&s, 19, 1);
        assert_eq!(all.text(&s), "seconde ligne");
    }

    #[test]
    fn wrapped_lines_are_joined() {
        let s = screen("abcdefghij", 3, 4);
        let mut sel = Selection::new(pt(&s, 0, 0), Mode::Char, &s);
        sel.cursor = pt(&s, 1, 2);
        assert_eq!(sel.text(&s), "abcdefghij");
    }

    #[test]
    fn words_and_lines() {
        let s = screen("cd ~/src/hyprterm-vt && ls\r\nautre", 3, 40);
        let sel = Selection::new(pt(&s, 9, 0), Mode::Word, &s);
        assert_eq!(sel.text(&s), "~/src/hyprterm-vt");
        let sel = Selection::new(pt(&s, 0, 0), Mode::Word, &s);
        assert_eq!(sel.text(&s), "cd");
        let s = screen("abcdefghij\r\nsuite", 4, 4);
        let sel = Selection::new(pt(&s, 1, 1), Mode::Line, &s);
        assert_eq!(sel.text(&s), "abcdefghij");
        let s = screen("日本語 ok", 2, 20);
        let sel = Selection::new(pt(&s, 3, 0), Mode::Word, &s);
        assert_eq!(sel.text(&s), "日本語");
    }

    #[test]
    fn rectangle() {
        let s = screen("abcdef\r\nghijkl\r\nmnopqr", 3, 10);
        let mut sel = Selection::new(pt(&s, 1, 0), Mode::Rect, &s);
        sel.cursor = pt(&s, 3, 2);
        assert_eq!(sel.text(&s), "bcd\nhij\nnop");
    }

    #[test]
    fn follows_scrolling_and_dies_with_content() {
        let mut s = screen("un\r\ndeux\r\ntrois", 3, 10);
        let mut sel = Selection::new(pt(&s, 0, 1), Mode::Char, &s);
        sel.cursor = pt(&s, 3, 1);
        Parser::new().feed(b"\r\nquatre\r\ncinq", &mut s);
        // « deux » est parti dans l'historique : la sélection le suit.
        assert_eq!(sel.text(&s), "deux");
        assert!(sel.is_valid(&s));
        Parser::new().feed(b"\x1b[2J", &mut s);
        assert!(!sel.is_valid(&s));
    }
}
