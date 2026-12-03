//! Ménage des disques (MLG-467) : ce qui se reprend sans toucher aux
//! documents — la corbeille, les vignettes, les caches des applications un
//! par un, le cache des paquets et les journaux du système — avec ce que
//! chacun pèse, et le geste qui le vide.
//!
//! S'y ajoutent (MLG-478) les zones de compilation marquées
//! `CACHEDIR.TAG` ([`zones`] : cibles cargo, dont les `debug` seuls) et ce
//! que les agents de code gardent ([`agents`] : Claude Code, Codex, Zcode).
//!
//! Réglages → Stockage → Ménage le montre ; chaque geste y est confirmé.
//! Les tailles viennent du service d'occupation (`crate::dirstats`, cache
//! daté partagé) ; les gestes du système passent par `pkexec`.

use std::path::{Path, PathBuf};

use crate::dirstats as ds;

pub mod agents;
pub mod zones;

/// Ce qui se vide.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Genre {
    /// Les corbeilles (dossier personnel et volumes montés).
    Corbeille,
    /// `~/.cache/thumbnails`.
    Vignettes,
    /// Un sous-dossier (ou fichier) direct de `~/.cache`, par son nom.
    Cache(String),
    /// `/var/cache/pacman/pkg` : `paccache -rk2` (deux versions gardées).
    Paquets,
    /// Journaux de systemd : `journalctl --vacuum-size`.
    Journaux,
    /// Une part de ce que garde un agent de code (MLG-478).
    Agent(agents::Agent, agents::Part),
    /// Une zone de compilation ; `debug_seul` : ses dossiers `debug`
    /// (cible cargo) (MLG-478).
    Zone { chemin: PathBuf, debug_seul: bool },
}

/// Ce que gardent les journaux après le ménage.
pub const JOURNAUX_GARDÉS: &str = hyprdesk_helper::JOURNAL_KEEP;

/// Versions de chaque paquet gardées dans le cache.
pub const PAQUETS_GARDÉS: u32 = hyprdesk_helper::PACKAGE_CACHE_KEEP;

/// Un élément du ménage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Élément {
    pub genre: Genre,
    /// Ce qu'il pèse aujourd'hui (taille apparente).
    pub taille: u64,
    /// Ce que le geste reprendrait, quand ce n'est pas tout (`paccache`).
    pub repris: Option<u64>,
    pub chemin: Option<PathBuf>,
    /// Pourquoi le geste n'est pas proposé (outil absent, dépôt Git…).
    pub empêché: Option<String>,
    /// Le geste demande les droits d'administration (`pkexec`).
    pub root: bool,
    /// Compte incomplet (borne de temps, dossiers illisibles).
    pub minimum: bool,
}

/// Le relevé du ménage.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Relevé {
    pub éléments: Vec<Élément>,
    /// Caches au-delà de [`CACHES_MONTRÉS`] : leur nombre et leur poids.
    pub autres_caches: (u64, u64),
}

impl Relevé {
    /// Ce que tout le ménage proposé reprendrait.
    pub fn total(&self) -> u64 {
        self.éléments
            .iter()
            .filter(|e| e.empêché.is_none())
            .map(|e| e.repris.unwrap_or(e.taille))
            .sum()
    }
}

/// Caches montrés un par un au plus ; les autres sont agrégés.
pub const CACHES_MONTRÉS: usize = 12;

/// Un cache plus petit n'est pas montré seul.
pub const CACHE_MIN: u64 = 1 << 20;

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// `$XDG_CACHE_HOME`, sinon `~/.cache`.
pub fn dossier_cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".cache"))
}

/// `$XDG_DATA_HOME/Trash`, sinon `~/.local/share/Trash`.
pub fn corbeille_maison() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
        .join("Trash")
}

/// Les corbeilles des volumes montés (`.Trash-<uid>`, `.Trash/<uid>`)
/// sous `mounts`.
pub fn corbeilles_volumes(mounts: &[PathBuf]) -> Vec<PathBuf> {
    let uid = unsafe { libc::getuid() };
    mounts
        .iter()
        .flat_map(|m| {
            [
                m.join(format!(".Trash-{uid}")),
                m.join(".Trash").join(uid.to_string()),
            ]
        })
        .filter(|p| p.is_dir())
        .collect()
}

/// Bornes des relevés : plus courtes que celles du Coup d'œil, le volet
/// pèse plusieurs dossiers.
fn bornes() -> ds::Limits {
    ds::Limits {
        time: std::time::Duration::from_secs(20),
        ..ds::Limits::default()
    }
}

/// Une taille lue par le service d'occupation (cache daté, sauf
/// `refresh`) : (taille, compte incomplet).
fn peser(p: &Path, refresh: bool) -> Option<(u64, bool, ds::Stats)> {
    let (st, _) = ds::get(&ds::cache_dir(), p, refresh, &bornes(), &|| true)?;
    Some((st.size, !st.complete(), st))
}

/// Un dossier de `~/.cache` qui est un dépôt Git (ou un worktree) : il
/// peut porter du travail, jamais vidé d'ici.
pub fn dépôt_git(p: &Path) -> bool {
    p.join(".git").exists()
}

/// Un programme présent dans le `PATH`.
fn présent(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|d| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(d.join(prog))
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Une taille de `journalctl --disk-usage` ou de `paccache` : « 3.9G »,
/// « 12.3 GiB », « 512.0K ».
pub fn taille_humaine(s: &str) -> Option<u64> {
    let s = s.trim();
    let fin = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(s.len());
    let n: f64 = s[..fin].replace(',', ".").parse().ok()?;
    let unité = s[fin..].trim().trim_end_matches('.');
    let k: f64 = match unité.chars().next().map(|c| c.to_ascii_uppercase()) {
        None | Some('B') => 1.0,
        Some('K') => 1024.0,
        Some('M') => 1024.0 * 1024.0,
        Some('G') => 1024.0 * 1024.0 * 1024.0,
        Some('T') => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * k) as u64)
}

/// « Archived and active journals take up 3.9G in the file system. »
pub fn parse_journaux(out: &str) -> Option<u64> {
    let (_, rest) = out.rsplit_once("take up ")?;
    taille_humaine(rest.split_whitespace().next()?)
}

/// « ==> finished dry run: 12 candidates (disk space saved: 1.5 GiB) » ;
/// « ==> no candidate packages found for pruning » : rien.
pub fn parse_paccache(out: &str) -> Option<u64> {
    if out.contains("no candidate packages") {
        return Some(0);
    }
    let (_, rest) = out.rsplit_once("disk space saved:")?;
    taille_humaine(rest.trim().trim_end_matches(')'))
}

/// Le relevé du ménage (hors du fil de l'interface). `mounts` : points de
/// montage des volumes, pour leurs corbeilles.
pub fn relever(mounts: &[PathBuf], refresh: bool) -> Relevé {
    let mut éléments = Vec::new();
    // Corbeilles : toujours recomptées (rien ne date leur contenu).
    let mut corbeilles = vec![corbeille_maison()];
    corbeilles.extend(corbeilles_volumes(mounts));
    let (mut taille, mut minimum) = (0, false);
    for c in corbeilles.iter().filter(|c| c.is_dir()) {
        if let Some(st) = ds::scan(c, &bornes(), &|| true) {
            taille += st.size;
            minimum |= !st.complete();
        }
    }
    éléments.push(Élément {
        genre: Genre::Corbeille,
        taille,
        repris: None,
        chemin: Some(corbeille_maison()),
        empêché: None,
        root: false,
        minimum,
    });
    let cache = dossier_cache();
    let vignettes = cache.join("thumbnails");
    if let Some((t, m, _)) = peser(&vignettes, refresh) {
        éléments.push(Élément {
            genre: Genre::Vignettes,
            taille: t,
            repris: None,
            chemin: Some(vignettes),
            empêché: None,
            root: false,
            minimum: m,
        });
    }
    let mut autres_caches = (0, 0);
    if let Some((_, _, st)) = peser(&cache, refresh) {
        let mut montrés = 0;
        for c in &st.children {
            if c.name == "thumbnails" {
                continue;
            }
            if montrés >= CACHES_MONTRÉS || c.tally.size < CACHE_MIN {
                autres_caches.0 += 1;
                autres_caches.1 += c.tally.size;
                continue;
            }
            montrés += 1;
            let p = cache.join(&c.name);
            éléments.push(Élément {
                genre: Genre::Cache(c.name.clone()),
                taille: c.tally.size,
                repris: None,
                empêché: dépôt_git(&p).then(|| {
                    crate::i18n::tr("Dépôt Git : il peut porter du travail, à retirer à la main.")
                        .to_string()
                }),
                chemin: Some(p),
                root: false,
                minimum: !st.complete(),
            });
        }
        if let Some((n, t)) = st.other_children {
            autres_caches.0 += n;
            autres_caches.1 += t.size;
        }
    }
    let pkg = Path::new("/var/cache/pacman/pkg");
    if pkg.is_dir()
        && let Some((t, m, _)) = peser(pkg, refresh)
    {
        let outil = présent("paccache");
        let repris = outil
            .then(|| {
                std::process::Command::new("paccache")
                    .args(["-d", &format!("-k{PAQUETS_GARDÉS}")])
                    .output()
                    .ok()
                    .and_then(|o| parse_paccache(&String::from_utf8_lossy(&o.stdout)))
            })
            .flatten();
        éléments.push(Élément {
            genre: Genre::Paquets,
            taille: t,
            repris,
            chemin: Some(pkg.to_path_buf()),
            empêché: (!outil).then(|| {
                crate::i18n::tr("paccache est absent : installez pacman-contrib.").to_string()
            }),
            root: true,
            minimum: m,
        });
    }
    if présent("journalctl")
        && let Some(t) = std::process::Command::new("journalctl")
            .arg("--disk-usage")
            .output()
            .ok()
            .and_then(|o| parse_journaux(&String::from_utf8_lossy(&o.stdout)))
    {
        let garde = taille_humaine(JOURNAUX_GARDÉS).unwrap_or(0);
        éléments.push(Élément {
            genre: Genre::Journaux,
            taille: t,
            repris: Some(t.saturating_sub(garde)),
            chemin: None,
            empêché: None,
            root: true,
            minimum: false,
        });
    }
    // agents de code installés : une ligne par part, même vide (le volet
    // dit qu'il y a regardé)
    let r = agents::Racines::du_poste();
    let maintenant = std::time::SystemTime::now();
    for a in agents::AGENTS.into_iter().filter(|a| r.présent(*a)) {
        for p in agents::parts(a) {
            let taille = agents::cibles(&r, a, *p, maintenant)
                .iter()
                .map(|c| agents::poids(c))
                .sum();
            éléments.push(Élément {
                genre: Genre::Agent(a, *p),
                taille,
                repris: None,
                chemin: None,
                empêché: None,
                root: false,
                minimum: false,
            });
        }
    }
    Relevé {
        éléments,
        autres_caches,
    }
}

/// Le relevé des zones de compilation (hors du fil de l'interface).
pub fn relever_zones(refresh: bool) -> zones::Zones {
    zones::relever(&home(), &dossier_cache(), refresh)
}

/// Vide le contenu de `dir`, sans le dossier lui-même ; un lien n'est
/// jamais suivi.
fn vider(dir: &Path) -> std::io::Result<u64> {
    let mut n = 0;
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let t = e.file_type()?;
        if t.is_dir() {
            std::fs::remove_dir_all(e.path())?;
        } else {
            std::fs::remove_file(e.path())?;
        }
        n += 1;
    }
    Ok(n)
}

/// Retire `p`, sous `racine` seulement, sans suivre de lien.
fn retirer_sous(p: &Path, racine: &Path) -> Result<(), String> {
    if p.parent() != Some(racine) {
        return Err(crate::i18n::tr("Chemin hors du dossier des caches.").to_string());
    }
    let m = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if m.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
    .map_err(|e| e.to_string())
}

/// `pkexec <args>` : erreur lisible si l'autorisation est refusée.
fn pkexec(args: &[&str]) -> Result<String, String> {
    let o = std::process::Command::new("pkexec")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    match o.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Some(126 | 127) => Err(crate::i18n::tr("Autorisation refusée.").to_string()),
        _ => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
    }
}

/// Le geste du ménage pour `g` : compte rendu, ou l'erreur.
pub fn nettoyer(g: &Genre) -> Result<String, String> {
    match g {
        Genre::Corbeille => {
            let items = trash::os_limited::list().map_err(|e| e.to_string())?;
            let n = items.len();
            trash::os_limited::purge_all(items).map_err(|e| e.to_string())?;
            Ok(crate::tr!("Corbeille vidée ({n} élément(s)).", n = n))
        }
        Genre::Vignettes => {
            let dir = dossier_cache().join("thumbnails");
            if !dir.is_dir() {
                return Ok(crate::i18n::tr("Aucune vignette.").to_string());
            }
            vider(&dir).map_err(|e| e.to_string())?;
            Ok(crate::i18n::tr("Vignettes effacées : elles se refont à l'affichage.").to_string())
        }
        Genre::Cache(nom) => {
            let racine = dossier_cache();
            let p = racine.join(nom);
            if dépôt_git(&p) {
                return Err(crate::i18n::tr(
                    "Dépôt Git : il peut porter du travail, à retirer à la main.",
                )
                .to_string());
            }
            retirer_sous(&p, &racine)?;
            Ok(crate::tr!("Cache « {nom} » effacé.", nom = nom.clone()))
        }
        Genre::Paquets => {
            // Par hyprdesk-helper (MLG-507), sinon l'ancien chemin.
            hyprdesk_helper::client::run_or(&hyprdesk_helper::Verb::CleanupPackageCache, || {
                pkexec(&["paccache", "-r", &format!("-k{PAQUETS_GARDÉS}")]).map(|_| ())
            })?;
            Ok(crate::tr!(
                "Cache des paquets réduit : {k} versions de chaque paquet gardées.",
                k = PAQUETS_GARDÉS
            ))
        }
        Genre::Journaux => {
            hyprdesk_helper::client::run_or(&hyprdesk_helper::Verb::CleanupJournal, || {
                pkexec(&["journalctl", &format!("--vacuum-size={JOURNAUX_GARDÉS}")]).map(|_| ())
            })?;
            Ok(crate::i18n::tr("Journaux réduits à 500 Mo.").to_string())
        }
        Genre::Agent(a, p) => {
            let (n, octets) = agents::appliquer(&agents::Racines::du_poste(), *a, *p)?;
            Ok(crate::tr!(
                "{agent} : {n} élément(s) retiré(s), {size} repris.",
                agent = a.nom(),
                n = n,
                size = ds::short_size(octets)
            ))
        }
        Genre::Zone { chemin, debug_seul } => {
            let octets = zones::retirer(&home(), chemin, *debug_seul)?;
            Ok(if *debug_seul {
                crate::tr!(
                    "Dossiers debug retirés : {size} repris ; release reste.",
                    size = ds::short_size(octets)
                )
            } else {
                crate::tr!(
                    "Zone de compilation retirée : {size} repris.",
                    size = ds::short_size(octets)
                )
            })
        }
    }
}

/// Met `p` à la corbeille (volet d'occupation).
pub fn à_la_corbeille(p: &Path) -> Result<(), String> {
    trash::delete(p).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_lues() {
        assert_eq!(taille_humaine("3.9G"), Some((3.9 * 1073741824.0) as u64));
        assert_eq!(taille_humaine("512.0K"), Some(524288));
        assert_eq!(taille_humaine("1.5 GiB"), Some(1610612736));
        assert_eq!(taille_humaine("42"), Some(42));
        assert_eq!(taille_humaine("500M"), Some(524288000));
        assert_eq!(taille_humaine("abc"), None);
        assert_eq!(taille_humaine("3 X"), None);
    }

    #[test]
    fn sorties_des_outils() {
        assert_eq!(
            parse_journaux("Archived and active journals take up 3.9G in the file system.\n"),
            taille_humaine("3.9G")
        );
        assert_eq!(parse_journaux("No journal files were found."), None);
        assert_eq!(
            parse_paccache("==> finished dry run: 12 candidates (disk space saved: 1.5 GiB)\n"),
            Some(1610612736)
        );
        assert_eq!(
            parse_paccache("==> no candidate packages found for pruning\n"),
            Some(0)
        );
    }

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hyprdesk-menage-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Vider garde le dossier et ne suit pas les liens.
    #[test]
    fn vider_sans_suivre() {
        let d = dossier("vider");
        let dehors = dossier("dehors");
        std::fs::write(dehors.join("garde.txt"), "x").unwrap();
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/f"), "x").unwrap();
        std::fs::write(d.join("g"), "x").unwrap();
        std::os::unix::fs::symlink(&dehors, d.join("lien")).unwrap();
        assert_eq!(vider(&d).unwrap(), 3);
        assert!(d.is_dir() && std::fs::read_dir(&d).unwrap().next().is_none());
        assert!(dehors.join("garde.txt").exists());
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_dir_all(&dehors).unwrap();
    }

    /// Un cache se retire sous sa racine seulement ; un dépôt Git est écarté.
    #[test]
    fn retirer_un_cache() {
        let d = dossier("caches");
        std::fs::create_dir_all(d.join("appli/x")).unwrap();
        assert!(retirer_sous(&d.join("appli"), &d).is_ok());
        assert!(!d.join("appli").exists());
        assert!(retirer_sous(&d.join("../ailleurs"), &d).is_err());
        assert!(retirer_sous(Path::new("/etc"), &d).is_err());
        std::fs::create_dir_all(d.join("wt")).unwrap();
        std::fs::write(d.join("wt/.git"), "gitdir: /ailleurs").unwrap();
        assert!(dépôt_git(&d.join("wt")));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn total_du_releve() {
        let e = |taille, repris, empêché: bool| Élément {
            genre: Genre::Vignettes,
            taille,
            repris,
            chemin: None,
            empêché: empêché.then(String::new),
            root: false,
            minimum: false,
        };
        let r = Relevé {
            éléments: vec![
                e(100, None, false),
                e(1000, Some(10), false),
                e(5000, None, true),
            ],
            autres_caches: (0, 0),
        };
        assert_eq!(r.total(), 110);
    }
}
