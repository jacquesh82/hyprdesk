//! Fichiers récents, partagés avec les autres applications (MLG-600).
//!
//! - **GTK**, et Qt/KDE depuis KDE Frameworks 6 : la liste de la spec
//!   Desktop Bookmark, `$XDG_DATA_HOME/recently-used.xbel` ([`from_xbel`]).
//! - **Qt/KDE plus anciens** (`KRecentDocument`) : un fichier `.desktop` par
//!   document dans `$XDG_DATA_HOME/RecentDocuments` ([`from_kde`]).
//! - **iced** et les autres applications sans liste à elles : ce qui passe
//!   par HyprFiles (ouverture, dialogue du portail) y est inscrit
//!   ([`record`]), comme GTK le fait pour ses applications.
//!
//! [`list`] fond les deux sources, du plus récent au plus ancien. Rien
//! n'est inscrit quand l'utilisateur a coupé l'historique
//! (`org.gnome.desktop.privacy remember-recent-files`, [`remembered`]).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Fichier de la spec Desktop Bookmark.
pub const XBEL: &str = "recently-used.xbel";
/// Dossier de `KRecentDocument`.
pub const KDE_DIR: &str = "RecentDocuments";

/// Éléments récents de la liste GTK : (date en secondes, chemin), fichiers
/// locaux seuls, dans l'ordre du fichier.
pub fn from_xbel(xbel: &str) -> Vec<(i64, PathBuf)> {
    let mut found = Vec::new();
    for block in xbel.split("<bookmark ").skip(1) {
        let head = block.split('>').next().unwrap_or(block);
        let Some(path) = attr(head, "href").and_then(|u| crate::uri::to_path(&u)) else {
            continue;
        };
        let when = ["modified", "visited", "added"]
            .iter()
            .find_map(|k| attr(head, k).and_then(|v| iso_seconds(&v)))
            .unwrap_or(0);
        found.push((when, path));
    }
    found
}

/// Éléments récents de `KRecentDocument` : la clé `URL` de chaque
/// `.desktop` du dossier, datée par la modification du fichier.
pub fn from_kde(dir: &Path) -> Vec<(i64, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "desktop") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some(target) = kde_url(&text) else {
            continue;
        };
        let when = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        found.push((when, target));
    }
    found
}

/// Le document d'un `.desktop` de `KRecentDocument` (`URL=` ou `URL[$e]=`,
/// URI `file://` ou chemin, `$HOME` développé).
pub fn kde_url(text: &str) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| {
        let line = line.trim();
        line.strip_prefix("URL[$e]=")
            .or_else(|| line.strip_prefix("URL="))
    })?;
    let value = value.trim();
    let value = match (value.strip_prefix("$HOME"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}{rest}"),
        _ => value.to_owned(),
    };
    if value.starts_with('/') {
        Some(PathBuf::from(value))
    } else {
        crate::uri::to_path(&value)
    }
}

/// Les fichiers récents des deux listes de `data_home`, du plus récent au
/// plus ancien, sans doublon, `max` au plus. L'existence n'est pas
/// vérifiée ici.
pub fn list(data_home: &Path, max: usize) -> Vec<PathBuf> {
    let xbel = std::fs::read_to_string(data_home.join(XBEL)).unwrap_or_default();
    let mut all = from_xbel(&xbel);
    all.extend(from_kde(&data_home.join(KDE_DIR)));
    merge(all, max)
}

/// Tri du plus récent au plus ancien, doublons retirés.
pub fn merge(mut all: Vec<(i64, PathBuf)>, max: usize) -> Vec<PathBuf> {
    all.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out: Vec<PathBuf> = Vec::new();
    for (_, p) in all {
        if out.len() == max {
            break;
        }
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// L'utilisateur garde l'historique des fichiers récents (GSettings, comme
/// GTK) ; sans GSettings, oui.
pub fn remembered() -> bool {
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.privacy", "remember-recent-files"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_none_or(|o| String::from_utf8_lossy(&o.stdout).trim() != "false")
}

/// Inscrit `path` dans la liste GTK de `data_home`, ouvert par
/// l'application `app` (nom, commande) : nouveau signet, ou date et compte
/// mis à jour. Écrit d'un coup (fichier temporaire puis renommage).
pub fn record(data_home: &Path, path: &Path, mime: &str, app: (&str, &str)) -> std::io::Result<()> {
    let Some(uri) = crate::uri::from_path(path) else {
        return Ok(());
    };
    let file = data_home.join(XBEL);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let updated = with_bookmark(&text, &uri, mime, app, &iso_now());
    std::fs::create_dir_all(data_home)?;
    let tmp = data_home.join(format!(".{XBEL}.{}", std::process::id()));
    std::fs::write(&tmp, updated)?;
    std::fs::rename(&tmp, &file)
}

/// La liste `text` avec le signet de `uri` ajouté ou rafraîchi à `now`.
pub fn with_bookmark(
    text: &str,
    uri: &str,
    mime: &str,
    (name, exec): (&str, &str),
    now: &str,
) -> String {
    let href = xml_escape(uri);
    let app = format!(
        "<bookmark:application name=\"{}\" exec=\"{}\" modified=\"{now}\" count=\"1\"/>",
        xml_escape(name),
        xml_escape(exec)
    );
    let fresh = format!(
        "  <bookmark href=\"{href}\" added=\"{now}\" modified=\"{now}\" visited=\"{now}\">\n    \
         <info>\n      <metadata owner=\"http://freedesktop.org\">\n        \
         <mime:mime-type type=\"{}\"/>\n        <bookmark:applications>\n          \
         {app}\n        </bookmark:applications>\n      </metadata>\n    </info>\n  \
         </bookmark>\n",
        xml_escape(mime)
    );
    let base = if text.contains("</xbel>") {
        text.to_owned()
    } else {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\"\n      \
         xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n      \
         xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n>\n</xbel>\n"
            .to_owned()
    };
    let key = format!("<bookmark href=\"{href}\"");
    let Some(start) = base.find(&key) else {
        let end = base.rfind("</xbel>").unwrap_or(base.len());
        return format!("{}{fresh}{}", &base[..end], &base[end..]);
    };
    let Some(len) = base[start..].find("</bookmark>") else {
        return base;
    };
    let end = start + len + "</bookmark>".len();
    let old = &base[start..end];
    let head_end = old.find('>').unwrap_or(old.len());
    let mut head = old[..head_end].to_owned();
    for k in ["modified", "visited"] {
        head = set_attr(&head, k, now);
    }
    let mut body = old[head_end..].to_owned();
    let mine = format!("<bookmark:application name=\"{}\"", xml_escape(name));
    if let Some(at) = body.find(&mine) {
        let close = body[at..].find("/>").map_or(body.len(), |c| at + c);
        let tag = &body[at..close];
        let count = attr(tag, "count")
            .and_then(|c| c.parse::<u64>().ok())
            .unwrap_or(0)
            + 1;
        let tag = set_attr(&set_attr(tag, "modified", now), "count", &count.to_string());
        body.replace_range(at..close, &tag);
    } else if let Some(at) = body.find("</bookmark:applications>") {
        body.insert_str(at, &format!("  {app}\n        "));
    }
    format!("{}{head}{body}{}", &base[..start], &base[end..])
}

fn attr(block: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let padded = format!(" {block}");
    padded
        .split_once(key.as_str())
        .and_then(|(_, r)| r.split_once('"'))
        .map(|(v, _)| xml_unescape(v))
}

fn set_attr(tag: &str, name: &str, value: &str) -> String {
    let key = format!(" {name}=\"");
    match tag.find(&key) {
        Some(at) => {
            let from = at + key.len();
            let to = tag[from..].find('"').map_or(tag.len(), |e| from + e);
            format!("{}{value}{}", &tag[..from], &tag[to..])
        }
        None => format!("{tag} {name}=\"{value}\""),
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Secondes depuis 1970 d'une date ISO 8601 en UTC (`2026-12-13T09:56:31Z`,
/// fractions de seconde permises).
pub fn iso_seconds(s: &str) -> Option<i64> {
    let s = s.trim();
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

/// La date du moment, au format de la spec (UTC, microsecondes).
pub fn iso_now() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:06}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        now.subsec_micros()
    )
}

// Algorithmes de H. Hinnant (jours depuis 1970 ↔ date civile).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_iso() {
        assert_eq!(iso_seconds("1970-01-02T00:00:01Z"), Some(86_401));
        assert_eq!(iso_seconds("2026-12-13T09:56:31.123Z"), Some(1_797_155_791));
        let now = iso_now();
        assert!(iso_seconds(&now).is_some(), "{now}");
    }

    #[test]
    fn inscrire_puis_relire() {
        let a = with_bookmark(
            "",
            "file:///tmp/a%20b.png",
            "image/png",
            ("HyprFiles", "hyprfiles %u"),
            "2026-01-01T00:00:00Z",
        );
        let b = with_bookmark(
            &a,
            "file:///tmp/c.txt",
            "text/plain",
            ("App & Co", "app"),
            "2026-01-02T00:00:00Z",
        );
        // Le premier rouvert : il redevient le plus récent, son compte monte.
        let c = with_bookmark(
            &b,
            "file:///tmp/a%20b.png",
            "image/png",
            ("HyprFiles", "hyprfiles %u"),
            "2026-01-03T00:00:00Z",
        );
        assert_eq!(c.matches("<bookmark href=").count(), 2);
        assert!(c.contains("count=\"2\""));
        assert!(c.contains("App &amp; Co"));
        assert_eq!(
            merge(from_xbel(&c), 10),
            vec![PathBuf::from("/tmp/a b.png"), PathBuf::from("/tmp/c.txt")]
        );
    }

    #[test]
    fn liste_de_kde() {
        assert_eq!(
            kde_url("[Desktop Entry]\nType=Link\nURL[$e]=file:///tmp/x%20y.pdf\n"),
            Some(PathBuf::from("/tmp/x y.pdf"))
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("x.pdf.desktop"),
            "[Desktop Entry]\nURL=/tmp/x.pdf\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("note.txt"), "URL=/tmp/non").unwrap();
        let found = from_kde(dir.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, PathBuf::from("/tmp/x.pdf"));
    }
}
