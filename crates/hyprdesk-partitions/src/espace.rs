//! L'espace d'un système de fichiers monté, comme `df`.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Espace {
    pub total: u64,
    pub occupe: u64,
    /// Disponible pour l'utilisateur (sans la réserve de root).
    pub libre: u64,
}

impl Espace {
    pub fn de(chemin: &Path) -> Option<Self> {
        let c = CString::new(chemin.as_os_str().as_bytes()).ok()?;
        // SAFETY : `statvfs` n'a que des champs entiers, zéro est valide.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY : `c` est une chaîne C valide, `s` une structure à remplir.
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        let bloc = s.f_frsize;
        Some(Self {
            total: s.f_blocks * bloc,
            occupe: s.f_blocks.saturating_sub(s.f_bfree) * bloc,
            libre: s.f_bavail * bloc,
        })
    }

    /// Part occupée, de 0 à 1, comme `df`.
    pub fn part(&self) -> f32 {
        match self.occupe + self.libre {
            0 => 0.0,
            d => self.occupe as f32 / d as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espace_de_la_racine() {
        let e = Espace::de(Path::new("/")).unwrap();
        assert!(e.total > 0 && (0.0..=1.0).contains(&e.part()));
        assert_eq!(Espace::de(Path::new("/absent")), None);
        assert_eq!(Espace::default().part(), 0.0);
    }
}
