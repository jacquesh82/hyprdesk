//! Côté hyprdesk : appeler le helper par pkexec. L'agent polkit (celui de
//! hyprdesk) montre le message de l'action du verbe et demande le mot de
//! passe. Appel bloquant : hors du fil de l'interface.

use crate::{Family, Verb};
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Aucun helper root ne connaît ce verbe (pas encore installé, ou plus
    /// ancien) : l'appelant garde son ancien chemin.
    Unavailable,
    /// Mot de passe refusé ou fenêtre fermée.
    Denied,
    /// Le geste a échoué : le message de l'outil ou du helper.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unavailable => f.write_str(hyprdesk_i18n::tr(
                "hyprdesk-helper absent : installez le paquet hyprdesk ou relancez scripts/install.sh.",
            )),
            Error::Denied => f.write_str(hyprdesk_i18n::tr("autorisation refusée")),
            Error::Failed(s) => f.write_str(s),
        }
    }
}

/// Ce que répond `hyprdesk-helper verbs` : version du protocole et familles.
pub fn parse_verbs(out: &str) -> (u32, Vec<Family>) {
    let mut protocol = 0;
    let mut families = Vec::new();
    for l in out.lines() {
        if let Some(n) = l.strip_prefix("protocol ") {
            protocol = n.trim().parse().unwrap_or(0);
        } else if let Some(f) = Family::from_word(l.trim()) {
            families.push(f);
        }
    }
    (protocol, families)
}

/// Ce que dit `hyprdesk-helper verbs` (le texte que [`parse_verbs`] lit).
pub fn verbs_text() -> String {
    let mut s = format!("protocol {}\n", crate::PROTOCOL);
    for f in Family::ALL {
        s.push_str(f.word());
        s.push('\n');
    }
    s
}

type Probe = ((String, Option<std::time::SystemTime>), Vec<Family>);

/// Familles d'un helper, relevées sans root et retenues tant que le fichier
/// ne change pas.
fn families(path: &'static str) -> Vec<Family> {
    static CACHE: Mutex<Vec<Probe>> = Mutex::new(Vec::new());
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let key = (path.to_string(), mtime);
    if let Some((_, f)) = CACHE.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return f.clone();
    }
    let f = Command::new(path)
        .arg("verbs")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_verbs(&String::from_utf8_lossy(&o.stdout)).1)
        .unwrap_or_default();
    let mut c = CACHE.lock().unwrap();
    c.retain(|(k, _)| k.0 != path);
    c.push((key, f.clone()));
    f
}

/// Le helper root qui connaît cette famille de verbes.
pub fn helper_for(family: Family) -> Option<&'static str> {
    crate::trust::installed()
        .into_iter()
        .find(|p| families(p).contains(&family))
}

/// Lance le verbe en root par pkexec.
pub fn run(v: &Verb) -> Result<(), Error> {
    run_input(v, None)
}

/// [`run`], avec `input` écrit sur l'entrée du helper : un secret (mot de
/// passe) n'apparaît ainsi dans aucune ligne de commande.
pub fn run_input(v: &Verb, input: Option<&[u8]>) -> Result<(), Error> {
    v.validate().map_err(Error::Failed)?;
    let helper = helper_for(v.family()).ok_or(Error::Unavailable)?;
    let mut child = Command::new("pkexec")
        .arg(helper)
        .args(v.args())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Failed(hyprdesk_i18n::tr!("pkexec : {e}", e = e)))?;
    if let (Some(data), Some(mut stdin)) = (input, child.stdin.take()) {
        use std::io::Write;
        // Le helper ne lit qu'une fois autorisé : l'écriture attend
        // l'agent polkit. Une erreur (helper déjà sorti) se lit au code.
        let _ = stdin.write_all(data);
    }
    let o = child
        .wait_with_output()
        .map_err(|e| Error::Failed(hyprdesk_i18n::tr!("pkexec : {e}", e = e)))?;
    match o.status.code() {
        Some(0) => Ok(()),
        // pkexec : 126 (refusé), 127 (fenêtre d'autorisation fermée).
        Some(126 | 127) => Err(Error::Denied),
        code => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            Err(Error::Failed(if err.is_empty() {
                hyprdesk_i18n::tr!(
                    "hyprdesk-helper a échoué (code {c})",
                    c = code.map_or("?".to_string(), |c| c.to_string())
                )
            } else {
                err
            }))
        }
    }
}

/// [`run`], ou l'ancien chemin de l'appelant tant qu'aucun helper root ne
/// connaît le verbe (un paquet plus ancien que hyprdesk : MLG-507). Les
/// erreurs en texte, comme les gestes l'affichent.
pub fn run_or(v: &Verb, legacy: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    match run(v) {
        Err(Error::Unavailable) => legacy(),
        r => r.map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbes_relus() {
        let (p, f) = parse_verbs(&verbs_text());
        assert_eq!(p, crate::PROTOCOL);
        assert_eq!(f, Family::ALL.to_vec());
        assert_eq!(
            parse_verbs("protocol 7\nprinter\nfuture-thing\n"),
            (7, vec![Family::Printer])
        );
    }

    /// Un argument dangereux est refusé avant pkexec : ni helper cherché, ni
    /// mot de passe demandé.
    #[test]
    fn refus_avant_pkexec() {
        let r = run(&Verb::GroupCreate {
            name: "Root".into(),
        });
        assert!(matches!(r, Err(Error::Failed(_))), "{r:?}");
    }
}
