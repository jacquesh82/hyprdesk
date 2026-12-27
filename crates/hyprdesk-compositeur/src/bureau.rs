//! Quel bureau tourne : hyprdesk, sur Hyprland, ou kinesis_desktop, sur
//! Kinesis (MLG-793). Le même code, deux paquets : le nom, la configuration et
//! les chemins en dépendent.
//!
//! Le paquet kinesis_desktop tient dans [`DOSSIER`] : un programme lancé de là
//! est à lui, quelle que soit la session. Ailleurs (compilation du dépôt,
//! HyprFiles, HyprTerm…), la signature de la session le dit : Kinesis nomme la
//! sienne `kinesis…`. Un helper lancé en root par pkexec n'a pas de session :
//! seul son dossier compte.
//!
//! Les textes de l'interface portent ce nom : `hyprdesk_i18n` s'en charge.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Dossier du paquet kinesis_desktop : ses programmes, Kinesis et son
/// `hyprctl`. Rien n'y est commun avec le paquet hyprdesk, les deux
/// s'installent côte à côte.
pub const DOSSIER: &str = "/usr/lib/kinesis_desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bureau {
    /// Sur Hyprland.
    Hyprdesk,
    /// Sur Kinesis.
    Kinesis,
}

impl Bureau {
    /// Son nom, qui est aussi sa commande.
    pub fn nom(self) -> &'static str {
        match self {
            Bureau::Hyprdesk => "hyprdesk",
            Bureau::Kinesis => "kinesis_desktop",
        }
    }

    /// Le dossier de sa configuration, sous `~/.config`.
    pub fn dossier(self) -> &'static str {
        match self {
            Bureau::Hyprdesk => "hypr",
            Bureau::Kinesis => "kinesis",
        }
    }

    /// Le fichier que son compositeur lit, dans ce dossier.
    pub fn fichier(self) -> &'static str {
        match self {
            Bureau::Hyprdesk => "hyprland.lua",
            Bureau::Kinesis => "kinesis.lua",
        }
    }
}

fn du_paquet(exe: Option<&Path>) -> bool {
    exe.and_then(Path::parent) == Some(Path::new(DOSSIER))
}

fn lequel(exe: Option<&Path>, signature: Option<&str>) -> Bureau {
    if du_paquet(exe) || signature.is_some_and(crate::session::de_kinesis) {
        Bureau::Kinesis
    } else {
        Bureau::Hyprdesk
    }
}

/// Vrai si ce programme vient du paquet kinesis_desktop.
pub fn paquet_kinesis() -> bool {
    static P: OnceLock<bool> = OnceLock::new();
    *P.get_or_init(|| du_paquet(std::env::current_exe().ok().as_deref()))
}

/// Le bureau de ce programme.
pub fn bureau() -> Bureau {
    static B: OnceLock<Bureau> = OnceLock::new();
    *B.get_or_init(|| {
        lequel(
            std::env::current_exe().ok().as_deref(),
            crate::session::signature().as_deref(),
        )
    })
}

/// Le dossier de configuration de ce bureau (`~/.config/hypr` ou
/// `~/.config/kinesis`).
pub fn dossier_config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join(bureau().dossier())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_paquet_puis_la_session() {
        let paquet = Path::new("/usr/lib/kinesis_desktop/hyprdesk");
        let autre = Path::new("/usr/bin/hyprdesk");
        assert_eq!(lequel(Some(paquet), None), Bureau::Kinesis);
        assert_eq!(lequel(Some(paquet), Some("4b07_1_2")), Bureau::Kinesis);
        assert_eq!(lequel(Some(autre), Some("kinesis_1_2")), Bureau::Kinesis);
        assert_eq!(lequel(Some(autre), Some("4b07_1_2")), Bureau::Hyprdesk);
        assert_eq!(lequel(Some(autre), None), Bureau::Hyprdesk);
        assert_eq!(lequel(None, Some("")), Bureau::Hyprdesk);
    }
}
