//! Caméra, micro et écran en usage (MLG-485) : le relevé de
//! [`crate::media_use`] toutes les 3 s, les noms pris au catalogue des
//! applications. Lu sans processus par le module « Caméra et micro » de la
//! Barre (`hd.media_in_use()`).

use std::time::{Duration, Instant};

use mlua::{Lua, Table};

use super::Slot;
use crate::media_use::{InUse, User, display_icon, display_name};

pub(super) static SLOT: Slot<Seen> = Slot::new();

/// Relevé toutes les 3 s : `pw-dump` et un parcours de `/proc` coûtent
/// quelques millisecondes.
const EVERY: Duration = Duration::from_secs(3);
/// Le catalogue des applications est relu de temps en temps.
const APPS_EVERY: Duration = Duration::from_secs(300);

/// Un programme vu, nommé.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub icon: Option<String>,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub camera: Vec<Entry>,
    pub microphone: Vec<Entry>,
    pub screen: Vec<Entry>,
}

pub fn named(u: &InUse, apps: &[crate::launch::AppInfo]) -> Seen {
    let one = |v: &[User]| {
        v.iter()
            .map(|x| Entry {
                name: display_name(x, apps),
                icon: display_icon(x, apps),
                pid: x.pid,
            })
            .collect()
    };
    Seen {
        camera: one(&u.camera),
        microphone: one(&u.microphone),
        screen: one(&u.screen),
    }
}

pub(super) async fn run() {
    let mut apps: Vec<crate::launch::AppInfo> = Vec::new();
    let mut apps_at: Option<Instant> = None;
    loop {
        if apps_at.is_none_or(|t| t.elapsed() >= APPS_EVERY) {
            apps = tokio::task::spawn_blocking(crate::launch::installed_apps)
                .await
                .unwrap_or_default();
            apps_at = Some(Instant::now());
        }
        let u = tokio::task::spawn_blocking(crate::media_use::read)
            .await
            .unwrap_or_default();
        SLOT.set(Some(named(&u, &apps)));
        tokio::time::sleep(EVERY).await;
    }
}

fn list(lua: &Lua, v: &[Entry]) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    for (i, e) in v.iter().enumerate() {
        let x = lua.create_table()?;
        x.set("name", e.name.as_str())?;
        x.set("icon", e.icon.as_deref().unwrap_or_default())?;
        if let Some(p) = e.pid {
            x.set("pid", p)?;
        }
        t.set(i + 1, x)?;
    }
    Ok(t)
}

/// Table de `hd.media_in_use()` : `camera`, `microphone` et `screen`, des
/// listes de `{ name, icon, pid }` ; `active` vrai si l'une n'est pas vide.
pub fn to_lua(lua: &Lua, s: &Seen) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("camera", list(lua, &s.camera)?)?;
    t.set("microphone", list(lua, &s.microphone)?)?;
    t.set("screen", list(lua, &s.screen)?)?;
    t.set(
        "active",
        !s.camera.is_empty() || !s.microphone.is_empty() || !s.screen.is_empty(),
    )?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_de_la_barre() {
        let lua = Lua::new();
        let s = Seen {
            camera: vec![Entry {
                name: "Brave".into(),
                icon: Some("brave-browser".into()),
                pid: Some(12),
            }],
            ..Seen::default()
        };
        let t = to_lua(&lua, &s).unwrap();
        assert!(t.get::<bool>("active").unwrap());
        let cam: Table = t.get("camera").unwrap();
        let first: Table = cam.get(1).unwrap();
        assert_eq!(first.get::<String>("name").unwrap(), "Brave");
        assert_eq!(first.get::<u32>("pid").unwrap(), 12);
        let mic: Table = t.get("microphone").unwrap();
        assert_eq!(mic.raw_len(), 0);
        let t = to_lua(&lua, &Seen::default()).unwrap();
        assert!(!t.get::<bool>("active").unwrap());
    }
}
