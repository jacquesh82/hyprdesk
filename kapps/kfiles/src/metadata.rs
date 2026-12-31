use crate::model::{decode_path, encode_path};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

const ATTRIBUTE: &str = "user.hyprfiles.tags";
const TAG_LIMIT: usize = 8192;
const COLORS: [&str; 7] = [
    "#bb6679", "#e38b5c", "#d9ad4b", "#65a87b", "#638ed2", "#996ad2", "#8490a1",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
}

impl Tag {
    pub fn new(name: String, index: usize) -> Self {
        Self {
            id: format!("{:032x}", rand::random::<u128>()),
            color: COLORS[index % COLORS.len()].into(),
            name,
        }
    }
}

pub struct Store {
    connection: Option<Connection>,
    /// Chemins qui ont leurs tags en base (repli sans attribut étendu) :
    /// les autres se lisent sans requête SQL, ce qui compte quand une
    /// recherche lit un million de fichiers (MLG-560).
    in_db: std::cell::RefCell<std::collections::HashSet<Vec<u8>>>,
}

impl Store {
    pub fn open(db: &Path, create: bool) -> Result<Self, String> {
        if !create && !db.exists() {
            return Ok(Self {
                connection: None,
                in_db: Default::default(),
            });
        }
        if create && let Some(parent) = db.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let connection = Connection::open(db).map_err(|e| e.to_string())?;
        connection
            .busy_timeout(Duration::from_millis(600))
            .map_err(|e| e.to_string())?;
        // `tagged` : registre de tous les fichiers étiquetés, qu'ils gardent
        // leurs tags en attribut étendu ou ici (MLG-560). `scanned` : les
        // racines déjà parcourues une fois, pour reprendre les tags posés
        // avant le registre. Tables ajoutées aussi aux bases existantes.
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS file_tags (
                    path BLOB PRIMARY KEY, device INTEGER NOT NULL,
                    inode INTEGER NOT NULL, tags TEXT NOT NULL
                ) WITHOUT ROWID;
                CREATE TABLE IF NOT EXISTS tagged (path BLOB PRIMARY KEY) WITHOUT ROWID;
                CREATE TABLE IF NOT EXISTS scanned (root BLOB PRIMARY KEY) WITHOUT ROWID;
                INSERT OR IGNORE INTO tagged(path) SELECT path FROM file_tags;",
            )
            .map_err(|error| error.to_string())?;
        let in_db = {
            let mut statement = connection
                .prepare("SELECT path FROM file_tags")
                .map_err(|e| e.to_string())?;
            statement
                .query_map([], |row| row.get::<_, Vec<u8>>(0))
                .map_err(|e| e.to_string())?
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            connection: Some(connection),
            in_db: std::cell::RefCell::new(in_db),
        })
    }

    pub fn get(&self, path: &Path) -> Result<Vec<String>, String> {
        let bytes = encode_path(path);
        if let Some(connection) = &self.connection
            && self.in_db.borrow().contains(&bytes)
        {
            let cached = connection
                .query_row(
                    "SELECT device,inode,tags FROM file_tags WHERE path = ?1",
                    [&bytes],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    },
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some((device, inode, tags)) = cached {
                let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
                if (metadata.dev() as i64, metadata.ino() as i64) == (device, inode) {
                    return parse(tags.as_bytes());
                }
            }
        }
        let mut data = [0; TAG_LIMIT];
        match rustix::fs::lgetxattr(path, ATTRIBUTE, &mut data) {
            Ok(size) => parse(&data[..size]),
            Err(
                rustix::io::Errno::NODATA
                | rustix::io::Errno::NOTSUP
                | rustix::io::Errno::PERM
                | rustix::io::Errno::ACCESS,
            ) => Ok(Vec::new()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn toggle(&self, paths: &[PathBuf], id: &str, set: bool) -> Result<(), String> {
        for path in paths {
            let mut tags = self.get(path)?;
            if set && !tags.iter().any(|tag| tag == id) {
                tags.push(id.into());
            } else if !set {
                tags.retain(|tag| tag != id);
            }
            self.set(path, &tags)
                .map_err(|error| format!("{} · {error}", path.display()))?;
        }
        Ok(())
    }

    fn set(&self, path: &Path, tags: &[String]) -> Result<(), String> {
        let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        let data = serde_json::to_string(tags).map_err(|e| e.to_string())?;
        if data.len() > TAG_LIMIT {
            return Err("Too many tags / Trop de tags".into());
        }
        let connection = self.connection.as_ref().ok_or("Tag store is closed")?;
        let path_bytes = encode_path(path);
        if tags.is_empty() {
            connection.execute("DELETE FROM tagged WHERE path = ?1", [&path_bytes])
        } else {
            connection.execute(
                "INSERT OR IGNORE INTO tagged(path) VALUES(?1)",
                [&path_bytes],
            )
        }
        .map_err(|e| e.to_string())?;
        if rustix::fs::lsetxattr(
            path,
            ATTRIBUTE,
            data.as_bytes(),
            rustix::fs::XattrFlags::empty(),
        )
        .is_ok()
        {
            connection
                .execute("DELETE FROM file_tags WHERE path = ?1", [&path_bytes])
                .map_err(|e| e.to_string())?;
            self.in_db.borrow_mut().remove(&path_bytes);
        } else {
            connection
                .execute(
                    "INSERT OR REPLACE INTO file_tags(path,device,inode,tags) VALUES(?1,?2,?3,?4)",
                    params![
                        path_bytes,
                        metadata.dev() as i64,
                        metadata.ino() as i64,
                        data
                    ],
                )
                .map_err(|e| e.to_string())?;
            self.in_db.borrow_mut().insert(path_bytes);
        }
        Ok(())
    }

    pub fn relocate(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        let Some(connection) = &mut self.connection else {
            return Ok(());
        };
        let transaction = connection.transaction().map_err(|e| e.to_string())?;
        let registered = {
            let mut statement = transaction
                .prepare("SELECT path FROM tagged WHERE substr(path,1,length(?1)) = ?1")
                .map_err(|e| e.to_string())?;
            statement
                .query_map([encode_path(from)], |row| row.get::<_, Vec<u8>>(0))
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        for old_bytes in registered {
            let old = decode_path(old_bytes.clone());
            let Ok(relative) = old.strip_prefix(from) else {
                continue;
            };
            let new = if relative.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(relative)
            };
            transaction
                .execute(
                    "INSERT OR IGNORE INTO tagged(path) VALUES(?1)",
                    [encode_path(&new)],
                )
                .map_err(|e| e.to_string())?;
            transaction
                .execute("DELETE FROM tagged WHERE path = ?1", [&old_bytes])
                .map_err(|e| e.to_string())?;
        }
        let matches = {
            let mut statement = transaction
                .prepare("SELECT path,tags FROM file_tags WHERE substr(path,1,length(?1)) = ?1")
                .map_err(|e| e.to_string())?;
            statement
                .query_map([encode_path(from)], |row| {
                    Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        for (old_bytes, tags) in matches {
            let old = decode_path(old_bytes.clone());
            let Ok(relative) = old.strip_prefix(from) else {
                continue;
            };
            let new = if relative.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(relative)
            };
            let Ok(metadata) = fs::symlink_metadata(&new) else {
                continue;
            };
            transaction
                .execute(
                    "INSERT OR REPLACE INTO file_tags(path,device,inode,tags) VALUES(?1,?2,?3,?4)",
                    params![
                        encode_path(&new),
                        metadata.dev() as i64,
                        metadata.ino() as i64,
                        tags
                    ],
                )
                .map_err(|e| e.to_string())?;
            transaction
                .execute("DELETE FROM file_tags WHERE path = ?1", [&old_bytes])
                .map_err(|e| e.to_string())?;
            let mut in_db = self.in_db.borrow_mut();
            in_db.remove(&old_bytes);
            in_db.insert(encode_path(&new));
        }
        transaction.commit().map_err(|e| e.to_string())
    }
}

impl Store {
    pub fn is_open(&self) -> bool {
        self.connection.is_some()
    }

    /// Les fichiers étiquetés sous `root`, si le registre la couvre : une
    /// racine déjà parcourue une fois, elle ou un dossier qui la contient.
    /// `None` : il faut parcourir le disque (et le registre s'en remplit).
    pub fn tagged_under(&self, root: &Path) -> Option<Vec<PathBuf>> {
        let connection = self.connection.as_ref()?;
        let column = |sql: &str| -> Option<Vec<PathBuf>> {
            let mut statement = connection.prepare(sql).ok()?;
            let rows = statement
                .query_map([], |row| row.get::<_, Vec<u8>>(0))
                .ok()?
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            Some(rows.into_iter().map(decode_path).collect())
        };
        column("SELECT root FROM scanned")?
            .iter()
            .any(|scanned| root.starts_with(scanned))
            .then(|| column("SELECT path FROM tagged"))
            .flatten()
            .map(|paths| paths.into_iter().filter(|p| p.starts_with(root)).collect())
    }

    /// Note un fichier étiqueté trouvé en parcourant le disque.
    pub fn remember(&self, path: &Path) {
        if let Some(connection) = &self.connection {
            let _ = connection.execute(
                "INSERT OR IGNORE INTO tagged(path) VALUES(?1)",
                [encode_path(path)],
            );
        }
    }

    /// Retire du registre un fichier disparu ou qui n'a plus de tag.
    pub fn forget(&self, path: &Path) {
        if let Some(connection) = &self.connection {
            let _ = connection.execute("DELETE FROM tagged WHERE path = ?1", [encode_path(path)]);
        }
    }

    /// Une racine entièrement parcourue : le registre la couvre désormais.
    pub fn mark_scanned(&self, root: &Path) {
        if let Some(connection) = &self.connection {
            let _ = connection.execute(
                "INSERT OR IGNORE INTO scanned(root) VALUES(?1)",
                [encode_path(root)],
            );
        }
    }
}

fn parse(data: &[u8]) -> Result<Vec<String>, String> {
    serde_json::from_slice(data).map_err(|e| e.to_string())
}
