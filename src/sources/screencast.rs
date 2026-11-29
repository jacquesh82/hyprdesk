//! Partage d'écran en cours (MLG-428) : suivi par les événements
//! `screencast>>` et `screencastv2>>` du socket d'événements de Hyprland
//! (lus par [`crate::hypr::parse_screencast`]), état de départ par les flux
//! que xdg-desktop-portal-hyprland publie dans PipeWire. Lu sans processus
//! par le module « Partage d'écran » de la Barre (`hd.screencast()`).

use std::time::Duration;

use mlua::{Lua, Table};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::UnixStream;

use super::Slot;
use crate::hypr::{Partage, Partagé};

pub(super) static SLOT: Slot<Partages> = Slot::new();

/// L'état suivi : nombre de partages lus en ce moment, et ce que montre le
/// dernier commencé.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Partages {
    pub actifs: u32,
    pub dernier: Option<Partagé>,
}

impl Partages {
    /// Un événement de Hyprland : un partage commence ou s'arrête. La v2
    /// (qui nomme ce qui est partagé) suit la v1 du même changement : elle
    /// ne compte pas deux fois, elle précise.
    pub fn noter(&mut self, p: &Partage) {
        match p {
            Partage::V1 { actif: true, .. } => self.actifs += 1,
            Partage::V1 { actif: false, .. } => {
                self.actifs = self.actifs.saturating_sub(1);
                if self.actifs == 0 {
                    self.dernier = None;
                }
            }
            Partage::V2 { actif: true, quoi } => self.dernier = Some(quoi.clone()),
            Partage::V2 { actif: false, .. } => {}
        }
    }
}

/// Flux de xdph au démarrage (`pw-cli ls Node`), lu hors du fil des sources.
async fn flux_au_départ() -> u32 {
    tokio::task::spawn_blocking(|| {
        std::process::Command::new("pw-cli")
            .args(["ls", "Node"])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| crate::portal_relance::flux_xdph(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(0)
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
    .unwrap_or(0)
}

pub(super) async fn run() {
    loop {
        let Ok(path) = hyprpanel_core::ipc::event_socket_path() else {
            SLOT.set(None);
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        };
        // Relu à chaque connexion : un partage commencé pendant une coupure
        // du socket n'est pas perdu.
        let mut p = Partages {
            actifs: flux_au_départ().await,
            dernier: None,
        };
        SLOT.set(Some(p.clone()));
        if let Ok(stream) = UnixStream::connect(&path).await {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(e) = crate::hypr::parse_screencast(&line) {
                    p.noter(&e);
                    SLOT.set(Some(p.clone()));
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Table de `hd.screencast()` : `active`, `count`, `kind` (`window`,
/// `screen` ou `other`) et `name` (titre de la fenêtre, nom de l'écran ; vide
/// s'il n'est pas connu).
pub fn to_lua(lua: &Lua, p: &Partages) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("active", p.actifs > 0)?;
    t.set("count", p.actifs)?;
    let (kind, name) = match &p.dernier {
        Some(Partagé::Fenêtre(n)) => ("window", n.as_str()),
        Some(Partagé::Écran(n)) => ("screen", n.as_str()),
        Some(Partagé::Autre(n)) => ("other", n.as_str()),
        None => ("other", ""),
    };
    t.set("kind", kind)?;
    t.set("name", name)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hypr::parse_screencast;

    fn suivre(lignes: &[&str]) -> Partages {
        let mut p = Partages::default();
        for l in lignes {
            if let Some(e) = parse_screencast(l) {
                p.noter(&e);
            }
        }
        p
    }

    #[test]
    fn partages_suivis() {
        // Relevé sur Hyprland 0.57 (banc de MLG-428) : v1 puis v2.
        let p = suivre(&[
            "screencast>>1,window",
            "screencastv2>>1,window,fenetre deux",
        ]);
        assert_eq!(p.actifs, 1);
        assert_eq!(p.dernier, Some(Partagé::Fenêtre("fenetre deux".into())));
        // Arrêt : plus rien.
        let p = suivre(&[
            "screencast>>1,window",
            "screencastv2>>1,window,fenetre deux",
            "screencast>>0,window",
            "screencastv2>>0,window,fenetre deux",
        ]);
        assert_eq!(p, Partages::default());
        // Deux partages, un arrêté : l'autre reste ; jamais sous zéro.
        let p = suivre(&[
            "screencast>>1,monitor",
            "screencast>>1,window",
            "screencast>>0,window",
            "screencast>>0,window",
            "screencast>>0,window",
        ]);
        assert_eq!(p.actifs, 0);
        let p = suivre(&[
            "screencast>>1,monitor",
            "screencast>>1,window",
            "screencast>>0,window",
        ]);
        assert_eq!(p.actifs, 1);
        // Les autres événements ne comptent pas.
        assert_eq!(
            suivre(&["workspace>>2", "activewindow>>a,b"]),
            Partages::default()
        );
    }

    #[test]
    fn table_de_la_barre() {
        let lua = Lua::new();
        let t = to_lua(
            &lua,
            &Partages {
                actifs: 1,
                dernier: Some(Partagé::Écran("DP-1".into())),
            },
        )
        .unwrap();
        assert!(t.get::<bool>("active").unwrap());
        assert_eq!(t.get::<String>("kind").unwrap(), "screen");
        assert_eq!(t.get::<String>("name").unwrap(), "DP-1");
        let t = to_lua(&lua, &Partages::default()).unwrap();
        assert!(!t.get::<bool>("active").unwrap());
        assert_eq!(t.get::<String>("name").unwrap(), "");
    }
}
