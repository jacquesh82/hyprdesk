//! Les réglages en valeurs nommées, comme les tient `kinesis.db`, et en Lua,
//! comme les lit et les écrit le bureau.
//!
//! `settings.lua` est une suite d'appels. Chacun devient des valeurs JSON :
//!
//! | Lua | Valeurs |
//! |---|---|
//! | `hd.config({ workspaces = 5, theme = { accent = "#fff" } })` | `workspaces` : 5, `theme.accent` : "#fff" |
//! | `hd.bar({ height = 36 })` | `bar.height` : 36 |
//! | `hd.icon({ … })`, une fois par icône | `icon` : la liste, dans l'ordre |
//! | `hd.widget("clock", { … })` | `widget` : une liste de `["clock", { … }]` |
//!
//! Un groupe se découpe sur un niveau : l'historique de Kinesis montre le
//! réglage changé, pas toute la configuration. Le Lua reste le seul format que
//! le chargeur connaît et vérifie : rien n'est interprété ici, et un réglage
//! ajouté demain passe sans rien changer.
//!
//! Une table Lua peut porter une suite et des noms à la fois
//! (`{ "clock", format = "%H:%M" }`) : la suite va sous [`SUITE`]. Un nom qui
//! commence par le même signe le double.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use hyprpanel_core::ipc::lua_escape;
use mlua::{Lua, LuaOptions, MultiValue, StdLib, Table, Value as LuaValue};
use serde_json::{Map, Number, Value};

pub type Valeurs = BTreeMap<String, Value>;

/// Les réglages généraux, une valeur chacun.
const CONFIG: &str = "config";
/// La barre : un seul appel, découpé comme un groupe.
const BARRE: &str = "bar";
/// Les appels qui se répètent, dans l'ordre où le bureau les écrit, avec leur
/// nombre d'arguments.
const LISTES: [(&str, usize); 7] = [
    ("wallpaper", 1),
    ("assign", 1),
    ("desktop", 1),
    ("widget", 2),
    ("place", 2),
    ("disable", 1),
    ("icon", 1),
];

const SUITE: &str = "@";
/// Un groupe dont un nom dépasse (Kinesis s'arrête à 256 octets) ne se découpe
/// pas : il reste une seule valeur.
const NOM_MAX: usize = 200;
const PROFONDEUR_MAX: usize = 32;

/// Première ligne du Lua rendu : l'historique y reconnaît un fichier généré.
const ENTETE: &str = "-- Généré par hyprdesk depuis kinesis.db.\n";

fn reserve(nom: &str) -> bool {
    nom == BARRE || LISTES.iter().any(|(n, _)| *n == nom)
}

type Appels = Arc<Mutex<Vec<(String, Vec<Value>)>>>;

/// Les valeurs que pose ce Lua. Il tourne sans aucune bibliothèque : ce sont
/// des réglages, pas un programme.
pub fn du_lua(source: &str) -> Result<Valeurs, String> {
    let appels: Appels = Default::default();
    executer(source, &appels).map_err(|e| super::lua::short_lua_error(&e))?;
    let appels = std::mem::take(&mut *appels.lock().map_err(|e| e.to_string())?);
    let mut out = Valeurs::new();
    for (fonction, mut arguments) in appels {
        let attendus = match fonction.as_str() {
            CONFIG | BARRE => 1,
            f => LISTES
                .iter()
                .find(|(n, _)| *n == f)
                .map(|(_, n)| *n)
                .ok_or_else(|| crate::tr!("hd.{f} n'est pas un réglage", f = f))?,
        };
        if arguments.len() != attendus {
            return Err(crate::tr!("hd.{f} : arguments inattendus", f = fonction));
        }
        if attendus > 1 {
            liste(&mut out, &fonction).push(Value::Array(arguments));
            continue;
        }
        let valeur = arguments.remove(0);
        match (fonction.as_str(), valeur) {
            (CONFIG, Value::Object(cles)) => {
                for (cle, v) in cles {
                    if reserve(&cle) {
                        return Err(crate::tr!("hd.{f} n'est pas un réglage", f = cle));
                    }
                    decouper(&mut out, &cle, v);
                }
            }
            // `hd.config({})`
            (CONFIG, Value::Array(v)) if v.is_empty() => {}
            (CONFIG, _) => {
                return Err(crate::tr!("hd.{f} : arguments inattendus", f = fonction));
            }
            (BARRE, v) => decouper(&mut out, BARRE, v),
            (_, v) => liste(&mut out, &fonction).push(v),
        }
    }
    Ok(out)
}

fn liste<'a>(out: &'a mut Valeurs, nom: &str) -> &'a mut Vec<Value> {
    let v = out
        .entry(nom.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    match v {
        Value::Array(l) => l,
        // Seules des listes entrent sous ces noms.
        _ => unreachable!("{nom} est une liste"),
    }
}

/// Range `v` sous `cle` ; un groupe, sous un nom par réglage. Ce que tenait
/// déjà ce nom s'en va.
fn decouper(out: &mut Valeurs, cle: &str, v: Value) {
    let groupe = format!("{cle}.");
    out.retain(|k, _| k != cle && !k.starts_with(&groupe));
    match v {
        Value::Object(m)
            if !m.contains_key(SUITE)
                && m.keys()
                    .all(|k| !k.trim().is_empty() && groupe.len() + k.len() <= NOM_MAX) =>
        {
            for (k, v) in m {
                out.insert(format!("{groupe}{k}"), v);
            }
        }
        v => {
            out.insert(cle.to_string(), v);
        }
    }
}

fn executer(source: &str, appels: &Appels) -> mlua::Result<()> {
    let lua = Lua::new_with(StdLib::NONE, LuaOptions::default())?;
    lua.set_memory_limit(64 << 20)?;
    let hd = lua.create_table()?;
    let meta = lua.create_table()?;
    let appels = appels.clone();
    meta.set(
        "__index",
        lua.create_function(move |lua, (_, fonction): (Table, String)| {
            let appels = appels.clone();
            lua.create_function(move |_, arguments: MultiValue| {
                let arguments = arguments
                    .iter()
                    .map(|v| en_json(v, 0))
                    .collect::<mlua::Result<Vec<_>>>()?;
                if let Ok(mut a) = appels.lock() {
                    a.push((fonction.clone(), arguments));
                }
                Ok(())
            })
        })?,
    )?;
    hd.set_metatable(Some(meta))?;
    lua.globals().set("hd", hd)?;
    lua.load(source).set_name("@settings.lua").exec()
}

fn en_json(v: &LuaValue, profondeur: usize) -> mlua::Result<Value> {
    let non = |quoi: &str| Err(mlua::Error::runtime(quoi.to_string()));
    if profondeur > PROFONDEUR_MAX {
        return non("table trop profonde");
    }
    Ok(match v {
        LuaValue::Nil => Value::Null,
        LuaValue::Boolean(b) => Value::Bool(*b),
        LuaValue::Integer(i) => Value::from(*i),
        LuaValue::Number(n) => match Number::from_f64(*n) {
            Some(n) => Value::Number(n),
            None => return non("nombre sans valeur"),
        },
        LuaValue::String(s) => Value::String(s.to_str()?.to_string()),
        LuaValue::Table(t) => {
            let longueur = t.raw_len();
            let mut suite = Vec::with_capacity(longueur);
            for i in 1..=longueur {
                suite.push(en_json(&t.raw_get(i)?, profondeur + 1)?);
            }
            let mut noms = Map::new();
            for paire in t.pairs::<LuaValue, LuaValue>() {
                let (cle, v) = paire?;
                match cle {
                    LuaValue::String(s) => {
                        let s = s.to_str()?;
                        let double = if s.starts_with(SUITE) { SUITE } else { "" };
                        noms.insert(format!("{double}{}", &*s), en_json(&v, profondeur + 1)?);
                    }
                    LuaValue::Integer(i) if i >= 1 && i as usize <= longueur => {}
                    _ => return non("clé de table inattendue"),
                }
            }
            if noms.is_empty() {
                Value::Array(suite)
            } else {
                if !suite.is_empty() {
                    noms.insert(SUITE.into(), Value::Array(suite));
                }
                Value::Object(noms)
            }
        }
        _ => return non("ni texte, ni nombre, ni table"),
    })
}

/// Le Lua qui pose ces valeurs : ce que lit le chargeur.
pub fn en_lua(valeurs: &Valeurs) -> Result<String, String> {
    let mut groupes: BTreeMap<&str, Value> = BTreeMap::new();
    for (nom, v) in valeurs {
        if reserve(nom) && nom != BARRE {
            continue;
        }
        let Some((groupe, cle)) = nom.split_once('.') else {
            // Trié : le nom entier vient avant ses réglages.
            groupes.insert(nom, v.clone());
            continue;
        };
        let g = groupes
            .entry(groupe)
            .or_insert_with(|| Value::Object(Map::new()));
        if !g.is_object() {
            *g = Value::Object(Map::new());
        }
        if let Value::Object(m) = g {
            m.insert(cle.to_string(), v.clone());
        }
    }
    let barre = groupes.remove(BARRE);
    let mut o = String::from(ENTETE);
    o.push_str("hd.config({\n");
    for (nom, v) in &groupes {
        champ(&mut o, nom, v, 1)?;
    }
    o.push_str("})\n");
    for (fonction, arguments) in LISTES {
        let Some(v) = valeurs.get(fonction) else {
            continue;
        };
        let refus = || crate::tr!("« {n} » n'est pas une liste", n = fonction);
        for element in v.as_array().ok_or_else(refus)? {
            let arguments: Vec<&Value> = if arguments == 1 {
                vec![element]
            } else {
                element.as_array().ok_or_else(refus)?.iter().collect()
            };
            let _ = write!(o, "hd.{fonction}(");
            for (i, a) in arguments.into_iter().enumerate() {
                if i > 0 {
                    o.push_str(", ");
                }
                en_texte(&mut o, a, 0)?;
            }
            o.push_str(")\n");
        }
    }
    if let Some(b) = barre {
        o.push_str("hd.bar(");
        en_texte(&mut o, &b, 0)?;
        o.push_str(")\n");
    }
    Ok(o)
}

/// `nom = valeur,` sur sa ligne.
fn champ(o: &mut String, nom: &str, v: &Value, retrait: usize) -> Result<(), String> {
    let _ = write!(o, "{:1$}", "", retrait * 4);
    if nom_simple(nom) {
        o.push_str(nom);
    } else {
        let _ = write!(o, "[\"{}\"]", lua_escape(nom));
    }
    o.push_str(" = ");
    en_texte(o, v, retrait)?;
    o.push_str(",\n");
    Ok(())
}

fn nom_simple(nom: &str) -> bool {
    const RESERVES: [&str; 22] = [
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if",
        "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    ];
    nom.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && nom.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !RESERVES.contains(&nom)
}

fn en_texte(o: &mut String, v: &Value, retrait: usize) -> Result<(), String> {
    if retrait > PROFONDEUR_MAX {
        return Err(crate::i18n::tr("réglage trop profond").into());
    }
    match v {
        Value::Null => o.push_str("nil"),
        Value::Bool(b) => {
            let _ = write!(o, "{b}");
        }
        Value::Number(n) => {
            let _ = write!(o, "{n}");
        }
        Value::String(s) => {
            let _ = write!(o, "\"{}\"", lua_escape(s));
        }
        Value::Array(l) => {
            let court = l.iter().all(|v| !v.is_object() && !v.is_array());
            o.push('{');
            suite(o, l, retrait, court)?;
            o.push('}');
        }
        Value::Object(m) => {
            o.push('{');
            if let Some(Value::Array(l)) = m.get(SUITE) {
                suite(o, l, retrait, false)?;
            }
            if !o.ends_with('\n') {
                o.push('\n');
            }
            for (nom, v) in m.iter().filter(|(n, _)| *n != SUITE) {
                let nom = nom.strip_prefix(SUITE).unwrap_or(nom);
                champ(o, nom, v, retrait + 1)?;
            }
            let _ = write!(o, "{:1$}}}", "", retrait * 4);
        }
    }
    Ok(())
}

/// Les éléments d'une suite : sur la ligne s'ils sont courts, sinon un par
/// ligne.
fn suite(o: &mut String, l: &[Value], retrait: usize, court: bool) -> Result<(), String> {
    if l.is_empty() {
        return Ok(());
    }
    if court {
        for v in l {
            o.push(' ');
            en_texte(o, v, retrait + 1)?;
            o.push(',');
        }
        o.push(' ');
        return Ok(());
    }
    o.push('\n');
    for v in l {
        let _ = write!(o, "{:1$}", "", (retrait + 1) * 4);
        en_texte(o, v, retrait + 1)?;
        o.push_str(",\n");
    }
    let _ = write!(o, "{:1$}", "", retrait * 4);
    Ok(())
}

/// Ce qu'il faut écrire pour passer de `avant` à `apres` ; `None` oublie.
pub fn ecart(avant: &Valeurs, apres: Valeurs) -> BTreeMap<String, Option<Value>> {
    let partis = avant
        .keys()
        .filter(|k| !apres.contains_key(*k))
        .map(|k| (k.clone(), None))
        .collect::<Vec<_>>();
    apres
        .into_iter()
        .filter(|(k, v)| avant.get(k) != Some(v))
        .map(|(k, v)| (k, Some(v)))
        .chain(partis)
        .collect()
}

/// Ce Lua survit à l'aller-retour par la base. Appelé par chaque essai qui
/// écrit des réglages (`Settings::to_lua`) : tous les réglages que les essais
/// du dépôt savent écrire y passent.
#[cfg(test)]
pub fn verifier_aller_retour(source: &str) {
    let v = du_lua(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    let retour = en_lua(&v).unwrap();
    let relu = du_lua(&retour).unwrap_or_else(|e| panic!("{e}\n{retour}"));
    assert_eq!(v, relu, "{source}\n---\n{retour}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn v(j: Value) -> Valeurs {
        serde_json::from_value(j).unwrap()
    }

    #[test]
    fn chaque_appel_devient_des_valeurs() {
        let lu = du_lua(
            r##"
            hd.config({ workspaces = 5, reduced_motion = false,
                theme = { accent = "#fff", radius = 0.5 }, zones = {},
                hypr = { ["general.gaps_in"] = 4 }, monitors = { "DP-1", "DP-2" } })
            hd.wallpaper({ path = "~/a.png" })
            hd.icon({ app = "kitty" })
            hd.icon({ label = "É\n\"x\"", path = "~" })
            hd.widget("clock", { size = 72 })
            hd.disable("vieux")
            hd.bar({ height = 36, right = { "tray", { "clock", format = "%H" } } })
            "##,
        )
        .unwrap();
        assert_eq!(
            lu,
            v(json!({
                "workspaces": 5, "reduced_motion": false,
                "theme.accent": "#fff", "theme.radius": 0.5, "zones": [],
                "hypr.general.gaps_in": 4, "monitors": ["DP-1", "DP-2"],
                "wallpaper": [{"path": "~/a.png"}],
                "icon": [{"app": "kitty"}, {"label": "É\n\"x\"", "path": "~"}],
                "widget": [["clock", {"size": 72}]],
                "disable": ["vieux"],
                "bar.height": 36,
                "bar.right": ["tray", {"@": ["clock"], "format": "%H"}],
            }))
        );
        assert_eq!(du_lua(&en_lua(&lu).unwrap()).unwrap(), lu);
    }

    #[test]
    fn les_cas_a_part_reviennent_aussi() {
        for source in [
            "",
            "hd.config({})",
            "hd.bar(false)",
            // Noms à échapper, mots de Lua, nom qui commence par le signe.
            r#"hd.config({ a = { ["end"] = 1, ["@"] = 2, ["@x"] = 3, ["é à"] = 4 } })"#,
            // Une suite et des noms dans un groupe : il reste entier.
            r#"hd.config({ a = { "x", b = { 1, 2, { c = true } } } })"#,
            r#"hd.config({ a = { [""] = 1 } })"#,
            "hd.config({ a = -1.5, b = 1e300, c = 9007199254740993 })",
        ] {
            verifier_aller_retour(source);
        }
        let long = format!("hd.config({{ a = {{ {} = 1 }} }})", "n".repeat(300));
        assert!(du_lua(&long).unwrap().contains_key("a"), "pas découpé");
        verifier_aller_retour(&long);
        // Le dernier appel l'emporte, sans rien laisser du premier.
        let v = du_lua("hd.bar({ height = 3 }) hd.bar(false)").unwrap();
        assert_eq!(v, self::v(json!({"bar": false})));
    }

    #[test]
    fn ce_qui_n_est_pas_un_reglage_est_refuse() {
        for source in [
            "hd.exec('rm')",
            "os.execute('x')",
            "hd.config({ f = function() end })",
            "hd.config({ icon = {} })",
            "hd.config(1)",
            "hd.widget('x')",
            "hd.config({ [3] = 1 })",
            "hd.config({ a = 0/0 })",
            "ceci n'est pas du Lua (",
        ] {
            assert!(du_lua(source).is_err(), "{source}");
        }
        // Écrit dans la base par un autre, de travers.
        assert!(en_lua(&v(json!({"icon": 3}))).is_err());
        assert!(en_lua(&v(json!({"widget": [3]}))).is_err());
        // Un groupe et ses réglages à la fois : les réglages complètent.
        let lua = en_lua(&v(json!({"a": {"x": 1}, "a.y": 2}))).unwrap();
        assert_eq!(du_lua(&lua).unwrap(), v(json!({"a.x": 1, "a.y": 2})));
    }

    #[test]
    fn on_n_ecrit_que_l_ecart() {
        let avant = v(json!({"a": 1, "b": 2, "c": [1]}));
        let e = ecart(&avant, v(json!({"a": 1, "b": 3, "d": true})));
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({"b": 3, "c": null, "d": true})
        );
        assert!(ecart(&avant, avant.clone()).is_empty());
    }
}
