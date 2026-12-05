//! Point de reprise d'un scan complet (MLG-551).
//!
//! Un scan complet parcourt chaque volume par tranches
//! ([`crate::scan::scan_tranches`]) : entre deux tours, l'index contient
//! tout ce que le parcours a vu, et la frontière dit exactement ce qui
//! reste. Le démon écrit alors, à intervalles et à chaque arrêt, l'index
//! (partiel pour un scan parti de zéro, à côté de la sauvegarde) puis ce
//! point : la racine en cours, sa frontière, les volumes déjà faits, la
//! progression, et pour un relevé les marques « revu » de l'index. Un
//! démon arrêté (réinstallation, redémarrage, hyprdesk relancé) reprend
//! là où il en était au lieu de tout reparcourir.
//!
//! Le point ne vaut que pour les mêmes racines et les mêmes filtres, et,
//! pour un relevé, pour le fichier d'index exact écrit avec lui
//! (périphérique, inode, taille) : une sauvegarde plus récente le rend
//! caduc. Revoir une tranche déjà vue ne coûte que du temps (pousser une
//! entrée présente la met à jour).

use std::io::{BufReader, BufWriter, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::index::{Marques, Volume};
use crate::scan::Frontiere;

const MAGIC: &[u8; 4] = b"HDR1";
const VERSION: u32 = 1;
/// Plafond d'une longueur lue (éléments ou octets) : un fichier abîmé ne
/// réserve rien d'absurde.
const MAX_LONGUEUR: u64 = 1 << 30;

/// Nature du scan interrompu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Parti de zéro : l'index partiel est à côté de la sauvegarde
    /// ([`crate::store::load_construction`]), tout ce qu'il contient a été
    /// vu.
    Zero,
    /// Relevé de la sauvegarde : l'index est la sauvegarde elle-même, et
    /// les marques disent ce que le parcours a déjà revu.
    Releve,
}

/// Fichier d'index écrit avec le point : périphérique, inode, taille.
pub type Empreinte = (u64, u64, u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Reprise {
    pub mode: Mode,
    pub racines: Vec<PathBuf>,
    /// [`crate::scan::Filtres::empreinte`] au moment du point.
    pub filtres: u64,
    /// Racine en cours (position dans `racines`).
    pub volume: usize,
    /// Volumes des racines déjà faites, dans l'ordre des racines.
    pub volumes: Vec<Volume>,
    /// Ce qui reste de la racine en cours.
    pub frontiere: Frontiere,
    /// Entrées vues jusque-là (progression annoncée).
    pub progression: u64,
    pub fichier: Empreinte,
    /// Relevé : les marques « revu » de l'index.
    pub marques: Option<Marques>,
}

impl Reprise {
    /// Pris avec les mêmes racines et les mêmes filtres, et cohérent.
    pub fn compatible(&self, racines: &[PathBuf], filtres: u64) -> bool {
        self.racines == racines
            && self.filtres == filtres
            && self.volume < racines.len()
            && self.volumes.len() == self.volume
            && (self.mode == Mode::Zero || self.marques.is_some())
    }

    /// Le fichier d'index `p` est-il celui écrit avec ce point ?
    pub fn fichier_est(&self, p: &Path) -> bool {
        empreinte(p) == Some(self.fichier)
    }
}

/// Périphérique, inode et taille d'un fichier : une nouvelle sauvegarde
/// (fichier neuf renommé à la place) en change.
pub fn empreinte(p: &Path) -> Option<Empreinte> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((m.dev(), m.ino(), m.len()))
}

/// Écrit le point (fichier 0600, renommage atomique).
pub fn ecrire(path: &Path, r: &Reprise) -> std::io::Result<()> {
    crate::systeme::write_private_avec(path, |f| {
        let gz = GzEncoder::new(BufWriter::with_capacity(1 << 16, f), Compression::fast());
        let mut w = BufWriter::with_capacity(1 << 16, gz);
        encoder(r, &mut w)?;
        let gz = w.into_inner().map_err(|e| e.into_error())?;
        gz.finish()?.flush()
    })
}

/// Lit un point ; `Ok(None)` s'il n'y en a pas.
pub fn lire(path: &Path) -> Result<Option<Reprise>, String> {
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut r = BufReader::with_capacity(1 << 16, GzDecoder::new(BufReader::new(f)));
    let rep = decoder(&mut r)?;
    // fin du flux : gzip y vérifie sa somme de contrôle
    std::io::copy(&mut r, &mut std::io::sink()).map_err(|e| e.to_string())?;
    Ok(Some(rep))
}

fn encoder(r: &Reprise, w: &mut impl Write) -> std::io::Result<()> {
    let u64_ = |w: &mut dyn Write, v: u64| w.write_all(&v.to_le_bytes());
    let octets = |w: &mut dyn Write, b: &[u8]| {
        w.write_all(&(b.len() as u64).to_le_bytes())?;
        w.write_all(b)
    };
    let mots = |w: &mut dyn Write, v: &[u64]| {
        w.write_all(&(v.len() as u64).to_le_bytes())?;
        v.iter().try_for_each(|x| w.write_all(&x.to_le_bytes()))
    };
    w.write_all(MAGIC)?;
    w.write_all(&VERSION.to_le_bytes())?;
    w.write_all(&[match r.mode {
        Mode::Zero => 0,
        Mode::Releve => 1,
    }])?;
    u64_(w, r.racines.len() as u64)?;
    for p in &r.racines {
        octets(w, p.as_os_str().as_bytes())?;
    }
    u64_(w, r.filtres)?;
    u64_(w, r.volume as u64)?;
    u64_(w, r.volumes.len() as u64)?;
    for v in &r.volumes {
        octets(w, v.root.as_bytes())?;
        octets(w, v.fs.as_bytes())?;
    }
    u64_(w, r.frontiere.a_faire.len() as u64)?;
    for p in &r.frontiere.a_faire {
        octets(w, p.as_os_str().as_bytes())?;
    }
    u64_(w, r.progression)?;
    u64_(w, r.fichier.0)?;
    u64_(w, r.fichier.1)?;
    u64_(w, r.fichier.2)?;
    match &r.marques {
        None => w.write_all(&[0])?,
        Some(m) => {
            w.write_all(&[1])?;
            u64_(w, m.ident)?;
            u64_(w, m.n_base as u64)?;
            match &m.base {
                None => w.write_all(&[0])?,
                Some(b) => {
                    w.write_all(&[1])?;
                    mots(w, b)?;
                }
            }
            u64_(w, m.n_rec as u64)?;
            mots(w, &m.rec)?;
        }
    }
    Ok(())
}

struct Lecteur<'a, R: Read>(&'a mut R);

impl<R: Read> Lecteur<'_, R> {
    fn exact<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut b = [0u8; N];
        self.0.read_exact(&mut b).map_err(|e| e.to_string())?;
        Ok(b)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.exact::<1>()?[0])
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.exact()?))
    }
    fn longueur(&mut self) -> Result<usize, String> {
        let n = self.u64()?;
        if n > MAX_LONGUEUR {
            return Err(format!("longueur {n} hors bornes"));
        }
        Ok(n as usize)
    }
    fn octets(&mut self) -> Result<Vec<u8>, String> {
        let n = self.longueur()?;
        let mut v = vec![0u8; n];
        self.0.read_exact(&mut v).map_err(|e| e.to_string())?;
        Ok(v)
    }
    fn chaine(&mut self) -> Result<String, String> {
        String::from_utf8(self.octets()?).map_err(|e| e.to_string())
    }
    fn chemin(&mut self) -> Result<PathBuf, String> {
        Ok(PathBuf::from(std::ffi::OsString::from_vec(self.octets()?)))
    }
    fn mots(&mut self) -> Result<Vec<u64>, String> {
        let n = self.longueur()?;
        (0..n).map(|_| self.u64()).collect()
    }
}

use std::os::unix::ffi::OsStringExt;

fn decoder(r: &mut impl Read) -> Result<Reprise, String> {
    let mut l = Lecteur(r);
    if &l.exact::<4>()? != MAGIC || u32::from_le_bytes(l.exact()?) != VERSION {
        return Err("étiquette inconnue".into());
    }
    let mode = match l.u8()? {
        0 => Mode::Zero,
        1 => Mode::Releve,
        m => return Err(format!("mode {m} inconnu")),
    };
    let n = l.longueur()?;
    let racines = (0..n).map(|_| l.chemin()).collect::<Result<_, _>>()?;
    let filtres = l.u64()?;
    let volume = l.longueur()?;
    let n = l.longueur()?;
    let mut volumes = Vec::new();
    for _ in 0..n {
        volumes.push(Volume {
            root: l.chaine()?,
            fs: l.chaine()?,
        });
    }
    let n = l.longueur()?;
    let a_faire = (0..n).map(|_| l.chemin()).collect::<Result<_, _>>()?;
    let progression = l.u64()?;
    let fichier = (l.u64()?, l.u64()?, l.u64()?);
    let marques = match l.u8()? {
        0 => None,
        _ => {
            let ident = l.u64()?;
            let n_base = l.longueur()?;
            let base = match l.u8()? {
                0 => None,
                _ => Some(l.mots()?),
            };
            let n_rec = l.longueur()?;
            let rec = l.mots()?;
            Some(Marques {
                ident,
                n_base,
                base,
                n_rec,
                rec,
            })
        }
    };
    Ok(Reprise {
        mode,
        racines,
        filtres,
        volume,
        volumes,
        frontiere: Frontiere { a_faire },
        progression,
        fichier,
        marques,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exemple() -> Reprise {
        Reprise {
            mode: Mode::Releve,
            racines: vec![
                PathBuf::from("/home/test"),
                PathBuf::from(std::ffi::OsString::from_vec(b"/run/media/\xff".to_vec())),
            ],
            filtres: 42,
            volume: 1,
            volumes: vec![Volume {
                root: "/home/test".into(),
                fs: "btrfs".into(),
            }],
            frontiere: Frontiere {
                a_faire: vec![
                    PathBuf::from("/run/media/x/a"),
                    PathBuf::from("/run/media/x/b"),
                ],
            },
            progression: 1234,
            fichier: (1, 2, 3),
            marques: Some(Marques {
                ident: 7,
                n_base: 70,
                base: Some(vec![u64::MAX, 0b101]),
                n_rec: 3,
                rec: vec![0b011],
            }),
        }
    }

    #[test]
    fn aller_retour() {
        let dir = std::env::temp_dir().join(format!("hd-reprise-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("reprise.bin");
        assert_eq!(lire(&p), Ok(None));
        let r = exemple();
        ecrire(&p, &r).unwrap();
        assert_eq!(lire(&p).unwrap(), Some(r.clone()));
        // un fichier tronqué est refusé, pas lu de travers
        let tout = std::fs::read(&p).unwrap();
        std::fs::write(&p, &tout[..tout.len() / 2]).unwrap();
        assert!(lire(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compatibilite() {
        let r = exemple();
        assert!(r.compatible(&r.racines.clone(), 42));
        assert!(!r.compatible(&r.racines.clone(), 43));
        assert!(!r.compatible(&r.racines[..1], 42));
        let mut sans = r.clone();
        sans.marques = None;
        assert!(!sans.compatible(&r.racines.clone(), 42));
        sans.mode = Mode::Zero;
        assert!(sans.compatible(&r.racines.clone(), 42));
    }
}
