//! Trousseau de la session par le Secret Service (`org.freedesktop.secrets` :
//! gnome-keyring, KWallet, KeePassXC, myMFA…), en D-Bus et sans
//! `secret-tool`. Partagé par HyprFiles et HyprTerm (MLG-447).
//!
//! Une entrée se retrouve par ses attributs, des paires clé/valeur libres :
//! celles que la recherche donne doivent toutes y être, l'entrée peut en avoir
//! d'autres. Les attributs ne sont pas secrets, rien de confidentiel n'y va.
//!
//! - **Aucune fenêtre surprise** : sur un trousseau verrouillé, [`Keyring::lookup`],
//!   [`Keyring::store`] et [`Keyring::forget`] rendent [`Error::Locked`].
//!   L'application décide alors d'appeler [`Keyring::unlock`] ou
//!   [`Keyring::unlock_default`], qui montrent la demande du trousseau.
//! - **Jamais en clair** : les secrets voyagent par la session chiffrée
//!   `dh-ietf1024-sha256-aes128-cbc-pkcs7`. Un service qui ne la propose pas
//!   donne une erreur, sans passer à la session `plain` ni à un fichier.
//! - **Entrées de `secret-tool`** : elles se retrouvent avec les mêmes
//!   attributs. `secret-tool` ne pose pas `xdg:schema`, cette crate non plus ;
//!   gnome-keyring l'ajoute de lui-même, [`Keyring::list`] peut donc le montrer.
//!
//! Les appels attendent le runtime tokio. Hors d'Unix, tout répond
//! [`Error::Unavailable`].

use std::collections::BTreeMap;
use std::fmt;

use zeroize::Zeroizing;

#[cfg(unix)]
mod service;
#[cfg(unix)]
mod session;
#[cfg(all(test, unix))]
mod tests;

#[cfg(unix)]
pub use service::Keyring;

/// Attributs d'une entrée. Une liste vide est refusée : elle désignerait tout
/// le trousseau.
pub type Attributes<'a> = &'a [(&'a str, &'a str)];

/// Secret effacé de la mémoire quand il est lâché, masqué dans `Debug`.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    /// Le secret en clair.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([masqué])")
    }
}

/// Entrée du trousseau, sans son secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    pub attributes: BTreeMap<String, String>,
    /// Verrouillée : selon le service, libellé et attributs peuvent manquer.
    pub locked: bool,
}

/// Échec du trousseau. Les textes servent au journal : l'application écrit
/// les siens, dans sa langue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Pas de bus de session, ou aucun service de trousseau.
    Unavailable,
    /// Trousseau verrouillé.
    Locked,
    /// Demande du trousseau refusée, ou restée sans réponse.
    Dismissed,
    /// Autre échec ; le texte ne contient jamais de secret.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("trousseau : aucun service (org.freedesktop.secrets)"),
            Self::Locked => f.write_str("trousseau verrouillé"),
            Self::Dismissed => f.write_str("trousseau : demande refusée ou sans réponse"),
            Self::Other(detail) => write!(f, "trousseau : {detail}"),
        }
    }
}

impl std::error::Error for Error {}

/// Trousseau hors d'Unix : il n'y en a pas.
#[cfg(not(unix))]
#[derive(Debug, Clone)]
pub struct Keyring(());

#[cfg(not(unix))]
impl Keyring {
    pub async fn open() -> Result<Self, Error> {
        Err(Error::Unavailable)
    }

    pub async fn open_at(_address: &str) -> Result<Self, Error> {
        Err(Error::Unavailable)
    }

    pub async fn lookup(&self, _attributes: Attributes<'_>) -> Result<Option<Secret>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn store(
        &self,
        _label: &str,
        _attributes: Attributes<'_>,
        _secret: &Secret,
    ) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    pub async fn forget(&self, _attributes: Attributes<'_>) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    pub async fn list(&self, _attributes: Attributes<'_>) -> Result<Vec<Entry>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn unlock(&self, _attributes: Attributes<'_>) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    pub async fn unlock_default(&self) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}
