//! Le compositeur qui porte le bureau : Hyprland, ou Kinesis, qui parle le
//! même langage (`hyprctl`, évènements, API Lua) sans aucune pièce d'Hyprland.
//!
//! La signature de la session le dit : Kinesis nomme la sienne
//! `kinesis_<date>_<pid>` (`kinesis-<pid>` dans une fenêtre). Une variable
//! propre à Kinesis ne suffirait pas : un Hyprland lancé depuis Kinesis en
//! hériterait. Hors de toute session (console, SSH), c'est ce qui est
//! installé qui compte ; Hyprland d'abord, s'il est là.
//!
//! `scripts/deps.sh` (`hyprdesk_compositeur`) suit la même règle.

use std::path::{Path, PathBuf};

/// Programmes de Kinesis posés par son installateur : son `hyprctl` n'est
/// dans le PATH que de sa propre session.
pub const DOSSIER_KINESIS: &str = "/usr/lib/kinesis";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compositeur {
    #[default]
    Hyprland,
    Kinesis,
}

impl Compositeur {
    pub fn nom(self) -> &'static str {
        match self {
            Compositeur::Hyprland => "Hyprland",
            Compositeur::Kinesis => "Kinesis",
        }
    }
}

/// D'après la signature de la session, sinon d'après ce qui est installé.
fn lequel(signature: Option<&str>, hyprland: bool, kinesis: bool) -> Compositeur {
    match signature.filter(|s| !s.is_empty()) {
        Some(s) if s.starts_with("kinesis") => Compositeur::Kinesis,
        Some(_) => Compositeur::Hyprland,
        None if kinesis && !hyprland => Compositeur::Kinesis,
        None => Compositeur::Hyprland,
    }
}

/// Le compositeur de cette session, sinon celui qui est installé.
pub fn actuel() -> Compositeur {
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();
    if signature.as_deref().is_some_and(|s| !s.is_empty()) {
        return lequel(signature.as_deref(), true, false);
    }
    lequel(
        None,
        crate::launch::executable("Hyprland") || crate::launch::executable("start-hyprland"),
        crate::launch::executable("kinesis") || Path::new(DOSSIER_KINESIS).join("kinesis").exists(),
    )
}

/// Vrai sur Kinesis.
pub fn kinesis() -> bool {
    actuel() == Compositeur::Kinesis
}

/// Le dossier de la session chez le compositeur
/// (`$XDG_RUNTIME_DIR/hypr/<signature>`).
pub fn dossier() -> Option<PathBuf> {
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let run = std::env::var("XDG_RUNTIME_DIR").ok()?;
    Some(Path::new(&run).join("hypr").join(signature))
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
