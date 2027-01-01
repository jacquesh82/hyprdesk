//! Détection du système (spécification §6.2), en lecture seule.
//!
//! `/etc/os-release` est un indice, pas une preuve : ce qui compte, ce sont
//! les exécutables présents, leur version et une opération non destructive
//! par famille. Rien n'est installé implicitement ; un outil absent est
//! expliqué, pas masqué. Les capacités annoncées sont celles que les outils
//! présents permettent : une mutation n'est possible qu'avec l'élévation
//! (`pkexec` et la famille « packages » de `hyprdesk-helper`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::capacites::{Capabilities, Capability};
use crate::commande::{executer, trouver};
use crate::langue::{t, tf};
use crate::modele::BackendId;

const DELAI: Duration = Duration::from_secs(5);

/// Emplacements du helper privilégié (paquet, puis install.sh).
pub const HELPERS: [&str; 2] = ["/usr/bin/hyprdesk-helper", "/usr/local/bin/hyprdesk-helper"];

/// Famille du helper qui porte les transactions de paquets.
pub const FAMILLE_PAQUETS: &str = "packages";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsRelease {
    pub id: Option<String>,
    pub id_like: Vec<String>,
    pub name: Option<String>,
    pub version_id: Option<String>,
    pub variant_id: Option<String>,
}

impl OsRelease {
    /// Lit le format clé=valeur (valeurs éventuellement entre guillemets).
    pub fn analyser(texte: &str) -> Self {
        let mut o = Self::default();
        for l in texte.lines() {
            let Some((k, v)) = l.trim().split_once('=') else {
                continue;
            };
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
            match k {
                "ID" => o.id = Some(v),
                "ID_LIKE" => o.id_like = v.split_whitespace().map(str::to_string).collect(),
                "NAME" => o.name = Some(v),
                "VERSION_ID" => o.version_id = Some(v),
                "VARIANT_ID" => o.variant_id = Some(v),
                _ => {}
            }
        }
        o
    }

    /// `/etc/os-release`, sinon `/usr/lib/os-release`.
    pub fn lire() -> Option<Self> {
        ["/etc/os-release", "/usr/lib/os-release"]
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .map(|t| Self::analyser(&t))
    }

    /// Famille Arch d'après l'indice (ID ou ID_LIKE).
    pub fn indice_arch(&self) -> bool {
        self.id.as_deref() == Some("arch") || self.id_like.iter().any(|i| i == "arch")
    }
}

/// Système de fichiers en lecture seule (systèmes immuables).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mutabilite {
    pub immuable: bool,
    pub raison: Option<String>,
}

/// `/run/ostree-booted`, ou `/usr` (à défaut `/`) monté en lecture seule.
pub fn mutabilite(ostree: bool, mountinfo: &str) -> Mutabilite {
    if ostree {
        return Mutabilite {
            immuable: true,
            raison: Some("ostree".into()),
        };
    }
    let options = |point: &str| {
        mountinfo
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                (f.get(4) == Some(&point)).then(|| f.get(5).copied().unwrap_or(""))
            })
            .next_back()
            .map(|o| o.split(',').any(|x| x == "ro"))
    };
    match options("/usr").or_else(|| options("/")) {
        Some(true) => Mutabilite {
            immuable: true,
            raison: Some("/usr ro".into()),
        },
        _ => Mutabilite {
            immuable: false,
            raison: None,
        },
    }
}

/// Élévation disponible pour les mutations système.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elevation {
    pub pkexec: Option<PathBuf>,
    pub helper: Option<PathBuf>,
    pub helper_version: Option<String>,
    /// Familles de verbes annoncées par le helper (`verbs`).
    pub familles: Vec<String>,
}

impl Elevation {
    /// Transactions de paquets possibles par le helper.
    pub fn paquets(&self) -> bool {
        self.pkexec.is_some() && self.familles.iter().any(|f| f == FAMILLE_PAQUETS)
    }

    fn detecter() -> Self {
        let pkexec = trouver("pkexec");
        let helper = HELPERS.iter().map(PathBuf::from).find(|p| p.is_file());
        let mut e = Self {
            pkexec,
            helper: helper.clone(),
            ..Self::default()
        };
        if let Some(h) = helper {
            // Lecture sans droits : le helper ne demande pkexec que pour un verbe.
            if let Ok(s) = executer(&h, &["--version"], DELAI) {
                e.helper_version = s.stdout.split_whitespace().nth(1).map(str::to_string);
            }
            if let Ok(s) = executer(&h, &["verbs"], DELAI) {
                e.familles = analyser_familles(&s.stdout);
            }
        }
        e
    }
}

/// Sortie de `hyprdesk-helper verbs` : `protocol N` puis une famille par ligne.
pub fn analyser_familles(sortie: &str) -> Vec<String> {
    sortie
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("protocol"))
        .map(str::to_string)
        .collect()
}

/// Ce qu'on sait d'une famille de back-end sur la machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Famille {
    pub id: BackendId,
    /// Exécutable principal trouvé.
    pub chemin: Option<PathBuf>,
    pub version: Option<String>,
    /// Résultat de l'opération non destructive (ou ce qui l'a empêchée).
    pub sonde: Result<String, String>,
    /// Outils annexes présents (`checkupdates`, `fusermount3`…).
    pub annexes: Vec<String>,
    /// Ce que les outils présents permettent.
    pub capacites: Capabilities,
}

impl Famille {
    pub fn presente(&self) -> bool {
        self.sonde.is_ok()
    }
}

/// `pacman --version` : « Pacman v7.1.0 - libalpm v16.0.1 » au milieu du dessin.
pub fn version_pacman(sortie: &str) -> Option<String> {
    let i = sortie.find("Pacman v")?;
    sortie[i + "Pacman v".len()..]
        .split_whitespace()
        .next()
        .map(str::to_string)
}

/// `flatpak --version` : « Flatpak 1.18.6 ».
pub fn version_flatpak(sortie: &str) -> Option<String> {
    sortie
        .trim()
        .strip_prefix("Flatpak ")
        .map(|v| v.trim().to_string())
}

/// `flatpak remotes --columns=name,options` : nom et installation.
pub fn analyser_remotes(sortie: &str) -> Vec<(String, String)> {
    sortie
        .lines()
        .filter_map(|l| {
            let mut c = l.split('\t');
            let nom = c.next()?.trim();
            (!nom.is_empty()).then(|| (nom.to_string(), c.next().unwrap_or("").trim().to_string()))
        })
        .collect()
}

fn pacman(elevation: &Elevation) -> Famille {
    let chemin = trouver("pacman");
    let mut f = Famille {
        id: BackendId::Pacman,
        chemin: chemin.clone(),
        version: None,
        sonde: Err(t("pacman introuvable dans le PATH").into()),
        annexes: Vec::new(),
        capacites: Capabilities::aucune(),
    };
    let Some(pacman) = chemin else {
        return f;
    };
    if let Ok(s) = executer(&pacman, &["--version"], DELAI) {
        f.version = version_pacman(&s.stdout);
    }
    for annexe in ["pacman-conf", "vercmp", "checkupdates"] {
        if trouver(annexe).is_some() {
            f.annexes.push(annexe.into());
        }
    }
    f.sonde = match trouver("pacman-conf") {
        Some(conf) => match executer(&conf, &["--repo-list"], DELAI) {
            Ok(s) if s.ok() => {
                let depots: Vec<&str> = s.stdout.lines().filter(|l| !l.is_empty()).collect();
                Ok(tf("dépôts : {}", &[&depots.join(", ")]))
            }
            Ok(s) => Err(s.stderr.trim().to_string()),
            Err(e) => Err(e),
        },
        None => Err(t("pacman-conf introuvable : dépôts illisibles").into()),
    };
    if Path::new("/var/lib/pacman/db.lck").exists()
        && let Ok(s) = &mut f.sonde
    {
        s.push_str(" — ");
        s.push_str(t("base verrouillée par une autre transaction"));
    }
    let mut c = Capabilities::de(&[Capability::Search, Capability::Inventory, Capability::Plan]);
    if f.annexes.iter().any(|a| a == "checkupdates") {
        // Bases synchronisées à part : jamais de `-Sy` seul sur le système.
        c = c.avec(Capability::Updates).avec(Capability::Refresh);
    }
    if elevation.paquets() {
        for k in [
            Capability::Install,
            Capability::Remove,
            Capability::FullUpgrade,
            Capability::SystemScope,
        ] {
            c = c.avec(k);
        }
    }
    f.capacites = c;
    f
}

fn flatpak() -> Famille {
    let chemin = trouver("flatpak");
    let mut f = Famille {
        id: BackendId::Flatpak,
        chemin: chemin.clone(),
        version: None,
        sonde: Err(t("flatpak introuvable dans le PATH").into()),
        annexes: Vec::new(),
        capacites: Capabilities::aucune(),
    };
    let Some(flatpak) = chemin else {
        return f;
    };
    if let Ok(s) = executer(&flatpak, &["--version"], DELAI) {
        f.version = version_flatpak(&s.stdout);
    }
    // Sans installation utilisateur, `flatpak remotes` la créerait (dépôt
    // OSTree vide) : on ne lit alors que l'installation système.
    let mut args = vec!["remotes", "--columns=name,options"];
    if !installation_utilisateur_flatpak() {
        args.push("--system");
    }
    f.sonde = match executer(&flatpak, &args, DELAI) {
        Ok(s) if s.ok() => {
            let remotes: Vec<String> = analyser_remotes(&s.stdout)
                .into_iter()
                .map(|(n, o)| {
                    if o.is_empty() {
                        n
                    } else {
                        format!("{n} ({o})")
                    }
                })
                .collect();
            Ok(if remotes.is_empty() {
                t("aucun dépôt configuré").to_string()
            } else {
                tf("dépôts : {}", &[&remotes.join(", ")])
            })
        }
        Ok(s) => Err(s.stderr.trim().to_string()),
        Err(e) => Err(e),
    };
    // Flatpak a sa propre élévation (polkit de flatpak-system-helper) pour
    // l'installation système ; l'utilisateur n'en a pas besoin.
    f.capacites = Capabilities::de(&[
        Capability::Search,
        Capability::Inventory,
        Capability::Updates,
        Capability::Refresh,
        Capability::Install,
        Capability::Remove,
        Capability::Permissions,
        Capability::Launch,
        Capability::UserScope,
        Capability::SystemScope,
        Capability::Repositories,
    ]);
    f
}

/// Installation Flatpak de l'utilisateur déjà créée (`FLATPAK_USER_DIR`,
/// sinon `$XDG_DATA_HOME/flatpak`).
fn installation_utilisateur_flatpak() -> bool {
    let var = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    var("FLATPAK_USER_DIR")
        .or_else(|| var("XDG_DATA_HOME").map(|d| d.join("flatpak")))
        .or_else(|| var("HOME").map(|h| h.join(".local/share/flatpak")))
        .is_some_and(|d| d.join("repo").is_dir())
}

fn appimage(dossier: &Path) -> Famille {
    let fuse: Vec<String> = ["fusermount3", "fusermount"]
        .into_iter()
        .filter(|n| trouver(n).is_some())
        .map(str::to_string)
        .collect();
    let mut capacites = Capabilities::de(&[
        Capability::Install,
        Capability::Remove,
        Capability::Inventory,
        Capability::UserScope,
    ]);
    // Sans FUSE, une AppImage ne se monte pas : elle s'installe mais ne se
    // lance pas (sauf extraction, non gérée).
    if !fuse.is_empty() && Path::new("/dev/fuse").exists() {
        capacites = capacites.avec(Capability::Launch);
    }
    Famille {
        id: BackendId::AppImage,
        chemin: None,
        version: None,
        sonde: Ok(tf("dossier géré : {}", &[&dossier.display()])),
        annexes: fuse,
        capacites,
    }
}

/// Tout ce que HyprStore sait de la machine avant de proposer quoi que ce
/// soit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detection {
    pub os: Option<OsRelease>,
    pub arch: String,
    pub mutabilite: Mutabilite,
    pub elevation: Elevation,
    pub familles: Vec<Famille>,
}

impl Detection {
    /// Lit la machine (quelques commandes en lecture, chacune bornée).
    pub fn lancer(chemins: &crate::chemins::Chemins) -> Self {
        let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let elevation = Elevation::detecter();
        Self {
            os: OsRelease::lire(),
            arch: std::env::consts::ARCH.to_string(),
            mutabilite: mutabilite(Path::new("/run/ostree-booted").exists(), &mountinfo),
            familles: vec![
                pacman(&elevation),
                flatpak(),
                appimage(&chemins.appimages()),
            ],
            elevation,
        }
    }

    pub fn famille(&self, id: BackendId) -> Option<&Famille> {
        self.familles.iter().find(|f| f.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release() {
        let o = OsRelease::analyser(
            "NAME=\"EndeavourOS\"\nID=endeavouros\nID_LIKE=\"arch\"\n# x\nVERSION_ID='2026'\nBUILD_ID=rolling\n",
        );
        assert_eq!(o.id.as_deref(), Some("endeavouros"));
        assert_eq!(o.id_like, vec!["arch"]);
        assert_eq!(o.name.as_deref(), Some("EndeavourOS"));
        assert_eq!(o.version_id.as_deref(), Some("2026"));
        assert!(o.indice_arch());
        assert!(!OsRelease::analyser("ID=debian\nID_LIKE=\"\"").indice_arch());
    }

    #[test]
    fn versions() {
        let pacman = " .--.                  Pacman v7.1.0 - libalpm v16.0.1\n/ _.-' .-.  .-.  .-.   Copyright";
        assert_eq!(version_pacman(pacman).as_deref(), Some("7.1.0"));
        assert_eq!(version_pacman("rien"), None);
        assert_eq!(
            version_flatpak("Flatpak 1.18.6\n").as_deref(),
            Some("1.18.6")
        );
        assert_eq!(version_flatpak("autre"), None);
    }

    #[test]
    fn remotes_et_familles_du_helper() {
        assert_eq!(
            analyser_remotes("flathub\tsystem\nperso\tuser,disabled\n\n"),
            vec![
                ("flathub".into(), "system".into()),
                ("perso".into(), "user,disabled".into())
            ]
        );
        assert_eq!(
            analyser_familles("protocol 1\nprinter\npackages\n"),
            vec!["printer", "packages"]
        );
        let mut e = Elevation {
            pkexec: Some("/usr/bin/pkexec".into()),
            familles: vec!["printer".into()],
            ..Elevation::default()
        };
        assert!(!e.paquets(), "pas de famille packages : pas de mutation");
        e.familles.push(FAMILLE_PAQUETS.into());
        assert!(e.paquets());
        e.pkexec = None;
        assert!(!e.paquets());
    }

    #[test]
    fn systemes_immuables() {
        let rw = "22 1 0:21 / / rw,relatime shared:1 - btrfs /dev/x rw\n";
        assert!(!mutabilite(false, rw).immuable);
        assert!(mutabilite(true, rw).immuable);
        let usr_ro = format!("{rw}30 22 0:30 / /usr ro,relatime - ext4 /dev/y ro\n");
        assert!(mutabilite(false, &usr_ro).immuable);
        let racine_ro = "22 1 0:21 / / ro,relatime - ext4 /dev/x ro\n";
        assert!(mutabilite(false, racine_ro).immuable);
        assert!(!mutabilite(false, "").immuable);
    }

    /// Sur le poste : la détection ne modifie rien et dit tout ce qu'elle
    /// trouve (pacman et flatpak sur Arch, sinon leur absence expliquée).
    #[test]
    fn detection_reelle_en_lecture() {
        let d = tempfile::tempdir().unwrap();
        let ch = crate::chemins::Chemins::sous(d.path());
        let det = Detection::lancer(&ch);
        assert_eq!(det.familles.len(), 3);
        for f in &det.familles {
            match &f.sonde {
                Ok(s) | Err(s) => assert!(!s.is_empty(), "{:?} sans explication", f.id),
            }
            if f.chemin.is_none() && f.id != BackendId::AppImage {
                assert!(f.sonde.is_err(), "{:?} absent mais présenté", f.id);
            }
        }
        assert!(!det.arch.is_empty());
        assert_eq!(
            std::fs::read_dir(d.path()).unwrap().count(),
            0,
            "la détection n'écrit rien"
        );
    }
}
