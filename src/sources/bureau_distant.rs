//! Contrôle à distance en cours (MLG-429) : les sessions RemoteDesktop
//! accordées, publiées par le socle `hyprdesk-portal` sur son nom
//! (`org.hyprdesk.BureauDistant`, propriété `Sessions` et signal `Changed`).
//! Lu sans processus par le module « Contrôle à distance » de la Barre
//! (`hd.remote_desktop()`), qui l'arrête par `hd.remote_desktop_stop()`.
//! Le socle n'est jamais activé pour être lu : sans propriétaire, rien en
//! cours.

use iced::futures::{FutureExt, StreamExt};
use mlua::{Lua, Table};

use super::Slot;
use crate::portal_bureau_distant_bus::{CHEMIN_ÉTAT, INTERFACE_ÉTAT};
use crate::portal_socle::bus_name;

/// Les sessions en cours : chemin, nom de l'application (posé par le
/// socle).
pub type EnCours = Vec<(String, String)>;

pub(super) static SLOT: Slot<EnCours> = Slot::new();

async fn lire(conn: &zbus::Connection) -> zbus::Result<EnCours> {
    let p = zbus::fdo::PropertiesProxy::builder(conn)
        .destination(bus_name())?
        .path(CHEMIN_ÉTAT)?
        .build()
        .await?;
    let v = p
        .get(
            zbus::names::InterfaceName::try_from(INTERFACE_ÉTAT)?,
            "Sessions",
        )
        .await?;
    Ok(EnCours::try_from(v).unwrap_or_default())
}

async fn session(conn: zbus::Connection, _name: &'static str) -> zbus::Result<()> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(bus_name())?
        .path(CHEMIN_ÉTAT)?
        .interface(INTERFACE_ÉTAT)?
        .member("Changed")?
        .build();
    let mut stream = zbus::MessageStream::for_match_rule(rule, &conn, Some(16)).await?;
    // Un socle d'avant MLG-429 n'a pas l'objet : rien en cours.
    SLOT.set(Some(lire(&conn).await.unwrap_or_default()));
    while let Some(msg) = stream.next().await {
        msg?;
        SLOT.set(Some(lire(&conn).await.unwrap_or_default()));
    }
    Ok(())
}

pub(super) async fn run() {
    static NAMES: std::sync::OnceLock<[&str; 1]> = std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| [bus_name()]);
    super::follow_on(super::session_bus().await, &SLOT, names, |conn, name| {
        session(conn, name).boxed()
    })
    .await;
}

/// Ferme la session `chemin` au socle (toutes s'il est vide), hors du fil
/// Lua.
pub(super) fn arrêter(chemin: String) -> bool {
    super::spawn(async move {
        let Some(conn) = super::session_bus().await else {
            return;
        };
        let r = conn
            .call_method(
                Some(bus_name()),
                CHEMIN_ÉTAT,
                Some(INTERFACE_ÉTAT),
                "Arreter",
                &(chemin.as_str(),),
            )
            .await;
        if let Err(e) = r {
            tracing::warn!("contrôle à distance : arrêt : {e}");
        }
    })
}

/// Table de `hd.remote_desktop()` : `active`, `count`, `app` (nom de la
/// dernière application) et `sessions` (`{ path, app }`).
pub fn to_lua(lua: &Lua, s: &EnCours) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("active", !s.is_empty())?;
    t.set("count", s.len())?;
    t.set("app", s.last().map(|(_, a)| a.as_str()).unwrap_or_default())?;
    let l = lua.create_table()?;
    for (i, (chemin, app)) in s.iter().enumerate() {
        let e = lua.create_table()?;
        e.set("path", chemin.as_str())?;
        e.set("app", app.as_str())?;
        l.set(i + 1, e)?;
    }
    t.set("sessions", l)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_lue_par_la_barre() {
        let lua = Lua::new();
        let t = to_lua(&lua, &Vec::new()).unwrap();
        assert!(!t.get::<bool>("active").unwrap());
        assert_eq!(t.get::<u32>("count").unwrap(), 0);
        assert_eq!(t.get::<String>("app").unwrap(), "");
        let s = vec![
            ("/s/1".to_string(), "org.autre".to_string()),
            ("/s/2".to_string(), "Distant".to_string()),
        ];
        let t = to_lua(&lua, &s).unwrap();
        assert!(t.get::<bool>("active").unwrap());
        assert_eq!(t.get::<u32>("count").unwrap(), 2);
        assert_eq!(t.get::<String>("app").unwrap(), "Distant");
        let l: Table = t.get("sessions").unwrap();
        let e: Table = l.get(1).unwrap();
        assert_eq!(e.get::<String>("path").unwrap(), "/s/1");
        assert_eq!(e.get::<String>("app").unwrap(), "org.autre");
    }
}
