//! Essais contre un faux Secret Service, sur un bus privé : ni le bus ni le
//! trousseau de la session ne sont touchés. Sans `dbus-daemon`, ils se sautent.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use tempfile::TempDir;
use zbus::{
    Connection, ObjectServer, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use crate::{
    Entry, Error, Keyring, Secret,
    service::named_error,
    session::{ALGORITHM, Key, KeyPair},
};

const ROOT: &str = "/org/freedesktop/secrets";
const COLLECTION: &str = "/org/freedesktop/secrets/collection/essai";
const PROMPT: &str = "/org/freedesktop/secrets/prompt/p";
const URI: &[(&str, &str)] = &[("service", "hyprfiles-network"), ("uri", "smb://nas/a")];
const URI_B: &[(&str, &str)] = &[("service", "hyprfiles-network"), ("uri", "smb://nas/b")];
const SERVICE: &[(&str, &str)] = &[("service", "hyprfiles-network")];

type WireSecret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

/// Bus privé, sans dossier de services : rien ne s'y lance tout seul, surtout
/// pas gnome-keyring.
struct Bus {
    daemon: Child,
    address: String,
    dir: TempDir,
}

impl Bus {
    fn start() -> Option<Self> {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("bus.conf");
        std::fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#,
                dir.path().join("bus").display()
            ),
        )
        .unwrap();
        let spawned = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn();
        let mut daemon = match spawned {
            Ok(daemon) => daemon,
            Err(e) => {
                eprintln!("essai sauté : dbus-daemon · {e}");
                return None;
            }
        };
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        Some(Self {
            daemon,
            address: address.trim().to_owned(),
            dir,
        })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// Ce que la personne répond à une demande.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Accept,
    Refuse,
    Silence,
}

struct FakeItem {
    label: String,
    attributes: HashMap<String, String>,
    secret: Vec<u8>,
}

struct State {
    items: HashMap<String, FakeItem>,
    next: u32,
    key: Option<Key>,
    locked: bool,
    default: bool,
    encrypted: bool,
    answer: Answer,
    prompts: u32,
    secrets_read: u32,
}

#[derive(Clone)]
struct Shared(Arc<Mutex<State>>);

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }
}

fn path(text: &str) -> OwnedObjectPath {
    ObjectPath::try_from(text).unwrap().into()
}

fn failed(text: impl ToString) -> fdo::Error {
    fdo::Error::Failed(text.to_string())
}

struct FakeService(Shared);

#[interface(name = "org.freedesktop.Secret.Service")]
impl FakeService {
    fn open_session(
        &self,
        algorithm: String,
        input: OwnedValue,
    ) -> fdo::Result<(OwnedValue, OwnedObjectPath)> {
        let mut state = self.0.state();
        if !state.encrypted || algorithm != ALGORITHM {
            return Err(fdo::Error::NotSupported(algorithm));
        }
        let pair = KeyPair::generate().map_err(failed)?;
        let peer = Vec::<u8>::try_from(input).map_err(failed)?;
        state.key = Some(pair.agree(&peer).map_err(failed)?);
        let public = OwnedValue::try_from(Value::from(pair.public)).map_err(failed)?;
        Ok((public, path("/org/freedesktop/secrets/session/s")))
    }

    fn search_items(
        &self,
        attributes: HashMap<String, String>,
    ) -> (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) {
        let state = self.0.state();
        let found = state
            .items
            .iter()
            .filter(|(_, item)| {
                attributes
                    .iter()
                    .all(|(k, v)| item.attributes.get(k) == Some(v))
            })
            .map(|(p, _)| path(p))
            .collect();
        if state.locked {
            (Vec::new(), found)
        } else {
            (found, Vec::new())
        }
    }

    fn unlock(&self, objects: Vec<OwnedObjectPath>) -> (Vec<OwnedObjectPath>, OwnedObjectPath) {
        if self.0.state().locked {
            (Vec::new(), path(PROMPT))
        } else {
            (objects, path("/"))
        }
    }

    fn read_alias(&self, name: String) -> OwnedObjectPath {
        let known = name == "default" && self.0.state().default;
        path(if known { COLLECTION } else { "/" })
    }

    fn create_collection(
        &self,
        _properties: HashMap<String, OwnedValue>,
        _alias: String,
    ) -> (OwnedObjectPath, OwnedObjectPath) {
        (path("/"), path(PROMPT))
    }
}

struct FakePrompt(Shared);

#[interface(name = "org.freedesktop.Secret.Prompt")]
impl FakePrompt {
    async fn prompt(
        &self,
        _window: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let answer = {
            let mut state = self.0.state();
            state.prompts += 1;
            if state.answer == Answer::Accept {
                state.locked = false;
                state.default = true;
            }
            state.answer
        };
        if answer != Answer::Silence {
            Self::completed(&emitter, answer == Answer::Refuse, Value::from("")).await?;
        }
        Ok(())
    }

    fn dismiss(&self) {}

    #[zbus(signal)]
    async fn completed(
        emitter: &SignalEmitter<'_>,
        dismissed: bool,
        result: Value<'_>,
    ) -> zbus::Result<()>;
}

struct FakeCollection(Shared);

#[interface(name = "org.freedesktop.Secret.Collection")]
impl FakeCollection {
    #[zbus(property)]
    fn locked(&self) -> bool {
        self.0.state().locked
    }

    async fn create_item(
        &self,
        mut properties: HashMap<String, OwnedValue>,
        secret: WireSecret,
        replace: bool,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
        let mut take = |name: &str| {
            properties
                .remove(&format!("org.freedesktop.Secret.Item.{name}"))
                .ok_or_else(|| failed(name))
        };
        let label = String::try_from(take("Label")?).map_err(failed)?;
        let attributes =
            HashMap::<String, String>::try_from(take("Attributes")?).map_err(failed)?;
        let place = {
            let mut state = self.0.state();
            let key = state.key.as_ref().ok_or_else(|| failed("session"))?;
            let secret = key.decrypt(&secret.1, &secret.2).map_err(failed)?.to_vec();
            let same = state
                .items
                .iter()
                .find(|(_, item)| replace && item.attributes == attributes)
                .map(|(place, _)| place.clone());
            let place = same.unwrap_or_else(|| {
                state.next += 1;
                format!("{COLLECTION}/{}", state.next)
            });
            let item = FakeItem {
                label,
                attributes,
                secret,
            };
            state.items.insert(place.clone(), item);
            place
        };
        server
            .at(
                place.as_str(),
                FakeItemObject(self.0.clone(), place.clone()),
            )
            .await?;
        Ok((path(&place), path("/")))
    }
}

struct FakeItemObject(Shared, String);

#[interface(name = "org.freedesktop.Secret.Item")]
impl FakeItemObject {
    #[zbus(property)]
    fn label(&self) -> String {
        self.0.state().items[&self.1].label.clone()
    }

    #[zbus(property)]
    fn attributes(&self) -> HashMap<String, String> {
        self.0.state().items[&self.1].attributes.clone()
    }

    fn get_secret(&self, session: OwnedObjectPath) -> fdo::Result<(WireSecret,)> {
        let mut state = self.0.state();
        state.secrets_read += 1;
        let key = state.key.as_ref().ok_or_else(|| failed("session"))?;
        let (iv, sealed) = key.encrypt(&state.items[&self.1].secret).map_err(failed)?;
        Ok(((session, iv, sealed, "text/plain".into()),))
    }

    fn delete(&self) -> OwnedObjectPath {
        self.0.state().items.remove(&self.1);
        path("/")
    }
}

/// Faux service sur son bus, et le client à essayer.
struct Bench {
    shared: Shared,
    keyring: Keyring,
    _service: Connection,
    _bus: Bus,
}

impl Bench {
    async fn start() -> Option<Self> {
        let bus = Bus::start()?;
        let shared = Shared(Arc::new(Mutex::new(State {
            items: HashMap::new(),
            next: 0,
            key: None,
            locked: false,
            default: true,
            encrypted: true,
            answer: Answer::Accept,
            prompts: 0,
            secrets_read: 0,
        })));
        let service = zbus::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .serve_at(ROOT, FakeService(shared.clone()))
            .unwrap()
            .serve_at(COLLECTION, FakeCollection(shared.clone()))
            .unwrap()
            .serve_at(PROMPT, FakePrompt(shared.clone()))
            .unwrap()
            .name("org.freedesktop.secrets")
            .unwrap()
            .build()
            .await
            .unwrap();
        let keyring = Keyring::open_at(&bus.address).await.unwrap();
        Some(Self {
            shared,
            keyring,
            _service: service,
            _bus: bus,
        })
    }

    async fn read(&self, attributes: &[(&str, &str)]) -> Option<String> {
        let secret = self.keyring.lookup(attributes).await.unwrap();
        secret.map(|s| s.expose().to_owned())
    }
}

fn secret(text: &str) -> Secret {
    Secret::new(text.to_owned())
}

#[tokio::test]
async fn ranger_retrouver_lister_oublier() {
    let Some(bench) = Bench::start().await else {
        return;
    };
    let keyring = &bench.keyring;
    assert_eq!(bench.read(URI).await, None);
    keyring.store("A", URI, &secret("prémier")).await.unwrap();
    keyring.store("B", URI_B, &secret("autre")).await.unwrap();
    assert_eq!(bench.read(URI).await.as_deref(), Some("prémier"));
    // Mêmes attributs : remplacé, pas ajouté.
    keyring.store("A2", URI, &secret("second")).await.unwrap();
    assert_eq!(bench.read(URI).await.as_deref(), Some("second"));

    let read = bench.shared.state().secrets_read;
    let mut entries = keyring.list(SERVICE).await.unwrap();
    entries.sort_by(|a, b| a.label.cmp(&b.label));
    let entry = |label: &str, attributes: &[(&str, &str)]| Entry {
        label: label.into(),
        attributes: attributes
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect(),
        locked: false,
    };
    assert_eq!(entries, [entry("A2", URI), entry("B", URI_B)]);
    assert_eq!(bench.shared.state().secrets_read, read);

    keyring.forget(URI).await.unwrap();
    keyring.forget(URI).await.unwrap();
    assert_eq!(bench.read(URI).await, None);
    assert_eq!(bench.read(URI_B).await.as_deref(), Some("autre"));
    assert_eq!(bench.shared.state().prompts, 0);
}

#[tokio::test]
async fn verrouille_puis_deverrouille() {
    let Some(bench) = Bench::start().await else {
        return;
    };
    let keyring = &bench.keyring;
    keyring.store("A", URI, &secret("x")).await.unwrap();
    bench.shared.state().locked = true;
    assert_eq!(keyring.lookup(URI).await.unwrap_err(), Error::Locked);
    assert_eq!(
        keyring.store("A", URI, &secret("y")).await,
        Err(Error::Locked)
    );
    assert_eq!(keyring.forget(URI).await, Err(Error::Locked));
    assert!(keyring.list(SERVICE).await.unwrap()[0].locked);
    // Aucune demande sans `unlock`.
    assert_eq!(bench.shared.state().prompts, 0);

    keyring.unlock(URI).await.unwrap();
    assert_eq!(bench.read(URI).await.as_deref(), Some("x"));
    bench.shared.state().locked = true;
    keyring.unlock_default().await.unwrap();
    keyring.store("A", URI, &secret("y")).await.unwrap();
    assert_eq!(bench.read(URI).await.as_deref(), Some("y"));
    // Déjà ouvert : rien n'est demandé.
    keyring.unlock(URI).await.unwrap();
    keyring.unlock_default().await.unwrap();
    assert_eq!(bench.shared.state().prompts, 2);
}

#[tokio::test]
async fn demande_refusee_ou_sans_reponse() {
    let Some(bench) = Bench::start().await else {
        return;
    };
    bench.keyring.store("A", URI, &secret("x")).await.unwrap();
    {
        let mut state = bench.shared.state();
        state.locked = true;
        state.answer = Answer::Refuse;
    }
    assert_eq!(bench.keyring.unlock(URI).await, Err(Error::Dismissed));
    assert_eq!(bench.keyring.unlock_default().await, Err(Error::Dismissed));
    assert_eq!(bench.keyring.lookup(URI).await.unwrap_err(), Error::Locked);

    bench.shared.state().answer = Answer::Silence;
    let hurried = bench
        .keyring
        .clone()
        .with_prompt_timeout(Duration::from_millis(200));
    assert_eq!(hurried.unlock(URI).await, Err(Error::Dismissed));
}

/// Première utilisation : le trousseau demande de créer la collection.
#[tokio::test]
async fn sans_collection_par_defaut() {
    let Some(bench) = Bench::start().await else {
        return;
    };
    {
        let mut state = bench.shared.state();
        state.default = false;
        state.answer = Answer::Refuse;
    }
    bench.keyring.unlock_default().await.unwrap();
    let store = || async { bench.keyring.store("A", URI, &secret("x")).await };
    assert_eq!(store().await, Err(Error::Dismissed));
    bench.shared.state().answer = Answer::Accept;
    store().await.unwrap();
    assert_eq!(bench.read(URI).await.as_deref(), Some("x"));
}

/// Ni session chiffrée, ni attributs : un refus, rien n'est écrit ni effacé.
#[tokio::test]
async fn jamais_en_clair_ni_tout_le_trousseau() {
    let Some(bench) = Bench::start().await else {
        return;
    };
    let keyring = &bench.keyring;
    keyring.store("A", URI, &secret("x")).await.unwrap();
    assert!(matches!(keyring.forget(&[]).await, Err(Error::Other(_))));
    assert!(matches!(keyring.lookup(&[]).await, Err(Error::Other(_))));
    bench.shared.state().encrypted = false;
    let refused = keyring.store("B", URI_B, &secret("y")).await;
    assert!(matches!(refused, Err(Error::Other(_))));
    assert!(matches!(keyring.lookup(URI).await, Err(Error::Other(_))));
    assert_eq!(bench.shared.state().items.len(), 1);
}

#[tokio::test]
async fn service_ou_bus_absent() {
    let Some(bus) = Bus::start() else {
        return;
    };
    let keyring = Keyring::open_at(&bus.address).await.unwrap();
    let unavailable = Err(Error::Unavailable);
    assert_eq!(keyring.lookup(URI).await.unwrap_err(), Error::Unavailable);
    assert_eq!(keyring.store("A", URI, &secret("x")).await, unavailable);
    assert_eq!(keyring.forget(URI).await, unavailable);
    assert_eq!(keyring.unlock(URI).await, unavailable);
    assert_eq!(keyring.list(URI).await, Err(Error::Unavailable));
    let nowhere = format!("unix:path={}/absent", bus.dir.path().display());
    assert_eq!(
        Keyring::open_at(&nowhere).await.unwrap_err(),
        Error::Unavailable
    );
}

#[test]
fn sens_des_erreurs() {
    for (name, meaning) in [
        ("org.freedesktop.Secret.Error.IsLocked", Error::Locked),
        (
            "org.freedesktop.DBus.Error.ServiceUnknown",
            Error::Unavailable,
        ),
        (
            "org.freedesktop.DBus.Error.Spawn.ChildExited",
            Error::Unavailable,
        ),
        ("org.freedesktop.systemd1.UnitMasked", Error::Unavailable),
        (
            "org.freedesktop.DBus.Error.Failed",
            Error::Other("org.freedesktop.DBus.Error.Failed : non".into()),
        ),
    ] {
        assert_eq!(named_error(name, "non"), meaning);
    }
}

#[test]
fn debug_ne_montre_pas_le_secret() {
    assert!(!format!("{:?}", Some(secret("tres-secret"))).contains("tres-secret"));
}

/// Les vrais gnome-keyring et `secret-tool`, dans un dossier et sur un bus
/// jetables : les mots de passe rangés par l'un se retrouvent par l'autre.
/// `cargo test -p hyprdesk-keyring -- --ignored`
#[tokio::test]
#[ignore = "lance gnome-keyring et secret-tool sur un bus privé"]
async fn gnome_keyring_et_secret_tool() {
    let Some(bus) = Bus::start() else {
        return;
    };
    let home = bus.dir.path();
    std::fs::set_permissions(home, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Environnement vide : rien ne mène au trousseau de la session.
    let isolated = |program: &str| {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C.UTF-8")
            .env("HOME", home)
            .env("XDG_RUNTIME_DIR", home)
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address);
        command
    };
    let spawned = isolated("gnome-keyring-daemon")
        .args(["--foreground", "--components=secrets", "--unlock"])
        .arg(format!("--control-directory={}", home.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn();
    let Ok(mut daemon) = spawned else {
        eprintln!("essai sauté : gnome-keyring-daemon absent");
        return;
    };
    daemon.stdin.take().unwrap().write_all(b"essai").unwrap();
    let outcome = tokio::spawn(secret_tool_round_trip(
        bus.address.clone(),
        [(); 4].map(|()| isolated("secret-tool")),
    ))
    .await;
    let _ = daemon.kill();
    let _ = daemon.wait();
    assert!(Path::new(home).join(".local/share/keyrings").is_dir());
    outcome.unwrap();
}

async fn secret_tool_round_trip(
    address: String,
    [mut store, mut lookup, mut search, mut lock]: [Command; 4],
) {
    let keyring = Keyring::open_at(&address).await.unwrap();
    for _ in 0..50 {
        if keyring.list(SERVICE).await != Err(Error::Unavailable) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // Rangé comme HyprFiles le faisait.
    let mut tool = store
        .args(["store", "--label=HyprFiles · smb://nas/a"])
        .args(URI.iter().flat_map(|(k, v)| [k, v]))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    tool.stdin.take().unwrap().write_all(b"ancien").unwrap();
    assert!(tool.wait().unwrap().success());
    let found = keyring.lookup(URI).await.unwrap().unwrap();
    assert_eq!(found.expose(), "ancien");

    // Remplacé, pas doublé, et lisible par secret-tool.
    keyring.store("neuf", URI, &secret("neuf")).await.unwrap();
    let entries = keyring.list(SERVICE).await.unwrap();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].label, "neuf");
    let output = lookup
        .arg("lookup")
        .args(URI.iter().flat_map(|(k, v)| [k, v]))
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"neuf");

    keyring.forget(URI).await.unwrap();
    assert!(keyring.lookup(URI).await.unwrap().is_none());
    let output = search
        .args(["search", "--all", "service", "hyprfiles-network"])
        .output()
        .unwrap();
    assert!(output.stdout.is_empty());

    keyring.store("A", URI, &secret("x")).await.unwrap();
    assert!(lock.arg("lock").status().unwrap().success());
    assert_eq!(keyring.lookup(URI).await.unwrap_err(), Error::Locked);
    assert_eq!(keyring.forget(URI).await, Err(Error::Locked));
    let again = keyring.store("A", URI, &secret("y")).await;
    assert_eq!(again, Err(Error::Locked));
    assert!(keyring.list(SERVICE).await.unwrap()[0].locked);
}
