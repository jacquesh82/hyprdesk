//! `hyprctl`, le programme qui parle au compositeur : celui d'Hyprland, ou
//! celui de Kinesis, qui prend les mêmes commandes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Ce que met le compositeur à relire sa configuration, avant de dire ses
/// erreurs.
const RELECTURE: Duration = Duration::from_millis(300);

/// Le paquet kinesis_desktop prend le sien, quel que soit le PATH (un service
/// lancé par D-Bus n'a pas celui de la session). Sinon celui du PATH ; à
/// défaut, celui d'un Kinesis installé.
fn choisir(du_paquet: Option<PathBuf>, dans_le_path: bool, kinesis: Option<PathBuf>) -> PathBuf {
    match (du_paquet, dans_le_path) {
        (Some(p), _) => p,
        (None, true) => "hyprctl".into(),
        (None, false) => kinesis.unwrap_or_else(|| "hyprctl".into()),
    }
}

/// Le `hyprctl` de cette session.
pub fn programme() -> PathBuf {
    let du_paquet = crate::bureau::paquet_kinesis()
        .then(|| Path::new(crate::bureau::DOSSIER).join("hyprctl"))
        .filter(|p| p.is_file());
    choisir(
        du_paquet,
        crate::dans_le_path("hyprctl"),
        crate::programme_kinesis("hyprctl"),
    )
}

/// Une commande `hyprctl`, à compléter.
pub fn commande() -> Command {
    Command::new(programme())
}

/// Fait relire sa configuration au compositeur.
pub fn recharger() {
    let _ = commande().arg("reload").output();
}

/// La même chose, le temps qu'il l'ait relue : ses erreurs peuvent se lire.
pub fn recharger_et_attendre() {
    recharger();
    std::thread::sleep(RELECTURE);
}

/// Donne le focus à une fenêtre, désignée comme dans `hl.dsp.focus`
/// (`pid:42`, `class:x`, `address:0x…`). Sans compositeur : rien.
pub fn lever(fenetre: &str) {
    let _ = commande()
        .arg("dispatch")
        .arg(focus(fenetre))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// L'action qui donne le focus à une fenêtre.
pub fn focus(fenetre: &str) -> String {
    format!("hl.dsp.focus({{ window = \"{fenetre}\" }})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chacun_son_hyprctl() {
        let du_paquet = || Some(PathBuf::from("/usr/lib/kinesis_desktop/hyprctl"));
        let kinesis = || Some(PathBuf::from("/usr/lib/kinesis/hyprctl"));
        // Le paquet kinesis_desktop : le sien, même à côté d'Hyprland.
        assert_eq!(choisir(du_paquet(), true, None), du_paquet().unwrap());
        // Ailleurs, celui de la session l'emporte sur un Kinesis installé.
        assert_eq!(choisir(None, true, kinesis()), PathBuf::from("hyprctl"));
        assert_eq!(choisir(None, false, kinesis()), kinesis().unwrap());
        assert_eq!(choisir(None, false, None), PathBuf::from("hyprctl"));
    }

    #[test]
    fn action_de_focus() {
        assert_eq!(focus("pid:42"), "hl.dsp.focus({ window = \"pid:42\" })");
    }
}
