//! HyprScene : économiseur d'écran non sécurisé, indépendant de hyprdesk-lock.
#[path = "screensaver/render.rs"]
mod render;

use chrono::Timelike;
use iced::widget::canvas;
use iced::{Element, Event, Length, Subscription, Task, mouse};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hyprdesk::hyprscene::{self as package, Scene};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Msg {
    Tick,
    Event(Event),
    Closed,
}

struct Instance {
    _lock: File,
    socket: UnixListener,
    path: PathBuf,
}

fn socket_path() -> anyhow::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("XDG_RUNTIME_DIR is required"))?;
    anyhow::ensure!(
        dir.is_absolute() && dir.is_dir(),
        "invalid runtime directory"
    );
    let session = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland".into());
    anyhow::ensure!(
        !session.is_empty()
            && session.len() <= 32
            && session
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "unsupported WAYLAND_DISPLAY"
    );
    Ok(dir.join(format!("hyprscene-{session}.sock")))
}

impl Instance {
    fn acquire() -> anyhow::Result<Self> {
        let path = socket_path()?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path.with_extension("lock"))?;
        // SAFETY: fd valide ; flock ne conserve aucun pointeur.
        let result = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        anyhow::ensure!(result == 0, "screensaver already running");
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            anyhow::ensure!(meta.file_type().is_socket(), "unexpected socket path");
            std::fs::remove_file(&path)?;
        }
        let socket = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            _lock: lock,
            socket,
            path,
        })
    }

    fn quit(&self) -> ! {
        let _ = std::fs::remove_file(&self.path);
        std::process::exit(0);
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct State {
    scene: Scene,
    started: Instant,
    t: f32,
    day: f32,
    reduced: bool,
    last_pointer: Option<iced::Point>,
    instance: Arc<Instance>,
}

fn subscription(s: &State) -> Subscription<Msg> {
    Subscription::batch([
        iced::time::every(Duration::from_millis(1000 / u64::from(s.scene.fps))).map(|_| Msg::Tick),
        iced::event::listen().map(Msg::Event),
        iced::window::close_events().map(|_| Msg::Closed),
    ])
}

fn update(s: &mut State, msg: Msg) -> Task<Msg> {
    match msg {
        Msg::Tick => {
            if s.instance.socket.accept().is_ok() {
                s.instance.quit();
            }
            s.t = s.started.elapsed().as_secs_f32();
            let now = chrono::Local::now();
            s.day = render::daylight(now.hour() as f32 + now.minute() as f32 / 60.0);
        }
        Msg::Event(Event::Keyboard(iced::keyboard::Event::KeyPressed { .. }))
        | Msg::Event(Event::Mouse(mouse::Event::ButtonPressed(_)))
        | Msg::Event(Event::Mouse(mouse::Event::WheelScrolled { .. }))
        | Msg::Event(Event::Touch(iced::touch::Event::FingerPressed { .. }))
        | Msg::Closed => s.instance.quit(),
        Msg::Event(Event::Mouse(mouse::Event::CursorMoved { position })) => {
            if s.started.elapsed() >= Duration::from_millis(450) {
                if let Some(prev) = s.last_pointer {
                    let dx = position.x - prev.x;
                    let dy = position.y - prev.y;
                    if dx * dx + dy * dy > 16.0 {
                        s.instance.quit();
                    }
                } else {
                    s.last_pointer = Some(position);
                }
            } else {
                s.last_pointer = Some(position);
            }
        }
        _ => {}
    }
    Task::none()
}

fn view(s: &State, _: iced::window::Id) -> Element<'_, Msg> {
    canvas::Canvas::new(render::Art {
        scene: &s.scene,
        t: s.t,
        daylight: s.day,
        reduced: s.reduced,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn run(scene: Scene, reduced: bool) -> anyhow::Result<()> {
    let instance = Arc::new(Instance::acquire()?);
    iced_layershell::disable_clipboard();
    daemon(
        move || State {
            scene: scene.clone(),
            started: Instant::now(),
            t: 0.0,
            day: 0.0,
            reduced,
            last_pointer: None,
            instance: Arc::clone(&instance),
        },
        "hyprdesk-screensaver",
        update,
        view,
    )
    .subscription(subscription)
    .settings(Settings {
        antialiasing: true,
        layer_settings: LayerShellSettings {
            size: Some((0, 0)),
            anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
            layer: Layer::Overlay,
            exclusive_zone: -1,
            start_mode: StartMode::AllScreens,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
    .map_err(|e| anyhow::anyhow!("{e:?}"))
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd] if cmd == "--help" || cmd == "-h" => {
            println!(
                "hyprdesk-screensaver [run [hyprdream|hyprflow|ID|FILE.hyprscene] [--reduced-motion]]\n  \
                 pack MANIFEST.json FILE.hyprscene\n  validate FILE.hyprscene\n  \
                 install FILE.hyprscene   (into {})\n  list\n  stop",
                package::user_dir()
                    .map(|d| d.display().to_string())
                    .unwrap_or_else(|| "?".into())
            );
            Ok(())
        }
        [cmd] if cmd == "--version" || cmd == "-V" => {
            println!("hyprdesk-screensaver {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [cmd] if cmd == "stop" => match UnixStream::connect(socket_path()?) {
            Ok(_) => Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                Ok(())
            }
            Err(e) => Err(e.into()),
        },
        [cmd, src, dst] if cmd == "pack" => package::pack(Path::new(src), Path::new(dst)),
        [cmd, src] if cmd == "install" => {
            let dir =
                package::user_dir().ok_or_else(|| anyhow::anyhow!("no data directory (HOME)"))?;
            let (scene, dst) = package::install(Path::new(src), &dir)?;
            println!("{} ({}) installed: {}", scene.name, scene.id, dst.display());
            Ok(())
        }
        [cmd] if cmd == "list" => {
            for id in package::BUILTIN {
                if let Some(s) = Scene::builtin(id) {
                    println!("{}\t{}\tbuilt-in", s.id, s.name);
                }
            }
            if let Some(dir) = package::user_dir() {
                for found in package::list(&dir) {
                    match found.scene {
                        Ok(s) => println!("{}\t{}\t{}", s.id, s.name, found.path.display()),
                        Err(e) => println!("-\tinvalid: {e}\t{}", found.path.display()),
                    }
                }
            }
            Ok(())
        }
        [cmd, src] if cmd == "validate" => {
            let scene = Scene::load(src)?;
            println!("{} ({}), schema {}", scene.name, scene.id, scene.version);
            Ok(())
        }
        [] => run(Scene::load("hyprdream")?, false),
        [cmd] if cmd == "run" => run(Scene::load("hyprdream")?, false),
        [cmd, name] if cmd == "run" => run(Scene::load(name)?, false),
        [cmd, name, flag] if cmd == "run" && flag == "--reduced-motion" => {
            let mut scene = Scene::load(name)?;
            scene.fps = 1;
            run(scene, true)
        }
        _ => anyhow::bail!("invalid arguments; use --help"),
    }
}
