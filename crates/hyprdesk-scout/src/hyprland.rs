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

/// Réponse JSON de Hyprland à `j/<query>` ; `None` hors de Hyprland.
fn query(what: &str) -> Option<Value> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let socket = runtime.join("hypr").join(instance).join(".socket.sock");
    let mut stream = UnixStream::connect(socket).ok()?;
    let wait = Some(Duration::from_millis(300));
    stream.set_read_timeout(wait).ok()?;
    stream.set_write_timeout(wait).ok()?;
    stream.write_all(format!("j/{what}").as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.take(8 << 20).read_to_end(&mut raw).ok()?;
    serde_json::from_slice(&raw).ok()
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
