//! `hyprdesk-index` : le démon d'index de fichiers (recherche `:f` du
//! lanceur, HyprFiles, sélecteur de fichiers), en binaire dédié (MLG-465).
//! Il ne lie ni iced, ni Lua, ni hyprdesk : l'index, sa veille inotify et sa
//! socket (crate `hyprdesk-index`, MLG-466).
//!
//! hyprdesk le lance (au démarrage avec `index.autostart`, sinon au premier
//! `:f`) avec les réglages `index.*` en arguments ; `hyprdesk index daemon`
//! lui passe la main. Seul, sans hyprdesk :
//!
//!   hyprdesk-index [options]            le démon (options : --help)
//!   hyprdesk-index query <mot> [--json] [--limit n]
//!   hyprdesk-index status | rebuild | stop

use std::process::ExitCode;

use hyprdesk_i18n::tr;
use hyprdesk_index::proto::{Reply, Request, request};
use hyprdesk_index::{self as fileindex, IndexConfig, Ressources};

fn usage() -> String {
    let profils: Vec<&str> = Ressources::TOUS.iter().map(|r| r.as_str()).collect();
    format!(
        "{}\n\n  --resources {}\n      {}\n  --paths /a,/b  --exclude nom,nom  --exclude-regex re,re\n  --exclude-ext iso,vdi  --exclude-cat vidéos  --max-size Mio\n  --interval s  --max-watches n  --storage auto|ram|disk  --owner pid",
        tr!(
            "usage : hyprdesk-index [options] | query <mot> [--json] [--limit n] | status | rebuild | stop"
        ),
        profils.join(" | "),
        tr!(
            "consommation : minimal (1 fil, priorité la plus basse, ¼ de cœur au plus), low (défaut), normal"
        ),
    )
}

/// Configuration de hyprdesk, pour la langue (réglage `language`) : la même
/// que `hyprdesk` (`HYPRDESK_CONFIG`, sinon `~/.config/hypr/hyprdesk.lua`).
/// Absente : langue du système (`HYPRDESK_LANG` la force).
fn config_hyprdesk() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("HYPRDESK_CONFIG") {
        return p.into();
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("hypr")
        .join("hyprdesk.lua")
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `hyprdesk-index daemon …` : même chose que sans le mot
    if args.first().is_some_and(|a| a == "daemon") {
        args.remove(0);
    }
    let mut config_path = config_hyprdesk();
    if let Some(i) = args.iter().position(|a| a == "--config" || a == "-c") {
        if let Some(p) = args.get(i + 1) {
            config_path = p.into();
        }
        args.drain(i..(i + 2).min(args.len()));
    }
    hyprdesk_i18n::init_cli(&config_path);
    match args.first().map(String::as_str) {
        Some("-V" | "--version") => {
            println!("hyprdesk-index {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("-h" | "--help") => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        Some("query") => return client_query(&args[1..]),
        Some("status") => return client(&Request::Status),
        Some("rebuild") => return client(&Request::Rebuild),
        Some("stop") => return client(&Request::Stop),
        _ => {}
    }
    if let Some(i) = args.iter().position(|a| a == "--resources")
        && let Some(v) = args.get(i + 1)
        && Ressources::parse(v).is_none()
    {
        eprintln!(
            "{}",
            tr!(
                "--resources « {v} » inconnu (minimal, low, normal) : profil low",
                v = v
            )
        );
    }
    fileindex::init_tracing();
    let config = IndexConfig::depuis_args(&args);
    let proprietaire = fileindex::proprietaire_args(&args);
    match fileindex::daemon::run(config, proprietaire) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", tr!("démon d'index : {e}", e = e));
            ExitCode::FAILURE
        }
    }
}

/// Le démon ne répond pas : où le chercher.
fn injoignable(e: &str) -> ExitCode {
    eprintln!(
        "{}",
        tr!(
            "démon d'index injoignable : {e} — lancez « hyprdesk-index »",
            e = e
        )
    );
    ExitCode::FAILURE
}

/// `status`, `rebuild`, `stop` : une requête, sa réponse.
fn client(req: &Request) -> ExitCode {
    match request(req) {
        Ok(Reply::Status(j)) => {
            let joli = serde_json::from_str::<serde_json::Value>(&j)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok());
            println!("{}", joli.unwrap_or(j));
            ExitCode::SUCCESS
        }
        Ok(Reply::Err(m)) => {
            eprintln!("{m}");
            ExitCode::FAILURE
        }
        Ok(_) => {
            match req {
                Request::Rebuild => println!("{}", tr!("rescan complet demandé")),
                Request::Stop => println!("{}", tr!("démon d'index arrêté")),
                _ => {}
            }
            ExitCode::SUCCESS
        }
        Err(e) => injoignable(&e),
    }
}

/// `query <mot>… [--json] [--limit n]` : chemins trouvés, un par ligne.
fn client_query(args: &[String]) -> ExitCode {
    let mut q = String::new();
    let mut limit = fileindex::proto::LIMIT_DEFAULT;
    let mut json = false;
    let mut lits = args.iter();
    while let Some(a) = lits.next() {
        match a.as_str() {
            "--limit" => {
                limit = lits.next().and_then(|v| v.parse().ok()).unwrap_or(limit);
            }
            "--json" => json = true,
            _ => {
                if !q.is_empty() {
                    q.push(' ');
                }
                q.push_str(a);
            }
        }
    }
    if q.trim().is_empty() {
        eprintln!("{}", tr!("index query attend un mot à chercher"));
        return ExitCode::from(2);
    }
    let req = Request::Query {
        q,
        limit,
        kinds: None,
        cat: None,
        root: None,
    };
    // jamais « aucun résultat » pour une recherche non faite (MLG-477)
    match fileindex::proto::request_prete(&req, fileindex::proto::ATTENTE_CLI) {
        Ok(Reply::Hits { hits, scanning, .. }) => {
            if let Some(n) = scanning {
                // index servi pendant son parcours (MLG-550)
                eprintln!(
                    "{}",
                    tr!(
                        "indexation en cours ({n} entrées vues) : résultats peut-être incomplets",
                        n = n
                    )
                );
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&hits).unwrap_or_default()
                );
            } else if hits.is_empty() {
                println!("{}", tr!("aucun résultat dans l'index"));
            } else {
                for h in &hits {
                    println!("{}\t{}", fileindex::fmt_taille(h.size), h.path);
                }
            }
            ExitCode::SUCCESS
        }
        Ok(Reply::Err(m)) => {
            eprintln!("{m}");
            ExitCode::FAILURE
        }
        Ok(_) => ExitCode::SUCCESS,
        Err(fileindex::proto::Echec::PasPrete(m)) => {
            eprintln!("{m}");
            ExitCode::from(fileindex::proto::SORTIE_PAS_PRETE)
        }
        Err(fileindex::proto::Echec::Injoignable(e)) => injoignable(&e),
    }
}
