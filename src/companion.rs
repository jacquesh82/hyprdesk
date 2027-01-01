//! Binaires dédiés, installés à côté de `hyprdesk` : l'écran de
//! verrouillage, l'écran de connexion et l'agent polkit tournent chacun dans
//! un exécutable qui ne lie que leur code (ni démon, ni Lua, ni index).
//!
//! `hyprdesk lock`, `hyprdesk greeter` et `hyprdesk polkit-ui` restent des
//! commandes valides (raccourcis et configurations déjà posés) : elles passent
//! la main au binaire dédié s'il est là, sinon s'exécutent comme avant.

use std::path::{Path, PathBuf};

use hyprdesk_compositeur::bureau;

/// Écran de verrouillage (`hyprdesk lock`).
pub const LOCK: &str = "hyprdesk-lock";
/// KGreeter, l'écran de connexion pour greetd (`kapps/kgreeter`, `hyprdesk
/// greeter`).
pub const GREETER: &str = bureau::KGREETER;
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
/// Moniteur système HyprPerf (`kapps/kperf`) : ouvert par le
/// widget « system » (bureau, barre) et le volet des tâches du Panorama.
pub const PERFMON: &str = hyprdesk_perfmon::BINAIRE;
/// Le contrôle « une vidéo joue-t-elle ? » de la veille
/// (`hyprdesk-idle-video` : repli sur `hyprdesk idle video-playing`,
/// `crate::idle_video`).
pub const IDLE_VIDEO: &str = "hyprdesk-idle-video";

/// HyprStore (`kapps/kstore`) : le centre logiciel, ouvert par
/// les Réglages sur un paquet facultatif qui manque.
pub const STORE: &str = "kinesis-store";

/// HyprTerm (`kapps/kterm`) : le terminal, réglé par Réglages →
/// Terminal et par LYRA avec `kinesis-term config`.
pub const TERM: &str = "kinesis-term";

/// Le nom d'une application autonome jusqu'à la 0.5.2 (`hyprdesk-term` pour
/// `kinesis-term`, MLG-822 ; `hyprdesk-greeter` pour `kgreeter`, MLG-871).
/// Chacune a son paquet : la sienne peut être plus ancienne que hyprdesk.
fn ancien(name: &str) -> Option<String> {
    if name == GREETER {
        return Some(bureau::KGREETER_AVANT.into());
    }
    name.strip_prefix("kinesis-")
        .map(|n| format!("hyprdesk-{n}"))
}

/// Le nom sous lequel l'application `name` est dans le PATH : le sien, sinon
/// celui d'avant.
pub fn dans_le_path(name: &str) -> Option<String> {
    std::iter::once(name.to_string())
        .chain(ancien(name))
        .find(|n| crate::launch::executable(n))
}

/// Commande shell lançant l'application dédiée `name` avec `args`, si elle
/// est installée (à côté de hyprdesk ou dans le PATH).
fn app_command(name: &str, args: &[&str]) -> Option<String> {
    let bin = path(name)
        .map(|p| p.display().to_string())
        .or_else(|| dans_le_path(name))?;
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

/// Le binaire dédié `name` à côté de l'exécutable courant, sous son nom ou
/// celui d'avant.
pub fn path(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    beside(&exe, name).or_else(|| beside(&exe, &ancien(name)?))
}

/// Le programme du bureau : celui qui tourne si c'est lui, sinon celui posé à
/// côté. Dans /usr/bin, `kinesis_desktop` est l'autre paquet.
pub fn programme_du_bureau() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(bureau::est_le_bureau)
    {
        return Some(exe);
    }
    let (un, deux) = if bureau::paquet_kinesis() {
        (bureau::PROGRAMME, bureau::PROGRAMME_HYPRLAND)
    } else {
        (bureau::PROGRAMME_HYPRLAND, bureau::PROGRAMME)
    };
    beside(&exe, un).or_else(|| beside(&exe, deux))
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
            let declares = noms_de_bin(&t);
            // Sans [[bin]], src/main.rs porte le nom du paquet.
            let implicite = declares.is_empty() && d.join("src/main.rs").exists();
            bins.extend(declares);
            if implicite {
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

    /// HyprNote, éditeur par défaut des fichiers texte (MLG-706) : les types
    /// que l'installation lui donne sont ceux que déclare son .desktop.
    #[test]
    fn types_de_hyprnote_déclarés_par_son_desktop() {
        let types = tableau_bash(include_str!("../scripts/deps.sh"), "HYPRNOTE_TYPES");
        let desktop = include_str!("../packaging/hyprnote/io.github.jacquesh82.HyprNote.desktop");
        let declares: Vec<&str> = desktop
            .lines()
            .find_map(|l| l.strip_prefix("MimeType="))
            .expect("MimeType du .desktop de KNotes")
            .split(';')
            .filter(|t| !t.is_empty())
            .collect();
        assert_eq!(types, declares);
        assert!(types.iter().any(|t| t == "text/plain"));
    }

    #[test]
    fn tous_les_binaires_du_workspace_sont_posés() {
        let deps = include_str!("../scripts/deps.sh");
        let binaires = tableau_bash(deps, "HYPRDESK_BINARIES");
        let compagnons = tableau_bash(deps, "HYPRDESK_COMPANIONS");
        let root = tableau_bash(deps, "HYPRDESK_ROOT_BINARIES");
        let mut workspace = binaires_du_workspace();
        // Construit sous son nom de Kinesis, posé sous celui de Hyprland.
        assert!(deps.contains("echo \"$1/kinesis_desktop\""));
        assert!(workspace.remove(bureau::PROGRAMME));
        workspace.insert(bureau::PROGRAMME_HYPRLAND.into());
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
        // Applications autonomes (MLG-700) : au choix à l'installation, chacune
        // son paquet, jamais dans celui de hyprdesk.
        let nfpm = include_str!("../packaging/nfpm.yaml.in");
        let pkgbuild = include_str!("../packaging/arch/PKGBUILD");
        let (pkg_bureau, reste) = pkgbuild
            .split_once("\npackage_hyprfiles() {")
            .expect("PKGBUILD : applications après le bureau");
        let reste = format!("\npackage_hyprfiles() {{{reste}");
        let applis = applications();
        assert_eq!(applis.len(), 7);
        for (nom, seul, crate_) in &applis {
            assert!(workspace.remove(*seul), "{seul} absent du workspace");
            assert_eq!(
                Some(crate_.to_string()),
                ancien(seul),
                "{nom} : nom d'avant"
            );
            // Rangée dans KApps, sous son nom affiché (kapps/kfiles…).
            let kapps = Path::new(env!("CARGO_MANIFEST_DIR")).join("kapps");
            assert!(
                std::fs::read_dir(&kapps).unwrap().flatten().any(|d| {
                    std::fs::read_to_string(d.path().join("Cargo.toml"))
                        .is_ok_and(|t| t.contains(&format!("\nname = \"{crate_}\"\n")))
                }),
                "{crate_} absent de kapps/"
            );
            let lire = |f: String| {
                std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(&f))
                    .unwrap_or_else(|e| panic!("{f} : {e}"))
            };
            assert!(
                lire(format!("packaging/{nom}/install.sh"))
                    .contains(&format!(r#"ln -snf -- {seul} "$bin_dir/{nom}""#)),
                "packaging/{nom}/install.sh : lien {nom}"
            );
            assert!(
                lire(format!("packaging/{nom}/install.sh"))
                    .contains(&format!(r#"ln -snf -- {seul} "$bin_dir/{crate_}""#)),
                "packaging/{nom}/install.sh : lien du nom d'avant, {crate_}"
            );
            for n in [seul, crate_] {
                assert!(
                    lire(format!("packaging/{nom}/uninstall.sh"))
                        .contains(&format!(r#""$bin_dir/{n}""#)),
                    "packaging/{nom}/uninstall.sh : {n}"
                );
            }
            for n in [nom, seul, crate_] {
                assert!(
                    !nfpm.contains(&format!("/usr/bin/{n}\n")),
                    "paquet hyprdesk : {n} a son propre paquet"
                );
            }
            assert!(
                !pkg_bureau.contains(&format!("packaging/{nom}/install.sh")),
                "PKGBUILD : {nom} dans le paquet hyprdesk"
            );
            let corps = reste
                .split_once(&format!("\npackage_{nom}() {{"))
                .unwrap_or_else(|| panic!("PKGBUILD : package_{nom} absent"))
                .1;
            let corps = &corps[..corps.find("\n}").unwrap()];
            assert!(
                corps.contains(&format!(
                    "bash packaging/{nom}/install.sh --prefix \"$pkgdir/usr\" --binary target/release/{seul}"
                )),
                "PKGBUILD : package_{nom}"
            );
            // Proposée sur une page de l'assistant.
            assert!(
                crate::ui::install_wizard::PAGES
                    .iter()
                    .any(|p| p.ids.contains(nom)),
                "assistant : {nom} sur aucune page"
            );
        }
        // Le même seuil partout : la première version de hyprdesk sans elles.
        let seuil = include_str!("../scripts/package.sh")
            .lines()
            .find_map(|l| l.strip_prefix("SEPARATION="))
            .expect("scripts/package.sh : SEPARATION");
        assert!(
            include_str!("../scripts/update.sh")
                .contains(&format!("hyprdesk_version_ge \"$INSTALLED_V\" {seuil};")),
            "scripts/update.sh : seuil {seuil}"
        );
        assert!(
            include_str!("../packaging/arch/hyprdesk.install")
                .contains(&format!("vercmp \"$2\" {seuil})")),
            "packaging/arch/hyprdesk.install : seuil {seuil}"
        );
        for (quoi, texte, n) in [
            ("packaging/arch", reste.as_str(), 4),
            (
                "packaging/hyprfiles",
                include_str!("../packaging/hyprfiles/PKGBUILD"),
                1,
            ),
            (
                "packaging/hyprterm",
                include_str!("../packaging/hyprterm/PKGBUILD"),
                1,
            ),
        ] {
            assert_eq!(
                texte.matches(&format!("'hyprdesk<{seuil}'")).count(),
                n,
                "{quoi} : conflit avec hyprdesk<{seuil}"
            );
        }

        assert_eq!(
            binaires
                .iter()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>(),
            workspace,
            "HYPRDESK_BINARIES (scripts/deps.sh), packaging/applications.tsv et les binaires du workspace"
        );
        assert_eq!(binaires.len(), workspace.len(), "binaire en double");
        // hyprdesk en dernier : il ne lance les autres que s'ils sont là.
        assert_eq!(binaires.last().map(String::as_str), Some("hyprdesk"));
        // Les dédiés : tous sauf hyprdesk.
        assert_eq!(
            compagnons,
            binaires[..binaires.len() - 1],
            "HYPRDESK_COMPANIONS"
        );
        for c in [LOCK, GREETER, POLKIT, PORTAL, INDEX] {
            assert!(
                compagnons.iter().any(|b| b == c),
                "{c} absent des compagnons"
            );
        }

        // Les paquets posent les mêmes : PKGBUILD et scripts/package.sh par
        // leur boucle des dédiés, nfpm par ses entrées dans /usr/bin.
        let boucle = format!("for b in {}; do", compagnons.join(" "));
        for (quoi, texte) in [
            ("PKGBUILD", pkg_bureau),
            ("scripts/package.sh", include_str!("../scripts/package.sh")),
        ] {
            assert!(texte.contains(&boucle), "{quoi} : « {boucle} » attendu");
        }
        // kinesis_desktop pose les mêmes, dans son dossier.
        let kinesis = include_str!("../packaging/kinesis_desktop/install.sh")
            .replace("\\\n", " ")
            .split_once("for b in kinesis_desktop ")
            .and_then(|(_, r)| r.split_once("; do"))
            .map(|(l, _)| l.split_whitespace().map(String::from).collect::<Vec<_>>())
            .expect("packaging/kinesis_desktop/install.sh : liste des programmes");
        for c in compagnons.iter().chain([&"hyprdesk-helper".to_string()]) {
            assert!(kinesis.contains(c), "kinesis_desktop : {c} absent");
        }
        // Les noms jusqu'à la 0.5.2 restent des liens.
        let pose = include_str!("../packaging/kinesis_desktop/install.sh");
        assert!(pose.contains("ln -s \"$nom\" \"$lib/hyprdesk\"\n"));
        assert!(pose.contains("ln -s kgreeter \"$lib/hyprdesk-greeter\"\n"));
        assert!(nfpm.contains("  - src: kgreeter\n    dst: /usr/bin/hyprdesk-greeter\n"));
        assert!(pkg_bureau.contains("ln -s kgreeter \"$pkgdir/usr/bin/hyprdesk-greeter\""));
        for b in &binaires {
            assert!(
                nfpm.contains(&format!("    dst: /usr/bin/{b}\n")),
                "nfpm : /usr/bin/{b} absent"
            );
        }
    }

    /// Une application posée sous son nom d'avant est encore trouvée.
    #[test]
    fn application_plus_ancienne_que_le_bureau() {
        assert_eq!(ancien(TERM).as_deref(), Some("hyprdesk-term"));
        assert_eq!(ancien(PORTAL), None);
        assert_eq!(ancien("hyprterm"), None);
    }

    /// Les applications autonomes (`packaging/applications.tsv`) : nom du
    /// paquet et de la commande, binaire, crate.
    fn applications() -> Vec<(&'static str, &'static str, &'static str)> {
        include_str!("../packaging/applications.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                assert_eq!(c.len(), 6, "ligne de 6 colonnes attendue : {l:?}");
                assert!(c.iter().all(|x| !x.is_empty()), "colonne vide : {l:?}");
                (c[0], c[1], c[5])
            })
            .collect()
    }
}
