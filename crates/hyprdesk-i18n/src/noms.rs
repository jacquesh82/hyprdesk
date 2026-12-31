//! Les textes de l'interface au nom du bureau qui tourne : hyprdesk, ou
//! kinesis_desktop (MLG-793).

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use hyprdesk_compositeur::bureau::{Bureau, bureau};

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

const DOSSIER_HYPR: &str = ".config/hypr";
const A_NOMMER: [&str; 5] = [
    "hyprdesk",
    "Hyprland",
    "hyprland.lua",
    "settings.lua",
    DOSSIER_HYPR,
];

fn nommé(s: &str) -> String {
    if s.starts_with("--") || s.starts_with('#') {
        return s.to_string();
    }
    // Les réglages du bureau y sont dans la base de Kinesis, et ce qui les
    // accompagne avec les données. HyprTerm garde son settings.lua.
    let s = if s.contains("hyprterm") {
        s.to_string()
    } else {
        s.replace(
            "~/.config/hypr/hyprdesk/",
            "~/.local/share/kinesis_desktop/",
        )
        .replace(
            "~/.config/hypr/hyprdesk.lua",
            "~/.config/kinesis/kinesis.db",
        )
        .replace("settings.lua", "kinesis.db")
        .replace(", configuré en Lua", ", réglé dans une base")
        .replace(", configured in Lua", ", set in a database")
    };
    let s = dossier(&s.replace("hyprland.lua", Bureau::Kinesis.fichier()));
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

/// `s`, le dossier de Hyprland remplacé par celui de Kinesis, avec ou sans
/// barre à la fin.
fn dossier(s: &str) -> String {
    let mut parts = s.split(DOSSIER_HYPR);
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        // « .config/hyprpanel » est un autre dossier.
        out.push_str(if p.starts_with(|c: char| c.is_alphanumeric()) {
            DOSSIER_HYPR
        } else {
            ".config/kinesis"
        });
        out.push_str(p);
    }
    out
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
            (
                "Dans ~/.config/hypr : hyprland.lua",
                "Dans ~/.config/kinesis : kinesis.lua",
            ),
            ("~/.config/hyprpanel", "~/.config/hyprpanel"),
            // Ses réglages sont dans la base, ses fichiers avec les données.
            ("Réglé dans settings.lua.", "Réglé dans kinesis.db."),
            (
                "sinon ~/.config/hypr/hyprdesk.lua",
                "sinon ~/.config/kinesis/kinesis.db",
            ),
            (
                "dans ~/.config/hypr/hyprdesk/sauvegardes ;",
                "dans ~/.local/share/kinesis_desktop/sauvegardes ;",
            ),
            (
                "hyprterm config set (settings.lua)",
                "hyprterm config set (settings.lua)",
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
