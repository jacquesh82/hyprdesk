//! Sélecteur de dossier ou d'image graphique : `org.freedesktop.portal.FileChooser`
//! (xdg-desktop-portal, vérifié par `hyprdesk doctor`). Le portail ouvre la
//! boîte de dialogue de l'implémentation active (gtk, gnome, kde…).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use iced::futures::StreamExt;
use zbus::zvariant::{OwnedValue, Value};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// Demande un dossier à l'utilisateur. `None` : annulé, ou portail absent
/// (l'erreur est journalisée).
pub async fn pick_folder(title: String, start: Option<PathBuf>) -> Option<PathBuf> {
    match open(&title, start.as_deref(), Want::Folder).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("sélecteur de dossier (portail) : {e}");
            None
        }
    }
}

/// Demande un ou plusieurs dossiers. Vide : annulé ; une erreur du portail
/// est rendue, pour être dite.
pub async fn pick_folders(title: String, start: Option<PathBuf>) -> Result<Vec<PathBuf>, String> {
    open_all(&title, start.as_deref(), Want::Folders)
        .await
        .map_err(|e| e.to_string())
}

/// Demande une image (filtre image/*) ; `start` : dossier de départ.
/// `None` : annulé, ou portail absent (l'erreur est journalisée).
pub async fn pick_image(title: String, start: Option<PathBuf>) -> Option<PathBuf> {
    let images = crate::i18n::tr("Images").to_string();
    let want = Want::File(images, vec![(1, "image/*".to_string())]);
    match open(&title, start.as_deref(), want).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("sélecteur d'image (portail) : {e}");
            None
        }
    }
}

/// Demande un fichier dont le nom suit `glob` (`*.hyprscene`), présenté sous
/// le nom de filtre `filter`. `None` : annulé, ou portail absent (journalisé).
pub async fn pick_file(
    title: String,
    start: Option<PathBuf>,
    filter: String,
    glob: String,
) -> Option<PathBuf> {
    match open(
        &title,
        start.as_deref(),
        Want::File(filter, vec![(0, glob)]),
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("sélecteur de fichier (portail) : {e}");
            None
        }
    }
}

/// Fichier choisi parmi plusieurs motifs glob (un même filtre).
pub async fn pick_file_of(
    title: String,
    start: Option<PathBuf>,
    filter: String,
    globs: Vec<String>,
) -> Option<PathBuf> {
    let globs = globs.into_iter().map(|g| (0, g)).collect();
    match open(&title, start.as_deref(), Want::File(filter, globs)).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("sélecteur de fichier (portail) : {e}");
            None
        }
    }
}

/// Ce que demande le sélecteur : un dossier, ou un fichier filtré
/// (nom du filtre, [(0 = motif glob | 1 = type MIME, valeur)]).
enum Want {
    Folder,
    /// Plusieurs dossiers à la fois.
    Folders,
    File(String, Vec<(u32, String)>),
}

async fn open(title: &str, start: Option<&Path>, want: Want) -> zbus::Result<Option<PathBuf>> {
    Ok(open_all(title, start, want).await?.into_iter().next())
}

async fn open_all(title: &str, start: Option<&Path>, want: Want) -> zbus::Result<Vec<PathBuf>> {
    let conn = zbus::Connection::session().await?;
    // Le chemin de la requête se déduit du nom unique et du jeton : on
    // s'abonne à la réponse AVANT l'appel, sans quoi elle peut filer.
    let token = format!("hyprdesk{}", rand::random::<u32>());
    let sender = conn
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let request = format!("{PATH}/request/{sender}/{token}");
    let proxy: zbus::Proxy<'_> = zbus::proxy::Builder::new(&conn)
        .destination(DEST)?
        .path(request)?
        .interface("org.freedesktop.portal.Request")?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    let mut responses = proxy.receive_signal("Response").await?;

    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert(
        "directory",
        Value::from(matches!(want, Want::Folder | Want::Folders)),
    );
    options.insert("multiple", Value::from(matches!(want, Want::Folders)));
    options.insert("modal", Value::from(true));
    if let Want::File(name, rules) = want {
        // Filtre `a(sa(us))` : (nom, [(0 = motif glob | 1 = type MIME, valeur)]).
        options.insert("filters", Value::from(vec![(name, rules)]));
    }
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        // `ay` terminé par un octet nul.
        let mut bytes = dir.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        options.insert("current_folder", Value::from(bytes));
    }
    conn.call_method(
        Some(DEST),
        PATH,
        Some("org.freedesktop.portal.FileChooser"),
        "OpenFile",
        &("", title, options),
    )
    .await?;

    let Some(msg) = responses.next().await else {
        return Ok(Vec::new());
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
    if code != 0 {
        return Ok(Vec::new());
    }
    let uris: Vec<String> = match results.get("uris") {
        Some(v) => v.try_clone()?.try_into()?,
        None => return Ok(Vec::new()),
    };
    Ok(uris.iter().filter_map(|u| file_uri_path(u)).collect())
}

/// `file:///home/moi/Mes%20images` → `/home/moi/Mes images`.
fn file_uri_path(uri: &str) -> Option<PathBuf> {
    crate::filechooser::path_of_uri(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_file_uris() {
        assert_eq!(
            file_uri_path("file:///home/moi/Mes%20images"),
            Some(PathBuf::from("/home/moi/Mes images"))
        );
        assert_eq!(
            file_uri_path("file://localhost/tmp/%C3%A9t%C3%A9"),
            Some(PathBuf::from("/tmp/été"))
        );
        assert_eq!(file_uri_path("https://x/y"), None);
    }
}
