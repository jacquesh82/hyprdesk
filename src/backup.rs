//! Sauvegarde des données façon Time Machine (MLG-374) : le dossier
//! personnel copié par `restic` vers un disque externe, un dossier ou un
//! serveur SFTP, à l'heure ou chaque jour.
//!
//! Service du cœur : la page Réglages → Sauvegarde et le module de barre ne
//! font que lire son état et le commander.
//!
//! - **Destination** : un chemin ou `sftp:utilisateur@hôte:/chemin`. Un chemin
//!   sous `/run/media`, `/media` ou `/mnt` est un disque amovible : tant qu'il
//!   n'est pas monté, la sauvegarde attend son retour sans se dire en échec.
//! - **Mot de passe** du dépôt (chiffré par restic) : dans le trousseau
//!   (Secret Service, `secret-tool`, attributs `service=hyprdesk-backup` et
//!   `repository=repo-<empreinte>`), lu par restic au moyen de
//!   `RESTIC_PASSWORD_COMMAND`. Jamais écrit en clair.
//! - **Planification** : minuteur systemd utilisateur `hyprdesk-backup.timer`
//!   (`Persistent=true`), qui lance `hyprdesk backup run`.
//! - **Rétention** : après chaque copie, `forget --prune` garde des copies
//!   horaires, quotidiennes et hebdomadaires (24, 30 et 52 par défaut).
//! - **Exclusions** : caches (`~/.cache` et tout dossier marqué
//!   `CACHEDIR.TAG`, dont les `target/` de cargo), corbeille, `node_modules`,
//!   environnements Python, stockage des conteneurs, tout dossier qui
//!   contient `.nobackup`, plus celles de l'utilisateur.
//! - **État** : `$XDG_STATE_HOME/hyprdesk/backup/state.json` (en cours et sa
//!   progression, dernière réussite, dernier échec, attente du disque).
//!
//! Ce fichier tient d'abord la logique pure : arguments et environnement de
//! restic, lecture de ses sorties `--json` et de ses codes de sortie, état et
//! résumé, unités systemd, nom d'un élément restauré.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{DateTime, FixedOffset, TimeZone};
use serde::{Deserialize, Serialize};

/// Suivi en direct, arrêt, historique, dossiers effectifs, trousseau (MLG-460).
pub mod live;

/// Étiquette des instantanés de hyprdesk (les autres ne sont pas touchés).
pub const TAG: &str = "hyprdesk";
/// Service des entrées du trousseau.
pub const KEYRING_SERVICE: &str = "hyprdesk-backup";
/// Nom des unités systemd (`.service`, `.timer`).
pub const UNIT: &str = "hyprdesk-backup";
/// Marque d'un dossier à ne pas sauvegarder.
pub const NOBACKUP: &str = ".nobackup";
pub mod profiles;
pub mod selections;
pub mod time_machine;

/// Racines des disques amovibles.
const REMOVABLE_ROOTS: &[&str] = &["/run/media/", "/media/", "/mnt/"];

/// Exclusions par défaut : `~/` est le dossier personnel, un motif sans `/`
/// vaut à toute profondeur (règle de restic).
pub const DEFAULT_EXCLUDES: &[&str] = &[
    "~/.cache",
    "~/.local/share/Trash",
    "~/.local/state/hyprdesk/backup",
    "~/.local/share/containers/storage",
    "~/.local/share/Steam/steamapps",
    "~/.var/app/*/cache",
    "node_modules",
    "__pycache__",
    ".venv",
];

// ---------------------------------------------------------------------------
// Destination

/// Où va la sauvegarde.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// Disque amovible (chemin sous `/run/media`, `/media`, `/mnt`).
    Disk(PathBuf),
    /// Dossier local.
    Folder(PathBuf),
    /// Serveur SFTP : `sftp:utilisateur@hôte:/chemin`.
    Sftp(String),
}

/// La destination peut-elle recevoir une copie maintenant ?
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    Ready,
    /// Disque amovible non monté : on attend son retour.
    DiskAbsent,
    /// Serveur distant : on ne le saura qu'en essayant.
    Remote,
}

impl Destination {
    /// Destination d'un réglage (`None` : aucune, la sauvegarde est coupée).
    /// `~/` est le dossier personnel.
    pub fn parse(s: &str, home: &Path) -> Option<Destination> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(rest) = s.strip_prefix("sftp:") {
            return (!rest.is_empty()).then(|| Destination::Sftp(s.to_string()));
        }
        let p = expand(s, home);
        if !p.is_absolute() {
            return None;
        }
        let text = p.to_string_lossy();
        if REMOVABLE_ROOTS.iter().any(|r| text.starts_with(r)) {
            Some(Destination::Disk(p))
        } else {
            Some(Destination::Folder(p))
        }
    }

    /// Dépôt au sens de restic (`RESTIC_REPOSITORY`).
    pub fn repository(&self) -> String {
        match self {
            Destination::Disk(p) | Destination::Folder(p) => p.to_string_lossy().into_owned(),
            Destination::Sftp(s) => s.clone(),
        }
    }

    pub fn removable(&self) -> bool {
        matches!(self, Destination::Disk(_))
    }

    /// Disponibilité d'après les montages (`/proc/self/mounts`).
    pub fn availability(&self, mounts: &str) -> Availability {
        match self {
            Destination::Sftp(_) => Availability::Remote,
            Destination::Folder(_) => Availability::Ready,
            Destination::Disk(p) => match mount_of(p, mounts) {
                Some(m) if REMOVABLE_ROOTS.iter().any(|r| m.starts_with(r)) => Availability::Ready,
                _ => Availability::DiskAbsent,
            },
        }
    }
}

/// `~` et `~/…` vers le dossier personnel.
pub fn expand(s: &str, home: &Path) -> PathBuf {
    if s == "~" {
        home.to_path_buf()
    } else if let Some(rest) = s.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(s)
    }
}

/// Champ de `/proc/self/mounts` (espaces et autres écrits `\040`…).
fn unescape_mount(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0');
            out.push(v);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Point de montage qui porte `path` : le plus long qui en est un préfixe.
pub fn mount_of(path: &Path, mounts: &str) -> Option<String> {
    mounts
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(unescape_mount)
        .filter(|m| path.starts_with(m))
        .max_by_key(|m| m.len())
}

/// Disques amovibles montés (sous `/run/media/<utilisateur>/`, `/media/` ou
/// `/mnt/`), proposés comme destination dans Réglages → Sauvegarde : les
/// points de montage eux-mêmes, sans les dossiers intermédiaires
/// (`/run/media/jacques`), dans l'ordre de `mounts`.
pub fn removable_mounts(mounts: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for m in mounts
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(unescape_mount)
    {
        let Some(rest) = REMOVABLE_ROOTS.iter().find_map(|r| m.strip_prefix(r)) else {
            continue;
        };
        // `/run/media/<utilisateur>/<disque>` : deux niveaux ; ailleurs un.
        let depth = rest.split('/').filter(|s| !s.is_empty()).count();
        let wanted = if m.starts_with("/run/media/") { 2 } else { 1 };
        let p = PathBuf::from(&m);
        if depth >= wanted && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Dossier du dépôt sur un disque choisi dans la page.
pub fn disk_destination(mount: &Path) -> String {
    mount
        .join("hyprdesk-sauvegarde")
        .to_string_lossy()
        .into_owned()
}

/// Le minuteur est-il à refaire ? Destination ou fréquence changées.
pub fn needs_reschedule(before: &Options, after: &Options) -> bool {
    before.destination.trim() != after.destination.trim() || before.schedule != after.schedule
}

// ---------------------------------------------------------------------------
// Réglages

/// Fréquence des copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Schedule {
    /// À la demande seulement.
    Off,
    #[default]
    Hourly,
    Daily,
}

impl Schedule {
    pub const ALL: &[&str] = &["off", "hourly", "daily"];

    pub fn parse(s: &str) -> Option<Schedule> {
        match s.trim() {
            "off" => Some(Schedule::Off),
            "hourly" => Some(Schedule::Hourly),
            "daily" => Some(Schedule::Daily),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Schedule::Off => "off",
            Schedule::Hourly => "hourly",
            Schedule::Daily => "daily",
        }
    }

    /// Intervalle entre deux copies (secondes).
    pub fn period(self) -> Option<i64> {
        match self {
            Schedule::Off => None,
            Schedule::Hourly => Some(3600),
            Schedule::Daily => Some(86_400),
        }
    }

    /// `OnCalendar=` du minuteur.
    pub fn on_calendar(self) -> Option<&'static str> {
        match self {
            Schedule::Off => None,
            Schedule::Hourly => Some("hourly"),
            Schedule::Daily => Some("daily"),
        }
    }
}

/// Rétention : nombre de copies gardées par période.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keep {
    pub hourly: u32,
    pub daily: u32,
    pub weekly: u32,
}

impl Default for Keep {
    fn default() -> Self {
        Keep {
            hourly: 24,
            daily: 30,
            weekly: 52,
        }
    }
}

/// Réglages de la sauvegarde.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// Chemin ou `sftp:…` ; vide : aucune sauvegarde.
    pub destination: String,
    /// Dossiers sauvegardés choisis dans les Réglages.
    pub sources: Vec<String>,
    /// Exclusions de l'utilisateur, en plus de `DEFAULT_EXCLUDES`.
    pub exclude: Vec<String>,
    pub schedule: Schedule,
    pub keep: Keep,
    /// Dépôt qui conserve l'état et les sélections d'avant les profils.
    pub legacy_repository: Option<String>,
}

/// Liste d'un réglage texte : séparée par des virgules ou des retours.
pub fn split_list(s: &str) -> Vec<String> {
    s.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

impl Options {
    pub fn destination(&self, home: &Path) -> Option<Destination> {
        Destination::parse(&self.destination, home)
    }

    fn repository_state_dir(&self) -> PathBuf {
        profiles::storage_dir(state_dir(), self, &home())
    }

    /// Dossiers à copier depuis les Réglages, en chemins absolus.
    pub fn source_paths(&self, home: &Path) -> Vec<PathBuf> {
        self.sources
            .iter()
            .map(|s| expand(s.trim(), home))
            .filter(|p| p.is_absolute())
            .collect()
    }

    /// Contenu du fichier d'exclusions (`--exclude-file`), une ligne par motif.
    pub fn exclude_file(&self, home: &Path) -> String {
        let mut out = String::from("# Écrit par hyprdesk (sauvegarde) : refait à chaque copie.\n");
        let mut seen: Vec<String> = Vec::new();
        for e in DEFAULT_EXCLUDES
            .iter()
            .map(|s| s.to_string())
            .chain(self.exclude.iter().cloned())
        {
            let e = e.trim();
            if e.is_empty() {
                continue;
            }
            let line = if e == "~" || e.starts_with("~/") {
                expand(e, home).to_string_lossy().into_owned()
            } else {
                e.to_string()
            };
            if !seen.contains(&line) {
                out.push_str(&line);
                out.push('\n');
                seen.push(line);
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Arguments et environnement de restic

pub fn init_args() -> Vec<String> {
    vec!["init".into(), "--json".into()]
}

/// Arguments communs à `restic backup`, avant les sources.
pub fn backup_args(exclude_file: &Path) -> Vec<String> {
    let mut v: Vec<String> = [
        "backup",
        "--json",
        "--tag",
        TAG,
        "--exclude-caches",
        "--exclude-if-present",
        NOBACKUP,
        "--exclude-file",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.push(exclude_file.to_string_lossy().into_owned());
    v
}

/// `restic forget --prune` selon la rétention (au moins la dernière copie).
pub fn forget_args(k: Keep) -> Vec<String> {
    let mut v: Vec<String> = ["forget", "--json", "--tag", TAG]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for (flag, n) in [
        ("--keep-hourly", k.hourly),
        ("--keep-daily", k.daily),
        ("--keep-weekly", k.weekly),
    ] {
        if n > 0 {
            v.push(flag.into());
            v.push(n.to_string());
        }
    }
    if k.hourly == 0 && k.daily == 0 && k.weekly == 0 {
        v.push("--keep-last".into());
        v.push("1".into());
    }
    v.push("--prune".into());
    v
}

pub fn snapshots_args() -> Vec<String> {
    ["snapshots", "--json", "--tag", TAG]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Contenu d'un dossier d'un instantané (le dossier et ses enfants directs).
pub fn ls_args(snapshot: &str, dir: &Path) -> Vec<String> {
    vec![
        "ls".into(),
        "--json".into(),
        snapshot.into(),
        dir.to_string_lossy().into_owned(),
    ]
}

/// Restaure `path` de l'instantané sous `target` (chemin complet recréé).
pub fn restore_args(snapshot: &str, path: &Path, target: &Path) -> Vec<String> {
    let literal = path
        .to_string_lossy()
        .chars()
        .flat_map(|c| {
            matches!(c, '\\' | '[' | ']' | '?' | '*')
                .then_some('\\')
                .into_iter()
                .chain([c])
        })
        .collect();
    vec![
        "restore".into(),
        "--json".into(),
        snapshot.into(),
        "--target".into(),
        target.to_string_lossy().into_owned(),
        "--include".into(),
        literal,
    ]
}

/// Empreinte stable d'un dépôt (FNV-1a 64 bits) : attribut du trousseau
/// sans caractère à protéger dans `RESTIC_PASSWORD_COMMAND`.
pub fn fingerprint(repo: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in repo.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("repo-{h:016x}")
}

/// Attributs de l'entrée du trousseau d'un dépôt.
pub fn keyring_attrs(repo: &str) -> [String; 4] {
    [
        "service".into(),
        KEYRING_SERVICE.into(),
        "repository".into(),
        fingerprint(repo),
    ]
}

/// Commande qui donne le mot de passe à restic.
pub fn password_command(repo: &str) -> String {
    format!("secret-tool lookup {}", keyring_attrs(repo).join(" "))
}

/// Environnement de restic pour ce dépôt (progression chaque seconde).
pub fn env(repo: &str) -> Vec<(&'static str, String)> {
    vec![
        ("RESTIC_REPOSITORY", repo.to_string()),
        ("RESTIC_PASSWORD_COMMAND", password_command(repo)),
        ("RESTIC_PROGRESS_FPS", "1".into()),
    ]
}

// ---------------------------------------------------------------------------
// Sorties de restic

/// Bilan d'une copie (`message_type = summary`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BackupSummary {
    pub snapshot_id: String,
    pub files_new: u64,
    pub files_changed: u64,
    pub files_unmodified: u64,
    pub data_added: u64,
    pub total_files: u64,
    pub total_bytes: u64,
    pub duration: f64,
}

/// Une ligne de `restic backup --json`.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Status {
        /// 0 à 1.
        percent: f64,
        files_done: u64,
        total_files: u64,
        bytes_done: u64,
        total_bytes: u64,
        seconds_remaining: Option<u64>,
        /// Fichier en cours de lecture (`current_files`).
        current: Option<String>,
    },
    /// Fichier illisible : la copie continue.
    Error {
        item: String,
        message: String,
    },
    Summary(BackupSummary),
    /// Erreur fatale (`exit_error`).
    Exit {
        code: i32,
        message: String,
    },
    Other,
}

fn u(v: &serde_json::Value, k: &str) -> u64 {
    v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0)
}

fn s(v: &serde_json::Value, k: &str) -> String {
    v.get(k)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Lit une ligne de `restic … --json` (`None` : pas du JSON).
pub fn parse_event(line: &str) -> Option<Event> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    Some(match v.get("message_type").and_then(|t| t.as_str()) {
        Some("status") => Event::Status {
            percent: v
                .get("percent_done")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0),
            files_done: u(&v, "files_done"),
            total_files: u(&v, "total_files"),
            bytes_done: u(&v, "bytes_done"),
            total_bytes: u(&v, "total_bytes"),
            seconds_remaining: v.get("seconds_remaining").and_then(|x| x.as_u64()),
            current: v
                .get("current_files")
                .and_then(|c| c.as_array())
                .and_then(|a| a.iter().find_map(|x| x.as_str()))
                .map(String::from),
        },
        Some("error") => Event::Error {
            item: s(&v, "item"),
            message: v
                .get("error")
                .map(|e| s(e, "message"))
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| s(&v, "message")),
        },
        Some("summary") => Event::Summary(BackupSummary {
            snapshot_id: s(&v, "snapshot_id"),
            files_new: u(&v, "files_new"),
            files_changed: u(&v, "files_changed"),
            files_unmodified: u(&v, "files_unmodified"),
            data_added: u(&v, "data_added"),
            total_files: u(&v, "total_files_processed"),
            total_bytes: u(&v, "total_bytes_processed"),
            duration: v
                .get("total_duration")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0),
        }),
        Some("exit_error") => Event::Exit {
            code: v.get("code").and_then(|c| c.as_i64()).unwrap_or(1) as i32,
            message: s(&v, "message"),
        },
        _ => Event::Other,
    })
}

/// Un instantané du dépôt.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub id: String,
    pub short_id: String,
    pub time: DateTime<FixedOffset>,
    pub paths: Vec<String>,
    pub hostname: String,
    pub files: u64,
    pub bytes: u64,
}

/// `restic snapshots --json`, du plus ancien au plus récent.
pub fn parse_snapshots(json: &str) -> Vec<Snapshot> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str(json.trim()) else {
        return Vec::new();
    };
    let mut out: Vec<Snapshot> = list
        .iter()
        .filter_map(|v| {
            let time = DateTime::parse_from_rfc3339(v.get("time")?.as_str()?).ok()?;
            let summary = v.get("summary");
            Some(Snapshot {
                id: s(v, "id"),
                short_id: s(v, "short_id"),
                time,
                paths: v
                    .get("paths")
                    .and_then(|p| p.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                hostname: s(v, "hostname"),
                files: summary.map_or(0, |x| u(x, "total_files_processed")),
                bytes: summary.map_or(0, |x| u(x, "total_bytes_processed")),
            })
        })
        .collect();
    out.sort_by_key(|s| s.time);
    out
}

/// Nature d'un élément d'un instantané.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    File,
    Dir,
    Symlink,
    Other,
}

/// Un élément d'un instantané (`restic ls --json`).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub kind: NodeKind,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: Option<DateTime<FixedOffset>>,
}

/// Nœuds de `restic ls --json` (la ligne de l'instantané est sautée).
pub fn parse_ls(ndjson: &str) -> Vec<Node> {
    ndjson
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
        .filter(|v| v.get("struct_type").and_then(|t| t.as_str()) == Some("node"))
        .map(|v| Node {
            name: s(&v, "name"),
            kind: match v.get("type").and_then(|t| t.as_str()) {
                Some("file") => NodeKind::File,
                Some("dir") => NodeKind::Dir,
                Some("symlink") => NodeKind::Symlink,
                _ => NodeKind::Other,
            },
            path: PathBuf::from(s(&v, "path")),
            size: u(&v, "size"),
            mtime: v
                .get("mtime")
                .and_then(|t| t.as_str())
                .and_then(|t| DateTime::parse_from_rfc3339(t).ok()),
        })
        .collect()
}

/// Enfants directs de `dir`, dossiers d'abord puis par nom.
pub fn children<'a>(nodes: &'a [Node], dir: &Path) -> Vec<&'a Node> {
    let mut v: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.path.parent() == Some(dir))
        .collect();
    v.sort_by(|a, b| {
        (a.kind != NodeKind::Dir, a.name.to_lowercase())
            .cmp(&(b.kind != NodeKind::Dir, b.name.to_lowercase()))
    });
    v
}

/// Dossier où commence le parcours d'un instantané : le dossier personnel
/// s'il y est (cas courant), sinon le premier dossier sauvegardé.
pub fn browse_root(snapshot: &Snapshot, home: &Path) -> PathBuf {
    let paths: Vec<PathBuf> = snapshot.paths.iter().map(PathBuf::from).collect();
    if paths.is_empty() || paths.iter().any(|p| home.starts_with(p)) {
        return home.to_path_buf();
    }
    paths[0].clone()
}

/// Dossier parent dans le parcours, sans remonter au-dessus de `root`.
pub fn browse_up(dir: &Path, root: &Path) -> Option<PathBuf> {
    if dir == root || !dir.starts_with(root) {
        return None;
    }
    dir.parent().map(Path::to_path_buf)
}

/// Instantanés du plus récent au plus ancien, les `limit` premiers.
pub fn recent_first(list: &[Snapshot], limit: usize) -> Vec<(usize, &Snapshot)> {
    list.iter().enumerate().rev().take(limit).collect()
}

/// Sens d'un code de sortie de restic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Ok,
    /// Copie faite, mais des fichiers n'ont pas pu être lus.
    Partial,
    NoRepository,
    Locked,
    WrongPassword,
    Interrupted,
    Fatal(i32),
}

impl Exit {
    pub fn of(code: Option<i32>) -> Exit {
        match code {
            Some(0) => Exit::Ok,
            Some(3) => Exit::Partial,
            Some(10) => Exit::NoRepository,
            Some(11) => Exit::Locked,
            Some(12) => Exit::WrongPassword,
            Some(130) | None => Exit::Interrupted,
            Some(c) => Exit::Fatal(c),
        }
    }

    /// Une copie a été écrite.
    pub fn saved(self) -> bool {
        matches!(self, Exit::Ok | Exit::Partial)
    }

    /// Ce qu'on dit à l'utilisateur (`detail` : message de restic).
    pub fn message(self, detail: &str) -> String {
        let detail = detail
            .trim()
            .trim_start_matches("Fatal:")
            .trim()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        match self {
            Exit::Ok => crate::i18n::tr("Sauvegarde faite").to_string(),
            Exit::Partial => {
                crate::i18n::tr("Sauvegarde faite, mais des fichiers n'ont pas pu être lus")
                    .to_string()
            }
            Exit::NoRepository => crate::i18n::tr(
                "Aucun dépôt à cette destination : créez-le dans Réglages → Sauvegarde",
            )
            .to_string(),
            Exit::Locked => crate::i18n::tr(
                "Dépôt occupé par une autre sauvegarde ; nouvel essai à la prochaine heure",
            )
            .to_string(),
            Exit::WrongPassword => crate::i18n::tr(
                "Mot de passe du dépôt refusé : celui du trousseau ne correspond pas",
            )
            .to_string(),
            Exit::Interrupted => crate::i18n::tr("Sauvegarde interrompue").to_string(),
            Exit::Fatal(_) if !detail.is_empty() => {
                crate::tr!("Échec de la sauvegarde : {e}", e = detail)
            }
            Exit::Fatal(c) => crate::tr!("Échec de la sauvegarde (code {c})", c = c),
        }
    }
}

// ---------------------------------------------------------------------------
// État

/// Copie en cours, et sa progression lue dans le flux `--json` de restic.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    /// Horodatage Unix du début.
    pub started: i64,
    /// 0 à 1.
    #[serde(default)]
    pub percent: f64,
    /// Processus restic en cours (arrêt propre).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restic_pid: Option<u32>,
    /// [`PHASE_BACKUP`], [`PHASE_FORGET`] ou [`PHASE_CHECK`].
    #[serde(default)]
    pub phase: String,
    /// Qui l'a lancée : `timer`, `settings`, `bar`, `hyprfiles`, `cli`.
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub files_done: u64,
    #[serde(default)]
    pub total_files: u64,
    #[serde(default)]
    pub bytes_done: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds_remaining: Option<u64>,
    /// Fichier en cours de lecture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

/// Phases d'une copie ([`Running::phase`]).
pub const PHASE_BACKUP: &str = "backup";
pub const PHASE_FORGET: &str = "forget";
pub const PHASE_CHECK: &str = "check";

/// Cause d'un échec : le mot de passe du trousseau ([`Failure::kind`]).
pub const KIND_PASSWORD: &str = "password";

/// Dernier échec.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Failure {
    pub at: i64,
    pub message: String,
    /// Dépôt visé : un échec d'une autre destination n'est plus montré.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// [`KIND_PASSWORD`] : levé dès que le mot de passe est rangé.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// Résultat d'une copie ou d'une vérification de l'historique.
pub const RESULT_OK: &str = "ok";
pub const RESULT_PARTIAL: &str = "partial";
pub const RESULT_INTERRUPTED: &str = "interrupted";
pub const RESULT_FAILED: &str = "failed";

/// Copies (et vérifications) gardées dans l'historique.
pub const HISTORY_MAX: usize = 30;

/// Une copie ou une vérification passée.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Record {
    pub started: i64,
    pub ended: i64,
    /// [`PHASE_BACKUP`] (copie) ou [`PHASE_CHECK`] (vérification).
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub origin: String,
    /// [`RESULT_OK`], [`RESULT_PARTIAL`], [`RESULT_INTERRUPTED`], [`RESULT_FAILED`].
    pub result: String,
    /// Octets ajoutés au dépôt.
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub files: u64,
    /// Message du résultat, ou erreur (dépliable dans la page).
    #[serde(default)]
    pub message: String,
}

/// État partagé par la barre, les Réglages et `doctor` (`state.json`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<Running>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_success: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_snapshot: Option<String>,
    /// Octets ajoutés au dépôt par la dernière copie.
    #[serde(default)]
    pub last_added: u64,
    /// Fichiers illisibles à la dernière copie.
    #[serde(default)]
    pub last_unreadable: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<Failure>,
    /// Dernière copie sautée faute de disque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<i64>,
    /// Dernière copie arrêtée avant la fin (arrêt demandé).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_interrupted: Option<i64>,
    /// Dernières copies et vérifications, de la plus ancienne à la plus récente.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Record>,
}

impl State {
    pub fn parse(json: &str) -> State {
        serde_json::from_str(json).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    /// Ajoute à l'historique (les [`HISTORY_MAX`] dernières gardées).
    pub fn record(&mut self, r: Record) {
        self.history.push(r);
        let extra = self.history.len().saturating_sub(HISTORY_MAX);
        self.history.drain(..extra);
    }

    /// Historique du plus récent au plus ancien, les `limit` premiers.
    pub fn recent(&self, limit: usize) -> impl Iterator<Item = &Record> {
        self.history.iter().rev().take(limit)
    }

    /// Le mot de passe de `repo` vient d'être rangé : l'échec qu'il causait
    /// n'a plus lieu d'être montré.
    pub fn clear_password_failure(&mut self, repo: &str) -> bool {
        let stale = self.last_failure.as_ref().is_some_and(|f| {
            f.kind.as_deref() == Some(KIND_PASSWORD) && f.repo.as_deref().is_none_or(|r| r == repo)
        });
        if stale {
            self.last_failure = None;
        }
        stale
    }
}

/// Ce que la barre et les Réglages disent de la sauvegarde.
#[derive(Debug, Clone, PartialEq)]
pub enum Summary {
    /// Aucune destination choisie.
    Unconfigured,
    Running {
        percent: f64,
    },
    /// Le dernier essai a échoué.
    Failed {
        at: i64,
        message: String,
    },
    /// La dernière copie a été arrêtée avant la fin.
    Interrupted {
        at: i64,
    },
    /// Disque absent depuis la dernière copie.
    Waiting {
        last: Option<i64>,
    },
    /// Jamais sauvegardé.
    Never,
    /// Dernière copie plus vieille que deux périodes.
    Late {
        last: i64,
    },
    UpToDate {
        last: i64,
    },
}

/// Résumé de l'état ; `alive` dit si le processus d'une copie tourne encore
/// (sinon elle a été interrompue sans finir d'écrire l'état).
pub fn summarize(
    st: &State,
    configured: bool,
    schedule: Schedule,
    now: i64,
    alive: impl Fn(u32) -> bool,
) -> Summary {
    summarize_core(st, configured, None, schedule, now, alive)
}

/// [`summarize`] pour le dépôt `repo` (`None` : aucune destination) : un
/// échec noté pour une autre destination n'est pas le sien.
pub fn summarize_for(
    st: &State,
    repo: Option<&str>,
    schedule: Schedule,
    now: i64,
    alive: impl Fn(u32) -> bool,
) -> Summary {
    summarize_core(st, repo.is_some(), repo, schedule, now, alive)
}

fn summarize_core(
    st: &State,
    configured: bool,
    repo: Option<&str>,
    schedule: Schedule,
    now: i64,
    alive: impl Fn(u32) -> bool,
) -> Summary {
    if !configured {
        return Summary::Unconfigured;
    }
    if let Some(r) = &st.running
        && alive(r.pid)
    {
        return Summary::Running { percent: r.percent };
    }
    let last = st.last_success;
    let newer = |t: i64| last.is_none_or(|l| t > l);
    // Copie dont le processus a disparu sans finir d'écrire l'état : arrêtée.
    let dead = st.running.as_ref().map(|r| r.started);
    let interrupted = st.last_interrupted.max(dead);
    let failure = st.last_failure.as_ref().filter(|f| match (repo, &f.repo) {
        (Some(cur), Some(r)) => cur == r,
        _ => true,
    });
    if let Some(f) = failure
        && newer(f.at)
        && interrupted.is_none_or(|i| f.at >= i)
    {
        return Summary::Failed {
            at: f.at,
            message: f.message.clone(),
        };
    }
    if let Some(i) = interrupted
        && newer(i)
    {
        return Summary::Interrupted { at: i };
    }
    if let Some(w) = st.waiting
        && last.is_none_or(|l| w > l)
    {
        return Summary::Waiting { last };
    }
    let Some(last) = last else {
        return Summary::Never;
    };
    match schedule.period() {
        Some(p) if now - last > 2 * p => Summary::Late { last },
        _ => Summary::UpToDate { last },
    }
}

// ---------------------------------------------------------------------------
// Unités systemd

/// Argument d'`ExecStart=` : `%` doublé, guillemets si nécessaire.
fn exec_arg(s: &str) -> String {
    let s = s.replace('%', "%%");
    if s.chars()
        .any(|c| c.is_whitespace() || c == '"' || c == '\\' || c == '\'')
    {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        s
    }
}

/// `hyprdesk-backup.service` : une copie, en priorité basse.
pub fn service_unit(exe: &str) -> String {
    format!(
        "# Écrit par hyprdesk (Réglages → Sauvegarde) : refait quand la sauvegarde change.\n\
         [Unit]\n\
         Description=hyprdesk : sauvegarde des données (restic)\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         ExecStart={} backup run --scheduled\n\
         Nice=10\n\
         IOSchedulingClass=idle\n\
         # Arrêt : SIGTERM à hyprdesk seul, qui arrête restic proprement.\n\
         KillMode=mixed\n\
         TimeoutStopSec=2min\n",
        exec_arg(exe)
    )
}

/// `hyprdesk-backup.timer` (`None` : pas de minuteur, copies à la demande).
pub fn timer_unit(s: Schedule) -> Option<String> {
    let cal = s.on_calendar()?;
    Some(format!(
        "# Écrit par hyprdesk (Réglages → Sauvegarde) : refait quand la sauvegarde change.\n\
         [Unit]\n\
         Description=hyprdesk : sauvegarde des données ({id})\n\
         \n\
         [Timer]\n\
         OnCalendar={cal}\n\
         Persistent=true\n\
         RandomizedDelaySec=2min\n\
         \n\
         [Install]\n\
         WantedBy=timers.target\n",
        id = s.id()
    ))
}

// ---------------------------------------------------------------------------
// Mot de passe et restauration

/// Lettres d'un mot de passe tiré au hasard (sans 0/O, 1/l/I).
const ALPHABET: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Mot de passe de dépôt : 6 groupes de 5 lettres (environ 175 bits).
pub fn generate_password(rng: &mut impl rand::Rng) -> String {
    (0..6)
        .map(|_| {
            (0..5)
                .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("-")
}

/// Nom d'un élément restauré à côté de l'original, jamais par-dessus :
/// « rapport (sauvegarde du 2026-11-28 18h04).pdf », numéroté s'il existe déjà.
pub fn restore_name<Tz: TimeZone>(
    original: &Path,
    is_dir: bool,
    when: &DateTime<Tz>,
    exists: impl Fn(&Path) -> bool,
) -> PathBuf
where
    Tz::Offset: std::fmt::Display,
{
    let name = original
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Extension gardée pour un fichier (pas pour « .bashrc » ni un dossier).
    let (stem, ext) = match name.rfind('.') {
        Some(i) if !is_dir && i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.clone(), String::new()),
    };
    let date = when.format("%Y-%m-%d %Hh%M").to_string();
    let label = crate::tr!("sauvegarde du {d}", d = date);
    let parent = original.parent().unwrap_or(Path::new("/"));
    let mut n = 1;
    loop {
        let suffix = if n == 1 {
            format!(" ({label})")
        } else {
            format!(" ({label}, {n})")
        };
        let p = parent.join(format!("{stem}{suffix}{ext}"));
        if !exists(&p) {
            return p;
        }
        n += 1;
    }
}

/// Dossier de l'état : `$XDG_STATE_HOME/hyprdesk/backup`.
pub fn state_dir() -> PathBuf {
    crate::history::state_dir()
        .parent()
        .map(|p| p.join("backup"))
        .unwrap_or_else(|| PathBuf::from("backup"))
}

/// Durée écoulée lisible (« à l'instant », « il y a 5 min », « il y a 3 h »,
/// « il y a 2 j »).
pub fn ago_text(seconds: i64) -> String {
    let s = seconds.max(0);
    if s < 60 {
        crate::i18n::tr("à l'instant").to_string()
    } else if s < 3600 {
        crate::tr!("il y a {n} min", n = s / 60)
    } else if s < 86_400 {
        crate::tr!("il y a {n} h", n = s / 3600)
    } else {
        crate::tr!("il y a {n} j", n = s / 86_400)
    }
}

/// Ce que la barre, les Réglages et la commande disent de l'état.
pub fn summary_text(s: &Summary, now: i64) -> String {
    match s {
        Summary::Unconfigured => crate::i18n::tr("Sauvegarde non configurée").to_string(),
        Summary::Running { percent } => crate::tr!(
            "Sauvegarde en cours : {p} %",
            p = (percent * 100.0).round() as i64
        ),
        Summary::Failed { at, message } => {
            crate::tr!("Échec {t} : {m}", t = ago_text(now - at), m = message)
        }
        Summary::Interrupted { at } => {
            crate::tr!("Dernière copie interrompue {t}", t = ago_text(now - at))
        }
        Summary::Waiting { last: Some(l) } => crate::tr!(
            "Disque de sauvegarde absent ; dernière copie {t}",
            t = ago_text(now - l)
        ),
        Summary::Waiting { last: None } => {
            crate::i18n::tr("Disque de sauvegarde absent ; aucune copie encore").to_string()
        }
        Summary::Never => crate::i18n::tr("Aucune sauvegarde encore").to_string(),
        Summary::Late { last } => crate::tr!(
            "En retard : dernière sauvegarde {t}",
            t = ago_text(now - last)
        ),
        Summary::UpToDate { last } => {
            crate::tr!("Dernière sauvegarde {t}", t = ago_text(now - last))
        }
    }
}

// ---------------------------------------------------------------------------
// Exécution : restic, trousseau, état, minuteur

/// Réglages de la sauvegarde lus de la configuration (`backup.*`).
pub fn options(g: &crate::config::General) -> Options {
    use crate::design_options::{choice, num};
    let value = |k: &str| choice(g, &format!("backup.{k}"));
    let keep = |k: &str| num(g, &format!("backup.{k}")).clamp(0.0, 10_000.0) as u32;
    Options {
        destination: value("destination"),
        sources: split_list(&value("sources")),
        exclude: split_list(&value("exclude")),
        schedule: Schedule::parse(&value("schedule")).unwrap_or_default(),
        keep: Keep {
            hourly: keep("keep_hourly"),
            daily: keep("keep_daily"),
            weekly: keep("keep_weekly"),
        },
        legacy_repository: profiles::legacy_repository(&g.plugin_options),
    }
}

/// Dossier personnel.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn mounts() -> String {
    std::fs::read_to_string("/proc/self/mounts").unwrap_or_default()
}

pub fn state_path(o: &Options) -> PathBuf {
    o.repository_state_dir().join("state.json")
}

pub fn load_state(o: &Options) -> State {
    std::fs::read_to_string(state_path(o))
        .map(|s| State::parse(&s))
        .unwrap_or_default()
}

fn save_state(o: &Options, st: &State) {
    let path = state_path(o);
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, st.to_json()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Relit l'état, le change et l'écrit, sous verrou : la copie, l'arrêt et
/// la page écrivent chacun leur part sans effacer celle des autres.
pub(crate) fn update_state(o: &Options, f: impl FnOnce(&mut State)) {
    let dir = o.repository_state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("state.lock"));
    let _guard = lock.as_ref().ok().filter(|l| l.lock().is_ok());
    let mut st = load_state(o);
    f(&mut st);
    save_state(o, &st);
}

/// Le processus d'une copie tourne-t-il encore (et c'est bien elle) ?
pub fn copy_alive(pid: u32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| {
        let args: Vec<&[u8]> = c.split(|b| *b == 0).collect();
        args.iter().any(|a| a.ends_with(b"hyprdesk")) && args.contains(&b"backup".as_slice())
    })
}

/// Résumé de l'état pour ces réglages.
pub fn summary(o: &Options) -> Summary {
    summarize_for(
        &load_state(o),
        o.destination(&home()).map(|d| d.repository()).as_deref(),
        o.schedule,
        now(),
        copy_alive,
    )
}

/// Version de restic installée (`None` : absent).
pub fn restic_version() -> Option<String> {
    let out = Command::new("restic")
        .arg("version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&out.stdout);
    out.status
        .success()
        .then(|| t.split_whitespace().nth(1).unwrap_or("?").to_string())
}

/// `secret-tool` est-il là ?
pub fn secret_tool_present() -> bool {
    crate::launch::executable("secret-tool")
}

/// Le trousseau a-t-il le mot de passe de ce dépôt ?
pub fn has_password(repo: &str) -> bool {
    live::keyring(repo) == live::Keyring::Present
}

/// Range le mot de passe du dépôt dans le trousseau.
pub fn store_password(repo: &str, password: &str) -> Result<(), String> {
    if password.trim().is_empty() {
        return Err(crate::i18n::tr("mot de passe vide").into());
    }
    let mut child = Command::new("secret-tool")
        .arg("store")
        .arg(format!("--label=hyprdesk : sauvegarde {repo}"))
        .args(keyring_attrs(repo))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            crate::tr!(
                "secret-tool introuvable (paquet libsecret) : {e}",
                e = e.to_string()
            )
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(password.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(crate::tr!(
            "trousseau : {e}",
            e = String::from_utf8_lossy(&out.stderr).trim().to_string()
        ))
    }
}

/// Efface le mot de passe du dépôt du trousseau.
pub fn clear_password(repo: &str) -> Result<(), String> {
    let out = Command::new("secret-tool")
        .arg("clear")
        .args(keyring_attrs(repo))
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Destination réglée, restic présent, disque là : le dépôt, ou pourquoi pas.
fn ready(o: &Options) -> Result<Destination, String> {
    let d = o.destination(&home()).ok_or_else(|| {
        crate::i18n::tr("Aucune destination : choisissez-la dans Réglages → Sauvegarde").to_string()
    })?;
    if restic_version().is_none() {
        return Err(crate::i18n::tr("restic n'est pas installé (paquet restic)").into());
    }
    if d.availability(&mounts()) == Availability::DiskAbsent {
        return Err(crate::i18n::tr("Le disque de sauvegarde n'est pas branché").into());
    }
    Ok(d)
}

fn restic(repo: &str, args: &[String]) -> Command {
    let mut c = Command::new("restic");
    c.args(args).envs(env(repo)).stdin(Stdio::null());
    c
}

/// Message d'erreur d'une commande restic terminée.
fn failure(out: &std::process::Output) -> String {
    let all = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let detail = all
        .lines()
        .filter_map(parse_event)
        .find_map(|e| match e {
            Event::Exit { message, .. } => Some(message),
            _ => None,
        })
        .unwrap_or_else(|| {
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .unwrap_or_default()
                .to_string()
        });
    Exit::of(out.status.code()).message(&detail)
}

/// Crée le dépôt (ou s'y relie s'il existe déjà) ; le mot de passe donné,
/// sinon tiré au hasard, va d'abord au trousseau. Rend le mot de passe tiré
/// au hasard, à montrer une fois.
pub fn init(o: &Options, password: Option<String>) -> Result<Option<String>, String> {
    let d = ready(o)?;
    let repo = d.repository();
    if let Destination::Disk(path) | Destination::Folder(path) = &d
        && profiles::is_repository(path)
        && let Some(pw) = password.as_ref()
    {
        // Vérifie le mot de passe saisi avant de remplacer l'entrée du trousseau.
        let check = restic(&repo, &["cat".into(), "config".into()])
            .env_remove("RESTIC_PASSWORD_COMMAND")
            .env("RESTIC_PASSWORD", pw)
            .output()
            .map_err(|e| e.to_string())?;
        if !check.status.success() {
            return Err(failure(&check));
        }
        store_password(&repo, pw)?;
        update_state(o, |s| _ = s.clear_password_failure(&repo));
        return Ok(None);
    }
    let generated = password.is_none();
    let pw = password.unwrap_or_else(|| generate_password(&mut rand::rng()));
    // Mot de passe déjà au trousseau et rien de neuf : on le garde.
    let keep_existing = generated && has_password(&repo);
    if !keep_existing {
        store_password(&repo, &pw)?;
    }
    if let Destination::Disk(p) | Destination::Folder(p) = &d {
        let _ = std::fs::create_dir_all(p);
    }
    let out = restic(&repo, &init_args())
        .output()
        .map_err(|e| e.to_string())?;
    // Mot de passe rangé et dépôt prêt : l'échec qu'il causait est levé.
    let linked = || update_state(o, |s| _ = s.clear_password_failure(&repo));
    if out.status.success() {
        linked();
        return Ok((generated && !keep_existing).then_some(pw));
    }
    // Dépôt déjà là : on s'y relie si le mot de passe l'ouvre.
    let check = restic(&repo, &["cat".into(), "config".into()])
        .output()
        .map_err(|e| e.to_string())?;
    if check.status.success() {
        linked();
        return Ok(None);
    }
    Err(failure(&check))
}

/// Une copie : `backup` puis `forget --prune`, suivie en direct dans l'état
/// partagé et arrêtable ([`live::run`]). Rend le message du résultat.
pub fn run(o: &Options) -> Result<String, String> {
    live::run(o, "cli")
}

pub(crate) fn notify_failure(message: &str) {
    let _ = Command::new("notify-send")
        .args([
            "-a",
            "hyprdesk",
            "-u",
            "critical",
            "-i",
            "drive-harddisk",
            crate::i18n::tr("Sauvegarde"),
            message,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Taille lisible (« 1,2 Go »), comme `ui::context::human_size` sans le détail.
pub fn size_text(bytes: u64) -> String {
    let units = ["octets", "Ko", "Mo", "Go", "To"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} {}", crate::i18n::tr("octets"))
    } else {
        format!(
            "{} {}",
            format!("{v:.1}").replace('.', crate::i18n::tr(",")),
            crate::i18n::tr(units[u])
        )
    }
}

/// Instantanés de hyprdesk dans le dépôt, du plus ancien au plus récent.
pub fn snapshots(o: &Options) -> Result<Vec<Snapshot>, String> {
    let d = ready(o)?;
    let out = restic(&d.repository(), &snapshots_args())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    Ok(parse_snapshots(&String::from_utf8_lossy(&out.stdout)))
}

/// Contenu de `dir` dans un instantané (enfants directs).
pub fn list(o: &Options, snapshot: &str, dir: &Path) -> Result<Vec<Node>, String> {
    let d = ready(o)?;
    let out = restic(&d.repository(), &ls_args(snapshot, dir))
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    let nodes = parse_ls(&String::from_utf8_lossy(&out.stdout));
    Ok(children(&nodes, dir).into_iter().cloned().collect())
}

/// Restaure `path` de l'instantané à côté de l'original, jamais par-dessus ;
/// rend le chemin restauré.
pub fn restore(o: &Options, snapshot: &Snapshot, path: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    let d = ready(o)?;
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return Err(crate::tr!(
            "chemin absolu attendu : {p}",
            p = path.display()
        ));
    }
    let parent = path
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or_else(|| crate::tr!("chemin absolu attendu : {p}", p = path.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
    // Dossier de passage sur le même système de fichiers : un simple
    // renommage pose ensuite l'élément à sa place.
    let staging = parent.join(format!(
        ".hyprdesk-restauration-{:016x}",
        rand::random::<u64>()
    ));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&staging)
        .map_err(|e| format!("{} : {e}", parent.display()))?;
    let out = restic(&d.repository(), &restore_args(&snapshot.id, path, &staging))
        .output()
        .map_err(|e| e.to_string());
    let result = (|| {
        let out = out?;
        if !out.status.success() {
            return Err(failure(&out));
        }
        let rel = path.strip_prefix("/").unwrap_or(path);
        let got = staging.join(rel);
        let meta = std::fs::symlink_metadata(&got).map_err(|_| {
            crate::tr!(
                "{p} n'est pas dans la sauvegarde du {d}",
                p = path.display(),
                d = snapshot.time.format("%Y-%m-%d %H:%M")
            )
        })?;
        for _ in 0..8 {
            let dest = restore_name(
                path,
                meta.is_dir(),
                &snapshot.time.with_timezone(&chrono::Local),
                |p| std::fs::symlink_metadata(p).is_ok(),
            );
            match rename_restored(&got, &dest) {
                Ok(()) => return Ok(dest),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("{} : {e}", dest.display())),
            }
        }
        Err(crate::i18n::tr("La destination de restauration a changé").into())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn rename_restored(source: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let source = std::ffi::CString::new(source.as_os_str().as_bytes())?;
    let dest = std::ffi::CString::new(dest.as_os_str().as_bytes())?;
    // Both arguments are NUL-terminated paths. Never replace an existing destination.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            dest.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Dossier des unités systemd de l'utilisateur.
fn units_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("systemd/user")
}

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Pose ou retire le minuteur selon les réglages (rien si rien ne change).
pub fn schedule(o: &Options) -> Result<String, String> {
    let dir = units_dir();
    let service = dir.join(format!("{UNIT}.service"));
    let timer = dir.join(format!("{UNIT}.timer"));
    let wanted = o.destination(&home()).and_then(|_| timer_unit(o.schedule));
    // Pas encore de mot de passe pour ce dépôt : le minuteur attend qu'il
    // soit créé ou relié (Persistent=true lancerait sur-le-champ une copie
    // vouée à l'échec). `init` le pose ensuite.
    if wanted.is_some()
        && let Some(d) = o.destination(&home())
        && live::keyring(&d.repository()).missing()
    {
        if timer.exists() {
            systemctl(&["disable", "--now", &format!("{UNIT}.timer")]);
        }
        return Ok(crate::i18n::tr(
            "Minuteur en attente : il sera posé dès que le dépôt sera créé ou relié",
        )
        .into());
    }
    let Some(timer_text) = wanted else {
        if timer.exists() || service.exists() {
            systemctl(&["disable", "--now", &format!("{UNIT}.timer")]);
            let _ = std::fs::remove_file(&timer);
            let _ = std::fs::remove_file(&service);
            systemctl(&["daemon-reload"]);
        }
        return Ok(crate::i18n::tr("Sauvegardes automatiques coupées").into());
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = live::service_exe(&exe, &home(), |p| p.is_file());
    let service_text = service_unit(&exe.to_string_lossy());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let mut changed = false;
    for (p, t) in [(&service, &service_text), (&timer, &timer_text)] {
        if std::fs::read_to_string(p).ok().as_deref() != Some(t.as_str()) {
            std::fs::write(p, t).map_err(|e| format!("{} : {e}", p.display()))?;
            changed = true;
        }
    }
    if changed {
        systemctl(&["daemon-reload"]);
    }
    if !systemctl(&["enable", "--now", &format!("{UNIT}.timer")]) {
        return Err(crate::tr!(
            "activation de {u} impossible",
            u = format!("{UNIT}.timer")
        ));
    }
    Ok(match o.schedule {
        Schedule::Daily => crate::i18n::tr("Sauvegarde chaque jour"),
        _ => crate::i18n::tr("Sauvegarde toutes les heures"),
    }
    .into())
}

/// Le minuteur est-il actif ?
pub fn timer_active() -> bool {
    systemctl(&["is-active", "--quiet", &format!("{UNIT}.timer")])
}

// ---------------------------------------------------------------------------
// Barre et doctor

/// Réglages en vigueur, posés par le démon à chaque chargement de la
/// configuration : le module de barre (`hd.backup_status`) les lit sans
/// relire settings.lua.
static LIVE: std::sync::RwLock<Option<Options>> = std::sync::RwLock::new(None);

/// Retient les réglages de la configuration chargée.
pub fn set_live(o: Options) {
    if let Ok(mut l) = LIVE.write() {
        *l = Some(o);
    }
}

/// Réglages retenus par [`set_live`] (`None` : aucune configuration chargée).
pub fn live() -> Option<Options> {
    LIVE.read().ok().and_then(|l| l.clone())
}

/// Mot de l'état pour le module de barre.
pub fn summary_id(s: &Summary) -> &'static str {
    match s {
        Summary::Unconfigured => "unconfigured",
        Summary::Running { .. } => "running",
        Summary::Failed { .. } => "failed",
        Summary::Interrupted { .. } => "interrupted",
        Summary::Waiting { .. } => "waiting",
        Summary::Never => "never",
        Summary::Late { .. } => "late",
        Summary::UpToDate { .. } => "ok",
    }
}

/// Ce que lit le module de barre.
#[derive(Debug, Clone, PartialEq)]
pub struct BarStatus {
    /// [`summary_id`].
    pub state: &'static str,
    /// 0 à 1, pendant une copie.
    pub percent: f64,
    /// [`summary_text`].
    pub text: String,
    /// restic est installé.
    pub restic: bool,
    /// Pendant une copie : fichiers, octets, temps (une ligne par élément).
    pub detail: Vec<String>,
}

/// État du module de barre pour ces réglages, à l'instant `now`.
pub fn bar_status_of(s: &Summary, now: i64, restic: bool) -> BarStatus {
    BarStatus {
        state: summary_id(s),
        percent: match s {
            Summary::Running { percent } => percent.clamp(0.0, 1.0),
            _ => 0.0,
        },
        text: summary_text(s, now),
        restic,
        detail: Vec::new(),
    }
}

/// État du module de barre (réglages retenus par [`set_live`]) ; ne lance
/// aucun processus.
pub fn bar_status() -> BarStatus {
    let o = live().unwrap_or_default();
    let mut b = bar_status_of(&summary(&o), now(), crate::launch::executable("restic"));
    if b.state == "running"
        && let Some(r) = load_state(&o).running
    {
        b.detail = live::progress_lines(&r, now())
            .into_iter()
            .skip(1)
            .collect();
    }
    b
}

/// Ce que `hyprdesk doctor` relève de la sauvegarde.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// Version de restic (`None` : absent).
    pub restic: Option<String>,
    pub secret_tool: bool,
    /// Le trousseau a le mot de passe du dépôt réglé.
    pub password: bool,
    /// Disponibilité de la destination réglée (`None` : aucune).
    pub availability: Option<Availability>,
    pub timer: bool,
    pub summary: Summary,
}

/// Relevé du système pour ces réglages.
pub fn facts(o: &Options) -> Facts {
    let dest = o.destination(&home());
    let secret_tool = secret_tool_present();
    Facts {
        restic: restic_version(),
        secret_tool,
        password: secret_tool && dest.as_ref().is_some_and(|d| has_password(&d.repository())),
        availability: dest.as_ref().map(|d| d.availability(&mounts())),
        timer: timer_active(),
        summary: summary(o),
    }
}

/// Lignes du rapport : `Some(vrai)` ✓, `Some(faux)` ✗, `None` sans marque.
pub fn report_lines(o: &Options, f: &Facts, home: &Path) -> Vec<(Option<bool>, String)> {
    use crate::i18n::tr;
    let mut out = vec![match &f.restic {
        Some(v) => (Some(true), crate::tr!("restic {v}", v = v)),
        None => (
            Some(false),
            tr("restic absent : installer le paquet restic").to_string(),
        ),
    }];
    out.push(if f.secret_tool {
        (Some(true), tr("trousseau : secret-tool").to_string())
    } else {
        (
            Some(false),
            tr("secret-tool absent (paquet libsecret) : le mot de passe du dépôt ne peut pas être gardé")
                .to_string(),
        )
    });
    let Some(dest) = o.destination(home) else {
        out.push((
            None,
            tr("aucune destination : Réglages → Sauvegarde, ou hyprdesk config set backup.destination <chemin>")
                .to_string(),
        ));
        return out;
    };
    let repo = dest.repository();
    out.push(match f.availability {
        Some(Availability::DiskAbsent) => (
            Some(false),
            crate::tr!(
                "destination : {r} — disque absent : les copies attendent son retour",
                r = repo
            ),
        ),
        Some(Availability::Remote) => (
            Some(true),
            crate::tr!(
                "destination : {r} (serveur, joint à chaque copie)",
                r = repo
            ),
        ),
        _ => (
            Some(true),
            crate::tr!("destination : {r} (joignable)", r = repo),
        ),
    });
    out.push(if f.password {
        (Some(true), tr("mot de passe du dépôt au trousseau").to_string())
    } else {
        (
            Some(false),
            tr("aucun mot de passe au trousseau pour ce dépôt : Réglages → Sauvegarde le crée ou le relie")
                .to_string(),
        )
    });
    out.push(match o.schedule {
        Schedule::Off => (
            None,
            tr("copies à la demande seulement (backup.schedule off)").to_string(),
        ),
        s if f.timer => (
            Some(true),
            crate::tr!(
                "minuteur {u}.timer actif ({f})",
                u = UNIT,
                f = if s == Schedule::Daily {
                    tr("chaque jour")
                } else {
                    tr("toutes les heures")
                }
            ),
        ),
        _ => (
            Some(false),
            crate::tr!(
                "minuteur {u}.timer inactif : hyprdesk backup schedule le remet",
                u = UNIT
            ),
        ),
    });
    out
}

/// Section « Sauvegarde » de `hyprdesk doctor`.
pub fn report(o: &Options, f: &Facts, home: &Path, now: i64) -> String {
    let mut s = crate::tr!(
        "Sauvegarde (Réglages → Sauvegarde) : {s}",
        s = summary_text(&f.summary, now)
    );
    for (ok, l) in report_lines(o, f, home) {
        let mark = match ok {
            Some(true) => "✓ ",
            Some(false) => "✗ ",
            None => "",
        };
        s.push_str(&format!("\n  {mark}{l}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTS: &str = "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n\
        tmpfs /run tmpfs rw 0 0\n\
        /dev/sdb1 /run/media/jacques/Mon\\040Disque exfat rw 0 0\n\
        /dev/sdc1 /mnt/sauve ext4 rw 0 0\n";

    fn home() -> PathBuf {
        PathBuf::from("/home/u")
    }

    #[test]
    fn destinations() {
        let h = home();
        assert_eq!(Destination::parse("  ", &h), None);
        assert_eq!(Destination::parse("relatif/x", &h), None);
        assert_eq!(Destination::parse("sftp:", &h), None);
        assert_eq!(
            Destination::parse("sftp:u@nas:/srv/sauve", &h),
            Some(Destination::Sftp("sftp:u@nas:/srv/sauve".into()))
        );
        assert_eq!(
            Destination::parse("~/Sauvegardes", &h),
            Some(Destination::Folder("/home/u/Sauvegardes".into()))
        );
        let d = Destination::parse("/run/media/jacques/Mon Disque/hyprdesk", &h).unwrap();
        assert!(d.removable());
        assert_eq!(d.repository(), "/run/media/jacques/Mon Disque/hyprdesk");
        assert!(Destination::parse("/media/x/y", &h).unwrap().removable());
        assert!(!Destination::parse("/srv/x", &h).unwrap().removable());
    }

    #[test]
    fn disques_proposes() {
        let mounts = format!(
            "{MOUNTS}tmpfs /run/media/jacques tmpfs rw 0 0\n\
             /dev/sdd1 /media/cle ext4 rw 0 0\n\
             /dev/sdb1 /run/media/jacques/Mon\\040Disque exfat rw 0 0\n"
        );
        assert_eq!(
            removable_mounts(&mounts),
            vec![
                PathBuf::from("/run/media/jacques/Mon Disque"),
                PathBuf::from("/mnt/sauve"),
                PathBuf::from("/media/cle"),
            ]
        );
        assert!(removable_mounts("/dev/a / ext4 rw 0 0\n").is_empty());
        let dest = disk_destination(Path::new("/run/media/jacques/Mon Disque"));
        assert_eq!(dest, "/run/media/jacques/Mon Disque/hyprdesk-sauvegarde");
        assert!(Destination::parse(&dest, &home()).unwrap().removable());
    }

    fn snap(id: &str, time: &str, paths: &[&str]) -> Snapshot {
        Snapshot {
            id: id.into(),
            short_id: id.into(),
            time: DateTime::parse_from_rfc3339(time).unwrap(),
            paths: paths.iter().map(|p| p.to_string()).collect(),
            hostname: "poste".into(),
            files: 0,
            bytes: 0,
        }
    }

    #[test]
    fn parcours_d_un_instantane() {
        let h = home();
        let s = snap("a", "2026-11-28T18:04:00+01:00", &["/home/u"]);
        assert_eq!(browse_root(&s, &h), h);
        // Dossiers choisis hors du dossier personnel : le premier.
        let s = snap(
            "b",
            "2026-11-28T18:04:00+01:00",
            &["/srv/photos", "/srv/docs"],
        );
        assert_eq!(browse_root(&s, &h), PathBuf::from("/srv/photos"));
        // Dossier personnel sous un dossier sauvegardé (« / »).
        let s = snap("c", "2026-11-28T18:04:00+01:00", &["/"]);
        assert_eq!(browse_root(&s, &h), h);
        // Remonter, jamais au-dessus du départ.
        assert_eq!(
            browse_up(Path::new("/home/u/Documents/a"), &h),
            Some(PathBuf::from("/home/u/Documents"))
        );
        assert_eq!(browse_up(&h, &h), None);
        assert_eq!(browse_up(Path::new("/etc"), &h), None);
        // Du plus récent au plus ancien, rang d'origine gardé.
        let list = vec![
            snap("1", "2026-11-26T10:00:00+01:00", &[]),
            snap("2", "2026-11-27T10:00:00+01:00", &[]),
            snap("3", "2026-11-28T10:00:00+01:00", &[]),
        ];
        let r: Vec<(usize, &str)> = recent_first(&list, 2)
            .into_iter()
            .map(|(i, s)| (i, s.id.as_str()))
            .collect();
        assert_eq!(r, vec![(2, "3"), (1, "2")]);
    }

    #[test]
    fn minuteur_a_refaire() {
        let a = Options {
            destination: "/mnt/sauve/repo".into(),
            ..Default::default()
        };
        let mut b = a.clone();
        b.keep.daily = 3;
        b.exclude = vec!["*.iso".into()];
        assert!(!needs_reschedule(&a, &b), "rétention et exclusions : rien");
        b.schedule = Schedule::Daily;
        assert!(needs_reschedule(&a, &b));
        let mut c = a.clone();
        c.destination = " ".into();
        assert!(needs_reschedule(&a, &c));
    }

    #[test]
    fn disque_monte_ou_absent() {
        let h = home();
        let d = Destination::parse("/run/media/jacques/Mon Disque/hyprdesk", &h).unwrap();
        assert_eq!(d.availability(MOUNTS), Availability::Ready);
        let absent = Destination::parse("/run/media/jacques/Autre/hyprdesk", &h).unwrap();
        // Seul « / » (ou /run) le porte : le disque n'est pas là.
        assert_eq!(absent.availability(MOUNTS), Availability::DiskAbsent);
        let mnt = Destination::parse("/mnt/sauve/repo", &h).unwrap();
        assert_eq!(mnt.availability(MOUNTS), Availability::Ready);
        assert_eq!(
            Destination::parse("/mnt/rien", &h)
                .unwrap()
                .availability(MOUNTS),
            Availability::DiskAbsent
        );
        assert_eq!(
            Destination::parse("/srv/x", &h)
                .unwrap()
                .availability(MOUNTS),
            Availability::Ready
        );
        assert_eq!(
            Destination::parse("sftp:a@b:/c", &h)
                .unwrap()
                .availability(MOUNTS),
            Availability::Remote
        );
        assert_eq!(
            mount_of(Path::new("/run/media/jacques/Mon Disque/a"), MOUNTS).as_deref(),
            Some("/run/media/jacques/Mon Disque")
        );
        // Préfixe de chemin, pas de texte : « /mnt/sauvegarde » n'est pas « /mnt/sauve ».
        assert_eq!(
            mount_of(Path::new("/mnt/sauvegarde"), MOUNTS).as_deref(),
            Some("/")
        );
    }

    #[test]
    fn frequences() {
        for id in Schedule::ALL {
            assert_eq!(Schedule::parse(id).unwrap().id(), *id);
        }
        assert_eq!(Schedule::parse("weekly"), None);
        assert_eq!(Schedule::default(), Schedule::Hourly);
        assert_eq!(Schedule::Off.period(), None);
        assert_eq!(Schedule::Daily.period(), Some(86_400));
    }

    #[test]
    fn sources_et_exclusions() {
        let h = home();
        let mut o = Options::default();
        assert!(o.source_paths(&h).is_empty());
        o.sources = split_list("relatif");
        assert!(o.source_paths(&h).is_empty());
        o.sources = split_list("~");
        assert_eq!(o.source_paths(&h), vec![h.clone()]);
        o.sources = split_list("~/Documents, /srv/photos,\nrelatif, ");
        assert_eq!(
            o.source_paths(&h),
            vec![
                PathBuf::from("/home/u/Documents"),
                PathBuf::from("/srv/photos")
            ]
        );
        o.exclude = split_list("~/Vidéos, *.iso, node_modules");
        let f = o.exclude_file(&h);
        let lines: Vec<&str> = f.lines().skip(1).collect();
        assert!(lines.contains(&"/home/u/.cache"));
        assert!(lines.contains(&"/home/u/.local/state/hyprdesk/backup"));
        assert!(lines.contains(&"/home/u/Vidéos"));
        assert!(lines.contains(&"*.iso"));
        // Pas de doublon (node_modules est déjà par défaut).
        assert_eq!(lines.iter().filter(|l| **l == "node_modules").count(), 1);
        assert!(f.starts_with('#'));
    }

    #[test]
    fn arguments_de_restic() {
        let a = backup_args(Path::new("/s/exclude"));
        assert_eq!(&a[..2], &["backup", "--json"]);
        assert!(a.windows(2).any(|w| w == ["--tag", TAG]));
        assert!(a.contains(&"--exclude-caches".to_string()));
        assert!(
            a.windows(2)
                .any(|w| w == ["--exclude-if-present", NOBACKUP])
        );
        assert!(a.windows(2).any(|w| w == ["--exclude-file", "/s/exclude"]));
        assert_eq!(a.last().map(String::as_str), Some("/s/exclude"));

        let f = forget_args(Keep::default());
        assert!(f.windows(2).any(|w| w == ["--keep-hourly", "24"]));
        assert!(f.windows(2).any(|w| w == ["--keep-daily", "30"]));
        assert!(f.windows(2).any(|w| w == ["--keep-weekly", "52"]));
        assert!(f.windows(2).any(|w| w == ["--tag", TAG]));
        assert_eq!(f.last().map(String::as_str), Some("--prune"));
        let none = forget_args(Keep {
            hourly: 0,
            daily: 0,
            weekly: 0,
        });
        assert!(none.windows(2).any(|w| w == ["--keep-last", "1"]));
        let some = forget_args(Keep {
            hourly: 0,
            daily: 7,
            weekly: 0,
        });
        assert!(
            !some
                .iter()
                .any(|a| a == "--keep-hourly" || a == "--keep-last")
        );

        assert_eq!(
            ls_args("abcd", Path::new("/home/u/Docs")),
            ["ls", "--json", "abcd", "/home/u/Docs"]
        );
        assert_eq!(
            restore_args("abcd", Path::new("/home/u/a b.txt"), Path::new("/t")),
            [
                "restore",
                "--json",
                "abcd",
                "--target",
                "/t",
                "--include",
                "/home/u/a b.txt"
            ]
        );
        assert_eq!(snapshots_args()[0], "snapshots");
        assert_eq!(init_args(), ["init", "--json"]);
        assert_eq!(
            restore_args(
                "abcd",
                Path::new(r"/home/u/rapport [1]*?\.txt"),
                Path::new("/t")
            )
            .last()
            .unwrap(),
            r"/home/u/rapport \[1\]\*\?\\.txt"
        );
    }

    #[test]
    fn restoration_ne_remplace_pas_un_fichier_existant() {
        let dir =
            std::env::temp_dir().join(format!("hyprdesk-restore-{:016x}", rand::random::<u64>()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("incoming");
        let destination = dir.join("existing");
        std::fs::write(&source, "backup").unwrap();
        std::fs::write(&destination, "current").unwrap();
        let result = rename_restored(&source, &destination);
        let original = std::fs::read_to_string(&destination);
        let incoming = std::fs::read_to_string(&source);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(original.unwrap(), "current");
        assert_eq!(incoming.unwrap(), "backup");
    }

    #[test]
    fn mot_de_passe_par_le_trousseau() {
        let repo = "/run/media/jacques/Mon Disque/it's";
        let fp = fingerprint(repo);
        assert_eq!(fp, fingerprint(repo));
        assert_ne!(fp, fingerprint("/run/media/jacques/Autre"));
        assert!(fp.starts_with("repo-") && fp.len() == 21);
        let cmd = password_command(repo);
        assert_eq!(
            cmd,
            format!("secret-tool lookup service {KEYRING_SERVICE} repository {fp}")
        );
        // Rien à protéger : aucune espace ni guillemet venu du chemin.
        assert!(!cmd.contains('\'') && !cmd.contains("Disque"));
        let e = env(repo);
        assert!(e.contains(&("RESTIC_REPOSITORY", repo.to_string())));
        assert!(e.contains(&("RESTIC_PASSWORD_COMMAND", cmd)));
        assert!(!e.iter().any(|(k, _)| *k == "RESTIC_PASSWORD"));
    }

    #[test]
    fn lignes_de_backup_json() {
        // Relevées sur restic 0.20.0.
        let sum = r#"{"message_type":"summary","files_new":2,"files_changed":1,"files_unmodified":5,"dirs_new":2,"dirs_changed":0,"dirs_unmodified":0,"data_blobs":2,"tree_blobs":3,"data_added":1504,"data_added_packed":1148,"total_files_processed":8,"total_bytes_processed":4,"total_duration":0.72,"backup_start":"2026-11-28T18:04:46.741519215+01:00","backup_end":"2026-11-28T18:04:47.461745746+01:00","snapshot_id":"a46aa8f4"}"#;
        assert_eq!(
            parse_event(sum),
            Some(Event::Summary(BackupSummary {
                snapshot_id: "a46aa8f4".into(),
                files_new: 2,
                files_changed: 1,
                files_unmodified: 5,
                data_added: 1504,
                total_files: 8,
                total_bytes: 4,
                duration: 0.72,
            }))
        );
        let st = r#"{"message_type":"status","percent_done":0.25,"total_files":100,"files_done":25,"total_bytes":4000,"bytes_done":1000,"seconds_remaining":30}"#;
        assert_eq!(
            parse_event(st),
            Some(Event::Status {
                percent: 0.25,
                files_done: 25,
                total_files: 100,
                bytes_done: 1000,
                total_bytes: 4000,
                seconds_remaining: Some(30),
                current: None,
            })
        );
        let st = r#"{"message_type":"status","seconds_elapsed":4,"percent_done":0.5,"total_files":2,"files_done":1,"total_bytes":10,"bytes_done":5,"current_files":["/home/u/a.iso","/home/u/b"]}"#;
        assert!(matches!(
            parse_event(st),
            Some(Event::Status { current: Some(c), seconds_remaining: None, .. }) if c == "/home/u/a.iso"
        ));
        let err = r#"{"message_type":"error","error":{"message":"open /home/u/x: permission denied"},"during":"archival","item":"/home/u/x"}"#;
        assert_eq!(
            parse_event(err),
            Some(Event::Error {
                item: "/home/u/x".into(),
                message: "open /home/u/x: permission denied".into()
            })
        );
        let exit = r#"{"message_type":"exit_error","code":12,"message":"Fatal: wrong password or no key found"}"#;
        assert_eq!(
            parse_event(exit),
            Some(Event::Exit {
                code: 12,
                message: "Fatal: wrong password or no key found".into()
            })
        );
        assert_eq!(
            parse_event(r#"{"message_type":"verbose_status"}"#),
            Some(Event::Other)
        );
        assert_eq!(parse_event("Fatal: pas du JSON"), None);
    }

    #[test]
    fn instantanes() {
        let json = r#"[{"time":"2026-11-28T18:04:46.741519215+01:00","paths":["/home/u"],"hostname":"fractal","tags":["hyprdesk"],"summary":{"total_files_processed":8,"total_bytes_processed":4096},"id":"a46aa8f46b7b","short_id":"a46aa8f4"},
            {"time":"2026-11-27T09:00:00+01:00","paths":["/home/u"],"hostname":"fractal","id":"0011","short_id":"0011"},
            {"time":"pas une date","id":"x"}]"#;
        let s = parse_snapshots(json);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].short_id, "0011");
        assert_eq!(s[0].files, 0);
        assert_eq!(s[1].id, "a46aa8f46b7b");
        assert_eq!(s[1].files, 8);
        assert_eq!(s[1].bytes, 4096);
        assert_eq!(s[1].paths, vec!["/home/u".to_string()]);
        assert_eq!(s[1].hostname, "fractal");
        assert!(parse_snapshots("null").is_empty());
        assert!(parse_snapshots("").is_empty());
    }

    #[test]
    fn contenu_d_un_dossier() {
        let out = r#"{"time":"2026-11-28T18:04:46+01:00","paths":["/home/u/src"],"id":"a4","short_id":"a4","message_type":"snapshot","struct_type":"snapshot"}
{"name":"src","type":"dir","path":"/home/u/src","mtime":"2026-11-28T18:04:43.710254866+01:00","message_type":"node","struct_type":"node"}
{"name":"b.txt","type":"file","path":"/home/u/src/b.txt","size":2,"mtime":"2026-11-28T18:04:43.71+01:00","message_type":"node","struct_type":"node"}
{"name":"Sub","type":"dir","path":"/home/u/src/Sub","message_type":"node","struct_type":"node"}
{"name":"a.txt","type":"file","path":"/home/u/src/a.txt","size":7,"message_type":"node","struct_type":"node"}
{"name":"lien","type":"symlink","path":"/home/u/src/lien","message_type":"node","struct_type":"node"}
{"name":"c.txt","type":"file","path":"/home/u/src/Sub/c.txt","size":1,"message_type":"node","struct_type":"node"}"#;
        let nodes = parse_ls(out);
        assert_eq!(nodes.len(), 6);
        assert_eq!(nodes[1].size, 2);
        assert!(nodes[1].mtime.is_some());
        let c = children(&nodes, Path::new("/home/u/src"));
        let names: Vec<&str> = c.iter().map(|n| n.name.as_str()).collect();
        // Le dossier lui-même et le petit-enfant sont écartés ; dossiers d'abord.
        assert_eq!(names, ["Sub", "a.txt", "b.txt", "lien"]);
        assert_eq!(c[3].kind, NodeKind::Symlink);
    }

    #[test]
    fn codes_de_sortie() {
        assert_eq!(Exit::of(Some(0)), Exit::Ok);
        assert_eq!(Exit::of(Some(3)), Exit::Partial);
        assert!(Exit::of(Some(3)).saved());
        assert_eq!(Exit::of(Some(10)), Exit::NoRepository);
        assert_eq!(Exit::of(Some(11)), Exit::Locked);
        assert_eq!(Exit::of(Some(12)), Exit::WrongPassword);
        assert_eq!(Exit::of(None), Exit::Interrupted);
        assert_eq!(Exit::of(Some(1)), Exit::Fatal(1));
        assert!(!Exit::of(Some(1)).saved());
        let m = Exit::Fatal(1).message("Fatal: unable to open repository at sftp:x\nsuite");
        assert!(m.ends_with("unable to open repository at sftp:x"), "{m}");
        assert!(Exit::Fatal(7).message("").contains('7'));
        assert!(!Exit::WrongPassword.message("").is_empty());
    }

    #[test]
    fn etat_et_resume() {
        let now = 1_000_000;
        let alive = |_: u32| true;
        let dead = |_: u32| false;
        let mut st = State::default();
        assert_eq!(
            summarize(&st, false, Schedule::Hourly, now, alive),
            Summary::Unconfigured
        );
        assert_eq!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::Never
        );
        st.last_success = Some(now - 600);
        assert_eq!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::UpToDate { last: now - 600 }
        );
        st.last_success = Some(now - 3 * 3600);
        assert_eq!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::Late {
                last: now - 3 * 3600
            }
        );
        // Quotidien : trois heures, c'est à jour ; à la demande, jamais en retard.
        assert!(matches!(
            summarize(&st, true, Schedule::Daily, now, alive),
            Summary::UpToDate { .. }
        ));
        st.last_success = Some(now - 30 * 86_400);
        assert!(matches!(
            summarize(&st, true, Schedule::Off, now, alive),
            Summary::UpToDate { .. }
        ));
        // Disque absent après la dernière copie.
        st.waiting = Some(now - 10);
        assert_eq!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::Waiting {
                last: Some(now - 30 * 86_400)
            }
        );
        // Un échec plus récent l'emporte.
        st.last_failure = Some(Failure {
            at: now - 5,
            message: "x".into(),
            ..Default::default()
        });
        assert!(matches!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::Failed { at, .. } if at == now - 5
        ));
        // Une réussite après l'échec l'efface.
        st.last_success = Some(now - 1);
        assert!(matches!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::UpToDate { .. }
        ));
        // En cours, si le processus vit encore.
        st.running = Some(Running {
            pid: 42,
            started: now - 30,
            percent: 0.4,
            ..Default::default()
        });
        assert_eq!(
            summarize(&st, true, Schedule::Hourly, now, alive),
            Summary::Running { percent: 0.4 }
        );
        assert!(matches!(
            summarize(&st, true, Schedule::Hourly, now, dead),
            Summary::UpToDate { .. }
        ));
        // Aller-retour JSON, fichier illisible ou ancien sans tout champ.
        assert_eq!(State::parse(&st.to_json()), st);
        assert_eq!(State::parse("{ cassé"), State::default());
        assert_eq!(State::parse(r#"{"last_success": 5}"#).last_success, Some(5));
    }

    /// MLG-460 : un échec noté pour une autre destination n'est pas montré ;
    /// une copie arrêtée, ou disparue sans finir, se dit interrompue ; le
    /// mot de passe rangé lève l'échec qu'il causait.
    #[test]
    fn echec_d_une_autre_destination_et_copie_interrompue() {
        let now = 1_000_000;
        let dead = |_: u32| false;
        let mut st = State {
            last_success: Some(now - 7200),
            last_failure: Some(Failure {
                at: now - 600,
                message: "pas de mot de passe".into(),
                repo: Some("/run/media/u/A/hyprdesk-sauvegarde".into()),
                kind: Some(KIND_PASSWORD.into()),
            }),
            ..Default::default()
        };
        let a = Some("/run/media/u/A/hyprdesk-sauvegarde");
        let b = Some("/run/media/u/B/hyprdesk-sauvegarde");
        assert!(matches!(
            summarize_for(&st, a, Schedule::Hourly, now, dead),
            Summary::Failed { .. }
        ));
        assert!(matches!(
            summarize_for(&st, b, Schedule::Hourly, now, dead),
            Summary::UpToDate { .. }
        ));
        assert_eq!(
            summarize_for(&st, None, Schedule::Hourly, now, dead),
            Summary::Unconfigured
        );
        // Le mot de passe rangé pour A lève l'échec ; pour B, il reste.
        let mut other = st.clone();
        assert!(!other.clear_password_failure("/run/media/u/B/hyprdesk-sauvegarde"));
        assert!(other.last_failure.is_some());
        assert!(st.clear_password_failure("/run/media/u/A/hyprdesk-sauvegarde"));
        assert!(st.last_failure.is_none());
        // Copie arrêtée après la dernière réussite.
        st.last_interrupted = Some(now - 60);
        assert_eq!(
            summarize_for(&st, a, Schedule::Hourly, now, dead),
            Summary::Interrupted { at: now - 60 }
        );
        assert!(summary_text(&Summary::Interrupted { at: now - 60 }, now).contains('1'));
        assert_eq!(summary_id(&Summary::Interrupted { at: 1 }), "interrupted");
        // Processus d'une copie disparu (tué) : interrompue elle aussi.
        st.last_interrupted = None;
        st.running = Some(Running {
            pid: 7,
            started: now - 30,
            ..Default::default()
        });
        assert_eq!(
            summarize_for(&st, a, Schedule::Hourly, now, dead),
            Summary::Interrupted { at: now - 30 }
        );
        // Un échec postérieur à l'arrêt l'emporte.
        st.last_failure = Some(Failure {
            at: now - 5,
            message: "x".into(),
            ..Default::default()
        });
        assert!(matches!(
            summarize_for(&st, a, Schedule::Hourly, now, dead),
            Summary::Failed { at, .. } if at == now - 5
        ));
    }

    #[test]
    fn historique_borne() {
        let mut st = State::default();
        for i in 0..(HISTORY_MAX as i64 + 5) {
            st.record(Record {
                started: i,
                ended: i + 1,
                result: RESULT_OK.into(),
                ..Default::default()
            });
        }
        assert_eq!(st.history.len(), HISTORY_MAX);
        assert_eq!(st.recent(1).next().unwrap().started, HISTORY_MAX as i64 + 4);
        assert_eq!(st.history[0].started, 5);
        // Ancien état.json sans historique ni champs nouveaux : lu tel quel.
        let old = State::parse(r#"{"running":{"pid":3,"started":9,"percent":0.5}}"#);
        assert_eq!(old.running.as_ref().unwrap().phase, "");
        assert!(old.history.is_empty());
        assert_eq!(State::parse(&st.to_json()), st);
    }

    #[test]
    fn unites_systemd() {
        let s = service_unit("/home/u/.local/bin/hyprdesk");
        assert!(s.contains("ExecStart=/home/u/.local/bin/hyprdesk backup run --scheduled\n"));
        assert!(s.contains("Type=oneshot"));
        assert!(s.contains("IOSchedulingClass=idle"));
        // MLG-460 : systemd arrête hyprdesk seul, qui arrête restic proprement.
        assert!(s.contains("KillMode=mixed\n"));
        let q = service_unit("/opt/mon dossier/100%/hyprdesk");
        assert!(
            q.contains("ExecStart=\"/opt/mon dossier/100%%/hyprdesk\" backup run"),
            "{q}"
        );
        assert_eq!(timer_unit(Schedule::Off), None);
        let t = timer_unit(Schedule::Hourly).unwrap();
        assert!(t.contains("OnCalendar=hourly\n"));
        assert!(t.contains("Persistent=true"));
        assert!(t.contains("WantedBy=timers.target"));
        assert!(
            timer_unit(Schedule::Daily)
                .unwrap()
                .contains("OnCalendar=daily\n")
        );
    }

    #[test]
    fn mot_de_passe_tire_au_hasard() {
        let mut rng = rand::rng();
        let a = generate_password(&mut rng);
        let b = generate_password(&mut rng);
        assert_ne!(a, b);
        assert_eq!(a.len(), 6 * 5 + 5);
        assert!(
            a.split('-')
                .all(|g| g.len() == 5 && g.bytes().all(|c| ALPHABET.contains(&c)))
        );
    }

    #[test]
    fn noms_de_restauration() {
        let when = FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 11, 28, 18, 4, 0)
            .unwrap();
        let none = |_: &Path| false;
        assert_eq!(
            restore_name(Path::new("/home/u/rapport.pdf"), false, &when, none),
            PathBuf::from("/home/u/rapport (sauvegarde du 2026-11-28 18h04).pdf")
        );
        assert_eq!(
            restore_name(Path::new("/home/u/.bashrc"), false, &when, none),
            PathBuf::from("/home/u/.bashrc (sauvegarde du 2026-11-28 18h04)")
        );
        assert_eq!(
            restore_name(Path::new("/home/u/Photos.2025"), true, &when, none),
            PathBuf::from("/home/u/Photos.2025 (sauvegarde du 2026-11-28 18h04)")
        );
        // Déjà là : numéroté, jamais par-dessus.
        let taken = |p: &Path| !p.to_string_lossy().contains(", 3)");
        assert_eq!(
            restore_name(Path::new("/home/u/a.txt"), false, &when, taken),
            PathBuf::from("/home/u/a (sauvegarde du 2026-11-28 18h04, 3).txt")
        );
    }

    #[test]
    fn textes_de_l_etat() {
        assert_eq!(ago_text(-5), "à l'instant");
        assert_eq!(ago_text(59), "à l'instant");
        assert_eq!(ago_text(300), "il y a 5 min");
        assert_eq!(ago_text(3 * 3600 + 10), "il y a 3 h");
        assert_eq!(ago_text(2 * 86_400), "il y a 2 j");
        let now = 10_000;
        assert_eq!(
            summary_text(&Summary::Running { percent: 0.426 }, now),
            "Sauvegarde en cours : 43 %"
        );
        assert_eq!(
            summary_text(&Summary::UpToDate { last: now - 600 }, now),
            "Dernière sauvegarde il y a 10 min"
        );
        assert!(
            summary_text(
                &Summary::Failed {
                    at: now,
                    message: "dépôt".into()
                },
                now
            )
            .ends_with(": dépôt")
        );
        assert!(summary_text(&Summary::Waiting { last: None }, now).contains("absent"));
        assert_eq!(size_text(512), "512 octets");
        assert_eq!(size_text(1536), "1,5 Ko");
        assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3,0 Go");
    }

    #[test]
    fn reglages_lus_de_la_configuration() {
        let g = crate::config::General::default();
        let o = options(&g);
        assert_eq!(o.destination, "");
        assert_eq!(o.schedule, Schedule::Hourly);
        assert_eq!(o.keep, Keep::default());
        assert_eq!(
            o.source_paths(Path::new("/home/u")),
            vec![PathBuf::from("/home/u")]
        );
        assert!(o.exclude.is_empty());
    }

    /// Module de barre : mot de l'état, pourcentage borné pendant une copie.
    #[test]
    fn etat_du_module_de_barre() {
        let now = 10_000;
        let b = bar_status_of(&Summary::Running { percent: 1.7 }, now, true);
        assert_eq!((b.state, b.percent), ("running", 1.0));
        let b = bar_status_of(&Summary::UpToDate { last: now - 300 }, now, false);
        assert_eq!((b.state, b.percent, b.restic), ("ok", 0.0, false));
        assert!(b.text.contains('5'), "{}", b.text);
        for (s, id) in [
            (Summary::Unconfigured, "unconfigured"),
            (
                Summary::Failed {
                    at: 1,
                    message: "x".into(),
                },
                "failed",
            ),
            (Summary::Waiting { last: None }, "waiting"),
            (Summary::Never, "never"),
            (Summary::Late { last: 1 }, "late"),
        ] {
            assert_eq!(summary_id(&s), id);
        }
    }

    /// Section de `doctor` : sans destination, la marche à suivre ; avec un
    /// disque absent, un mot de passe manquant et un minuteur arrêté, trois ✗.
    #[test]
    fn rapport_de_doctor() {
        let h = home();
        let mut f = Facts {
            restic: Some("0.20.0".into()),
            secret_tool: true,
            password: false,
            availability: None,
            timer: false,
            summary: Summary::Unconfigured,
        };
        let o = Options::default();
        let lines = report_lines(&o, &f, &h);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].0, Some(true));
        assert!(lines[0].1.contains("0.20.0"));
        assert_eq!(lines[2].0, None);
        assert!(lines[2].1.contains("backup.destination"));

        let o = Options {
            destination: "/run/media/u/Disque/hyprdesk-sauvegarde".into(),
            ..Options::default()
        };
        f.restic = None;
        f.availability = Some(Availability::DiskAbsent);
        f.summary = Summary::Waiting { last: None };
        let lines = report_lines(&o, &f, &h);
        let bad: Vec<&str> = lines
            .iter()
            .filter(|(ok, _)| *ok == Some(false))
            .map(|(_, l)| l.as_str())
            .collect();
        assert_eq!(bad.len(), 4, "{bad:?}");
        assert!(bad[0].contains("restic"));
        assert!(bad[1].contains("/run/media/u/Disque/hyprdesk-sauvegarde"));
        assert!(bad[3].contains("hyprdesk-backup.timer"));

        // Copies à la demande : le minuteur arrêté n'est pas une faute.
        let o = Options {
            schedule: Schedule::Off,
            ..o
        };
        f.timer = false;
        let last = report_lines(&o, &f, &h).pop().unwrap();
        assert_eq!(last.0, None);
        let text = report(&o, &f, &h, 0);
        assert!(text.lines().count() == 6, "{text}");
        assert!(text.contains("✗ "));
    }
}
