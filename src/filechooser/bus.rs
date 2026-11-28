//! Service D-Bus du dialogue de fichiers hyprdesk (MLG-380) : le socle
//! `hyprdesk-portal` (MLG-384) tient [`BUS_NAME`] et sert
//! `org.freedesktop.impl.portal.FileChooser` à [`OBJECT_PATH`], que
//! `xdg-desktop-portal` appelle quand `file_dialog = "hyprdesk"`
//! ([`servir_au_socle`]). Le socle ne dessine rien : il passe chaque appel
//! tel quel au démon, qui sert la même interface sous le nom privé
//! [`UI_BUS_NAME`](super::UI_BUS_NAME) ([`start`]), et à gtk si le démon ne
//! répond pas.
//!
//! Chaque appel, dans le démon :
//!
//! 1. publie l'objet `org.freedesktop.impl.portal.Request` au chemin
//!    `handle` reçu (sa méthode `Close` : l'application renonce ; le socle
//!    publie le sien et y passe le `Close` reçu) ; le départ de l'application
//!    du bus (nom lu du `handle`) vaut `Close` ([`abandon`], MLG-424) ;
//! 2. confie la demande à l'interface ([`Event::Ask`]) avec un
//!    [`Responder`] ; l'interface dit qu'elle a ouvert la carte
//!    ([`Responder::shown`]), puis répond ([`Responder::send`]) ;
//! 3. si l'interface n'est pas là, laisse tomber la demande ou ne l'ouvre
//!    pas dans les [`SHOWN_TIMEOUT`], la demande est relayée telle quelle à
//!    l'implémentation gtk (`xdg-desktop-portal-gtk`) : le dialogue de GTK
//!    plutôt qu'aucun ;
//! 4. retire l'objet et rend `(réponse, résultats)`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use zbus::object_server::ObjectServer;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use super::{
    Choice, Filter, Method, OBJECT_PATH, RESPONSE_CANCELLED, RESPONSE_OK, RESPONSE_OTHER, Request,
    reply_filter, results,
};
use crate::filedialog::{Backend, FILECHOOSER};

/// Délai laissé à l'interface pour ouvrir la carte avant le relais à gtk.
pub const SHOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Résultats d'un appel.
pub type Reply = (u32, HashMap<String, OwnedValue>);

/// Ce que l'utilisateur a fait de la carte.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Choisi : chemins, valeurs des `choices`, filtre en place.
    Chosen {
        paths: Vec<std::path::PathBuf>,
        choices: Vec<Choice>,
        filter: Option<Filter>,
    },
    Cancelled,
}

struct Slots {
    shown: Option<oneshot::Sender<()>>,
    answer: Option<oneshot::Sender<Answer>>,
}

/// Réponse attendue par le service (une seule). Lâché sans
/// [`shown`](Responder::shown) : la demande part à gtk ; lâché après, sans
/// réponse : fin « autre ».
#[derive(Clone)]
pub struct Responder(Arc<Mutex<Slots>>);

impl std::fmt::Debug for Responder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Responder")
    }
}

impl Responder {
    fn slots(&self) -> std::sync::MutexGuard<'_, Slots> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sans service au bout (aperçu, tests de l'interface).
    pub fn detached() -> Responder {
        Responder(Arc::new(Mutex::new(Slots {
            shown: None,
            answer: None,
        })))
    }

    /// Un `Responder` relié à ses deux bouts : `shown`, puis la réponse
    /// (ce que [`Broker::ask`] attend ; les tests de la carte aussi).
    pub fn channel() -> (Responder, oneshot::Receiver<()>, oneshot::Receiver<Answer>) {
        let (shown_tx, shown_rx) = oneshot::channel();
        let (answer_tx, answer_rx) = oneshot::channel();
        let r = Responder(Arc::new(Mutex::new(Slots {
            shown: Some(shown_tx),
            answer: Some(answer_tx),
        })));
        (r, shown_rx, answer_rx)
    }

    /// La carte est ouverte : le service ne relaiera plus à gtk.
    pub fn shown(&self) {
        if let Some(tx) = self.slots().shown.take() {
            let _ = tx.send(());
        }
    }

    /// Répond (sans effet si déjà répondu).
    pub fn send(&self, a: Answer) {
        let mut s = self.slots();
        // La réponse d'abord : le service qui voit `shown` se fermer la trouve.
        let shown = s.shown.take();
        if let Some(tx) = s.answer.take() {
            let _ = tx.send(a);
        }
        drop(shown);
    }
}

/// Ce que le service demande à l'interface.
#[derive(Debug, Clone)]
pub enum Event {
    /// Ouvrir une carte pour cette demande.
    Ask {
        id: u64,
        req: Box<Request>,
        reply: Responder,
    },
    /// Fermer la carte `id` : l'application a renoncé, ou elle part à gtk.
    Close { id: u64 },
}

/// Ce que devient une demande.
#[derive(Debug)]
pub enum Outcome {
    Done(Reply),
    /// L'interface ne l'a pas prise : à relayer (avec l'attente de `Close`).
    Relay(oneshot::Receiver<()>),
}

/// Le lien entre le service et l'interface.
pub struct Broker {
    ui: Option<mpsc::UnboundedSender<Event>>,
    next: AtomicU64,
    shown_timeout: Duration,
}

impl Broker {
    /// `ui` : `None` quand le démon n'a pas d'interface (tout part à gtk).
    pub fn new(ui: Option<mpsc::UnboundedSender<Event>>) -> Broker {
        Broker {
            ui,
            next: AtomicU64::new(1),
            shown_timeout: SHOWN_TIMEOUT,
        }
    }

    fn close(&self, id: u64) {
        if let Some(ui) = &self.ui {
            let _ = ui.send(Event::Close { id });
        }
    }

    /// Confie `req` à l'interface et attend sa réponse, ou `close`.
    pub async fn ask(&self, req: Request, mut close: oneshot::Receiver<()>) -> Outcome {
        let Some(ui) = &self.ui else {
            return Outcome::Relay(close);
        };
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (reply, shown_rx, answer_rx) = Responder::channel();
        let (choices, filters) = (req.choices.clone(), req.filters.clone());
        let ev = Event::Ask {
            id,
            req: Box::new(req),
            reply,
        };
        if ui.send(ev).is_err() {
            return Outcome::Relay(close);
        }
        // Un `send` sans `shown` ferme aussi `shown` : la réponse compte.
        let mut answer_rx = answer_rx;
        tokio::select! {
            r = tokio::time::timeout(self.shown_timeout, shown_rx) => {
                if !matches!(r, Ok(Ok(()))) {
                    // Réponse donnée sans passer par `shown` ?
                    match answer_rx.try_recv() {
                        Ok(a) => return Outcome::Done(reply_of(a, &choices, &filters)),
                        Err(_) => {
                            self.close(id);
                            return Outcome::Relay(close);
                        }
                    }
                }
            }
            _ = &mut close => {
                self.close(id);
                return Outcome::Done((RESPONSE_OTHER, HashMap::new()));
            }
        }
        tokio::select! {
            a = &mut answer_rx => match a {
                Ok(a) => Outcome::Done(reply_of(a, &choices, &filters)),
                Err(_) => Outcome::Done((RESPONSE_OTHER, HashMap::new())),
            },
            _ = &mut close => {
                self.close(id);
                Outcome::Done((RESPONSE_OTHER, HashMap::new()))
            }
        }
    }
}

/// Réponse du bus pour un choix de l'utilisateur. Les `choices` ne sont
/// rendus que si la demande en avait ; le filtre choisi l'est toujours, sauf
/// « tout » sans filtre demandé ([`reply_filter`], MLG-414).
fn reply_of(a: Answer, asked_choices: &[Choice], asked_filters: &[Filter]) -> Reply {
    match a {
        Answer::Cancelled => (RESPONSE_CANCELLED, HashMap::new()),
        Answer::Chosen {
            paths,
            choices,
            filter,
        } => {
            let choices = if asked_choices.is_empty() {
                Vec::new()
            } else {
                choices
            };
            let filter = reply_filter(asked_filters, filter);
            (RESPONSE_OK, results(&paths, &choices, filter.as_ref()))
        }
    }
}

/// L'implémentation servie.
pub struct Chooser {
    broker: Broker,
    /// Le socle : chaque appel passe tel quel à ce nom (la carte du démon,
    /// [`UI_BUS_NAME`](super::UI_BUS_NAME)), à gtk s'il ne répond pas.
    /// `None` : le démon, qui montre la carte.
    via: Option<&'static str>,
}

impl Chooser {
    #[allow(clippy::too_many_arguments)]
    async fn serve(
        &self,
        method: Method,
        conn: &zbus::Connection,
        server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
    ) -> Reply {
        // Sans objet Request, le canal reste ouvert (`garde`) : la demande
        // continue, l'application ne peut pas renoncer, elle attend la réponse.
        let (garde, close_rx) =
            match crate::portal_socle::publier_request(server, &handle.as_ref()).await {
                Ok(rx) => (None, rx),
                Err(e) => {
                    tracing::warn!("dialogue de fichiers : objet Request {handle} : {e}");
                    let (tx, rx) = oneshot::channel();
                    (Some(tx), rx)
                }
            };
        // `Close`, ou le départ de l'application du bus : la demande finit.
        let close_rx = abandon(conn, &handle.as_ref(), close_rx);
        let args = (app_id.as_str(), parent_window.as_str(), title.as_str());
        let reply = match self.via {
            Some(via) => {
                forward(
                    conn,
                    via,
                    method,
                    handle.as_ref(),
                    args,
                    &options,
                    fermeture(close_rx),
                )
                .await
            }
            None => {
                let mut req = Request::parse(method, &app_id, &parent_window, &title, &options);
                req.caller = crate::portal_socle::appelant(handle.as_str());
                match self.broker.ask(req, close_rx).await {
                    Outcome::Done(r) => r,
                    Outcome::Relay(close) => {
                        relay(
                            conn,
                            method,
                            handle.as_ref(),
                            args,
                            &options,
                            fermeture(close),
                        )
                        .await
                    }
                }
            }
        };
        crate::portal_socle::retirer_request(server, &handle.as_ref()).await;
        drop(garde);
        reply
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Chooser {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Reply {
        let m = Method::Open;
        self.serve(
            m,
            conn,
            server,
            handle,
            app_id,
            parent_window,
            title,
            options,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Reply {
        let m = Method::Save;
        self.serve(
            m,
            conn,
            server,
            handle,
            app_id,
            parent_window,
            title,
            options,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Reply {
        let m = Method::SaveMany;
        self.serve(
            m,
            conn,
            server,
            handle,
            app_id,
            parent_window,
            title,
            options,
        )
        .await
    }

    /// Version de l'interface (celle de xdg-desktop-portal-gtk).
    #[zbus(property)]
    fn version(&self) -> u32 {
        4
    }
}

/// `Close` de l'application, en futur qui ne finit jamais si l'objet
/// `Request` part sans lui : un futur fini ne se repolle pas, et l'appel
/// passe parfois à deux implémentations de suite (le démon, puis gtk).
pub type Fermeture = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

fn fermeture(rx: oneshot::Receiver<()>) -> Fermeture {
    Box::pin(async move {
        if rx.await.is_err() {
            std::future::pending::<()>().await
        }
    })
}

/// La fin de la demande voulue par l'application, sur un seul canal (celui
/// qu'attendent la carte et le relais) : son `Close`, ou son départ du bus
/// (MLG-424) — le portail lâche alors la demande sans le dire au backend, et
/// sans ce guet la carte resterait ouverte. Le guet finit avec la demande.
fn abandon(
    conn: &zbus::Connection,
    handle: &ObjectPath<'_>,
    close: oneshot::Receiver<()>,
) -> oneshot::Receiver<()> {
    let (mut tx, rx) = oneshot::channel();
    let caller = crate::portal_socle::appelant(handle.as_str());
    let conn = conn.clone();
    tokio::spawn(async move {
        let depart = async {
            match &caller {
                Some(c) => crate::portal_socle::depart(&conn, c).await,
                None => std::future::pending().await,
            }
        };
        let fini = tokio::select! {
            () = fermeture(close) => true,
            () = depart => {
                tracing::info!(
                    "dialogue de fichiers : {} a quitté le bus : demande close",
                    caller.as_deref().unwrap_or("?")
                );
                true
            }
            () = tx.closed() => false,
        };
        if fini {
            let _ = tx.send(());
        }
    });
    rx
}

/// Passe l'appel tel quel à l'implémentation `bus` (même objet, même
/// interface) ; un `Close` de l'application lui est passé aussi (fin
/// « autre »). Rend l'erreur du bus si elle ne répond pas.
async fn call_impl(
    conn: &zbus::Connection,
    bus: &str,
    method: Method,
    handle: &ObjectPath<'_>,
    (app_id, parent_window, title): (&str, &str, &str),
    options: &HashMap<String, OwnedValue>,
    close: &mut Fermeture,
) -> zbus::Result<Reply> {
    let body = (handle, app_id, parent_window, title, options);
    let call = conn.call_method(
        Some(bus),
        OBJECT_PATH,
        Some(FILECHOOSER),
        method.name(),
        &body,
    );
    tokio::select! {
        r = call => r.and_then(|m| m.body().deserialize::<Reply>()),
        () = close => {
            let _ = conn
                .call_method(
                    Some(bus),
                    handle,
                    Some("org.freedesktop.impl.portal.Request"),
                    "Close",
                    &(),
                )
                .await;
            Ok((RESPONSE_OTHER, HashMap::new()))
        }
    }
}

/// Relaie l'appel à l'implémentation gtk ; un `Close` de l'application est
/// relayé aussi. Une erreur (gtk absent…) : fin « autre », journalisée.
async fn relay(
    conn: &zbus::Connection,
    method: Method,
    handle: ObjectPath<'_>,
    args: (&str, &str, &str),
    options: &HashMap<String, OwnedValue>,
    mut close: Fermeture,
) -> Reply {
    let gtk = Backend::Gtk.bus_name();
    match call_impl(conn, &gtk, method, &handle, args, options, &mut close).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("dialogue de fichiers : relais à {gtk} : {e}");
            (RESPONSE_OTHER, HashMap::new())
        }
    }
}

/// Le socle passe l'appel à la carte du démon (`via`), qui répond, ou
/// relaie elle-même à gtk si elle ne s'ouvre pas ; démon absent (arrêté,
/// en redémarrage) : l'appel part à gtk — le dialogue de GTK plutôt
/// qu'aucun.
async fn forward(
    conn: &zbus::Connection,
    via: &str,
    method: Method,
    handle: ObjectPath<'_>,
    args: (&str, &str, &str),
    options: &HashMap<String, OwnedValue>,
    mut close: Fermeture,
) -> Reply {
    match call_impl(conn, via, method, &handle, args, options, &mut close).await {
        Ok(r) => r,
        Err(e) => {
            tracing::info!("dialogue de fichiers : carte du démon absente ({e}) : relais à gtk");
            relay(conn, method, handle, args, options, close).await
        }
    }
}

/// Prend `name` sans drapeau : primaire, ou en file derrière son teneur
/// actuel (repris quand il le rend), jamais pris de force — la même prise
/// que celle du socle (`portal_socle::prendre_le_nom`), pour un autre nom.
async fn request_name(
    conn: &zbus::Connection,
    name: &str,
) -> zbus::Result<zbus::fdo::RequestNameReply> {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "RequestName",
        &(name, 0u32),
    )
    .await?
    .body()
    .deserialize::<zbus::fdo::RequestNameReply>()
}

/// Publie l'implémentation sur `conn` et prend `name` ([`BUS_NAME`](super::BUS_NAME) pour le
/// socle, [`UI_BUS_NAME`](super::UI_BUS_NAME) pour la carte du démon), ou se met en file ;
/// `Ok(false)` si le nom est refusé.
pub async fn start(
    conn: &zbus::Connection,
    ui: Option<mpsc::UnboundedSender<Event>>,
    name: &str,
) -> zbus::Result<bool> {
    let chooser = Chooser {
        broker: Broker::new(ui),
        via: None,
    };
    conn.object_server().at(OBJECT_PATH, chooser).await?;
    use zbus::fdo::RequestNameReply;
    match request_name(conn, name).await? {
        RequestNameReply::PrimaryOwner
        | RequestNameReply::AlreadyOwner
        | RequestNameReply::InQueue => Ok(true),
        _ => {
            let _ = conn.object_server().remove::<Chooser, _>(OBJECT_PATH).await;
            Ok(false)
        }
    }
}

/// Le socle `hyprdesk-portal` sert le dialogue sous le nom du backend
/// (qu'il prend lui-même) : chaque appel passe à la carte du démon
/// ([`UI_BUS_NAME`](super::UI_BUS_NAME)), à gtk sans elle.
pub async fn servir_au_socle(conn: &zbus::Connection) -> zbus::Result<()> {
    let chooser = Chooser {
        broker: Broker::new(None),
        via: Some(super::UI_BUS_NAME),
    };
    conn.object_server().at(OBJECT_PATH, chooser).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filechooser::BUS_NAME;
    use std::path::PathBuf;

    fn req(choices: bool) -> Request {
        let mut r = Request::parse(Method::Open, "app", "", "Ouvrir", &HashMap::new());
        if choices {
            r.choices = vec![Choice::from_wire((
                "nb".into(),
                "NB".into(),
                vec![],
                "false".into(),
            ))];
        }
        r
    }

    fn broker(ms: u64) -> (Broker, mpsc::UnboundedReceiver<Event>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut b = Broker::new(Some(tx));
        b.shown_timeout = Duration::from_millis(ms);
        (b, rx)
    }

    fn uris(r: &Reply) -> Vec<String> {
        r.1["uris"].try_clone().unwrap().try_into().unwrap()
    }

    #[tokio::test]
    async fn sans_interface_la_demande_part_a_gtk() {
        let (_keep, close) = oneshot::channel();
        assert!(matches!(
            Broker::new(None).ask(req(false), close).await,
            Outcome::Relay(_)
        ));
        // Interface partie (récepteur lâché).
        let (b, rx) = broker(50);
        drop(rx);
        let (_keep, close) = oneshot::channel();
        assert!(matches!(b.ask(req(false), close).await, Outcome::Relay(_)));
    }

    #[tokio::test]
    async fn choix_de_l_utilisateur() {
        let (b, mut rx) = broker(500);
        let ui = tokio::spawn(async move {
            let Some(Event::Ask { reply, req, .. }) = rx.recv().await else {
                panic!("demande attendue");
            };
            assert_eq!(req.title, "Ouvrir");
            reply.shown();
            let mut c = req.choices.clone();
            c[0].value = "true".into();
            reply.send(Answer::Chosen {
                paths: vec![PathBuf::from("/a b")],
                choices: c,
                filter: None,
            });
        });
        let (_keep, close) = oneshot::channel();
        let Outcome::Done(r) = b.ask(req(true), close).await else {
            panic!("réponse attendue");
        };
        ui.await.unwrap();
        assert_eq!(r.0, RESPONSE_OK);
        assert_eq!(uris(&r), vec!["file:///a%20b".to_string()]);
        let ch: Vec<(String, String)> = r.1["choices"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(ch, vec![("nb".to_string(), "true".to_string())]);
        // Pas de filtre demandé : pas de `current_filter` rendu.
        assert!(!r.1.contains_key("current_filter"));
    }

    #[test]
    fn filtre_ajoute_rendu_sans_filtre_demande() {
        // MLG-414 : la carte offre ses types même sans filtre de
        // l'application ; celui que l'utilisateur choisit revient au portail.
        let offered = super::super::offered_filters(&[], false, |s| s.to_string());
        let chosen = |f: &Filter| Answer::Chosen {
            paths: vec![PathBuf::from("/a.png")],
            choices: Vec::new(),
            filter: Some(f.clone()),
        };
        let img = offered.iter().find(|f| f.name == "Images").unwrap();
        let r = reply_of(chosen(img), &[], &[]);
        let cf: super::super::WireFilter = r.1["current_filter"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(cf, img.to_wire());
        // « Tous les fichiers », laissé d'office : rien à dire.
        let r = reply_of(chosen(&offered[0]), &[], &[]);
        assert!(!r.1.contains_key("current_filter"));
    }

    #[tokio::test]
    async fn annule_par_l_utilisateur() {
        let (b, mut rx) = broker(500);
        tokio::spawn(async move {
            if let Some(Event::Ask { reply, .. }) = rx.recv().await {
                reply.shown();
                reply.send(Answer::Cancelled);
            }
        });
        let (_keep, close) = oneshot::channel();
        let Outcome::Done(r) = b.ask(req(false), close).await else {
            panic!("réponse attendue");
        };
        assert_eq!((r.0, r.1.len()), (RESPONSE_CANCELLED, 0));
    }

    #[tokio::test]
    async fn demande_laissee_tombee_ou_jamais_ouverte() {
        // Lâchée sans être ouverte : relais tout de suite.
        let (b, mut rx) = broker(5_000);
        tokio::spawn(async move {
            let _ = rx.recv().await;
        });
        let (_keep, close) = oneshot::channel();
        let t = std::time::Instant::now();
        assert!(matches!(b.ask(req(false), close).await, Outcome::Relay(_)));
        assert!(t.elapsed() < Duration::from_secs(2));
        // Gardée sans être ouverte : relais au délai, et la carte est fermée.
        let (b, mut rx) = broker(50);
        let (seen_tx, seen_rx) = oneshot::channel();
        tokio::spawn(async move {
            let mut keep = Vec::new();
            while let Some(ev) = rx.recv().await {
                match ev {
                    Event::Ask { reply, .. } => keep.push(reply),
                    Event::Close { id } => {
                        let _ = seen_tx.send(id);
                        break;
                    }
                }
            }
        });
        let (_keep, close) = oneshot::channel();
        assert!(matches!(b.ask(req(false), close).await, Outcome::Relay(_)));
        assert_eq!(seen_rx.await.unwrap(), 1);
    }

    #[tokio::test]
    async fn l_application_renonce() {
        let (b, mut rx) = broker(500);
        let (closed_tx, closed_rx) = oneshot::channel();
        let (close_tx, close) = oneshot::channel();
        let mut close_tx = Some(close_tx);
        tokio::spawn(async move {
            let mut keep = None;
            while let Some(ev) = rx.recv().await {
                match ev {
                    Event::Ask { reply, .. } => {
                        reply.shown();
                        keep = Some(reply);
                        if let Some(tx) = close_tx.take() {
                            let _ = tx.send(());
                        }
                    }
                    Event::Close { id } => {
                        let _ = closed_tx.send(id);
                        break;
                    }
                }
            }
            drop(keep);
        });
        let Outcome::Done(r) = b.ask(req(false), close).await else {
            panic!("réponse attendue");
        };
        assert_eq!(r.0, RESPONSE_OTHER);
        assert_eq!(closed_rx.await.unwrap(), 1);
    }

    #[tokio::test]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn service_sur_le_bus() {
        // Le service, sur sa connexion ; une carte qui choisit `/x`.
        let svc = zbus::Connection::session().await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        assert!(start(&svc, Some(tx), BUS_NAME).await.unwrap());
        tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                if let Event::Ask { reply, req, .. } = ev {
                    reply.shown();
                    let paths = if req.method == Method::Save {
                        vec![std::path::PathBuf::from("/x")]
                    } else {
                        Vec::new()
                    };
                    match req.method {
                        Method::Save => reply.send(Answer::Chosen {
                            paths,
                            choices: Vec::new(),
                            filter: None,
                        }),
                        _ => reply.send(Answer::Cancelled),
                    }
                }
            }
        });
        // Le portail, sur une autre connexion.
        let portal = zbus::Connection::session().await.unwrap();
        // Le handle nomme une application présente (le portail lui-même) :
        // sinon son départ du bus clorait la demande (MLG-424).
        let name = portal
            .unique_name()
            .unwrap()
            .trim_start_matches(':')
            .replace('.', "_");
        let handle =
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{name}/t"))
                .unwrap();
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let call = |m: &'static str| {
            let (portal, handle, opts) = (portal.clone(), handle.clone(), opts.clone());
            async move {
                portal
                    .call_method(
                        Some(BUS_NAME),
                        OBJECT_PATH,
                        Some(FILECHOOSER),
                        m,
                        &(&handle, "app", "", "Titre", opts),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize::<Reply>()
                    .unwrap()
            }
        };
        eprintln!("appel SaveFile");
        let r = tokio::time::timeout(Duration::from_secs(10), call("SaveFile"))
            .await
            .expect("SaveFile sans réponse");
        assert_eq!(r.0, RESPONSE_OK);
        assert_eq!(uris(&r), vec!["file:///x".to_string()]);
        eprintln!("appel OpenFile");
        let r = tokio::time::timeout(Duration::from_secs(10), call("OpenFile"))
            .await
            .expect("OpenFile sans réponse");
        assert_eq!(r.0, RESPONSE_CANCELLED);
        // Le relais à gtk n'est pas essayé ici : le bus privé l'activerait
        // (`xdg-desktop-portal-gtk`) et un vrai dialogue s'ouvrirait.
        // L'objet Request est retiré après la réponse.
        let left = portal
            .call_method(
                Some(BUS_NAME),
                &handle,
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .await;
        assert!(left.is_err());
    }

    #[tokio::test]
    async fn fermeture_de_l_application() {
        // `Close` reçu : le futur finit.
        let (tx, rx) = oneshot::channel();
        let mut f = fermeture(rx);
        tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), &mut f)
            .await
            .expect("Close reçu");
        // Objet Request parti sans `Close` : ne finit jamais, et se repolle
        // sans paniquer (l'appel passe au démon, puis à gtk).
        let (tx, rx) = oneshot::channel::<()>();
        drop(tx);
        let mut f = fermeture(rx);
        for _ in 0..2 {
            assert!(
                tokio::time::timeout(Duration::from_millis(20), &mut f)
                    .await
                    .is_err()
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn le_socle_passe_au_demon() {
        // Le démon sous son nom privé ; sa carte annule.
        let demon = zbus::Connection::session().await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        assert!(
            start(&demon, Some(tx), crate::filechooser::UI_BUS_NAME)
                .await
                .unwrap()
        );
        tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                if let Event::Ask { reply, .. } = ev {
                    reply.shown();
                    reply.send(Answer::Cancelled);
                }
            }
        });
        // Le socle sous le nom du backend.
        let socle = zbus::Connection::session().await.unwrap();
        servir_au_socle(&socle).await.unwrap();
        assert_eq!(
            crate::portal_socle::prendre_le_nom(&socle).await.unwrap(),
            zbus::fdo::RequestNameReply::PrimaryOwner
        );
        // Le portail appelle le backend : la réponse vient de la carte.
        let portal = zbus::Connection::session().await.unwrap();
        // Le handle nomme une application présente (le portail lui-même) :
        // sinon son départ du bus clorait la demande (MLG-424).
        let name = portal
            .unique_name()
            .unwrap()
            .trim_start_matches(':')
            .replace('.', "_");
        let handle =
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{name}/t"))
                .unwrap();
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let r = tokio::time::timeout(
            Duration::from_secs(10),
            portal.call_method(
                Some(BUS_NAME),
                OBJECT_PATH,
                Some(FILECHOOSER),
                "OpenFile",
                &(&handle, "app", "", "Titre", opts),
            ),
        )
        .await
        .expect("OpenFile sans réponse")
        .unwrap()
        .body()
        .deserialize::<Reply>()
        .unwrap();
        assert_eq!(r.0, RESPONSE_CANCELLED);
        // Le relais à gtk (démon absent) n'est pas essayé : le bus privé
        // activerait `xdg-desktop-portal-gtk`.
    }

    /// MLG-424 : la demande abandonnée ferme la carte, à travers le socle —
    /// `Request.Close` du portail transmis au démon, départ de l'application
    /// du bus (déjà partie, ou en cours de demande). Réponse « autre »
    /// chaque fois ; la carte ne relaie jamais à gtk (elle se dit ouverte).
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn abandon_sur_le_bus() {
        let demon = zbus::Connection::session().await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        assert!(
            start(&demon, Some(tx), crate::filechooser::UI_BUS_NAME)
                .await
                .unwrap()
        );
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let (closed_tx, mut closed) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let mut keep = Vec::new();
            while let Some(ev) = rx.recv().await {
                match ev {
                    Event::Ask { id, reply, .. } => {
                        reply.shown();
                        keep.push(reply);
                        let _ = asked_tx.send(id);
                    }
                    Event::Close { id } => {
                        let _ = closed_tx.send(id);
                    }
                }
            }
        });
        let socle = zbus::Connection::session().await.unwrap();
        servir_au_socle(&socle).await.unwrap();
        crate::portal_socle::prendre_le_nom(&socle).await.unwrap();
        let portal = zbus::Connection::session().await.unwrap();
        let handle_of = |c: &zbus::Connection| {
            let name = c
                .unique_name()
                .unwrap()
                .trim_start_matches(':')
                .replace('.', "_");
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{name}/t"))
                .unwrap()
        };
        let open = |handle: OwnedObjectPath| {
            let portal = portal.clone();
            tokio::spawn(async move {
                let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
                portal
                    .call_method(
                        Some(BUS_NAME),
                        OBJECT_PATH,
                        Some(FILECHOOSER),
                        "OpenFile",
                        &(&handle, "", "", "Titre", opts),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize::<Reply>()
                    .unwrap()
            })
        };
        let within = Duration::from_secs(5);
        async fn next(r: &mut mpsc::UnboundedReceiver<u64>) -> u64 {
            tokio::time::timeout(Duration::from_secs(5), r.recv())
                .await
                .unwrap()
                .unwrap()
        }

        // `Request.Close` du portail au socle : la carte du démon se ferme.
        let app = zbus::Connection::session().await.unwrap();
        let h = handle_of(&app);
        let call = open(h.clone());
        let id = next(&mut asked).await;
        portal
            .call_method(
                Some(BUS_NAME),
                &h,
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .await
            .unwrap();
        assert_eq!(next(&mut closed).await, id);
        let r = tokio::time::timeout(within, call).await.unwrap().unwrap();
        assert_eq!(r.0, RESPONSE_OTHER);

        // L'application quitte le bus pendant la carte : fermée aussi.
        let h = handle_of(&app);
        let call = open(h);
        let id = next(&mut asked).await;
        app.close().await.unwrap();
        assert_eq!(next(&mut closed).await, id);
        let r = tokio::time::timeout(within, call).await.unwrap().unwrap();
        assert_eq!(r.0, RESPONSE_OTHER);

        // Déjà partie à l'arrivée de la demande : close aussitôt.
        let h =
            OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_9999/t").unwrap();
        let r = tokio::time::timeout(within, open(h))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(r.0, RESPONSE_OTHER);
    }

    #[test]
    fn reponse_sans_service() {
        // Aperçu : répondre ne fait rien, et ne panique pas.
        let r = Responder::detached();
        r.shown();
        r.send(Answer::Cancelled);
    }
}
