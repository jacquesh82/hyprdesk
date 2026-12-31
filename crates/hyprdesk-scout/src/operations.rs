use crate::{
    archive::Tool,
    fs::{Cancel, Signal, cancelled, checkpoint, trash_data_path},
    model::valid_name,
    preview::open_regular,
};
use rustix::fs::{Access, AtFlags, CWD, RenameFlags, accessat, renameat_with};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collision {
    Stop,
    Skip,
    KeepBoth,
}

#[derive(Debug, Clone)]
pub enum Operation {
    Create {
        parent: PathBuf,
        name: String,
        directory: bool,
    },
    Rename {
        source: PathBuf,
        name: String,
    },
    Transfer {
        sources: Vec<PathBuf>,
        destination: PathBuf,
        cut: bool,
        collision: Collision,
    },
    Trash(Vec<PathBuf>),
    Restore(Vec<trash::TrashItem>),
    Purge(Vec<trash::TrashItem>),
    EmptyTrash(Vec<TrashSnapshotItem>),
    Erase(Vec<PathBuf>),
    Link {
        source: PathBuf,
        destination: PathBuf,
        symbolic: bool,
    },
    /// Annuler (`redo: false`) ou rétablir des pas de l'historique : chacun
    /// est défait, du dernier au premier, et le pas qui le refait est
    /// rendu (MLG-602).
    History {
        steps: Vec<Step>,
        redo: bool,
    },
    Tags {
        paths: Vec<PathBuf>,
        db: PathBuf,
        tag: String,
        set: bool,
    },
    /// Archive de ces éléments, format d'après l'extension (MLG-564) ;
    /// chiffrée avec ce mot de passe (MLG-586).
    Compress {
        sources: Vec<PathBuf>,
        archive: PathBuf,
        password: Option<crate::backend::Password>,
    },
    /// Chaque archive extraite dans son dossier (MLG-564), avec ce mot de
    /// passe pour les archives chiffrées (MLG-586).
    Extract {
        archives: Vec<PathBuf>,
        password: Option<crate::backend::Password>,
    },
    /// Depuis la fenêtre d'archive (MLG-592) : ces membres (nom brut,
    /// chemin), ou tout si la liste est vide, dans `destination`.
    ExtractPart {
        archive: PathBuf,
        members: Vec<(String, String)>,
        destination: PathBuf,
        password: Option<crate::backend::Password>,
    },
}

impl Operation {
    /// Ce qui s'arrête au milieu d'un élément et en repart ; le reste est
    /// trop bref, ou ne se coupe qu'entre deux éléments.
    pub fn pausable(&self) -> bool {
        matches!(
            self,
            Self::Transfer { .. }
                | Self::Compress { .. }
                | Self::Extract { .. }
                | Self::ExtractPart { .. }
        )
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Transfer { sources, .. } | Self::Trash(sources) | Self::Erase(sources) => {
                sources.len()
            }
            Self::Restore(items) | Self::Purge(items) => items.len(),
            Self::EmptyTrash(items) => items.len(),
            Self::History { steps, .. } => steps.len(),
            Self::Tags { paths, .. } => paths.len(),
            Self::Extract { archives, .. } => archives.len(),
            _ => 1,
        }
    }
}

/// Un pas de l'historique d'annulation (MLG-602) : ce qu'une opération a
/// fait à un élément, de quoi le défaire, et défait, de quoi le refaire.
#[derive(Debug, Clone)]
pub enum Step {
    /// Élément apparu (créé, copié, lié, archivé, restauré) : défait, il va
    /// à la corbeille.
    Created { path: PathBuf, identity: Identity },
    /// Élément déplacé ou renommé de `from` à `path` : défait, il revient.
    Moved {
        from: PathBuf,
        path: PathBuf,
        identity: Identity,
    },
    /// Élément mis à la corbeille depuis `original` : défait, il en revient.
    Trashed {
        original: PathBuf,
        item: trash::TrashItem,
    },
    /// Étiquette posée (`set`) ou retirée : défaite, l'inverse.
    Tagged {
        paths: Vec<PathBuf>,
        db: PathBuf,
        tag: String,
        set: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity(u64, u64, i64, i64);

impl From<&fs::Metadata> for Identity {
    fn from(meta: &fs::Metadata) -> Self {
        Self(meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    }
}

#[derive(Debug, Clone)]
pub struct TrashSnapshotItem {
    item: trash::TrashItem,
    info_identity: Identity,
    data_identity: Option<Identity>,
}

impl TrashSnapshotItem {
    pub(crate) fn capture(item: trash::TrashItem) -> io::Result<Option<Self>> {
        let Some(path) = trash_data_path(&item) else {
            return Ok(None);
        };
        let Some(info_identity) = identity_at(Path::new(&item.id))? else {
            return Ok(None);
        };
        let data_identity = identity_at(&path)?;
        Ok(Some(Self {
            item,
            info_identity,
            data_identity,
        }))
    }

    fn purge(&self) -> io::Result<bool> {
        let Some(path) = trash_data_path(&self.item) else {
            return Ok(false);
        };
        // A different item may have reused this name while confirmation was open.
        if identity_at(Path::new(&self.item.id))? != Some(self.info_identity)
            || identity_at(&path)? != self.data_identity
        {
            return Ok(false);
        }
        trash::os_limited::purge_all([&self.item]).map_err(io::Error::other)?;
        Ok(true)
    }
}

fn identity_at(path: &Path) -> io::Result<Option<Identity>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(Identity::from(&meta))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn trash_snapshot() -> Result<Vec<TrashSnapshotItem>, String> {
    let mut snapshot = Vec::new();
    for item in trash::os_limited::list().map_err(|error| error.to_string())? {
        if let Some(entry) = TrashSnapshotItem::capture(item).map_err(|error| error.to_string())? {
            snapshot.push(entry);
        }
    }
    Ok(snapshot)
}

impl Step {
    /// L'élément `path`, venu de `original` s'il a été déplacé, sinon
    /// apparu ; `None` s'il n'est plus là.
    pub(crate) fn capture(path: PathBuf, original: Option<PathBuf>) -> Option<Self> {
        let identity = (&fs::symlink_metadata(&path).ok()?).into();
        Some(match original {
            Some(from) => Self::Moved {
                from,
                path,
                identity,
            },
            None => Self::Created { path, identity },
        })
    }

    /// L'élément que le pas concerne (pour les messages).
    pub fn path(&self) -> &Path {
        match self {
            Self::Created { path, .. } | Self::Moved { path, .. } => path,
            Self::Trashed { original, .. } => original,
            Self::Tagged { paths, db, .. } => paths.first().unwrap_or(db),
        }
    }

    /// Défait le pas ; rend celui qui le refait (`None` : plus rien à
    /// refaire, comme un fichier vide supprimé faute de corbeille).
    fn revert(self) -> io::Result<Option<Step>> {
        let unchanged = |path: &Path, identity: Identity| -> io::Result<fs::Metadata> {
            let metadata = fs::symlink_metadata(path)?;
            if identity != Identity::from(&metadata) {
                return Err(io::Error::other(
                    "File changed since the operation / Fichier modifié depuis l’opération",
                ));
            }
            Ok(metadata)
        };
        match self {
            Self::Created { path, identity } => {
                let metadata = unchanged(&path, identity)?;
                let since = now_secs();
                match trash::delete(&path) {
                    Ok(()) => Ok(trashed_item(&path, since).map(|item| Self::Trashed {
                        original: path,
                        item,
                    })),
                    // Sans corbeille sur ce volume : un élément vide se
                    // supprime, comme avant ; le reste attend.
                    Err(error) => {
                        let empty = if metadata.is_dir() {
                            fs::read_dir(&path)?.next().is_none()
                        } else {
                            metadata.len() == 0 || metadata.is_symlink()
                        };
                        if !empty {
                            return Err(trash_error(error));
                        }
                        if metadata.is_dir() {
                            fs::remove_dir(&path)?;
                        } else {
                            fs::remove_file(&path)?;
                        }
                        Ok(None)
                    }
                }
            }
            Self::Moved {
                from,
                path,
                identity,
            } => {
                unchanged(&path, identity)?;
                move_noreplace(&path, &from)?;
                Ok(Self::capture(from, Some(path)))
            }
            Self::Trashed { original, item } => {
                restore(&item)?;
                Ok(Self::capture(original, None))
            }
            Self::Tagged {
                paths,
                db,
                tag,
                set,
            } => {
                let store = crate::metadata::Store::open(&db, true).map_err(io::Error::other)?;
                store.toggle(&paths, &tag, !set).map_err(io::Error::other)?;
                Ok(Some(Self::Tagged {
                    paths,
                    db,
                    tag,
                    set: !set,
                }))
            }
        }
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// L'entrée de corbeille de `original`, mise à la corbeille depuis `since`
/// (secondes) : la plus récente.
fn trashed_item(original: &Path, since: i64) -> Option<trash::TrashItem> {
    trashed_items(std::slice::from_ref(&original.to_path_buf()), since)
        .pop()
        .flatten()
}

/// Les entrées de corbeille de `originals` (dans leur ordre), d'une seule
/// lecture de la corbeille.
fn trashed_items(originals: &[PathBuf], since: i64) -> Vec<Option<trash::TrashItem>> {
    let items = trash::os_limited::list().unwrap_or_default();
    originals
        .iter()
        .map(|original| {
            items
                .iter()
                .filter(|item| &item.original_path() == original && item.time_deleted >= since - 2)
                .max_by_key(|item| item.time_deleted)
                .cloned()
        })
        .collect()
}

/// Ce que fait une copie ou un déplacement en ce moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Copy,
    /// La copie est relue et comparée à la source, avant de supprimer
    /// celle-ci.
    Check,
    /// Écriture finale sur le disque, puis suppression de la source.
    Finish,
}

impl Phase {
    /// Pour la ligne d'avancement du processus root.
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn of(code: u8) -> Self {
        match code {
            1 => Self::Check,
            2 => Self::Finish,
            _ => Self::Copy,
        }
    }
}

/// Avancement d'une opération : éléments traités et, pour ce qui se copie,
/// octets écrits sur le total à copier (0 quand rien ne se copie : un
/// déplacement sur le même volume est un simple renommage). Un déplacement
/// vers un autre volume compare ensuite la copie : octets comparés, sur leur
/// total.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub items: usize,
    pub bytes: u64,
    pub total_bytes: u64,
    pub checked: u64,
    pub total_checked: u64,
    pub phase: Phase,
}

impl Progress {
    /// Part faite des octets à copier et à comparer, s'il y en a.
    pub fn share(&self) -> Option<f64> {
        let total = self.total_bytes + self.total_checked;
        (total > 0).then(|| (self.bytes + self.checked) as f64 / total as f64)
    }

    fn items(items: usize) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub completed: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
    /// L'arrêt vient d'un refus d'accès : l'opération peut être reprise en
    /// administrateur (`Privileged::retry`).
    pub denied: bool,
    /// Archives laissées de côté faute du bon mot de passe (MLG-586), et
    /// si un mot de passe donné était faux.
    pub locked: Vec<PathBuf>,
    pub wrong_password: bool,
    /// Pas faits (opération ordinaire) ou qui refont ce qui vient d'être
    /// défait (historique).
    pub undo: Vec<Step>,
    /// L'opération venait de l'historique : `Some(true)` rétablie,
    /// `Some(false)` annulée.
    pub history: Option<bool>,
    pub relocations: Vec<(PathBuf, PathBuf)>,
}

pub fn execute(operation: Operation, cancel: &Cancel, mut report: impl FnMut(Progress)) -> Outcome {
    let mut outcome = Outcome::default();
    let mut history = None;
    let mut trash_steps = Vec::new();
    let (mut locked, mut wrong_password) = (Vec::new(), false);
    let mut apply = |path: &Path, result: io::Result<Option<Step>>| -> bool {
        match result {
            Ok(undo) => {
                outcome.completed += 1;
                if let Some(Step::Moved { from, path, .. }) = &undo {
                    outcome.relocations.push((from.clone(), path.clone()));
                }
                outcome.undo.extend(undo);
                report(Progress::items(outcome.completed + outcome.skipped));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                outcome.cancelled = true;
                return false;
            }
            Err(e) => {
                outcome.denied = denied(&e);
                outcome.errors.push(format!("{} · {e}", path.display()));
                return false;
            }
        }
        true
    };
    match operation {
        Operation::Create {
            parent,
            name,
            directory,
        } => {
            let result = child(&parent, &name).and_then(|target| {
                if directory {
                    fs::create_dir(&target)?;
                } else {
                    fs::File::create_new(&target)?;
                }
                Ok(Step::capture(target, None))
            });
            apply(&parent, result);
        }
        Operation::Rename { source, name } => {
            let result = source
                .parent()
                .ok_or_else(|| io::Error::other("Missing parent"))
                .and_then(|parent| {
                    let target = child(parent, &name)?;
                    if target == source {
                        return Ok(None);
                    }
                    move_noreplace(&source, &target)?;
                    Ok(Step::capture(target, Some(source.clone())))
                });
            apply(&source, result);
        }
        Operation::Transfer {
            sources,
            destination,
            cut,
            collision,
        } => {
            return transfer_all(sources, &destination, cut, collision, cancel, report);
        }
        Operation::Trash(paths) => {
            let since = now_secs();
            let mut trashed = Vec::new();
            for path in paths {
                let result =
                    cancelled(cancel).and_then(|_| trash::delete(&path).map_err(trash_error));
                let ok = result.is_ok();
                if !apply(&path, result.map(|_| None)) {
                    break;
                }
                if ok {
                    trashed.push(path);
                }
            }
            // De quoi les rendre (MLG-602) : leurs entrées de corbeille,
            // d'une seule lecture.
            if !trashed.is_empty() {
                for (original, item) in trashed.iter().zip(trashed_items(&trashed, since)) {
                    if let Some(item) = item {
                        trash_steps.push(Step::Trashed {
                            original: original.clone(),
                            item,
                        });
                    }
                }
            }
        }
        Operation::Restore(items) => {
            for item in items {
                let original = item.original_path();
                let result = cancelled(cancel)
                    .and_then(|_| restore(&item))
                    .map(|_| Step::capture(original.clone(), None));
                if !apply(&original, result) {
                    break;
                }
            }
        }
        Operation::Purge(items) => {
            for item in items {
                let original = item.original_path();
                let result = cancelled(cancel)
                    .and_then(|_| trash::os_limited::purge_all([item]).map_err(io::Error::other));
                if !apply(&original, result.map(|_| None)) {
                    break;
                }
            }
        }
        Operation::EmptyTrash(items) => {
            for entry in items {
                if cancelled(cancel).is_err() {
                    outcome.cancelled = true;
                    break;
                }
                match entry.purge() {
                    Ok(true) => outcome.completed += 1,
                    Ok(false) => outcome.skipped += 1,
                    Err(error) => outcome.errors.push(format!(
                        "{} · {error}",
                        entry.item.original_path().display()
                    )),
                }
                report(Progress::items(
                    outcome.completed + outcome.skipped + outcome.errors.len(),
                ));
            }
        }
        Operation::Erase(paths) => {
            for path in paths {
                let result = cancelled(cancel).and_then(|_| {
                    if path.file_name().is_none() {
                        return Err(io::Error::other("Invalid target"));
                    }
                    if fs::symlink_metadata(&path)?.is_dir() {
                        fs::remove_dir_all(&path)
                    } else {
                        fs::remove_file(&path)
                    }
                });
                if !apply(&path, result.map(|_| None)) {
                    break;
                }
            }
        }
        Operation::Link {
            source,
            destination,
            symbolic,
        } => {
            let result = if symbolic {
                std::os::unix::fs::symlink(&source, &destination)
            } else {
                fs::hard_link(&source, &destination)
            };
            apply(
                &destination,
                result.map(|_| Step::capture(destination.clone(), None)),
            );
        }
        Operation::History { steps, redo } => {
            history = Some(redo);
            for step in steps.into_iter().rev() {
                let path = step.path().to_path_buf();
                if !apply(&path, cancelled(cancel).and_then(|_| step.revert())) {
                    break;
                }
            }
        }
        Operation::Tags {
            paths,
            db,
            tag,
            set,
        } => match crate::metadata::Store::open(&db, true) {
            Ok(store) => {
                for path in paths {
                    let result = cancelled(cancel).and_then(|_| {
                        store
                            .toggle(std::slice::from_ref(&path), &tag, set)
                            .map_err(io::Error::other)
                    });
                    let step = Step::Tagged {
                        paths: vec![path.clone()],
                        db: db.clone(),
                        tag: tag.clone(),
                        set,
                    };
                    if !apply(&path, result.map(|_| Some(step))) {
                        break;
                    }
                }
            }
            Err(error) => {
                apply(&db, Err(io::Error::other(error)));
            }
        },
        Operation::Compress {
            sources,
            archive,
            password,
        } => {
            let password = password.as_ref().map(|p| p.get());
            let result = crate::archive::compress(&sources, &archive, password, cancel)
                .map(|placed| Step::capture(placed, None));
            apply(&archive, result);
        }
        Operation::ExtractPart {
            archive,
            members,
            destination,
            password,
        } => {
            let password = password.as_ref().map(|p| p.get());
            let result = if members.is_empty() {
                crate::archive::extract_to(&archive, &destination, password, cancel).map(|_| ())
            } else {
                crate::archive_content::extract_members(
                    &archive,
                    &members,
                    &destination,
                    password,
                    cancel,
                )
                .map(|_| ())
            };
            // Verrouillée : la fenêtre d'archive redemande le mot de passe
            // (pas la demande d'« Extraire ici », qui reprendrait tout).
            if let Err(error) = &result
                && let Some(lock) = crate::archive::locked(error)
            {
                wrong_password |= lock.wrong;
            }
            apply(&archive, result.map(|_| None));
        }
        Operation::Extract { archives, password } => {
            let password = password.as_ref().map(|p| p.get());
            for archive in archives {
                // Un dossier extrait ne s'annule pas : son contenu peut
                // changer avant (comme une copie de dossier).
                let result = crate::archive::extract(&archive, password, cancel);
                // Verrouillée : gardée pour la demande de mot de passe, les
                // autres archives continuent.
                if let Err(error) = &result
                    && let Some(lock) = crate::archive::locked(error)
                {
                    wrong_password |= lock.wrong;
                    locked.push(archive);
                    continue;
                }
                if !apply(&archive, result.map(|_| None)) {
                    break;
                }
            }
        }
    }
    outcome.locked = locked;
    outcome.wrong_password = wrong_password;
    outcome.undo.extend(trash_steps);
    outcome.history = history;
    outcome
}

fn restore(item: &trash::TrashItem) -> io::Result<()> {
    let source = trash_data_path(item).ok_or_else(|| io::Error::other("Invalid trash entry"))?;
    if !item.original_parent.is_absolute()
        || item
            .original_parent
            .components()
            .any(|c| c == Component::ParentDir)
        || Path::new(&item.name).file_name() != Some(item.name.as_os_str())
    {
        return Err(io::Error::other("Invalid original path"));
    }
    fs::create_dir_all(&item.original_parent)?;
    move_noreplace(&source, &item.original_path())?;
    fs::remove_file(&item.id)
}

fn child(parent: &Path, name: &str) -> io::Result<PathBuf> {
    if valid_name(name) {
        Ok(parent.join(name))
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid name / Nom invalide",
        ))
    }
}

pub(crate) fn move_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(Into::into)
}

fn transfer_all(
    sources: Vec<PathBuf>,
    destination: &Path,
    cut: bool,
    collision: Collision,
    cancel: &Signal,
    mut report: impl FnMut(Progress),
) -> Outcome {
    let mut outcome = Outcome::default();
    let directory = match destination.canonicalize() {
        Ok(directory) => directory,
        Err(error) => {
            outcome
                .errors
                .push(format!("{} · {error}", destination.display()));
            return outcome;
        }
    };
    // Volume à copier : tout, sauf ce qu'un déplacement sur le même volume
    // renomme sans rien écrire.
    let volume = fs::metadata(&directory).map(|meta| meta.dev()).ok();
    let loads: Vec<(u64, u64)> = sources
        .iter()
        .map(|source| {
            let meta = fs::symlink_metadata(source).ok();
            let renamed = cut && meta.as_ref().is_some_and(|meta| Some(meta.dev()) == volume);
            if renamed {
                return (0, 0);
            }
            let size = tree_size(source, cancel);
            // Déplacé, un dossier est comparé une fois, un fichier deux (la
            // seconde juste avant de supprimer la source).
            let passes = match meta {
                Some(meta) if cut => 1 + u64::from(!meta.is_dir()),
                _ => 0,
            };
            (size, size * passes)
        })
        .collect();
    let mut progress = Progress {
        total_bytes: loads.iter().map(|load| load.0).sum(),
        total_checked: loads.iter().map(|load| load.1).sum(),
        ..Progress::default()
    };
    report(progress);
    for (source, (size, checks)) in sources.into_iter().zip(loads) {
        let (bytes, checked) = (progress.bytes + size, progress.checked + checks);
        let base = progress.bytes;
        let result = {
            let mut last = Instant::now();
            let mut advance = |step: Advance| {
                let phase = progress.phase;
                match step {
                    Advance::Copied(copied) => {
                        progress.phase = Phase::Copy;
                        progress.bytes = base + copied.min(size);
                    }
                    Advance::Checked(more) => {
                        progress.phase = Phase::Check;
                        progress.checked = (progress.checked + more).min(checked);
                    }
                    Advance::Finishing => progress.phase = Phase::Finish,
                }
                // La comparaison avance par petits blocs.
                if progress.phase != phase || last.elapsed() >= Duration::from_millis(200) {
                    last = Instant::now();
                    report(progress);
                }
            };
            transfer(&source, &directory, cut, collision, cancel, &mut advance)
        };
        if matches!(result, Ok(Transfer::Skipped)) {
            // Rien n'a été copié : compté fait, il fausserait la vitesse.
            progress.total_bytes -= size;
            progress.total_checked -= checks;
        } else {
            progress.bytes = bytes;
            progress.checked = checked;
        }
        progress.phase = Phase::Copy;
        match result {
            Ok(Transfer::Applied(undo)) => {
                outcome.completed += 1;
                if let Some(Step::Moved { from, path, .. }) = &undo {
                    outcome.relocations.push((from.clone(), path.clone()));
                }
                outcome.undo.extend(undo);
            }
            Ok(Transfer::Moved(target)) => {
                outcome.completed += 1;
                outcome.relocations.push((source, target));
            }
            Ok(Transfer::Skipped) => outcome.skipped += 1,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                outcome.cancelled = true;
                break;
            }
            Err(error) => {
                outcome.denied = denied(&error);
                outcome
                    .errors
                    .push(format!("{} · {error}", source.display()));
                break;
            }
        }
        progress.items = outcome.completed + outcome.skipped;
        report(progress);
    }
    outcome
}

/// Ce qu'une copie dit de son avancement.
#[derive(Clone, Copy)]
enum Advance {
    /// Octets copiés de la source en cours.
    Copied(u64),
    /// Octets comparés de plus.
    Checked(u64),
    Finishing,
}

/// Place d'un fichier sur le disque : un fichier creux (l'image d'une
/// machine virtuelle) ne se copie que pour ses données. Certains systèmes de
/// fichiers ne la disent pas : sa taille, alors.
fn on_disk(meta: &fs::Metadata) -> u64 {
    match meta.blocks() * 512 {
        0 => meta.len(),
        used => used.min(meta.len()),
    }
}

/// Place d'un fichier ou d'une arborescence (liens non suivis). Les
/// éléments illisibles comptent pour rien : c'est une estimation.
fn tree_size(path: &Path, cancel: &Signal) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return on_disk(&meta);
    }
    let mut total = 0;
    let mut folders = vec![path.to_path_buf()];
    while let Some(folder) = folders.pop() {
        if cancelled(cancel).is_err() {
            break;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => folders.push(entry.path()),
                Ok(meta) => total += on_disk(&meta),
                Err(_) => {}
            }
        }
    }
    total
}

enum Transfer {
    Applied(Option<Step>),
    /// Déplacé d'un volume à l'autre : la source est supprimée, un simple
    /// renommage ne le défait pas.
    Moved(PathBuf),
    Skipped,
}

fn transfer(
    source: &Path,
    directory: &Path,
    cut: bool,
    collision: Collision,
    cancel: &Signal,
    advance: &mut dyn FnMut(Advance),
) -> io::Result<Transfer> {
    checkpoint(cancel)?;
    let name = source
        .file_name()
        .ok_or_else(|| io::Error::other("Invalid source name"))?;
    let metadata = fs::symlink_metadata(source)?;
    if metadata.is_dir() && directory.starts_with(source.canonicalize()?) {
        return Err(io::Error::other(
            "Destination is inside the source / Destination dans le dossier source",
        ));
    }
    let source_parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Missing source directory"))?
        .canonicalize()?;
    if cut && source_parent == directory {
        return Ok(Transfer::Skipped);
    }
    let mut staged: Option<tempfile::TempDir> = None;
    let mut cross_device = false;
    let mut entries = Vec::new();
    for index in 0..10_000 {
        checkpoint(cancel)?;
        let target = directory.join(unique_name(name, index));
        match fs::symlink_metadata(&target) {
            Ok(_) => match collision {
                Collision::Skip => return Ok(Transfer::Skipped),
                Collision::KeepBoth => continue,
                Collision::Stop => {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        target.display().to_string(),
                    ));
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if cut && !cross_device {
            match move_noreplace(source, &target) {
                Ok(()) => {
                    return Ok(Transfer::Applied(Step::capture(
                        target,
                        Some(source.to_path_buf()),
                    )));
                }
                Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
                    check_removable(source, cancel)?;
                    cross_device = true;
                }
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && collision == Collision::KeepBoth =>
                {
                    continue;
                }
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && collision == Collision::Skip =>
                {
                    return Ok(Transfer::Skipped);
                }
                Err(error) => return Err(error),
            }
        }
        let item = match &staged {
            Some(stage) => stage.path().join("item"),
            None => {
                let stage = tempfile::Builder::new()
                    .prefix(".hyprfiles-copy-")
                    .tempdir_in(directory)?;
                let item = stage.path().join("item");
                copy(source, &item, cancel, advance)?;
                staged = Some(stage);
                item
            }
        };
        if cross_device {
            if metadata.is_dir() {
                entries = verify_tree(source, &item, cancel, advance)?;
            } else {
                verify(source, &item, &metadata, cancel, advance)?;
            }
        }
        checkpoint(cancel)?;
        match move_noreplace(&item, &target) {
            Ok(()) => {
                if cross_device {
                    finish_cross_volume_move(source, &target, &metadata, &entries, cancel, advance)
                        .map_err(|e| {
                            io::Error::other(format!("Copy kept / Copie conservée · {e}"))
                        })?;
                    return Ok(Transfer::Moved(target));
                }
                // Défaite, la copie va à la corbeille (MLG-602) : un dossier
                // copié s'annule aussi, sans rien perdre de ce qui y aurait
                // changé depuis.
                return Ok(Transfer::Applied(Step::capture(target, None)));
            }
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && collision == Collision::KeepBoth => {}
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists && collision == Collision::Skip =>
            {
                return Ok(Transfer::Skipped);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available name / Aucun nom disponible",
    ))
}

fn unique_name(name: &OsStr, index: usize) -> OsString {
    if index == 0 {
        return name.to_os_string();
    }
    let path = Path::new(name);
    let mut result = path.file_stem().unwrap_or(name).to_os_string();
    result.push(format!(" ({index})"));
    if let Some(extension) = path.extension() {
        result.push(".");
        result.push(extension);
    }
    result
}

fn copy(
    source: &Path,
    target: &Path,
    cancel: &Signal,
    advance: &mut dyn FnMut(Advance),
) -> io::Result<()> {
    let error_log = tempfile::tempfile()?;
    // Messages de cp en anglais : « Permission denied » se reconnaît.
    let mut command = Command::new("cp");
    command
        .env("LC_ALL", "C")
        .args(["--archive", "--reflink=auto", "--"])
        .arg(source)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(error_log.try_clone()?);
    let mut process = Tool::spawn(&mut command)?;
    // Ce que cp a déjà écrit, relevé à intervalle : au moins 250 ms, et
    // quatre fois la durée du relevé, pour ne pas ralentir une grosse copie.
    let mut next = Instant::now() + Duration::from_millis(250);
    loop {
        // Suspendu avec l'opération : il n'avance plus, rien à relever.
        let status = process.poll(cancel)?;
        if status.is_none() && !cancel.paused() && Instant::now() >= next {
            let start = Instant::now();
            advance(Advance::Copied(tree_size(target, cancel)));
            next = Instant::now() + (start.elapsed() * 4).max(Duration::from_millis(250));
        }
        match status {
            Some(status) if status.success() => {
                advance(Advance::Copied(tree_size(target, cancel)));
                return Ok(());
            }
            Some(status) => {
                use std::io::{Seek, SeekFrom};
                let mut log = error_log;
                log.seek(SeekFrom::Start(0))?;
                let mut bytes = Vec::new();
                log.take(2048).read_to_end(&mut bytes)?;
                let message = String::from_utf8_lossy(&bytes);
                let kind = if message.contains("Permission denied")
                    || message.contains("Operation not permitted")
                {
                    io::ErrorKind::PermissionDenied
                } else {
                    io::ErrorKind::Other
                };
                return Err(io::Error::new(
                    kind,
                    format!("{status} · {}", message.trim()),
                ));
            }
            None => thread::sleep(Duration::from_millis(35)),
        }
    }
}

/// Passe sur chaque élément de `root`, chemin relatif (vide pour `root`),
/// liens non suivis. L'erreur dit l'élément en cause.
fn walk(
    root: &Path,
    cancel: &Signal,
    visit: &mut dyn FnMut(&Path, &fs::Metadata) -> io::Result<()>,
) -> io::Result<()> {
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        checkpoint(cancel)?;
        let path = under(root, &relative);
        (|| {
            let metadata = fs::symlink_metadata(&path)?;
            visit(&relative, &metadata)?;
            if metadata.is_dir() {
                for entry in fs::read_dir(&path)? {
                    pending.push(relative.join(entry?.file_name()));
                }
            }
            Ok(())
        })()
        .map_err(|error: io::Error| {
            if relative.as_os_str().is_empty() {
                error
            } else {
                io::Error::new(error.kind(), format!("{} · {error}", relative.display()))
            }
        })?;
    }
    Ok(())
}

/// `root.join("")` finirait par « / », qui suit un lien.
fn under(root: &Path, relative: &Path) -> PathBuf {
    if relative.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(relative)
    }
}

/// Avant de copier vers un autre volume : tout doit pouvoir être lu, puis
/// retiré. Un refus se dit ainsi tout de suite, et la reprise en
/// administrateur est proposée, au lieu d'arriver après une longue copie.
fn check_removable(source: &Path, cancel: &Signal) -> io::Result<()> {
    let access = |path: &Path, access: Access| accessat(CWD, path, access, AtFlags::empty());
    if let Some(parent) = source.parent() {
        access(parent, Access::WRITE_OK | Access::EXEC_OK)?;
    }
    let volume = fs::symlink_metadata(source)?.dev();
    walk(source, cancel, &mut |relative, metadata| {
        // Un disque monté dans le dossier serait vidé avec lui.
        if metadata.dev() != volume {
            return Err(io::Error::other(
                "Another volume is inside the folder / Le dossier contient un autre volume",
            ));
        }
        let path = under(source, relative);
        if metadata.is_dir() {
            access(&path, Access::READ_OK | Access::WRITE_OK | Access::EXEC_OK)?;
        } else if metadata.is_file() {
            access(&path, Access::READ_OK)?;
        }
        Ok(())
    })
}

/// Compare la copie d'un dossier à sa source, élément par élément, et
/// l'écrit sur le disque. Rend ce qui a été comparé (voir
/// `tree_identities`).
fn verify_tree(
    source: &Path,
    target: &Path,
    cancel: &Signal,
    advance: &mut dyn FnMut(Advance),
) -> io::Result<Vec<(PathBuf, Identity)>> {
    let mut entries = Vec::new();
    walk(source, cancel, &mut |relative, metadata| {
        compare(
            &under(source, relative),
            &under(target, relative),
            metadata,
            cancel,
            advance,
        )?;
        if !relative.as_os_str().is_empty() {
            entries.push((relative.to_path_buf(), metadata.into()));
        }
        Ok(())
    })?;
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    advance(Advance::Finishing);
    // Une fois pour tout le volume : fichier par fichier, un dossier de
    // milliers de petits fichiers prendrait des minutes.
    rustix::fs::syncfs(fs::File::open(target)?)?;
    Ok(entries)
}

/// Le contenu d'un dossier et l'identité de chaque élément, triés. Sans le
/// dossier lui-même : le déplacer change sa date.
fn tree_identities(root: &Path, cancel: &Signal) -> io::Result<Vec<(PathBuf, Identity)>> {
    let mut entries = Vec::new();
    walk(root, cancel, &mut |relative, metadata| {
        if !relative.as_os_str().is_empty() {
            entries.push((relative.to_path_buf(), metadata.into()));
        }
        Ok(())
    })?;
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

fn finish_cross_volume_move(
    source: &Path,
    target: &Path,
    original: &fs::Metadata,
    entries: &[(PathBuf, Identity)],
    cancel: &Signal,
    advance: &mut dyn FnMut(Advance),
) -> io::Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("Missing destination directory"))?;
    fs::File::open(parent)?.sync_all()?;
    checkpoint(cancel)?;
    if Identity::from(&fs::symlink_metadata(source)?) != Identity::from(original) {
        return Err(io::Error::other("Source changed / Source modifiée"));
    }
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Missing source directory"))?;
    let stage = tempfile::Builder::new()
        .prefix(".hyprfiles-source-")
        .tempdir_in(parent)?;
    let staged_source = stage.path().join("source");
    move_noreplace(source, &staged_source)?;
    let result = (|| {
        let current = fs::symlink_metadata(&staged_source)?;
        if (current.dev(), current.ino()) != (original.dev(), original.ino()) {
            return Err(io::Error::other(
                "Source was replaced / La source a été remplacée",
            ));
        }
        if current.is_dir() {
            // Le contenu vient d'être comparé : il suffit que rien n'ait
            // bougé depuis.
            if tree_identities(&staged_source, cancel)? != entries
                || !fs::symlink_metadata(target)?.is_dir()
            {
                return Err(io::Error::other("Source changed / Source modifiée"));
            }
            checkpoint(cancel)?;
            return fs::remove_dir_all(&staged_source);
        }
        verify(&staged_source, target, &current, cancel, advance)?;
        checkpoint(cancel)?;
        fs::remove_file(&staged_source)
    })();
    if let Err(error) = result {
        if let Err(restore_error) = move_noreplace(&staged_source, source) {
            let recovery = stage.keep();
            return Err(io::Error::other(format!(
                "{} · {error} · {restore_error}",
                recovery.join("source").display()
            )));
        }
        return Err(error);
    }
    Ok(())
}

fn xattrs(path: &Path) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
    let mut names = vec![0; 65_536];
    let count = match rustix::fs::llistxattr(path, names.as_mut_slice()) {
        Ok(count) => count,
        Err(rustix::io::Errno::NOTSUP) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut values = Vec::new();
    for name in names[..count]
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
    {
        let mut value = vec![0; 65_536];
        let count = rustix::fs::lgetxattr(path, OsStr::from_bytes(name), value.as_mut_slice())?;
        value.truncate(count);
        values.push((name.to_vec(), value));
    }
    values.sort_unstable();
    Ok(values)
}

/// Compare la copie à sa source, puis l'écrit sur le disque.
fn verify(
    source: &Path,
    target: &Path,
    original: &fs::Metadata,
    cancel: &Signal,
    advance: &mut dyn FnMut(Advance),
) -> io::Result<()> {
    compare(source, target, original, cancel, advance)?;
    if original.is_file() {
        advance(Advance::Finishing);
        open_regular(target)?.sync_all()?;
    }
    Ok(())
}

/// Métadonnées, attributs étendus, puis contenu : octets d'un fichier, cible
/// d'un lien. Un dossier se compare sans ce qu'il contient.
fn compare(
    source: &Path,
    target: &Path,
    original: &fs::Metadata,
    cancel: &Signal,
    advance: &mut dyn FnMut(Advance),
) -> io::Result<()> {
    let copied = fs::symlink_metadata(target)?;
    if (
        original.mode(),
        original.uid(),
        original.gid(),
        original.mtime(),
        original.mtime_nsec(),
    ) != (
        copied.mode(),
        copied.uid(),
        copied.gid(),
        copied.mtime(),
        copied.mtime_nsec(),
    ) || xattrs(source)? != xattrs(target)?
    {
        return Err(io::Error::other(
            "Metadata could not be preserved / Métadonnées non préservées",
        ));
    }
    if original.is_symlink() {
        if fs::read_link(source)? != fs::read_link(target)? {
            return Err(io::Error::other("Link changed / Lien modifié"));
        }
    } else if original.is_file() {
        let mut source_file = open_regular(source)?;
        let mut target_file = open_regular(target)?;
        if source_file.metadata()?.len() != target_file.metadata()?.len() {
            return Err(io::Error::other("Size mismatch / Tailles différentes"));
        }
        let mut a = vec![0; 128 * 1024];
        let mut b = vec![0; 128 * 1024];
        let zeros = vec![0; 128 * 1024];
        let mut left = on_disk(original);
        loop {
            checkpoint(cancel)?;
            let count = source_file.read(&mut a)?;
            target_file.read_exact(&mut b[..count])?;
            if a[..count] != b[..count] {
                return Err(io::Error::other("Content mismatch / Contenu différent"));
            }
            if count == 0 {
                break;
            }
            // Les trous se lisent sans passer par le disque : ils ne
            // comptent pas dans l'avancement.
            let read = if a[..count] == zeros[..count] {
                0
            } else {
                left.min(count as u64)
            };
            left -= read;
            advance(Advance::Checked(read));
        }
        advance(Advance::Checked(left));
    }
    if Identity::from(&fs::symlink_metadata(source)?) != Identity::from(original) {
        return Err(io::Error::other("Source changed / Source modifiée"));
    }
    Ok(())
}

/// Refus d'accès : droits du fichier (EACCES) ou de l'opération (EPERM).
fn denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
        || matches!(error.raw_os_error(), Some(libc::EACCES | libc::EPERM))
}

/// Garde la nature d'une erreur de la corbeille : un refus d'accès reste un
/// refus, l'opération peut alors être reprise en administrateur.
fn trash_error(error: trash::Error) -> io::Error {
    match error {
        trash::Error::FileSystem { path, source } => {
            io::Error::new(source.kind(), format!("{} · {source}", path.display()))
        }
        other => {
            let message = other.to_string();
            if message.contains("os error 13") || message.contains("os error 1)") {
                io::Error::new(io::ErrorKind::PermissionDenied, message)
            } else {
                io::Error::other(message)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un fichier changé ou ajouté après la comparaison : la source revient
    /// à sa place, entière, et la copie reste.
    #[test]
    fn a_folder_changed_after_the_check_is_not_removed() {
        for (name, content) in [("dedans/a.txt", "modifié"), ("dedans/b.txt", "ajouté")] {
            let root = tempfile::tempdir().unwrap();
            let (source, target) = (root.path().join("source"), root.path().join("copie"));
            fs::create_dir_all(source.join("dedans")).unwrap();
            fs::write(source.join("dedans/a.txt"), "avant").unwrap();
            let cancel = Signal::default();
            copy(&source, &target, &cancel, &mut |_| {}).unwrap();
            let entries = verify_tree(&source, &target, &cancel, &mut |_| {}).unwrap();
            let original = fs::symlink_metadata(&source).unwrap();

            fs::write(source.join(name), content).unwrap();
            finish_cross_volume_move(&source, &target, &original, &entries, &cancel, &mut |_| {})
                .unwrap_err();
            assert_eq!(fs::read_to_string(source.join(name)).unwrap(), content);
            assert_eq!(
                fs::read_to_string(target.join("dedans/a.txt")).unwrap(),
                "avant"
            );
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn a_copy_that_differs_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let (source, target) = (root.path().join("source"), root.path().join("copie"));
        fs::create_dir(&source).unwrap();
        fs::write(source.join("a.txt"), "avant").unwrap();
        let cancel = Signal::default();
        copy(&source, &target, &cancel, &mut |_| {}).unwrap();
        let date = fs::metadata(source.join("a.txt"))
            .unwrap()
            .modified()
            .unwrap();
        fs::write(target.join("a.txt"), "aprés").unwrap();
        fs::File::options()
            .write(true)
            .open(target.join("a.txt"))
            .unwrap()
            .set_modified(date)
            .unwrap();
        let error = verify_tree(&source, &target, &cancel, &mut |_| {}).unwrap_err();
        assert!(error.to_string().starts_with("a.txt · "), "{error}");
    }
}
