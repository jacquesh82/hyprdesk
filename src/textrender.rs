//! Rendu du texte réglé une fois pour toutes les applications (MLG-371) :
//! lissage, hinting, ordre des sous-pixels et épaisseur, choisis dans
//! Réglages → Thème → Texte (`font_rendering`), et posés partout :
//!
//! - **fontconfig** : `~/.config/fontconfig/conf.d/50-hyprdesk-rendu.conf`,
//!   fichier tenu par hyprdesk (un fichier d'un autre au même nom est gardé
//!   en `.avant-hyprdesk.bak`). `50-user.conf` le lit avant le `fonts.conf`
//!   de l'utilisateur, qui garde donc le dernier mot : [`user_overrides`] le
//!   dit dans la page et dans `doctor` ;
//! - **GTK** : gsettings `org.gnome.desktop.interface` (`font-antialiasing`,
//!   `font-hinting`, `font-rgba-order`, et `font-rendering = manual`, sans
//!   quoi GTK 4.16 et suivants ignorent le hinting) ; les valeurs d'avant
//!   sont gardées une fois dans l'état de hyprdesk et remises par « Laisser
//!   chaque application » ;
//! - **Qt** : fontconfig ; avec le thème de plateforme KDE, les clés `Xft*`
//!   de `kdeglobals` (copie `.avant-hyprdesk.bak` d'abord) ;
//! - **épaisseur renforcée** : l'assombrissement des fûts de FreeType
//!   (`FREETYPE_PROPERTIES`, posé dans `env.lua` pour les applications
//!   lancées ensuite), et la police de l'interface de hyprdesk passe à la
//!   graisse au-dessus (son moteur de texte n'a ni hinting ni sous-pixel).
//!
//! Par défaut (`auto`), le préréglage suit la densité des écrans
//! ([`auto_preset`]) — à une première installation seulement : une
//! installation existante sans valeur reçoit une fois `system` ([`settle`],
//! règle de MLG-410), et rien ne change à la mise à jour. L'aperçu de la page est rendu par `pango-view` avec
//! les mêmes options ([`preview`]) ; sans lui, la page le dit (`doctor`
//! aussi).

use std::path::{Path, PathBuf};

/// Clé de configuration (`font_rendering`).
pub const KEY: &str = "font_rendering";

/// Marque de l'état : le défaut a été tranché pour cette installation (MLG-410).
const DECIDED: &str = "rendu-du-texte.decide";

/// Marque du fichier fontconfig tenu par hyprdesk.
const MARK: &str = "hyprdesk : rendu du texte";
const BAK: &str = ".avant-hyprdesk.bak";
const SCHEMA: &str = "org.gnome.desktop.interface";
/// Assombrissement des fûts de FreeType (CFF et auto-hinter).
pub const STEM_DARKENING: &str = "cff:no-stem-darkening=0 autofitter:no-stem-darkening=0";
const FREETYPE_VAR: &str = "FREETYPE_PROPERTIES";

/// Lissage des contours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Smoothing {
    None,
    Grayscale,
    Subpixel,
}

/// Ordre des sous-pixels de l'écran (lissage sous-pixel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    Rgb,
    Bgr,
    Vrgb,
    Vbgr,
}

/// Ajustement des contours à la grille des pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hinting {
    None,
    Slight,
    Medium,
    Full,
}

/// Épaisseur du trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Normal,
    Stronger,
}

macro_rules! ids {
    ($t:ty, $($v:ident => $id:literal, $label:literal);+ $(;)?) => {
        impl $t {
            pub const ALL: &'static [$t] = &[$(<$t>::$v),+];
            pub fn id(self) -> &'static str {
                match self { $(<$t>::$v => $id),+ }
            }
            pub fn label(self) -> &'static str {
                match self { $(<$t>::$v => $label),+ }
            }
            pub fn from_id(s: &str) -> Option<$t> {
                match s { $($id => Some(<$t>::$v),)+ _ => None }
            }
        }
        impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(crate::i18n::tr(self.label()))
            }
        }
    };
}

ids!(Smoothing,
    None => "none", "Aucun";
    Grayscale => "grayscale", "Niveaux de gris";
    Subpixel => "subpixel", "Sous-pixel (couleur)");
ids!(Order,
    Rgb => "rgb", "RVB horizontal";
    Bgr => "bgr", "BVR horizontal";
    Vrgb => "vrgb", "RVB vertical";
    Vbgr => "vbgr", "BVR vertical");
ids!(Hinting,
    None => "none", "Aucun";
    Slight => "slight", "Léger";
    Medium => "medium", "Moyen";
    Full => "full", "Fort");
ids!(Weight,
    Normal => "normal", "Normale";
    Stronger => "stronger", "Renforcée");

/// Réglages effectifs du rendu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rendering {
    pub smoothing: Smoothing,
    pub order: Order,
    pub hinting: Hinting,
    pub weight: Weight,
}

/// Préréglages de la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    Crisp,
    Soft,
    HiDpi,
}

ids!(Preset,
    Crisp => "net", "Net";
    Soft => "doux", "Doux (façon macOS)";
    HiDpi => "hidpi", "Écran haute densité");

impl Preset {
    pub fn rendering(self) -> Rendering {
        let (smoothing, hinting, weight) = match self {
            Preset::Crisp => (Smoothing::Subpixel, Hinting::Slight, Weight::Normal),
            Preset::Soft => (Smoothing::Grayscale, Hinting::None, Weight::Stronger),
            Preset::HiDpi => (Smoothing::Grayscale, Hinting::None, Weight::Normal),
        };
        Rendering {
            smoothing,
            order: Order::Rgb,
            hinting,
            weight,
        }
    }

    /// Ce que le préréglage fait, en une ligne.
    pub fn summary(self) -> &'static str {
        match self {
            Preset::Crisp => {
                "Sous-pixel RVB, hinting léger : contours nets sur un écran de densité courante."
            }
            Preset::Soft => {
                "Niveaux de gris, sans hinting, trait renforcé : formes fidèles, comme sur macOS."
            }
            Preset::HiDpi => {
                "Niveaux de gris, sans hinting : les pixels sont assez fins pour s'en passer."
            }
        }
    }
}

/// Valeur de `font_rendering`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Setting {
    /// Préréglage choisi d'après la densité des écrans (défaut).
    Auto,
    /// hyprdesk ne pose rien : chaque application garde ses réglages.
    System,
    Preset(Preset),
    Custom(Rendering),
}

impl Setting {
    /// `""`/`auto`, `system`, `net`, `doux`, `hidpi`, ou quatre mots :
    /// `<lissage> <hinting> <ordre> <épaisseur>` (`grayscale slight rgb normal`).
    pub fn parse(s: &str) -> Option<Setting> {
        let s = s.trim().to_lowercase();
        match s.as_str() {
            "" | "auto" => return Some(Setting::Auto),
            "system" | "none" => return Some(Setting::System),
            _ => {}
        }
        if let Some(p) = Preset::from_id(&s) {
            return Some(Setting::Preset(p));
        }
        let w: Vec<&str> = s.split_whitespace().collect();
        let [a, h, o, e] = w.as_slice() else {
            return None;
        };
        Some(Setting::of(Rendering {
            smoothing: Smoothing::from_id(a)?,
            hinting: Hinting::from_id(h)?,
            order: Order::from_id(o)?,
            weight: Weight::from_id(e)?,
        }))
    }

    /// Réglages libres, ramenés au préréglage qu'ils égalent.
    pub fn of(r: Rendering) -> Setting {
        Preset::ALL
            .iter()
            .find(|p| p.rendering() == r)
            .map(|p| Setting::Preset(*p))
            .unwrap_or(Setting::Custom(r))
    }

    /// Valeur enregistrée (vide pour `auto`, le défaut).
    pub fn value(self) -> String {
        match self {
            Setting::Auto => String::new(),
            Setting::System => "system".into(),
            Setting::Preset(p) => p.id().into(),
            Setting::Custom(r) => format!(
                "{} {} {} {}",
                r.smoothing.id(),
                r.hinting.id(),
                r.order.id(),
                r.weight.id()
            ),
        }
    }

    /// Réglages à poser (`None` : rien, chaque application garde les siens).
    pub fn resolve(self, screens: &[Screen]) -> Option<Rendering> {
        match self {
            Setting::Auto => Some(auto_preset(screens).rendering()),
            Setting::System => None,
            Setting::Preset(p) => Some(p.rendering()),
            Setting::Custom(r) => Some(r),
        }
    }

    /// Épaisseur, sans les écrans : `auto` ne renforce jamais le trait.
    pub fn weight(self) -> Weight {
        match self {
            Setting::Preset(p) => p.rendering().weight,
            Setting::Custom(r) => r.weight,
            Setting::Auto | Setting::System => Weight::Normal,
        }
    }
}

/// Valeur de la config, illisible comprise (alors `auto`).
pub fn setting(value: &str) -> Setting {
    Setting::parse(value).unwrap_or(Setting::Auto)
}

/// Une seule fois (marque dans l'état de hyprdesk) : une installation
/// existante sans `font_rendering` reçoit `system` dans settings.lua (et
/// dans `cfg`) : la mise à jour ne change pas son rendu (MLG-410). Une
/// première installation garde `auto` ; un choix explicite n'est pas touché.
/// Rend le réglage écrit.
pub fn settle(
    config_path: &Path,
    roots: &Roots,
    cfg: &mut crate::config::Config,
) -> Result<Option<Setting>, String> {
    let wrote = crate::new_default::settle(config_path, &roots.state, DECIDED, cfg, KEY, |c| {
        c.general.font_rendering = Setting::System.value()
    })?;
    Ok(wrote.then_some(Setting::System))
}

// --- Densité des écrans ----------------------------------------------------

/// Un écran, tel que Hyprland le décrit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width_px: u32,
    pub width_mm: u32,
    pub scale: f64,
}

impl Screen {
    /// Points par pouce, si Hyprland connaît la taille physique.
    pub fn ppi(&self) -> Option<f64> {
        (self.width_mm > 0).then(|| f64::from(self.width_px) * 25.4 / f64::from(self.width_mm))
    }

    /// Écran dense : mis à l'échelle 1,5 au moins, ou 170 points par pouce.
    pub fn dense(&self) -> bool {
        self.scale >= 1.5 || self.ppi().is_some_and(|p| p >= 170.0)
    }
}

/// Préréglage par défaut : « Écran haute densité » si tous les écrans sont
/// denses (fontconfig ne règle pas écran par écran), sinon « Net ».
pub fn auto_preset(screens: &[Screen]) -> Preset {
    if !screens.is_empty() && screens.iter().all(Screen::dense) {
        Preset::HiDpi
    } else {
        Preset::Crisp
    }
}

/// Écrans de `hyprctl monitors -j`.
pub fn parse_monitors(json: &str) -> Vec<Screen> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .filter(|m| !m["disabled"].as_bool().unwrap_or(false))
        .map(|m| Screen {
            width_px: m["width"].as_u64().unwrap_or(0) as u32,
            width_mm: m["physicalWidth"].as_u64().unwrap_or(0) as u32,
            scale: m["scale"].as_f64().unwrap_or(1.0),
        })
        .collect()
}

/// Écrans de la session (vide hors de Hyprland).
pub fn screens() -> Vec<Screen> {
    crate::compositeur::hyprctl::commande()
        .args(["monitors", "-j"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_monitors(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

// --- Fichiers générés (logique pure) ---------------------------------------

/// Fichier fontconfig tenu par hyprdesk.
pub fn fontconfig_xml(r: &Rendering) -> String {
    let antialias = r.smoothing != Smoothing::None;
    let rgba = match r.smoothing {
        Smoothing::Subpixel => r.order.id(),
        _ => "none",
    };
    let lcdfilter = if r.smoothing == Smoothing::Subpixel {
        "lcddefault"
    } else {
        "lcdnone"
    };
    let hintstyle = format!("hint{}", r.hinting.id());
    let hinting = r.hinting != Hinting::None;
    format!(
        "<?xml version=\"1.0\"?>\n\
         <!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n\
         <!-- {MARK} (Réglages → Thème → Texte). Fichier tenu par hyprdesk :\n     \
         réécrit à chaque changement ; ~/.config/fontconfig/fonts.conf passe après lui. -->\n\
         <fontconfig>\n\
         \x20 <match target=\"font\">\n\
         \x20   <edit name=\"antialias\" mode=\"assign\"><bool>{antialias}</bool></edit>\n\
         \x20   <edit name=\"hinting\" mode=\"assign\"><bool>{hinting}</bool></edit>\n\
         \x20   <edit name=\"hintstyle\" mode=\"assign\"><const>{hintstyle}</const></edit>\n\
         \x20   <edit name=\"rgba\" mode=\"assign\"><const>{rgba}</const></edit>\n\
         \x20   <edit name=\"lcdfilter\" mode=\"assign\"><const>{lcdfilter}</const></edit>\n\
         \x20 </match>\n\
         </fontconfig>\n"
    )
}

/// Le fichier est celui de hyprdesk.
pub fn is_ours(text: &str) -> bool {
    text.contains(MARK)
}

/// Clés gsettings de GTK, dans l'ordre où elles sont posées.
pub fn gsettings_values(r: &Rendering) -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "font-antialiasing",
            match r.smoothing {
                Smoothing::None => "none",
                Smoothing::Grayscale => "grayscale",
                Smoothing::Subpixel => "rgba",
            },
        ),
        ("font-hinting", r.hinting.id()),
        ("font-rgba-order", r.order.id()),
        ("font-rendering", "manual"),
    ]
}

/// Clés posées dans gsettings, pour la copie des valeurs d'avant.
pub const GSETTINGS_KEYS: [&str; 4] = [
    "font-antialiasing",
    "font-hinting",
    "font-rgba-order",
    "font-rendering",
];

/// Clés de `kdeglobals` (section `General`) lues par le thème Qt de KDE.
pub const KDE_KEYS: [&str; 3] = ["XftAntialias", "XftHintStyle", "XftSubPixel"];

/// `kdeglobals` avec les réglages (`None` : clés remises comme dans `avant`,
/// la copie d'avant la première écriture, ou retirées).
pub fn kdeglobals(text: &str, r: Option<&Rendering>, avant: Option<&str>) -> String {
    let values: [Option<String>; 3] = match r {
        Some(r) => [
            Some((r.smoothing != Smoothing::None).to_string()),
            Some(format!("hint{}", r.hinting.id())),
            Some(
                match r.smoothing {
                    Smoothing::Subpixel => r.order.id(),
                    _ => "none",
                }
                .to_string(),
            ),
        ],
        None => KDE_KEYS.map(|k| avant.and_then(|a| crate::filedialog::ini_get(a, "General", k))),
    };
    let mut out = text.to_string();
    for (k, v) in KDE_KEYS.iter().zip(values.iter()) {
        out = crate::filedialog::ini_set(&out, "General", k, v.as_deref());
    }
    out
}

/// Variables d'environnement pour les applications lancées ensuite : le
/// trait renforcé de FreeType. Une valeur posée par un autre est laissée.
pub fn env_vars(
    s: Setting,
    get: impl Fn(&str) -> Option<String>,
) -> Vec<(&'static str, &'static str)> {
    if s.weight() != Weight::Stronger {
        return Vec::new();
    }
    match get(FREETYPE_VAR) {
        Some(v) if !v.is_empty() && v != STEM_DARKENING => Vec::new(),
        _ => vec![(FREETYPE_VAR, STEM_DARKENING)],
    }
}

/// Propriétés de rendu qu'un fichier fontconfig assigne lui aussi.
pub fn user_overrides(text: &str) -> Vec<&'static str> {
    const PROPS: [&str; 6] = [
        "antialias",
        "hinting",
        "hintstyle",
        "rgba",
        "lcdfilter",
        "embolden",
    ];
    let mut found: Vec<&'static str> = Vec::new();
    for chunk in text.split("<edit").skip(1) {
        let head = chunk.split('>').next().unwrap_or("");
        let name = ["name=\"", "name='"].iter().find_map(|q| {
            head.split_once(q)
                .and_then(|(_, rest)| rest.split(['"', '\'']).next())
        });
        if let Some(p) = name.and_then(|n| PROPS.iter().find(|p| **p == n.trim()))
            && !found.contains(p)
        {
            found.push(p);
        }
    }
    found
}

/// Arguments de `pango-view` pour l'aperçu.
#[allow(clippy::too_many_arguments)]
pub fn pango_args(
    r: &Rendering,
    family: &str,
    size_px: f32,
    fg: &str,
    bg: &str,
    width_px: u32,
    text: &str,
    out: &Path,
) -> Vec<String> {
    let antialias = match r.smoothing {
        Smoothing::None => "none",
        Smoothing::Grayscale => "gray",
        Smoothing::Subpixel => "subpixel",
    };
    let mut a = vec![
        "-q".to_string(),
        "--pixels".into(),
        format!("--font={family} {size_px}px"),
        format!("--antialias={antialias}"),
        format!("--hinting={}", r.hinting.id()),
        format!(
            "--hint-metrics={}",
            if r.hinting == Hinting::None {
                "off"
            } else {
                "on"
            }
        ),
        format!("--foreground={fg}"),
        format!("--background={bg}"),
        "--margin=12".into(),
        format!("--width={width_px}"),
        "--wrap=word".into(),
    ];
    if r.smoothing == Smoothing::Subpixel {
        a.push(format!("--subpixel-order={}", r.order.id()));
    }
    a.push(format!("--text={text}"));
    a.push(format!("--output={}", out.display()));
    a
}

// --- Dossiers et application -----------------------------------------------

/// Dossiers en jeu (tests : un dossier temporaire).
#[derive(Debug, Clone)]
pub struct Roots {
    /// `$XDG_CONFIG_HOME` ou `~/.config`.
    pub config: PathBuf,
    /// `$XDG_STATE_HOME/hyprdesk` ou `~/.local/state/hyprdesk`.
    pub state: PathBuf,
}

impl Roots {
    pub fn from_env() -> Roots {
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let dir = |var: &str, rel: &str| {
            std::env::var(var)
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(rel))
        };
        Roots {
            config: dir("XDG_CONFIG_HOME", ".config"),
            state: dir("XDG_STATE_HOME", ".local/state").join("hyprdesk"),
        }
    }

    pub fn fontconfig(&self) -> PathBuf {
        self.config
            .join("fontconfig")
            .join("conf.d")
            .join("50-hyprdesk-rendu.conf")
    }

    /// `fonts.conf` de l'utilisateur, lu après le fichier de hyprdesk.
    pub fn user_fonts_conf(&self) -> PathBuf {
        self.config.join("fontconfig").join("fonts.conf")
    }

    pub fn kdeglobals(&self) -> PathBuf {
        self.config.join("kdeglobals")
    }

    /// Valeurs gsettings d'avant la première écriture.
    pub fn gsettings_backup(&self) -> PathBuf {
        self.state.join("rendu-du-texte.avant")
    }
}

fn bak(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(BAK);
    PathBuf::from(s)
}

fn write(p: &Path, text: &str) -> Result<bool, String> {
    if std::fs::read_to_string(p).ok().as_deref() == Some(text) {
        return Ok(false);
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{} : {e}", d.display()))?;
    }
    std::fs::write(p, text).map_err(|e| format!("{} : {e}", p.display()))?;
    Ok(true)
}

/// Le thème de plateforme Qt est celui de KDE (il lit `kdeglobals`).
pub fn qt_reads_kdeglobals(platform_theme: Option<&str>) -> bool {
    platform_theme.is_some_and(|t| t.trim().to_lowercase().starts_with("kde"))
}

/// Pose (ou retire) les fichiers : fontconfig, et `kdeglobals` quand Qt le
/// lit. Rend les fichiers écrits.
pub fn apply_files(
    roots: &Roots,
    r: Option<&Rendering>,
    qt_theme: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let mut done = Vec::new();
    let fc = roots.fontconfig();
    let current = std::fs::read_to_string(&fc).ok();
    match r {
        Some(r) => {
            if let Some(c) = current.as_deref()
                && !is_ours(c)
                && !bak(&fc).exists()
            {
                std::fs::copy(&fc, bak(&fc)).map_err(|e| format!("{} : {e}", fc.display()))?;
            }
            if write(&fc, &fontconfig_xml(r))? {
                done.push(fc.clone());
            }
        }
        None => {
            if current.as_deref().is_some_and(is_ours) {
                // le fichier d'un autre gardé de côté reprend sa place
                if bak(&fc).exists() {
                    std::fs::rename(bak(&fc), &fc)
                } else {
                    std::fs::remove_file(&fc)
                }
                .map_err(|e| format!("{} : {e}", fc.display()))?;
                done.push(fc.clone());
            }
        }
    }
    let kde = roots.kdeglobals();
    let kde_bak = bak(&kde);
    if r.is_some() && qt_reads_kdeglobals(qt_theme) || r.is_none() && kde_bak.exists() {
        let text = std::fs::read_to_string(&kde).unwrap_or_default();
        if r.is_some() && kde.exists() && !kde_bak.exists() {
            std::fs::copy(&kde, &kde_bak).map_err(|e| format!("{} : {e}", kde.display()))?;
        }
        let avant = std::fs::read_to_string(&kde_bak).ok();
        let new = kdeglobals(&text, r, avant.as_deref());
        if write(&kde, &new)? {
            done.push(kde.clone());
        }
        // remis une fois : la copie part, les réglages faits ensuite dans
        // KDE ne seront plus ramenés à chaque démarrage
        if r.is_none() {
            std::fs::remove_file(&kde_bak).map_err(|e| format!("{} : {e}", kde.display()))?;
        }
    }
    Ok(done)
}

pub(crate) fn gsettings_get(key: &str) -> Option<String> {
    let o = std::process::Command::new("gsettings")
        .args(["get", SCHEMA, key])
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub(crate) fn gsettings_set(key: &str, value: &str) -> Result<(), String> {
    let v = value.trim().trim_matches('\'');
    let o = std::process::Command::new("gsettings")
        .args(["set", SCHEMA, key, v])
        .output()
        .map_err(|e| format!("gsettings : {e}"))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!(
            "gsettings {key} : {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}

/// Copie des valeurs d'avant, lue : `clé=valeur` par ligne.
pub fn parse_backup(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| GSETTINGS_KEYS.contains(&k.trim()))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// Pose (ou remet) les réglages de GTK par gsettings. Sans gsettings : rien.
pub fn apply_gsettings(roots: &Roots, r: Option<&Rendering>) -> Result<(), String> {
    if cfg!(test) || !crate::apptheme::in_path("gsettings") {
        return Ok(());
    }
    let backup = roots.gsettings_backup();
    match r {
        Some(r) => {
            if !backup.exists() {
                let lines: String = GSETTINGS_KEYS
                    .iter()
                    .filter_map(|k| gsettings_get(k).map(|v| format!("{k}={v}\n")))
                    .collect();
                write(&backup, &lines)?;
            }
            let mut errs = Vec::new();
            for (k, v) in gsettings_values(r) {
                if gsettings_get(k).is_some_and(|cur| cur.trim_matches('\'') == v) {
                    continue;
                }
                if let Err(e) = gsettings_set(k, v) {
                    errs.push(e);
                }
            }
            if errs.is_empty() {
                Ok(())
            } else {
                Err(errs.join(" ; "))
            }
        }
        None => {
            let Ok(text) = std::fs::read_to_string(&backup) else {
                return Ok(());
            };
            for (k, v) in parse_backup(&text) {
                gsettings_set(&k, &v)?;
            }
            std::fs::remove_file(&backup).map_err(|e| format!("{} : {e}", backup.display()))
        }
    }
}

/// Pose le réglage partout (fichiers puis gsettings) ; rend les fichiers écrits.
pub fn apply(roots: &Roots, s: Setting, screens: &[Screen]) -> Result<Vec<PathBuf>, String> {
    let r = s.resolve(screens);
    let qt = std::env::var("QT_QPA_PLATFORMTHEME").ok();
    let done = apply_files(roots, r.as_ref(), qt.as_deref())?;
    apply_gsettings(roots, r.as_ref())?;
    Ok(done)
}

/// Fichiers fontconfig qui assignent aussi le rendu et passent après celui
/// de hyprdesk : `fonts.conf` de l'utilisateur, `/etc/fonts/local.conf`.
pub fn overriding_files(roots: &Roots) -> Vec<(PathBuf, Vec<&'static str>)> {
    [
        roots.user_fonts_conf(),
        PathBuf::from("/etc/fonts/local.conf"),
    ]
    .into_iter()
    .filter_map(|p| {
        let props = user_overrides(&std::fs::read_to_string(&p).ok()?);
        (!props.is_empty()).then_some((p, props))
    })
    .collect()
}

/// `pango-view` est là (aperçu de la page).
pub fn preview_available() -> bool {
    crate::apptheme::in_path("pango-view")
}

/// Aperçu : un paragraphe rendu par `pango-view` avec ces réglages, dans
/// le cache (nom tiré des arguments : rendu une fois par combinaison).
pub fn preview(
    r: &Rendering,
    family: &str,
    size_px: f32,
    fg: &str,
    bg: &str,
    width_px: u32,
) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    if !preview_available() {
        return Err(crate::i18n::tr("pango-view absent (paquet pango) : pas d'aperçu").into());
    }
    let text = crate::i18n::tr(
        "Portez ce vieux whisky au juge blond qui fume. Le bureau, à votre rythme : \
         0123456789 — Éléphant, cœur, façade.",
    );
    let dir = std::env::var("XDG_CACHE_HOME")
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache"))
        .join("hyprdesk")
        .join("rendu-du-texte");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let probe = pango_args(r, family, size_px, fg, bg, width_px, text, Path::new(""));
    probe.hash(&mut h);
    let out = dir.join(format!("{:016x}.png", h.finish()));
    if out.exists() {
        return Ok(out);
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let mut cmd = std::process::Command::new("pango-view");
    cmd.args(pango_args(r, family, size_px, fg, bg, width_px, text, &out));
    if r.weight == Weight::Stronger {
        cmd.env(FREETYPE_VAR, STEM_DARKENING);
    } else {
        cmd.env_remove(FREETYPE_VAR);
    }
    let o = cmd.output().map_err(|e| format!("pango-view : {e}"))?;
    if o.status.success() && out.exists() {
        Ok(out)
    } else {
        Err(format!(
            "pango-view : {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}

/// Une ligne qui dit ce qui est posé (page et `doctor`).
pub fn describe(r: &Rendering) -> String {
    let mut parts = vec![format!(
        "{} {}",
        crate::i18n::tr("lissage"),
        crate::i18n::tr(r.smoothing.label()).to_lowercase()
    )];
    if r.smoothing == Smoothing::Subpixel {
        parts.push(crate::i18n::tr(r.order.label()).to_string());
    }
    parts.push(format!(
        "{} {}",
        crate::i18n::tr("hinting"),
        crate::i18n::tr(r.hinting.label()).to_lowercase()
    ));
    parts.push(format!(
        "{} {}",
        crate::i18n::tr("trait"),
        crate::i18n::tr(r.weight.label()).to_lowercase()
    ));
    parts.join(", ")
}

/// Nom du choix, tel que la page le montre.
pub fn choice_label(s: Setting, screens: &[Screen]) -> String {
    match s {
        Setting::Auto => crate::tr!(
            "Automatique, selon les écrans : {p}",
            p = crate::i18n::tr(auto_preset(screens).label())
        ),
        Setting::System => crate::i18n::tr("Laisser chaque application").to_string(),
        Setting::Preset(p) => crate::i18n::tr(p.label()).to_string(),
        Setting::Custom(_) => crate::i18n::tr("Personnalisé").to_string(),
    }
}

/// Section de `hyprdesk doctor`.
pub fn rapport(value: &str) -> String {
    let roots = Roots::from_env();
    let s = setting(value);
    let screens = screens();
    let mut out = vec![format!(
        "{} {}",
        crate::i18n::tr("Rendu du texte (Réglages → Thème → Texte) :"),
        choice_label(s, &screens)
    )];
    match s.resolve(&screens) {
        None => out.push(format!(
            "  {}",
            crate::i18n::tr("rien de posé : chaque application garde ses réglages")
        )),
        Some(r) => {
            out.push(format!("  {}", describe(&r)));
            let fc = roots.fontconfig();
            out.push(format!(
                "  fontconfig : {} ({})",
                fc.display(),
                if std::fs::read_to_string(&fc)
                    .ok()
                    .is_some_and(|t| is_ours(&t))
                {
                    crate::i18n::tr("posé")
                } else {
                    crate::i18n::tr("absent : posé au démarrage du démon")
                }
            ));
            if crate::apptheme::in_path("gsettings") {
                let cur: Vec<String> = GSETTINGS_KEYS
                    .iter()
                    .map(|k| format!("{k} {}", gsettings_get(k).unwrap_or_else(|| "?".into())))
                    .collect();
                out.push(format!("  GTK (gsettings) : {}", cur.join(", ")));
            }
            let qt = std::env::var("QT_QPA_PLATFORMTHEME").ok();
            out.push(format!(
                "  Qt : {}",
                if qt_reads_kdeglobals(qt.as_deref()) {
                    crate::i18n::tr("fontconfig et kdeglobals (thème de plateforme KDE)")
                } else {
                    crate::i18n::tr("fontconfig")
                }
            ));
        }
    }
    for (p, props) in overriding_files(&roots) {
        out.push(format!(
            "  {}",
            crate::tr!(
                "{f} règle aussi {p} : il passe après hyprdesk et l'emporte",
                f = p.display().to_string(),
                p = props.join(", ")
            )
        ));
    }
    if !preview_available() {
        out.push(format!(
            "  {}",
            crate::i18n::tr("pango-view absent (paquet pango) : pas d'aperçu dans la page")
        ));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: Smoothing, h: Hinting, o: Order, w: Weight) -> Rendering {
        Rendering {
            smoothing: s,
            order: o,
            hinting: h,
            weight: w,
        }
    }

    #[test]
    fn valeurs_lues_et_rendues() {
        assert_eq!(Setting::parse(""), Some(Setting::Auto));
        assert_eq!(Setting::parse(" Auto "), Some(Setting::Auto));
        assert_eq!(Setting::parse("system"), Some(Setting::System));
        assert_eq!(Setting::parse("doux"), Some(Setting::Preset(Preset::Soft)));
        assert_eq!(Setting::parse("n'importe"), None);
        assert_eq!(Setting::parse("grayscale slight"), None);
        assert_eq!(Setting::parse("grayscale slight rgb lourd"), None);
        let c = Setting::parse("none full bgr normal").unwrap();
        assert_eq!(
            c,
            Setting::Custom(r(
                Smoothing::None,
                Hinting::Full,
                Order::Bgr,
                Weight::Normal
            ))
        );
        for s in [
            Setting::Auto,
            Setting::System,
            Setting::Preset(Preset::HiDpi),
            c,
        ] {
            assert_eq!(Setting::parse(&s.value()), Some(s), "{s:?}");
        }
        assert_eq!(Setting::Auto.value(), "");
    }

    #[test]
    fn reglages_egaux_a_un_preregle_le_nomment() {
        let soft = Preset::Soft.rendering();
        assert_eq!(Setting::of(soft), Setting::Preset(Preset::Soft));
        assert_eq!(
            Setting::parse("grayscale none rgb stronger"),
            Some(Setting::Preset(Preset::Soft))
        );
        let autre = Rendering {
            hinting: Hinting::Full,
            ..soft
        };
        assert_eq!(Setting::of(autre), Setting::Custom(autre));
    }

    #[test]
    fn densite_des_ecrans() {
        let courant = Screen {
            width_px: 2560,
            width_mm: 600,
            scale: 1.0,
        };
        let dense = Screen {
            width_px: 2560,
            width_mm: 344,
            scale: 1.0,
        };
        let mis_a_l_echelle = Screen {
            width_px: 1920,
            width_mm: 0,
            scale: 2.0,
        };
        assert!(!courant.dense());
        assert!(dense.dense(), "{:?}", dense.ppi());
        assert!(mis_a_l_echelle.dense());
        assert_eq!(auto_preset(&[]), Preset::Crisp);
        assert_eq!(auto_preset(&[courant]), Preset::Crisp);
        assert_eq!(auto_preset(&[dense, mis_a_l_echelle]), Preset::HiDpi);
        // un seul écran courant suffit : fontconfig ne règle pas par écran
        assert_eq!(auto_preset(&[dense, courant]), Preset::Crisp);
        assert_eq!(
            Setting::Auto.resolve(&[dense]),
            Some(Preset::HiDpi.rendering())
        );
        assert_eq!(Setting::System.resolve(&[dense]), None);
    }

    #[test]
    fn ecrans_de_hyprctl() {
        let j = r#"[{"name":"DP-1","width":2560,"height":1440,"physicalWidth":600,"scale":1.0},
                   {"name":"HDMI-A-1","width":2560,"physicalWidth":360,"scale":1.6},
                   {"name":"X","width":800,"physicalWidth":200,"scale":1.0,"disabled":true}]"#;
        let s = parse_monitors(j);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].scale, 1.6);
        assert_eq!(s[0].width_mm, 600);
        assert!(parse_monitors("pas du json").is_empty());
    }

    #[test]
    fn fichier_fontconfig() {
        let net = fontconfig_xml(&Preset::Crisp.rendering());
        assert!(is_ours(&net));
        assert!(net.contains("<const>hintslight</const>"));
        assert!(net.contains("<edit name=\"rgba\" mode=\"assign\"><const>rgb</const>"));
        assert!(net.contains("<const>lcddefault</const>"));
        assert!(net.contains("<edit name=\"hinting\" mode=\"assign\"><bool>true</bool>"));
        let gris = fontconfig_xml(&Preset::HiDpi.rendering());
        assert!(gris.contains("<const>hintnone</const>"));
        assert!(gris.contains("<edit name=\"hinting\" mode=\"assign\"><bool>false</bool>"));
        assert!(gris.contains("<const>none</const>"));
        assert!(gris.contains("<const>lcdnone</const>"));
        let brut = fontconfig_xml(&r(
            Smoothing::None,
            Hinting::Full,
            Order::Vbgr,
            Weight::Normal,
        ));
        assert!(brut.contains("<edit name=\"antialias\" mode=\"assign\"><bool>false</bool>"));
        // l'ordre ne compte qu'en sous-pixel
        assert!(!brut.contains("vbgr"));
        assert!(!is_ours("<fontconfig/>"));
        // le fichier généré ne se signale pas lui-même comme un conflit
        assert_eq!(user_overrides(&gris).len(), 5);
    }

    #[test]
    fn cles_gsettings() {
        let v = gsettings_values(&r(
            Smoothing::Subpixel,
            Hinting::Medium,
            Order::Bgr,
            Weight::Normal,
        ));
        assert_eq!(
            v,
            vec![
                ("font-antialiasing", "rgba"),
                ("font-hinting", "medium"),
                ("font-rgba-order", "bgr"),
                ("font-rendering", "manual"),
            ]
        );
        assert_eq!(
            gsettings_values(&Preset::Soft.rendering())[0],
            ("font-antialiasing", "grayscale")
        );
        let b = parse_backup("font-hinting='slight'\nautre=1\nfont-rendering='automatic'\n");
        assert_eq!(
            b,
            vec![
                ("font-hinting".to_string(), "'slight'".to_string()),
                ("font-rendering".to_string(), "'automatic'".to_string())
            ]
        );
    }

    #[test]
    fn kdeglobals_pose_puis_remis() {
        let avant = "[General]\nfont=Lato,10\nXftHintStyle=hintfull\n\n[KDE]\nx=1\n";
        let pose = kdeglobals(avant, Some(&Preset::Crisp.rendering()), None);
        assert!(pose.contains("XftHintStyle=hintslight"));
        assert!(pose.contains("XftAntialias=true"));
        assert!(pose.contains("XftSubPixel=rgb"));
        assert!(pose.contains("font=Lato,10"));
        assert!(pose.contains("[KDE]\nx=1"));
        let remis = kdeglobals(&pose, None, Some(avant));
        assert!(remis.contains("XftHintStyle=hintfull"));
        assert!(!remis.contains("XftAntialias"));
        assert!(!remis.contains("XftSubPixel"));
        assert!(qt_reads_kdeglobals(Some("kde")));
        assert!(!qt_reads_kdeglobals(Some("qt6ct")));
        assert!(!qt_reads_kdeglobals(None));
    }

    #[test]
    fn trait_renforce_par_l_environnement() {
        let doux = Setting::Preset(Preset::Soft);
        assert_eq!(
            env_vars(doux, |_| None),
            vec![("FREETYPE_PROPERTIES", STEM_DARKENING)]
        );
        // déjà posé par hyprdesk : gardé
        assert_eq!(
            env_vars(doux, |_| Some(STEM_DARKENING.to_string())).len(),
            1
        );
        // posé par un autre : laissé
        assert!(env_vars(doux, |_| Some("truetype:interpreter-version=35".into())).is_empty());
        assert!(env_vars(Setting::Auto, |_| None).is_empty());
        assert!(env_vars(Setting::Preset(Preset::Crisp), |_| None).is_empty());
    }

    #[test]
    fn conflits_de_fonts_conf() {
        let jacques = r#"<fontconfig>
 <match target="font"><edit name="hinting" mode="assign"><bool>false</bool></edit></match>
 <match target="font"><edit mode="assign" name='hintstyle'><const>hintslight</const></edit></match>
 <alias><family>sans-serif</family><prefer><family>Lato</family></prefer></alias>
 <match target="font"><edit name="rgba" mode="assign"><const>rgb</const></edit></match>
 <match target="pattern"><edit name="family" mode="assign"><string>Hack</string></edit></match>
 <match target="font"><edit name="hinting" mode="assign"><bool>true</bool></edit></match>
</fontconfig>"#;
        assert_eq!(
            user_overrides(jacques),
            vec!["hinting", "hintstyle", "rgba"]
        );
        assert!(user_overrides("<fontconfig><dir>~/.fonts</dir></fontconfig>").is_empty());
    }

    #[test]
    fn arguments_de_pango_view() {
        let out = Path::new("/c/a.png");
        let a = pango_args(
            &Preset::Crisp.rendering(),
            "Lato",
            14.0,
            "#ffffff",
            "#202020",
            420,
            "Texte",
            out,
        );
        assert!(a.contains(&"--antialias=subpixel".to_string()));
        assert!(a.contains(&"--subpixel-order=rgb".to_string()));
        assert!(a.contains(&"--hinting=slight".to_string()));
        assert!(a.contains(&"--hint-metrics=on".to_string()));
        assert!(a.contains(&"--font=Lato 14px".to_string()));
        assert_eq!(a.last().unwrap(), "--output=/c/a.png");
        let g = pango_args(
            &Preset::HiDpi.rendering(),
            "Lato",
            14.0,
            "#fff",
            "#000",
            420,
            "Texte",
            out,
        );
        assert!(g.contains(&"--antialias=gray".to_string()));
        assert!(g.contains(&"--hint-metrics=off".to_string()));
        assert!(!g.iter().any(|x| x.starts_with("--subpixel-order")));
    }

    fn roots(name: &str) -> Roots {
        let base =
            std::env::temp_dir().join(format!("hyprdesk-rendu-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        Roots {
            config: base.join("config"),
            state: base.join("state"),
        }
    }

    #[test]
    fn fichiers_poses_puis_retires() {
        let ro = roots("aller-retour");
        let fc = ro.fontconfig();
        // un fichier d'un autre au même nom est gardé de côté
        std::fs::create_dir_all(fc.parent().unwrap()).unwrap();
        std::fs::write(&fc, "<fontconfig/>\n").unwrap();
        let kde = ro.kdeglobals();
        let avant = "[General]\nXftHintStyle=hintfull\n";
        std::fs::write(&kde, avant).unwrap();
        let net = Preset::Crisp.rendering();
        let done = apply_files(&ro, Some(&net), Some("kde")).unwrap();
        assert_eq!(done, vec![fc.clone(), kde.clone()]);
        assert_eq!(
            std::fs::read_to_string(bak(&fc)).unwrap(),
            "<fontconfig/>\n"
        );
        assert!(is_ours(&std::fs::read_to_string(&fc).unwrap()));
        assert_eq!(std::fs::read_to_string(bak(&kde)).unwrap(), avant);
        // seconde passe : rien ne change
        assert!(
            apply_files(&ro, Some(&net), Some("kde"))
                .unwrap()
                .is_empty()
        );
        // « Laisser chaque application » : le fichier d'avant revient,
        // kdeglobals est remis
        let done = apply_files(&ro, None, Some("kde")).unwrap();
        assert_eq!(done.len(), 2);
        assert_eq!(std::fs::read_to_string(&fc).unwrap(), "<fontconfig/>\n");
        assert!(!bak(&fc).exists());
        assert_eq!(std::fs::read_to_string(&kde).unwrap(), avant);
        assert!(!bak(&kde).exists());
        // une seconde passe ne touche plus kdeglobals
        std::fs::write(&kde, "[General]\nXftHintStyle=hintmedium\n").unwrap();
        assert!(apply_files(&ro, None, Some("kde")).unwrap().is_empty());
        // sans thème KDE, kdeglobals n'est pas touché
        let ro2 = roots("sans-kde");
        apply_files(&ro2, Some(&net), Some("qt6ct")).unwrap();
        assert!(!ro2.kdeglobals().exists());
        assert!(ro2.fontconfig().exists());
        apply_files(&ro2, None, Some("qt6ct")).unwrap();
        assert!(!ro2.fontconfig().exists());
        let _ = std::fs::remove_dir_all(ro.config.parent().unwrap());
        let _ = std::fs::remove_dir_all(ro2.config.parent().unwrap());
    }

    /// MLG-410 : première installation, installation existante sans valeur,
    /// valeur explicite conservée.
    #[test]
    fn mise_a_jour_sans_changement_de_rendu() {
        let config_of = |ro: &Roots| ro.config.join("hyprdesk").join("hyprdesk.lua");
        let settings_of = |ro: &Roots| crate::config::lua::settings_path(&config_of(ro));
        // première installation : bureau de départ écrit par `hyprdesk init`,
        // le démon n'a jamais tourné → auto, rien d'écrit
        let ro = roots("premiere");
        let mut cfg = crate::config::Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        assert_eq!(settle(&config_of(&ro), &ro, &mut cfg).unwrap(), None);
        assert_eq!(setting(&cfg.general.font_rendering), Setting::Auto);
        assert!(!settings_of(&ro).exists());
        assert_eq!(settle(&config_of(&ro), &ro, &mut cfg).unwrap(), None);
        // installation existante sans valeur → system, une seule fois
        let ro2 = roots("existante");
        std::fs::create_dir_all(&ro2.state).unwrap();
        std::fs::write(ro2.state.join("bar-offered"), "").unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.keys_settings.insert("tour_seen".into());
        cfg.general.tour_seen = true;
        assert_eq!(
            settle(&config_of(&ro2), &ro2, &mut cfg).unwrap(),
            Some(Setting::System)
        );
        assert_eq!(setting(&cfg.general.font_rendering), Setting::System);
        assert_eq!(Setting::System.resolve(&[]), None, "rien de posé");
        let written = std::fs::read_to_string(settings_of(&ro2)).unwrap();
        assert!(written.contains("font_rendering = \"system\""), "{written}");
        assert!(written.contains("tour_seen = true"), "{written}");
        // un choix fait ensuite (auto, dans Réglages) n'est plus ramené
        cfg.general.font_rendering = String::new();
        cfg.keys_settings.remove(KEY);
        assert_eq!(settle(&config_of(&ro2), &ro2, &mut cfg).unwrap(), None);
        assert_eq!(setting(&cfg.general.font_rendering), Setting::Auto);
        // valeur explicite (le « doux » de Jacques) conservée
        let ro3 = roots("explicite");
        std::fs::create_dir_all(&ro3.state).unwrap();
        std::fs::write(ro3.state.join("first-start"), "").unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.keys_settings.insert(KEY.into());
        cfg.general.font_rendering = "doux".into();
        assert_eq!(settle(&config_of(&ro3), &ro3, &mut cfg).unwrap(), None);
        assert_eq!(cfg.general.font_rendering, "doux");
        assert!(!settings_of(&ro3).exists());
        for r in [ro, ro2, ro3] {
            let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
        }
    }
}
