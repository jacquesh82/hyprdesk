//! Client du Secret Service
//! (<https://specifications.freedesktop.org/secret-service/latest/>).

use std::{
    collections::{BTreeMap, HashMap},
    io,
    time::Duration,
};

use futures_util::StreamExt;
use tokio::time::timeout;
use zbus::{
    Connection, Message,
    proxy::CacheProperties,
    zvariant::{DynamicType, ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use crate::{
    Attributes, Entry, Error, Secret,
    session::{ALGORITHM, Key, KeyPair},
};

const SERVICE: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const SERVICE_INTERFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
const SESSION: &str = "org.freedesktop.Secret.Session";
const PROMPT: &str = "org.freedesktop.Secret.Prompt";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// Réponse d'un appel, démarrage du service par le bus compris.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// Réponse de la personne : le temps de retrouver et de taper un mot de passe.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

/// Secret tel qu'il circule : session, vecteur, valeur chiffrée, type.
type WireSecret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);
type Paths = Vec<OwnedObjectPath>;

/// Connexion au trousseau de la session.
#[derive(Debug, Clone)]
pub struct Keyring {
    conn: Connection,
    prompt_timeout: Duration,
}

/// Session chiffrée, le temps d'un échange.
struct Session {
    path: OwnedObjectPath,
    key: Key,
}

impl Keyring {
    /// Par le bus de session. Le service n'est cherché (et lancé par le bus)
    /// qu'au premier appel.
    pub async fn open() -> Result<Self, Error> {
        Self::connect(zbus::connection::Builder::session()).await
    }

    /// Par un autre bus, à cette adresse D-Bus.
    pub async fn open_at(address: &str) -> Result<Self, Error> {
        Self::connect(zbus::connection::Builder::address(address)).await
    }

    async fn connect(builder: zbus::Result<zbus::connection::Builder<'_>>) -> Result<Self, Error> {
        let builder = builder.map_err(|_| Error::Unavailable)?;
        match timeout(CALL_TIMEOUT, builder.build()).await {
            Ok(Ok(conn)) => Ok(Self {
                conn,
                prompt_timeout: PROMPT_TIMEOUT,
            }),
            _ => Err(Error::Unavailable),
        }
    }

    /// Le secret de l'entrée qui porte ces attributs ; `None` : aucune.
    pub async fn lookup(&self, attributes: Attributes<'_>) -> Result<Option<Secret>, Error> {
        let (unlocked, locked) = self.search(attributes).await?;
        let Some(item) = unlocked.first() else {
            return if locked.is_empty() {
                Ok(None)
            } else {
                Err(Error::Locked)
            };
        };
        let session = self.open_session().await?;
        let secret = self.read(item, &session).await;
        self.close(session).await;
        secret.map(Some)
    }

    /// Range un secret dans la collection par défaut. Une entrée qui porte
    /// déjà ces attributs est remplacée. Sans collection par défaut, le
    /// trousseau demande d'en créer une.
    pub async fn store(
        &self,
        label: &str,
        attributes: Attributes<'_>,
        secret: &Secret,
    ) -> Result<(), Error> {
        let attributes = filled(attributes)?;
        let collection = match self.default_collection().await? {
            Some(collection) => collection,
            None => self.create_default().await?,
        };
        if self.locked(&collection).await? {
            return Err(Error::Locked);
        }
        let session = self.open_session().await?;
        let created = self
            .create_item(&collection, label, attributes, secret, &session)
            .await;
        self.close(session).await;
        created
    }

    /// Supprime les entrées qui portent ces attributs. Sans effet s'il n'y en
    /// a pas ; si l'une est verrouillée, aucune n'est supprimée.
    pub async fn forget(&self, attributes: Attributes<'_>) -> Result<(), Error> {
        let (unlocked, locked) = self.search(attributes).await?;
        if !locked.is_empty() {
            return Err(Error::Locked);
        }
        for item in unlocked {
            match self.call(&item, ITEM, "Delete", &()).await {
                Ok(reply) => self.prompt(body(&reply)?).await?,
                // Supprimée entre-temps.
                Err(e) if no_such_object(&e) => {}
                Err(e) => return Err(error(e)),
            }
        }
        Ok(())
    }

    /// Les entrées qui portent ces attributs, sans lire leurs secrets ni rien
    /// déverrouiller.
    pub async fn list(&self, attributes: Attributes<'_>) -> Result<Vec<Entry>, Error> {
        let (unlocked, locked) = self.search(attributes).await?;
        let mut entries = Vec::with_capacity(unlocked.len() + locked.len());
        for (items, locked) in [(unlocked, false), (locked, true)] {
            for item in items {
                let reply = match self.call(&item, PROPERTIES, "GetAll", &(ITEM,)).await {
                    Ok(reply) => reply,
                    Err(e) if no_such_object(&e) => continue,
                    Err(e) => return Err(error(e)),
                };
                let mut properties: HashMap<String, OwnedValue> = body(&reply)?;
                entries.push(Entry {
                    label: property(&mut properties, "Label").unwrap_or_default(),
                    attributes: property::<HashMap<String, String>>(&mut properties, "Attributes")
                        .map(BTreeMap::from_iter)
                        .unwrap_or_default(),
                    locked,
                });
            }
        }
        Ok(entries)
    }

    /// Déverrouille les entrées qui portent ces attributs, pour les lire ou les
    /// supprimer. Le trousseau montre sa demande, attendue deux minutes au plus.
    pub async fn unlock(&self, attributes: Attributes<'_>) -> Result<(), Error> {
        let (_, locked) = self.search(attributes).await?;
        if locked.is_empty() {
            return Ok(());
        }
        self.unlock_paths(&locked).await?;
        let (_, locked) = self.search(attributes).await?;
        if locked.is_empty() {
            Ok(())
        } else {
            Err(Error::Locked)
        }
    }

    /// Déverrouille la collection par défaut, celle où [`Self::store`] écrit.
    /// Même demande que [`Self::unlock`] ; sans effet si elle n'existe pas.
    pub async fn unlock_default(&self) -> Result<(), Error> {
        let Some(collection) = self.default_collection().await? else {
            return Ok(());
        };
        if !self.locked(&collection).await? {
            return Ok(());
        }
        self.unlock_paths(std::slice::from_ref(&collection)).await?;
        if self.locked(&collection).await? {
            Err(Error::Locked)
        } else {
            Ok(())
        }
    }

    /// (entrées ouvertes, entrées verrouillées).
    async fn search(&self, attributes: Attributes<'_>) -> Result<(Paths, Paths), Error> {
        let attributes = filled(attributes)?;
        self.root("SearchItems", &(attributes,)).await
    }

    async fn unlock_paths(&self, paths: &[OwnedObjectPath]) -> Result<(), Error> {
        let (_, prompt): (Paths, OwnedObjectPath) = self.root("Unlock", &(paths,)).await?;
        self.prompt(prompt).await
    }

    async fn default_collection(&self) -> Result<Option<OwnedObjectPath>, Error> {
        let path: OwnedObjectPath = self.root("ReadAlias", &("default",)).await?;
        Ok((path.as_str() != "/").then_some(path))
    }

    /// Première utilisation du trousseau : même collection que libsecret.
    async fn create_default(&self) -> Result<OwnedObjectPath, Error> {
        let properties = HashMap::from([(
            "org.freedesktop.Secret.Collection.Label",
            Value::from("Default keyring"),
        )]);
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = self
            .root("CreateCollection", &(properties, "default"))
            .await?;
        self.prompt(prompt).await?;
        self.default_collection()
            .await?
            .ok_or_else(|| Error::Other("aucune collection par défaut".into()))
    }

    async fn locked(&self, collection: &ObjectPath<'_>) -> Result<bool, Error> {
        let reply = self
            .call(collection, PROPERTIES, "Get", &(COLLECTION, "Locked"))
            .await
            .map_err(error)?;
        let value: OwnedValue = body(&reply)?;
        bool::try_from(value).map_err(|e| Error::Other(e.to_string()))
    }

    async fn open_session(&self) -> Result<Session, Error> {
        let pair = KeyPair::generate().map_err(Error::Other)?;
        let (peer, path): (OwnedValue, OwnedObjectPath) = self
            .root(
                "OpenSession",
                &(ALGORITHM, Value::from(pair.public.as_slice())),
            )
            .await?;
        let peer = Vec::<u8>::try_from(peer).map_err(|e| Error::Other(e.to_string()))?;
        let key = pair.agree(&peer).map_err(Error::Other)?;
        Ok(Session { path, key })
    }

    /// Le service la fermerait aussi à la fin de la connexion : un échec ne
    /// compte pas.
    async fn close(&self, session: Session) {
        let _ = self.call(&session.path, SESSION, "Close", &()).await;
    }

    async fn read(&self, item: &ObjectPath<'_>, session: &Session) -> Result<Secret, Error> {
        let reply = self
            .call(item, ITEM, "GetSecret", &(&session.path,))
            .await
            .map_err(error)?;
        let (_, iv, sealed, _): WireSecret = body::<(WireSecret,)>(&reply)?.0;
        let bytes = session.key.decrypt(&iv, &sealed).map_err(Error::Other)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| Error::Other("secret qui n'est pas du texte".into()))?;
        Ok(Secret::new(text.to_owned()))
    }

    async fn create_item(
        &self,
        collection: &ObjectPath<'_>,
        label: &str,
        attributes: HashMap<&str, &str>,
        secret: &Secret,
        session: &Session,
    ) -> Result<(), Error> {
        let (iv, sealed) = session
            .key
            .encrypt(secret.expose().as_bytes())
            .map_err(Error::Other)?;
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(label)),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Value::from(attributes),
            ),
        ]);
        let wire = (&session.path, iv, sealed, "text/plain");
        let reply = self
            .call(
                collection,
                COLLECTION,
                "CreateItem",
                &(properties, wire, true),
            )
            .await
            .map_err(error)?;
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = body(&reply)?;
        self.prompt(prompt).await
    }

    /// Montre la demande du trousseau et attend sa réponse ; « / » : il n'y en
    /// a pas.
    async fn prompt(&self, path: OwnedObjectPath) -> Result<(), Error> {
        if path.as_str() == "/" {
            return Ok(());
        }
        let proxy: zbus::Proxy<'_> = zbus::proxy::Builder::new(&self.conn)
            .destination(SERVICE)
            .and_then(|b| b.path(&path))
            .and_then(|b| b.interface(PROMPT))
            .map_err(error)?
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(error)?;
        // Abonnement avant l'appel, pour ne pas manquer une réponse rapide.
        let mut completed = proxy.receive_signal("Completed").await.map_err(error)?;
        self.call(&path, PROMPT, "Prompt", &("",))
            .await
            .map_err(error)?;
        match timeout(self.prompt_timeout, completed.next()).await {
            Ok(Some(answer)) => {
                let (dismissed, _): (bool, OwnedValue) = body(&answer)?;
                if dismissed {
                    Err(Error::Dismissed)
                } else {
                    Ok(())
                }
            }
            Ok(None) => Err(Error::Unavailable),
            Err(_) => {
                let _ = self.call(&path, PROMPT, "Dismiss", &()).await;
                Err(Error::Dismissed)
            }
        }
    }

    /// Appel au service lui-même.
    async fn root<B, R>(&self, method: &str, arguments: &B) -> Result<R, Error>
    where
        B: serde::Serialize + DynamicType,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        let root = ObjectPath::from_static_str_unchecked(ROOT);
        let reply = self
            .call(&root, SERVICE_INTERFACE, method, arguments)
            .await
            .map_err(error)?;
        body(&reply)
    }

    async fn call<B>(
        &self,
        path: &ObjectPath<'_>,
        interface: &str,
        method: &str,
        arguments: &B,
    ) -> zbus::Result<Message>
    where
        B: serde::Serialize + DynamicType,
    {
        let call = self
            .conn
            .call_method(Some(SERVICE), path, Some(interface), method, arguments);
        timeout(CALL_TIMEOUT, call)
            .await
            .unwrap_or_else(|_| Err(io::Error::from(io::ErrorKind::TimedOut).into()))
    }
}

/// Attributs d'une recherche, jamais vides.
fn filled<'a>(attributes: Attributes<'a>) -> Result<HashMap<&'a str, &'a str>, Error> {
    if attributes.is_empty() {
        return Err(Error::Other("aucun attribut donné".into()));
    }
    Ok(attributes.iter().copied().collect())
}

fn body<R>(reply: &Message) -> Result<R, Error>
where
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    reply.body().deserialize().map_err(error)
}

fn property<T: TryFrom<OwnedValue>>(
    properties: &mut HashMap<String, OwnedValue>,
    name: &str,
) -> Option<T> {
    properties.remove(name).and_then(|v| T::try_from(v).ok())
}

fn no_such_object(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::MethodError(name, ..)
        if matches!(name.as_str(),
            "org.freedesktop.Secret.Error.NoSuchObject"
            | "org.freedesktop.DBus.Error.UnknownObject"))
}

pub(crate) fn error(e: zbus::Error) -> Error {
    match e {
        zbus::Error::MethodError(name, detail, _) => {
            named_error(name.as_str(), detail.as_deref().unwrap_or_default())
        }
        zbus::Error::InputOutput(e) if e.kind() == io::ErrorKind::TimedOut => {
            Error::Other("le service ne répond pas".into())
        }
        // Bus disparu.
        zbus::Error::InputOutput(_) => Error::Unavailable,
        e => Error::Other(e.to_string()),
    }
}

/// Sens d'une erreur D-Bus, d'après son nom.
pub(crate) fn named_error(name: &str, detail: &str) -> Error {
    match name {
        "org.freedesktop.Secret.Error.IsLocked" => Error::Locked,
        "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner" => Error::Unavailable,
        // Service déclaré, mais qui ne se lance pas (unité masquée comprise).
        _ if name.starts_with("org.freedesktop.DBus.Error.Spawn.")
            || name.starts_with("org.freedesktop.systemd1.") =>
        {
            Error::Unavailable
        }
        _ => Error::Other(format!("{name} : {detail}")),
    }
}

#[cfg(test)]
impl Keyring {
    /// Borne courte, pour l'essai d'une demande restée sans réponse.
    pub(crate) fn with_prompt_timeout(mut self, limit: Duration) -> Self {
        self.prompt_timeout = limit;
        self
    }
}
