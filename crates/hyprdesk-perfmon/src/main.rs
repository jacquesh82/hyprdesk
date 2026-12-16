//! HyprPerf (`hyprdesk-perfmon`) : moniteur système de hyprdesk —
//! performances, gestionnaire de tâches, groupes (cgroups systemd).

mod app;
mod instance;
mod langue;
mod ui;

use app::{Demande, Onglet, Tri};

const AIDE: &str = "\
hyprdesk-perfmon (HyprPerf) — moniteur système : performances, processus, groupes (cgroups)

Usage : hyprdesk-perfmon [--tab performances|processus|groupes|regles] [--sort cpu|ram|disk|gpu]
                         [--pressure]
        hyprdesk-perfmon snapshot   la machine et ce qui y tourne (texte, pour LYRA)
        hyprdesk-perfmon propose    groupes proposés par LYRA, vérifiés, sans rien créer
        hyprdesk-perfmon run <groupe> -- <commande>…
                                    lance une commande dans un groupe (compilation,
                                    hyprperf_compilation, claude.slice…)

  --tab   onglet ouvert au départ (performances par défaut)
  --sort  tri de la liste des processus (cpu par défaut)
  --pressure
          ouvre « Qui met la pression ? » : applications et processus qui pèsent
          sur la ressource attendue, à terminer
";

fn lire_demande(args: &[String]) -> Result<Option<Demande>, String> {
    let mut d = Demande::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (cle, valeur) = match a.split_once('=') {
            Some((c, v)) => (c, Some(v.to_string())),
            None => (a.as_str(), None),
        };
        let mut valeur = || {
            valeur
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("{cle} : valeur manquante"))
        };
        match cle {
            "-h" | "--help" | "--aide" => return Ok(None),
            "-V" | "--version" => {
                println!("hyprdesk-perfmon {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--tab" | "--onglet" => {
                let v = valeur()?;
                d.onglet = Some(Onglet::lire(&v).ok_or_else(|| format!("onglet inconnu : {v}"))?);
            }
            "--sort" | "--tri" => {
                let v = valeur()?;
                d.tri = Some(Tri::lire(&v).ok_or_else(|| format!("tri inconnu : {v}"))?);
            }
            "--pressure" | "--pression" => d.pression = true,
            _ => return Err(format!("option inconnue : {a}")),
        }
    }
    Ok(Some(d))
}

fn main() -> std::process::ExitCode {
    langue::choisir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("snapshot") => {
            print!("{}", instantane());
            return std::process::ExitCode::SUCCESS;
        }
        Some("propose") => return propose(),
        Some("run") => return lancer(&args[1..]),
        _ => {}
    }
    let demande = match lire_demande(&args) {
        Ok(Some(d)) => d,
        Ok(None) => {
            print!("{AIDE}");
            return std::process::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("hyprdesk-perfmon : {e}\n\n{AIDE}");
            return std::process::ExitCode::from(2);
        }
    };
    // Une seule fenêtre (MLG-529) : une seconde ouverture lui passe la
    // demande et s'arrête.
    if let instance::Role::Transmis = instance::prendre(&demande) {
        return std::process::ExitCode::SUCCESS;
    }
    let result = iced::application(
        move || app::App::boot(demande.clone()),
        app::App::update,
        app::App::view,
    )
    .title(app::App::title)
    .theme(app::App::theme)
    .subscription(app::App::subscription)
    .window(iced::window::Settings {
        size: iced::Size::new(1100.0, 720.0),
        min_size: Some(iced::Size::new(720.0, 480.0)),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: hyprdesk_perfmon::APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-SemiBold.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    if let Err(e) = result {
        eprintln!("hyprdesk-perfmon : {e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

/// L'instantané donné à LYRA (deux relevés à deux secondes d'écart).
fn instantane() -> String {
    use hyprdesk_perfmon::{cgroup, conseil, processus, systeme};
    let mut sys = systeme::Echantillonneur::default();
    let mut procs = processus::Sampler::default();
    let mut cg = cgroup::Sampler::default();
    let racine = cgroup::slice_utilisateur();
    sys.relever(false);
    processus::sample(&mut procs, false);
    cgroup::arbre(&mut cg, &racine);
    std::thread::sleep(std::time::Duration::from_secs(2));
    let r = sys.relever(true);
    let p = processus::sample(&mut procs, false);
    let n = cgroup::arbre(&mut cg, &racine);
    conseil::instantane(&r, &p, &n, &cgroup::controleurs())
}

fn propose() -> std::process::ExitCode {
    match hyprdesk_perfmon::conseil::proposer() {
        Ok(r) => {
            if !r.remarques.is_empty() {
                println!("{}\n", r.remarques);
            }
            for p in &r.propositions {
                println!("## {} ({})\n", p.nom, p.unite);
                for a in &p.avertissements {
                    println!("# ⚠ {a}");
                }
                println!("{}", p.fichier());
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("hyprdesk-perfmon propose : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// `run <groupe> -- <commande>…` : la commande dans sa scope, sous le groupe.
fn lancer(args: &[String]) -> std::process::ExitCode {
    use std::os::unix::process::CommandExt;
    let (groupe, commande) = match args.iter().position(|a| a == "--") {
        Some(i) => (args[..i].first(), &args[i + 1..]),
        None => (args.first(), args.get(1..).unwrap_or_default()),
    };
    let (Some(groupe), false) = (groupe, commande.is_empty()) else {
        eprintln!("usage : hyprperf run <groupe> -- <commande>…");
        return std::process::ExitCode::from(2);
    };
    if !hyprdesk_perfmon::cgroup::groupes_disponibles() {
        eprintln!("hyprdesk-perfmon run : pas de groupes ici (systemd absent), lancé sans");
        let err = std::process::Command::new(&commande[0])
            .args(&commande[1..])
            .exec();
        eprintln!("{} : {err}", commande[0]);
        return std::process::ExitCode::FAILURE;
    }
    let slice = hyprdesk_perfmon::regles::unite_de_groupe(groupe);
    let err = std::process::Command::new("systemd-run")
        .args(["--user", "--scope", "--quiet", "--collect"])
        .arg(format!("--slice={slice}"))
        .arg("--")
        .args(commande)
        .exec();
    eprintln!("hyprdesk-perfmon : systemd-run : {err}");
    std::process::ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligne_de_commande() {
        let a = |v: &[&str]| lire_demande(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let d = a(&["--tab", "groupes", "--sort=ram"]).unwrap().unwrap();
        assert_eq!(d.onglet, Some(Onglet::Groupes));
        assert_eq!(d.tri, Some(Tri::Memoire));
        assert!(a(&["--help"]).unwrap().is_none());
        assert!(a(&["--tab"]).is_err());
        assert!(a(&["--nope"]).is_err());
    }
}
