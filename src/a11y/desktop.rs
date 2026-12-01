//! Réglages d'accessibilité de hyprdesk portés aux applications (MLG-483).
//!
//! Contraste renforcé, mouvement réduit, taille du texte et lecteur d'écran
//! ne s'arrêtent pas aux surfaces de hyprdesk. Ils passent aux applications
//! par les clés GSettings que lit le bureau freedesktop :
//!
//! - `org.gnome.desktop.a11y.interface high-contrast` : xdg-desktop-portal-gtk
//!   en tire `org.freedesktop.appearance contrast` (portail Settings), lu par
//!   GTK 4, libadwaita et Qt 6 ; GTK 3 le lit aussi directement ;
//! - `org.gnome.desktop.interface enable-animations` : GTK (gtk-enable-
//!   animations), libadwaita et les applications qui suivent le portail ;
//! - `org.gnome.desktop.interface text-scaling-factor` : GTK, Firefox,
//!   Chromium et Electron sous GTK ;
//! - `org.gnome.desktop.a11y.applications screen-reader-enabled` et
//!   `org.gnome.desktop.interface toolkit-accessibility` : le lanceur du bus
//!   AT-SPI (`at-spi-bus-launcher`) en tire `org.a11y.Status`
//!   (`ScreenReaderEnabled`, `IsEnabled`), et les boîtes à outils ouvrent
//!   leur arbre d'accessibilité.
//!
//! Le lecteur d'écran lui-même (Orca) est un composant de session supervisé
//! ([`component`]) tant que le réglage `screen_reader` est en place.
//!
//! Les clés ne sont écrites que si hyprdesk a quelque chose à dire : au
//! démarrage, seules celles dont la valeur de hyprdesk n'est pas celle par
//! défaut (une valeur réglée ailleurs, gnome-tweaks par exemple, reste) ;
//! ensuite, celles qui changent.

use std::sync::Mutex;

use crate::config::{ComponentDef, General};

/// Nom du composant de session du lecteur d'écran.
pub const ORCA: &str = "orca";

/// Ce que hyprdesk porte aux applications.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    pub contrast: bool,
    pub reduced_motion: bool,
    pub text_scale: f32,
    pub screen_reader: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            contrast: false,
            reduced_motion: false,
            text_scale: 1.0,
            screen_reader: false,
        }
    }
}

impl Prefs {
    pub fn of(g: &General) -> Self {
        Self {
            contrast: g.increase_contrast,
            reduced_motion: g.reduced_motion,
            text_scale: g.text_scale,
            screen_reader: g.screen_reader,
        }
    }
}

/// Une clé : schéma, clé, valeur GVariant.
pub type Key = (&'static str, &'static str, String);

pub const INTERFACE: &str = "org.gnome.desktop.interface";
pub const A11Y_INTERFACE: &str = "org.gnome.desktop.a11y.interface";
pub const A11Y_APPLICATIONS: &str = "org.gnome.desktop.a11y.applications";

/// Les clés GSettings d'un jeu de réglages.
pub fn keys(p: &Prefs) -> Vec<Key> {
    vec![
        (A11Y_INTERFACE, "high-contrast", p.contrast.to_string()),
        (
            INTERFACE,
            "enable-animations",
            (!p.reduced_motion).to_string(),
        ),
        (
            INTERFACE,
            "text-scaling-factor",
            format!("{:.2}", p.text_scale.clamp(0.5, 3.0)),
        ),
        (
            A11Y_APPLICATIONS,
            "screen-reader-enabled",
            p.screen_reader.to_string(),
        ),
        (
            INTERFACE,
            "toolkit-accessibility",
            p.screen_reader.to_string(),
        ),
    ]
}

/// Les clés à écrire : celles qui diffèrent de `prev`, ou, au premier
/// passage (`prev` absent), de la valeur par défaut.
pub fn changes(prev: Option<&Prefs>, p: &Prefs) -> Vec<Key> {
    let base = keys(prev.unwrap_or(&Prefs::default()));
    keys(p)
        .into_iter()
        .zip(base)
        .filter(|(k, b)| !crate::gsettings::same(&k.2, &b.2))
        .map(|(k, _)| k)
        .collect()
}

static LAST: Mutex<Option<Prefs>> = Mutex::new(None);

/// Porte les réglages aux applications (bloquant : lance `gsettings`) ; rend
/// les clés écrites. Une clé déjà à la bonne valeur n'est pas réécrite.
pub fn sync(p: Prefs) -> Result<Vec<String>, String> {
    let prev = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        last.replace(p)
    };
    let mut done = Vec::new();
    let mut errors = Vec::new();
    for (schema, key, value) in changes(prev.as_ref(), &p) {
        match crate::gsettings::get(schema, key) {
            None => continue,
            Some(cur) if crate::gsettings::same(&cur, &value) => continue,
            Some(_) => {}
        }
        match crate::gsettings::set(schema, key, &value) {
            Ok(()) => done.push(format!("{schema} {key} {value}")),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(done)
    } else {
        Err(errors.join(" ; "))
    }
}

/// Orca est installé.
pub fn orca_installed() -> bool {
    crate::launch::executable(ORCA)
}

/// Le lecteur d'écran, composant de session : lancé quand le réglage est en
/// place et Orca installé. `--replace` prend la place d'un Orca lancé à la
/// main, pour qu'il n'y en ait qu'un.
pub fn component(screen_reader: bool) -> Option<ComponentDef> {
    (screen_reader && orca_installed()).then(|| ComponentDef {
        name: ORCA.into(),
        exec: "orca --replace".into(),
        restart: true,
    })
}

/// État du lecteur d'écran, pour les Réglages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub orca: bool,
    /// Un Orca tourne (lancé par hyprdesk ou non).
    pub running: bool,
    /// `org.a11y.Status` : un lecteur d'écran est annoncé aux applications.
    pub announced: Option<bool>,
    /// `toolkit-accessibility` : les boîtes à outils ouvrent leur arbre.
    pub toolkits: Option<bool>,
}

/// Lit l'état (bloquant : processus et `gsettings`).
pub fn status() -> Status {
    let running = crate::procfs::mine().iter().any(|p| p.comm() == ORCA);
    Status {
        orca: orca_installed(),
        running,
        announced: crate::gsettings::get_bool(A11Y_APPLICATIONS, "screen-reader-enabled"),
        toolkits: crate::gsettings::get_bool(INTERFACE, "toolkit-accessibility"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premier_passage_seulement_ce_qui_change_du_defaut() {
        assert!(changes(None, &Prefs::default()).is_empty());
        let p = Prefs {
            contrast: true,
            text_scale: 1.25,
            ..Prefs::default()
        };
        let c = changes(None, &p);
        assert_eq!(
            c,
            vec![
                (A11Y_INTERFACE, "high-contrast", "true".to_string()),
                (INTERFACE, "text-scaling-factor", "1.25".to_string()),
            ]
        );
    }

    #[test]
    fn ensuite_ce_qui_change() {
        let a = Prefs {
            contrast: true,
            ..Prefs::default()
        };
        // Retour au défaut : la clé est remise.
        let c = changes(Some(&a), &Prefs::default());
        assert_eq!(
            c,
            vec![(A11Y_INTERFACE, "high-contrast", "false".to_string())]
        );
        let b = Prefs {
            reduced_motion: true,
            screen_reader: true,
            ..a
        };
        let c = changes(Some(&a), &b);
        assert_eq!(
            c.iter().map(|k| k.1).collect::<Vec<_>>(),
            [
                "enable-animations",
                "screen-reader-enabled",
                "toolkit-accessibility"
            ]
        );
        assert_eq!(c[0].2, "false");
    }

    #[test]
    fn orca_seulement_si_demande() {
        assert!(component(false).is_none());
    }
}
