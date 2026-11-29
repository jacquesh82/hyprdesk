//! Téléphone par KDE Connect (MLG-375) : appareils appairés et leur
//! batterie, suivis sur le bus de session. Chaque signal de `kdeconnectd`
//! sous `/modules/kdeconnect` (appareil ajouté, portée, appairage, greffons,
//! batterie `refreshed`…) fait relire l'état, une fois la rafale passée.
//! Le modèle et les appels vivent dans `crate::kdeconnect`.

use std::time::Duration;

use iced::futures::{FutureExt, StreamExt};
use mlua::{Lua, Table};

use super::Slot;
use crate::kdeconnect::{self as kc, Device};

const NAMES: &[&str] = &[kc::SERVICE];

pub(super) static SLOT: Slot<Vec<Device>> = Slot::new();

/// Rafale de signaux (un appareil qui arrive en envoie plusieurs) : l'état
/// n'est relu qu'après ce calme.
const SETTLE: Duration = Duration::from_millis(250);

async fn session(conn: zbus::Connection, _name: &'static str) -> zbus::Result<()> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(kc::SERVICE)?
        .path_namespace(kc::DAEMON_PATH)?
        .build();
    let mut stream = zbus::MessageStream::for_match_rule(rule, &conn, Some(256)).await?;
    SLOT.set(Some(kc::devices(&conn).await?));
    while let Some(msg) = stream.next().await {
        msg?;
        loop {
            match tokio::time::timeout(SETTLE, stream.next()).await {
                Ok(Some(m)) => {
                    m?;
                }
                Ok(None) => return Ok(()),
                Err(_) => break,
            }
        }
        SLOT.set(Some(kc::devices(&conn).await?));
    }
    Ok(())
}

pub(super) async fn run() {
    super::follow_on(super::session_bus().await, &SLOT, NAMES, |conn, name| {
        session(conn, name).boxed()
    })
    .await;
}

/// Appareils appairés et joignables, pour l'interface (Coup d'œil) : jamais
/// d'attente. Le premier appel démarre le suivi dans un fil à part et rend
/// une liste vide ; les suivants lisent l'instantané.
pub fn peek() -> Vec<Device> {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("hyprdesk-kdeconnect".into())
            .spawn(|| SLOT.ensure(|| super::spawn(run())));
    });
    SLOT.read(|s| {
        s.map(|l| kc::usable(l).into_iter().cloned().collect())
            .unwrap_or_default()
    })
}

/// Table de `hd.phones()` : `devices` (appairés et joignables, par nom) et
/// `app` (`kdeconnect-app` installé).
pub fn to_lua(lua: &Lua, list: &[Device], app: bool) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let devices = lua.create_table()?;
    for (i, d) in kc::usable(list).into_iter().enumerate() {
        let e = lua.create_table()?;
        e.set("id", d.id.as_str())?;
        e.set("name", d.name.as_str())?;
        e.set("type", d.kind.as_str())?;
        e.set("icon", d.icon())?;
        if let Some(b) = d.battery {
            e.set("battery", b.charge)?;
            e.set("charging", b.charging)?;
        }
        e.set("level", kc::battery_state(d.battery))?;
        e.set("text", kc::battery_text(d.battery))?;
        e.set("ring", d.has(kc::RING))?;
        e.set("clipboard", d.has(kc::CLIPBOARD))?;
        e.set("share", d.has(kc::SHARE))?;
        devices.set(i + 1, e)?;
    }
    t.set("devices", devices)?;
    t.set("app", app)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kdeconnect::Battery;

    #[test]
    fn table_lua() {
        let lua = Lua::new();
        let phone = Device {
            id: "a1b2".into(),
            name: "Pixel 8".into(),
            kind: "smartphone".into(),
            reachable: true,
            paired: true,
            plugins: vec![kc::BATTERY.into(), kc::RING.into()],
            battery: Some(Battery {
                charge: 15,
                charging: false,
            }),
        };
        let away = Device {
            id: "c3".into(),
            name: "Tablette".into(),
            reachable: false,
            paired: true,
            ..Device::default()
        };
        let t = to_lua(&lua, &[away, phone], false).unwrap();
        let d: Table = t.get("devices").unwrap();
        assert_eq!(d.raw_len(), 1, "seul l'appareil joignable");
        let p: Table = d.get(1).unwrap();
        assert_eq!(p.get::<String>("name").unwrap(), "Pixel 8");
        assert_eq!(p.get::<String>("icon").unwrap(), "smartphone-symbolic");
        assert_eq!(p.get::<u8>("battery").unwrap(), 15);
        assert_eq!(p.get::<String>("level").unwrap(), "warning");
        assert_eq!(p.get::<String>("text").unwrap(), "15 %");
        assert!(p.get::<bool>("ring").unwrap());
        assert!(!p.get::<bool>("clipboard").unwrap());
        assert!(!t.get::<bool>("app").unwrap());
    }

    /// Les tests n'ouvrent pas le bus : rien, sans attendre.
    #[test]
    fn rien_sans_bus() {
        assert!(peek().is_empty());
    }

    // Un faux kdeconnectd, aux noms et signatures relevés sur kdeconnectd
    // 24.12 (`busctl --user introspect org.kde.kdeconnect …`).

    struct FakeDaemon;

    #[zbus::interface(name = "org.kde.kdeconnect.daemon")]
    impl FakeDaemon {
        #[zbus(name = "devices")]
        fn devices(&self, only_reachable: bool, only_paired: bool) -> Vec<String> {
            assert!(
                !only_reachable && only_paired,
                "appairés, joignables ou non"
            );
            vec!["a1b2".into(), "c3d4".into()]
        }
    }

    struct FakeDevice {
        name: &'static str,
        reachable: bool,
        plugins: Vec<String>,
    }

    #[zbus::interface(name = "org.kde.kdeconnect.device")]
    impl FakeDevice {
        #[zbus(property, name = "name")]
        fn name(&self) -> String {
            self.name.into()
        }
        #[zbus(property, name = "type")]
        fn kind(&self) -> String {
            "smartphone".into()
        }
        #[zbus(property, name = "isReachable")]
        fn is_reachable(&self) -> bool {
            self.reachable
        }
        #[zbus(property, name = "isPaired")]
        fn is_paired(&self) -> bool {
            true
        }
        #[zbus(property, name = "supportedPlugins")]
        fn supported_plugins(&self) -> Vec<String> {
            self.plugins.clone()
        }
    }

    struct FakeBattery {
        charge: i32,
        charging: bool,
    }

    #[zbus::interface(name = "org.kde.kdeconnect.device.battery")]
    impl FakeBattery {
        #[zbus(property, name = "charge")]
        fn charge(&self) -> i32 {
            self.charge
        }
        #[zbus(property, name = "isCharging")]
        fn is_charging(&self) -> bool {
            self.charging
        }
        #[zbus(signal, name = "refreshed")]
        async fn refreshed(
            emitter: &zbus::object_server::SignalEmitter<'_>,
            is_charging: bool,
            charge: i32,
        ) -> zbus::Result<()>;
    }

    struct FakeRing(std::sync::Arc<std::sync::atomic::AtomicU32>);

    #[zbus::interface(name = "org.kde.kdeconnect.device.findmyphone")]
    impl FakeRing {
        #[zbus(name = "ring")]
        fn ring(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Liste, batterie, sonnerie par identifiant et par nom, refus (hors de
    /// portée, greffon absent), puis suivi : un `refreshed` de la batterie
    /// relit l'état, le départ du démon le vide.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn faux_kdeconnectd_sur_le_bus() {
        let rung = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let srv = zbus::Connection::session().await.unwrap();
        let os = srv.object_server();
        os.at(kc::DAEMON_PATH, FakeDaemon).await.unwrap();
        os.at(
            kc::device_path("a1b2", None),
            FakeDevice {
                name: "Pixel 8",
                reachable: true,
                plugins: vec![kc::BATTERY.into(), kc::RING.into(), kc::SHARE.into()],
            },
        )
        .await
        .unwrap();
        os.at(
            kc::device_path("a1b2", Some("battery")),
            FakeBattery {
                charge: 62,
                charging: false,
            },
        )
        .await
        .unwrap();
        os.at(
            kc::device_path("a1b2", Some("findmyphone")),
            FakeRing(rung.clone()),
        )
        .await
        .unwrap();
        os.at(
            kc::device_path("c3d4", None),
            FakeDevice {
                name: "Tablette",
                reachable: false,
                plugins: vec![kc::RING.into()],
            },
        )
        .await
        .unwrap();
        srv.request_name(kc::SERVICE).await.unwrap();

        let c = zbus::Connection::session().await.unwrap();
        let list = kc::devices(&c).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Pixel 8");
        assert_eq!(
            list[0].battery,
            Some(kc::Battery {
                charge: 62,
                charging: false
            })
        );
        assert!(list[0].usable() && !list[1].usable());
        assert_eq!(list[1].battery, None, "hors de portée : pas lue");

        kc::act(&c, "a1b2", &kc::Action::Ring).await.unwrap();
        kc::act(&c, "Pixel 8", &kc::Action::Ring).await.unwrap();
        assert_eq!(rung.load(std::sync::atomic::Ordering::SeqCst), 2);
        let e = kc::act(&c, "c3d4", &kc::Action::Ring).await.unwrap_err();
        assert!(e.contains("Tablette"), "{e}");
        let e = kc::act(&c, "a1b2", &kc::Action::Clipboard)
            .await
            .unwrap_err();
        assert!(e.contains(kc::CLIPBOARD), "{e}");
        assert!(kc::act(&c, "inconnu", &kc::Action::Ring).await.is_err());
        assert_eq!(rung.load(std::sync::atomic::Ordering::SeqCst), 2);

        // Suivi en direct.
        tokio::spawn(super::super::follow_on(
            Some(c.clone()),
            &SLOT,
            NAMES,
            |conn, name| session(conn, name).boxed(),
        ));
        let charge = || {
            SLOT.read(|s| {
                s.and_then(|l| l.iter().find(|d| d.id == "a1b2").and_then(|d| d.battery))
                    .map(|b| b.charge)
            })
        };
        let until = |want: Option<u8>| async move {
            for _ in 0..100 {
                if charge() == want {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            false
        };
        assert!(until(Some(62)).await, "premier état");
        let bat = os
            .interface::<_, FakeBattery>(kc::device_path("a1b2", Some("battery")))
            .await
            .unwrap();
        bat.get_mut().await.charge = 15;
        FakeBattery::refreshed(bat.signal_emitter(), false, 15)
            .await
            .unwrap();
        assert!(until(Some(15)).await, "relu après refreshed");
        srv.release_name(kc::SERVICE).await.unwrap();
        assert!(until(None).await, "démon parti : vidé");
    }
}
