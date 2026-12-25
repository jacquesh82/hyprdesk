//! Aucune fenêtre sur un écran Panorama (MLG-786) : la surface couvre tout
//! l'écran, une fenêtre qui s'y ouvre, y est glissée ou y arrive avec un
//! écran débranché serait cachée derrière elle, ou la cacherait. Elle rejoint
//! l'écran principal, sur le workspace qu'il affiche.
//!
//! Restent en place les fenêtres que le Panorama tient lui-même (lecteur
//! vidéo, incrustation capturée, fenêtre invitée : étiquetées), le lecteur en
//! cours d'ouverture, et ce qui est dans un workspace spécial (fenêtres
//! réduites ou mises de côté).

use hyprpanel_core::ipc;
use serde_json::Value;

/// Laisse le Panorama étiqueter une fenêtre qu'il ouvre, ou finir de rendre
/// celle qu'il hébergeait, avant de juger qu'elle n'est pas à lui.
const DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// Lecteur lancé dont la fenêtre n'est pas encore adoptée.
#[derive(Debug, Clone)]
pub struct Opening {
    pub prefix: String,
    pub url: String,
    /// Fenêtres déjà là au lancement.
    pub known: Vec<String>,
}

/// Écran qui accueille les fenêtres : le principal, sinon (c'est lui, le
/// Panorama) le premier écran ordinaire ; aucun si tous sont des Panoramas.
pub fn refuge(primary: Option<&str>, monitors: &[String], panorama: &[String]) -> Option<String> {
    let ordinary = |m: &str| !panorama.iter().any(|p| p == m);
    primary
        .filter(|p| ordinary(p))
        .or_else(|| monitors.iter().map(String::as_str).find(|m| ordinary(m)))
        .map(str::to_string)
}

/// Fenêtres à retirer des écrans `panorama`, d'après `clients` et `monitors`.
pub fn strays(
    clients: &Value,
    monitors: &Value,
    panorama: &[String],
    opening: Option<&Opening>,
) -> Vec<String> {
    // `clients` désigne l'écran par son numéro, `monitors` donne le nom.
    let ids: Vec<i64> = monitors
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["name"]
                .as_str()
                .is_some_and(|n| panorama.iter().any(|p| p == n))
        })
        .filter_map(|m| m["id"].as_i64())
        .collect();
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["monitor"].as_i64().is_some_and(|m| ids.contains(&m)))
        .filter(|c| c["mapped"].as_bool().unwrap_or(true))
        .filter(|c| {
            c["workspace"]["name"]
                .as_str()
                .is_some_and(|w| !w.starts_with("special"))
        })
        .filter(|c| !super::capture::tagged(c))
        .filter(|c| !crate::voile::est_voile(c["class"].as_str().unwrap_or("")))
        .filter_map(|c| {
            let address = c["address"].as_str()?;
            let player = opening.is_some_and(|o| {
                !o.known.iter().any(|k| k == address)
                    && ["class", "initialClass"].iter().any(|k| {
                        super::video::matches(c[*k].as_str().unwrap_or(""), &o.prefix, &o.url)
                    })
            });
            (!player).then(|| address.to_string())
        })
        .collect()
}

/// Envoie sur l'écran `refuge` les fenêtres égarées sur `panorama`. Rend
/// celles à remettre devant : l'active, ou toutes si `all` (bureau vide
/// affiché, qui les couvrirait). Bloquant.
pub fn clear(
    panorama: &[String],
    refuge: &str,
    opening: Option<&Opening>,
    all: bool,
) -> Result<Vec<String>, String> {
    let query = |q: &str| ipc::query_json(q).map_err(|e| e.to_string());
    let monitors = query("monitors")?;
    let find = || Ok::<_, String>(strays(&query("clients")?, &monitors, panorama, opening));
    if find()?.is_empty() {
        return Ok(Vec::new());
    }
    std::thread::sleep(DELAY);
    let list = find()?;
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let active = query("activewindow")?["address"]
        .as_str()
        .map(str::to_string);
    let ws = crate::hypr::regular_workspace(&query("monitors")?, &query("workspaces")?, refuge);
    let mut front = Vec::new();
    for a in list {
        // Une fenêtre refermée entre-temps n'empêche pas les autres de partir.
        if let Err(e) = crate::hypr::move_window(&a, &ws) {
            tracing::warn!("Panorama : {e}");
            continue;
        }
        tracing::info!("Panorama : fenêtre {a} envoyée sur {refuge} (workspace {ws})");
        if all || active.as_deref() == Some(a.as_str()) {
            front.push(a);
        }
    }
    Ok(front)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn seules_les_fenetres_egarees_partent() {
        let monitors = json!([{"id": 0, "name": "DP-4"}, {"id": 1, "name": "HDMI-A-2"}]);
        let w = |a: &str, class: &str, m: i64, ws: &str, tags: Value| {
            json!({"address": a, "class": class, "monitor": m, "mapped": true,
                   "workspace": {"name": ws}, "tags": tags})
        };
        let clients = json!([
            w("0x1", "kitty", 0, "1", json!([])),
            w("0x2", "kitty", 1, "6", json!([])),
            w("0x3", "brave", 1, "6", json!([crate::panorama::video::TAG])),
            w("0x4", "mpv", 1, "6", json!([crate::panorama::capture::TAG])),
            w("0x5", "kitty", 1, "special:hyprdesk-reduites", json!([])),
            w("0x6", "brave-tv.free.fr__-Default", 1, "6", json!([])),
            w("0x7", "brave-tv.free.fr__-Default", 1, "6", json!([])),
        ]);
        let pano = names(&["HDMI-A-2"]);
        let opening = Opening {
            prefix: "brave".into(),
            url: "https://tv.free.fr".into(),
            known: names(&["0x6"]),
        };
        assert_eq!(
            strays(&clients, &monitors, &pano, Some(&opening)),
            ["0x2", "0x6"]
        );
        assert_eq!(
            strays(&clients, &monitors, &pano, None),
            ["0x2", "0x6", "0x7"]
        );
        assert!(strays(&clients, &monitors, &[], None).is_empty());
    }

    #[test]
    fn refuge_jamais_un_panorama() {
        let all = names(&["HDMI-A-2", "DP-4", "DP-5"]);
        let pano = names(&["HDMI-A-2"]);
        assert_eq!(refuge(Some("DP-5"), &all, &pano).as_deref(), Some("DP-5"));
        assert_eq!(
            refuge(Some("HDMI-A-2"), &all, &pano).as_deref(),
            Some("DP-4")
        );
        assert_eq!(refuge(Some("HDMI-A-2"), &pano, &pano), None);
    }
}
