//! Mise à l'échelle fractionnaire homogène (MLG-372) : à une échelle de
//! 1,25 ou 1,6, plus d'application floue ni à la mauvaise taille, et le
//! même curseur partout. Réglage `app_scaling` (Réglages → Écrans) :
//! `auto` (défaut) ou `system` (rien de posé).
//!
//! Avec `auto`, dès qu'un écran n'est pas à l'échelle 1 :
//!
//! - **XWayland** : `xwayland.force_zero_scaling = true` dans `system.lua`
//!   (une valeur réglée à la main dans Réglages → Configuration de Hyprland
//!   passe après et l'emporte) : Hyprland n'étire plus les fenêtres X11,
//!   qui se dessinent nettes à la taille que leur boîte à outils choisit ;
//! - **facteurs des boîtes à outils X11** : `Xft.dpi` (96 × la plus grande
//!   échelle) dans les ressources X (`xrdb`, serveur X de XWayland seul :
//!   Qt, Chromium, Xft le lisent), et `GDK_SCALE` (entier) dans `env.lua`,
//!   que GTK ne lit que sous X11 (Java aussi) ;
//! - **curseur** : `Xcursor.size` multiplié par l'échelle (le curseur X11
//!   n'est plus agrandi par Hyprland), `Xcursor.theme`.
//!
//! Toujours avec `auto` :
//!
//! - **Electron et Chromium** en Wayland natif :
//!   `ELECTRON_OZONE_PLATFORM_HINT=auto` dans `env.lua` (Electron 28 et
//!   suivants ; Chromium l'est par défaut depuis la version 140) ;
//! - **curseur** de même taille sur toutes les surfaces : gsettings
//!   `cursor-size` et `cursor-theme` (GTK sous Wayland les lit, pas
//!   `XCURSOR_SIZE`) alignés sur `XCURSOR_SIZE` d'`env.lua` ; valeurs
//!   d'avant gardées une fois, remises par « Laisser chaque application ».
//!
//! [`report`] relève les fenêtres XWayland ouvertes et ce qui les rend
//! floues ; `doctor` ([`rapport`]) et Réglages → Écrans ([`screen_line`])
//! le disent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::tiling::OptValue;

/// Clé de configuration (`app_scaling`).
pub const KEY: &str = "app_scaling";
/// Marque de l'état : le défaut a été tranché pour cette installation (MLG-410).
const DECIDED: &str = "echelle.decidee";
/// Option de Hyprland posée quand un écran est mis à l'échelle.
pub const ZERO_SCALING: &str = "xwayland.force_zero_scaling";
/// Ressources X tenues par hyprdesk.
pub const X_KEYS: [&str; 3] = ["Xft.dpi", "Xcursor.size", "Xcursor.theme"];
/// Clés gsettings du curseur (`org.gnome.desktop.interface`).
pub const GSETTINGS_KEYS: [&str; 2] = ["cursor-size", "cursor-theme"];

/// Choix de l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Homogène : posé par hyprdesk selon les écrans.
    Auto,
    /// Rien de posé : chaque application garde son comportement.
    System,
}

impl Setting {
    /// Valeur enregistrée (vide : défaut).
    pub fn value(self) -> &'static str {
        match self {
            Setting::Auto => "",
            Setting::System => "system",
        }
    }

    pub fn parse(v: &str) -> Option<Setting> {
        match v.trim() {
            "" | "auto" => Some(Setting::Auto),
            "system" | "none" | "off" => Some(Setting::System),
            _ => None,
        }
    }
}

/// Réglage à écrire à la première rencontre de cette version : une
/// installation existante sans valeur garde son comportement (`system`) ;
/// une première installation prend le défaut. Règle de MLG-410 pour tout
/// défaut nouveau qui touche la configuration d'autres applications
/// (`crate::new_default`).
pub fn first_meeting(has_key: bool, existing_install: bool) -> Option<Setting> {
    crate::new_default::keeps_behaviour(has_key, existing_install).then_some(Setting::System)
}

/// Une seule fois (marque dans l'état de hyprdesk) : `app_scaling = "system"`
/// écrit dans settings.lua d'une installation existante qui n'en a pas ;
/// `cfg` le reçoit aussi. Rend le réglage écrit.
pub fn settle(
    config_path: &Path,
    roots: &Roots,
    cfg: &mut crate::config::Config,
) -> Result<Option<Setting>, String> {
    let wrote = crate::new_default::settle(config_path, &roots.state, DECIDED, cfg, KEY, |c| {
        c.general.app_scaling = Setting::System.value().to_string()
    })?;
    Ok(wrote.then_some(Setting::System))
}

/// Réglage lu (inconnu : défaut).
pub fn setting(v: &str) -> Setting {
    Setting::parse(v).unwrap_or(Setting::Auto)
}

/// Écran vu par Hyprland.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    pub scale: f64,
}

/// Échelle autre que 1 (à 1 % près).
pub fn scaled(scale: f64) -> bool {
    (scale - 1.0).abs() > 0.01
}

/// `hyprctl monitors -j`.
pub fn parse_monitors(json: &str) -> Vec<Monitor> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .filter(|m| !m["disabled"].as_bool().unwrap_or(false))
        .map(|m| Monitor {
            id: m["id"].as_i64().unwrap_or(-1),
            name: m["name"].as_str().unwrap_or_default().to_string(),
            scale: m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0),
        })
        .collect()
}

fn hyprctl(args: &[&str]) -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let o = crate::compositeur::hyprctl::commande()
        .args(args)
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Écrans de la session (aucun hors de Hyprland, et dans les tests).
pub fn monitors() -> Vec<Monitor> {
    hyprctl(&["monitors", "-j"])
        .map(|j| parse_monitors(&j))
        .unwrap_or_default()
}

/// Ce que hyprdesk pose pour ces écrans.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Un écran au moins est mis à l'échelle : XWayland sans étirement.
    pub zero_scaling: bool,
    pub max_scale: f64,
    /// `Xft.dpi` des clients X11.
    pub xft_dpi: u32,
    /// `GDK_SCALE` (entier, GTK sous X11).
    pub gdk_scale: u32,
    /// Taille du curseur (`XCURSOR_SIZE`).
    pub cursor: u32,
    /// Taille du curseur X11 (multipliée par l'échelle sans étirement).
    pub cursor_x11: u32,
    pub cursor_theme: Option<String>,
}

/// Plan pour ces écrans ; `None` : rien de posé.
pub fn plan(s: Setting, monitors: &[Monitor], cursor: u32, theme: Option<&str>) -> Option<Plan> {
    if s == Setting::System {
        return None;
    }
    let max_scale = monitors
        .iter()
        .map(|m| m.scale)
        .fold(1.0_f64, f64::max)
        .clamp(1.0, 4.0);
    let zero_scaling = monitors.iter().any(|m| scaled(m.scale));
    let cursor = cursor.clamp(8, 256);
    Some(Plan {
        zero_scaling,
        max_scale,
        xft_dpi: (96.0 * max_scale).round() as u32,
        gdk_scale: (max_scale.round() as u32).max(1),
        cursor,
        cursor_x11: if zero_scaling {
            (f64::from(cursor) * max_scale).round() as u32
        } else {
            cursor
        },
        cursor_theme: theme
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from),
    })
}

/// Taille et thème du curseur d'`env.lua` (puis de l'environnement).
pub fn cursor_of(env: &[(String, String)]) -> (u32, Option<String>) {
    let get = |k: &str| {
        env.iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .or_else(|| {
                if cfg!(test) {
                    None
                } else {
                    std::env::var(k).ok()
                }
            })
    };
    (
        get("XCURSOR_SIZE")
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(24),
        get("XCURSOR_THEME")
            .filter(|t| !t.trim().is_empty())
            // ni env.lua ni environnement (le démon) : le thème de GTK
            .or_else(gsettings_theme),
    )
}

/// Thème de curseur de GTK (gsettings), hors des tests.
fn gsettings_theme() -> Option<String> {
    if cfg!(test) || !crate::apptheme::in_path("gsettings") {
        return None;
    }
    crate::textrender::gsettings_get("cursor-theme")
        .map(|t| t.trim().trim_matches('\'').to_string())
        .filter(|t| !t.is_empty())
}

/// Plan d'une configuration, pour les écrans de la session.
pub fn plan_of(cfg: &crate::config::Config) -> Option<Plan> {
    let (size, theme) = cursor_of(&cfg.general.hypr.env);
    plan(
        setting(&cfg.general.app_scaling),
        &monitors(),
        size,
        theme.as_deref(),
    )
}

/// Variables d'`env.lua` ; une variable déjà réglée à la main
/// (Réglages → Configuration → Environnement) est laissée à l'utilisateur.
pub fn env_vars(plan: Option<&Plan>, user: &[(String, String)]) -> Vec<(&'static str, String)> {
    let Some(p) = plan else {
        return Vec::new();
    };
    let mut out = vec![("ELECTRON_OZONE_PLATFORM_HINT", "auto".to_string())];
    if p.zero_scaling && p.gdk_scale > 1 {
        out.push(("GDK_SCALE", p.gdk_scale.to_string()));
    }
    out.retain(|(k, _)| !user.iter().any(|(n, _)| n == k));
    out
}

/// Options de `system.lua` (avant celles de l'utilisateur, qui gagnent).
pub fn system_options(
    plan: Option<&Plan>,
    user: &BTreeMap<String, OptValue>,
) -> BTreeMap<String, OptValue> {
    let mut out = BTreeMap::new();
    if plan.is_some_and(|p| p.zero_scaling) && !user.contains_key(ZERO_SCALING) {
        out.insert(ZERO_SCALING.to_string(), OptValue::Bool(true));
    }
    out
}

/// Ressources X de hyprdesk.
pub fn xresources(p: &Plan) -> String {
    let mut s = String::new();
    if p.zero_scaling {
        s += &format!("Xft.dpi:\t{}\n", p.xft_dpi);
    }
    s += &format!("Xcursor.size:\t{}\n", p.cursor_x11);
    if let Some(t) = &p.cursor_theme {
        s += &format!("Xcursor.theme:\t{t}\n");
    }
    s
}

fn x_key(line: &str) -> Option<&str> {
    line.split_once(':').map(|(k, _)| k.trim())
}

/// Ressources du serveur sans celles de hyprdesk, puis les siennes.
pub fn merge_resources(existing: &str, ours: &str) -> String {
    let mut out: String = existing
        .lines()
        .filter(|l| !x_key(l).is_some_and(|k| X_KEYS.contains(&k)))
        .map(|l| format!("{l}\n"))
        .collect();
    out += ours;
    out
}

/// Ressources du serveur sans les lignes posées par hyprdesk (`ours`), à
/// l'identique : une valeur changée depuis par quelqu'un d'autre reste.
pub fn remove_resources(existing: &str, ours: &str) -> String {
    let ours: Vec<&str> = ours.lines().map(str::trim).collect();
    existing
        .lines()
        .filter(|l| {
            let t = l.trim();
            !ours
                .iter()
                .any(|o| x_key(o) == x_key(t) && o.split_whitespace().eq(t.split_whitespace()))
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

/// `Xft.dpi` du serveur X, s'il en a un.
pub fn parse_xft_dpi(resources: &str) -> Option<u32> {
    resources.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim() == "Xft.dpi")
            .then(|| v.trim().parse().ok())
            .flatten()
    })
}

/// Fichiers d'état de hyprdesk.
#[derive(Debug, Clone)]
pub struct Roots {
    pub state: PathBuf,
}

impl Roots {
    pub fn from_env() -> Roots {
        let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
        Roots {
            state: std::env::var("XDG_STATE_HOME")
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".local/state"))
                .join("hyprdesk"),
        }
    }

    /// Valeurs gsettings du curseur d'avant la première écriture.
    pub fn gsettings_backup(&self) -> PathBuf {
        self.state.join("echelle-curseur.avant")
    }

    /// Marque : le défaut a été tranché pour cette installation.
    pub fn decided(&self) -> PathBuf {
        self.state.join(DECIDED)
    }

    /// Dernières ressources X posées (pour les retirer à l'identique).
    pub fn xresources(&self) -> PathBuf {
        self.state.join("echelle.Xresources")
    }
}

/// Copie des valeurs d'avant, lue : `clé=valeur` par ligne.
pub fn parse_backup(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| GSETTINGS_KEYS.contains(&k.trim()))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// Valeurs gsettings du curseur pour ce plan.
pub fn gsettings_values(p: &Plan) -> Vec<(&'static str, String)> {
    let mut v = vec![("cursor-size", p.cursor.to_string())];
    if let Some(t) = &p.cursor_theme {
        v.push(("cursor-theme", t.clone()));
    }
    v
}

fn xrdb(args: &[&str], input: Option<&str>) -> Result<String, String> {
    use std::io::Write;
    let mut c = std::process::Command::new("xrdb");
    c.args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("xrdb : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.unwrap_or_default().as_bytes())
            .map_err(|e| format!("xrdb : {e}"))?;
    }
    let o = child
        .wait_with_output()
        .map_err(|e| format!("xrdb : {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(format!(
            "xrdb : {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}

/// `xrdb` utilisable : présent, et un serveur X (XWayland) à joindre.
pub fn xrdb_available() -> bool {
    !cfg!(test)
        && crate::apptheme::in_path("xrdb")
        && std::env::var("DISPLAY").is_ok_and(|d| !d.is_empty())
}

/// Ressources X : celles de hyprdesk posées (ou retirées sans plan).
pub fn apply_x11(roots: &Roots, p: Option<&Plan>) -> Result<(), String> {
    if !xrdb_available() {
        return Ok(());
    }
    let state = roots.xresources();
    let existing = xrdb(&["-query"], None)?;
    let next = match p {
        Some(p) => {
            let ours = xresources(p);
            write(&state, &ours)?;
            merge_resources(&existing, &ours)
        }
        None => {
            let Ok(ours) = std::fs::read_to_string(&state) else {
                return Ok(());
            };
            std::fs::remove_file(&state).map_err(|e| format!("{} : {e}", state.display()))?;
            remove_resources(&existing, &ours)
        }
    };
    if next != existing {
        // -nocpp : ni préprocesseur ni ses dépendances.
        xrdb(&["-nocpp", "-load"], Some(&next))?;
    }
    Ok(())
}

fn write(p: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(p).ok().as_deref() == Some(text) {
        return Ok(());
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{} : {e}", d.display()))?;
    }
    std::fs::write(p, text).map_err(|e| format!("{} : {e}", p.display()))
}

/// Curseur de GTK par gsettings (ou valeurs d'avant remises sans plan).
pub fn apply_gsettings(roots: &Roots, p: Option<&Plan>) -> Result<(), String> {
    use crate::textrender::{gsettings_get, gsettings_set};
    if cfg!(test) || !crate::apptheme::in_path("gsettings") {
        return Ok(());
    }
    let backup = roots.gsettings_backup();
    match p {
        Some(p) => {
            if !backup.exists() {
                let lines: String = GSETTINGS_KEYS
                    .iter()
                    .filter_map(|k| gsettings_get(k).map(|v| format!("{k}={v}\n")))
                    .collect();
                write(&backup, &lines)?;
            }
            let mut errs = Vec::new();
            for (k, v) in gsettings_values(p) {
                if gsettings_get(k).is_some_and(|cur| cur.trim_matches('\'') == v) {
                    continue;
                }
                if let Err(e) = gsettings_set(k, &v) {
                    errs.push(e);
                }
            }
            if errs.is_empty() {
                Ok(())
            } else {
                Err(errs.join(" ; "))
            }
        }
        None => {
            let Ok(text) = std::fs::read_to_string(&backup) else {
                return Ok(());
            };
            for (k, v) in parse_backup(&text) {
                gsettings_set(&k, &v)?;
            }
            std::fs::remove_file(&backup).map_err(|e| format!("{} : {e}", backup.display()))
        }
    }
}

/// Pose dans la session ce que les fichiers de Hyprland ne portent pas :
/// ressources X et curseur de GTK. `env.lua` et `system.lua` suivent par
/// `genfiles` (le démon les réécrit au rechargement de la configuration).
pub fn apply(roots: &Roots, p: Option<&Plan>) -> Result<(), String> {
    let x = apply_x11(roots, p);
    let g = apply_gsettings(roots, p);
    match (x, g) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(a), Ok(())) | (Ok(()), Err(a)) => Err(a),
        (Err(a), Err(b)) => Err(format!("{a} ; {b}")),
    }
}

/// Fenêtre XWayland ouverte.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct XWindow {
    pub class: String,
    pub title: String,
    pub monitor: i64,
    pub pid: i64,
}

/// Fenêtres XWayland de `hyprctl clients -j`.
pub fn parse_clients(json: &str) -> Vec<XWindow> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .filter(|c| c["xwayland"].as_bool().unwrap_or(false))
        .filter(|c| c["mapped"].as_bool().unwrap_or(true))
        .map(|c| XWindow {
            class: c["class"].as_str().unwrap_or_default().to_string(),
            title: c["title"].as_str().unwrap_or_default().to_string(),
            monitor: c["monitor"].as_i64().unwrap_or(-1),
            pid: c["pid"].as_i64().unwrap_or(-1),
        })
        .collect()
}

/// Programme de la famille Chromium (Electron compris), d'après le chemin
/// de son exécutable et la présence d'un `resources/app.asar` voisin.
pub fn is_chromium(exe: &str, has_asar: bool) -> bool {
    let base = exe.rsplit('/').next().unwrap_or(exe).to_lowercase();
    has_asar
        || exe.to_lowercase().contains("electron")
        || [
            "chrome", "chromium", "brave", "vivaldi", "opera", "msedge", "code", "codium",
        ]
        .iter()
        .any(|n| base == *n || base.starts_with(&format!("{n}-")))
}

fn chromium_pid(pid: i64) -> bool {
    if pid <= 0 {
        return false;
    }
    let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    let asar = exe
        .parent()
        .is_some_and(|d| d.join("resources").join("app.asar").exists());
    is_chromium(&exe.to_string_lossy(), asar)
}

/// Ce qui vaut pour une fenêtre X11.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Écran à l'échelle 1 : nette.
    Net,
    /// Étirée par Hyprland (mise à l'échelle zéro coupée) : floue.
    Stretched,
    /// Nette ; sa taille dépend de sa boîte à outils (`Xft.dpi`, `GDK_SCALE`).
    ToolkitSize,
    /// Electron ou Chromium resté en X11.
    Chromium,
}

pub fn verdict(scale: f64, zero_scaling: bool, chromium: bool) -> Verdict {
    if chromium {
        Verdict::Chromium
    } else if !scaled(scale) {
        Verdict::Net
    } else if zero_scaling {
        Verdict::ToolkitSize
    } else {
        Verdict::Stretched
    }
}

impl Verdict {
    pub fn label(self) -> String {
        crate::i18n::tr(match self {
            Verdict::Net => "nette (écran à l'échelle 1)",
            Verdict::Stretched => {
                "floue : étirée par Hyprland (mise à l'échelle zéro de XWayland coupée)"
            }
            Verdict::ToolkitSize => {
                "nette ; sa taille suit sa boîte à outils (Xft.dpi, GDK_SCALE)"
            }
            Verdict::Chromium => {
                "Electron ou Chromium resté en X11 : à relancer (ELECTRON_OZONE_PLATFORM_HINT=auto, ou --ozone-platform=wayland)"
            }
        })
        .to_string()
    }

    /// Floue ou à la mauvaise taille.
    pub fn is_problem(self) -> bool {
        matches!(self, Verdict::Stretched | Verdict::Chromium)
    }
}

/// Fenêtre X11 jugée.
#[derive(Debug, Clone, PartialEq)]
pub struct Judged {
    pub window: XWindow,
    pub monitor: String,
    pub scale: f64,
    pub verdict: Verdict,
}

/// État relevé dans la session.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub setting: Setting,
    pub monitors: Vec<Monitor>,
    pub plan: Option<Plan>,
    /// `xwayland:force_zero_scaling` en vigueur (Hyprland injoignable : `None`).
    pub zero_live: Option<bool>,
    /// `Xft.dpi` du serveur X (aucun, ou pas de serveur : `None`).
    pub dpi_live: Option<u32>,
    pub xrdb: bool,
    pub windows: Vec<Judged>,
}

impl Default for Report {
    fn default() -> Self {
        Report {
            setting: Setting::Auto,
            monitors: Vec::new(),
            plan: None,
            zero_live: None,
            dpi_live: None,
            xrdb: false,
            windows: Vec::new(),
        }
    }
}

/// `hyprctl getoption … -j` : valeur booléenne (ou entière).
pub fn parse_bool_option(json: &str) -> Option<bool> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v["bool"]
        .as_bool()
        .or_else(|| v["int"].as_i64().map(|i| i != 0))
}

/// Fenêtres jugées d'après les écrans (`chromium` : pid → famille Chromium).
pub fn judge(
    windows: Vec<XWindow>,
    monitors: &[Monitor],
    zero_scaling: bool,
    chromium: impl Fn(i64) -> bool,
) -> Vec<Judged> {
    windows
        .into_iter()
        .map(|w| {
            let m = monitors.iter().find(|m| m.id == w.monitor);
            let scale = m.map_or(1.0, |m| m.scale);
            Judged {
                verdict: verdict(scale, zero_scaling, chromium(w.pid)),
                monitor: m.map(|m| m.name.clone()).unwrap_or_default(),
                scale,
                window: w,
            }
        })
        .collect()
}

/// Relève l'état de la session pour ce réglage et ce curseur.
pub fn report(value: &str, env: &[(String, String)]) -> Report {
    let s = setting(value);
    let monitors = monitors();
    let (size, theme) = cursor_of(env);
    let plan = plan(s, &monitors, size, theme.as_deref());
    let zero_live = hyprctl(&["getoption", "xwayland:force_zero_scaling", "-j"])
        .and_then(|j| parse_bool_option(&j));
    let has_xrdb = xrdb_available();
    let dpi_live = if has_xrdb {
        xrdb(&["-query"], None).ok().and_then(|r| parse_xft_dpi(&r))
    } else {
        None
    };
    let clients = hyprctl(&["clients", "-j"])
        .map(|j| parse_clients(&j))
        .unwrap_or_default();
    let windows = judge(clients, &monitors, zero_live.unwrap_or(false), chromium_pid);
    Report {
        setting: s,
        monitors,
        plan,
        zero_live,
        dpi_live,
        xrdb: has_xrdb,
        windows,
    }
}

fn scale_text(s: f64) -> String {
    format!("{:.0} %", s * 100.0)
}

/// Ligne de Réglages → Écrans, à côté de l'échelle de `name`.
pub fn screen_line(r: &Report, name: &str) -> String {
    let scale = r
        .monitors
        .iter()
        .find(|m| m.name == name)
        .map_or(1.0, |m| m.scale);
    let here: Vec<&Judged> = r.windows.iter().filter(|w| w.monitor == name).collect();
    let mut parts = Vec::new();
    match (&r.plan, r.zero_live) {
        (None, _) => parts.push(
            crate::i18n::tr("Mise à l'échelle des applications laissée à chacune.").to_string(),
        ),
        (Some(_), _) if !scaled(scale) && !r.monitors.iter().any(|m| scaled(m.scale)) => {
            parts.push(
                crate::i18n::tr(
                    "Applications X11 nettes (tous les écrans à 100 %) ; Electron en Wayland natif.",
                )
                .to_string(),
            )
        }
        (Some(p), Some(true) | None) => parts.push(crate::tr!(
            "Applications X11 nettes, sans étirement (XWayland), à {dpi} ppp ; Electron en Wayland natif ; curseur {c} px partout.",
            dpi = r.dpi_live.unwrap_or(p.xft_dpi),
            c = p.cursor
        )),
        (Some(_), _) => parts.push(
            crate::i18n::tr(
                "Applications X11 encore étirées par Hyprland (floues) : la mise à l'échelle zéro de XWayland est coupée dans Réglages → Configuration de Hyprland.",
            )
            .to_string(),
        ),
    }
    if !here.is_empty() {
        let bad = here.iter().filter(|w| w.verdict.is_problem()).count();
        parts.push(if bad == 0 {
            crate::tr!(
                "{n} fenêtre(s) X11 sur cet écran, aucune floue.",
                n = here.len()
            )
        } else {
            let names: Vec<String> = here
                .iter()
                .filter(|w| w.verdict.is_problem())
                .map(|w| w.window.class.clone())
                .collect();
            crate::tr!(
                "{n} fenêtre(s) X11 sur cet écran, {b} floue(s) ou à la mauvaise taille : {names} (détail : hyprdesk doctor).",
                n = here.len(),
                b = bad,
                names = names.join(", ")
            )
        });
    }
    parts.join(" ")
}

/// Section de `hyprdesk doctor`.
pub fn rapport(value: &str, env: &[(String, String)]) -> String {
    let r = report(value, env);
    render_rapport(&r)
}

/// Texte de la section de `doctor` pour un état relevé.
pub fn render_rapport(r: &Report) -> String {
    let mut out = vec![format!(
        "{} {}",
        crate::i18n::tr("Mise à l'échelle des applications (Réglages → Écrans) :"),
        match r.setting {
            Setting::Auto => crate::i18n::tr("homogène (hyprdesk)"),
            Setting::System => crate::i18n::tr("laissée à chaque application"),
        }
    )];
    let scales: Vec<String> = r
        .monitors
        .iter()
        .map(|m| format!("{} {}", m.name, scale_text(m.scale)))
        .collect();
    if !scales.is_empty() {
        out.push(format!(
            "  {} {}",
            crate::i18n::tr("écrans :"),
            scales.join(", ")
        ));
    }
    if let Some(p) = &r.plan {
        out.push(format!(
            "  XWayland : {}",
            match (p.zero_scaling, r.zero_live) {
                (true, Some(true)) => crate::i18n::tr("sans étirement (force_zero_scaling)"),
                (true, Some(false)) => crate::i18n::tr(
                    "étiré par Hyprland : force_zero_scaling coupé (réglé à la main ?) — fenêtres X11 floues"
                ),
                (true, None) => crate::i18n::tr("sans étirement, posé dans system.lua"),
                (false, _) => crate::i18n::tr("écrans à 100 % : rien à corriger"),
            }
        ));
        if p.zero_scaling {
            out.push(format!(
                "  X11 : Xft.dpi {} ({}), GDK_SCALE {}, Xcursor.size {}",
                p.xft_dpi,
                match r.dpi_live {
                    Some(d) if d == p.xft_dpi => crate::i18n::tr("posé").to_string(),
                    Some(d) => crate::tr!("en vigueur : {d}", d = d),
                    None if r.xrdb => {
                        crate::i18n::tr("pas encore posé : au démarrage du démon").to_string()
                    }
                    None =>
                        crate::i18n::tr("xrdb absent (paquet xorg-xrdb) : non posé").to_string(),
                },
                p.gdk_scale,
                p.cursor_x11
            ));
        }
        out.push(format!(
            "  {}",
            crate::tr!(
                "curseur : {c} px (XCURSOR_SIZE, gsettings cursor-size) ; Electron : ELECTRON_OZONE_PLATFORM_HINT=auto",
                c = p.cursor
            )
        ));
    }
    if r.windows.is_empty() {
        out.push(format!(
            "  {}",
            crate::i18n::tr("aucune fenêtre XWayland ouverte")
        ));
    } else {
        out.push(format!(
            "  {}",
            crate::tr!("fenêtres XWayland ouvertes : {n}", n = r.windows.len())
        ));
        for w in &r.windows {
            let title: String = w.window.title.chars().take(40).collect();
            out.push(format!(
                "    {} « {} » — {} {} : {}",
                w.window.class,
                title,
                w.monitor,
                scale_text(w.scale),
                w.verdict.label()
            ));
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(id: i64, name: &str, scale: f64) -> Monitor {
        Monitor {
            id,
            name: name.into(),
            scale,
        }
    }

    #[test]
    fn reglage_lu() {
        assert_eq!(setting(""), Setting::Auto);
        assert_eq!(setting("auto"), Setting::Auto);
        assert_eq!(setting("system"), Setting::System);
        assert_eq!(setting("n'importe"), Setting::Auto);
        assert_eq!(Setting::parse("n'importe"), None);
        assert_eq!(Setting::System.value(), "system");
    }

    #[test]
    fn installation_existante_garde_son_comportement() {
        assert_eq!(first_meeting(false, true), Some(Setting::System));
        assert_eq!(first_meeting(false, false), None, "première installation");
        assert_eq!(first_meeting(true, true), None, "choix explicite gardé");
    }

    #[test]
    fn premiere_rencontre_ecrite_une_fois() {
        let dir = std::env::temp_dir().join(format!("hd-echelle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("hyprdesk.lua");
        let roots = Roots {
            state: dir.join("state"),
        };
        // installation existante (le démon a déjà tourné : marque de
        // `bar_offer`) : un réglage, pas d'app_scaling
        std::fs::create_dir_all(&roots.state).unwrap();
        std::fs::write(roots.state.join("bar-offered"), "").unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        cfg.general.tour_seen = true;
        assert_eq!(
            settle(&config, &roots, &mut cfg).unwrap(),
            Some(Setting::System)
        );
        assert_eq!(cfg.general.app_scaling, "system");
        let written = std::fs::read_to_string(crate::config::lua::settings_path(&config)).unwrap();
        assert!(written.contains("app_scaling = \"system\""), "{written}");
        assert!(written.contains("tour_seen = true"), "{written}");
        // une fois seulement : un choix fait ensuite n'est plus touché
        assert_eq!(settle(&config, &roots, &mut cfg).unwrap(), None);
        // première installation : rien d'écrit, le défaut s'applique
        let roots2 = Roots {
            state: dir.join("state2"),
        };
        let fresh = dir.join("neuf").join("hyprdesk.lua");
        assert_eq!(
            settle(&fresh, &roots2, &mut crate::config::Config::default()).unwrap(),
            None
        );
        assert!(!crate::config::lua::settings_path(&fresh).exists());
        // première installation par install.sh : `hyprdesk init` a écrit le
        // bureau de départ avant le premier démarrage du démon
        let roots3 = Roots {
            state: dir.join("state3"),
        };
        let init = dir.join("init").join("hyprdesk.lua");
        let mut starter = crate::config::Config::default();
        starter.keys_settings.insert("tour_seen".into());
        assert_eq!(settle(&init, &roots3, &mut starter).unwrap(), None);
        assert!(!crate::config::lua::settings_path(&init).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_selon_les_ecrans() {
        let one = [mon(0, "DP-1", 1.0), mon(1, "DP-2", 1.0)];
        let p = plan(Setting::Auto, &one, 24, Some("Adwaita")).unwrap();
        assert!(!p.zero_scaling);
        assert_eq!((p.xft_dpi, p.gdk_scale, p.cursor_x11), (96, 1, 24));

        let mixed = [mon(0, "DP-1", 1.0), mon(1, "HDMI-A-1", 1.6)];
        let p = plan(Setting::Auto, &mixed, 24, Some("Adwaita")).unwrap();
        assert!(p.zero_scaling);
        assert_eq!(p.xft_dpi, 154);
        assert_eq!(p.gdk_scale, 2);
        assert_eq!(p.cursor_x11, 38);

        let p = plan(Setting::Auto, &[mon(0, "eDP-1", 1.25)], 24, None).unwrap();
        assert_eq!((p.xft_dpi, p.gdk_scale, p.cursor_x11), (120, 1, 30));
        // en dessous de 1 : rien d'agrandi pour X11
        let p = plan(Setting::Auto, &[mon(0, "x", 0.8)], 24, None).unwrap();
        assert!(p.zero_scaling);
        assert_eq!((p.xft_dpi, p.gdk_scale), (96, 1));

        assert_eq!(plan(Setting::System, &mixed, 24, None), None);
    }

    #[test]
    fn variables_d_environnement() {
        let mixed = [mon(0, "DP-1", 1.0), mon(1, "HDMI-A-1", 1.6)];
        let p = plan(Setting::Auto, &mixed, 24, None).unwrap();
        let v = env_vars(Some(&p), &[]);
        assert!(v.contains(&("ELECTRON_OZONE_PLATFORM_HINT", "auto".into())));
        assert!(v.contains(&("GDK_SCALE", "2".into())));
        // réglée à la main : laissée
        let user = vec![("GDK_SCALE".to_string(), "1".to_string())];
        assert!(
            !env_vars(Some(&p), &user)
                .iter()
                .any(|(k, _)| *k == "GDK_SCALE")
        );
        // 125 % : GDK_SCALE resterait 1, inutile
        let p = plan(Setting::Auto, &[mon(0, "e", 1.25)], 24, None).unwrap();
        assert!(
            !env_vars(Some(&p), &[])
                .iter()
                .any(|(k, _)| *k == "GDK_SCALE")
        );
        assert!(env_vars(None, &[]).is_empty());
    }

    #[test]
    fn mise_a_l_echelle_zero_cedee_a_l_utilisateur() {
        let p = plan(Setting::Auto, &[mon(0, "e", 1.5)], 24, None).unwrap();
        let o = system_options(Some(&p), &BTreeMap::new());
        assert_eq!(o.get(ZERO_SCALING), Some(&OptValue::Bool(true)));
        let mut user = BTreeMap::new();
        user.insert(ZERO_SCALING.to_string(), OptValue::Bool(false));
        assert!(system_options(Some(&p), &user).is_empty());
        let p = plan(Setting::Auto, &[mon(0, "e", 1.0)], 24, None).unwrap();
        assert!(system_options(Some(&p), &BTreeMap::new()).is_empty());
        assert!(system_options(None, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn ressources_x() {
        let p = plan(Setting::Auto, &[mon(0, "e", 1.6)], 24, Some("Bibata")).unwrap();
        let ours = xresources(&p);
        assert_eq!(
            ours,
            "Xft.dpi:\t154\nXcursor.size:\t38\nXcursor.theme:\tBibata\n"
        );
        let existing = "Xft.dpi:\t96\nURxvt.font:\tmono\nXcursor.size: 16\n";
        let merged = merge_resources(existing, &ours);
        assert_eq!(merged, format!("URxvt.font:\tmono\n{ours}"));
        // retrait à l'identique ; une valeur changée par un autre reste
        let after = remove_resources(&merged, &ours);
        assert_eq!(after, "URxvt.font:\tmono\n");
        let changed = merged.replace("Xft.dpi:\t154", "Xft.dpi:\t192");
        assert_eq!(
            remove_resources(&changed, &ours),
            "URxvt.font:\tmono\nXft.dpi:\t192\n"
        );
        assert_eq!(parse_xft_dpi(&merged), Some(154));
        assert_eq!(parse_xft_dpi("URxvt.font: x\n"), None);
        // écrans à 100 % : pas de Xft.dpi posé
        let p = plan(Setting::Auto, &[mon(0, "e", 1.0)], 24, None).unwrap();
        assert_eq!(xresources(&p), "Xcursor.size:\t24\n");
    }

    #[test]
    fn curseur_d_env_lua() {
        let env = vec![
            ("XCURSOR_SIZE".to_string(), "32".to_string()),
            ("XCURSOR_THEME".to_string(), "Bibata".to_string()),
        ];
        assert_eq!(cursor_of(&env), (32, Some("Bibata".into())));
        assert_eq!(cursor_of(&[]), (24, None));
        let p = plan(Setting::Auto, &[], 32, Some("Bibata")).unwrap();
        assert_eq!(
            gsettings_values(&p),
            vec![
                ("cursor-size", "32".into()),
                ("cursor-theme", "Bibata".into())
            ]
        );
        assert_eq!(
            parse_backup("cursor-size=24\ncursor-theme='Adwaita'\nautre=1\n"),
            vec![
                ("cursor-size".into(), "24".into()),
                ("cursor-theme".into(), "'Adwaita'".into())
            ]
        );
    }

    #[test]
    fn sorties_de_hyprctl() {
        let m = parse_monitors(
            r#"[{"id":0,"name":"DP-1","scale":1.0},{"id":1,"name":"HDMI-A-1","scale":1.6},
                {"id":2,"name":"X","scale":2.0,"disabled":true}]"#,
        );
        assert_eq!(m, vec![mon(0, "DP-1", 1.0), mon(1, "HDMI-A-1", 1.6)]);
        assert!(parse_monitors("pas du json").is_empty());
        let c = parse_clients(
            r#"[{"class":"kitty","title":"t","xwayland":false,"monitor":0,"pid":5},
                {"class":"steam","title":"Steam","xwayland":true,"monitor":1,"pid":9,"mapped":true},
                {"class":"cache","title":"","xwayland":true,"monitor":1,"pid":9,"mapped":false}]"#,
        );
        assert_eq!(
            c,
            vec![XWindow {
                class: "steam".into(),
                title: "Steam".into(),
                monitor: 1,
                pid: 9
            }]
        );
        assert_eq!(
            parse_bool_option(
                r#"{"option": "xwayland:force_zero_scaling", "bool": true, "set": true }"#
            ),
            Some(true)
        );
        assert_eq!(parse_bool_option(r#"{"int": 0}"#), Some(false));
        assert_eq!(parse_bool_option("x"), None);
    }

    #[test]
    fn famille_chromium() {
        assert!(is_chromium("/opt/brave-bin/brave", false));
        assert!(is_chromium("/usr/lib/chromium/chromium", false));
        assert!(is_chromium("/usr/lib/electron33/electron", false));
        assert!(is_chromium("/opt/Slack/slack", true));
        assert!(is_chromium("/usr/bin/code-oss", false));
        assert!(!is_chromium("/usr/bin/steam", false));
        assert!(!is_chromium("/usr/bin/xterm", false));
        assert!(!is_chromium("/usr/bin/codeblocks", false));
    }

    #[test]
    fn ce_qui_rend_une_fenetre_floue() {
        assert_eq!(verdict(1.0, false, false), Verdict::Net);
        assert_eq!(verdict(1.6, false, false), Verdict::Stretched);
        assert_eq!(verdict(1.6, true, false), Verdict::ToolkitSize);
        assert_eq!(verdict(1.0, true, true), Verdict::Chromium);
        assert!(Verdict::Stretched.is_problem() && Verdict::Chromium.is_problem());
        assert!(!Verdict::ToolkitSize.is_problem() && !Verdict::Net.is_problem());
        let mons = [mon(0, "DP-1", 1.0), mon(1, "HDMI-A-1", 1.6)];
        let w = |class: &str, monitor, pid| XWindow {
            class: class.into(),
            title: String::new(),
            monitor,
            pid,
        };
        let j = judge(
            vec![w("steam", 1, 1), w("xterm", 0, 2), w("slack", 1, 3)],
            &mons,
            false,
            |pid| pid == 3,
        );
        let v: Vec<_> = j.iter().map(|j| (j.monitor.as_str(), j.verdict)).collect();
        assert_eq!(
            v,
            vec![
                ("HDMI-A-1", Verdict::Stretched),
                ("DP-1", Verdict::Net),
                ("HDMI-A-1", Verdict::Chromium)
            ]
        );
    }

    #[test]
    fn ligne_de_l_ecran_et_doctor() {
        let mons = vec![mon(0, "DP-1", 1.0), mon(1, "HDMI-A-1", 1.6)];
        let p = plan(Setting::Auto, &mons, 24, None);
        let windows = judge(
            vec![XWindow {
                class: "steam".into(),
                title: "Steam".into(),
                monitor: 1,
                pid: 1,
            }],
            &mons,
            false,
            |_| false,
        );
        let r = Report {
            setting: Setting::Auto,
            monitors: mons.clone(),
            plan: p.clone(),
            zero_live: Some(false),
            dpi_live: None,
            xrdb: true,
            windows,
        };
        let l = screen_line(&r, "HDMI-A-1");
        assert!(l.contains("étirées"), "{l}");
        assert!(l.contains("steam"), "{l}");
        assert!(!screen_line(&r, "DP-1").contains("steam"));
        let d = render_rapport(&r);
        assert!(d.contains("force_zero_scaling coupé"), "{d}");
        assert!(d.contains("steam « Steam » — HDMI-A-1 160 %"), "{d}");
        let ok = Report {
            zero_live: Some(true),
            dpi_live: Some(154),
            windows: Vec::new(),
            ..r.clone()
        };
        assert!(screen_line(&ok, "HDMI-A-1").contains("154 ppp"));
        assert!(render_rapport(&ok).contains("Xft.dpi 154 (posé)"));
        let off = Report {
            setting: Setting::System,
            plan: None,
            ..ok
        };
        assert!(screen_line(&off, "HDMI-A-1").contains("laissée"));
    }
}
