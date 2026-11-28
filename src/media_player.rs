//! Lecteur des sons et des vidéos du Coup d'œil (MLG-437) : `hyprdesk
//! media-player <fichier>`, un processus à part que le démon lance et tue.
//!
//! mpv lit le fichier par sa bibliothèque (libmpv, chargée à l'exécution par
//! `dlopen` : sans elle, le binaire démarre et le dit) et rend chaque image en
//! mémoire (rendu logiciel, `MPV_RENDER_API_TYPE_SW`), à la taille demandée ;
//! le son va droit à la sortie du système (PipeWire). Le lecteur écrit sur
//! stdout des messages encadrés — les trames RGBA, et l'état (position,
//! durée, pause, volume, titre…) — et lit ses commandes en lignes sur stdin.
//! stdin fermé (le démon l'a quitté) : il s'arrête.
//!
//! Dans un processus à part plutôt que dans le démon : la mémoire du
//! décodage (356 Mo pour une vidéo 1080p décodée par le GPU, mesuré) et les
//! bibliothèques de mpv partent avec lui, un plantage de libmpv ne fait pas
//! tomber le bureau, et arrêter la lecture, c'est tuer l'enfant. Le moteur a
//! été tranché sur mesures contre GStreamer (plan de MLG-437).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Grand côté le plus long d'une trame : au-delà, le rendu logiciel de mpv
/// ne tient plus le rythme sur une machine ordinaire.
pub const TRAME_MAX: u32 = 1920;
/// L'état part au plus tard à cet intervalle (la position avance).
pub const ÉTAT_INTERVALLE: Duration = Duration::from_millis(250);
/// Bibliothèques essayées, la version d'API 2 d'abord.
pub const BIBLIOTHÈQUES: [&str; 2] = ["libmpv.so.2", "libmpv.so"];
/// Étiquettes des messages du lecteur.
const ÉTIQUETTE_TRAME: u8 = b'T';
const ÉTIQUETTE_ÉTAT: u8 = b'E';
/// Plus long message accepté à la lecture (une trame de `TRAME_MAX` au
/// carré et son entête) : un flux corrompu ne fait pas allouer sans fin.
const MESSAGE_MAX: usize = (TRAME_MAX as usize) * (TRAME_MAX as usize) * 4 + 64;
/// Code de sortie quand libmpv manque.
pub const SORTIE_SANS_LIBMPV: u8 = 3;

/// Ce que le démon demande au lecteur, une ligne par commande sur stdin.
#[derive(Debug, Clone, PartialEq)]
pub enum Commande {
    Pause,
    Lecture,
    /// Lecture ↔ pause (clic, touche K) ; à la fin, reprend au début.
    Bascule,
    /// Va à cette position, en secondes depuis le début.
    Position(f64),
    /// Volume de mpv, de 0 à 100.
    Volume(f64),
    Muet(bool),
    /// Place que la fenêtre laisse à l'image : la trame y tient, aux
    /// proportions de la source.
    Boîte(u32, u32),
    /// Arrêt.
    Fin,
}

impl Commande {
    /// La ligne qui porte la commande (fin de ligne comprise).
    pub fn ligne(&self) -> String {
        match self {
            Commande::Pause => "pause\n".into(),
            Commande::Lecture => "play\n".into(),
            Commande::Bascule => "toggle\n".into(),
            Commande::Position(s) => format!("seek {:.3}\n", s.max(0.0)),
            Commande::Volume(v) => format!("volume {:.0}\n", volume_borné(*v)),
            Commande::Muet(m) => format!("mute {}\n", u8::from(*m)),
            Commande::Boîte(l, h) => format!("box {l} {h}\n"),
            Commande::Fin => "quit\n".into(),
        }
    }

    /// Relit une ligne de [`Commande::ligne`] ; `None` : ligne inconnue ou
    /// valeur illisible (ignorée par le lecteur).
    pub fn lire(ligne: &str) -> Option<Commande> {
        let mut mots = ligne.split_whitespace();
        let nombre = |m: Option<&str>| m?.parse::<f64>().ok().filter(|x| x.is_finite());
        let entier = |m: Option<&str>| m?.parse::<u32>().ok();
        let c = match mots.next()? {
            "pause" => Commande::Pause,
            "play" => Commande::Lecture,
            "toggle" => Commande::Bascule,
            "seek" => Commande::Position(nombre(mots.next())?.max(0.0)),
            "volume" => Commande::Volume(volume_borné(nombre(mots.next())?)),
            "mute" => Commande::Muet(match mots.next()? {
                "1" => true,
                "0" => false,
                _ => return None,
            }),
            "box" => Commande::Boîte(entier(mots.next())?, entier(mots.next())?),
            "quit" => Commande::Fin,
            _ => return None,
        };
        mots.next().is_none().then_some(c)
    }
}

/// Volume ramené entre 0 et 100 (mpv irait jusqu'à 130, en saturant).
pub fn volume_borné(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 100.0)
    } else {
        100.0
    }
}

/// Ce que le lecteur dit de la lecture.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct État {
    /// Le fichier est ouvert (durée, pistes connues).
    pub prêt: bool,
    pub durée: Option<f64>,
    pub position: f64,
    pub pause: bool,
    /// Arrivé au bout (la dernière image reste).
    pub fin: bool,
    pub volume: f64,
    pub muet: bool,
    pub titre: Option<String>,
    pub artiste: Option<String>,
    /// Taille de l'image de la source (vidéo, ou pochette d'un son).
    pub image: Option<(u32, u32)>,
    /// Cette image est une pochette (son), pas une vidéo.
    pub pochette: bool,
    /// libmpv est introuvable : rien ne se lit.
    pub sans_libmpv: bool,
    /// Le fichier n'a pas pu se lire (dit par mpv).
    pub erreur: Option<String>,
}

impl État {
    /// Une vidéo joue : la veille attend (pas un son, pas en pause, pas au
    /// bout).
    pub fn vidéo_qui_joue(&self) -> bool {
        self.prêt && self.image.is_some() && !self.pochette && !self.pause && !self.fin
    }
}

/// Un message du lecteur.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Image RGBA, `largeur × hauteur × 4` octets, alpha opaque.
    Trame {
        largeur: u32,
        hauteur: u32,
        rgba: Vec<u8>,
    },
    État(État),
}

/// Écrit une trame : étiquette, longueur, largeur, hauteur, pixels.
pub fn écrire_trame(
    w: &mut impl Write,
    largeur: u32,
    hauteur: u32,
    rgba: &[u8],
) -> io::Result<()> {
    let longueur = 8 + rgba.len() as u32;
    let mut tête = Vec::with_capacity(13);
    tête.push(ÉTIQUETTE_TRAME);
    tête.extend_from_slice(&longueur.to_le_bytes());
    tête.extend_from_slice(&largeur.to_le_bytes());
    tête.extend_from_slice(&hauteur.to_le_bytes());
    w.write_all(&tête)?;
    w.write_all(rgba)?;
    w.flush()
}

/// Écrit l'état (JSON) : étiquette, longueur, texte.
pub fn écrire_état(w: &mut impl Write, état: &État) -> io::Result<()> {
    let json = serde_json::to_vec(état).map_err(io::Error::other)?;
    let mut m = Vec::with_capacity(5 + json.len());
    m.push(ÉTIQUETTE_ÉTAT);
    m.extend_from_slice(&(json.len() as u32).to_le_bytes());
    m.extend_from_slice(&json);
    w.write_all(&m)?;
    w.flush()
}

/// Lit le message suivant ; fin du flux : `UnexpectedEof`.
pub fn lire_message(r: &mut impl Read) -> io::Result<Message> {
    let mut tête = [0u8; 5];
    r.read_exact(&mut tête)?;
    let mut corps = vec![0u8; longueur(&tête)?];
    r.read_exact(&mut corps)?;
    décoder(tête[0], corps)
}

/// [`lire_message`] sur un flux asynchrone (le démon lit le tube du
/// lecteur). Pas annulable en cours de lecture : un seul lecteur du flux.
pub async fn lire_message_async(
    r: &mut (impl tokio::io::AsyncRead + Unpin),
) -> io::Result<Message> {
    use tokio::io::AsyncReadExt;
    let mut tête = [0u8; 5];
    r.read_exact(&mut tête).await?;
    let mut corps = vec![0u8; longueur(&tête)?];
    r.read_exact(&mut corps).await?;
    décoder(tête[0], corps)
}

/// Longueur du corps d'après l'entête, bornée à [`MESSAGE_MAX`].
fn longueur(tête: &[u8; 5]) -> io::Result<usize> {
    let longueur = u32::from_le_bytes([tête[1], tête[2], tête[3], tête[4]]) as usize;
    if longueur > MESSAGE_MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message trop long",
        ));
    }
    Ok(longueur)
}

fn décoder(étiquette: u8, mut corps: Vec<u8>) -> io::Result<Message> {
    let longueur = corps.len();
    match étiquette {
        ÉTIQUETTE_TRAME if longueur >= 8 => {
            let largeur = u32::from_le_bytes([corps[0], corps[1], corps[2], corps[3]]);
            let hauteur = u32::from_le_bytes([corps[4], corps[5], corps[6], corps[7]]);
            if (largeur as usize) * (hauteur as usize) * 4 != longueur - 8 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "trame de taille fausse",
                ));
            }
            corps.drain(..8);
            Ok(Message::Trame {
                largeur,
                hauteur,
                rgba: corps,
            })
        }
        ÉTIQUETTE_ÉTAT => serde_json::from_slice(&corps)
            .map(Message::État)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "étiquette inconnue",
        )),
    }
}

/// Taille de trame d'une source dans une boîte : ses proportions gardées,
/// jamais plus grande que la source (un agrandissement ne coûte que du
/// processeur : l'interface étire l'image) ni que [`TRAME_MAX`]. Largeur
/// multiple de 16 (lignes alignées sur 64 octets, le chemin rapide du rendu
/// logiciel), hauteur paire ; jamais nulle.
pub fn taille_trame(boîte: (u32, u32), source: (u32, u32)) -> (u32, u32) {
    let (bl, bh) = (boîte.0.max(16) as f64, boîte.1.max(16) as f64);
    let (sl, sh) = (source.0.max(1) as f64, source.1.max(1) as f64);
    let borne = TRAME_MAX as f64;
    let échelle = (bl / sl).min(bh / sh).min(1.0).min(borne / sl.max(sh));
    let l = ((sl * échelle) as u32 / 16 * 16).max(16);
    // Hauteur tirée de la largeur arrondie : les proportions restent justes.
    let h = ((l as f64 * sh / sl) as u32 / 2 * 2).max(2);
    (l, h)
}

/// Options de `hyprdesk media-player`.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub fichier: PathBuf,
    pub boîte: (u32, u32),
    pub volume: f64,
    pub muet: bool,
    pub pause: bool,
    /// Retenir la veille tant qu'une vidéo joue (`--hold-idle` :
    /// `org.freedesktop.ScreenSaver.Inhibit`, voir [`geste_veille`]).
    pub veille: bool,
}

/// Arguments du lecteur, dans l'ordre où le démon les donne.
pub fn arguments(o: &Options) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = vec![
        "media-player".into(),
        "--box".into(),
        o.boîte.0.to_string().into(),
        o.boîte.1.to_string().into(),
        "--volume".into(),
        format!("{:.0}", volume_borné(o.volume)).into(),
    ];
    if o.muet {
        v.push("--mute".into());
    }
    if o.pause {
        v.push("--pause".into());
    }
    if o.veille {
        v.push("--hold-idle".into());
    }
    v.push("--".into());
    v.push(o.fichier.clone().into());
    v
}

/// Relit les arguments de `hyprdesk media-player` (sans le nom de la
/// sous-commande).
pub fn lire_arguments(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        fichier: PathBuf::new(),
        boîte: (820, 460),
        volume: 100.0,
        muet: false,
        pause: false,
        veille: false,
    };
    let mut fichier = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--box" => {
                let mut n = || it.next().and_then(|x| x.parse::<u32>().ok());
                o.boîte = (n().ok_or("--box L H")?, n().ok_or("--box L H")?);
            }
            "--volume" => {
                o.volume = volume_borné(
                    it.next()
                        .and_then(|x| x.parse::<f64>().ok())
                        .ok_or("--volume 0-100")?,
                );
            }
            "--mute" => o.muet = true,
            "--pause" => o.pause = true,
            "--hold-idle" => o.veille = true,
            "--" => {
                fichier = it.next().cloned();
                break;
            }
            x if x.starts_with("--") => return Err(format!("option inconnue : {x}")),
            x => fichier = Some(x.to_string()),
        }
    }
    o.fichier = PathBuf::from(fichier.ok_or("fichier manquant")?);
    Ok(o)
}

// ---------------------------------------------------------------------------
// Liaison libmpv, écrite à la main (aucune crate : consigne du dépôt).

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct Évènement {
    id: c_int,
    erreur: c_int,
    _réponse: u64,
    données: *mut c_void,
}

#[repr(C)]
struct FinDeFichier {
    raison: c_int,
    erreur: c_int,
}

const PARAM_FIN: c_int = 0;
const PARAM_API_TYPE: c_int = 1;
const PARAM_SW_SIZE: c_int = 17;
const PARAM_SW_FORMAT: c_int = 18;
const PARAM_SW_STRIDE: c_int = 19;
const PARAM_SW_POINTER: c_int = 20;
const FORMAT_FLAG: c_int = 3;
const FORMAT_DOUBLE: c_int = 5;
const ÉV_AUCUN: c_int = 0;
const ÉV_ARRÊT: c_int = 1;
const ÉV_FIN_DE_FICHIER: c_int = 7;
const ÉV_FICHIER_CHARGÉ: c_int = 8;
const RAISON_ERREUR: c_int = 4;
const MISE_À_JOUR_TRAME: u64 = 1;

type Rappel = unsafe extern "C" fn(*mut c_void);

/// Les fonctions de libmpv dont le lecteur se sert.
struct Lib {
    create: unsafe extern "C" fn() -> *mut c_void,
    initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    get_property: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    get_property_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    command: unsafe extern "C" fn(*mut c_void, *mut *const c_char) -> c_int,
    wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *mut Évènement,
    set_wakeup_callback: unsafe extern "C" fn(*mut c_void, Option<Rappel>, *mut c_void),
    terminate_destroy: unsafe extern "C" fn(*mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    render_create: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut RenderParam) -> c_int,
    render_set_update_callback: unsafe extern "C" fn(*mut c_void, Option<Rappel>, *mut c_void),
    render_update: unsafe extern "C" fn(*mut c_void) -> u64,
    render_render: unsafe extern "C" fn(*mut c_void, *mut RenderParam) -> c_int,
    render_free: unsafe extern "C" fn(*mut c_void),
}

/// Bibliothèques à essayer : celle de `HYPRDESK_LIBMPV` seule (une
/// installation hors des chemins du système), sinon [`BIBLIOTHÈQUES`].
pub fn bibliothèques(choisie: Option<&str>) -> Vec<String> {
    match choisie.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => vec![c.to_string()],
        None => BIBLIOTHÈQUES.iter().map(|s| s.to_string()).collect(),
    }
}

/// Le symbole `nom` de la bibliothèque ouverte, en pointeur de fonction `F`.
///
/// # Safety
///
/// `F` doit être le type de pointeur de fonction exact du symbole.
unsafe fn symbole<F: Copy>(poignée: *mut c_void, nom: &str) -> Option<F> {
    assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<*mut c_void>());
    let c = cstr(nom);
    // SAFETY : poignée rendue par dlopen.
    let p = unsafe { libc::dlsym(poignée, c.as_ptr()) };
    // SAFETY : même taille (vérifiée), type garanti par l'appelant.
    (!p.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, F>(&p) })
}

/// Charge libmpv ; `Err` : la bibliothèque, ou une de ses fonctions, manque.
fn charger() -> Result<Lib, String> {
    let noms = bibliothèques(std::env::var("HYPRDESK_LIBMPV").ok().as_deref());
    let mut poignée = std::ptr::null_mut();
    for nom in &noms {
        let c = cstr(nom);
        // SAFETY : dlopen d'une bibliothèque par son nom ou son chemin.
        poignée = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if !poignée.is_null() {
            break;
        }
    }
    if poignée.is_null() {
        return Err(noms.join(", "));
    }
    macro_rules! f {
        ($nom:literal) => {{
            // SAFETY : symbole de libmpv, typé par le champ de `Lib` d'après
            // client.h et render.h (API cliente 2).
            match unsafe { symbole(poignée, $nom) } {
                Some(f) => f,
                None => return Err($nom.to_string()),
            }
        }};
    }
    Ok(Lib {
        create: f!("mpv_create"),
        initialize: f!("mpv_initialize"),
        set_option_string: f!("mpv_set_option_string"),
        set_property_string: f!("mpv_set_property_string"),
        get_property: f!("mpv_get_property"),
        get_property_string: f!("mpv_get_property_string"),
        free: f!("mpv_free"),
        command: f!("mpv_command"),
        wait_event: f!("mpv_wait_event"),
        set_wakeup_callback: f!("mpv_set_wakeup_callback"),
        terminate_destroy: f!("mpv_terminate_destroy"),
        error_string: f!("mpv_error_string"),
        render_create: f!("mpv_render_context_create"),
        render_set_update_callback: f!("mpv_render_context_set_update_callback"),
        render_update: f!("mpv_render_context_update"),
        render_render: f!("mpv_render_context_render"),
        render_free: f!("mpv_render_context_free"),
    })
}

/// libmpv se charge (doctor : un processus de courte durée).
pub fn libmpv_présente() -> bool {
    charger().is_ok()
}

/// Un réveil partagé : rappels de mpv, commandes de stdin.
#[derive(Default)]
struct Réveil {
    drapeau: Mutex<bool>,
    cv: Condvar,
}

impl Réveil {
    fn sonne(&self) {
        if let Ok(mut d) = self.drapeau.lock() {
            *d = true;
            self.cv.notify_all();
        }
    }

    /// Attend un réveil, au plus `délai`.
    fn attend(&self, délai: Duration) {
        let Ok(d) = self.drapeau.lock() else {
            return;
        };
        let (mut d, _) = self
            .cv
            .wait_timeout_while(d, délai, |sonné| !*sonné)
            .unwrap_or_else(|e| e.into_inner());
        *d = false;
    }
}

unsafe extern "C" fn sonner(données: *mut c_void) {
    // SAFETY : `données` est un `Réveil` gardé en vie jusqu'à la fin du
    // processus (`Arc` volontairement jamais rendu).
    let r = unsafe { &*(données as *const Réveil) };
    r.sonne();
}

struct Mpv {
    lib: Lib,
    h: *mut c_void,
}

impl Mpv {
    fn option(&self, nom: &str, valeur: &str) {
        let (n, v) = (cstr(nom), cstr(valeur));
        // SAFETY : poignée valide, chaînes terminées par zéro.
        unsafe { (self.lib.set_option_string)(self.h, n.as_ptr(), v.as_ptr()) };
    }

    fn pose(&self, nom: &str, valeur: &str) {
        let (n, v) = (cstr(nom), cstr(valeur));
        // SAFETY : idem.
        unsafe { (self.lib.set_property_string)(self.h, n.as_ptr(), v.as_ptr()) };
    }

    fn double(&self, nom: &str) -> Option<f64> {
        let n = cstr(nom);
        let mut v = 0f64;
        // SAFETY : MPV_FORMAT_DOUBLE écrit un double.
        let r = unsafe {
            (self.lib.get_property)(self.h, n.as_ptr(), FORMAT_DOUBLE, &mut v as *mut f64 as _)
        };
        (r >= 0 && v.is_finite()).then_some(v)
    }

    fn drapeau(&self, nom: &str) -> Option<bool> {
        let n = cstr(nom);
        let mut v: c_int = 0;
        // SAFETY : MPV_FORMAT_FLAG écrit un int.
        let r = unsafe {
            (self.lib.get_property)(self.h, n.as_ptr(), FORMAT_FLAG, &mut v as *mut c_int as _)
        };
        (r >= 0).then_some(v != 0)
    }

    fn texte(&self, nom: &str) -> Option<String> {
        let n = cstr(nom);
        // SAFETY : chaîne allouée par mpv, rendue par mpv_free.
        unsafe {
            let p = (self.lib.get_property_string)(self.h, n.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().trim().to_string();
            (self.lib.free)(p as *mut c_void);
            (!s.is_empty()).then_some(s)
        }
    }

    fn commande(&self, mots: &[&str]) {
        let c: Vec<CString> = mots.iter().map(|m| cstr(m)).collect();
        let mut p: Vec<*const c_char> = c.iter().map(|c| c.as_ptr()).collect();
        p.push(std::ptr::null());
        // SAFETY : tableau terminé par NULL, chaînes vivantes pendant l'appel.
        unsafe { (self.lib.command)(self.h, p.as_mut_ptr()) };
    }

    fn erreur(&self, code: c_int) -> String {
        // SAFETY : chaîne statique de mpv.
        unsafe {
            let p = (self.lib.error_string)(code);
            if p.is_null() {
                code.to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    fn état(&self, base: &État) -> État {
        let image = match (self.double("dwidth"), self.double("dheight")) {
            (Some(l), Some(h)) if l >= 1.0 && h >= 1.0 => Some((l as u32, h as u32)),
            _ => None,
        };
        État {
            prêt: base.prêt,
            durée: self.double("duration").filter(|d| *d > 0.0),
            position: self.double("time-pos").unwrap_or(0.0).max(0.0),
            pause: self.drapeau("pause").unwrap_or(false),
            fin: self.drapeau("eof-reached").unwrap_or(false),
            volume: self.double("volume").map(volume_borné).unwrap_or(100.0),
            muet: self.drapeau("mute").unwrap_or(false),
            titre: self.texte("metadata/by-key/title"),
            artiste: self
                .texte("metadata/by-key/artist")
                .or_else(|| self.texte("metadata/by-key/album_artist")),
            image,
            pochette: self.texte("current-tracks/video/albumart").as_deref() == Some("yes")
                || self.texte("current-tracks/video/image").as_deref() == Some("yes"),
            sans_libmpv: false,
            erreur: base.erreur.clone(),
        }
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("sans zéro")
}

/// Taille de trame voulue, partagée avec le fil du rendu (largeur << 32 |
/// hauteur ; 0 : pas d'image).
fn emballe((l, h): (u32, u32)) -> u64 {
    ((l as u64) << 32) | h as u64
}

fn déballe(v: u64) -> Option<(u32, u32)> {
    (v != 0).then_some(((v >> 32) as u32, v as u32))
}

/// Tampon aligné sur 64 octets (rendu logiciel rapide).
struct Tampon {
    brut: Vec<u8>,
    début: usize,
    taille: usize,
}

impl Tampon {
    fn new(taille: usize) -> Self {
        let brut = vec![0u8; taille + 64];
        let début = brut.as_ptr().align_offset(64);
        Tampon {
            brut,
            début,
            taille,
        }
    }

    fn tranche(&mut self) -> &mut [u8] {
        &mut self.brut[self.début..self.début + self.taille]
    }
}

// ---------------------------------------------------------------------------
// Veille retenue pendant une vidéo.
//
// Le lecteur demande lui-même à l'économiseur d'écran freedesktop
// (`org.freedesktop.ScreenSaver`, tenu par hypridle) de retenir la veille,
// comme Firefox, Chromium ou VLC (`crate::idle_video`) : la sortie `libmpv`
// de mpv ne le fait pas, elle n'a pas de fenêtre. Retenue tant qu'une vidéo
// joue (`État::vidéo_qui_joue`), rendue à la pause, à la fin et à l'arrêt ;
// lecteur tué, sa connexion au bus tombe et hypridle lâche la retenue de
// lui-même (« App with owner … disconnected »). Personne ne tient le nom :
// rien, et aucun service démarré pour l'occasion.

/// Nom de bus, chemin et interface de l'économiseur d'écran freedesktop.
pub const ÉCONOMISEUR: &str = "org.freedesktop.ScreenSaver";
const ÉCONOMISEUR_CHEMIN: &str = "/org/freedesktop/ScreenSaver";
/// Raison donnée avec la retenue (lue par hypridle, dans son journal).
const RAISON_VEILLE: &str = "Quick Look: video playing";
/// Un appel au bus qui ne répond pas ne retient pas le lecteur.
const APPEL_MAX: Duration = Duration::from_secs(2);

/// Ce que la veille demande : la retenir, ou la rendre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Geste {
    Retenir,
    Rendre,
}

/// Le geste à faire, d'après la retenue tenue et celle voulue (une vidéo
/// joue) ; rien si les deux concordent.
pub fn geste_veille(tenue: bool, voulue: bool) -> Option<Geste> {
    match (tenue, voulue) {
        (false, true) => Some(Geste::Retenir),
        (true, false) => Some(Geste::Rendre),
        _ => None,
    }
}

/// Le fil de la retenue : il suit la valeur voulue, et rend la retenue
/// quand on le quitte (expéditeur lâché).
struct Veille {
    voulue: tokio::sync::watch::Sender<bool>,
    fil: std::thread::JoinHandle<()>,
}

impl Veille {
    fn lancer() -> Option<Veille> {
        let (voulue, mut rx) = tokio::sync::watch::channel(false);
        let fil = std::thread::Builder::new()
            .name("veille".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let (mut conn, mut cookie) = (None, None);
                    loop {
                        let fini = rx.changed().await.is_err();
                        let veut = !fini && *rx.borrow_and_update();
                        match geste_veille(cookie.is_some(), veut) {
                            Some(Geste::Retenir) => cookie = retenir(&mut conn).await,
                            Some(Geste::Rendre) => {
                                if let (Some(c), Some(k)) = (conn.as_ref(), cookie.take()) {
                                    rendre(c, k).await;
                                }
                            }
                            None => {}
                        }
                        if fini {
                            break;
                        }
                    }
                });
            })
            .ok()?;
        Some(Veille { voulue, fil })
    }

    /// Une vidéo joue, ou plus : la retenue suit.
    fn suivre(&self, joue: bool) {
        self.voulue.send_if_modified(|v| {
            let changé = *v != joue;
            *v = joue;
            changé
        });
    }

    /// Rend la retenue et attend que ce soit fait (borné par [`APPEL_MAX`]).
    fn finir(self) {
        drop(self.voulue);
        let _ = self.fil.join();
    }
}

/// `Inhibit` de l'économiseur : son cookie, ou rien (bus absent, nom sans
/// propriétaire, refus).
async fn retenir(conn: &mut Option<zbus::Connection>) -> Option<u32> {
    if conn.is_none() {
        *conn = tokio::time::timeout(APPEL_MAX, zbus::Connection::session())
            .await
            .ok()?
            .ok();
    }
    let c = conn.as_ref()?;
    // Sans propriétaire, pas d'appel : il démarrerait un service par
    // activation D-Bus.
    let nom = zbus::names::BusName::try_from(ÉCONOMISEUR).ok()?;
    let bus = zbus::fdo::DBusProxy::new(c).await.ok()?;
    let tenu = tokio::time::timeout(APPEL_MAX, bus.name_has_owner(nom))
        .await
        .ok()?
        .ok()?;
    if !tenu {
        eprintln!("hyprdesk media-player : {ÉCONOMISEUR} sans propriétaire, veille non retenue");
        return None;
    }
    let r = tokio::time::timeout(
        APPEL_MAX,
        c.call_method(
            Some(ÉCONOMISEUR),
            ÉCONOMISEUR_CHEMIN,
            Some(ÉCONOMISEUR),
            "Inhibit",
            &("hyprdesk", RAISON_VEILLE),
        ),
    )
    .await
    .ok()?;
    match r {
        Ok(m) => m.body().deserialize::<u32>().ok(),
        Err(e) => {
            eprintln!("hyprdesk media-player : {ÉCONOMISEUR}.Inhibit : {e}");
            None
        }
    }
}

/// `UnInhibit` du cookie.
async fn rendre(c: &zbus::Connection, cookie: u32) {
    let _ = tokio::time::timeout(
        APPEL_MAX,
        c.call_method(
            Some(ÉCONOMISEUR),
            ÉCONOMISEUR_CHEMIN,
            Some(ÉCONOMISEUR),
            "UnInhibit",
            &(cookie,),
        ),
    )
    .await;
}

/// `hyprdesk media-player [--box L H] [--volume V] [--mute] [--pause]
/// [--hold-idle] [--] <fichier>`.
pub fn cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    let o = match lire_arguments(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("hyprdesk media-player : {e}");
            return ExitCode::from(2);
        }
    };
    let sortie = Arc::new(Mutex::new(io::stdout()));
    let dire = |é: &État| {
        sortie
            .lock()
            .map_err(|_| io::Error::other("verrou"))
            .and_then(|mut s| écrire_état(&mut *s, é))
    };
    let lib = match charger() {
        Ok(l) => l,
        Err(manque) => {
            eprintln!("hyprdesk media-player : libmpv introuvable ({manque})");
            let _ = dire(&État {
                sans_libmpv: true,
                ..Default::default()
            });
            return ExitCode::from(SORTIE_SANS_LIBMPV);
        }
    };
    // mpv exige LC_NUMERIC=C (lecture des nombres de ses options).
    // SAFETY : avant tout autre fil.
    unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
    // SAFETY : fonction sans argument de libmpv.
    let h = unsafe { (lib.create)() };
    if h.is_null() {
        eprintln!("hyprdesk media-player : mpv_create");
        return ExitCode::FAILURE;
    }
    let mpv = Mpv { lib, h };
    for (k, v) in [
        ("vo", "libmpv"),
        ("config", "no"),
        ("terminal", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("osc", "no"),
        ("hwdec", "auto-safe"),
        ("keep-open", "yes"),
        ("idle", "yes"),
        ("audio-client-name", "hyprdesk-quicklook"),
        ("title", "hyprdesk-quicklook"),
    ] {
        mpv.option(k, v);
    }
    mpv.option("volume", &format!("{:.0}", o.volume));
    mpv.option("mute", if o.muet { "yes" } else { "no" });
    mpv.option("pause", if o.pause { "yes" } else { "no" });
    // SAFETY : poignée créée ci-dessus.
    let r = unsafe { (mpv.lib.initialize)(mpv.h) };
    if r < 0 {
        eprintln!("hyprdesk media-player : mpv_initialize : {}", mpv.erreur(r));
        return ExitCode::FAILURE;
    }
    let réveil: &'static Réveil = Box::leak(Box::default());
    let rendu_réveil: &'static Réveil = Box::leak(Box::default());
    let sw = c"sw";
    let mut params = [
        RenderParam {
            kind: PARAM_API_TYPE,
            data: sw.as_ptr() as *mut c_void,
        },
        RenderParam {
            kind: PARAM_FIN,
            data: std::ptr::null_mut(),
        },
    ];
    let mut ctx = std::ptr::null_mut();
    // SAFETY : paramètres terminés par PARAM_FIN.
    let r = unsafe { (mpv.lib.render_create)(&mut ctx, mpv.h, params.as_mut_ptr()) };
    if r < 0 || ctx.is_null() {
        eprintln!(
            "hyprdesk media-player : mpv_render_context_create : {}",
            mpv.erreur(r)
        );
        // SAFETY : poignée valide.
        unsafe { (mpv.lib.terminate_destroy)(mpv.h) };
        return ExitCode::FAILURE;
    }
    // SAFETY : les réveils vivent jusqu'à la fin du processus.
    unsafe {
        (mpv.lib.set_wakeup_callback)(mpv.h, Some(sonner), réveil as *const Réveil as _);
        (mpv.lib.render_set_update_callback)(ctx, Some(sonner), rendu_réveil as *const Réveil as _);
    }

    // Commandes lues sur stdin, à part ; stdin fermé : fin.
    let commandes: Arc<Mutex<Vec<Commande>>> = Arc::default();
    {
        let commandes = commandes.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for ligne in io::stdin().lock().lines() {
                let Ok(ligne) = ligne else { break };
                if let Some(c) = Commande::lire(&ligne)
                    && let Ok(mut v) = commandes.lock()
                {
                    v.push(c);
                }
                réveil.sonne();
            }
            if let Ok(mut v) = commandes.lock() {
                v.push(Commande::Fin);
            }
            réveil.sonne();
        });
    }

    // Rendu à part (render.h le recommande) : une trame à chaque mise à jour,
    // à la taille voulue.
    let voulue = Arc::new(AtomicU64::new(0));
    let arrêt = Arc::new(AtomicBool::new(false));
    let fil_rendu = {
        let (voulue, arrêt, sortie) = (voulue.clone(), arrêt.clone(), sortie.clone());
        let (update, render) = (mpv.lib.render_update, mpv.lib.render_render);
        let ctx = ctx as usize;
        std::thread::spawn(move || {
            let ctx = ctx as *mut c_void;
            let mut tampon: Option<((u32, u32), Tampon)> = None;
            let fmt = c"rgb0";
            // Une image est arrivée de mpv ; la suivante attend d'être rendue ;
            // taille de la dernière rendue. Une image unique (pochette) qui
            // arrive avant que sa taille soit connue, ou une boîte changée,
            // est rendue de nouveau : mpv redessine son image courante.
            let (mut vue, mut en_attente, mut rendue) = (false, false, None);
            while !arrêt.load(Ordering::SeqCst) {
                rendu_réveil.attend(Duration::from_millis(100));
                // SAFETY : contexte valide tant que `arrêt` est faux (libéré
                // après la fin de ce fil).
                let drapeaux = unsafe { update(ctx) };
                if drapeaux & MISE_À_JOUR_TRAME != 0 {
                    vue = true;
                    en_attente = true;
                }
                let Some((l, h)) = déballe(voulue.load(Ordering::SeqCst)) else {
                    continue;
                };
                if vue && rendue != Some((l, h)) {
                    en_attente = true;
                }
                if !en_attente {
                    continue;
                }
                en_attente = false;
                rendue = Some((l, h));
                if tampon.as_ref().is_none_or(|(t, _)| *t != (l, h)) {
                    tampon = Some(((l, h), Tampon::new(l as usize * h as usize * 4)));
                }
                let Some((_, t)) = tampon.as_mut() else {
                    continue;
                };
                let mut taille = [l as c_int, h as c_int];
                let mut pas: usize = l as usize * 4;
                let pixels = t.tranche();
                let mut p = [
                    RenderParam {
                        kind: PARAM_SW_SIZE,
                        data: taille.as_mut_ptr() as _,
                    },
                    RenderParam {
                        kind: PARAM_SW_FORMAT,
                        data: fmt.as_ptr() as *mut c_void,
                    },
                    RenderParam {
                        kind: PARAM_SW_STRIDE,
                        data: &mut pas as *mut usize as _,
                    },
                    RenderParam {
                        kind: PARAM_SW_POINTER,
                        data: pixels.as_mut_ptr() as _,
                    },
                    RenderParam {
                        kind: PARAM_FIN,
                        data: std::ptr::null_mut(),
                    },
                ];
                // SAFETY : tampon de `pas × h` octets, aligné sur 64.
                if unsafe { render(ctx, p.as_mut_ptr()) } < 0 {
                    continue;
                }
                // « rgb0 » : le quatrième octet est indéfini ; opaque.
                for px in pixels.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
                let écrit = sortie
                    .lock()
                    .map_err(|_| io::Error::other("verrou"))
                    .and_then(|mut s| écrire_trame(&mut *s, l, h, pixels));
                if écrit.is_err() {
                    // Le démon ne lit plus : fin.
                    arrêt.store(true, Ordering::SeqCst);
                    réveil.sonne();
                }
            }
        })
    };

    let veille = o.veille.then(Veille::lancer).flatten();
    let fichier = o.fichier.to_string_lossy().into_owned();
    mpv.commande(&["loadfile", &fichier, "replace"]);
    let mut boîte = o.boîte;
    let mut base = État::default();
    let mut dernier: Option<État> = None;
    let mut envoyé = Instant::now() - ÉTAT_INTERVALLE;
    let mut code = ExitCode::SUCCESS;
    'boucle: loop {
        réveil.attend(ÉTAT_INTERVALLE);
        if arrêt.load(Ordering::SeqCst) {
            break;
        }
        // Évènements de mpv.
        loop {
            // SAFETY : délai nul, poignée valide ; l'évènement vit jusqu'au
            // prochain appel.
            let é = unsafe { &*(mpv.lib.wait_event)(mpv.h, 0.0) };
            match é.id {
                ÉV_AUCUN => break,
                ÉV_ARRÊT => break 'boucle,
                ÉV_FIN_DE_FICHIER if !é.données.is_null() => {
                    // SAFETY : données d'un MPV_EVENT_END_FILE.
                    let f = unsafe { &*(é.données as *const FinDeFichier) };
                    if f.raison == RAISON_ERREUR {
                        base.erreur = Some(mpv.erreur(f.erreur));
                        base.prêt = false;
                        let _ = dire(&mpv.état(&base));
                        code = ExitCode::FAILURE;
                        break 'boucle;
                    }
                }
                ÉV_FICHIER_CHARGÉ => base.prêt = true,
                _ => {}
            }
        }
        let reçues = commandes
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default();
        for c in reçues {
            match c {
                Commande::Pause => mpv.pose("pause", "yes"),
                Commande::Lecture => mpv.pose("pause", "no"),
                Commande::Bascule => {
                    if mpv.drapeau("eof-reached") == Some(true) {
                        mpv.commande(&["seek", "0", "absolute"]);
                        mpv.pose("pause", "no");
                    } else {
                        mpv.commande(&["cycle", "pause"]);
                    }
                }
                Commande::Position(s) => {
                    mpv.commande(&["seek", &format!("{s:.3}"), "absolute+exact"])
                }
                Commande::Volume(v) => mpv.pose("volume", &format!("{v:.0}")),
                Commande::Muet(m) => mpv.pose("mute", if m { "yes" } else { "no" }),
                Commande::Boîte(l, h) => boîte = (l, h),
                Commande::Fin => break 'boucle,
            }
        }
        let é = mpv.état(&base);
        if let Some(v) = &veille {
            v.suivre(é.vidéo_qui_joue());
        }
        let taille = é.image.map(|s| taille_trame(boîte, s));
        voulue.store(taille.map(emballe).unwrap_or(0), Ordering::SeqCst);
        if taille.is_some() {
            rendu_réveil.sonne();
        }
        // L'état part s'il change (position à part), et à chaque intervalle.
        let changé = dernier.as_ref().is_none_or(|d| {
            let mut a = d.clone();
            a.position = é.position;
            a != é
        });
        if changé || envoyé.elapsed() >= ÉTAT_INTERVALLE {
            if dire(&é).is_err() {
                break;
            }
            envoyé = Instant::now();
            dernier = Some(é);
        }
    }
    arrêt.store(true, Ordering::SeqCst);
    rendu_réveil.sonne();
    // La veille rendue d'abord : la dernière image peut attendre.
    if let Some(v) = veille {
        v.finir();
    }
    let _ = fil_rendu.join();
    // SAFETY : plus aucun fil ne touche au contexte ni à la poignée.
    unsafe {
        (mpv.lib.render_free)(ctx);
        (mpv.lib.terminate_destroy)(mpv.h);
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commandes_aller_retour() {
        for c in [
            Commande::Pause,
            Commande::Lecture,
            Commande::Bascule,
            Commande::Position(12.5),
            Commande::Volume(40.0),
            Commande::Muet(true),
            Commande::Muet(false),
            Commande::Boîte(820, 460),
            Commande::Fin,
        ] {
            assert_eq!(Commande::lire(&c.ligne()), Some(c.clone()), "{c:?}");
        }
        // Bornes : volume ramené, position négative à zéro.
        assert_eq!(Commande::lire("volume 250"), Some(Commande::Volume(100.0)));
        assert_eq!(Commande::lire("seek -3"), Some(Commande::Position(0.0)));
        assert_eq!(Commande::Volume(-5.0).ligne(), "volume 0\n");
        // Illisibles : ignorées.
        for l in [
            "",
            "danse",
            "seek",
            "seek x",
            "seek NaN",
            "mute 2",
            "box 10",
            "box a b",
            "pause maintenant",
        ] {
            assert_eq!(Commande::lire(l), None, "{l:?}");
        }
    }

    #[test]
    fn messages_aller_retour() {
        let mut flux = Vec::new();
        let pixels: Vec<u8> = (0..2 * 3 * 4).map(|i| i as u8).collect();
        écrire_trame(&mut flux, 2, 3, &pixels).unwrap();
        let é = État {
            prêt: true,
            durée: Some(20.0),
            position: 3.5,
            volume: 40.0,
            titre: Some("Chanson d'essai".into()),
            artiste: Some("Artiste Témoin".into()),
            image: Some((300, 300)),
            pochette: true,
            ..Default::default()
        };
        écrire_état(&mut flux, &é).unwrap();
        let mut r = flux.as_slice();
        assert_eq!(
            lire_message(&mut r).unwrap(),
            Message::Trame {
                largeur: 2,
                hauteur: 3,
                rgba: pixels
            }
        );
        assert_eq!(lire_message(&mut r).unwrap(), Message::État(é));
        // Fin du flux.
        assert_eq!(
            lire_message(&mut r).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn messages_lus_en_asynchrone() {
        let mut flux = Vec::new();
        écrire_trame(&mut flux, 1, 1, &[1, 2, 3, 255]).unwrap();
        écrire_état(&mut flux, &État::default()).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut r = flux.as_slice();
            assert!(matches!(
                lire_message_async(&mut r).await.unwrap(),
                Message::Trame { largeur: 1, .. }
            ));
            assert_eq!(
                lire_message_async(&mut r).await.unwrap(),
                Message::État(État::default())
            );
            assert!(lire_message_async(&mut r).await.is_err());
        });
    }

    #[test]
    fn messages_faux_refusés() {
        // Trame dont les pixels ne font pas largeur × hauteur × 4.
        let mut flux = vec![b'T'];
        flux.extend_from_slice(&12u32.to_le_bytes());
        flux.extend_from_slice(&2u32.to_le_bytes());
        flux.extend_from_slice(&2u32.to_le_bytes());
        flux.extend_from_slice(&[0; 4]);
        assert!(lire_message(&mut flux.as_slice()).is_err());
        // Longueur démesurée : refusée sans allouer.
        let mut flux = vec![b'T'];
        flux.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            lire_message(&mut flux.as_slice()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        // Étiquette inconnue.
        let mut flux = vec![b'?'];
        flux.extend_from_slice(&0u32.to_le_bytes());
        assert!(lire_message(&mut flux.as_slice()).is_err());
    }

    #[test]
    fn trame_aux_proportions_de_la_source() {
        // 1080p dans la fenêtre : réduite, proportions gardées, largeur
        // multiple de 16, hauteur paire.
        let (l, h) = taille_trame((820, 560), (1920, 1080));
        assert_eq!((l, h), (816, 458));
        // Pochette carrée : carrée (largeur arrondie à 16, hauteur suivie).
        assert_eq!(taille_trame((640, 480), (300, 300)), (288, 288));
        assert_eq!(l % 16, 0);
        // Source plus petite que la boîte : jamais agrandie.
        assert_eq!(taille_trame((820, 560), (320, 240)), (320, 240));
        // Portrait : la hauteur borne.
        let (l, h) = taille_trame((820, 560), (1080, 1920));
        assert!(h <= 560 && l <= 820 && h % 2 == 0);
        // 4K dans une grande boîte : bornée à TRAME_MAX.
        let (l, _) = taille_trame((5000, 5000), (3840, 2160));
        assert!(l <= TRAME_MAX);
        // Boîte ou source nulle : jamais nulle.
        let (l, h) = taille_trame((0, 0), (0, 0));
        assert!(l >= 16 && h >= 2);
    }

    #[test]
    fn arguments_aller_retour() {
        let o = Options {
            fichier: PathBuf::from("/tmp/-film étrange.mkv"),
            boîte: (800, 450),
            volume: 35.0,
            muet: true,
            pause: false,
            veille: true,
        };
        let a: Vec<String> = arguments(&o)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(a[0], "media-player");
        assert_eq!(lire_arguments(&a[1..]).unwrap(), o);
        // Défauts, et erreurs dites.
        let d = lire_arguments(&["son.mp3".into()]).unwrap();
        assert_eq!((d.volume, d.muet, d.pause), (100.0, false, false));
        // La veille n'est retenue que sur demande.
        assert!(!d.veille);
        let sans = Options {
            veille: false,
            ..o.clone()
        };
        let a: Vec<String> = arguments(&sans)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(!a.iter().any(|x| x == "--hold-idle"));
        assert_eq!(lire_arguments(&a[1..]).unwrap(), sans);
        assert!(lire_arguments(&[]).is_err());
        assert!(lire_arguments(&["--box".into(), "8".into()]).is_err());
        assert!(lire_arguments(&["--danse".into(), "a".into()]).is_err());
    }

    #[test]
    fn vidéo_qui_joue() {
        let joue = État {
            prêt: true,
            image: Some((1920, 1080)),
            ..Default::default()
        };
        assert!(joue.vidéo_qui_joue());
        for é in [
            État {
                pause: true,
                ..joue.clone()
            },
            État {
                fin: true,
                ..joue.clone()
            },
            // Un son, même avec pochette, ne retient pas la veille.
            État {
                pochette: true,
                ..joue.clone()
            },
            État {
                image: None,
                ..joue.clone()
            },
            État {
                prêt: false,
                ..joue.clone()
            },
        ] {
            assert!(!é.vidéo_qui_joue(), "{é:?}");
        }
    }

    #[test]
    fn veille_retenue_puis_rendue() {
        // Une vidéo démarre : retenir ; elle joue encore : rien ; pause, fin
        // ou arrêt : rendre ; rien de tenu, rien de voulu : rien.
        assert_eq!(geste_veille(false, true), Some(Geste::Retenir));
        assert_eq!(geste_veille(true, true), None);
        assert_eq!(geste_veille(true, false), Some(Geste::Rendre));
        assert_eq!(geste_veille(false, false), None);
        // Le fil suit l'état du lecteur : pause → rendue, reprise → retenue.
        let joue = État {
            prêt: true,
            image: Some((640, 360)),
            ..Default::default()
        };
        let pause = État {
            pause: true,
            ..joue.clone()
        };
        let mut tenue = false;
        let mut gestes = Vec::new();
        for é in [&joue, &joue, &pause, &joue] {
            if let Some(g) = geste_veille(tenue, é.vidéo_qui_joue()) {
                tenue = g == Geste::Retenir;
                gestes.push(g);
            }
        }
        assert_eq!(gestes, [Geste::Retenir, Geste::Rendre, Geste::Retenir]);
    }

    #[test]
    fn bibliothèque_choisie() {
        assert_eq!(bibliothèques(None), ["libmpv.so.2", "libmpv.so"]);
        assert_eq!(bibliothèques(Some("  ")), ["libmpv.so.2", "libmpv.so"]);
        assert_eq!(
            bibliothèques(Some("/opt/mpv/libmpv.so.2")),
            ["/opt/mpv/libmpv.so.2"]
        );
    }

    #[test]
    fn taille_emballée() {
        assert_eq!(déballe(emballe((816, 460))), Some((816, 460)));
        assert_eq!(déballe(0), None);
    }
}
