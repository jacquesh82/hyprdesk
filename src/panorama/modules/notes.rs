//! Module Notes : prise de note rapide. HyprNote par défaut (une nouvelle
//! note, en onglet si une fenêtre HyprNote est sur ce bureau) ; une autre
//! commande réglée (l'éditeur de son choix) le remplace. Lancée sur le
//! workspace actif de l'écran réglé.

use crate::config::Config;

/// Ce que la tuile lance sans réglage : une nouvelle note dans HyprNote.
pub const HYPRNOTE: &str = "hyprnote --new";

/// La commande de HyprNote, s'il est installé : par le `PATH`, sinon par
/// `~/.local/bin` (le démon n'a pas toujours ce dossier dans son `PATH`).
pub fn hyprnote() -> Option<String> {
    if crate::theme_engine::targets::in_path("hyprnote") {
        return Some(HYPRNOTE.to_owned());
    }
    let local = std::path::Path::new(&std::env::var_os("HOME")?).join(".local/bin/hyprnote");
    local
        .is_file()
        .then(|| format!("{} --new", local.display()))
}

/// La commande réglée, telle qu'écrite ; vide si rien n'est réglé.
pub fn commande_reglee(cfg: &Config) -> String {
    super::option(cfg, "notes", "command")
}

/// (commande lancée, écran) : la commande réglée, sinon HyprNote s'il est
/// installé ; vides sinon.
pub fn options(cfg: &Config) -> (String, String) {
    let reglee = commande_reglee(cfg);
    let commande = if reglee.trim().is_empty() {
        hyprnote().unwrap_or_default()
    } else {
        reglee
    };
    (commande, super::option(cfg, "notes", "monitor"))
}

/// La tuile lance-t-elle HyprNote ?
pub fn lance_hyprnote(commande: &str) -> bool {
    commande
        .split_whitespace()
        .next()
        .and_then(|c| std::path::Path::new(c).file_name())
        .is_some_and(|n| n == "hyprnote" || n == "kinesis-note" || n == "hyprdesk-note")
}

/// Lance la commande sur le workspace actif de l'écran (celui qui a le
/// focus si l'écran est absent ou non réglé).
pub fn open(command: &str, monitor: &str) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err(crate::i18n::tr(
            "Aucune commande : réglez-la dans Réglages → Plugins → Modules.",
        )
        .to_string());
    }
    let ws = crate::hypr::monitors()
        .ok()
        .and_then(|list| {
            list.into_iter().find(|m| m.name == monitor).map(|m| {
                if m.base.is_empty() {
                    m.workspace
                } else {
                    m.base
                }
            })
        })
        .filter(|w| !w.is_empty() && !w.starts_with("special:"));
    match ws {
        Some(ws) => crate::hypr::exec_on(command, &ws),
        None => crate::hypr::exec(command),
    }
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprnote_reconnu() {
        assert!(lance_hyprnote(HYPRNOTE));
        assert!(lance_hyprnote("/home/a/.local/bin/hyprnote --new"));
        assert!(lance_hyprnote("kinesis-note"));
        assert!(lance_hyprnote("hyprdesk-note"));
        assert!(!lance_hyprnote("gnome-text-editor"));
        assert!(!lance_hyprnote(""));
    }

    #[test]
    fn commande_reglee_prioritaire() {
        let mut cfg = Config::default();
        cfg.general.plugin_options =
            super::super::with_option(Default::default(), "notes", "command", "kate");
        assert_eq!(options(&cfg).0, "kate");
        assert_eq!(commande_reglee(&Config::default()), "");
    }
}
