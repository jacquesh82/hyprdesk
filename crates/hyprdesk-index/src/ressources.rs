//! Consommation du démon d'index : le réglage `index.resources` (MLG-465).
//!
//! Un parcours complet d'un home de plusieurs centaines de milliers de
//! fichiers occupe les disques et plusieurs cœurs pendant des minutes. Trois
//! profils bornent ce coût :
//!
//! | profil    | fils du parcours        | processeur | disque (ioprio)     | rythme                  |
//! |-----------|-------------------------|------------|---------------------|-------------------------|
//! | `minimal` | 1                       | nice 19    | classe idle         | ≈ ¼ de cœur au plus     |
//! | `low`     | moitié des cœurs, ≤ 4   | nice 10    | best effort, 7      | libre                   |
//! | `normal`  | auto (≤ 12, `ignore`)   | nice 0     | best effort, 4      | libre                   |
//!
//! `low` est le défaut. Le démon applique lui-même sa priorité au démarrage,
//! avant de lancer ses fils (sous Linux, nice et ioprio sont par fil et se
//! transmettent aux fils créés ensuite) : un `hyprdesk-index` lancé à la
//! main suit donc le même réglage que celui lancé par hyprdesk.
//!
//! Ces priorités ne bornent pas la consommation : le cgroup du démon porte
//! en plus un plafond processeur tenu par le noyau ([`crate::cgroup`],
//! MLG-522).

use std::time::{Duration, Instant};

/// Profil de consommation du démon d'index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ressources {
    /// Un seul fil, priorité la plus basse, disque seulement quand il est
    /// libre, et des pauses : le parcours prend au plus un quart d'un cœur.
    Minimal,
    /// Priorité basse et la moitié des cœurs (4 au plus) : le défaut.
    #[default]
    Low,
    /// Priorité normale et tous les fils du moteur : le scan le plus court.
    Normal,
}

/// Entrées traitées entre deux mesures du rythme.
const LOT: u32 = 256;

impl Ressources {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "minimal" | "min" | "minimum" => Ressources::Minimal,
            "low" | "bas" | "basse" | "reduit" | "réduit" => Ressources::Low,
            "normal" | "normale" | "max" | "full" => Ressources::Normal,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Ressources::Minimal => "minimal",
            Ressources::Low => "low",
            Ressources::Normal => "normal",
        }
    }

    pub const TOUS: [Ressources; 3] = [Ressources::Minimal, Ressources::Low, Ressources::Normal];

    /// Fils du parcours parallèle pour `coeurs` processeurs ; 0 laisse le
    /// moteur choisir (`ignore` : autant que de cœurs, 12 au plus).
    pub fn fils(self, coeurs: usize) -> usize {
        match self {
            Ressources::Minimal => 1,
            Ressources::Low => (coeurs / 2).clamp(1, 4),
            Ressources::Normal => 0,
        }
    }

    /// Fils du runtime qui sert la socket.
    pub fn fils_service(self) -> usize {
        match self {
            Ressources::Minimal => 1,
            _ => 2,
        }
    }

    /// Valeur nice du démon.
    pub fn nice(self) -> i32 {
        match self {
            Ressources::Minimal => 19,
            Ressources::Low => 10,
            Ressources::Normal => 0,
        }
    }

    /// Priorité d'E/S au format `ioprio_set` : classe << 13 | niveau.
    pub fn ioprio(self) -> libc::c_long {
        const CLASSE_BE: libc::c_long = 2;
        const CLASSE_IDLE: libc::c_long = 3;
        match self {
            Ressources::Minimal => CLASSE_IDLE << 13,
            Ressources::Low => (CLASSE_BE << 13) | 7,
            Ressources::Normal => (CLASSE_BE << 13) | 4,
        }
    }

    /// Pause par unité de travail : 3 → le parcours dort trois fois le temps
    /// qu'il travaille (25 % d'un cœur) ; 0 → pas de pause.
    pub fn pause_par_travail(self) -> u32 {
        match self {
            Ressources::Minimal => 3,
            _ => 0,
        }
    }

    /// Fils du parcours sur cette machine.
    pub fn fils_ici(self) -> usize {
        let coeurs = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        self.fils(coeurs)
    }

    /// Applique nice et classe d'E/S au fil courant ; à appeler avant de
    /// lancer les autres, qui en héritent. Un échec (nice plus bas que
    /// l'actuel sans le droit de le baisser) laisse la priorité en place.
    pub fn appliquer_priorite(self) {
        const IOPRIO_WHO_PROCESS: libc::c_long = 1;
        // SAFETY : appels sans pointeur, sur le fil courant.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, 0, self.nice());
            libc::syscall(
                libc::SYS_ioprio_set,
                IOPRIO_WHO_PROCESS,
                0 as libc::c_long,
                self.ioprio(),
            );
        }
    }
}

/// Rythme d'un fil de parcours : toutes les [`LOT`] entrées, une pause
/// proportionnelle au temps de travail du lot. Sans pause prévue par le
/// profil, `tic` ne coûte qu'un test.
#[derive(Debug)]
pub struct Rythme {
    ratio: u32,
    compte: u32,
    debut: Instant,
}

impl Rythme {
    pub fn new(r: Ressources) -> Self {
        Self {
            ratio: r.pause_par_travail(),
            compte: 0,
            debut: Instant::now(),
        }
    }

    /// Une entrée traitée ; dort si le lot est complet.
    pub fn tic(&mut self) {
        if let Some(p) = self.pause_due() {
            std::thread::sleep(p);
            self.debut = Instant::now();
        }
    }

    /// Pause due après cette entrée (lot complet), sans dormir.
    fn pause_due(&mut self) -> Option<Duration> {
        if self.ratio == 0 {
            return None;
        }
        self.compte += 1;
        if self.compte < LOT {
            return None;
        }
        self.compte = 0;
        // borne haute : un lot ralenti par un disque lent ne fige pas le fil
        let travail = self.debut.elapsed().min(Duration::from_secs(1));
        Some(travail * self.ratio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_et_alias() {
        for r in Ressources::TOUS {
            assert_eq!(Ressources::parse(r.as_str()), Some(r));
        }
        assert_eq!(Ressources::parse(" Minimal "), Some(Ressources::Minimal));
        assert_eq!(Ressources::parse("réduit"), Some(Ressources::Low));
        assert_eq!(Ressources::parse("turbo"), None);
        assert_eq!(Ressources::default(), Ressources::Low);
    }

    #[test]
    fn fils_par_profil() {
        assert_eq!(Ressources::Minimal.fils(16), 1);
        assert_eq!(Ressources::Low.fils(16), 4);
        assert_eq!(Ressources::Low.fils(4), 2);
        assert_eq!(Ressources::Low.fils(1), 1);
        assert_eq!(Ressources::Normal.fils(16), 0);
    }

    #[test]
    fn priorites_par_profil() {
        assert!(Ressources::Minimal.nice() > Ressources::Low.nice());
        assert!(Ressources::Low.nice() > Ressources::Normal.nice());
        // classe idle pour minimal, best effort sinon
        assert_eq!(Ressources::Minimal.ioprio() >> 13, 3);
        assert_eq!(Ressources::Low.ioprio(), (2 << 13) | 7);
        assert_eq!(Ressources::Normal.ioprio(), (2 << 13) | 4);
    }

    #[test]
    fn rythme_seulement_en_minimal() {
        let mut libre = Rythme::new(Ressources::Low);
        for _ in 0..(LOT * 3) {
            assert_eq!(libre.pause_due(), None);
        }
        let mut lent = Rythme::new(Ressources::Minimal);
        let pauses = (0..(LOT * 3)).filter_map(|_| lent.pause_due()).count();
        assert_eq!(pauses, 3, "une pause par lot");
    }

    #[test]
    fn pause_bornee() {
        let mut r = Rythme::new(Ressources::Minimal);
        r.debut = Instant::now() - Duration::from_secs(30);
        r.compte = LOT - 1;
        assert_eq!(r.pause_due(), Some(Duration::from_secs(3)));
    }
}
