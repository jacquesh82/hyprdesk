use iced::{
    futures::{FutureExt, SinkExt, Stream, StreamExt, future, stream::select},
    stream,
};
use std::{
    collections::HashMap,
    ffi::OsString,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    time::Duration,
};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    fdo::{DBusProxy, ManagedObjects, ObjectManagerProxy},
    proxy::MethodFlags,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue},
};

const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VolumeId {
    path: OwnedObjectPath,
    block_id: String,
    filesystem_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub id: VolumeId,
    pub label: String,
    pub device: PathBuf,
    pub mount_points: Vec<PathBuf>,
    /// USB or removable media; otherwise an internal disk the system does not use.
    pub removable: bool,
    /// Filesystem type and partition size.
    pub kind: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub enum Change {
    Open(PathBuf),
    Unmounted(Vec<PathBuf>),
}

type Properties = HashMap<String, OwnedValue>;

fn text<'a>(properties: &'a Properties, name: &str) -> &'a str {
    properties
        .get(name)
        .and_then(|value| <&str>::try_from(value).ok())
        .unwrap_or_default()
}

fn boolean(properties: &Properties, name: &str) -> bool {
    properties
        .get(name)
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or_default()
}

fn path_property<'a>(properties: &'a Properties, name: &str) -> Option<&'a ObjectPath<'a>> {
    properties.get(name)?.try_into().ok()
}

fn byte_path(mut bytes: Vec<u8>) -> Option<PathBuf> {
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    if bytes.contains(&0) {
        return None;
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

/// Where a user mounts a data disk, as opposed to the system's own mount points.
fn user_mount(path: &Path) -> bool {
    ["/media", "/run/media", "/mnt"]
        .iter()
        .any(|root| path.starts_with(root) && path != Path::new(root))
}

fn volumes(objects: &ManagedObjects) -> Vec<Volume> {
    let mut volumes = Vec::new();
    for (path, interfaces) in objects {
        let (Some(block), Some(filesystem)) = (interfaces.get(BLOCK), interfaces.get(FILESYSTEM))
        else {
            continue;
        };
        if boolean(block, "HintIgnore") || text(block, "IdUsage") != "filesystem" {
            continue;
        }
        // Unlocked LUKS filesystems may only identify the drive on their backing block.
        let direct = path_property(block, "Drive").filter(|drive| drive.as_str() != "/");
        let drive = direct.or_else(|| {
            let backing = path_property(block, "CryptoBackingDevice")?;
            path_property(objects.get(backing)?.get(BLOCK)?, "Drive")
        });
        let Some(device) = block
            .get("Device")
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| Vec::<u8>::try_from(value).ok())
            .and_then(byte_path)
        else {
            continue;
        };
        // UDisks2 does not always tie an NVMe partition to its drive: that is an
        // internal disk (MLG-787). Without a drive, a loop or bare mapper device
        // is not a disk.
        let drive = drive.and_then(|drive| objects.get(drive)?.get(DRIVE));
        let virtual_device = ["loop", "dm-", "zram", "ram", "nbd"].iter().any(|prefix| {
            path.rsplit('/').next().is_some_and(|name| {
                name.starts_with(prefix) || name.starts_with(&prefix.replace('-', "_2d"))
            })
        });
        let encrypted = path_property(block, "CryptoBackingDevice")
            .is_some_and(|backing| backing.as_str() != "/");
        if drive.is_none() && virtual_device && !encrypted {
            continue;
        }
        let removable = drive.is_some_and(|drive| {
            text(drive, "ConnectionBus") == "usb"
                || boolean(drive, "Removable")
                || boolean(drive, "MediaRemovable")
        });
        let mut mount_points = filesystem
            .get("MountPoints")
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| Vec::<Vec<u8>>::try_from(value).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(byte_path)
            .collect::<Vec<_>>();
        if mount_points.iter().any(|mount| mount == Path::new("/")) {
            continue;
        }
        // An internal disk is offered unless the system holds it (root, /home, /boot…).
        if !removable && !mount_points.iter().all(|mount| user_mount(mount)) {
            continue;
        }
        mount_points.sort();
        mount_points.dedup();
        let name = text(block, "IdLabel");
        let name = if name.trim().is_empty() {
            text(block, "HintName")
        } else {
            name
        };
        let label = if name.trim().is_empty() {
            crate::model::display_name(&device)
        } else {
            crate::model::display_component(name.as_ref())
        };
        volumes.push(Volume {
            id: VolumeId {
                path: path.clone(),
                block_id: text(block, "Id").into(),
                filesystem_id: text(block, "IdUUID").into(),
            },
            label,
            device,
            mount_points,
            removable,
            kind: text(block, "IdType").into(),
            size: block
                .get("Size")
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or_default(),
        });
    }
    volumes.sort_by(|a, b| (&a.label, &a.device).cmp(&(&b.label, &b.device)));
    volumes
}

async fn list(connection: &Connection) -> Result<Vec<Volume>, String> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let manager = ObjectManagerProxy::builder(connection)
            .destination(SERVICE)?
            .path(ROOT)?
            .build()
            .await?;
        manager
            .get_managed_objects()
            .await
            .map(|objects| volumes(&objects))
            .map_err(zbus::Error::from)
    })
    .await
    .map_err(|_| "UDisks2: Timeout / Délai dépassé".to_owned())?
    .map_err(|error| error.to_string())
}

fn changed(message: zbus::Result<zbus::Message>) -> future::Ready<Option<()>> {
    future::ready(message.ok().and_then(|message| {
        matches!(
            message.header().member().map(|member| member.as_str()),
            Some("InterfacesAdded" | "InterfacesRemoved" | "PropertiesChanged")
        )
        .then_some(())
    }))
}

pub fn subscription() -> impl Stream<Item = Vec<Volume>> {
    stream::channel(4, async |mut output| {
        let Ok(connection) = Connection::system().await else {
            return;
        };
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal);
        let Ok(rule) = rule
            .sender(SERVICE)
            .and_then(|rule| rule.path_namespace(ROOT))
        else {
            return;
        };
        let Ok(signals) = MessageStream::for_match_rule(rule.build(), &connection, Some(64)).await
        else {
            return;
        };
        let Ok(bus) = DBusProxy::new(&connection).await else {
            return;
        };
        let Ok(owners) = bus
            .receive_name_owner_changed_with_args(&[(0, SERVICE)])
            .await
        else {
            return;
        };
        let mut events = select(signals.filter_map(changed), owners.map(|_| ()));
        let mut previous = None;
        loop {
            let volumes = list(&connection).await.unwrap_or_default();
            if previous.as_ref() != Some(&volumes) {
                previous = Some(volumes.clone());
                if output.send(volumes).await.is_err() {
                    return;
                }
            }
            if events.next().await.is_none() {
                return;
            }
            // Partition discovery typically arrives as a short burst of signals.
            tokio::time::sleep(Duration::from_millis(120)).await;
            for _ in 0..64 {
                if !matches!(events.next().now_or_never(), Some(Some(()))) {
                    break;
                }
            }
        }
    })
}

pub async fn change(
    id: VolumeId,
    mount: bool,
    missing: String,
    timeout: String,
) -> Result<Change, String> {
    tokio::time::timeout(Duration::from_secs(90), async {
        let connection = Connection::system()
            .await
            .map_err(|error| error.to_string())?;
        // Validate the volume again before acting in case the kernel reused the same device node.
        let mut current = list(&connection)
            .await?
            .into_iter()
            .find(|volume| volume.id == id)
            .ok_or(missing)?;
        if mount && !current.mount_points.is_empty() {
            return Ok(Change::Open(current.mount_points.remove(0)));
        }
        if !mount && current.mount_points.is_empty() {
            return Ok(Change::Unmounted(Vec::new()));
        }
        let filesystem = Proxy::new(&connection, SERVICE, id.path, FILESYSTEM)
            .await
            .map_err(|error| error.to_string())?;
        let options = HashMap::<&str, OwnedValue>::new();
        let flags = MethodFlags::AllowInteractiveAuth.into();
        if mount {
            let path: Option<String> = filesystem
                .call_with_flags("Mount", flags, &(options,))
                .await
                .map_err(|error| error.to_string())?;
            let path = path
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .ok_or("Missing UDisks2 mount path / Point de montage UDisks2 introuvable")?;
            Ok(Change::Open(path))
        } else {
            filesystem
                .call_with_flags::<_, _, ()>("Unmount", flags, &(options,))
                .await
                .map_err(|error| error.to_string())?;
            Ok(Change::Unmounted(current.mount_points))
        }
    })
    .await
    .map_err(|_| timeout)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::{names::OwnedInterfaceName, zvariant::Value};

    #[test]
    fn recognizes_fixed_usb_drives_and_preserves_mount_path_bytes() {
        let drive = ObjectPath::try_from("/org/freedesktop/UDisks2/drives/example").unwrap();
        let usb = HashMap::from([
            (
                "ConnectionBus".into(),
                OwnedValue::try_from(Value::from("usb")).unwrap(),
            ),
            ("Removable".into(), OwnedValue::from(false)),
        ]);
        let block = HashMap::from([
            (
                "Drive".into(),
                OwnedValue::try_from(Value::from(drive.clone())).unwrap(),
            ),
            (
                "IdUsage".into(),
                OwnedValue::try_from(Value::from("filesystem")).unwrap(),
            ),
            (
                "Device".into(),
                OwnedValue::try_from(Value::from(b"/dev/sdz1\0".to_vec())).unwrap(),
            ),
        ]);
        let filesystem = HashMap::from([(
            "MountPoints".into(),
            OwnedValue::try_from(Value::from(vec![b"/media/TEST-\xff\0".to_vec()])).unwrap(),
        )]);
        let path =
            OwnedObjectPath::try_from("/org/freedesktop/UDisks2/block_devices/sdz1").unwrap();
        let objects = HashMap::from([
            (
                drive.into(),
                HashMap::from([(OwnedInterfaceName::try_from(DRIVE).unwrap(), usb)]),
            ),
            (
                path,
                HashMap::from([
                    (OwnedInterfaceName::try_from(BLOCK).unwrap(), block),
                    (
                        OwnedInterfaceName::try_from(FILESYSTEM).unwrap(),
                        filesystem,
                    ),
                ]),
            ),
        ]);
        let entries = volumes(&objects);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "sdz1");
        assert_eq!(
            entries[0].mount_points,
            [PathBuf::from(OsString::from_vec(
                b"/media/TEST-\xff".to_vec()
            ))]
        );
    }

    #[test]
    fn offers_internal_disks_the_system_does_not_hold() {
        let drive = ObjectPath::try_from("/org/freedesktop/UDisks2/drives/nvme").unwrap();
        let nvme = HashMap::from([(
            "ConnectionBus".into(),
            OwnedValue::try_from(Value::from("")).unwrap(),
        )]);
        let mut objects = HashMap::from([(
            drive.clone().into(),
            HashMap::from([(OwnedInterfaceName::try_from(DRIVE).unwrap(), nvme)]),
        )]);
        for (name, label, mounts) in [
            ("nvme2n1p1", "Files", vec![]),
            (
                "nvme3n1p1",
                "Data",
                vec![b"/run/media/user/Data\0".to_vec()],
            ),
            ("nvme1n1p2", "", vec![b"/\0".to_vec(), b"/home\0".to_vec()]),
            ("nvme4n1p1", "Home", vec![b"/home\0".to_vec()]),
        ] {
            let block = HashMap::from([
                (
                    "Drive".into(),
                    OwnedValue::try_from(Value::from(drive.clone())).unwrap(),
                ),
                ("HintSystem".into(), OwnedValue::from(true)),
                (
                    "IdUsage".into(),
                    OwnedValue::try_from(Value::from("filesystem")).unwrap(),
                ),
                (
                    "IdLabel".into(),
                    OwnedValue::try_from(Value::from(label)).unwrap(),
                ),
                (
                    "Device".into(),
                    OwnedValue::try_from(Value::from(format!("/dev/{name}\0").into_bytes()))
                        .unwrap(),
                ),
            ]);
            let filesystem = HashMap::from([(
                "MountPoints".into(),
                OwnedValue::try_from(Value::from(mounts)).unwrap(),
            )]);
            objects.insert(
                OwnedObjectPath::try_from(format!("/org/freedesktop/UDisks2/block_devices/{name}"))
                    .unwrap(),
                HashMap::from([
                    (OwnedInterfaceName::try_from(BLOCK).unwrap(), block),
                    (
                        OwnedInterfaceName::try_from(FILESYSTEM).unwrap(),
                        filesystem,
                    ),
                ]),
            );
        }
        let entries = volumes(&objects);
        let labels = entries
            .iter()
            .map(|volume| (volume.label.as_str(), volume.removable))
            .collect::<Vec<_>>();
        assert_eq!(labels, [("Data", false), ("Files", false)]);
        // The same disks when UDisks2 names no drive for them (NVMe), and a
        // loop device, which stays out.
        let bare = ObjectPath::try_from("/").unwrap();
        for interfaces in objects.values_mut() {
            if let Some(block) = interfaces.get_mut(BLOCK) {
                block.insert(
                    "Drive".into(),
                    OwnedValue::try_from(Value::from(bare.clone())).unwrap(),
                );
            }
        }
        assert_eq!(volumes(&objects).len(), 2);
        let files = OwnedObjectPath::try_from("/org/freedesktop/UDisks2/block_devices/nvme2n1p1");
        let files = objects.remove(&files.unwrap()).unwrap();
        objects.insert(
            OwnedObjectPath::try_from("/org/freedesktop/UDisks2/block_devices/loop0").unwrap(),
            files,
        );
        assert_eq!(volumes(&objects).len(), 1);
    }
}
