//! Pack d'icônes SmartUI des fichiers et des emplacements (MLG-519).
//!
//! Le thème `hyprdesk-smartui` (`crate::smartui`) range déjà les icônes
//! d'applications redessinées dans `scalable/apps`. Le pack y ajoute, au
//! format FreeDesktop.org Icon Theme, les types de fichiers
//! (`scalable/mimetypes`) et les emplacements (`scalable/places`), dessinés
//! par le fournisseur IA de la fonction « smartui » dans le style SmartUI :
//! une même feuille pour tous les types, un même dossier pour tous les
//! emplacements, seul l'emblème change. Ce que le pack ne dessine pas vient
//! du thème hérité (le thème choisi, sinon celui du système).
//!
//! `hyprdesk smartui pack [--force] [--only <nom>,…] [--list]` dessine les icônes
//! manquantes (toutes avec `--force`, ou celles nommées), une ligne de
//! progression par icône ; le bouton de Thème → Thèmes lance cette commande.
//!
//! Un pack par défaut est livré dans le binaire (`assets/icons/smartui-pack`,
//! régénéré par `scripts/pack-defaut.sh`) : au démarrage, les icônes qui
//! manquent au thème de l'utilisateur y sont posées, à sa couleur
//! ([`refresh`]). Le pack a son option (`icon_pack`) et sa couleur
//! (`icon_pack_accent`, sinon l'accent du thème), à part des icônes
//! d'applications de SmartUI design.
//!
//! La demande faite au modèle est écrite dans [`request_many`] (forme d'un
//! contexte : [`shape`]) ; le style vient de SmartUI design
//! (`launcher.smartui_style`, sinon [`crate::smartui::DEFAULT_STYLE`]).

use std::path::{Path, PathBuf};

#[rustfmt::skip]
#[path = "smartui_pack_default.rs"]
mod default;

/// Contexte freedesktop d'une icône du pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    MimeTypes,
    Places,
}

impl Context {
    pub fn dir(self) -> &'static str {
        match self {
            Context::MimeTypes => "mimetypes",
            Context::Places => "places",
        }
    }

    /// Icône de référence du contexte : dessinée d'abord, sa forme et sa
    /// lumière sont reprises par toutes les autres.
    pub fn base(self) -> &'static str {
        match self {
            Context::MimeTypes => "text-x-generic",
            Context::Places => "folder",
        }
    }
}

/// Une icône du pack : son nom freedesktop exact et ce qu'elle montre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub context: Context,
    pub name: String,
    pub what: String,
}

/// Emplacements (Icon Naming Specification, contexte Places, et la
/// corbeille pleine).
const PLACES: &[(&str, &str)] = &[
    ("folder", "a plain folder, with no emblem"),
    ("user-home", "the user's home folder: a house emblem"),
    ("user-desktop", "the Desktop folder: a screen emblem"),
    (
        "folder-documents",
        "the Documents folder: a document emblem",
    ),
    (
        "folder-download",
        "the Downloads folder: a downward arrow emblem",
    ),
    ("folder-music", "the Music folder: a musical note emblem"),
    (
        "folder-pictures",
        "the Pictures folder: a landscape picture emblem",
    ),
    ("folder-videos", "the Videos folder: a film / play emblem"),
    (
        "folder-templates",
        "the Templates folder: a dashed page emblem",
    ),
    ("folder-publicshare", "the Public folder: a share emblem"),
    (
        "folder-remote",
        "a network folder: a globe or network emblem",
    ),
    (
        "user-bookmarks",
        "bookmarked places: a bookmark ribbon emblem",
    ),
    (
        "user-trash",
        "the empty trash: draw a waste bin instead of a folder, same colours and lighting",
    ),
    (
        "user-trash-full",
        "the full trash: the same waste bin as the empty trash, with papers sticking out",
    ),
];

/// Types génériques (Icon Naming Specification, contexte MimeTypes) et
/// familles que donne la base MIME (`generic-icon`).
const GENERIC: &[(&str, &str)] = &[
    ("text-x-generic", "a plain text document: a few text lines"),
    ("text-x-script", "a script: a terminal prompt emblem"),
    ("text-html", "a web page: a globe emblem"),
    (
        "text-x-generic-template",
        "a document template: dashed text lines",
    ),
    (
        "application-x-generic",
        "a generic data file: a small cube emblem",
    ),
    (
        "application-x-executable",
        "an executable program: a gear emblem",
    ),
    ("package-x-generic", "an archive: a parcel / box emblem"),
    ("image-x-generic", "an image: a landscape picture emblem"),
    ("audio-x-generic", "an audio file: a musical note emblem"),
    ("video-x-generic", "a video: a play button emblem"),
    (
        "font-x-generic",
        "a font: a stylised letter A drawn with paths",
    ),
    (
        "x-office-document",
        "a word processing document: a paragraph emblem",
    ),
    ("x-office-spreadsheet", "a spreadsheet: a table grid emblem"),
    (
        "x-office-presentation",
        "a presentation: a slide with a chart emblem",
    ),
    ("x-office-drawing", "a drawing: a pen and shapes emblem"),
    (
        "x-office-calendar",
        "a calendar file: a calendar page emblem",
    ),
    ("x-office-address-book", "contacts: an address card emblem"),
];

/// Types précis courants, par fichier exemple : le nom d'icône vient de la
/// base MIME du système, celui que cherchent le bureau et HyprFiles.
const SAMPLES: &[(&str, &str)] = &[
    (
        "a.py",
        "Python source code: the Python snakes emblem, simplified",
    ),
    (
        "a.rs",
        "Rust source code: a gear-shaped R emblem, simplified",
    ),
    ("a.c", "C source code: a bold C emblem drawn with paths"),
    ("a.h", "C header: a bold H emblem drawn with paths"),
    (
        "a.cpp",
        "C++ source code: a C with two plus signs, drawn with paths",
    ),
    (
        "a.js",
        "JavaScript source code: a yellow JS badge drawn with paths",
    ),
    (
        "a.ts",
        "TypeScript source code: a blue TS badge drawn with paths",
    ),
    ("a.java", "Java source code: a coffee cup emblem"),
    (
        "a.go",
        "Go source code: a cyan gopher-like emblem, simplified",
    ),
    ("a.sh", "a shell script: a terminal prompt emblem"),
    ("a.json", "JSON data: curly braces emblem"),
    ("a.xml", "an XML document: angle brackets emblem"),
    (
        "a.yaml",
        "a YAML configuration file: an indented list emblem",
    ),
    ("a.toml", "a TOML configuration file: a sliders emblem"),
    ("a.ini", "a configuration file: a sliders emblem"),
    ("a.md", "a Markdown document: an M with a down arrow emblem"),
    ("a.css", "a CSS stylesheet: a paint brush emblem"),
    ("a.html", "a web page: a globe emblem"),
    ("a.csv", "a CSV table: a table grid emblem"),
    ("a.sql", "an SQL script: a database cylinder emblem"),
    ("a.txt", "a plain text document: a few text lines"),
    ("a.log", "a log file: lines with a magnifier emblem"),
    ("a.png", "a PNG image: a landscape picture emblem"),
    ("a.jpg", "a JPEG photo: a camera emblem"),
    ("a.gif", "a GIF animation: a picture with a play mark"),
    ("a.webp", "a WebP image: a landscape picture emblem"),
    ("a.svg", "an SVG vector drawing: a bezier curve emblem"),
    ("a.mp3", "an MP3 song: a musical note emblem"),
    ("a.flac", "a FLAC lossless audio file: a waveform emblem"),
    ("a.ogg", "an Ogg audio file: a waveform emblem"),
    ("a.mp4", "an MP4 video: a play button emblem"),
    ("a.mkv", "a Matroska video: a film strip emblem"),
    ("a.webm", "a WebM video: a play button emblem"),
    ("a.zip", "a ZIP archive: a zipper emblem"),
    ("a.tar.gz", "a compressed tar archive: a parcel emblem"),
    ("a.7z", "a 7-Zip archive: a parcel emblem"),
    ("a.iso", "a disk image: an optical disc emblem"),
    ("a.pdf", "a PDF document: a red document emblem"),
    ("a.odt", "an OpenDocument text: a blue paragraph emblem"),
    ("a.ods", "an OpenDocument spreadsheet: a green table emblem"),
    (
        "a.odp",
        "an OpenDocument presentation: an orange slide emblem",
    ),
    ("a.docx", "a Word document: a blue paragraph emblem"),
    ("a.xlsx", "an Excel spreadsheet: a green table emblem"),
    (
        "a.pptx",
        "a PowerPoint presentation: an orange slide emblem",
    ),
    ("a.epub", "an e-book: an open book emblem"),
    (
        "a.ttf",
        "a TrueType font: a stylised letter A drawn with paths",
    ),
    ("a.desktop", "an application launcher: a rocket emblem"),
    (
        "a.deb",
        "a software package: a box with a down arrow emblem",
    ),
];

/// Les icônes du pack, références de contexte en tête : les emplacements,
/// les types génériques, puis les types précis connus de la base MIME du
/// système (sans doublon).
pub fn items() -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let mut push = |context: Context, name: &str, what: &str| {
        if hyprdesk_theme_client::desktop::pack_name(name).is_some()
            && !out.iter().any(|i| i.name == name)
        {
            out.push(Item {
                context,
                name: name.to_string(),
                what: what.to_string(),
            });
        }
    };
    for (name, what) in PLACES {
        push(Context::Places, name, what);
    }
    for (name, what) in GENERIC {
        push(Context::MimeTypes, name, what);
    }
    for (sample, what) in SAMPLES {
        // Le premier nom de la règle commune : celui du type exact.
        if let Some(name) = hyprdesk_files::icons::names(Path::new(sample), false)
            .into_iter()
            .next()
        {
            push(Context::MimeTypes, &name, what);
        }
    }
    for item in parse_extras(default::EXTRAS).into_iter().chain(extras()) {
        push(item.context, &item.name, &item.what);
    }
    out
}

/// Nom d'une icône du pack (livrée ou dessinée) : elle relève de Thème →
/// Thèmes, jamais de SmartUI design (les icônes d'applications).
pub fn is_pack_icon(name: &str) -> bool {
    default::ICONS.iter().any(|(_, n, _)| *n == name)
        || hyprdesk_theme_client::desktop::pack_name(name).is_some_and(|n| {
            hyprdesk_theme_client::desktop::SMARTUI_PACK
                .iter()
                .any(|c| {
                    crate::smartui::pack_dir(c)
                        .join(format!("{n}.svg"))
                        .is_file()
                })
        })
}

/// Couleur du pack : la sienne si l'utilisateur en a choisi une, sinon
/// l'accent du thème (`#rrggbb`).
pub fn pack_accent(g: &crate::config::General) -> String {
    let c = g.icon_pack_accent.unwrap_or(g.theme.accent);
    crate::settings::hex(crate::config::Rgba(c.0, c.1, c.2, 0xff))
}

/// Types ajoutés au pack (« Compléter avec mes fichiers », « Ajouter un
/// type »), rangés avec le thème : une ligne `nom<TAB>description`.
fn extras_file() -> PathBuf {
    crate::smartui::theme_dir().join("pack-extra.tsv")
}

/// Types ajoutés au pack.
pub fn extras() -> Vec<Item> {
    std::fs::read_to_string(extras_file())
        .map(|s| parse_extras(&s))
        .unwrap_or_default()
}

fn parse_extras(src: &str) -> Vec<Item> {
    src.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(name, _)| hyprdesk_theme_client::desktop::pack_name(name).is_some())
        .map(|(name, what)| Item {
            context: Context::MimeTypes,
            name: name.to_string(),
            what: what.trim().to_string(),
        })
        .collect()
}

/// Ajoute des types au pack (ceux qu'il a déjà sont écartés) ; rend ceux
/// qui sont vraiment nouveaux.
pub fn add_extras(new: Vec<Item>) -> Result<Vec<Item>, String> {
    let known: Vec<String> = items().into_iter().map(|i| i.name).collect();
    let mut added: Vec<Item> = Vec::new();
    for item in new {
        if !known.contains(&item.name) && !added.iter().any(|a| a.name == item.name) {
            added.push(item);
        }
    }
    if added.is_empty() {
        return Ok(added);
    }
    let file = extras_file();
    let mut all = std::fs::read_to_string(&file).unwrap_or_default();
    if !all.is_empty() && !all.ends_with('\n') {
        all.push('\n');
    }
    for item in &added {
        all.push_str(&format!(
            "{}\t{}\n",
            item.name,
            item.what.replace(['\t', '\n'], " ")
        ));
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, all).map_err(|e| e.to_string())?;
    Ok(added)
}

/// Libellé anglais d'un type MIME (`<comment>` de shared-mime-info).
fn mime_comment(mime: &str) -> Option<String> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(h) = std::env::var_os("XDG_DATA_HOME") {
        dirs.push(PathBuf::from(h));
    } else if let Some(h) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(h).join(".local/share"));
    }
    let sys =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(sys.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    dirs.iter().find_map(|d| {
        let xml = std::fs::read_to_string(d.join("mime").join(format!("{mime}.xml"))).ok()?;
        let start = xml.find("<comment>")? + "<comment>".len();
        let end = xml[start..].find("</comment>")? + start;
        Some(xml[start..end].trim().to_string()).filter(|c| !c.is_empty())
    })
}

/// Le type d'un fichier, prêt pour le pack : le nom d'icône du type exact
/// et ce qu'elle montre. `None` sans type connu ou pour un type générique.
pub fn item_for(file: &Path) -> Option<Item> {
    let mime = hyprdesk_files::icons::mime_type(file)?;
    let name = hyprdesk_files::icons::names(file, false)
        .into_iter()
        .next()?;
    hyprdesk_theme_client::desktop::pack_name(&name)?;
    // Types de passage, pas de contenu : la règle commune suffit.
    if ["application-x-trash", "application-x-partial-download"].contains(&name.as_str()) {
        return None;
    }
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(", .{e} files"))
        .unwrap_or_default();
    let label = mime_comment(mime).unwrap_or_else(|| mime.to_string());
    Some(Item {
        context: Context::MimeTypes,
        name,
        what: format!(
            "{label} ({mime}{ext}): one simple emblem that people recognise for this type"
        ),
    })
}

/// Type à ajouter d'après une saisie : extension (`iso`, `.iso`, `*.iso`)
/// ou nom de fichier (`archive.tar.zst`).
pub fn item_for_input(input: &str) -> Option<Item> {
    let input = input.trim().trim_start_matches('*');
    if input.is_empty() || input.contains('/') {
        return None;
    }
    let name = if input.starts_with('.') {
        format!("a{input}")
    } else if input.contains('.') {
        input.to_string()
    } else {
        format!("a.{input}")
    };
    item_for(Path::new(&name))
}

/// Fichiers lus au plus par une recherche des types.
const DISCOVER_MAX: usize = 60_000;
/// Types ajoutés au plus par une recherche (les plus fréquents).
pub const DISCOVER_TYPES: usize = 60;

/// Types des fichiers de l'utilisateur que le pack n'a pas encore, du plus
/// fréquent au plus rare : le dossier personnel sur quatre niveaux, sans
/// dossiers cachés ni dossiers de construction.
pub fn discover(home: &Path) -> Vec<Item> {
    let known: Vec<String> = items().into_iter().map(|i| i.name).collect();
    let skip = [
        "node_modules",
        "target",
        "__pycache__",
        "venv",
        "build",
        "dist",
    ];
    let mut count: std::collections::HashMap<String, (usize, Item)> = Default::default();
    let mut stack = vec![(home.to_path_buf(), 0usize)];
    let mut seen = 0;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.filter_map(Result::ok) {
            seen += 1;
            if seen > DISCOVER_MAX {
                stack.clear();
                break;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < 4 && !skip.contains(&name) {
                    stack.push((entry.path(), depth + 1));
                }
            } else if kind.is_file()
                && let Some(item) = item_for(&entry.path())
                && !known.contains(&item.name)
            {
                count.entry(item.name.clone()).or_insert((0, item)).0 += 1;
            }
        }
    }
    let mut found: Vec<(usize, Item)> = count.into_values().collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found
        .into_iter()
        .take(DISCOVER_TYPES)
        .map(|(_, i)| i)
        .collect()
}

/// Accent avec lequel le pack est colorisé (`#rrggbb`), rangé avec le thème.
fn accent_file() -> PathBuf {
    crate::smartui::theme_dir().join("pack-accent")
}

/// `#rrggbb` ou `#rgb` en (teinte en degrés, saturation, luminosité).
fn hsl(hex: &str) -> Option<(f32, f32, f32)> {
    let h = hex.strip_prefix('#')?;
    let (r, g, b) = match h.len() {
        6 => (
            u8::from_str_radix(&h[0..2], 16).ok()?,
            u8::from_str_radix(&h[2..4], 16).ok()?,
            u8::from_str_radix(&h[4..6], 16).ok()?,
        ),
        3 => {
            let d = |i: usize| u8::from_str_radix(&h[i..=i], 16).ok().map(|v| v * 17);
            (d(0)?, d(1)?, d(2)?)
        }
        _ => return None,
    };
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return Some((0.0, 0.0, l));
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    Some((h, s.clamp(0.0, 1.0), l))
}

fn to_hex(h: f32, s: f32, l: f32) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let v = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", v(r), v(g), v(b))
}

/// Écart de teinte au-delà duquel une couleur n'est pas de la famille de
/// l'accent (la teinte propre d'un type, le rouge du PDF, reste).
const ACCENT_HUE: f32 = 15.0;

/// Clarté remise à l'échelle : celle de l'ancien accent devient celle du
/// nouveau, le noir et le blanc restent (un papier pâle reste pâle).
fn stretch(l: f32, from: f32, to: f32) -> f32 {
    let from = from.clamp(0.01, 0.99);
    if l <= from {
        l * to / from
    } else {
        to + (l - from) * (1.0 - to) / (1.0 - from)
    }
}

/// Recolorise un SVG du pack d'un accent à l'autre : les couleurs de la
/// famille de l'ancien accent (teinte proche, assez saturées) tournent vers
/// le nouveau, leur clarté remise à l'échelle ; les autres restent.
pub fn recolor(svg: &str, from: &str, to: &str) -> String {
    let (Some(f), Some(t)) = (hsl(from), hsl(to)) else {
        return svg.to_string();
    };
    if f.1 < 0.15 {
        // Ancien accent gris : aucune famille à reconnaître.
        return svg.to_string();
    }
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find('#') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let len = tail[1..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .count();
        let token = &tail[..1 + len];
        let replaced = (len == 6 || len == 3)
            .then(|| hsl(token))
            .flatten()
            .filter(|(h, s, _)| {
                let d = (h - f.0).rem_euclid(360.0);
                *s >= 0.2 && d.min(360.0 - d) <= ACCENT_HUE
            })
            .map(|(h, s, l)| {
                let s = if f.1 > 0.0 { s * t.1 / f.1 } else { s };
                to_hex(h + t.0 - f.0, s.clamp(0.0, 1.0), stretch(l, f.2, t.2))
            });
        match replaced {
            Some(hex) => out.push_str(&hex),
            None => out.push_str(token),
        }
        rest = &tail[token.len()..];
    }
    out.push_str(rest);
    out
}

/// Accent d'une icône dessinée : la couleur la plus saturée (assez
/// colorée), à égalité la plus proche d'une clarté moyenne.
fn infer_accent(svg: &str) -> Option<String> {
    let mut best: Option<(f32, f32, String)> = None;
    let mut rest = svg;
    while let Some(i) = rest.find('#') {
        let tail = &rest[i + 1..];
        let len = tail.chars().take_while(char::is_ascii_hexdigit).count();
        if len == 6 {
            let token = format!("#{}", &tail[..6]).to_ascii_lowercase();
            if let Some((_, sat, l)) = hsl(&token)
                && sat >= 0.3
            {
                let gap = (l - 0.6).abs();
                if best.as_ref().is_none_or(|(bs, bg, _)| {
                    sat > *bs + 0.01 || ((sat - bs).abs() <= 0.01 && gap < *bg)
                }) {
                    best = Some((sat, gap, token));
                }
            }
        }
        rest = &tail[len..];
    }
    best.map(|(_, _, hex)| hex)
}

/// Aligne le pack sur l'accent du thème : les icônes dessinées sous un autre
/// accent sont recolorisées sur place (sans le fournisseur IA). Rend `true`
/// si des icônes ont changé. Un pack sans accent noté est pris pour dessiné
/// avec celui-ci.
pub fn sync_accent(accent: &str) -> Result<bool, String> {
    let accent = accent.get(..7).unwrap_or(accent).to_ascii_lowercase();
    let file = accent_file();
    let old = std::fs::read_to_string(&file)
        .ok()
        .map(|s| s.trim().to_ascii_lowercase());
    let save = || -> Result<(), String> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&file, format!("{accent}\n")).map_err(|e| e.to_string())
    };
    // Sans accent noté (pack dessiné avant cette règle) : celui du dossier
    // dessiné, la couleur la plus saturée de `folder`.
    let old = old.or_else(|| {
        let folder =
            std::fs::read_to_string(crate::smartui::pack_dir("places").join("folder.svg")).ok()?;
        infer_accent(&folder)
    });
    let same = |o: &String| {
        *o == accent
            || matches!((hsl(o), hsl(&accent)), (Some(a), Some(b)) if {
                let d = (a.0 - b.0).rem_euclid(360.0);
                d.min(360.0 - d) < 3.0 && (a.1 - b.1).abs() < 0.05 && (a.2 - b.2).abs() < 0.05
            })
    };
    let Some(old) = old.filter(|o| !same(o)) else {
        if crate::smartui::theme_dir().is_dir() {
            save()?;
        }
        return Ok(false);
    };
    let mut changed = false;
    for context in [Context::MimeTypes, Context::Places] {
        let Ok(read) = std::fs::read_dir(crate::smartui::pack_dir(context.dir())) else {
            continue;
        };
        for entry in read.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().is_none_or(|x| x != "svg") {
                continue;
            }
            let Ok(svg) = std::fs::read_to_string(&path) else {
                continue;
            };
            let new = recolor(&svg, &old, &accent);
            if new != svg {
                let tmp = path.with_extension(format!("svg.{}", std::process::id()));
                std::fs::write(&tmp, new).map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
                changed = true;
            }
        }
    }
    save()?;
    Ok(changed)
}

/// Accent noté du pack, sinon celui du dossier dessiné.
fn current_accent() -> Option<String> {
    std::fs::read_to_string(accent_file())
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| hsl(s).is_some())
        .or_else(|| {
            let folder =
                std::fs::read_to_string(crate::smartui::pack_dir("places").join("folder.svg"))
                    .ok()?;
            infer_accent(&folder)
        })
}

/// Pose les icônes du pack livré qui manquent au thème de l'utilisateur, à
/// la couleur de son pack (l'accent noté). Rend `true` si des icônes ont
/// été posées.
pub fn seed_defaults() -> Result<bool, String> {
    let missing: Vec<&(&str, &str, &str)> = default::ICONS
        .iter()
        .filter(|(c, n, _)| {
            !crate::smartui::pack_dir(c)
                .join(format!("{n}.svg"))
                .exists()
        })
        .collect();
    if missing.is_empty() {
        return Ok(false);
    }
    let current = current_accent().unwrap_or_else(|| default::ACCENT.to_string());
    if !accent_file().is_file() {
        let file = accent_file();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&file, format!("{current}\n")).map_err(|e| e.to_string())?;
    }
    for (context, name, svg) in missing {
        let dir = crate::smartui::pack_dir(context);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let svg = recolor(svg, default::ACCENT, &current);
        let tmp = dir.join(format!(".{name}.{}", std::process::id()));
        std::fs::write(&tmp, svg).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(format!("{name}.svg"))).map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// Tuiles d'applications dessinées sous un nom du pack (raccourci « Dossier
/// personnel » du bureau, fichier posé sur le bureau) : écartées du thème,
/// gardées dans le cache de SmartUI (`retirees/`). Le pack les remplace :
/// plus de mélange entre les deux. Rend `true` si des tuiles ont bougé.
fn separate_app_tiles() -> bool {
    let apps = crate::smartui::theme_dir().join("scalable/apps");
    let Ok(read) = std::fs::read_dir(&apps) else {
        return false;
    };
    let aside = crate::smartui::dir().join("retirees");
    let mut moved = false;
    for entry in read.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path
            .file_stem()
            .and_then(|n| n.to_str())
            .filter(|_| path.extension().is_some_and(|x| x == "svg"))
        else {
            continue;
        };
        let in_pack = hyprdesk_theme_client::desktop::SMARTUI_PACK
            .iter()
            .any(|c| {
                crate::smartui::pack_dir(c)
                    .join(format!("{name}.svg"))
                    .is_file()
            });
        if in_pack
            && std::fs::create_dir_all(&aside).is_ok()
            && std::fs::rename(&path, aside.join(entry.file_name())).is_ok()
        {
            moved = true;
        }
    }
    moved
}

/// Au démarrage et quand la couleur du pack change : le pack livré complète
/// celui de l'utilisateur, les tuiles d'applications sous un nom du pack
/// sont écartées, puis tout est aligné sur `accent`. Rend `true` si des
/// icônes ont changé.
pub fn refresh(accent: &str) -> Result<bool, String> {
    let seeded = seed_defaults()?;
    let separated = separate_app_tiles();
    let recolored = sync_accent(accent)?;
    Ok(seeded || separated || recolored)
}

/// Fichier d'une icône du pack.
pub fn path(item: &Item) -> PathBuf {
    crate::smartui::pack_dir(item.context.dir()).join(format!("{}.svg", item.name))
}

/// Icônes dessinées et total du pack, et les `preview` premières dessinées
/// (aperçu).
pub fn status(preview: usize) -> (usize, usize, Vec<PathBuf>) {
    let items = items();
    let drawn: Vec<PathBuf> = items.iter().map(path).filter(|p| p.is_file()).collect();
    let done = drawn.len();
    (done, items.len(), drawn.into_iter().take(preview).collect())
}

/// Forme commune d'un contexte : la silhouette freedesktop (dossier,
/// feuille), rendue comme les icônes d'applications SmartUI.
fn shape(context: Context) -> &'static str {
    match context {
        Context::MimeTypes => {
            "- A portrait sheet of white paper seen from the front, centred, about 80% of the \
             canvas height and 62% of its width, softly rounded corners, the top-right corner \
             folded down, a very subtle light grey gradient. Every file type icon of the theme \
             uses this exact same sheet.\n\
             - On its lower two thirds, centred, a rounded square badge about 58% of the sheet \
             width, corner radius about 22% of its side, drawn exactly like one of the theme's \
             application icons: its smooth, saturated gradient background (top lighter, bottom \
             more saturated) in the customary hue of the file type (for example Python blue and \
             yellow, Rust orange, PDF red, audio orange, video purple, image teal, archive \
             brown, spreadsheet green, presentation orange, web blue), or the accent colour for a \
             generic type; and one white glyph on it, drawn like the glyphs of the application \
             icons, readable at 32 px. Only the badge colours and its glyph change from one \
             file type to another."
        }
        Context::Places => {
            "- A folder seen from the front, centred, about 86% of the canvas width and 70% of \
             its height, a tab on its top-left, softly rounded corners. Every place icon of the \
             theme uses this exact same folder.\n\
             - The folder is filled like the background of the theme's application icons: a \
             smooth, saturated gradient of the accent colour (top lighter, bottom more \
             saturated), never pastel; the back panel and tab a little darker than the front.\n\
             - The emblem of the place, if any, sits centred on the front of the folder, drawn \
             like the glyphs of the application icons: white, bold, flat or semi-flat, softly \
             rounded terminals, readable at 32 px."
        }
    }
}

/// Icônes d'applications déjà redessinées par SmartUI, jointes à la demande
/// comme exemples de rendu : trois, prises à intervalles réguliers dans
/// l'ordre des noms (le même choix d'un lot à l'autre), sans les fenêtres
/// d'essai et les applications web.
pub fn app_references() -> Vec<String> {
    let dir = crate::smartui::theme_dir().join("scalable/apps");
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let skip = [
        "test", "essai", "tmp", "bench", "cmp", "demo", "check", "__", "dialog",
    ];
    let mut files: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "svg"))
        .filter(|p| {
            let name = p.file_stem().and_then(|n| n.to_str()).unwrap_or("");
            !skip.iter().any(|s| name.contains(s))
        })
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| (400..=8 * 1024).contains(&m.len())))
        .collect();
    files.sort();
    let n = files.len();
    let picks: Vec<usize> = match n {
        0 => Vec::new(),
        1..=3 => (0..n).collect(),
        _ => vec![n / 6, n / 2, n * 5 / 6],
    };
    picks
        .into_iter()
        .filter_map(|i| std::fs::read_to_string(&files[i]).ok())
        .collect()
}

/// Icônes demandées en une fois : un seul appel au fournisseur (et un seul
/// lancement de LYRA) pour plusieurs icônes, la référence envoyée une fois.
pub const BATCH: usize = 4;
/// Demandes menées en même temps.
pub const WORKERS: usize = 4;

/// Demande au modèle pour une icône du pack. `reference` : le SVG de
/// l'icône de référence du contexte, déjà dessinée, dont on reprend la forme.
pub fn request(
    style: &str,
    accent: &str,
    item: &Item,
    reference: Option<&str>,
) -> crate::ai_services::Request {
    request_many(style, accent, std::slice::from_ref(item), reference, &[])
}

/// Demande au modèle pour plusieurs icônes d'un même contexte : une réponse,
/// un SVG par icône, chacun précédé de la ligne `ICON <nom>`.
pub fn request_many(
    style: &str,
    accent: &str,
    items: &[Item],
    reference: Option<&str>,
    apps: &[String],
) -> crate::ai_services::Request {
    let style = if style.trim().is_empty() {
        crate::smartui::DEFAULT_STYLE
    } else {
        style.trim()
    };
    let context = items.first().map_or(Context::MimeTypes, |i| i.context);
    let reference = reference
        .filter(|svg| svg.len() <= 64 * 1024)
        .map(|svg| {
            format!(
                "\n\nReference: the theme's \"{}\" icon, already drawn. Reuse exactly its \
                 shape, proportions, colours, gradients and lighting; change only the \
                 emblem.\n```svg\n{}\n```",
                context.base(),
                svg.trim()
            )
        })
        .unwrap_or_default();
    let apps = if apps.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nApplication icons of the theme, as rendering examples: match their \
             gradients, saturation, depth and the drawing of their glyphs; do not copy their \
             symbols.\n{}",
            apps.iter()
                .map(|svg| format!("```svg\n{}\n```", svg.trim()))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };
    let (task, answer, system) = match items {
        [item] => (
            format!(
                "Draw the freedesktop icon \"{}\": {}.",
                item.name, item.what
            ),
            "Answer with the SVG document only: no explanation, no Markdown fence.".to_string(),
            "You answer with one standalone SVG document and nothing else.",
        ),
        _ => (
            format!(
                "Draw these {} freedesktop icons of the same theme, all on the same shape:\n{}",
                items.len(),
                items
                    .iter()
                    .map(|i| format!("- \"{}\": {}", i.name, i.what))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            format!(
                "Answer with the {} SVG documents only, in this order, each one preceded by \
                 its own line \"ICON <name>\" (for example \"ICON {}\"): no explanation, no \
                 Markdown fence.",
                items.len(),
                items[0].name
            ),
            "You answer with standalone SVG documents and nothing else.",
        ),
    };
    crate::ai_services::Request {
        system: format!(
            "You are an icon designer for a Linux desktop. You draw the file type and place \
             icons of a freedesktop icon theme, so that they share one consistent visual \
             style with its application icons. {system}"
        ),
        prompt: format!(
            "{task}\n\n\
             Visual language: exactly that of the theme's application icons, whose style \
             follows. These icons belong to the same family: same gradients, saturation, \
             depth and glyph drawing. Only the application icons' shape rules (square canvas \
             filled edge to edge, system mask) do not apply: the shape is given below.\n\
             {style}\n\n\
             Shape:\n{shape}\n\
             - Accent colour of the theme: {accent}.\n\
             - Transparent background around the shape.\n\n\
             Requirements:\n\
             - Root element <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\" \
             width=\"256\" height=\"256\">.\n\
             - Vector shapes and gradients only: no <text> (draw letters as paths, or prefer \
             a symbol), no <image>, no external reference, no script, no CSS @import.\n\
             - {answer}{reference}{apps}",
            shape = shape(context),
        ),
        attachment: None,
    }
}

/// Nom d'une ligne `ICON <nom>` (tolère gras, titre ou code Markdown).
fn marker(line: &str) -> Option<&str> {
    let deco = |c: char| matches!(c, '#' | '*' | '`' | '_' | ':' | '"' | ' ');
    let line = line.trim().trim_matches(deco);
    let rest = line
        .strip_prefix("ICON ")
        .or_else(|| line.strip_prefix("icon "))?;
    Some(rest.trim().trim_matches(deco)).filter(|n| !n.is_empty())
}

/// Découpe la réponse à une demande groupée : le SVG de chaque nom, ou
/// l'erreur qui l'en prive. Sans aucune ligne `ICON`, les SVG sont pris
/// dans l'ordre s'il y en a autant que de noms.
pub fn split_reply(reply: &str, names: &[&str]) -> Vec<Result<String, String>> {
    // (début de la ligne, fin de la ligne, nom) de chaque marque.
    let mut marks = Vec::new();
    let mut at = 0;
    for line in reply.split_inclusive('\n') {
        if let Some(name) = marker(line) {
            marks.push((at, at + line.len(), name));
        }
        at += line.len();
    }
    if marks.is_empty() {
        let lower = reply.to_ascii_lowercase();
        let mut parts = Vec::new();
        let mut from = 0;
        while let Some(s) = lower[from..].find("<svg").map(|s| s + from) {
            let Some(e) = lower[s..].find("</svg>").map(|e| s + e + "</svg>".len()) else {
                break;
            };
            parts.push(&reply[s..e]);
            from = e;
        }
        if parts.len() == names.len() {
            return parts.into_iter().map(crate::smartui::extract_svg).collect();
        }
    }
    names
        .iter()
        .map(|name| {
            let i = marks
                .iter()
                .position(|(_, _, n)| n == name)
                .ok_or_else(|| crate::i18n::tr("absente de la réponse").to_string())?;
            let end = marks.get(i + 1).map_or(reply.len(), |m| m.0);
            crate::smartui::extract_svg(&reply[marks[i].1..end])
        })
        .collect()
}

/// Écrit une icône du pack dans le thème (atomique).
fn write(item: &Item, svg: &str) -> Result<PathBuf, String> {
    let file = path(item);
    let dir = file
        .parent()
        .ok_or_else(|| "pack".to_string())?
        .to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(
        ".{}.{}.{:?}",
        item.name,
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&tmp, svg).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Dessine un lot d'icônes d'un même contexte (bloquant : un appel au
/// fournisseur IA). `Err` : la demande elle-même a échoué ; sinon le sort de
/// chaque icône.
fn draw(
    cfg: &crate::config::Config,
    items: &[Item],
) -> Result<Vec<Result<PathBuf, String>>, String> {
    let Some(first) = items.first() else {
        return Ok(Vec::new());
    };
    let accent = pack_accent(&cfg.general);
    let base = first.context.base();
    let reference = items
        .iter()
        .all(|i| i.name != base)
        .then(|| {
            std::fs::read_to_string(path(&Item {
                context: first.context,
                name: base.into(),
                what: String::new(),
            }))
            .ok()
        })
        .flatten();
    let req = request_many(
        &cfg.general.launcher.smartui_style,
        &accent,
        items,
        reference.as_deref(),
        &app_references(),
    );
    let reply = crate::ai_services::ask(cfg, "smartui", &req)?;
    let svgs = if let [_] = items {
        vec![crate::smartui::extract_svg(&reply)]
    } else {
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        split_reply(&reply, &names)
    };
    Ok(items
        .iter()
        .zip(svgs)
        .map(|(item, svg)| write(item, &svg?))
        .collect())
}

/// Ligne de progression : « 3/74 text-x-python3 », une fois l'icône écrite
/// (« 0/74 » et un nom vide au départ).
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize, &str);

/// Demandes en échec d'affilée avant d'abandonner (fournisseur absent,
/// quota…).
const MAX_FAILURES: usize = 3;

/// Sort d'une icône, du fil qui la dessine au fil qui compte.
enum Event {
    Drawn(String),
    Failed(Item, String),
}

/// Mène `jobs` (des lots) sur `WORKERS` fils ; chaque icône écrite ou
/// manquée passe par `on_event`. Rend `false` si la série s'est arrêtée
/// après trop d'échecs d'affilée.
fn pool(
    cfg: &crate::config::Config,
    jobs: Vec<Vec<Item>>,
    mut on_event: impl FnMut(Event),
) -> bool {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let queue = std::sync::Mutex::new(std::collections::VecDeque::from(jobs));
    let failures = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let (tx, rx) = std::sync::mpsc::channel::<Event>();
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            let tx = tx.clone();
            let (queue, failures, stop) = (&queue, &failures, &stop);
            s.spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let Some(job) = queue.lock().ok().and_then(|mut q| q.pop_front()) else {
                        break;
                    };
                    match draw(cfg, &job) {
                        Ok(results) => {
                            failures.store(0, Ordering::Relaxed);
                            for (item, r) in job.into_iter().zip(results) {
                                let _ = tx.send(match r {
                                    Ok(_) => Event::Drawn(item.name),
                                    Err(e) => Event::Failed(item, e),
                                });
                            }
                        }
                        Err(e) => {
                            if failures.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_FAILURES {
                                stop.store(true, Ordering::Relaxed);
                            }
                            for item in job {
                                let _ = tx.send(Event::Failed(item, e.clone()));
                            }
                        }
                    }
                }
            });
        }
        drop(tx);
        for event in rx {
            on_event(event);
        }
    });
    !stop.load(Ordering::Relaxed)
}

/// Dessine les icônes manquantes du pack (toutes avec `force`) : les
/// références d'abord, puis les autres par lots de `BATCH`, `WORKERS`
/// demandes à la fois ; une icône absente d'une réponse groupée est
/// redemandée seule. Rend le nombre d'icônes dessinées et les erreurs.
pub fn run(
    config_path: &Path,
    force: bool,
    only: &[String],
    progress: Progress<'_>,
) -> Result<(usize, Vec<String>), String> {
    let cfg = crate::config::lua::load_file(config_path)
        .map_err(|e| e.to_string())?
        .config;
    crate::smartui::ensure_theme(cfg.general.icon_theme.as_deref()).map_err(|e| e.to_string())?;
    // Les icônes déjà là d'abord à la couleur du pack : les nouvelles s'y
    // accordent, et l'accent noté est celui du dessin.
    refresh(&pack_accent(&cfg.general))?;
    let todo: Vec<Item> = items()
        .into_iter()
        .filter(|i| only.is_empty() || only.contains(&i.name))
        .filter(|i| force || !only.is_empty() || !path(i).is_file())
        .collect();
    let total = todo.len();
    let mut done = 0;
    let mut errors = Vec::new();
    progress(0, total, "");
    let (bases, rest): (Vec<Item>, Vec<Item>) =
        todo.into_iter().partition(|i| i.name == i.context.base());
    let mut retry = Vec::new();
    let mut on_event = |event: Event, retry: Option<&mut Vec<Item>>| match event {
        Event::Drawn(name) => {
            done += 1;
            progress(done, total, &name);
        }
        Event::Failed(item, e) => match retry {
            Some(retry) => retry.push(item),
            None => errors.push(format!("{} : {e}", item.name)),
        },
    };
    let mut alive = pool(&cfg, bases.into_iter().map(|i| vec![i]).collect(), |e| {
        on_event(e, None)
    });
    if alive {
        let mut jobs = Vec::new();
        for context in [Context::Places, Context::MimeTypes] {
            let group: Vec<Item> = rest
                .iter()
                .filter(|i| i.context == context)
                .cloned()
                .collect();
            jobs.extend(group.chunks(BATCH).map(<[Item]>::to_vec));
        }
        alive = pool(&cfg, jobs, |e| on_event(e, Some(&mut retry)));
    }
    if alive {
        alive = pool(&cfg, retry.into_iter().map(|i| vec![i]).collect(), |e| {
            on_event(e, None)
        });
    } else {
        for item in retry {
            errors.push(format!(
                "{} : {}",
                item.name,
                crate::i18n::tr("non dessinée")
            ));
        }
    }
    if !alive {
        errors.push(crate::i18n::tr("arrêt après trois erreurs d'affilée").into());
    }
    Ok((done, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pack livré : des SVG sans rien d'actif, des noms valides et uniques,
    /// chaque type ajouté avec son icône.
    #[test]
    fn pack_livre_sain() {
        let mut names: Vec<&str> = default::ICONS.iter().map(|(_, n, _)| *n).collect();
        assert!(names.len() > 100, "pack livré complet");
        for (context, name, svg) in default::ICONS {
            assert!(
                hyprdesk_theme_client::desktop::SMARTUI_PACK.contains(context),
                "{context}"
            );
            assert!(
                hyprdesk_theme_client::desktop::pack_name(name).is_some(),
                "{name}"
            );
            assert!(
                crate::smartui::extract_svg(svg).is_ok(),
                "{name} : SVG refusé"
            );
        }
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n, "sans doublon");
        assert!(hsl(default::ACCENT).is_some_and(|(_, s, _)| s > 0.3));
        for item in parse_extras(default::EXTRAS) {
            assert!(names.contains(&item.name.as_str()), "{}", item.name);
        }
        assert!(names.contains(&"folder") && names.contains(&"text-x-generic"));
    }

    /// Démarrage : le pack livré est posé à la couleur notée, les tuiles
    /// d'applications sous un nom du pack sont écartées, puis tout suit la
    /// couleur demandée.
    #[test]
    fn pack_livre_pose_et_separe() {
        let d = std::env::temp_dir().join(format!("hyprdesk-pack-livre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        crate::smartui::set_test_root(Some(d.clone()));
        let apps = crate::smartui::theme_dir().join("scalable/apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("user-home.svg"), "<svg/>").unwrap();
        std::fs::write(apps.join("firefox.svg"), "<svg/>").unwrap();
        // Un type déjà dessiné par l'utilisateur : gardé tel quel.
        std::fs::create_dir_all(crate::smartui::pack_dir("mimetypes")).unwrap();
        let mine = crate::smartui::pack_dir("mimetypes").join("text-x-generic.svg");
        std::fs::write(&mine, "<svg>le mien</svg>").unwrap();

        assert!(refresh(default::ACCENT).unwrap());
        assert_eq!(
            std::fs::read_to_string(&mine).unwrap(),
            "<svg>le mien</svg>"
        );
        let folder = crate::smartui::pack_dir("places").join("folder.svg");
        assert!(folder.is_file(), "pack livré posé");
        assert!(!apps.join("user-home.svg").exists(), "tuile écartée");
        assert!(
            crate::smartui::dir()
                .join("retirees/user-home.svg")
                .is_file()
        );
        assert!(apps.join("firefox.svg").is_file(), "application gardée");
        assert!(is_pack_icon("user-home") && is_pack_icon("folder-music"));
        assert!(!is_pack_icon("firefox"));
        assert_eq!(
            std::fs::read_to_string(accent_file()).unwrap().trim(),
            default::ACCENT
        );

        // Couleur propre du pack : tout est recolorisé, rien n'est reposé.
        let before = std::fs::read_to_string(&folder).unwrap();
        assert!(refresh("#4caf50").unwrap());
        assert_ne!(std::fs::read_to_string(&folder).unwrap(), before);
        assert!(!refresh("#4caf50").unwrap(), "rien à refaire");
        // Une icône livrée retirée revient, à la couleur du pack.
        std::fs::remove_file(&folder).unwrap();
        assert!(seed_defaults().unwrap());
        let back = std::fs::read_to_string(&folder).unwrap();
        assert_ne!(back, before, "à la couleur notée, pas à celle d'origine");
        crate::smartui::set_test_root(None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn couleur_du_pack() {
        let mut g = crate::config::General::default();
        g.theme.accent = crate::config::Rgba(0xff, 0x80, 0xbf, 0x80);
        assert_eq!(pack_accent(&g), "#ff80bf", "l'accent du thème, opaque");
        g.icon_pack_accent = Some(crate::config::Rgba(0x4c, 0xaf, 0x50, 0xff));
        assert_eq!(pack_accent(&g), "#4caf50", "la sienne d'abord");
    }

    #[test]
    fn pack_complet_et_ordonne() {
        let items = items();
        assert_eq!(
            items[0].name, "folder",
            "référence des emplacements d'abord"
        );
        let first_mime = items
            .iter()
            .position(|i| i.context == Context::MimeTypes)
            .unwrap();
        assert_eq!(items[first_mime].name, "text-x-generic");
        assert!(
            items[..first_mime]
                .iter()
                .all(|i| i.context == Context::Places)
        );
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "sans doublon");
        assert!(names.contains(&"user-trash") && names.contains(&"x-office-spreadsheet"));
        assert!(
            items
                .iter()
                .all(|i| hyprdesk_theme_client::desktop::pack_name(&i.name).is_some())
        );
    }

    #[test]
    fn demande_groupee() {
        let items: Vec<Item> = ["text-x-python", "text-rust"]
            .iter()
            .map(|n| Item {
                context: Context::MimeTypes,
                name: (*n).into(),
                what: format!("{n} source"),
            })
            .collect();
        let apps = vec!["<svg>appli</svg>".to_string()];
        let r = request_many("", "#e06c9f", &items, Some("<svg>feuille</svg>"), &apps);
        assert!(r.prompt.contains("rendering examples") && r.prompt.contains("appli"));
        assert!(r.prompt.contains("these 2 freedesktop icons"));
        assert!(r.prompt.contains("- \"text-rust\": text-rust source"));
        assert!(r.prompt.contains("\"ICON <name>\""));
        assert!(r.prompt.contains("feuille"), "référence envoyée une fois");
        assert_eq!(r.prompt.matches("feuille").count(), 1);
        assert!(r.system.contains("standalone SVG documents"));
    }

    #[test]
    fn decoupe_une_reponse_groupee() {
        let svg = |c: &str| format!("<svg viewBox=\"0 0 256 256\"><path d=\"{c}\"/></svg>");
        let reply = format!(
            "Voici :\n**ICON b**\n{}\n\nICON a\n```svg\n{}\n```\n",
            svg("B"),
            svg("A")
        );
        let r = split_reply(&reply, &["a", "b", "c"]);
        assert!(r[0].as_ref().unwrap().contains("\"A\""));
        assert!(r[1].as_ref().unwrap().contains("\"B\""));
        assert!(r[2].is_err(), "absente de la réponse");
        // Sans marque : dans l'ordre, s'il y a le compte.
        let bare = format!("{}\n{}", svg("1"), svg("2"));
        let r = split_reply(&bare, &["x", "y"]);
        assert!(r[1].as_ref().unwrap().contains("\"2\""));
        assert!(
            split_reply(&bare, &["x", "y", "z"])
                .iter()
                .all(Result::is_err)
        );
    }

    #[test]
    fn types_ajoutes() {
        let items = parse_extras(
            "application-x-cd-image\tISO image (application/x-cd-image, .iso files)\n\
             ../evil\tx\nsans-tab\n",
        );
        assert_eq!(
            items.len(),
            1,
            "nom invalide et ligne sans tabulation écartés"
        );
        assert_eq!(items[0].name, "application-x-cd-image");
        assert_eq!(items[0].context, Context::MimeTypes);
        assert!(item_for_input("").is_none());
        assert!(item_for_input("a/b.iso").is_none());
    }

    #[test]
    fn recolorise_la_famille_de_l_accent() {
        let svg = r##"<svg><stop stop-color="#ff80bf"/><stop stop-color="#d94d93"/><rect fill="#E53935"/><path fill="#fff"/><path fill="#3776ab"/></svg>"##;
        let out = recolor(svg, "#ff80bf", "#4caf50");
        assert!(out.contains("#4caf50"), "l'accent devient l'accent : {out}");
        assert!(!out.contains("#d94d93"), "sa teinte foncée suit");
        assert!(out.contains("#E53935"), "rouge du PDF : hors de la famille");
        assert!(out.contains("#fff\""), "blanc gardé");
        assert!(out.contains("#3776ab"), "bleu de Python gardé");
        let (h, _, _) = hsl(&out[out.find("stop-color=\"#").unwrap() + 12..][..7]).unwrap();
        assert!((h - 122.0).abs() < 3.0, "teinte verte : {h}");
        assert_eq!(
            recolor(svg, "#808080", "#4caf50"),
            svg,
            "ancien accent gris : rien"
        );
    }

    #[test]
    fn accent_deduit_du_dossier() {
        let folder = r##"<stop stop-color="#f06aaa"/><stop stop-color="#d94d93"/><stop stop-color="#ffa0cf"/><stop stop-color="#ff76b9"/><path fill="#ffffff"/>"##;
        let a = infer_accent(folder).unwrap();
        let (h, s, _) = hsl(&a).unwrap();
        assert!((h - 330.0).abs() < 4.0 && s > 0.9, "rose : {a}");
        assert!(
            infer_accent("<path fill=\"#808080\"/>").is_none(),
            "gris seul : rien"
        );
    }

    #[test]
    fn demande_du_pack() {
        let item = Item {
            context: Context::MimeTypes,
            name: "text-x-python3".into(),
            what: "Python source code".into(),
        };
        let r = request("", "#e06c9f", &item, None);
        assert!(r.prompt.contains("\"text-x-python3\"") && r.prompt.contains("#e06c9f"));
        assert!(r.prompt.contains("sheet of white paper") && r.prompt.contains("same family"));
        assert!(!r.prompt.contains("Reference:"));
        let r = request("", "#e06c9f", &item, Some("<svg>feuille</svg>"));
        assert!(
            r.prompt
                .contains("Reference: the theme's \"text-x-generic\"")
                && r.prompt.contains("feuille")
        );
        let folder = Item {
            context: Context::Places,
            name: "folder-music".into(),
            what: "music".into(),
        };
        assert!(
            request("Mon style", "#000000", &folder, None)
                .prompt
                .contains("A folder seen from the front")
        );
        assert!(
            request("Mon style", "#000000", &folder, None)
                .prompt
                .contains("Mon style")
        );
    }
}
