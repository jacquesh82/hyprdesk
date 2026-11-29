//! Coup d'œil (MLG-362) : ce qui touche aux applications du poste (« Ouvrir
//! avec… », application par défaut). Le reste — type d'un chemin, texte et
//! coloration, outils de vignettes, cache, rendus, indicateur — vient de la
//! crate commune `hyprdesk-preview` (MLG-462), partagée avec le portail et
//! HyprFiles.

use std::path::Path;

pub use hyprdesk_preview::quicklook::*;

/// Identifiant (`.desktop` retiré) de l'application qui ouvre `mime` par
/// défaut, d'après la chaîne de la spécification MIME Applications — la
/// copie de hyprdesk d'abord (MLG-383). À appeler hors du fil de
/// l'interface.
pub fn default_app(mime: &str) -> Option<String> {
    crate::launch::default_app(mime)
}

/// Applications qui ouvrent `mime` (« Ouvrir avec… ») : celles qui le
/// déclarent, celles de `text/plain` pour un autre texte, celles d'un motif
/// `<média>/*` ; l'application par défaut en tête, les autres par nom ; les
/// absentes du système écartées.
pub fn apps_for<'a>(
    mime: &str,
    apps: &'a [crate::launch::AppInfo],
    default_id: Option<&str>,
) -> Vec<&'a crate::launch::AppInfo> {
    let media = mime.split_once('/').map(|(m, _)| m).unwrap_or(mime);
    let wildcard = format!("{media}/*");
    let text = media == "text" || mime == "application/json" || mime == "application/xml";
    let mut v: Vec<&crate::launch::AppInfo> = apps
        .iter()
        .filter(|a| a.available)
        .filter(|a| {
            a.mime_types
                .iter()
                .any(|m| m == mime || *m == wildcard || (text && m == "text/plain"))
        })
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v.dedup_by(|a, b| a.id == b.id);
    if let Some(d) = default_id.map(|d| d.trim_end_matches(".desktop"))
        && let Some(i) = v.iter().position(|a| a.id == d)
    {
        let a = v.remove(i);
        v.insert(0, a);
    }
    v
}

/// Ligne `Exec` d'une application avec le fichier : `%f %F %u %U` remplacés
/// par le chemin (une URI `file://` pour `%u %U`), les autres codes retirés ;
/// sans code de fichier, le chemin est ajouté à la fin. Prête pour `sh -c`.
pub fn exec_with(exec: &str, path: &Path) -> String {
    let q = crate::launch::sh_quote(&path.to_string_lossy());
    let uri = crate::launch::sh_quote(&format!("file://{}", path.to_string_lossy()));
    let mut used = false;
    // Mot à mot : un chemin à espaces reste entier.
    let mut words: Vec<String> = Vec::new();
    for w in exec.split_whitespace() {
        let mut out = String::with_capacity(w.len());
        let mut chars = w.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => out.push('%'),
                Some('f' | 'F') if !used => {
                    out.push_str(&q);
                    used = true;
                }
                Some('u' | 'U') if !used => {
                    out.push_str(&uri);
                    used = true;
                }
                _ => {}
            }
        }
        if !out.is_empty() {
            words.push(out);
        }
    }
    if !used {
        words.push(q);
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, mimes: &[&str], available: bool) -> crate::launch::AppInfo {
        crate::launch::AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: name.into(),
            icon: None,
            wm_class: None,
            mime_types: mimes.iter().map(|s| s.to_string()).collect(),
            categories: vec![],
            available,
        }
    }

    #[test]
    fn applications_du_type() {
        let apps = vec![
            app(
                "org.gnome.Loupe",
                "Loupe",
                &["image/png", "image/jpeg"],
                true,
            ),
            app("gimp", "GIMP", &["image/*"], true),
            app("absente", "Absente", &["image/png"], false),
            app("gedit", "Éditeur", &["text/plain"], true),
            app("vlc", "VLC", &["video/mp4"], true),
        ];
        let ids =
            |v: Vec<&crate::launch::AppInfo>| v.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(apps_for("image/png", &apps, None)),
            vec!["gimp", "org.gnome.Loupe"]
        );
        assert_eq!(
            ids(apps_for(
                "image/png",
                &apps,
                Some("org.gnome.Loupe.desktop")
            )),
            vec!["org.gnome.Loupe", "gimp"]
        );
        // Un autre texte s'ouvre aussi avec les éditeurs de texte brut.
        assert_eq!(ids(apps_for("text/x-rust", &apps, None)), vec!["gedit"]);
        assert_eq!(
            ids(apps_for("application/json", &apps, None)),
            vec!["gedit"]
        );
        assert!(apps_for("application/zip", &apps, None).is_empty());
    }

    #[test]
    fn ligne_exec_avec_le_fichier() {
        let p = Path::new("/home/a/l'été.png");
        assert_eq!(
            exec_with("loupe %U", p),
            "loupe 'file:///home/a/l'\\''été.png'"
        );
        assert_eq!(
            exec_with("gimp-2.10 %f --new", p),
            "gimp-2.10 '/home/a/l'\\''été.png' --new"
        );
        assert_eq!(
            exec_with("vlc --started-from-file %i", Path::new("/a")),
            "vlc --started-from-file '/a'"
        );
        assert_eq!(exec_with("echo 100%%", Path::new("/a")), "echo 100% '/a'");
        // Un seul code de fichier est rempli.
        assert_eq!(exec_with("x %f %F", Path::new("/a")), "x '/a'");
        // Un chemin à espaces doubles reste entier.
        assert_eq!(exec_with("x  %f", Path::new("/a  b")), "x '/a  b'");
    }
}
