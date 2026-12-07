//! Complétion à la saisie (MLG-573) : ce qu'on propose pour le mot en cours
//! de frappe, et les octets qui le remplacent une fois le choix validé.
//!
//! Trois sources, sans rien demander au shell : les chemins du dossier
//! courant, les commandes du `PATH` quand le mot est en position de
//! commande, et les mots déjà affichés (relevés par `hyprterm_vt::words`).
//! Les lectures de disque se font hors du fil de l'interface (`candidates`
//! est appelée dans une tâche bloquante).

use std::path::{Path, PathBuf};

/// Nombre maximal de propositions.
pub const MAX_ITEMS: usize = 40;

/// Entrées lues au plus dans un dossier.
const MAX_ENTRIES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    Command,
    /// Mot déjà affiché dans le terminal.
    Word,
}

impl Kind {
    /// Nature montrée à droite de la proposition.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Dir => "dossier",
            Kind::File => "fichier",
            Kind::Command => "commande",
            Kind::Word => "déjà affiché",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Ce qui remplace le mot en cours.
    pub text: String,
    pub kind: Kind,
}

/// Ce qu'il faut pour proposer.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Mot en cours de frappe (peut être vide : liste ouverte à la demande).
    pub prefix: String,
    /// Le mot est en position de commande.
    pub command: bool,
    /// Dossier courant du shell.
    pub cwd: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// Dossiers du `PATH`.
    pub path: Vec<PathBuf>,
    /// Mots déjà affichés qui prolongent le préfixe, du plus récent au plus
    /// ancien.
    pub words: Vec<String>,
}

impl Query {
    /// `HOME` et `PATH` de ce processus.
    pub fn with_env(mut self) -> Query {
        self.home = std::env::home_dir();
        self.path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        self
    }
}

/// Le préfixe se lit comme un chemin.
fn looks_like_path(prefix: &str) -> bool {
    prefix.contains('/') || prefix.starts_with('.') || prefix.starts_with('~')
}

/// Un nom tel qu'il se tape dans un shell : les caractères spéciaux sont
/// précédés d'une barre oblique inverse.
fn shell_escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if !(c.is_alphanumeric() || "/._-+:,@%=~".contains(c)) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Chemins qui prolongent le préfixe : les entrées du dossier qu'il nomme
/// (ou du dossier courant), dossiers suivis de `/`.
fn paths(q: &Query) -> Vec<Item> {
    let (dir_part, base) = match q.prefix.rfind('/') {
        Some(i) => q.prefix.split_at(i + 1),
        None => ("", q.prefix.as_str()),
    };
    // `~utilisateur` n'est pas développé.
    if dir_part.is_empty() && base.starts_with('~') {
        return Vec::new();
    }
    let dir = if dir_part.is_empty() {
        q.cwd.clone()
    } else if let Some(rest) = dir_part.strip_prefix("~/") {
        q.home.as_ref().map(|h| h.join(rest))
    } else if Path::new(dir_part).is_absolute() {
        Some(PathBuf::from(dir_part))
    } else {
        q.cwd.as_ref().map(|c| c.join(dir_part))
    };
    let Some(dir) = dir else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let want = base.to_lowercase();
    let mut found: Vec<(bool, String, bool)> = Vec::new();
    for e in entries.take(MAX_ENTRIES).flatten() {
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        if name.chars().any(char::is_control) || (name.starts_with('.') && !base.starts_with('.')) {
            continue;
        }
        let exact = name.starts_with(base);
        if !exact && !name.to_lowercase().starts_with(&want) {
            continue;
        }
        let is_dir = match e.file_type() {
            Ok(t) if t.is_symlink() => e.path().is_dir(),
            Ok(t) => t.is_dir(),
            Err(_) => false,
        };
        found.push((!exact, name, is_dir));
    }
    // Casse exacte d'abord, puis l'ordre alphabétique.
    found.sort_by_key(|a| (a.0, a.1.to_lowercase()));
    found
        .into_iter()
        .take(MAX_ITEMS)
        .map(|(_, name, is_dir)| Item {
            text: format!(
                "{dir_part}{}{}",
                shell_escape(&name),
                if is_dir { "/" } else { "" }
            ),
            kind: if is_dir { Kind::Dir } else { Kind::File },
        })
        .collect()
}

/// Commandes du `PATH` qui commencent par le préfixe : celles qu'on voit
/// déjà à l'écran (on vient de s'en servir), puis les plus courtes.
fn commands(q: &Query) -> Vec<Item> {
    if q.prefix.is_empty() || looks_like_path(&q.prefix) {
        return Vec::new();
    }
    let mut names: Vec<String> = Vec::new();
    for dir in &q.path {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.take(MAX_ENTRIES).flatten() {
            let Ok(name) = e.file_name().into_string() else {
                continue;
            };
            if name.starts_with(&q.prefix) && executable(&e) {
                names.push(name);
            }
        }
    }
    names.sort();
    names.dedup();
    names.sort_by_key(|n| (!q.words.contains(n), n.len()));
    names
        .into_iter()
        .take(MAX_ITEMS)
        .map(|text| Item {
            text,
            kind: Kind::Command,
        })
        .collect()
}

#[cfg(unix)]
fn executable(e: &std::fs::DirEntry) -> bool {
    use std::os::unix::fs::PermissionsExt;
    // `metadata` suit les liens (la plupart des commandes en sont).
    std::fs::metadata(e.path()).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn executable(e: &std::fs::DirEntry) -> bool {
    e.path().extension().is_some_and(|x| {
        ["exe", "cmd", "bat", "com"]
            .iter()
            .any(|k| x.eq_ignore_ascii_case(k))
    })
}

/// Propositions pour le mot en cours, les plus probables d'abord : ce que
/// la position du mot désigne (commande, chemin), puis le reste.
pub fn candidates(q: &Query) -> Vec<Item> {
    let words = q.words.iter().map(|w| Item {
        text: w.clone(),
        kind: Kind::Word,
    });
    let mut all: Vec<Item> = Vec::new();
    if q.prefix.is_empty() {
        // Liste ouverte à la demande, sans rien de tapé : ce qu'on vient de
        // voir, puis le dossier courant.
        all.extend(words);
        all.extend(paths(q));
    } else if looks_like_path(&q.prefix) {
        all.extend(paths(q));
        all.extend(words);
    } else if q.command {
        all.extend(commands(q));
        all.extend(words);
        all.extend(paths(q));
    } else {
        all.extend(paths(q));
        all.extend(words);
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|i| i.text != q.prefix && seen.insert(i.text.trim_end_matches('/').to_owned()));
    all.truncate(MAX_ITEMS);
    all
}

/// Octets à envoyer au shell pour que le mot en cours devienne `item` : la
/// suite du mot s'il le prolonge tel quel, sinon le mot est effacé (retours
/// arrière) puis retapé. Une commande ou un fichier est suivi d'une espace,
/// comme après la touche Tab du shell ; un dossier ou un mot ne l'est pas.
pub fn insertion(prefix: &str, item: &Item) -> Vec<u8> {
    let mut out = replacement(prefix, &item.text);
    if matches!(item.kind, Kind::Command | Kind::File) {
        out.push(b' ');
    }
    out
}

/// Octets qui remplacent `prefix`, juste avant le curseur, par `text`.
pub fn replacement(prefix: &str, text: &str) -> Vec<u8> {
    match text.strip_prefix(prefix) {
        Some(rest) => rest.as_bytes().to_vec(),
        None => {
            let mut out = vec![0x7f; prefix.chars().count()];
            out.extend_from_slice(text.as_bytes());
            out
        }
    }
}

/// La frappe est du texte (ou un retour arrière) : le mot en cours change,
/// la liste suit. Toute autre touche (Entrée, flèche, Ctrl+C, collage) la
/// ferme.
pub fn is_typing(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && std::str::from_utf8(bytes).is_ok_and(|s| {
            s.chars()
                .all(|c| c == '\x7f' || c == '\x08' || !c.is_control())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dossier d'essai jetable, retiré à la fin.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let p = std::env::temp_dir()
                .join(format!("hyprterm-complete-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
        fn file(&self, name: &str) {
            std::fs::write(self.0.join(name), "").unwrap();
        }
        fn dir(&self, name: &str) {
            std::fs::create_dir_all(self.0.join(name)).unwrap();
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn texts(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.text.as_str()).collect()
    }

    #[test]
    fn chemins_du_dossier_courant() {
        let d = Dir::new("cwd");
        d.dir("src");
        d.file("script.sh");
        d.file("Mes notes.txt");
        d.file(".secret");
        d.file("autre");
        let q = |prefix: &str| Query {
            prefix: prefix.into(),
            cwd: Some(d.0.clone()),
            ..Query::default()
        };
        let items = candidates(&q("s"));
        assert_eq!(texts(&items), ["script.sh", "src/"]);
        assert_eq!(items[1].kind, Kind::Dir);
        // Sans tenir compte de la casse, espace protégée.
        assert_eq!(texts(&candidates(&q("mes"))), ["Mes\\ notes.txt"]);
        // Fichiers cachés seulement si on les demande.
        assert_eq!(texts(&candidates(&q(".s"))), [".secret"]);
        assert!(candidates(&q("zzz")).is_empty());
    }

    #[test]
    fn chemins_d_un_sous_dossier() {
        let d = Dir::new("sous");
        d.dir("src/ui");
        d.file("src/app.rs");
        d.file("src/args.rs");
        let abs = format!("{}/src/a", d.0.display());
        let q = |prefix: &str| Query {
            prefix: prefix.into(),
            cwd: Some(d.0.clone()),
            home: Some(d.0.clone()),
            ..Query::default()
        };
        assert_eq!(
            texts(&candidates(&q("src/a"))),
            ["src/app.rs", "src/args.rs"]
        );
        assert_eq!(
            texts(&candidates(&q("src/"))),
            ["src/app.rs", "src/args.rs", "src/ui/"]
        );
        assert_eq!(texts(&candidates(&q("./src/u"))), ["./src/ui/"]);
        assert_eq!(texts(&candidates(&q("~/src/u"))), ["~/src/ui/"]);
        assert_eq!(candidates(&q(&abs)).len(), 2);
        assert!(candidates(&q("~inconnu")).is_empty());
        // Sans dossier courant connu : rien de relatif.
        let q = Query {
            prefix: "src/a".into(),
            ..Query::default()
        };
        assert!(candidates(&q).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn commandes_du_path() {
        use std::os::unix::fs::PermissionsExt;
        let d = Dir::new("path");
        for name in ["git", "gitk", "git-lfs", "gimp"] {
            d.file(name);
            std::fs::set_permissions(d.0.join(name), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        // Pas exécutable : pas une commande.
        d.file("gitignore");
        let q = Query {
            prefix: "git".into(),
            command: true,
            path: vec![d.0.clone(), d.0.clone()],
            words: vec!["github".into(), "gitk".into()],
            ..Query::default()
        };
        let items = candidates(&q);
        // « git » est déjà tapé ; les commandes, celle qu'on voit à l'écran
        // en tête, puis les mots affichés.
        assert_eq!(texts(&items), ["gitk", "git-lfs", "github"]);
        let recent = Query {
            words: vec!["git-lfs".into()],
            ..q.clone()
        };
        assert_eq!(texts(&candidates(&recent)), ["git-lfs", "gitk"]);
        assert_eq!(items[0].kind, Kind::Command);
        assert_eq!(items[2].kind, Kind::Word);
        // Hors position de commande : pas de commandes.
        let q = Query {
            command: false,
            ..q
        };
        assert_eq!(texts(&candidates(&q)), ["github", "gitk"]);
    }

    #[test]
    fn mots_et_chemins_sans_doublon() {
        let d = Dir::new("doublon");
        d.dir("feature");
        let q = Query {
            prefix: "fea".into(),
            cwd: Some(d.0.clone()),
            words: vec!["feature".into(), "feature/login".into()],
            ..Query::default()
        };
        assert_eq!(texts(&candidates(&q)), ["feature/", "feature/login"]);
    }

    #[test]
    fn octets_d_une_proposition() {
        let item = |text: &str, kind| Item {
            text: text.into(),
            kind,
        };
        assert_eq!(insertion("sr", &item("src/", Kind::Dir)), b"c/");
        assert_eq!(insertion("gi", &item("git", Kind::Command)), b"t ");
        assert_eq!(insertion("ap", &item("app.rs", Kind::File)), b"p.rs ");
        assert_eq!(
            insertion("fea", &item("feature/login", Kind::Word)),
            b"ture/login"
        );
        // Casse différente : le mot est effacé puis retapé.
        assert_eq!(
            insertion("été", &item("Été.txt", Kind::File)),
            "\x7f\x7f\x7fÉté.txt ".as_bytes()
        );
        assert_eq!(replacement("", "mot"), b"mot");
    }

    #[test]
    fn frappe_ou_autre_touche() {
        assert!(is_typing(b"a"));
        assert!(is_typing("é".as_bytes()));
        assert!(is_typing(b"\x7f"));
        assert!(!is_typing(b"\r"));
        assert!(!is_typing(b"\x1b[A"));
        assert!(!is_typing(b"\x03"));
        assert!(!is_typing(b"\x1b[200~texte\x1b[201~"));
        assert!(!is_typing(b""));
    }
}
