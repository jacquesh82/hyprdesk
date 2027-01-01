//! `hyprterm config` et `hyprterm plugin` : réglages et plugins en ligne de
//! commande. C'est aussi par là que les Réglages de hyprdesk et LYRA les
//! lisent et les changent ; un HyprTerm ouvert voit le fichier changer et
//! s'y met aussitôt.

use crate::config::{self, GLOBAL, Kind, Origin, PROFILE, Setting, Store};
use crate::options;
use crate::plugins;
use crate::shortcuts::{ACTIONS, Keymap};
use hyprdesk_i18n::tr;
use hyprterm_plugin::{Permission, Registry};
use serde_json::{Value, json};
use std::process::ExitCode;

pub const USAGE: &str = "\
Usage : hyprterm config list [--json]        réglages et leurs valeurs
        hyprterm config get CLÉ              une valeur
        hyprterm config set CLÉ VALEUR…      la change (settings.lua)
        hyprterm config unset CLÉ            revient à celle de départ
        hyprterm config add-profile NOM      nouveau profil
        hyprterm config remove-profile NOM   le retire
        hyprterm config path                 dossier des réglages
        hyprterm plugin list [--json]        plugins et leurs permissions
        hyprterm plugin enable|disable ID    allume ou coupe un plugin

Clés : completion, profile.NOM.size, plugin.ID.option, shortcut.new_tab";

pub fn run(args: &[String]) -> ExitCode {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match answer(&words) {
        Ok(s) => {
            if !s.is_empty() {
                println!("{s}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("hyprterm : {e}");
            ExitCode::from(2)
        }
    }
}

fn load() -> Store {
    Store::load(config::dir(), options::legacy_file().as_deref())
}

fn save(store: &Store) -> Result<String, String> {
    store
        .save()
        .map(|()| String::new())
        .map_err(|e| hyprdesk_i18n::tr!("réglages non enregistrés : {e}", e = e))
}

fn answer(args: &[&str]) -> Result<String, String> {
    match args {
        ["config" | "plugin"] | ["config" | "plugin", "-h" | "--help"] => {
            Ok(hyprdesk_i18n::tr_lines(USAGE))
        }
        ["config", "path"] => Ok(config::dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default()),
        ["config", "list"] => Ok(listing(&load())),
        ["config", "list", "--json"] => Ok(schema(&load()).to_string()),
        ["config", "get", k] => {
            let s = Setting::parse(k)?;
            let v = load()
                .get(&s)
                .ok_or_else(|| hyprdesk_i18n::tr!("réglage inconnu : {k}", k = k))?;
            Ok(plain(&v))
        }
        ["config", "set", k, v @ ..] if !v.is_empty() => {
            let s = Setting::parse(k)?;
            let mut store = load();
            let (c, _) = store.config();
            if let Setting::Profile(name, _) = &s
                && !c.profiles.contains_key(name)
            {
                return Err(hyprdesk_i18n::tr!("profil inconnu : {p}", p = name));
            }
            let value = match s.kind() {
                Some(Kind::Command) => json!(match v {
                    [one] => config::words(one),
                    many => many.iter().map(|s| s.to_string()).collect(),
                }),
                kind => config::parse_value(kind, &v.join(" "))?,
            };
            if *k == "default_profile"
                && !value.as_str().is_some_and(|p| c.profiles.contains_key(p))
            {
                return Err(hyprdesk_i18n::tr!(
                    "profil inconnu : {p}",
                    p = plain(&value)
                ));
            }
            if let Setting::Shortcut(_) = &s {
                let map = c.shortcuts.clone();
                let mut try_map = map;
                let list = match &value {
                    Value::String(s) if s.is_empty() => Vec::new(),
                    Value::String(s) => vec![s.clone()],
                    Value::Array(a) => a
                        .iter()
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect(),
                    _ => return Err(hyprdesk_i18n::tr!("raccourci illisible : {k}", k = k)),
                };
                try_map.clear();
                try_map.insert(k.trim_start_matches("shortcut.").to_owned(), list);
                let keys = registry_keys();
                if let Some(e) = Keymap::new(&try_map, &keys).errors.into_iter().next() {
                    return Err(e);
                }
            }
            store.set(&s, value);
            save(&store)
        }
        ["config", "unset", k] => {
            let mut store = load();
            store.unset(&Setting::parse(k)?);
            save(&store)
        }
        ["config", "add-profile", name] => {
            let mut store = load();
            if name.trim().is_empty() || name.contains(['\0', '\n']) {
                return Err(tr("nom de profil illisible").into());
            }
            if store.config().0.profiles.contains_key(*name) {
                return Err(tr("Ce profil existe déjà").into());
            }
            store.add_profile(name, None);
            save(&store)
        }
        ["config", "remove-profile", name] => {
            let mut store = load();
            if !store.config().0.profiles.contains_key(*name) {
                return Err(hyprdesk_i18n::tr!("profil inconnu : {p}", p = name));
            }
            if !store.remove_profile(name) {
                return Err(tr("Ce profil est écrit dans hyprterm.lua : il s'y retire").into());
            }
            save(&store)
        }
        ["plugin", "list"] => Ok(plugins::registry()
            .plugins
            .iter()
            .map(|p| {
                let on = if active(p) {
                    tr("activé")
                } else {
                    tr("coupé")
                };
                let (name, perms) = match &p.manifest {
                    Ok(m) => (m.name.clone(), permissions(&m.permissions)),
                    Err(e) => (e.clone(), String::new()),
                };
                format!("{:<14} {on:<8} {name}  {perms}", p.id)
            })
            .collect::<Vec<_>>()
            .join("\n")),
        ["plugin", "list", "--json"] => Ok(plugin_schema(&plugins::registry()).to_string()),
        ["plugin", word @ ("enable" | "disable"), id] => {
            let mut r = plugins::registry();
            let p = r
                .plugins
                .iter()
                .find(|p| p.id == *id)
                .ok_or_else(|| hyprdesk_i18n::tr!("plugin inconnu : {p}", p = id))?;
            if let Err(e) = &p.manifest {
                return Err(e.clone());
            }
            let builtin = p.builtin();
            r.set_enabled(id, builtin, *word == "enable");
            plugins::save_grants(&r).map_err(|e| e.to_string())?;
            let granted = r
                .plugins
                .iter()
                .find(|p| p.id == *id)
                .map(|p| r.granted(p))
                .unwrap_or_default();
            Ok(if *word == "enable" && !granted.is_empty() {
                hyprdesk_i18n::tr!("permis : {l}", l = permissions(&granted))
            } else {
                String::new()
            })
        }
        _ => Err(hyprdesk_i18n::tr_lines(USAGE)),
    }
}

fn active(p: &hyprterm_plugin::Found) -> bool {
    plugins::registry().running().iter().any(|r| r.id == p.id)
}

fn registry_keys() -> Vec<(String, String, Option<String>)> {
    plugins::registry()
        .running()
        .into_iter()
        .flat_map(|p| {
            p.manifest
                .iter()
                .flat_map(|m| &m.actions)
                .map(|a| (p.id.clone(), a.id.clone(), a.key.clone()))
        })
        .collect()
}

fn permissions(l: &[Permission]) -> String {
    l.iter()
        .map(|p| tr(p.label()).to_owned())
        .collect::<Vec<_>>()
        .join(", ")
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

fn listing(store: &Store) -> String {
    let (c, errors) = store.config();
    let mut out = Vec::new();
    let mut line = |s: Setting, key: String| {
        let v = store.get(&s).map(|v| plain(&v)).unwrap_or_default();
        let mark = match store.origin(&s) {
            Origin::Default => "",
            Origin::File => "  (hyprterm.lua)",
            Origin::Settings => "  (settings.lua)",
        };
        out.push(format!("{key} = {v}{mark}"));
    };
    for k in GLOBAL {
        line(Setting::Global(k.name.into()), k.name.into());
    }
    for name in c.profiles.keys() {
        for k in PROFILE {
            let s = Setting::Profile(name.clone(), k.name.into());
            if name == config::DEFAULT || store.origin(&s) != Origin::Default {
                line(s, format!("profile.{name}.{}", k.name));
            }
        }
    }
    out.extend(errors.into_iter().map(|e| format!("! {e}")));
    out.join("\n")
}

fn describe(store: &Store, s: Setting, path: String, k: &config::Key) -> Value {
    let mut v = json!({
        "key": path,
        "label": tr(k.label),
        "value": store.get(&s),
        "origin": match store.origin(&s) {
            Origin::Default => "default",
            Origin::File => "file",
            Origin::Settings => "settings",
        },
    });
    match k.kind {
        Kind::Bool => v["type"] = json!("bool"),
        Kind::Number(min, max, step) => {
            v["type"] = json!("number");
            v["min"] = config::number(min);
            v["max"] = config::number(max);
            v["step"] = config::number(step);
            // 0 : la taille du thème ; les boutons partent de celle-ci.
            if k.name == "size" {
                v["auto"] = config::number(crate::app::DEFAULT_SIZE.into());
            }
        }
        Kind::Text => v["type"] = json!("text"),
        Kind::Color => v["type"] = json!("color"),
        Kind::Command => v["type"] = json!("command"),
        Kind::Choice(l) => {
            v["type"] = json!("choice");
            v["choices"] = l
                .iter()
                .map(|(k, l)| json!({ "value": k, "label": tr(l) }))
                .collect();
        }
    }
    v
}

/// Tous les réglages, avec leur forme : ce dont une interface a besoin.
fn schema(store: &Store) -> Value {
    let (c, errors) = store.config();
    let global: Vec<Value> = GLOBAL
        .iter()
        .map(|k| describe(store, Setting::Global(k.name.into()), k.name.into(), k))
        .collect();
    let profiles: Vec<Value> = c
        .profiles
        .keys()
        .map(|n| {
            let settings: Vec<Value> = PROFILE
                .iter()
                .map(|k| {
                    let s = Setting::Profile(n.clone(), k.name.into());
                    describe(store, s, format!("profile.{n}.{}", k.name), k)
                })
                .collect();
            json!({ "name": n, "label": config::profile_label(n), "settings": settings })
        })
        .collect();
    let keymap = Keymap::new(&c.shortcuts, &registry_keys());
    let shortcuts: Vec<Value> = ACTIONS
        .iter()
        .map(|(a, name, label)| {
            json!({
                "key": format!("shortcut.{name}"),
                "label": tr(label),
                "shown": keymap.label(&crate::shortcuts::Bound::Action(*a)),
                "value": c.shortcuts.get(*name),
            })
        })
        .collect();
    json!({
        "version": 1,
        "settings": global,
        "profiles": profiles,
        "shortcuts": shortcuts,
        "plugins": plugin_schema(&plugins::registry()),
        "errors": errors,
    })
}

fn plugin_schema(r: &Registry) -> Value {
    let running: Vec<&str> = r.running().iter().map(|p| p.id.as_str()).collect();
    r.plugins
        .iter()
        .map(|p| {
            let mut v = json!({
                "id": p.id,
                "enabled": r.enabled(p),
                "running": running.contains(&p.id.as_str()),
                "builtin": p.builtin(),
                "path": p.path,
            });
            match &p.manifest {
                Ok(m) => {
                    v["name"] = json!(m.name);
                    v["description"] = json!(m.description);
                    v["options"] = json!(m.options);
                    v["permissions"] = m
                        .permissions
                        .iter()
                        .map(|p| json!({ "name": p.name(), "label": tr(p.label()) }))
                        .collect();
                }
                Err(e) => v["error"] = json!(e),
            }
            v
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Libellés donnés par des tables plutôt que par `tr("…")` : le contrôle
    /// du catalogue de hyprdesk ne les voit pas.
    #[test]
    fn libelles_traduits() {
        let mut l: Vec<&str> = Vec::new();
        for k in GLOBAL.iter().chain(PROFILE) {
            l.push(k.label);
            if let Kind::Choice(c) = k.kind {
                l.extend(c.iter().map(|(_, l)| *l));
            }
        }
        l.extend(ACTIONS.iter().map(|(_, _, l)| *l));
        l.extend(Permission::ALL.iter().map(|p| p.label()));
        l.extend(crate::prefs::SECTIONS.iter().map(|(_, l)| *l));
        l.extend(crate::shortcuts::key_labels());
        l.extend(crate::cli::USAGE.lines());
        l.extend(USAGE.lines());
        #[cfg(unix)]
        l.extend(crate::remote::USAGE.lines());
        let en = hyprdesk_i18n::catalog();
        let missing: Vec<&str> = l
            .into_iter()
            .filter(|s| s.chars().any(char::is_alphabetic) && !en.contains_key(*s))
            .collect();
        assert!(missing.is_empty(), "sans traduction : {missing:#?}");
    }
}
