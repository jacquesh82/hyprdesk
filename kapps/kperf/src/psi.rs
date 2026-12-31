//! Pression (PSI, « pressure stall information ») : la part du temps où des
//! tâches attendent le processeur, la mémoire ou le disque. Système entier
//! (`/proc/pressure/*`) ou un cgroup (`cpu.pressure`, `memory.pressure`…).

use std::path::Path;

/// Moyennes sur 10 s d'une ressource, en pourcentage du temps.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Psi {
    /// Au moins une tâche attendait.
    pub some: f32,
    /// Toutes les tâches attendaient (absent pour le processeur au niveau système).
    pub full: Option<f32>,
}

/// Lit le contenu d'un fichier de pression.
pub fn lire(s: &str) -> Option<Psi> {
    let mut psi = None::<Psi>;
    for l in s.lines() {
        let mut champs = l.split_whitespace();
        let genre = champs.next()?;
        let avg10 = champs
            .find_map(|c| c.strip_prefix("avg10="))
            .and_then(|v| v.parse::<f32>().ok())?;
        let p = psi.get_or_insert_with(Psi::default);
        match genre {
            "some" => p.some = avg10,
            "full" => p.full = Some(avg10),
            _ => {}
        }
    }
    psi
}

/// Pression d'un fichier (`/proc/pressure/cpu`, `<cgroup>/memory.pressure`).
pub fn fichier(p: &Path) -> Option<Psi> {
    lire(&std::fs::read_to_string(p).ok()?)
}

/// Pression du système entier.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pression {
    pub cpu: Option<Psi>,
    pub memoire: Option<Psi>,
    pub io: Option<Psi>,
}

impl Pression {
    pub fn systeme() -> Self {
        let f = |n: &str| fichier(&Path::new("/proc/pressure").join(n));
        Self {
            cpu: f("cpu"),
            memoire: f("memory"),
            io: f("io"),
        }
    }

    /// La ressource qui attend le plus (« some » sur 10 s) ; la mémoire
    /// d'abord à égalité, et dès que tout le monde l'attend (« full »).
    pub fn dominante(&self) -> Ressource {
        let some = |p: Option<Psi>| p.map_or(0.0, |p| p.some);
        if self.memoire.and_then(|m| m.full).unwrap_or(0.0) >= 1.0 {
            return Ressource::Memoire;
        }
        let (m, c, d) = (some(self.memoire), some(self.cpu), some(self.io));
        if m >= c && m >= d {
            Ressource::Memoire
        } else if c >= d {
            Ressource::Processeur
        } else {
            Ressource::Disque
        }
    }

    /// État de santé : la pire attente « some » sur 10 s.
    pub fn sante(&self) -> Sante {
        let pire = [self.cpu, self.memoire, self.io]
            .into_iter()
            .flatten()
            .map(|p| p.some)
            .fold(0.0, f32::max);
        // La mémoire « full » (tout le monde attend) est grave même faible.
        let memoire_pleine = self.memoire.and_then(|m| m.full).unwrap_or(0.0);
        if pire >= 40.0 || memoire_pleine >= 10.0 {
            Sante::Sature
        } else if pire >= 10.0 || memoire_pleine >= 1.0 {
            Sante::SousTension
        } else {
            Sante::Fluide
        }
    }
}

/// Ressource dont on attend (PSI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ressource {
    Memoire,
    Processeur,
    Disque,
}

impl Ressource {
    pub const TOUTES: [Ressource; 3] =
        [Ressource::Memoire, Ressource::Processeur, Ressource::Disque];

    /// Fichier de pression d'un cgroup.
    pub fn fichier(self) -> &'static str {
        match self {
            Ressource::Memoire => "memory.pressure",
            Ressource::Processeur => "cpu.pressure",
            Ressource::Disque => "io.pressure",
        }
    }
}

/// Résumé de la pression pour la barre de santé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sante {
    Fluide,
    SousTension,
    Sature,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pression_lue() {
        let p = lire(
            "some avg10=12.50 avg60=3.00 avg300=1.00 total=123\n\
             full avg10=0.40 avg60=0.10 avg300=0.00 total=9\n",
        )
        .unwrap();
        assert_eq!(p.some, 12.5);
        assert_eq!(p.full, Some(0.4));
        assert_eq!(lire(""), None);
        let cpu = lire("some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n").unwrap();
        assert_eq!(cpu.full, None);
    }

    #[test]
    fn sante() {
        let mut p = Pression::default();
        assert_eq!(p.sante(), Sante::Fluide);
        p.cpu = Some(Psi {
            some: 15.0,
            full: None,
        });
        assert_eq!(p.sante(), Sante::SousTension);
        p.memoire = Some(Psi {
            some: 20.0,
            full: Some(12.0),
        });
        assert_eq!(p.sante(), Sante::Sature);
    }

    #[test]
    fn dominante() {
        let psi = |some, full| Some(Psi { some, full });
        let mut p = Pression::default();
        assert_eq!(p.dominante(), Ressource::Memoire);
        p.cpu = psi(15.0, None);
        p.io = psi(20.0, Some(5.0));
        assert_eq!(p.dominante(), Ressource::Disque);
        // Toute la machine attend la mémoire : elle passe devant.
        p.memoire = psi(8.0, Some(2.0));
        assert_eq!(p.dominante(), Ressource::Memoire);
    }
}
