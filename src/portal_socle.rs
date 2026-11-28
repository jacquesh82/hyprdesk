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
    // Le portail Wallpaper (MLG-385) : servie sans routage tant que
    // l'aperçu/confirmation n'est pas là (MLG-385 É2) — invisible jusqu'à lui.
    if let Err(e) = conn
        .object_server()
        .at(
            OBJECT_PATH,
            Wallpaper {
                fonds: dossier_fonds(),
                binaire: binaire_hyprdesk(),
                poser: true,
                carte: true,
                n: AtomicU64::new(0),
            },
        )
        .await
    {
        tracing::error!("portail : service wallpaper : {e}");
        return ExitCode::FAILURE;
    }
    // Le dialogue de fichiers (MLG-380) : chaque appel passe à la carte du
    // démon, à gtk sans elle.
    if let Err(e) = crate::filechooser::bus::servir_au_socle(&conn).await {
        tracing::error!("portail : service filechooser : {e}");
        return ExitCode::FAILURE;
    }
    match prendre_le_nom(&conn).await {
        Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => {
            tracing::info!(
                "portail : {BUS_NAME} tenu par hyprdesk-portal ; interfaces servies : wallpaper, filechooser"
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
fn binaire_hyprdesk() -> std::path::PathBuf {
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
    /// La version de l'API du portail (celle de la spec).
    #[zbus(property)]
    fn version(&self) -> u32 {
        1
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
        #[zbus(connection)] _conn: &zbus::Connection,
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
        // L'objet Request au handle reçu : l'application peut renoncer (sa
        // fermeture est acceptée sans suite tant qu'aucune carte ne l'attend).
        if let Err(e) = publier_request(server, &handle.as_ref()).await {
            tracing::warn!("portail wallpaper : objet Request {handle} : {e}");
        }
        let réponse = match self.traiter(&uri, &set_on).await {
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
    async fn traiter(&self, uri: &str, set_on: &SetOn) -> Result<(), String> {
        let source = fichier_de_l_uri(uri).ok_or_else(|| "URI autre que file://".to_string())?;
        if !source.is_file() {
            return Err(format!("{} : absent", source.display()));
        }
        let copie = copier(&source, &self.fonds)?;
        tracing::info!("portail wallpaper : image copiée {}", copie.display());
        let set_on = if self.carte {
            // Aperçu et confirmation au thème : une application ne pose pas
            // un fond sans accord.
            match crate::portal_carte::ouvrir(&copie, *set_on).await {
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

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;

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
}
