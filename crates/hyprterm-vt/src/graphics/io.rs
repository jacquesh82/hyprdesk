// Portage de la lecture des fichiers de kitty/graphics.c et de la règle
// d'accès de kitty/utils.py (is_ok_to_read_image_path,
// is_ok_to_read_image_file, is_path_in_temp_dir) — Copyright (C) 2017-2026
// Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Accès aux fichiers du protocole graphique (`t=f`, `t=t`, `t=s`).
//!
//! L'écran n'ouvre rien lui-même : il demande les octets à un
//! [`GraphicsIo`] fourni par l'appelant
//! ([`Screen::set_graphics_io`](crate::Screen::set_graphics_io)). Par
//! défaut, c'est [`Unsupported`], qui refuse tout. [`system`] rend
//! l'implémentation du système : fichiers et mémoire partagée sous Unix,
//! [`Unsupported`] ailleurs.

/// Support par lequel le programme transmet l'image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    /// `t=f` : fichier.
    File,
    /// `t=t` : fichier temporaire, à supprimer une fois ouvert.
    TemporaryFile,
    /// `t=s` : objet de mémoire partagée, à supprimer une fois ouvert.
    SharedMemory,
}

/// Lecture demandée par un programme. Le nom n'est pas sûr.
#[derive(Debug, Clone, Copy)]
pub struct ReadRequest<'a> {
    pub medium: Medium,
    /// Chemin ou nom de l'objet, tel que reçu.
    pub name: &'a [u8],
    /// Octets à lire ; 0 : jusqu'à la fin.
    pub size: usize,
    pub offset: u64,
    /// Au plus ce nombre d'octets, quelle que soit `size`.
    pub max: usize,
}

/// Ce qui lit les images transmises par fichier ou mémoire partagée.
pub trait GraphicsIo: Send + Sync {
    /// Rend au plus `req.max` octets (moins si le fichier est plus court).
    ///
    /// L'erreur ne sert qu'au journal : le programme reçoit toujours la même
    /// réponse, pour ne rien apprendre du système de fichiers.
    fn read(&mut self, req: &ReadRequest<'_>) -> Result<Vec<u8>, String>;
}

/// Aucun accès : seule la transmission directe (`t=d`) marche.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unsupported;

impl GraphicsIo for Unsupported {
    fn read(&mut self, _req: &ReadRequest<'_>) -> Result<Vec<u8>, String> {
        Err("image files are not supported".to_owned())
    }
}

/// Implémentation du système.
pub fn system() -> Box<dyn GraphicsIo> {
    #[cfg(unix)]
    {
        Box::new(unix::UnixIo)
    }
    #[cfg(not(unix))]
    {
        Box::new(Unsupported)
    }
}

#[cfg(unix)]
pub mod unix {
    //! Fichiers et mémoire partagée POSIX.

    use super::{GraphicsIo, Medium, ReadRequest};
    use rustix::fs::{Mode, OFlags};
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::ErrorKind;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{FileExt, MetadataExt};
    use std::path::{Component, Path, PathBuf};

    /// Lit les fichiers ordinaires hors de `/proc`, `/sys` et `/dev` (sauf
    /// `/dev/shm`), et les objets de mémoire partagée.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct UnixIo;

    /// Chemin réel, si la règle d'accès permet de le lire. Seul le chemin
    /// compte : ouvrir un fichier, ou échouer à l'ouvrir, dit déjà quelque
    /// chose de lui.
    fn allowed_path(path: &Path) -> Option<PathBuf> {
        let real = path.canonicalize().ok()?;
        let mut parts = real.components().filter_map(|c| match c {
            Component::Normal(p) => Some(p.as_bytes()),
            _ => None,
        });
        let ok = match parts.next()? {
            b"sys" | b"proc" => false,
            b"dev" => parts.next() == Some(b"shm") && parts.next().is_some(),
            _ => true,
        };
        ok.then_some(real)
    }

    /// `file`, déjà ouvert, est bien le fichier ordinaire que désigne encore
    /// `path`.
    fn allowed_file(path: &Path, file: &File) -> bool {
        let Some(real) = allowed_path(path) else {
            return false;
        };
        let (Ok(p), Ok(f)) = (real.metadata(), file.metadata()) else {
            return false;
        };
        f.is_file() && p.dev() == f.dev() && p.ino() == f.ino()
    }

    fn in_temp_dir(path: &Path) -> bool {
        let Some(dir) = path.parent().and_then(|d| d.canonicalize().ok()) else {
            return false;
        };
        ["/tmp".into(), "/dev/shm".into(), std::env::temp_dir()]
            .iter()
            .filter_map(|t| t.canonicalize().ok())
            .any(|t| dir.starts_with(t))
    }

    fn read_at(file: &File, req: &ReadRequest<'_>) -> Result<Vec<u8>, String> {
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let available = usize::try_from(len.saturating_sub(req.offset)).unwrap_or(usize::MAX);
        let wanted = if req.size == 0 { available } else { req.size };
        // Le fichier peut être tronqué à tout moment : lu, jamais projeté.
        let wanted = wanted.min(req.max).min(available);
        let mut buf = Vec::new();
        buf.try_reserve_exact(wanted).map_err(|e| e.to_string())?;
        buf.resize(wanted, 0);
        let mut used = 0;
        while used < wanted {
            match file.read_at(&mut buf[used..], req.offset.saturating_add(used as u64)) {
                Ok(0) => break,
                Ok(n) => used += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        buf.truncate(used);
        Ok(buf)
    }

    impl GraphicsIo for UnixIo {
        fn read(&mut self, req: &ReadRequest<'_>) -> Result<Vec<u8>, String> {
            // Une chaîne C chez kitty : elle s'arrête au premier zéro.
            let name = req.name.split(|&b| b == 0).next().unwrap_or(&[]);
            let shown = String::from_utf8_lossy(name);
            let failed = |e: String| format!("{shown}: {e}");
            if req.medium == Medium::SharedMemory {
                let fd = rustix::shm::open(name, rustix::shm::OFlags::RDONLY, Mode::empty())
                    .map_err(|e| failed(e.to_string()))?;
                let data = read_at(&File::from(fd), req);
                let _ = rustix::shm::unlink(name);
                return data.map_err(failed);
            }
            let path = Path::new(OsStr::from_bytes(name));
            if allowed_path(path).is_none() {
                return Err(failed("permission was denied".to_owned()));
            }
            // NONBLOCK : ouvrir un tube nommé ne doit pas bloquer.
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
            let file = rustix::fs::open(path, flags, Mode::empty())
                .map(File::from)
                .map_err(|e| failed(e.to_string()))?;
            let data = if allowed_file(path, &file) {
                read_at(&file, req)
            } else {
                Err("permission was denied".to_owned())
            };
            if req.medium == Medium::TemporaryFile
                && memchr::memmem::find(name, b"tty-graphics-protocol").is_some()
                && in_temp_dir(path)
            {
                let _ = std::fs::remove_file(path);
            }
            data.map_err(failed)
        }
    }
}
