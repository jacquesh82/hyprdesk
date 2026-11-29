//! Catégories de fichiers (index des fichiers, Coup d'œil, occupation d'un
//! dossier, filtres du dialogue de fichiers) : déduites de l'extension du
//! nom.

pub const CAT_DOCUMENTS: u8 = 0;
pub const CAT_IMAGES: u8 = 1;
pub const CAT_VIDEOS: u8 = 2;
pub const CAT_PROGRAMMES: u8 = 3;
pub const CAT_AUDIO: u8 = 4;
pub const CAT_ARCHIVES: u8 = 5;
pub const CAT_AUTRES: u8 = 6;

/// Toutes les catégories nommées, dans l'ordre des puces de l'UI.
pub const CATEGORIES: &[(u8, &str)] = &[
    (CAT_DOCUMENTS, "Documents"),
    (CAT_IMAGES, "Images"),
    (CAT_VIDEOS, "Vidéos"),
    (CAT_PROGRAMMES, "Programmes"),
    (CAT_AUDIO, "Audio"),
    (CAT_ARCHIVES, "Archives"),
    (CAT_AUTRES, "Autres"),
];

/// Code d'une catégorie par nom (réglage `index.exclude_cat`), insensible
/// à la casse et aux accents majuscules (« vidéos » → [`CAT_VIDEOS`]).
pub fn categorie_code(nom: &str) -> Option<u8> {
    let n = nom.trim().to_lowercase();
    CATEGORIES
        .iter()
        .find(|(_, x)| x.to_lowercase() == n)
        .map(|(c, _)| *c)
}

/// Extensions (en minuscules) de chaque catégorie nommée, hors
/// [`CAT_AUTRES`] : la seule source de [`categorie_de`], reprise par les
/// filtres du dialogue de fichiers (MLG-414).
pub const EXTENSIONS: &[(u8, &[&str])] = &[
    (
        CAT_DOCUMENTS,
        &[
            "pdf", "doc", "docx", "odt", "ods", "odp", "rtf", "txt", "md", "markdown", "csv",
            "tsv", "xls", "xlsx", "ppt", "pptx", "epub", "mobi", "djvu", "tex", "bib", "abw",
            "pages",
        ],
    ),
    (
        CAT_IMAGES,
        &[
            "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tif", "tiff", "heic", "heif",
            "avif", "jxl", "raw", "cr2", "nef", "psd", "xcf", "ai", "ico",
        ],
    ),
    (
        CAT_VIDEOS,
        &[
            "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "mpg", "mpeg", "m4v", "ts", "ogv",
            "3gp",
        ],
    ),
    (
        CAT_PROGRAMMES,
        &[
            "exe", "msi", "appimage", "deb", "rpm", "pkg", "dmg", "bin", "elf", "apk", "com",
            "bat", "cmd", "app", "snap", "so", "dll",
        ],
    ),
    (
        CAT_AUDIO,
        &[
            "mp3", "flac", "ogg", "wav", "m4a", "opus", "aac", "wma", "mid", "midi", "aiff",
        ],
    ),
    (
        CAT_ARCHIVES,
        &[
            "zip", "tar", "gz", "bz2", "xz", "zst", "7z", "rar", "iso", "img", "cab", "jar", "tgz",
            "tbz2",
        ],
    ),
];

/// Extensions de la catégorie `cat` ([`EXTENSIONS`]) ; aucune pour
/// [`CAT_AUTRES`] ou un code inconnu.
pub fn extensions_de(cat: u8) -> &'static [&'static str] {
    EXTENSIONS
        .iter()
        .find(|(c, _)| *c == cat)
        .map(|(_, e)| *e)
        .unwrap_or(&[])
}

/// La catégorie d'un nom de fichier (dossiers et liens : jamais appelé —
/// pas de catégorie). Sans extension connue : [`CAT_AUTRES`].
pub fn categorie_de(nom: &str) -> u8 {
    let ext = match nom.rfind('.') {
        Some(i) => nom[i + 1..].to_lowercase(),
        None => return CAT_AUTRES,
    };
    EXTENSIONS
        .iter()
        .find(|(_, e)| e.contains(&ext.as_str()))
        .map(|(c, _)| *c)
        .unwrap_or(CAT_AUTRES)
}
