//! Mots de passe du trousseau (MLG-453) : jamais dans les réglages, jamais à
//! l'écran ni dans le presse-papiers, jamais rendus à un plugin.
//!
//! Attributs : `service = "hyprterm"`, `entry = <nom>`.

use hyprdesk_i18n::tr;
use hyprdesk_keyring::{Attributes, Error, Keyring};
pub use hyprdesk_keyring::Secret;

const SERVICE: (&str, &str) = ("service", "hyprterm");

/// Entrée du mot de passe de la commande à distance, hors du sélecteur.
pub const REMOTE: &str = "remote-control";

/// Cause, en clair pour l'utilisateur.
fn explain(e: Error) -> String {
    match e {
        Error::Unavailable => tr("Aucun trousseau dans cette session (gnome-keyring, KeePassXC…)"),
        Error::Locked => tr("Le trousseau est verrouillé"),
        Error::Dismissed => tr("Le trousseau n'a pas été déverrouillé"),
        Error::Other(e) => {
            log::warn!("trousseau : {e}");
            tr("Le trousseau a refusé la demande")
        }
    }
    .to_owned()
}

/// Entrées rangées par HyprTerm, sans lire les secrets.
pub async fn entries() -> Result<Vec<String>, String> {
    let list = async { Keyring::open().await?.list(&[SERVICE]).await };
    let mut names: Vec<String> = list
        .await
        .map_err(explain)?
        .into_iter()
        .filter_map(|mut e| e.attributes.remove("entry"))
        .filter(|e| e != REMOTE)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    Ok(names)
}

pub async fn read(entry: String) -> Result<Option<Secret>, String> {
    let found = async {
        let keyring = Keyring::open().await?;
        let attributes: Attributes<'_> = &[SERVICE, ("entry", &entry)];
        match keyring.lookup(attributes).await {
            Err(Error::Locked) => {
                keyring.unlock(attributes).await?;
                keyring.lookup(attributes).await
            }
            found => found,
        }
    };
    found.await.map_err(explain)
}

pub async fn store(entry: String, secret: Secret) -> Result<(), String> {
    let stored = async {
        let keyring = Keyring::open().await?;
        let attributes: Attributes<'_> = &[SERVICE, ("entry", &entry)];
        let label = format!("HyprTerm · {entry}");
        match keyring.store(&label, attributes, &secret).await {
            Err(Error::Locked) => {
                keyring.unlock_default().await?;
                keyring.store(&label, attributes, &secret).await
            }
            stored => stored,
        }
    };
    stored.await.map_err(explain)
}

pub async fn forget(entry: String) -> Result<(), String> {
    let forgotten = async {
        let keyring = Keyring::open().await?;
        let attributes: Attributes<'_> = &[SERVICE, ("entry", &entry)];
        match keyring.forget(attributes).await {
            Err(Error::Locked) => {
                keyring.unlock(attributes).await?;
                keyring.forget(attributes).await
            }
            forgotten => forgotten,
        }
    };
    forgotten.await.map_err(explain)
}
