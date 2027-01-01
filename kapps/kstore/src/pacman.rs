//! Back-end pacman en lecture (STORE.5) : inventaire, candidats, détails et
//! dépôts, par la sortie des outils natifs (`pacman`, `pacman-conf`,
//! `vercmp`). Pas de libalpm : la CI et les paquets deb/rpm se construisent
//! sur Ubuntu, où ces analyses tournent sur des sorties enregistrées.
//!
//! Lecture seulement : jamais `-Sy` ni rien qui écrive la base, jamais de
//! verrou. Les outils sont cherchés dans les dossiers système et lancés dans
//! un environnement réduit, arguments séparés (aucun shell). L'ordre des
//! versions est celui de pacman (`-Qu`, `vercmp`), jamais calculé ici.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, UNIX_EPOCH};

use crate::backend::{Backend, BackendStatus, SearchQuery};
use crate::capacites::{Capabilities, Capability};
use crate::commande::{Sortie, executer_isole, trouver_systeme};
use crate::erreur::BackendError;
use crate::langue::{t, tf};
use crate::modele::{
    AppMetadata, BackendId, Confinement, Disponibilite, EtatInstallation, InstalledInstance,
    Integrite, PackageCandidate, PackageDetails, PackageRef, PolitiqueConfiance, Scope, Source,
    TrustAssessment, TypeSource, UpdateCandidate, expurger_uri,
};

const DELAI: Duration = Duration::from_secs(30);

/// Dépôts de la distribution Arch Linux (officiels seulement sur Arch).
pub const DEPOTS_OFFICIELS: &[&str] = &[
    "core",
    "extra",
    "multilib",
    "core-testing",
    "extra-testing",
    "multilib-testing",
    "core-staging",
    "extra-staging",
    "multilib-staging",
    "gnome-unstable",
    "kde-unstable",
];

/// Source des paquets installés absents des dépôts configurés (AUR,
/// construits à la main) : « étrangers » pour pacman.
pub const ETRANGER: &str = "local";

/// Dossier des entrées de bureau du système (lanceurs).
const APPLICATIONS: &str = "/usr/share/applications";

/// Chemins des outils.
#[derive(Debug, Clone)]
pub struct Outils {
    pub pacman: PathBuf,
    pub conf: Option<PathBuf>,
    pub vercmp: Option<PathBuf>,
}

impl Outils {
    /// Outils des dossiers système ; `None` sans `pacman`.
    pub fn systeme() -> Option<Self> {
        Some(Self {
            pacman: trouver_systeme("pacman")?,
            conf: trouver_systeme("pacman-conf"),
            vercmp: trouver_systeme("vercmp"),
        })
    }
}

// ---------------------------------------------------------------------------
// Analyse des sorties (C locale)

/// `pacman -Q` : « nom version ».
pub fn analyser_q(s: &str) -> Vec<(String, String)> {
    s.lines()
        .filter_map(|l| {
            let mut c = l.split_whitespace();
            Some((c.next()?.to_string(), c.next()?.to_string()))
        })
        .collect()
}

/// `pacman -Qq…` : un nom par ligne.
pub fn analyser_noms(s: &str) -> HashSet<String> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Ligne de `pacman -Sl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LigneSl {
    pub depot: String,
    pub nom: String,
    pub version: String,
    pub installe: bool,
}

/// `pacman -Sl` : « dépôt nom version [installed] » ou
/// « [installed: autre-version] ».
pub fn analyser_sl(s: &str) -> Vec<LigneSl> {
    s.lines()
        .filter_map(|l| {
            let mut c = l.splitn(4, ' ');
            Some(LigneSl {
                depot: c.next()?.to_string(),
                nom: c.next()?.to_string(),
                version: c.next()?.to_string(),
                installe: c.next().is_some_and(|r| r.starts_with("[installed")),
            })
        })
        .collect()
}

/// Résultat de `pacman -Ss` ou `-Qs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouve {
    pub depot: String,
    pub nom: String,
    pub version: String,
    pub resume: String,
}

/// `pacman -Ss` / `-Qs` : « dépôt/nom version (groupes) [installed] » puis
/// la description, en retrait de quatre espaces.
pub fn analyser_ss(s: &str) -> Vec<Trouve> {
    let mut out: Vec<Trouve> = Vec::new();
    for l in s.lines() {
        if let Some(desc) = l.strip_prefix("    ") {
            if let Some(d) = out.last_mut() {
                if !d.resume.is_empty() {
                    d.resume.push(' ');
                }
                d.resume.push_str(desc.trim());
            }
            continue;
        }
        let mut c = l.split_whitespace();
        let (Some(ref_), Some(version)) = (c.next(), c.next()) else {
            continue;
        };
        let Some((depot, nom)) = ref_.split_once('/') else {
            continue;
        };
        out.push(Trouve {
            depot: depot.into(),
            nom: nom.into(),
            version: version.into(),
            resume: String::new(),
        });
    }
    out
}

/// `pacman -Qu` : « nom ancienne -> nouvelle », sans les paquets ignorés
/// (`IgnorePkg`), que `-Syu` ne mettrait pas à jour.
pub fn analyser_qu(s: &str) -> Vec<(String, String, String)> {
    s.lines()
        .filter(|l| !l.contains("[ignored]"))
        .filter_map(|l| {
            let mut c = l.split_whitespace();
            let (nom, de, fleche, vers) = (c.next()?, c.next()?, c.next()?, c.next()?);
            (fleche == "->").then(|| (nom.into(), de.into(), vers.into()))
        })
        .collect()
}

/// `pacman -Si` / `-Qi` d'un paquet : « Clé   : valeur », les lignes de
/// suite (en retrait) rattachées à la clé précédente, une par ligne.
pub fn analyser_info(s: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut cle: Option<String> = None;
    for l in s.lines() {
        if l.trim().is_empty() {
            // Fin du premier paquet (un nom présent dans deux dépôts).
            if cle.is_some() {
                break;
            }
            continue;
        }
        if l.starts_with(' ') {
            if let Some(k) = &cle
                && let Some(v) = m.get_mut(k)
            {
                let v: &mut String = v;
                v.push('\n');
                v.push_str(l.trim());
            }
            continue;
        }
        if let Some((k, v)) = l.split_once(" : ") {
            let k = k.trim().to_string();
            m.insert(k.clone(), v.trim().to_string());
            cle = Some(k);
        }
    }
    m
}

/// Liste d'un champ d'information : « None » est vide ; les éléments sont
/// séparés par deux espaces, ou un par ligne (dépendances optionnelles).
pub fn liste(v: Option<&String>) -> Vec<String> {
    match v.map(String::as_str) {
        None | Some("None") | Some("") => Vec::new(),
        Some(v) => v
            .lines()
            .flat_map(|l| l.split("  "))
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(str::to_string)
            .collect(),
    }
}

/// « 6.40 MiB » → octets.
pub fn taille(v: &str) -> Option<u64> {
    let mut c = v.split_whitespace();
    let n: f64 = c.next()?.parse().ok()?;
    let mult = match c.next()? {
        "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0_f64.powi(4),
        _ => return None,
    };
    Some((n * mult).round() as u64)
}

/// `pacman-conf -v …` : « Clé = valeur ».
pub fn analyser_conf(s: &str) -> Vec<(String, String)> {
    s.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(" = ")?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

/// Preuve d'intégrité d'un dépôt d'après `SigLevel` (global puis celui du
/// dépôt). Sans réglage, pacman exige la signature des paquets.
pub fn integrite_de<'a>(jetons: impl IntoIterator<Item = &'a str>) -> Integrite {
    let mut i = Integrite::SignatureVerifiee;
    for j in jetons.into_iter().flat_map(str::split_whitespace) {
        if j.starts_with("Database") {
            continue;
        }
        match j.strip_prefix("Package").unwrap_or(j) {
            "Never" => i = Integrite::Aucune,
            "Optional" => i = Integrite::Inconnue,
            "Required" => i = Integrite::SignatureVerifiee,
            _ => {}
        }
    }
    i
}

/// `pacman -Qo fichiers…` : « /chemin is owned by paquet version ».
pub fn analyser_qo(s: &str) -> Vec<(String, String)> {
    s.lines()
        .filter_map(|l| {
            let (f, reste) = l.split_once(" is owned by ")?;
            Some((f.to_string(), reste.split_whitespace().next()?.to_string()))
        })
        .collect()
}

/// Identifiants AppStream livrés par un paquet (fichiers metainfo).
pub fn appstream_de(fichiers: &[String]) -> Vec<String> {
    fichiers
        .iter()
        .filter(|f| f.starts_with("/usr/share/metainfo/") || f.starts_with("/usr/share/appdata/"))
        .filter_map(|f| {
            let nom = f.rsplit('/').next()?;
            nom.strip_suffix(".metainfo.xml")
                .or_else(|| nom.strip_suffix(".appdata.xml"))
                .map(str::to_string)
        })
        .collect()
}

/// Échappe un mot pour l'expression régulière étendue de `-Ss`.
pub fn echapper(mot: &str) -> String {
    let mut s = String::with_capacity(mot.len());
    for c in mot.chars() {
        if "\\.^$|?*+()[]{}".contains(c) {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

/// « il y a 3 h » depuis une date Unix.
pub fn anciennete(depuis: u64, maintenant: u64) -> String {
    let s = maintenant.saturating_sub(depuis);
    if s < 3600 {
        tf("il y a {} min", &[&(s / 60)])
    } else if s < 2 * 86400 {
        tf("il y a {} h", &[&(s / 3600)])
    } else {
        tf("il y a {} j", &[&(s / 86400)])
    }
}

// ---------------------------------------------------------------------------
// Back-end

/// Dépôt configuré.
#[derive(Debug, Clone)]
struct Depot {
    nom: String,
    serveur: Option<String>,
    integrite: Integrite,
    actif: bool,
}

pub struct PacmanBackend {
    outils: Outils,
    /// `DBPath` (base locale et bases synchronisées).
    db: PathBuf,
    applications: PathBuf,
    /// Arch Linux : les dépôts officiels sont reconnus comme tels.
    arch: bool,
    integrites: OnceLock<HashMap<String, Integrite>>,
}

impl PacmanBackend {
    /// Back-end du système, si pacman y est.
    pub fn detecter() -> Option<Self> {
        let outils = Outils::systeme()?;
        let db = outils
            .conf
            .as_ref()
            .and_then(|c| executer_isole(c, &["DBPath"], DELAI).ok())
            .filter(Sortie::ok)
            .map(|s| s.stdout.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/var/lib/pacman/".into());
        let arch = crate::detection::OsRelease::lire()
            .and_then(|o| o.id)
            .as_deref()
            == Some("arch");
        Some(Self::avec(outils, db.into(), APPLICATIONS.into(), arch))
    }

    pub fn avec(outils: Outils, db: PathBuf, applications: PathBuf, arch: bool) -> Self {
        Self {
            outils,
            db,
            applications,
            arch,
            integrites: OnceLock::new(),
        }
    }

    fn lancer(&self, prog: &Path, args: &[&str], vide_ok: bool) -> Result<String, BackendError> {
        let s = executer_isole(prog, args, DELAI).map_err(|raison| {
            BackendError::BackendUnavailable {
                backend: BackendId::Pacman,
                raison,
            }
        })?;
        if s.ok() || (vide_ok && s.code == Some(1) && s.stdout.trim().is_empty()) {
            return Ok(s.stdout);
        }
        Err(BackendError::autre(
            s.stderr
                .lines()
                .next()
                .unwrap_or("pacman")
                .trim_start_matches("error: ")
                .to_string(),
        ))
    }

    fn pacman(&self, args: &[&str]) -> Result<String, BackendError> {
        self.lancer(&self.outils.pacman, args, false)
    }

    /// Lecture dont la réponse peut être vide (code 1 sans sortie).
    fn pacman_vide_ok(&self, args: &[&str]) -> Result<String, BackendError> {
        self.lancer(&self.outils.pacman, args, true)
    }

    /// Une transaction tient la base (`db.lck`) : gestionnaire occupé. Le
    /// verrou n'est jamais touché.
    pub fn verrou(&self) -> Result<(), BackendError> {
        if self.db.join("db.lck").exists() {
            return Err(BackendError::Busy {
                detenteur: Some(t("une autre transaction pacman").into()),
            });
        }
        Ok(())
    }

    /// Date de la base synchronisée d'un dépôt.
    pub fn synchronise(&self, depot: &str) -> Option<u64> {
        std::fs::metadata(self.db.join("sync").join(format!("{depot}.db")))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
    }

    /// Ordre de deux versions selon pacman (`vercmp`).
    pub fn comparer(&self, a: &str, b: &str) -> Result<Ordering, BackendError> {
        let vercmp = self
            .outils
            .vercmp
            .as_ref()
            .ok_or_else(|| BackendError::autre(t("vercmp introuvable")))?;
        // vercmp ne connaît pas `--` : deux arguments exactement.
        let s = self.lancer(vercmp, &[a, b], false)?;
        let n: i32 = s
            .trim()
            .parse()
            .map_err(|_| BackendError::autre(format!("vercmp : {}", s.trim())))?;
        Ok(n.cmp(&0))
    }

    fn depots(&self) -> Result<Vec<Depot>, BackendError> {
        let conf = self
            .outils
            .conf
            .as_ref()
            .ok_or(BackendError::UnsupportedCapability {
                capacite: Capability::Repositories,
            })?;
        let global = self.lancer(conf, &["SigLevel"], true)?;
        let noms = self.lancer(conf, &["--repo-list"], false)?;
        let mut out = Vec::new();
        for nom in noms.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let r = analyser_conf(&self.lancer(conf, &["-r", nom, "-v"], false)?);
            let valeurs = |k: &'static str| {
                r.iter()
                    .filter(move |(c, _)| c == k)
                    .map(|(_, v)| v.as_str())
            };
            let integrite = integrite_de(global.lines().chain(valeurs("SigLevel")));
            out.push(Depot {
                nom: nom.into(),
                serveur: valeurs("Server").next().map(expurger_uri),
                integrite,
                // `Usage` vide ou absent : pacman l'entend comme « All ».
                actif: true,
            });
        }
        Ok(out)
    }

    fn integrite(&self, depot: &str) -> Integrite {
        self.integrites
            .get_or_init(|| {
                self.depots()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|d| (d.nom, d.integrite))
                    .collect()
            })
            .get(depot)
            .copied()
            .unwrap_or(Integrite::Inconnue)
    }

    fn politique(&self, depot: &str) -> PolitiqueConfiance {
        if depot == ETRANGER {
            PolitiqueConfiance::NonApprouvee
        } else if self.arch && DEPOTS_OFFICIELS.contains(&depot) {
            PolitiqueConfiance::Officielle
        } else {
            // Ajouté à pacman.conf par l'administrateur.
            PolitiqueConfiance::Approuvee
        }
    }

    pub fn reference(depot: &str, nom: &str) -> PackageRef {
        PackageRef {
            backend: BackendId::Pacman,
            source_id: depot.into(),
            native_id: nom.into(),
            arch: None,
            branch: None,
            scope: Scope::System,
        }
    }

    fn candidat(&self, depot: &str, nom: &str, version: &str, resume: &str) -> PackageCandidate {
        let etranger = depot == ETRANGER;
        PackageCandidate {
            package: Self::reference(depot, nom),
            version: version.into(),
            metadata: AppMetadata {
                name: nom.into(),
                summary: resume.into(),
                origin: "pacman".into(),
                ..Default::default()
            },
            download_size: None,
            installed_size: None,
            disponibilite: if etranger {
                Disponibilite::Retire
            } else {
                Disponibilite::Disponible
            },
            trust: TrustAssessment {
                origin: depot.into(),
                integrite: if etranger {
                    Integrite::Inconnue
                } else {
                    self.integrite(depot)
                },
                source_trust: self.politique(depot),
                confinement: Confinement::Aucun,
                inconnues: if etranger {
                    vec![t("absent des dépôts configurés : provenance non vérifiable").into()]
                } else {
                    Vec::new()
                },
            },
        }
    }

    /// Nom → dépôt, dans l'ordre de priorité de pacman.conf.
    fn depots_par_nom(lignes: &[LigneSl]) -> HashMap<&str, &str> {
        let mut m = HashMap::new();
        for l in lignes {
            m.entry(l.nom.as_str()).or_insert(l.depot.as_str());
        }
        m
    }

    /// Lanceur de chaque paquet : première entrée de bureau qu'il livre.
    fn lanceurs(&self) -> HashMap<String, String> {
        let Ok(rd) = std::fs::read_dir(&self.applications) else {
            return HashMap::new();
        };
        let mut fichiers: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        fichiers.sort();
        let mut m = HashMap::new();
        for (f, paquet) in self.qo(&fichiers) {
            if let Some(nom) = f.file_name().and_then(|n| n.to_str()) {
                m.entry(paquet).or_insert_with(|| nom.to_string());
            }
        }
        m
    }

    /// `pacman -Qo` par lots : (fichier, nom du paquet).
    fn qo(&self, fichiers: &[PathBuf]) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        for lot in fichiers.chunks(500) {
            let mut args = vec!["-Qo", "--"];
            args.extend(lot.iter().filter_map(|f| f.to_str()));
            // Code 1 dès qu'un fichier n'appartient à aucun paquet : la
            // sortie garde les autres.
            if let Ok(s) = executer_isole(&self.outils.pacman, &args, DELAI) {
                out.extend(
                    analyser_qo(&s.stdout)
                        .into_iter()
                        .map(|(f, p)| (PathBuf::from(f), p)),
                );
            }
        }
        out
    }
}

impl Backend for PacmanBackend {
    fn id(&self) -> BackendId {
        BackendId::Pacman
    }

    fn probe(&self) -> Result<BackendStatus, BackendError> {
        let v = self.pacman(&["--version"])?;
        let mut detail = Vec::new();
        let maintenant = crate::maintenant();
        if let Ok(depots) = self.lancer_repo_list() {
            if let Some(plus_vieille) = depots.iter().filter_map(|d| self.synchronise(d)).min() {
                detail.push(tf(
                    "bases synchronisées {}",
                    &[&anciennete(plus_vieille, maintenant)],
                ));
            } else {
                detail.push(t("bases jamais synchronisées").into());
            }
        }
        if let Err(e) = self.verrou() {
            detail.push(e.to_string());
        }
        Ok(BackendStatus {
            available: true,
            version: crate::detection::version_pacman(&v),
            detail: (!detail.is_empty()).then(|| detail.join(" ; ")),
            demo: false,
        })
    }

    fn capabilities(&self) -> Capabilities {
        let mut c = Capabilities::de(&[
            Capability::Search,
            Capability::Inventory,
            Capability::Updates,
        ]);
        if self.outils.conf.is_some() {
            c = c.avec(Capability::Repositories);
        }
        c
    }

    fn sources(&self) -> Result<Vec<Source>, BackendError> {
        Ok(self
            .depots()?
            .into_iter()
            .map(|d| Source {
                id: d.nom.clone(),
                backend: BackendId::Pacman,
                kind: TypeSource::DepotNatif,
                trust: self.politique(&d.nom),
                synchronise: self.synchronise(&d.nom),
                name: d.nom,
                uri: d.serveur,
                enabled: d.actif,
            })
            .collect())
    }

    fn search(&self, query: &SearchQuery) -> Result<Vec<PackageCandidate>, BackendError> {
        let etrangers = analyser_noms(&self.pacman_vide_ok(&["-Qqm"])?);
        let mut out: Vec<PackageCandidate> = Vec::new();
        let mots: Vec<String> = query.text.split_whitespace().map(echapper).collect();
        if mots.is_empty() {
            // Tout le catalogue : `-Sl`, sans descriptions (rapide).
            for l in analyser_sl(&self.pacman(&["-Sl"])?) {
                out.push(self.candidat(&l.depot, &l.nom, &l.version, ""));
            }
            for (nom, v) in analyser_q(&self.pacman_vide_ok(&["-Qm"])?) {
                out.push(self.candidat(ETRANGER, &nom, &v, ""));
            }
        } else {
            let mut args = vec!["-Ss", "--"];
            args.extend(mots.iter().map(String::as_str));
            for r in analyser_ss(&self.pacman_vide_ok(&args)?) {
                out.push(self.candidat(&r.depot, &r.nom, &r.version, &r.resume));
            }
            if !etrangers.is_empty() {
                args[0] = "-Qs";
                for r in analyser_ss(&self.pacman_vide_ok(&args)?) {
                    if etrangers.contains(&r.nom) {
                        out.push(self.candidat(ETRANGER, &r.nom, &r.version, &r.resume));
                    }
                }
            }
        }
        if let Some(n) = query.limit {
            out.truncate(n);
        }
        Ok(out)
    }

    fn details(&self, target: &PackageRef) -> Result<PackageDetails, BackendError> {
        let nom = target.native_id.as_str();
        let info = if target.source_id == ETRANGER {
            self.pacman(&["-Qi", "--", nom])
        } else {
            self.pacman(&["-Si", "--", &format!("{}/{nom}", target.source_id)])
        }
        .map_err(|e| match e {
            BackendError::Other { .. } => BackendError::NotFound { cible: nom.into() },
            e => e,
        })?;
        let i = analyser_info(&info);
        let champ = |k: &str| i.get(k).filter(|v| v.as_str() != "None").cloned();
        let fichiers: Option<Vec<String>> = self.pacman(&["-Qlq", "--", nom]).ok().map(|s| {
            s.lines()
                .filter(|l| !l.ends_with('/'))
                .map(str::to_string)
                .collect()
        });
        let mut c = self.candidat(
            &target.source_id,
            nom,
            &champ("Version").unwrap_or_default(),
            &champ("Description").unwrap_or_default(),
        );
        c.metadata.license = Some(liste(i.get("Licenses")).join(", ")).filter(|l| !l.is_empty());
        c.metadata.homepage = champ("URL");
        c.download_size = i.get("Download Size").and_then(|v| taille(v));
        c.installed_size = i.get("Installed Size").and_then(|v| taille(v));
        Ok(PackageDetails {
            candidate: c,
            dependencies: liste(i.get("Depends On")),
            appstream_ids: fichiers.as_deref().map(appstream_de).unwrap_or_default(),
            conflicts: liste(i.get("Conflicts With")),
            files: fichiers,
        })
    }

    fn installed(&self) -> Result<Vec<InstalledInstance>, BackendError> {
        let tous = analyser_q(&self.pacman(&["-Q"])?);
        let deps = analyser_noms(&self.pacman_vide_ok(&["-Qqd"])?);
        let sl = analyser_sl(&self.pacman(&["-Sl"])?);
        let depots = Self::depots_par_nom(&sl);
        let lanceurs = self.lanceurs();
        Ok(tous
            .into_iter()
            .map(|(nom, version)| InstalledInstance {
                package: Self::reference(
                    depots.get(nom.as_str()).copied().unwrap_or(ETRANGER),
                    &nom,
                ),
                version,
                installation: None,
                etat: if deps.contains(&nom) {
                    EtatInstallation::Dependance
                } else {
                    EtatInstallation::Installe
                },
                launcher: lanceurs.get(&nom).cloned(),
            })
            .collect())
    }

    fn proprietaires(
        &self,
        fichiers: &[PathBuf],
    ) -> Result<Vec<(PathBuf, PackageRef)>, BackendError> {
        let paires = self.qo(fichiers);
        if paires.is_empty() {
            return Ok(Vec::new());
        }
        let sl = analyser_sl(&self.pacman(&["-Sl"])?);
        let depots = Self::depots_par_nom(&sl);
        Ok(paires
            .into_iter()
            .map(|(f, nom)| {
                let depot = depots.get(nom.as_str()).copied().unwrap_or(ETRANGER);
                (f, Self::reference(depot, &nom))
            })
            .collect())
    }

    /// Mises à jour connues des bases locales (fraîcheur dans la sonde et
    /// les sources) : `pacman -Qu`, sans synchroniser.
    fn updates(&self) -> Result<Vec<UpdateCandidate>, BackendError> {
        let maj = analyser_qu(&self.pacman_vide_ok(&["-Qu"])?);
        if maj.is_empty() {
            return Ok(Vec::new());
        }
        let sl = analyser_sl(&self.pacman(&["-Sl"])?);
        let depots = Self::depots_par_nom(&sl);
        Ok(maj
            .into_iter()
            .map(|(nom, from, to)| UpdateCandidate {
                package: Self::reference(
                    depots.get(nom.as_str()).copied().unwrap_or(ETRANGER),
                    &nom,
                ),
                from,
                to,
                download_size: None,
            })
            .collect())
    }
}

impl PacmanBackend {
    fn lancer_repo_list(&self) -> Result<Vec<String>, BackendError> {
        let conf = self
            .outils
            .conf
            .as_ref()
            .ok_or(BackendError::UnsupportedCapability {
                capacite: Capability::Repositories,
            })?;
        Ok(self
            .lancer(conf, &["--repo-list"], false)?
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SL: &str = "core acl 2.4.0-1 [installed]\ncore amd-ucode 20261124-1\nextra vlc 3.0.24-4 [installed: 3.0.23-1]\nextra lcms2 2.20-1 [installed]\nperso outil 1.0-1\n";
    const SS: &str = "extra/lcms2 2.20-1 [installed]\n    Small-footprint color management engine, version 2\nextra/swell-foop 50.0-1 (gnome-extra)\n    Clear the screen\nmultilib/lib32-lcms2 2.17-1\n    Small-footprint (32-bit)\n";
    const QS: &str = "local/lcms2 2.20-1\n    Small-footprint color management engine, version 2\nlocal/lcms-aur 0.1-1\n    Small-footprint AUR build\n";
    const Q: &str = "acl 2.4.0-1\nlcms2 2.20-1\nvlc 3.0.23-1\nlcms-aur 0.1-1\n";
    const QU: &str = "vlc 3.0.23-1 -> 3.0.24-4\nlinux 6.1-1 -> 6.2-1 [ignored]\n";
    const SI: &str = "Repository      : extra
Name            : vlc
Version         : 3.0.24-4
Description     : Free and open source cross-platform multimedia player and framework
Architecture    : x86_64
URL             : https://www.videolan.org/vlc/
Licenses        : GPL-2.0-or-later  LGPL-2.1-or-later
Groups          : None
Provides        : None
Depends On      : bash  hicolor-icon-theme  vlc-gui-qt=3.0.24
Optional Deps   : vlc-gui-ncurses: for ncurses TUI
                  vlc-gui-skins2: for Skins2 GUI
Conflicts With  : vlc-plugin
Replaces        : vlc-plugin
Download Size   : 6.40 MiB
Installed Size  : 42.16 MiB
Packager        : Antonio Rojas <arojas@archlinux.org>
Validated By    : SHA-256 Sum  Signature

Repository      : autre
Name            : vlc
";
    const QL: &str = "/usr/\n/usr/bin/vlc\n/usr/share/applications/vlc.desktop\n/usr/share/metainfo/\n/usr/share/metainfo/org.videolan.vlc.appdata.xml\n";

    #[test]
    fn listes_et_recherche() {
        let sl = analyser_sl(SL);
        assert_eq!(sl.len(), 5);
        assert!(sl[0].installe && !sl[1].installe && sl[2].installe);
        assert_eq!(sl[2].version, "3.0.24-4");
        let ss = analyser_ss(SS);
        assert_eq!(ss.len(), 3);
        assert_eq!(ss[0].depot, "extra");
        assert_eq!(
            ss[0].resume,
            "Small-footprint color management engine, version 2"
        );
        assert_eq!(ss[2].nom, "lib32-lcms2");
        assert_eq!(analyser_q(Q)[2], ("vlc".into(), "3.0.23-1".into()));
        assert_eq!(
            analyser_qu(QU),
            vec![("vlc".into(), "3.0.23-1".into(), "3.0.24-4".into())],
            "paquets ignorés écartés"
        );
        assert!(analyser_qu("").is_empty());
    }

    #[test]
    fn fiche_d_un_paquet() {
        let i = analyser_info(SI);
        assert_eq!(i["Repository"], "extra", "second paquet ignoré");
        assert_eq!(
            liste(i.get("Licenses")),
            ["GPL-2.0-or-later", "LGPL-2.1-or-later"]
        );
        assert_eq!(
            liste(i.get("Depends On")),
            ["bash", "hicolor-icon-theme", "vlc-gui-qt=3.0.24"]
        );
        assert_eq!(liste(i.get("Optional Deps")).len(), 2);
        assert!(liste(i.get("Provides")).is_empty());
        assert_eq!(taille(&i["Download Size"]), Some(6_710_886));
        assert_eq!(taille("12 B"), Some(12));
        assert_eq!(taille("n/a"), None);
        let f: Vec<String> = QL.lines().map(str::to_string).collect();
        assert_eq!(appstream_de(&f), ["org.videolan.vlc"]);
    }

    #[test]
    fn configuration_et_confiance() {
        let c = analyser_conf(
            "Usage = All\nServer = https://u:p@m.example/core\nSigLevel = Optional TrustAll\n",
        );
        assert_eq!(c.len(), 3);
        let global = "PackageRequired\nPackageTrustedOnly\nDatabaseOptional\n";
        assert_eq!(integrite_de(global.lines()), Integrite::SignatureVerifiee);
        assert_eq!(
            integrite_de(global.lines().chain(["Optional TrustAll"])),
            Integrite::Inconnue
        );
        assert_eq!(integrite_de(["Never"]), Integrite::Aucune);
        assert_eq!(
            integrite_de(["DatabaseNever"]),
            Integrite::SignatureVerifiee
        );
        assert_eq!(
            integrite_de([]),
            Integrite::SignatureVerifiee,
            "défaut de pacman"
        );
        assert_eq!(
            analyser_qo("/usr/share/applications/vlc.desktop is owned by vlc 3.0.24-4\n"),
            [("/usr/share/applications/vlc.desktop".into(), "vlc".into())]
        );
        assert_eq!(echapper("c++ (x)"), "c\\+\\+ \\(x\\)");
        assert_eq!(anciennete(0, 7200), "il y a 2 h");
        assert_eq!(anciennete(0, 600), "il y a 10 min");
        assert_eq!(anciennete(0, 3 * 86400), "il y a 3 j");
    }

    /// Faux outils : enregistrent leurs arguments, rendent les sorties
    /// ci-dessus. Tourne partout (sans pacman).
    struct Banc {
        _d: tempfile::TempDir,
        journal: PathBuf,
        db: PathBuf,
        backend: PacmanBackend,
    }

    fn banc(arch: bool) -> Banc {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        let fix = r.join("fix");
        std::fs::create_dir_all(&fix).unwrap();
        for (n, c) in [
            ("sl", SL),
            ("ss", SS),
            ("qs", QS),
            ("q", Q),
            ("qu", QU),
            ("si", SI),
            ("ql", QL),
            ("qm", "lcms-aur 0.1-1\n"),
            ("qqm", "lcms-aur\n"),
            ("qqd", "acl\nlcms2\n"),
            (
                "qo",
                "/x/applications/vlc.desktop is owned by vlc 3.0.23-1\n",
            ),
        ] {
            std::fs::write(fix.join(n), c).unwrap();
        }
        let journal = r.join("journal");
        let db = r.join("db");
        std::fs::create_dir_all(db.join("sync")).unwrap();
        std::fs::write(db.join("sync/core.db"), b"").unwrap();
        let apps = r.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("vlc.desktop"), b"").unwrap();
        let f = fix.display();
        let j = journal.display();
        let pacman = format!(
            "#!/bin/sh\nprintf 'pacman %s\\n' \"$*\" >> '{j}'\ncase \"$1\" in\n\
             --version) echo ' .--.   Pacman v7.1.0 - libalpm v16.0.1' ;;\n\
             -Q) cat '{f}/q' ;; -Qqd) cat '{f}/qqd' ;; -Qqm) cat '{f}/qqm' ;; -Qm) cat '{f}/qm' ;;\n\
             -Sl) cat '{f}/sl' ;; -Ss) cat '{f}/ss' ;; -Qs) cat '{f}/qs' ;; -Qu) cat '{f}/qu' ;;\n\
             -Si) [ \"$3\" = extra/vlc ] && cat '{f}/si' || {{ echo \"error: package '$3' was not found\" >&2; exit 1; }} ;;\n\
             -Qi) exit 1 ;;\n\
             -Qlq) [ \"$3\" = vlc ] && cat '{f}/ql' || exit 1 ;;\n\
             -Qo) cat '{f}/qo'; exit 1 ;;\n\
             *) exit 2 ;;\nesac\n"
        );
        let conf = format!(
            "#!/bin/sh\nprintf 'pacman-conf %s\\n' \"$*\" >> '{j}'\ncase \"$*\" in\n\
             --repo-list) printf 'core\\nextra\\nperso\\n' ;;\n\
             SigLevel) printf 'PackageRequired\\nDatabaseOptional\\n' ;;\n\
             '-r core -v') printf 'Usage = All\\nServer = https://u:secret@m.example/core/os/x86_64\\n' ;;\n\
             '-r extra -v') printf 'Server = https://m.example/extra/os/x86_64\\n' ;;\n\
             '-r perso -v') printf 'SigLevel = Optional TrustAll\\nServer = file:///srv/perso\\n' ;;\n\
             *) exit 2 ;;\nesac\n"
        );
        let vercmp = format!(
            "#!/bin/sh\nprintf 'vercmp %s\\n' \"$*\" >> '{j}'\n[ \"$1\" = \"$2\" ] && echo 0 || echo -1\n"
        );
        let mut chemins = Vec::new();
        for (n, s) in [
            ("pacman", pacman),
            ("pacman-conf", conf),
            ("vercmp", vercmp),
        ] {
            let p = r.join(n);
            std::fs::write(&p, s).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            chemins.push(p);
        }
        // Un script tout juste écrit peut être refusé à l'exécution (« text
        // file busy ») tant qu'un fork d'un autre test tient encore son
        // descripteur : attendre qu'il se lance.
        for c in &chemins {
            for _ in 0..100 {
                match std::process::Command::new(c).arg("--sonde").output() {
                    Err(e) if e.raw_os_error() == Some(26) => {
                        std::thread::sleep(std::time::Duration::from_millis(20))
                    }
                    _ => break,
                }
            }
        }
        std::fs::write(&journal, b"").unwrap();
        let backend = PacmanBackend::avec(
            Outils {
                pacman: chemins[0].clone(),
                conf: Some(chemins[1].clone()),
                vercmp: Some(chemins[2].clone()),
            },
            db.clone(),
            apps,
            arch,
        );
        Banc {
            _d: d,
            journal,
            db,
            backend,
        }
    }

    fn contenu(dossier: &Path) -> Vec<(PathBuf, u64)> {
        let mut v: Vec<_> = walk(dossier);
        v.sort();
        v
    }

    fn walk(d: &Path) -> Vec<(PathBuf, u64)> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(walk(&p));
            } else {
                v.push((p.clone(), std::fs::metadata(&p).unwrap().len()));
            }
        }
        v
    }

    #[test]
    fn contrat_lecture_seule() {
        let b = banc(true);
        let avant = contenu(&b.db);
        let p = &b.backend;

        let st = p.probe().unwrap();
        assert_eq!(st.version.as_deref(), Some("7.1.0"));
        assert!(st.available && !st.demo);
        assert!(st.detail.unwrap().contains("bases synchronisées"));

        let inst = p.installed().unwrap();
        assert_eq!(inst.len(), 4, "même nombre que pacman -Q");
        let vlc = inst.iter().find(|i| i.package.native_id == "vlc").unwrap();
        assert_eq!(vlc.version, "3.0.23-1");
        assert_eq!(vlc.package.source_id, "extra");
        assert_eq!(vlc.etat, EtatInstallation::Installe);
        assert_eq!(vlc.launcher.as_deref(), Some("vlc.desktop"));
        let acl = inst.iter().find(|i| i.package.native_id == "acl").unwrap();
        assert_eq!(acl.etat, EtatInstallation::Dependance);
        let aur = inst
            .iter()
            .find(|i| i.package.native_id == "lcms-aur")
            .unwrap();
        assert_eq!(aur.package.source_id, ETRANGER, "paquet étranger");

        let tout = p.search(&SearchQuery::texte("")).unwrap();
        assert_eq!(tout.len(), 6, "-Sl et les étrangers");
        let outil = tout
            .iter()
            .find(|c| c.package.native_id == "outil")
            .unwrap();
        assert_eq!(outil.trust.source_trust, PolitiqueConfiance::Approuvee);
        assert_eq!(
            outil.trust.integrite,
            Integrite::Inconnue,
            "SigLevel Optional"
        );
        let acl = tout.iter().find(|c| c.package.native_id == "acl").unwrap();
        assert_eq!(acl.trust.source_trust, PolitiqueConfiance::Officielle);
        assert_eq!(acl.trust.integrite, Integrite::SignatureVerifiee);
        let aur = tout
            .iter()
            .find(|c| c.package.source_id == ETRANGER)
            .unwrap();
        assert_eq!(aur.disponibilite, Disponibilite::Retire);
        assert!(!aur.trust.inconnues.is_empty(), "inconnue affichée");

        let r = p.search(&SearchQuery::texte("small footprint")).unwrap();
        assert_eq!(r.len(), 4, "-Ss plus le seul étranger de -Qs");
        assert!(r.iter().any(|c| c.package.source_id == ETRANGER));

        let maj = p.updates().unwrap();
        assert_eq!(maj.len(), 1);
        assert_eq!(
            (maj[0].from.as_str(), maj[0].to.as_str()),
            ("3.0.23-1", "3.0.24-4")
        );
        assert_eq!(
            maj[0].package.cle(),
            PacmanBackend::reference("extra", "vlc").cle()
        );

        let f = p
            .details(&PacmanBackend::reference("extra", "vlc"))
            .unwrap();
        assert_eq!(f.candidate.version, "3.0.24-4");
        assert_eq!(
            f.candidate.metadata.license.as_deref(),
            Some("GPL-2.0-or-later, LGPL-2.1-or-later")
        );
        assert_eq!(f.conflicts, ["vlc-plugin"]);
        assert_eq!(f.appstream_ids, ["org.videolan.vlc"]);
        assert_eq!(f.files.as_ref().unwrap().len(), 3, "dossiers écartés");
        assert!(matches!(
            p.details(&PacmanBackend::reference("extra", "absent")),
            Err(BackendError::NotFound { .. })
        ));

        let s = p.sources().unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(
            s[0].uri.as_deref(),
            Some("https://m.example/core/os/x86_64"),
            "expurgée"
        );
        assert!(s[0].synchronise.is_some() && s[1].synchronise.is_none());
        assert_eq!(p.comparer("1", "1").unwrap(), Ordering::Equal);
        assert_eq!(p.comparer("1", "2").unwrap(), Ordering::Less);

        // Rien d'écrit dans la base, aucun verrou posé.
        assert_eq!(contenu(&b.db), avant);
        assert!(!b.db.join("db.lck").exists());
        // Seulement des lectures : -Q…, -Sl, -Ss, -Si, --version ; jamais
        // de synchronisation (-Sy) ni de transaction.
        let journal = std::fs::read_to_string(&b.journal).unwrap();
        for l in journal.lines() {
            let mut c = l.split_whitespace();
            let (outil, op) = (c.next().unwrap(), c.next().unwrap_or(""));
            let permis = match outil {
                "pacman" => {
                    op == "--version"
                        || (op.starts_with("-Q") && !op.contains('k'))
                        || ["-Sl", "-Ss", "-Si"].contains(&op)
                }
                "pacman-conf" | "vercmp" => true,
                _ => false,
            };
            assert!(permis, "appel non permis : {l}");
            assert!(!l.contains("-Sy") && !l.contains("--sync") && !l.contains("--refresh"));
        }
    }

    #[test]
    fn verrou_present_occupe_sans_y_toucher() {
        let b = banc(false);
        std::fs::write(b.db.join("db.lck"), b"").unwrap();
        assert!(matches!(b.backend.verrou(), Err(BackendError::Busy { .. })));
        let st = b.backend.probe().unwrap();
        assert!(
            st.detail.unwrap().contains(
                &BackendError::Busy {
                    detenteur: Some(t("une autre transaction pacman").into())
                }
                .to_string()
            )
        );
        // Les lectures continuent ; le verrou reste.
        assert_eq!(b.backend.installed().unwrap().len(), 4);
        assert!(b.db.join("db.lck").exists());
        // Hors Arch, aucun dépôt n'est dit officiel.
        let c = b.backend.search(&SearchQuery::texte("")).unwrap();
        assert!(
            c.iter()
                .all(|c| c.trust.source_trust != PolitiqueConfiance::Officielle)
        );
    }

    /// Sur un poste Arch : l'inventaire concorde avec `pacman -Q`.
    #[test]
    #[ignore = "poste avec pacman"]
    fn inventaire_concorde_avec_pacman_q() {
        let p = PacmanBackend::detecter().expect("pacman");
        let q = std::process::Command::new("pacman")
            .arg("-Q")
            .output()
            .unwrap();
        let attendu = analyser_q(&String::from_utf8_lossy(&q.stdout));
        let mut vu: Vec<(String, String)> = p
            .installed()
            .unwrap()
            .into_iter()
            .map(|i| (i.package.native_id, i.version))
            .collect();
        vu.sort();
        let mut attendu = attendu;
        attendu.sort();
        assert_eq!(vu, attendu);
        assert!(!p.search(&SearchQuery::texte("")).unwrap().is_empty());
        assert!(!p.sources().unwrap().is_empty());
        assert_eq!(p.comparer("1.0-1", "1.0-2").unwrap(), Ordering::Less);
    }
}
