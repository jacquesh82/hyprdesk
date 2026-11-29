//! Occupation d'un dossier, servie par hyprdesk (`hyprdesk dirstats --json`).
//!
//! HyprFiles ne parcourt pas le disque lui-même : le service du cœur de
//! hyprdesk (`src/dirstats.rs`) le fait, borné et sans suivre les liens, et
//! garde un cache daté commun au Coup d'œil, au dialogue de fichiers et à ce
//! gestionnaire. Un cache encore bon revient tout de suite ; sinon la commande
//! calcule, et elle est tuée si l'on passe à autre chose.

use crate::{fs::cancelled, locale::Lang, theme::mix};
use iced::Color;
use serde::Deserialize;
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// Une catégorie de fichiers et ce qu'elle pèse.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Share {
    pub category: String,
    pub size: u64,
    pub files: u64,
}

/// Un sous-dossier direct, tout son contenu compris.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Child {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub files: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Tally {
    pub size: u64,
    pub files: u64,
}

/// L'occupation d'un dossier, telle que `hyprdesk dirstats --json` l'écrit
/// (les champs inconnus sont ignorés).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Occupancy {
    pub computed: i64,
    pub files: u64,
    pub size: u64,
    pub categories: Vec<Share>,
    pub children: Vec<Child>,
    #[serde(default)]
    pub loose: Tally,
    #[serde(default)]
    pub stop: Option<String>,
    #[serde(default)]
    pub too_deep: u64,
    #[serde(default)]
    pub unreadable: u64,
}

/// Les catégories, dans l'ordre de hyprdesk.
pub const CATEGORIES: [&str; 7] = [
    "images",
    "videos",
    "audio",
    "documents",
    "code",
    "archives",
    "other",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// hyprdesk n'est pas installé : dit, jamais un échec muet.
    Missing,
    /// La commande a échoué (dossier illisible…), avec son message.
    Failed(String),
    /// Abandonné : une autre ligne est choisie, ou la fenêtre fermée.
    Cancelled,
}

impl Occupancy {
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// Tout a été compté ; sinon les chiffres sont des minimums.
    pub fn complete(&self) -> bool {
        self.stop.is_none() && self.too_deep == 0 && self.unreadable == 0
    }

    /// Parts de la barre empilée, sur 1000 : une par catégorie non vide, au
    /// moins 1 pour qu'elle se voie.
    pub fn portions(&self) -> Vec<(usize, u16)> {
        if self.size == 0 {
            return Vec::new();
        }
        CATEGORIES
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let s = self.categories.iter().find(|s| s.category == *c)?;
                (s.size > 0).then(|| {
                    let p = (s.size as f64 * 1000. / self.size as f64).round() as u16;
                    (i, p.max(1))
                })
            })
            .collect()
    }

    /// Les `n` plus gros sous-dossiers, les fichiers posés à la racine rangés
    /// parmi eux (nom `None`).
    pub fn largest(&self, n: usize) -> Vec<(Option<&str>, u64)> {
        let mut v: Vec<(Option<&str>, u64)> = self
            .children
            .iter()
            .filter(|c| c.size > 0)
            .map(|c| (Some(c.name.as_str()), c.size))
            .collect();
        if self.loose.size > 0 {
            v.push((None, self.loose.size));
        }
        v.sort_by_key(|e| std::cmp::Reverse(e.1));
        v.truncate(n);
        v
    }
}

/// Le nom d'une catégorie.
pub fn label(lang: Lang, category: &str) -> &'static str {
    let fr = lang.french();
    match (category, fr) {
        ("images", _) => "Images",
        ("videos", false) => "Videos",
        ("videos", true) => "Vidéos",
        ("audio", false) => "Sounds",
        ("audio", true) => "Sons",
        ("documents", _) => "Documents",
        ("code", _) => "Code",
        ("archives", _) => "Archives",
        (_, false) => "Other",
        (_, true) => "Autres",
    }
}

/// Part d'un total, en pour cent lisible : « < 1 % » plutôt que « 0 % ».
pub fn percent(part: u64, total: u64) -> String {
    if total == 0 {
        return "0 %".into();
    }
    let p = part as f64 * 100. / total as f64;
    if p > 0. && p < 1. {
        "< 1 %".into()
    } else {
        format!("{} %", p.round() as u64)
    }
}

/// L'âge du calcul : « calculé il y a 3 h ».
pub fn age(lang: Lang, now: i64, computed: i64) -> String {
    let s = (now - computed).max(0);
    let fr = lang.french();
    let (n, unit_en, unit_fr) = match s {
        0..60 => {
            return if fr {
                "calculé à l'instant".into()
            } else {
                "computed just now".into()
            };
        }
        60..3600 => (s / 60, "min", "min"),
        3600..86_400 => (s / 3600, "h", "h"),
        _ => (s / 86_400, "d", "j"),
    };
    if fr {
        format!("calculé il y a {n} {unit_fr}")
    } else {
        format!("computed {n} {unit_en} ago")
    }
}

/// Le nombre de fichiers, avec son mot.
pub fn files(lang: Lang, n: u64) -> String {
    match (lang.french(), n) {
        (false, 1) => "1 file".into(),
        (false, n) => format!("{n} files"),
        (true, n) if n <= 1 => format!("{n} fichier"),
        (true, n) => format!("{n} fichiers"),
    }
}

/// Couleurs des sept catégories : l'accent, puis cinq teintes réparties
/// autour, « Autres » neutre ; toutes lisibles sur le fond (3:1).
pub fn tints(accent: Color, background: Color, ink: Color) -> [Color; 7] {
    let (h, s, l) = to_hsl(accent);
    let s = s.max(0.45);
    let l = l.clamp(0.42, 0.68);
    let mut out = [accent; 7];
    for (i, slot) in out.iter_mut().enumerate().take(6) {
        let c = if i == 0 {
            accent
        } else {
            from_hsl((h + 60. * i as f32).rem_euclid(360.), s, l)
        };
        *slot = readable(c, background, ink);
    }
    out[6] = readable(mix(background, ink, 0.5), background, ink);
    out
}

fn readable(color: Color, background: Color, ink: Color) -> Color {
    (0..=20)
        .map(|step| mix(color, ink, step as f32 / 20.))
        .find(|c| crate::theme::contrast(*c, background) >= 3.)
        .unwrap_or(ink)
}

fn to_hsl(c: Color) -> (f32, f32, f32) {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let l = (max + min) / 2.;
    let d = max - min;
    if d == 0. {
        return (0., 0., l);
    }
    let s = d / (1. - (2. * l - 1.).abs());
    let h = if max == c.r {
        60. * ((c.g - c.b) / d).rem_euclid(6.)
    } else if max == c.g {
        60. * ((c.b - c.r) / d + 2.)
    } else {
        60. * ((c.r - c.g) / d + 4.)
    };
    (h, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let c = (1. - (2. * l - 1.).abs()) * s;
    let x = c * (1. - ((h / 60.).rem_euclid(2.) - 1.).abs());
    let m = l - c / 2.;
    let (r, g, b) = match (h / 60.) as u32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    Color::from_rgb(r + m, g + m, b + m)
}

/// Où chercher hyprdesk : le PATH, puis les deux places de l'installation.
fn programs() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("hyprdesk")];
    if let Some(home) = std::env::var_os("HOME") {
        v.push(Path::new(&home).join(".local/bin/hyprdesk"));
    }
    v.push(PathBuf::from("/usr/bin/hyprdesk"));
    v
}

/// Demande l'occupation de `dir` à hyprdesk, hors du fil de l'interface.
/// `refresh` recalcule même si le cache est encore bon. La commande est tuée
/// dès que `cancel` est levé ; au-delà de 90 s (hyprdesk s'arrête de lui-même
/// à 60 s), aussi.
pub fn load(dir: &Path, refresh: bool, cancel: &AtomicBool) -> Result<Occupancy, Failure> {
    if cancelled(cancel).is_err() {
        return Err(Failure::Cancelled);
    }
    let mut out = tempfile::tempfile().map_err(|e| Failure::Failed(e.to_string()))?;
    let mut err = tempfile::tempfile().map_err(|e| Failure::Failed(e.to_string()))?;
    let mut child = None;
    for program in programs() {
        let mut command = Command::new(&program);
        command.arg("dirstats").arg(dir).arg("--json");
        if refresh {
            command.arg("--refresh");
        }
        let spawned = command
            .stdin(Stdio::null())
            .stdout(
                out.try_clone()
                    .map_err(|e| Failure::Failed(e.to_string()))?,
            )
            .stderr(
                err.try_clone()
                    .map_err(|e| Failure::Failed(e.to_string()))?,
            )
            .spawn();
        match spawned {
            Ok(c) => {
                child = Some(c);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(Failure::Failed(e.to_string())),
        }
    }
    let Some(mut child) = child else {
        return Err(Failure::Missing);
    };
    let start = Instant::now();
    let status = loop {
        if cancelled(cancel).is_err() || start.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(Failure::Failed(e.to_string())),
        }
    };
    let read = |file: &mut std::fs::File| {
        let mut s = String::new();
        let _ = file.seek(SeekFrom::Start(0));
        let _ = file.read_to_string(&mut s);
        s
    };
    if !status.success() {
        let message = read(&mut err);
        // Une version de hyprdesk sans la sous-commande.
        if message.contains("unknown command") || message.contains("commande inconnue") {
            return Err(Failure::Missing);
        }
        return Err(Failure::Failed(
            message.lines().next().unwrap_or_default().trim().to_owned(),
        ));
    }
    Occupancy::parse(&read(&mut out)).map_err(Failure::Failed)
}

/// Secondes Unix de maintenant.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sortie réelle de `hyprdesk dirstats --json` (MLG-417).
    const SAMPLE: &str = r#"{
  "root": "/d", "computed": 1795913618, "took_ms": 0, "root_mtime": 1795913613,
  "files": 3, "dirs": 3, "size": 305012, "disk": 315392,
  "categories": [
    {"category": "images", "size": 300000, "files": 1},
    {"category": "videos", "size": 0, "files": 0},
    {"category": "audio", "size": 0, "files": 0},
    {"category": "documents", "size": 5000, "files": 1},
    {"category": "code", "size": 12, "files": 1},
    {"category": "archives", "size": 0, "files": 0},
    {"category": "other", "size": 0, "files": 0}
  ],
  "children": [{"name": "Photos", "size": 300000, "files": 1}, {"name": "Code", "size": 12, "files": 1}],
  "other_children": null, "loose": {"size": 5000, "files": 1},
  "stop": null, "too_deep": 0, "other_fs": 0, "unreadable": 0, "links": 0
}"#;

    #[test]
    fn lit_la_sortie_de_hyprdesk() {
        let o = Occupancy::parse(SAMPLE).unwrap();
        assert_eq!((o.files, o.size, o.computed), (3, 305012, 1795913618));
        assert!(o.complete());
        assert_eq!(o.portions(), vec![(0, 984), (3, 16), (4, 1)]);
        assert_eq!(o.largest(2), vec![(Some("Photos"), 300000), (None, 5000)]);
        let partial = SAMPLE.replace(r#""stop": null"#, r#""stop": "time""#);
        assert!(!Occupancy::parse(&partial).unwrap().complete());
        assert!(Occupancy::parse("{}").is_err());
    }

    #[test]
    fn vide_sans_barre() {
        let o = Occupancy::parse(&SAMPLE.replace(r#""size": 305012"#, r#""size": 0"#)).unwrap();
        assert!(o.portions().is_empty());
    }

    #[test]
    fn textes() {
        let (en, fr) = (Lang::new(Some("en")), Lang::new(Some("fr")));
        assert_eq!(age(en, 100, 90), "computed just now");
        assert_eq!(age(fr, 100 + 3 * 3600, 100), "calculé il y a 3 h");
        assert_eq!(age(en, 100 + 300, 100), "computed 5 min ago");
        assert_eq!(age(fr, 100 + 2 * 86_400, 100), "calculé il y a 2 j");
        assert_eq!(age(en, 0, 100), "computed just now");
        assert_eq!(percent(1, 1000), "< 1 %");
        assert_eq!(percent(500, 1000), "50 %");
        assert_eq!(files(en, 1), "1 file");
        assert_eq!(files(fr, 2), "2 fichiers");
        assert_eq!(label(en, "videos"), "Videos");
        assert_eq!(label(fr, "audio"), "Sons");
        // Mêmes mots que `hyprdesk dirstats` en anglais.
        assert_eq!(label(en, "audio"), "Sounds");
        assert_eq!(label(fr, "other"), "Autres");
    }

    #[test]
    fn teintes_lisibles_et_distinctes() {
        for (accent, background, ink) in [
            (
                Color::from_rgb8(0x7a, 0xa2, 0xf7),
                Color::from_rgb8(0x1a, 0x1b, 0x26),
                Color::from_rgb8(0xc0, 0xca, 0xf5),
            ),
            (
                Color::from_rgb8(0x2e, 0x6b, 0xd8),
                Color::from_rgb8(0xfa, 0xfa, 0xfa),
                Color::from_rgb8(0x20, 0x20, 0x20),
            ),
            (
                Color::from_rgb8(0x88, 0x88, 0x88),
                Color::from_rgb8(0x10, 0x10, 0x10),
                Color::from_rgb8(0xee, 0xee, 0xee),
            ),
        ] {
            let t = tints(accent, background, ink);
            for (i, c) in t.iter().enumerate() {
                assert!(crate::theme::contrast(*c, background) >= 2.95, "{i}");
                for d in &t[i + 1..] {
                    assert_ne!(c, d);
                }
            }
        }
    }

    #[test]
    fn abandonne_avant_de_lancer() {
        let cancel = AtomicBool::new(true);
        // Abandon demandé d'avance : rien n'est attendu.
        let r = load(Path::new("/"), false, &cancel);
        assert_eq!(r, Err(Failure::Cancelled));
    }
}
