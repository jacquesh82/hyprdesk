//! Un terminal : l'écran, son analyseur et son pseudo-terminal. Un panneau
//! en montre un ; un onglet en tient un ou plusieurs (MLG-452).

use crate::composition::Saved;
use crate::config::Profile;
use crate::request::Request;
use crate::tint::Tint;
use hyprterm_pty::{Pty, Size, Spawn};
use hyprterm_view::GridSize;
use hyprterm_vt::screen::ScreenEvent;
use hyprterm_vt::{Parser, Screen};
use iced::futures::{SinkExt, Stream};
use iced::stream;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;

pub type TermId = u64;

/// Attente maximale avant de transmettre la sortie du programme (un écran
/// rafraîchi au plus ~120 fois par seconde pendant un flux, comme le
/// `repaint_delay` de kitty).
const REPAINT_DELAY: std::time::Duration = std::time::Duration::from_millis(8);

/// Taille maximale d'un lot de sortie.
const MAX_BATCH: usize = 4 << 20;

/// Lecteurs des pseudo-terminaux, repris chacun une fois par son abonnement.
static READERS: Mutex<Option<HashMap<TermId, File>>> = Mutex::new(None);

/// Ce que la sortie du programme demande à l'application.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Title,
    Bell,
    /// OSC 52 : texte à copier (`true` : sélection primaire).
    Copy(String, bool),
    /// OSC 133 ; C : le shell lance cette ligne de commande (vide s'il ne
    /// la donne pas).
    Command(String),
    /// OSC 133 ; D : la commande est finie, avec ce code de sortie.
    Finished(Option<i32>),
    /// Le shell a annoncé un autre dossier.
    Cwd,
    /// Un programme attend un mot de passe (`true`), ou ne l'attend plus.
    Password(bool),
}

/// Ce qu'on a demandé en ouvrant un terminal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Origin {
    /// Programme de la demande ; vide : celui du profil, sinon le shell.
    pub command: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub hold: bool,
}

pub struct Term {
    pub id: TermId,
    pub screen: Screen,
    parser: Parser,
    pty: Option<Pty>,
    /// Programme à lancer dès que la grille est mesurée (première taille).
    pending: Option<Spawn>,
    /// Frappe arrivée avant le lancement du programme, transmise ensuite
    /// (comme le tampon d'un terminal : rien de perdu).
    queued: Vec<u8>,
    /// Titre posé par le programme (vide : aucun).
    pub title: String,
    pub hold: bool,
    pub exited: bool,
    /// Profil du terminal (son nom dans les réglages).
    pub profile: String,
    /// Teinte choisie dans le menu de l'onglet.
    pub tint: Option<Tint>,
    /// Ce qui a été demandé à son ouverture, pour les compositions.
    pub origin: Origin,
    /// Un programme attend un mot de passe.
    pub password: bool,
    /// Dossier annoncé par le shell (OSC 7).
    osc7: Option<PathBuf>,
    /// Morceaux d'un OSC 52 trop long, en attente de la fin.
    osc52_pending: String,
}

/// Programme d'une demande : la commande, le dossier, l'environnement du
/// lanceur quand il est transmis (serveur unique). `integrate` : charger
/// l'intégration dans le shell de connexion (MLG-574).
pub fn spawn_spec(req: &Request, cwd: Option<PathBuf>, integrate: bool) -> Spawn {
    let (program, rest) = match req.args.command.split_first() {
        Some((p, r)) => (Some(p.into()), r.to_vec()),
        None => (None, Vec::new()),
    };
    let ours = crate::env::vars();
    let stale = |k: &OsString| {
        k.to_str()
            .is_some_and(|k| k.starts_with("KITTY_") || k == "WINDOWID" || k == "VTE_VERSION")
            || ours.iter().any(|(o, _)| o == k)
    };
    let (env, env_remove) = if req.env.is_empty() {
        (ours.clone(), crate::env::removed())
    } else {
        // L'environnement du lanceur remplace celui du serveur.
        let mut env: Vec<_> = req.env.iter().filter(|(k, _)| !stale(k)).cloned().collect();
        let keep: std::collections::HashSet<&OsString> = env.iter().map(|(k, _)| k).collect();
        let remove = std::env::vars_os()
            .map(|(k, _)| k)
            .filter(|k| !keep.contains(k))
            .collect();
        env.extend(ours.iter().cloned());
        (env, remove)
    };
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut spec = Spawn {
        login: program.is_none(),
        program,
        args: rest,
        cwd: req
            .args
            .working_directory
            .clone()
            .or(cwd)
            .or_else(|| req.cwd.clone()),
        env,
        env_remove,
        size: Size {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        },
    };
    #[cfg(unix)]
    if integrate {
        crate::integration::apply(&mut spec, &hyprterm_pty::user_shell(), crate::ipc::folder());
    }
    #[cfg(not(unix))]
    let _ = integrate;
    spec
}

impl Term {
    pub fn new(
        id: TermId,
        spec: Spawn,
        profile: &Profile,
        command: Vec<OsString>,
        hold: bool,
    ) -> Term {
        let origin = Origin {
            command,
            cwd: spec.cwd.clone(),
            hold,
        };
        let osc7 = if cfg!(windows) {
            spec.cwd.clone()
        } else {
            None
        };
        Term {
            id,
            screen: {
                let mut s = Screen::new(24, 80, profile.scrollback);
                // Images transmises par fichier ou mémoire partagée.
                s.set_graphics_io(hyprterm_vt::graphics::io::system());
                s
            },
            parser: Parser::new(),
            pty: None,
            pending: Some(spec),
            queued: Vec::new(),
            title: String::new(),
            hold: hold || profile.hold,
            exited: false,
            profile: profile.name.clone(),
            tint: None,
            origin,
            password: false,
            osc7,
            osc52_pending: String::new(),
        }
    }

    /// Le programme tourne (sa sortie est à lire).
    pub fn started(&self) -> bool {
        self.pty.is_some()
    }

    /// Titre à montrer : celui du programme, sinon le nom de ce qui a la
    /// main, sinon « Terminal ».
    pub fn label(&self) -> String {
        let t = self.title.trim();
        if !t.is_empty() {
            return t.to_owned();
        }
        self.pty
            .as_ref()
            .and_then(|p| p.foreground().ok())
            .and_then(|f| f.name)
            .unwrap_or_else(|| hyprdesk_i18n::tr("Terminal").to_owned())
    }

    fn spawn(&mut self, mut spec: Spawn, size: Size) {
        spec.size = size;
        match Pty::spawn(&spec) {
            Ok(p) => {
                if let Ok(r) = p.reader() {
                    READERS
                        .lock()
                        .unwrap()
                        .get_or_insert_with(HashMap::new)
                        .insert(self.id, r);
                }
                self.pty = Some(p);
                let queued = std::mem::take(&mut self.queued);
                self.write(&queued);
            }
            Err(e) => {
                let msg =
                    hyprdesk_i18n::tr!("hyprterm : impossible de lancer le programme : {e}", e = e);
                self.parser
                    .feed(format!("{msg}\r\n").as_bytes(), &mut self.screen);
                self.exited = true;
                self.hold = true;
            }
        }
    }

    pub fn write(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        match &mut self.pty {
            Some(p) => {
                let _ = p.write_all(data);
            }
            None if self.pending.is_some() && self.queued.len() < 64 * 1024 => {
                self.queued.extend_from_slice(data);
            }
            None => {}
        }
    }

    /// Frappe ou collage : la vue revient en bas de l'historique.
    pub fn input(&mut self, data: &[u8]) {
        self.screen.scrolled_by = 0;
        self.write(data);
    }

    pub fn scroll(&mut self, n: i32) {
        let max = self.screen.history.count() as i64;
        self.screen.scrolled_by =
            (self.screen.scrolled_by as i64 + n as i64).clamp(0, max) as usize;
    }

    pub fn resize(&mut self, g: GridSize) {
        self.screen.cell_width = g.metrics.cell_width.round() as usize;
        self.screen.cell_height = g.metrics.cell_height.round() as usize;
        self.screen.resize(g.lines as usize, g.columns as usize);
        // Tout l'historique vient d'être recopié.
        crate::memoire::rendre();
        let size = Size {
            rows: g.lines,
            cols: g.columns,
            pixel_width: (g.columns as f32 * g.metrics.cell_width) as u16,
            pixel_height: (g.lines as f32 * g.metrics.cell_height) as u16,
        };
        if let Some(spec) = self.pending.take() {
            self.spawn(spec, size);
        } else if let Some(p) = &self.pty {
            let _ = p.resize(size);
        }
    }

    /// Sortie du programme : analysée, réponses renvoyées, effets rendus.
    pub fn output(&mut self, bytes: &[u8]) -> Vec<Effect> {
        let before = self.screen.history.count();
        self.parser.feed(bytes, &mut self.screen);
        // Historique effacé (`clear`, remise à zéro).
        if self.screen.history.count() + 500 < before {
            crate::memoire::rendre();
        }
        let reply = self.screen.take_response();
        self.write(&reply);
        let mut out = Vec::new();
        for ev in self.screen.take_events() {
            match ev {
                ScreenEvent::Title(t) => {
                    self.title = t;
                    out.push(Effect::Title);
                }
                ScreenEvent::Bell => out.push(Effect::Bell),
                ScreenEvent::Cwd(url) => {
                    if let Some(cwd) = path_of_url(&url) {
                        if self.osc7.as_ref() != Some(&cwd) {
                            out.push(Effect::Cwd);
                        }
                        self.osc7 = Some(cwd);
                    }
                }
                ScreenEvent::Clipboard { code: -52, payload } => {
                    // Morceau d'un long OSC 52 : la suite arrive.
                    let p = String::from_utf8_lossy(&payload);
                    self.osc52_pending
                        .push_str(p.split_once(';').map_or(&*p, |(_, d)| d));
                }
                ScreenEvent::Clipboard { code: 52, payload } => {
                    out.extend(self.osc52(&payload));
                }
                ScreenEvent::CommandStart { cmdline } => out.push(Effect::Command(cmdline)),
                ScreenEvent::CommandFinished { status } => {
                    out.push(Effect::Finished(status.trim().parse().ok()));
                }
                _ => {}
            }
        }
        let waiting = self.pty.as_ref().is_some_and(Pty::awaiting_password);
        if waiting != self.password {
            self.password = waiting;
            out.push(Effect::Password(waiting));
        }
        out
    }

    /// OSC 52 : écriture dans le presse-papiers ou la sélection primaire.
    /// Les lectures (`?`) sont refusées : un programme ne lit pas ce que
    /// l'utilisateur a copié.
    fn osc52(&mut self, payload: &[u8]) -> Vec<Effect> {
        use base64::Engine as _;
        let p = String::from_utf8_lossy(payload);
        let Some((targets, data)) = p.split_once(';') else {
            return Vec::new();
        };
        let data = std::mem::take(&mut self.osc52_pending) + data;
        if data == "?" {
            return Vec::new();
        }
        let Some(text) = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if targets.is_empty() || targets.contains('c') || targets.contains('s') {
            out.push(Effect::Copy(text.clone(), false));
        }
        if targets.contains('p') {
            out.push(Effect::Copy(text, true));
        }
        out
    }

    /// Dossier où ouvrir un terminal voisin : celui de ce qui a la main
    /// (`/proc`), sinon celui annoncé par le shell.
    pub fn cwd(&self) -> Option<PathBuf> {
        self.pty
            .as_ref()
            .and_then(|p| p.foreground().ok())
            .and_then(|f| f.cwd)
            .or_else(|| self.osc7.clone())
    }

    /// Ce qu'une composition garde de ce terminal. Son dossier est celui où
    /// il en est ; pour un programme demandé à l'ouverture, celui d'où il est
    /// parti (sa ligne de commande peut en dépendre).
    pub fn saved(&self) -> Saved {
        let text = |a: &OsString| a.to_str().map(str::to_owned);
        let command: Option<Vec<_>> = self.origin.command.iter().map(text).collect();
        let cwd = if self.origin.command.is_empty() {
            self.cwd().or_else(|| self.origin.cwd.clone())
        } else {
            self.origin.cwd.clone()
        };
        Saved {
            // Un chemin qui n'est pas du texte ne s'écrit pas en JSON.
            cwd: cwd.filter(|d| d.is_absolute() && d.to_str().is_some()),
            profile: Some(self.profile.clone()),
            command: command.unwrap_or_default(),
            hold: self.origin.hold,
            tint: self.tint,
            ..Saved::default()
        }
    }

    /// Son programme attend la première taille pour partir.
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// Dossier annoncé par le shell à sa dernière invite (OSC 7), sinon
    /// celui du programme au premier plan : le dossier d'où part une
    /// commande, même si elle en change (`cd`).
    pub fn prompt_cwd(&self) -> Option<PathBuf> {
        self.osc7.clone().or_else(|| self.cwd())
    }

    /// Programme lancé depuis le shell et qui tourne encore (fermer le
    /// terminal l'arrêterait) : son nom.
    pub fn running(&self) -> Option<String> {
        let p = self.pty.as_ref()?;
        if self.exited {
            return None;
        }
        let f = p.foreground().ok()?;
        (f.pgid as u32 != p.pid()).then(|| f.name.unwrap_or_else(|| "?".into()))
    }

    /// Le shell attend une commande : écran principal, souris libre, aucun
    /// programme lancé depuis lui (MLG-573 : la complétion ne s'offre que là).
    pub fn at_prompt(&self) -> bool {
        self.started()
            && !self.exited
            && self.screen.is_main_screen()
            && self.screen.modes.mouse_tracking == hyprterm_vt::screen::MouseTracking::None
            && self.running().is_none()
    }

    /// Ce qu'on tape ne s'affiche pas : un programme attend un mot de passe,
    /// ici ou au bout d'un ssh. L'invite du shell coupe aussi l'écho, mais
    /// montre elle-même ce qu'on tape.
    pub fn hides_input(&self) -> bool {
        self.password
            || (self.running().is_some()
                && self
                    .pty
                    .as_ref()
                    .and_then(|p| p.foreground().ok())
                    .is_some_and(|f| f.echo_off))
    }

    /// Ferme le pseudo-terminal et signale la fermeture à son programme.
    pub fn hangup(&mut self) {
        if let Some(p) = self.pty.take() {
            let _ = p.hangup();
        }
        if let Some(map) = READERS.lock().unwrap().as_mut() {
            map.remove(&self.id);
        }
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        self.hangup();
    }
}

/// `file://hôte/chemin` (OSC 7, OSC 8) → chemin, s'il est local.
pub fn path_of_url(url: &str) -> Option<PathBuf> {
    let rest = url
        .strip_prefix("file://")
        .or_else(|| url.strip_prefix("kitty-shell-cwd://"))?;
    let (host, path) = rest.split_at(rest.find('/')?);
    if cfg!(windows)
        && !host.is_empty()
        && !host.eq_ignore_ascii_case("localhost")
        && !std::env::var("COMPUTERNAME").is_ok_and(|name| name.eq_ignore_ascii_case(host))
    {
        return None;
    }
    let mut out = Vec::with_capacity(path.len());
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            let v = (h * 16 + l) as u8;
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(OsString::from_vec(out)))
    }
    #[cfg(windows)]
    {
        let path = std::str::from_utf8(&out).ok()?.strip_prefix('/')?;
        if !matches!(path.as_bytes(), [b'A'..=b'Z' | b'a'..=b'z', b':', b'/', ..])
            || path.contains(['\0', '\\'])
        {
            return None;
        }
        Some(PathBuf::from(path))
    }
}

/// Sortie d'un terminal, lue dans un fil à part.
pub fn output(id: &TermId) -> impl Stream<Item = crate::app::Message> + use<> {
    let id = *id;
    stream::channel(64, async move |mut out| {
        use crate::app::Message;
        let Some(mut file) = READERS.lock().unwrap().as_mut().and_then(|m| m.remove(&id)) else {
            return;
        };
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match file.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.blocking_send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        while let Some(mut chunk) = rx.recv().await {
            // Regrouper ce qui arrive pendant quelques millisecondes : un
            // flux continu ne redessine pas à chaque lecture, une frappe
            // isolée part aussitôt.
            let deadline = tokio::time::Instant::now() + REPAINT_DELAY;
            while chunk.len() < MAX_BATCH {
                match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(Some(more)) => chunk.extend_from_slice(&more),
                    Ok(None) | Err(_) => break,
                }
                if rx.is_empty() && chunk.len() < 4096 {
                    break;
                }
            }
            if out.send(Message::Output(id, chunk)).await.is_err() {
                return;
            }
        }
        let _ = out.send(Message::Exited(id)).await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Args;

    #[cfg(unix)]
    #[test]
    fn dossier_osc7() {
        assert_eq!(
            path_of_url("file://machine/home/moi/Mes%20documents"),
            Some(PathBuf::from("/home/moi/Mes documents"))
        );
        assert_eq!(path_of_url("file:///tmp"), Some(PathBuf::from("/tmp")));
        assert_eq!(path_of_url("http://x/y"), None);
        assert_eq!(path_of_url("file://%"), None);
    }

    #[cfg(windows)]
    #[test]
    fn dossier_osc7_windows() {
        assert_eq!(
            path_of_url("file://localhost/C:/Mes%20documents/%C3%A9t%C3%A9"),
            Some(PathBuf::from("C:/Mes documents/été"))
        );
        assert_eq!(path_of_url("file://remote/C:/Windows"), None);
        assert_eq!(path_of_url("file:///home/moi"), None);
    }

    #[test]
    fn programme_d_une_demande() {
        let req = Request {
            args: Args {
                command: vec!["htop".into(), "-d".into()],
                ..Args::default()
            },
            cwd: Some("/home/moi".into()),
            env: vec![
                ("SSH_AUTH_SOCK".into(), "/run/agent".into()),
                ("KITTY_PID".into(), "12".into()),
                ("TERM".into(), "dumb".into()),
            ],
        };
        let s = spawn_spec(&req, None, false);
        assert_eq!(s.program.as_deref(), Some(std::path::Path::new("htop")));
        assert!(!s.login);
        assert_eq!(s.cwd.as_deref(), Some(std::path::Path::new("/home/moi")));
        // L'environnement du lanceur, sans les traces de kitty, avec le TERM
        // de HyprTerm.
        assert!(
            s.env
                .iter()
                .any(|(k, v)| k == "SSH_AUTH_SOCK" && v == "/run/agent")
        );
        assert!(!s.env.iter().any(|(k, _)| k == "KITTY_PID"));
        assert_eq!(s.env.iter().filter(|(k, _)| k == "TERM").count(), 1);
        assert!(s.env.iter().any(|(k, v)| k == "TERM" && v != "dumb"));
        // Le dossier d'un voisin l'emporte sur celui du lanceur, pas sur -d.
        let s = spawn_spec(&req, Some("/srv".into()), false);
        assert_eq!(s.cwd.as_deref(), Some(std::path::Path::new("/srv")));
        let mut req = req;
        req.args.working_directory = Some("/opt".into());
        let s = spawn_spec(&req, Some("/srv".into()), false);
        assert_eq!(s.cwd.as_deref(), Some(std::path::Path::new("/opt")));
        // Sans commande : shell de connexion.
        req.args.command.clear();
        assert!(spawn_spec(&req, None, false).login);
    }
}
