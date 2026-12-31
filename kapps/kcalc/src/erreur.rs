//! Erreurs d'analyse et de calcul. La position compte en octets dans la
//! source, sur un début de caractère.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Erreur {
    pub genre: Genre,
    /// Où, dans la source ; `None` pour une erreur de calcul.
    pub position: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Genre {
    Vide,
    /// L'expression s'arrête trop tôt (`2+`) : on est en train de la taper.
    Incomplete,
    Inattendu(char),
    NombreInvalide,
    Inconnu(String),
    /// Une fonction sans sa parenthèse.
    Parenthese(String),
    Arguments(String),
    TropLongue,
    DivisionParZero,
    /// Hors du domaine de la fonction (`√(−1)`, `ln(0)`).
    Domaine(String),
    TropGrand,
    /// `x` hors d'un graphe, `ans` sans résultat.
    SansValeur(String),
}

impl Erreur {
    pub fn en(genre: Genre, position: usize) -> Self {
        Self {
            genre,
            position: Some(position),
        }
    }

    pub fn calcul(genre: Genre) -> Self {
        Self {
            genre,
            position: None,
        }
    }

    /// Message, en français ou en anglais.
    pub fn message(&self, fr: bool) -> String {
        let l = |f: &str, e: &str| if fr { f.to_string() } else { e.to_string() };
        match &self.genre {
            Genre::Vide => l("Rien à calculer", "Nothing to calculate"),
            Genre::Incomplete => l("Expression incomplète", "Incomplete expression"),
            Genre::Inattendu(c) => {
                l("Caractère inattendu : ", "Unexpected character: ") + &c.to_string()
            }
            Genre::NombreInvalide => l("Nombre mal écrit", "Malformed number"),
            Genre::Inconnu(n) => l("Nom inconnu : ", "Unknown name: ") + n,
            Genre::Parenthese(n) => {
                l("Parenthèse attendue après ", "Parenthesis expected after ") + n
            }
            Genre::Arguments(n) => {
                l(
                    "Mauvais nombre d'arguments pour ",
                    "Wrong number of arguments for ",
                ) + n
            }
            Genre::TropLongue => l("Expression trop longue", "Expression too long"),
            Genre::DivisionParZero => l("Division par zéro", "Division by zero"),
            Genre::Domaine(n) => l("Hors du domaine de ", "Outside the domain of ") + n,
            Genre::TropGrand => l("Résultat trop grand", "Result too large"),
            Genre::SansValeur(n) => {
                if fr {
                    format!("{n} n'a pas de valeur ici")
                } else {
                    format!("{n} has no value here")
                }
            }
        }
    }
}
