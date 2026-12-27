//! Injection du contrôle à distance (FDO.32, MLG-429, étape 4) : les gestes
//! accordés d'une session RemoteDesktop passent au compositeur par le
//! clavier virtuel (`zwp_virtual_keyboard_v1`) et le pointeur virtuel
//! (`zwlr_virtual_pointer_v1`) que Hyprland 0.57 sert. Décision et mesures :
//! `plans/MLG-429.md`.
//!
//! - **Clavier** : un clavier virtuel par session, avec la keymap du siège
//!   (reçue par `wl_keyboard.keymap`, remise telle quelle : la disposition
//!   de l'utilisateur ne change pas). Les modificateurs sont tenus par un
//!   état xkb (`libxkbcommon.so.0`, chargée à l'exécution : aucun lien dur),
//!   qui retrouve aussi la touche d'un keysym (`NotifyKeyboardKeysym`) dans
//!   la keymap, Maj comprise. Sans libxkbcommon, les touches passent sans
//!   modificateurs annoncés et les keysyms sont refusés.
//! - **Pointeur** : un pointeur virtuel relatif par session, et un par écran
//!   partagé pour le mouvement absolu (`create_virtual_pointer_with_output`,
//!   l'étendue étant celle du flux).
//! - **Fin** : touches et boutons encore enfoncés relâchés, appareils
//!   détruits.
//!
//! Le fil d'injection reçoit des [`Évènement`] ; la traduction d'un geste en
//! actions ([`actions`]) est pure, et testée.

use std::collections::HashMap;
use std::ffi::{CString, c_char, c_int, c_void};
use std::os::fd::{AsFd, OwnedFd};
use std::time::Instant;

use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

use crate::portal_bureau_distant::{self as bd, Axe, Flux, Geste, Placement};

/// Ce que le service RemoteDesktop envoie au fil d'injection.
#[derive(Debug, Clone, PartialEq)]
pub enum Évènement {
    /// Une session démarrée : ses types accordés et ses flux d'écran.
    Ouverte {
        session: String,
        types: u32,
        flux: Vec<Flux>,
    },
    /// Un geste accordé.
    Geste { session: String, geste: Geste },
    /// La session est close : tout relâcher, détruire ses appareils.
    Fermée { session: String },
}

/// Code evdev de la touche Maj gauche (pour un keysym du deuxième niveau).
pub const MAJ: u32 = 42;

/// Source d'un défilement (`wl_pointer.axis_source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Molette,
    Doigt,
}

/// Une action sur les appareils virtuels.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Relatif {
        dx: f64,
        dy: f64,
    },
    Absolu(Placement),
    Bouton {
        code: u32,
        appuyé: bool,
    },
    Source(Source),
    Axe {
        axe: Axe,
        valeur: f64,
    },
    Cran {
        axe: Axe,
        valeur: f64,
        pas: i32,
    },
    Arrêt(Axe),
    /// Fin d'un groupe d'évènements du pointeur (`frame`).
    Cadre,
    Touche {
        code: u32,
        appuyé: bool,
    },
}

/// Traduit un geste en actions. `flux` place un mouvement absolu ;
/// `chercher` donne la touche evdev et le niveau d'un keysym dans la keymap
/// (niveau 0 : seul ; 1 : avec Maj ; au-delà, refusé). Un geste qui ne se
/// place pas rend une liste vide.
pub fn actions(
    g: &Geste,
    flux: &[Flux],
    chercher: impl Fn(u32) -> Option<(u32, u32)>,
) -> Vec<Action> {
    match *g {
        Geste::Mouvement { dx, dy } => vec![Action::Relatif { dx, dy }, Action::Cadre],
        Geste::Absolu { flux: id, x, y } => match bd::placer(flux, id, x, y) {
            Some(p) => vec![Action::Absolu(p), Action::Cadre],
            None => Vec::new(),
        },
        Geste::Bouton { code, appuyé } => vec![Action::Bouton { code, appuyé }, Action::Cadre],
        Geste::Défilement { dx, dy, fin } => {
            let mut v = vec![Action::Source(Source::Doigt)];
            for (axe, valeur) in [(Axe::Vertical, dy), (Axe::Horizontal, dx)] {
                if valeur != 0.0 {
                    v.push(Action::Axe { axe, valeur });
                }
            }
            if fin {
                v.push(Action::Arrêt(Axe::Vertical));
                v.push(Action::Arrêt(Axe::Horizontal));
            }
            v.push(Action::Cadre);
            v
        }
        Geste::Cran { axe, pas } => vec![
            Action::Source(Source::Molette),
            Action::Cran {
                axe,
                valeur: bd::valeur_crans(pas),
                pas,
            },
            Action::Cadre,
        ],
        Geste::Touche { code, appuyé } => vec![Action::Touche { code, appuyé }],
        Geste::Symbole { keysym, appuyé } => match chercher(keysym) {
            Some((code, 0)) => vec![Action::Touche { code, appuyé }],
            // Deuxième niveau : Maj autour de la touche.
            Some((code, 1)) if appuyé => vec![
                Action::Touche {
                    code: MAJ,
                    appuyé: true,
                },
                Action::Touche {
                    code, appuyé: true
                },
            ],
            Some((code, 1)) => vec![
                Action::Touche {
                    code,
                    appuyé: false,
                },
                Action::Touche {
                    code: MAJ,
                    appuyé: false,
                },
            ],
            _ => Vec::new(),
        },
    }
}

/// Parmi les touches qui portent un keysym (code evdev, niveau), la
/// meilleure : le plus bas niveau, puis le plus petit code.
pub fn meilleure(a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
    if (b.1, b.0) < (a.1, a.0) { b } else { a }
}

// --- libxkbcommon, chargée à l'exécution ----------------------------------

type Ptr = *mut c_void;

/// Les noms d'une keymap (`xkb_rule_names`), pour les tests.
#[repr(C)]
struct NomsRègles {
    rules: *const c_char,
    model: *const c_char,
    layout: *const c_char,
    variant: *const c_char,
    options: *const c_char,
}

type FnCtxNew = unsafe extern "C" fn(c_int) -> Ptr;
type FnUnref = unsafe extern "C" fn(Ptr);
type FnDeTexte = unsafe extern "C" fn(Ptr, *const c_char, c_int, c_int) -> Ptr;
type FnDeNoms = unsafe extern "C" fn(Ptr, *const NomsRègles, c_int) -> Ptr;
type FnCode = unsafe extern "C" fn(Ptr) -> u32;
type FnNiveaux = unsafe extern "C" fn(Ptr, u32, u32) -> u32;
type FnSymboles = unsafe extern "C" fn(Ptr, u32, u32, u32, *mut *const u32) -> c_int;
type FnÉtatNew = unsafe extern "C" fn(Ptr) -> Ptr;
type FnTouche = unsafe extern "C" fn(Ptr, u32, c_int) -> c_int;
type FnSérie = unsafe extern "C" fn(Ptr, c_int) -> u32;

struct Fonctions {
    context_new: FnCtxNew,
    context_unref: FnUnref,
    keymap_new_from_string: FnDeTexte,
    keymap_new_from_names: FnDeNoms,
    keymap_unref: FnUnref,
    keymap_min_keycode: FnCode,
    keymap_max_keycode: FnCode,
    keymap_num_levels_for_key: FnNiveaux,
    keymap_key_get_syms_by_level: FnSymboles,
    state_new: FnÉtatNew,
    state_unref: FnUnref,
    state_update_key: FnTouche,
    state_serialize_mods: FnSérie,
    state_serialize_layout: FnSérie,
}

impl Fonctions {
    /// `libxkbcommon.so.0` et ses fonctions ; `None` si elle manque.
    fn charger() -> Option<Fonctions> {
        let nom = CString::new("libxkbcommon.so.0").ok()?;
        // SAFETY : dlopen d'une bibliothèque système par son nom ; la poignée
        // n'est jamais refermée (les fonctions restent valides).
        let lib = unsafe { libc::dlopen(nom.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if lib.is_null() {
            return None;
        }
        macro_rules! f {
            ($n:literal, $t:ty) => {{
                let s = CString::new($n).ok()?;
                // SAFETY : symbole de l'API publique de libxkbcommon, de la
                // signature déclarée dans `Fonctions` (xkbcommon.h).
                let p = unsafe { libc::dlsym(lib, s.as_ptr()) };
                if p.is_null() {
                    return None;
                }
                unsafe { std::mem::transmute::<*mut c_void, $t>(p) }
            }};
        }
        Some(Fonctions {
            context_new: f!("xkb_context_new", FnCtxNew),
            context_unref: f!("xkb_context_unref", FnUnref),
            keymap_new_from_string: f!("xkb_keymap_new_from_string", FnDeTexte),
            keymap_new_from_names: f!("xkb_keymap_new_from_names", FnDeNoms),
            keymap_unref: f!("xkb_keymap_unref", FnUnref),
            keymap_min_keycode: f!("xkb_keymap_min_keycode", FnCode),
            keymap_max_keycode: f!("xkb_keymap_max_keycode", FnCode),
            keymap_num_levels_for_key: f!("xkb_keymap_num_levels_for_key", FnNiveaux),
            keymap_key_get_syms_by_level: f!("xkb_keymap_key_get_syms_by_level", FnSymboles),
            state_new: f!("xkb_state_new", FnÉtatNew),
            state_unref: f!("xkb_state_unref", FnUnref),
            state_update_key: f!("xkb_state_update_key", FnTouche),
            state_serialize_mods: f!("xkb_state_serialize_mods", FnSérie),
            state_serialize_layout: f!("xkb_state_serialize_layout", FnSérie),
        })
    }
}

/// Une keymap xkb et son état : modificateurs, et touche d'un keysym.
pub struct Xkb {
    f: Fonctions,
    ctx: Ptr,
    keymap: Ptr,
    état: Ptr,
    /// keysym → (code evdev, niveau), premier groupe, niveaux 0 et 1.
    symboles: HashMap<u32, (u32, u32)>,
}

impl Xkb {
    fn depuis(f: Fonctions, ctx: Ptr, keymap: Ptr) -> Option<Xkb> {
        if keymap.is_null() {
            // SAFETY : contexte créé par `context_new`, non nul.
            unsafe { (f.context_unref)(ctx) };
            return None;
        }
        // SAFETY : keymap valide.
        let état = unsafe { (f.state_new)(keymap) };
        let mut x = Xkb {
            f,
            ctx,
            keymap,
            état,
            symboles: HashMap::new(),
        };
        if état.is_null() {
            return None;
        }
        x.indexer();
        Some(x)
    }

    /// La keymap reçue du siège (texte xkb v1).
    pub fn de_texte(texte: &str) -> Option<Xkb> {
        let f = Fonctions::charger()?;
        let texte = CString::new(texte.trim_end_matches('\0')).ok()?;
        // SAFETY : fonctions chargées ; chaîne terminée par NUL.
        let ctx = unsafe { (f.context_new)(0) };
        if ctx.is_null() {
            return None;
        }
        let keymap = unsafe { (f.keymap_new_from_string)(ctx, texte.as_ptr(), 1, 0) };
        Xkb::depuis(f, ctx, keymap)
    }

    /// Une keymap par ses noms (règles evdev), pour les tests.
    pub fn de_disposition(disposition: &str) -> Option<Xkb> {
        let f = Fonctions::charger()?;
        let (règles, d) = (CString::new("evdev").ok()?, CString::new(disposition).ok()?);
        let noms = NomsRègles {
            rules: règles.as_ptr(),
            model: std::ptr::null(),
            layout: d.as_ptr(),
            variant: std::ptr::null(),
            options: std::ptr::null(),
        };
        // SAFETY : fonctions chargées ; noms valides le temps de l'appel.
        let ctx = unsafe { (f.context_new)(0) };
        if ctx.is_null() {
            return None;
        }
        let keymap = unsafe { (f.keymap_new_from_names)(ctx, &noms, 0) };
        Xkb::depuis(f, ctx, keymap)
    }

    fn indexer(&mut self) {
        // SAFETY : keymap valide pour toute la vie de `self`.
        let (min, max) = unsafe {
            (
                (self.f.keymap_min_keycode)(self.keymap),
                (self.f.keymap_max_keycode)(self.keymap),
            )
        };
        for kc in min.max(9)..=max {
            let niveaux = unsafe { (self.f.keymap_num_levels_for_key)(self.keymap, kc, 0) };
            for niveau in 0..niveaux.min(2) {
                let mut syms: *const u32 = std::ptr::null();
                let n = unsafe {
                    (self.f.keymap_key_get_syms_by_level)(self.keymap, kc, 0, niveau, &mut syms)
                };
                if n <= 0 || syms.is_null() {
                    continue;
                }
                // SAFETY : `n` keysyms à `syms`, tenus par la keymap.
                let liste = unsafe { std::slice::from_raw_parts(syms, n as usize) };
                for &s in liste {
                    let c = (kc - 8, niveau);
                    self.symboles
                        .entry(s)
                        .and_modify(|e| *e = meilleure(*e, c))
                        .or_insert(c);
                }
            }
        }
    }

    /// La touche evdev et le niveau d'un keysym.
    pub fn symbole(&self, keysym: u32) -> Option<(u32, u32)> {
        self.symboles.get(&keysym).copied()
    }

    /// Une touche enfoncée ou relâchée : les modificateurs qui en résultent
    /// (enfoncés, verrouillés à la frappe, verrouillés, groupe).
    pub fn touche(&mut self, code: u32, appuyé: bool) -> (u32, u32, u32, u32) {
        // SAFETY : état valide ; XKB_KEY_DOWN = 1, XKB_KEY_UP = 0 ;
        // XKB_STATE_MODS_DEPRESSED 1, LATCHED 2, LOCKED 4, LAYOUT_EFFECTIVE 0x80.
        unsafe {
            (self.f.state_update_key)(self.état, code + 8, c_int::from(appuyé));
            (
                (self.f.state_serialize_mods)(self.état, 1),
                (self.f.state_serialize_mods)(self.état, 2),
                (self.f.state_serialize_mods)(self.état, 4),
                (self.f.state_serialize_layout)(self.état, 0x80),
            )
        }
    }
}

impl Drop for Xkb {
    fn drop(&mut self) {
        // SAFETY : objets créés par les fonctions chargées, libérés une fois.
        unsafe {
            (self.f.state_unref)(self.état);
            (self.f.keymap_unref)(self.keymap);
            (self.f.context_unref)(self.ctx);
        }
    }
}

// --- Wayland ------------------------------------------------------------

/// Les globaux du compositeur.
#[derive(Default)]
struct Globaux {
    seat: Option<wl_seat::WlSeat>,
    clavier_siège: Option<wl_keyboard::WlKeyboard>,
    /// La keymap du siège : descripteur et taille.
    keymap: Option<(OwnedFd, u32)>,
    sorties: Vec<(wl_output::WlOutput, Option<String>)>,
    claviers: Option<ZwpVirtualKeyboardManagerV1>,
    pointeurs: Option<(ZwlrVirtualPointerManagerV1, u32)>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Globaux {
    fn event(
        g: &mut Self,
        registre: &wl_registry::WlRegistry,
        évènement: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = évènement
        else {
            return;
        };
        match interface.as_str() {
            "wl_seat" if g.seat.is_none() => {
                g.seat = Some(registre.bind(name, version.min(5), qh, ()));
            }
            "wl_output" => {
                let o = registre.bind(name, version.min(4), qh, ());
                g.sorties.push((o, None));
            }
            "zwp_virtual_keyboard_manager_v1" => {
                g.claviers = Some(registre.bind(name, 1, qh, ()));
            }
            "zwlr_virtual_pointer_manager_v1" => {
                let v = version.min(2);
                g.pointeurs = Some((registre.bind(name, v, qh, ()), v));
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Globaux {
    fn event(
        g: &mut Self,
        seat: &wl_seat::WlSeat,
        évènement: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = évènement
            && c.contains(wl_seat::Capability::Keyboard)
            && g.clavier_siège.is_none()
        {
            g.clavier_siège = Some(seat.get_keyboard(qh, ()));
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Globaux {
    fn event(
        g: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        évènement: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Keymap {
            format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
            fd,
            size,
        } = évènement
        {
            g.keymap = Some((fd, size));
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Globaux {
    fn event(
        g: &mut Self,
        sortie: &wl_output::WlOutput,
        évènement: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = évènement
            && let Some(s) = g.sorties.iter_mut().find(|(o, _)| o == sortie)
        {
            s.1 = Some(name);
        }
    }
}

wayland_client::delegate_noop!(Globaux: ignore ZwpVirtualKeyboardManagerV1);
wayland_client::delegate_noop!(Globaux: ignore ZwpVirtualKeyboardV1);
wayland_client::delegate_noop!(Globaux: ignore ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(Globaux: ignore ZwlrVirtualPointerV1);

/// Les appareils virtuels d'une session.
struct Appareils {
    clavier: Option<ZwpVirtualKeyboardV1>,
    xkb: Option<Xkb>,
    pointeur: Option<ZwlrVirtualPointerV1>,
    /// Un pointeur par écran, pour le mouvement absolu.
    absolus: HashMap<String, ZwlrVirtualPointerV1>,
    /// Le dernier pointeur servi (celui du `frame`).
    dernier: Option<ZwlrVirtualPointerV1>,
    flux: Vec<Flux>,
    touches: Vec<u32>,
    boutons: Vec<u32>,
}

/// Le texte d'une keymap reçue par descripteur.
fn lire_keymap(fd: &OwnedFd, taille: u32) -> Option<String> {
    use std::os::unix::fs::FileExt;
    let f = std::fs::File::from(fd.try_clone().ok()?);
    let mut v = vec![0u8; taille as usize];
    f.read_exact_at(&mut v, 0).ok()?;
    String::from_utf8(v).ok()
}

/// La connexion au compositeur et les appareils de chaque session.
pub struct Injecteur {
    conn: Connection,
    file: EventQueue<Globaux>,
    qh: QueueHandle<Globaux>,
    g: Globaux,
    sessions: HashMap<String, Appareils>,
    départ: Instant,
}

impl Injecteur {
    /// Se connecte au compositeur de `WAYLAND_DISPLAY`.
    pub fn connecter() -> Result<Injecteur, String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("wayland : {e}"))?;
        let mut file = conn.new_event_queue();
        let qh = file.handle();
        conn.display().get_registry(&qh, ());
        let mut g = Globaux::default();
        // Globaux, puis capacités et noms, puis keymap.
        for _ in 0..3 {
            file.roundtrip(&mut g)
                .map_err(|e| format!("wayland : {e}"))?;
        }
        Ok(Injecteur {
            conn,
            file,
            qh,
            g,
            sessions: HashMap::new(),
            départ: Instant::now(),
        })
    }

    /// Ce que le compositeur sert : clavier virtuel, pointeur virtuel (et sa
    /// version), keymap du siège.
    pub fn moyens(&self) -> (bool, Option<u32>, bool) {
        (
            self.g.claviers.is_some() && self.g.seat.is_some(),
            self.g.pointeurs.as_ref().map(|(_, v)| *v),
            self.g.keymap.is_some(),
        )
    }

    fn temps(&self) -> u32 {
        self.départ.elapsed().as_millis() as u32
    }

    /// Traite un évènement ; rend une erreur si la connexion est perdue.
    pub fn traiter(&mut self, é: Évènement) -> Result<(), String> {
        match é {
            Évènement::Ouverte {
                session,
                types,
                flux,
            } => {
                // La keymap et les écrans du moment.
                self.file
                    .roundtrip(&mut self.g)
                    .map_err(|e| format!("wayland : {e}"))?;
                let a = self.ouvrir(types, flux);
                if let Some(vieux) = self.sessions.insert(session, a) {
                    self.relâcher(vieux);
                }
            }
            Évènement::Geste { session, geste } => {
                let t = self.temps();
                let Some(a) = self.sessions.get_mut(&session) else {
                    return Ok(());
                };
                let liste = actions(&geste, &a.flux, |k| a.xkb.as_ref()?.symbole(k));
                if liste.is_empty() {
                    tracing::debug!("injection : {geste:?} sans effet");
                }
                for action in liste {
                    appliquer(&self.g, &self.qh, a, t, action);
                }
            }
            Évènement::Fermée { session } => {
                if let Some(a) = self.sessions.remove(&session) {
                    self.relâcher(a);
                }
            }
        }
        self.conn.flush().map_err(|e| format!("wayland : {e}"))
    }

    fn ouvrir(&self, types: u32, flux: Vec<Flux>) -> Appareils {
        let mut a = Appareils {
            clavier: None,
            xkb: None,
            pointeur: None,
            absolus: HashMap::new(),
            dernier: None,
            flux,
            touches: Vec::new(),
            boutons: Vec::new(),
        };
        if types & bd::CLAVIER != 0 {
            match (&self.g.claviers, &self.g.seat, &self.g.keymap) {
                (Some(m), Some(seat), Some((fd, taille))) => {
                    let k = m.create_virtual_keyboard(seat, &self.qh, ());
                    k.keymap(wl_keyboard::KeymapFormat::XkbV1 as u32, fd.as_fd(), *taille);
                    a.xkb = lire_keymap(fd, *taille).and_then(|t| Xkb::de_texte(&t));
                    if a.xkb.is_none() {
                        tracing::warn!(
                            "injection : libxkbcommon absente ou keymap illisible : touches sans modificateurs, keysyms refusés"
                        );
                    }
                    a.clavier = Some(k);
                }
                _ => tracing::warn!(
                    "injection : pas de clavier virtuel (protocole, siège ou keymap absents)"
                ),
            }
        }
        if types & bd::POINTEUR != 0 {
            match &self.g.pointeurs {
                Some((m, _)) => {
                    a.pointeur = Some(m.create_virtual_pointer(self.g.seat.as_ref(), &self.qh, ()));
                }
                None => tracing::warn!("injection : pas de pointeur virtuel (protocole absent)"),
            }
        }
        a
    }

    /// Touches et boutons encore enfoncés relâchés, appareils détruits.
    fn relâcher(&mut self, mut a: Appareils) {
        let t = self.temps();
        if let Some(k) = &a.clavier {
            for code in a.touches.drain(..) {
                k.key(t, code, 0);
            }
            k.modifiers(0, 0, 0, 0);
        }
        if let Some(p) = a.dernier.as_ref().or(a.pointeur.as_ref()) {
            for code in a.boutons.drain(..) {
                p.button(t, code, wl_pointer::ButtonState::Released);
            }
            p.frame();
        }
        if let Some(k) = a.clavier.take() {
            k.destroy();
        }
        if let Some(p) = a.pointeur.take() {
            p.destroy();
        }
        for (_, p) in a.absolus.drain() {
            p.destroy();
        }
    }
}

/// Le pointeur d'un écran (créé à la première demande), ou `None` si
/// l'écran est inconnu ou le protocole trop ancien.
fn pointeur_d_écran<'a>(
    g: &Globaux,
    qh: &QueueHandle<Globaux>,
    a: &'a mut Appareils,
    écran: &str,
) -> Option<&'a ZwlrVirtualPointerV1> {
    if !a.absolus.contains_key(écran) {
        let (m, v) = g.pointeurs.as_ref()?;
        if *v < 2 {
            return None;
        }
        let (sortie, _) = g
            .sorties
            .iter()
            .find(|(_, n)| n.as_deref() == Some(écran))?;
        let p = m.create_virtual_pointer_with_output(g.seat.as_ref(), Some(sortie), qh, ());
        a.absolus.insert(écran.to_string(), p);
    }
    a.absolus.get(écran)
}

fn axe(a: Axe) -> wl_pointer::Axis {
    match a {
        Axe::Vertical => wl_pointer::Axis::VerticalScroll,
        Axe::Horizontal => wl_pointer::Axis::HorizontalScroll,
    }
}

fn appliquer(g: &Globaux, qh: &QueueHandle<Globaux>, a: &mut Appareils, t: u32, action: Action) {
    match action {
        Action::Touche { code, appuyé } => {
            let Some(k) = &a.clavier else { return };
            k.key(t, code, u32::from(appuyé));
            if appuyé {
                if !a.touches.contains(&code) {
                    a.touches.push(code);
                }
            } else {
                a.touches.retain(|c| *c != code);
            }
            if let Some(x) = a.xkb.as_mut() {
                let (d, l, v, groupe) = x.touche(code, appuyé);
                k.modifiers(d, l, v, groupe);
            }
        }
        Action::Absolu(p) => {
            let Some(ptr) = pointeur_d_écran(g, qh, a, &p.écran).cloned() else {
                tracing::debug!("injection : écran {} inconnu", p.écran);
                return;
            };
            ptr.motion_absolute(t, p.x, p.y, p.largeur, p.hauteur);
            a.dernier = Some(ptr);
        }
        Action::Cadre => {
            if let Some(p) = a.dernier.as_ref() {
                p.frame();
            }
        }
        autre => {
            let Some(p) = a.pointeur.clone() else { return };
            match autre {
                Action::Relatif { dx, dy } => p.motion(t, dx, dy),
                Action::Bouton { code, appuyé } => {
                    p.button(
                        t,
                        code,
                        if appuyé {
                            wl_pointer::ButtonState::Pressed
                        } else {
                            wl_pointer::ButtonState::Released
                        },
                    );
                    if appuyé {
                        if !a.boutons.contains(&code) {
                            a.boutons.push(code);
                        }
                    } else {
                        a.boutons.retain(|c| *c != code);
                    }
                }
                Action::Source(s) => p.axis_source(match s {
                    Source::Molette => wl_pointer::AxisSource::Wheel,
                    Source::Doigt => wl_pointer::AxisSource::Finger,
                }),
                Action::Axe { axe: x, valeur } => p.axis(t, axe(x), valeur),
                Action::Cran {
                    axe: x,
                    valeur,
                    pas,
                } => p.axis_discrete(t, axe(x), valeur, pas),
                Action::Arrêt(x) => p.axis_stop(t, axe(x)),
                _ => {}
            }
            a.dernier = Some(p);
        }
    }
}

/// Le puits des gestes du socle : un fil d'injection, connecté au
/// compositeur à la première session ouverte (et de nouveau après une
/// connexion perdue).
pub fn puits() -> tokio::sync::mpsc::UnboundedSender<Évènement> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Évènement>();
    let lancé = std::thread::Builder::new()
        .name("hyprdesk-injection".into())
        .spawn(move || {
            let mut inj: Option<Injecteur> = None;
            while let Some(é) = rx.blocking_recv() {
                if inj.is_none() && matches!(é, Évènement::Ouverte { .. }) {
                    match Injecteur::connecter() {
                        Ok(i) => {
                            let (clavier, pointeur, keymap) = i.moyens();
                            tracing::info!(
                                "injection : clavier virtuel {clavier}, pointeur virtuel {pointeur:?}, keymap {keymap}"
                            );
                            inj = Some(i);
                        }
                        Err(e) => tracing::warn!("injection impossible : {e}"),
                    }
                }
                if let Some(i) = inj.as_mut()
                    && let Err(e) = i.traiter(é)
                {
                    tracing::warn!("injection : {e}");
                    inj = None;
                }
            }
        });
    if let Err(e) = lancé {
        tracing::warn!("injection : fil non lancé : {e}");
    }
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn écran() -> Vec<Flux> {
        vec![Flux {
            id: 57,
            taille: (1920, 1080),
            source: 1,
            écran: Some("DP-1".into()),
        }]
    }

    #[test]
    fn gestes_du_pointeur_en_actions() {
        let rien = |_| None;
        assert_eq!(
            actions(&Geste::Mouvement { dx: 1.0, dy: 2.0 }, &[], rien),
            vec![Action::Relatif { dx: 1.0, dy: 2.0 }, Action::Cadre]
        );
        let a = actions(
            &Geste::Absolu {
                flux: 57,
                x: 960.0,
                y: 540.0,
            },
            &écran(),
            rien,
        );
        assert_eq!(a.len(), 2);
        let Action::Absolu(p) = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(
            (p.écran.as_str(), p.x, p.y, p.largeur),
            ("DP-1", 960, 540, 1920)
        );
        // Flux inconnu : rien.
        assert!(
            actions(
                &Geste::Absolu {
                    flux: 9,
                    x: 1.0,
                    y: 1.0
                },
                &écran(),
                rien
            )
            .is_empty()
        );
        assert_eq!(
            actions(
                &Geste::Bouton {
                    code: 0x110,
                    appuyé: true
                },
                &[],
                rien
            ),
            vec![
                Action::Bouton {
                    code: 0x110,
                    appuyé: true
                },
                Action::Cadre
            ]
        );
    }

    #[test]
    fn défilements_en_actions() {
        let rien = |_| None;
        assert_eq!(
            actions(
                &Geste::Défilement {
                    dx: 0.0,
                    dy: 3.0,
                    fin: false
                },
                &[],
                rien
            ),
            vec![
                Action::Source(Source::Doigt),
                Action::Axe {
                    axe: Axe::Vertical,
                    valeur: 3.0
                },
                Action::Cadre
            ]
        );
        let fin = actions(
            &Geste::Défilement {
                dx: 1.0,
                dy: 0.0,
                fin: true,
            },
            &[],
            rien,
        );
        assert_eq!(
            fin,
            vec![
                Action::Source(Source::Doigt),
                Action::Axe {
                    axe: Axe::Horizontal,
                    valeur: 1.0
                },
                Action::Arrêt(Axe::Vertical),
                Action::Arrêt(Axe::Horizontal),
                Action::Cadre
            ]
        );
        assert_eq!(
            actions(
                &Geste::Cran {
                    axe: Axe::Vertical,
                    pas: -2
                },
                &[],
                rien
            ),
            vec![
                Action::Source(Source::Molette),
                Action::Cran {
                    axe: Axe::Vertical,
                    valeur: -30.0,
                    pas: -2
                },
                Action::Cadre
            ]
        );
    }

    #[test]
    fn touches_et_symboles() {
        // `a` au niveau 0 (touche 30), `A` au niveau 1, `€` au niveau 2.
        let table = |k: u32| match k {
            0x61 => Some((30, 0)),
            0x41 => Some((30, 1)),
            0x20ac => Some((18, 2)),
            _ => None,
        };
        assert_eq!(
            actions(
                &Geste::Touche {
                    code: 30,
                    appuyé: true
                },
                &[],
                table
            ),
            vec![Action::Touche {
                code: 30,
                appuyé: true
            }]
        );
        assert_eq!(
            actions(
                &Geste::Symbole {
                    keysym: 0x61,
                    appuyé: false
                },
                &[],
                table
            ),
            vec![Action::Touche {
                code: 30,
                appuyé: false
            }]
        );
        assert_eq!(
            actions(
                &Geste::Symbole {
                    keysym: 0x41,
                    appuyé: true
                },
                &[],
                table
            ),
            vec![
                Action::Touche {
                    code: MAJ,
                    appuyé: true
                },
                Action::Touche {
                    code: 30,
                    appuyé: true
                }
            ]
        );
        assert_eq!(
            actions(
                &Geste::Symbole {
                    keysym: 0x41,
                    appuyé: false
                },
                &[],
                table
            ),
            vec![
                Action::Touche {
                    code: 30,
                    appuyé: false
                },
                Action::Touche {
                    code: MAJ,
                    appuyé: false
                }
            ]
        );
        // Troisième niveau, ou absent de la keymap : rien.
        for k in [0x20ac, 0x1234] {
            assert!(
                actions(
                    &Geste::Symbole {
                        keysym: k,
                        appuyé: true
                    },
                    &[],
                    table
                )
                .is_empty()
            );
        }
    }

    #[test]
    fn meilleure_touche() {
        assert_eq!(meilleure((30, 1), (40, 0)), (40, 0));
        assert_eq!(meilleure((30, 0), (20, 0)), (20, 0));
        assert_eq!(meilleure((20, 0), (30, 0)), (20, 0));
    }

    /// La keymap `us` de xkeyboard-config par libxkbcommon (chargée à
    /// l'exécution ; sans elle, rien n'est vérifié) : `a`, `A` (Maj),
    /// Entrée ; Maj enfoncée pose le modificateur Shift, relâchée le retire.
    #[test]
    fn keymap_us_par_libxkbcommon() {
        let Some(mut x) = Xkb::de_disposition("us") else {
            eprintln!("libxkbcommon ou xkeyboard-config absente : non vérifié");
            return;
        };
        assert_eq!(x.symbole(0x61), Some((30, 0)));
        assert_eq!(x.symbole(0x41), Some((30, 1)));
        assert_eq!(x.symbole(0xff0d), Some((28, 0)));
        let (d, _, _, _) = x.touche(MAJ, true);
        assert_ne!(d, 0);
        let (d, _, _, _) = x.touche(MAJ, false);
        assert_eq!(d, 0);
    }

    /// Banc manuel (jamais dans verify.sh) : l'injection dans un Hyprland
    /// imbriqué jetable SEULEMENT (`HYPRDESK_ESSAI_INJECTION=1`, sinon
    /// rien ; refusé sur le `XDG_RUNTIME_DIR` de la session). Un client
    /// d'essai de l'imbriqué (`cat` dans une kitty) écrit ce qu'il reçoit
    /// dans `HYPRDESK_ESSAI_TOUCHES` ; `HYPRDESK_ESSAI_ECRAN` nomme l'écran
    /// de l'imbriqué. Touches h, y, p, r, le keysym `A` (Maj par la keymap),
    /// Entrée : le client reçoit « hyprA ». Mouvement absolu au quart et aux
    /// trois quarts du flux : `hyprctl cursorpos` de l'imbriqué y est ; un
    /// mouvement relatif le décale. Fin : appareils détruits.
    #[test]
    #[ignore = "banc : Hyprland imbriqué jetable seulement"]
    fn injection_dans_un_imbrique() {
        if std::env::var("HYPRDESK_ESSAI_INJECTION").as_deref() != Ok("1") {
            return;
        }
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let wd = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        assert!(
            !rt.is_empty() && !rt.starts_with("/run/user/") && !wd.starts_with("/run/user/"),
            "session de l'utilisateur : banc refusé"
        );
        let écran = std::env::var("HYPRDESK_ESSAI_ECRAN").expect("HYPRDESK_ESSAI_ECRAN");
        let touches = std::env::var("HYPRDESK_ESSAI_TOUCHES").expect("HYPRDESK_ESSAI_TOUCHES");
        let mut i = Injecteur::connecter().unwrap();
        println!("moyens : {:?}", i.moyens());
        let s = "/org/freedesktop/portal/desktop/session/1_1/banc".to_string();
        let flux = vec![Flux {
            id: 7,
            taille: (1000, 1000),
            source: 1,
            écran: Some(écran.clone()),
        }];
        i.traiter(Évènement::Ouverte {
            session: s.clone(),
            types: bd::DISPONIBLES,
            flux,
        })
        .unwrap();
        let geste = |i: &mut Injecteur, g: Geste| {
            i.traiter(Évènement::Geste {
                session: s.clone(),
                geste: g,
            })
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        for code in [35, 21, 25, 19] {
            geste(
                &mut i,
                Geste::Touche {
                    code, appuyé: true
                },
            );
            geste(
                &mut i,
                Geste::Touche {
                    code,
                    appuyé: false,
                },
            );
        }
        for appuyé in [true, false] {
            geste(
                &mut i,
                Geste::Symbole {
                    keysym: 0x41,
                    appuyé,
                },
            );
        }
        for appuyé in [true, false] {
            geste(&mut i, Geste::Touche { code: 28, appuyé });
        }
        let mut reçu = String::new();
        for _ in 0..30 {
            reçu = std::fs::read_to_string(&touches).unwrap_or_default();
            if reçu.contains('\n') {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        println!("reçu par le client d'essai : {reçu:?}");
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
        geste(
            &mut i,
            Geste::Absolu {
                flux: 7,
                x: 250.0,
                y: 750.0,
            },
        );
        let a = curseur();
        geste(
            &mut i,
            Geste::Absolu {
                flux: 7,
                x: 750.0,
                y: 250.0,
            },
        );
        let b = curseur();
        geste(&mut i, Geste::Mouvement { dx: -40.0, dy: 0.0 });
        let c = curseur();
        println!("curseur : quart {a:?}, trois quarts {b:?}, après -40 en x {c:?}");
        i.traiter(Évènement::Fermée { session: s }).unwrap();
        assert_eq!(reçu, "hyprA\n");
        // Les trois quarts valent trois fois le quart (origine de l'écran
        // en 0, 0 dans l'imbriqué).
        assert!(
            (b.0 - 3.0 * a.0).abs() <= 2.0 && (a.1 - 3.0 * b.1).abs() <= 2.0,
            "{a:?} {b:?}"
        );
        assert!(c.0 < b.0 && (c.1 - b.1).abs() <= 1.0, "{b:?} {c:?}");
    }
}
