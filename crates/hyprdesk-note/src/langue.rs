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
    // Sélection dans l'aperçu, copies, plan (MLG-740 à 742).
    ("Sélection copiée", "Selection copied"),
    ("Copier le bloc", "Copy block"),
    ("Copier la section", "Copy section"),
    ("Copier tout le document", "Copy whole document"),
    ("Copier tout", "Copy all"),
    ("Bloc copié", "Block copied"),
    ("Section copiée", "Section copied"),
    ("Document copié", "Document copied"),
    ("Rien à copier ici", "Nothing to copy here"),
    (
        "Fichier trop gros pour être copié en entier",
        "File too large to copy as a whole",
    ),
    ("Plan", "Outline"),
    (
        "Le plan montre les titres d'une note Markdown (.md).",
        "The outline shows the headings of a Markdown note (.md).",
    ),
    (
        "Aucun titre. Une ligne « # Titre » en fait un.",
        "No headings. A line like “# Title” makes one.",
    ),
    // Menu contextuel, chemin, format, sélection verticale (MLG-728 à 731).
    ("Copier", "Copy"),
    ("Coller", "Paste"),
    ("Tout sélectionner", "Select all"),
    ("Copier le chemin JSON", "Copy JSON path"),
    ("Copier le XPath", "Copy XPath"),
    ("Format automatique", "Auto format"),
    (
        "Sélection verticale : Alt + glisser",
        "Column selection: Alt + drag",
    ),
    ("Copié : {}", "Copied: {}"),
    ("Aucun élément sous le curseur", "Nothing under the cursor"),
    ("Déjà en forme", "Already formatted"),
    ("Mis en forme", "Formatted"),
    ("chaîne non fermée", "unclosed string"),
    ("fermeture en trop", "extra closing bracket"),
    (
        "</{}> attendue, </{}> trouvée",
        "expected </{}>, found </{}>",
    ),
    ("« {} » jamais fermé", "“{}” never closed"),
    (
        "Pas de mise en forme, ligne {} : {}",
        "Not formatted, line {}: {}",
    ),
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
    ("Fichiers", "Files"),
    ("Dossier vide", "Empty folder"),
    ("… et {} autres", "… and {} more"),
    ("+ Fichier", "+ File"),
    ("+ Dossier", "+ Folder"),
    ("Cachés", "Hidden"),
    ("Suivre", "Follow"),
    ("Nom du dossier", "Folder name"),
    ("Nom du fichier", "File name"),
    ("Nouveau fichier", "New file"),
    ("Nouveau dossier", "New folder"),
    ("Renommer", "Rename"),
    ("Prendre comme racine", "Use as root"),
    ("Copier le chemin", "Copy path"),
    ("Montrer dans HyprFiles", "Show in HyprFiles"),
    ("Montrer dans les fichiers", "Show in file manager"),
    ("Mettre à la corbeille", "Move to trash"),
    ("« {} » mis à la corbeille", "“{}” moved to the trash"),
    ("Explorateur de fichiers", "File explorer"),
    (
        "intégré à HyprNote, avec les composants de HyprFiles",
        "built into HyprNote, with HyprFiles components",
    ),
    (
        "Parcourt les dossiers dans le volet de gauche (onglet Fichiers) : ouvrir dans un onglet, créer, renommer, mettre à la corbeille, glisser vers d'autres applications.",
        "Browses folders in the left pane (Files tab): open in a tab, create, rename, move to the trash, drag to other applications.",
    ),
    (
        "Lire et modifier les fichiers que vous choisissez",
        "Read and change the files you choose",
    ),
    ("Montrer les fichiers", "Show files"),
    ("Recherche", "Search"),
    // Gros fichiers en lecture (MLG-711).
    // Gros fichiers modifiés (MLG-712).
    ("Modifier", "Edit"),
    ("Refaire", "Redo"),
    (
        "Ligne {} du fichier, dans l'éditeur",
        "Line {} of the file, in the editor",
    ),
    (
        "Lignes {} à {} du fichier, dans l'éditeur",
        "Lines {} to {} of the file, in the editor",
    ),
    ("Abandonner", "Discard"),
    ("Terminer", "Done"),
    ("Enregistrement… {} %", "Saving… {}%"),
    (
        "Terminer (Échap) rend le passage au fichier ; Ctrl+S l'enregistre",
        "Done (Esc) puts the passage back into the file; Ctrl+S saves it",
    ),
    (
        "{} modification(s) en attente : Ctrl+S pour enregistrer",
        "{} pending change(s): Ctrl+S to save",
    ),
    (
        "Gros fichier : seul l'écran est en mémoire",
        "Large file: only what is on screen is in memory",
    ),
    (
        "Ce fichier a changé sur le disque : le relire perd vos modifications en attente.",
        "This file changed on disk: reloading it drops your pending changes.",
    ),
    (
        "Ce passage ne peut pas être rendu au fichier",
        "This passage cannot be put back into the file",
    ),
    ("Enregistré", "Saved"),
    ("Pas enregistré : {}", "Not saved: {}"),
    ("Enregistrement en cours : un instant", "Saving: one moment"),
    (
        "Passage trop gros pour l'éditeur (4 Mio au plus) : sélectionnez moins de lignes",
        "Passage too large for the editor (4 MiB at most): select fewer lines",
    ),
    (
        "Ce passage n'est pas du texte UTF-8 : il n'est pas modifiable",
        "This passage is not UTF-8 text: it cannot be edited",
    ),
    (
        "Trop de modifications en attente : enregistrez (Ctrl+S) avant de continuer",
        "Too many pending changes: save (Ctrl+S) before going on",
    ),
    ("Chercher", "Find"),
    ("Aller à la ligne", "Go to line"),
    ("Recherche…", "Searching…"),
    ("Rechercher dans le fichier", "Find in the file"),
    ("Ligne", "Line"),
    ("Index interrompu : {}", "Indexing stopped: {}"),
    ("{} lignes, {}", "{} lines, {}"),
    (
        "Indexation {} % : {} lignes vues, {}",
        "Indexing {}%: {} lines so far, {}",
    ),
    ("Fichier vide", "Empty file"),
    ("Lecture…", "Reading…"),
    ("{} ligne(s) copiée(s)", "{} line(s) copied"),
    (
        "Sélection trop grosse pour être copiée (64 Mio au plus)",
        "Selection too large to copy (64 MiB at most)",
    ),
    ("Plus d'occurrence dans ce sens", "No more matches this way"),
    (
        "Ligne pas encore indexée : un instant",
        "Line not indexed yet: one moment",
    ),
    ("Le fichier a {} lignes", "The file has {} lines"),
    (
        "Trouvé plus loin que l'index : un instant",
        "Found past the index: one moment",
    ),
    ("Précédent (alt+←)", "Back (alt+←)"),
    ("Suivant (alt+→)", "Forward (alt+→)"),
    ("Dossier parent (alt+↑)", "Parent folder (alt+↑)"),
    ("Dossier personnel (alt+origine)", "Home folder (alt+home)"),
    ("Relire (F5)", "Reload (F5)"),
    (
        "Chercher (nom, ext:md, content:…)",
        "Search (name, ext:md, content:…)",
    ),
    ("Dans {}", "In {}"),
    (
        "Mots du nom, ou ext:, type:, path:, content:, size:>1mb, modified:today ; OR, NOT, guillemets.",
        "Words of the name, or ext:, type:, path:, content:, size:>1mb, modified:today; OR, NOT, quotes.",
    ),
    ("Recherche… {} trouvés", "Searching… {} found"),
    (
        "{} trouvés (recherche limitée)",
        "{} found (search limited)",
    ),
    ("Rien trouvé", "Nothing found"),
    ("{} trouvés", "{} found"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque `t("…")` de la crate a sa traduction.
    #[test]
    fn table_complete() {
        let src = [
            include_str!("app.rs"),
            include_str!("app/apercu.rs"),
            include_str!("ui/mod.rs"),
            include_str!("ui/apercu.rs"),
            include_str!("ui/panneau.rs"),
            include_str!("ui/fichiers.rs"),
            include_str!("app/fichiers.rs"),
            include_str!("ui/lecture.rs"),
            include_str!("app/lecture.rs"),
        ];
        let mut vus = 0;
        for s in src {
            for (i, _) in s.match_indices('(') {
                // `t("…")` et `tf("…", …)`, pas `creer_libre("…")`, le texte
                // éventuellement à la ligne suivante.
                let avant = s[..i].trim_end_matches('f');
                let Some(avant) = avant.strip_suffix('t') else {
                    continue;
                };
                if avant.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(lit) = s[i + 1..].trim_start().strip_prefix('"') else {
                    continue;
                };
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
