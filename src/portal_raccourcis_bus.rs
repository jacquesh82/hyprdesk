//! Portail GlobalShortcuts servi par le socle `hyprdesk-portal` (FDO.34,
//! MLG-431) : sessions, liaisons, et signaux `Activated` / `Deactivated`
//! nés des lignes `custom>>hyprdesk-gs:…` de la socket2 de Hyprland. La
//! logique pure est dans [`crate::portal_raccourcis`].
//!
//! Une session vit de `CreateSession` à son `Close` ou au départ de
//! l'application du bus. `BindShortcuts` rend aussitôt les raccourcis déjà
//! choisis (fichier `global-shortcuts.json`) ; les raccourcis nouveaux
//! passent par le dialogue de liaison (étape 3 du plan) — sans lui, ils sont
//! rendus sans touche et rien n'est retenu.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use zbus::Connection;
use zbus::object_server::{ObjectServer, SignalEmitter};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use crate::portal_raccourcis::{self as gs, Geste, Liaison, Retenues, Session};
use crate::portal_socle::OBJECT_PATH;

/// Liste `a(sa{sv})` de la spec.
pub type ListeSpec = Vec<(String, HashMap<String, OwnedValue>)>;

/// Le dossier de configuration de hyprdesk (celui de settings.lua).
pub fn dossier_config() -> PathBuf {
    crate::config::default_path().with_file_name("hyprdesk")
}

/// L'implémentation du portail GlobalShortcuts servie par le socle.
pub struct Raccourcis {
    /// Le fichier des liaisons retenues.
    pub fichier: PathBuf,
    sessions: Mutex<Vec<Session>>,
    n: AtomicU64,
}

impl Default for Raccourcis {
    fn default() -> Self {
        Raccourcis::avec(gs::chemin(&dossier_config()))
    }
}

/// Le nom du programme d'un processus (`/proc/<pid>/exe`, sinon `comm`).
fn programme_de(pid: u32) -> Option<String> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
    let nom = exe
        .as_deref()
        .and_then(|p| p.file_name())
        .map(|n| {
            n.to_string_lossy()
                .trim_end_matches(" (deleted)")
                .to_string()
        })
        .filter(|n| !n.is_empty());
    nom.or_else(|| {
        std::fs::read_to_string(format!("/proc/{pid}/comm"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    })
}

/// Horodatage des signaux, en millisecondes (base libre selon la spec).
fn maintenant_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Raccourcis {
    pub fn avec(fichier: PathBuf) -> Self {
        Raccourcis {
            fichier,
            sessions: Mutex::new(Vec::new()),
            n: AtomicU64::new(0),
        }
    }

    /// Les sessions vivantes (copie).
    pub fn sessions(&self) -> Vec<Session> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn session(&self, handle: &str) -> Option<Session> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|s| s.handle == handle)
            .cloned()
    }

    fn lier_dans_la_session(&self, handle: &str, ids: Vec<String>) {
        if let Some(s) = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
            .find(|s| s.handle == handle)
        {
            s.liés = ids;
        }
    }

    /// Retire une session (fermée par l'application, ou départ du bus) : le
    /// signal `Closed` part de `fermer_session`, l'objet est retiré.
    pub async fn retirer(&self, conn: &Connection, handle: &ObjectPath<'_>) {
        let parti = {
            let mut s = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let avant = s.len();
            s.retain(|x| x.handle != handle.as_str());
            s.len() != avant
        };
        crate::portal_socle::fermer_session(conn, handle).await.ok();
        if parti {
            tracing::info!("portail raccourcis : session {handle} fermée");
        }
    }

    /// Les liaisons rendues pour la session : dans l'ordre demandé, celles
    /// retenues, les autres sans touche.
    fn liaisons_de(retenues: &Retenues, app: &str, ids: &[String]) -> Vec<Liaison> {
        ids.iter()
            .map(|id| {
                retenues.trouve(app, id).cloned().unwrap_or(Liaison {
                    app: app.to_string(),
                    id: id.clone(),
                    description: String::new(),
                    combo: String::new(),
                    quand: 0,
                })
            })
            .collect()
    }
}

/// Émet `Activated` ou `Deactivated` aux sessions que vise un événement de
/// la socket2 ; rend le nombre de sessions prévenues.
pub async fn émettre(conn: &Connection, ligne: &str) -> usize {
    let Some((geste, app, id)) = gs::lire_événement(ligne) else {
        return 0;
    };
    let Ok(réf) = conn
        .object_server()
        .interface::<_, Raccourcis>(OBJECT_PATH)
        .await
    else {
        return 0;
    };
    let sessions = réf.get().await.sessions();
    let visées = gs::visées(&sessions, &app, &id);
    let t = maintenant_ms();
    for h in &visées {
        let Ok(chemin) = ObjectPath::try_from(*h) else {
            continue;
        };
        let r = match geste {
            Geste::Appui => {
                Raccourcis::activated(réf.signal_emitter(), chemin, &id, t, HashMap::new()).await
            }
            Geste::Relâche => {
                Raccourcis::deactivated(réf.signal_emitter(), chemin, &id, t, HashMap::new()).await
            }
        };
        if let Err(e) = r {
            tracing::warn!("portail raccourcis : signal à {h} : {e}");
        }
    }
    visées.len()
}

/// Lit la socket2 de Hyprland et émet les signaux des raccourcis ; se
/// reconnecte si Hyprland redémarre ou n'est pas encore là. Ne finit pas.
pub async fn écouter_hyprland(conn: Connection) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    loop {
        match hyprpanel_core::ipc::event_socket_path() {
            Ok(chemin) => match tokio::net::UnixStream::connect(&chemin).await {
                Ok(flux) => {
                    let mut lignes = BufReader::new(flux).lines();
                    while let Ok(Some(l)) = lignes.next_line().await {
                        if l.starts_with("custom>>") {
                            émettre(&conn, &l).await;
                        }
                    }
                    tracing::info!("portail raccourcis : socket2 de Hyprland fermée, reconnexion");
                }
                Err(e) => tracing::debug!("portail raccourcis : {} : {e}", chemin.display()),
            },
            Err(e) => tracing::debug!("portail raccourcis : socket2 de Hyprland : {e}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.GlobalShortcuts")]
impl Raccourcis {
    /// Une application ouvre une session : publiée au chemin reçu, close à
    /// son `Close` ou au départ de l'application du bus.
    async fn create_session(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let expéditeur = gs::expéditeur_de_session(session_handle.as_str());
        let programme = match &expéditeur {
            Some(e) => crate::portal_socle::pid_de(conn, e)
                .await
                .and_then(programme_de),
            None => None,
        };
        let app = gs::identité(&app_id, programme.as_deref());
        tracing::info!("portail raccourcis : session {n} de {app} ({session_handle})");
        let fermer =
            match crate::portal_socle::publier_session(server, &session_handle.as_ref()).await {
                Ok(f) => f,
                Err(e) => {
                    tracing::warn!("portail raccourcis : session {session_handle} : {e}");
                    return (gs::AUTRE, HashMap::new());
                }
            };
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Session {
                handle: session_handle.to_string(),
                app,
                liés: Vec::new(),
            });
        crate::portal_socle::retirer_request(server, &handle.as_ref()).await;
        if let Ok(réf) = server.interface::<_, Raccourcis>(OBJECT_PATH).await {
            let conn2 = conn.clone();
            let chemin = session_handle.clone();
            tokio::spawn(async move {
                let parti = async {
                    match &expéditeur {
                        Some(e) => crate::portal_socle::depart(&conn2, e).await,
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    _ = fermer => {}
                    () = parti => {}
                }
                réf.get().await.retirer(&conn2, &chemin.as_ref()).await;
            });
        }
        (gs::OK, HashMap::new())
    }

    /// L'application lie ses raccourcis : ceux déjà choisis rendus aussitôt,
    /// les nouveaux au dialogue de liaison.
    async fn bind_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        shortcuts: ListeSpec,
        parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let Some(session) = self.session(session_handle.as_str()) else {
            tracing::warn!(
                "portail raccourcis : BindShortcuts sur une session inconnue {session_handle}"
            );
            return (gs::AUTRE, HashMap::new());
        };
        let demandés = gs::demandés(&shortcuts);
        let mut retenues = Retenues::charger(&self.fichier);
        let fusion = retenues.fusion(&session.app, &demandés);
        let mut changé = false;
        for l in &fusion.connus {
            changé |= retenues.décrire(&l.app, &l.id, &l.description);
        }
        if changé && let Err(e) = retenues.enregistrer(&self.fichier) {
            tracing::warn!("portail raccourcis : {} : {e}", self.fichier.display());
        }
        tracing::info!(
            "portail raccourcis : {} lie {} raccourci(s) ({} connu(s), {} nouveau(x)) ({parent_window})",
            session.app,
            demandés.len(),
            fusion.connus.len(),
            fusion.nouveaux.len()
        );
        let ids: Vec<String> = demandés.iter().map(|d| d.id.clone()).collect();
        self.lier_dans_la_session(session_handle.as_str(), ids.clone());
        let mut rendues = Raccourcis::liaisons_de(&retenues, &session.app, &ids);
        // Les nouveaux, sans dialogue : rendus avec leur description, sans
        // touche, et rien n'est retenu.
        for l in rendues.iter_mut() {
            if let Some(d) = demandés.iter().find(|d| d.id == l.id)
                && l.description.is_empty()
            {
                l.description = d.description.clone();
            }
        }
        (gs::OK, gs::résultats(&rendues))
    }

    /// Les raccourcis liés par la session, avec leur touche.
    async fn list_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let Some(session) = self.session(session_handle.as_str()) else {
            return (gs::AUTRE, HashMap::new());
        };
        let retenues = Retenues::charger(&self.fichier);
        let liaisons = Raccourcis::liaisons_de(&retenues, &session.app, &session.liés);
        (gs::OK, gs::résultats(&liaisons))
    }

    /// L'application demande à régler ses raccourcis (version 2) : la liste
    /// de Réglages → Clavier, pour elle (étape 4 du plan) ; journalisé.
    async fn configure_shortcuts(
        &self,
        session_handle: OwnedObjectPath,
        parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) {
        tracing::info!(
            "portail raccourcis : réglage demandé par {session_handle} ({parent_window})"
        );
    }

    /// Un raccourci lié a été pressé.
    #[zbus(signal)]
    async fn activated(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        shortcut_id: &str,
        timestamp: u64,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;

    /// Un raccourci lié a été relâché.
    #[zbus(signal)]
    async fn deactivated(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        shortcut_id: &str,
        timestamp: u64,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;

    /// Les touches d'une session ont changé (Réglages → Clavier).
    #[zbus(signal)]
    async fn shortcuts_changed(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        shortcuts: ListeSpec,
    ) -> zbus::Result<()>;

    /// La version de l'interface, sous le nom de la spec
    /// ([`crate::portal_socle::VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        crate::portal_socle::version_de(gs::GLOBAL_SHORTCUTS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn opts(v: &[(&str, &str)]) -> HashMap<String, OwnedValue> {
        v.iter()
            .map(|(k, s)| {
                (
                    k.to_string(),
                    OwnedValue::try_from(Value::from(s.to_string())).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn programme_du_processus_courant() {
        assert!(programme_de(std::process::id()).is_some_and(|p| !p.is_empty()));
        assert_eq!(programme_de(u32::MAX), None);
    }

    /// L'interface GlobalShortcuts sur le bus (MLG-431) : `version` 2, une
    /// session créée puis liée (raccourci connu rendu avec sa touche, nouveau
    /// sans touche), `ListShortcuts`, `Activated` et `Deactivated` émis à la
    /// seule session visée par une ligne de la socket2, `Close` qui retire la
    /// session.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn raccourcis_sur_le_bus() {
        use iced::futures::StreamExt;
        let base = std::env::temp_dir().join(format!("hyprdesk-gs-bus-{}", std::process::id()));
        let fichier = gs::chemin(&base);
        let mut r = Retenues::default();
        r.retenir(Liaison {
            app: "org.exemple.Lecteur".into(),
            id: "lecture".into(),
            description: "Lecture".into(),
            combo: "SUPER + F9".into(),
            quand: 1,
        });
        r.enregistrer(&fichier).unwrap();
        let conn = zbus::Connection::session().await.unwrap();
        conn.object_server()
            .at(OBJECT_PATH, Raccourcis::avec(fichier.clone()))
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        // Le chemin de session porte l'expéditeur : ici, cette connexion (son
        // départ fermerait la session).
        let moi = dest.trim_start_matches(':').replace('.', "_");
        let proxy = zbus::Proxy::new(&conn, dest.clone(), OBJECT_PATH, gs::GLOBAL_SHORTCUTS)
            .await
            .unwrap();
        let v: u32 = proxy.get_property("version").await.unwrap();
        assert_eq!(v, 2);
        // Deux sessions : l'application qui a ses liaisons, et une autre.
        let req = |n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{moi}/{n}"))
                .unwrap()
        };
        let ses = |n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/session/{moi}/{n}"))
                .unwrap()
        };
        for (s, app) in [("a", "org.exemple.Lecteur"), ("b", "org.exemple.Autre")] {
            let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
                .call(
                    "CreateSession",
                    &(req(s), ses(s), app, HashMap::<String, OwnedValue>::new()),
                )
                .await
                .unwrap();
            assert_eq!(code, gs::OK);
        }
        let demandés: ListeSpec = vec![
            ("lecture".into(), opts(&[("description", "Lecture/pause")])),
            (
                "suivant".into(),
                opts(&[
                    ("description", "Suivant"),
                    ("preferred_trigger", "LOGO+F10"),
                ]),
            ),
        ];
        let (code, rés): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "BindShortcuts",
                &(
                    req("c"),
                    ses("a"),
                    demandés.clone(),
                    "",
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, gs::OK);
        let liste: ListeSpec = rés["shortcuts"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(liste.len(), 2);
        assert_eq!(liste[0].0, "lecture");
        let touche = |l: &(String, HashMap<String, OwnedValue>)| -> String {
            l.1["trigger_description"]
                .try_clone()
                .unwrap()
                .try_into()
                .unwrap()
        };
        assert!(touche(&liste[0]).contains("F9"));
        assert_eq!(touche(&liste[1]), "");
        // La description à jour retenue ; le nouveau, rien retenu.
        let relu = Retenues::charger(&fichier);
        assert_eq!(
            relu.trouve("org.exemple.Lecteur", "lecture")
                .unwrap()
                .description,
            "Lecture/pause"
        );
        assert!(relu.trouve("org.exemple.Lecteur", "suivant").is_none());
        // ListShortcuts rend les mêmes.
        let (code, rés): (u32, HashMap<String, OwnedValue>) = proxy
            .call("ListShortcuts", &(req("d"), ses("a")))
            .await
            .unwrap();
        assert_eq!(code, gs::OK);
        let liste: ListeSpec = rés["shortcuts"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(liste.len(), 2);
        // Session inconnue : « autre ».
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call("ListShortcuts", &(req("e"), ses("zz")))
            .await
            .unwrap();
        assert_eq!(code, gs::AUTRE);
        // Une ligne de la socket2 : Activated à la seule session « a ».
        let mut activés = proxy.receive_signal("Activated").await.unwrap();
        let mut désactivés = proxy.receive_signal("Deactivated").await.unwrap();
        let ligne = format!(
            "custom>>{}",
            gs::charge(Geste::Appui, "org.exemple.Lecteur", "lecture")
        );
        assert_eq!(émettre(&conn, &ligne).await, 1);
        let m = tokio::time::timeout(std::time::Duration::from_secs(5), activés.next())
            .await
            .unwrap()
            .unwrap();
        let (h, id, _t, _o): (OwnedObjectPath, String, u64, HashMap<String, OwnedValue>) =
            m.body().deserialize().unwrap();
        assert_eq!(h, ses("a"));
        assert_eq!(id, "lecture");
        let ligne = format!(
            "custom>>{}",
            gs::charge(Geste::Relâche, "org.exemple.Lecteur", "lecture")
        );
        assert_eq!(émettre(&conn, &ligne).await, 1);
        let m = tokio::time::timeout(std::time::Duration::from_secs(5), désactivés.next())
            .await
            .unwrap()
            .unwrap();
        let (h, _, _, _): (OwnedObjectPath, String, u64, HashMap<String, OwnedValue>) =
            m.body().deserialize().unwrap();
        assert_eq!(h, ses("a"));
        // Raccourci non lié par la session, ou d'une autre application : rien.
        assert_eq!(
            émettre(
                &conn,
                &format!(
                    "custom>>{}",
                    gs::charge(Geste::Appui, "org.exemple.Autre", "lecture")
                )
            )
            .await,
            0
        );
        assert_eq!(émettre(&conn, "custom>>autre chose").await, 0);
        // Close de la session « a » : retirée, plus de signal pour elle.
        proxy
            .connection()
            .call_method(
                Some(dest.as_str()),
                ses("a"),
                Some(crate::portal_socle::SESSION),
                "Close",
                &(),
            )
            .await
            .unwrap();
        let réf = conn
            .object_server()
            .interface::<_, Raccourcis>(OBJECT_PATH)
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while réf
                .get()
                .await
                .sessions()
                .iter()
                .any(|s| s.handle == ses("a").as_str())
            {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("session fermée");
        let ligne = format!(
            "custom>>{}",
            gs::charge(Geste::Appui, "org.exemple.Lecteur", "lecture")
        );
        assert_eq!(émettre(&conn, &ligne).await, 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}
