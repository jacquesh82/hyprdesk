// D'après la sélection de kitty (screen.c, Selection) — Copyright (C)
// 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Sélection de texte à la souris.
//!
//! Les lignes sont repérées par un numéro absolu
//! ([`Screen::absolute_line`]) : la sélection suit le texte quand l'écran
//! défile. Elle ne vaut que pour la [`Screen::generation`] où elle a été
//! faite (contenu remplacé : effacement, écran alternatif, taille).

use crate::cell::Cell;
use crate::line;
use crate::screen::Screen;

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
        let (mut a, mut b) = if self.anchor <= self.cursor {
            (self.anchor, self.cursor)
        } else {
            (self.cursor, self.anchor)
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

    /// Colonnes sélectionnées de la ligne `y` (`start..end`), s'il y en a.
    pub fn columns_in(&self, screen: &Screen, y: i64) -> Option<(usize, usize)> {
        let (a, b) = self.bounds(screen);
        if y < a.y || y > b.y {
            return None;
        }
        let cols = screen.columns();
        Some(match self.mode {
            Mode::Rect => (a.x, (b.x + 1).min(cols)),
            _ => {
                let start = if y == a.y { a.x } else { 0 };
                let end = if y == b.y { (b.x + 1).min(cols) } else { cols };
                (start, end)
            }
        })
    }

    /// La sélection est-elle vide (un simple clic) ?
    pub fn is_empty(&self) -> bool {
        self.mode == Mode::Char && self.anchor == self.cursor
    }

    /// Texte sélectionné : espaces de fin de ligne retirés, lignes renvoyées
    /// recollées sans saut de ligne.
    pub fn text(&self, screen: &Screen) -> String {
        let (a, b) = self.bounds(screen);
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
                line::text_in_range(cells, &screen.store.text, start, end, true, false, &mut s);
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
    let ch = |x: usize| -> Option<char> {
        let c: &Cell = cells.get(x)?;
        char::from_u32(line::cell_char(c, &screen.store.text)).filter(|&c| c != '\0')
    };
    // Seconde moitié d'un caractère large : son début.
    let x = cells
        .get(p.x)
        .filter(|c| c.is_multicell())
        .map_or(p.x, |c| p.x.saturating_sub(c.x as usize));
    if !ch(x).is_some_and(is_word_char) {
        return (p.x, p.x);
    }
    let mut s = x;
    while s > 0
        && (ch(s - 1).is_some_and(is_word_char)
            || cells.get(s - 1).is_some_and(|c| !c.is_char_start()))
    {
        s -= 1;
    }
    let mut e = x;
    while e + 1 < cells.len()
        && (ch(e + 1).is_some_and(is_word_char) || !cells[e + 1].is_char_start())
    {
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
