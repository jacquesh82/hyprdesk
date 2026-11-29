//! Continuité avec le téléphone par KDE Connect (MLG-375) : service du cœur.
//!
//! hyprdesk ne parle pas au téléphone lui-même : `kdeconnectd` (paquet
//! `kdeconnect`) tient l'appairage, le réseau et les greffons du téléphone.
//! hyprdesk lit son état et appelle ses greffons sur le bus de session
//! (`org.kde.kdeconnect`, objets sous `/modules/kdeconnect`), jamais par
//! `kdeconnect-cli` :
//!
//! - appareils appairés et joignables, avec leur batterie (greffon
//!   `kdeconnect_battery`) : module « Téléphone » de la Barre, suivi en direct
//!   par `crate::sources` (`hd.phones()`) ;
//! - « Trouver mon téléphone » (`kdeconnect_findmyphone`, la sonnerie) ;
//! - presse-papiers : `kdeconnectd` le partage de lui-même dans les deux sens
//!   (greffon `kdeconnect_clipboard`, protocole data-control de Hyprland) ;
//!   hyprdesk offre en plus « Envoyer le presse-papiers » ;
//! - envoi d'un fichier (`kdeconnect_share`) : « Partager… » du bureau, le
//!   Coup d'œil (donc aussi la recherche `:f`, dont Espace l'ouvre) ;
//! - notifications du téléphone : `kdeconnectd` les pose par
//!   `org.freedesktop.Notifications`, donc dans le centre de notifications de
//!   hyprdesk quand il tient le serveur (rien à faire ici, dit par `doctor`).
//!
//! Rien n'apparaît sans appareil appairé et joignable. `kdeconnectd` absent
//! ou arrêté : `hyprdesk doctor` le dit.

use std::path::Path;
use std::time::Duration;

use crate::sources::{Props, prop_bool, prop_str, prop_strs, prop_uint};

/// Nom de `kdeconnectd` sur le bus de session.
pub const SERVICE: &str = "org.kde.kdeconnect";
/// Objet du démon : liste des appareils et signaux de la liste.
pub const DAEMON_PATH: &str = "/modules/kdeconnect";
const DAEMON_IFACE: &str = "org.kde.kdeconnect.daemon";
const DEVICE_IFACE: &str = "org.kde.kdeconnect.device";

/// Greffons de KDE Connect dont hyprdesk se sert.
pub const BATTERY: &str = "kdeconnect_battery";
pub const RING: &str = "kdeconnect_findmyphone";
pub const CLIPBOARD: &str = "kdeconnect_clipboard";
pub const SHARE: &str = "kdeconnect_share";
pub const NOTIFICATIONS: &str = "kdeconnect_notifications";

/// Où les distributions posent `kdeconnectd` (hors du PATH), et son fichier
/// d'activation D-Bus.
pub const DAEMON_FILES: &[&str] = &[
    "/usr/lib/kdeconnectd",
    "/usr/libexec/kdeconnectd",
    "/usr/lib/x86_64-linux-gnu/libexec/kdeconnectd",
    "/usr/lib/aarch64-linux-gnu/libexec/kdeconnectd",
    "/usr/share/dbus-1/services/org.kde.kdeconnect.service",
];

/// Délai d'un appel à `kdeconnectd` : au-delà, le démon est tenu pour absent.
const CALL_TIMEOUT: Duration = Duration::from_secs(3);

/// Batterie du téléphone (`org.kde.kdeconnect.device.battery`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// De 0 à 100.
    pub charge: u8,
    pub charging: bool,
}

/// Un appareil connu de `kdeconnectd`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// `smartphone`, `phone` (anciennes versions), `tablet`, `laptop`,
    /// `desktop`, `tv`.
    pub kind: String,
    pub reachable: bool,
    pub paired: bool,
    /// Greffons pris en charge des deux côtés (`supportedPlugins`).
    pub plugins: Vec<String>,
    /// Inconnue tant que le téléphone ne l'a pas envoyée (`charge` à -1).
    pub battery: Option<Battery>,
}

impl Device {
    pub fn has(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|p| p == plugin)
    }

    /// Montré par hyprdesk : appairé et joignable.
    pub fn usable(&self) -> bool {
        self.paired && self.reachable
    }

    /// Icône symbolique de l'appareil.
    pub fn icon(&self) -> &'static str {
        match self.kind.as_str() {
            "tablet" => "tablet-symbolic",
            "laptop" | "desktop" | "tv" => "computer-symbolic",
            _ => "smartphone-symbolic",
        }
    }
}

/// Chemin D-Bus d'un appareil, ou d'un de ses greffons (`battery`,
/// `findmyphone`, `clipboard`, `share`).
pub fn device_path(id: &str, plugin: Option<&str>) -> String {
    match plugin {
        Some(p) => format!("{DAEMON_PATH}/devices/{id}/{p}"),
        None => format!("{DAEMON_PATH}/devices/{id}"),
    }
}

/// Propriétés de `org.kde.kdeconnect.device` (toutes ou changées).
/// `isTrusted` des versions d'avant 20.08 vaut `isPaired`.
pub fn apply_device(d: &mut Device, p: &Props) {
    if let Some(n) = prop_str(p, "name") {
        d.name = n;
    }
    if let Some(t) = prop_str(p, "type") {
        d.kind = t;
    }
    if let Some(r) = prop_bool(p, "isReachable") {
        d.reachable = r;
    }
    if let Some(v) = prop_bool(p, "isPaired").or_else(|| prop_bool(p, "isTrusted")) {
        d.paired = v;
    }
    if let Some(list) = prop_strs(p, "supportedPlugins") {
        d.plugins = list;
    }
}

/// Propriétés de `org.kde.kdeconnect.device.battery` ; `charge` à -1 (rien
/// reçu du téléphone) : inconnue.
pub fn battery_from(p: &Props) -> Option<Battery> {
    let charge = prop_uint(p, "charge")?.min(100) as u8;
    Some(Battery {
        charge,
        charging: prop_bool(p, "isCharging").unwrap_or(false),
    })
}

/// Niveau de batterie pour la barre : `warning` à 20 % et moins, `critical`
/// à 10 % et moins, jamais en charge.
pub fn battery_state(b: Option<Battery>) -> &'static str {
    match b {
        Some(b) if !b.charging && b.charge <= 10 => "critical",
        Some(b) if !b.charging && b.charge <= 20 => "warning",
        _ => "normal",
    }
}

/// « 62 % », « 62 % · en charge », « batterie inconnue ».
pub fn battery_text(b: Option<Battery>) -> String {
    match b {
        Some(Battery {
            charge,
            charging: true,
        }) => crate::tr!("{c} % · en charge", c = charge),
        Some(Battery { charge, .. }) => format!("{charge} %"),
        None => crate::i18n::tr("batterie inconnue").to_string(),
    }
}

/// Appareils montrés (appairés et joignables), dans l'ordre des noms.
pub fn usable(list: &[Device]) -> Vec<&Device> {
    let mut v: Vec<&Device> = list.iter().filter(|d| d.usable()).collect();
    v.sort_by_key(|d| d.name.to_lowercase());
    v
}

// ---------------------------------------------------------------------------
// Bus de session.

async fn call<B>(
    conn: &zbus::Connection,
    path: &str,
    iface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<zbus::Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    match tokio::time::timeout(
        CALL_TIMEOUT,
        conn.call_method(Some(SERVICE), path, Some(iface), method, body),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => Err(zbus::Error::Failure(crate::tr!(
            "{m} : délai dépassé",
            m = method
        ))),
    }
}

async fn get_all(conn: &zbus::Connection, path: &str, iface: &str) -> zbus::Result<Props> {
    call(
        conn,
        path,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        &(iface,),
    )
    .await?
    .body()
    .deserialize()
}

/// Les appareils appairés, avec leur batterie (appel du démon, puis des
/// propriétés de chacun).
pub async fn devices(conn: &zbus::Connection) -> zbus::Result<Vec<Device>> {
    let ids: Vec<String> = call(conn, DAEMON_PATH, DAEMON_IFACE, "devices", &(false, true))
        .await?
        .body()
        .deserialize()?;
    let mut out = Vec::new();
    for id in ids {
        let mut d = Device {
            id: id.clone(),
            ..Device::default()
        };
        match get_all(conn, &device_path(&id, None), DEVICE_IFACE).await {
            Ok(p) => apply_device(&mut d, &p),
            Err(e) => {
                tracing::debug!("kdeconnect : {id} : {e}");
                continue;
            }
        }
        if d.reachable && d.has(BATTERY) {
            d.battery = get_all(
                conn,
                &device_path(&id, Some("battery")),
                "org.kde.kdeconnect.device.battery",
            )
            .await
            .ok()
            .as_ref()
            .and_then(battery_from);
        }
        out.push(d);
    }
    Ok(out)
}

/// Geste demandé au téléphone.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// « Trouver mon téléphone » : il sonne, même en silencieux.
    Ring,
    /// Le presse-papiers de l'ordinateur, envoyé au téléphone.
    Clipboard,
    /// Un fichier envoyé au téléphone (Téléchargements).
    Share(std::path::PathBuf),
}

impl Action {
    /// Greffon nécessaire.
    pub fn plugin(&self) -> &'static str {
        match self {
            Action::Ring => RING,
            Action::Clipboard => CLIPBOARD,
            Action::Share(_) => SHARE,
        }
    }
}

/// Envoie le geste à l'appareil `id`, s'il est joignable et le prend en
/// charge.
pub async fn act(conn: &zbus::Connection, id: &str, a: &Action) -> Result<(), String> {
    let list = devices(conn).await.map_err(|e| unreachable_daemon(&e))?;
    let d = list
        .iter()
        .find(|d| d.id == id || d.name == id)
        .ok_or_else(|| crate::tr!("aucun appareil appairé « {id} »", id = id))?;
    if !d.reachable {
        return Err(crate::tr!("{n} est hors de portée", n = d.name));
    }
    if !d.has(a.plugin()) {
        return Err(crate::tr!(
            "{n} n'a pas le greffon {p} (application KDE Connect du téléphone)",
            n = d.name,
            p = a.plugin()
        ));
    }
    let r = match a {
        Action::Ring => {
            call(
                conn,
                &device_path(&d.id, Some("findmyphone")),
                "org.kde.kdeconnect.device.findmyphone",
                "ring",
                &(),
            )
            .await
        }
        Action::Clipboard => {
            call(
                conn,
                &device_path(&d.id, Some("clipboard")),
                "org.kde.kdeconnect.device.clipboard",
                "sendClipboard",
                &(),
            )
            .await
        }
        Action::Share(p) => {
            let p = std::fs::canonicalize(p).map_err(|e| format!("{} : {e}", p.display()))?;
            call(
                conn,
                &device_path(&d.id, Some("share")),
                "org.kde.kdeconnect.device.share",
                "shareUrl",
                &(crate::filechooser::file_uri(&p),),
            )
            .await
        }
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

fn unreachable_daemon(e: &zbus::Error) -> String {
    crate::tr!("kdeconnectd ne répond pas ({e})", e = e)
}

/// Le bus de session, si `kdeconnectd` y tient déjà son nom : un appel ne
/// le démarre jamais par activation D-Bus (`doctor`, un menu ouvert).
async fn session() -> Result<zbus::Connection, String> {
    let c = zbus::Connection::session()
        .await
        .map_err(|e| crate::tr!("bus de session injoignable : {e}", e = e))?;
    let running = match zbus::fdo::DBusProxy::new(&c).await {
        Ok(d) => match zbus::names::BusName::try_from(SERVICE) {
            Ok(n) => d.name_has_owner(n).await.unwrap_or(false),
            Err(_) => false,
        },
        Err(_) => false,
    };
    if running {
        Ok(c)
    } else {
        Err(crate::i18n::tr("kdeconnectd n'est pas lancé").to_string())
    }
}

fn block_on<F: std::future::Future>(f: F) -> Option<F::Output> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
        .map(|rt| rt.block_on(f))
}

/// Les appareils appairés, hors de tout runtime (commande, fil à part).
/// `Err` : bus ou `kdeconnectd` injoignable.
pub fn devices_blocking() -> Result<Vec<Device>, String> {
    block_on(async {
        let c = session().await?;
        devices(&c).await.map_err(|e| unreachable_daemon(&e))
    })
    .unwrap_or_else(|| Err("runtime".into()))
}

/// [`act`] hors de tout runtime (commande, fil à part).
pub fn act_blocking(id: &str, a: &Action) -> Result<(), String> {
    block_on(async {
        let c = session().await?;
        act(&c, id, a).await
    })
    .unwrap_or_else(|| Err("runtime".into()))
}

/// Envoie `path` au téléphone dans un fil à part, puis le dit par une
/// notification (envoyé, ou la raison de l'échec) : pour l'interface.
pub fn share_in_background(id: String, name: String, path: std::path::PathBuf) {
    let _ = std::thread::Builder::new()
        .name("hyprdesk-kdeconnect".into())
        .spawn(move || {
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (urgency, body) = match act_blocking(&id, &Action::Share(path)) {
                Ok(()) => (
                    "normal",
                    crate::tr!("« {f} » envoyé à {n}", f = file, n = name),
                ),
                Err(e) => (
                    "critical",
                    crate::tr!("« {f} » non envoyé à {n} : {e}", f = file, n = name, e = e),
                ),
            };
            let _ = std::process::Command::new("notify-send")
                .args([
                    "-a",
                    "hyprdesk",
                    "-u",
                    urgency,
                    "-i",
                    "phone",
                    crate::i18n::tr("Téléphone"),
                    &body,
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
}

// ---------------------------------------------------------------------------
// Doctor et commande.

/// `kdeconnectd` installé (fichier du démon ou de son activation D-Bus).
pub fn installed() -> bool {
    DAEMON_FILES.iter().any(|f| Path::new(f).exists())
}

/// Ce que `doctor` sait de KDE Connect.
#[derive(Debug, Clone, PartialEq)]
pub enum Facts {
    /// Ni le démon ni son activation D-Bus.
    Absent,
    /// Installé, mais rien ne répond sur le bus.
    Stopped(String),
    Running(Vec<Device>),
}

/// Section « Téléphone » de `hyprdesk doctor`.
pub fn report(f: &Facts) -> String {
    use crate::i18n::tr;
    let mut s = tr("Téléphone (KDE Connect)").to_string();
    let mut line = |ok: Option<bool>, l: String| {
        let mark = match ok {
            Some(true) => "✓ ",
            Some(false) => "✗ ",
            None => "",
        };
        s.push_str(&format!("\n  {mark}{l}"));
    };
    match f {
        Facts::Absent => line(
            None,
            tr("kdeconnectd absent : installer le paquet kdeconnect, puis appairer le téléphone (application KDE Connect)")
                .to_string(),
        ),
        Facts::Stopped(e) => line(
            Some(false),
            crate::tr!(
                "kdeconnectd installé mais arrêté ({e}) : il démarre avec la session (démarrage XDG) ou par kdeconnect-app",
                e = e
            ),
        ),
        Facts::Running(list) => {
            line(Some(true), tr("kdeconnectd répond sur le bus de session").to_string());
            let paired: Vec<&Device> = list.iter().filter(|d| d.paired).collect();
            if paired.is_empty() {
                line(
                    None,
                    tr("aucun appareil appairé : rien n'apparaît dans la barre").to_string(),
                );
            }
            for d in paired {
                if !d.reachable {
                    line(None, crate::tr!("{n} : hors de portée", n = d.name));
                    continue;
                }
                let mut what = vec![battery_text(d.battery)];
                for (p, label) in [
                    (RING, tr("sonnerie")),
                    (CLIPBOARD, tr("presse-papiers")),
                    (SHARE, tr("fichiers")),
                    (NOTIFICATIONS, tr("notifications")),
                ] {
                    if d.has(p) {
                        what.push(label.to_string());
                    }
                }
                line(
                    Some(true),
                    crate::tr!("{n} : {w}", n = d.name, w = what.join(", ")),
                );
            }
        }
    }
    s
}

/// État pour `doctor`.
pub fn facts() -> Facts {
    match devices_blocking() {
        Ok(list) => Facts::Running(list),
        Err(_) if !installed() => Facts::Absent,
        Err(e) => Facts::Stopped(e),
    }
}

/// `hyprdesk phone [list [--json] | ring <appareil> | clipboard <appareil> |
/// send <appareil> <fichier>]` : `<appareil>` est l'identifiant ou le nom.
pub fn cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    const USAGE: &str = "usage : hyprdesk phone [list [--json] | ring <appareil> | clipboard <appareil> | send <appareil> <fichier>]";
    let fail = |e: String| {
        eprintln!("{}", crate::tr!("hyprdesk phone : {e}", e = e));
        ExitCode::FAILURE
    };
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let action = match a.as_slice() {
        [] | ["list"] | ["list", "--json"] => {
            let list = match devices_blocking() {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            if a.last() == Some(&"--json") {
                let v: Vec<serde_json::Value> = list
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                            "id": d.id,
                            "name": d.name,
                            "type": d.kind,
                            "paired": d.paired,
                            "reachable": d.reachable,
                            "battery": d.battery.map(|b| b.charge),
                            "charging": d.battery.map(|b| b.charging),
                            "plugins": d.plugins,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::Array(v));
            } else if list.is_empty() {
                println!("{}", crate::i18n::tr("aucun appareil appairé"));
            } else {
                for d in &list {
                    let state = if d.reachable {
                        battery_text(d.battery)
                    } else {
                        crate::i18n::tr("hors de portée").to_string()
                    };
                    println!("{}\t{}\t{}", d.id, d.name, state);
                }
            }
            return ExitCode::SUCCESS;
        }
        ["ring", id] => (id.to_string(), Action::Ring),
        ["clipboard", id] => (id.to_string(), Action::Clipboard),
        ["send", id, f] => (id.to_string(), Action::Share(f.into())),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match act_blocking(&action.0, &action.1) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::tests::{props, s};
    use zbus::zvariant::{OwnedValue, Value};

    fn b(v: bool) -> OwnedValue {
        OwnedValue::from(v)
    }

    fn i(v: i32) -> OwnedValue {
        OwnedValue::from(v)
    }

    fn strs(v: &[&str]) -> OwnedValue {
        let list: Vec<String> = v.iter().map(|s| s.to_string()).collect();
        OwnedValue::try_from(Value::from(list)).unwrap()
    }

    /// `GetAll` de `org.kde.kdeconnect.device` relevé sur kdeconnectd 24.12
    /// (téléphone Android appairé, joignable).
    fn pixel() -> Props {
        props(vec![
            ("type", s("smartphone")),
            ("name", s("Pixel 8")),
            ("iconName", s("smartphone")),
            ("statusIconName", s("smartphoneconnected")),
            ("isReachable", b(true)),
            ("isPaired", b(true)),
            ("isPairRequested", b(false)),
            ("isPairRequestedByPeer", b(false)),
            ("pairState", i(3)),
            (
                "supportedPlugins",
                strs(&[
                    "kdeconnect_battery",
                    "kdeconnect_clipboard",
                    "kdeconnect_findmyphone",
                    "kdeconnect_notifications",
                    "kdeconnect_ping",
                    "kdeconnect_share",
                ]),
            ),
        ])
    }

    #[test]
    fn appareil_decode() {
        let mut d = Device {
            id: "a1b2".into(),
            ..Device::default()
        };
        apply_device(&mut d, &pixel());
        assert_eq!(d.name, "Pixel 8");
        assert_eq!(d.kind, "smartphone");
        assert!(d.usable());
        assert!(d.has(RING) && d.has(CLIPBOARD) && d.has(SHARE));
        assert!(!d.has("kdeconnect_sftp"));
        assert_eq!(d.icon(), "smartphone-symbolic");
        // Chaque icône d'appareil a son glyphe (jamais le thème d'icônes).
        for kind in [
            "smartphone",
            "phone",
            "tablet",
            "laptop",
            "desktop",
            "tv",
            "",
        ] {
            let icon = Device {
                kind: kind.into(),
                ..Device::default()
            }
            .icon();
            assert!(crate::ui::icons::get(icon).is_some(), "{icon}");
        }
        // Signal de portée : seule la propriété changée.
        apply_device(&mut d, &props(vec![("isReachable", b(false))]));
        assert!(!d.usable());
        assert_eq!(d.name, "Pixel 8", "le reste demeure");
        // Versions d'avant 20.08 : isTrusted.
        let mut old = Device::default();
        apply_device(
            &mut old,
            &props(vec![("isTrusted", b(true)), ("type", s("tablet"))]),
        );
        assert!(old.paired);
        assert_eq!(old.icon(), "tablet-symbolic");
    }

    #[test]
    fn batterie_decodee() {
        assert_eq!(
            battery_from(&props(vec![("charge", i(62)), ("isCharging", b(true))])),
            Some(Battery {
                charge: 62,
                charging: true
            })
        );
        // Rien reçu du téléphone : -1.
        assert_eq!(
            battery_from(&props(vec![("charge", i(-1)), ("isCharging", b(false))])),
            None
        );
        assert_eq!(battery_from(&props(vec![])), None);
    }

    #[test]
    fn niveaux_et_texte() {
        let at = |charge, charging| Some(Battery { charge, charging });
        assert_eq!(battery_state(at(62, false)), "normal");
        assert_eq!(battery_state(at(20, false)), "warning");
        assert_eq!(battery_state(at(10, false)), "critical");
        assert_eq!(battery_state(at(5, true)), "normal", "en charge");
        assert_eq!(battery_state(None), "normal");
        assert_eq!(battery_text(at(62, false)), "62 %");
        assert!(battery_text(at(62, true)).starts_with("62 %"));
        assert!(!battery_text(None).is_empty());
    }

    #[test]
    fn seuls_les_appareils_joignables() {
        let d = |name: &str, paired, reachable| Device {
            id: name.into(),
            name: name.into(),
            paired,
            reachable,
            ..Device::default()
        };
        let list = [
            d("zeta", true, true),
            d("Alpha", true, true),
            d("loin", true, false),
            d("inconnu", false, true),
        ];
        let names: Vec<&str> = usable(&list).iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "zeta"]);
        assert!(usable(&[]).is_empty());
    }

    #[test]
    fn chemins_et_greffons() {
        assert_eq!(
            device_path("a1b2", None),
            "/modules/kdeconnect/devices/a1b2"
        );
        assert_eq!(
            device_path("a1b2", Some("findmyphone")),
            "/modules/kdeconnect/devices/a1b2/findmyphone"
        );
        assert_eq!(Action::Ring.plugin(), RING);
        assert_eq!(Action::Share("/x".into()).plugin(), SHARE);
    }

    #[test]
    fn rapport_du_doctor() {
        let r = report(&Facts::Absent);
        assert!(r.contains("kdeconnect"), "{r}");
        assert!(report(&Facts::Stopped("x".into())).contains("✗"));
        let r = report(&Facts::Running(vec![]));
        assert!(r.contains("✓") && r.lines().count() == 3, "{r}");
        let mut d = Device {
            id: "a1b2".into(),
            ..Device::default()
        };
        apply_device(&mut d, &pixel());
        d.battery = Some(Battery {
            charge: 62,
            charging: false,
        });
        let mut away = d.clone();
        away.name = "Tablette".into();
        away.reachable = false;
        let r = report(&Facts::Running(vec![d, away]));
        assert!(r.contains("Pixel 8 : 62 %"), "{r}");
        assert!(r.contains("Tablette"), "{r}");
        assert_eq!(r.lines().count(), 4, "{r}");
    }
}
