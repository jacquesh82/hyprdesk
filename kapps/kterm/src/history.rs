//! Historique des commandes (MLG-575), source du texte fantôme.
//!
//! Deux origines : les historiques des shells (bash, zsh, fish), lus une
//! fois au démarrage, et l'historique propre à HyprTerm
//! (`$XDG_STATE_HOME/hyprterm/history.jsonl`, droits 600), où chaque
//! commande annoncée par le shell (OSC 133 ; C) est notée avec son dossier.
//! C'est ce dernier qui permet de préférer ce qui a été lancé dans le même
//! dossier, et d'écarter ce que le shell n'a pas trouvé (code 127).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Entrées gardées par fichier lu.
const MAX_ENTRIES: usize = 20_000;

/// Longueur maximale d'une commande retenue.
const MAX_COMMAND: usize = 500;

/// Code de sortie d'un shell qui n'a pas trouvé la commande.
pub const NOT_FOUND: i32 = 127;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub cmd: String,
    /// Dossier où elle a été lancée (inconnu pour l'historique d'un shell).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// Secondes depuis 1970 (0 : inconnu).
    #[serde(default)]
    pub at: u64,
    /// Code de sortie, quand il vaut d'être noté (127).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i32>,
}

impl Entry {
    pub fn now(cmd: String, cwd: Option<PathBuf>, status: Option<i32>) -> Entry {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Entry {
            cmd,
            cwd,
            at,
            status,
        }
    }
}

/// Une commande qu'on peut retenir et reproposer : une seule ligne, sans
/// caractère de contrôle, pas trop longue, sans espace en tête (convention
/// des shells pour « ne pas garder »). Rend la commande nettoyée.
pub fn keep(cmd: &str) -> Option<&str> {
    if cmd.starts_with(' ') {
        return None;
    }
    let c = cmd.trim_end();
    (!c.is_empty() && c.chars().count() <= MAX_COMMAND && !c.chars().any(char::is_control))
        .then_some(c)
}

/// Commandes, de la plus ancienne à la plus récente.
#[derive(Debug, Clone, Default)]
pub struct History {
    entries: Vec<Entry>,
}

impl History {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn push(&mut self, e: Entry) {
        self.entries.push(e);
    }

    /// Ajoute, après ce qui vient d'être lu sur disque, ce qui a été noté
    /// en mémoire entre-temps.
    pub fn followed_by(mut self, newer: History) -> History {
        self.entries.extend(newer.entries);
        self
    }

    /// Lit les historiques des shells puis celui de HyprTerm (le plus
    /// fiable : il vient en dernier, donc en tête des propositions). Lecture
    /// de disque : à appeler hors du fil de l'interface.
    pub fn load() -> History {
        let mut entries = Vec::new();
        if let Some(home) = std::env::home_dir() {
            let shell = hyprterm_pty::user_shell();
            let shell = shell.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let abs = |name: &str| {
                std::env::var_os(name)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            };
            let bash = abs("HISTFILE")
                .filter(|_| shell == "bash")
                .unwrap_or_else(|| home.join(".bash_history"));
            let zsh = abs("ZDOTDIR")
                .unwrap_or_else(|| home.clone())
                .join(".zsh_history");
            let fish = abs("XDG_DATA_HOME")
                .unwrap_or_else(|| home.join(".local/share"))
                .join("fish/fish_history");
            // Le shell de l'utilisateur en dernier : c'est le plus récent.
            type Parse = fn(&str) -> Vec<String>;
            let mut files: Vec<(&str, PathBuf, Parse)> = vec![
                ("fish", fish, parse_fish),
                ("zsh", zsh, parse_zsh),
                ("bash", bash, parse_bash),
            ];
            files.sort_by_key(|(name, _, _)| *name == shell);
            for (_, path, parse) in files {
                if let Some(text) = read_tail(&path) {
                    entries.extend(parse(&text).into_iter().map(|cmd| Entry {
                        cmd,
                        cwd: None,
                        at: 0,
                        status: None,
                    }));
                }
            }
        }
        if let Some(text) = own_path().and_then(|p| read_tail(&p)) {
            entries.extend(parse_own(&text));
        }
        History { entries }
    }
}

/// Fin d'un fichier (au plus quelques Mo), en texte ; les octets qui ne sont
/// pas de l'UTF-8 sont remplacés.
fn read_tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    const MAX_BYTES: u64 = 4 << 20;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let cut = len > MAX_BYTES;
    if cut {
        f.seek(SeekFrom::Start(len - MAX_BYTES)).ok()?;
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // Coupé au milieu d'une ligne : elle tombe.
    Some(match text.split_once('\n') {
        Some((_, rest)) if cut => rest.to_owned(),
        _ => text.into_owned(),
    })
}

/// Dernières commandes retenues d'une suite de lignes.
fn tail(cmds: Vec<String>) -> Vec<String> {
    let skip = cmds.len().saturating_sub(MAX_ENTRIES);
    cmds.into_iter().skip(skip).collect()
}

/// `~/.bash_history` : une commande par ligne ; `#1700000000` date la
/// suivante quand `HISTTIMEFORMAT` est posé.
pub fn parse_bash(text: &str) -> Vec<String> {
    tail(
        text.lines()
            .filter(|l| {
                !(l.starts_with('#') && l.len() > 1 && l[1..].bytes().all(|b| b.is_ascii_digit()))
            })
            .filter_map(keep)
            .map(str::to_owned)
            .collect(),
    )
}

/// `~/.zsh_history` : `commande`, ou `: date:durée;commande` (format
/// étendu). Une commande qui continue sur la ligne suivante (`\` final)
/// n'est pas retenue.
pub fn parse_zsh(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut continued = false;
    for l in text.lines() {
        let was = std::mem::replace(&mut continued, l.ends_with('\\'));
        if was || continued {
            continue;
        }
        let cmd = l
            .strip_prefix(": ")
            .and_then(|r| r.split_once(';'))
            .filter(|(meta, _)| meta.bytes().all(|b| b.is_ascii_digit() || b == b':'))
            .map_or(l, |(_, cmd)| cmd);
        // zsh encode à sa façon les octets hors ASCII : illisibles ici.
        if cmd.contains('\u{fffd}') {
            continue;
        }
        out.extend(keep(cmd).map(str::to_owned));
    }
    tail(out)
}

/// `fish_history` : `- cmd: commande`, `\n` et `\\` échappés.
pub fn parse_fish(text: &str) -> Vec<String> {
    tail(
        text.lines()
            .filter_map(|l| l.strip_prefix("- cmd: "))
            .filter(|c| !c.contains("\\n"))
            .map(|c| c.replace("\\\\", "\\"))
            .filter_map(|c| keep(&c).map(str::to_owned))
            .collect(),
    )
}

/// Historique de HyprTerm : un objet JSON par ligne ; une ligne illisible
/// est ignorée.
pub fn parse_own(text: &str) -> Vec<Entry> {
    let all: Vec<Entry> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Entry>(l).ok())
        .filter(|e| keep(&e.cmd) == Some(e.cmd.as_str()))
        .collect();
    let skip = all.len().saturating_sub(MAX_ENTRIES);
    all.into_iter().skip(skip).collect()
}

/// Fichier de l'historique de HyprTerm (à côté des options).
fn own_path() -> Option<PathBuf> {
    crate::options::state_dir().map(|d| d.join("history.jsonl"))
}

/// Note une commande dans l'historique de HyprTerm (ajout en fin de
/// fichier, créé en 600). Écriture de disque : hors du fil de l'interface.
pub fn record(e: &Entry) {
    use std::io::Write;
    let Some(path) = own_path() else { return };
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let mut o = std::fs::OpenOptions::new();
    o.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    if let Ok(mut f) = o.open(&path)
        && let Ok(mut line) = serde_json::to_string(e)
    {
        line.push('\n');
        let _ = f.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commandes_retenues() {
        assert_eq!(keep("git status  "), Some("git status"));
        assert_eq!(keep(" secret"), None);
        assert_eq!(keep(""), None);
        assert_eq!(keep("a\nb"), None);
        assert_eq!(keep(&"x".repeat(MAX_COMMAND + 1)), None);
    }

    #[test]
    fn historique_de_bash() {
        let text = "ls -la\n#1700000000\ngit status\n\n#pas une date\n secret\n";
        assert_eq!(parse_bash(text), ["ls -la", "git status", "#pas une date"]);
    }

    #[test]
    fn historique_de_zsh() {
        let text = ": 1700000000:0;cargo build\nmake\n: 1700000001:2;for i in a\\\ndo echo; done\n: 1700000002:0;echo a;b\n";
        assert_eq!(parse_zsh(text), ["cargo build", "make", "echo a;b"]);
    }

    #[test]
    fn historique_de_fish() {
        let text = "- cmd: git log\n  when: 1700000000\n  paths:\n    - src\n- cmd: echo a\\nb\n- cmd: echo C:\\\\x\n";
        assert_eq!(parse_fish(text), ["git log", "echo C:\\x"]);
    }

    #[test]
    fn historique_de_hyprterm() {
        let e = Entry {
            cmd: "cargo test".into(),
            cwd: Some("/src".into()),
            at: 12,
            status: None,
        };
        let bad = Entry {
            cmd: "gti".into(),
            cwd: None,
            at: 13,
            status: Some(NOT_FOUND),
        };
        let text = format!(
            "{}\nligne cassée\n{}\n{{\"cmd\":\" secret\"}}\n",
            serde_json::to_string(&e).unwrap(),
            serde_json::to_string(&bad).unwrap()
        );
        assert_eq!(parse_own(&text), [e, bad]);
        // Un fichier d'une autre version : champs absents tolérés.
        assert_eq!(parse_own("{\"cmd\":\"ls\"}\n")[0].cmd, "ls");
    }
}
