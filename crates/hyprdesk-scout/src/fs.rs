use crate::model::{Entry, Kind, Place, Sort, display_name, sort};
use hyprdesk_files::search::{Criterion, Query, sensitive};
use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

/// Ce qui commande une tâche de fond : l'arrêt, et la pause que respectent
/// les copies, les déplacements et les archives.
#[derive(Debug, Default)]
pub struct Signal {
    cancel: AtomicBool,
    paused: AtomicBool,
}

impl Signal {
    pub fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }
}

/// L'arrêt seul, pour ce qui ne se met pas en pause.
impl std::ops::Deref for Signal {
    type Target = AtomicBool;

    fn deref(&self) -> &AtomicBool {
        &self.cancel
    }
}

pub type Cancel = std::sync::Arc<Signal>;

/// Attend la fin d'une pause ; l'arrêt passe avant elle.
pub fn checkpoint(signal: &Signal) -> io::Result<()> {
    while signal.paused() {
        cancelled(signal)?;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    cancelled(signal)
}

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
    // La table est partagée avec HyprNote (`type:` de la recherche).
    match hyprdesk_files::search::category(path) {
        "image" => Kind::Image,
        "text" => Kind::Text,
        "pdf" => Kind::Pdf,
        "media" => Kind::Media,
        "archive" => Kind::Archive,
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

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub partial: bool,
    /// Première réponse (l'index) : le parcours du disque continue, une
    /// autre liste suivra.
    pub more: bool,
    /// Le disque a été parcouru.
    pub live: bool,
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
            Listing {
                entries,
                partial,
                ..Default::default()
            }
        }
        Place::Trash => list_trash()?,
        Place::Recent => list_recent(cancel)?,
        Place::Search { root, query, .. } => match path_fragment(query) {
            Some(fragment) => {
                let found = find_path(root, &fragment, hidden, cancel)?;
                // Rien sous le dossier ouvert : tout le dossier personnel,
                // même cherché depuis « / » (que le parcours n'a pas vu s'il
                // est sur un autre volume).
                let canonical = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                match std::env::var_os("HOME").map(PathBuf::from) {
                    Some(home)
                        if found.entries.is_empty()
                            && !fragment.starts_with("~/")
                            && !fragment.starts_with("./")
                            && canonical(&home) != canonical(root) =>
                    {
                        find_path(&home, &fragment, hidden, cancel)?
                    }
                    _ => found,
                }
            }
            None => search(root, query, hidden, cancel, tags)?,
        },
    };
    cancelled(cancel).map_err(|e| e.to_string())?;
    // Les récents gardent leur ordre (du plus récent au plus ancien), un
    // bout de chemin le sien (du moins profond au plus profond).
    let ordered = match place {
        Place::Recent => true,
        Place::Search { query, .. } => path_fragment(query).is_some(),
        _ => false,
    };
    if !ordered {
        sort(&mut listing.entries, order, descending);
    }
    Ok(listing)
}

/// Dossier de données de l'utilisateur (`$XDG_DATA_HOME`, sinon
/// `~/.local/share`), où sont les listes de fichiers récents.
pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// Les fichiers récents qui existent encore (MLG-600).
fn list_recent(cancel: &AtomicBool) -> Result<Listing, String> {
    let Some(data) = data_home() else {
        return Ok(Listing {
            entries: Vec::new(),
            partial: false,
            ..Default::default()
        });
    };
    let mut entries = Vec::new();
    for path in hyprdesk_files::recent::list(&data, 200) {
        cancelled(cancel).map_err(|e| e.to_string())?;
        if let Ok(value) = entry(path) {
            entries.push(value);
        }
    }
    Ok(Listing {
        entries,
        partial: false,
        ..Default::default()
    })
}

/// Un bout de chemin tapé dans la recherche (`prod/lora/madison/modeles/`) :
/// une requête avec une barre oblique, sans critère (`clé:valeur`) ni
/// opérateur ; les guillemets qui l'entourent sont ôtés.
pub fn path_fragment(query: &str) -> Option<String> {
    let q = query.trim();
    let q = q
        .strip_prefix('"')
        .and_then(|q| q.strip_suffix('"'))
        .unwrap_or(q);
    let operator = q
        .split_whitespace()
        .any(|word| matches!(word, "AND" | "OR" | "NOT"));
    (q.contains('/') && !q.contains(':') && !q.contains('"') && !operator).then(|| q.to_owned())
}

/// Un bout de chemin ancré : depuis `/`, `~/` ou le dossier de la recherche
/// (`./`).
pub fn anchored(fragment: &str) -> bool {
    fragment.starts_with('/') || fragment.starts_with("~/") || fragment.starts_with("./")
}

/// `path` répond au bout de chemin `fragment` (non ancré), casse ignorée :
/// fini par `/`, le dossier qui finit ainsi ; sinon un élément dont le nom
/// contient le dernier morceau, dans un dossier qui finit par le reste.
pub fn matches_fragment(path: &Path, fragment: &str) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    let fragment = fragment.to_lowercase();
    if let Some(dir) = fragment.strip_suffix('/') {
        let dir = dir.trim_end_matches('/');
        return path.ends_with(&format!("/{dir}"));
    }
    let (head, last) = fragment.rsplit_once('/').unwrap_or(("", &fragment));
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
    name.contains(last) && (head.is_empty() || parent.ends_with(&format!("/{head}")))
}

/// `dir/name`, et sinon l'enfant de `dir` de même nom à la casse près.
fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if fs::symlink_metadata(&exact).is_ok() {
        return Some(exact);
    }
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|child| child.file_name().to_string_lossy().to_lowercase() == name.to_lowercase())
        .map(|child| child.path())
}

/// Les éléments qui répondent au bout de chemin `fragment` sous `root`
/// (MLG-601) : chaque dossier dont un enfant porte le premier nom du bout
/// est essayé, le reste du chemin suivi directement. Un bout fini par `/`
/// désigne le dossier ; sinon le dernier nom est le début (ou un morceau)
/// des noms cherchés. Parcours en largeur des seuls dossiers : les
/// réponses les moins profondes d'abord. Un bout absolu (`/`, `~/`) est
/// suivi depuis la racine du système ou le dossier personnel.
pub fn find_path(
    root: &Path,
    fragment: &str,
    hidden: bool,
    cancel: &AtomicBool,
) -> Result<Listing, String> {
    let directory = fragment.ends_with('/');
    let mut names: Vec<&str> = fragment
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let last = if directory { None } else { names.pop() };
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    // Le chemin `head` suivi depuis `base`, puis le dernier nom.
    let mut follow = |entries: &mut Vec<Entry>, base: PathBuf, head: &[&str]| {
        let mut path = base;
        for name in head {
            match child_ci(&path, name) {
                Some(next) => path = next,
                None => return,
            }
        }
        match last {
            None => {
                if path.is_dir()
                    && seen.insert(path.clone())
                    && let Ok(item) = entry(path)
                {
                    entries.push(item);
                }
            }
            Some(last) => {
                let wanted = last.to_lowercase();
                let Ok(children) = fs::read_dir(&path) else {
                    return;
                };
                let mut found: Vec<PathBuf> = children
                    .flatten()
                    .filter(|child| {
                        let name = child.file_name().to_string_lossy().to_lowercase();
                        name.contains(&wanted) && (hidden || !name.starts_with('.'))
                    })
                    .map(|child| child.path())
                    .collect();
                // Les noms qui commencent par le morceau tapé d'abord.
                found.sort_by_key(|p| {
                    !p.file_name()
                        .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with(&wanted))
                });
                for path in found {
                    if seen.insert(path.clone())
                        && let Ok(item) = entry(path)
                    {
                        entries.push(item);
                    }
                }
            }
        }
    };
    // Ancré : depuis la racine du système, le dossier personnel ou celui
    // de la recherche.
    let anchor = if fragment.starts_with('/') {
        Some(PathBuf::from("/"))
    } else if fragment.starts_with("~/") {
        Some(std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME")?)
    } else if fragment.starts_with("./") {
        Some(root.to_path_buf())
    } else {
        None
    };
    if let Some(base) = anchor {
        let from_root = fragment.starts_with('/');
        names.retain(|name| *name != "~");
        follow(&mut entries, base, &names);
        // « /Stripcast.web/ » : le « / » du début délimite souvent un nom
        // plutôt qu'il ne désigne la racine ; sans rien à la racine, le
        // bout est cherché partout.
        if !entries.is_empty() || !from_root {
            return Ok(Listing {
                entries,
                partial: false,
                ..Default::default()
            });
        }
    }
    let Some(first) = names.first() else {
        return Ok(Listing {
            entries,
            partial: false,
            ..Default::default()
        });
    };
    let first = first.to_lowercase();
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let device = fs::metadata(&root).map_err(|e| e.to_string())?.dev();
    // Dossiers de dépendances et de construction, immenses et presque
    // jamais visés : sautés, sauf si le bout de chemin les nomme.
    let skipped = |name: &str| {
        matches!(
            name,
            "node_modules" | "target" | "__pycache__" | "site-packages" | "venv"
        ) && !names.iter().any(|n| n.eq_ignore_ascii_case(name))
    };
    // Le parcours reste sur le volume de départ (ni disques externes, ni
    // réseau, ni instantanés), sauf vers /home et le dossier personnel,
    // souvent des sous-volumes à part (btrfs) : depuis « / », ils comptent.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let crossable = |path: &Path| path == Path::new("/home") || home.as_deref() == Some(path);
    let mut queue = std::collections::VecDeque::from([(root, 0usize)]);
    let mut visited = 0usize;
    let mut partial = false;
    // Profondeur des premières réponses : deux niveaux de plus sont vus,
    // puis le parcours s'arrête (les moins profondes suffisent).
    let mut found_at: Option<usize> = None;
    while let Some((dir, depth)) = queue.pop_front() {
        cancelled(cancel).map_err(|e| e.to_string())?;
        visited += 1;
        if visited > 2_000_000 || entries.len() >= 2_000 {
            partial = true;
            break;
        }
        if found_at.is_some_and(|at| depth > at + 2) {
            break;
        }
        let Ok(children) = fs::read_dir(&dir) else {
            continue;
        };
        let mut matched = false;
        for child in children.flatten() {
            let name = child.file_name();
            if sensitive(&name) || (!hidden && is_hidden(&name)) {
                continue;
            }
            let lower = name.to_string_lossy().to_lowercase();
            if !matched && lower == first {
                matched = true;
            }
            if child.file_type().is_ok_and(|t| t.is_dir())
                && !skipped(&lower)
                && child
                    .metadata()
                    .is_ok_and(|m| m.dev() == device || crossable(&child.path()))
            {
                queue.push_back((child.path(), depth + 1));
            }
        }
        if matched {
            let before = entries.len();
            follow(&mut entries, dir, &names);
            if entries.len() > before && found_at.is_none() {
                found_at = Some(depth);
            }
        }
    }
    Ok(Listing {
        entries,
        partial,
        ..Default::default()
    })
}

/// Mot à demander à l'index pour `query` : le plus long de ses noms. `None`
/// si l'index ne peut pas répondre (`OR`, tags, recherche sans nom).
pub fn index_needle(query: &str) -> Option<String> {
    let query = Query::parse(query).ok()?;
    if query.needs_tags() {
        return None;
    }
    query
        .names()
        .into_iter()
        .max_by_key(|name| name.len())
        .map(str::to_owned)
}

/// Trie les réponses de l'index : celles qui existent et répondent à la
/// recherche, et les chemins qui n'existent plus (déplacés, renommés).
pub fn split_index(
    answer: crate::plugins::IndexHits,
    root: &Path,
    query: Option<&str>,
    hidden: bool,
    order: Sort,
    descending: bool,
    cancel: &AtomicBool,
) -> Result<(Listing, Vec<PathBuf>), String> {
    let query = query.map(Query::parse).transpose()?;
    let mut entries = Vec::new();
    let mut stale = Vec::new();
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
        match entry(path.clone()) {
            Ok(item) => {
                if query
                    .as_ref()
                    .is_none_or(|query| query_matches(query, &item, &[], &[]))
                {
                    entries.push(item);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                stale.push(path);
            }
            Err(_) => {}
        }
    }
    sort(&mut entries, order, descending);
    Ok((
        Listing {
            entries,
            partial: answer.partial,
            ..Default::default()
        },
        stale,
    ))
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
    Ok(Listing {
        entries,
        partial,
        ..Default::default()
    })
}

/// Un élément répond-il à la recherche (langage partagé avec HyprNote,
/// `hyprdesk_files::search`) ?
fn query_matches(
    query: &Query,
    item: &Entry,
    ids: &[String],
    tags: &[crate::metadata::Tag],
) -> bool {
    query.matches(|condition| match condition {
        Criterion::Name(needle) => item.name.to_string_lossy().to_lowercase().contains(needle),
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
        Criterion::Path(needle) => item.path.to_string_lossy().to_lowercase().contains(needle),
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
    })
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
    let root = searchable(root)?;
    if query.requires_tag() {
        let Some(store) = store.as_ref().filter(|store| store.is_open()) else {
            // Pas de base : rien n'a jamais été étiqueté.
            return Ok(Listing {
                entries: Vec::new(),
                partial: false,
                ..Default::default()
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
                } else if query_matches(&query, &item, &ids, definitions) {
                    entries.push(item);
                }
            }
            return Ok(Listing {
                entries,
                partial: false,
                ..Default::default()
            });
        }
    }
    let mut walk = Walk::new(&root, &query, hidden, cancel)?;
    walk.store = store.as_ref();
    walk.definitions = definitions;
    walk.tree(&root)?;
    // Parcours mené jusqu'au bout : les recherches par tag sous cette
    // racine liront désormais le registre.
    if !walk.stopped
        && let Some(store) = &store
    {
        store.mark_scanned(&root);
    }
    Ok(walk.listing())
}

/// Cherche sur le disque ce que l'index a perdu : depuis le plus proche
/// dossier encore présent de chaque ancien chemin (`stale`), puis en
/// remontant d'un niveau à la fois jusqu'à `root`, sans relire un dossier
/// déjà vu. S'arrête au premier niveau qui trouve quelque chose de nouveau
/// (`known` : déjà donné par l'index). Sans ancien chemin, `root` entier.
pub fn search_from(
    root: &Path,
    query: &str,
    stale: &[PathBuf],
    known: Vec<Entry>,
    hidden: bool,
    cancel: &AtomicBool,
) -> Result<Listing, String> {
    let query = Query::parse(query)?;
    let root = searchable(root)?;
    let mut walk = Walk::new(&root, &query, hidden, cancel)?;
    walk.known = known.iter().map(|item| item.path.clone()).collect();
    let mut level: BTreeSet<PathBuf> = stale
        .iter()
        .filter_map(|path| {
            path.ancestors()
                .skip(1)
                .take_while(|dir| dir.starts_with(&root))
                .find(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()))
        })
        .map(Path::to_path_buf)
        .collect();
    if level.is_empty() {
        level.insert(root.clone());
    }
    while !level.is_empty() {
        for dir in &level {
            walk.tree(dir)?;
        }
        if walk.stopped || !walk.entries.is_empty() {
            break;
        }
        level = level
            .iter()
            .filter(|dir| **dir != root)
            .filter_map(|dir| dir.parent())
            .map(Path::to_path_buf)
            .collect();
    }
    let mut listing = walk.listing();
    listing.entries.extend(known);
    Ok(listing)
}

/// La racine d'une recherche sur le disque, refusée dans les volumes système.
fn searchable(root: &Path) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    if ["/proc", "/sys", "/dev", "/run"]
        .iter()
        .any(|p| root.starts_with(p))
        && !root.starts_with("/run/media")
    {
        return Err(
            "Search unavailable on system volumes / Recherche indisponible sur les volumes système"
                .into(),
        );
    }
    Ok(root)
}

/// Éléments lus au plus par une recherche sur le disque.
const WALK_LIMIT: usize = 5_000_000;
const WALK_FOUND: usize = 10_000;

/// Parcours du disque en largeur : les éléments les moins profonds d'abord,
/// un immense dossier n'épuise plus la limite avant ses voisins. Chaque
/// dossier n'est lu qu'une fois, même entre plusieurs [`Walk::tree`].
struct Walk<'a> {
    query: &'a Query,
    names: Vec<&'a str>,
    hidden: bool,
    cancel: &'a AtomicBool,
    store: Option<&'a crate::metadata::Store>,
    definitions: &'a [crate::metadata::Tag],
    /// Volume de la racine ; les autres ne sont pas parcourus.
    device: u64,
    limit: usize,
    /// Dossiers déjà lus (volume, inode).
    visited: HashSet<(u64, u64)>,
    known: HashSet<PathBuf>,
    scanned: usize,
    entries: Vec<Entry>,
    partial: bool,
    /// Arrêté par une limite avant la fin.
    stopped: bool,
}

impl<'a> Walk<'a> {
    fn new(
        root: &Path,
        query: &'a Query,
        hidden: bool,
        cancel: &'a AtomicBool,
    ) -> Result<Self, String> {
        Ok(Self {
            query,
            names: query.names(),
            hidden,
            cancel,
            store: None,
            definitions: &[],
            device: fs::metadata(root).map_err(|e| e.to_string())?.dev(),
            limit: WALK_LIMIT,
            visited: HashSet::new(),
            known: HashSet::new(),
            scanned: 0,
            entries: Vec::new(),
            partial: false,
            stopped: false,
        })
    }

    fn listing(self) -> Listing {
        Listing {
            entries: self.entries,
            partial: self.partial,
            live: true,
            ..Default::default()
        }
    }

    /// Lit `start` et tout ce qu'il contient, sauf les dossiers déjà lus.
    fn tree(&mut self, start: &Path) -> Result<(), String> {
        // Le départ peut être sur un autre volume que la racine (l'ancien
        // chemin d'un disque monté dessous).
        let device = fs::metadata(start).map_or(self.device, |m| m.dev());
        let mut queue = VecDeque::from([start.to_path_buf()]);
        while let Some(dir) = queue.pop_front() {
            cancelled(self.cancel).map_err(|e| e.to_string())?;
            if self.stopped {
                return Ok(());
            }
            let Ok(metadata) = fs::symlink_metadata(&dir) else {
                continue;
            };
            if ![self.device, device].contains(&metadata.dev())
                || !self.visited.insert((metadata.dev(), metadata.ino()))
            {
                continue;
            }
            let Ok(children) = fs::read_dir(&dir) else {
                self.partial = true;
                continue;
            };
            for child in children {
                cancelled(self.cancel).map_err(|e| e.to_string())?;
                self.scanned += 1;
                if self.scanned > self.limit || self.entries.len() >= WALK_FOUND {
                    self.partial = true;
                    self.stopped = true;
                    return Ok(());
                }
                let Ok(child) = child else {
                    self.partial = true;
                    continue;
                };
                let name = child.file_name();
                if (!self.hidden && is_hidden(&name)) || sensitive(&name) {
                    continue;
                }
                // Un lien vers un dossier n'est pas suivi.
                if child.file_type().is_ok_and(|kind| kind.is_dir()) {
                    queue.push_back(child.path());
                }
                self.judge(&name, child.path());
            }
        }
        Ok(())
    }

    fn judge(&mut self, name: &OsStr, path: PathBuf) {
        // Le nom suffit à écarter presque tout, sans lire l'élément. Le
        // registre des tags, lui, veut voir chaque élément.
        if self.store.is_none() && !self.names.is_empty() {
            let name = name.to_string_lossy().to_lowercase();
            if !self.names.iter().all(|needle| name.contains(needle)) {
                return;
            }
        }
        if self.known.contains(&path) {
            return;
        }
        let Ok(item) = entry(path) else {
            self.partial = true;
            return;
        };
        let ids = self
            .store
            .and_then(|store| store.get(&item.path).ok())
            .unwrap_or_default();
        if !ids.is_empty()
            && let Some(store) = self.store
        {
            store.remember(&item.path);
        }
        if query_matches(self.query, &item, &ids, self.definitions) {
            self.entries.push(item);
        }
    }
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
    fn bout_de_chemin() {
        assert_eq!(path_fragment(" prod/lora/ "), Some("prod/lora/".into()));
        assert_eq!(path_fragment("\"mes docs/x\""), Some("mes docs/x".into()));
        assert_eq!(path_fragment("madison"), None);
        assert_eq!(path_fragment("path:a/b"), None);
        assert_eq!(path_fragment("a/b OR c"), None);
        let p = Path::new("/home/j/x/Prod/lora/madison/modeles");
        assert!(matches_fragment(p, "prod/lora/madison/modeles/"));
        assert!(matches_fragment(p, "madison/mod"));
        assert!(!matches_fragment(p, "lora/mod"));
        assert!(!matches_fragment(Path::new("/a/modeles/b"), "modeles/"));
        assert!(anchored("~/x/") && !anchored("x/y"));

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for d in [
            "x/prod/lora/madison/modeles",
            "y/z/Prod/lora/madison/modeles",
            "prod/autre",
        ] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("x/prod/lora/madison/modeles.txt"), "").unwrap();
        let stop = AtomicBool::new(false);
        let found = |q: &str| -> Vec<PathBuf> {
            find_path(root, q, false, &stop)
                .unwrap()
                .entries
                .into_iter()
                .map(|e| {
                    e.path
                        .strip_prefix(root.canonicalize().unwrap())
                        .unwrap()
                        .to_path_buf()
                })
                .collect()
        };
        // Dossier : les deux, le moins profond d'abord, casse ignorée.
        assert_eq!(
            found("prod/lora/madison/modeles/"),
            vec![
                PathBuf::from("x/prod/lora/madison/modeles"),
                PathBuf::from("y/z/Prod/lora/madison/modeles")
            ]
        );
        // Dernier nom commencé : dossier et fichier.
        assert_eq!(found("lora/madison/mod").len(), 3);
        assert_eq!(found("./prod/autre/"), vec![PathBuf::from("prod/autre")]);
        // Un « / » en tête qui ne mène à rien depuis la racine : partout.
        assert_eq!(found("/Prod/lora/madison/modeles/").len(), 2);
        // Un lien symbolique vers un dossier se trouve comme un dossier.
        fs::create_dir_all(root.join("apps/strip.info")).unwrap();
        fs::create_dir_all(root.join("perso")).unwrap();
        std::os::unix::fs::symlink("../apps/strip.info", root.join("perso/Strip.web")).unwrap();
        for query in ["/Strip.web/", "strip.web/", "perso/strip"] {
            assert_eq!(
                found(query),
                vec![PathBuf::from("perso/Strip.web")],
                "{query}"
            );
        }
    }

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
