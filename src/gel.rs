//! Démon figé dans le pilote graphique (MLG-687).
//!
//! Au réveil d'une veille, le pilote NVIDIA peut perdre un travail confié à la
//! carte ; wgpu attend alors sa fin sans limite avant de refaire une surface.
//! Le fil d'affichage ne revient jamais : barre, dock et Panorama figés,
//! `hyprdesk restart` sans effet. Le contexte graphique étant perdu, seul un
//! nouveau processus répare : un fil à part s'en aperçoit et termine le démon,
//! que le superviseur relance. L'écran de verrouillage se surveille de même
//! et se remplace lui-même (`crate::lock::releve`).

use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::control::{EXIT_CODE, EXIT_REASON};

const PAS: Duration = Duration::from_secs(1);

/// Tours de [`PAS`] dans un même appel avant de conclure au gel. Un dessin
/// qui échoue rend la main en 3 s au plus (attentes d'une seconde).
const PATIENCE: u32 = 8;

/// Délai laissé à un arrêt demandé pour tout remettre en place.
const ARRÊT: Duration = Duration::from_secs(15);

/// Compte les tours passés dans un même appel au pilote. Des tours et non une
/// heure : un démon suspendu un moment (débogueur, cgroup gelé) n'est pas figé.
#[derive(Default)]
struct Guet {
    appel: Option<u64>,
    tours: u32,
}

impl Guet {
    /// Vrai quand le même appel dure depuis trop longtemps.
    fn tour(&mut self, appel: Option<u64>) -> bool {
        if appel.is_none() || appel != self.appel {
            *self = Guet { appel, tours: 0 };
            return false;
        }
        self.tours += 1;
        self.tours >= PATIENCE
    }
}

/// Surveille les appels au pilote graphique, pour la vie du processus ;
/// `figé` répare, et n'est rappelé que si le même appel dure encore.
pub fn surveiller(figé: fn()) {
    lancer(move || {
        let mut guet = Guet::default();
        loop {
            std::thread::sleep(PAS);
            if guet.tour(iced_layershell::watch::running_call()) {
                figé();
                guet = Guet::default();
            }
        }
    });
}

/// Surveille le démon : figé, il se termine et se fait relancer.
pub fn surveiller_démon() {
    surveiller(|| {
        tracing::error!(
            "{}",
            crate::i18n::tr(
                "pilote graphique bloqué : hyprdesk se relance pour rétablir l'affichage"
            )
        );
        finir();
    });
}

/// Un arrêt demandé aboutit toujours, même si l'affichage ne répond plus.
pub fn borner_arrêt() {
    lancer(|| {
        std::thread::sleep(ARRÊT);
        tracing::error!(
            "{}",
            crate::i18n::tr("l'affichage ne répond pas à la demande d'arrêt : arrêt forcé")
        );
        finir();
    });
}

fn lancer(tâche: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new()
        .name("hyprdesk-gel".into())
        .spawn(tâche)
    {
        tracing::warn!("hyprdesk-gel : {e}");
    }
}

/// Termine le processus sans attendre le fil d'affichage.
fn finir() -> ! {
    // `try_lock` : le fil bloqué ne doit pas retenir celui-ci.
    let voulu = EXIT_REASON.try_lock().is_ok_and(|r| r.is_some());
    let code = if voulu {
        i32::from(EXIT_CODE.load(Ordering::Relaxed))
    } else {
        // Démon lancé à la main : personne d'autre ne le relancera.
        if !crate::superviseur::présent()
            && let Err(e) = crate::render::start_replacement()
        {
            tracing::error!("hyprdesk-gel : {e}");
        }
        libc::EXIT_FAILURE
    };
    // SAFETY : `_exit` n'a pas de précondition. Pas `exit` : ses fonctions de
    // fin passent par le pilote bloqué.
    unsafe { libc::_exit(code) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seul_un_meme_appel_qui_dure_est_un_gel() {
        let mut g = Guet::default();
        // Au repos, jamais.
        assert!((0..100).all(|_| !g.tour(None)));
        // Des échecs d'une seconde qui se suivent (MLG-588) : des appels différents.
        assert!((0..100).all(|n| !g.tour(Some(2 * n + 1))));
        // Le même appel, sans fin.
        let mut g = Guet::default();
        assert!((0..PATIENCE).all(|_| !g.tour(Some(7))));
        assert!(g.tour(Some(7)));
        // Rendu juste à temps : le compte repart de zéro.
        let mut g = Guet::default();
        assert!((0..PATIENCE).all(|_| !g.tour(Some(7))));
        assert!(!g.tour(None));
        assert!(!g.tour(Some(9)));
    }
}
