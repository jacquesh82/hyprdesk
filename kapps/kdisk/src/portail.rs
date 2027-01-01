//! Choix d'un dossier par le portail XDG (`org.freedesktop.portal.
//! FileChooser`) : le sélecteur du bureau, celui de hyprdesk sous hyprdesk.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use iced::futures::StreamExt;
use zbus::zvariant::{OwnedValue, Value};

const BUREAU: &str = "org.freedesktop.portal.Desktop";
const CHEMIN: &str = "/org/freedesktop/portal/desktop";

/// L'objet que le portail créera pour ce jeton : on s'y abonne avant
/// l'appel, pour ne pas manquer une réponse rapide.
fn demande(nom: &str, jeton: &str) -> String {
    let nom = nom.trim_start_matches(':').replace('.', "_");
    format!("{CHEMIN}/request/{nom}/{jeton}")
}

/// Le dossier choisi ; `Ok(None)` : choix annulé ; `Err` : pas de portail.
pub async fn choisir(titre: String, depart: PathBuf) -> Result<Option<PathBuf>, String> {
    dialogue(&titre, &depart).await.map_err(|e| e.to_string())
}

async fn dialogue(titre: &str, depart: &Path) -> zbus::Result<Option<PathBuf>> {
    let bus = zbus::Connection::session().await?;
    let nom = bus.unique_name().map(|n| n.to_string()).unwrap_or_default();
    let jeton = format!(
        "hyprdisk{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    // L'objet Request n'a pas de propriétés à lire : pas de cache.
    let objet: zbus::Proxy<'_> = zbus::proxy::Builder::new(&bus)
        .destination(BUREAU)?
        .path(demande(&nom, &jeton))?
        .interface("org.freedesktop.portal.Request")?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    let mut reponses = objet.receive_signal("Response").await?;
    let mut dossier = depart.as_os_str().as_bytes().to_vec();
    dossier.push(0);
    let options: HashMap<&str, Value> = HashMap::from([
        ("handle_token", Value::from(jeton.as_str())),
        ("directory", Value::from(true)),
        ("modal", Value::from(true)),
        ("current_folder", Value::from(dossier)),
    ]);
    bus.call_method(
        Some(BUREAU),
        CHEMIN,
        Some("org.freedesktop.portal.FileChooser"),
        "OpenFile",
        &("", titre, options),
    )
    .await?;
    let Some(m) = reponses.next().await else {
        return Ok(None);
    };
    let (code, mut r): (u32, HashMap<String, OwnedValue>) = m.body().deserialize()?;
    let uris: Vec<String> = match r.remove("uris") {
        Some(v) if code == 0 => v.try_into()?,
        _ => return Ok(None),
    };
    Ok(uris.first().and_then(|u| chemin_de(u)))
}

/// Le chemin local d'une adresse `file://`.
fn chemin_de(uri: &str) -> Option<PathBuf> {
    let s = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            let hexa = std::str::from_utf8(s.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hexa, 16).ok()?);
            i += 3;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    let p = PathBuf::from(OsString::from_vec(out));
    p.is_absolute().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses() {
        assert_eq!(
            demande(":1.42", "hyprdisk7"),
            "/org/freedesktop/portal/desktop/request/1_42/hyprdisk7"
        );
        assert_eq!(
            chemin_de("file:///home/moi/Vid%C3%A9os%20HD"),
            Some("/home/moi/Vidéos HD".into())
        );
        assert_eq!(chemin_de("file://serveur/x"), None);
        assert_eq!(chemin_de("https://exemple.fr"), None);
        assert_eq!(chemin_de("file:///a%2"), None);
    }
}
