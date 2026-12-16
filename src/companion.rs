//! Binaires dédiés, installés à côté de `hyprdesk` : l'écran de
//! verrouillage, l'écran de connexion et l'agent polkit tournent chacun dans
//! un exécutable qui ne lie que leur code (ni démon, ni Lua, ni index).
//!
//! `hyprdesk lock`, `hyprdesk greeter` et `hyprdesk polkit-ui` restent des
//! commandes valides (raccourcis et configurations déjà posés) : elles passent
//! la main au binaire dédié s'il est là, sinon s'exécutent comme avant.

use std::path::{Path, PathBuf};

/// Écran de verrouillage (`hyprdesk lock`).
pub const LOCK: &str = "hyprdesk-lock";
/// Écran de connexion pour greetd (`hyprdesk greeter`).
pub const GREETER: &str = "hyprdesk-greeter";
/// Agent polkit de la session (`hyprdesk polkit-ui`, `polkit-agent`).
pub const POLKIT: &str = "hyprdesk-polkit";
/// Backend de portail de la session (`hyprdesk-portal`, MLG-384) : activé
/// par D-Bus ou supervisé par systemd, jamais par le démon.
pub const PORTAL: &str = "hyprdesk-portal";
/// Démon d'index de fichiers (recherche `:f`, MLG-465) : lancé par
/// hyprdesk au démarrage ou au premier `:f` ; `hyprdesk index daemon` lui
/// passe la main.
pub const INDEX: &str = hyprdesk_index::BINAIRE;
/// Économiseur d'écran HyprScene (`crates/hyprdesk-screensaver`, MLG-489) :
/// lancé par hypridle avant le verrouillage, et par Réglages pour l'aperçu.
pub const SCREENSAVER: &str = "hyprdesk-screensaver";
/// Moniteur système HyprPerf (`crates/hyprdesk-perfmon`) : ouvert par le
/// widget « system » (bureau, barre) et le volet des tâches du Panorama.
pub const PERFMON: &str = hyprdesk_perfmon::BINAIRE;
/// Le contrôle « une vidéo joue-t-elle ? » de la veille
/// (`hyprdesk-idle-video` : repli sur `hyprdesk idle video-playing`,
/// `crate::idle_video`).
pub const IDLE_VIDEO: &str = "hyprdesk-idle-video";

/// HyprStore (`crates/hyprdesk-store`) : le centre logiciel, ouvert par
/// les Réglages sur un paquet facultatif qui manque.
pub const STORE: &str = "hyprdesk-store";

/// HyprTerm (`crates/hyprdesk-term`) : le terminal, réglé par Réglages →
/// Terminal et par LYRA avec `hyprdesk-term config`.
pub const TERM: &str = "hyprdesk-term";

/// Commande shell lançant l'application dédiée `name` avec `args`, si elle
/// est installée (à côté de hyprdesk ou dans le PATH).
fn app_command(name: &str, args: &[&str]) -> Option<String> {
    let bin = path(name)
        .map(|p| p.display().to_string())
        .or_else(|| crate::launch::executable(name).then(|| name.to_string()))?;
    let mut cmd = crate::launch::sh_quote(&bin);
    for a in args {
        cmd.push(' ');
        cmd.push_str(&crate::launch::sh_quote(a));
    }
    Some(cmd)
}

/// Commande shell ouvrant HyprPerf avec `args` (`--tab processus --sort
/// ram`), s'il est installé (à côté de hyprdesk ou dans le PATH).
pub fn perfmon_command(args: &[&str]) -> Option<String> {
    app_command(PERFMON, args)
}

/// Commande shell ouvrant HyprStore avec `args` (`--search wayvnc`), s'il
/// est installé. HyprStore n'installe rien sans un clic de l'utilisateur.
pub fn store_command(args: &[&str]) -> Option<String> {
    app_command(STORE, args)
}

/// Commande shell ouvrant HyprTerm avec `args` (`--preferences`), s'il est
/// installé.
pub fn term_command(args: &[&str]) -> Option<String> {
    app_command(TERM, args)
}

/// HyprPerf installé (vérifié une fois : sert au rendu du Panorama).
pub fn perfmon_installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| perfmon_command(&[]).is_some())
}

/// Le binaire dédié `name` posé à côté de `exe`, s'il est exécutable.
pub fn beside(exe: &Path, name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let p = exe.with_file_name(name);
    let m = std::fs::metadata(&p).ok()?;
    (m.is_file() && m.permissions().mode() & 0o111 != 0).then_some(p)
}

/// Le binaire dédié `name` à côté de l'exécutable courant.
pub fn path(name: &str) -> Option<PathBuf> {
    beside(&std::env::current_exe().ok()?, name)
}

/// Commande shell lançant `name` (binaire dédié), sinon `hyprdesk <fallback>`
/// avec l'exécutable courant : pour hypridle, Hyprland, le démon.
pub fn command(name: &str, fallback: &str) -> String {
    match path(name) {
        Some(p) => crate::launch::sh_quote(&p.display().to_string()),
        None => {
            let exe = std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "hyprdesk".into());
            format!("{} {fallback}", crate::launch::sh_quote(&exe))
        }
    }
}

/// Remplace le processus par le binaire dédié `name` avec `args`. Ne revient
/// que s'il est absent ou que l'`exec` échoue : l'appelant fait alors le
/// travail lui-même.
pub fn exec(name: &str, args: &[String]) {
    use std::os::unix::process::CommandExt;
    let Some(p) = path(name) else {
        return;
    };
    let e = std::process::Command::new(&p).args(args).exec();
    eprintln!(
        "{}",
        crate::tr!(
            "hyprdesk : {p} impossible à lancer ({e}), repli sur le binaire principal",
            p = p.display(),
            e = e
        )
    );
}

/// Début commun des binaires dédiés : `--config <fichier>` retiré des
/// arguments, `--version` traité ; langue et moteur de rendu préparés comme
/// le fait `hyprdesk`. `Err` : code de sortie à rendre aussitôt.
pub fn start(name: &str, args: &mut Vec<String>) -> Result<PathBuf, std::process::ExitCode> {
    let mut config = crate::config::default_path();
    if let Some(i) = args.iter().position(|a| a == "--config" || a == "-c") {
        let Some(p) = args.get(i + 1).cloned() else {
            eprintln!("{}", crate::tr!("--config attend un fichier"));
            return Err(std::process::ExitCode::from(2));
        };
        config = PathBuf::from(p);
        args.drain(i..=i + 1);
    }
    if args.first().is_some_and(|a| a == "--version" || a == "-V") {
        println!("{name} {}", env!("CARGO_PKG_VERSION"));
        return Err(std::process::ExitCode::SUCCESS);
    }
    crate::i18n::init_cli(&config);
    crate::history::init(&config);
    crate::render::init(&config, false);
    Ok(config)
}

/// Arguments à passer au binaire dédié : `--config` seulement s'il a été
/// donné à `hyprdesk`, puis `rest`.
pub fn forward(config: &Path, rest: &[&str]) -> Vec<String> {
    let mut v = Vec::new();
    if config != crate::config::default_path() {
        v.push("--config".to_string());
        v.push(config.display().to_string());
    }
    v.extend(rest.iter().map(|s| s.to_string()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binaire_voisin() {
        let d = std::env::temp_dir().join(format!("hyprdesk-companion-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("hyprdesk");
        assert_eq!(beside(&exe, LOCK), None, "absent");
        let lock = d.join(LOCK);
        std::fs::write(&lock, "#!/bin/sh\n").unwrap();
        assert_eq!(beside(&exe, LOCK), None, "pas exécutable");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(beside(&exe, LOCK), Some(lock));
        std::fs::remove_dir_all(&d).unwrap();
    }
    // --- Tous les binaires du dépôt (MLG-442) ---------------------------------

    /// Un tableau bash d'une ligne (`NOM=(a b c)`) de scripts/deps.sh.
    fn tableau_bash(texte: &str, nom: &str) -> Vec<String> {
        let ligne = texte
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{nom}=(")))
            .unwrap_or_else(|| panic!("scripts/deps.sh : {nom} introuvable"));
        let fin = ligne.find(')').expect("tableau non fermé");
        ligne[..fin]
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// Les binaires que construit le workspace : les `[[bin]]` du Cargo.toml
    /// racine, et ceux des crates membres (`[[bin]]`, ou `src/main.rs` : le
    /// nom du paquet).
    fn binaires_du_workspace() -> std::collections::BTreeSet<String> {
        let racine = Path::new(env!("CARGO_MANIFEST_DIR"));
        let noms_de_bin = |toml: &str| -> Vec<String> {
            let mut v = Vec::new();
            let mut dans_bin = false;
            for l in toml.lines() {
                let l = l.trim();
                if l.starts_with('[') {
                    dans_bin = l == "[[bin]]";
                } else if dans_bin && let Some(n) = l.strip_prefix("name = ") {
                    v.push(n.trim_matches('"').to_string());
                }
            }
            v
        };
        let toml = std::fs::read_to_string(racine.join("Cargo.toml")).unwrap();
        let mut bins: std::collections::BTreeSet<String> = noms_de_bin(&toml).into_iter().collect();
        let membres = &toml[toml.find("members = [").expect("workspace.members")..];
        let membres = &membres[..membres.find(']').unwrap()];
        for m in membres.split('"').skip(1).step_by(2) {
            let d = racine.join(m);
            let t = std::fs::read_to_string(d.join("Cargo.toml")).unwrap();
            bins.extend(noms_de_bin(&t));
            if d.join("src/main.rs").exists() {
                let nom = t
                    .lines()
                    .find_map(|l| l.strip_prefix("name = "))
                    .expect("nom du paquet")
                    .trim_matches('"');
                bins.insert(nom.to_string());
            }
        }
        bins
    }

    #[test]
    fn tous_les_binaires_du_workspace_sont_posés() {
        let deps = include_str!("../scripts/deps.sh");
        let binaires = tableau_bash(deps, "HYPRDESK_BINARIES");
        let compagnons = tableau_bash(deps, "HYPRDESK_COMPANIONS");
        let liens = tableau_bash(deps, "HYPRDESK_BIN_LINKS");
        let root = tableau_bash(deps, "HYPRDESK_ROOT_BINARIES");
        let mut workspace = binaires_du_workspace();
        // Binaires root seulement (MLG-507) : jamais posés pour
        // l'utilisateur, mais dans chaque paquet et posés en root par
        // install.sh, avec leur politique polkit.
        assert_eq!(root, ["hyprdesk-helper"]);
        for r in &root {
            assert!(workspace.remove(r), "{r} absent du workspace");
            for (quoi, texte) in [
                ("PKGBUILD", include_str!("../packaging/arch/PKGBUILD")),
                ("scripts/package.sh", include_str!("../scripts/package.sh")),
                ("scripts/install.sh", include_str!("../scripts/install.sh")),
            ] {
                assert!(
                    texte.contains(&format!("/{r}")) && texte.contains(" policy --path "),
                    "{quoi} : {r} et sa politique polkit"
                );
            }
            assert!(
                include_str!("../packaging/nfpm.yaml.in")
                    .contains(&format!("    dst: /usr/bin/{r}\n")),
                "nfpm : /usr/bin/{r} absent"
            );
        }
        assert!(include_str!("../scripts/install.sh").contains(&format!(
            "{}/{}",
            hyprdesk_helper::policy::ACTIONS_DIR,
            hyprdesk_helper::policy::file_name(hyprdesk_helper::trust::LOCAL)
        )));
        assert!(include_str!("../packaging/nfpm.yaml.in").contains(&format!(
            "dst: {}/{}",
            hyprdesk_helper::policy::ACTIONS_DIR,
            hyprdesk_helper::policy::file_name(hyprdesk_helper::trust::PACKAGED)
        )));
        // HyprNote et HyprCalc (MLG-679, MLG-683) : au choix à l'installation,
        // dans leur paquet hyprdesk-apps, jamais dans celui de hyprdesk.
        let apps = tableau_bash(deps, "HYPRDESK_APPS");
        let liens_apps = tableau_bash(deps, "HYPRDESK_APP_LINKS");
        assert_eq!(apps, ["hyprdesk-note", "hyprdesk-calc"]);
        assert_eq!(
            liens_apps,
            ["hyprnote:hyprdesk-note", "hyprcalc:hyprdesk-calc"]
        );
        let nfpm_apps = include_str!("../packaging/nfpm-apps.yaml.in");
        for l in &liens_apps {
            let (lien, seul) = l.split_once(':').unwrap();
            assert!(workspace.remove(seul), "{seul} absent du workspace");
            for f in [
                format!("packaging/{lien}/install.sh"),
                format!("packaging/miroirs/{lien}.liste"),
            ] {
                let chemin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(&f);
                let texte = std::fs::read_to_string(&chemin).expect(&f);
                assert!(texte.contains(seul), "{f} : {seul}");
            }
            for n in [lien, seul] {
                let dst = format!("    dst: /usr/bin/{n}\n");
                assert!(nfpm_apps.contains(&dst), "nfpm-apps : {n}");
                assert!(!include_str!("../packaging/nfpm.yaml.in").contains(&dst));
            }
            for (quoi, texte) in [
                ("scripts/package.sh", include_str!("../scripts/package.sh")),
                ("scripts/install.sh", include_str!("../scripts/install.sh")),
            ] {
                assert!(texte.contains(&format!("-p {seul}")), "{quoi} : {seul}");
            }
        }
        assert!(workspace.contains("hyprdesk-scout"), "{workspace:?}");
        assert_eq!(
            binaires
                .iter()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>(),
            workspace,
            "HYPRDESK_BINARIES (scripts/deps.sh) et les binaires du workspace"
        );
        assert_eq!(binaires.len(), workspace.len(), "binaire en double");
        // hyprdesk en dernier : il ne lance les autres que s'ils sont là.
        assert_eq!(binaires.last().map(String::as_str), Some("hyprdesk"));
        // Les dédiés : tous sauf hyprdesk, HyprFiles, HyprTerm, HyprPerf et
        // HyprStore (posés par leur script).
        let attendus: Vec<String> = binaires
            .iter()
            .filter(|b| {
                ![
                    "hyprdesk",
                    "hyprdesk-scout",
                    "hyprdesk-term",
                    PERFMON,
                    "hyprdesk-store",
                ]
                .contains(&b.as_str())
            })
            .cloned()
            .collect();
        assert_eq!(compagnons, attendus, "HYPRDESK_COMPANIONS");
        for c in [LOCK, GREETER, POLKIT, PORTAL, INDEX] {
            assert!(
                compagnons.iter().any(|b| b == c),
                "{c} absent des compagnons"
            );
        }
        assert_eq!(
            liens,
            [
                "hyprfiles:hyprdesk-scout",
                "hyprterm:hyprdesk-term",
                "hyprperf:hyprdesk-perfmon",
                "hyprstore:hyprdesk-store"
            ]
        );
        let hyprfiles = include_str!("../packaging/hyprfiles/install.sh");
        assert!(hyprfiles.contains(r#"ln -snf -- hyprdesk-scout "$bin_dir/hyprfiles""#));
        let hyprterm = include_str!("../packaging/hyprterm/install.sh");
        assert!(hyprterm.contains(r#"ln -snf -- hyprdesk-term "$bin_dir/hyprterm""#));
        let hyprperf = include_str!("../packaging/hyprperf/install.sh");
        assert!(hyprperf.contains(r#"ln -snf -- hyprdesk-perfmon "$bin_dir/hyprperf""#));
        let hyprstore = include_str!("../packaging/hyprstore/install.sh");
        assert!(hyprstore.contains(r#"ln -snf -- hyprdesk-store "$bin_dir/hyprstore""#));

        // Les paquets posent les mêmes : PKGBUILD et scripts/package.sh par
        // leur boucle des dédiés et le script de HyprFiles, nfpm par ses
        // entrées dans /usr/bin.
        let boucle = format!("for b in {}; do", compagnons.join(" "));
        for (quoi, texte) in [
            ("PKGBUILD", include_str!("../packaging/arch/PKGBUILD")),
            ("scripts/package.sh", include_str!("../scripts/package.sh")),
        ] {
            assert!(texte.contains(&boucle), "{quoi} : « {boucle} » attendu");
            assert!(
                texte.contains("bash packaging/hyprfiles/install.sh --prefix"),
                "{quoi} : HyprFiles"
            );
            assert!(
                texte.contains("bash packaging/hyprterm/install.sh --prefix"),
                "{quoi} : HyprTerm"
            );
            assert!(
                texte.contains("bash packaging/hyprperf/install.sh --prefix"),
                "{quoi} : HyprPerf"
            );
            assert!(
                texte.contains("bash packaging/hyprstore/install.sh --prefix"),
                "{quoi} : HyprStore"
            );
        }
        let nfpm = include_str!("../packaging/nfpm.yaml.in");
        for b in binaires.iter().map(String::as_str).chain([
            "hyprfiles",
            "hyprterm",
            "hyprperf",
            "hyprstore",
        ]) {
            assert!(
                nfpm.contains(&format!("    dst: /usr/bin/{b}\n")),
                "nfpm : /usr/bin/{b} absent"
            );
        }
    }
}
