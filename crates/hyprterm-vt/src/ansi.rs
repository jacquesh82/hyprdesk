// Portage de kitty/line.c (line_as_ansi, text_in_cell_ansi) —
// Copyright (C) 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Lignes en texte ANSI : SGR et tailles de texte (OSC 66).
//!
//! Un terminal qui relit ce texte retrouve les mêmes cellules. Un caractère
//! entier s'écrit avec la ligne de son sommet ; d'un caractère incomplet
//! s'écrit la partie présente. Il faut donc voir les rangées voisines.

use crate::cell::{Cell, CellStyle};
use crate::line::{cell_text, xlimit};
use crate::multicell::{
    char_columns, columns_are_complete, continues_from_above, continues_vertically, x_limit,
};
use crate::store::Store;
use std::borrow::Cow;
use std::ops::Range;

/// Rangée voisine de celle qu'on écrit.
pub(crate) enum Neighbour<'a> {
    /// On ne sait pas : elle est censée continuer les caractères.
    Unknown,
    /// Il n'y en a pas.
    Absent,
    Row(Cow<'a, [Cell]>),
}

/// Rangée à `dy` lignes de celle qu'on écrit (négatif : au-dessus).
pub(crate) type Neighbours<'a> = &'a dyn Fn(i64) -> Neighbour<'a>;

/// Écriture de lignes successives.
#[derive(Debug, Default)]
pub(crate) struct AnsiWriter {
    /// Style en vigueur.
    pub prev: CellStyle,
    /// La ligne d'avant se poursuit sur celle-ci.
    previous_line_continued: bool,
    /// Et ses dernières cellules n'ont pas été écrites : elles continuent un
    /// caractère écrit plus haut.
    skipped_to_end_of_line: bool,
    skipped_before_line: bool,
    /// Fin des cellules non écrites juste avant la position (0 : aucune).
    skipped_limit: usize,
    wrote_text: bool,
    /// Réglages de l'OSC 66 ouvert.
    open: Option<Cell>,
}

/// Rangées, au plus `max`, qui continuent au-dessous (`step` 1) ou au-dessus
/// (-1) le caractère des colonnes `columns`.
fn rows_continuing(
    cells: &[Cell],
    columns: &Range<usize>,
    neighbours: Neighbours<'_>,
    step: i64,
    max: usize,
) -> usize {
    let c = &cells[columns.start];
    for n in 0..max {
        let dy = step * (n as i64 + 1);
        let other = match neighbours(dy) {
            Neighbour::Unknown => return max,
            Neighbour::Absent => return n,
            Neighbour::Row(r) => r,
        };
        let same = usize::try_from(i64::from(c.y) + dy).is_ok_and(|y| {
            other
                .get(columns.start)
                .is_some_and(|o| continues_vertically(o, c, y))
        });
        if !same || char_columns(&other, columns.start) != *columns {
            return n;
        }
    }
    max
}

impl AnsiWriter {
    fn close_multicell(&mut self, out: &mut String) {
        if self.open.take().is_some() {
            out.push('\x07');
        }
    }

    /// Ouvre un OSC 66 ; `part` : colonnes et lignes de la partie à dessiner,
    /// depuis la cellule `c`.
    fn open_multicell(&mut self, c: &Cell, part: Option<(usize, usize)>, out: &mut String) {
        use std::fmt::Write;
        self.open = Some(*c);
        let mut keys = Vec::new();
        let mut key = |k: char, v: usize, wanted: bool| {
            if wanted {
                let mut s = String::new();
                let _ = write!(s, "{k}={v}");
                keys.push(s);
            }
        };
        key('w', c.width.into(), !c.natural_width() || part.is_some());
        key('s', c.scale.into(), c.scale > 1);
        key('n', c.subscale_n.into(), c.subscale_n > 0);
        key('d', c.subscale_d.into(), c.subscale_d > 0);
        key('v', c.valign.into(), c.valign > 0);
        key('h', c.halign.into(), c.halign > 0);
        if let Some((columns, rows)) = part {
            let (x, y) = (c.x as usize, c.y as usize);
            key('x', x, x > 0);
            key('y', y, y > 0);
            key('c', columns, columns + x != x_limit(c));
            key('r', rows, rows + y != c.scale as usize);
        }
        let _ = write!(out, "\x1b]66;{};", keys.join(":"));
    }

    fn open_multicell_if_needed(&mut self, c: &Cell, out: &mut String) {
        if c.is_sized_text() {
            self.open_multicell(c, None, out);
        }
    }

    /// Écrit le texte de la cellule `x`. Rend le nombre d'espaces à sauter
    /// après une tabulation.
    fn cell(
        &mut self,
        cells: &[Cell],
        x: usize,
        store: &Store,
        neighbours: Neighbours<'_>,
        skip_lower_rows: bool,
        out: &mut String,
    ) -> u32 {
        let c = &cells[x];
        let mut is_part = false;
        if c.is_multicell() {
            let columns = char_columns(cells, x);
            if x != columns.start {
                return 0;
            }
            if skip_lower_rows && c.y > 0 && rows_continuing(cells, &columns, neighbours, -1, 1) > 0
            {
                self.skipped_limit = columns.end;
                return 0;
            }
            let below = (c.scale as usize).saturating_sub(c.y as usize + 1);
            let down = rows_continuing(cells, &columns, neighbours, 1, below);
            if c.y == 0 && down == below && columns_are_complete(cells, &columns) {
                // Les caractères de largeur naturelle et de mêmes réglages
                // partagent un OSC 66.
                let shared = self.open.is_none_or(|o| {
                    o.natural_width()
                        && c.natural_width()
                        && (o.scale, o.subscale_n, o.subscale_d, o.valign, o.halign)
                            == (c.scale, c.subscale_n, c.subscale_d, c.valign, c.halign)
                });
                if !shared {
                    self.close_multicell(out);
                }
                if self.open.is_none() {
                    self.open_multicell_if_needed(c, out);
                }
            } else {
                self.close_multicell(out);
                let after_skipped = if self.skipped_limit > 0 {
                    self.skipped_limit == x
                } else {
                    self.skipped_before_line && x == 0
                };
                if after_skipped {
                    // Une partie se dessine où est le curseur, alors qu'un
                    // texte passe après les cellules non écrites : une
                    // espace les fait passer, puis le curseur revient dessus.
                    out.push_str(" \x1b[D");
                }
                self.open_multicell(c, Some((columns.len(), down + 1)), out);
                is_part = true;
            }
        } else {
            self.close_multicell(out);
        }
        self.skipped_limit = 0;
        self.skipped_before_line = false;
        self.wrote_text = true;
        let mut lc = Vec::new();
        cell_text(c, &store.text, &mut lc);
        let mut skip = 0;
        match lc.first() {
            None | Some(0) => out.push(' '),
            Some(9) => {
                out.push('\t');
                skip = lc.get(1).copied().unwrap_or(0);
            }
            Some(_) => out.extend(lc.iter().filter_map(|&c| char::from_u32(c))),
        }
        if is_part {
            self.close_multicell(out);
        }
        skip
    }

    /// Fin des cellules à écrire d'une ligne qui se poursuit. Ses cellules
    /// vides du bout s'écrivent aussi, pour que le renvoi à la ligne se
    /// refasse au même endroit, sauf si elles viennent d'un caractère qui
    /// n'y tenait pas.
    fn continued_limit(
        cells: &[Cell],
        columns: usize,
        neighbours: Neighbours<'_>,
        skip_lower_rows: bool,
    ) -> usize {
        let limit = xlimit(cells);
        if limit == columns {
            return limit;
        }
        if limit > 0 && skip_lower_rows {
            let last = &cells[limit - 1];
            if last.is_multicell()
                && last.y > 0
                && rows_continuing(cells, &char_columns(cells, limit - 1), neighbours, -1, 1) > 0
            {
                return columns;
            }
        }
        let Neighbour::Row(below) = neighbours(1) else {
            return limit;
        };
        let Some(first) = below.first() else {
            return limit;
        };
        if continues_from_above(first, Some(cells), 0) {
            return columns;
        }
        if columns - limit < char_columns(&below, 0).len() {
            limit
        } else {
            columns
        }
    }

    /// Écrit une ligne de `columns` colonnes, dont les cellules vides de la
    /// fin peuvent manquer à `cells`. `skip_lower_rows` : les caractères qui
    /// viennent de la rangée du dessus ont été écrits avec elle.
    pub fn line(
        &mut self,
        cells: &[Cell],
        columns: usize,
        store: &Store,
        neighbours: Neighbours<'_>,
        skip_lower_rows: bool,
        out: &mut String,
    ) {
        let continued =
            cells.len() == columns && cells.last().is_some_and(Cell::next_char_was_wrapped);
        let limit = if continued {
            Self::continued_limit(cells, columns, neighbours, skip_lower_rows)
        } else {
            xlimit(cells)
        };
        let continues_previous = std::mem::take(&mut self.previous_line_continued);
        self.skipped_before_line = std::mem::take(&mut self.skipped_to_end_of_line);
        self.skipped_limit = 0;
        self.wrote_text = false;
        self.open = None;
        let mut x = 0;
        while x < limit {
            let st = store.styles.get(cells[x].style);
            if *st != self.prev {
                self.close_multicell(out);
                out.push_str("\x1b[");
                out.push_str(&st.as_sgr(&self.prev));
                out.push('m');
                self.prev = *st;
            }
            let mut skip = self.cell(cells, x, store, neighbours, skip_lower_rows, out);
            x += 1;
            while skip > 0 && x < limit && cells[x].single_char() == Some(' ' as u32) {
                x += 1;
                skip -= 1;
            }
        }
        if continues_previous && !self.wrote_text {
            // Le curseur du terminal qui relit est encore au bout de la
            // ligne d'avant : une espace dans la première cellule vide le
            // fait passer sur celle-ci.
            let has_blank =
                cells.len() < columns || cells.iter().any(|c| !c.has_text() && !c.is_multicell());
            if has_blank {
                self.close_multicell(out);
                out.push(' ');
            }
        }
        self.close_multicell(out);
        self.previous_line_continued = continued;
        self.skipped_to_end_of_line = continued && self.skipped_limit == columns;
    }
}
