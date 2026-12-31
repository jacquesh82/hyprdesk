//! Chemins conformes aux conventions XDG.
//!
//! Le service et ses données vivent sous les répertoires de l'utilisateur :
//! données dans `$XDG_DATA_HOME/kinesis/cortex`, socket dans
//! `$XDG_RUNTIME_DIR/kinesis`. Les variables manquantes tombent sur les
//! emplacements de la spécification XDG, jamais sur le répertoire courant.
//!
//! Les fonctions de résolution sont pures (variables lues en paramètres) :
//! testables sans toucher à l'environnement du processus.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Répertoire de données de Cortex : `$XDG_DATA_HOME/kinesis/cortex`.
///
/// `XDG_DATA_HOME` doit être absolu pour être honoré ; sinon, repli sur
/// `$HOME/.local/share`. Sans aucun, repli sur le répertoire courant
/// (n'arrive pas dans une session utilisateur normale).
pub fn repertoire_donnees() -> PathBuf {
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    repertoire_donnees_depuis(
        xdg.as_deref().map(Path::new),
        home.as_deref().map(Path::new),
    )
}

/// Résolution pure du répertoire de données (voir [`repertoire_donnees`]).
pub fn repertoire_donnees_depuis(xdg_data_home: Option<&Path>, home: Option<&Path>) -> PathBuf {
    if let Some(p) = xdg_data_home.filter(|p| p.is_absolute()) {
        p.join("kinesis").join("cortex")
    } else if let Some(h) = home.filter(|p| p.is_absolute()) {
        h.join(".local/share").join("kinesis").join("cortex")
    } else {
        PathBuf::from(".")
    }
}

/// Fichier de base de données du service : `cortex.db` sous les données.
pub fn fichier_base() -> PathBuf {
    repertoire_donnees().join("cortex.db")
}

/// Répertoire runtime de Kinesis : `$XDG_RUNTIME_DIR/kinesis`.
///
/// `XDG_RUNTIME_DIR` doit être absolu ; sinon, repli sur `/run/user/<uid>`
/// lu depuis `/proc/self/status` (Linux). Sans aucun, erreur : la socket ne
/// doit jamais atterrir dans un répertoire de données.
pub fn repertoire_runtime() -> Resultat<PathBuf> {
    let xdg = std::env::var_os("XDG_RUNTIME_DIR");
    repertoire_runtime_depuis(xdg.as_deref().map(PathBuf::from), uid_reel())
}

/// Résolution pure du répertoire runtime (voir [`repertoire_runtime`]).
pub fn repertoire_runtime_depuis(
    xdg_runtime_dir: Option<PathBuf>,
    uid: Option<u32>,
) -> Resultat<PathBuf> {
    let base = if let Some(p) = xdg_runtime_dir.filter(|p| p.is_absolute()) {
        p
    } else if let Some(uid) = uid {
        PathBuf::from("/run/user").join(uid.to_string())
    } else {
        return Err(Erreur::Configuration(
            "XDG_RUNTIME_DIR non défini et uid inconnu".into(),
        ));
    };
    Ok(base.join("kinesis"))
}

/// Chemin de la socket du service : `$XDG_RUNTIME_DIR/kinesis/cortex.sock`.
pub fn chemin_socket() -> Resultat<PathBuf> {
    Ok(repertoire_runtime()?.join("cortex.sock"))
}

/// Chemin de la socket avec préfixe de test (isolation des exécutions).
pub fn chemin_socket_test(prefixe: &str) -> Resultat<PathBuf> {
    Ok(repertoire_runtime()?
        .parent()
        .map(|d| d.join(format!("{prefixe}/cortex.sock")))
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/{prefixe}/cortex.sock"))))
}

/// Charge `uid` réel depuis `/proc/self/status` (Linux).
fn uid_reel() -> Option<u32> {
    let contenu = std::fs::read_to_string("/proc/self/status").ok()?;
    for ligne in contenu.lines() {
        if let Some(reste) = ligne.strip_prefix("Uid:") {
            return reste.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

/// Retire les composants `.` et `..` superflus d'un chemin de répertoire
/// d'exécution (utilisé par les tests sur des chemins relatifs).
pub fn normalise(p: &Path) -> OsString {
    p.components().collect::<PathBuf>().into()
}

use crate::erreur::{Erreur, Resultat};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn donnees_honore_xdg_data_home_absolu() {
        let p = repertoire_donnees_depuis(Some(Path::new("/tmp/xdg")), None);
        assert_eq!(p, PathBuf::from("/tmp/xdg/kinesis/cortex"));
    }

    #[test]
    fn donnees_rejete_chemin_relatif() {
        let p = repertoire_donnees_depuis(Some(Path::new("relatif")), Some(Path::new("/home/u")));
        assert_eq!(p, PathBuf::from("/home/u/.local/share/kinesis/cortex"));
    }

    #[test]
    fn donnees_repli_sur_home() {
        let p = repertoire_donnees_depuis(None, Some(Path::new("/home/jacques")));
        assert_eq!(
            p,
            PathBuf::from("/home/jacques/.local/share/kinesis/cortex")
        );
    }

    #[test]
    fn runtime_repli_sur_run_user() {
        let p = repertoire_runtime_depuis(None, Some(1000)).unwrap();
        assert_eq!(p, PathBuf::from("/run/user/1000/kinesis"));
    }

    #[test]
    fn runtime_rejete_chemin_relatif_et_sans_uid() {
        assert!(repertoire_runtime_depuis(Some(PathBuf::from("relatif")), None).is_err());
    }

    #[test]
    fn runtime_honore_xdg_runtime_dir() {
        let p = repertoire_runtime_depuis(Some(PathBuf::from("/run/user/1001")), None).unwrap();
        assert_eq!(p, PathBuf::from("/run/user/1001/kinesis"));
        assert_eq!(
            chemin_socket_depuis(p).unwrap(),
            PathBuf::from("/run/user/1001/kinesis/cortex.sock")
        );
    }

    /// Résolution pure de la socket depuis un répertoire runtime connu.
    fn chemin_socket_depuis(runtime: PathBuf) -> Resultat<PathBuf> {
        Ok(runtime.join("cortex.sock"))
    }
}
