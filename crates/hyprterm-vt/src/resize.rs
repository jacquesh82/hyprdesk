// Portage du redimensionnement de kitty (screen_resize, kitty/resize.c) —
// Copyright (C) 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.
// Réécrit d'après les tests de kitty (test_resize, test_cursor_after_resize,
// test_scrollback_fill_after_resize, test_rewrap_*, test_multicell).

//! Réagencement des lignes à une nouvelle largeur.
//!
//! Les rangées (historique puis écran) sont recousues en lignes logiques
//! d'après leurs renvois à la ligne, puis recoupées : un caractère large ne
//! se coupe jamais, la rangée qu'il quitte se termine par du vide. Un
//! caractère de plusieurs lignes se déplace d'un bloc, et le texte qui suit
//! contourne ses lignes basses. Une rangée commencée avec des cellules de
//! l'historique y reste.

use crate::cell::{Cell, LineAttrs, PromptKind};
use crate::multicell::{char_columns, continues_vertically};
use std::collections::VecDeque;
use std::ops::Range;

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

/// Nombre de rangées, au plus `max`, qui continuent le caractère des colonnes
/// `columns` de la rangée `r`, au-dessus ou au-dessous d'elle. Un caractère
/// peut être incomplet : on ne compte que les rangées présentes.
fn rows_continuing(
    rows: &[Row],
    r: usize,
    columns: &Range<usize>,
    below: bool,
    max: usize,
) -> usize {
    let c = rows[r].cells[columns.start];
    (1..=max)
        .take_while(|&n| {
            let (other, y) = if below {
                (rows.get(r + n), c.y as usize + n)
            } else {
                let Some(y) = (c.y as usize).checked_sub(n) else {
                    return false;
                };
                (r.checked_sub(n).and_then(|r| rows.get(r)), y)
            };
            other.is_some_and(|o| {
                o.cells
                    .get(columns.start)
                    .is_some_and(|o| continues_vertically(o, &c, y))
                    && char_columns(&o.cells, columns.start) == *columns
            })
        })
        .count()
}

/// Rangées d'arrivée.
struct Dest {
    columns: usize,
    rows: Vec<Row>,
    /// Colonne de la prochaine cellule, dans la dernière rangée.
    x: usize,
    /// Rangées à venir, qui portent déjà les lignes basses des caractères de
    /// plusieurs lignes.
    below: VecDeque<Vec<Cell>>,
}

impl Dest {
    fn next_row(&mut self, continued: bool, attrs: LineAttrs, from_history: bool) {
        if let Some(c) = self.rows.last_mut().and_then(|r| r.cells.last_mut()) {
            c.set_next_char_was_wrapped(continued);
        }
        self.x = 0;
        let cells = self
            .below
            .pop_front()
            .unwrap_or_else(|| vec![Cell::default(); self.columns]);
        self.rows.push(Row {
            cells,
            attrs,
            from_history,
        });
    }

    fn cells(&mut self) -> &mut [Cell] {
        let last = self.rows.len() - 1;
        &mut self.rows[last].cells
    }

    /// Position (rangée, colonne) de la prochaine cellule.
    fn here(&self) -> (usize, usize) {
        (self.rows.len() - 1, self.x)
    }

    /// Avance à `n` cellules libres dans la rangée, s'il y en a.
    fn find_space(&mut self, n: usize) -> bool {
        while self.x + n <= self.columns {
            let x = self.x;
            let cells = self.cells();
            let Some(busy) = (x..x + n).find(|&x| cells[x].is_multicell()) else {
                return true;
            };
            self.x = char_columns(cells, busy).end;
        }
        false
    }
}

/// Réagence `rows` (de largeur quelconque) à `columns` colonnes.
pub(crate) fn rewrap(rows: Vec<Row>, columns: usize, tracked: &[Tracked]) -> Rewrapped {
    let mut dest = Dest {
        columns,
        rows: Vec::with_capacity(rows.len()),
        x: 0,
        below: VecDeque::new(),
    };
    let mut out = vec![(0, 0); tracked.len()];
    let place = |out: &mut Vec<(usize, usize)>, r: usize, xs: Range<usize>, to: (usize, usize)| {
        for (o, t) in out.iter_mut().zip(tracked) {
            if t.row == r && xs.contains(&t.x) {
                *o = (to.0, (to.1 + t.x - xs.start).min(columns));
            }
        }
    };
    for r in 0..rows.len() {
        let row = &rows[r];
        let mut attrs = row.attrs;
        if r == 0 || !is_wrapped(&rows[r - 1]) {
            dest.next_row(false, attrs, row.from_history);
        } else if let Some(d) = dest.rows.last_mut() {
            d.attrs.has_image_placeholders |= attrs.has_image_placeholders;
        }
        // Le début d'invite reste sur la première rangée.
        attrs.prompt_kind = PromptKind::default();
        // Les cellules vides au bout d'une rangée continuée ne sont que du
        // remplissage (caractère large renvoyé à la ligne).
        let limit = crate::line::xlimit(&row.cells);
        // Après le texte, un point suivi garde sa distance à la dernière
        // cellule copiée.
        let mut after = None;
        let mut x = 0;
        while x < limit {
            let c = row.cells[x];
            let span = char_columns(&row.cells, x);
            let n = span.end - x;
            let cells = x..span.end;
            x = span.end;
            if n > columns {
                // Plus large que l'écran : abandonné, comme au dessin.
                let to = dest.here();
                for k in cells {
                    place(&mut out, r, k..k + 1, to);
                }
                continue;
            }
            let mut height = 1;
            if c.is_multicell() && c.scale > 1 {
                if c.y > 0 && rows_continuing(&rows, r, &span, false, 1) > 0 {
                    // Copié avec la rangée du dessus.
                    continue;
                }
                let max = (c.scale - 1).saturating_sub(c.y) as usize;
                height += rows_continuing(&rows, r, &span, true, max);
            }
            while !dest.find_space(n) {
                dest.next_row(true, attrs, row.from_history);
            }
            let (to_row, to_x) = dest.here();
            for k in 0..height {
                let src = &rows[r + k].cells[cells.clone()];
                let target = if k == 0 {
                    dest.cells()
                } else {
                    if dest.below.len() < k {
                        dest.below.push_back(vec![Cell::default(); columns]);
                    }
                    &mut dest.below[k - 1][..]
                };
                let target = &mut target[to_x..to_x + n];
                target.copy_from_slice(src);
                for c in target {
                    c.set_next_char_was_wrapped(false);
                }
                place(&mut out, r + k, cells.clone(), (to_row + k, to_x));
            }
            dest.x += n;
            after = Some((cells.start, (to_row, to_x)));
        }
        let (from, to) = after.unwrap_or_else(|| {
            // Rien de copié : après les cellules déjà prises de la rangée.
            let start = dest.x;
            let cells = dest.cells();
            let mut x = start;
            while x < columns && cells[x].is_multicell() {
                x = char_columns(cells, x).end;
            }
            (limit, (dest.rows.len() - 1, x))
        });
        for (o, t) in out.iter_mut().zip(tracked) {
            if t.row == r && t.x >= limit {
                *o = (to.0, (to.1 + t.x - from).min(columns));
            }
        }
    }
    // Lignes basses des derniers caractères.
    while !dest.below.is_empty() {
        dest.next_row(false, LineAttrs::default(), false);
    }
    if let Some(c) = dest.rows.last_mut().and_then(|r| r.cells.last_mut()) {
        c.set_next_char_was_wrapped(false);
    }
    Rewrapped {
        rows: dest.rows,
        tracked: out,
    }
}
