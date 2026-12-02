//! Utilitaires système repris de hyprdesk (`src/procfs.rs`, `src/policy.rs`),
//! pour que la crate tienne seule : les processus de l'utilisateur courant,
//! le dossier d'exécution privé, l'écriture de fichiers 0600.
//!
//! Mêmes garanties que chez hyprdesk : un dossier d'exécution d'un autre
//! compte, ouvert à d'autres ou remplacé par un lien est refusé ; un fichier
//! privé est créé en 0600, sans suivre de lien, puis renommé d'un coup.

use std::path::{Path, PathBuf};

// ——— processus de l'utilisateur (src/procfs.rs) ———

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

/// Uid de ce processus (effectif).
pub fn my_uid() -> u32 {
    // SAFETY : geteuid n'échoue pas.
    unsafe { libc::geteuid() }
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

// ——— dossier d'exécution et fichiers privés (src/policy.rs) ———

/// Dossier d'exécution privé de l'utilisateur, vérifié (propriétaire, 0700).
pub fn runtime_dir() -> Result<PathBuf, String> {
    // SAFETY : getuid ne peut pas échouer.
    let uid = unsafe { libc::getuid() };
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{uid}")));
    check_private(&dir, uid)?;
    Ok(dir)
}

fn check_private(dir: &Path, uid: u32) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    // symlink_metadata : un lien posé à la place du dossier est refusé.
    let meta = std::fs::symlink_metadata(dir).map_err(|e| {
        format!(
            "dossier d'exécution {} indisponible ({e}) : XDG_RUNTIME_DIR requis",
            dir.display()
        )
    })?;
    if !meta.is_dir() {
        return Err(format!("{} n'est pas un dossier", dir.display()));
    }
    if meta.uid() != uid {
        return Err(format!(
            "{} n'appartient pas à l'utilisateur",
            dir.display()
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(format!("{} est ouvert à d'autres comptes", dir.display()));
    }
    Ok(())
}

fn private_dir(dir: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("{} : {e}", dir.display())),
    }
    // SAFETY : getuid ne peut pas échouer.
    let uid = unsafe { libc::getuid() };
    if let Ok(m) = std::fs::symlink_metadata(dir)
        && m.is_dir()
        && m.uid() == uid
        && m.mode() & 0o077 != 0
    {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    check_private(dir, uid)?;
    Ok(dir.to_path_buf())
}

/// Dossier d'exécution pour les fichiers d'état (états de la barre, verrou
/// d'instance, sockets) : [`runtime_dir`], sinon — session lancée sans
/// logind — `/tmp/hyprdesk-<uid>`, créé en 0700 et vérifié (propriétaire,
/// mode, pas de lien) : un dossier préparé par un autre compte est refusé.
pub fn private_runtime() -> Result<PathBuf, String> {
    runtime_dir().or_else(|_| {
        // SAFETY : getuid ne peut pas échouer.
        let uid = unsafe { libc::getuid() };
        private_dir(&PathBuf::from(format!("/tmp/hyprdesk-{uid}")))
    })
}

/// [`private_runtime`], ou un chemin inutilisable : écrire y échoue
/// proprement plutôt que de tomber dans un dossier partagé.
pub fn private_runtime_or_unusable() -> PathBuf {
    private_runtime().unwrap_or_else(|e| {
        eprintln!("hyprdesk-index : {e}");
        PathBuf::from("/nonexistent/hyprdesk-runtime")
    })
}

/// Crée un fichier privé (0600) de façon exclusive, sans suivre de lien.
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    // lecture aussi : la base de l'index sur fichier s'écrit en partie par
    // une projection partagée, qui exige un descripteur O_RDWR (MLG-501)
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

/// Écrit `data` dans `path` par un fichier temporaire 0600 du même dossier,
/// puis renommage atomique.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    write_private_avec(path, |f| f.write_all(data))
}

/// [`write_private`] dont le contenu est écrit en flux par `ecrire` dans le
/// fichier temporaire : rien n'est assemblé en mémoire (snapshot de
/// l'index, MLG-497).
pub fn write_private_avec(
    path: &Path,
    ecrire: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let r = create_private(&tmp).and_then(|mut f| {
        ecrire(&mut f)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    });
    // un échec (disque plein…) ne laisse pas de demi-fichier derrière lui
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}
