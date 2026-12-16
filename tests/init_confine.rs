//! hyprdesk ne connaît aucun système d'init (MLG-624 à 629) : ses commandes ne
//! se lancent que depuis `hyprdesk-hote`, et depuis les rares endroits où la
//! fonction elle-même est celle de systemd.

use std::path::{Path, PathBuf};

const COMMANDES: &[&str] = &[
    "systemctl",
    "busctl",
    "systemd-run",
    "systemd-inhibit",
    "timedatectl",
    "rc-service",
    "rc-update",
];

/// Fichiers qui peuvent les nommer, et pourquoi.
const PERMIS: &[(&str, &str)] = &[
    ("crates/hyprdesk-hote/src/", "le système hôte"),
    ("crates/hyprdesk-perfmon/src/", "les cgroups de systemd"),
    (
        "crates/hyprdesk-index/src/",
        "sa part de processeur, sinon repli",
    ),
    (
        "crates/hyprdesk-helper/src/greeter.rs",
        "écran de connexion",
    ),
    ("src/greeter_setup.rs", "écran de connexion"),
    ("crates/hyprdesk-helper/src/gpu.rs", "pilote au démarrage"),
    (
        "src/hyprcheck.rs",
        "reconnaît d'anciennes lignes de hyprland.lua, ne lance rien",
    ),
    (
        "src/logind.rs",
        "reconnaît les anciens réglages, ne lance rien",
    ),
];

fn sources(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_none_or(|n| n != "target") {
                sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn l_init_reste_a_sa_place() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut fichiers = Vec::new();
    sources(&racine.join("src"), &mut fichiers);
    sources(&racine.join("crates"), &mut fichiers);
    assert!(fichiers.len() > 100, "sources introuvables");
    let mut fautes = Vec::new();
    for f in fichiers {
        let nom = f.strip_prefix(racine).unwrap().to_str().unwrap();
        if PERMIS.iter().any(|(p, _)| nom.starts_with(p)) {
            continue;
        }
        let texte = std::fs::read_to_string(&f).unwrap();
        // Les tests d'un fichier citent les commandes attendues.
        let code = texte.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
        for (n, ligne) in code.lines().enumerate() {
            if ligne.trim_start().starts_with("//") {
                continue;
            }
            // La commande lancée : seule, ou en tête d'une ligne de shell.
            if let Some(c) = COMMANDES
                .iter()
                .find(|c| ligne.contains(&format!("\"{c}\"")) || ligne.contains(&format!("\"{c} ")))
            {
                fautes.push(format!("{nom}:{} {c}", n + 1));
            }
        }
    }
    assert!(
        fautes.is_empty(),
        "commandes d'un système d'init hors de crates/hyprdesk-hote :\n{}",
        fautes.join("\n")
    );
}
