//! Quel bureau tourne : hyprdesk, sur Hyprland, ou kinesis_desktop, sur
//! Kinesis (MLG-793). Le même code, deux paquets : le nom, la configuration et
//! les chemins en dépendent.
//!
//! Le paquet kinesis_desktop tient dans [`DOSSIER`] : un programme lancé de là
//! est à lui, quelle que soit la session. Ailleurs (compilation du dépôt,
//! HyprFiles, HyprTerm…), la signature de la session le dit : Kinesis nomme la
//! sienne `kinesis…`. Un helper lancé en root par pkexec n'a pas de session :
//! seul son dossier compte.
//!
//! Ici, et non dans hyprdesk : les programmes dédiés et les applications s'en
//! servent aussi, et les textes portent ce nom.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Dossier du paquet kinesis_desktop : ses programmes, Kinesis et son
/// `hyprctl`. Rien n'y est commun avec le paquet hyprdesk, les deux
/// s'installent côte à côte.
pub const DOSSIER: &str = "/usr/lib/kinesis_desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bureau {
    /// Sur Hyprland.
    Hyprdesk,
    /// Sur Kinesis.
    Kinesis,
}

impl Bureau {
    /// Son nom, qui est aussi sa commande.
    pub fn nom(self) -> &'static str {
        match self {
            Bureau::Hyprdesk => "hyprdesk",
            Bureau::Kinesis => "kinesis_desktop",
        }
    }

    /// Le dossier de sa configuration, sous `~/.config`.
    pub fn dossier(self) -> &'static str {
        match self {
            Bureau::Hyprdesk => "hypr",
            Bureau::Kinesis => "kinesis",
        }
    }

    /// Le fichier que son compositeur lit, dans ce dossier.
    pub fn fichier(self) -> &'static str {
        match self {
            Bureau::Hyprdesk => "hyprland.lua",
            Bureau::Kinesis => "kinesis.lua",
        }
    }
}

fn du_paquet(exe: Option<&Path>) -> bool {
    exe.and_then(Path::parent) == Some(Path::new(DOSSIER))
}

fn lequel(exe: Option<&Path>, signature: Option<&str>) -> Bureau {
    if du_paquet(exe) || signature.is_some_and(|s| s.starts_with("kinesis")) {
        Bureau::Kinesis
    } else {
        Bureau::Hyprdesk
    }
}

/// Vrai si ce programme vient du paquet kinesis_desktop.
pub fn paquet_kinesis() -> bool {
    static P: OnceLock<bool> = OnceLock::new();
    *P.get_or_init(|| du_paquet(std::env::current_exe().ok().as_deref()))
}

/// Le bureau de ce programme.
pub fn bureau() -> Bureau {
    static B: OnceLock<Bureau> = OnceLock::new();
    *B.get_or_init(|| {
        lequel(
            std::env::current_exe().ok().as_deref(),
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
        )
    })
}

/// Le dossier de configuration de ce bureau (`~/.config/hypr` ou
/// `~/.config/kinesis`).
pub fn dossier_config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join(bureau().dossier())
}

/// Un texte de l'interface, au nom de ce bureau. Les catalogues disent
/// « hyprdesk » et « Hyprland » ; chez kinesis_desktop, son nom, son
/// compositeur, sa commande et ses fichiers prennent la place. Les noms de
/// fichiers (`hyprdesk.lua`, `hyprdesk-lock`), communs aux deux, restent, comme
/// les commentaires écrits dans une configuration : le bureau y relit ses
/// repères (« -- Généré par hyprdesk »).
pub(crate) fn nommer(s: &str) -> &str {
    if bureau() == Bureau::Hyprdesk {
        return s;
    }
    static FAITS: OnceLock<RwLock<HashMap<String, &'static str>>> = OnceLock::new();
    if !A_NOMMER.iter().any(|m| s.contains(m)) {
        return s;
    }
    let faits = FAITS.get_or_init(Default::default);
    if let Some(t) = faits.read().ok().and_then(|f| f.get(s).copied()) {
        return t;
    }
    // Les textes viennent des catalogues : en nombre fini, gardés une fois.
    let t: &'static str = Box::leak(nommé(s).into_boxed_str());
    if let Ok(mut f) = faits.write() {
        f.insert(s.to_string(), t);
    }
    t
}

const A_NOMMER: [&str; 4] = ["hyprdesk", "Hyprland", "hyprland.lua", ".config/hypr/"];

fn nommé(s: &str) -> String {
    if s.starts_with("--") || s.starts_with('#') {
        return s.to_string();
    }
    let s = s
        .replace("hyprland.lua", Bureau::Kinesis.fichier())
        .replace(".config/hypr/", ".config/kinesis/");
    // Un h s'élide, pas un k.
    let s = mot(
        &s.replace("qu'hyprdesk", "que hyprdesk"),
        "hyprdesk",
        Bureau::Kinesis.nom(),
    );
    // Un texte qui nomme déjà les deux compositeurs les distingue.
    if s.contains("Kinesis") {
        return s;
    }
    mot(
        &s.replace("d'Hyprland", "de Hyprland")
            .replace("qu'Hyprland", "que Hyprland"),
        "Hyprland",
        "Kinesis",
    )
}

/// `s`, le mot `de` remplacé par `par` là où il est seul : ni partie d'un nom
/// de fichier ou de programme, ni morceau d'une adresse.
fn mot(s: &str, de: &str, par: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut reste = s;
    let lie = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
    while let Some(i) = reste.find(de) {
        let (avant, suite) = (&reste[..i], &reste[i + de.len()..]);
        out.push_str(avant);
        let mut apres = suite.chars();
        let seul = !out.ends_with(|c| lie(c) || matches!(c, '.' | ':'))
            && match apres.next() {
                Some('.' | ':') => !apres.next().is_some_and(char::is_alphanumeric),
                Some(c) => !lie(c),
                None => true,
            };
        out.push_str(if seul { par } else { de });
        reste = suite;
    }
    out.push_str(reste);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_paquet_puis_la_session() {
        let paquet = Path::new("/usr/lib/kinesis_desktop/hyprdesk");
        let autre = Path::new("/usr/bin/hyprdesk");
        assert_eq!(lequel(Some(paquet), None), Bureau::Kinesis);
        assert_eq!(lequel(Some(paquet), Some("4b07_1_2")), Bureau::Kinesis);
        assert_eq!(lequel(Some(autre), Some("kinesis_1_2")), Bureau::Kinesis);
        assert_eq!(lequel(Some(autre), Some("4b07_1_2")), Bureau::Hyprdesk);
        assert_eq!(lequel(Some(autre), None), Bureau::Hyprdesk);
        assert_eq!(lequel(None, Some("")), Bureau::Hyprdesk);
    }

    #[test]
    fn les_textes_prennent_son_nom() {
        for (texte, attendu) in [
            ("hyprdesk doctor", "kinesis_desktop doctor"),
            ("Relancer hyprdesk.", "Relancer kinesis_desktop."),
            ("hyprdesk : {e}", "kinesis_desktop : {e}"),
            ("hyprdesk: {e}", "kinesis_desktop: {e}"),
            (
                "« hyprdesk », l'hyprdesk",
                "« kinesis_desktop », l'kinesis_desktop",
            ),
            // Fichiers, programmes et adresses : inchangés.
            (
                "hyprdesk.lua et hyprdesk-lock",
                "hyprdesk.lua et hyprdesk-lock",
            ),
            ("/usr/bin/hyprdesk", "/usr/bin/hyprdesk"),
            ("github.com/x/hyprdesk", "github.com/x/hyprdesk"),
            ("hyprdesk:Hyprland", "hyprdesk:Hyprland"),
            (
                "~/.config/hypr/hyprland.lua, lu par hyprdesk",
                "~/.config/kinesis/kinesis.lua, lu par kinesis_desktop",
            ),
            ("rien à changer", "rien à changer"),
            // Le compositeur, sauf dans un texte qui nomme déjà les deux.
            ("Effets de Hyprland", "Effets de Kinesis"),
            ("rien d'Hyprland", "rien de Kinesis"),
            ("ce qu'hyprdesk tient", "ce que kinesis_desktop tient"),
            ("start-hyprland, Hyprland.", "start-hyprland, Kinesis."),
            (
                "Ni Hyprland, ni Kinesis : hyprdesk",
                "Ni Hyprland, ni Kinesis : kinesis_desktop",
            ),
            // Les repères relus dans les fichiers.
            (
                "-- Généré par hyprdesk ({page})",
                "-- Généré par hyprdesk ({page})",
            ),
        ] {
            assert_eq!(nommé(texte), attendu);
        }
    }
}
