//! Qui se sert de la caméra, du micro ou de l'écran en ce moment (MLG-485).
//!
//! Le portail (xdg-desktop-portal) ne voit que les applications qui lui
//! demandent : une application isolée (Flatpak) y est obligée, une
//! application installée par le système ouvre la caméra et le micro
//! directement (`/dev/video*`, ALSA, PipeWire), sans rien demander. Le témoin
//! doit donc regarder les appareils eux-mêmes, pas le portail :
//!
//! - **PipeWire** (`pw-dump`) : les flux d'entrée (`Stream/Input/*`) en cours
//!   de lecture et le nœud qu'ils lisent. Une source vidéo V4L2 ou libcamera
//!   est la caméra, une source audio le micro, la source vidéo du portail de
//!   Hyprland (xdph) un partage d'écran. Le flux nomme son application
//!   (`application.name`, `application.process.*`).
//! - **`/proc`** : les programmes de la session qui tiennent ouvert un
//!   périphérique de caméra (`/dev/video*`) ou de capture ALSA
//!   (`/dev/snd/pcmC*D*c`) sans passer par PipeWire, Chromium et Brave en tête.
//!
//! Lu par Réglages → Confidentialité et sécurité et par le module « Caméra et
//! micro » de la Barre (`hd.media_in_use()`).

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

/// Un programme qui se sert d'un appareil.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct User {
    pub pid: Option<u32>,
    /// Le programme, sans chemin (`brave`, `firefox`).
    pub program: String,
    /// Le nom que l'application donne à PipeWire (`Brave`), s'il est connu.
    pub label: Option<String>,
    /// L'icône que l'application donne à PipeWire, s'il y en a une.
    pub icon: Option<String>,
}

impl User {
    /// Le même programme : même processus, sinon même programme.
    fn same(&self, o: &User) -> bool {
        match (self.pid, o.pid) {
            (Some(a), Some(b)) if a == b => true,
            _ => !self.program.is_empty() && self.program == o.program,
        }
    }
}

/// Ce qui se sert de chaque appareil.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InUse {
    pub camera: Vec<User>,
    pub microphone: Vec<User>,
    /// Partages d'écran par le portail : l'application qui lit le flux.
    pub screen: Vec<User>,
}

impl InUse {
    pub fn any(&self) -> bool {
        !self.camera.is_empty() || !self.microphone.is_empty() || !self.screen.is_empty()
    }

    fn push(list: &mut Vec<User>, u: User) {
        match list.iter_mut().find(|x| x.same(&u)) {
            // Le flux PipeWire nomme mieux que `/proc` : il complète.
            Some(x) => {
                if x.label.is_none() {
                    x.label = u.label;
                }
                if x.icon.is_none() {
                    x.icon = u.icon;
                }
                if x.pid.is_none() {
                    x.pid = u.pid;
                }
            }
            None => list.push(u),
        }
    }

    /// Ajoute ce qu'un autre relevé a trouvé, sans doublon.
    pub fn merge(&mut self, o: InUse) {
        for u in o.camera {
            Self::push(&mut self.camera, u);
        }
        for u in o.microphone {
            Self::push(&mut self.microphone, u);
        }
        for u in o.screen {
            Self::push(&mut self.screen, u);
        }
    }
}

/// Le service de PipeWire lui-même : il tient les appareils pour les autres.
const DAEMONS: &[&str] = &[
    "pipewire",
    "wireplumber",
    "pipewire-pulse",
    "pipewire-media-session",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Device {
    Camera,
    Microphone,
    Screen,
}

fn props(node: &Value) -> &Value {
    &node["info"]["props"]
}

fn prop<'a>(node: &'a Value, k: &str) -> Option<&'a str> {
    props(node)[k].as_str().filter(|s| !s.is_empty())
}

/// L'appareil derrière un nœud source, s'il en est un qui compte.
fn device_of(node: &Value) -> Option<Device> {
    let class = prop(node, "media.class")?;
    let api = prop(node, "device.api").unwrap_or_default();
    let path = prop(node, "object.path").unwrap_or_default();
    let name = prop(node, "node.name").unwrap_or_default();
    match class {
        "Video/Source" | "Video/Source/Virtual" => {
            if matches!(api, "v4l2" | "libcamera")
                || path.starts_with("v4l2:")
                || path.starts_with("libcamera:")
            {
                Some(Device::Camera)
            } else if name.starts_with("xdph")
                || prop(node, "application.name").is_some_and(|a| a.contains("xdg-desktop-portal"))
            {
                Some(Device::Screen)
            } else {
                None
            }
        }
        "Audio/Source" | "Audio/Source/Virtual" | "Audio/Duplex" => Some(Device::Microphone),
        _ => None,
    }
}

/// L'application d'un flux d'entrée en cours de lecture ; rien pour un flux
/// en pause ou un flux de PipeWire lui-même (filtre, boucle).
fn reader(node: &Value) -> Option<User> {
    let class = prop(node, "media.class")?;
    if !class.starts_with("Stream/Input/") {
        return None;
    }
    if node["info"]["state"].as_str() != Some("running") {
        return None;
    }
    let program = prop(node, "application.process.binary")
        .map(|b| b.rsplit('/').next().unwrap_or(b).to_string())
        .unwrap_or_default();
    if DAEMONS.contains(&program.as_str()) {
        return None;
    }
    let label = prop(node, "application.name").map(str::to_string);
    if program.is_empty() && label.is_none() {
        return None;
    }
    let pid = match &props(node)["application.process.id"] {
        Value::Number(n) => n.as_u64().map(|n| n as u32),
        Value::String(s) => s.parse().ok(),
        _ => None,
    };
    Some(User {
        pid,
        program,
        label,
        icon: prop(node, "application.icon-name").map(str::to_string),
    })
}

/// Le relevé de PipeWire, d'après la sortie de `pw-dump` : chaque lien d'une
/// source qui compte vers un flux d'entrée en cours de lecture.
pub fn from_pw_dump(dump: &Value) -> InUse {
    let mut out = InUse::default();
    let Some(objs) = dump.as_array() else {
        return out;
    };
    let nodes: HashMap<u64, &Value> = objs
        .iter()
        .filter(|o| o["type"].as_str() == Some("PipeWire:Interface:Node"))
        .filter_map(|o| Some((o["id"].as_u64()?, o)))
        .collect();
    for link in objs
        .iter()
        .filter(|o| o["type"].as_str() == Some("PipeWire:Interface:Link"))
    {
        let info = &link["info"];
        let (Some(src), Some(dst)) = (
            info["output-node-id"].as_u64().and_then(|i| nodes.get(&i)),
            info["input-node-id"].as_u64().and_then(|i| nodes.get(&i)),
        ) else {
            continue;
        };
        let (Some(dev), Some(user)) = (device_of(src), reader(dst)) else {
            continue;
        };
        let list = match dev {
            Device::Camera => &mut out.camera,
            Device::Microphone => &mut out.microphone,
            Device::Screen => &mut out.screen,
        };
        InUse::push(list, user);
    }
    out
}

/// L'appareil d'un fichier ouvert (`/proc/<pid>/fd/*`), s'il en est un.
fn device_of_fd(target: &str) -> Option<Device> {
    if let Some(n) = target.strip_prefix("/dev/video") {
        return (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(Device::Camera);
    }
    // ALSA : `pcmC<carte>D<périphérique>c` est une capture, `p` une lecture.
    let pcm = target.strip_prefix("/dev/snd/pcmC")?;
    let (card, rest) = pcm.split_once('D')?;
    let dev = rest.strip_suffix('c')?;
    (!card.is_empty()
        && card.bytes().all(|b| b.is_ascii_digit())
        && !dev.is_empty()
        && dev.bytes().all(|b| b.is_ascii_digit()))
    .then_some(Device::Microphone)
}

/// Le programme d'un processus (`exe`, sans chemin ; `comm` à défaut) et son
/// parent.
fn exe_and_parent(dir: &Path) -> (String, Option<u32>) {
    let exe = std::fs::read_link(dir.join("exe"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| {
            std::fs::read_to_string(dir.join("comm"))
                .map(|c| c.trim().to_string())
                .unwrap_or_default()
        });
    let parent = std::fs::read_to_string(dir.join("stat"))
        .ok()
        .and_then(|s| s.rsplit_once(')').map(|(_, r)| r.to_string()))
        .and_then(|r| r.split_whitespace().nth(1)?.parse().ok());
    (exe, parent)
}

/// Les programmes de la session qui ouvrent la caméra ou une capture ALSA
/// eux-mêmes (`root` : `/proc`, ou un faux `/proc` de test). Un processus
/// auxiliaire (le service vidéo de Chromium) est rendu au plus ancien de ses
/// parents qui est le même programme : c'est lui qui porte la fenêtre.
pub fn from_proc_in(root: &Path, uid: u32) -> InUse {
    let mut out = InUse::default();
    for p in crate::procfs::of_user_in(root, uid) {
        let Ok(fds) = std::fs::read_dir(p.dir.join("fd")) else {
            continue;
        };
        let mut found: Vec<Device> = Vec::new();
        for fd in fds.flatten() {
            if let Ok(t) = std::fs::read_link(fd.path())
                && let Some(d) = t.to_str().and_then(device_of_fd)
                && !found.contains(&d)
            {
                found.push(d);
            }
        }
        if found.is_empty() {
            continue;
        }
        let (program, mut parent) = exe_and_parent(&p.dir);
        if program.is_empty() || DAEMONS.contains(&program.as_str()) {
            continue;
        }
        let mut pid = p.pid;
        for _ in 0..16 {
            let Some(pp) = parent.filter(|pp| *pp > 1) else {
                break;
            };
            let (exe, next) = exe_and_parent(&root.join(pp.to_string()));
            if exe != program {
                break;
            }
            pid = pp;
            parent = next;
        }
        for d in found {
            let u = User {
                pid: Some(pid),
                program: program.clone(),
                ..User::default()
            };
            match d {
                Device::Camera => InUse::push(&mut out.camera, u),
                Device::Microphone => InUse::push(&mut out.microphone, u),
                Device::Screen => {}
            }
        }
    }
    out
}

/// Relevé de PipeWire : `pw-dump`, rien si PipeWire ne répond pas.
fn pipewire() -> InUse {
    let Ok(out) = std::process::Command::new("pw-dump")
        .arg("--no-colors")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return InUse::default();
    };
    serde_json::from_slice::<Value>(&out.stdout)
        .map(|v| from_pw_dump(&v))
        .unwrap_or_default()
}

/// Qui se sert de la caméra, du micro ou de l'écran, maintenant. Bloquant
/// (`pw-dump`, parcours de `/proc`) : hors du fil de l'interface.
pub fn read() -> InUse {
    let mut u = pipewire();
    u.merge(from_proc_in(Path::new("/proc"), crate::procfs::my_uid()));
    u
}

/// Le nom à montrer : l'application du catalogue (même programme, même
/// identifiant ou même icône), sinon le nom donné à PipeWire, sinon le
/// programme.
pub fn display_name(u: &User, apps: &[crate::launch::AppInfo]) -> String {
    let lc = u.program.to_lowercase();
    let found = (!lc.is_empty())
        .then(|| {
            apps.iter().find(|a| {
                a.program
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&lc))
                    || a.id.trim_end_matches(".desktop").eq_ignore_ascii_case(&lc)
                    || a.wm_class
                        .as_deref()
                        .is_some_and(|w| w.eq_ignore_ascii_case(&lc))
            })
        })
        .flatten()
        .or_else(|| {
            let icon = u.icon.as_deref()?;
            apps.iter().find(|a| {
                a.icon.as_deref() == Some(icon) || a.id.trim_end_matches(".desktop") == icon
            })
        });
    if let Some(a) = found.filter(|a| !a.name.trim().is_empty()) {
        return a.name.clone();
    }
    u.label.clone().unwrap_or_else(|| u.program.clone())
}

/// L'icône à montrer : celle du catalogue, sinon celle donnée à PipeWire.
pub fn display_icon(u: &User, apps: &[crate::launch::AppInfo]) -> Option<String> {
    let lc = u.program.to_lowercase();
    apps.iter()
        .find(|a| {
            !lc.is_empty()
                && (a
                    .program
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&lc))
                    || a.id.trim_end_matches(".desktop").eq_ignore_ascii_case(&lc))
        })
        .and_then(|a| a.icon.clone())
        .or_else(|| u.icon.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Relevé dans la vraie session : `cargo test --lib media_use -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn releve_en_session() {
        let u = read();
        println!(
            "caméra : {:?}\nmicro : {:?}\nécran : {:?}",
            u.camera, u.microphone, u.screen
        );
    }

    fn node(id: u64, class: &str, state: &str, extra: Value) -> Value {
        let mut p = json!({ "media.class": class });
        if let (Some(m), Some(e)) = (p.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                m.insert(k.clone(), v.clone());
            }
        }
        json!({ "id": id, "type": "PipeWire:Interface:Node",
                "info": { "state": state, "props": p } })
    }

    fn link(from: u64, to: u64) -> Value {
        json!({ "id": 1000 + from * 10 + to, "type": "PipeWire:Interface:Link",
                "info": { "output-node-id": from, "input-node-id": to, "state": "active" } })
    }

    #[test]
    fn releve_de_pipewire() {
        let brave = json!({ "application.name": "Brave", "application.process.binary": "brave",
                            "application.process.id": 941827, "application.icon-name": "brave-browser" });
        let dump = json!([
            // Caméra (V4L2), micro, partage d'écran par xdph, sortie audio.
            node(
                1,
                "Video/Source",
                "running",
                json!({ "device.api": "v4l2", "object.path": "v4l2:/dev/video0" })
            ),
            node(
                2,
                "Audio/Source",
                "running",
                json!({ "node.name": "alsa_input.usb" })
            ),
            node(
                3,
                "Video/Source",
                "running",
                json!({ "node.name": "xdph-streaming-123" })
            ),
            node(4, "Audio/Sink", "running", json!({})),
            node(10, "Stream/Input/Video", "running", brave.clone()),
            node(11, "Stream/Input/Audio", "running", brave.clone()),
            node(
                12,
                "Stream/Input/Video",
                "running",
                json!({ "application.name": "OBS", "application.process.binary": "obs" })
            ),
            // En pause : ne compte pas.
            node(
                13,
                "Stream/Input/Audio",
                "idle",
                json!({ "application.process.binary": "discord" })
            ),
            // Moniteur d'une sortie (vumètre) : pas le micro.
            node(
                14,
                "Stream/Input/Audio",
                "running",
                json!({ "application.process.binary": "pavucontrol" })
            ),
            // Filtre de PipeWire sur le micro : pas une application.
            node(
                15,
                "Stream/Input/Audio",
                "running",
                json!({ "application.process.binary": "pipewire" })
            ),
            link(1, 10),
            link(2, 11),
            link(3, 12),
            link(2, 13),
            link(4, 14),
            link(2, 15),
        ]);
        let u = from_pw_dump(&dump);
        assert_eq!(u.camera.len(), 1);
        assert_eq!(u.camera[0].program, "brave");
        assert_eq!(u.camera[0].pid, Some(941827));
        assert_eq!(u.camera[0].label.as_deref(), Some("Brave"));
        assert_eq!(
            u.microphone
                .iter()
                .map(|x| x.program.as_str())
                .collect::<Vec<_>>(),
            ["brave"]
        );
        assert_eq!(u.screen.len(), 1);
        assert_eq!(u.screen[0].program, "obs");
        assert!(u.any());
        assert_eq!(from_pw_dump(&json!([])), InUse::default());
        assert!(!InUse::default().any());
    }

    #[test]
    fn fichiers_d_appareils() {
        assert_eq!(device_of_fd("/dev/video0"), Some(Device::Camera));
        assert_eq!(device_of_fd("/dev/video12"), Some(Device::Camera));
        assert_eq!(device_of_fd("/dev/video"), None);
        assert_eq!(device_of_fd("/dev/snd/pcmC0D0c"), Some(Device::Microphone));
        assert_eq!(device_of_fd("/dev/snd/pcmC1D3p"), None, "lecture");
        assert_eq!(device_of_fd("/dev/snd/controlC0"), None);
        assert_eq!(device_of_fd("/dev/null"), None);
    }

    #[test]
    fn releve_de_proc() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("hyprdesk-media-use-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let uid = crate::procfs::my_uid();
        let mk = |pid: u32, ppid: u32, exe: &str, fds: &[&str]| {
            let d = root.join(pid.to_string());
            std::fs::create_dir_all(d.join("fd")).unwrap();
            std::fs::write(
                d.join("status"),
                format!("Name:\tx\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
            )
            .unwrap();
            std::fs::write(d.join("stat"), format!("{pid} (x y) S {ppid} 0 0")).unwrap();
            std::fs::write(d.join("comm"), exe).unwrap();
            symlink(format!("/opt/{exe}/{exe}"), d.join("exe")).unwrap();
            for (i, f) in fds.iter().enumerate() {
                symlink(f, d.join("fd").join(i.to_string())).unwrap();
            }
        };
        // Brave : la fenêtre (100), son service vidéo (101) tient la caméra.
        mk(1, 0, "systemd", &[]);
        mk(100, 1, "brave", &["/dev/null"]);
        mk(101, 100, "brave", &["/dev/video0", "/dev/video0"]);
        // PipeWire tient le micro pour les autres : ne compte pas.
        mk(200, 1, "pipewire", &["/dev/snd/pcmC0D0c"]);
        // arecord ouvre ALSA lui-même.
        mk(
            300,
            1,
            "arecord",
            &["/dev/snd/pcmC0D0c", "/dev/snd/pcmC0D0p"],
        );
        let u = from_proc_in(&root, uid);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(
            u.camera,
            vec![User {
                pid: Some(100),
                program: "brave".into(),
                ..User::default()
            }]
        );
        assert_eq!(u.microphone.len(), 1);
        assert_eq!(u.microphone[0].program, "arecord");
        assert!(u.screen.is_empty());
    }

    #[test]
    fn fusion_et_noms() {
        let mut a = InUse {
            camera: vec![User {
                pid: Some(100),
                program: "brave".into(),
                ..User::default()
            }],
            ..InUse::default()
        };
        a.merge(InUse {
            camera: vec![User {
                pid: Some(100),
                program: "brave".into(),
                label: Some("Brave".into()),
                icon: Some("brave-browser".into()),
            }],
            ..InUse::default()
        });
        assert_eq!(a.camera.len(), 1, "un seul Brave");
        assert_eq!(a.camera[0].label.as_deref(), Some("Brave"));
        let apps = vec![crate::launch::AppInfo {
            id: "brave-browser".into(),
            name: "Brave Web Browser".into(),
            icon: Some("brave-browser".into()),
            program: Some("brave".into()),
            ..Default::default()
        }];
        assert_eq!(display_name(&a.camera[0], &apps), "Brave Web Browser");
        assert_eq!(
            display_icon(&a.camera[0], &apps).as_deref(),
            Some("brave-browser")
        );
        assert_eq!(display_name(&a.camera[0], &[]), "Brave");
        let bare = User {
            program: "arecord".into(),
            ..User::default()
        };
        assert_eq!(display_name(&bare, &[]), "arecord");
    }
}
