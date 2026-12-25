//! Recherche de fichiers de HyprFiles (MLG-724) : son langage de requête
//! et ses règles, partagés avec HyprNote. Chaque application mène son
//! parcours et juge chaque critère sur ses propres éléments
//! ([`Query::matches`]).
//!
//! Syntaxe : des mots cherchés dans les noms, `name:`, `ext:`, `type:`,
//! `path:`, `content:`, `size:>10mb`, `modified:today|last-week|last-month`,
//! `tag:`, `tagid:`, des guillemets, `OR`, `AND`, `NOT`.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

/// Une recherche : des branches (OR), chacune une suite de critères tous
/// exigés (AND), chacun peut-être nié (NOT).
#[derive(Debug)]
pub struct Query(Vec<Vec<(bool, Criterion)>>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Criterion {
    Name(String),
    Extension(String),
    Type(String),
    Path(String),
    Content(String),
    TagName(String),
    TagId(String),
    Size(bool, u64),
    Modified(Duration),
}

impl Query {
    /// Lit une recherche : mots (noms), `clé:valeur`, guillemets, `OR`,
    /// `AND`, `NOT`.
    pub fn parse(query: &str) -> Result<Self, String> {
        let mut tokens = Vec::new();
        let mut token = String::new();
        let mut quoted = false;
        for character in query.chars() {
            match character {
                '"' => quoted = !quoted,
                c if c.is_whitespace() && !quoted => {
                    if !token.is_empty() {
                        tokens.push(std::mem::take(&mut token));
                    }
                }
                c => token.push(c),
            }
        }
        if quoted {
            return Err("Unclosed quote / Guillemets non fermés".into());
        }
        if !token.is_empty() {
            tokens.push(token);
        }
        let mut groups = vec![Vec::new()];
        let mut negate = false;
        for token in tokens {
            match token.as_str() {
                "OR" if !negate && groups.last().is_some_and(|group| !group.is_empty()) => {
                    groups.push(Vec::new())
                }
                "AND" if !negate && groups.last().is_some_and(|group| !group.is_empty()) => {}
                "NOT" => negate = !negate,
                "OR" | "AND" => {
                    return Err(format!("Invalid operator / Opérateur invalide · {token}"));
                }
                _ => {
                    let (key, value) = token.split_once(':').unwrap_or(("name", &token));
                    let value = value.to_lowercase();
                    let criterion = match key {
                        "name" => Criterion::Name(value),
                        "ext" => Criterion::Extension(value.trim_start_matches('.').into()),
                        "type" => Criterion::Type(value),
                        "path" => Criterion::Path(value),
                        "tag" => Criterion::TagName(value),
                        "tagid" => Criterion::TagId(value),
                        "content" if !value.is_empty() => Criterion::Content(value),
                        "size" => {
                            let larger = value.starts_with('>');
                            let number = value.trim_start_matches(['>', '<']);
                            let digits = number.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                            let units = match &number[digits.len()..] {
                                "" | "b" => 1,
                                "kb" | "kib" => 1024,
                                "mb" | "mib" => 1024 * 1024,
                                "gb" | "gib" => 1024 * 1024 * 1024,
                                _ => 0,
                            };
                            let size = digits
                                .parse::<u64>()
                                .ok()
                                .and_then(|n| n.checked_mul(units))
                                .filter(|_| units != 0)
                                .ok_or("Invalid size / Taille invalide")?;
                            Criterion::Size(larger, size)
                        }
                        "modified" => {
                            let days = match value.as_str() {
                                "today" => 1, "last-week" => 7, "last-month" => 30,
                                _ => return Err("Use today, last-week or last-month / Utiliser today, last-week ou last-month".into()),
                            };
                            Criterion::Modified(Duration::from_secs(days * 86400))
                        }
                        _ => return Err(format!("Unknown criterion / Critère inconnu · {key}")),
                    };
                    if let Some(group) = groups.last_mut() {
                        group.push((std::mem::take(&mut negate), criterion));
                    }
                }
            }
        }
        if negate || groups.last().is_none_or(Vec::is_empty) {
            return Err("Incomplete search / Recherche incomplète".into());
        }
        Ok(Self(groups))
    }

    pub fn needs_tags(&self) -> bool {
        self.0
            .iter()
            .flatten()
            .any(|(_, rule)| matches!(rule, Criterion::TagName(_) | Criterion::TagId(_)))
    }

    /// Chaque branche de la recherche exige un tag : seuls des fichiers
    /// étiquetés peuvent répondre, le registre suffit (MLG-560).
    pub fn requires_tag(&self) -> bool {
        self.0.iter().all(|group| {
            group.iter().any(|(negate, rule)| {
                !negate && matches!(rule, Criterion::TagName(_) | Criterion::TagId(_))
            })
        })
    }

    /// Vrai si une branche a tous ses critères vérifiés par `test` (un
    /// critère nié l'est s'il ne se vérifie pas).
    pub fn matches(&self, mut test: impl FnMut(&Criterion) -> bool) -> bool {
        self.0.iter().any(|group| {
            group
                .iter()
                .all(|(negate, condition)| *negate != test(condition))
        })
    }

    /// Mots que tout nom trouvé contient à coup sûr : ceux d'une recherche
    /// sans `OR`, non niés. Vide : aucun nom n'est écarté d'avance.
    pub fn names(&self) -> Vec<&str> {
        let [group] = self.0.as_slice() else {
            return Vec::new();
        };
        group
            .iter()
            .filter_map(|(negate, rule)| match rule {
                Criterion::Name(needle) if !negate && !needle.is_empty() => Some(needle.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Textes cherchés dans le contenu (`content:`), non niés : pour
    /// montrer les lignes trouvées.
    pub fn contents(&self) -> Vec<&str> {
        self.0
            .iter()
            .flatten()
            .filter_map(|(negate, rule)| match rule {
                Criterion::Content(needle) if !negate => Some(needle.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// Dossiers et fichiers que la recherche ne parcourt jamais : secrets,
/// caches, dépôts.
pub fn sensitive(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".git"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".cache"
            | ".mozilla"
            | ".kube"
            | "node_modules"
            | "secrets"
            | "credentials"
            | "id_rsa"
            | "id_ed25519"
    ) || name.starts_with(".env")
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

/// Genre d'un fichier d'après son extension, comme `type:` l'entend :
/// `image`, `text`, `pdf`, `media`, `archive`, sinon `file`.
pub fn category(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" => "image",
        "txt" | "md" | "json" | "yaml" | "yml" | "toml" | "rs" | "py" | "c" | "h" | "cpp"
        | "js" | "ts" | "html" | "css" | "lua" | "log" | "sh" | "xml" | "ini" | "csv" => "text",
        "pdf" => "pdf",
        "mp4" | "mkv" | "webm" | "mp3" | "flac" | "ogg" | "wav" | "mov" => "media",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "archive",
        _ => "file",
    }
}
