//! Analyse d'une expression.
//!
//! Priorités, de la plus faible à la plus forte : `+ −`, puis
//! `× ÷ mod` et la multiplication implicite (`2π`, `3(1+2)`), puis le signe,
//! puis `^` (à droite d'abord : `2^3^2 = 2^9`, `−2^2 = −4`), puis `! % ² ³`.
//!
//! Décimales : le point partout. Avec la virgule décimale
//! ([`Syntaxe::virgule`]), `1,5` est un nombre et `;` sépare les arguments ;
//! sinon la virgule les sépare.

use crate::erreur::{Erreur, Genre};

/// Longueur maximale d'une source (octets) : borne aussi la profondeur de
/// l'arbre, donc la pile.
pub const LONGUEUR: usize = 2000;
/// Imbrication maximale (parenthèses, signes, puissances).
const PROFONDEUR: usize = 100;

/// Espace fine insécable entre les milliers d'un nombre affiché.
pub const MILLIERS: char = '\u{202f}';

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Syntaxe {
    /// La virgule est décimale ; `;` sépare les arguments.
    pub virgule: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Plus,
    Moins,
    Fois,
    Divise,
    Modulo,
    Puissance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fonction {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Ln,
    Log,
    Log2,
    Exp,
    Racine,
    RacineCubique,
    Abs,
    Plancher,
    Plafond,
    Arrondi,
    Min,
    Max,
    Arrangements,
    Combinaisons,
}

impl Fonction {
    pub fn nom(self) -> &'static str {
        use Fonction::*;
        match self {
            Sin => "sin",
            Cos => "cos",
            Tan => "tan",
            Asin => "asin",
            Acos => "acos",
            Atan => "atan",
            Sinh => "sinh",
            Cosh => "cosh",
            Tanh => "tanh",
            Asinh => "asinh",
            Acosh => "acosh",
            Atanh => "atanh",
            Ln => "ln",
            Log => "log",
            Log2 => "log2",
            Exp => "exp",
            Racine => "√",
            RacineCubique => "∛",
            Abs => "abs",
            Plancher => "floor",
            Plafond => "ceil",
            Arrondi => "round",
            Min => "min",
            Max => "max",
            Arrangements => "npr",
            Combinaisons => "ncr",
        }
    }

    /// Nombre d'arguments accepté (bornes comprises).
    fn arite(self) -> (usize, usize) {
        use Fonction::*;
        match self {
            // log(x) en base 10, log(x ; b) en base b ; arrondi à n décimales.
            Log | Arrondi => (1, 2),
            Min | Max => (1, 16),
            Arrangements | Combinaisons => (2, 2),
            _ => (1, 1),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Nombre(f64),
    X,
    Ans,
    Oppose(Box<Expr>),
    Operation(Op, Box<Expr>, Box<Expr>),
    Factorielle(Box<Expr>),
    /// `10 %` : un centième, ou une part de l'autre terme après `+` et `−`.
    Pourcent(Box<Expr>),
    Appel(Fonction, Vec<Expr>),
}

/// Ce qu'un nom désigne.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Nom {
    Fonction(Fonction),
    Constante(f64),
    X,
    Ans,
    Modulo,
}

/// Noms reconnus, en minuscules.
const NOMS: &[(&str, Nom)] = {
    use Fonction::*;
    &[
        ("sin", Nom::Fonction(Sin)),
        ("cos", Nom::Fonction(Cos)),
        ("tan", Nom::Fonction(Tan)),
        ("asin", Nom::Fonction(Asin)),
        ("arcsin", Nom::Fonction(Asin)),
        ("acos", Nom::Fonction(Acos)),
        ("arccos", Nom::Fonction(Acos)),
        ("atan", Nom::Fonction(Atan)),
        ("arctan", Nom::Fonction(Atan)),
        ("sinh", Nom::Fonction(Sinh)),
        ("cosh", Nom::Fonction(Cosh)),
        ("tanh", Nom::Fonction(Tanh)),
        ("asinh", Nom::Fonction(Asinh)),
        ("acosh", Nom::Fonction(Acosh)),
        ("atanh", Nom::Fonction(Atanh)),
        ("ln", Nom::Fonction(Ln)),
        ("log", Nom::Fonction(Log)),
        ("log2", Nom::Fonction(Log2)),
        ("exp", Nom::Fonction(Exp)),
        ("sqrt", Nom::Fonction(Racine)),
        ("rac", Nom::Fonction(Racine)),
        ("cbrt", Nom::Fonction(RacineCubique)),
        ("abs", Nom::Fonction(Abs)),
        ("floor", Nom::Fonction(Plancher)),
        ("ceil", Nom::Fonction(Plafond)),
        ("round", Nom::Fonction(Arrondi)),
        ("min", Nom::Fonction(Min)),
        ("max", Nom::Fonction(Max)),
        ("npr", Nom::Fonction(Arrangements)),
        ("ncr", Nom::Fonction(Combinaisons)),
        ("pi", Nom::Constante(std::f64::consts::PI)),
        ("π", Nom::Constante(std::f64::consts::PI)),
        ("tau", Nom::Constante(std::f64::consts::TAU)),
        ("τ", Nom::Constante(std::f64::consts::TAU)),
        ("phi", Nom::Constante(std::f64::consts::GOLDEN_RATIO)),
        ("φ", Nom::Constante(std::f64::consts::GOLDEN_RATIO)),
        ("e", Nom::Constante(std::f64::consts::E)),
        ("x", Nom::X),
        ("ans", Nom::Ans),
        ("mod", Nom::Modulo),
    ]
};

#[derive(Debug, Clone, PartialEq)]
enum Jeton {
    Nombre(f64),
    Nom(Nom),
    Op(char),
    Ouvrante,
    Fermante,
    Separateur,
}

fn lire_jetons(src: &str, s: Syntaxe) -> Result<Vec<(usize, Jeton)>, Erreur> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = src[i..].chars().next() {
        let debut = i;
        let decimal = |c: char| c == '.' || (s.virgule && c == ',');
        let suit = src[i + c.len_utf8()..].chars().next();
        if c.is_whitespace() {
            i += c.len_utf8();
        } else if c.is_ascii_digit() || (decimal(c) && suit.is_some_and(|d| d.is_ascii_digit())) {
            let (n, fin) = lire_nombre(src, i, &decimal)?;
            out.push((debut, Jeton::Nombre(n)));
            i = fin;
        } else if c.is_alphabetic() {
            let fin = src[i..]
                .find(|c: char| !c.is_alphabetic())
                .map_or(src.len(), |n| i + n);
            i = lire_noms(src, i, fin, &mut out)?;
        } else {
            i += c.len_utf8();
            let j = match c {
                '+' => Jeton::Op('+'),
                '-' | '−' | '–' => Jeton::Op('-'),
                '*' if src[i..].starts_with('*') => {
                    i += 1;
                    Jeton::Op('^')
                }
                '*' | '×' | '·' | '⋅' => Jeton::Op('*'),
                '/' | '÷' | ':' => Jeton::Op('/'),
                '^' => Jeton::Op('^'),
                '!' => Jeton::Op('!'),
                '%' => Jeton::Op('%'),
                '²' => Jeton::Op('²'),
                '³' => Jeton::Op('³'),
                '√' => Jeton::Nom(Nom::Fonction(Fonction::Racine)),
                '∛' => Jeton::Nom(Nom::Fonction(Fonction::RacineCubique)),
                '(' => Jeton::Ouvrante,
                ')' => Jeton::Fermante,
                ';' => Jeton::Separateur,
                ',' if !s.virgule => Jeton::Separateur,
                _ => return Err(Erreur::en(Genre::Inattendu(c), debut)),
            };
            out.push((debut, j));
        }
    }
    Ok(out)
}

fn lire_nombre(
    src: &str,
    debut: usize,
    decimal: &dyn Fn(char) -> bool,
) -> Result<(f64, usize), Erreur> {
    let mut texte = String::new();
    let mut point = false;
    let mut i = debut;
    while let Some(c) = src[i..].chars().next() {
        if c.is_ascii_digit() {
            texte.push(c);
        } else if decimal(c) {
            if point {
                return Err(Erreur::en(Genre::NombreInvalide, i));
            }
            point = true;
            texte.push('.');
        } else if c == MILLIERS
            && !point
            && src[i + c.len_utf8()..].starts_with(|c: char| c.is_ascii_digit())
        {
            // Résultat affiché puis recopié : `12 345`.
        } else {
            break;
        }
        i += c.len_utf8();
    }
    // Exposant : `e` suivi d'un chiffre, signe permis (`1e-3`) ; sinon `e`
    // est la constante (`2e` = 2 × e).
    let reste = &src[i..];
    if let Some(r) = reste.strip_prefix(['e', 'E']) {
        let signe = r.starts_with(['+', '-']);
        let chiffres = &r[usize::from(signe)..];
        let n = chiffres.bytes().take_while(u8::is_ascii_digit).count();
        if n > 0 {
            let fin = 1 + usize::from(signe) + n;
            texte.push_str(&reste[..fin]);
            i += fin;
        }
    }
    let n: f64 = texte
        .parse()
        .map_err(|_| Erreur::en(Genre::NombreInvalide, debut))?;
    if n.is_finite() {
        Ok((n, i))
    } else {
        Err(Erreur::en(Genre::TropGrand, debut))
    }
}

/// Noms collés (`2xsin(x)`, `2pix`) : le plus long nom connu d'abord.
/// Rend l'octet où reprendre.
fn lire_noms(
    src: &str,
    debut: usize,
    fin: usize,
    out: &mut Vec<(usize, Jeton)>,
) -> Result<usize, Erreur> {
    let mut i = debut;
    while i < fin {
        // `log2(` porte un chiffre : essayé avant les lettres seules.
        if src[i..].to_lowercase().starts_with("log2(") {
            out.push((i, Jeton::Nom(Nom::Fonction(Fonction::Log2))));
            return Ok(i + 4);
        }
        let mot = &src[i..fin];
        let trouve = NOMS
            .iter()
            .filter(|(n, _)| {
                mot.len() >= n.len()
                    && mot.is_char_boundary(n.len())
                    && mot[..n.len()].to_lowercase() == **n
            })
            .max_by_key(|(n, _)| n.len());
        let Some((n, nom)) = trouve else {
            return Err(Erreur::en(Genre::Inconnu(mot.to_string()), i));
        };
        out.push((i, Jeton::Nom(*nom)));
        i += n.len();
    }
    Ok(fin)
}

struct Analyseur {
    jetons: Vec<(usize, Jeton)>,
    i: usize,
    profondeur: usize,
    fin: usize,
}

pub fn analyser(src: &str, s: Syntaxe) -> Result<Expr, Erreur> {
    if src.len() > LONGUEUR {
        return Err(Erreur::en(Genre::TropLongue, LONGUEUR.min(src.len())));
    }
    let jetons = lire_jetons(src, s)?;
    if jetons.is_empty() {
        return Err(Erreur::en(Genre::Vide, 0));
    }
    let mut a = Analyseur {
        jetons,
        i: 0,
        profondeur: 0,
        fin: src.len(),
    };
    let e = a.somme()?;
    match a.jetons.get(a.i) {
        None => Ok(e),
        Some((p, _)) => {
            let c = src[*p..].chars().next().unwrap_or(' ');
            Err(Erreur::en(Genre::Inattendu(c), *p))
        }
    }
}

impl Analyseur {
    fn voir(&self) -> Option<&Jeton> {
        self.jetons.get(self.i).map(|(_, j)| j)
    }

    fn op(&mut self, choix: &[char]) -> Option<char> {
        match self.voir() {
            Some(Jeton::Op(c)) if choix.contains(c) => {
                let c = *c;
                self.i += 1;
                Some(c)
            }
            _ => None,
        }
    }

    fn descendre(&mut self) -> Result<(), Erreur> {
        self.profondeur += 1;
        if self.profondeur > PROFONDEUR {
            let p = self.jetons.get(self.i).map_or(self.fin, |(p, _)| *p);
            return Err(Erreur::en(Genre::TropLongue, p));
        }
        Ok(())
    }

    fn somme(&mut self) -> Result<Expr, Erreur> {
        let mut g = self.produit()?;
        while let Some(c) = self.op(&['+', '-']) {
            let d = self.produit()?;
            let op = if c == '+' { Op::Plus } else { Op::Moins };
            g = Expr::Operation(op, Box::new(g), Box::new(d));
        }
        Ok(g)
    }

    fn produit(&mut self) -> Result<Expr, Erreur> {
        let mut g = self.signe()?;
        loop {
            let op = match self.voir() {
                Some(Jeton::Op('*')) => Some(Op::Fois),
                Some(Jeton::Op('/')) => Some(Op::Divise),
                Some(Jeton::Nom(Nom::Modulo)) => Some(Op::Modulo),
                // Implicite devant un nom ou une parenthèse, jamais devant un
                // nombre : `2 3` est une faute de frappe.
                Some(Jeton::Nom(_) | Jeton::Ouvrante) => None,
                _ => return Ok(g),
            };
            if op.is_some() {
                self.i += 1;
            }
            let d = self.signe()?;
            g = Expr::Operation(op.unwrap_or(Op::Fois), Box::new(g), Box::new(d));
        }
    }

    fn signe(&mut self) -> Result<Expr, Erreur> {
        match self.op(&['+', '-']) {
            Some(c) => {
                self.descendre()?;
                let e = self.signe()?;
                self.profondeur -= 1;
                Ok(if c == '-' {
                    Expr::Oppose(Box::new(e))
                } else {
                    e
                })
            }
            None => self.puissance(),
        }
    }

    fn puissance(&mut self) -> Result<Expr, Erreur> {
        let base = self.suffixe()?;
        if self.op(&['^']).is_none() {
            return Ok(base);
        }
        self.descendre()?;
        let exposant = self.signe()?;
        self.profondeur -= 1;
        Ok(Expr::Operation(
            Op::Puissance,
            Box::new(base),
            Box::new(exposant),
        ))
    }

    fn suffixe(&mut self) -> Result<Expr, Erreur> {
        let mut e = self.atome()?;
        let mut suite = 0;
        while let Some(c) = self.op(&['!', '%', '²', '³']) {
            suite += 1;
            if suite > PROFONDEUR {
                return Err(Erreur::en(Genre::TropLongue, self.fin));
            }
            e = match c {
                '!' => Expr::Factorielle(Box::new(e)),
                '%' => Expr::Pourcent(Box::new(e)),
                c => Expr::Operation(
                    Op::Puissance,
                    Box::new(e),
                    Box::new(Expr::Nombre(if c == '²' { 2.0 } else { 3.0 })),
                ),
            };
        }
        Ok(e)
    }

    fn atome(&mut self) -> Result<Expr, Erreur> {
        let Some((p, j)) = self.jetons.get(self.i).cloned() else {
            return Err(Erreur::en(Genre::Incomplete, self.fin));
        };
        self.i += 1;
        match j {
            Jeton::Nombre(n) => Ok(Expr::Nombre(n)),
            Jeton::Nom(Nom::Constante(c)) => Ok(Expr::Nombre(c)),
            Jeton::Nom(Nom::X) => Ok(Expr::X),
            Jeton::Nom(Nom::Ans) => Ok(Expr::Ans),
            Jeton::Nom(Nom::Fonction(f)) => self.appel(f, p),
            Jeton::Ouvrante => {
                self.descendre()?;
                let e = self.somme()?;
                self.fermer()?;
                self.profondeur -= 1;
                Ok(e)
            }
            Jeton::Nom(Nom::Modulo) => Err(Erreur::en(Genre::Inattendu('m'), p)),
            Jeton::Op(c) => Err(Erreur::en(Genre::Inattendu(c), p)),
            Jeton::Fermante => Err(Erreur::en(Genre::Inattendu(')'), p)),
            Jeton::Separateur => Err(Erreur::en(Genre::Inattendu(';'), p)),
        }
    }

    /// Parenthèse fermante ; à la fin de la source, elle est sous-entendue.
    fn fermer(&mut self) -> Result<(), Erreur> {
        match self.voir() {
            Some(Jeton::Fermante) => {
                self.i += 1;
                Ok(())
            }
            None => Ok(()),
            Some(_) => {
                let p = self.jetons[self.i].0;
                Err(Erreur::en(Genre::Parenthese(")".into()), p))
            }
        }
    }

    fn appel(&mut self, f: Fonction, p: usize) -> Result<Expr, Erreur> {
        self.descendre()?;
        let e = match self.voir() {
            Some(Jeton::Ouvrante) => {
                self.i += 1;
                let mut args = vec![self.somme()?];
                while self.voir() == Some(&Jeton::Separateur) {
                    self.i += 1;
                    args.push(self.somme()?);
                }
                self.fermer()?;
                let (min, max) = f.arite();
                if !(min..=max).contains(&args.len()) {
                    return Err(Erreur::en(Genre::Arguments(f.nom().into()), p));
                }
                Expr::Appel(f, args)
            }
            // `√9` et `√x` se passent de parenthèse ; `sin 30` non : on ne
            // saurait pas où s'arrête l'argument.
            Some(_) if matches!(f, Fonction::Racine | Fonction::RacineCubique) => {
                Expr::Appel(f, vec![self.atome()?])
            }
            None => return Err(Erreur::en(Genre::Incomplete, self.fin)),
            Some(_) => return Err(Erreur::en(Genre::Parenthese(f.nom().into()), p)),
        };
        self.profondeur -= 1;
        Ok(e)
    }
}
