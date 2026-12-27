//! Langue de HyprCalc : le français sert de clé, l'anglais vient de la table
//! ci-dessous (la crate ne dépend pas du catalogue de hyprdesk, pour pouvoir
//! vivre seule). Elle décide aussi de la décimale : virgule en français.

use std::sync::atomic::{AtomicBool, Ordering};

static FR: AtomicBool = AtomicBool::new(true);

/// `HYPRDESK_LANG`, sinon la langue de hyprdesk quand il est là
/// (`language = "…"` de settings.lua), sinon `LC_ALL`, `LC_MESSAGES`, `LANG`.
pub fn choisir() {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let reglage = || {
        let config = var("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| var("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
        // Le bureau de cette session : hyprdesk, ou kinesis_desktop.
        let kinesis = var("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|s| s.starts_with("kinesis"));
        let dossier = config.join(if kinesis { "kinesis" } else { "hypr" });
        let src = std::fs::read_to_string(dossier.join("hyprdesk/settings.lua")).ok()?;
        reglage_hyprdesk(&src).filter(|v| v != "auto")
    };
    let choix = var("HYPRDESK_LANG")
        .or_else(reglage)
        .or_else(|| ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(var))
        .unwrap_or_default();
    FR.store(
        choix.to_ascii_lowercase().starts_with("fr"),
        Ordering::Relaxed,
    );
}

/// Valeur de `language = "…"` dans un fichier Lua de hyprdesk.
fn reglage_hyprdesk(src: &str) -> Option<String> {
    src.lines()
        .map(|l| l.split("--").next().unwrap_or("").trim())
        .find_map(|l| {
            let reste = l.strip_prefix("language")?.trim_start().strip_prefix('=')?;
            let reste = reste.trim_start();
            let q = reste.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let reste = &reste[1..];
            Some(reste[..reste.find(q)?].to_string())
        })
}

pub fn fr() -> bool {
    FR.load(Ordering::Relaxed)
}

/// Texte dans la langue de l'interface.
pub fn t(s: &'static str) -> &'static str {
    if fr() {
        return s;
    }
    EN.iter().find(|(f, _)| *f == s).map_or(s, |(_, e)| e)
}

const EN: &[(&str, &str)] = &[
    ("Standard", "Standard"),
    ("Scientifique", "Scientific"),
    ("Graphe", "Graph"),
    ("Historique", "History"),
    ("Vider", "Clear"),
    ("Copier", "Copy"),
    ("Copié", "Copied"),
    ("Degrés", "Degrees"),
    ("Radians", "Radians"),
    ("Aucun calcul pour l'instant", "No calculation yet"),
    ("Ajouter une fonction", "Add a function"),
    ("Recentrer", "Reset view"),
    ("ex. sin(x)", "e.g. sin(x)"),
    (
        "Glisser pour se déplacer, molette pour zoomer (Maj : axe y seul, Ctrl : axe x seul).",
        "Drag to move, scroll to zoom (Shift: y axis only, Ctrl: x axis only).",
    ),
    ("Expression", "Expression"),
    ("Entrée : tracer la courbe", "Enter: draw the curve"),
    ("x en radians", "x in radians"),
    (
        "Six fonctions au plus : retirez-en une",
        "Six functions at most: remove one",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque `t("…")` de la crate a sa traduction.
    #[test]
    fn table_complete() {
        let src = [
            include_str!("app.rs"),
            include_str!("ui/mod.rs"),
            include_str!("ui/graphe.rs"),
        ];
        let mut vus = 0;
        for s in src {
            for (i, _) in s.match_indices("t(\"") {
                if s[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let lit = &s[i + 3..];
                let lit = &lit[..lit.find('"').unwrap()];
                assert!(EN.iter().any(|(f, _)| *f == lit), "sans anglais : {lit}");
                vus += 1;
            }
        }
        assert!(vus > 8);
    }

    #[test]
    fn langue_de_hyprdesk() {
        assert_eq!(
            reglage_hyprdesk("-- language = \"fr\"\nlanguage = 'en' -- x").as_deref(),
            Some("en")
        );
        assert_eq!(reglage_hyprdesk("languages = \"fr\""), None);
    }
}
