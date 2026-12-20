//! Recherche dans les fichiers sous la racine de l'explorateur (MLG-724) :
//! celle de HyprFiles. Même langage (`hyprdesk_files::search` : mots dans
//! les noms, `ext:`, `type:`, `path:`, `content:`, `size:`, `modified:`,
//! `OR`, `NOT`…), mêmes règles de parcours (cachés au choix, dossiers
//! sensibles jamais, liens non suivis, un seul volume). En plus, pour un
//! éditeur : les lignes où `content:` a trouvé son texte, pour y aller.
//!
//! Sans iced : un fil la mène, l'application reçoit les résultats par
//! paquets.

use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use hyprdesk_files::search::{Criterion, Query, category, sensitive};

/// Plafonds de HyprFiles : éléments parcourus, éléments trouvés.
pub const MAX_PARCOURUS: usize = 500_000;
pub const MAX_TROUVES: usize = 10_000;
pub const MAX_LIGNES: usize = 2_000;
pub const MAX_PAR_FICHIER: usize = 50;
const MAX_TAILLE: u64 = 4 << 20;
const MAX_EXTRAIT: usize = 140;
const MAX_PROFONDEUR: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouve {
    pub chemin: PathBuf,
    pub dossier: bool,
    /// Ligne (depuis 0), colonne en octets du début de l'occurrence, extrait.
    pub lignes: Vec<(usize, usize, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bilan {
    pub parcourus: usize,
    /// Une limite a coupé la recherche.
    pub coupee: bool,
    /// La requête ne se lit pas (guillemet ouvert, critère inconnu…).
    pub erreur: Option<String>,
}

/// Un élément vu pendant le parcours, jugé critère par critère.
struct Element<'a> {
    chemin: &'a Path,
    nom: String,
    dossier: bool,
    meta: &'a std::fs::Metadata,
    /// Contenu, lu une fois au premier `content:`.
    texte: Option<Option<String>>,
}

impl Element<'_> {
    fn texte(&mut self) -> Option<&str> {
        if self.texte.is_none() {
            let t = (!self.dossier).then(|| lire_texte(self.chemin)).flatten();
            self.texte = Some(t);
        }
        self.texte.as_ref().and_then(|t| t.as_deref())
    }

    fn verifie(&mut self, c: &Criterion) -> bool {
        match c {
            Criterion::Name(n) => self.nom.to_lowercase().contains(n),
            Criterion::Extension(e) => self
                .chemin
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case(e)),
            Criterion::Type(k) => {
                if self.dossier {
                    k == "directory" || k == "folder"
                } else {
                    category(self.chemin) == k
                }
            }
            Criterion::Path(n) => self.chemin.to_string_lossy().to_lowercase().contains(n),
            Criterion::Content(n) => self.texte().is_some_and(|t| t.to_lowercase().contains(n)),
            // Les étiquettes sont celles de HyprFiles, que HyprNote ne lit pas.
            Criterion::TagName(_) | Criterion::TagId(_) => false,
            Criterion::Size(plus, taille) => {
                !self.dossier
                    && if *plus {
                        self.meta.len() > *taille
                    } else {
                        self.meta.len() < *taille
                    }
            }
            Criterion::Modified(age) => self.meta.modified().is_ok_and(|quand| {
                SystemTime::now()
                    .duration_since(quand)
                    .is_ok_and(|ecoule| ecoule <= *age)
            }),
        }
    }
}

/// Cherche `requete` sous `racine`. `rendre` reçoit chaque élément trouvé ;
/// `arret` interrompt.
pub fn chercher(
    racine: &Path,
    requete: &str,
    caches: bool,
    arret: &AtomicBool,
    mut rendre: impl FnMut(Trouve),
) -> Bilan {
    let mut bilan = Bilan::default();
    if requete.trim().is_empty() {
        return bilan;
    }
    let query = match Query::parse(requete) {
        Ok(q) => q,
        Err(e) => {
            bilan.erreur = Some(e);
            return bilan;
        }
    };
    let contenus: Vec<String> = query.contents().into_iter().map(str::to_owned).collect();
    let Ok(volume) = std::fs::metadata(racine).map(|m| m.dev()) else {
        return bilan;
    };
    let (mut trouves, mut lignes) = (0, 0);
    // Pile de dossiers, avec leur profondeur ; dans l'ordre des noms.
    let mut pile = vec![(racine.to_path_buf(), 0)];
    while let Some((dir, prof)) = pile.pop() {
        let Ok(lus) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entrees: Vec<_> = lus.flatten().collect();
        entrees.sort_by_key(|e| e.file_name());
        let mut sous = Vec::new();
        for e in entrees {
            if arret.load(Ordering::Relaxed) {
                return bilan;
            }
            bilan.parcourus += 1;
            if bilan.parcourus > MAX_PARCOURUS || trouves >= MAX_TROUVES {
                bilan.coupee = true;
                return bilan;
            }
            let nom_os = e.file_name();
            if (!caches && nom_os.to_string_lossy().starts_with('.')) || sensitive(&nom_os) {
                continue;
            }
            let chemin = e.path();
            // Les liens ne sont pas suivis : pas de boucle.
            let Ok(meta) = std::fs::symlink_metadata(&chemin) else {
                continue;
            };
            let dossier = meta.is_dir();
            if !dossier && !meta.is_file() {
                continue;
            }
            if dossier && prof < MAX_PROFONDEUR && meta.dev() == volume {
                sous.push((chemin.clone(), prof + 1));
            }
            let mut el = Element {
                chemin: &chemin,
                nom: nom_os.to_string_lossy().into_owned(),
                dossier,
                meta: &meta,
                texte: None,
            };
            if !query.matches(|c| el.verifie(c)) {
                continue;
            }
            trouves += 1;
            let mut v = Vec::new();
            if !contenus.is_empty()
                && let Some(t) = el.texte()
            {
                v = trouver(t, &contenus, MAX_PAR_FICHIER.min(MAX_LIGNES - lignes));
                lignes += v.len();
            }
            rendre(Trouve {
                chemin,
                dossier,
                lignes: v,
            });
        }
        pile.extend(sous.into_iter().rev());
    }
    bilan
}

/// Le contenu s'il est du texte UTF-8 de taille raisonnable.
fn lire_texte(p: &Path) -> Option<String> {
    let f = std::fs::File::open(p).ok()?;
    if f.metadata().ok()?.len() > MAX_TAILLE {
        return None;
    }
    let mut v = Vec::new();
    f.take(MAX_TAILLE).read_to_end(&mut v).ok()?;
    // Comme HyprFiles : des octets de contrôle, ce n'est pas du texte.
    if v[..v.len().min(8192)]
        .iter()
        .any(|b| matches!(b, 0..=8 | 14..=31))
    {
        return None;
    }
    String::from_utf8(v).ok()
}

/// Lignes contenant l'un des `motifs` (en minuscules), au plus `max`.
fn trouver(texte: &str, motifs: &[String], max: usize) -> Vec<(usize, usize, String)> {
    let mut v = Vec::new();
    for (i, l) in texte.lines().enumerate() {
        if v.len() >= max {
            break;
        }
        if let Some(o) = motifs.iter().find_map(|m| position(l, m)) {
            v.push((i, o, extrait(l, o)));
        }
    }
    v
}

/// Octet où commence `motif` dans `ligne`, casse ignorée. Le minuscule d'un
/// caractère peut changer de longueur : on compare caractère par caractère.
pub fn position(ligne: &str, motif: &str) -> Option<usize> {
    if !ligne.to_lowercase().contains(motif) {
        return None;
    }
    let n = motif.chars().count();
    ligne.char_indices().map(|(o, _)| o).find(|&o| {
        ligne[o..]
            .chars()
            .flat_map(char::to_lowercase)
            .take(n)
            .eq(motif.chars())
    })
}

/// La ligne autour de l'occurrence, rognée, espaces de tête retirés.
fn extrait(ligne: &str, o: usize) -> String {
    let debut = ligne[..o]
        .char_indices()
        .rev()
        .nth(40)
        .map_or(0, |(i, _)| i);
    let mut s: String = ligne[debut..]
        .trim_start()
        .chars()
        .take(MAX_EXTRAIT)
        .collect();
    if debut > 0 {
        s.insert(0, '…');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tous(r: &Path, q: &str, caches: bool) -> (Vec<Trouve>, Bilan) {
        let mut v = Vec::new();
        let b = chercher(r, q, caches, &AtomicBool::new(false), |t| v.push(t));
        (v, b)
    }

    fn noms(r: &Path, v: &[Trouve]) -> Vec<String> {
        v.iter()
            .map(|t| t.chemin.strip_prefix(r).unwrap().display().to_string())
            .collect()
    }

    #[test]
    fn langage_de_hyprfiles() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("chats/.git")).unwrap();
        std::fs::create_dir_all(r.join(".cache")).unwrap();
        std::fs::write(r.join("chats/un.txt"), "rien\nLe Chat dort\nchat\n").unwrap();
        std::fs::write(r.join("chats.md"), "sans").unwrap();
        std::fs::write(r.join("chats/.git/config"), "chat").unwrap();
        std::fs::write(r.join(".cachee"), "chat").unwrap();
        std::fs::write(r.join("image.bin"), b"chat\0\x01").unwrap();
        // Un mot : les noms (dossiers compris), comme HyprFiles.
        let (v, b) = tous(r, "CHAT", false);
        assert_eq!(noms(r, &v), ["chats", "chats.md"]);
        assert!(v[0].dossier && b.erreur.is_none());
        // content: : les fichiers de texte, avec leurs lignes.
        let (v, _) = tous(r, "content:chat", false);
        assert_eq!(noms(r, &v), ["chats/un.txt"]);
        assert_eq!(
            v[0].lignes,
            [(1, 3, "Le Chat dort".into()), (2, 0, "chat".into())]
        );
        // Cachés montrés : .cachee aussi ; .git jamais (sensible).
        let (v, _) = tous(r, "content:chat", true);
        assert_eq!(noms(r, &v), [".cachee", "chats/un.txt"]);
        // Critères combinés et négation.
        let (v, _) = tous(r, "ext:md OR type:folder", false);
        assert_eq!(noms(r, &v), ["chats", "chats.md"]);
        let (v, _) = tous(r, "chat NOT type:folder", false);
        assert_eq!(noms(r, &v), ["chats.md"]);
        // Une requête qui ne se lit pas.
        assert!(tous(r, "\"ouvert", false).1.erreur.is_some());
        // Arrêtée : rien.
        let mut n = 0;
        chercher(r, "chat", false, &AtomicBool::new(true), |_| n += 1);
        assert_eq!(n, 0);
    }

    #[test]
    fn casse_et_extraits() {
        assert_eq!(position("Été ÉTÉ", "été"), Some(0));
        assert_eq!(position("xx ÉTÉ", "été"), Some(3));
        assert_eq!(position("abc", "d"), None);
        let long = format!("{}cible", "x".repeat(100));
        let e = extrait(&long, 100);
        assert!(e.starts_with('…') && e.ends_with("cible"));
    }
}
