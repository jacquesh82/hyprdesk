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

use std::path::{Path, PathBuf};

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
    out
}

/// Fichier d'une icône du pack.
pub fn path(item: &Item) -> PathBuf {
    crate::smartui::pack_dir(item.context.dir()).join(format!("{}.svg", item.name))
}

/// Icônes dessinées et total du pack, et les premières dessinées (aperçu).
pub fn status(preview: usize) -> (usize, usize, Vec<PathBuf>) {
    let items = items();
    let drawn: Vec<PathBuf> = items.iter().map(path).filter(|p| p.is_file()).collect();
    let done = drawn.len();
    (done, items.len(), drawn.into_iter().take(preview).collect())
}

/// Forme commune d'un contexte.
fn shape(context: Context) -> &'static str {
    match context {
        Context::MimeTypes => {
            "- A portrait sheet of paper seen from the front, centred, about 76% of the canvas \
             height and 60% of its width, softly rounded corners, the top-right corner folded \
             down. Every file type icon of the theme uses this exact same sheet.\n\
             - The emblem of the file type sits on the lower two thirds of the sheet: one bold, \
             simple symbol, readable at 32 px."
        }
        Context::Places => {
            "- A folder seen from the front, centred, about 84% of the canvas width and 66% of \
             its height, with a tab on its top-left and softly rounded corners. Every place \
             icon of the theme uses this exact same folder.\n\
             - The emblem of the place, if any, sits on the front of the folder, lighter than \
             the folder, simple and bold, readable at 32 px."
        }
    }
}

/// Demande au modèle pour une icône du pack. `reference` : le SVG de
/// l'icône de référence du contexte, déjà dessinée, dont on reprend la forme.
pub fn request(
    style: &str,
    accent: &str,
    item: &Item,
    reference: Option<&str>,
) -> crate::ai_services::Request {
    let style = if style.trim().is_empty() {
        crate::smartui::DEFAULT_STYLE
    } else {
        style.trim()
    };
    let reference = reference
        .filter(|svg| svg.len() <= 64 * 1024)
        .map(|svg| {
            format!(
                "\n\nReference: the theme's \"{}\" icon, already drawn. Reuse exactly its \
                 shape, proportions, colours, gradients and lighting; change only the \
                 emblem.\n```svg\n{}\n```",
                item.context.base(),
                svg.trim()
            )
        })
        .unwrap_or_default();
    crate::ai_services::Request {
        system: "You are an icon designer for a Linux desktop. You draw the file type and \
                 place icons of a freedesktop icon theme, so that they share one consistent \
                 visual style with its application icons. You answer with one standalone \
                 SVG document and nothing else."
            .into(),
        prompt: format!(
            "Draw the freedesktop icon \"{name}\": {what}.\n\n\
             Visual language: the style of the theme's application icons below. Keep its \
             palette, rendering and mood, but ignore its shape rules (square canvas filled \
             edge to edge, system mask): they are for application icons only.\n\
             {style}\n\n\
             Shape:\n{shape}\n\
             - Main colour: {accent} and harmonious tints of it; an emblem may keep its \
             customary colour.\n\
             - Transparent background around the shape.\n\n\
             Requirements:\n\
             - Root element <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\" \
             width=\"256\" height=\"256\">.\n\
             - Vector shapes and gradients only: no <text> (draw letters as paths, or prefer \
             a symbol), no <image>, no external reference, no script, no CSS @import.\n\
             - Answer with the SVG document only: no explanation, no Markdown fence.{reference}",
            name = item.name,
            what = item.what,
            shape = shape(item.context),
        ),
        attachment: None,
    }
}

/// Dessine une icône du pack et l'écrit dans le thème (bloquant : un appel
/// au fournisseur IA).
fn draw(cfg: &crate::config::Config, item: &Item) -> Result<PathBuf, String> {
    let accent = crate::settings::hex(cfg.general.theme.accent);
    let reference = (item.name != item.context.base())
        .then(|| {
            let base = Item {
                context: item.context,
                name: item.context.base().into(),
                what: String::new(),
            };
            std::fs::read_to_string(path(&base)).ok()
        })
        .flatten();
    let req = request(
        &cfg.general.launcher.smartui_style,
        &accent,
        item,
        reference.as_deref(),
    );
    let reply = crate::ai_services::ask(cfg, "smartui", &req)?;
    let svg = crate::smartui::extract_svg(&reply)?;
    let file = path(item);
    let dir = file
        .parent()
        .ok_or_else(|| "pack".to_string())?
        .to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{}.{}", item.name, std::process::id()));
    std::fs::write(&tmp, svg).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Ligne de progression : « 3/74 text-x-python3 ».
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize, &str);

/// Erreurs d'affilée avant d'abandonner (fournisseur absent, quota…).
const MAX_FAILURES: usize = 3;

/// Dessine les icônes manquantes du pack (toutes avec `force`), les
/// références d'abord. Rend le nombre d'icônes dessinées et les erreurs.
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
    let todo: Vec<Item> = items()
        .into_iter()
        .filter(|i| only.is_empty() || only.contains(&i.name))
        .filter(|i| force || !only.is_empty() || !path(i).is_file())
        .collect();
    let (mut done, mut errors, mut failures) = (0, Vec::new(), 0);
    for (n, item) in todo.iter().enumerate() {
        progress(n + 1, todo.len(), &item.name);
        match draw(&cfg, item) {
            Ok(_) => {
                done += 1;
                failures = 0;
            }
            Err(e) => {
                errors.push(format!("{} : {e}", item.name));
                failures += 1;
                if failures >= MAX_FAILURES {
                    errors.push(crate::i18n::tr("arrêt après trois erreurs d'affilée").into());
                    break;
                }
            }
        }
    }
    Ok((done, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn demande_du_pack() {
        let item = Item {
            context: Context::MimeTypes,
            name: "text-x-python3".into(),
            what: "Python source code".into(),
        };
        let r = request("", "#e06c9f", &item, None);
        assert!(r.prompt.contains("\"text-x-python3\"") && r.prompt.contains("#e06c9f"));
        assert!(r.prompt.contains("sheet of paper") && r.prompt.contains("ignore its shape rules"));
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
