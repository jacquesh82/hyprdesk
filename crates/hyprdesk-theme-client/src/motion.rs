//! « Mouvement réduit » du bureau : choisi par l'utilisateur (Réglages →
//! Accessibilité, publié dans `desktop.json`) ou demandé par le pack
//! (`palette.json`). Une application qui anime le passe à ses widgets :
//!
//! ```no_run
//! # fn set_reduced(_: bool) {}
//! // Le veilleur vit aussi longtemps que l'application.
//! let _veilleur = hyprdesk_theme_client::motion::follow_reduced(set_reduced);
//! ```

use std::path::Path;

use crate::{Result, ThemeClient, Watcher, desktop};

/// Le mouvement est-il réduit ? Non sans hyprdesk, ou s'il ne le publie pas.
pub fn reduced() -> bool {
    reduced_in(&dir())
}

/// Donne la valeur en place, puis chaque nouvelle valeur, sur un fil à part.
/// Le [`Watcher`] retenu vit tant que le suivi est voulu.
pub fn follow_reduced(told: impl FnMut(bool) + Send + 'static) -> Result<Watcher> {
    follow_reduced_in(&dir(), told)
}

fn dir() -> std::path::PathBuf {
    let mut dir = crate::published_path();
    dir.pop();
    dir
}

fn reduced_in(dir: &Path) -> bool {
    let user = desktop::Preferences::read(&dir.join("desktop.json"));
    user.is_some_and(|p| p.reduced_motion)
        || ThemeClient::from_path(dir.join("palette.json"))
            .palette()
            .ok()
            .and_then(|p| p.design?.motion)
            .is_some_and(|m| m.reduced)
}

fn follow_reduced_in(dir: &Path, mut told: impl FnMut(bool) + Send + 'static) -> Result<Watcher> {
    let mut last = reduced_in(dir);
    told(last);
    let files = dir.to_path_buf();
    crate::follow(
        dir,
        vec!["desktop.json".into(), "palette.json".into()],
        move || {
            let now = reduced_in(&files);
            if now != last {
                last = now;
                told(now);
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn user(dir: &Path, field: &str) {
        publish(
            dir,
            "desktop.json",
            &format!(
                r#"{{"schema":1,"smartui":false,"icon_theme":null,"font":null,
                    "text_scale":1.0,"language":"fr","terminal":[]{field}}}"#
            ),
        );
    }

    fn pack(dir: &Path, design: &str) {
        publish(
            dir,
            "palette.json",
            &format!(
                r##"{{"schema":1,"pack":"p","variant":"dark","revision":1,
                    "colors":{{"bg":"#000000"}},"design":{design}}}"##
            ),
        );
    }

    /// Par renommage, comme hyprdesk.
    fn publish(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join("tmp"), text).unwrap();
        std::fs::rename(dir.join("tmp"), dir.join(name)).unwrap();
    }

    #[test]
    fn l_utilisateur_ou_le_pack() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert!(!reduced_in(dir), "sans hyprdesk");
        // Fichiers d'un hyprdesk plus ancien : aucun des deux champs.
        user(dir, "");
        pack(dir, r#"{"typography":null}"#);
        assert!(!reduced_in(dir));
        user(dir, r#","reduced_motion":true"#);
        assert!(reduced_in(dir));
        user(dir, r#","reduced_motion":false"#);
        pack(
            dir,
            r#"{"typography":null,"motion":{"duration":180,"reduced":true}}"#,
        );
        assert!(reduced_in(dir));
    }

    #[test]
    fn suivi_a_chaud_sans_repetition() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        user(dir, "");
        let (tx, rx) = mpsc::channel();
        let mut veilleur = follow_reduced_in(dir, move |v| {
            let _ = tx.send(v);
        })
        .unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(5));
        assert_eq!(next(), Ok(false), "valeur en place");
        user(dir, r#","reduced_motion":true"#);
        assert_eq!(next(), Ok(true));
        // Un autre réglage publié : rien à dire.
        user(dir, r#","reduced_motion":true,"icons_stamp":4"#);
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
        user(dir, "");
        assert_eq!(next(), Ok(false));
        veilleur.stop();
    }
}
