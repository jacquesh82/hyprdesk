//! Module Coup d'œil (MLG-735) : l'aperçu des fichiers choisis dans HyprFiles
//! ou sur le bureau. Un seul : en grand ; plusieurs : une mosaïque. Ici la
//! logique, sans interface : d'où vient la sélection, et la grille.

use std::path::PathBuf;

/// Identifiant du widget.
pub const ID: &str = "quicklook";
/// Vignettes montrées au plus ; au-delà, leur nombre est dit.
pub const SHOWN: usize = 60;
/// Côté des images gardées pour une vignette, en pixels.
pub const TILE_PX: u32 = 480;
/// Côté en dessous duquel une vignette ne dit plus rien : la mosaïque défile.
pub const TILE_MIN: f32 = 110.0;

/// D'où vient la sélection montrée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Files,
    Desk,
}

/// La sélection montrée.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Selection {
    pub source: Source,
    /// Nombre d'éléments choisis (`paths` peut être tronquée).
    pub total: usize,
    pub paths: Vec<PathBuf>,
}

impl Selection {
    /// Une source dit sa sélection : la dernière qui choisit l'emporte, et
    /// une source qui se vide n'efface que la sienne. `true` si elle change.
    pub fn take(&mut self, source: Source, total: usize, mut paths: Vec<PathBuf>) -> bool {
        if paths.is_empty() && self.source != source {
            return false;
        }
        paths.truncate(SHOWN);
        let next = Selection {
            source,
            total: total.max(paths.len()),
            paths,
        };
        if *self == next {
            return false;
        }
        let same = self.paths == next.paths && self.total == next.total;
        *self = next;
        !same
    }
}

/// Mosaïque de `n` vignettes dans `w` × `h` : (colonnes, largeur, hauteur
/// d'une vignette). Toutes à l'écran si elles restent lisibles, au plus
/// grand ; sinon des vignettes au côté minimal, qui défilent.
pub fn grid(n: usize, w: f32, h: f32, gap: f32) -> (usize, f32, f32) {
    let n = n.max(1);
    let size = |cols: usize| {
        let rows = n.div_ceil(cols);
        (
            (w - gap * (cols as f32 - 1.0)) / cols as f32,
            (h - gap * (rows as f32 - 1.0)) / rows as f32,
        )
    };
    let best = (1..=n)
        .map(|c| (c, size(c)))
        .max_by(|a, b| a.1.0.min(a.1.1).total_cmp(&b.1.0.min(b.1.1)));
    if let Some((cols, (tw, th))) = best
        && tw.min(th) >= TILE_MIN
    {
        return (cols, tw, th);
    }
    let cols = (((w + gap) / (TILE_MIN + gap)).floor() as usize).clamp(1, n);
    let side = ((w - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
    (cols, side, side.clamp(TILE_MIN, 1.4 * TILE_MIN))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_derniere_source_qui_choisit_l_emporte() {
        let p = |s: &str| vec![PathBuf::from(s)];
        let mut sel = Selection::default();
        assert!(sel.take(Source::Files, 1, p("/a")));
        assert!(!sel.take(Source::Files, 1, p("/a")), "inchangée");
        assert!(
            !sel.take(Source::Desk, 0, vec![]),
            "le bureau vide n'efface pas HyprFiles"
        );
        assert!(sel.take(Source::Desk, 1, p("/b")));
        assert!(!sel.take(Source::Files, 0, vec![]));
        assert_eq!(sel.paths, p("/b"));
        assert!(sel.take(Source::Desk, 0, vec![]));
        assert!(sel.paths.is_empty());
        // Trop de fichiers : les premiers, et leur vrai nombre.
        let many = (0..200).map(|i| format!("/{i}").into()).collect();
        assert!(sel.take(Source::Files, 900, many));
        assert_eq!((sel.paths.len(), sel.total), (SHOWN, 900));
    }

    #[test]
    fn mosaique_a_la_taille_de_la_zone() {
        // Deux côte à côte en largeur, l'une sur l'autre en hauteur.
        assert_eq!(grid(2, 700.0, 300.0, 10.0).0, 2);
        assert_eq!(grid(2, 300.0, 700.0, 10.0).0, 1);
        for n in 1..=SHOWN {
            let (cols, w, h) = grid(n, 600.0, 320.0, 10.0);
            assert!((1..=n).contains(&cols) && w >= TILE_MIN.min(600.0) && h >= TILE_MIN);
            assert!(cols as f32 * w + (cols as f32 - 1.0) * 10.0 <= 600.5);
        }
        // Une zone minuscule ne donne ni zéro colonne ni taille négative.
        let (cols, w, h) = grid(5, 40.0, 20.0, 10.0);
        assert!(cols == 1 && w > 0.0 && h > 0.0);
    }
}
