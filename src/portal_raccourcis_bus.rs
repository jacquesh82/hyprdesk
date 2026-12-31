//! Portail GlobalShortcuts servi par le socle `hyprdesk-portal` (FDO.34,
//! MLG-431) : sessions, liaisons, et signaux `Activated` / `Deactivated`
//! nés des lignes `custom>>hyprdesk-gs:…` de la socket2 de Hyprland. La
//! logique pure est dans [`crate::portal_raccourcis`].
//!
//! Une session vit de `CreateSession` à son `Close` ou au départ de
//! l'application du bus. `BindShortcuts` rend aussitôt les raccourcis déjà
//! choisis (fichier `global-shortcuts.json`) ; les raccourcis nouveaux
//! passent par le dialogue de liaison ([`crate::portal_raccourcis_carte`]) :
//! « Lier » et « Ne pas lier » retiennent le choix, « Annuler » répond 1 sans
//! rien retenir, l'abandon de la demande répond 2.
//!
//! Le socle pose lui-même dans Hyprland les liaisons des sessions vivantes
//! ([`reposer`], table `__hyprdesk_gs`, à part de celle du démon) : à chaque
//! liaison, à la fermeture d'une session (les siennes retirées), à la
//! (re)connexion à Hyprland, après un `configreloaded`, et à l'événement
//! `custom>>hyprdesk-gs-reposer` que le démon émet après avoir posé ses
//! raccourcis et que Réglages émet après un changement — ce dernier annonce
//! aussi `ShortcutsChanged` aux sessions dont une touche a changé. Une
//! combinaison tenue par hyprdesk ou Hyprland n'est jamais posée.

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

/// Le dossier qui accompagne la configuration de hyprdesk.
pub fn dossier_config() -> PathBuf {
    let config = crate::config::default_path();
    crate::config::dossier_annexe(config.parent().unwrap_or(std::path::Path::new(".")))
}

/// La réponse du dialogue sans le montrer (les tests) : les raccourcis de
/// hyprdesk par défaut sont seuls comptés parmi les occupés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SansDialogue {
    /// Les nouveaux rendus sans touche, rien retenu (pas de dialogue).
    Rien,
    /// « Lier » avec les touches proposées.
    Proposées,
    /// « Ne pas lier ».
    NePasLier,
    /// « Annuler ».
    Annuler,
}

/// L'implémentation du portail GlobalShortcuts servie par le socle.
pub struct Raccourcis {
    /// Le fichier des liaisons retenues.
    pub fichier: PathBuf,
    /// `None` : le dialogue de liaison, en vraie fenêtre (le socle).
    pub sans_dialogue: Option<SansDialogue>,
    /// Pose les liaisons des sessions vivantes dans Hyprland (le socle ;
    /// jamais les tests).
    pub poser: bool,
    sessions: Mutex<Vec<Session>>,
    /// Le fichier tel qu'il était à la dernière pose : ce qui a changé depuis
    /// (Réglages) est annoncé par `ShortcutsChanged`.
    dernières: Mutex<Retenues>,
    n: AtomicU64,
}

impl Default for Raccourcis {
    fn default() -> Self {
        let mut r = Raccourcis::avec(gs::chemin(&dossier_config()));
        r.sans_dialogue = None;
        r.poser = true;
        r
    }
}

/// Ce que le dialogue de liaison a décidé.
enum Issue {
    Choix(gs::Choix),
    /// Pas de dialogue ([`SansDialogue::Rien`]) : rien retenu.
    Rien,
    Annulé,
    Abandonné,
}

/// Les raccourcis du poste (bloquant, court) : ceux de hyprdesk
/// (settings.lua) et ceux de Hyprland hors hyprdesk (`hyprctl binds`).
pub fn touches_du_poste() -> (Vec<crate::keymap::Action>, Vec<crate::keymap::Foreign>) {
    let keys = crate::config::lua::load_settings_only(&crate::config::default_path())
        .map(|c| c.general.keys)
        .unwrap_or_default();
    let binds = hyprpanel_core::ipc::query_json("binds").unwrap_or(serde_json::Value::Null);
    (
        crate::keymap::actions(&keys),
        crate::keymap::foreign(&binds),
    )
}

/// Les combinaisons occupées sur le poste : raccourcis de hyprdesk, de
/// Hyprland, liaisons retenues.
fn occupés_du_poste(retenues: &Retenues) -> Vec<gs::Occupé> {
    let (hd, hl) = touches_du_poste();
    gs::occupés(&hd, &hl, retenues, None)
}

/// Une application et ses raccourcis, pour Réglages → Clavier et souris →
/// Clavier : son identité, son nom, ses lignes.
pub type AppRéglages = (String, String, Vec<gs::LigneRéglages>);

/// Les raccourcis des applications retenus, avec leurs conflits (bloquant).
pub fn lignes_réglages() -> Vec<AppRéglages> {
    let retenues = Retenues::charger(&gs::chemin(&dossier_config()));
    let (hd, hl) = touches_du_poste();
    let apps = crate::launch::installed_apps();
    gs::réglages(&retenues, &hd, &hl)
        .into_iter()
        .map(|(app, lignes)| {
            let nom = if app.starts_with("programme:") {
                gs::nom_montré(&app).to_string()
            } else {
                crate::portal_access::nom_de_l_application(&app, &apps)
            };
            (app, nom, lignes)
        })
        .collect()
}

/// Applique un réglage de Réglages → Clavier au fichier, puis demande au
/// socle de reposer les liaisons et de prévenir les applications
/// (`ShortcutsChanged`). Bloquant. Une touche déjà prise est refusée, le
/// conflit dit en clair.
pub fn appliquer_réglage(app: &str, id: &str, r: &gs::Réglage) -> Result<(), String> {
    let fichier = gs::chemin(&dossier_config());
    let mut retenues = Retenues::charger(&fichier);
    let (hd, hl) = touches_du_poste();
    match gs::régler(&mut retenues, app, id, r, &hd, &hl, maintenant_s()) {
        Err(p) => Err(gs::texte_conflit(&p)),
        Ok(false) => Ok(()),
        Ok(true) => {
            retenues.enregistrer(&fichier).map_err(|e| e.to_string())?;
            if let Err(e) = hyprpanel_core::ipc::dispatch(&gs::reposer_lua()) {
                tracing::debug!("raccourcis des applications : socle non prévenu : {e}");
            }
            Ok(())
        }
    }
}

/// Le nom à montrer d'une application : celui de son entrée `.desktop`,
/// sinon son identité.
fn nom_de(app: &str) -> String {
    if app.starts_with("programme:") {
        gs::nom_montré(app).to_string()
    } else {
        crate::portal_access::nom_de_l_application(app, &crate::launch::installed_apps())
    }
}

fn maintenant_s() -> u64 {
    maintenant_ms() / 1000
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
    /// Sur ce fichier, sans dialogue ([`SansDialogue::Rien`]) : les tests
    /// règlent `sans_dialogue`, le socle passe par [`Default`].
    pub fn avec(fichier: PathBuf) -> Self {
        Raccourcis {
            fichier,
            sans_dialogue: Some(SansDialogue::Rien),
            poser: false,
            sessions: Mutex::new(Vec::new()),
            dernières: Mutex::new(Retenues::default()),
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
            // Ses liaisons retirées de Hyprland (celles d'une autre session
            // de la même application restent).
            if self.poser {
                let conn = conn.clone();
                tokio::spawn(async move {
                    reposer(&conn, false).await;
                });
            }
        }
    }

    /// Le dialogue de liaison des raccourcis `nouveaux` de `app` : l'objet
    /// `Request` publié au `handle` (son `Close`, ou le départ de
    /// l'application, abandonne la demande), puis la fenêtre.
    async fn dialogue(
        &self,
        conn: &Connection,
        server: &ObjectServer,
        handle: &ObjectPath<'_>,
        app: &str,
        nouveaux: &[gs::Demandé],
        parent_window: &str,
    ) -> Issue {
        let retenues = Retenues::charger(&self.fichier);
        let occupés = match self.sans_dialogue {
            None => {
                let r = retenues.clone();
                tokio::task::spawn_blocking(move || occupés_du_poste(&r))
                    .await
                    .unwrap_or_default()
            }
            Some(_) => gs::occupés(
                &crate::keymap::actions(&crate::config::Keys::default()),
                &[],
                &retenues,
                None,
            ),
        };
        let lignes = gs::lignes_proposées(nouveaux, &occupés);
        match self.sans_dialogue {
            Some(SansDialogue::Rien) => return Issue::Rien,
            Some(SansDialogue::Proposées) => return Issue::Choix(gs::Choix::Lier(lignes)),
            Some(SansDialogue::NePasLier) => return Issue::Choix(gs::Choix::NePasLier),
            Some(SansDialogue::Annuler) => return Issue::Annulé,
            None => {}
        }
        let fermer = match crate::portal_socle::publier_request(server, handle).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail raccourcis : objet Request {handle} : {e}");
                return Issue::Abandonné;
            }
        };
        let fini =
            crate::portal_socle::fermeture(crate::portal_socle::abandon(conn, handle, fermer));
        let id_fenêtre = if app.starts_with("programme:") {
            ""
        } else {
            app
        };
        let qui =
            crate::portal_socle::demandeur(conn, handle.as_str(), id_fenêtre, parent_window).await;
        let entrée = crate::portal_raccourcis_carte::Entrée {
            app: app.to_string(),
            nom: nom_de(app),
            lignes,
            occupés,
            qui,
        };
        let r = crate::portal_raccourcis_carte::lier(entrée, fini).await;
        crate::portal_socle::retirer_request(server, handle).await;
        match r {
            Some(Some(c)) => Issue::Choix(c),
            Some(None) => Issue::Annulé,
            None => Issue::Abandonné,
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

/// Repose dans Hyprland les liaisons des sessions vivantes (si le socle les
/// pose) et, avec `prévenir`, annonce `ShortcutsChanged` aux sessions dont
/// une touche a changé dans le fichier depuis la dernière pose (Réglages →
/// Clavier). Rend le nombre de liaisons posées.
pub async fn reposer(conn: &Connection, prévenir: bool) -> usize {
    let Ok(réf) = conn
        .object_server()
        .interface::<_, Raccourcis>(OBJECT_PATH)
        .await
    else {
        return 0;
    };
    let (après, poser, sessions, avant) = {
        let r = réf.get().await;
        let après = Retenues::charger(&r.fichier);
        let avant = std::mem::replace(
            &mut *r.dernières.lock().unwrap_or_else(|e| e.into_inner()),
            après.clone(),
        );
        (après, r.poser, r.sessions(), avant)
    };
    if prévenir {
        for (s, liste) in gs::changées(&avant, &après, &sessions) {
            let Ok(chemin) = ObjectPath::try_from(s.handle.as_str()) else {
                continue;
            };
            tracing::info!("portail raccourcis : touches changées pour {}", s.handle);
            if let Err(e) =
                Raccourcis::shortcuts_changed(réf.signal_emitter(), chemin, gs::liste_spec(&liste))
                    .await
            {
                tracing::warn!("portail raccourcis : ShortcutsChanged à {} : {e}", s.handle);
            }
        }
    }
    if !poser {
        return 0;
    }
    tokio::task::spawn_blocking(move || {
        let (hd, hl) = touches_du_poste();
        let p = gs::pose(&après, &sessions, &hd, &hl);
        for (l, pris) in &p.écartées {
            tracing::warn!(
                "portail raccourcis : {} de {} non posé ({}) : {}",
                l.id,
                l.app,
                l.combo,
                gs::texte_conflit(pris)
            );
        }
        match hyprpanel_core::ipc::eval(&gs::lua_pose(&p.posées)) {
            Ok(_) => p.posées.len(),
            Err(e) => {
                tracing::warn!("portail raccourcis : pose dans Hyprland : {e}");
                0
            }
        }
    })
    .await
    .unwrap_or(0)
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
                    // Hyprland (re)lancé : les liaisons des sessions vivantes
                    // reposées.
                    reposer(&conn, false).await;
                    let mut lignes = BufReader::new(flux).lines();
                    while let Ok(Some(l)) = lignes.next_line().await {
                        if gs::demande_de_reposer(&l) {
                            reposer(&conn, true).await;
                        } else if l.starts_with("custom>>") {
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
    #[allow(clippy::too_many_arguments)]
    async fn bind_shortcuts(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        shortcuts: ListeSpec,
        parent_window: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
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
        if !fusion.nouveaux.is_empty() {
            let issue = self
                .dialogue(
                    conn,
                    server,
                    &handle.as_ref(),
                    &session.app,
                    &fusion.nouveaux,
                    &parent_window,
                )
                .await;
            match issue {
                Issue::Choix(choix) => {
                    // Relu : une autre session a pu retenir pendant le dialogue.
                    retenues = Retenues::charger(&self.fichier);
                    for l in gs::à_retenir(&session.app, &fusion.nouveaux, &choix, maintenant_s())
                    {
                        retenues.retenir(l);
                    }
                    if let Err(e) = retenues.enregistrer(&self.fichier) {
                        tracing::warn!("portail raccourcis : {} : {e}", self.fichier.display());
                    }
                    tracing::info!(
                        "portail raccourcis : {} : {}",
                        session.app,
                        match choix {
                            gs::Choix::Lier(_) => "liés",
                            gs::Choix::NePasLier => "retenus sans touche",
                        }
                    );
                }
                Issue::Rien => {}
                Issue::Annulé => {
                    tracing::info!("portail raccourcis : liaison annulée par l'utilisateur");
                    return (gs::ANNULÉ, HashMap::new());
                }
                Issue::Abandonné => {
                    tracing::info!("portail raccourcis : liaison abandonnée");
                    return (gs::AUTRE, HashMap::new());
                }
            }
        }
        let ids: Vec<String> = demandés.iter().map(|d| d.id.clone()).collect();
        self.lier_dans_la_session(session_handle.as_str(), ids.clone());
        // Les liaisons de la session posées dans Hyprland.
        if self.poser {
            let conn = conn.clone();
            tokio::spawn(async move {
                reposer(&conn, false).await;
            });
        }
        let mut rendues = Raccourcis::liaisons_de(&retenues, &session.app, &ids);
        // Les nouveaux non retenus (sans dialogue) : rendus avec leur
        // description, sans touche.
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

    /// L'application demande à régler ses raccourcis (version 2) : Réglages
    /// → Clavier et souris → Clavier s'ouvre, sur la section « Raccourcis des
    /// applications » (le socle des tests n'ouvre rien).
    async fn configure_shortcuts(
        &self,
        session_handle: OwnedObjectPath,
        parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) {
        tracing::info!(
            "portail raccourcis : réglage demandé par {session_handle} ({parent_window})"
        );
        if self.sans_dialogue.is_none() {
            let r = std::process::Command::new(crate::portal_socle::binaire_hyprdesk())
                .args(["settings", "input"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            match r {
                // Attendu hors du fil du bus : pas de zombie.
                Ok(mut enfant) => {
                    std::thread::spawn(move || enfant.wait());
                }
                Err(e) => tracing::warn!("portail raccourcis : Réglages non ouverts : {e}"),
            }
        }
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

    /// Étape 3 : ce que le dialogue de liaison décide, sur le bus (réponse
    /// rendue sans fenêtre) — « Lier » avec les touches proposées (retenues,
    /// sans deux fois la même), « Annuler » (réponse 1, rien retenu ni lié),
    /// « Ne pas lier » (retenus sans touche, plus jamais redemandés).
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn dialogue_de_liaison_sur_le_bus() {
        let base =
            std::env::temp_dir().join(format!("hyprdesk-gs-dialogue-{}", std::process::id()));
        let fichier = gs::chemin(&base);
        let _ = std::fs::remove_dir_all(&base);
        let conn = zbus::Connection::session().await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let moi = dest.trim_start_matches(':').replace('.', "_");
        let req = |n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{moi}/{n}"))
                .unwrap()
        };
        let ses = |n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/session/{moi}/{n}"))
                .unwrap()
        };
        // Le portail servi dans un mode de dialogue, une session ouverte.
        let servir = |mode: SansDialogue, s: &'static str| {
            let (conn, fichier, dest) = (conn.clone(), fichier.clone(), dest.clone());
            let (rq, ss) = (req(&format!("cs_{s}")), ses(s));
            async move {
                let srv = conn.object_server();
                let _ = srv.remove::<Raccourcis, _>(OBJECT_PATH).await;
                let mut r = Raccourcis::avec(fichier);
                r.sans_dialogue = Some(mode);
                srv.at(OBJECT_PATH, r).await.unwrap();
                let proxy = zbus::Proxy::new(&conn, dest, OBJECT_PATH, gs::GLOBAL_SHORTCUTS)
                    .await
                    .unwrap();
                let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
                    .call(
                        "CreateSession",
                        &(
                            rq,
                            ss,
                            "org.exemple.Lecteur",
                            HashMap::<String, OwnedValue>::new(),
                        ),
                    )
                    .await
                    .unwrap();
                assert_eq!(code, gs::OK);
                proxy
            }
        };
        let lier = |proxy: zbus::Proxy<'static>, s: &'static str, n: &'static str, l: ListeSpec| {
            let (rq, ss) = (req(n), ses(s));
            async move {
                let (code, rés): (u32, HashMap<String, OwnedValue>) = proxy
                    .call(
                        "BindShortcuts",
                        &(rq, ss, l, "", HashMap::<String, OwnedValue>::new()),
                    )
                    .await
                    .unwrap();
                let liste: ListeSpec = rés
                    .get("shortcuts")
                    .map(|v| v.try_clone().unwrap().try_into().unwrap())
                    .unwrap_or_default();
                let touches: Vec<String> = liste
                    .iter()
                    .map(|(_, o)| {
                        o["trigger_description"]
                            .try_clone()
                            .unwrap()
                            .try_into()
                            .unwrap()
                    })
                    .collect();
                (code, touches)
            }
        };
        let demandés: ListeSpec = vec![
            (
                "lecture".into(),
                opts(&[
                    ("description", "Lecture"),
                    ("preferred_trigger", "LOGO+F10"),
                ]),
            ),
            (
                "suivant".into(),
                opts(&[
                    ("description", "Suivant"),
                    ("preferred_trigger", "LOGO+F10"),
                ]),
            ),
            ("micro".into(), opts(&[("description", "Micro")])),
        ];
        // « Lier » : les touches proposées, retenues.
        let p = servir(SansDialogue::Proposées, "a").await;
        let (code, t) = lier(p.clone(), "a", "b1", demandés.clone()).await;
        assert_eq!(code, gs::OK);
        assert!(t[0].contains("F10") && !t[0].contains("Ctrl"), "{t:?}");
        assert!(t[1].contains("F10") && t[1] != t[0], "{t:?}");
        assert_eq!(t[2], "");
        let r = Retenues::charger(&fichier);
        assert_eq!(
            r.trouve("org.exemple.Lecteur", "lecture").unwrap().combo,
            "SUPER + F10"
        );
        assert!(
            r.trouve("org.exemple.Lecteur", "micro")
                .is_some_and(|l| !l.liée())
        );
        // « Annuler » : une demande nouvelle répond 1, rien retenu ni lié ;
        // les connus ne repassent pas par le dialogue.
        let p = servir(SansDialogue::Annuler, "c").await;
        let nouveau: ListeSpec = vec![("muet".into(), opts(&[("description", "Muet")]))];
        let (code, _) = lier(p.clone(), "c", "b2", nouveau.clone()).await;
        assert_eq!(code, gs::ANNULÉ);
        assert!(
            Retenues::charger(&fichier)
                .trouve("org.exemple.Lecteur", "muet")
                .is_none()
        );
        let (code, rés): (u32, HashMap<String, OwnedValue>) = p
            .call("ListShortcuts", &(req("l1"), ses("c")))
            .await
            .unwrap();
        assert_eq!(code, gs::OK);
        let liste: ListeSpec = rés["shortcuts"].try_clone().unwrap().try_into().unwrap();
        assert!(liste.is_empty());
        let (code, t) = lier(p.clone(), "c", "b3", demandés.clone()).await;
        assert_eq!(code, gs::OK);
        assert_eq!(t[0], gs::description_de_touche("SUPER + F10"));
        // « Ne pas lier » : retenu sans touche, et plus jamais redemandé.
        let p = servir(SansDialogue::NePasLier, "d").await;
        let (code, t) = lier(p.clone(), "d", "b4", nouveau.clone()).await;
        assert_eq!((code, t), (gs::OK, vec![String::new()]));
        assert!(
            Retenues::charger(&fichier)
                .trouve("org.exemple.Lecteur", "muet")
                .is_some_and(|l| !l.liée())
        );
        let p = servir(SansDialogue::Annuler, "e").await;
        let (code, _) = lier(p.clone(), "e", "b5", nouveau).await;
        assert_eq!(code, gs::OK);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Étape 4 : une touche changée dans le fichier (Réglages → Clavier)
    /// annoncée par `ShortcutsChanged` à la seule session concernée, avec sa
    /// nouvelle liste ; rien sans changement ; le portail des tests ne pose
    /// rien dans Hyprland.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn touches_changees_sur_le_bus() {
        use iced::futures::StreamExt;
        let base =
            std::env::temp_dir().join(format!("hyprdesk-gs-changees-{}", std::process::id()));
        let fichier = gs::chemin(&base);
        let _ = std::fs::remove_dir_all(&base);
        let mut r = Retenues::default();
        for (app, id, c) in [
            ("org.exemple.Lecteur", "lecture", "SUPER + F9"),
            ("org.exemple.Autre", "x", "SUPER + F7"),
        ] {
            r.retenir(Liaison {
                app: app.into(),
                id: id.into(),
                description: id.into(),
                combo: c.into(),
                quand: 1,
            });
        }
        r.enregistrer(&fichier).unwrap();
        let conn = zbus::Connection::session().await.unwrap();
        conn.object_server()
            .at(OBJECT_PATH, Raccourcis::avec(fichier.clone()))
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let moi = dest.trim_start_matches(':').replace('.', "_");
        let chemin = |k: &str, n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/{k}/{moi}/{n}"))
                .unwrap()
        };
        let proxy = zbus::Proxy::new(&conn, dest.clone(), OBJECT_PATH, gs::GLOBAL_SHORTCUTS)
            .await
            .unwrap();
        for (s, app, id) in [
            ("a", "org.exemple.Lecteur", "lecture"),
            ("b", "org.exemple.Autre", "x"),
        ] {
            let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
                .call(
                    "CreateSession",
                    &(
                        chemin("request", &format!("c{s}")),
                        chemin("session", s),
                        app,
                        HashMap::<String, OwnedValue>::new(),
                    ),
                )
                .await
                .unwrap();
            assert_eq!(code, gs::OK);
            let l: ListeSpec = vec![(id.into(), opts(&[]))];
            let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
                .call(
                    "BindShortcuts",
                    &(
                        chemin("request", &format!("b{s}")),
                        chemin("session", s),
                        l,
                        "",
                        HashMap::<String, OwnedValue>::new(),
                    ),
                )
                .await
                .unwrap();
            assert_eq!(code, gs::OK);
        }
        let mut changés = proxy.receive_signal("ShortcutsChanged").await.unwrap();
        // Premier relevé : rien annoncé, rien posé (pas de pose en test).
        assert_eq!(reposer(&conn, false).await, 0);
        assert_eq!(reposer(&conn, true).await, 0);
        // Réglages change la touche de « lecture ».
        let mut r = Retenues::charger(&fichier);
        assert!(r.changer("org.exemple.Lecteur", "lecture", "SUPER + F8", 2));
        r.enregistrer(&fichier).unwrap();
        reposer(&conn, true).await;
        let m = tokio::time::timeout(std::time::Duration::from_secs(5), changés.next())
            .await
            .unwrap()
            .unwrap();
        let (h, liste): (OwnedObjectPath, ListeSpec) = m.body().deserialize().unwrap();
        assert_eq!(h, chemin("session", "a"));
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].0, "lecture");
        let t: String = liste[0].1["trigger_description"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(t, gs::description_de_touche("SUPER + F8"));
        // Rien d'autre : ni la session « b », ni un second signal.
        reposer(&conn, true).await;
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(300), changés.next())
                .await
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
