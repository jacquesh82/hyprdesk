//! HyprIndex — l'index de fichiers de hyprdesk, le « $MFT » du bureau
//! (crate `hyprdesk-index`, MLG-465 et MLG-466).
//!
//! Aucun FS Linux n'a de table centrale des fichiers : cette crate la
//! reconstitue à la manière de plocate — un index inversé de trigrammes sur
//! les noms, construit par un parcours parallèle des volumes (ext4, btrfs,
//! xfs, NTFS et FAT montés…), tenu à jour par inotify (`notify`) et rescan
//! périodique, persisté en snapshot compressé.
//!
//! Le démon (binaire `hyprdesk-index`, `src/main.rs`) sert les requêtes sur
//! une socket unix ; le lanceur de hyprdesk l'interroge depuis son mode `:f`,
//! HyprFiles et le sélecteur de fichiers aussi ([`proto`]). Les réglages
//! (`index.paths`, `index.exclude`, `index.resources`…) sont résolus par
//! hyprdesk et passés au démon en ligne de commande ([`IndexConfig`]).
//!
//! La crate ne dépend pas de hyprdesk : la langue vient de `hyprdesk-i18n`,
//! les catégories de fichiers de `hyprdesk-preview`, la session Hyprland de
//! `hyprpanel-core`, et ce que seul hyprdesk sait (la
//! politique du poste) lui est fourni par [`hote`].

pub mod cgroup;
pub mod daemon;
pub mod disque;
pub mod hote;
pub mod index;
pub mod memoire;
pub mod processus;
pub mod proto;
pub mod reprise;
pub mod ressources;
pub mod scan;
pub mod store;
pub mod systeme;
pub mod watch;

use std::path::PathBuf;

use hyprdesk_i18n::tr;
pub use ressources::Ressources;

/// Nom du binaire du démon.
pub const BINAIRE: &str = "hyprdesk-index";

/// Le binaire du démon posé à côté de l'exécutable courant (hyprdesk le
/// pose dans le même dossier que lui), s'il est exécutable.
pub fn binaire_dedie() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let p = std::env::current_exe().ok()?.with_file_name(BINAIRE);
    let m = std::fs::metadata(&p).ok()?;
    (m.is_file() && m.permissions().mode() & 0o111 != 0).then_some(p)
}

/// Réglages de l'index, résolus par hyprdesk (`hd.config`) et passés au
/// démon en ligne de commande ; les défauts s'appliquent si absents.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexConfig {
    /// Racines à indexer : une racine = un volume (on ne traverse pas les
    /// montages).
    pub roots: Vec<PathBuf>,
    /// Noms de dossiers à exclure, en plus des exclusions par défaut.
    pub extra_excludes: Vec<String>,
    /// Expressions régulières exclues, appliquées au chemin complet.
    pub exclude_regex: Vec<String>,
    /// Extensions exclues (sans le point, ex. « iso », « vdi »).
    pub exclude_ext: Vec<String>,
    /// Catégories exclues (noms : documents, images, vidéos…).
    pub exclude_cat: Vec<String>,
    /// Taille maximale indexée, en Mio (0 : illimité).
    pub max_size: u64,
    /// Secondes entre deux rescans de sûreté (inotify peut rater des
    /// événements sur FUSE/NTFS ou saturer `max_user_watches`).
    pub interval: u64,
    /// Plafond de surveillances inotify (0 : la moitié de
    /// `max_user_watches`, voir [`processus::plafond`]) ; au-delà, le reste
    /// des racines passe au rescan périodique.
    pub max_watches: u64,
    /// Racines posées par l'utilisateur (`index.paths`), pas les défauts :
    /// seules celles-là s'indexent dans une session imbriquée (MLG-378).
    pub racines_choisies: bool,
    /// Consommation du démon (`index.resources`) : fils du parcours,
    /// priorité processeur et disque, pauses ([`ressources`]).
    pub ressources: Ressources,
    /// Où vit l'index (`index.storage`) : en mémoire, sur fichier, ou
    /// selon sa taille face à la mémoire ([`Stockage`]).
    pub stockage: Stockage,
}

/// Où vit l'index (`index.storage`, MLG-501).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stockage {
    /// En mémoire tant qu'il y tient (la moitié du budget du démon et de
    /// la mémoire disponible), sur fichier au-delà : le défaut.
    #[default]
    Auto,
    /// Toujours en mémoire : les recherches les plus rapides.
    Ram,
    /// Toujours sur fichier, interrogé en place : le moins de mémoire.
    Disque,
}

impl Stockage {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "auto" => Stockage::Auto,
            "ram" | "memory" | "memoire" | "mémoire" => Stockage::Ram,
            "disk" | "file" | "disque" | "fichier" => Stockage::Disque,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Stockage::Auto => "auto",
            Stockage::Ram => "ram",
            Stockage::Disque => "disk",
        }
    }

    pub const TOUS: [Stockage; 3] = [Stockage::Auto, Stockage::Ram, Stockage::Disque];
}

/// Rescan de sûreté toutes les six heures par défaut.
pub const DEFAULT_INTERVAL_SECS: u64 = 21_600;

/// Exclusions par défaut : artéfacts de build, caches et déchets.
pub const DEFAULT_EXCLUDES: &[&str] = &[
    ".git",
    ".cache",
    "node_modules",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    "lost+found",
    ".Trash",
];

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            roots: default_roots(),
            extra_excludes: Vec::new(),
            exclude_regex: Vec::new(),
            exclude_ext: Vec::new(),
            exclude_cat: Vec::new(),
            max_size: 0,
            interval: DEFAULT_INTERVAL_SECS,
            max_watches: 0,
            racines_choisies: false,
            ressources: Ressources::default(),
            stockage: Stockage::default(),
        }
    }
}

impl IndexConfig {
    /// Réglages passés au démon en ligne de commande (le lanceur les reprend
    /// de la configuration) : `--paths /a,/b --exclude nom --interval N
    /// --resources low`… Une option inconnue ou une valeur illisible est
    /// ignorée (défaut).
    pub fn depuis_args(args: &[String]) -> Self {
        fn liste(v: &str) -> impl Iterator<Item = &str> {
            v.split(',').map(str::trim).filter(|s| !s.is_empty())
        }
        let mut config = Self::default();
        let mut lits = args.iter();
        while let Some(a) = lits.next() {
            let Some(v) = (match a.as_str() {
                "--paths" | "--exclude" | "--exclude-regex" | "--exclude-ext" | "--exclude-cat"
                | "--max-size" | "--interval" | "--max-watches" | "--resources" | "--storage"
                | "--owner" => lits.next(),
                _ => continue,
            }) else {
                break;
            };
            match a.as_str() {
                "--paths" => {
                    let chemins: Vec<PathBuf> = liste(v).map(expand_root).collect();
                    // `racines_choisies` reste au lanceur : le démon reçoit
                    // aussi les racines par défaut en `--paths`
                    if !chemins.is_empty() {
                        config.roots = chemins;
                    }
                }
                "--exclude" => config.extra_excludes = liste(v).map(String::from).collect(),
                "--exclude-regex" => config.exclude_regex = liste(v).map(String::from).collect(),
                "--exclude-ext" => {
                    config.exclude_ext = liste(v)
                        .map(|x| x.trim_start_matches('.').to_lowercase())
                        .filter(|x| !x.is_empty())
                        .collect()
                }
                "--exclude-cat" => {
                    config.exclude_cat = liste(v).map(|x| x.to_lowercase()).collect()
                }
                "--max-size" => config.max_size = v.parse().unwrap_or(config.max_size),
                "--interval" => config.interval = v.parse().unwrap_or(config.interval),
                "--max-watches" => config.max_watches = v.parse().unwrap_or(config.max_watches),
                "--resources" => {
                    config.ressources = Ressources::parse(v).unwrap_or(config.ressources)
                }
                "--storage" => config.stockage = Stockage::parse(v).unwrap_or(config.stockage),
                _ => {} // --owner : lu à part
            }
        }
        config
    }

    /// La ligne de commande qui redonne ces réglages à
    /// [`IndexConfig::depuis_args`] (hors `--owner`).
    pub fn vers_args(&self) -> Vec<String> {
        let mut v = Vec::new();
        let mut paire = |k: &str, val: String| {
            v.push(k.to_string());
            v.push(val);
        };
        if !self.roots.is_empty() {
            let chemins: Vec<String> = self.roots.iter().map(|p| p.display().to_string()).collect();
            paire("--paths", chemins.join(","));
        }
        for (k, l) in [
            ("--exclude", &self.extra_excludes),
            ("--exclude-regex", &self.exclude_regex),
            ("--exclude-ext", &self.exclude_ext),
            ("--exclude-cat", &self.exclude_cat),
        ] {
            if !l.is_empty() {
                paire(k, l.join(","));
            }
        }
        if self.max_size > 0 {
            paire("--max-size", self.max_size.to_string());
        }
        paire("--interval", self.interval.to_string());
        if self.max_watches > 0 {
            paire("--max-watches", self.max_watches.to_string());
        }
        paire("--resources", self.ressources.as_str().to_string());
        // défaut omis : la ligne de commande d'un démon antérieur ne change
        // pas
        if self.stockage != Stockage::Auto {
            paire("--storage", self.stockage.as_str().to_string());
        }
        v
    }

    /// Liste d'exclusion complète : défauts + réglage utilisateur.
    pub fn excludes(&self) -> Vec<String> {
        let mut v: Vec<String> = DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect();
        // « .Trash-1000 » créé par gvfs sur les clés USB : préfixe couvert.
        v.push(".Trash-".to_string());
        v.extend(
            self.extra_excludes
                .iter()
                .filter(|s| !s.is_empty())
                .cloned(),
        );
        v
    }
}

/// Journal du démon (`HYPRDESK_LOG`, `info` par défaut) sur stderr.
pub fn init_tracing() {
    let filtre = tracing_subscriber::EnvFilter::try_from_env("HYPRDESK_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filtre)
        .with_target(false)
        .init();
}

/// Propriétaire passé au démon (`--owner <pid>`) : il sort quand ce
/// processus meurt.
pub fn proprietaire_args(args: &[String]) -> Option<u32> {
    args.iter()
        .position(|a| a == "--owner")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

/// Racines par défaut : le home et les volumes amovibles montés
/// (clés USB, disques Windows NTFS… sous /media et /run/media/$USER).
/// `index_removable = false` dans la politique du poste : le home seul.
pub fn default_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = home_dir() {
        roots.push(home);
    }
    if !crate::hote::amovibles() {
        return roots;
    }
    for base in media_bases() {
        if let Ok(entries) = std::fs::read_dir(&base) {
            for e in entries.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    roots.push(e.path());
                }
            }
        }
    }
    roots
}

/// « ~/Documents » → chemin absolu (le « ~ » ne s'expand pas tout seul).
pub fn expand_root(s: &str) -> PathBuf {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix('~')
        && let Some(home) = home_dir()
    {
        let rel = rest.strip_prefix('/').unwrap_or(rest);
        if rel.is_empty() {
            return home;
        }
        return home.join(rel);
    }
    PathBuf::from(t)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Taille lisible : « 980 o », « 1,2 Mo », « 3,4 Go ».
pub fn fmt_taille(octets: u64) -> String {
    const UNITES: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    let mut v = octets as f64;
    let mut u = 0usize;
    while v >= 1024.0 && u < UNITES.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{octets} o")
    } else {
        format!("{v:.1} {}", UNITES[u]).replace('.', ",")
    }
}

/// Dossiers où udisks/gvfs montent les volumes : /media et
/// /run/media/<utilisateur>.
fn media_bases() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("/media")];
    if let Some(user) = std::env::var_os("USER").filter(|u| !u.is_empty()) {
        let mut p = PathBuf::from("/run/media");
        p.push(user);
        v.push(p);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusion_par_defaut_et_supplementaires() {
        let c = IndexConfig {
            roots: vec![],
            extra_excludes: vec!["dist".into(), ".git".into(), String::new()],
            exclude_regex: vec!["\\.bak$".into()],
            exclude_ext: vec!["iso".into()],
            exclude_cat: vec!["vidéos".into()],
            max_size: 512,
            interval: 1,
            max_watches: 0,
            racines_choisies: false,
            ressources: Ressources::Low,
            stockage: Stockage::Auto,
        };
        let ex = c.excludes();
        assert!(ex.contains(&".git".to_string()));
        assert!(ex.contains(&"node_modules".to_string()));
        assert!(ex.contains(&".Trash-".to_string()));
        assert!(ex.contains(&"dist".to_string()));
        // le vide n'apporte rien
        assert!(!ex.iter().any(|s| s.is_empty()));
    }

    #[test]
    fn ligne_de_commande_aller_retour() {
        let c = IndexConfig {
            roots: vec![PathBuf::from("/home/u"), PathBuf::from("/media/cle")],
            extra_excludes: vec!["dist".into()],
            exclude_regex: vec!["\\.bak$".into()],
            exclude_ext: vec!["iso".into(), "vdi".into()],
            exclude_cat: vec!["vidéos".into()],
            max_size: 512,
            interval: 3600,
            max_watches: 1000,
            racines_choisies: false,
            ressources: Ressources::Minimal,
            stockage: Stockage::Disque,
        };
        assert_eq!(IndexConfig::depuis_args(&c.vers_args()), c);
        // stockage par défaut : rien sur la ligne de commande
        let auto = IndexConfig {
            stockage: Stockage::Auto,
            ..c.clone()
        };
        assert!(!auto.vers_args().contains(&"--storage".to_string()));
        assert_eq!(IndexConfig::depuis_args(&auto.vers_args()), auto);
        assert_eq!(Stockage::parse("fichier"), Some(Stockage::Disque));
        assert_eq!(Stockage::parse("RAM"), Some(Stockage::Ram));
        assert_eq!(Stockage::parse("ssd"), None);
        assert_eq!(IndexConfig::depuis_args(&[]).ressources, Ressources::Low);
        // valeur illisible : défaut ; option sans valeur : ignorée
        let args: Vec<String> = ["--resources", "turbo", "--interval"]
            .map(String::from)
            .to_vec();
        let e = IndexConfig::depuis_args(&args);
        assert_eq!(e.ressources, Ressources::Low);
        assert_eq!(e.interval, DEFAULT_INTERVAL_SECS);
        let owner: Vec<String> = ["--paths", "/a", "--owner", "42"]
            .map(String::from)
            .to_vec();
        assert_eq!(proprietaire_args(&owner), Some(42));
        assert_eq!(
            IndexConfig::depuis_args(&owner).roots,
            [PathBuf::from("/a")]
        );
    }

    #[test]
    fn expansion_du_tilde() {
        let home = std::env::var("HOME").unwrap_or_default();
        assert_eq!(
            expand_root("~/Documents"),
            PathBuf::from(&home).join("Documents")
        );
        assert_eq!(expand_root("~"), PathBuf::from(&home));
        assert_eq!(expand_root("/media/cle"), PathBuf::from("/media/cle"));
    }

    #[test]
    fn racines_par_defaut_contiennent_le_home() {
        let roots = default_roots();
        if let Some(home) = home_dir() {
            assert!(roots.contains(&home));
        }
    }

    #[test]
    fn tailles_lisibles() {
        assert_eq!(fmt_taille(980), "980 o");
        assert_eq!(fmt_taille(1024), "1,0 Ko");
        assert_eq!(fmt_taille(1_234_567), "1,2 Mo");
        assert_eq!(fmt_taille(3_500_000_000), "3,3 Go");
    }
}
