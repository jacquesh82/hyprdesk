//! Dossiers XDG de HyprStore (spécification §10.1), avec les replis
//! standard. HyprStore n'écrit que là (et, plus tard, dans
//! `$XDG_DATA_HOME/applications/` pour ses lanceurs préfixés).
//!
//! Le cache (catalogue, médias) et l'état (historique) sont séparés :
//! purger l'un ne touche pas l'autre.

use std::path::{Path, PathBuf};

/// Nom des dossiers de HyprStore sous chaque racine XDG.
pub const DOSSIER: &str = "hyprstore";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chemins {
    /// `$XDG_CONFIG_HOME/hyprstore` : `config.toml`.
    pub config: PathBuf,
    /// `$XDG_DATA_HOME/hyprstore` : données persistantes (AppImage gérées).
    pub data: PathBuf,
    /// `$XDG_CACHE_HOME/hyprstore` : catalogue et médias, reconstructibles.
    pub cache: PathBuf,
    /// `$XDG_STATE_HOME/hyprstore` : historique des opérations.
    pub state: PathBuf,
    /// `$XDG_RUNTIME_DIR/hyprstore` : socket de l'instance unique.
    pub runtime: Option<PathBuf>,
}

impl Chemins {
    /// D'après l'environnement du processus.
    pub fn depuis_env() -> Option<Self> {
        Self::depuis(|k| std::env::var_os(k).map(PathBuf::from))
    }

    /// D'après une fonction de lecture des variables (essais). `None` sans
    /// `HOME` ni racines XDG absolues.
    pub fn depuis(var: impl Fn(&str) -> Option<PathBuf>) -> Option<Self> {
        // La spécification XDG ignore une valeur vide ou relative.
        let absolu = |k: &str| var(k).filter(|p| p.is_absolute());
        let home = absolu("HOME");
        let racine = |k: &str, repli: &str| -> Option<PathBuf> {
            absolu(k).or_else(|| home.as_ref().map(|h| h.join(repli)))
        };
        Some(Self {
            config: racine("XDG_CONFIG_HOME", ".config")?.join(DOSSIER),
            data: racine("XDG_DATA_HOME", ".local/share")?.join(DOSSIER),
            cache: racine("XDG_CACHE_HOME", ".cache")?.join(DOSSIER),
            state: racine("XDG_STATE_HOME", ".local/state")?.join(DOSSIER),
            runtime: absolu("XDG_RUNTIME_DIR").map(|r| r.join(DOSSIER)),
        })
    }

    /// Tous sous une même racine (essais, `--demo` isolé).
    pub fn sous(racine: &Path) -> Self {
        Self {
            config: racine.join("config").join(DOSSIER),
            data: racine.join("data").join(DOSSIER),
            cache: racine.join("cache").join(DOSSIER),
            state: racine.join("state").join(DOSSIER),
            runtime: Some(racine.join("runtime").join(DOSSIER)),
        }
    }

    pub fn fichier_config(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// Base du catalogue (cache : supprimable à tout moment).
    pub fn base_catalogue(&self) -> PathBuf {
        self.cache.join("catalogue.sqlite")
    }

    /// Base de l'historique (état : jamais purgée avec le cache).
    pub fn base_historique(&self) -> PathBuf {
        self.state.join("historique.sqlite")
    }

    /// Médias mis en cache (icônes, captures).
    pub fn medias(&self) -> PathBuf {
        self.cache.join("medias")
    }

    /// AppImage gérées par HyprStore.
    pub fn appimages(&self) -> PathBuf {
        self.data.join("appimages")
    }

    pub fn socket(&self) -> Option<PathBuf> {
        self.runtime.as_ref().map(|r| r.join("control.sock"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(paires: &[(&str, &str)]) -> impl Fn(&str) -> Option<PathBuf> {
        let v: Vec<(String, String)> = paires
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| {
            v.iter()
                .find(|(c, _)| c == k)
                .map(|(_, x)| PathBuf::from(x))
        }
    }

    #[test]
    fn replis_standard() {
        let c = Chemins::depuis(env(&[("HOME", "/home/u")])).unwrap();
        assert_eq!(c.config, Path::new("/home/u/.config/hyprstore"));
        assert_eq!(c.data, Path::new("/home/u/.local/share/hyprstore"));
        assert_eq!(c.cache, Path::new("/home/u/.cache/hyprstore"));
        assert_eq!(c.state, Path::new("/home/u/.local/state/hyprstore"));
        assert_eq!(c.runtime, None);
        assert_eq!(
            c.fichier_config(),
            Path::new("/home/u/.config/hyprstore/config.toml")
        );
    }

    #[test]
    fn variables_xdg_et_valeurs_relatives_ignorees() {
        let c = Chemins::depuis(env(&[
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_CACHE_HOME", "relatif/cache"),
            ("XDG_STATE_HOME", ""),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ]))
        .unwrap();
        assert_eq!(c.config, Path::new("/cfg/hyprstore"));
        assert_eq!(c.cache, Path::new("/home/u/.cache/hyprstore"));
        assert_eq!(c.state, Path::new("/home/u/.local/state/hyprstore"));
        assert_eq!(
            c.socket().unwrap(),
            Path::new("/run/user/1000/hyprstore/control.sock")
        );
    }

    #[test]
    fn cache_et_historique_separes() {
        let c = Chemins::depuis(env(&[("HOME", "/h")])).unwrap();
        assert!(!c.base_historique().starts_with(&c.cache));
        assert!(c.base_catalogue().starts_with(&c.cache));
        assert!(Chemins::depuis(env(&[])).is_none());
    }
}
