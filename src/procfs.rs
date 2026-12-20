//! Les processus de l'utilisateur courant, et eux seuls.
//!
//! Quand deux comptes ont une session ouverte (changement d'utilisateur,
//! autre VT), `/proc` montre les processus des deux. Un hypridle, un
//! cliphist, un waybar ou un hyprsunset de l'autre compte ne disent rien de
//! cette session : pris pour les siens, ils empêchaient le verrouillage
//! automatique, coupaient l'historique du presse-papiers ou proposaient
//! d'arrêter ce qu'on n'a pas le droit d'arrêter (MLG-379). Tout parcours
//! de `/proc` qui décide quelque chose pour la session passe donc par
//! [`mine`] ; `pgrep` et `pkill` reçoivent `-u` ([`uid_arg`]).
//!
//! Le propriétaire se lit dans `/proc/<pid>/status` (uid effectif), lisible
//! pour tout processus : le propriétaire du dossier `/proc/<pid>` devient
//! root pour un programme non « dumpable » (gnome-keyring, par exemple).

use std::path::{Path, PathBuf};

/// Un processus relevé dans `/proc`.
#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    pub pid: u32,
    /// `/proc/<pid>` (ou son équivalent dans un faux `/proc` de test).
    pub dir: PathBuf,
}

impl Proc {
    /// Nom court (`comm`, tronqué à 15 caractères par le noyau) ; vide si
    /// le processus vient de finir.
    pub fn comm(&self) -> String {
        std::fs::read_to_string(self.dir.join("comm"))
            .map(|c| c.trim().to_string())
            .unwrap_or_default()
    }

    /// Ligne de commande, arguments terminés par des zéros.
    pub fn cmdline(&self) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join("cmdline")).ok()
    }

    /// Contenu de `stat`.
    pub fn stat(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join("stat")).ok()
    }
}

/// Uid effectif d'après `/proc/<pid>/status` (ligne
/// `Uid:\tréel\teffectif\tsauvé\tfs`).
pub fn uid_de_status(status: &str) -> Option<u32> {
    let l = status.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    l.split_whitespace().nth(1)?.parse().ok()
}

/// Démarrage d'un processus, en tics depuis celui de la machine
/// (`/proc/<pid>/stat`, champ 22). Le nom du programme, entre parenthèses,
/// peut contenir des espaces : la lecture part de la dernière.
pub fn tics_de_stat(stat: &str) -> Option<u64> {
    let (_, suite) = stat.rsplit_once(')')?;
    suite.split_whitespace().nth(19)?.parse().ok()
}

/// Démarrage d'un processus, en secondes depuis l'époque : l'heure moins
/// son âge (`/proc/uptime`). `None` s'il ne tourne pas.
pub fn démarré_à(pid: u32) -> Option<u64> {
    let tics = tics_de_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)?;
    let allumée: f64 = std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let maintenant = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs_f64();
    // SAFETY : sysconf n'a pas de précondition.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let âge = allumée - tics as f64 / (hz > 0).then_some(hz as f64)?;
    Some((maintenant - âge.max(0.0)) as u64)
}

/// Uid de ce processus (effectif).
pub fn my_uid() -> u32 {
    // SAFETY : geteuid n'échoue pas.
    unsafe { libc::geteuid() }
}

/// `my_uid()` en texte, pour `pgrep -u` et `pkill -u`.
pub fn uid_arg() -> String {
    my_uid().to_string()
}

/// Processus de `uid` sous `root` (`/proc`, ou un faux `/proc` de test).
/// Un processus fini entre la lecture du dossier et celle de son `status`
/// est simplement omis.
pub fn of_user_in(root: &Path, uid: u32) -> Vec<Proc> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut v: Vec<Proc> = rd
        .flatten()
        .filter_map(|e| {
            let pid = e.file_name().to_str()?.parse::<u32>().ok()?;
            let dir = e.path();
            let status = std::fs::read_to_string(dir.join("status")).ok()?;
            (uid_de_status(&status)? == uid).then_some(Proc { pid, dir })
        })
        .collect();
    v.sort_by_key(|p| p.pid);
    v
}

/// Processus de l'utilisateur courant.
pub fn mine() -> Vec<Proc> {
    of_user_in(Path::new("/proc"), my_uid())
}

/// Faux `/proc` pour les tests : un dossier par processus, avec `status`,
/// `comm` et `cmdline`.
#[cfg(test)]
pub mod fake {
    use std::path::{Path, PathBuf};

    pub struct FakeProc {
        pub root: PathBuf,
    }

    impl FakeProc {
        pub fn new(name: &str) -> Self {
            let root = std::env::temp_dir()
                .join(format!("hyprdesk-faux-proc-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("faux /proc");
            FakeProc { root }
        }

        /// Ajoute le processus `pid` du compte `uid` ; `args` : sa ligne de
        /// commande (le nom court vient du premier argument).
        pub fn add(&self, pid: u32, uid: u32, args: &[&str]) -> &Self {
            let d = self.root.join(pid.to_string());
            std::fs::create_dir_all(&d).expect("dossier de processus");
            let comm: String = args
                .first()
                .map(|a| a.rsplit('/').next().unwrap_or(a))
                .unwrap_or_default()
                .chars()
                .take(15)
                .collect();
            std::fs::write(d.join("comm"), format!("{comm}\n")).expect("comm");
            let cmd: Vec<u8> = args.iter().flat_map(|a| a.bytes().chain([0])).collect();
            std::fs::write(d.join("cmdline"), cmd).expect("cmdline");
            std::fs::write(
                d.join("status"),
                format!("Name:\t{comm}\nUmask:\t0022\nState:\tS (sleeping)\nPid:\t{pid}\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\nGid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
            )
            .expect("status");
            std::fs::write(d.join("stat"), format!("{pid} ({comm}) S 1 {pid} {pid} 0"))
                .expect("stat");
            self
        }

        pub fn path(&self) -> &Path {
            &self.root
        }
    }

    impl Drop for FakeProc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeProc;
    use super::*;

    #[test]
    fn uid_effectif_lu_dans_status() {
        assert_eq!(
            uid_de_status("Name:\tx\nUid:\t1000\t1001\t1000\t1000\nGid:\t5\n"),
            Some(1001)
        );
        assert_eq!(uid_de_status("Name:\tx\n"), None);
        assert_eq!(uid_de_status("Uid:\t1000\n"), None);
    }

    #[test]
    fn seuls_les_processus_du_compte() {
        let f = FakeProc::new("deux-comptes");
        f.add(10, 1000, &["/usr/bin/hypridle"])
            .add(11, 1001, &["/usr/bin/hypridle"])
            .add(12, 1000, &["kitty"])
            .add(13, 0, &["/usr/lib/systemd/systemd"]);
        // un dossier sans status (processus fini entre-temps) et un nom
        // qui n'est pas un pid sont omis
        std::fs::create_dir_all(f.path().join("14")).unwrap();
        std::fs::create_dir_all(f.path().join("self")).unwrap();
        let a: Vec<u32> = of_user_in(f.path(), 1000).iter().map(|p| p.pid).collect();
        assert_eq!(a, vec![10, 12]);
        let b = of_user_in(f.path(), 1001);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].comm(), "hypridle");
        assert_eq!(
            b[0].cmdline().as_deref(),
            Some(b"/usr/bin/hypridle\0".as_slice())
        );
        assert!(of_user_in(f.path(), 1002).is_empty());
        assert!(of_user_in(&f.path().join("absent"), 1000).is_empty());
    }

    #[test]
    fn démarrage_d_un_processus() {
        // Un nom de programme avec des espaces et des parenthèses.
        let stat = "42 (a) b (c)) S 1 42 42 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 3 0 98765 1000";
        assert_eq!(tics_de_stat(stat), Some(98765));
        assert_eq!(tics_de_stat("42 (x) S 1"), None);
        let maintenant = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let d = démarré_à(std::process::id()).unwrap();
        assert!(d <= maintenant && maintenant - d < 24 * 3600, "{d}");
        assert_eq!(démarré_à(0), None);
    }

    #[test]
    fn le_vrai_proc_nous_contient() {
        let me = std::process::id();
        assert!(mine().iter().any(|p| p.pid == me));
        assert_eq!(uid_arg(), my_uid().to_string());
    }
}
