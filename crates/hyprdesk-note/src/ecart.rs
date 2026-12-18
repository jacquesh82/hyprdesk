//! Différence ligne à ligne entre deux textes : ce qu'une proposition d'un
//! plugin change, montré avant d'appliquer (MLG-714).

/// Une ligne de la différence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ecart {
    Egal(String),
    Retire(String),
    Ajoute(String),
    /// Lignes égales tues.
    Saut(usize),
}

/// Au-delà (lignes × lignes), pas de recherche fine : tout ce qui diffère
/// est retiré puis ajouté.
const CALCUL_MAX: usize = 4_000_000;
/// Lignes égales gardées autour d'un changement.
const CONTEXTE: usize = 2;

pub fn ecarts(avant: &str, apres: &str) -> Vec<Ecart> {
    let a: Vec<&str> = avant.lines().collect();
    let b: Vec<&str> = apres.lines().collect();
    // Début et fin communs : hors du calcul.
    let debut = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let fin = a[debut..]
        .iter()
        .rev()
        .zip(b[debut..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[debut..a.len() - fin], &b[debut..b.len() - fin]);
    let mut brut: Vec<Ecart> = a[..debut]
        .iter()
        .map(|l| Ecart::Egal((*l).into()))
        .collect();
    if ma.len().saturating_mul(mb.len()) <= CALCUL_MAX {
        // Plus longue sous-suite commune.
        let (n, m) = (ma.len(), mb.len());
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        let at = |i: usize, j: usize| i * (m + 1) + j;
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[at(i, j)] = if ma[i] == mb[j] {
                    t[at(i + 1, j + 1)] + 1
                } else {
                    t[at(i + 1, j)].max(t[at(i, j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && ma[i] == mb[j] {
                brut.push(Ecart::Egal(ma[i].into()));
                i += 1;
                j += 1;
            } else if j < m && (i == n || t[at(i, j + 1)] >= t[at(i + 1, j)]) {
                brut.push(Ecart::Ajoute(mb[j].into()));
                j += 1;
            } else {
                brut.push(Ecart::Retire(ma[i].into()));
                i += 1;
            }
        }
        // Retraits avant ajouts, dans chaque bloc changé : plus lisible.
        let mut k = 0;
        while k < brut.len() {
            let fin_bloc = brut[k..]
                .iter()
                .position(|e| matches!(e, Ecart::Egal(_)))
                .map_or(brut.len(), |p| k + p);
            brut[k..fin_bloc].sort_by_key(|e| matches!(e, Ecart::Ajoute(_)));
            k = fin_bloc + 1;
        }
    } else {
        brut.extend(ma.iter().map(|l| Ecart::Retire((*l).into())));
        brut.extend(mb.iter().map(|l| Ecart::Ajoute((*l).into())));
    }
    brut.extend(a[a.len() - fin..].iter().map(|l| Ecart::Egal((*l).into())));
    resserrer(brut)
}

/// Tait les longues suites de lignes égales, sauf autour des changements.
fn resserrer(v: Vec<Ecart>) -> Vec<Ecart> {
    let change: Vec<bool> = v.iter().map(|e| !matches!(e, Ecart::Egal(_))).collect();
    let garder = |i: usize| {
        let lo = i.saturating_sub(CONTEXTE);
        let hi = (i + CONTEXTE + 1).min(change.len());
        change[lo..hi].iter().any(|c| *c)
    };
    let mut out = Vec::new();
    let mut tues = 0;
    for (i, e) in v.into_iter().enumerate() {
        if garder(i) {
            if tues > 0 {
                out.push(Ecart::Saut(tues));
                tues = 0;
            }
            out.push(e);
        } else {
            tues += 1;
        }
    }
    if tues > 0 {
        out.push(Ecart::Saut(tues));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ecart::*;

    #[test]
    fn ligne_changee_au_milieu() {
        let avant = "a\nb\nc\nd\ne\nf\ng\nh";
        let apres = "a\nb\nc\nd\nE\nf\ng\nh";
        assert_eq!(
            ecarts(avant, apres),
            vec![
                Saut(2),
                Egal("c".into()),
                Egal("d".into()),
                Retire("e".into()),
                Ajoute("E".into()),
                Egal("f".into()),
                Egal("g".into()),
                Saut(1),
            ]
        );
    }

    #[test]
    fn ajout_et_retrait() {
        assert_eq!(
            ecarts("un\ndeux", "un\ndeux\ntrois"),
            vec![
                Egal("un".into()),
                Egal("deux".into()),
                Ajoute("trois".into())
            ]
        );
        assert_eq!(ecarts("x", ""), vec![Retire("x".into())]);
        assert_eq!(ecarts("", "y"), vec![Ajoute("y".into())]);
        // Rien ne change : tout est tu.
        assert_eq!(ecarts("même", "même"), vec![Saut(1)]);
    }
}
