//! Programme ouvert depuis le plein bureau : sa fenêtre passe au premier
//! plan, la souris dessus.
//!
//! Sans cela la souris reste sur l'icône cliquée : avec le focus qui suit la
//! souris, le premier mouvement rend le clavier à la fenêtre du dessous. Une
//! application déjà ouverte n'ouvre pas de fenêtre, elle demande l'attention
//! de la sienne : c'est celle-là qui vient devant.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// Temps laissé à l'application pour montrer sa fenêtre.
const WAIT: Duration = Duration::from_secs(20);
/// Temps laissé à une seconde fenêtre (écran de démarrage, puis la vraie).
const FOLLOW: Duration = Duration::from_secs(4);

/// Lancement en attente de sa fenêtre.
#[derive(Default)]
pub(super) struct LaunchFront(Cell<Option<Instant>>);

impl LaunchFront {
    /// Une commande part du bureau.
    pub fn arm(&self, now: Instant) {
        self.0.set(Some(now + WAIT));
    }

    /// Une fenêtre vient-elle d'un lancement récent ? Les suivantes n'ont
    /// plus que quelques secondes pour en être aussi.
    pub fn take(&self, now: Instant) -> bool {
        match self.0.get() {
            Some(until) if now <= until => {
                self.0.set(Some(until.min(now + FOLLOW)));
                true
            }
            _ => {
                self.0.set(None);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_fenetre_du_lancement_et_elle_seule() {
        let (f, t) = (LaunchFront::default(), Instant::now());
        let s = Duration::from_secs;
        assert!(!f.take(t), "rien de lancé");
        f.arm(t);
        assert!(f.take(t + s(10)), "application lente");
        assert!(f.take(t + s(12)), "après son écran de démarrage");
        assert!(!f.take(t + s(17)), "une fenêtre sans rapport");
        f.arm(t);
        assert!(!f.take(t + s(21)), "trop tard");
    }
}
