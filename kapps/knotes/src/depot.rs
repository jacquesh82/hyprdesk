//! Le dossier de notes et les fichiers.
//!
//! Règle : ne jamais perdre de texte. Une écriture passe par un fichier
//! temporaire renommé ; elle est refusée si le fichier a changé sur le disque
//! depuis sa lecture ; créer ou renommer n'écrase jamais rien ; supprimer met
//! à la corbeille.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Taille maximale d'un fichier ouvert.
pub const TAILLE_MAX: u64 = 4 * 1024 * 1024;
/// Bornes du parcours du dossier.
const PROFONDEUR: usize = 6;
const NOTES_MAX: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Erreur {
    Io(String),
    TropGros,
    /// Pas de l'UTF-8, ou un octet nul : l'ouvrir et l'enregistrer
    /// l'abîmerait.
    PasDuTexte,
    PasUnFichier,
    Existe,
    NomInvalide,
    /// Le fichier a changé sur le disque depuis sa lecture.
    Change,
    /// Le fichier n'est plus là.
    Disparu,
}

impl From<std::io::Error> for Erreur {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::AlreadyExists => Erreur::Existe,
            std::io::ErrorKind::NotFound => Erreur::Disparu,
            _ => Erreur::Io(e.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub chemin: PathBuf,
    /// Nom sans extension.
    pub nom: String,
    /// Sous-dossier, relatif au dossier de notes (vide à la racine).
    pub dossier: String,
    pub modifiee: SystemTime,
}

/// `<Documents>/Notes`, où Documents suit `user-dirs.dirs`.
pub fn dossier_defaut() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)?;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from);
    let documents = std::fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|s| documents_xdg(&s, &home))
        .unwrap_or_else(|| home.join("Documents"));
    Some(documents.join("Notes"))
}

fn documents_xdg(src: &str, home: &Path) -> Option<PathBuf> {
    let v = src
        .lines()
        .find_map(|l| l.trim().strip_prefix("XDG_DOCUMENTS_DIR="))?
        .trim()
        .trim_matches('"');
    let chemin = match v.strip_prefix("$HOME") {
        Some(reste) => home.join(reste.trim_start_matches('/')),
        None => PathBuf::from(v),
    };
    // `$HOME/` tout court veut dire « pas de dossier Documents ».
    (chemin.is_absolute() && chemin != home).then_some(chemin)
}

fn extension(p: &Path) -> Option<String> {
    Some(p.extension()?.to_str()?.to_ascii_lowercase())
}

pub fn est_markdown(p: &Path) -> bool {
    matches!(
        extension(p).as_deref(),
        Some("md" | "markdown" | "mdown" | "mkd")
    )
}

/// Une note : Markdown ou texte (`.txt`) ; les autres fichiers gardent leur
/// extension.
pub fn est_note(p: &Path) -> bool {
    est_markdown(p) || matches!(extension(p).as_deref(), Some("txt" | "text"))
}

/// Notes du dossier et de ses sous-dossiers, la plus récente en tête. Les
/// fichiers et dossiers cachés sont passés ; les liens vers des dossiers ne
/// sont pas suivis (ni boucle, ni sortie du dossier).
pub fn lister(racine: &Path) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut a_voir = vec![(racine.to_path_buf(), 0)];
    while let Some((dir, niveau)) = a_voir.pop() {
        let Ok(entrees) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entrees.flatten() {
            if e.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let chemin = e.path();
            let Ok(genre) = e.file_type() else { continue };
            if genre.is_dir() {
                if niveau < PROFONDEUR {
                    a_voir.push((chemin, niveau + 1));
                }
                continue;
            }
            if !est_note(&chemin) || notes.len() >= NOTES_MAX {
                continue;
            }
            // Suit un lien vers un fichier.
            let Ok(meta) = std::fs::metadata(&chemin) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            notes.push(Note {
                nom: nom(&chemin),
                dossier: dir
                    .strip_prefix(racine)
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                modifiee: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                chemin,
            });
        }
    }
    notes.sort_by(|a, b| b.modifiee.cmp(&a.modifiee).then(a.chemin.cmp(&b.chemin)));
    notes
}

/// Nom affiché : sans extension.
pub fn nom(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn lire(chemin: &Path) -> Result<String, Erreur> {
    // Avant d'ouvrir : un tube ferait attendre sans fin.
    let meta = std::fs::metadata(chemin)?;
    if !meta.is_file() {
        return Err(Erreur::PasUnFichier);
    }
    let mut octets = Vec::new();
    std::fs::File::open(chemin)?
        .take(TAILLE_MAX + 1)
        .read_to_end(&mut octets)?;
    if octets.len() as u64 > TAILLE_MAX {
        return Err(Erreur::TropGros);
    }
    if octets.contains(&0) {
        return Err(Erreur::PasDuTexte);
    }
    String::from_utf8(octets).map_err(|_| Erreur::PasDuTexte)
}

/// Remplace le contenu d'un fichier lu auparavant. `connu` : ce qu'il
/// contenait alors ; s'il contient autre chose, rien n'est écrit. Le mode est
/// gardé, et un lien symbolique reste un lien.
pub fn ecrire(chemin: &Path, texte: &str, connu: &str) -> Result<(), Erreur> {
    let cible = std::fs::canonicalize(chemin)?;
    match lire(&cible) {
        Ok(disque) if disque == connu => {}
        Ok(_) | Err(Erreur::PasDuTexte | Erreur::TropGros) => return Err(Erreur::Change),
        Err(e) => return Err(e),
    }
    let dossier = cible.parent().ok_or(Erreur::PasUnFichier)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".hyprnote-")
        .tempfile_in(dossier)?;
    tmp.write_all(texte.as_bytes())?;
    tmp.as_file()
        .set_permissions(std::fs::metadata(&cible)?.permissions())?;
    tmp.as_file().sync_all()?;
    tmp.persist(&cible).map_err(|e| Erreur::from(e.error))?;
    Ok(())
}

/// Crée un fichier ; refuse s'il existe déjà.
pub fn creer(chemin: &Path, texte: &str) -> Result<(), Erreur> {
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)?;
    let ecrit = f.write_all(texte.as_bytes()).and_then(|()| f.sync_all());
    if let Err(e) = ecrit {
        // Ce fichier vient d'être créé ici, et il est incomplet.
        let _ = std::fs::remove_file(chemin);
        return Err(e.into());
    }
    Ok(())
}

/// Crée `nom.ext`, ou `nom 2.ext`, `nom 3.ext`… si le nom est pris.
pub fn creer_libre(dossier: &Path, nom: &str, ext: &str, texte: &str) -> Result<PathBuf, Erreur> {
    essayer_noms(dossier, nom, ext, |p| creer(p, texte))
}

/// Renomme en `nom.ext`, ou avec un numéro si le nom est pris.
pub fn renommer_libre(chemin: &Path, nom: &str) -> Result<PathBuf, Erreur> {
    let dossier = chemin.parent().ok_or(Erreur::NomInvalide)?;
    let ext = chemin
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    essayer_noms(dossier, nom, &ext, |p| deplacer(chemin, p))
}

fn essayer_noms(
    dossier: &Path,
    nom: &str,
    ext: &str,
    mut essai: impl FnMut(&Path) -> Result<(), Erreur>,
) -> Result<PathBuf, Erreur> {
    let nom = nom_valide(nom)?;
    for n in 1..1000 {
        let mut f = nom.to_string();
        if n > 1 {
            f.push_str(&format!(" {n}"));
        }
        if !ext.is_empty() {
            f.push_str(&format!(".{ext}"));
        }
        let p = dossier.join(f);
        match essai(&p) {
            Ok(()) => return Ok(p),
            Err(Erreur::Existe) => {}
            Err(e) => return Err(e),
        }
    }
    Err(Erreur::Existe)
}

/// Renomme sur place ; refuse un nom pris. L'extension est gardée, sauf si
/// le nouveau nom en porte une de note (`liste.txt`).
pub fn renommer(chemin: &Path, nouveau: &str) -> Result<PathBuf, Erreur> {
    let nouveau = nom_valide(nouveau)?;
    let mut f = nouveau.to_string();
    if !est_note(Path::new(nouveau))
        && let Some(e) = chemin.extension()
    {
        f.push('.');
        f.push_str(&e.to_string_lossy());
    }
    let cible = chemin.with_file_name(f);
    if cible != chemin {
        deplacer(chemin, &cible)?;
    }
    Ok(cible)
}

/// Renommage qui n'écrase rien, même si un fichier apparaît entre-temps.
fn deplacer(de: &Path, vers: &Path) -> Result<(), Erreur> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| {
        std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| Erreur::NomInvalide)
    };
    let (a, b) = (c(de)?, c(vers)?);
    // SAFETY : deux chaînes C valides, vivantes pendant l'appel.
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    // Système de fichiers sans cette option (certains partages réseau) : un
    // lien dur refuse lui aussi un nom pris.
    if matches!(
        e.raw_os_error(),
        Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)
    ) {
        std::fs::hard_link(de, vers)?;
        std::fs::remove_file(de)?;
        return Ok(());
    }
    Err(e.into())
}

/// Un nom de fichier acceptable : visible, d'un seul tenant, pas trop long.
pub fn nom_valide(nom: &str) -> Result<&str, Erreur> {
    let n = nom.trim();
    let mauvais = n.is_empty()
        || n.starts_with('.')
        || n.len() > 200
        || n.chars().any(|c| c == '/' || c.is_control());
    if mauvais {
        Err(Erreur::NomInvalide)
    } else {
        Ok(n)
    }
}

/// Nom tiré du texte : sa première ligne non vide, sans la ponctuation
/// Markdown de tête, coupée à 60 caractères sur un mot.
pub fn nom_depuis_texte(texte: &str) -> Option<String> {
    let ligne = texte.lines().map(str::trim).find(|l| !l.is_empty())?;
    let ligne = ligne.trim_start_matches(|c: char| "#>-*+[]` ".contains(c));
    let net: String = ligne
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|`".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut nom = String::new();
    for mot in net.split_whitespace() {
        if nom.chars().count() + mot.chars().count() >= 60 {
            break;
        }
        if !nom.is_empty() {
            nom.push(' ');
        }
        nom.push_str(mot);
    }
    if nom.is_empty() {
        // Un seul mot interminable.
        nom = net.split_whitespace().next()?.chars().take(40).collect();
    }
    let nom = nom.trim_matches(|c: char| c == '.' || c.is_whitespace());
    nom_valide(nom).ok().map(str::to_string)
}

pub fn corbeille(chemin: &Path) -> Result<(), Erreur> {
    trash::delete(chemin).map_err(|e| Erreur::Io(e.to_string()))
}

/// Le fichier est dans le dossier de notes (liens résolus).
pub fn dans(racine: &Path, chemin: &Path) -> bool {
    match (std::fs::canonicalize(racine), std::fs::canonicalize(chemin)) {
        (Ok(r), Ok(c)) => c.starts_with(r),
        _ => false,
    }
}
