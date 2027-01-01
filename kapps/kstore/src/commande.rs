//! Lancement des outils en lecture (`pacman --version`, `flatpak remotes`…)
//! avec un délai, une sortie en langue C (stable à analyser) et sans entrée.
//! Rien ici ne modifie le système ni ne demande de droits.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Sortie d'une commande terminée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sortie {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Sortie {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

/// Chemin d'un exécutable du `PATH`.
pub fn trouver(nom: &str) -> Option<PathBuf> {
    trouver_dans(nom, &std::env::var_os("PATH")?)
}

pub fn trouver_dans(nom: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(nom))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// Dossiers système où chercher les outils d'un gestionnaire : jamais le
/// `PATH` de l'utilisateur (un `~/.local/bin/pacman` ne passe pas).
pub const DOSSIERS_SYSTEME: &str = "/usr/bin:/usr/sbin:/bin:/sbin:/usr/local/bin:/usr/local/sbin";

/// Chemin d'un exécutable des dossiers système.
pub fn trouver_systeme(nom: &str) -> Option<PathBuf> {
    trouver_dans(nom, std::ffi::OsStr::new(DOSSIERS_SYSTEME))
}

/// Lance `programme args…`, attend au plus `delai`. Au-delà, le processus
/// (une lecture) est arrêté et l'appel échoue.
pub fn executer(programme: &Path, args: &[&str], delai: Duration) -> Result<Sortie, String> {
    lancer(programme, args, delai, false)
}

/// Comme [`executer`], dans un environnement réduit : `PATH` des dossiers
/// système et `LC_ALL=C`, rien d'autre (ni `HOME`, ni variables de
/// l'utilisateur). Pour les gestionnaires de paquets du système.
pub fn executer_isole(programme: &Path, args: &[&str], delai: Duration) -> Result<Sortie, String> {
    lancer(programme, args, delai, true)
}

fn lancer(programme: &Path, args: &[&str], delai: Duration, isole: bool) -> Result<Sortie, String> {
    let mut c = Command::new(programme);
    if isole {
        c.env_clear().env("PATH", DOSSIERS_SYSTEME);
    }
    let mut enfant = c
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{} : {e}", programme.display()))?;
    // Lues à part : une sortie longue ne bloque pas l'attente.
    let lire = |flux: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            if let Some(mut f) = flux {
                let _ = f.read_to_end(&mut s);
            }
            String::from_utf8_lossy(&s).into_owned()
        })
    };
    let out = lire(
        enfant
            .stdout
            .take()
            .map(|f| Box::new(f) as Box<dyn Read + Send>),
    );
    let err = lire(
        enfant
            .stderr
            .take()
            .map(|f| Box::new(f) as Box<dyn Read + Send>),
    );
    let fin = Instant::now() + delai;
    let statut = loop {
        match enfant.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < fin => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                return Err(format!(
                    "{} : pas de réponse en {} s",
                    programme.display(),
                    delai.as_secs()
                ));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Sortie {
        code: statut.code(),
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sortie_code_et_langue_c() {
        let sh = trouver("sh").expect("sh");
        let s = executer(
            &sh,
            &["-c", "echo $LC_ALL; echo e >&2; exit 3"],
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(s.stdout, "C\n");
        assert_eq!(s.stderr, "e\n");
        assert_eq!(s.code, Some(3));
        assert!(!s.ok());
    }

    #[test]
    fn environnement_reduit() {
        let sh = trouver_systeme("sh").expect("sh");
        // SAFETY : test seul à lire cette variable.
        unsafe { std::env::set_var("HYPRSTORE_ESSAI_ENV", "fuite") };
        let s = executer_isole(
            &sh,
            &[
                "-c",
                "echo \"$LC_ALL|$PATH|${HYPRSTORE_ESSAI_ENV:-}|${HOME:-}\"",
            ],
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(s.stdout, format!("C|{DOSSIERS_SYSTEME}||\n"));
    }

    #[test]
    fn delai_depasse() {
        let sh = trouver("sh").unwrap();
        let t = Instant::now();
        let r = executer(&sh, &["-c", "sleep 5"], Duration::from_millis(200));
        assert!(r.is_err());
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn longue_sortie_sans_blocage() {
        let sh = trouver("sh").unwrap();
        let s = executer(
            &sh,
            &[
                "-c",
                "i=0; while [ $i -lt 20000 ]; do echo ligne-$i; i=$((i+1)); done",
            ],
            Duration::from_secs(20),
        )
        .unwrap();
        assert_eq!(s.stdout.lines().count(), 20000);
    }

    #[test]
    fn introuvable() {
        assert_eq!(trouver_dans("sh", std::ffi::OsStr::new("relatif:")), None);
        assert!(trouver("hyprstore-n-existe-pas").is_none());
    }
}
