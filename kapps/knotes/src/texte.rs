//! Mise en forme Markdown et compteurs, sur des chaînes.

/// Entoure d'une marque (`**`, `*`, `` ` ``), ou la retire si elle y est.
pub fn entourer(selection: &str, marque: &str) -> String {
    let double = format!("{marque}{marque}");
    let nu = selection
        .strip_prefix(marque)
        .and_then(|s| s.strip_suffix(marque))
        // `**gras**` n'est pas de l'italique qu'on retire.
        .filter(|s| {
            selection.len() >= double.len()
                && !(marque.len() == 1 && s.starts_with(marque) && s.ends_with(marque))
        });
    match nu {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => format!("{marque}{selection}{marque}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefixe {
    Titre,
    Liste,
    Case,
    Citation,
}

/// Retrait, puis marque de début de ligne, puis reste.
pub fn decouper(ligne: &str) -> (&str, &str, &str) {
    let retrait = ligne.len() - ligne.trim_start_matches([' ', '\t']).len();
    let (r, l) = ligne.split_at(retrait);
    let n = ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ ", "> "]
        .iter()
        .find(|m| l.starts_with(**m))
        .map(|m| m.len())
        .or_else(|| {
            let d = l.bytes().take_while(|c| *c == b'#').count();
            ((1..=6).contains(&d) && l[d..].starts_with(' ')).then_some(d + 1)
        })
        .or_else(|| {
            let d = l.bytes().take_while(u8::is_ascii_digit).count();
            ((1..=9).contains(&d) && l[d..].starts_with(". ")).then_some(d + 2)
        })
        .unwrap_or(0);
    (r, &l[..n], &l[n..])
}

/// Pose ou retire une marque de début sur des lignes entières. Le titre
/// passe de `#` à `##`, `###`, puis rien.
pub fn prefixer(lignes: &[&str], p: Prefixe) -> Vec<String> {
    let marque = match p {
        Prefixe::Titre => {
            let premiere = lignes.first().map_or("", |l| decouper(l).1);
            match premiere {
                "# " => "## ",
                "## " => "### ",
                "### " => "",
                _ => "# ",
            }
        }
        Prefixe::Liste => "- ",
        Prefixe::Case => "- [ ] ",
        Prefixe::Citation => "> ",
    };
    let est = |m: &str| match p {
        Prefixe::Titre => false,
        Prefixe::Case => m.starts_with("- ["),
        _ => m == marque,
    };
    let mut pleines = lignes.iter().filter(|l| !l.trim().is_empty()).peekable();
    let retirer = pleines.peek().is_some() && pleines.all(|l| est(decouper(l).1));
    let seule = lignes.len() == 1;
    lignes
        .iter()
        .map(|l| {
            let (r, _, reste) = decouper(l);
            if l.trim().is_empty() && !seule {
                (*l).to_string()
            } else if retirer {
                format!("{r}{reste}")
            } else {
                format!("{r}{marque}{reste}")
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entree {
    /// Un retour à la ligne ordinaire.
    Simple,
    /// La liste continue : début de la ligne suivante.
    Suite(String),
    /// Élément vide : la liste s'arrête, la ligne se vide.
    Fin,
}

/// Ce que fait Entrée dans une ligne de Markdown, le curseur à la colonne
/// `colonne` (octets).
pub fn entree(ligne: &str, colonne: usize) -> Entree {
    let (r, m, reste) = decouper(ligne);
    if m.is_empty() || m.starts_with('#') || colonne < r.len() + m.len() {
        return Entree::Simple;
    }
    if reste.trim().is_empty() {
        return Entree::Fin;
    }
    let suivant = if m.starts_with("- [") {
        "- [ ] ".to_string()
    } else if let Some(n) = m.strip_suffix(". ").and_then(|n| n.parse::<u64>().ok()) {
        format!("{}. ", n + 1)
    } else {
        m.to_string()
    };
    Entree::Suite(format!("{r}{suivant}"))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compte {
    pub mots: usize,
    pub caracteres: usize,
}

/// Mots et caractères (fins de ligne non comptées).
pub fn compter(texte: &str) -> Compte {
    Compte {
        mots: texte
            .split_whitespace()
            .filter(|m| m.contains(char::is_alphanumeric))
            .count(),
        caracteres: texte.chars().filter(|c| !matches!(c, '\n' | '\r')).count(),
    }
}

/// Lien qu'on accepte d'ouvrir depuis une note : le web et le courrier. Ni
/// `file:`, ni un autre programme.
pub fn lien_sur(url: &str) -> bool {
    let u = url.trim();
    !u.chars().any(|c| c.is_control() || c.is_whitespace())
        && u.split_once(':').is_some_and(|(s, reste)| {
            matches!(s.to_ascii_lowercase().as_str(), "http" | "https" | "mailto")
                && !reste.is_empty()
        })
}

/// Toutes les fins de ligne sont des CRLF (fichier venu de Windows).
pub fn en_crlf(texte: &str) -> bool {
    let lf = texte.matches('\n').count();
    lf > 0 && texte.matches("\r\n").count() == lf
}

/// Remet des CRLF partout : l'éditeur ajoute des LF.
pub fn vers_crlf(texte: &str) -> String {
    texte.replace("\r\n", "\n").replace('\n', "\r\n")
}
