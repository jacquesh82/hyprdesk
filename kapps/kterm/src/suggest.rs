//! Texte fantôme (MLG-575) : la suite la plus probable de la ligne en cours,
//! tirée de l'historique. Rien que de la mémoire : appelée à chaque frappe.

use crate::history::{History, NOT_FOUND};
use std::path::Path;

/// Suite à proposer après `line` : celle de la meilleure commande de
/// l'historique qui commence par `line`. Ordre de préférence : lancée dans
/// le même dossier, puis lancée d'habitude après `previous`, puis la plus
/// récente. Une commande que le shell n'a pas trouvée la dernière fois
/// (faute de frappe) n'est pas proposée.
pub fn suggest(
    line: &str,
    cwd: Option<&Path>,
    previous: Option<&str>,
    history: &History,
) -> Option<String> {
    if line.is_empty() || line.starts_with(' ') {
        return None;
    }
    let entries = history.entries();
    // Commandes déjà vues en remontant : seule la plus récente de chaque
    // commande dit si elle a échoué.
    let mut failed = std::collections::HashSet::new();
    let mut best: Option<(u8, &str)> = None;
    for (i, e) in entries.iter().enumerate().rev() {
        if e.cmd.len() <= line.len() || !e.cmd.starts_with(line) {
            continue;
        }
        if e.status == Some(NOT_FOUND) {
            failed.insert(e.cmd.as_str());
            continue;
        }
        if failed.contains(e.cmd.as_str()) {
            continue;
        }
        let here = cwd.is_some() && e.cwd.as_deref() == cwd;
        // « Après » n'a de sens que dans l'historique de HyprTerm (daté).
        let after = previous.is_some()
            && e.at != 0
            && i > 0
            && entries[i - 1].at != 0
            && Some(entries[i - 1].cmd.as_str()) == previous;
        let score = u8::from(here) * 2 + u8::from(after);
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, &e.cmd));
            if score == 3 {
                break;
            }
        }
    }
    best.map(|(_, cmd)| cmd[line.len()..].to_owned())
}

/// Premier mot d'une suite, avec les espaces qui le précèdent (acceptation
/// mot à mot).
pub fn first_word(suffix: &str) -> &str {
    let lead = suffix.len() - suffix.trim_start().len();
    let rest = &suffix[lead..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    &suffix[..lead + end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Entry;

    fn history(items: &[(&str, Option<&str>, Option<i32>)]) -> History {
        let mut h = History::default();
        for (i, (cmd, cwd, status)) in items.iter().enumerate() {
            h.push(Entry {
                cmd: (*cmd).into(),
                cwd: cwd.map(Into::into),
                at: 100 + i as u64,
                status: *status,
            });
        }
        h
    }

    fn s(line: &str, cwd: Option<&str>, prev: Option<&str>, h: &History) -> Option<String> {
        suggest(line, cwd.map(Path::new), prev, h)
    }

    #[test]
    fn la_plus_récente() {
        let h = history(&[
            ("git status", None, None),
            ("git stash", None, None),
            ("ls", None, None),
        ]);
        assert_eq!(s("git st", None, None, &h).as_deref(), Some("ash"));
        assert_eq!(s("g", None, None, &h).as_deref(), Some("it stash"));
        // Déjà entière, inconnue, vide, espace en tête : rien.
        assert_eq!(s("ls", None, None, &h), None);
        assert_eq!(s("make", None, None, &h), None);
        assert_eq!(s("", None, None, &h), None);
        assert_eq!(s(" g", None, None, &h), None);
        // La casse compte.
        assert_eq!(s("Git", None, None, &h), None);
    }

    #[test]
    fn même_dossier_d_abord() {
        let h = history(&[
            ("cargo test -p vt", Some("/src/a"), None),
            ("cargo build", Some("/src/b"), None),
            ("cargo run", None, None),
        ]);
        assert_eq!(
            s("cargo ", Some("/src/a"), None, &h).as_deref(),
            Some("test -p vt")
        );
        assert_eq!(
            s("cargo ", Some("/src/b"), None, &h).as_deref(),
            Some("build")
        );
        assert_eq!(
            s("cargo ", Some("/ailleurs"), None, &h).as_deref(),
            Some("run")
        );
        assert_eq!(s("cargo ", None, None, &h).as_deref(), Some("run"));
    }

    #[test]
    fn ce_qui_suit_d_habitude() {
        let h = history(&[
            ("git add -A", None, None),
            ("git commit -m x", None, None),
            ("git push", None, None),
            ("git clean", None, None),
        ]);
        assert_eq!(
            s("git c", None, Some("git add -A"), &h).as_deref(),
            Some("ommit -m x")
        );
        assert_eq!(s("git c", None, Some("ls"), &h).as_deref(), Some("lean"));
        // Le dossier pèse plus que la suite.
        let h = history(&[
            ("make", None, None),
            ("make test", None, None),
            ("make install", Some("/p"), None),
        ]);
        assert_eq!(
            s("make ", Some("/p"), Some("make"), &h).as_deref(),
            Some("install")
        );
    }

    #[test]
    fn commande_introuvable_écartée() {
        let h = history(&[
            ("gti status", None, None),
            ("gti status", None, Some(NOT_FOUND)),
            ("git status", None, None),
        ]);
        assert_eq!(s("g", None, None, &h).as_deref(), Some("it status"));
        assert_eq!(s("gt", None, None, &h), None);
        // Retrouvée depuis (installée entre-temps) : de nouveau proposée.
        let h = history(&[("rg x", None, Some(NOT_FOUND)), ("rg x", None, None)]);
        assert_eq!(s("rg", None, None, &h).as_deref(), Some(" x"));
    }

    #[test]
    fn mot_à_mot() {
        assert_eq!(first_word("it status"), "it");
        assert_eq!(first_word(" status -s"), " status");
        assert_eq!(first_word("fin"), "fin");
        assert_eq!(first_word(""), "");
    }
}
