//! Démarrage automatique XDG (MLG-15) : les entrées de `~/.config/autostart`
//! et de `/etc/xdg/autostart` (XDG_CONFIG_DIRS), lancées une fois par session.
//!
//! Réglage `autostart`, actif par défaut (MLG-422, règle « hyprdesk par
//! défaut pour les paramètres freedesktop ») ; un `autostart = false` écrit
//! reste. Le démon lance au démarrage les entrées retenues par la
//! spécification — l'entrée de l'utilisateur masque celle du système,
//! `Hidden`, `OnlyShowIn`/`NotShowIn` (d'après XDG_CURRENT_DESKTOP),
//! `X-GNOME-Autostart-enabled`, `TryExec` — sauf celles qu'un autre lanceur
//! tient déjà ([`Launchers`] : systemd qui lance lui-même le démarrage XDG,
//! un service que hyprdesk sert, une ligne de hyprland.lua, autostart.lua,
//! un composant de hyprdesk, un service systemd de l'utilisateur), dites
//! « sautées » avec leur raison dans Réglages et `hyprdesk doctor`, et
//! celles dont le programme tourne déjà. Un marqueur dans le dossier de
//! l'instance Hyprland évite de relancer à chaque redémarrage du démon.
//! Désactiver une entrée suit la spécification : `Hidden=true` dans la copie
//! de l'utilisateur (`~/.config/autostart/<id>.desktop`).

use std::path::{Path, PathBuf};

/// Pourquoi une entrée est lancée ou non.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Sera lancée.
    Run,
    /// Désactivée (`Hidden=true` ou `X-GNOME-Autostart-enabled=false`).
    Disabled,
    /// Réservée à d'autres bureaux (OnlyShowIn / NotShowIn).
    OtherDesktop,
    /// Programme absent (TryExec ou Exec).
    Missing,
    /// Le programme tourne déjà.
    Running,
    /// Un autre lanceur le démarre déjà (MLG-422).
    Skipped(Origin),
}

/// Ce qui lance déjà le programme d'une entrée (MLG-422).
#[derive(Debug, Clone, PartialEq)]
pub enum Origin {
    /// systemd lance lui-même les entrées XDG (`xdg-desktop-autostart.target`).
    SystemdAutostart,
    /// hyprdesk sert lui-même ce service (clé de traduction de la fonction,
    /// `crate::takeover::hyprdesk_serves`).
    Hyprdesk(&'static str),
    /// Ligne active de hyprland.lua (numéro, depuis 1).
    Hyprland(usize),
    /// `autostart.lua` de hyprdesk.
    Ours,
    /// Composant de session de hyprdesk (nom).
    Component(String),
    /// Service systemd de l'utilisateur (unité).
    Systemd(String),
}

/// Cible de systemd qui lance les entrées XDG (systemd-xdg-autostart-generator).
const AUTOSTART_TARGET: &str = "xdg-desktop-autostart.target";

/// Ce qui lance des programmes à l'ouverture de session, hors démarrage XDG.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Launchers {
    /// Lignes actives des blocs `hl.on("hyprland.start")` de hyprland.lua :
    /// (ligne depuis 0, commande).
    pub hyprland: Vec<(usize, String)>,
    /// Lignes actives de `autostart.lua`.
    pub ours: Vec<String>,
    /// Composants de session de hyprdesk : (nom, commande).
    pub components: Vec<(String, String)>,
    /// Services systemd de l'utilisateur actifs, en démarrage ou activés :
    /// (unité, lignes de commande).
    pub units: Vec<(String, String)>,
    /// `xdg-desktop-autostart.target` est active.
    pub systemd_autostart: bool,
}

impl Launchers {
    /// Qui lance déjà `program` (nom du programme, sans chemin).
    pub fn origin(&self, program: &str) -> Option<Origin> {
        if self.systemd_autostart {
            return Some(Origin::SystemdAutostart);
        }
        if let Some(f) = crate::takeover::hyprdesk_serves(program) {
            return Some(Origin::Hyprdesk(f));
        }
        let has = |cmd: &str| words(cmd).iter().any(|w| w == program);
        if let Some((l, _)) = self.hyprland.iter().find(|(_, c)| has(c)) {
            return Some(Origin::Hyprland(l + 1));
        }
        if self.ours.iter().any(|c| has(c)) {
            return Some(Origin::Ours);
        }
        if let Some((n, _)) = self.components.iter().find(|(_, c)| has(c)) {
            return Some(Origin::Component(n.clone()));
        }
        self.units
            .iter()
            .find(|(_, c)| has(c))
            .map(|(u, _)| Origin::Systemd(u.clone()))
    }

    /// Relevé de la session : hyprland.lua et autostart.lua à côté de
    /// `config_path`, les composants de hyprdesk, les services systemd.
    pub fn read(config_path: &Path, components: &[(String, String)]) -> Self {
        let (ours, theirs) = crate::session_start::read(config_path);
        let (units, systemd_autostart) = systemd_units();
        let mut components = components.to_vec();
        for (d, _) in crate::session::snapshot() {
            if !components.iter().any(|(n, _)| *n == d.name) {
                components.push((d.name, d.exec));
            }
        }
        Launchers {
            hyprland: theirs
                .into_iter()
                .filter(|i| i.enabled)
                .map(|i| (i.line, i.command))
                .collect(),
            ours: ours
                .into_iter()
                .filter(|i| i.enabled)
                .map(|i| i.command)
                .collect(),
            components,
            units,
            systemd_autostart,
        }
    }
}

/// Composants de session que hyprdesk lance d'après sa configuration
/// (`hd.component`, hypridle, cliphist) : (nom, commande).
pub fn components_of(cfg: &crate::config::Config) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = cfg
        .components
        .iter()
        .map(|c| (c.name.clone(), c.exec.clone()))
        .collect();
    let extra = [
        crate::idle::component(&cfg.general.idle),
        crate::clipboard::component(cfg.general.clipboard_history),
        crate::a11y::desktop::component(cfg.general.screen_reader),
        crate::assistant::component(),
    ];
    for d in extra.into_iter().flatten() {
        if !out.iter().any(|(n, _)| *n == d.name) {
            out.push((d.name, d.exec));
        }
    }
    out
}

/// Noms de programmes qu'une commande peut lancer : chaque mot, sans
/// chemin, hors options, affectations et variables. Large à dessein : une
/// commande `sh -c 'wl-paste --watch cliphist store'` lance cliphist.
pub fn words(cmd: &str) -> Vec<String> {
    cmd.split(|c: char| {
        c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '\'' | '"' | '`' | ',')
    })
    .filter(|w| !w.is_empty() && !w.starts_with('-') && !w.contains('=') && !w.contains('$'))
    .filter_map(|w| w.rsplit('/').next())
    .filter(|w| !w.is_empty())
    .map(String::from)
    .collect()
}

/// Mots d'une ligne de commande, guillemets simples et doubles compris.
fn shell_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut has = false;
    let mut quote: Option<char> = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match quote {
            None if c.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                has = true;
            }
            Some(q) if c == q => quote = None,
            None | Some('"') if c == '\\' => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                    has = true;
                }
            }
            _ => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Programme qu'une ligne Exec lance vraiment (sans chemin), au-delà des
/// enveloppes : `env A=1`, `nohup`, `setsid`, `exec`, `sh -c "…"`, un
/// script d'interpréteur (`python3 veille.py`), `flatpak run <id>`,
/// `uwsm app --`.
pub fn main_program(exec: &str) -> Option<String> {
    program_of(&shell_words(&crate::launch::strip_field_codes(exec)), 0)
}

fn program_of(toks: &[String], depth: u8) -> Option<String> {
    fn skip_options(toks: &[String], i: &mut usize) {
        while toks.get(*i).is_some_and(|t| t.starts_with('-')) {
            *i += 1;
        }
    }
    let base = |t: &str| t.rsplit('/').next().unwrap_or(t).to_string();
    let next_is = |i: usize, w: &str| toks.get(i + 1).is_some_and(|t| t == w);
    let mut i = 0;
    while let Some(t) = toks.get(i) {
        let b = base(t);
        match b.as_str() {
            "env" => {
                i += 1;
                while let Some(t) = toks
                    .get(i)
                    .filter(|t| t.starts_with('-') || t.contains('='))
                {
                    // `-u NOM`, `-C dossier` : l'option prend le mot suivant.
                    i += if matches!(t.as_str(), "-u" | "-C" | "--unset" | "--chdir") {
                        2
                    } else {
                        1
                    };
                }
            }
            "nohup" | "setsid" | "exec" => i += 1,
            "uwsm" if next_is(i, "app") => {
                i += 2;
                skip_options(toks, &mut i);
            }
            "uwsm-app" | "app2unit" => {
                i += 1;
                skip_options(toks, &mut i);
            }
            "flatpak" if next_is(i, "run") => {
                i += 2;
                skip_options(toks, &mut i);
                return toks.get(i).cloned();
            }
            "sh" | "bash" | "dash" | "zsh" | "fish" => {
                i += 1;
                while let Some(o) = toks.get(i).filter(|t| t.starts_with('-')) {
                    // `-c`, `-lc`, `-ec` : la commande suit.
                    if !o.starts_with("--") && o.ends_with('c') {
                        return (depth < 4)
                            .then(|| toks.get(i + 1))
                            .flatten()
                            .and_then(|s| program_of(&shell_words(s), depth + 1));
                    }
                    i += 1;
                }
            }
            s if s.starts_with("python")
                || matches!(s, "perl" | "ruby" | "node" | "lua" | "gjs") =>
            {
                i += 1;
                skip_options(toks, &mut i);
            }
            _ => return Some(b),
        }
    }
    None
}

/// Lecture de `systemctl --user show --property=Id,ActiveState,UnitFileState,ExecStart …` :
/// services actifs, en démarrage ou activés, avec leurs lignes de commande,
/// et si `xdg-desktop-autostart.target` est active.
pub fn parse_units(out: &str) -> (Vec<(String, String)>, bool) {
    let mut units = Vec::new();
    let mut target = false;
    for block in out.split("\n\n") {
        let (mut id, mut active, mut file, mut exec) = ("", "", "", "");
        for l in block.lines() {
            match l.split_once('=') {
                Some(("Id", v)) => id = v,
                Some(("ActiveState", v)) => active = v,
                Some(("UnitFileState", v)) => file = v,
                Some(("ExecStart", v)) => exec = v,
                _ => {}
            }
        }
        let live = matches!(active, "active" | "activating" | "reloading");
        if id == AUTOSTART_TARGET {
            target |= live;
            continue;
        }
        // Un service nommé deux fois (chargé et activé) ne compte qu'une fois.
        if id.is_empty() || !(live || file == "enabled") || units.iter().any(|(u, _)| u == id) {
            continue;
        }
        let argv: Vec<&str> = exec
            .split("argv[]=")
            .skip(1)
            .map(|s| s.split(" ;").next().unwrap_or("").trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !argv.is_empty() {
            units.push((id.to_string(), argv.join(" ; ")));
        }
    }
    (units, target)
}

/// Services activés d'après `systemctl --user list-unit-files --state=enabled
/// --no-legend --plain` : un service activé arrêté (oneshot déjà passé,
/// `xdg-user-dirs.service`) n'est plus chargé, donc absent de `show '*.service'`.
/// Les gabarits (`x@.service`) sont laissés.
pub fn enabled_units(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|u| u.ends_with(".service") && !u.contains("@."))
        .map(String::from)
        .collect()
}

/// Services systemd de l'utilisateur ([`parse_units`]) ; rien si
/// l'hôte n'a pas de services d'utilisateur.
fn systemd_units() -> (Vec<(String, String)>, bool) {
    let Some(services) = hyprdesk_hote::hote().service_utilisateur() else {
        return Default::default();
    };
    let run = |args: &[&str]| {
        services
            .appel(args)
            .préparer()
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let enabled = enabled_units(&run(&[
        "list-unit-files",
        "--type=service",
        "--state=enabled",
        "--no-legend",
        "--plain",
    ]));
    let mut args = vec![
        "show",
        "--property=Id,ActiveState,UnitFileState,ExecStart",
        "*.service",
        AUTOSTART_TARGET,
    ];
    args.extend(enabled.iter().map(String::as_str));
    parse_units(&run(&args))
}

/// Sort d'une entrée : une entrée retenue par la spécification (`Run`) est
/// sautée si un autre lanceur tient son programme, « déjà en cours » s'il
/// tourne.
pub fn decide(
    status: Status,
    program: Option<&str>,
    launchers: &Launchers,
    running: impl Fn(&str) -> bool,
) -> Status {
    let Some(p) = program.filter(|_| status == Status::Run) else {
        return status;
    };
    if let Some(o) = launchers.origin(p) {
        Status::Skipped(o)
    } else if running(p) {
        Status::Running
    } else {
        Status::Run
    }
}

/// Pourquoi une entrée est sautée, dans la langue de l'interface.
pub fn reason(o: &Origin) -> String {
    use crate::i18n::tr;
    match o {
        Origin::SystemdAutostart => {
            tr("systemd lance déjà le démarrage XDG (xdg-desktop-autostart.target)").to_string()
        }
        Origin::Hyprdesk(f) => {
            crate::tr!("hyprdesk sert déjà ce service : {f}", f = tr(f)).to_string()
        }
        Origin::Hyprland(l) => crate::tr!("lancée par hyprland.lua, ligne {l}", l = l).to_string(),
        Origin::Ours => tr("lancée par hyprdesk (autostart.lua)").to_string(),
        Origin::Component(n) => {
            crate::tr!("lancée par hyprdesk (composant {n})", n = n).to_string()
        }
        Origin::Systemd(u) => crate::tr!("lancée par systemd ({u})", u = u).to_string(),
    }
}

/// État d'une entrée pour Réglages et doctor ; `on` : réglage actif (sinon,
/// ce qu'il ferait).
pub fn state_label(s: &Status, on: bool) -> String {
    use crate::i18n::tr;
    match s {
        Status::Run if on => tr("lancée au démarrage").to_string(),
        Status::Run => tr("serait lancée").to_string(),
        Status::Running => tr("déjà en cours").to_string(),
        Status::Disabled => tr("désactivée").to_string(),
        Status::OtherDesktop => tr("réservée à un autre bureau").to_string(),
        Status::Missing => tr("programme absent").to_string(),
        Status::Skipped(o) => crate::tr!("sautée : {why}", why = reason(o)).to_string(),
    }
}

/// Section « Démarrage automatique XDG » de `hyprdesk doctor` : ce qui est
/// lancé, ce qui est sauté et pourquoi ; coupé, ce qu'il ferait.
pub fn rapport(on: bool, entries: &[Entry]) -> String {
    use crate::i18n::tr;
    let mut s = tr("Démarrage automatique XDG").to_string();
    if !on {
        s += &format!(
            "\n  · {}",
            tr(
                "coupé (choix explicite) ; activé, il ferait ceci — hyprdesk config unset autostart pour le défaut"
            )
        );
    }
    let mut aside = 0;
    for e in entries {
        let mark = match &e.status {
            Status::Run if on => "✓",
            Status::Run | Status::Running | Status::Skipped(_) => "·",
            _ => {
                aside += 1;
                continue;
            }
        };
        s += &format!("\n  {mark} {} — {}", e.name, state_label(&e.status, on));
    }
    if aside > 0 {
        s += &format!(
            "\n  · {}",
            crate::tr!(
                "{n} autre(s) écartée(s) par la spécification (désactivée, autre bureau, programme absent)",
                n = aside
            )
        );
    }
    if entries.is_empty() {
        s += &format!("\n  · {}", tr("aucune entrée"));
    }
    s
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Nom du fichier sans `.desktop`.
    pub id: String,
    pub name: String,
    /// Ligne Exec, codes de champ retirés.
    pub exec: String,
    pub terminal: bool,
    pub path: PathBuf,
    /// Fichier du dossier de l'utilisateur.
    pub user: bool,
    pub status: Status,
}

/// Clés propres au démarrage automatique, lues dans `[Desktop Entry]`.
#[derive(Debug, Default, PartialEq)]
struct Keys {
    hidden: bool,
    gnome_enabled: bool,
    only: Vec<String>,
    not: Vec<String>,
}

fn keys(src: &str) -> Keys {
    let mut k = Keys {
        gnome_enabled: true,
        ..Default::default()
    };
    let mut in_section = false;
    let list = |v: &str| -> Vec<String> {
        v.split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    };
    for line in src.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, v)) = line.split_once('=').filter(|_| in_section) else {
            continue;
        };
        match key.trim() {
            "Hidden" => k.hidden = v.trim() == "true",
            "X-GNOME-Autostart-enabled" => k.gnome_enabled = v.trim() != "false",
            "OnlyShowIn" => k.only = list(v),
            "NotShowIn" => k.not = list(v),
            _ => {}
        }
    }
    k
}

/// Bureaux en cours (XDG_CURRENT_DESKTOP, séparés par « : »).
pub fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// L'entrée vaut-elle pour ces bureaux ? Le même test filtre les
/// applications du lanceur et du dock (MLG-381).
pub fn shown_in(only: &[String], not: &[String], desktops: &[String]) -> bool {
    let has = |l: &[String]| {
        l.iter()
            .any(|d| desktops.iter().any(|c| c.eq_ignore_ascii_case(d)))
    };
    (only.is_empty() || has(only)) && !has(not)
}

/// Dossiers d'autostart, du plus prioritaire (utilisateur) au moins prioritaire.
fn dirs() -> Vec<(PathBuf, bool)> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let user = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let mut out = vec![(user.join("autostart"), true)];
    let sys = std::env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
    out.extend(
        sys.split(':')
            .filter(|s| !s.is_empty())
            .map(|d| (Path::new(d).join("autostart"), false)),
    );
    out
}

/// Classe une entrée (sans regarder les processus en cours).
fn classify(src: &str, desktops: &[String]) -> Option<(crate::launch::DesktopEntry, Status)> {
    let lang = std::env::var("LANG").unwrap_or_default();
    let e = crate::launch::parse_desktop_entry(src, &lang)?;
    let k = keys(src);
    let status = if k.hidden || !k.gnome_enabled {
        Status::Disabled
    } else if !shown_in(&k.only, &k.not, desktops) {
        Status::OtherDesktop
    } else if !e.available() {
        Status::Missing
    } else {
        Status::Run
    };
    Some((e, status))
}

/// Programme en cours d'exécution (même nom de commande) chez l'utilisateur ?
fn running(program: &str) -> bool {
    running_in(&crate::procfs::mine(), program)
}

/// `program` parmi `procs` — ceux de l'utilisateur : lancé par un autre
/// compte, il reste à lancer dans cette session (MLG-379).
fn running_in(procs: &[crate::procfs::Proc], program: &str) -> bool {
    let base = program.rsplit('/').next().unwrap_or(program);
    // /proc/<pid>/comm est tronqué à 15 caractères.
    let short: String = base.chars().take(15).collect();
    procs.iter().any(|p| {
        if p.comm() == short {
            return true;
        }
        // Scripts (python, sh…) : le script est le premier argument.
        p.cmdline().is_some_and(|c| {
            c.split(|b| *b == 0)
                .take(2)
                .any(|a| String::from_utf8_lossy(a).rsplit('/').next() == Some(base))
        })
    })
}

/// Entrées d'autostart, l'utilisateur masquant le système, triées par nom ;
/// les doublons d'après la configuration par défaut et les composants en
/// route dans ce processus.
pub fn entries() -> Vec<Entry> {
    entries_with(&Launchers::read(&crate::config::default_path(), &[]))
}

/// [`entries`] jugées contre `launchers`.
pub fn entries_with(launchers: &Launchers) -> Vec<Entry> {
    let desktops = current_desktops();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (dir, user) in dirs() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
            .collect();
        files.sort();
        for path in files {
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(String::from) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Some((e, status)) = classify(&src, &desktops) else {
                continue;
            };
            let program = main_program(&e.exec);
            let status = decide(status, program.as_deref(), launchers, running);
            out.push(Entry {
                name: if e.name.is_empty() {
                    id.clone()
                } else {
                    e.name.clone()
                },
                id,
                exec: crate::launch::strip_field_codes(&e.exec),
                terminal: e.terminal,
                path,
                user,
                status,
            });
        }
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// `entries`, relevé récent (l'écran Réglages se redessine souvent).
pub fn entries_cached() -> Vec<Entry> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, Vec<Entry>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match &*c {
        Some((at, v)) if at.elapsed() < Duration::from_secs(3) => v.clone(),
        _ => {
            let v = entries();
            *c = Some((Instant::now(), v.clone()));
            v
        }
    }
}

/// Marqueur « déjà lancé dans cette session Hyprland ».
fn marker() -> PathBuf {
    hyprpanel_core::ipc::instance_dir()
        .or_else(|_| hyprpanel_core::ipc::runtime_dir())
        .unwrap_or_else(|_| crate::policy::private_runtime_or_unusable())
        .join("hyprdesk-autostart.done")
}

/// Lance les entrées retenues, une fois par session ; noms lancés. Les
/// doublons se jugent sur hyprland.lua et autostart.lua à côté de
/// `config_path`, les `components` de hyprdesk et les services systemd ;
/// chaque entrée sautée est dite au journal avec sa raison.
pub fn launch_all(
    terminal: &str,
    config_path: &Path,
    components: &[(String, String)],
) -> Vec<String> {
    let m = marker();
    if m.exists() {
        return Vec::new();
    }
    let _ = std::fs::write(&m, "");
    let mut launched = Vec::new();
    let all = entries_with(&Launchers::read(config_path, components));
    for e in &all {
        if let Status::Skipped(o) = &e.status {
            tracing::info!(
                "{}",
                crate::tr!(
                    "démarrage automatique : « {n} » sautée, {why}",
                    n = e.name.clone(),
                    why = reason(o)
                )
            );
        }
    }
    for e in all.into_iter().filter(|e| e.status == Status::Run) {
        let cmd = if e.terminal {
            crate::launch::in_terminal(terminal, &e.exec)
        } else {
            e.exec.clone()
        };
        // `cmd &` : le shell rend la main aussitôt, l'application ne reste
        // pas enfant du démon (elle survit à son redémarrage).
        let ok = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("{cmd} >/dev/null 2>&1 &"))
            .stdin(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            launched.push(e.name);
        }
    }
    launched
}

/// Contenu du fichier avec `Hidden` posé (dans `[Desktop Entry]`).
pub fn with_hidden(src: &str, hidden: bool) -> String {
    let mut out = Vec::new();
    let mut in_section = false;
    let mut done = false;
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_section && !done {
                out.push(format!("Hidden={hidden}"));
                done = true;
            }
            in_section = t == "[Desktop Entry]";
        } else if in_section && t.split_once('=').is_some_and(|(k, _)| k.trim() == "Hidden") {
            if !done {
                out.push(format!("Hidden={hidden}"));
                done = true;
            }
            continue;
        }
        out.push(line.to_string());
    }
    if in_section && !done {
        out.push(format!("Hidden={hidden}"));
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// Active ou désactive une entrée : copie de l'utilisateur avec `Hidden`.
pub fn set_enabled(e: &Entry, enabled: bool) -> std::io::Result<()> {
    let src = std::fs::read_to_string(&e.path)?;
    let user_dir = dirs().remove(0).0;
    std::fs::create_dir_all(&user_dir)?;
    std::fs::write(
        user_dir.join(format!("{}.desktop", e.id)),
        with_hidden(&src, !enabled),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programme_d_un_autre_compte_pas_en_cours() {
        use crate::procfs::{fake::FakeProc, of_user_in};
        let f = FakeProc::new("autostart");
        f.add(40, 1001, &["/usr/bin/nm-applet"])
            .add(41, 1000, &["python3", "/home/j/bin/veille.py"])
            .add(42, 1000, &["/usr/bin/a-very-long-program-name"]);
        let a = of_user_in(f.path(), 1000);
        assert!(!running_in(&a, "/usr/bin/nm-applet"));
        assert!(running_in(&of_user_in(f.path(), 1001), "nm-applet"));
        assert!(running_in(&a, "veille.py"));
        assert!(running_in(&a, "a-very-long-program-name"));
    }

    fn d(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn bureaux() {
        let here = d(&["Hyprland"]);
        assert!(shown_in(&[], &[], &here));
        assert!(!shown_in(&d(&["KDE", "GNOME"]), &[], &here));
        assert!(shown_in(&d(&["KDE", "Hyprland"]), &[], &here));
        assert!(!shown_in(&[], &d(&["hyprland"]), &here));
        assert!(shown_in(&[], &d(&["GNOME"]), &here));
    }

    #[test]
    fn cles_lues() {
        let k = keys(
            "[Desktop Entry]\nName=A\nHidden=true\nOnlyShowIn=KDE;XFCE;\nX-GNOME-Autostart-enabled=false\n[Desktop Action x]\nHidden=false\n",
        );
        assert!(k.hidden);
        assert!(!k.gnome_enabled);
        assert_eq!(k.only, d(&["KDE", "XFCE"]));
        assert!(keys("[Desktop Entry]\nName=A\n").gnome_enabled);
    }

    #[test]
    fn classement() {
        let here = d(&["Hyprland"]);
        let st = |src: &str| classify(src, &here).map(|(_, s)| s);
        assert_eq!(
            st("[Desktop Entry]\nName=Sh\nExec=sh -c true\n"),
            Some(Status::Run)
        );
        assert_eq!(
            st("[Desktop Entry]\nName=Sh\nExec=sh\nHidden=true\n"),
            Some(Status::Disabled)
        );
        assert_eq!(
            st("[Desktop Entry]\nName=Sh\nExec=sh\nOnlyShowIn=KDE;\n"),
            Some(Status::OtherDesktop)
        );
        assert_eq!(
            st("[Desktop Entry]\nName=X\nExec=programme-absent-hyprdesk\n"),
            Some(Status::Missing)
        );
        assert_eq!(st("[Desktop Entry]\nName=Vide\n"), None);
    }

    /// Relevé de la machine (lecture seule) : `cargo test releve -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn releve() {
        for e in entries() {
            println!("{:?}\t{}\t{}", e.status, e.id, e.exec);
        }
    }

    #[test]
    fn programme_d_une_entree() {
        let p = |e: &str| main_program(e);
        assert_eq!(p("nm-applet").as_deref(), Some("nm-applet"));
        assert_eq!(
            p("/usr/bin/nm-applet --indicator %u").as_deref(),
            Some("nm-applet")
        );
        assert_eq!(
            p("env GDK_BACKEND=x11 -u X blueman-applet").as_deref(),
            Some("blueman-applet")
        );
        assert_eq!(
            p("sh -c \"exec copyq --start-server\"").as_deref(),
            Some("copyq")
        );
        assert_eq!(
            p("bash -lc 'sleep 3 && nm-applet'").as_deref(),
            Some("sleep")
        );
        assert_eq!(
            p("python3 -u /home/j/bin/veille.py --x").as_deref(),
            Some("veille.py")
        );
        assert_eq!(
            p("sh /home/j/bin/demarre.sh").as_deref(),
            Some("demarre.sh")
        );
        assert_eq!(
            p("flatpak run --branch=stable com.example.App --minimized").as_deref(),
            Some("com.example.App")
        );
        assert_eq!(
            p("uwsm app -- blueman-applet").as_deref(),
            Some("blueman-applet")
        );
        assert_eq!(
            p("nohup setsid wl-clip-persist --clipboard regular").as_deref(),
            Some("wl-clip-persist")
        );
        assert_eq!(p("env"), None);
        assert_eq!(p("sh -c"), None);
    }

    #[test]
    fn mots_d_une_commande() {
        let w = words("sh -c 'wl-paste --type text --watch cliphist store'");
        assert!(
            w.contains(&"cliphist".to_string()) && w.contains(&"wl-paste".to_string()),
            "{w:?}"
        );
        assert!(!w.iter().any(|x| x.starts_with('-')), "{w:?}");
        let w = words("env A=1 /usr/bin/nm-applet --indicator; $HOME/x");
        assert_eq!(w, vec!["env".to_string(), "nm-applet".to_string()]);
        assert!(
            words("/usr/lib/at-spi-bus-launcher ; /bin/true")
                .contains(&"at-spi-bus-launcher".to_string())
        );
    }

    const SHOW: &str = "Id=xdg-desktop-autostart.target\nActiveState=inactive\nUnitFileState=static\n\n\
Id=at-spi-dbus-bus.service\nActiveState=active\nUnitFileState=static\nExecStart={ path=/usr/lib/at-spi-bus-launcher ; argv[]=/usr/lib/at-spi-bus-launcher ; ignore_errors=no ; start_time=[n/a] ; pid=0 ; code=(null) ; status=0/0 }\n\n\
Id=xdg-user-dirs.service\nActiveState=inactive\nUnitFileState=enabled\nExecStart={ path=/usr/bin/xdg-user-dirs-update ; argv[]=/usr/bin/xdg-user-dirs-update ; ignore_errors=no }\n\n\
Id=blueman-applet.service\nActiveState=inactive\nUnitFileState=static\nExecStart={ path=/usr/bin/blueman-applet ; argv[]=/usr/bin/blueman-applet ; ignore_errors=no }\n\n\
Id=deux.service\nActiveState=activating\nUnitFileState=disabled\nExecStart={ path=/bin/sh ; argv[]=/bin/sh -c exec nm-applet ; ignore_errors=no } ; { path=/usr/bin/b ; argv[]=/usr/bin/b --x ; ignore_errors=no }\n\n\
Id=sans-exec.service\nActiveState=active\nUnitFileState=static\n";

    #[test]
    fn services_systemd_lus() {
        let (units, target) = parse_units(SHOW);
        assert!(!target);
        let ids: Vec<&str> = units.iter().map(|(u, _)| u.as_str()).collect();
        // actif, activé (même arrêté), en démarrage ; pas un statique arrêté
        assert_eq!(
            ids,
            vec![
                "at-spi-dbus-bus.service",
                "xdg-user-dirs.service",
                "deux.service"
            ]
        );
        assert_eq!(units[2].1, "/bin/sh -c exec nm-applet ; /usr/bin/b --x");
        let actif = SHOW.replacen("ActiveState=inactive", "ActiveState=active", 1);
        assert!(parse_units(&actif).1, "xdg-desktop-autostart.target active");
        assert_eq!(parse_units(""), (Vec::new(), false));
        let deux = format!(
            "{SHOW}\n\nId=xdg-user-dirs.service\nActiveState=inactive\nUnitFileState=enabled\nExecStart={{ path=/x ; argv[]=/x ; }}\n"
        );
        assert_eq!(parse_units(&deux).0.len(), 3, "nommé deux fois");
        assert_eq!(
            enabled_units(
                "hyprdesk.service                        enabled enabled\nxdg-user-dirs.service enabled enabled\ngetty@.service enabled enabled\nx.socket enabled enabled\n"
            ),
            vec![
                "hyprdesk.service".to_string(),
                "xdg-user-dirs.service".to_string()
            ]
        );
    }

    fn lanceurs() -> Launchers {
        Launchers {
            hyprland: vec![
                (51, "sh -c 'systemctl --user start hyprdesk.service'".into()),
                (56, "nm-applet --indicator".into()),
            ],
            ours: vec!["blueman-applet".into()],
            components: vec![("clipboard".into(), "wl-paste --watch cliphist store".into())],
            units: parse_units(SHOW).0,
            systemd_autostart: false,
        }
    }

    #[test]
    fn doublons_et_leur_raison() {
        let l = lanceurs();
        assert_eq!(l.origin("nm-applet"), Some(Origin::Hyprland(57)));
        assert_eq!(l.origin("blueman-applet"), Some(Origin::Ours));
        assert_eq!(
            l.origin("cliphist"),
            Some(Origin::Component("clipboard".into()))
        );
        assert_eq!(
            l.origin("xdg-user-dirs-update"),
            Some(Origin::Systemd("xdg-user-dirs.service".into()))
        );
        assert_eq!(l.origin("mako"), Some(Origin::Hyprdesk("Notifications")));
        assert_eq!(l.origin("copyq"), None);
        // systemd lance lui-même le démarrage XDG : tout est sauté
        let s = Launchers {
            systemd_autostart: true,
            ..Launchers::default()
        };
        assert_eq!(s.origin("copyq"), Some(Origin::SystemdAutostart));
        assert!(Launchers::default().origin("copyq").is_none());
    }

    #[test]
    fn decision_d_une_entree() {
        let l = lanceurs();
        let off = |_: &str| false;
        assert_eq!(decide(Status::Run, Some("copyq"), &l, off), Status::Run);
        assert_eq!(
            decide(Status::Run, Some("nm-applet"), &l, |_| true),
            Status::Skipped(Origin::Hyprland(57)),
            "le lanceur se dit avant « déjà en cours »"
        );
        assert_eq!(
            decide(Status::Run, Some("copyq"), &l, |p| p == "copyq"),
            Status::Running
        );
        // la spécification d'abord : une entrée désactivée le reste
        assert_eq!(
            decide(Status::Disabled, Some("nm-applet"), &l, off),
            Status::Disabled
        );
        assert_eq!(
            decide(Status::OtherDesktop, Some("mako"), &l, off),
            Status::OtherDesktop
        );
        assert_eq!(decide(Status::Run, None, &l, off), Status::Run);
    }

    fn entree(name: &str, status: Status) -> Entry {
        Entry {
            id: name.to_lowercase(),
            name: name.into(),
            exec: name.to_lowercase(),
            terminal: false,
            path: PathBuf::from(format!("/etc/xdg/autostart/{name}.desktop")),
            user: false,
            status,
        }
    }

    #[test]
    fn section_du_doctor() {
        let list = [
            entree("CopyQ", Status::Run),
            entree(
                "NetworkManager Applet",
                Status::Skipped(Origin::Hyprland(57)),
            ),
            entree(
                "User folders update",
                Status::Skipped(Origin::Systemd("xdg-user-dirs.service".into())),
            ),
            entree("Plasma", Status::OtherDesktop),
            entree("Morghulis", Status::Missing),
        ];
        let r = rapport(true, &list);
        let l: Vec<&str> = r.lines().collect();
        assert_eq!(l.len(), 5, "{r}");
        assert!(l[1].starts_with("  ✓ CopyQ — "), "{r}");
        assert!(
            l[2].starts_with("  · NetworkManager Applet — ")
                && l[2].contains("hyprland.lua")
                && l[2].contains("57"),
            "{r}"
        );
        assert!(l[3].contains("xdg-user-dirs.service"), "{r}");
        assert!(l[4].starts_with("  · 2 "), "{r}");
        // coupé : ce qu'il ferait, sans ✓
        let r = rapport(false, &list);
        let l: Vec<&str> = r.lines().collect();
        assert_eq!(l.len(), 6, "{r}");
        assert!(l[1].contains("autostart"), "{r}");
        assert!(l[2].starts_with("  · CopyQ — "), "{r}");
        assert!(!r.contains('✓'), "{r}");
        assert_eq!(rapport(true, &[]).lines().count(), 2);
    }

    #[test]
    fn actif_par_defaut_choix_explicite_garde() {
        assert!(crate::config::Config::default().general.autostart);
        let d = std::env::temp_dir().join(format!("hd-autostart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let config = d.join("hyprdesk.lua");
        // sans clé (installation neuve ou existante sans choix) : actif
        let mut cfg = crate::config::Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        cfg.general.tour_seen = true;
        crate::settings::Settings::from_config(&cfg)
            .save_versioned(&config, crate::storage::revision())
            .unwrap();
        assert!(
            crate::config::lua::load_settings_only(&config)
                .unwrap()
                .general
                .autostart
        );
        // `autostart = false` écrit : gardé
        cfg.keys_settings.insert("autostart".into());
        cfg.general.autostart = false;
        crate::settings::Settings::from_config(&cfg)
            .save_versioned(&config, crate::storage::revision())
            .unwrap();
        let written = std::fs::read_to_string(crate::config::lua::settings_path(&config)).unwrap();
        assert!(written.contains("autostart = false"), "{written}");
        assert!(
            !crate::config::lua::load_settings_only(&config)
                .unwrap()
                .general
                .autostart
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hidden_pose_et_retire() {
        let src = "[Desktop Entry]\nName=A\nExec=a\n[Desktop Action b]\nName=B\n";
        let off = with_hidden(src, true);
        assert_eq!(
            off,
            "[Desktop Entry]\nName=A\nExec=a\nHidden=true\n[Desktop Action b]\nName=B\n"
        );
        let on = with_hidden(&off, false);
        assert!(on.contains("Hidden=false") && !on.contains("Hidden=true"));
        assert_eq!(on.matches("Hidden=").count(), 1);
        assert_eq!(
            with_hidden("[Desktop Entry]\nName=A", true),
            "[Desktop Entry]\nName=A\nHidden=true\n"
        );
    }
}
