use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Smb,
    Nfs,
    WebDav,
    Sshfs,
}

impl Protocol {
    pub const ALL: [Self; 4] = [Self::Smb, Self::Nfs, Self::WebDav, Self::Sshfs];

    pub fn title(self) -> &'static str {
        match self {
            Self::Smb => "SMB",
            Self::Nfs => "NFS",
            Self::WebDav => "WebDAV",
            Self::Sshfs => "SSHFS",
        }
    }

    pub fn packages(self) -> &'static str {
        match self {
            Self::Smb => "gvfs + gvfs-smb",
            Self::Nfs => "gvfs + gvfs-nfs",
            Self::WebDav => "gvfs + gvfs-dnssd",
            Self::Sshfs => "sshfs + fuse3",
        }
    }

    pub fn example(self) -> &'static str {
        match self {
            Self::Smb => "smb://nas.local/share",
            Self::Nfs => "nfs://nas.local/export",
            Self::WebDav => "davs://example.org/documents",
            Self::Sshfs => "sshfs://user@host.local/home/user",
        }
    }

    pub fn matches(self, scheme: &str) -> bool {
        match self {
            Self::Smb => scheme.eq_ignore_ascii_case("smb"),
            Self::Nfs => scheme.eq_ignore_ascii_case("nfs"),
            Self::WebDav => ["dav", "davs"]
                .iter()
                .any(|s| scheme.eq_ignore_ascii_case(s)),
            Self::Sshfs => ["sshfs", "ssh", "sftp"]
                .iter()
                .any(|s| scheme.eq_ignore_ascii_case(s)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchBackend {
    /// Le disque seul.
    #[default]
    Direct,
    /// L'index, puis le disque s'il ne trouve rien ou n'est plus à jour.
    Indexed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Plugins {
    pub index: bool,
    pub backup: bool,
    /// Sommes de contrôle dans les Informations (MLG-582).
    pub checksum: bool,
    /// Compresser et extraire, chiffrement compris (MLG-586).
    pub archive: bool,
    /// « Ouvrir dans un terminal », avec HyprTerm ou un autre (MLG-593).
    pub terminal: bool,
    /// Clé `search` avant : la recherche directe y était écrite d'office,
    /// sans que personne l'ait choisie.
    #[serde(rename = "search_engine")]
    pub search: SearchBackend,
    pub network: Vec<Protocol>,
    pub connections: Vec<crate::network::SavedConnection>,
}

impl Default for Plugins {
    fn default() -> Self {
        Self {
            index: true,
            backup: true,
            checksum: true,
            archive: true,
            terminal: true,
            search: SearchBackend::Indexed,
            network: Vec::new(),
            connections: Vec::new(),
        }
    }
}

impl Plugins {
    pub fn remember(&mut self, connection: crate::network::SavedConnection) {
        if let Some(saved) = self
            .connections
            .iter_mut()
            .find(|saved| saved.uri == connection.uri)
        {
            *saved = connection;
        } else {
            self.connections.push(connection);
        }
    }

    pub fn backend<'a>(&self, query: &'a str) -> (SearchBackend, &'a str) {
        let query = query.trim();
        if let Some(word) = prefix(query, ":fichiers").or_else(|| prefix(query, ":f")) {
            return (SearchBackend::Indexed, word);
        }
        if let Some(word) = prefix(query, ":local") {
            return (SearchBackend::Direct, word);
        }
        (self.engine(), query)
    }

    /// Le moteur d'une recherche sans préfixe.
    pub fn engine(&self) -> SearchBackend {
        if self.index {
            self.search
        } else {
            SearchBackend::Direct
        }
    }
}

fn prefix<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    let text = query.strip_prefix(prefix)?;
    (text.is_empty() || text.starts_with(char::is_whitespace)).then(|| text.trim_start())
}

pub struct IndexHits {
    pub paths: Vec<std::path::PathBuf>,
    pub partial: bool,
}

#[derive(Deserialize)]
struct Hit {
    path: PathBuf,
}

// Le plafond du démon Hyprdesk s'applique aussi aux réponses des anciennes versions.
const INDEX_LIMIT: usize = 200;
const INDEX_BYTES: u64 = 4 * 1024 * 1024;

pub async fn query_index(
    query: &str,
    socket: Option<&Path>,
    root: &Path,
) -> Result<IndexHits, String> {
    use crate::backend;
    if query.len() > 4096 || query.contains('\0') {
        return Err("Invalid index query / Recherche indexée invalide".into());
    }
    let Some(root) = root.to_str() else {
        return Err("Use :local for this path / Utilisez :local pour ce chemin".into());
    };
    if let Some(socket) = socket {
        return tokio::time::timeout(
            std::time::Duration::from_secs(9),
            socket_query(query, socket, root),
        )
        .await
        .map_err(|_| "Hyprdesk :f · Timeout / Délai dépassé".to_owned())?;
    }
    // The CLI is also available in installations that predate desktop.json.
    let mut command = tokio::process::Command::new("hyprdesk");
    command.args([
        "index",
        "query",
        "--json",
        "--limit",
        &INDEX_LIMIT.to_string(),
        &format!(" {query}"),
    ]);
    let output = backend::run(command, 10, INDEX_BYTES as usize, None).await?;
    let json = backend::checked(output)?;
    let hits: Vec<Hit> = serde_json::from_slice(&json).map_err(|e| format!("Hyprdesk :f · {e}"))?;
    let partial = hits.len() >= INDEX_LIMIT;
    Ok(IndexHits {
        paths: hits.into_iter().map(|hit| hit.path).collect(),
        partial,
    })
}

async fn socket_query(query: &str, path: &Path, root: &str) -> Result<IndexHits, String> {
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    #[derive(Deserialize)]
    #[serde(tag = "rep", content = "data")]
    enum Reply {
        Hits {
            hits: Vec<Hit>,
            scanning: Option<u64>,
            #[serde(default)]
            loading: bool,
        },
        Err(String),
    }
    let mut request = serde_json::to_vec(&serde_json::json!({
        "cmd": "Query", "arg": {
            "q": query, "limit": INDEX_LIMIT, "kinds": null, "cat": null,
            "root": root,
        }
    }))
    .map_err(|error| error.to_string())?;
    request.push(b'\n');
    let started = std::time::Instant::now();
    loop {
        let mut socket = tokio::net::UnixStream::connect(path)
            .await
            .map_err(|e| format!("Hyprdesk :f · {e}"))?;
        if !socket
            .peer_cred()
            .is_ok_and(|cred| cred.uid() == rustix::process::geteuid().as_raw())
        {
            return Err("Invalid Hyprdesk index owner / Propriétaire de l’index invalide".into());
        }
        socket
            .write_all(&request)
            .await
            .map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        BufReader::new(socket)
            .take(INDEX_BYTES)
            .read_until(b'\n', &mut bytes)
            .await
            .map_err(|e| e.to_string())?;
        let reply: Reply =
            serde_json::from_slice(&bytes).map_err(|e| format!("Hyprdesk :f · {e}"))?;
        match reply {
            Reply::Hits {
                hits,
                scanning,
                loading: false,
            } => {
                let partial = scanning.is_some() || hits.len() >= INDEX_LIMIT;
                return Ok(IndexHits {
                    paths: hits.into_iter().map(|hit| hit.path).collect(),
                    partial,
                });
            }
            Reply::Hits { loading: true, .. } if started.elapsed() < Duration::from_secs(4) => {
                tokio::time::sleep(Duration::from_millis(160)).await;
            }
            Reply::Hits { .. } => {
                return Err("Hyprdesk index is loading / L’index Hyprdesk se charge".into());
            }
            Reply::Err(error) => return Err(error),
        }
    }
}
