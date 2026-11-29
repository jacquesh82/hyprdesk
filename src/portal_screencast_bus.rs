//! Relais ScreenCast du socle vers xdg-desktop-portal-hyprland (FDO.32,
//! MLG-429).
//!
//! Le frontend 1.22 envoie `ScreenCast.SelectSources` d'une session
//! RemoteDesktop au backend **ScreenCast**, avec le chemin de la session
//! créée chez le backend RemoteDesktop (`screen-cast.c`). xdph ne la
//! connaissant pas (`NOSESSION`), le socle qui sert RemoteDesktop sert aussi
//! ScreenCast, en relais : chaque appel passe à xdph **aux mêmes chemins**
//! de demande et de session (les deux noms de bus sont distincts, xdph
//! exporte ses objets chez lui). xdph garde le flux PipeWire et lance
//! toujours le sélecteur de hyprdesk (MLG-428) ; `restore_data` passe tel
//! quel. Décision et mesures : `plans/MLG-429.md`.
//!
//! - `Request.Close` reçu par le socle (ou le départ de l'application) :
//!   relayé chez xdph, réponse 2 ;
//! - `Session.Close` reçu par le socle : relayé chez xdph ; un `Closed`
//!   émis par xdph (1.5.0 n'en émet pas) ferme la session du socle ;
//! - les propriétés (`AvailableSourceTypes`, `AvailableCursorModes`,
//!   `version`) sont lues chez xdph à chaque lecture.
//!
//! - un `SelectSources` sur une session RemoteDesktop du socle
//!   ([`crate::portal_bureau_distant_bus::Registre`]) va à sa session miroir
//!   chez xdph, créée au même chemin par `RemoteDesktop.CreateSession` : une
//!   seule fois avant `Start`, la reprise de l'écran celle de la session ;
//!   `ScreenCast.Start` sur une telle session est refusé (c'est
//!   `RemoteDesktop.Start` qui démarre l'écran).
//!
//! Le relais est servi par le socle ([`crate::portal_socle::servir`]) et
//! déclaré dans `hyprdesk.portal` ; `hyprdesk-portals.conf` confie ScreenCast
//! à hyprdesk, xdph en repli (`hyprdesk;hyprland`, étape 6).

use std::collections::HashMap;

use zbus::object_server::ObjectServer;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use crate::portal_screencast::SCREENCAST;
use crate::portal_socle::{
    OBJECT_PATH, SESSION, abandon, fermer_session, fermeture, publier_request, publier_session,
    retirer_request,
};

/// Le nom de xdph sur le bus.
pub const XDPH: &str = "org.freedesktop.impl.portal.desktop.hyprland";
/// L'interface des demandes chez un backend.
pub const REQUEST: &str = "org.freedesktop.impl.portal.Request";

/// Réponse « autre » : abandonnée, ou xdph injoignable.
const AUTRE: u32 = 2;

/// Une réponse de portail : code et résultats.
pub type Réponse = (u32, HashMap<String, OwnedValue>);

/// Le relais ScreenCast servi par le socle.
pub struct Relais {
    /// Le backend relayé : xdph, ou un faux xdph (les tests, par son nom
    /// unique : jamais un nom activable sur un bus d'essai).
    pub cible: String,
    conn: zbus::Connection,
    /// Les sessions RemoteDesktop du socle (`None` : pas de RemoteDesktop).
    bureau: Option<crate::portal_bureau_distant_bus::Registre>,
}

impl Relais {
    pub fn new(conn: &zbus::Connection) -> Self {
        Relais::vers(conn, XDPH)
    }

    pub fn vers(conn: &zbus::Connection, cible: &str) -> Self {
        Relais {
            cible: cible.to_string(),
            conn: conn.clone(),
            bureau: None,
        }
    }

    /// Le relais qui connaît les sessions RemoteDesktop du socle.
    pub fn avec_bureau(mut self, registre: crate::portal_bureau_distant_bus::Registre) -> Self {
        self.bureau = Some(registre);
        self
    }

    /// La session est-elle une session RemoteDesktop du socle ?
    fn de_bureau(&self, session: &str) -> bool {
        self.bureau.as_ref().is_some_and(|b| b.contient(session))
    }
}

/// Les propriétés de xdph 1.5.0 (`Screencopy.cpp:802`) : types de sources
/// (écran 1, fenêtre 2, zone 4), modes du curseur (caché 1, incrusté 2),
/// version.
pub const PROPRIÉTÉS_XDPH: [(&str, u32); 3] = [
    ("AvailableSourceTypes", 7),
    ("AvailableCursorModes", 3),
    ("version", VERSION_XDPH),
];

/// La version de ScreenCast de xdph 1.5.0 : celle que le relais publie
/// quand xdph ne tient pas son nom ([`crate::portal_socle::VERSIONS`] ;
/// sinon, celle que xdph publie).
pub const VERSION_XDPH: u32 = 6;

/// La valeur de xdph 1.5.0 pour la propriété `nom`.
pub fn propriété_connue(nom: &str) -> Option<u32> {
    PROPRIÉTÉS_XDPH
        .iter()
        .find(|(n, _)| *n == nom)
        .map(|(_, v)| *v)
}

/// Lit une propriété `u` de ScreenCast chez `cible`. Un nom bien connu
/// sans propriétaire n'est pas réveillé (une lecture de propriété
/// l'activerait : sur un bus d'essai, le vrai xdph) : les valeurs de xdph
/// 1.5.0 sont rendues, xdph sera activé par le premier vrai appel.
pub async fn propriété(conn: &zbus::Connection, cible: &str, nom: &str) -> Option<u32> {
    if !cible.starts_with(':') {
        let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
        let nommé = zbus::names::BusName::try_from(cible).ok()?;
        if !dbus.name_has_owner(nommé).await.unwrap_or(false) {
            return propriété_connue(nom);
        }
    }
    let p = zbus::fdo::PropertiesProxy::builder(conn)
        .destination(cible.to_string())
        .ok()?
        .path(OBJECT_PATH)
        .ok()?
        .build()
        .await
        .ok()?;
    let v = p
        .get(zbus::names::InterfaceName::try_from(SCREENCAST).ok()?, nom)
        .await
        .ok()?;
    u32::try_from(v).ok()
}

/// Appelle `méthode` de ScreenCast chez `cible` et rend sa réponse ; si la
/// demande est abandonnée avant (`fin`), `Request.Close` est relayé chez
/// `cible` au même handle et la réponse vaut 2. Une erreur de `cible` vaut
/// 2 aussi (journalisée).
pub async fn relayer<B>(
    conn: &zbus::Connection,
    cible: &str,
    handle: &ObjectPath<'_>,
    méthode: &str,
    corps: &B,
    fin: crate::portal_socle::Fermeture,
) -> Réponse
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let appel = conn.call_method(Some(cible), OBJECT_PATH, Some(SCREENCAST), méthode, corps);
    tokio::select! {
        r = appel => match r {
            Ok(m) => match m.body().deserialize::<Réponse>() {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!("portail screencast : réponse de {méthode} illisible : {e}");
                    (AUTRE, HashMap::new())
                }
            },
            Err(e) => {
                tracing::warn!("portail screencast : {méthode} chez {cible} : {e}");
                (AUTRE, HashMap::new())
            }
        },
        _ = fin => {
            if let Err(e) = conn
                .call_method(Some(cible), handle, Some(REQUEST), "Close", &())
                .await
            {
                tracing::debug!("portail screencast : Close relayé ({handle}) : {e}");
            }
            (AUTRE, HashMap::new())
        }
    }
}

/// Relaie `Session.Close` chez `cible`.
pub async fn fermer_chez(conn: &zbus::Connection, cible: &str, session: &ObjectPath<'_>) {
    if let Err(e) = conn
        .call_method(Some(cible), session, Some(SESSION), "Close", &())
        .await
    {
        tracing::debug!("portail screencast : Session.Close relayé ({session}) : {e}");
    }
}

/// Publie la session du socle au chemin donné et la tient : son `Close`
/// (par le frontend) est relayé chez `cible` ; un `Closed` émis par `cible`
/// sur ce chemin la ferme au socle. La tâche finit avec la session.
pub async fn tenir_session(
    conn: &zbus::Connection,
    server: &ObjectServer,
    cible: &str,
    session: &ObjectPath<'_>,
) -> zbus::Result<()> {
    use iced::futures::StreamExt;

    let close = publier_session(server, session).await?;
    let règle = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(cible.to_string())?
        .path(session.to_owned())?
        .interface(SESSION)?
        .member("Closed")?
        .build();
    let fermé = zbus::MessageStream::for_match_rule(règle, conn, Some(4)).await;
    let conn = conn.clone();
    let cible = cible.to_string();
    let chemin: OwnedObjectPath = session.to_owned().into();
    tokio::spawn(async move {
        let signal = async {
            match fermé {
                Ok(mut s) => {
                    s.next().await;
                }
                Err(_) => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            r = close => {
                if r.is_ok() {
                    fermer_chez(&conn, &cible, &chemin.as_ref()).await;
                }
            }
            _ = signal => {
                tracing::info!("portail screencast : session {chemin} fermée par le backend");
            }
        }
        let _ = fermer_session(&conn, &chemin.as_ref()).await;
    });
    Ok(())
}

#[zbus::interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl Relais {
    /// Types de sources de xdph (écran, fenêtre, zone) ; 0 s'il ne répond
    /// pas.
    #[zbus(property, name = "AvailableSourceTypes")]
    async fn available_source_types(&self) -> u32 {
        propriété(&self.conn, &self.cible, "AvailableSourceTypes")
            .await
            .unwrap_or(0)
    }

    /// Modes du curseur de xdph ; 0 s'il ne répond pas.
    #[zbus(property, name = "AvailableCursorModes")]
    async fn available_cursor_modes(&self) -> u32 {
        propriété(&self.conn, &self.cible, "AvailableCursorModes")
            .await
            .unwrap_or(0)
    }

    /// La version de xdph : c'est son interface que le relais sert telle
    /// quelle ; 1 s'il ne répond pas.
    #[zbus(property, name = "version")]
    async fn version(&self) -> u32 {
        propriété(&self.conn, &self.cible, "version")
            .await
            .unwrap_or(1)
    }

    /// Crée la session chez xdph, puis la publie au socle (au même chemin).
    async fn create_session(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Réponse {
        let r = self
            .relayer_avec_request(
                conn,
                server,
                &handle,
                "CreateSession",
                &(&handle, &session_handle, &app_id, &options),
            )
            .await;
        if r.0 == 0
            && let Err(e) = tenir_session(conn, server, &self.cible, &session_handle.as_ref()).await
        {
            tracing::warn!("portail screencast : session {session_handle} : {e}");
            fermer_chez(conn, &self.cible, &session_handle.as_ref()).await;
            return (AUTRE, HashMap::new());
        }
        tracing::info!(
            "portail screencast : session {session_handle} de {app_id} : {}",
            r.0
        );
        r
    }

    /// Le choix des sources : xdph lance le sélecteur de hyprdesk.
    async fn select_sources(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Réponse {
        // Une session RemoteDesktop : une seule fois, avant Start ; sa
        // reprise d'écran à elle.
        let options = match self
            .bureau
            .as_ref()
            .and_then(|b| b.avant_sources(session_handle.as_str(), &options))
        {
            None => options,
            Some(Ok(o)) => o,
            Some(Err(_)) => {
                tracing::info!(
                    "portail screencast : SelectSources hors de son temps sur {session_handle}"
                );
                return (AUTRE, HashMap::new());
            }
        };
        let r = self
            .relayer_avec_request(
                conn,
                server,
                &handle,
                "SelectSources",
                &(&handle, &session_handle, &app_id, &options),
            )
            .await;
        if r.0 == 0
            && let Some(b) = &self.bureau
        {
            b.sources_choisies(session_handle.as_str());
        }
        r
    }

    /// Le démarrage : les flux de xdph (`streams`), `restore_data`.
    #[allow(clippy::too_many_arguments)]
    async fn start(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Réponse {
        if self.de_bureau(session_handle.as_str()) {
            tracing::info!(
                "portail screencast : Start sur la session RemoteDesktop {session_handle} refusé"
            );
            return (AUTRE, HashMap::new());
        }
        self.relayer_avec_request(
            conn,
            server,
            &handle,
            "Start",
            &(&handle, &session_handle, &app_id, &parent_window, &options),
        )
        .await
    }
}

impl Relais {
    /// Publie l'objet `Request` au socle le temps de l'appel relayé.
    async fn relayer_avec_request<B>(
        &self,
        conn: &zbus::Connection,
        server: &ObjectServer,
        handle: &OwnedObjectPath,
        méthode: &str,
        corps: &B,
    ) -> Réponse
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let close = match publier_request(server, &handle.as_ref()).await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("portail screencast : objet Request {handle} : {e}");
                return (AUTRE, HashMap::new());
            }
        };
        let fin = fermeture(abandon(conn, &handle.as_ref(), close));
        let r = relayer(conn, &self.cible, &handle.as_ref(), méthode, corps, fin).await;
        retirer_request(server, &handle.as_ref()).await;
        r
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use zbus::zvariant::Value;

    #[test]
    fn propriétés_de_xdph_connues() {
        assert_eq!(propriété_connue("version"), Some(6));
        assert_eq!(propriété_connue("AvailableSourceTypes"), Some(7));
        assert_eq!(propriété_connue("AvailableCursorModes"), Some(3));
        assert_eq!(propriété_connue("AvailableDeviceTypes"), None);
    }

    /// Un faux xdph : chaque appel noté (méthode, handle, session),
    /// `SelectSources` attend `Request.Close` quand l'option `attendre` est
    /// posée, `Start` rend un flux.
    #[derive(Default, Clone)]
    pub(crate) struct FauxXdph {
        pub(crate) appels: Arc<Mutex<Vec<(String, String, String)>>>,
        pub(crate) fermés: Arc<Mutex<Vec<String>>>,
        pub(crate) attente: Arc<tokio::sync::Notify>,
        /// Les options reçues par `SelectSources`, dans l'ordre.
        pub(crate) options: Arc<Mutex<Vec<HashMap<String, OwnedValue>>>>,
    }

    impl FauxXdph {
        fn noter(&self, m: &str, h: &OwnedObjectPath, s: &OwnedObjectPath) {
            self.appels
                .lock()
                .unwrap()
                .push((m.to_string(), h.to_string(), s.to_string()));
        }
    }

    #[zbus::interface(name = "org.freedesktop.impl.portal.ScreenCast")]
    impl FauxXdph {
        #[zbus(property, name = "AvailableSourceTypes")]
        fn available_source_types(&self) -> u32 {
            7
        }
        #[zbus(property, name = "AvailableCursorModes")]
        fn available_cursor_modes(&self) -> u32 {
            3
        }
        #[zbus(property, name = "version")]
        fn version(&self) -> u32 {
            6
        }
        async fn create_session(
            &self,
            h: OwnedObjectPath,
            s: OwnedObjectPath,
            _a: String,
            _o: HashMap<String, OwnedValue>,
            #[zbus(object_server)] server: &ObjectServer,
        ) -> Réponse {
            self.noter("CreateSession", &h, &s);
            server
                .at(
                    &s,
                    FausseSession {
                        fermés: self.fermés.clone(),
                        chemin: s.to_string(),
                    },
                )
                .await
                .unwrap();
            (0, HashMap::new())
        }
        async fn select_sources(
            &self,
            h: OwnedObjectPath,
            s: OwnedObjectPath,
            _a: String,
            o: HashMap<String, OwnedValue>,
            #[zbus(object_server)] server: &ObjectServer,
        ) -> Réponse {
            self.noter("SelectSources", &h, &s);
            self.options.lock().unwrap().push(
                o.iter()
                    .map(|(k, v)| (k.clone(), v.try_clone().unwrap()))
                    .collect(),
            );
            if o.contains_key("attendre") {
                server
                    .at(
                        &h,
                        FausseDemande {
                            attente: self.attente.clone(),
                            fermés: self.fermés.clone(),
                            chemin: h.to_string(),
                        },
                    )
                    .await
                    .unwrap();
                self.attente.notified().await;
                return (1, HashMap::new());
            }
            (0, HashMap::new())
        }
        async fn start(
            &self,
            h: OwnedObjectPath,
            s: OwnedObjectPath,
            _a: String,
            _p: String,
            _o: HashMap<String, OwnedValue>,
        ) -> Réponse {
            self.noter("Start", &h, &s);
            let flux: Vec<(u32, HashMap<String, Value>)> = vec![(
                57,
                HashMap::from([
                    ("source_type".to_string(), Value::U32(1)),
                    ("size".to_string(), Value::from((1920i32, 1080i32))),
                    ("mapping_id".to_string(), Value::from("DP-1")),
                ]),
            )];
            // Une reprise à la façon de xdph : `(suv)`.
            let reprise = zbus::zvariant::StructureBuilder::new()
                .add_field("hyprland")
                .add_field(3u32)
                .append_field(Value::Value(Box::new(Value::from("faux"))))
                .build()
                .unwrap();
            (
                0,
                HashMap::from([
                    (
                        "streams".to_string(),
                        OwnedValue::try_from(Value::from(flux)).unwrap(),
                    ),
                    (
                        "restore_data".to_string(),
                        OwnedValue::try_from(Value::Structure(reprise)).unwrap(),
                    ),
                ]),
            )
        }
    }

    struct FausseDemande {
        attente: Arc<tokio::sync::Notify>,
        fermés: Arc<Mutex<Vec<String>>>,
        chemin: String,
    }

    #[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
    impl FausseDemande {
        fn close(&self) {
            self.fermés.lock().unwrap().push(self.chemin.clone());
            self.attente.notify_one();
        }
    }

    struct FausseSession {
        fermés: Arc<Mutex<Vec<String>>>,
        chemin: String,
    }

    #[zbus::interface(name = "org.freedesktop.impl.portal.Session")]
    impl FausseSession {
        fn close(&self) {
            self.fermés.lock().unwrap().push(self.chemin.clone());
        }
    }

    /// Le relais sur un bus privé (`dbus-run-session`), vers un faux xdph
    /// joint par son nom unique (aucun service activé) : propriétés de xdph ;
    /// CreateSession, SelectSources, Start relayés aux mêmes chemins, flux
    /// rendus ; session publiée au socle, son `Close` relayé ; `Request.Close`
    /// pendant SelectSources relayé chez xdph, réponse 2 ; l'objet `Request`
    /// retiré après chaque réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn relais_sur_le_bus() {
        let faux = FauxXdph::default();
        let xdph = zbus::Connection::session().await.unwrap();
        xdph.object_server()
            .at(OBJECT_PATH, faux.clone())
            .await
            .unwrap();
        let cible = xdph.unique_name().unwrap().to_string();
        let socle = zbus::Connection::session().await.unwrap();
        socle
            .object_server()
            .at(OBJECT_PATH, Relais::vers(&socle, &cible))
            .await
            .unwrap();
        let dest = socle.unique_name().unwrap().to_string();
        let app = zbus::Connection::session().await.unwrap();

        assert_eq!(propriété(&app, &dest, "version").await, Some(6));
        assert_eq!(
            propriété(&app, &dest, "AvailableSourceTypes").await,
            Some(7)
        );
        assert_eq!(
            propriété(&app, &dest, "AvailableCursorModes").await,
            Some(3)
        );
        // Un nom bien connu sans propriétaire n'est pas réveillé : les valeurs
        // de xdph 1.5.0 (nom d'essai, jamais celui de xdph sur ce bus).
        let sans = "org.hyprdesk.essai.SansProprietaire";
        assert_eq!(propriété(&app, sans, "version").await, Some(6));
        assert_eq!(propriété(&app, sans, "AvailableSourceTypes").await, Some(7));
        assert_eq!(propriété(&app, sans, "Inconnue").await, None);

        let req = |j: &str| {
            OwnedObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/request/org_example/{j}"
            ))
            .unwrap()
        };
        let session =
            OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/session/org_example/s1")
                .unwrap();
        let appel = |m: &'static str, h: OwnedObjectPath, o: HashMap<String, OwnedValue>| {
            let app = app.clone();
            let dest = dest.clone();
            let session = session.clone();
            async move {
                let r = if m == "Start" {
                    app.call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(SCREENCAST),
                        m,
                        &(&h, &session, "org.exemple.Sonde", "", &o),
                    )
                    .await
                } else {
                    app.call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(SCREENCAST),
                        m,
                        &(&h, &session, "org.exemple.Sonde", &o),
                    )
                    .await
                };
                let r: Réponse = r.unwrap().body().deserialize().unwrap();
                r
            }
        };
        let vide = HashMap::<String, OwnedValue>::new;
        assert_eq!(appel("CreateSession", req("c1"), vide()).await.0, 0);
        assert_eq!(appel("SelectSources", req("c2"), vide()).await.0, 0);
        let (code, r) = appel("Start", req("c3"), vide()).await;
        assert_eq!(code, 0);
        assert_eq!(r["streams"].value_signature().to_string(), "a(ua{sv})");
        {
            let a = faux.appels.lock().unwrap();
            let noms: Vec<&str> = a.iter().map(|(m, _, _)| m.as_str()).collect();
            assert_eq!(noms, ["CreateSession", "SelectSources", "Start"]);
            assert!(a.iter().all(|(_, _, s)| s == session.as_str()));
            assert_eq!(a[2].1, req("c3").as_str());
        }
        // L'objet Request du socle ne reste pas servi.
        let close = app
            .call_method(Some(dest.as_str()), req("c3"), Some(REQUEST), "Close", &())
            .await;
        assert!(close.is_err());

        // Abandon pendant SelectSources : Close relayé, réponse 2.
        let attente = tokio::spawn(appel(
            "SelectSources",
            req("c4"),
            HashMap::from([("attendre".to_string(), OwnedValue::from(true))]),
        ));
        for _ in 0..50 {
            if faux.appels.lock().unwrap().len() == 4 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        app.call_method(Some(dest.as_str()), req("c4"), Some(REQUEST), "Close", &())
            .await
            .unwrap();
        assert_eq!(attente.await.unwrap().0, 2);
        assert!(faux.fermés.lock().unwrap().contains(&req("c4").to_string()));

        // Session.Close au socle : relayé chez xdph, objet retiré au socle.
        app.call_method(Some(dest.as_str()), &session, Some(SESSION), "Close", &())
            .await
            .unwrap();
        for _ in 0..50 {
            if faux.fermés.lock().unwrap().contains(&session.to_string()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(faux.fermés.lock().unwrap().contains(&session.to_string()));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let encore = app
            .call_method(Some(dest.as_str()), &session, Some(SESSION), "Close", &())
            .await;
        assert!(encore.is_err());
    }

    /// Banc manuel (jamais dans verify.sh) : le relais vers un **vrai** xdph
    /// qui tient son nom sur un bus privé sans activation, dans un Hyprland
    /// imbriqué jetable (`HYPRDESK_ESSAI_XDPH=1`, sinon rien n'est fait) :
    /// CreateSession, SelectSources (écran), Start rendent le flux de l'écran
    /// choisi par le sélecteur d'essai ; Session.Close relayé.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "banc : bus privé sans activation, Hyprland imbriqué, vrai xdph"]
    async fn relais_vers_un_vrai_xdph() {
        if std::env::var("HYPRDESK_ESSAI_XDPH").as_deref() != Ok("1") {
            return;
        }
        let socle = zbus::Connection::session().await.unwrap();
        socle
            .object_server()
            .at(OBJECT_PATH, Relais::new(&socle))
            .await
            .unwrap();
        let dest = socle.unique_name().unwrap().to_string();
        let app = zbus::Connection::session().await.unwrap();
        println!("version {:?}", propriété(&app, &dest, "version").await);
        println!(
            "sources {:?}",
            propriété(&app, &dest, "AvailableSourceTypes").await
        );
        let req = |j: &str| {
            OwnedObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/request/org_example/{j}"
            ))
            .unwrap()
        };
        let session =
            OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/session/org_example/b1")
                .unwrap();
        let o = HashMap::<String, OwnedValue>::new();
        let r = app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(SCREENCAST),
                "CreateSession",
                &(req("b1"), &session, "org.exemple.Banc", &o),
            )
            .await
            .unwrap();
        let (c, _) = r.body().deserialize::<Réponse>().unwrap();
        println!("CreateSession {c}");
        assert_eq!(c, 0);
        let types = HashMap::from([("types".to_string(), OwnedValue::from(1u32))]);
        let r = app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(SCREENCAST),
                "SelectSources",
                &(req("b2"), &session, "org.exemple.Banc", &types),
            )
            .await
            .unwrap();
        let (c, _) = r.body().deserialize::<Réponse>().unwrap();
        println!("SelectSources {c}");
        assert_eq!(c, 0);
        let r = app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(SCREENCAST),
                "Start",
                &(req("b3"), &session, "org.exemple.Banc", "", &o),
            )
            .await
            .unwrap();
        let (c, res) = r.body().deserialize::<Réponse>().unwrap();
        println!("Start {c} {res:?}");
        assert_eq!(c, 0);
        let flux = crate::portal_bureau_distant::flux_de(&res["streams"]);
        println!("flux {flux:?}");
        assert_eq!(flux.len(), 1);
        assert_eq!(flux[0].source, 1);
        app.call_method(Some(dest.as_str()), &session, Some(SESSION), "Close", &())
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
}
