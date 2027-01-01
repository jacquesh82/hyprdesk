//! HyprFiles en dialogue Ouvrir / Enregistrer du portail (MLG-597).
//!
//! Une fenêtre HyprFiles ordinaire (barre latérale, onglets, vues, aperçu,
//! recherche, raccourcis), avec en bas la barre du dialogue : nom à
//! enregistrer, filtre, options de l'application, Annuler et le bouton de
//! validation. La demande et les réponses suivent
//! [`hyprdesk_files::chooser`] ; ici, l'état d'une fenêtre de choix et ce
//! que veut dire une validation ([`Chooser::decide`]).

use crate::model::{Entry, Place};
use hyprdesk_files::chooser::{Ask, Choice, Method, NameError, Reply, save_many, save_target};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// Classe des fenêtres de choix : Hyprland les fait flotter (règle posée
/// par le portail).
pub const CHOOSER_ID: &str = "io.github.jacquesh82.HyprFiles.Chooser";

/// L'état d'une fenêtre de choix.
#[derive(Debug)]
pub struct Chooser {
    pub ask: Ask,
    /// Nom à enregistrer (`SaveFile`).
    pub name: String,
    /// Le fichier dont le nom a été mis dans le champ par la sélection :
    /// une autre sélection le remplace, une frappe le garde.
    pub filled: Option<PathBuf>,
    pub filter: Option<usize>,
    pub choices: Vec<Choice>,
    /// Fichiers qui existent déjà, à remplacer après confirmation.
    pub confirm: Option<Vec<PathBuf>>,
    /// Texte à montrer (clé anglaise du catalogue).
    pub notice: Option<&'static str>,
    reply: Option<UnixStream>,
}

/// Ce que fait une validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Go(PathBuf),
    Answer(Vec<PathBuf>),
    Confirm(Vec<PathBuf>),
    Notice(&'static str),
}

/// Ce que la liste garde d'un dossier : les dossiers toujours, les fichiers
/// qui passent le filtre en place ; aucun pour un choix de dossier.
#[derive(Debug, Clone, Default)]
pub struct Keeper {
    directory: bool,
    filter: Option<hyprdesk_files::chooser::Filter>,
}

impl Keeper {
    pub fn keeps(&self, entry: &Entry) -> bool {
        if entry.is_dir() {
            return true;
        }
        if self.directory {
            return false;
        }
        self.filter.as_ref().is_none_or(|filter| {
            let name = entry.name.to_string_lossy();
            filter.accepts(&name, Some(&crate::apps::mime_of(&entry.path, false)))
        })
    }
}

impl Chooser {
    pub fn new(ask: Ask, reply: Option<UnixStream>) -> Self {
        let filter = ask
            .current_filter
            .filter(|&i| i < ask.filters.len())
            .or((!ask.filters.is_empty()).then_some(0));
        Self {
            name: ask.start_name(),
            filled: None,
            filter,
            choices: ask.choices.clone(),
            confirm: None,
            notice: None,
            reply,
            ask,
        }
    }

    /// Un double de la liaison, pour guetter la renonciation du portail.
    pub fn watch(&self) -> Option<UnixStream> {
        self.reply.as_ref().and_then(|r| r.try_clone().ok())
    }

    /// Écrit une réponse ; un choix ou un abandon clôt la liaison.
    pub fn send(&mut self, reply: &Reply) {
        if let Some(stream) = self.reply.as_mut() {
            let _ = writeln!(stream, "{}", reply.line()).and_then(|()| stream.flush());
        }
        if !matches!(reply, Reply::Shown) {
            self.reply = None;
        }
    }

    /// La demande attend encore sa réponse.
    pub fn pending(&self) -> bool {
        self.reply.is_some()
    }

    /// Le portail a renoncé : plus rien à lui écrire.
    pub fn forget(&mut self) {
        self.reply = None;
    }

    pub fn keeper(&self) -> Keeper {
        Keeper {
            directory: self.ask.directory && self.ask.method == Method::Open,
            filter: self.filter.and_then(|i| self.ask.filters.get(i)).cloned(),
        }
    }

    /// Les chemins choisis, avec les options et le filtre en place.
    pub fn chosen(&self, paths: &[PathBuf]) -> Reply {
        Reply::chosen(paths, &self.choices, self.filter)
    }

    /// La sélection change : un fichier choisi donne son nom au champ
    /// (enregistrement), sauf si l'on a tapé un autre nom depuis.
    pub fn follow(&mut self, current: Option<&Entry>) {
        if self.ask.method != Method::Save {
            return;
        }
        let Some(entry) = current.filter(|e| !e.is_dir()) else {
            return;
        };
        let typed = self.filled.is_none() && self.name != self.ask.start_name();
        if typed || self.filled.as_deref() == Some(entry.path.as_path()) {
            return;
        }
        self.name = entry.name.to_string_lossy().into_owned();
        self.filled = Some(entry.path.clone());
    }

    /// Ce que veut dire une validation : `button` pour le bouton, sinon
    /// Entrée (ou un double clic) ; `selection` dans l'ordre de la liste,
    /// `cursor` l'élément sous le curseur.
    pub fn decide(
        &self,
        place: &Place,
        selection: &[&Entry],
        cursor: Option<&Entry>,
        button: bool,
        home: &Path,
    ) -> Act {
        let Place::Local(folder) = place else {
            // Corbeille, recherche : on choisit des éléments, pas le dossier.
            return match self.ask.method {
                Method::Open => self.open(selection, cursor, button, None),
                _ => Act::Notice("Choose a folder"),
            };
        };
        match self.ask.method {
            Method::Open => self.open(selection, cursor, button, Some(folder)),
            Method::Save => match save_target(folder, &self.name, home) {
                Ok(target) if target.is_dir() => Act::Go(target),
                Ok(target) if target.exists() => Act::Confirm(vec![target]),
                Ok(target) => Act::Answer(vec![target]),
                Err(NameError::Empty) => Act::Notice("Give the file a name"),
                Err(NameError::Reserved) => Act::Notice("This name is reserved"),
                Err(NameError::NoFolder) => Act::Notice("This folder does not exist"),
            },
            Method::SaveMany => {
                let into = match selection {
                    [e] if e.is_dir() && !button => return Act::Go(e.path.clone()),
                    [e] if e.is_dir() => e.path.clone(),
                    _ => folder.clone(),
                };
                let (targets, taken) = save_many(&into, &self.ask.files, Path::exists);
                if taken.is_empty() {
                    Act::Answer(targets)
                } else {
                    Act::Confirm(targets)
                }
            }
        }
    }

    fn open(
        &self,
        selection: &[&Entry],
        cursor: Option<&Entry>,
        button: bool,
        folder: Option<&PathBuf>,
    ) -> Act {
        let directory = self.ask.directory;
        if let [e] = selection
            && e.is_dir()
            && !(directory && button)
        {
            return Act::Go(e.path.clone());
        }
        let mut paths: Vec<PathBuf> = selection
            .iter()
            .filter(|e| e.is_dir() == directory)
            .map(|e| e.path.clone())
            .collect();
        if !self.ask.multiple && paths.len() > 1 {
            let keep = cursor
                .map(|c| c.path.clone())
                .filter(|p| paths.contains(p))
                .unwrap_or_else(|| paths[0].clone());
            paths = vec![keep];
        }
        match (paths.is_empty(), directory, folder) {
            (false, _, _) => Act::Answer(paths),
            (true, true, Some(folder)) => Act::Answer(vec![folder.clone()]),
            (true, true, None) => Act::Notice("Choose a folder"),
            (true, false, _) => Act::Notice("Choose a file"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprdesk_files::chooser::Filter;

    fn ask(method: Method) -> Ask {
        Ask {
            method,
            ..Ask::default()
        }
    }

    fn entry(path: &Path) -> Entry {
        crate::fs::entry(path.to_path_buf()).unwrap()
    }

    #[test]
    fn ouvrir_un_fichier_un_dossier_ou_plusieurs() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, sub) = (
            dir.path().join("a.txt"),
            dir.path().join("b.png"),
            dir.path().join("sub"),
        );
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        std::fs::create_dir(&sub).unwrap();
        let (ea, eb, es) = (entry(&a), entry(&b), entry(&sub));
        let place = Place::Local(dir.path().to_path_buf());
        let home = Path::new("/home/u");
        let open = Chooser::new(ask(Method::Open), None);
        assert_eq!(
            open.decide(&place, &[&es], None, false, home),
            Act::Go(sub.clone())
        );
        assert_eq!(
            open.decide(&place, &[], None, true, home),
            Act::Notice("Choose a file")
        );
        // Un seul fichier demandé : celui du curseur.
        assert_eq!(
            open.decide(&place, &[&ea, &eb], Some(&eb), false, home),
            Act::Answer(vec![b.clone()])
        );
        let mut many = ask(Method::Open);
        many.multiple = true;
        let many = Chooser::new(many, None);
        assert_eq!(
            many.decide(&place, &[&ea, &eb], Some(&eb), true, home),
            Act::Answer(vec![a.clone(), b.clone()])
        );
        let mut folder = ask(Method::Open);
        folder.directory = true;
        let folder = Chooser::new(folder, None);
        assert_eq!(
            folder.decide(&place, &[&es], None, true, home),
            Act::Answer(vec![sub.clone()])
        );
        assert_eq!(
            folder.decide(&place, &[], None, true, home),
            Act::Answer(vec![dir.path().to_path_buf()])
        );
        // Un choix de dossier ne montre pas les fichiers.
        assert!(!folder.keeper().keeps(&ea) && folder.keeper().keeps(&es));
    }

    #[test]
    fn enregistrer_confirme_avant_d_ecraser_et_suit_la_selection() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        std::fs::write(&a, "a").unwrap();
        let place = Place::Local(dir.path().to_path_buf());
        let home = Path::new("/home/u");
        let mut save = ask(Method::Save);
        save.current_name = Some("nouveau.txt".into());
        let mut save = Chooser::new(save, None);
        assert_eq!(
            save.decide(&place, &[], None, true, home),
            Act::Answer(vec![dir.path().join("nouveau.txt")])
        );
        save.follow(Some(&entry(&a)));
        assert_eq!(save.name, "a.txt");
        assert_eq!(
            save.decide(&place, &[], None, true, home),
            Act::Confirm(vec![a.clone()])
        );
        // Un nom tapé n'est plus remplacé par la sélection.
        save.name = "tapé.txt".into();
        save.filled = None;
        save.follow(Some(&entry(&a)));
        assert_eq!(save.name, "tapé.txt");
        save.name.clear();
        assert_eq!(
            save.decide(&place, &[], None, true, home),
            Act::Notice("Give the file a name")
        );
    }

    #[test]
    fn le_filtre_cache_les_autres_fichiers() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.png"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let mut open = ask(Method::Open);
        open.filters = vec![
            Filter {
                name: "Images".into(),
                globs: vec![],
                mimes: vec!["image/*".into()],
            },
            Filter {
                name: "Tout".into(),
                globs: vec!["*".into()],
                mimes: vec![],
            },
        ];
        let mut chooser = Chooser::new(open, None);
        assert_eq!(chooser.filter, Some(0));
        assert!(chooser.keeper().keeps(&entry(&b)));
        assert!(!chooser.keeper().keeps(&entry(&a)));
        chooser.filter = Some(1);
        assert!(chooser.keeper().keeps(&entry(&a)));
    }
}
