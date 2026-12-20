//! Plugins trouvés, et ce que la personne leur a accordé.
//!
//! Un plugin est un fichier `<nom>.lua` ou un dossier `<nom>/init.lua`, pris
//! dans `~/.config/hyprnote/plugins`, `~/.local/share/hyprnote/plugins`,
//! `/usr/share/hyprnote/plugins`, puis parmi ceux livrés : le premier trouvé
//! l'emporte. Un plugin livré tourne dès l'installation ; un fichier de la
//! personne, même sous le nom d'un plugin livré, attend d'être activé, ses
//! permissions lues. Même règle que HyprTerm (`hyprterm-plugin`).

use crate::manifest::{Manifest, Permission};
use crate::sandbox;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Taille maximale d'un plugin.
const MAX_SOURCE: u64 = 1 << 20;

#[derive(Debug, Clone)]
pub struct Found {
    pub id: String,
    /// `None` : livré avec HyprNote.
    pub path: Option<PathBuf>,
    pub source: String,
    pub manifest: Result<Manifest, String>,
    /// Fichier qui remplace un plugin livré du même nom.
    pub replaces: bool,
}

impl Found {
    pub fn read(id: &str, path: Option<PathBuf>, source: String, fr: bool) -> Found {
        Found {
            manifest: read_manifest(id, &source, fr),
            id: id.to_owned(),
            path,
            source,
            replaces: false,
        }
    }

    pub fn builtin(&self) -> bool {
        self.path.is_none()
    }

    pub fn permissions(&self) -> &[Permission] {
        self.manifest.as_ref().map_or(&[], |m| &m.permissions)
    }
}

fn read_manifest(id: &str, source: &str, fr: bool) -> Result<Manifest, String> {
    let budget = sandbox::Budget::default();
    let lua = sandbox::lua(&budget).map_err(|e| sandbox::first_line(&e))?;
    crate::host::inert(&lua, fr).map_err(|e| sandbox::first_line(&e))?;
    let t: mlua::Table = budget
        .run(Duration::from_millis(500), || {
            lua.load(source).set_name(format!("@{id}")).eval()
        })
        .map_err(|e| sandbox::first_line(&e))?;
    Manifest::read(id, &t, fr)
}

/// Choix de la personne pour un plugin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grant {
    pub enabled: bool,
    pub permissions: Vec<Permission>,
}

/// `~/.local/state/hyprnote/plugins.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grants {
    /// Plugins livrés : coupés par la personne.
    pub disabled: Vec<String>,
    /// Plugins de la personne.
    pub user: BTreeMap<String, Grant>,
}

impl Grants {
    pub fn load(file: &Path) -> Grants {
        std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = file.with_extension("json.new");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, file)
    }
}

#[derive(Debug, Default)]
pub struct Registry {
    pub plugins: Vec<Found>,
    pub grants: Grants,
}

/// Dossiers des plugins, dans l'ordre de préférence.
pub fn dirs() -> Vec<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = env("HOME").unwrap_or_default();
    let config = env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let data = env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
    vec![
        config.join("hyprnote/plugins"),
        data.join("hyprnote/plugins"),
        PathBuf::from("/usr/share/hyprnote/plugins"),
    ]
}

/// `~/.local/state/hyprnote/plugins.json`.
pub fn grants_file() -> PathBuf {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    env("XDG_STATE_HOME")
        .unwrap_or_else(|| env("HOME").unwrap_or_default().join(".local/state"))
        .join("hyprnote/plugins.json")
}

impl Registry {
    /// Plugins de ces dossiers (dans l'ordre de préférence), puis livrés.
    pub fn scan(dirs: &[PathBuf], grants: Grants, fr: bool) -> Registry {
        let mut plugins: Vec<Found> = Vec::new();
        for dir in dirs {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            entries.sort();
            for path in entries {
                let Some((id, file)) = plugin_file(&path) else {
                    continue;
                };
                if plugins.iter().any(|p| p.id == id) {
                    continue;
                }
                let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_SOURCE);
                let Some(source) = small.then(|| std::fs::read_to_string(&file).ok()).flatten()
                else {
                    continue;
                };
                plugins.push(Found::read(&id, Some(file), source, fr));
            }
        }
        for (id, source) in crate::BUILTIN {
            if let Some(p) = plugins.iter_mut().find(|p| p.id == *id) {
                p.replaces = true;
            }
            plugins.push(Found::read(id, None, (*source).to_owned(), fr));
        }
        Registry { plugins, grants }
    }

    /// Ce plugin est-il allumé (choix de la personne) ?
    pub fn enabled(&self, p: &Found) -> bool {
        if p.builtin() {
            !self.grants.disabled.contains(&p.id)
        } else {
            self.grants.user.get(&p.id).is_some_and(|g| g.enabled)
        }
    }

    /// Le plugin demande plus que ce qui lui a été accordé (il a changé).
    pub fn wants_more(&self, p: &Found) -> bool {
        self.enabled(p)
            && !p.builtin()
            && p.permissions().iter().any(|x| !self.granted(p).contains(x))
    }

    /// Permissions en vigueur : demandées et accordées.
    pub fn granted(&self, p: &Found) -> Vec<Permission> {
        if p.builtin() {
            return p.permissions().to_vec();
        }
        let given = self.grants.user.get(&p.id);
        p.permissions()
            .iter()
            .copied()
            .filter(|x| given.is_some_and(|g| g.permissions.contains(x)))
            .collect()
    }

    /// Ceux qui tournent : allumés et lisibles ; un fichier allumé remplace
    /// le plugin livré du même nom.
    pub fn running(&self) -> Vec<&Found> {
        let mut out: Vec<&Found> = Vec::new();
        for p in &self.plugins {
            if self.enabled(p) && p.manifest.is_ok() && !out.iter().any(|o| o.id == p.id) {
                out.push(p);
            }
        }
        out
    }

    /// Allume ou coupe. Allumer un plugin de la personne lui accorde ce
    /// qu'il demande (le panneau vient de le montrer).
    pub fn set_enabled(&mut self, id: &str, builtin: bool, on: bool) {
        if builtin {
            self.grants.disabled.retain(|d| d != id);
            if !on {
                self.grants.disabled.push(id.to_owned());
                self.grants.disabled.sort();
            }
            return;
        }
        let permissions = self
            .plugins
            .iter()
            .find(|p| p.id == id && !p.builtin())
            .map(|p| p.permissions().to_vec())
            .unwrap_or_default();
        let g = self.grants.user.entry(id.to_owned()).or_default();
        g.enabled = on;
        g.permissions = if on { permissions } else { Vec::new() };
    }
}

/// `nom.lua` ou `nom/init.lua` ; noms sages seulement.
fn plugin_file(path: &Path) -> Option<(String, PathBuf)> {
    let (id, file) = if path.is_dir() {
        (path.file_name()?.to_str()?, path.join("init.lua"))
    } else if path.extension().is_some_and(|e| e == "lua") {
        (path.file_stem()?.to_str()?, path.to_owned())
    } else {
        return None;
    };
    let sane = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    (sane && id != "hyprnote.meta").then(|| (id.to_owned(), file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hyprnote-plugins-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn livres_allumes_ceux_de_la_personne_attendent() {
        let d = dossier("registre");
        std::fs::write(
            d.join("compte.lua"),
            r#"return { name = "Compte", permissions = { "read_document" } }"#,
        )
        .unwrap();
        std::fs::write(d.join("casse.lua"), "return {").unwrap();
        std::fs::write(d.join("pas un nom.lua"), "return {}").unwrap();
        let mut r = Registry::scan(std::slice::from_ref(&d), Grants::default(), true);
        let ids: Vec<&str> = r.plugins.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["casse", "compte", "lyra"]);
        let lyra = r.plugins.iter().find(|p| p.id == "lyra").unwrap();
        assert!(lyra.manifest.is_ok(), "{:?}", lyra.manifest);
        assert!(r.enabled(lyra));
        let running: Vec<&str> = r.running().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(running, ["lyra"]);
        assert!(r.plugins[0].manifest.is_err());

        r.set_enabled("compte", false, true);
        let compte = r.plugins.iter().find(|p| p.id == "compte").unwrap();
        assert_eq!(r.granted(compte), [Permission::ReadDocument]);
        r.set_enabled("lyra", true, false);
        let running: Vec<&str> = r.running().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(running, ["compte"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
