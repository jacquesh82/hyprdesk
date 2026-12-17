//! Recherche sans casse ni accents : « ete » trouve « Été ».

use std::ops::Range;
use std::path::PathBuf;

use crate::depot::{self, Note};

/// Équivalents d'un caractère, en minuscules et sans accent.
fn plier_car(c: char, out: &mut impl FnMut(char)) {
    let base = match c {
        // Accent combinant : déjà compté avec sa lettre.
        '\u{300}'..='\u{36f}' => return,
        'à'..='å' | 'À'..='Å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'Ç' | 'ć' | 'č' | 'Ć' | 'Č' => 'c',
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' | 'ī' => 'i',
        'ñ' | 'Ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
        'š' | 'Š' | 'ś' => 's',
        'ž' | 'Ž' | 'ź' | 'ż' => 'z',
        'œ' | 'Œ' => {
            out('o');
            'e'
        }
        'æ' | 'Æ' => {
            out('a');
            'e'
        }
        'ß' => {
            out('s');
            's'
        }
        '’' => '\'',
        _ => {
            c.to_lowercase().for_each(out);
            return;
        }
    };
    out(base);
}

pub fn plier(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        plier_car(c, &mut |c| r.push(c));
    }
    r
}

/// Occurrences de `motif` dans `texte`, en octets, sans recouvrement.
pub fn occurrences(texte: &str, motif: &str) -> Vec<Range<usize>> {
    let motif: Vec<char> = plier(motif).chars().collect();
    if motif.is_empty() {
        return Vec::new();
    }
    // Chaque caractère plié garde l'étendue du caractère d'origine.
    let mut plies: Vec<(char, Range<usize>)> = Vec::with_capacity(texte.len());
    for (i, c) in texte.char_indices() {
        let fin = i + c.len_utf8();
        let avant = plies.len();
        plier_car(c, &mut |p| plies.push((p, i..fin)));
        if plies.len() == avant
            && let Some(d) = plies.last_mut()
        {
            d.1.end = fin;
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + motif.len() <= plies.len() {
        if motif.iter().zip(&plies[i..]).all(|(m, (p, _))| m == p) {
            let fin = i + motif.len();
            out.push(plies[i].1.start..plies[fin - 1].1.end);
            i = fin;
        } else {
            i += 1;
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouvee {
    pub chemin: PathBuf,
    /// Ligne où le premier mot paraît ; vide s'il est dans le nom.
    pub extrait: String,
}

/// Notes dont le nom et le contenu portent tous les mots de la requête, dans
/// l'ordre de `notes`.
pub fn chercher(notes: &[Note], requete: &str) -> Vec<Trouvee> {
    let requete = plier(requete);
    let mots: Vec<&str> = requete.split_whitespace().collect();
    if mots.is_empty() {
        return Vec::new();
    }
    notes
        .iter()
        .filter_map(|n| {
            let nom = plier(&n.nom);
            let restants: Vec<&&str> = mots.iter().filter(|m| !nom.contains(**m)).collect();
            let mut extrait = String::new();
            if let Some(premier) = restants.first() {
                let texte = depot::lire(&n.chemin).ok()?;
                let plie = plier(&texte);
                if !restants.iter().all(|m| plie.contains(**m)) {
                    return None;
                }
                let ligne = texte.lines().find(|l| plier(l).contains(**premier))?;
                extrait = autour(ligne.trim(), premier);
            }
            Some(Trouvee {
                chemin: n.chemin.clone(),
                extrait,
            })
        })
        .collect()
}

/// La ligne, ramenée autour du mot si elle est longue.
fn autour(ligne: &str, mot: &str) -> String {
    let debut = occurrences(ligne, mot).first().map_or(0, |r| r.start);
    let avant = ligne[..debut].chars().count();
    if avant <= 25 {
        return ligne.chars().take(90).collect();
    }
    let reste: String = ligne.chars().skip(avant - 20).take(90).collect();
    format!("…{reste}")
}
