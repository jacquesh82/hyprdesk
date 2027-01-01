//! Choix d'un dossier par le portail XDG (`org.freedesktop.portal.
//! FileChooser`, `directory`) : le sélecteur du bureau — celui de hyprdesk
//! sous hyprdesk. Destination d'une extraction (MLG-592).

use iced::futures::StreamExt;
use std::{
    collections::HashMap,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use zbus::zvariant::{OwnedValue, Value};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// Le chemin de la demande que le portail créera pour ce jeton : on s'y
/// abonne avant l'appel, pour ne pas manquer une réponse rapide.
pub fn request_path(unique_name: &str, token: &str) -> String {
    let sender = unique_name.trim_start_matches(':').replace('.', "_");
    format!("{PATH}/request/{sender}/{token}")
}

/// Le dossier choisi ; `Ok(None)` : choix annulé ; `Err` : pas de portail.
pub async fn choose_folder(
    title: String,
    current: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let fail = |e: zbus::Error| e.to_string();
    let conn = zbus::Connection::session().await.map_err(fail)?;
    let unique = conn
        .unique_name()
        .ok_or("D-Bus : pas de nom de connexion")?
        .to_string();
    let token = format!(
        "hyprfiles{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    );
    // L'objet Request n'a pas de propriétés à lire : pas de cache.
    let request: zbus::Proxy<'_> = zbus::proxy::Builder::new(&conn)
        .destination(DESKTOP)
        .and_then(|b| b.path(request_path(&unique, &token)))
        .and_then(|b| b.interface("org.freedesktop.portal.Request"))
        .map_err(fail)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .map_err(fail)?;
    let mut responses = request.receive_signal("Response").await.map_err(fail)?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("directory", Value::from(true));
    options.insert("modal", Value::from(true));
    if let Some(folder) = current.as_deref().filter(|p| p.is_dir()) {
        options.insert("current_folder", Value::from(nul_terminated(folder)));
    }
    conn.call_method(
        Some(DESKTOP),
        PATH,
        Some("org.freedesktop.portal.FileChooser"),
        "OpenFile",
        &("", title.as_str(), options),
    )
    .await
    .map_err(fail)?;
    let message = responses.next().await.ok_or("Portail : pas de réponse")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) =
        message.body().deserialize().map_err(fail)?;
    if code != 0 {
        return Ok(None);
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| v.try_into().ok())
        .unwrap_or_default();
    Ok(uris
        .first()
        .and_then(|uri| crate::cli::from_uri(std::ffi::OsStr::new(uri))))
}

fn nul_terminated(path: &Path) -> Vec<u8> {
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    bytes
}

#[cfg(test)]
mod tests {
    #[test]
    fn request_path_from_the_unique_name() {
        assert_eq!(
            super::request_path(":1.42", "hyprfiles7"),
            "/org/freedesktop/portal/desktop/request/1_42/hyprfiles7"
        );
    }
}
