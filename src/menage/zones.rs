//! Zones de compilation (MLG-478) : les dossiers qu'un outil de
//! construction refait à la demande — cibles cargo (`target/`), caches
//! d'outils — marqués par la norme `CACHEDIR.TAG`
//! (<https://bford.info/cachedir/>). Cargo en pose un dans chaque `target`,
//! comme npm, uv, pytest, ruff, restic ou gradle dans les leurs.
//!
//! Le relevé parcourt le dossier personnel sans descendre dans une zone
//! trouvée, ni dans `.git`, `node_modules`, `~/.local/share` (outils
//! installés), ni dans les caches de `~/.cache` déjà montrés un par un ;
//! un environnement Python (`pyvenv.cfg`) n'est pas une zone. Une cible
//! cargo propose de vider ses `debug` seuls (l'essentiel du poids ; les
//! binaires `release` restent) ; une compilation en cours (verrou
//! `.cargo-lock` tenu) empêche tout geste.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// En-tête d'un `CACHEDIR.TAG` valide.
pub const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// Zones montrées une par une au plus ; les autres sont agrégées.
pub const ZONES_MONTRÉES: usize = 30;

/// Durée maximale de la recherche des zones.
const RECHERCHE_MAX: Duration = Duration::from_secs(30);

/// Ce qu'est une zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sorte {
    /// Une cible cargo (`target/`).
    Cargo,
    /// Un autre dossier marqué (cache d'outil).
    Autre,
}

/// Une zone de compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    pub chemin: PathBuf,
    pub sorte: Sorte,
    pub taille: u64,
    /// Ce que pèsent ses dossiers `debug` (cible cargo qui en a).
    pub debug: Option<u64>,
    /// Compte incomplet (borne de temps, dossiers illisibles).
    pub minimum: bool,
    /// Dernière écriture (époque, s) dans la zone ou ses deux premiers
    /// niveaux.
    pub utilisée: Option<i64>,
    /// Pourquoi aucun geste n'est proposé (compilation en cours).
    pub empêché: Option<String>,
}

/// Le relevé des zones.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Zones {
    pub zones: Vec<Zone>,
    /// Zones au-delà de [`ZONES_MONTRÉES`] : leur nombre et leur poids.
    pub autres: (u64, u64),
    /// La recherche a tout parcouru dans le temps imparti.
    pub complet: bool,
}

impl Zones {
    /// Ce que retirer toutes les zones proposées reprendrait.
    pub fn total(&self) -> u64 {
        self.zones
            .iter()
            .filter(|z| z.empêché.is_none())
            .map(|z| z.taille)
            .sum::<u64>()
            + self.autres.1
    }
}

/// `d` porte-t-il un `CACHEDIR.TAG` valide ?
pub fn marquée(d: &Path) -> bool {
    use std::io::Read;
    let mut tête = [0u8; SIGNATURE.len()];
    std::fs::File::open(d.join("CACHEDIR.TAG"))
        .and_then(|mut f| f.read_exact(&mut tête))
        .is_ok_and(|()| tête == SIGNATURE)
}

/// Une cible cargo a son `.rustc_info.json` ou un profil (`debug`,
/// `release`) ; le registre et les dépôts git de cargo, marqués eux aussi
/// « created by cargo », sont des caches de téléchargement.
fn sorte(d: &Path) -> Sorte {
    let profil = ["debug", "release"]
        .iter()
        .any(|p| std::fs::symlink_metadata(d.join(p)).is_ok_and(|m| m.is_dir()));
    if d.join(".rustc_info.json").exists() || profil {
        Sorte::Cargo
    } else {
        Sorte::Autre
    }
}

/// Cherche les zones sous `home` ; `cache` (`~/.cache`) n'est parcouru
/// que dans ses dépôts Git (ses autres dossiers sont des caches montrés à
/// part). Renvoie les zones et vrai si la recherche a tout vu.
pub fn chercher(home: &Path, cache: &Path, limite: Duration) -> (Vec<PathBuf>, bool) {
    use std::os::unix::fs::MetadataExt;
    let fin = Instant::now() + limite;
    let Ok(dev) = std::fs::metadata(home).map(|m| m.dev()) else {
        return (Vec::new(), true);
    };
    let partage = home.join(".local/share");
    let mut zones = Vec::new();
    let mut pile = vec![home.to_path_buf()];
    while let Some(d) = pile.pop() {
        if Instant::now() >= fin {
            return (zones, false);
        }
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            if !t.is_dir() {
                continue; // un lien n'est jamais suivi
            }
            let p = e.path();
            let n = e.file_name();
            if n == ".git" || n == "node_modules" || p == partage {
                continue;
            }
            if d == cache && !super::dépôt_git(&p) {
                continue;
            }
            if e.metadata().is_ok_and(|m| m.dev() != dev) {
                continue; // autre système de fichiers
            }
            if marquée(&p) {
                if !p.join("pyvenv.cfg").exists() {
                    zones.push(p);
                }
                continue;
            }
            pile.push(p);
        }
    }
    (zones, true)
}

/// Les dossiers `debug` d'une cible cargo : `debug/` et ceux des cibles
/// croisées (`aarch64-linux-android/debug/`…).
pub fn debug_de(zone: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let est_dossier = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if est_dossier(&zone.join("debug")) {
        v.push(zone.join("debug"));
    }
    if let Ok(rd) = std::fs::read_dir(zone) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let d = e.path().join("debug");
            if n.contains('-') && est_dossier(&e.path()) && est_dossier(&d) {
                v.push(d);
            }
        }
    }
    v.sort();
    v
}

/// Une compilation tient-elle la zone ? Cargo garde un verrou exclusif
/// (`flock`) sur `<profil>/.cargo-lock` le temps d'un build.
pub fn compilation_en_cours(zone: &Path) -> bool {
    use std::os::fd::AsRawFd;
    let mut verrous = Vec::new();
    for e in std::fs::read_dir(zone).into_iter().flatten().flatten() {
        let p = e.path();
        verrous.push(p.join(".cargo-lock"));
        for f in std::fs::read_dir(&p).into_iter().flatten().flatten() {
            verrous.push(f.path().join(".cargo-lock"));
        }
    }
    verrous.iter().any(|v| {
        let Ok(f) = std::fs::File::open(v) else {
            return false;
        };
        // SAFETY : descripteur valide le temps de l'appel ; le verrou
        // éventuellement pris tombe à la fermeture
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) != 0 }
    })
}

fn récent(p: &Path, profondeur: u32) -> Option<SystemTime> {
    let m = std::fs::symlink_metadata(p).ok()?;
    let mut t = m.modified().ok()?;
    if profondeur > 0 && m.is_dir() {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            if let Some(u) = récent(&e.path(), profondeur - 1) {
                t = t.max(u);
            }
        }
    }
    Some(t)
}

fn époque(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn en_cours_texte() -> String {
    crate::i18n::tr("Compilation en cours : à reprendre une fois finie.").to_string()
}

/// Pèse une zone : taille, `debug`, dernière écriture, verrou.
fn peser_zone(chemin: PathBuf, refresh: bool) -> Zone {
    let sorte = sorte(&chemin);
    let (taille, minimum) = super::peser(&chemin, refresh)
        .map(|(t, m, _)| (t, m))
        .unwrap_or((0, true));
    let debug = (sorte == Sorte::Cargo)
        .then(|| {
            let d = debug_de(&chemin);
            (!d.is_empty()).then(|| {
                d.iter()
                    .filter_map(|p| super::peser(p, refresh))
                    .map(|(t, _, _)| t)
                    .sum()
            })
        })
        .flatten();
    Zone {
        utilisée: récent(&chemin, 2).map(époque),
        empêché: compilation_en_cours(&chemin).then(en_cours_texte),
        chemin,
        sorte,
        taille,
        debug,
        minimum,
    }
}

/// Le relevé des zones (hors du fil de l'interface).
pub fn relever(home: &Path, cache: &Path, refresh: bool) -> Zones {
    let (chemins, complet) = chercher(home, cache, RECHERCHE_MAX);
    // pesées en parallèle : des dizaines de zones, parfois des centaines
    // de milliers de fichiers chacune
    let suivant = AtomicUsize::new(0);
    let fils = std::thread::available_parallelism()
        .map(|n| n.get().min(4))
        .unwrap_or(2);
    let mut zones: Vec<Zone> = std::thread::scope(|s| {
        let poignées: Vec<_> = (0..fils)
            .map(|_| {
                s.spawn(|| {
                    let mut faites = Vec::new();
                    loop {
                        let i = suivant.fetch_add(1, Ordering::Relaxed);
                        let Some(c) = chemins.get(i) else { break };
                        faites.push(peser_zone(c.clone(), refresh));
                    }
                    faites
                })
            })
            .collect();
        poignées
            .into_iter()
            .flat_map(|p| p.join().unwrap_or_default())
            .collect()
    });
    zones.sort_by(|a, b| b.taille.cmp(&a.taille).then(a.chemin.cmp(&b.chemin)));
    let mut autres = (0, 0);
    for z in zones.drain(ZONES_MONTRÉES.min(zones.len())..) {
        autres.0 += 1;
        autres.1 += z.taille;
    }
    Zones {
        zones,
        autres,
        complet,
    }
}

/// Retire une zone (`debug_seul` : ses dossiers `debug`). Revérifie tout
/// au moment du geste : sous le dossier personnel, toujours marquée,
/// aucun lien, aucune compilation en cours. Renvoie les octets repris.
pub fn retirer(home: &Path, zone: &Path, debug_seul: bool) -> Result<u64, String> {
    let tr = |m: &str| crate::i18n::tr(m).to_string();
    if !zone.starts_with(home) || zone == home || !zone.is_absolute() {
        return Err(tr("Zone hors du dossier personnel."));
    }
    if std::fs::symlink_metadata(zone).map_or(true, |m| !m.is_dir()) || !marquée(zone) {
        return Err(tr(
            "Ce dossier n'est plus une zone de compilation (CACHEDIR.TAG).",
        ));
    }
    if compilation_en_cours(zone) {
        return Err(en_cours_texte());
    }
    let cibles = if debug_seul {
        debug_de(zone)
    } else {
        vec![zone.to_path_buf()]
    };
    let mut octets = 0;
    for c in cibles {
        let p = super::agents::poids(&c);
        std::fs::remove_dir_all(&c).map_err(|e| format!("{} : {e}", c.display()))?;
        octets += p;
    }
    Ok(octets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jetable(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hyprdesk-zones-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn marquer(d: &Path, qui: &str) {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(
            d.join("CACHEDIR.TAG"),
            format!("Signature: 8a477f597d28d172789f06886806bc55\n# created by {qui}\n"),
        )
        .unwrap();
    }

    fn écrire(p: &Path, octets: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'x'; octets]).unwrap();
    }

    #[test]
    fn zones_trouvees_sans_descendre_ni_s_egarer() {
        let h = jetable("chercher");
        let cache = h.join(".cache");
        marquer(&h.join("dev/projet/target"), "cargo");
        marquer(&h.join("dev/projet/target/debug/inner"), "cargo"); // dans une zone : pas revu
        marquer(&h.join("dev/py/.pytest_cache"), "pytest");
        marquer(&h.join("dev/py/.venv"), "uv");
        écrire(&h.join("dev/py/.venv/pyvenv.cfg"), 1); // environnement : pas une zone
        marquer(&h.join("dev/web/node_modules/x/.cache"), "x"); // node_modules : écarté
        marquer(&h.join(".local/share/uv/tools/outil"), "uv"); // outil installé
        marquer(&cache.join("hyprdesk-target"), "cargo"); // cache montré à part
        // un worktree sous ~/.cache : sa cible est une zone
        écrire(&cache.join("wt/.git"), 1);
        marquer(&cache.join("wt/target"), "cargo");
        // une fausse signature
        std::fs::create_dir_all(h.join("dev/faux")).unwrap();
        std::fs::write(h.join("dev/faux/CACHEDIR.TAG"), "Signature: 0000").unwrap();
        let (mut z, complet) = chercher(&h, &cache, Duration::from_secs(10));
        z.sort();
        assert!(complet);
        assert_eq!(
            z,
            vec![
                cache.join("wt/target"),
                h.join("dev/projet/target"),
                h.join("dev/py/.pytest_cache"),
            ]
        );
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn vider_debug_garde_release() {
        let h = jetable("debug");
        let t = h.join("p/target");
        marquer(&t, "cargo");
        écrire(&t.join("debug/deps/libx.rlib"), 1000);
        écrire(&t.join("release/hyprdesk"), 10);
        écrire(&t.join("aarch64-linux-android/debug/libx.so"), 500);
        écrire(&t.join("aarch64-linux-android/release/libx.so"), 50);
        assert_eq!(sorte(&t), Sorte::Cargo);
        // le registre de cargo : marqué par cargo, mais pas une cible
        let registre = h.join(".cargo/registry");
        marquer(&registre, "cargo");
        std::fs::create_dir_all(registre.join("index")).unwrap();
        assert_eq!(sorte(&registre), Sorte::Autre);
        assert_eq!(
            debug_de(&t),
            vec![t.join("aarch64-linux-android/debug"), t.join("debug")]
        );
        assert_eq!(retirer(&h, &t, true), Ok(1500));
        assert!(t.join("release/hyprdesk").exists());
        assert!(t.join("aarch64-linux-android/release/libx.so").exists());
        assert!(!t.join("debug").exists());
        // tout retirer
        let étiquette = std::fs::metadata(t.join("CACHEDIR.TAG")).unwrap().len();
        assert_eq!(retirer(&h, &t, false), Ok(60 + étiquette));
        assert!(!t.exists());
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn retrait_refuse_hors_zone_ou_pendant_une_compilation() {
        use std::os::fd::AsRawFd;
        let h = jetable("refus");
        let t = h.join("p/target");
        marquer(&t, "cargo");
        écrire(&t.join("debug/.cargo-lock"), 0);
        // pas sous le dossier personnel
        assert!(retirer(Path::new("/nulle-part"), &t, false).is_err());
        // plus marquée
        let autre = h.join("docs");
        std::fs::create_dir_all(&autre).unwrap();
        assert!(retirer(&h, &autre, false).is_err());
        // compilation en cours : verrou tenu
        let f = std::fs::File::open(t.join("debug/.cargo-lock")).unwrap();
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) }, 0);
        assert!(compilation_en_cours(&t));
        assert!(retirer(&h, &t, true).is_err());
        assert!(t.join("debug").exists());
        drop(f);
        assert!(!compilation_en_cours(&t));
        assert!(retirer(&h, &t, true).is_ok());
        let _ = std::fs::remove_dir_all(&h);
    }
}
