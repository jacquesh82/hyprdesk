//! Valeurs typées des caractéristiques de contexte.
//!
//! Les caractéristiques circulent sur l'IPC et alimentent les moteurs de
//! décision : un dictionnaire ordonné ([`Traits`], `BTreeMap`) pour un
//! encodage stable, des valeurs fermées (entier, nombre, booléen, texte,
//! liste) plutôt qu'un blob JSON libre. Le texte d'une caractéristique
//! reste un descripteur autorisé par l'application hôte, jamais un contenu
//! de page.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Valeur d'une caractéristique de contexte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Valeur {
    Entier(i64),
    Nombre(f64),
    Booleen(bool),
    Texte(String),
    Liste(Vec<Valeur>),
}

impl Valeur {
    /// Lit la valeur comme nombre flottant (entiers et booléens convertis).
    pub fn comme_nombre(&self) -> Option<f64> {
        match self {
            Valeur::Entier(i) => Some(*i as f64),
            Valeur::Nombre(n) => Some(*n),
            Valeur::Booleen(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    /// Lit la valeur comme entier.
    pub fn comme_entier(&self) -> Option<i64> {
        match self {
            Valeur::Entier(i) => Some(*i),
            Valeur::Nombre(n) if n.fract() == 0.0 => Some(*n as i64),
            _ => None,
        }
    }

    /// Lit la valeur comme texte.
    pub fn comme_texte(&self) -> Option<&str> {
        match self {
            Valeur::Texte(t) => Some(t),
            _ => None,
        }
    }
}

/// Caractéristiques d'un contexte : dictionnaire ordonné nom → valeur.
pub type Traits = BTreeMap<String, Valeur>;

/// Prédicat d'absence de caractéristiques, pour les attributs serde.
pub fn est_vide(t: &Traits) -> bool {
    t.is_empty()
}

/// Construit un jeu de caractéristiques à partir de couples (`nom`, valeur).
///
/// ```
/// use cortex_core::valeur::{DeCouples, Traits, Valeur};
/// let t = Traits::de([
///     ("tab_count", Valeur::Entier(8)),
///     ("activity", Valeur::Texte("product_research".into())),
/// ]);
/// assert_eq!(t.len(), 2);
/// assert_eq!(t["tab_count"].comme_entier(), Some(8));
/// ```
pub trait DeCouples {
    fn de<I, S>(couples: I) -> Self
    where
        I: IntoIterator<Item = (S, Valeur)>,
        S: Into<String>;
}

impl DeCouples for Traits {
    fn de<I, S>(couples: I) -> Self
    where
        I: IntoIterator<Item = (S, Valeur)>,
        S: Into<String>,
    {
        couples.into_iter().map(|(k, v)| (k.into(), v)).collect()
    }
}
