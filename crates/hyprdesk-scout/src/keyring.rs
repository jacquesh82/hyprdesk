//! Mots de passe des connexions réseau, dans le trousseau de la session
//! (`hyprdesk-keyring`, MLG-447). Un trousseau verrouillé montre sa demande.

use crate::backend::Password;
use hyprdesk_keyring::{Error, Keyring, Secret};

const SERVICE: &str = "hyprfiles-network";

/// Attributs posés par HyprFiles depuis toujours : les changer perdrait les
/// mots de passe déjà rangés.
fn attributes(uri: &str) -> [(&str, &str); 2] {
    [("service", SERVICE), ("uri", uri)]
}

/// Le mot de passe de cette adresse ; `None` : aucun.
pub async fn lookup(uri: &str) -> Result<Option<Password>, Error> {
    let keyring = Keyring::open().await?;
    let attributes = attributes(uri);
    let found = match keyring.lookup(&attributes).await {
        Err(Error::Locked) => {
            keyring.unlock(&attributes).await?;
            keyring.lookup(&attributes).await?
        }
        found => found?,
    };
    Ok(found
        .filter(|secret| !secret.expose().is_empty())
        .map(|secret| Password::new(secret.expose().to_owned())))
}

pub async fn store(uri: &str, password: Password) -> Result<(), Error> {
    let keyring = Keyring::open().await?;
    let attributes = attributes(uri);
    let label = format!("HyprFiles · {uri}");
    let secret = Secret::new(password.get().to_owned());
    match keyring.store(&label, &attributes, &secret).await {
        Err(Error::Locked) => {
            keyring.unlock_default().await?;
            keyring.store(&label, &attributes, &secret).await
        }
        stored => stored,
    }
}

pub async fn forget(uri: &str) -> Result<(), Error> {
    let keyring = Keyring::open().await?;
    let attributes = attributes(uri);
    match keyring.forget(&attributes).await {
        Err(Error::Locked) => {
            keyring.unlock(&attributes).await?;
            keyring.forget(&attributes).await
        }
        forgotten => forgotten,
    }
}
