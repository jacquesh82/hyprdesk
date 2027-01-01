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
    ("kapps/kperf/src/", "les cgroups de systemd"),
    (
        "crates/hyprdesk-index/src/",
        "sa part de processeur, sinon repli",
    ),
    (
        "kapps/kfiles/src/dbus.rs",
        "détache KFiles du service du bus, sinon lancement direct",
    ),
    (
        "kapps/kchat/src/operations.rs",
        "range les commandes que LYRA propose, n'en lance aucune",
    ),
    (
        "src/hyprcheck.rs",
        "reconnaît d'anciennes lignes de hyprland.lua, ne lance rien",
    ),
    (
        "src/logind.rs",
        "reconnaît les anciens réglages, ne lance rien",
    ),
];

/// Dans les scripts, l'init de la machine (services, gestionnaire de
/// connexion) ne se lit et ne se règle que dans `scripts/deps.sh`.
const MACHINE: &[&str] = &[
    "/run/systemd/system",
    "/run/openrc",
    "display-manager.service",
    "/etc/runlevels",
    "rc-service",
    "rc-update",
    "systemctl reboot",
    "systemctl enable",
    "systemctl disable",
    "systemctl daemon-reload",
];

/// Scripts qui peuvent en nommer, et pourquoi.
const SCRIPTS_PERMIS: &[(&str, &str)] = &[
    ("scripts/deps.sh", "le système hôte, côté scripts"),
    (
        "scripts/origine.sh",
        "les fichiers de service à garder et à remettre",
    ),
    (
        "scripts/verifier-connexion.sh",
        "de fausses machines, pour l'essai",
    ),
    (
        "packaging/hyprperf/install.sh",
        "seul dans son miroir, sans deps.sh",
    ),
];

fn sources(d: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_none_or(|n| n != "target") {
                sources(&p, extension, out);
            }
        } else if p.extension().is_some_and(|x| x == extension) {
            out.push(p);
        }
    }
}

#[test]
fn l_init_reste_a_sa_place() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut fichiers = Vec::new();
    sources(&racine.join("src"), "rs", &mut fichiers);
    sources(&racine.join("crates"), "rs", &mut fichiers);
    sources(&racine.join("kapps"), "rs", &mut fichiers);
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

#[test]
fn les_scripts_demandent_a_deps() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut fichiers = Vec::new();
    sources(&racine.join("scripts"), "sh", &mut fichiers);
    sources(&racine.join("packaging"), "sh", &mut fichiers);
    assert!(fichiers.len() > 20, "scripts introuvables");
    let mut fautes = Vec::new();
    for f in fichiers {
        let nom = f.strip_prefix(racine).unwrap().to_str().unwrap();
        if SCRIPTS_PERMIS.iter().any(|(p, _)| *p == nom) {
            continue;
        }
        let texte = std::fs::read_to_string(&f).unwrap();
        for (n, ligne) in texte.lines().enumerate() {
            if ligne.trim_start().starts_with('#') {
                continue;
            }
            if let Some(m) = MACHINE.iter().find(|m| ligne.contains(*m)) {
                fautes.push(format!("{nom}:{} {m}", n + 1));
            }
        }
    }
    assert!(
        fautes.is_empty(),
        "init de la machine nommé hors de scripts/deps.sh :\n{}",
        fautes.join("\n")
    );
}
