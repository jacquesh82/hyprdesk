//! Raccourcis de hyprdesk face à ceux de hyprland.lua (MLG-40) : où chacun
//! agit, ce que hyprdesk prend à hyprland.lua, et les conflits — deux
//! actions de hyprdesk sur la même combinaison, une combinaison déjà prise
//! par hyprland.lua, une combinaison `submap_universal` qui agirait en double
//! bureau affiché.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::config::Keys;
use crate::hypr::{LOCK_KEY_DEFAULT, MEDIA_KEYS, parse_combo};

/// Où agit un raccourci de hyprdesk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Hors plein bureau et bureau affiché (submap « hyprdesk »).
    Everywhere,
    /// Hors plein bureau seulement.
    Outside,
    /// Bureau affiché seulement : les raccourcis de Hyprland y sont suspendus.
    Desktop,
}

impl Scope {
    pub fn outside(self) -> bool {
        self != Scope::Desktop
    }
    pub fn desktop(self) -> bool {
        self != Scope::Outside
    }
    fn overlaps(self, o: Scope) -> bool {
        (self.outside() && o.outside()) || (self.desktop() && o.desktop())
    }
    pub fn label(self) -> &'static str {
        match self {
            Scope::Everywhere => "partout",
            Scope::Outside => "hors plein bureau",
            Scope::Desktop => "bureau affiché",
        }
    }
}

/// Une action de hyprdesk et sa combinaison.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    /// Identifiant unique (« switch-back »).
    pub id: &'static str,
    /// Clé de configuration (`keys.switch`).
    pub key: &'static str,
    /// Libellé, en français : traduit à l'affichage.
    pub label: &'static str,
    pub combo: String,
    pub scope: Scope,
}

/// Libellés des actions (catalogue anglais vérifié par `libelles_traduits`).
pub const LABELS: &[&str] = &[
    "Changer de mode (no-desktop → launcher-only → full-desktop)",
    "launcher-only (lanceur seul)",
    "no-desktop (masquer)",
    "Ouvrir les réglages",
    "Verrouiller la session",
    "Sortie de secours (bureau affiché)",
    "Fenêtres (Alt+Tab)",
    "Fenêtres, en arrière",
    "Lanceur d'applications",
    "Lanceur d'applications (plein bureau)",
    "Vue d'ensemble des fenêtres",
    "Ouvrir LYRA (assistant IA)",
    "partout",
    "hors plein bureau",
    "bureau affiché",
];

/// Libellés des raccourcis de focus, un par surface du shell (HIG ENT-02) :
/// barre, dock, centre de notifications, volet des Réglages.
pub const FOCUS_LABELS: &[&str] = &[
    "Clavier à la barre",
    "Clavier au dock",
    "Clavier au centre de notifications",
    "Clavier aux Réglages",
];

/// Libellés des boîtes de dialogue du shell : « Forcer à quitter » (HIG ENT-10).
pub const DIALOG_LABELS: &[&str] = &["Forcer une application à quitter"];

/// Libellé du raccourci de l'Exposé (MLG-363).
pub const EXPOSE_LABEL: &str = "Exposé : les fenêtres de l'espace en vignettes";

/// Libellé du raccourci du visualiseur de caractères (MLG-365).
pub const CHARACTERS_LABEL: &str = "Emoji et symboles";

/// Libellé du raccourci des fichiers (MLG-441) : HyprFiles, sinon le
/// gestionnaire choisi dans Réglages → Applications.
pub const FILES_LABEL: &str = "Ouvrir les fichiers (HyprFiles)";

/// Libellé du raccourci du terminal (MLG-454) : le terminal choisi dans
/// Réglages → Applications (HyprTerm, kitty…).
pub const TERMINAL_LABEL: &str = "Ouvrir un terminal";

/// Libellé du raccourci du moniteur système (MLG-524) : HyprPerf.
pub const PERFMON_LABEL: &str = "Moniteur système (HyprPerf)";

/// Libellé du raccourci de l'accès clavier complet (HIG ENT-01).
pub const ACCESS_LABEL: &str = "Accès clavier complet";

/// Combinaison comparable : (masque des modificateurs, touche en minuscules).
pub fn norm(combo: &str) -> Option<(u32, String)> {
    parse_combo(combo)
}

fn same(a: &str, b: &str) -> bool {
    match (norm(a), norm(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Les raccourcis de hyprdesk, dans l'ordre des Réglages.
pub fn actions(k: &Keys) -> Vec<Action> {
    let mut v = Vec::new();
    let mut push = |id, key, label, combo: &str, scope| {
        let combo = combo.trim();
        if !combo.is_empty() {
            v.push(Action {
                id,
                key,
                label,
                combo: combo.to_string(),
                scope,
            });
        }
    };
    use Scope::*;
    push("toggle", "keys.toggle", LABELS[0], &k.toggle, Everywhere);
    push(
        "launcher",
        "keys.launcher",
        LABELS[1],
        &k.launcher,
        Everywhere,
    );
    push("hide", "keys.hide", LABELS[2], &k.hide, Everywhere);
    push(
        "settings",
        "keys.settings",
        LABELS[3],
        &k.settings,
        Everywhere,
    );
    if k.search_desktop.trim().is_empty() {
        push("search", "keys.search", LABELS[8], &k.search, Everywhere);
    } else {
        push("search", "keys.search", LABELS[8], &k.search, Outside);
        push(
            "search-desktop",
            "keys.search_desktop",
            LABELS[9],
            &k.search_desktop,
            Desktop,
        );
    }
    push("switch", "keys.switch", LABELS[6], &k.switch, Everywhere);
    let back = crate::switcher::with_shift(&k.switch).unwrap_or_default();
    push("switch-back", "keys.switch", LABELS[7], &back, Everywhere);
    push(
        "overview",
        "keys.overview",
        LABELS[10],
        &k.overview,
        Everywhere,
    );
    push("expose", "keys.expose", EXPOSE_LABEL, &k.expose, Everywhere);
    push(
        "characters",
        "keys.characters",
        CHARACTERS_LABEL,
        &k.characters,
        Everywhere,
    );
    // Les fichiers (MLG-441) : HyprFiles s'ouvre partout, sans changer de mode.
    push("files", "keys.files", FILES_LABEL, &k.files, Everywhere);
    // Le terminal (MLG-454) : celui choisi, partout, sans changer de mode.
    push(
        "terminal",
        "keys.terminal",
        TERMINAL_LABEL,
        &k.terminal,
        Everywhere,
    );
    // Le moniteur système (MLG-524) : HyprPerf, partout.
    push(
        "perfmon",
        "keys.perfmon",
        PERFMON_LABEL,
        &k.perfmon,
        Everywhere,
    );
    push(
        "assistant",
        "keys.assistant",
        LABELS[11],
        &k.assistant,
        Everywhere,
    );
    // Un raccourci par surface du shell (HIG ENT-02). Aucun ne bascule de
    // mode ni ne referme : le clavier va à la surface, qui le garde ou le rend.
    push(
        "focus-bar",
        "keys.focus_bar",
        FOCUS_LABELS[0],
        &k.focus_bar,
        Everywhere,
    );
    push(
        "focus-dock",
        "keys.focus_dock",
        FOCUS_LABELS[1],
        &k.focus_dock,
        Everywhere,
    );
    push(
        "focus-notifications",
        "keys.focus_notifications",
        FOCUS_LABELS[2],
        &k.focus_notifications,
        Everywhere,
    );
    push(
        "focus-settings",
        "keys.focus_settings",
        FOCUS_LABELS[3],
        &k.focus_settings,
        Everywhere,
    );
    // Forcer une application à quitter (HIG ENT-10) : la boîte s'ouvre partout,
    // le mode du bureau ne change pas.
    push(
        "force-quit",
        "keys.force_quit",
        DIALOG_LABELS[0],
        &k.force_quit,
        Everywhere,
    );
    // Accès clavier complet (HIG ENT-01) : bascule partout, sans changer de
    // mode ; l'affichage à l'écran dit le nouvel état.
    push(
        "keyboard-access",
        "keys.keyboard_access",
        ACCESS_LABEL,
        &k.keyboard_access,
        Everywhere,
    );
    // Verrouillage non réglé : celui de hyprland.lua hors du bureau, celui
    // de hyprdesk bureau affiché (même combinaison).
    if k.lock.trim().is_empty() {
        push("lock", "keys.lock", LABELS[4], LOCK_KEY_DEFAULT, Desktop);
    } else {
        push("lock", "keys.lock", LABELS[4], &k.lock, Everywhere);
    }
    push("leave", "keys.leave", LABELS[5], &k.leave, Desktop);
    v
}

/// Raccourci de Hyprland qui n'est pas à hyprdesk (hors submap).
#[derive(Debug, Clone, PartialEq)]
pub struct Foreign {
    pub combo: (u32, String),
    /// `submap_universal` : actif aussi bureau affiché.
    pub universal: bool,
    /// Dispatcher (`exec_cmd`).
    pub what: String,
}

pub fn foreign(binds: &Value) -> Vec<Foreign> {
    binds
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["submap"].as_str().unwrap_or("").is_empty())
        .filter(|b| {
            !b["description"]
                .as_str()
                .unwrap_or("")
                .starts_with("hyprdesk")
        })
        .filter_map(|b| {
            let mask = b["modmask"].as_u64()? as u32;
            // Posé par code (`code:10`) : `key` vide, `keycode` renseigné.
            let key = crate::hypr::bind_key(b)?;
            Some(Foreign {
                combo: (mask, key),
                universal: matches!(&b["submap_universal"], Value::Bool(true))
                    || b["submap_universal"].as_str() == Some("true"),
                what: b["dispatcher"]
                    .as_str()
                    .unwrap_or("?")
                    .replace("HL.Dispatcher(", "")
                    .replace(')', ""),
            })
        })
        .collect()
}

/// Un `hl.bind` lu dans hyprland.lua : sa ligne et ce qu'il lance.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceBind {
    pub combo: (u32, String),
    /// Numéro de ligne (à partir de 1).
    pub line: usize,
    /// La commande lancée (`rofi -show drun`), sinon le dispatcher (`window.float`).
    pub action: String,
    /// L'appel entier, sans espaces ni préfixe `hl.dsp.`, guillemets doubles
    /// (`focus({workspace="previous"})`) : de quoi reconnaître une action.
    pub call: String,
    /// Fichier lu (`hyprland.lua`, `binds.lua`).
    pub file: String,
}

/// Appel comparable : sans espaces, sans `hl.dsp.`, guillemets doubles.
pub fn call_key(call: &str) -> String {
    call.trim()
        .trim_start_matches("hl.dsp.")
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '\'' { '"' } else { c })
        .collect()
}

/// Coupe `s` sur `sep` hors des chaînes et des parenthèses.
fn split_top(s: &str, sep: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quote, mut depth) = (None::<char>, 0i32);
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '{' | '[') => depth += 1,
            (None, ')' | '}' | ']') => depth -= 1,
            (None, _) if depth == 0 && s[i..].starts_with(sep) => {
                out.push(std::mem::take(&mut cur));
                for _ in 1..sep.len() {
                    it.next();
                }
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out
}

/// Concaténation de chaînes et de locales connues (`mainMod .. " + R"`).
fn eval(expr: &str, vars: &BTreeMap<String, String>) -> Option<String> {
    let mut out = String::new();
    for part in split_top(expr, "..") {
        let p = part.trim();
        let quoted = p
            .strip_prefix('"')
            .and_then(|p| p.strip_suffix('"'))
            .or_else(|| p.strip_prefix('\'').and_then(|p| p.strip_suffix('\'')));
        // `os.getenv("HOME")` (binds.lua généré : `local HOME = os.getenv("HOME")`).
        let env = p
            .strip_prefix("os.getenv(")
            .and_then(|r| r.strip_suffix(')'))
            .map(|r| r.trim().trim_matches(|c| c == '"' || c == '\''));
        match (quoted, env) {
            (Some(s), _) => out += s,
            (None, Some(name)) => out += &std::env::var(name).ok()?,
            (None, None) => out += vars.get(p)?,
        }
    }
    Some(out)
}

/// Contenu de la parenthèse ouverte au début de `s` (`(a, b(c)) …` → `a, b(c)`).
fn paren(s: &str) -> Option<&str> {
    let s = s.strip_prefix('(')?;
    let (mut quote, mut depth) = (None::<char>, 0i32);
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => return Some(&s[..i]),
            (None, ')') => depth -= 1,
            _ => {}
        }
    }
    None
}

pub fn parse_source(src: &str) -> Vec<SourceBind> {
    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    let mut out = Vec::new();
    for (n, line) in src.lines().enumerate() {
        let l = line.trim();
        if l.starts_with("--") {
            continue;
        }
        if let Some(rest) = l.strip_prefix("local ")
            && let Some((name, value)) = rest.split_once('=')
            && !name.contains(',')
        {
            if let Some(v) = eval(value.trim(), &vars) {
                vars.insert(name.trim().to_string(), v);
            }
            continue;
        }
        let Some(i) = l.find("hl.bind(") else {
            continue;
        };
        let args = split_top(&l[i + "hl.bind(".len()..], ",");
        let Some(combo) = args.first().and_then(|a| eval(a, &vars)) else {
            continue;
        };
        let Some(combo) = norm(&combo) else {
            continue;
        };
        let call = args.get(1).map(|a| a.trim()).unwrap_or("");
        let action = if let Some(inner) = call
            .strip_prefix("hl.dsp.exec_cmd")
            .and_then(|c| paren(c.trim_start()))
        {
            eval(inner, &vars).unwrap_or_else(|| inner.trim().to_string())
        } else if call.starts_with("function") {
            "function".to_string()
        } else {
            call.trim_start_matches("hl.dsp.")
                .split('(')
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        };
        out.push(SourceBind {
            combo,
            line: n + 1,
            action,
            call: call_key(call),
            file: crate::compositeur::fichier().into(),
        });
    }
    out
}

/// Modules chargés par `require("…")` dans un fichier Lua (lignes non
/// commentées), dans l'ordre : `ui/init`, `binds`.
pub(crate) fn requires(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        // Sans le commentaire de fin de ligne.
        let mut l = line.split("--").next().unwrap_or("").trim();
        while let Some(i) = l.find("require") {
            l = l[i + "require".len()..].trim_start();
            let l2 = l.strip_prefix('(').map(str::trim_start).unwrap_or(l);
            let Some(q) = l2.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                continue;
            };
            let rest = &l2[1..];
            if let Some(end) = rest.find(q) {
                let name = &rest[..end];
                if !name.is_empty() && !out.iter().any(|o| o == name) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// Fichier d'un module Lua (`ui/init`, `ui.binds`) : `<dir>/ui/init.lua`,
/// sinon `<dir>/ui/init/init.lua`. Chemin relatif à `dir`.
pub(crate) fn module_file(dir: &Path, name: &str) -> Option<String> {
    let base = name.replace('.', "/");
    [format!("{base}.lua"), format!("{base}/init.lua")]
        .into_iter()
        .find(|f| dir.join(f).is_file())
}

/// Raccourcis de hyprland.lua, de binds.lua et des modules que hyprland.lua
/// charge par `require` (`ui/binds.lua` d'un outil tiers : MLG-209), dans
/// l'ordre de chargement (dossier de la config de hyprdesk ; MLG-111).
pub fn load_source(config_path: &Path) -> Vec<SourceBind> {
    if crate::declarations::ici() {
        return crate::declarations::raccourcis::sources();
    }
    let dir = config_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut todo: Vec<String> = vec![crate::compositeur::fichier().into()];
    // binds.lua est lu même si hyprland.lua ne le charge pas (encore).
    let mut binds_pending = true;
    while let Some(file) = todo.pop() {
        if seen.contains(&file) || seen.len() > 64 {
            continue;
        }
        seen.push(file.clone());
        if file == crate::binds_file::FILE {
            binds_pending = false;
        }
        let Ok(src) = std::fs::read_to_string(dir.join(&file)) else {
            continue;
        };
        out.extend(parse_source(&src).into_iter().map(|mut b| {
            b.file = file.clone();
            b
        }));
        // En pile : le premier require est lu juste après ce fichier.
        let mut next: Vec<String> = requires(&src)
            .iter()
            .filter_map(|m| module_file(&dir, m))
            .filter(|f| !seen.contains(f))
            .collect();
        next.reverse();
        todo.extend(next);
        if todo.is_empty() && binds_pending {
            binds_pending = false;
            todo.push(crate::binds_file::FILE.to_string());
        }
    }
    out
}

/// Ce qui tient une combinaison dans hyprland.lua (ou binds.lua).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Holder {
    pub what: String,
    pub line: Option<usize>,
    /// Fichier ; vide : lié dans Hyprland, lu dans aucun fichier.
    pub file: String,
}

impl Holder {
    /// « rofi -show drun » (hyprland.lua, ligne 232)
    pub fn describe(&self) -> String {
        let what = if self.what == "function" {
            crate::i18n::tr("une fonction Lua")
        } else {
            self.what.as_str()
        };
        // Lié dans Hyprland mais lu dans aucun fichier (MLG-206) : ne pas
        // accuser hyprland.lua, dire comment s'en défaire.
        if self.file.is_empty() && self.line.is_none() {
            return crate::tr!(
                "« {what} » (introuvable dans hyprland.lua et binds.lua : sans doute posé à chaud, `hyprctl reload` l'enlève)",
                what = what
            );
        }
        let file = self.file.as_str();
        match self.line {
            Some(n) => crate::tr!("« {what} » ({f}, ligne {n})", what = what, f = file, n = n),
            None => crate::tr!("« {what} » ({f})", what = what, f = file),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Même combinaison qu'une autre action de hyprdesk (son libellé) :
    /// celle-ci n'est pas posée.
    Duplicate(&'static str),
    /// Liée dans hyprland.lua : hyprdesk ne la pose que bureau affiché.
    Hyprland(Holder),
    /// Liée dans hyprland.lua avec `submap_universal` : elle y agit partout,
    /// hyprdesk ne la pose pas (sinon, bureau affiché, les deux agiraient).
    Universal(Holder),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub action: Action,
    pub kind: Kind,
}

impl Issue {
    pub fn holder(&self) -> Option<&Holder> {
        match &self.kind {
            Kind::Hyprland(h) | Kind::Universal(h) => Some(h),
            Kind::Duplicate(_) => None,
        }
    }

    pub fn message(&self) -> String {
        let k = &self.action.combo;
        let label = crate::i18n::tr(self.action.label);
        match &self.kind {
            Kind::Duplicate(other) => crate::tr!(
                "{k} sert déjà à « {other} » : « {label} » n'est pas installé. Choisissez une autre combinaison.",
                k = k,
                other = crate::i18n::tr(other),
                label = label
            ),
            Kind::Hyprland(h) => crate::tr!(
                "{k} est déjà lié à {h} : « {label} » n'agit que bureau affiché, là où les raccourcis de Hyprland sont suspendus.",
                k = k,
                h = h.describe(),
                label = label
            ),
            Kind::Universal(h) => crate::tr!(
                "{k} est lié à {h} avec submap_universal, qui agit aussi bureau affiché : « {label} » n'est installé nulle part.",
                k = k,
                h = h.describe(),
                label = label
            ),
        }
    }
}

/// Une combinaison de hyprland.lua prise par hyprdesk, ou laissée à
/// hyprland.lua hors plein bureau (lanceur non unifié).
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub action: Action,
    pub holder: Holder,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub issues: Vec<Issue>,
    /// Prises à hyprland.lua (`keys.take`, verrouillage réglé, lanceur unifié).
    pub taken: Vec<Held>,
    /// Laissées à hyprland.lua hors plein bureau.
    pub left: Vec<Held>,
    /// Raccourcis de Hyprland `submap_universal`, lisibles.
    pub universal: Vec<String>,
    /// Essentiels de fenêtres, de workspaces et d'écrans (MLG-109).
    pub essentials: Vec<crate::essentials::Line>,
    /// Raccourcis de Hyprland (hors hyprdesk), par rubrique.
    pub hyprland: Vec<crate::essentials::Listed>,
    /// Raccourcis personnels en conflit (MLG-445) : indice dans
    /// `keys.custom`, et ce qui les gêne.
    pub custom: Vec<(usize, Kind)>,
}

impl Report {
    /// Conflit sur une clé de configuration (`keys.search`).
    pub fn issue_for(&self, key: &str) -> Option<&Issue> {
        self.issues.iter().find(|i| i.action.key == key)
    }

    /// Conflit du raccourci personnel `i` (MLG-445) : ce qu'il en reste.
    pub fn custom_issue(&self, keys: &Keys, i: usize) -> Option<String> {
        let (_, kind) = self.custom.iter().find(|(n, _)| *n == i)?;
        let c = keys.custom.get(i)?;
        let k = c.combo.as_str();
        Some(match kind {
            Kind::Duplicate(other) => crate::tr!(
                "{k} sert déjà à « {other} » : ce raccourci n'est pas installé. Choisissez une autre combinaison.",
                k = k,
                other = crate::i18n::tr(other)
            ),
            Kind::Hyprland(h) => crate::tr!(
                "{k} est déjà lié à {h} : ce raccourci n'agit que bureau affiché. « Capturer » puis « Remplacer » le prend.",
                k = k,
                h = h.describe()
            ),
            Kind::Universal(h) => crate::tr!(
                "{k} est lié à {h} avec submap_universal : ce raccourci n'est installé nulle part.",
                k = k,
                h = h.describe()
            ),
        })
    }
}

/// Ce que l'installation des raccourcis en déduit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// Combinaisons déliées de hyprland.lua avant de poser celles de hyprdesk.
    pub take: Vec<String>,
    skip_outside: Vec<(u32, String)>,
    skip_desktop: Vec<(u32, String)>,
    /// Actions en doublon : non posées.
    dropped: Vec<&'static str>,
    /// Essentiels résolus : ceux qui s'installent sont posés par hyprdesk.
    pub essentials: Vec<crate::essentials::Line>,
    /// Raccourcis personnels (MLG-445), dans l'ordre de `keys.custom` : posé
    /// hors plein bureau, posé bureau affiché. Absent : posé partout.
    custom: Vec<(bool, bool)>,
}

impl Plan {
    /// Le raccourci `combo` de l'action `id` se pose hors plein bureau.
    pub fn outside(&self, id: &str, combo: &str) -> bool {
        !combo.is_empty()
            && !self.dropped.contains(&id)
            && norm(combo).is_none_or(|n| !self.skip_outside.contains(&n))
    }
    /// … et bureau affiché.
    pub fn desktop(&self, id: &str, combo: &str) -> bool {
        !combo.is_empty()
            && !self.dropped.contains(&id)
            && norm(combo).is_none_or(|n| !self.skip_desktop.contains(&n))
    }
    /// Le raccourci personnel `i` se pose hors plein bureau…
    pub fn custom_outside(&self, i: usize) -> bool {
        self.custom.get(i).is_none_or(|c| c.0)
    }
    /// … et bureau affiché.
    pub fn custom_desktop(&self, i: usize) -> bool {
        self.custom.get(i).is_none_or(|c| c.1)
    }
    /// Pour les essais : combinaisons laissées à hyprland.lua hors du bureau.
    #[cfg(test)]
    pub fn skipping(combos: &[&str]) -> Self {
        Plan {
            skip_outside: combos.iter().filter_map(|c| norm(c)).collect(),
            ..Default::default()
        }
    }
}

/// Combinaisons que hyprdesk prend à hyprland.lua : `keys.take`, le
/// verrouillage réglé, le lanceur unifié — seulement celles d'une action
/// qui agit hors plein bureau.
pub fn wanted(keys: &Keys, unified: bool) -> Vec<String> {
    let acts = actions(keys);
    let mut v: Vec<String> = keys.take.clone();
    if !keys.lock.trim().is_empty() {
        v.push(keys.lock.trim().to_string());
    }
    if unified && !keys.search.trim().is_empty() {
        v.push(keys.search.trim().to_string());
    }
    let mut out: Vec<String> = Vec::new();
    for c in v {
        // Un raccourci personnel (MLG-445) agit partout : il prend aussi.
        let custom = keys.custom.iter().any(|k| !k.off && same(&k.combo, &c));
        if (custom || acts.iter().any(|a| a.scope.outside() && same(&a.combo, &c)))
            && !out.iter().any(|o| same(o, &c))
        {
            out.push(c);
        }
    }
    out
}

/// Analyse les raccourcis de hyprdesk face à ceux de Hyprland (`j/binds`)
/// et à hyprland.lua (lignes, commandes).
pub fn analyse(keys: &Keys, unified: bool, binds: &Value, source: &[SourceBind]) -> (Report, Plan) {
    let acts = actions(keys);
    let foreign = foreign(binds);
    let mut report = Report::default();
    let mut plan = Plan {
        take: wanted(keys, unified),
        ..Default::default()
    };
    let holder = |n: &(u32, String), f: Option<&Foreign>| -> Option<Holder> {
        match (source.iter().find(|s| &s.combo == n), f) {
            (Some(s), _) => Some(Holder {
                what: s.action.clone(),
                line: Some(s.line),
                file: s.file.clone(),
            }),
            (None, Some(f)) => Some(Holder {
                what: f.what.clone(),
                line: None,
                file: String::new(),
            }),
            _ => None,
        }
    };
    for (i, a) in acts.iter().enumerate() {
        let Some(n) = norm(&a.combo) else { continue };
        if let Some(b) = acts[..i].iter().find(|b| {
            !plan.dropped.contains(&b.id) && same(&b.combo, &a.combo) && b.scope.overlaps(a.scope)
        }) {
            plan.dropped.push(a.id);
            report.issues.push(Issue {
                action: a.clone(),
                kind: Kind::Duplicate(b.label),
            });
            continue;
        }
        let f = foreign.iter().find(|f| f.combo == n);
        if a.scope.outside() && plan.take.iter().any(|t| same(t, &a.combo)) {
            // Déjà déliée lors d'une installation précédente : hyprland.lua le dit encore.
            if let Some(h) = holder(&n, f) {
                report.taken.push(Held {
                    action: a.clone(),
                    holder: h,
                });
            }
            continue;
        }
        let Some(f) = f else { continue };
        // Bureau affiché seulement, face à un raccourci suspendu : aucun conflit.
        if !f.universal && !a.scope.outside() {
            continue;
        }
        let h = holder(&n, Some(f)).unwrap_or_default();
        if a.scope.outside() && !plan.skip_outside.contains(&n) {
            plan.skip_outside.push(n.clone());
        }
        if f.universal && a.scope.desktop() && !plan.skip_desktop.contains(&n) {
            plan.skip_desktop.push(n.clone());
        }
        if a.id == "search" && !unified && !f.universal {
            report.left.push(Held {
                action: a.clone(),
                holder: h,
            });
            continue;
        }
        report.issues.push(Issue {
            action: a.clone(),
            kind: if f.universal {
                Kind::Universal(h)
            } else {
                Kind::Hyprland(h)
            },
        });
    }
    // Raccourcis personnels (MLG-445) : partout, sauf sur une combinaison
    // déjà prise. Un raccourci de hyprdesk passe devant ; une ligne de
    // Hyprland les laisse bureau affiché, sauf prise par `keys.take`.
    for (i, c) in keys.custom.iter().enumerate() {
        let n = norm(&c.combo);
        let Some(n) = n.filter(|_| !c.off) else {
            plan.custom.push((false, false));
            continue;
        };
        let dup = acts
            .iter()
            .find(|b| !plan.dropped.contains(&b.id) && same(&b.combo, &c.combo))
            .map(|b| b.label)
            .or_else(|| {
                keys.custom[..i]
                    .iter()
                    .any(|o| !o.off && same(&o.combo, &c.combo))
                    .then_some(crate::custom_keys::LABEL)
            });
        if let Some(other) = dup {
            plan.custom.push((false, false));
            report.custom.push((i, Kind::Duplicate(other)));
            continue;
        }
        let f = foreign.iter().find(|f| f.combo == n);
        match f {
            Some(f) if !plan.take.iter().any(|t| same(t, &c.combo)) => {
                let h = holder(&n, Some(f)).unwrap_or_default();
                plan.custom.push((false, !f.universal));
                report.custom.push((
                    i,
                    if f.universal {
                        Kind::Universal(h)
                    } else {
                        Kind::Hyprland(h)
                    },
                ));
            }
            _ => plan.custom.push((true, true)),
        }
    }
    // Touches multimédia : celles de hyprland.lua gardent la main hors du
    // bureau ; marquées submap_universal, bureau affiché aussi (sinon une
    // capture d'écran partirait deux fois).
    for (k, _, _) in MEDIA_KEYS {
        let Some(n) = norm(k) else { continue };
        if let Some(f) = foreign.iter().find(|f| f.combo == n) {
            if !plan.skip_outside.contains(&n) {
                plan.skip_outside.push(n.clone());
            }
            if f.universal && !plan.skip_desktop.contains(&n) {
                plan.skip_desktop.push(n);
            }
        }
    }
    (report, plan)
}

/// L'action réglée par `key` (`keys.search`) partage sa combinaison avec
/// une autre action de hyprdesk : le libellé de celle-ci.
pub fn duplicate_of(keys: &Keys, unified: bool, key: &str) -> Option<&'static str> {
    let mine: Vec<&'static str> = actions(keys)
        .into_iter()
        .filter(|a| a.key == key)
        .map(|a| a.label)
        .collect();
    let (report, _) = analyse(keys, unified, &Value::Null, &[]);
    report.issues.iter().find_map(|i| match i.kind {
        Kind::Duplicate(other) if i.action.key == key => Some(other),
        Kind::Duplicate(other) if mine.contains(&other) => Some(i.action.label),
        _ => None,
    })
}

/// Demande à LYRA de résoudre les conflits.
pub fn lyra_prompt(report: &Report) -> String {
    let mut list = String::new();
    for i in &report.issues {
        list += &format!("- {}\n", i.message());
    }
    crate::tr!(
        "Dans ma session Hyprland, des raccourcis de hyprdesk sont en conflit :\n{list}\nLis ~/.config/hypr/hyprland.lua et `hyprdesk keys`. Pour chaque conflit, propose la meilleure issue : une autre combinaison pour hyprdesk (`hyprdesk config set keys.<nom> \"…\"`), la laisser prendre par hyprdesk (`hyprdesk config set keys.take \"…\"`), ou déplacer ou retirer la ligne de hyprland.lua. Demande-moi avant de modifier quoi que ce soit, et ne touche jamais à inputs.lua ni à monitors.lua.",
        list = list
    )
}

/// `hyprdesk keys` : chaque raccourci, où il agit, et les conflits.
pub fn text_report(keys: &Keys, report: &Report) -> String {
    let mut o = crate::i18n::tr("Raccourcis de hyprdesk\n\n").to_string();
    for a in actions(keys) {
        let state = if let Some(i) = report.issues.iter().find(|i| i.action.id == a.id) {
            match i.kind {
                Kind::Duplicate(_) => crate::i18n::tr("doublon, non installé"),
                Kind::Hyprland(_) => crate::i18n::tr("bureau affiché seulement (conflit)"),
                Kind::Universal(_) => crate::i18n::tr("non installé (conflit)"),
            }
            .to_string()
        } else if report.taken.iter().any(|h| h.action.id == a.id) {
            crate::tr!(
                "{s}, pris à hyprland.lua",
                s = crate::i18n::tr(a.scope.label())
            )
        } else if report.left.iter().any(|h| h.action.id == a.id) {
            crate::i18n::tr("bureau affiché ; hyprland.lua hors plein bureau").to_string()
        } else {
            crate::i18n::tr(a.scope.label()).to_string()
        };
        o += &format!("  {:<22} {} — {state}\n", a.combo, crate::i18n::tr(a.label));
    }
    // Raccourcis personnels (MLG-445).
    if !keys.custom.is_empty() {
        o += crate::i18n::tr("\nRaccourcis personnels\n");
        for (i, c) in keys.custom.iter().enumerate() {
            let state = if c.off {
                crate::i18n::tr("désactivé")
            } else {
                match report.custom.iter().find(|(n, _)| *n == i).map(|x| &x.1) {
                    Some(Kind::Duplicate(_)) => crate::i18n::tr("doublon, non installé"),
                    Some(Kind::Hyprland(_)) => {
                        crate::i18n::tr("bureau affiché seulement (conflit)")
                    }
                    Some(Kind::Universal(_)) => crate::i18n::tr("non installé (conflit)"),
                    None => crate::i18n::tr("partout"),
                }
            };
            o += &format!("  {:<22} {} — {state}\n", c.combo, c.what(None));
        }
    }
    if report.issues.is_empty() && report.custom.is_empty() {
        o += crate::i18n::tr("\nAucun conflit.\n");
    } else {
        o += crate::i18n::tr("\nConflits\n");
        for i in &report.issues {
            o += &format!("  - {}\n", i.message());
        }
        for (i, _) in &report.custom {
            if let Some(m) = report.custom_issue(keys, *i) {
                o += &format!("  - {m}\n");
            }
        }
    }
    for (title, list) in [
        (crate::i18n::tr("\nPris à hyprland.lua\n"), &report.taken),
        (
            crate::i18n::tr("\nLaissés à hyprland.lua hors plein bureau\n"),
            &report.left,
        ),
    ] {
        if !list.is_empty() {
            o += title;
            for h in list {
                o += &format!("  - {} : {}\n", h.action.combo, h.holder.describe());
            }
        }
    }
    o += &crate::essentials::text(&report.essentials);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const LUA: &str = r#"
local mainMod = "SUPER"
local scriptsDir = "/home/u/.config/hypr/scripts"
local menu       = "rofi -show drun -show-icons"
hl.bind("Print", hl.dsp.exec_cmd("hyprshot -m region"), { submap_universal = true })
-- hl.bind(mainMod .. " + D", hl.dsp.exec_cmd("commentée"))
hl.bind(mainMod .. " + V",         hl.dsp.exec_cmd(scriptsDir .. "/clipboard"))
hl.bind(mainMod .. " + R",         hl.dsp.exec_cmd(menu))
hl.bind(mainMod .. " + Space",     hl.dsp.window.float({ action = "toggle" }))
hl.bind(mainMod .. " + Tab", function()
"#;

    fn binds() -> Value {
        serde_json::from_str(
            r#"[
              {"modmask":0,"key":"Print","submap":"","submap_universal":"true","description":"","dispatcher":"HL.Dispatcher(exec_cmd)"},
              {"modmask":64,"key":"R","submap":"","submap_universal":"false","description":"","dispatcher":"HL.Dispatcher(exec_cmd)"},
              {"modmask":64,"key":"Space","submap":"","submap_universal":"false","description":"","dispatcher":"HL.Dispatcher(float)"},
              {"modmask":64,"key":"Tab","submap":"","submap_universal":"false","description":"","dispatcher":"function: 0x1"},
              {"modmask":64,"key":"Tab","submap":"hyprdesk","submap_universal":"false","description":"hyprdesk : vue d'ensemble","dispatcher":"HL.Dispatcher(exec_cmd)"}
            ]"#,
        )
        .unwrap()
    }

    #[test]
    fn lecture_de_hyprland_lua() {
        let s = parse_source(LUA);
        let r = s.iter().find(|b| b.combo == (64, "r".into())).unwrap();
        assert_eq!(
            (r.line, r.action.as_str()),
            (8, "rofi -show drun -show-icons")
        );
        let v = s.iter().find(|b| b.combo == (64, "v".into())).unwrap();
        assert_eq!(v.action, "/home/u/.config/hypr/scripts/clipboard");
        let f = s.iter().find(|b| b.combo == (64, "space".into())).unwrap();
        assert_eq!(f.action, "window.float");
        assert!(
            s.iter()
                .any(|b| b.combo == (64, "tab".into()) && b.action == "function")
        );
        assert!(
            !s.iter().any(|b| b.combo == (64, "d".into())),
            "ligne commentée ignorée"
        );
    }

    #[test]
    fn lanceur_unifie_ou_non() {
        // Le lanceur sur SUPER + R, que tient rofi dans le hyprland.lua d'essai.
        let k = Keys {
            search: "SUPER + R".into(),
            ..Keys::default()
        };
        let src = parse_source(LUA);
        // Unifié : SUPER + R pris à hyprland.lua, rien en conflit.
        let (r, plan) = analyse(&k, true, &binds(), &src);
        assert!(plan.take.iter().any(|t| t == "SUPER + R"), "{plan:?}");
        assert!(plan.outside("search", "SUPER + R") && plan.desktop("search", "SUPER + R"));
        assert!(r.issue_for("keys.search").is_none(), "{r:?}");
        let held = &r
            .taken
            .iter()
            .find(|h| h.action.id == "search")
            .unwrap()
            .holder;
        assert_eq!(held.what, "rofi -show drun -show-icons");
        // Non unifié : rofi hors plein bureau, hyprdesk bureau affiché, sans conflit.
        let (r, plan) = analyse(&k, false, &binds(), &src);
        assert!(!plan.take.iter().any(|t| t == "SUPER + R"));
        assert!(!plan.outside("search", "SUPER + R") && plan.desktop("search", "SUPER + R"));
        assert!(
            r.issue_for("keys.search").is_none() && r.left.len() == 1,
            "{r:?}"
        );
        // Surcharge du plein bureau : une autre combinaison, bureau affiché seulement.
        let desk = Keys {
            search_desktop: "SUPER + A".into(),
            ..k.clone()
        };
        let a = actions(&desk);
        let s = a.iter().find(|a| a.id == "search").unwrap();
        let d = a.iter().find(|a| a.id == "search-desktop").unwrap();
        assert_eq!((s.scope, d.scope), (Scope::Outside, Scope::Desktop));
    }

    #[test]
    fn conflits() {
        let src = parse_source(LUA);
        let k = Keys {
            search: "SUPER + Space".into(),
            overview: "Print".into(),
            ..Keys::default()
        };
        let (r, plan) = analyse(&k, false, &binds(), &src);
        // Lanceur non unifié sur SUPER + Space : pris par window.float, laissé.
        assert_eq!(r.left.len(), 1);
        // Print marqué submap_universal : la vue d'ensemble n'est posée nulle part.
        let i = r.issue_for("keys.overview").unwrap();
        assert!(matches!(i.kind, Kind::Universal(_)), "{i:?}");
        assert!(!plan.outside("overview", "Print") && !plan.desktop("overview", "Print"));
        // SUPER + Tab de hyprland.lua face au commutateur par défaut (HIG
        // ENT-06) : conflit hors du bureau.
        let (r, plan) = analyse(&Keys::default(), true, &binds(), &src);
        let i = r.issue_for("keys.switch").unwrap();
        assert!(matches!(&i.kind, Kind::Hyprland(h) if h.what == "function" && h.line == Some(10)));
        assert!(!plan.outside("switch", "SUPER + Tab") && plan.desktop("switch", "SUPER + Tab"));
        // Le lanceur par défaut, unifié, prend SUPER + R à rofi : pas de
        // conflit.
        assert!(r.issue_for("keys.search").is_none(), "{r:?}");
        assert!(plan.take.iter().any(|t| t == "SUPER + R"), "{plan:?}");
        // Prise en main : plus de conflit, la combinaison est déliée.
        let taken = Keys {
            take: vec!["SUPER + Tab".into()],
            ..Keys::default()
        };
        let (r, plan) = analyse(&taken, true, &binds(), &src);
        assert!(r.issue_for("keys.switch").is_none());
        assert!(plan.take.iter().any(|t| t == "SUPER + Tab"));
        // Une combinaison prise sans action de hyprdesk derrière n'est pas déliée.
        let useless = Keys {
            take: vec!["SUPER + V".into()],
            ..Keys::default()
        };
        assert!(!wanted(&useless, true).iter().any(|t| t == "SUPER + V"));
    }

    /// Le commutateur et la vue d'ensemble sont ceux de macOS (HIG ENT-06,
    /// PAT-14 ; décision D2) ; le lanceur et les Réglages gardent ceux de
    /// hyprdesk (SUPER + R, SUPER + SHIFT + D). Sans doublon entre eux.
    #[test]
    fn raccourcis_facon_macos() {
        let k = Keys::default();
        assert_eq!(
            [&k.switch, &k.search, &k.overview, &k.settings].map(String::as_str),
            ["SUPER + Tab", "SUPER + R", "CTRL + Up", "SUPER + SHIFT + D"]
        );
        let (r, _) = analyse(&k, true, &Value::Null, &[]);
        assert!(r.issues.is_empty(), "{r:?}");
    }

    #[test]
    fn doublons_et_touches_multimedia() {
        let k = Keys {
            settings: "SUPER + D".into(),
            ..Keys::default()
        };
        let (r, plan) = analyse(&k, true, &Value::Null, &[]);
        let i = r.issue_for("keys.settings").unwrap();
        assert_eq!(
            i.kind,
            Kind::Duplicate("Changer de mode (no-desktop → launcher-only → full-desktop)")
        );
        assert!(plan.outside("toggle", "SUPER + D") && !plan.outside("settings", "SUPER + D"));
        // Sortie de secours (bureau affiché) et un raccourci hors du bureau : pas de doublon.
        let k = Keys {
            leave: "SUPER + Q".into(),
            search: "SUPER + Q".into(),
            search_desktop: "SUPER + A".into(),
            ..Keys::default()
        };
        assert!(analyse(&k, true, &Value::Null, &[]).0.issues.is_empty());
        // Impr universel dans hyprland.lua : hyprdesk ne le pose nulle part
        // (la capture partirait deux fois bureau affiché).
        let (_, plan) = analyse(&Keys::default(), true, &binds(), &[]);
        assert!(!plan.outside("media", "Print") && !plan.desktop("media", "Print"));
        assert!(plan.outside("media", "XF86AudioMute") && plan.desktop("media", "XF86AudioMute"));
    }

    #[test]
    fn raccourci_des_fichiers() {
        // Voir aussi raccourci_du_terminal.

        // MLG-441 : SUPER + E ouvre HyprFiles, partout, libre parmi les
        // raccourcis de hyprdesk ; `none` le coupe.
        let acts = actions(&Keys::default());
        let a = acts.iter().find(|a| a.id == "files").expect("files");
        assert_eq!(
            (a.key, a.label, a.combo.as_str()),
            ("keys.files", FILES_LABEL, "SUPER + E")
        );
        assert!(a.scope.outside() && a.scope.desktop());
        assert_eq!(
            acts.iter()
                .filter(|x| norm(&x.combo) == norm(&a.combo))
                .count(),
            1
        );
        // Thunar sur SUPER + E dans binds.lua : conflit dit, hyprdesk ne pose
        // la touche que bureau affiché tant que la ligne reste.
        let src = parse_source("hl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"thunar\"))\n");
        let binds: Value = serde_json::from_str(
            r#"[{"modmask":64,"key":"E","submap":"","submap_universal":"false","description":"","dispatcher":"HL.Dispatcher(exec_cmd)"}]"#,
        )
        .unwrap();
        let (r, plan) = analyse(&Keys::default(), true, &binds, &src);
        let i = r.issue_for("keys.files").expect("conflit");
        assert!(
            matches!(&i.kind, Kind::Hyprland(h) if h.what == "thunar"),
            "{i:?}"
        );
        assert!(!plan.outside("files", "SUPER + E") && plan.desktop("files", "SUPER + E"));
        // La ligne retirée : posé partout.
        let (r, plan) = analyse(&Keys::default(), true, &Value::Null, &[]);
        assert!(r.issue_for("keys.files").is_none());
        assert!(plan.outside("files", "SUPER + E") && plan.desktop("files", "SUPER + E"));
        let mut k = Keys::default();
        k.files.clear();
        assert!(!actions(&k).iter().any(|a| a.id == "files"));
    }
    #[test]
    fn raccourcis_personnels() {
        // MLG-445 : posés partout sur une combinaison libre ; derrière un
        // raccourci de hyprdesk ou un autre personnel : non posés ; face à une
        // ligne de Hyprland : bureau affiché seulement, sauf prise.
        use crate::custom_keys::{Custom, Kind as K};
        let mut k = Keys {
            custom: vec![
                Custom::new("SUPER + T", K::App, "firefox"),
                Custom::new("SUPER + E", K::Command, "thunar"),
                Custom::new("SUPER + t", K::Command, "kitty"),
                Custom::new("SUPER + Return", K::Command, "foot"),
            ],
            // SUPER + Return libre parmi les raccourcis de hyprdesk (le
            // terminal, MLG-454, coupé) : seule la ligne de Hyprland compte.
            terminal: String::new(),
            ..Default::default()
        };
        let binds: Value = serde_json::from_str(
            r#"[{"modmask":64,"key":"Return","submap":"","submap_universal":"false","description":"","dispatcher":"HL.Dispatcher(exec_cmd)"}]"#,
        )
        .unwrap();
        let (r, plan) = analyse(&k, true, &binds, &[]);
        assert!(plan.custom_outside(0) && plan.custom_desktop(0));
        assert!(!plan.custom_outside(1) && !plan.custom_desktop(1));
        assert!(
            matches!(r.custom.iter().find(|x| x.0 == 1), Some((_, Kind::Duplicate(l))) if *l == FILES_LABEL)
        );
        assert!(!plan.custom_outside(2) && !plan.custom_desktop(2));
        assert!(
            matches!(r.custom.iter().find(|x| x.0 == 2), Some((_, Kind::Duplicate(l))) if *l == crate::custom_keys::LABEL)
        );
        assert!(!plan.custom_outside(3) && plan.custom_desktop(3));
        assert!(r.custom_issue(&k, 3).is_some_and(|m| m.contains("Return")));
        // Prise à hyprland.lua (« Remplacer ») : posé partout.
        k.take = vec!["SUPER + Return".into()];
        let (r, plan) = analyse(&k, true, &binds, &[]);
        assert!(
            plan.take.contains(&"SUPER + Return".to_string()),
            "{:?}",
            plan.take
        );
        assert!(plan.custom_outside(3) && r.custom_issue(&k, 3).is_none());
        // Désactivé : posé nulle part, sans conflit.
        k.custom[0].off = true;
        let (r, plan) = analyse(&k, true, &binds, &[]);
        assert!(!plan.custom_outside(0) && r.custom_issue(&k, 0).is_none());
        // Plan par défaut (essais) : posé partout.
        assert!(Plan::default().custom_outside(7));
        assert!(text_report(&k, &r).contains("SUPER + T"));
    }

    #[test]
    fn libelles_traduits() {
        let missing = crate::i18n::untranslated(
            "keymap",
            LABELS
                .iter()
                .chain(FOCUS_LABELS)
                .chain(DIALOG_LABELS)
                .chain(&[ACCESS_LABEL, FILES_LABEL, TERMINAL_LABEL])
                .copied(),
        );
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn raccourcis_de_focus() {
        // HIG ENT-02 : un par surface, partout, sur le modèle de macOS.
        let acts = actions(&Keys::default());
        let focus: Vec<(&str, &str, &str)> = acts
            .iter()
            .filter(|a| a.id.starts_with("focus-"))
            .map(|a| (a.id, a.label, a.combo.as_str()))
            .collect();
        assert_eq!(
            focus,
            [
                ("focus-bar", FOCUS_LABELS[0], "CTRL + F2"),
                ("focus-dock", FOCUS_LABELS[1], "CTRL + F3"),
                ("focus-notifications", FOCUS_LABELS[2], "CTRL + F8"),
                ("focus-settings", FOCUS_LABELS[3], "CTRL + F6"),
            ]
        );
        assert!(
            acts.iter()
                .filter(|a| a.id.starts_with("focus-"))
                .all(|a| a.scope.outside() && a.scope.desktop())
        );
        // Coupé (`none`) : plus aucun raccourci de dock.
        let mut k = Keys::default();
        k.focus_dock.clear();
        assert!(!actions(&k).iter().any(|a| a.id == "focus-dock"));
    }
    #[test]
    fn raccourci_forcer_a_quitter() {
        // HIG ENT-10 : le modèle Option-Command-Esc, partout, sous son libellé.
        let acts = actions(&Keys::default());
        let a = acts
            .iter()
            .find(|a| a.id == "force-quit")
            .expect("force-quit");
        assert_eq!(
            (a.key, a.label, a.combo.as_str()),
            ("keys.force_quit", DIALOG_LABELS[0], "ALT + SUPER + Escape")
        );
        assert!(a.scope.outside() && a.scope.desktop());
        // Combinaison par défaut libre : aucune autre action de hyprdesk ne la
        // partage (ni la sortie de secours, ni un raccourci de focus).
        assert_eq!(
            acts.iter()
                .filter(|x| norm(&x.combo) == norm(&a.combo))
                .count(),
            1
        );
        let mut k = Keys::default();
        k.force_quit.clear();
        assert!(!actions(&k).iter().any(|a| a.id == "force-quit"));
    }
    #[test]
    fn raccourci_expose() {
        // MLG-363 : Contrôle-Flèche bas, l'Exposé des applications de macOS,
        // partout, libre par défaut (la vue d'ensemble garde Contrôle-Flèche haut).
        let acts = actions(&Keys::default());
        let a = acts.iter().find(|a| a.id == "expose").expect("expose");
        assert_eq!(
            (a.key, a.label, a.combo.as_str()),
            ("keys.expose", EXPOSE_LABEL, "CTRL + Down")
        );
        assert!(a.scope.outside() && a.scope.desktop());
        assert_eq!(
            acts.iter()
                .filter(|x| norm(&x.combo) == norm(&a.combo))
                .count(),
            1
        );
        let mut k = Keys::default();
        k.expose.clear();
        assert!(!actions(&k).iter().any(|a| a.id == "expose"));
    }
    #[test]
    fn raccourci_caracteres() {
        // MLG-365 : Contrôle-Commande-Espace de macOS, partout, libre par
        // défaut (SUPER + Space reste à window.float).
        let acts = actions(&Keys::default());
        let a = acts
            .iter()
            .find(|a| a.id == "characters")
            .expect("characters");
        assert_eq!(
            (a.key, a.label, a.combo.as_str()),
            ("keys.characters", CHARACTERS_LABEL, "SUPER + CTRL + Space")
        );
        assert!(a.scope.outside() && a.scope.desktop());
        assert_eq!(
            acts.iter()
                .filter(|x| norm(&x.combo) == norm(&a.combo))
                .count(),
            1
        );
        let mut k = Keys::default();
        k.characters.clear();
        assert!(!actions(&k).iter().any(|a| a.id == "characters"));
    }
    #[test]
    fn raccourci_acces_clavier() {
        // HIG ENT-01 : le modèle Control-F1, partout, libre par défaut.
        let acts = actions(&Keys::default());
        let a = acts
            .iter()
            .find(|a| a.id == "keyboard-access")
            .expect("keyboard-access");
        assert_eq!(
            (a.key, a.label, a.combo.as_str()),
            ("keys.keyboard_access", ACCESS_LABEL, "CTRL + F1")
        );
        assert!(a.scope.outside() && a.scope.desktop());
        assert_eq!(
            acts.iter()
                .filter(|x| norm(&x.combo) == norm(&a.combo))
                .count(),
            1
        );
        let mut k = Keys::default();
        k.keyboard_access.clear();
        assert!(!actions(&k).iter().any(|a| a.id == "keyboard-access"));
    }
    #[test]
    fn raccourci_absent_des_fichiers() {
        // Posé à chaud : aucun fichier à accuser, le rechargement est indiqué.
        let h = Holder {
            what: "exec_cmd".into(),
            ..Default::default()
        };
        let d = h.describe();
        assert!(d.contains("hyprctl reload"), "{d}");
        assert!(!d.contains("(hyprland.lua)"), "{d}");
        let h = Holder {
            what: "rofi".into(),
            line: Some(3),
            file: "binds.lua".into(),
        };
        assert!(h.describe().contains("binds.lua"));
    }

    #[test]
    fn modules_charges_par_require() {
        // ui/binds.lua d'un outil tiers, chargé par require("ui/init") (MLG-209).
        let dir = std::env::temp_dir().join(format!("hyprdesk-req-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::write(
            dir.join("hyprland.lua"),
            "require(\"binds\") -- raccourcis\n-- require(\"absent\")\nrequire('ui/init')\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("binds.lua"),
            "hl.bind(\"SUPER + Q\", hl.dsp.window.close())\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/init.lua"),
            "require(\"ui/binds\")\nrequire(\"ui/init\")\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/binds.lua"),
            "-- x\nhl.bind(\"SUPER + D\", hl.dsp.exec_cmd(\"wofi --show drun\"))\n",
        )
        .unwrap();
        let src = load_source(&dir.join("hyprdesk.lua"));
        let _ = std::fs::remove_dir_all(&dir);
        let d = src
            .iter()
            .find(|b| b.combo == norm("SUPER + D").unwrap())
            .expect("SUPER + D lu");
        assert_eq!((d.file.as_str(), d.line), ("ui/binds.lua", 2));
        assert_eq!(d.action, "wofi --show drun");
        assert!(src.iter().any(|b| b.file == "binds.lua"));
        assert_eq!(
            requires("require(\"a\") require 'b' -- require(\"c\")"),
            vec!["a", "b"]
        );
    }
}
