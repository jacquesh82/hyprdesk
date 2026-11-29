//! Portail RemoteDesktop (FDO.32, MLG-429) : la logique du contrôle à
//! distance qu'une application demande, et que l'utilisateur autorise.
//!
//! `org.freedesktop.impl.portal.RemoteDesktop` (xdg-desktop-portal 1.22,
//! fichier d'interface en version 2) : l'application crée une session
//! (`CreateSession`), dit quels périphériques elle veut piloter
//! (`SelectDevices`, `types` : clavier 1, pointeur 2, écran tactile 4 ;
//! `persist_mode`, `restore_data`), choisit éventuellement un écran à voir
//! (`ScreenCast.SelectSources` sur la même session), puis démarre (`Start`) :
//! la carte de hyprdesk demande l'accord et `Start` rend `devices` (les types
//! accordés), `streams` (l'écran, s'il y en a un) et `restore_data`. Ensuite
//! viennent les gestes (`NotifyPointerMotion`, `NotifyKeyboardKeycode`…), ou
//! un descripteur EIS (`ConnectToEIS`, version 2) par lequel l'application
//! envoie ses évènements elle-même.
//!
//! Décision et mesures : `plans/MLG-429.md`. xdph 1.5.0 ne sert pas cette
//! interface, Hyprland 0.57.2 ne reçoit rien par EIS (il ne s'en sert que
//! pour InputCapture) mais sert le clavier virtuel (`zwp_virtual_keyboard_v1`)
//! et le pointeur virtuel (`zwlr_virtual_pointer_v1`) : le socle injecte par
//! eux. Aucun protocole d'écran tactile virtuel : le tactile n'est pas
//! proposé ([`DISPONIBLES`]).
//!
//! Ce module ne parle pas au bus et n'injecte rien : il lit les options et
//! les gestes, tient l'état d'une session, place un mouvement absolu sur son
//! écran, forme les résultats et les données de reprise, et dit la taille de
//! la carte.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

/// Interface du portail servie par le socle.
pub const REMOTE_DESKTOP: &str = "org.freedesktop.impl.portal.RemoteDesktop";
/// Version publiée sans serveur EIS : 1 (`ConnectToEIS` et le
/// presse-papiers ne sont permis par le frontend qu'à partir de 2). Avec
/// libeis, le socle publie 2 ([`crate::portal_eis::version`]).
pub const VERSION: u32 = 1;

/// Types de périphériques (`types`, `devices`, `AvailableDeviceTypes`).
pub const CLAVIER: u32 = 1;
pub const POINTEUR: u32 = 2;
pub const TACTILE: u32 = 4;
/// Ce que hyprdesk sait injecter sous Hyprland : clavier et pointeur.
pub const DISPONIBLES: u32 = CLAVIER | POINTEUR;

/// Réponses d'une demande.
pub const ACCORDÉ: u32 = 0;
pub const REFUSÉ: u32 = 1;
pub const AUTRE: u32 = 2;

/// Émetteur et version des données de reprise de hyprdesk (`restore_data`
/// est `(suv)` : émetteur, version, données propres).
pub const ÉMETTEUR: &str = "hyprdesk";
pub const VERSION_REPRISE: u32 = 1;

/// `persist_mode` : ne pas retenir, le temps que l'application tourne,
/// jusqu'au retrait.
pub const SANS_REPRISE: u32 = 0;
pub const REPRISE_PASSAGÈRE: u32 = 1;
pub const REPRISE_DURABLE: u32 = 2;

fn entier(d: &HashMap<String, OwnedValue>, k: &str) -> Option<u32> {
    d.get(k).and_then(|v| u32::try_from(v).ok())
}

/// Les types demandés par `SelectDevices` : `types` (tous par défaut,
/// comme le dit la spec), réduits à ce que hyprdesk sait injecter.
pub fn types_demandés(options: &HashMap<String, OwnedValue>) -> u32 {
    entier(options, "types").unwrap_or(DISPONIBLES) & DISPONIBLES
}

/// `persist_mode` lu (0 par défaut ; une valeur inconnue vaut 0).
pub fn persistance(options: &HashMap<String, OwnedValue>) -> u32 {
    match entier(options, "persist_mode") {
        Some(m @ (REPRISE_PASSAGÈRE | REPRISE_DURABLE)) => m,
        _ => SANS_REPRISE,
    }
}

/// Où en est une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Étape {
    /// Créée : périphériques et sources se choisissent.
    Choix,
    /// Accordée par la carte : les gestes passent.
    Démarrée,
    /// Fermée (par l'application, par Arrêter, refusée).
    Fermée,
}

/// Pourquoi un appel est refusé (message renvoyé à l'application).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    /// L'appel n'est pas à sa place (déjà fait, après Start, session close).
    État,
    /// Le geste vise un périphérique non accordé, ou passe par EIS.
    NonAccordé,
}

/// L'état d'une session RemoteDesktop au socle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub app_id: String,
    /// Types demandés par `SelectDevices` (`None` : pas encore choisis).
    pub demandés: Option<u32>,
    /// `persist_mode` de `SelectDevices`.
    pub persistance: u32,
    /// Un écran a été choisi (`ScreenCast.SelectSources` sur la session).
    pub sources: bool,
    /// Types accordés par la carte.
    pub accordés: u32,
    /// L'application a pris EIS : les Notify* ne passent plus.
    pub eis: bool,
    pub étape: Étape,
}

impl Session {
    pub fn nouvelle(app_id: &str) -> Self {
        Session {
            app_id: app_id.to_string(),
            demandés: None,
            persistance: SANS_REPRISE,
            sources: false,
            accordés: 0,
            eis: false,
            étape: Étape::Choix,
        }
    }

    /// `SelectDevices` : une seule fois, avant Start.
    pub fn choisir_périphériques(
        &mut self,
        options: &HashMap<String, OwnedValue>,
    ) -> Result<u32, Refus> {
        if self.étape != Étape::Choix || self.demandés.is_some() {
            return Err(Refus::État);
        }
        let t = types_demandés(options);
        self.demandés = Some(t);
        self.persistance = persistance(options);
        Ok(t)
    }

    /// `ScreenCast.SelectSources` sur cette session : une seule fois, avant
    /// Start.
    pub fn choisir_sources(&mut self) -> Result<(), Refus> {
        if self.étape != Étape::Choix || self.sources {
            return Err(Refus::État);
        }
        self.sources = true;
        Ok(())
    }

    /// `ScreenCast.SelectSources` encore possible (sans rien changer) : le
    /// relais le demande avant de passer l'appel à xdph, et ne marque les
    /// sources choisies ([`Session::choisir_sources`]) qu'une fois le choix
    /// fait au sélecteur.
    pub fn sources_possibles(&self) -> bool {
        self.étape == Étape::Choix && !self.sources
    }

    /// Ce que la carte propose : les types demandés (tous les disponibles si
    /// l'application n'a pas appelé `SelectDevices`).
    pub fn proposés(&self) -> u32 {
        self.demandés.unwrap_or(DISPONIBLES)
    }

    /// `Start` permis : session encore au choix.
    pub fn peut_démarrer(&self) -> bool {
        self.étape == Étape::Choix
    }

    /// L'accord de la carte : seuls des types proposés sont retenus. Un
    /// accord vide n'en est pas un : la session reste au choix et `false`
    /// est rendu (la demande se rend refusée).
    pub fn démarrer(&mut self, accordés: u32) -> bool {
        let a = accordés & self.proposés();
        if self.étape != Étape::Choix || a == 0 {
            return false;
        }
        self.accordés = a;
        self.étape = Étape::Démarrée;
        true
    }

    /// `ConnectToEIS` : permis une fois la session démarrée ; ensuite, les
    /// Notify* sont refusés (comme le frontend, `check_notify`).
    pub fn prendre_eis(&mut self) -> Result<(), Refus> {
        if self.étape != Étape::Démarrée || self.eis {
            return Err(Refus::État);
        }
        self.eis = true;
        Ok(())
    }

    /// Un geste reçu par EIS peut-il passer (session démarrée, EIS pris,
    /// type accordé) ?
    pub fn permet_par_eis(&self, g: &Geste) -> Result<(), Refus> {
        if self.étape != Étape::Démarrée || !self.eis {
            return Err(Refus::État);
        }
        if self.accordés & g.type_requis() == 0 {
            return Err(Refus::NonAccordé);
        }
        Ok(())
    }

    /// Le geste peut-il passer ?
    pub fn permet(&self, g: &Geste) -> Result<(), Refus> {
        if self.étape != Étape::Démarrée {
            return Err(Refus::État);
        }
        if self.eis || self.accordés & g.type_requis() == 0 {
            return Err(Refus::NonAccordé);
        }
        Ok(())
    }

    pub fn fermer(&mut self) {
        self.étape = Étape::Fermée;
    }
}

/// Axe d'un défilement (valeurs de `wl_pointer.axis`, celles du portail).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axe {
    Vertical,
    Horizontal,
}

impl Axe {
    pub fn de(axis: u32) -> Option<Axe> {
        match axis {
            0 => Some(Axe::Vertical),
            1 => Some(Axe::Horizontal),
            _ => None,
        }
    }

    /// La valeur Wayland (`wl_pointer.axis`).
    pub fn wayland(self) -> u32 {
        match self {
            Axe::Vertical => 0,
            Axe::Horizontal => 1,
        }
    }
}

/// Distance d'un cran de molette, en unités de surface (celle de libinput
/// et de wlroots pour un cran).
pub const DISTANCE_CRAN: f64 = 15.0;

/// Un geste reçu par les Notify*.
#[derive(Debug, Clone, PartialEq)]
pub enum Geste {
    /// Mouvement relatif (`NotifyPointerMotion`).
    Mouvement { dx: f64, dy: f64 },
    /// Mouvement absolu dans un flux (`NotifyPointerMotionAbsolute`).
    Absolu { flux: u32, x: f64, y: f64 },
    /// Bouton (code evdev, `BTN_LEFT` = 0x110).
    Bouton { code: u32, appuyé: bool },
    /// Défilement continu ; `fin` : `finish` (le défilement s'arrête).
    Défilement { dx: f64, dy: f64, fin: bool },
    /// Crans de molette (`NotifyPointerAxisDiscrete`).
    Cran { axe: Axe, pas: i32 },
    /// Touche (code evdev, sans le décalage de 8 de xkb).
    Touche { code: u32, appuyé: bool },
    /// Symbole xkb (`NotifyKeyboardKeysym`) : à retrouver dans la keymap.
    Symbole { keysym: u32, appuyé: bool },
}

impl Geste {
    /// Le type de périphérique que le geste demande.
    pub fn type_requis(&self) -> u32 {
        match self {
            Geste::Touche { .. } | Geste::Symbole { .. } => CLAVIER,
            _ => POINTEUR,
        }
    }
}

/// `state` d'un bouton ou d'une touche : 0 relâché, 1 appuyé.
pub fn appuyé(state: u32) -> Option<bool> {
    match state {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn fini(v: f64) -> bool {
    v.is_finite()
}

pub fn mouvement(dx: f64, dy: f64) -> Option<Geste> {
    (fini(dx) && fini(dy)).then_some(Geste::Mouvement { dx, dy })
}

pub fn absolu(flux: u32, x: f64, y: f64) -> Option<Geste> {
    (fini(x) && fini(y)).then_some(Geste::Absolu { flux, x, y })
}

/// Bouton evdev : de `BTN_MISC` (0x100) à `BTN_GEAR_UP` (0x151), les seuls
/// qu'un pointeur porte ; un code négatif ou d'une autre famille est refusé.
pub fn bouton(button: i32, state: u32) -> Option<Geste> {
    let code = u32::try_from(button).ok()?;
    if !(0x100..=0x151).contains(&code) {
        return None;
    }
    Some(Geste::Bouton {
        code,
        appuyé: appuyé(state)?,
    })
}

pub fn défilement(options: &HashMap<String, OwnedValue>, dx: f64, dy: f64) -> Option<Geste> {
    if !(fini(dx) && fini(dy)) {
        return None;
    }
    let fin = options
        .get("finish")
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false);
    Some(Geste::Défilement { dx, dy, fin })
}

pub fn cran(axis: u32, steps: i32) -> Option<Geste> {
    Some(Geste::Cran {
        axe: Axe::de(axis)?,
        pas: steps,
    })
}

/// Touche evdev : de 1 (`KEY_ESC`) à 0x2ff (`KEY_MAX`) ; les codes de
/// boutons (0x100 à 0x151) ne sont pas des touches.
pub fn touche(keycode: i32, state: u32) -> Option<Geste> {
    let code = u32::try_from(keycode).ok()?;
    if code == 0 || code > 0x2ff || (0x100..=0x151).contains(&code) {
        return None;
    }
    Some(Geste::Touche {
        code,
        appuyé: appuyé(state)?,
    })
}

pub fn symbole(keysym: i32, state: u32) -> Option<Geste> {
    let keysym = u32::try_from(keysym).ok().filter(|k| *k != 0)?;
    Some(Geste::Symbole {
        keysym,
        appuyé: appuyé(state)?,
    })
}

/// Valeur continue d'un défilement de `pas` crans.
pub fn valeur_crans(pas: i32) -> f64 {
    pas as f64 * DISTANCE_CRAN
}

/// Un flux rendu par `Start` (de xdph, à travers le relais).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flux {
    /// Le nœud PipeWire : ce que `NotifyPointerMotionAbsolute` nomme.
    pub id: u32,
    /// Taille du flux : l'espace des coordonnées absolues.
    pub taille: (i32, i32),
    /// `source_type` : 1 écran, 2 fenêtre, 4 virtuel (une zone chez xdph).
    pub source: u32,
    /// `mapping_id` : l'écran Hyprland d'un flux d'écran.
    pub écran: Option<String>,
}

/// Lit les flux de `streams` (`a(ua{sv})`).
pub fn flux_de(streams: &Value<'_>) -> Vec<Flux> {
    let streams = match streams {
        Value::Value(v) => v.as_ref(),
        v => v,
    };
    let Value::Array(a) = streams else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|s| {
            let Value::Structure(s) = s else {
                return None;
            };
            let [Value::U32(id), Value::Dict(d)] = s.fields() else {
                return None;
            };
            let props: HashMap<String, OwnedValue> = HashMap::try_from(d.try_clone().ok()?).ok()?;
            let taille = match props.get("size").map(|v| &**v) {
                Some(Value::Structure(t)) => match t.fields() {
                    [Value::I32(l), Value::I32(h)] => (*l, *h),
                    _ => (0, 0),
                },
                _ => (0, 0),
            };
            Some(Flux {
                id: *id,
                taille,
                source: entier(&props, "source_type").unwrap_or(0),
                écran: props
                    .get("mapping_id")
                    .and_then(|v| <&str>::try_from(v).ok())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            })
        })
        .collect()
}

/// Un mouvement absolu placé : l'écran Hyprland, la position bornée et
/// l'étendue (celle du flux, que le pointeur virtuel ramène à l'écran).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub écran: String,
    pub x: u32,
    pub y: u32,
    pub largeur: u32,
    pub hauteur: u32,
}

/// Place un mouvement absolu : seulement dans un flux d'écran connu (une
/// fenêtre ou une zone n'ont pas d'écran fixe : refusé), position bornée au
/// flux.
pub fn placer(flux: &[Flux], id: u32, x: f64, y: f64) -> Option<Placement> {
    let f = flux.iter().find(|f| f.id == id)?;
    let écran = f.écran.clone().filter(|_| f.source == 1)?;
    let (l, h) = f.taille;
    if l <= 0 || h <= 0 || !fini(x) || !fini(y) {
        return None;
    }
    let borne = |v: f64, max: i32| v.floor().clamp(0.0, (max - 1) as f64) as u32;
    Some(Placement {
        écran,
        x: borne(x, l),
        y: borne(y, h),
        largeur: l as u32,
        hauteur: h as u32,
    })
}

/// Ce qu'une session retenue garde : les types accordés, et les données de
/// reprise de l'écran rendues par xdph (`(suv)`, telles quelles).
#[derive(Debug, Clone, PartialEq)]
pub struct Reprise {
    pub types: u32,
    pub écran: Option<OwnedValue>,
}

/// Les données de reprise de hyprdesk : `("hyprdesk", 1, <{types, ecran}>)`.
pub fn reprise(r: &Reprise) -> Option<OwnedValue> {
    let mut données: HashMap<String, Value<'_>> =
        HashMap::from([("types".to_string(), Value::from(r.types))]);
    if let Some(é) = &r.écran {
        données.insert("ecran".to_string(), Value::try_from(é).ok()?);
    }
    let s = StructureBuilder::new()
        .add_field(ÉMETTEUR)
        .add_field(VERSION_REPRISE)
        .append_field(Value::Value(Box::new(Value::from(données))))
        .build()
        .ok()?;
    OwnedValue::try_from(Value::Structure(s)).ok()
}

/// Lit `restore_data` de `SelectDevices` : seulement celles de hyprdesk, de
/// cette version ; les types réduits aux disponibles. Autre chose : `None`
/// (la carte est montrée normalement, comme le veut la spec).
pub fn lire_reprise(options: &HashMap<String, OwnedValue>) -> Option<Reprise> {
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
    let types = entier(&props, "types")? & DISPONIBLES;
    if types == 0 {
        return None;
    }
    let écran = props.get("ecran").and_then(|v| v.try_clone().ok());
    Some(Reprise { types, écran })
}

/// Un accord retenu couvre-t-il ce qui est demandé ? Tous les types
/// proposés doivent y être : un type de plus repose la question.
pub fn reprise_couvre(r: &Reprise, proposés: u32) -> bool {
    proposés != 0 && proposés & !r.types == 0
}

/// Les options de `ScreenCast.SelectSources` d'une session RemoteDesktop,
/// telles que le relais les passe à xdph : la reprise de l'écran se règle
/// à `SelectDevices` (le frontend refuse `persist_mode` à SelectSources sur
/// une telle session), donc `persist_mode` est celui de la session et
/// `restore_data` celui de xdph, imbriqué dans la reprise de hyprdesk.
pub fn options_sources(
    options: &HashMap<String, OwnedValue>,
    persistance: u32,
    écran: Option<&OwnedValue>,
) -> HashMap<String, OwnedValue> {
    let mut o: HashMap<String, OwnedValue> = options
        .iter()
        .filter(|(k, _)| k.as_str() != "persist_mode" && k.as_str() != "restore_data")
        .filter_map(|(k, v)| Some((k.clone(), v.try_clone().ok()?)))
        .collect();
    if persistance != SANS_REPRISE {
        o.insert("persist_mode".to_string(), OwnedValue::from(persistance));
        if let Some(é) = écran.and_then(|é| é.try_clone().ok()) {
            o.insert("restore_data".to_string(), é);
        }
    }
    o
}

/// L'écran que montre la session, pour la carte : celui du premier flux
/// d'écran (`mapping_id`).
pub fn nom_écran(flux: &[Flux]) -> Option<String> {
    flux.iter()
        .find(|f| f.source == 1)
        .and_then(|f| f.écran.clone())
}

/// Les résultats de `Start` : `devices`, `streams` (ceux de xdph, s'il y a
/// un écran), `restore_data` si la session est retenue.
pub fn résultats(
    accordés: u32,
    streams: Option<&OwnedValue>,
    reprise: Option<OwnedValue>,
) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::from([("devices".to_string(), OwnedValue::from(accordés))]);
    if let Some(s) = streams.and_then(|s| s.try_clone().ok()) {
        r.insert("streams".to_string(), s);
    }
    if let Some(d) = reprise {
        r.insert("restore_data".to_string(), d);
    }
    r
}

/// Les types d'un masque, dans l'ordre de la carte.
pub fn liste(types: u32) -> Vec<u32> {
    [CLAVIER, POINTEUR, TACTILE]
        .into_iter()
        .filter(|t| types & t != 0)
        .collect()
}

/// Largeur de la carte (logique).
pub const LARGEUR: u32 = 480;

/// La taille de la carte : tête, avertissement, une case par type proposé,
/// la ligne de l'écran partagé, le choix de retenir, les boutons.
pub fn taille(types: u32, écran: bool, retenable: bool) -> (u32, u32) {
    let n = liste(types).len().max(1) as u32;
    let mut h = 176 + 44 * n;
    if écran {
        h += 44;
    }
    if retenable {
        h += 36;
    }
    (LARGEUR, h)
}

/// Résumé pour le journal : application, types, écran.
pub fn résumé(s: &Session) -> String {
    let noms: Vec<&str> = liste(s.proposés())
        .into_iter()
        .map(|t| match t {
            CLAVIER => "clavier",
            POINTEUR => "pointeur",
            _ => "tactile",
        })
        .collect();
    format!(
        "{} : {}{}",
        if s.app_id.is_empty() { "?" } else { &s.app_id },
        noms.join(", "),
        if s.sources { ", écran" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    fn opts(kv: &[(&str, Value<'_>)]) -> HashMap<String, OwnedValue> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), ov(v.try_clone().unwrap())))
            .collect()
    }

    #[test]
    fn types_par_défaut_et_masqués() {
        assert_eq!(types_demandés(&HashMap::new()), CLAVIER | POINTEUR);
        assert_eq!(
            types_demandés(&opts(&[("types", Value::U32(7))])),
            CLAVIER | POINTEUR
        );
        assert_eq!(types_demandés(&opts(&[("types", Value::U32(TACTILE))])), 0);
        assert_eq!(
            types_demandés(&opts(&[("types", Value::U32(POINTEUR))])),
            POINTEUR
        );
        // Mauvais type : la valeur par défaut.
        assert_eq!(
            types_demandés(&opts(&[("types", Value::from("1"))])),
            DISPONIBLES
        );
    }

    #[test]
    fn persistance_lue() {
        assert_eq!(persistance(&HashMap::new()), SANS_REPRISE);
        assert_eq!(
            persistance(&opts(&[("persist_mode", Value::U32(2))])),
            REPRISE_DURABLE
        );
        assert_eq!(
            persistance(&opts(&[("persist_mode", Value::U32(1))])),
            REPRISE_PASSAGÈRE
        );
        assert_eq!(
            persistance(&opts(&[("persist_mode", Value::U32(9))])),
            SANS_REPRISE
        );
    }

    #[test]
    fn session_choisit_une_seule_fois_avant_start() {
        let mut s = Session::nouvelle("org.example.Distant");
        assert_eq!(s.proposés(), DISPONIBLES);
        assert_eq!(
            s.choisir_périphériques(&opts(&[("types", Value::U32(CLAVIER))])),
            Ok(CLAVIER)
        );
        assert_eq!(s.choisir_périphériques(&HashMap::new()), Err(Refus::État));
        assert_eq!(s.choisir_sources(), Ok(()));
        assert_eq!(s.choisir_sources(), Err(Refus::État));
        assert!(s.peut_démarrer());
        // L'accord ne peut dépasser ce qui a été demandé.
        assert!(s.démarrer(CLAVIER | POINTEUR));
        assert_eq!(s.accordés, CLAVIER);
        assert!(!s.peut_démarrer());
        assert!(!s.démarrer(CLAVIER));
        let mut s2 = Session::nouvelle("x");
        s2.démarrer(CLAVIER);
        assert_eq!(s2.choisir_périphériques(&HashMap::new()), Err(Refus::État));
        assert_eq!(s2.choisir_sources(), Err(Refus::État));
    }

    #[test]
    fn accord_vide_refusé() {
        let mut s = Session::nouvelle("x");
        s.choisir_périphériques(&opts(&[("types", Value::U32(POINTEUR))]))
            .unwrap();
        assert!(!s.démarrer(CLAVIER));
        assert_eq!(s.étape, Étape::Choix);
        assert!(!s.démarrer(0));
    }

    #[test]
    fn gestes_permis_selon_l_accord() {
        let mut s = Session::nouvelle("x");
        let t = touche(30, 1).unwrap();
        let m = mouvement(1.0, -2.0).unwrap();
        assert_eq!(s.permet(&t), Err(Refus::État));
        s.choisir_périphériques(&opts(&[("types", Value::U32(POINTEUR))]))
            .unwrap();
        s.démarrer(POINTEUR);
        assert_eq!(s.permet(&m), Ok(()));
        assert_eq!(s.permet(&t), Err(Refus::NonAccordé));
        assert_eq!(s.permet(&symbole(0x61, 1).unwrap()), Err(Refus::NonAccordé));
        // Sans EIS pris, rien ne passe par EIS.
        assert_eq!(s.permet_par_eis(&m), Err(Refus::État));
        // EIS pris : plus de Notify*.
        assert_eq!(s.prendre_eis(), Ok(()));
        assert_eq!(s.prendre_eis(), Err(Refus::État));
        assert_eq!(s.permet(&m), Err(Refus::NonAccordé));
        // Par EIS : ce qui est accordé seulement.
        assert_eq!(s.permet_par_eis(&m), Ok(()));
        assert_eq!(s.permet_par_eis(&t), Err(Refus::NonAccordé));
        s.fermer();
        assert_eq!(s.permet(&m), Err(Refus::État));
        assert_eq!(s.permet_par_eis(&m), Err(Refus::État));
        assert_eq!(Session::nouvelle("y").prendre_eis(), Err(Refus::État));
    }

    #[test]
    fn lecture_des_gestes() {
        assert_eq!(
            bouton(0x110, 1),
            Some(Geste::Bouton {
                code: 0x110,
                appuyé: true
            })
        );
        assert_eq!(
            bouton(0x111, 0),
            Some(Geste::Bouton {
                code: 0x111,
                appuyé: false
            })
        );
        assert_eq!(bouton(0x110, 2), None);
        assert_eq!(bouton(-1, 1), None);
        assert_eq!(bouton(30, 1), None);
        assert_eq!(
            touche(30, 1),
            Some(Geste::Touche {
                code: 30,
                appuyé: true
            })
        );
        assert_eq!(touche(0, 1), None);
        assert_eq!(touche(0x110, 1), None);
        assert_eq!(touche(0x300, 1), None);
        assert_eq!(touche(-5, 0), None);
        assert_eq!(symbole(0, 1), None);
        assert_eq!(
            symbole(0xff0d, 0),
            Some(Geste::Symbole {
                keysym: 0xff0d,
                appuyé: false
            })
        );
        assert_eq!(mouvement(f64::NAN, 0.0), None);
        assert_eq!(absolu(3, 1.0, f64::INFINITY), None);
        assert_eq!(
            cran(0, -2),
            Some(Geste::Cran {
                axe: Axe::Vertical,
                pas: -2
            })
        );
        assert_eq!(
            cran(1, 1),
            Some(Geste::Cran {
                axe: Axe::Horizontal,
                pas: 1
            })
        );
        assert_eq!(cran(2, 1), None);
        assert_eq!(Axe::Horizontal.wayland(), 1);
        assert_eq!(valeur_crans(-2), -30.0);
        assert_eq!(
            défilement(&opts(&[("finish", Value::Bool(true))]), 0.0, 4.5),
            Some(Geste::Défilement {
                dx: 0.0,
                dy: 4.5,
                fin: true
            })
        );
        assert_eq!(
            défilement(&HashMap::new(), 1.0, 0.0),
            Some(Geste::Défilement {
                dx: 1.0,
                dy: 0.0,
                fin: false
            })
        );
        assert_eq!(touche(30, 1).unwrap().type_requis(), CLAVIER);
        assert_eq!(cran(0, 1).unwrap().type_requis(), POINTEUR);
    }

    /// `streams` comme xdph 1.5.0 les rend (`Screencopy.cpp::onStart`) :
    /// `position` (0, 0), `size` en pixels du tampon, `source_type`,
    /// `mapping_id` pour un écran.
    /// Un flux d'essai : nœud, `source_type`, taille, écran.
    type FluxEssai<'a> = (u32, u32, (i32, i32), Option<&'a str>);

    fn streams(v: &[FluxEssai<'_>]) -> OwnedValue {
        let a: Vec<(u32, HashMap<String, Value>)> = v
            .iter()
            .map(|(id, source, (l, h), écran)| {
                let mut d: HashMap<String, Value> = HashMap::from([
                    ("position".to_string(), Value::from((0i32, 0i32))),
                    ("size".to_string(), Value::from((*l, *h))),
                    ("source_type".to_string(), Value::U32(*source)),
                ]);
                if let Some(é) = écran {
                    d.insert("mapping_id".to_string(), Value::from(*é));
                }
                (*id, d)
            })
            .collect();
        ov(Value::from(a))
    }

    #[test]
    fn flux_lus_et_mouvement_placé() {
        let s = streams(&[
            (57, 1, (3840, 2160), Some("DP-1")),
            (61, 2, (800, 600), None),
        ]);
        assert_eq!(s.value_signature().to_string(), "a(ua{sv})");
        let f = flux_de(&s);
        assert_eq!(f.len(), 2);
        assert_eq!(
            f[0],
            Flux {
                id: 57,
                taille: (3840, 2160),
                source: 1,
                écran: Some("DP-1".into())
            }
        );
        assert_eq!(f[1].écran, None);
        assert_eq!(
            placer(&f, 57, 100.6, 2000.0),
            Some(Placement {
                écran: "DP-1".into(),
                x: 100,
                y: 2000,
                largeur: 3840,
                hauteur: 2160
            })
        );
        // Bornes du flux.
        let p = placer(&f, 57, -10.0, 99999.0).unwrap();
        assert_eq!((p.x, p.y), (0, 2159));
        // Fenêtre (pas d'écran), flux inconnu, valeur non finie : refusés.
        assert_eq!(placer(&f, 61, 1.0, 1.0), None);
        assert_eq!(placer(&f, 99, 1.0, 1.0), None);
        assert_eq!(placer(&f, 57, f64::NAN, 1.0), None);
        assert!(flux_de(&Value::from(3u32)).is_empty());
    }

    #[test]
    fn reprise_aller_retour() {
        let xdph = Value::Structure(
            StructureBuilder::new()
                .add_field("hyprland")
                .add_field(3u32)
                .append_field(Value::Value(Box::new(Value::from("donnée"))))
                .build()
                .unwrap(),
        );
        let r = Reprise {
            types: CLAVIER | POINTEUR,
            écran: Some(ov(xdph)),
        };
        let d = reprise(&r).unwrap();
        assert_eq!(d.value_signature().to_string(), "(suv)");
        let lu = lire_reprise(&HashMap::from([("restore_data".to_string(), d)])).unwrap();
        assert_eq!(lu.types, CLAVIER | POINTEUR);
        let é = lu.écran.unwrap();
        assert_eq!(é.value_signature().to_string(), "(suv)");
        // Sans écran.
        let d2 = reprise(&Reprise {
            types: POINTEUR,
            écran: None,
        })
        .unwrap();
        let lu2 = lire_reprise(&HashMap::from([("restore_data".to_string(), d2)])).unwrap();
        assert_eq!(
            lu2,
            Reprise {
                types: POINTEUR,
                écran: None
            }
        );
    }

    #[test]
    fn reprise_d_un_autre_ignorée() {
        let autre = |émetteur: &str, version: u32, types: u32| {
            let d: HashMap<String, Value> =
                HashMap::from([("types".to_string(), Value::U32(types))]);
            let s = StructureBuilder::new()
                .add_field(émetteur)
                .add_field(version)
                .append_field(Value::Value(Box::new(Value::from(d))))
                .build()
                .unwrap();
            HashMap::from([("restore_data".to_string(), ov(Value::Structure(s)))])
        };
        assert!(lire_reprise(&autre("GNOME", 1, 3)).is_none());
        assert!(lire_reprise(&autre("hyprdesk", 2, 3)).is_none());
        // Seulement le tactile (indisponible) : rien à reprendre.
        assert!(lire_reprise(&autre("hyprdesk", 1, TACTILE)).is_none());
        assert_eq!(
            lire_reprise(&autre("hyprdesk", 1, 7)).map(|r| r.types),
            Some(DISPONIBLES)
        );
        assert!(lire_reprise(&opts(&[("restore_data", Value::from("x"))])).is_none());
        assert!(lire_reprise(&HashMap::new()).is_none());
    }

    #[test]
    fn résultats_formés() {
        let s = streams(&[(57, 1, (1920, 1080), Some("DP-1"))]);
        let r = résultats(CLAVIER, Some(&s), None);
        assert_eq!(u32::try_from(&r["devices"]).unwrap(), CLAVIER);
        assert_eq!(r["streams"].value_signature().to_string(), "a(ua{sv})");
        assert!(!r.contains_key("restore_data"));
        let d = reprise(&Reprise {
            types: CLAVIER,
            écran: None,
        });
        let r2 = résultats(POINTEUR, None, d);
        assert_eq!(r2.len(), 2);
        assert_eq!(r2["restore_data"].value_signature().to_string(), "(suv)");
    }

    #[test]
    fn sources_possibles_sans_rien_changer() {
        let mut s = Session::nouvelle("x");
        assert!(s.sources_possibles());
        assert!(s.sources_possibles());
        s.choisir_sources().unwrap();
        assert!(!s.sources_possibles());
        let mut s2 = Session::nouvelle("x");
        s2.démarrer(POINTEUR);
        assert!(!s2.sources_possibles());
    }

    #[test]
    fn reprise_couvre_ce_qui_est_demandé() {
        let r = Reprise {
            types: CLAVIER | POINTEUR,
            écran: None,
        };
        assert!(reprise_couvre(&r, CLAVIER));
        assert!(reprise_couvre(&r, CLAVIER | POINTEUR));
        assert!(!reprise_couvre(&r, 0));
        let p = Reprise {
            types: POINTEUR,
            écran: None,
        };
        assert!(!reprise_couvre(&p, CLAVIER | POINTEUR));
    }

    #[test]
    fn options_de_l_écran_relayées() {
        let xdph = ov(Value::Structure(
            StructureBuilder::new()
                .add_field("hyprland")
                .add_field(3u32)
                .append_field(Value::Value(Box::new(Value::from("d"))))
                .build()
                .unwrap(),
        ));
        let app = opts(&[
            ("types", Value::U32(1)),
            ("persist_mode", Value::U32(2)),
            ("restore_data", Value::from("étranger")),
        ]);
        // Sans reprise : ni persist_mode ni restore_data de l'application.
        let o = options_sources(&app, SANS_REPRISE, Some(&xdph));
        assert_eq!(o.len(), 1);
        assert_eq!(u32::try_from(&o["types"]).unwrap(), 1);
        // Avec : ceux de la session et de xdph.
        let o = options_sources(&app, REPRISE_PASSAGÈRE, Some(&xdph));
        assert_eq!(u32::try_from(&o["persist_mode"]).unwrap(), 1);
        assert_eq!(o["restore_data"].value_signature().to_string(), "(suv)");
        let o = options_sources(&HashMap::new(), REPRISE_DURABLE, None);
        assert_eq!(o.len(), 1);
        assert_eq!(u32::try_from(&o["persist_mode"]).unwrap(), 2);
    }

    #[test]
    fn écran_nommé_pour_la_carte() {
        let f = flux_de(&streams(&[
            (61, 2, (800, 600), None),
            (57, 1, (1920, 1080), Some("DP-2")),
        ]));
        assert_eq!(nom_écran(&f).as_deref(), Some("DP-2"));
        assert_eq!(nom_écran(&f[..1]), None);
        assert_eq!(nom_écran(&[]), None);
    }

    #[test]
    fn carte_et_résumé() {
        assert_eq!(liste(7), vec![CLAVIER, POINTEUR, TACTILE]);
        assert_eq!(liste(POINTEUR), vec![POINTEUR]);
        let (l, h1) = taille(CLAVIER, false, false);
        assert_eq!(l, LARGEUR);
        let (_, h2) = taille(CLAVIER | POINTEUR, true, true);
        assert_eq!(h2, h1 + 44 + 44 + 36);
        assert_eq!(taille(0, false, false), taille(CLAVIER, false, false));
        let mut s = Session::nouvelle("org.example.Distant");
        s.choisir_sources().unwrap();
        assert_eq!(résumé(&s), "org.example.Distant : clavier, pointeur, écran");
        assert_eq!(résumé(&Session::nouvelle("")), "? : clavier, pointeur");
    }
}
