//! Menu global (MLG-367) : hyprdesk sert le registrar
//! `com.canonical.AppMenu.Registrar`, auprès duquel les applications Qt, GTK3
//! (avec `appmenu-gtk-module`) et X11 inscrivent le menu `com.canonical.dbusmenu`
//! de chacune de leurs fenêtres. La barre en montre les titres du premier
//! niveau (Fichier, Édition…) après le menu de l'application active
//! (`bar::appmenu`, MLG-366), et les lit par le client dbusmenu de la zone de
//! notification (`tray::submenu`).
//!
//! Le registrar est une spécification du bureau : il vit dans le cœur, et la
//! barre n'en est que l'affichage. Le nom n'est pris que si le menu global
//! est actif ([`active`]) : une application Qt qui voit le registrar cache sa
//! propre barre de menus. Le réglage `bar.global_menu` est automatique par
//! défaut (MLG-418) : actif seulement quand le focus ne suit pas la souris,
//! sans quoi le menu de la barre changerait dès que la souris quitte la
//! fenêtre ; `on` et `off` restent possibles.
//!
//! Sous Hyprland, l'identifiant de fenêtre inscrit (X11, ou `winId` de Qt)
//! n'est pas relié aux fenêtres du compositeur : le menu d'une fenêtre est
//! celui que le processus de la fenêtre a inscrit en dernier (PID de
//! l'expéditeur, `GetConnectionUnixProcessID`).

use std::sync::{Arc, Mutex};

use iced::futures::StreamExt;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};

use crate::tray::Node;

/// Nom du registrar sur le bus de session.
pub const NAME: &str = "com.canonical.AppMenu.Registrar";
/// Objet du registrar.
pub const PATH: &str = "/com/canonical/AppMenu/Registrar";

/// Le menu global est-il actif pour le réglage `setting` et la valeur en
/// vigueur de `input:follow_mouse` (`None` : Hyprland ne l'a pas dite) ?
/// L'automatique ne l'est que si le focus ne suit pas la souris (valeur
/// différente de 1).
pub fn active(setting: crate::config::GlobalMenu, follow_mouse: Option<i64>) -> bool {
    use crate::config::GlobalMenu;
    match setting {
        GlobalMenu::On => true,
        GlobalMenu::Off => false,
        GlobalMenu::Auto => follow_mouse.is_some_and(|f| f != 1),
    }
}

/// Pourquoi l'automatique est actif ou non (Réglages → Barre, `doctor`) ;
/// rien pour `on` et `off`.
pub fn auto_reason(
    setting: crate::config::GlobalMenu,
    follow_mouse: Option<i64>,
) -> Option<String> {
    if setting != crate::config::GlobalMenu::Auto {
        return None;
    }
    Some(
        crate::i18n::tr(match follow_mouse {
            Some(1) => "automatique : inactif, le focus suit la souris (Réglages → Clavier et souris → Fenêtre active)",
            Some(_) => "automatique : actif, le focus ne suit pas la souris",
            None => "automatique : inactif, Hyprland n'a pas dit si le focus suit la souris",
        })
        .to_string(),
    )
}

/// Valeur de `input:follow_mouse` (appel à Hyprland). Celle de la config :
/// le style du plein bureau en pose une autre le temps d'un écran, et la
/// barre ne change pas avec lui (MLG-631).
pub fn follow_mouse() -> Option<i64> {
    const KEY: &str = "input:follow_mouse";
    match crate::desktop_focus::replaced(KEY) {
        Some(v) => v.parse().ok(),
        None => crate::inputs::option(KEY).and_then(|v| v.as_i64()),
    }
}

/// Inscriptions gardées au plus : au-delà, la plus ancienne part.
const MAX_INSCRIPTIONS: usize = 512;
/// Titres du premier niveau montrés au plus.
pub const MAX_TITLES: usize = 16;

/// Menu inscrit pour une fenêtre.
#[derive(Debug, Clone, PartialEq)]
pub struct Inscription {
    /// Identifiant de fenêtre donné par l'application.
    pub window: u32,
    /// Nom unique de l'expéditeur sur le bus (`:1.42`).
    pub service: String,
    /// Objet `com.canonical.dbusmenu` du menu.
    pub path: String,
    /// Processus de l'expéditeur, s'il a pu être lu.
    pub pid: Option<u32>,
    /// Ordre d'inscription : la plus récente l'emporte.
    seq: u64,
}

/// Table des inscriptions du registrar.
#[derive(Debug, Default)]
pub struct Registry {
    list: Vec<Inscription>,
    seq: u64,
}

impl Registry {
    /// Inscrit (ou remplace) le menu de la fenêtre `window`. Un chemin vide
    /// ou `/` retire l'inscription, comme le font certaines applications.
    /// Vrai si la table change.
    pub fn register(&mut self, window: u32, service: &str, path: &str, pid: Option<u32>) -> bool {
        if path.is_empty() || path == "/" {
            return self.unregister(window);
        }
        if self
            .list
            .iter()
            .any(|i| i.window == window && i.service == service && i.path == path && i.pid == pid)
        {
            return false;
        }
        self.list.retain(|i| i.window != window);
        self.seq += 1;
        self.list.push(Inscription {
            window,
            service: service.to_string(),
            path: path.to_string(),
            pid,
            seq: self.seq,
        });
        if self.list.len() > MAX_INSCRIPTIONS {
            let oldest = self
                .list
                .iter()
                .enumerate()
                .min_by_key(|(_, i)| i.seq)
                .map(|(n, _)| n);
            if let Some(n) = oldest {
                self.list.remove(n);
            }
        }
        true
    }

    /// Retire l'inscription de la fenêtre `window`. Vrai si elle existait.
    pub fn unregister(&mut self, window: u32) -> bool {
        let before = self.list.len();
        self.list.retain(|i| i.window != window);
        self.list.len() != before
    }

    /// Oublie les menus d'un service qui a quitté le bus : les fenêtres
    /// retirées, dans l'ordre de leur identifiant.
    pub fn forget(&mut self, service: &str) -> Vec<u32> {
        let mut gone: Vec<u32> = self
            .list
            .iter()
            .filter(|i| i.service == service)
            .map(|i| i.window)
            .collect();
        self.list.retain(|i| i.service != service);
        gone.sort_unstable();
        gone
    }

    /// Menu inscrit pour la fenêtre `window`.
    pub fn for_window(&self, window: u32) -> Option<&Inscription> {
        self.list.iter().find(|i| i.window == window)
    }

    /// Menu d'une fenêtre du compositeur par son processus : la dernière
    /// inscription de ce processus.
    pub fn for_pid(&self, pid: u32) -> Option<&Inscription> {
        self.list
            .iter()
            .filter(|i| i.pid == Some(pid))
            .max_by_key(|i| i.seq)
    }

    /// Toutes les inscriptions (`GetMenus`), par identifiant de fenêtre.
    pub fn all(&self) -> Vec<(u32, String, String)> {
        let mut v: Vec<_> = self
            .list
            .iter()
            .map(|i| (i.window, i.service.clone(), i.path.clone()))
            .collect();
        v.sort_unstable_by_key(|(w, ..)| *w);
        v
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

/// Titre du premier niveau d'un menu exporté (« Fichier »).
#[derive(Debug, Clone, PartialEq)]
pub struct TopMenu {
    /// Entrée dbusmenu du sous-menu : la carte lit ses enfants.
    pub id: i32,
    pub label: String,
    pub enabled: bool,
}

/// Titres du premier niveau d'un arbre dbusmenu : les sous-menus visibles et
/// nommés, dans l'ordre de l'application, `MAX_TITLES` au plus. Une entrée
/// simple au premier niveau n'a pas de titre dans la barre : elle n'y a pas
/// de place sans un menu pour la porter.
pub fn top_menus(nodes: &[Node]) -> Vec<TopMenu> {
    nodes
        .iter()
        .filter(|n| n.visible && !n.separator && n.submenu && !n.label.trim().is_empty())
        .take(MAX_TITLES)
        .map(|n| TopMenu {
            id: n.id,
            label: n.label.trim().to_string(),
            enabled: n.enabled,
        })
        .collect()
}

/// Racine d'un menu exporté qui n'a qu'un sous-menu sans nom (certaines
/// applications GTK enveloppent leur barre de menus) : ses enfants. Sinon
/// l'arbre tel quel.
pub fn unwrap_root(nodes: Vec<Node>) -> Vec<Node> {
    let visible: Vec<&Node> = nodes.iter().filter(|n| n.visible).collect();
    match visible.as_slice() {
        [only] if only.submenu && only.label.trim().is_empty() => {
            let id = only.id;
            nodes
                .into_iter()
                .find(|n| n.id == id)
                .map(|n| n.children)
                .unwrap_or_default()
        }
        _ => nodes,
    }
}

/// Le registrar a changé : la barre relit le menu de la fenêtre active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Changed,
}

fn lock(r: &Mutex<Registry>) -> std::sync::MutexGuard<'_, Registry> {
    r.lock().unwrap_or_else(|e| e.into_inner())
}

/// Le registrar sur le bus.
struct Server {
    registry: Arc<Mutex<Registry>>,
    tx: tokio::sync::mpsc::UnboundedSender<Event>,
}

#[zbus::interface(name = "com.canonical.AppMenu.Registrar")]
impl Server {
    /// L'application inscrit le menu de sa fenêtre : le service est
    /// l'expéditeur, son processus est lu au bus.
    async fn register_window(
        &self,
        window_id: u32,
        menu_object_path: OwnedObjectPath,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let sender = header
            .sender()
            .ok_or_else(|| {
                zbus::fdo::Error::InvalidArgs(crate::i18n::tr("expéditeur absent").into())
            })?
            .to_owned();
        let pid = match zbus::fdo::DBusProxy::new(conn).await {
            Ok(d) => d
                .get_connection_unix_process_id(zbus::names::BusName::Unique(sender.clone()))
                .await
                .ok(),
            Err(_) => None,
        };
        let path = menu_object_path.as_str().to_string();
        let changed = lock(&self.registry).register(window_id, sender.as_str(), &path, pid);
        if changed {
            if path == "/" {
                Self::window_unregistered(&emitter, window_id).await?;
            } else {
                Self::window_registered(
                    &emitter,
                    window_id,
                    sender.as_str(),
                    menu_object_path.as_ref(),
                )
                .await?;
            }
            let _ = self.tx.send(Event::Changed);
        }
        Ok(())
    }

    async fn unregister_window(
        &self,
        window_id: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        if lock(&self.registry).unregister(window_id) {
            Self::window_unregistered(&emitter, window_id).await?;
            let _ = self.tx.send(Event::Changed);
        }
        Ok(())
    }

    /// Menu d'une fenêtre ; une fenêtre inconnue est une erreur, comme chez
    /// les autres registrars.
    async fn get_menu_for_window(
        &self,
        window_id: u32,
    ) -> zbus::fdo::Result<(String, OwnedObjectPath)> {
        let found = lock(&self.registry)
            .for_window(window_id)
            .map(|i| (i.service.clone(), i.path.clone()));
        let (service, path) = found.ok_or_else(|| {
            zbus::fdo::Error::InvalidArgs(
                crate::tr!("fenêtre {id} sans menu inscrit", id = window_id).to_string(),
            )
        })?;
        let path =
            OwnedObjectPath::try_from(path).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok((service, path))
    }

    async fn get_menus(&self) -> Vec<(u32, String, OwnedObjectPath)> {
        lock(&self.registry)
            .all()
            .into_iter()
            .filter_map(|(w, s, p)| Some((w, s, OwnedObjectPath::try_from(p).ok()?)))
            .collect()
    }

    #[zbus(signal)]
    async fn window_registered(
        emitter: &SignalEmitter<'_>,
        window_id: u32,
        service: &str,
        menu_object_path: ObjectPath<'_>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn window_unregistered(emitter: &SignalEmitter<'_>, window_id: u32) -> zbus::Result<()>;
}

/// Registrar en place : la connexion qui tient le nom, la table, les
/// événements pour l'interface.
pub struct Handle {
    pub conn: zbus::Connection,
    pub registry: Arc<Mutex<Registry>>,
    pub events: tokio::sync::mpsc::UnboundedReceiver<Event>,
    watch: tokio::task::JoinHandle<()>,
}

/// Publie le registrar et prend le nom s'il est libre ; `Ok(None)` si un
/// autre programme le tient déjà (son menu global reste en place).
pub async fn start(conn: zbus::Connection) -> zbus::Result<Option<Handle>> {
    let (tx, events) = tokio::sync::mpsc::unbounded_channel();
    let registry = Arc::new(Mutex::new(Registry::default()));
    conn.object_server()
        .at(
            PATH,
            Server {
                registry: registry.clone(),
                tx: tx.clone(),
            },
        )
        .await?;
    let r = conn
        .request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::DoNotQueue.into())
        .await;
    match r {
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner)
        | Ok(zbus::fdo::RequestNameReply::AlreadyOwner) => {}
        Ok(_) | Err(zbus::Error::NameTaken) => {
            let _ = conn.object_server().remove::<Server, _>(PATH).await;
            return Ok(None);
        }
        Err(e) => {
            let _ = conn.object_server().remove::<Server, _>(PATH).await;
            return Err(e);
        }
    }
    let watch = tokio::spawn(watch_departures(conn.clone(), registry.clone(), tx));
    Ok(Some(Handle {
        conn,
        registry,
        events,
        watch,
    }))
}

/// Oublie les menus des applications qui quittent le bus.
async fn watch_departures(
    conn: zbus::Connection,
    registry: Arc<Mutex<Registry>>,
    tx: tokio::sync::mpsc::UnboundedSender<Event>,
) {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(&conn).await else {
        return;
    };
    let Ok(mut changes) = dbus.receive_name_owner_changed().await else {
        return;
    };
    while let Some(signal) = changes.next().await {
        let Ok(args) = signal.args() else { continue };
        if args.new_owner().is_some() || !args.name().starts_with(':') {
            continue;
        }
        let gone = lock(&registry).forget(args.name().as_str());
        if gone.is_empty() {
            continue;
        }
        if let Ok(emitter) = SignalEmitter::new(&conn, PATH) {
            for w in gone {
                let _ = Server::window_unregistered(&emitter, w).await;
            }
        }
        let _ = tx.send(Event::Changed);
    }
}

impl Handle {
    /// Rend le nom (réglage coupé) : les applications Qt reprennent leur
    /// propre barre de menus.
    pub async fn stop(self) {
        self.watch.abort();
        let _ = self.conn.release_name(NAME).await;
        let _ = self.conn.object_server().remove::<Server, _>(PATH).await;
    }

    /// Menu inscrit par le processus `pid` : (service, objet).
    pub fn menu_of(&self, pid: u32) -> Option<(String, String)> {
        lock(&self.registry)
            .for_pid(pid)
            .map(|i| (i.service.clone(), i.path.clone()))
    }

    /// Nombre de fenêtres inscrites.
    pub fn windows(&self) -> usize {
        lock(&self.registry).len()
    }
}

impl Drop for Handle {
    /// Abandon sans `stop` (abonnement de l'interface retiré) : la veille
    /// des départs s'arrête, et la connexion, refermée avec la dernière de
    /// ses copies, rend le nom.
    fn drop(&mut self) {
        self.watch.abort();
    }
}

/// Table du registrar vue par l'interface : la lire ne retient pas le nom.
pub type Shared = Arc<Mutex<Registry>>;

/// Ce que le registrar dit à l'interface.
#[derive(Debug, Clone)]
pub enum Notice {
    /// Nom pris : la table des inscriptions.
    Ready(Shared),
    /// Une inscription a changé.
    Changed,
    /// Un autre programme tient déjà le registrar.
    Taken(Owner),
    /// Bus de session injoignable.
    Failed(String),
}

/// Registrar du démon, tant que l'abonnement vit (menu global actif,
/// [`active`]) : le nom est pris à l'ouverture et rendu quand l'abonnement
/// est retiré.
pub fn stream() -> impl iced::futures::Stream<Item = Notice> {
    use iced::futures::SinkExt;
    iced::stream::channel(
        16,
        async move |mut out: iced::futures::channel::mpsc::Sender<Notice>| {
            let conn = match zbus::Connection::session().await {
                Ok(c) => c,
                Err(e) => {
                    let _ = out.send(Notice::Failed(e.to_string())).await;
                    return;
                }
            };
            let mut h = match start(conn.clone()).await {
                Ok(Some(h)) => h,
                Ok(None) => {
                    let _ = out.send(Notice::Taken(owner(&conn).await)).await;
                    return;
                }
                Err(e) => {
                    tracing::warn!("{}", crate::tr!("menu global : {e}", e = e));
                    let _ = out.send(Notice::Failed(e.to_string())).await;
                    return;
                }
            };
            drop(conn);
            tracing::info!(
                "{}",
                crate::i18n::tr("menu global : registrar tenu par hyprdesk")
            );
            if out.send(Notice::Ready(h.registry.clone())).await.is_err() {
                return;
            }
            while let Some(ev) = h.events.recv().await {
                let n = match ev {
                    Event::Changed => Notice::Changed,
                };
                if out.send(n).await.is_err() {
                    break;
                }
            }
        },
    )
}

/// Connexion des lectures de menus, distincte de celle qui tient le nom :
/// la garder ne retient pas le registrar.
static QUERY: tokio::sync::OnceCell<zbus::Connection> = tokio::sync::OnceCell::const_new();

async fn query_bus() -> Result<&'static zbus::Connection, String> {
    QUERY
        .get_or_try_init(zbus::Connection::session)
        .await
        .map_err(|e| e.to_string())
}

/// Menu exporté de la fenêtre active, tel que la barre le montre.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    /// Classe de la fenêtre lue : la barre ne le montre que pour elle.
    pub class: String,
    pub service: String,
    pub path: String,
    pub titles: Vec<TopMenu>,
}

/// Menu inscrit par le processus de la fenêtre active, et ses titres ; rien
/// sans inscription, sans titre ou si l'application ne répond pas.
pub async fn read_active(registry: Shared) -> Option<Menu> {
    if lock(&registry).is_empty() {
        return None;
    }
    let (class, pid) = crate::hypr::active_window_pid_async().await?;
    let (service, path) = lock(&registry)
        .for_pid(pid)
        .map(|i| (i.service.clone(), i.path.clone()))?;
    let conn = query_bus().await.ok()?;
    let titles = match titles(conn, &service, &path).await {
        Ok(t) => t,
        Err(e) => {
            tracing::debug!("{}", crate::tr!("menu global : {e}", e = e));
            return None;
        }
    };
    (!titles.is_empty()).then_some(Menu {
        class,
        service,
        path,
        titles,
    })
}

/// Entrées du sous-menu `id` (un titre de la barre), coches et grisés relus.
pub async fn entries(
    service: &str,
    path: &str,
    id: i32,
) -> Result<Vec<crate::config::MenuEntry>, String> {
    crate::tray::submenu(query_bus().await?, service, path, id).await
}

/// Clic sur l'entrée `id` : l'application agit.
pub async fn activate(service: &str, path: &str, id: i32) {
    if let Ok(conn) = query_bus().await {
        crate::tray::clicked(conn, service, path, id).await;
    }
}

/// Emplacements du module GTK 3 qui exporte le menu des applications GTK 3
/// (`appmenu-gtk-module`, paquet `appmenu-gtk-module` ou `libappmenu-gtk3`).
const GTK3_MODULE: &[&str] = &[
    "/usr/lib/gtk-3.0/modules/libappmenu-gtk-module.so",
    "/usr/lib64/gtk-3.0/modules/libappmenu-gtk-module.so",
    "/usr/lib/x86_64-linux-gnu/gtk-3.0/modules/libappmenu-gtk-module.so",
    "/usr/lib/aarch64-linux-gnu/gtk-3.0/modules/libappmenu-gtk-module.so",
];

/// Module GTK 3 du menu global installé : sans lui, les applications GTK 3
/// gardent leur menu dans leur fenêtre.
pub fn gtk3_module_installed() -> bool {
    GTK3_MODULE
        .iter()
        .any(|p| std::path::Path::new(p).is_file())
}

/// Qui tient le registrar dans la session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// hyprdesk (ce processus, ou le démon).
    Hyprdesk,
    /// Un autre programme : son nom de processus, s'il a pu être lu.
    Other(Option<String>),
    Free,
}

/// Nom du processus `pid` (`/proc/<pid>/comm`).
fn process_name(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Propriétaire du registrar d'après le nom de son processus.
pub fn owner_from(pid: Option<u32>, comm: Option<String>) -> Owner {
    match (pid, comm) {
        (None, _) => Owner::Free,
        (Some(_), Some(c))
            if c == "hyprdesk" || c.starts_with("hyprdesk-") || c.starts_with("kinesis-") =>
        {
            Owner::Hyprdesk
        }
        (Some(_), c) => Owner::Other(c),
    }
}

/// Propriétaire actuel du registrar sur le bus `conn`.
pub async fn owner(conn: &zbus::Connection) -> Owner {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else {
        return Owner::Free;
    };
    let name = zbus::names::BusName::try_from(NAME).expect("nom du registrar valide");
    let pid = dbus.get_connection_unix_process_id(name).await.ok();
    owner_from(pid, pid.and_then(process_name))
}

/// Section de `hyprdesk doctor` (MLG-367) : le réglage, qui tient le
/// registrar, les fenêtres inscrites, le module GTK 3.
pub async fn rapport(setting: crate::config::GlobalMenu) -> String {
    let follow = follow_mouse();
    let enabled = active(setting, follow);
    let why = auto_reason(setting, follow);
    let conn = zbus::Connection::session().await.ok();
    let (owner, windows) = match &conn {
        Some(c) => {
            let o = owner(c).await;
            let n = if o == Owner::Free {
                None
            } else {
                registered_windows(c).await
            };
            (Some(o), n)
        }
        None => (None, None),
    };
    render_rapport(
        enabled,
        why.as_deref(),
        owner.as_ref(),
        windows,
        gtk3_module_installed(),
    )
}

/// Fenêtres inscrites auprès du registrar en place (`GetMenus`).
async fn registered_windows(conn: &zbus::Connection) -> Option<usize> {
    let reply = conn
        .call_method(Some(NAME), PATH, Some(NAME), "GetMenus", &())
        .await
        .ok()?;
    let menus: Vec<(u32, String, OwnedObjectPath)> = reply.body().deserialize().ok()?;
    Some(menus.len())
}

/// Texte de la section de `doctor` pour un état relevé ; `why` : la raison
/// de l'automatique ([`auto_reason`]) ; `owner` absent : bus de session
/// injoignable.
pub fn render_rapport(
    enabled: bool,
    why: Option<&str>,
    owner: Option<&Owner>,
    windows: Option<usize>,
    gtk3: bool,
) -> String {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    let mut out = vec![format!(
        "{} {}",
        tr("Menu global (Réglages → Barre) :"),
        match (enabled, why) {
            (_, Some(why)) => why.to_string(),
            (true, None) => tr("activé"),
            (false, None) => tr("désactivé"),
        }
    )];
    let registrar = match (owner, enabled) {
        (None, _) => tr("bus de session injoignable"),
        (Some(Owner::Hyprdesk), _) => crate::tr!(
            "tenu par hyprdesk — {n} fenêtre(s) inscrite(s)",
            n = windows.unwrap_or(0)
        )
        .to_string(),
        (Some(Owner::Other(name)), true) => crate::tr!(
            "tenu par {name} : hyprdesk ne montre pas ses menus",
            name = name.as_deref().unwrap_or("?")
        )
        .to_string(),
        (Some(Owner::Other(name)), false) => {
            crate::tr!("tenu par {name}", name = name.as_deref().unwrap_or("?")).to_string()
        }
        (Some(Owner::Free), true) => tr("libre : le démon hyprdesk ne le tient pas (arrêté ?)"),
        (Some(Owner::Free), false) => tr("libre : les applications Qt gardent leur barre de menus"),
    };
    out.push(format!("  {} {registrar}", tr("registrar :")));
    out.push(format!(
        "  GTK 3 : {}",
        if gtk3 {
            tr("appmenu-gtk-module installé")
        } else {
            tr("appmenu-gtk-module absent — les applications GTK 3 gardent leur menu dans leur fenêtre")
        }
    ));
    out.join("\n")
}

/// Titres du premier niveau du menu `(service, path)`, lus à l'application
/// (elle remplit d'abord sa racine : `AboutToShow(0)`).
pub async fn titles(
    conn: &zbus::Connection,
    service: &str,
    path: &str,
) -> Result<Vec<TopMenu>, String> {
    let _ = conn
        .call_method(
            Some(service),
            path,
            Some("com.canonical.dbusmenu"),
            "AboutToShow",
            &(0i32,),
        )
        .await;
    // Deux niveaux : un sous-menu se reconnaît aussi à ses enfants.
    let tree = crate::tray::layout_at(conn, service, path, 0, 2).await?;
    Ok(top_menus(&unwrap_root(tree)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(id: i32, label: &str, children: Vec<Node>) -> Node {
        Node {
            id,
            label: label.into(),
            submenu: true,
            children,
            ..Default::default()
        }
    }

    fn item(id: i32, label: &str) -> Node {
        Node {
            id,
            label: label.into(),
            ..Default::default()
        }
    }

    #[test]
    fn inscrire_remplacer_retirer() {
        let mut r = Registry::default();
        assert!(r.register(7, ":1.4", "/MenuBar/1", Some(100)));
        // La même inscription ne change rien.
        assert!(!r.register(7, ":1.4", "/MenuBar/1", Some(100)));
        // Un autre chemin pour la même fenêtre la remplace.
        assert!(r.register(7, ":1.4", "/MenuBar/2", Some(100)));
        assert_eq!(r.len(), 1);
        assert_eq!(r.for_window(7).unwrap().path, "/MenuBar/2");
        // Chemin `/` : l'application retire son menu.
        assert!(r.register(7, ":1.4", "/", Some(100)));
        assert!(r.is_empty());
        assert!(!r.unregister(7));
        assert!(!r.register(8, ":1.4", "", None));
    }

    #[test]
    fn menu_d_un_processus_le_plus_recent() {
        let mut r = Registry::default();
        r.register(1, ":1.4", "/MenuBar/1", Some(100));
        r.register(2, ":1.9", "/menu", Some(200));
        r.register(3, ":1.4", "/MenuBar/3", Some(100));
        assert_eq!(r.for_pid(100).unwrap().window, 3);
        assert_eq!(r.for_pid(200).unwrap().service, ":1.9");
        assert!(r.for_pid(300).is_none());
        // Inscription sans PID connu : jamais rapprochée d'une fenêtre.
        r.register(4, ":1.12", "/m", None);
        assert!(r.for_pid(0).is_none());
        // La fenêtre 3 refermée : la 1 reprend.
        r.unregister(3);
        assert_eq!(r.for_pid(100).unwrap().window, 1);
        // Réinscrire la 1 la rend la plus récente.
        r.register(5, ":1.4", "/MenuBar/5", Some(100));
        r.register(1, ":1.4", "/MenuBar/1b", Some(100));
        assert_eq!(r.for_pid(100).unwrap().window, 1);
    }

    #[test]
    fn service_parti_oublie() {
        let mut r = Registry::default();
        r.register(9, ":1.4", "/a", Some(1));
        r.register(2, ":1.4", "/b", Some(1));
        r.register(5, ":1.5", "/c", Some(2));
        assert_eq!(r.forget(":1.4"), vec![2, 9]);
        assert!(r.forget(":1.4").is_empty());
        assert_eq!(r.all(), vec![(5, ":1.5".into(), "/c".into())]);
    }

    #[test]
    fn table_bornee() {
        let mut r = Registry::default();
        for w in 0..(MAX_INSCRIPTIONS as u32 + 3) {
            r.register(w, ":1.4", "/m", Some(1));
        }
        assert_eq!(r.len(), MAX_INSCRIPTIONS);
        // Les plus anciennes sont parties.
        assert!(r.for_window(0).is_none());
        assert!(r.for_window(2).is_none());
        assert!(r.for_window(3).is_some());
        let all = r.all();
        assert!(all.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn titres_du_premier_niveau() {
        let tree = vec![
            sub(1, "Fichier", vec![item(10, "Ouvrir")]),
            item(2, "Entrée seule"),
            Node {
                separator: true,
                ..Default::default()
            },
            Node {
                visible: false,
                ..sub(3, "Caché", vec![])
            },
            // Sous-menu encore vide (rempli par AboutToShow) : il a son titre.
            sub(4, " Édition ", vec![]),
            Node {
                enabled: false,
                ..sub(5, "Outils", vec![item(50, "x")])
            },
            sub(6, "  ", vec![item(60, "sans nom")]),
        ];
        let t = top_menus(&tree);
        assert_eq!(
            t,
            vec![
                TopMenu {
                    id: 1,
                    label: "Fichier".into(),
                    enabled: true
                },
                TopMenu {
                    id: 4,
                    label: "Édition".into(),
                    enabled: true
                },
                TopMenu {
                    id: 5,
                    label: "Outils".into(),
                    enabled: false
                },
            ]
        );
        let many: Vec<Node> = (0..40).map(|i| sub(i, "M", vec![])).collect();
        assert_eq!(top_menus(&many).len(), MAX_TITLES);
    }

    #[test]
    fn proprietaire_du_registrar() {
        assert_eq!(owner_from(None, None), Owner::Free);
        assert_eq!(
            owner_from(Some(4), Some("hyprdesk".into())),
            Owner::Hyprdesk
        );
        assert_eq!(
            owner_from(Some(4), Some("hyprdesk-portal".into())),
            Owner::Hyprdesk
        );
        assert_eq!(
            owner_from(Some(4), Some("appmenu-registr".into())),
            Owner::Other(Some("appmenu-registr".into()))
        );
        assert_eq!(owner_from(Some(4), None), Owner::Other(None));
    }

    /// Menu d'essai servi par l'« application » : une barre à deux menus.
    struct FakeMenu;

    type Layout = (
        i32,
        std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
        Vec<zbus::zvariant::OwnedValue>,
    );

    fn entry(
        id: i32,
        props: &[(&str, zbus::zvariant::Value<'_>)],
        children: Vec<Layout>,
    ) -> Layout {
        (
            id,
            props
                .iter()
                .map(|(k, v)| (k.to_string(), v.try_to_owned().unwrap()))
                .collect(),
            children
                .into_iter()
                .map(|c| {
                    zbus::zvariant::OwnedValue::try_from(zbus::zvariant::Value::from(c)).unwrap()
                })
                .collect(),
        )
    }

    #[zbus::interface(name = "com.canonical.dbusmenu")]
    impl FakeMenu {
        fn about_to_show(&self, _id: i32) -> bool {
            false
        }

        fn get_layout(&self, parent: i32, _depth: i32, _props: Vec<String>) -> (u32, Layout) {
            use zbus::zvariant::Value;
            let open = entry(
                10,
                &[
                    ("label", Value::from("_Ouvrir")),
                    ("shortcut", Value::from(vec![vec!["Control", "o"]])),
                ],
                vec![],
            );
            let file = entry(
                1,
                &[
                    ("label", Value::from("_Fichier")),
                    ("children-display", Value::from("submenu")),
                ],
                vec![open],
            );
            let help = entry(
                2,
                &[
                    ("label", Value::from("Aide")),
                    ("children-display", Value::from("submenu")),
                ],
                vec![],
            );
            // L'arbre sous l'entrée demandée.
            match parent {
                1 => (1, file),
                2 => (1, help),
                _ => (1, entry(0, &[], vec![file, help])),
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn registrar_sur_le_bus() {
        let shell = zbus::Connection::session().await.unwrap();
        let mut h = start(shell.clone()).await.unwrap().expect("nom libre");
        assert_eq!(
            owner(&shell).await,
            owner_from(Some(std::process::id()), process_name(std::process::id()))
        );
        // Un second registrar ne prend pas le nom.
        let other = zbus::Connection::session().await.unwrap();
        assert!(start(other).await.unwrap().is_none());

        // L'application sert son menu et l'inscrit.
        let app = zbus::Connection::session().await.unwrap();
        let app_name = app.unique_name().unwrap().to_string();
        app.object_server()
            .at("/MenuBar/1", FakeMenu)
            .await
            .unwrap();
        let path = ObjectPath::try_from("/MenuBar/1").unwrap();
        app.call_method(
            Some(NAME),
            PATH,
            Some(NAME),
            "RegisterWindow",
            &(42u32, &path),
        )
        .await
        .unwrap();
        assert_eq!(h.events.recv().await, Some(Event::Changed));
        let me = std::process::id();
        assert_eq!(h.menu_of(me), Some((app_name.clone(), "/MenuBar/1".into())));
        assert_eq!(h.windows(), 1);

        let reply = app
            .call_method(Some(NAME), PATH, Some(NAME), "GetMenuForWindow", &(42u32,))
            .await
            .unwrap();
        let (service, p): (String, OwnedObjectPath) = reply.body().deserialize().unwrap();
        assert_eq!(
            (service.as_str(), p.as_str()),
            (app_name.as_str(), "/MenuBar/1")
        );
        assert!(
            app.call_method(Some(NAME), PATH, Some(NAME), "GetMenuForWindow", &(7u32,))
                .await
                .is_err()
        );
        let menus: Vec<(u32, String, OwnedObjectPath)> = app
            .call_method(Some(NAME), PATH, Some(NAME), "GetMenus", &())
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert_eq!(menus.len(), 1);

        // Titres et sous-menu, par le client de la zone de notification.
        let t = titles(&shell, &app_name, "/MenuBar/1").await.unwrap();
        assert_eq!(
            t.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(),
            ["Fichier", "Aide"]
        );
        let entries = crate::tray::submenu(&shell, &app_name, "/MenuBar/1", 1)
            .await
            .unwrap();
        assert!(entries.iter().any(|e| matches!(
            e,
            crate::config::MenuEntry::Item { label, detail: Some(d), .. }
                if label == "Ouvrir" && d.ends_with("+O")
        )));

        // L'application quitte le bus : son menu est oublié.
        drop(app);
        assert_eq!(h.events.recv().await, Some(Event::Changed));
        assert_eq!(h.windows(), 0);

        // Réglage coupé : le nom est rendu.
        h.stop().await;
        assert_eq!(owner(&shell).await, Owner::Free);

        // Abonnement retiré sans `stop` : la connexion abandonnée rend le nom.
        let gone = zbus::Connection::session().await.unwrap();
        let h = start(gone.clone()).await.unwrap().expect("nom libre");
        assert_eq!(
            owner(&shell).await,
            owner_from(Some(std::process::id()), process_name(std::process::id()))
        );
        drop((h, gone));
        let mut free = false;
        for _ in 0..50 {
            if owner(&shell).await == Owner::Free {
                free = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(free, "nom gardé après l'abandon du registrar");
    }

    #[test]
    fn rapport_du_doctor() {
        let r = render_rapport(true, None, Some(&Owner::Hyprdesk), Some(2), true);
        assert!(r.lines().next().unwrap().ends_with("activé"), "{r}");
        assert!(r.contains("hyprdesk") && r.contains('2'), "{r}");
        assert!(r.contains("appmenu-gtk-module installé"), "{r}");
        let r = render_rapport(
            true,
            None,
            Some(&Owner::Other(Some("plasmashell".into()))),
            None,
            false,
        );
        assert!(r.contains("plasmashell") && r.contains("absent"), "{r}");
        let r = render_rapport(false, None, Some(&Owner::Free), None, false);
        assert!(r.contains("désactivé") && r.contains("Qt"), "{r}");
        assert!(render_rapport(true, None, None, None, true).contains("injoignable"));
        assert_eq!(
            render_rapport(true, None, Some(&Owner::Free), None, true)
                .lines()
                .count(),
            3
        );
    }

    #[test]
    fn actif_selon_le_suivi_du_focus() {
        use crate::config::GlobalMenu;
        // automatique (défaut) : actif seulement si le focus ne suit pas la souris
        assert_eq!(GlobalMenu::default(), GlobalMenu::Auto);
        assert!(
            !active(GlobalMenu::Auto, Some(1)),
            "le focus suit la souris"
        );
        for f in [0, 2, 3] {
            assert!(active(GlobalMenu::Auto, Some(f)), "follow_mouse = {f}");
        }
        assert!(!active(GlobalMenu::Auto, None), "Hyprland muet");
        // choix explicite : le suivi du focus n'y fait rien
        for f in [None, Some(0), Some(1), Some(2)] {
            assert!(active(GlobalMenu::On, f));
            assert!(!active(GlobalMenu::Off, f));
            assert_eq!(auto_reason(GlobalMenu::On, f), None);
            assert_eq!(auto_reason(GlobalMenu::Off, f), None);
        }
        let inactif = auto_reason(GlobalMenu::Auto, Some(1)).unwrap();
        assert!(inactif.contains("inactif") && inactif.contains("suit la souris"));
        assert!(
            auto_reason(GlobalMenu::Auto, Some(0))
                .unwrap()
                .contains("actif,")
        );
        assert!(
            auto_reason(GlobalMenu::Auto, None)
                .unwrap()
                .contains("inactif")
        );
        // la raison remplace « activé » dans doctor
        let r = render_rapport(false, Some(&inactif), Some(&Owner::Free), None, true);
        assert!(r.lines().next().unwrap().ends_with(inactif.as_str()), "{r}");
    }

    #[test]
    fn racine_enveloppee() {
        let wrapped = vec![sub(
            1,
            "",
            vec![sub(2, "Fichier", vec![]), sub(3, "Aide", vec![])],
        )];
        let t = top_menus(&unwrap_root(wrapped));
        assert_eq!(
            t.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(),
            ["Fichier", "Aide"]
        );
        // Une barre ordinaire reste telle quelle.
        let plain = vec![sub(2, "Fichier", vec![]), sub(3, "Aide", vec![])];
        assert_eq!(unwrap_root(plain.clone()), plain);
        // Un seul sous-menu nommé n'est pas une enveloppe.
        let one = vec![sub(2, "Fichier", vec![item(4, "Ouvrir")])];
        assert_eq!(top_menus(&unwrap_root(one)).len(), 1);
    }
}
