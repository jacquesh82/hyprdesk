//! Chemin de ce qui est sous le curseur (NOTE.25, MLG-729) : chemin JSON
//! (`$.a.b[0]`) pour JSON et YAML, XPath (`/a/b[2]/@c`) pour XML.
//!
//! Lecture tolérante, sans arbre complet pour JSON et YAML : un document en
//! cours d'écriture donne le chemin de ce qui précède le curseur.

/// Un pas de chemin JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pas {
    Cle(String),
    Rang(usize),
}

/// Écrit un chemin JSON : `$`, `.cle` pour un identifiant, `['cle']`
/// sinon, `[n]` pour un rang.
pub fn chemin_json(pas: &[Pas]) -> String {
    let mut s = String::from("$");
    for p in pas {
        match p {
            Pas::Rang(n) => s.push_str(&format!("[{n}]")),
            Pas::Cle(k) if identifiant(k) => {
                s.push('.');
                s.push_str(k);
            }
            Pas::Cle(k) => {
                s.push_str("['");
                for c in k.chars() {
                    if c == '\'' || c == '\\' {
                        s.push('\\');
                    }
                    s.push(c);
                }
                s.push_str("']");
            }
        }
    }
    s
}

fn identifiant(k: &str) -> bool {
    let mut c = k.chars();
    c.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

// ---- JSON ----

enum Cadre {
    /// Objet : la clé en cours, et si l'on attend encore une clé.
    Objet {
        cle: Option<String>,
        attend: bool,
    },
    Tableau(usize),
}

/// Chemin JSON du point `pos` (octet) de `texte`. Les commentaires `//` et
/// `/* */` (JSONC) sont sautés.
pub fn json(texte: &str, pos: usize) -> Vec<Pas> {
    let b = texte.as_bytes();
    let mut pile: Vec<Cadre> = Vec::new();
    let mut i = 0;
    while i < b.len() && i < pos {
        match b[i] {
            b'{' => pile.push(Cadre::Objet {
                cle: None,
                attend: true,
            }),
            b'[' => pile.push(Cadre::Tableau(0)),
            b'}' | b']' => {
                pile.pop();
            }
            b',' => match pile.last_mut() {
                Some(Cadre::Tableau(n)) => *n += 1,
                Some(Cadre::Objet { cle, attend }) => {
                    *cle = None;
                    *attend = true;
                }
                None => {}
            },
            b':' => {
                if let Some(Cadre::Objet { attend, .. }) = pile.last_mut() {
                    *attend = false;
                }
            }
            b'"' => {
                // La chaîne entière, même si le curseur est dedans : une
                // clé se lit jusqu'au bout.
                let (s, fin) = chaine(b, i + 1);
                if let Some(Cadre::Objet { cle, attend: true }) = pile.last_mut() {
                    *cle = Some(s);
                }
                i = fin;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    let mut pas = Vec::new();
    for c in pile {
        match c {
            Cadre::Tableau(n) => pas.push(Pas::Rang(n)),
            Cadre::Objet { cle: Some(k), .. } => pas.push(Pas::Cle(k)),
            // Entre deux membres : le chemin de l'objet lui-même.
            Cadre::Objet { cle: None, .. } => break,
        }
    }
    pas
}

/// Lit une chaîne JSON dont le contenu commence à `i` ; rend son texte et
/// l'octet qui suit le guillemet fermant.
fn chaine(b: &[u8], mut i: usize) -> (String, usize) {
    let mut s = Vec::new();
    while i < b.len() {
        match b[i] {
            b'"' => return (String::from_utf8_lossy(&s).into_owned(), i + 1),
            b'\\' if i + 1 < b.len() => {
                let e = b[i + 1];
                i += 2;
                match e {
                    b'n' => s.push(b'\n'),
                    b't' => s.push(b'\t'),
                    b'r' => s.push(b'\r'),
                    b'b' => s.push(8),
                    b'f' => s.push(12),
                    b'u' if i + 4 <= b.len() => {
                        let h = std::str::from_utf8(&b[i..i + 4]).unwrap_or("");
                        if let Some(c) = u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                            let mut tampon = [0; 4];
                            s.extend_from_slice(c.encode_utf8(&mut tampon).as_bytes());
                        }
                        i += 4;
                    }
                    autre => s.push(autre),
                }
                continue;
            }
            b'\n' => break,
            c => s.push(c),
        }
        i += 1;
    }
    (String::from_utf8_lossy(&s).into_owned(), i)
}

// ---- YAML ----

/// Une ligne YAML lue pour le chemin.
struct LigneYaml<'a> {
    retrait: usize,
    /// Rangs de tiret : `- - a` en a deux ; leurs retraits.
    tirets: Vec<usize>,
    /// Clé `cle:` après les tirets, et son retrait.
    cle: Option<(String, usize)>,
    texte: &'a str,
}

fn lire_yaml(l: &str) -> Option<LigneYaml<'_>> {
    let sans = l.trim_start_matches(' ');
    if sans.is_empty() || sans.starts_with('#') || l.starts_with("---") || l.starts_with("...") {
        return None;
    }
    let retrait = l.len() - sans.len();
    let mut tirets = Vec::new();
    let mut reste = sans;
    let mut col = retrait;
    while reste == "-" || reste.starts_with("- ") {
        tirets.push(col);
        let apres = reste[1..].trim_start_matches(' ');
        col += reste.len() - apres.len();
        reste = apres;
    }
    let cle = cle_yaml(reste).map(|k| (k, col));
    Some(LigneYaml {
        retrait,
        tirets,
        cle,
        texte: l,
    })
}

/// La clé d'un `cle: valeur` ou `cle:` (guillemets ôtés), hors flux `{…}`.
fn cle_yaml(s: &str) -> Option<String> {
    if s.starts_with('{') || s.starts_with('[') || s.starts_with('#') {
        return None;
    }
    if let Some(q @ ('"' | '\'')) = s.chars().next() {
        let fin = s[1..].find(q)? + 1;
        let apres = &s[fin + 1..];
        return (apres.starts_with(':')).then(|| s[1..fin].to_owned());
    }
    let mut prec = ' ';
    for (i, c) in s.char_indices() {
        if c == ':' {
            let suite = s[i + 1..].chars().next();
            if suite.is_none_or(|c| c == ' ' || c == '\t') {
                return Some(s[..i].trim_end().to_owned());
            }
        }
        if c == '#' && prec == ' ' {
            return None;
        }
        prec = c;
    }
    None
}

/// Chemin JSON de la ligne `ligne`, colonne `col` (caractères), d'un
/// document YAML en style bloc.
pub fn yaml(texte: &str, ligne: usize, col: usize) -> Vec<Pas> {
    let lignes: Vec<&str> = texte.lines().collect();
    // Début du document courant (`---`).
    let debut = lignes[..ligne.min(lignes.len())]
        .iter()
        .rposition(|l| l.starts_with("---"))
        .map_or(0, |i| i + 1);
    let Some(l) = lignes.get(ligne).and_then(|l| lire_yaml(l)) else {
        return Vec::new();
    };
    let mut pas: Vec<Pas> = Vec::new();
    // Sur la ligne du curseur : les tirets et la clé jusqu'à lui.
    let mut fin_pas = Vec::new();
    for &t in &l.tirets {
        if col < t {
            break;
        }
        fin_pas.push(Pas::Rang(rang(&lignes, debut, ligne, t)));
    }
    if let Some((k, c)) = &l.cle
        && (col >= *c || l.tirets.is_empty())
    {
        fin_pas.push(Pas::Cle(k.clone()));
    }
    pas.splice(0..0, fin_pas);
    // Retrait au-delà duquel chercher le parent.
    let mut seuil = l.retrait;
    let mut tiret_seul =
        !l.tirets.is_empty() && l.cle.is_none() || l.tirets.first() == Some(&l.retrait);
    let mut i = ligne;
    while i > debut {
        i -= 1;
        let Some(p) = lire_yaml(lignes[i]) else {
            continue;
        };
        // Clé du parent : retrait plus petit, ou égal pour une liste posée
        // sous sa clé sans retrait (`cle:` puis `- a`).
        let parent_cle =
            p.cle.as_ref().is_some_and(|(_, c)| {
                *c < seuil || (tiret_seul && *c == seuil && p.tirets.is_empty())
            }) && p.texte.trim_end().ends_with(':')
                || p.cle.as_ref().is_some_and(|(_, c)| *c < seuil)
                    && !p.texte.trim_end().ends_with(':');
        let parent_tiret = p.tirets.iter().any(|t| *t < seuil);
        if !(parent_cle || parent_tiret) {
            continue;
        }
        let mut devant = Vec::new();
        for &t in &p.tirets {
            if t < seuil {
                devant.push(Pas::Rang(rang(&lignes, debut, i, t)));
            }
        }
        if let Some((k, c)) = &p.cle
            && (*c < seuil || (tiret_seul && *c == seuil))
            && p.texte.trim_end().ends_with(':')
        {
            devant.push(Pas::Cle(k.clone()));
        }
        if devant.is_empty() {
            continue;
        }
        pas.splice(0..0, devant);
        seuil = p.retrait;
        tiret_seul = p.tirets.first() == Some(&p.retrait);
    }
    pas
}

/// Rang de l'élément de liste dont le tiret est en colonne `t` sur la ligne
/// `ligne` : les tirets de même colonne qui le précèdent dans la même liste.
fn rang(lignes: &[&str], debut: usize, ligne: usize, t: usize) -> usize {
    let mut n = 0;
    let mut i = ligne;
    while i > debut {
        i -= 1;
        let Some(p) = lire_yaml(lignes[i]) else {
            continue;
        };
        if p.tirets.contains(&t) {
            n += 1;
            continue;
        }
        // Ligne de la liste mais plus à droite : un enfant d'un élément.
        let premier = p.tirets.first().copied().unwrap_or(p.retrait);
        if premier > t {
            continue;
        }
        break;
    }
    n
}

// ---- XML ----

#[derive(Debug)]
struct Noeud {
    nom: String,
    parent: Option<usize>,
    debut: usize,
    fin: usize,
    /// Fin de la balise ouvrante.
    fin_balise: usize,
    attributs: Vec<(String, usize, usize)>,
}

/// XPath du point `pos` (octet) de `texte` : `/racine/enfant[2]/@attribut`.
/// Le rang n'est écrit que si le parent a plusieurs enfants de ce nom.
/// `None` hors de tout élément.
pub fn xpath(texte: &str, pos: usize) -> Option<String> {
    let noeuds = arbre_xml(texte);
    let i = noeuds
        .iter()
        .enumerate()
        .filter(|(_, n)| n.debut <= pos && pos < n.fin)
        .max_by_key(|(_, n)| n.debut)?
        .0;
    let mut pas = Vec::new();
    let mut j = Some(i);
    while let Some(k) = j {
        let n = &noeuds[k];
        let freres: Vec<usize> = (0..noeuds.len())
            .filter(|&f| noeuds[f].parent == n.parent && noeuds[f].nom == n.nom)
            .collect();
        if freres.len() > 1 {
            let r = freres.iter().position(|&f| f == k).unwrap_or(0) + 1;
            pas.push(format!("{}[{r}]", n.nom));
        } else {
            pas.push(n.nom.clone());
        }
        j = n.parent;
    }
    pas.reverse();
    let mut s = format!("/{}", pas.join("/"));
    let n = &noeuds[i];
    if pos < n.fin_balise
        && let Some((a, _, _)) = n.attributs.iter().find(|(_, d, f)| *d <= pos && pos < *f)
    {
        s.push_str("/@");
        s.push_str(a);
    }
    Some(s)
}

fn arbre_xml(t: &str) -> Vec<Noeud> {
    let b = t.as_bytes();
    let mut noeuds: Vec<Noeud> = Vec::new();
    let mut pile: Vec<usize> = Vec::new();
    let mut i = 0;
    let saute = |i: usize, fin: &str| t[i..].find(fin).map_or(b.len(), |k| i + k + fin.len());
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let reste = &t[i..];
        if reste.starts_with("<!--") {
            i = saute(i + 4, "-->");
        } else if reste.starts_with("<![CDATA[") {
            i = saute(i + 9, "]]>");
        } else if reste.starts_with("<?") {
            i = saute(i + 2, "?>");
        } else if reste.starts_with("<!") {
            // DOCTYPE, et son sous-ensemble entre crochets.
            let mut prof = 0i32;
            i += 2;
            while i < b.len() {
                match b[i] {
                    b'[' => prof += 1,
                    b']' => prof -= 1,
                    b'>' if prof <= 0 => break,
                    _ => {}
                }
                i += 1;
            }
            i += 1;
        } else if reste.starts_with("</") {
            let fin = saute(i, ">");
            let nom = t[i + 2..fin.saturating_sub(1).max(i + 2)].trim();
            if let Some(k) = pile.iter().rposition(|&n| noeuds[n].nom == nom) {
                for &n in &pile[k..] {
                    noeuds[n].fin = fin;
                }
                pile.truncate(k);
            }
            i = fin;
        } else {
            let (fin, attributs, vide) = balise(t, i);
            let nom: String = t[i + 1..]
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '>' && *c != '/')
                .collect();
            if nom.is_empty() {
                i += 1;
                continue;
            }
            noeuds.push(Noeud {
                nom,
                parent: pile.last().copied(),
                debut: i,
                fin: if vide { fin } else { b.len() },
                fin_balise: fin,
                attributs,
            });
            if !vide {
                pile.push(noeuds.len() - 1);
            }
            i = fin;
        }
    }
    noeuds
}

/// Lit la balise ouvrante en `i` : son octet de fin, ses attributs (nom,
/// début, fin de `nom="valeur"`), et si elle se ferme seule (`/>`).
fn balise(t: &str, i: usize) -> (usize, Vec<(String, usize, usize)>, bool) {
    let b = t.as_bytes();
    let mut j = i + 1;
    while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
        j += 1;
    }
    let mut attributs = Vec::new();
    loop {
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= b.len() {
            return (b.len(), attributs, false);
        }
        match b[j] {
            b'>' => return (j + 1, attributs, false),
            b'/' if b.get(j + 1) == Some(&b'>') => return (j + 2, attributs, true),
            b'/' => j += 1,
            _ => {
                let debut = j;
                while j < b.len()
                    && !b[j].is_ascii_whitespace()
                    && !matches!(b[j], b'=' | b'>' | b'/')
                {
                    j += 1;
                }
                let nom = t[debut..j].to_owned();
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if b.get(j) == Some(&b'=') {
                    j += 1;
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if let Some(&q @ (b'"' | b'\'')) = b.get(j) {
                        j += 1;
                        while j < b.len() && b[j] != q {
                            j += 1;
                        }
                        j = (j + 1).min(b.len());
                    } else {
                        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                            j += 1;
                        }
                    }
                }
                if !nom.is_empty() {
                    attributs.push((nom, debut, j));
                }
                if j == debut {
                    j += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn au(t: &str, marque: &str) -> usize {
        t.find(marque).unwrap()
    }

    #[test]
    fn chemin_json_et_cles_speciales() {
        let p = [
            Pas::Cle("store".into()),
            Pas::Cle("a b".into()),
            Pas::Rang(2),
            Pas::Cle("it's".into()),
        ];
        assert_eq!(chemin_json(&p), "$.store['a b'][2]['it\\'s']");
        assert_eq!(chemin_json(&[]), "$");
    }

    #[test]
    fn json_valeur_cle_et_tableau() {
        let t = r#"{"store": {"book": [{"t": 1}, {"t": 2, "title": "Dune"}]}, "x": 0}"#;
        assert_eq!(
            chemin_json(&json(t, au(t, "Dune"))),
            "$.store.book[1].title"
        );
        // Sur la clé elle-même.
        assert_eq!(
            chemin_json(&json(t, au(t, "itle"))),
            "$.store.book[1].title"
        );
        assert_eq!(chemin_json(&json(t, au(t, "0}"))), "$.x");
        // Sur l'accolade du deuxième livre : le tableau, rang 1.
        assert_eq!(chemin_json(&json(t, au(t, "{\"t\": 2"))), "$.store.book[1]");
        // Une virgule ou un deux-points dans une chaîne ne compte pas.
        let t = r#"{"a": "x,y:z", "b": [1, "]", 3]}"#;
        assert_eq!(chemin_json(&json(t, au(t, "3]"))), "$.b[2]");
    }

    #[test]
    fn json_inacheve_et_commentaires() {
        let t = "{\n  // a, b\n  \"liste\": [1, 2, ";
        assert_eq!(chemin_json(&json(t, t.len())), "$.liste[2]");
        let t = "{ /* {[ */ \"a\": {\"b\": tru";
        assert_eq!(chemin_json(&json(t, t.len())), "$.a.b");
    }

    #[test]
    fn yaml_cles_et_listes() {
        let t = "\
racine:
  livres:
    - titre: Dune
      tags:
        - sf
        - culte
    - titre: Fondation
  vide: ~
";
        let pos = |ligne: usize, marque: &str| {
            let l = t.lines().nth(ligne).unwrap();
            (ligne, l[..l.find(marque).unwrap()].chars().count())
        };
        let p = |(l, c)| chemin_json(&yaml(t, l, c));
        assert_eq!(p(pos(2, "Dune")), "$.racine.livres[0].titre");
        assert_eq!(p(pos(5, "culte")), "$.racine.livres[0].tags[1]");
        assert_eq!(p(pos(6, "Fondation")), "$.racine.livres[1].titre");
        assert_eq!(p(pos(7, "~")), "$.racine.vide");
        assert_eq!(p(pos(1, "livres")), "$.racine.livres");
    }

    #[test]
    fn yaml_liste_sans_retrait_et_documents() {
        let t = "a: 1\n---\ncle:\n- un\n- deux\nautre: 'x: y'\n";
        assert_eq!(chemin_json(&yaml(t, 4, 2)), "$.cle[1]");
        assert_eq!(chemin_json(&yaml(t, 5, 8)), "$.autre");
        assert_eq!(chemin_json(&yaml(t, 0, 3)), "$.a");
    }

    #[test]
    fn xpath_elements_rangs_et_attributs() {
        let t = r#"<?xml version="1.0"?>
<!-- <faux/> -->
<catalogue>
  <livre id="1"><titre>Dune</titre></livre>
  <livre id="2"><titre>Fondation</titre><note/></livre>
  <revue><![CDATA[<livre>]]></revue>
</catalogue>"#;
        assert_eq!(
            xpath(t, au(t, "Fondation")).as_deref(),
            Some("/catalogue/livre[2]/titre")
        );
        assert_eq!(
            xpath(t, au(t, "id=\"2\"") + 1).as_deref(),
            Some("/catalogue/livre[2]/@id")
        );
        assert_eq!(
            xpath(t, au(t, "<note/>") + 2).as_deref(),
            Some("/catalogue/livre[2]/note")
        );
        assert_eq!(
            xpath(t, au(t, "CDATA")).as_deref(),
            Some("/catalogue/revue")
        );
        assert_eq!(xpath(t, 3), None);
    }
}
