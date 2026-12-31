//! Coulisses du Panorama : l'espace de travail caché où attend une fenêtre
//! qu'il tient (lecteur vidéo, incrustation, fenêtre invitée) quand aucune
//! zone ne la montre — page sans lecteur, panneau ouvert par-dessus.
//!
//! Le Panorama est sous les fenêtres (calque `bottom`) : rien ne peut se
//! perdre derrière lui, donc rien ne peut s'y cacher non plus. Le son de la
//! fenêtre continue, elle revient à sa zone avec la page qui la montre.

use hyprpanel_core::ipc;
use serde_json::Value;

/// Son préfixe la tient hors de l'Alt+Tab et de l'Exposé (`special:hyprdesk`).
pub const WORKSPACE: &str = "special:hyprdesk-panorama";

fn client<'a>(clients: &'a Value, address: &str) -> Option<&'a Value> {
    clients
        .as_array()?
        .iter()
        .find(|c| c["address"].as_str() == Some(address))
}

fn hidden(c: &Value) -> bool {
    c["workspace"]["name"].as_str() == Some(WORKSPACE)
}

/// Écran (nom) qui contient le centre de `rect`, en coordonnées globales.
fn screen_at(monitors: &Value, rect: (i32, i32, i32, i32)) -> Option<String> {
    let (x, y) = (
        f64::from(rect.0) + f64::from(rect.2) / 2.0,
        f64::from(rect.1) + f64::from(rect.3) / 2.0,
    );
    monitors.as_array()?.iter().find_map(|m| {
        let scale = m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
        let (mut w, mut h) = (m["width"].as_f64()? / scale, m["height"].as_f64()? / scale);
        // Un quart de tour échange largeur et hauteur.
        if m["transform"].as_i64().unwrap_or(0) % 2 == 1 {
            std::mem::swap(&mut w, &mut h);
        }
        let (mx, my) = (m["x"].as_f64()?, m["y"].as_f64()?);
        (x >= mx && x < mx + w && y >= my && y < my + h)
            .then(|| m["name"].as_str().map(str::to_string))
            .flatten()
    })
}

/// Un seul bloc : une fenêtre épinglée ne change pas d'espace, elle est donc
/// détachée le temps du trajet ; et l'application garde son plein écran
/// (`client`), que ce trajet lui ferait perdre.
fn move_lua(address: &str, workspace: &str, pin: bool, client: i64) -> String {
    format!(
        r#"return (function()
local window = "address:{a}"
local function dispatch(command)
    local result = hl.dispatch(command)
    if type(result) == "table" and result.success == false then
        error(result.error or "fenêtre non déplacée")
    end
end
dispatch(hl.dsp.window.pin({{action="disable", window=window}}))
dispatch(hl.dsp.window.move({{workspace={ws}, follow=false, window=window}}))
if {pin} then dispatch(hl.dsp.window.pin({{action="enable", window=window}})) end
if {client} ~= 0 then dispatch(hl.dsp.window.fullscreen_state({{internal=0, client={client}, action="set", window=window}})) end
return "ok"
end)()"#,
        a = ipc::lua_escape(address),
        ws = crate::hypr::workspace_dispatch_arg(workspace),
    )
}

fn send(c: &Value, address: &str, workspace: &str, pin: bool) -> Result<(), String> {
    let client = c["fullscreenClient"].as_i64().unwrap_or(0);
    let r = ipc::repl(&move_lua(address, workspace, pin, client)).map_err(|e| e.to_string())?;
    match r.trim().trim_matches('"') {
        "ok" => Ok(()),
        e => Err(e.to_string()),
    }
}

/// Met la fenêtre en coulisses. Sans effet si elle y est, si elle a été
/// fermée, ou si le Panorama l'a rendue entre-temps. Bloquant.
pub fn hide(address: &str) -> Result<(), String> {
    super::video::unanchor(address)?;
    let clients = ipc::query_json("clients").map_err(|e| e.to_string())?;
    match client(&clients, address) {
        Some(c) if super::capture::tagged(c) && !hidden(c) => send(c, address, WORKSPACE, false),
        _ => Ok(()),
    }
}

/// La ramène des coulisses sur l'écran de `rect`, où elle va être posée.
/// Sans effet si elle n'y est pas. Bloquant.
pub fn show(address: &str, rect: (i32, i32, i32, i32)) -> Result<(), String> {
    let query = |q: &str| ipc::query_json(q).map_err(|e| e.to_string());
    let clients = query("clients")?;
    let Some(c) = client(&clients, address).filter(|c| hidden(c)) else {
        return Ok(());
    };
    let monitors = query("monitors")?;
    let screen = screen_at(&monitors, rect).unwrap_or_default();
    let ws = crate::hypr::regular_workspace(&monitors, &query("workspaces")?, &screen);
    send(c, address, &ws, true)
}

/// La sort des coulisses avant de la rendre à son espace `workspace` : sans
/// effet si elle n'y est pas. Bloquant.
pub fn give_back(address: &str, workspace: &str) -> Result<(), String> {
    let clients = ipc::query_json("clients").map_err(|e| e.to_string())?;
    match client(&clients, address) {
        Some(c) if hidden(c) => send(c, address, workspace, false),
        _ => Ok(()),
    }
}

/// La sort des coulisses sur l'écran qui a le focus : elle y était restée à
/// l'arrêt d'un hyprdesk précédent. Bloquant.
pub fn bring_out(address: &str) -> Result<(), String> {
    let query = |q: &str| ipc::query_json(q).map_err(|e| e.to_string());
    let monitors = query("monitors")?;
    let focused = monitors
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| m["focused"].as_bool() == Some(true))
        .and_then(|m| m["name"].as_str())
        .unwrap_or_default();
    let ws = crate::hypr::regular_workspace(&monitors, &query("workspaces")?, focused);
    give_back(address, &ws)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn la_fenetre_revient_sur_l_ecran_de_sa_zone() {
        let monitors = json!([
            {"name": "DP-4", "x": 0, "y": 0, "width": 2560, "height": 1440, "scale": 1.0, "transform": 0},
            {"name": "HDMI-A-2", "x": 0, "y": 1440, "width": 2560, "height": 720, "scale": 1.0, "transform": 0},
            {"name": "DP-5", "x": 2560, "y": 0, "width": 2560, "height": 1440, "scale": 1.0, "transform": 1},
        ]);
        let at = |r| screen_at(&monitors, r);
        assert_eq!(at((20, 1460, 1200, 675)).as_deref(), Some("HDMI-A-2"));
        // Écran tourné : sa hauteur est la largeur de son mode.
        assert_eq!(at((2600, 2000, 400, 225)).as_deref(), Some("DP-5"));
        assert_eq!(at((9000, 0, 10, 10)), None);
    }

    #[test]
    fn le_trajet_detache_la_fenetre_et_garde_son_plein_ecran() {
        let lua = move_lua("0xab", WORKSPACE, false, 2);
        let place = |s: &str| lua.find(s).unwrap_or_else(|| panic!("{s} : {lua}"));
        assert!(place(r#"action="disable""#) < place("window.move("));
        assert!(place("window.move(") < place("client=2"));
        assert!(lua.contains(&format!("workspace=\"{WORKSPACE}\"")));
        assert!(lua.contains("if false then"));
    }

    #[test]
    fn les_coulisses_se_reconnaissent() {
        let clients = json!([
            {"address": "0x1", "workspace": {"name": WORKSPACE}},
            {"address": "0x2", "workspace": {"name": "2"}},
        ]);
        assert!(client(&clients, "0x1").is_some_and(hidden));
        assert!(client(&clients, "0x2").is_some_and(|c| !hidden(c)));
        assert!(client(&clients, "0x3").is_none());
    }
}
