//! Coloration syntaxique ligne à ligne : JSON, YAML, XML, INI, TOML (NOTE.5).
//!
//! L'éditeur colore une ligne à la fois ; ce qui court sur plusieurs lignes
//! (commentaire XML, bloc YAML `|`, chaîne TOML `"""`) passe dans l'[`Etat`]
//! que la ligne laisse à la suivante. Les étendues rendues sont en octets, et
//! tombent toujours sur des limites de caractères : on ne coupe que sur des
//! caractères ASCII.

use std::ops::Range;
use std::path::Path;

/// Langage d'un fichier, d'après son nom.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Langage {
    #[default]
    Texte,
    Markdown,
    Json,
    Yaml,
    Xml,
    Ini,
    Toml,
}

impl Langage {
    pub fn du_chemin(p: &Path) -> Langage {
        let nom = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        // Fichiers connus par leur nom entier.
        match nom.as_str() {
            ".gitconfig" | ".editorconfig" | ".npmrc" | ".gitmodules" => return Langage::Ini,
            "cargo.lock" | "pipfile" | "poetry.lock" => return Langage::Toml,
            ".clang-format" | ".yamllint" => return Langage::Yaml,
            _ => {}
        }
        // `x.json.bak`, `x.json.avant-cle`, `x.yml~` : un suffixe inconnu
        // laisse parler l'extension d'avant.
        // Extensions, de la dernière à la première ; le début du nom n'en
        // est pas une (`.bashrc`, `json.bak`).
        let exts: Vec<&str> = nom
            .trim_end_matches('~')
            .split('.')
            .skip(1)
            .filter(|e| !e.is_empty())
            .collect();
        let mut l = Langage::Texte;
        for (i, ext) in exts.iter().rev().take(3).enumerate() {
            l = Self::de_l_extension(ext);
            // `.txt` dit « texte » ; un suffixe inconnu ne dit rien.
            if l != Langage::Texte || (i == 0 && matches!(*ext, "txt" | "text")) {
                break;
            }
        }
        l
    }

    fn de_l_extension(ext: &str) -> Langage {
        match ext {
            "md" | "markdown" | "mdown" | "mkd" => Langage::Markdown,
            "json" | "jsonc" | "jsonl" | "ndjson" | "geojson" | "webmanifest" | "har" => {
                Langage::Json
            }
            "yaml" | "yml" => Langage::Yaml,
            "xml" | "xsd" | "xsl" | "xslt" | "svg" | "plist" | "rss" | "atom" | "xhtml" | "kml"
            | "gpx" | "glade" | "ui" | "csproj" | "fsproj" | "vcxproj" | "nuspec" | "xaml" => {
                Langage::Xml
            }
            "ini" | "cfg" | "conf" | "desktop" | "service" | "socket" | "timer" | "mount"
            | "target" | "path" | "slice" | "network" | "netdev" | "link" | "properties"
            | "inf" | "reg" => Langage::Ini,
            "toml" => Langage::Toml,
            _ => Langage::Texte,
        }
    }

    /// Nom montré dans la tête de la note.
    pub fn nom(self) -> &'static str {
        match self {
            Langage::Texte => "Texte",
            Langage::Markdown => "Markdown",
            Langage::Json => "JSON",
            Langage::Yaml => "YAML",
            Langage::Xml => "XML",
            Langage::Ini => "INI",
            Langage::Toml => "TOML",
        }
    }

    /// Un format de données : il se lit en chasse fixe, et se colore ici.
    pub fn structure(self) -> bool {
        !matches!(self, Langage::Texte | Langage::Markdown)
    }
}

/// Ce qu'une étendue est.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jeton {
    Cle,
    Chaine,
    Nombre,
    /// `true`, `false`, `null`, une entité XML.
    Mot,
    Commentaire,
    Balise,
    Attribut,
    /// `[section]` d'INI ou de TOML.
    Section,
    /// `---`, tiret de liste, indicateur de bloc YAML.
    Marque,
}

/// Ce qu'une ligne laisse à la suivante.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Etat {
    #[default]
    Rien,
    /// Dans un bloc de code Markdown (géré par l'éditeur).
    CodeMarkdown,
    CommentaireXml,
    Cdata,
    /// Entre `<nom` et `>` : les attributs continuent.
    BaliseXml,
    /// Bloc YAML `|` ou `>` : les lignes plus en retrait que celle-ci.
    BlocYaml(usize),
    /// Chaîne TOML sur plusieurs lignes : `"""` (vrai) ou `'''`.
    ChaineToml(bool),
}

pub type Sortie = Vec<(Range<usize>, Jeton)>;

/// Colore une ligne ; rend l'état laissé à la suivante.
pub fn ligne(langage: Langage, etat: Etat, s: &str, out: &mut Sortie) -> Etat {
    match langage {
        Langage::Json => {
            valeurs(s, 0, s.len(), &JSON, out);
            Etat::Rien
        }
        Langage::Yaml => yaml(etat, s, out),
        Langage::Xml => xml(etat, s, out),
        Langage::Ini => {
            ini(s, out);
            Etat::Rien
        }
        Langage::Toml => toml(etat, s, out),
        Langage::Texte | Langage::Markdown => etat,
    }
}

// ---- Valeurs : chaînes, nombres, mots, clés ----

struct Regles {
    /// Ce qui suit une clé : `:` (JSON, YAML) ou `=` (TOML).
    cle: u8,
    /// `#` ouvre un commentaire.
    diese: bool,
    /// `//` ouvre un commentaire (JSONC).
    barres: bool,
    /// `'…'` est une chaîne.
    simples: bool,
    /// `"""` et `'''` (TOML).
    triples: bool,
}

const JSON: Regles = Regles {
    cle: b':',
    diese: false,
    barres: true,
    simples: false,
    triples: false,
};
const FLUX_YAML: Regles = Regles {
    cle: b':',
    diese: true,
    barres: false,
    simples: true,
    triples: false,
};
const TOML: Regles = Regles {
    cle: b'=',
    diese: true,
    barres: false,
    simples: true,
    triples: true,
};

/// Fin d'une chaîne ouverte en `i` : l'octet après le guillemet fermant, ou
/// la fin de la ligne.
fn fin_chaine(b: &[u8], i: usize, q: u8, echappe: bool) -> usize {
    let mut j = i + 1;
    while j < b.len() {
        if echappe && b[j] == b'\\' {
            j += 2;
            continue;
        }
        if b[j] == q {
            return j + 1;
        }
        j += 1;
    }
    b.len()
}

/// Suivi d'espaces, l'octet est-il `c` ?
fn suivi_de(b: &[u8], mut j: usize, c: u8) -> bool {
    while j < b.len() && matches!(b[j], b' ' | b'\t') {
        j += 1;
    }
    b.get(j) == Some(&c)
}

fn mot_ou_nombre(b: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < b.len()
        && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'_' | b'-' | b'.' | b'+' | b':'))
    {
        // `a:b` en YAML de flux : le `:` suivi d'une espace finit la clé.
        if b[j] == b':' && b.get(j + 1).is_none_or(|c| matches!(c, b' ' | b'\t')) {
            break;
        }
        j += 1;
    }
    j.max(i + 1)
}

fn est_mot(m: &str) -> bool {
    matches!(
        m,
        "true" | "false" | "null" | "True" | "False" | "TRUE" | "FALSE" | "inf" | "nan"
    )
}

fn est_nombre(m: &str) -> bool {
    let m = m.strip_prefix(['-', '+']).unwrap_or(m);
    m.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

/// Chaînes, nombres, mots et clés de `s[debut..fin]` ; une chaîne TOML
/// laissée ouverte rend son état.
fn valeurs(s: &str, debut: usize, fin: usize, r: &Regles, out: &mut Sortie) -> Etat {
    let b = &s.as_bytes()[..fin];
    let mut i = debut;
    while i < b.len() {
        let c = b[i];
        if r.triples && (b[i..].starts_with(b"\"\"\"") || b[i..].starts_with(b"'''")) {
            let delim = &b[i..i + 3];
            match s[i + 3..fin].find(std::str::from_utf8(delim).unwrap_or("\"\"\"")) {
                Some(n) => {
                    out.push((i..i + 3 + n + 3, Jeton::Chaine));
                    i += 3 + n + 3;
                }
                None => {
                    out.push((i..fin, Jeton::Chaine));
                    return Etat::ChaineToml(c == b'"');
                }
            }
        } else if c == b'"' || (r.simples && c == b'\'') {
            let j = fin_chaine(b, i, c, c == b'"');
            let jeton = if suivi_de(b, j, r.cle) {
                Jeton::Cle
            } else {
                Jeton::Chaine
            };
            out.push((i..j, jeton));
            i = j;
        } else if (r.diese && c == b'#') || (r.barres && b[i..].starts_with(b"//")) {
            out.push((i..fin, Jeton::Commentaire));
            break;
        } else if c.is_ascii_alphanumeric()
            || ((c == b'-' || c == b'+') && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let j = mot_ou_nombre(b, i);
            let m = &s[i..j];
            let jeton = if suivi_de(b, j, r.cle) && c.is_ascii_alphabetic() {
                Some(Jeton::Cle)
            } else if est_mot(m) {
                Some(Jeton::Mot)
            } else if est_nombre(m) {
                Some(Jeton::Nombre)
            } else {
                None
            };
            if let Some(g) = jeton {
                out.push((i..j, g));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    Etat::Rien
}

// ---- YAML ----

fn yaml(etat: Etat, s: &str, out: &mut Sortie) -> Etat {
    let b = s.as_bytes();
    let retrait = b.iter().take_while(|c| **c == b' ').count();
    if let Etat::BlocYaml(n) = etat
        && (s.trim().is_empty() || retrait > n)
    {
        if retrait < s.len() {
            out.push((retrait..s.len(), Jeton::Chaine));
        }
        return etat;
    }
    let t = &s[retrait..];
    if t.starts_with('#') {
        out.push((retrait..s.len(), Jeton::Commentaire));
        return Etat::Rien;
    }
    if retrait == 0
        && (t.starts_with("---") || t.starts_with("..."))
        && t[3..].chars().next().is_none_or(char::is_whitespace)
    {
        out.push((0..3, Jeton::Marque));
        return Etat::Rien;
    }
    let mut i = retrait;
    // Tirets de liste, éventuellement imbriqués : `- - a`.
    while i < b.len() && b[i] == b'-' && b.get(i + 1).is_none_or(|c| *c == b' ') {
        out.push((i..i + 1, Jeton::Marque));
        i += 1;
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
    }
    let colonne = i;
    // Ancre ou étiquette posée sur ce qui suit : `&base cle: v`, `!!map`.
    while i < b.len()
        && matches!(b[i], b'&' | b'!')
        && let Some(n) = s[i..].find(' ')
    {
        out.push((i..i + n, Jeton::Attribut));
        i += n;
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
    }
    if let Some(k) = cle_yaml(s, i) {
        out.push((i..k, Jeton::Cle));
        i = k + 1;
    }
    while i < b.len() && matches!(b[i], b' ' | b'\t') {
        i += 1;
    }
    if i >= b.len() {
        return Etat::Rien;
    }
    // Fin de la valeur : un ` #` hors guillemets ouvre un commentaire.
    let fin = commentaire_yaml(b, i).unwrap_or(b.len());
    if fin < b.len() {
        out.push((fin..b.len(), Jeton::Commentaire));
    }
    let v = s[i..fin].trim_end();
    let vfin = i + v.len();
    if v.is_empty() {
        return Etat::Rien;
    }
    match b[i] {
        b'|' | b'>'
            if v[1..]
                .bytes()
                .all(|c| matches!(c, b'+' | b'-') || c.is_ascii_digit()) =>
        {
            out.push((i..vfin, Jeton::Marque));
            return Etat::BlocYaml(if colonne > retrait {
                colonne - 1
            } else {
                retrait
            });
        }
        b'"' | b'\'' => {
            let j = fin_chaine(b, i, b[i], b[i] == b'"');
            out.push((i..j, Jeton::Chaine));
        }
        b'[' | b'{' => {
            valeurs(s, i, vfin, &FLUX_YAML, out);
        }
        b'&' | b'*' | b'!' => {
            let j = s[i..vfin].find(' ').map_or(vfin, |n| i + n);
            out.push((i..j, Jeton::Attribut));
        }
        _ => {
            let jeton = if matches!(
                v.to_ascii_lowercase().as_str(),
                "true"
                    | "false"
                    | "null"
                    | "~"
                    | "yes"
                    | "no"
                    | "on"
                    | "off"
                    | ".inf"
                    | "-.inf"
                    | ".nan"
            ) {
                Some(Jeton::Mot)
            } else if est_nombre(v) && !v.contains(' ') {
                Some(Jeton::Nombre)
            } else {
                None
            };
            if let Some(g) = jeton {
                out.push((i..vfin, g));
            }
        }
    }
    Etat::Rien
}

/// Fin de la clé YAML qui commence en `i` (position du `:`).
fn cle_yaml(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let c = *b.get(i)?;
    if c == b'"' || c == b'\'' {
        let j = fin_chaine(b, i, c, c == b'"');
        return (b.get(j) == Some(&b':') && b.get(j + 1).is_none_or(|c| matches!(c, b' ' | b'\t')))
            .then_some(j);
    }
    if matches!(
        c,
        b'[' | b'{' | b'|' | b'>' | b'#' | b'&' | b'*' | b'!' | b'%' | b'@' | b'`'
    ) {
        return None;
    }
    let mut j = i;
    while j < b.len() {
        if b[j] == b':' && b.get(j + 1).is_none_or(|c| matches!(c, b' ' | b'\t')) {
            return (j > i).then_some(j);
        }
        if b[j] == b'#' && j > i && b[j - 1] == b' ' {
            return None;
        }
        j += 1;
    }
    None
}

fn commentaire_yaml(b: &[u8], debut: usize) -> Option<usize> {
    let mut q: Option<u8> = None;
    for j in debut..b.len() {
        match (q, b[j]) {
            (None, b'"' | b'\'')
                if j == debut || b[j - 1] == b' ' || b[j - 1] == b'[' || b[j - 1] == b',' =>
            {
                q = Some(b[j]);
            }
            (Some(x), c) if c == x => q = None,
            (None, b'#') if j == debut || matches!(b[j - 1], b' ' | b'\t') => return Some(j),
            _ => {}
        }
    }
    None
}

// ---- XML ----

fn xml(mut etat: Etat, s: &str, out: &mut Sortie) -> Etat {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match etat {
            Etat::CommentaireXml | Etat::Cdata => {
                let (fin, jeton) = if etat == Etat::Cdata {
                    ("]]>", Jeton::Chaine)
                } else {
                    ("-->", Jeton::Commentaire)
                };
                match s[i..].find(fin) {
                    Some(n) => {
                        let j = i + n + 3;
                        out.push((i..j, jeton));
                        i = j;
                        etat = Etat::Rien;
                    }
                    None => {
                        out.push((i..b.len(), jeton));
                        return etat;
                    }
                }
            }
            Etat::BaliseXml => {
                let c = b[i];
                if c == b'>' {
                    out.push((i..i + 1, Jeton::Balise));
                    i += 1;
                    etat = Etat::Rien;
                } else if (c == b'/' || c == b'?') && b.get(i + 1) == Some(&b'>') {
                    out.push((i..i + 2, Jeton::Balise));
                    i += 2;
                    etat = Etat::Rien;
                } else if c == b'"' || c == b'\'' {
                    let j = fin_chaine(b, i, c, false);
                    out.push((i..j, Jeton::Chaine));
                    i = j;
                } else if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
                    let j = nom_xml(b, i);
                    out.push((i..j, Jeton::Attribut));
                    i = j;
                } else {
                    i += 1;
                }
            }
            _ => {
                let Some(n) = s[i..].find(['<', '&']) else {
                    break;
                };
                i += n;
                if b[i] == b'&' {
                    let j = s[i..]
                        .find(';')
                        .filter(|n| *n < 12)
                        .map_or(i + 1, |n| i + n + 1);
                    if j > i + 1 {
                        out.push((i..j, Jeton::Mot));
                    }
                    i = j;
                } else if s[i..].starts_with("<!--") {
                    etat = Etat::CommentaireXml;
                } else if s[i..].starts_with("<![CDATA[") {
                    out.push((i..i + 9, Jeton::Balise));
                    i += 9;
                    etat = Etat::Cdata;
                } else {
                    let mut j = i + 1;
                    if matches!(b.get(j), Some(b'/' | b'?' | b'!')) {
                        j += 1;
                    }
                    let j = nom_xml(b, j);
                    out.push((i..j, Jeton::Balise));
                    i = j;
                    etat = Etat::BaliseXml;
                }
            }
        }
    }
    etat
}

fn nom_xml(b: &[u8], mut j: usize) -> usize {
    while j < b.len()
        && (b[j].is_ascii_alphanumeric()
            || matches!(b[j], b'_' | b'-' | b'.' | b':')
            || b[j] >= 0x80)
    {
        j += 1;
    }
    j
}

// ---- INI ----

fn ini(s: &str, out: &mut Sortie) {
    let retrait = s.len() - s.trim_start().len();
    let t = &s[retrait..];
    if t.starts_with(';') || t.starts_with('#') {
        out.push((retrait..s.len(), Jeton::Commentaire));
        return;
    }
    if t.starts_with('[') {
        let fin = t.rfind(']').map_or(s.len(), |n| retrait + n + 1);
        out.push((retrait..fin, Jeton::Section));
        return;
    }
    let Some(eg) = t.find(['=', ':']) else {
        return;
    };
    let cle = t[..eg].trim_end();
    if !cle.is_empty() {
        out.push((retrait..retrait + cle.len(), Jeton::Cle));
    }
    let debut = retrait + eg + 1;
    let v = s[debut..].trim();
    if v.is_empty() {
        return;
    }
    let vdebut = debut + (s[debut..].len() - s[debut..].trim_start().len());
    let vfin = vdebut + v.len();
    let jeton = if v.starts_with('"') || v.starts_with('\'') {
        Some(Jeton::Chaine)
    } else if matches!(
        v.to_ascii_lowercase().as_str(),
        "true" | "false" | "yes" | "no" | "on" | "off"
    ) {
        Some(Jeton::Mot)
    } else if est_nombre(v)
        && v.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+' | b'_'))
    {
        Some(Jeton::Nombre)
    } else {
        None
    };
    if let Some(g) = jeton {
        out.push((vdebut..vfin, g));
    }
}

// ---- TOML ----

fn toml(etat: Etat, s: &str, out: &mut Sortie) -> Etat {
    if let Etat::ChaineToml(double) = etat {
        let delim = if double { "\"\"\"" } else { "'''" };
        let Some(n) = s.find(delim) else {
            out.push((0..s.len(), Jeton::Chaine));
            return etat;
        };
        out.push((0..n + 3, Jeton::Chaine));
        return valeurs(s, n + 3, s.len(), &TOML, out);
    }
    let retrait = s.len() - s.trim_start().len();
    let t = &s[retrait..];
    if t.starts_with('#') {
        out.push((retrait..s.len(), Jeton::Commentaire));
        return Etat::Rien;
    }
    if t.starts_with('[') {
        let n = if t.starts_with("[[") { "]]" } else { "]" };
        let fin = t.find(n).map_or(s.len(), |k| retrait + k + n.len());
        out.push((retrait..fin, Jeton::Section));
        return valeurs(s, fin, s.len(), &TOML, out);
    }
    // Clé, pointée ou entre guillemets, jusqu'au `=` hors guillemets.
    let b = s.as_bytes();
    let mut j = retrait;
    let mut q = None;
    while j < b.len() {
        match (q, b[j]) {
            (None, b'"' | b'\'') => q = Some(b[j]),
            (Some(x), c) if c == x => q = None,
            (None, b'=') => break,
            (None, b'#') => break,
            _ => {}
        }
        j += 1;
    }
    let debut = if j < b.len() && b[j] == b'=' {
        let cle = s[retrait..j].trim_end();
        if !cle.is_empty() {
            out.push((retrait..retrait + cle.len(), Jeton::Cle));
        }
        j + 1
    } else {
        retrait
    };
    valeurs(s, debut, s.len(), &TOML, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les étendues d'une suite de lignes, en texte.
    fn c(l: Langage, lignes: &[&str]) -> Vec<Vec<(String, Jeton)>> {
        let mut etat = Etat::Rien;
        lignes
            .iter()
            .map(|s| {
                let mut out = Vec::new();
                etat = ligne(l, etat, s, &mut out);
                out.into_iter()
                    .map(|(r, g)| (s[r].to_string(), g))
                    .collect()
            })
            .collect()
    }

    fn v(p: &[(&str, Jeton)]) -> Vec<(String, Jeton)> {
        p.iter().map(|(s, g)| (s.to_string(), *g)).collect()
    }

    use Jeton::*;

    #[test]
    fn langage_d_apres_le_nom() {
        let l = |s: &str| Langage::du_chemin(Path::new(s));
        assert_eq!(l("/a/b.YML"), Langage::Yaml);
        assert_eq!(l("x.json"), Langage::Json);
        assert_eq!(l("a.svg"), Langage::Xml);
        assert_eq!(l("hyprdesk.service"), Langage::Ini);
        assert_eq!(l("Cargo.toml"), Langage::Toml);
        assert_eq!(l("Cargo.lock"), Langage::Toml);
        assert_eq!(l("/home/x/.gitconfig"), Langage::Ini);
        assert_eq!(l("notes.md"), Langage::Markdown);
        assert_eq!(l("a.txt"), Langage::Texte);
        assert_eq!(l("config"), Langage::Texte);
        // Copies de sauvegarde : l'extension d'avant le suffixe.
        assert_eq!(l("credentials.json.avant-cle"), Langage::Json);
        assert_eq!(l("a.yml.bak"), Langage::Yaml);
        assert_eq!(l("a.toml~"), Langage::Toml);
        assert_eq!(l("compose.yaml.j2"), Langage::Yaml);
        assert_eq!(l("a.json.txt"), Langage::Texte);
        assert_eq!(l("json.bak"), Langage::Texte);
        assert_eq!(l(".bashrc"), Langage::Texte);
        assert!(Langage::Yaml.structure() && !Langage::Markdown.structure());
    }

    #[test]
    fn json() {
        let r = c(
            Langage::Json,
            &[r#"  "nom": "é\"t", "n": -1.5e3, "ok": true, "x": null // fin"#],
        );
        assert_eq!(
            r[0],
            v(&[
                ("\"nom\"", Cle),
                ("\"é\\\"t\"", Chaine),
                ("\"n\"", Cle),
                ("-1.5e3", Nombre),
                ("\"ok\"", Cle),
                ("true", Mot),
                ("\"x\"", Cle),
                ("null", Mot),
                ("// fin", Commentaire),
            ])
        );
        // Chaîne non fermée : jusqu'à la fin, sans paniquer.
        assert_eq!(c(Langage::Json, &["[\"abc"])[0], v(&[("\"abc", Chaine)]));
    }

    #[test]
    fn yaml() {
        let r = c(
            Langage::Yaml,
            &[
                "---",
                "# titre",
                "nom: hyprdesk # commentaire",
                "version: 0.5",
                "liste:",
                "  - a: \"b\"",
                "  - vrai: yes",
                "  - [1, 'x', true]",
                "url: http://a:b",
                "texte: |",
                "  ligne: pas une clé",
                "",
                "  # pas un commentaire",
                "suite: &ancre ~",
                "- &base cle: \"v\"",
            ],
        );
        assert_eq!(r[0], v(&[("---", Marque)]));
        assert_eq!(r[1], v(&[("# titre", Commentaire)]));
        assert_eq!(r[2], v(&[("nom", Cle), ("# commentaire", Commentaire)]));
        assert_eq!(r[3], v(&[("version", Cle), ("0.5", Nombre)]));
        assert_eq!(r[5], v(&[("-", Marque), ("a", Cle), ("\"b\"", Chaine)]));
        assert_eq!(r[6], v(&[("-", Marque), ("vrai", Cle), ("yes", Mot)]));
        assert_eq!(
            r[7],
            v(&[("-", Marque), ("1", Nombre), ("'x'", Chaine), ("true", Mot)])
        );
        assert_eq!(r[8], v(&[("url", Cle)]));
        assert_eq!(r[9], v(&[("texte", Cle), ("|", Marque)]));
        assert_eq!(r[10], v(&[("ligne: pas une clé", Chaine)]));
        assert_eq!(r[11], v(&[]));
        assert_eq!(r[12], v(&[("# pas un commentaire", Chaine)]));
        assert_eq!(r[13], v(&[("suite", Cle), ("&ancre", Attribut)]));
        assert_eq!(
            r[14],
            v(&[
                ("-", Marque),
                ("&base", Attribut),
                ("cle", Cle),
                ("\"v\"", Chaine)
            ])
        );
    }

    #[test]
    fn xml() {
        let r = c(
            Langage::Xml,
            &[
                "<?xml version=\"1.0\"?>",
                "<a x='1' é=\"2\">texte &amp; <b/></a>",
                "<!-- un",
                "deux --> <c",
                "  y=\"3\">",
                "<![CDATA[ <pas> ]]>",
            ],
        );
        assert_eq!(
            r[0],
            v(&[
                ("<?xml", Balise),
                ("version", Attribut),
                ("\"1.0\"", Chaine),
                ("?>", Balise)
            ])
        );
        assert_eq!(
            r[1],
            v(&[
                ("<a", Balise),
                ("x", Attribut),
                ("'1'", Chaine),
                ("é", Attribut),
                ("\"2\"", Chaine),
                (">", Balise),
                ("&amp;", Mot),
                ("<b", Balise),
                ("/>", Balise),
                ("</a", Balise),
                (">", Balise),
            ])
        );
        assert_eq!(r[2], v(&[("<!-- un", Commentaire)]));
        assert_eq!(r[3], v(&[("deux -->", Commentaire), ("<c", Balise)]));
        assert_eq!(
            r[4],
            v(&[("y", Attribut), ("\"3\"", Chaine), (">", Balise)])
        );
        assert_eq!(r[5], v(&[("<![CDATA[", Balise), (" <pas> ]]>", Chaine)]));
    }

    #[test]
    fn ini() {
        let r = c(
            Langage::Ini,
            &[
                "[Desktop Entry]",
                "; note",
                "Name = HyprNote",
                "Terminal=false",
                "n: 12",
                "Exec=a=b",
            ],
        );
        assert_eq!(r[0], v(&[("[Desktop Entry]", Section)]));
        assert_eq!(r[1], v(&[("; note", Commentaire)]));
        assert_eq!(r[2], v(&[("Name", Cle)]));
        assert_eq!(r[3], v(&[("Terminal", Cle), ("false", Mot)]));
        assert_eq!(r[4], v(&[("n", Cle), ("12", Nombre)]));
        assert_eq!(r[5], v(&[("Exec", Cle)]));
    }

    #[test]
    fn toml() {
        let r = c(
            Langage::Toml,
            &[
                "[package]",
                "name = \"hyprdesk\" # nom",
                "a.b = { x = 1_000, y = 'z' }",
                "date = 1979-05-27T07:32:00Z",
                "doc = \"\"\"",
                "# pas un commentaire",
                "fin\"\"\" # c",
                "[[bin]]",
            ],
        );
        assert_eq!(r[0], v(&[("[package]", Section)]));
        assert_eq!(
            r[1],
            v(&[
                ("name", Cle),
                ("\"hyprdesk\"", Chaine),
                ("# nom", Commentaire)
            ])
        );
        assert_eq!(
            r[2],
            v(&[
                ("a.b", Cle),
                ("x", Cle),
                ("1_000", Nombre),
                ("y", Cle),
                ("'z'", Chaine)
            ])
        );
        assert_eq!(r[3], v(&[("date", Cle), ("1979-05-27T07:32:00Z", Nombre)]));
        assert_eq!(r[4], v(&[("doc", Cle), ("\"\"\"", Chaine)]));
        assert_eq!(r[5], v(&[("# pas un commentaire", Chaine)]));
        assert_eq!(r[6], v(&[("fin\"\"\"", Chaine), ("# c", Commentaire)]));
        assert_eq!(r[7], v(&[("[[bin]]", Section)]));
    }

    #[test]
    fn jamais_de_coupure_dans_un_caractere() {
        let lignes = ["é: «ü» # ç", "<é a=ü>ö&é;</é>", "[ç] = 'ï'", "\"ü\": ü"];
        for l in [
            Langage::Json,
            Langage::Yaml,
            Langage::Xml,
            Langage::Ini,
            Langage::Toml,
        ] {
            for s in lignes {
                let mut out = Vec::new();
                ligne(l, Etat::Rien, s, &mut out);
                for (r, _) in out {
                    assert!(
                        s.is_char_boundary(r.start) && s.is_char_boundary(r.end),
                        "{l:?} {s}"
                    );
                }
            }
        }
    }
}
