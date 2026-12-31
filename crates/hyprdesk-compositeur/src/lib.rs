//! Le compositeur qui porte le bureau, et tout ce qui en dépend.
//!
//! Le dépôt produit deux paquets avec le même code : `hyprdesk`, le bureau sur
//! Hyprland, et `kinesis_desktop`, le bureau sur Kinesis, sans aucune pièce
//! d'Hyprland. Les deux compositeurs parlent le même langage (`hyprctl`,
//! évènements, API Lua `hl.*`) : presque tout le code l'ignore, et doit
//! l'ignorer. Ce qui les distingue est ici, et nulle part ailleurs :
//!
//! - [`bureau`] : le nom, la configuration et les chemins de chaque bureau ;
//! - [`session`] : la session en cours et ses sockets ;
//! - [`hyprctl`] : le programme qui parle au compositeur ;
//! - [`base`] : `kinesis.db`, où Kinesis et son bureau rangent leurs réglages ;
//! - [`Compositeur`] : ce que l'un a et que l'autre n'a pas.
//!
//! Une différence de plus entre les deux mondes : une méthode de
//! [`Compositeur`], nommée d'après ce qu'elle permet, plutôt qu'un
//! `if kinesis()` là où on s'en aperçoit. Le test
//! `src/compositeur.rs::la_frontiere_tient` refuse les appels directs.

pub mod base;
pub mod bureau;
pub mod hyprctl;
pub mod session;

use std::path::{Path, PathBuf};

use bureau::Bureau;

/// Où sont les programmes de Kinesis : dans le paquet kinesis_desktop, ou là
/// où les pose son propre installateur. Son `hyprctl` n'est dans le PATH que
/// de sa session.
pub const DOSSIERS_KINESIS: [&str; 2] = [bureau::DOSSIER, "/usr/lib/kinesis"];

/// Un programme de Kinesis, s'il est installé.
pub fn programme_kinesis(nom: &str) -> Option<PathBuf> {
    DOSSIERS_KINESIS
        .iter()
        .map(|d| Path::new(d).join(nom))
        .find(|p| p.is_file())
}

/// Un programme du PATH, exécutable.
pub(crate) fn dans_le_path(prog: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| executable(&d.join(prog))))
}

#[cfg(unix)]
fn executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// HyprTerm se compile aussi pour Windows.
#[cfg(not(unix))]
fn executable(p: &Path) -> bool {
    p.is_file()
}

/// Le rangement de Kinesis qui n'en est pas un : un canevas sans bords, où les
/// fenêtres se posent n'importe où et s'aimantent.
pub const PLAN_LIBRE: &str = "free";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compositeur {
    #[default]
    Hyprland,
    Kinesis,
}

/// Les différences entre les deux mondes, une par méthode.
impl Compositeur {
    pub fn nom(self) -> &'static str {
        match self {
            Compositeur::Hyprland => "Hyprland",
            Compositeur::Kinesis => "Kinesis",
        }
    }

    /// Il charge des greffons (hyprpm, Hyprbars). Kinesis n'en a pas : ses
    /// barres de titre et ses effets sont les siens.
    pub fn greffons(self) -> bool {
        self == Compositeur::Hyprland
    }

    /// Il dessine lui-même les barres de titre et leurs boutons
    /// (`decoration.title_bar` de `kinesis.config`), là où Hyprland attend le
    /// greffon Hyprbars.
    pub fn barres_de_titre(self) -> bool {
        self == Compositeur::Kinesis
    }

    /// Le ménage de sa configuration sait la relire et la corriger. Celle de
    /// Kinesis n'est pas `hyprland.lua` : on ne saurait pas dire si une
    /// correction l'abîme.
    pub fn menage(self) -> bool {
        self == Compositeur::Hyprland
    }

    /// Le partage d'écran passe par `xdg-desktop-portal-hyprland` (xdph), que
    /// le bureau règle et relaie. Sur Kinesis, il va droit au portail wlr.
    pub fn partage_par_xdph(self) -> bool {
        self == Compositeur::Hyprland
    }

    /// Une seule carte dessine tous les écrans, et elle se choisit. Kinesis
    /// rend sur la carte où l'écran est branché.
    pub fn carte_au_choix(self) -> bool {
        self == Compositeur::Hyprland
    }

    /// `hyprsunset` y change l'écran : il parle `hyprland-ctm-control-v1`, un
    /// protocole propre à Hyprland. Les couleurs des écrans, elles, passent par
    /// `wlr-gamma-control`, que les deux compositeurs appliquent.
    pub fn hyprsunset(self) -> bool {
        self == Compositeur::Hyprland
    }

    /// Ses réglages sont dans sa base (`kinesis.db`), et non dans des fichiers
    /// Lua que le bureau écrit à côté de `hyprland.lua`.
    pub fn reglages_en_base(self) -> bool {
        self == Compositeur::Kinesis
    }

    /// Les rangements qu'il connaît, dans l'ordre où la barre les propose.
    /// Kinesis a tous ceux d'Hyprland, et [`PLAN_LIBRE`] en plus.
    pub fn rangements(self) -> &'static [&'static str] {
        match self {
            Compositeur::Hyprland => &["dwindle", "master", "scrolling", "monocle"],
            Compositeur::Kinesis => &["dwindle", "master", "scrolling", "monocle", PLAN_LIBRE],
        }
    }

    /// Il retient lui-même le rangement choisi, avec la session. Sur Hyprland,
    /// c'est un réglage du bureau, reposé à chaque relecture.
    pub fn retient_le_rangement(self) -> bool {
        self == Compositeur::Kinesis
    }

    /// Chaque écran y compte ses workspaces et choisit comment ils se tiennent
    /// (`universe` d'une règle de workspace). Hyprland n'a qu'une suite de
    /// workspaces pour tous les écrans.
    pub fn univers(self) -> bool {
        self == Compositeur::Kinesis
    }

    /// Il a un veilleur qui le relance (`start-hyprland`).
    pub fn veilleur(self) -> bool {
        self == Compositeur::Hyprland
    }
}

/// D'après la signature de la session, sinon d'après ce qui est installé.
fn lequel(signature: Option<&str>, hyprland: bool, kinesis: bool) -> Compositeur {
    match signature.filter(|s| !s.is_empty()) {
        Some(s) if session::de_kinesis(s) => Compositeur::Kinesis,
        Some(_) => Compositeur::Hyprland,
        None if kinesis && !hyprland => Compositeur::Kinesis,
        None => Compositeur::Hyprland,
    }
}

/// Le compositeur de cette session. Hors de toute session (console, SSH), le
/// paquet le dit ([`bureau`]), sinon ce qui est installé ; Hyprland d'abord,
/// s'il est là. `scripts/deps.sh` (`hyprdesk_compositeur`) suit la même règle.
pub fn actuel() -> Compositeur {
    if let Some(s) = session::signature() {
        return lequel(Some(&s), true, false);
    }
    if bureau::bureau() == Bureau::Kinesis {
        return Compositeur::Kinesis;
    }
    lequel(
        None,
        dans_le_path("Hyprland") || dans_le_path("start-hyprland"),
        dans_le_path("kinesis") || programme_kinesis("kinesis").is_some(),
    )
}

/// Le fichier de configuration que lit le compositeur de ce bureau, à côté de
/// `hyprdesk.lua` : `hyprland.lua` ou `kinesis.lua`.
pub fn fichier() -> &'static str {
    bureau::bureau().fichier()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_session_l_emporte_sur_ce_qui_est_installe() {
        use Compositeur::{Hyprland, Kinesis};
        assert_eq!(lequel(Some("kinesis_1766_42"), true, true), Kinesis);
        assert_eq!(lequel(Some("kinesis-42"), true, false), Kinesis);
        assert_eq!(lequel(Some("4b07770b_1766_99"), false, true), Hyprland);
        // Hors session : Kinesis seulement s'il est seul.
        assert_eq!(lequel(None, false, true), Kinesis);
        assert_eq!(lequel(None, true, true), Hyprland);
        assert_eq!(lequel(None, false, false), Hyprland);
        assert_eq!(lequel(Some(""), false, true), Kinesis);
    }
}
