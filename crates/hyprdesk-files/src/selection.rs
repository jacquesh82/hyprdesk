//! Sélection d'objets dans une suite ordonnée (vue de HyprFiles, icônes du
//! bureau dans l'ordre de la grille).
//!
//! - clic : l'objet seul, il devient l'ancre ;
//! - Ctrl+clic : l'objet entre ou sort de la sélection, il devient l'ancre ;
//! - Maj+clic : tout ce qui va de l'ancre à l'objet, à la place de la
//!   sélection ; Ctrl+Maj+clic : en plus de la sélection ;
//! - lasso : les objets couverts, ajoutés à la sélection d'avant le lasso
//!   quand Ctrl ou Maj sont tenus.
//!
//! Le curseur (objet courant, celui des flèches) suit le dernier clic.

use std::collections::HashSet;
use std::hash::Hash;

/// Ce que la sélection garde : les objets choisis, l'ancre de Maj+clic et
/// le curseur, en rangs dans la suite.
#[derive(Debug, Clone)]
pub struct Selection<K> {
    pub selected: HashSet<K>,
    pub anchor: Option<usize>,
    pub cursor: Option<usize>,
}

impl<K> Default for Selection<K> {
    fn default() -> Self {
        Self {
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
        }
    }
}

impl<K: Clone + Eq + Hash> Selection<K> {
    /// Clic sur l'objet de rang `index` de `items` : `extend` pour Maj,
    /// `toggle` pour Ctrl.
    pub fn click(&mut self, items: &[K], index: usize, extend: bool, toggle: bool) {
        click(
            items,
            K::clone,
            index,
            extend,
            toggle,
            &mut self.selected,
            &mut self.anchor,
        );
        if index < items.len() {
            self.cursor = Some(index);
        }
    }

    /// Tout sélectionner ; le curseur et l'ancre restent où ils sont.
    pub fn all(&mut self, items: &[K]) {
        self.selected = items.iter().cloned().collect();
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
    }

    pub fn contains(&self, key: &K) -> bool {
        self.selected.contains(key)
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// Objets choisis dans l'ordre de `items`.
    pub fn ordered<'a>(&self, items: &'a [K]) -> Vec<&'a K> {
        items
            .iter()
            .filter(|key| self.selected.contains(key))
            .collect()
    }

    /// Les objets ont changé (dossier relu, icônes réordonnées) : ceux qui
    /// ont disparu quittent la sélection ; ancre et curseur au-delà de la
    /// suite tombent.
    pub fn retain(&mut self, items: &[K]) {
        let present: HashSet<&K> = items.iter().collect();
        self.selected.retain(|key| present.contains(key));
        self.anchor = self.anchor.filter(|&i| i < items.len());
        self.cursor = self.cursor.filter(|&i| i < items.len());
    }
}

/// La règle du clic, sur les parties d'une sélection rangées ailleurs (la
/// vue de HyprFiles garde les siennes dans sa tranche) ; `key` donne la clé
/// d'un objet (son chemin, son identifiant).
pub fn click<T, K: Eq + Hash>(
    items: &[T],
    key: impl Fn(&T) -> K,
    index: usize,
    extend: bool,
    toggle: bool,
    selected: &mut HashSet<K>,
    anchor: &mut Option<usize>,
) {
    let Some(item) = items.get(index) else {
        return;
    };
    if extend {
        if !toggle {
            selected.clear();
        }
        let from = anchor.unwrap_or(index).min(items.len() - 1);
        selected.extend(items[index.min(from)..=index.max(from)].iter().map(&key));
    } else if toggle {
        let k = key(item);
        if !selected.remove(&k) {
            selected.insert(k);
        }
        *anchor = Some(index);
    } else {
        selected.clear();
        selected.insert(key(item));
        *anchor = Some(index);
    }
}

/// Sélection d'un lasso : les objets couverts, plus `base` (la sélection
/// d'avant le lasso) quand Ctrl ou Maj étaient tenus à l'appui.
pub fn lasso<K: Clone + Eq + Hash>(
    base: Option<&HashSet<K>>,
    hits: impl IntoIterator<Item = K>,
) -> HashSet<K> {
    let mut selected = base.cloned().unwrap_or_default();
    selected.extend(hits);
    selected
}

/// Appui simple sur un objet déjà pris dans une sélection de plusieurs : la
/// sélection reste entière pour être glissée ; relâché sans glisser, elle
/// se réduit à lui (`collapse`).
pub fn keeps_for_drag<K: Eq + Hash>(selected: &HashSet<K>, key: &K, plain: bool) -> bool {
    plain && selected.len() > 1 && selected.contains(key)
}
