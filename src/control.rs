//! Socket de commande : `hyprdesk toggle` (le client) parle au démon par
//! `$XDG_RUNTIME_DIR/hypr/<instance>/hyprdesk.sock`, une ligne par requête.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Show,
    Hide,
    /// `launcher-only` : fenêtres laissées en place, le lanceur (dock)
    /// accessible sous elles ; les fenêtres en mosaïque lui laissent la place.
    LauncherOnly,
    /// launcher-only, ou no-desktop s'il y est déjà (raccourci `keys.launcher`).
    ToggleLauncher,
    /// Mode suivant : no-desktop → launcher-only → full-desktop → no-desktop.
    Cycle,
    Reload,
    Status,
    /// Oublie les places de fenêtres choisies (plein bureau).
    ForgetWindowPlaces,
    /// Une remise par défaut vient d'avoir lieu (`defaults <composant|all>`) :
    /// état mémorisé et configuration relus.
    Defaults(String),
    /// Mire plein écran des couleurs sur tous les écrans (ouvre ou ferme).
    ColorTest,
    /// Accord de deux écrans d'après une photo (`screen-match`) : vide, ouvre
    /// ou ferme ; `<référence> <autre>`, cette paire ; `off`, ferme.
    ScreenMatch(String),
    /// Repères des écrans (Réglages → Écrans → Identifier) : `true` les
    /// montre ou les retire, `false` les retire (`identify off`).
    Identify(bool),
    /// Ce que le programme des Réglages montre du bureau en marche (JSON,
    /// `ui::reglages::Etat`, MLG-798).
    SettingsState,
    /// Éteint tous les écrans, la machine reste allumée ; un changement de
    /// volume les rallume (`idle_wake_volume`).
    ScreensOff,
    Quit,
    /// Relance le démon (par son superviseur, sinon par un remplaçant).
    Restart,
    /// Arbre d'accessibilité des surfaces, en texte (`a11y dump`, HIG ACC-01).
    A11yDump,
    /// Ouvre l'écran Réglages sur un paquet (`desktop`, `screens`, `fond`…),
    /// sans changer le mode du bureau.
    Settings(String),
    /// Ouvre les Réglages, ou les referme s'ils sont déjà ouverts sur cet
    /// écran (raccourci `keys.settings`).
    ToggleSettings,
    /// Le clavier va à une surface du shell (raccourcis `keys.focus_*`) :
    /// `bar`, `dock`, `notifications` ou `settings`. La surface s'ouvre s'il
    /// le faut et prend le clavier ; rien ne se referme, le mode ne change pas.
    Focus(String),
    /// Ouvre la boîte « Forcer à quitter », ou la referme (raccourci
    /// `keys.force_quit`, HIG ENT-10).
    ForceQuit,
    /// Carte des îlots de fenêtres : ouvre, ou referme (Kinesis, MLG-894).
    Islands,
    /// Coup d'œil (MLG-362) : aperçu du premier chemin, les suivants en
    /// voisins (chemins absolus).
    QuickLook(Vec<String>),
    /// Bascule l'accès clavier complet (raccourci `keys.keyboard_access`,
    /// HIG ENT-01) et l'annonce à l'écran.
    KeyboardAccess,
    /// Ouvre le menu d'un module de la barre (type : volume, clock, reseau, tray…).
    Menu(String),
    /// Ouvre ou referme l'assistant (tiroir LYRA, ou sa fenêtre).
    Assistant,
    /// Ouvre les réglages sur la visite guidée.
    Tour,
    /// Ouvre l'assistant de configuration.
    Wizard,
    /// Ouvre ou referme le lanceur avec recherche.
    Search,
    /// Ouvre ou referme la recherche de fichiers (loupe du dock, mode `:f`).
    Files,
    /// Ouvre la recherche sur l'historique du presse-papiers (`:clip`).
    Clipboard,
    /// Visualiseur de caractères et emoji (MLG-365) : le lanceur en mode `:e`.
    Characters,
    /// Ouvre ou referme la grille des applications (plein écran).
    Apps,
    /// Vue d'ensemble des fenêtres (plugin de Hyprland, sinon le sélecteur).
    Overview,
    /// Ancre la fenêtre active (MLG-633) : `window snap <touche>`.
    Snap(crate::window_snap::Key),
    /// Rangement de l'écran actif : `layout next|prev|<nom>`.
    Layout(String),
    /// Univers des workspaces de l'écran actif : `universe next|prev|<nom>`.
    Universe(String),
    /// Workspaces de l'écran actif : `workspaces <n>|+1|-1`.
    Workspaces(String),
    /// Exposé (MLG-363) : les fenêtres de l'espace en vignettes ; `true` :
    /// tous les espaces.
    Expose(bool),
    /// Notifications de hyprdesk : `dnd [on [1h|soir] | off]`, `focus <mode>
    /// [1h|soir]`, `focus off` (modes Concentration, MLG-479), `clear`.
    Notifications(String),
    /// Demande à LYRA (titre de la conversation, texte), affichée aussitôt.
    Ask(String, String),
    /// Sélecteur de fenêtres : ouvre, ou fenêtre suivante (`true` : précédente).
    Switch(bool),
    /// Affichage à l'écran après une touche (`kind value muted`), envoyé par
    /// `hyprdesk osd` une fois l'action faite.
    Osd(String),
    /// Un problème à montrer (texte libre, sur plusieurs lignes) : soumis à
    /// l'assistant LYRA s'il est là (une conversation à lui, signalée par
    /// une notification), sinon une fenêtre de détail copiable.
    Problem(String),
    /// Le même, demandé explicitement (« Voir le problème… ») : la
    /// conversation s'affiche aussitôt.
    ProblemShow(String),
    /// Trousseau myMFA : `unlock` (carte de déverrouillage), `lock`.
    Mymfa(String),
    /// Panorama des écrans bandeau : `toggle`, `show`, `hide`, `page <n|id>`,
    /// `detect` (MLG-164).
    Panorama(String),
    /// HyprFiles demande ce qui est sous le pointeur pour des éléments lâchés
    /// hors de sa fenêtre (MLG-515) : la suite de la ligne `drop-query`,
    /// lue par `hyprdesk_files::bridge::parse_query`. L'interface répond
    /// par `answer_drop`.
    DropQuery(String),
    /// HyprFiles : icône d'éléments glissés hors de sa fenêtre, à dessiner
    /// au-dessus de tout (`drag-ghost show <uri>…` / `hide`, MLG-515).
    DragGhost(String),
    /// HyprFiles : ses éléments choisis, pour l'aperçu du Panorama
    /// (`files-selection <total> <uri>…`, MLG-735).
    FilesSelection(String),
}

/// Réponse de l'interface à la `drop-query` en cours.
static DROP_REPLY: Mutex<Option<tokio::sync::oneshot::Sender<String>>> = Mutex::new(None);
/// Une `drop-query` à la fois : la réponse va à la bonne connexion.
static DROP_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// L'interface répond à la `drop-query` en cours (`bridge::reply_line`).
pub fn answer_drop(line: String) {
    if let Some(tx) = DROP_REPLY.lock().ok().and_then(|mut g| g.take()) {
        let _ = tx.send(line);
    }
}

static STATE_REPLIES: Mutex<Vec<tokio::sync::oneshot::Sender<String>>> = Mutex::new(Vec::new());

/// L'interface répond aux `settings-state` en attente.
pub fn answer_state(json: &str) {
    if let Ok(mut g) = STATE_REPLIES.lock() {
        for tx in g.drain(..) {
            let _ = tx.send(json.to_string());
        }
    }
}

impl Command {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "toggle" => Command::Toggle,
            "show" | "full-desktop" => Command::Show,
            "hide" | "no-desktop" => Command::Hide,
            "launcher-only" | "controls" => Command::LauncherOnly,
            "cycle" => Command::Cycle,
            "toggle-launcher" => Command::ToggleLauncher,
            "reload" => Command::Reload,
            "status" => Command::Status,
            "a11y dump" | "a11y-dump" => Command::A11yDump,
            "forget-window-places" => Command::ForgetWindowPlaces,
            "color-test" => Command::ColorTest,
            "screen-match" => Command::ScreenMatch(String::new()),
            m if m.starts_with("screen-match ") => Command::ScreenMatch(m[13..].trim().to_string()),
            "identify" => Command::Identify(true),
            "identify off" => Command::Identify(false),
            "settings-state" => Command::SettingsState,
            "screens-off" => Command::ScreensOff,
            "quit" => Command::Quit,
            "restart" => Command::Restart,
            "assistant" => Command::Assistant,
            "tour" => Command::Tour,
            "wizard" => Command::Wizard,
            "search" => Command::Search,
            // `find` depuis la ligne de commande (`hyprdesk files` ouvre
            // HyprFiles, MLG-441) ; `files` reste accepté sur le socket.
            "find" | "files" => Command::Files,
            "clipboard" | "clip" => Command::Clipboard,
            "characters" | "chars" | "emoji" => Command::Characters,
            "apps" => Command::Apps,
            "overview" => Command::Overview,
            m if m.starts_with("window snap ") => {
                Command::Snap(crate::window_snap::Key::parse(&m[12..])?)
            }
            m if m.starts_with("layout ") => {
                let v = m[7..].trim();
                let known = matches!(v, "next" | "prev") || crate::tiling::valid_name(v);
                Command::Layout(known.then(|| v.to_string())?)
            }
            m if m.starts_with("universe ") => {
                let v = m[9..].trim();
                let known =
                    matches!(v, "next" | "prev") || crate::univers::Shape::parse(v).is_some();
                Command::Universe(known.then(|| v.to_string())?)
            }
            m if m.starts_with("workspaces ") => {
                let v = m[11..].trim();
                v.parse::<i32>().ok()?;
                Command::Workspaces(v.to_string())
            }
            "expose" => Command::Expose(false),
            "expose all" => Command::Expose(true),
            "switch" | "switch next" => Command::Switch(false),
            "switch prev" | "switch-prev" => Command::Switch(true),
            "settings" => Command::Settings("desktop".into()),
            "toggle-settings" => Command::ToggleSettings,
            m if m.starts_with("focus ") && m.len() > 6 => {
                Command::Focus(m[6..].trim().to_string())
            }
            "force-quit" => Command::ForceQuit,
            "islands" => Command::Islands,
            // Les chemins voyagent en tableau JSON : une requête tient sur une ligne.
            m if m.starts_with("quicklook ") => {
                let paths: Vec<String> = serde_json::from_str(&m[10..]).ok()?;
                if paths.is_empty() {
                    return None;
                }
                Command::QuickLook(paths)
            }
            "keyboard-access" => Command::KeyboardAccess,
            m if m.starts_with("settings ") => Command::Settings(m[9..].trim().to_string()),
            m if m.starts_with("menu ") && m.len() > 5 => Command::Menu(m[5..].trim().to_string()),
            m if m.starts_with("osd-show ") => Command::Osd(m[9..].trim().to_string()),
            // Une requête tient sur une ligne : le texte voyage en chaîne JSON.
            m if m.starts_with("problem ") => Command::Problem(serde_json::from_str(&m[8..]).ok()?),
            m if m.starts_with("ask ") => {
                let (origin, text): (String, String) = serde_json::from_str(&m[4..]).ok()?;
                Command::Ask(origin, text)
            }
            m if m.starts_with("notifications ") => {
                Command::Notifications(m[14..].trim().to_string())
            }
            m if m.starts_with("mymfa ") => Command::Mymfa(m[6..].trim().to_string()),
            m if m.starts_with("defaults ") => Command::Defaults(m[9..].trim().to_string()),
            "panorama" => Command::Panorama("toggle".into()),
            m if m.starts_with("panorama ") => Command::Panorama(m[9..].trim().to_string()),
            m if m.starts_with("drop-query ") => Command::DropQuery(m[11..].trim().to_string()),
            m if m.starts_with("files-selection ") => {
                Command::FilesSelection(m[16..].trim().to_string())
            }
            m if m.starts_with("drag-ghost ") => Command::DragGhost(m[11..].trim().to_string()),
            m if m.starts_with("problem-show ") => {
                Command::ProblemShow(serde_json::from_str(&m[13..]).ok()?)
            }
            _ => return None,
        })
    }

    pub fn to_line(&self) -> String {
        match self {
            Command::Menu(m) => format!("menu {m}"),
            Command::Focus(t) => format!("focus {t}"),
            Command::Snap(k) => format!("window snap {}", k.name()),
            Command::Settings(p) => format!("settings {p}"),
            Command::Osd(l) => format!("osd-show {l}"),
            Command::Problem(t) => format!(
                "problem {}",
                serde_json::to_string(t).unwrap_or_else(|_| "\"\"".into())
            ),
            Command::Notifications(a) => format!("notifications {a}"),
            Command::QuickLook(p) => format!(
                "quicklook {}",
                serde_json::to_string(p).unwrap_or_else(|_| "[]".into())
            ),
            Command::Mymfa(a) => format!("mymfa {a}"),
            Command::Layout(a) => format!("layout {a}"),
            Command::Universe(a) => format!("universe {a}"),
            Command::Workspaces(a) => format!("workspaces {a}"),
            Command::Defaults(a) => format!("defaults {a}"),
            Command::Panorama(a) => format!("panorama {a}"),
            Command::ScreenMatch(a) => format!("screen-match {a}").trim_end().to_string(),
            Command::DropQuery(q) => format!("drop-query {q}"),
            Command::DragGhost(q) => format!("drag-ghost {q}"),
            Command::FilesSelection(q) => format!("files-selection {q}"),
            Command::Ask(o, t) => format!(
                "ask {}",
                serde_json::to_string(&(o, t)).unwrap_or_else(|_| "[\"\",\"\"]".into())
            ),
            Command::ProblemShow(t) => format!(
                "problem-show {}",
                serde_json::to_string(t).unwrap_or_else(|_| "\"\"".into())
            ),
            c => c.as_str().to_string(),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Command::Toggle => "toggle",
            Command::Show => "show",
            Command::Hide => "hide",
            Command::LauncherOnly => "launcher-only",
            Command::Cycle => "cycle",
            Command::ToggleLauncher => "toggle-launcher",
            Command::Reload => "reload",
            Command::Status => "status",
            Command::A11yDump => "a11y dump",
            Command::ForgetWindowPlaces => "forget-window-places",
            Command::Defaults(_) => "defaults",
            Command::ColorTest => "color-test",
            Command::ScreenMatch(_) => "screen-match",
            Command::Identify(true) => "identify",
            Command::Identify(false) => "identify off",
            Command::SettingsState => "settings-state",
            Command::ScreensOff => "screens-off",
            Command::Quit => "quit",
            Command::Restart => "restart",
            Command::Settings(_) => "settings",
            Command::ToggleSettings => "toggle-settings",
            Command::Focus(_) => "focus",
            Command::ForceQuit => "force-quit",
            Command::Islands => "islands",
            Command::QuickLook(_) => "quicklook",
            Command::KeyboardAccess => "keyboard-access",
            Command::Menu(_) => "menu",
            Command::Assistant => "assistant",
            Command::Tour => "tour",
            Command::Wizard => "wizard",
            Command::Search => "search",
            Command::Files => "find",
            Command::Clipboard => "clipboard",
            Command::Characters => "characters",
            Command::Apps => "apps",
            Command::Overview => "overview",
            Command::Snap(_) => "window snap",
            Command::Layout(_) => "layout",
            Command::Universe(_) => "universe",
            Command::Workspaces(_) => "workspaces",
            Command::Expose(false) => "expose",
            Command::Expose(true) => "expose all",
            Command::Notifications(_) => "notifications",
            Command::Ask(..) => "ask",
            Command::Switch(false) => "switch",
            Command::Switch(true) => "switch prev",
            Command::Osd(_) => "osd-show",
            Command::Problem(_) => "problem",
            Command::ProblemShow(_) => "problem-show",
            Command::Mymfa(_) => "mymfa",
            Command::Panorama(_) => "panorama",
            Command::DropQuery(_) => "drop-query",
            Command::DragGhost(_) => "drag-ghost",
            Command::FilesSelection(_) => "files-selection",
        }
    }
}

/// Raison de l'arrêt demandé (commande `quit` et son expéditeur, signal) ;
/// sans raison, la fin de la boucle d'affichage est une erreur.
pub static EXIT_REASON: Mutex<Option<String>> = Mutex::new(None);

/// Code de sortie de `hyprdesk quit` : le superviseur ([`crate::superviseur`])
/// ne relance pas, alors qu'il relance tout le reste.
pub const QUIT_EXIT: u8 = 75;

/// Code de sortie de `hyprdesk restart` : relancé aussitôt, sans compter pour
/// un plantage.
pub const RESTART_EXIT: u8 = 76;

/// Code de sortie demandé par une commande ; 0 pour un signal.
pub static EXIT_CODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_exit_reason(r: String) {
    if let Ok(mut e) = EXIT_REASON.lock() {
        e.get_or_insert(r);
    }
}

/// Programme à l'autre bout de la socket (pid et ligne de commande).
fn peer(stream: &tokio::net::UnixStream) -> String {
    let Some(pid) = stream.peer_cred().ok().and_then(|c| c.pid()) else {
        return crate::i18n::tr("expéditeur inconnu").to_string();
    };
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|b| {
            b.split(|c| *c == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    if cmd.is_empty() {
        format!("pid {pid}")
    } else {
        format!("{cmd} (pid {pid})")
    }
}

/// Résumé lisible de l'état du démon, tenu à jour par l'UI pour `status`.
pub static STATUS: Mutex<String> = Mutex::new(String::new());

pub fn set_status(s: String) {
    if let Ok(mut g) = STATUS.lock() {
        *g = s;
    }
}

pub fn socket_path() -> anyhow::Result<PathBuf> {
    Ok(hyprpanel_core::ipc::instance_dir()?.join("hyprdesk.sock"))
}

/// Client : envoie une commande et rend la réponse du démon.
pub fn send(cmd: Command) -> anyhow::Result<String> {
    let path = socket_path()?;
    let mut s = StdUnixStream::connect(&path).map_err(|e| {
        anyhow::anyhow!(
            "{}",
            crate::tr!(
                "démon hyprdesk injoignable ({path}) : {e} — est-il lancé ?",
                path = path.display(),
                e = e
            )
        )
    })?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(format!("{}\n", cmd.to_line()).as_bytes())?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out.trim().to_string())
}

/// Taille maximale d'une commande (une ligne) : assez pour un rapport de
/// problème avec la fin d'un journal (`Problem`, `Ask`), bornée quand même.
pub const MAX_LINE: usize = 256 * 1024;

/// Serveur : flux des commandes reçues. `status` est servi sans passer par l'UI.
pub fn server_stream() -> impl Stream<Item = Command> {
    iced::stream::channel(
        16,
        async move |out: iced::futures::channel::mpsc::Sender<Command>| {
            let path = match socket_path() {
                Ok(p) => p,
                Err(e) => {
                    tracing::error!("{}", crate::tr!("socket de commande : {e}", e = e));
                    return;
                }
            };
            // Une socket orpheline (démon précédent tué) empêche le bind.
            let _ = std::fs::remove_file(&path);
            let listener = match UnixListener::bind(&path) {
                Ok(l) => l,
                Err(e) => {
                    tracing::error!(
                        "{}",
                        crate::tr!("écoute sur {p0} : {e}", p0 = path.display(), e = e)
                    );
                    return;
                }
            };
            tracing::info!("{}", crate::tr!("commandes sur {p0}", p0 = path.display()));
            let connections = std::sync::Arc::new(tokio::sync::Semaphore::new(32));
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let Ok(permit) = connections.clone().try_acquire_owned() else {
                    continue;
                };
                let mut out = out.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let from = peer(&stream);
                    let (r, mut w) = stream.into_split();
                    let mut line = String::new();
                    let mut reader = BufReader::new(r.take(MAX_LINE as u64 + 1));
                    let read =
                        tokio::time::timeout(Duration::from_secs(2), reader.read_line(&mut line))
                            .await;
                    if !matches!(read, Ok(Ok(1..))) {
                        return;
                    }
                    // Trop longue : dit à l'expéditeur, plutôt que de couper sans réponse.
                    let too_long = line.len() > MAX_LINE;
                    if !too_long && !line.ends_with('\n') {
                        return;
                    }
                    let reply = match (too_long, Command::parse(&line)) {
                        (true, _) => {
                            crate::tr!("commande trop longue ({n} octets au plus)", n = MAX_LINE)
                        }
                        (false, c) => match c {
                            Some(Command::Status) => {
                                STATUS.lock().map(|s| s.clone()).unwrap_or_default()
                            }
                            // L'interface calcule l'arbre, puis le texte est
                            // lu ici : attente prête avant l'envoi.
                            Some(Command::A11yDump) => {
                                let done = crate::a11y::dumped().notified();
                                tokio::pin!(done);
                                done.as_mut().enable();
                                match tokio::time::timeout(
                                    Duration::from_secs(2),
                                    out.send(Command::A11yDump),
                                )
                                .await
                                {
                                    // Sans réponse de l'interface, pas d'arbre
                                    // ancien présenté comme juste.
                                    Ok(Ok(())) => {
                                        match tokio::time::timeout(Duration::from_secs(2), done)
                                            .await
                                        {
                                            Ok(()) => crate::a11y::dump(),
                                            Err(_) => crate::i18n::tr("démon occupé").to_string(),
                                        }
                                    }
                                    _ => crate::i18n::tr("démon occupé").to_string(),
                                }
                            }
                            Some(Command::SettingsState) => {
                                let (tx, rx) = tokio::sync::oneshot::channel();
                                if let Ok(mut g) = STATE_REPLIES.lock() {
                                    g.push(tx);
                                }
                                let asked = tokio::time::timeout(
                                    Duration::from_secs(2),
                                    out.send(Command::SettingsState),
                                );
                                match asked.await {
                                    Ok(Ok(())) => tokio::time::timeout(Duration::from_secs(2), rx)
                                        .await
                                        .ok()
                                        .and_then(Result::ok)
                                        .unwrap_or_default(),
                                    _ => String::new(),
                                }
                            }
                            // Dépôt venu de HyprFiles : l'interface sait ce
                            // qui est sous le pointeur, sa réponse est attendue.
                            Some(c @ Command::DropQuery(_)) => {
                                let _turn = DROP_TURN.lock().await;
                                let (tx, rx) = tokio::sync::oneshot::channel();
                                if let Ok(mut g) = DROP_REPLY.lock() {
                                    *g = Some(tx);
                                }
                                match tokio::time::timeout(Duration::from_secs(2), out.send(c))
                                    .await
                                {
                                    Ok(Ok(())) => {
                                        match tokio::time::timeout(Duration::from_millis(2500), rx)
                                            .await
                                        {
                                            Ok(Ok(reply)) => reply,
                                            _ => "none".to_string(),
                                        }
                                    }
                                    _ => "none".to_string(),
                                }
                            }
                            // Sans superviseur, un remplaçant prend la relève et
                            // demande lui-même l'arrêt.
                            Some(Command::Restart) if !crate::superviseur::présent() => {
                                match crate::render::start_replacement() {
                                    Ok(()) => "ok".to_string(),
                                    Err(e) => e.to_string(),
                                }
                            }
                            Some(c) => {
                                // L'arrêt est toujours tracé, avec son expéditeur.
                                if matches!(c, Command::Quit | Command::Restart) {
                                    let why = crate::tr!(
                                        "commande « {c} » de {from}",
                                        c = c.as_str(),
                                        from = from
                                    );
                                    tracing::warn!(
                                        "{}",
                                        crate::tr!("arrêt demandé : {why}", why = why)
                                    );
                                    set_exit_reason(why);
                                    let code = if c == Command::Restart {
                                        RESTART_EXIT
                                    } else {
                                        QUIT_EXIT
                                    };
                                    EXIT_CODE.store(code, std::sync::atomic::Ordering::Relaxed);
                                    crate::gel::borner_arrêt();
                                } else {
                                    tracing::debug!("commande « {} » de {from}", c.as_str());
                                }
                                match tokio::time::timeout(Duration::from_secs(2), out.send(c))
                                    .await
                                {
                                    Ok(Ok(())) => "ok".to_string(),
                                    _ => crate::i18n::tr("démon occupé").to_string(),
                                }
                            }
                            None => crate::tr!("commande inconnue : {p0}", p0 = line.trim()),
                        },
                    };
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        w.write_all(format!("{reply}\n").as_bytes()),
                    )
                    .await;
                });
            }
        },
    )
}

/// SIGTERM (systemctl stop) ou SIGINT (Ctrl-C) : quitter proprement, comme
/// `hyprdesk quit` (fenêtres rendues, raccourcis retirés).
pub fn signal_stream() -> impl Stream<Item = Command> {
    iced::stream::channel(
        1,
        async move |mut out: iced::futures::channel::mpsc::Sender<Command>| {
            use tokio::signal::unix::{SignalKind, signal};
            let (Ok(mut term), Ok(mut int)) = (
                signal(SignalKind::terminate()),
                signal(SignalKind::interrupt()),
            ) else {
                tracing::warn!(
                    "{}",
                    crate::tr!("signaux indisponibles : arrêt propre sur SIGTERM désactivé")
                );
                return;
            };
            tokio::select! {
                _ = term.recv() => {
                    tracing::info!("{}", crate::tr!("SIGTERM : arrêt propre"));
                    set_exit_reason("SIGTERM".into());
                }
                _ = int.recv() => {
                    tracing::info!("{}", crate::tr!("SIGINT : arrêt propre"));
                    set_exit_reason("SIGINT".into());
                }
            }
            crate::gel::borner_arrêt();
            let _ = out.send(Command::Quit).await;
            // Le démon quitte ; ne plus rien émettre.
            std::future::pending::<()>().await;
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_des_commandes() {
        for c in [
            Command::Toggle,
            Command::Show,
            Command::Hide,
            Command::Reload,
            Command::Status,
            Command::A11yDump,
            Command::Quit,
            Command::Restart,
            Command::Settings("desktop".into()),
            Command::Settings("fond".into()),
            Command::ToggleSettings,
            Command::Focus("dock".into()),
            Command::ForceQuit,
            Command::Islands,
            Command::KeyboardAccess,
            Command::LauncherOnly,
            Command::ToggleLauncher,
            Command::Cycle,
            Command::Tour,
            Command::Identify(true),
            Command::Identify(false),
            Command::ScreenMatch(String::new()),
            Command::ScreenMatch("DP-1 DP-2".into()),
            Command::SettingsState,
            Command::Wizard,
            Command::Layout("next".into()),
            Command::Universe("globe".into()),
            Command::Workspaces("+1".into()),
            Command::Expose(false),
            Command::Expose(true),
            Command::Characters,
            Command::Files,
        ] {
            assert_eq!(
                Command::parse(&format!("{}\n", c.to_line())),
                Some(c.clone())
            );
        }
        assert_eq!(Command::parse("nope"), None);
        // HIG ENT-02 : quatre surfaces, et rien d'autre.
        assert_eq!(
            Command::parse("focus bar\n"),
            Some(Command::Focus("bar".into()))
        );
        assert_eq!(Command::parse("focus"), None);
        // HIG ENT-10 : la boîte « Forcer à quitter ».
        assert_eq!(Command::parse("force-quit\n"), Some(Command::ForceQuit));
        assert_eq!(Command::parse("force-quit apps\n"), None);
        // Coup d'œil : chemins en JSON, espaces et retours compris.
        let q = Command::QuickLook(vec!["/a b/c.png".into(), "/d\ne".into()]);
        assert_eq!(Command::parse(&q.to_line()), Some(q));
        assert_eq!(Command::parse("quicklook []"), None);
        assert_eq!(Command::parse("quicklook /a"), None);
        // Recherche de fichiers : `find` à la ligne de commande, `files`
        // gardé sur le socket (MLG-441 a pris `hyprdesk files`).
        assert_eq!(Command::Files.to_line().trim(), "find");
        assert_eq!(Command::parse("files\n"), Some(Command::Files));
        assert_eq!(
            Command::parse("menu network"),
            Some(Command::Menu("network".into()))
        );
    }

    #[test]
    fn rapport_long_transmis() {
        // Rapport d'une mise à jour ratée : fin du journal, bien plus que
        // l'ancienne limite de 1 Kio ; une seule ligne, sous MAX_LINE.
        let report =
            "Fin du journal :\n".to_string() + &"==> Making package: brave-bin\n".repeat(150);
        let line = Command::ProblemShow(report.clone()).to_line();
        assert!(line.len() > 1024 && line.len() < MAX_LINE && !line.contains('\n'));
        assert_eq!(
            Command::parse(&format!("{line}\n")),
            Some(Command::ProblemShow(report))
        );
    }
}
