//! Icône d'un fichier d'après son type MIME (MLG-515) : la même règle pour
//! les icônes du bureau, le fantôme d'un glissé, le Coup d'œil et HyprFiles.
//!
//! Le type vient de la base freedesktop du système (shared-mime-info :
//! `globs2`, `generic-icons`) ; ses noms d'icône suivent l'ordre freedesktop
//! (le type, son icône générique, `<média>-x-generic`). Le design actif
//! (SmartUI) dessine quelques icônes génériques ([`coarse`]) : quand il en a
//! une, elle passe avant les icônes du thème, pour un bureau d'un seul style.
//! Chaque application cherche ensuite ces noms dans le même ordre (design,
//! puis thème d'icônes) ; la première trouvée est l'icône du fichier.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Base MIME freedesktop (shared-mime-info), réduite à ce que le bureau en
/// emploie : type d'après l'extension (`globs2`) et icône générique d'un type
/// (`generic-icons`). HIG ICO-11.
#[derive(Debug, Default)]
pub struct MimeDb {
    /// Extension en minuscules (`tar.gz`, `zip`) → (poids, type).
    globs: HashMap<String, (u32, String)>,
    /// Motifs à casse respectée (drapeau `cs` : `*.C` est du C++, `*.c` du C).
    globs_cs: HashMap<String, (u32, String)>,
    /// Type → icône générique (`application/zip` → `package-x-generic`).
    generic: HashMap<String, String>,
}

impl MimeDb {
    /// Lit `globs2` et `generic-icons` dans les dossiers donnés, le plus
    /// prioritaire d'abord : à poids égal, le premier lu l'emporte.
    pub fn read(dirs: &[PathBuf]) -> Self {
        let mut db = Self::default();
        for dir in dirs {
            if let Ok(src) = fs::read_to_string(dir.join("globs2")) {
                db.add_globs(&src);
            }
            if let Ok(src) = fs::read_to_string(dir.join("generic-icons")) {
                db.add_generic(&src);
            }
        }
        db
    }

    /// Lignes `poids:type:motif[:drapeaux]` ; seuls les motifs `*.ext` sans
    /// autre joker servent. La casse est ignorée, sauf drapeau `cs`.
    pub fn add_globs(&mut self, src: &str) {
        for line in src.lines().filter(|l| !l.starts_with('#')) {
            let mut f = line.split(':');
            let (Some(w), Some(mime), Some(glob)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            let cs = f
                .next()
                .is_some_and(|flags| flags.split(',').any(|x| x == "cs"));
            let (Ok(w), Some(ext)) = (w.trim().parse::<u32>(), glob.strip_prefix("*.")) else {
                continue;
            };
            if ext.is_empty() || ext.contains(['*', '?', '[']) {
                continue;
            }
            let (map, ext) = if cs {
                (&mut self.globs_cs, ext.to_string())
            } else {
                (&mut self.globs, ext.to_lowercase())
            };
            match map.get(&ext) {
                Some((old, _)) if *old >= w => {}
                _ => {
                    map.insert(ext, (w, mime.to_string()));
                }
            }
        }
    }

    pub fn add_generic(&mut self, src: &str) {
        for line in src.lines().filter(|l| !l.starts_with('#')) {
            if let Some((mime, icon)) = line.split_once(':') {
                self.generic
                    .entry(mime.trim().to_string())
                    .or_insert_with(|| icon.trim().to_string());
            }
        }
    }

    /// Type d'un fichier d'après son nom : l'extension composée la plus
    /// longue d'abord (`.tar.gz` avant `.gz`).
    pub fn type_of(&self, path: &Path) -> Option<&str> {
        let name = path.file_name()?.to_str()?;
        let lower = name.to_lowercase();
        // `to_lowercase` garde les positions des points pour un nom ASCII ;
        // ailleurs, la casse respectée est seulement sautée.
        let same = lower.len() == name.len();
        lower
            .match_indices('.')
            .filter(|(i, _)| *i > 0)
            .find_map(|(i, _)| {
                same.then(|| self.globs_cs.get(&name[i + 1..]))
                    .flatten()
                    .or_else(|| self.globs.get(&lower[i + 1..]))
            })
            .map(|(_, m)| m.as_str())
    }

    /// Noms d'icône d'un type, dans l'ordre freedesktop : le type lui-même,
    /// son icône générique, puis `<média>-x-generic`.
    pub fn icon_names(&self, mime: &str) -> Vec<String> {
        let mut out = vec![mime.replace('/', "-")];
        if let Some(g) = self.generic.get(mime) {
            out.push(g.clone());
        }
        if let Some((media, _)) = mime.split_once('/') {
            out.push(format!("{media}-x-generic"));
        }
        let mut seen = HashSet::new();
        out.retain(|n| seen.insert(n.clone()));
        out
    }
}

/// Base MIME du système, lue une fois (`$XDG_DATA_HOME/mime`, puis
/// `$XDG_DATA_DIRS/*/mime`).
pub fn system() -> &'static MimeDb {
    static DB: OnceLock<MimeDb> = OnceLock::new();
    DB.get_or_init(|| {
        MimeDb::read(
            &data_dirs()
                .iter()
                .map(|d| d.join("mime"))
                .collect::<Vec<_>>(),
        )
    })
}

fn data_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut dirs = vec![
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share")),
    ];
    let sys =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    dirs
}

/// Type MIME d'un fichier d'après son nom (base du système).
pub fn mime_type(path: &Path) -> Option<&'static str> {
    system().type_of(path)
}

/// Icône générique d'un fichier ou d'un dossier (dossier personnel, dossier,
/// grande famille d'après l'extension) : celles que le design dessine.
pub fn coarse(path: &Path, is_dir: bool) -> &'static str {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if home.as_deref() == Some(path) {
        return "user-home";
    }
    if is_dir {
        return "folder";
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .as_deref()
    {
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg") => "image-x-generic",
        Some("pdf") => "application-pdf",
        Some("mp3" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wav") => "audio-x-generic",
        Some("mp4" | "mkv" | "webm" | "mov" | "m4v" | "avi") => "video-x-generic",
        _ => "text-x-generic",
    }
}

/// Icône d'un dossier XDG de l'utilisateur (`user-dirs.dirs`) :
/// `folder-music`, `folder-documents`… ; lu une fois.
pub fn user_dir_icon(path: &Path) -> Option<&'static str> {
    static DIRS: OnceLock<Vec<(PathBuf, &'static str)>> = OnceLock::new();
    DIRS.get_or_init(|| {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Vec::new();
        };
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        fs::read_to_string(config.join("user-dirs.dirs"))
            .map(|s| user_dirs_in(&s, &home))
            .unwrap_or_default()
    })
    .iter()
    .find(|(dir, _)| dir == path)
    .map(|(_, icon)| *icon)
}

/// Dossiers et icônes d'un `user-dirs.dirs` ; le dossier personnel lui-même
/// (un `XDG_…_DIR="$HOME/"`) est écarté : il garde `user-home`.
pub fn user_dirs_in(content: &str, home: &Path) -> Vec<(PathBuf, &'static str)> {
    content
        .lines()
        .filter_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            let icon = match key.trim() {
                "XDG_DESKTOP_DIR" => "user-desktop",
                "XDG_DOWNLOAD_DIR" => "folder-download",
                "XDG_TEMPLATES_DIR" => "folder-templates",
                "XDG_PUBLICSHARE_DIR" => "folder-publicshare",
                "XDG_DOCUMENTS_DIR" => "folder-documents",
                "XDG_MUSIC_DIR" => "folder-music",
                "XDG_PICTURES_DIR" => "folder-pictures",
                "XDG_VIDEOS_DIR" => "folder-videos",
                _ => return None,
            };
            let value = value.trim().trim_matches('"');
            let dir = match value.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(value),
            };
            let dir = PathBuf::from(dir.to_string_lossy().trim_end_matches('/'));
            (dir.is_absolute() && dir != home).then_some((dir, icon))
        })
        .collect()
}

/// Thème d'icônes du système (`gtk-icon-theme-name` de GTK 4, puis 3, sinon
/// gsettings) : celui des fichiers quand hyprdesk n'en impose pas. Sans lui,
/// la recherche ne voit que `hicolor`, qui n'a pas d'icônes de types.
pub fn system_theme() -> Option<String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    for gtk in ["gtk-4.0", "gtk-3.0"] {
        if let Some(theme) = fs::read_to_string(config.join(gtk).join("settings.ini"))
            .ok()
            .and_then(|s| theme_in(&s))
        {
            return Some(theme);
        }
    }
    static GSETTINGS: OnceLock<Option<String>> = OnceLock::new();
    GSETTINGS
        .get_or_init(|| {
            let out = std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.interface", "icon-theme"])
                .output()
                .ok()
                .filter(|o| o.status.success())?;
            let name = String::from_utf8(out.stdout).ok()?;
            let name = name.trim().trim_matches('\'');
            usable(name).then(|| name.to_string())
        })
        .clone()
}

/// `gtk-icon-theme-name` d'un `settings.ini` de GTK.
pub fn theme_in(settings: &str) -> Option<String> {
    settings.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        let value = value.trim().trim_matches('"');
        (key.trim() == "gtk-icon-theme-name" && usable(value)).then(|| value.to_string())
    })
}

/// Un thème à suivre : ni vide, ni `hicolor` (déjà le dernier recours), ni
/// le thème du design SmartUI (cherché à part).
fn usable(theme: &str) -> bool {
    !theme.is_empty() && theme != "hicolor" && theme != "hyprdesk-smartui"
}

/// Dernier recours d'un fichier, quand aucun nom de [`names`] n'est dans le
/// design ni dans le thème.
pub const FALLBACK: &str = "text-x-generic";

/// Nom de dernier recours : [`FALLBACK`] pour un fichier ; rien pour un
/// dossier, qui ne prend jamais l'icône d'un document (le design SmartUI
/// dessine `text-x-generic` mais pas `folder`) : son image intégrée.
pub fn fallback(is_dir: bool) -> Option<&'static str> {
    (!is_dir).then_some(FALLBACK)
}

/// Image intégrée d'un fichier, quand ni le design ni le thème n'ont rien :
/// les images de HyprFiles, communes au bureau (SVG).
pub fn bundled(path: &Path, is_dir: bool) -> &'static [u8] {
    if is_dir {
        return include_bytes!("../assets/folder.svg");
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" => include_bytes!("../assets/image.svg"),
        "txt" | "md" | "json" | "yaml" | "yml" | "toml" | "rs" | "py" | "c" | "h" | "cpp"
        | "js" | "ts" | "html" | "css" | "lua" | "log" | "sh" | "xml" | "ini" | "csv" => {
            include_bytes!("../assets/text.svg")
        }
        "pdf" => include_bytes!("../assets/pdf.svg"),
        "mp4" | "mkv" | "webm" | "mov" | "m4v" | "avi" | "mp3" | "flac" | "ogg" | "oga"
        | "opus" | "m4a" | "aac" | "wav" => include_bytes!("../assets/media.svg"),
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" | "bz2" => {
            include_bytes!("../assets/archive.svg")
        }
        _ => include_bytes!("../assets/file.svg"),
    }
}

/// [`bundled`] posée en fichier (`$XDG_CACHE_HOME/hyprdesk-files/icons/`),
/// pour qui charge ses images par chemin.
pub fn bundled_file(path: &Path, is_dir: bool) -> Option<PathBuf> {
    let data = bundled(path, is_dir);
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?
        .join("hyprdesk-files/icons");
    // Nom d'après le contenu : une image changée par une mise à jour ne
    // reprend pas l'ancienne.
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    });
    let file = cache.join(format!("{hash:016x}.svg"));
    if !file.is_file() {
        fs::create_dir_all(&cache).ok()?;
        let tmp = cache.join(format!(".{hash:016x}.{}", std::process::id()));
        fs::write(&tmp, data).ok()?;
        fs::rename(&tmp, &file).ok()?;
    }
    Some(file)
}

/// Noms d'icône d'un fichier, à chercher dans cet ordre (design, puis thème,
/// pour chacun) : une icône par type MIME, puis celle de sa famille. Le
/// générique que dessine le design ne passe jamais avant le type : sinon
/// tout fichier hors des grandes familles prenait `text-x-generic`. Si aucun
/// n'est trouvé : l'icône de l'application qui ouvre le type, là où on la
/// connaît (le bureau, avec l'extension en pastille), puis [`FALLBACK`].
pub fn names(path: &Path, is_dir: bool) -> Vec<String> {
    names_in(system(), path, is_dir)
}

pub fn names_in(db: &MimeDb, path: &Path, is_dir: bool) -> Vec<String> {
    let known = coarse(path, is_dir);
    if matches!(known, "user-home" | "folder") {
        // Dossiers XDG (Musique, Documents…) : leur icône, puis le dossier.
        let special = (known == "folder").then(|| user_dir_icon(path)).flatten();
        let mut out: Vec<String> = special.into_iter().map(String::from).collect();
        out.push(known.to_string());
        if known != "folder" {
            out.push("folder".to_string());
        }
        return out;
    }
    let mut out = db
        .type_of(path)
        .map(|m| db.icon_names(m))
        .unwrap_or_default();
    if known != FALLBACK && !out.iter().any(|n| n == known) {
        out.push(known.to_string());
    }
    out
}

/// Icône `name` dessinée par le design actif (SmartUI), si les préférences
/// publiées par hyprdesk en donnent un : le pack des fichiers et des
/// emplacements, puis les icônes d'applications. `apps` :
/// [`hyprdesk_theme_client::desktop::smartui_apps`].
#[cfg(feature = "theme")]
pub fn find_design(
    name: &str,
    preferences: &hyprdesk_theme_client::desktop::Preferences,
    apps: &Path,
) -> Option<PathBuf> {
    hyprdesk_theme_client::desktop::smartui_find(
        apps,
        name,
        preferences.smartui_pack,
        preferences.smartui,
    )
}

/// Fichier de l'icône `name` : le design d'abord, puis le thème d'icônes
/// choisi dans hyprdesk, sinon celui du système. Sans préférences (une
/// application lancée hors de hyprdesk) : le thème du système seul. Lit des
/// fichiers : hors du fil de l'interface (MLG-719, sorti de HyprFiles).
#[cfg(feature = "theme")]
pub fn find(
    name: &str,
    preferences: Option<&hyprdesk_theme_client::desktop::Preferences>,
    apps: &Path,
    size: u16,
) -> Option<PathBuf> {
    if let Some(found) = preferences.and_then(|p| find_design(name, p, apps)) {
        return Some(found);
    }
    let system = system_theme();
    let theme = preferences
        .and_then(|p| p.icon_theme.as_deref())
        .filter(|theme| *theme != hyprdesk_theme_client::desktop::SMARTUI_THEME)
        .or(system.as_deref());
    let lookup = freedesktop_icons::lookup(name).with_size(size);
    match theme {
        Some(theme) => lookup.with_theme(theme).find(),
        None => lookup.find(),
    }
}
