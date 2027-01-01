//! Données de démonstration de l'aperçu (`hyprdesk preview`) : un dossier
//! personnel factice, écrit sous le dossier temporaire et montré comme `~`,
//! ses signets, ses disques. Une capture du README ne montre ainsi ni un
//! chemin du dépôt, ni un signet, un montage ou un nom d'utilisateur du poste
//! (MLG-457). Les fichiers du dépôt n'y servent que de contenu, recopiés.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// L'utilisateur des scènes.
pub(super) const USER: &str = "user";
/// Le dossier personnel montré par les scènes qui ne lisent pas de fichier
/// (copie à restaurer, coffre exporté).
pub(super) const SHOWN_HOME: &str = "/home/user";
/// Le disque de sauvegarde branché, et un second disque.
pub(super) const BACKUP_DISK: &str = "/run/media/user/Backup";
pub(super) const OTHER_DISK: &str = "/run/media/user/Photos";

const REPO: &str = env!("CARGO_MANIFEST_DIR");

/// Le dossier personnel de démonstration, rempli à la première demande.
pub(super) fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join("hyprdesk-apercu").join(USER);
        fill(&home);
        home
    })
}

/// Un chemin tel que l'aperçu le montre : `~` pour le dossier de
/// démonstration.
#[cfg(test)]
fn shown(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => p.display().to_string(),
    }
}

/// Signets GTK factices (le format de `~/.config/gtk-3.0/bookmarks`) : les
/// dossiers usuels du dossier de démonstration.
pub(super) fn bookmarks() -> String {
    ["Documents", "Pictures", "Music", "Videos", "Downloads"]
        .iter()
        .map(|d| format!("{}\n", crate::filechooser::file_uri(&home().join(d))))
        .collect()
}

/// Le fichier ou dossier montré par une scène du Coup d'œil.
pub(super) fn quicklook(scene: &str) -> Option<PathBuf> {
    let home = home();
    match scene {
        "coup-doeil-texte" | "coup-doeil-ouvrir-avec" => {
            Some(home.join("Projects/hyprdesk/control.rs"))
        }
        "coup-doeil-image" => Some(home.join("Pictures/Island bar.jpg")),
        "coup-doeil-dossier" | "coup-doeil-dossier-calcul" => Some(home.join("Documents")),
        "coup-doeil-pdf" => sample("pdf"),
        "coup-doeil-video" => Some(home.join("Videos/Evening rain.mp4")),
        "coup-doeil-son" => sample("mp3"),
        "coup-doeil-onde" => sample("flac"),
        "coup-doeil-page" | "coup-doeil-page-source" => sample("html"),
        "coup-doeil-document" => sample("fodt"),
        "coup-doeil-modele" => sample("glb"),
        _ => None,
    }
}

/// Le second fichier du Coup d'œil (« 1 / 2 »).
pub(super) fn quicklook_next() -> PathBuf {
    home().join("Documents/Notes.md")
}

/// Les fichiers choisis du module Coup d'œil du Panorama : un de chaque type.
pub(super) fn selection() -> Vec<PathBuf> {
    let home = home();
    [
        Some(home.join("Pictures/Futuristic city.png")),
        Some(home.join("Pictures/Island bar.jpg")),
        sample("pdf"),
        Some(home.join("Projects/hyprdesk/control.rs")),
        Some(home.join("Videos/Evening rain.mp4")),
        sample("mp3"),
        Some(home.join("Documents")),
        Some(home.join("Documents/Notes.md")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Dossier ouvert par une scène du dialogue de fichiers, et la ligne
/// choisie d'avance.
pub(super) struct Chooser {
    pub at: PathBuf,
    pub chosen: Option<PathBuf>,
    pub current_name: Option<String>,
}

pub(super) fn chooser(scene: &str) -> Option<Chooser> {
    let home = home();
    match scene {
        "dialogue-fichiers-ouvrir" => Some(Chooser {
            at: home.join("Pictures"),
            chosen: Some(home.join("Pictures/Futuristic city.png")),
            current_name: None,
        }),
        "dialogue-fichiers-enregistrer" => Some(Chooser {
            at: home.join("Documents"),
            chosen: None,
            current_name: Some("Notes.md".into()),
        }),
        "dialogue-fichiers-dossier" => Some(Chooser {
            at: home.to_path_buf(),
            chosen: Some(home.join("Documents")),
            current_name: None,
        }),
        _ => None,
    }
}

/// Copie `from` (du dépôt) en `to`, sauf si elle y est déjà.
fn copy(from: &str, to: &Path) {
    let from = Path::new(REPO).join(from);
    let same = match (std::fs::metadata(&from), std::fs::metadata(to)) {
        (Ok(a), Ok(b)) => a.len() == b.len(),
        _ => false,
    };
    if !same {
        let _ = std::fs::copy(from, to);
    }
}

/// Un fichier creux de `len` octets : il pèse dans l'occupation d'un
/// dossier sans prendre de place.
fn hollow(p: &Path, len: u64) {
    if std::fs::metadata(p).is_ok_and(|m| m.len() == len) {
        return;
    }
    if let Ok(f) = std::fs::File::create(p) {
        let _ = f.set_len(len);
    }
}

fn write(p: &Path, text: &str) {
    if std::fs::read_to_string(p).is_ok_and(|t| t == text) {
        return;
    }
    let _ = std::fs::write(p, text);
}

fn fill(home: &Path) {
    for d in [
        "Documents/Photos",
        "Documents/Talks",
        "Documents/Invoices",
        "Documents/Notes",
        "Documents/Code",
        "Documents/Archives",
        "Pictures",
        "Music",
        "Videos",
        "Downloads",
        "Projects/hyprdesk",
    ] {
        let _ = std::fs::create_dir_all(home.join(d));
    }
    let pictures = home.join("Pictures");
    for (from, to) in [
        (
            "assets/screenshots/Turquoise Twilight Over a Futuristic City.png",
            "Futuristic city.png",
        ),
        (
            "assets/screenshots/Turquoise Anime Girl at Sunset Overlook.png",
            "Sunset overlook.png",
        ),
        (
            "assets/screenshots/Teal Siren Over a Neon Spring City.png",
            "Neon spring city.png",
        ),
        ("assets/wizard/bar-island.jpg", "Island bar.jpg"),
        ("assets/wizard/bar-convexe.jpg", "Convex bar.jpg"),
        ("assets/wizard/bar-graphite.jpg", "Graphite bar.jpg"),
    ] {
        copy(from, &pictures.join(to));
    }
    copy(
        "assets/greeter/fond.mp4",
        &home.join("Videos/Evening rain.mp4"),
    );
    copy("src/control.rs", &home.join("Projects/hyprdesk/control.rs"));
    write(
        &home.join("Documents/Notes.md"),
        "# Notes\n\n- Ordre du jour de lundi\n- Relire le rapport trimestriel\n",
    );
    // L'occupation de « Documents » : des fichiers creux, de tailles fixes,
    // pour un graphique qui se lise (images, vidéos, documents, code, autre).
    let docs = home.join("Documents");
    for i in 0..24u64 {
        hollow(
            &docs.join(format!("Photos/IMG_{:04}.jpg", 1001 + i)),
            1_150_000 + i * 7_300,
        );
    }
    for (name, len) in [("Keynote.mp4", 7_400_000), ("Workshop.mp4", 6_900_000)] {
        hollow(&docs.join("Talks").join(name), len);
    }
    for i in 0..6u64 {
        hollow(
            &docs.join(format!("Invoices/Invoice-2026-{:02}.pdf", 1 + i)),
            46_000 + i * 1_900,
        );
    }
    for i in 0..8u64 {
        hollow(
            &docs.join(format!("Notes/note-{}.md", 1 + i)),
            3_200 + i * 410,
        );
    }
    for i in 0..12u64 {
        hollow(
            &docs.join(format!("Code/module_{}.rs", 1 + i)),
            6_800 + i * 530,
        );
    }
    for (name, len) in [("2025.zip", 1_250_000), ("old-site.tar", 980_000)] {
        hollow(&docs.join("Archives").join(name), len);
    }
}

/// Fichier d'essai du Coup d'œil, écrit à la volée (le dépôt ne garde ni PDF
/// ni son) : un PDF d'une page, ou un son de trois secondes avec titre,
/// artiste et pochette fait par `ffmpeg` (absent : un fichier vide, montré
/// en fiche).
fn sample(ext: &str) -> Option<PathBuf> {
    let dir = home().join(match ext {
        "mp3" | "flac" => "Music",
        _ => "Documents",
    });
    let out = dir.join(format!("Coup d'œil.{ext}"));
    if out.is_file() {
        return Some(out);
    }
    let repo = Path::new(REPO);
    match ext {
        "pdf" => std::fs::write(&out, super::sample_pdf()).ok()?,
        "html" => {
            copy("assets/wizard/bar-island.jpg", &dir.join("photo.jpg"));
            std::fs::write(dir.join("page.css"), super::SAMPLE_CSS).ok()?;
            std::fs::write(&out, super::SAMPLE_HTML).ok()?;
        }
        "fodt" => std::fs::write(&out, super::SAMPLE_FODT).ok()?,
        "glb" => std::fs::write(&out, super::sample_glb()).ok()?,
        // Un son sans pochette (MLG-437) : sa forme d'onde ; une amplitude
        // qui ondule, pour qu'elle se lise.
        "flac" => {
            let made = std::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "aevalsrc=sin(2*PI*220*t)*(0.15+0.85*abs(sin(2*PI*0.4*t))*exp(-0.08*t)):d=8",
                    "-metadata",
                    "title=Marée basse",
                    "-metadata",
                    "artist=hyprdesk",
                ])
                .arg(&out)
                .status()
                .is_ok_and(|s| s.success());
            if !made {
                std::fs::write(&out, b"").ok()?;
            }
        }
        _ => {
            let made = std::process::Command::new("ffmpeg")
                .args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=d=3", "-i"])
                .arg(repo.join("assets/wizard/bar-island.jpg"))
                .args([
                    "-map",
                    "0",
                    "-map",
                    "1",
                    "-c:a",
                    "libmp3lame",
                    "-c:v",
                    "mjpeg",
                    "-disposition:v",
                    "attached_pic",
                    "-metadata",
                    "title=Aurore boréale",
                    "-metadata",
                    "artist=hyprdesk",
                    "-metadata",
                    "album=Coup d'œil",
                ])
                .arg(&out)
                .status()
                .is_ok_and(|s| s.success());
            if !made {
                std::fs::write(&out, b"").ok()?;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ce qu'aucune scène ne doit montrer : le chemin du dépôt, le nom de
    /// l'utilisateur courant et son dossier personnel.
    fn forbidden() -> Vec<String> {
        let mut out = vec![REPO.to_string()];
        let mut users: Vec<String> = ["USER", "LOGNAME"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .collect();
        if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
            if let Some(n) = h.file_name() {
                users.push(n.to_string_lossy().into_owned());
            }
            if h.components().count() > 1 {
                out.push(h.display().to_string());
            }
        }
        out.extend(users.into_iter().filter(|u| u.len() >= 3 && u != USER));
        out
    }

    fn clean(what: &str, shown: &str) {
        for f in forbidden() {
            assert!(!shown.contains(&f), "{what} montre « {f} » : « {shown} »");
        }
    }

    #[test]
    fn scenes_sans_chemin_du_poste() {
        let mut seen = 0;
        for scene in super::super::SCENES {
            let mut paths: Vec<PathBuf> = quicklook(scene).into_iter().collect();
            if let Some(c) = chooser(scene) {
                paths.push(c.at);
                paths.extend(c.chosen);
            }
            for p in paths {
                assert!(
                    p.starts_with(home()),
                    "{scene} : {} hors du dossier de démonstration",
                    p.display()
                );
                assert!(p.exists(), "{scene} : {} absent", p.display());
                clean(scene, &shown(&p));
                if let Some(parent) = p.parent() {
                    clean(scene, &shown(parent));
                }
                seen += 1;
            }
        }
        assert!(seen >= 15, "scènes de fichiers trouvées : {seen}");
        assert!(quicklook_next().is_file());
        assert_eq!(shown(home()), "~");
        assert_eq!(shown(&home().join("Pictures")), "~/Pictures");
        for s in [SHOWN_HOME, BACKUP_DISK, OTHER_DISK] {
            clean("une scène de sauvegarde", s);
        }
        clean(
            "la sauvegarde",
            &crate::backup::disk_destination(Path::new(BACKUP_DISK)),
        );
    }

    #[test]
    fn signets_factices() {
        let text = bookmarks();
        let places = crate::ui::filechooser::places(home(), &text, "", "", Path::is_dir);
        // Dossier personnel, Récents, cinq signets, Ordinateur.
        assert_eq!(places.len(), 8, "{places:?}");
        for b in crate::filedialog::gtk_bookmarks(&text) {
            let p = crate::filechooser::path_of_uri(&b.uri).expect("uri");
            assert!(p.starts_with(home()) && p.is_dir(), "{}", p.display());
            clean("un signet", &shown(&p));
        }
    }

    /// Les sources des scènes ne nomment ni l'utilisateur courant ni son
    /// dossier : un chemin du poste recopié à la main ne passe pas.
    #[test]
    fn sources_sans_nom_du_poste() {
        let src = [include_str!("../preview.rs"), include_str!("demo.rs")].concat();
        for f in forbidden() {
            if f == REPO {
                continue;
            }
            for needle in [
                format!("/home/{f}"),
                format!("/media/{f}/"),
                format!("\"{f}\""),
            ] {
                assert!(!src.contains(&needle), "les scènes nomment « {needle} »");
            }
        }
    }
}
