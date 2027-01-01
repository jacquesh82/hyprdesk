// Portage de kitty/line-buf.c — Copyright (C) 2016 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Grille visible d'un écran (principale ou alternative).
//!
//! Les lignes sont rangées une fois pour toutes ; `line_map` donne la
//! ligne physique de chaque ligne affichée, si bien que faire défiler une
//! zone ne déplace que des index, comme dans kitty.

use crate::ansi::{AnsiWriter, Neighbour};
use crate::cell::{Cell, CellStyle, LineAttrs};
use crate::line::{self, Line};
use crate::store::Store;

#[derive(Debug, Clone)]
pub struct LineBuf {
    xnum: usize,
    ynum: usize,
    cells: Vec<Cell>,
    line_map: Vec<usize>,
    /// Attributs par ligne affichée (déplacés avec `line_map`).
    attrs: Vec<LineAttrs>,
}

impl LineBuf {
    pub fn new(ynum: usize, xnum: usize) -> Self {
        LineBuf {
            xnum,
            ynum,
            cells: vec![Cell::default(); xnum * ynum],
            line_map: (0..ynum).collect(),
            attrs: vec![LineAttrs::default(); ynum],
        }
    }

    pub fn xnum(&self) -> usize {
        self.xnum
    }

    pub fn ynum(&self) -> usize {
        self.ynum
    }

    fn range(&self, y: usize) -> std::ops::Range<usize> {
        let start = self.line_map[y] * self.xnum;
        start..start + self.xnum
    }

    /// Cellules de la ligne affichée `y`.
    pub fn line(&self, y: usize) -> &[Cell] {
        &self.cells[self.range(y)]
    }

    pub fn line_mut(&mut self, y: usize) -> &mut [Cell] {
        let r = self.range(y);
        &mut self.cells[r]
    }

    /// Toutes les cellules, dans l'ordre de rangement.
    pub(crate) fn cells_mut(&mut self) -> &mut [Cell] {
        &mut self.cells
    }

    pub fn attrs(&self, y: usize) -> LineAttrs {
        self.attrs[y]
    }

    pub fn attrs_mut(&mut self, y: usize) -> &mut LineAttrs {
        &mut self.attrs[y]
    }

    /// Copie de la ligne `y`.
    pub fn create_line_copy(&self, y: usize) -> Line {
        Line {
            cells: self.line(y).to_vec(),
            attrs: self.attrs[y],
        }
    }

    /// Copie la ligne `y` dans `dest` (de même largeur).
    pub fn copy_line_to(&self, y: usize, dest: &mut Line) {
        dest.cells.clear();
        dest.cells.extend_from_slice(self.line(y));
        dest.attrs = self.attrs[y];
    }

    /// Remplace la ligne `y` par `src` (tronquée ou complétée de vide).
    pub fn set_line(&mut self, y: usize, src: &[Cell], attrs: LineAttrs) {
        let n = src.len().min(self.xnum);
        let dest = self.line_mut(y);
        dest[..n].copy_from_slice(&src[..n]);
        dest[n..].fill(Cell::default());
        self.attrs[y] = attrs;
    }

    /// Vide toute la grille.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::default());
        for (i, m) in self.line_map.iter_mut().enumerate() {
            *m = i;
        }
        self.attrs.fill(LineAttrs::default());
    }

    /// Vide la ligne `y` (et ses attributs si `clear_attrs`).
    pub fn clear_line(&mut self, y: usize, clear_attrs: bool) {
        self.line_mut(y).fill(Cell::default());
        if clear_attrs {
            self.attrs[y] = LineAttrs::default();
        }
    }

    /// Remplit la ligne `y` de cellules vides du style `style`.
    pub fn fill_line(&mut self, y: usize, style: u32) {
        self.line_mut(y).fill(Cell::blank(style));
        self.attrs[y] = LineAttrs::default();
    }

    /// Fait monter d'une ligne la zone `top..=bottom` : la ligne du haut
    /// passe en bas (à vider par l'appelant).
    pub fn index(&mut self, top: usize, bottom: usize) {
        if top >= self.ynum.saturating_sub(1) || bottom >= self.ynum || bottom <= top {
            return;
        }
        self.line_map[top..=bottom].rotate_left(1);
        self.attrs[top..=bottom].rotate_left(1);
    }

    /// Fait descendre d'une ligne la zone `top..=bottom` : la ligne du bas
    /// passe en haut.
    pub fn reverse_index(&mut self, top: usize, bottom: usize) {
        if top >= self.ynum.saturating_sub(1) || bottom >= self.ynum || bottom <= top {
            return;
        }
        self.line_map[top..=bottom].rotate_right(1);
        self.attrs[top..=bottom].rotate_right(1);
    }

    /// Insère `num` lignes vides en `y`, dans la zone qui finit en `bottom`.
    pub fn insert_lines(&mut self, num: usize, y: usize, bottom: usize) {
        if y >= self.ynum || y > bottom || bottom >= self.ynum {
            return;
        }
        let ylimit = bottom + 1;
        let num = num.min(ylimit - y);
        if num == 0 {
            return;
        }
        self.line_map[y..ylimit].rotate_right(num);
        self.attrs[y..ylimit].rotate_right(num);
        for i in y..y + num {
            self.clear_line(i, true);
        }
    }

    /// Supprime `num` lignes en `y`, dans la zone qui finit en `bottom` ;
    /// des lignes vides entrent par le bas de la zone.
    pub fn delete_lines(&mut self, num: usize, y: usize, bottom: usize) {
        if y >= self.ynum || y > bottom || bottom >= self.ynum {
            return;
        }
        let ylimit = bottom + 1;
        let num = num.min(ylimit - y);
        if num == 0 {
            return;
        }
        self.line_map[y..ylimit].rotate_left(num);
        self.attrs[y..ylimit].rotate_left(num);
        for i in ylimit - num..ylimit {
            self.clear_line(i, true);
        }
    }

    /// La ligne `y` continue la précédente (renvoi à la ligne).
    pub fn is_continued(&self, y: usize) -> bool {
        y > 0
            && y <= self.ynum
            && self
                .line(y - 1)
                .last()
                .is_some_and(Cell::next_char_was_wrapped)
    }

    /// Marque la ligne `y` comme suite de la précédente (`y` jusqu'à `ynum`
    /// : la dernière ligne continue alors hors de la grille).
    pub fn set_continued(&mut self, y: usize, v: bool) {
        if y > 0
            && y <= self.ynum
            && let Some(c) = self.line_mut(y - 1).last_mut()
        {
            c.set_next_char_was_wrapped(v);
        }
    }

    /// Copie les dernières lignes de `old` (redimensionnement sans
    /// réagencement).
    pub fn copy_old(&mut self, old: &LineBuf) {
        let n = self.ynum.min(old.ynum);
        for i in 0..n {
            let (s, o) = (self.ynum - 1 - i, old.ynum - 1 - i);
            let attrs = old.attrs[o];
            self.set_line(s, old.line(o), attrs);
        }
    }

    /// Change le style de chaque cellule (`set_attribute` de kitty).
    pub fn map_styles(&mut self, store: &mut Store, f: impl Fn(&mut CellStyle)) {
        for c in &mut self.cells {
            let mut st = *store.styles.get(c.style);
            f(&mut st);
            c.style = store.styles.intern(&st);
        }
    }

    /// Texte de la ligne `y` (sans les cellules vides de la fin).
    pub fn line_as_string(&self, y: usize, store: &Store) -> String {
        line::line_as_string(self.line(y), &store.text)
    }

    /// Les lignes avec leurs SGR, une chaîne par ligne, `\n` à la fin de
    /// celles qui ne continuent pas sur la suivante.
    pub fn as_ansi(&self, store: &Store, mut out: impl FnMut(String)) {
        let mut w = AnsiWriter::default();
        for y in 0..self.ynum {
            let mut s = String::new();
            let neighbours = |dy: i64| match usize::try_from(y as i64 + dy) {
                Ok(y) if y < self.ynum => Neighbour::Row(self.line(y).into()),
                _ => Neighbour::Absent,
            };
            w.line(self.line(y), self.xnum, store, &neighbours, true, &mut s);
            if !self.line(y).last().is_some_and(Cell::next_char_was_wrapped) {
                s.push('\n');
            }
            out(s);
        }
    }

    /// Les cellules de toutes les lignes, dans l'ordre d'affichage.
    pub fn iter_lines(&self) -> impl Iterator<Item = &[Cell]> {
        (0..self.ynum).map(|y| self.line(y))
    }
}

#[cfg(test)]
mod tests {
    // Traduit de test_linebuf (kitty_tests/datatypes.py).
    use super::*;
    use crate::line::set_text;

    fn filled_cursor(store: &mut Store) -> u32 {
        let mut c = CellStyle::default();
        let a = &mut c.attrs;
        a.set_bold(true);
        a.set_italic(true);
        a.set_reverse(true);
        a.set_strike(true);
        a.set_dim(true);
        c.fg = 0x101;
        c.bg = 0x201;
        c.decoration_fg = 0x301;
        store.styles.intern(&c)
    }

    fn filled_line_buf(ynum: usize, xnum: usize, style: u32) -> LineBuf {
        let mut lb = LineBuf::new(ynum, xnum);
        for i in 0..ynum {
            set_text(lb.line_mut(i), 0, &i.to_string().repeat(xnum), style);
        }
        lb
    }

    #[test]
    fn copy_old_clear_attributes_continued() {
        let mut store = Store::default();
        let fc = filled_cursor(&mut store);
        let mut old = filled_line_buf(2, 3, fc);
        let mut new = LineBuf::new(1, 3);
        new.copy_old(&old);
        assert_eq!(new.line(0), old.line(1));
        new.clear();
        assert_eq!(new.line_as_string(0, &store), "");
        old.map_styles(&mut store, |s| s.attrs.set_reverse(false));
        for y in 0..old.ynum() {
            for c in old.line(y) {
                let st = store.styles.get(c.style);
                assert!(!st.attrs.reverse() && st.attrs.bold());
            }
        }
        assert!(!old.is_continued(0));
        old.set_continued(1, true);
        assert!(old.is_continued(1));
        assert!(!old.is_continued(0));
    }

    #[test]
    fn index_and_reverse_index() {
        let mut store = Store::default();
        let fc = filled_cursor(&mut store);
        let lb2 = filled_line_buf(5, 5, fc);
        let mut lb = lb2.clone();
        lb.index(0, 4);
        for i in 0..4 {
            assert_eq!(lb.line(i), lb2.line(i + 1));
        }
        assert_eq!(lb.line(4), lb2.line(0));
        let mut lb = filled_line_buf(5, 5, fc);
        lb.index(1, 3);
        let order = [0, 2, 3, 1, 4];
        for (i, &o) in order.iter().enumerate() {
            assert_eq!(lb.line(i), lb2.line(o));
        }
        assert_eq!(lb.create_line_copy(1).cells, lb2.line(2));
        let mut l2 = lb.create_line_copy(2);
        lb.copy_line_to(1, &mut l2);
        assert_eq!(l2.cells, lb2.line(2));
        lb.clear_line(0, true);
        assert_eq!(lb.line(0), LineBuf::new(1, 5).line(0));
        let mut lb = filled_line_buf(5, 5, fc);
        lb.reverse_index(0, 4);
        assert_eq!(lb.line(0), lb2.line(4));
        for i in 1..5 {
            assert_eq!(lb.line(i), lb2.line(i - 1));
        }
    }

    #[test]
    fn insert_and_delete_lines() {
        let mut store = Store::default();
        let fc = filled_cursor(&mut store);
        let clb = filled_line_buf(5, 5, fc);
        let blank = LineBuf::new(1, 5);
        let blank = blank.line(0);
        let check = |lb: &LineBuf, want: [Option<usize>; 5]| {
            for (i, w) in want.iter().enumerate() {
                match w {
                    Some(o) => assert_eq!(lb.line(i), clb.line(*o), "ligne {i}"),
                    None => assert_eq!(lb.line(i), blank, "ligne {i}"),
                }
            }
        };
        let mut lb = clb.clone();
        lb.insert_lines(2, 1, 4);
        check(&lb, [Some(0), None, None, Some(1), Some(2)]);
        let mut lb = clb.clone();
        lb.insert_lines(10, 0, 4);
        check(&lb, [None; 5]);
        let mut lb = clb.clone();
        lb.insert_lines(10, 1, 4);
        check(&lb, [Some(0), None, None, None, None]);
        let mut lb = clb.clone();
        lb.insert_lines(1, 1, 3);
        check(&lb, [Some(0), None, Some(1), Some(2), Some(4)]);

        let mut lb = clb.clone();
        lb.delete_lines(2, 1, 4);
        check(&lb, [Some(0), Some(3), Some(4), None, None]);
        let mut lb = clb.clone();
        lb.delete_lines(10, 0, 4);
        check(&lb, [None; 5]);
        let mut lb = clb.clone();
        lb.delete_lines(10, 1, 4);
        check(&lb, [Some(0), None, None, None, None]);
        let mut lb = clb.clone();
        lb.delete_lines(1, 1, 3);
        check(&lb, [Some(0), Some(2), Some(3), None, Some(4)]);
    }

    #[test]
    fn combining_then_clear_and_full_clear() {
        let mut store = Store::default();
        let fc = filled_cursor(&mut store);
        let mut lb = filled_line_buf(5, 5, fc);
        line::add_combining_char(lb.line_mut(0), 1, 0x300, &mut store.text);
        line::clear_text(lb.line_mut(0), 1, 2, 0);
        assert_eq!(lb.line_as_string(0, &store), "0  00");
        assert_eq!(lb.line(0)[1].style, lb.line(0)[0].style);
        let mut lb = filled_line_buf(10, 10, fc);
        lb.clear();
        let lb2 = LineBuf::new(10, 10);
        for i in 0..10 {
            assert_eq!(lb.line(i), lb2.line(i));
        }
    }

    #[test]
    fn ansi() {
        // test_ansi_repr
        let store = Store::default();
        let mut lb = filled_line_buf(5, 5, 0);
        let mut a = Vec::new();
        lb.as_ansi(&store, |s| a.push(s));
        let want: Vec<String> = (0..5)
            .map(|i| format!("{}\n", lb.line_as_string(i, &store)))
            .collect();
        assert_eq!(a, want);
        for i in 1..=5 {
            lb.set_continued(i, true);
        }
        let mut a = Vec::new();
        lb.as_ansi(&store, |s| a.push(s));
        let want: Vec<String> = (0..5).map(|i| lb.line_as_string(i, &store)).collect();
        assert_eq!(a, want);
    }
}
