//! Plugins trouvés, et ce que l'utilisateur leur a accordé.
//!
//! Un plugin est un fichier `<nom>.lua` ou un dossier `<nom>/init.lua`, pris
//! dans `~/.config/hyprterm/plugins`, `~/.local/share/hyprterm/plugins`,
//! `/usr/share/hyprterm/plugins`, puis parmi ceux livrés : le premier trouvé
//! l'emporte. Un plugin livré tourne dès l'installation ; un fichier de
//! l'utilisateur, même sous le nom d'un plugin livré, attend d'être activé,
//! ses permissions lues.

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
    /// `None` : livré avec HyprTerm.
    pub path: Option<PathBuf>,
    pub source: String,
    pub manifest: Result<Manifest, String>,
    /// Fichier qui remplace un plugin livré du même nom.
    pub replaces: bool,
}

impl Found {
    pub fn read(id: &str, path: Option<PathBuf>, source: String) -> Found {
        Found {
            manifest: read_manifest(id, &source),
            id: id.to_owned(),
            path,
            source,
            replaces: false,
        }
    }

    pub fn builtin(&self) -> bool {
        self.path.is_none()
    }

    fn permissions(&self) -> &[Permission] {
        self.manifest.as_ref().map_or(&[], |m| &m.permissions)
    }
}

fn read_manifest(id: &str, source: &str) -> Result<Manifest, String> {
    let budget = sandbox::Budget::default();
    let lua = sandbox::lua(&budget).map_err(|e| sandbox::first_line(&e))?;
    crate::host::inert(&lua).map_err(|e| sandbox::first_line(&e))?;
    let t: mlua::Table = budget
        .run(Duration::from_millis(500), || {
            lua.load(source).set_name(format!("@{id}")).eval()
        })
        .map_err(|e| sandbox::first_line(&e))?;
    Manifest::read(&lua, id, &t)
}

/// Choix de l'utilisateur pour un plugin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grant {
    pub enabled: bool,
    pub permissions: Vec<Permission>,
}

/// `~/.local/state/hyprterm/plugins.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grants {
    /// Plugins livrés : coupés par l'utilisateur.
    pub disabled: Vec<String>,
    /// Plugins de l'utilisateur.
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

impl Registry {
    /// Plugins de ces dossiers (dans l'ordre de préférence), puis livrés.
    pub fn scan(dirs: &[PathBuf], grants: Grants) -> Registry {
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
                plugins.push(Found::read(&id, Some(file), source));
            }
        }
        for (id, source) in crate::BUILTIN {
            if let Some(p) = plugins.iter_mut().find(|p| p.id == *id) {
                p.replaces = true;
            }
            plugins.push(Found::read(id, None, (*source).to_owned()));
        }
        Registry { plugins, grants }
    }

    /// Ce plugin est-il allumé (choix de l'utilisateur) ?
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

    /// Allume ou coupe. Allumer un plugin de l'utilisateur lui accorde ce
    /// qu'il demande (la fenêtre vient de le montrer).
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
    (sane && file.is_file()).then(|| (id.to_owned(), file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("hyprterm-plugins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn plugins_livres_lisibles() {
        let r = Registry::scan(&[], Grants::default());
        assert_eq!(r.plugins.len(), crate::BUILTIN.len());
        for p in &r.plugins {
            let m = p
                .manifest
                .as_ref()
                .unwrap_or_else(|e| panic!("{} : {e}", p.id));
            assert!(!m.description.is_empty(), "{}", p.id);
            for o in m.options.keys() {
                assert!(m.labels.contains_key(o), "{} : option {o} sans nom", p.id);
            }
            assert!(r.enabled(p));
        }
    }

    #[test]
    fn plugin_de_l_utilisateur_attend_son_accord() {
        let d = dir("accord");
        std::fs::write(
            d.join("search.lua"),
            "return { name = 'Autre', permissions = { 'exec' } }",
        )
        .unwrap();
        std::fs::create_dir(d.join("dossier")).unwrap();
        std::fs::write(d.join("dossier/init.lua"), "return { name = 'D' }").unwrap();
        std::fs::write(d.join("casse.lua"), "return {").unwrap();
        std::fs::write(d.join("mauvais nom.lua"), "return {}").unwrap();
        let mut r = Registry::scan(std::slice::from_ref(&d), Grants::default());
        // Le plugin livré continue tant que le remplaçant n'est pas activé.
        let running = |r: &Registry| {
            r.running()
                .iter()
                .map(|p| (p.id.clone(), p.builtin()))
                .collect::<Vec<_>>()
        };
        assert!(running(&r).contains(&("search".into(), true)));
        assert!(!r.plugins.iter().any(|p| p.id.contains(' ')));
        assert!(
            r.plugins
                .iter()
                .any(|p| p.id == "casse" && p.manifest.is_err())
        );
        r.set_enabled("search", false, true);
        assert!(running(&r).contains(&("search".into(), false)));
        assert!(!running(&r).contains(&("search".into(), true)));
        let p = r.plugins.iter().find(|p| p.id == "search").unwrap();
        assert_eq!(r.granted(p), [Permission::Exec]);

        // Le fichier demande ensuite davantage : pas accordé en silence.
        let grants = r.grants.clone();
        std::fs::write(
            d.join("search.lua"),
            "return { name = 'Autre', permissions = { 'exec', 'send_text' } }",
        )
        .unwrap();
        let r = Registry::scan(std::slice::from_ref(&d), grants.clone());
        let p = r.plugins.iter().find(|p| p.id == "search").unwrap();
        assert!(r.wants_more(p));
        assert_eq!(r.granted(p), [Permission::Exec]);

        let file = d.join("etat/plugins.json");
        grants.save(&file).unwrap();
        assert_eq!(Grants::load(&file), grants);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
