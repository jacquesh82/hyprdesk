//! Stockage local (spécification §10.2) : deux bases SQLite séparées.
//!
//! - **Catalogue** (`$XDG_CACHE_HOME/hyprstore/catalogue.sqlite`) : sources,
//!   applications, alias, variantes, instantanés de l'inventaire et des
//!   mises à jour, cache de métadonnées, index plein texte. Reconstructible :
//!   le purger ne perd rien.
//! - **Historique** (`$XDG_STATE_HOME/hyprstore/historique.sqlite`) :
//!   opérations et leurs événements. Jamais purgé avec le cache.
//!
//! SQLite n'est jamais la source de vérité de ce qui est installé : les
//! instantanés datés servent à l'affichage hors ligne, le back-end tranche.
//! Une base illisible est mise de côté (`…corrompue-<horodatage>`), puis
//! refaite ; rien n'est demandé au système pour réparer un cache.
//! Migrations versionnées par `PRAGMA user_version`, une transaction chacune.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::erreur::BackendError;
use crate::operation::{Evenement, Operation, OperationState};

type Migration = fn(&Transaction) -> rusqlite::Result<()>;

/// Erreur de stockage (jamais une erreur métier de back-end).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErreurStockage(pub String);

impl std::fmt::Display for ErreurStockage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ErreurStockage {}

impl From<rusqlite::Error> for ErreurStockage {
    fn from(e: rusqlite::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<std::io::Error> for ErreurStockage {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

/// Ce qui s'est passé à l'ouverture (diagnostics).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ouverture {
    /// Base illisible mise de côté à ce chemin, puis refaite.
    pub mise_de_cote: Option<PathBuf>,
    /// Version du schéma avant les migrations (0 : base neuve).
    pub version_avant: u32,
}

/// Ouvre une base, l'isole et la refait si elle est illisible, puis applique
/// les migrations manquantes.
fn ouvrir(
    chemin: &Path,
    migrations: &[Migration],
) -> Result<(Connection, Ouverture), ErreurStockage> {
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut ouverture = Ouverture::default();
    let conn = match connexion_saine(chemin, migrations.len()) {
        Ok(c) => c,
        Err(_) if chemin.exists() => {
            ouverture.mise_de_cote = Some(mettre_de_cote(chemin)?);
            connexion_saine(chemin, migrations.len())?
        }
        Err(e) => return Err(e),
    };
    let mut conn = conn;
    let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ouverture.version_avant = version;
    for (i, m) in migrations.iter().enumerate().skip(version as usize) {
        let tx = conn.transaction()?;
        m(&tx)?;
        tx.pragma_update(None, "user_version", (i + 1) as u32)?;
        tx.commit()?;
    }
    Ok((conn, ouverture))
}

/// Connexion à une base lisible et d'une version connue.
fn connexion_saine(chemin: &Path, derniere: usize) -> Result<Connection, ErreurStockage> {
    let conn = Connection::open(chemin)?;
    conn.busy_timeout(Duration::from_secs(2))?;
    let controle: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if controle != "ok" {
        return Err(ErreurStockage(format!("quick_check : {controle}")));
    }
    let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version as usize > derniere {
        // Écrite par une version plus récente de HyprStore : mise de côté
        // plutôt que lue de travers.
        return Err(ErreurStockage(format!("schéma {version} inconnu")));
    }
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(conn)
}

/// Renomme la base et ses journaux à côté ; rien n'est effacé.
fn mettre_de_cote(chemin: &Path) -> Result<PathBuf, ErreurStockage> {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(format!(".corrompue-{}", crate::maintenant()));
    let cible = PathBuf::from(nom);
    std::fs::rename(chemin, &cible)?;
    for suffixe in ["-wal", "-shm"] {
        let mut j = chemin.as_os_str().to_owned();
        j.push(suffixe);
        let _ = std::fs::remove_file(PathBuf::from(j));
    }
    Ok(cible)
}

// ---------------------------------------------------------------------------
// Catalogue

const CATALOGUE: &[Migration] = &[catalogue_v1, catalogue_v2, catalogue_v3];

fn catalogue_v1(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE sources (
            id TEXT PRIMARY KEY, backend TEXT NOT NULL, kind TEXT NOT NULL,
            name TEXT NOT NULL, uri TEXT, enabled INTEGER NOT NULL,
            trust TEXT NOT NULL, updated_at INTEGER NOT NULL
        );
        CREATE TABLE apps (
            id TEXT PRIMARY KEY, name TEXT NOT NULL, summary TEXT NOT NULL,
            metadata TEXT NOT NULL, updated_at INTEGER NOT NULL
        );
        CREATE TABLE app_aliases (
            alias TEXT NOT NULL,
            app_id TEXT NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
            provenance TEXT NOT NULL,
            PRIMARY KEY (alias, app_id)
        ) WITHOUT ROWID;
        CREATE TABLE variants (
            app_id TEXT NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
            package_key TEXT NOT NULL, package TEXT NOT NULL, version TEXT,
            provenance TEXT NOT NULL,
            PRIMARY KEY (app_id, package_key)
        ) WITHOUT ROWID;
        CREATE TABLE installed_snapshots (
            taken_at INTEGER NOT NULL, backend TEXT NOT NULL,
            package_key TEXT NOT NULL, instance TEXT NOT NULL,
            PRIMARY KEY (taken_at, backend, package_key)
        ) WITHOUT ROWID;
        CREATE TABLE update_snapshots (
            taken_at INTEGER NOT NULL, backend TEXT NOT NULL,
            package_key TEXT NOT NULL, candidate TEXT NOT NULL,
            PRIMARY KEY (taken_at, backend, package_key)
        ) WITHOUT ROWID;
        CREATE TABLE metadata_cache (
            key TEXT PRIMARY KEY, value BLOB NOT NULL,
            fetched_at INTEGER NOT NULL, expires_at INTEGER
        ) WITHOUT ROWID;",
    )
}

/// Index utiles et recherche plein texte. FTS5 est compilé dans le SQLite
/// embarqué ; s'il manquait, une table simple sert la recherche par `LIKE`.
fn catalogue_v2(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        // Retrouver l'application d'un paquet (inventaire → fiche).
        "CREATE INDEX variants_package ON variants(package_key);
         CREATE INDEX app_aliases_app ON app_aliases(app_id);
         -- Dernier instantané d'un back-end.
         CREATE INDEX installed_backend ON installed_snapshots(backend, taken_at);
         CREATE INDEX updates_backend ON update_snapshots(backend, taken_at);",
    )?;
    let fts = tx.execute_batch(
        "CREATE VIRTUAL TABLE apps_fts USING fts5(
            app_id UNINDEXED, name, summary, keywords,
            tokenize = 'unicode61 remove_diacritics 2'
        );",
    );
    if fts.is_err() {
        tx.execute_batch(
            "CREATE TABLE apps_search (
                app_id TEXT PRIMARY KEY, texte TEXT NOT NULL
            ) WITHOUT ROWID;",
        )?;
    }
    Ok(())
}

/// Catalogue AppStream (STORE.4) : colonnes de filtre des applications,
/// collections indexées, rapprochements manuels (traçables, réversibles).
fn catalogue_v3(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "ALTER TABLE apps ADD COLUMN kind TEXT NOT NULL DEFAULT '';
         ALTER TABLE apps ADD COLUMN categories TEXT NOT NULL DEFAULT '';
         ALTER TABLE apps ADD COLUMN licence_connue INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE apps ADD COLUMN backends TEXT NOT NULL DEFAULT '';
         CREATE INDEX apps_name ON apps(name COLLATE NOCASE);
         CREATE TABLE collections (
             fichier TEXT PRIMARY KEY, backend TEXT NOT NULL, source_id TEXT NOT NULL,
             composants INTEGER NOT NULL, erreur TEXT, indexe_le INTEGER NOT NULL
         ) WITHOUT ROWID;
         CREATE TABLE liens_manuels (
             id INTEGER PRIMARY KEY, action TEXT NOT NULL CHECK (action IN ('lier', 'separer')),
             app_a TEXT NOT NULL, app_b TEXT NOT NULL,
             cree_le INTEGER NOT NULL, annule_le INTEGER
         );",
    )
}

/// État du cache, pour les diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EtatCatalogue {
    pub chemin: PathBuf,
    pub octets: u64,
    pub applications: u64,
    pub sources: u64,
    pub plein_texte: bool,
    /// Dernière écriture d'une application (secondes Unix).
    pub mis_a_jour: Option<u64>,
}

pub struct Catalogue {
    conn: Connection,
    chemin: PathBuf,
    pub ouverture: Ouverture,
}

impl Catalogue {
    pub fn ouvrir(chemin: &Path) -> Result<Self, ErreurStockage> {
        let (conn, ouverture) = ouvrir(chemin, CATALOGUE)?;
        Ok(Self {
            conn,
            chemin: chemin.to_path_buf(),
            ouverture,
        })
    }

    pub fn connexion(&self) -> &Connection {
        &self.conn
    }

    /// Recherche plein texte (FTS5) disponible.
    pub fn plein_texte(&self) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE name = 'apps_fts'",
                [],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// Valeur du cache de métadonnées, si elle n'a pas expiré.
    pub fn cache_lire(
        &self,
        cle: &str,
        maintenant: u64,
    ) -> Result<Option<Vec<u8>>, ErreurStockage> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM metadata_cache
                 WHERE key = ?1 AND (expires_at IS NULL OR expires_at > ?2)",
                params![cle, maintenant as i64],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn cache_ecrire(
        &self,
        cle: &str,
        valeur: &[u8],
        maintenant: u64,
        duree: Option<u64>,
    ) -> Result<(), ErreurStockage> {
        self.conn.execute(
            "INSERT INTO metadata_cache (key, value, fetched_at, expires_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value = ?2, fetched_at = ?3, expires_at = ?4",
            params![
                cle,
                valeur,
                maintenant as i64,
                duree.map(|d| (maintenant + d) as i64)
            ],
        )?;
        Ok(())
    }

    pub fn etat(&self) -> Result<EtatCatalogue, ErreurStockage> {
        let compte = |table: &str| -> Result<u64, ErreurStockage> {
            Ok(self
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                    r.get::<_, i64>(0)
                })? as u64)
        };
        let octets = ["", "-wal"]
            .iter()
            .filter_map(|s| {
                let mut p = self.chemin.as_os_str().to_owned();
                p.push(s);
                std::fs::metadata(PathBuf::from(p)).ok()
            })
            .map(|m| m.len())
            .sum();
        Ok(EtatCatalogue {
            chemin: self.chemin.clone(),
            octets,
            applications: compte("apps")?,
            sources: compte("sources")?,
            plein_texte: self.plein_texte(),
            mis_a_jour: self
                .conn
                .query_row("SELECT max(updated_at) FROM apps", [], |r| {
                    r.get::<_, Option<i64>>(0)
                })?
                .map(|v| v as u64),
        })
    }

    /// Purge le cache : la base est supprimée puis refaite, vide.
    /// L'historique, dans une autre base, n'est pas touché.
    pub fn purger(self) -> Result<Self, ErreurStockage> {
        let chemin = self.chemin.clone();
        drop(self.conn);
        for s in ["", "-wal", "-shm"] {
            let mut p = chemin.as_os_str().to_owned();
            p.push(s);
            match std::fs::remove_file(PathBuf::from(p)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Self::ouvrir(&chemin)
    }
}

// ---------------------------------------------------------------------------
// Historique

const HISTORIQUE: &[Migration] = &[historique_v1];

fn historique_v1(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE operations (
            id TEXT PRIMARY KEY, correlation TEXT NOT NULL, parent TEXT,
            backend TEXT NOT NULL, action TEXT NOT NULL, state TEXT NOT NULL,
            request TEXT NOT NULL, plan TEXT, error TEXT,
            created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
        );
        CREATE INDEX operations_updated ON operations(updated_at);
        CREATE INDEX operations_state ON operations(state);
        CREATE TABLE operation_events (
            operation_id TEXT NOT NULL REFERENCES operations(id) ON DELETE CASCADE,
            seq INTEGER NOT NULL, at INTEGER NOT NULL, event TEXT NOT NULL,
            PRIMARY KEY (operation_id, seq)
        ) WITHOUT ROWID;",
    )
}

/// Erreur passée, pour la page Diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErreurPassee {
    pub operation: String,
    pub at: u64,
    pub erreur: BackendError,
}

pub struct Historique {
    conn: Connection,
    pub ouverture: Ouverture,
}

fn json<T: serde::Serialize>(v: &T) -> Result<String, ErreurStockage> {
    serde_json::to_string(v).map_err(|e| ErreurStockage(e.to_string()))
}

impl Historique {
    pub fn ouvrir(chemin: &Path) -> Result<Self, ErreurStockage> {
        let (conn, ouverture) = ouvrir(chemin, HISTORIQUE)?;
        Ok(Self { conn, ouverture })
    }

    /// Enregistre l'opération (insertion ou mise à jour de son état). Le
    /// plan approuvé et l'erreur structurée sont gardés, jamais de secret :
    /// les entités n'en portent pas (URI expurgées).
    pub fn enregistrer(&self, op: &Operation) -> Result<(), ErreurStockage> {
        let cree = op.history.first().map_or_else(crate::maintenant, |p| p.at);
        let maj = op.history.last().map_or(cree, |p| p.at);
        self.conn.execute(
            "INSERT INTO operations
               (id, correlation, parent, backend, action, state, request, plan, error,
                created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               state = ?6, plan = ?8, error = ?9, updated_at = ?11",
            params![
                op.id,
                op.correlation,
                op.parent,
                op.request.backend.as_str(),
                op.request.action.as_str(),
                json(&op.state)?,
                json(&op.request)?,
                op.plan.as_ref().map(json).transpose()?,
                op.error.as_ref().map(json).transpose()?,
                cree as i64,
                maj as i64,
            ],
        )?;
        Ok(())
    }

    /// Ajoute un événement à la suite de ceux de l'opération.
    pub fn evenement(&self, operation: &str, e: &Evenement) -> Result<(), ErreurStockage> {
        self.conn.execute(
            "INSERT INTO operation_events (operation_id, seq, at, event)
             VALUES (?1,
                     (SELECT coalesce(max(seq), 0) + 1 FROM operation_events
                      WHERE operation_id = ?1),
                     ?2, ?3)",
            params![operation, e.at as i64, json(&e.event)?],
        )?;
        Ok(())
    }

    pub fn nombre_evenements(&self, operation: &str) -> Result<u64, ErreurStockage> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM operation_events WHERE operation_id = ?1",
            [operation],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    /// Opérations dont l'issue n'est pas connue (non terminales) : à
    /// réconcilier au lancement suivant.
    pub fn a_reconcilier(&self) -> Result<Vec<(String, OperationState)>, ErreurStockage> {
        let mut st = self
            .conn
            .prepare("SELECT id, state FROM operations ORDER BY created_at")?;
        let lignes = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for l in lignes {
            let (id, etat) = l?;
            if let Ok(e) = serde_json::from_str::<OperationState>(&etat)
                && !e.terminal()
            {
                out.push((id, e));
            }
        }
        Ok(out)
    }

    pub fn nombre_operations(&self) -> Result<u64, ErreurStockage> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM operations", [], |r| {
                r.get::<_, i64>(0)
            })? as u64)
    }

    /// Dernières erreurs, de la plus récente à la plus ancienne.
    pub fn erreurs_recentes(&self, n: usize) -> Result<Vec<ErreurPassee>, ErreurStockage> {
        let mut st = self.conn.prepare(
            "SELECT id, updated_at, error FROM operations
             WHERE error IS NOT NULL ORDER BY updated_at DESC, rowid DESC LIMIT ?1",
        )?;
        let lignes = st.query_map([n as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for l in lignes {
            let (operation, at, e) = l?;
            // Une erreur d'un format inconnu reste visible, telle quelle.
            let erreur = serde_json::from_str(&e).unwrap_or_else(|_| BackendError::autre(e));
            out.push(ErreurPassee {
                operation,
                at: at as u64,
                erreur,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modele::{BackendId, Scope};
    use crate::operation::{Action, OperationEvent, OperationRequest};

    fn requete() -> OperationRequest {
        OperationRequest {
            backend: BackendId::Fixture,
            action: Action::Install,
            cibles: vec![],
            scope: Scope::System,
        }
    }

    #[test]
    fn base_neuve_au_dernier_schema() {
        let d = tempfile::tempdir().unwrap();
        let c = Catalogue::ouvrir(&d.path().join("x/catalogue.sqlite")).unwrap();
        assert_eq!(c.ouverture.version_avant, 0);
        let v: u32 = c
            .connexion()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v as usize, CATALOGUE.len());
        assert!(c.plein_texte(), "FTS5 compilé dans le SQLite embarqué");
        for t in [
            "sources",
            "apps",
            "app_aliases",
            "variants",
            "installed_snapshots",
            "update_snapshots",
            "metadata_cache",
        ] {
            c.connexion()
                .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap();
        }
        let h = Historique::ouvrir(&d.path().join("h.sqlite")).unwrap();
        assert_eq!(h.nombre_operations().unwrap(), 0);
    }

    #[test]
    fn migration_depuis_le_schema_precedent() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("catalogue.sqlite");
        {
            // Base écrite par la version 1 du schéma, avec une application.
            let mut conn = Connection::open(&f).unwrap();
            let tx = conn.transaction().unwrap();
            catalogue_v1(&tx).unwrap();
            tx.pragma_update(None, "user_version", 1).unwrap();
            tx.execute(
                "INSERT INTO apps VALUES ('org.example.A', 'A', 'a', '{}', 5)",
                [],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        let c = Catalogue::ouvrir(&f).unwrap();
        assert_eq!(c.ouverture.version_avant, 1);
        assert_eq!(c.ouverture.mise_de_cote, None);
        assert!(c.plein_texte());
        let e = c.etat().unwrap();
        assert_eq!(e.applications, 1, "données gardées");
        assert_eq!(e.mis_a_jour, Some(5));
        // Seconde ouverture : rien à migrer.
        drop(c);
        assert_eq!(
            Catalogue::ouvrir(&f).unwrap().ouverture.version_avant as usize,
            CATALOGUE.len()
        );
    }

    #[test]
    fn base_tronquee_isolee_et_refaite() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("catalogue.sqlite");
        {
            let c = Catalogue::ouvrir(&f).unwrap();
            c.cache_ecrire("k", &[7; 50_000], 1, None).unwrap();
            c.connexion()
                .pragma_update(None, "wal_checkpoint", "TRUNCATE")
                .unwrap();
        }
        let octets = std::fs::read(&f).unwrap();
        std::fs::write(&f, &octets[..octets.len() / 3]).unwrap();
        let c = Catalogue::ouvrir(&f).unwrap();
        let cote = c.ouverture.mise_de_cote.clone().expect("mise de côté");
        assert!(cote.exists());
        assert!(
            cote.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("catalogue.sqlite.corrompue-")
        );
        assert_eq!(c.cache_lire("k", 2).unwrap(), None, "base refaite, vide");
        c.cache_ecrire("k", b"v", 2, None).unwrap();
    }

    #[test]
    fn fichier_qui_n_est_pas_une_base() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("historique.sqlite");
        std::fs::write(&f, b"ceci n'est pas une base SQLite, loin de la").unwrap();
        let h = Historique::ouvrir(&f).unwrap();
        assert!(h.ouverture.mise_de_cote.is_some());
        assert_eq!(h.nombre_operations().unwrap(), 0);
    }

    #[test]
    fn schema_plus_recent_mis_de_cote() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("catalogue.sqlite");
        Connection::open(&f)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        let c = Catalogue::ouvrir(&f).unwrap();
        assert!(c.ouverture.mise_de_cote.is_some());
    }

    #[test]
    fn cache_avec_expiration() {
        let d = tempfile::tempdir().unwrap();
        let c = Catalogue::ouvrir(&d.path().join("c.sqlite")).unwrap();
        c.cache_ecrire("k", b"v", 100, Some(10)).unwrap();
        assert_eq!(c.cache_lire("k", 109).unwrap().as_deref(), Some(&b"v"[..]));
        assert_eq!(c.cache_lire("k", 110).unwrap(), None);
    }

    #[test]
    fn purger_le_cache_garde_l_historique() {
        let d = tempfile::tempdir().unwrap();
        let ch = crate::chemins::Chemins::sous(d.path());
        let c = Catalogue::ouvrir(&ch.base_catalogue()).unwrap();
        c.cache_ecrire("k", b"v", 1, None).unwrap();
        let h = Historique::ouvrir(&ch.base_historique()).unwrap();
        h.enregistrer(&Operation::nouvelle(requete())).unwrap();
        let c = c.purger().unwrap();
        assert_eq!(c.cache_lire("k", 2).unwrap(), None);
        assert_eq!(h.nombre_operations().unwrap(), 1);
    }

    #[test]
    fn historique_operations_evenements_et_erreurs() {
        let d = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(&d.path().join("h.sqlite")).unwrap();
        let mut op = Operation::nouvelle(requete());
        h.enregistrer(&op).unwrap();
        op.transition(OperationState::Planning).unwrap();
        h.enregistrer(&op).unwrap();
        assert_eq!(h.nombre_operations().unwrap(), 1);
        assert_eq!(
            h.a_reconcilier().unwrap(),
            vec![(op.id.clone(), OperationState::Planning)]
        );
        for _ in 0..3 {
            h.evenement(
                &op.id,
                &Evenement {
                    correlation: op.correlation.clone(),
                    at: 1,
                    event: OperationEvent::Progress { fraction: None },
                },
            )
            .unwrap();
        }
        assert_eq!(h.nombre_evenements(&op.id).unwrap(), 3);
        op.echouer(BackendError::DependencyConflict {
            details: "a ↔ b".into(),
        })
        .unwrap();
        h.enregistrer(&op).unwrap();
        assert!(h.a_reconcilier().unwrap().is_empty());
        let e = h.erreurs_recentes(5).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(
            e[0].erreur,
            BackendError::DependencyConflict {
                details: "a ↔ b".into()
            }
        );
    }

    #[test]
    fn n_ecrit_que_dans_les_dossiers_de_hyprstore() {
        let d = tempfile::tempdir().unwrap();
        let ch = crate::chemins::Chemins::sous(d.path());
        Catalogue::ouvrir(&ch.base_catalogue()).unwrap();
        Historique::ouvrir(&ch.base_historique()).unwrap();
        crate::config::Config::lire(&ch.fichier_config());
        fn fichiers(p: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(p).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    fichiers(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
        let mut tous = Vec::new();
        fichiers(d.path(), &mut tous);
        assert!(!tous.is_empty());
        for f in tous {
            assert!(
                f.starts_with(&ch.cache) || f.starts_with(&ch.state),
                "écrit hors des dossiers : {}",
                f.display()
            );
        }
        assert!(!ch.config.exists(), "config.toml absent : rien d'écrit");
    }
}
