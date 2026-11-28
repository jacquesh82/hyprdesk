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
}
