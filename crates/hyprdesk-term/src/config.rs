//! Réglages de HyprTerm (MLG-453).
//!
//! Deux fichiers Lua dans `~/.config/hyprterm/`, qui rendent chacun une
//! table :
//!
//! - `hyprterm.lua`, écrit à la main, jamais modifié par HyprTerm ;
//! - `settings.lua`, tenu par la fenêtre de préférences et `hyprterm config`,
//!   appliqué par-dessus.
//!
//! Un profil hérite du profil `default` ce qu'il ne dit pas. Une valeur
//! fausse est signalée et laisse celle de départ : un réglage ne doit jamais
//! empêcher d'ouvrir un terminal.

use hyprdesk_i18n::tr;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Profil toujours présent, dont les autres héritent.
pub const DEFAULT: &str = "default";

/// Forme d'une valeur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Bool,
    /// Bornes et pas.
    Number(f64, f64, f64),
    Text,
    /// `#rrggbb`, ou vide : celle du thème.
    Color,
    /// Valeurs possibles et leur nom.
    Choice(&'static [(&'static str, &'static str)]),
    /// Programme et arguments.
    Command,
}

/// Un réglage : son nom, son libellé, sa forme.
#[derive(Debug, Clone, Copy)]
pub struct Key {
    pub name: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

const fn key(name: &'static str, label: &'static str, kind: Kind) -> Key {
    Key { name, label, kind }
}

/// Réglages de l'application.
pub const GLOBAL: &[Key] = &[
    key("default_profile", "Profil de départ", Kind::Text),
    key("completion", "Complétion à la saisie", Kind::Bool),
    key("ghost", "Suggestion de l'historique", Kind::Bool),
    key("shell_integration", "Intégration au shell", Kind::Bool),
    key(
        "focus_follows_mouse",
        "Le panneau sous la souris prend le clavier",
        Kind::Bool,
    ),
    key(
        "confirm_close",
        "Demander avant de fermer un programme en cours",
        Kind::Bool,
    ),
    key(
        "remote_control",
        "Commande à distance",
        Kind::Choice(&[
            ("off", "Refusée"),
            ("password", "Avec mot de passe"),
            ("on", "Permise à vos programmes"),
        ]),
    ),
];

/// Réglages d'un profil.
pub const PROFILE: &[Key] = &[
    key("font", "Police", Kind::Text),
    key("size", "Taille du texte", Kind::Number(0.0, 72.0, 1.0)),
    key(
        "line_height",
        "Hauteur de ligne",
        Kind::Number(0.8, 3.0, 0.05),
    ),
    key("padding", "Marge", Kind::Number(0.0, 60.0, 1.0)),
    key("opacity", "Opacité du fond", Kind::Number(0.2, 1.0, 0.05)),
    key("follow_theme", "Suivre le thème du bureau", Kind::Bool),
    key("foreground", "Couleur du texte", Kind::Color),
    key("background", "Couleur du fond", Kind::Color),
    key("cursor_color", "Couleur du curseur", Kind::Color),
    key(
        "cursor",
        "Forme du curseur",
        Kind::Choice(&[
            ("block", "Bloc"),
            ("beam", "Barre"),
            ("underline", "Souligné"),
        ]),
    ),
    key(
        "scrollback",
        "Lignes d'historique",
        Kind::Number(0.0, 1_000_000.0, 1000.0),
    ),
    key("command", "Programme", Kind::Command),
    key("cwd", "Dossier de départ", Kind::Text),
    key(
        "on_exit",
        "À la fin du programme",
        Kind::Choice(&[("close", "Fermer"), ("hold", "Garder ouvert")]),
    ),
    key("bell", "Signaler la sonnerie", Kind::Bool),
    key(
        "scroll_on_output",
        "Revenir en bas quand le programme écrit",
        Kind::Bool,
    ),
];

fn defaults() -> Value {
    json!({
        "default_profile": DEFAULT,
        "completion": true,
        "ghost": true,
        "shell_integration": true,
        "focus_follows_mouse": true,
        "confirm_close": true,
        "remote_control": "off",
        "shortcuts": {},
        "plugins": {},
        "profiles": { DEFAULT: {
            "font": "",
            "size": 0,
            "line_height": 1.25,
            "padding": 6,
            "opacity": 1,
            "follow_theme": true,
            "foreground": "",
            "background": "",
            "cursor_color": "",
            "ansi": [],
            "cursor": "block",
            "scrollback": 10_000,
            "command": [],
            "cwd": "",
            "on_exit": "close",
            "bell": true,
            "scroll_on_output": false,
        }},
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Beam,
    Underline,
}

/// Un profil, héritage fait.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    /// `None` : la police du thème.
    pub font: Option<String>,
    pub size: Option<f32>,
    pub line_height: f32,
    pub padding: f32,
    pub opacity: f32,
    pub follow_theme: bool,
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub cursor_color: Option<u32>,
    /// 0 à 16 couleurs, dans l'ordre ANSI.
    pub ansi: Vec<u32>,
    pub cursor: CursorShape,
    pub scrollback: usize,
    pub command: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub hold: bool,
    pub bell: bool,
    pub scroll_on_output: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remote {
    Off,
    Password,
    On,
}

/// Les réglages en vigueur.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub default_profile: String,
    pub completion: bool,
    pub ghost: bool,
    pub shell_integration: bool,
    /// Dans un onglet partagé en panneaux, celui où entre le pointeur
    /// prend le clavier, sans clic (MLG-727).
    pub focus_follows_mouse: bool,
    pub confirm_close: bool,
    pub remote_control: Remote,
    /// Action → raccourcis ; une liste vide la laisse sans raccourci.
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// Options des plugins.
    pub plugins: BTreeMap<String, BTreeMap<String, Value>>,
    pub profiles: BTreeMap<String, Profile>,
}

impl Config {
    /// Ce profil, sinon celui de départ.
    pub fn profile(&self, name: Option<&str>) -> &Profile {
        name.and_then(|n| self.profiles.get(n))
            .or_else(|| self.profiles.get(&self.default_profile))
            .unwrap_or_else(|| &self.profiles[DEFAULT])
    }
}

/// Nom affiché d'un profil.
pub fn profile_label(name: &str) -> &str {
    if name == DEFAULT {
        tr("Par défaut")
    } else {
        name
    }
}

/// Dossier des réglages : `HYPRTERM_CONFIG_DIR` (essais), sinon celui de
/// l'utilisateur.
pub fn dir() -> Option<PathBuf> {
    let abs = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    abs("HYPRTERM_CONFIG_DIR").or_else(|| {
        if cfg!(windows) {
            abs("APPDATA").map(|p| p.join("HyprTerm"))
        } else {
            abs("XDG_CONFIG_HOME")
                .or_else(|| std::env::home_dir().map(|h| h.join(".config")))
                .map(|p| p.join("hyprterm"))
        }
    })
}

/// D'où vient une valeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Default,
    /// `hyprterm.lua`.
    File,
    /// `settings.lua`.
    Settings,
}

/// Les couches de réglages, et leur lecture.
#[derive(Debug, Clone)]
pub struct Store {
    dir: Option<PathBuf>,
    /// Valeurs de départ et anciennes options (`options.json`).
    base: Value,
    file: Value,
    settings: Value,
    /// Ce qui n'a pas pu être lu, à montrer.
    pub errors: Vec<String>,
}

pub const USER_FILE: &str = "hyprterm.lua";
pub const SETTINGS_FILE: &str = "settings.lua";

fn merge(into: &mut Value, over: &Value) {
    match (into, over) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(k) {
                    Some(old) if old.is_object() && v.is_object() => merge(old, v),
                    _ => {
                        a.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// Une table Lua vide est une liste vide en JSON : là où on attend des noms,
/// c'est un objet.
fn objects(v: &mut Value) {
    if v.as_array().is_some_and(Vec::is_empty) {
        *v = json!({});
    }
    let Value::Object(o) = v else { return };
    for k in ["profiles", "plugins", "shortcuts"] {
        if let Some(t) = o.get_mut(k) {
            if t.as_array().is_some_and(Vec::is_empty) {
                *t = json!({});
            }
            if k != "shortcuts"
                && let Value::Object(inner) = t
            {
                for p in inner.values_mut() {
                    if p.as_array().is_some_and(Vec::is_empty) {
                        *p = json!({});
                    }
                }
            }
        }
    }
}

/// Chemin d'un réglage, tel qu'on l'écrit : `completion`,
/// `profile.Nom.size`, `plugin.notify-done.after`, `shortcut.new_tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Global(String),
    Profile(String, String),
    Plugin(String, String),
    Shortcut(String),
}

impl Setting {
    pub fn parse(s: &str) -> Result<Setting, String> {
        let unknown = || hyprdesk_i18n::tr!("réglage inconnu : {k}", k = s);
        let two = |rest: &str| {
            rest.rsplit_once('.')
                .filter(|(a, b)| !a.is_empty() && !b.is_empty())
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .ok_or_else(unknown)
        };
        if let Some(r) = s.strip_prefix("profile.") {
            let (n, k) = two(r)?;
            if k != "ansi" && !PROFILE.iter().any(|x| x.name == k) {
                return Err(unknown());
            }
            Ok(Setting::Profile(n, k))
        } else if let Some(r) = s.strip_prefix("plugin.") {
            two(r).map(|(n, k)| Setting::Plugin(n, k))
        } else if let Some(r) = s.strip_prefix("shortcut.") {
            Ok(Setting::Shortcut(r.to_owned()))
        } else if GLOBAL.iter().any(|k| k.name == s) {
            Ok(Setting::Global(s.to_owned()))
        } else {
            Err(unknown())
        }
    }

    fn segments(&self) -> Vec<&str> {
        match self {
            Setting::Global(k) => vec![k],
            Setting::Profile(n, k) => vec!["profiles", n, k],
            Setting::Plugin(n, k) => vec!["plugins", n, k],
            Setting::Shortcut(k) => vec!["shortcuts", k],
        }
    }

    pub fn kind(&self) -> Option<Kind> {
        match self {
            Setting::Global(k) => GLOBAL.iter().find(|x| x.name == k).map(|x| x.kind),
            Setting::Profile(_, k) => PROFILE.iter().find(|x| x.name == k).map(|x| x.kind),
            _ => None,
        }
    }
}

fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(k))
}

impl Store {
    /// Réglages de ce dossier ; `legacy` : l'ancien `options.json`.
    pub fn load(dir: Option<PathBuf>, legacy: Option<&Path>) -> Store {
        let mut base = defaults();
        if let Some(Value::Object(old)) = legacy
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
        {
            for k in ["completion", "ghost", "shell_integration"] {
                if let Some(v @ Value::Bool(_)) = old.get(k) {
                    base[k] = v.clone();
                }
            }
        }
        let mut errors = Vec::new();
        let mut read = |name: &str| {
            let Some(src) = dir
                .as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
            else {
                return json!({});
            };
            let mut v = hyprterm_plugin::sandbox::config(&src, name).unwrap_or_else(|e| {
                errors.push(e);
                json!({})
            });
            objects(&mut v);
            if !v.is_object() {
                errors.push(hyprdesk_i18n::tr!(
                    "{f} : une liste à la place des réglages",
                    f = name
                ));
                v = json!({});
            }
            v
        };
        let file = read(USER_FILE);
        let settings = read(SETTINGS_FILE);
        Store {
            dir,
            base,
            file,
            settings,
            errors,
        }
    }

    /// Les couches réunies.
    fn merged(&self) -> Value {
        let mut v = self.base.clone();
        merge(&mut v, &self.file);
        merge(&mut v, &self.settings);
        v
    }

    /// Valeur en vigueur (un profil hérite de `default`).
    pub fn get(&self, p: &Setting) -> Option<Value> {
        let m = self.merged();
        at(&m, &p.segments()).cloned().or_else(|| match p {
            Setting::Profile(_, k) => at(&m, &["profiles", DEFAULT, k]).cloned(),
            _ => None,
        })
    }

    pub fn origin(&self, p: &Setting) -> Origin {
        let s = p.segments();
        if at(&self.settings, &s).is_some() {
            Origin::Settings
        } else if at(&self.file, &s).is_some() {
            Origin::File
        } else {
            Origin::Default
        }
    }

    pub fn set(&mut self, p: &Setting, v: Value) {
        let s = p.segments();
        let (last, parents) = s.split_last().expect("chemin vide");
        let mut t = &mut self.settings;
        for k in parents {
            if !t.is_object() {
                *t = json!({});
            }
            t = t
                .as_object_mut()
                .expect("objet")
                .entry(k.to_string())
                .or_insert_with(|| json!({}));
        }
        if !t.is_object() {
            *t = json!({});
        }
        t[*last] = v;
    }

    /// Oublie ce que les préférences disent : la valeur de `hyprterm.lua`, ou
    /// celle de départ, revient.
    pub fn unset(&mut self, p: &Setting) {
        let s = p.segments();
        let (last, parents) = s.split_last().expect("chemin vide");
        let mut t = &mut self.settings;
        for k in parents {
            match t.get_mut(*k) {
                Some(n) => t = n,
                None => return,
            }
        }
        if let Value::Object(o) = t {
            o.remove(*last);
        }
    }

    /// Nouveau profil, vide : il hérite de `default`, ou copie `from`.
    pub fn add_profile(&mut self, name: &str, from: Option<&str>) {
        let copy = from
            .filter(|f| *f != DEFAULT)
            .and_then(|f| at(&self.merged(), &["profiles", f]).cloned())
            .unwrap_or_else(|| json!({}));
        if !self.settings["profiles"].is_object() {
            self.settings["profiles"] = json!({});
        }
        self.settings["profiles"][name] = copy;
    }

    /// Retire un profil créé dans les préférences ; un profil de
    /// `hyprterm.lua` y reste (`false`).
    pub fn remove_profile(&mut self, name: &str) -> bool {
        if name == DEFAULT || at(&self.file, &["profiles", name]).is_some() {
            return false;
        }
        if let Some(Value::Object(o)) = self.settings.get_mut("profiles") {
            o.remove(name);
        }
        if self.settings["default_profile"] == name {
            self.settings["default_profile"] = json!(DEFAULT);
        }
        true
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let header = tr(
            "-- Écrit par les préférences de HyprTerm, appliqué par-dessus hyprterm.lua.\n-- Pour écrire vos réglages à la main : hyprterm.lua, à côté.",
        );
        let text = format!("{header}\nreturn {}\n", lua_value(&self.settings, 0));
        let tmp = dir.join("settings.lua.new");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, dir.join(SETTINGS_FILE))
    }

    /// Les réglages, vérifiés, et ce qui n'allait pas.
    pub fn config(&self) -> (Config, Vec<String>) {
        let m = self.merged();
        let d = defaults();
        let mut errors = self.errors.clone();
        let mut top = Map::new();
        for k in GLOBAL {
            let v = valid(k, m.get(k.name), k.name, &mut errors);
            top.insert(k.name.into(), v.unwrap_or_else(|| d[k.name].clone()));
        }
        let empty = Map::new();
        let map = |k: &str| m.get(k).and_then(Value::as_object).unwrap_or(&empty);
        for k in m.as_object().unwrap_or(&empty).keys() {
            if !["shortcuts", "plugins", "profiles"].contains(&k.as_str())
                && !GLOBAL.iter().any(|g| g.name == k)
            {
                errors.push(hyprdesk_i18n::tr!("réglage inconnu : {k}", k = k));
            }
        }
        let default = profile(
            DEFAULT,
            map("profiles").get(DEFAULT),
            &d["profiles"][DEFAULT],
            &mut errors,
        );
        let mut profiles = BTreeMap::new();
        for (name, v) in map("profiles") {
            let p = if name == DEFAULT {
                default.clone()
            } else {
                profile(name, Some(v), &default, &mut errors)
            };
            profiles.insert(name.clone(), read_profile(name, &p));
        }
        let shortcuts = map("shortcuts")
            .iter()
            .filter_map(|(k, v)| {
                let l = match v {
                    Value::Bool(false) => Vec::new(),
                    Value::String(s) if s.is_empty() => Vec::new(),
                    Value::String(s) => vec![s.clone()],
                    Value::Array(a) => a
                        .iter()
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect(),
                    _ => {
                        errors.push(hyprdesk_i18n::tr!("raccourci illisible : {k}", k = k));
                        return None;
                    }
                };
                Some((k.clone(), l))
            })
            .collect();
        let plugins = map("plugins")
            .iter()
            .filter_map(|(k, v)| {
                let o = v.as_object()?;
                Some((
                    k.clone(),
                    o.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                ))
            })
            .collect();
        let flag = |k: &str| top[k].as_bool().unwrap_or(true);
        let string = |k: &str| top[k].as_str().unwrap_or_default().to_owned();
        let mut default_profile = string("default_profile");
        if !profiles.contains_key(&default_profile) {
            errors.push(hyprdesk_i18n::tr!(
                "profil de départ absent : {p}",
                p = default_profile
            ));
            default_profile = DEFAULT.into();
        }
        let config = Config {
            default_profile,
            completion: flag("completion"),
            ghost: flag("ghost"),
            shell_integration: flag("shell_integration"),
            focus_follows_mouse: flag("focus_follows_mouse"),
            confirm_close: flag("confirm_close"),
            remote_control: match string("remote_control").as_str() {
                "on" => Remote::On,
                "password" => Remote::Password,
                _ => Remote::Off,
            },
            shortcuts,
            plugins,
            profiles,
        };
        (config, errors)
    }
}

/// Valeur d'un réglage, si elle a la bonne forme.
fn valid(k: &Key, v: Option<&Value>, name: &str, errors: &mut Vec<String>) -> Option<Value> {
    let v = v?;
    match check(k.kind, v) {
        Ok(v) => Some(v),
        Err(e) => {
            errors.push(format!("{name} : {e}"));
            None
        }
    }
}

fn profile(name: &str, v: Option<&Value>, parent: &Value, errors: &mut Vec<String>) -> Value {
    let mut out = parent.clone();
    let Some(v) = v else { return out };
    for k in PROFILE {
        if let Some(x) = valid(k, v.get(k.name), &format!("{name}.{}", k.name), errors) {
            out[k.name] = x;
        }
    }
    if let Some(a) = v.get("ansi") {
        let colors = a.as_array().filter(|a| {
            a.len() <= 16
                && a.iter()
                    .all(|c| c.as_str().is_some_and(|s| color(s).is_some()))
        });
        match colors {
            Some(a) => out["ansi"] = json!(a),
            None => errors.push(format!(
                "{name}.ansi : {}",
                tr("au plus 16 couleurs « #rrggbb »")
            )),
        }
    }
    out
}

fn read_profile(name: &str, v: &Value) -> Profile {
    let string = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    let number = |k: &str| v[k].as_f64().unwrap_or_default() as f32;
    let rgb = |k: &str| string(k).and_then(color);
    Profile {
        name: name.to_owned(),
        font: string("font").map(str::to_owned),
        size: Some(number("size")).filter(|s| *s >= 1.0),
        line_height: number("line_height"),
        padding: number("padding"),
        opacity: number("opacity"),
        follow_theme: v["follow_theme"] == true,
        foreground: rgb("foreground"),
        background: rgb("background"),
        cursor_color: rgb("cursor_color"),
        ansi: v["ansi"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().and_then(color))
            .collect(),
        cursor: match string("cursor") {
            Some("beam") => CursorShape::Beam,
            Some("underline") => CursorShape::Underline,
            _ => CursorShape::Block,
        },
        scrollback: v["scrollback"].as_f64().unwrap_or(10_000.0) as usize,
        command: v["command"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect(),
        cwd: string("cwd").map(expand_home),
        hold: string("on_exit") == Some("hold"),
        bell: v["bell"] == true,
        scroll_on_output: v["scroll_on_output"] == true,
    }
}

fn expand_home(s: &str) -> PathBuf {
    match (s.strip_prefix('~'), std::env::home_dir()) {
        (Some(""), Some(h)) => h,
        (Some(r), Some(h)) if r.starts_with('/') => h.join(&r[1..]),
        _ => PathBuf::from(s),
    }
}

/// `#rrggbb` ou `rrggbb`.
pub fn color(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#').unwrap_or(s);
    (h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(h, 16).ok())
        .flatten()
}

/// La valeur a-t-elle la forme attendue ? Rendue normalisée.
pub fn check(kind: Kind, v: &Value) -> Result<Value, String> {
    match kind {
        Kind::Bool => v
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| tr("vrai ou faux attendu").to_owned()),
        Kind::Number(min, max, _) => v
            .as_f64()
            .filter(|n| (min..=max).contains(n))
            .map(number)
            .ok_or_else(|| hyprdesk_i18n::tr!("nombre de {a} à {b} attendu", a = min, b = max)),
        Kind::Text => v
            .as_str()
            .filter(|s| !s.contains('\0'))
            .map(|s| json!(s))
            .ok_or_else(|| tr("texte attendu").to_owned()),
        Kind::Color => v
            .as_str()
            .filter(|s| s.is_empty() || color(s).is_some())
            .map(|s| json!(s))
            .ok_or_else(|| tr("couleur « #rrggbb » attendue").to_owned()),
        Kind::Choice(list) => v
            .as_str()
            .filter(|s| list.iter().any(|(k, _)| k == s))
            .map(|s| json!(s))
            .ok_or_else(|| {
                let l: Vec<_> = list.iter().map(|(k, _)| *k).collect();
                hyprdesk_i18n::tr!("une valeur parmi {l} attendue", l = l.join(", "))
            }),
        Kind::Command => match v {
            Value::String(s) => Ok(json!(words(s))),
            Value::Array(a)
                if a.iter()
                    .all(|s| s.as_str().is_some_and(|s| !s.contains('\0'))) =>
            {
                Ok(v.clone())
            }
            // La table Lua vide.
            Value::Object(o) if o.is_empty() => Ok(json!([])),
            _ => Err(tr("programme et arguments attendus").to_owned()),
        },
    }
}

/// Entier quand c'en est un : `14`, pas `14.0`.
pub fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        json!(n as i64)
    } else {
        json!((n * 1000.0).round() / 1000.0)
    }
}

/// Valeur écrite en ligne de commande (`hyprterm config set`).
pub fn parse_value(kind: Option<Kind>, s: &str) -> Result<Value, String> {
    let v = match kind {
        Some(Kind::Bool) => match s {
            "true" | "on" | "yes" | "1" => json!(true),
            "false" | "off" | "no" | "0" => json!(false),
            _ => json!(s),
        },
        Some(Kind::Number(..)) => s.parse::<f64>().map_or(json!(s), number),
        Some(_) => json!(s),
        // Option de plugin, raccourci, couleurs : JSON, sinon texte.
        None => serde_json::from_str(s).unwrap_or_else(|_| json!(s)),
    };
    match kind {
        Some(k) => check(k, &v),
        None => Ok(v),
    }
}

/// Découpe une ligne en mots, guillemets compris (pas d'expansion).
pub fn words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut open, mut quote) = (Vec::new(), String::new(), false, None);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"') | None, '\\') => {
                cur.extend(it.next());
                open = true;
            }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                open = true;
            }
            (None, c) if c.is_whitespace() => {
                if open {
                    out.push(std::mem::take(&mut cur));
                    open = false;
                }
            }
            (None, c) => {
                cur.push(c);
                open = true;
            }
        }
    }
    if open {
        out.push(cur);
    }
    out
}

/// L'inverse de [`words`], pour un champ de saisie.
pub fn join_words(list: &[String]) -> String {
    list.iter()
        .map(|w| {
            let plain =
                !w.is_empty() && !w.chars().any(|c| c.is_whitespace() || "'\"\\".contains(c));
            if plain {
                w.clone()
            } else {
                format!("\"{}\"", w.replace('\\', "\\\\").replace('"', "\\\""))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Une valeur JSON en Lua.
fn lua_value(v: &Value, depth: usize) -> String {
    let pad = "    ".repeat(depth + 1);
    let end = "    ".repeat(depth);
    match v {
        Value::Null => "nil".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => lua_string(s),
        Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => {
            let l: Vec<_> = a.iter().map(|x| lua_value(x, depth)).collect();
            format!("{{ {} }}", l.join(", ")).replace("{  }", "{}")
        }
        Value::Array(a) => {
            let l: String = a
                .iter()
                .map(|x| format!("{pad}{},\n", lua_value(x, depth + 1)))
                .collect();
            format!("{{\n{l}{end}}}")
        }
        Value::Object(o) if o.is_empty() => "{}".into(),
        Value::Object(o) => {
            let l: String = o
                .iter()
                .map(|(k, v)| format!("{pad}{} = {},\n", lua_key(k), lua_value(v, depth + 1)))
                .collect();
            format!("{{\n{l}{end}}}")
        }
    }
}

fn lua_key(k: &str) -> String {
    const RESERVED: &[&str] = &[
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if",
        "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    ];
    let name = k
        .chars()
        .enumerate()
        .all(|(i, c)| c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()));
    if name && !k.is_empty() && !RESERVED.contains(&k) {
        k.to_owned()
    } else {
        format!("[{}]", lua_string(k))
    }
}

fn lua_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hyprterm-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn valeurs_de_depart() {
        let (c, errors) = Store::load(None, None).config();
        assert!(errors.is_empty(), "{errors:?}");
        let p = c.profile(None);
        assert_eq!((p.name.as_str(), p.scrollback), (DEFAULT, 10_000));
        assert!(p.follow_theme && p.font.is_none() && p.size.is_none());
        assert_eq!(c.remote_control, Remote::Off);
        // Le schéma et les valeurs de départ disent les mêmes noms.
        let d = defaults();
        for k in GLOBAL {
            assert!(check(k.kind, &d[k.name]).is_ok(), "{}", k.name);
        }
        for k in PROFILE {
            assert!(
                check(k.kind, &d["profiles"][DEFAULT][k.name]).is_ok(),
                "{}",
                k.name
            );
        }
    }

    #[test]
    fn couches_et_heritage() {
        let d = folder("couches");
        std::fs::write(
            d.join(USER_FILE),
            r##"return {
                default_profile = "Nuit",
                profiles = {
                    default = { size = 13, scrollback = 500 },
                    Nuit = { background = "#101010", command = "ssh -t nas 'ls -l'" },
                },
                shortcuts = { new_tab = "ctrl+alt+t", zoom = false },
                plugins = { ["notify-done"] = { after = 30 } },
            }"##,
        )
        .unwrap();
        let mut s = Store::load(Some(d.clone()), None);
        let (c, errors) = s.config();
        assert!(errors.is_empty(), "{errors:?}");
        let p = c.profile(None);
        assert_eq!(p.name, "Nuit");
        assert_eq!((p.size, p.scrollback), (Some(13.0), 500));
        assert_eq!(p.background, Some(0x101010));
        assert_eq!(p.command, ["ssh", "-t", "nas", "ls -l"]);
        assert_eq!(c.shortcuts["new_tab"], ["ctrl+alt+t"]);
        assert!(c.shortcuts["zoom"].is_empty());
        assert_eq!(c.plugins["notify-done"]["after"], 30);

        // Les préférences passent par-dessus, sans toucher au fichier.
        let size = Setting::parse("profile.Nuit.size").unwrap();
        assert_eq!(s.origin(&size), Origin::Default);
        assert_eq!(s.get(&size), Some(json!(13)));
        s.set(&size, json!(20));
        s.set(&Setting::parse("ghost").unwrap(), json!(false));
        s.add_profile("Été \"1\"", None);
        s.save().unwrap();
        let mut s = Store::load(Some(d.clone()), None);
        let (c, errors) = s.config();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(c.profile(None).size, Some(20.0));
        assert!(!c.ghost);
        assert!(c.profiles.contains_key("Été \"1\""));
        assert_eq!(s.origin(&size), Origin::Settings);
        s.unset(&size);
        assert_eq!(s.config().0.profile(None).size, Some(13.0));
        assert!(!s.remove_profile("Nuit"), "écrit à la main");
        assert!(s.remove_profile("Été \"1\""));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn erreurs_signalees_sans_rien_casser() {
        let d = folder("erreurs");
        std::fs::write(
            d.join(USER_FILE),
            "return { ghost = 3, inconnu = 1, default_profile = 'x',
                      profiles = { default = { size = 900, cursor = 'rond', ansi = { 'rouge' } } } }",
        )
        .unwrap();
        let (c, errors) = Store::load(Some(d.clone()), None).config();
        assert_eq!(errors.len(), 6, "{errors:#?}");
        assert!(c.ghost);
        assert_eq!(c.profile(None).size, None);
        std::fs::write(d.join(USER_FILE), "return {").unwrap();
        let (c, errors) = Store::load(Some(d.clone()), None).config();
        assert_eq!(errors.len(), 1);
        assert!(c.completion);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn anciennes_options_reprises() {
        let d = folder("anciennes");
        let old = d.join("options.json");
        std::fs::write(&old, r#"{"completion":false,"ghost":true}"#).unwrap();
        let mut s = Store::load(Some(d.clone()), Some(&old));
        assert!(!s.config().0.completion);
        s.set(&Setting::Global("completion".into()), json!(true));
        assert!(s.config().0.completion);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ligne_de_commande() {
        assert!(Setting::parse("nimporte").is_err());
        assert!(Setting::parse("profile.x.nimporte").is_err());
        assert_eq!(
            Setting::parse("profile.a.b.size"),
            Ok(Setting::Profile("a.b".into(), "size".into()))
        );
        let k = |p: &str| Setting::parse(p).unwrap().kind();
        assert_eq!(parse_value(k("ghost"), "off"), Ok(json!(false)));
        assert!(parse_value(k("ghost"), "peut-être").is_err());
        assert_eq!(
            parse_value(k("profile.default.opacity"), "0.85"),
            Ok(json!(0.85))
        );
        assert!(parse_value(k("profile.default.opacity"), "7").is_err());
        assert!(parse_value(k("profile.default.background"), "bleu").is_err());
        assert_eq!(parse_value(None, "30"), Ok(json!(30)));
        assert_eq!(words(r#"a "b c" d\ e '' "#), ["a", "b c", "d e", ""]);
        let l = words(r#"sh -c "echo \"x\"""#);
        assert_eq!(words(&join_words(&l)), l);
    }
}
