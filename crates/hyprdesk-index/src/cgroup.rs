//! Plafonds du cgroup du démon d'index (MLG-522).
//!
//! nice, ioprio et le rythme du parcours ([`crate::ressources`]) ne règlent
//! qu'une priorité : sur un gros home, le démon en profil `minimal` tournait
//! encore à 40 % d'un cœur pendant un rescan (veille, fusion, écriture de
//! l'index ne sont pas rythmées). Le cgroup du démon (sa scope, MLG-500)
//! porte donc aussi un plafond processeur tenu par le noyau, pour tout le
//! processus :
//!
//! | profil    | `CPUQuota`                  | `CPUWeight` | `MemoryHigh`         |
//! |-----------|-----------------------------|-------------|----------------------|
//! | `minimal` | 25 % (¼ de cœur)            | 1           | budget du démon      |
//! | `low`     | fils du parcours × 100 %    | 20          | budget du démon      |
//! | `normal`  | aucun                       | défaut      | budget du démon      |
//!
//! hyprdesk les pose en lançant le démon (`systemd-run --scope -p …`). Un
//! démon qui vit dans une unité à lui sans ces plafonds (unité
//! `hyprdesk-index.service` posée à la main, scope d'un ancien lanceur) les
//! complète au démarrage par `systemctl --user set-property --runtime`, sans
//! toucher à une valeur posée explicitement dans l'unité.
//!
//! Sans systemd (elogind), le démon entre de lui-même dans une scope
//! d'`app.slice`, sous la session que HyprPerf a rangée
//! (`hyprdesk-perfmon`, `natif.rs`), et y écrit les mêmes plafonds. Les
//! groupes peuvent être activés après son départ : il réessaie.
//!
//! Le disque n'a pas de plafond ici : systemd utilisateur ne reçoit en
//! général que les contrôleurs cpu, memory et pids, `IOWeight` y serait sans
//! effet ; la classe d'E/S (ioprio) reste la règle.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ressources::Ressources;

/// Où le noyau monte les cgroups v2, et où elogind décrit ses sessions.
const RACINE: &str = "/sys/fs/cgroup";
const SESSIONS: &str = "/run/systemd/sessions";
/// Premier délai, puis délai le plus long, entre deux essais d'entrer dans les
/// groupes de la session.
const ESSAI_MIN: Duration = Duration::from_secs(5);
const ESSAI_MAX: Duration = Duration::from_secs(300);

/// Poids processeur par défaut d'un cgroup (`cpu.weight`, `CPUWeight=`).
const POIDS_DEFAUT: u32 = 100;

impl Ressources {
    /// Plafond processeur du cgroup du démon, en pourcentage d'un cœur
    /// (`CPUQuota=`) ; `None` : pas de plafond.
    pub fn quota_cpu(self, coeurs: usize) -> Option<u32> {
        match self {
            Ressources::Minimal => Some(25),
            Ressources::Low => Some(self.fils(coeurs).max(1) as u32 * 100),
            Ressources::Normal => None,
        }
    }

    /// Poids processeur du cgroup (`CPUWeight=`, 100 par défaut) : face à
    /// la session, le démon passe après ; `None` : poids par défaut.
    pub fn poids_cpu(self) -> Option<u32> {
        match self {
            Ressources::Minimal => Some(1),
            Ressources::Low => Some(20),
            Ressources::Normal => None,
        }
    }
}

/// Propriétés systemd du cgroup du démon pour ce profil, au format
/// `Nom=valeur` (`systemd-run -p`, `systemctl set-property`).
pub fn proprietes(r: Ressources, coeurs: usize, memoire_haute: u64) -> Vec<String> {
    let mut p = vec![format!("MemoryHigh={memoire_haute}")];
    if let Some(q) = r.quota_cpu(coeurs) {
        p.push(format!("CPUQuota={q}%"));
    }
    if let Some(w) = r.poids_cpu() {
        p.push(format!("CPUWeight={w}"));
    }
    p
}

/// Propriétés pour ce poste : cœurs disponibles et budget mémoire du démon.
pub fn proprietes_ici(r: Ressources) -> Vec<String> {
    let coeurs = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    proprietes(r, coeurs, crate::memoire::budget())
}

/// Plafonds lus dans le cgroup du démon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plafonds {
    /// Unité systemd du cgroup (`hyprdesk-index-….scope`).
    pub unite: String,
    /// L'unité est au démon (scope ou service d'index), pas celle d'une
    /// session ou d'un terminal : on peut la régler.
    pub a_lui: bool,
    /// Plafond processeur, en pourcentage d'un cœur (`cpu.max`).
    pub quota_cpu: Option<u32>,
    /// Poids processeur (`cpu.weight`) ; `None` : contrôleur absent.
    pub poids_cpu: Option<u32>,
    /// Seuil mémoire haut, en octets (`memory.high`).
    pub memoire_haute: Option<u64>,
}

/// Chemin du cgroup v2 d'après `/proc/<pid>/cgroup` (ligne `0::`).
pub fn chemin_de(proc_cgroup: &str) -> Option<&str> {
    proc_cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::"))
        .map(str::trim_end)
        .filter(|p| p.starts_with('/'))
}

/// Unité systemd d'un chemin de cgroup : son dernier élément.
pub fn unite_de(chemin: &str) -> &str {
    chemin.rsplit('/').next().unwrap_or_default()
}

/// L'unité est celle d'un démon d'index : la scope qu'ouvre hyprdesk
/// (`hyprdesk-index-<pid>-<t>.scope`) ou un service posé à la main
/// (`hyprdesk-index.service`, `hyprindex.service`).
pub fn unite_a_lui(unite: &str) -> bool {
    (unite.starts_with("hyprdesk-index") || unite.starts_with("hyprindex"))
        && (unite.ends_with(".scope") || unite.ends_with(".service"))
}

/// `cpu.max` (« 25000 100000 », « max 100000 ») en pourcentage d'un cœur.
pub fn quota_de_cpu_max(cpu_max: &str) -> Option<u32> {
    let mut it = cpu_max.split_whitespace();
    let quota: u64 = it.next()?.parse().ok()?;
    let periode: u64 = it.next()?.parse().ok().filter(|p| *p > 0)?;
    Some(((quota * 100 + periode / 2) / periode) as u32)
}

/// `memory.high` (« max » ou un nombre d'octets).
pub fn octets_de(valeur: &str) -> Option<u64> {
    valeur.trim().parse().ok()
}

/// Lit les plafonds d'un cgroup v2 monté sous `racine` (`/sys/fs/cgroup`).
pub fn lire_sous(racine: &Path, proc_cgroup: &str) -> Option<Plafonds> {
    let chemin = chemin_de(proc_cgroup)?;
    let dossier: PathBuf = racine.join(chemin.trim_start_matches('/'));
    let lire = |f: &str| std::fs::read_to_string(dossier.join(f)).ok();
    let unite = unite_de(chemin).to_string();
    Some(Plafonds {
        a_lui: unite_a_lui(&unite),
        unite,
        quota_cpu: lire("cpu.max").as_deref().and_then(quota_de_cpu_max),
        poids_cpu: lire("cpu.weight").and_then(|w| w.trim().parse().ok()),
        memoire_haute: lire("memory.high").as_deref().and_then(octets_de),
    })
}

/// Plafonds du cgroup du processus courant.
pub fn les_miens() -> Option<Plafonds> {
    let proc_cgroup = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    lire_sous(Path::new(RACINE), &proc_cgroup)
}

/// La session d'elogind d'un processus : premier élément de son cgroup. Rien
/// avec systemd (`user.slice`) ni dans un service d'OpenRC.
fn session_native(proc_cgroup: &str) -> Option<&str> {
    chemin_de(proc_cgroup)?
        .split('/')
        .nth(1)
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Fichiers du noyau, et leurs valeurs, pour les plafonds de ce profil.
fn fichiers(r: Ressources, coeurs: usize, memoire_haute: u64) -> Vec<(&'static str, String)> {
    let mut f = vec![("memory.high", memoire_haute.to_string())];
    if let Some(q) = r.quota_cpu(coeurs) {
        f.push(("cpu.max", format!("{} 100000", u64::from(q) * 1000)));
    }
    if let Some(w) = r.poids_cpu() {
        f.push(("cpu.weight", w.to_string()));
    }
    f
}

/// Crée la scope `nom` dans l'`app.slice` de la session, y pose les plafonds,
/// puis y fait entrer le processus `pid` (0 : celui-ci). `Ok(None)` : la
/// session n'a pas (encore) ses groupes. Rend les plafonds posés ; un
/// contrôleur absent laisse le sien de côté.
fn entrer(
    session: &Path,
    nom: &str,
    pid: u32,
    plafonds: &[(&'static str, String)],
) -> std::io::Result<Option<Vec<String>>> {
    let app = session.join("app.slice");
    // SAFETY : geteuid n'a pas de précondition.
    let moi = unsafe { libc::geteuid() };
    if !std::fs::metadata(&app).is_ok_and(|m| m.is_dir() && m.uid() == moi) {
        return Ok(None);
    }
    let dir = app.join(nom);
    std::fs::create_dir(&dir)?;
    let ecrire = |f: &str, v: &str| {
        std::fs::OpenOptions::new()
            .write(true)
            .open(dir.join(f))
            .and_then(|mut d| std::io::Write::write_all(&mut d, v.as_bytes()))
    };
    let poses = plafonds
        .iter()
        .filter(|(f, v)| ecrire(f, v).is_ok())
        .map(|(f, v)| format!("{f}={v}"))
        .collect();
    if let Err(e) = ecrire("cgroup.procs", &pid.to_string()) {
        let _ = std::fs::remove_dir(&dir);
        return Err(e);
    }
    Ok(Some(poses))
}

/// Fait entrer ce démon dans les groupes de la session d'elogind : tout de
/// suite s'ils sont là, sinon dès qu'ils sont activés, sans retenir le
/// démarrage. Rien avec systemd, ni sans session.
fn entrer_dans_la_session(r: Ressources) {
    if std::env::var_os("HYPRDESK_INDEX_SANS_SCOPE").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let Some(session) = std::fs::read_to_string("/proc/self/cgroup")
        .ok()
        .and_then(|c| session_native(&c).map(str::to_string))
        .filter(|s| Path::new(SESSIONS).join(s).is_file())
    else {
        return;
    };
    let dir = Path::new(RACINE).join(session);
    let coeurs = std::thread::available_parallelism().map_or(1, |n| n.get());
    let plafonds = fichiers(r, coeurs, crate::memoire::budget());
    // Vrai : plus rien à essayer.
    let essayer = move || {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let nom = format!("hyprdesk-index-{}-{t}.scope", std::process::id());
        match entrer(&dir, &nom, 0, &plafonds) {
            Ok(None) => false,
            Ok(Some(p)) => {
                tracing::info!(
                    "{}",
                    crate::tr!(
                        "index : plafonds posés sur {u} ({p})",
                        u = nom,
                        p = p.join(", ")
                    )
                );
                true
            }
            Err(e) => {
                tracing::warn!(
                    "{} : {e}",
                    crate::tr!("index : plafonds non posés sur {u}", u = nom)
                );
                true
            }
        }
    };
    if essayer() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("index-cgroup".into())
        .spawn(move || {
            let mut attente = ESSAI_MIN;
            loop {
                std::thread::sleep(attente);
                if essayer() {
                    return;
                }
                attente = (attente * 2).min(ESSAI_MAX);
            }
        });
}

/// Propriétés à poser sur une unité au démon qui ne les porte pas encore :
/// celles du profil dont le cgroup n'a pas de valeur (quota et seuil
/// mémoire à « max », poids par défaut). Une valeur déjà posée — par
/// hyprdesk au lancement, ou écrite dans l'unité — est laissée telle quelle.
pub fn a_completer(actuel: &Plafonds, voulues: &[String]) -> Vec<String> {
    if !actuel.a_lui {
        return Vec::new();
    }
    voulues
        .iter()
        .filter(|p| {
            let nom = p.split('=').next().unwrap_or_default();
            match nom {
                "CPUQuota" => actuel.quota_cpu.is_none(),
                // contrôleur cpu absent : rien à régler
                "CPUWeight" => actuel.poids_cpu == Some(POIDS_DEFAUT),
                "MemoryHigh" => actuel.memoire_haute.is_none(),
                _ => false,
            }
        })
        .cloned()
        .collect()
}

/// Complète l'unité du démon (voir [`a_completer`]) sans attendre :
/// `systemctl` part dans un fil à lui. Hors d'une unité au démon : les groupes
/// de la session, là où systemd n'en tient pas.
pub fn completer_le_mien(r: Ressources) {
    let Some(actuel) = les_miens() else {
        return;
    };
    if !actuel.a_lui {
        return entrer_dans_la_session(r);
    }
    let props = a_completer(&actuel, &proprietes_ici(r));
    if props.is_empty() {
        return;
    }
    let unite = actuel.unite;
    let _ = std::thread::Builder::new()
        .name("index-cgroup".into())
        .spawn(move || {
            let fait = std::process::Command::new("systemctl")
                .args(["--user", "set-property", "--runtime", &unite])
                .args(&props)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if fait {
                tracing::info!(
                    "{}",
                    crate::tr!(
                        "index : plafonds posés sur {u} ({p})",
                        u = unite,
                        p = props.join(", ")
                    )
                );
            } else {
                tracing::warn!(
                    "{}",
                    crate::tr!("index : plafonds non posés sur {u}", u = unite)
                );
            }
        });
}

/// Plafonds en JSON pour `hyprdesk index status` ; `null` hors cgroup v2.
pub fn json(p: Option<&Plafonds>) -> serde_json::Value {
    match p {
        None => serde_json::Value::Null,
        Some(p) => serde_json::json!({
            "unite": p.unite,
            "a_lui": p.a_lui,
            "quota_cpu": p.quota_cpu,
            "poids_cpu": p.poids_cpu,
            "memoire_haute": p.memoire_haute,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIO: u64 = 1024 * 1024;

    #[test]
    fn proprietes_par_profil() {
        assert_eq!(
            proprietes(Ressources::Minimal, 16, 512 * MIO),
            ["MemoryHigh=536870912", "CPUQuota=25%", "CPUWeight=1"]
        );
        // low : autant de cœurs que de fils du parcours (moitié, 4 au plus)
        assert_eq!(
            proprietes(Ressources::Low, 16, 512 * MIO),
            ["MemoryHigh=536870912", "CPUQuota=400%", "CPUWeight=20"]
        );
        assert_eq!(Ressources::Low.quota_cpu(1), Some(100));
        assert_eq!(Ressources::Low.quota_cpu(6), Some(300));
        assert_eq!(
            proprietes(Ressources::Normal, 16, 512 * MIO),
            ["MemoryHigh=536870912"]
        );
    }

    #[test]
    fn lecture_des_fichiers_du_cgroup() {
        let c = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/hyprdesk-index-42-1796368715823.scope\n";
        let ch = chemin_de(c).expect("chemin");
        assert_eq!(unite_de(ch), "hyprdesk-index-42-1796368715823.scope");
        assert!(unite_a_lui(unite_de(ch)));
        assert!(unite_a_lui("hyprdesk-index.service"));
        assert!(unite_a_lui("hyprindex.service"));
        // lancé depuis un terminal : la scope de la session n'est pas à lui
        assert!(!unite_a_lui("session-4.scope"));
        assert!(!unite_a_lui("hyprdesk.service"));
        assert_eq!(chemin_de("12:pids:/x\n"), None);

        assert_eq!(quota_de_cpu_max("25000 100000\n"), Some(25));
        assert_eq!(quota_de_cpu_max("400000 100000"), Some(400));
        assert_eq!(quota_de_cpu_max("max 100000"), None);
        assert_eq!(octets_de("max\n"), None);
        assert_eq!(octets_de("4171167744\n"), Some(4_171_167_744));
    }

    #[test]
    fn lecture_d_un_cgroup_monte() {
        let racine = std::env::temp_dir().join(format!("hdx-cgroup-{}", std::process::id()));
        let d = racine.join("app.slice/hyprindex.service");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("cpu.max"), "max 100000\n").unwrap();
        std::fs::write(d.join("cpu.weight"), "100\n").unwrap();
        std::fs::write(d.join("memory.high"), "1073741824\n").unwrap();
        let p = lire_sous(&racine, "0::/app.slice/hyprindex.service\n").expect("lu");
        std::fs::remove_dir_all(&racine).unwrap();
        assert_eq!(
            p,
            Plafonds {
                unite: "hyprindex.service".into(),
                a_lui: true,
                quota_cpu: None,
                poids_cpu: Some(100),
                memoire_haute: Some(1_073_741_824),
            }
        );
        // l'unité a son MemoryHigh : seuls quota et poids sont complétés
        let voulues = proprietes(Ressources::Minimal, 8, 512 * MIO);
        assert_eq!(a_completer(&p, &voulues), ["CPUQuota=25%", "CPUWeight=1"]);
    }

    #[test]
    fn session_d_elogind() {
        assert_eq!(session_native("0::/1\n"), Some("1"));
        assert_eq!(session_native("0::/c2/session-c2.scope\n"), Some("c2"));
        assert_eq!(session_native("0::/user.slice/user-1000.slice\n"), None);
        assert_eq!(session_native("0::/openrc.sshd\n"), None);
        assert_eq!(session_native("0::/\n"), None);
    }

    #[test]
    fn plafonds_du_noyau() {
        assert_eq!(
            fichiers(Ressources::Minimal, 16, 512 * MIO),
            [
                ("memory.high", "536870912".to_string()),
                ("cpu.max", "25000 100000".into()),
                ("cpu.weight", "1".into()),
            ]
        );
        assert_eq!(
            fichiers(Ressources::Low, 16, MIO)[1],
            ("cpu.max", "400000 100000".into())
        );
        assert_eq!(fichiers(Ressources::Normal, 16, MIO).len(), 1);
    }

    /// Sans le noyau, un dossier ordinaire n'a pas `cgroup.procs` : l'entrée
    /// échoue, et la scope ne reste pas.
    #[test]
    fn entree_dans_les_groupes() {
        let session = std::env::temp_dir().join(format!("hdx-session-{}", std::process::id()));
        std::fs::create_dir_all(&session).unwrap();
        let p = fichiers(Ressources::Minimal, 8, MIO);
        // Groupes pas encore activés.
        assert!(entrer(&session, "a.scope", 0, &p).unwrap().is_none());
        std::fs::create_dir(session.join("app.slice")).unwrap();
        let refus = entrer(&session, "a.scope", 0, &p);
        let reste = session.join("app.slice/a.scope").exists();
        std::fs::remove_dir_all(&session).unwrap();
        assert!(refus.is_err());
        assert!(!reste);
    }

    #[test]
    fn rien_a_completer_hors_de_son_unite_ni_deja_pose() {
        let voulues = proprietes(Ressources::Minimal, 8, 512 * MIO);
        let pose = Plafonds {
            unite: "hyprdesk-index-1-2.scope".into(),
            a_lui: true,
            quota_cpu: Some(10),
            poids_cpu: Some(5),
            memoire_haute: Some(MIO),
        };
        assert!(a_completer(&pose, &voulues).is_empty());
        let session = Plafonds {
            unite: "session-4.scope".into(),
            a_lui: false,
            quota_cpu: None,
            poids_cpu: Some(100),
            memoire_haute: None,
        };
        assert!(a_completer(&session, &voulues).is_empty());
        // sans contrôleur cpu : pas de poids à poser
        let sans_cpu = Plafonds {
            poids_cpu: None,
            quota_cpu: Some(25),
            ..pose
        };
        assert!(a_completer(&sans_cpu, &voulues).is_empty());
    }
}
