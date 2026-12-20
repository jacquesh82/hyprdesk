//! Fenêtres de HyprFiles sur l'espace de travail affiché, d'après Hyprland.
//!
//! Relancer HyprFiles passe la demande à l'instance ouverte, qui la donnait à
//! sa dernière fenêtre active, même sur un autre espace : rien ne s'ouvrait
//! là où l'on était (Hyprland n'y amène pas le focus). L'instance demande
//! donc à Hyprland lesquelles de ses fenêtres sont sur l'espace affiché de
//! l'écran actif ; aucune → nouvelle fenêtre. Hors de Hyprland, rien ne
//! change.

use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// Réponse de Hyprland à `command` ; `None` hors de Hyprland.
fn request(command: &str) -> Option<Vec<u8>> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let socket = runtime.join("hypr").join(instance).join(".socket.sock");
    let mut stream = UnixStream::connect(socket).ok()?;
    let wait = Some(Duration::from_millis(300));
    stream.set_read_timeout(wait).ok()?;
    stream.set_write_timeout(wait).ok()?;
    stream.write_all(command.as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.take(8 << 20).read_to_end(&mut raw).ok()?;
    Some(raw)
}

/// Réponse JSON de Hyprland à `j/<query>` ; `None` hors de Hyprland.
fn query(what: &str) -> Option<Value> {
    serde_json::from_slice(&request(&format!("j/{what}"))?).ok()
}

/// Action demandée à Hyprland : écrite pour sa configuration Lua, sinon pour
/// l'ancienne (hyprlang), qui refuse la première.
fn dispatch(lua: &str, legacy: &str) {
    let accepted = |command: &str| {
        request(&format!("/dispatch {command}")).is_some_and(|r| r.trim_ascii() == b"ok")
    };
    if !accepted(lua) {
        accepted(legacy);
    }
}

/// Adresse de la fenêtre de ce processus qui porte ce titre ; `None` hors de
/// Hyprland.
pub fn address_of(title: &str) -> Option<String> {
    address_in(&query("clients")?, title, std::process::id())
}

/// Deux fenêtres du même titre : la plus récemment active.
pub fn address_in(clients: &Value, title: &str, pid: u32) -> Option<String> {
    clients
        .as_array()?
        .iter()
        .filter(|c| c["pid"].as_u64() == Some(u64::from(pid)))
        .filter(|c| c["title"].as_str() == Some(title))
        .min_by_key(|c| c["focusHistoryID"].as_u64().unwrap_or(u64::MAX))
        .and_then(|c| c["address"].as_str())
        .map(str::to_string)
}

/// Fenêtre devant les autres, avec le clavier et la souris dessus : restée
/// ailleurs, la souris rendrait le clavier à la fenêtre du dessous au premier
/// mouvement. `cursor:no_warps` est respecté.
pub fn bring_front(address: &str) {
    dispatch(
        &format!("hl.dsp.focus({{ window = \"address:{address}\" }})"),
        &format!("focuswindow address:{address}"),
    );
    dispatch("hl.dsp.window.bring_to_top()", "bringactivetotop");
    if query("getoption cursor:no_warps").is_some_and(|v| v["bool"] == true || v["int"] == 1) {
        return;
    }
    let (Some(clients), Some(cursor)) = (query("clients"), query("cursorpos")) else {
        return;
    };
    if let Some((x, y)) = warp_target(&clients, &cursor, address) {
        dispatch(
            &format!("hl.dsp.cursor.move({{ x = {x}, y = {y} }})"),
            &format!("movecursor {x} {y}"),
        );
    }
}

/// Centre de la fenêtre, ou rien si la souris est déjà dessus.
pub fn warp_target(clients: &Value, cursor: &Value, address: &str) -> Option<(i64, i64)> {
    let window = clients
        .as_array()?
        .iter()
        .find(|c| c["address"].as_str() == Some(address))?;
    let pair = |v: &Value| Some((v[0].as_i64()?, v[1].as_i64()?));
    let ((x, y), (w, h)) = (pair(&window["at"])?, pair(&window["size"])?);
    let (cx, cy) = (cursor["x"].as_i64()?, cursor["y"].as_i64()?);
    let over = (x..x + w).contains(&cx) && (y..y + h).contains(&cy);
    (!over && w > 0 && h > 0).then_some((x + w / 2, y + h / 2))
}

/// Titres des fenêtres de ce processus sur l'espace affiché de l'écran actif
/// (l'espace normal, et le spécial ouvert par-dessus) ; `None` hors de
/// Hyprland.
pub fn titles_here() -> Option<Vec<String>> {
    let monitors = query("monitors")?;
    let clients = query("clients")?;
    Some(titles_shown(&monitors, &clients, std::process::id()))
}

pub fn titles_shown(monitors: &Value, clients: &Value, pid: u32) -> Vec<String> {
    let Some(focused) = monitors
        .as_array()
        .and_then(|list| list.iter().find(|m| m["focused"].as_bool() == Some(true)))
    else {
        return Vec::new();
    };
    let shown: Vec<&str> = [
        &focused["activeWorkspace"]["name"],
        &focused["specialWorkspace"]["name"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .filter(|name| !name.is_empty())
    .collect();
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["pid"].as_u64() == Some(u64::from(pid)))
        .filter(|c| {
            c["workspace"]["name"]
                .as_str()
                .is_some_and(|w| shown.contains(&w))
        })
        .filter_map(|c| c["title"].as_str().map(str::to_string))
        .collect()
}

/// Fenêtres affichées autour de celle d'où part un glissé (MLG-561) : un
/// glissé sorti de HyprFiles au-dessus de l'une d'elles devient un glissé
/// Wayland ; au-dessus du bureau, il reste au pont de hyprdesk, et revenir
/// dans la fenêtre le reprend.
#[derive(Debug, Clone, PartialEq)]
pub struct DragLayout {
    /// Coin de la fenêtre d'origine, en coordonnées de Hyprland.
    origin: (f32, f32),
    /// Les autres fenêtres affichées : x, y, largeur, hauteur.
    others: Vec<[f32; 4]>,
}

impl DragLayout {
    /// `at`, relatif à la fenêtre d'origine, tombe sur une autre fenêtre.
    pub fn over_window(&self, at: iced::Point) -> bool {
        let (x, y) = (self.origin.0 + at.x, self.origin.1 + at.y);
        self.others
            .iter()
            .any(|[left, top, w, h]| x >= *left && x < left + w && y >= *top && y < top + h)
    }
}

/// `None` hors de Hyprland, ou si la fenêtre active n'est pas à HyprFiles.
pub fn drag_layout() -> Option<DragLayout> {
    let monitors = query("monitors")?;
    let clients = query("clients")?;
    let active = query("activewindow")?;
    layout_from(&monitors, &clients, &active, std::process::id())
}

pub fn layout_from(
    monitors: &Value,
    clients: &Value,
    active: &Value,
    pid: u32,
) -> Option<DragLayout> {
    if active["pid"].as_u64() != Some(u64::from(pid)) {
        return None;
    }
    let point = |v: &Value| Some((v[0].as_f64()? as f32, v[1].as_f64()? as f32));
    let origin = point(&active["at"])?;
    let address = active["address"].as_str()?;
    // Les espaces affichés sur tous les écrans : le glissé peut changer
    // d'écran.
    let shown: Vec<&str> = monitors
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| {
            [
                &m["activeWorkspace"]["name"],
                &m["specialWorkspace"]["name"],
            ]
        })
        .filter_map(Value::as_str)
        .filter(|name| !name.is_empty())
        .collect();
    let others = clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["address"].as_str() != Some(address))
        .filter(|c| c["mapped"].as_bool() != Some(false) && c["hidden"].as_bool() != Some(true))
        .filter(|c| {
            c["workspace"]["name"]
                .as_str()
                .is_some_and(|w| shown.contains(&w))
        })
        .filter_map(|c| {
            let (x, y) = point(&c["at"])?;
            let (w, h) = point(&c["size"])?;
            Some([x, y, w, h])
        })
        .collect();
    Some(DragLayout { origin, others })
}
