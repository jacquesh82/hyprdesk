// Portage du redimensionnement de kitty (screen_resize, rewrap.h) —
// Copyright (C) 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.
// Réécrit d'après les tests de kitty (test_resize, test_cursor_after_resize,
// test_scrollback_fill_after_resize, test_rewrap_*).

//! Réagencement des lignes à une nouvelle largeur.
//!
//! Les rangées (historique puis écran) sont recousues en lignes logiques
//! d'après leurs renvois à la ligne, puis recoupées : un caractère large ne
//! se coupe jamais, la rangée qu'il quitte se termine par du vide. Une
//! rangée qui contient des cellules de l'historique y reste.

use crate::cell::{Cell, LineAttrs};

/// Une rangée à réagencer.
pub(crate) struct Row {
    pub cells: Vec<Cell>,
    pub attrs: LineAttrs,
    pub from_history: bool,
}

/// Position suivie à travers le réagencement (curseur, curseur sauvegardé).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tracked {
    /// Rangée d'origine (index dans les rangées passées à [`rewrap`]).
    pub row: usize,
    pub x: usize,
}

/// Rangée réagencée et position des points suivis.
pub(crate) struct Rewrapped {
    pub rows: Vec<Row>,
    /// Pour chaque point suivi : (rangée, colonne) dans `rows`.
    pub tracked: Vec<(usize, usize)>,
}

fn is_wrapped(row: &Row) -> bool {
    row.cells.last().is_some_and(Cell::next_char_was_wrapped)
}

/// Nombre de cellules d'un caractère (1 hors multicell).
fn span_at(cells: &[Cell], i: usize) -> usize {
    let c = &cells[i];
    if !c.is_multicell() || c.x != 0 {
        return 1;
    }
    let span = (c.width as usize * c.scale.max(1) as usize).max(1);
    let mut n = 1;
    while n < span
        && i + n < cells.len()
        && cells[i + n].is_multicell()
        && cells[i + n].x as usize == n
    {
        n += 1;
    }
    n
}

struct Builder {
    columns: usize,
    rows: Vec<Row>,
    cur: Vec<Cell>,
    cur_history: bool,
    cur_attrs: LineAttrs,
}

impl Builder {
    fn finish_row(&mut self, wrapped: bool) {
        let mut cells = std::mem::take(&mut self.cur);
        cells.resize(self.columns, Cell::default());
        if let Some(last) = cells.last_mut() {
            last.set_next_char_was_wrapped(wrapped);
        }
        self.rows.push(Row {
            cells,
            attrs: self.cur_attrs,
            from_history: self.cur_history,
        });
        self.cur_history = false;
        self.cur_attrs = LineAttrs::default();
    }

    /// Position (rangée, colonne) de la prochaine cellule.
    fn here(&self) -> (usize, usize) {
        (self.rows.len(), self.cur.len())
    }
}

/// Réagence `rows` (de largeur quelconque) à `columns` colonnes.
pub(crate) fn rewrap(rows: Vec<Row>, columns: usize, tracked: &[Tracked]) -> Rewrapped {
    let mut b = Builder {
        columns,
        rows: Vec::new(),
        cur: Vec::new(),
        cur_history: false,
        cur_attrs: LineAttrs::default(),
    };
    let mut out = vec![(0, 0); tracked.len()];
    let mut i = 0;
    while i < rows.len() {
        // Une ligne logique : rangées jusqu'à la première qui ne continue pas.
        let start = i;
        while i + 1 < rows.len() && is_wrapped(&rows[i]) {
            i += 1;
        }
        let end = i;
        i += 1;
        b.cur_attrs = rows[start].attrs;
        for (r, row) in rows.iter().enumerate().take(end + 1).skip(start) {
            // Les cellules vides au bout d'une rangée continuée ne sont que
            // du remplissage (caractère large renvoyé à la ligne).
            let limit = crate::line::xlimit(&row.cells);
            if row.from_history {
                b.cur_history = true;
            }
            let mut x = 0;
            while x < limit {
                let n = span_at(&row.cells, x);
                if n > columns {
                    // Plus large que l'écran : abandonné, comme au dessin.
                    for (t, tr) in tracked.iter().enumerate() {
                        if tr.row == r && (x..x + n).contains(&tr.x) {
                            out[t] = b.here();
                        }
                    }
                    x += n;
                    continue;
                }
                if b.cur.len() + n > columns && !b.cur.is_empty() {
                    b.finish_row(true);
                    if row.from_history {
                        b.cur_history = true;
                    }
                }
                let first = b.cur.len();
                b.cur_attrs.has_image_placeholders |= row.attrs.has_image_placeholders;
                for k in 0..n {
                    let mut c = row.cells[x + k];
                    c.set_next_char_was_wrapped(false);
                    b.cur.push(c);
                }
                for (t, tr) in tracked.iter().enumerate() {
                    if tr.row == r && (x..x + n).contains(&tr.x) {
                        out[t] = (b.rows.len(), first + tr.x - x);
                    }
                }
                x += n;
            }
            // Points suivis au-delà du texte de la rangée.
            for (t, tr) in tracked.iter().enumerate() {
                if tr.row == r && tr.x >= limit {
                    let (row_i, col) = b.here();
                    out[t] = (row_i, (col + tr.x - limit).min(columns));
                }
            }
        }
        b.finish_row(false);
    }
    Rewrapped {
        rows: b.rows,
        tracked: out,
    }
}
