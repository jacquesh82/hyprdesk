// Portage de kitty/history.c — Copyright (C) 2016 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Historique de défilement : anneau de lignes sorties par le haut de
//! l'écran. La ligne 0 est la plus récente.
//!
//! La mémoire est prise au fur et à mesure (un historique de 100 000 lignes
//! ne coûte rien tant qu'il est vide), comme les segments de kitty.

use crate::cell::{Cell, CellStyle, LineAttrs};
use crate::line;
use crate::store::Store;

#[derive(Debug, Clone)]
pub struct HistoryBuf {
    xnum: usize,
    /// Capacité en lignes.
    ynum: usize,
    count: usize,
    /// Ligne physique de la plus ancienne ligne.
    start: usize,
    cells: Vec<Cell>,
    attrs: Vec<LineAttrs>,
}

impl HistoryBuf {
    pub fn new(ynum: usize, xnum: usize) -> Self {
        HistoryBuf {
            xnum,
            ynum,
            count: 0,
            start: 0,
            cells: Vec::new(),
            attrs: Vec::new(),
        }
    }

    pub fn xnum(&self) -> usize {
        self.xnum
    }

    /// Capacité en lignes.
    pub fn ynum(&self) -> usize {
        self.ynum
    }

    /// Lignes présentes.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn physical(&self, lnum: usize) -> usize {
        // 0 : la plus récente.
        (self.start + self.count - 1 - lnum) % self.ynum
    }

    fn row(&self, phys: usize) -> std::ops::Range<usize> {
        phys * self.xnum..(phys + 1) * self.xnum
    }

    /// Ajoute une ligne (tronquée ou complétée à la largeur) ; la plus
    /// ancienne sort si l'historique est plein. Rend `false` sans capacité.
    pub fn push(&mut self, cells: &[Cell], attrs: LineAttrs) -> bool {
        if self.ynum == 0 {
            return false;
        }
        let phys = if self.count < self.ynum {
            let p = (self.start + self.count) % self.ynum;
            self.count += 1;
            p
        } else {
            let p = self.start;
            self.start = (self.start + 1) % self.ynum;
            p
        };
        let need = (phys + 1) * self.xnum;
        if self.cells.len() < need {
            self.cells.resize(need, Cell::default());
            self.attrs.resize(phys + 1, LineAttrs::default());
        }
        let r = self.row(phys);
        let n = cells.len().min(self.xnum);
        let dest = &mut self.cells[r];
        dest[..n].copy_from_slice(&cells[..n]);
        dest[n..].fill(Cell::default());
        self.attrs[phys] = attrs;
        true
    }

    /// Ligne `lnum` (0 : la plus récente).
    pub fn line(&self, lnum: usize) -> &[Cell] {
        assert!(
            lnum < self.count,
            "ligne {lnum} hors de l'historique ({})",
            self.count
        );
        &self.cells[self.row(self.physical(lnum))]
    }

    pub fn line_mut(&mut self, lnum: usize) -> &mut [Cell] {
        assert!(
            lnum < self.count,
            "ligne {lnum} hors de l'historique ({})",
            self.count
        );
        let r = self.row(self.physical(lnum));
        &mut self.cells[r]
    }

    pub fn attrs(&self, lnum: usize) -> LineAttrs {
        self.attrs[self.physical(lnum)]
    }

    /// Retire et rend la ligne la plus récente (remontée d'une ligne de
    /// l'historique dans l'écran, `CSI + T`).
    pub fn pop(&mut self) -> Option<(Vec<Cell>, LineAttrs)> {
        if self.count == 0 {
            return None;
        }
        let phys = self.physical(0);
        let out = (self.cells[self.row(phys)].to_vec(), self.attrs[phys]);
        self.count -= 1;
        Some(out)
    }

    /// La ligne `lnum` se poursuit sur la suivante, plus récente
    /// (`is_continued` de l'historique de kitty).
    pub fn line_wraps(&self, lnum: usize) -> bool {
        lnum < self.count
            && self
                .line(lnum)
                .last()
                .is_some_and(Cell::next_char_was_wrapped)
    }

    /// La ligne `lnum` continue la ligne plus ancienne qui la précède (même
    /// sens que [`LineBuf::is_continued`](crate::linebuf::LineBuf::is_continued)).
    pub fn is_continued(&self, lnum: usize) -> bool {
        lnum + 1 < self.count
            && self
                .line(lnum + 1)
                .last()
                .is_some_and(Cell::next_char_was_wrapped)
    }

    /// Vide l'historique.
    pub fn clear(&mut self) {
        self.count = 0;
        self.start = 0;
        self.cells = Vec::new();
        self.attrs = Vec::new();
    }

    pub fn line_as_string(&self, lnum: usize, store: &Store) -> String {
        line::line_as_string(self.line(lnum), &store.text)
    }

    /// Les lignes avec leurs SGR, de la plus ancienne à la plus récente, `\n`
    /// à la fin de celles qui ne continuent pas sur la suivante.
    pub fn as_ansi(&self, store: &Store, mut out: impl FnMut(String)) {
        let mut prev = CellStyle::default();
        for lnum in (0..self.count).rev() {
            let cells = self.line(lnum);
            let mut s = String::new();
            line::line_as_ansi(cells, store, &mut prev, &mut s);
            if !cells.last().is_some_and(Cell::next_char_was_wrapped) {
                s.push('\n');
            }
            out(s);
        }
    }
}

#[cfg(test)]
mod tests {
    // Traduit de test_historybuf et test_ansi_repr (kitty_tests/datatypes.py).
    use super::*;
    use crate::line::set_text;
    use crate::linebuf::LineBuf;

    fn filled_line_buf(ynum: usize, xnum: usize) -> LineBuf {
        let mut lb = LineBuf::new(ynum, xnum);
        for i in 0..ynum {
            set_text(lb.line_mut(i), 0, &i.to_string().repeat(xnum), 0);
        }
        lb
    }

    fn filled_history_buf(ynum: usize, xnum: usize) -> HistoryBuf {
        let lb = filled_line_buf(ynum, xnum);
        let mut hb = HistoryBuf::new(ynum, xnum);
        for i in 0..ynum {
            hb.push(lb.line(i), lb.attrs(i));
        }
        hb
    }

    #[test]
    fn push_and_wrap_around() {
        let store = Store::default();
        let lb = filled_line_buf(5, 5);
        let mut hb = HistoryBuf::new(5, 5);
        hb.push(lb.line(1), lb.attrs(1));
        hb.push(lb.line(2), lb.attrs(2));
        assert_eq!(hb.count(), 2);
        assert_eq!(hb.line(0), lb.line(2));
        assert_eq!(hb.line(1), lb.line(1));
        let mut hb = filled_history_buf(5, 5);
        assert_eq!(hb.line_as_string(0, &store), "44444");
        assert_eq!(hb.line_as_string(4, &store), "00000");
        hb.push(lb.line(2), lb.attrs(2));
        assert_eq!(hb.line_as_string(0, &store), "22222");
        assert_eq!(hb.line_as_string(4, &store), "11111");

        let mut hb = HistoryBuf::new(3000, 5);
        let mut l = lb.create_line_copy(1);
        for i in 0..3000 {
            set_text(&mut l.cells, 0, &format!("{i:<5}"), 0);
            hb.push(&l.cells, l.attrs);
        }
        for i in 0..3000 {
            assert_eq!(
                hb.line_as_string(i, &store).trim_end(),
                (3000 - 1 - i).to_string()
            );
        }
    }

    #[test]
    fn pop_and_continued() {
        let lb = filled_line_buf(3, 4);
        let mut hb = HistoryBuf::new(3, 4);
        let mut first = lb.create_line_copy(0);
        first.cells[3].set_next_char_was_wrapped(true);
        hb.push(&first.cells, first.attrs);
        hb.push(lb.line(1), lb.attrs(1));
        assert!(hb.is_continued(0));
        assert!(!hb.is_continued(1));
        let (cells, _) = hb.pop().unwrap();
        assert_eq!(cells, lb.line(1));
        assert_eq!(hb.count(), 1);
    }

    #[test]
    fn ansi_oldest_first() {
        let store = Store::default();
        let mut hb = filled_history_buf(5, 5);
        let mut a = Vec::new();
        hb.as_ansi(&store, |s| a.push(s));
        let want: Vec<String> = (0..5)
            .rev()
            .map(|i| format!("{}\n", hb.line_as_string(i, &store)))
            .collect();
        assert_eq!(a, want);
        let lb = filled_line_buf(8, 5);
        for i in 0..8 {
            hb.push(lb.line(i), lb.attrs(i));
        }
        let mut a = Vec::new();
        hb.as_ansi(&store, |s| a.push(s));
        let want: Vec<String> = (3..8)
            .map(|i| format!("{}\n", lb.line_as_string(i, &store)))
            .collect();
        assert_eq!(a, want);
    }
}
