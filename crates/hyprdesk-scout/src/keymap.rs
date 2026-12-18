//! Jeux de raccourcis clavier (MLG-559) : celui de HyprFiles, ou ceux de
//! l'Explorateur Windows, du Finder (⌘ devient Ctrl : Super appartient à
//! Hyprland) et de Nautilus.
//!
//! Une seule table par jeu sert à la fois au clavier et aux libellés des
//! menus, des bulles et de la visite : ce qui s'affiche est ce qui marche.
//! Le jeu choisi passe d'abord ; la table commune complète ensuite, sauf
//! quand le jeu a déjà pris la touche (Entrée renomme dans le Finder).

use crate::{locale::Lang, model::Mode};
use iced::keyboard::{
    Key, Modifiers,
    key::{Code, Named, Physical},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keymap {
    #[default]
    Hyprfiles,
    Explorer,
    Finder,
    Nautilus,
}

/// Ce qu'une touche demande, avant de tenir compte du contexte (dans la
/// corbeille, « Mettre à la corbeille » devient « Supprimer définitivement »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Back,
    Forward,
    Parent,
    Home,
    Open,
    Rename,
    Properties,
    Trash,
    Erase,
    EmptyTrash,
    NewFolder,
    NewWindow,
    NewTab,
    ReopenTab,
    CloseTab,
    EditPath,
    Search,
    Hidden,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Duplicate,
    Reload,
    QuickLook,
    Palette,
    Favorite,
    Tour,
    Actions,
    View(Mode),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Split,
    Sidebar,
    Inspector,
}

#[derive(Debug, Clone, Copy)]
enum K {
    N(Named),
    C(&'static str),
}

const C: u8 = 1;
const A: u8 = 2;
const S: u8 = 4;

type Binding = (u8, K, Command);

use Command::*;
use K::{C as Ch, N};

const COMMON: &[Binding] = &[
    (0, N(Named::Enter), Open),
    (0, N(Named::Space), QuickLook),
    (0, N(Named::Delete), Trash),
    (S, N(Named::Delete), Erase),
    (0, N(Named::F1), Tour),
    (0, N(Named::F2), Rename),
    (0, N(Named::F5), Reload),
    (0, N(Named::ContextMenu), Actions),
    (A, N(Named::ArrowLeft), Back),
    (A, N(Named::ArrowRight), Forward),
    (A, N(Named::ArrowUp), Parent),
    (A, N(Named::Home), Home),
    (A, N(Named::Enter), Properties),
    (C, Ch("t"), NewTab),
    (C | S, Ch("t"), ReopenTab),
    (C, Ch("w"), CloseTab),
    (C, Ch("n"), NewWindow),
    (C | S, Ch("n"), NewFolder),
    (C, Ch("l"), EditPath),
    (C, Ch("f"), Search),
    (C, Ch("h"), Hidden),
    (C, Ch("a"), SelectAll),
    (C, Ch("c"), Copy),
    (C, Ch("x"), Cut),
    (C, Ch("v"), Paste),
    (C, Ch("z"), Undo),
    (C | S, Ch("z"), Redo),
    (C, Ch("y"), Redo),
    (C, Ch("d"), Favorite),
    (C, Ch("p"), Palette),
    (C, Ch("1"), View(Mode::Icons)),
    (C, Ch("2"), View(Mode::List)),
    (C, Ch("3"), View(Mode::Columns)),
    (C, Ch("4"), View(Mode::Gallery)),
    (C, Ch("5"), Split),
    (C, Ch("+"), ZoomIn),
    (C | S, Ch("+"), ZoomIn),
    // La touche du « + » sans Maj (clavier français, américain).
    (C, Ch("="), ZoomIn),
    (C | S, Ch("="), ZoomIn),
    (C, Ch("-"), ZoomOut),
    (C, Ch("0"), ZoomReset),
];

/// HyprFiles : la table commune, et Retour arrière remonte d'un dossier.
const HYPRFILES: &[Binding] = &[(0, N(Named::Backspace), Parent)];

/// Explorateur Windows 10/11 : Retour arrière revient au dossier précédent.
const EXPLORER: &[Binding] = &[
    (0, N(Named::Backspace), Back),
    (A, Ch("d"), EditPath),
    (0, N(Named::F4), EditPath),
    (C, Ch("e"), Search),
    (0, N(Named::F3), Search),
    (C, Ch("d"), Trash),
    (C, Ch("r"), Reload),
    (A, Ch("p"), Inspector),
    (C | S, Ch("2"), View(Mode::Icons)),
    (C | S, Ch("6"), View(Mode::List)),
];

/// Finder, ⌘ lu comme Ctrl. Entrée renomme, Ctrl+↓ ouvre.
const FINDER: &[Binding] = &[
    (C, Ch("["), Back),
    (C, Ch("]"), Forward),
    (C, N(Named::ArrowUp), Parent),
    (C, N(Named::ArrowDown), Open),
    (C, Ch("o"), Open),
    (0, N(Named::Enter), Rename),
    (C, Ch("i"), Properties),
    (C, N(Named::Backspace), Trash),
    (C | A, N(Named::Backspace), Erase),
    (C | S, N(Named::Backspace), EmptyTrash),
    (C | S, Ch("."), Hidden),
    (C | S, Ch("g"), EditPath),
    (C | S, Ch("h"), Home),
    (C, Ch("d"), Duplicate),
    (C, Ch("y"), QuickLook),
    (C | A, Ch("s"), Sidebar),
];

/// GNOME Files : Retour arrière n'y navigue plus (seulement Alt+flèches).
const NAUTILUS: &[Binding] = &[
    (A, N(Named::ArrowDown), Open),
    (C, Ch("i"), Properties),
    (C, Ch("r"), Reload),
    (0, N(Named::F9), Sidebar),
    (C, Ch("1"), View(Mode::List)),
    (C, Ch("2"), View(Mode::Icons)),
];

impl Keymap {
    pub const ALL: [Self; 4] = [
        Self::Hyprfiles,
        Self::Explorer,
        Self::Finder,
        Self::Nautilus,
    ];

    pub fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Hyprfiles => "HyprFiles",
            Self::Explorer => lang.get("Explorer"),
            Self::Finder => "Finder",
            Self::Nautilus => "Nautilus",
        }
    }

    fn own(self) -> &'static [Binding] {
        match self {
            Self::Hyprfiles => HYPRFILES,
            Self::Explorer => EXPLORER,
            Self::Finder => FINDER,
            Self::Nautilus => NAUTILUS,
        }
    }

    fn bindings(self) -> impl Iterator<Item = &'static Binding> {
        self.own().iter().chain(COMMON)
    }

    /// La commande d'une touche, s'il y en a une dans ce jeu.
    pub fn resolve(self, key: &Key, modifiers: Modifiers) -> Option<Command> {
        let mods = [
            (modifiers.control(), C),
            (modifiers.alt(), A),
            (modifiers.shift(), S),
        ]
        .into_iter()
        .filter(|&(down, _)| down)
        .fold(0, |mods, (_, bit)| mods | bit);
        self.bindings()
            .find(|(want, k, _)| *want == mods && same(*k, key))
            .map(|&(_, _, command)| command)
    }

    /// Le premier raccourci qui déclenche vraiment `command` dans ce jeu
    /// (une touche reprise par le jeu ne s'affiche plus pour l'ancienne
    /// commande), en clair dans la langue de l'interface.
    pub fn label(self, command: Command, lang: Lang) -> Option<&'static str> {
        let &(mods, key, _) = self
            .bindings()
            .find(|&&(mods, key, cmd)| cmd == command && self.lookup(mods, key) == Some(command))?;
        Some(intern(chord(mods, key, lang)))
    }

    fn lookup(self, mods: u8, key: K) -> Option<Command> {
        self.bindings()
            .find(|&&(want, k, _)| want == mods && same_k(k, key))
            .map(|&(_, _, command)| command)
    }
}

/// La touche d'un raccourci. Avec Ctrl, les chiffres comptent aussi là où
/// ils demandent Maj (rangée d'un clavier français) et sur le pavé
/// numérique : iced y donne « à » ou « Inser » pour le 0.
pub fn pressed(key: Key, typed: Key, physical: Physical, modifiers: Modifiers) -> Key {
    if !modifiers.control() {
        return key;
    }
    if let Key::Character(c) = &typed
        && c.len() == 1
        && c.as_bytes()[0].is_ascii_digit()
    {
        return typed;
    }
    let Key::Character(c) = &key else { return key };
    // Le « - » d'un clavier français est sur la touche du 6.
    if c.is_ascii() && !matches!(c.as_str(), "&" | "\"" | "'" | "(" | "_") {
        return key;
    }
    let Physical::Code(code) = physical else {
        return key;
    };
    let digit = match code {
        Code::Digit0 => "0",
        Code::Digit1 => "1",
        Code::Digit2 => "2",
        Code::Digit3 => "3",
        Code::Digit4 => "4",
        Code::Digit5 => "5",
        Code::Digit6 => "6",
        Code::Digit7 => "7",
        Code::Digit8 => "8",
        Code::Digit9 => "9",
        _ => return key,
    };
    Key::Character(digit.into())
}

fn same(want: K, key: &Key) -> bool {
    match (want, key.as_ref()) {
        (K::N(want), Key::Named(named)) => want == named,
        (K::C(want), Key::Character(c)) => want.eq_ignore_ascii_case(c),
        _ => false,
    }
}

fn same_k(a: K, b: K) -> bool {
    match (a, b) {
        (K::N(a), K::N(b)) => a == b,
        (K::C(a), K::C(b)) => a.eq_ignore_ascii_case(b),
        _ => false,
    }
}

fn chord(mods: u8, key: K, lang: Lang) -> String {
    let fr = lang.french();
    let mut out = String::new();
    if mods & C != 0 {
        out.push_str("Ctrl+");
    }
    if mods & A != 0 {
        out.push_str("Alt+");
    }
    if mods & S != 0 {
        out.push_str(if fr { "Maj+" } else { "Shift+" });
    }
    match key {
        K::C(c) => out.push_str(&c.to_uppercase()),
        K::N(named) => out.push_str(match named {
            Named::Enter => {
                if fr {
                    "Entrée"
                } else {
                    "Enter"
                }
            }
            Named::Backspace => {
                if fr {
                    "Retour arrière"
                } else {
                    "Backspace"
                }
            }
            Named::Delete => {
                if fr {
                    "Suppr"
                } else {
                    "Del"
                }
            }
            Named::Space => {
                if fr {
                    "Espace"
                } else {
                    "Space"
                }
            }
            Named::Home => {
                if fr {
                    "Origine"
                } else {
                    "Home"
                }
            }
            Named::ContextMenu => "Menu",
            Named::ArrowUp => "↑",
            Named::ArrowDown => "↓",
            Named::ArrowLeft => "←",
            Named::ArrowRight => "→",
            Named::F1 => "F1",
            Named::F2 => "F2",
            Named::F3 => "F3",
            Named::F4 => "F4",
            Named::F5 => "F5",
            Named::F9 => "F9",
            _ => "?",
        }),
    }
    out
}

/// Garde un libellé pour toute la durée du programme : quelques dizaines
/// au plus (jeux × commandes × deux langues).
pub fn intern(value: String) -> &'static str {
    use std::{collections::HashSet, sync::Mutex};
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_with(HashSet::new);
    if let Some(&known) = seen.get(value.as_str()) {
        return known;
    }
    let leaked: &'static str = Box::leak(value.into_boxed_str());
    seen.insert(leaked);
    leaked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(keymap: Keymap, key: Key, mods: Modifiers) -> Option<Command> {
        keymap.resolve(&key, mods)
    }

    #[test]
    fn backspace_suit_le_jeu() {
        let back = || Key::Named(Named::Backspace);
        let none = Modifiers::empty();
        assert_eq!(press(Keymap::Hyprfiles, back(), none), Some(Parent));
        assert_eq!(press(Keymap::Explorer, back(), none), Some(Back));
        assert_eq!(press(Keymap::Finder, back(), none), None);
        assert_eq!(press(Keymap::Finder, back(), Modifiers::CTRL), Some(Trash));
        assert_eq!(press(Keymap::Nautilus, back(), none), None);
    }

    #[test]
    fn le_jeu_passe_avant_la_table_commune() {
        let enter = Key::Named(Named::Enter);
        assert_eq!(
            press(Keymap::Finder, enter.clone(), Modifiers::empty()),
            Some(Rename)
        );
        assert_eq!(
            press(Keymap::Hyprfiles, enter, Modifiers::empty()),
            Some(Open)
        );
        let d = Key::Character("d".into());
        assert_eq!(
            press(Keymap::Explorer, d.clone(), Modifiers::CTRL),
            Some(Trash)
        );
        assert_eq!(press(Keymap::Nautilus, d, Modifiers::CTRL), Some(Favorite));
        // Majuscule ou non : la lettre compte, Maj est un modificateur.
        let n = Key::Character("N".into());
        assert_eq!(
            press(Keymap::Hyprfiles, n, Modifiers::CTRL | Modifiers::SHIFT),
            Some(NewFolder)
        );
    }

    #[test]
    fn libelle_de_la_touche_qui_marche() {
        let en = Lang::default();
        assert_eq!(Keymap::Hyprfiles.label(Parent, en), Some("Backspace"));
        assert_eq!(Keymap::Nautilus.label(Parent, en), Some("Alt+↑"));
        assert_eq!(Keymap::Finder.label(Parent, en), Some("Ctrl+↑"));
        // Entrée renomme dans le Finder : Ouvrir montre Ctrl+↓.
        assert_eq!(Keymap::Finder.label(Open, en), Some("Ctrl+↓"));
        // Ctrl+D jette à la corbeille dans l'Explorateur : plus de favori.
        assert_eq!(Keymap::Explorer.label(Favorite, en), None);
        assert_eq!(Keymap::Hyprfiles.label(NewFolder, en), Some("Ctrl+Shift+N"));
    }

    /// MLG-580 : Alt+Début ramène au dossier personnel dans tous les jeux ;
    /// le Finder garde en plus Ctrl+Maj+H, qu'il montre.
    #[test]
    fn alt_debut_ramene_au_dossier_personnel() {
        let home = || Key::Named(Named::Home);
        for keymap in Keymap::ALL {
            assert_eq!(
                press(keymap, home(), Modifiers::ALT),
                Some(Home),
                "{keymap:?}"
            );
        }
        let en = Lang::default();
        assert_eq!(Keymap::Hyprfiles.label(Home, en), Some("Alt+Home"));
        assert_eq!(Keymap::Finder.label(Home, en), Some("Ctrl+Shift+H"));
    }

    #[test]
    fn zoom_dans_tous_les_jeux() {
        let key = |c: &str| Key::Character(c.into());
        for keymap in Keymap::ALL {
            for (c, mods, command) in [
                ("+", Modifiers::CTRL, ZoomIn),
                ("=", Modifiers::CTRL, ZoomIn),
                ("=", Modifiers::CTRL | Modifiers::SHIFT, ZoomIn),
                ("-", Modifiers::CTRL, ZoomOut),
                ("0", Modifiers::CTRL, ZoomReset),
            ] {
                assert_eq!(press(keymap, key(c), mods), Some(command), "{keymap:?} {c}");
            }
        }
        let en = Lang::default();
        assert_eq!(Keymap::Hyprfiles.label(ZoomIn, en), Some("Ctrl++"));
    }

    /// Clavier français : la rangée donne « & é " ' ( - è _ ç à » sans Maj.
    #[test]
    fn chiffres_du_clavier_francais_et_du_pave() {
        let ch = |c: &str| Key::Character(c.into());
        let seen = |key: &str, code, mods| pressed(ch(key), ch(key), Physical::Code(code), mods);
        let ctrl = Modifiers::CTRL;
        assert_eq!(seen("à", Code::Digit0, ctrl), ch("0"));
        assert_eq!(seen("&", Code::Digit1, ctrl), ch("1"));
        assert_eq!(seen("\"", Code::Digit3, ctrl), ch("3"));
        assert_eq!(seen("(", Code::Digit5, ctrl), ch("5"));
        // Le « - » reste lui-même : il réduit.
        assert_eq!(seen("-", Code::Digit6, ctrl), ch("-"));
        assert_eq!(seen("à", Code::Digit0, Modifiers::empty()), ch("à"));
        assert_eq!(seen("l", Code::KeyL, ctrl), ch("l"));
        // Pavé numérique verrouillé : Inser, qui tape 0.
        let insert = Key::Named(Named::Insert);
        let pad = Physical::Code(Code::Numpad0);
        assert_eq!(pressed(insert.clone(), ch("0"), pad, ctrl), ch("0"));
        assert_eq!(pressed(insert.clone(), insert.clone(), pad, ctrl), insert);
    }

    #[test]
    fn chaque_commande_affichee_se_declenche() {
        for keymap in Keymap::ALL {
            for &(mods, key, command) in keymap.bindings() {
                if keymap.lookup(mods, key) == Some(command) {
                    assert!(keymap.label(command, Lang::default()).is_some());
                }
            }
        }
    }
}
