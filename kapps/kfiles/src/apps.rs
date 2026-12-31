//! Applications du poste (MLG-564) : « Ouvrir avec… » et « Ouvrir avec
//! <application> » du menu contextuel.
//!
//! Les applications viennent des fichiers `.desktop` (Desktop Entry
//! Specification), les préférences de la chaîne `mimeapps.list` (MIME
//! Applications Associations). Tout se lit hors du fil de l'interface
//! ([`Catalog::load`]) ; HyprFiles reste autonome, sans hyprdesk.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

/// Une application déclarée par un fichier `.desktop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApp {
    /// Identifiant de la spécification, `.desktop` retiré
    /// (`applications/kde/a.desktop` → `kde-a`).
    pub id: String,
    pub name: String,
    pub exec: String,
    pub icon: Option<String>,
    pub mime_types: Vec<String>,
    pub terminal: bool,
    /// Absente des listes complètes, mais retenue pour les types qu'elle
    /// déclare (spécification : `NoDisplay`).
    pub no_display: bool,
    pub file: PathBuf,
}

/// Les applications du poste et les préférences par type.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    apps: Vec<DesktopApp>,
    /// Par type : [Default Applications] puis [Added Associations] de la
    /// chaîne, dans l'ordre.
    preferred: HashMap<String, Vec<String>>,
    /// Par type : [Removed Associations].
    removed: HashMap<String, HashSet<String>>,
}

impl Catalog {
    /// Lit les applications et la chaîne `mimeapps.list`. `locales` : clés
    /// de langue cherchées pour `Name` (`["fr_FR", "fr"]`).
    pub fn load(locales: &[String]) -> Self {
        let desktops = current_desktops();
        let mut seen = HashSet::new();
        let mut apps = Vec::new();
        for dir in data_dirs() {
            let root = dir.join("applications");
            let mut files = Vec::new();
            collect(&root, &root, &mut files, 0);
            files.sort();
            for (id, file) in files {
                // Le premier dossier de la liste l'emporte, même caché.
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&file) else {
                    continue;
                };
                if let Some(app) = parse(&text, &id, &file, locales, &desktops) {
                    apps.push(app);
                }
            }
        }
        apps.sort_by_cached_key(|app| app.name.to_lowercase());
        let mut catalog = Self {
            apps,
            ..Self::default()
        };
        for file in mimeapps_chain(&desktops) {
            if let Ok(text) = std::fs::read_to_string(&file) {
                catalog.read_mimeapps(&text);
            }
        }
        catalog
    }

    /// Ajoute un fichier `mimeapps.list` de la chaîne (le plus prioritaire
    /// d'abord).
    fn read_mimeapps(&mut self, text: &str) {
        // Dans un même fichier, [Default Applications] passe avant [Added
        // Associations], quel que soit leur ordre.
        for wanted in [
            "Default Applications",
            "Added Associations",
            "Removed Associations",
        ] {
            let mut section = "";
            for line in text.lines().map(str::trim) {
                if line.starts_with('[') && line.ends_with(']') {
                    section = &line[1..line.len() - 1];
                    continue;
                }
                if section != wanted || line.starts_with('#') {
                    continue;
                }
                let Some((mime, value)) = line.split_once('=') else {
                    continue;
                };
                let ids = value
                    .split(';')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(|id| id.trim_end_matches(".desktop").to_owned());
                let mime = mime.trim().to_owned();
                if wanted == "Removed Associations" {
                    self.removed.entry(mime).or_default().extend(ids);
                } else {
                    let list = self.preferred.entry(mime).or_default();
                    for id in ids {
                        if !list.contains(&id) {
                            list.push(id);
                        }
                    }
                }
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&DesktopApp> {
        self.apps.iter().find(|app| app.id == id)
    }

    /// Les applications à montrer dans une liste complète, par nom.
    pub fn visible(&self) -> impl Iterator<Item = &DesktopApp> {
        self.apps.iter().filter(|app| !app.no_display)
    }

    /// Les applications qui ouvrent `mime`, en ordre de préférence : celles
    /// de `mimeapps.list` (la première est l'application par défaut), puis
    /// celles qui déclarent le type, son motif `<média>/*` ou, pour un texte,
    /// `text/plain` ; celles d'un type parent connu en dernier.
    pub fn for_mime<'a>(&'a self, mime: &str) -> Vec<&'a DesktopApp> {
        let removed = self.removed.get(mime);
        let mut out: Vec<&DesktopApp> = Vec::new();
        let push = |app: &'a DesktopApp, out: &mut Vec<&'a DesktopApp>| {
            if removed.is_none_or(|r| !r.contains(&app.id)) && !out.iter().any(|a| a.id == app.id) {
                out.push(app);
            }
        };
        for id in self.preferred.get(mime).into_iter().flatten() {
            if let Some(app) = self.get(id) {
                push(app, &mut out);
            }
        }
        let media = mime.split_once('/').map_or(mime, |(media, _)| media);
        let wildcard = format!("{media}/*");
        let text = media == "text"
            || matches!(
                mime,
                "application/json" | "application/xml" | "application/x-shellscript"
            );
        for pass in 0..3 {
            for app in &self.apps {
                let hit = app.mime_types.iter().any(|m| match pass {
                    0 => m == mime,
                    1 => *m == wildcard,
                    _ => text && m == "text/plain",
                });
                if hit {
                    push(app, &mut out);
                }
            }
        }
        out
    }

    /// L'application par défaut commune à tous ces types, celle que lance le
    /// double clic : HyprFiles ne s'ouvre pas un fichier à lui-même.
    pub fn default_for(&self, mimes: &[String]) -> Option<&DesktopApp> {
        let one = |mime: &String| {
            self.for_mime(mime)
                .into_iter()
                .find(|app| mime == "inode/directory" || app.id != crate::desktop::APP_ID)
        };
        let (first, rest) = mimes.split_first()?;
        let app = one(first)?;
        rest.iter()
            .all(|mime| one(mime).is_some_and(|other| other.id == app.id))
            .then_some(app)
    }

    /// Les applications qui ouvrent tous ces types, dans l'ordre de
    /// préférence du premier.
    pub fn for_mimes(&self, mimes: &[String]) -> Vec<&DesktopApp> {
        let Some((first, rest)) = mimes.split_first() else {
            return Vec::new();
        };
        let others: Vec<HashSet<&str>> = rest
            .iter()
            .map(|mime| {
                self.for_mime(mime)
                    .into_iter()
                    .map(|a| a.id.as_str())
                    .collect()
            })
            .collect();
        self.for_mime(first)
            .into_iter()
            .filter(|app| others.iter().all(|set| set.contains(app.id.as_str())))
            .collect()
    }
}

/// Type MIME d'un élément pour les associations : `inode/directory` pour
/// un dossier, sinon celui de la base du système (par le nom),
/// `application/octet-stream` à défaut.
pub fn mime_of(path: &Path, is_dir: bool) -> String {
    if is_dir {
        return "inode/directory".into();
    }
    hyprdesk_files::icons::mime_type(path)
        .unwrap_or("application/octet-stream")
        .to_owned()
}

/// Clés de langue pour `Name[…]` : celles de la langue de HyprFiles.
pub fn locales(french: bool) -> Vec<String> {
    if french {
        return vec!["fr_FR".into(), "fr".into()];
    }
    let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let value = value.split(['.', '@']).next().unwrap_or_default();
    if value.is_empty() || value == "C" || value == "POSIX" || value.starts_with("fr") {
        return Vec::new();
    }
    let mut out = vec![value.to_owned()];
    if let Some((lang, _)) = value.split_once('_') {
        out.push(lang.to_owned());
    }
    out
}

fn data_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut dirs = vec![
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share")),
    ];
    let system =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    dirs.dedup();
    dirs
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
}

fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
        .collect()
}

/// La chaîne de la spécification : configuration de l'utilisateur, du
/// système, données de l'utilisateur, du système ; dans chaque dossier, un
/// fichier par bureau puis le commun.
fn mimeapps_chain(desktops: &[String]) -> Vec<PathBuf> {
    let mut dirs = vec![config_home()];
    dirs.extend(
        std::env::var("XDG_CONFIG_DIRS")
            .unwrap_or_else(|_| "/etc/xdg".into())
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    dirs.extend(data_dirs().into_iter().map(|d| d.join("applications")));
    let mut out = Vec::new();
    for dir in dirs {
        for desktop in desktops {
            out.push(dir.join(format!("{}-mimeapps.list", desktop.to_lowercase())));
        }
        out.push(dir.join("mimeapps.list"));
    }
    out
}

/// Les `.desktop` d'un dossier `applications`, avec leur identifiant (les
/// sous-dossiers deviennent des préfixes séparés par `-`).
fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
            collect(root, &path, out, depth + 1);
        } else if path.extension().is_some_and(|e| e == "desktop")
            && let Ok(relative) = path.strip_prefix(root)
            && let Some(relative) = relative.to_str()
        {
            let id = relative.trim_end_matches(".desktop").replace('/', "-");
            out.push((id, path));
        }
    }
}

/// Lit le groupe `[Desktop Entry]` d'une application lançable ici ; `None`
/// pour un lien, un fichier caché, une application d'un autre bureau ou
/// dont le programme manque.
pub fn parse(
    text: &str,
    id: &str,
    file: &Path,
    locales: &[String],
    desktops: &[String],
) -> Option<DesktopApp> {
    let mut fields: HashMap<&str, &str> = HashMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if inside {
                break;
            }
            inside = line == "[Desktop Entry]";
            continue;
        }
        if !inside || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            fields.entry(key.trim()).or_insert(value.trim());
        }
    }
    let flag = |key: &str| fields.get(key).is_some_and(|v| *v == "true");
    if fields.get("Type").copied() != Some("Application") || flag("Hidden") {
        return None;
    }
    let list = |key: &str| -> Vec<String> {
        fields
            .get(key)
            .map(|v| {
                v.split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let only = list("OnlyShowIn");
    if !only.is_empty() && !only.iter().any(|d| desktops.contains(d)) {
        return None;
    }
    if list("NotShowIn").iter().any(|d| desktops.contains(d)) {
        return None;
    }
    let exec = unescape(fields.get("Exec")?);
    if let Some(try_exec) = fields.get("TryExec")
        && !program_exists(&unescape(try_exec))
    {
        return None;
    }
    let program = split_exec(&exec).into_iter().next()?;
    if !program_exists(&program) {
        return None;
    }
    let name = locales
        .iter()
        .find_map(|l| fields.get(format!("Name[{l}]").as_str()))
        .or_else(|| fields.get("Name"))
        .map(|v| unescape(v))
        .filter(|v| !v.is_empty())?;
    Some(DesktopApp {
        id: id.to_owned(),
        name,
        exec,
        icon: fields
            .get("Icon")
            .map(|v| unescape(v))
            .filter(|v| !v.is_empty()),
        mime_types: list("MimeType"),
        terminal: flag("Terminal"),
        no_display: flag("NoDisplay"),
        file: file.to_owned(),
    })
}

/// Échappements d'une valeur de type chaîne (`\s \n \t \r \\`).
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Les mots d'une ligne `Exec` : guillemets doubles, où `\` échappe
/// `" \` $ \\`.
pub fn split_exec(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

fn program_exists(program: &str) -> bool {
    let path = Path::new(program);
    if path.is_absolute() {
        return is_executable(path);
    }
    if program.contains('/') {
        return false;
    }
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| is_executable(&dir.join(program)))
    })
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Un programme dans le `PATH`.
pub fn which(program: &str) -> bool {
    program_exists(program)
}

/// Les commandes qui ouvrent `paths` avec `app` : une seule quand la ligne
/// `Exec` accepte une liste (`%F %U`) ou un seul fichier ; une par fichier
/// pour `%f %u` ; les chemins ajoutés à la fin quand elle n'a aucun code.
pub fn commands(app: &DesktopApp, paths: &[PathBuf]) -> Vec<Vec<OsString>> {
    let words = split_exec(&app.exec);
    let single = words.iter().any(|w| w.contains("%f") || w.contains("%u"));
    let list = words.iter().any(|w| w == "%F" || w == "%U");
    let groups: Vec<&[PathBuf]> = if single && !list && paths.len() > 1 {
        paths.chunks(1).collect()
    } else {
        vec![paths]
    };
    groups
        .into_iter()
        .map(|group| expand(app, &words, group, single || list))
        .collect()
}

fn uri(path: &Path) -> OsString {
    hyprdesk_files::uri::from_path(path)
        .map(OsString::from)
        .unwrap_or_else(|| path.as_os_str().to_owned())
}

fn expand(app: &DesktopApp, words: &[String], paths: &[PathBuf], coded: bool) -> Vec<OsString> {
    let mut argv: Vec<OsString> = Vec::new();
    for word in words {
        match word.as_str() {
            "%F" => argv.extend(paths.iter().map(|p| p.as_os_str().to_owned())),
            "%U" => argv.extend(paths.iter().map(|p| uri(p))),
            "%i" => {
                if let Some(icon) = &app.icon {
                    argv.push("--icon".into());
                    argv.push(icon.into());
                }
            }
            _ => {
                // Codes pris dans un mot (`--file=%f`) : remplacés en place.
                let mut out = OsString::new();
                let mut chars = word.chars();
                let mut keep = true;
                while let Some(c) = chars.next() {
                    if c != '%' {
                        out.push(c.to_string());
                        continue;
                    }
                    match chars.next() {
                        Some('%') => out.push("%"),
                        Some('f' | 'F') => match paths.first() {
                            Some(p) => out.push(p),
                            None => keep = false,
                        },
                        Some('u' | 'U') => match paths.first() {
                            Some(p) => out.push(uri(p)),
                            None => keep = false,
                        },
                        Some('c') => out.push(&app.name),
                        Some('k') => out.push(&app.file),
                        _ => {}
                    }
                }
                if keep && !(out.is_empty() && word.starts_with('%')) {
                    argv.push(out);
                }
            }
        }
    }
    if !coded {
        argv.extend(paths.iter().map(|p| p.as_os_str().to_owned()));
    }
    argv
}

/// Fait de `id` l'application par défaut de ces types dans
/// `$XDG_CONFIG_HOME/mimeapps.list` ([Default Applications] et [Added
/// Associations]), le reste du fichier gardé tel quel.
pub fn set_default(mimes: &[String], id: &str) -> io::Result<()> {
    set_default_in(&config_home(), &current_desktops(), mimes, id)
}

/// [`set_default`] dans le dossier `config`. Le fichier propre au bureau
/// (`hyprdesk-mimeapps.list`, que hyprdesk tient) est lu avant le commun :
/// un type qu'il fixe déjà y est changé aussi, sans quoi le choix n'aurait
/// aucun effet.
pub fn set_default_in(
    config: &Path,
    desktops: &[String],
    mimes: &[String],
    id: &str,
) -> io::Result<()> {
    std::fs::create_dir_all(config)?;
    for desktop in desktops {
        let file = config.join(format!("{}-mimeapps.list", desktop.to_lowercase()));
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let held: Vec<String> = mimes
            .iter()
            .filter(|mime| {
                text.lines()
                    .filter_map(|line| line.split_once('='))
                    .any(|(key, _)| key.trim() == mime.as_str())
            })
            .cloned()
            .collect();
        if !held.is_empty() {
            replace(&file, &rewrite(&text, &held, id, false))?;
        }
    }
    let file = config.join("mimeapps.list");
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    replace(&file, &with_default(&text, mimes, id))
}

/// Remplace `file` d'un coup, jamais à moitié écrit.
fn replace(file: &Path, text: &str) -> io::Result<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(Path::new(".")))?;
    io::Write::write_all(&mut temporary, text.as_bytes())?;
    temporary.persist(file).map_err(|e| e.error)?;
    Ok(())
}

/// Le texte d'un `mimeapps.list` où `id` ouvre ces types par défaut.
pub fn with_default(text: &str, mimes: &[String], id: &str) -> String {
    rewrite(text, mimes, id, true)
}

/// `added` : écrit aussi [Added Associations], que la spécification réserve
/// au `mimeapps.list` commun.
fn rewrite(text: &str, mimes: &[String], id: &str, added: bool) -> String {
    let desktop = format!("{id}.desktop");
    let mut sections: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            sections.push((trimmed[1..trimmed.len() - 1].to_owned(), Vec::new()));
        } else {
            if let Some(section) = sections.last_mut() {
                section.1.push(line.to_owned());
            }
        }
    }
    let mut set = |name: &str, value: &dyn Fn(Option<&str>) -> String| {
        let index = sections
            .iter()
            .position(|(n, _)| n == name)
            .unwrap_or_else(|| {
                sections.push((name.to_owned(), Vec::new()));
                sections.len() - 1
            });
        let lines = &mut sections[index].1;
        for mime in mimes {
            let found = lines
                .iter()
                .position(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == mime));
            let old =
                found.and_then(|i| lines[i].split_once('=').map(|(_, v)| v.trim().to_owned()));
            let line = format!("{mime}={}", value(old.as_deref()));
            match found {
                Some(i) => lines[i] = line,
                None => {
                    // Avant les lignes vides qui ferment la section.
                    let at = lines
                        .iter()
                        .rposition(|l| !l.trim().is_empty())
                        .map_or(0, |i| i + 1);
                    lines.insert(at, line);
                }
            }
        }
    };
    set("Default Applications", &|_| format!("{desktop};"));
    if added {
        set("Added Associations", &|old| {
            let mut ids = vec![desktop.clone()];
            ids.extend(
                old.unwrap_or_default()
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != desktop)
                    .map(str::to_owned),
            );
            format!("{};", ids.join(";"))
        });
    }
    let mut out = String::new();
    for (name, lines) in sections {
        if !name.is_empty() {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&format!("[{name}]\n"));
        }
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
impl Catalog {
    /// Un catalogue fait de ces applications et de ces `mimeapps.list`.
    pub fn with(apps: Vec<DesktopApp>, lists: &[&str]) -> Self {
        let mut catalog = Self {
            apps,
            ..Self::default()
        };
        for text in lists {
            catalog.read_mimeapps(text);
        }
        catalog
    }
}
