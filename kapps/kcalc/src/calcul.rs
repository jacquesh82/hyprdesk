//! Valeur d'une expression, en `f64`.
//!
//! Les bruits d'arrondi qui n'ont pas de sens pour une personne sont effacés :
//! `0,1 + 0,2 − 0,3` et `sin(π)` valent 0, `tan(90°)` est une erreur.

use crate::analyse::{Expr, Fonction, Op};
use crate::erreur::{Erreur, Genre};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Angle {
    #[default]
    Degres,
    Radians,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Contexte {
    pub angle: Angle,
    /// Dernier résultat.
    pub ans: Option<f64>,
    /// Abscisse, dans un graphe.
    pub x: Option<f64>,
}

fn domaine<T>(f: Fonction) -> Result<T, Erreur> {
    Err(Erreur::calcul(Genre::Domaine(f.nom().into())))
}

fn fini(v: f64) -> Result<f64, Erreur> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Erreur::calcul(Genre::TropGrand))
    }
}

/// Somme : un reste sous la précision des termes est un zéro.
fn somme(a: f64, b: f64) -> f64 {
    let s = a + b;
    if s.abs() < 5e-16 * a.abs().max(b.abs()) {
        0.0
    } else {
        s
    }
}

impl Expr {
    pub fn valeur(&self, ctx: &Contexte) -> Result<f64, Erreur> {
        fini(match self {
            Expr::Nombre(n) => *n,
            Expr::X => ctx
                .x
                .ok_or_else(|| Erreur::calcul(Genre::SansValeur("x".into())))?,
            Expr::Ans => ctx
                .ans
                .ok_or_else(|| Erreur::calcul(Genre::SansValeur("ans".into())))?,
            Expr::Oppose(e) => -e.valeur(ctx)?,
            Expr::Factorielle(e) => factorielle(e.valeur(ctx)?)?,
            Expr::Pourcent(e) => e.valeur(ctx)? / 100.0,
            Expr::Operation(..) => self.chaine(ctx)?,
            Expr::Appel(f, args) => {
                let v = args
                    .iter()
                    .map(|a| a.valeur(ctx))
                    .collect::<Result<Vec<_>, _>>()?;
                appel(*f, &v, ctx.angle)?
            }
        })
    }

    /// Opérations enchaînées vers la gauche (`1+2+3+…`) : en boucle, une
    /// longue somme ne creuse pas la pile.
    fn chaine(&self, ctx: &Contexte) -> Result<f64, Erreur> {
        let mut suite = Vec::new();
        let mut e = self;
        while let Expr::Operation(op, g, d) = e {
            suite.push((*op, d));
            e = g;
        }
        let mut v = e.valeur(ctx)?;
        for (op, d) in suite.into_iter().rev() {
            v = fini(operation(op, v, d, ctx)?)?;
        }
        Ok(v)
    }
}

fn operation(op: Op, a: f64, d: &Expr, ctx: &Contexte) -> Result<f64, Erreur> {
    // `200 + 10 %` : dix pour cent de 200, comme sur une calculatrice de poche.
    let b = match (op, d) {
        (Op::Plus | Op::Moins, Expr::Pourcent(p)) => a * p.valeur(ctx)? / 100.0,
        _ => d.valeur(ctx)?,
    };
    Ok(match op {
        Op::Plus => somme(a, b),
        Op::Moins => somme(a, -b),
        Op::Fois => a * b,
        Op::Divise | Op::Modulo if b == 0.0 => {
            return Err(Erreur::calcul(Genre::DivisionParZero));
        }
        Op::Divise => a / b,
        Op::Modulo => a.rem_euclid(b),
        Op::Puissance => puissance(a, b)?,
    })
}

fn puissance(a: f64, b: f64) -> Result<f64, Erreur> {
    if a == 0.0 && b < 0.0 {
        return Err(Erreur::calcul(Genre::DivisionParZero));
    }
    if a < 0.0 && b.fract() != 0.0 {
        return Err(Erreur::calcul(Genre::Domaine("^".into())));
    }
    Ok(a.powf(b))
}

fn factorielle(n: f64) -> Result<f64, Erreur> {
    if n < 0.0 || n.fract() != 0.0 {
        return Err(Erreur::calcul(Genre::Domaine("!".into())));
    }
    if n > 170.0 {
        return Err(Erreur::calcul(Genre::TropGrand));
    }
    Ok((1..=n as u32).map(f64::from).product())
}

/// Sinus et cosinus. En degrés, exacts sur les quarts de tour ; en radians,
/// un résultat sous la précision de l'argument est un zéro.
fn sin_cos(v: f64, angle: Angle) -> (f64, f64) {
    match angle {
        Angle::Degres => {
            let r = v.rem_euclid(360.0);
            if r % 90.0 == 0.0 {
                match (r / 90.0) as u8 {
                    0 => (0.0, 1.0),
                    1 => (1.0, 0.0),
                    2 => (0.0, -1.0),
                    _ => (-1.0, 0.0),
                }
            } else {
                r.to_radians().sin_cos()
            }
        }
        Angle::Radians => {
            let (s, c) = v.sin_cos();
            let net = |r: f64| {
                if v.abs() > 0.5 && r.abs() < 5e-16 * v.abs().max(1.0) {
                    0.0
                } else {
                    r
                }
            };
            (net(s), net(c))
        }
    }
}

fn appel(f: Fonction, v: &[f64], angle: Angle) -> Result<f64, Erreur> {
    use Fonction::*;
    let a = v[0];
    let rendu = |r: f64| match angle {
        Angle::Degres => r.to_degrees(),
        Angle::Radians => r,
    };
    Ok(match f {
        Sin => sin_cos(a, angle).0,
        Cos => sin_cos(a, angle).1,
        Tan => {
            let (s, c) = sin_cos(a, angle);
            if c == 0.0 {
                return domaine(f);
            }
            s / c
        }
        Asin | Acos if a.abs() > 1.0 => return domaine(f),
        Asin => rendu(a.asin()),
        Acos => rendu(a.acos()),
        Atan => rendu(a.atan()),
        Sinh => a.sinh(),
        Cosh => a.cosh(),
        Tanh => a.tanh(),
        Asinh => a.asinh(),
        Acosh if a < 1.0 => return domaine(f),
        Acosh => a.acosh(),
        Atanh if a.abs() >= 1.0 => return domaine(f),
        Atanh => a.atanh(),
        Ln | Log | Log2 if a <= 0.0 => return domaine(f),
        Ln => a.ln(),
        Log2 => a.log2(),
        Log => match v.get(1) {
            None => a.log10(),
            Some(&b) if b <= 0.0 || b == 1.0 => return domaine(f),
            // Les bases entières ont leur fonction, plus juste.
            Some(&10.0) => a.log10(),
            Some(&2.0) => a.log2(),
            Some(&b) => a.ln() / b.ln(),
        },
        Exp => a.exp(),
        Racine if a < 0.0 => return domaine(f),
        Racine => a.sqrt(),
        RacineCubique => a.cbrt(),
        Abs => a.abs(),
        Plancher => a.floor(),
        Plafond => a.ceil(),
        Arrondi => {
            let n = v.get(1).copied().unwrap_or(0.0);
            if n.fract() != 0.0 || n.abs() > 15.0 {
                return domaine(f);
            }
            let p = 10f64.powi(n as i32);
            (a * p).round() / p
        }
        Min => v.iter().copied().fold(f64::INFINITY, f64::min),
        Max => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        Arrangements | Combinaisons => {
            let k = v[1];
            if a < 0.0 || k < 0.0 || a.fract() != 0.0 || k.fract() != 0.0 {
                return domaine(f);
            }
            if k > a {
                return Ok(0.0);
            }
            // C(n, k) = C(n, n − k) : le plus petit des deux borne la boucle.
            let k = if f == Combinaisons { k.min(a - k) } else { k };
            if k > 10_000.0 {
                return Err(Erreur::calcul(Genre::TropGrand));
            }
            let mut r = 1.0;
            for i in 0..k as u32 {
                r *= a - f64::from(i);
                if f == Combinaisons {
                    r /= f64::from(i) + 1.0;
                }
            }
            if f == Combinaisons { r.round() } else { r }
        }
    })
}
