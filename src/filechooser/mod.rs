//! Dialogue de fichiers hyprdesk (MLG-380) : ce que l'implémentation
//! `org.freedesktop.impl.portal.FileChooser` de hyprdesk comprend et répond,
//! sans interface ni bus.
//!
//! Le portail `xdg-desktop-portal` relaie à l'implémentation choisie
//! (`file_dialog = "hyprdesk"`, MLG-368) les appels `OpenFile`, `SaveFile` et
//! `SaveFiles` des applications : `(handle, app_id, parent_window, title,
//! options)` → `(réponse, résultats)`. Ce module lit les options
//! ([`Request::parse`] : filtres, filtre de départ, `choices`, dossier, nom et
//! fichier de départ, choix multiple, dossier), bâtit les résultats
//! ([`results`] : `uris`, `choices`, `current_filter`), filtre et trie un
//! dossier ([`visible`]), comprend un chemin saisi ([`resolve_typed`],
//! [`complete`]), dit la cible d'un enregistrement et s'il écrase
//! ([`save_target`], [`save_many`]), et lit les emplacements de la barre
//! latérale : Récents ([`recent_files`], `recently-used.xbel`) et volumes
//! montés ([`mounts`], `/proc/self/mountinfo`). Il donne aussi le texte du
//! fichier `hyprdesk.portal` et du service D-Bus ([`portal_file`],
//! [`dbus_service`]).
//!
//! Le service D-Bus est dans [`bus`] (tenu par le socle `hyprdesk-portal`,
//! MLG-384) ; la carte, dans `ui/filechooser.rs`, montrée par le socle
//! lui-même (`portal_fichiers`, MLG-462).

pub mod bus;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use zbus::zvariant::{OwnedValue, Value};

/// Nom de l'implémentation de hyprdesk sur le bus de session.
pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprdesk";
/// Chemin de l'objet servi (celui que le portail appelle).
pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
/// Valeur de `file_dialog` et nom du fichier `<id>.portal`.
pub const PORTAL_ID: &str = "hyprdesk";
/// Récents montés au plus dans la barre latérale.
pub const RECENT_MAX: usize = 50;

/// Réponse du portail : choisi.
pub const RESPONSE_OK: u32 = 0;
/// Réponse du portail : annulé par l'utilisateur.
pub const RESPONSE_CANCELLED: u32 = 1;
/// Réponse du portail : autre fin (fermée par l'application, erreur).
pub const RESPONSE_OTHER: u32 = 2;

/// Méthode appelée par le portail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `OpenFile` : un ou plusieurs fichiers, ou un dossier.
    Open,
    /// `SaveFile` : un nom dans un dossier.
    Save,
    /// `SaveFiles` : un dossier où poser plusieurs fichiers nommés d'avance.
    SaveMany,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Open => "OpenFile",
            Method::Save => "SaveFile",
            Method::SaveMany => "SaveFiles",
        }
    }
}

/// Filtre sur le bus : `(sa(us))`.
pub type WireFilter = (String, Vec<(u32, String)>);
/// Option de la demande sur le bus : `(ssa(ss)s)`.
pub type WireChoice = (String, String, Vec<(String, String)>, String);

/// Règle d'un filtre : motif glob (`0`) ou type MIME (`1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    Glob(String),
    Mime(String),
}

/// Filtre nommé (« Images », « Documents PDF »…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    pub rules: Vec<Rule>,
}

impl Filter {
    /// Forme du bus : `(sa(us))`.
    pub fn from_wire((name, rules): WireFilter) -> Filter {
        Filter {
            name,
            rules: rules
                .into_iter()
                .filter_map(|(k, v)| match k {
                    0 => Some(Rule::Glob(v)),
                    1 => Some(Rule::Mime(v)),
                    _ => None,
                })
                .collect(),
        }
    }

    pub fn to_wire(&self) -> WireFilter {
        let rules = self
            .rules
            .iter()
            .map(|r| match r {
                Rule::Glob(g) => (0, g.clone()),
                Rule::Mime(m) => (1, m.clone()),
            })
            .collect();
        (self.name.clone(), rules)
    }

    /// Le fichier `name`, de type `mime`, passe le filtre. Un filtre sans
    /// règle laisse tout passer.
    pub fn accepts(&self, name: &str, mime: Option<&str>) -> bool {
        self.rules.is_empty()
            || self.rules.iter().any(|r| match r {
                Rule::Glob(g) => glob_match(g, name),
                Rule::Mime(m) => mime.is_some_and(|t| mime_match(m, t)),
            })
    }
}

/// Motif glob (`*`, `?`, `[abc]`, `[a-z]`, `[!x]`) contre un nom de fichier.
/// La casse ASCII est ignorée : `*.jpg` prend aussi `PHOTO.JPG`, comme les
/// dialogues de GTK 4 et de Qt.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let n: Vec<char> = name.chars().map(|c| c.to_ascii_lowercase()).collect();
    glob_at(&p, &n)
}

fn glob_at(p: &[char], n: &[char]) -> bool {
    match p.first() {
        None => n.is_empty(),
        Some('*') => (0..=n.len()).any(|i| glob_at(&p[1..], &n[i..])),
        Some('?') => !n.is_empty() && glob_at(&p[1..], &n[1..]),
        Some('[') => {
            let Some(c) = n.first() else {
                return false;
            };
            match class_match(&p[1..], *c) {
                Some((ok, used)) => ok && glob_at(&p[1 + used..], &n[1..]),
                // `[` sans `]` : un caractère comme un autre.
                None => *c == '[' && glob_at(&p[1..], &n[1..]),
            }
        }
        Some(c) => n.first() == Some(c) && glob_at(&p[1..], &n[1..]),
    }
}

/// Classe `[…]` (sans le `[`) : (le caractère y est, caractères lus avec `]`).
fn class_match(p: &[char], c: char) -> Option<(bool, usize)> {
    let mut i = 0;
    let negate = matches!(p.first(), Some('!') | Some('^'));
    if negate {
        i += 1;
    }
    let mut found = false;
    let start = i;
    while i < p.len() {
        if p[i] == ']' && i > start {
            return Some((found != negate, i + 1));
        }
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            if p[i] <= c && c <= p[i + 2] {
                found = true;
            }
            i += 3;
        } else {
            if p[i] == c {
                found = true;
            }
            i += 1;
        }
    }
    None
}

/// Type MIME d'une règle (`image/*`, `text/plain`) contre celui d'un fichier.
pub fn mime_match(rule: &str, mime: &str) -> bool {
    let rule = rule.trim().to_ascii_lowercase();
    let mime = mime.trim().to_ascii_lowercase();
    if rule == "*" || rule == "*/*" {
        return true;
    }
    match rule.strip_suffix("/*") {
        Some(major) => mime.split('/').next() == Some(major),
        None => rule == mime,
    }
}

/// Une option de la demande (`choices`) : liste déroulante, ou case à cocher
/// quand `options` est vide (valeur `"true"` / `"false"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub options: Vec<(String, String)>,
    pub value: String,
}

impl Choice {
    pub fn is_check(&self) -> bool {
        self.options.is_empty()
    }

    /// Forme du bus : `(ssa(ss)s)`. La valeur de départ inconnue de la liste
    /// devient la première option ; celle d'une case, `false` sauf `true`.
    pub fn from_wire((id, label, options, initial): WireChoice) -> Choice {
        let value = if options.is_empty() {
            if initial == "true" { "true" } else { "false" }.to_string()
        } else if options.iter().any(|(o, _)| *o == initial) {
            initial
        } else {
            options[0].0.clone()
        };
        Choice {
            id,
            label,
            options,
            value,
        }
    }
}

/// Ce qu'une application demande, lu des options du portail.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: Method,
    pub app_id: String,
    pub parent_window: String,
    pub title: String,
    /// Texte du bouton de validation (« _Ouvrir » : soulignés retirés).
    pub accept_label: Option<String>,
    pub modal: bool,
    /// Plusieurs fichiers à la fois (`OpenFile`).
    pub multiple: bool,
    /// Choisir un dossier (`OpenFile`).
    pub directory: bool,
    pub filters: Vec<Filter>,
    /// Filtre en place au départ : indice dans `filters`.
    pub current_filter: Option<usize>,
    pub choices: Vec<Choice>,
    /// Nom proposé (`SaveFile`).
    pub current_name: Option<String>,
    pub current_folder: Option<PathBuf>,
    /// Fichier déjà enregistré (`SaveFile`, « enregistrer sous »).
    pub current_file: Option<PathBuf>,
    /// Noms des fichiers à poser (`SaveFiles`).
    pub files: Vec<String>,
    /// Nom unique de l'application sur le bus, lu du `handle`
    /// ([`crate::portal_socle::appelant`]) ; `None` hors du bus (MLG-424).
    pub caller: Option<String>,
}

fn opt<T>(opts: &HashMap<String, OwnedValue>, key: &str) -> Option<T>
where
    T: TryFrom<OwnedValue>,
{
    opts.get(key)?.try_clone().ok()?.try_into().ok()
}

/// Chemin `ay` du portail (terminé par un octet nul, ou non).
pub fn path_of_bytes(mut bytes: Vec<u8>) -> Option<PathBuf> {
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    if bytes.is_empty() {
        return None;
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

/// Retire les soulignés de raccourci (`_Ouvrir` → `Ouvrir`, `__` → `_`).
pub fn strip_mnemonic(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl Request {
    /// Lit les options d'un appel. Une option de mauvais type est ignorée,
    /// comme si elle manquait.
    pub fn parse(
        method: Method,
        app_id: &str,
        parent_window: &str,
        title: &str,
        opts: &HashMap<String, OwnedValue>,
    ) -> Request {
        let mut filters: Vec<Filter> = opt::<Vec<WireFilter>>(opts, "filters")
            .unwrap_or_default()
            .into_iter()
            .map(Filter::from_wire)
            .collect();
        // Le filtre de départ choisit dans la liste ; sans liste, il est le
        // seul filtre (spécification du portail).
        let current_filter = opt::<WireFilter>(opts, "current_filter")
            .map(Filter::from_wire)
            .and_then(|f| {
                if filters.is_empty() {
                    filters.push(f);
                    Some(0)
                } else {
                    filters.iter().position(|g| *g == f)
                }
            })
            .or(if filters.is_empty() { None } else { Some(0) });
        let choices = opt::<Vec<WireChoice>>(opts, "choices")
            .unwrap_or_default()
            .into_iter()
            .map(Choice::from_wire)
            .collect();
        let bytes = |k: &str| opt::<Vec<u8>>(opts, k).and_then(path_of_bytes);
        let files = if method == Method::SaveMany {
            opt::<Vec<Vec<u8>>>(opts, "files")
                .unwrap_or_default()
                .into_iter()
                .filter_map(path_of_bytes)
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect()
        } else {
            Vec::new()
        };
        let open = method == Method::Open;
        Request {
            method,
            app_id: app_id.to_string(),
            parent_window: parent_window.to_string(),
            title: title.to_string(),
            accept_label: opt::<String>(opts, "accept_label")
                .map(|s| strip_mnemonic(&s))
                .filter(|s| !s.trim().is_empty()),
            modal: opt::<bool>(opts, "modal").unwrap_or(true),
            multiple: open && opt::<bool>(opts, "multiple").unwrap_or(false),
            directory: open && opt::<bool>(opts, "directory").unwrap_or(false),
            filters,
            current_filter,
            choices,
            current_name: if method == Method::Save {
                opt::<String>(opts, "current_name").filter(|s| !s.is_empty())
            } else {
                None
            },
            current_folder: bytes("current_folder"),
            current_file: if method == Method::Save {
                bytes("current_file")
            } else {
                None
            },
            files,
            caller: None,
        }
    }

    /// La même application demande (MLG-424) : la même connexion au bus
    /// quand les deux sont connues ; sinon le même `app_id`, s'il est dit.
    /// Deux processus d'une même application, chacun sa connexion, ne se
    /// remplacent pas.
    pub fn same_caller(&self, other: &Request) -> bool {
        match (&self.caller, &other.caller) {
            (Some(a), Some(b)) => a == b,
            _ => !self.app_id.is_empty() && self.app_id == other.app_id,
        }
    }

    /// Dossier montré à l'ouverture : celui du fichier déjà enregistré, sinon
    /// le dossier demandé, sinon `fallback` (dossier personnel).
    pub fn start_folder(&self, fallback: &Path) -> PathBuf {
        self.current_file
            .as_deref()
            .and_then(Path::parent)
            .or(self.current_folder.as_deref())
            .filter(|p| p.is_absolute())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| fallback.to_path_buf())
    }

    /// Nom proposé à l'ouverture d'un enregistrement.
    pub fn start_name(&self) -> String {
        self.current_file
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| self.current_name.clone())
            .unwrap_or_default()
    }
}

/// `file://` d'un chemin, octets réservés encodés (RFC 3986).
pub fn file_uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn owned(v: Value<'_>) -> Option<OwnedValue> {
    OwnedValue::try_from(v).ok()
}

/// Résultats d'un choix réussi : `uris`, et les `choices` et le filtre en
/// place quand la demande en avait.
pub fn results(
    paths: &[PathBuf],
    choices: &[Choice],
    filter: Option<&Filter>,
) -> HashMap<String, OwnedValue> {
    let mut out = HashMap::new();
    let uris: Vec<String> = paths.iter().map(|p| file_uri(p)).collect();
    if let Some(v) = owned(Value::from(uris)) {
        out.insert("uris".to_string(), v);
    }
    if !choices.is_empty() {
        let c: Vec<(String, String)> = choices
            .iter()
            .map(|c| (c.id.clone(), c.value.clone()))
            .collect();
        if let Some(v) = owned(Value::from(c)) {
            out.insert("choices".to_string(), v);
        }
    }
    if let Some(f) = filter
        && let Some(v) = owned(Value::from(f.to_wire()))
    {
        out.insert("current_filter".to_string(), v);
    }
    out
}

// --- Filtres offerts (MLG-414) -------------------------------------------------

/// Nom (français, clé du catalogue) du filtre qui laisse tout passer.
pub const ALL_FILES: &str = "Tous les fichiers";

/// Types offerts après « Tous les fichiers », dans l'ordre du menu : nom
/// (clé du catalogue), catégorie de l'index `:f` (ses extensions), type MIME
/// majeur quand il n'y en a qu'un.
pub const KINDS: &[(&str, u8, Option<&str>)] = {
    use crate::fileindex::index::{CAT_ARCHIVES, CAT_AUDIO, CAT_DOCUMENTS, CAT_IMAGES, CAT_VIDEOS};
    &[
        ("Images", CAT_IMAGES, Some("image")),
        ("Documents", CAT_DOCUMENTS, None),
        ("Vidéos", CAT_VIDEOS, Some("video")),
        ("Sons", CAT_AUDIO, Some("audio")),
        ("Archives", CAT_ARCHIVES, None),
    ]
};

impl Filter {
    /// Le filtre laisse tout passer : sans règle, ou avec `*`, `*/*`.
    pub fn accepts_all(&self) -> bool {
        self.rules.is_empty()
            || self.rules.iter().any(|r| match r {
                Rule::Glob(g) => g == "*",
                Rule::Mime(m) => matches!(m.trim(), "*" | "*/*"),
            })
    }
}

/// Filtre d'un type de [`KINDS`] : le type MIME majeur, puis un motif par
/// extension de sa catégorie.
pub fn kind_filter(name: String, cat: u8, major: Option<&str>) -> Filter {
    let mut rules: Vec<Rule> = major
        .map(|m| Rule::Mime(format!("{m}/*")))
        .into_iter()
        .collect();
    rules.extend(
        crate::fileindex::index::extensions_de(cat)
            .iter()
            .map(|e| Rule::Glob(format!("*.{e}"))),
    );
    Filter { name, rules }
}

/// Filtres du menu : ceux de l'application d'abord (leurs indices ne
/// bougent pas : son filtre de départ reste choisi), puis « Tous les
/// fichiers » et les types de [`KINDS`], nommés par `tr`. Un filtre offert
/// déjà par l'application n'est pas répété : même nom (traduit ou non), ou,
/// pour « Tous les fichiers », un filtre qui laisse tout passer. En choix de
/// dossier, rien n'est ajouté : la liste ne montre que des dossiers.
pub fn offered_filters(
    app: &[Filter],
    directory: bool,
    tr: impl Fn(&str) -> String,
) -> Vec<Filter> {
    let mut out = app.to_vec();
    if directory {
        return out;
    }
    let taken = |key: &str, shown: &str| {
        app.iter().any(|f| {
            let n = f.name.trim().to_lowercase();
            n == key.to_lowercase() || n == shown.to_lowercase()
        })
    };
    let all = tr(ALL_FILES);
    if !taken(ALL_FILES, &all) && !app.iter().any(Filter::accepts_all) {
        out.push(Filter {
            name: all,
            rules: vec![Rule::Glob("*".into())],
        });
    }
    for (key, cat, major) in KINDS {
        let shown = tr(key);
        if !taken(key, &shown) {
            out.push(kind_filter(shown, *cat, *major));
        }
    }
    out
}

/// Filtre rendu au portail (`current_filter`) : celui qui est choisi, sauf
/// « tout » quand l'application n'avait demandé aucun filtre (rien n'a été
/// restreint, rien à lui dire).
pub fn reply_filter(asked: &[Filter], chosen: Option<Filter>) -> Option<Filter> {
    chosen.filter(|f| !asked.is_empty() || !f.accepts_all())
}

// --- Enregistrement ----------------------------------------------------------

/// Nom d'enregistrement refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    /// `.` ou `..`.
    Reserved,
    /// Le dossier de destination n'existe pas.
    NoFolder,
}

/// Cible d'un enregistrement : le nom saisi dans `folder` (un nom avec des
/// `/` est un chemin, relatif à `folder` ou absolu, `~` compris).
pub fn save_target(folder: &Path, name: &str, home: &Path) -> Result<PathBuf, NameError> {
    let name = name.trim_end();
    if name.trim().is_empty() || name.ends_with('/') {
        return Err(NameError::Empty);
    }
    let target = resolve_typed(name, folder, home);
    match target.file_name().map(|n| n.to_string_lossy().into_owned()) {
        None => Err(NameError::Reserved),
        Some(n) if n == "." || n == ".." => Err(NameError::Reserved),
        Some(_) => {
            if target.parent().is_some_and(Path::is_dir) {
                Ok(target)
            } else {
                Err(NameError::NoFolder)
            }
        }
    }
}

/// Cibles de `SaveFiles` dans `folder`, et celles qui existent déjà (à
/// confirmer avant d'écraser).
pub fn save_many(
    folder: &Path,
    files: &[String],
    exists: impl Fn(&Path) -> bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let targets: Vec<PathBuf> = files.iter().map(|f| folder.join(f)).collect();
    let taken = targets.iter().filter(|p| exists(p)).cloned().collect();
    (targets, taken)
}

// --- Chemin saisi --------------------------------------------------------------

/// Chemin saisi : `~`, `~/…`, absolu, ou relatif au dossier montré.
pub fn resolve_typed(text: &str, cwd: &Path, home: &Path) -> PathBuf {
    let t = text.trim();
    let raw = if t == "~" {
        home.to_path_buf()
    } else if let Some(rest) = t.strip_prefix("~/") {
        home.join(rest)
    } else if t.starts_with('/') {
        PathBuf::from(t)
    } else {
        cwd.join(t)
    };
    normalize(&raw)
}

/// Retire `.` et remonte les `..`, sans toucher au disque.
pub fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Complétion (Tab) : le plus long début commun des noms de `names` qui
/// commencent par `partial` ; `None` quand rien ne s'ajoute.
pub fn complete<'a>(partial: &str, names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut common: Option<String> = None;
    for n in names.into_iter().filter(|n| n.starts_with(partial)) {
        common = Some(match common {
            None => n.to_string(),
            Some(c) => c
                .chars()
                .zip(n.chars())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect(),
        });
    }
    common.filter(|c| c.len() > partial.len())
}

// --- Liste d'un dossier ----------------------------------------------------------

/// Une entrée d'un dossier, telle que la liste la montre.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
    pub mime: Option<String>,
}

impl Entry {
    pub fn hidden(&self) -> bool {
        self.name.starts_with('.')
    }
}

/// Lit un dossier (type MIME par `mime`) ; une entrée illisible est sautée.
pub fn read_dir(dir: &Path, mime: impl Fn(&Path) -> Option<String>) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)?.flatten() {
        let path = e.path();
        // Lien suivi : un lien vers un dossier se parcourt comme un dossier.
        let Ok(meta) = std::fs::metadata(&path).or_else(|_| e.metadata()) else {
            continue;
        };
        let dir = meta.is_dir();
        out.push(Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            mime: if dir { None } else { mime(&path) },
            path,
            dir,
            size: meta.len(),
            modified: meta.modified().ok(),
        });
    }
    Ok(out)
}

/// Ordre naturel : `img2` avant `img10`, casse ignorée, puis ordre des
/// octets pour départager.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    x.next();
                }
                let mut nb = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(d);
                    y.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Ce que la liste montre : dossiers d'abord, ordre naturel ; les fichiers
/// passent le filtre, les cachés seulement si demandé ; en choix de dossier,
/// les dossiers seuls.
pub fn visible<'a>(
    entries: &'a [Entry],
    filter: Option<&Filter>,
    show_hidden: bool,
    dirs_only: bool,
) -> Vec<&'a Entry> {
    let mut out: Vec<&Entry> = entries
        .iter()
        .filter(|e| show_hidden || !e.hidden())
        .filter(|e| {
            e.dir || (!dirs_only && filter.is_none_or(|f| f.accepts(&e.name, e.mime.as_deref())))
        })
        .collect();
    sort_entries(&mut out, Sort::default());
    out
}

/// La colonne qui ordonne la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
}

/// L'ordre de la liste : une colonne et un sens ; les dossiers restent en
/// tête dans les deux sens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Sort {
    /// Un clic sur l'en-tête d'une colonne : la même inverse le sens ; une
    /// autre prend son sens naturel (nom de A à Z, taille et date du plus
    /// grand ou plus récent).
    pub fn clicked(self, key: SortKey) -> Sort {
        if self.key == key {
            Sort {
                key,
                descending: !self.descending,
            }
        } else {
            Sort {
                key,
                descending: key != SortKey::Name,
            }
        }
    }

    /// Texte retenu d'une ouverture à l'autre (`name`, `modified-desc`…).
    pub fn text(self) -> String {
        let k = match self.key {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Modified => "modified",
        };
        if self.descending {
            format!("{k}-desc\n")
        } else {
            format!("{k}\n")
        }
    }

    /// Lit [`Sort::text`] ; inconnu : l'ordre par défaut.
    pub fn of_text(s: &str) -> Sort {
        let s = s.trim();
        let (k, descending) = match s.strip_suffix("-desc") {
            Some(k) => (k, true),
            None => (s, false),
        };
        let key = match k {
            "size" => SortKey::Size,
            "modified" => SortKey::Modified,
            "name" => SortKey::Name,
            _ => return Sort::default(),
        };
        Sort { key, descending }
    }
}

/// Ordonne des lignes : dossiers d'abord, puis la colonne choisie (le nom
/// départage, toujours de A à Z ; une date inconnue va en dernier).
pub fn sort_entries(out: &mut [&Entry], s: Sort) {
    out.sort_by(|a, b| {
        let by = match s.key {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Size => {
                // Les dossiers n'ont pas de taille montrée : leur nom les range.
                if a.dir && b.dir {
                    Ordering::Equal
                } else {
                    a.size.cmp(&b.size)
                }
            }
            SortKey::Modified => match (a.modified, b.modified) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => return b.dir.cmp(&a.dir).then(Ordering::Less),
                (None, Some(_)) => return b.dir.cmp(&a.dir).then(Ordering::Greater),
                (None, None) => Ordering::Equal,
            },
        };
        let by = if s.descending { by.reverse() } else { by };
        b.dir
            .cmp(&a.dir)
            .then(by)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
}

// --- Barre latérale -------------------------------------------------------------

/// Décode un `file://` (`%20` → espace) ; `None` pour une autre adresse.
pub fn path_of_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = bytes.get(i + 1..i + 3)
            && let Ok(hex) = std::str::from_utf8(hex)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Fichiers récents de `recently-used.xbel` (GTK) : les plus récemment
/// modifiés d'abord, fichiers locaux seuls, sans doublon, [`RECENT_MAX`] au
/// plus. L'existence n'est pas vérifiée ici.
pub fn recent_files(xbel: &str) -> Vec<PathBuf> {
    let attr = |block: &str, name: &str| -> Option<String> {
        let key = format!("{name}=\"");
        block
            .split_once(key.as_str())
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(v, _)| crate::filedialog::xml_unescape(v))
    };
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for block in xbel.split("<bookmark ").skip(1) {
        let head = block.split('>').next().unwrap_or(block);
        let Some(path) = attr(head, "href").and_then(|u| path_of_uri(&u)) else {
            continue;
        };
        let when = attr(head, "modified")
            .or_else(|| attr(head, "visited"))
            .or_else(|| attr(head, "added"))
            .unwrap_or_default();
        found.push((when, path));
    }
    // Dates ISO 8601 : l'ordre du texte est celui du temps.
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<PathBuf> = Vec::new();
    for (_, p) in found {
        if !out.contains(&p) {
            out.push(p);
        }
        if out.len() == RECENT_MAX {
            break;
        }
    }
    out
}

/// Un volume monté montré dans la barre latérale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub path: PathBuf,
    /// Dernier élément du point de montage (nom du volume).
    pub name: String,
    pub fstype: String,
}

/// Décode les `\040` (espace), `\011`… de `mountinfo`.
fn unescape_octal(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && let Some(oct) = b.get(i + 1..i + 4)
            && oct.iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = oct.iter().fold(0u32, |a, c| a * 8 + u32::from(c - b'0'));
            out.push(v as u8);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Volumes de l'utilisateur dans `/proc/self/mountinfo` : ce qui est monté
/// sous `/run/media/<utilisateur>`, `/media` ou `/mnt` (disques, clés,
/// partages), dans l'ordre des noms, sans doublon.
pub fn mounts(mountinfo: &str, user: &str) -> Vec<Mount> {
    let mine = format!("/run/media/{user}/");
    let mut out: Vec<Mount> = Vec::new();
    for line in mountinfo.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let Some(point) = left.split_whitespace().nth(4).map(unescape_octal) else {
            continue;
        };
        let fstype = right
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        let shown = (point.starts_with(&mine) && point.len() > mine.len())
            || ["/media/", "/mnt/"]
                .iter()
                .any(|r| point.starts_with(r) && point.len() > r.len());
        if !shown || ["autofs", "tmpfs", "overlay"].contains(&fstype.as_str()) {
            continue;
        }
        let path = PathBuf::from(&point);
        if out.iter().any(|m| m.path == path) {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| point.clone());
        out.push(Mount { path, name, fstype });
    }
    out.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    out
}

// --- Installation ----------------------------------------------------------------

/// Texte de `/usr/share/xdg-desktop-portal/portals/hyprdesk.portal`. Le nom
/// du backend et son `UseIn` ; les interfaces servies s'y ajoutent avec leurs
/// tickets (Wallpaper avec FDO.5, MLG-385 ; FileChooser, MLG-380 ; Print,
/// MLG-425 ; DynamicLauncher, MLG-430 ; Account, MLG-426 ; Usb, MLG-433 ;
/// ScreenCast en relais vers xdph et RemoteDesktop, MLG-429), chacune en
/// même temps que le socle saura y répondre.
pub fn portal_file() -> String {
    format!(
        "[portal]\nDBusName={BUS_NAME}\nInterfaces={};{};{};{};{};{};{};{};{};{};{};{};{};{};\nUseIn=hyprdesk;Hyprland\n",
        crate::portal_socle::WALLPAPER,
        crate::filedialog::FILECHOOSER,
        crate::portal_socle::INHIBIT,
        crate::portal_socle::BACKGROUND,
        crate::portal_access::ACCESS,
        crate::portal_appchooser::APP_CHOOSER,
        crate::portal_screenshot::SCREENSHOT,
        crate::portal_raccourcis::GLOBAL_SHORTCUTS,
        crate::portal_impression::PRINT,
        crate::portal_lanceur::DYNAMIC_LAUNCHER,
        crate::portal_compte::ACCOUNT,
        crate::portal_usb::USB,
        crate::portal_screencast::SCREENCAST,
        crate::portal_bureau_distant::REMOTE_DESKTOP
    )
}

/// Service D-Bus qui démarre le socle du backend (`hyprdesk-portal`,
/// MLG-384) quand le portail appelle l'implémentation avant qu'il ne tienne
/// son nom ; supervisé sinon par son unit systemd de l'utilisateur.
pub fn dbus_service(exe: &Path) -> String {
    format!(
        "[D-BUS Service]\nName={BUS_NAME}\nExec={}\nSystemdService=hyprdesk-portal.service\n",
        exe.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(v.into()).unwrap()
    }

    fn bytes(s: &str) -> Vec<u8> {
        let mut b = s.as_bytes().to_vec();
        b.push(0);
        b
    }

    #[test]
    fn meme_application() {
        // MLG-424 : qui remplace la carte ouverte, qui passe à la suite.
        let r = |app: &str, caller: Option<&str>| {
            let mut r = Request::parse(Method::Open, app, "", "", &HashMap::new());
            r.caller = caller.map(String::from);
            r
        };
        // Même connexion : la même application, même sans app_id.
        assert!(r("", Some(":1.4")).same_caller(&r("", Some(":1.4"))));
        // Deux connexions : deux demandes, même app_id.
        assert!(!r("org.app", Some(":1.4")).same_caller(&r("org.app", Some(":1.5"))));
        // Connexion inconnue : l'app_id dit, s'il est donné.
        assert!(r("org.app", None).same_caller(&r("org.app", Some(":1.5"))));
        assert!(!r("", None).same_caller(&r("", None)));
        assert!(!r("org.app", None).same_caller(&r("org.autre", None)));
    }

    fn images() -> WireFilter {
        (
            "Images".into(),
            vec![(1, "image/*".into()), (0, "*.xcf".into())],
        )
    }

    fn pdf() -> WireFilter {
        ("PDF".into(), vec![(0, "*.pdf".into())])
    }

    #[test]
    fn motifs_glob() {
        assert!(glob_match("*.png", "photo.png"));
        assert!(glob_match("*.jpg", "PHOTO.JPG"));
        assert!(!glob_match("*.png", "photo.png.txt"));
        assert!(glob_match("img_??.raw", "img_01.raw"));
        assert!(!glob_match("img_??.raw", "img_1.raw"));
        assert!(glob_match("*.[ch]", "main.c"));
        assert!(glob_match("*.[ch]", "main.h"));
        assert!(!glob_match("*.[ch]", "main.o"));
        assert!(glob_match("rapport-[0-9].odt", "rapport-7.odt"));
        assert!(glob_match("[!.]*", "visible"));
        assert!(!glob_match("[!.]*", ".cache"));
        assert!(glob_match("*", ""));
        assert!(glob_match("a[b", "a[b"));
    }

    #[test]
    fn types_mime() {
        assert!(mime_match("image/*", "image/png"));
        assert!(!mime_match("image/*", "video/mp4"));
        assert!(mime_match("text/plain", "TEXT/PLAIN"));
        assert!(!mime_match("text/plain", "text/html"));
        assert!(mime_match("*/*", "application/pdf"));
        let f = Filter::from_wire(images());
        assert!(f.accepts("a.png", Some("image/png")));
        assert!(f.accepts("dessin.xcf", None));
        assert!(!f.accepts("a.txt", Some("text/plain")));
        // Un filtre sans règle connue laisse tout passer.
        let vide = Filter::from_wire(("Tout".into(), vec![(7, "?".into())]));
        assert!(vide.accepts("n'importe", None));
        assert_eq!(Filter::from_wire(images()).to_wire(), images());
    }

    #[test]
    fn options_d_ouverture() {
        let mut o = HashMap::new();
        o.insert("accept_label".into(), ov("_Ouvrir"));
        o.insert("multiple".into(), ov(true));
        o.insert("modal".into(), ov(false));
        o.insert("filters".into(), ov(vec![images(), pdf()]));
        o.insert("current_filter".into(), ov(pdf()));
        o.insert("current_folder".into(), ov(bytes("/home/moi/Images")));
        // Mauvais type : ignoré.
        o.insert("directory".into(), ov("oui"));
        let r = Request::parse(Method::Open, "org.gimp.GIMP", "wayland:abc", "Ouvrir", &o);
        assert_eq!(r.accept_label.as_deref(), Some("Ouvrir"));
        assert!(r.multiple && !r.directory && !r.modal);
        assert_eq!(r.filters.len(), 2);
        assert_eq!(r.current_filter, Some(1));
        assert_eq!(r.current_folder, Some(PathBuf::from("/home/moi/Images")));
        assert_eq!(
            r.start_folder(Path::new("/home/moi")),
            PathBuf::from("/home/moi/Images")
        );
        assert_eq!(r.app_id, "org.gimp.GIMP");
        assert_eq!(r.parent_window, "wayland:abc");
        // Le nom à enregistrer n'a pas cours à l'ouverture.
        assert_eq!(r.current_name, None);
    }

    #[test]
    fn filtre_de_depart() {
        // Sans liste : le filtre de départ est le seul.
        let mut o = HashMap::new();
        o.insert("current_filter".into(), ov(pdf()));
        let r = Request::parse(Method::Open, "", "", "", &o);
        assert_eq!(r.filters, vec![Filter::from_wire(pdf())]);
        assert_eq!(r.current_filter, Some(0));
        // Hors de la liste : le premier de la liste.
        let mut o = HashMap::new();
        o.insert("filters".into(), ov(vec![images()]));
        o.insert("current_filter".into(), ov(pdf()));
        let r = Request::parse(Method::Open, "", "", "", &o);
        assert_eq!(r.current_filter, Some(0));
        // Rien de demandé : le premier filtre, ou aucun.
        let mut o = HashMap::new();
        o.insert("filters".into(), ov(vec![images(), pdf()]));
        assert_eq!(
            Request::parse(Method::Open, "", "", "", &o).current_filter,
            Some(0)
        );
        assert_eq!(
            Request::parse(Method::Open, "", "", "", &HashMap::new()).current_filter,
            None
        );
    }

    #[test]
    fn choix_de_la_demande() {
        let mut o = HashMap::new();
        let choices: Vec<WireChoice> = vec![
            (
                "encodage".into(),
                "Encodage".into(),
                vec![
                    ("utf8".into(), "UTF-8".into()),
                    ("latin1".into(), "Latin-1".into()),
                ],
                "latin1".into(),
            ),
            ("nb".into(), "Noir et blanc".into(), vec![], "true".into()),
            (
                "x".into(),
                "Inconnu".into(),
                vec![("a".into(), "A".into())],
                "zz".into(),
            ),
            ("c".into(), "Case".into(), vec![], "peut-être".into()),
        ];
        o.insert("choices".into(), ov(choices));
        let r = Request::parse(Method::Save, "", "", "", &o);
        let v: Vec<(&str, &str, bool)> = r
            .choices
            .iter()
            .map(|c| (c.id.as_str(), c.value.as_str(), c.is_check()))
            .collect();
        assert_eq!(
            v,
            vec![
                ("encodage", "latin1", false),
                ("nb", "true", true),
                ("x", "a", false),
                ("c", "false", true)
            ]
        );
    }

    #[test]
    fn options_d_enregistrement() {
        let mut o = HashMap::new();
        o.insert("current_name".into(), ov("Sans titre.odt"));
        o.insert("current_folder".into(), ov(bytes("/home/moi/Documents")));
        o.insert("multiple".into(), ov(true));
        let r = Request::parse(Method::Save, "", "", "Enregistrer", &o);
        assert!(!r.multiple, "multiple n'a cours qu'à l'ouverture");
        assert_eq!(r.start_name(), "Sans titre.odt");
        assert_eq!(
            r.start_folder(Path::new("/h")),
            PathBuf::from("/home/moi/Documents")
        );
        // Enregistrer sous : le fichier en place l'emporte.
        o.insert("current_file".into(), ov(bytes("/srv/notes/plan.txt")));
        let r = Request::parse(Method::Save, "", "", "", &o);
        assert_eq!(r.start_name(), "plan.txt");
        assert_eq!(r.start_folder(Path::new("/h")), PathBuf::from("/srv/notes"));
        // Dossier relatif : refusé, dossier personnel.
        let mut o = HashMap::new();
        o.insert("current_folder".into(), ov(bytes("relatif")));
        let r = Request::parse(Method::Save, "", "", "", &o);
        assert_eq!(r.start_folder(Path::new("/h")), PathBuf::from("/h"));
    }

    #[test]
    fn options_d_enregistrement_multiple() {
        let mut o = HashMap::new();
        o.insert(
            "files".into(),
            ov(vec![bytes("a.png"), bytes("/x/y/b.png"), vec![0u8]]),
        );
        let r = Request::parse(Method::SaveMany, "", "", "", &o);
        assert_eq!(r.files, vec!["a.png".to_string(), "b.png".to_string()]);
        let (t, taken) = save_many(Path::new("/d"), &r.files, |p| p.ends_with("b.png"));
        assert_eq!(
            t,
            vec![PathBuf::from("/d/a.png"), PathBuf::from("/d/b.png")]
        );
        assert_eq!(taken, vec![PathBuf::from("/d/b.png")]);
    }

    #[test]
    fn soulignes_de_raccourci() {
        assert_eq!(strip_mnemonic("_Ouvrir"), "Ouvrir");
        assert_eq!(strip_mnemonic("Enregistrer _sous"), "Enregistrer sous");
        assert_eq!(strip_mnemonic("a__b"), "a_b");
        assert_eq!(path_of_bytes(vec![0]), None);
        assert_eq!(path_of_bytes(b"/a".to_vec()), Some(PathBuf::from("/a")));
    }

    #[test]
    fn resultats() {
        let f = Filter::from_wire(pdf());
        let c = vec![Choice::from_wire((
            "nb".into(),
            "NB".into(),
            vec![],
            "true".into(),
        ))];
        let r = results(&[PathBuf::from("/home/moi/Mes images/é.png")], &c, Some(&f));
        let uris: Vec<String> = r["uris"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(
            uris,
            vec!["file:///home/moi/Mes%20images/%C3%A9.png".to_string()]
        );
        assert_eq!(
            path_of_uri(&uris[0]),
            Some(PathBuf::from("/home/moi/Mes images/é.png"))
        );
        let ch: Vec<(String, String)> = r["choices"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(ch, vec![("nb".to_string(), "true".to_string())]);
        let cf: WireFilter = r["current_filter"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(cf, pdf());
        // Sans choix ni filtre : `uris` seul.
        let r = results(&[], &[], None);
        assert_eq!(r.len(), 1);
    }

    fn en(s: &str) -> String {
        match s {
            "Tous les fichiers" => "All files",
            "Vidéos" => "Videos",
            "Sons" => "Sounds",
            o => o,
        }
        .to_string()
    }

    fn names(f: &[Filter]) -> Vec<&str> {
        f.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn filtres_offerts_sans_filtre_de_l_application() {
        let f = offered_filters(&[], false, en);
        assert_eq!(
            names(&f),
            [
                "All files",
                "Images",
                "Documents",
                "Videos",
                "Sounds",
                "Archives"
            ]
        );
        // Le premier, choisi d'office, laisse tout passer.
        assert!(f[0].accepts_all() && f[0].accepts(".cache", None));
        let by = |n: &str| f.iter().find(|x| x.name == n).unwrap();
        // Types MIME ou extensions de l'index `:f`.
        assert!(by("Images").accepts("photo.JPG", None));
        assert!(by("Images").accepts("sans-extension", Some("image/png")));
        assert!(!by("Images").accepts("film.mkv", Some("video/x-matroska")));
        assert!(by("Documents").accepts("rapport.pdf", Some("application/pdf")));
        assert!(by("Documents").accepts("notes.md", None));
        assert!(!by("Documents").accepts("main.rs", Some("text/rust")));
        assert!(by("Videos").accepts("film.mkv", None));
        assert!(by("Sounds").accepts("x", Some("audio/ogg")));
        assert!(by("Sounds").accepts("chant.flac", None));
        assert!(by("Archives").accepts("src.tar.gz", Some("application/gzip")));
        assert!(!by("Archives").accepts("photo.png", Some("image/png")));
        // Chaque nom offert est au catalogue anglais.
        for n in std::iter::once(ALL_FILES).chain(KINDS.iter().map(|k| k.0)) {
            assert!(crate::i18n::has_english(n), "{n}");
        }
        // En choix de dossier : rien d'ajouté.
        assert!(offered_filters(&[], true, en).is_empty());
    }

    #[test]
    fn filtres_offerts_apres_ceux_de_l_application() {
        let app = vec![Filter::from_wire(pdf()), Filter::from_wire(images())];
        let f = offered_filters(&app, false, en);
        // Les siens d'abord, aux mêmes indices ; « Images » n'est pas répété.
        assert_eq!(
            names(&f),
            [
                "PDF",
                "Images",
                "All files",
                "Documents",
                "Videos",
                "Sounds",
                "Archives"
            ]
        );
        assert_eq!(f[1], app[1]);
        // Son filtre de départ reste celui qui est choisi.
        let mut o = HashMap::new();
        o.insert("filters".into(), ov(vec![pdf(), images()]));
        o.insert("current_filter".into(), ov(images()));
        let r = Request::parse(Method::Open, "", "", "", &o);
        let f = offered_filters(&r.filters, false, en);
        assert_eq!(f[r.current_filter.unwrap()].name, "Images");
        // Un « tout » de l'application (nom à elle) remplace le nôtre ; un
        // nom déjà offert, même en français, n'est pas répété.
        let app = vec![
            Filter::from_wire(("Everything".into(), vec![(0, "*".into())])),
            Filter::from_wire(("vidéos".into(), vec![(1, "video/*".into())])),
        ];
        assert_eq!(
            names(&offered_filters(&app, false, en)),
            [
                "Everything",
                "vidéos",
                "Images",
                "Documents",
                "Sounds",
                "Archives"
            ]
        );
        // En choix de dossier : ceux de l'application seuls.
        assert_eq!(
            names(&offered_filters(&app, true, en)),
            ["Everything", "vidéos"]
        );
    }

    #[test]
    fn filtre_rendu_au_portail() {
        let f = offered_filters(&[], false, en);
        let (all, img) = (f[0].clone(), f[1].clone());
        // Sans filtre demandé : « tout » n'est pas rendu, un type l'est.
        assert_eq!(reply_filter(&[], Some(all.clone())), None);
        assert_eq!(reply_filter(&[], Some(img.clone())), Some(img.clone()));
        assert_eq!(reply_filter(&[], None), None);
        // Avec ses filtres : le choisi, même « tout » ou un type ajouté.
        let app = vec![Filter::from_wire(pdf())];
        assert_eq!(reply_filter(&app, Some(all.clone())), Some(all));
        assert_eq!(reply_filter(&app, Some(img.clone())), Some(img.clone()));
        // Et la réponse le porte, tel quel.
        let r = results(
            &[PathBuf::from("/a.png")],
            &[],
            reply_filter(&[], Some(img.clone())).as_ref(),
        );
        let cf: WireFilter = r["current_filter"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(Filter::from_wire(cf), img);
    }

    #[test]
    fn chemin_saisi_et_completion() {
        let home = Path::new("/home/moi");
        let cwd = Path::new("/home/moi/Documents");
        assert_eq!(resolve_typed("~", cwd, home), PathBuf::from("/home/moi"));
        assert_eq!(
            resolve_typed("~/Images", cwd, home),
            PathBuf::from("/home/moi/Images")
        );
        assert_eq!(resolve_typed("/etc/", cwd, home), PathBuf::from("/etc"));
        assert_eq!(
            resolve_typed("../Musique", cwd, home),
            PathBuf::from("/home/moi/Musique")
        );
        assert_eq!(
            resolve_typed("./a/./b", cwd, home),
            PathBuf::from("/home/moi/Documents/a/b")
        );
        assert_eq!(resolve_typed("/../..", cwd, home), PathBuf::from("/"));
        let names = ["Documents", "Données", "Dossier", "Images"];
        assert_eq!(complete("Doc", names), Some("Documents".to_string()));
        assert_eq!(complete("Do", names), None);
        assert_eq!(complete("I", names), Some("Images".to_string()));
        assert_eq!(complete("Z", names), None);
        assert_eq!(complete("Documents", names), None);
    }

    #[test]
    fn cible_d_enregistrement() {
        let d = std::env::temp_dir();
        let home = Path::new("/nulle-part");
        assert_eq!(save_target(&d, "note.txt", home), Ok(d.join("note.txt")));
        assert_eq!(save_target(&d, "  ", home), Err(NameError::Empty));
        assert_eq!(save_target(&d, "a/", home), Err(NameError::Empty));
        assert_eq!(save_target(&d, "..", home), Err(NameError::Reserved));
        assert_eq!(
            save_target(&d, "absent-xyz/n.txt", home),
            Err(NameError::NoFolder)
        );
        let abs = d.join("abs.txt");
        assert_eq!(
            save_target(Path::new("/"), &abs.to_string_lossy(), home),
            Ok(abs)
        );
    }

    fn entry(name: &str, dir: bool, mime: Option<&str>) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from("/d").join(name),
            dir,
            size: 0,
            modified: None,
            mime: mime.map(String::from),
        }
    }

    #[test]
    fn ordre_naturel() {
        let mut v = vec!["img10.png", "img2.png", "Img1.png", "b", "A", "img02.png"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            vec!["A", "b", "Img1.png", "img02.png", "img2.png", "img10.png"]
        );
    }

    #[test]
    fn liste_filtree() {
        let e = vec![
            entry("z.png", false, Some("image/png")),
            entry("Photos", true, None),
            entry("a.txt", false, Some("text/plain")),
            entry(".cache", true, None),
            entry(".x.png", false, Some("image/png")),
            entry("b.png", false, Some("image/png")),
        ];
        let names = |v: Vec<&Entry>| v.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(visible(&e, None, false, false)),
            vec!["Photos", "a.txt", "b.png", "z.png"]
        );
        let f = Filter::from_wire(images());
        assert_eq!(
            names(visible(&e, Some(&f), false, false)),
            vec!["Photos", "b.png", "z.png"]
        );
        assert_eq!(
            names(visible(&e, Some(&f), true, false)),
            vec![".cache", "Photos", ".x.png", "b.png", "z.png"]
        );
        assert_eq!(names(visible(&e, None, false, true)), vec!["Photos"]);
    }

    #[test]
    fn tri_par_colonne() {
        use std::time::{Duration, UNIX_EPOCH};
        let at = |name: &str, dir: bool, size: u64, t: Option<u64>| Entry {
            size,
            modified: t.map(|s| UNIX_EPOCH + Duration::from_secs(s)),
            ..entry(name, dir, None)
        };
        let e = [
            at("b.txt", false, 30, Some(200)),
            at("Zeta", true, 0, Some(100)),
            at("a.txt", false, 10, Some(300)),
            at("Alpha", true, 0, Some(400)),
            at("c.txt", false, 20, None),
        ];
        let order = |s: Sort| {
            let mut v: Vec<&Entry> = e.iter().collect();
            sort_entries(&mut v, s);
            v.iter().map(|e| e.name.clone()).collect::<Vec<_>>()
        };
        let by = |key, descending| Sort { key, descending };
        assert_eq!(
            order(Sort::default()),
            ["Alpha", "Zeta", "a.txt", "b.txt", "c.txt"]
        );
        assert_eq!(
            order(by(SortKey::Name, true)),
            ["Zeta", "Alpha", "c.txt", "b.txt", "a.txt"]
        );
        // Plus récent d'abord ; date inconnue en dernier, dans les deux sens.
        assert_eq!(
            order(by(SortKey::Modified, true)),
            ["Alpha", "Zeta", "a.txt", "b.txt", "c.txt"]
        );
        assert_eq!(
            order(by(SortKey::Modified, false)),
            ["Zeta", "Alpha", "b.txt", "a.txt", "c.txt"]
        );
        // Taille : les dossiers par leur nom.
        assert_eq!(
            order(by(SortKey::Size, true)),
            ["Alpha", "Zeta", "b.txt", "c.txt", "a.txt"]
        );
        // Clic : même colonne, sens inverse ; autre colonne, sens naturel.
        let s = Sort::default().clicked(SortKey::Modified);
        assert_eq!(s, by(SortKey::Modified, true));
        assert_eq!(s.clicked(SortKey::Modified), by(SortKey::Modified, false));
        assert_eq!(s.clicked(SortKey::Name), Sort::default());
        // Retenu d'une ouverture à l'autre.
        for s in [
            Sort::default(),
            by(SortKey::Size, true),
            by(SortKey::Modified, false),
        ] {
            assert_eq!(Sort::of_text(&s.text()), s);
        }
        assert_eq!(Sort::of_text("n'importe"), Sort::default());
    }

    #[test]
    fn lecture_d_un_dossier() {
        let d = std::env::temp_dir().join(format!("hyprdesk-fc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sous")).unwrap();
        std::fs::write(d.join("f.txt"), "abc").unwrap();
        let mut e = read_dir(&d, |_| Some("text/plain".into())).unwrap();
        e.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(e.len(), 2);
        assert_eq!(
            (e[0].name.as_str(), e[0].size, e[0].mime.as_deref()),
            ("f.txt", 3, Some("text/plain"))
        );
        assert!(e[1].dir && e[1].mime.is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn recents() {
        let xbel = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0">
  <bookmark href="file:///home/moi/vieux.txt" added="2026-01-01T10:00:00Z" modified="2026-01-01T10:00:00Z" visited="2026-01-01T10:00:00Z">
    <info/>
  </bookmark>
  <bookmark href="file:///home/moi/Mes%20docs/r%C3%A9cent.odt" added="2026-11-20T10:00:00Z" modified="2026-11-27T08:00:00Z" visited="2026-11-27T08:00:00Z">
  </bookmark>
  <bookmark href="https://exemple.org/page" added="2026-11-28T10:00:00Z" modified="2026-11-28T10:00:00Z"/>
  <bookmark href="file:///home/moi/a&amp;b.png" added="2026-11-25T10:00:00Z" modified="2026-11-25T10:00:00Z">
  </bookmark>
</xbel>"#;
        assert_eq!(
            recent_files(xbel),
            vec![
                PathBuf::from("/home/moi/Mes docs/récent.odt"),
                PathBuf::from("/home/moi/a&b.png"),
                PathBuf::from("/home/moi/vieux.txt"),
            ]
        );
        assert!(recent_files("").is_empty());
    }

    #[test]
    fn volumes_montes() {
        let mi = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
24 22 259:1 / /boot rw shared:2 - vfat /dev/nvme0n1p1 rw
90 22 8:17 / /run/media/moi/EXTERN\\04016T rw,nosuid shared:50 - ext4 /dev/sdb1 rw
91 22 8:33 / /run/media/autre/CLE rw shared:51 - vfat /dev/sdc1 rw
92 22 0:50 / /mnt/nas rw shared:52 - nfs4 nas:/export rw
93 22 0:51 / /mnt rw shared:53 - ext4 /dev/sdd1 rw
94 22 0:52 / /media/cdrom rw shared:54 - autofs systemd-1 rw
95 22 8:17 / /run/media/moi/EXTERN\\04016T rw shared:55 - ext4 /dev/sdb1 rw
";
        let m = mounts(mi, "moi");
        let v: Vec<(&str, &str)> = m
            .iter()
            .map(|m| (m.name.as_str(), m.fstype.as_str()))
            .collect();
        assert_eq!(v, vec![("EXTERN 16T", "ext4"), ("nas", "nfs4")]);
        assert_eq!(m[0].path, PathBuf::from("/run/media/moi/EXTERN 16T"));
    }

    #[test]
    fn fichiers_d_installation() {
        // Le fichier .portal livré et son générateur ne doivent pas diverger
        // (les interfaces y sont ajoutées avec leurs tickets, FDO.5 et suivants).
        let asset = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("hyprdesk.portal");
        assert_eq!(std::fs::read_to_string(asset).unwrap(), portal_file());
        let p = portal_file();
        assert!(p.contains(&format!("DBusName={BUS_NAME}\n")));
        assert!(p.contains("UseIn=hyprdesk;Hyprland\n"));
        assert_eq!(
            crate::filedialog::portal_interfaces(&p),
            vec![
                crate::portal_socle::WALLPAPER,
                crate::filedialog::FILECHOOSER,
                crate::portal_socle::INHIBIT,
                crate::portal_socle::BACKGROUND,
                crate::portal_access::ACCESS,
                crate::portal_appchooser::APP_CHOOSER,
                crate::portal_screenshot::SCREENSHOT,
                crate::portal_raccourcis::GLOBAL_SHORTCUTS,
                crate::portal_impression::PRINT,
                crate::portal_lanceur::DYNAMIC_LAUNCHER,
                crate::portal_compte::ACCOUNT,
                crate::portal_usb::USB,
                crate::portal_screencast::SCREENCAST,
                crate::portal_bureau_distant::REMOTE_DESKTOP
            ]
        );
        // Le service D-Bus activé : le socle, plus le démon.
        let asset = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("hyprdesk-portal.dbus.service");
        assert_eq!(
            std::fs::read_to_string(asset).unwrap(),
            dbus_service(Path::new("/usr/bin/hyprdesk-portal"))
        );
        let s = dbus_service(Path::new("/usr/bin/hyprdesk-portal"));
        assert!(s.starts_with("[D-BUS Service]\n"));
        assert!(s.contains(&format!("Name={BUS_NAME}\n")));
        assert!(s.contains("Exec=/usr/bin/hyprdesk-portal\n"));
        assert!(s.contains("SystemdService=hyprdesk-portal.service\n"));
    }
}
