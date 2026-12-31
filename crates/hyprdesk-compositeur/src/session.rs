//! La session du compositeur : sa signature, son dossier, ses sockets.
//!
//! Kinesis pose les mêmes variables et les mêmes chemins qu'Hyprland
//! (`$HYPRLAND_INSTANCE_SIGNATURE`, `$XDG_RUNTIME_DIR/hypr/<signature>`).
//! Seule la signature les distingue : la sienne commence par `kinesis`
//! (`kinesis_<date>_<pid>`, `kinesis-<pid>` dans une fenêtre). Une variable
//! propre à Kinesis ne suffirait pas : un Hyprland lancé depuis Kinesis en
//! hériterait.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Variable de la session, commune aux deux compositeurs.
pub const VARIABLE: &str = "HYPRLAND_INSTANCE_SIGNATURE";

/// La signature de la session en cours ; `None` hors de toute session.
///
/// Un programme de test ne voit pas la session Kinesis d'où on le lance : ses
/// essais écriraient dans la vraie `kinesis.db` (écrans effacés, clavier remis
/// en `us`). Restent visibles un Hyprland imbriqué, celui des bancs, et une
/// signature inventée par un essai (`kinesis_essai…`).
pub fn signature() -> Option<String> {
    vue(std::env::var(VARIABLE).ok()?, programme_de_test())
}

fn vue(signature: String, essai: bool) -> Option<String> {
    (!signature.is_empty() && !(essai && d_un_vrai_kinesis(&signature))).then_some(signature)
}

/// Un Kinesis qui tourne met sa date ou son numéro après son nom.
fn d_un_vrai_kinesis(signature: &str) -> bool {
    signature
        .strip_prefix("kinesis")
        .and_then(|s| s.strip_prefix(['_', '-']))
        .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
}

/// Ce programme est un binaire de `cargo test`.
fn programme_de_test() -> bool {
    static T: OnceLock<bool> = OnceLock::new();
    *T.get_or_init(|| std::env::current_exe().is_ok_and(|p| nom_de_test(&p)))
}

/// Cargo nomme les siens `<crate>-<16 chiffres hexadécimaux>` ; un programme
/// installé, ou lancé par `cargo run`, n'a pas ce suffixe.
fn nom_de_test(exe: &Path) -> bool {
    exe.file_stem()
        .and_then(|n| n.to_str()?.rsplit_once('-'))
        .is_some_and(|(_, h)| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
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
    fn un_essai_ne_voit_pas_la_session_kinesis() {
        assert!(
            programme_de_test(),
            "le nom des programmes de test a changé"
        );
        let k = || "kinesis_1766_42".to_string();
        assert_eq!(vue(k(), true), None);
        assert_eq!(vue("kinesis-42".into(), true), None);
        assert_eq!(vue(k(), false), Some(k()));
        assert!(vue("kinesis_essai_800".into(), true).is_some());
        assert_eq!(vue("4b07_1766_9".into(), true), Some("4b07_1766_9".into()));
        assert_eq!(vue(String::new(), false), None);
        for non in [
            "/usr/lib/kinesis_desktop/hyprdesk",
            "target/debug/hyprdesk-portal",
        ] {
            assert!(!nom_de_test(Path::new(non)), "{non}");
        }
    }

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
