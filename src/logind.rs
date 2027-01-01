//! Veille, extinction et inhibiteurs par `org.freedesktop.login1` (MLG-625).
//!
//! systemd-logind et elogind servent la même interface sur le bus système :
//! le même code sert donc avec systemd, OpenRC et les autres. `systemctl
//! suspend` et `systemd-inhibit` n'existent que dans le paquet systemd.

use std::borrow::Cow;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::bus::{self, Activation, Bus, Cible};

const MANAGER: Cible<'static> = Cible {
    nom: "org.freedesktop.login1",
    chemin: "/org/freedesktop/login1",
    iface: "org.freedesktop.login1.Manager",
};

/// Attente au plus d'un geste : polkit peut demander un mot de passe, et
/// elogind ne répond qu'au réveil.
const DÉLAI_GESTE: Duration = Duration::from_secs(120);

/// Un geste d'énergie de la machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Énergie {
    Veille,
    Hibernation,
    VeilleHybride,
    VeillePuisHibernation,
    Redémarrage,
    Extinction,
    Arrêt,
}

impl Énergie {
    pub const TOUTES: [Énergie; 7] = [
        Énergie::Veille,
        Énergie::Hibernation,
        Énergie::VeilleHybride,
        Énergie::VeillePuisHibernation,
        Énergie::Redémarrage,
        Énergie::Extinction,
        Énergie::Arrêt,
    ];

    /// Le mot de `hyprdesk power`, celui de `systemctl` et de logind.conf.
    pub fn id(self) -> &'static str {
        match self {
            Énergie::Veille => "suspend",
            Énergie::Hibernation => "hibernate",
            Énergie::VeilleHybride => "hybrid-sleep",
            Énergie::VeillePuisHibernation => "suspend-then-hibernate",
            Énergie::Redémarrage => "reboot",
            Énergie::Extinction => "poweroff",
            Énergie::Arrêt => "halt",
        }
    }

    pub fn from_id(id: &str) -> Option<Énergie> {
        // `sleep` : le mot de logind.conf pour « la veille qui convient ».
        if id == "sleep" {
            return Some(Énergie::Veille);
        }
        Énergie::TOUTES.into_iter().find(|e| e.id() == id)
    }

    fn méthode(self) -> &'static str {
        match self {
            Énergie::Veille => "Suspend",
            Énergie::Hibernation => "Hibernate",
            Énergie::VeilleHybride => "HybridSleep",
            Énergie::VeillePuisHibernation => "SuspendThenHibernate",
            Énergie::Redémarrage => "Reboot",
            Énergie::Extinction => "PowerOff",
            Énergie::Arrêt => "Halt",
        }
    }

    /// Ferme la session : à confirmer avant de lancer.
    pub fn ferme_la_session(self) -> bool {
        matches!(
            self,
            Énergie::Redémarrage | Énergie::Extinction | Énergie::Arrêt
        )
    }

    /// Demande le geste à logind (bloquant). polkit peut demander un mot de
    /// passe, par l'agent de la session.
    pub fn lancer(self) -> Result<(), String> {
        bus::appeler_sous(
            DÉLAI_GESTE,
            Bus::Système,
            Activation::Permise,
            MANAGER,
            self.méthode(),
            &true,
        )
    }
}

/// Le geste que lance une commande : `hyprdesk power suspend`, ou l'ancienne
/// forme `systemctl suspend`, gardée dans les réglages de l'utilisateur.
pub fn geste_de(commande: &str) -> Option<Énergie> {
    let mut mots = commande.split_whitespace();
    let geste = match (mots.next()?, mots.next()?) {
        ("systemctl", g) => g,
        ("hyprdesk" | "kinesis_desktop", "power") => mots.next()?,
        _ => return None,
    };
    mots.next().is_none().then(|| Énergie::from_id(geste))?
}

/// La commande shell du geste, par le programme hyprdesk en place (pas
/// forcément dans le PATH de qui la lance : hypridle, Hyprland).
pub fn commande(e: Énergie) -> String {
    let exe = crate::companion::programme_du_bureau()
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| "hyprdesk".into());
    format!(
        "{} power {}",
        crate::launch::sh_quote(&exe.to_string_lossy()),
        e.id()
    )
}

/// `commande` telle quelle, sauf un geste d'énergie ([`geste_de`]) : sa
/// forme qui marche partout.
pub fn commande_portable(cmd: &str) -> Cow<'_, str> {
    match geste_de(cmd) {
        Some(e) => Cow::Owned(commande(e)),
        None => Cow::Borrowed(cmd),
    }
}

/// `hyprdesk power <geste>`.
pub fn run(args: &[String]) -> Result<String, String> {
    let geste = match args {
        [g] => Énergie::from_id(g),
        _ => None,
    };
    let Some(geste) = geste else {
        let tous: Vec<&str> = Énergie::TOUTES.iter().map(|e| e.id()).collect();
        return Err(format!("hyprdesk power <{}>", tous.join("|")));
    };
    geste.lancer().map(|_| String::new())
}

/// Un inhibiteur tenu : logind le garde tant que ce descripteur est ouvert.
/// Il tombe donc avec le processus, même tué, sans rien laisser derrière.
#[derive(Debug)]
pub struct Retenue(OwnedFd);

impl Retenue {
    /// logind le tient-il toujours ? Il ferme l'autre bout s'il s'arrête.
    pub fn tient(&self) -> bool {
        let mut p = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: 0,
            revents: 0,
        };
        // SAFETY : un seul pollfd, valide le temps de l'appel ; sans attente.
        let n = unsafe { libc::poll(&mut p, 1, 0) };
        n == 0 || (n > 0 && p.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) == 0)
    }
}

/// Retient `quoi` (`idle`, `sleep`, `handle-lid-switch`, séparés par `:`)
/// jusqu'à ce que la [`Retenue`] soit lâchée.
pub fn retenir(quoi: &str, qui: &str, pourquoi: &str) -> Result<Retenue, String> {
    // Les tests ne retiennent pas la veille du poste qui les lance.
    if cfg!(test) {
        return std::fs::File::open("/dev/null")
            .map(|f| Retenue(f.into()))
            .map_err(|e| e.to_string());
    }
    demander(quoi, qui, pourquoi)
}

fn demander(quoi: &str, qui: &str, pourquoi: &str) -> Result<Retenue, String> {
    bus::appeler::<_, zbus::zvariant::OwnedFd>(
        Bus::Système,
        Activation::Permise,
        MANAGER,
        "Inhibit",
        &(quoi, qui, pourquoi, "block"),
    )
    .map(|fd| Retenue(fd.into()))
}

/// Attente avant de vérifier qu'une [`Garde`] tient toujours.
const REPRISE: Duration = Duration::from_secs(10);

/// Un inhibiteur que le démon veut ou ne veut plus, au fil de ses réglages et
/// de la lecture. Un fil le prend et le reprend si logind redémarre ; sans
/// inhibiteur voulu, aucun fil. [`Garde::vouloir`] ne bloque pas : le bus
/// n'est jamais appelé depuis l'interface.
pub struct Garde {
    quoi: &'static str,
    pourquoi: &'static str,
    état: Mutex<ÉtatGarde>,
    signal: Condvar,
}

struct ÉtatGarde {
    voulu: bool,
    fil: bool,
}

impl Garde {
    pub const fn new(quoi: &'static str, pourquoi: &'static str) -> Garde {
        Garde {
            quoi,
            pourquoi,
            état: Mutex::new(ÉtatGarde {
                voulu: false,
                fil: false,
            }),
            signal: Condvar::new(),
        }
    }

    pub fn vouloir(&'static self, voulu: bool) {
        let mut état = self.état.lock().unwrap_or_else(PoisonError::into_inner);
        if état.voulu == voulu {
            return;
        }
        état.voulu = voulu;
        self.signal.notify_all();
        if voulu && !état.fil {
            let fil = std::thread::Builder::new()
                .name("inhibiteur".into())
                .spawn(move || self.tenir());
            état.fil = fil.is_ok();
            if let Err(e) = fil {
                // Redemandé au prochain appel.
                état.voulu = false;
                tracing::warn!("logind : {} : {e}", self.quoi);
            }
        }
    }

    /// Le fil : tient l'inhibiteur tant qu'il est voulu.
    fn tenir(&self) {
        let mut retenue: Option<Retenue> = None;
        let mut échec_dit = false;
        let mut état = self.état.lock().unwrap_or_else(PoisonError::into_inner);
        while état.voulu {
            if !retenue.as_ref().is_some_and(Retenue::tient) {
                drop(état);
                retenue = match retenir(self.quoi, "hyprdesk", self.pourquoi) {
                    Ok(r) => {
                        échec_dit = false;
                        Some(r)
                    }
                    Err(e) => {
                        if !échec_dit {
                            tracing::warn!("logind : {} : {e}", self.quoi);
                        }
                        échec_dit = true;
                        None
                    }
                };
                état = self.état.lock().unwrap_or_else(PoisonError::into_inner);
                // Plus voulu pendant l'appel : le signal est déjà passé.
                if !état.voulu {
                    break;
                }
            }
            état = self
                .signal
                .wait_timeout(état, REPRISE)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        état.fil = false;
    }
}

/// Une propriété texte de logind (`HandleLidSwitch`…).
pub fn réglage(nom: &str) -> Option<String> {
    bus::propriété(Bus::Système, Activation::Permise, MANAGER, nom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestes_reconnus() {
        for e in Énergie::TOUTES {
            assert_eq!(Énergie::from_id(e.id()), Some(e));
            assert_eq!(geste_de(&format!("systemctl {}", e.id())), Some(e));
            assert_eq!(geste_de(&format!(" hyprdesk  power {} ", e.id())), Some(e));
        }
        assert_eq!(Énergie::from_id("sleep"), Some(Énergie::Veille));
        // Le reste n'est pas touché : autre geste, options, suite de commandes.
        for c in [
            "systemctl",
            "systemctl --user restart x",
            "systemctl restart cups",
            "systemctl suspend -i",
            "systemctl suspend && echo",
            "hyprdesk lock",
            "hyprdesk power",
            "",
        ] {
            assert_eq!(geste_de(c), None, "{c}");
            assert_eq!(commande_portable(c), c);
        }
    }

    #[test]
    fn commande_portable_des_anciens_réglages() {
        let c = commande_portable("systemctl poweroff");
        assert!(
            c.ends_with(" power poweroff") && !c.contains("systemctl"),
            "{c}"
        );
        assert_eq!(c, commande_portable("hyprdesk power poweroff"));
    }

    #[test]
    fn seuls_les_gestes_lourds_ferment_la_session() {
        assert!(Énergie::Extinction.ferme_la_session());
        assert!(Énergie::Redémarrage.ferme_la_session());
        assert!(!Énergie::Veille.ferme_la_session());
        assert!(!Énergie::Hibernation.ferme_la_session());
    }

    #[test]
    fn retenue_perdue_quand_l_autre_bout_ferme() {
        let mut bouts = [0; 2];
        // SAFETY : deux descripteurs rendus par pipe, pris en charge aussitôt.
        let (lire, écrire) = unsafe {
            use std::os::fd::FromRawFd;
            assert_eq!(libc::pipe(bouts.as_mut_ptr()), 0);
            (
                OwnedFd::from_raw_fd(bouts[0]),
                OwnedFd::from_raw_fd(bouts[1]),
            )
        };
        let r = Retenue(écrire);
        assert!(r.tient());
        drop(lire);
        assert!(!r.tient());
    }

    #[test]
    fn garde_sans_fil_quand_rien_n_est_voulu() {
        static GARDE: Garde = Garde::new("idle", "essai");
        let fil = || GARDE.état.lock().unwrap().fil;
        assert!(!fil());
        GARDE.vouloir(true);
        assert!(fil());
        // Voulu de nouveau avant que le fil ait fini : un seul fil, en vie.
        GARDE.vouloir(false);
        GARDE.vouloir(true);
        assert!(fil());
        GARDE.vouloir(false);
        for _ in 0..200 {
            if !fil() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("le fil reste");
    }

    /// logind factice : les gestes reçus, et l'autre bout des inhibiteurs.
    #[derive(Default, Clone)]
    struct Factice {
        gestes: std::sync::Arc<Mutex<Vec<String>>>,
        bouts: std::sync::Arc<Mutex<Vec<OwnedFd>>>,
    }

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl Factice {
        fn suspend(&self, interactive: bool) {
            self.gestes
                .lock()
                .unwrap()
                .push(format!("suspend {interactive}"));
        }

        fn power_off(&self, _interactive: bool) -> zbus::fdo::Result<()> {
            Err(zbus::fdo::Error::AccessDenied("refusé".into()))
        }

        fn inhibit(
            &self,
            quoi: &str,
            qui: &str,
            pourquoi: &str,
            mode: &str,
        ) -> zbus::zvariant::OwnedFd {
            self.gestes
                .lock()
                .unwrap()
                .push(format!("inhibit {quoi}|{qui}|{pourquoi}|{mode}"));
            let mut bouts = [0; 2];
            // SAFETY : deux descripteurs rendus par pipe, pris en charge aussitôt.
            let (lire, écrire) = unsafe {
                use std::os::fd::FromRawFd;
                assert_eq!(libc::pipe(bouts.as_mut_ptr()), 0);
                (
                    OwnedFd::from_raw_fd(bouts[0]),
                    OwnedFd::from_raw_fd(bouts[1]),
                )
            };
            self.bouts.lock().unwrap().push(lire);
            écrire.into()
        }

        #[zbus(property)]
        fn handle_lid_switch(&self) -> String {
            "suspend".into()
        }
    }

    /// Les vrais appels, contre un logind factice. Le bus « système » doit
    /// être le bus privé de l'essai : jamais la veille du poste.
    #[test]
    #[ignore = "bus privé : scripts/verify.sh"]
    fn logind_factice_sur_le_bus() {
        let session = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
        assert_eq!(
            std::env::var("DBUS_SYSTEM_BUS_ADDRESS").ok().as_deref(),
            Some(session.as_str()),
            "bus système non isolé"
        );
        let factice = Factice::default();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _conn = rt.block_on(async {
            zbus::connection::Builder::system()
                .unwrap()
                .name(MANAGER.nom)
                .unwrap()
                .serve_at(MANAGER.chemin, factice.clone())
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        Énergie::Veille.lancer().unwrap();
        let refus = Énergie::Extinction.lancer().unwrap_err();
        assert!(refus.contains("refusé"), "{refus}");
        assert_eq!(réglage("HandleLidSwitch").as_deref(), Some("suspend"));
        let r = demander("idle:sleep", "essai", "vidéo").unwrap();
        assert!(r.tient());
        // logind s'arrête : l'autre bout se ferme.
        factice.bouts.lock().unwrap().clear();
        assert!(!r.tient());
        assert_eq!(
            *factice.gestes.lock().unwrap(),
            ["suspend true", "inhibit idle:sleep|essai|vidéo|block"]
        );
    }

    #[test]
    fn mauvais_usage_dit_les_gestes() {
        let e = run(&["dormir".into()]).unwrap_err();
        assert!(e.contains("suspend") && e.contains("poweroff"), "{e}");
        assert!(run(&[]).is_err());
    }
}
