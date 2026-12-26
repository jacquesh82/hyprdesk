//! « Afficher dans le dossier » des autres applications (MLG-789).
//!
//! Un navigateur ou un logiciel de messagerie n'ouvre pas le gestionnaire
//! par défaut (`inode/directory`) : il appelle le nom
//! `org.freedesktop.FileManager1` sur le bus de session. Si personne ne le
//! tient, le bus lance le service qui le déclare. Nautilus, Dolphin et
//! Thunar en déclarent chacun un dans `/usr/share/dbus-1/services` ; celui de
//! l'utilisateur, `~/.local/share/dbus-1/services`, passe avant eux.
//!
//! Ce module tient ce fichier. HyprFiles l'écrit (`hyprdesk-scout
//! --show-in-folder on`) : lui seul sait s'il connaît le service. Le retirer
//! se fait aussi sans lui, depuis hyprdesk, s'il a été désinstallé. Un
//! fichier posé par quelqu'un d'autre n'est jamais touché.

use std::{
    io,
    path::{Path, PathBuf},
};

/// Nom pris sur le bus de session.
pub const NAME: &str = "org.freedesktop.FileManager1";
/// Option de `hyprdesk-scout`, suivie de `on`, `off` ou `serve`. Un
/// HyprFiles plus ancien la refuse, sans ouvrir de fenêtre.
pub const OPTION: &str = "--show-in-folder";
/// Première ligne d'un fichier à nous.
const MARK: &str = "# Posé par HyprFiles (MLG-789)";

/// À qui est le service de l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Nobody,
    HyprFiles,
    /// Un autre programme, ou l'utilisateur lui-même.
    Other,
}

/// Le fichier de service, dans `data` (`$XDG_DATA_HOME`).
pub fn service_file(data: &Path) -> PathBuf {
    data.join("dbus-1/services").join(format!("{NAME}.service"))
}

pub fn owner(data: &Path) -> io::Result<Owner> {
    let file = service_file(data);
    match std::fs::read_to_string(&file) {
        Ok(text) if text.starts_with(MARK) => Ok(Owner::HyprFiles),
        Ok(_) => Ok(Owner::Other),
        // Un lien cassé est à celui qui l'a posé.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(if file.is_symlink() {
            Owner::Other
        } else {
            Owner::Nobody
        }),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => Ok(Owner::Other),
        Err(error) => Err(error),
    }
}

/// Le bus découpe `Exec` comme un shell : le chemin est mis entre guillemets.
fn quoted(program: &Path) -> io::Result<String> {
    let text = program
        .to_str()
        .filter(|text| program.is_absolute() && !text.contains(['\n', '\r']))
        .ok_or_else(|| io::Error::other(format!("Unusable path {}", program.display())))?;
    let mut out = String::from("\"");
    for c in text.chars() {
        if matches!(c, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    Ok(out)
}

/// Pose le service, qui lance `program`. Vrai si le fichier a changé ; rien
/// n'est écrit par-dessus celui d'un autre ([`owner`] le dit).
pub fn enable(data: &Path, program: &Path) -> io::Result<bool> {
    if owner(data)? == Owner::Other {
        return Ok(false);
    }
    let text = format!(
        "{MARK}\n[D-BUS Service]\nName={NAME}\nExec={} {OPTION} serve\n",
        quoted(program)?
    );
    let file = service_file(data);
    if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Le bus surveille ce dossier : il ne doit pas lire un fichier à moitié
    // écrit (le nom provisoire ne finit pas par `.service`).
    let staged = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&staged, text)
        .and_then(|()| std::fs::rename(&staged, &file))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&staged);
        })?;
    Ok(true)
}

/// Retire le service s'il est à nous. Vrai s'il l'était.
pub fn disable(data: &Path) -> io::Result<bool> {
    if owner(data)? != Owner::HyprFiles {
        return Ok(false);
    }
    std::fs::remove_file(service_file(data))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_is_written_once_and_removed() {
        let data = tempfile::tempdir().unwrap();
        let program = Path::new("/home/u/mes $outils/hyprdesk-scout");
        assert_eq!(owner(data.path()).unwrap(), Owner::Nobody);
        assert!(!disable(data.path()).unwrap());
        assert!(enable(data.path(), program).unwrap());
        assert!(!enable(data.path(), program).unwrap());
        assert_eq!(owner(data.path()).unwrap(), Owner::HyprFiles);
        let text = std::fs::read_to_string(service_file(data.path())).unwrap();
        assert!(text.contains("\n[D-BUS Service]\nName=org.freedesktop.FileManager1\n"));
        assert!(
            text.ends_with(
                "\nExec=\"/home/u/mes \\$outils/hyprdesk-scout\" --show-in-folder serve\n"
            )
        );
        // Un binaire déplacé : le fichier suit.
        assert!(enable(data.path(), Path::new("/usr/bin/hyprdesk-scout")).unwrap());
        let folder = service_file(data.path()).parent().unwrap().to_owned();
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1);
        assert!(disable(data.path()).unwrap());
        assert_eq!(owner(data.path()).unwrap(), Owner::Nobody);
    }

    #[test]
    fn someone_elses_service_is_kept() {
        let data = tempfile::tempdir().unwrap();
        let file = service_file(data.path());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let theirs = "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/nemo\n";
        std::fs::write(&file, theirs).unwrap();
        assert_eq!(owner(data.path()).unwrap(), Owner::Other);
        assert!(!enable(data.path(), Path::new("/usr/bin/hyprdesk-scout")).unwrap());
        assert!(!disable(data.path()).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    }

    #[test]
    fn relative_program_is_refused() {
        let data = tempfile::tempdir().unwrap();
        assert!(enable(data.path(), Path::new("hyprdesk-scout")).is_err());
        assert_eq!(owner(data.path()).unwrap(), Owner::Nobody);
    }
}
