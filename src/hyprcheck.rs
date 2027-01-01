//! Ménage de la configuration de Hyprland (Réglages → Configuration de
//! Hyprland) : incohérences et conflits de `hyprland.lua`, chacun avec sa
//! correction quand elle est sûre.
//!
//! - erreurs signalées par Hyprland (`hyprctl configerrors`) ;
//! - règles de workspace de hyprland.lua : écran absent (le workspace ne
//!   s'affiche pas), ou en conflit avec Réglages → Workspaces ;
//! - raccourcis en double (même combinaison sur deux lignes actives) ;
//! - raccourcis de hyprland.lua ou des fichiers qu'il charge (binds.lua…) qui
//!   doublent un raccourci tenu par hyprdesk (`keys.files`, MLG-441) ;
//! - démarrages en double, ou d'un programme absent ;
//! - programmes en doublon avec ce que hyprdesk fait lui-même (fond d'écran,
//!   barre, notifications, veille, agent polkit, presse-papiers) ;
//! - `require` d'un fichier absent ;
//! - lignes déjà commentées par hyprdesk (« géré par hyprdesk ») ;
//! - copies de sauvegarde accumulées (la plus récente de chaque sorte reste).
//!
//! Les corrections commentent ou suppriment une ligne (après une copie de
//! hyprland.lua), ou suppriment des copies ; une ligne qui a changé entre
//! l'analyse et la correction n'est pas touchée.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Error,
    WorkspaceRule,
    DuplicateBind,
    DuplicateStart,
    MissingProgram,
    MissingRequire,
    Managed,
    StaleComment,
    Backups,
    /// Fichier de configuration que plus rien ne lit (MLG-140).
    DeadFile,
    /// Ancienne config en commentaire qui contredit la config en vigueur.
    Contradiction,
    /// Veille : l'écran s'éteint avant le verrouillage.
    IdleOrder,
    /// Raccourci de Hyprland sur la combinaison d'un raccourci de hyprdesk
    /// (MLG-441).
    HyprdeskBind,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Error => "Erreur de configuration",
            Kind::WorkspaceRule => "Règle de workspace",
            Kind::DuplicateBind => "Raccourci en double",
            Kind::DuplicateStart => "Démarrage en double",
            Kind::MissingProgram => "Programme absent",
            Kind::MissingRequire => "Fichier requis absent",
            Kind::Managed => "Fait par hyprdesk",
            Kind::StaleComment => "Ligne commentée par hyprdesk",
            Kind::Backups => "Copies de sauvegarde",
            Kind::DeadFile => "Fichier plus lu",
            Kind::Contradiction => "Commentaire contraire à la config",
            Kind::IdleOrder => "Verrouillage après l'extinction",
            Kind::HyprdeskBind => "Doublon d'un raccourci de hyprdesk",
        }
    }
}

/// Correction proposée.
#[derive(Debug, Clone, PartialEq)]
pub enum Fix {
    /// Mettre en commentaire la ligne (0 = première), si elle vaut toujours ce texte.
    Comment(usize, String),
    /// Supprimer la ligne, si elle vaut toujours ce texte.
    Delete(usize, String),
    /// Supprimer ces fichiers.
    DeleteFiles(Vec<PathBuf>),
    /// Ranger ces fichiers dans l'archive de hyprdesk
    /// (`$XDG_STATE_HOME/hyprdesk/archive/<date>/`).
    Archive(Vec<PathBuf>),
    /// Mettre en commentaire la ligne `line` (0 = première) de `file`
    /// (hyprland.lua ou un fichier qu'il charge, relatif à son dossier), si
    /// elle vaut toujours `text` ; `note` suit en fin de ligne.
    CommentIn {
        file: String,
        line: usize,
        text: String,
        note: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub kind: Kind,
    /// Ligne dans hyprland.lua (à partir de 1).
    pub line: Option<usize>,
    pub excerpt: String,
    pub detail: String,
    pub fix: Option<Fix>,
    /// Correction sûre, comprise dans « Tout ranger ».
    pub safe: bool,
}

impl Finding {
    /// Fichier de la ligne quand ce n'est pas hyprland.lua (`binds.lua`).
    pub fn other_file(&self) -> Option<&str> {
        match &self.fix {
            Some(Fix::CommentIn { file, .. }) if file != crate::compositeur::fichier() => {
                Some(file)
            }
            _ => None,
        }
    }
}

/// Raccourci tenu par hyprdesk, qu'aucune ligne de Hyprland ne doit doubler.
#[derive(Debug, Clone, PartialEq)]
pub struct Owned {
    /// Clé de configuration (`keys.files`).
    pub key: &'static str,
    /// Libellé de l'action (`keymap::FILES_LABEL`), traduit à l'affichage.
    pub label: &'static str,
    pub combo: String,
    /// Fin de la note laissée sur la ligne commentée (« ouvre kinesis-scout »).
    pub does: &'static str,
}

/// Raccourcis tenus par hyprdesk que le ménage défend : les fichiers
/// (`keys.files`) ; un raccourci coupé n'y est pas.
pub fn owned_keys(keys: &crate::config::Keys) -> Vec<Owned> {
    let mut v = Vec::new();
    if !keys.files.trim().is_empty() {
        v.push(Owned {
            key: "keys.files",
            label: crate::keymap::FILES_LABEL,
            combo: keys.files.trim().to_string(),
            does: "ouvre kinesis-scout",
        });
    }
    if !keys.terminal.trim().is_empty() {
        v.push(Owned {
            key: "keys.terminal",
            label: crate::keymap::TERMINAL_LABEL,
            combo: keys.terminal.trim().to_string(),
            does: "ouvre le terminal choisi (hyprdesk term)",
        });
    }
    if !keys.perfmon.trim().is_empty() {
        v.push(Owned {
            key: "keys.perfmon",
            label: crate::keymap::PERFMON_LABEL,
            combo: keys.perfmon.trim().to_string(),
            does: "ouvre KPerf (hyprdesk perfmon)",
        });
    }
    v
}

/// Lignes de Hyprland (`source` : hyprland.lua et les fichiers qu'il charge,
/// `keymap::load_source`) sur la combinaison d'un raccourci de hyprdesk.
/// `read` : le texte d'un fichier, relatif au dossier de hyprland.lua.
pub fn hyprdesk_doubles(
    source: &[crate::keymap::SourceBind],
    owned: &[Owned],
    read: impl Fn(&str) -> Option<String>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut texts: HashMap<String, Option<String>> = HashMap::new();
    for o in owned {
        let Some(n) = crate::keymap::norm(&o.combo) else {
            continue;
        };
        for b in source.iter().filter(|b| b.combo == n) {
            let src = texts.entry(b.file.clone()).or_insert_with(|| read(&b.file));
            let Some(text) = src
                .as_deref()
                .and_then(|s| s.lines().nth(b.line - 1))
                .map(str::to_string)
            else {
                continue;
            };
            out.push(Finding {
                kind: Kind::HyprdeskBind,
                line: Some(b.line),
                excerpt: format!("{} : {}", b.file, text.trim()),
                detail: crate::tr!(
                    "{k} est le raccourci de hyprdesk « {label} » ({key}) : tant que cette ligne reste, hyprdesk ne le pose que bureau affiché",
                    k = o.combo,
                    label = crate::i18n::tr(o.label),
                    key = o.key
                ),
                fix: Some(Fix::CommentIn {
                    file: b.file.clone(),
                    line: b.line - 1,
                    text,
                    note: format!("hyprdesk : {} {} ({})", o.combo, o.does, o.key),
                }),
                safe: false,
            });
        }
    }
    out
}

/// Ce que hyprdesk fait lui-même : programmes en doublon, et pourquoi.
pub type Managed = Vec<(&'static [&'static str], &'static str)>;

/// Programmes que hyprdesk remplace, selon ce qui est actif.
pub fn managed(
    wallpaper: bool,
    bar: bool,
    notifications: bool,
    idle: bool,
    clipboard: bool,
) -> Managed {
    let mut v: Managed = vec![(
        crate::takeover::POLKIT_AGENTS,
        "hyprdesk est l'agent polkit de la session",
    )];
    if wallpaper {
        v.push((
            &["hyprpaper", "swaybg", "swww-daemon", "wpaperd"],
            "hyprdesk dessine le fond d'écran",
        ));
    }
    if bar {
        v.push((&["waybar", "ags", "eww"], "la barre de hyprdesk est active"));
    }
    if notifications {
        v.push((
            &["mako", "dunst", "swaync", "fnott", "wayle"],
            "hyprdesk affiche les notifications",
        ));
    }
    if idle {
        v.push((
            &["hypridle", "swayidle"],
            "hyprdesk lance et règle la veille (hypridle)",
        ));
    }
    if clipboard {
        v.push((
            &["cliphist"],
            "hyprdesk tient l'historique du presse-papiers",
        ));
    }
    v
}

/// Programme lancé par une commande (`sh -c '…'` compris, variables
/// d'environnement et `env` écartés).
pub fn program_of(cmd: &str) -> Option<String> {
    let mut c = cmd.trim();
    for sh in ["sh -c ", "bash -c ", "zsh -c "] {
        if let Some(rest) = c.strip_prefix(sh) {
            c = rest.trim().trim_matches(|ch| ch == '\'' || ch == '"');
        }
    }
    let first = c.split([';', '&', '|']).next()?.trim();
    first
        .split_whitespace()
        .find(|t| *t != "env" && !t.contains('=') && *t != "exec")
        .map(|t| t.trim_matches(|ch| ch == '\'' || ch == '"').to_string())
}

/// Ligne de code mise en commentaire par hyprdesk (takeover, installation) ;
/// les commentaires explicatifs (« … géré par hyprdesk ; anciens réglages »)
/// restent : ce ne sont pas des lignes mortes.
fn hyprdesk_comment(line: &str) -> bool {
    let t = line.trim_start();
    let code = t.strip_prefix("--").map(str::trim_start).is_some_and(|c| {
        c.starts_with("hl.") || c.starts_with("exec") || c.starts_with("require(")
    });
    code && [
        "géré par hyprdesk",
        "gérée par hyprdesk",
        "gérées par hyprdesk",
        "retiré : hyprdesk",
    ]
    .iter()
    .any(|m| t.contains(m))
}

/// Analyse de hyprland.lua : `dir` son dossier (require), `exists` : le
/// programme est-il installé.
/// Valeur d'un champ texte d'une table Lua sur une ligne (`monitor = "DP-1"`).
fn field(line: &str, name: &str) -> Option<String> {
    let i = line.find(&format!("{name} ="))?;
    let rest = line[i + name.len() + 2..].trim_start();
    let q = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    rest[1..].split(q).next().map(str::to_string)
}

/// Règles de workspace actives de hyprland.lua : (ligne à partir de 0,
/// workspace, écran).
pub fn workspace_rules(src: &str) -> Vec<(usize, Option<String>, Option<String>)> {
    src.lines()
        .enumerate()
        .filter(|(_, l)| {
            let t = l.trim_start();
            !t.starts_with("--") && t.contains("hl.workspace_rule(")
        })
        .map(|(n, l)| (n, field(l, "workspace"), field(l, "monitor")))
        .collect()
}

/// Ce que l'analyse doit savoir de la session.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// Raccourcis tenus par hyprdesk (`owned_keys`).
    pub owned: Vec<Owned>,
    /// Écrans branchés (vide : inconnus).
    pub monitors: Vec<String>,
    /// hyprdesk place les workspaces (paquet Workspaces actif).
    pub workspaces: bool,
    /// Écran éteint avant le verrouillage (`idle::exposure`).
    pub idle_warning: Option<String>,
}

pub fn analyse(
    src: &str,
    dir: &Path,
    managed: &Managed,
    session: &Session,
    exists: impl Fn(&str) -> bool,
) -> Vec<Finding> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    // Règles de workspace : écran absent, ou en conflit avec hyprdesk.
    for (n, ws, mon) in workspace_rules(src) {
        let absent = mon.as_ref().filter(|m| {
            !session.monitors.is_empty()
                && !m.starts_with("desc:")
                && !session.monitors.iter().any(|x| x == *m)
        });
        let detail = match (absent, session.workspaces) {
            (Some(m), _) => crate::tr!(
                "écran « {m} » absent : le workspace {w} ne s'affiche pas",
                m = m,
                w = ws.as_deref().unwrap_or("?")
            ),
            (None, true) => crate::i18n::tr(
                "en conflit avec Réglages → Workspaces, où hyprdesk pose ses propres règles",
            )
            .to_string(),
            (None, false) => continue,
        };
        out.push(Finding {
            kind: Kind::WorkspaceRule,
            line: Some(n + 1),
            excerpt: lines[n].trim().to_string(),
            detail,
            fix: Some(Fix::Comment(n, lines[n].to_string())),
            safe: true,
        });
    }
    // Raccourcis en double.
    let mut seen: HashMap<(u32, String), usize> = HashMap::new();
    for b in crate::keymap::parse_source(src) {
        match seen.get(&b.combo) {
            Some(first) => {
                let text = lines.get(b.line - 1).copied().unwrap_or_default();
                out.push(Finding {
                    kind: Kind::DuplicateBind,
                    line: Some(b.line),
                    excerpt: text.trim().to_string(),
                    detail: crate::tr!(
                        "même combinaison qu'à la ligne {l} : seule la dernière agit",
                        l = first
                    ),
                    fix: Some(Fix::Comment(b.line - 1, text.to_string())),
                    safe: false,
                });
            }
            None => {
                seen.insert(b.combo.clone(), b.line);
            }
        }
    }
    // Démarrages.
    let mut started: BTreeMap<String, usize> = BTreeMap::new();
    for it in crate::session_start::scan_hyprland(src)
        .into_iter()
        .filter(|i| i.enabled && !i.locked)
    {
        let text = lines.get(it.line).copied().unwrap_or_default().to_string();
        if let Some(first) = started.get(&it.command) {
            out.push(Finding {
                kind: Kind::DuplicateStart,
                line: Some(it.line + 1),
                excerpt: it.command.clone(),
                detail: crate::tr!("déjà lancé à la ligne {l}", l = first + 1),
                fix: Some(Fix::Comment(it.line, text)),
                safe: true,
            });
            continue;
        }
        started.insert(it.command.clone(), it.line);
        let Some(prog) = program_of(&it.command) else {
            continue;
        };
        // Tous les mots de la commande (`sh -c 'sleep 5 && hyprpaper'`).
        let words: Vec<&str> = it
            .command
            .split(|c: char| c.is_whitespace() || "'\";&|".contains(c))
            .filter(|w| !w.is_empty())
            .map(|w| w.rsplit('/').next().unwrap_or(w))
            .collect();
        if let Some((_, why)) = managed
            .iter()
            .find(|(names, _)| names.iter().any(|n| words.contains(n)))
        {
            out.push(Finding {
                kind: Kind::Managed,
                line: Some(it.line + 1),
                excerpt: it.command.clone(),
                detail: crate::i18n::tr(why).to_string(),
                fix: Some(Fix::Comment(it.line, text.clone())),
                safe: true,
            });
        } else if !exists(&prog) {
            out.push(Finding {
                kind: Kind::MissingProgram,
                line: Some(it.line + 1),
                excerpt: it.command.clone(),
                detail: crate::tr!("« {p} » n'est pas installé", p = prog),
                fix: Some(Fix::Comment(it.line, text)),
                safe: true,
            });
        }
    }
    for (n, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        // require d'un fichier absent.
        if !t.starts_with("--")
            && let Some(rest) = t.strip_prefix("require(")
            && let Some(name) = rest
                .trim_start_matches(['"', '\''])
                .split(['"', '\''])
                .next()
            && !name.is_empty()
        {
            let file = dir.join(format!("{}.lua", name.replace('.', "/")));
            if !file.is_file() {
                out.push(Finding {
                    kind: Kind::MissingRequire,
                    line: Some(n + 1),
                    excerpt: t.to_string(),
                    detail: crate::tr!(
                        "{f} n'existe pas : Hyprland s'arrête sur cette ligne",
                        f = file.display()
                    ),
                    fix: Some(Fix::Comment(n, l.to_string())),
                    safe: false,
                });
            }
        }
        if hyprdesk_comment(l) {
            out.push(Finding {
                kind: Kind::StaleComment,
                line: Some(n + 1),
                excerpt: t.to_string(),
                detail: crate::i18n::tr("déjà coupée : la ligne peut partir").to_string(),
                fix: Some(Fix::Delete(n, l.to_string())),
                safe: true,
            });
        }
    }
    out.sort_by_key(|f| (f.kind, f.line));
    out
}

/// Copies de sauvegarde en trop du dossier : par sorte (`hyprland.lua.avant-hyprdesk-lock.bak`…),
/// la plus récente reste.
pub fn old_backups(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut by_kind: BTreeMap<String, Vec<(std::time::SystemTime, PathBuf)>> = BTreeMap::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !(name.ends_with(".bak") || name.contains(".bak-") || name.contains(".bak.")) {
            continue;
        }
        // Sorte : le nom sans horodatage ni chiffres.
        let kind: String = name.chars().filter(|c| !c.is_ascii_digit()).collect();
        let t = e
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        by_kind.entry(kind).or_default().push((t, e.path()));
    }
    let mut out = Vec::new();
    for (_, mut v) in by_kind {
        v.sort();
        v.pop();
        out.extend(v.into_iter().map(|(_, p)| p));
    }
    out.sort();
    out
}

/// Erreurs de configuration en cours, d'après Hyprland.
pub fn config_errors() -> Vec<String> {
    crate::compositeur::hyprctl::commande()
        .arg("configerrors")
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Relevé complet : erreurs, analyse de hyprland.lua, copies en trop.
/// Sur Kinesis, ses erreurs et la veille seulement : il ne lit pas
/// hyprland.lua, et ne saurait donc pas dire si une correction l'abîme.
pub fn full(config_path: &Path, managed: &Managed, session: &Session) -> Vec<Finding> {
    let hypr = crate::session_start::hyprland_path(config_path);
    let dir = hypr.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut out: Vec<Finding> = config_errors()
        .into_iter()
        .map(|e| Finding {
            kind: Kind::Error,
            line: None,
            excerpt: e,
            detail: String::new(),
            fix: None,
            safe: false,
        })
        .collect();
    let menage = crate::compositeur::actuel().menage();
    if menage && let Ok(src) = std::fs::read_to_string(&hypr) {
        out.extend(analyse(
            &src,
            &dir,
            managed,
            session,
            crate::launch::executable,
        ));
        let monitors_ours = std::fs::read_to_string(dir.join("monitors.lua"))
            .is_ok_and(|m| crate::hyprsrc::generated(&m));
        out.extend(contradictions(&src, session.workspaces, monitors_ours));
    }
    if menage {
        out.extend(hyprdesk_doubles(
            &crate::keymap::load_source(&hypr),
            &session.owned,
            |f| std::fs::read_to_string(dir.join(f)).ok(),
        ));
        out.extend(dead_files(&dir, managed));
    }
    if let Some(w) = &session.idle_warning {
        out.push(Finding {
            kind: Kind::IdleOrder,
            line: None,
            excerpt: w.clone(),
            detail: crate::i18n::tr("Réglages → Verrouillage → Veille").to_string(),
            fix: None,
            safe: false,
        });
    }
    let old = if menage {
        old_backups(&dir)
    } else {
        Vec::new()
    };
    if !old.is_empty() {
        out.push(Finding {
            kind: Kind::Backups,
            line: None,
            excerpt: crate::tr!("{n} copie(s) dans {d}", n = old.len(), d = dir.display()),
            detail: crate::i18n::tr("la plus récente de chaque sorte est gardée").to_string(),
            fix: Some(Fix::DeleteFiles(old)),
            safe: true,
        });
    }
    out
}

/// Applique des corrections ; hyprland.lua est copié avant (une copie par
/// passage). Rend le nombre de corrections faites.
pub fn apply(config_path: &Path, fixes: &[Fix]) -> Result<usize, String> {
    let hypr = crate::session_start::hyprland_path(config_path);
    let dir = hypr.parent().map(Path::to_path_buf).unwrap_or_default();
    // Lignes des fichiers chargés (binds.lua…), et de hyprland.lua par la même
    // voie : d'abord, sans décaler les lignes que les suppressions visent.
    let mut done = comment_in(&dir, fixes)?;
    let line_fixes: Vec<&Fix> = fixes
        .iter()
        .filter(|f| matches!(f, Fix::Comment(..) | Fix::Delete(..)))
        .collect();
    if !line_fixes.is_empty() {
        let before = done;
        let src = std::fs::read_to_string(&hypr).map_err(|e| e.to_string())?;
        let mut lines: Vec<Option<String>> = src.lines().map(|l| Some(l.to_string())).collect();
        for f in &line_fixes {
            match f {
                Fix::Comment(i, text) => {
                    if let Some(Some(l)) = lines.get_mut(*i)
                        && l == text
                    {
                        let t = l.trim_start();
                        let indent = &l[..l.len() - t.len()];
                        *l = format!("{indent}-- {t} -- hyprdesk : ménage");
                        done += 1;
                    }
                }
                Fix::Delete(i, text) => {
                    if lines
                        .get(*i)
                        .is_some_and(|l| l.as_deref() == Some(text.as_str()))
                    {
                        lines[*i] = None;
                        done += 1;
                    }
                }
                Fix::DeleteFiles(_) | Fix::Archive(_) | Fix::CommentIn { .. } => {}
            }
        }
        if done > before {
            let mut out: String = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
            if src.ends_with('\n') {
                out.push('\n');
            }
            // Historique (état d'avant) et vérification par Hyprland : une
            // erreur nouvelle remet hyprland.lua comme avant.
            let _reason = crate::history::reason("menage");
            crate::hyprwrite::write_checked(&[crate::hyprwrite::Change {
                path: hypr.clone(),
                content: Some(out),
            }])?;
        }
    }
    for f in fixes {
        if let Fix::DeleteFiles(files) = f {
            for p in files {
                if std::fs::remove_file(p).is_ok() {
                    done += 1;
                }
            }
        }
        if let Fix::Archive(files) = f {
            // À côté de l'historique, pas dedans : l'élagage à 30 jours ne
            // concerne que les instantanés.
            let dest = crate::history::state_dir()
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(crate::history::state_dir)
                .join("archive")
                .join(chrono::Local::now().format("%Y%m%d-%H%M%S").to_string());
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            for p in files {
                let Some(name) = p.file_name() else { continue };
                if std::fs::copy(p, dest.join(name)).is_ok() && std::fs::remove_file(p).is_ok() {
                    done += 1;
                }
            }
        }
    }
    Ok(done)
}

/// Texte de `src` avec chaque ligne visée par `fixes` (`Fix::CommentIn` de
/// `file`) mise en commentaire, la note en fin de ligne ; une ligne qui a
/// changé n'est pas touchée. Rend le texte et le nombre de lignes commentées.
pub fn commented(src: &str, file: &str, fixes: &[Fix]) -> (String, usize) {
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    let mut n = 0;
    for f in fixes {
        if let Fix::CommentIn {
            file: f_file,
            line,
            text,
            note,
        } = f
            && f_file == file
            && let Some(l) = lines.get_mut(*line)
            && l == text
        {
            let t = l.trim_start();
            let indent = &l[..l.len() - t.len()];
            *l = format!("{indent}-- {t} -- {note}");
            n += 1;
        }
    }
    let mut out = lines.join("\n");
    if src.ends_with('\n') {
        out.push('\n');
    }
    (out, n)
}

/// Applique les `Fix::CommentIn`, un fichier à la fois relu, tous écrits
/// ensemble et vérifiés par Hyprland (une erreur nouvelle les remet).
fn comment_in(dir: &Path, fixes: &[Fix]) -> Result<usize, String> {
    let mut files: Vec<&str> = Vec::new();
    for f in fixes {
        if let Fix::CommentIn { file, .. } = f
            && !files.contains(&file.as_str())
        {
            files.push(file);
        }
    }
    let mut changes = Vec::new();
    let mut done = 0;
    for file in files {
        // Jamais hors du dossier de Hyprland.
        if file.split('/').any(|p| p == "..") || file.starts_with('/') {
            continue;
        }
        let path = dir.join(file);
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        let (out, n) = commented(&src, file, fixes);
        if n > 0 {
            done += n;
            changes.push(crate::hyprwrite::Change {
                path,
                content: Some(out),
            });
        }
    }
    if !changes.is_empty() {
        let _reason = crate::history::reason("menage");
        crate::hyprwrite::write_checked(&changes)?;
    }
    Ok(done)
}

/// Contradictions et doublons du texte de hyprland.lua (MLG-140) :
/// anciens écrans et règles de workspace en commentaire (tenus par hyprdesk),
/// mentions d'outils qui ne tiennent plus rien (hyprdmc), et
/// `systemctl --user import-environment` déjà couvert par une ligne
/// précédente (`hyprdesk start` transmet les siennes).
pub fn contradictions(src: &str, workspaces: bool, monitors_ours: bool) -> Vec<Finding> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    let del = |i: usize, why: &str| Finding {
        kind: Kind::Contradiction,
        line: Some(i + 1),
        excerpt: lines[i].trim().to_string(),
        detail: crate::i18n::tr(why).to_string(),
        fix: Some(Fix::Delete(i, lines[i].to_string())),
        safe: true,
    };
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        let commented = t.starts_with("--");
        let code = t.trim_start_matches('-').trim_start();
        if commented && monitors_ours && code.starts_with("hl.monitor(") {
            // Bloc d'écran en commentaire, jusqu'à sa fin « }) ».
            let mut j = i;
            while j < lines.len() {
                let c = lines[j].trim_start();
                if !c.starts_with("--") {
                    break;
                }
                out.push(del(
                    j,
                    "ancien écran en commentaire : les écrans sont dans monitors.lua",
                ));
                if c.trim_start_matches('-').trim_start().starts_with("})") || c.contains("})") {
                    break;
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        if commented && code.to_lowercase().contains("hyprdmc") {
            out.push(del(
                i,
                "hyprdmc ne tient plus rien : hyprdesk tient écrans et clavier",
            ));
        } else if commented && workspaces && code.starts_with("hl.workspace_rule(") {
            out.push(del(
                i,
                "ancienne règle en commentaire : hyprdesk place les workspaces (Réglages → Workspaces)",
            ));
        }
        i += 1;
    }
    // import-environment déjà couvert.
    let mut seen: std::collections::BTreeSet<String> = Default::default();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("--") {
            continue;
        }
        if t.contains("hyprdesk start") || t.contains("kinesis_desktop start") {
            seen.extend(crate::superviseur::SESSION.map(String::from));
        }
        if !t.contains("import-environment") {
            continue;
        }
        let after = t.split("import-environment").nth(1).unwrap_or("");
        let vars: Vec<String> = after
            .split(|c: char| c.is_whitespace() || c == ';' || c == '\'' || c == '"' || c == ')')
            .map(str::trim)
            .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
            .map(str::to_string)
            .collect();
        let systemctl = t.contains("systemctl --user import-environment") && !t.contains("start ");
        if systemctl && !vars.is_empty() && vars.iter().all(|v| seen.contains(v)) {
            out.push(Finding {
                kind: Kind::DuplicateStart,
                line: Some(i + 1),
                excerpt: t.to_string(),
                detail: crate::i18n::tr("ces variables sont déjà transmises à systemd plus haut")
                    .to_string(),
                fix: Some(Fix::Comment(i, l.to_string())),
                safe: true,
            });
        }
        seen.extend(vars);
    }
    out
}

/// Fichiers de configuration que plus rien ne lit : `hypridle.conf` quand
/// hyprdesk lance la veille avec le sien, `hyprpaper.conf` quand hyprdesk
/// dessine le fond (`managed` dit ce que hyprdesk remplace).
pub fn dead_files(dir: &Path, managed: &Managed) -> Vec<Finding> {
    let replaces = |p: &str| managed.iter().any(|(progs, _)| progs.contains(&p));
    let mut out = Vec::new();
    for (file, prog, why) in [
        (
            "hypridle.conf",
            "hypridle",
            "hyprdesk lance hypridle avec son propre fichier",
        ),
        (
            "hyprpaper.conf",
            "hyprpaper",
            "hyprdesk dessine le fond d'écran, hyprpaper n'est plus lancé",
        ),
    ] {
        let p = dir.join(file);
        if p.is_file() && replaces(prog) {
            out.push(Finding {
                kind: Kind::DeadFile,
                line: None,
                excerpt: file.to_string(),
                detail: crate::i18n::tr(why).to_string(),
                fix: Some(Fix::Archive(vec![p])),
                safe: true,
            });
        }
    }
    out
}

/// Relevé en texte, pour LYRA.
pub fn report(findings: &[Finding]) -> String {
    let mut s = String::new();
    for f in findings {
        let line = f
            .line
            .map(|l| crate::tr!("ligne {l} : ", l = l))
            .unwrap_or_default();
        s += &format!(
            "- {} — {line}{}",
            crate::i18n::tr(f.kind.label()),
            f.excerpt
        );
        if !f.detail.is_empty() {
            s += &format!(" ({})", f.detail);
        }
        s.push('\n');
    }
    crate::tr!(
        "Voici le relevé de ma configuration Hyprland (~/.config/hypr/hyprland.lua) fait par hyprdesk :\n{r}\nExplique-moi chaque point, puis propose les corrections les plus sûres, une par une. Demande-moi avant de modifier quoi que ce soit, et ne touche jamais à inputs.lua, monitors.lua ni autostart.lua (tenus par hyprdesk).",
        r = s
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"local mainMod = "SUPER"
require("monitors")
require("absent")
hl.bind(mainMod .. " + R", hl.dsp.exec_cmd("rofi"))
hl.bind("SUPER + R", hl.dsp.exec_cmd("wofi"))
hl.on("hyprland.start", function()
    hl.exec_cmd("waybar")
    hl.exec_cmd("nm-applet")
    hl.exec_cmd("nm-applet")
    hl.exec_cmd("programme-inconnu --x")
    hl.exec_cmd("sh -c 'sleep 5 && hyprpaper'")
    hl.exec_cmd("sh -c 'wl-paste --type text --watch cliphist store'")
    -- hl.exec_cmd("hypridle") -- veille gérée par hyprdesk (idle_manage)
    -- éclairage nocturne géré par hyprdesk : anciens réglages 5200 K
end)
"#;

    #[test]
    fn releve_de_hyprland_lua() {
        let dir = std::env::temp_dir().join(format!("hyprcheck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("monitors.lua"), "").unwrap();
        let m = managed(true, true, true, true, true);
        let session = Session {
            monitors: vec!["eDP-1".into()],
            workspaces: true,
            ..Default::default()
        };
        let f = analyse(SRC, &dir, &m, &session, |p| p != "programme-inconnu");
        let kinds: Vec<(Kind, Option<usize>)> = f.iter().map(|f| (f.kind, f.line)).collect();
        assert!(kinds.contains(&(Kind::DuplicateBind, Some(5))), "{kinds:?}");
        assert!(
            kinds.contains(&(Kind::DuplicateStart, Some(9))),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&(Kind::MissingProgram, Some(10))),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&(Kind::Managed, Some(7))),
            "waybar : {kinds:?}"
        );
        assert!(
            kinds.contains(&(Kind::Managed, Some(11))),
            "hyprpaper : {kinds:?}"
        );
        assert!(
            kinds.contains(&(Kind::Managed, Some(12))),
            "cliphist : {kinds:?}"
        );
        assert!(
            kinds.contains(&(Kind::MissingRequire, Some(3))),
            "{kinds:?}"
        );
        assert!(!kinds.contains(&(Kind::MissingRequire, Some(2))));
        assert!(kinds.contains(&(Kind::StaleComment, Some(13))), "{kinds:?}");
        // Commentaire explicatif : gardé.
        assert!(
            !kinds.contains(&(Kind::StaleComment, Some(14))),
            "{kinds:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrections_sur_le_fichier() {
        let dir = std::env::temp_dir().join(format!("hyprcheck-fix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("hyprdesk.lua");
        std::fs::write(dir.join("hyprland.lua"), SRC).unwrap();
        let lines: Vec<&str> = SRC.lines().collect();
        let n = apply(
            &cfg,
            &[
                Fix::Comment(8, lines[8].to_string()),
                Fix::Delete(12, lines[12].to_string()),
                // Ligne qui a changé : pas touchée.
                Fix::Comment(6, "autre chose".into()),
            ],
        )
        .unwrap();
        assert_eq!(n, 2);
        let out = std::fs::read_to_string(dir.join("hyprland.lua")).unwrap();
        assert!(out.contains("    -- hl.exec_cmd(\"nm-applet\") -- hyprdesk : ménage"));
        assert!(!out.contains("idle_manage"));
        assert!(out.contains("    hl.exec_cmd(\"waybar\")"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doublon_d_un_raccourci_de_hyprdesk() {
        // MLG-441 : SUPER + E de binds.lua (Thunar) face à keys.files.
        let binds = concat!(
            "local HOME = os.getenv(\"HOME\")\n",
            "hl.bind(\"SUPER + Return\", hl.dsp.exec_cmd(\"kitty\"))\n",
            "    hl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"thunar\"))\n",
            "-- hl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"nautilus\"))\n",
        );
        let mut source =
            crate::keymap::parse_source("hl.bind(\"SUPER + R\", hl.dsp.exec_cmd(\"rofi\"))\n");
        source.extend(crate::keymap::parse_source(binds).into_iter().map(|mut b| {
            b.file = "binds.lua".into();
            b
        }));
        // Avec le terminal (MLG-454), la ligne SUPER + Return double aussi ;
        // le moniteur système (MLG-524) n'a pas de ligne ici.
        let all = owned_keys(&crate::config::Keys::default());
        assert_eq!(all.len(), 3);
        let both = hyprdesk_doubles(&source, &all, |f: &str| {
            (f == "binds.lua").then(|| binds.to_string())
        });
        let mut lines: Vec<_> = both.iter().filter_map(|f| f.line).collect();
        lines.sort();
        assert_eq!(lines, [2, 3]);
        let keys = crate::config::Keys {
            terminal: String::new(),
            perfmon: String::new(),
            ..Default::default()
        };
        let owned = owned_keys(&keys);
        assert_eq!(owned.len(), 1);
        let read = |f: &str| (f == "binds.lua").then(|| binds.to_string());
        let f = hyprdesk_doubles(&source, &owned, read);
        assert_eq!(f.len(), 1, "seule la ligne active : {f:?}");
        let x = &f[0];
        assert_eq!(
            (x.kind, x.line, x.safe),
            (Kind::HyprdeskBind, Some(3), false)
        );
        assert_eq!(x.other_file(), Some("binds.lua"));
        assert!(
            x.excerpt.starts_with("binds.lua : hl.bind(\"SUPER + E\""),
            "{x:?}"
        );
        assert!(x.detail.contains("keys.files"), "{x:?}");
        // La correction commente la ligne, l'indentation et la note en plus.
        let fixes = vec![x.fix.clone().unwrap()];
        let (out, n) = commented(binds, "binds.lua", &fixes);
        assert_eq!(n, 1);
        assert!(out.contains("    -- hl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"thunar\")) -- hyprdesk : SUPER + E ouvre kinesis-scout (keys.files)\n"), "{out}");
        assert!(out.contains("\nhl.bind(\"SUPER + Return\""));
        // Relue : plus de doublon.
        let again: Vec<_> = crate::keymap::parse_source(&out)
            .into_iter()
            .map(|mut b| {
                b.file = "binds.lua".into();
                b
            })
            .collect();
        assert!(hyprdesk_doubles(&again, &owned, |_| Some(out.clone())).is_empty());
        // Ligne changée entre-temps, autre fichier : rien.
        assert_eq!(commented(&out, "binds.lua", &fixes).1, 0);
        assert_eq!(commented(binds, "hyprland.lua", &fixes).1, 0);
        // Raccourci coupé : rien à défendre.
        let mut k = crate::config::Keys::default();
        k.files.clear();
        k.terminal.clear();
        k.perfmon.clear();
        assert!(owned_keys(&k).is_empty());
    }

    #[test]
    fn doublon_corrige_sur_le_fichier() {
        let dir = std::env::temp_dir().join(format!("hyprcheck-gs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("hyprdesk.lua");
        std::fs::write(dir.join("hyprland.lua"), "require(\"binds\")\n").unwrap();
        let binds = "hl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"thunar\"))\n";
        std::fs::write(dir.join("binds.lua"), binds).unwrap();
        let source = crate::keymap::load_source(&dir.join("hyprland.lua"));
        let owned = owned_keys(&crate::config::Keys::default());
        let f = hyprdesk_doubles(&source, &owned, |f| {
            std::fs::read_to_string(dir.join(f)).ok()
        });
        assert_eq!(f.len(), 1, "{f:?}");
        let fixes: Vec<Fix> = f.into_iter().filter_map(|x| x.fix).collect();
        // Un chemin hors du dossier n'est jamais écrit.
        let outside = Fix::CommentIn {
            file: "../x.lua".into(),
            line: 0,
            text: String::new(),
            note: String::new(),
        };
        assert_eq!(comment_in(&dir, &[outside]).unwrap(), 0);
        assert_eq!(apply(&cfg, &fixes).unwrap(), 1);
        let out = std::fs::read_to_string(dir.join("binds.lua")).unwrap();
        assert!(out.starts_with("-- hl.bind(\"SUPER + E\""), "{out}");
        assert_eq!(
            std::fs::read_to_string(dir.join("hyprland.lua")).unwrap(),
            "require(\"binds\")\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn programme_d_une_commande() {
        assert_eq!(
            program_of("nm-applet --indicator").as_deref(),
            Some("nm-applet")
        );
        assert_eq!(
            program_of("sh -c 'sleep 5 && hyprpaper'").as_deref(),
            Some("sleep")
        );
        assert_eq!(
            program_of("env GDK_BACKEND=x11 slack").as_deref(),
            Some("slack")
        );
    }

    #[test]
    fn regles_de_workspace() {
        let src = "hl.workspace_rule({ workspace = \"1\", monitor = \"HDMI-A-2\", default = true })\n\
-- hl.workspace_rule({ workspace = \"2\", monitor = \"DP-1\" })\n\
hl.workspace_rule({ workspace = \"3\", monitor = \"eDP-1\" })\n";
        assert_eq!(workspace_rules(src).len(), 2);
        let s = Session {
            monitors: vec!["eDP-1".into()],
            workspaces: false,
            ..Default::default()
        };
        let f = analyse(src, Path::new("/"), &Vec::new(), &s, |_| true);
        assert_eq!(
            f.len(),
            1,
            "seul l'écran absent, hyprdesk ne place rien : {f:?}"
        );
        assert!(f[0].detail.contains("HDMI-A-2"));
        let s = Session {
            monitors: vec!["eDP-1".into()],
            workspaces: true,
            ..Default::default()
        };
        let f = analyse(src, Path::new("/"), &Vec::new(), &s, |_| true);
        assert_eq!(f.len(), 2, "et le conflit avec hyprdesk : {f:?}");
    }
}

#[cfg(test)]
mod contradiction_tests {
    use super::*;

    #[test]
    fn ecrans_regles_et_imports() {
        let src = "-- adopted by hyprdmc -> monitors.lua
-- hl.monitor({
--     output = \"DP-1\",
-- })
require(\"monitors\")
-- hl.workspace_rule({ workspace = \"1\", monitor = \"DP-1\" })
hl.on(\"hyprland.start\", function()
    hl.exec_cmd(\"sh -c 'systemctl --user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP; systemctl --user start hyprdesk.service'\")
    hl.exec_cmd(\"systemctl --user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP\")
end)
";
        let f = contradictions(src, true, true);
        let lines: Vec<usize> = f.iter().filter_map(|x| x.line).collect();
        assert_eq!(lines, vec![1, 2, 3, 4, 6, 9], "{f:#?}");
        assert!(f.iter().all(|x| x.safe));
        assert!(matches!(f.last().unwrap().fix, Some(Fix::Comment(8, _))));
        let nouvelle = "hl.exec_cmd(\"/usr/bin/hyprdesk start\")
hl.exec_cmd(\"systemctl --user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP\")
hl.exec_cmd(\"systemctl --user import-environment AUTRE\")
";
        let f = contradictions(nouvelle, true, true);
        assert_eq!(f.len(), 1, "{f:#?}");
        assert_eq!(f[0].line, Some(2));
    }
}
