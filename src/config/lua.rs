//! Chargement de `hyprdesk.lua` : l'environnement `hd.*`, et le thread qui
//! possède l'état Lua (fonctions `render` des widgets, hooks `hd.on`).
//!
//! L'état Lua n'est pas `Send` : il vit sur un thread dédié, et le reste du
//! programme lui parle par messages. Un rechargement construit un NOUVEL état ;
//! l'ancien n'est remplacé que si le nouveau fichier s'exécute sans erreur.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mlua::{Function, Lua, RegistryKey, Table, Value};
use tokio::sync::oneshot;

use super::model::*;

/// Fonctions Lua retenues par une config (render, hooks), indexées par position.
struct Builder {
    config: Config,
    funcs: Vec<RegistryKey>,
    base_dir: PathBuf,
    /// Fichier en cours d'exécution : `settings.lua` (écran Réglages) ou celui de l'utilisateur.
    origin: Origin,
    /// Plugins de widgets chargés, par nom.
    plugins: std::collections::HashMap<String, Plugin>,
    /// `hd.place` dans l'ordre d'appel : les réglages, puis l'utilisateur.
    places: Vec<(Origin, String, PlacePatch)>,
    /// `hd.disable` : widgets à retirer une fois tout déclaré.
    disabled: Vec<(Origin, String)>,
    /// Options de chaque instance de plugin (type, table, options écrites
    /// sur l'instance) : `plugin_options` s'y applique une fois tout lu.
    plugin_opts: Vec<(String, Table, Vec<String>)>,
}

/// Plugin de widget chargé : sa table Lua et ses valeurs par défaut.
struct Plugin {
    table: RegistryKey,
    interval: f64,
    anchor: Anchor,
    options: Vec<String>,
}

/// Décode les `%XX` d'un chemin d'URL `file://`.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Valeur d'option de plugin (booléen, nombre, texte).
fn opt_value(v: &Value) -> Option<crate::tiling::OptValue> {
    use crate::tiling::OptValue;
    Some(match v {
        Value::Boolean(b) => OptValue::Bool(*b),
        Value::Integer(i) => OptValue::Num(*i as f64),
        Value::Number(n) if n.is_finite() => OptValue::Num(*n),
        Value::String(s) => OptValue::Str(s.to_str().ok()?.to_string()),
        _ => return None,
    })
}

/// Modes qu'on peut imposer à un écran ou un workspace.
pub const FORCED_MODES: &[&str] = &["no-desktop", "launcher-only", "full-desktop"];

/// Facultatif : une fonction Lua nommée `key`, ou erreur si autre chose.
fn opt_fn(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<Function>> {
    match t.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Function(f) => Ok(Some(f)),
        v => Err(err(crate::tr!(
            "{ctx} : « {key} » doit être une fonction, pas {p0}",
            ctx = ctx,
            key = key,
            p0 = v.type_name()
        ))),
    }
}

/// Placement partiel (`hd.place`) : les champs absents gardent leur valeur.
#[derive(Default)]
struct PlacePatch {
    anchor: Option<Anchor>,
    x: Option<f32>,
    y: Option<f32>,
    size: Option<f32>,
    card: Option<bool>,
    screen: Option<WidgetScreen>,
    if_missing: Option<IfMissing>,
    family: Option<WidgetFamily>,
}

/// Taille d'un widget (`family`, HIG SYS-15).
fn parse_family(s: &str, ctx: &str) -> mlua::Result<WidgetFamily> {
    WidgetFamily::parse(s).ok_or_else(|| {
        err(crate::tr!(
            "{ctx} : family « {s} » inconnue (small, medium, large, xlarge)",
            ctx = ctx,
            s = s
        ))
    })
}

fn parse_if_missing(s: &str, ctx: &str) -> mlua::Result<IfMissing> {
    IfMissing::parse(s).ok_or_else(|| {
        err(crate::tr!(
            "{ctx} : if_missing « {s} » inconnu (primary, hide)",
            ctx = ctx,
            s = s
        ))
    })
}

fn parse_anchor(s: &str, ctx: &str) -> mlua::Result<Anchor> {
    Anchor::parse(s).ok_or_else(|| {
        err(crate::tr!("{ctx} : anchor « {s} » inconnu (top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right)", ctx = ctx, s = s))
    })
}

/// Charge un plugin de widget : un fichier Lua qui rend une table avec `render`.
fn load_plugin(
    lua: &Lua,
    id: &str,
    source: &crate::widgets::plugins::Source,
) -> Result<(Plugin, WidgetType), String> {
    use crate::widgets::plugins::Source;
    let (src, name, wsource) = match source {
        Source::File(p) => (
            std::fs::read_to_string(p).map_err(|e| e.to_string())?,
            p.display().to_string(),
            WidgetSource::Plugin(p.clone()),
        ),
        Source::Bundled(s) => (
            s.to_string(),
            format!("intégré:{id}.lua"),
            WidgetSource::Bundled,
        ),
    };
    reset_budget(lua).map_err(|e| e.to_string())?;
    let v: Value = lua
        .load(src.as_str())
        .set_name(format!("@{name}"))
        .eval()
        .map_err(|e| short_lua_error(&e))?;
    let Value::Table(t) = v else {
        return Err(crate::i18n::tr("le fichier doit rendre une table (return { … })").into());
    };
    let ctx = crate::tr!("plugin « {id} »", id = id);
    let run = || -> mlua::Result<(Plugin, WidgetType)> {
        check_keys(
            &t,
            &[
                "name",
                "description",
                "interval",
                "anchor",
                "options",
                "render",
                "on_click",
                "on_scroll",
                "on_toggle",
                "menu",
            ],
            &ctx,
        )?;
        for k in ["on_click", "on_scroll", "on_toggle", "menu"] {
            opt_fn(&t, k, &ctx)?;
        }
        if !matches!(t.get::<Value>("render")?, Value::Function(_)) {
            return Err(err(crate::tr!(
                "{ctx} : « render » doit être une fonction",
                ctx = ctx
            )));
        }
        let anchor = match opt_string(&t, "anchor", &ctx)? {
            Some(a) => parse_anchor(&a, &ctx)?,
            None => Anchor::TopRight,
        };
        let mut options = Vec::new();
        let mut defaults: Vec<(String, crate::tiling::OptValue)> = Vec::new();
        if let Some(o) = t.get::<Option<Table>>("options")? {
            for pair in o.pairs::<String, Value>() {
                let (k, v) = pair?;
                if let Some(d) = opt_value(&v) {
                    defaults.push((k.clone(), d));
                }
                if crate::widgets::COMMON_OPTIONS.contains(&k.as_str()) {
                    return Err(err(crate::tr!(
                        "{ctx} : l'option « {k} » est réservée",
                        ctx = ctx,
                        k = k
                    )));
                }
                options.push(k);
            }
        }
        options.sort();
        let wt = WidgetType {
            id: id.to_string(),
            name: opt_string(&t, "name", &ctx)?.unwrap_or_else(|| id.to_string()),
            description: opt_string(&t, "description", &ctx)?.unwrap_or_default(),
            source: wsource,
            anchor,
            toggleable: true,
            error: None,
            options: {
                defaults.sort_by(|a, b| a.0.cmp(&b.0));
                defaults
            },
        };
        let interval = opt_num(&t, "interval", &ctx)?.unwrap_or(60.0).max(0.1);
        Ok((
            Plugin {
                table: lua.create_registry_value(t.clone())?,
                interval,
                anchor,
                options,
            },
            wt,
        ))
    };
    run().map_err(|e| short_lua_error(&e))
}

/// Fournisseurs IA (`ai_services`), fonction → fournisseur (`ai_use`), et
/// l'ancienne forme à un seul fournisseur (`ai_provider`…), qui devient le
/// fournisseur de SmartUI design.
fn parse_ai(t: &Table, g: &mut crate::config::General) -> mlua::Result<()> {
    use crate::ai_services::{CONSUMERS, LYRA_ID, Provider, Service, valid_id};
    const CTX: &str = "hd.config";
    const C: &str = "hd.config.ai_services";
    let kind = |s: &str, ctx: &str| {
        Provider::parse(s)
            .filter(|p| *p != Provider::Lyra)
            .ok_or_else(|| {
                err(crate::tr!(
                    "{ctx} : type « {s} » inconnu (anthropic, openai, zai, compatible)",
                    ctx = ctx.to_string(),
                    s = s.to_string()
                ))
            })
    };
    if let Some(list) = t.get::<Option<Table>>("ai_services")? {
        g.ai.services.clear();
        for item in list.sequence_values::<Table>() {
            let item = item?;
            check_keys(&item, &["id", "kind", "name", "endpoint", "model"], C)?;
            let id = opt_string(&item, "id", C)?.unwrap_or_default();
            if !valid_id(&id) || id == LYRA_ID || g.ai.services.iter().any(|s| s.id == id) {
                return Err(err(crate::tr!(
                    "{C} : id « {id} » invalide ou en double (minuscules, chiffres, - et _ ; « lyra » est réservé)",
                    C = C,
                    id = id
                )));
            }
            let k = opt_string(&item, "kind", C)?.unwrap_or_default();
            g.ai.services.push(Service {
                kind: kind(&k, C)?,
                name: opt_string(&item, "name", C)?.unwrap_or_default(),
                endpoint: opt_string(&item, "endpoint", C)?.unwrap_or_default(),
                model: opt_string(&item, "model", C)?.unwrap_or_default(),
                id,
            });
        }
    }
    if let Some(uses) = t.get::<Option<Table>>("ai_use")? {
        const U: &str = "hd.config.ai_use";
        let ids: Vec<&str> = CONSUMERS.iter().map(|c| c.id).collect();
        check_keys(&uses, &ids, U)?;
        for c in &ids {
            if let Some(v) = opt_string(&uses, c, U)? {
                g.ai.uses.insert(c.to_string(), v.trim().to_string());
            }
        }
    }
    if let Some(p) = opt_string(t, "ai_provider", CTX)? {
        let p = Provider::parse(&p).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : ai_provider « {s} » inconnu (lyra, anthropic, openai, zai, compatible)",
                CTX = CTX,
                s = p
            ))
        })?;
        if p != Provider::Lyra && !g.ai.services.iter().any(|s| s.id == p.as_str()) {
            g.ai.services.push(Service {
                id: p.as_str().into(),
                name: String::new(),
                kind: p,
                endpoint: opt_string(t, "ai_endpoint", CTX)?.unwrap_or_default(),
                model: opt_string(t, "ai_model", CTX)?.unwrap_or_default(),
            });
        }
        g.ai.uses
            .entry("smartui".into())
            .or_insert_with(|| p.as_str().to_string());
    }
    Ok(())
}

/// Clés présentes dans une table `hd.config`, en notation pointée (`grid.icon_size`).
fn present_keys(t: &Table) -> mlua::Result<Vec<String>> {
    let mut out = Vec::new();
    for pair in t.pairs::<String, Value>() {
        let (k, v) = pair?;
        match v {
            Value::Table(sub)
                if k == "grid" || k == "theme" || k == "keys" || k == "apps" || k == "ai_use" =>
            {
                for p in sub.pairs::<String, Value>() {
                    let (sk, sv) = p?;
                    // Effets du thème : un endroit à la fois (`theme.effects.bar`).
                    match sv {
                        Value::Table(eff) if k == "theme" && sk == "effects" => {
                            for e in eff.pairs::<String, Value>() {
                                out.push(format!("theme.effects.{}", e?.0));
                            }
                        }
                        _ => out.push(format!("{k}.{sk}")),
                    }
                }
            }
            _ => out.push(k),
        }
    }
    Ok(out)
}

fn err(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

/// Refuse les champs inconnus : une faute de frappe doit se voir, comme dans Hyprland.
/// Layouts : `layout`, `layout_workspaces`, et les options de `dwindle`,
/// `master`, `scrolling` (vérifiées d'après `tiling::OPTIONS`).
fn parse_tiling(t: &Table, tiling: &mut crate::tiling::Tiling) -> mlua::Result<()> {
    const C: &str = "hd.config";
    let check = |name: &str| -> mlua::Result<()> {
        if crate::tiling::valid_name(name) {
            Ok(())
        } else {
            Err(err(crate::tr!(
                "{C} : layout « {name} » inconnu (dwindle, master, scrolling, monocle, grid, columns, rows, centered, lua:<nom>)",
                C = C,
                name = name
            )))
        }
    };
    if let Some(s) = opt_string(t, "layout", C)? {
        check(&s)?;
        tiling.layout = Some(s);
    }
    if let Some(map) = t.get::<Option<Table>>("layout_workspaces")? {
        tiling.workspaces.clear();
        for pair in map.pairs::<Value, Value>() {
            let (k, v) = pair?;
            let ws = match k {
                Value::Integer(i) => i.to_string(),
                Value::String(s) => s.to_str()?.to_string(),
                _ => {
                    return Err(err(crate::tr!(
                        "{C} : layout_workspaces attend des workspaces (\"3\", 3, \"name:web\")",
                        C = C
                    )));
                }
            };
            let Value::String(name) = v else {
                return Err(err(crate::tr!(
                    "{C} : layout du workspace {ws} : un nom de layout est attendu",
                    C = C,
                    ws = ws
                )));
            };
            let name = name.to_str()?.to_string();
            check(&name)?;
            tiling.workspaces.insert(ws, name);
        }
    }
    if let Some(map) = t.get::<Option<Table>>("screen_workspaces")? {
        const S: &str = "hd.config.screen_workspaces";
        tiling.screens.clear();
        for pair in map.pairs::<String, Table>() {
            let (screen, v) = pair?;
            check_keys(&v, &["universe", "count"], S)?;
            let shape = match opt_string(&v, "universe", S)? {
                None => None,
                Some(s) => Some(crate::univers::Shape::parse(&s).ok_or_else(|| {
                    err(crate::tr!(
                        "{C} : univers « {name} » inconnu (row, grid, pan, globe)",
                        C = S,
                        name = s
                    ))
                })?),
            };
            let count = v.get::<Option<u32>>("count")?;
            if count.is_some_and(|n| !(1..=crate::univers::MAX).contains(&n)) {
                return Err(err(crate::tr!(
                    "{C} : de 1 à {max} workspaces par écran",
                    C = S,
                    max = crate::univers::MAX
                )));
            }
            let space = crate::univers::Space { shape, count };
            tiling.screens.insert(screen, space);
        }
    }
    for section in crate::tiling::SECTIONS {
        let Some(opts) = t.get::<Option<Table>>(*section)? else {
            continue;
        };
        tiling
            .options
            .retain(|k, _| !k.starts_with(&format!("{section}.")));
        for pair in opts.pairs::<String, Value>() {
            let (k, v) = pair?;
            let path = format!("{section}.{k}");
            let Some(o) = crate::tiling::opt(&path) else {
                let known: Vec<&str> = crate::tiling::OPTIONS
                    .iter()
                    .filter(|o| o.section == *section)
                    .map(|o| o.key)
                    .collect();
                return Err(err(crate::tr!(
                    "{C} : option « {path} » inconnue (connues : {known})",
                    C = C,
                    path = path,
                    known = known.join(", ")
                )));
            };
            let raw = match v {
                Value::Boolean(b) => if b { "on" } else { "off" }.to_string(),
                Value::Integer(i) => i.to_string(),
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.to_str()?.to_string(),
                other => other.type_name().to_string(),
            };
            let value = o
                .parse(&raw)
                .map_err(|e| err(format!("{C} : {path} — {e}")))?;
            tiling.options.insert(path, value);
        }
    }
    Ok(())
}

/// `hd.config({ focus = { mode, threshold, swallow_click, on_activate,
/// on_close } })` : le focus en plein bureau ; ce qui n'est pas dit vient de
/// `base`.
fn desktop_focus(f: &Table, base: DesktopFocus) -> mlua::Result<DesktopFocus> {
    const C: &str = "hd.config.focus";
    check_keys(
        f,
        &[
            "mode",
            "threshold",
            "swallow_click",
            "on_activate",
            "on_close",
        ],
        C,
    )?;
    let mut d = base;
    if let Some(s) = opt_string(f, "mode", C)? {
        d.mode = FocusMode::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{C} : mode « {s} » inconnu (hyprland, click, mouse)",
                C = C,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_num(f, "threshold", C)? {
        d.threshold = v.clamp(0.0, 500.0) as u16;
    }
    if let Some(v) = opt_bool(f, "swallow_click", C)? {
        d.swallow_click = v;
    }
    if let Some(v) = opt_bool(f, "on_activate", C)? {
        d.on_activate = v;
    }
    if let Some(s) = opt_string(f, "on_close", C)? {
        d.on_close = FocusOnClose::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{C} : on_close « {s} » inconnu (next, cursor, recent)",
                C = C,
                s = s
            ))
        })?;
    }
    Ok(d)
}

/// `hd.config({ desktop_styles = { windows = { focus, hyprbars, edges },
/// macos = { … } } })` : retouches des styles du plein bureau (MLG-631) ; ce
/// qui n'est pas dit garde le préréglage.
fn desktop_styles(t: &Table, all: &mut crate::window_profile::Styles) -> mlua::Result<()> {
    use crate::window_profile::Style;
    const C: &str = "hd.config.desktop_styles";
    check_keys(t, &["windows", "macos"], C)?;
    for style in [Style::Windows, Style::Macos] {
        let Some(s) = t.get::<Option<Table>>(style.as_str())? else {
            continue;
        };
        let ctx = format!("{C}.{}", style.as_str());
        check_keys(&s, &["focus", "hyprbars", "edges"], &ctx)?;
        let mut p = style.preset();
        if let Some(f) = s.get::<Option<Table>>("focus")? {
            p.focus = desktop_focus(&f, p.focus)?;
        }
        if let Some(v) = opt_bool(&s, "hyprbars", &ctx)? {
            p.bars = v;
        }
        if let Some(v) = opt_bool(&s, "edges", &ctx)? {
            p.edges = v;
        }
        if let Some(slot) = all.get_mut(style) {
            *slot = p;
        }
    }
    Ok(())
}

/// Un raccourci personnel de `keys.custom` (MLG-445).
fn custom_key(t: &Table, ctx: &str) -> mlua::Result<crate::custom_keys::Custom> {
    use crate::custom_keys::Kind;
    check_keys(
        t,
        &["combo", "app", "command", "open", "hyprdesk", "off"],
        ctx,
    )?;
    let combo = opt_string(t, "combo", ctx)?.unwrap_or_default();
    let mut found = Vec::new();
    for kind in Kind::ALL {
        if let Some(v) = opt_string(t, kind.word(), ctx)? {
            found.push((kind, v));
        }
    }
    let [(kind, target)] = <[(Kind, String); 1]>::try_from(found).map_err(|_| {
        err(crate::tr!(
            "{ctx} : raccourci personnel « {c} » : une et une seule de app, command, open, hyprdesk",
            ctx = ctx,
            c = combo.as_str()
        ))
    })?;
    let mut c = crate::custom_keys::Custom::new(&combo, kind, &target);
    c.off = opt_bool(t, "off", ctx)?.unwrap_or(false);
    c.check()
        .map_err(|e| err(crate::tr!("{ctx} : {e}", ctx = ctx, e = e)))?;
    Ok(c)
}

fn check_keys(t: &Table, allowed: &[&str], ctx: &str) -> mlua::Result<()> {
    for pair in t.pairs::<Value, Value>() {
        let (k, _) = pair?;
        let Value::String(k) = k else {
            return Err(err(crate::tr!(
                "{ctx} : les clés doivent être des chaînes",
                ctx = ctx
            )));
        };
        let k = k.to_str()?.to_string();
        if !allowed.contains(&k.as_str()) {
            return Err(err(crate::tr!(
                "{ctx} : champ inconnu « {k} » (attendus : {p0})",
                ctx = ctx,
                k = k,
                p0 = allowed.join(", ")
            )));
        }
    }
    Ok(())
}

fn opt_string(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<String>> {
    match t.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::String(s) => Ok(Some(s.to_str()?.to_string())),
        Value::Integer(i) => Ok(Some(i.to_string())),
        Value::Number(n) => Ok(Some(n.to_string())),
        v => Err(err(crate::tr!(
            "{ctx} : « {key} » doit être une chaîne, pas {p0}",
            ctx = ctx,
            key = key,
            p0 = v.type_name()
        ))),
    }
}

fn opt_bool(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<bool>> {
    match t.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Boolean(b) => Ok(Some(b)),
        v => Err(err(crate::tr!(
            "{ctx} : « {key} » doit être un booléen, pas {p0}",
            ctx = ctx,
            key = key,
            p0 = v.type_name()
        ))),
    }
}

/// Liste de chaînes (`index_paths = { "/home/moi", "/media/cle" }`).
fn opt_strings(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<Vec<String>>> {
    let mauvais = |v: &Value| {
        err(crate::tr!(
            "{ctx} : « {key} » doit être une liste de chaînes, pas {p0}",
            ctx = ctx,
            key = key,
            p0 = v.type_name()
        ))
    };
    match t.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Table(l) => {
            let mut out = Vec::new();
            for v in l.sequence_values::<Value>() {
                match v? {
                    Value::String(s) => out.push(s.to_str()?.to_string()),
                    Value::Integer(i) => out.push(i.to_string()),
                    v => return Err(mauvais(&v)),
                }
            }
            Ok(Some(out))
        }
        v => Err(mauvais(&v)),
    }
}

fn opt_num(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<f64>> {
    match t.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Integer(i) => Ok(Some(i as f64)),
        Value::Number(n) if n.is_finite() => Ok(Some(n)),
        Value::Number(_) => Err(err(crate::tr!(
            "{ctx} : « {key} » doit être un nombre fini",
            ctx = ctx,
            key = key
        ))),
        v => Err(err(crate::tr!(
            "{ctx} : « {key} » doit être un nombre, pas {p0}",
            ctx = ctx,
            key = key,
            p0 = v.type_name()
        ))),
    }
}

fn opt_color(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<Rgba>> {
    match opt_string(t, key, ctx)? {
        None => Ok(None),
        Some(s) => Rgba::parse(&s).map(Some).ok_or_else(|| {
            err(crate::tr!(
                "{ctx} : couleur « {s} » illisible (#rrggbb, #rrggbbaa, rgb(…), rgba(…))",
                ctx = ctx,
                s = s
            ))
        }),
    }
}

/// Couleur qui peut suivre le mode (MLG-263) : `#rrggbb`, `<sombre>/<clair>`
/// ou nom de slot de la palette du pack.
fn opt_color_ref(t: &Table, key: &str, ctx: &str) -> mlua::Result<Option<crate::config::ColorRef>> {
    match opt_string(t, key, ctx)? {
        None => Ok(None),
        Some(s) => crate::config::ColorRef::parse(&s).map(Some).ok_or_else(|| {
            err(crate::tr!(
                "{ctx} : couleur « {s} » illisible (#rrggbb, #sombre/#clair ou slot du thème comme active)",
                ctx = ctx,
                s = s
            ))
        }),
    }
}

/// Une chaîne, un nombre, ou une liste des deux ; `"*"` signifie « tous ».
fn string_list(v: Value, key: &str, ctx: &str) -> mlua::Result<Option<Vec<String>>> {
    let one = |v: Value| -> mlua::Result<String> {
        match v {
            Value::String(s) => Ok(s.to_str()?.to_string()),
            Value::Integer(i) => Ok(i.to_string()),
            Value::Number(n) if n.fract() == 0.0 => Ok((n as i64).to_string()),
            v => Err(err(crate::tr!(
                "{ctx} : « {key} » attend une chaîne, un nombre ou une liste, pas {p0}",
                ctx = ctx,
                key = key,
                p0 = v.type_name()
            ))),
        }
    };
    let list = match v {
        Value::Nil => return Ok(None),
        Value::Table(t) => t
            .sequence_values::<Value>()
            .map(|v| one(v?))
            .collect::<mlua::Result<Vec<_>>>()?,
        v => vec![one(v)?],
    };
    if list.iter().any(|s| s == "*") {
        return Ok(None);
    }
    if list.is_empty() {
        return Err(err(crate::tr!(
            "{ctx} : « {key} » est une liste vide",
            ctx = ctx,
            key = key
        )));
    }
    Ok(Some(list))
}

fn selector(t: &Table, ctx: &str) -> mlua::Result<Selector> {
    Ok(Selector {
        workspaces: string_list(t.get("workspace")?, "workspace", ctx)?,
        monitors: string_list(t.get("monitor")?, "monitor", ctx)?,
    })
}

/// `~/x` → `$HOME/x` ; un chemin relatif part du dossier de la config.
pub fn expand_path(p: &str, base: &Path) -> PathBuf {
    if p == "~" {
        return home();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return home().join(rest);
    }
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { base.join(pb) }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn parse_mode(s: &str, ctx: &str) -> mlua::Result<Mode> {
    match s {
        "opaque" => Ok(Mode::Opaque),
        "glass" => Ok(Mode::Glass),
        _ => Err(err(crate::tr!(
            "{ctx} : mode « {s} » inconnu (opaque, glass)",
            ctx = ctx,
            s = s
        ))),
    }
}

fn hd_config(b: &mut Builder, t: &Table) -> mlua::Result<()> {
    const CTX: &str = "hd.config";
    check_keys(
        t,
        &[
            "keys",
            "suspend_binds",
            "clipboard_history",
            "index_paths",
            "index_exclude",
            "index_exclude_regex",
            "index_exclude_ext",
            "index_exclude_cat",
            "index_max_size",
            "index_interval",
            "index_max_watches",
            "index_resources",
            "index_storage",
            "index_autostart",
            "autostart",
            "desktop_files",
            "settings_window",
            "float_launched",
            "window_profile",
            "full_desktop_style",
            "desktop_styles",
            "focus",
            "hyprbars",
            "hyprbars_exclude",
            "hyprbars_path",
            "mode",
            "fade_ms",
            "transition",
            "crossfade_ms",
            "running_apps",
            "launcher_group",
            "launcher_position",
            "launcher_size",
            "launcher_pinned",
            "launcher_show_settings",
            "launcher_show_assistant",
            "apps_unified",
            "apps_style",
            "apps_suggestions",
            "launcher_shape",
            "apps_categories",
            "lock_blur",
            "lock_dim",
            "lock_image",
            "lock_show_user",
            "lock_show_battery",
            "lock_show_media",
            "lock_fingerprint",
            "idle_manage",
            "idle_dim",
            "idle_lock",
            "idle_dpms",
            "idle_suspend",
            "idle_screensaver",
            "idle_screensaver_scene",
            "idle_video",
            "idle_wake_volume",
            "idle_lid_battery",
            "idle_lid_ac",
            "idle_lid_docked",
            "show_on",
            "close_on_launch",
            "icon_scope",
            "workspace_selector",
            "icon_double_click",
            "reduced_transparency",
            "reduced_motion",
            "keyboard_access",
            "increase_contrast",
            "text_scale",
            "screen_reader",
            "advanced_settings",
            "tour_seen",
            "app_themes",
            "icon_theme",
            "icon_pack",
            "icon_pack_accent",
            "font",
            "font_size",
            "font_rendering",
            "app_scaling",
            "terminal",
            "grid",
            "theme",
            "glass_opacity",
            "background",
            "workspaces",
            "workspace_monitors",
            "workspace_dedicated",
            "forced_modes",
            "screen_zones",
            "screen_colors",
            "panorama",
            "overview_command",
            "plugin_options",
            "update_commands",
            "self_update",
            "self_update_hours",
            "primary",
            "apps",
            "disabled_plugins",
            "assistant_mode",
            "ai_services",
            "ai_use",
            // Anciennes clés (un seul fournisseur) : relues, puis réécrites en ai_services.
            "ai_provider",
            "ai_endpoint",
            "ai_model",
            "launcher_smartui",
            "smartui_style",
            "smartui_auto",
            "fx",
            "hypr",
            "language",
            "renderer",
            "gpu",
            "hyprland_gpu",
            "file_dialog",
            "dialog_backdrop",
            "settings_layout",
            "locale_apps",
            "locale_formats",
            "locale_first_weekday",
            "locale_hours",
            "install_mode",
            "worker_threads",
            "layout",
            "layout_workspaces",
            "screen_workspaces",
            "dwindle",
            "master",
            "scrolling",
        ],
        CTX,
    )?;
    let keys = present_keys(t)?;
    match b.origin {
        Origin::Settings => b.config.keys_settings.extend(keys),
        Origin::User => b.config.keys_user.extend(keys),
    }
    let g = &mut b.config.general;
    if let Some(v) = opt_bool(t, "suspend_binds", CTX)? {
        g.suspend_binds = v;
    }
    if let Some(v) = opt_bool(t, "clipboard_history", CTX)? {
        g.clipboard_history = v;
    }
    if let Some(v) = opt_strings(t, "index_paths", CTX)? {
        g.index_paths = v.into_iter().filter(|s| !s.is_empty()).collect();
    }
    if let Some(v) = opt_strings(t, "index_exclude", CTX)? {
        g.index_exclude = v.into_iter().filter(|s| !s.is_empty()).collect();
    }
    if let Some(v) = opt_strings(t, "index_exclude_regex", CTX)? {
        g.index_exclude_regex = v.into_iter().filter(|s| !s.is_empty()).collect();
    }
    if let Some(v) = opt_strings(t, "index_exclude_ext", CTX)? {
        g.index_exclude_ext = v
            .into_iter()
            .map(|x| x.trim_start_matches('.').to_lowercase())
            .filter(|x| !x.is_empty())
            .collect();
    }
    if let Some(v) = opt_strings(t, "index_exclude_cat", CTX)? {
        g.index_exclude_cat = v
            .into_iter()
            .map(|x| x.trim().to_lowercase())
            .filter(|x| !x.is_empty())
            .collect();
    }
    if let Some(v) = opt_num(t, "index_max_size", CTX)? {
        g.index_max_size = v.max(0.0) as u64;
    }
    if let Some(v) = opt_num(t, "index_interval", CTX)? {
        g.index_interval = v.max(0.0) as u64;
    }
    if let Some(v) = opt_num(t, "index_max_watches", CTX)? {
        g.index_max_watches = v.max(0.0) as u64;
    }
    if let Some(s) = opt_string(t, "index_resources", CTX)? {
        g.index_resources = crate::fileindex::Ressources::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : index_resources « {s} » inconnu (minimal, low, normal)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(s) = opt_string(t, "index_storage", CTX)? {
        g.index_storage = crate::fileindex::Stockage::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : index_storage « {s} » inconnu (auto, ram, disk)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_bool(t, "index_autostart", CTX)? {
        g.index_autostart = v;
    }
    if let Some(v) = opt_bool(t, "autostart", CTX)? {
        g.autostart = v;
    }
    if let Some(v) = opt_bool(t, "desktop_files", CTX)? {
        g.desktop_files = v;
    }
    if let Some(v) = opt_bool(t, "settings_window", CTX)? {
        g.settings_window = v;
    }
    if let Some(v) = opt_bool(t, "float_launched", CTX)? {
        g.float_launched = v;
    }
    if let Some(s) = opt_string(t, "window_profile", CTX)? {
        g.window_profile = crate::window_profile::Profile::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{C} : window_profile « {s} » inconnu (hyprland, windows, macos)",
                C = CTX,
                s = s
            ))
        })?;
    }
    if let Some(s) = opt_string(t, "full_desktop_style", CTX)? {
        g.full_desktop_style = crate::window_profile::Style::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{C} : full_desktop_style « {s} » inconnu (windows, macos, custom)",
                C = CTX,
                s = s
            ))
        })?;
    }
    if let Some(d) = t.get::<Option<Table>>("desktop_styles")? {
        desktop_styles(&d, &mut g.desktop_styles)?;
    }
    if let Some(f) = t.get::<Option<Table>>("focus")? {
        g.desktop_focus = desktop_focus(&f, DesktopFocus::default())?;
    }
    if let Some(v) = opt_bool(t, "hyprbars", CTX)? {
        g.hyprbars = v;
    }
    if let Some(v) = opt_strings(t, "hyprbars_exclude", CTX)? {
        g.hyprbars_exclude = v.into_iter().filter(|s| !s.is_empty()).collect();
    }
    if let Some(v) = opt_string(t, "hyprbars_path", CTX)? {
        g.hyprbars_path = v;
    }
    if let Some(k) = t.get::<Option<Table>>("keys")? {
        const C: &str = "hd.config.keys";
        check_keys(
            &k,
            &[
                "toggle",
                "launcher",
                "hide",
                "settings",
                "lock",
                "leave",
                "media",
                "switch",
                "search",
                "search_desktop",
                "overview",
                "expose",
                "characters",
                "files",
                "terminal",
                "perfmon",
                "assistant",
                "focus_bar",
                "focus_dock",
                "focus_notifications",
                "focus_settings",
                "force_quit",
                "keyboard_access",
                "take",
                "essentials",
                "essentials_off",
                "essential_keys",
                "custom",
            ],
            C,
        )?;
        // Raccourcis personnels (MLG-445) : { { combo = "SUPER + T", app =
        // "firefox" }, { combo = …, command = … }, … } ; false pour aucun.
        match k.get::<Value>("custom")? {
            Value::Nil => {}
            Value::Boolean(false) => g.keys.custom.clear(),
            Value::Table(t) => {
                let mut list = Vec::new();
                for item in t.sequence_values::<Table>() {
                    list.push(custom_key(&item?, C)?);
                }
                g.keys.custom = list;
            }
            v => {
                return Err(err(crate::tr!(
                    "{C} : « custom » attend une liste de raccourcis, pas {p0}",
                    C = C,
                    p0 = v.type_name()
                )));
            }
        }
        if let Some(v) = opt_bool(&k, "media", C)? {
            g.keys.media = v;
        }
        if let Some(v) = opt_bool(&k, "essentials", C)? {
            g.keys.essentials = v;
        }
        // Essentiels coupés : une liste d'identifiants, false pour aucun.
        match k.get::<Value>("essentials_off")? {
            Value::Nil => {}
            Value::Boolean(false) => g.keys.essentials_off.clear(),
            v => {
                let list: Vec<String> = match v {
                    Value::String(s) => vec![s.to_str()?.to_string()],
                    Value::Table(t) => t
                        .sequence_values::<String>()
                        .collect::<mlua::Result<Vec<_>>>()?,
                    v => {
                        return Err(err(crate::tr!(
                            "{C} : « essentials_off » attend une liste d'identifiants, pas {p0}",
                            C = C,
                            p0 = v.type_name()
                        )));
                    }
                };
                for id in &list {
                    if !crate::essentials::CATALOGUE
                        .iter()
                        .any(|e| e.id == id.trim())
                    {
                        return Err(err(crate::tr!(
                            "{C} : essentiel « {id} » inconnu ({p0})",
                            C = C,
                            id = id,
                            p0 = crate::essentials::CATALOGUE
                                .iter()
                                .map(|e| e.id)
                                .collect::<Vec<_>>()
                                .join(", ")
                        )));
                    }
                }
                g.keys.essentials_off = list.iter().map(|s| s.trim().to_string()).collect();
            }
        }
        // Combinaisons choisies pour des essentiels : { ["swap.left"] = "SUPER + CTRL + h" }.
        match k.get::<Value>("essential_keys")? {
            Value::Nil => {}
            Value::Boolean(false) => g.keys.essential_keys.clear(),
            Value::Table(t) => {
                let mut map = std::collections::BTreeMap::new();
                for pair in t.pairs::<String, String>() {
                    let (slot, combo) = pair?;
                    let known = crate::essentials::slots();
                    if !known.iter().any(|s| s == slot.trim()) {
                        return Err(err(crate::tr!(
                            "{C} : essentiel « {id} » inconnu ({p0})",
                            C = C,
                            id = slot,
                            p0 = known.join(", ")
                        )));
                    }
                    if crate::hypr::parse_combo(&combo).is_none() {
                        return Err(err(crate::tr!(
                            "{C} : raccourci « {s} » illisible (ex. \"SUPER + SHIFT + D\")",
                            C = C,
                            s = combo
                        )));
                    }
                    map.insert(slot.trim().to_string(), combo.trim().to_string());
                }
                g.keys.essential_keys = map;
            }
            v => {
                return Err(err(crate::tr!(
                    "{C} : « essential_keys » attend une table, pas {p0}",
                    C = C,
                    p0 = v.type_name()
                )));
            }
        }
        for (name, slot) in [
            ("toggle", &mut g.keys.toggle),
            ("launcher", &mut g.keys.launcher),
            ("hide", &mut g.keys.hide),
            ("settings", &mut g.keys.settings),
            ("lock", &mut g.keys.lock),
            ("leave", &mut g.keys.leave),
            ("switch", &mut g.keys.switch),
            ("search", &mut g.keys.search),
            ("search_desktop", &mut g.keys.search_desktop),
            ("overview", &mut g.keys.overview),
            ("expose", &mut g.keys.expose),
            ("characters", &mut g.keys.characters),
            ("files", &mut g.keys.files),
            ("terminal", &mut g.keys.terminal),
            ("perfmon", &mut g.keys.perfmon),
            ("assistant", &mut g.keys.assistant),
            ("focus_bar", &mut g.keys.focus_bar),
            ("focus_dock", &mut g.keys.focus_dock),
            ("focus_notifications", &mut g.keys.focus_notifications),
            ("focus_settings", &mut g.keys.focus_settings),
            ("force_quit", &mut g.keys.force_quit),
            ("keyboard_access", &mut g.keys.keyboard_access),
        ] {
            match k.get::<Value>(name)? {
                Value::Nil => {}
                Value::Boolean(false) => slot.clear(),
                Value::String(s) => {
                    let s = s.to_str()?.trim().to_string();
                    if !s.is_empty() && crate::hypr::parse_combo(&s).is_none() {
                        return Err(err(crate::tr!(
                            "{C} : raccourci « {s} » illisible (ex. \"SUPER + SHIFT + D\")",
                            C = C,
                            s = s
                        )));
                    }
                    *slot = s;
                }
                v => {
                    return Err(err(crate::tr!(
                        "{C} : « {name} » attend une chaîne ou false, pas {p0}",
                        C = C,
                        name = name,
                        p0 = v.type_name()
                    )));
                }
            }
        }
        // Combinaisons prises à hyprland.lua : une liste, false pour aucune.
        match k.get::<Value>("take")? {
            Value::Nil => {}
            Value::Boolean(false) => g.keys.take.clear(),
            v => {
                let list: Vec<String> = match v {
                    Value::String(s) => vec![s.to_str()?.to_string()],
                    Value::Table(t) => t
                        .sequence_values::<String>()
                        .collect::<mlua::Result<Vec<_>>>()?,
                    v => {
                        return Err(err(crate::tr!(
                            "{C} : « take » attend une liste de raccourcis, pas {p0}",
                            C = C,
                            p0 = v.type_name()
                        )));
                    }
                };
                for s in &list {
                    if crate::hypr::parse_combo(s).is_none() {
                        return Err(err(crate::tr!(
                            "{C} : raccourci « {s} » illisible (ex. \"SUPER + SHIFT + D\")",
                            C = C,
                            s = s
                        )));
                    }
                }
                g.keys.take = list.iter().map(|s| s.trim().to_string()).collect();
            }
        }
    }
    if let Some(s) = opt_string(t, "transition", CTX)? {
        g.transition = Transition::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : transition « {s} » inconnue (fade, slide, none)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_num(t, "crossfade_ms", CTX)? {
        g.crossfade_ms = v.clamp(0.0, 10000.0) as u64;
    }
    if let Some(s) = opt_string(t, "running_apps", CTX)? {
        g.running_apps = RunningApps::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : running_apps « {s} » inconnu (off, workspace, all)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(s) = opt_string(t, "launcher_position", CTX)? {
        g.launcher.position = LauncherPosition::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : launcher_position « {s} » inconnu (bottom, top, left, right)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_num(t, "launcher_size", CTX)? {
        g.launcher.size = v.clamp(24.0, 96.0) as u16;
    }
    if let Some(l) = string_list(t.get("launcher_pinned")?, "launcher_pinned", CTX)? {
        g.launcher.pinned = l
            .into_iter()
            .map(|a| a.trim_end_matches(".desktop").to_string())
            .collect();
    }
    if let Some(v) = opt_bool(t, "lock_blur", CTX)? {
        g.lock.blur = v;
    }
    if let Some(v) = opt_num(t, "lock_dim", CTX)? {
        g.lock.dim = v.clamp(0.0, 0.9) as f32;
    }
    if let Some(v) = opt_string(t, "lock_image", CTX)? {
        g.lock.image = (!v.trim().is_empty()).then(|| expand_path(v.trim(), &b.base_dir));
    }
    if let Some(v) = opt_bool(t, "lock_show_user", CTX)? {
        g.lock.show_user = v;
    }
    if let Some(v) = opt_bool(t, "lock_show_battery", CTX)? {
        g.lock.show_battery = v;
    }
    if let Some(v) = opt_bool(t, "lock_show_media", CTX)? {
        g.lock.show_media = v;
    }
    if let Some(v) = opt_bool(t, "lock_fingerprint", CTX)? {
        g.lock.fingerprint = v;
    }
    if let Some(v) = opt_bool(t, "idle_manage", CTX)? {
        g.idle.manage = v;
    }
    if let Some(v) = opt_bool(t, "idle_video", CTX)? {
        g.idle.video = v;
    }
    if let Some(v) = opt_bool(t, "idle_wake_volume", CTX)? {
        g.idle.wake_volume = v;
    }
    for (key, slot) in [
        ("idle_dim", &mut g.idle.dim),
        ("idle_lock", &mut g.idle.lock),
        ("idle_dpms", &mut g.idle.dpms),
        ("idle_suspend", &mut g.idle.suspend),
        ("idle_screensaver", &mut g.idle.screensaver),
    ] {
        if let Some(v) = opt_num(t, key, CTX)? {
            // Secondes, jusqu'à 24 h ; 0 coupe l'étape.
            *slot = v.clamp(0.0, 86_400.0) as u32;
        }
    }
    if let Some(s) = opt_string(t, "idle_screensaver_scene", CTX)? {
        if !crate::hyprscene::valid_id(&s) {
            return Err(err(crate::tr!(
                "{CTX} : idle_screensaver_scene « {s} » invalide (identifiant de scène : minuscules, chiffres, tirets)",
                CTX = CTX,
                s = s
            )));
        }
        g.idle.screensaver_scene = s;
    }
    for key in ["idle_lid_battery", "idle_lid_ac", "idle_lid_docked"] {
        if let Some(s) = opt_string(t, key, CTX)? {
            let a = LidAction::parse(&s).ok_or_else(|| {
                err(crate::tr!(
                    "{CTX} : {key} « {s} » inconnu (system, suspend, hibernate, lock, screen-off, nothing)",
                    CTX = CTX,
                    key = key,
                    s = s
                ))
            })?;
            match key {
                "idle_lid_battery" => g.idle.lid_battery = a,
                "idle_lid_ac" => g.idle.lid_ac = a,
                _ => g.idle.lid_docked = a,
            }
        }
    }
    if let Some(v) = opt_bool(t, "launcher_show_settings", CTX)? {
        g.launcher.show_settings = v;
    }
    if let Some(s) = opt_string(t, "apps_style", CTX)? {
        g.apps_launcher.style = crate::config::AppsStyle::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : apps_style « {s} » inconnu (auto, sheet, spotlight)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_num(t, "apps_suggestions", CTX)? {
        g.apps_launcher.suggestions = v.clamp(0.0, 16.0) as u8;
    }
    if let Some(s) = t.get::<Option<Table>>("launcher_shape")? {
        g.apps_launcher.shape = launcher_shape(&s)?;
    }
    if let Some(v) = opt_bool(t, "apps_categories", CTX)? {
        g.apps_launcher.categories = v;
    }
    if let Some(v) = opt_bool(t, "apps_unified", CTX)? {
        g.apps_launcher.unified = v;
    }
    if let Some(v) = opt_bool(t, "launcher_show_assistant", CTX)? {
        g.launcher.show_assistant = v;
    }
    if let Some(s) = opt_string(t, "launcher_group", CTX)? {
        g.launcher_group = LauncherGroup::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : launcher_group « {s} » inconnu (none, app, workspace)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(m) = opt_string(t, "mode", CTX)? {
        g.mode = parse_mode(&m, CTX)?;
    }
    if let Some(v) = opt_num(t, "fade_ms", CTX)? {
        g.fade_ms = v.clamp(0.0, 5000.0) as u64;
    }
    if let Some(s) = opt_string(t, "show_on", CTX)? {
        g.show_on = match s.as_str() {
            "all" => ShowOn::All,
            "focused" => ShowOn::Focused,
            "primary" => ShowOn::Primary,
            _ => {
                return Err(err(crate::tr!(
                    "{CTX} : show_on « {s} » inconnu (all, focused, primary)",
                    CTX = CTX,
                    s = s
                )));
            }
        };
    }
    if let Some(v) = opt_bool(t, "close_on_launch", CTX)? {
        g.close_on_launch = v;
    }
    if let Some(s) = opt_string(t, "icon_scope", CTX)? {
        g.icon_scope = crate::config::IconScope::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : icon_scope « {s} » inconnu (global, screen, workspace)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(s) = opt_string(t, "workspace_selector", CTX)? {
        g.workspace_selector = crate::config::WsSelector::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : workspace_selector « {s} » inconnu (relief, rail, thumbnails, icons)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_bool(t, "icon_double_click", CTX)? {
        g.icon_double_click = v;
    }
    if let Some(v) = opt_bool(t, "reduced_transparency", CTX)? {
        g.reduced_transparency = v;
    }
    if let Some(v) = opt_bool(t, "reduced_motion", CTX)? {
        g.reduced_motion = v;
    }
    if let Some(v) = opt_bool(t, "keyboard_access", CTX)? {
        g.keyboard_access = v;
    }
    if let Some(v) = opt_bool(t, "increase_contrast", CTX)? {
        g.increase_contrast = v;
    }
    if let Some(v) = opt_num(t, "text_scale", CTX)? {
        g.text_scale = (v as f32).clamp(0.75, 2.0);
    }
    if let Some(v) = opt_bool(t, "screen_reader", CTX)? {
        g.screen_reader = v;
    }
    if let Some(v) = opt_bool(t, "advanced_settings", CTX)? {
        g.advanced_settings = v;
    }
    if let Some(v) = opt_bool(t, "tour_seen", CTX)? {
        g.tour_seen = v;
    }
    // Liste vide : aucune application (toutes décochées), le défaut étant
    // toutes (MLG-207).
    let app_themes: Value = t.get("app_themes")?;
    if let Value::Table(l) = &app_themes
        && l.raw_len() == 0
        && l.pairs::<Value, Value>().next().is_none()
    {
        g.app_themes.clear();
    } else if let Some(mut list) = string_list(app_themes, "app_themes", CTX)? {
        // Cible retirée (thunar, MLG-251) : admise, sans effet.
        list.retain(|id| !crate::apptheme::RETIRED.contains(&id.as_str()));
        for id in &list {
            if crate::apptheme::target(id).is_none() {
                let known: Vec<&str> = crate::apptheme::TARGETS.iter().map(|t| t.id).collect();
                return Err(err(crate::tr!(
                    "{CTX} : app_themes « {id} » inconnue (connues : {known})",
                    CTX = CTX,
                    id = id,
                    known = known.join(", ")
                )));
            }
        }
        g.app_themes = list.into_iter().collect();
    }
    if let Some(v) = opt_string(t, "icon_theme", CTX)? {
        g.icon_theme = Some(v);
    }
    if let Some(v) = opt_bool(t, "icon_pack", CTX)? {
        g.icon_pack = v;
    }
    if let Some(c) = opt_color(t, "icon_pack_accent", CTX)? {
        g.icon_pack_accent = Some(c);
    }
    if let Some(v) = opt_string(t, "font", CTX)? {
        g.font = Some(v);
    }
    if let Some(v) = opt_num(t, "font_size", CTX)? {
        g.font_size = v.clamp(6.0, 96.0) as f32;
    }
    if let Some(v) = opt_string(t, "terminal", CTX)? {
        g.terminal = v;
    }
    if let Some(v) = opt_num(t, "glass_opacity", CTX)? {
        g.glass_opacity = v.clamp(0.0, 1.0) as f32;
    }
    if let Some(c) = opt_color(t, "background", CTX)? {
        g.background = c;
    }
    if let Some(s) = opt_string(t, "language", CTX)? {
        let l = s.trim().to_lowercase();
        if !["auto", "fr", "en"].contains(&l.as_str()) {
            return Err(err(crate::tr!(
                "{CTX} : language « {s} » inconnue (auto, fr, en)",
                CTX = CTX,
                s = s
            )));
        }
        g.language = l;
    }
    if let Some(s) = opt_string(t, "renderer", CTX)? {
        g.renderer = crate::render::Renderer::from_id(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : renderer « {s} » inconnu (hardware, software)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(s) = opt_string(t, "hyprland_gpu", CTX)? {
        let s = s.trim();
        if !s.is_empty() && !crate::render_gpu::valid_slot(s) {
            return Err(err(crate::tr!(
                "{CTX} : hyprland_gpu « {s} » : adresse PCI attendue (0000:01:00.0), ou vide",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.hyprland_gpu = s.to_string();
    }
    if let Some(s) = opt_string(t, "file_dialog", CTX)? {
        let s = s.trim();
        if !crate::filedialog::valid(s) {
            return Err(err(crate::tr!(
                "{CTX} : file_dialog « {s} » inconnu (gtk, gnome, hyprdesk, none, ou vide)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.file_dialog = s.to_string();
    }
    if let Some(s) = opt_string(t, "dialog_backdrop", CTX)? {
        let s = s.trim();
        if !s.is_empty() && crate::voile::Fond::parse(s).is_none() {
            return Err(err(crate::tr!(
                "{CTX} : dialog_backdrop « {s} » inconnu (blur, dim, none, ou vide)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.dialog_backdrop = s.to_string();
    }
    if let Some(s) = opt_string(t, "settings_layout", CTX)? {
        let s = s.trim();
        if !s.is_empty() && crate::settings_layout::Disposition::parse(s).is_none() {
            return Err(err(crate::tr!(
                "{CTX} : settings_layout « {s} » inconnu (liste, accueil, replis, niveaux, grille, recherche, ou vide)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.settings_layout = s.to_string();
    }
    for (key, slot) in [
        ("locale_apps", &mut g.locale_apps),
        ("locale_formats", &mut g.locale_formats),
    ] {
        if let Some(s) = opt_string(t, key, CTX)? {
            let s = s.trim();
            if !crate::region::valid(s) {
                return Err(err(crate::tr!(
                    "{CTX} : {key} « {s} » : locale inconnue (fr_FR.UTF-8, en_US.UTF-8…, ou vide)",
                    CTX = CTX,
                    key = key,
                    s = s.to_string()
                )));
            }
            *slot = s.to_string();
        }
    }
    if let Some(s) = opt_string(t, "locale_first_weekday", CTX)? {
        let s = s.trim();
        if !s.is_empty() && !crate::region::WEEKDAYS.contains(&s) {
            return Err(err(crate::tr!(
                "{CTX} : locale_first_weekday « {s} » inconnu (monday, sunday, saturday, ou vide)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.locale_first_weekday = s.to_string();
    }
    if let Some(s) = opt_string(t, "locale_hours", CTX)? {
        let s = s.trim();
        if !s.is_empty() && !crate::region::HOURS.contains(&s) {
            return Err(err(crate::tr!(
                "{CTX} : locale_hours « {s} » inconnu (24, 12, ou vide)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.locale_hours = s.to_string();
    }
    if let Some(s) = opt_string(t, "install_mode", CTX)? {
        let s = s.trim();
        if !crate::install_plan::valid(s) {
            return Err(err(crate::tr!(
                "{CTX} : install_mode « {s} » inconnu (full, hyprland, ou vide)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.install_mode = s.to_ascii_lowercase();
    }
    if let Some(s) = opt_string(t, "app_scaling", CTX)? {
        if crate::scaling::Setting::parse(&s).is_none() {
            return Err(err(crate::tr!(
                "{CTX} : app_scaling « {s} » inconnu (auto ou system)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.app_scaling = crate::scaling::setting(&s).value().to_string();
    }
    if let Some(s) = opt_string(t, "font_rendering", CTX)? {
        if crate::textrender::Setting::parse(&s).is_none() {
            return Err(err(crate::tr!(
                "{CTX} : font_rendering « {s} » inconnu (net, doux, hidpi, system, ou « <lissage> <hinting> <ordre> <épaisseur> »)",
                CTX = CTX,
                s = s.to_string()
            )));
        }
        g.font_rendering = crate::textrender::Setting::parse(&s)
            .map(|v| v.value())
            .unwrap_or_default();
    }
    if let Some(s) = opt_string(t, "gpu", CTX)? {
        g.gpu = crate::render::Gpu::from_id(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : gpu « {s} » inconnu (hyprland, low, high)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(n) = opt_num(t, "worker_threads", CTX)? {
        g.worker_threads = crate::render::workers_valid(n).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : worker_threads {n} hors bornes (0 : un par cœur, ou 1 à 64)",
                CTX = CTX,
                n = n
            ))
        })?;
    }
    parse_tiling(t, &mut g.tiling)?;
    if let Some(c) = opt_string(t, "overview_command", CTX)? {
        g.overview_command = c;
    }
    if let Some(po) = t.get::<Option<Table>>("plugin_options")? {
        const C: &str = "hd.config.plugin_options";
        g.plugin_options.clear();
        for pair in po.pairs::<String, Table>() {
            let (plugin, opts) = pair.map_err(|_| {
                err(crate::tr!(
                    "{C} : {{ <plugin> = {{ <option> = <valeur> }} }} attendu",
                    C = C
                ))
            })?;
            let mut m = std::collections::BTreeMap::new();
            for o in opts.pairs::<String, Value>() {
                let (k, v) = o?;
                let v = opt_value(&v).ok_or_else(|| {
                    err(crate::tr!(
                        "{C}.{p}.{k} : booléen, nombre ou texte attendu",
                        C = C,
                        p = plugin,
                        k = k
                    ))
                })?;
                m.insert(k, v);
            }
            g.plugin_options
                .insert(crate::widgets::plugins::canonical(&plugin).to_string(), m);
        }
    }
    if let Some(s) = opt_string(t, "self_update", CTX)? {
        g.self_update = crate::self_update::Mode::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : self_update « {s} » inconnu (off, notify, install)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(v) = opt_num(t, "self_update_hours", CTX)? {
        g.self_update_hours = crate::self_update::clamp_hours(v);
    }
    if let Some(uc) = t.get::<Option<Table>>("update_commands")? {
        const C: &str = "hd.config.update_commands";
        g.update_commands.clear();
        for pair in uc.pairs::<String, Table>() {
            let (source, cmds) = pair.map_err(|_| {
                err(crate::tr!(
                    "{C} : {{ <source> = {{ check = \"…\", upgrade = \"…\" }} }} attendu",
                    C = C
                ))
            })?;
            let check = opt_string(&cmds, "check", C)?.unwrap_or_default();
            let upgrade = opt_string(&cmds, "upgrade", C)?.unwrap_or_default();
            g.update_commands.insert(source, (check, upgrade));
        }
    }
    if let Some(fx) = t.get::<Option<Table>>("fx")? {
        g.fx = crate::fx::parse(&fx).map_err(|e| err(format!("{CTX} : {e}")))?;
    }
    if let Some(h) = t.get::<Option<Table>>("hypr")? {
        g.hypr = crate::hyprset::parse(&h).map_err(|e| err(format!("{CTX} : {e}")))?;
    }
    // Les gestes système par défaut, une fois (HIG ENT-03).
    crate::hyprset::seed_gestures(&mut g.hypr);
    parse_ai(t, g)?;
    if let Some(v) = opt_bool(t, "launcher_smartui", CTX)? {
        g.launcher.smartui = v;
    }
    if let Some(v) = opt_bool(t, "smartui_auto", CTX)? {
        g.launcher.smartui_auto = Some(v);
    }
    if let Some(s) = opt_string(t, "smartui_style", CTX)? {
        g.launcher.smartui_style = s;
    }
    if let Some(s) = opt_string(t, "assistant_mode", CTX)? {
        g.assistant_mode = crate::assistant::AssistantMode::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : assistant_mode « {s} » inconnu (window, terminal)",
                CTX = CTX,
                s = s
            ))
        })?;
    }
    if let Some(list) = string_list(t.get("disabled_plugins")?, "disabled_plugins", CTX)? {
        // Avant le plugin Dock, couper « launcher » coupait le dock : il
        // reste coupé (le lanceur d'applications, lui, est du cœur).
        g.disabled_plugins = list
            .into_iter()
            .map(|p| {
                if p == "launcher" {
                    "dock".to_string()
                } else {
                    p
                }
            })
            .collect();
    }
    if let Some(apps) = t.get::<Option<Table>>("apps")? {
        const C: &str = "hd.config.apps";
        let roles: Vec<&str> = crate::apps::ROLES.iter().map(|r| r.id).collect();
        check_keys(&apps, &roles, C)?;
        for r in &roles {
            if let Some(v) = opt_string(&apps, r, C)? {
                let v = v.trim().trim_end_matches(".desktop").to_string();
                if v.is_empty() {
                    continue;
                }
                // Le terminal choisi est aussi celui de hyprdesk (icônes `terminal = true`).
                if r.eq_ignore_ascii_case("terminal") {
                    g.terminal = crate::apps::terminal_command(&v);
                }
                g.apps.insert(r.to_string(), v);
            }
        }
    }
    match t.get::<Value>("primary")? {
        Value::Nil => {}
        Value::Boolean(false) => g.primary = None,
        Value::String(s) if !s.to_str()?.trim().is_empty() => {
            g.primary = Some(s.to_str()?.trim().to_string());
        }
        v => {
            return Err(err(crate::tr!(
                "{CTX} : « primary » attend un nom d'écran (\"DP-1\") ou false, pas {p0}",
                CTX = CTX,
                p0 = v.type_name()
            )));
        }
    }
    if let Some(l) = string_list(t.get("workspace_dedicated")?, "workspace_dedicated", CTX)? {
        g.workspace_dedicated = l.into_iter().collect();
    }
    if let Some(map) = t.get::<Option<Table>>("forced_modes")? {
        const C: &str = "hd.config.forced_modes";
        g.forced_modes.clear();
        for pair in map.pairs::<Value, Value>() {
            let (k, v) = pair?;
            let (Value::String(k), Value::String(v)) = (k, v) else {
                return Err(err(crate::tr!(
                    "{C} : [\"DP-1\"] ou [\"ws:5\"] = \"no-desktop\" | \"launcher-only\" | \"full-desktop\"",
                    C = C
                )));
            };
            let v = v.to_str()?.to_string();
            if !FORCED_MODES.contains(&v.as_str()) {
                return Err(err(crate::tr!(
                    "{C} : « {v} » n'est pas un mode (no-desktop, launcher-only, full-desktop)",
                    C = C,
                    v = v
                )));
            }
            g.forced_modes.insert(k.to_str()?.to_string(), v);
        }
    }
    if let Some(map) = t.get::<Option<Table>>("screen_zones")? {
        const C: &str = "hd.config.screen_zones";
        g.screen_zones.clear();
        for pair in map.pairs::<Value, Value>() {
            let (k, v) = pair?;
            let (Value::String(k), Value::String(v)) = (k, v) else {
                return Err(err(crate::tr!(
                    "{C} : [\"DP-1\"] = \"1x2\" | \"1x2:1/3\" | \"1x3\" | \"1x3:1/2\" | \"2x2\" | \"3x3\"",
                    C = C
                )));
            };
            let v = v.to_str()?.to_string();
            let Some(split) = crate::zones::Split::parse(&v) else {
                return Err(err(crate::tr!(
                    "{C} : « {v} » n'est pas un découpage (1, 1x2, 1x2:1/3, 1x3, 1x3:1/2, 2x2, 3x3)",
                    C = C,
                    v = v
                )));
            };
            if split.grid != crate::zones::Grid::One {
                g.screen_zones.insert(k.to_str()?.to_string(), split);
            }
        }
    }
    if let Some(p) = t.get::<Option<Table>>("panorama")? {
        g.panorama = crate::panorama::config::from_lua(&p)?;
    }
    if let Some(map) = t.get::<Option<Table>>("screen_colors")? {
        const C: &str = "hd.config.screen_colors";
        g.screen_colors.clear();
        for pair in map.pairs::<Value, Value>() {
            let (k, v) = pair?;
            let (Value::String(k), Value::Table(v)) = (k, v) else {
                return Err(err(crate::tr!(
                    "{C} : [\"DP-1\"] = {{ brightness = 0, contrast = 1, gamma = 1, … }}",
                    C = C
                )));
            };
            let mut a = crate::colors::Adjust::default();
            for f in v.pairs::<String, Value>() {
                let (key, val) = f?;
                if key == "calibration" {
                    let Value::String(p) = val else {
                        return Err(err(crate::tr!(
                            "{C} : calibration attend un chemin de fichier",
                            C = C
                        )));
                    };
                    a.calibration = p.to_str()?.to_string();
                    continue;
                }
                let n = match val {
                    Value::Number(n) => n as f32,
                    Value::Integer(n) => n as f32,
                    _ => {
                        return Err(err(crate::tr!(
                            "{C} : « {key} » attend un nombre",
                            C = C,
                            key = key
                        )));
                    }
                };
                if !a.set(&key, n) {
                    return Err(err(crate::tr!(
                        "{C} : « {key} » inconnu (brightness, contrast, gamma, red, green, blue, gamma_red, gamma_green, gamma_blue, calibration)",
                        C = C,
                        key = key
                    )));
                }
            }
            g.screen_colors.insert(k.to_str()?.to_string(), a);
        }
    }
    if let Some(map) = t.get::<Option<Table>>("workspace_monitors")? {
        const C: &str = "hd.config.workspace_monitors";
        g.workspace_monitors_declared.clear();
        for pair in map.pairs::<Value, Value>() {
            let (k, v) = pair?;
            let Value::String(mon) = k else {
                return Err(err(crate::tr!(
                    "{C} : les clés sont des écrans (\"DP-1\", \"primary\")",
                    C = C
                )));
            };
            let mon = mon.to_str()?.to_string();
            let list = string_list(v, &mon, C)?.unwrap_or_default();
            g.workspace_monitors_declared.insert(mon, list);
        }
    }
    match t.get::<Value>("workspaces")? {
        Value::Nil => {}
        Value::Boolean(false) => g.workspaces = None,
        v => {
            let n = match v {
                Value::Integer(i) => i as f64,
                Value::Number(n) => n,
                _ => f64::NAN,
            };
            if !(1.0..=MAX_WORKSPACES as f64).contains(&n) || n.fract() != 0.0 {
                return Err(err(crate::tr!(
                    "{CTX} : « workspaces » attend un entier de 1 à {MAX_WORKSPACES}, ou false",
                    CTX = CTX,
                    MAX_WORKSPACES = MAX_WORKSPACES
                )));
            }
            g.workspaces = Some(n as u8);
        }
    }
    if let Some(grid) = t.get::<Option<Table>>("grid")? {
        const C: &str = "hd.config.grid";
        check_keys(&grid, &["cell", "gap", "margin", "icon_size"], C)?;
        let px = |k: &str| -> mlua::Result<Option<u16>> {
            Ok(opt_num(&grid, k, C)?.map(|v| v.clamp(0.0, 1024.0) as u16))
        };
        if let Some(v) = px("cell")? {
            g.grid.cell = v.max(16);
        }
        if let Some(v) = px("gap")? {
            g.grid.gap = v;
        }
        if let Some(v) = px("margin")? {
            g.grid.margin = v;
        }
        if let Some(v) = px("icon_size")? {
            g.grid.icon_size = v.max(8);
        }
    }
    if let Some(th) = t.get::<Option<Table>>("theme")? {
        const C: &str = "hd.config.theme";
        check_keys(&th, &["name", "fg", "bg", "accent", "effects"], C)?;
        if let Some(v) = opt_string(&th, "name", C)? {
            g.theme.name = v;
        }
        if let Some(fx) = th.get::<Option<Table>>("effects")? {
            const E: &str = "hd.config.theme.effects";
            let places: Vec<&str> = Place::ALL.iter().map(|p| p.as_str()).collect();
            check_keys(&fx, &places, E)?;
            for place in Place::ALL {
                let Some(e) = fx.get::<Option<Table>>(place.as_str())? else {
                    continue;
                };
                let ctx = format!("{E}.{}", place.as_str());
                check_keys(&e, &["opacity", "blur", "adaptive", "material"], &ctx)?;
                let mut cur = g.theme.effect(place);
                if let Some(v) = opt_num(&e, "opacity", &ctx)? {
                    cur.opacity = v.clamp(0.0, 1.0) as f32;
                }
                if let Some(v) = opt_bool(&e, "blur", &ctx)? {
                    cur.blur = v;
                }
                // Transparence adaptative (MLG-261) : plafond d'opacité,
                // `true` (jusqu'à opaque) ou `false`.
                match e.get::<Value>("adaptive")? {
                    Value::Nil => {}
                    Value::Boolean(b) => cur.adaptive = b.then_some(1.0),
                    Value::Integer(n) => cur.adaptive = Some((n as f32).clamp(0.0, 1.0)),
                    Value::Number(n) => cur.adaptive = Some((n as f32).clamp(0.0, 1.0)),
                    other => {
                        return Err(err(crate::tr!(
                            "{ctx} : « adaptive » attend un plafond d'opacité (0 à 1) ou true/false, pas {p0}",
                            ctx = ctx,
                            p0 = other.type_name()
                        )));
                    }
                }
                // Matériau (MLG-336) : son verre ; l'opacité, le flou et la
                // densification restent ceux écrits ici.
                if let Some(m) = opt_string(&e, "material", &ctx)? {
                    cur.material = match m.as_str() {
                        "theme" => None,
                        name => Some(crate::config::Material::parse(name).ok_or_else(|| {
                            err(crate::tr!(
                                "{ctx} : matériau inconnu « {m} » (transparent, glass_clear, glass_regular, content_surface)",
                                ctx = ctx,
                                m = name
                            ))
                        })?),
                    };
                }
                g.theme.effects.insert(place, cur);
            }
        }
        if let Some(c) = opt_color(&th, "fg", C)? {
            g.theme.fg = c;
        }
        if let Some(c) = opt_color(&th, "bg", C)? {
            g.theme.bg = c;
        }
        if let Some(c) = opt_color(&th, "accent", C)? {
            g.theme.accent = c;
        }
    }
    Ok(())
}

fn hd_wallpaper(b: &mut Builder, t: &Table) -> mlua::Result<()> {
    const CTX: &str = "hd.wallpaper";
    check_keys(
        t,
        &[
            "workspace",
            "monitor",
            "path",
            "rotate",
            "color",
            "fit",
            "span",
        ],
        CTX,
    )?;
    let sel = selector(t, CTX)?;
    let fit = match opt_string(t, "fit", CTX)?.as_deref() {
        None | Some("cover") => Fit::Cover,
        Some("contain") => Fit::Contain,
        Some("fill") => Fit::Fill,
        Some("center") => Fit::Center,
        Some(s) => {
            return Err(err(crate::tr!(
                "{CTX} : fit « {s} » inconnu (cover, contain, fill, center)",
                CTX = CTX,
                s = s
            )));
        }
    };
    let path = opt_string(t, "path", CTX)?;
    let rotate = t.get::<Option<Table>>("rotate")?;
    let color = opt_color(t, "color", CTX)?;
    let source = match (path, rotate, color) {
        (Some(p), None, None) => WallSource::Path(expand_path(&p, &b.base_dir)),
        (None, Some(r), None) => {
            const C: &str = "hd.wallpaper.rotate";
            check_keys(&r, &["dir", "interval", "shuffle"], C)?;
            let dir = opt_string(&r, "dir", C)?
                .ok_or_else(|| err(crate::tr!("{C} : « dir » est requis", C = C)))?;
            let secs = opt_num(&r, "interval", C)?.unwrap_or(600.0);
            if !(1.0..=31_536_000.0).contains(&secs) {
                return Err(err(crate::tr!(
                    "{C} : « interval » doit valoir au moins 1 seconde",
                    C = C
                )));
            }
            WallSource::Rotate {
                dir: expand_path(&dir, &b.base_dir),
                interval: Duration::from_secs_f64(secs),
                shuffle: opt_bool(&r, "shuffle", C)?.unwrap_or(false),
            }
        }
        (None, None, Some(c)) => WallSource::Color(c),
        _ => {
            return Err(err(crate::tr!(
                "{CTX} : indiquer exactement un de « path », « rotate » ou « color »",
                CTX = CTX
            )));
        }
    };
    // span = true : bureau et verrouillage ; "lock" : verrouillage seulement ;
    // "desktop" : bureau seulement.
    let (span, span_lock) = match t.get::<Value>("span")? {
        Value::Nil | Value::Boolean(false) => (false, false),
        Value::Boolean(true) => (true, true),
        Value::String(s) => match s.to_str()?.as_ref() {
            "lock" => (false, true),
            "desktop" => (true, false),
            other => {
                return Err(err(crate::tr!(
                    "{CTX} : span « {other} » inconnu (true, false, \"lock\", \"desktop\")",
                    CTX = CTX,
                    other = other
                )));
            }
        },
        other => {
            return Err(err(crate::tr!(
                "{CTX} : « span » attend true, false, \"lock\" ou \"desktop\", pas {p0}",
                CTX = CTX,
                p0 = other.type_name()
            )));
        }
    };
    if (span || span_lock) && matches!(source, WallSource::Color(_)) {
        return Err(err(crate::tr!(
            "{CTX} : « span » s'applique à une image ou un diaporama, pas à une couleur",
            CTX = CTX
        )));
    }
    b.config.wallpapers.push(WallpaperRule {
        origin: b.origin,
        sel,
        source,
        fit,
        span,
        span_lock,
    });
    Ok(())
}

fn hd_desktop(b: &mut Builder, t: &Table) -> mlua::Result<()> {
    const CTX: &str = "hd.desktop";
    check_keys(t, &["workspace", "monitor", "mode", "inherit"], CTX)?;
    let sel = selector(t, CTX)?;
    let mode = opt_string(t, "mode", CTX)?
        .map(|m| parse_mode(&m, CTX))
        .transpose()?;
    let inherit = opt_bool(t, "inherit", CTX)?.unwrap_or(true);
    b.config.desktops.push(DesktopRule {
        origin: b.origin,
        sel,
        mode,
        inherit,
    });
    Ok(())
}

fn hd_assign(b: &mut Builder, t: &Table) -> mlua::Result<()> {
    const CTX: &str = "hd.assign";
    check_keys(t, &["app", "class", "workspace", "silent"], CTX)?;
    let app = match (opt_string(t, "app", CTX)?, opt_string(t, "class", CTX)?) {
        (Some(a), None) if !a.trim().is_empty() => {
            AppMatch::App(a.trim().trim_end_matches(".desktop").to_string())
        }
        (None, Some(c)) if !c.trim().is_empty() => AppMatch::Class(c.trim().to_string()),
        _ => {
            return Err(err(crate::tr!(
                "{CTX} : indiquer exactement un de « app » (id .desktop) ou « class » (expression régulière)",
                CTX = CTX
            )));
        }
    };
    let workspace = opt_string(t, "workspace", CTX)?
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .ok_or_else(|| err(crate::tr!("{CTX} : « workspace » est requis", CTX = CTX)))?;
    let silent = opt_bool(t, "silent", CTX)?.unwrap_or(false);
    // Une seule affectation par application : la dernière déclarée l'emporte.
    b.config.assigns.retain(|a| a.app != app);
    b.config.assigns.push(AssignRule {
        origin: b.origin,
        app,
        workspace,
        silent,
    });
    Ok(())
}

fn hd_icon(b: &mut Builder, t: &Table) -> mlua::Result<()> {
    const CTX: &str = "hd.icon";
    check_keys(
        t,
        &[
            "workspace",
            "monitor",
            "id",
            "label",
            "app",
            "path",
            "exec",
            "terminal",
            "icon",
            "pos",
        ],
        CTX,
    )?;
    let sel = selector(t, CTX)?;
    let app = opt_string(t, "app", CTX)?;
    let path = opt_string(t, "path", CTX)?;
    let exec = opt_string(t, "exec", CTX)?;
    let terminal = opt_bool(t, "terminal", CTX)?.unwrap_or(false);
    let label = opt_string(t, "label", CTX)?;
    let (kind, default_id) = match (app, path, exec) {
        (Some(a), None, None) => (
            IconKind::App(a.trim_end_matches(".desktop").to_string()),
            format!("app:{a}"),
        ),
        (None, Some(p), None) => (
            IconKind::Path(expand_path(&p, &b.base_dir)),
            format!("path:{p}"),
        ),
        (None, None, Some(c)) => {
            let id = format!("exec:{}", label.as_deref().unwrap_or(&c));
            (IconKind::Exec { cmd: c, terminal }, id)
        }
        _ => {
            return Err(err(crate::tr!(
                "{CTX} : indiquer exactement un de « app », « path » ou « exec »",
                CTX = CTX
            )));
        }
    };
    let pos = match t.get::<Option<Table>>("pos")? {
        None => None,
        Some(p) => {
            let col: f64 = p.get(1)?;
            let row: f64 = p.get(2)?;
            if col < 0.0 || row < 0.0 {
                return Err(err(crate::tr!(
                    "{CTX} : « pos » attend {colonne, ligne} positifs, à partir de 0",
                    CTX = CTX
                )));
            }
            Some((col as u16, row as u16))
        }
    };
    let id = opt_string(t, "id", CTX)?.unwrap_or(default_id);
    if b.config.icons.iter().any(|i| i.id == id && i.sel == sel) {
        return Err(err(crate::tr!(
            "{CTX} : icône « {id} » déclarée deux fois pour le même bureau (préciser « id »)",
            CTX = CTX,
            id = id
        )));
    }
    b.config.icons.push(IconDef {
        origin: b.origin,
        sel,
        id,
        label,
        kind,
        icon: opt_string(t, "icon", CTX)?,
        pos,
    });
    Ok(())
}

fn hd_widget(lua: &Lua, b: &mut Builder, kind: &str, t: &Table, in_bar: bool) -> mlua::Result<()> {
    // Ancien nom (français) d'un plugin livré : lu sous son nom actuel.
    let kind = crate::widgets::plugins::canonical(kind);
    // Migration des copies de modules sérialisées par les anciennes versions.
    // La définition hd.bar reste la seule source de ces identifiants internes.
    if !in_bar
        && b.origin == Origin::Settings
        && opt_string(t, "id", "hd.widget")?.is_some_and(|id| id.starts_with("bar:"))
    {
        tracing::warn!(
            "{}",
            crate::tr!("ancienne copie d'un module de barre ignorée dans settings.lua")
        );
        return Ok(());
    }
    let ctx = format!("hd.widget(\"{kind}\")");
    let ctx = ctx.as_str();
    let common = crate::widgets::COMMON_OPTIONS;
    let (default_interval, default_anchor, kind_v) = if let Some(bi) = crate::widgets::builtin(kind)
    {
        let allowed: Vec<&str> = common.iter().chain(bi.options).copied().collect();
        check_keys(t, &allowed, ctx)?;
        let k = match kind {
            "clock" => WidgetKind::Clock {
                format: opt_string(t, "format", ctx)?.unwrap_or_else(|| "%H:%M".into()),
            },
            "calendar" => WidgetKind::Calendar,
            "controls" => WidgetKind::Controls,
            "launcher" => WidgetKind::Launcher,
            "system" => {
                let show = match t.get::<Option<Table>>("show")? {
                    None => vec![SysItem::Cpu, SysItem::Ram, SysItem::Disk("/".into())],
                    Some(list) => list
                        .sequence_values::<String>()
                        .map(|s| {
                            let s = s?;
                            SysItem::parse(&s)
                                .ok_or_else(|| err(crate::tr!("{ctx} : élément « {s} » inconnu (cpu, ram, load, uptime, disk:<point de montage>)", ctx = ctx, s = s)))
                        })
                        .collect::<mlua::Result<Vec<_>>>()?,
                };
                WidgetKind::System { show }
            }
            "media" => WidgetKind::Media {
                player: opt_string(t, "player", ctx)?.unwrap_or_else(|| "*".into()),
            },
            "command" => {
                let exec = opt_string(t, "exec", ctx)?
                    .ok_or_else(|| err(crate::tr!("{ctx} : « exec » est requis", ctx = ctx)))?;
                let timeout = Duration::from_secs_f64(
                    opt_num(t, "timeout", ctx)?
                        .unwrap_or(10.0)
                        .clamp(0.1, 600.0),
                );
                WidgetKind::Command { exec, timeout }
            }
            "lua" => {
                let f: Function = match t.get::<Value>("render")? {
                    Value::Function(f) => f,
                    _ => {
                        return Err(err(crate::tr!(
                            "{ctx} : « render » doit être une fonction",
                            ctx = ctx
                        )));
                    }
                };
                let mut reg = |f: Function| -> mlua::Result<usize> {
                    b.funcs.push(lua.create_registry_value(f)?);
                    Ok(b.funcs.len() - 1)
                };
                let func = reg(f)?;
                let click = opt_fn(t, "on_click", ctx)?.map(&mut reg).transpose()?;
                let scroll = opt_fn(t, "on_scroll", ctx)?.map(&mut reg).transpose()?;
                let menu = opt_fn(t, "menu", ctx)?.map(&mut reg).transpose()?;
                let toggle = opt_fn(t, "on_toggle", ctx)?.map(&mut reg).transpose()?;
                WidgetKind::Lua {
                    func,
                    click,
                    scroll,
                    menu,
                    toggle,
                }
            }
            other => {
                return Err(err(crate::tr!(
                    "{ctx} : widget intégré « {other} » sans configuration",
                    ctx = ctx,
                    other = other
                )));
            }
        };
        (bi.interval, bi.anchor, k)
    } else if let Some(p) = b.plugins.get(kind) {
        // Plugin : ses options, avec ses valeurs par défaut, passées à render(opts).
        let allowed: Vec<&str> = common
            .iter()
            .copied()
            .chain(p.options.iter().map(String::as_str))
            .collect();
        check_keys(t, &allowed, ctx)?;
        let table: Table = lua.registry_value(&p.table)?;
        let opts = lua.create_table()?;
        if let Some(defaults) = table.get::<Option<Table>>("options")? {
            for pair in defaults.pairs::<Value, Value>() {
                let (k, v) = pair?;
                opts.set(k, v)?;
            }
        }
        let mut explicit = Vec::new();
        for k in &p.options {
            let v: Value = t.get(k.as_str())?;
            if !v.is_nil() {
                opts.set(k.as_str(), v)?;
                explicit.push(k.clone());
            }
        }
        b.plugin_opts
            .push((kind.to_string(), opts.clone(), explicit));
        // Chaque fonction du plugin reçoit ses options : render(o), on_click(o),
        // on_scroll(o, sens), menu(o).
        let bind = |f: Function| -> mlua::Result<Function> {
            lua.load("local f, o = ... return function(...) return f(o, ...) end")
                .set_name("=hyprdesk")
                .call((f, opts.clone()))
        };
        let mut reg = |f: Function| -> mlua::Result<usize> {
            b.funcs.push(lua.create_registry_value(bind(f)?)?);
            Ok(b.funcs.len() - 1)
        };
        let func = reg(table.get("render")?)?;
        let click = opt_fn(&table, "on_click", ctx)?.map(&mut reg).transpose()?;
        let scroll = opt_fn(&table, "on_scroll", ctx)?
            .map(&mut reg)
            .transpose()?;
        let menu = opt_fn(&table, "menu", ctx)?.map(&mut reg).transpose()?;
        let toggle = opt_fn(&table, "on_toggle", ctx)?
            .map(&mut reg)
            .transpose()?;
        (
            p.interval,
            p.anchor,
            WidgetKind::Lua {
                func,
                click,
                scroll,
                menu,
                toggle,
            },
        )
    } else {
        let mut known: Vec<String> = crate::widgets::BUILTINS
            .iter()
            .map(|b| b.id.to_string())
            .collect();
        let mut plugins: Vec<String> = b.plugins.keys().cloned().collect();
        plugins.sort();
        known.extend(plugins);
        return Err(err(crate::tr!(
            "hd.widget : type « {kind} » inconnu (disponibles : {p0} ; plugins dans {p1})",
            kind = kind,
            p0 = known.join(", "),
            p1 = b.base_dir.join("hyprdesk/widgets").display()
        )));
    };
    let anchor = match opt_string(t, "anchor", ctx)? {
        None => default_anchor,
        Some(a) => parse_anchor(&a, ctx)?,
    };
    let interval = opt_num(t, "interval", ctx)?.unwrap_or(default_interval);
    if !(0.1..=31_536_000.0).contains(&interval) {
        return Err(err(crate::tr!(
            "{ctx} : « interval » doit valoir au moins 0.1 seconde",
            ctx = ctx
        )));
    }
    // Identifiant par défaut stable : compté par type ET par origine, pour que
    // les widgets ajoutés dans les réglages ne décalent pas ceux de hyprdesk.lua.
    let n = b
        .config
        .widgets
        .iter()
        .filter(|w| w.type_id == kind && w.origin == b.origin && !w.in_bar)
        .count();
    let default_id = match b.origin {
        Origin::User => format!("{kind}#{n}"),
        Origin::Settings => format!("reglages:{kind}#{n}"),
    };
    let id = opt_string(t, "id", ctx)?.unwrap_or(default_id);
    if b.config.widgets.iter().any(|w| w.id == id) {
        return Err(err(crate::tr!(
            "{ctx} : un widget « {id} » existe déjà (préciser un autre « id »)",
            ctx = ctx,
            id = id
        )));
    }
    b.config.widgets.push(WidgetDef {
        origin: b.origin,
        sel: selector(t, ctx)?,
        id,
        type_id: kind.to_string(),
        kind: kind_v,
        anchor,
        x: opt_num(t, "x", ctx)?.unwrap_or(0.0) as f32,
        y: opt_num(t, "y", ctx)?.unwrap_or(0.0) as f32,
        size: opt_num(t, "size", ctx)?
            .map(|v| v.clamp(0.0, 400.0) as f32)
            .unwrap_or(0.0),
        interval: Duration::from_secs_f64(interval),
        card: opt_bool(t, "card", ctx)?.unwrap_or(true),
        in_bar,
        screen: opt_string(t, "screen", ctx)?
            .map(|s| WidgetScreen::parse(&s))
            .unwrap_or_default(),
        if_missing: opt_string(t, "if_missing", ctx)?
            .map(|s| parse_if_missing(&s, ctx))
            .transpose()?
            .unwrap_or_default(),
        family: opt_string(t, "family", ctx)?
            .map(|s| parse_family(&s, ctx))
            .transpose()?
            .unwrap_or_default(),
    });
    Ok(())
}

/// `hd.bar({ … })` ou `hd.bar(false)`. Un nouvel appel remplace la barre précédente.
/// Zones d'une barre (`left`, `center`, `right`) : modules intégrés, ou widgets
/// de barre créés à la volée (`bar:<préfixe><zone>:<n>`).
/// Les zones du préréglage d'un style : mêmes règles que `bar_zones`, mais
/// alimentées par la composition du style (`BarStyle::preset`).
fn bar_preset_zones(
    lua: &Lua,
    b: &mut Builder,
    style: &BarStyle,
    ctx: &str,
) -> mlua::Result<[Vec<BarItem>; 3]> {
    let mut zones: [Vec<BarItem>; 3] = Default::default();
    for (zi, zone) in ["left", "center", "right"].iter().enumerate() {
        for entry in style.preset()[zi].clone() {
            if let Some(item) = BarItem::builtin(entry.type_id) {
                zones[zi].push(item);
                continue;
            }
            let id = format!("bar:{}:{}", zone, zones[zi].len() + 1);
            let opts = lua.create_table()?;
            opts.set("id", id.as_str())?;
            for (k, v) in entry.options {
                opts.set(*k, *v)?;
            }
            hd_widget(lua, b, entry.type_id, &opts, true)
                .map_err(|e| err(format!("{ctx} : {}", short_lua_error(&e))))?;
            zones[zi].push(BarItem::Widget(id));
        }
    }
    Ok(zones)
}

fn bar_zones(
    lua: &Lua,
    b: &mut Builder,
    t: &Table,
    ctx: &str,
    prefix: &str,
) -> mlua::Result<[Vec<BarItem>; 3]> {
    let mut zones: [Vec<BarItem>; 3] = Default::default();
    for (zi, zone) in ["left", "center", "right"].iter().enumerate() {
        let Some(list) = t.get::<Option<Table>>(*zone)? else {
            continue;
        };
        for (i, entry) in list.sequence_values::<Value>().enumerate() {
            let ctx = format!("{ctx}.{zone}[{}]", i + 1);
            let (kind, opts) = match entry? {
                Value::String(s) => (s.to_str()?.to_string(), lua.create_table()?),
                Value::Table(e) => {
                    let kind: String = e.get(1).map_err(|_| {
                        err(crate::tr!(
                            "{ctx} : le premier élément doit être le nom du module",
                            ctx = ctx
                        ))
                    })?;
                    // Options du widget : toutes les clés nommées.
                    let opts = lua.create_table()?;
                    for pair in e.pairs::<Value, Value>() {
                        let (k, v) = pair?;
                        if let Value::String(_) = k {
                            opts.set(k, v)?;
                        }
                    }
                    (kind, opts)
                }
                v => {
                    return Err(err(crate::tr!(
                        "{ctx} : attend un nom de module ou une table, pas {p0}",
                        ctx = ctx,
                        p0 = v.type_name()
                    )));
                }
            };
            if let Some(item) = BarItem::builtin(&kind) {
                zones[zi].push(item);
                continue;
            }
            // Module retiré (phone, MLG-617) encore dans une barre
            // enregistrée : laissé de côté sans erreur, sauf plugin de
            // l'utilisateur du même nom.
            if crate::widgets::RETIRED.contains(&kind.as_str()) && !b.plugins.contains_key(&kind) {
                continue;
            }
            let id = format!("bar:{prefix}{zone}:{}", i + 1);
            opts.set("id", id.as_str())?;
            hd_widget(lua, b, &kind, &opts, true)
                .map_err(|e| err(format!("{ctx} : {}", short_lua_error(&e))))?;
            zones[zi].push(BarItem::Widget(id));
        }
    }
    Ok(zones)
}

fn hd_bar(lua: &Lua, b: &mut Builder, v: Value) -> mlua::Result<()> {
    const CTX: &str = "hd.bar";
    b.config.widgets.retain(|w| !w.in_bar);
    match b.origin {
        Origin::Settings => b.config.keys_settings.insert("bar".into()),
        Origin::User => b.config.keys_user.insert("bar".into()),
    };
    let t = match v {
        Value::Boolean(false) | Value::Nil => {
            b.config.bar = None;
            return Ok(());
        }
        Value::Table(t) => t,
        v => {
            return Err(err(crate::tr!(
                "{CTX} : attend une table ou false, pas {p0}",
                CTX = CTX,
                p0 = v.type_name()
            )));
        }
    };
    check_keys(
        &t,
        &[
            "monitor",
            "position",
            "height",
            "margin",
            "left",
            "center",
            "right",
            "portrait",
            "compact",
            "style",
            "colors",
            "module_colors",
            "convex",
            "opacity",
            "shape",
            "global_menu",
        ],
        CTX,
    )?;
    // Le style en premier : il propose des défauts de géométrie (le style
    // Graphite se pose en bas, avec une marge). Ce qui est écrit explicitement
    // l'emporte toujours.
    let style = match opt_string(&t, "style", CTX)? {
        None => BarStyle::default(),
        Some(s) => BarStyle::parse(&s).ok_or_else(|| {
            let all: Vec<&str> = crate::config::BAR_STYLES
                .iter()
                .map(|(_, id, _)| *id)
                .collect();
            err(crate::tr!(
                "{CTX} : style « {s} » inconnu ({p0})",
                CTX = CTX,
                s = s,
                p0 = all.join(", ")
            ))
        })?,
    };
    let position = match opt_string(&t, "position", CTX)?.as_deref() {
        None => style.default_position(),
        Some("top") => BarPosition::Top,
        Some("bottom") => BarPosition::Bottom,
        Some("left") => BarPosition::Left,
        Some("right") => BarPosition::Right,
        Some(s) => {
            return Err(err(crate::tr!(
                "{CTX} : position « {s} » inconnue (top, bottom)",
                CTX = CTX,
                s = s
            )));
        }
    };
    let mut height = opt_num(&t, "height", CTX)?
        .unwrap_or(style.default_height() as f64)
        .clamp(16.0, 160.0) as u16;
    // Marge au bord de l'écran ; la zone réservée compte la hauteur et la marge.
    let mut margin = opt_num(&t, "margin", CTX)?
        .unwrap_or(style.default_margin() as f64)
        .clamp(0.0, 32.0) as u16;
    let compact = match opt_string(&t, "compact", CTX)? {
        None => BarCompact::Auto,
        Some(s) => BarCompact::parse(&s).ok_or_else(|| {
            err(crate::tr!(
                "{CTX} : compact « {s} » inconnu (auto, always, never)",
                CTX = CTX,
                s = s
            ))
        })?,
    };
    let mut colors = crate::config::BarColors::default();
    if let Some(c) = t.get::<Option<Table>>("colors")? {
        const C: &str = "hd.bar.colors";
        let keys: Vec<&str> = crate::config::BAR_COLOR_SLOTS
            .iter()
            .map(|(k, _)| *k)
            .collect();
        check_keys(&c, &keys, C)?;
        for k in keys {
            colors.set_slot(k, opt_color_ref(&c, k, C)?);
        }
    }
    // Transparence du fond : 0 (transparent) à 1 (opaque).
    colors.opacity = opt_num(&t, "opacity", CTX)?.map(|v| v.clamp(0.0, 1.0) as f32);
    if let Some(m) = t.get::<Option<Table>>("module_colors")? {
        const C: &str = "hd.bar.module_colors";
        for pair in m.pairs::<String, Value>() {
            let (k, _) = pair?;
            if let Some(c) = opt_color_ref(&m, &k, C)? {
                colors
                    .modules
                    .insert(crate::widgets::plugins::canonical(&k).to_string(), c);
            }
        }
    }
    let mut zones = if t.get::<Option<Table>>("left")?.is_none()
        && t.get::<Option<Table>>("center")?.is_none()
        && t.get::<Option<Table>>("right")?.is_none()
    {
        // Aucune zone écrite : la composition du style s'applique.
        bar_preset_zones(lua, b, &style, CTX)?
    } else {
        bar_zones(lua, b, &t, CTX, "")?
    };
    // Écrans verticaux : leurs propres zones.
    let mut portrait = match t.get::<Option<Table>>("portrait")? {
        None => None,
        Some(p) => {
            const C: &str = "hd.bar.portrait";
            check_keys(&p, &["left", "center", "right"], C)?;
            Some(bar_zones(lua, b, &p, C, "p:")?)
        }
    };
    if style == BarStyle::Graphite {
        // Les anciennes préférences Graphite décrivaient une lame flottante.
        let legacy = zones[0] == [BarItem::Window] && zones[1] == [BarItem::Workspaces];
        if legacy {
            zones[0].clear();
            zones[1].clear();
            if height == 40 && margin == 10 {
                height = style.default_height();
                margin = style.default_margin();
            }
        }
        let launcher = b
            .config
            .widgets
            .iter()
            .find(|w| w.in_bar && matches!(w.kind, WidgetKind::Launcher))
            .map(|w| w.id.clone());
        let id = match launcher {
            Some(id) => id,
            None => {
                let opts = lua.create_table()?;
                opts.set("id", "bar:launcher")?;
                hd_widget(lua, b, "launcher", &opts, true)?;
                "bar:launcher".into()
            }
        };
        let launchers: std::collections::HashSet<_> = b
            .config
            .widgets
            .iter()
            .filter(|w| matches!(w.kind, WidgetKind::Launcher))
            .map(|w| w.id.clone())
            .collect();
        let compose = |zones: &mut [Vec<BarItem>; 3]| {
            for zone in [0, 2] {
                zones[zone]
                    .retain(|item| !matches!(item, BarItem::Widget(id) if launchers.contains(id)));
            }
            let mut found = false;
            zones[1].retain_mut(|item| {
                if matches!(item, BarItem::Widget(id) if launchers.contains(id)) {
                    if found {
                        return false;
                    }
                    *item = BarItem::Widget(id.clone());
                    found = true;
                }
                true
            });
            if !found {
                zones[1].insert(0, BarItem::Widget(id.clone()));
            }
        };
        compose(&mut zones);
        if let Some(p) = &mut portrait {
            compose(p);
        }
    }
    let mut convex = ConvexDef::default();
    if let Some(c) = t.get::<Option<Table>>("convex")? {
        let ctx = "hd.bar.convex";
        check_keys(
            &c,
            &[
                "frame_width",
                "radius",
                "duration",
                "attached_panels",
                "auto_hide",
            ],
            ctx,
        )?;
        convex.frame_width = opt_num(&c, "frame_width", ctx)?
            .unwrap_or(convex.frame_width as f64)
            .clamp(0.0, 20.0) as u16;
        convex.radius = opt_num(&c, "radius", ctx)?
            .unwrap_or(convex.radius as f64)
            .clamp(0.0, 96.0) as u16;
        convex.duration = opt_num(&c, "duration", ctx)?
            .unwrap_or(convex.duration as f64)
            .clamp(0.0, 800.0) as u16;
        convex.attached_panels = opt_bool(&c, "attached_panels", ctx)?.unwrap_or(true);
        convex.auto_hide = opt_bool(&c, "auto_hide", ctx)?.unwrap_or(true);
    }
    let shape = match t.get::<Option<Table>>("shape")? {
        Some(s) => bar_shape(&s)?,
        None => crate::config::BarShape::default(),
    };
    b.config.bar = Some(BarDef {
        monitors: string_list(t.get("monitor")?, "monitor", CTX)?,
        position,
        height,
        margin,
        zones,
        portrait,
        compact,
        style,
        colors,
        convex,
        shape,
        global_menu: match t.get::<Value>("global_menu")? {
            Value::Nil => GlobalMenu::Auto,
            Value::Boolean(true) => GlobalMenu::On,
            Value::Boolean(false) => GlobalMenu::Off,
            Value::String(s) => {
                let s = s.to_str()?.to_string();
                GlobalMenu::parse(&s).ok_or_else(|| {
                    err(crate::tr!(
                        "{CTX} : global_menu « {s} » inconnu (auto, on, off)",
                        CTX = CTX,
                        s = s
                    ))
                })?
            }
            v => {
                return Err(err(crate::tr!(
                    "{CTX} : global_menu doit être \"auto\", true ou false, pas {p0}",
                    CTX = CTX,
                    p0 = v.type_name()
                )));
            }
        },
    });
    Ok(())
}

/// `launcher_shape = { … }` (MLG-278).
fn launcher_shape(t: &Table) -> mlua::Result<crate::config::LauncherShape> {
    use crate::config::{EffectsQuality, EmptyView, LauncherShape, OpenEffect};
    let ctx = "launcher_shape";
    check_keys(
        t,
        &[
            "width",
            "max_height",
            "radius",
            "padding",
            "columns",
            "row_height",
            "max_results",
            "empty_view",
            "backdrop_dim",
            "open_effect",
            "open_duration",
            "anchor",
            "offset",
            "selection_radius",
            "border",
            "shadow",
            "close_on_outside_click",
            "effects_quality",
        ],
        ctx,
    )?;
    let d = LauncherShape::default();
    let n = |k: &str, lo: f64, hi: f64| -> mlua::Result<Option<f64>> {
        Ok(opt_num(t, k, ctx)?.map(|v| v.clamp(lo, hi)))
    };
    let pick = |k: &str| opt_string(t, k, ctx);
    let bad = |k: &str, v: &str, allowed: &str| {
        err(crate::tr!(
            "{ctx} : {k} « {v} » inconnu ({allowed})",
            ctx = ctx,
            k = k,
            v = v,
            allowed = allowed
        ))
    };
    Ok(LauncherShape {
        width: n("width", 360.0, 2000.0)?.map_or(d.width, |v| v as u16),
        max_height: n("max_height", 0.0, 1.0)?.map_or(d.max_height, |v| v as f32),
        radius: n("radius", 0.0, 64.0)?.map_or(d.radius, |v| v as u16),
        padding: n("padding", 0.0, 64.0)?.map_or(d.padding, |v| v as u16),
        columns: n("columns", 2.0, 12.0)?.map_or(d.columns, |v| v as u8),
        row_height: n("row_height", 28.0, 96.0)?.map_or(d.row_height, |v| v as u16),
        max_results: n("max_results", 1.0, 30.0)?.map_or(d.max_results, |v| v as u8),
        empty_view: match pick("empty_view")?.as_deref() {
            None => d.empty_view,
            Some("suggestions" | "recent") => EmptyView::Suggestions,
            Some("favorites") => EmptyView::Favorites,
            Some("field") => EmptyView::Field,
            Some(o) => return Err(bad("empty_view", o, "suggestions, favorites, field")),
        },
        backdrop_dim: n("backdrop_dim", 0.0, 0.9)?.map_or(d.backdrop_dim, |v| v as f32),
        open_effect: match pick("open_effect")?.as_deref() {
            None => d.open_effect,
            Some("fade") => OpenEffect::Fade,
            Some("scale") => OpenEffect::Scale,
            Some("slide") => OpenEffect::Slide,
            Some("none") => OpenEffect::None,
            Some(o) => return Err(bad("open_effect", o, "fade, scale, slide, none")),
        },
        open_duration: n("open_duration", 0.0, 1500.0)?.map_or(d.open_duration, |v| v as u16),
        top: match pick("anchor")?.as_deref() {
            None => d.top,
            Some("center") => false,
            Some("top") => true,
            Some(o) => return Err(bad("anchor", o, "center, top")),
        },
        offset: n("offset", -800.0, 800.0)?.map_or(d.offset, |v| v as i16),
        selection_radius: n("selection_radius", 0.0, 32.0)?
            .map_or(d.selection_radius, |v| v as u16),
        border: n("border", 0.0, 1.0)?.map_or(d.border, |v| v as f32),
        shadow: n("shadow", 0.0, 1.0)?.map_or(d.shadow, |v| v as f32),
        close_on_outside_click: opt_bool(t, "close_on_outside_click", ctx)?
            .unwrap_or(d.close_on_outside_click),
        quality: match pick("effects_quality")?.as_deref() {
            None => d.quality,
            Some("low") => EffectsQuality::Low,
            Some("medium") => EffectsQuality::Medium,
            Some("high") => EffectsQuality::High,
            Some(o) => return Err(bad("effects_quality", o, "low, medium, high")),
        },
    })
}

/// `hd.bar { shape = { … } }` (MLG-277).
fn bar_shape(t: &Table) -> mlua::Result<crate::config::BarShape> {
    use crate::config::{BarAlign, BarLayer, BarLength, BarShape, BarVisibility};
    let ctx = "hd.bar.shape";
    check_keys(
        t,
        &[
            "length",
            "min_length",
            "max_length",
            "alignment",
            "side_margin",
            "layout",
            "radius",
            "padding",
            "item_gap",
            "icon_size",
            "font_size",
            "visibility",
            "show_delay",
            "hide_delay",
            "reveal_zone",
            "reserve_space",
            "layer",
        ],
        ctx,
    )?;
    let d = BarShape::default();
    let px = |key: &str, max: f64| -> mlua::Result<Option<u16>> {
        Ok(opt_num(t, key, ctx)?.map(|v| v.clamp(0.0, max) as u16))
    };
    let length = match t.get::<mlua::Value>("length")? {
        mlua::Value::Nil => Some(d.length),
        mlua::Value::Integer(n) => BarLength::parse(&n.to_string()),
        mlua::Value::Number(n) => BarLength::parse(&n.to_string()),
        mlua::Value::String(s) => BarLength::parse(&s.to_str()?),
        _ => None,
    }
    .map_or_else(
        || {
            Err(err(crate::tr!(
                "{ctx} : « length » attend full, content, un pourcentage (« 60% ») ou des pixels",
                ctx = ctx
            )))
        },
        Ok,
    )?;
    let choice = |key: &str| opt_string(t, key, ctx);
    let alignment = match choice("alignment")?.as_deref() {
        None => d.alignment,
        Some("start" | "left" | "top") => BarAlign::Start,
        Some("center" | "centre") => BarAlign::Center,
        Some("end" | "right" | "bottom") => BarAlign::End,
        Some(o) => {
            return Err(err(crate::tr!(
                "{ctx} : alignement inconnu « {o} » (start, center, end)",
                ctx = ctx,
                o = o
            )));
        }
    };
    let groups = match choice("layout")?.as_deref() {
        None => d.groups,
        Some("continuous" | "continue") => false,
        Some("groups" | "groupes") => true,
        Some(o) => {
            return Err(err(crate::tr!(
                "{ctx} : disposition inconnue « {o} » (continuous, groups)",
                ctx = ctx,
                o = o
            )));
        }
    };
    let visibility = match choice("visibility")?.as_deref() {
        None => d.visibility,
        Some("always") => BarVisibility::Always,
        Some("autohide" | "auto_hide" | "auto-hide") => BarVisibility::AutoHide,
        Some(o) => {
            return Err(err(crate::tr!(
                "{ctx} : visibilité inconnue « {o} » (always, autohide)",
                ctx = ctx,
                o = o
            )));
        }
    };
    let layer = match choice("layer")?.as_deref() {
        None => d.layer,
        Some("top") => BarLayer::Top,
        Some("overlay") => BarLayer::Overlay,
        Some("bottom") => BarLayer::Bottom,
        Some(o) => {
            return Err(err(crate::tr!(
                "{ctx} : couche inconnue « {o} » (top, overlay, bottom)",
                ctx = ctx,
                o = o
            )));
        }
    };
    Ok(BarShape {
        length,
        min_length: px("min_length", 8192.0)?.unwrap_or(d.min_length),
        max_length: px("max_length", 8192.0)?.unwrap_or(d.max_length),
        alignment,
        side_margin: px("side_margin", 400.0)?.unwrap_or(d.side_margin),
        groups,
        radius: px("radius", 64.0)?,
        padding: px("padding", 32.0)?,
        item_gap: px("item_gap", 32.0)?,
        icon_size: px("icon_size", 48.0)?.map(|v| v.max(10)),
        font_size: opt_num(t, "font_size", ctx)?.map(|v| v.clamp(8.0, 32.0) as f32),
        visibility,
        show_delay: px("show_delay", 3000.0)?.unwrap_or(d.show_delay),
        hide_delay: px("hide_delay", 10000.0)?.unwrap_or(d.hide_delay),
        reveal_zone: px("reveal_zone", 40.0)?.unwrap_or(d.reveal_zone).max(1),
        reserve_space: opt_bool(t, "reserve_space", ctx)?.unwrap_or(d.reserve_space),
        layer,
    })
}

fn hd_component(b: &mut Builder, name: &str, t: &Table) -> mlua::Result<()> {
    let ctx = format!("hd.component(\"{name}\")");
    let ctx = ctx.as_str();
    check_keys(t, &["exec", "restart"], ctx)?;
    let exec = opt_string(t, "exec", ctx)?
        .ok_or_else(|| err(crate::tr!("{ctx} : « exec » est requis", ctx = ctx)))?;
    if b.config.components.iter().any(|c| c.name == name) {
        return Err(err(crate::tr!("{ctx} : composant déjà déclaré", ctx = ctx)));
    }
    b.config.components.push(ComponentDef {
        name: name.to_string(),
        exec,
        restart: opt_bool(t, "restart", ctx)?.unwrap_or(true),
    });
    Ok(())
}

fn hd_place(b: &mut Builder, id: &str, t: &Table) -> mlua::Result<()> {
    let ctx = format!("hd.place(\"{id}\")");
    let ctx = ctx.as_str();
    check_keys(
        t,
        &[
            "anchor",
            "x",
            "y",
            "size",
            "card",
            "screen",
            "if_missing",
            "family",
        ],
        ctx,
    )?;
    let patch = PlacePatch {
        anchor: opt_string(t, "anchor", ctx)?
            .map(|a| parse_anchor(&a, ctx))
            .transpose()?,
        x: opt_num(t, "x", ctx)?.map(|v| v as f32),
        y: opt_num(t, "y", ctx)?.map(|v| v as f32),
        size: opt_num(t, "size", ctx)?.map(|v| v.clamp(0.0, 400.0) as f32),
        card: opt_bool(t, "card", ctx)?,
        screen: opt_string(t, "screen", ctx)?.map(|s| WidgetScreen::parse(&s)),
        if_missing: opt_string(t, "if_missing", ctx)?
            .map(|s| parse_if_missing(&s, ctx))
            .transpose()?,
        family: opt_string(t, "family", ctx)?
            .map(|s| parse_family(&s, ctx))
            .transpose()?,
    };
    b.places.push((b.origin, id.to_string(), patch));
    Ok(())
}

/// Applique les `hd.place` une fois tous les widgets déclarés (ceux de
/// hyprdesk.lua compris) ; retient ceux des réglages pour l'écran ⚙.
fn apply_places(b: &mut Builder) {
    for (origin, id, p) in std::mem::take(&mut b.places) {
        let Some(w) = b.config.widgets.iter_mut().find(|w| w.id == id) else {
            if origin == Origin::Settings && !id.starts_with("bar:") {
                // settings.lua est aussi lu seul : conserver le placement généré des widgets utilisateur.
                b.config.placements.insert(
                    id,
                    Placement {
                        anchor: p.anchor.unwrap_or_default(),
                        x: p.x.unwrap_or(0.0),
                        y: p.y.unwrap_or(0.0),
                        size: p.size.unwrap_or(0.0),
                        card: p.card.unwrap_or(true),
                        screen: p.screen.clone().unwrap_or_default(),
                        if_missing: p.if_missing.unwrap_or_default(),
                        family: p.family.unwrap_or_default(),
                    },
                );
            } else {
                tracing::warn!(
                    "{}",
                    crate::tr!("hd.place : aucun widget « {id} »", id = id)
                );
            }
            continue;
        };
        if let Some(v) = p.anchor {
            w.anchor = v;
        }
        if let Some(v) = p.x {
            w.x = v;
        }
        if let Some(v) = p.y {
            w.y = v;
        }
        if let Some(v) = p.size {
            w.size = v;
        }
        if let Some(v) = p.card {
            w.card = v;
        }
        if let Some(v) = p.screen {
            w.screen = v;
        }
        if let Some(v) = p.if_missing {
            w.if_missing = v;
        }
        // Seuls les widgets à plusieurs tailles la prennent : relu dans
        // `hd.widget`, une taille sur un autre serait refusée (HIG SYS-15).
        if let Some(v) = p.family
            && w.kind.has_family()
        {
            w.family = v;
        }
        if origin == Origin::Settings {
            b.config.placements.insert(id, w.placement());
        }
    }
}

/// Exécute une commande shell et rend sa sortie standard (aide `hd.exec`).
/// Budget renouvelé à chaque appel, également appliqué aux coroutines.
fn reset_budget(lua: &Lua) -> mlua::Result<()> {
    set_budget(lua, Duration::from_secs(5))
}

fn set_budget(lua: &Lua, budget: Duration) -> mlua::Result<()> {
    let deadline = std::time::Instant::now() + budget;
    lua.set_global_hook(
        mlua::HookTriggers::new().every_nth_instruction(10_000),
        move |_, _| {
            if std::time::Instant::now() >= deadline {
                Err(err(crate::i18n::tr("budget d'exécution Lua dépassé (5 s)")))
            } else {
                Ok(mlua::VmState::Continue)
            }
        },
    )
}

fn shell_output(cmd: &str) -> mlua::Result<String> {
    static RUNTIME: std::sync::LazyLock<tokio::runtime::Runtime> = std::sync::LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime des commandes Lua")
    });
    match RUNTIME.block_on(crate::processes::output(
        tokio::process::Command::new("sh").args(["-c", cmd]),
        Duration::from_secs(5),
    )) {
        Ok(o) if o.status.code() == Some(127) => Err(err(
            "commande introuvable : vérifier les dépendances du widget",
        )),
        Ok(o) => Ok(String::from_utf8_lossy(&o.stdout).trim_end().to_string()),
        Err(e) => Err(err(e.to_string())),
    }
}

fn install_api(lua: &Lua) -> mlua::Result<()> {
    let hd = lua.create_table()?;

    fn with_builder<R>(
        lua: &Lua,
        f: impl FnOnce(&mut Builder) -> mlua::Result<R>,
    ) -> mlua::Result<R> {
        let cell = lua
            .app_data_ref::<RefCell<Builder>>()
            .ok_or_else(|| err("hd.* appelé hors du chargement de la config"))?;
        let mut b = cell.borrow_mut();
        f(&mut b)
    }

    hd.set(
        "_config",
        lua.create_function(|lua, t: Table| with_builder(lua, |b| hd_config(b, &t)))?,
    )?;
    hd.set(
        "_wallpaper",
        lua.create_function(|lua, t: Table| with_builder(lua, |b| hd_wallpaper(b, &t)))?,
    )?;
    hd.set(
        "_desktop",
        lua.create_function(|lua, t: Table| with_builder(lua, |b| hd_desktop(b, &t)))?,
    )?;
    hd.set(
        "_assign",
        lua.create_function(|lua, t: Table| with_builder(lua, |b| hd_assign(b, &t)))?,
    )?;
    hd.set(
        "_icon",
        lua.create_function(|lua, t: Table| with_builder(lua, |b| hd_icon(b, &t)))?,
    )?;
    hd.set(
        "_widget",
        lua.create_function(|lua, (kind, t): (String, Option<Table>)| {
            let t = match t {
                Some(t) => t,
                None => lua.create_table()?,
            };
            with_builder(lua, |b| hd_widget(lua, b, &kind, &t, false))
        })?,
    )?;
    hd.set(
        "_on",
        lua.create_function(|lua, (event, f): (String, Function)| {
            let ev = HookEvent::parse(&event).ok_or_else(|| {
                err(crate::tr!(
                    "hd.on : événement « {event} » inconnu (show, hide, workspace)",
                    event = event
                ))
            })?;
            let key = lua.create_registry_value(f)?;
            with_builder(lua, |b| {
                b.funcs.push(key);
                let idx = b.funcs.len() - 1;
                b.config.hooks.push((ev, idx));
                Ok(())
            })
        })?,
    )?;
    hd.set(
        "_place",
        lua.create_function(|lua, (id, t): (String, Table)| {
            with_builder(lua, |b| hd_place(b, &id, &t))
        })?,
    )?;
    hd.set(
        "_bar",
        lua.create_function(|lua, v: Value| with_builder(lua, |b| hd_bar(lua, b, v)))?,
    )?;
    hd.set(
        "_component",
        lua.create_function(|lua, (name, t): (String, Table)| {
            with_builder(lua, |b| hd_component(b, &name, &t))
        })?,
    )?;
    hd.set(
        "_disable",
        lua.create_function(|lua, id: String| {
            with_builder(lua, |b| {
                b.disabled.push((b.origin, id));
                Ok(())
            })
        })?,
    )?;
    hd.set(
        "exec",
        lua.create_function(|_, cmd: String| shell_output(&cmd))?,
    )?;
    // Le premier de ces programmes présent dans le PATH, sinon nil : sans
    // shell, car `command -v` d'un absent rend 127 avec dash (Debian), que
    // `hd.exec` prend pour une panne.
    hd.set(
        "has",
        lua.create_function(|_, noms: mlua::Variadic<String>| {
            Ok(noms
                .iter()
                .find(|n| crate::theme_engine::targets::in_path(n))
                .cloned())
        })?,
    )?;
    // État système sans processus (réseau, Bluetooth, énergie, index,
    // notifications), tenu par D-Bus : voir `crate::sources`.
    crate::sources::install(lua, &hd)?;
    // Lance sans attendre, par Hyprland (le programme ne dépend pas de hyprdesk).
    hd.set(
        "spawn",
        lua.create_function(|_, cmd: String| {
            if crate::hypr::exec(&cmd).is_err() {
                let _ = std::process::Command::new("setsid")
                    .args(["-f", "sh", "-c", &cmd])
                    .spawn();
            }
            Ok(())
        })?,
    )?;
    // Traduction : le texte français dans la langue de l'interface (catalogue
    // de hyprdesk, sinon tel quel) ; `hd.lang()` pour les plugins qui ont les leurs.
    hd.set(
        "t",
        lua.create_function(|_, s: String| Ok(crate::i18n::tr(&s).to_string()))?,
    )?;
    hd.set(
        "lang",
        lua.create_function(|_, ()| Ok(crate::i18n::code()))?,
    )?;
    hd.set("version", env!("CARGO_PKG_VERSION"))?;
    // « hyprland » ou « kinesis » : pour un module qui dépend de l'un d'eux.
    hd.set(
        "compositor",
        crate::compositeur::actuel().nom().to_lowercase(),
    )?;
    // Dossier d'exécution privé et vérifié (jamais /tmp partagé) ; absent :
    // nil. Les plugins y rangent leurs fichiers d'état.
    if let Ok(d) = crate::policy::private_runtime() {
        hd.set("runtime_dir", d.display().to_string())?;
    }
    // Fichier secret : créé en 0600, de façon exclusive, sans suivre de lien.
    hd.set(
        "write_private",
        lua.create_function(|_, (path, data): (String, mlua::LuaString)| {
            use std::io::Write;
            let r = crate::policy::create_private(Path::new(&path))
                .and_then(|mut f| f.write_all(&data.as_bytes()));
            Ok(match r {
                Ok(()) => (true, None),
                Err(e) => (false, Some(e.to_string())),
            })
        })?,
    )?;
    // Chemin du hyprdesk en cours : les plugins l'appellent sans dépendre du PATH.
    hd.set(
        "exe",
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "hyprdesk".into()),
    )?;
    lua.globals().set("hd", hd)?;
    // Les fonctions Rust ne connaissent pas la ligne appelante : chaque `hd.x`
    // relance l'erreur au niveau 2, pour qu'elle désigne `fichier:ligne` de
    // l'appel dans la config, comme une erreur Lua ordinaire.
    lua.load(
        r#"
        for _, name in ipairs({ "config", "wallpaper", "desktop", "assign", "icon", "widget", "place", "disable", "component", "bar", "on" }) do
            local f = hd["_" .. name]
            hd["_" .. name] = nil
            hd[name] = function(...)
                local ok, e = pcall(f, ...)
                if not ok then
                    local msg = tostring(e):match("^[^\n]*"):gsub("^runtime error: ", "")
                    error(msg, 2)
                end
            end
        end
        "#,
    )
    .set_name("=hyprdesk")
    .exec()?;
    Ok(())
}

/// État Lua chargé : la config et les fonctions qu'elle référence.
pub struct Loaded {
    pub lua: Lua,
    pub config: Config,
    funcs: Vec<RegistryKey>,
    func_base: usize,
}

impl Loaded {
    fn func(&self, idx: usize) -> mlua::Result<Function> {
        let key =
            self.funcs
                .get(idx.checked_sub(self.func_base).ok_or_else(|| {
                    err(crate::i18n::tr("fonction Lua périmée après rechargement"))
                })?)
                .ok_or_else(|| err(crate::tr!("fonction Lua #{idx} introuvable", idx = idx)))?;
        self.lua.registry_value(key)
    }

    /// Appelle la fonction `render` d'un widget Lua.
    /// Appelle `render` : une chaîne, ou une table { text, icon, tooltip, state, progress, badge }.
    pub fn render(&self, idx: usize) -> Result<Rendered, String> {
        reset_budget(&self.lua).map_err(|e| e.to_string())?;
        let f = self.func(idx).map_err(|e| e.to_string())?;
        let v = f.call::<Value>(()).map_err(|e| short_lua_error(&e))?;
        match v {
            Value::Table(t) => {
                let s = |k: &str| -> Result<Option<String>, String> {
                    opt_string(&t, k, "render").map_err(|e| short_lua_error(&e))
                };
                let state = match s("state")? {
                    None => RenderState::Normal,
                    Some(x) => RenderState::parse(&x).ok_or_else(|| crate::tr!("render : state « {x} » inconnu (normal, active, warning, critical, hidden)", x = x))?,
                };
                Ok(Rendered {
                    text: s("text")?.unwrap_or_default(),
                    icon: s("icon")?,
                    tooltip: s("tooltip")?,
                    state,
                    toggled: opt_bool(&t, "toggled", "render").map_err(|e| short_lua_error(&e))?,
                    progress: match t
                        .get::<Value>("progress")
                        .map_err(|e| short_lua_error(&e))?
                    {
                        Value::Nil => None,
                        Value::Integer(n) => Some((n as f32).clamp(0.0, 1.0)),
                        Value::Number(n) if n.is_finite() => Some((n as f32).clamp(0.0, 1.0)),
                        v => {
                            return Err(crate::tr!(
                                "render : progress doit être un nombre de 0 à 1, pas {t}",
                                t = v.type_name()
                            ));
                        }
                    },
                    badge: match t.get::<Value>("badge").map_err(|e| short_lua_error(&e))? {
                        Value::Nil => None,
                        Value::Integer(n) if n > 0 => Some(n.min(u32::MAX as i64) as u32),
                        Value::Number(n) if n.is_finite() && n >= 1.0 => {
                            Some(n.min(u32::MAX as f64) as u32)
                        }
                        Value::Integer(_) | Value::Number(_) => None,
                        v => {
                            return Err(crate::tr!(
                                "render : badge doit être un nombre, pas {t}",
                                t = v.type_name()
                            ));
                        }
                    },
                })
            }
            other => Ok(Rendered {
                text: scalar_text(&other).map_err(|t| {
                    crate::tr!("render doit rendre une chaîne ou une table, pas {t}", t = t)
                })?,
                ..Default::default()
            }),
        }
    }

    /// Appelle `on_click` (sans argument) ou `on_scroll` (sens ±1).
    pub fn call(&self, idx: usize, arg: Option<i64>) -> Result<(), String> {
        reset_budget(&self.lua).map_err(|e| e.to_string())?;
        let f = self.func(idx).map_err(|e| e.to_string())?;
        match arg {
            Some(a) => f.call::<()>(a),
            None => f.call::<()>(()),
        }
        .map_err(|e| short_lua_error(&e))
    }

    /// Appelle `menu` ; les fonctions `action` des entrées sont rangées dans
    /// `actions`, l'entrée en garde l'index.
    pub fn menu(&self, idx: usize, actions: &mut Vec<Function>) -> Result<Vec<MenuEntry>, String> {
        reset_budget(&self.lua).map_err(|e| e.to_string())?;
        let f = self.func(idx).map_err(|e| e.to_string())?;
        let t: Table = match f.call::<Value>(()).map_err(|e| short_lua_error(&e))? {
            Value::Table(t) => t,
            Value::Nil => return Ok(Vec::new()),
            v => {
                return Err(crate::tr!(
                    "menu doit rendre une liste, pas {p0}",
                    p0 = v.type_name()
                ));
            }
        };
        actions.clear();
        let mut out = Vec::new();
        for v in t.sequence_values::<Value>() {
            match v.map_err(|e| e.to_string())? {
                Value::String(s) if s.to_string_lossy() == "-" => out.push(MenuEntry::Separator),
                Value::Table(e) => {
                    let gs = |k: &str| opt_string(&e, k, "menu").map_err(|e| short_lua_error(&e));
                    if let Some(h) = gs("header")? {
                        out.push(MenuEntry::Header(h));
                        continue;
                    }
                    // Image : un fichier local (`/…` ou `file:///…`) qui existe.
                    if let Some(img) = gs("image")? {
                        let path = img.strip_prefix("file://").unwrap_or(&img).to_string();
                        let path = std::path::PathBuf::from(percent_decode(&path));
                        if path.is_absolute() && path.is_file() {
                            out.push(MenuEntry::Image(path));
                        }
                        continue;
                    }
                    let action = match e.get::<Value>("action").map_err(|e| e.to_string())? {
                        Value::Function(f) => {
                            actions.push(f);
                            Some(actions.len() as i64 - 1)
                        }
                        _ => None,
                    };
                    let flag = |k: &str| opt_bool(&e, k, "menu").map_err(|e| short_lua_error(&e));
                    // `{ input = "…", secret = true, action = function(text) … end }`
                    if let Some(placeholder) = gs("input")? {
                        out.push(MenuEntry::Input {
                            label: gs("label")?,
                            placeholder,
                            secret: flag("secret")?.unwrap_or(false),
                            action,
                        });
                        continue;
                    }
                    out.push(MenuEntry::Item {
                        label: gs("label")?.unwrap_or_default(),
                        detail: gs("detail")?,
                        icon: gs("icon")?,
                        checked: flag("checked")?,
                        enabled: !flag("disabled")?.unwrap_or(false),
                        action,
                        confirm: gs("confirm")?,
                    });
                }
                other => {
                    return Err(crate::tr!(
                        "menu : entrée inattendue ({p0})",
                        p0 = other.type_name()
                    ));
                }
            }
        }
        Ok(out)
    }

    /// Appelle un hook `hd.on` avec `{ event, monitor, workspace }`.
    pub fn hook(
        &self,
        idx: usize,
        event: &str,
        monitor: &str,
        workspace: &str,
    ) -> Result<(), String> {
        reset_budget(&self.lua).map_err(|e| e.to_string())?;
        let f = self.func(idx).map_err(|e| e.to_string())?;
        let t = self.lua.create_table().map_err(|e| e.to_string())?;
        let _ = t.set("event", event);
        let _ = t.set("monitor", monitor);
        let _ = t.set("workspace", workspace);
        f.call::<()>(t).map_err(|e| short_lua_error(&e))
    }
}

fn scalar_text(v: &Value) -> Result<String, &'static str> {
    match v {
        Value::String(s) => Ok(s.to_string_lossy().to_string()),
        Value::Nil => Ok(String::new()),
        Value::Integer(i) => Ok(i.to_string()),
        Value::Number(n) => Ok(n.to_string()),
        v => Err(v.type_name()),
    }
}

/// Première ligne utile d'une erreur Lua (sans la pile d'appels).
pub fn short_lua_error(e: &mlua::Error) -> String {
    let s = e.to_string();
    let line = s.lines().next().unwrap_or(&s).trim();
    let line = line.strip_prefix("runtime error: ").unwrap_or(line);
    line.strip_prefix("syntax error: ")
        .unwrap_or(line)
        .to_string()
}

/// Exécute une source de config. `base_dir` sert aux chemins relatifs et à `require`.
/// Exécute une source de config. `base_dir` sert aux chemins relatifs et à `require`.
#[cfg(test)]
pub fn load_source(src: &str, chunk_name: &str, base_dir: &Path) -> Result<Loaded, String> {
    load_chunks(
        &[(src.to_string(), chunk_name.to_string(), Origin::User)],
        base_dir,
    )
}

/// Exécute plusieurs sources dans le MÊME état Lua, dans l'ordre : ce qui
/// vient après l'emporte (dernière déclaration, dernière valeur de `hd.config`).
pub fn load_chunks(chunks: &[(String, String, Origin)], base_dir: &Path) -> Result<Loaded, String> {
    load_chunks_with(chunks, base_dir, false, &Default::default())
}

/// Bac à sable d'une configuration venue d'ailleurs (archive importée) : ni
/// fichiers, ni commandes, ni chargement de code hors du dossier de
/// l'archive (`io.*`, `os.execute`… rendent `nil, "sandbox"`, `hd.exec` une
/// chaîne vide). Le calcul pur (tables, chaînes, maths, `os.time`/`os.date`)
/// reste permis : c'est ce qu'il faut pour lire les réglages qu'elle déclare.
const SANDBOX: &str = r#"
local function refused() return nil, "sandbox" end
local stub = { __index = function() return refused end }
hd.exec = function() return "" end
hd.spawn = function() end
hd.write_private = refused
io = setmetatable({}, stub)
load = nil
loadfile = nil
dofile = nil
loadstring = nil
if os then
    os = setmetatable(
        { time = os.time, date = os.date, clock = os.clock, difftime = os.difftime },
        stub
    )
end
if package then
    package.loadlib = nil
    package.cpath = ""
    if package.searchers then
        -- Seul le chercheur des modules Lua (package.path) reste.
        package.searchers = { package.searchers[1], package.searchers[2] }
    end
end
"#;

/// Comme [`load_chunks`], dans le bac à sable [`SANDBOX`] : `require` et les
/// plugins ne viennent que de `base_dir/hyprdesk` (et des plugins livrés).
pub fn load_chunks_sandboxed(
    chunks: &[(String, String, Origin)],
    base_dir: &Path,
) -> Result<Loaded, String> {
    load_chunks_with(chunks, base_dir, true, &Default::default())
}

/// Le nom sous lequel `require` demande ce fichier.
fn module_name(fichier: &str) -> Option<String> {
    let nom = fichier.strip_prefix("hyprdesk/")?.strip_suffix(".lua")?;
    Some(nom.strip_suffix("/init").unwrap_or(nom).replace('/', "."))
}

pub(crate) fn load_chunks_with(
    chunks: &[(String, String, Origin)],
    base_dir: &Path,
    sandbox: bool,
    modules: &std::collections::BTreeMap<String, String>,
) -> Result<Loaded, String> {
    let lua = Lua::new();
    reset_budget(&lua).map_err(|e| e.to_string())?;
    let setup = || -> mlua::Result<()> {
        install_api(&lua)?;
        let package: Table = lua.globals().get("package")?;
        let old: String = package.get("path")?;
        let mods = base_dir.join("hyprdesk");
        let path = if sandbox {
            format!("{0}/?.lua;{0}/?/init.lua", mods.display())
        } else {
            format!("{0}/?.lua;{0}/?/init.lua;{old}", mods.display())
        };
        package.set("path", path)?;
        // Modules tenus dans la base avec le Lua personnel : par le nom qu'ils
        // auraient en fichiers (`hyprdesk/<nom>.lua`, `hyprdesk/<nom>/init.lua`).
        let preload: Table = package.get("preload")?;
        for (fichier, source) in modules {
            let Some(nom) = module_name(fichier) else {
                continue;
            };
            let (source, fichier) = (source.clone(), format!("@{fichier}"));
            let charger = lua.create_function(move |lua, args: mlua::MultiValue| {
                lua.load(source.as_str())
                    .set_name(fichier.as_str())
                    .call::<mlua::Value>(args)
            })?;
            preload.set(nom, charger)?;
        }
        if sandbox {
            lua.load(SANDBOX).set_name("=sandbox").exec()?;
            lua.set_memory_limit(64 << 20)?;
        }
        Ok(())
    };
    setup().map_err(|e| format!("initialisation Lua : {e}"))?;
    // Plugins de widgets : chargés avant la config, chacun isolément ; un
    // plugin cassé apparaît en erreur dans le catalogue sans bloquer le reste.
    // Bac à sable : seulement ceux du dossier chargé, pas ceux du poste.
    let plugin_dirs = if sandbox {
        vec![base_dir.join("hyprdesk").join("widgets")]
    } else {
        crate::widgets::plugins::dirs(base_dir)
    };
    let mut catalog = crate::widgets::builtin_types();
    let mut plugins = std::collections::HashMap::new();
    for (id, source) in crate::widgets::plugins::all(&plugin_dirs) {
        let broken = |error: String| WidgetType {
            id: id.clone(),
            name: id.clone(),
            description: String::new(),
            source: match &source {
                crate::widgets::plugins::Source::File(p) => WidgetSource::Plugin(p.clone()),
                crate::widgets::plugins::Source::Bundled(_) => WidgetSource::Bundled,
            },
            anchor: Anchor::TopRight,
            toggleable: false,
            error: Some(error),
            options: Vec::new(),
        };
        if !crate::widgets::plugins::valid_id(&id) {
            catalog.push(broken(
                "nom invalide : minuscules, chiffres, - et _ seulement".into(),
            ));
            continue;
        }
        if crate::widgets::builtin(&id).is_some() {
            catalog.push(broken(format!("« {id} » est le nom d'un widget intégré")));
            continue;
        }
        match load_plugin(&lua, &id, &source) {
            Ok((p, wt)) => {
                plugins.insert(id.clone(), p);
                catalog.push(wt);
            }
            Err(e) => {
                tracing::warn!("plugin {id} : {e}");
                catalog.push(broken(e));
            }
        }
    }
    let config = Config {
        catalog,
        ..Config::default()
    };
    lua.set_app_data(RefCell::new(Builder {
        config,
        funcs: Vec::new(),
        base_dir: base_dir.to_path_buf(),
        origin: Origin::User,
        plugins,
        places: Vec::new(),
        disabled: Vec::new(),
        plugin_opts: Vec::new(),
    }));
    for (src, name, origin) in chunks {
        if let Some(b) = lua.app_data_ref::<RefCell<Builder>>() {
            b.borrow_mut().origin = *origin;
        }
        reset_budget(&lua).map_err(|e| e.to_string())?;
        lua.load(src.as_str())
            .set_name(format!("@{name}"))
            .exec()
            .map_err(|e| short_lua_error(&e))?;
    }
    let mut b = lua
        .remove_app_data::<RefCell<Builder>>()
        .expect("builder posé plus haut")
        .into_inner();
    apply_places(&mut b);
    b.config.general.expand_workspace_monitors();
    // Widgets désactivés depuis les réglages, quelle que soit leur origine.
    for (origin, id) in std::mem::take(&mut b.disabled) {
        match b.config.widgets.iter().position(|w| w.id == id) {
            Some(i) => {
                let w = b.config.widgets.remove(i);
                b.config.disabled.insert(id, w.type_id);
            }
            // settings.lua est aussi lu seul (état de l'écran Réglages) : les
            // widgets de hyprdesk.lua n'y existent pas, mais leur désactivation
            // doit survivre, sinon le prochain enregistrement l'efface et en
            // éteindre un autre rallume celui-ci. Le type se lit dans l'id
            // (`system#0`).
            None if origin == Origin::Settings => {
                let type_id = id
                    .rsplit_once('#')
                    .map(|(t, _)| t)
                    .unwrap_or(&id)
                    .to_string();
                b.config.disabled.insert(id, type_id);
            }
            None => tracing::warn!("hd.disable : aucun widget « {id} »"),
        }
    }
    // Dépendances du widget, après application des désactivations. Aucune
    // source interne ne subsiste si le centre est retiré ou désactivé.
    if b.config
        .widgets
        .iter()
        .any(|w| matches!(w.kind, WidgetKind::Controls))
    {
        for &kind in crate::widgets::controls::SOURCES {
            if !b.config.widgets.iter().any(|w| w.type_id == kind)
                && !b.config.disabled.values().any(|disabled| disabled == kind)
                && b.plugins.contains_key(kind)
            {
                let opts = lua.create_table().map_err(|e| short_lua_error(&e))?;
                opts.set("id", format!("bar:controls:{kind}"))
                    .map_err(|e| short_lua_error(&e))?;
                hd_widget(&lua, &mut b, kind, &opts, true).map_err(|e| short_lua_error(&e))?;
            }
        }
    }
    // Options réglées dans Réglages → Plugins : sur chaque instance, sauf
    // celles écrites sur l'instance elle-même.
    for (kind, opts, explicit) in std::mem::take(&mut b.plugin_opts) {
        let Some(over) = b.config.general.plugin_options.get(&kind) else {
            continue;
        };
        for (k, v) in over {
            if explicit.contains(k) {
                continue;
            }
            let v = match v {
                crate::tiling::OptValue::Bool(x) => Value::Boolean(*x),
                crate::tiling::OptValue::Num(n) => Value::Number(*n),
                crate::tiling::OptValue::Str(s) => {
                    Value::String(lua.create_string(s).map_err(|e| e.to_string())?)
                }
                // Options de plugin : jamais de couleur ni de côtés ; leur
                // forme affichée reste lisible par le plugin.
                other => Value::String(
                    lua.create_string(other.display())
                        .map_err(|e| e.to_string())?,
                ),
            };
            opts.set(k.as_str(), v).map_err(|e| e.to_string())?;
        }
    }
    static NEXT_FUNCTION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let func_base =
        NEXT_FUNCTION.fetch_add(b.funcs.len() + 1, std::sync::atomic::Ordering::Relaxed);
    for widget in &mut b.config.widgets {
        if let WidgetKind::Lua {
            func,
            click,
            scroll,
            menu,
            toggle,
        } = &mut widget.kind
        {
            *func += func_base;
            for id in [click, scroll, menu, toggle].into_iter().flatten() {
                *id += func_base;
            }
        }
    }
    for (_, id) in &mut b.config.hooks {
        *id += func_base;
    }
    Ok(Loaded {
        lua,
        config: b.config,
        funcs: b.funcs,
        func_base,
    })
}

/// Module écrit par l'écran Réglages, à côté de la config de l'utilisateur.
pub fn settings_path(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or(Path::new("."))
        .join("hyprdesk")
        .join("settings.lua")
}

/// Charge `hyprdesk/settings.lua` (s'il existe) PUIS la config de l'utilisateur :
/// le Lua écrit à la main passe après les réglages faits à la souris.
pub fn load_file(path: &Path) -> Result<Loaded, String> {
    let base = path.parent().unwrap_or(Path::new("."));
    let mut chunks = Vec::new();
    let sp = settings_path(path);
    if let Some(src) = settings_source(&sp)? {
        chunks.push((src, sp.display().to_string(), Origin::Settings));
    }
    // hyprdesk.lua absent : permis dès que les Réglages existent (tout s'y
    // règle) ; sans l'un ni l'autre, il n'y a pas de configuration.
    let mut modules = Default::default();
    match super::depot::lire(path) {
        Ok(src) => {
            chunks.push((src, path.display().to_string(), Origin::User));
            modules = super::depot::modules(path);
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !chunks.is_empty() => {}
        Err(e) => return Err(format!("lecture de {} : {e}", super::depot::ou(path))),
    }
    load_chunks_with(&chunks, base, false, &modules)
}

/// Le Lua des Réglages ; `None` s'il n'y en a pas encore. Illisible (Kinesis
/// muet, droits), c'est une erreur : passer pour vide ferait enregistrer des
/// réglages par défaut par-dessus les siens.
fn settings_source(sp: &Path) -> Result<Option<String>, String> {
    super::depot::lire_si_present(sp)
        .map_err(|e| format!("lecture de {} : {e}", super::depot::ou(sp)))
}

/// [`load_file`] dans le bac à sable : configuration d'une archive importée.
pub fn load_file_sandboxed(path: &Path) -> Result<Loaded, String> {
    let base = path.parent().unwrap_or(Path::new("."));
    let mut chunks = Vec::new();
    let sp = settings_path(path);
    if let Ok(src) = std::fs::read_to_string(&sp) {
        chunks.push((src, sp.display().to_string(), Origin::Settings));
    }
    if let Ok(src) = std::fs::read_to_string(path) {
        chunks.push((src, path.display().to_string(), Origin::User));
    }
    load_chunks_sandboxed(&chunks, base)
}

/// `settings.lua` seul, dans le bac à sable (archive importée).
pub fn load_settings_only_sandboxed(config_path: &Path) -> Result<Config, String> {
    let sp = settings_path(config_path);
    let Ok(src) = std::fs::read_to_string(&sp) else {
        return Ok(Config::default());
    };
    let base = config_path.parent().unwrap_or(Path::new("."));
    load_chunks_sandboxed(&[(src, sp.display().to_string(), Origin::Settings)], base)
        .map(|l| l.config)
}

/// Compile sans exécuter : erreur de syntaxe éventuelle d'une source Lua.
pub fn syntax_check(src: &str, chunk_name: &str) -> Result<(), String> {
    Lua::new()
        .load(src)
        .set_name(format!("@{chunk_name}"))
        .into_function()
        .map(|_| ())
        .map_err(|e| short_lua_error(&e))
}

/// Charge SEULEMENT `settings.lua`, pour que l'écran Réglages relise ses propres valeurs.
pub fn load_settings_only(config_path: &Path) -> Result<Config, String> {
    let sp = settings_path(config_path);
    let Some(src) = settings_source(&sp)? else {
        return Ok(Config::default());
    };
    let base = config_path.parent().unwrap_or(Path::new("."));
    load_chunks(&[(src, sp.display().to_string(), Origin::Settings)], base).map(|l| l.config)
}

// ---------------------------------------------------------------------------
// Thread Lua

enum Req {
    Load {
        path: PathBuf,
        reply: oneshot::Sender<Result<Config, String>>,
    },
    Render {
        func: usize,
        reply: oneshot::Sender<Result<Rendered, String>>,
    },
    Call {
        func: usize,
        arg: Option<i64>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Menu {
        func: usize,
        reply: oneshot::Sender<Result<Vec<MenuEntry>, String>>,
    },
    MenuAction {
        action: usize,
        /// Texte saisi (entrée `input`), passé à la fonction Lua.
        arg: Option<String>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Hook {
        funcs: Vec<usize>,
        event: String,
        monitor: String,
        workspace: String,
    },
}

/// Poignée clonable vers le thread qui possède l'état Lua.
#[derive(Clone, Debug)]
pub struct LuaHandle {
    tx: std::sync::mpsc::SyncSender<Req>,
}

impl LuaHandle {
    pub fn spawn() -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Req>(64);
        std::thread::Builder::new()
            .name("hyprdesk-lua".into())
            .spawn(move || {
                let mut current: Option<Loaded> = None;
                // Actions du dernier menu ouvert (fonctions Lua des entrées).
                let mut actions: Vec<Function> = Vec::new();
                let mut action_base = 0usize;
                let mut next_action = 0usize;
                while let Ok(req) = rx.recv() {
                    match req {
                        Req::Load { path, reply } => match load_file(&path) {
                            Ok(l) => {
                                let cfg = l.config.clone();
                                // Réglages de la sauvegarde pour le module de barre.
                                crate::backup::set_live(crate::backup::options(&cfg.general));
                                if reply.send(Ok(cfg)).is_ok() {
                                    actions.clear();
                                    action_base = next_action;
                                    current = Some(l);
                                }
                            }
                            // On garde l'état précédent : la dernière config valide reste active.
                            Err(e) => {
                                let _ = reply.send(Err(e));
                            }
                        },
                        Req::Render { func, reply } => {
                            if reply.is_closed() {
                                continue;
                            }
                            let r = current
                                .as_ref()
                                .ok_or_else(|| "aucune config chargée".to_string())
                                .and_then(|l| l.render(func));
                            let _ = reply.send(r);
                        }
                        Req::Call { func, arg, reply } => {
                            if reply.is_closed() {
                                continue;
                            }
                            let r = current
                                .as_ref()
                                .ok_or_else(|| "aucune config chargée".to_string())
                                .and_then(|l| l.call(func, arg));
                            let _ = reply.send(r);
                        }
                        Req::Menu { func, reply } => {
                            if reply.is_closed() {
                                continue;
                            }
                            let r = current
                                .as_ref()
                                .ok_or_else(|| "aucune config chargée".to_string())
                                .and_then(|l| l.menu(func, &mut actions))
                                .map(|mut entries| {
                                    action_base = next_action;
                                    next_action += actions.len();
                                    for entry in &mut entries {
                                        if let MenuEntry::Item {
                                            action: Some(action),
                                            ..
                                        } = entry
                                        {
                                            *action += action_base as i64;
                                        }
                                    }
                                    entries
                                });
                            let _ = reply.send(r);
                        }
                        Req::MenuAction { action, arg, reply } => {
                            if reply.is_closed() {
                                continue;
                            }
                            let r = match action
                                .checked_sub(action_base)
                                .and_then(|index| actions.get(index))
                            {
                                Some(f) => current
                                    .as_ref()
                                    .ok_or_else(|| "aucune config chargée".to_string())
                                    .and_then(|l| {
                                        reset_budget(&l.lua).map_err(|e| e.to_string())?;
                                        f.call::<()>(arg).map_err(|e| short_lua_error(&e))
                                    }),
                                None => Err("action de menu introuvable".into()),
                            };
                            let _ = reply.send(r);
                        }
                        Req::Hook {
                            funcs,
                            event,
                            monitor,
                            workspace,
                        } => {
                            if let Some(l) = &current {
                                for f in funcs {
                                    if let Err(e) = l.hook(f, &event, &monitor, &workspace) {
                                        tracing::warn!("hook hd.on(\"{event}\") : {e}");
                                    }
                                }
                            }
                        }
                    }
                }
            })
            .expect("lancement du thread Lua");
        LuaHandle { tx }
    }

    pub async fn load(&self, path: PathBuf) -> Result<Config, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Req::Load { path, reply })
            .map_err(|_| "thread Lua arrêté".to_string())?;
        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "thread Lua occupé : délai dépassé".to_string())?
            .map_err(|_| "thread Lua arrêté".to_string())?
    }

    pub async fn render(&self, func: usize) -> Result<Rendered, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Req::Render { func, reply })
            .map_err(|_| "thread Lua arrêté".to_string())?;
        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "thread Lua occupé : délai dépassé".to_string())?
            .map_err(|_| "thread Lua arrêté".to_string())?
    }

    pub async fn call(&self, func: usize, arg: Option<i64>) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Req::Call { func, arg, reply })
            .map_err(|_| "thread Lua arrêté".to_string())?;
        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "thread Lua occupé : délai dépassé".to_string())?
            .map_err(|_| "thread Lua arrêté".to_string())?
    }

    pub async fn menu(&self, func: usize) -> Result<Vec<MenuEntry>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Req::Menu { func, reply })
            .map_err(|_| "thread Lua arrêté".to_string())?;
        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "thread Lua occupé : délai dépassé".to_string())?
            .map_err(|_| "thread Lua arrêté".to_string())?
    }

    pub async fn menu_action(&self, action: usize, arg: Option<String>) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Req::MenuAction { action, arg, reply })
            .map_err(|_| "thread Lua arrêté".to_string())?;
        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| "thread Lua occupé : délai dépassé".to_string())?
            .map_err(|_| "thread Lua arrêté".to_string())?
    }

    pub fn hook(&self, funcs: Vec<usize>, event: &str, monitor: &str, workspace: &str) {
        if funcs.is_empty() {
            return;
        }
        let _ = self.tx.try_send(Req::Hook {
            funcs,
            event: event.into(),
            monitor: monitor.into(),
            workspace: workspace.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les gestes système par défaut paraissent au chargement ; une marque
    /// posée sans geste les garde absents (HIG ENT-03).
    #[test]
    fn gestes_systeme_au_chargement() {
        let h = load("hd.config({})").unwrap().config.general.hypr;
        assert!(h.gestures_seeded);
        assert_eq!(h.gestures.len(), crate::hyprset::DEFAULT_GESTURES.len());
        let h = load(
            "hd.config({ hypr = { gestures_seeded = true, gestures_added = { \"hyprdesk:expose\" } } })",
        )
        .unwrap()
        .config
        .general
        .hypr;
        assert!(h.gestures.is_empty());
        // Marque d'avant l'Exposé (MLG-363) : seul le geste ajouté depuis paraît.
        let h = load("hd.config({ hypr = { gestures_seeded = true } })")
            .unwrap()
            .config
            .general
            .hypr;
        let actions: Vec<&str> = h
            .gestures
            .iter()
            .filter_map(|g| g["action"].as_str())
            .collect();
        assert_eq!(actions, ["hyprdesk:expose"]);
    }

    #[test]
    fn theme_des_applications_actif_par_defaut() {
        // Rien de réglé : toutes les applications ; liste vide : aucune.
        let all = load("hd.config({})").unwrap().config.general.app_themes;
        assert!(all.contains("kitty") && all.contains("gtk"), "{all:?}");
        let none = load("hd.config({ app_themes = {} })").unwrap();
        assert!(none.config.general.app_themes.is_empty());
        let one = load("hd.config({ app_themes = { 'kitty' } })").unwrap();
        assert_eq!(one.config.general.app_themes.len(), 1);
        // Config d'avant MLG-251 : thunar admis, ignoré.
        let old = load("hd.config({ app_themes = { 'kitty', 'thunar' } })").unwrap();
        assert_eq!(old.config.general.app_themes.len(), 1);
    }

    #[test]
    fn anciens_noms_francais_lus_sous_le_nom_actuel() {
        // Widgets livrés renommés, style de barre et couleurs de module :
        // une configuration d'avant le renommage se charge à l'identique.
        let l = load(
            "hd.widget('majs',{id='majs'}) \
             hd.bar({style='convexe',right={'reseau','batterie'},module_colors={reseau='#112233'}}) \
             hd.config({plugin_options={majs={texte=false}}})",
        )
        .unwrap();
        let c = &l.config;
        let types: Vec<&str> = c.widgets.iter().map(|w| w.type_id.as_str()).collect();
        assert!(
            types.contains(&"updates") && types.contains(&"network") && types.contains(&"battery")
        );
        assert!(
            !types
                .iter()
                .any(|t| ["majs", "reseau", "batterie"].contains(t))
        );
        let bar = c.bar.as_ref().unwrap();
        assert_eq!(bar.style, crate::config::BarStyle::Convexe);
        assert!(bar.colors.modules.contains_key("network"));
        assert!(c.general.plugin_options.contains_key("updates"));
    }

    #[test]
    fn controls_share_plugin_sources_and_preserve_existing_bar_zones() {
        let loaded = load("hd.widget('network',{id='network'}) hd.bar({left={'workspaces'},right={'controls','volume'}})").unwrap();
        assert_eq!(
            loaded
                .config
                .widgets
                .iter()
                .filter(|w| w.type_id == "network")
                .count(),
            1
        );
        assert_eq!(
            loaded
                .config
                .widgets
                .iter()
                .filter(|w| w.type_id == "bluetooth")
                .count(),
            1
        );
        assert_eq!(
            loaded.config.bar.as_ref().unwrap().zones[2],
            vec![BarItem::Widget("bar:right:1".into()), BarItem::Volume]
        );
        let settings = crate::settings::BarSettings::from_config(&loaded.config);
        assert_eq!(settings.zones[2][0].type_id, "controls");
        let later = load("hd.bar({right={'controls'}}) hd.widget('network',{id='later'})").unwrap();
        assert_eq!(
            later
                .config
                .widgets
                .iter()
                .filter(|w| w.type_id == "network")
                .count(),
            1
        );
        // Une seconde déclaration remplace aussi les dépendances internes.
        let replaced = load("hd.bar({right={'controls'}}) hd.bar({right={'volume'}})").unwrap();
        assert!(
            !replaced
                .config
                .widgets
                .iter()
                .any(|w| w.id.starts_with("bar:controls:"))
        );
    }

    #[test]
    fn controls_is_a_registered_widget_with_standard_lifecycle() {
        assert!(BarItem::builtin("controls").is_none());
        let loaded =
            load("hd.widget('controls',{id='center',screen='all',x=24,card=true})").unwrap();
        assert!(
            loaded
                .config
                .catalog
                .iter()
                .any(|t| t.id == "controls" && t.toggleable && t.source == WidgetSource::Builtin)
        );
        let w = loaded
            .config
            .widgets
            .iter()
            .find(|w| w.id == "center")
            .unwrap();
        assert!(matches!(w.kind, WidgetKind::Controls));
        assert!(!w.in_bar);
        assert_eq!(w.x, 24.0);
        assert_eq!(w.screen, WidgetScreen::All);
        let disabled = load("hd.widget('controls',{id='center'}) hd.disable('center')").unwrap();
        assert!(disabled.config.widgets.is_empty());
        assert_eq!(
            disabled.config.disabled.get("center").map(String::as_str),
            Some("controls")
        );
        let disabled_bar = load("hd.bar({right={'controls'}}) hd.disable('bar:right:1')").unwrap();
        assert!(disabled_bar.config.widgets.is_empty());
        // Module retiré (MLG-617) : la barre se charge sans lui.
        let retired = load("hd.bar({right={'phone','volume'}})").unwrap();
        assert_eq!(
            retired.config.bar.as_ref().unwrap().zones[2],
            [BarItem::Volume]
        );
        let shared = load("hd.widget('controls') hd.bar({right={'controls'}})").unwrap();
        for kind in crate::widgets::controls::SOURCES {
            assert_eq!(
                shared
                    .config
                    .widgets
                    .iter()
                    .filter(|w| &w.type_id == kind)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn toggle_callbacks_are_stable_across_renders_and_reject_stale_states() {
        let source = "local on=false hd.widget('lua',{render=function() return {text='Wi-Fi',toggled=on} end,on_toggle=function() on=not on end})";
        let previous = load(source).unwrap();
        let current = load(source).unwrap();
        let WidgetKind::Lua {
            func,
            toggle: Some(toggle),
            ..
        } = current.config.widgets[0].kind
        else {
            panic!()
        };
        let WidgetKind::Lua {
            toggle: Some(old), ..
        } = previous.config.widgets[0].kind
        else {
            panic!()
        };
        assert!(current.call(old, None).is_err());
        assert_eq!(current.render(func).unwrap().toggled, Some(false));
        current.call(toggle, None).unwrap();
        assert_eq!(current.render(func).unwrap().toggled, Some(true));
        current.call(toggle, None).unwrap();
        assert_eq!(current.render(func).unwrap().toggled, Some(false));
    }

    /// `badge` : un compte en ovale sur le module ; 0 ou négatif, aucun ;
    /// autre chose qu'un nombre, une erreur lisible.
    #[test]
    fn render_badge() {
        let badge = |v: &str| {
            let l = load(&format!(
                "hd.widget('lua',{{render=function() return {{icon='x',badge={v}}} end}})"
            ))
            .unwrap();
            let WidgetKind::Lua { func, .. } = l.config.widgets[0].kind else {
                panic!()
            };
            l.render(func).map(|r| r.badge)
        };
        assert_eq!(badge("12"), Ok(Some(12)));
        assert_eq!(badge("3.0"), Ok(Some(3)));
        assert_eq!(badge("0"), Ok(None));
        assert_eq!(badge("-4"), Ok(None));
        assert_eq!(badge("nil"), Ok(None));
        assert!(badge("'12'").unwrap_err().contains("badge"));
    }

    fn load(src: &str) -> Result<Loaded, String> {
        load_source(src, "test.lua", Path::new("/cfg"))
    }

    /// Plugin Dock : un ancien « launcher » coupé coupe le dock ; le lanceur
    /// d'applications, du cœur, reste actif.
    #[test]
    fn ancien_lanceur_coupe_devient_dock_coupe() {
        let c = load(r#"hd.config({ disabled_plugins = { "launcher", "bar" } })"#)
            .unwrap()
            .config;
        assert!(!c.plugin_on("dock") && !c.plugin_on("bar"));
        assert!(c.plugin_on("launcher"));
        let c = load(r#"hd.config({ disabled_plugins = { "dock" } })"#)
            .unwrap()
            .config;
        assert!(!c.plugin_on("dock") && c.plugin_on("launcher"));
    }

    /// MLG-134 : services D-Bus joignables, le `render` périodique des widgets
    /// intégrés de la barre ne lance aucun processus ; injoignables, il
    /// reprend son ancien chemin `hd.exec`.
    #[test]
    fn widgets_integres_rendus_sans_processus() {
        let bundled = |id: &str| {
            crate::widgets::plugins::BUNDLED
                .iter()
                .find(|(i, _)| *i == id)
                .unwrap()
                .1
        };
        let render = |lua: &Lua, id: &str| -> mlua::Result<Table> {
            let w: Table = lua.load(bundled(id)).set_name(id).eval()?;
            let opts: Table = match w.get::<Option<Table>>("options")? {
                Some(t) => t,
                None => lua.create_table()?,
            };
            w.get::<Function>("render")?.call(opts)
        };
        let lua = Lua::new();
        install_api(&lua).unwrap();
        lua.load(
            r#"
            hd.exec = function(cmd) error("processus lancé : " .. cmd) end
            hd.network = function() return { state = "connected", connected = true, wifi_enabled = true,
                connections = { { name = "docker0", type = "bridge", active = true, external = true, primary = false },
                                { name = "Maison", type = "wifi", active = true, external = false, primary = true,
                                  ssid = "Maison", strength = 80 } } } end
            hd.bluetooth = function() return { adapter = true, powered = true,
                devices = { { name = "Casque", address = "AA:BB", paired = true, connected = true, battery = 50 } } } end
            hd.power_profile = function() return { active = "balanced", profiles = { "balanced" } } end
            hd.batteries = function() return {} end
            hd.index_status = function() return { phase = "scan", fichiers = 0, progression = 12 } end
            hd.notifications = function() return { source = "hyprdesk", dnd = true, count = 2, list = {} } end
            "#,
        )
        .exec()
        .unwrap();
        let r = render(&lua, "network").unwrap();
        assert_eq!(
            r.get::<String>("icon").unwrap(),
            "network-wireless-signal-excellent-symbolic"
        );
        assert!(r.get::<bool>("toggled").unwrap());
        let r = render(&lua, "bluetooth").unwrap();
        assert_eq!(r.get::<String>("state").unwrap(), "active");
        assert!(r.get::<String>("tooltip").unwrap().contains("Casque"));
        let r = render(&lua, "battery").unwrap();
        assert_eq!(
            r.get::<String>("icon").unwrap(),
            "power-profile-balanced-symbolic"
        );
        let r = render(&lua, "index").unwrap();
        assert!(r.get::<String>("text").unwrap().contains("12"));
        let r = render(&lua, "notifications").unwrap();
        assert_eq!(
            r.get::<String>("icon").unwrap(),
            "notifications-disabled-symbolic"
        );

        // MLG-374 : sauvegarde, d'après hd.backup_status, sans processus.
        let backup = |lua: &Lua, status: &str| -> Table {
            lua.load(format!("hd.backup_status = function() return {status} end"))
                .exec()
                .unwrap();
            render(lua, "backup").unwrap()
        };
        let r = backup(
            &lua,
            r#"{ state = "unconfigured", percent = 0, text = "", restic = false }"#,
        );
        assert_eq!(r.get::<String>("state").unwrap(), "normal");
        assert!(
            r.get::<String>("tooltip")
                .unwrap()
                .contains("non configurée")
        );
        let r = backup(
            &lua,
            r#"{ state = "running", percent = 0.42, text = "en cours", restic = true }"#,
        );
        assert_eq!(r.get::<String>("state").unwrap(), "active");
        assert_eq!(r.get::<String>("text").unwrap(), "42 %");
        assert!((r.get::<f64>("progress").unwrap() - 0.42).abs() < 1e-9);
        let r = backup(
            &lua,
            r#"{ state = "failed", percent = 0, text = "Échec", restic = true }"#,
        );
        assert_eq!(r.get::<String>("state").unwrap(), "critical");
        assert_eq!(r.get::<String>("tooltip").unwrap(), "Échec");
        let r = backup(
            &lua,
            r#"{ state = "ok", percent = 0, text = "Dernière", restic = false }"#,
        );
        assert_eq!(
            r.get::<String>("state").unwrap(),
            "critical",
            "restic absent"
        );
        assert!(r.get::<String>("tooltip").unwrap().contains("restic"));
        for (st, want) in [
            ("waiting", "warning"),
            ("late", "warning"),
            ("never", "warning"),
            ("ok", "normal"),
        ] {
            let r = backup(
                &lua,
                &format!(r#"{{ state = "{st}", percent = 0, text = "t", restic = true }}"#),
            );
            assert_eq!(r.get::<String>("state").unwrap(), want, "{st}");
        }

        // MLG-428 : partage d'écran, d'après hd.screencast, sans processus ;
        // hors partage (ou sans socket d'événements), caché.
        let partage = |lua: &Lua, s: &str| -> Table {
            lua.load(format!("hd.screencast = function() return {s} end"))
                .exec()
                .unwrap();
            render(lua, "screencast").unwrap()
        };
        assert_eq!(
            partage(&lua, "nil").get::<String>("state").unwrap(),
            "hidden"
        );
        let rien = r#"{ active = false, count = 0, kind = "other", name = "" }"#;
        assert_eq!(
            partage(&lua, rien).get::<String>("state").unwrap(),
            "hidden"
        );
        let r = partage(
            &lua,
            r#"{ active = true, count = 1, kind = "window", name = "Réunion" }"#,
        );
        assert_eq!(r.get::<String>("state").unwrap(), "active");
        assert_eq!(r.get::<String>("icon").unwrap(), "screen-shared-symbolic");
        assert!(r.get::<String>("tooltip").unwrap().contains("« Réunion »"));
        let r = partage(
            &lua,
            r#"{ active = true, count = 1, kind = "screen", name = "DP-1" }"#,
        );
        assert!(r.get::<String>("tooltip").unwrap().contains("DP-1"));
        let r = partage(
            &lua,
            r#"{ active = true, count = 2, kind = "other", name = "" }"#,
        );
        assert!(r.get::<String>("tooltip").unwrap().contains('2'));

        // MLG-429 : contrôle à distance, d'après hd.remote_desktop, sans
        // processus ; hors session, caché ; Arrêter dans le menu.
        let distant = |lua: &Lua, s: &str| -> Table {
            lua.load(format!(
                "hd.remote_desktop = function() return {s} end\n\
                 hd.remote_desktop_stop = function(p) arret = p or '*' return true end"
            ))
            .exec()
            .unwrap();
            render(lua, "remotedesktop").unwrap()
        };
        assert_eq!(
            distant(&lua, "nil").get::<String>("state").unwrap(),
            "hidden"
        );
        let rien = r#"{ active = false, count = 0, app = "", sessions = {} }"#;
        assert_eq!(
            distant(&lua, rien).get::<String>("state").unwrap(),
            "hidden"
        );
        let une = r#"{ active = true, count = 1, app = "RustDesk",
            sessions = { { path = "/s/1", app = "RustDesk" } } }"#;
        let r = distant(&lua, une);
        assert_eq!(r.get::<String>("state").unwrap(), "active");
        assert_eq!(
            r.get::<String>("icon").unwrap(),
            "preferences-desktop-remote-desktop-symbolic"
        );
        assert!(r.get::<String>("tooltip").unwrap().contains("RustDesk"));
        let menu = |lua: &Lua| -> Vec<(String, Option<Function>)> {
            let w: Table = lua.load(bundled("remotedesktop")).eval().unwrap();
            let m: Table = w.get::<Function>("menu").unwrap().call(()).unwrap();
            m.sequence_values::<Value>()
                .filter_map(|v| match v.unwrap() {
                    Value::Table(t) => t
                        .get::<Option<String>>("label")
                        .unwrap()
                        .map(|l| (l, t.get::<Option<Function>>("action").unwrap())),
                    _ => None,
                })
                .collect()
        };
        let m = menu(&lua);
        let (_, arrêter) = m.iter().find(|(_, a)| a.is_some()).expect("Arrêter");
        arrêter.as_ref().unwrap().call::<()>(()).unwrap();
        assert_eq!(lua.globals().get::<String>("arret").unwrap(), "*");
        let deux = r#"{ active = true, count = 2, app = "B",
            sessions = { { path = "/s/1", app = "A" }, { path = "/s/2", app = "B" } } }"#;
        let r = distant(&lua, deux);
        assert!(r.get::<String>("tooltip").unwrap().contains('2'));
        let m = menu(&lua);
        let actions: Vec<&(String, Option<Function>)> =
            m.iter().filter(|(_, a)| a.is_some()).collect();
        assert_eq!(actions.len(), 3, "une par session, puis tout arrêter");
        actions[1].1.as_ref().unwrap().call::<()>(()).unwrap();
        assert_eq!(lua.globals().get::<String>("arret").unwrap(), "/s/2");

        // MLG-485 : caméra et micro en usage, d'après hd.media_in_use ;
        // rien ne s'en sert (ou seul l'écran est partagé) : caché.
        let appareils = |lua: &Lua, s: &str| -> Table {
            lua.load(format!("hd.media_in_use = function() return {s} end"))
                .exec()
                .unwrap();
            render(lua, "privacy").unwrap()
        };
        assert_eq!(
            appareils(&lua, "nil").get::<String>("state").unwrap(),
            "hidden"
        );
        let écran = r#"{ active = true, camera = {}, microphone = {},
            screen = { { name = "OBS", icon = "" } } }"#;
        assert_eq!(
            appareils(&lua, écran).get::<String>("state").unwrap(),
            "hidden"
        );
        let r = appareils(
            &lua,
            r#"{ active = true, camera = { { name = "Brave", icon = "brave-browser", pid = 1 } },
                microphone = { { name = "Brave", icon = "" }, { name = "Discord", icon = "" } },
                screen = {} }"#,
        );
        assert_eq!(r.get::<String>("state").unwrap(), "active");
        assert_eq!(r.get::<String>("icon").unwrap(), "camera-web-symbolic");
        let t = r.get::<String>("tooltip").unwrap();
        assert!(t.contains("Brave") && t.contains("Discord"), "{t}");
        let r = appareils(
            &lua,
            r#"{ active = true, camera = {}, microphone = { { name = "Discord", icon = "" } }, screen = {} }"#,
        );
        assert_eq!(
            r.get::<String>("icon").unwrap(),
            "audio-input-microphone-symbolic"
        );

        // MLG-162 : GPU sur vfio-pci, sans processus ; sans passthrough, caché.
        lua.load(
            r#"
            hd.exe = "/usr/bin/hyprdesk"
            hd.gpus = function() return { { address = "0000:01:00.0", name = "GeForce RTX 3070",
                driver = "vfio-pci", state = "vfio", boot = "vfio", boot_default = "vfio",
                boot_saved = false, nvidia_module = true, busy = false, ready = true, can_keep = true } } end
            "#,
        )
        .exec()
        .unwrap();
        let r = render(&lua, "gpu").unwrap();
        assert_eq!(r.get::<String>("text").unwrap(), "VFIO");
        assert!(r.get::<String>("tooltip").unwrap().contains("01:00.0"));
        let w: Table = lua.load(bundled("gpu")).eval().unwrap();
        let menu: Table = w.get::<Function>("menu").unwrap().call(()).unwrap();
        let labels: Vec<String> = menu
            .sequence_values::<Value>()
            .filter_map(|v| match v.unwrap() {
                Value::Table(t) => t.get::<Option<String>>("label").unwrap(),
                _ => None,
            })
            .collect();
        assert!(
            labels.iter().any(|l| l == "Cette session seulement"),
            "{labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Aussi aux prochains démarrages"),
            "{labels:?}"
        );
        lua.load("hd.gpus = function() return {} end")
            .exec()
            .unwrap();
        let r = render(&lua, "gpu").unwrap();
        assert_eq!(r.get::<String>("state").unwrap(), "hidden");

        // Services injoignables : retour aux commandes d'avant.
        lua.load(
            r#"
            ran = {}
            hd.exec = function(cmd) ran[#ran + 1] = cmd; return "" end
            hd.network = function() return nil end
            hd.bluetooth = function() return nil end
            hd.has = function(programme) return programme end
            "#,
        )
        .exec()
        .unwrap();
        let r = render(&lua, "network").unwrap();
        assert_eq!(r.get::<String>("icon").unwrap(), "network-offline-symbolic");
        let r = render(&lua, "bluetooth").unwrap();
        assert_eq!(r.get::<String>("state").unwrap(), "hidden");
        let ran: Vec<String> = lua.globals().get("ran").unwrap();
        assert!(ran.iter().any(|c| c.contains("nmcli")), "{ran:?}");
        assert!(ran.iter().any(|c| c.contains("bluetoothctl")), "{ran:?}");

        // Programmes absents aussi (MLG-635) : cachés, sans rien lancer.
        lua.load("ran = {}; hd.has = function() return nil end")
            .exec()
            .unwrap();
        for id in ["network", "bluetooth"] {
            let r = render(&lua, id).unwrap();
            assert_eq!(r.get::<String>("state").unwrap(), "hidden", "{id}");
        }
        let ran: Vec<String> = lua.globals().get("ran").unwrap();
        assert!(ran.is_empty(), "{ran:?}");
    }

    #[test]
    fn bar_widgets_do_not_shift_desktop_widget_identifiers() {
        let loaded = load("hd.bar({ center={'clock'} }) hd.widget('clock')").unwrap();
        assert_eq!(
            loaded.config.widgets.iter().find(|w| !w.in_bar).unwrap().id,
            "clock#0"
        );
    }

    #[test]
    fn function_handles_cannot_be_reused_by_a_new_lua_state() {
        let previous = load("hd.widget('lua',{ render=function() return 'old' end })").unwrap();
        let current = load("hd.widget('lua',{ render=function() return 'new' end })").unwrap();
        let WidgetKind::Lua { func: old, .. } = previous.config.widgets[0].kind else {
            panic!()
        };
        let WidgetKind::Lua { func: new, .. } = current.config.widgets[0].kind else {
            panic!()
        };
        assert!(current.render(old).is_err());
        assert_eq!(current.render(new).unwrap().text, "new");
        assert_eq!(previous.render(old).unwrap().text, "old");
    }

    #[test]
    fn veille_geree() {
        let c = load(
            "hd.config({ idle_manage = true, idle_lock = 600, idle_suspend = 0, idle_dim = 1e9 })",
        )
        .unwrap()
        .config;
        let i = &c.general.idle;
        assert!(i.manage);
        assert_eq!((i.lock, i.suspend, i.dim), (600, 0, 86_400));
        assert_eq!(i.dpms, crate::config::IdleCfg::default().dpms);
        assert!(load("hd.config({ idle_lock = 'tard' })").is_err());
    }

    #[test]
    fn chemin_du_binaire_expose() {
        assert!(load("assert(type(hd.exe) == 'string' and #hd.exe > 0)").is_ok());
    }

    #[test]
    fn non_finite_numbers_and_overflow_are_configuration_errors() {
        for source in [
            "hd.widget('clock', { interval=0/0 })",
            "hd.widget('clock', { interval=math.huge })",
            "hd.wallpaper({ rotate={ dir='/tmp', interval=1e300 } })",
            "hd.config({ font_size=0/0 })",
        ] {
            assert!(load(source).is_err(), "{source}");
        }
    }

    #[test]
    fn lua_loops_are_interruptible_including_coroutines() {
        let lua = Lua::new();
        for source in [
            "while true do end",
            "local c=coroutine.create(function() while true do end end); assert(coroutine.resume(c))",
        ] {
            set_budget(&lua, Duration::from_millis(20)).unwrap();
            let error = lua.load(source).exec().unwrap_err().to_string();
            assert!(error.contains("budget"), "{error}");
        }
    }

    #[tokio::test]
    async fn stale_menu_actions_never_run_another_menus_action() {
        let dir =
            std::env::temp_dir().join(format!("hyprdesk-menu-{}", crate::storage::revision()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.lua");
        std::fs::write(&path,"hd.widget('lua', { render=function() return 'ok' end, menu=function() return {{label='Action', action=function() end}} end })").unwrap();
        let handle = LuaHandle::spawn();
        let cfg = handle.load(path).await.unwrap();
        let WidgetKind::Lua {
            menu: Some(index), ..
        } = cfg.widgets[0].kind
        else {
            panic!()
        };
        let action_id = |entries: Vec<MenuEntry>| match entries[0] {
            MenuEntry::Item {
                action: Some(id), ..
            } => id as usize,
            _ => panic!(),
        };
        let old = action_id(handle.menu(index).await.unwrap());
        let current = action_id(handle.menu(index).await.unwrap());
        assert_ne!(old, current);
        assert!(handle.menu_action(old, None).await.is_err());
        handle.menu_action(current, None).await.unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn config_complete() {
        let l = load(
            r##"
            hd.config({ mode = "glass", fade_ms = 200, show_on = "focused", grid = { cell = 80 },
                        theme = { accent = "rgb(ff80bf)" } })
            hd.wallpaper({ path = "~/w/a.jpg" })
            hd.wallpaper({ workspace = { 1, "2" }, monitor = "DP-1", rotate = { dir = "rot", interval = 30, shuffle = true }, fit = "contain" })
            hd.wallpaper({ workspace = "5", color = "#000000" })
            hd.desktop({ workspace = 4, mode = "opaque", inherit = false })
            hd.icon({ app = "firefox.desktop" })
            hd.icon({ workspace = "2", label = "Projets", path = "/tmp", pos = { 0, 1 } })
            hd.icon({ label = "htop", exec = "htop", terminal = true })
            hd.widget("clock", { format = "%H:%M:%S", anchor = "top-left", size = 64 })
            hd.widget("system", { show = { "cpu", "disk:/home" } })
            hd.widget("lua", { render = function() return "salut " .. hd.version end })
            hd.on("show", function(e) end)
            "##,
        )
        .unwrap();
        let c = &l.config;
        assert_eq!(c.general.mode, Mode::Glass);
        assert_eq!(c.general.fade_ms, 200);
        assert_eq!(c.general.show_on, ShowOn::Focused);
        assert_eq!(c.general.grid.cell, 80);
        assert_eq!(c.general.theme.accent, Rgba(0xff, 0x80, 0xbf, 0xff));
        assert_eq!(c.wallpapers.len(), 3);
        assert_eq!(
            c.wallpapers[0].source,
            WallSource::Path(home().join("w/a.jpg"))
        );
        assert_eq!(
            c.wallpapers[1].sel.workspaces,
            Some(vec!["1".into(), "2".into()])
        );
        assert!(
            matches!(&c.wallpapers[1].source, WallSource::Rotate { dir, shuffle: true, .. } if dir == Path::new("/cfg/rot"))
        );
        assert_eq!(c.wallpapers[1].fit, Fit::Contain);
        assert_eq!(c.desktops[0].sel.workspaces, Some(vec!["4".into()]));
        assert!(!c.desktops[0].inherit);
        assert_eq!(c.icons[0].kind, IconKind::App("firefox".into()));
        assert_eq!(c.icons[1].pos, Some((0, 1)));
        assert_eq!(
            c.icons[2].kind,
            IconKind::Exec {
                cmd: "htop".into(),
                terminal: true
            }
        );
        assert_eq!(c.widgets.len(), 3);
        assert_eq!(c.widgets[0].anchor, Anchor::TopLeft);
        assert!(
            matches!(c.widgets[1].kind, WidgetKind::System { ref show } if show[1] == SysItem::Disk("/home".into()))
        );
        let WidgetKind::Lua { func, .. } = c.widgets[2].kind else {
            panic!()
        };
        assert_eq!(
            l.render(func).unwrap().text,
            format!("salut {}", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(c.hooks.len(), 1);
    }

    #[test]
    fn barre_des_ecrans_verticaux() {
        let c = load(
            r#"hd.bar({ compact = "always", left = { "workspaces", "window" }, right = { "volume", "clock" },
                        portrait = { left = { "workspaces" }, right = { { "clock", format = "%H:%M" } } } })"#,
        )
        .unwrap()
        .config;
        let b = c.bar.unwrap();
        assert_eq!(b.compact, BarCompact::Always);
        let p = b.portrait.unwrap();
        assert_eq!(p[0], vec![BarItem::Workspaces]);
        assert!(matches!(&p[2][0], BarItem::Widget(id) if id == "bar:p:right:1"));
        // Les deux horloges sont des widgets distincts.
        assert_eq!(c.widgets.iter().filter(|w| w.in_bar).count(), 2);
        assert!(load(r#"hd.bar({ compact = "parfois" })"#).is_err());
        assert!(load(r#"hd.bar({ portrait = { haut = {} } })"#).is_err());
    }

    #[test]
    fn convex_settings_validate_and_preserve_explicit_geometry() {
        let b=load(r#"hd.bar({style='convex',height=64,margin=8,position='bottom',convex={frame_width=10,radius=56,duration=420,attached_panels=false}})"#).unwrap().config.bar.unwrap();
        assert_eq!(
            (b.height, b.margin, b.position),
            (64, 8, BarPosition::Bottom)
        );
        assert_eq!(
            b.convex,
            ConvexDef {
                frame_width: 10,
                radius: 56,
                duration: 420,
                attached_panels: false,
                auto_hide: true,
            }
        );
        assert_eq!(
            load("hd.bar({style='convexe'})")
                .unwrap()
                .config
                .bar
                .unwrap()
                .convex,
            ConvexDef::default()
        );
        assert!(load("hd.bar({convex={raduis=20}})").is_err());
        assert!(load("hd.bar({convex={attached_panels='yes'}})").is_err());
        let c = load("hd.bar({convex={frame_width=200,radius=-1,duration=9000}})")
            .unwrap()
            .config
            .bar
            .unwrap()
            .convex;
        assert_eq!((c.frame_width, c.radius, c.duration), (20, 0, 800));
    }

    #[test]
    fn style_de_barre_et_defauts_de_geometrie() {
        // Graphite seul : posé en bas, 40 px, marge au bord.
        let b = load(r#"hd.bar({ style = "graphite" })"#)
            .unwrap()
            .config
            .bar
            .unwrap();
        assert_eq!(b.style, BarStyle::Graphite);
        assert_eq!(
            (b.position, b.height, b.margin),
            (BarPosition::Bottom, 48, 0)
        );
        // Continuité par défaut, géométrie d'origine.
        let b = load("hd.bar({})").unwrap().config.bar.unwrap();
        assert_eq!(b.style, BarStyle::Continuite);
        assert_eq!((b.position, b.height, b.margin), (BarPosition::Top, 36, 0));
        // Ce qui est écrit explicitement l'emporte sur les défauts du style.
        let b =
            load(r#"hd.bar({ style = "graphite", position = "top", height = 30, margin = 0 })"#)
                .unwrap()
                .config
                .bar
                .unwrap();
        assert_eq!((b.position, b.height, b.margin), (BarPosition::Top, 30, 0));
        assert!(load(r#"hd.bar({ style = "pastel" })"#).is_err());
        // La marge se borne sans erreur.
        let b = load(r#"hd.bar({ margin = 64 })"#)
            .unwrap()
            .config
            .bar
            .unwrap();
        assert_eq!(b.margin, 32);
    }

    #[test]
    fn graphite_hosts_launcher_and_preserves_explicit_widget_zones() {
        let c = load(r#"hd.bar({ style = "graphite" })"#).unwrap().config;
        let b = c.bar.as_ref().unwrap();
        assert_eq!(b.zones[0], vec![BarItem::Menus]);
        assert_eq!(b.zones[1].len(), 1);
        let BarItem::Widget(id) = &b.zones[1][0] else {
            panic!("launcher widget");
        };
        assert!(
            c.widgets
                .iter()
                .any(|w| &w.id == id && w.in_bar && matches!(w.kind, WidgetKind::Launcher))
        );
        assert_eq!(b.zones[2][0], BarItem::Tray);
        assert_eq!(b.zones[2][2], BarItem::Volume);
        let c = load(r#"hd.bar({ style = "graphite", left = { "clock" }, center = { "system" }, right = { "volume" } })"#).unwrap().config;
        let b = c.bar.unwrap();
        assert_eq!(b.zones[0], vec![BarItem::Widget("bar:left:1".into())]);
        assert_eq!(
            b.zones[1],
            vec![
                BarItem::Widget("bar:launcher".into()),
                BarItem::Widget("bar:center:1".into())
            ]
        );
        assert_eq!(b.zones[2], vec![BarItem::Volume]);
        // Pose macOS par défaut : les menus à gauche, la fenêtre et les
        // espaces au centre, l'horloge en bout.
        let c = load("hd.bar({})").unwrap().config;
        let zones = c.bar.as_ref().unwrap().zones.clone();
        assert_eq!(zones[0], vec![BarItem::Menus]);
        assert_eq!(zones[1], vec![BarItem::Window, BarItem::Workspaces]);
        assert_eq!(zones[2][0], BarItem::Tray);
        assert!(
            !c.widgets
                .iter()
                .any(|w| matches!(w.kind, WidgetKind::Launcher))
        );
    }

    #[test]
    fn old_graphite_preferences_migrate_without_losing_system_widgets() {
        let c = load(
            r#"hd.bar({ style = "graphite", height = 40, margin = 10,
            left = { "window" }, center = { "workspaces" }, right = { "volume", "clock" } })"#,
        )
        .unwrap()
        .config;
        let b = c.bar.unwrap();
        assert_eq!((b.height, b.margin), (48, 0));
        assert!(b.zones[0].is_empty());
        assert_eq!(b.zones[1], vec![BarItem::Widget("bar:launcher".into())]);
        assert_eq!(
            b.zones[2],
            vec![BarItem::Volume, BarItem::Widget("bar:right:2".into())]
        );
    }

    #[test]
    fn etalement_au_verrouillage() {
        let span = |src: &str| {
            let c = load(src).unwrap().config;
            (c.wallpapers[0].span, c.wallpapers[0].span_lock)
        };
        assert_eq!(
            span(r#"hd.wallpaper({ path = "/a.png", span = true })"#),
            (true, true)
        );
        assert_eq!(
            span(r#"hd.wallpaper({ path = "/a.png", span = "lock" })"#),
            (false, true)
        );
        assert_eq!(
            span(r#"hd.wallpaper({ path = "/a.png", span = "desktop" })"#),
            (true, false)
        );
        assert_eq!(span(r#"hd.wallpaper({ path = "/a.png" })"#), (false, false));
        assert!(load(r#"hd.wallpaper({ path = "/a.png", span = "ailleurs" })"#).is_err());
        assert!(load(r##"hd.wallpaper({ color = "#000000", span = "lock" })"##).is_err());
    }

    #[test]
    fn layouts() {
        let c = load(
            r#"hd.config({ layout = "master", layout_workspaces = { [3] = "monocle", ["name:web"] = "grid" },
                           master = { mfact = 0.6, orientation = "center" }, dwindle = { force_split = 2 } })"#,
        )
        .unwrap()
        .config;
        let t = &c.general.tiling;
        assert_eq!(t.layout.as_deref(), Some("master"));
        assert_eq!(t.workspaces["3"], "monocle");
        assert_eq!(t.workspaces["name:web"], "grid");
        assert_eq!(t.options.len(), 3);
        // Nom, option et valeur vérifiés.
        for bad in [
            r#"hd.config({ layout = "spirale" })"#,
            r#"hd.config({ master = { inconnue = 1 } })"#,
            r#"hd.config({ master = { mfact = 3 } })"#,
            r#"hd.config({ scrolling = { direction = "ailleurs" } })"#,
        ] {
            assert!(load(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ecran_dedie() {
        let c = load(
            r#"hd.config({ workspaces = 6, workspace_dedicated = { "HDMI-A-2" },
                           workspace_monitors = { ["HDMI-A-2"] = { 6 } } })"#,
        )
        .unwrap()
        .config;
        let g = &c.general;
        // Déclaré : tel quel ; effectif : tous les autres sur l'écran principal.
        assert_eq!(g.workspace_monitors_declared.len(), 1);
        assert_eq!(g.workspace_monitors["HDMI-A-2"], ["6"]);
        let rest: Vec<&str> = g.workspace_monitors["primary"]
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(rest, ["1", "2", "3", "4", "5", "7", "8", "9", "10"]);
        // Sans écran dédié : rien d'ajouté.
        let c = load(r#"hd.config({ workspace_monitors = { ["DP-1"] = { 1 } } })"#)
            .unwrap()
            .config;
        assert_eq!(c.general.workspace_monitors.len(), 1);
    }

    #[test]
    fn ecran_principal() {
        let c = load(r#"hd.config({ primary = "DP-1", show_on = "primary" }) hd.bar({ monitor = "primary" })"#)
            .unwrap()
            .config;
        assert_eq!(c.general.primary.as_deref(), Some("DP-1"));
        assert_eq!(c.general.show_on, ShowOn::Primary);
        assert_eq!(c.bar.unwrap().monitors, Some(vec!["primary".to_string()]));
        assert!(load("hd.config({ primary = 3 })").is_err());
        assert_eq!(
            load("hd.config({ primary = false })")
                .unwrap()
                .config
                .general
                .primary,
            None
        );
    }

    #[test]
    fn workspaces_et_affectations() {
        let c = load(
            r#"hd.config({ workspaces = 6 })
               hd.assign({ app = "firefox.desktop", workspace = 2 })
               hd.assign({ app = "firefox", workspace = "3", silent = true })"#,
        )
        .unwrap()
        .config;
        assert_eq!(c.general.workspaces, Some(6));
        assert_eq!(c.assigns.len(), 1, "la dernière affectation l'emporte");
        assert_eq!(c.assigns[0].app, AppMatch::App("firefox".into()));
        assert_eq!(
            (c.assigns[0].workspace.as_str(), c.assigns[0].silent),
            ("3", true)
        );
        for bad in [
            "hd.config({ workspaces = 0 })",
            "hd.config({ workspaces = 2.5 })",
            "hd.config({ workspaces = 'six' })",
            "hd.assign({ workspace = 2 })",
            "hd.assign({ app = 'a', class = 'b', workspace = 2 })",
            "hd.assign({ app = 'a' })",
        ] {
            assert!(load(bad).is_err(), "{bad}");
        }
        assert_eq!(
            load("hd.config({ workspaces = false })")
                .unwrap()
                .config
                .general
                .workspaces,
            None
        );
    }

    #[test]
    fn champ_inconnu_refuse() {
        let e = load("\n\nhd.icon({ app = \"x\", lable = \"faute\" })")
            .err()
            .unwrap();
        assert!(e.contains("champ inconnu « lable »"), "{e}");
        // La position désigne la ligne de l'appel dans la config.
        assert!(e.contains("test.lua:3:"), "{e}");
        assert!(!e.contains("runtime error"), "{e}");
    }

    #[test]
    fn erreur_de_syntaxe_lisible() {
        let e = load("hd.config({ mode = ").err().unwrap();
        assert!(e.contains("test.lua"), "{e}");
    }

    #[test]
    fn sources_de_fond_exclusives() {
        let e = load(r##"hd.wallpaper({ path = "a", color = "#000000" })"##)
            .err()
            .unwrap();
        assert!(e.contains("exactement un"), "{e}");
    }

    #[test]
    fn etoile_signifie_tous() {
        let l = load(r#"hd.icon({ workspace = "*", app = "a" })"#).unwrap();
        assert_eq!(l.config.icons[0].sel.workspaces, None);
    }

    #[test]
    fn require_depuis_le_dossier_hyprdesk() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("hyprdesk")).unwrap();
        std::fs::write(
            dir.join("hyprdesk/icones.lua"),
            r#"hd.icon({ app = "kitty" })"#,
        )
        .unwrap();
        let l = load_source(r#"require("icones")"#, "t.lua", &dir).unwrap();
        assert_eq!(l.config.icons[0].kind, IconKind::App("kitty".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reglages_puis_utilisateur() {
        let chunks = vec![
            (r##"hd.config({ show_on = "focused", grid = { icon_size = 64 } }) hd.wallpaper({ color = "#111111" }) hd.icon({ app = "a" })"##.to_string(), "settings.lua".to_string(), Origin::Settings),
            (r##"hd.config({ grid = { icon_size = 32 } }) hd.wallpaper({ color = "#222222" })"##.to_string(), "user.lua".to_string(), Origin::User),
        ];
        let c = load_chunks(&chunks, Path::new("/cfg")).unwrap().config;
        assert_eq!(c.general.show_on, ShowOn::Focused);
        assert_eq!(c.general.grid.icon_size, 32);
        assert!(
            c.keys_settings.contains("grid.icon_size") && c.keys_user.contains("grid.icon_size")
        );
        assert!(!c.keys_user.contains("show_on"));
        assert_eq!(c.wallpapers[0].origin, Origin::Settings);
        assert_eq!(c.wallpapers[1].origin, Origin::User);
        assert_eq!(c.icons[0].origin, Origin::Settings);
    }

    /// Options réglées dans Réglages → Plugins : sur chaque instance, sauf
    /// celles écrites sur l'instance ; valeurs par défaut au catalogue.
    #[test]
    fn options_de_plugin_reglees() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-popts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("hyprdesk/widgets")).unwrap();
        std::fs::write(
            dir.join("hyprdesk/widgets/meteo.lua"),
            r#"return { name = "Météo", options = { ville = "Paris", texte = true },
                        render = function(o) return o.ville .. tostring(o.texte) end }"#,
        )
        .unwrap();
        let chunks = vec![
            (r#"hd.config({ plugin_options = { meteo = { ville = "Nantes", texte = false } } })"#.to_string(), "s.lua".to_string(), Origin::Settings),
            (r#"hd.widget("meteo", { id = "a" }) hd.widget("meteo", { id = "b", ville = "Lyon" })"#.to_string(), "u.lua".to_string(), Origin::User),
        ];
        let l = load_chunks(&chunks, &dir).unwrap();
        let c = &l.config;
        let render = |i: usize| match c.widgets[i].kind {
            WidgetKind::Lua { func, .. } => l.render(func).unwrap().text,
            _ => panic!(),
        };
        assert_eq!(render(0), "Nantesfalse");
        assert_eq!(render(1), "Lyonfalse", "l'option de l'instance l'emporte");
        let t = c.catalog.iter().find(|t| t.id == "meteo").unwrap();
        assert_eq!(
            t.options,
            vec![
                ("texte".to_string(), crate::tiling::OptValue::Bool(true)),
                (
                    "ville".to_string(),
                    crate::tiling::OptValue::Str("Paris".into())
                ),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plugin_de_widget_et_placement() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-plugin-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("hyprdesk/widgets")).unwrap();
        std::fs::write(
            dir.join("hyprdesk/widgets/meteo.lua"),
            r#"return { name = "Météo", interval = 900, anchor = "top-left", options = { ville = "Paris" },
                        render = function(o) return "il fait beau à " .. o.ville end }"#,
        )
        .unwrap();
        std::fs::write(dir.join("hyprdesk/widgets/casse.lua"), "return 42").unwrap();
        let chunks = vec![
            (r#"hd.widget("meteo", { id = "m" }) hd.place("clock#0", { anchor = "center", y = 10 })"#.to_string(), "s.lua".to_string(), Origin::Settings),
            (r#"hd.widget("meteo", { ville = "Lyon" }) hd.widget("clock")"#.to_string(), "u.lua".to_string(), Origin::User),
        ];
        let l = load_chunks(&chunks, &dir).unwrap();
        let c = &l.config;
        let ids: Vec<&str> = c.catalog.iter().map(|t| t.id.as_str()).collect();
        assert!(ids.contains(&"clock") && ids.contains(&"meteo") && ids.contains(&"casse"));
        assert!(
            c.catalog
                .iter()
                .find(|t| t.id == "casse")
                .unwrap()
                .error
                .is_some()
        );
        assert_eq!(
            c.catalog.iter().find(|t| t.id == "meteo").unwrap().name,
            "Météo"
        );
        let render = |i: usize| match c.widgets[i].kind {
            WidgetKind::Lua { func, .. } => l.render(func).unwrap().text,
            _ => panic!(),
        };
        assert_eq!(render(0), "il fait beau à Paris");
        assert_eq!(render(1), "il fait beau à Lyon");
        assert_eq!(c.widgets[1].id, "meteo#0");
        assert_eq!(c.widgets[1].anchor, Anchor::TopLeft);
        assert_eq!(c.widgets[1].interval, Duration::from_secs(900));
        // hd.place des réglages s'applique au widget de hyprdesk.lua.
        assert_eq!(c.widgets[2].id, "clock#0");
        assert_eq!(
            (c.widgets[2].anchor, c.widgets[2].y),
            (Anchor::Center, 10.0)
        );
        assert_eq!(
            c.placements.get("clock#0").map(|p| p.anchor),
            Some(Anchor::Center)
        );
        let e = load_chunks(
            &[(
                r#"hd.widget("meteo", { pays = "FR" })"#.into(),
                "x.lua".into(),
                Origin::User,
            )],
            &dir,
        )
        .err()
        .unwrap();
        assert!(e.contains("champ inconnu « pays »"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn barre() {
        let l = load(
            r#"hd.widget("clock")
               hd.bar({ position = "bottom", height = 30, left = { "workspaces", "window" },
                        center = { { "clock", format = "%H:%M:%S" } }, right = { "volume", "system", "desktop" } })"#,
        )
        .unwrap();
        let c = &l.config;
        let bar = c.bar.as_ref().unwrap();
        assert_eq!((bar.position, bar.height), (BarPosition::Bottom, 30));
        assert_eq!(bar.zones[0], vec![BarItem::Workspaces, BarItem::Window]);
        assert_eq!(bar.zones[1], vec![BarItem::Widget("bar:center:1".into())]);
        assert_eq!(bar.zones[2][1], BarItem::Widget("bar:right:2".into()));
        let w = c.widgets.iter().find(|w| w.id == "bar:center:1").unwrap();
        assert!(w.in_bar);
        assert_eq!(
            w.kind,
            WidgetKind::Clock {
                format: "%H:%M:%S".into()
            }
        );
        // Les modules de barre ne sont pas sur le bureau.
        let d = super::super::resolve::resolve(c, "M", "1");
        assert_eq!(d.widgets.len(), 1);
        assert!(c.keys_user.contains("bar"));
        let e = load(r#"hd.bar({ left = { "meteo-inconnue" } })"#)
            .err()
            .unwrap();
        assert!(e.contains("hd.bar.left[1]"), "{e}");
        let off = load(r#"hd.bar({ left = { "clock" } }) hd.bar(false)"#).unwrap();
        assert!(off.config.bar.is_none() && off.config.widgets.is_empty());
    }

    #[test]
    fn plugin_riche_clic_et_menu() {
        let l = load(
            r#"local etat = { n = 0 }
               hd.widget("lua", {
                 render = function() return { text = tostring(etat.n), icon = "x-symbolic", state = etat.n > 1 and "warning" or "normal" } end,
                 on_click = function() etat.n = etat.n + 1 end,
                 on_scroll = function(d) etat.n = etat.n + d * 10 end,
                 menu = function() return { { header = "Titre" }, { label = "Ajouter", action = function() etat.n = 100 end }, "-",
                                            { label = "Coché", checked = true, disabled = true } } end,
               })"#,
        )
        .unwrap();
        let WidgetKind::Lua {
            func,
            click: Some(c),
            scroll: Some(sc),
            menu: Some(m),
            ..
        } = l.config.widgets[0].kind
        else {
            panic!()
        };
        assert_eq!(l.render(func).unwrap().icon.as_deref(), Some("x-symbolic"));
        l.call(c, None).unwrap();
        l.call(c, None).unwrap();
        assert_eq!(l.render(func).unwrap().state, RenderState::Warning);
        l.call(sc, Some(1)).unwrap();
        assert_eq!(l.render(func).unwrap().text, "12");
        let mut actions = Vec::new();
        let menu = l.menu(m, &mut actions).unwrap();
        assert_eq!(menu.len(), 4);
        assert_eq!(menu[0], MenuEntry::Header("Titre".into()));
        assert!(
            matches!(&menu[1], MenuEntry::Item { label, action: Some(0), .. } if label == "Ajouter")
        );
        assert_eq!(menu[2], MenuEntry::Separator);
        assert!(matches!(
            &menu[3],
            MenuEntry::Item {
                checked: Some(true),
                enabled: false,
                ..
            }
        ));
        actions[0].call::<()>(()).unwrap();
        assert_eq!(l.render(func).unwrap().text, "100");
    }

    /// Image de menu : un fichier local qui existe (file:// décodé), sinon rien.
    #[test]
    fn menu_avec_image() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-img {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("pochette.png");
        std::fs::write(&png, b"x").unwrap();
        let url = format!("file://{}", png.display()).replace(' ', "%20");
        let l = load(&format!(
            r#"hd.widget("lua", {{ render = function() return "" end,
                 menu = function() return {{ {{ image = "{url}" }}, {{ image = "https://exemple/a.png" }},
                                             {{ image = "/nulle/part.png" }} }} end }})"#
        ))
        .unwrap();
        let WidgetKind::Lua { menu: Some(m), .. } = l.config.widgets[0].kind else {
            panic!()
        };
        let menu = l.menu(m, &mut Vec::new()).unwrap();
        assert_eq!(menu, vec![MenuEntry::Image(png)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn menu_avec_saisie() {
        let l = load(
            r#"local recu = ""
               hd.widget("lua", {
                 render = function() return { text = recu } end,
                 menu = function() return { { input = "Mot de passe", label = "Wi-Fi « Maison »", secret = true,
                                              action = function(t) recu = t end } } end,
               })"#,
        )
        .unwrap();
        let WidgetKind::Lua {
            func,
            menu: Some(m),
            ..
        } = l.config.widgets[0].kind
        else {
            panic!()
        };
        let mut actions = Vec::new();
        let menu = l.menu(m, &mut actions).unwrap();
        assert_eq!(
            menu,
            vec![MenuEntry::Input {
                label: Some("Wi-Fi « Maison »".into()),
                placeholder: "Mot de passe".into(),
                secret: true,
                action: Some(0),
            }]
        );
        // L'action reçoit le texte saisi.
        actions[0].call::<()>("s3cret").unwrap();
        assert_eq!(l.render(func).unwrap().text, "s3cret");
    }

    #[test]
    fn widget_inconnu() {
        let e = load(r#"hd.widget("meteo", {})"#).err().unwrap();
        assert!(e.contains("type « meteo » inconnu"), "{e}");
    }
}
