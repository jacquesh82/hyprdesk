//! Un plugin qui tourne : son fil, son Lua, l'API `ht.*`.
//!
//! L'application envoie des [`Event`] (jamais en attendant : une file pleine
//! perd l'évènement, pas la frappe) ; le plugin répond par des [`Call`]. Les
//! appels qui ont besoin d'une réponse (texte de l'écran) attendent dans le
//! fil du plugin, jamais dans celui de l'application.

use crate::manifest::Permission;
use crate::sandbox::{self, Budget};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// Temps d'un appel dans un plugin.
const CALL_TIME: Duration = Duration::from_millis(500);
/// Attente d'une réponse de l'application.
const REPLY_TIME: Duration = Duration::from_secs(2);
/// Durée maximale d'un `ht.exec`.
const EXEC_TIME: Duration = Duration::from_secs(30);
/// Sortie gardée d'un `ht.exec`.
const EXEC_OUTPUT: u64 = 1 << 20;
/// Évènements en attente d'un plugin.
const QUEUE: usize = 256;

/// Le terminal dont parle un évènement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    pub pane: u64,
    /// Le terminal a le clavier, dans une fenêtre active.
    pub focused: bool,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub selection: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Action choisie (palette, raccourci).
    Action(String, Context),
    /// Le menu contextuel s'ouvre : le plugin rend ses entrées.
    Menu(Context),
    /// Entrée `n` du dernier menu rendu.
    MenuPick(usize, Context),
    /// Motif `n` cliqué, et le texte reconnu.
    Hint(usize, String, Context),
    /// Commande finie (OSC 133 ; D).
    CommandEnd {
        ctx: Context,
        command: String,
        status: Option<i32>,
        duration: Duration,
    },
    Cwd(Context),
    Title(Context),
    Bell(Context),
    /// Un programme attend un mot de passe (écho coupé).
    Password(Context),
    /// Recalculer les profils offerts.
    Profiles,
    /// Les options ont changé.
    Options(BTreeMap<String, serde_json::Value>),
}

/// Réponse à un appel du plugin.
#[derive(Debug, Clone)]
pub struct Reply<T>(SyncSender<T>);

impl<T> Reply<T> {
    pub fn send(&self, v: T) {
        let _ = self.0.try_send(v);
    }
}

/// Terminal à ouvrir.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Open {
    pub command: Vec<String>,
    pub cwd: Option<String>,
    pub profile: Option<String>,
}

/// Profil offert par un plugin (une connexion, un conteneur).
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub name: String,
    pub open: Open,
}

#[derive(Debug, Clone)]
pub struct Call {
    pub plugin: String,
    pub kind: CallKind,
}

#[derive(Debug, Clone)]
pub enum CallKind {
    NewTab(Open),
    NewWindow(Open),
    /// Panneau à droite (`true`) ou dessous.
    Split(u64, bool, Open),
    Focus(u64),
    SendText(u64, String),
    Notify {
        pane: u64,
        title: String,
        body: String,
    },
    Clipboard(String),
    /// Ouvre la barre de recherche, avec ce texte.
    Search(u64, Option<String>),
    /// Remplit un secret : cette entrée, sinon celle que l'utilisateur
    /// choisit.
    FillSecret(u64, Option<String>),
    OpenUrl(String),
    ScreenText(u64, usize, Reply<String>),
    Theme(Reply<BTreeMap<String, String>>),
    Menu(u64, Vec<String>),
    Status(u64, Option<Status>),
    Profiles(Vec<Offer>),
    /// Ouvre le sélecteur sur les profils de ce plugin, relus à l'instant.
    Pick(u64),
    /// Erreur du plugin, à montrer dans les préférences.
    Error(String),
}

/// Ce qu'un plugin montre dans la barre des onglets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub text: String,
    /// `active`, `warning`, `error`, ou rien.
    pub state: String,
}

/// Un plugin qui tourne ; l'abandonner arrête son fil.
#[derive(Debug)]
pub struct Host {
    tx: SyncSender<Event>,
}

type Out = Arc<dyn Fn(Call) + Send + Sync>;

impl Host {
    pub fn start(
        id: &str,
        source: &str,
        granted: Vec<Permission>,
        options: BTreeMap<String, serde_json::Value>,
        out: impl Fn(Call) + Send + Sync + 'static,
    ) -> Host {
        let (tx, rx) = sync_channel(QUEUE);
        let (name, source) = (id.to_owned(), source.to_owned());
        let out: Out = Arc::new(out);
        let fail = out.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("plugin {id}"))
            .spawn(move || run(name, source, granted, options, out, rx));
        if let Err(e) = spawned {
            fail(Call {
                plugin: id.to_owned(),
                kind: CallKind::Error(e.to_string()),
            });
        }
        Host { tx }
    }

    /// Envoie sans attendre ; perdu si le plugin ne suit pas.
    pub fn send(&self, e: Event) {
        let _ = self.tx.try_send(e);
    }
}

/// Ce que l'API du plugin partage avec sa boucle.
struct Shared {
    plugin: String,
    granted: Vec<Permission>,
    out: Out,
    budget: Budget,
    /// L'appel vient d'un geste de l'utilisateur (action, menu, clic).
    gesture: Cell<bool>,
    /// Terminal de l'évènement en cours : celui visé par défaut.
    pane: Cell<u64>,
    options: RefCell<BTreeMap<String, serde_json::Value>>,
}

impl Shared {
    fn call(&self, kind: CallKind) {
        (self.out)(Call {
            plugin: self.plugin.clone(),
            kind,
        });
    }

    fn need(&self, p: Permission) -> mlua::Result<()> {
        if self.granted.contains(&p) {
            Ok(())
        } else {
            Err(mlua::Error::runtime(format!(
                "permission « {} » non accordée",
                p.name()
            )))
        }
    }

    fn ask<T>(&self, make: impl FnOnce(Reply<T>) -> CallKind) -> mlua::Result<T> {
        let (tx, rx) = sync_channel(1);
        self.call(make(Reply(tx)));
        self.budget
            .paused(|| rx.recv_timeout(REPLY_TIME))
            .map_err(|_| mlua::Error::runtime("HyprTerm n'a pas répondu"))
    }
}

/// `ht` sans effet, pour lire le manifeste d'un plugin éteint : seul
/// `ht.t` marche.
pub(crate) fn inert(lua: &Lua) -> mlua::Result<()> {
    let ht = lua.create_table()?;
    ht.set("t", translate(lua)?)?;
    lua.globals().set("ht", ht)
}

fn translate(lua: &Lua) -> mlua::Result<Function> {
    lua.create_function(|_, s: String| Ok(hyprdesk_i18n::tr(&s).to_owned()))
}

fn strings(v: Option<Table>) -> Vec<String> {
    v.map(|t| {
        t.sequence_values::<String>()
            .take(256)
            .filter_map(Result::ok)
            .filter(|s| !s.contains('\0'))
            .collect()
    })
    .unwrap_or_default()
}

/// `{ command = {…}, cwd = "…", profile = "…" }`. Choisir le programme, c'est
/// lancer un programme : il y faut `exec`.
fn open(s: &Shared, t: Option<&Table>) -> mlua::Result<Open> {
    let Some(t) = t else {
        return Ok(Open::default());
    };
    let command = strings(t.get("command")?);
    if !command.is_empty() {
        s.need(Permission::Exec)?;
    }
    Ok(Open {
        command,
        cwd: t.get("cwd")?,
        profile: t.get("profile")?,
    })
}

fn api(lua: &Lua, s: &Rc<Shared>) -> mlua::Result<()> {
    let ht = lua.create_table()?;
    ht.set("api", crate::manifest::API)?;
    ht.set("t", translate(lua)?)?;

    macro_rules! def {
        ($name:literal, |$s:ident, $lua:ident, $args:ident : $ty:ty| $body:block) => {{
            let $s = s.clone();
            ht.set($name, lua.create_function(move |$lua, $args: $ty| $body)?)?;
        }};
    }

    def!("new_tab", |s, _lua, t: Option<Table>| {
        s.call(CallKind::NewTab(open(&s, t.as_ref())?));
        Ok(())
    });
    def!("new_window", |s, _lua, t: Option<Table>| {
        s.call(CallKind::NewWindow(open(&s, t.as_ref())?));
        Ok(())
    });
    def!("split", |s, _lua, t: Option<Table>| {
        let right = match &t {
            Some(t) => t.get::<Option<String>>("side")?.as_deref() != Some("bottom"),
            None => true,
        };
        s.call(CallKind::Split(s.pane.get(), right, open(&s, t.as_ref())?));
        Ok(())
    });
    def!("focus", |s, _lua, pane: u64| {
        s.call(CallKind::Focus(pane));
        Ok(())
    });
    def!("send_text", |s, _lua, a: (String, Option<u64>)| {
        s.need(Permission::SendText)?;
        s.call(CallKind::SendText(a.1.unwrap_or(s.pane.get()), a.0));
        Ok(())
    });
    def!("notify", |s, _lua, a: (String, Option<String>)| {
        s.call(CallKind::Notify {
            pane: s.pane.get(),
            title: a.0,
            body: a.1.unwrap_or_default(),
        });
        Ok(())
    });
    def!("clipboard", |s, _lua, text: String| {
        // Écrire dans le presse-papiers sans qu'on l'ait demandé, c'est
        // préparer un collage piégé.
        if !s.gesture.get() {
            return Err(mlua::Error::runtime(
                "ht.clipboard ne s'appelle que depuis une action, un menu ou un motif",
            ));
        }
        s.call(CallKind::Clipboard(text));
        Ok(())
    });
    def!("search", |s, _lua, text: Option<String>| {
        s.call(CallKind::Search(s.pane.get(), text));
        Ok(())
    });
    def!("fill_secret", |s, _lua, entry: Option<String>| {
        s.need(Permission::Secrets)?;
        if !s.gesture.get() {
            return Err(mlua::Error::runtime(
                "ht.fill_secret ne s'appelle que depuis une action, un menu ou un motif",
            ));
        }
        s.call(CallKind::FillSecret(s.pane.get(), entry));
        Ok(())
    });
    def!("pick_profile", |s, _lua, _a: ()| {
        s.call(CallKind::Pick(s.pane.get()));
        Ok(())
    });
    def!("open_url", |s, _lua, url: String| {
        if !s.gesture.get() || !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(mlua::Error::runtime(
                "ht.open_url : une adresse http(s), depuis un geste de l'utilisateur",
            ));
        }
        s.call(CallKind::OpenUrl(url));
        Ok(())
    });
    def!("screen_text", |s, _lua, lines: Option<usize>| {
        s.need(Permission::ReadScreen)?;
        let (pane, lines) = (s.pane.get(), lines.unwrap_or(0).min(10_000));
        s.ask(|r| CallKind::ScreenText(pane, lines, r))
    });
    def!("theme", |s, lua, _a: ()| {
        let colors = s.ask(CallKind::Theme)?;
        lua.to_value(&colors)
    });
    def!("option", |s, lua, name: String| {
        match s.options.borrow().get(&name) {
            Some(v) => lua.to_value(v),
            None => Ok(Value::Nil),
        }
    });
    def!("exec", |s, lua, a: (Table, Option<Table>)| {
        s.need(Permission::Exec)?;
        let argv = strings(Some(a.0));
        let timeout = match &a.1 {
            Some(o) => o.get::<Option<f64>>("timeout")?,
            None => None,
        };
        let timeout = timeout
            .and_then(|t| Duration::try_from_secs_f64(t).ok())
            .unwrap_or(Duration::from_secs(5))
            .min(EXEC_TIME);
        let done = s.budget.paused(|| exec(&argv, timeout));
        let t = lua.create_table()?;
        match done {
            Ok((status, stdout, stderr)) => {
                t.set("status", status)?;
                t.set("stdout", lua.create_string(&stdout)?)?;
                t.set("stderr", lua.create_string(&stderr)?)?;
            }
            Err(e) => {
                t.set("status", -1)?;
                t.set("stdout", "")?;
                t.set("stderr", e)?;
            }
        }
        Ok(t)
    });
    def!("spawn", |s, _lua, argv: Table| {
        s.need(Permission::Exec)?;
        let argv = strings(Some(argv));
        let (program, args) = argv
            .split_first()
            .ok_or_else(|| mlua::Error::runtime("ht.spawn : programme vide"))?;
        let mut child = quiet(program, args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(mlua::Error::external)?;
        // Recueilli à sa fin : pas de processus zombie.
        std::thread::spawn(move || child.wait());
        Ok(())
    });
    lua.globals().set("ht", ht)
}

fn quiet(program: &str, args: &[String]) -> Command {
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// Lance un programme et garde sa sortie ; arrêté, avec ses enfants, à
/// l'échéance.
fn exec(argv: &[String], timeout: Duration) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
    let (program, args) = argv.split_first().ok_or("ht.exec : programme vide")?;
    let mut child = quiet(program, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program} : {e}"))?;
    fn drain(r: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
        let (tx, rx) = sync_channel(1);
        std::thread::spawn(move || {
            let mut r = r;
            let mut v = Vec::new();
            let _ = (&mut r).take(EXEC_OUTPUT).read_to_end(&mut v);
            let _ = tx.send(v);
            // Le reste est lu et jeté : le programme ne se bloque pas.
            let _ = std::io::copy(&mut r, &mut std::io::sink());
        });
        rx
    }
    let out = child.stdout.take().map(drain);
    let err = child.stderr.take().map(drain);
    let end = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                kill_group(&mut child);
                return Err(format!("{program} : temps dépassé"));
            }
        }
    };
    // Un enfant laissé derrière peut garder le tube ouvert : pas d'attente
    // au-delà de l'échéance.
    let take = |rx: Option<Receiver<Vec<u8>>>| {
        let left = end
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(50));
        rx.and_then(|rx| rx.recv_timeout(left).ok())
            .unwrap_or_default()
    };
    Ok((status.code().unwrap_or(-1), take(out), take(err)))
}

fn kill_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Le contexte vu par le plugin : sans `read_screen`, seulement le numéro du
/// terminal et s'il a le clavier.
fn context(lua: &Lua, s: &Shared, c: &Context) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("pane", c.pane)?;
    t.set("focused", c.focused)?;
    if s.granted.contains(&Permission::ReadScreen) {
        t.set("cwd", c.cwd.clone())?;
        t.set("title", c.title.clone())?;
        t.set("selection", c.selection.clone())?;
    }
    Ok(t)
}

fn run(
    id: String,
    source: String,
    granted: Vec<Permission>,
    options: BTreeMap<String, serde_json::Value>,
    out: Out,
    rx: Receiver<Event>,
) {
    let budget = Budget::default();
    let shared = Rc::new(Shared {
        plugin: id.clone(),
        granted,
        out,
        budget: budget.clone(),
        gesture: Cell::new(false),
        pane: Cell::new(0),
        options: RefCell::new(options),
    });
    let fail = |e: &mlua::Error| shared.call(CallKind::Error(sandbox::first_line(e)));
    let loaded = sandbox::lua(&budget).and_then(|lua| {
        api(&lua, &shared)?;
        let t: Table = budget.run(CALL_TIME, || {
            lua.load(source.as_str()).set_name(format!("@{id}")).eval()
        })?;
        Ok((lua, t))
    });
    let (lua, plugin) = match loaded {
        Ok(l) => l,
        Err(e) => return fail(&e),
    };
    // Entrées du dernier menu rendu.
    let mut menu: Vec<Function> = Vec::new();
    while let Ok(event) = rx.recv() {
        let done = budget.run(CALL_TIME, || {
            handle(&lua, &shared, &plugin, &mut menu, event)
        });
        shared.gesture.set(false);
        if let Err(e) = done {
            log::warn!("plugin {id} : {}", sandbox::first_line(&e));
            fail(&e);
        }
    }
}

fn function(t: &Table, key: &str) -> Option<Function> {
    t.get::<Option<Function>>(key).ok().flatten()
}

fn nth(t: &Table, key: &str, i: usize) -> Option<Table> {
    t.get::<Option<Table>>(key).ok().flatten()?.get(i + 1).ok()
}

fn handle(
    lua: &Lua,
    s: &Rc<Shared>,
    plugin: &Table,
    menu: &mut Vec<Function>,
    event: Event,
) -> mlua::Result<()> {
    let opts = || lua.to_value(&*s.options.borrow());
    let ctx = |c: &Context| {
        s.pane.set(c.pane);
        context(lua, s, c)
    };
    let gesture = || s.gesture.set(true);
    // L'état montré dans la barre suit ce qui vient de se passer.
    let mut refresh = None;
    match event {
        Event::Action(id, c) => {
            gesture();
            let actions: Option<Table> = plugin.get("actions")?;
            for a in actions
                .into_iter()
                .flat_map(|l| l.sequence_values::<Table>().collect::<Vec<_>>())
                .flatten()
            {
                if a.get::<Option<String>>("id")?.as_deref() == Some(&id)
                    && let Some(f) = function(&a, "run")
                {
                    f.call::<()>((opts()?, ctx(&c)?))?;
                }
            }
            refresh = Some(c);
        }
        Event::Menu(c) => {
            menu.clear();
            let Some(f) = function(plugin, "menu") else {
                return Ok(());
            };
            let items: Option<Table> = f.call((opts()?, ctx(&c)?))?;
            let mut labels = Vec::new();
            for t in items
                .into_iter()
                .flat_map(|l| l.sequence_values::<Table>().take(20).collect::<Vec<_>>())
                .flatten()
            {
                if let (Some(label), Some(run)) =
                    (t.get::<Option<String>>("label")?, function(&t, "run"))
                {
                    labels.push(label.chars().take(60).collect());
                    menu.push(run);
                }
            }
            s.call(CallKind::Menu(c.pane, labels));
        }
        Event::MenuPick(i, c) => {
            gesture();
            if let Some(f) = menu.get(i) {
                f.call::<()>((opts()?, ctx(&c)?))?;
            }
        }
        Event::Hint(i, text, c) => {
            gesture();
            if let Some(f) = nth(plugin, "hints", i).and_then(|h| function(&h, "action")) {
                f.call::<()>((opts()?, text, ctx(&c)?))?;
            }
        }
        Event::CommandEnd {
            ctx: c,
            command,
            status,
            duration,
        } => {
            if let Some(f) = function(plugin, "on_command_end") {
                let ev = ctx(&c)?;
                ev.set("status", status)?;
                ev.set("duration", duration.as_secs_f64())?;
                if s.granted.contains(&Permission::ReadScreen) {
                    ev.set("command", command)?;
                }
                f.call::<()>((opts()?, ev))?;
            }
            refresh = Some(c);
        }
        Event::Cwd(c) => {
            if let Some(f) = function(plugin, "on_cwd") {
                f.call::<()>((opts()?, ctx(&c)?))?;
            }
            refresh = Some(c);
        }
        Event::Title(c) => {
            if let Some(f) = function(plugin, "on_title") {
                f.call::<()>((opts()?, ctx(&c)?))?;
            }
        }
        Event::Bell(c) => {
            if let Some(f) = function(plugin, "on_bell") {
                f.call::<()>((opts()?, ctx(&c)?))?;
            }
        }
        Event::Password(c) => {
            if let Some(f) = function(plugin, "on_password") {
                f.call::<()>((opts()?, ctx(&c)?))?;
            }
        }
        Event::Profiles => {
            let Some(f) = function(plugin, "profiles") else {
                return Ok(());
            };
            let list: Option<Table> = f.call(opts()?)?;
            let mut offers = Vec::new();
            for t in list
                .into_iter()
                .flat_map(|l| l.sequence_values::<Table>().take(500).collect::<Vec<_>>())
                .flatten()
            {
                if let Some(name) = t.get::<Option<String>>("name")? {
                    offers.push(Offer {
                        name: name.chars().take(80).collect(),
                        open: open(s, Some(&t))?,
                    });
                }
            }
            s.call(CallKind::Profiles(offers));
        }
        Event::Options(o) => *s.options.borrow_mut() = o,
    }
    if let Some(c) = refresh
        && let Some(f) = function(plugin, "status")
    {
        let t: Option<Table> = f.call((opts()?, ctx(&c)?))?;
        let status = match t {
            Some(t) => Some(Status {
                text: t
                    .get::<Option<String>>("text")?
                    .unwrap_or_default()
                    .chars()
                    .take(40)
                    .collect(),
                state: t.get::<Option<String>>("state")?.unwrap_or_default(),
            })
            .filter(|s| !s.text.is_empty()),
            None => None,
        };
        s.call(CallKind::Status(c.pane, status));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn start(src: &str, granted: &[Permission]) -> (Host, Receiver<Call>) {
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        let h = Host::start("essai", src, granted.to_vec(), BTreeMap::new(), move |c| {
            let _ = tx.lock().unwrap().send(c);
        });
        (h, rx)
    }

    fn next(rx: &Receiver<Call>) -> CallKind {
        rx.recv_timeout(Duration::from_secs(10))
            .expect("appel")
            .kind
    }

    fn action(id: &str) -> Event {
        Event::Action(
            id.into(),
            Context {
                pane: 7,
                cwd: Some("/secret".into()),
                ..Context::default()
            },
        )
    }

    #[test]
    fn permissions_respectees() {
        let src = r#"
            local function try(f, ...)
                local ok, e = pcall(f, ...)
                ht.notify(ok and "permis" or "refusé", tostring(e))
            end
            return { actions = {
                { id = "lire", label = "x", run = function() try(ht.screen_text) end },
                { id = "ecrire", label = "x", run = function() try(ht.send_text, "rm") end },
                { id = "lancer", label = "x", run = function() try(ht.exec, { "true" }) end },
                { id = "onglet", label = "x", run = function() try(ht.new_tab, { command = { "sh" } }) end },
                { id = "secret", label = "x", run = function() try(ht.fill_secret, "a") end },
                { id = "dossier", label = "x", run = function(_, c) ht.notify(tostring(c.cwd)) end },
            } }
        "#;
        let (h, rx) = start(src, &[]);
        for id in ["lire", "ecrire", "lancer", "onglet", "secret"] {
            h.send(action(id));
            match next(&rx) {
                CallKind::Notify { title, body, pane } => {
                    assert_eq!(title, "refusé", "{id}");
                    assert!(body.contains("permission"), "{body}");
                    assert_eq!(pane, 7);
                }
                k => panic!("{id} : {k:?}"),
            }
        }
        h.send(action("dossier"));
        assert!(matches!(next(&rx), CallKind::Notify { title, .. } if title == "nil"));

        let (h, rx) = start(src, &Permission::ALL);
        h.send(action("ecrire"));
        assert!(matches!(next(&rx), CallKind::SendText(7, t) if t == "rm"));
        assert!(matches!(next(&rx), CallKind::Notify { title, .. } if title == "permis"));
        h.send(action("lire"));
        match next(&rx) {
            CallKind::ScreenText(7, _, r) => r.send("bonjour".into()),
            k => panic!("{k:?}"),
        }
        assert!(matches!(next(&rx), CallKind::Notify { body, .. } if body == "bonjour"));
        h.send(action("dossier"));
        assert!(matches!(next(&rx), CallKind::Notify { title, .. } if title == "/secret"));
    }

    #[test]
    fn presse_papiers_seulement_sur_un_geste() {
        let (h, rx) = start(
            "return { on_bell = function() ht.clipboard('x') end,
                      hints = { { pattern = 'a', label = 'A', action = function(_, t) ht.clipboard(t) end } } }",
            &[],
        );
        h.send(Event::Bell(Context::default()));
        assert!(matches!(next(&rx), CallKind::Error(_)));
        h.send(Event::Hint(0, "texte".into(), Context::default()));
        assert!(matches!(next(&rx), CallKind::Clipboard(t) if t == "texte"));
    }

    #[test]
    fn une_erreur_ou_une_boucle_n_arrete_pas_le_plugin() {
        let (h, rx) = start(
            "return { on_bell = function() while true do end end,
                      on_title = function() error('aïe') end,
                      on_cwd = function() ht.notify('ok') end }",
            &[],
        );
        h.send(Event::Bell(Context::default()));
        h.send(Event::Title(Context::default()));
        h.send(Event::Cwd(Context::default()));
        assert!(matches!(next(&rx), CallKind::Error(e) if e.contains("temps")));
        assert!(matches!(next(&rx), CallKind::Error(e) if e.contains("aïe")));
        assert!(matches!(next(&rx), CallKind::Notify { .. }));
    }

    #[test]
    fn menu_et_etat() {
        let (h, rx) = start(
            "return { menu = function() return { { label = 'Un', run = function() ht.notify('un') end } } end,
                      status = function(_, c) return { text = 'p' .. c.pane, state = 'active' } end }",
            &[],
        );
        let c = Context {
            pane: 3,
            ..Context::default()
        };
        h.send(Event::Menu(c.clone()));
        assert!(matches!(next(&rx), CallKind::Menu(3, l) if l == ["Un"]));
        h.send(Event::MenuPick(0, c.clone()));
        assert!(matches!(next(&rx), CallKind::Notify { title, .. } if title == "un"));
        h.send(Event::Cwd(c));
        assert!(matches!(next(&rx), CallKind::Status(3, Some(s)) if s.text == "p3"));
    }

    /// Profils d'un plugin livré, la sortie d'un programme remplacée.
    #[cfg(unix)]
    fn offers(id: &str, from: &str, output: &str) -> Vec<Offer> {
        let source = crate::BUILTIN.iter().find(|(i, _)| *i == id).unwrap().1;
        assert!(source.contains(from));
        let fake = format!("{{ \"printf\", \"%s\", [==[{output}]==] }}");
        let source = source
            .replace(from, &fake)
            .replace("command -v screen", "true");
        let (h, rx) = start(&source, &[Permission::Exec]);
        h.send(Event::Profiles);
        match next(&rx) {
            CallKind::Profiles(p) => p,
            k => panic!("{k:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn sessions_screen() {
        let list = offers(
            "screen",
            r#"{ "env", "LC_ALL=C", "screen", "-ls" }"#,
            "There are screens on:\n\t4242.travail\t(12/16/26 09:00:00)\t(Detached)\n\
             \t77.pts-1.fractal\t(Attached)\n\t78.duo\t(Multi, attached)\n\
             \t12.mort\t(Dead ???)\n4 Sockets in /run/screens/S-moi.\n",
        );
        let commands: Vec<String> = list.iter().map(|o| o.open.command.join(" ")).collect();
        assert_eq!(
            commands,
            [
                "screen -r 4242.travail",
                "screen -x 77.pts-1.fractal",
                "screen -x 78.duo",
                "screen"
            ]
        );
        assert!(list[0].name.starts_with("screen travail (4242"));
        assert!(list[1].name.starts_with("screen pts-1.fractal (77"));
    }

    #[cfg(unix)]
    #[test]
    fn hotes_ssh() {
        let source = crate::BUILTIN.iter().find(|(i, _)| *i == "ssh").unwrap().1;
        let source = source.replace(
            "for line in config():gmatch",
            "for line in ('Host *\\n  User x\\nHost web db !pas\\nhost=nas\\nHost web\\nHostName 1.2.3.4\\n'):gmatch",
        );
        let (h, rx) = start(&source, &[Permission::Exec]);
        h.send(Event::Profiles);
        let CallKind::Profiles(list) = next(&rx) else {
            panic!()
        };
        let names: Vec<_> = list.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["ssh web", "ssh db", "ssh nas"]);
        assert_eq!(list[0].open.command, ["ssh", "--", "web"]);
    }

    #[cfg(unix)]
    #[test]
    fn programmes_bornes() {
        let sh = |s: &str| vec!["sh".to_owned(), "-c".into(), s.into()];
        let (st, out, err) = exec(&sh("echo a; echo b >&2; exit 3"), EXEC_TIME).unwrap();
        assert_eq!((st, &out[..], &err[..]), (3, &b"a\n"[..], &b"b\n"[..]));
        let start = Instant::now();
        assert!(exec(&sh("sleep 20 & sleep 20"), Duration::from_millis(200)).is_err());
        // Un enfant qui garde le tube ouvert ne retient pas l'appel.
        let _ = exec(&sh("sleep 3 & echo x"), Duration::from_millis(300));
        assert!(start.elapsed() < Duration::from_secs(3));
        // Sortie énorme : coupée, sans blocage.
        let (_, out, _) = exec(&sh("head -c 5000000 /dev/zero"), EXEC_TIME).unwrap();
        assert_eq!(out.len() as u64, EXEC_OUTPUT);
    }
}
