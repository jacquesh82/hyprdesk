//! HyprFiles en dialogue Ouvrir / Enregistrer (MLG-597).
//!
//! Le portail de hyprdesk (`hyprdesk-portal`, `FileChooser`) ne dessine
//! plus sa propre carte quand HyprFiles est là : il lance
//! `hyprfiles choose`, lui écrit la demande ([`Ask`], une ligne JSON) sur
//! l'entrée standard, puis lit ses réponses ([`Reply`], une ligne JSON
//! chacune) sur la sortie : [`Reply::Shown`] quand la fenêtre est ouverte,
//! puis [`Reply::Chosen`] ou [`Reply::Cancelled`]. Fermer l'entrée standard
//! renonce : HyprFiles ferme la fenêtre sans répondre.
//!
//! Les chemins voyagent en URI `file://` ([`crate::uri`]) : un nom qui n'est
//! pas de l'UTF-8 passe quand même.
//!
//! Les règles de la demande sont ici, pour le portail comme pour HyprFiles :
//! filtres ([`Filter::accepts`], [`glob_match`], [`mime_match`]), nom
//! d'enregistrement ([`save_target`]) et fichiers à poser ([`save_many`]).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Sous-commande de HyprFiles.
pub const COMMAND: &str = "choose";

/// La méthode du portail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// `OpenFile` : un ou plusieurs fichiers, ou un dossier.
    #[default]
    Open,
    /// `SaveFile` : un nom dans un dossier.
    Save,
    /// `SaveFiles` : un dossier où poser des fichiers nommés d'avance.
    SaveMany,
}

/// Un filtre nommé (« Images ») : motifs glob et types MIME.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub name: String,
    pub globs: Vec<String>,
    pub mimes: Vec<String>,
}

impl Filter {
    /// Le fichier `name`, de type `mime`, passe le filtre. Un filtre sans
    /// règle laisse tout passer.
    pub fn accepts(&self, name: &str, mime: Option<&str>) -> bool {
        (self.globs.is_empty() && self.mimes.is_empty())
            || self.globs.iter().any(|g| glob_match(g, name))
            || mime.is_some_and(|t| self.mimes.iter().any(|m| mime_match(m, t)))
    }
}

/// Une option de la demande : liste (`options` : identifiant, libellé) ou
/// case à cocher (`options` vide, `value` « true » ou « false »).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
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
}

/// La demande, telle que le portail la reçoit.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub method: Method,
    pub app_id: String,
    pub title: String,
    /// Texte du bouton de validation, soulignés retirés.
    pub accept_label: Option<String>,
    pub multiple: bool,
    pub directory: bool,
    pub filters: Vec<Filter>,
    pub current_filter: Option<usize>,
    pub choices: Vec<Choice>,
    pub current_name: Option<String>,
    /// URI du dossier proposé.
    pub current_folder: Option<String>,
    /// URI du fichier déjà enregistré (« enregistrer sous »).
    pub current_file: Option<String>,
    /// Noms des fichiers à poser (`SaveFiles`).
    pub files: Vec<String>,
    /// Fenêtre de l'application (`parent_window` du portail :
    /// « wayland:<handle> », « x11:<XID> » ou vide).
    pub parent_window: String,
    /// Modal pour l'application.
    pub modal: bool,
}

impl Ask {
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn parse(line: &str) -> Option<Ask> {
        serde_json::from_str(line.trim()).ok()
    }

    /// Dossier montré à l'ouverture : celui du fichier déjà enregistré,
    /// sinon le dossier demandé, sinon `fallback`.
    pub fn start_folder(&self, fallback: &Path) -> PathBuf {
        let file = self.current_file.as_deref().and_then(crate::uri::to_path);
        file.as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.current_folder.as_deref().and_then(crate::uri::to_path))
            .filter(|p| p.is_absolute() && p.is_dir())
            .unwrap_or_else(|| fallback.to_path_buf())
    }

    /// Nom proposé à l'ouverture d'un enregistrement.
    pub fn start_name(&self) -> String {
        self.current_file
            .as_deref()
            .and_then(crate::uri::to_path)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .or_else(|| self.current_name.clone())
            .unwrap_or_default()
    }

    /// Titre de la fenêtre : celui de la demande, sinon son action.
    pub fn window_title(&self, french: bool) -> String {
        let t = self.title.trim();
        if !t.is_empty() {
            return t.to_owned();
        }
        self.action(french)
    }

    /// Texte du bouton de validation.
    pub fn accept_label(&self, french: bool) -> String {
        match self.accept_label.as_deref().map(str::trim) {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => self.action(french),
        }
    }

    fn action(&self, french: bool) -> String {
        match (self.method, self.directory, french) {
            (Method::Open, true, true) => "Choisir",
            (Method::Open, true, false) => "Select",
            (Method::Open, false, true) => "Ouvrir",
            (Method::Open, false, false) => "Open",
            (_, _, true) => "Enregistrer",
            (_, _, false) => "Save",
        }
        .to_owned()
    }
}

/// Une réponse de HyprFiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    /// La fenêtre est ouverte : le portail ne passe plus la main à gtk.
    Shown,
    /// Choisi : URI des chemins, valeurs des options (identifiant, valeur),
    /// filtre en place (indice dans [`Ask::filters`]).
    Chosen {
        uris: Vec<String>,
        choices: Vec<(String, String)>,
        filter: Option<usize>,
    },
    Cancelled,
}

impl Reply {
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn parse(line: &str) -> Option<Reply> {
        serde_json::from_str(line.trim()).ok()
    }

    /// Les chemins d'un choix.
    pub fn chosen(paths: &[PathBuf], choices: &[Choice], filter: Option<usize>) -> Reply {
        Reply::Chosen {
            uris: paths
                .iter()
                .filter_map(|p| crate::uri::from_path(p))
                .collect(),
            choices: choices
                .iter()
                .map(|c| (c.id.clone(), c.value.clone()))
                .collect(),
            filter,
        }
    }
}

/// Le programme HyprFiles du `PATH` : `hyprfiles`, sinon `kinesis-scout`.
pub fn program() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    ["hyprfiles", "kinesis-scout", "hyprdesk-scout"]
        .iter()
        .find_map(|name| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .find(|candidate| is_executable(candidate))
        })
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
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

/// Nom d'enregistrement refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    /// `.` ou `..`.
    Reserved,
    /// Le dossier de destination n'existe pas.
    NoFolder,
}

/// Chemin saisi : `~`, `~/…`, absolu, ou relatif au dossier montré ; `.`
/// retirés et `..` remontés sans toucher au disque.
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
    let mut out = PathBuf::new();
    for c in raw.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Cible d'un enregistrement : le nom saisi dans `folder` (un nom avec des
/// `/` ou un `~` vaut chemin), dont le dossier existe.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demande_et_reponses_font_l_aller_retour() {
        let ask = Ask {
            method: Method::Save,
            title: "Exporter".into(),
            filters: vec![Filter {
                name: "PNG".into(),
                globs: vec!["*.png".into()],
                mimes: vec![],
            }],
            current_folder: Some("file:///tmp/caf%C3%A9".into()),
            ..Ask::default()
        };
        assert_eq!(Ask::parse(&ask.line()), Some(ask));
        for reply in [
            Reply::Shown,
            Reply::Cancelled,
            Reply::chosen(&[PathBuf::from("/tmp/a b.png")], &[], Some(0)),
        ] {
            assert_eq!(Reply::parse(&reply.line()), Some(reply));
        }
        assert!(Reply::Shown.line().contains("\"shown\""));
    }

    #[test]
    fn filtres_motifs_et_types() {
        let f = Filter {
            name: "Images".into(),
            globs: vec!["*.[jJ]pg".into()],
            mimes: vec!["image/*".into()],
        };
        assert!(f.accepts("PHOTO.JPG", None));
        assert!(f.accepts("x.webp", Some("image/webp")));
        assert!(!f.accepts("x.txt", Some("text/plain")));
        assert!(Filter::default().accepts("tout", None));
    }

    #[test]
    fn nom_d_enregistrement() {
        let dir = std::env::temp_dir();
        let home = Path::new("/home/u");
        assert_eq!(save_target(&dir, "a.txt", home), Ok(dir.join("a.txt")));
        assert_eq!(save_target(&dir, "  ", home), Err(NameError::Empty));
        assert_eq!(
            save_target(Path::new("/"), "..", home),
            Err(NameError::Reserved)
        );
        assert_eq!(
            save_target(&dir, "absent/a.txt", home),
            Err(NameError::NoFolder)
        );
        assert_eq!(
            resolve_typed("~/x/../y", Path::new("/"), home),
            PathBuf::from("/home/u/y")
        );
    }
}
