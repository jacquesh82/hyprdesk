//! hyprdesk — bureau à la demande pour Hyprland.
//!
//! Le même binaire est le démon (`hyprdesk`, `hyprdesk daemon`) et son client
//! (`hyprdesk toggle`, à lier à une touche dans `hyprland.lua`).

use hyprdesk::*;
use std::path::PathBuf;
use std::process::ExitCode;

const STUBS: &str = include_str!("../assets/hyprdesk.meta.lua");
const STUBS_EN: &str = include_str!("../assets/hyprdesk.meta.en.lua");

/// Définitions LuaLS dans la langue de l'interface.
fn stubs() -> &'static str {
    match i18n::current() {
        i18n::Lang::Fr => STUBS,
        i18n::Lang::En => STUBS_EN,
    }
}

/// Plugins de widgets d'exemple, déposés s'ils n'existent pas encore.
const EXAMPLE_WIDGETS: &[(&str, &str)] = &[
    ("meteo.lua", include_str!("../assets/widgets/meteo.lua")),
    ("notes.lua", include_str!("../assets/widgets/notes.lua")),
];

/// `hyprdesk keyboard [disposition [variante [options]]]` : sans argument, le
/// clavier en vigueur (« fr azerty ») ; sinon appliqué à chaud (si Hyprland
/// répond) et écrit dans inputs.lua, comme Réglages → Clavier et souris.
fn keyboard_cli(config_path: &std::path::Path, args: &[String]) -> ExitCode {
    let mut i = inputs::read();
    let Some(layout) = args.first() else {
        println!("{} {} {}", i.kb_layout, i.kb_variant, i.kb_options);
        return ExitCode::SUCCESS;
    };
    let ok = |v: &str| {
        v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | '_' | '-' | ':' | '(' | ')'))
    };
    let variant = args.get(1).cloned().unwrap_or_default();
    let options = args.get(2).cloned().unwrap_or_default();
    if !ok(layout) || !ok(&variant) || !ok(&options) {
        eprintln!(
            "{}",
            hyprdesk::i18n::tr("hyprdesk keyboard : valeur de clavier invalide")
        );
        return ExitCode::FAILURE;
    }
    i.kb_layout = layout.clone();
    i.kb_variant = variant;
    i.kb_options = options;
    // Une variante absente de xkb sur ce poste ferait refuser tout le clavier.
    if let Some(w) = i.check_keyboard(&inputs::layouts()) {
        eprintln!("hyprdesk keyboard : {w}");
    }
    // Hyprland répond mais refuse le clavier : rien n'est écrit (inputs.lua
    // ferait l'erreur à chaque démarrage). Hyprland absent : écrit pour plus tard.
    let running = hyprpanel_core::ipc::query_json("version").is_ok();
    if let Err(e) = inputs::apply(&i) {
        if running {
            eprintln!(
                "{}",
                hyprdesk::tr!(
                    "clavier refusé par Hyprland, inputs.lua inchangé : {e}",
                    e = e
                )
            );
            return ExitCode::FAILURE;
        }
        eprintln!(
            "{}",
            hyprdesk::tr!(
                "clavier non appliqué à chaud ({e}) : il le sera au prochain démarrage",
                e = e
            )
        );
    }
    let path = inputs::inputs_path(config_path);
    let lieu = match hyprdesk::declarations::ici() {
        true => "kinesis.db".to_string(),
        false => path.display().to_string(),
    };
    match inputs::save(&path, &i) {
        Ok(()) => {
            println!("{}", hyprdesk::tr!("écrit : {p0}", p0 = lieu));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!(
                "{}",
                hyprdesk::tr!("{p0} : {e}", p0 = lieu, e = e.to_string())
            );
            ExitCode::FAILURE
        }
    }
}

fn install_example_widgets(config_path: &std::path::Path) {
    let dir = widgets::plugins::dirs(config_path.parent().unwrap_or(std::path::Path::new(".")))[0]
        .clone();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (name, src) in EXAMPLE_WIDGETS {
        let p = dir.join(name);
        if !p.exists() && std::fs::write(&p, src).is_ok() {
            println!("{}", hyprdesk::tr!("écrit : {p0}", p0 = p.display()));
        }
    }
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("HYPRDESK_LOG").unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(
            "info,wgpu_core=warn,wgpu_hal=warn,naga=warn,iced_wgpu=warn",
        )
    });
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        // Pas de couleurs dans le journal de `hyprdesk start`.
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
}

fn daemon(path: PathBuf, replace: bool) -> ExitCode {
    init_tracing();
    // Environnement de lancement (docs/THEME-ENGINE.md §9.2) : les variables
    // HYPRDESK_* de la palette publiée, héritées par tout ce que le démon
    // lance cette session. Avant tout fil.
    hyprdesk::theme_engine::env::inject_session();
    // Bureau XDG (MLG-421) : XDG_CURRENT_DESKTOP nomme hyprdesk, session
    // « hyprdesk » ou Hyprland ordinaire. L'environnement du démon est
    // réparé ici, avant tout fil ; systemd, D-Bus, Hyprland et le portail
    // une fois le verrou pris. Un choix explicite (hypr.env) reste.
    let bureau_explicite = config::lua::load_settings_only(&path)
        .ok()
        .and_then(|c| hyprdesk::xdg_desktop::explicit(&c.general.hypr.env).map(str::to_string));
    let (bureau_vu, bureau_plan) = hyprdesk::xdg_desktop::prepare(bureau_explicite);
    // Hyprland trop ancien : rien ne lui est envoyé (un raccourci posé par
    // hyprctl eval fait planter la 0.56). Code 75 : pas de relance.
    if let Some((a, b, c)) = hypr::running_version()
        && (a, b) < hypr::MIN_HYPRLAND
    {
        let msg = hyprdesk::tr!(
            "hyprdesk : Hyprland {v} trop ancien ({min} ou plus requis) — mettez à jour Hyprland puis reconnectez-vous",
            v = format!("{a}.{b}.{c}"),
            min = format!("{}.{}", hypr::MIN_HYPRLAND.0, hypr::MIN_HYPRLAND.1)
        );
        eprintln!("{msg}");
        hypr::notify(0, 15000, &msg);
        // Laisse le temps au fil des notifications d'envoyer le message.
        std::thread::sleep(std::time::Duration::from_millis(300));
        return ExitCode::from(control::QUIT_EXIT);
    }
    let lock = single::lock_path();
    let _guard = match single::acquire(&lock) {
        Ok(g) => g,
        Err(None) => {
            eprintln!(
                "{}",
                hyprdesk::tr!(
                    "hyprdesk : verrou indisponible — vérifier le dossier de session et ses permissions"
                )
            );
            return ExitCode::FAILURE;
        }
        Err(pid) if replace => {
            // Relève propre : l'instance en place rend les fenêtres et ses
            // raccourcis en quittant, puis libère le verrou.
            tracing::info!(
                "{}",
                hyprdesk::tr!(
                    "remplacement de l'instance en place{p0}",
                    p0 = pid.map(|p| format!(" (pid {p})")).unwrap_or_default()
                )
            );
            if let Err(e) = control::send(control::Command::Quit) {
                tracing::warn!(
                    "{}",
                    hyprdesk::tr!("arrêt de l'instance en place : {e}", e = e)
                );
            }
            match single::acquire_within(&lock, std::time::Duration::from_secs(5)) {
                Ok(g) => g,
                Err(pid) => {
                    eprintln!(
                        "{}",
                        hyprdesk::tr!(
                            "hyprdesk : l'instance en place{p0} ne s'arrête pas ; arrêtez-la (hyprdesk quit)",
                            p0 = pid.map(|p| format!(" (pid {p})")).unwrap_or_default()
                        )
                    );
                    return ExitCode::FAILURE;
                }
            }
        }
        Err(pid) => {
            // Sortie sans erreur : un démon en double n'est pas un plantage.
            eprintln!(
                "{}",
                hyprdesk::tr!(
                    "hyprdesk : déjà lancé{p0} — une seule instance par session (hyprdesk daemon --replace pour la remplacer)",
                    p0 = pid.map(|p| format!(" (pid {p})")).unwrap_or_default()
                )
            );
            return ExitCode::SUCCESS;
        }
    };
    // Composants restés d'un démon tué net : avant de lancer les leurs.
    hyprdesk::session::arrêter_orphelins(hyprdesk::session::COMPOSANTS);
    backup::echeance::retirer_minuteur();
    let bureau = hyprdesk::xdg_desktop::repair(&bureau_vu, bureau_plan.as_ref());
    if !bureau.repaired.is_empty() {
        tracing::info!(
            "{}",
            hyprdesk::tr!(
                "XDG_CURRENT_DESKTOP réparée ({v}, reçue : {r}) : {t}",
                v = bureau.value.clone(),
                r = bureau.received.clone(),
                t = bureau
                    .repaired
                    .iter()
                    .map(|t| t.label())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        );
    }
    for f in &bureau.failures {
        tracing::warn!(
            "{}",
            hyprdesk::tr!("XDG_CURRENT_DESKTOP : {f}", f = f.clone())
        );
    }
    // Arrêt brutal précédent, bureau affiché : on rend les raccourcis.
    let left = hypr::current_submap();
    if left == hypr::SUBMAP || left == hypr::CAPTURE_SUBMAP {
        tracing::info!(
            "{}",
            hyprdesk::tr!(
                "submap « {p0} » laissée active par un arrêt précédent : remise à zéro",
                p0 = left
            )
        );
        hypr::set_submap(None);
    }
    // Fenêtres laissées de côté par un arrêt brutal, bureau affiché : on les rend.
    hypr::restore_leftover_stash();
    // Historique de la configuration : élagage à 30 jours, et instantané des
    // modifications faites à la main pendant l'absence du démon.
    history::start_daemon();
    // Sur Kinesis, les fichiers d'un bureau d'avant entrent dans sa base (MLG-801).
    match declarations::reprendre(&path) {
        Ok(repris) if !repris.is_empty() => {
            let repris = repris.join(", ");
            tracing::info!(
                "{}",
                hyprdesk::tr!("rangés dans kinesis.db : {f}", f = repris)
            );
        }
        Ok(_) => {}
        Err(e) => {
            tracing::warn!("{e}");
            hypr::notify(0, 10000, &hyprdesk::tr!("hyprdesk : {e}", e = e));
        }
    }
    // Raccourcis de hyprland.lua rangés dans binds.lua (MLG-111) ; Hyprland
    // rechargé, tout rendu tel quel s'il signale une erreur nouvelle.
    match binds_file::migrate(&path) {
        Ok(Some(d)) => {
            let msg = hyprdesk::tr!(
                "hyprdesk : {n} raccourci(s) de hyprland.lua rangé(s) dans binds.lua (Réglages → Raccourcis) ; copie : {b}",
                n = d.moved,
                b = d.backup.display()
            );
            tracing::info!("{msg}");
            hypr::notify(1, 10000, &msg);
        }
        Ok(None) => {}
        Err(e) => {
            tracing::warn!("{e}");
            hypr::notify(0, 10000, &hyprdesk::tr!("hyprdesk : {e}", e = e));
        }
    }
    // binds.lua tenu par hyprdesk (MLG-198) : un fichier écrit à la main est
    // copié puis régénéré ; Hyprland vérifie, tout est rendu s'il proteste.
    match binds_file::adopt(&path) {
        Ok(Some(bak)) => {
            let msg = hyprdesk::tr!(
                "hyprdesk : binds.lua est maintenant tenu par hyprdesk (Réglages → Raccourcis) ; copie : {b}",
                b = bak.display()
            );
            tracing::info!("{msg}");
            hypr::notify(1, 10000, &msg);
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("{e}"),
    }
    // Dialogue de fichiers : hyprland-portals.conf des versions d'avant rendu
    // à hyprland (MLG-382), et hyprdesk-portals.conf, que le portail lit pour
    // le bureau hyprdesk, d'accord avec le réglage — jamais avec une valeur
    // reprise d'un ancien fichier (MLG-408). Réglages illisibles : rien.
    match config::lua::load_settings_only(&path) {
        Ok(mut c) => {
            // Rendu du texte (MLG-371) : fontconfig, gsettings, kdeglobals,
            // d'après le réglage (auto : selon les écrans). Installation
            // existante sans valeur : rien de changé, réglage `system` écrit
            // une fois (MLG-410) ; première installation : auto.
            let rendu_roots = textrender::Roots::from_env();
            match textrender::settle(&path, &rendu_roots, &mut c) {
                Ok(Some(_)) => tracing::info!(
                    "{}",
                    hyprdesk::i18n::tr(
                        "rendu du texte laissé à chaque application (installation existante) : Réglages → Thème → Texte pour le régler"
                    )
                ),
                Ok(None) => {}
                Err(e) => tracing::warn!("{}", hyprdesk::tr!("rendu du texte : {e}", e = e)),
            }
            let rendu = textrender::setting(&c.general.font_rendering);
            if let Err(e) = textrender::apply(&rendu_roots, rendu, &textrender::screens()) {
                tracing::warn!("{}", hyprdesk::tr!("rendu du texte : {e}", e = e));
            }
            // Mise à l'échelle homogène (MLG-372) : ressources X (Xft.dpi,
            // curseur X11) et curseur de GTK ; env.lua et system.lua par
            // les fichiers générés.
            // Installation existante sans valeur : rien de changé, réglage
            // `system` écrit une fois (MLG-410) ; première installation : auto.
            let echelle_roots = hyprdesk::scaling::Roots::from_env();
            match hyprdesk::scaling::settle(&path, &echelle_roots, &mut c) {
                Ok(Some(_)) => tracing::info!(
                    "{}",
                    hyprdesk::i18n::tr(
                        "mise à l'échelle des applications laissée à chacune (installation existante) : Réglages → Écrans pour l'activer"
                    )
                ),
                Ok(None) => {}
                Err(e) => tracing::warn!("{}", hyprdesk::tr!("mise à l'échelle : {e}", e = e)),
            }
            if let Err(e) =
                hyprdesk::scaling::apply(&echelle_roots, hyprdesk::scaling::plan_of(&c).as_ref())
            {
                tracing::warn!("{}", hyprdesk::tr!("mise à l'échelle : {e}", e = e));
            }
            // Coup d'œil dans le menu du gestionnaire de fichiers (MLG-369).
            match hyprdesk::filemanager::settle(&c.general.apps) {
                Ok(Some(m)) => {
                    tracing::info!("{m}");
                    hypr::notify(1, 10000, &hyprdesk::tr!("hyprdesk : {m}", m = m));
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!("{}", hyprdesk::tr!("gestionnaire de fichiers : {e}", e = e))
                }
            }
            let roots = filedialog::Roots::from_env();
            let setting = filedialog::choice(&c.general.file_dialog);
            // Les relances du portail demandées ici attendent la fin du
            // démarrage : le socle d'abord, puis le frontend (MLG-439).
            hyprdesk::portal_relance::différer();
            // Sans choix, le dialogue de hyprdesk (MLG-418) : posé en entier
            // une fois (portail, GTK, Qt, Electron), puis tenu d'accord.
            let qt = std::env::var("QT_QPA_PLATFORMTHEME").ok();
            for r in [
                filedialog::settle_default(
                    &roots,
                    &hyprdesk::layout::state_dir(),
                    "dialogue-de-fichiers.defaut",
                    &c.general.file_dialog,
                    qt.as_deref(),
                ),
                filedialog::reprise(&roots, setting),
                filedialog::accorder(&roots, setting),
            ] {
                match r {
                    Ok(Some(m)) => {
                        tracing::info!("{m}");
                        hypr::notify(1, 10000, &hyprdesk::tr!("hyprdesk : {m}", m = m));
                    }
                    Ok(None) => {}
                    Err(e) => tracing::warn!("{e}"),
                }
            }
        }
        Err(e) => tracing::warn!("{e}"),
    }
    // Portail (MLG-439) : un socle remplacé depuis son démarrage est relancé,
    // puis le frontend — aussi quand sa vue ne concorde pas avec le socle ou
    // que ses préférences ont changé —, sans demande en cours, hors du fil
    // du démarrage.
    hyprdesk::portal_relance::au_démarrage();
    // Partage d'écran au thème (MLG-428) : le lanceur du sélecteur de
    // hyprdesk et son bloc dans xdph.conf (un sélecteur choisi par
    // l'utilisateur est gardé), puis xdph relancé pour le lire, jamais
    // pendant un partage.
    if hyprdesk::portal_screencast::POSÉ_AU_DÉMARRAGE
        && let Some(socle) = hyprdesk::companion::path(hyprdesk::companion::PORTAL)
        && let Some(m) = hyprdesk::portal_relance::poser_le_sélecteur(&socle)
    {
        tracing::info!("{m}");
    }
    // Réglages de Hyprland tenus par hyprdesk : repris de hyprland.lua (lignes
    // commentées), écrits dans les fichiers générés (MLG-139). Vérifié par
    // Hyprland : tout est rendu tel quel s'il signale une erreur nouvelle.
    match adopt::run(&path) {
        Ok(d) if !d.adopted.is_empty() => {
            let msg = hyprdesk::tr!("hyprdesk : {s}", s = adopt::summary(&d));
            tracing::info!("{msg}");
            for l in &d.left {
                tracing::info!("{}", hyprdesk::tr!("laissé dans hyprland.lua : {l}", l = l));
            }
            hypr::notify(1, 10000, &msg);
        }
        Ok(_) => {}
        Err(e) => {
            tracing::warn!("{e}");
            hypr::notify(0, 10000, &hyprdesk::tr!("hyprdesk : {e}", e = e));
        }
    }
    // binds.lua en accord avec ce que hyprdesk tient (MLG-140) : touches
    // prises désactivées, outils équivalents rebranchés sur hyprdesk.
    if let Ok(l) = config::lua::load_file(&path) {
        match binds_file::sync_hyprdesk(&path, &l.config, false) {
            Ok(done) if !done.is_empty() => {
                for d in &done {
                    tracing::info!("{d}");
                }
                hypr::notify(
                    1,
                    10000,
                    &hyprdesk::tr!(
                        "hyprdesk : {n} raccourci(s) de binds.lua accordé(s) à hyprdesk (Réglages → Raccourcis)",
                        n = done.len()
                    ),
                );
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("{e}"),
        }
    }
    // Le dossier des modules et des plugins doit exister dès le démarrage :
    // c'est lui que la surveillance suit pour détecter les nouveaux widgets.
    let widget_dir =
        widgets::plugins::dirs(path.parent().unwrap_or(std::path::Path::new(".")))[0].clone();
    if let Err(e) = std::fs::create_dir_all(&widget_dir) {
        tracing::warn!(
            "{}",
            hyprdesk::tr!("création de {p0} : {e}", p0 = widget_dir.display(), e = e)
        );
    }
    match config::ensure_exists(&path) {
        Ok(true) => {
            install_example_widgets(&path);
            tracing::info!(
                "{}",
                hyprdesk::tr!(
                    "configuration d'exemple écrite dans {p0}",
                    p0 = config::depot::ou(&path)
                )
            );
            hypr::notify(
                1,
                6000,
                &hyprdesk::tr!(
                    "hyprdesk : configuration d'exemple créée — {p0}",
                    p0 = config::depot::ou(&path)
                ),
            );
        }
        Ok(false) => {}
        Err(e) => tracing::warn!(
            "{}",
            hyprdesk::tr!("création de {p0} : {e}", p0 = path.display(), e = e)
        ),
    }
    // Premier démarrage : l'assistant de configuration s'ouvre pour faire connaissance.
    if bar_offer::first_start() {
        ui::OPEN_WIZARD_AT_START.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // Modules de barre livrés depuis : ajoutés une fois à la barre réglée.
    bar_offer::run(&path);
    tracing::info!(
        "{}",
        hyprdesk::tr!(
            "hyprdesk {p0} — config {p1}",
            p0 = env!("CARGO_PKG_VERSION"),
            p1 = path.display()
        )
    );
    hyprdesk::gel::surveiller_démon();
    let r = ui::run(path);
    let reason = control::EXIT_REASON.lock().ok().and_then(|r| r.clone());
    match (r, reason) {
        (Ok(()), Some(why)) => {
            tracing::info!("{}", hyprdesk::tr!("hyprdesk s'arrête : {why}", why = why));
            // `quit` et `restart` : codes dédiés, que le superviseur
            // comprend ; un signal : 0.
            ExitCode::from(control::EXIT_CODE.load(std::sync::atomic::Ordering::Relaxed))
        }
        // Fin sans demande d'arrêt : jamais un succès (relance).
        (Ok(()), None) => {
            tracing::error!(
                "{}",
                hyprdesk::i18n::tr(
                    "boucle d'affichage terminée sans demande d'arrêt : sortie en erreur"
                )
            );
            ExitCode::FAILURE
        }
        (Err(e), _) => {
            tracing::error!(
                "{}",
                hyprdesk::tr!("hyprdesk s'arrête sur une erreur : {e}", e = e)
            );
            ExitCode::FAILURE
        }
    }
}

/// Exécute une tâche asynchrone d'une commande cliente (hors démon).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime tokio")
        .block_on(f)
}

/// `hyprdesk backup …` : sauvegarde des données par restic (MLG-374).
fn backup_cli(config_path: &std::path::Path, args: &[String]) -> ExitCode {
    use hyprdesk::backup;
    let fail = |e: String| {
        eprintln!("{}", hyprdesk::tr!("hyprdesk backup : {e}", e = e));
        ExitCode::FAILURE
    };
    let o = match config::lua::load_settings_only(config_path) {
        Ok(c) => backup::options(&c.general),
        Err(e) => return fail(e),
    };
    if args.first().is_some_and(|arg| arg == "selections") {
        use backup::selections;
        let result = match args {
            [_, op] if op == "list" => selections::list(&o),
            [_, op] if matches!(op.as_str(), "add" | "remove") => {
                selections::decode_input(std::io::stdin().lock())
                    .and_then(|paths| selections::edit(&o, op == "add", paths))
            }
            _ => Err("Usage: hyprdesk backup selections list|add|remove (add/remove read JSON paths from stdin)".into()),
        };
        return match result.and_then(|paths| {
            serde_json::to_string(&selections::encode(paths)).map_err(|error| error.to_string())
        }) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(error) => fail(error),
        };
    }
    let done = |r: Result<String, String>| match r {
        Ok(m) => {
            println!("{m}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    };
    // Instantané désigné par le début de son identifiant, ou « latest ».
    let find = |id: &str| -> Result<backup::Snapshot, String> {
        let list = backup::snapshots(&o)?;
        let found = if id == "latest" {
            list.last()
        } else {
            list.iter().rev().find(|s| s.id.starts_with(id))
        };
        found
            .cloned()
            .ok_or_else(|| hyprdesk::tr!("instantané introuvable : {id}", id = id))
    };
    let now = chrono::Utc::now().timestamp();
    match args.first().map(String::as_str).unwrap_or("status") {
        "time-machine" => {
            use backup::time_machine;
            let paths = || backup::selections::decode_input(std::io::stdin().lock());
            let result = match args {
                [_, op] if op == "history" => paths().and_then(|paths| {
                    serde_json::to_string(&time_machine::history(&o, &paths)?)
                        .map_err(|error| error.to_string())
                }),
                [_, op, id] if op == "available" => paths().and_then(|paths| {
                    serde_json::to_string(&time_machine::available(&o, id, &paths)?)
                        .map_err(|error| error.to_string())
                }),
                [_, op, id] if op == "restore" => paths().and_then(|paths| {
                    serde_json::to_string(&time_machine::restore_selected(&o, id, paths)?)
                        .map_err(|error| error.to_string())
                }),
                _ => Err("Usage: hyprdesk backup time-machine history|available <id>|restore <id> (reads JSON paths from stdin)".into()),
            };
            done(result)
        }
        "status" => {
            let h = backup::home();
            let dest = o.destination(&h);
            println!("{}", backup::summary_text(&backup::summary(&o), now));
            match &dest {
                Some(d) => {
                    let repo = d.repository();
                    println!("{}", hyprdesk::tr!("Destination : {d}", d = repo));
                    // La vraie cause quand le mot de passe n'est pas lisible.
                    let k = backup::live::keyring(&repo);
                    match k.problem(&repo, backup::live::keyring_owner().as_deref()) {
                        None => {
                            println!("{}", hyprdesk::i18n::tr("Mot de passe : dans le trousseau"))
                        }
                        Some(p) => println!("{}", hyprdesk::tr!("Mot de passe : {p}", p = p)),
                    }
                }
                None => println!(
                    "{}",
                    hyprdesk::i18n::tr(
                        "Destination : aucune (hyprdesk config set backup.destination <chemin>)"
                    )
                ),
            }
            println!(
                "{}",
                match backup::restic_version() {
                    Some(v) => hyprdesk::tr!("restic {v}", v = v),
                    None => hyprdesk::i18n::tr("restic : absent (paquet restic)").to_string(),
                }
            );
            println!(
                "{}",
                hyprdesk::tr!(
                    "Fréquence : {f} ; copies automatiques : {t}",
                    f = o.schedule.id(),
                    t = if backup::echeance::prochaine(&o).is_some() {
                        hyprdesk::i18n::tr("en marche")
                    } else {
                        hyprdesk::i18n::tr("arrêtées")
                    }
                )
            );
            // MLG-460 : copie en cours, prochaine copie, dossiers, historique.
            for l in backup::live::status_lines(&o) {
                println!("{l}");
            }
            if args.iter().any(|a| a == "--follow") {
                backup::live::follow(&o);
            }
            ExitCode::SUCCESS
        }
        "init" => {
            let password = if args.iter().any(|a| a == "--password-stdin") {
                let mut s = String::new();
                if let Err(e) = std::io::stdin().read_line(&mut s) {
                    return fail(e.to_string());
                }
                Some(s.trim_end_matches(['\n', '\r']).to_string())
            } else {
                None
            };
            match backup::init(&o, password) {
                Ok(Some(pw)) => {
                    println!(
                        "{}",
                        hyprdesk::i18n::tr(
                            "Dépôt prêt. Mot de passe tiré au hasard, rangé dans le trousseau ; notez-le ailleurs : sans lui, la sauvegarde est illisible."
                        )
                    );
                    println!("{pw}");
                    if let Ok(m) = backup::schedule(&o) {
                        println!("{m}");
                    }
                    ExitCode::SUCCESS
                }
                Ok(None) => {
                    println!("{}", hyprdesk::i18n::tr("Dépôt prêt."));
                    // Les copies automatiques attendaient le mot de passe.
                    if let Ok(m) = backup::schedule(&o) {
                        println!("{m}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        // MLG-460 : origine notée (--scheduled : le minuteur ; --origin bar,
        // settings, hyprfiles), copie suivie en direct et arrêtable.
        "run" => done(backup::live::run(&o, &backup::live::origin_arg(args))),
        "stop" => done(backup::live::stop(&o)),
        "check" => done(backup::live::check(&o, &backup::live::origin_arg(args))),
        "schedule" => done(backup::schedule(&o)),
        "snapshots" => match backup::snapshots(&o) {
            Ok(list) => {
                for s in list.iter().rev() {
                    println!(
                        "{}  {}  {}",
                        s.short_id,
                        s.time
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M"),
                        hyprdesk::tr!("{n} fichiers", n = s.files)
                    );
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "ls" if args.len() == 3 => {
            let r = find(&args[1])
                .and_then(|s| backup::list(&o, &s.id, std::path::Path::new(&args[2])));
            match r {
                Ok(nodes) => {
                    for n in nodes {
                        let slash = if n.kind == backup::NodeKind::Dir {
                            "/"
                        } else {
                            ""
                        };
                        println!("{}{slash}", n.name);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "restore" if args.len() == 3 => {
            let path = std::path::Path::new(&args[2]);
            let r = find(&args[1]).and_then(|s| backup::restore(&o, &s, path));
            match r {
                Ok(p) => {
                    println!("{}", hyprdesk::tr!("Restauré : {p}", p = p.display()));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        _ => {
            eprintln!(
                "{}",
                hyprdesk::i18n::tr(
                    "usage : hyprdesk backup [status [--follow] | init [--password-stdin] | run | stop | check | schedule | snapshots | ls <instantané> <dossier> | restore <instantané> <chemin>]"
                )
            );
            ExitCode::FAILURE
        }
    }
}

/// `hyprdesk index daemon|query|status|rebuild|stop` — client de l'index de
/// fichiers (recherche :f du lanceur) ; `daemon` passe la main au binaire
/// dédié `hyprdesk-index` (MLG-465).
fn index_cli(args: &[String]) -> ExitCode {
    use fileindex::proto::{Reply, Request, request};

    let sous = args.first().map(String::as_str).unwrap_or("");
    match sous {
        "daemon" => {
            // binaire dédié (MLG-465) ; sinon, ici même
            let args_demon = fileindex::args_du_demon(&args[1..]);
            hyprdesk::companion::exec(hyprdesk::companion::INDEX, &args_demon);
            init_tracing();
            let config = fileindex::IndexConfig::depuis_args(&args_demon);
            match fileindex::daemon::run(config, fileindex::proprietaire_args(&args_demon)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("démon d'index : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        "query" => {
            let mut q = String::new();
            let mut limit = fileindex::proto::LIMIT_DEFAULT;
            let mut json = false;
            let mut lits = args[1..].iter();
            while let Some(a) = lits.next() {
                match a.as_str() {
                    "--limit" => {
                        limit = lits
                            .next()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(fileindex::proto::LIMIT_DEFAULT);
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
                eprintln!("{}", hyprdesk::tr!("index query attend un mot à chercher"));
                return ExitCode::from(2);
            }
            // jamais « aucun résultat » pour une recherche non faite (MLG-477)
            let req = Request::Query {
                q,
                limit,
                kinds: None,
                cat: None,
                root: None,
            };
            match fileindex::proto::request_prete(&req, fileindex::proto::ATTENTE_CLI) {
                Ok(Reply::Hits { hits, scanning, .. }) => {
                    if let Some(n) = scanning {
                        // index servi pendant son parcours (MLG-550)
                        eprintln!(
                            "{}",
                            hyprdesk::tr!(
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
                        return ExitCode::SUCCESS;
                    }
                    if hits.is_empty() {
                        println!("{}", hyprdesk::tr!("aucun résultat dans l'index"));
                        return ExitCode::SUCCESS;
                    }
                    for h in &hits {
                        let genre = match h.kind {
                            fileindex::index::KIND_DIR => hyprdesk::tr!("dossier"),
                            fileindex::index::KIND_LINK => hyprdesk::tr!("lien"),
                            _ => hyprdesk::tr!("fichier"),
                        };
                        println!("{genre}\t{}\t{}", fileindex::fmt_taille(h.size), h.path);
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
                Err(fileindex::proto::Echec::Injoignable(e)) => {
                    eprintln!(
                        "{}",
                        hyprdesk::tr!(
                            "démon d'index injoignable : {e} — lancez « hyprdesk index daemon »",
                            e = e
                        )
                    );
                    ExitCode::FAILURE
                }
            }
        }
        "status" => match request(&Request::Status) {
            Ok(Reply::Status(j)) => match serde_json::from_str::<serde_json::Value>(&j) {
                Ok(v) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&v).unwrap_or_else(|_| j.clone())
                    );
                    ExitCode::SUCCESS
                }
                Err(_) => {
                    println!("{j}");
                    ExitCode::SUCCESS
                }
            },
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!(
                    "{}",
                    hyprdesk::tr!(
                        "démon d'index injoignable : {e} — lancez « hyprdesk index daemon »",
                        e = e
                    )
                );
                ExitCode::FAILURE
            }
        },
        "rebuild" => match request(&Request::Rebuild) {
            Ok(Reply::Ok) => {
                println!("{}", hyprdesk::tr!("rescan complet demandé"));
                ExitCode::SUCCESS
            }
            Ok(Reply::Err(m)) => {
                eprintln!("{m}");
                ExitCode::FAILURE
            }
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!(
                    "{}",
                    hyprdesk::tr!("démon d'index injoignable : {e}", e = e)
                );
                ExitCode::FAILURE
            }
        },
        "stop" => match fileindex::proto::stop() {
            Ok(()) => {
                println!("{}", hyprdesk::tr!("démon d'index arrêté"));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!(
                "{}",
                hyprdesk::tr!("usage : hyprdesk index daemon|query <mot>|status|rebuild|stop")
            );
            ExitCode::from(2)
        }
    }
}

/// `hyprdesk-settings [page[/onglet] | ?mots]` : la fenêtre des Réglages.
fn reglages(config_path: PathBuf, args: &[String]) -> ExitCode {
    let nom = ui::reglages::nom();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!(
                "{}",
                hyprdesk::tr!(
                    "usage : {nom} [page[/onglet] | ?mots]\n\n  screens        ouvre la page Écrans\n  ?mots          ouvre la recherche sur ces mots",
                    nom = nom
                )
            );
            return ExitCode::SUCCESS;
        }
        Some("-V" | "--version") => {
            println!("{nom} {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some(o) if o.starts_with('-') && o != ui::reglages::BASCULE => {
            eprintln!("{}", hyprdesk::tr!("option inconnue : {o}", o = o));
            return ExitCode::from(2);
        }
        _ => {}
    }
    init_tracing();
    render::init(&config_path, false);
    let page = (!args.is_empty()).then(|| args.join(" "));
    match ui::reglages::run(config_path, page) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", hyprdesk::tr!("fenêtre des Réglages : {e}", e = e));
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Processus sans fenêtre qui tient les fichiers copiés (presse-papiers,
    // MLG-643) : rien d'autre, ni configuration ni fil.
    if args
        .first()
        .is_some_and(|a| a == hyprdesk_dnd::clipboard::COMMAND)
    {
        return hyprdesk_dnd::clipboard::serve();
    }
    let mut config_path = config::default_path();
    if let Some(i) = args.iter().position(|a| a == "--config" || a == "-c") {
        let Some(p) = args.get(i + 1).cloned() else {
            eprintln!("{}", hyprdesk::tr!("--config attend un fichier"));
            return ExitCode::from(2);
        };
        config_path = PathBuf::from(p);
        args.drain(i..=i + 1);
    }
    // Langue de la ligne de commande (le démon la reprend de sa config).
    i18n::init_cli(&config_path);
    // Politique du poste confiée à l'index (crate hyprdesk-index).
    fileindex::installer_hote();
    // Historique de la configuration (MLG-138) : instantané avant chaque
    // écriture d'un fichier suivi, quel que soit le processus.
    history::init(&config_path);
    let replace = if let Some(i) = args.iter().position(|a| a == "--replace") {
        args.remove(i);
        true
    } else {
        false
    };
    // Les Réglages dans leur programme (MLG-797) : le même binaire, sous le nom
    // `hyprdesk-settings` ou `kinesis-settings`.
    if ui::reglages::appele_par_son_nom(std::env::args_os().next().as_deref()) {
        return reglages(config_path, &args);
    }
    let cmd = args.first().map(String::as_str).unwrap_or("daemon");
    // Moteur de l'interface (rendu, carte graphique, fils), préparé tant
    // qu'il n'y a qu'un fil.
    render::init(&config_path, cmd == "daemon");
    match cmd {
        "daemon" => daemon(config_path, replace),
        "start" => hyprdesk::superviseur::run(&config_path, init_tracing),
        "logs" => {
            let Err(e) = hyprdesk::superviseur::logs(&args[1..]);
            eprintln!("{e}");
            ExitCode::FAILURE
        }
        "-h" | "--help" | "help" => {
            println!("{}", i18n::tr_lines(USAGE));
            ExitCode::SUCCESS
        }
        "-V" | "--version" | "version" => {
            println!(
                "{}",
                hyprdesk::tr!("hyprdesk {p0}", p0 = env!("CARGO_PKG_VERSION"))
            );
            ExitCode::SUCCESS
        }
        // Le programme des Réglages, sans son lien (`hyprdesk settings window`).
        "settings" if args.get(1).map(String::as_str) == Some("window") => {
            reglages(config_path, &args[2..])
        }
        // Fenêtre myMFA en application (lancée par le démon via Hyprland).
        "mymfa" if args.get(1).map(String::as_str) == Some("window") => {
            match ui::run_mymfa_fenetre(config_path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("fenêtre myMFA : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Une option n'est pas un dossier de sortie : `preview --help` créait
        // un dossier `--help/` rempli de captures (MLG-211).
        "preview" if args.get(1).is_some_and(|a| a.starts_with('-')) => {
            eprintln!("{}", hyprdesk::tr!("usage : hyprdesk preview [dossier]"));
            ExitCode::from(2)
        }
        "preview" => match ui::preview::run(args.get(1).map(PathBuf::from)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{}", hyprdesk::tr!("aperçu : {e}", e = e));
                ExitCode::FAILURE
            }
        },
        "check" => {
            let p = args.get(1).map(PathBuf::from).unwrap_or(config_path);
            match ui::check(&p) {
                Ok(c) => {
                    println!(
                        "{}",
                        hyprdesk::tr!(
                            "{p0} : ok — {p1} fonds, {p2} bureaux, {p3} icônes, {p4} widgets, {p5} hooks",
                            p0 = p.display(),
                            p1 = c.wallpapers.len(),
                            p2 = c.desktops.len(),
                            p3 = c.icons.len(),
                            p4 = c.widgets.len(),
                            p5 = c.hooks.len()
                        )
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "keyboard" => keyboard_cli(&config_path, &args[1..]),
        "init" => match config::ensure_exists(&config_path) {
            Ok(true) => {
                println!(
                    "{}",
                    hyprdesk::tr!("écrit : {p0}", p0 = config::depot::ou(&config_path))
                );
                install_example_widgets(&config_path);
                ExitCode::SUCCESS
            }
            Ok(false) => {
                println!(
                    "{}",
                    if config::depot::existe(&config_path) {
                        hyprdesk::tr!("existe déjà : {p0}", p0 = config::depot::ou(&config_path))
                    } else {
                        hyprdesk::tr!(
                            "configuration déjà en place (Réglages : {p0}) ; hyprdesk.lua, facultatif, n'est pas recréé",
                            p0 = config::depot::ou(&config::lua::settings_path(&config_path))
                        )
                    }
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}: {e}", config_path.display());
                ExitCode::FAILURE
            }
        },
        "stubs" => {
            let dir = args
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| config_path.parent().map(PathBuf::from).unwrap_or_default());
            let p = dir.join("hyprdesk.meta.lua");
            match std::fs::write(&p, stubs()) {
                Ok(()) => {
                    println!("{}", hyprdesk::tr!("écrit : {p0}", p0 = p.display()));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}: {e}", p.display());
                    ExitCode::FAILURE
                }
            }
        }
        // Écran de verrouillage (ext-session-lock-v1, PAM) : processus à part.
        // Binaire dédié s'il est installé à côté (voir `companion`).
        "lock" => {
            companion::exec(companion::LOCK, &companion::forward(&config_path, &[]));
            lock::run()
        }
        "chat-mock" => chat::mock(),
        // Lance l'application par défaut d'un rôle (navigateur, terminal, ai…).
        "open" => {
            let Some(r) = args.get(1).and_then(|r| apps::role(r)) else {
                let all: Vec<&str> = apps::ROLES.iter().map(|r| r.id).collect();
                eprintln!(
                    "{}",
                    hyprdesk::tr!("hyprdesk open <rôle> : {p0}", p0 = all.join(", "))
                );
                return ExitCode::FAILURE;
            };
            let cfg = match config::lua::load_file(&config_path) {
                Ok(l) => l.config,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("configuration : {e}", e = e));
                    return ExitCode::FAILURE;
                }
            };
            // Rôle « ai » avec l'assistant actif : le démon l'ouvre (tiroir ou fenêtre).
            if r.id == "ai"
                && assistant::lyra_installed()
                && cfg.plugin_on("assistant")
                && control::send(control::Command::Assistant).is_ok()
            {
                return ExitCode::SUCCESS;
            }
            let g = &cfg.general;
            // Rôle « ai » : LYRA (assistant du bureau), sinon l'outil choisi.
            let lyra = (r.id == "ai").then(|| assistant::command(&cfg)).flatten();
            match lyra.or_else(|| apps::command(r, &g.apps, &g.terminal)) {
                Some(cmd) => match hypr::exec(&cmd) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!(
                            "{}",
                            hyprdesk::tr!("lancement de « {cmd} » : {e}", cmd = cmd, e = e)
                        );
                        ExitCode::FAILURE
                    }
                },
                None => {
                    eprintln!(
                        "{}",
                        hyprdesk::tr!(
                            "aucune application pour « {p0} » (hyprdesk config set apps.{p1} …)",
                            p0 = r.id,
                            p1 = r.id
                        )
                    );
                    ExitCode::FAILURE
                }
            }
        }
        // Partage du setup : archive .tar.gz (configs, plugins, fonds d'écran).
        "export" => {
            let scope = if args.iter().any(|a| a == "--theme") {
                share::Scope::Theme
            } else {
                share::Scope::All
            };
            let out = args[1..]
                .iter()
                .find(|a| !a.starts_with("--"))
                .map(|p| config::lua::expand_path(p, std::path::Path::new(".")))
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(format!(
                        "hyprdesk-{}-{}.tar.gz",
                        if scope == share::Scope::Theme {
                            "theme"
                        } else {
                            "setup"
                        },
                        chrono::Local::now().format("%Y%m%d")
                    ))
                });
            match share::export(&config_path, &out, scope) {
                Ok(m) if scope == share::Scope::Theme => {
                    println!(
                        "{}",
                        hyprdesk::tr!(
                            "{p0} — thème « {p1} », {p2} fond(s)",
                            p0 = out.display(),
                            p1 = m.theme.map(|t| t.name).unwrap_or_default(),
                            p2 = m.wallpapers.len()
                        )
                    );
                    ExitCode::SUCCESS
                }
                Ok(m) => {
                    println!(
                        "{}",
                        hyprdesk::tr!(
                            "{p0} — {p1} fichier(s) hyprdesk, {p2} de Hyprland, {p3} fond(s), {p4} plugin(s), {p5} image(s)",
                            p0 = out.display(),
                            p1 = m.files.len(),
                            p2 = m.hypr.len(),
                            p3 = m.wallpapers.len(),
                            p4 = m.plugins.len(),
                            p5 = m.assets.len()
                        )
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("export : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        "import" => {
            let screens = args.iter().any(|a| a == "--screens");
            let dry = args.iter().any(|a| a == "--dry-run");
            let Some(file) = args[1..].iter().find(|a| !a.starts_with("--")) else {
                eprintln!(
                    "{}",
                    hyprdesk::tr!(
                        "hyprdesk import <archive.tar.gz> [--theme] [--dry-run] [--screens] [--trust-code]"
                    )
                );
                return ExitCode::FAILURE;
            };
            let file = config::lua::expand_path(file, std::path::Path::new("."));
            let opts = share::ImportOpts {
                scope: if args.iter().any(|a| a == "--theme") {
                    share::Scope::Theme
                } else {
                    share::Scope::All
                },
                screens,
                dry_run: dry,
                backup: true,
                trust_code: args.iter().any(|a| a == "--trust-code"),
            };
            match share::import(&file, &config_path, opts) {
                Ok(r) => {
                    println!("{r}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("import : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Thèmes : créer depuis une scène, lister « Thèmes personnels », appliquer.
        "theme" => match args.get(1).map(String::as_str) {
            Some("new") => {
                let Some(src) = args[2..]
                    .iter()
                    .enumerate()
                    .find(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i + 1] != "--name"))
                    .map(|(_, a)| a)
                else {
                    eprintln!(
                        "{}",
                        hyprdesk::tr!("hyprdesk theme new <image|pack.zip|dossier> [--name NOM]")
                    );
                    return ExitCode::FAILURE;
                };
                let name = args
                    .iter()
                    .position(|a| a == "--name")
                    .and_then(|i| args.get(i + 1))
                    .map(String::as_str);
                let src = config::lua::expand_path(src, std::path::Path::new("."));
                match theme::create(&config_path, &src, name) {
                    Ok((out, warning)) => {
                        println!("{}", out.display());
                        if let Some(w) = warning {
                            eprintln!("{}", hyprdesk::tr!("attention : {w}", w = w));
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{}", hyprdesk::tr!("theme new : {e}", e = e));
                        ExitCode::FAILURE
                    }
                }
            }
            Some("list") | None => {
                for t in theme::library(&config_path) {
                    println!("{:<32} {}", t.summary.name, t.path.display());
                }
                ExitCode::SUCCESS
            }
            Some("apply") => {
                let Some(what) = args.get(2) else {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk theme apply <nom|archive>"));
                    return ExitCode::FAILURE;
                };
                let file = theme::library(&config_path)
                    .into_iter()
                    .find(|t| t.summary.name.eq_ignore_ascii_case(what))
                    .map(|t| t.path)
                    .unwrap_or_else(|| config::lua::expand_path(what, std::path::Path::new(".")));
                let opts = share::ImportOpts {
                    scope: share::Scope::Theme,
                    backup: true,
                    ..Default::default()
                };
                match share::import(&file, &config_path, opts) {
                    Ok(r) => {
                        println!("{r}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{}", hyprdesk::tr!("theme apply : {e}", e = e));
                        ExitCode::FAILURE
                    }
                }
            }
            Some(other) => {
                eprintln!(
                    "{}",
                    hyprdesk::tr!(
                        "« {other} » : hyprdesk theme [list | new <source> | apply <nom>]",
                        other = other
                    )
                );
                ExitCode::FAILURE
            }
        },
        // Comparaison à l'œil d'un effet (MLG-262) : variantes de flou…
        "fx" if args.get(1).map(String::as_str) == Some("compare") => {
            let mut pos = Vec::new();
            let (mut secs, mut rounds) = (4.0_f64, 1_u32);
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--seconds" | "--rounds" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("{}", hyprdesk::tr!("{o} attend une valeur", o = args[i]));
                            return ExitCode::from(2);
                        };
                        let ok = if args[i] == "--seconds" {
                            v.parse().map(|n| secs = n).is_ok()
                        } else {
                            v.parse().map(|n| rounds = n).is_ok()
                        };
                        if !ok {
                            eprintln!("{}", hyprdesk::tr!("« {v} » : nombre attendu", v = v));
                            return ExitCode::from(2);
                        }
                        i += 1;
                    }
                    a => pos.push(a.to_string()),
                }
                i += 1;
            }
            let Some(path) = pos.first() else {
                eprintln!(
                    "{}",
                    hyprdesk::i18n::tr(
                        "usage : hyprdesk fx compare <effet> [a,b,c|all] [--seconds N] [--rounds N]"
                    )
                );
                return ExitCode::from(2);
            };
            let plan = match hyprdesk::fx::compare_plan(path, pos.get(1).map_or("", String::as_str))
            {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            // Ctrl-C : arrêt propre, la valeur d'origine est remise.
            static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            extern "C" fn on_signal(_: libc::c_int) {
                STOP.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            unsafe {
                libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
                libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
            }
            match hyprdesk::fx::compare_run(&plan, secs, rounds, &STOP, |_, label| {
                println!("{label}");
            }) {
                Ok(Some(v)) => {
                    println!("{}", hyprdesk::tr!("remis : {v}", v = v.display()));
                    ExitCode::SUCCESS
                }
                Ok(None) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk fx compare : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Découpe d'une scène selon la disposition des écrans.
        "wallpaper" if args.get(1).map(String::as_str) == Some("split") => {
            // Arguments positionnels : ni option, ni valeur d'option.
            let pos: Vec<&String> = args[2..]
                .iter()
                .enumerate()
                .filter(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i + 1] != "--scale"))
                .map(|(_, a)| a)
                .collect();
            let scale = args
                .iter()
                .position(|a| a == "--scale")
                .and_then(|i| args.get(i + 1))
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(0.25, 4.0);
            let Some(img) = pos.first() else {
                eprintln!(
                    "{}",
                    hyprdesk::tr!("hyprdesk wallpaper split <image> [dossier] [--scale N]")
                );
                return ExitCode::FAILURE;
            };
            let img = config::lua::expand_path(img, std::path::Path::new("."));
            let out = pos
                .get(1)
                .map(|p| config::lua::expand_path(p, std::path::Path::new(".")))
                .unwrap_or_else(|| PathBuf::from("."));
            let r = span::screens().and_then(|screens| {
                if let Ok((w, h)) = image::image_dimensions(&img) {
                    let rects: Vec<span::Rect> = screens
                        .iter()
                        .map(|s| span::physical(s.rect, scale))
                        .collect();
                    if let Some(warn) = span::resolution_warning(w, h, &rects, true) {
                        eprintln!("{}", hyprdesk::tr!("attention : {warn}", warn = warn));
                    }
                }
                span::split(&img, &screens, &out, scale)
            });
            match r {
                Ok(files) => {
                    for f in files {
                        println!("{}", f.display());
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("wallpaper split : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Icônes du Panorama dessinées par SmartUI (fournisseur IA de la
        // fonction smartui, LYRA par défaut) : sources vidéo et raccourcis.
        // Vidéo seule dans le lecteur du Panorama : détection et plein écran.
        "panorama" if args.get(1).map(String::as_str) == Some("fullscreen") => {
            let Some((addr, _)) = hyprdesk::panorama::video::tagged().into_iter().next() else {
                eprintln!("{}", hyprdesk::i18n::tr("aucun lecteur du Panorama ouvert"));
                return ExitCode::FAILURE;
            };
            match hyprdesk::panorama::autofull::run(&addr, None) {
                Ok(Some(m)) => {
                    println!("{}", m.id());
                    ExitCode::SUCCESS
                }
                Ok(None) => {
                    println!("{}", hyprdesk::i18n::tr("déjà en vidéo seule"));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        // Pack d'icônes SmartUI des fichiers et emplacements (MLG-519).
        "smartui" if args.get(1).map(String::as_str) == Some("pack") => {
            // `--list` : les icônes du pack, leur contexte, dessinées ou non.
            if args.iter().any(|a| a == "--list") {
                for item in hyprdesk::smartui_pack::items() {
                    let drawn = hyprdesk::smartui_pack::path(&item).is_file();
                    println!(
                        "{} {:<10} {}",
                        if drawn { "✓" } else { "·" },
                        item.context.dir(),
                        item.name
                    );
                }
                return ExitCode::SUCCESS;
            }
            // `--discover` : les types des fichiers de l'utilisateur que le pack
            // n'a pas encore ; `--add iso,blend` : ces types. Ajoutés au pack
            // (gardés), puis dessinés avec les autres manquantes.
            let mut added = Vec::new();
            if args.iter().any(|a| a == "--discover")
                && let Some(home) = std::env::var_os("HOME")
            {
                added.extend(hyprdesk::smartui_pack::discover(std::path::Path::new(
                    &home,
                )));
            }
            if let Some(list) = args
                .iter()
                .position(|a| a == "--add")
                .and_then(|i| args.get(i + 1))
            {
                for input in list.split(',') {
                    match hyprdesk::smartui_pack::item_for_input(input) {
                        Some(item) => added.push(item),
                        None => {
                            eprintln!("{}", hyprdesk::tr!("type inconnu : {t}", t = input.trim()))
                        }
                    }
                }
            }
            if args.iter().any(|a| a == "--discover" || a == "--add") {
                match hyprdesk::smartui_pack::add_extras(added) {
                    Ok(new) => println!(
                        "{}",
                        hyprdesk::tr!(
                            "{n} type(s) ajouté(s) au pack : {l}",
                            n = new.len(),
                            l = new
                                .iter()
                                .map(|i| i.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    ),
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let force = args.iter().any(|a| a == "--force");
            // `--only a,b` : ces icônes seules, redessinées.
            let only: Vec<String> = args
                .iter()
                .position(|a| a == "--only")
                .and_then(|i| args.get(i + 1))
                .map(|l| l.split(',').map(|n| n.trim().to_string()).collect())
                .unwrap_or_default();
            // « 0/77… » au départ, puis « 3/77 folder-music » par icône écrite.
            let mut progress = |i: usize, n: usize, name: &str| {
                if name.is_empty() {
                    println!("{i}/{n}…");
                } else {
                    println!("{i}/{n} {name}");
                }
            };
            match hyprdesk::smartui_pack::run(&config_path, force, &only, &mut progress) {
                Ok((done, errors)) => {
                    for e in &errors {
                        eprintln!("{e}");
                    }
                    println!(
                        "{}",
                        hyprdesk::tr!("{n} icône(s) du pack dessinée(s) par SmartUI", n = done)
                    );
                    if errors.is_empty() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk smartui pack : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        "panorama" if args.get(1).map(String::as_str) == Some("icons") => {
            let force = args.iter().any(|a| a == "--force");
            let what = args
                .iter()
                .skip(2)
                .find(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or("all");
            let Some(kinds) = hyprdesk::panorama::icons::Kind::parse(what) else {
                eprintln!(
                    "{}",
                    hyprdesk::i18n::tr(
                        "hyprdesk panorama icons [sources|music|shortcuts|all] [--force]"
                    )
                );
                return ExitCode::FAILURE;
            };
            // « 0/77… » au départ, puis « 3/77 folder-music » par icône écrite.
            let mut progress = |i: usize, n: usize, name: &str| {
                if name.is_empty() {
                    println!("{i}/{n}…");
                } else {
                    println!("{i}/{n} {name}");
                }
            };
            match hyprdesk::panorama::icons::run(&config_path, &kinds, force, &mut progress) {
                Ok((done, errors)) => {
                    for e in &errors {
                        eprintln!("{e}");
                    }
                    println!(
                        "{}",
                        hyprdesk::tr!("{n} icône(s) dessinée(s) par SmartUI", n = done)
                    );
                    if errors.is_empty() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk panorama icons : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Contexte de l'environnement hyprdesk, pour un assistant IA.
        "context" => match config::lua::load_file(&config_path) {
            Ok(l) => {
                print!("{}", assistant::context(&l.config, &config_path));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", hyprdesk::tr!("configuration : {e}", e = e));
                ExitCode::FAILURE
            }
        },
        // Configuration en ligne de commande : même effet que l'écran Réglages.
        "config" => match cli_config::run(&config_path, &args[1..]) {
            Ok(out) => {
                println!("{out}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", hyprdesk::tr!("hyprdesk config : {e}", e = e));
                ExitCode::FAILURE
            }
        },
        // Touches de volume et de luminosité : l'action se fait ici, sans démon.
        "osd" => {
            let (kind, step) = match osd::parse(&args[1..]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            match block_on(osd::apply(kind, step)) {
                Ok(l) => {
                    // Affichage à l'écran par le démon, s'il tourne.
                    let _ = control::send(control::Command::Osd(format!(
                        "{} {} {}",
                        kind.as_str(),
                        l.value,
                        u8::from(l.muted)
                    )));
                    println!(
                        "{} {:.0} %{}",
                        kind.as_str(),
                        l.value * 100.0,
                        if l.muted { " (muet)" } else { "" }
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk osd : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // État du lecteur (plugin « lecteur ») ; aucun lecteur : sortie vide.
        "media" if args.get(1).map(String::as_str) == Some("status") => {
            if let Some(s) = block_on(hyprdesk::widgets::media::status()) {
                print!("{}", hyprdesk::widgets::media::status_lines(&s));
            }
            ExitCode::SUCCESS
        }
        "media" if args.get(1).map(String::as_str) == Some("seek") => {
            let Some(secs) = args.get(2).and_then(|a| a.parse::<i64>().ok()) else {
                eprintln!("hyprdesk media seek <+N|-N>");
                return ExitCode::from(2);
            };
            let r = block_on(async {
                let s = hyprdesk::widgets::media::status()
                    .await
                    .ok_or_else(|| hyprdesk::i18n::tr("aucun lecteur (MPRIS)").to_string())?;
                hyprdesk::widgets::media::seek(&s.bus, secs).await
            });
            match r {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk media : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Une vidéo joue-t-elle ? La veille demande (`crate::idle_video`,
        // `condition_cmd` de hypridle) : sortie 0 tant qu'une lecture dure,
        // 1 sinon ; les lectures en cours sont nommées.
        "idle" if args.get(1).map(String::as_str) == Some("video-playing") => {
            let qui = block_on(hyprdesk::idle_video::lectures());
            if qui.is_empty() {
                ExitCode::FAILURE
            } else {
                println!(
                    "{}",
                    hyprdesk::tr!("lecture vidéo : {p0}", p0 = qui.join(", "))
                );
                ExitCode::SUCCESS
            }
        }
        // Un écran est-il allumé ? L'économiseur ne démarre pas sur des
        // écrans éteints à la main (MLG-493) : sortie 0 si oui, 1 sinon.
        "idle" if args.get(1).map(String::as_str) == Some("screens-on") => {
            if hyprdesk::idle::screens_on() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "idle" => {
            eprintln!("hyprdesk idle video-playing|screens-on");
            ExitCode::from(2)
        }
        // Demande à LYRA (plugins : « régler ce conflit »), affichée aussitôt.
        "ask" if args.len() >= 3 => {
            match control::send(control::Command::Ask(args[1].clone(), args[2..].join(" "))) {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        // Notifications affichées par hyprdesk : historique, Ne pas déranger.
        "notifications" => {
            let sub: Vec<&str> = args[1..].iter().map(String::as_str).collect();
            match sub.as_slice() {
                [] | ["list"] => match std::fs::read_to_string(notifications::state_path()) {
                    Ok(s) => {
                        // Fin programmée du Silence (HIG PAT-04).
                        let until = s
                            .lines()
                            .find_map(|l| l.strip_prefix("dnd_until="))
                            .and_then(|u| u.parse::<i64>().ok());
                        // Mode Concentration en service (MLG-479) : son nom.
                        let focus = s
                            .lines()
                            .find_map(|l| l.strip_prefix("focus="))
                            .map(|f| f.split_once('\t').map_or(f, |(_, name)| name));
                        for line in s.lines() {
                            if let Some(i) = line.strip_prefix("inhibit=") {
                                // Demande de silence d'une application (MLG-479).
                                let (app, reason) = i.split_once('\t').unwrap_or((i, ""));
                                println!(
                                    "{}",
                                    if reason.is_empty() {
                                        hyprdesk::tr!("{app} demande le silence.", app = app)
                                    } else {
                                        hyprdesk::tr!(
                                            "{app} demande le silence : {reason}.",
                                            app = app,
                                            reason = reason
                                        )
                                    }
                                );
                            } else if let Some(n) = line.strip_prefix("n=") {
                                let mut f = n.splitn(3, '\t');
                                let (app, title, body) = (
                                    f.next().unwrap_or(""),
                                    f.next().unwrap_or(""),
                                    f.next().unwrap_or(""),
                                );
                                println!(
                                    "{app} : {title}{}",
                                    if body.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" — {body}")
                                    }
                                );
                            } else if line == "dnd=1"
                                && let Some(name) = focus
                            {
                                match until {
                                    Some(t) => println!(
                                        "{}",
                                        hyprdesk::tr!(
                                            "Concentration « {name} » : activée, jusqu’à {hour}",
                                            name = name,
                                            hour = notifications::silence_end_label(t)
                                        )
                                    ),
                                    None => println!(
                                        "{}",
                                        hyprdesk::tr!(
                                            "Concentration « {name} » : activée",
                                            name = name
                                        )
                                    ),
                                }
                            } else if line == "dnd=1" {
                                match until {
                                    Some(t) => println!(
                                        "{}",
                                        hyprdesk::tr!(
                                            "Ne pas déranger : activé, jusqu’à {hour}",
                                            hour = notifications::silence_end_label(t)
                                        )
                                    ),
                                    None => println!(
                                        "{}",
                                        hyprdesk::i18n::tr("Ne pas déranger : activé")
                                    ),
                                }
                            }
                        }
                        ExitCode::SUCCESS
                    }
                    Err(_) => {
                        eprintln!(
                            "{}",
                            hyprdesk::i18n::tr(
                                "les notifications sont affichées par un autre démon (wayle, mako…), pas par hyprdesk"
                            )
                        );
                        ExitCode::FAILURE
                    }
                },
                // Modes Concentration (MLG-479) : la liste, le mode en
                // service marqué.
                ["focus"] => {
                    let active = std::fs::read_to_string(notifications::state_path())
                        .ok()
                        .and_then(|s| {
                            let on = s.lines().any(|l| l == "dnd=1");
                            let id = s
                                .lines()
                                .find_map(|l| l.strip_prefix("focus="))
                                .map(|f| f.split_once('\t').map_or(f, |(id, _)| id).to_string());
                            on.then(|| id.unwrap_or_else(|| hyprdesk::focus::DND.to_string()))
                        });
                    for m in &hyprdesk::focus::Modes::load().list {
                        let mut line = format!(
                            "{} {} ({})",
                            if active.as_deref() == Some(m.id.as_str()) {
                                "●"
                            } else {
                                "·"
                            },
                            m.label(),
                            m.id
                        );
                        if !m.allowed.is_empty() {
                            line.push_str(&format!(" — {}", m.allowed.join(", ")));
                        }
                        if m.schedule.on {
                            line.push_str(&format!(" — {}", m.schedule.summary()));
                        }
                        println!("{line}");
                    }
                    ExitCode::SUCCESS
                }
                ["focus", "off"] | ["focus", _] | ["focus", _, "1h" | "soir"]
                    if sub.get(1).is_some_and(|w| {
                        *w == "off" || hyprdesk::focus::Modes::load().find(w).is_some()
                    }) =>
                {
                    if sub.last() == Some(&"soir")
                        && notifications::SilenceEnd::Evening
                            .deadline(chrono::Local::now())
                            .is_none()
                    {
                        eprintln!(
                            "{}",
                            hyprdesk::i18n::tr(
                                "il est déjà soir : « 1h » pour une heure, rien pour jusqu’à désactivation"
                            )
                        );
                        return ExitCode::FAILURE;
                    }
                    // Le nom affiché peut avoir des espaces : la commande
                    // passe l'identifiant.
                    let mut words: Vec<String> = sub.iter().map(|w| (*w).to_string()).collect();
                    if let Some(m) = hyprdesk::focus::Modes::load().find(&words[1]) {
                        words[1] = m.id.clone();
                    }
                    match control::send(control::Command::Notifications(words.join(" "))) {
                        Ok(_) => ExitCode::SUCCESS,
                        Err(e) => {
                            eprintln!("{e}");
                            ExitCode::FAILURE
                        }
                    }
                }
                ["focus", w, ..] => {
                    eprintln!(
                        "{}",
                        hyprdesk::tr!(
                            "mode Concentration inconnu : {name} (hyprdesk notifications focus pour la liste)",
                            name = w
                        )
                    );
                    ExitCode::from(2)
                }
                ["dnd"] | ["dnd", "on" | "off"] | ["dnd", "on", "1h" | "soir"] | ["clear"] => {
                    // « Jusqu'à ce soir » est déjà passé, le soir (HIG PAT-04).
                    if sub.last() == Some(&"soir")
                        && notifications::SilenceEnd::Evening
                            .deadline(chrono::Local::now())
                            .is_none()
                    {
                        eprintln!(
                            "{}",
                            hyprdesk::i18n::tr(
                                "il est déjà soir : « 1h » pour une heure, rien pour jusqu’à désactivation"
                            )
                        );
                        return ExitCode::FAILURE;
                    }
                    match control::send(control::Command::Notifications(sub.join(" "))) {
                        Ok(_) => ExitCode::SUCCESS,
                        Err(e) => {
                            eprintln!("{e}");
                            ExitCode::FAILURE
                        }
                    }
                }
                _ => {
                    eprintln!(
                        "{}",
                        hyprdesk::i18n::tr(
                            "usage : hyprdesk notifications [list | dnd [on [1h|soir] | off] | focus [<mode> [1h|soir] | off] | clear]"
                        )
                    );
                    ExitCode::from(2)
                }
            }
        }
        // LYRA vocale : installation, essai de la voix, état.
        "voice" => voice::cli(&args[1..]),
        // Télécommande : une touche pour la fenêtre active (Hyprland).
        "key" => {
            let Some(key) = args.get(1).filter(|k| valid_key(k)) else {
                eprintln!("hyprdesk key <touche> [mods]");
                return ExitCode::from(2);
            };
            let mods = args.get(2).map(String::as_str).unwrap_or("");
            if !mods
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '_')
            {
                eprintln!("hyprdesk key <touche> [mods]");
                return ExitCode::from(2);
            }
            let lua = format!(
                "hl.dispatch(hl.dsp.send_shortcut({{ mods = \"{}\", key = \"{}\" }}))",
                hyprpanel_core::ipc::lua_escape(mods),
                hyprpanel_core::ipc::lua_escape(key)
            );
            match hyprpanel_core::ipc::eval(&lua) {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk key : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        "media" => {
            let Some(method) = args.get(1).and_then(|a| osd::media_method(a)) else {
                eprintln!("hyprdesk media <play-pause|next|previous|status|seek ±N>");
                return ExitCode::from(2);
            };
            match block_on(osd::media(method)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk media : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Occupation d'un dossier (MLG-417), partagée avec les gestionnaires.
        "dirstats" => hyprdesk::dirstats::cli(&args[1..]),
        // Lecteur du Coup d'œil (MLG-437), lancé et tué par le démon.
        "media-player" => hyprdesk::media_player::cli(&args[1..]),
        // Assistant d'installation iced (MLG-423), lancé par scripts/install.sh.
        "install-wizard" => ui::install_wizard::cli(&config_path, &args[1..]),
        // Écran de connexion pour greetd : binaire dédié s'il est là
        // (`setup`, en root, reste ici).
        "greeter" if args.get(1).map(String::as_str) != Some("setup") => {
            let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
            companion::exec(companion::GREETER, &companion::forward(&config_path, &rest));
            match rest.as_slice() {
                [] => greeter_ui::run(false, false),
                ["--window"] => greeter_ui::run(false, true),
                ["--demo"] => greeter_ui::run(true, false),
                ["--demo", "--window"] => greeter_ui::run(true, true),
                ["--tty"] => match greeter::run_tty() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("{}", hyprdesk::tr!("hyprdesk greeter : {e}", e = e));
                        ExitCode::FAILURE
                    }
                },
                _ => {
                    eprintln!("{}", i18n::tr_lines(USAGE));
                    ExitCode::from(2)
                }
            }
        }
        // Mise en place (Réglages → Écran de connexion), en root par pkexec.
        "greeter" if args.get(1).map(String::as_str) == Some("setup") => {
            match greeter_setup::cli(
                args.get(2).map(String::as_str),
                args.get(3).map(String::as_str),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk greeter setup : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Captures et enregistrement de l'écran (hyprshot, wf-recorder).
        "capture" => {
            let action = match capture::parse(&args[1..]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            match capture::run(action, &config_path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk capture : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Agent polkit de la session, avec sa carte : processus à part, sans
        // Lua, lancé et supervisé par le démon.
        "polkit-ui" => {
            companion::exec(companion::POLKIT, &companion::forward(&config_path, &[]));
            ui::polkit::run(config_path.clone())
        }
        // Agent polkit au terminal : mot de passe demandé ici (comme pkttyagent).
        "polkit-agent" => {
            companion::exec(
                companion::POLKIT,
                &companion::forward(&config_path, &["--tty"]),
            );
            polkit::tty_agent()
        }
        // GPU NVIDIA réservé aux VM : bascule vfio-pci ⇄ nvidia (MLG-162).
        "gpu" => gpu::cli(&args[1..]),
        // hyprdesk lui-même, installé depuis un dépôt cloné (MLG-506).
        "self-update" => hyprdesk::self_update::cli(&args[1..]),
        // Mises à jour en attente, et mise à jour non interactive.
        "updates" => {
            // Un seul mot de passe par mise à jour (MLG-160) : règle polkit.
            if args.get(1).map(String::as_str) == Some("--polkit") {
                let on = match args.get(2).map(String::as_str) {
                    Some("on") => true,
                    Some("off") => false,
                    Some("toggle") => !updates::polkit_keep(),
                    _ => {
                        println!("{}", if updates::polkit_keep() { "on" } else { "off" });
                        return ExitCode::SUCCESS;
                    }
                };
                return match updates::set_polkit_keep(on) {
                    Ok(()) => {
                        hyprdesk::hypr::notify(
                            1,
                            5000,
                            if on {
                                hyprdesk::i18n::tr(
                                    "hyprdesk : un seul mot de passe par mise à jour (5 min)",
                                )
                            } else {
                                hyprdesk::i18n::tr(
                                    "hyprdesk : mot de passe demandé à chaque étape de mise à jour",
                                )
                            },
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        ExitCode::FAILURE
                    }
                };
            }
            let sources = updates::configured_sources(&config_path);
            if sources.is_empty() {
                eprintln!(
                    "{}",
                    hyprdesk::i18n::tr("aucune source de paquets reconnue")
                );
                return ExitCode::FAILURE;
            }
            match args.get(1).map(String::as_str) {
                // Mise à jour complète (plugin de barre) : état, relevé, rapport d'échec au démon.
                Some("--upgrade") => {
                    return match block_on(updates::upgrade_and_report(&sources)) {
                        Some(r) => {
                            eprintln!("{r}");
                            ExitCode::FAILURE
                        }
                        None => ExitCode::SUCCESS,
                    };
                }
                // Relevé écrit pour le plugin de barre.
                Some("--refresh") => {
                    let p = block_on(updates::refresh(&sources));
                    println!("{}", updates::total(&p));
                    return ExitCode::SUCCESS;
                }
                // Dernier échec, renvoyé au démon (assistant ou fenêtre de détail).
                Some("--report") => {
                    return match std::fs::read_to_string(updates::report_path()) {
                        Ok(r) => {
                            updates::send_problem(&r, true);
                            println!("{r}");
                            ExitCode::SUCCESS
                        }
                        Err(_) => {
                            eprintln!(
                                "{}",
                                hyprdesk::i18n::tr("aucun échec de mise à jour enregistré")
                            );
                            ExitCode::FAILURE
                        }
                    };
                }
                _ => {}
            }
            let pending = block_on(updates::check(&sources));
            for p in &pending {
                println!("{} : {}", hyprdesk::i18n::tr(p.label), p.packages.len());
                for name in p.packages.iter().take(30) {
                    println!("  {name}");
                }
            }
            println!(
                "{}",
                hyprdesk::tr!(
                    "{n} paquet(s) à mettre à jour",
                    n = updates::total(&pending)
                )
            );
            ExitCode::SUCCESS
        }
        // Raccourcis de hyprland.lua rangés dans binds.lua (MLG-111) : aperçu,
        // ou `split` pour le faire tout de suite.
        "binds" => {
            // binds.lua tel que hyprdesk l'écrit (MLG-198) : `generate` l'affiche,
            // `generate --write` le régénère (copie si écrit à la main).
            if args.get(1).map(String::as_str) == Some("generate") {
                if args.iter().any(|a| a == "--write") {
                    return match binds_file::adopt(&config_path) {
                        Ok(Some(b)) => {
                            println!(
                                "{}",
                                hyprdesk::tr!("binds.lua régénéré ; copie : {b}", b = b.display())
                            );
                            ExitCode::SUCCESS
                        }
                        Ok(None) => {
                            println!("{}", hyprdesk::i18n::tr("binds.lua déjà à jour"));
                            ExitCode::SUCCESS
                        }
                        Err(e) => {
                            eprintln!("{e}");
                            ExitCode::FAILURE
                        }
                    };
                }
                return match std::fs::read_to_string(binds_file::path(&config_path)) {
                    Ok(src) => {
                        print!("{}", binds_file::generate(&src));
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("binds.lua : {e}");
                        ExitCode::FAILURE
                    }
                };
            }
            // Accord de binds.lua avec ce que hyprdesk tient (MLG-140).
            if args.get(1).map(String::as_str) == Some("sync") {
                let dry = args.iter().any(|a| a == "--dry-run" || a == "-n");
                let cfg = match config::lua::load_file(&config_path) {
                    Ok(l) => l.config,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                };
                return match binds_file::sync_hyprdesk(&config_path, &cfg, dry) {
                    Ok(done) if done.is_empty() => {
                        println!(
                            "{}",
                            hyprdesk::tr!("binds.lua est en accord avec hyprdesk.")
                        );
                        ExitCode::SUCCESS
                    }
                    Ok(done) => {
                        for d in done {
                            println!("{d}");
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        ExitCode::FAILURE
                    }
                };
            }
            if args.get(1).map(String::as_str) == Some("split") {
                return match binds_file::migrate(&config_path) {
                    Ok(Some(d)) => {
                        println!(
                            "{}",
                            hyprdesk::tr!(
                                "{n} raccourci(s) déplacé(s) vers binds.lua ; copie : {b}",
                                n = d.moved,
                                b = d.backup.display()
                            )
                        );
                        ExitCode::SUCCESS
                    }
                    Ok(None) => {
                        println!(
                            "{}",
                            hyprdesk::i18n::tr("hyprland.lua n'a plus de raccourci à déplacer.")
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        ExitCode::FAILURE
                    }
                };
            }
            let hypr = session_start::hyprland_path(&config_path);
            let src = std::fs::read_to_string(&hypr).unwrap_or_default();
            let old = std::fs::read_to_string(binds_file::path(&config_path)).ok();
            match binds_file::split(&src, old.as_deref()) {
                Some(s) => {
                    println!(
                        "{}",
                        hyprdesk::tr!(
                            "{n} raccourci(s) à déplacer vers binds.lua ; locales déplacées : {t} ; copiées : {c}",
                            n = s.moved,
                            t = if s.taken.is_empty() {
                                "—".to_string()
                            } else {
                                s.taken.join(", ")
                            },
                            c = if s.copied.is_empty() {
                                "—".to_string()
                            } else {
                                s.copied.join(", ")
                            }
                        )
                    );
                    println!("\n----- binds.lua -----\n{}", s.binds);
                    println!("----- hyprland.lua -----\n{}", s.hyprland);
                }
                None => println!(
                    "{}",
                    hyprdesk::i18n::tr("hyprland.lua n'a plus de raccourci à déplacer.")
                ),
            }
            ExitCode::SUCCESS
        }
        // Raccourcis : où chacun agit, conflits avec hyprland.lua (MLG-40).
        "keys" => {
            let cfg = match ui::check(&config_path) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let keys = &cfg.general.keys;
            let source = keymap::load_source(&config_path);
            let layouts = hyprdesk::tiling::in_use(&cfg.general.tiling);
            let look = hyprdesk::window_profile::style(&cfg);
            match hypr::key_report(
                keys,
                cfg.general.apps_launcher.unified,
                &source,
                &layouts,
                look,
            ) {
                Ok(r) => {
                    print!("{}", keymap::text_report(keys, &r));
                    if r.issues.is_empty() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("Hyprland injoignable : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Dépendances externes : présentes, absentes, et ce qui en dépend.
        "doctor" => {
            let list = doctor::check();
            // Pour les scripts d'installation : les absentes, sans mise en forme.
            if args.get(1).map(String::as_str) == Some("--missing") {
                print!("{}", doctor::missing_tsv(&list));
                return ExitCode::SUCCESS;
            }
            println!("{}", doctor::report(&list));
            // gestes d'administration : le helper root (MLG-507)
            println!("\n{}", doctor::helper_report());
            // index des fichiers : orphelins et part de la limite inotify
            let (constats, usage) = fileindex::processus::constater();
            let imbrique = fileindex::processus::session_imbriquee();
            println!(
                "\n{}",
                fileindex::processus::rapport(&constats, &usage, imbrique)
            );
            // dialogue de fichiers unique (MLG-368) : portail et implémentation
            let dialog = config::lua::load_settings_only(&config_path)
                .map(|c| c.general.file_dialog)
                .unwrap_or_default();
            println!("\n{}", hyprdesk::filedialog::rapport(&dialog));
            // dialogues du portail en fenêtres (MLG-434) : xdg-foreign, xdg-dialog
            println!("\n{}", hyprdesk::portal_fenetre::rapport());
            // versions du socle et vue du frontend (MLG-439)
            println!("\n{}", hyprdesk::portal_relance::rapport());
            // gestionnaire de fichiers (MLG-369) : Afficher dans le dossier, Coup d'œil, barre latérale
            if let Ok(c) = config::lua::load_settings_only(&config_path) {
                let apps = hyprdesk::launch::installed_apps();
                let e = hyprdesk::filemanager::etat(&c, &apps);
                println!("\n{}", hyprdesk::filemanager::rapport(&e));
            }
            // rendu du texte (MLG-371) : ce qui est posé, ce qui l'emporte
            let rendu = config::lua::load_settings_only(&config_path)
                .map(|c| c.general.font_rendering)
                .unwrap_or_default();
            println!("\n{}", hyprdesk::textrender::rapport(&rendu));
            // mise à l'échelle (MLG-372) : fenêtres XWayland et ce qui les rend floues
            let (echelle, env) = config::lua::load_settings_only(&config_path)
                .map(|c| (c.general.app_scaling, c.general.hypr.env))
                .unwrap_or_default();
            println!("\n{}", hyprdesk::scaling::rapport(&echelle, &env));
            // menu global (MLG-367) : réglage, registrar, module GTK 3
            let menu_global = config::lua::load_settings_only(&config_path)
                .ok()
                .and_then(|c| c.bar.map(|b| b.global_menu))
                .unwrap_or_default();
            println!("\n{}", block_on(hyprdesk::globalmenu::rapport(menu_global)));
            // système hôte (MLG-628) : logind, bus de session, services, groupes
            println!("\n{}", hyprdesk::hote::rapport(&hyprdesk::hote::constat()));
            // services freedesktop (MLG-419) : qui tient chacun, hyprdesk par défaut
            let fdo = config::lua::load_settings_only(&config_path)
                .map(|c| hyprdesk::fdo_services::Settings {
                    autostart: c.general.autostart,
                    global_menu: hyprdesk::globalmenu::active(
                        c.bar.map(|b| b.global_menu).unwrap_or_default(),
                        hyprdesk::globalmenu::follow_mouse(),
                    ),
                    env_lua: hyprdesk::xdg_desktop::env_lua_has_line(&config_path),
                })
                .unwrap_or_default();
            println!("\n{}", block_on(hyprdesk::fdo_services::rapport(fdo)));
            // démarrage XDG (MLG-422) : lancées, sautées (doublons) et pourquoi
            if let Ok(c) = config::lua::load_settings_only(&config_path) {
                let launchers = hyprdesk::autostart::Launchers::read(
                    &config_path,
                    &hyprdesk::autostart::components_of(&c),
                );
                let entries = hyprdesk::autostart::entries_with(&launchers);
                println!(
                    "\n{}",
                    hyprdesk::autostart::rapport(c.general.autostart, &entries)
                );
            }
            // installation (MLG-423) : mode retenu, écran de connexion, session
            let mode = config::lua::load_settings_only(&config_path)
                .map(|c| c.general.install_mode)
                .unwrap_or_default();
            println!(
                "\n{}",
                hyprdesk::install_plan::report(&hyprdesk::install_plan::installed(&mode))
            );
            // sauvegarde (MLG-374) : restic, trousseau, destination, minuteur, dernière copie
            let sauvegarde = config::lua::load_settings_only(&config_path)
                .map(|c| hyprdesk::backup::options(&c.general))
                .unwrap_or_default();
            println!(
                "\n{}",
                hyprdesk::backup::report(
                    &sauvegarde,
                    &hyprdesk::backup::facts(&sauvegarde),
                    &hyprdesk::backup::home(),
                    chrono::Utc::now().timestamp(),
                )
            );
            if doctor::essential_missing(&list) {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        c @ ("autostart" | "lid" | "power" | "window" | "hyprland-check" | "hyprland-fix"
        | "hyprland-adopt" | "polkit-take" | "window-places" | "icons" | "app-theme"
        | "colors" | "launch" | "ai-ask") => match cli_tools::run(c, &config_path, &args[1..]) {
            Some(Ok(out)) => {
                println!("{}", out.trim_end());
                ExitCode::SUCCESS
            }
            Some(Err(e)) => {
                eprintln!("hyprdesk {c} : {}", e.trim_end());
                ExitCode::FAILURE
            }
            None => ExitCode::FAILURE,
        },
        "snippet" => {
            println!("{}", i18n::tr_lines(SNIPPET));
            ExitCode::SUCCESS
        }
        // Coup d'œil (MLG-362) : aperçu des chemins donnés, le premier montré.
        "quicklook" if args.len() >= 2 => {
            let mut paths = Vec::new();
            for a in &args[1..] {
                match std::fs::canonicalize(a) {
                    Ok(p) => paths.push(p.to_string_lossy().into_owned()),
                    Err(e) => {
                        eprintln!(
                            "{}",
                            hyprdesk::tr!("hyprdesk quicklook : {a} : {e}", a = a, e = e)
                        );
                        return ExitCode::FAILURE;
                    }
                }
            }
            match control::send(control::Command::QuickLook(paths)) {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Les fichiers (MLG-441, raccourci keys.files) : HyprFiles, sinon le
        // gestionnaire choisi dans Réglages → Applications.
        // Le terminal (MLG-454, raccourci keys.terminal) : celui choisi dans
        // Réglages → Applications (HyprTerm, kitty…).
        "term" if args.len() == 1 => {
            let g = config::lua::load_settings_only(&config_path)
                .map(|c| c.general)
                .unwrap_or_default();
            let Some(cmd) =
                apps::role("terminal").and_then(|r| apps::command(r, &g.apps, &g.terminal))
            else {
                eprintln!("{}", hyprdesk::i18n::tr("hyprdesk : aucun terminal choisi"));
                return ExitCode::FAILURE;
            };
            let lance = hyprdesk::hypr::exec(&cmd).or_else(|_| {
                std::process::Command::new("sh")
                    .args(["-c", &format!("setsid -f {cmd} >/dev/null 2>&1")])
                    .status()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            });
            match lance {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Le moniteur système (MLG-524, raccourci keys.perfmon) : HyprPerf,
        // les arguments lui sont passés (`hyprdesk perfmon --tab processus`).
        "perfmon" => {
            let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
            let Some(cmd) = hyprdesk::companion::perfmon_command(&rest) else {
                eprintln!(
                    "{}",
                    hyprdesk::i18n::tr("hyprdesk : HyprPerf (hyprdesk-perfmon) n'est pas installé")
                );
                return ExitCode::FAILURE;
            };
            let lance = hyprdesk::hypr::exec(&cmd).or_else(|_| {
                std::process::Command::new("sh")
                    .args(["-c", &format!("setsid -f {cmd} >/dev/null 2>&1")])
                    .status()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            });
            match lance {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        "files" if args.len() == 1 => {
            let g = config::lua::load_settings_only(&config_path)
                .map(|c| c.general)
                .unwrap_or_default();
            let command =
                || apps::role("files").and_then(|r| apps::command(r, &g.apps, &g.terminal));
            match hyprdesk::filemanager::open_files(&g.apps, command) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        "desktop-context" if args.len() <= 2 => {
            let result = (|| -> anyhow::Result<()> {
                let config = config::lua::load_file(&config_path)
                    .map_err(anyhow::Error::msg)?
                    .config;
                let preferences = hyprdesk::desktop_context::preferences(&config.general);
                match args.get(1).map(String::as_str) {
                    None => println!("{}", serde_json::to_string_pretty(&preferences)?),
                    Some("--publish") => hyprdesk::desktop_context::publish(
                        &hyprdesk_theme_client::desktop::published_path(),
                        &preferences,
                    )?,
                    Some(other) => anyhow::bail!("desktop-context: {other}"),
                }
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        "browse" if args.len() <= 2 => {
            let path = args
                .get(1)
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
                .unwrap_or_else(|| "/".into());
            let apps = config::lua::load_settings_only(&config_path)
                .map(|c| c.general.apps)
                .unwrap_or_default();
            match hyprdesk::filemanager::browse(&apps, &path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Afficher dans le dossier (MLG-369) : le gestionnaire choisi, le
        // fichier sélectionné.
        "reveal" if args.len() == 2 => {
            let path = match std::fs::canonicalize(&args[1]) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!(
                        "{}",
                        hyprdesk::tr!("hyprdesk reveal : {a} : {e}", a = args[1], e = e)
                    );
                    return ExitCode::FAILURE;
                }
            };
            let apps = config::lua::load_settings_only(&config_path)
                .map(|c| c.general.apps)
                .unwrap_or_default();
            match hyprdesk::filemanager::reveal(&apps, &path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        // Index de fichiers : démon + client (recherche :f du lanceur).
        "index" => index_cli(&args[1..]),
        // Sauvegarde des données (restic) : service du cœur (MLG-374).
        "backup" => backup_cli(&config_path, &args[1..]),
        other => match control::Command::parse(&args.join(" ")) {
            Some(c) => match control::send(c) {
                Ok(r) => {
                    if !r.is_empty() && r != "ok" {
                        println!("{r}");
                    }
                    ExitCode::SUCCESS
                }
                // Bureau arrêté : la fenêtre des Réglages s'ouvre sans lui.
                Err(_) if matches!(other, "settings" | "toggle-settings") => {
                    reglages(config_path, &args[1..])
                }
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("hyprdesk : {e}", e = e));
                    ExitCode::FAILURE
                }
            },
            None => {
                eprintln!(
                    "{}\n\n{}",
                    hyprdesk::tr!("commande inconnue : {other}", other = other),
                    i18n::tr_lines(USAGE)
                );
                ExitCode::from(2)
            }
        },
    }
}

/// Nom de touche xkb plausible (`Up`, `Return`, `f`, `XF86AudioPlay`).
fn valid_key(k: &str) -> bool {
    !k.is_empty() && k.len() <= 32 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
