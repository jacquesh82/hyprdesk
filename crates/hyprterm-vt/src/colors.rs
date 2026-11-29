// Portage de kitty/colors.c et des gestionnaires de couleurs de
// kitty/window.py — Copyright (C) 2016-2026 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Couleurs d'un écran : palette de 256 couleurs et couleurs spéciales
//! (texte, fond, curseur, sélection), avec ce que le programme y change
//! (OSC 4, 10–19, 104–119) par-dessus les couleurs configurées (thème).
//!
//! Les couleurs sont en `0xRRGGBB`.

use crate::cell::color::{Color, decode};

/// Couleurs spéciales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dynamic {
    Foreground,
    Background,
    Cursor,
    CursorText,
    SelectionBackground,
    SelectionForeground,
}

impl Dynamic {
    const ALL: [Dynamic; 6] = [
        Dynamic::Foreground,
        Dynamic::Background,
        Dynamic::Cursor,
        Dynamic::CursorText,
        Dynamic::SelectionBackground,
        Dynamic::SelectionForeground,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// Couleur d'un code OSC (10 : texte, 11 : fond, 12 : curseur, 17 :
    /// fond de la sélection, 19 : texte de la sélection), +100 pour remettre.
    pub fn from_osc(code: i32) -> Option<Dynamic> {
        Some(match code % 100 {
            10 => Dynamic::Foreground,
            11 => Dynamic::Background,
            12 => Dynamic::Cursor,
            17 => Dynamic::SelectionBackground,
            19 => Dynamic::SelectionForeground,
            _ => return None,
        })
    }
}

/// Palette de 256 couleurs par défaut de kitty.
pub fn default_color_table() -> [u32; 256] {
    const ANSI: [u32; 16] = [
        0x000000, 0xcc0403, 0x19cb00, 0xcecb00, 0x0d73cc, 0xcb1ed1, 0x0dcdcd, 0xdddddd, 0x767676,
        0xf2201f, 0x23fd00, 0xfffd00, 0x1a8fff, 0xfd28ff, 0x14ffff, 0xffffff,
    ];
    let mut t = [0u32; 256];
    t[..16].copy_from_slice(&ANSI);
    const LEVELS: [u32; 6] = [0, 95, 135, 175, 215, 255];
    for i in 0..216 {
        let (r, g, b) = (LEVELS[i / 36], LEVELS[(i / 6) % 6], LEVELS[i % 6]);
        t[16 + i] = r << 16 | g << 8 | b;
    }
    for i in 0..24 {
        let v = 8 + 10 * i as u32;
        t[232 + i] = v << 16 | v << 8 | v;
    }
    t
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Overrides {
    table: [Option<u32>; 256],
    dynamic: [Option<u32>; 6],
}

impl Default for Overrides {
    fn default() -> Self {
        Overrides {
            table: [None; 256],
            dynamic: [None; 6],
        }
    }
}

/// Nombre d'états gardés par XTPUSHCOLORS.
pub const COLOR_STACK_SIZE: usize = 10;

/// Couleurs configurées et changements du programme.
#[derive(Debug, Clone)]
pub struct ColorProfile {
    configured_table: [u32; 256],
    configured_dynamic: [Option<u32>; 6],
    overrides: Overrides,
    stack: Vec<Overrides>,
    /// Un changement est à redessiner.
    pub dirty: bool,
}

impl Default for ColorProfile {
    fn default() -> Self {
        let mut dynamic = [None; 6];
        dynamic[Dynamic::Foreground.index()] = Some(0xdddddd);
        dynamic[Dynamic::Background.index()] = Some(0x000000);
        ColorProfile {
            configured_table: default_color_table(),
            configured_dynamic: dynamic,
            overrides: Overrides::default(),
            stack: Vec::new(),
            dirty: true,
        }
    }
}

impl ColorProfile {
    /// Pose les couleurs configurées (thème) ; les changements du
    /// programme restent par-dessus.
    pub fn set_configured(&mut self, table: [u32; 256], dynamic: &[(Dynamic, Option<u32>)]) {
        self.configured_table = table;
        for &(d, v) in dynamic {
            self.configured_dynamic[d.index()] = v;
        }
        self.dirty = true;
    }

    /// Entrée de la palette en vigueur.
    pub fn table(&self, i: u8) -> u32 {
        self.overrides.table[i as usize].unwrap_or(self.configured_table[i as usize])
    }

    /// Couleur spéciale en vigueur (`None` : celle qui en découle, par exemple
    /// le curseur de la couleur du texte).
    pub fn dynamic(&self, d: Dynamic) -> Option<u32> {
        self.overrides.dynamic[d.index()].or(self.configured_dynamic[d.index()])
    }

    pub fn foreground(&self) -> u32 {
        self.dynamic(Dynamic::Foreground).unwrap_or(0xdddddd)
    }

    pub fn background(&self) -> u32 {
        self.dynamic(Dynamic::Background).unwrap_or(0)
    }

    /// Résout une couleur de cellule (`defval` : couleur par défaut).
    pub fn resolve(&self, v: u32, defval: u32) -> u32 {
        match decode(v) {
            Color::Default => defval,
            Color::Indexed(i) => self.table(i),
            Color::Rgb(r, g, b) => (r as u32) << 16 | (g as u32) << 8 | b as u32,
        }
    }

    pub fn set_table(&mut self, i: u8, v: Option<u32>) {
        self.overrides.table[i as usize] = v;
        self.dirty = true;
    }

    pub fn set_dynamic(&mut self, d: Dynamic, v: Option<u32>) {
        self.overrides.dynamic[d.index()] = v;
        self.dirty = true;
    }

    /// Oublie les changements du programme dans la palette.
    pub fn reset_table(&mut self) {
        self.overrides.table = [None; 256];
        self.dirty = true;
    }

    /// Oublie tous les changements du programme.
    pub fn reset(&mut self) {
        self.overrides = Overrides::default();
        self.stack.clear();
        self.dirty = true;
    }

    /// XTPUSHCOLORS : `idx` 0 empile, 1 à 10 range dans cet emplacement.
    pub fn push(&mut self, idx: usize) -> bool {
        if idx == 0 {
            if self.stack.len() >= COLOR_STACK_SIZE {
                self.stack.remove(0);
            }
            self.stack.push(self.overrides.clone());
            return true;
        }
        if idx > COLOR_STACK_SIZE {
            return false;
        }
        while self.stack.len() < idx {
            self.stack.push(Overrides::default());
        }
        self.stack[idx - 1] = self.overrides.clone();
        true
    }

    /// XTPOPCOLORS : `idx` 0 dépile, 1 à 10 reprend cet emplacement.
    pub fn pop(&mut self, idx: usize) -> bool {
        let o = if idx == 0 {
            self.stack.pop()
        } else {
            self.stack.get(idx.wrapping_sub(1)).cloned()
        };
        match o {
            Some(o) => {
                self.overrides = o;
                self.dirty = true;
                true
            }
            None => false,
        }
    }

    /// Nombre d'états empilés (XTREPORTCOLORS).
    pub fn stack_len(&self) -> usize {
        self.stack.len()
    }

    /// Les entrées dynamiques connues, dans l'ordre des codes OSC.
    pub fn all_dynamic() -> [Dynamic; 6] {
        Dynamic::ALL
    }
}

/// Lit une couleur X11 : `rgb:r/g/b` (1 à 4 chiffres hexadécimaux),
/// `#rgb`, `#rrggbb`, `#rrrgggbbb`, `#rrrrggggbbbb`, ou un nom courant.
pub fn parse_color(spec: &str) -> Option<u32> {
    let spec = spec.trim();
    let scale = |h: &str| -> Option<u32> {
        if h.is_empty() || h.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        let max = (1u32 << (4 * h.len())) - 1;
        Some((v * 255 + max / 2) / max)
    };
    if let Some(rest) = spec.strip_prefix("rgb:") {
        let mut it = rest.split('/');
        let (r, g, b) = (scale(it.next()?)?, scale(it.next()?)?, scale(it.next()?)?);
        if it.next().is_some() {
            return None;
        }
        return Some(r << 16 | g << 8 | b);
    }
    if let Some(hex) = spec.strip_prefix('#') {
        if hex.is_empty() || !hex.len().is_multiple_of(3) || hex.len() > 12 {
            return None;
        }
        let n = hex.len() / 3;
        let part = |i: usize| hex.get(i * n..(i + 1) * n);
        return Some(scale(part(0)?)? << 16 | scale(part(1)?)? << 8 | scale(part(2)?)?);
    }
    Some(match spec.to_ascii_lowercase().replace(' ', "").as_str() {
        "black" => 0x000000,
        "red" => 0xff0000,
        "green" => 0x00ff00,
        "yellow" => 0xffff00,
        "blue" => 0x0000ff,
        "magenta" => 0xff00ff,
        "cyan" => 0x00ffff,
        "white" => 0xffffff,
        "gray" | "grey" => 0xbebebe,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "orange" => 0xffa500,
        "purple" => 0xa020f0,
        "pink" => 0xffc0cb,
        "brown" => 0xa52a2a,
        _ => return None,
    })
}

/// `rgb:rrrr/gggg/bbbb` d'une couleur, pour les réponses.
pub fn color_report(v: u32) -> String {
    let (r, g, b) = ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff);
    format!(
        "rgb:{:04x}/{:04x}/{:04x}",
        r << 8 | r,
        g << 8 | g,
        b << 8 | b
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        assert_eq!(parse_color("rgb:ff/80/00"), Some(0xff8000));
        assert_eq!(parse_color("rgb:ffff/8080/0000"), Some(0xff8000));
        assert_eq!(parse_color("rgb:f/8/0"), Some(0xff8800));
        assert_eq!(parse_color("#ff8000"), Some(0xff8000));
        assert_eq!(parse_color("#f80"), Some(0xff8800));
        assert_eq!(parse_color("#ffff80800000"), Some(0xff8000));
        assert_eq!(parse_color("Red"), Some(0xff0000));
        assert_eq!(parse_color("rgb:ff/80"), None);
        assert_eq!(parse_color("#ff80"), None);
        assert_eq!(parse_color("nimportequoi"), None);
        assert_eq!(color_report(0xff8000), "rgb:ffff/8080/0000");
    }

    #[test]
    fn table_and_stack() {
        let t = default_color_table();
        assert_eq!(
            (t[1], t[16], t[231], t[232], t[255]),
            (0xcc0403, 0, 0xffffff, 0x080808, 0xeeeeee)
        );
        let mut p = ColorProfile::default();
        p.set_table(1, Some(0x123456));
        assert_eq!(p.table(1), 0x123456);
        assert!(p.push(0));
        p.set_table(1, Some(0x654321));
        p.set_dynamic(Dynamic::Background, Some(0x111111));
        assert_eq!(p.background(), 0x111111);
        assert!(p.pop(0));
        assert_eq!(p.table(1), 0x123456);
        assert_eq!(p.background(), 0);
        assert!(!p.pop(0));
        assert_eq!(p.resolve(crate::cell::color::indexed(1), 7), 0x123456);
        assert_eq!(p.resolve(crate::cell::color::rgb(1, 2, 3), 7), 0x010203);
        assert_eq!(p.resolve(0, 7), 7);
    }
}
