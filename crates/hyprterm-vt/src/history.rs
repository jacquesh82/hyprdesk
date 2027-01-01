// Portage de kitty/history.c — Copyright (C) 2016 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Historique de défilement : anneau de lignes sorties par le haut de
//! l'écran. La ligne 0 est la plus récente.
//!
//! Chaque ligne n'est gardée que jusqu'à sa dernière cellule non vide (fond
//! coloré compris) ; une ligne renvoyée à la ligne reste entière, son
//! dernier caractère portant le renvoi.
//!
//! Une ligne ordinaire (un point de code par cellule, ni caractère large ni
//! texte agrandi) est rangée compactée : son texte en UTF-8 et ses suites de
//! même style, au lieu de vingt octets par cellule. Dix mille lignes de cent
//! caractères tiennent dans 1,5 Mo au lieu de 20. Les autres gardent leurs
//! cellules.

use crate::ansi::{AnsiWriter, Neighbour};
use crate::cell::{Cell, LineAttrs};
use crate::line;
use crate::store::Store;
use std::borrow::Cow;

/// Une ligne rangée.
#[derive(Debug, Clone)]
enum Row {
    /// Suites de même style, puis texte : voir [`pack`].
    Packed(Box<[u8]>),
    Full(Box<[Cell]>),
}

/// En-tête d'une ligne compactée : nombre de suites (16 bits), puis renvoi à
/// la ligne (un octet).
const HEADER: usize = 3;
/// Une suite : longueur (16 bits), lien (16 bits), style (32 bits).
const RUN: usize = 8;

/// Compacte `cells` dans `out` ; `false` si une cellule porte autre chose
/// qu'un point de code, un style et un lien.
fn pack(cells: &[Cell], out: &mut Vec<u8>) -> bool {
    out.clear();
    if cells.is_empty() {
        return true;
    }
    if cells.len() > usize::from(u16::MAX) {
        return false;
    }
    let wrapped = cells.last().is_some_and(Cell::next_char_was_wrapped);
    out.extend_from_slice(&[0, 0, u8::from(wrapped)]);
    let mut runs = 0u16;
    for run in cells.chunk_by(|a, b| (a.style, a.hyperlink) == (b.style, b.hyperlink)) {
        out.extend_from_slice(&(run.len() as u16).to_le_bytes());
        out.extend_from_slice(&run[0].hyperlink.to_le_bytes());
        out.extend_from_slice(&run[0].style.to_le_bytes());
        runs += 1;
    }
    out[..2].copy_from_slice(&runs.to_le_bytes());
    // Le renvoi ne se garde qu'à la fin.
    let (last, body) = cells.split_last().expect("ligne non vide");
    if !last.is_plain()
        || !body
            .iter()
            .all(|c| c.is_plain() && !c.next_char_was_wrapped())
    {
        return false;
    }
    if cells.iter().all(|c| c.raw_text() < 0x80) {
        out.extend(cells.iter().map(|c| c.raw_text() as u8));
        return true;
    }
    for c in cells {
        let Some(ch) = c.single_char().and_then(char::from_u32) else {
            return false;
        };
        out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
    }
    true
}

/// Cellule ordinaire (`\0` : vide).
fn plain(ch: char, style: u32, hyperlink: u16, wrapped: bool) -> Cell {
    let mut c = Cell::blank(style);
    c.hyperlink = hyperlink;
    c.set_char(ch as u32);
    c.set_next_char_was_wrapped(wrapped);
    c
}

/// Suites d'une ligne compactée, et son texte.
fn split_runs(row: &[u8]) -> (&[[u8; RUN]], &[u8]) {
    let Some((head, rest)) = row.split_at_checked(HEADER) else {
        return (&[], &[]);
    };
    let runs = usize::from(u16::from_le_bytes([head[0], head[1]]));
    let (runs, text) = rest.split_at(runs * RUN);
    (runs.as_chunks().0, text)
}

fn run_len(run: &[u8; RUN]) -> usize {
    usize::from(u16::from_le_bytes([run[0], run[1]]))
}

/// L'inverse de [`pack`].
fn unpack(row: &[u8]) -> Vec<Cell> {
    let (runs, text) = split_runs(row);
    let text = std::str::from_utf8(text).expect("texte d'une ligne de l'historique");
    let mut chars = text.chars();
    let mut cells = Vec::with_capacity(runs.iter().map(run_len).sum());
    for run in runs {
        let hyperlink = u16::from_le_bytes([run[2], run[3]]);
        let style = u32::from_le_bytes([run[4], run[5], run[6], run[7]]);
        cells.extend(
            chars
                .by_ref()
                .take(run_len(run))
                .map(|ch| plain(ch, style, hyperlink, false)),
        );
    }
    if row.get(2) == Some(&1)
        && let Some(last) = cells.last_mut()
    {
        last.set_next_char_was_wrapped(true);
    }
    cells
}

impl Default for Row {
    fn default() -> Self {
        Row::Packed(Box::default())
    }
}

impl Row {
    fn cells(&self) -> Cow<'_, [Cell]> {
        match self {
            Row::Packed(p) => Cow::Owned(unpack(p)),
            Row::Full(c) => Cow::Borrowed(c),
        }
    }

    fn len(&self) -> usize {
        match self {
            Row::Packed(p) => split_runs(p).0.iter().map(run_len).sum(),
            Row::Full(c) => c.len(),
        }
    }

    fn wraps(&self) -> bool {
        match self {
            Row::Packed(p) => p.get(2) == Some(&1),
            Row::Full(c) => c.last().is_some_and(Cell::next_char_was_wrapped),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HistoryBuf {
    xnum: usize,
    /// Capacité en lignes.
    ynum: usize,
    count: usize,
    /// Emplacement de la plus ancienne ligne.
    start: usize,
    rows: Vec<Row>,
    attrs: Vec<LineAttrs>,
    /// Ligne en cours de compactage.
    scratch: Vec<u8>,
}

/// Longueur utile d'une ligne : entière si elle est renvoyée à la ligne,
/// sinon jusqu'à la dernière cellule non vide.
fn used_len(cells: &[Cell]) -> usize {
    if cells.last().is_some_and(Cell::next_char_was_wrapped) {
        return cells.len();
    }
    cells
        .iter()
        .rposition(|c| *c != Cell::default())
        .map_or(0, |p| p + 1)
}

impl HistoryBuf {
    pub fn new(ynum: usize, xnum: usize) -> Self {
        HistoryBuf {
            xnum,
            ynum,
            count: 0,
            start: 0,
            rows: Vec::new(),
            attrs: Vec::new(),
            scratch: Vec::new(),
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

    /// Ajoute une ligne (tronquée à la largeur) ; la plus ancienne sort si
    /// l'historique est plein. Rend `false` sans capacité.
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
        if self.rows.len() <= phys {
            self.rows.resize_with(phys + 1, Row::default);
            self.attrs.resize(phys + 1, LineAttrs::default());
        }
        let cells = &cells[..cells.len().min(self.xnum)];
        let cells = &cells[..used_len(cells)];
        let row = &mut self.rows[phys];
        if !pack(cells, &mut self.scratch) {
            *row = Row::Full(cells.into());
        } else if let Row::Packed(old) = row
            && old.len() == self.scratch.len()
        {
            old.copy_from_slice(&self.scratch);
        } else {
            *row = Row::Packed(self.scratch.as_slice().into());
        }
        self.attrs[phys] = attrs;
        true
    }

    /// Ligne `lnum` (0 : la plus récente), sans ses cellules vides de la
    /// fin : peut être plus courte que [`xnum`](Self::xnum).
    pub fn line(&self, lnum: usize) -> Cow<'_, [Cell]> {
        self.row(lnum).cells()
    }

    fn row(&self, lnum: usize) -> &Row {
        assert!(
            lnum < self.count,
            "ligne {lnum} hors de l'historique ({})",
            self.count
        );
        &self.rows[self.physical(lnum)]
    }

    /// Nombre de cellules de [`line`](Self::line).
    pub fn line_len(&self, lnum: usize) -> usize {
        self.row(lnum).len()
    }

    /// Les lignes qui peuvent porter un texte du cache : les autres n'ont
    /// que des points de code.
    pub(crate) fn full_rows_mut(&mut self) -> impl Iterator<Item = &mut [Cell]> {
        self.rows.iter_mut().filter_map(|r| match r {
            Row::Full(c) => Some(&mut c[..]),
            Row::Packed(_) => None,
        })
    }

    /// Remplace l'index de style de toutes les cellules.
    pub(crate) fn map_styles(&mut self, mut f: impl FnMut(u32) -> u32) {
        for row in &mut self.rows {
            match row {
                Row::Full(cells) => cells.iter_mut().for_each(|c| c.style = f(c.style)),
                Row::Packed(p) => {
                    let Some((head, rest)) = p.split_at_mut_checked(HEADER) else {
                        continue;
                    };
                    let runs = usize::from(u16::from_le_bytes([head[0], head[1]]));
                    for run in rest[..runs * RUN].as_chunks_mut::<RUN>().0 {
                        let style = u32::from_le_bytes([run[4], run[5], run[6], run[7]]);
                        run[4..].copy_from_slice(&f(style).to_le_bytes());
                    }
                }
            }
        }
    }

    /// Cellules de la ligne `lnum`, à modifier sans changer sa longueur.
    pub(crate) fn line_mut(&mut self, lnum: usize) -> &mut [Cell] {
        assert!(lnum < self.count, "ligne {lnum} hors de l'historique");
        let phys = self.physical(lnum);
        let row = &mut self.rows[phys];
        if let Row::Packed(p) = row {
            *row = Row::Full(unpack(p).into());
        }
        match row {
            Row::Full(cells) => cells,
            Row::Packed(_) => unreachable!("ligne décompactée juste au-dessus"),
        }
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
        let row = std::mem::take(&mut self.rows[phys]);
        let out = (row.cells().into_owned(), self.attrs[phys]);
        self.count -= 1;
        Some(out)
    }

    /// La ligne `lnum` se poursuit sur la suivante, plus récente
    /// (`is_continued` de l'historique de kitty).
    pub fn line_wraps(&self, lnum: usize) -> bool {
        lnum < self.count && self.row(lnum).wraps()
    }

    /// La ligne `lnum` continue la ligne plus ancienne qui la précède (même
    /// sens que [`LineBuf::is_continued`](crate::linebuf::LineBuf::is_continued)).
    pub fn is_continued(&self, lnum: usize) -> bool {
        lnum + 1 < self.count && self.line_wraps(lnum + 1)
    }

    /// Vide l'historique.
    pub fn clear(&mut self) {
        self.count = 0;
        self.start = 0;
        self.rows = Vec::new();
        self.attrs = Vec::new();
    }

    pub fn line_as_string(&self, lnum: usize, store: &Store) -> String {
        line::line_as_string(&self.line(lnum), &store.text)
    }

    /// Les lignes avec leurs SGR, de la plus ancienne à la plus récente, `\n`
    /// à la fin de celles qui ne continuent pas sur la suivante.
    pub fn as_ansi(&self, store: &Store, mut out: impl FnMut(String)) {
        let mut w = AnsiWriter::default();
        for lnum in (0..self.count).rev() {
            let cells = self.line(lnum);
            let mut s = String::new();
            // Sous la ligne la plus récente, c'est l'écran.
            let neighbours = |dy: i64| match usize::try_from(lnum as i64 - dy) {
                Ok(l) if l < self.count => Neighbour::Row(self.line(l)),
                Ok(_) => Neighbour::Absent,
                Err(_) => Neighbour::Unknown,
            };
            w.line(&cells, self.xnum, store, &neighbours, true, &mut s);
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
        assert_eq!(*hb.line(0), *lb.line(2));
        assert_eq!(*hb.line(1), *lb.line(1));
        // Ligne courte : gardée sans ses cellules vides.
        let mut short = HistoryBuf::new(2, 5);
        let mut l = crate::line::Line::new(5);
        set_text(&mut l.cells, 0, "ab", 0);
        short.push(&l.cells, l.attrs);
        assert_eq!(*short.line(0), l.cells[..2]);
        assert_eq!(short.line_as_string(0, &store), "ab");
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
        assert_eq!(first.cells.len(), 4);
        assert_eq!(hb.count(), 1);
    }

    #[test]
    fn compact_rows_come_back_identical() {
        let round = |cells: &[Cell], packed: bool| {
            let mut hb = HistoryBuf::new(2, 20);
            hb.push(cells, LineAttrs::default());
            assert_eq!(matches!(hb.rows[0], Row::Packed(_)), packed);
            let used = used_len(cells);
            assert_eq!(*hb.line(0), cells[..used]);
            assert_eq!(hb.line_len(0), used);
            assert_eq!(
                hb.line_wraps(0),
                cells.last().unwrap().next_char_was_wrapped()
            );
            // À modifier sur place, puis reprise : mêmes cellules.
            assert_eq!(*hb.line_mut(0), cells[..used]);
            assert_eq!(hb.pop().unwrap().0, cells[..used]);
        };
        let mut c = vec![Cell::default(); 20];
        round(&c, true);
        // Accents, trou au milieu, styles, lien, fond coloré sans texte.
        for (i, ch) in "é→x\0\u{1F600}z".chars().enumerate() {
            c[i].set_char(ch as u32);
        }
        c[1].style = 7;
        c[2].style = 7;
        c[2].hyperlink = 3;
        c[9].style = u32::MAX;
        round(&c, true);
        c[19].set_next_char_was_wrapped(true);
        round(&c, true);
        // Renvoi ailleurs qu'à la fin, texte du cache, caractère large :
        // cellules gardées.
        let mut odd = c.clone();
        odd[4].set_next_char_was_wrapped(true);
        round(&odd, false);
        let mut odd = c.clone();
        odd[4].set_text_index(12);
        round(&odd, false);
        c[4].set_multicell(true);
        c[4].width = 2;
        round(&c, false);
    }

    #[test]
    fn styles_renumbered() {
        let mut hb = HistoryBuf::new(3, 4);
        let mut row = vec![Cell::blank(5); 4];
        row[3].style = 9;
        hb.push(&row, LineAttrs::default());
        row[0].set_multicell(true);
        hb.push(&row, LineAttrs::default());
        hb.push(&[], LineAttrs::default());
        hb.map_styles(|s| s + 1);
        for lnum in [1, 2] {
            let styles: Vec<u32> = hb.line(lnum).iter().map(|c| c.style).collect();
            assert_eq!(styles, [6, 6, 6, 10]);
        }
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
