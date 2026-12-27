//! Pont du portail InputCapture vers Hyprland (FDO.35, MLG-432, étape 2) :
//! le socle pilote la capture par le protocole
//! `hyprland_input_capture_manager_v1` (hyprland-protocols 0.8, copie dans
//! `assets/protocols/`), comme xdph. Décision et mesures :
//! `plans/MLG-432.md`.
//!
//! Hyprland tient tout le reste : barrières, capture, relâche (aussi par le
//! répartiteur `release_input_capture`, la touche de sortie) et le serveur
//! EIS de la session, dont il remet le descripteur (`eis_fd`) ; le socle le
//! passe tel quel à l'application (`ConnectToEIS`).
//!
//! Un fil à part (`hyprdesk-capture-entrees`) tient sa propre connexion
//! Wayland, ouverte à la première session et fermée à la dernière : une
//! erreur de protocole (barrière refusée par Hyprland) ne coupe pas les
//! autres usages du socle. Il reçoit des [`Ordre`] et rend des
//! [`Nouvelle`].

use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::sync::mpsc;
use std::time::Duration;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};

/// Le client du protocole, généré depuis sa description.
#[allow(
    dead_code,
    non_camel_case_types,
    unused_unsafe,
    unused_variables,
    non_upper_case_globals,
    non_snake_case,
    unused_imports,
    missing_docs,
    clippy::all
)]
pub mod protocole {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("assets/protocols/hyprland-input-capture-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("assets/protocols/hyprland-input-capture-v1.xml");
}

use protocole::hyprland_input_capture_manager_v1::HyprlandInputCaptureManagerV1 as Gestionnaire;
use protocole::hyprland_input_capture_v1::{self as capture, HyprlandInputCaptureV1 as Capture};

/// Ce que le service demande au pont (`session` : chemin de la session du
/// portail, qui sert aussi de nom chez Hyprland).
#[derive(Debug, Clone, PartialEq)]
pub enum Ordre {
    /// Session accordée : l'ouvrir chez Hyprland (le descripteur EIS suit).
    Ouvrir {
        session: String,
    },
    /// Barrières déjà jugées valides : remplacent les précédentes.
    Barrières {
        session: String,
        numéro: u32,
        barrières: Vec<(u32, (i32, i32, i32, i32))>,
    },
    Permettre {
        session: String,
    },
    Interdire {
        session: String,
    },
    /// Relâcher l'activation ; `position` : où remettre le pointeur
    /// (`(-1, -1)` : le laisser).
    Relâcher {
        session: String,
        activation: u32,
        position: (f64, f64),
    },
    Fermer {
        session: String,
    },
}

/// Ce que Hyprland fait savoir.
#[derive(Debug)]
pub enum Nouvelle {
    /// Le descripteur du serveur EIS de la session.
    Eis { session: String, fd: OwnedFd },
    /// La capture commence (barrière : identifiant interne).
    Activée {
        session: String,
        activation: u32,
        position: (f64, f64),
        barrière: u32,
    },
    /// La capture finit (relâche, touche de sortie).
    Relâchée { session: String, activation: u32 },
    /// Plus de capture pour cette session (Hyprland l'a coupée).
    Interdite { session: String },
    /// Le pont n'est plus là (compositeur sans le protocole, connexion
    /// perdue) : toutes ses sessions sont perdues.
    Perdu { raison: String },
}

/// Une barrière en coordonnées de Hyprland (`uint`) ; `None` si une est
/// négative (jamais envoyée : Hyprland couperait le client).
pub fn coordonnées((x1, y1, x2, y2): (i32, i32, i32, i32)) -> Option<(u32, u32, u32, u32)> {
    Some((
        u32::try_from(x1).ok()?,
        u32::try_from(y1).ok()?,
        u32::try_from(x2).ok()?,
        u32::try_from(y2).ok()?,
    ))
}

/// Hyprland 0.57.2 lit et écrit les `fixed` de ce protocole comme des
/// pixels entiers bruts (mesuré au banc : curseur à 791, 102 → `activated`
/// annonce 3,09 et 0,398 ; `release` à 200, 100 envoyé en `fixed` exact →
/// pointeur au coin bas-droit, borné). xdph s'y retrouve parce qu'il passe
/// lui aussi les valeurs brutes. Le pont rétablit donc les pixels à
/// l'arrivée…
pub fn depuis_hyprland(v: f64) -> f64 {
    v * 256.0
}

/// … et au départ (`(-1, -1)`, « ne pas déplacer », reste -1 brut).
pub fn vers_hyprland(v: f64) -> f64 {
    v / 256.0
}

struct État {
    sortie: tokio::sync::mpsc::UnboundedSender<Nouvelle>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for État {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<Gestionnaire, ()> for État {
    fn event(
        _: &mut Self,
        _: &Gestionnaire,
        _: <Gestionnaire as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<Capture, String> for État {
    fn event(
        état: &mut Self,
        _: &Capture,
        event: capture::Event,
        session: &String,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let session = session.clone();
        let n = match event {
            capture::Event::EisFd { fd } => Nouvelle::Eis { session, fd },
            capture::Event::Activated {
                activation_id,
                x,
                y,
                barrier_id,
            } => Nouvelle::Activée {
                session,
                activation: activation_id,
                position: (depuis_hyprland(x), depuis_hyprland(y)),
                barrière: barrier_id,
            },
            capture::Event::Deactivated { activation_id } => Nouvelle::Relâchée {
                session,
                activation: activation_id,
            },
            capture::Event::Disabled => Nouvelle::Interdite { session },
        };
        let _ = état.sortie.send(n);
    }
}

/// La connexion du pont : le gestionnaire de Hyprland et une capture par
/// session.
pub struct Pont {
    conn: Connection,
    file: EventQueue<État>,
    état: État,
    gestionnaire: Gestionnaire,
    sessions: HashMap<String, Capture>,
}

impl Pont {
    /// Se connecte au compositeur de `WAYLAND_DISPLAY` et lie son
    /// gestionnaire de capture (version 2 au plus).
    pub fn connecter(sortie: tokio::sync::mpsc::UnboundedSender<Nouvelle>) -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("wayland : {e}"))?;
        let (globaux, file) =
            registry_queue_init::<État>(&conn).map_err(|e| format!("registre : {e}"))?;
        let qh = file.handle();
        let gestionnaire: Gestionnaire = globaux
            .bind(&qh, 1..=2, ())
            .map_err(|e| format!("hyprland_input_capture_manager_v1 absent : {e}"))?;
        Ok(Pont {
            conn,
            file,
            état: État { sortie },
            gestionnaire,
            sessions: HashMap::new(),
        })
    }

    /// Version du gestionnaire liée.
    pub fn version(&self) -> u32 {
        self.gestionnaire.version()
    }

    pub fn vide(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Applique un ordre.
    pub fn appliquer(&mut self, o: Ordre) {
        let qh = self.file.handle();
        match o {
            Ordre::Ouvrir { session } => {
                if !self.sessions.contains_key(&session) {
                    let c = self
                        .gestionnaire
                        .create_session(session.clone(), &qh, session.clone());
                    self.sessions.insert(session, c);
                }
            }
            Ordre::Barrières {
                session,
                numéro,
                barrières,
            } => {
                if let Some(c) = self.sessions.get(&session) {
                    c.clear_barriers();
                    for (id, p) in barrières {
                        if let Some((x1, y1, x2, y2)) = coordonnées(p) {
                            c.add_barrier(numéro, id, x1, y1, x2, y2);
                        }
                    }
                }
            }
            Ordre::Permettre { session } => {
                if let Some(c) = self.sessions.get(&session) {
                    c.enable();
                }
            }
            Ordre::Interdire { session } => {
                if let Some(c) = self.sessions.get(&session) {
                    c.disable();
                }
            }
            Ordre::Relâcher {
                session,
                activation,
                position: (x, y),
            } => {
                if let Some(c) = self.sessions.get(&session) {
                    c.release(activation, vers_hyprland(x), vers_hyprland(y));
                }
            }
            Ordre::Fermer { session } => {
                if let Some(c) = self.sessions.remove(&session) {
                    c.disable();
                    if c.version() >= 2 {
                        c.destroy();
                    }
                }
            }
        }
    }

    /// Envoie les ordres, attend les évènements au plus `délai`, les traite.
    pub fn tourner(&mut self, délai: Duration) -> Result<(), String> {
        self.conn.flush().map_err(|e| format!("envoi : {e}"))?;
        self.file
            .dispatch_pending(&mut self.état)
            .map_err(|e| format!("évènements : {e}"))?;
        if let Some(lecture) = self.conn.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: lecture.connection_fd().as_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ms = délai.as_millis().min(i32::MAX as u128) as i32;
            // SAFETY : un seul descripteur, valide le temps de l'appel.
            let n = unsafe { libc::poll(&mut pfd, 1, ms) };
            if n > 0 {
                if pfd.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
                    return Err("connexion fermée par le compositeur".into());
                }
                lecture.read().map_err(|e| format!("lecture : {e}"))?;
            }
        }
        self.file
            .dispatch_pending(&mut self.état)
            .map_err(|e| format!("évènements : {e}"))?;
        if let Some(e) = self.conn.protocol_error() {
            return Err(format!(
                "erreur de protocole {} sur {} : {}",
                e.code, e.object_interface, e.message
            ));
        }
        Ok(())
    }

    /// Attend qu'une condition soit vraie, en traitant les évènements
    /// (`essais` fois `pas`) ; pour les bancs.
    pub fn attendre(&mut self, essais: u32, pas: Duration) -> Result<(), String> {
        for _ in 0..essais {
            self.tourner(pas)?;
        }
        Ok(())
    }
}

/// Le fil du pont : renvoie l'émetteur des ordres. La connexion s'ouvre au
/// premier `Ouvrir` et se ferme quand la dernière session l'est ; perdue,
/// [`Nouvelle::Perdu`] part et la suivante `Ouvrir` réessaie.
pub fn lancer(sortie: tokio::sync::mpsc::UnboundedSender<Nouvelle>) -> mpsc::Sender<Ordre> {
    let (tx, rx) = mpsc::channel::<Ordre>();
    let lancé = std::thread::Builder::new()
        .name("hyprdesk-capture-entrees".into())
        .spawn(move || {
            let mut pont: Option<Pont> = None;
            loop {
                // Sans connexion : attendre un ordre sans rien réveiller.
                let premier = if pont.is_none() {
                    match rx.recv() {
                        Ok(o) => Some(o),
                        Err(_) => return,
                    }
                } else {
                    None
                };
                let mut ordres: Vec<Ordre> = premier.into_iter().collect();
                loop {
                    match rx.try_recv() {
                        Ok(o) => ordres.push(o),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                for o in ordres {
                    if pont.is_none() && matches!(o, Ordre::Ouvrir { .. }) {
                        match Pont::connecter(sortie.clone()) {
                            Ok(p) => {
                                tracing::info!(
                                    "capture des entrées : gestionnaire de Hyprland lié (version {})",
                                    p.version()
                                );
                                pont = Some(p);
                            }
                            Err(raison) => {
                                tracing::warn!("capture des entrées impossible : {raison}");
                                let _ = sortie.send(Nouvelle::Perdu { raison });
                            }
                        }
                    }
                    if let Some(p) = pont.as_mut() {
                        p.appliquer(o);
                    }
                }
                let Some(p) = pont.as_mut() else {
                    continue;
                };
                if let Err(raison) = p.tourner(Duration::from_millis(20)) {
                    tracing::warn!("capture des entrées : {raison}");
                    let _ = sortie.send(Nouvelle::Perdu { raison });
                    pont = None;
                    continue;
                }
                if p.vide() {
                    let _ = p.tourner(Duration::from_millis(0));
                    pont = None;
                }
            }
        });
    if let Err(e) = lancé {
        tracing::warn!("capture des entrées : fil non lancé : {e}");
    }
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordonnées_positives_seulement() {
        assert_eq!(coordonnées((0, 0, 0, 1439)), Some((0, 0, 0, 1439)));
        assert_eq!(
            coordonnées((4000, 0, 4000, 2559)),
            Some((4000, 0, 4000, 2559))
        );
        assert_eq!(coordonnées((-1, 0, -1, 10)), None);
    }

    #[test]
    fn pixels_bruts_de_hyprland() {
        assert_eq!(depuis_hyprland(3.08984375), 791.0);
        assert_eq!(depuis_hyprland(0.3984375), 102.0);
        // Le `fixed` envoyé vaut, brut, le pixel voulu (arrondi de
        // `wl_fixed_from_double` : × 256).
        assert_eq!((vers_hyprland(200.0) * 256.0).round(), 200.0);
        assert_eq!((vers_hyprland(-1.0) * 256.0).round(), -1.0);
    }

    /// Banc manuel (jamais dans verify.sh) : la capture dans un Hyprland
    /// imbriqué jetable SEULEMENT (`HYPRDESK_ESSAI_CAPTURE=1`, sinon rien ;
    /// refusé sur le `XDG_RUNTIME_DIR` de la session). Une session ouverte
    /// chez Hyprland rend un descripteur EIS (socket) ; une barrière sur le
    /// bord droit du premier écran de l'imbriqué, la capture permise, le
    /// pointeur virtuel de MLG-429 poussé au-delà : `activated` avec cette
    /// barrière ; `hyprctl dispatch hl.dsp.release_input_capture()` (la
    /// touche de sortie) : `deactivated`.
    #[test]
    #[ignore = "banc : Hyprland imbriqué jetable seulement"]
    fn capture_dans_un_imbrique() {
        use crate::portal_bureau_distant::{self as bd, Flux, Geste};
        use crate::portal_capture_entrees as ce;
        use crate::portal_injection::{Injecteur, Évènement};

        if std::env::var("HYPRDESK_ESSAI_CAPTURE").as_deref() != Ok("1") {
            return;
        }
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let wd = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        assert!(
            !rt.is_empty() && !rt.starts_with("/run/user/") && !wd.starts_with("/run/user/"),
            "session de l'utilisateur : banc refusé"
        );
        let monitors: serde_json::Value = serde_json::from_slice(
            &crate::compositeur::hyprctl::commande()
                .args(["monitors", "-j"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let zones = ce::zones(&monitors);
        let z = zones[0];
        let écran = monitors[0]["name"].as_str().unwrap().to_string();
        let droite = (z.x + z.largeur, z.y, z.x + z.largeur, z.y + z.hauteur - 1);
        assert!(ce::barrière_valide(&zones, droite), "{zones:?}");
        println!("zones {zones:?}, barrière {droite:?}");

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut p = Pont::connecter(tx).unwrap();
        println!("gestionnaire version {}", p.version());
        let s = "/org/freedesktop/portal/desktop/session/1_1/banc".to_string();
        p.appliquer(Ordre::Ouvrir { session: s.clone() });
        p.attendre(10, Duration::from_millis(30)).unwrap();
        let eis = match rx.try_recv() {
            Ok(Nouvelle::Eis { fd, .. }) => fd,
            autre => panic!("pas de descripteur EIS : {autre:?}"),
        };
        let mut genre: libc::c_int = 0;
        let mut l = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY : descripteur valide, tampon de la bonne taille.
        let r = unsafe {
            libc::getsockopt(
                eis.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_TYPE,
                &mut genre as *mut _ as *mut libc::c_void,
                &mut l,
            )
        };
        println!("descripteur EIS {} : socket {}", eis.as_raw_fd(), r == 0);
        assert_eq!(r, 0, "le descripteur EIS n'est pas une socket");

        p.appliquer(Ordre::Barrières {
            session: s.clone(),
            numéro: 1,
            barrières: vec![(7, droite)],
        });
        p.appliquer(Ordre::Permettre { session: s.clone() });
        p.attendre(5, Duration::from_millis(30)).unwrap();

        // Le pointeur au bord droit, puis poussé au-delà.
        let mut inj = Injecteur::connecter().unwrap();
        let rd = "/org/freedesktop/portal/desktop/session/1_1/banc-pointeur".to_string();
        inj.traiter(Évènement::Ouverte {
            session: rd.clone(),
            types: bd::DISPONIBLES,
            flux: vec![Flux {
                id: 1,
                taille: (1000, 1000),
                source: 1,
                écran: Some(écran),
            }],
        })
        .unwrap();
        let geste = |inj: &mut Injecteur, g: Geste| {
            inj.traiter(Évènement::Geste {
                session: rd.clone(),
                geste: g,
            })
            .unwrap();
        };
        let curseur = || {
            let o = crate::compositeur::hyprctl::commande()
                .arg("cursorpos")
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let pousser =
            |inj: &mut Injecteur,
             p: &mut Pont,
             rx: &mut tokio::sync::mpsc::UnboundedReceiver<Nouvelle>| {
                geste(
                    inj,
                    Geste::Absolu {
                        flux: 1,
                        x: 990.0,
                        y: 500.0,
                    },
                );
                p.attendre(3, Duration::from_millis(30)).unwrap();
                println!("curseur avant la poussée : {}", curseur());
                for _ in 0..10 {
                    geste(inj, Geste::Mouvement { dx: 20.0, dy: 0.0 });
                    p.attendre(2, Duration::from_millis(20)).unwrap();
                }
                let mut activée = None;
                while let Ok(n) = rx.try_recv() {
                    println!("après la poussée : {n:?}");
                    if let Nouvelle::Activée {
                        activation,
                        barrière,
                        position,
                        ..
                    } = n
                    {
                        activée = Some((activation, barrière, position));
                    }
                }
                activée.expect("pas d'activation")
            };

        // Première capture, relâchée par l'application avec une position.
        let (activation, barrière, position) = pousser(&mut inj, &mut p, &mut rx);
        assert_eq!(barrière, 7);
        println!("position annoncée {position:?}");
        p.appliquer(Ordre::Relâcher {
            session: s.clone(),
            activation,
            position: (200.0, 100.0),
        });
        p.attendre(10, Duration::from_millis(30)).unwrap();
        while let Ok(n) = rx.try_recv() {
            println!("après Release (200, 100) : {n:?}");
        }
        let après = curseur();
        println!("curseur après Release (200, 100) : {après}");

        // Seconde capture, relâchée par la touche de sortie (le répartiteur
        // de Hyprland).
        let (activation, barrière, _) = pousser(&mut inj, &mut p, &mut rx);
        assert_eq!(barrière, 7);
        let o = crate::compositeur::hyprctl::commande()
            .args(["dispatch", "hl.dsp.release_input_capture()"])
            .output()
            .unwrap();
        println!(
            "release_input_capture : {}",
            String::from_utf8_lossy(&o.stdout).trim()
        );
        p.attendre(10, Duration::from_millis(30)).unwrap();
        let mut relâchée = None;
        while let Ok(n) = rx.try_recv() {
            println!("après la touche de sortie : {n:?}");
            if let Nouvelle::Relâchée { activation, .. } = n {
                relâchée = Some(activation);
            }
        }
        println!("curseur après la touche de sortie : {}", curseur());
        inj.traiter(Évènement::Fermée { session: rd }).unwrap();
        p.appliquer(Ordre::Fermer { session: s });
        p.attendre(3, Duration::from_millis(30)).unwrap();
        // Le pointeur passé la barrière de quelques pixels, annoncé en
        // pixels ; remis où l'application l'a demandé.
        assert!(position.0 > z.largeur as f64 && position.0 < z.largeur as f64 + 40.0);
        assert_eq!(après, "200, 100");
        assert_eq!(relâchée, Some(activation));
    }

    /// Banc manuel (Hyprland imbriqué jetable seulement, comme
    /// [`capture_dans_un_imbrique`]) : une barrière diagonale envoyée telle
    /// quelle (sans le jugement de [`crate::portal_capture_entrees::barrière_valide`])
    /// fait couper la connexion par Hyprland (`input-capture:enforce_barriers`) :
    /// d'où le jugement avant l'envoi, et la connexion propre au pont.
    #[test]
    #[ignore = "banc : Hyprland imbriqué jetable seulement"]
    fn barrière_invalide_coupe_le_client() {
        if std::env::var("HYPRDESK_ESSAI_CAPTURE").as_deref() != Ok("1") {
            return;
        }
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let wd = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        assert!(
            !rt.is_empty() && !rt.starts_with("/run/user/") && !wd.starts_with("/run/user/"),
            "session de l'utilisateur : banc refusé"
        );
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut p = Pont::connecter(tx).unwrap();
        let s = "/org/freedesktop/portal/desktop/session/1_1/banc-invalide".to_string();
        p.appliquer(Ordre::Ouvrir { session: s.clone() });
        p.attendre(3, Duration::from_millis(30)).unwrap();
        p.appliquer(Ordre::Barrières {
            session: s,
            numéro: 1,
            barrières: vec![(1, (0, 0, 100, 100))],
        });
        let mut erreur = None;
        for _ in 0..10 {
            if let Err(e) = p.tourner(Duration::from_millis(30)) {
                erreur = Some(e);
                break;
            }
        }
        println!("barrière diagonale : {erreur:?}");
        assert!(erreur.is_some(), "Hyprland a gardé le client");
    }
}
