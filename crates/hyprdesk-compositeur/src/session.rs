//! La session du compositeur : sa signature, son dossier, ses sockets.
//!
//! Kinesis pose les mêmes variables et les mêmes chemins qu'Hyprland
//! (`$HYPRLAND_INSTANCE_SIGNATURE`, `$XDG_RUNTIME_DIR/hypr/<signature>`).
//! Seule la signature les distingue : la sienne commence par `kinesis`
//! (`kinesis_<date>_<pid>`, `kinesis-<pid>` dans une fenêtre). Une variable
//! propre à Kinesis ne suffirait pas : un Hyprland lancé depuis Kinesis en
//! hériterait.

use std::path::PathBuf;

/// Variable de la session, commune aux deux compositeurs.
pub const VARIABLE: &str = "HYPRLAND_INSTANCE_SIGNATURE";

/// La signature de la session en cours ; `None` hors de toute session.
pub fn signature() -> Option<String> {
    std::env::var(VARIABLE).ok().filter(|s| !s.is_empty())
}

/// Vrai dans la session d'un des deux compositeurs.
pub fn ouverte() -> bool {
    signature().is_some()
}

/// Cette signature est celle d'un Kinesis.
pub fn de_kinesis(signature: &str) -> bool {
    signature.starts_with("kinesis")
}

/// Le dossier de la session chez le compositeur
/// (`$XDG_RUNTIME_DIR/hypr/<signature>`).
pub fn dossier() -> Option<PathBuf> {
    let run = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    Some(dossier_de(run.into(), &signature()?))
}

/// Le dossier d'une session donnée, sous `runtime`.
pub fn dossier_de(runtime: PathBuf, signature: &str) -> PathBuf {
    runtime.join("hypr").join(signature)
}

/// Socket des commandes du compositeur.
pub fn prise() -> Option<PathBuf> {
    Some(dossier()?.join(".socket.sock"))
}

/// Socket de commande du démon du bureau.
pub fn prise_du_bureau() -> Option<PathBuf> {
    Some(dossier()?.join("hyprdesk.sock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_et_chemins() {
        assert!(de_kinesis("kinesis_1766_42") && de_kinesis("kinesis-42"));
        assert!(!de_kinesis("4b07770b_1766_99") && !de_kinesis(""));
        assert_eq!(
            dossier_de("/run/user/1000".into(), "kinesis-42"),
            PathBuf::from("/run/user/1000/hypr/kinesis-42")
        );
    }
}
