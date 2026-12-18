//! Verrou figé dans le pilote graphique (MLG-698, voir [`crate::gel`]) : il se
//! remplace par lui-même, dessiné cette fois par le processeur.
//!
//! La session reste verrouillée tout du long : c'est Hyprland qui tient le
//! verrou, et il le garde quand son écran disparaît. Mais il refuse alors tout
//! autre écran, sauf si `misc.allow_session_lock_restore` est permis : permis
//! le temps de la relève, puis remis comme l'utilisateur l'a réglé.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hyprpanel_core::ipc;

/// Pose la relève : essais faits, puis `r` si l'option est à remettre.
const VARIABLE: &str = "HYPRDESK_LOCK_RELEVE";

/// Refus admis : Hyprland peut voir partir l'ancien écran après la demande
/// du nouveau.
const ESSAIS: u32 = 5;

static À_REMETTRE: AtomicBool = AtomicBool::new(false);

/// Une relève en cours, reçue de l'instance figée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relève {
    essais: u32,
    remettre: bool,
}

impl Relève {
    fn lire(v: &str) -> Option<Relève> {
        let (n, remettre) = match v.strip_suffix('r') {
            Some(n) => (n, true),
            None => (v, false),
        };
        Some(Relève {
            essais: n.parse().ok()?,
            remettre,
        })
    }

    fn écrire(self) -> String {
        format!("{}{}", self.essais, if self.remettre { "r" } else { "" })
    }

    /// L'essai suivant, s'il en reste un.
    fn suivante(self) -> Option<Relève> {
        (self.essais < ESSAIS).then_some(Relève {
            essais: self.essais + 1,
            ..self
        })
    }
}

/// À appeler au début du verrou : la relève en cours, s'il y en a une.
pub fn reçue() -> Option<Relève> {
    let r = Relève::lire(&std::env::var(VARIABLE).ok()?)?;
    À_REMETTRE.store(r.remettre, Ordering::Relaxed);
    Some(r)
}

/// Le nouvel écran est en place : l'option retrouve sa valeur. Hors du fil de
/// l'interface, une seule fois.
pub fn faite() {
    if À_REMETTRE.swap(false, Ordering::Relaxed) {
        let _ = std::thread::Builder::new()
            .name("hyprdesk-releve".into())
            .spawn(|| {
                if let Err(e) = permettre(false) {
                    super::pam::journal(&format!("hyprdesk lock : {e}"));
                }
            });
    }
}

/// Hyprland a refusé le nouvel écran : nouvel essai, tant qu'il en reste.
/// Ensuite l'option reste permise, pour qu'un verrou se lance d'une console.
pub fn refusée(r: Option<Relève>) {
    if let Some(suivante) = r.and_then(Relève::suivante) {
        std::thread::sleep(Duration::from_secs(1));
        remplacer(suivante);
    }
}

/// Surveille les appels du verrou au pilote graphique.
pub fn surveiller() {
    crate::gel::surveiller(|| {
        let msg = crate::i18n::tr(
            "hyprdesk lock : pilote graphique bloqué, l'écran de verrouillage est repris par le processeur",
        );
        eprintln!("{msg}");
        super::pam::journal(msg);
        let remettre = !permise();
        if remettre && let Err(e) = permettre(true) {
            super::pam::journal(&format!("hyprdesk lock : {e}"));
        }
        remplacer(Relève {
            essais: 1,
            remettre,
        });
    });
}

fn permise() -> bool {
    ipc::query_json("getoption misc:allow_session_lock_restore")
        .is_ok_and(|v| v["bool"].as_bool() == Some(true))
}

fn permettre(oui: bool) -> Result<(), ipc::IpcError> {
    ipc::eval(&format!(
        "hl.config({{ misc = {{ allow_session_lock_restore = {oui} }} }})"
    ))
    .map(|_| ())
}

/// Remplace le processus (`exec`) : même pid, même unité, et le noyau arrête
/// le fil bloqué. Ne revient que si c'est impossible.
fn remplacer(r: Relève) {
    use std::os::unix::process::CommandExt;
    let e = std::process::Command::new(crate::superviseur::programme())
        .args(std::env::args_os().skip(1))
        .env(VARIABLE, r.écrire())
        // Sans la carte : ce moteur-là ne peut pas rester bloqué.
        .env("ICED_BACKEND", "tiny-skia")
        .env_remove(crate::render::OWN_ENV)
        .exec();
    super::pam::journal(&format!("hyprdesk lock : exec : {e}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relève_transmise() {
        for r in [
            Relève {
                essais: 1,
                remettre: true,
            },
            Relève {
                essais: 4,
                remettre: false,
            },
        ] {
            assert_eq!(Relève::lire(&r.écrire()), Some(r));
        }
        assert_eq!(Relève::lire(""), None);
        assert_eq!(Relève::lire("r"), None);
        assert_eq!(Relève::lire("oui"), None);
    }

    #[test]
    fn essais_bornés() {
        let mut r = Relève {
            essais: 1,
            remettre: true,
        };
        let mut n = 1;
        while let Some(s) = r.suivante() {
            assert!(s.remettre, "l'option à remettre n'est pas oubliée");
            r = s;
            n += 1;
        }
        assert_eq!(n, ESSAIS);
    }
}
