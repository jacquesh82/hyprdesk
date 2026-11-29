//! Lance un HyprTerm dont la première fenêtre appartient au processus démarré.

use std::process::Stdio;
use std::time::Duration;

use hyprpanel_core::ipc;
use serde_json::Value;
use tokio::process::Command;

const APP_ID: &str = "io.github.jacquesh82.HyprTerm";

fn window_address(clients: &Value, pid: u32) -> Option<String> {
    clients.as_array()?.iter().find_map(|c| {
        if c["pid"].as_u64() == Some(u64::from(pid))
            && c["class"].as_str() == Some(APP_ID)
            && c["mapped"].as_bool().unwrap_or(true)
            && !c["hidden"].as_bool().unwrap_or(false)
        {
            return c["address"].as_str().map(String::from);
        }
        None
    })
}

pub async fn open() -> Result<String, String> {
    // Sans --standalone, le processus peut déléguer l'ouverture au serveur,
    // et le PID ne permet plus de distinguer cette fenêtre des autres.
    let binary = crate::companion::path("hyprterm")
        .or_else(|| crate::companion::path("hyprdesk-term"))
        .unwrap_or_else(|| "hyprterm".into());
    let mut command = Command::new(binary);
    if let Some(home) = std::env::var_os("HOME") {
        command.current_dir(home);
    }
    let mut child = command
        .arg("--standalone")
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                crate::i18n::tr("HyprTerm est introuvable.").to_string()
            }
            _ => crate::tr!("Impossible d'ouvrir HyprTerm : {e}", e = e),
        })?;
    let Some(pid) = child.id() else {
        return Err(
            crate::i18n::tr("HyprTerm s'est fermé avant d'afficher sa fenêtre.").to_string(),
        );
    };

    let mut poll = tokio::time::interval(Duration::from_millis(100));
    let find = async {
        loop {
            poll.tick().await;
            let address = tokio::task::spawn_blocking(move || {
                let clients = ipc::query_json("clients").ok()?;
                window_address(&clients, pid)
            })
            .await
            .unwrap_or_default();
            if let Some(address) = address {
                break address;
            }
        }
    };
    tokio::select! {
        _ = child.wait() => Err(crate::i18n::tr("HyprTerm s'est fermé avant d'afficher sa fenêtre.").to_string()),
        r = tokio::time::timeout(Duration::from_secs(8), find) => r.map_err(|_| {
            crate::i18n::tr("La fenêtre HyprTerm n'est pas apparue.").to_string()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_la_fenetre_hyprterm_du_processus_lance_est_retenue() {
        let clients = serde_json::json!([
            {"address": "0x1", "pid": 12, "class": APP_ID},
            {"address": "0x2", "pid": 42, "class": "kitty"},
            {"address": "0x3", "pid": 42, "class": APP_ID, "mapped": false},
            {"address": "0x4", "pid": 42, "class": APP_ID, "hidden": true},
            {"address": "0x5", "pid": 42, "class": APP_ID, "mapped": true},
        ]);
        assert_eq!(window_address(&clients, 42).as_deref(), Some("0x5"));
        assert_eq!(window_address(&clients, 99), None);
    }
}
