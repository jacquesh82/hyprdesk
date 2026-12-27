//! Serveur EIS du contrôle à distance (FDO.32, MLG-429, étape 5) :
//! `RemoteDesktop.ConnectToEIS` rend à l'application un descripteur vers un
//! serveur EIS tenu par le socle. Ni xdph ni Hyprland 0.57 ne prennent
//! d'évènements par EIS (mesures : `plans/MLG-429.md`) : les évènements
//! reçus passent, comme les `Notify*`, par le clavier et le pointeur virtuels
//! de [`crate::portal_injection`], et seulement pour les types accordés.
//!
//! - **libeis** (`libeis.so.1`, libei 1.x, tirée par Hyprland) est chargée à
//!   l'exécution (`dlopen`) : aucun lien dur. Sans elle, la version publiée
//!   de RemoteDesktop reste 1 ([`version`]) : le frontend ne propose pas
//!   `ConnectToEIS`, doctor le dit.
//! - **Un contexte EIS par session** : un client émetteur, un siège
//!   « hyprdesk » qui n'offre que les capacités accordées (pointeur relatif,
//!   boutons, défilement ; absolu s'il y a un écran ; clavier), un appareil
//!   par famille liée. L'appareil absolu a une région par flux de l'écran,
//!   côte à côte ([`régions`]) : une position y est ramenée au flux, comme
//!   un `NotifyPointerMotionAbsolute`.
//! - **Fin** : la session close (Arrêter, l'application, le frontend) arrête
//!   le fil ([`Lien::arrêter`]), qui déconnecte le client.
//!
//! La lecture d'un évènement en geste ([`geste`]) est pure, et testée.

use std::ffi::{CString, c_char, c_int, c_void};
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use crate::portal_bureau_distant::{self as bd, Axe, Flux, Geste};

/// Capacités d'un siège ou d'un appareil EIS (`enum eis_device_capability`).
pub const CAP_POINTEUR: u32 = 1;
pub const CAP_ABSOLU: u32 = 1 << 1;
pub const CAP_CLAVIER: u32 = 1 << 2;
pub const CAP_TACTILE: u32 = 1 << 3;
pub const CAP_DÉFILEMENT: u32 = 1 << 4;
pub const CAP_BOUTON: u32 = 1 << 5;

/// Un cran de molette en valeur discrète EIS (comme libinput : 120).
pub const CRAN_EIS: i32 = 120;

/// Types d'évènements de libeis (`enum eis_event_type`) lus par le socle.
mod t {
    pub const CLIENT_CONNECT: i32 = 1;
    pub const CLIENT_DISCONNECT: i32 = 2;
    pub const SEAT_BIND: i32 = 3;
    pub const DEVICE_CLOSED: i32 = 4;
    pub const POINTER_MOTION: i32 = 300;
    pub const POINTER_MOTION_ABSOLUTE: i32 = 400;
    pub const BUTTON_BUTTON: i32 = 500;
    pub const SCROLL_DELTA: i32 = 600;
    pub const SCROLL_STOP: i32 = 601;
    pub const SCROLL_CANCEL: i32 = 602;
    pub const SCROLL_DISCRETE: i32 = 603;
    pub const KEYBOARD_KEY: i32 = 700;
}

/// La version de RemoteDesktop publiée : 2 (`ConnectToEIS`) avec libeis, 1
/// sans.
pub fn version(eis: bool) -> u32 {
    if eis { 2 } else { 1 }
}

/// Les capacités du siège pour ces types accordés : le pointeur (relatif,
/// boutons, défilement ; absolu s'il y a un écran), le clavier. Jamais le
/// tactile.
pub fn capacités(types: u32, écran: bool) -> u32 {
    let mut c = 0;
    if types & bd::POINTEUR != 0 {
        c |= CAP_POINTEUR | CAP_BOUTON | CAP_DÉFILEMENT;
        if écran {
            c |= CAP_ABSOLU;
        }
    }
    if types & bd::CLAVIER != 0 {
        c |= CAP_CLAVIER;
    }
    c
}

/// Les appareils d'un siège lié avec ces capacités (`demandées`, parmi
/// `offertes`) : nom et capacités, un par famille. Boutons et défilement
/// vont au pointeur relatif, ou à l'absolu s'il est seul.
pub fn appareils(demandées: u32, offertes: u32) -> Vec<(&'static str, u32)> {
    let c = demandées & offertes;
    let mut v = Vec::new();
    let annexes = c & (CAP_BOUTON | CAP_DÉFILEMENT);
    if c & CAP_POINTEUR != 0 {
        v.push(("hyprdesk pointeur", CAP_POINTEUR | annexes));
    }
    if c & CAP_ABSOLU != 0 {
        let a = if c & CAP_POINTEUR != 0 { 0 } else { annexes };
        v.push(("hyprdesk écran", CAP_ABSOLU | a));
    }
    if c & CAP_CLAVIER != 0 {
        v.push(("hyprdesk clavier", CAP_CLAVIER));
    }
    v
}

/// Une région de l'appareil absolu : un flux, à sa place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Région {
    pub flux: u32,
    pub x: u32,
    pub y: u32,
    pub l: u32,
    pub h: u32,
}

/// Les régions des flux, côte à côte de gauche à droite, à leur taille ; un
/// flux sans taille n'en a pas.
pub fn régions(flux: &[Flux]) -> Vec<Région> {
    let mut x = 0u32;
    flux.iter()
        .filter_map(|f| {
            let l = u32::try_from(f.taille.0).ok().filter(|v| *v > 0)?;
            let h = u32::try_from(f.taille.1).ok().filter(|v| *v > 0)?;
            let r = Région {
                flux: f.id,
                x,
                y: 0,
                l,
                h,
            };
            x = x.saturating_add(l);
            Some(r)
        })
        .collect()
}

/// Une position de l'appareil absolu ramenée à son flux.
pub fn dans_région(r: &[Région], x: f64, y: f64) -> Option<Geste> {
    if !(x.is_finite() && y.is_finite()) {
        return None;
    }
    r.iter()
        .find(|r| {
            x >= r.x as f64 && x < (r.x + r.l) as f64 && y >= r.y as f64 && y < (r.y + r.h) as f64
        })
        .map(|r| Geste::Absolu {
            flux: r.flux,
            x: x - r.x as f64,
            y: y - r.y as f64,
        })
}

/// Un évènement reçu d'un client EIS, lu de libeis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reçu {
    Mouvement(f64, f64),
    Absolu(f64, f64),
    Bouton(u32, bool),
    Défilement(f64, f64),
    FinDéfilement,
    Crans(i32, i32),
    Touche(u32, bool),
}

/// Les crans en cours (valeurs discrètes EIS, 120 par cran) : un reste se
/// garde pour le prochain évènement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Crans {
    pub x: i32,
    pub y: i32,
}

impl Crans {
    /// Ajoute des valeurs discrètes ; rend les crans entiers, vertical puis
    /// horizontal.
    pub fn ajouter(&mut self, dx: i32, dy: i32) -> Vec<Geste> {
        self.x = self.x.saturating_add(dx);
        self.y = self.y.saturating_add(dy);
        let mut v = Vec::new();
        for (axe, reste) in [(Axe::Vertical, &mut self.y), (Axe::Horizontal, &mut self.x)] {
            let pas = *reste / CRAN_EIS;
            if pas != 0 {
                *reste -= pas * CRAN_EIS;
                v.push(Geste::Cran { axe, pas });
            }
        }
        v
    }
}

/// Les gestes d'un évènement reçu (aucun s'il est illisible, ou hors des
/// régions).
pub fn geste(r: Reçu, régions: &[Région], crans: &mut Crans) -> Vec<Geste> {
    let g = match r {
        Reçu::Mouvement(dx, dy) => bd::mouvement(dx, dy),
        Reçu::Absolu(x, y) => dans_région(régions, x, y),
        Reçu::Bouton(b, appuyé) => i32::try_from(b)
            .ok()
            .and_then(|b| bd::bouton(b, appuyé as u32)),
        Reçu::Défilement(dx, dy) => {
            (dx.is_finite() && dy.is_finite()).then_some(Geste::Défilement { dx, dy, fin: false })
        }
        Reçu::FinDéfilement => Some(Geste::Défilement {
            dx: 0.0,
            dy: 0.0,
            fin: true,
        }),
        Reçu::Crans(dx, dy) => return crans.ajouter(dx, dy),
        Reçu::Touche(k, appuyé) => i32::try_from(k)
            .ok()
            .and_then(|k| bd::touche(k, appuyé as u32)),
    };
    g.into_iter().collect()
}

type Ptr = *mut c_void;

/// Les fonctions de libeis dont le socle se sert (libeis.h, libei 1.x).
struct Fonctions {
    new: unsafe extern "C" fn(Ptr) -> Ptr,
    unref: unsafe extern "C" fn(Ptr) -> Ptr,
    setup_backend_fd: unsafe extern "C" fn(Ptr) -> c_int,
    backend_fd_add_client: unsafe extern "C" fn(Ptr) -> c_int,
    get_fd: unsafe extern "C" fn(Ptr) -> c_int,
    dispatch: unsafe extern "C" fn(Ptr),
    get_event: unsafe extern "C" fn(Ptr) -> Ptr,
    event_unref: unsafe extern "C" fn(Ptr) -> Ptr,
    event_get_type: unsafe extern "C" fn(Ptr) -> c_int,
    event_get_client: unsafe extern "C" fn(Ptr) -> Ptr,
    event_get_seat: unsafe extern "C" fn(Ptr) -> Ptr,
    event_get_device: unsafe extern "C" fn(Ptr) -> Ptr,
    event_seat_has_capability: unsafe extern "C" fn(Ptr, c_int) -> bool,
    client_ref: unsafe extern "C" fn(Ptr) -> Ptr,
    client_unref: unsafe extern "C" fn(Ptr) -> Ptr,
    client_is_sender: unsafe extern "C" fn(Ptr) -> bool,
    client_connect: unsafe extern "C" fn(Ptr),
    client_disconnect: unsafe extern "C" fn(Ptr),
    client_new_seat: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    seat_configure_capability: unsafe extern "C" fn(Ptr, c_int),
    seat_add: unsafe extern "C" fn(Ptr),
    seat_unref: unsafe extern "C" fn(Ptr) -> Ptr,
    seat_new_device: unsafe extern "C" fn(Ptr) -> Ptr,
    device_configure_name: unsafe extern "C" fn(Ptr, *const c_char),
    device_configure_capability: unsafe extern "C" fn(Ptr, c_int),
    device_new_region: unsafe extern "C" fn(Ptr) -> Ptr,
    region_set_size: unsafe extern "C" fn(Ptr, u32, u32),
    region_set_offset: unsafe extern "C" fn(Ptr, u32, u32),
    region_set_mapping_id: unsafe extern "C" fn(Ptr, *const c_char),
    region_add: unsafe extern "C" fn(Ptr),
    region_unref: unsafe extern "C" fn(Ptr) -> Ptr,
    device_add: unsafe extern "C" fn(Ptr),
    device_resume: unsafe extern "C" fn(Ptr),
    device_remove: unsafe extern "C" fn(Ptr),
    device_unref: unsafe extern "C" fn(Ptr) -> Ptr,
    pointer_get_dx: unsafe extern "C" fn(Ptr) -> f64,
    pointer_get_dy: unsafe extern "C" fn(Ptr) -> f64,
    pointer_get_absolute_x: unsafe extern "C" fn(Ptr) -> f64,
    pointer_get_absolute_y: unsafe extern "C" fn(Ptr) -> f64,
    button_get_button: unsafe extern "C" fn(Ptr) -> u32,
    button_get_is_press: unsafe extern "C" fn(Ptr) -> bool,
    scroll_get_dx: unsafe extern "C" fn(Ptr) -> f64,
    scroll_get_dy: unsafe extern "C" fn(Ptr) -> f64,
    scroll_get_discrete_dx: unsafe extern "C" fn(Ptr) -> i32,
    scroll_get_discrete_dy: unsafe extern "C" fn(Ptr) -> i32,
    keyboard_get_key: unsafe extern "C" fn(Ptr) -> u32,
    keyboard_get_key_is_press: unsafe extern "C" fn(Ptr) -> bool,
}

impl Fonctions {
    /// `libeis.so.1` et ses fonctions ; `None` si elle manque. Le type de
    /// chaque `transmute` est celui du champ (déclaré une fois, ci-dessus).
    #[allow(clippy::missing_transmute_annotations)]
    fn charger() -> Option<Fonctions> {
        let nom = CString::new("libeis.so.1").ok()?;
        // SAFETY : dlopen d'une bibliothèque système par son nom ; la poignée
        // n'est jamais refermée (les fonctions restent valides).
        let lib = unsafe { libc::dlopen(nom.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if lib.is_null() {
            return None;
        }
        macro_rules! f {
            ($n:literal) => {{
                let s = CString::new($n).ok()?;
                // SAFETY : symbole de l'API publique de libeis, de la
                // signature déclarée dans `Fonctions` (libeis.h).
                let p = unsafe { libc::dlsym(lib, s.as_ptr()) };
                if p.is_null() {
                    return None;
                }
                unsafe { std::mem::transmute::<*mut c_void, _>(p) }
            }};
        }
        Some(Fonctions {
            new: f!("eis_new"),
            unref: f!("eis_unref"),
            setup_backend_fd: f!("eis_setup_backend_fd"),
            backend_fd_add_client: f!("eis_backend_fd_add_client"),
            get_fd: f!("eis_get_fd"),
            dispatch: f!("eis_dispatch"),
            get_event: f!("eis_get_event"),
            event_unref: f!("eis_event_unref"),
            event_get_type: f!("eis_event_get_type"),
            event_get_client: f!("eis_event_get_client"),
            event_get_seat: f!("eis_event_get_seat"),
            event_get_device: f!("eis_event_get_device"),
            event_seat_has_capability: f!("eis_event_seat_has_capability"),
            client_ref: f!("eis_client_ref"),
            client_unref: f!("eis_client_unref"),
            client_is_sender: f!("eis_client_is_sender"),
            client_connect: f!("eis_client_connect"),
            client_disconnect: f!("eis_client_disconnect"),
            client_new_seat: f!("eis_client_new_seat"),
            seat_configure_capability: f!("eis_seat_configure_capability"),
            seat_add: f!("eis_seat_add"),
            seat_unref: f!("eis_seat_unref"),
            seat_new_device: f!("eis_seat_new_device"),
            device_configure_name: f!("eis_device_configure_name"),
            device_configure_capability: f!("eis_device_configure_capability"),
            device_new_region: f!("eis_device_new_region"),
            region_set_size: f!("eis_region_set_size"),
            region_set_offset: f!("eis_region_set_offset"),
            region_set_mapping_id: f!("eis_region_set_mapping_id"),
            region_add: f!("eis_region_add"),
            region_unref: f!("eis_region_unref"),
            device_add: f!("eis_device_add"),
            device_resume: f!("eis_device_resume"),
            device_remove: f!("eis_device_remove"),
            device_unref: f!("eis_device_unref"),
            pointer_get_dx: f!("eis_event_pointer_get_dx"),
            pointer_get_dy: f!("eis_event_pointer_get_dy"),
            pointer_get_absolute_x: f!("eis_event_pointer_get_absolute_x"),
            pointer_get_absolute_y: f!("eis_event_pointer_get_absolute_y"),
            button_get_button: f!("eis_event_button_get_button"),
            button_get_is_press: f!("eis_event_button_get_is_press"),
            scroll_get_dx: f!("eis_event_scroll_get_dx"),
            scroll_get_dy: f!("eis_event_scroll_get_dy"),
            scroll_get_discrete_dx: f!("eis_event_scroll_get_discrete_dx"),
            scroll_get_discrete_dy: f!("eis_event_scroll_get_discrete_dy"),
            keyboard_get_key: f!("eis_event_keyboard_get_key"),
            keyboard_get_key_is_press: f!("eis_event_keyboard_get_key_is_press"),
        })
    }
}

fn fonctions() -> Option<&'static Fonctions> {
    static F: OnceLock<Option<Fonctions>> = OnceLock::new();
    F.get_or_init(Fonctions::charger).as_ref()
}

/// libeis est-elle là (le socle peut-il servir `ConnectToEIS`) ?
pub fn disponible() -> bool {
    fonctions().is_some()
}

/// Le lien d'une session avec son fil EIS : l'arrêter le déconnecte.
#[derive(Debug, Clone, Default)]
pub struct Lien(Arc<AtomicBool>);

impl Lien {
    pub fn arrêter(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn arrêté(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Le contexte EIS et ce qu'il tient, déplacé dans son fil.
struct Contexte {
    f: &'static Fonctions,
    ctx: Ptr,
    clients: Vec<Ptr>,
    appareils: Vec<Ptr>,
    offertes: u32,
    régions: Vec<Région>,
    crans: Crans,
}

// SAFETY : le contexte libeis n'est utilisé que par un seul fil à la fois
// (créé ici, puis déplacé dans le fil EIS, qui seul s'en sert).
unsafe impl Send for Contexte {}

impl Contexte {
    fn cstr(s: &str) -> CString {
        CString::new(s.replace('\0', "")).unwrap_or_default()
    }

    /// Les appareils de ce siège lié, recréés selon les capacités liées.
    unsafe fn lier(&mut self, ev: Ptr) {
        let f = self.f;
        unsafe {
            for d in self.appareils.drain(..) {
                (f.device_remove)(d);
                (f.device_unref)(d);
            }
            let seat = (f.event_get_seat)(ev);
            let mut demandées = 0;
            for cap in [
                CAP_POINTEUR,
                CAP_ABSOLU,
                CAP_CLAVIER,
                CAP_DÉFILEMENT,
                CAP_BOUTON,
            ] {
                if (f.event_seat_has_capability)(ev, cap as c_int) {
                    demandées |= cap;
                }
            }
            for (nom, caps) in appareils(demandées, self.offertes) {
                let d = (f.seat_new_device)(seat);
                if d.is_null() {
                    continue;
                }
                let n = Self::cstr(nom);
                (f.device_configure_name)(d, n.as_ptr());
                for cap in [
                    CAP_POINTEUR,
                    CAP_ABSOLU,
                    CAP_CLAVIER,
                    CAP_DÉFILEMENT,
                    CAP_BOUTON,
                ] {
                    if caps & cap != 0 {
                        (f.device_configure_capability)(d, cap as c_int);
                    }
                }
                if caps & CAP_ABSOLU != 0 {
                    for r in &self.régions {
                        let reg = (f.device_new_region)(d);
                        if reg.is_null() {
                            continue;
                        }
                        (f.region_set_offset)(reg, r.x, r.y);
                        (f.region_set_size)(reg, r.l, r.h);
                        let id = Self::cstr(&r.flux.to_string());
                        (f.region_set_mapping_id)(reg, id.as_ptr());
                        (f.region_add)(reg);
                        (f.region_unref)(reg);
                    }
                }
                (f.device_add)(d);
                (f.device_resume)(d);
                self.appareils.push(d);
            }
            tracing::info!(
                "portail EIS : siège lié ({demandées:#x}), {} appareil(s)",
                self.appareils.len()
            );
        }
    }

    /// Traite les évènements en attente ; rend les gestes lus, et `false`
    /// quand le client est parti.
    unsafe fn évènements(&mut self, gestes: &mut Vec<Geste>) -> bool {
        let f = self.f;
        let mut vivant = true;
        unsafe {
            (f.dispatch)(self.ctx);
            loop {
                let ev = (f.get_event)(self.ctx);
                if ev.is_null() {
                    break;
                }
                let reçu = match (f.event_get_type)(ev) {
                    t::CLIENT_CONNECT => {
                        let c = (f.event_get_client)(ev);
                        if (f.client_is_sender)(c) {
                            (f.client_connect)(c);
                            let nom = Self::cstr("hyprdesk");
                            let seat = (f.client_new_seat)(c, nom.as_ptr());
                            for cap in [
                                CAP_POINTEUR,
                                CAP_ABSOLU,
                                CAP_CLAVIER,
                                CAP_DÉFILEMENT,
                                CAP_BOUTON,
                            ] {
                                if self.offertes & cap != 0 {
                                    (f.seat_configure_capability)(seat, cap as c_int);
                                }
                            }
                            (f.seat_add)(seat);
                            (f.seat_unref)(seat);
                            self.clients.push((f.client_ref)(c));
                        } else {
                            tracing::info!("portail EIS : client receveur refusé");
                            (f.client_disconnect)(c);
                        }
                        None
                    }
                    t::CLIENT_DISCONNECT => {
                        let c = (f.event_get_client)(ev);
                        (f.client_disconnect)(c);
                        self.clients.retain(|x| {
                            if *x == c {
                                (f.client_unref)(*x);
                                false
                            } else {
                                true
                            }
                        });
                        vivant = !self.clients.is_empty();
                        None
                    }
                    t::SEAT_BIND => {
                        self.lier(ev);
                        None
                    }
                    t::DEVICE_CLOSED => {
                        let d = (f.event_get_device)(ev);
                        self.appareils.retain(|x| {
                            if *x == d {
                                (f.device_remove)(*x);
                                (f.device_unref)(*x);
                                false
                            } else {
                                true
                            }
                        });
                        None
                    }
                    t::POINTER_MOTION => Some(Reçu::Mouvement(
                        (f.pointer_get_dx)(ev),
                        (f.pointer_get_dy)(ev),
                    )),
                    t::POINTER_MOTION_ABSOLUTE => Some(Reçu::Absolu(
                        (f.pointer_get_absolute_x)(ev),
                        (f.pointer_get_absolute_y)(ev),
                    )),
                    t::BUTTON_BUTTON => Some(Reçu::Bouton(
                        (f.button_get_button)(ev),
                        (f.button_get_is_press)(ev),
                    )),
                    t::SCROLL_DELTA => Some(Reçu::Défilement(
                        (f.scroll_get_dx)(ev),
                        (f.scroll_get_dy)(ev),
                    )),
                    t::SCROLL_STOP | t::SCROLL_CANCEL => Some(Reçu::FinDéfilement),
                    t::SCROLL_DISCRETE => Some(Reçu::Crans(
                        (f.scroll_get_discrete_dx)(ev),
                        (f.scroll_get_discrete_dy)(ev),
                    )),
                    t::KEYBOARD_KEY => Some(Reçu::Touche(
                        (f.keyboard_get_key)(ev),
                        (f.keyboard_get_key_is_press)(ev),
                    )),
                    _ => None,
                };
                if let Some(r) = reçu {
                    gestes.extend(geste(r, &self.régions, &mut self.crans));
                }
                (f.event_unref)(ev);
            }
        }
        vivant
    }
}

impl Drop for Contexte {
    fn drop(&mut self) {
        let f = self.f;
        // SAFETY : pointeurs tenus par ce contexte (références prises par
        // `*_ref` ou rendues par `*_new`), relâchés une seule fois.
        unsafe {
            for d in self.appareils.drain(..) {
                (f.device_remove)(d);
                (f.device_unref)(d);
            }
            for c in self.clients.drain(..) {
                (f.client_disconnect)(c);
                (f.client_unref)(c);
            }
            (f.dispatch)(self.ctx);
            (f.unref)(self.ctx);
        }
    }
}

/// Ouvre le serveur EIS d'une session : ces types accordés, ces flux ; rend
/// le descripteur du client (pour l'application) et le lien qui l'arrête.
/// Chaque geste lu va à `envoyer`, qui le permet ou non. Le fil s'arrête au
/// départ du client, ou par [`Lien::arrêter`].
pub fn ouvrir(
    session: &str,
    types: u32,
    flux: &[Flux],
    envoyer: impl Fn(Geste) + Send + 'static,
) -> Result<(OwnedFd, Lien), String> {
    let f = fonctions().ok_or("libeis absente")?;
    // SAFETY : API de libeis : contexte créé, puis son descripteur de
    // client ; tout est relâché par `Contexte::drop`.
    let (ctx, fd) = unsafe {
        let ctx = (f.new)(std::ptr::null_mut());
        if ctx.is_null() {
            return Err("eis_new".into());
        }
        if (f.setup_backend_fd)(ctx) < 0 {
            (f.unref)(ctx);
            return Err("eis_setup_backend_fd".into());
        }
        let fd = (f.backend_fd_add_client)(ctx);
        if fd < 0 {
            (f.unref)(ctx);
            return Err("eis_backend_fd_add_client".into());
        }
        (ctx, OwnedFd::from_raw_fd(fd))
    };
    let régions = régions(flux);
    let mut c = Contexte {
        f,
        ctx,
        clients: Vec::new(),
        appareils: Vec::new(),
        offertes: capacités(types, !régions.is_empty()),
        régions,
        crans: Crans::default(),
    };
    let lien = Lien::default();
    let arrêt = lien.clone();
    let nom = session.to_string();
    std::thread::Builder::new()
        .name("hyprdesk-eis".into())
        .spawn(move || {
            // SAFETY : descripteur du contexte, valide tant que `c` vit.
            let efd = unsafe { (c.f.get_fd)(c.ctx) };
            let mut client_vu = false;
            while !arrêt.arrêté() {
                let mut p = libc::pollfd {
                    fd: efd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY : un seul pollfd, valide sur la pile.
                unsafe { libc::poll(&mut p, 1, 200) };
                let mut gestes = Vec::new();
                // SAFETY : contexte tenu par ce seul fil.
                let vivant = unsafe { c.évènements(&mut gestes) };
                client_vu |= !c.clients.is_empty();
                for g in gestes {
                    envoyer(g);
                }
                if client_vu && !vivant {
                    tracing::info!("portail EIS : {nom} : client parti");
                    break;
                }
            }
            drop(c);
            tracing::info!("portail EIS : {nom} : fermé");
        })
        .map_err(|e| format!("fil EIS : {e}"))?;
    Ok((fd, lien))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn écran(id: u32, l: i32, h: i32) -> Flux {
        Flux {
            id,
            taille: (l, h),
            source: 1,
            écran: Some(format!("DP-{id}")),
        }
    }

    #[test]
    fn version_selon_libeis() {
        assert_eq!(version(true), 2);
        assert_eq!(version(false), 1);
    }

    #[test]
    fn capacités_selon_l_accord() {
        assert_eq!(capacités(bd::CLAVIER, true), CAP_CLAVIER);
        assert_eq!(
            capacités(bd::POINTEUR, false),
            CAP_POINTEUR | CAP_BOUTON | CAP_DÉFILEMENT
        );
        assert_eq!(
            capacités(bd::POINTEUR | bd::CLAVIER, true),
            CAP_POINTEUR | CAP_ABSOLU | CAP_BOUTON | CAP_DÉFILEMENT | CAP_CLAVIER
        );
        // Le tactile n'est jamais offert.
        assert_eq!(capacités(bd::TACTILE, true) & CAP_TACTILE, 0);
        assert_eq!(capacités(0, true), 0);
    }

    #[test]
    fn appareils_d_un_siège_lié() {
        let tout = capacités(bd::POINTEUR | bd::CLAVIER, true);
        assert_eq!(
            appareils(tout, tout),
            vec![
                (
                    "hyprdesk pointeur",
                    CAP_POINTEUR | CAP_BOUTON | CAP_DÉFILEMENT
                ),
                ("hyprdesk écran", CAP_ABSOLU),
                ("hyprdesk clavier", CAP_CLAVIER),
            ]
        );
        // L'absolu seul prend boutons et défilement.
        assert_eq!(
            appareils(CAP_ABSOLU | CAP_BOUTON, tout),
            vec![("hyprdesk écran", CAP_ABSOLU | CAP_BOUTON)]
        );
        // Ce qui n'est pas offert n'est pas créé.
        assert_eq!(
            appareils(tout, CAP_CLAVIER),
            vec![("hyprdesk clavier", CAP_CLAVIER)]
        );
        assert!(appareils(CAP_CLAVIER, capacités(bd::POINTEUR, true)).is_empty());
    }

    #[test]
    fn régions_côte_à_côte_et_position_ramenée() {
        let flux = [
            écran(33, 1920, 1080),
            écran(34, 0, 0),
            écran(35, 1280, 1024),
        ];
        let r = régions(&flux);
        assert_eq!(
            r,
            vec![
                Région {
                    flux: 33,
                    x: 0,
                    y: 0,
                    l: 1920,
                    h: 1080
                },
                Région {
                    flux: 35,
                    x: 1920,
                    y: 0,
                    l: 1280,
                    h: 1024
                },
            ]
        );
        assert_eq!(
            dans_région(&r, 100.0, 50.0),
            Some(Geste::Absolu {
                flux: 33,
                x: 100.0,
                y: 50.0
            })
        );
        assert_eq!(
            dans_région(&r, 2000.0, 1000.0),
            Some(Geste::Absolu {
                flux: 35,
                x: 80.0,
                y: 1000.0
            })
        );
        // Hors des régions, ou illisible : rien.
        assert_eq!(dans_région(&r, 100.0, 1080.0), None);
        assert_eq!(dans_région(&r, 3200.0, 0.0), None);
        assert_eq!(dans_région(&r, f64::NAN, 0.0), None);
        assert!(régions(&[]).is_empty());
    }

    #[test]
    fn évènements_lus_en_gestes() {
        let r = régions(&[écran(33, 800, 600)]);
        let mut c = Crans::default();
        assert_eq!(
            geste(Reçu::Mouvement(3.0, -2.0), &r, &mut c),
            vec![Geste::Mouvement { dx: 3.0, dy: -2.0 }]
        );
        assert!(geste(Reçu::Mouvement(f64::INFINITY, 0.0), &r, &mut c).is_empty());
        assert_eq!(
            geste(Reçu::Absolu(10.0, 20.0), &r, &mut c),
            vec![Geste::Absolu {
                flux: 33,
                x: 10.0,
                y: 20.0
            }]
        );
        assert_eq!(
            geste(Reçu::Bouton(0x110, true), &r, &mut c),
            vec![Geste::Bouton {
                code: 0x110,
                appuyé: true
            }]
        );
        // Un code qui n'est pas un bouton, une touche qui n'en est pas une.
        assert!(geste(Reçu::Bouton(30, true), &r, &mut c).is_empty());
        assert!(geste(Reçu::Touche(0x110, true), &r, &mut c).is_empty());
        assert_eq!(
            geste(Reçu::Touche(30, false), &r, &mut c),
            vec![Geste::Touche {
                code: 30,
                appuyé: false
            }]
        );
        assert_eq!(
            geste(Reçu::Défilement(0.0, 7.5), &r, &mut c),
            vec![Geste::Défilement {
                dx: 0.0,
                dy: 7.5,
                fin: false
            }]
        );
        assert_eq!(
            geste(Reçu::FinDéfilement, &r, &mut c),
            vec![Geste::Défilement {
                dx: 0.0,
                dy: 0.0,
                fin: true
            }]
        );
    }

    #[test]
    fn crans_entiers_et_reste_gardé() {
        let mut c = Crans::default();
        assert!(c.ajouter(0, 60).is_empty());
        assert_eq!(
            c.ajouter(0, 60),
            vec![Geste::Cran {
                axe: Axe::Vertical,
                pas: 1
            }]
        );
        assert_eq!(
            c.ajouter(-250, 240),
            vec![
                Geste::Cran {
                    axe: Axe::Vertical,
                    pas: 2
                },
                Geste::Cran {
                    axe: Axe::Horizontal,
                    pas: -2
                }
            ]
        );
        assert_eq!(c, Crans { x: -10, y: 0 });
    }

    /// Un client libei émetteur, chargé à l'exécution (libei.so.1), pour
    /// l'essai de bout en bout.
    struct Ei {
        ctx: Ptr,
        dispatch: unsafe extern "C" fn(Ptr),
        get_event: unsafe extern "C" fn(Ptr) -> Ptr,
        event_unref: unsafe extern "C" fn(Ptr) -> Ptr,
        event_get_type: unsafe extern "C" fn(Ptr) -> c_int,
        event_get_seat: unsafe extern "C" fn(Ptr) -> Ptr,
        event_get_device: unsafe extern "C" fn(Ptr) -> Ptr,
        seat_bind: unsafe extern "C" fn(Ptr, ...),
        device_has_capability: unsafe extern "C" fn(Ptr, c_int) -> bool,
        start_emulating: unsafe extern "C" fn(Ptr, u32),
        motion: unsafe extern "C" fn(Ptr, f64, f64),
        motion_absolute: unsafe extern "C" fn(Ptr, f64, f64),
        button: unsafe extern "C" fn(Ptr, u32, bool),
        key: unsafe extern "C" fn(Ptr, u32, bool),
        frame: unsafe extern "C" fn(Ptr, u64),
        now: unsafe extern "C" fn(Ptr) -> u64,
        get_fd: unsafe extern "C" fn(Ptr) -> c_int,
    }

    impl Ei {
        #[allow(clippy::missing_transmute_annotations)]
        fn ouvrir(fd: OwnedFd) -> Option<Ei> {
            use std::os::fd::IntoRawFd;
            let nom = CString::new("libei.so.1").ok()?;
            // SAFETY : comme pour libeis (essai).
            let lib = unsafe { libc::dlopen(nom.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if lib.is_null() {
                return None;
            }
            macro_rules! f {
                ($n:literal) => {{
                    let s = CString::new($n).ok()?;
                    let p = unsafe { libc::dlsym(lib, s.as_ptr()) };
                    if p.is_null() {
                        return None;
                    }
                    unsafe { std::mem::transmute::<*mut c_void, _>(p) }
                }};
            }
            let new: unsafe extern "C" fn(Ptr) -> Ptr = f!("ei_new_sender");
            let setup: unsafe extern "C" fn(Ptr, c_int) -> c_int = f!("ei_setup_backend_fd");
            let ctx = unsafe { new(std::ptr::null_mut()) };
            assert!(unsafe { setup(ctx, fd.into_raw_fd()) } >= 0);
            Some(Ei {
                ctx,
                dispatch: f!("ei_dispatch"),
                get_event: f!("ei_get_event"),
                event_unref: f!("ei_event_unref"),
                event_get_type: f!("ei_event_get_type"),
                event_get_seat: f!("ei_event_get_seat"),
                event_get_device: f!("ei_event_get_device"),
                seat_bind: f!("ei_seat_bind_capabilities"),
                device_has_capability: f!("ei_device_has_capability"),
                start_emulating: f!("ei_device_start_emulating"),
                motion: f!("ei_device_pointer_motion"),
                motion_absolute: f!("ei_device_pointer_motion_absolute"),
                button: f!("ei_device_button_button"),
                key: f!("ei_device_keyboard_key"),
                frame: f!("ei_device_frame"),
                now: f!("ei_now"),
                get_fd: f!("ei_get_fd"),
            })
        }
    }

    /// Banc manuel (jamais dans verify.sh) : un client libei émetteur passe
    /// par le serveur EIS d'une session jusqu'au clavier et au pointeur
    /// virtuels d'un Hyprland imbriqué jetable SEULEMENT
    /// (`HYPRDESK_ESSAI_EIS=1`, sinon rien ; refusé sur le `XDG_RUNTIME_DIR`
    /// de la session). `HYPRDESK_ESSAI_ECRAN` nomme l'écran de l'imbriqué,
    /// `HYPRDESK_ESSAI_TOUCHES` le fichier où un client d'essai (`cat` dans
    /// une kitty) écrit ce qu'il reçoit : touches h, i, Entrée → « hi » ;
    /// absolu au quart puis aux trois quarts du flux : `hyprctl cursorpos`
    /// de l'imbriqué y est ; un mouvement relatif le décale.
    #[test]
    #[ignore = "banc : Hyprland imbriqué jetable seulement"]
    fn eis_dans_un_imbrique() {
        use crate::portal_injection::{Injecteur, Évènement};
        const SEAT_ADDED: c_int = 3;
        const DEVICE_RESUMED: c_int = 8;
        if std::env::var("HYPRDESK_ESSAI_EIS").as_deref() != Ok("1") {
            return;
        }
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let wd = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        assert!(
            !rt.is_empty() && !rt.starts_with("/run/user/") && !wd.starts_with("/run/user/"),
            "session de l'utilisateur : banc refusé"
        );
        let écran_nommé = std::env::var("HYPRDESK_ESSAI_ECRAN").expect("HYPRDESK_ESSAI_ECRAN");
        let touches = std::env::var("HYPRDESK_ESSAI_TOUCHES").expect("HYPRDESK_ESSAI_TOUCHES");
        let s = "/org/freedesktop/portal/desktop/session/1_1/eis".to_string();
        let flux = vec![Flux {
            id: 7,
            taille: (1000, 1000),
            source: 1,
            écran: Some(écran_nommé),
        }];
        let mut inj = Injecteur::connecter().unwrap();
        inj.traiter(Évènement::Ouverte {
            session: s.clone(),
            types: bd::DISPONIBLES,
            flux: flux.clone(),
        })
        .unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<Geste>();
        let (fd, lien) = ouvrir(&s, bd::DISPONIBLES, &flux, move |g| {
            let _ = tx.send(g);
        })
        .unwrap();
        let ei = Ei::ouvrir(fd).expect("libei");
        let mut prêts: Vec<Ptr> = Vec::new();
        let fin = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let pomper = |ei: &Ei, prêts: &mut Vec<Ptr>| unsafe {
            let mut p = libc::pollfd {
                fd: (ei.get_fd)(ei.ctx),
                events: libc::POLLIN,
                revents: 0,
            };
            libc::poll(&mut p, 1, 100);
            (ei.dispatch)(ei.ctx);
            loop {
                let ev = (ei.get_event)(ei.ctx);
                if ev.is_null() {
                    break;
                }
                match (ei.event_get_type)(ev) {
                    SEAT_ADDED => (ei.seat_bind)(
                        (ei.event_get_seat)(ev),
                        CAP_POINTEUR as c_int,
                        CAP_ABSOLU as c_int,
                        CAP_CLAVIER as c_int,
                        CAP_BOUTON as c_int,
                        CAP_DÉFILEMENT as c_int,
                        0 as c_int,
                    ),
                    DEVICE_RESUMED => {
                        let d = (ei.event_get_device)(ev);
                        (ei.start_emulating)(d, 1);
                        prêts.push(d);
                    }
                    _ => {}
                }
                (ei.event_unref)(ev);
            }
        };
        while prêts.len() < 3 && std::time::Instant::now() < fin {
            pomper(&ei, &mut prêts);
        }
        assert_eq!(prêts.len(), 3);
        let avec = |cap: u32| unsafe {
            *prêts
                .iter()
                .find(|d| (ei.device_has_capability)(**d, cap as c_int))
                .unwrap()
        };
        let (p, a, k) = (avec(CAP_POINTEUR), avec(CAP_ABSOLU), avec(CAP_CLAVIER));
        // Envoie par EIS, puis passe à l'injection ce que le serveur a lu.
        let mut envoyer = |f: &dyn Fn()| {
            f();
            unsafe { (ei.dispatch)(ei.ctx) };
            while let Ok(g) = rx.recv_timeout(std::time::Duration::from_millis(300)) {
                inj.traiter(Évènement::Geste {
                    session: s.clone(),
                    geste: g,
                })
                .unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        for code in [35u32, 23, 28] {
            for appuyé in [true, false] {
                envoyer(&|| unsafe {
                    (ei.key)(k, code, appuyé);
                    (ei.frame)(k, (ei.now)(ei.ctx));
                });
            }
        }
        let mut reçu = String::new();
        for _ in 0..30 {
            reçu = std::fs::read_to_string(&touches).unwrap_or_default();
            if reçu.contains('\n') {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let curseur = || {
            let o = crate::compositeur::hyprctl::commande()
                .arg("cursorpos")
                .output()
                .unwrap();
            let t = String::from_utf8_lossy(&o.stdout).to_string();
            let (x, y) = t.trim().split_once(',').unwrap();
            (
                x.trim().parse::<f64>().unwrap(),
                y.trim().parse::<f64>().unwrap(),
            )
        };
        envoyer(&|| unsafe {
            (ei.motion_absolute)(a, 250.0, 750.0);
            (ei.frame)(a, (ei.now)(ei.ctx));
        });
        let q = curseur();
        envoyer(&|| unsafe {
            (ei.motion_absolute)(a, 750.0, 250.0);
            (ei.frame)(a, (ei.now)(ei.ctx));
        });
        let t = curseur();
        envoyer(&|| unsafe {
            (ei.motion)(p, -40.0, 0.0);
            (ei.frame)(p, (ei.now)(ei.ctx));
        });
        let r = curseur();
        println!(
            "EIS → imbriqué : reçu {reçu:?}, curseur quart {q:?}, trois quarts {t:?}, après -40 {r:?}"
        );
        lien.arrêter();
        inj.traiter(Évènement::Fermée { session: s }).unwrap();
        assert_eq!(reçu, "hi\n");
        assert!(
            (t.0 - 3.0 * q.0).abs() <= 2.0 && (q.1 - 3.0 * t.1).abs() <= 2.0,
            "{q:?} {t:?}"
        );
        assert!(r.0 < t.0 && (r.1 - t.1).abs() <= 1.0, "{t:?} {r:?}");
    }

    /// De bout en bout, sans compositeur : un client libei se connecte au
    /// serveur EIS d'une session (clavier et pointeur accordés, un écran),
    /// lie le siège, et ses mouvements, bouton et touche arrivent en gestes ;
    /// arrêter le lien ferme le serveur. Sans libeis ou libei : rien à
    /// essayer (la version publiée reste 1).
    #[test]
    fn client_libei_de_bout_en_bout() {
        const SEAT_ADDED: c_int = 3;
        const DEVICE_RESUMED: c_int = 8;
        if !disponible() {
            assert_eq!(version(disponible()), 1);
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<Geste>();
        let (fd, lien) = ouvrir(
            "/essai/eis",
            bd::CLAVIER | bd::POINTEUR,
            &[écran(33, 800, 600)],
            move |g| {
                let _ = tx.send(g);
            },
        )
        .unwrap();
        let Some(ei) = Ei::ouvrir(fd) else {
            lien.arrêter();
            return;
        };
        let mut prêts: Vec<Ptr> = Vec::new();
        let fin = std::time::Instant::now() + std::time::Duration::from_secs(5);
        unsafe {
            let efd = (ei.get_fd)(ei.ctx);
            while prêts.len() < 3 && std::time::Instant::now() < fin {
                let mut p = libc::pollfd {
                    fd: efd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                libc::poll(&mut p, 1, 100);
                (ei.dispatch)(ei.ctx);
                loop {
                    let ev = (ei.get_event)(ei.ctx);
                    if ev.is_null() {
                        break;
                    }
                    match (ei.event_get_type)(ev) {
                        SEAT_ADDED => {
                            let s = (ei.event_get_seat)(ev);
                            (ei.seat_bind)(
                                s,
                                CAP_POINTEUR as c_int,
                                CAP_ABSOLU as c_int,
                                CAP_CLAVIER as c_int,
                                CAP_BOUTON as c_int,
                                CAP_DÉFILEMENT as c_int,
                                CAP_TACTILE as c_int,
                                0 as c_int,
                            );
                        }
                        DEVICE_RESUMED => {
                            let d = (ei.event_get_device)(ev);
                            (ei.start_emulating)(d, 1);
                            prêts.push(d);
                        }
                        _ => {}
                    }
                    (ei.event_unref)(ev);
                }
            }
            assert_eq!(prêts.len(), 3, "pointeur, écran et clavier");
            let avec = |cap: u32| {
                *prêts
                    .iter()
                    .find(|d| (ei.device_has_capability)(**d, cap as c_int))
                    .unwrap()
            };
            let (p, a, k) = (avec(CAP_POINTEUR), avec(CAP_ABSOLU), avec(CAP_CLAVIER));
            // Le tactile demandé n'est pas venu.
            assert!(
                !prêts
                    .iter()
                    .any(|d| (ei.device_has_capability)(*d, CAP_TACTILE as c_int))
            );
            (ei.motion)(p, 5.0, -3.0);
            (ei.frame)(p, (ei.now)(ei.ctx));
            (ei.button)(p, 0x110, true);
            (ei.frame)(p, (ei.now)(ei.ctx));
            (ei.motion_absolute)(a, 400.0, 300.0);
            (ei.frame)(a, (ei.now)(ei.ctx));
            (ei.key)(k, 30, true);
            (ei.frame)(k, (ei.now)(ei.ctx));
            (ei.key)(k, 30, false);
            (ei.frame)(k, (ei.now)(ei.ctx));
            (ei.dispatch)(ei.ctx);
        }
        let mut reçus = Vec::new();
        while reçus.len() < 5 {
            match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(g) => reçus.push(g),
                Err(_) => break,
            }
        }
        println!("EIS : {} geste(s) reçu(s)", reçus.len());
        assert_eq!(
            reçus,
            vec![
                Geste::Mouvement { dx: 5.0, dy: -3.0 },
                Geste::Bouton {
                    code: 0x110,
                    appuyé: true
                },
                Geste::Absolu {
                    flux: 33,
                    x: 400.0,
                    y: 300.0
                },
                Geste::Touche {
                    code: 30,
                    appuyé: true
                },
                Geste::Touche {
                    code: 30,
                    appuyé: false
                },
            ]
        );
        lien.arrêter();
    }
}
