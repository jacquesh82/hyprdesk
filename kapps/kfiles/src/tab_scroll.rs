//! Défilement de la barre d'onglets jusqu'à l'onglet ouvert.
//!
//! Les mesures sont lues dans la barre elle-même : la largeur de la fenêtre,
//! des blocs et du texte n'ont pas à être recalculées ici.

use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        self, Id, Operation,
        operation::{Outcome, Scrollable, scrollable::AbsoluteOffset},
    },
    window,
};

/// Écart entre deux onglets.
pub const GAP: f32 = 3.;
/// Ce qui dépasse de l'onglet voisin : il y en a d'autres de ce côté.
const PEEK: f32 = 24.;

pub fn strip_id(id: window::Id, pane: usize) -> String {
    format!("scout-tabs-{id}-{pane}")
}

/// Montre l'onglet `index` sur `count`, sans rien bouger s'il est visible.
pub fn reveal<T: Send + 'static>(
    id: window::Id,
    pane: usize,
    index: usize,
    count: usize,
) -> Task<T> {
    widget::operate(Reveal {
        strip: Id::from(strip_id(id, pane)),
        index,
        count,
    })
    .discard()
}

struct Reveal {
    strip: Id,
    index: usize,
    count: usize,
}

impl Operation<()> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id != Some(&self.strip) {
            return;
        }
        let x = offset(
            translation.x,
            bounds.width,
            content.width,
            self.index,
            self.count,
        );
        if x != translation.x {
            state.scroll_to(AbsoluteOffset {
                x: Some(x),
                y: None,
            });
        }
    }

    fn finish(&self) -> Outcome<()> {
        Outcome::None
    }
}

/// Décalage qui montre l'onglet ; ils ont tous la même largeur.
fn offset(current: f32, visible: f32, content: f32, index: usize, count: usize) -> f32 {
    let most = content - visible;
    if most <= 0. || count == 0 {
        return 0.;
    }
    let pitch = (content + GAP) / count as f32;
    let left = index as f32 * pitch;
    let right = left + pitch - GAP;
    let x = if left < current {
        left - PEEK
    } else if right > current + visible {
        right - visible + PEEK
    } else {
        current
    };
    x.clamp(0., most)
}

#[cfg(test)]
mod tests {
    use super::offset;

    /// Dix onglets de 97 et leurs écarts de 3 : un tous les 100.
    const CONTENT: f32 = 997.;

    #[test]
    fn l_onglet_ouvert_se_montre_sans_bouger_plus_que_necessaire() {
        let at = |current, index| offset(current, 400., CONTENT, index, 10);
        // Déjà visible.
        assert_eq!(at(0., 2), 0.);
        assert_eq!(at(250., 4), 250.);
        // À droite, à gauche : un bout du voisin dépasse.
        assert_eq!(at(0., 5), 221.);
        assert_eq!(at(500., 3), 276.);
        // Aux deux bouts, rien au-delà.
        assert_eq!(at(0., 9), CONTENT - 400.);
        assert_eq!(at(500., 0), 0.);
        // Tout tient.
        assert_eq!(offset(30., 1200., CONTENT, 9, 10), 0.);
    }
}
