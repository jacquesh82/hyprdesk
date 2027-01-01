// Portage de kitty/data-types.h, kitty/line.h et kitty/cursor.c (SGR)
// Copyright (C) 2016-2024 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Cellule de la grille, style et couleurs, encodés comme dans kitty.
//!
//! Une couleur tient sur 32 bits : l'octet bas donne le type (0 : couleur
//! par défaut, 1 : entrée de la palette `index << 8 | 1`, 2 : RVB
//! `r << 24 | g << 16 | b << 8 | 2`).

/// Couleurs encodées.
pub mod color {
    /// Couleur par défaut (du profil).
    pub const DEFAULT: u32 = 0;

    /// Entrée `i` de la palette de 256 couleurs.
    pub const fn indexed(i: u8) -> u32 {
        (i as u32) << 8 | 1
    }

    /// Couleur RVB.
    pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | 2
    }

    /// Couleur décodée.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Color {
        Default,
        Indexed(u8),
        Rgb(u8, u8, u8),
    }

    pub fn decode(v: u32) -> Color {
        match v & 0xff {
            1 => Color::Indexed((v >> 8) as u8),
            2 => Color::Rgb((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8),
            _ => Color::Default,
        }
    }
}

/// Code SGR de la couleur des soulignés.
pub const DECORATION_FG_CODE: i32 = 58;

/// Attributs SGR d'une cellule (`CellAttrs` de kitty, sans les marques).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CellAttrs(u16);

macro_rules! flag {
    ($get:ident, $set:ident, $bit:expr) => {
        pub fn $get(self) -> bool {
            self.0 & (1 << $bit) != 0
        }
        pub fn $set(&mut self, v: bool) {
            if v {
                self.0 |= 1 << $bit;
            } else {
                self.0 &= !(1 << $bit);
            }
        }
    };
}

impl CellAttrs {
    /// Soulignement : 0 aucun, 1 simple, 2 double, 3 ondulé, 4 pointillé,
    /// 5 tirets.
    pub fn decoration(self) -> u8 {
        (self.0 & 7) as u8
    }
    pub fn set_decoration(&mut self, v: u8) {
        self.0 = (self.0 & !7) | (v.min(7) as u16);
    }
    flag!(bold, set_bold, 3);
    flag!(italic, set_italic, 4);
    flag!(reverse, set_reverse, 5);
    flag!(strike, set_strike, 6);
    flag!(dim, set_dim, 7);
    flag!(blink, set_blink, 8);

    pub fn bits(self) -> u16 {
        self.0
    }
}

/// Mise en forme SGR d'une cellule. Tout à zéro : style par défaut.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CellStyle {
    pub fg: u32,
    pub bg: u32,
    pub decoration_fg: u32,
    pub attrs: CellAttrs,
}

fn parse_color(params: &[i32], i: &mut usize, result: &mut u32) {
    let count = params.len();
    if *i >= count {
        return;
    }
    let attr = params[*i];
    *i += 1;
    match attr {
        5 if *i < count => {
            *result = ((params[*i] & 0xff) as u32) << 8 | 1;
            *i += 1;
        }
        2 if *i + 2 < count => {
            // RVB à quatre paramètres : le premier (espace de couleurs) est
            // ignoré (kitty #227).
            if *i + 3 < count {
                *i += 1;
            }
            let r = (params[*i] & 0xff) as u32;
            let g = (params[*i + 1] & 0xff) as u32;
            let b = (params[*i + 2] & 0xff) as u32;
            *i += 3;
            *result = r << 24 | g << 16 | b << 8 | 2;
        }
        _ => {}
    }
}

/// Comment une couleur étendue (38, 48, 58) s'applique.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorMode {
    /// Curseur : la couleur est posée dès qu'elle est complète.
    Cursor,
    /// DECCARA : une couleur nulle (incomplète) laisse la cellule intacte.
    Region,
}

fn apply_sgr_impl(st: &mut CellStyle, params: &[i32], is_group: bool, mode: ColorMode) {
    let zero = [0];
    let params = if params.is_empty() && mode == ColorMode::Cursor {
        &zero[..]
    } else {
        params
    };
    let count = params.len();
    let mut i = 0;
    let set_color = |target: &mut u32, i: &mut usize| match mode {
        ColorMode::Cursor => parse_color(params, i, target),
        ColorMode::Region => {
            let mut c = 0;
            parse_color(params, i, &mut c);
            if c != 0 {
                *target = c;
            }
        }
    };
    while i < count {
        let attr = params[i];
        i += 1;
        let a = &mut st.attrs;
        match attr {
            0 => *st = CellStyle::default(),
            1 => a.set_bold(true),
            2 => a.set_dim(true),
            3 => a.set_italic(true),
            4 => {
                if is_group && i < count {
                    a.set_decoration(params[i].clamp(0, 5) as u8);
                    i += 1;
                } else {
                    a.set_decoration(1);
                }
            }
            5 => a.set_blink(true),
            7 => a.set_reverse(true),
            9 => a.set_strike(true),
            21 => a.set_decoration(2),
            221 => a.set_bold(false),
            222 => a.set_dim(false),
            22 => {
                a.set_bold(false);
                a.set_dim(false);
            }
            23 => a.set_italic(false),
            24 => a.set_decoration(0),
            25 => a.set_blink(false),
            27 => a.set_reverse(false),
            29 => a.set_strike(false),
            30..=37 => st.fg = ((attr - 30) as u32) << 8 | 1,
            38 => set_color(&mut st.fg, &mut i),
            39 => st.fg = 0,
            40..=47 => st.bg = ((attr - 40) as u32) << 8 | 1,
            48 => set_color(&mut st.bg, &mut i),
            49 => st.bg = 0,
            90..=97 => st.fg = ((attr - 90 + 8) as u32) << 8 | 1,
            100..=107 => st.bg = ((attr - 100 + 8) as u32) << 8 | 1,
            DECORATION_FG_CODE => set_color(&mut st.decoration_fg, &mut i),
            59 => st.decoration_fg = 0,
            _ => {}
        }
        if is_group {
            break;
        }
    }
}

impl CellStyle {
    /// Applique une SGR au style du curseur (`cursor_from_sgr`). Sans
    /// paramètre : remise à zéro.
    pub fn apply_sgr(&mut self, params: &[i32], is_group: bool) {
        apply_sgr_impl(self, params, is_group, ColorMode::Cursor);
    }

    /// Applique une SGR à une cellule existante, comme DECCARA
    /// (`apply_sgr_to_style`).
    pub fn apply_sgr_to_region(&mut self, params: &[i32], is_group: bool) {
        let zero = [0];
        let params = if params.is_empty() { &zero[..] } else { params };
        apply_sgr_impl(self, params, is_group, ColorMode::Region);
    }

    /// Séquence SGR (sans `CSI` ni `m`) qui passe de `prev` à `self`
    /// (`style_as_sgr`).
    pub fn as_sgr(&self, prev: &CellStyle) -> String {
        let mut out = String::new();
        let (c, p) = (self.attrs, prev.attrs);
        if c.bold() != p.bold() || c.dim() != p.dim() {
            if c.bold() && c.dim() {
                if !p.bold() {
                    out += "1;";
                }
                if !p.dim() {
                    out += "2;";
                }
            } else {
                out += "22;";
                if c.bold() {
                    out += "1;";
                }
                if c.dim() {
                    out += "2;";
                }
            }
        }
        if c.italic() != p.italic() {
            out += if c.italic() { "3;" } else { "23;" };
        }
        if c.reverse() != p.reverse() {
            out += if c.reverse() { "7;" } else { "27;" };
        }
        if c.strike() != p.strike() {
            out += if c.strike() { "9;" } else { "29;" };
        }
        if c.blink() != p.blink() {
            out += if c.blink() { "5;" } else { "25;" };
        }
        if self.fg != prev.fg {
            color_as_sgr(&mut out, self.fg, 30, 90, 38);
        }
        if self.bg != prev.bg {
            color_as_sgr(&mut out, self.bg, 40, 100, 48);
        }
        if self.decoration_fg != prev.decoration_fg {
            color_as_sgr(
                &mut out,
                self.decoration_fg,
                0,
                0,
                DECORATION_FG_CODE as u32,
            );
        }
        if c.decoration() != p.decoration() {
            out += match c.decoration() {
                1 => "4;",
                2 => "4:2;",
                3 => "4:3;",
                4 => "4:4;",
                5 => "4:5;",
                _ => "24;",
            };
        }
        out.pop();
        out
    }
}

fn color_as_sgr(out: &mut String, val: u32, simple: u32, aix: u32, complex: u32) {
    use std::fmt::Write;
    let _ = match val & 0xff {
        1 => {
            let v = val >> 8;
            if v < 16 && simple != 0 {
                write!(out, "{};", if v < 8 { simple + v } else { aix + v - 8 })
            } else {
                write!(out, "{complex}:5:{v};")
            }
        }
        2 => write!(
            out,
            "{complex}:2:{}:{}:{};",
            (val >> 24) & 0xff,
            (val >> 16) & 0xff,
            (val >> 8) & 0xff
        ),
        _ => write!(out, "{};", complex + 1),
    };
}

const CH_IS_IDX: u32 = 1 << 31;
const NEXT_CHAR_WAS_WRAPPED: u8 = 1;
const IS_MULTICELL: u8 = 2;
const NATURAL_WIDTH: u8 = 4;

/// Une cellule de la grille (`CPUCell` de kitty).
///
/// Le texte est un point de code, ou l'index d'une suite de points de code
/// (caractère et marques combinantes) dans le [`crate::store::TextCache`].
/// Le style est un index dans la [`crate::store::StyleTable`] de l'écran (0 :
/// style par défaut), si bien qu'une cellule à zéro est une cellule vide.
///
/// Un caractère large ou agrandi (protocole de taille de texte) occupe
/// plusieurs cellules « multicell » portant toutes le même texte, repérées
/// par `x` et `y` dans le bloc.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cell {
    ch: u32,
    pub style: u32,
    pub hyperlink: u16,
    flags: u8,
    /// Largeur du caractère en cellules (à l'échelle 1).
    pub width: u8,
    pub scale: u8,
    pub subscale_n: u8,
    pub subscale_d: u8,
    pub valign: u8,
    pub halign: u8,
    /// Colonne de la cellule dans le bloc d'un caractère multicell.
    pub x: u8,
    /// Ligne de la cellule dans le bloc d'un caractère multicell.
    pub y: u8,
}

impl Cell {
    /// Cellule vide d'un style donné.
    pub fn blank(style: u32) -> Self {
        Cell {
            style,
            ..Default::default()
        }
    }

    /// La cellule porte du texte.
    pub fn has_text(&self) -> bool {
        self.ch != 0
    }

    /// Point de code, si la cellule n'en porte qu'un.
    pub fn single_char(&self) -> Option<u32> {
        (self.ch & CH_IS_IDX == 0).then_some(self.ch)
    }

    /// Index du texte dans le cache, si la cellule porte plusieurs points de
    /// code.
    pub fn text_index(&self) -> Option<u32> {
        (self.ch & CH_IS_IDX != 0).then_some(self.ch & !CH_IS_IDX)
    }

    /// Valeur brute (point de code ou index marqué), pour comparer deux
    /// textes d'un même cache.
    pub fn raw_text(&self) -> u32 {
        self.ch
    }

    /// Pose un point de code unique.
    pub fn set_char(&mut self, ch: u32) {
        self.ch = ch & !CH_IS_IDX;
    }

    /// Pose un index du cache de texte.
    pub fn set_text_index(&mut self, idx: u32) {
        self.ch = idx | CH_IS_IDX;
    }

    /// Le caractère suivant a été renvoyé à la ligne : la ligne suivante
    /// continue celle-ci.
    pub fn next_char_was_wrapped(&self) -> bool {
        self.flags & NEXT_CHAR_WAS_WRAPPED != 0
    }
    pub fn set_next_char_was_wrapped(&mut self, v: bool) {
        self.set_flag(NEXT_CHAR_WAS_WRAPPED, v);
    }

    /// Cellule d'un caractère large ou agrandi.
    pub fn is_multicell(&self) -> bool {
        self.flags & IS_MULTICELL != 0
    }
    pub fn set_multicell(&mut self, v: bool) {
        self.set_flag(IS_MULTICELL, v);
    }

    /// Largeur venue de la largeur Unicode du caractère (pas d'un OSC 66).
    pub fn natural_width(&self) -> bool {
        self.flags & NATURAL_WIDTH != 0
    }
    pub fn set_natural_width(&mut self, v: bool) {
        self.set_flag(NATURAL_WIDTH, v);
    }

    /// Redevient une cellule ordinaire : aucun réglage de caractère
    /// multicell ne traîne, le texte et le style restent.
    pub(crate) fn clear_multicell(&mut self) {
        self.set_flag(IS_MULTICELL | NATURAL_WIDTH, false);
        self.width = 0;
        self.scale = 0;
        self.subscale_n = 0;
        self.subscale_d = 0;
        self.valign = 0;
        self.halign = 0;
        self.x = 0;
        self.y = 0;
    }

    /// Cellule d'un caractère dont la taille vient d'un OSC 66 : il
    /// s'affiche par bloc ([`crate::multicell::TextBlock`]), pas avec le
    /// texte de sa ligne.
    pub fn is_sized_text(&self) -> bool {
        self.is_multicell()
            && (self.scale > 1
                || self.subscale_n > 0
                || self.subscale_d > 0
                || self.valign > 0
                || self.halign > 0
                || !self.natural_width())
    }

    fn set_flag(&mut self, bit: u8, v: bool) {
        if v {
            self.flags |= bit;
        } else {
            self.flags &= !bit;
        }
    }

    /// Rien d'autre qu'un texte, un style, un lien et le renvoi à la ligne.
    pub(crate) fn is_plain(&self) -> bool {
        let sizes = self.width
            | self.scale
            | self.subscale_n
            | self.subscale_d
            | self.valign
            | self.halign
            | self.x
            | self.y;
        sizes | (self.flags & !NEXT_CHAR_WAS_WRAPPED) == 0
    }

    /// Première cellule de son caractère (toujours vrai hors multicell).
    pub fn is_char_start(&self) -> bool {
        !self.is_multicell() || (self.x == 0 && self.y == 0)
    }
}

/// Type d'invite marqué par l'intégration du shell (OSC 133).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PromptKind {
    #[default]
    Unknown,
    PromptStart,
    SecondaryPrompt,
    OutputStart,
}

/// Attributs d'une ligne (`LineAttrs` de kitty, sans les marques bidi).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineAttrs {
    pub has_dirty_text: bool,
    pub has_image_placeholders: bool,
    pub prompt_kind: PromptKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(f: impl FnOnce(&mut CellStyle)) -> CellStyle {
        let mut s = CellStyle::default();
        f(&mut s);
        s
    }

    #[test]
    fn sgr_on_cursor() {
        let s = st(|s| s.apply_sgr(&[1, 2, 3, 4, 7, 9, 34, 44], false));
        let a = s.attrs;
        assert!(a.bold() && a.italic() && a.reverse() && a.strike() && a.dim());
        assert_eq!(a.decoration(), 1);
        assert_eq!(s.fg, 4 << 8 | 1);
        assert_eq!(s.bg, 4 << 8 | 1);
        let s = st(|s| {
            s.apply_sgr(&[38, 5, 1], true);
            s.apply_sgr(&[48, 5, 7], true);
        });
        assert_eq!((s.fg, s.bg), (1 << 8 | 1, 7 << 8 | 1));
        let s = st(|s| {
            s.apply_sgr(&[38, 2, 1, 2, 3], true);
            s.apply_sgr(&[48, 2, 7, 8, 9], true);
        });
        assert_eq!(s.fg, 1 << 24 | 2 << 16 | 3 << 8 | 2);
        assert_eq!(s.bg, 7 << 24 | 8 << 16 | 9 << 8 | 2);
        // Groupe : seul le premier attribut compte.
        let s = st(|s| s.apply_sgr(&[4, 5], true));
        assert_eq!(s.attrs.decoration(), 5);
        // Sans paramètre : remise à zéro.
        let mut s = st(|s| s.apply_sgr(&[1], false));
        s.apply_sgr(&[], false);
        assert_eq!(s, CellStyle::default());
    }

    #[test]
    fn region_keeps_incomplete_colors() {
        let mut s = st(|s| s.fg = color::indexed(3));
        s.apply_sgr_to_region(&[38, 5], true);
        assert_eq!(s.fg, color::indexed(3));
        s.apply_sgr_to_region(&[38, 5, 10], true);
        assert_eq!(s.fg, color::indexed(10));
    }

    #[test]
    fn style_as_sgr() {
        // test_ansi_repr de kitty_tests/datatypes.py
        let c = st(|c| {
            let a = &mut c.attrs;
            a.set_bold(true);
            a.set_italic(true);
            a.set_reverse(true);
            a.set_strike(true);
            a.set_dim(true);
            c.fg = 4 << 8 | 1;
            c.bg = 1 << 24 | 2 << 16 | 3 << 8 | 2;
            c.decoration_fg = 5 << 8 | 1;
        });
        let blank = CellStyle::default();
        assert_eq!(c.as_sgr(&blank), "1;2;3;7;9;34;48:2:1:2:3;58:5:5");
        assert_eq!(blank.as_sgr(&c), "22;23;27;29;39;49;59");
        assert_eq!(blank.as_sgr(&blank), "");
        assert_eq!(st(|s| s.fg = color::indexed(9)).as_sgr(&blank), "91");
        assert_eq!(
            st(|s| s.fg = color::indexed(200)).as_sgr(&blank),
            "38:5:200"
        );
    }

    #[test]
    fn cell_text() {
        let mut c = Cell::default();
        assert!(!c.has_text());
        c.set_char('a' as u32);
        assert_eq!(c.single_char(), Some('a' as u32));
        c.set_text_index(7);
        assert_eq!((c.single_char(), c.text_index()), (None, Some(7)));
        c.set_next_char_was_wrapped(true);
        assert!(c.next_char_was_wrapped() && !c.is_multicell());
    }
}
