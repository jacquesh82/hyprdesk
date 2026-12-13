use crate::model::{Entry, Kind, Place, Sort, display_name, sort};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};

pub type Cancel = std::sync::Arc<AtomicBool>;

pub fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
    } else {
        Ok(())
    }
}

pub fn classify(path: &Path, metadata: &fs::Metadata) -> Kind {
    if metadata.is_dir() {
        return Kind::Directory;
    }
    let link = metadata.is_symlink();
    if link && fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return Kind::Directory;
    }
    if !metadata.is_file() && !link {
        return Kind::Special;
    }
    kind_of_name(path)
}

/// Le genre d'un fichier d'après son extension (membres d'une archive
/// compris, MLG-592).
pub fn kind_of_name(path: &Path) -> Kind {
    let extension = path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" => Kind::Image,
        "txt" | "md" | "json" | "yaml" | "yml" | "toml" | "rs" | "py" | "c" | "h" | "cpp"
        | "js" | "ts" | "html" | "css" | "lua" | "log" | "sh" | "xml" | "ini" | "csv" => Kind::Text,
        "pdf" => Kind::Pdf,
        "mp4" | "mkv" | "webm" | "mp3" | "flac" | "ogg" | "wav" | "mov" => Kind::Media,
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => Kind::Archive,
        _ => Kind::File,
    }
}

pub fn entry(path: PathBuf) -> io::Result<Entry> {
    let metadata = fs::symlink_metadata(&path)?;
    Ok(Entry {
        kind: classify(&path, &metadata),
        label: display_name(&path),
        name: path.file_name().unwrap_or(path.as_os_str()).to_os_string(),
        path,
        link: metadata.is_symlink(),
        size: metadata.len(),
        modified: metadata.modified().ok(),
        mode: metadata.mode(),
        uid: metadata.uid(),
        gid: metadata.gid(),
        trash: None,
    })
}

#[derive(Debug, Clone)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub partial: bool,
}

pub struct TagSearch {
    pub db: PathBuf,
    pub tags: Vec<crate::metadata::Tag>,
}

pub fn list(
    place: &Place,
    hidden: bool,
    order: Sort,
    descending: bool,
    cancel: &AtomicBool,
    tags: Option<&TagSearch>,
) -> Result<Listing, String> {
    let mut listing = match place {
        Place::Local(path) => {
            let mut entries = Vec::new();
            let mut partial = false;
            for child in fs::read_dir(path).map_err(|e| format!("{} · {e}", path.display()))? {
                cancelled(cancel).map_err(|e| e.to_string())?;
                match child {
                    Ok(child) if hidden || !is_hidden(&child.file_name()) => {
                        match entry(child.path()) {
                            Ok(value) => entries.push(value),
                            Err(e) if e.kind() != io::ErrorKind::NotFound => partial = true,
                            Err(_) => {}
                        }
                    }
                    Err(_) => partial = true,
                    _ => {}
                }
            }
            Listing { entries, partial }
        }
        Place::Trash => list_trash()?,
        Place::Search { root, query, .. } => search(root, query, hidden, cancel, tags)?,
    };
    cancelled(cancel).map_err(|e| e.to_string())?;
    sort(&mut listing.entries, order, descending);
    Ok(listing)
}

pub fn filter_index(
    answer: crate::plugins::IndexHits,
    root: &Path,
    hidden: bool,
    order: Sort,
    descending: bool,
    cancel: &AtomicBool,
) -> Result<Listing, String> {
    let mut entries = Vec::new();
    let mut paths = BTreeSet::new();
    // Use the canonical search root so a folder opened through a symbolic link can match the index.
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    for path in answer.paths {
        cancelled(cancel).map_err(|e| e.to_string())?;
        let Ok(relative) = path.strip_prefix(&root) else {
            continue;
        };
        if relative.as_os_str().is_empty()
            || relative.components().any(|part| {
                let name = part.as_os_str();
                matches!(part, std::path::Component::ParentDir)
                    || sensitive(name)
                    || (!hidden && is_hidden(name))
            })
            || !paths.insert(path.clone())
        {
            continue;
        }
        if let Ok(value) = entry(path) {
            entries.push(value);
        }
    }
    sort(&mut entries, order, descending);
    Ok(Listing {
        entries,
        partial: answer.partial,
    })
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".")
}

pub fn trash_data_path(item: &trash::TrashItem) -> Option<PathBuf> {
    let info = Path::new(&item.id);
    let parent = info
        .parent()
        .filter(|p| p.file_name() == Some(OsStr::new("info")))?;
    let stem = info.file_stem()?;
    (info.is_absolute() && info.extension() == Some(OsStr::new("trashinfo")))
        .then(|| parent.parent().map(|p| p.join("files").join(stem)))
        .flatten()
}

fn list_trash() -> Result<Listing, String> {
    let mut partial = false;
    let entries = trash::os_limited::list()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|item| {
            let Some(mut value) = trash_data_path(&item).and_then(|p| entry(p).ok()) else {
                partial = true;
                return None;
            };
            value.label = display_name(&item.original_path());
            value.name = item.name.clone();
            value.trash = Some(item);
            Some(value)
        })
        .collect();
    Ok(Listing { entries, partial })
}

#[derive(Debug)]
struct Query(Vec<Vec<(bool, Criterion)>>);

#[derive(Debug)]
enum Criterion {
    Name(String),
    Extension(String),
    Type(String),
    Path(String),
    Content(String),
    TagName(String),
    TagId(String),
    Size(bool, u64),
    Modified(Duration),
}

impl Query {
    fn parse(query: &str) -> Result<Self, String> {
        let mut tokens = Vec::new();
        let mut token = String::new();
        let mut quoted = false;
        for character in query.chars() {
            match character {
                '"' => quoted = !quoted,
                c if c.is_whitespace() && !quoted => {
                    if !token.is_empty() {
                        tokens.push(std::mem::take(&mut token));
                    }
                }
                c => token.push(c),
            }
        }
        if quoted {
            return Err("Unclosed quote / Guillemets non fermés".into());
        }
        if !token.is_empty() {
            tokens.push(token);
        }
        let mut groups = vec![Vec::new()];
        let mut negate = false;
        for token in tokens {
            match token.as_str() {
                "OR" if !negate && groups.last().is_some_and(|group| !group.is_empty()) => {
                    groups.push(Vec::new())
                }
                "AND" if !negate && groups.last().is_some_and(|group| !group.is_empty()) => {}
                "NOT" => negate = !negate,
                "OR" | "AND" => {
                    return Err(format!("Invalid operator / Opérateur invalide · {token}"));
                }
                _ => {
                    let (key, value) = token.split_once(':').unwrap_or(("name", &token));
                    let value = value.to_lowercase();
                    let criterion = match key {
                        "name" => Criterion::Name(value),
                        "ext" => Criterion::Extension(value.trim_start_matches('.').into()),
                        "type" => Criterion::Type(value),
                        "path" => Criterion::Path(value),
                        "tag" => Criterion::TagName(value),
                        "tagid" => Criterion::TagId(value),
                        "content" if !value.is_empty() => Criterion::Content(value),
                        "size" => {
                            let larger = value.starts_with('>');
                            let number = value.trim_start_matches(['>', '<']);
                            let digits = number.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                            let units = match &number[digits.len()..] {
                                "" | "b" => 1,
                                "kb" | "kib" => 1024,
                                "mb" | "mib" => 1024 * 1024,
                                "gb" | "gib" => 1024 * 1024 * 1024,
                                _ => 0,
                            };
                            let size = digits
                                .parse::<u64>()
                                .ok()
                                .and_then(|n| n.checked_mul(units))
                                .filter(|_| units != 0)
                                .ok_or("Invalid size / Taille invalide")?;
                            Criterion::Size(larger, size)
                        }
                        "modified" => {
                            let days = match value.as_str() {
                                "today" => 1, "last-week" => 7, "last-month" => 30,
                                _ => return Err("Use today, last-week or last-month / Utiliser today, last-week ou last-month".into()),
                            };
                            Criterion::Modified(Duration::from_secs(days * 86400))
                        }
                        _ => return Err(format!("Unknown criterion / Critère inconnu · {key}")),
                    };
                    if let Some(group) = groups.last_mut() {
                        group.push((std::mem::take(&mut negate), criterion));
                    }
                }
            }
        }
        if negate || groups.last().is_none_or(Vec::is_empty) {
            return Err("Incomplete search / Recherche incomplète".into());
        }
        Ok(Self(groups))
    }

    fn needs_tags(&self) -> bool {
        self.0
            .iter()
            .flatten()
            .any(|(_, rule)| matches!(rule, Criterion::TagName(_) | Criterion::TagId(_)))
    }

    /// Chaque branche de la recherche exige un tag : seuls des fichiers
    /// étiquetés peuvent répondre, le registre suffit (MLG-560).
    fn requires_tag(&self) -> bool {
        self.0.iter().all(|group| {
            group.iter().any(|(negate, rule)| {
                !negate && matches!(rule, Criterion::TagName(_) | Criterion::TagId(_))
            })
        })
    }

    fn matches(&self, item: &Entry, ids: &[String], tags: &[crate::metadata::Tag]) -> bool {
        self.0.iter().any(|group| {
            group.iter().all(|(negate, condition)| {
                *negate
                    != match condition {
                        Criterion::Name(needle) => {
                            item.name.to_string_lossy().to_lowercase().contains(needle)
                        }
                        Criterion::Extension(ext) => item
                            .path
                            .extension()
                            .and_then(OsStr::to_str)
                            .is_some_and(|extension| extension.eq_ignore_ascii_case(ext)),
                        Criterion::Type(kind) => {
                            let category = match item.kind {
                                Kind::Directory => "directory",
                                Kind::Image => "image",
                                Kind::Text => "text",
                                Kind::Pdf => "pdf",
                                Kind::Media => "media",
                                Kind::Archive => "archive",
                                Kind::File => "file",
                                Kind::Special => "special",
                            };
                            kind == category || (kind == "folder" && item.is_dir())
                        }
                        Criterion::TagId(id) => ids.contains(id),
                        Criterion::TagName(name) => tags
                            .iter()
                            .any(|tag| tag.name.to_lowercase() == *name && ids.contains(&tag.id)),
                        Criterion::Path(needle) => {
                            item.path.to_string_lossy().to_lowercase().contains(needle)
                        }
                        Criterion::Size(larger, size) => {
                            if *larger {
                                item.size > *size
                            } else {
                                item.size < *size
                            }
                        }
                        Criterion::Modified(age) => item.modified.is_some_and(|when| {
                            SystemTime::now()
                                .duration_since(when)
                                .is_ok_and(|elapsed| elapsed <= *age)
                        }),
                        Criterion::Content(needle) => {
                            !item.link
                                && item.kind == Kind::Text
                                && !item.path.components().any(|c| sensitive(c.as_os_str()))
                                && crate::preview::read_text(&item.path, 256 * 1024)
                                    .ok()
                                    .flatten()
                                    .is_some_and(|text| text.to_lowercase().contains(needle))
                        }
                    }
            })
        })
    }
}

fn sensitive(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".git"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".cache"
            | ".mozilla"
            | ".kube"
            | "node_modules"
            | "secrets"
            | "credentials"
            | "id_rsa"
            | "id_ed25519"
    ) || name.starts_with(".env")
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

fn search(
    root: &Path,
    query: &str,
    hidden: bool,
    cancel: &AtomicBool,
    tags: Option<&TagSearch>,
) -> Result<Listing, String> {
    let query = Query::parse(query)?;
    let store = tags
        .filter(|_| query.needs_tags())
        .map(|tags| crate::metadata::Store::open(&tags.db, false))
        .transpose()?;
    let definitions = tags.map(|tags| tags.tags.as_slice()).unwrap_or_default();
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    if ["/proc", "/sys", "/dev", "/run"]
        .iter()
        .any(|p| root.starts_with(p))
    {
        return Err(
            "Search unavailable on system volumes / Recherche indisponible sur les volumes système"
                .into(),
        );
    }
    if query.requires_tag() {
        let Some(store) = store.as_ref().filter(|store| store.is_open()) else {
            // Pas de base : rien n'a jamais été étiqueté.
            return Ok(Listing {
                entries: Vec::new(),
                partial: false,
            });
        };
        if let Some(paths) = store.tagged_under(&root) {
            let mut entries = Vec::new();
            for path in paths {
                cancelled(cancel).map_err(|e| e.to_string())?;
                let skipped = path.strip_prefix(&root).is_ok_and(|relative| {
                    relative.components().any(|part| {
                        let name = part.as_os_str();
                        (!hidden && is_hidden(name)) || sensitive(name)
                    })
                });
                if skipped {
                    continue;
                }
                let item = match entry(path.clone()) {
                    Ok(item) => item,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        store.forget(&path);
                        continue;
                    }
                    Err(_) => continue,
                };
                let Ok(ids) = store.get(&item.path) else {
                    continue;
                };
                if ids.is_empty() {
                    store.forget(&path);
                } else if query.matches(&item, &ids, definitions) {
                    entries.push(item);
                }
            }
            return Ok(Listing {
                entries,
                partial: false,
            });
        }
    }
    // Le parcours qui remplit le registre des tags (une fois par racine)
    // va jusqu'au bout : un tag manqué ici ne serait plus jamais trouvé.
    let limit = if store.is_some() { 5_000_000 } else { 500_000 };
    let device = fs::metadata(&root).map_err(|e| e.to_string())?.dev();
    let mut stack = vec![fs::read_dir(&root).map_err(|e| e.to_string())?];
    let mut entries = Vec::new();
    let mut partial = false;
    let mut scanned = 0;
    while let Some(children) = stack.last_mut() {
        cancelled(cancel).map_err(|e| e.to_string())?;
        let Some(child) = children.next() else {
            stack.pop();
            continue;
        };
        scanned += 1;
        if scanned > limit || entries.len() == 10_000 {
            partial = true;
            break;
        }
        let Ok(child) = child else {
            partial = true;
            continue;
        };
        if (!hidden && is_hidden(&child.file_name())) || sensitive(&child.file_name()) {
            continue;
        }
        let Ok(item) = entry(child.path()) else {
            partial = true;
            continue;
        };
        if item.is_dir()
            && !item.link
            && stack.len() < 64
            && fs::symlink_metadata(&item.path).is_ok_and(|m| m.dev() == device)
        {
            match fs::read_dir(&item.path) {
                Ok(children) => stack.push(children),
                Err(_) => partial = true,
            }
        }
        let ids = store
            .as_ref()
            .and_then(|store| store.get(&item.path).ok())
            .unwrap_or_default();
        if !ids.is_empty()
            && let Some(store) = &store
        {
            store.remember(&item.path);
        }
        if query.matches(&item, &ids, definitions) {
            entries.push(item);
        }
    }
    // Parcours mené jusqu'au bout : les recherches par tag sous cette
    // racine liront désormais le registre.
    if let Some(store) = &store {
        store.mark_scanned(&root);
    }
    Ok(Listing { entries, partial })
}

pub fn mounts() -> Vec<PathBuf> {
    let Ok(mounts) = fs::read("/proc/self/mountinfo") else {
        return Vec::new();
    };
    let mut result = BTreeSet::new();
    for line in mounts.split(|b| *b == b'\n') {
        let mut fields = line.split(|b| *b == b' ');
        let Some(raw) = fields.nth(4) else { continue };
        let Some(kind) = fields.skip_while(|f| *f != b"-").nth(1) else {
            continue;
        };
        let Some(source) = line.split(|b| *b == b' ').skip_while(|f| *f != b"-").nth(2) else {
            continue;
        };
        let mount = PathBuf::from(OsString::from_vec(unescape_mount(raw)));
        if !system_mount(&mount)
            && (source.starts_with(b"/dev/")
                || matches!(
                    kind,
                    b"cifs" | b"nfs" | b"nfs4" | b"fuse.sshfs" | b"fuse.gvfsd-fuse"
                )
                || mount.starts_with("/media")
                || mount.starts_with("/run/media")
                || mount.starts_with("/mnt"))
        {
            result.insert(mount);
        }
    }
    result.into_iter().collect()
}

/// Mount points that belong to the system (root, its subvolumes, /home, /boot…),
/// which a file manager lists under « File system », never as volumes of their own.
fn system_mount(path: &Path) -> bool {
    const SYSTEM: [&str; 12] = [
        "/boot",
        "/efi",
        "/usr",
        "/var",
        "/opt",
        "/srv",
        "/root",
        "/tmp",
        "/nix",
        "/gnu",
        "/swap",
        "/.snapshots",
    ];
    path == Path::new("/")
        || path == Path::new("/home")
        || SYSTEM.iter().any(|root| path.starts_with(root))
}

fn unescape_mount(raw: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::new();
    let mut index = 0;
    while index < raw.len() {
        if raw[index] == b'\\'
            && let Some(octal) = raw.get(index + 1..index + 4)
            && let Ok(octal) = std::str::from_utf8(octal)
            && let Ok(byte) = u8::from_str_radix(octal, 8)
        {
            decoded.push(byte);
            index += 4;
        } else {
            decoded.push(raw[index]);
            index += 1;
        }
    }
    decoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_mount_points_are_not_volumes() {
        for path in [
            "/",
            "/home",
            "/boot",
            "/var/log",
            "/var/cache/pacman/pkg",
            "/.snapshots",
        ] {
            assert!(system_mount(Path::new(path)), "{path}");
        }
        for path in [
            "/run/media/jacques/EXTERN16T",
            "/mnt/data",
            "/data",
            "/home/jacques/disque",
            "/variable",
        ] {
            assert!(!system_mount(Path::new(path)), "{path}");
        }
    }
}
