// Portage du protocole de taille de texte de kitty (partie multicell de
// kitty/screen.c) — Copyright (C) 2025-2026 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Caractères agrandis (OSC 66) dans l'écran : dessin, effacement, et ce
//! que leur font les défilements et les insertions.
//!
//! Un bloc que coupe une opération est effacé en entier ; celui qui sort par
//! un bord de l'écran ou de l'historique reste, incomplet.

use super::*;
use crate::multicell::{
    MulticellCommand, Part, TextBlock, char_columns, columns_are_complete, continues_horizontally,
    continues_vertically, nuke_in_line, x_limit,
};
use std::borrow::Cow;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Largeur d'un graphème à l'écran (0 pour des marques seules).
fn grapheme_width(g: &str) -> usize {
    // Un trait d'union conditionnel ne se voit pas.
    let shown: String = g.chars().filter(|&c| c != '\u{ad}').collect();
    let mut chars = shown.chars();
    match (chars.next(), chars.next()) {
        // Un drapeau, même s'il lui manque sa seconde lettre.
        (Some('\u{1f1e6}'..='\u{1f1ff}'), _) => 2,
        (Some(c), None) => char_width(c as u32).unwrap_or(0),
        _ => shown.width(),
    }
}

/// Ligne `y` : de la grille, ou de l'historique si elle est négative.
fn row<'a>(lb: &'a LineBuf, history: Option<&'a HistoryBuf>, y: i64) -> Option<Cow<'a, [Cell]>> {
    if y >= 0 {
        let y = y as usize;
        (y < lb.ynum()).then(|| Cow::Borrowed(lb.line(y)))
    } else {
        let lnum = (-y - 1) as usize;
        history.filter(|h| lnum < h.count()).map(|h| h.line(lnum))
    }
}

/// Lignes occupées par le caractère multicell de la cellule (`x`, `y`).
fn char_rows(lb: &LineBuf, history: Option<&HistoryBuf>, x: usize, y: usize) -> Range<i64> {
    let c = lb.line(y)[x];
    let y = y as i64;
    let (mut start, mut end) = (y, y + 1);
    if !c.is_multicell() {
        return start..end;
    }
    let continues = |r: i64, ry: usize| {
        row(lb, history, r)
            .and_then(|cells| cells.get(x).copied())
            .is_some_and(|o| continues_vertically(&o, &c, ry))
    };
    for ry in (0..c.y as usize).rev() {
        if !continues(start - 1, ry) {
            break;
        }
        start -= 1;
    }
    for ry in c.y as usize + 1..c.scale as usize {
        if !continues(end, ry) {
            break;
        }
        end += 1;
    }
    start..end
}

/// Efface le caractère multicell de la cellule (`x`, `y`), avec ses lignes
/// parties dans l'historique.
pub(super) fn nuke_char_at(
    lb: &mut LineBuf,
    mut history: Option<&mut HistoryBuf>,
    x: usize,
    y: usize,
    replace_with_spaces: bool,
) {
    let rows = char_rows(lb, history.as_deref(), x, y);
    let columns = char_columns(lb.line(y), x);
    for r in rows {
        let cells = if r >= 0 {
            lb.line_mut(r as usize)
        } else if let Some(h) = history.as_deref_mut() {
            h.line_mut((-r - 1) as usize)
        } else {
            continue;
        };
        nuke_in_line(cells, columns.clone(), replace_with_spaces);
    }
}

impl Screen {
    // Effacement des blocs {{{

    /// Cellules de la ligne `y`, dans l'historique si elle est négative.
    pub(super) fn range_row(&self, y: i64) -> Option<Cow<'_, [Cell]>> {
        let history = (!self.on_alt).then_some(&self.history);
        row(self.linebuf(), history, y)
    }

    /// Efface (en blanc, ou en espaces) le caractère multicell qui couvre la
    /// colonne `x` de la ligne `y`.
    pub(super) fn nuke_multicell_char_at(&mut self, y: usize, x: usize, replace_with_spaces: bool) {
        if self.on_alt {
            nuke_char_at(&mut self.alt, None, x, y, replace_with_spaces);
        } else {
            let history = Some(&mut self.history);
            nuke_char_at(&mut self.main, history, x, y, replace_with_spaces);
        }
    }

    /// Efface les caractères multicell de la ligne `y` dont une cellule de
    /// `columns` répond à `which`.
    fn nuke_chars_where(
        &mut self,
        y: usize,
        columns: Range<usize>,
        replace_with_spaces: bool,
        which: impl Fn(&Cell) -> bool,
    ) {
        for x in columns.start..columns.end.min(self.columns) {
            let c = &self.linebuf().line(y)[x];
            if c.is_multicell() && which(c) {
                self.nuke_multicell_char_at(y, x, replace_with_spaces);
            }
        }
    }

    /// Efface les caractères multicell qui touchent `[start, end)`.
    pub(super) fn nuke_multicell_chars_in_range(
        &mut self,
        y: usize,
        start: usize,
        end: usize,
        replace_with_spaces: bool,
    ) {
        self.nuke_chars_where(y, start..end, replace_with_spaces, |_| true);
    }

    /// Efface les caractères de plusieurs lignes qui continuent de la ligne
    /// `upper` (négative dans l'historique) à la suivante : une opération va
    /// séparer les deux. À appeler avant de déplacer les lignes.
    fn nuke_multiline_chars_crossing(&mut self, upper: i64) {
        let lower = upper + 1;
        if !self.multiline_chars_used || lower < 0 || lower >= self.lines as i64 {
            return;
        }
        let y = lower as usize;
        for x in 0..self.columns {
            let c = self.linebuf().line(y)[x];
            if c.is_multicell()
                && c.y > 0
                && self
                    .range_row(upper)
                    .and_then(|above| above.get(x).copied())
                    .is_some_and(|a| continues_vertically(&a, &c, c.y as usize - 1))
            {
                self.nuke_multicell_char_at(y, x, false);
            }
        }
    }

    /// Efface les caractères qu'un défilement d'une ligne de la zone
    /// `top..=bottom` couperait. `history_adjoins_top` : la ligne du haut
    /// passe dans l'historique, ou en revient.
    pub(super) fn nuke_multiline_chars_torn(
        &mut self,
        top: usize,
        bottom: usize,
        up: bool,
        history_adjoins_top: bool,
    ) {
        if !self.multiline_chars_used || top >= bottom || bottom >= self.lines {
            return;
        }
        let all = 0..self.columns;
        if up {
            // La ligne du haut s'en va. Le caractère n'est que coupé par le
            // bord de l'écran s'il n'y a rien au-dessus.
            let at_edge = top == 0 && (history_adjoins_top || self.on_alt);
            if !at_edge {
                self.nuke_chars_where(top, all, false, |c| c.scale > 1);
            }
            // Une ligne neuve entre par le bas.
            self.nuke_multiline_chars_crossing(bottom as i64);
        } else {
            if bottom + 1 < self.lines {
                self.nuke_chars_where(bottom, all, false, |c| c.scale > 1);
            }
            if !(top == 0 && history_adjoins_top) {
                self.nuke_multiline_chars_crossing(top as i64 - 1);
            }
        }
    }

    /// Efface les caractères à cheval sur la limite d'un effacement des
    /// lignes `a..b`.
    pub(super) fn nuke_multiline_chars_split_by_erase(&mut self, how: u32, a: usize, b: usize) {
        let all = 0..self.columns;
        if how != 3 {
            self.nuke_chars_where(a, all.clone(), false, |c| c.y > 0);
        }
        if how == 1 {
            self.nuke_chars_where(b - 1, all, false, |c| c.y + 1 < c.scale);
        }
    }

    /// Vide l'historique et les caractères de l'écran principal qui y
    /// commençaient.
    pub(super) fn clear_scrollback(&mut self) {
        self.history.clear();
        self.scrolled_by = 0;
        for x in 0..self.columns {
            let c = &self.main.line(0)[x];
            if c.is_multicell() && c.y > 0 {
                nuke_char_at(&mut self.main, Some(&mut self.history), x, 0, false);
            }
        }
    }

    /// Avant une insertion de `count` lignes au curseur.
    pub(super) fn nuke_multiline_chars_torn_by_insert(&mut self, count: usize, bottom: usize) {
        let y = self.cursor.y;
        self.nuke_multiline_chars_crossing(y as i64 - 1);
        self.nuke_multiline_chars_crossing(bottom as i64);
        // Les lignes poussées hors de la zone ; en bas de l'écran, les
        // caractères sortent en partie, comme par un défilement.
        if bottom + 1 < self.lines && bottom >= y.saturating_add(count) {
            self.nuke_multiline_chars_crossing((bottom - count) as i64);
        }
    }

    /// Avant une suppression de `count` lignes au curseur.
    pub(super) fn nuke_multiline_chars_torn_by_delete(&mut self, count: usize, bottom: usize) {
        let y = self.cursor.y;
        self.nuke_chars_where(y, 0..self.columns, false, |c| c.scale > 1);
        if y.saturating_add(count) <= bottom {
            self.nuke_multiline_chars_crossing((y + count) as i64 - 1);
        }
        self.nuke_multiline_chars_crossing(bottom as i64);
    }

    /// Avant un décalage de la ligne `y` à partir de `at` : les caractères
    /// de plusieurs lignes et celui que coupe `at` s'en vont.
    pub(super) fn nuke_chars_split_by_shift(
        &mut self,
        at: usize,
        y: usize,
        replace_with_spaces: bool,
    ) {
        self.nuke_chars_where(y, at..self.columns, replace_with_spaces, |c| c.scale > 1);
        if at < self.columns {
            self.nuke_chars_where(y, at..at + 1, replace_with_spaces, |c| c.x > 0);
        }
    }

    /// Efface de `columns` les morceaux de caractères qu'un décalage y a
    /// laissés.
    pub(super) fn nuke_incomplete_multicell_chars(
        &mut self,
        y: usize,
        columns: Range<usize>,
        replace_with_spaces: bool,
    ) {
        let cells = self.lb().line_mut(y);
        let mut x = columns.start;
        while x < columns.end {
            let c = cells[x];
            if !c.is_multicell() {
                x += 1;
                continue;
            }
            // Au moins une cellule, pour toujours avancer.
            let end = x + x_limit(&c).saturating_sub(c.x as usize).max(1);
            if c.x > 0 || end > columns.end {
                nuke_in_line(cells, x..end.min(columns.end), replace_with_spaces);
            }
            x = end;
        }
    }

    /// Efface le caractère que coupe le bord droit de la ligne.
    pub(super) fn nuke_char_split_at_right_edge(&mut self, y: usize, replace_with_spaces: bool) {
        let last = self.columns - 1;
        self.nuke_chars_where(y, last..last + 1, replace_with_spaces, |c| {
            (c.x as usize) + 1 < x_limit(c)
        });
    }

    // }}}

    // Place du curseur {{{

    /// Les `count` cellules à partir de `start`, sur la ligne du curseur,
    /// touchent les lignes basses d'un caractère.
    fn has_lower_rows_in_span(&self, start: usize, count: usize) -> bool {
        self.linebuf().line(self.cursor.y)[start..start + count]
            .iter()
            .any(|c| c.is_multicell() && c.y > 0)
    }

    /// Efface les caractères multicell des `count` cellules à partir du
    /// curseur, qui vont être réécrites.
    fn nuke_multicell_chars_at_cursor(&mut self, count: usize) {
        let y = self.cursor.y;
        for x in self.cursor.x..self.cursor.x + count {
            let c = &self.linebuf().line(y)[x];
            if c.is_multicell() {
                let inside = c.x != 0;
                self.nuke_multicell_char_at(y, x, inside);
            }
        }
    }

    /// Un saut de ligne change de ligne : il fait défiler, ou il reste une
    /// ligne sous le curseur.
    fn linefeed_moves_to_new_line(&self) -> bool {
        self.cursor.y == self.margin_bottom || self.cursor.y + 1 < self.lines
    }

    /// Mène le curseur à la première place, là où il est ou plus loin, de
    /// `width` cellules libres des lignes basses d'autres caractères, et y
    /// efface le reste. Rend `false` si l'écran est trop étroit.
    pub(super) fn move_cursor_past_multicell(&mut self, width: usize) -> bool {
        if width > self.columns {
            return false;
        }
        loop {
            while self.cursor.x + width <= self.columns {
                if !self.has_lower_rows_in_span(self.cursor.x, width) {
                    self.nuke_multicell_chars_at_cursor(width);
                    return true;
                }
                self.cursor.x += 1;
            }
            if (self.modes.decawm || self.has_lower_rows_in_span(self.columns - width, width))
                && self.linefeed_moves_to_new_line()
            {
                self.continue_to_next_line();
            } else {
                // Pas de renvoi à la ligne, ou pas de ligne où aller : la
                // place se fait en fin de ligne.
                self.cursor.x = self.columns - width;
                self.nuke_multicell_chars_at_cursor(width);
                return true;
            }
        }
    }

    /// Mène le curseur où `width` cellules tiennent dans la ligne, sans
    /// éviter les autres caractères : pour les parties, dessinées là où le
    /// programme le demande.
    fn move_cursor_to_fit(&mut self, width: usize) {
        if self.cursor.x + width <= self.columns {
            return;
        }
        if self.modes.decawm && self.linefeed_moves_to_new_line() {
            self.continue_to_next_line();
        } else {
            self.cursor.x = self.columns.saturating_sub(width);
        }
    }

    // }}}

    // Marques combinantes et largeur {{{

    /// Ajoute la marque `ch` au caractère de la ligne du curseur qui commence
    /// en `x`, sur toutes ses cellules. Une cellule vide, ou un caractère
    /// dont il manque des colonnes, n'en prend pas.
    pub(super) fn add_combining_char(&mut self, x: usize, ch: u32) {
        let y = self.cursor.y;
        let c = self.linebuf().line(y)[x];
        let columns = char_columns(self.linebuf().line(y), x);
        if !c.has_text()
            || c.is_multicell()
                && (c.y > 0 || !columns_are_complete(self.linebuf().line(y), &columns))
        {
            return;
        }
        let mut lc = Vec::new();
        line::cell_text(&c, &self.store.text, &mut lc);
        if lc.len() >= MAX_NUM_CODEPOINTS_PER_CELL {
            return;
        }
        let base = lc.last().copied();
        lc.push(ch);
        let rows = char_rows(self.linebuf(), None, x, y);
        let idx = self.store.text.get_or_insert(&lc);
        for r in rows.clone() {
            for cell in &mut self.lb().line_mut(r as usize)[columns.clone()] {
                cell.set_text_index(idx);
            }
        }
        let text = || -> String { lc.iter().filter_map(|&c| char::from_u32(c)).collect() };
        if ch == VS16
            && !c.is_multicell()
            && c.single_char().is_some_and(|b| char_width(b) == Some(1))
            && text().width() == 2
        {
            self.widen_cell(x, 2);
        } else if ch == VS15
            && c.is_multicell()
            && c.natural_width()
            && c.width == 2
            && base.is_some_and(|b| char_width(b) == Some(2))
            && text().width() == 1
        {
            self.halve_multicell_width(rows, columns);
        }
    }

    /// VS15 : le caractère passe en présentation texte et perd la moitié de
    /// sa largeur.
    fn halve_multicell_width(&mut self, rows: Range<i64>, columns: Range<usize>) {
        let half = columns.start + columns.len() / 2;
        for r in rows {
            let cells = self.lb().line_mut(r as usize);
            for c in &mut cells[columns.start..half] {
                c.width /= 2;
            }
            for c in &mut cells[half..columns.end] {
                let wrapped = c.next_char_was_wrapped();
                *c = Cell::blank(c.style);
                c.set_next_char_was_wrapped(wrapped);
            }
        }
        if self.cursor.x >= columns.end {
            self.cursor.x -= columns.end - half;
        } else {
            self.cursor.x = self.cursor.x.min(half);
        }
    }

    /// Élargit à `width` cellules le caractère d'une cellule en `x`, sur la
    /// ligne du curseur. S'il n'a plus sa place, il va plus loin, ou il est
    /// perdu si l'écran est trop étroit.
    fn widen_cell(&mut self, x: usize, width: usize) {
        let y = self.cursor.y;
        let mut c = self.linebuf().line(y)[x];
        c.set_next_char_was_wrapped(false);
        c.set_multicell(true);
        c.set_natural_width(true);
        c.width = width as u8;
        c.scale = 1;
        let fits = x + width <= self.columns
            && !self.linebuf().line(y)[x + 1..x + width]
                .iter()
                .any(|c| c.is_multicell() && c.y > 0);
        if fits {
            self.nuke_multicell_chars_in_range(y, x + 1, x + width, false);
            self.write_block_row(y, x, width, c);
            self.cursor.x = self.cursor.x.max(x + width);
            return;
        }
        // Retiré avant de chercher la place, qui peut recouvrir la sienne.
        self.lb().line_mut(y)[x] = Cell::default();
        if width > self.columns {
            return;
        }
        self.cursor.x = x;
        if self.move_cursor_past_multicell(width) {
            let (x, y) = (self.cursor.x, self.cursor.y);
            self.write_block_row(y, x, width, c);
            self.cursor.x += width;
        }
    }

    /// Écrit `width` cellules de suite du caractère `c`, à partir de sa
    /// colonne `c.x`.
    pub(super) fn write_block_row(&mut self, y: usize, x: usize, width: usize, mut c: Cell) {
        for cell in &mut self.lb().line_mut(y)[x..x + width] {
            *cell = c;
            c.x += 1;
        }
    }

    // }}}

    // Commande OSC 66 {{{

    pub(super) fn run_multicell_command(&mut self, payload: &[u8]) {
        let (g, text) = match MulticellCommand::parse(payload) {
            Ok(v) => v,
            Err(e) => return self.report_error(&e),
        };
        // Ni octets invalides, ni caractères de contrôle C0 et C1.
        let text: String = text
            .utf8_chunks()
            .flat_map(|c| c.valid().chars())
            .filter(|c| !c.is_control())
            .collect();
        if text.is_empty() {
            return;
        }
        let Ok(part) = g.part() else { return };
        let mut cell = g.template();
        self.multiline_chars_used |= cell.scale > 1;
        if cell.width > 0 {
            self.draw_multicell(cell, &text, part);
            return;
        }
        // Largeur naturelle : un bloc par graphème.
        cell.set_natural_width(true);
        let mut current = String::new();
        for g in text.graphemes(true) {
            let first = g.chars().next().map_or(Some(0), |c| char_width(c as u32));
            let zero_width = first == Some(0) || g.starts_with('\u{ad}');
            if !(zero_width && !current.is_empty()) {
                self.draw_natural_width(cell, &current);
                current.clear();
            }
            current.push_str(g);
        }
        self.draw_natural_width(cell, &current);
    }

    fn draw_natural_width(&mut self, mut cell: Cell, text: &str) {
        let width = grapheme_width(text).min(crate::multicell::MAX_WIDTH as usize);
        if width > 0 {
            cell.width = width as u8;
            self.draw_multicell(cell, text, None);
        }
    }

    /// Les cellules au curseur sont déjà celles de cette partie du même
    /// caractère.
    fn span_is_same_char(&self, mut cell: Cell, part: &Part) -> bool {
        let (x, y) = (self.cursor.x, self.cursor.y);
        if x + part.columns > self.columns || y + part.rows > self.lines {
            return false;
        }
        (0..part.rows).all(|r| {
            cell.y = (part.y + r) as u8;
            self.linebuf().line(y + r)[x..x + part.columns]
                .iter()
                .enumerate()
                .all(|(i, c)| continues_horizontally(c, &cell, part.x + i))
        })
    }

    /// Dessine le caractère `cell` de texte `text`, ou la partie `part` de
    /// son bloc.
    fn draw_multicell(&mut self, mut cell: Cell, text: &str, part: Option<Part>) {
        let is_part = part.is_some();
        let part = part.unwrap_or(Part {
            x: 0,
            y: 0,
            columns: x_limit(&cell),
            rows: cell.scale as usize,
        });
        let (width, height) = (part.columns, part.rows);
        if width > self.columns || height > self.margin_bottom - self.margin_top + 1 {
            return;
        }
        self.collect_caches();
        let chars: Vec<u32> = text
            .chars()
            .take(MAX_NUM_CODEPOINTS_PER_CELL)
            .map(|c| c as u32)
            .collect();
        match chars[..] {
            [c] => cell.set_char(c),
            _ => cell.set_text_index(self.store.text.get_or_insert(&chars)),
        }
        cell.style = self.cursor_style_idx();
        cell.hyperlink = self.active_hyperlink;

        if is_part {
            self.move_cursor_to_fit(width);
        } else if !self.span_is_same_char(cell, &part) {
            self.move_cursor_past_multicell(width);
        }
        if height > 1 {
            if self.cursor.y <= self.margin_bottom {
                let available = self.margin_bottom - self.cursor.y + 1;
                if height > available {
                    let extra = height - available;
                    Screen::scroll(self, extra as u32);
                    self.cursor.y -= extra;
                }
            } else {
                // Sous la zone de défilement, qui ne peut pas monter : le
                // curseur remonte jusqu'à ce que le bloc tienne.
                let available = self.lines - self.cursor.y;
                self.cursor.y -= height.saturating_sub(available);
            }
        }
        let (cx, cy) = (self.cursor.x, self.cursor.y);
        if self.modes.irm {
            for y in cy..cy + height {
                self.insert_chars_at(cx, width, y, true);
            }
        }
        for r in 0..height {
            let y = cy + r;
            cell.x = part.x as u8;
            cell.y = (part.y + r) as u8;
            for x in cx..cx + width {
                // Les mêmes cellules du même caractère se remplacent sans
                // toucher aux autres.
                let old = self.linebuf().line(y)[x];
                if old.is_multicell() && !continues_horizontally(&old, &cell, cell.x as usize) {
                    self.nuke_multicell_char_at(y, x, old.x > 0 || old.y > 0);
                }
                self.lb().line_mut(y)[x] = cell;
                cell.x += 1;
            }
        }
        self.cursor.x += width;
    }

    // }}}

    /// Ménage des textes et des styles, s'ils ont assez grossi depuis le
    /// dernier. Aucun index ne doit être en main : ils changent.
    pub(super) fn collect_caches(&mut self) {
        if self.store.text.should_gc() {
            // L'écran d'abord : ses textes gardent les petits index.
            let rows = [self.main.cells_mut(), self.alt.cells_mut()]
                .into_iter()
                .chain(self.history.full_rows_mut());
            self.store.text.collect(rows);
        }
        if self.store.styles.should_gc() {
            let styles = &mut self.store.styles;
            let mut renumber = styles.start_gc();
            let mut renumber = |i| renumber(styles, i);
            for c in self.main.cells_mut().iter_mut().chain(self.alt.cells_mut()) {
                c.style = renumber(c.style);
            }
            self.history.map_styles(renumber);
            self.store.styles.end_gc();
        }
    }

    /// Réglages du caractère agrandi dont (`x`, `y`) est une cellule de la
    /// vue remontée de `scrolled_by` lignes ; `None` pour une cellule
    /// ordinaire ou un simple caractère large.
    pub fn text_block_at(&self, scrolled_by: usize, y: usize, x: usize) -> Option<TextBlock> {
        let scrolled_by = self.clamped_scroll(scrolled_by);
        let cells = self.range_row(y as i64 - scrolled_by)?;
        let c = *cells.get(x).filter(|c| c.is_sized_text())?;
        let columns = char_columns(&cells, x);
        let continues = |y: usize, ry: usize| {
            self.range_row(y as i64 - scrolled_by)
                .and_then(|cells| cells.get(x).copied())
                .is_some_and(|o| continues_vertically(&o, &c, ry))
        };
        let (mut top, mut end) = (y, y + 1);
        for ry in (0..c.y as usize).rev() {
            if top == 0 || !continues(top - 1, ry) {
                break;
            }
            top -= 1;
        }
        for ry in c.y as usize + 1..c.scale as usize {
            if end >= self.lines || !continues(end, ry) {
                break;
            }
            end += 1;
        }
        let first = self
            .range_row(top as i64 - scrolled_by)
            .and_then(|cells| cells.get(columns.start).copied())
            .unwrap_or(c);
        let mut lc = Vec::new();
        line::cell_text(&c, &self.store.text, &mut lc);
        Some(TextBlock {
            text: lc.iter().filter_map(|&c| char::from_u32(c)).collect(),
            row: y as i64 - i64::from(c.y),
            column: x as i64 - i64::from(c.x),
            rows: top..end,
            columns,
            scale: c.scale,
            width: c.width,
            subscale_n: c.subscale_n,
            subscale_d: c.subscale_d,
            valign: c.valign,
            halign: c.halign,
            style: first.style,
            hyperlink: first.hyperlink,
        })
    }

    /// Caractères agrandis (OSC 66) visibles quand la vue est remontée de
    /// `scrolled_by` lignes, dans l'ordre de lecture. Leurs cellules sont
    /// celles où [`Cell::is_sized_text`] est vrai ; un bloc que coupe le haut
    /// de la vue en fait partie, avec une `row` négative.
    pub fn text_blocks(&self, scrolled_by: usize) -> Vec<TextBlock> {
        let shift = self.clamped_scroll(scrolled_by);
        let mut blocks = Vec::new();
        for y in 0..self.lines {
            let Some(cells) = self.range_row(y as i64 - shift) else {
                continue;
            };
            let above = (y > 0)
                .then(|| self.range_row(y as i64 - shift - 1))
                .flatten();
            let mut x = 0;
            while x < cells.len() {
                if !cells[x].is_sized_text() {
                    x += 1;
                    continue;
                }
                let columns = char_columns(&cells, x);
                if !crate::multicell::continues_from_above(&cells[x], above.as_deref(), x) {
                    blocks.extend(self.text_block_at(scrolled_by, y, x));
                }
                x = columns.end;
            }
        }
        blocks
    }

    fn clamped_scroll(&self, scrolled_by: usize) -> i64 {
        if self.on_alt {
            0
        } else {
            scrolled_by.min(self.history.count()) as i64
        }
    }
}
