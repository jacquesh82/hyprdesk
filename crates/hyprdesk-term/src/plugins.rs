//! Les plugins dans l'application (MLG-453) : lesquels tournent, ce qu'on
//! leur dit, ce qu'ils demandent.

use crate::app::{App, Menu, Message};
use crate::config;
use crate::request::Request;
use crate::term::TermId;
use hyprterm_plugin::host::{Context, Offer, Open, Status};
use hyprterm_plugin::{Call, CallKind, Event, Grants, Host, Permission, Registry};
use hyprterm_vt::selection::Point;
use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::widget::pane_grid::Axis;
use iced::{Task, stream, window};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

/// Appels des plugins, repris une fois par l'abonnement de l'application.
static CALLS: Mutex<Option<UnboundedReceiver<Call>>> = Mutex::new(None);

struct Running {
    host: Host,
    source: String,
    granted: Vec<Permission>,
    options: BTreeMap<String, Value>,
}

/// Motif d'un plugin, prêt à chercher.
pub struct Hint {
    pub plugin: String,
    pub index: usize,
    pub label: String,
    re: Regex,
}

pub struct Plugins {
    pub registry: Registry,
    running: BTreeMap<String, Running>,
    calls: UnboundedSender<Call>,
    pub hints: Vec<Hint>,
    /// Dernière erreur de chaque plugin, montrée dans les préférences.
    pub errors: BTreeMap<String, String>,
    /// Profils offerts par les plugins (connexions, sessions, conteneurs).
    pub offers: BTreeMap<String, Vec<Offer>>,
    /// État montré dans la barre, par terminal puis par plugin.
    pub status: HashMap<TermId, BTreeMap<String, Status>>,
}

/// Plugins installés et accords, lus du disque.
pub fn registry() -> Registry {
    let grants = grants_file().map(|f| Grants::load(&f)).unwrap_or_default();
    annotate();
    Registry::scan(&dirs(), grants)
}

/// Annotations de l'API à côté des plugins de l'utilisateur, pour son
/// éditeur : seulement s'il en écrit. Le point de leur nom les écarte des
/// plugins.
fn annotate() {
    let Some(d) = crate::config::dir().map(|d| d.join("plugins")) else {
        return;
    };
    let file = d.join("hyprterm.meta.lua");
    if !d.is_dir() || std::fs::read_to_string(&file).is_ok_and(|s| s == hyprterm_plugin::META) {
        return;
    }
    if let Err(e) = std::fs::write(&file, hyprterm_plugin::META) {
        log::warn!("{} : {e}", file.display());
    }
}

pub fn save_grants(r: &Registry) -> std::io::Result<()> {
    grants_file().map_or(Ok(()), |f| r.grants.save(&f))
}

fn grants_file() -> Option<PathBuf> {
    crate::options::state_dir().map(|d| d.join("plugins.json"))
}

/// Dossiers de plugins, du plus proche de l'utilisateur au système.
fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    v.extend(config::dir().map(|d| d.join("plugins")));
    if cfg!(unix) {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|h| h.join(".local/share")));
        v.extend(data.map(|d| d.join("hyprterm/plugins")));
        v.push("/usr/share/hyprterm/plugins".into());
    }
    v
}

impl Plugins {
    pub fn new() -> Plugins {
        let (calls, rx) = unbounded();
        *CALLS.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
        Plugins {
            registry: Registry::default(),
            running: BTreeMap::new(),
            calls,
            hints: Vec::new(),
            errors: BTreeMap::new(),
            offers: BTreeMap::new(),
            status: HashMap::new(),
        }
    }

    /// Relit les dossiers et les accords, puis lance, arrête ou prévient les
    /// plugins selon ce qui a changé.
    pub fn sync(&mut self, options: &BTreeMap<String, BTreeMap<String, Value>>) {
        self.registry = registry();
        self.apply(options);
    }

    /// Options d'un plugin : celles des réglages, sinon les siennes.
    fn options_of(
        &self,
        id: &str,
        set: &BTreeMap<String, BTreeMap<String, Value>>,
    ) -> BTreeMap<String, Value> {
        let mut v = self
            .registry
            .running()
            .into_iter()
            .find(|p| p.id == id)
            .and_then(|p| p.manifest.as_ref().ok())
            .map(|m| m.options.clone())
            .unwrap_or_default();
        for (k, new) in set.get(id).into_iter().flatten() {
            // Une valeur d'une autre forme est ignorée.
            if let Some(old) = v.get_mut(k)
                && std::mem::discriminant(old) == std::mem::discriminant(new)
            {
                *old = new.clone();
            }
        }
        v
    }

    pub fn apply(&mut self, options: &BTreeMap<String, BTreeMap<String, Value>>) {
        let wanted: Vec<_> = self
            .registry
            .running()
            .into_iter()
            .map(|p| (p.id.clone(), p.source.clone(), self.registry.granted(p)))
            .collect();
        self.running
            .retain(|id, _| wanted.iter().any(|(w, ..)| w == id));
        self.offers
            .retain(|id, _| wanted.iter().any(|(w, ..)| w == id));
        for s in self.status.values_mut() {
            s.retain(|id, _| wanted.iter().any(|(w, ..)| w == id));
        }
        for (id, source, granted) in wanted {
            let opts = self.options_of(&id, options);
            match self.running.get_mut(&id) {
                Some(r) if r.source == source && r.granted == granted => {
                    if r.options != opts {
                        r.host.send(Event::Options(opts.clone()));
                        r.options = opts;
                    }
                }
                _ => {
                    self.errors.remove(&id);
                    let calls = self.calls.clone();
                    let host = Host::start(&id, &source, granted.clone(), opts.clone(), move |c| {
                        let _ = calls.unbounded_send(c);
                    });
                    self.running.insert(
                        id,
                        Running {
                            host,
                            source,
                            granted,
                            options: opts,
                        },
                    );
                }
            }
        }
        let mut hints = Vec::new();
        for p in self.registry.running() {
            for (index, h) in p.manifest.iter().flat_map(|m| m.hints.iter().enumerate()) {
                match hyprterm_view::search::pattern(&h.pattern, true, true) {
                    Ok(re) => hints.push(Hint {
                        plugin: p.id.clone(),
                        index,
                        label: h.label.clone(),
                        re,
                    }),
                    Err(e) => {
                        self.errors.insert(p.id.clone(), e);
                    }
                }
            }
        }
        self.hints = hints;
    }

    /// Allume ou coupe un plugin, et retient ce choix.
    pub fn set_enabled(
        &mut self,
        id: &str,
        builtin: bool,
        on: bool,
        options: &BTreeMap<String, BTreeMap<String, Value>>,
    ) {
        self.registry.set_enabled(id, builtin, on);
        if let Err(e) = save_grants(&self.registry) {
            self.errors.insert(id.to_owned(), e.to_string());
        }
        self.apply(options);
    }

    /// Actions des plugins qui tournent : (plugin, action, libellé, touche).
    pub fn actions(&self) -> Vec<(String, String, String, Option<String>)> {
        self.registry
            .running()
            .into_iter()
            .flat_map(|p| {
                p.manifest
                    .iter()
                    .flat_map(|m| &m.actions)
                    .map(|a| (p.id.clone(), a.id.clone(), a.label.clone(), a.key.clone()))
            })
            .collect()
    }

    pub fn send(&self, id: &str, e: Event) {
        if let Some(r) = self.running.get(id) {
            r.host.send(e);
        }
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.running.contains_key(id)
    }

    /// Ceux dont le manifeste répond à `f`.
    pub fn having(&self, f: impl Fn(&hyprterm_plugin::Manifest) -> bool) -> Vec<String> {
        self.registry
            .running()
            .into_iter()
            .filter(|p| p.manifest.as_ref().is_ok_and(&f))
            .map(|p| p.id.clone())
            .collect()
    }

    fn broadcast(&self, e: Event) {
        for r in self.running.values() {
            r.host.send(e.clone());
        }
    }

    /// Premier motif sous une cellule : son rang et le texte.
    pub fn hint_at(&self, screen: &hyprterm_vt::Screen, at: Point) -> Option<(usize, String)> {
        self.hints.iter().enumerate().find_map(|(i, h)| {
            hyprterm_view::search::match_at(screen, &h.re, at).map(|text| (i, text))
        })
    }
}

/// Empreinte des réglages, des accords et des plugins sur le disque.
pub fn stamp() -> Vec<(PathBuf, u64, Option<std::time::SystemTime>)> {
    let mut files: Vec<PathBuf> = grants_file().into_iter().collect();
    if let Some(d) = config::dir() {
        files.push(d.join(config::USER_FILE));
        files.push(d.join(config::SETTINGS_FILE));
    }
    for d in dirs() {
        for e in std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .take(200)
        {
            files.push(e.path().join("main.lua"));
            files.push(e.path());
        }
    }
    files
        .into_iter()
        .filter_map(|f| {
            let m = std::fs::metadata(&f).ok()?;
            Some((f, m.len(), m.modified().ok()))
        })
        .collect()
}

/// Appels des plugins, dans l'ordre.
pub fn calls() -> impl Stream<Item = Message> {
    stream::channel(16, async |mut out| {
        let Some(mut rx) = CALLS.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        while let Some(c) = rx.next().await {
            if out.send(Message::Plugin(c)).await.is_err() {
                return;
            }
        }
    })
}

impl App {
    /// Le terminal tel que les plugins le voient ; l'hôte retire ce que
    /// leurs permissions ne couvrent pas.
    pub fn plugin_context(&self, id: TermId) -> Context {
        let t = self.terms.get(&id);
        Context {
            pane: id,
            focused: self.watched(id),
            cwd: t
                .and_then(|t| t.prompt_cwd())
                .map(|p| p.display().to_string()),
            title: t.map(|t| t.title.clone()).filter(|t| !t.is_empty()),
            selection: self.selections.get(&id).cloned(),
        }
    }

    /// Le terminal est sous les yeux : panneau courant de l'onglet courant
    /// d'une fenêtre active.
    pub fn watched(&self, id: TermId) -> bool {
        self.windows
            .values()
            .any(|w| w.focused && w.tab().and_then(|t| t.focused_term()) == Some(id))
    }

    pub fn plugin_event(&self, make: impl FnOnce(Context) -> Event, id: TermId) {
        self.plugins.broadcast(make(self.plugin_context(id)));
    }

    pub fn plugin_action(&mut self, w: window::Id, plugin: &str, action: &str) -> Task<Message> {
        if let Some(win) = self.windows.get_mut(&w) {
            win.menu = None;
        }
        self.popup = None;
        if let Some(id) = self.focused_term(w) {
            self.plugins.send(
                plugin,
                Event::Action(action.to_owned(), self.plugin_context(id)),
            );
        }
        Task::none()
    }

    /// Terminal demandé par un plugin ou choisi dans le sélecteur.
    pub fn open_request(&self, o: &Open) -> Request {
        let mut r = Request::default();
        r.args.command = o.command.iter().map(Into::into).collect();
        r.args.working_directory = o
            .cwd
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        r.args.profile = o.profile.clone();
        r
    }

    pub fn plugin_call(&mut self, call: Call) -> Task<Message> {
        let Call { plugin, kind } = call;
        // Arrivé après l'arrêt du plugin : rien ne se fait.
        if !self.plugins.is_running(&plugin) {
            return Task::none();
        }
        match kind {
            CallKind::NewTab(o) => {
                let r = self.open_request(&o);
                match self.last.filter(|w| self.windows.contains_key(w)) {
                    Some(w) => self.add_tab(w, &r),
                    None => self.open(&r),
                }
            }
            CallKind::NewWindow(o) => {
                let r = self.open_request(&o);
                self.open(&r)
            }
            CallKind::Split(id, right, o) => {
                let r = self.open_request(&o);
                let Some((w, ..)) = self.locate(id) else {
                    return Task::none();
                };
                self.select_term(id);
                let axis = if right {
                    Axis::Vertical
                } else {
                    Axis::Horizontal
                };
                self.split(w, Some(axis), &r)
            }
            CallKind::Focus(id) => self.show_term(id),
            CallKind::SendText(id, text) => {
                if let Some(t) = self.terms.get_mut(&id).filter(|t| !t.exited) {
                    t.input(text.as_bytes());
                }
                Task::none()
            }
            CallKind::Notify { pane, title, body } => {
                Task::perform(crate::notify::show(title, body), move |clicked| {
                    Message::Notified(pane, clicked)
                })
            }
            CallKind::Clipboard(t) => iced::clipboard::write(t),
            CallKind::Search(id, text) => match self.locate(id) {
                Some((w, ..)) => self.open_search(w, text),
                None => Task::none(),
            },
            CallKind::FillSecret(id, entry) => self.fill_secret(id, entry),
            CallKind::OpenUrl(url) => {
                crate::app::open_url(&url);
                Task::none()
            }
            CallKind::ScreenText(id, lines, reply) => {
                reply.send(
                    self.terms
                        .get(&id)
                        .map(|t| hyprterm_view::search::text(&t.screen, lines))
                        .unwrap_or_default(),
                );
                Task::none()
            }
            CallKind::Theme(reply) => {
                let hex = |c: iced::Color| {
                    let [r, g, b, _] = c.into_rgba8();
                    format!("#{r:02x}{g:02x}{b:02x}")
                };
                let c = &self.chrome;
                reply.send(
                    [
                        ("fg", c.fg),
                        ("bg", c.tab_active),
                        ("surface", c.bar),
                        ("muted", c.muted),
                        ("accent", c.accent),
                        ("danger", c.danger),
                        ("border", c.border),
                    ]
                    .map(|(k, v)| (k.to_owned(), hex(v)))
                    .into(),
                );
                Task::none()
            }
            CallKind::Menu(id, labels) => {
                if let Some((w, ..)) = self.locate(id)
                    && let Some(win) = self.windows.get_mut(&w)
                    && let Some(Menu::Term { plugins, .. }) = &mut win.menu
                {
                    plugins.retain(|(p, ..)| *p != plugin);
                    plugins.extend(
                        labels
                            .into_iter()
                            .enumerate()
                            .map(|(i, l)| (plugin.clone(), i, l)),
                    );
                }
                Task::none()
            }
            CallKind::Status(id, s) => {
                let t = self.plugins.status.entry(id).or_default();
                match s {
                    Some(s) => t.insert(plugin, s),
                    None => t.remove(&plugin),
                };
                Task::none()
            }
            CallKind::Profiles(list) => {
                self.plugins.offers.insert(plugin, list);
                self.refresh_picker()
            }
            CallKind::Pick(id) => match self.locate(id) {
                Some((w, ..)) => self.open_offers(w, &plugin),
                None => Task::none(),
            },
            CallKind::Error(e) => {
                log::warn!("plugin {plugin} : {e}");
                self.plugins.errors.insert(plugin, e);
                Task::none()
            }
        }
    }
}
