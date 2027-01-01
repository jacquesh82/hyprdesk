//! Couleurs par écran (Réglages → Couleurs des écrans) : luminosité,
//! contraste, gamma, gain de chaque canal, et fichier de calibration.
//!
//! - Les réglages deviennent une table gamma (LUT) par écran, posée par le
//!   protocole `wlr-gamma-control-unstable-v1` que Hyprland implémente : un
//!   fil du démon tient une connexion Wayland à lui, et garde la table tant
//!   qu'il vit (Hyprland rend la table d'origine quand il la lâche, ou quand
//!   l'écran revient aux réglages neutres).
//! - Un fichier `.cal` (ArgyllCMS, `dispcal`) est lu et ses courbes viennent
//!   après les réglages dans la table.
//! - Un profil `.icc` / `.icm` passe par l'option `icc` de Hyprland
//!   (monitors.lua, `crate::screens`), qui en applique aussi les courbes.
//!
//! Hyprland peut refuser la table d'un écran : un autre programme la tient
//! (wlsunset, gammastep…), un profil ICC en a déjà posé une, ou l'écran n'en
//! a pas. Il ne dit pas pourquoi ; `refusal_reason` le cherche, et
//! `hyprdesk colors diag` sonde chaque écran.

use std::collections::{BTreeMap, HashMap};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex, mpsc};

use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};

/// Réglages de couleur d'un écran.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjust {
    /// Décalage ajouté (−0.5 … 0.5 ; 0 : neutre).
    pub brightness: f32,
    /// Pente autour du gris moyen (0.5 … 1.5 ; 1 : neutre).
    pub contrast: f32,
    /// Gamma (0.4 … 2.5 ; 1 : neutre ; plus grand : tons moyens plus clairs).
    pub gamma: f32,
    /// Gain de chaque canal (0.5 … 1.5 ; 1 : neutre).
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    /// Gamma de chaque canal (courbe de couleurs ; 1 : neutre).
    pub gamma_red: f32,
    pub gamma_green: f32,
    pub gamma_blue: f32,
    /// Fichier de calibration : `.cal` (courbes, ici) ou `.icc` / `.icm`
    /// (profil, par Hyprland) ; vide : aucun.
    pub calibration: String,
}

impl Default for Adjust {
    fn default() -> Self {
        Adjust {
            brightness: 0.0,
            contrast: 1.0,
            gamma: 1.0,
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            gamma_red: 1.0,
            gamma_green: 1.0,
            gamma_blue: 1.0,
            calibration: String::new(),
        }
    }
}

/// Champs réglables : (clé, libellé, minimum, maximum, neutre).
pub const FIELDS: &[(&str, &str, f32, f32, f32)] = &[
    ("brightness", "Luminosité", -0.5, 0.5, 0.0),
    ("contrast", "Contraste", 0.5, 1.5, 1.0),
    ("gamma", "Gamma", 0.4, 2.5, 1.0),
    ("red", "Rouge", 0.5, 1.5, 1.0),
    ("green", "Vert", 0.5, 1.5, 1.0),
    ("blue", "Bleu", 0.5, 1.5, 1.0),
    ("gamma_red", "Gamma rouge", 0.4, 2.5, 1.0),
    ("gamma_green", "Gamma vert", 0.4, 2.5, 1.0),
    ("gamma_blue", "Gamma bleu", 0.4, 2.5, 1.0),
];

impl Adjust {
    pub fn get(&self, key: &str) -> Option<f32> {
        Some(match key {
            "brightness" => self.brightness,
            "contrast" => self.contrast,
            "gamma" => self.gamma,
            "red" => self.red,
            "green" => self.green,
            "blue" => self.blue,
            "gamma_red" => self.gamma_red,
            "gamma_green" => self.gamma_green,
            "gamma_blue" => self.gamma_blue,
            _ => return None,
        })
    }

    /// Pose un champ (borné) ; faux si la clé est inconnue.
    pub fn set(&mut self, key: &str, v: f32) -> bool {
        let Some(&(_, _, lo, hi, _)) = FIELDS.iter().find(|f| f.0 == key) else {
            return false;
        };
        let v = if v.is_finite() {
            v.clamp(lo, hi)
        } else {
            return false;
        };
        match key {
            "brightness" => self.brightness = v,
            "contrast" => self.contrast = v,
            "gamma" => self.gamma = v,
            "red" => self.red = v,
            "green" => self.green = v,
            "blue" => self.blue = v,
            "gamma_red" => self.gamma_red = v,
            "gamma_green" => self.gamma_green = v,
            "gamma_blue" => self.gamma_blue = v,
            _ => return false,
        }
        true
    }

    /// Courbes à poser : les réglages ne sont pas neutres, ou un `.cal`.
    pub fn needs_table(&self) -> bool {
        !self.neutral_values() || is_cal(&self.calibration)
    }

    /// Tous les curseurs à leur valeur neutre.
    pub fn neutral_values(&self) -> bool {
        FIELDS
            .iter()
            .all(|(k, _, _, _, n)| self.get(k).is_some_and(|v| (v - n).abs() < 1e-3))
    }

    /// Rien de réglé (ni curseur, ni fichier) : l'écran est laissé tel quel.
    pub fn is_default(&self) -> bool {
        self.neutral_values() && self.calibration.trim().is_empty()
    }

    /// Profil ICC à donner à Hyprland, s'il y en a un.
    pub fn icc(&self) -> Option<&str> {
        let c = self.calibration.trim();
        let l = c.to_lowercase();
        (l.ends_with(".icc") || l.ends_with(".icm")).then_some(c)
    }

    /// Valeur de sortie (0 … 1) du canal `ch` (0 rouge, 1 vert, 2 bleu) pour
    /// l'entrée `x` (0 … 1), courbes de calibration comprises.
    pub fn curve(&self, ch: usize, x: f32, cal: Option<&Cal>) -> f32 {
        let mut y = (x - 0.5) * self.contrast + 0.5 + self.brightness;
        y = y.clamp(0.0, 1.0).powf(1.0 / self.gamma.max(0.05));
        y = y.powf(1.0 / [self.gamma_red, self.gamma_green, self.gamma_blue][ch].max(0.05));
        y *= [self.red, self.green, self.blue][ch];
        y = y.clamp(0.0, 1.0);
        match cal {
            Some(c) => c.eval(ch, y),
            None => y,
        }
    }

    /// Table gamma de `size` entrées par canal (rouge, vert, bleu), en 16 bits.
    pub fn ramps(&self, size: usize, cal: Option<&Cal>) -> [Vec<u16>; 3] {
        let size = size.max(2);
        let ch = |c: usize| {
            (0..size)
                .map(|i| {
                    let x = i as f32 / (size - 1) as f32;
                    (self.curve(c, x, cal) * 65535.0).round() as u16
                })
                .collect::<Vec<u16>>()
        };
        [ch(0), ch(1), ch(2)]
    }
}

// ---------------------------------------------------------------------------
// Profils ICC dans monitors.lua
// ---------------------------------------------------------------------------

static ICC: std::sync::RwLock<BTreeMap<String, String>> = std::sync::RwLock::new(BTreeMap::new());

/// Profils ICC voulus (écran → fichier), repris par chaque ligne
/// `hl.monitor` que hyprdesk écrit ou applique (`crate::screens`).
pub fn set_icc_map(colors: &BTreeMap<String, Adjust>) -> bool {
    let next: BTreeMap<String, String> = colors
        .iter()
        .filter_map(|(m, a)| {
            a.icc()
                .map(|p| (m.clone(), crate::apptheme::expand_home(p)))
        })
        .collect();
    let Ok(mut cur) = ICC.write() else {
        return false;
    };
    let changed = *cur != next;
    *cur = next;
    changed
}

/// Profil ICC de l'écran, s'il y en a un.
pub fn icc_for(monitor: &str) -> Option<String> {
    ICC.read().ok()?.get(monitor).cloned()
}

/// Profils ICC installés (`~/.local/share/icc`, `/usr/share/color/icc`…).
pub fn installed_profiles() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut out = Vec::new();
    for dir in [
        format!("{home}/.local/share/icc"),
        format!("{home}/.color/icc"),
        "/usr/share/color/icc".to_string(),
        "/usr/local/share/color/icc".to_string(),
        "/var/lib/colord/icc".to_string(),
    ] {
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| matches!(x.to_lowercase().as_str(), "icc" | "icm" | "cal"))
                {
                    out.push(p.to_string_lossy().replace(&home, "~"));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Copie un fichier de calibration dans `~/.config/hypr/hyprdesk/calibration`
/// (le réglage ne dépend plus du dossier de téléchargement) ; rend le chemin gardé.
pub fn import(config_path: &std::path::Path, file: &str) -> Result<String, String> {
    let src = std::path::PathBuf::from(crate::apptheme::expand_home(file.trim()));
    let ext = src
        .extension()
        .and_then(|x| x.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if !matches!(ext.as_str(), "icc" | "icm" | "cal") {
        return Err(
            crate::i18n::tr("fichier de calibration attendu : .icc, .icm ou .cal").to_string(),
        );
    }
    if ext == "cal" {
        let t = std::fs::read_to_string(&src).map_err(|e| format!("{} : {e}", src.display()))?;
        parse_cal(&t)?;
    } else {
        let b = std::fs::read(&src).map_err(|e| format!("{} : {e}", src.display()))?;
        // En-tête ICC : signature « acsp » à l'octet 36.
        if b.len() < 128 || &b[36..40] != b"acsp" {
            return Err(crate::tr!(
                "{f} : ce n'est pas un profil ICC",
                f = src.display()
            ));
        }
    }
    let dir = config_path.parent().unwrap_or(std::path::Path::new("."));
    let dir = crate::config::dossier_annexe(dir).join("calibration");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(src.file_name().unwrap_or_default());
    if dest != src {
        std::fs::copy(&src, &dest).map_err(|e| format!("{} : {e}", dest.display()))?;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    Ok(dest.to_string_lossy().replace(&home, "~"))
}

// ---------------------------------------------------------------------------
// Images de test
// ---------------------------------------------------------------------------

/// Image RGBA : largeur, hauteur, octets.
pub type Rgba = (u32, u32, Vec<u8>);

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m].map(|t| (t * 255.0).round() as u8)
}

/// Mire de référence (PNG sRGB 8 bits, opaque) : photos (peaux, feuillage,
/// fruits, tissu sombre, métal, coucher de soleil), aplats et saturations
/// des six teintes, dégradés R, V, B et gris, paliers des ombres (0 à 32)
/// et des hautes lumières (223 à 255).
pub const MIRE: &[u8] = include_bytes!("../assets/colors/mire.png");

/// Fond gris de la mire, pour border l'image sans qu'elle se découpe.
pub const MIRE_FOND: [u8; 3] = [216, 216, 216];

/// Courbes des trois canaux (entrée en abscisse, sortie en ordonnée), sur
/// fond sombre avec la diagonale neutre.
pub fn curves_image(a: &Adjust, cal: Option<&Cal>, w: u32, h: u32) -> Rgba {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: i64, y: i64, c: [u8; 3]| {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return;
        }
        let i = ((y as u32 * w + x as u32) * 4) as usize;
        for k in 0..3 {
            px[i + k] = px[i + k].max(c[k]);
        }
        px[i + 3] = 255;
    };
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let grid = x % (w as i64 / 4).max(1) == 0 || y % (h as i64 / 4).max(1) == 0;
            put(x, y, if grid { [44, 46, 58] } else { [22, 23, 30] });
        }
    }
    for x in 0..w as i64 {
        let y = h as i64 - 1 - x * (h as i64 - 1) / (w as i64 - 1).max(1);
        put(x, y, [90, 90, 100]);
    }
    const C: [[u8; 3]; 3] = [[255, 85, 85], [80, 250, 123], [98, 160, 255]];
    for (ch, col) in C.iter().enumerate() {
        let mut prev: Option<i64> = None;
        for x in 0..w as i64 {
            let v = a.curve(ch, x as f32 / (w - 1).max(1) as f32, cal);
            let y = h as i64 - 1 - (v * (h - 1) as f32).round() as i64;
            let (lo, hi) = match prev {
                Some(p) => (p.min(y), p.max(y)),
                None => (y, y),
            };
            for yy in lo..=hi {
                put(x, yy, *col);
                put(x, yy + 1, *col);
            }
            prev = Some(y);
        }
    }
    (w, h, px)
}

/// Part de l'écran `mon` (x, y, largeur, hauteur en coordonnées globales) dans
/// une mire qui s'étale sur `all` (le rectangle de tous les écrans) : dégradé
/// de gris, arc-en-ciel et barres de couleur continus d'un écran à l'autre,
/// en quatre bandes sur la hauteur de chaque écran.
/// Image de `w`×`h` (affichée étirée à la taille de l'écran).
pub fn span_image(all: (f32, f32, f32, f32), mon: (f32, f32, f32, f32), w: u32, h: u32) -> Rgba {
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        // Bandes sur la hauteur de chaque écran (toutes visibles partout) ;
        // dégradés continus d'un écran à l'autre dans la largeur.
        let v = (y as f32 + 0.5) / h as f32;
        for x in 0..w {
            let gx = mon.0 + mon.2 * (x as f32 + 0.5) / w as f32;
            let t = ((gx - all.0) / all.2.max(1.0)).clamp(0.0, 1.0);
            let g = (t * 255.0).round() as u8;
            let c: [u8; 3] = if v < 0.25 {
                [g; 3]
            } else if v < 0.5 {
                hsv(t, 1.0, 1.0)
            } else if v < 0.75 {
                const B: [[u8; 3]; 8] = [
                    [255, 255, 255],
                    [255, 255, 0],
                    [0, 255, 255],
                    [0, 255, 0],
                    [255, 0, 255],
                    [255, 0, 0],
                    [0, 0, 255],
                    [128, 128, 128],
                ];
                B[((t * 8.0) as usize).min(7)]
            } else {
                // Tons chair et gris moyens en paliers.
                const S: [[u8; 3]; 8] = [
                    [255, 224, 196],
                    [234, 192, 160],
                    [198, 134, 98],
                    [141, 85, 60],
                    [64, 64, 64],
                    [118, 118, 118],
                    [186, 186, 186],
                    [230, 230, 230],
                ];
                S[((t * 8.0) as usize).min(7)]
            };
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 3].copy_from_slice(&c);
            px[i + 3] = 255;
        }
    }
    (w, h, px)
}

fn is_cal(path: &str) -> bool {
    path.trim().to_lowercase().ends_with(".cal")
}

/// Courbes d'un fichier `.cal` d'ArgyllCMS : pour chaque entrée (0 … 1), la
/// sortie de chaque canal.
#[derive(Debug, Clone, PartialEq)]
pub struct Cal {
    input: Vec<f32>,
    out: [Vec<f32>; 3],
}

impl Cal {
    /// Sortie du canal `ch` pour l'entrée `x`, par interpolation linéaire.
    pub fn eval(&self, ch: usize, x: f32) -> f32 {
        let (i, o) = (&self.input, &self.out[ch]);
        if i.is_empty() {
            return x;
        }
        if x <= i[0] {
            return o[0];
        }
        for k in 1..i.len() {
            if x <= i[k] {
                let t = (x - i[k - 1]) / (i[k] - i[k - 1]).max(1e-9);
                return o[k - 1] + t * (o[k] - o[k - 1]);
            }
        }
        *o.last().unwrap_or(&x)
    }
}

/// Lit un `.cal` (format CGATS d'ArgyllCMS : champs RGB_I RGB_R RGB_G RGB_B).
pub fn parse_cal(src: &str) -> Result<Cal, String> {
    let mut fields: Vec<String> = Vec::new();
    let mut in_format = false;
    let mut in_data = false;
    let (mut input, mut r, mut g, mut b) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for line in src.lines() {
        let t = line.trim();
        match t {
            "BEGIN_DATA_FORMAT" => in_format = true,
            "END_DATA_FORMAT" => in_format = false,
            "BEGIN_DATA" => in_data = true,
            "END_DATA" => in_data = false,
            _ if in_format => fields.extend(t.split_whitespace().map(str::to_string)),
            _ if in_data => {
                let v: Vec<f32> = t
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect();
                let at = |name: &str| {
                    fields
                        .iter()
                        .position(|f| f == name)
                        .and_then(|i| v.get(i).copied())
                };
                if let (Some(i), Some(rr), Some(gg), Some(bb)) =
                    (at("RGB_I"), at("RGB_R"), at("RGB_G"), at("RGB_B"))
                {
                    input.push(i);
                    r.push(rr);
                    g.push(gg);
                    b.push(bb);
                }
            }
            _ => {}
        }
    }
    if input.len() < 2 {
        return Err(
            crate::i18n::tr("fichier .cal sans courbes RGB_I / RGB_R / RGB_G / RGB_B").to_string(),
        );
    }
    Ok(Cal {
        input,
        out: [r, g, b],
    })
}

/// Lit le `.cal` d'un réglage (rien si ce n'en est pas un).
pub fn load_cal(a: &Adjust) -> Result<Option<Cal>, String> {
    if !is_cal(&a.calibration) {
        return Ok(None);
    }
    let path = crate::apptheme::expand_home(a.calibration.trim());
    let src = std::fs::read_to_string(&path).map_err(|e| format!("{path} : {e}"))?;
    parse_cal(&src).map(Some)
}

// ---------------------------------------------------------------------------
// Tenue des tables gamma (fil du démon)
// ---------------------------------------------------------------------------

/// Écran → réglages voulus.
pub type Wanted = BTreeMap<String, Adjust>;

/// Le fil qui tient les tables gamma ; `status` : écran → problème.
pub struct Gamma {
    tx: Option<mpsc::Sender<Wanted>>,
    status: Arc<Mutex<HashMap<String, String>>>,
    /// Réveil du fil (eventfd) : il dort tant qu'on ne lui demande rien
    /// (MLG-136 ; il se réveillait toutes les 120 ms).
    wake: Option<Arc<std::os::fd::OwnedFd>>,
}

/// Réveille le fil par son eventfd.
fn ring(wake: &std::os::fd::OwnedFd) {
    use std::os::fd::AsRawFd;
    let one: u64 = 1;
    // SAFETY : descripteur valide (gardé par l'Arc), 8 octets écrits.
    unsafe { libc::write(wake.as_raw_fd(), (&one as *const u64).cast(), 8) };
}

impl Drop for Gamma {
    fn drop(&mut self) {
        // Canal fermé d'abord, puis réveil : le fil voit la fermeture et sort.
        self.tx = None;
        if let Some(w) = &self.wake {
            ring(w);
        }
    }
}

impl Gamma {
    /// Sans fil (aperçu, essais).
    pub fn disabled() -> Self {
        Gamma {
            tx: None,
            status: Arc::default(),
            wake: None,
        }
    }

    pub fn spawn() -> Self {
        use std::os::fd::FromRawFd;
        let (tx, rx) = mpsc::channel::<Wanted>();
        let status: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let st = status.clone();
        // SAFETY : eventfd rend un descripteur neuf (ou -1, écarté).
        let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if fd < 0 {
            return Self::disabled();
        }
        let wake = Arc::new(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) });
        let thread_wake = wake.clone();
        let spawned = std::thread::Builder::new()
            .name("hyprdesk-couleurs".into())
            .spawn(move || {
                if let Err(e) = run(rx, st.clone(), &thread_wake) {
                    tracing::warn!("{}", crate::tr!("couleurs des écrans : {e}", e = e));
                    if let Ok(mut s) = st.lock() {
                        s.insert(String::new(), e);
                    }
                }
            });
        Gamma {
            tx: spawned.is_ok().then_some(tx),
            status,
            wake: Some(wake),
        }
    }

    /// Réglages voulus (tous les écrans) : appliqués aussitôt.
    pub fn set(&self, wanted: Wanted) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(wanted);
            if let Some(w) = &self.wake {
                ring(w);
            }
        }
    }

    /// Problèmes en cours : écran → message (clé vide : le service lui-même).
    pub fn status(&self) -> HashMap<String, String> {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

struct Out {
    id: u32,
    output: wl_output::WlOutput,
    name: Option<String>,
    control: Option<ZwlrGammaControlV1>,
    size: Option<u32>,
    failed: bool,
    /// Un programme connu tient les tables : pas de demande (un refus de
    /// Hyprland verrouillerait l'écran), revérifié régulièrement.
    blocked: bool,
    /// Table posée en dernier (pour ne pas la reposer à l'identique).
    applied: Option<Adjust>,
}

struct State {
    manager: Option<ZwlrGammaControlManagerV1>,
    outs: Vec<Out>,
    wanted: Wanted,
    status: Arc<Mutex<HashMap<String, String>>>,
}

impl State {
    fn report(&self, monitor: &str, problem: Option<String>) {
        if let Ok(mut s) = self.status.lock() {
            match problem {
                Some(p) => {
                    s.insert(monitor.to_string(), p);
                }
                None => {
                    s.remove(monitor);
                }
            }
        }
    }

    /// Pose, change ou rend la table de chaque écran nommé.
    fn apply(&mut self, qh: &QueueHandle<State>) {
        let manager = self.manager.clone();
        let mut reports = Vec::new();
        for o in &mut self.outs {
            let Some(name) = o.name.clone() else { continue };
            let want = self.wanted.get(&name).filter(|a| a.needs_table()).cloned();
            match want {
                None => {
                    // Neutre : la table d'origine revient en lâchant la nôtre.
                    if let Some(c) = o.control.take() {
                        c.destroy();
                        tracing::info!(
                            "{}",
                            crate::tr!("couleurs de {m} : table d'origine rendue", m = name)
                        );
                    }
                    o.size = None;
                    o.applied = None;
                    o.failed = false;
                    reports.push((name, None));
                }
                Some(a) => {
                    if o.failed || o.blocked {
                        continue;
                    }
                    if let Some(e) = session_sans_gamma() {
                        o.failed = true;
                        reports.push((name, Some(e)));
                        continue;
                    }
                    if o.control.is_none()
                        && let Some(m) = &manager
                    {
                        // Hyprland garde une demande refusée comme si elle
                        // tenait l'écran : quand le vrai détenteur le lâche,
                        // plus personne ne peut le prendre (jusqu'à la
                        // session suivante). Donc pas de demande tant qu'un
                        // programme connu tient les tables.
                        if !gamma_holders(true).is_empty() {
                            o.blocked = true;
                            let why = refusal_reason(&name, false, true);
                            tracing::warn!(
                                "{}",
                                crate::tr!(
                                    "couleurs de {m} : pas de demande — {e}",
                                    m = name,
                                    e = why
                                )
                            );
                            reports.push((name, Some(why)));
                            continue;
                        }
                        o.control = Some(m.get_gamma_control(&o.output, qh, o.id));
                    }
                    if let (Some(c), Some(size)) = (&o.control, o.size)
                        && o.applied.as_ref() != Some(&a)
                    {
                        let r = load_cal(&a).and_then(|cal| set_table(c, size, &a, cal.as_ref()));
                        match &r {
                            Ok(()) => {
                                tracing::info!(
                                    "{}",
                                    crate::tr!(
                                        "couleurs de {m} : table gamma posée ({n} entrées)",
                                        m = name,
                                        n = size
                                    )
                                );
                                o.applied = Some(a);
                            }
                            Err(e) => tracing::warn!(
                                "{}",
                                crate::tr!("couleurs de {m} : {e}", m = name, e = e)
                            ),
                        }
                        reports.push((name, r.err()));
                    }
                }
            }
        }
        for (n, p) in reports {
            self.report(&n, p);
        }
    }
}

/// Écrit la table dans un fichier et la donne à Hyprland.
fn set_table(
    c: &ZwlrGammaControlV1,
    size: u32,
    a: &Adjust,
    cal: Option<&Cal>,
) -> Result<(), String> {
    use std::io::{Seek, Write};
    let [r, g, b] = a.ramps(size as usize, cal);
    let mut bytes = Vec::with_capacity(size as usize * 6);
    for v in r.iter().chain(&g).chain(&b) {
        bytes.extend_from_slice(&v.to_ne_bytes());
    }
    let dir = crate::policy::private_runtime_or_unusable();
    let path = dir.join(format!("hyprdesk-gamma-{}", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    f.write_all(&bytes).map_err(|e| e.to_string())?;
    f.seek(std::io::SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    c.set_gamma(f.as_fd());
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                if interface == "wl_output" {
                    let output =
                        registry.bind::<wl_output::WlOutput, _, _>(name, version.min(4), qh, name);
                    state.outs.push(Out {
                        id: name,
                        output,
                        name: None,
                        control: None,
                        size: None,
                        failed: false,
                        blocked: false,
                        applied: None,
                    });
                } else if interface == "zwlr_gamma_control_manager_v1" {
                    state.manager = Some(registry.bind(name, 1, qh, ()));
                }
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(i) = state.outs.iter().position(|o| o.id == name) {
                    let o = state.outs.remove(i);
                    if let Some(c) = o.control {
                        c.destroy();
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            if let Some(o) = state.outs.iter_mut().find(|o| o.id == *id) {
                o.name = Some(name);
            }
            state.apply(qh);
        }
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrGammaControlManagerV1,
        _: <ZwlrGammaControlManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrGammaControlV1, u32> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        id: &u32,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some(o) = state.outs.iter_mut().find(|o| o.id == *id) else {
            return;
        };
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => {
                if let Some(n) = &o.name {
                    remember_gamma(n);
                }
                o.size = Some(size);
                o.applied = None;
                state.apply(qh);
            }
            zwlr_gamma_control_v1::Event::Failed => {
                if let Some(c) = o.control.take() {
                    c.destroy();
                }
                o.failed = true;
                let had_size = o.size.take().is_some();
                let name = o.name.clone().unwrap_or_default();
                // Hyprland ne dit pas pourquoi : la raison est cherchée ici
                // (autre programme, profil ICC, écran sans table gamma).
                let why = refusal_reason(&name, had_size, true);
                tracing::warn!(
                    "{}",
                    crate::tr!(
                        "couleurs de {m} : table gamma refusée — {e}",
                        m = name,
                        e = why
                    )
                );
                state.report(&name, Some(why));
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Refus d'une table gamma : la raison
// ---------------------------------------------------------------------------

/// Programmes connus pour tenir les tables gamma (wlr-gamma-control).
/// hyprsunset n'en est pas : il passe par la matrice de couleur (CTM).
const GAMMA_CLIENTS: &[&str] = &[
    "wlsunset",
    "gammastep",
    "redshift",
    "wl-gammarelay-rs",
    "wl-gammarelay",
    "wl-gammactl",
    "sunsetr",
    "gammy",
];

/// Nom connu (parmi `names`) d'une commande `/proc/<pid>/comm`, tronquée à
/// 15 caractères par le noyau.
fn known_comm(comm: &str, names: &[&'static str]) -> Option<&'static str> {
    names
        .iter()
        .copied()
        .find(|n| comm == n.get(..15).unwrap_or(n))
}

/// Processus terminé (absent ou zombie en attente de son parent).
fn gone(pid: u32) -> bool {
    gone_stat(
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .as_deref(),
    )
}

/// `gone` d'après le contenu de `/proc/<pid>/stat` (absent : terminé).
fn gone_stat(stat: Option<&str>) -> bool {
    stat.is_none_or(|s| {
        s.rsplit_once(')')
            .is_some_and(|(_, r)| r.trim_start().starts_with(['Z', 'X']))
    })
}

/// Clients gamma vivants parmi `procs` — ceux de l'utilisateur : le
/// hyprsunset d'un autre compte ne tient pas les écrans de cette session,
/// et l'arrêter échouerait (EPERM, MLG-379). `me` : ce processus, exclu.
fn gamma_clients_in(procs: &[crate::procfs::Proc], me: u32) -> Vec<(u32, &'static str)> {
    procs
        .iter()
        .filter(|p| p.pid != me && !gone_stat(p.stat().as_deref()))
        .filter_map(|p| Some((p.pid, known_comm(&p.comm(), GAMMA_CLIENTS)?)))
        .collect()
}

/// Programme qui tient les tables gamma, et empêche donc les réglages de
/// couleur (hyprsunset n'en est pas : le module « nuit » de hyprdesk le pilote).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocker {
    pub pid: u32,
    pub name: String,
    /// Service systemd de l'utilisateur qui le lance (et le relancerait).
    pub unit: Option<String>,
    /// Entrée de démarrage automatique XDG qui le lance à chaque session.
    pub autostart: Option<String>,
}

impl Blocker {
    /// Relancé de lui-même (service, démarrage automatique) : « ne plus lancer » a un sens.
    pub fn relaunched(&self) -> bool {
        self.unit.is_some() || self.autostart.is_some()
    }
}

/// Service systemd de l'utilisateur propre au programme (`wlsunset.service`,
/// `gammastep@x.service`…) ; jamais un service plus large (la session
/// Hyprland sous uwsm en est un : l'arrêter fermerait tout).
fn own_unit(pid: u32, name: &str) -> Option<String> {
    let cg = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = cg.lines().find_map(|l| l.strip_prefix("0::"))?;
    let unit = path.rsplit('/').next()?;
    (unit.ends_with(".service") && !unit.starts_with("user@") && unit.starts_with(name))
        .then(|| unit.to_string())
}

/// Programmes en cours qui tiennent les tables gamma (killswitch) ; hyprdesk
/// n'en est pas.
pub fn blockers() -> Vec<Blocker> {
    let mut out: Vec<Blocker> = Vec::new();
    let mut autostart: Option<Vec<crate::autostart::Entry>> = None;
    for (pid, name) in gamma_clients_in(&crate::procfs::mine(), std::process::id()) {
        let entries = autostart.get_or_insert_with(crate::autostart::entries);
        let auto = entries
            .iter()
            .find(|a| {
                a.status != crate::autostart::Status::Disabled
                    && crate::launch::exec_program(&a.exec)
                        .is_some_and(|p| p.rsplit('/').next() == Some(name))
            })
            .map(|a| a.id.clone());
        out.push(Blocker {
            pid,
            name: name.to_string(),
            unit: own_unit(pid, name),
            autostart: auto,
        });
    }
    out.sort_by(|a, b| (&a.name, a.pid).cmp(&(&b.name, b.pid)));
    out
}

/// Arrête ces programmes (killswitch de Réglages → Couleurs des écrans) :
/// leur service systemd s'ils en ont un (sinon il les relancerait), un
/// signal TERM sinon, KILL s'ils traînent. `disable` : ne plus les lancer
/// non plus (service désactivé, entrée de démarrage automatique masquée).
/// Une ligne par programme ; `Err` si l'un d'eux tourne encore.
pub fn stop_blockers(list: &[Blocker], disable: bool) -> Result<String, String> {
    let mut lines = Vec::new();
    let mut failed = false;
    let mut units_done: Vec<String> = Vec::new();
    for b in list {
        let mut how = Vec::new();
        if let Some(u) = &b.unit
            && let Some(services) = hyprdesk_hote::hote().service_utilisateur()
            && !units_done.contains(u)
        {
            units_done.push(u.clone());
            let geste = if disable {
                services.couper(u)
            } else {
                services.appel(&["stop", u])
            };
            how.push(if geste.réussit() {
                crate::tr!(
                    "service {u} {v}",
                    u = u,
                    v = if disable {
                        crate::i18n::tr("arrêté et désactivé")
                    } else {
                        crate::i18n::tr("arrêté")
                    }
                )
            } else {
                crate::tr!("service {u} : l'arrêt a échoué", u = u)
            });
        }
        if disable
            && let Some(id) = &b.autostart
            && let Some(e) = crate::autostart::entries()
                .into_iter()
                .find(|e| &e.id == id)
        {
            how.push(match crate::autostart::set_enabled(&e, false) {
                Ok(()) => crate::tr!("démarrage automatique « {n} » désactivé", n = e.name),
                Err(err) => crate::tr!("démarrage automatique « {n} » : {e}", n = e.name, e = err),
            });
        }
        // Sans service, ou s'il a survécu à son arrêt : signaux.
        let wait = |pid: u32, ms: u64| {
            let t0 = std::time::Instant::now();
            while !gone(pid) && t0.elapsed() < std::time::Duration::from_millis(ms) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            gone(pid)
        };
        if !wait(b.pid, if b.unit.is_some() { 1500 } else { 0 }) {
            // SAFETY : simple envoi de signal à un pid relevé dans /proc.
            unsafe { libc::kill(b.pid as libc::pid_t, libc::SIGTERM) };
            if !wait(b.pid, 1500) {
                unsafe { libc::kill(b.pid as libc::pid_t, libc::SIGKILL) };
                wait(b.pid, 1000);
            }
        }
        let alive = !gone(b.pid);
        failed |= alive;
        let state = if alive {
            crate::i18n::tr("tourne encore (droits ?)").to_string()
        } else {
            crate::i18n::tr("arrêté").to_string()
        };
        let mut line = format!("{} ({}) : {state}", b.name, b.pid);
        if !how.is_empty() {
            line += &format!(" — {}", how.join(", "));
        }
        if !alive && !disable && b.relaunched() {
            line += &format!(" — {}", crate::i18n::tr("reviendra à la prochaine session"));
        }
        lines.push(line);
    }
    let out = lines.join("\n");
    if failed { Err(out) } else { Ok(out) }
}

/// Programmes en cours qui tiennent (sans doute) des tables gamma ; un autre
/// démon hyprdesk compte (`with_hyprdesk`), ce processus non.
pub fn gamma_holders(with_hyprdesk: bool) -> Vec<String> {
    gamma_holders_in(&crate::procfs::mine(), std::process::id(), with_hyprdesk)
}

/// `gamma_holders` parmi `procs` — ceux de l'utilisateur : le démon
/// hyprdesk d'un autre compte tient les écrans de sa session, pas de
/// celle-ci (MLG-379).
fn gamma_holders_in(procs: &[crate::procfs::Proc], me: u32, with_hyprdesk: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in procs {
        let pid = p.pid;
        if pid == me || gone_stat(p.stat().as_deref()) {
            continue;
        }
        let comm = p.comm();
        let hit = if let Some(n) = known_comm(&comm, GAMMA_CLIENTS) {
            Some(n.to_string())
        } else if with_hyprdesk && hyprdesk_compositeur::bureau::est_le_bureau(&comm) {
            let cmd = p.cmdline().unwrap_or_default();
            desktop_daemon(&cmd).then(|| format!("hyprdesk daemon ({pid})"))
        } else {
            None
        };
        if let Some(h) = hit
            && !out.contains(&h)
        {
            out.push(h);
        }
    }
    out.sort();
    out
}

/// La ligne de commande (`/proc/<pid>/cmdline`) est-elle celle d'un démon de
/// bureau hyprdesk ? Même lecture que `main` : sans `--config <f>` ni
/// `--replace`, la sous-commande est le premier argument (`daemon`), ou
/// absente. Les autres démons du binaire (`index daemon`, `polkit-ui`…) ne
/// tiennent pas de tables gamma.
fn desktop_daemon(cmdline: &[u8]) -> bool {
    let mut args = cmdline.split(|b| *b == 0).skip(1).filter(|a| !a.is_empty());
    while let Some(a) = args.next() {
        match a {
            b"--config" | b"-c" => {
                args.next();
            }
            b"--replace" => {}
            sub => return sub == b"daemon",
        }
    }
    true
}

/// Profil ICC appliqué à l'écran : celui de hyprdesk, ou une ligne de la
/// config Hyprland qui nomme l'écran et pose `icc`.
pub fn icc_in_use(monitor: &str) -> Option<String> {
    if let Some(p) = icc_for(monitor) {
        return Some(p);
    }
    let base = hyprdesk_compositeur::bureau::dossier_config();
    let quoted = format!("\"{monitor}\"");
    for e in std::fs::read_dir(&base).ok()?.flatten() {
        let path = e.path();
        if !matches!(
            path.extension().and_then(|x| x.to_str()),
            Some("lua" | "conf")
        ) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in src.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("--") || t.starts_with('#') {
                continue;
            }
            if t.contains("icc") && (t.contains(&quoted) || t.contains(&format!("{monitor},"))) {
                let file = path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                return Some(format!("{file}:{}", n + 1));
            }
        }
    }
    None
}

/// `AQ_NO_ATOMIC=1` : Hyprland affiche par l'ancienne interface DRM, qui n'a
/// pas de table gamma. Aucun écran ne l'aura avant une session sans elle.
fn sans_atomique(kinesis: bool, valeur: Option<&std::ffi::OsStr>) -> bool {
    !kinesis && valeur.is_some_and(|v| v == "1")
}

/// Pourquoi aucun écran de cette session ne peut avoir de table gamma, su
/// d'avance : ni demande ni réglage enregistré pour rien.
pub fn session_sans_gamma() -> Option<String> {
    sans_atomique(crate::compositeur::kinesis(), std::env::var_os("AQ_NO_ATOMIC").as_deref()).then(|| {
        crate::i18n::tr(
            "Hyprland affiche sans tables gamma dans cette session (AQ_NO_ATOMIC=1, un contournement pour NVIDIA) : les couleurs ne peuvent pas changer tant que cette variable est posée",
        )
        .to_string()
    })
}

/// Pourquoi Hyprland refuse la table gamma d'un écran. `had_size` : la
/// taille de la table avait été reçue avant le refus.
pub fn refusal_reason(monitor: &str, had_size: bool, with_hyprdesk: bool) -> String {
    if let Some(e) = session_sans_gamma() {
        return e;
    }
    let holders = gamma_holders(with_hyprdesk);
    if !holders.is_empty() {
        return crate::tr!(
            "{p} tient déjà les tables gamma (un seul programme à la fois) : l'arrêter pour régler les couleurs ici",
            p = holders.join(", ")
        );
    }
    if let Some(icc) = icc_in_use(monitor) {
        return crate::tr!(
            "le profil ICC de cet écran ({p}) tient déjà sa table gamma : le retirer pour utiliser les réglages, ou passer par un fichier .cal",
            p = icc
        );
    }
    if had_size {
        return crate::i18n::tr("Hyprland a refusé la table gamma posée sur cet écran").to_string();
    }
    if gamma_seen(monitor) {
        return crate::i18n::tr(
            "Hyprland garde cet écran verrouillé : une demande refusée plus tôt (redémarrage de hyprdesk, autre programme de couleurs) compte encore comme détentrice — défaut de Hyprland, levé en relançant la session ou en rebranchant l'écran",
        )
        .to_string();
    }
    crate::i18n::tr(
        "Hyprland refuse la table gamma de cet écran et aucun programme connu ne la tient : soit l'écran n'en a pas (pilote ou dalle, fréquent sur les portables), soit Hyprland le garde verrouillé après une demande refusée — relancer la session tranche",
    )
    .to_string()
}

/// Écrans dont Hyprland a déjà accordé une table gamma (d'une session à
/// l'autre) : un refus sans détenteur y est un verrou, pas un manque.
fn gamma_ok_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))?;
    Some(base.join("hyprdesk").join("gamma-ok"))
}

pub fn gamma_seen(monitor: &str) -> bool {
    gamma_ok_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|s| s.lines().any(|l| l.trim() == monitor))
}

fn remember_gamma(monitor: &str) {
    if gamma_seen(monitor) {
        return;
    }
    let Some(p) = gamma_ok_path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut cur = std::fs::read_to_string(&p).unwrap_or_default();
    cur.push_str(monitor);
    cur.push('\n');
    let _ = std::fs::write(&p, cur);
}

/// Résultat de la sonde d'un écran : taille de sa table gamma, ou refus.
pub type Probe = (String, Result<u32, ()>);

/// Écran sondé : identifiant, sortie, nom, résultat.
type ProbeOut = (
    u32,
    wl_output::WlOutput,
    Option<String>,
    Option<Result<u32, ()>>,
);

struct ProbeState {
    manager: Option<ZwlrGammaControlManagerV1>,
    outs: Vec<ProbeOut>,
}

/// Demande une table gamma aux écrans `wanted`, sans rien y poser, puis la
/// lâche : dit ce que Hyprland accorde (`hyprdesk colors diag`). Ne jamais
/// sonder un écran tenu : le refus le verrouillerait (voir `apply`).
pub fn probe(wanted: &[String]) -> Result<Vec<Probe>, String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let mut queue = conn.new_event_queue::<ProbeState>();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut st = ProbeState {
        manager: None,
        outs: Vec::new(),
    };
    queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
    queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
    let Some(m) = st.manager.clone() else {
        return Err(crate::i18n::tr("Hyprland ne propose pas wlr-gamma-control").to_string());
    };
    let controls: Vec<ZwlrGammaControlV1> = st
        .outs
        .iter()
        .filter(|(_, _, n, _)| n.as_ref().is_some_and(|n| wanted.contains(n)))
        .map(|(id, o, _, _)| m.get_gamma_control(o, &qh, *id))
        .collect();
    queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
    queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
    for c in controls {
        c.destroy();
    }
    let _ = queue.roundtrip(&mut st);
    Ok(st
        .outs
        .into_iter()
        .filter_map(|(_, _, name, r)| {
            let name = name?;
            wanted.contains(&name).then(|| (name, r.unwrap_or(Err(()))))
        })
        .collect())
}

impl Dispatch<wl_registry::WlRegistry, ()> for ProbeState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == "wl_output" {
                let o = registry.bind::<wl_output::WlOutput, _, _>(name, version.min(4), qh, name);
                state.outs.push((name, o, None, None));
            } else if interface == "zwlr_gamma_control_manager_v1" {
                state.manager = Some(registry.bind(name, 1, qh, ()));
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for ProbeState {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(o) = state.outs.iter_mut().find(|o| o.0 == *id)
        {
            o.2 = Some(name);
        }
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for ProbeState {
    fn event(
        _: &mut Self,
        _: &ZwlrGammaControlManagerV1,
        _: <ZwlrGammaControlManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrGammaControlV1, u32> for ProbeState {
    fn event(
        state: &mut Self,
        _: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = state.outs.iter_mut().find(|o| o.0 == *id) else {
            return;
        };
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => {
                if let Some(n) = &o.2 {
                    remember_gamma(n);
                }
                o.3 = Some(Ok(size))
            }
            zwlr_gamma_control_v1::Event::Failed => o.3 = Some(Err(())),
            _ => {}
        }
    }
}

/// Boucle du fil : connexion Wayland à part, réglages reçus par `rx`.
fn run(
    rx: mpsc::Receiver<Wanted>,
    status: Arc<Mutex<HashMap<String, String>>>,
    wake: &std::os::fd::OwnedFd,
) -> Result<(), String> {
    use std::os::fd::AsRawFd;
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let mut queue = conn.new_event_queue::<State>();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut state = State {
        manager: None,
        outs: Vec::new(),
        wanted: Wanted::new(),
        status,
    };
    // Relève (--replace) : l'instance précédente tient peut-être encore ses
    // tables ; une demande refusée verrouillerait l'écran, donc on l'attend.
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_secs(10)
        && gamma_holders(true)
            .iter()
            .any(|h| h.starts_with("hyprdesk"))
    {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    if state.manager.is_none() {
        return Err(crate::i18n::tr("Hyprland ne propose pas wlr-gamma-control").to_string());
    }
    let mut recheck = std::time::Instant::now();
    loop {
        // Derniers réglages reçus (les précédents sont dépassés) ; fil arrêté
        // avec le démon.
        let mut latest = None;
        loop {
            match rx.try_recv() {
                Ok(w) => latest = Some(w),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if let Some(w) = latest {
            state.wanted = w;
            // Un écran en échec réessaie quand on change ses réglages.
            for o in &mut state.outs {
                o.failed = false;
                o.blocked = false;
            }
            state.apply(&qh);
        }
        // Écrans en attente d'un programme qui tient les tables : revus
        // toutes les 5 s (il a pu s'arrêter).
        if recheck.elapsed() > std::time::Duration::from_secs(5) {
            recheck = std::time::Instant::now();
            if state.outs.iter().any(|o| o.blocked) {
                for o in &mut state.outs {
                    o.blocked = false;
                }
                state.apply(&qh);
            }
        }
        let _ = conn.flush();
        if let Some(guard) = queue.prepare_read() {
            let mut pfd = [
                libc::pollfd {
                    fd: guard.connection_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // Sommeil jusqu'à un événement Wayland ou une demande ; 5 s si un
            // écran attend qu'un autre programme rende ses tables.
            let timeout = if state.outs.iter().any(|o| o.blocked) {
                5000
            } else {
                -1
            };
            // SAFETY : deux descripteurs valides tant que `guard` et `wake` vivent.
            let ready = unsafe { libc::poll(pfd.as_mut_ptr(), 2, timeout) };
            if ready > 0 && pfd[0].revents != 0 {
                guard.read().map_err(|e| e.to_string())?;
            }
            if ready > 0 && pfd[1].revents != 0 {
                let mut n: u64 = 0;
                // SAFETY : 8 octets lus dans un u64 (compteur de l'eventfd).
                unsafe { libc::read(wake.as_raw_fd(), (&mut n as *mut u64).cast(), 8) };
            }
        }
        queue
            .dispatch_pending(&mut state)
            .map_err(|e| e.to_string())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_gamma_d_un_autre_compte_ignorees() {
        use crate::procfs::{fake::FakeProc, of_user_in};
        let f = FakeProc::new("gamma");
        f.add(60, 1001, &["wlsunset", "-t", "4000"])
            .add(61, 1001, &["/home/b/.local/bin/hyprdesk", "daemon"])
            .add(62, 1000, &["/home/a/.local/bin/hyprdesk", "daemon"])
            .add(63, 1000, &["gammastep"]);
        let a = of_user_in(f.path(), 1000);
        // ce processus (62) exclu ; le wlsunset et le démon de 1001 aussi
        assert_eq!(
            gamma_holders_in(&a, 62, true),
            vec!["gammastep".to_string()]
        );
        assert_eq!(gamma_clients_in(&a, 62), vec![(63, "gammastep")]);
        let b = of_user_in(f.path(), 1001);
        assert_eq!(
            gamma_holders_in(&b, 1, true),
            vec!["hyprdesk daemon (61)".to_string(), "wlsunset".to_string()]
        );
        assert_eq!(gamma_holders_in(&b, 1, false), vec!["wlsunset".to_string()]);
        // un zombie ne tient plus rien
        std::fs::write(f.path().join("63/stat"), "63 (gammastep) Z 1 63 63 0").unwrap();
        assert!(gamma_clients_in(&of_user_in(f.path(), 1000), 62).is_empty());
    }

    #[test]
    fn seul_le_demon_de_bureau_tient_les_tables_gamma() {
        let cmd = |args: &[&str]| {
            let mut v = Vec::new();
            for a in args {
                v.extend_from_slice(a.as_bytes());
                v.push(0);
            }
            v
        };
        assert!(desktop_daemon(&cmd(&[
            "/usr/bin/hyprdesk",
            "daemon",
            "--replace"
        ])));
        assert!(desktop_daemon(&cmd(&["hyprdesk", "--replace", "daemon"])));
        assert!(desktop_daemon(&cmd(&[
            "hyprdesk",
            "-c",
            "/tmp/x.lua",
            "daemon"
        ])));
        assert!(desktop_daemon(&cmd(&["hyprdesk"])));
        // L'indexeur de fichiers et la fenêtre polkit, enfants du démon, non.
        assert!(!desktop_daemon(&cmd(&[
            "hyprdesk",
            "index",
            "daemon",
            "--paths",
            "/home/u",
            "--interval",
            "21600"
        ])));
        assert!(!desktop_daemon(&cmd(&["hyprdesk", "polkit-ui"])));
        assert!(!desktop_daemon(&cmd(&[
            "hyprdesk", "--config", "daemon", "settings"
        ])));
    }

    #[test]
    fn commandes_tronquees() {
        // /proc/<pid>/comm garde 15 caractères.
        assert_eq!(
            known_comm("wl-gammarelay-r", GAMMA_CLIENTS),
            Some("wl-gammarelay-rs")
        );
        assert_eq!(known_comm("wlsunset", GAMMA_CLIENTS), Some("wlsunset"));
        assert_eq!(known_comm("hyprsunset", GAMMA_CLIENTS), None);
        assert!(gone(u32::MAX));
        assert!(!gone(std::process::id()));
    }

    #[test]
    fn sans_affichage_atomique_pas_de_table() {
        let un = Some(std::ffi::OsStr::new("1"));
        assert!(sans_atomique(false, un));
        assert!(!sans_atomique(true, un));
        assert!(!sans_atomique(false, None));
        assert!(!sans_atomique(false, Some(std::ffi::OsStr::new("0"))));
    }

    #[test]
    fn neutre_et_reglages() {
        let a = Adjust::default();
        assert!(!a.needs_table());
        let [r, _, b] = a.ramps(256, None);
        assert_eq!(
            (r[0], r[255], r[128]),
            (0, 65535, (128.0 / 255.0 * 65535.0f32).round() as u16)
        );
        let mut c = a.clone();
        assert!(c.set("blue", 0.8) && c.needs_table());
        assert!(!c.set("inconnu", 1.0));
        assert!(c.set("gamma", 9.0) && c.gamma == 2.5, "borné");
        let [_, _, b2] = c.ramps(256, None);
        assert!(b2[255] < b[255], "bleu atténué");
        let mut d = Adjust::default();
        d.set("brightness", 0.2);
        assert!(d.ramps(16, None)[0][0] > 0, "noir relevé");
    }

    #[test]
    fn images_de_test() {
        // Mire embarquée : un PNG valide (signature), assez grand pour un écran.
        assert_eq!(&MIRE[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes(MIRE[16..20].try_into().unwrap());
        assert!(w >= 1920, "mire de {w} px");
        let (_, _, c) = curves_image(&Adjust::default(), None, 64, 40);
        assert_eq!(c.len(), 64 * 40 * 4);
        // Deux écrans côte à côte : le second commence où finit le premier.
        let all = (0.0, 0.0, 200.0, 100.0);
        let (_, _, a) = span_image(all, (0.0, 0.0, 100.0, 100.0), 10, 4);
        let (_, _, b) = span_image(all, (100.0, 0.0, 100.0, 100.0), 10, 4);
        assert!(
            a[(9 * 4) as usize] < b[0],
            "gris continu d'un écran à l'autre"
        );
        let mut g = Adjust::default();
        assert!(g.is_default());
        g.set("gamma_red", 1.4);
        assert!(
            g.curve(0, 0.5, None) > g.curve(1, 0.5, None),
            "courbe du rouge relevée"
        );
    }

    #[test]
    fn fichier_cal_d_argyll() {
        let src = "CAL\nNUMBER_OF_FIELDS 4\nBEGIN_DATA_FORMAT\nRGB_I RGB_R RGB_G RGB_B\nEND_DATA_FORMAT\nNUMBER_OF_SETS 3\nBEGIN_DATA\n0.0 0.0 0.0 0.0\n0.5 0.4 0.5 0.6\n1.0 0.9 1.0 1.0\nEND_DATA\n";
        let cal = parse_cal(src).unwrap();
        assert!((cal.eval(0, 0.5) - 0.4).abs() < 1e-6);
        assert!((cal.eval(0, 0.25) - 0.2).abs() < 1e-6);
        assert!((cal.eval(2, 1.0) - 1.0).abs() < 1e-6);
        let mut a = Adjust {
            calibration: "/x/ecran.cal".into(),
            ..Default::default()
        };
        assert!(a.needs_table() && a.icc().is_none());
        a.calibration = "/x/ecran.ICC".into();
        assert_eq!(a.icc(), Some("/x/ecran.ICC"));
        assert!(parse_cal("rien").is_err());
    }
}
