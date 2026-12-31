//! Sélection verticale (NOTE.27, MLG-731) : un rectangle de colonnes sur
//! plusieurs lignes, et ce que la frappe, le collage et l'effacement y font.
//!
//! Les colonnes comptent des caractères, pas des octets : en chasse fixe, le
//! rectangle est droit. Une colonne peut dépasser la fin d'une ligne courte
//! (espace virtuel) ; écrire là complète d'abord la ligne par des espaces.

use std::ops::RangeInclusive;

/// Rectangle tenu par deux coins : `ancre` (où le geste a commencé) et
/// `tete` (où il en est), chacun (ligne, colonne en caractères).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bloc {
    pub ancre: (usize, usize),
    pub tete: (usize, usize),
}

impl Bloc {
    /// Un bloc vide en un point.
    pub fn en(ligne: usize, colonne: usize) -> Bloc {
        Bloc {
            ancre: (ligne, colonne),
            tete: (ligne, colonne),
        }
    }

    pub fn lignes(&self) -> RangeInclusive<usize> {
        self.ancre.0.min(self.tete.0)..=self.ancre.0.max(self.tete.0)
    }

    /// Colonnes de gauche (comprise) et de droite (exclue).
    pub fn colonnes(&self) -> (usize, usize) {
        (self.ancre.1.min(self.tete.1), self.ancre.1.max(self.tete.1))
    }

    /// Sans largeur : un curseur sur chaque ligne.
    pub fn vide(&self) -> bool {
        self.ancre.1 == self.tete.1
    }

    pub fn hauteur(&self) -> usize {
        self.lignes().count()
    }
}

/// Ce qu'on fait au bloc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Frappe d'un texte sans saut de ligne, sur chaque ligne.
    Inserer(String),
    /// Presse-papiers : une ligne va sur chaque ligne du bloc ; plusieurs
    /// lignes se répartissent, une par ligne, en descendant.
    Coller(String),
    /// Retour arrière.
    Effacer,
    /// Suppr.
    Supprimer,
}

/// Résultat d'une opération : les lignes qui remplacent celles données,
/// le bloc qui suit (aucun : retour à la sélection ordinaire) et le
/// curseur (ligne, colonne en caractères).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resultat {
    pub lignes: Vec<String>,
    pub bloc: Option<Bloc>,
    pub curseur: (usize, usize),
}

/// Octet de la colonne `colonne` dans `ligne`, borné à sa fin.
pub fn octet(ligne: &str, colonne: usize) -> usize {
    ligne
        .char_indices()
        .nth(colonne)
        .map_or(ligne.len(), |(i, _)| i)
}

/// Colonne (en caractères) de l'octet `octet` dans `ligne`.
pub fn colonne(ligne: &str, octet: usize) -> usize {
    ligne
        .get(..octet.min(ligne.len()))
        .map_or_else(|| ligne.chars().count(), |s| s.chars().count())
}

/// Le texte du bloc : la part de chaque ligne entre ses colonnes, une
/// ligne par ligne du bloc. `lignes` commence à la première ligne du bloc.
pub fn copier(lignes: &[String], b: &Bloc) -> String {
    let (g, d) = b.colonnes();
    lignes
        .iter()
        .take(b.hauteur())
        .map(|l| {
            let (a, z) = (octet(l, g), octet(l, d));
            &l[a..z]
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Nombre de lignes à donner à [`appliquer`] pour `op` : le bloc, et pour
/// un collage de plusieurs lignes, autant que le presse-papiers en a.
pub fn portee(b: &Bloc, op: &Op) -> usize {
    match op {
        Op::Coller(t) => b.hauteur().max(lignes_de(t).len()),
        _ => b.hauteur(),
    }
}

fn lignes_de(t: &str) -> Vec<&str> {
    let t = t.strip_suffix('\n').unwrap_or(t);
    let t = t.strip_suffix('\r').unwrap_or(t);
    t.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Ôte les colonnes `[g, d)` de la ligne.
fn ote(l: &mut String, g: usize, d: usize) {
    let (a, z) = (octet(l, g), octet(l, d));
    l.replace_range(a..z, "");
}

/// Écrit `s` à la colonne `c`, la ligne complétée d'espaces si elle est
/// plus courte.
fn ecrit(l: &mut String, c: usize, s: &str) {
    let n = l.chars().count();
    if n < c {
        l.extend(std::iter::repeat_n(' ', c - n));
    }
    let a = octet(l, c);
    l.insert_str(a, s);
}

/// Applique `op` au bloc. `lignes` commence à la première ligne du bloc et
/// en contient au moins [`portee`] si le document les a ; un collage plus
/// haut que le document ajoute les lignes qui manquent.
pub fn appliquer(lignes: &[String], b: &Bloc, op: &Op) -> Resultat {
    let (g, d) = b.colonnes();
    let haut = b.hauteur();
    let premiere = *b.lignes().start();
    let mut out: Vec<String> = lignes.to_vec();
    // Une sélection large s'efface d'abord, quoi qu'on fasse.
    if !b.vide() {
        for l in out.iter_mut().take(haut) {
            ote(l, g, d);
        }
    }
    let colle = |c: usize| Bloc {
        ancre: (premiere, c),
        tete: (premiere + haut - 1, c),
    };
    match op {
        Op::Inserer(s) => {
            for l in out.iter_mut().take(haut) {
                ecrit(l, g, s);
            }
            let c = g + s.chars().count();
            Resultat {
                lignes: out,
                bloc: Some(colle(c)),
                curseur: (b.tete.0, c),
            }
        }
        Op::Coller(t) => {
            let morceaux = lignes_de(t);
            if morceaux.len() == 1 {
                return appliquer_suite(out, b, &Op::Inserer(morceaux[0].to_owned()));
            }
            while out.len() < morceaux.len() {
                out.push(String::new());
            }
            for (l, m) in out.iter_mut().zip(&morceaux) {
                ecrit(l, g, m);
            }
            let dernier = morceaux.len() - 1;
            Resultat {
                lignes: out,
                bloc: None,
                curseur: (premiere + dernier, g + morceaux[dernier].chars().count()),
            }
        }
        Op::Effacer | Op::Supprimer if !b.vide() => Resultat {
            lignes: out,
            bloc: Some(colle(g)),
            curseur: (b.tete.0, g),
        },
        Op::Effacer => {
            if g == 0 {
                return Resultat {
                    lignes: out,
                    bloc: Some(*b),
                    curseur: b.tete,
                };
            }
            for l in out.iter_mut().take(haut) {
                if l.chars().count() >= g {
                    ote(l, g - 1, g);
                }
            }
            Resultat {
                lignes: out,
                bloc: Some(colle(g - 1)),
                curseur: (b.tete.0, g - 1),
            }
        }
        Op::Supprimer => {
            for l in out.iter_mut().take(haut) {
                if l.chars().count() > g {
                    ote(l, g, g + 1);
                }
            }
            Resultat {
                lignes: out,
                bloc: Some(*b),
                curseur: b.tete,
            }
        }
    }
}

/// Suite d'[`appliquer`] sur des lignes déjà vidées du bloc.
fn appliquer_suite(out: Vec<String>, b: &Bloc, op: &Op) -> Resultat {
    let (g, _) = b.colonnes();
    let vide = Bloc {
        ancre: (b.ancre.0, g),
        tete: (b.tete.0, g),
    };
    appliquer(&out, &vide, op)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn copie_du_rectangle() {
        let b = Bloc {
            ancre: (0, 1),
            tete: (2, 3),
        };
        let t = l(&["abcd", "é€xy", "a"]);
        assert_eq!(copier(&t, &b), "bc\n€x\n");
    }

    #[test]
    fn frappe_sur_chaque_ligne() {
        let b = Bloc {
            ancre: (4, 0),
            tete: (6, 0),
        };
        let r = appliquer(&l(&["un", "deux", "trois"]), &b, &Op::Inserer("- ".into()));
        assert_eq!(r.lignes, l(&["- un", "- deux", "- trois"]));
        assert_eq!(
            r.bloc,
            Some(Bloc {
                ancre: (4, 2),
                tete: (6, 2)
            })
        );
    }

    #[test]
    fn frappe_au_dela_de_la_fin_complete_d_espaces() {
        let b = Bloc {
            ancre: (0, 4),
            tete: (1, 4),
        };
        let r = appliquer(&l(&["abcdef", "ab"]), &b, &Op::Inserer("|".into()));
        assert_eq!(r.lignes, l(&["abcd|ef", "ab  |"]));
    }

    #[test]
    fn effacer_le_rectangle_puis_en_arriere() {
        let b = Bloc {
            ancre: (0, 1),
            tete: (1, 3),
        };
        let r = appliquer(&l(&["abcd", "wxyz"]), &b, &Op::Supprimer);
        assert_eq!(r.lignes, l(&["ad", "wz"]));
        let b = r.bloc.unwrap();
        assert!(b.vide());
        let r = appliquer(&r.lignes, &b, &Op::Effacer);
        assert_eq!(r.lignes, l(&["d", "z"]));
        assert_eq!(r.bloc.unwrap().colonnes(), (0, 0));
        // En colonne 0, rien à effacer.
        let r2 = appliquer(&r.lignes, &r.bloc.unwrap(), &Op::Effacer);
        assert_eq!(r2.lignes, r.lignes);
    }

    #[test]
    fn suppr_sur_lignes_courtes() {
        let b = Bloc {
            ancre: (0, 2),
            tete: (1, 2),
        };
        let r = appliquer(&l(&["abc", "ab"]), &b, &Op::Supprimer);
        assert_eq!(r.lignes, l(&["ab", "ab"]));
    }

    #[test]
    fn collage_d_une_ligne_partout() {
        let b = Bloc {
            ancre: (0, 1),
            tete: (1, 2),
        };
        let r = appliquer(&l(&["abc", "xyz"]), &b, &Op::Coller("--\n".into()));
        assert_eq!(r.lignes, l(&["a--c", "x--z"]));
    }

    #[test]
    fn collage_de_colonne_reparti_et_prolonge() {
        let b = Bloc::en(1, 1);
        let op = Op::Coller("1\n2\n3".into());
        assert_eq!(portee(&b, &op), 3);
        // Le document n'a que deux lignes à partir du bloc.
        let r = appliquer(&l(&["ab", "cd"]), &b, &op);
        assert_eq!(r.lignes, l(&["a1b", "c2d", " 3"]));
        assert_eq!(r.bloc, None);
        assert_eq!(r.curseur, (3, 2));
    }

    #[test]
    fn octets_et_colonnes() {
        assert_eq!(octet("é€a", 2), 5);
        assert_eq!(octet("ab", 9), 2);
        assert_eq!(colonne("é€a", 5), 2);
        assert_eq!(colonne("ab", 9), 2);
    }
}
