//! Compositions : une fenêtre enregistrée sous un nom (ses onglets, leurs
//! panneaux et la place de chacun, le dossier, le profil, la teinte et le
//! programme de chaque terminal), à rouvrir telle quelle. Ce qui s'affichait
//! et les commandes tapées dans un shell n'en font pas partie.

use crate::config;
use crate::tint::Tint;
use hyprdesk_i18n::tr;
use iced::widget::pane_grid::{self, Axis, Configuration, Pane};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

const FILE: &str = "compositions.json";
const VERSION: u16 = 1;

/// Part minimale d'un côté d'un partage relu du fichier.
const MIN_RATIO: f32 = 0.05;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Composition {
    /// Taille de la fenêtre (absente si elle était en plein écran).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 2]>,
    /// Rang de l'onglet courant.
    #[serde(default)]
    pub active: usize,
    pub tabs: Vec<Node>,
}

/// L'arbre des panneaux d'un onglet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Node {
    Split {
        side: Side,
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
    Pane(Saved),
}

/// Où est `b` par rapport à `a`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Right,
    Bottom,
}

/// Un terminal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Programme demandé à l'ouverture (`-e`, connexion SSH…) ; vide : celui
    /// du profil, sinon le shell.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub hold: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<Tint>,
    /// Il avait le clavier dans son onglet.
    #[serde(skip_serializing_if = "is_false")]
    pub focused: bool,
    /// Il prenait tout l'onglet.
    #[serde(skip_serializing_if = "is_false")]
    pub zoomed: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

impl Node {
    /// Relève l'arbre d'un onglet ; `leaf` décrit chaque panneau.
    pub fn capture<T>(
        state: &pane_grid::State<T>,
        leaf: &mut dyn FnMut(Pane, &T) -> Option<Saved>,
    ) -> Option<Node> {
        Node::walk(state, state.layout(), leaf)
    }

    fn walk<T>(
        state: &pane_grid::State<T>,
        node: &pane_grid::Node,
        leaf: &mut dyn FnMut(Pane, &T) -> Option<Saved>,
    ) -> Option<Node> {
        Some(match node {
            pane_grid::Node::Split {
                axis, ratio, a, b, ..
            } => Node::Split {
                side: match axis {
                    Axis::Vertical => Side::Right,
                    Axis::Horizontal => Side::Bottom,
                },
                ratio: *ratio,
                a: Box::new(Node::walk(state, a, leaf)?),
                b: Box::new(Node::walk(state, b, leaf)?),
            },
            pane_grid::Node::Pane(p) => Node::Pane(leaf(*p, state.get(*p)?)?),
        })
    }

    /// Le même arbre pour `pane_grid` ; `open` rend ce que tient chaque
    /// panneau.
    pub fn configuration<T>(&self, open: &mut dyn FnMut(&Saved) -> T) -> Configuration<T> {
        match self {
            Node::Split { side, ratio, a, b } => Configuration::Split {
                axis: match side {
                    Side::Right => Axis::Vertical,
                    Side::Bottom => Axis::Horizontal,
                },
                ratio: ratio.clamp(MIN_RATIO, 1.0 - MIN_RATIO),
                a: Box::new(a.configuration(open)),
                b: Box::new(b.configuration(open)),
            },
            Node::Pane(s) => Configuration::Pane(open(s)),
        }
    }

    fn panes(&self) -> usize {
        match self {
            Node::Split { a, b, .. } => a.panes() + b.panes(),
            Node::Pane(_) => 1,
        }
    }
}

impl Composition {
    /// « 3 onglets, 5 panneaux ».
    pub fn summary(&self) -> String {
        let (tabs, panes) = (self.tabs.len(), self.tabs.iter().map(Node::panes).sum());
        let tabs = match tabs {
            1 => tr("1 onglet").to_owned(),
            n => hyprdesk_i18n::tr!("{n} onglets", n = n),
        };
        match panes {
            1 => tabs,
            n => hyprdesk_i18n::tr!("{t}, {n} panneaux", t = tabs, n = n),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Book {
    version: u16,
    compositions: BTreeMap<String, Composition>,
}

fn path() -> Option<PathBuf> {
    config::dir().map(|d| d.join(FILE))
}

/// Les compositions enregistrées, par nom.
pub fn load() -> Result<BTreeMap<String, Composition>, String> {
    path().map_or_else(|| Ok(BTreeMap::new()), |p| read(&p))
}

/// Celle de ce nom.
pub fn named(name: &str) -> Result<Composition, String> {
    load()?
        .remove(name)
        .ok_or_else(|| hyprdesk_i18n::tr!("composition inconnue : {n}", n = name))
}

/// Enregistre une composition, à la place de celle du même nom.
pub fn store(name: &str, c: Composition) -> Result<(), String> {
    change(|all| {
        all.insert(name.to_owned(), c);
    })
}

pub fn forget(name: &str) -> Result<(), String> {
    change(|all| {
        all.remove(name);
    })
}

fn change(f: impl FnOnce(&mut BTreeMap<String, Composition>)) -> Result<(), String> {
    let path = path().ok_or_else(|| tr("aucun dossier de réglages").to_owned())?;
    // Un fichier illisible n'est jamais remplacé : il peut se réparer.
    let mut all = read(&path)?;
    f(&mut all);
    write(&path, all)
}

fn read(path: &Path) -> Result<BTreeMap<String, Composition>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("{} : {e}", path.display())),
    };
    parse(&text).map_err(|e| format!("{} : {e}", path.display()))
}

fn parse(text: &str) -> Result<BTreeMap<String, Composition>, String> {
    let book: Book = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if book.version != VERSION {
        return Err(tr("écrit par une autre version de KTerm").to_owned());
    }
    Ok(book.compositions)
}

fn write(path: &Path, compositions: BTreeMap<String, Composition>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&Book {
        version: VERSION,
        compositions,
    })
    .map_err(|e| e.to_string())?;
    // Ce qui ne se relirait pas (arbre trop profond) ne remplace rien.
    parse(&text)?;
    let fail = |e: std::io::Error| format!("{} : {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let tmp = path.with_extension("json.new");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    // Une ligne de commande peut en dire long : pour l'utilisateur seul.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.write_all(b"\n")?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(cwd: &str) -> Saved {
        Saved {
            cwd: Some(cwd.into()),
            ..Saved::default()
        }
    }

    /// 1 | (2 - 3), proportions comprises : relevé, écrit, relu, rouvert.
    #[test]
    fn l_arbre_revient_tel_quel() {
        let (mut state, one) = pane_grid::State::new("/1".to_owned());
        let (two, split) = state.split(Axis::Vertical, one, "/2".to_owned()).unwrap();
        state.resize(split, 0.3);
        let (_, split) = state.split(Axis::Horizontal, two, "/3".to_owned()).unwrap();
        state.resize(split, 0.6);
        let mut leaf = |p, cwd: &String| {
            Some(Saved {
                focused: p == two,
                ..saved(cwd)
            })
        };
        let node = Node::capture(&state, &mut leaf).unwrap();
        let text = serde_json::to_string(&node).unwrap();
        let read: Node = serde_json::from_str(&text).unwrap();
        assert_eq!(read, node);
        let again = pane_grid::State::with_configuration(
            read.configuration(&mut |s| s.cwd.clone().unwrap().display().to_string()),
        );
        let places = |s: &pane_grid::State<String>| {
            let size = iced::Size::new(1000.0, 800.0);
            let mut v: Vec<_> = s
                .layout()
                .pane_regions(0.0, 0.0, size)
                .into_iter()
                .map(|(p, r)| (s.get(p).unwrap().clone(), r))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        assert_eq!(places(&again), places(&state));
        assert_eq!(node.panes(), 3);
    }

    /// Un partage écrit à la main hors des bornes laisse voir les deux côtés.
    #[test]
    fn proportions_bornees() {
        let n: Node = serde_json::from_str(
            r#"{"split":{"side":"right","ratio":7.0,"a":{"pane":{}},"b":{"pane":{}}}}"#,
        )
        .unwrap();
        let Configuration::Split { ratio, .. } = n.configuration(&mut |_| ()) else {
            panic!()
        };
        assert!((ratio - (1.0 - MIN_RATIO)).abs() < 1e-6);
    }

    #[test]
    fn fichier_relu_et_protege() {
        let dir = std::env::temp_dir().join(format!("hyprterm-compo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(FILE);
        assert_eq!(read(&path), Ok(BTreeMap::new()));
        let c = Composition {
            size: Some([1200.0, 700.0]),
            active: 1,
            tabs: vec![
                Node::Pane(saved("/été")),
                Node::Pane(Saved {
                    command: vec!["ssh".into(), "web1".into()],
                    tint: Some(Tint::Teal),
                    ..Saved::default()
                }),
            ],
        };
        let all = BTreeMap::from([("Travail".to_owned(), c)]);
        write(&path, all.clone()).unwrap();
        assert_eq!(read(&path), Ok(all.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Trop profond pour être relu : refusé, le fichier reste.
        let mut deep = Node::Pane(Saved::default());
        for _ in 0..100 {
            deep = Node::Split {
                side: Side::Right,
                ratio: 0.5,
                a: Box::new(deep),
                b: Box::new(Node::Pane(Saved::default())),
            };
        }
        let bad = Composition {
            size: None,
            active: 0,
            tabs: vec![deep],
        };
        assert!(write(&path, BTreeMap::from([("x".to_owned(), bad)])).is_err());
        assert_eq!(read(&path), Ok(all));
        // Illisible, ou d'une autre version : une erreur, pas une liste vide.
        std::fs::write(&path, "{").unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, r#"{"version":9,"compositions":{}}"#).unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
