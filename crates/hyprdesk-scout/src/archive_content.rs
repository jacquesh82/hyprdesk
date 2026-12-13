//! Contenu d'une archive (MLG-592) : la liste de ses membres, leur arbre,
//! et l'extraction d'une partie vers un dossier choisi — la vue d'archive
//! et le Coup d'œil.
//!
//! zip, 7z et rar se lisent par 7-Zip quand il est là (`7z l -slt`) : il
//! sait dire qu'une archive aux noms chiffrés demande son mot de passe. Le
//! reste (tar et ses variantes, cpio, xar) par `bsdtar -tv`, sinon `tar
//! -tv`. Les membres extraits sont nommés par une liste séparée par des NUL
//! (`-T --null`) ou après `--` : un nom qui commence par « - » n'est jamais
//! pris pour une option.

use crate::archive::{capture, lock_of, place, run, run_with, seven_zip};
use crate::fs::cancelled;
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
};

/// Membres lus au plus : au-delà, la liste est tronquée (et le dit).
pub const MEMBERS: usize = 100_000;

/// Un membre de l'archive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Member {
    /// Nom tel qu'il est écrit dans l'archive (`./docs/a.txt`), à rendre
    /// tel quel à l'outil d'extraction.
    pub raw: String,
    /// Chemin propre : sans `./` ni `/` au début, ni `/` à la fin.
    pub path: String,
    pub folder: bool,
    pub size: u64,
    /// Date de modification, telle que l'outil la donne.
    pub modified: String,
    /// Contenu chiffré (zip : les noms se lisent, pas le contenu).
    pub encrypted: bool,
}

/// Ce qu'une archive contient.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    pub members: Vec<Member>,
    /// Plus de [`MEMBERS`] membres : les suivants ne sont pas montrés.
    pub truncated: bool,
}

impl Listing {
    /// Un membre au moins a son contenu chiffré : l'extraction demandera un
    /// mot de passe.
    pub fn encrypted(&self) -> bool {
        self.members.iter().any(|m| m.encrypted)
    }
}

/// Chemin propre d'un nom d'archive ; `None` pour la racine (`./`).
pub fn clean(raw: &str) -> Option<String> {
    let mut s = raw.trim_end_matches('/');
    loop {
        if let Some(rest) = s.strip_prefix("./") {
            s = rest;
        } else if let Some(rest) = s.strip_prefix('/') {
            s = rest;
        } else {
            break;
        }
    }
    (!s.is_empty() && s != ".").then(|| s.to_string())
}

/// Sortie de `7z l -slt -ba` : des blocs « Clé = valeur » séparés par une
/// ligne vide.
pub fn parse_slt(s: &str) -> Vec<Member> {
    let mut out = Vec::new();
    for block in s.split("\n\n") {
        let mut fields = HashMap::new();
        for line in block.lines() {
            if let Some((k, v)) = line.split_once(" = ") {
                fields.insert(k.trim(), v.trim_end());
            } else if let Some(k) = line.strip_suffix(" =") {
                fields.insert(k.trim(), "");
            }
        }
        let Some(raw) = fields.get("Path").map(|p| p.to_string()) else {
            continue;
        };
        let Some(path) = clean(&raw) else { continue };
        let folder = fields
            .get("Folder")
            .map(|f| *f == "+")
            .unwrap_or_else(|| fields.get("Attributes").is_some_and(|a| a.starts_with('D')));
        out.push(Member {
            raw,
            path,
            folder,
            size: fields.get("Size").and_then(|v| v.parse().ok()).unwrap_or(0),
            modified: fields
                .get("Modified")
                .map(|m| m.chars().take(16).collect())
                .unwrap_or_default(),
            encrypted: fields.get("Encrypted").is_some_and(|e| *e == "+"),
        });
    }
    out
}

/// Découpe `line` en `n` mots puis le reste (le nom, espaces compris).
fn words(line: &str, n: usize) -> Option<(Vec<&str>, &str)> {
    let mut rest = line;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    let name = rest.strip_prefix(' ')?;
    Some((out, name))
}

/// Sortie de `bsdtar -tv` (`drwxr-xr-x  0 moi moi 0 Dec 13 06:24 ./docs/`)
/// ou de `tar -tv` de GNU (`-rw-r--r-- moi/moi 2 2026-12-13 06:24 ./a`).
pub fn parse_tv(s: &str) -> Vec<Member> {
    let mut out = Vec::new();
    for line in s.lines().filter(|l| !l.trim().is_empty()) {
        let gnu = line
            .split_whitespace()
            .nth(1)
            .is_some_and(|owner| owner.contains('/'));
        let (fields, name, size, modified) = if gnu {
            let Some((f, name)) = words(line, 5) else {
                continue;
            };
            let modified = format!("{} {}", f[3], f[4]);
            (f.clone(), name, f[2], modified)
        } else {
            let Some((f, name)) = words(line, 8) else {
                continue;
            };
            let modified = f[5..8].join(" ");
            (f.clone(), name, f[4], modified)
        };
        let kind = fields[0].chars().next().unwrap_or('-');
        // Lien : « nom -> cible » ; lien dur : « nom link to cible ».
        let name = name
            .split_once(" -> ")
            .or_else(|| name.split_once(" link to "))
            .map_or(name, |(n, _)| n);
        let Some(path) = clean(name) else { continue };
        out.push(Member {
            raw: name.to_string(),
            path,
            folder: kind == 'd',
            size: size.parse().unwrap_or(0),
            modified,
            encrypted: false,
        });
    }
    out
}

fn by_seven_zip(archive: &Path) -> Option<&'static str> {
    let lower = archive.to_string_lossy().to_lowercase();
    [".zip", ".7z", ".rar"]
        .iter()
        .any(|ext| lower.ends_with(ext))
        .then(seven_zip)
        .flatten()
}

/// Archive à index (zip, 7z, rar) : sa liste se lit sans la décompresser.
pub fn indexed(archive: &Path) -> bool {
    let lower = archive.to_string_lossy().to_lowercase();
    [".zip", ".7z", ".rar"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Le contenu de `archive`. Une archive aux noms chiffrés rend une erreur
/// [`crate::archive::Locked`] sans mot de passe, ou avec un faux.
pub fn list(archive: &Path, password: Option<&str>, cancel: &AtomicBool) -> io::Result<Listing> {
    let members = if let Some(tool) = by_seven_zip(archive) {
        let mut c = Command::new(tool);
        c.args(["l", "-slt", "-ba", "--"]).arg(archive);
        let out =
            capture(c, cancel, Some(password.unwrap_or(""))).map_err(|e| lock_of(e, password))?;
        parse_slt(&out)
    } else {
        let tool = if crate::apps::which("bsdtar") {
            "bsdtar"
        } else {
            "tar"
        };
        let mut c = Command::new(tool);
        c.arg("-tvf").arg(archive);
        parse_tv(&capture(c, cancel, None)?)
    };
    cancelled(cancel)?;
    let truncated = members.len() > MEMBERS;
    let mut members = members;
    members.truncate(MEMBERS);
    Ok(Listing { members, truncated })
}

/// Extrait de `archive` les membres choisis (nom brut, chemin propre) dans
/// `destination` : chacun y est posé sous son seul nom (un dossier avec son
/// contenu), au premier nom libre. Rend les chemins posés.
pub fn extract_members(
    archive: &Path,
    members: &[(String, String)],
    destination: &Path,
    password: Option<&str>,
    cancel: &AtomicBool,
) -> io::Result<Vec<PathBuf>> {
    if members.is_empty() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(destination)?;
    let stage = tempfile::Builder::new()
        .prefix(".hyprfiles-extract-")
        .tempdir_in(destination)?;
    let out = stage.path().join("out");
    fs::create_dir(&out)?;
    if let Some(tool) = by_seven_zip(archive) {
        let mut c = Command::new(tool);
        let mut target = OsString::from("-o");
        target.push(&out);
        c.args(["x", "-bd", "-y"])
            .arg(target)
            .arg("--")
            .arg(archive)
            .args(members.iter().map(|(raw, _)| raw));
        run_with(c, cancel, Some(password.unwrap_or(""))).map_err(|e| lock_of(e, password))?;
    } else {
        let mut list = tempfile::NamedTempFile::new()?;
        for (raw, _) in members {
            list.write_all(raw.as_bytes())?;
            list.write_all(b"\0")?;
        }
        list.flush()?;
        let tool = if crate::apps::which("bsdtar") {
            "bsdtar"
        } else {
            "tar"
        };
        let mut c = Command::new(tool);
        c.arg("-x")
            .arg("-f")
            .arg(archive)
            .arg("-C")
            .arg(&out)
            .arg("--null")
            .arg("-T")
            .arg(list.path());
        run(c, cancel)?;
    }
    cancelled(cancel)?;
    let mut placed = Vec::new();
    for (_, path) in members {
        let source = out.join(path);
        let name = Path::new(path)
            .file_name()
            .ok_or_else(|| io::Error::other("Invalid member name"))?;
        if fs::symlink_metadata(&source).is_err() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{path} : absent de l'archive / not in the archive"),
            ));
        }
        placed.push(place(&source, &destination.join(name))?);
    }
    Ok(placed)
}

/// Un nœud de l'arbre : un membre, ou un dossier que seuls ses enfants
/// nomment (zip sans entrée de dossier).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Node {
    pub name: String,
    pub path: String,
    /// Nom à rendre à l'outil d'extraction.
    pub raw: String,
    pub folder: bool,
    /// Taille ; celle de son contenu pour un dossier.
    pub size: u64,
    pub modified: String,
    pub encrypted: bool,
    /// Profondeur (1 sous la racine).
    pub depth: usize,
    pub children: Vec<usize>,
    /// Fichiers contenus (dossier).
    pub files: usize,
}

/// L'arbre d'une archive ; le nœud 0 est la racine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    by_path: HashMap<String, usize>,
}

impl Tree {
    pub fn build(members: &[Member]) -> Self {
        let mut tree = Tree {
            nodes: vec![Node {
                folder: true,
                ..Default::default()
            }],
            by_path: HashMap::new(),
        };
        for m in members {
            let node = tree.ensure(&m.path, &m.raw);
            let n = &mut tree.nodes[node];
            n.raw = m.raw.clone();
            // Un dossier déjà nommé par ses enfants le reste.
            n.folder = m.folder || !n.children.is_empty();
            n.modified = m.modified.clone();
            n.encrypted = m.encrypted;
            if !m.folder {
                n.size = m.size;
            }
        }
        tree.total(0);
        tree.sort(0);
        tree
    }

    /// Le nœud de `path`, créé avec ses dossiers parents s'il manque ;
    /// `raw` (nom brut d'un descendant) donne celui d'un dossier implicite.
    fn ensure(&mut self, path: &str, raw: &str) -> usize {
        if let Some(&i) = self.by_path.get(path) {
            return i;
        }
        let (parent, name) = match path.rsplit_once('/') {
            Some((p, n)) => (self.ensure(p, raw), n),
            None => (0, path),
        };
        // Dossier implicite : le nom brut du descendant, coupé de ce qui
        // suit ce dossier (« ./docs/a.txt » → « ./docs »).
        let trimmed = raw.trim_end_matches('/');
        let raw = clean(trimmed)
            .filter(|c| c.len() >= path.len() && c.starts_with(path))
            .map(|c| trimmed[..trimmed.len() - (c.len() - path.len())].to_string())
            .unwrap_or_else(|| path.to_string());
        let depth = self.nodes[parent].depth + 1;
        let i = self.nodes.len();
        self.nodes.push(Node {
            name: name.to_string(),
            path: path.to_string(),
            raw,
            folder: true,
            depth,
            ..Default::default()
        });
        self.nodes[parent].children.push(i);
        self.by_path.insert(path.to_string(), i);
        i
    }

    fn total(&mut self, i: usize) -> (u64, usize) {
        if !self.nodes[i].folder {
            return (self.nodes[i].size, 1);
        }
        let children = self.nodes[i].children.clone();
        let (mut size, mut files) = (0, 0);
        for c in children {
            let (s, f) = self.total(c);
            size += s;
            files += f;
        }
        self.nodes[i].size = size;
        self.nodes[i].files = files;
        (size, files)
    }

    /// Dossiers d'abord, puis par nom sans casse.
    fn sort(&mut self, i: usize) {
        let mut children = std::mem::take(&mut self.nodes[i].children);
        children.sort_by(|&a, &b| {
            let (a, b) = (&self.nodes[a], &self.nodes[b]);
            b.folder
                .cmp(&a.folder)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        for &c in &children {
            self.sort(c);
        }
        self.nodes[i].children = children;
    }

    pub fn find(&self, path: &str) -> Option<&Node> {
        self.by_path.get(path).map(|&i| &self.nodes[i])
    }

    pub fn root(&self) -> &Node {
        &self.nodes[0]
    }

    /// Les nœuds montrés, dans l'ordre : ceux sous un dossier déplié.
    pub fn visible(&self, expanded: &HashSet<String>) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack: Vec<usize> = self.nodes[0].children.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            out.push(i);
            let n = &self.nodes[i];
            if n.folder && expanded.contains(&n.path) {
                stack.extend(n.children.iter().rev());
            }
        }
        out
    }

    /// Coché : lui, ou un dossier qui le contient.
    pub fn checked(&self, selected: &HashSet<String>, path: &str) -> bool {
        if selected.contains(path) {
            return true;
        }
        let mut cur = path;
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if selected.contains(parent) {
                return true;
            }
            cur = parent;
        }
        false
    }

    /// Coche `path` : ce qu'il contient n'a plus à l'être à part.
    pub fn check(&self, selected: &mut HashSet<String>, path: &str) {
        let prefix = format!("{path}/");
        selected.retain(|p| !p.starts_with(&prefix));
        selected.insert(path.to_string());
    }

    /// Décoche `path` ; un dossier coché qui le contient se défait en ses
    /// autres éléments.
    pub fn uncheck(&self, selected: &mut HashSet<String>, path: &str) {
        let prefix = format!("{path}/");
        selected.retain(|p| p != path && !p.starts_with(&prefix));
        // Le dossier coché le plus proche au-dessus.
        let mut chain = vec![path.to_string()];
        let mut cur = path;
        let mut ancestor = None;
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if selected.contains(parent) {
                ancestor = Some(parent.to_string());
                break;
            }
            chain.push(parent.to_string());
            cur = parent;
        }
        let Some(ancestor) = ancestor else { return };
        selected.remove(&ancestor);
        // De l'ancêtre jusqu'au parent de `path` : les enfants hors de la
        // chaîne restent cochés.
        let mut folder = ancestor;
        while let Some(next) = chain.pop() {
            if let Some(node) = self.find(&folder) {
                for &c in &node.children {
                    let child = &self.nodes[c].path;
                    if !chain.contains(child) && *child != next {
                        selected.insert(child.clone());
                    }
                }
            }
            folder = next;
        }
    }

    /// Les membres à extraire pour une sélection (chemins) : nom brut et
    /// chemin, sans ce qu'un dossier choisi contient déjà.
    pub fn selection(&self, selected: &HashSet<String>) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = selected
            .iter()
            .filter(|p| {
                // Un ancêtre choisi l'emporte.
                let mut cur = p.as_str();
                while let Some((parent, _)) = cur.rsplit_once('/') {
                    if selected.contains(parent) {
                        return false;
                    }
                    cur = parent;
                }
                true
            })
            .filter_map(|p| self.find(p))
            .map(|n| (n.raw.clone(), n.path.clone()))
            .collect();
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLT: &str = "Path = docs\nFolder = +\nSize = 0\nModified = 2026-12-13 06:24:23.5306749\nAttributes = D drwxr-xr-x\nEncrypted = -\nComment = \n\nPath = docs/a.txt\nFolder = -\nSize = 2\nModified = 2026-12-13 06:24:23.5317926\nEncrypted = +\n\nPath = img/photo 1.jpg\nFolder = -\nSize = 4\nModified = 2026-12-13 06:24:23\nEncrypted = -\n";

    #[test]
    fn listing_7zip() {
        let m = parse_slt(SLT);
        assert_eq!(m.len(), 3);
        assert!(m[0].folder && !m[1].folder);
        assert_eq!(m[1].size, 2);
        assert_eq!(m[1].modified, "2026-12-13 06:24");
        assert!(m[1].encrypted && !m[2].encrypted);
        assert_eq!(m[2].path, "img/photo 1.jpg");
    }

    #[test]
    fn listing_tar() {
        let bsd = "drwxr-xr-x  0 moi moi     0 Dec 13 06:24 ./\n\
                   -rw-r--r--  0 moi moi     2 Dec 13 06:24 ./docs/a.txt\n\
                   -rw-r--r--  0 moi moi  4096 Dec 13 06:24 ./img/photo 1.jpg\n\
                   lrwxrwxrwx  0 moi moi     0 Dec 13 06:24 ./lien -> docs/a.txt\n";
        let m = parse_tv(bsd);
        assert_eq!(m.len(), 3, "la racine ./ n'est pas un membre");
        assert_eq!(m[0].raw, "./docs/a.txt");
        assert_eq!(m[0].path, "docs/a.txt");
        assert_eq!(m[1].path, "img/photo 1.jpg");
        assert_eq!(m[1].size, 4096);
        assert_eq!(m[1].modified, "Dec 13 06:24");
        assert_eq!(m[2].path, "lien");
        let gnu = "-rw-r--r-- moi/moi 2 2026-12-13 06:24 ./a b.txt\n\
                   drwxr-xr-x moi/moi 0 2026-12-13 06:24 ./d/\n";
        let m = parse_tv(gnu);
        assert_eq!(m[0].path, "a b.txt");
        assert_eq!(m[0].modified, "2026-12-13 06:24");
        assert!(m[1].folder);
    }

    #[test]
    fn tree_with_implicit_folders() {
        // zip sans entrée de dossier, noms bruts en « ./ » (tar).
        let members = vec![
            Member {
                raw: "./docs/sub/b.txt".into(),
                path: "docs/sub/b.txt".into(),
                size: 5,
                ..Default::default()
            },
            Member {
                raw: "./docs/a.txt".into(),
                path: "docs/a.txt".into(),
                size: 2,
                ..Default::default()
            },
            Member {
                raw: "./Readme".into(),
                path: "Readme".into(),
                size: 1,
                ..Default::default()
            },
        ];
        let t = Tree::build(&members);
        let docs = t.find("docs").unwrap();
        assert!(docs.folder);
        assert_eq!(docs.raw, "./docs");
        assert_eq!(docs.size, 7);
        assert_eq!(docs.files, 2);
        assert_eq!(t.find("docs/sub").unwrap().raw, "./docs/sub");
        assert_eq!(t.root().files, 3);
        // Dossiers d'abord ; replié, seul le premier niveau se montre.
        let names = |v: Vec<usize>| {
            v.iter()
                .map(|&i| t.nodes[i].path.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(t.visible(&HashSet::new())), ["docs", "Readme"]);
        let open: HashSet<String> = ["docs".to_string()].into();
        assert_eq!(
            names(t.visible(&open)),
            ["docs", "docs/sub", "docs/a.txt", "Readme"]
        );
        // Décocher un fichier d'un dossier coché : ses voisins restent.
        let mut sel: HashSet<String> = HashSet::new();
        t.check(&mut sel, "docs/a.txt");
        t.check(&mut sel, "docs");
        assert_eq!(sel, ["docs".to_string()].into());
        assert!(t.checked(&sel, "docs/sub/b.txt"));
        t.uncheck(&mut sel, "docs/sub/b.txt");
        assert!(!t.checked(&sel, "docs/sub/b.txt"));
        assert!(t.checked(&sel, "docs/a.txt"));
        assert!(!sel.contains("docs") && sel.contains("docs/a.txt"));
        // Un dossier choisi emporte ce qu'il contient.
        let sel: HashSet<String> = ["docs".into(), "docs/a.txt".into(), "Readme".into()].into();
        assert_eq!(
            t.selection(&sel),
            vec![
                ("./Readme".to_string(), "Readme".to_string()),
                ("./docs".to_string(), "docs".to_string())
            ]
        );
    }

    /// Archives réelles (7-Zip et bsdtar du poste) : lister, extraire une
    /// partie ailleurs, mot de passe.
    #[test]
    fn real_archives() {
        if seven_zip().is_none() || !crate::apps::which("bsdtar") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("docs/sub")).unwrap();
        fs::write(src.join("docs/a.txt"), "a").unwrap();
        fs::write(src.join("docs/sub/b.txt"), "b").unwrap();
        fs::write(src.join("-tiret.txt"), "t").unwrap();
        let cancel = AtomicBool::new(false);
        let tool = seven_zip().unwrap();
        let sh = |c: &mut Command| assert!(c.current_dir(&src).output().unwrap().status.success());
        sh(Command::new("bsdtar").args(["-czf", "../t.tar.gz", "."]));
        sh(Command::new(tool).args(["a", "-bd", "../t.zip", "."]));
        sh(Command::new(tool).args(["a", "-bd", "-psecret", "-mhe=on", "../e.7z", "."]));
        for name in ["t.tar.gz", "t.zip"] {
            let archive = dir.path().join(name);
            let listing = list(&archive, None, &cancel).unwrap();
            let tree = Tree::build(&listing.members);
            assert_eq!(tree.root().files, 3, "{name}");
            let sel: HashSet<String> = ["docs/sub".into(), "-tiret.txt".into()].into();
            let out = dir.path().join(format!("out-{name}"));
            let placed =
                extract_members(&archive, &tree.selection(&sel), &out, None, &cancel).unwrap();
            assert_eq!(placed.len(), 2, "{name}");
            assert_eq!(fs::read_to_string(out.join("sub/b.txt")).unwrap(), "b");
            assert_eq!(fs::read_to_string(out.join("-tiret.txt")).unwrap(), "t");
            // Rien d'autre, ni dossier d'étape.
            assert_eq!(fs::read_dir(&out).unwrap().count(), 2, "{name}");
            // Une seconde fois : un nom libre, rien d'écrasé.
            extract_members(&archive, &tree.selection(&sel), &out, None, &cancel).unwrap();
            assert!(
                out.join("sub (2)").is_dir() || out.join("sub (1)").is_dir(),
                "{name}"
            );
        }
        // Noms chiffrés : verrouillée sans mot de passe, faux, puis bon.
        let e = dir.path().join("e.7z");
        let lock = |r: io::Result<Listing>| crate::archive::locked(&r.unwrap_err()).unwrap();
        assert!(!lock(list(&e, None, &cancel)).wrong);
        assert!(lock(list(&e, Some("faux"), &cancel)).wrong);
        let listing = list(&e, Some("secret"), &cancel).unwrap();
        assert_eq!(Tree::build(&listing.members).root().files, 3);
    }
}
