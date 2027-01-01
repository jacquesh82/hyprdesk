//! Format automatique (NOTE.26, MLG-730) : réindente un document JSON ou
//! XML sans toucher à son contenu — ordre des clés, nombres, chaînes,
//! attributs et commentaires restent tels qu'écrits.

/// Retrait d'un niveau.
const RETRAIT: &str = "  ";

/// Pourquoi un document n'a pas été mis en forme : la ligne (comptée de 1)
/// et ce qui coince.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echec {
    pub ligne: usize,
    pub raison: Raison,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Raison {
    /// Le validateur JSON (serde_json) : son message.
    Json(String),
    ChaineOuverte,
    FermetureEnTrop,
    /// Une balise fermante qui ne répond pas à l'ouvrante.
    BaliseCroisee {
        attendue: String,
        trouvee: String,
    },
    NonFerme(String),
}

fn ligne_de(t: &str, octet: usize) -> usize {
    t[..octet.min(t.len())].matches('\n').count() + 1
}

/// Garde le saut de ligne final du texte d'origine.
fn fin_comme(origine: &str, mut s: String) -> String {
    if origine.ends_with('\n') {
        s.push('\n');
    }
    s
}

// ---- JSON ----

/// Met en forme un document JSON (commentaires JSONC gardés). Sans
/// commentaire, le document est d'abord validé : un JSON invalide n'est
/// pas touché.
pub fn json(t: &str) -> Result<String, Echec> {
    if !commentaires(t)
        && let Err(e) = serde_json::from_str::<serde::de::IgnoredAny>(t)
    {
        return Err(Echec {
            ligne: e.line(),
            raison: Raison::Json(e.to_string()),
        });
    }
    let b = t.as_bytes();
    let mut s = String::with_capacity(t.len() + t.len() / 4);
    let mut prof = 0usize;
    let mut i = 0;
    let nl = |s: &mut String, prof: usize| {
        s.push('\n');
        for _ in 0..prof {
            s.push_str(RETRAIT);
        }
    };
    // Prochain octet significatif à partir de `j` (blancs sautés).
    let prochain = |mut j: usize| {
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        b.get(j).copied()
    };
    while i < b.len() {
        match b[i] {
            c if c.is_ascii_whitespace() => {}
            c @ (b'{' | b'[') => {
                let ferme = if c == b'{' { b'}' } else { b']' };
                s.push(c as char);
                if prochain(i + 1) == Some(ferme) {
                    // `{}` et `[]` restent serrés.
                    let mut j = i + 1;
                    while b[j] != ferme {
                        j += 1;
                    }
                    s.push(ferme as char);
                    i = j;
                } else {
                    prof += 1;
                    if !commentaire_en_ligne(b, i + 1) {
                        nl(&mut s, prof);
                    }
                }
            }
            c @ (b'}' | b']') => {
                prof = prof.checked_sub(1).ok_or(Echec {
                    ligne: ligne_de(t, i),
                    raison: Raison::FermetureEnTrop,
                })?;
                nl(&mut s, prof);
                s.push(c as char);
            }
            b',' => {
                s.push(',');
                // Un commentaire de fin de ligne reste sur sa ligne.
                if !commentaire_en_ligne(b, i + 1) {
                    nl(&mut s, prof);
                }
            }
            b':' => s.push_str(": "),
            b'"' => {
                let debut = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    if b.get(i) == Some(&b'\n') {
                        break;
                    }
                    i += 1;
                }
                if i >= b.len() || b[i] != b'"' {
                    return Err(Echec {
                        ligne: ligne_de(t, debut),
                        raison: Raison::ChaineOuverte,
                    });
                }
                s.push_str(&t[debut..=i]);
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let fin = t[i..].find('\n').map_or(b.len(), |k| i + k);
                // Commentaire de fin de ligne : il suit ce qui le précède.
                let avant = s.trim_end_matches(' ').len();
                if avant > 0 && !s[..avant].ends_with('\n') {
                    s.truncate(avant);
                    s.push(' ');
                }
                s.push_str(t[i..fin].trim_end());
                i = fin;
                nl(&mut s, prof);
                // La ligne ouverte par le saut sera reprise par le jeton
                // suivant : on évite les lignes vides en série.
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let fin = t[i + 2..].find("*/").map_or(b.len(), |k| i + 2 + k + 2);
                s.push_str(&t[i..fin]);
                i = fin;
                continue;
            }
            _ => {
                // Nombre, true, false, null : tel quel.
                let debut = i;
                while i < b.len()
                    && !b[i].is_ascii_whitespace()
                    && !matches!(b[i], b',' | b':' | b'{' | b'}' | b'[' | b']' | b'"' | b'/')
                {
                    i += 1;
                }
                s.push_str(&t[debut..i]);
                continue;
            }
        }
        i += 1;
    }
    if prof > 0 {
        return Err(Echec {
            ligne: ligne_de(t, t.len()),
            raison: Raison::NonFerme("{".into()),
        });
    }
    // Lignes laissées vides par un commentaire avant une fermeture.
    let propre: Vec<&str> = s
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    Ok(fin_comme(t, propre.join("\n")))
}

/// Le document a-t-il des commentaires `//` ou `/* */` hors des chaînes ?
fn commentaires(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if matches!(b.get(i + 1), Some(b'/' | b'*')) => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

fn commentaire_en_ligne(b: &[u8], mut j: usize) -> bool {
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    b.get(j) == Some(&b'/') && b.get(j + 1) == Some(&b'/')
}

// ---- XML ----

#[derive(Debug)]
enum Morceau<'a> {
    /// Balise ouvrante, telle qu'écrite ; son nom.
    Ouvre(&'a str, &'a str),
    /// `<a/>` telle qu'écrite.
    Vide(&'a str),
    Ferme(&'a str),
    /// Texte (entités comprises), CDATA, commentaire, instruction,
    /// déclaration : tels quels.
    Texte(&'a str),
    Autre(&'a str),
}

#[derive(Debug)]
enum Noeud<'a> {
    Element {
        ouvre: &'a str,
        /// `None` : `<a/>`.
        enfants: Option<Vec<Noeud<'a>>>,
        ferme: &'a str,
        /// `xml:space="preserve"` : contenu gardé tel quel.
        brut: Option<&'a str>,
    },
    Texte(&'a str),
    Autre(&'a str),
}

fn decouper(t: &str) -> Result<Vec<(usize, Morceau<'_>)>, Echec> {
    let mut v = Vec::new();
    let mut i = 0;
    let echec = |i: usize, r: Raison| Echec {
        ligne: ligne_de(t, i),
        raison: r,
    };
    while i < t.len() {
        let reste = &t[i..];
        if !reste.starts_with('<') {
            let fin = reste.find('<').map_or(t.len(), |k| i + k);
            v.push((i, Morceau::Texte(&t[i..fin])));
            i = fin;
            continue;
        }
        let jusqua = |fin: &str, depuis: usize| {
            t[depuis..]
                .find(fin)
                .map(|k| depuis + k + fin.len())
                .ok_or_else(|| echec(i, Raison::NonFerme(reste.chars().take(12).collect())))
        };
        let fin = if reste.starts_with("<!--") {
            jusqua("-->", i + 4)?
        } else if reste.starts_with("<![CDATA[") {
            let f = jusqua("]]>", i + 9)?;
            v.push((i, Morceau::Texte(&t[i..f])));
            i = f;
            continue;
        } else if reste.starts_with("<?") {
            jusqua("?>", i + 2)?
        } else if reste.starts_with("<!") {
            let mut prof = 0i32;
            let mut j = i + 2;
            let b = t.as_bytes();
            while j < b.len() {
                match b[j] {
                    b'[' => prof += 1,
                    b']' => prof -= 1,
                    b'>' if prof <= 0 => break,
                    _ => {}
                }
                j += 1;
            }
            if j >= b.len() {
                return Err(echec(i, Raison::NonFerme("<!".into())));
            }
            j + 1
        } else {
            // Balise : jusqu'au `>` hors guillemets.
            let b = t.as_bytes();
            let mut j = i + 1;
            let mut q = 0u8;
            while j < b.len() {
                match b[j] {
                    c @ (b'"' | b'\'') if q == 0 => q = c,
                    c if c == q => q = 0,
                    b'>' if q == 0 => break,
                    _ => {}
                }
                j += 1;
            }
            if j >= b.len() {
                return Err(echec(i, Raison::NonFerme(reste.chars().take(12).collect())));
            }
            let brut = &t[i..=j];
            if let Some(nom) = brut.strip_prefix("</") {
                v.push((i, Morceau::Ferme(nom.trim_end_matches('>').trim())));
            } else if brut.ends_with("/>") {
                v.push((i, Morceau::Vide(brut)));
            } else {
                let nom = brut[1..]
                    .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                    .next()
                    .unwrap_or("");
                v.push((i, Morceau::Ouvre(brut, nom)));
            }
            i = j + 1;
            continue;
        };
        v.push((i, Morceau::Autre(&t[i..fin])));
        i = fin;
    }
    Ok(v)
}

fn construire<'a>(
    t: &'a str,
    morceaux: Vec<(usize, Morceau<'a>)>,
) -> Result<Vec<Noeud<'a>>, Echec> {
    // Pile : (balise ouvrante, nom, octet, enfants).
    let mut pile: Vec<(&str, &str, usize, Vec<Noeud<'a>>)> = Vec::new();
    let mut racine: Vec<Noeud<'a>> = Vec::new();
    let mut k = 0;
    while k < morceaux.len() {
        let (o, m) = &morceaux[k];
        let n = match m {
            Morceau::Ouvre(brut, nom) => {
                if preserve(brut) {
                    // Contenu brut jusqu'à la fermeture de même niveau.
                    let mut prof = 0;
                    let mut j = k + 1;
                    while j < morceaux.len() {
                        match &morceaux[j].1 {
                            Morceau::Ouvre(..) => prof += 1,
                            Morceau::Ferme(_) if prof == 0 => break,
                            Morceau::Ferme(_) => prof -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    let Some((of, Morceau::Ferme(f))) = morceaux.get(j) else {
                        return Err(Echec {
                            ligne: ligne_de(t, *o),
                            raison: Raison::NonFerme((*nom).into()),
                        });
                    };
                    let debut = o + brut.len();
                    let n = Noeud::Element {
                        ouvre: brut,
                        enfants: Some(Vec::new()),
                        ferme: f,
                        brut: Some(&t[debut..*of]),
                    };
                    k = j + 1;
                    match pile.last_mut() {
                        Some(p) => p.3.push(n),
                        None => racine.push(n),
                    }
                    continue;
                }
                pile.push((brut, nom, *o, Vec::new()));
                k += 1;
                continue;
            }
            Morceau::Ferme(nom) => {
                let Some((ouvre, attendu, _, enfants)) = pile.pop() else {
                    return Err(Echec {
                        ligne: ligne_de(t, *o),
                        raison: Raison::FermetureEnTrop,
                    });
                };
                if attendu != *nom {
                    return Err(Echec {
                        ligne: ligne_de(t, *o),
                        raison: Raison::BaliseCroisee {
                            attendue: attendu.into(),
                            trouvee: (*nom).into(),
                        },
                    });
                }
                Noeud::Element {
                    ouvre,
                    enfants: Some(enfants),
                    ferme: nom,
                    brut: None,
                }
            }
            Morceau::Vide(brut) => Noeud::Element {
                ouvre: brut,
                enfants: None,
                ferme: "",
                brut: None,
            },
            Morceau::Texte(s) => Noeud::Texte(s),
            Morceau::Autre(s) => Noeud::Autre(s),
        };
        match pile.last_mut() {
            Some(p) => p.3.push(n),
            None => racine.push(n),
        }
        k += 1;
    }
    if let Some((_, nom, o, _)) = pile.last() {
        return Err(Echec {
            ligne: ligne_de(t, *o),
            raison: Raison::NonFerme((*nom).into()),
        });
    }
    Ok(racine)
}

fn preserve(ouvre: &str) -> bool {
    let s: String = ouvre.chars().filter(|c| !c.is_whitespace()).collect();
    s.contains("xml:space=\"preserve\"") || s.contains("xml:space='preserve'")
}

fn blanc(s: &str) -> bool {
    s.chars().all(char::is_whitespace)
}

fn ecrire(n: &Noeud<'_>, prof: usize, s: &mut String) {
    let retrait = RETRAIT.repeat(prof);
    match n {
        Noeud::Texte(t) => {
            s.push_str(&retrait);
            s.push_str(t.trim());
            s.push('\n');
        }
        Noeud::Autre(t) => {
            s.push_str(&retrait);
            s.push_str(t);
            s.push('\n');
        }
        Noeud::Element {
            ouvre,
            enfants,
            ferme,
            brut,
        } => {
            s.push_str(&retrait);
            s.push_str(ouvre);
            let fermante = format!("</{ferme}>");
            if let Some(b) = brut {
                s.push_str(b);
                s.push_str(&fermante);
                s.push('\n');
                return;
            }
            let Some(enfants) = enfants else {
                s.push('\n');
                return;
            };
            let utiles: Vec<&Noeud> = enfants
                .iter()
                .filter(|e| !matches!(e, Noeud::Texte(t) if blanc(t)))
                .collect();
            match utiles.as_slice() {
                [] => {}
                // Texte seul : sur la ligne de la balise, intact.
                [Noeud::Texte(t)] => s.push_str(t),
                _ => {
                    s.push('\n');
                    for e in utiles {
                        ecrire(e, prof + 1, s);
                    }
                    s.push_str(&retrait);
                }
            }
            s.push_str(&fermante);
            s.push('\n');
        }
    }
}

/// Met en forme un document XML : un élément par ligne, retrait de deux
/// espaces ; un élément qui ne contient que du texte reste sur une ligne,
/// texte intact ; `xml:space="preserve"` est gardé tel quel. Un document
/// mal formé n'est pas touché.
pub fn xml(t: &str) -> Result<String, Echec> {
    let arbre = construire(t, decouper(t)?)?;
    let mut s = String::with_capacity(t.len() + t.len() / 4);
    for n in &arbre {
        if matches!(n, Noeud::Texte(x) if blanc(x)) {
            continue;
        }
        ecrire(n, 0, &mut s);
    }
    let s = s.trim_end_matches('\n').to_owned();
    Ok(fin_comme(t, s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_minifie() {
        let t = r#"{"b":1.50,"a":[1,2,{"x":null}],"vide":{},"l":[],"s":"a,b:{"}"#;
        assert_eq!(
            json(t).unwrap(),
            r#"{
  "b": 1.50,
  "a": [
    1,
    2,
    {
      "x": null
    }
  ],
  "vide": {},
  "l": [],
  "s": "a,b:{"
}"#
        );
        // Déjà en forme : inchangé, saut final gardé.
        let deja = json(t).unwrap() + "\n";
        assert_eq!(json(&deja).unwrap(), deja);
    }

    #[test]
    fn json_invalide_intact() {
        let e = json("{\n  \"a\": 1,\n  \"b\": \n}").unwrap_err();
        assert_eq!(e.ligne, 4);
        assert!(matches!(e.raison, Raison::Json(_)));
    }

    #[test]
    fn json_url_validee() {
        assert!(!commentaires(r#"{"u": "http://x/*y"}"#));
        assert!(json(r#"{"u": "http://x", }"#).is_err());
    }

    #[test]
    fn json_avec_commentaires() {
        let t = "{// tête\n\"a\":1, // un\n\"b\":/* deux */2}";
        assert_eq!(
            json(t).unwrap(),
            "{ // tête\n  \"a\": 1, // un\n  \"b\": /* deux */2\n}"
        );
    }

    #[test]
    fn xml_sur_une_ligne() {
        let t = r#"<?xml version="1.0"?><!-- c --><cat a="1 > 0"><livre><titre> Dune </titre><vide/></livre><p xml:space="preserve"> a  <b>b</b> </p><e></e></cat>"#;
        assert_eq!(
            xml(t).unwrap(),
            r#"<?xml version="1.0"?>
<!-- c -->
<cat a="1 > 0">
  <livre>
    <titre> Dune </titre>
    <vide/>
  </livre>
  <p xml:space="preserve"> a  <b>b</b> </p>
  <e></e>
</cat>"#
        );
        let deja = xml(t).unwrap() + "\n";
        assert_eq!(xml(&deja).unwrap(), deja);
    }

    #[test]
    fn xml_mal_forme() {
        let e = xml("<a>\n<b></c>\n</a>").unwrap_err();
        assert_eq!(e.ligne, 2);
        assert_eq!(
            e.raison,
            Raison::BaliseCroisee {
                attendue: "b".into(),
                trouvee: "c".into()
            }
        );
        assert!(matches!(
            xml("<a><b></b>").unwrap_err().raison,
            Raison::NonFerme(n) if n == "a"
        ));
        assert!(matches!(
            xml("<a></a></b>").unwrap_err().raison,
            Raison::FermetureEnTrop
        ));
    }
}
