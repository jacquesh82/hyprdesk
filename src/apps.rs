//! Applications par défaut : navigateur, terminal, fichiers, éditeur, images,
//! vidéo, audio, PDF, mail, assistant IA.
//!
//! Une valeur est l'identifiant d'une application installée (`brave-browser`,
//! entrée `.desktop`), ou une commande (`claude`, `foot`). Choisie depuis les
//! réglages, elle va dans `~/.config/hyprdesk-mimeapps.list`, le fichier du
//! bureau hyprdesk (`xdg-mime default` ne touche plus le mimeapps.list
//! commun, MLG-383) ; `xdg-terminals.list` pour le terminal. `hyprdesk open
//! <rôle>` la lance.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::{IconDef, IconKind, Selector};
use crate::launch::{self, AppInfo};

/// Un rôle d'application par défaut.
pub struct Role {
    pub id: &'static str,
    pub label: &'static str,
    /// Types de fichiers du rôle ; le premier sert à lire la valeur du système.
    pub mimes: &'static [&'static str],
    /// Catégories freedesktop qui désignent aussi les candidats (`WebBrowser`,
    /// `TextEditor`…) : une application qui ne déclare pas le type de fichier
    /// du rôle (ou dont l'entrée locale l'a perdu) reste proposée.
    pub categories: &'static [&'static str],
    /// Une commande sans entrée `.desktop` s'ouvre dans le terminal.
    pub in_terminal: bool,
    /// Candidats connus en dehors des types de fichiers : (valeur, libellé).
    pub known: &'static [(&'static str, &'static str)],
}

pub const ROLES: &[Role] = &[
    Role {
        id: "browser",
        label: "Navigateur",
        mimes: &[
            "x-scheme-handler/https",
            "x-scheme-handler/http",
            "text/html",
        ],
        categories: &["WebBrowser"],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "terminal",
        label: "Terminal",
        mimes: &[],
        categories: &["TerminalEmulator"],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "files",
        label: "Fichiers",
        mimes: &["inode/directory"],
        categories: &["FileManager"],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "editor",
        label: "Éditeur de texte",
        mimes: &["text/plain"],
        categories: &["TextEditor"],
        in_terminal: true,
        // Éditeurs de code qui ne se déclarent pas `TextEditor`.
        known: &[
            ("antigravity", "Antigravity"),
            ("cursor", "Cursor"),
            ("dev.zed.Zed", "Zed"),
        ],
    },
    Role {
        id: "image",
        label: "Images",
        mimes: &[
            "image/png",
            "image/jpeg",
            "image/gif",
            "image/webp",
            "image/bmp",
            "image/tiff",
            "image/svg+xml",
        ],
        categories: &[],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "video",
        label: "Vidéo",
        mimes: &[
            "video/mp4",
            "video/webm",
            "video/x-matroska",
            "video/quicktime",
            "video/x-msvideo",
            "video/mpeg",
        ],
        categories: &[],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "audio",
        label: "Audio",
        mimes: &[
            "audio/mpeg",
            "audio/flac",
            "audio/ogg",
            "audio/x-wav",
            "audio/mp4",
            "audio/opus",
        ],
        categories: &[],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "pdf",
        label: "PDF",
        mimes: &["application/pdf"],
        categories: &[],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "mail",
        label: "Mail",
        mimes: &["x-scheme-handler/mailto"],
        categories: &["Email"],
        in_terminal: false,
        known: &[],
    },
    Role {
        id: "ai",
        label: "Assistant IA",
        mimes: &[],
        categories: &[],
        in_terminal: true,
        known: &[
            ("claude", "Claude Code"),
            ("codex", "Codex"),
            ("zcode", "ZCode"),
            ("gemini", "Gemini CLI"),
            ("opencode", "opencode"),
            ("aider", "Aider"),
        ],
    },
];

pub fn role(id: &str) -> Option<&'static Role> {
    ROLES.iter().find(|r| r.id == id)
}

/// Commande disponible dans le PATH.
fn in_path(cmd: &str) -> bool {
    launch::executable(cmd.split_whitespace().next().unwrap_or(cmd))
}

/// Une valeur (application ou commande) est installée sur la machine.
pub fn installed(value: &str, apps: &[AppInfo]) -> bool {
    let id = value.trim_end_matches(".desktop");
    match apps.iter().find(|a| a.id.eq_ignore_ascii_case(id)) {
        Some(a) => a.available,
        None => in_path(value),
    }
}

/// Candidats d'un rôle : (valeur, libellé), sans doublon, installés seulement
/// (une entrée `.desktop` dont le programme a disparu n'est pas proposée).
pub fn candidates(r: &Role, apps: &[AppInfo]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let apps: Vec<&AppInfo> = apps.iter().filter(|a| a.available).collect();
    for (value, label) in r.known {
        let desktop = apps.iter().find(|a| a.id.eq_ignore_ascii_case(value));
        if desktop.is_some() || in_path(value) {
            out.push((
                desktop.map_or(value.to_string(), |a| a.id.clone()),
                label.to_string(),
            ));
        }
    }
    for a in apps {
        let fits = r
            .mimes
            .first()
            .is_some_and(|m| a.mime_types.iter().any(|t| t == m))
            || a.categories
                .iter()
                .any(|x| r.categories.contains(&x.as_str()));
        if fits && !out.iter().any(|(v, _)| *v == a.id) {
            out.push((a.id.clone(), a.name.clone()));
        }
    }
    out
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
}

/// Valeur du système pour un rôle : première application de la chaîne de la
/// spécification MIME Applications — `hyprdesk-mimeapps.list` d'abord
/// (MLG-383), puis les fichiers communs —, ou premier terminal de
/// `xdg-terminals.list`.
pub fn system_default(r: &Role) -> Option<String> {
    if r.id == "terminal" {
        let list = std::fs::read_to_string(config_home().join("xdg-terminals.list")).ok()?;
        return list
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| l.trim_end_matches(".desktop").to_string());
    }
    let mime = r.mimes.first()?;
    launch::default_app(mime)
}

/// Pose `value` application du rôle dans `~/.config/hyprdesk-mimeapps.list`
/// ([Default Applications] pour chaque type du rôle) : le fichier du bureau
/// hyprdesk, que la chaîne de la spécification lit avant les communs
/// (MLG-383). Le mimeapps.list commun n'est plus modifié. Rend vrai si le
/// fichier a changé.
fn pose_mimeapps(p: &Path, mimes: &[&str], desktop: &str) -> Result<bool, String> {
    let old = std::fs::read_to_string(p).unwrap_or_default();
    let mut next = old.clone();
    for mime in mimes {
        next = crate::filedialog::ini_set(&next, "Default Applications", mime, Some(desktop));
    }
    if next == old {
        return Ok(false);
    }
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    }
    std::fs::write(p, &next).map_err(|e| format!("{} : {e}", p.display()))?;
    Ok(true)
}

/// « Toujours ouvrir avec » du choix d'application du portail (FDO.8,
/// MLG-388) : `id` devient l'application par défaut du type `mime` dans
/// `~/.config/hyprdesk-mimeapps.list` (jamais le mimeapps.list commun). Une
/// application inconnue n'est pas écrite. Rend vrai si le fichier a changé.
pub fn toujours_ouvrir_avec(mime: &str, id: &str) -> Result<bool, String> {
    let id = id.trim().trim_end_matches(".desktop");
    if launch::find_desktop_file(id).is_none() {
        return Err(crate::tr!("application inconnue : {id}", id = id).to_string());
    }
    let changé = toujours_ouvrir_avec_dans(&launch::mimeapps_hyprdesk(), mime, id)?;
    launch::forget_default_app_icon(mime.trim());
    Ok(changé)
}

/// La même écriture dans le fichier donné (les tests).
pub fn toujours_ouvrir_avec_dans(p: &Path, mime: &str, id: &str) -> Result<bool, String> {
    let mime = mime.trim();
    let id = id.trim().trim_end_matches(".desktop");
    if !mime.contains('/') || id.is_empty() {
        return Ok(false);
    }
    pose_mimeapps(p, &[mime], &format!("{id}.desktop"))
}

/// Rend `value` application du système pour ce rôle (s'il s'agit d'une
/// application installée ; une simple commande ne concerne que hyprdesk) :
/// elle va dans le fichier du bureau hyprdesk (MLG-383).
pub fn apply_system(r: &Role, value: &str) -> Result<bool, String> {
    if launch::find_desktop_file(value).is_none() {
        return Ok(false);
    }
    let desktop = format!("{value}.desktop");
    if r.id == "terminal" {
        let p = config_home().join("xdg-terminals.list");
        let old = std::fs::read_to_string(&p).unwrap_or_default();
        let mut lines = vec![desktop.clone()];
        lines.extend(
            old.lines()
                .filter(|l| l.trim() != desktop && !l.trim().is_empty())
                .map(String::from),
        );
        std::fs::write(&p, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
        return Ok(true);
    }
    if r.mimes.is_empty() {
        return Ok(false);
    }
    pose_mimeapps(&launch::mimeapps_hyprdesk(), r.mimes, &desktop)
}

/// Commande de terminal d'après une valeur du rôle terminal : application
/// installée (son `Exec`), sinon la valeur telle quelle (`foot {cmd}` permis).
pub fn terminal_command(value: &str) -> String {
    launch::find_desktop_file(value)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| launch::parse_desktop_entry(&s, ""))
        .and_then(|e| e.exec.split_whitespace().next().map(String::from))
        .unwrap_or_else(|| value.to_string())
}

/// Commande qui lance l'application d'un rôle, d'après la config ; à défaut
/// de réglage, celle du système.
pub fn command(r: &Role, apps: &BTreeMap<String, String>, terminal: &str) -> Option<String> {
    if r.id == "terminal" {
        let t = apps
            .get("terminal")
            .map_or(terminal.to_string(), |v| terminal_command(v));
        return Some(t.replace(" -e {cmd}", "").replace(" {cmd}", ""));
    }
    let value = if r.id == "files" {
        crate::filemanager::chosen(apps)?
    } else {
        apps.get(r.id).cloned().or_else(|| system_default(r))?
    };
    let kind = if launch::find_desktop_file(&value).is_some() {
        IconKind::App(value)
    } else {
        IconKind::Exec {
            cmd: value,
            terminal: r.in_terminal,
        }
    };
    let def = IconDef {
        origin: Default::default(),
        sel: Selector::default(),
        id: r.id.into(),
        label: None,
        kind,
        icon: None,
        pos: None,
    };
    let c = launch::resolve(&def, None, 16, terminal).command;
    (!c.is_empty()).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_puis_lit_les_applications_par_defaut() {
        // L'écriture : chaque type du rôle dans [Default Applications], le
        // reste du fichier gardé, rejoué sans effet.
        let base = std::env::temp_dir().join(format!("hyprdesk-mimeapps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let p = base.join("hyprdesk-mimeapps.list");
        assert!(
            pose_mimeapps(
                &p,
                &["x-scheme-handler/https", "text/html"],
                "brave-browser.desktop"
            )
            .unwrap()
        );
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "[Default Applications]\nx-scheme-handler/https=brave-browser.desktop\ntext/html=brave-browser.desktop\n"
        );
        assert!(
            !pose_mimeapps(
                &p,
                &["x-scheme-handler/https", "text/html"],
                "brave-browser.desktop"
            )
            .unwrap()
        );
        // Une autre application remplace les deux lignes, rien d'autre.
        pose_mimeapps(&p, &["text/html"], "firefox.desktop").unwrap();
        let texte = std::fs::read_to_string(&p).unwrap();
        assert!(texte.contains("x-scheme-handler/https=brave-browser.desktop"));
        assert!(texte.contains("text/html=firefox.desktop"));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// « Toujours ouvrir avec » (MLG-388) : une ligne du type, l'autre type
    /// gardé, `.desktop` ajouté une fois, rejoué sans effet ; type ou
    /// application vides : rien.
    #[test]
    fn toujours_ouvrir_avec_écrit_le_type() {
        let base = std::env::temp_dir().join(format!("hyprdesk-toujours-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let p = base.join("hyprdesk-mimeapps.list");
        pose_mimeapps(&p, &["text/html"], "firefox.desktop").unwrap();
        assert!(toujours_ouvrir_avec_dans(&p, "image/png", "gimp.desktop").unwrap());
        assert!(!toujours_ouvrir_avec_dans(&p, "image/png", "gimp").unwrap());
        let texte = std::fs::read_to_string(&p).unwrap();
        assert!(texte.contains("text/html=firefox.desktop"));
        assert!(texte.contains("image/png=gimp.desktop\n"));
        assert!(!texte.contains(".desktop.desktop"));
        assert!(!toujours_ouvrir_avec_dans(&p, "", "gimp").unwrap());
        assert!(!toujours_ouvrir_avec_dans(&p, "image/png", " ").unwrap());
        let _ = std::fs::remove_dir_all(&base);
    }

    fn app(id: &str, mimes: &[&str], cats: &[&str]) -> AppInfo {
        AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: id.into(),
            icon: None,
            wm_class: None,
            mime_types: mimes.iter().map(|s| s.to_string()).collect(),
            categories: cats.iter().map(|s| s.to_string()).collect(),
            available: true,
        }
    }

    #[test]
    fn candidats_par_role() {
        let apps = vec![
            app(
                "brave-browser",
                &["x-scheme-handler/https", "text/html"],
                &["WebBrowser"],
            ),
            app("mpv", &["video/mp4", "audio/mpeg"], &[]),
            app("kitty", &[], &["System", "TerminalEmulator"]),
            app("zcode", &[], &["Development"]),
        ];
        let ids = |r: &str| -> Vec<String> {
            candidates(role(r).unwrap(), &apps)
                .into_iter()
                .map(|c| c.0)
                .collect()
        };
        assert_eq!(ids("browser"), ["brave-browser"]);
        assert_eq!(ids("video"), ["mpv"]);
        assert_eq!(ids("audio"), ["mpv"]);
        assert_eq!(ids("terminal"), ["kitty"]);
        assert!(
            ids("ai").contains(&"zcode".to_string()),
            "application IA installée"
        );
        let mut seen: Vec<&str> = ROLES.iter().map(|r| r.id).collect();
        seen.dedup();
        assert_eq!(seen.len(), ROLES.len());
        // Reconnus à leur catégorie, sans le type de fichier du rôle.
        let apps = vec![
            app("brave-browser", &[], &["Network", "WebBrowser"]),
            app(
                "com.microsoft.VSCode",
                &["application/x-code-workspace"],
                &["TextEditor", "IDE"],
            ),
            app("antigravity", &[], &["Development"]),
            AppInfo {
                generic_name: None,
                keywords: Vec::new(),
                program: None,
                available: false,
                ..app(
                    "microsoft-edge",
                    &["x-scheme-handler/https"],
                    &["WebBrowser"],
                )
            },
        ];
        let ids = |r: &str| -> Vec<String> {
            candidates(role(r).unwrap(), &apps)
                .into_iter()
                .map(|c| c.0)
                .collect()
        };
        assert_eq!(
            ids("browser"),
            ["brave-browser"],
            "pas d'application désinstallée"
        );
        assert_eq!(ids("editor"), ["antigravity", "com.microsoft.VSCode"]);
    }

    #[test]
    fn commande_du_terminal_et_d_une_commande_ia() {
        let mut apps = BTreeMap::new();
        assert_eq!(
            command(role("terminal").unwrap(), &apps, "foot {cmd}").as_deref(),
            Some("foot")
        );
        apps.insert("ai".to_string(), "claude-hyprdesk-test".to_string());
        // Pas d'entrée .desktop : la commande s'ouvre dans le terminal.
        assert_eq!(
            command(role("ai").unwrap(), &apps, "kitty").as_deref(),
            Some("kitty -e claude-hyprdesk-test")
        );
    }
}
