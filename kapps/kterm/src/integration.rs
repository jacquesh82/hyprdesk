//! Intégration du shell (MLG-574) : HyprTerm charge un petit script dans le
//! shell de connexion qu'il lance, pour que celui-ci marque l'invite, le
//! début de la saisie et la commande lancée (OSC 133) et annonce son dossier
//! (OSC 7). Aucun fichier de l'utilisateur n'est touché : le script vit dans
//! le dossier d'exécution et arrive par l'environnement.
//!
//! - bash : `ENV` + `--posix` (méthode de kitty), voir `shell/hyprterm.bash`.
//! - fish (4 et suivants) : rien à faire, il émet ces marques lui-même.
//! - autres shells : pas d'intégration.

use hyprterm_pty::Spawn;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

const BASH: &str = include_str!("../shell/hyprterm.bash");

/// Valeur d'une variable telle que le programme la verra.
fn effective(spec: &Spawn, name: &str) -> Option<OsString> {
    if let Some((_, v)) = spec.env.iter().rev().find(|(k, _)| k == name) {
        return Some(v.clone());
    }
    if spec.env_remove.iter().any(|k| k == name) {
        return None;
    }
    std::env::var_os(name)
}

/// Pose le script de bash dans `dir` (droits 600, remplacé d'un coup) et
/// rend son chemin.
fn install_bash(dir: &Path) -> Option<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = dir.join("shell-integration");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    let path = dir.join("hyprterm.bash");
    if std::fs::read(&path).is_ok_and(|b| b == BASH.as_bytes()) {
        return Some(path);
    }
    let tmp = dir.join(format!(".hyprterm.bash.{}", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .ok()?;
    f.write_all(BASH.as_bytes()).ok()?;
    drop(f);
    std::fs::rename(&tmp, &path).ok()?;
    Some(path)
}

/// Branche l'intégration sur le shell de connexion `shell` à lancer. Sans
/// effet pour une commande explicite, un shell non reconnu, ou sans dossier
/// d'exécution.
pub fn apply(spec: &mut Spawn, shell: &Path, runtime: Option<PathBuf>) {
    if spec.program.is_some() || !spec.args.is_empty() {
        return;
    }
    if shell.file_name() != Some(OsStr::new("bash")) {
        return;
    }
    let Some(script) = runtime.and_then(|d| install_bash(&d)) else {
        return;
    };
    let orig_env = effective(spec, "ENV");
    let histfile = effective(spec, "HISTFILE");
    let home = effective(spec, "HOME");
    let mut vars: Vec<(&str, OsString)> = vec![
        ("ENV", script.into()),
        ("HYPRTERM_SHELL_INTEGRATION", "1".into()),
    ];
    if let Some(e) = orig_env {
        vars.push(("HYPRTERM_ORIG_ENV", e));
    }
    // En mode posix, bash écrirait son historique dans ~/.sh_history.
    if histfile.is_none()
        && let Some(home) = home
    {
        vars.push(("HISTFILE", PathBuf::from(home).join(".bash_history").into()));
        vars.push(("HYPRTERM_BASH_UNEXPORT_HISTFILE", "1".into()));
    }
    spec.args = vec!["--posix".into()];
    spec.env
        .extend(vars.into_iter().map(|(k, v)| (k.into(), v)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash() -> &'static Path {
        Path::new("/usr/bin/bash")
    }

    fn dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("hyprterm-integ-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn var<'a>(spec: &'a Spawn, name: &str) -> Option<&'a OsString> {
        spec.env
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }

    #[test]
    fn bash_de_connexion() {
        let d = dir("bash");
        let mut spec = Spawn {
            login: true,
            env: vec![
                ("HOME".into(), "/home/moi".into()),
                ("ENV".into(), "/home/moi/.shrc".into()),
            ],
            env_remove: vec!["HISTFILE".into()],
            ..Spawn::default()
        };
        apply(&mut spec, bash(), Some(d.clone()));
        assert_eq!(spec.args, ["--posix"]);
        let script = d.join("shell-integration/hyprterm.bash");
        assert_eq!(var(&spec, "ENV"), Some(&script.clone().into()));
        assert_eq!(
            var(&spec, "HYPRTERM_ORIG_ENV"),
            Some(&"/home/moi/.shrc".into())
        );
        assert_eq!(
            var(&spec, "HISTFILE"),
            Some(&"/home/moi/.bash_history".into())
        );
        assert!(var(&spec, "HYPRTERM_BASH_UNEXPORT_HISTFILE").is_some());
        assert_eq!(std::fs::read_to_string(&script).unwrap(), BASH);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&script).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rien_hors_du_shell_de_connexion() {
        let d = dir("rien");
        // Commande explicite.
        let mut spec = Spawn {
            program: Some("bash".into()),
            ..Spawn::default()
        };
        apply(&mut spec, bash(), Some(d.clone()));
        assert!(spec.args.is_empty() && var(&spec, "ENV").is_none());
        // Autre shell.
        let mut spec = Spawn::default();
        apply(&mut spec, Path::new("/usr/bin/fish"), Some(d.clone()));
        assert!(spec.args.is_empty() && var(&spec, "ENV").is_none());
        // Pas de dossier d'exécution.
        let mut spec = Spawn::default();
        apply(&mut spec, bash(), None);
        assert!(spec.args.is_empty() && var(&spec, "ENV").is_none());
        // Un HISTFILE de l'utilisateur n'est pas remplacé.
        let mut spec = Spawn {
            env: vec![("HISTFILE".into(), "/tmp/h".into())],
            ..Spawn::default()
        };
        apply(&mut spec, bash(), Some(d.clone()));
        assert_eq!(var(&spec, "HISTFILE"), Some(&"/tmp/h".into()));
        assert!(var(&spec, "HYPRTERM_BASH_UNEXPORT_HISTFILE").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
