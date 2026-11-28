//! Défaut nouveau qui réécrit la configuration d'autres applications
//! (règle de MLG-410).
//!
//! Une mise à jour ne change rien sans qu'on le demande : une installation
//! existante qui n'a pas la clé reçoit, une seule fois, la valeur qui garde
//! son comportement d'avant (« Laisser chaque application », `system`),
//! écrite dans `settings.lua`. Une première installation prend le défaut.
//! Un choix explicite n'est jamais touché. Le réglage reste ensuite libre
//! dans Réglages et par `hyprdesk config set`.
//!
//! Servent cette règle : le rendu du texte (`crate::textrender`, MLG-371) et
//! la mise à l'échelle des applications (`crate::scaling`, MLG-372).

use std::path::Path;

use crate::config::Config;

/// Le démon a déjà tourné sur ce compte : les marques `first-start` et
/// `bar-offered` de `crate::bar_offer` sont dans son dossier d'état. Les
/// réglages seuls ne le disent pas : `hyprdesk init` (install.sh) écrit le
/// bureau de départ dans `settings.lua` avant le premier démarrage.
pub fn existing_install(state: &Path) -> bool {
    state.join("first-start").exists() || state.join("bar-offered").exists()
}

/// Faut-il écrire la valeur qui garde le comportement d'avant ?
pub fn keeps_behaviour(has_key: bool, existing_install: bool) -> bool {
    !has_key && existing_install
}

/// Une seule fois par `mark` (fichier du dossier d'état `state`) : pour une
/// installation existante sans `key`, `keep` pose la valeur dans `cfg`, et
/// `settings.lua` est réécrit. `cfg` suit ce qui est écrit, pour qu'un appel
/// suivant ne l'efface pas. Vrai si la valeur a été écrite.
pub fn settle(
    config_path: &Path,
    state: &Path,
    mark: &str,
    cfg: &mut Config,
    key: &str,
    keep: impl FnOnce(&mut Config),
) -> Result<bool, String> {
    let mark = state.join(mark);
    if mark.exists() {
        return Ok(false);
    }
    let decided = keeps_behaviour(cfg.keys_settings.contains(key), existing_install(state));
    if decided {
        keep(cfg);
        cfg.keys_settings.insert(key.to_string());
        crate::settings::Settings::from_config(cfg)
            .save_versioned(config_path, crate::storage::revision())
            .map_err(|e| crate::tr!("settings.lua : {e}", e = e))?;
    }
    std::fs::create_dir_all(state).map_err(|e| format!("{} : {e}", state.display()))?;
    std::fs::write(&mark, "").map_err(|e| format!("{} : {e}", mark.display()))?;
    Ok(decided)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hd-defaut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn regle() {
        assert!(
            keeps_behaviour(false, true),
            "installation existante sans valeur"
        );
        assert!(!keeps_behaviour(false, false), "première installation");
        assert!(!keeps_behaviour(true, true), "choix explicite gardé");
        assert!(!keeps_behaviour(true, false));
    }

    #[test]
    fn installation_existante_par_l_etat() {
        let d = dir("etat");
        assert!(!existing_install(&d), "dossier d'état vide");
        assert!(!existing_install(&d.join("absent")));
        std::fs::write(d.join("bar-offered"), "clock\n").unwrap();
        assert!(existing_install(&d));
        let d2 = dir("etat2");
        std::fs::write(d2.join("first-start"), "").unwrap();
        assert!(existing_install(&d2));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    fn keep_system(c: &mut Config) {
        c.general.font_rendering = "system".into();
    }

    #[test]
    fn premiere_installation_garde_le_defaut() {
        // `hyprdesk init` a écrit le bureau de départ, le démon n'a jamais tourné
        let d = dir("neuf");
        let config = d.join("hyprdesk.lua");
        let state = d.join("state");
        let mut cfg = Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        let wrote = settle(
            &config,
            &state,
            "m",
            &mut cfg,
            "font_rendering",
            keep_system,
        );
        assert_eq!(wrote, Ok(false));
        assert!(!crate::config::lua::settings_path(&config).exists());
        assert!(cfg.general.font_rendering.is_empty());
        assert!(state.join("m").exists(), "tranché une fois");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn installation_existante_ecrite_une_fois() {
        let d = dir("ancien");
        let config = d.join("hyprdesk.lua");
        let state = d.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join("bar-offered"), "").unwrap();
        let mut cfg = Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        cfg.general.tour_seen = true;
        assert_eq!(
            settle(
                &config,
                &state,
                "m",
                &mut cfg,
                "font_rendering",
                keep_system
            ),
            Ok(true)
        );
        assert_eq!(cfg.general.font_rendering, "system");
        assert!(cfg.keys_settings.contains("font_rendering"));
        let written = std::fs::read_to_string(crate::config::lua::settings_path(&config)).unwrap();
        assert!(written.contains("font_rendering = \"system\""), "{written}");
        assert!(written.contains("tour_seen = true"), "{written}");
        // une fois seulement : un choix fait ensuite n'est plus touché
        cfg.general.font_rendering = String::new();
        cfg.keys_settings.remove("font_rendering");
        assert_eq!(
            settle(
                &config,
                &state,
                "m",
                &mut cfg,
                "font_rendering",
                keep_system
            ),
            Ok(false)
        );
        assert!(cfg.general.font_rendering.is_empty());
        // un second défaut écrit ensuite garde le premier (cfg suivi)
        let mut cfg = Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        cfg.general.tour_seen = true;
        settle(
            &config,
            &state,
            "a",
            &mut cfg,
            "font_rendering",
            keep_system,
        )
        .unwrap();
        settle(&config, &state, "b", &mut cfg, "app_scaling", |c| {
            c.general.app_scaling = "system".into()
        })
        .unwrap();
        let written = std::fs::read_to_string(crate::config::lua::settings_path(&config)).unwrap();
        assert!(written.contains("font_rendering = \"system\""), "{written}");
        assert!(written.contains("app_scaling = \"system\""), "{written}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn choix_explicite_conserve() {
        let d = dir("choix");
        let config = d.join("hyprdesk.lua");
        let state = d.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join("first-start"), "").unwrap();
        let mut cfg = Config::default();
        cfg.keys_settings.insert("font_rendering".into());
        cfg.general.font_rendering = "doux".into();
        assert_eq!(
            settle(
                &config,
                &state,
                "m",
                &mut cfg,
                "font_rendering",
                keep_system
            ),
            Ok(false)
        );
        assert_eq!(cfg.general.font_rendering, "doux");
        assert!(!crate::config::lua::settings_path(&config).exists());
        assert!(state.join("m").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
