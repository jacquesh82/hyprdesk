// Portage de kitty/charsets.c — Copyright (C) 2016 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Jeux de caractères désignés par ESC ( et ESC ) (G0, G1).

use crate::charset_tables::{IBM_437, UK, VAX_42, VT100_GRAPHICS};

/// Table de traduction d'un jeu désigné, `None` pour l'ASCII (`B`) et les
/// jeux inconnus : les octets passent tels quels.
pub fn translation_table(which: u32) -> Option<&'static [u32; 256]> {
    match char::from_u32(which)? {
        '0' => Some(&VT100_GRAPHICS),
        'U' => Some(&IBM_437),
        'V' => Some(&VAX_42),
        'A' => Some(&UK),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        let g = translation_table('0' as u32).unwrap();
        assert_eq!(g[b'_' as usize], 0xa0);
        assert_eq!(g[b'q' as usize], 0x2500);
        assert_eq!(g[b'/' as usize], b'/' as u32);
        assert_eq!(translation_table('A' as u32).unwrap()[b'#' as usize], 0xa3);
        assert!(translation_table('B' as u32).is_none());
    }
}
