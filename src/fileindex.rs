//! L'index de fichiers : la crate `hyprdesk-index` (MLG-465, MLG-466,
//! publiée seule sur github.com/jacquesh82/hyprindex), reprise ici sous
//! `crate::fileindex`, et ce qui la relie à hyprdesk : les réglages `index.*`
//! de la configuration et la politique du poste.

pub use hyprdesk_index::*;

/// Réglages `index.*` résolus de la configuration (racines vides : défauts
/// du démon) — les mêmes pour le lanceur et le démarrage avec hyprdesk.
pub fn depuis_general(g: &crate::config::General) -> IndexConfig {
    installer_hote();
    let mut c = IndexConfig::default();
    if !g.index_paths.is_empty() {
        c.roots = g.index_paths.iter().map(|p| expand_root(p)).collect();
        c.racines_choisies = true;
    }
    c.extra_excludes = g.index_exclude.clone();
    c.exclude_regex = g.index_exclude_regex.clone();
    c.exclude_ext = g.index_exclude_ext.clone();
    c.exclude_cat = g.index_exclude_cat.clone();
    c.max_size = g.index_max_size;
    c.interval = g.index_interval;
    c.max_watches = g.index_max_watches;
    c.ressources = g.index_resources;
    c.stockage = g.index_storage;
    c
}

/// Confie à la crate la politique du poste (`index_removable = false` : le
/// home seul dans les racines par défaut). Appelé au démarrage de hyprdesk
/// et avant chaque résolution des réglages ; sans effet la seconde fois.
pub fn installer_hote() {
    hyprdesk_index::hote::installer(hyprdesk_index::hote::Hote {
        amovibles: || crate::policy::get().removable_allowed(),
    });
}

/// Arguments de `hyprdesk index daemon` pour le binaire dédié : sans
/// `--paths`, les racines par défaut selon la politique du poste, qu'un
/// `hyprdesk-index` lancé seul ne connaît pas.
pub fn args_du_demon(args: &[String]) -> Vec<String> {
    installer_hote();
    let mut v = args.to_vec();
    if !args.iter().any(|a| a == "--paths") {
        let racines: Vec<String> = default_roots()
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        if !racines.is_empty() {
            v.push("--paths".into());
            v.push(racines.join(","));
        }
    }
    v
}

/// Réglages du démon passés en ligne de commande (`--paths`, `--exclude`,
/// `--interval`…), lus par `hyprdesk index daemon` comme par
/// `hyprdesk-portal index daemon` (MLG-462 : le dialogue du portail lance
/// l'index lui-même, sans hyprdesk) : ceux de la crate.
pub fn config_du_demon(args: &[String]) -> IndexConfig {
    installer_hote();
    IndexConfig::depuis_args(args)
}

/// Le processus dont le démon d'index suit la vie (`--owner <pid>`).
pub fn proprietaire_du_demon(args: &[String]) -> Option<u32> {
    proprietaire_args(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligne_du_demon_lue() {
        // MLG-462 : la ligne que le portail passe à son démon d'index, lue
        // par la crate comme par l'ancien module.
        use std::path::PathBuf;
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let args = a(&[
            "--paths",
            "/a, /b,",
            "--exclude",
            "node_modules,.git",
            "--exclude-ext",
            ".ISO,tmp",
            "--exclude-cat",
            "Vidéo",
            "--max-size",
            "42",
            "--interval",
            "7",
            "--max-watches",
            "9",
            "--owner",
            "1234",
        ]);
        let c = config_du_demon(&args);
        assert_eq!(c.roots, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        assert_eq!(c.extra_excludes, vec!["node_modules", ".git"]);
        assert_eq!(c.exclude_ext, vec!["iso", "tmp"]);
        assert_eq!(c.exclude_cat, vec!["vidéo"]);
        assert_eq!((c.max_size, c.interval, c.max_watches), (42, 7, 9));
        assert_eq!(proprietaire_du_demon(&args), Some(1234));
        let d = config_du_demon(&a(&["--max-size", "beaucoup", "--paths", ""]));
        assert_eq!(d.max_size, IndexConfig::default().max_size);
        assert_eq!(proprietaire_du_demon(&a(&["--owner"])), None);
        assert_eq!(proprietaire_du_demon(&a(&["--owner", "x"])), None);
    }

    #[test]
    fn le_demon_recoit_les_racines_par_defaut() {
        let v = args_du_demon(&["--resources".into(), "minimal".into()]);
        assert_eq!(v[..2], ["--resources", "minimal"]);
        if let Some(i) = v.iter().position(|a| a == "--paths") {
            let home = std::env::var("HOME").unwrap_or_default();
            assert!(v[i + 1].split(',').any(|r| r == home), "{v:?}");
        }
        // racines données : gardées telles quelles
        let a: Vec<String> = ["--paths", "/a"].map(String::from).to_vec();
        assert_eq!(args_du_demon(&a), a);
    }

    #[test]
    fn reglages_de_la_configuration() {
        let g = crate::config::General {
            index_paths: vec!["/srv/a".into()],
            index_resources: Ressources::Minimal,
            index_storage: crate::fileindex::Stockage::Disque,
            index_max_watches: 7,
            ..Default::default()
        };
        let c = depuis_general(&g);
        assert_eq!(c.roots, [std::path::PathBuf::from("/srv/a")]);
        assert!(c.racines_choisies);
        assert_eq!(c.ressources, Ressources::Minimal);
        assert_eq!(c.stockage, crate::fileindex::Stockage::Disque);
        assert_eq!(c.max_watches, 7);
    }
}
