//! Lecture vidéo et veille : une vidéo qui joue retient la veille.
//!
//! La plupart des lecteurs se retiennent d'eux-mêmes et hypridle les tient
//! déjà : `idle-inhibit-unstable-v1` pour mpv (le compositeur ne déclare
//! jamais l'inactivité), `org.freedesktop.ScreenSaver` pour Chromium, Firefox
//! et VLC (hypridle porte ce nom de bus et honore les inhibiteurs), portail
//! Inhibit servi par hyprdesk-portal (`systemd-inhibit`, tenu par hypridle
//! d'après les inhibiteurs logind). Restent les lecteurs qui ne demandent
//! rien — un front-end qui omet l'inhibition, un navigateur qui la lâche :
//! pour eux, la veille attendait pendant le film.
//!
//! hyprdesk les repère par MPRIS (`PlaybackStatus` « Playing ») et la
//! configuration de hypridle donne à chaque étape un `condition_cmd`
//! (`idle::conf`) : tant que `hyprdesk idle video-playing` sort 0 — une
//! vidéo joue — hypridle reporte le déclenchement et le reprend
//! (`condition_retry`) quand la lecture s'arrête ou se met en pause. Ce
//! filet agit au niveau de hypridle, après le compositeur : il tient même si
//! aucun des maillons d'inhibition au-dessus n'a joué. Un lecteur sans MPRIS
//! ni inhibition propre reste hors de portée : rien ne dit alors qu'une
//! vidéo joue.
//!
//! Le Coup d'œil (MLG-437) se retient comme les navigateurs : son lecteur
//! (`crate::media_player`) demande `org.freedesktop.ScreenSaver.Inhibit`
//! tant qu'une vidéo joue et le rend à la pause, à la fin et à la fermeture.
//! Il suit le même réglage `idle_video` et la même exception de la politique
//! du poste ([`coup_d_oeil_retient`]) ; un son seul ne retient rien, comme
//! une musique dédiée ici.

use std::collections::HashMap;

use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::widgets::media::{MPRIS_PREFIX, percent_decode, player_props, players};

/// Lecteurs qui ne jouent que des vidéos (d'après le nom court de leur bus :
/// `org.mpris.MediaPlayer2.mpv` → `mpv`).
pub const LECTEURS_VIDÉO: &[&str] = &[
    "mpv",
    "vlc",
    "celluloid",
    "smplayer",
    "haruna",
    "totem",
    "kodi",
    "dragon",
    "mpc-qt",
];

/// Navigateurs : leur MPRIS dit « Playing » pour une vidéo comme pour une
/// musique. Une lecture dans un navigateur est tenue pour une vidéo —
/// l'usage dominant (les services de séries et de films y passent) ; une
/// musique dédiée garde son lecteur et son nom de bus dédiés, qu'on ne
/// compte pas. Le réglage `idle_video` coupe la retenue si elle gêne.
pub const NAVIGATEURS: &[&str] = &[
    "brave",
    "chrome",
    "chromium",
    "firefox",
    "epiphany",
    "vivaldi",
    "msedge",
    "opera",
    "qutebrowser",
    "falkon",
];

/// Miroir des lecteurs (`playerctl`), qui répète les métadonnées du lecteur
/// qu'il suit : jamais compté par son nom — compter le miroir compterait
/// deux fois le lecteur qu'il répète — mais par ses métadonnées, qui
/// trahissent le lecteur suivi (`mpris:trackid` d'un navigateur).
const MIROIR: &str = "playerctld";

/// Extensions de fichier vidéo, pour une adresse `xesam:url` locale ou web.
pub const EXTENSIONS_VIDÉO: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "ogv", "wmv", "flv", "ts", "3gp",
];

/// Une vidéo joue sur le bus MPRIS : la veille attend (sortie 0 de
/// `hyprdesk idle video-playing`). Pas de bus, pas de lecteur, lecteur
/// injoignable : rien de détecté, la veille suit son cours — en cas de
/// doute, elle veille.
pub async fn lecture() -> bool {
    !lectures().await.is_empty()
}

/// Les lectures vidéo en cours, nommées d'après leur bus (message de
/// `hyprdesk idle video-playing`) : `mpv`, `playerctld`…
pub async fn lectures() -> Vec<String> {
    let Ok(conn) = zbus::Connection::session().await else {
        return Vec::new();
    };
    let Ok(noms) = players(&conn).await else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for nom in noms {
        let Ok(props) = player_props(&conn, &nom).await else {
            continue;
        };
        if lecture_de(&nom, &props) {
            v.push(nom.trim_start_matches(MPRIS_PREFIX).to_string());
        }
    }
    v
}

/// Ce lecteur joue une vidéo : statut « Playing », et lecteur de vidéo
/// d'après son nom de bus, ou métadonnées de vidéo.
pub fn lecture_de(bus: &str, props: &HashMap<String, OwnedValue>) -> bool {
    if props
        .get("PlaybackStatus")
        .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
        .is_none_or(|s| s != "Playing")
    {
        return false;
    }
    let court = bus
        .strip_prefix(MPRIS_PREFIX)
        .unwrap_or(bus)
        .split('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if court == MIROIR {
        // Le miroir ne dit rien par son nom : ses métadonnées décident.
        return métadonnées_vidéo(props);
    }
    lecteur_vidéo(&court) || métadonnées_vidéo(props)
}

/// Lecteur de vidéo (ou navigateur) d'après son nom court de bus.
fn lecteur_vidéo(court: &str) -> bool {
    LECTEURS_VIDÉO.contains(&court) || NAVIGATEURS.contains(&court)
}

/// Métadonnées qui disent la vidéo : une adresse de fichier vidéo
/// (`xesam:url`, `file://` décodé ou adresse web), ou la trace d'un
/// navigateur (`mpris:trackid`, l'adresse de la trace émise par le lecteur —
/// c'est elle qui répète un navigateur derrière le miroir playerctld, qui ne
/// nomme ni lecteur ni adresse).
fn métadonnées_vidéo(props: &HashMap<String, OwnedValue>) -> bool {
    let Some(meta) = props
        .get("Metadata")
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v.try_clone().ok()?).ok())
    else {
        return false;
    };
    meta.get("xesam:url")
        .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
        .is_some_and(|u| adresse_vidéo(&u))
        || meta
            .get("mpris:trackid")
            // Un chemin d'objet chez la plupart des lecteurs, une chaîne
            // chez d'autres.
            .and_then(|v| {
                if let Ok(p) = OwnedObjectPath::try_from(v.try_clone().ok()?) {
                    Some(p.as_str().to_string())
                } else {
                    String::try_from(v.try_clone().ok()?).ok()
                }
            })
            .is_some_and(|id| trace_navigateur(&id))
}

/// L'identifiant de trace vient d'un navigateur (`/com/brave/…`,
/// `/org/chromium/…`).
fn trace_navigateur(id: &str) -> bool {
    let id = id.to_lowercase();
    NAVIGATEURS.iter().any(|n| id.contains(n))
}

/// L'adresse désigne un fichier vidéo : dernier segment du chemin (requête
/// et fragment ôtés, `file://` décodé), extension de [`EXTENSIONS_VIDÉO`].
fn adresse_vidéo(url: &str) -> bool {
    let chemin = url
        .strip_prefix("file://")
        .map(percent_decode)
        .unwrap_or_else(|| url.to_string());
    let segment = chemin
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let Some(ext) = segment.rsplit_once('.').map(|(_, e)| e) else {
        return false;
    };
    EXTENSIONS_VIDÉO.contains(&ext.to_lowercase().as_str())
}

/// Le Coup d'œil retient la veille pendant une vidéo : réglage `idle_video`
/// en place, et pas de politique du poste qui impose le verrouillage — la
/// retenue de l'économiseur tiendrait aussi le verrou, qu'une machine
/// administrée prend, film ou pas (comme le verrou exempt du filet MPRIS).
pub fn coup_d_oeil_retient(c: &crate::config::IdleCfg, p: &crate::policy::Policy) -> bool {
    c.video && p.idle_lock_max.is_none()
}

/// Le shell qui retient : sortie 0 tant qu'une vidéo joue, 1 sinon — la
/// négation du `condition_cmd` de hypridle (« 0 = procéder »).
pub fn condition() -> String {
    format!(
        "! {}",
        crate::companion::command(crate::companion::IDLE_VIDEO, "idle video-playing")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Propriétés d'essai : le statut seul, ou avec une adresse.
    fn props(statut: &str, url: Option<&str>) -> HashMap<String, OwnedValue> {
        use zbus::zvariant::Str;
        let mut p = HashMap::new();
        p.insert("PlaybackStatus".into(), OwnedValue::from(Str::from(statut)));
        if let Some(u) = url {
            let m: HashMap<String, OwnedValue> =
                [("xesam:url".to_string(), OwnedValue::from(Str::from(u)))]
                    .into_iter()
                    .collect();
            p.insert("Metadata".into(), OwnedValue::from(m));
        }
        p
    }

    #[test]
    fn lecteurs_et_navigateurs_reconnus() {
        for n in ["mpv", "vlc", "celluloid", "smplayer", "haruna", "totem"] {
            assert!(lecteur_vidéo(n), "{n}");
        }
        for n in ["brave", "firefox", "chromium", "qutebrowser"] {
            assert!(lecteur_vidéo(n), "{n}");
        }
        // Ni lecteur de vidéo ni navigateur : musique dédiée (Spotify),
        // miroir — leurs métadonnées décident, jamais leur nom.
        for n in ["spotify", "playerctld", "rhythmbox"] {
            assert!(!lecteur_vidéo(n), "{n}");
        }
    }

    #[test]
    fn playing_mpv_retient() {
        let p = props("Playing", None);
        assert!(lecture_de("org.mpris.MediaPlayer2.mpv", &p));
        // En pause : la veille suit son cours.
        let pause = props("Paused", None);
        assert!(!lecture_de("org.mpris.MediaPlayer2.mpv", &pause));
    }

    #[test]
    fn navigateur_retient() {
        let p = props("Playing", None);
        assert!(lecture_de("org.mpris.MediaPlayer2.brave", &p));
        assert!(lecture_de(
            "org.mpris.MediaPlayer2.firefox.instance_1_23",
            &p
        ));
    }

    #[test]
    fn musique_dédiée_pas_retienue() {
        // Spotify qui joue : ni lecteur de vidéo, ni métadonnées de vidéo.
        let p = props("Playing", Some("https://open.spotify.com/track/9"));
        assert!(!lecture_de("org.mpris.MediaPlayer2.spotify", &p));
    }

    #[test]
    fn adresse_fichier_vidéo_reconnue() {
        assert!(adresse_vidéo("file:///home/j/Films/le%20film.mkv"));
        assert!(adresse_vidéo("file:///v/vid.MP4"));
        assert!(adresse_vidéo(
            "https://exemple.tld/v/video.webm?token=1#t=3"
        ));
        assert!(!adresse_vidéo("file:///home/j/Musique/air.flac"));
        assert!(!adresse_vidéo("https://exemple.tld/radio/stream"));
        assert!(!adresse_vidéo("file:///home/j/sans.extension"));
    }

    #[test]
    fn fichier_vidéo_dans_le_miroir_retient() {
        let p = props("Playing", Some("file:///home/j/Vidéos/cours.mp4"));
        assert!(lecture_de("org.mpris.MediaPlayer2.playerctld", &p));
        // Le miroir répétant une musique locale : rien.
        let m = props("Playing", Some("file:///home/j/Musique/album/1.flac"));
        assert!(!lecture_de("org.mpris.MediaPlayer2.playerctld", &m));
        // En pause, même adresse vidéo : rien.
        let pause = props("Paused", Some("file:///home/j/Vidéos/cours.mp4"));
        assert!(!lecture_de("org.mpris.MediaPlayer2.playerctld", &pause));
    }

    #[test]
    fn trace_de_navigateur_reconnue() {
        // Le cas réel : Brave joue, playerctld répète — sans adresse, mais
        // avec le chemin de trace du navigateur.
        assert!(trace_navigateur(
            "/com/brave/MediaPlayer2/TrackList/TrackF22A"
        ));
        assert!(trace_navigateur("/org/chromium/MediaSession/1"));
        assert!(!trace_navigateur("/com/spotify/track/9"));
        assert!(!trace_navigateur("/org/mpris/MediaPlayer2/mpv"));
    }

    #[test]
    fn coup_d_oeil_suit_le_réglage_et_la_politique() {
        let on = crate::config::IdleCfg {
            video: true,
            ..Default::default()
        };
        let off = crate::config::IdleCfg {
            video: false,
            ..Default::default()
        };
        let libre = crate::policy::Policy::default();
        let imposée = crate::policy::Policy {
            idle_lock_max: Some(600),
            ..Default::default()
        };
        assert!(coup_d_oeil_retient(&on, &libre));
        assert!(!coup_d_oeil_retient(&off, &libre));
        assert!(!coup_d_oeil_retient(&on, &imposée));
    }

    #[test]
    fn la_condition_nie_la_sortie() {
        let c = condition();
        assert!(c.starts_with("! "));
        assert!(c.contains(" idle video-playing"), "repli hyprdesk : {c}");
        // Le chemin du binaire est guillemeté pour le shell.
        assert!(c.contains('\''), "{c}");
    }
}
