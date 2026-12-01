//! Module StreamDeck : la version logicielle d'un bloc de touches à écran
//! (Elgato Stream Deck MK. 2) pour l'écran tactile — la zone d'accueil du
//! côte à côte, la bande du profil Raccourcis, une zone d'une composition.
//!
//! Un pavé de touches carrées sur fond noir, 15 par page (5 colonnes, 3
//! rangées, comme l'appareil), 4 pages au plus : un appui lance la commande
//! de la touche, un appui long la règle. Les touches sont l'option du module
//! (`plugin_options.panorama`, clé `streamdeck.keys`) : une par ligne
//! `nom|icône|commande`, `||` pour une case libre — les cases gardent leur
//! place d'une page à l'autre.
//!
//! Ici la logique, sans interface ; la tuile est dans
//! `ui::plugins::panorama::surface::modules::streamdeck`.

use crate::config::Config;

/// Identifiant du module (au catalogue, widget d'une zone).
pub const ID: &str = "streamdeck";
/// Option des touches, sous `plugin_options.panorama`.
pub const KEYS: &str = "keys";
/// Touches d'une page : 5 colonnes × 3 rangées, comme l'appareil.
pub const COLUMNS: usize = 5;
pub const ROWS: usize = 3;
pub const PAGE: usize = COLUMNS * ROWS;
/// Pages au plus.
pub const MAX_PAGES: usize = 4;
/// Touches au plus.
pub const MAX: usize = PAGE * MAX_PAGES;
/// Icône d'une touche qui n'en a pas.
pub const DEFAULT_ICON: &str = "application-x-executable";
/// Champs d'une touche, au panneau du Stream Deck et aux Réglages : les clés
/// de leurs brouillons, dans l'ordre de saisie.
pub const NAME: &str = "name";
pub const ICON: &str = "icon";
pub const COMMAND: &str = "command";
pub const FIELDS: [&str; 3] = [NAME, ICON, COMMAND];

/// Une touche : un nom et une icône (facultatifs — une touche peut n'avoir
/// que son icône, comme sur l'appareil), et sa commande. Sans commande, c'est
/// une case libre.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub icon: String,
    pub command: String,
}

impl Key {
    /// Case libre : aucune commande.
    pub fn is_empty(&self) -> bool {
        self.command.trim().is_empty()
    }

    /// Icône montrée : la sienne, sinon celle d'un programme.
    pub fn icon(&self) -> &str {
        if self.icon.is_empty() {
            DEFAULT_ICON
        } else {
            &self.icon
        }
    }
}

/// Touches réglées.
pub fn keys(cfg: &Config) -> Vec<Key> {
    decode(&super::option(cfg, ID, KEYS))
}

/// Touches retenues : une par ligne, `nom|icône|commande`, une case libre
/// `||` (et non une ligne vide : la pose d'une option rogne les blancs, une
/// touche posée en deuxième page garderait moins de cases devant elle) ; les
/// cases libres de la fin ne sont pas écrites.
pub fn encode(keys: &[Key]) -> String {
    let last = keys
        .iter()
        .rposition(|k| !k.is_empty())
        .map_or(0, |i| i + 1);
    keys[..last]
        .iter()
        .map(|k| {
            if k.is_empty() {
                "||".to_string()
            } else {
                format!(
                    "{}|{}|{}",
                    field(&k.name, '/'),
                    field(&k.icon, ' '),
                    k.command.replace(['\n', '\r'], " ")
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Un champ d'une ligne, sans séparation ni saut : `sep` remplace le trait
/// vertical.
fn field(s: &str, sep: char) -> String {
    s.trim()
        .replace('|', &sep.to_string())
        .replace(['\n', '\r'], " ")
}

/// Touches lues d'une option retenue. La commande d'une ligne est tout ce qui
/// suit son second trait vertical (elle peut en contenir) ; une ligne vide,
/// ou sans commande, est une case libre.
pub fn decode(v: &str) -> Vec<Key> {
    let mut out: Vec<Key> = v
        .lines()
        .take(MAX)
        .map(|line| {
            let mut parts = line.splitn(3, '|');
            let name = parts.next().unwrap_or("").trim();
            let icon = parts.next().unwrap_or("").trim();
            match parts.next() {
                Some(command) if !command.trim().is_empty() => Key {
                    name: name.into(),
                    icon: icon.into(),
                    command: command.into(),
                },
                _ => Key::default(),
            }
        })
        .collect();
    while out.last().is_some_and(Key::is_empty) {
        out.pop();
    }
    out
}

/// Pages montrées : celles des touches, et une de plus quand la dernière est
/// pleine (pour en ajouter) ; une au moins.
pub fn pages(count: usize) -> usize {
    (count / PAGE + 1).min(MAX_PAGES)
}

/// Touche de la case `slot` (numérotées depuis la première page) ; `None` :
/// case libre ou au-delà du pavé.
pub fn at(keys: &[Key], slot: usize) -> Option<&Key> {
    keys.get(slot).filter(|k| !k.is_empty())
}

/// Première case libre, où va une touche ajoutée ; `None` : le pavé est plein.
pub fn free(keys: &[Key]) -> Option<usize> {
    keys.iter()
        .position(Key::is_empty)
        .or_else(|| (keys.len() < MAX).then_some(keys.len()))
}

/// Pose la touche `k` dans la case `slot` (une touche vide libère la case) ;
/// faux au-delà du pavé.
pub fn put(keys: &mut Vec<Key>, slot: usize, k: Key) -> bool {
    if slot >= MAX {
        return false;
    }
    if keys.len() <= slot {
        keys.resize(slot + 1, Key::default());
    }
    keys[slot] = k;
    true
}

/// Touches prêtes à poser (la bibliothèque du panneau d'une touche et des
/// Réglages) : (nom, icône, commande). Des commandes de hyprdesk, qui
/// n'appellent rien d'autre.
pub const GALLERY: &[(&str, &str, &str)] = &[
    (
        "Lecture",
        "media-playback-start-symbolic",
        "hyprdesk media play-pause",
    ),
    (
        "Suivant",
        "media-skip-forward-symbolic",
        "hyprdesk media next",
    ),
    (
        "Précédent",
        "media-skip-backward-symbolic",
        "hyprdesk media previous",
    ),
    (
        "Volume +",
        "audio-volume-high-symbolic",
        "hyprdesk osd volume +5",
    ),
    (
        "Volume −",
        "audio-volume-low-symbolic",
        "hyprdesk osd volume -5",
    ),
    (
        "Muet",
        "audio-volume-muted-symbolic",
        "hyprdesk osd volume toggle",
    ),
    (
        "Micro",
        "microphone-sensitivity-muted-symbolic",
        "hyprdesk osd mic toggle",
    ),
    (
        "Luminosité +",
        "display-brightness-symbolic",
        "hyprdesk osd brightness +10",
    ),
    (
        "Luminosité −",
        "display-brightness-symbolic",
        "hyprdesk osd brightness -10",
    ),
    (
        "Verrouiller",
        "system-lock-screen-symbolic",
        "hyprdesk lock",
    ),
    (
        "Veille des écrans",
        "video-display-symbolic",
        "hyprdesk screens-off",
    ),
    (
        "Mettre en veille",
        "weather-clear-night-symbolic",
        "systemctl suspend",
    ),
    (
        "Capture d'écran",
        "camera-photo-symbolic",
        "hyprdesk capture ecran",
    ),
    (
        "Capture d'une zone",
        "image-x-generic-symbolic",
        "hyprdesk capture zone",
    ),
    (
        "Enregistrer l'écran",
        "media-record-symbolic",
        "hyprdesk capture enregistrer",
    ),
    (
        "Arrêter l'enregistrement",
        "media-playback-stop-symbolic",
        "hyprdesk capture arreter",
    ),
    (
        "Ne pas déranger",
        "notifications-disabled-symbolic",
        "hyprdesk notifications dnd on",
    ),
    (
        "Réduire la fenêtre",
        "window-minimize-symbolic",
        "hyprdesk window minimize",
    ),
    (
        "Agrandir la fenêtre",
        "window-maximize-symbolic",
        "hyprdesk window maximize",
    ),
    (
        "Fermer la fenêtre",
        "window-close-symbolic",
        "hyprdesk window close",
    ),
    ("Applications", "view-app-grid-symbolic", "hyprdesk apps"),
    ("Recherche", "system-search-symbolic", "hyprdesk search"),
    ("Fichiers", "system-file-manager-symbolic", "hyprdesk files"),
    ("Terminal", "utilities-terminal", "hyprdesk term"),
    (
        "Réglages",
        "preferences-system-symbolic",
        "hyprdesk settings",
    ),
    ("Bureau", "user-desktop-symbolic", "hyprdesk toggle"),
    ("Assistant", "ai-assistant", "hyprdesk assistant"),
    (
        "Côte à côte",
        "hyprdesk-split-symbolic",
        "hyprdesk panorama split",
    ),
];

/// Touche `i` de la bibliothèque, nommée dans la langue de l'interface ;
/// `None` hors bibliothèque.
pub fn preset(i: usize) -> Option<Key> {
    GALLERY.get(i).map(|(name, icon, command)| Key {
        name: crate::i18n::tr(name).to_string(),
        icon: (*icon).into(),
        command: (*command).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panorama::modules::{CATALOGUE, with_option};

    fn key(name: &str, icon: &str, command: &str) -> Key {
        Key {
            name: name.into(),
            icon: icon.into(),
            command: command.into(),
        }
    }

    /// Une ligne par touche ; une case libre au milieu garde sa place, celles
    /// de la fin ne sont pas retenues.
    #[test]
    fn une_ligne_par_touche() {
        let keys = vec![
            key(
                "Lecture",
                "media-playback-start",
                "hyprdesk media play-pause",
            ),
            Key::default(),
            key(
                "",
                "",
                "pactl set-sink-mute @DEFAULT_SINK@ toggle | pacmd list-sinks",
            ),
            Key::default(),
            Key::default(),
        ];
        let text = encode(&keys);
        assert_eq!(
            text,
            "Lecture|media-playback-start|hyprdesk media play-pause\n||\n||pactl set-sink-mute \
             @DEFAULT_SINK@ toggle | pacmd list-sinks"
        );
        let read = decode(&text);
        assert_eq!(read.len(), 3);
        assert_eq!(read[0], keys[0]);
        assert!(read[1].is_empty());
        assert_eq!(
            read[2].command, keys[2].command,
            "le trait vertical d'une commande reste"
        );
        // Nom et icône : ni séparation ni saut. Commande sur deux lignes : une seule.
        let k = key("Son | micro\n", "audio-volume-high\n", "pactl\nset-mute");
        let clean = key("Son / micro", "audio-volume-high", "pactl set-mute");
        let read = decode(&encode(&[k]));
        assert_eq!(read.as_slice(), std::slice::from_ref(&clean));
        // Rien de réglé, ou que des cases libres.
        assert_eq!(encode(&[]), "");
        assert_eq!(encode(&[Key::default(), Key::default()]), "");
        // Une touche en deuxième position : la case libre de devant reste,
        // même une fois l'option posée (rognée).
        let saved = with_option(
            Default::default(),
            ID,
            KEYS,
            &encode(&[Key::default(), clean]),
        );
        let v = saved[crate::panorama::modules::PLUGIN][&format!("{ID}.{KEYS}")].display();
        assert_eq!(v, "||\nSon / micro|audio-volume-high|pactl set-mute");
        assert_eq!(decode(&v).len(), 2);
        assert!(decode(&v)[0].is_empty());
        assert!(decode("").is_empty());
        assert!(
            decode("\n\n||\n").is_empty(),
            "une ligne sans commande est une case libre"
        );
    }

    /// Une ligne mal formée ne perd pas les suivantes ; le pavé reste borné.
    #[test]
    fn lignes_imparfaites() {
        let read = decode("sans traits\nhyprdesk lock\nnom|icône|hyprdesk lock\n\r\na|b|");
        assert_eq!(read.len(), 3);
        assert!(
            read[0].is_empty() && read[1].is_empty(),
            "sans trois champs : case libre"
        );
        assert_eq!(read[2].command, "hyprdesk lock");
        // Un retour Windows ne reste pas dans la commande.
        assert_eq!(decode("a|b|hyprdesk lock\r\n").len(), 1);
        let many = (0..MAX + 5).map(|_| "a|b|c").collect::<Vec<_>>().join("\n");
        assert_eq!(decode(&many).len(), MAX);
    }

    /// Les pages couvrent les touches, et une de plus quand la dernière est
    /// pleine ; jamais plus de quatre.
    #[test]
    fn pages_du_pave() {
        assert_eq!(pages(0), 1);
        assert_eq!(pages(14), 1);
        assert_eq!(pages(PAGE), 2, "page pleine : la suivante se montre");
        assert_eq!(pages(PAGE + 1), 2);
        assert_eq!(pages(3 * PAGE), 4);
        assert_eq!(pages(MAX), 4, "le pavé plein n'en ouvre pas une cinquième");
    }

    /// Les touches se posent à leur case, se lisent et se libèrent.
    #[test]
    fn cases_du_pave() {
        let mut keys = Vec::new();
        assert_eq!(free(&keys), Some(0));
        assert!(
            put(&mut keys, 17, key("a", "b", "c")),
            "au-delà de la seconde page"
        );
        assert_eq!(keys.len(), 18);
        assert!(at(&keys, 16).is_none() && at(&keys, 17).is_some());
        assert!(at(&keys, 99).is_none());
        assert_eq!(free(&keys), Some(0), "la première case libre vient avant");
        assert!(!put(&mut keys, MAX, key("a", "b", "c")), "hors du pavé");
        assert!(
            put(&mut keys, 17, Key::default()),
            "une touche vide libère la case"
        );
        assert!(at(&keys, 17).is_none());
        let full = vec![key("a", "b", "c"); MAX];
        assert_eq!(free(&full), None);
        // Touches vides au milieu d'un pavé plein : elles restent des cases libres.
        let mut full = full;
        full[5] = Key::default();
        assert_eq!(free(&full), Some(5));
    }

    /// Sans réglage, le pavé est vide : une page, quinze cases libres.
    #[test]
    fn vide_sans_reglage() {
        let cfg = Config::default();
        assert!(keys(&cfg).is_empty());
        assert_eq!(pages(keys(&cfg).len()), 1);
        let all = with_option(
            std::collections::BTreeMap::new(),
            ID,
            KEYS,
            &encode(&[key("Lecture", "", "hyprdesk media play-pause")]),
        );
        let mut cfg = Config::default();
        cfg.general.plugin_options = all;
        assert_eq!(
            keys(&cfg),
            [key("Lecture", "", "hyprdesk media play-pause")]
        );
        assert_eq!(
            keys(&cfg)[0].icon(),
            DEFAULT_ICON,
            "sans icône : celle d'un programme"
        );
    }

    /// La bibliothèque : des touches nommées (traduites), leur glyphe au jeu
    /// d'icônes, deux touches jamais pareilles.
    #[test]
    fn bibliotheque() {
        assert!(preset(GALLERY.len()).is_none());
        let missing = crate::i18n::untranslated("streamdeck", GALLERY.iter().map(|(n, _, _)| *n));
        assert!(missing.is_empty(), "sans traduction : {missing:?}");
        let mut seen = std::collections::BTreeSet::new();
        for (name, icon, command) in GALLERY {
            assert!(
                crate::ui::icons::get(icon).is_some(),
                "{name} : {icon} n'a pas de glyphe"
            );
            assert!(seen.insert((*name, *command)), "{name} : touche en double");
            assert!(command.starts_with("hyprdesk ") || *command == "systemctl suspend");
        }
        assert_eq!(preset(0).unwrap().command, "hyprdesk media play-pause");
    }

    /// Le module est au catalogue et comme zone ; son glyphe et son nom aussi.
    #[test]
    fn au_catalogue() {
        let found = CATALOGUE
            .iter()
            .find(|(id, _, _)| *id == ID)
            .expect("au catalogue");
        assert!(crate::i18n::has_english(found.1), "{}", found.1);
        assert!(crate::ui::icons::get(found.2).is_some(), "{}", found.2);
        assert!(crate::panorama::PAGES.iter().any(|(id, _)| *id == ID));
        assert_eq!(crate::panorama::page_label(ID), "StreamDeck");
    }
}
