// Portage des cellules U+10EEEE de kitty (screen.c, screen_render_line_graphics,
// et gen/rowcolumn-diacritics.txt) — Copyright (C) 2017-2026 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Images posées par des cellules : chaque U+10EEEE montre une case d'un
//! placement virtuel. La couleur de texte donne l'identifiant de l'image,
//! celle du soulignement le placement, et jusqu'à trois signes diacritiques
//! la rangée, la colonne et l'octet haut de l'identifiant.

use crate::cell::Cell;
use crate::store::Store;

/// Caractère réservé aux images.
pub(crate) const PLACEHOLDER: u32 = 0x10_EEEE;

/// Plages de signes diacritiques, dans l'ordre de leurs valeurs : premier
/// caractère, longueur. Le premier vaut 1.
const DIACRITICS: [(u32, u32); 86] = [
    (0x0305, 1),
    (0x030d, 2),
    (0x0310, 1),
    (0x0312, 1),
    (0x033d, 3),
    (0x0346, 1),
    (0x034a, 3),
    (0x0350, 3),
    (0x0357, 1),
    (0x035b, 1),
    (0x0363, 13),
    (0x0483, 5),
    (0x0592, 4),
    (0x0597, 3),
    (0x059c, 6),
    (0x05a8, 2),
    (0x05ab, 2),
    (0x05af, 1),
    (0x05c4, 1),
    (0x0610, 8),
    (0x0657, 5),
    (0x065d, 2),
    (0x06d6, 7),
    (0x06df, 4),
    (0x06e4, 1),
    (0x06e7, 2),
    (0x06eb, 2),
    (0x0730, 1),
    (0x0732, 2),
    (0x0735, 2),
    (0x073a, 1),
    (0x073d, 1),
    (0x073f, 3),
    (0x0743, 1),
    (0x0745, 1),
    (0x0747, 1),
    (0x0749, 2),
    (0x07eb, 7),
    (0x07f3, 1),
    (0x0816, 4),
    (0x081b, 9),
    (0x0825, 3),
    (0x0829, 5),
    (0x0951, 1),
    (0x0953, 2),
    (0x0f82, 2),
    (0x0f86, 2),
    (0x135d, 3),
    (0x17dd, 1),
    (0x193a, 1),
    (0x1a17, 1),
    (0x1a75, 8),
    (0x1b6b, 1),
    (0x1b6d, 7),
    (0x1cd0, 3),
    (0x1cda, 2),
    (0x1ce0, 1),
    (0x1dc0, 2),
    (0x1dc3, 7),
    (0x1dcb, 2),
    (0x1dd1, 22),
    (0x1dfe, 1),
    (0x20d0, 2),
    (0x20d4, 4),
    (0x20db, 2),
    (0x20e1, 1),
    (0x20e7, 1),
    (0x20e9, 1),
    (0x20f0, 1),
    (0x2cef, 3),
    (0x2de0, 32),
    (0xa66f, 1),
    (0xa67c, 2),
    (0xa6f0, 2),
    (0xa8e0, 18),
    (0xaab0, 1),
    (0xaab2, 2),
    (0xaab7, 2),
    (0xaabe, 2),
    (0xaac1, 1),
    (0xfe20, 7),
    (0x10a0f, 1),
    (0x10a38, 1),
    (0x1d185, 5),
    (0x1d1aa, 4),
    (0x1d242, 3),
];

/// Valeur d'un signe diacritique, à partir de 1 ; 0 s'il n'en a pas.
fn diacritic_to_num(ch: u32) -> u32 {
    let mut value = 1;
    for (first, len) in DIACRITICS {
        if (first..first + len).contains(&ch) {
            return value + ch - first;
        }
        value += len;
    }
    0
}

/// Cases voisines d'une même image, sur une rangée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Run {
    /// Rangée à l'écran, négative dans l'historique.
    pub row: i64,
    pub column: usize,
    pub columns: usize,
    pub image_id: u32,
    /// 0 : premier placement virtuel de l'image.
    pub placement_id: u32,
    /// Case de l'image au début de la suite, à partir de 0.
    pub img_row: u32,
    pub img_column: u32,
}

/// Ce que dit la case précédente, pour les valeurs omises.
#[derive(Clone, Copy)]
struct Previous {
    id_low: u32,
    placement_id: u32,
    row: u32,
    column: u32,
    id_high: u32,
}

/// Ajoute à `out` les suites de cases de `cells`.
pub(crate) fn runs(cells: &[Cell], row: i64, store: &Store, out: &mut Vec<Run>) {
    // Une couleur RVB ou de la palette, sans son étiquette de type.
    let color_id = |c: u32| (c >> 8) & 0xff_ffff;
    let mut chars = Vec::new();
    let mut length = 0;
    let mut prev: Option<Previous> = None;
    let mut flush = |prev: Option<Previous>, length: usize, end: usize| {
        if let Some(p) = prev {
            out.push(Run {
                row,
                column: end - length,
                columns: length,
                image_id: p.id_low | (p.id_high - 1) << 24,
                placement_id: p.placement_id,
                img_row: p.row - 1,
                img_column: p.column - length as u32,
            });
        }
    };
    for (i, cell) in cells.iter().enumerate() {
        chars.clear();
        crate::line::cell_text(cell, &store.text, &mut chars);
        if chars.first() != Some(&PLACEHOLDER) {
            flush(prev.take(), length, i);
            length = 0;
            continue;
        }
        let style = store.styles.get(cell.style);
        let mark = |n: usize| chars.get(n).map_or(0, |&c| diacritic_to_num(c));
        let (r, c, high) = (mark(1), mark(2), mark(3));
        let (id_low, placement_id) = (color_id(style.fg), color_id(style.decoration_fg));
        let continued = prev.filter(|p| {
            p.id_low == id_low
                && p.placement_id == placement_id
                && (r == 0 || r == p.row)
                && (c == 0 || c == p.column + 1)
                // L'octet haut tient sur huit bits : 1 à 256.
                && (high == 0 || high == p.id_high)
        });
        let next = match continued {
            Some(p) => Previous {
                column: p.column + 1,
                ..p
            },
            None => {
                flush(prev, length, i);
                length = 0;
                Previous {
                    id_low,
                    placement_id,
                    row: r.max(1),
                    column: c.max(1),
                    id_high: high.clamp(1, 256),
                }
            }
        };
        prev = Some(next);
        length += 1;
    }
    flush(prev, length, cells.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diacritics() {
        assert_eq!(diacritic_to_num(0x305), 1);
        assert_eq!(diacritic_to_num(0x30d), 2);
        assert_eq!(diacritic_to_num(0x1d244), 297);
        assert_eq!(diacritic_to_num(0x300), 0);
        assert_eq!(DIACRITICS.iter().map(|r| r.1).sum::<u32>(), 297);
    }
}
