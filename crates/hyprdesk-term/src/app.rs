//! L'application : un écran, son pseudo-terminal, le thème du bureau.

use crate::cli::Args;
use hyprdesk_theme_client::{Palette, ThemeClient};
use hyprterm_pty::{Pty, Size, Spawn};
use hyprterm_view::{Appearance, GridSize, TerminalView};
use hyprterm_vt::colors::{Dynamic, default_color_table};
use hyprterm_vt::screen::ScreenEvent;
use hyprterm_vt::{Parser, Screen};
use iced::futures::{SinkExt, Stream};
use iced::{Element, Subscription, Task, Theme, event, stream, window};
use std::fs::File;
use std::io::Read;
use std::sync::Mutex;

/// Lecteur du pseudo-terminal, repris une fois par l'abonnement.
static READER: Mutex<Option<File>> = Mutex::new(None);

const SCROLLBACK: usize = 10_000;

/// Attente maximale avant de transmettre la sortie du programme (un écran
/// rafraîchi au plus ~120 fois par seconde pendant un flux).
const REPAINT_DELAY: std::time::Duration = std::time::Duration::from_millis(8);

/// Taille maximale d'un lot de sortie.
const MAX_BATCH: usize = 4 << 20;

/// Police par défaut de HyprTerm.
pub const DEFAULT_FONT: &str = "Mindlog Terminal";

/// La police `family` est installée (fontconfig).
fn font_installed(family: &str) -> bool {
    std::process::Command::new("fc-list")
        .arg(family)
        .arg("family")
        .output()
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.split(',').any(|f| f.trim() == family))
        })
}

/// Apparence de départ : Mindlog Terminal si elle est installée, sinon la
/// police à chasse fixe du système.
fn default_appearance() -> Appearance {
    let font = if font_installed(DEFAULT_FONT) {
        iced::Font::with_name(DEFAULT_FONT)
    } else {
        iced::Font::MONOSPACE
    };
    Appearance {
        font,
        ..Appearance::default()
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Output(Vec<u8>),
    Exited,
    Input(Vec<u8>),
    Resize(GridSize),
    Scroll(i32),
    Palette(Box<Palette>),
    Focus(bool),
    OpenUrl(String),
}

pub struct App {
    screen: Screen,
    parser: Parser,
    pty: Option<Pty>,
    /// Programme à lancer dès que la grille est mesurée (première taille).
    pending: Option<Spawn>,
    title: String,
    appearance: Appearance,
    focused: bool,
    hold: bool,
    exited: bool,
    /// Morceaux d'un OSC 52 trop long, en attente de la fin.
    osc52_pending: String,
}

impl App {
    pub fn boot(args: Args) -> (App, Task<Message>) {
        let screen = Screen::new(24, 80, SCROLLBACK);
        let title = "HyprTerm".to_owned();
        let (program, rest) = match args.command.split_first() {
            Some((p, r)) => (Some(p.into()), r.to_vec()),
            None => (None, Vec::new()),
        };
        let spec = Spawn {
            login: program.is_none(),
            program,
            args: rest,
            cwd: args.working_directory.clone(),
            env: crate::env::vars(),
            env_remove: crate::env::removed(),
            size: Size {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            },
        };
        let mut app = App {
            screen,
            parser: Parser::new(),
            pty: None,
            pending: Some(spec),
            title,
            appearance: default_appearance(),
            focused: true,
            hold: args.hold,
            exited: false,
            osc52_pending: String::new(),
        };
        if let Ok(p) = ThemeClient::new().palette() {
            app.apply_palette(&p);
        }
        (app, Task::none())
    }

    pub fn title(&self) -> String {
        self.title.clone()
    }

    pub fn theme(&self) -> Theme {
        Theme::Dark
    }

    /// Lance le programme à la taille de la grille.
    fn spawn(&mut self, mut spec: Spawn, size: Size) {
        spec.size = size;
        match Pty::spawn(&spec) {
            Ok(p) => {
                if let Ok(r) = p.reader() {
                    *READER.lock().unwrap() = Some(r);
                }
                self.pty = Some(p);
            }
            Err(e) => {
                let msg = format!("hyprterm : impossible de lancer le programme : {e}\r\n");
                self.parser.feed(msg.as_bytes(), &mut self.screen);
                self.title = "HyprTerm — erreur".into();
            }
        }
    }

    fn write(&mut self, data: &[u8]) {
        if let Some(p) = &mut self.pty
            && !data.is_empty()
        {
            let _ = p.write_all(data);
        }
    }

    fn apply_palette(&mut self, p: &Palette) {
        let mut table = default_color_table();
        for (i, t) in table.iter_mut().enumerate().take(16) {
            if let Some(c) = p.ansi(i as u8) {
                *t = rgb(c);
            }
        }
        let slot = |name: &str| p.slot(name).map(rgb);
        self.screen.colors.set_configured(
            table,
            &[
                (Dynamic::Foreground, slot("fg")),
                (Dynamic::Background, slot("bg")),
                (Dynamic::Cursor, slot("accent")),
                (Dynamic::CursorText, slot("accent_fg")),
                (Dynamic::SelectionBackground, slot("selection")),
                (Dynamic::SelectionForeground, slot("selection_fg")),
            ],
        );
        let mono = p
            .fonts
            .as_ref()
            .and_then(|f| f.mono_family.clone())
            .or_else(|| {
                p.design
                    .as_ref()
                    .and_then(|d| d.typography.as_ref())
                    .and_then(|t| t.mono_family.clone())
            });
        if let Some(name) = mono
            && self.appearance.font == iced::Font::MONOSPACE
        {
            // Les noms de police d'iced sont `&'static str` : une fuite par thème.
            self.appearance.font = iced::Font::with_name(Box::leak(name.into_boxed_str()));
        }
        if let Some(size) = p.fonts.as_ref().and_then(|f| f.size) {
            self.appearance.size = size as f32;
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Output(bytes) => {
                self.parser.feed(&bytes, &mut self.screen);
                let reply = self.screen.take_response();
                self.write(&reply);
                let mut tasks = Vec::new();
                for ev in self.screen.take_events() {
                    match ev {
                        ScreenEvent::Title(t) => {
                            self.title = if t.is_empty() { "HyprTerm".into() } else { t };
                        }
                        ScreenEvent::Clipboard { code: -52, payload } => {
                            // Morceau d'un long OSC 52 : la suite arrive.
                            let p = String::from_utf8_lossy(&payload);
                            self.osc52_pending
                                .push_str(p.split_once(';').map_or(&*p, |(_, d)| d));
                        }
                        ScreenEvent::Clipboard { code: 52, payload } => {
                            if let Some(t) = self.osc52(&payload) {
                                tasks.push(t);
                            }
                        }
                        _ => {}
                    }
                }
                return Task::batch(tasks);
            }
            Message::Exited => {
                self.exited = true;
                if !self.hold {
                    return iced::exit();
                }
                self.title = format!("{} — terminé", self.title);
            }
            Message::Input(bytes) => {
                if self.exited {
                    return iced::exit();
                }
                self.screen.scrolled_by = 0;
                self.write(&bytes);
            }
            Message::Resize(g) => {
                self.screen.cell_width = g.metrics.cell_width.round() as usize;
                self.screen.cell_height = g.metrics.cell_height.round() as usize;
                self.screen.resize(g.lines as usize, g.columns as usize);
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
            Message::Scroll(n) => {
                let max = self.screen.history.count() as i64;
                self.screen.scrolled_by =
                    (self.screen.scrolled_by as i64 + n as i64).clamp(0, max) as usize;
            }
            Message::Palette(p) => self.apply_palette(&p),
            Message::Focus(f) => self.focused = f,
            Message::OpenUrl(url) => open_url(&url),
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        TerminalView::new(&self.screen)
            .appearance(self.appearance)
            .focused(self.focused)
            .on_input(Message::Input)
            .on_resize(Message::Resize)
            .on_scroll(Message::Scroll)
            .on_open(Message::OpenUrl)
            .into()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // La lecture du programme ne démarre qu'une fois celui-ci lancé
        // (première taille connue).
        let output = if self.pty.is_some() {
            Subscription::run(pty_output)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            output,
            Subscription::run(palette),
            event::listen_with(|e, _, _| match e {
                iced::Event::Window(window::Event::Focused) => Some(Message::Focus(true)),
                iced::Event::Window(window::Event::Unfocused) => Some(Message::Focus(false)),
                _ => None,
            }),
        ])
    }
}

impl App {
    /// OSC 52 : écriture dans le presse-papiers ou la sélection primaire.
    /// Les lectures (`?`) sont refusées : un programme ne lit pas ce que
    /// l'utilisateur a copié.
    fn osc52(&mut self, payload: &[u8]) -> Option<Task<Message>> {
        use base64::Engine as _;
        let p = String::from_utf8_lossy(payload);
        let (targets, data) = p.split_once(';')?;
        let data = std::mem::take(&mut self.osc52_pending) + data;
        if data == "?" {
            return None;
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .ok()?;
        let text = String::from_utf8(bytes).ok()?;
        let primary = targets.contains('p');
        let standard = targets.is_empty() || targets.contains('c') || targets.contains('s');
        let mut tasks = Vec::new();
        if standard {
            tasks.push(iced::clipboard::write(text.clone()));
        }
        if primary {
            tasks.push(iced::clipboard::write_primary(text));
        }
        Some(Task::batch(tasks))
    }
}

/// Ouvre un lien avec l'application par défaut (`xdg-open`), détachée.
fn open_url(url: &str) {
    use std::process::{Command, Stdio};
    // Seulement des adresses, jamais une option de xdg-open.
    if url.starts_with('-') {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn rgb(c: hyprdesk_theme_client::Color) -> u32 {
    (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32
}

/// Sortie du programme, lue dans un fil à part.
fn pty_output() -> impl Stream<Item = Message> {
    stream::channel(64, async |mut out| {
        let Some(mut file) = READER.lock().unwrap().take() else {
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
            // flux continu ne redessine pas à chaque lecture (repaint_delay
            // de kitty), une frappe isolée part aussitôt.
            let deadline = tokio::time::Instant::now() + REPAINT_DELAY;
            while chunk.len() < MAX_BATCH {
                match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(Some(more)) => chunk.extend_from_slice(&more),
                    Ok(None) | Err(_) => break,
                }
                if rx.is_empty() && chunk.len() < 4096 {
                    // Petite sortie (écho d'une frappe) : pas d'attente.
                    break;
                }
            }
            if out.send(Message::Output(chunk)).await.is_err() {
                return;
            }
        }
        let _ = out.send(Message::Exited).await;
    })
}

/// Thème du bureau, suivi en direct (hyprdesk-theme-client).
fn palette() -> impl Stream<Item = Message> {
    stream::channel(4, async |mut out| {
        let client = ThemeClient::new();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _watcher = client.subscribe(move |p| {
            let _ = tx.send(Some(p.clone()));
        });
        while rx.changed().await.is_ok() {
            let p = rx.borrow_and_update().clone();
            if let Some(p) = p
                && out.send(Message::Palette(Box::new(p))).await.is_err()
            {
                break;
            }
        }
    })
}
