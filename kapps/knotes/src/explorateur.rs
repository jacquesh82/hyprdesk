//! Explorateur de fichiers de HyprNote (MLG-720 à 722) : plugin intégré,
//! écrit en Rust pour partager les composants de HyprFiles — icônes d'après
//! le type MIME et recherche dans le design puis le thème (hyprdesk-files),
//! corbeille (crate trash), glisser Wayland (hyprdesk-dnd).
//!
//! Ici, l'état de l'arbre sans iced ni fenêtre : dossiers lus, dépliés,
//! lignes visibles, noms valides, chemins qui suivent un renommage.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Au-delà, un dossier n'est montré qu'en partie.
pub const MAX_ENTREES: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entree {
    pub chemin: PathBuf,
    pub nom: String,
    pub dossier: bool,
}

/// Contenu d'un dossier : dossiers d'abord, puis par nom sans tenir compte
/// de la casse. `caches` : les noms commençant par un point aussi.
pub fn lister(dir: &Path, caches: bool) -> Result<(Vec<Entree>, usize), String> {
    let lus = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut v: Vec<Entree> = lus
        .flatten()
        .filter_map(|e| {
            let nom = e.file_name().to_string_lossy().into_owned();
            if !caches && nom.starts_with('.') {
                return None;
            }
            let chemin = e.path();
            // Un lien vers un dossier se déplie comme un dossier.
            let dossier = std::fs::metadata(&chemin).is_ok_and(|m| m.is_dir());
            Some(Entree {
                chemin,
                nom,
                dossier,
            })
        })
        .collect();
    v.sort_by(|a, b| {
        b.dossier
            .cmp(&a.dossier)
            .then_with(|| a.nom.to_lowercase().cmp(&b.nom.to_lowercase()))
            .then_with(|| a.nom.cmp(&b.nom))
    });
    let tous = v.len();
    v.truncate(MAX_ENTREES);
    Ok((v, tous))
}

/// Ce qu'on a lu d'un dossier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lu {
    /// Entrées gardées, et leur nombre réel.
    Entrees(Vec<Entree>, usize),
    Erreur(String),
}

/// Saisie en cours dans l'arbre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edition {
    Renommer {
        chemin: PathBuf,
        nom: String,
    },
    Creer {
        dans: PathBuf,
        dossier: bool,
        nom: String,
    },
}

impl Edition {
    pub fn nom(&self) -> &str {
        match self {
            Self::Renommer { nom, .. } | Self::Creer { nom, .. } => nom,
        }
    }

    pub fn nom_mut(&mut self) -> &mut String {
        match self {
            Self::Renommer { nom, .. } | Self::Creer { nom, .. } => nom,
        }
    }
}

/// Une ligne de l'arbre, à sa profondeur.
#[derive(Debug, PartialEq, Eq)]
pub enum Ligne<'a> {
    Entree(usize, &'a Entree),
    /// Nom d'un nouvel élément, en tête de son dossier.
    Nouveau(usize),
    /// Dossier lu en partie : le nombre d'entrées laissées de côté.
    Reste(usize, usize),
    Erreur(usize, &'a str),
}

#[derive(Debug, Default)]
pub struct Arbre {
    pub lus: HashMap<PathBuf, Lu>,
    pub ouverts: BTreeSet<PathBuf>,
    /// Ligne dont le menu est ouvert.
    pub menu: Option<PathBuf>,
    pub edition: Option<Edition>,
}

impl Arbre {
    /// Lignes visibles sous `racine`, dossiers dépliés compris.
    pub fn lignes(&self, racine: &Path) -> Vec<Ligne<'_>> {
        let mut v = Vec::new();
        self.descendre(racine, 0, &mut v);
        v
    }

    fn descendre<'a>(&'a self, dir: &Path, prof: usize, v: &mut Vec<Ligne<'a>>) {
        if matches!(&self.edition, Some(Edition::Creer { dans, .. }) if dans == dir) {
            v.push(Ligne::Nouveau(prof));
        }
        match self.lus.get(dir) {
            Some(Lu::Entrees(l, tous)) => {
                for e in l {
                    v.push(Ligne::Entree(prof, e));
                    if e.dossier && self.ouverts.contains(&e.chemin) {
                        self.descendre(&e.chemin, prof + 1, v);
                    }
                }
                if *tous > l.len() {
                    v.push(Ligne::Reste(prof, tous - l.len()));
                }
            }
            Some(Lu::Erreur(e)) => v.push(Ligne::Erreur(prof, e)),
            None => {}
        }
    }

    /// Dossiers à lire pour montrer l'arbre sous `racine` : elle et ses
    /// dossiers dépliés qu'on voit.
    pub fn a_lire(&self, racine: &Path) -> Vec<PathBuf> {
        let mut v = vec![racine.to_path_buf()];
        v.extend(
            self.ouverts
                .iter()
                .filter(|d| d.starts_with(racine) && visible(&self.ouverts, racine, d))
                .cloned(),
        );
        v
    }

    /// Déplie les dossiers entre `racine` et `chemin` (fichier montré).
    pub fn reveler(&mut self, racine: &Path, chemin: &Path) -> bool {
        let Ok(reste) = chemin.strip_prefix(racine) else {
            return false;
        };
        let mut d = racine.to_path_buf();
        let mut nouveaux = false;
        let parties: Vec<_> = reste.components().collect();
        for c in parties.iter().take(parties.len().saturating_sub(1)) {
            d.push(c);
            nouveaux |= self.ouverts.insert(d.clone());
        }
        nouveaux
    }

    /// Un élément renommé ou déplacé : les dossiers dépliés le suivent.
    pub fn deplace(&mut self, de: &Path, vers: &Path) {
        self.ouverts = std::mem::take(&mut self.ouverts)
            .into_iter()
            .map(|d| suivre(&d, de, vers).unwrap_or(d))
            .collect();
        self.lus.retain(|d, _| !d.starts_with(de));
    }
}

/// Un dossier se voit si tous ses parents jusqu'à la racine sont dépliés.
fn visible(ouverts: &BTreeSet<PathBuf>, racine: &Path, d: &Path) -> bool {
    let mut p = d.parent();
    while let Some(x) = p {
        if x == racine {
            return true;
        }
        if !ouverts.contains(x) {
            return false;
        }
        p = x.parent();
    }
    false
}

/// `chemin` après le déplacement de `de` vers `vers` (lui ou ce qu'il
/// contient) ; `None` s'il n'est pas touché.
pub fn suivre(chemin: &Path, de: &Path, vers: &Path) -> Option<PathBuf> {
    let reste = chemin.strip_prefix(de).ok()?;
    Some(if reste.as_os_str().is_empty() {
        vers.to_path_buf()
    } else {
        vers.join(reste)
    })
}

/// Un nom de fichier acceptable, tel quel.
pub fn nom_valide(nom: &str) -> Option<&str> {
    let n = nom.trim();
    (!n.is_empty() && n != "." && n != ".." && !n.contains('/') && !n.contains('\0')).then_some(n)
}

/// Dossier de données de l'utilisateur, pour les icônes du design.
pub fn donnees() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))
}

/// Noms d'icône d'un élément, dans l'ordre où ils sont cherchés : ceux de
/// HyprFiles et du bureau pour le même type MIME.
pub fn noms_icone(e: &Entree) -> Vec<String> {
    let mut n = hyprdesk_files::icons::names(&e.chemin, e.dossier);
    n.extend(hyprdesk_files::icons::fallback(e.dossier).map(String::from));
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arbre() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("b/c")).unwrap();
        std::fs::write(r.join("a.txt"), "").unwrap();
        std::fs::write(r.join("B.md"), "").unwrap();
        std::fs::write(r.join(".cache"), "").unwrap();
        std::fs::write(r.join("b/c/x.json"), "").unwrap();
        let (l, n) = lister(r, false).unwrap();
        let noms: Vec<&str> = l.iter().map(|e| e.nom.as_str()).collect();
        assert_eq!((noms, n), (vec!["b", "a.txt", "B.md"], 3));
        assert_eq!(lister(r, true).unwrap().1, 4);

        let mut a = Arbre::default();
        for dir in [r.to_path_buf(), r.join("b"), r.join("b/c")] {
            let (l, n) = lister(&dir, false).unwrap();
            a.lus.insert(dir, Lu::Entrees(l, n));
        }
        assert_eq!(a.lignes(r).len(), 3);
        // Le fichier montré : ses dossiers se déplient.
        assert!(a.reveler(r, &r.join("b/c/x.json")));
        let profondeurs: Vec<usize> = a
            .lignes(r)
            .iter()
            .map(|l| match l {
                Ligne::Entree(p, _) => *p,
                _ => 99,
            })
            .collect();
        assert_eq!(profondeurs, vec![0, 1, 2, 0, 0]);
        assert_eq!(a.a_lire(r).len(), 3);
        // Un parent replié cache ce qu'il contient, même déplié.
        a.ouverts.remove(&r.join("b"));
        assert_eq!(a.a_lire(r).len(), 1);
        // Un nouvel élément en tête de son dossier.
        a.edition = Some(Edition::Creer {
            dans: r.to_path_buf(),
            dossier: false,
            nom: String::new(),
        });
        assert_eq!(a.lignes(r)[0], Ligne::Nouveau(0));
        // Renommé : ce qui était déplié dessous suit.
        a.ouverts.insert(r.join("b/c"));
        a.deplace(&r.join("b"), &r.join("d"));
        assert!(a.ouverts.contains(&r.join("d/c")));
    }

    #[test]
    fn noms_et_chemins() {
        assert_eq!(nom_valide("  a.md "), Some("a.md"));
        for n in ["", " ", ".", "..", "a/b"] {
            assert_eq!(nom_valide(n), None);
        }
        let (de, vers) = (Path::new("/n/a"), Path::new("/n/b"));
        assert_eq!(suivre(Path::new("/n/a"), de, vers), Some("/n/b".into()));
        assert_eq!(
            suivre(Path::new("/n/a/x.md"), de, vers),
            Some("/n/b/x.md".into())
        );
        assert_eq!(suivre(Path::new("/n/ab"), de, vers), None);
    }
}
