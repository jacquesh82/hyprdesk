//! Portail InputCapture (FDO.35, MLG-432) : la logique de la capture du
//! clavier et de la souris qu'une application demande, et que
//! l'utilisateur autorise.
//!
//! `org.freedesktop.impl.portal.InputCapture` (xdg-desktop-portal 1.22,
//! fichier d'interface en version 2) : l'application (Deskflow, Input
//! Leap, lan-mouse…) crée une session (`CreateSession2`), la démarre
//! (`Start` : `capabilities`, `persist_mode`, `restore_data` ; la carte de
//! hyprdesk demande l'accord), lit les zones (`GetZones` : les écrans),
//! pose des barrières sur leurs bords (`SetPointerBarriers`), prend le
//! descripteur EIS (`ConnectToEIS`) et active la capture (`Enable`). Quand
//! le pointeur franchit une barrière, `Activated` part et clavier et souris
//! vont à l'application par EIS, jusqu'à `Release` (ou la touche de sortie).
//!
//! Décision et mesures : `plans/MLG-432.md`. Hyprland 0.57.2 sert le
//! protocole `hyprland_input_capture_manager_v1` à tout client : il tient
//! les barrières, la capture et le serveur EIS lui-même (clavier et pointeur
//! seulement : [`DISPONIBLES`]) ; le socle le pilote comme xdph, avec le
//! dialogue en plus. Hyprland coupe le client qui lui envoie une barrière
//! invalide : elles sont toutes jugées ici avant ([`barrière_valide`]).
//!
//! Ce module ne parle ni au bus ni au compositeur : il lit les options, tient
//! l'état d'une session, calcule les zones, juge les barrières, forme les
//! résultats et les données de reprise, et dit la taille de la carte.

use std::collections::{BTreeSet, HashMap};

use serde_json::Value as Json;
use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

pub use crate::portal_bureau_distant::{
    ACCORDÉ, AUTRE, REFUSÉ, REPRISE_DURABLE, REPRISE_PASSAGÈRE, SANS_REPRISE, persistance,
};

/// Interface du portail servie par le socle.
pub const INPUT_CAPTURE: &str = "org.freedesktop.impl.portal.InputCapture";
/// Version publiée : 2 (`CreateSession2` et `Start`, donc le dialogue). Le
/// frontend n'appelle plus `CreateSession` quand le backend la publie.
pub const VERSION: u32 = 2;

/// Capacités (`capabilities`, `SupportedCapabilities`).
pub const CLAVIER: u32 = 1;
pub const POINTEUR: u32 = 2;
pub const TACTILE: u32 = 4;
/// Ce que Hyprland capture et envoie par EIS : clavier et pointeur.
pub const DISPONIBLES: u32 = CLAVIER | POINTEUR;

/// Émetteur et version des données de reprise de hyprdesk (`(suv)`).
pub const ÉMETTEUR: &str = "hyprdesk";
pub const VERSION_REPRISE: u32 = 1;

fn entier(d: &HashMap<String, OwnedValue>, k: &str) -> Option<u32> {
    d.get(k).and_then(|v| u32::try_from(v).ok())
}

/// Les capacités demandées à `Start`, réduites à ce que Hyprland capture.
/// Absentes, ou rien de disponible : `None` (la demande est refusée ; la
/// spec les veut présentes et non nulles).
pub fn capacités_demandées(options: &HashMap<String, OwnedValue>) -> Option<u32> {
    let c = entier(options, "capabilities")? & DISPONIBLES;
    (c != 0).then_some(c)
}

/// Où en est une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Étape {
    /// Créée par `CreateSession2` : rien chez Hyprland, `Start` attendu.
    Créée,
    /// Accordée par la carte : session ouverte chez Hyprland.
    Démarrée,
    /// Fermée (par l'application, par Arrêter, refusée).
    Fermée,
}

/// Pourquoi un appel est refusé (message renvoyé à l'application).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    /// L'appel n'est pas à sa place (avant Start, déjà fait, session close).
    État,
    /// `Release` d'une activation qui n'est pas (ou plus) la courante.
    Activation,
}

/// L'état d'une session InputCapture au socle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub app_id: String,
    /// Capacités demandées à `Start`.
    pub demandées: u32,
    /// `persist_mode` de `Start`.
    pub persistance: u32,
    /// Capacités accordées par la carte.
    pub accordées: u32,
    /// L'application a pris le descripteur EIS.
    pub eis: bool,
    /// Capture permise (`Enable`) : franchir une barrière l'active.
    pub permise: bool,
    /// Capture en cours : l'identifiant de l'activation.
    pub activation: Option<u32>,
    pub étape: Étape,
}

impl Session {
    pub fn nouvelle(app_id: &str) -> Self {
        Session {
            app_id: app_id.to_string(),
            demandées: 0,
            persistance: SANS_REPRISE,
            accordées: 0,
            eis: false,
            permise: false,
            activation: None,
            étape: Étape::Créée,
        }
    }

    /// `Start` : une seule fois, sur une session créée ; retient ce qui est
    /// demandé. `None` : refusé (état, ou rien de disponible demandé).
    pub fn demander(&mut self, options: &HashMap<String, OwnedValue>) -> Option<u32> {
        if self.étape != Étape::Créée || self.demandées != 0 {
            return None;
        }
        let c = capacités_demandées(options)?;
        self.demandées = c;
        self.persistance = persistance(options);
        Some(c)
    }

    /// L'accord de la carte : seules des capacités demandées sont retenues.
    /// Un accord vide n'en est pas un (`false` : la demande se rend refusée).
    pub fn démarrer(&mut self, accordées: u32) -> bool {
        let a = accordées & self.demandées;
        if self.étape != Étape::Créée || a == 0 {
            return false;
        }
        self.accordées = a;
        self.étape = Étape::Démarrée;
        true
    }

    /// Les appels qui suivent `Start` (GetZones, SetPointerBarriers,
    /// Disable) : session démarrée.
    pub fn démarrée(&self) -> Result<(), Refus> {
        if self.étape == Étape::Démarrée {
            Ok(())
        } else {
            Err(Refus::État)
        }
    }

    /// `ConnectToEIS` : une fois, session démarrée.
    pub fn prendre_eis(&mut self) -> Result<(), Refus> {
        self.démarrée()?;
        if self.eis {
            return Err(Refus::État);
        }
        self.eis = true;
        Ok(())
    }

    /// `Enable` : session démarrée et EIS pris (la spec veut ConnectToEIS
    /// avant Enable : sans lui, les évènements n'iraient nulle part).
    pub fn permettre(&mut self) -> Result<(), Refus> {
        self.démarrée()?;
        if !self.eis {
            return Err(Refus::État);
        }
        self.permise = true;
        Ok(())
    }

    /// `Disable`, ou `disabled` de Hyprland : plus de capture.
    pub fn interdire(&mut self) {
        self.permise = false;
        self.activation = None;
    }

    /// `activated` de Hyprland : la capture commence (seulement si permise).
    pub fn capturer(&mut self, activation: u32) -> bool {
        if self.étape != Étape::Démarrée || !self.permise {
            return false;
        }
        self.activation = Some(activation);
        true
    }

    /// `Release` de l'application : l'activation doit être la courante.
    pub fn relâcher(&mut self, activation: u32) -> Result<(), Refus> {
        self.démarrée()?;
        if self.activation != Some(activation) {
            return Err(Refus::Activation);
        }
        self.activation = None;
        Ok(())
    }

    /// `deactivated` de Hyprland (relâche, touche de sortie) : rend
    /// l'activation qui finit, s'il y en avait une.
    pub fn relâchée(&mut self) -> Option<u32> {
        self.activation.take()
    }

    pub fn fermer(&mut self) {
        self.interdire();
        self.étape = Étape::Fermée;
    }
}

/// Une zone : un écran, en coordonnées logiques (celles de Hyprland).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    pub x: i32,
    pub y: i32,
    pub largeur: i32,
    pub hauteur: i32,
}

/// Les zones de `hyprctl monitors -j` : un écran allumé chacune, dans
/// l'ordre de Hyprland, taille divisée par l'échelle et côtés échangés s'il
/// est tourné (comme [`crate::portal_fenetre::écran_de`]).
pub fn zones(monitors: &Json) -> Vec<Zone> {
    let Some(liste) = monitors.as_array() else {
        return Vec::new();
    };
    liste
        .iter()
        .filter(|m| !m["disabled"].as_bool().unwrap_or(false))
        .filter_map(|m| m["id"].as_i64())
        .filter_map(|id| crate::portal_fenetre::écran_de(monitors, id))
        .filter(|g| g.largeur > 0 && g.hauteur > 0)
        .map(|g| Zone {
            x: g.x,
            y: g.y,
            largeur: g.largeur,
            hauteur: g.hauteur,
        })
        .collect()
}

/// L'ensemble des zones et son numéro (`zone_set`) : il change chaque fois
/// que les écrans changent, et une barrière posée sur un ancien numéro est
/// refusée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ensemble {
    pub numéro: u32,
    pub zones: Vec<Zone>,
}

impl Ensemble {
    pub fn nouveau(zones: Vec<Zone>) -> Self {
        Ensemble { numéro: 1, zones }
    }

    /// De nouvelles zones lues : `true` si elles diffèrent (numéro suivant,
    /// `ZonesChanged` à émettre pour chaque session).
    pub fn changer(&mut self, zones: Vec<Zone>) -> bool {
        if zones == self.zones {
            return false;
        }
        self.zones = zones;
        self.numéro = self.numéro.wrapping_add(1).max(1);
        true
    }

    /// Les résultats de `GetZones` : `zones` (`a(uuii)` : largeur, hauteur,
    /// x, y) et `zone_set`.
    pub fn résultats(&self) -> HashMap<String, OwnedValue> {
        let zones: Vec<(u32, u32, i32, i32)> = self
            .zones
            .iter()
            .map(|z| (z.largeur as u32, z.hauteur as u32, z.x, z.y))
            .collect();
        let mut r = HashMap::new();
        if let Ok(v) = OwnedValue::try_from(Value::from(zones)) {
            r.insert("zones".to_string(), v);
        }
        r.insert("zone_set".to_string(), OwnedValue::from(self.numéro));
        r
    }
}

fn chevauchent(a1: i32, a2: i32, b1: i32, b2: i32) -> bool {
    a1.max(b1) <= a2.min(b2)
}

/// Une barrière verticale en `x`, de `y1` à `y2` (inclus) : chaque morceau
/// doit border un écran d'un seul côté (bord extérieur de l'ensemble).
fn bord_vertical(zones: &[Zone], x: i32, y1: i32, y2: i32) -> bool {
    let mut points = BTreeSet::from([y1, y2 + 1]);
    for z in zones {
        let (haut, bas) = (z.y, z.y + z.hauteur - 1);
        if chevauchent(y1, y2, haut, bas) && (x == z.x || x == z.x + z.largeur) {
            points.insert(y1.max(haut));
            points.insert(y2.min(bas) + 1);
        }
    }
    let points: Vec<i32> = points.into_iter().collect();
    points.windows(2).all(|p| {
        let (début, fin) = (p[0], p[1] - 1);
        if début > fin {
            return true;
        }
        let mut à_gauche = false;
        let mut à_droite = false;
        for z in zones {
            let (haut, bas) = (z.y, z.y + z.hauteur - 1);
            if !chevauchent(début, fin, haut, bas) || !(haut..=bas).contains(&début) {
                continue;
            }
            à_gauche |= x == z.x + z.largeur;
            à_droite |= x == z.x;
        }
        à_gauche != à_droite
    })
}

/// Une barrière horizontale en `y`, de `x1` à `x2` (inclus) : même règle.
fn bord_horizontal(zones: &[Zone], y: i32, x1: i32, x2: i32) -> bool {
    let tournées: Vec<Zone> = zones
        .iter()
        .map(|z| Zone {
            x: z.y,
            y: z.x,
            largeur: z.hauteur,
            hauteur: z.largeur,
        })
        .collect();
    bord_vertical(&tournées, y, x1, x2)
}

/// Une barrière que Hyprland acceptera : droite (verticale ou horizontale),
/// non nulle, en coordonnées positives (Hyprland les prend en `uint`), sur
/// un bord extérieur de l'ensemble des écrans. Règle de xdph 1.5.0
/// (`isBarrierValid`), que Hyprland applique aussi : une barrière refusée
/// par lui coupe le client.
pub fn barrière_valide(zones: &[Zone], (x1, y1, x2, y2): (i32, i32, i32, i32)) -> bool {
    if zones.is_empty() || x1.min(y1).min(x2).min(y2) < 0 {
        return false;
    }
    if (x1 != x2 && y1 != y2) || (x1 == x2 && y1 == y2) {
        return false;
    }
    let (x1, x2) = (x1.min(x2), x1.max(x2));
    let (y1, y2) = (y1.min(y2), y1.max(y2));
    if x1 == x2 {
        bord_vertical(zones, x1, y1, y2)
    } else {
        bord_horizontal(zones, y1, x1, x2)
    }
}

/// Une barrière demandée par l'application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Barrière {
    /// Son identifiant chez l'application (non nul).
    pub id: u32,
    pub position: (i32, i32, i32, i32),
}

fn position(v: &OwnedValue) -> Option<(i32, i32, i32, i32)> {
    let Value::Structure(s) = &**v else {
        return None;
    };
    let [Value::I32(a), Value::I32(b), Value::I32(c), Value::I32(d)] = s.fields() else {
        return None;
    };
    Some((*a, *b, *c, *d))
}

/// Ce que `SetPointerBarriers` fait des barrières : celles à poser chez
/// Hyprland (identifiant interne, barrière) et les identifiants refusés
/// (`failed_barriers`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pose {
    pub posées: Vec<(u32, Barrière)>,
    pub refusées: Vec<u32>,
}

impl Pose {
    /// La table identifiant interne → identifiant de l'application.
    pub fn correspondance(&self) -> HashMap<u32, u32> {
        self.posées.iter().map(|(i, b)| (*i, b.id)).collect()
    }
}

/// Juge les barrières de `SetPointerBarriers` (`aa{sv}` : `barrier_id`,
/// `position` `(iiii)`) pour l'ensemble `numéro_demandé` : un ancien
/// ensemble les refuse toutes ; un identifiant nul, une position absente ou
/// mal formée, une barrière invalide sont refusés. Les posées reçoivent un
/// identifiant interne unique (l'application peut répéter les siens), tiré
/// de `prochain` (jamais 0).
pub fn poser(
    ensemble: &Ensemble,
    numéro_demandé: u32,
    barrières: &[HashMap<String, OwnedValue>],
    prochain: &mut u32,
) -> Pose {
    let mut pose = Pose::default();
    for b in barrières {
        let Some(id) = entier(b, "barrier_id") else {
            continue;
        };
        let pos = b.get("position").and_then(position);
        match pos {
            Some(p) if id != 0 && numéro_demandé == ensemble.numéro => {
                if barrière_valide(&ensemble.zones, p) {
                    if *prochain == 0 {
                        *prochain = 1;
                    }
                    pose.posées.push((*prochain, Barrière { id, position: p }));
                    *prochain = prochain.wrapping_add(1);
                } else {
                    pose.refusées.push(id);
                }
            }
            _ => pose.refusées.push(id),
        }
    }
    pose
}

/// Les résultats de `SetPointerBarriers`.
pub fn résultats_barrières(pose: &Pose) -> HashMap<String, OwnedValue> {
    HashMap::from([(
        "failed_barriers".to_string(),
        OwnedValue::try_from(Value::from(pose.refusées.clone()))
            .unwrap_or_else(|_| OwnedValue::from(0u32)),
    )])
}

/// Les options d'`Activated` : `activation_id`, `cursor_position`,
/// `barrier_id` (celui de l'application ; 0 si la barrière n'est pas
/// connue, comme le veut la spec).
pub fn options_activation(
    activation: u32,
    (x, y): (f64, f64),
    interne: u32,
    correspondance: &HashMap<u32, u32>,
) -> HashMap<String, OwnedValue> {
    let mut o = HashMap::from([
        ("activation_id".to_string(), OwnedValue::from(activation)),
        (
            "barrier_id".to_string(),
            OwnedValue::from(correspondance.get(&interne).copied().unwrap_or(0)),
        ),
    ]);
    if let Ok(v) = OwnedValue::try_from(Value::from((x, y))) {
        o.insert("cursor_position".to_string(), v);
    }
    o
}

/// Les options de `Deactivated`.
pub fn options_relâche(activation: u32) -> HashMap<String, OwnedValue> {
    HashMap::from([("activation_id".to_string(), OwnedValue::from(activation))])
}

/// Les options de `Release` : `activation_id` (requis) et `cursor_position`
/// (où remettre le pointeur ; `(-1, -1)` : le laisser).
pub fn lire_relâche(options: &HashMap<String, OwnedValue>) -> Option<(u32, (f64, f64))> {
    let id = entier(options, "activation_id")?;
    let pos = options
        .get("cursor_position")
        .and_then(|v| {
            let Value::Structure(s) = &**v else {
                return None;
            };
            let [Value::F64(x), Value::F64(y)] = s.fields() else {
                return None;
            };
            Some((*x, *y))
        })
        .unwrap_or((-1.0, -1.0));
    Some((id, pos))
}

/// Les données de reprise de hyprdesk : `("hyprdesk", 1, <{capabilities}>)`.
pub fn reprise(capacités: u32) -> Option<OwnedValue> {
    let données: HashMap<String, Value<'_>> =
        HashMap::from([("capabilities".to_string(), Value::from(capacités))]);
    let s = StructureBuilder::new()
        .add_field(ÉMETTEUR)
        .add_field(VERSION_REPRISE)
        .append_field(Value::Value(Box::new(Value::from(données))))
        .build()
        .ok()?;
    OwnedValue::try_from(Value::Structure(s)).ok()
}

/// Lit `restore_data` de `Start` : seulement celles de hyprdesk, de cette
/// version ; les capacités réduites aux disponibles. Autre chose : `None`
/// (la carte est montrée normalement, comme le veut la spec).
pub fn lire_reprise(options: &HashMap<String, OwnedValue>) -> Option<u32> {
    let v = options.get("restore_data")?;
    let Value::Structure(s) = &**v else {
        return None;
    };
    let [Value::Str(émetteur), Value::U32(version), données] = s.fields() else {
        return None;
    };
    if émetteur.as_str() != ÉMETTEUR || *version != VERSION_REPRISE {
        return None;
    }
    let données = match données {
        Value::Value(d) => d.as_ref(),
        d => d,
    };
    let Value::Dict(d) = données else {
        return None;
    };
    let props: HashMap<String, OwnedValue> = HashMap::try_from(d.try_clone().ok()?).ok()?;
    let c = entier(&props, "capabilities")? & DISPONIBLES;
    (c != 0).then_some(c)
}

/// Un accord retenu couvre-t-il ce qui est demandé ? Toutes les capacités
/// demandées doivent y être : une de plus repose la question.
pub fn reprise_couvre(retenues: u32, demandées: u32) -> bool {
    demandées != 0 && demandées & !retenues == 0
}

/// Les résultats de `Start` : `capabilities`, et `restore_data` si la
/// session est retenue.
pub fn résultats(accordées: u32, persistance: u32) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::from([("capabilities".to_string(), OwnedValue::from(accordées))]);
    if persistance != SANS_REPRISE
        && let Some(d) = reprise(accordées)
    {
        r.insert("restore_data".to_string(), d);
    }
    r
}

/// Les capacités d'un masque, dans l'ordre de la carte.
pub fn liste(capacités: u32) -> Vec<u32> {
    [CLAVIER, POINTEUR, TACTILE]
        .into_iter()
        .filter(|c| capacités & c != 0)
        .collect()
}

/// Largeur de la carte (logique).
pub const LARGEUR: u32 = 480;

/// La taille de la carte : tête, explication, une case par capacité
/// demandée, la ligne de la touche de sortie, le choix de retenir, les
/// boutons.
pub fn taille(capacités: u32, retenable: bool) -> (u32, u32) {
    let n = liste(capacités).len().max(1) as u32;
    let mut h = 220 + 44 * n;
    if retenable {
        h += 36;
    }
    (LARGEUR, h)
}

/// Résumé pour le journal : application, capacités, état.
pub fn résumé(s: &Session) -> String {
    let noms: Vec<&str> = liste(if s.accordées != 0 {
        s.accordées
    } else {
        s.demandées
    })
    .into_iter()
    .map(|c| match c {
        CLAVIER => "clavier",
        POINTEUR => "pointeur",
        _ => "tactile",
    })
    .collect();
    let état = match (s.étape, s.permise, s.activation) {
        (Étape::Créée, _, _) => "en attente",
        (Étape::Fermée, _, _) => "fermée",
        (_, _, Some(_)) => "capture en cours",
        (_, true, None) => "prête",
        (_, false, None) => "démarrée",
    };
    format!(
        "{} : {} ({état})",
        if s.app_id.is_empty() { "?" } else { &s.app_id },
        noms.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    fn opts(kv: &[(&str, Value<'_>)]) -> HashMap<String, OwnedValue> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), ov(v.try_clone().unwrap())))
            .collect()
    }

    fn barrière(id: u32, p: (i32, i32, i32, i32)) -> HashMap<String, OwnedValue> {
        opts(&[("barrier_id", Value::U32(id)), ("position", Value::from(p))])
    }

    /// La disposition du poste : DP-1 2560×1440 à 0,0 ; HDMI-A-1 2560×720 à
    /// l'échelle 1,6 (1600×450) à 960,1440 ; DP-2 2560×1440 tourné d'un
    /// quart (1440×2560) à 2560,0.
    fn poste() -> Json {
        json!([
            {"id": 0, "name": "DP-1", "x": 0, "y": 0, "width": 2560, "height": 1440,
             "scale": 1.0, "transform": 0, "disabled": false},
            {"id": 1, "name": "HDMI-A-1", "x": 960, "y": 1440, "width": 2560, "height": 720,
             "scale": 1.6, "transform": 0, "disabled": false},
            {"id": 2, "name": "DP-2", "x": 2560, "y": 0, "width": 2560, "height": 1440,
             "scale": 1.0, "transform": 1, "disabled": false},
            {"id": 3, "name": "HDMI-A-2", "x": 9000, "y": 0, "width": 1920, "height": 1080,
             "scale": 1.0, "transform": 0, "disabled": true}
        ])
    }

    #[test]
    fn capacités_requises_et_réduites() {
        assert_eq!(capacités_demandées(&HashMap::new()), None);
        assert_eq!(
            capacités_demandées(&opts(&[("capabilities", Value::U32(7))])),
            Some(CLAVIER | POINTEUR)
        );
        assert_eq!(
            capacités_demandées(&opts(&[("capabilities", Value::U32(TACTILE))])),
            None
        );
        assert_eq!(
            capacités_demandées(&opts(&[("capabilities", Value::U32(POINTEUR))])),
            Some(POINTEUR)
        );
        assert_eq!(
            capacités_demandées(&opts(&[("capabilities", Value::from("3"))])),
            None
        );
    }

    #[test]
    fn session_de_bout_en_bout() {
        let mut s = Session::nouvelle("org.deskflow.deskflow");
        // Rien avant Start.
        assert_eq!(s.démarrée(), Err(Refus::État));
        assert_eq!(s.prendre_eis(), Err(Refus::État));
        assert_eq!(
            s.demander(&opts(&[
                ("capabilities", Value::U32(CLAVIER | POINTEUR | TACTILE)),
                ("persist_mode", Value::U32(2)),
            ])),
            Some(CLAVIER | POINTEUR)
        );
        assert_eq!(s.persistance, REPRISE_DURABLE);
        // Start une seule fois.
        assert_eq!(
            s.demander(&opts(&[("capabilities", Value::U32(CLAVIER))])),
            None
        );
        // L'accord ne dépasse pas la demande ; vide, il n'en est pas un.
        assert!(!s.démarrer(TACTILE));
        assert!(s.démarrer(POINTEUR | TACTILE));
        assert_eq!(s.accordées, POINTEUR);
        assert!(!s.démarrer(POINTEUR));
        // Enable veut EIS d'abord.
        assert_eq!(s.permettre(), Err(Refus::État));
        assert_eq!(s.prendre_eis(), Ok(()));
        assert_eq!(s.prendre_eis(), Err(Refus::État));
        // Une activation hors capture permise est ignorée.
        assert!(!s.capturer(5));
        assert_eq!(s.permettre(), Ok(()));
        assert!(s.capturer(7));
        assert_eq!(s.relâcher(6), Err(Refus::Activation));
        assert_eq!(s.relâcher(7), Ok(()));
        assert_eq!(s.relâcher(7), Err(Refus::Activation));
        // La touche de sortie : Hyprland relâche lui-même.
        assert!(s.capturer(9));
        assert_eq!(s.relâchée(), Some(9));
        assert_eq!(s.relâchée(), None);
        s.interdire();
        assert!(!s.capturer(10));
        s.fermer();
        assert_eq!(s.étape, Étape::Fermée);
        assert_eq!(s.démarrée(), Err(Refus::État));
    }

    #[test]
    fn zones_du_poste() {
        let z = zones(&poste());
        assert_eq!(
            z,
            vec![
                Zone {
                    x: 0,
                    y: 0,
                    largeur: 2560,
                    hauteur: 1440
                },
                Zone {
                    x: 960,
                    y: 1440,
                    largeur: 1600,
                    hauteur: 450
                },
                Zone {
                    x: 2560,
                    y: 0,
                    largeur: 1440,
                    hauteur: 2560
                },
            ]
        );
        assert!(zones(&json!({})).is_empty());
    }

    #[test]
    fn barrières_sur_les_bords_extérieurs_seulement() {
        let z = zones(&poste());
        // Bord gauche de DP-1, entier : extérieur.
        assert!(barrière_valide(&z, (0, 0, 0, 1439)));
        // Bord droit de DP-2 : extérieur.
        assert!(barrière_valide(&z, (4000, 0, 4000, 2559)));
        // Points dans l'autre sens : même barrière.
        assert!(barrière_valide(&z, (4000, 2559, 4000, 0)));
        // Entre DP-1 et DP-2 (x = 2560 sur 0..1439) : intérieur.
        assert!(!barrière_valide(&z, (2560, 0, 2560, 1439)));
        // Bord droit de HDMI-A-1 (x = 2560, y 1440..1889) : DP-2 est à
        // droite, intérieur aussi.
        assert!(!barrière_valide(&z, (2560, 1440, 2560, 1889)));
        // Haut de DP-1 et de DP-2 : extérieurs.
        assert!(barrière_valide(&z, (0, 0, 2559, 0)));
        assert!(barrière_valide(&z, (2560, 0, 3999, 0)));
        // Bas de DP-1 au-dessus de HDMI-A-1 (x 960..2559) : intérieur ; à
        // gauche (x 0..959), rien dessous : extérieur.
        assert!(!barrière_valide(&z, (960, 1440, 2559, 1440)));
        assert!(barrière_valide(&z, (0, 1440, 959, 1440)));
        // À cheval : un morceau intérieur suffit à la refuser.
        assert!(!barrière_valide(&z, (0, 1440, 2559, 1440)));
        // Bas de HDMI-A-1 : extérieur.
        assert!(barrière_valide(&z, (960, 1890, 2559, 1890)));
        // Hors de tout écran, en diagonale, nulle, négative : refusées.
        assert!(!barrière_valide(&z, (5000, 0, 5000, 100)));
        assert!(!barrière_valide(&z, (0, 0, 100, 100)));
        assert!(!barrière_valide(&z, (0, 10, 0, 10)));
        assert!(!barrière_valide(&z, (-1, 0, -1, 1439)));
        assert!(!barrière_valide(&[], (0, 0, 0, 1439)));
    }

    #[test]
    fn ensemble_numéroté() {
        let mut e = Ensemble::nouveau(zones(&poste()));
        assert_eq!(e.numéro, 1);
        assert!(!e.changer(zones(&poste())));
        assert_eq!(e.numéro, 1);
        assert!(e.changer(vec![Zone {
            x: 0,
            y: 0,
            largeur: 800,
            hauteur: 600
        }]));
        assert_eq!(e.numéro, 2);
        let r = e.résultats();
        assert_eq!(u32::try_from(&r["zone_set"]).unwrap(), 2);
        let zs: Vec<(u32, u32, i32, i32)> = r["zones"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(zs, vec![(800, 600, 0, 0)]);
        // Le numéro ne revient jamais à 0.
        e.numéro = u32::MAX;
        assert!(e.changer(vec![]));
        assert_eq!(e.numéro, 1);
    }

    #[test]
    fn pose_des_barrières() {
        let e = Ensemble::nouveau(zones(&poste()));
        let mut prochain = 0;
        let pose = poser(
            &e,
            1,
            &[
                barrière(1, (0, 0, 0, 1439)),
                barrière(2, (2560, 0, 2560, 1439)),
                barrière(0, (4000, 0, 4000, 2559)),
                opts(&[("barrier_id", Value::U32(4))]),
                barrière(1, (4000, 0, 4000, 2559)),
                opts(&[("position", Value::from((0i32, 0i32, 0i32, 1439i32)))]),
            ],
            &mut prochain,
        );
        assert_eq!(pose.refusées, vec![2, 0, 4]);
        assert_eq!(
            pose.posées,
            vec![
                (
                    1,
                    Barrière {
                        id: 1,
                        position: (0, 0, 0, 1439)
                    }
                ),
                (
                    2,
                    Barrière {
                        id: 1,
                        position: (4000, 0, 4000, 2559)
                    }
                ),
            ]
        );
        assert_eq!(prochain, 3);
        assert_eq!(pose.correspondance(), HashMap::from([(1, 1), (2, 1)]));
        let r = résultats_barrières(&pose);
        let échouées: Vec<u32> = r["failed_barriers"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(échouées, vec![2, 0, 4]);
        // Ancien ensemble : toutes refusées, rien de posé.
        let pose = poser(&e, 7, &[barrière(1, (0, 0, 0, 1439))], &mut prochain);
        assert!(pose.posées.is_empty());
        assert_eq!(pose.refusées, vec![1]);
    }

    #[test]
    fn activation_et_relâche() {
        let o = options_activation(42, (2561.5, 10.0), 2, &HashMap::from([(2, 7)]));
        assert_eq!(u32::try_from(&o["activation_id"]).unwrap(), 42);
        assert_eq!(u32::try_from(&o["barrier_id"]).unwrap(), 7);
        let p: (f64, f64) = o["cursor_position"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(p, (2561.5, 10.0));
        // Barrière inconnue : 0.
        let o = options_activation(42, (0.0, 0.0), 9, &HashMap::new());
        assert_eq!(u32::try_from(&o["barrier_id"]).unwrap(), 0);
        assert_eq!(
            u32::try_from(&options_relâche(42)["activation_id"]).unwrap(),
            42
        );
        assert_eq!(
            lire_relâche(&opts(&[
                ("activation_id", Value::U32(42)),
                ("cursor_position", Value::from((12.0f64, 34.0f64))),
            ])),
            Some((42, (12.0, 34.0)))
        );
        assert_eq!(
            lire_relâche(&opts(&[("activation_id", Value::U32(3))])),
            Some((3, (-1.0, -1.0)))
        );
        assert_eq!(lire_relâche(&HashMap::new()), None);
    }

    #[test]
    fn reprise_aller_retour() {
        let d = reprise(CLAVIER | POINTEUR).unwrap();
        let o = HashMap::from([("restore_data".to_string(), d)]);
        assert_eq!(lire_reprise(&o), Some(CLAVIER | POINTEUR));
        assert!(reprise_couvre(CLAVIER | POINTEUR, POINTEUR));
        assert!(!reprise_couvre(POINTEUR, CLAVIER | POINTEUR));
        assert!(!reprise_couvre(POINTEUR, 0));
        // Celles d'un autre émetteur ou d'une autre version : ignorées.
        let autre = StructureBuilder::new()
            .add_field("GNOME")
            .add_field(1u32)
            .append_field(Value::Value(Box::new(Value::from(1u32))))
            .build()
            .unwrap();
        let o = HashMap::from([("restore_data".to_string(), ov(Value::Structure(autre)))]);
        assert_eq!(lire_reprise(&o), None);
        // Résultats de Start : reprise seulement si retenue.
        let r = résultats(POINTEUR, SANS_REPRISE);
        assert_eq!(u32::try_from(&r["capabilities"]).unwrap(), POINTEUR);
        assert!(!r.contains_key("restore_data"));
        let r = résultats(POINTEUR, REPRISE_PASSAGÈRE);
        assert_eq!(
            lire_reprise(&HashMap::from([(
                "restore_data".to_string(),
                r["restore_data"].try_clone().unwrap()
            )])),
            Some(POINTEUR)
        );
    }

    #[test]
    fn carte_et_résumé() {
        assert_eq!(taille(CLAVIER | POINTEUR, false), (LARGEUR, 308));
        assert_eq!(taille(POINTEUR, true), (LARGEUR, 300));
        let mut s = Session::nouvelle("org.deskflow.deskflow");
        assert_eq!(
            s.demander(&opts(&[("capabilities", Value::U32(3))])),
            Some(3)
        );
        assert_eq!(
            résumé(&s),
            "org.deskflow.deskflow : clavier, pointeur (en attente)"
        );
        assert!(s.démarrer(POINTEUR));
        assert_eq!(résumé(&s), "org.deskflow.deskflow : pointeur (démarrée)");
        s.prendre_eis().unwrap();
        s.permettre().unwrap();
        assert_eq!(résumé(&s), "org.deskflow.deskflow : pointeur (prête)");
        s.capturer(1);
        assert_eq!(
            résumé(&s),
            "org.deskflow.deskflow : pointeur (capture en cours)"
        );
    }
}
