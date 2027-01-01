// Portage de kitty/text-cache.c et kitty/style-table.c
// Copyright (C) 2024-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Tables partagées par les tampons d'un écran (principal, alternatif,
//! historique) : les cellules n'y gardent que des index.

use crate::cell::{Cell, CellStyle};
use std::collections::HashMap;

/// Nombre maximal de points de code d'une cellule (caractère et marques
/// combinantes).
pub const MAX_NUM_CODEPOINTS_PER_CELL: usize = 24;

/// Textes de plus d'un point de code, internés.
#[derive(Debug, Default)]
pub struct TextCache {
    texts: Vec<Box<[u32]>>,
    index: HashMap<Box<[u32]>, u32>,
    /// Textes gardés au dernier ménage.
    kept: usize,
}

/// Textes (ou styles) ajoutés au moins entre deux ménages.
const ADDS_BETWEEN_GCS: usize = 8192;

impl TextCache {
    /// Index de `chars`, ajouté s'il manque.
    pub fn get_or_insert(&mut self, chars: &[u32]) -> u32 {
        if let Some(&i) = self.index.get(chars) {
            return i;
        }
        let i = self.texts.len() as u32;
        let boxed: Box<[u32]> = chars.into();
        self.texts.push(boxed.clone());
        self.index.insert(boxed, i);
        i
    }

    /// Texte d'un index (vide s'il est inconnu).
    pub fn get(&self, idx: u32) -> &[u32] {
        self.texts.get(idx as usize).map_or(&[], |t| t)
    }

    /// Assez de textes sont venus depuis le dernier ménage pour en faire un
    /// autre. Le seuil suit le nombre de textes vivants : le coût reste
    /// amorti.
    pub(crate) fn should_gc(&self) -> bool {
        self.texts.len() - self.kept > ADDS_BETWEEN_GCS.max(self.kept)
    }

    /// Ne garde que les textes des cellules de `rows`, et y refait les index.
    pub(crate) fn collect<'a>(&mut self, rows: impl Iterator<Item = &'a mut [Cell]>) {
        let old = std::mem::take(self);
        let mut map = vec![u32::MAX; old.texts.len()];
        for c in rows.flatten() {
            let Some(i) = c.text_index() else { continue };
            match map.get_mut(i as usize) {
                Some(new) => {
                    if *new == u32::MAX {
                        *new = self.get_or_insert(&old.texts[i as usize]);
                    }
                    c.set_text_index(*new);
                }
                None => c.set_char(0),
            }
        }
        self.kept = self.texts.len();
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

/// Styles internés ; l'index 0 est toujours le style par défaut.
#[derive(Debug)]
pub struct StyleTable {
    styles: Vec<CellStyle>,
    index: HashMap<CellStyle, u32>,
    generation: u32,
    /// Styles gardés au dernier ménage.
    kept: usize,
}

impl Default for StyleTable {
    fn default() -> Self {
        let mut index = HashMap::new();
        index.insert(CellStyle::default(), 0);
        StyleTable {
            styles: vec![CellStyle::default()],
            index,
            generation: 1,
            kept: 0,
        }
    }
}

impl StyleTable {
    /// Index de `style`, ajouté s'il manque.
    pub fn intern(&mut self, style: &CellStyle) -> u32 {
        if let Some(&i) = self.index.get(style) {
            return i;
        }
        let i = self.styles.len() as u32;
        self.styles.push(*style);
        self.index.insert(*style, i);
        i
    }

    /// Style d'un index (le style par défaut s'il est inconnu).
    pub fn get(&self, idx: u32) -> &CellStyle {
        self.styles.get(idx as usize).unwrap_or(&self.styles[0])
    }

    pub fn len(&self) -> usize {
        self.styles.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// Ne garde que le style par défaut ; invalide tous les autres index.
    /// Seulement quand aucune cellule n'utilise un autre style.
    pub fn reset(&mut self) {
        *self = StyleTable {
            generation: self.generation.wrapping_add(1).max(1),
            ..Default::default()
        };
    }

    /// Assez de styles sont venus depuis le dernier ménage pour en faire un
    /// autre : un dégradé animé en vraies couleurs en crée sans fin.
    pub(crate) fn should_gc(&self) -> bool {
        self.styles.len() - self.kept > ADDS_BETWEEN_GCS.max(self.kept)
    }

    /// Repart d'une table vide. Rend de quoi renuméroter les cellules :
    /// chaque ancien index donne le nouveau, et garde son style.
    pub(crate) fn start_gc(&mut self) -> impl FnMut(&mut Self, u32) -> u32 + use<> {
        let old = std::mem::take(&mut self.styles);
        self.reset();
        let mut map = vec![u32::MAX; old.len()];
        move |table, i| match map.get_mut(i as usize) {
            Some(new) => {
                if *new == u32::MAX {
                    *new = table.intern(&old[i as usize]);
                }
                *new
            }
            None => 0,
        }
    }

    /// Fin du ménage commencé par [`start_gc`](Self::start_gc).
    pub(crate) fn end_gc(&mut self) {
        self.kept = self.styles.len();
    }

    /// Change à chaque [`reset`](Self::reset), jamais nulle.
    pub fn generation(&self) -> u32 {
        self.generation
    }
}

/// Les deux tables d'un écran.
#[derive(Debug, Default)]
pub struct Store {
    pub text: TextCache,
    pub styles: StyleTable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning() {
        let mut t = TextCache::default();
        let a = t.get_or_insert(&[0x65, 0x301]);
        assert_eq!(t.get_or_insert(&[0x65, 0x301]), a);
        assert_ne!(t.get_or_insert(&[0x65, 0x300]), a);
        assert_eq!(t.get(a), &[0x65, 0x301]);

        // Ménage : le texte sans cellule s'en va, l'autre change d'index.
        let b = t.get_or_insert(&[0x65, 0x300]);
        let mut cells = [Cell::default(); 2];
        cells[0].set_char('x' as u32);
        cells[1].set_text_index(b);
        t.collect(std::iter::once(&mut cells[..]));
        assert_eq!(t.len(), 1);
        assert_eq!(cells[0].single_char(), Some('x' as u32));
        assert_eq!(t.get(cells[1].text_index().unwrap()), &[0x65, 0x300]);

        let mut s = StyleTable::default();
        assert_eq!(s.intern(&CellStyle::default()), 0);
        let mut bold = CellStyle::default();
        bold.attrs.set_bold(true);
        let i = s.intern(&bold);
        assert_eq!((i, s.intern(&bold)), (1, 1));
        assert_eq!(s.get(i), &bold);
        let g = s.generation();
        s.reset();
        assert_eq!(s.len(), 1);
        assert_ne!(s.generation(), g);
    }
}
