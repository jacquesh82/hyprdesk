//! Portail RemoteDesktop servi par le socle `hyprdesk-portal` (FDO.32,
//! MLG-429) : `CreateSession`, `SelectDevices`, `Start` (la carte de
//! [`crate::portal_bureau_distant_carte`]), les `Notify*`, et les propriétés
//! `AvailableDeviceTypes` (clavier et pointeur : pas de tactile sous
//! Hyprland) et `version` (1 : pas encore d'EIS). La logique pure est dans
//! [`crate::portal_bureau_distant`].
//!
//! L'écran d'une session passe par le relais ScreenCast
//! ([`crate::portal_screencast_bus`]) : `CreateSession` crée chez xdph une
//! session miroir au même chemin ; le frontend envoie
//! `ScreenCast.SelectSources` au relais, qui la reconnaît au [`Registre`]
//! partagé et la passe à xdph (le sélecteur de hyprdesk s'ouvre) ; `Start`
//! démarre l'écran chez xdph, puis montre la carte, qui nomme l'écran
//! choisi. Un refus, un abandon ou une fermeture ferment tout : la session
//! du socle (signal `Closed`) et sa session miroir chez xdph (le flux
//! s'arrête).
//!
//! Les gestes accordés passent au puits d'injection
//! ([`crate::portal_injection`] : clavier et pointeur virtuels de Hyprland),
//! avec l'ouverture et la fin de chaque session démarrée ; un geste hors
//! accord est refusé par une erreur, comme le frontend le fait déjà de son
//! côté.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iced::futures::FutureExt;
use zbus::object_server::ObjectServer;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use crate::portal_bureau_distant::{self as bd, Flux, Geste, Refus, Reprise, Session};
use crate::portal_injection::Évènement;
use crate::portal_screencast_bus::{self as relais, Réponse, XDPH};
use crate::portal_socle::{
    SESSION, abandon, demandeur, fermer_session, fermeture, publier_request, publier_session,
    retirer_request,
};

/// La réponse de la carte sans la montrer (les tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SansCarte {
    /// « Autoriser » : ces types, avec « Se souvenir de ce choix » ou non.
    Autoriser(u32, bool),
    /// « Refuser ».
    Refuser,
    /// Attend l'abandon de la demande (`Request.Close`, départ, fermeture).
    Attendre,
}

/// Ce que l'utilisateur a choisi sur la carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choix {
    /// Les types accordés (cases cochées).
    pub types: u32,
    /// « Se souvenir de ce choix ».
    pub retenir: bool,
}

/// Une session RemoteDesktop tenue par le socle.
#[derive(Debug, Clone)]
pub struct Tenue {
    pub session: Session,
    /// La reprise lue à `SelectDevices` (`restore_data` de hyprdesk).
    pub reprise: Option<Reprise>,
    /// Les flux de l'écran rendus par xdph à `Start`.
    pub flux: Vec<Flux>,
    /// Une session miroir existe chez xdph, au même chemin.
    pub miroir: bool,
    /// Le serveur EIS de la session (`ConnectToEIS`), arrêté à la fin.
    pub eis: Option<crate::portal_eis::Lien>,
    /// Le nom de l'application, pour l'indicateur (posé au démarrage).
    pub nom: String,
    /// Réveille une carte ouverte quand la session se ferme.
    fermée: Arc<tokio::sync::Notify>,
}

/// Les sessions RemoteDesktop du socle, par chemin ; partagées avec le
/// relais ScreenCast (et, à l'étape 6, l'indicateur de la Barre). Le puits
/// reçoit l'ouverture, les gestes et la fin des sessions démarrées.
#[derive(Debug, Clone, Default)]
pub struct Registre {
    sessions: Arc<Mutex<HashMap<String, Tenue>>>,
    puits: Option<tokio::sync::mpsc::UnboundedSender<Évènement>>,
    /// Réveillé quand une session démarre ou se ferme (l'indicateur).
    changé: Arc<tokio::sync::Notify>,
}

impl Registre {
    /// Un registre dont les sessions démarrées vont à ce puits.
    pub fn avec_puits(puits: tokio::sync::mpsc::UnboundedSender<Évènement>) -> Self {
        Registre {
            puits: Some(puits),
            ..Default::default()
        }
    }

    fn avec<R>(&self, f: impl FnOnce(&mut HashMap<String, Tenue>) -> R) -> R {
        f(&mut self.sessions.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn envoyer(&self, é: Évènement) {
        match &self.puits {
            Some(p) => {
                let _ = p.send(é);
            }
            None => tracing::debug!("portail bureau distant : sans puits : {é:?}"),
        }
    }

    /// Le chemin est-il celui d'une session RemoteDesktop ?
    pub fn contient(&self, chemin: &str) -> bool {
        self.avec(|m| m.contains_key(chemin))
    }

    /// Une session a démarré ou s'est fermée : l'indicateur se met à jour.
    pub fn signaler(&self) {
        self.changé.notify_one();
    }

    /// Attend le prochain changement ([`Registre::signaler`]).
    pub async fn changement(&self) {
        self.changé.notified().await;
    }

    /// Les sessions démarrées : chemin et nom de l'application (son
    /// identifiant s'il n'a pas été posé), triées par chemin.
    pub fn en_cours(&self) -> Vec<(String, String)> {
        self.sessions()
            .into_iter()
            .filter(|(_, t)| t.session.étape == bd::Étape::Démarrée)
            .map(|(c, t)| {
                let nom = if t.nom.is_empty() {
                    t.session.app_id
                } else {
                    t.nom
                };
                (c, nom)
            })
            .collect()
    }

    /// Un geste reçu par le serveur EIS de la session : passé au puits s'il
    /// est permis (EIS pris, type accordé, position dans un flux).
    pub fn geste_eis(&self, chemin: &str, g: Geste) {
        let permis = self.avec(|m| {
            m.get(chemin).is_some_and(|t| {
                t.session.permet_par_eis(&g).is_ok()
                    && match &g {
                        Geste::Absolu { flux, x, y } => {
                            bd::placer(&t.flux, *flux, *x, *y).is_some()
                        }
                        _ => true,
                    }
            })
        });
        if permis {
            self.envoyer(Évènement::Geste {
                session: chemin.to_string(),
                geste: g,
            });
        } else {
            tracing::debug!("portail EIS : {chemin} : geste refusé : {g:?}");
        }
    }

    /// Une copie de la session.
    pub fn tenue(&self, chemin: &str) -> Option<Tenue> {
        self.avec(|m| m.get(chemin).cloned())
    }

    /// Les sessions vivantes (copie), triées par chemin.
    pub fn sessions(&self) -> Vec<(String, Tenue)> {
        let mut v: Vec<(String, Tenue)> =
            self.avec(|m| m.iter().map(|(k, t)| (k.clone(), t.clone())).collect());
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// Pour le relais, avant de passer `SelectSources` à xdph : `None` si la
    /// session n'est pas une session RemoteDesktop ; sinon les options à
    /// relayer, ou le refus (déjà choisies, ou après Start).
    pub fn avant_sources(
        &self,
        chemin: &str,
        options: &HashMap<String, OwnedValue>,
    ) -> Option<Result<HashMap<String, OwnedValue>, Refus>> {
        self.avec(|m| {
            let t = m.get(chemin)?;
            Some(if t.session.sources_possibles() {
                Ok(bd::options_sources(
                    options,
                    t.session.persistance,
                    t.reprise.as_ref().and_then(|r| r.écran.as_ref()),
                ))
            } else {
                Err(Refus::État)
            })
        })
    }

    /// Pour le relais : xdph a rendu le choix de l'écran.
    pub fn sources_choisies(&self, chemin: &str) {
        self.avec(|m| {
            if let Some(t) = m.get_mut(chemin) {
                let _ = t.session.choisir_sources();
            }
        });
    }
}

/// Ferme une session RemoteDesktop : retirée du registre, sa session miroir
/// fermée chez xdph (le flux s'arrête), une carte ouverte réveillée, puis le
/// signal `Closed` et l'objet retiré au socle. Sans effet la seconde fois.
pub async fn fermer(conn: &zbus::Connection, registre: &Registre, xdph: &str, chemin: &str) {
    let Some(mut t) = registre.avec(|m| m.remove(chemin)) else {
        return;
    };
    let démarrée = t.session.étape == bd::Étape::Démarrée;
    t.session.fermer();
    t.fermée.notify_one();
    if let Some(l) = &t.eis {
        l.arrêter();
    }
    if démarrée {
        registre.envoyer(Évènement::Fermée {
            session: chemin.to_string(),
        });
        registre.signaler();
    }
    if let Ok(p) = ObjectPath::try_from(chemin) {
        if t.miroir {
            relais::fermer_chez(conn, xdph, &p).await;
        }
        let _ = fermer_session(conn, &p).await;
    }
    tracing::info!(
        "portail bureau distant : session {chemin} fermée ({})",
        bd::résumé(&t.session)
    );
}

/// L'implémentation de RemoteDesktop servie par le socle.
pub struct BureauDistant {
    /// `None` : la carte, en vraie fenêtre (le socle).
    pub sans_carte: Option<SansCarte>,
    /// Le backend de l'écran : xdph, ou un faux xdph (les tests, par son nom
    /// unique : jamais un nom activable sur un bus d'essai).
    pub xdph: String,
    pub registre: Registre,
    n: AtomicU64,
}

impl Default for BureauDistant {
    fn default() -> Self {
        BureauDistant {
            sans_carte: None,
            xdph: XDPH.to_string(),
            registre: Registre::default(),
            n: AtomicU64::new(0),
        }
    }
}

impl BureauDistant {
    /// Le service sur ce registre (partagé avec le relais ScreenCast).
    pub fn avec(registre: Registre) -> Self {
        BureauDistant {
            registre,
            ..Default::default()
        }
    }

    /// Une instance d'essai : sans carte, vers ce faux xdph, ce registre
    /// (et son puits).
    pub fn essai(s: SansCarte, xdph: &str, registre: Registre) -> Self {
        BureauDistant {
            sans_carte: Some(s),
            xdph: xdph.to_string(),
            registre,
            n: AtomicU64::new(0),
        }
    }

    /// Un geste reçu : lu, permis selon l'accord, passé au puits.
    fn geste(&self, chemin: &ObjectPath<'_>, g: Option<Geste>) -> zbus::fdo::Result<()> {
        let g = g.ok_or_else(|| zbus::fdo::Error::InvalidArgs("geste illisible".into()))?;
        let permis = self.registre.avec(|m| {
            m.get(chemin.as_str()).map(|t| {
                t.session.permet(&g).and_then(|()| match &g {
                    Geste::Absolu { flux, x, y }
                        if bd::placer(&t.flux, *flux, *x, *y).is_none() =>
                    {
                        Err(Refus::NonAccordé)
                    }
                    _ => Ok(()),
                })
            })
        });
        match permis {
            None => Err(zbus::fdo::Error::Failed(format!(
                "session inconnue : {chemin}"
            ))),
            Some(Err(Refus::État)) => Err(zbus::fdo::Error::Failed(
                "session non démarrée, ou EIS en cours".into(),
            )),
            Some(Err(Refus::NonAccordé)) => Err(zbus::fdo::Error::AccessDenied(
                "périphérique non accordé, ou flux sans écran".into(),
            )),
            Some(Ok(())) => {
                self.registre.envoyer(Évènement::Geste {
                    session: chemin.to_string(),
                    geste: g,
                });
                Ok(())
            }
        }
    }

    /// Tient la session : son `Close` (le frontend), le départ de
    /// l'application ou un `Closed` de la session miroir chez xdph la
    /// ferment ([`fermer`]).
    async fn tenir(
        &self,
        conn: &zbus::Connection,
        chemin: &OwnedObjectPath,
        close: tokio::sync::oneshot::Receiver<()>,
        miroir: bool,
    ) {
        use iced::futures::StreamExt;
        let fermé_chez_xdph = if miroir {
            let règle = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender(self.xdph.clone())
                .and_then(|r| r.path(chemin.clone()))
                .and_then(|r| r.interface(SESSION))
                .and_then(|r| r.member("Closed"))
                .map(|r| r.build());
            match règle {
                Ok(r) => zbus::MessageStream::for_match_rule(r, conn, Some(4))
                    .await
                    .ok(),
                Err(_) => None,
            }
        } else {
            None
        };
        let expéditeur = crate::portal_raccourcis::expéditeur_de_session(chemin.as_str());
        let conn = conn.clone();
        let registre = self.registre.clone();
        let xdph = self.xdph.clone();
        let chemin = chemin.to_string();
        tokio::spawn(async move {
            let parti = async {
                match &expéditeur {
                    Some(e) => crate::portal_socle::depart(&conn, e).await,
                    None => std::future::pending().await,
                }
            };
            let signal = async {
                match fermé_chez_xdph {
                    Some(mut s) => {
                        s.next().await;
                    }
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = close => {}
                () = parti => {
                    tracing::info!("portail bureau distant : l'application de {chemin} est partie");
                }
                () = signal => {
                    tracing::info!("portail bureau distant : {chemin} fermée par xdph");
                }
            }
            fermer(&conn, &registre, &xdph, &chemin).await;
        });
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.RemoteDesktop")]
impl BureauDistant {
    /// Clavier et pointeur : ce que hyprdesk sait injecter sous Hyprland.
    #[zbus(property, name = "AvailableDeviceTypes")]
    fn available_device_types(&self) -> u32 {
        bd::DISPONIBLES
    }

    /// La version de l'interface ([`crate::portal_socle::VERSIONS`]) : 2
    /// avec libeis (`ConnectToEIS`), 1 sans.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        crate::portal_socle::version_de(bd::REMOTE_DESKTOP)
    }

    /// Crée la session : publiée au socle, sa session miroir chez xdph (au
    /// même chemin) pour l'écran. xdph injoignable : la session vit sans
    /// écran (son `SelectSources` échouera chez xdph).
    async fn create_session(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Réponse {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        if self.registre.contient(session_handle.as_str()) {
            return (bd::AUTRE, HashMap::new());
        }
        let (code, _) = relais::relayer(
            conn,
            &self.xdph,
            &handle.as_ref(),
            "CreateSession",
            &(
                &handle,
                &session_handle,
                &app_id,
                HashMap::<String, OwnedValue>::new(),
            ),
            Box::pin(std::future::pending()),
        )
        .await;
        let miroir = code == 0;
        let close = match publier_session(server, &session_handle.as_ref()).await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("portail bureau distant : session {session_handle} : {e}");
                if miroir {
                    relais::fermer_chez(conn, &self.xdph, &session_handle.as_ref()).await;
                }
                return (bd::AUTRE, HashMap::new());
            }
        };
        self.registre.avec(|m| {
            m.insert(
                session_handle.to_string(),
                Tenue {
                    session: Session::nouvelle(&app_id),
                    reprise: None,
                    flux: Vec::new(),
                    miroir,
                    eis: None,
                    nom: String::new(),
                    fermée: Default::default(),
                },
            )
        });
        self.tenir(conn, &session_handle, close, miroir).await;
        tracing::info!(
            "portail bureau distant : session {n} de {app_id} ({session_handle}){}",
            if miroir {
                ""
            } else {
                ", sans écran (xdph injoignable)"
            }
        );
        (bd::ACCORDÉ, HashMap::new())
    }

    /// Les périphériques voulus (`types`, `persist_mode`, `restore_data`) :
    /// une seule fois, avant Start.
    async fn select_devices(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: HashMap<String, OwnedValue>,
    ) -> Réponse {
        let r = self
            .registre
            .avec(|m| match m.get_mut(session_handle.as_str()) {
                None => Err(Refus::État),
                Some(t) => {
                    let r = t.session.choisir_périphériques(&options);
                    if r.is_ok() {
                        t.reprise = bd::lire_reprise(&options);
                    }
                    r
                }
            });
        match r {
            Ok(types) => {
                tracing::info!(
                    "portail bureau distant : {session_handle} : périphériques {types:#x}"
                );
                (bd::ACCORDÉ, HashMap::new())
            }
            Err(_) => (bd::AUTRE, HashMap::new()),
        }
    }

    /// Le démarrage : l'écran chez xdph s'il a été choisi, puis la carte (ou
    /// un accord retenu) ; réponse 0 avec `devices`, `streams`,
    /// `restore_data` ; 1 refusé ; 2 abandonné. Hors réponse 0, la session
    /// est fermée.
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
        let chemin = session_handle.as_str();
        let Some(t) = self.registre.tenue(chemin) else {
            return (bd::AUTRE, HashMap::new());
        };
        if !t.session.peut_démarrer() {
            return (bd::AUTRE, HashMap::new());
        }
        let close = match publier_request(server, &handle.as_ref()).await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("portail bureau distant : objet Request {handle} : {e}");
                return (bd::AUTRE, HashMap::new());
            }
        };
        // Fin de la demande : `Request.Close`, départ de l'application, ou
        // la session fermée pendant ce temps.
        let fin = {
            let demande = fermeture(abandon(conn, &handle.as_ref(), close));
            let fermée = t.fermée.clone();
            async move {
                tokio::select! {
                    () = demande => {}
                    () = fermée.notified() => {}
                }
            }
            .boxed()
            .shared()
        };
        let réponse = self
            .démarrer(
                conn,
                &handle,
                &session_handle,
                &app_id,
                &parent_window,
                &options,
                &t,
                fin,
            )
            .await;
        retirer_request(server, &handle.as_ref()).await;
        if réponse.0 != bd::ACCORDÉ {
            fermer(conn, &self.registre, &self.xdph, chemin).await;
        }
        réponse
    }

    async fn notify_pointer_motion(
        &self,
        session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        dx: f64,
        dy: f64,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::mouvement(dx, dy))
    }

    async fn notify_pointer_motion_absolute(
        &self,
        session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        stream: u32,
        x: f64,
        y: f64,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::absolu(stream, x, y))
    }

    async fn notify_pointer_button(
        &self,
        session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        button: i32,
        state: u32,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::bouton(button, state))
    }

    async fn notify_pointer_axis(
        &self,
        session_handle: OwnedObjectPath,
        options: HashMap<String, OwnedValue>,
        dx: f64,
        dy: f64,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::défilement(&options, dx, dy))
    }

    async fn notify_pointer_axis_discrete(
        &self,
        session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        axis: u32,
        steps: i32,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::cran(axis, steps))
    }

    async fn notify_keyboard_keycode(
        &self,
        session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        keycode: i32,
        state: u32,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::touche(keycode, state))
    }

    async fn notify_keyboard_keysym(
        &self,
        session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        keysym: i32,
        state: u32,
    ) -> zbus::fdo::Result<()> {
        self.geste(&session_handle.as_ref(), bd::symbole(keysym, state))
    }

    /// Le serveur EIS de la session démarrée (version 2) : un descripteur
    /// pour l'application, une seule fois ; ensuite les Notify* sont
    /// refusés. Seuls les types accordés passent.
    #[zbus(name = "ConnectToEIS")]
    async fn connect_to_eis(
        &self,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<zbus::zvariant::OwnedFd> {
        let chemin = session_handle.to_string();
        let pris = self.registre.avec(|m| {
            m.get_mut(&chemin).ok_or(Refus::État).and_then(|t| {
                t.session
                    .prendre_eis()
                    .map(|()| (t.session.accordés, t.flux.clone()))
            })
        });
        let (types, flux) = pris.map_err(|_| {
            zbus::fdo::Error::Failed("session non démarrée, ou EIS déjà pris".into())
        })?;
        let registre = self.registre.clone();
        let c = chemin.clone();
        match crate::portal_eis::ouvrir(&chemin, types, &flux, move |g| registre.geste_eis(&c, g)) {
            Ok((fd, lien)) => {
                let fermée = self.registre.avec(|m| match m.get_mut(&chemin) {
                    Some(t) => {
                        t.eis = Some(lien.clone());
                        false
                    }
                    None => true,
                });
                if fermée {
                    lien.arrêter();
                    return Err(zbus::fdo::Error::Failed("session fermée".into()));
                }
                tracing::info!(
                    "portail bureau distant : {chemin} : EIS pour {app_id} ({types:#x}, {} flux)",
                    flux.len()
                );
                Ok(fd.into())
            }
            Err(e) => {
                tracing::warn!("portail bureau distant : {chemin} : EIS impossible : {e}");
                self.registre.avec(|m| {
                    if let Some(t) = m.get_mut(&chemin) {
                        t.session.eis = false;
                    }
                });
                Err(zbus::fdo::Error::NotSupported(format!("EIS : {e}")))
            }
        }
    }

    /// Le tactile n'est jamais accordé (aucun protocole d'écran tactile
    /// virtuel chez Hyprland) : refusé.
    async fn notify_touch_down(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        _stream: u32,
        _slot: u32,
        _x: f64,
        _y: f64,
    ) -> zbus::fdo::Result<()> {
        Err(tactile_absent())
    }

    async fn notify_touch_motion(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        _stream: u32,
        _slot: u32,
        _x: f64,
        _y: f64,
    ) -> zbus::fdo::Result<()> {
        Err(tactile_absent())
    }

    async fn notify_touch_up(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        _slot: u32,
    ) -> zbus::fdo::Result<()> {
        Err(tactile_absent())
    }
}

fn tactile_absent() -> zbus::fdo::Error {
    zbus::fdo::Error::NotSupported("écran tactile non proposé sous Hyprland".into())
}

/// La fin d'une demande, partageable entre le relais et la carte.
type Fin = iced::futures::future::Shared<iced::futures::future::BoxFuture<'static, ()>>;

impl BureauDistant {
    /// Le cœur de `Start` (la demande publiée et retirée autour) : l'écran
    /// chez xdph, puis l'accord.
    #[allow(clippy::too_many_arguments)]
    async fn démarrer(
        &self,
        conn: &zbus::Connection,
        handle: &OwnedObjectPath,
        session_handle: &OwnedObjectPath,
        app_id: &str,
        parent_window: &str,
        options: &HashMap<String, OwnedValue>,
        t: &Tenue,
        fin: Fin,
    ) -> Réponse {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let chemin = session_handle.as_str();
        // L'écran choisi au sélecteur : démarré chez xdph d'abord, pour que
        // la carte le nomme.
        let mut streams: Option<OwnedValue> = None;
        let mut reprise_écran: Option<OwnedValue> = None;
        if t.session.sources {
            let (code, r) = relais::relayer(
                conn,
                &self.xdph,
                &handle.as_ref(),
                "Start",
                &(handle, session_handle, app_id, parent_window, options),
                Box::pin(fin.clone()),
            )
            .await;
            if code != bd::ACCORDÉ {
                tracing::info!("portail bureau distant : demande {n} : écran non démarré ({code})");
                return (code, HashMap::new());
            }
            streams = r.get("streams").and_then(|v| v.try_clone().ok());
            reprise_écran = r.get("restore_data").and_then(|v| v.try_clone().ok());
        }
        let flux = streams.as_ref().map(|s| bd::flux_de(s)).unwrap_or_default();
        let proposés = t.session.proposés();
        let retenue = t
            .reprise
            .as_ref()
            .filter(|r| bd::reprise_couvre(r, proposés));
        tracing::info!(
            "portail bureau distant : demande {n} : {}{}",
            bd::résumé(&t.session),
            if retenue.is_some() {
                " (accord retenu)"
            } else {
                ""
            }
        );
        let choix = if retenue.is_some() {
            Some(Some(Choix {
                types: proposés,
                retenir: true,
            }))
        } else {
            match &self.sans_carte {
                Some(SansCarte::Autoriser(types, retenir)) => Some(Some(Choix {
                    types: *types,
                    retenir: *retenir,
                })),
                Some(SansCarte::Refuser) => Some(None),
                Some(SansCarte::Attendre) => {
                    fin.clone().await;
                    None
                }
                None => {
                    let apps = crate::launch::installed_apps();
                    let app = crate::portal_access::nom_de_l_application(app_id, &apps);
                    let qui = demandeur(conn, handle.as_str(), app_id, parent_window).await;
                    crate::portal_bureau_distant_carte::demander(
                        crate::portal_bureau_distant_carte::Entrée {
                            app,
                            types: proposés,
                            écran: bd::nom_écran(&flux),
                            retenable: t.session.persistance != bd::SANS_REPRISE,
                            qui,
                        },
                        Box::pin(fin.clone()),
                    )
                    .await
                }
            }
        };
        let Some(Some(c)) = choix else {
            let code = if choix.is_some() {
                bd::REFUSÉ
            } else {
                bd::AUTRE
            };
            tracing::info!(
                "portail bureau distant : demande {n} : {}",
                if code == bd::REFUSÉ {
                    "refusée"
                } else {
                    "abandonnée"
                }
            );
            return (code, HashMap::new());
        };
        let nom = crate::portal_access::nom_de_l_application(
            app_id,
            &if self.sans_carte.is_some() {
                Vec::new()
            } else {
                crate::launch::installed_apps()
            },
        );
        let démarrée = self.registre.avec(|m| {
            m.get_mut(chemin).map(|t| {
                let ok = t.session.démarrer(c.types);
                if ok {
                    t.flux = flux.clone();
                    t.nom = nom.clone();
                }
                (ok, t.session.accordés, t.session.persistance)
            })
        });
        match démarrée {
            Some((true, accordés, persistance)) => {
                self.registre.envoyer(Évènement::Ouverte {
                    session: chemin.to_string(),
                    types: accordés,
                    flux: flux.clone(),
                });
                self.registre.signaler();
                let reprise = if c.retenir && persistance != bd::SANS_REPRISE {
                    bd::reprise(&Reprise {
                        types: accordés,
                        écran: reprise_écran
                            .or_else(|| t.reprise.as_ref().and_then(|r| r.écran.clone())),
                    })
                } else {
                    None
                };
                tracing::info!(
                    "portail bureau distant : demande {n} : accordée ({accordés:#x}, {} flux){}",
                    flux.len(),
                    if reprise.is_some() { ", retenue" } else { "" }
                );
                (
                    bd::ACCORDÉ,
                    bd::résultats(accordés, streams.as_ref(), reprise),
                )
            }
            Some((false, _, _)) => {
                tracing::info!("portail bureau distant : demande {n} : rien d'accordé");
                (bd::REFUSÉ, HashMap::new())
            }
            None => (bd::AUTRE, HashMap::new()),
        }
    }
}

/// L'objet d'état du contrôle à distance, sur le nom du socle (privé à
/// hyprdesk) : lu par l'indicateur de la Barre.
pub const CHEMIN_ÉTAT: &str = "/org/hyprdesk/BureauDistant";
/// Son interface.
pub const INTERFACE_ÉTAT: &str = "org.hyprdesk.BureauDistant";

/// L'état publié pour l'indicateur : les sessions en cours, et Arrêter.
pub struct État {
    pub registre: Registre,
    pub xdph: String,
}

#[zbus::interface(name = "org.hyprdesk.BureauDistant")]
impl État {
    /// Les sessions en cours : chemin et nom de l'application.
    #[zbus(property, name = "Sessions")]
    fn sessions(&self) -> Vec<(String, String)> {
        self.registre.en_cours()
    }

    /// Arrête la session `chemin` (toutes s'il est vide) : fermée comme
    /// par l'application (signal `Closed`), sa session miroir fermée chez
    /// xdph (le flux s'arrête), son serveur EIS et ses périphériques
    /// virtuels détruits. Rend le nombre de sessions arrêtées.
    async fn arreter(&self, chemin: String, #[zbus(connection)] conn: &zbus::Connection) -> u32 {
        let cibles: Vec<String> = self
            .registre
            .en_cours()
            .into_iter()
            .map(|(c, _)| c)
            .filter(|c| chemin.is_empty() || *c == chemin)
            .collect();
        for c in &cibles {
            tracing::info!("portail bureau distant : {c} arrêtée depuis la Barre");
            fermer(conn, &self.registre, &self.xdph, c).await;
        }
        u32::try_from(cibles.len()).unwrap_or(u32::MAX)
    }

    /// Une session a démarré ou s'est fermée : relire `Sessions`.
    #[zbus(signal, name = "Changed")]
    async fn changed(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Sert l'objet d'état sur `conn`, et émet `Changed` à chaque changement du
/// registre.
pub async fn servir_état(
    conn: &zbus::Connection,
    registre: Registre,
    xdph: &str,
) -> zbus::Result<()> {
    conn.object_server()
        .at(
            CHEMIN_ÉTAT,
            État {
                registre: registre.clone(),
                xdph: xdph.to_string(),
            },
        )
        .await?;
    let emitter = zbus::object_server::SignalEmitter::new(conn, CHEMIN_ÉTAT)?.into_owned();
    tokio::spawn(async move {
        loop {
            registre.changement().await;
            if let Err(e) = État::changed(&emitter).await {
                tracing::debug!("portail bureau distant : signal Changed : {e}");
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal_screencast::SCREENCAST;
    use crate::portal_screencast_bus::tests::FauxXdph;
    use crate::portal_socle::OBJECT_PATH;

    const RD: &str = bd::REMOTE_DESKTOP;

    /// Le service RemoteDesktop et le relais ScreenCast sur un bus privé
    /// (`dbus-run-session`), vers un faux xdph joint par son nom unique
    /// (aucun service activé), sans carte : propriétés ; une session
    /// complète (CreateSession → miroir chez xdph au même chemin,
    /// SelectDevices, SelectSources par le relais avec la reprise de la
    /// session, Start → écran démarré chez xdph puis accord : `devices`,
    /// `streams`, `restore_data` de hyprdesk qui imbrique celle de xdph) ;
    /// les gestes accordés passent au puits, les autres sont refusés ; un
    /// second SelectSources et un ScreenCast.Start sur la session sont
    /// refusés ; `Session.Close` ferme la miroir chez xdph et retire l'objet ;
    /// un refus (1) et un abandon par `Request.Close` (2) ferment la session
    /// (signal `Closed`) ; un accord retenu passe sans carte.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn bureau_distant_sur_le_bus() {
        use iced::futures::StreamExt;
        let faux = FauxXdph::default();
        let xdph = zbus::Connection::session().await.unwrap();
        xdph.object_server()
            .at(OBJECT_PATH, faux.clone())
            .await
            .unwrap();
        let cible = xdph.unique_name().unwrap().to_string();
        let socle = zbus::Connection::session().await.unwrap();
        let (tx, mut gestes) = tokio::sync::mpsc::unbounded_channel();
        let registre = Registre::avec_puits(tx);
        let poser = |s: SansCarte| {
            let socle = socle.clone();
            let cible = cible.clone();
            let registre = registre.clone();
            async move {
                let serveur = socle.object_server();
                let _ = serveur.remove::<BureauDistant, _>(OBJECT_PATH).await;
                serveur
                    .at(OBJECT_PATH, BureauDistant::essai(s, &cible, registre))
                    .await
                    .unwrap();
            }
        };
        poser(SansCarte::Autoriser(bd::CLAVIER | bd::POINTEUR, true)).await;
        socle
            .object_server()
            .at(
                OBJECT_PATH,
                relais::Relais::vers(&socle, &cible).avec_bureau(registre.clone()),
            )
            .await
            .unwrap();
        let dest = socle.unique_name().unwrap().to_string();
        let app = zbus::Connection::session().await.unwrap();

        let props = zbus::fdo::PropertiesProxy::builder(&app)
            .destination(dest.clone())
            .unwrap()
            .path(OBJECT_PATH)
            .unwrap()
            .build()
            .await
            .unwrap();
        let prop = |nom: &'static str| {
            let props = props.clone();
            async move {
                u32::try_from(
                    props
                        .get(zbus::names::InterfaceName::try_from(RD).unwrap(), nom)
                        .await
                        .unwrap(),
                )
                .unwrap()
            }
        };
        // 2 avec le serveur EIS (libeis), 1 sans.
        assert_eq!(
            prop("version").await,
            crate::portal_eis::version(crate::portal_eis::disponible())
        );
        assert_eq!(
            prop("AvailableDeviceTypes").await,
            bd::CLAVIER | bd::POINTEUR
        );

        // Les chemins portent le nom unique de l'application (son départ du
        // bus fermerait ses sessions).
        let envoyeur = app
            .unique_name()
            .unwrap()
            .trim_start_matches(':')
            .replace('.', "_");
        let req = |j: &str| {
            OwnedObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/request/{envoyeur}/{j}"
            ))
            .unwrap()
        };
        let ses = |j: &str| {
            OwnedObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/session/{envoyeur}/{j}"
            ))
            .unwrap()
        };
        let appel = |iface: &'static str,
                     m: &'static str,
                     h: OwnedObjectPath,
                     s: OwnedObjectPath,
                     o: HashMap<String, OwnedValue>| {
            let app = app.clone();
            let dest = dest.clone();
            async move {
                let r = if m == "Start" {
                    app.call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(iface),
                        m,
                        &(&h, &s, "org.exemple.Distant", "", &o),
                    )
                    .await
                } else {
                    app.call_method(
                        Some(dest.as_str()),
                        OBJECT_PATH,
                        Some(iface),
                        m,
                        &(&h, &s, "org.exemple.Distant", &o),
                    )
                    .await
                };
                let r: Réponse = r.unwrap().body().deserialize().unwrap();
                r
            }
        };
        let vide = HashMap::<String, OwnedValue>::new;
        let s1 = ses("s1");

        // Une session complète.
        assert_eq!(
            appel(RD, "CreateSession", req("a1"), s1.clone(), vide())
                .await
                .0,
            0
        );
        assert!(registre.tenue(s1.as_str()).unwrap().miroir);
        let devices = HashMap::from([
            (
                "types".to_string(),
                OwnedValue::from(bd::CLAVIER | bd::POINTEUR | bd::TACTILE),
            ),
            (
                "persist_mode".to_string(),
                OwnedValue::from(bd::REPRISE_DURABLE),
            ),
        ]);
        assert_eq!(
            appel(RD, "SelectDevices", req("a2"), s1.clone(), devices)
                .await
                .0,
            0
        );
        // SelectDevices une seule fois.
        assert_eq!(
            appel(RD, "SelectDevices", req("a2b"), s1.clone(), vide())
                .await
                .0,
            2
        );
        let sources = HashMap::from([
            ("types".to_string(), OwnedValue::from(1u32)),
            ("persist_mode".to_string(), OwnedValue::from(2u32)),
        ]);
        assert_eq!(
            appel(SCREENCAST, "SelectSources", req("a3"), s1.clone(), sources)
                .await
                .0,
            0
        );
        assert!(registre.tenue(s1.as_str()).unwrap().session.sources);
        // Une seconde fois : refusée, sans passer chez xdph.
        assert_eq!(
            appel(SCREENCAST, "SelectSources", req("a3b"), s1.clone(), vide())
                .await
                .0,
            2
        );
        {
            let o = faux.options.lock().unwrap();
            assert_eq!(o.len(), 1);
            assert_eq!(u32::try_from(&o[0]["persist_mode"]).unwrap(), 2);
            assert!(!o[0].contains_key("restore_data"));
        }
        // ScreenCast.Start sur une session RemoteDesktop : refusé.
        assert_eq!(
            appel(SCREENCAST, "Start", req("a4b"), s1.clone(), vide())
                .await
                .0,
            2
        );
        let (code, r) = appel(RD, "Start", req("a4"), s1.clone(), vide()).await;
        assert_eq!(code, 0);
        assert_eq!(
            u32::try_from(&r["devices"]).unwrap(),
            bd::CLAVIER | bd::POINTEUR
        );
        let flux = bd::flux_de(&r["streams"]);
        assert_eq!(flux.len(), 1);
        assert_eq!(flux[0].écran.as_deref(), Some("DP-1"));
        let reprise = bd::lire_reprise(&HashMap::from([(
            "restore_data".to_string(),
            r["restore_data"].try_clone().unwrap(),
        )]))
        .unwrap();
        assert_eq!(reprise.types, bd::CLAVIER | bd::POINTEUR);
        assert_eq!(
            reprise.écran.unwrap().value_signature().to_string(),
            "(suv)"
        );
        {
            let a = faux.appels.lock().unwrap();
            let noms: Vec<&str> = a.iter().map(|(m, _, _)| m.as_str()).collect();
            assert_eq!(noms, ["CreateSession", "SelectSources", "Start"]);
            assert!(a.iter().all(|(_, _, s)| s == s1.as_str()));
            assert_eq!(a[0].1, req("a1").as_str());
            assert_eq!(a[2].1, req("a4").as_str());
        }
        // Start une seule fois.
        assert_eq!(
            appel(RD, "Start", req("a4c"), s1.clone(), vide()).await.0,
            2
        );
        // L'objet Request ne reste pas servi.
        assert!(
            app.call_method(
                Some(dest.as_str()),
                req("a4"),
                Some(relais::REQUEST),
                "Close",
                &()
            )
            .await
            .is_err()
        );

        // Les gestes.
        let o = HashMap::<String, OwnedValue>::new();
        let ok = |r: zbus::Result<zbus::Message>| r.is_ok();
        assert!(ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyPointerMotion",
                &(&s1, &o, 3.0f64, -1.5f64)
            )
            .await));
        assert!(ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyPointerMotionAbsolute",
                &(&s1, &o, 57u32, 100.0f64, 50.0f64)
            )
            .await));
        assert!(ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyKeyboardKeycode",
                &(&s1, &o, 30i32, 1u32)
            )
            .await));
        // Flux inconnu, bouton hors famille, tactile : refusés.
        assert!(!ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyPointerMotionAbsolute",
                &(&s1, &o, 99u32, 1.0f64, 1.0f64)
            )
            .await));
        assert!(!ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyPointerButton",
                &(&s1, &o, 30i32, 1u32)
            )
            .await));
        assert!(!ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyTouchUp",
                &(&s1, &o, 0u32)
            )
            .await));
        // Au puits : l'ouverture (types accordés, flux), puis les trois
        // gestes accordés, rien d'autre.
        let reçus: Vec<Évènement> = (0..4).map(|_| gestes.try_recv().unwrap()).collect();
        assert!(gestes.try_recv().is_err());
        let Évènement::Ouverte {
            session,
            types,
            flux,
        } = &reçus[0]
        else {
            panic!("{reçus:?}")
        };
        assert_eq!(
            (session.as_str(), *types, flux.len()),
            (s1.as_str(), bd::CLAVIER | bd::POINTEUR, 1)
        );
        let geste = |g: Geste| Évènement::Geste {
            session: s1.to_string(),
            geste: g,
        };
        assert_eq!(reçus[1], geste(Geste::Mouvement { dx: 3.0, dy: -1.5 }));
        assert_eq!(
            reçus[2],
            geste(Geste::Absolu {
                flux: 57,
                x: 100.0,
                y: 50.0
            })
        );
        assert_eq!(
            reçus[3],
            geste(Geste::Touche {
                code: 30,
                appuyé: true
            })
        );
        // L'indicateur voit la session en cours.
        assert_eq!(
            registre.en_cours(),
            vec![(s1.to_string(), "org.exemple.Distant".to_string())]
        );

        // ConnectToEIS (étape 5) : un descripteur une seule fois, avec
        // libeis ; ensuite les Notify* sont refusés. Sans libeis : refusé.
        let eis = app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "ConnectToEIS",
                &(&s1, "org.exemple.Distant", &o),
            )
            .await;
        if crate::portal_eis::disponible() {
            let fd: zbus::zvariant::OwnedFd = eis.unwrap().body().deserialize().unwrap();
            use std::os::fd::AsRawFd;
            assert!(fd.as_raw_fd() >= 0);
            assert!(registre.tenue(s1.as_str()).unwrap().eis.is_some());
            assert!(!ok(app
                .call_method(
                    Some(dest.as_str()),
                    OBJECT_PATH,
                    Some(RD),
                    "ConnectToEIS",
                    &(&s1, "org.exemple.Distant", &o),
                )
                .await));
            assert!(!ok(app
                .call_method(
                    Some(dest.as_str()),
                    OBJECT_PATH,
                    Some(RD),
                    "NotifyPointerMotion",
                    &(&s1, &o, 1.0f64, 1.0f64)
                )
                .await));
            // Un geste reçu par EIS passe au puits, pas un type non accordé
            // (aucun ici : clavier et pointeur accordés), ni hors flux.
            registre.geste_eis(s1.as_str(), Geste::Mouvement { dx: 2.0, dy: 2.0 });
            registre.geste_eis(
                s1.as_str(),
                Geste::Absolu {
                    flux: 99,
                    x: 1.0,
                    y: 1.0,
                },
            );
            assert_eq!(
                gestes.try_recv().unwrap(),
                geste(Geste::Mouvement { dx: 2.0, dy: 2.0 })
            );
            assert!(gestes.try_recv().is_err());
        } else {
            assert!(eis.is_err());
        }

        // Session.Close : miroir fermée chez xdph, objet retiré, registre vidé.
        app.call_method(Some(dest.as_str()), &s1, Some(SESSION), "Close", &())
            .await
            .unwrap();
        for _ in 0..50 {
            if !registre.contient(s1.as_str())
                && faux.fermés.lock().unwrap().contains(&s1.to_string())
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(!registre.contient(s1.as_str()));
        assert!(faux.fermés.lock().unwrap().contains(&s1.to_string()));
        // L'objet est retiré juste après (signal `Closed`, puis retrait).
        let mut retiré = false;
        for _ in 0..50 {
            if app
                .call_method(Some(dest.as_str()), &s1, Some(SESSION), "Close", &())
                .await
                .is_err()
            {
                retiré = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(retiré);
        // Au puits : la fin de la session (ses appareils détruits).
        assert_eq!(
            gestes.try_recv().unwrap(),
            Évènement::Fermée {
                session: s1.to_string()
            }
        );
        // Un geste sur la session fermée : refusé.
        assert!(!ok(app
            .call_method(
                Some(dest.as_str()),
                OBJECT_PATH,
                Some(RD),
                "NotifyPointerMotion",
                &(&s1, &o, 1.0f64, 1.0f64)
            )
            .await));

        // Le signal `Closed` d'une session, pour les fermetures par le socle.
        let closed = |s: OwnedObjectPath| {
            let app = app.clone();
            async move {
                let règle = zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .interface(SESSION)
                    .unwrap()
                    .member("Closed")
                    .unwrap()
                    .path(s)
                    .unwrap()
                    .build();
                zbus::MessageStream::for_match_rule(règle, &app, None)
                    .await
                    .unwrap()
            }
        };

        // Refusé : 1, session fermée (Closed), miroir fermée.
        poser(SansCarte::Refuser).await;
        let s2 = ses("s2");
        assert_eq!(
            appel(RD, "CreateSession", req("b1"), s2.clone(), vide())
                .await
                .0,
            0
        );
        let mut fin2 = closed(s2.clone()).await;
        let (code, r) = appel(RD, "Start", req("b2"), s2.clone(), vide()).await;
        assert_eq!(code, 1);
        assert!(r.is_empty());
        tokio::time::timeout(std::time::Duration::from_secs(2), fin2.next())
            .await
            .expect("pas de Closed après un refus");
        assert!(!registre.contient(s2.as_str()));
        assert!(faux.fermés.lock().unwrap().contains(&s2.to_string()));

        // Abandonné par Request.Close pendant la carte : 2, session fermée.
        poser(SansCarte::Attendre).await;
        let s3 = ses("s3");
        assert_eq!(
            appel(RD, "CreateSession", req("c1"), s3.clone(), vide())
                .await
                .0,
            0
        );
        let mut fin3 = closed(s3.clone()).await;
        let attente = tokio::spawn(appel(RD, "Start", req("c2"), s3.clone(), vide()));
        let mut fermé = false;
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if app
                .call_method(
                    Some(dest.as_str()),
                    req("c2"),
                    Some(relais::REQUEST),
                    "Close",
                    &(),
                )
                .await
                .is_ok()
            {
                fermé = true;
                break;
            }
        }
        assert!(fermé);
        assert_eq!(attente.await.unwrap().0, 2);
        tokio::time::timeout(std::time::Duration::from_secs(2), fin3.next())
            .await
            .expect("pas de Closed après un abandon");
        assert!(!registre.contient(s3.as_str()));

        // Session.Close pendant la carte : la carte se ferme, réponse 2.
        let s4 = ses("s4");
        assert_eq!(
            appel(RD, "CreateSession", req("d1"), s4.clone(), vide())
                .await
                .0,
            0
        );
        let attente = tokio::spawn(appel(RD, "Start", req("d2"), s4.clone(), vide()));
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        app.call_method(Some(dest.as_str()), &s4, Some(SESSION), "Close", &())
            .await
            .unwrap();
        let r = tokio::time::timeout(std::time::Duration::from_secs(2), attente)
            .await
            .expect("carte restée ouverte après la fermeture");
        assert_eq!(r.unwrap().0, 2);

        // Un accord retenu (pointeur) : la carte répondrait « Refuser »,
        // la session démarre sans elle ; le clavier en plus repose la
        // question.
        poser(SansCarte::Refuser).await;
        let retenu = bd::reprise(&Reprise {
            types: bd::POINTEUR,
            écran: None,
        })
        .unwrap();
        let s5 = ses("s5");
        assert_eq!(
            appel(RD, "CreateSession", req("e1"), s5.clone(), vide())
                .await
                .0,
            0
        );
        let devices = HashMap::from([
            ("types".to_string(), OwnedValue::from(bd::POINTEUR)),
            (
                "persist_mode".to_string(),
                OwnedValue::from(bd::REPRISE_DURABLE),
            ),
            ("restore_data".to_string(), retenu.try_clone().unwrap()),
        ]);
        assert_eq!(
            appel(RD, "SelectDevices", req("e2"), s5.clone(), devices)
                .await
                .0,
            0
        );
        let (code, r) = appel(RD, "Start", req("e3"), s5.clone(), vide()).await;
        assert_eq!(code, 0);
        assert_eq!(u32::try_from(&r["devices"]).unwrap(), bd::POINTEUR);
        assert!(!r.contains_key("streams"));
        assert!(r.contains_key("restore_data"));
        let s6 = ses("s6");
        assert_eq!(
            appel(RD, "CreateSession", req("f1"), s6.clone(), vide())
                .await
                .0,
            0
        );
        let devices = HashMap::from([
            (
                "persist_mode".to_string(),
                OwnedValue::from(bd::REPRISE_DURABLE),
            ),
            ("restore_data".to_string(), retenu),
        ]);
        assert_eq!(
            appel(RD, "SelectDevices", req("f2"), s6.clone(), devices)
                .await
                .0,
            0
        );
        assert_eq!(appel(RD, "Start", req("f3"), s6.clone(), vide()).await.0, 1);

        // L'indicateur de la Barre (étape 6) : s5 en cours, puis Arrêter la
        // ferme comme l'application le ferait (Closed, miroir fermée chez
        // xdph, registre vidé) ; `Changed` à chaque changement.
        servir_état(&socle, registre.clone(), &cible).await.unwrap();
        let état = zbus::fdo::PropertiesProxy::builder(&app)
            .destination(dest.clone())
            .unwrap()
            .path(CHEMIN_ÉTAT)
            .unwrap()
            .build()
            .await
            .unwrap();
        let en_cours = || {
            let état = état.clone();
            async move {
                <Vec<(String, String)>>::try_from(
                    état
                        .get(
                            zbus::names::InterfaceName::try_from(INTERFACE_ÉTAT).unwrap(),
                            "Sessions",
                        )
                        .await
                        .unwrap(),
                )
                .unwrap()
            }
        };
        assert_eq!(
            en_cours().await,
            vec![(s5.to_string(), "org.exemple.Distant".to_string())]
        );
        let changé = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(INTERFACE_ÉTAT)
            .unwrap()
            .member("Changed")
            .unwrap()
            .build();
        let mut changé = zbus::MessageStream::for_match_rule(changé, &app, None)
            .await
            .unwrap();
        let mut fin5 = closed(s5.clone()).await;
        let r = app
            .call_method(
                Some(dest.as_str()),
                CHEMIN_ÉTAT,
                Some(INTERFACE_ÉTAT),
                "Arreter",
                &("",),
            )
            .await
            .unwrap();
        assert_eq!(r.body().deserialize::<u32>().unwrap(), 1);
        tokio::time::timeout(std::time::Duration::from_secs(2), fin5.next())
            .await
            .expect("pas de Closed après Arrêter");
        tokio::time::timeout(std::time::Duration::from_secs(2), changé.next())
            .await
            .expect("pas de Changed après Arrêter");
        assert!(!registre.contient(s5.as_str()));
        assert!(faux.fermés.lock().unwrap().contains(&s5.to_string()));
        assert!(en_cours().await.is_empty());
        // Plus rien à arrêter.
        let r = app
            .call_method(
                Some(dest.as_str()),
                CHEMIN_ÉTAT,
                Some(INTERFACE_ÉTAT),
                "Arreter",
                &(s5.as_str(),),
            )
            .await
            .unwrap();
        assert_eq!(r.body().deserialize::<u32>().unwrap(), 0);
    }
}
