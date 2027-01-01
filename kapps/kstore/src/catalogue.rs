//! Catalogue des applications (STORE.4) : des paquets aux applications.
//!
//! Entrées : collections AppStream des back-ends actifs, metainfo installés
//! et Desktop Entries du système, rattachés à leur paquet par le
//! gestionnaire (`Backend::proprietaires`). Identité (§7.4) :
//! - rapprochement fort par identifiant AppStream, et par les anciens
//!   identifiants déclarés (`<provides><id>`) ; un paquet n'est rattaché que
//!   si son back-end le connaît dans la source d'où vient la collection
//!   (contrôle de provenance) ;
//! - secondaire par identifiant de Desktop Entry (`<launchable>`) ;
//! - jamais par ressemblance de nom ou d'icône : deux « Notes » d'identifiants
//!   différents restent deux fiches ;
//! - rapprochements manuels (lier, séparer) gardés avec leur date,
//!   annulables.
//!
//! L'index est refait d'un bloc quand ses entrées changent (signature) ;
//! l'ancien reste lisible pendant ce temps (WAL) : la fenêtre s'en sert.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::appstream::{self, Collection, Composant, EntreeBureau, IconeAs, Limites};
use crate::backend::SearchQuery;
use crate::modele::{AppIdentity, AppMetadata, BackendId, LienProvenance, PackageRef, Scope};
use crate::registre::Registre;
use crate::stockage::{Catalogue, ErreurStockage};

/// Application du catalogue (ligne de `apps`, métadonnées en JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppCatalogue {
    pub identite: AppIdentity,
    pub kind: String,
    pub metadata: AppMetadata,
    pub developpeur: Option<String>,
    /// Icône seulement distante : à télécharger dans le cache des médias.
    pub icone_distante: Option<String>,
    pub mots_cles: Vec<String>,
    pub lanceurs: Vec<String>,
}

impl AppCatalogue {
    /// Application (mode Applications), et non greffon, police, pilote…
    pub fn est_application(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "desktop-application" | "console-application" | "web-application" | "desktop" | ""
        )
    }
}

/// D'où vient une collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrigineCollection {
    pub fichier: PathBuf,
    pub backend: BackendId,
    /// Source du back-end que décrit la collection (`extra`, `flathub`).
    pub source_id: String,
    pub scope: Scope,
    /// Dossier des icônes en cache.
    pub icones: Option<PathBuf>,
}

/// Rapprochement manuel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LienManuel {
    pub id: i64,
    /// `lier` ou `separer`.
    pub action: String,
    pub app_a: String,
    pub app_b: String,
    pub cree_le: u64,
    pub annule_le: Option<u64>,
}

/// Ce qu'on rapproche.
#[derive(Debug, Default)]
pub struct Entrees {
    pub collections: Vec<(OrigineCollection, Collection)>,
    /// Metainfo installés et leur fichier.
    pub metainfos: Vec<(PathBuf, Composant)>,
    pub bureaux: Vec<(PathBuf, EntreeBureau)>,
    /// Fichier installé → paquet propriétaire (dit par le gestionnaire).
    pub proprietaires: HashMap<PathBuf, PackageRef>,
    /// Clés des paquets connus des back-ends actifs (`PackageRef::cle`).
    pub connus: HashSet<String>,
    /// Liens manuels en vigueur (non annulés).
    pub liens: Vec<LienManuel>,
}

/// Paquet d'une collection, si son back-end le connaît dans cette source.
fn variante_de(
    o: &OrigineCollection,
    c: &Composant,
    connus: &HashSet<String>,
) -> Option<PackageRef> {
    let p = match o.backend {
        BackendId::Flatpak => {
            let b = c.bundle.as_deref()?;
            let mut parts = b.split('/');
            let (_kind, _id, arch, branch) =
                (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            PackageRef {
                backend: BackendId::Flatpak,
                source_id: o.source_id.clone(),
                native_id: b.into(),
                arch: Some(arch.into()),
                branch: Some(branch.into()),
                scope: o.scope,
            }
        }
        b => PackageRef {
            backend: b,
            source_id: o.source_id.clone(),
            native_id: c.pkgname.clone()?,
            arch: None,
            branch: None,
            scope: o.scope,
        },
    };
    connus.contains(&p.cle()).then_some(p)
}

/// Ensemble disjoint (union-find) sur des identifiants.
struct Unions {
    parent: HashMap<String, String>,
}

impl Unions {
    fn racine(&mut self, x: &str) -> String {
        let mut r = x.to_string();
        while let Some(p) = self.parent.get(&r) {
            if *p == r {
                break;
            }
            r = p.clone();
        }
        // Compression du chemin.
        let mut y = x.to_string();
        while let Some(p) = self.parent.get(&y).cloned() {
            if p == r {
                break;
            }
            self.parent.insert(y, r.clone());
            y = p;
        }
        r
    }

    fn unir(&mut self, a: &str, b: &str) {
        let (ra, rb) = (self.racine(a), self.racine(b));
        if ra != rb {
            // La plus petite clé l'emporte : résultat stable.
            let (garde, suit) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent.insert(suit, garde);
        }
    }
}

/// Une contribution à une application.
struct Morceau {
    /// Rang de préférence des métadonnées (plus petit = préféré).
    rang: u8,
    composant: Composant,
    variante: Option<(PackageRef, LienProvenance)>,
}

fn icone_texte(i: &IconeAs) -> Option<String> {
    match i {
        IconeAs::Stock(n) => Some(n.clone()),
        IconeAs::Locale(p) => p.to_str().map(str::to_string),
        IconeAs::Distante(_) => None,
    }
}

/// Construit les applications. Pur : testable sans machine.
pub fn construire(e: &Entrees) -> Vec<AppCatalogue> {
    let mut morceaux: Vec<(String, Morceau)> = Vec::new();
    for (o, col) in &e.collections {
        // Les collections du gestionnaire natif d'abord, puis Flatpak.
        let rang = if o.backend == BackendId::Flatpak {
            3
        } else {
            2
        };
        for c in &col.composants {
            let variante = variante_de(o, c, &e.connus).map(|p| {
                (
                    p,
                    LienProvenance::AppStream {
                        source_id: o.source_id.clone(),
                    },
                )
            });
            morceaux.push((
                c.id.clone(),
                Morceau {
                    rang,
                    composant: c.clone(),
                    variante,
                },
            ));
        }
    }
    for (f, c) in &e.metainfos {
        let variante = e.proprietaires.get(f).map(|p| {
            (
                p.clone(),
                LienProvenance::AppStream {
                    source_id: format!("metainfo:{}", p.source_id),
                },
            )
        });
        // Le metainfo installé décrit la version présente : préféré.
        morceaux.push((
            c.id.clone(),
            Morceau {
                rang: 1,
                composant: c.clone(),
                variante,
            },
        ));
    }

    // Identifiants AppStream et alias déclarés.
    let ids: HashSet<String> = morceaux.iter().map(|(id, _)| id.clone()).collect();
    let mut u = Unions {
        parent: ids.iter().map(|i| (i.clone(), i.clone())).collect(),
    };
    let separes: HashSet<(String, String)> = e
        .liens
        .iter()
        .filter(|l| l.action == "separer")
        .flat_map(|l| {
            [
                (l.app_a.clone(), l.app_b.clone()),
                (l.app_b.clone(), l.app_a.clone()),
            ]
        })
        .collect();
    let mut aretes: Vec<(String, String)> = Vec::new();
    for (id, m) in &morceaux {
        for f in &m.composant.fournit {
            if ids.contains(f) && f != id {
                aretes.push((id.clone(), f.clone()));
            }
        }
    }
    for l in e.liens.iter().filter(|l| l.action == "lier") {
        if ids.contains(&l.app_a) && ids.contains(&l.app_b) {
            aretes.push((l.app_a.clone(), l.app_b.clone()));
        }
    }
    for (a, b) in &aretes {
        if !separes.contains(&(a.clone(), b.clone())) {
            u.unir(a, b);
        }
    }

    // Desktop Entries : rattachées par leur identifiant à un composant qui
    // les lance (ou dont c'est l'identifiant), sinon applications à part.
    let mut par_lanceur: HashMap<String, String> = HashMap::new();
    for (id, m) in &morceaux {
        for l in m
            .composant
            .lanceurs
            .iter()
            .chain(m.composant.fournit.iter())
        {
            if l.ends_with(".desktop") {
                par_lanceur.entry(l.clone()).or_insert_with(|| id.clone());
            }
        }
        let comme_desktop = if id.ends_with(".desktop") {
            id.clone()
        } else {
            format!("{id}.desktop")
        };
        par_lanceur
            .entry(comme_desktop)
            .or_insert_with(|| id.clone());
    }
    let mut seuls: Vec<(String, Morceau)> = Vec::new();
    for (f, b) in &e.bureaux {
        let Some(p) = e.proprietaires.get(f) else {
            continue;
        };
        let variante = (
            p.clone(),
            LienProvenance::DesktopId {
                source_id: p.source_id.clone(),
            },
        );
        match par_lanceur.get(&b.id) {
            Some(id) => morceaux.push((
                id.clone(),
                Morceau {
                    rang: 4,
                    composant: composant_de(b),
                    variante: Some(variante),
                },
            )),
            None if !b.cachee => seuls.push((
                format!("desktop:{}", b.id),
                Morceau {
                    rang: 4,
                    composant: composant_de(b),
                    variante: Some(variante),
                },
            )),
            None => {}
        }
    }

    // Groupes.
    let mut groupes: BTreeMap<String, Vec<(String, Morceau)>> = BTreeMap::new();
    for (id, m) in morceaux {
        let r = u.racine(&id);
        groupes.entry(r).or_default().push((id, m));
    }
    for (id, m) in seuls {
        groupes.entry(id.clone()).or_default().push((id, m));
    }

    let mut out = Vec::new();
    for (_racine, mut g) in groupes {
        g.sort_by(|a, b| a.1.rang.cmp(&b.1.rang).then(a.0.cmp(&b.0)));
        let mut variants: Vec<(PackageRef, LienProvenance)> = Vec::new();
        let mut vues = HashSet::new();
        for (_, m) in &g {
            if let Some((p, l)) = &m.variante
                && vues.insert(p.cle())
            {
                variants.push((p.clone(), l.clone()));
            }
        }
        // Sans paquet connu d'un back-end actif : rien à proposer.
        if variants.is_empty() {
            continue;
        }
        let principal = &g[0].1.composant;
        let id = g[0].0.clone();
        let appstream_ids: BTreeSet<String> = g
            .iter()
            .map(|(i, _)| i.clone())
            .filter(|i| !i.starts_with("desktop:"))
            .collect();
        let mut aliases: BTreeSet<String> = BTreeSet::new();
        let mut categories: Vec<String> = Vec::new();
        let mut mots: BTreeSet<String> = BTreeSet::new();
        let mut lanceurs: BTreeSet<String> = BTreeSet::new();
        let mut icone = None;
        let mut icone_distante = None;
        let mut description = None;
        let mut licence = None;
        let mut site = None;
        let mut developpeur = None;
        let mut captures = Vec::new();
        for (_, m) in &g {
            let c = &m.composant;
            aliases.extend(
                c.fournit
                    .iter()
                    .filter(|f| !appstream_ids.contains(*f))
                    .cloned(),
            );
            lanceurs.extend(c.lanceurs.iter().cloned());
            mots.extend(c.mots_cles.iter().cloned());
            if categories.is_empty() {
                categories = c.categories.clone();
            }
            for i in &c.icones {
                match i {
                    IconeAs::Distante(u) if icone_distante.is_none() => {
                        icone_distante = Some(u.clone())
                    }
                    i if icone.is_none() => icone = icone_texte(i),
                    _ => {}
                }
            }
            description = description.or_else(|| c.description.clone());
            licence = licence.or_else(|| c.licence.clone());
            site = site.or_else(|| c.site.clone());
            developpeur = developpeur.or_else(|| c.developpeur.clone());
            if captures.is_empty() {
                captures = c.captures.clone();
            }
        }
        let origin = g
            .iter()
            .find_map(|(_, m)| {
                m.variante
                    .as_ref()
                    .map(|(p, _)| format!("appstream:{}:{}", p.backend.as_str(), p.source_id))
            })
            .unwrap_or_default();
        out.push(AppCatalogue {
            identite: AppIdentity {
                id: id.clone(),
                appstream_ids: appstream_ids.into_iter().collect(),
                aliases: aliases.into_iter().collect(),
                variants,
            },
            kind: if principal.kind.is_empty() {
                "desktop-application".into()
            } else {
                principal.kind.clone()
            },
            metadata: AppMetadata {
                name: principal.nom.clone(),
                summary: principal.resume.clone(),
                description,
                categories,
                icon: icone,
                screenshots: captures,
                license: licence,
                homepage: site,
                locale: Some(crate::langue::code().into()),
                origin,
            },
            developpeur,
            icone_distante,
            mots_cles: mots.into_iter().collect(),
            lanceurs: lanceurs.into_iter().collect(),
        });
    }
    out
}

/// Composant tiré d'une Desktop Entry (rapprochement secondaire).
fn composant_de(b: &EntreeBureau) -> Composant {
    Composant {
        id: format!("desktop:{}", b.id),
        kind: "desktop-application".into(),
        nom: b.nom.clone(),
        resume: b.resume.clone(),
        categories: b.categories.clone(),
        mots_cles: b.mots_cles.clone(),
        icones: b
            .icone
            .iter()
            .map(|i| {
                if i.starts_with('/') {
                    IconeAs::Locale(i.into())
                } else {
                    IconeAs::Stock(i.clone())
                }
            })
            .collect(),
        lanceurs: vec![b.id.clone()],
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Découverte sur la machine

/// Racines lues (remplaçables pour les essais).
#[derive(Debug, Clone)]
pub struct Racines {
    /// Collections de distribution (`swcatalog/xml`, `app-info/xmls`).
    pub collections: Vec<PathBuf>,
    /// Icônes en cache des collections (`swcatalog/icons`).
    pub icones: Vec<PathBuf>,
    /// Installations Flatpak (`/var/lib/flatpak`, `~/.local/share/flatpak`).
    pub flatpak: Vec<(PathBuf, Scope)>,
    pub metainfo: Vec<PathBuf>,
    pub applications: Vec<PathBuf>,
}

impl Racines {
    pub fn systeme() -> Self {
        let mut flatpak = vec![(PathBuf::from("/var/lib/flatpak"), Scope::System)];
        if let Some(h) = std::env::var_os("HOME") {
            let data = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(h).join(".local/share"));
            flatpak.push((data.join("flatpak"), Scope::User));
        }
        Self {
            collections: vec![
                "/usr/share/swcatalog/xml".into(),
                "/usr/share/app-info/xmls".into(),
                "/var/cache/swcatalog/xml".into(),
            ],
            icones: vec![
                "/usr/share/swcatalog/icons".into(),
                "/usr/share/app-info/icons".into(),
            ],
            flatpak,
            metainfo: vec!["/usr/share/metainfo".into(), "/usr/share/appdata".into()],
            applications: vec!["/usr/share/applications".into()],
        }
    }
}

fn fichiers(dossier: &Path, suffixes: &[&str]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dossier)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| suffixes.iter().any(|s| n.ends_with(s)))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Collections présentes pour les back-ends actifs.
pub fn collections(r: &Racines, actifs: &[BackendId]) -> Vec<OrigineCollection> {
    let mut out = Vec::new();
    if actifs.contains(&BackendId::Pacman) {
        for d in &r.collections {
            for f in fichiers(d, &[".xml", ".xml.gz"]) {
                let nom = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                let source = nom.trim_end_matches(".gz").trim_end_matches(".xml");
                out.push(OrigineCollection {
                    source_id: source.into(),
                    backend: BackendId::Pacman,
                    scope: Scope::System,
                    icones: r.icones.iter().find(|i| i.is_dir()).cloned(),
                    fichier: f,
                });
            }
        }
    }
    if actifs.contains(&BackendId::Flatpak) {
        for (base, scope) in &r.flatpak {
            let Ok(remotes) = std::fs::read_dir(base.join("appstream")) else {
                continue;
            };
            for remote in remotes.flatten() {
                let Ok(arches) = std::fs::read_dir(remote.path()) else {
                    continue;
                };
                for arch in arches.flatten() {
                    let active = arch.path().join("active");
                    let f = ["appstream.xml.gz", "appstream.xml"]
                        .iter()
                        .map(|n| active.join(n))
                        .find(|p| p.is_file());
                    if let Some(f) = f {
                        out.push(OrigineCollection {
                            fichier: f,
                            backend: BackendId::Flatpak,
                            source_id: remote.file_name().to_string_lossy().into_owned(),
                            scope: *scope,
                            icones: Some(active.join("icons")),
                        });
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Index

/// Collection inscrite dans l'index (diagnostics).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionIndexee {
    pub fichier: String,
    pub backend: String,
    pub composants: u64,
    pub erreur: Option<String>,
}

/// Compte rendu d'une indexation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RapportIndex {
    /// Index refait (ses entrées avaient changé).
    pub refait: bool,
    pub applications: usize,
    /// Fichier, composants lus ou erreur.
    pub collections: Vec<(PathBuf, Result<usize, String>)>,
    pub millisecondes: u64,
}

const CLE_SIGNATURE: &str = "index:signature";

/// Signature des entrées : fichiers (taille, date), langue, paquets connus,
/// liens manuels. Inchangée : l'index est gardé.
fn signature(fichiers: &[PathBuf], connus: &HashSet<String>, liens: &[LienManuel]) -> String {
    let mut s = String::new();
    s.push_str(crate::langue::code());
    for f in fichiers {
        if let Ok(m) = std::fs::metadata(f) {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            s.push_str(&format!("|{}:{}:{t}", f.display(), m.len()));
        }
    }
    let mut c: Vec<&String> = connus.iter().collect();
    c.sort();
    let mut h = crate::fnv1a(s.as_bytes());
    for k in c {
        h ^= crate::fnv1a(k.as_bytes());
        h = h.wrapping_mul(0x100000001b3);
    }
    for l in liens {
        h ^= crate::fnv1a(format!("{}|{}|{}", l.action, l.app_a, l.app_b).as_bytes());
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

impl Catalogue {
    /// Liens manuels en vigueur.
    pub fn liens(&self) -> Result<Vec<LienManuel>, ErreurStockage> {
        let mut st = self.connexion().prepare(
            "SELECT id, action, app_a, app_b, cree_le, annule_le FROM liens_manuels
             WHERE annule_le IS NULL ORDER BY id",
        )?;
        let v = st
            .query_map([], |r| {
                Ok(LienManuel {
                    id: r.get(0)?,
                    action: r.get(1)?,
                    app_a: r.get(2)?,
                    app_b: r.get(3)?,
                    cree_le: r.get::<_, i64>(4)? as u64,
                    annule_le: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    fn lien(&self, action: &str, a: &str, b: &str) -> Result<i64, ErreurStockage> {
        self.connexion().execute(
            "INSERT INTO liens_manuels (action, app_a, app_b, cree_le) VALUES (?1, ?2, ?3, ?4)",
            params![action, a, b, crate::maintenant() as i64],
        )?;
        Ok(self.connexion().last_insert_rowid())
    }

    /// Rapproche deux applications (identifiants AppStream).
    pub fn lier(&self, a: &str, b: &str) -> Result<i64, ErreurStockage> {
        self.lien("lier", a, b)
    }

    /// Défait un rapprochement automatique entre deux identifiants.
    pub fn separer(&self, a: &str, b: &str) -> Result<i64, ErreurStockage> {
        self.lien("separer", a, b)
    }

    /// Annule un lien manuel (il reste dans la table, daté).
    pub fn annuler_lien(&self, id: i64) -> Result<bool, ErreurStockage> {
        Ok(self.connexion().execute(
            "UPDATE liens_manuels SET annule_le = ?2 WHERE id = ?1 AND annule_le IS NULL",
            params![id, crate::maintenant() as i64],
        )? == 1)
    }

    /// Remplace tout l'index par `apps`, en une transaction.
    pub fn ecrire_index(
        &self,
        apps: &[AppCatalogue],
        collections: &[(OrigineCollection, Result<usize, String>)],
        signature: &str,
    ) -> Result<(), ErreurStockage> {
        let c = self.connexion();
        let tx = c.unchecked_transaction()?;
        let fts = self.plein_texte();
        tx.execute_batch(
            "DELETE FROM variants; DELETE FROM app_aliases; DELETE FROM apps; DELETE FROM collections;",
        )?;
        tx.execute_batch(if fts {
            "DELETE FROM apps_fts;"
        } else {
            "DELETE FROM apps_search;"
        })?;
        let maintenant = crate::maintenant() as i64;
        {
            let mut app = tx.prepare(
                "INSERT INTO apps (id, name, summary, metadata, updated_at, kind, categories, licence_connue, backends)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            let mut alias = tx.prepare(
                "INSERT OR IGNORE INTO app_aliases (alias, app_id, provenance) VALUES (?1, ?2, ?3)",
            )?;
            let mut var = tx.prepare(
                "INSERT OR IGNORE INTO variants (app_id, package_key, package, version, provenance)
                 VALUES (?1, ?2, ?3, NULL, ?4)",
            )?;
            let mut rech = tx.prepare(if fts {
                "INSERT INTO apps_fts (app_id, name, summary, keywords) VALUES (?1, ?2, ?3, ?4)"
            } else {
                "INSERT INTO apps_search (app_id, texte) VALUES (?1, ?2 || ' ' || ?3 || ' ' || ?4)"
            })?;
            for a in apps {
                let id = &a.identite.id;
                let backends: BTreeSet<&str> = a
                    .identite
                    .variants
                    .iter()
                    .map(|(p, _)| p.backend.as_str())
                    .collect();
                let json = serde_json::to_string(a).map_err(|e| ErreurStockage(e.to_string()))?;
                app.execute(params![
                    id,
                    a.metadata.name,
                    a.metadata.summary,
                    json,
                    maintenant,
                    a.kind,
                    format!("|{}|", a.metadata.categories.join("|")),
                    a.metadata.license.is_some() as i64,
                    format!("|{}|", backends.into_iter().collect::<Vec<_>>().join("|")),
                ])?;
                for x in a.identite.appstream_ids.iter().chain(&a.identite.aliases) {
                    if x != id {
                        alias.execute(params![x, id, "appstream"])?;
                    }
                }
                for (p, l) in &a.identite.variants {
                    var.execute(params![
                        id,
                        p.cle(),
                        serde_json::to_string(p).map_err(|e| ErreurStockage(e.to_string()))?,
                        serde_json::to_string(l).map_err(|e| ErreurStockage(e.to_string()))?,
                    ])?;
                }
                rech.execute(params![id, a.metadata.name, a.metadata.summary, mots(a)])?;
            }
            let mut col = tx.prepare(
                "INSERT OR REPLACE INTO collections (fichier, backend, source_id, composants, erreur, indexe_le)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (o, r) in collections {
                col.execute(params![
                    o.fichier.to_string_lossy(),
                    o.backend.as_str(),
                    o.source_id,
                    *r.as_ref().unwrap_or(&0) as i64,
                    r.as_ref().err(),
                    maintenant,
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO metadata_cache (key, value, fetched_at, expires_at) VALUES (?1, ?2, ?3, NULL)
             ON CONFLICT(key) DO UPDATE SET value = ?2, fetched_at = ?3",
            params![CLE_SIGNATURE, signature.as_bytes(), maintenant],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn signature_index(&self) -> Option<String> {
        self.connexion()
            .query_row(
                "SELECT value FROM metadata_cache WHERE key = ?1",
                [CLE_SIGNATURE],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
            .ok()
            .flatten()
            .map(|v| String::from_utf8_lossy(&v).into_owned())
    }

    /// Toutes les applications de l'index.
    pub fn applications(&self) -> Result<Vec<AppCatalogue>, ErreurStockage> {
        let mut st = self
            .connexion()
            .prepare("SELECT metadata FROM apps ORDER BY name COLLATE NOCASE")?;
        let v = st
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|j| j.ok())
            .filter_map(|j| serde_json::from_str(&j).ok())
            .collect();
        Ok(v)
    }

    /// Collections indexées.
    pub fn collections(&self) -> Result<Vec<CollectionIndexee>, ErreurStockage> {
        let mut st = self.connexion().prepare(
            "SELECT fichier, backend, composants, erreur FROM collections ORDER BY fichier",
        )?;
        let v = st
            .query_map([], |r| {
                Ok(CollectionIndexee {
                    fichier: r.get(0)?,
                    backend: r.get(1)?,
                    composants: r.get::<_, i64>(2)? as u64,
                    erreur: r.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    /// Recherche locale (§3.1) : nom, identifiants, alias, paquets, résumé,
    /// catégories, mots-clés, développeur, source ; filtres ; tri par
    /// pertinence (BM25 pondéré : nom, résumé, le reste) ou par nom. Aucun
    /// classement de popularité.
    pub fn chercher(&self, q: &Requete) -> Result<Vec<AppCatalogue>, ErreurStockage> {
        let mut filtres = Vec::new();
        let mut valeurs: Vec<String> = Vec::new();
        if q.applications_seules {
            filtres.push(
                "a.kind IN ('desktop-application','console-application','web-application','desktop','')"
                    .to_string(),
            );
        }
        if let Some(c) = &q.categorie {
            valeurs.push(format!("%|{c}|%"));
            filtres.push(format!("a.categories LIKE ?{}", valeurs.len() + 1));
        }
        if let Some(b) = q.backend {
            valeurs.push(format!("%|{}|%", b.as_str()));
            filtres.push(format!("a.backends LIKE ?{}", valeurs.len() + 1));
        }
        if q.licence_connue {
            filtres.push("a.licence_connue = 1".into());
        }
        let ou = if filtres.is_empty() {
            String::new()
        } else {
            format!(" AND {}", filtres.join(" AND "))
        };
        let expr = expression_fts(&q.texte);
        let fts = self.plein_texte();
        let (sql, premier) = match (&expr, fts) {
            (None, _) => (
                format!(
                    "SELECT a.metadata FROM apps a WHERE ?1 = ?1{ou} ORDER BY a.name COLLATE NOCASE LIMIT {}",
                    q.limite
                ),
                String::new(),
            ),
            (Some(e), true) => (
                format!(
                    "SELECT a.metadata FROM apps_fts f JOIN apps a ON a.id = f.app_id
                     WHERE apps_fts MATCH ?1{ou} ORDER BY {} LIMIT {}",
                    match q.tri {
                        Tri::Pertinence =>
                            "bm25(apps_fts, 0.0, 10.0, 4.0, 2.0), a.name COLLATE NOCASE",
                        Tri::Nom => "a.name COLLATE NOCASE",
                    },
                    q.limite
                ),
                e.clone(),
            ),
            (Some(_), false) => {
                let mut conds = Vec::new();
                for m in mots_requete(&q.texte) {
                    valeurs.push(format!("%{m}%"));
                    conds.push(format!("s.texte LIKE ?{}", valeurs.len() + 1));
                }
                (
                    format!(
                        "SELECT a.metadata FROM apps_search s JOIN apps a ON a.id = s.app_id
                         WHERE ?1 = ?1 AND {}{ou} ORDER BY a.name COLLATE NOCASE LIMIT {}",
                        conds.join(" AND "),
                        q.limite
                    ),
                    String::new(),
                )
            }
        };
        let mut st = self.connexion().prepare_cached(&sql)?;
        let mut tous: Vec<&dyn rusqlite::ToSql> = vec![&premier];
        for v in &valeurs {
            tous.push(v);
        }
        let v = st
            .query_map(tous.as_slice(), |r| r.get::<_, String>(0))?
            .filter_map(|j| j.ok())
            .filter_map(|j| serde_json::from_str(&j).ok())
            .collect();
        Ok(v)
    }
}

/// Texte indexé en plus du nom et du résumé.
fn mots(a: &AppCatalogue) -> String {
    let mut v: Vec<&str> = Vec::new();
    v.extend(a.identite.appstream_ids.iter().map(String::as_str));
    v.extend(a.identite.aliases.iter().map(String::as_str));
    for (p, _) in &a.identite.variants {
        v.push(&p.native_id);
        v.push(&p.source_id);
        v.push(p.backend.as_str());
    }
    v.extend(a.metadata.categories.iter().map(String::as_str));
    v.extend(a.mots_cles.iter().map(String::as_str));
    if let Some(d) = &a.developpeur {
        v.push(d);
    }
    v.join(" ")
}

/// Mots d'une recherche (lettres et chiffres), en minuscules.
fn mots_requete(texte: &str) -> Vec<String> {
    texte
        .split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .take(16)
        .map(str::to_lowercase)
        .collect()
}

/// Expression FTS5 : chaque mot entre guillemets, en préfixe, tous requis.
/// Aucun opérateur de l'utilisateur ne passe.
pub fn expression_fts(texte: &str) -> Option<String> {
    let m = mots_requete(texte);
    (!m.is_empty()).then(|| {
        m.iter()
            .map(|w| format!("\"{w}\"*"))
            .collect::<Vec<_>>()
            .join(" AND ")
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tri {
    #[default]
    Pertinence,
    Nom,
}

/// Recherche dans le catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requete {
    pub texte: String,
    pub categorie: Option<String>,
    pub backend: Option<BackendId>,
    pub licence_connue: bool,
    /// Mode Applications : greffons, polices, pilotes écartés.
    pub applications_seules: bool,
    pub tri: Tri,
    pub limite: usize,
}

impl Default for Requete {
    fn default() -> Self {
        Self {
            texte: String::new(),
            categorie: None,
            backend: None,
            licence_connue: false,
            applications_seules: true,
            tri: Tri::Pertinence,
            limite: 500,
        }
    }
}

/// Rassemble les entrées de la machine et refait l'index s'il le faut.
pub fn indexer(
    catalogue: &Catalogue,
    registre: &Registre,
    racines: &Racines,
) -> Result<RapportIndex, ErreurStockage> {
    let debut = Instant::now();
    let actifs: Vec<BackendId> = registre.tous().map(|b| b.id()).collect();
    let origines = collections(racines, &actifs);
    let metainfos: Vec<PathBuf> = racines
        .metainfo
        .iter()
        .flat_map(|d| fichiers(d, &[".metainfo.xml", ".appdata.xml"]))
        .collect();
    let bureaux: Vec<PathBuf> = racines
        .applications
        .iter()
        .flat_map(|d| fichiers(d, &[".desktop"]))
        .collect();
    // Paquets connus (provenance) : candidats et installés.
    let mut connus = HashSet::new();
    for b in registre.tous() {
        if let Ok(v) = b.search(&SearchQuery::texte("")) {
            connus.extend(v.into_iter().map(|c| c.package.cle()));
        }
        if let Ok(v) = b.installed() {
            connus.extend(v.into_iter().map(|i| i.package.cle()));
        }
    }
    let liens = catalogue.liens()?;
    let tous: Vec<PathBuf> = origines
        .iter()
        .map(|o| o.fichier.clone())
        .chain(metainfos.iter().cloned())
        .chain(bureaux.iter().cloned())
        .collect();
    let sig = signature(&tous, &connus, &liens);
    if catalogue.signature_index().as_deref() == Some(sig.as_str()) {
        return Ok(RapportIndex {
            refait: false,
            applications: catalogue.etat()?.applications as usize,
            collections: catalogue
                .collections()?
                .into_iter()
                .map(|c| {
                    (
                        PathBuf::from(c.fichier),
                        c.erreur.map_or(Ok(c.composants as usize), Err),
                    )
                })
                .collect(),
            millisecondes: debut.elapsed().as_millis() as u64,
        });
    }
    let lim = Limites::default();
    let langue = crate::langue::code();
    let mut e = Entrees {
        connus,
        liens,
        ..Default::default()
    };
    let mut lues = Vec::new();
    for o in origines {
        match appstream::lire_fichier(&o.fichier, &lim, langue, o.icones.as_deref()) {
            Ok(c) => {
                lues.push((o.clone(), Ok(c.composants.len())));
                e.collections.push((o, c));
            }
            Err(err) => lues.push((o, Err(err.to_string()))),
        }
    }
    for f in &metainfos {
        if let Ok(c) = appstream::lire_fichier(f, &lim, langue, None) {
            e.metainfos
                .extend(c.composants.into_iter().map(|c| (f.clone(), c)));
        }
    }
    for f in &bureaux {
        let id = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let texte = std::fs::metadata(f)
            .ok()
            .filter(|m| m.len() < 1 << 20)
            .and_then(|_| std::fs::read_to_string(f).ok());
        if let Some(b) = texte.and_then(|t| appstream::lire_desktop(id, &t, langue)) {
            e.bureaux.push((f.clone(), b));
        }
    }
    let a_rattacher: Vec<PathBuf> = metainfos.iter().chain(bureaux.iter()).cloned().collect();
    for b in registre.tous() {
        if let Ok(v) = b.proprietaires(&a_rattacher) {
            e.proprietaires.extend(v);
        }
    }
    let apps = construire(&e);
    catalogue.ecrire_index(&apps, &lues, &sig)?;
    Ok(RapportIndex {
        refait: true,
        applications: apps.len(),
        collections: lues.into_iter().map(|(o, r)| (o.fichier, r)).collect(),
        millisecondes: debut.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modele::Capture;

    fn pac(depot: &str, nom: &str) -> PackageRef {
        crate::pacman::PacmanBackend::reference(depot, nom)
    }

    fn comp(id: &str, nom: &str) -> Composant {
        Composant {
            id: id.into(),
            kind: "desktop-application".into(),
            nom: nom.into(),
            resume: format!("{nom} résumé"),
            ..Default::default()
        }
    }

    fn origine(src: &str) -> OrigineCollection {
        OrigineCollection {
            fichier: format!("/x/{src}.xml.gz").into(),
            backend: BackendId::Pacman,
            source_id: src.into(),
            scope: Scope::System,
            icones: None,
        }
    }

    fn entrees() -> Entrees {
        let mut vlc = comp("org.videolan.vlc", "VLC");
        vlc.pkgname = Some("vlc".into());
        vlc.lanceurs = vec!["vlc.desktop".into()];
        vlc.categories = vec!["AudioVideo".into()];
        vlc.icones = vec![IconeAs::Stock("vlc".into())];
        let mut notes_a = comp("org.a.Notes", "Notes");
        notes_a.pkgname = Some("notes-a".into());
        let mut notes_b = comp("org.b.Notes", "Notes");
        notes_b.pkgname = Some("notes-b".into());
        let mut fantome = comp("org.x.Fantome", "Fantôme");
        fantome.pkgname = Some("absent".into());
        let mut ancien = comp("org.gimp.GIMP", "GIMP");
        ancien.pkgname = Some("gimp".into());
        ancien.fournit = vec!["gimp.desktop".into()];
        let mut vieux = comp("gimp.desktop", "GIMP (ancien)");
        vieux.pkgname = Some("gimp".into());
        let mut addon = comp("org.videolan.vlc.plugin", "Greffon");
        addon.kind = "addon".into();
        addon.pkgname = Some("vlc-plugin".into());
        let col = Collection {
            origin: "archlinux-arch-extra".into(),
            composants: vec![vlc, notes_a, notes_b, fantome, ancien, vieux, addon],
        };
        let connus: HashSet<String> = [
            "vlc",
            "notes-a",
            "notes-b",
            "gimp",
            "vlc-plugin",
            "htop",
            "kitty",
        ]
        .iter()
        .map(|n| pac("extra", n).cle())
        .collect();
        let mut meta = comp("org.videolan.vlc", "VLC (installé)");
        meta.description = Some("Lecteur.".into());
        meta.captures = vec![Capture {
            url: "https://img/vlc.png".into(),
            legende: None,
        }];
        let bureau = |id: &str, nom: &str, cachee: bool| EntreeBureau {
            id: id.into(),
            nom: nom.into(),
            resume: String::new(),
            icone: Some("x".into()),
            categories: vec!["System".into()],
            mots_cles: vec![],
            cachee,
        };
        let mut proprietaires = HashMap::new();
        proprietaires.insert(PathBuf::from("/m/vlc.metainfo.xml"), pac("extra", "vlc"));
        proprietaires.insert(PathBuf::from("/a/vlc.desktop"), pac("extra", "vlc"));
        proprietaires.insert(PathBuf::from("/a/htop.desktop"), pac("extra", "htop"));
        proprietaires.insert(PathBuf::from("/a/cache.desktop"), pac("extra", "kitty"));
        Entrees {
            collections: vec![(origine("extra"), col)],
            metainfos: vec![("/m/vlc.metainfo.xml".into(), meta)],
            bureaux: vec![
                (
                    "/a/vlc.desktop".into(),
                    bureau("vlc.desktop", "VLC media player", false),
                ),
                (
                    "/a/htop.desktop".into(),
                    bureau("htop.desktop", "Htop", false),
                ),
                (
                    "/a/cache.desktop".into(),
                    bureau("cache.desktop", "Caché", true),
                ),
                (
                    "/a/orphelin.desktop".into(),
                    bureau("orphelin.desktop", "Sans paquet", false),
                ),
            ],
            proprietaires,
            connus,
            liens: vec![],
        }
    }

    fn trouver<'a>(apps: &'a [AppCatalogue], id: &str) -> &'a AppCatalogue {
        apps.iter()
            .find(|a| a.identite.id == id)
            .unwrap_or_else(|| {
                panic!(
                    "{id} absent : {:?}",
                    apps.iter().map(|a| &a.identite.id).collect::<Vec<_>>()
                )
            })
    }

    #[test]
    fn identite_et_rapprochements() {
        let apps = construire(&entrees());
        let ids: Vec<&str> = apps.iter().map(|a| a.identite.id.as_str()).collect();
        // VLC : collection + metainfo installé + Desktop Entry : une fiche.
        let vlc = trouver(&apps, "org.videolan.vlc");
        assert_eq!(
            vlc.metadata.name, "VLC (installé)",
            "le metainfo installé est préféré"
        );
        assert_eq!(vlc.metadata.description.as_deref(), Some("Lecteur."));
        assert_eq!(
            vlc.metadata.categories,
            ["AudioVideo"],
            "complété par la collection"
        );
        assert_eq!(vlc.metadata.icon.as_deref(), Some("vlc"));
        assert_eq!(
            vlc.identite.variants.len(),
            1,
            "un seul paquet, dédoublonné"
        );
        assert!(matches!(
            vlc.identite.variants[0].1,
            LienProvenance::AppStream { .. }
        ));
        assert_eq!(vlc.lanceurs, ["vlc.desktop"]);
        // Même nom, identifiants différents : deux fiches.
        assert!(ids.contains(&"org.a.Notes") && ids.contains(&"org.b.Notes"));
        // Paquet inconnu du back-end : provenance non confirmée, pas de fiche.
        assert!(!ids.contains(&"org.x.Fantome"));
        // Ancien identifiant déclaré (`provides`) : fusionné.
        let gimp = trouver(&apps, "gimp.desktop");
        assert!(
            gimp.identite
                .appstream_ids
                .contains(&"org.gimp.GIMP".to_string())
        );
        assert!(!ids.contains(&"org.gimp.GIMP"));
        // Desktop Entry seule, avec paquet : fiche à part ; cachée ou sans
        // paquet : rien.
        let htop = trouver(&apps, "desktop:htop.desktop");
        assert!(matches!(
            htop.identite.variants[0].1,
            LienProvenance::DesktopId { .. }
        ));
        assert!(
            !ids.iter()
                .any(|i| i.contains("cache") || i.contains("orphelin"))
        );
        // Le greffon reste au catalogue, hors du mode Applications.
        assert!(!trouver(&apps, "org.videolan.vlc.plugin").est_application());
    }

    #[test]
    fn liens_manuels_reversibles() {
        let mut e = entrees();
        e.liens = vec![LienManuel {
            id: 1,
            action: "lier".into(),
            app_a: "org.a.Notes".into(),
            app_b: "org.b.Notes".into(),
            cree_le: 0,
            annule_le: None,
        }];
        let apps = construire(&e);
        let n = trouver(&apps, "org.a.Notes");
        assert_eq!(n.identite.variants.len(), 2, "lié à la main");
        assert!(!apps.iter().any(|a| a.identite.id == "org.b.Notes"));
        // Séparer défait le rapprochement déclaré (`provides`).
        e.liens = vec![LienManuel {
            id: 2,
            action: "separer".into(),
            app_a: "org.gimp.GIMP".into(),
            app_b: "gimp.desktop".into(),
            cree_le: 0,
            annule_le: None,
        }];
        let apps = construire(&e);
        trouver(&apps, "org.gimp.GIMP");
        trouver(&apps, "gimp.desktop");
    }

    fn catalogue_avec(apps: &[AppCatalogue]) -> (tempfile::TempDir, Catalogue) {
        let d = tempfile::tempdir().unwrap();
        let c = Catalogue::ouvrir(&d.path().join("c.sqlite")).unwrap();
        c.ecrire_index(apps, &[], "sig").unwrap();
        (d, c)
    }

    #[test]
    fn recherche_locale_et_filtres() {
        let apps = construire(&entrees());
        let (_d, c) = catalogue_avec(&apps);
        let r = |t: &str| {
            c.chercher(&Requete {
                texte: t.into(),
                ..Default::default()
            })
            .unwrap()
            .into_iter()
            .map(|a| a.identite.id)
            .collect::<Vec<_>>()
        };
        assert_eq!(
            r("vlc"),
            ["org.videolan.vlc"],
            "par nom ; le greffon est hors mode Applications"
        );
        assert_eq!(r("videolan"), ["org.videolan.vlc"], "par identifiant");
        assert_eq!(r("AudioVideo"), ["org.videolan.vlc"], "par catégorie");
        assert_eq!(r("notes-b"), ["org.b.Notes"], "par nom de paquet");
        assert_eq!(r("gimp"), ["gimp.desktop"]);
        assert_eq!(r("NOTES").len(), 2, "sans casse");
        assert!(r("résumé").len() >= 3, "résumé, accents");
        assert_eq!(r("resume").len(), r("résumé").len(), "sans accents");
        assert!(r("\"* OR NEAR(").is_empty(), "aucun opérateur ne passe");
        assert_eq!(
            r("").len(),
            apps.iter().filter(|a| a.est_application()).count()
        );
        let cat = c
            .chercher(&Requete {
                categorie: Some("AudioVideo".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(cat.len(), 1);
        let tout = c
            .chercher(&Requete {
                texte: "vlc".into(),
                applications_seules: false,
                tri: Tri::Nom,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(tout.len(), 2, "avec le greffon");
        assert_eq!(tout[0].metadata.name, "Greffon", "tri par nom");
        let lu = c.applications().unwrap();
        assert_eq!(lu.len(), apps.len());
        assert_eq!(
            *trouver(&lu, "org.videolan.vlc"),
            *trouver(&apps, "org.videolan.vlc"),
            "aller-retour JSON"
        );
    }

    #[test]
    fn liens_gardes_et_annulables() {
        let d = tempfile::tempdir().unwrap();
        let c = Catalogue::ouvrir(&d.path().join("c.sqlite")).unwrap();
        let id = c.lier("org.a.Notes", "org.b.Notes").unwrap();
        c.separer("x", "y").unwrap();
        assert_eq!(c.liens().unwrap().len(), 2);
        assert!(c.annuler_lien(id).unwrap());
        assert!(!c.annuler_lien(id).unwrap(), "déjà annulé");
        let l = c.liens().unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].action, "separer");
        // Trace conservée.
        let n: i64 = c
            .connexion()
            .query_row("SELECT count(*) FROM liens_manuels", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn expressions_sures() {
        assert_eq!(
            expression_fts("Lecteur  vidéo").as_deref(),
            Some("\"lecteur\"* AND \"vidéo\"*")
        );
        assert_eq!(
            expression_fts("\"a\" OR b*").as_deref(),
            Some("\"a\"* AND \"or\"* AND \"b\"*")
        );
        assert!(expression_fts(" ;; ").is_none());
    }

    #[test]
    fn decouverte_sur_racines_isolees() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("sw/xml")).unwrap();
        std::fs::write(r.join("sw/xml/extra.xml.gz"), b"").unwrap();
        let fp = r.join("fp/appstream/flathub/x86_64/active");
        std::fs::create_dir_all(&fp).unwrap();
        std::fs::write(fp.join("appstream.xml.gz"), b"").unwrap();
        let racines = Racines {
            collections: vec![r.join("sw/xml")],
            icones: vec![],
            flatpak: vec![(r.join("fp"), Scope::User)],
            metainfo: vec![],
            applications: vec![],
        };
        let pac = collections(&racines, &[BackendId::Pacman]);
        assert_eq!(pac.len(), 1);
        assert_eq!(pac[0].source_id, "extra");
        assert!(
            collections(&racines, &[]).is_empty(),
            "back-end inactif : rien"
        );
        let fl = collections(&racines, &[BackendId::Flatpak]);
        assert_eq!(fl[0].source_id, "flathub");
        assert_eq!(fl[0].scope, Scope::User);
    }
}
