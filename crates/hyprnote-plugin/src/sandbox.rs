//! Copie de `hyprterm-plugin/src/sandbox.rs` (même auteur) : HyprNote et son
//! miroir public restent indépendants de HyprTerm. Une correction de
//! sécurité faite là-bas se reporte ici.
//!
//! Lua bridé, commun aux plugins et à la configuration : ni fichiers, ni
//! processus, ni bibliothèques chargées ; mémoire et temps plafonnés.

use mlua::{HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Value, VmState};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Mémoire d'un plugin (ou de la configuration).
const MEMORY: usize = 32 << 20;

/// Échéance de l'appel en cours : au-delà, le Lua est interrompu.
#[derive(Clone, Default)]
pub struct Budget(Rc<Cell<Option<Instant>>>);

impl Budget {
    /// Exécute `f` avec ce temps. Un appel dans l'appel garde l'échéance de
    /// l'appelant.
    pub fn run<T>(&self, time: Duration, f: impl FnOnce() -> T) -> T {
        let outer = self.0.get();
        if outer.is_none() {
            self.0.set(Some(Instant::now() + time));
        }
        let out = f();
        self.0.set(outer);
        out
    }

    /// Le temps passé à attendre l'application (ou un programme borné par
    /// ailleurs) ne compte pas.
    pub fn paused<T>(&self, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let out = f();
        if let Some(end) = self.0.get() {
            self.0.set(Some(end + start.elapsed()));
        }
        out
    }
}

/// Un Lua sans entrées-sorties : `string`, `table`, `math`, `utf8`, et
/// `os.date`, `os.time`, `os.clock`, `os.getenv`.
pub fn lua(budget: &Budget) -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8 | StdLib::OS,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(MEMORY)?;
    let b = budget.0.clone();
    let spent = lua.create_function({
        let b = b.clone();
        move |_, ()| Ok(b.get().is_some_and(|end| Instant::now() > end))
    })?;
    lua.globals().set("__spent", spent)?;
    lua.load(
        r#"
        local o = os
        os = { date = o.date, time = o.time, clock = o.clock, getenv = o.getenv, difftime = o.difftime }
        dofile, loadfile, require, package, io, debug = nil, nil, nil, nil, nil, nil
        -- Pas de bytecode : seulement du texte.
        local l = load
        load = function(chunk, name, _, env)
            if env == nil then return l(chunk, name, "t") end
            return l(chunk, name, "t", env)
        end
        string.dump = nil
        -- Une échéance dépassée traverse les pcall : sinon une boucle de
        -- pcall la ferait taire à chaque tour.
        local raw, xraw, spent, pack, unpack, err = pcall, xpcall, __spent, table.pack, table.unpack, error
        local function checked(r)
            if spent() then err("temps dépassé : appel interrompu", 0) end
            return unpack(r, 1, r.n)
        end
        pcall = function(f, ...) return checked(pack(raw(f, ...))) end
        xpcall = function(f, h, ...) return checked(pack(xraw(f, h, ...))) end
        __spent = nil
        "#,
    )
    .set_name("=prelude")
    .exec()?;
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(5_000),
        move |_, _| match b.get() {
            Some(end) if Instant::now() > end => {
                Err(mlua::Error::runtime("temps dépassé : appel interrompu"))
            }
            _ => Ok(VmState::Continue),
        },
    )?;
    Ok(lua)
}

/// Évalue un fichier de configuration : la table qu'il rend, en JSON.
pub fn config(source: &str, name: &str) -> Result<serde_json::Value, String> {
    let budget = Budget::default();
    let lua = lua(&budget).map_err(|e| first_line(&e))?;
    let value: Value = budget
        .run(Duration::from_secs(1), || {
            lua.load(source).set_name(format!("@{name}")).eval()
        })
        .map_err(|e| first_line(&e))?;
    match value {
        Value::Nil => Ok(serde_json::json!({})),
        Value::Table(_) => to_json(&lua, value),
        _ => Err("le fichier doit rendre une table (« return { … } »)".into()),
    }
}

/// Une valeur Lua en JSON ; fonctions et données propres à Lua écartées.
pub fn to_json(lua: &Lua, v: Value) -> Result<serde_json::Value, String> {
    let options = mlua::serde::de::Options::new()
        .deny_unsupported_types(false)
        .deny_recursive_tables(true);
    lua.from_value_with(v, options).map_err(|e| first_line(&e))
}

/// Première ligne d'une erreur Lua (sans la pile).
pub fn first_line(e: &mlua::Error) -> String {
    let text = e.to_string();
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("erreur");
    line.trim_start_matches("runtime error: ").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_lue() {
        let v = config("local n = 10 return { size = n + 4, font = 'X' }", "essai").unwrap();
        assert_eq!(v["size"], 14);
        assert_eq!(v["font"], "X");
        assert_eq!(config("", "vide").unwrap(), serde_json::json!({}));
        assert!(config("return 3", "nombre").is_err());
        let e = config("return {", "hyprnote.lua").unwrap_err();
        assert!(e.contains("hyprnote.lua"), "{e}");
    }

    #[test]
    fn rien_du_systeme() {
        for code in [
            "return { x = io.open('/etc/passwd') }",
            "return { x = os.execute('true') }",
            "return { x = require('x') }",
            "return { x = dofile('/etc/passwd') }",
        ] {
            assert!(config(code, "essai").is_err(), "{code}");
        }
    }

    #[test]
    fn boucle_sans_fin_et_memoire() {
        let start = Instant::now();
        assert!(config("while true do end", "boucle").is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(config("local t = 'x' while true do t = t .. t end", "gros").is_err());
        // Un pcall n'échappe pas à l'échéance.
        assert!(
            config(
                "while true do pcall(function() while true do end end) end",
                "ruse"
            )
            .is_err()
        );
    }
}
