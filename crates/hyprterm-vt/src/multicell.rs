// Portage du protocole de taille de texte de kitty
// (kitty/parse-multicell-command.h, kitty/screen.c, kitty/line.h) —
// Copyright (C) 2025-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Protocole de taille de texte (OSC 66) : commande et blocs de cellules.
//!
//! Un caractère agrandi occupe un bloc de `échelle × largeur` colonnes sur
//! `échelle` lignes ; chaque cellule du bloc porte le texte, les réglages et
//! sa place dans le bloc. Un bloc peut être incomplet : lignes sorties par
//! un bord de l'écran, ou partie seule dessinée par le programme. On ne se
//! fie donc jamais à la place d'une cellule pour en déduire les autres : on
//! regarde si ses voisines continuent le caractère.
//!
//! Le dessin est dans `screen`, l'affichage part de [`TextBlock`].

use crate::cell::Cell;
use std::ops::Range;

/// Plus grande largeur et plus grande échelle (3 bits).
pub const MAX_WIDTH: u32 = 7;
pub const MAX_SCALE: u32 = 7;
/// Plus grand numérateur et plus grand dénominateur (4 bits).
const MAX_SUBSCALE: u32 = 15;
/// Plus grand alignement (2 bits).
const MAX_ALIGN: u32 = 3;

/// Commande OSC 66, telle que reçue (0 : clé absente).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MulticellCommand {
    pub width: u32,
    pub scale: u32,
    pub subscale_n: u32,
    pub subscale_d: u32,
    pub vertical_align: u32,
    pub horizontal_align: u32,
    /// Partie du bloc à dessiner.
    pub part_x: u32,
    pub part_y: u32,
    pub part_columns: u32,
    pub part_rows: u32,
}

impl MulticellCommand {
    /// Lit `clé=valeur:…;texte`, et rend la commande et le texte.
    pub fn parse(buf: &[u8]) -> Result<(Self, &[u8]), String> {
        let err = |msg: String| format!("Malformed MultiCellCommand control block, {msg}");
        let mut g = Self::default();
        let mut pos = 0;
        if buf.first() == Some(&b';') {
            return Ok((g, &buf[1..]));
        }
        while pos < buf.len() {
            let key = buf[pos];
            pos += 1;
            let field = match key {
                b'w' => &mut g.width,
                b's' => &mut g.scale,
                b'n' => &mut g.subscale_n,
                b'd' => &mut g.subscale_d,
                b'v' => &mut g.vertical_align,
                b'h' => &mut g.horizontal_align,
                b'x' => &mut g.part_x,
                b'y' => &mut g.part_y,
                b'c' => &mut g.part_columns,
                b'r' => &mut g.part_rows,
                _ => return Err(err(format!("invalid key character: 0x{key:x}"))),
            };
            match buf.get(pos) {
                None => return Err(err("no = after key".into())),
                Some(b'=') => pos += 1,
                Some(c) => {
                    return Err(err(format!("no = after key, found: 0x{c:x} instead")));
                }
            }
            if pos >= buf.len() {
                return Err(err("expecting an integer value".into()));
            }
            let digits = buf[pos..]
                .iter()
                .take(10)
                .take_while(|c| c.is_ascii_digit())
                .count();
            if digits == 0 {
                return Err(err(format!(
                    "expecting an integer value for key: {}",
                    key as char
                )));
            }
            let value = buf[pos..pos + digits]
                .iter()
                .fold(0u64, |v, c| v * 10 + u64::from(c - b'0'));
            *field = u32::try_from(value).map_err(|_| err("number is too large".into()))?;
            pos += digits;
            match buf.get(pos) {
                None => break,
                Some(b':') => pos += 1,
                Some(b';') => return Ok((g, &buf[pos + 1..])),
                Some(c) => {
                    return Err(err(format!(
                        "expecting a : or semi-colon after a value, found: 0x{c:x}"
                    )));
                }
            }
        }
        Ok((g, &[]))
    }

    /// Cellule modèle de la commande, sans texte ni style.
    pub(crate) fn template(&self) -> Cell {
        let mut c = Cell::default();
        c.set_multicell(true);
        c.width = self.width.min(MAX_WIDTH) as u8;
        c.scale = self.scale.clamp(1, MAX_SCALE) as u8;
        c.subscale_n = self.subscale_n.min(MAX_SUBSCALE) as u8;
        c.subscale_d = self.subscale_d.min(MAX_SUBSCALE) as u8;
        c.valign = self.vertical_align.min(MAX_ALIGN) as u8;
        c.halign = self.horizontal_align.min(MAX_ALIGN) as u8;
        c
    }

    /// Partie du bloc demandée : `Ok(None)` pour le caractère entier,
    /// `Err(())` si elle sort du bloc.
    pub(crate) fn part(&self) -> Result<Option<Part>, ()> {
        if self.part_x == 0 && self.part_y == 0 && self.part_columns == 0 && self.part_rows == 0 {
            return Ok(None);
        }
        if self.width == 0 || self.width > MAX_WIDTH || self.scale > MAX_SCALE {
            return Err(());
        }
        let rows = self.scale.max(1);
        let columns = self.width * rows;
        if self.part_x >= columns || self.part_y >= rows {
            return Err(());
        }
        let (max_columns, max_rows) = (columns - self.part_x, rows - self.part_y);
        if self.part_columns > max_columns || self.part_rows > max_rows {
            return Err(());
        }
        let or = |v: u32, d: u32| if v == 0 { d } else { v } as usize;
        Ok(Some(Part {
            x: self.part_x as usize,
            y: self.part_y as usize,
            columns: or(self.part_columns, max_columns),
            rows: or(self.part_rows, max_rows),
        }))
    }
}

/// Rectangle du bloc d'un caractère à dessiner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    pub x: usize,
    pub y: usize,
    pub columns: usize,
    pub rows: usize,
}

/// Un caractère agrandi (OSC 66) à afficher.
///
/// Le bloc fait `scale * width` colonnes sur `scale` lignes. Le texte se
/// dessine à `scale * subscale_n / subscale_d` fois la taille de police
/// (`scale` fois si `subscale_n` est nul ou n'est pas plus petit que
/// `subscale_d`), aligné dans le bloc, et ne se montre que dans les cellules
/// présentes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBlock {
    pub text: String,
    /// Coin du bloc entier, en cellules depuis le coin de la vue ; négatif
    /// si le bloc dépasse en haut ou à gauche.
    pub row: i64,
    pub column: i64,
    /// Cellules présentes et visibles, en lignes et colonnes de la vue.
    pub rows: Range<usize>,
    pub columns: Range<usize>,
    pub scale: u8,
    pub width: u8,
    /// Fraction de la taille : numérateur et dénominateur (0 : aucune).
    pub subscale_n: u8,
    pub subscale_d: u8,
    /// Alignement vertical : 0 en haut, 1 en bas, 2 au milieu.
    pub valign: u8,
    /// Alignement horizontal : 0 à gauche, 1 à droite, 2 au milieu.
    pub halign: u8,
    /// Style et lien de la première cellule visible.
    pub style: u32,
    pub hyperlink: u16,
}

/// Colonnes du bloc entier d'un caractère multicell.
pub(crate) fn x_limit(c: &Cell) -> usize {
    (c.width as usize * c.scale.max(1) as usize).max(1)
}

/// `c` et `r` portent le même texte avec les mêmes réglages.
fn same_char(c: &Cell, r: &Cell) -> bool {
    c.is_multicell()
        && c.scale == r.scale
        && c.width == r.width
        && c.subscale_n == r.subscale_n
        && c.subscale_d == r.subscale_d
        && c.valign == r.valign
        && c.halign == r.halign
        && c.raw_text() == r.raw_text()
}

/// `c` est la cellule de la ligne `y` du même caractère que `r`, dans la
/// même colonne.
pub(crate) fn continues_vertically(c: &Cell, r: &Cell, y: usize) -> bool {
    same_char(c, r) && c.y as usize == y && c.x == r.x
}

/// `c` est la cellule de la colonne `x` du même caractère que `r`, sur la
/// même ligne.
pub(crate) fn continues_horizontally(c: &Cell, r: &Cell, x: usize) -> bool {
    same_char(c, r) && c.x as usize == x && c.y == r.y
}

/// La cellule `x` continue, dans la ligne `above`, la ligne du dessus du
/// même caractère.
pub(crate) fn continues_from_above(c: &Cell, above: Option<&[Cell]>, x: usize) -> bool {
    c.is_multicell()
        && c.y > 0
        && above
            .and_then(|a| a.get(x))
            .is_some_and(|a| continues_vertically(a, c, c.y as usize - 1))
}

/// Colonnes de `cells` occupées par le caractère de la cellule `x`.
pub(crate) fn char_columns(cells: &[Cell], x: usize) -> Range<usize> {
    let Some(r) = cells.get(x).filter(|c| c.is_multicell()) else {
        return x..x + 1;
    };
    let (mut start, mut end) = (x, x + 1);
    while start > 0
        && cells[start].x > 0
        && continues_horizontally(&cells[start - 1], r, cells[start].x as usize - 1)
    {
        start -= 1;
    }
    while end < cells.len() {
        let next = cells[end - 1].x as usize + 1;
        if next >= x_limit(r) || !continues_horizontally(&cells[end], r, next) {
            break;
        }
        end += 1;
    }
    start..end
}

/// Toutes les colonnes du caractère sont présentes.
pub(crate) fn columns_are_complete(cells: &[Cell], columns: &Range<usize>) -> bool {
    let c = &cells[columns.start];
    c.x == 0 && columns.len() == x_limit(c)
}

/// Efface le texte de `cells[columns]`, en blanc ou en espaces, et en fait
/// des cellules ordinaires de même style.
pub(crate) fn nuke_in_line(cells: &mut [Cell], columns: Range<usize>, replace_with_spaces: bool) {
    let end = columns.end.min(cells.len());
    for c in cells.get_mut(columns.start..end).into_iter().flatten() {
        c.set_char(if replace_with_spaces { ' ' as u32 } else { 0 });
        c.clear_multicell();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        let p = |s: &'static str| MulticellCommand::parse(s.as_bytes());
        let (g, text) = p("w=2:s=3:n=1:d=2:v=1:h=2:x=1:y=2:c=3:r=1;a;b").unwrap();
        assert_eq!(text, b"a;b");
        assert_eq!(
            g,
            MulticellCommand {
                width: 2,
                scale: 3,
                subscale_n: 1,
                subscale_d: 2,
                vertical_align: 1,
                horizontal_align: 2,
                part_x: 1,
                part_y: 2,
                part_columns: 3,
                part_rows: 1,
            }
        );
        assert_eq!(p(";x").unwrap(), (MulticellCommand::default(), &b"x"[..]));
        assert_eq!(p("").unwrap().1, b"");
        assert_eq!(p("w=2:").unwrap().0.width, 2);
        for (cmd, msg) in [
            ("q=1;x", "invalid key character: 0x71"),
            ("w;x", "no = after key, found: 0x3b instead"),
            ("w", "no = after key"),
            ("w=", "expecting an integer value"),
            ("w=-1;x", "expecting an integer value for key: w"),
            ("w=4294967296;x", "number is too large"),
            (
                "w=1,s=2;x",
                "expecting a : or semi-colon after a value, found: 0x2c",
            ),
        ] {
            assert_eq!(
                p(cmd).unwrap_err(),
                format!("Malformed MultiCellCommand control block, {msg}"),
                "{cmd}"
            );
        }
    }

    #[test]
    fn extreme_values_are_bounded() {
        let m = u32::MAX;
        let g = MulticellCommand {
            width: m,
            scale: m,
            subscale_n: m,
            subscale_d: m,
            vertical_align: m,
            horizontal_align: m,
            part_x: m,
            part_y: m,
            part_columns: m,
            part_rows: m,
        };
        let c = g.template();
        assert_eq!((c.width, c.scale), (7, 7));
        assert_eq!((c.subscale_n, c.subscale_d), (15, 15));
        assert_eq!((c.valign, c.halign), (3, 3));
        assert_eq!(g.part(), Err(()));
    }
}
