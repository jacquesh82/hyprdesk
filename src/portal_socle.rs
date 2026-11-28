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

use std::process::ExitCode;
use std::sync::Mutex;

use tokio::sync::oneshot;
use zbus::Connection;
use zbus::fdo::RequestNameReply;
use zbus::object_server::ObjectServer;
use zbus::zvariant::ObjectPath;

/// Le nom du backend de hyprdesk sur le bus de session (le même que celui du
/// dialogue de fichiers, MLG-380 : un seul backend par bureau).
pub const BUS_NAME: &str = crate::filechooser::BUS_NAME;
/// Le chemin que le portail appelle.
pub const OBJECT_PATH: &str = crate::filechooser::OBJECT_PATH;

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
    match prendre_le_nom(&conn).await {
        Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => {
            tracing::info!(
                "portail : {BUS_NAME} tenu par hyprdesk-portal ; interfaces servies : aucune"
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
}
