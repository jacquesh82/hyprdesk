//! Langue de HyprNote : le français sert de clé, l'anglais vient de la table
//! ci-dessous (la crate ne dépend pas du catalogue de hyprdesk, pour pouvoir
//! vivre seule).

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
        let src = std::fs::read_to_string(config.join("hypr/hyprdesk/settings.lua")).ok()?;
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

/// Le même, avec les valeurs à la place des `{}`, dans l'ordre.
pub fn tf(s: &'static str, valeurs: &[&dyn std::fmt::Display]) -> String {
    let mut r = String::new();
    let mut morceaux = t(s).split("{}");
    r.push_str(morceaux.next().unwrap_or(""));
    for (i, m) in morceaux.enumerate() {
        if let Some(v) = valeurs.get(i) {
            r.push_str(&v.to_string());
        }
        r.push_str(m);
    }
    r
}

const EN: &[(&str, &str)] = &[
    ("Nouvelle note", "New note"),
    ("Rechercher dans les notes", "Search notes"),
    (
        "Aucune note. Écrivez : la note se crée d'elle-même.",
        "No notes. Start writing: the note creates itself.",
    ),
    ("Aucune note trouvée", "No notes found"),
    ("Notes", "Notes"),
    ("Ouvrir le dossier", "Open folder"),
    ("Sans titre", "Untitled"),
    ("Note", "Note"),
    ("Écrire", "Write"),
    ("Les deux", "Split"),
    ("Lire", "Read"),
    ("Corbeille", "Trash"),
    ("Mise à la corbeille : {}", "Moved to trash: {}"),
    ("Annuler", "Undo"),
    ("Rétablir", "Redo"),
    ("Gras", "Bold"),
    ("Italique", "Italic"),
    ("Code", "Code"),
    ("Titre", "Heading"),
    ("Liste", "List"),
    ("Case", "Checkbox"),
    ("Citation", "Quote"),
    ("Lien", "Link"),
    ("Chasse fixe", "Monospace"),
    ("Numéros", "Line numbers"),
    ("À la ligne", "Wrap lines"),
    ("Écrivez ici…", "Write here…"),
    ("Enregistrée", "Saved"),
    ("Modifiée", "Edited"),
    (
        "Modifiée : Ctrl+S pour enregistrer",
        "Edited: Ctrl+S to save",
    ),
    ("{} mot", "{} word"),
    ("{} mots", "{} words"),
    ("{} caractère", "{} character"),
    ("{} caractères", "{} characters"),
    ("Rechercher dans la note", "Find in note"),
    ("Précédent", "Previous"),
    ("Suivant", "Next"),
    ("Fermer", "Close"),
    (
        "Ce fichier a changé sur le disque depuis son ouverture.",
        "This file changed on disk since it was opened.",
    ),
    (
        "Ce fichier n'est plus sur le disque.",
        "This file is no longer on disk.",
    ),
    ("Garder ma version", "Keep my version"),
    ("Prendre celle du disque", "Use the one on disk"),
    ("Fermer la note", "Close note"),
    ("Enregistrer une copie", "Save a copy"),
    (
        "Enregistrer les modifications de « {} » ?",
        "Save changes to “{}”?",
    ),
    ("Enregistrer", "Save"),
    ("Ne pas enregistrer", "Don't save"),
    ("Revenir", "Go back"),
    ("{} (copie)", "{} (copy)"),
    ("à l'instant", "just now"),
    ("il y a {} min", "{} min ago"),
    ("il y a {} h", "{} h ago"),
    ("il y a {} j", "{} d ago"),
    ("Erreur : {}", "Error: {}"),
    (
        "fichier trop gros (4 Mio au plus)",
        "file too large (4 MiB at most)",
    ),
    (
        "ce fichier n'est pas du texte UTF-8",
        "this file is not UTF-8 text",
    ),
    ("ce n'est pas un fichier", "this is not a file"),
    ("ce nom est déjà pris", "this name is already taken"),
    ("ce nom ne convient pas", "this name is not valid"),
    (
        "le fichier a changé sur le disque",
        "the file changed on disk",
    ),
    ("le fichier n'est plus là", "the file is gone"),
    ("Lien non ouvert : {}", "Link not opened: {}"),
    (
        "le document a changé depuis la proposition",
        "the document changed since the suggestion",
    ),
    (
        "le texte visé a changé depuis la proposition",
        "the targeted text changed since the suggestion",
    ),
    ("Plugins", "Plugins"),
    ("Chargement…", "Loading…"),
    ("Remplace la sélection", "Replaces the selection"),
    ("Remplace tout le document", "Replaces the whole document"),
    ("S'insère au curseur", "Inserted at the cursor"),
    ("Proposition", "Suggestion"),
    ("Rien ne change.", "Nothing changes."),
    ("Appliquer", "Apply"),
    ("Écarter", "Discard"),
    (
        "Les plugins ajoutent des fonctions à HyprNote. Les vôtres vont dans ~/.config/hyprnote/plugins ; ils n'agissent qu'avec les permissions affichées, et une modification vous est toujours proposée avant d'être appliquée.",
        "Plugins add features to HyprNote. Yours go in ~/.config/hyprnote/plugins; they only act with the permissions shown, and a change is always shown to you before it is applied.",
    ),
    ("livré avec HyprNote", "bundled with HyprNote"),
    ("Couper", "Turn off"),
    ("Activer", "Turn on"),
    (
        "Remplace le plugin livré du même nom.",
        "Replaces the bundled plugin of the same name.",
    ),
    (
        "Demande plus de permissions qu'accordé : coupez puis réactivez-le.",
        "Asks for more permissions than granted: turn it off and on again.",
    ),
    ("Dossier des plugins", "Plugins folder"),
    ("Relire", "Reload"),
    ("Fenêtre", "Window"),
    ("Onglet", "Tab"),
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
            include_str!("ui/panneau.rs"),
        ];
        let mut vus = 0;
        for s in src {
            for (i, _) in s.match_indices("(\"") {
                // `t("…")` et `tf("…", …)`, pas `creer_libre("…")`.
                let avant = s[..i].trim_end_matches('f');
                let Some(avant) = avant.strip_suffix('t') else {
                    continue;
                };
                if avant.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let lit = &s[i + 2..];
                let lit = &lit[..lit.find('"').unwrap()];
                assert!(EN.iter().any(|(f, _)| *f == lit), "sans anglais : {lit}");
                vus += 1;
            }
        }
        assert!(vus > 30);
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
