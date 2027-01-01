//! Sommes de contrôle d'un fichier (MLG-582) : MD5, SHA-1, SHA-256 et
//! SHA-512, calculées par les outils de coreutils (`md5sum`…), tous les
//! quatre en même temps, et la vérification d'une somme collée.
//!
//! Chaque outil lit le fichier sur son entrée standard : aucun nom de
//! fichier à échapper, et la sortie est toujours `<somme>  -`.

use crate::fs::Cancel;
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::Ordering,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algo {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Algo {
    pub const ALL: [Self; 4] = [Self::Md5, Self::Sha1, Self::Sha256, Self::Sha512];

    pub fn name(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
        }
    }

    fn tool(self) -> &'static str {
        match self {
            Self::Md5 => "md5sum",
            Self::Sha1 => "sha1sum",
            Self::Sha256 => "sha256sum",
            Self::Sha512 => "sha512sum",
        }
    }

    /// Longueur de la somme en hexadécimal.
    pub fn hex_len(self) -> usize {
        match self {
            Self::Md5 => 32,
            Self::Sha1 => 40,
            Self::Sha256 => 64,
            Self::Sha512 => 128,
        }
    }

    /// L'algorithme d'une somme, d'après sa longueur.
    pub fn of(sum: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|algo| algo.hex_len() == sum.len())
    }
}

pub type Sums = Vec<(Algo, String)>;

/// Les quatre sommes de `path`. Coché, `cancel` tue les outils en cours.
pub fn compute(path: &Path, cancel: &Cancel) -> Result<Sums, String> {
    let mut children: Vec<(Algo, Child)> = Vec::new();
    let kill = |children: &mut Vec<(Algo, Child)>| {
        for (_, child) in children.iter_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    };
    for algo in Algo::ALL {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        match Command::new(algo.tool())
            .stdin(file)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => children.push((algo, child)),
            Err(error) => {
                kill(&mut children);
                return Err(format!("{} · {error}", algo.tool()));
            }
        }
    }
    // Les sorties tiennent en une ligne : le tube ne se remplit pas avant la
    // fin, l'attente par sondage ne bloque rien.
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill(&mut children);
            return Err("Cancelled".into());
        }
        let mut done = true;
        for (_, child) in children.iter_mut() {
            match child.try_wait() {
                Ok(Some(_)) => {}
                Ok(None) => done = false,
                Err(error) => {
                    let error = error.to_string();
                    kill(&mut children);
                    return Err(error);
                }
            }
        }
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let mut sums = Vec::with_capacity(children.len());
    for (algo, child) in children {
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(format!("{} · {message}", algo.tool()));
        }
        sums.push((algo, parse(&String::from_utf8_lossy(&output.stdout), algo)?));
    }
    Ok(sums)
}

/// La somme de la sortie d'un outil : `<somme>  -`.
fn parse(output: &str, algo: Algo) -> Result<String, String> {
    let sum = output.split_whitespace().next().unwrap_or_default();
    let sum = sum.strip_prefix('\\').unwrap_or(sum).to_ascii_lowercase();
    if sum.len() == algo.hex_len() && sum.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(sum)
    } else {
        Err(format!("{} · {output}", algo.tool()))
    }
}

/// Une somme collée, rendue comparable : son premier mot (une ligne de
/// `sha256sum` porte aussi le nom du fichier), sans préfixe `sha256:` ni
/// guillemets, en minuscules ; `None` si ce n'est pas de l'hexadécimal
/// d'une longueur connue.
pub fn normalize(pasted: &str) -> Option<String> {
    let word = pasted.split_whitespace().next()?;
    let word = word.rsplit(':').next().unwrap_or(word);
    let word = word.trim_matches(|c| c == '"' || c == '\'' || c == '\\');
    let word = word.to_ascii_lowercase();
    (Algo::of(&word).is_some() && word.bytes().all(|b| b.is_ascii_hexdigit())).then_some(word)
}

/// Verdict d'une somme collée face aux sommes calculées.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Rien de collé.
    Empty,
    /// Ni hexadécimal, ni de la longueur d'une des quatre sommes.
    Invalid,
    Matches(Algo),
    Differs(Algo),
}

pub fn verdict(pasted: &str, sums: &[(Algo, String)]) -> Verdict {
    if pasted.trim().is_empty() {
        return Verdict::Empty;
    }
    let Some(sum) = normalize(pasted) else {
        return Verdict::Invalid;
    };
    let algo = Algo::of(&sum).expect("normalized sums have a known length");
    match sums.iter().find(|(a, _)| *a == algo) {
        Some((_, computed)) if *computed == sum => Verdict::Matches(algo),
        _ => Verdict::Differs(algo),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_sums_of_a_known_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc 'quoted'\nname.txt");
        std::fs::write(&path, "abc").unwrap();
        let sums = compute(&path, &Cancel::default()).unwrap();
        let get = |algo| sums.iter().find(|(a, _)| *a == algo).unwrap().1.clone();
        assert_eq!(get(Algo::Md5), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(get(Algo::Sha1), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            get(Algo::Sha256),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(get(Algo::Sha512).len(), 128);
        assert_eq!(
            verdict(
                "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  abc.txt",
                &sums
            ),
            Verdict::Matches(Algo::Sha256)
        );
        assert_eq!(
            verdict("md5:900150983cd24fb0d6963f7d28e17f72", &sums),
            Verdict::Matches(Algo::Md5)
        );
        assert_eq!(
            verdict(&"0".repeat(40), &sums),
            Verdict::Differs(Algo::Sha1)
        );
        assert_eq!(verdict("  ", &sums), Verdict::Empty);
        assert_eq!(verdict("not a sum", &sums), Verdict::Invalid);
        assert_eq!(verdict(&"z".repeat(32), &sums), Verdict::Invalid);
    }

    #[test]
    fn a_missing_file_or_a_cancel_gives_an_error() {
        assert!(compute(Path::new("/nonexistent/hyprfiles-sum"), &Cancel::default()).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, "x").unwrap();
        let cancel = Cancel::default();
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(compute(&path, &cancel), Err("Cancelled".into()));
    }
}
