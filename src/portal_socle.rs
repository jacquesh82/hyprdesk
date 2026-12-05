//! Socle du backend de portail hyprdesk (MLG-384) : le nom
//! `org.freedesktop.impl.portal.desktop.hyprdesk` tenu par un binaire dédié,
//! `hyprdesk-portal`, qui survit au redémarrage du démon. Les interfaces du
//! portail servies par hyprdesk s'y branchent une à une (FileChooser, puis
//! Wallpaper, Inhibit, Background — FDO.5 et suivants) ; sans interface
//! servie, le socle tient le nom et attend : le portail ne l'appelle pas.
//!
//! Chaque interface y réutilise le même modèle que l'API des backends : un
//! objet `org.freedesktop.impl.portal.Request` publié au chemin du `handle`
//! reçu (sa méthode `Close` : l'application renonce, la demande répond
//! « autre »), retiré proprement à la réponse, le tout journalisé.

use std::collections::HashMap;
use std::os::unix::ffi::OsStringExt;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::oneshot;
use zbus::Connection;
use zbus::fdo::RequestNameReply;
use zbus::object_server::ObjectServer;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

/// Le nom du backend de hyprdesk sur le bus de session (le même que celui du
/// dialogue de fichiers, MLG-380 : un seul backend par bureau).
pub const BUS_NAME: &str = crate::filechooser::BUS_NAME;
/// Le chemin que le portail appelle.
pub const OBJECT_PATH: &str = crate::filechooser::OBJECT_PATH;
/// L'interface du portail servie par le socle (FDO.5, MLG-385) : poser un
/// fond d'écran. Le socle sert aussi le dialogue de fichiers (MLG-380,
/// [`crate::filedialog::FILECHOOSER`]), qu'il passe à la carte du démon.
pub const WALLPAPER: &str = "org.freedesktop.impl.portal.Wallpaper";
/// L'interface du portail servie par le socle (FDO.6, MLG-386) : empêcher la
/// veille et surveiller la fin de session.
pub const INHIBIT: &str = "org.freedesktop.impl.portal.Inhibit";
/// L'interface du portail servie par le socle (FDO.7, MLG-387) : le
/// arrière-plan des applications et leur démarrage automatique.
pub const BACKGROUND: &str = "org.freedesktop.impl.portal.Background";
/// L'interface des sessions (`org.freedesktop.impl.portal.Session`), servie
/// aux chemins de session.
pub const SESSION: &str = "org.freedesktop.impl.portal.Session";

/// La version de chaque interface servie par le socle (MLG-439), publiée
/// sous le nom de la spec : la propriété `version`, en minuscules. zbus
/// nomme sinon la propriété `Version` d'après la méthode, et le frontend,
/// qui lit `version`, y voit 0.
///
/// Les numéros sont ceux des fichiers d'interface de xdg-desktop-portal 1.22
/// (`/usr/share/dbus-1/interfaces/org.freedesktop.impl.portal.*.xml`) :
/// Screenshot « describes version 3 » et déclare `version` — le seul des
/// nôtres que le frontend lit (`screenshot.c` : sa propre version vaut
/// `MIN (MAX (version, 2), 3)`, fixée à son démarrage, et `AvailableTargets`
/// n'est suivie qu'à partir de 3) ; AppChooser « describes version 2 »
/// sans déclarer la propriété, mais sa version 2 n'ajoute que
/// `activation_token`, que la carte ne rend pas (un jeton neuf est dû après
/// un choix de l'utilisateur) : 1 ; Session déclare `version` sans numéro ;
/// Wallpaper, Inhibit, Background, Access, FileChooser et Print ne sont pas
/// numérotées côté implémentation : 1, leur seule version ; DynamicLauncher
/// « describes version 1 » et déclare `version` (MLG-430). (FileChooser
/// publiait 4, le numéro de l'interface du frontend, pas de celle-ci.)
/// RemoteDesktop (MLG-429) : 2 avec le serveur EIS, 1 sans
/// ([`version_de`]) ; ScreenCast, relayé à xdph, publie la version de xdph
/// (6 pour 1.5.0, rendue telle quand xdph ne tient pas son nom).
pub const VERSIONS: &[(&str, u32)] = &[
    (WALLPAPER, 1),
    (INHIBIT, 1),
    (BACKGROUND, 1),
    (crate::portal_access::ACCESS, 1),
    (crate::portal_appchooser::APP_CHOOSER, 1),
    (
        crate::portal_screenshot::SCREENSHOT,
        crate::portal_screenshot::VERSION,
    ),
    (crate::filedialog::FILECHOOSER, 1),
    (
        crate::portal_raccourcis::GLOBAL_SHORTCUTS,
        crate::portal_raccourcis::VERSION,
    ),
    (crate::portal_impression::PRINT, 1),
    (
        crate::portal_lanceur::DYNAMIC_LAUNCHER,
        crate::portal_lanceur::VERSION,
    ),
    (crate::portal_compte::ACCOUNT, crate::portal_compte::VERSION),
    (crate::portal_usb::USB, crate::portal_usb::VERSION),
    (
        crate::portal_bureau_distant::REMOTE_DESKTOP,
        crate::portal_bureau_distant::VERSION,
    ),
    (
        crate::portal_screencast::SCREENCAST,
        crate::portal_screencast_bus::VERSION_XDPH,
    ),
    (SESSION, 1),
];

/// La version publiée pour l'interface `iface` ([`VERSIONS`]) ; 1 pour une
/// interface absente de la table.
pub fn version_de(iface: &str) -> u32 {
    if iface == crate::portal_bureau_distant::REMOTE_DESKTOP {
        // 2 avec le serveur EIS (libeis présente), 1 sans (MLG-429).
        return crate::portal_eis::version(crate::portal_eis::disponible());
    }
    VERSIONS
        .iter()
        .find(|(i, _)| *i == iface)
        .map(|(_, v)| *v)
        .unwrap_or(1)
}

/// Prend le nom du backend : primaire, ou en file derrière le démon de
/// hyprdesk d'une session qui se ferme (repris quand il le rend, jamais pris
/// de force). Rend la réponse du bus.
///
/// La prise ne passe pas par `request_name_with_flags` : son type de drapeaux
/// (enumflags2) n'est pas nommable ici — hyprdesk n'a pas la crate — et son
/// `Default` vaut tous les drapeaux (AllowReplacement, ReplaceExisting,
/// DoNotQueue — `#[bitflags(default = …)]` chez zbus), l'inverse de ce que
/// veut le backend. Les drapeaux sont posés à la main, à zéro.
pub async fn prendre_le_nom(conn: &Connection) -> zbus::Result<RequestNameReply> {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "RequestName",
        &(BUS_NAME, 0u32),
    )
    .await?
    .body()
    .deserialize::<RequestNameReply>()
}

/// Objet `Request` publié au chemin du handle d'une demande en cours.
pub(crate) struct RequestObj {
    close: Mutex<Option<oneshot::Sender<()>>>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl RequestObj {
    /// L'application renonce : la demande en cours répond « autre ».
    fn close(&self) {
        if let Some(tx) = self.close.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(());
        }
    }
}

/// Publie l'objet `Request` au chemin du handle et rend le canal qui reçoit
/// `Close`. À retirer à la réponse ([`retirer_request`]).
pub(crate) async fn publier_request(
    server: &ObjectServer,
    handle: &ObjectPath<'_>,
) -> zbus::Result<oneshot::Receiver<()>> {
    let (tx, rx) = oneshot::channel();
    let obj = RequestObj {
        close: Mutex::new(Some(tx)),
    };
    server.at(handle, obj).await?;
    Ok(rx)
}

/// Retire l'objet `Request` du chemin du handle (fermeture propre).
pub(crate) async fn retirer_request(server: &ObjectServer, handle: &ObjectPath<'_>) {
    let _ = server.remove::<RequestObj, _>(handle).await;
}

/// L'application qui demande, d'après le `handle` reçu : le portail y range
/// le nom unique de l'appelant, `:` retiré et `.` changés en `_`
/// (`/org/freedesktop/portal/desktop/request/1_42/jeton` → `:1.42`, MLG-424).
/// `None` pour un handle d'une autre forme.
pub fn appelant(handle: &str) -> Option<String> {
    let suite = handle.strip_prefix("/org/freedesktop/portal/desktop/request/")?;
    let (sender, jeton) = suite.split_once('/')?;
    if jeton.is_empty() || jeton.contains('/') {
        return None;
    }
    // Un nom unique : des nombres séparés par des points (`:1.42`).
    let parts: Vec<&str> = sender.split('_').collect();
    if parts.len() < 2
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(format!(":{}", parts.join(".")))
}

/// Finit quand `name` n'a plus de propriétaire sur le bus de `conn` (départ
/// de l'application : `NameOwnerChanged` sans nouveau propriétaire), tout de
/// suite s'il est déjà parti. Ne finit jamais si le bus ne peut pas le dire :
/// une demande n'est jamais close sur un doute (MLG-424).
pub async fn depart(conn: &Connection, name: &str) {
    async fn guetter(conn: &Connection, name: &str) -> Option<()> {
        let bus = zbus::names::BusName::try_from(name).ok()?;
        let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
        // Abonné d'abord : un départ entre la question et l'abonnement
        // serait perdu.
        let mut changes = dbus
            .receive_name_owner_changed_with_args(&[(0, name)])
            .await
            .ok()?;
        if let Ok(false) = dbus.name_has_owner(bus).await {
            return Some(());
        }
        use iced::futures::StreamExt;
        while let Some(sig) = changes.next().await {
            if sig.args().is_ok_and(|a| a.new_owner().is_none()) {
                return Some(());
            }
        }
        None
    }
    if guetter(conn, name).await.is_none() {
        std::future::pending::<()>().await;
    }
}

/// `Close` de l'application, en futur qui ne finit jamais si l'objet
/// `Request` part sans lui : un futur fini ne se repolle pas, et l'appel
/// passe parfois à deux implémentations de suite (le démon, puis gtk).
pub type Fermeture = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

pub(crate) fn fermeture(rx: oneshot::Receiver<()>) -> Fermeture {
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
pub(crate) fn abandon(
    conn: &zbus::Connection,
    handle: &ObjectPath<'_>,
    close: oneshot::Receiver<()>,
) -> oneshot::Receiver<()> {
    let (mut tx, rx) = oneshot::channel();
    let caller = appelant(handle.as_str());
    let conn = conn.clone();
    tokio::spawn(async move {
        let parti = async {
            match &caller {
                Some(c) => depart(&conn, c).await,
                None => std::future::pending().await,
            }
        };
        let fini = tokio::select! {
            () = fermeture(close) => true,
            () = parti => {
                tracing::info!(
                    "portail : {} a quitté le bus : demande close",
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

/// Le pid de la connexion `name` au bus : celle de l'application qui
/// demande, pour retrouver sa fenêtre (MLG-434). `None` si le bus ne le dit
/// pas.
pub async fn pid_de(conn: &Connection, name: &str) -> Option<u32> {
    let bus = zbus::names::BusName::try_from(name).ok()?;
    zbus::fdo::DBusProxy::new(conn)
        .await
        .ok()?
        .get_connection_unix_process_id(bus)
        .await
        .ok()
}

/// L'application qui demande, pour son dialogue (MLG-434) : sa fenêtre
/// (`parent_window`), son `app_id`, et le pid de sa connexion au bus (lu du
/// `handle`).
pub async fn demandeur(
    conn: &Connection,
    handle: &str,
    app_id: &str,
    parent_window: &str,
) -> crate::portal_fenetre::Demandeur {
    let pid = match appelant(handle) {
        Some(a) => pid_de(conn, &a).await,
        None => None,
    };
    crate::portal_fenetre::Demandeur {
        parent: crate::portal_fenetre::Parent::parse(parent_window),
        app_id: app_id.to_string(),
        pid,
    }
}

/// Objet `Session` publié au chemin de session d'une interface en cours :
/// `Close` de l'application d'un côté, signal `Closed` et retrait de l'autre.
pub(crate) struct SessionObj {
    close: Mutex<Option<oneshot::Sender<()>>>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Session")]
impl SessionObj {
    /// L'application demande la fermeture : l'interface le reçoit sur le canal
    /// rendu par [`publier_session`], ferme ce qu'elle tient, puis appelle
    /// [`fermer_session`] (signal `Closed` à l'application, objet retiré).
    fn close(&self) {
        if let Some(tx) = self.close.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(());
        }
    }

    /// La session se ferme côté backend : signalé à l'application.
    #[zbus(signal)]
    async fn closed(signal_emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;

    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(SESSION)
    }
}

/// Chemin de session d'une demande : le même envoyeur que le handle de
/// requête reçu (`request/<sender>/<jeton>` → `session/<sender>/s<n°>`), un
/// jeton propre au socle, compté.
pub fn chemin_session(
    handle: &ObjectPath<'_>,
    numero: u64,
) -> Option<zbus::zvariant::OwnedObjectPath> {
    let suite = handle
        .as_str()
        .strip_prefix("/org/freedesktop/portal/desktop/request/")?;
    // Le jeton de la demande (dernier segment) ne passe pas : la session a le
    // sien, compté par le socle.
    let sender = suite.rsplit_once('/')?.0;
    zbus::zvariant::OwnedObjectPath::try_from(format!(
        "/org/freedesktop/portal/desktop/session/{sender}/s{numero}"
    ))
    .ok()
}

/// Publie l'objet `Session` au chemin donné ( [`chemin_session`]) et rend le
/// canal qui reçoit `Close`. À fermer par [`fermer_session`].
pub async fn publier_session(
    server: &ObjectServer,
    chemin: &ObjectPath<'_>,
) -> zbus::Result<oneshot::Receiver<()>> {
    let (tx, rx) = oneshot::channel();
    let obj = SessionObj {
        close: Mutex::new(Some(tx)),
    };
    server.at(chemin, obj).await?;
    Ok(rx)
}

/// Ferme la session proprement : le signal `Closed` à l'application, puis
/// l'objet retiré. Rend vrai si l'objet était servi ; sur un chemin non
/// publié, rien ne part et faux est rendu.
pub async fn fermer_session(conn: &Connection, chemin: &ObjectPath<'_>) -> zbus::Result<bool> {
    // Le signal émis par la déclaration elle-même (une seule source pour
    // `Closed`), depuis l'objet servi ; puis le retrait.
    match conn
        .object_server()
        .interface::<_, SessionObj>(chemin)
        .await
    {
        Err(zbus::Error::InterfaceNotFound) => Ok(false),
        Err(e) => Err(e),
        Ok(réf) => {
            SessionObj::closed(réf.signal_emitter()).await?;
            conn.object_server().remove::<SessionObj, _>(chemin).await
        }
    }
}

/// Les interfaces servies par le socle, publiées à OBJECT_PATH comme le
/// portail les appelle : Wallpaper (FDO.5, MLG-385), Inhibit (FDO.6,
/// MLG-386), Background (FDO.7), Access et AppChooser (FDO.8, MLG-388),
/// Screenshot (FDO.30, MLG-427), Print (FDO.28, MLG-425), DynamicLauncher
/// (FDO.33, MLG-430), Account (FDO.29, MLG-426), Usb (FDO.36, MLG-433),
/// et le dialogue
/// de fichiers (MLG-380), dont
/// chaque appel passe à la carte du démon, à gtk sans elle. Chacune publie
/// `version` ([`VERSIONS`]).
pub async fn servir(conn: &Connection) -> Result<(), String> {
    let wallpaper = Wallpaper {
        fonds: dossier_fonds(),
        binaire: binaire_hyprdesk(),
        poser: true,
        carte: true,
        n: AtomicU64::new(0),
    };
    let serveur = conn.object_server();
    let r1 = serveur.at(OBJECT_PATH, wallpaper).await;
    let r2 = serveur.at(OBJECT_PATH, Inhibiteur::default()).await;
    let r3 = serveur.at(OBJECT_PATH, Fond::default()).await;
    let r4 = serveur.at(OBJECT_PATH, Permissions::default()).await;
    let r5 = serveur.at(OBJECT_PATH, ChoixApplication::default()).await;
    let r6 = serveur.at(OBJECT_PATH, Capture::default()).await;
    let r7 = serveur
        .at(
            OBJECT_PATH,
            crate::portal_raccourcis_bus::Raccourcis::default(),
        )
        .await;
    let r8 = serveur
        .at(
            OBJECT_PATH,
            crate::portal_impression_bus::Impression::default(),
        )
        .await;
    let r9 = serveur
        .at(OBJECT_PATH, crate::portal_lanceur_bus::Lanceurs::default())
        .await;
    let r10 = serveur
        .at(OBJECT_PATH, crate::portal_compte_bus::Comptes::default())
        .await;
    let r11 = serveur
        .at(OBJECT_PATH, crate::portal_usb_bus::Usb::default())
        .await;
    // RemoteDesktop (FDO.32, MLG-429) et ScreenCast en relais vers xdph,
    // sur le même registre (l'écran d'une session RemoteDesktop passe par
    // ScreenCast) ; l'état des sessions pour l'indicateur de la Barre.
    let registre =
        crate::portal_bureau_distant_bus::Registre::avec_puits(crate::portal_injection::puits());
    let r12 = serveur
        .at(
            OBJECT_PATH,
            crate::portal_bureau_distant_bus::BureauDistant::avec(registre.clone()),
        )
        .await;
    let r13 = serveur
        .at(
            OBJECT_PATH,
            crate::portal_screencast_bus::Relais::new(conn).avec_bureau(registre.clone()),
        )
        .await;
    if let Err(e) = crate::portal_bureau_distant_bus::servir_état(
        conn,
        registre,
        crate::portal_screencast_bus::XDPH,
    )
    .await
    {
        tracing::warn!("portail bureau distant : état pour la Barre : {e}");
    }
    if r1.is_err()
        || r2.is_err()
        || r3.is_err()
        || r4.is_err()
        || r5.is_err()
        || r6.is_err()
        || r7.is_err()
        || r8.is_err()
        || r9.is_err()
        || r10.is_err()
        || r11.is_err()
        || r12.is_err()
        || r13.is_err()
    {
        return Err(format!(
            "wallpaper {:?} / inhibit {:?} / background {:?} / access {:?} / appchooser {:?} / screenshot {:?} / globalshortcuts {:?} / print {:?} / dynamiclauncher {:?} / account {:?} / usb {:?} / remotedesktop {:?} / screencast {:?}",
            r1.err(),
            r2.err(),
            r3.err(),
            r4.err(),
            r5.err(),
            r6.err(),
            r7.err(),
            r8.err(),
            r9.err(),
            r10.err(),
            r11.err(),
            r12.err(),
            r13.err()
        ));
    }
    crate::portal_fichiers::servir(conn)
        .await
        .map_err(|e| format!("filechooser : {e}"))
}

/// Le service : le nom tenu jusqu'à l'arrêt (SIGTERM, SIGINT), rendu
/// proprement. Les interfaces servies par hyprdesk s'ajoutent ici.
pub async fn service() -> ExitCode {
    let conn = match zbus::Connection::session().await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("portail : bus de session : {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = servir(&conn).await {
        tracing::error!("portail : service des interfaces : {e}");
        return ExitCode::FAILURE;
    }
    // Les raccourcis globaux des applications (MLG-431) : leurs lignes
    // `custom>>hyprdesk-gs:…` lues sur la socket2 de Hyprland.
    tokio::spawn(crate::portal_raccourcis_bus::écouter_hyprland(
        conn.clone(),
    ));
    match prendre_le_nom(&conn).await {
        Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => {
            tracing::info!(
                "portail : {BUS_NAME} tenu par hyprdesk-portal ; interfaces servies : wallpaper, filechooser, inhibit, background, access, appchooser, screenshot, globalshortcuts, print, dynamiclauncher, account, usb, remotedesktop, screencast (relais vers xdph)"
            );
        }
        Ok(RequestNameReply::InQueue) => {
            // Un autre teneur (le démon d'une mise à jour en cours) : le nom
            // sera repris quand il le rend.
            tracing::info!("portail : {BUS_NAME} en file : repris quand le teneur le rend");
        }
        Ok(_) => {
            // Tenu par un autre programme (une autre session) : rien à faire
            // ici ; l'activation D-Bus ne relancera ce socle qu'au prochain
            // appel du portail.
            tracing::info!("portail : {BUS_NAME} tenu par un autre programme : sortie");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            tracing::error!("portail : {BUS_NAME} : {e}");
            return ExitCode::FAILURE;
        }
    }
    let mut sigterm =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
    let mut sigint =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).expect("SIGINT");
    tokio::select! {
        _ = sigterm.recv() => {}
        _ = sigint.recv() => {}
        // Le bus parti (un bus privé de `dbus-run-session` qui s'arrête, la
        // session fermée) : dbus-daemon ne tue pas les services qu'il a
        // activés, il ferme seulement la connexion. Sans cette branche, le
        // socle restait en vie, branché sur la socket2 de Hyprland (MLG-555).
        _ = conn.closed() => {
            tracing::info!("portail : bus de session fermé : sortie");
            return ExitCode::SUCCESS;
        }
    }
    tracing::info!("portail : {BUS_NAME} rendu");
    let _ = conn.release_name(BUS_NAME).await;
    ExitCode::SUCCESS
}

// --- Portail Wallpaper (FDO.5, MLG-385) --------------------------------------

/// Réponse du portail : posé.
const RÉPONSE_OK: u32 = crate::filechooser::RESPONSE_OK;
/// Réponse du portail : annulé par l'utilisateur.
const RÉPONSE_ANNULÉ: u32 = crate::filechooser::RESPONSE_CANCELLED;
/// Réponse du portail : autre fin (image illisible, copie impossible).
const RÉPONSE_AUTRE: u32 = crate::filechooser::RESPONSE_OTHER;

/// Dossier des fonds de hyprdesk : là où le portail copie les images
/// proposées, avant leur pose par le chemin habituel.
pub fn dossier_fonds() -> std::path::PathBuf {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"))
        .join("hyprdesk/fonds")
}

/// Le binaire hyprdesk de la pose : à côté du socle (compagnons installés
/// ensemble), sinon le PATH.
pub(crate) fn binaire_hyprdesk() -> std::path::PathBuf {
    crate::companion::path("hyprdesk").unwrap_or_else(|| std::path::PathBuf::from("hyprdesk"))
}

/// Là où la demande pose le fond (`set-on` de la spec) ; défaut : le bureau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetOn {
    Background,
    LockScreen,
    Both,
}

/// `set-on` décodé des options du portail (chaîne `s`) ; défaut : le bureau.
pub fn set_on(options: &HashMap<String, OwnedValue>) -> SetOn {
    let Some(v) = options.get("set-on") else {
        return SetOn::Background;
    };
    let Value::Str(s) = &**v else {
        return SetOn::Background;
    };
    match s.as_str() {
        "lockscreen" => SetOn::LockScreen,
        "both" => SetOn::Both,
        _ => SetOn::Background,
    }
}

/// Le fichier d'une URI `file://` (décodage des `%xx`), sinon rien.
pub fn fichier_de_l_uri(uri: &str) -> Option<std::path::PathBuf> {
    let reste = uri.strip_prefix("file://")?;
    if reste.is_empty() {
        return None;
    }
    // Décodage des %xx, en octets (les chemins ne sont pas forcément UTF-8).
    let octets = reste.as_bytes();
    let mut décodés = Vec::with_capacity(octets.len());
    let mut i = 0;
    while i < octets.len() {
        if octets[i] == b'%' && i + 2 < octets.len() {
            let hex = std::str::from_utf8(&octets[i + 1..i + 3]).ok()?;
            décodés.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            décodés.push(octets[i]);
            i += 1;
        }
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(
        décodés,
    )))
}

/// Le fichier copié dans le dossier des fonds : nom de fichier conservé,
/// rendu unique (« foo.png », « foo-2.png »…). Le dossier est créé au besoin.
pub fn copier(
    source: &std::path::Path,
    fonds: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(fonds).map_err(|e| format!("{} : {e}", fonds.display()))?;
    let nom = source
        .file_name()
        .map(|n| n.to_owned())
        .unwrap_or_else(|| "fond".into());
    let (racine, extension) = {
        let stem = std::path::Path::new(&nom)
            .extension()
            .map(|e| {
                nom.to_string_lossy()
                    .trim_end_matches(&format!(".{}", e.to_string_lossy()))
                    .to_string()
            })
            .unwrap_or_else(|| nom.to_string_lossy().into_owned());
        let ext = std::path::Path::new(&nom)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        (stem, ext)
    };
    let mut cible = fonds.join(&nom);
    let mut n = 2;
    while cible.exists() {
        cible = fonds.join(format!("{racine}-{n}{extension}"));
        n += 1;
    }
    std::fs::copy(source, &cible).map_err(|e| format!("{} : {e}", cible.display()))?;
    Ok(cible)
}

/// Les commandes de pose d'après `set-on` : `hyprdesk config set wallpaper`
/// (bureau) et `lock_image` (verrouillage) — le chemin habituel, avec ses
/// validations et son historique.
pub fn poses(
    binaire: &std::path::Path,
    copie: &std::path::Path,
    set_on: &SetOn,
) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    if matches!(set_on, SetOn::Background | SetOn::Both) {
        out.push(vec![
            binaire.display().to_string(),
            "config".into(),
            "set".into(),
            "wallpaper".into(),
            copie.display().to_string(),
        ]);
    }
    if matches!(set_on, SetOn::LockScreen | SetOn::Both) {
        out.push(vec![
            binaire.display().to_string(),
            "config".into(),
            "set".into(),
            "lock_image".into(),
            copie.display().to_string(),
        ]);
    }
    out
}

/// L'implémentation du portail Wallpaper servie par le socle.
pub struct Wallpaper {
    /// Dossier des fonds de hyprdesk.
    pub fonds: std::path::PathBuf,
    /// Le binaire hyprdesk de la pose.
    pub binaire: std::path::PathBuf,
    /// Poser vraiment (les tests vérifient la copie sans poser).
    pub poser: bool,
    /// La carte d'aperçu et de confirmation (les tests la coupent).
    pub carte: bool,
    /// Numéro de la demande suivante, pour le journal des objets Request.
    n: AtomicU64,
}

impl Wallpaper {
    /// Numéro de demande, pour le journal des objets Request.
    fn numéro(&self) -> u64 {
        self.n.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// L'implémentation du portail Wallpaper (la seule méthode de la spec
/// actuelle : SetWallpaperURI).
#[zbus::interface(name = "org.freedesktop.impl.portal.Wallpaper")]
impl Wallpaper {
    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(WALLPAPER)
    }

    /// Une application propose cette image comme fond : copie dans le dossier
    /// des fonds, pose par le chemin habituel, réponse du portail.
    #[allow(clippy::too_many_arguments)]
    #[zbus(name = "SetWallpaperURI")]
    async fn set_wallpaper_uri(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        parent_window: String,
        uri: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> u32 {
        let n = self.numéro();
        let set_on = set_on(&options);
        let aperçu = options
            .get("show-preview")
            .and_then(|v| match &**v {
                Value::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or(false);
        tracing::info!(
            "portail wallpaper : demande {n} de {app_id} ({set_on:?}, aperçu {aperçu}, parent {parent_window})"
        );
        // L'objet Request au handle reçu : l'application peut renoncer, par
        // `Close` ou en quittant le bus ; la carte ouverte se ferme alors
        // (MLG-434).
        let fini: Fermeture = match publier_request(server, &handle.as_ref()).await {
            Ok(close) => fermeture(abandon(conn, &handle.as_ref(), close)),
            Err(e) => {
                tracing::warn!("portail wallpaper : objet Request {handle} : {e}");
                Box::pin(std::future::pending())
            }
        };
        let qui = demandeur(conn, handle.as_str(), &app_id, &parent_window).await;
        let réponse = match self.traiter(&uri, &set_on, qui, fini).await {
            Ok(()) => {
                tracing::info!("portail wallpaper : demande {n} posée");
                RÉPONSE_OK
            }
            Err(e) if e == "annulée" => {
                tracing::info!("portail wallpaper : demande {n} annulée");
                RÉPONSE_ANNULÉ
            }
            Err(e) => {
                tracing::warn!("portail wallpaper : demande {n} : {e}");
                RÉPONSE_AUTRE
            }
        };
        retirer_request(server, &handle.as_ref()).await;
        réponse
    }
}

impl Wallpaper {
    /// Le travail de la demande : URI résolue, copie dans les fonds,
    /// confirmation par la carte, pose. La copie est retirée si la demande ne
    /// finit pas posée : pas de fichier orphelin dans les fonds.
    async fn traiter(
        &self,
        uri: &str,
        set_on: &SetOn,
        qui: crate::portal_fenetre::Demandeur,
        fini: Fermeture,
    ) -> Result<(), String> {
        let source = fichier_de_l_uri(uri).ok_or_else(|| "URI autre que file://".to_string())?;
        if !source.is_file() {
            return Err(format!("{} : absent", source.display()));
        }
        let copie = copier(&source, &self.fonds)?;
        tracing::info!("portail wallpaper : image copiée {}", copie.display());
        let set_on = if self.carte {
            // Aperçu et confirmation au thème : une application ne pose pas
            // un fond sans accord.
            match crate::portal_carte::ouvrir(&copie, *set_on, qui, fini).await {
                Some(s) => s,
                None => {
                    // Annulé : la copie s'en va, pas de fichier orphelin.
                    let _ = std::fs::remove_file(&copie);
                    return Err("annulée".into());
                }
            }
        } else {
            *set_on
        };
        let poses = poses(&self.binaire, &copie, &set_on);
        if self.poser {
            for c in &poses {
                let ok = std::process::Command::new(&c[0])
                    .args(&c[1..])
                    .status()
                    .map_err(|e| format!("{} : {e}", c[0]))
                    .and_then(|st| {
                        st.success()
                            .then_some(())
                            .ok_or_else(|| format!("{} : échec", c[0]))
                    });
                if let Err(e) = ok {
                    let _ = std::fs::remove_file(&copie);
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}

// --- Portail Inhibit (FDO.6, MLG-386) ----------------------------------------

/// Les drapeaux de `Inhibit` de la spec : 1 = Logout, 2 = UserSwitch,
/// 4 = Suspend, 8 = Idle. Ce que `systemd-inhibit` sait tenir : Suspend
/// (`sleep`) et Idle (`idle`) ; Logout et UserSwitch ne passent pas par la
/// veille du système et sont journalisés sans tenue.
const INHIBIT_SUSPEND: u32 = 4;
const INHIBIT_IDLE: u32 = 8;

/// Une demande d'inhibition tenue : le subprocess `systemd-inhibit` qui la
/// porte (motif du Panorama, MLG-249) — tué quand la demande lâche, il meurt
/// avec le socle.
struct Tenue {
    enfant: std::process::Child,
    qui: String,
}

/// Les inhibitions du portail, et les sessions « fin de session »
/// (`CreateMonitor`). État partagé entre les méthodes du bus et l'arrêt.
pub struct Inhibiteur {
    tenues: Mutex<Vec<(ObjectPath<'static>, Tenue)>>,
    n: AtomicU64,
}

impl Default for Inhibiteur {
    fn default() -> Self {
        Inhibiteur {
            tenues: Mutex::new(Vec::new()),
            n: AtomicU64::new(0),
        }
    }
}

impl Inhibiteur {
    /// Prend l'inhibiteur logind pour cette demande : `systemd-inhibit`
    /// `--what=idle:sleep` d'après les drapeaux, `--who` nomme l'application.
    fn prendre(&self, handle: &ObjectPath<'_>, app_id: &str, flags: u32) -> Result<(), String> {
        let mut quoi = String::new();
        if flags & INHIBIT_SUSPEND != 0 {
            quoi.push_str("sleep");
        }
        if flags & INHIBIT_IDLE != 0 {
            if !quoi.is_empty() {
                quoi.push(':');
            }
            quoi.push_str("idle");
        }
        if quoi.is_empty() {
            // Rien demandé de tenable : la demande est admise sans effet.
            return Ok(());
        }
        let enfant = std::process::Command::new("systemd-inhibit")
            .args([
                &format!("--what={quoi}"),
                "--who=hyprdesk-portal",
                &format!("--why={app_id}"),
                "--mode=block",
                "tail",
                &format!("--pid={}", std::process::id()),
                "-f",
                "/dev/null",
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("systemd-inhibit : {e}"))?;
        let qui = app_id.to_string();
        self.tenues
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((handle.to_owned(), Tenue { enfant, qui }));
        Ok(())
    }

    /// Lâche l'inhibiteur de la demande et retire son objet `Request`
    /// (fermeture de la demande par l'application, ou fin du socle).
    pub async fn lâcher(&self, conn: &Connection, handle: &ObjectPath<'_>) {
        // Le subprocess tué sous le verrou ; l'objet retiré après, sans lui.
        let tenu = {
            let mut tenues = self.tenues.lock().unwrap_or_else(|e| e.into_inner());
            tenues
                .iter()
                .position(|(h, _)| h.as_str() == handle.as_str())
                .map(|i| tenues.remove(i))
        };
        if let Some((_, mut tenue)) = tenu {
            let _ = tenue.enfant.kill();
            let _ = tenue.enfant.wait();
            let _ = conn.object_server().remove::<RequestObj, _>(handle).await;
            tracing::info!("portail inhibit : {} a lâché la veille", tenue.qui);
        }
    }

    /// Retire les deux objets d'une session fermée par l'application
    /// (signal `Closed` émis par `fermer_session`).
    pub async fn retirer_session(&self, conn: &Connection, chemin: &ObjectPath<'_>) {
        crate::portal_socle::fermer_session(conn, chemin).await.ok();
        let _ = conn
            .object_server()
            .remove::<SessionInhibit, _>(chemin)
            .await;
    }

    /// Lâche toutes les tenues (arrêt du socle) ; les subprocess meurent
    /// avec lui de toute façon, mais proprement et tout de suite.
    fn tout_lâcher(&self) {
        for (_, mut tenue) in self
            .tenues
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = tenue.enfant.kill();
            let _ = tenue.enfant.wait();
        }
    }
}

impl Drop for Inhibiteur {
    fn drop(&mut self) {
        self.tout_lâcher();
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl Inhibiteur {
    /// Une application (souvent en bac à sable) demande d'empêcher la veille
    /// (la spec n'a pas de réponse : le retour de la méthode dit le succès).
    #[allow(clippy::too_many_arguments)]
    async fn inhibit(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        window: String,
        flags: u32,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let raison = options
            .get("reason")
            .and_then(|v| match &**v {
                Value::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            })
            .unwrap_or_default();
        tracing::info!(
            "portail inhibit : demande {n} de {app_id} ({window}) : drapeaux {flags:#b} {}",
            raison
        );
        // L'objet Request au handle reste servi tant que la tenue vit :
        // `Close` de l'application la lâche.
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail inhibit : objet Request {handle} : {e}");
                return;
            }
        };
        if let Err(e) = self.prendre(&handle.as_ref(), &app_id, flags) {
            tracing::warn!("portail inhibit : demande {n} : {e}");
            retirer_request(server, &handle.as_ref()).await;
            return;
        }
        // La fermeture de la demande lâche la tenue, hors du chemin du bus :
        // l'objet Inhibiteur est servi par le serveur d'objets.
        if let Ok(réf) = server.interface::<_, Inhibiteur>(OBJECT_PATH).await {
            let conn2 = conn.clone();
            let handle2 = handle.clone();
            tokio::spawn(async move {
                if fermer.await.is_ok() {
                    let i = réf.get().await;
                    i.lâcher(&conn2, &handle2.as_ref()).await;
                }
            });
        }
    }

    /// L'application se met à l'écoute de la fin de session : la session du
    /// socle est publiée (le signal `StateChanged` du backend — émis quand
    /// logind prépare l'arrêt — est reporté, MLG-386 : l'essai réel n'en
    /// dépend pas, logind coupe de toute façon).
    async fn create_monitor(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        session_handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        window: String,
        #[zbus(connection)] conn: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> u32 {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::info!("portail inhibit : monitor {n} de {app_id} ({window}) : {session_handle}");
        let fermer = match publier_session(server, &session_handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail inhibit : session {session_handle} : {e}");
                return RÉPONSE_AUTRE;
            }
        };
        if let Err(e) = server.at(session_handle.as_ref(), SessionInhibit).await {
            tracing::warn!("portail inhibit : session {session_handle} : {e}");
            return RÉPONSE_AUTRE;
        }
        retirer_request(server, &handle.as_ref()).await;
        // La fermeture de la session par l'application retire ses deux objets
        // (le signal `Closed` part de fermer_session).
        if let Ok(réf) = server.interface::<_, Inhibiteur>(OBJECT_PATH).await {
            let conn2 = conn.clone();
            let chemin2 = session_handle.clone();
            tokio::spawn(async move {
                if fermer.await.is_ok() {
                    let i = réf.get().await;
                    i.retirer_session(&conn2, &chemin2.as_ref()).await;
                }
            });
        }
        RÉPONSE_OK
    }

    /// L'application a fini ce qu'elle avait à faire à la fin de session :
    /// journalisé, la session reste ouverte jusqu'à sa fermeture.
    async fn query_end_response(&self, session_handle: zbus::zvariant::OwnedObjectPath) {
        tracing::info!("portail inhibit : fin prête ({session_handle})");
    }

    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(INHIBIT)
    }
}

/// Marqueur des objets de session Inhibit : la même interface `Inhibit`,
/// servie à chaque chemin de session (`QueryEndResponse` y est appelée par
/// l'application, spec Inhibit) — juste l'accusé, l'état reste dans
/// [`Inhibiteur`].
pub struct SessionInhibit;

#[zbus::interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl SessionInhibit {
    /// L'application a fini ce qu'elle avait à faire à la fin de session :
    /// journalisé, la session reste ouverte jusqu'à sa fermeture.
    async fn query_end_response(&self, session_handle: zbus::zvariant::OwnedObjectPath) {
        tracing::info!("portail inhibit : fin prête ({session_handle})");
    }

    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(INHIBIT)
    }
}

// --- Portail Background (FDO.7, MLG-387) -------------------------------------

/// La réponse `result` des résultats de `NotifyBackground` (spec) :
/// interdite ou autorisée. ALLOW_INSTANCE (2) est le repli du frontend
/// quand aucun `result` n'arrive — la carte décide pour toutes les
/// instances, la constante n'est donc pas posée ici.
const RESULT_FORBID: u32 = 0;
const RESULT_ALLOW: u32 = 1;

/// L'implémentation du portail Background servie par le socle.
pub struct Fond {
    n: AtomicU64,
    /// Dossier autostart de remplacement (les tests n'écrivent jamais dans
    /// celui de l'utilisateur).
    pub autostart_dossier: Option<std::path::PathBuf>,
}

impl Default for Fond {
    fn default() -> Self {
        Fond {
            n: AtomicU64::new(0),
            autostart_dossier: None,
        }
    }
}

/// Marqueur des entrées d'autostart posées par le portail (une entrée
/// d'une autre origine n'est jamais retirée).
const MARK_AUTOSTART: &str = "# posé par hyprdesk-portal (portail Background)";

/// Écrit (ou retire) `~/.config/autostart/<app_id>.desktop` pour
/// `EnableAutostart` : une entrée marquée hyprdesk, visible et réglable
/// dans Réglages → Démarrage automatique (src/autostart.rs la lit).
pub fn écrire_autostart(app_id: &str, activer: bool, commande: &[String]) -> Result<bool, String> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let dossier = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
        .join("autostart");
    écrire_autostart_dans(&dossier, app_id, activer, commande)
}

/// La même écriture, dans le dossier donné (les tests).
pub fn écrire_autostart_dans(
    dossier: &std::path::Path,
    app_id: &str,
    activer: bool,
    commande: &[String],
) -> Result<bool, String> {
    let p = dossier.join(format!("{}.desktop", app_id.replace(['/', '.'], "_")));
    if !activer {
        // Retirée seulement si c'est la nôtre.
        if std::fs::read_to_string(&p).is_ok_and(|t| t.contains(MARK_AUTOSTART)) {
            std::fs::remove_file(&p).map_err(|e| format!("{} : {e}", p.display()))?;
            return Ok(true);
        }
        return Ok(false);
    }
    if commande.is_empty() {
        return Err("commande vide".into());
    }
    std::fs::create_dir_all(dossier).map_err(|e| format!("{} : {e}", dossier.display()))?;
    let contenu = format!(
        "[Desktop Entry]\nType=Application\nName={app_id}\nExec={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n{MARK_AUTOSTART}\n",
        shellwords(commande)
    );
    std::fs::write(&p, contenu).map_err(|e| format!("{} : {e}", p.display()))?;
    Ok(true)
}

/// Une liste d'arguments en une ligne `Exec` (guillemets aux espaces).
fn shellwords(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Background")]
impl Fond {
    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(BACKGROUND)
    }

    /// L'état des applications en arrière-plan, demandé par le frontend :
    /// rien de suivi par le socle pour l'instant (le frontend retombe sur
    /// les fenêtres) — reporté, MLG-387.
    async fn get_app_state(&self) -> HashMap<String, OwnedValue> {
        HashMap::new()
    }

    /// L'application demande à tourner en arrière-plan : la carte
    /// « Autoriser / Fermer » au thème, avec la case de démarrage
    /// automatique.
    async fn notify_background(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        name: String,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::info!("portail background : demande {n} de {app_id} ({name})");
        // L'objet Request au handle : `Close` de l'application, ou son
        // départ du bus, ferme la carte et vaut refus (MLG-434).
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail background : objet Request {handle} : {e}");
                return (RÉPONSE_AUTRE, HashMap::new());
            }
        };
        let fini = fermeture(abandon(conn, &handle.as_ref(), fermer));
        // Pas de `parent_window` dans Background : le dialogue est centré
        // sur la fenêtre de l'application (pid, puis `app_id`).
        let qui = demandeur(conn, handle.as_str(), &app_id, "").await;
        let décision = crate::portal_carte::arrière_plan(&app_id, &name, qui, fini).await;
        retirer_request(server, &handle.as_ref()).await;
        // Le frontend ignore `response` et lit `results["result"]` : Forbid,
        // Allow, ou Allow pour cette instance (son repli sans réponse).
        let résultat = match décision {
            Some(autostart) => {
                tracing::info!(
                    "portail background : demande {n} autorisée (autostart {autostart})"
                );
                RESULT_ALLOW
            }
            None => {
                tracing::info!("portail background : demande {n} refusée");
                RESULT_FORBID
            }
        };
        let mut résultats = HashMap::new();
        résultats.insert(
            "result".to_string(),
            OwnedValue::try_from(Value::from(if résultat == RESULT_ALLOW {
                RESULT_ALLOW
            } else {
                RESULT_FORBID
            }))
            .unwrap(),
        );
        // `result` ne vaut jamais ALLOW_INSTANCE ici : la carte décide pour
        // toutes les instances.
        (RÉPONSE_OK, résultats)
    }

    /// Écrit (ou retire) l'entrée de démarrage automatique de l'application ;
    /// rend si le fichier est en place.
    async fn enable_autostart(
        &self,
        app_id: String,
        enable: bool,
        commandline: Vec<String>,
        flags: u32,
    ) -> bool {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::info!(
            "portail background : autostart {n} de {app_id} : {enable} ({commandline:?}, drapeaux {flags})"
        );
        let _ = flags;
        // Bit 0 de `flags` = activation D-Bus, pas une demande d'autostart :
        // le frontend passe flags=0 pour la majorité des applications, et le
        // backend de référence écrit l'entrée dès `enable` (xdg-desktop-portal-gnome,
        // background.c). Le frontend n'appelle ici qu'une application qui a
        // demandé elle-même son autostart.
        let écrit = match &self.autostart_dossier {
            Some(d) => écrire_autostart_dans(d, &app_id, enable, &commandline),
            None => écrire_autostart(&app_id, enable, &commandline),
        };
        match écrit {
            Ok(posé) => posé,
            Err(e) => {
                tracing::warn!("portail background : autostart {n} : {e}");
                false
            }
        }
    }
}

// --- Portail Access (FDO.8, MLG-388) -----------------------------------------

/// L'implémentation du portail Access servie par le socle : le dialogue de
/// permission au thème (caméra, position, capture…). La réponse est rangée
/// par le frontend dans le magasin de permissions ; le socle n'y touche pas.
pub struct Permissions {
    n: AtomicU64,
    /// La réponse sans carte (les tests) : `Some(true)` accordée avec les
    /// valeurs de départ, `Some(false)` refusée ; `None` : la carte.
    pub sans_carte: Option<bool>,
}

impl Default for Permissions {
    fn default() -> Self {
        Permissions {
            n: AtomicU64::new(0),
            sans_carte: None,
        }
    }
}

/// Les résultats d'une demande d'accès accordée : `choices` (`a(ss)`), seul
/// résultat de la spec, absent sans choix.
pub fn résultats_accès(choix: &[(String, String)]) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    if !choix.is_empty()
        && let Ok(v) = OwnedValue::try_from(Value::from(choix.to_vec()))
    {
        r.insert("choices".to_string(), v);
    }
    r
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Access")]
impl Permissions {
    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(crate::portal_access::ACCESS)
    }

    /// Une application demande un accès : la carte au thème, réponse 0
    /// (accordé, avec `choices`), 1 (refusé) ou 2 (abandonné).
    #[allow(clippy::too_many_arguments)]
    async fn access_dialog(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        subtitle: String,
        body: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        use crate::portal_access as pa;
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let demande = pa::demande(&title, &subtitle, &body, &options);
        tracing::info!(
            "portail access : demande {n} de {app_id} (parent {parent_window}) : {}",
            pa::résumé(&demande)
        );
        // L'objet Request au handle : `Close` de l'application, ou son
        // départ du bus, ferme la carte (réponse « autre »).
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail access : objet Request {handle} : {e}");
                return (pa::AUTRE, HashMap::new());
            }
        };
        let fini = fermeture(abandon(conn, &handle.as_ref(), fermer));
        let décision = match self.sans_carte {
            Some(true) => Some(Some(pa::valeurs_de_départ(&demande.choix))),
            Some(false) => Some(None),
            None => {
                let apps = crate::launch::installed_apps();
                let nom = pa::nom_de_l_application(&app_id, &apps);
                let icône = pa::icônes(&demande, &app_id, &apps)
                    .iter()
                    .find_map(|i| crate::launch::lookup_icon(i, None, 48));
                let qui = demandeur(conn, handle.as_str(), &app_id, &parent_window).await;
                crate::portal_carte::accès(demande.clone(), &nom, icône, qui, fini).await
            }
        };
        retirer_request(server, &handle.as_ref()).await;
        match décision {
            Some(Some(valeurs)) => {
                let choix = pa::résultats(&demande.choix, &valeurs);
                tracing::info!("portail access : demande {n} accordée {choix:?}");
                (pa::ACCORDÉ, résultats_accès(&choix))
            }
            Some(None) => {
                tracing::info!("portail access : demande {n} refusée");
                (pa::REFUSÉ, HashMap::new())
            }
            None => {
                tracing::info!("portail access : demande {n} abandonnée");
                (pa::AUTRE, HashMap::new())
            }
        }
    }
}

// --- Portail AppChooser (FDO.8, MLG-388) -------------------------------------

/// La réponse sans carte (les tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoixSansCarte {
    /// La première application de `choices` choisie aussitôt.
    Premier,
    /// Annulée aussitôt.
    Annuler,
    /// Attend : la première des choix d'un `UpdateChoices` est choisie, ou
    /// la demande est abandonnée (`Close`, départ de l'application).
    Attendre,
}

/// L'implémentation du portail AppChooser servie par le socle : « Ouvrir
/// avec » au thème, la liste suivie à chaud par `UpdateChoices`. La dernière
/// application choisie est gardée par le frontend (`desktop-used-apps`) ;
/// « Toujours ouvrir avec » écrit `hyprdesk-mimeapps.list`.
pub struct ChoixApplication {
    n: AtomicU64,
    /// Les demandes en cours, par handle : la liste qu'`UpdateChoices` leur
    /// passe.
    ouvertes: Mutex<HashMap<String, tokio::sync::watch::Sender<Vec<String>>>>,
    pub sans_carte: Option<ChoixSansCarte>,
}

impl Default for ChoixApplication {
    fn default() -> Self {
        ChoixApplication {
            n: AtomicU64::new(0),
            ouvertes: Mutex::new(HashMap::new()),
            sans_carte: None,
        }
    }
}

/// La décision sans carte : `Some(Some(id))` choisie, `Some(None)` annulée,
/// `None` abandonnée.
async fn choix_sans_carte(
    mode: ChoixSansCarte,
    choices: &[String],
    mut maj: tokio::sync::watch::Receiver<Vec<String>>,
    fini: Fermeture,
) -> Option<Option<(String, bool)>> {
    use crate::portal_appchooser::sans_desktop;
    let premier = |v: &[String]| v.first().map(|c| (sans_desktop(c).to_string(), false));
    match mode {
        ChoixSansCarte::Premier => Some(premier(choices)),
        ChoixSansCarte::Annuler => Some(None),
        ChoixSansCarte::Attendre => tokio::select! {
            r = maj.changed() => match r {
                Ok(()) => Some(premier(&maj.borrow_and_update())),
                Err(_) => None,
            },
            () = fini => None,
        },
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.AppChooser")]
impl ChoixApplication {
    /// La version de l'interface, sous le nom de la spec ([`VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(crate::portal_appchooser::APP_CHOOSER)
    }

    /// « Ouvrir avec » : la carte au thème, réponse 0 (`choice`), 1
    /// (annulée) ou 2 (abandonnée).
    #[allow(clippy::too_many_arguments)]
    async fn choose_application(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        parent_window: String,
        choices: Vec<String>,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        use crate::portal_appchooser as pa;
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let demande = pa::demande(&options);
        tracing::info!(
            "portail appchooser : demande {n} de {app_id} (parent {parent_window}) : {}",
            pa::résumé(&demande, &choices)
        );
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail appchooser : objet Request {handle} : {e}");
                return (pa::AUTRE, HashMap::new());
            }
        };
        let fini = fermeture(abandon(conn, &handle.as_ref(), fermer));
        let (tx, maj) = tokio::sync::watch::channel(choices.clone());
        self.ouvertes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(handle.as_str().to_string(), tx);
        let décision = match self.sans_carte {
            Some(mode) => choix_sans_carte(mode, &choices, maj, fini).await,
            None => {
                let qui = demandeur(conn, handle.as_str(), &app_id, &parent_window).await;
                crate::portal_carte::ouvrir_avec(demande.clone(), choices, maj, qui, fini).await
            }
        };
        self.ouvertes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(handle.as_str());
        retirer_request(server, &handle.as_ref()).await;
        match décision {
            Some(Some((id, toujours))) => {
                if toujours
                    && pa::toujours_possible(&demande)
                    && let Some(t) = demande.type_contenu.as_deref()
                {
                    match crate::apps::toujours_ouvrir_avec(t, &id) {
                        Ok(_) => tracing::info!(
                            "portail appchooser : {id} ouvre désormais {t} (hyprdesk-mimeapps.list)"
                        ),
                        Err(e) => tracing::warn!("portail appchooser : toujours ouvrir avec : {e}"),
                    }
                }
                tracing::info!("portail appchooser : demande {n} : {id}");
                (pa::CHOISI, pa::résultats(&id))
            }
            Some(None) => {
                tracing::info!("portail appchooser : demande {n} annulée");
                (pa::ANNULÉ, HashMap::new())
            }
            None => {
                tracing::info!("portail appchooser : demande {n} abandonnée");
                (pa::AUTRE, HashMap::new())
            }
        }
    }

    /// La liste des applications a changé (une application installée ou
    /// retirée) : la carte de la demande `handle` la reprend.
    async fn update_choices(&self, handle: zbus::zvariant::OwnedObjectPath, choices: Vec<String>) {
        let ouvertes = self.ouvertes.lock().unwrap_or_else(|e| e.into_inner());
        match ouvertes.get(handle.as_str()) {
            Some(tx) => {
                tracing::info!(
                    "portail appchooser : {} choix mis à jour pour {handle}",
                    choices.len()
                );
                let _ = tx.send(choices);
            }
            None => {
                tracing::debug!("portail appchooser : mise à jour d'une demande close ({handle})")
            }
        }
    }
}

// --- Portail Screenshot (FDO.30, MLG-427) ------------------------------------

/// La réponse des cartes sans les montrer (les tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSansCarte {
    /// Accordée (ou « Capturer ») avec les valeurs de départ.
    Accorder,
    /// Refusée (ou « Annuler »).
    Refuser,
}

/// L'implémentation du portail Screenshot servie par le socle : la capture
/// demandée par une application, par les outils de capture de hyprdesk
/// (hyprshot, grim), la carte de choix au thème pour une capture
/// interactive, et la pipette (hyprpicker). L'accord d'une capture non
/// interactive est gardé par le frontend (magasin de permissions, question
/// par le portail Access) ; le socle ne lit le magasin que sans son indice,
/// et n'y écrit jamais.
pub struct Capture {
    n: AtomicU64,
    pub sans_carte: Option<CaptureSansCarte>,
    /// La sortie des outils à la place des outils (les tests) : l'image de
    /// la capture, la sortie de la pipette.
    pub essai: Option<(Vec<u8>, String)>,
    /// Le magasin de permissions lu (son nom sur le bus).
    pub magasin: String,
    /// Le dossier des captures (`None` : Images/Captures, comme `hyprdesk
    /// capture`).
    pub dossier: Option<std::path::PathBuf>,
}

impl Default for Capture {
    fn default() -> Self {
        Capture {
            n: AtomicU64::new(0),
            sans_carte: None,
            essai: None,
            magasin: crate::permission_store::NOM.to_string(),
            dossier: None,
        }
    }
}

/// La fin voulue par l'application, partagée entre la carte et l'outil
/// lancé ensuite (chacun en reçoit une copie).
type FinPartagée = iced::futures::future::Shared<Fermeture>;

fn copie(fin: &FinPartagée) -> Fermeture {
    Box::pin(fin.clone())
}

/// Une bulle qui dit pourquoi rien n'est rendu (outil absent), ou où en
/// est une demande (impression, MLG-425).
pub(crate) fn signaler(titre: &str, corps: &str) {
    if cfg!(test) {
        return;
    }
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "hyprdesk", titre, corps])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Lance `prog` et rend sa sortie ; `None` si l'application abandonne avant
/// (le groupe de l'outil est alors arrêté : hyprshot et son slurp).
async fn sortie_de(prog: &str, args: &[&str], fin: Fermeture) -> Option<Result<Vec<u8>, String>> {
    let mut cmd = tokio::process::Command::new(prog);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .kill_on_drop(true);
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Some(Err(format!("{prog} : {e}"))),
    };
    let pid = child.id();
    tokio::select! {
        o = child.wait_with_output() => Some(o.map(|o| o.stdout).map_err(|e| format!("{prog} : {e}"))),
        () = fin => {
            if let Some(pid) = pid.and_then(|p| i32::try_from(p).ok()) {
                // SAFETY : signal envoyé au groupe de l'outil lancé ici.
                unsafe {
                    libc::kill(-pid, libc::SIGTERM);
                }
            }
            None
        }
    }
}

impl Capture {
    /// Les cibles possibles (`AvailableTargets`), d'après les outils.
    fn masque(&self) -> u32 {
        if self.essai.is_some() {
            15
        } else {
            crate::portal_screenshot::disponibles(crate::launch::executable)
        }
    }

    /// Une carte (choix ou question) : `Some(Some(valeurs))` accordée,
    /// `Some(None)` refusée, `None` abandonnée.
    async fn carte(
        &self,
        demande: crate::portal_access::Demande,
        app_id: &str,
        qui: crate::portal_fenetre::Demandeur,
        fin: Fermeture,
    ) -> Option<Option<Vec<String>>> {
        use crate::portal_access as pa;
        match self.sans_carte {
            Some(CaptureSansCarte::Accorder) => Some(Some(pa::valeurs_de_départ(&demande.choix))),
            Some(CaptureSansCarte::Refuser) => Some(None),
            None => {
                let apps = crate::launch::installed_apps();
                let nom = pa::nom_de_l_application(app_id, &apps);
                let icône = pa::icônes(&demande, app_id, &apps)
                    .iter()
                    .find_map(|i| crate::launch::lookup_icon(i, None, 48));
                crate::portal_carte::accès(demande, &nom, icône, qui, fin).await
            }
        }
    }

    /// Le nom de l'application pour les cartes.
    fn nom(app_id: &str) -> String {
        crate::portal_access::nom_de_l_application(app_id, &crate::launch::installed_apps())
    }

    /// L'accord rangé au magasin pour `app_id`, lu quand le frontend ne
    /// l'a pas fait ; un magasin injoignable ne dit rien (la question).
    async fn rangé(&self, conn: &Connection, app_id: &str) -> Option<bool> {
        use crate::portal_screenshot as ps;
        match crate::permission_store::valeurs_sur(conn, &self.magasin, ps::TABLE, ps::ID, app_id)
            .await
        {
            Ok(v) => ps::accord_rangé(v.as_deref()),
            Err(e) => {
                tracing::warn!("portail screenshot : {e}");
                None
            }
        }
    }

    /// La capture de `c`, rangée dans le dossier des captures.
    async fn capturer(
        &self,
        n: u64,
        c: crate::portal_screenshot::Cible,
        après_carte: bool,
        fin: Fermeture,
    ) -> (u32, HashMap<String, OwnedValue>) {
        use crate::portal_screenshot as ps;
        let (prog, args) = c.commande();
        let octets = match &self.essai {
            Some((image, _)) => Some(Ok(image.clone())),
            None => {
                if self.masque() & c.bit() == 0 {
                    let manque = if crate::launch::executable(prog) {
                        "grim"
                    } else {
                        prog
                    };
                    tracing::warn!("portail screenshot : demande {n} : {manque} absent");
                    signaler(
                        crate::i18n::tr("Capture impossible"),
                        &crate::tr!("{o} n'est pas installé", o = manque),
                    );
                    return (ps::AUTRE, HashMap::new());
                }
                // Une sélection déjà à l'écran (raccourci de capture) : pas
                // une seconde par-dessus.
                let Ok(verrou) = crate::capture::selection_lock() else {
                    tracing::info!(
                        "portail screenshot : demande {n} : une capture est déjà en cours"
                    );
                    return (ps::AUTRE, HashMap::new());
                };
                if après_carte {
                    // La carte disparaît avant que l'écran soit pris.
                    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                }
                let r = sortie_de(prog, &args, fin).await;
                drop(verrou);
                r
            }
        };
        match octets {
            None => {
                tracing::info!("portail screenshot : demande {n} abandonnée");
                (ps::AUTRE, HashMap::new())
            }
            Some(Err(e)) => {
                tracing::warn!("portail screenshot : demande {n} : {e}");
                (ps::AUTRE, HashMap::new())
            }
            Some(Ok(o)) if !ps::est_png(&o) => {
                // Zone ou fenêtre abandonnée (Échap) : rien de pris.
                tracing::info!("portail screenshot : demande {n} : rien de capturé");
                (ps::ANNULÉ, HashMap::new())
            }
            Some(Ok(o)) => {
                let dossier = self
                    .dossier
                    .clone()
                    .unwrap_or_else(crate::capture::shots_dir);
                let fichier = ps::fichier_libre(&dossier, &crate::capture::stamp_name("png"));
                let écrit =
                    std::fs::create_dir_all(&dossier).and_then(|()| std::fs::write(&fichier, &o));
                match écrit {
                    Ok(()) => {
                        tracing::info!(
                            "portail screenshot : demande {n} : {} capturé ({} octets)",
                            c.id(),
                            o.len()
                        );
                        (ps::OK, ps::résultats_capture(&fichier))
                    }
                    Err(e) => {
                        tracing::warn!(
                            "portail screenshot : demande {n} : {} : {e}",
                            dossier.display()
                        );
                        (ps::AUTRE, HashMap::new())
                    }
                }
            }
        }
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Screenshot")]
impl Capture {
    /// Une application demande une capture : la carte de choix si elle est
    /// interactive, la question si rien ne dit l'accord, puis la capture ;
    /// réponse 0 (`uri`), 1 (annulée, refusée) ou 2 (abandonnée, outil
    /// absent, refusée par le magasin).
    #[allow(clippy::too_many_arguments)]
    async fn screenshot(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        parent_window: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        use crate::portal_screenshot as ps;
        use iced::futures::FutureExt;
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let d = ps::demande(&options);
        tracing::info!(
            "portail screenshot : demande {n} de {app_id} (parent {parent_window}) : {}",
            ps::résumé(&d)
        );
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail screenshot : objet Request {handle} : {e}");
                return (ps::AUTRE, HashMap::new());
            }
        };
        let fin: FinPartagée = fermeture(abandon(conn, &handle.as_ref(), fermer)).shared();
        let magasin = if d.interactive || d.permis {
            None
        } else {
            self.rangé(conn, &app_id).await
        };
        let suite = ps::suite(&d, magasin);
        let (carte, cible) = match suite {
            ps::Suite::Refuser => {
                tracing::info!("portail screenshot : demande {n} refusée (magasin de permissions)");
                retirer_request(server, &handle.as_ref()).await;
                return (ps::AUTRE, HashMap::new());
            }
            ps::Suite::Capturer(c) => (None, c),
            ps::Suite::Choisir(c) => (
                Some(ps::carte_choix(&Self::nom(&app_id), c, self.masque())),
                c,
            ),
            ps::Suite::Demander(c) => (Some(ps::carte_permission(&Self::nom(&app_id))), c),
        };
        let mut après_carte = false;
        let cible = match carte {
            None => Some(cible),
            Some(mut c) => {
                c.modal = d.modal;
                let qui = demandeur(conn, handle.as_str(), &app_id, &parent_window).await;
                après_carte = true;
                match self.carte(c, &app_id, qui, copie(&fin)).await {
                    Some(Some(valeurs)) => Some(match suite {
                        ps::Suite::Choisir(_) => ps::cible_choisie(&valeurs, cible),
                        _ => cible,
                    }),
                    Some(None) => {
                        tracing::info!("portail screenshot : demande {n} annulée");
                        retirer_request(server, &handle.as_ref()).await;
                        return (ps::ANNULÉ, HashMap::new());
                    }
                    None => None,
                }
            }
        };
        let r = match cible {
            Some(c) => self.capturer(n, c, après_carte, copie(&fin)).await,
            None => {
                tracing::info!("portail screenshot : demande {n} abandonnée");
                (ps::AUTRE, HashMap::new())
            }
        };
        retirer_request(server, &handle.as_ref()).await;
        r
    }

    /// La pipette : la couleur d'un point de l'écran (`color`, `(ddd)`) ;
    /// 1 si Échap, 2 abandonnée ou hyprpicker absent.
    #[allow(clippy::too_many_arguments)]
    async fn pick_color(
        &self,
        handle: zbus::zvariant::OwnedObjectPath,
        app_id: String,
        parent_window: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        use crate::portal_screenshot as ps;
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::info!("portail screenshot : pipette {n} de {app_id} (parent {parent_window})");
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail screenshot : objet Request {handle} : {e}");
                return (ps::AUTRE, HashMap::new());
            }
        };
        let fin = fermeture(abandon(conn, &handle.as_ref(), fermer));
        let sortie = match &self.essai {
            Some((_, s)) => Some(Ok(s.clone().into_bytes())),
            None if !crate::launch::executable(ps::PIPETTE) => {
                tracing::warn!("portail screenshot : pipette {n} : hyprpicker absent");
                signaler(
                    crate::i18n::tr("Pipette impossible"),
                    &crate::tr!("{o} n'est pas installé", o = ps::PIPETTE),
                );
                retirer_request(server, &handle.as_ref()).await;
                return (ps::AUTRE, HashMap::new());
            }
            None => sortie_de(ps::PIPETTE, &ps::PIPETTE_ARGS, fin).await,
        };
        retirer_request(server, &handle.as_ref()).await;
        match sortie {
            None => {
                tracing::info!("portail screenshot : pipette {n} abandonnée");
                (ps::AUTRE, HashMap::new())
            }
            Some(Err(e)) => {
                tracing::warn!("portail screenshot : pipette {n} : {e}");
                (ps::AUTRE, HashMap::new())
            }
            Some(Ok(o)) => match ps::couleur_de(&String::from_utf8_lossy(&o)) {
                Some(c) => {
                    tracing::info!("portail screenshot : pipette {n} : couleur prise");
                    (ps::OK, ps::résultats_couleur(c))
                }
                None => {
                    tracing::info!("portail screenshot : pipette {n} annulée");
                    (ps::ANNULÉ, HashMap::new())
                }
            },
        }
    }

    /// Les cibles possibles d'après les outils présents (version 3).
    #[zbus(property, name = "AvailableTargets")]
    fn available_targets(&self) -> u32 {
        self.masque()
    }

    /// La version de l'interface (3 : `target`, `AvailableTargets`), sous
    /// le nom de la spec (`version`, en minuscules : le frontend ne lit pas
    /// `Version`, et sans elle ne vérifierait pas l'accord de capture).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        version_de(crate::portal_screenshot::SCREENSHOT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;

    #[test]
    fn appelant_du_handle() {
        let h = |s: &str| appelant(&format!("/org/freedesktop/portal/desktop/request/{s}"));
        assert_eq!(h("1_42/gtk123").as_deref(), Some(":1.42"));
        assert_eq!(h("1_2_3/t").as_deref(), Some(":1.2.3"));
        // Pas un nom unique, pas de jeton, chemin trop long, autre préfixe.
        assert_eq!(h("org_example/1"), None);
        assert_eq!(h("1_42"), None);
        assert_eq!(h("1_42/"), None);
        assert_eq!(h("1_42/a/b"), None);
        assert_eq!(h("1__42/t"), None);
        assert_eq!(h("42/t"), None);
        assert_eq!(
            appelant("/org/freedesktop/portal/desktop/session/1_42/s1"),
            None
        );
    }

    /// Le nom pris par le socle, puis en file pour un second ; l'objet
    /// `Request` publié répond à `Close`. Multi-thread : l'exécuteur de zbus
    /// doit être pollé pendant que le test attend la réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn socle_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        assert_eq!(
            prendre_le_nom(&conn).await.unwrap(),
            RequestNameReply::PrimaryOwner
        );
        // Un second socle : en file derrière le premier, repris quand il
        // rend le nom (jamais pris de force).
        let autre = zbus::Connection::session().await.unwrap();
        assert_eq!(
            prendre_le_nom(&autre).await.unwrap(),
            RequestNameReply::InQueue
        );
        // L'objet `Request` du handle : publié, `Close` de l'application reçu.
        let handle =
            ObjectPath::try_from("/org/freedesktop/portal/desktop/request/org_example/1").unwrap();
        let close = publier_request(conn.object_server(), &handle)
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        autre
            .call_method(
                Some(dest.as_str()),
                handle.clone(),
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .await
            .unwrap();
        assert!(close.await.is_ok());
        retirer_request(conn.object_server(), &handle).await;
        // Le nom rendu proprement : plus tenu par personne.
        assert!(conn.release_name(BUS_NAME).await.is_ok());
    }

    /// La session de l'étape 3 : chemin déduit du handle, `Close` de
    /// l'application reçu, signal `Closed` émis à la fermeture, objet retiré.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn session_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let autre = zbus::Connection::session().await.unwrap();
        let handle =
            ObjectPath::try_from("/org/freedesktop/portal/desktop/request/org_example/1").unwrap();
        // Chemin de session : même envoyeur que la demande, jeton au socle.
        let chemin = chemin_session(&handle, 1).unwrap();
        assert_eq!(
            chemin.as_str(),
            "/org/freedesktop/portal/desktop/session/org_example/s1"
        );
        let close = publier_session(conn.object_server(), &chemin)
            .await
            .unwrap();
        // L'application s'abonne au signal `Closed` AVANT de demander `Close`.
        let dest = conn.unique_name().unwrap().to_string();
        let p = zbus::Proxy::new(
            &autre,
            dest.clone(),
            chemin.clone(),
            "org.freedesktop.impl.portal.Session",
        )
        .await
        .unwrap();
        let mut fermées = p.receive_signal("Closed").await.unwrap();
        autre
            .call_method(
                Some(dest.as_str()),
                chemin.clone(),
                Some("org.freedesktop.impl.portal.Session"),
                "Close",
                &(),
            )
            .await
            .unwrap();
        assert!(close.await.is_ok());
        // Fermeture côté backend : le signal `Closed` à l'application, objet
        // retiré.
        assert!(fermer_session(&conn, &chemin).await.unwrap());
        tokio::time::timeout(std::time::Duration::from_secs(5), fermées.next())
            .await
            .expect("signal Closed reçu")
            .expect("signal lisible");
        // Plus servi : un second appel Close échoue (objet retiré).
        assert!(
            autre
                .call_method(
                    Some(dest.as_str()),
                    chemin.clone(),
                    Some("org.freedesktop.impl.portal.Session"),
                    "Close",
                    &(),
                )
                .await
                .is_err()
        );
    }

    /// `set-on` décodé : les trois valeurs de la spec, l'absence et le
    /// hors-spec au bureau.
    #[test]
    fn set_on_décodé() {
        let o = |set_on: Option<&str>| {
            let mut options = HashMap::new();
            if let Some(s) = set_on {
                options.insert(
                    "set-on".into(),
                    OwnedValue::try_from(Value::from(s)).unwrap(),
                );
            }
            options
        };
        assert_eq!(set_on(&o(Some("background"))), SetOn::Background);
        assert_eq!(set_on(&o(Some("lockscreen"))), SetOn::LockScreen);
        assert_eq!(set_on(&o(Some("both"))), SetOn::Both);
        assert_eq!(set_on(&o(None)), SetOn::Background);
        assert_eq!(set_on(&o(Some("autre"))), SetOn::Background);
    }

    /// Le fichier d'une URI `file://` : décodage des %xx, hors file:// rien.
    #[test]
    fn fichier_de_l_uri_testé() {
        let f = fichier_de_l_uri("file:///home/moi/Images/vacances%20%C3%A9t%C3%A9.png").unwrap();
        assert_eq!(
            f,
            std::path::PathBuf::from("/home/moi/Images/vacances été.png")
        );
        assert_eq!(fichier_de_l_uri("file://"), None);
        assert_eq!(fichier_de_l_uri("https://exemple.fr/fond.png"), None);
    }

    /// La copie dans le dossier des fonds : nom conservé, rendu unique.
    #[test]
    fn copie_dans_les_fonds() {
        let base = std::env::temp_dir().join(format!("hyprdesk-fonds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let fonds = base.join("fonds");
        let source = base.join("montagne.jpg");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&source, [0u8; 8]).unwrap();
        let copie = copier(&source, &fonds).unwrap();
        assert_eq!(copie, fonds.join("montagne.jpg"));
        assert!(copie.is_file());
        // La même source une seconde fois : rendue unique, jamais écrasée.
        let copie2 = copier(&source, &fonds).unwrap();
        assert_eq!(copie2, fonds.join("montagne-2.jpg"));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Les commandes de pose d'après `set-on` : le bureau, le verrouillage,
    /// les deux.
    #[test]
    fn poses_selon_set_on() {
        let binaire = std::path::PathBuf::from("/usr/bin/hyprdesk");
        let copie = std::path::PathBuf::from("~/.local/share/hyprdesk/fonds/m.png");
        let attendu = |clé: &str| {
            vec![
                "/usr/bin/hyprdesk".to_string(),
                "config".to_string(),
                "set".to_string(),
                clé.to_string(),
                "~/.local/share/hyprdesk/fonds/m.png".to_string(),
            ]
        };
        assert_eq!(
            poses(&binaire, &copie, &SetOn::Background),
            vec![attendu("wallpaper")]
        );
        assert_eq!(
            poses(&binaire, &copie, &SetOn::LockScreen),
            vec![attendu("lock_image")]
        );
        assert_eq!(
            poses(&binaire, &copie, &SetOn::Both),
            vec![attendu("wallpaper"), attendu("lock_image")]
        );
    }

    /// L'appel complet du portail (bus) : une image copiée dans le dossier des
    /// fonds, réponse OK, sans pose réelle (`poser = false`).
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn wallpaper_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let base = std::env::temp_dir().join(format!("hyprdesk-wallpaper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let fonds = base.join("fonds");
        let source = base.join("image essai.png");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&source, [1u8; 4]).unwrap();
        let w = Wallpaper {
            fonds: fonds.clone(),
            binaire: std::path::PathBuf::from("hyprdesk-inexistant"),
            poser: false,
            carte: false,
            n: AtomicU64::new(0),
        };
        conn.object_server().at(OBJECT_PATH, w).await.unwrap();
        let handle =
            ObjectPath::try_from("/org/freedesktop/portal/desktop/request/org_example/2").unwrap();
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        options.insert(
            "set-on".into(),
            OwnedValue::try_from(Value::from("both")).unwrap(),
        );
        let réponse: u32 = conn
            .call_method(
                Some(conn.unique_name().unwrap().as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.impl.portal.Wallpaper"),
                "SetWallpaperURI",
                &(
                    ObjectPath::try_from(handle.as_str()).unwrap(),
                    "org.exemple.app",
                    "",
                    &format!(
                        "file://{}",
                        source.display().to_string().replace(' ', "%20")
                    ),
                    options,
                ),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert_eq!(réponse, RÉPONSE_OK);
        // L'image copiée dans le dossier des fonds (le jeton %20 décodé).
        assert!(fonds.join("image essai.png").is_file());
        // L'objet Request retiré après la réponse : plus servi.
        assert!(
            conn.object_server()
                .interface::<_, RequestObj>(handle.as_str())
                .await
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// L'interface Inhibit sur le bus (MLG-386) : une demande prend la veille
    /// (`systemd-inhibit`), `Close` de la demande la lâche et retire son
    /// objet `Request` ; un monitor crée sa session, `QueryEndResponse`
    /// passe.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn inhibit_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        conn.object_server()
            .at(OBJECT_PATH, Inhibiteur::default())
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let handle =
            ObjectPath::try_from("/org/freedesktop/portal/desktop/request/org_example/3").unwrap();
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        options.insert(
            "reason".into(),
            OwnedValue::try_from(Value::from("essai du portail")).unwrap(),
        );
        let _: () = conn
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(INHIBIT),
                "Inhibit",
                &(
                    ObjectPath::try_from(handle.as_str()).unwrap(),
                    "org.exemple.video",
                    "",
                    4u32, // Suspend (spec : 1=Logout, 2=UserSwitch, 4=Suspend, 8=Idle)
                    options,
                ),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        // L'objet Request reste servi tant que la tenue vit : Close possible.
        conn.object_server()
            .interface::<_, RequestObj>(handle.as_str())
            .await
            .expect("Request encore servi");
        // Le subprocess systemd-inhibit vit (la veille est retenue).
        let inhibiteur = conn
            .object_server()
            .interface::<_, Inhibiteur>(OBJECT_PATH)
            .await
            .unwrap();
        assert_eq!(
            inhibiteur
                .get()
                .await
                .tenues
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .len(),
            1
        );
        // Close de la demande : la tenue lâchée, Request retiré.
        let autre = conn.clone();
        autre
            .call_method(
                Some(dest.as_str()),
                handle.clone(),
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if inhibiteur
                    .get()
                    .await
                    .tenues
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_empty()
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("tenue lâchée");
        assert!(
            conn.object_server()
                .interface::<_, RequestObj>(handle.as_str())
                .await
                .is_err()
        );
        // CreateMonitor : session publiée, QueryEndResponse passe.
        let session =
            ObjectPath::try_from("/org/freedesktop/portal/desktop/session/org_example/s9").unwrap();
        let réponse: u32 = conn
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(INHIBIT),
                "CreateMonitor",
                &(
                    ObjectPath::try_from("/org/freedesktop/portal/desktop/request/org_example/4")
                        .unwrap(),
                    session.clone(),
                    "org.exemple.video",
                    "",
                ),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert_eq!(réponse, RÉPONSE_OK);
        conn.object_server()
            .interface::<_, SessionObj>(&session)
            .await
            .expect("session publiée");
        let _: () = conn
            .call_method(
                Some(dest.as_str()),
                session.clone(),
                Some(INHIBIT),
                "QueryEndResponse",
                &(session.clone(),),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        let _ = std::fs::remove_file("");
    }

    /// `EnableAutostart` : l'entrée écrite (visible par src/autostart.rs),
    /// unique, retirée seulement si c'est la nôtre.
    #[test]
    fn autostart_écrit_et_retiré() {
        let base = std::env::temp_dir().join(format!("hyprdesk-autostart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let commande = vec![
            "flatpak".to_string(),
            "run".to_string(),
            "org.exemple.app".to_string(),
        ];
        assert!(écrire_autostart_dans(&base, "org.exemple.app", true, &commande).unwrap());
        // Les points de l'app_id sont remplacés (nom de fichier sûr).
        let p = base.join("org_exemple_app.desktop");
        let texte = std::fs::read_to_string(&p).unwrap();
        assert!(texte.contains("Exec=flatpak run org.exemple.app"));
        assert!(texte.contains(MARK_AUTOSTART));
        // Déjà là : réécrite sans doublon (rejouable).
        assert!(écrire_autostart_dans(&base, "org.exemple.app", true, &commande).unwrap());
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
        // Une entrée d'une autre origine n'est pas retirée.
        std::fs::write(&p, "[Desktop Entry]\nType=Application\nName=x\nExec=x\n").unwrap();
        assert!(!écrire_autostart_dans(&base, "org.exemple.app", false, &[]).unwrap());
        assert!(p.is_file());
        // La nôtre part.
        écrire_autostart_dans(&base, "org.exemple.app", true, &commande).unwrap();
        assert!(écrire_autostart_dans(&base, "org.exemple.app", false, &[]).unwrap());
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// L'interface Background sur le bus (MLG-387) : NotifyBackground ouvre la
    /// carte — coupée ici par un socle sans carte ? Non : le test passe par
    /// `écrire_autostart` seul (les tests UI sont visuels), et
    /// `EnableAutostart` pose l'entrée.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn background_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let base = std::env::temp_dir().join(format!("hyprdesk-background-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        conn.object_server()
            .at(
                OBJECT_PATH,
                Fond {
                    n: AtomicU64::new(0),
                    autostart_dossier: Some(base.clone()),
                },
            )
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let résultat: bool = conn
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(BACKGROUND),
                "EnableAutostart",
                &(
                    "org.exemple.app".to_string(),
                    true,
                    vec![
                        "flatpak".to_string(),
                        "run".to_string(),
                        "org.exemple.app".to_string(),
                    ],
                    0u32, // le frontend passe 0 pour toute app non D-Bus-activatable
                ),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert!(résultat);
        assert!(base.join("org_exemple_app.desktop").is_file());
        // GetAppState : vide mais présent (reporté, MLG-387).
        let états: HashMap<String, OwnedValue> = conn
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(BACKGROUND),
                "GetAppState",
                &(),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert!(états.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Le portail Access sur le bus (MLG-388), sans carte : accordé avec les
    /// valeurs de départ des choix (`choices`, `a(ss)`), puis refusé sans
    /// résultat ; l'objet `Request` retiré après chaque réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn access_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        conn.object_server()
            .at(
                OBJECT_PATH,
                Permissions {
                    n: AtomicU64::new(0),
                    sans_carte: Some(true),
                },
            )
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        options.insert(
            "icon".into(),
            OwnedValue::try_from(Value::from("camera-web-symbolic")).unwrap(),
        );
        options.insert(
            "choices".into(),
            OwnedValue::try_from(Value::from(vec![
                (
                    "remember".to_string(),
                    "Se souvenir".to_string(),
                    Vec::<(String, String)>::new(),
                    "true".to_string(),
                ),
                (
                    "accuracy".to_string(),
                    "Précision".to_string(),
                    vec![
                        ("city".to_string(), "Ville".to_string()),
                        ("exact".to_string(), "Exacte".to_string()),
                    ],
                    "inconnue".to_string(),
                ),
            ]))
            .unwrap(),
        );
        let appel = |jeton: &'static str, options: HashMap<String, OwnedValue>| {
            let conn = conn.clone();
            let dest = dest.clone();
            async move {
                let handle = ObjectPath::try_from(format!(
                    "/org/freedesktop/portal/desktop/request/org_example/{jeton}"
                ))
                .unwrap();
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(crate::portal_access::ACCESS),
                        "AccessDialog",
                        &(
                            handle.clone(),
                            "org.exemple.app",
                            "",
                            "Allow Exemple to Use the Camera?",
                            "Exemple wants to access the camera",
                            "",
                            options,
                        ),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                // L'objet Request ne reste pas servi après la réponse.
                let close = conn
                    .call_method(
                        Some(dest.as_str()),
                        handle,
                        Some("org.freedesktop.impl.portal.Request"),
                        "Close",
                        &(),
                    )
                    .await;
                assert!(close.is_err());
                r
            }
        };
        let (réponse, résultats) = appel("a1", options.clone()).await;
        assert_eq!(réponse, crate::portal_access::ACCORDÉ);
        let choix = Vec::<(String, String)>::try_from(
            résultats.get("choices").unwrap().try_clone().unwrap(),
        )
        .unwrap();
        assert_eq!(
            choix,
            vec![
                ("remember".to_string(), "true".to_string()),
                ("accuracy".to_string(), "city".to_string())
            ]
        );
        // Sans choix : pas de `choices`.
        let (réponse, résultats) = appel("a2", HashMap::new()).await;
        assert_eq!(réponse, crate::portal_access::ACCORDÉ);
        assert!(résultats.is_empty());
        // Refusée : réponse 1, sans résultat.
        conn.object_server()
            .interface::<_, Permissions>(OBJECT_PATH)
            .await
            .unwrap()
            .get_mut()
            .await
            .sans_carte = Some(false);
        let (réponse, résultats) = appel("a3", options).await;
        assert_eq!(réponse, crate::portal_access::REFUSÉ);
        assert!(résultats.is_empty());
    }

    /// Le portail AppChooser sur le bus (MLG-388), sans carte : la première
    /// application rendue sans `.desktop` (`choice`), l'annulation (1), puis
    /// une demande qui attend : `UpdateChoices` lui passe une autre liste
    /// (la première choisie), puis `Request.Close` l'abandonne (2) ; l'objet
    /// `Request` retiré après chaque réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn appchooser_sur_le_bus() {
        use crate::portal_appchooser as pa;
        let conn = zbus::Connection::session().await.unwrap();
        conn.object_server()
            .at(
                OBJECT_PATH,
                ChoixApplication {
                    sans_carte: Some(ChoixSansCarte::Premier),
                    ..ChoixApplication::default()
                },
            )
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let chemin = |jeton: &str| {
            ObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/request/org_example/{jeton}"
            ))
            .unwrap()
            .into_owned()
        };
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        options.insert(
            "content_type".into(),
            OwnedValue::try_from(Value::from("image/png")).unwrap(),
        );
        options.insert(
            "last_choice".into(),
            OwnedValue::try_from(Value::from("org.exemple.Deux")).unwrap(),
        );
        let appel = |jeton: &'static str, choices: Vec<&'static str>| {
            let conn = conn.clone();
            let dest = dest.clone();
            let options = options.clone();
            let handle = chemin(jeton);
            async move {
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(pa::APP_CHOOSER),
                        "ChooseApplication",
                        &(handle.clone(), "org.exemple.app", "", choices, options),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                let close = conn
                    .call_method(
                        Some(dest.as_str()),
                        handle,
                        Some("org.freedesktop.impl.portal.Request"),
                        "Close",
                        &(),
                    )
                    .await;
                assert!(close.is_err(), "objet Request encore servi");
                r
            }
        };
        let choix = |r: &HashMap<String, OwnedValue>| {
            String::try_from(r.get("choice").unwrap().try_clone().unwrap()).unwrap()
        };
        let (réponse, résultats) =
            appel("c1", vec!["org.exemple.Un.desktop", "org.exemple.Deux"]).await;
        assert_eq!(réponse, pa::CHOISI);
        assert_eq!(choix(&résultats), "org.exemple.Un");
        let iface = conn
            .object_server()
            .interface::<_, ChoixApplication>(OBJECT_PATH)
            .await
            .unwrap();
        iface.get_mut().await.sans_carte = Some(ChoixSansCarte::Annuler);
        let (réponse, résultats) = appel("c2", vec!["org.exemple.Un"]).await;
        assert_eq!(réponse, pa::ANNULÉ);
        assert!(résultats.is_empty());
        // Une demande qui attend : `UpdateChoices` lui passe la liste.
        iface.get_mut().await.sans_carte = Some(ChoixSansCarte::Attendre);
        let attente = tokio::spawn(appel("c3", vec!["org.exemple.Un"]));
        let maj = |jeton: &'static str, choices: Vec<&'static str>| {
            let conn = conn.clone();
            let dest = dest.clone();
            let handle = chemin(jeton);
            async move {
                // La demande est publiée dès son objet Request : réessayer
                // jusqu'à ce qu'elle soit ouverte.
                for _ in 0..100 {
                    let ouverte = conn
                        .object_server()
                        .interface::<_, ChoixApplication>(OBJECT_PATH)
                        .await
                        .unwrap()
                        .get()
                        .await
                        .ouvertes
                        .lock()
                        .unwrap()
                        .contains_key(handle.as_str());
                    if ouverte {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                conn.call_method(
                    Some(dest.as_str()),
                    OBJECT_PATH,
                    Some(pa::APP_CHOOSER),
                    "UpdateChoices",
                    &(handle, choices),
                )
                .await
                .unwrap();
            }
        };
        maj("c3", vec!["org.exemple.Trois.desktop", "org.exemple.Un"]).await;
        let (réponse, résultats) = attente.await.unwrap();
        assert_eq!(réponse, pa::CHOISI);
        assert_eq!(choix(&résultats), "org.exemple.Trois");
        // `UpdateChoices` d'une demande close : sans effet ni erreur.
        maj("c3", vec!["org.exemple.Un"]).await;
        // `Request.Close` : la demande abandonnée (2).
        let handle = chemin("c4");
        let attente = {
            let conn = conn.clone();
            let dest = dest.clone();
            let options = options.clone();
            let handle = handle.clone();
            tokio::spawn(async move {
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(pa::APP_CHOOSER),
                        "ChooseApplication",
                        &(
                            handle,
                            "org.exemple.app",
                            "",
                            vec!["org.exemple.Un"],
                            options,
                        ),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                r
            })
        };
        let mut fermée = false;
        for _ in 0..100 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if conn
                .call_method(
                    Some(dest.as_str()),
                    handle.clone(),
                    Some("org.freedesktop.impl.portal.Request"),
                    "Close",
                    &(),
                )
                .await
                .is_ok()
            {
                fermée = true;
                break;
            }
        }
        assert!(fermée, "objet Request jamais publié");
        let (réponse, résultats) = attente.await.unwrap();
        assert_eq!(réponse, pa::AUTRE);
        assert!(résultats.is_empty());
        assert!(iface.get().await.ouvertes.lock().unwrap().is_empty());
    }

    /// Les versions du socle lues comme le frontend les lit (MLG-439) :
    /// GDBusProxy charge les propriétés d'une interface par `GetAll` et y
    /// cherche le nom exact, `version`. Le socle publié tel que
    /// `hyprdesk-portal` le publie ([`servir`]) : chaque interface du portail
    /// trouvée à l'introspection est dans [`VERSIONS`], y publie `version`
    /// à sa valeur, et aucune ne publie `Version`. De même pour une session
    /// (Inhibit à son chemin, et Session).
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn versions_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        servir(&conn).await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let frontend = zbus::Connection::session().await.unwrap();
        let get_all = |chemin: String, iface: String| {
            let frontend = frontend.clone();
            let dest = dest.clone();
            async move {
                let p: HashMap<String, OwnedValue> = frontend
                    .call_method(
                        Some(dest.as_str()),
                        chemin.as_str(),
                        Some("org.freedesktop.DBus.Properties"),
                        "GetAll",
                        &(iface.as_str(),),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                p
            }
        };
        let interfaces = |chemin: &'static str| {
            let frontend = frontend.clone();
            let dest = dest.clone();
            async move {
                let xml: String = frontend
                    .call_method(
                        Some(dest.as_str()),
                        chemin,
                        Some("org.freedesktop.DBus.Introspectable"),
                        "Introspect",
                        &(),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                xml.split("<interface name=\"")
                    .skip(1)
                    .filter_map(|r| r.split('"').next())
                    .filter(|i| i.starts_with("org.freedesktop.impl.portal."))
                    .map(String::from)
                    .collect::<Vec<_>>()
            }
        };
        let lire = |p: &HashMap<String, OwnedValue>| {
            assert!(!p.contains_key("Version"), "{p:?}");
            p.get("version")
                .map(|v| u32::try_from(v.try_clone().unwrap()).unwrap())
        };
        let mut servies = interfaces(OBJECT_PATH).await;
        servies.sort();
        let mut attendues: Vec<String> = VERSIONS
            .iter()
            .map(|(i, _)| i.to_string())
            .filter(|i| i != SESSION)
            .collect();
        attendues.sort();
        assert_eq!(servies, attendues);
        for iface in &servies {
            let p = get_all(OBJECT_PATH.into(), iface.clone()).await;
            assert_eq!(lire(&p), Some(version_de(iface)), "{iface}");
        }
        // Les numéros de la spec 1.22 (fichiers d'interface).
        assert_eq!(version_de(crate::portal_screenshot::SCREENSHOT), 3);
        assert_eq!(version_de(crate::filedialog::FILECHOOSER), 1);
        assert_eq!(version_de(crate::portal_appchooser::APP_CHOOSER), 1);
        assert_eq!(version_de(crate::portal_lanceur::DYNAMIC_LAUNCHER), 1);
        assert_eq!(version_de(crate::portal_compte::ACCOUNT), 1);
        assert_eq!(version_de(crate::portal_usb::USB), 1);
        assert_eq!(
            version_de(crate::portal_bureau_distant::REMOTE_DESKTOP),
            if crate::portal_eis::disponible() {
                2
            } else {
                1
            }
        );
        // Une session : Session et Inhibit à son chemin.
        let handle = ObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_2/t").unwrap();
        let chemin = chemin_session(&handle, 7).unwrap();
        let _close = publier_session(conn.object_server(), &chemin.as_ref())
            .await
            .unwrap();
        conn.object_server()
            .at(chemin.as_str(), SessionInhibit)
            .await
            .unwrap();
        for iface in [SESSION, INHIBIT] {
            let p = get_all(chemin.to_string(), iface.into()).await;
            assert_eq!(lire(&p), Some(version_de(iface)), "{iface}");
        }
    }

    /// Le portail Screenshot sur le bus (MLG-427), sans carte et sans
    /// outils : la version 3 et ses cibles ; une capture interactive
    /// (« Capturer », l'écran choisi) rangée dans le dossier et rendue par
    /// son `uri` ; une capture non interactive dont l'accord est vérifié par
    /// le frontend ; sans l'indice, l'accord lu au magasin (`yes` : capture,
    /// `no` : 2 sans carte) ; la carte annulée (1) ; une capture vide
    /// (sélection abandonnée : 1) ; la pipette (`color`) et une pipette
    /// annulée (1) ; l'objet `Request` retiré après chaque réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn screenshot_sur_le_bus() {
        use crate::portal_screenshot as ps;
        let conn = zbus::Connection::session().await.unwrap();
        let dossier =
            std::env::temp_dir().join(format!("hyprdesk-portail-captures-{}", std::process::id()));
        let image = b"\x89PNG\r\n\x1a\nessai".to_vec();
        conn.object_server()
            .at(
                OBJECT_PATH,
                Capture {
                    sans_carte: Some(CaptureSansCarte::Accorder),
                    essai: Some((image.clone(), "#FF8000\n".into())),
                    // Le magasin : une connexion d'essai à part, plus bas.
                    magasin: "org.exemple.MagasinAbsent".into(),
                    dossier: Some(dossier.clone()),
                    ..Capture::default()
                },
            )
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let propriété = |nom: &'static str| {
            let conn = conn.clone();
            let dest = dest.clone();
            async move {
                let v: OwnedValue = conn
                    .call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some("org.freedesktop.DBus.Properties"),
                        "Get",
                        &(ps::SCREENSHOT, nom),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                u32::try_from(v).unwrap()
            }
        };
        assert_eq!(propriété("version").await, 3);
        assert_eq!(propriété("AvailableTargets").await, 15);
        let appel = |méthode: &'static str,
                     jeton: &'static str,
                     app: &'static str,
                     options: HashMap<String, OwnedValue>| {
            let conn = conn.clone();
            let dest = dest.clone();
            async move {
                let handle = ObjectPath::try_from(format!(
                    "/org/freedesktop/portal/desktop/request/org_example/{jeton}"
                ))
                .unwrap();
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(ps::SCREENSHOT),
                        méthode,
                        &(handle.clone(), app, "", options),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                let close = conn
                    .call_method(
                        Some(dest.as_str()),
                        handle,
                        Some("org.freedesktop.impl.portal.Request"),
                        "Close",
                        &(),
                    )
                    .await;
                assert!(close.is_err());
                r
            }
        };
        let o = |v: &[(&str, Value<'static>)]| -> HashMap<String, OwnedValue> {
            v.iter()
                .map(|(k, v)| (k.to_string(), OwnedValue::try_from(v.clone()).unwrap()))
                .collect()
        };
        let uri = |r: &HashMap<String, OwnedValue>| {
            String::try_from(r.get("uri").unwrap().try_clone().unwrap()).unwrap()
        };
        // Interactive, l'écran présélectionné : « Capturer ».
        let (réponse, r) = appel(
            "Screenshot",
            "s1",
            "org.exemple.app",
            o(&[
                ("interactive", Value::Bool(true)),
                ("target", Value::U32(1)),
            ]),
        )
        .await;
        assert_eq!(réponse, ps::OK);
        let u = uri(&r);
        let chemin = std::path::PathBuf::from(u.strip_prefix("file://").unwrap());
        assert!(chemin.starts_with(&dossier), "{u}");
        assert_eq!(std::fs::read(&chemin).unwrap(), image);
        // Non interactive, l'accord vérifié par le frontend : un autre fichier.
        let (réponse, r) = appel(
            "Screenshot",
            "s2",
            "org.exemple.app",
            o(&[("permission_store_checked", Value::Bool(true))]),
        )
        .await;
        assert_eq!(réponse, ps::OK);
        assert_ne!(uri(&r), u);
        // Sans l'indice : le magasin, servi par une autre connexion.
        let magasin = zbus::Connection::session().await.unwrap();
        magasin
            .object_server()
            .at(crate::permission_store::CHEMIN, FauxMagasinCapture)
            .await
            .unwrap();
        let iface = conn
            .object_server()
            .interface::<_, Capture>(OBJECT_PATH)
            .await
            .unwrap();
        iface.get_mut().await.magasin = magasin.unique_name().unwrap().to_string();
        // Refusée au magasin : 2, rien montré même si la carte accorderait.
        let (réponse, r) = appel("Screenshot", "s3", "org.exemple.refuse", HashMap::new()).await;
        assert_eq!((réponse, r.is_empty()), (ps::AUTRE, true));
        // Accordée au magasin : capturée sans carte (refusée ici).
        iface.get_mut().await.sans_carte = Some(CaptureSansCarte::Refuser);
        let (réponse, r) = appel("Screenshot", "s4", "org.exemple.accorde", HashMap::new()).await;
        assert_eq!(réponse, ps::OK);
        assert!(r.contains_key("uri"));
        // Rien rangé : la question, refusée → 1.
        let (réponse, r) = appel("Screenshot", "s5", "org.exemple.inconnue", HashMap::new()).await;
        assert_eq!((réponse, r.is_empty()), (ps::ANNULÉ, true));
        // La carte de choix annulée → 1.
        let (réponse, _) = appel(
            "Screenshot",
            "s6",
            "org.exemple.app",
            o(&[("interactive", Value::Bool(true))]),
        )
        .await;
        assert_eq!(réponse, ps::ANNULÉ);
        // La pipette : la couleur en composantes de 0 à 1.
        let (réponse, r) = appel("PickColor", "c1", "org.exemple.app", HashMap::new()).await;
        assert_eq!(réponse, ps::OK);
        let c = <(f64, f64, f64)>::try_from(r.get("color").unwrap().try_clone().unwrap()).unwrap();
        assert_eq!(c, (1.0, 128.0 / 255.0, 0.0));
        // Sortie vide des outils (Échap) : 1, pour la capture comme pour la
        // pipette.
        {
            let mut i = iface.get_mut().await;
            i.essai = Some((Vec::new(), String::new()));
            i.sans_carte = Some(CaptureSansCarte::Accorder);
        }
        let (réponse, r) = appel(
            "Screenshot",
            "s7",
            "org.exemple.app",
            o(&[("permission_store_checked", Value::Bool(true))]),
        )
        .await;
        assert_eq!((réponse, r.is_empty()), (ps::ANNULÉ, true));
        let (réponse, r) = appel("PickColor", "c2", "org.exemple.app", HashMap::new()).await;
        assert_eq!((réponse, r.is_empty()), (ps::ANNULÉ, true));
        let _ = std::fs::remove_dir_all(&dossier);
    }

    /// Un magasin de permissions d'essai : la table `screenshot` seule.
    struct FauxMagasinCapture;

    #[zbus::interface(name = "org.freedesktop.impl.portal.PermissionStore")]
    impl FauxMagasinCapture {
        fn lookup(
            &self,
            table: &str,
            id: &str,
        ) -> zbus::fdo::Result<(HashMap<String, Vec<String>>, OwnedValue)> {
            if (table, id) != ("screenshot", "screenshot") {
                return Err(zbus::fdo::Error::Failed("absente".into()));
            }
            Ok((
                HashMap::from([
                    ("org.exemple.accorde".to_string(), vec!["yes".to_string()]),
                    ("org.exemple.refuse".to_string(), vec!["no".to_string()]),
                ]),
                OwnedValue::from(0u32),
            ))
        }
    }
}
