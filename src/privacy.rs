//! Confidentialité et sécurité (MLG-484) : ce que Réglages → Confidentialité
//! et sécurité lit et règle, aligné sur freedesktop.
//!
//! - **Verrous globaux** : caméra, micro et localisation coupés pour toutes
//!   les applications. Le portail Lockdown (`org.freedesktop.impl.portal.
//!   Lockdown`, servi par xdg-desktop-portal-gtk) les lit dans GSettings
//!   (`org.gnome.desktop.privacy disable-camera`, `disable-microphone`,
//!   `org.gnome.system.location enabled`) ; le portail refuse alors la
//!   demande sans la montrer.
//! - **Fichiers récents** : la liste partagée de la spec Desktop Bookmark
//!   (`$XDG_DATA_HOME/recently-used.xbel`), que GTK tient d'après
//!   `remember-recent-files` et `recent-files-max-age`.
//! - **Corbeille** : la corbeille de la spec Trash (`$XDG_DATA_HOME/Trash`),
//!   vidée de ce qui y est depuis plus de `old-files-age` jours quand
//!   `remove-old-trash-files` est posé — ce que fait gsd-housekeeping sous
//!   GNOME, fait ici par le démon ([`purge_trash`]).
//! - **État de sécurité** : chiffrement du disque (dm-crypt, `lsblk`),
//!   pare-feu (unités systemd), Secure Boot (variable EFI).

use std::path::{Path, PathBuf};

pub const PRIVACY: &str = "org.gnome.desktop.privacy";
pub const LOCATION: &str = "org.gnome.system.location";

/// Un verrou global : identifiant, libellé, schéma, clé, et si la clé dit
/// « coupé » (`disable-…`) plutôt que « permis » (`enabled`).
pub struct Lock {
    pub id: &'static str,
    pub label: &'static str,
    pub schema: &'static str,
    pub key: &'static str,
    pub inverted: bool,
}

pub const LOCKS: [Lock; 3] = [
    Lock {
        id: "camera",
        label: "Caméra",
        schema: PRIVACY,
        key: "disable-camera",
        inverted: true,
    },
    Lock {
        id: "microphone",
        label: "Micro",
        schema: PRIVACY,
        key: "disable-microphone",
        inverted: true,
    },
    Lock {
        id: "location",
        label: "Localisation",
        schema: LOCATION,
        key: "enabled",
        inverted: false,
    },
];

impl Lock {
    /// Les applications peuvent le demander (`None` : clé illisible).
    pub fn allowed(&self) -> Option<bool> {
        crate::gsettings::get_bool(self.schema, self.key).map(|v| v != self.inverted)
    }

    pub fn set_allowed(&self, allowed: bool) -> Result<(), String> {
        crate::gsettings::set(
            self.schema,
            self.key,
            &(allowed != self.inverted).to_string(),
        )
    }
}

pub fn lock(id: &str) -> Option<&'static Lock> {
    LOCKS.iter().find(|l| l.id == id)
}

/// `$XDG_DATA_HOME`, sinon `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

pub fn recent_path() -> Option<PathBuf> {
    data_home().map(|d| d.join("recently-used.xbel"))
}

pub fn trash_dir() -> Option<PathBuf> {
    data_home().map(|d| d.join("Trash"))
}

/// Une liste de fichiers récents vide, au format de GTK.
pub const EMPTY_XBEL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\"\n      xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n      xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n>\n</xbel>\n";

/// Le nombre d'entrées d'une liste de fichiers récents.
pub fn count_bookmarks(xbel: &str) -> usize {
    xbel.matches("<bookmark ").count()
}

/// Les réglages et l'état de l'historique et de la corbeille.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    pub remember_recent: Option<bool>,
    /// Jours gardés (-1 : toujours).
    pub recent_max_age: Option<i64>,
    pub recent_count: usize,
    pub trash_auto: Option<bool>,
    pub trash_age: Option<i64>,
    pub trash_items: usize,
    pub trash_bytes: u64,
}

/// Lit l'historique (bloquant).
pub fn history() -> History {
    let recent = recent_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| count_bookmarks(&s))
        .unwrap_or(0);
    let (items, bytes) = trash_dir().map(|d| trash_usage(&d)).unwrap_or((0, 0));
    History {
        remember_recent: crate::gsettings::get_bool(PRIVACY, "remember-recent-files"),
        recent_max_age: crate::gsettings::get_int(PRIVACY, "recent-files-max-age"),
        recent_count: recent,
        trash_auto: crate::gsettings::get_bool(PRIVACY, "remove-old-trash-files"),
        trash_age: crate::gsettings::get_int(PRIVACY, "old-files-age"),
        trash_items: items,
        trash_bytes: bytes,
    }
}

/// Vide la liste des fichiers récents (pour toutes les applications qui la
/// partagent). Rien à vider : rien n'est écrit.
pub fn clear_recent() -> Result<(), String> {
    let Some(p) = recent_path() else {
        return Err("XDG_DATA_HOME".into());
    };
    if !p.exists() {
        return Ok(());
    }
    std::fs::write(&p, EMPTY_XBEL).map_err(|e| format!("{} : {e}", p.display()))
}

/// Taille d'un fichier ou d'un dossier (liens non suivis).
fn size_of(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return 0;
    };
    if !m.is_dir() {
        return m.len();
    }
    std::fs::read_dir(p)
        .map(|rd| rd.flatten().map(|e| size_of(&e.path())).sum())
        .unwrap_or(0)
}

/// Éléments et octets de la corbeille.
pub fn trash_usage(trash: &Path) -> (usize, u64) {
    let Ok(rd) = std::fs::read_dir(trash.join("files")) else {
        return (0, 0);
    };
    rd.flatten()
        .fold((0, 0), |(n, b), e| (n + 1, b + size_of(&e.path())))
}

/// La date de mise à la corbeille d'un `.trashinfo` (`DeletionDate=`, heure
/// locale sans fuseau, spec Trash 1.0).
pub fn deletion_date(info: &str) -> Option<chrono::NaiveDateTime> {
    let v = info
        .lines()
        .find_map(|l| l.trim().strip_prefix("DeletionDate="))?;
    chrono::NaiveDateTime::parse_from_str(v.trim(), "%Y-%m-%dT%H:%M:%S").ok()
}

/// Les éléments de la corbeille mis là avant `before` : noms dans `files/`.
pub fn expired(trash: &Path, before: chrono::NaiveDateTime) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(trash.join("info")) else {
        return Vec::new();
    };
    let mut v: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let item = name.strip_suffix(".trashinfo")?.to_string();
            let info = std::fs::read_to_string(e.path()).ok()?;
            (deletion_date(&info)? < before).then_some(item)
        })
        .collect();
    v.sort();
    v
}

/// Vide de la corbeille ce qui y est depuis plus de `days` jours : le
/// fichier (ou dossier) de `files/`, son `.trashinfo`, et sa ligne du cache
/// `directorysizes`. Rend le nombre d'éléments retirés.
pub fn purge_trash(trash: &Path, days: i64, now: chrono::NaiveDateTime) -> usize {
    let before = now - chrono::Duration::days(days.max(1));
    let items = expired(trash, before);
    let mut gone = Vec::new();
    for item in &items {
        // Un nom venu du disque, sans séparateur : jamais hors de la corbeille.
        if item.contains('/') || item == ".." || item == "." || item.is_empty() {
            continue;
        }
        let f = trash.join("files").join(item);
        let removed = match std::fs::symlink_metadata(&f) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&f).is_ok(),
            Ok(_) => std::fs::remove_file(&f).is_ok(),
            // Déjà parti : l'info orpheline s'en va aussi.
            Err(_) => true,
        };
        if removed {
            let _ = std::fs::remove_file(trash.join("info").join(format!("{item}.trashinfo")));
            gone.push(item.clone());
        }
    }
    if !gone.is_empty() {
        let sizes = trash.join("directorysizes");
        if let Ok(s) = std::fs::read_to_string(&sizes) {
            let kept: String = s
                .lines()
                .filter(|l| {
                    let name = l.splitn(3, ' ').nth(2).unwrap_or("");
                    !gone.iter().any(|g| percent_encode(g) == name || g == name)
                })
                .map(|l| format!("{l}\n"))
                .collect();
            let _ = std::fs::write(&sizes, kept);
        }
    }
    gone.len()
}

/// Encodage des noms du cache `directorysizes` (spec Trash : comme une URL).
fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Le ménage du démon : la corbeille, si le réglage le demande (bloquant).
pub fn housekeeping() -> usize {
    if crate::gsettings::get_bool(PRIVACY, "remove-old-trash-files") != Some(true) {
        return 0;
    }
    let days = crate::gsettings::get_int(PRIVACY, "old-files-age").unwrap_or(30);
    let Some(trash) = trash_dir() else {
        return 0;
    };
    purge_trash(&trash, days, chrono::Local::now().naive_local())
}

/// Un point de l'état de sécurité.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// En place, avec ce qui le tient.
    On(String),
    Off,
    /// Inconnu (pas d'EFI, `lsblk` absent…).
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Security {
    pub disk: Check,
    pub firewall: Check,
    pub secure_boot: Check,
}

/// Le chiffrement du système de fichiers monté sur `/` : un ancêtre de type
/// `crypt` dans l'arbre de `lsblk -J`.
pub fn root_encrypted(lsblk_json: &str) -> Option<bool> {
    fn walk(v: &serde_json::Value, crypt: bool) -> Option<bool> {
        let crypt = crypt || v.get("type").and_then(|t| t.as_str()) == Some("crypt");
        let mounted = v
            .get("mountpoints")
            .and_then(|m| m.as_array())
            .is_some_and(|m| m.iter().any(|p| p.as_str() == Some("/")));
        if mounted {
            return Some(crypt);
        }
        v.get("children")?
            .as_array()?
            .iter()
            .find_map(|c| walk(c, crypt))
    }
    let v: serde_json::Value = serde_json::from_str(lsblk_json).ok()?;
    v.get("blockdevices")?
        .as_array()?
        .iter()
        .find_map(|d| walk(d, false))
}

/// Secure Boot d'après la variable EFI (4 octets d'attributs, puis la
/// valeur).
pub fn secure_boot(bytes: &[u8]) -> Option<bool> {
    bytes.get(4).map(|b| *b == 1)
}

const SECURE_BOOT_VAR: &str =
    "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";

/// Pare-feux connus, par leur unité systemd.
pub const FIREWALLS: [(&str, &str); 4] = [
    ("firewalld.service", "firewalld"),
    ("ufw.service", "ufw"),
    ("nftables.service", "nftables"),
    ("iptables.service", "iptables"),
];

/// Lit l'état de sécurité (bloquant : `lsblk`, `systemctl`).
pub fn security() -> Security {
    let disk = std::process::Command::new("lsblk")
        .args(["-J", "-o", "NAME,TYPE,MOUNTPOINTS"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| root_encrypted(&String::from_utf8_lossy(&o.stdout)));
    let disk = match disk {
        Some(true) => Check::On("dm-crypt".into()),
        Some(false) => Check::Off,
        None => Check::Unknown,
    };
    let firewall = FIREWALLS
        .iter()
        .find(|(unit, _)| {
            std::process::Command::new("systemctl")
                .args(["is-active", "--quiet", unit])
                .status()
                .is_ok_and(|s| s.success())
        })
        .map(|(_, name)| Check::On(name.to_string()))
        .unwrap_or(Check::Off);
    let secure_boot = if Path::new("/sys/firmware/efi").exists() {
        match std::fs::read(SECURE_BOOT_VAR)
            .ok()
            .and_then(|b| secure_boot(&b))
        {
            Some(true) => Check::On("UEFI".into()),
            Some(false) => Check::Off,
            None => Check::Unknown,
        }
    } else {
        Check::Unknown
    };
    Security {
        disk,
        firewall,
        secure_boot,
    }
}

/// Le contrôle des captures que Hyprland applique en ce moment
/// (`ecosystem:enforce_permissions`, lu à son démarrage seulement) ; `None`
/// hors de Hyprland.
pub fn capture_control_live() -> Option<bool> {
    hyprpanel_core::ipc::query_json("getoption ecosystem:enforce_permissions")
        .ok()?
        .get("bool")?
        .as_bool()
}

/// Le programme d'une règle de permission de Hyprland (regex d'un chemin) :
/// son dernier élément, sans la syntaxe des regex (`/usr/(bin|local/bin)/grim`
/// → `grim`, `…/hyprdesk(-[a-z]+)?` → `hyprdesk`).
pub fn rule_program(target: &str) -> String {
    let last = target.rsplit('/').next().unwrap_or(target);
    let name: String = last
        .split(['(', '[', '?', '*', '+', '|', '$'])
        .next()
        .unwrap_or_default()
        .replace('\\', "");
    if name.chars().all(|c| c == '.') {
        target.to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programme_d_une_regle() {
        assert_eq!(rule_program("/usr/(bin|local/bin)/grim"), "grim");
        assert_eq!(
            rule_program("/usr/(lib|libexec|lib64)/xdg-desktop-portal-hyprland"),
            "xdg-desktop-portal-hyprland"
        );
        assert_eq!(
            rule_program(r"/home/j\.doe/\.local/bin/hyprdesk(-[a-z]+)?"),
            "hyprdesk"
        );
        assert_eq!(rule_program("obs"), "obs");
        assert_eq!(rule_program(".*"), ".*");
    }

    #[test]
    fn chiffrement_de_la_racine() {
        let clair = r#"{"blockdevices":[{"name":"nvme0n1","type":"disk","mountpoints":[null],
            "children":[{"name":"p1","type":"part","mountpoints":["/boot"]},
                        {"name":"p2","type":"part","mountpoints":["/"]}]}]}"#;
        assert_eq!(root_encrypted(clair), Some(false));
        let chiffré = r#"{"blockdevices":[{"name":"nvme0n1","type":"disk","mountpoints":[null],
            "children":[{"name":"p2","type":"part","mountpoints":[null],
              "children":[{"name":"root","type":"crypt","mountpoints":["/","/home"]}]}]}]}"#;
        assert_eq!(root_encrypted(chiffré), Some(true));
        assert_eq!(root_encrypted(r#"{"blockdevices":[]}"#), None);
    }

    #[test]
    fn secure_boot_lu() {
        assert_eq!(secure_boot(&[6, 0, 0, 0, 1]), Some(true));
        assert_eq!(secure_boot(&[6, 0, 0, 0, 0]), Some(false));
        assert_eq!(secure_boot(&[6]), None);
    }

    #[test]
    fn recents() {
        assert_eq!(count_bookmarks(EMPTY_XBEL), 0);
        let x = "<xbel><bookmark href=\"a\"/><bookmark href=\"b\"></bookmark></xbel>";
        assert_eq!(count_bookmarks(x), 2);
    }

    #[test]
    fn corbeille_videe_de_ce_qui_est_ancien() {
        let t = std::env::temp_dir().join(format!("hyprdesk-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(t.join("files/vieux dossier")).unwrap();
        std::fs::create_dir_all(t.join("info")).unwrap();
        std::fs::write(t.join("files/vieux dossier/a"), "x").unwrap();
        std::fs::write(t.join("files/récent.txt"), "y").unwrap();
        let info = |d: &str| format!("[Trash Info]\nPath=/home/x/f\nDeletionDate={d}\n");
        std::fs::write(
            t.join("info/vieux dossier.trashinfo"),
            info("2026-10-01T10:00:00"),
        )
        .unwrap();
        std::fs::write(
            t.join("info/récent.txt.trashinfo"),
            info("2026-11-30T10:00:00"),
        )
        .unwrap();
        std::fs::write(
            t.join("directorysizes"),
            "1 1700000000 vieux%20dossier\n1 1700000000 autre\n",
        )
        .unwrap();
        assert_eq!(trash_usage(&t), (2, 2));
        let now = chrono::NaiveDateTime::parse_from_str("2026-12-01T12:00:00", "%Y-%m-%dT%H:%M:%S")
            .unwrap();
        assert_eq!(purge_trash(&t, 30, now), 1);
        assert!(!t.join("files/vieux dossier").exists());
        assert!(!t.join("info/vieux dossier.trashinfo").exists());
        assert!(t.join("files/récent.txt").exists());
        assert_eq!(
            std::fs::read_to_string(t.join("directorysizes")).unwrap(),
            "1 1700000000 autre\n"
        );
        let _ = std::fs::remove_dir_all(&t);
    }
}
