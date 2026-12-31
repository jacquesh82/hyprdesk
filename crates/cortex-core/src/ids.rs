//! Identifiants partagés : requêtes, événements, profils, références opaques.
//!
//! Les échanges interapplications utilisent des références opaques : le
//! moteur ne reçoit jamais d'URL, de titre ou de contenu sans que l'application
//! hôte n'ait explicitement décidé de les transmettre.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Identifiant d'une requête IPC, attribué par le client : renvoyé dans la
/// réponse et utilisé pour l'annulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct IdRequete(pub u64);

/// Identifiant d'un événement, attribué à l'émission (monotone par source).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct IdEvenement(pub u64);

/// Identifiant d'un profil d'isolation (profil du navigateur, profil du
/// bureau) : l'apprentissage et les données sont isolés par profil.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct IdProfil(pub String);

impl IdProfil {
    /// Profil par défaut lorsqu'aucun n'est déclaré.
    pub fn par_defaut() -> Self {
        IdProfil("defaut".into())
    }
}

impl fmt::Display for IdProfil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Référence opaque à un objet d'une application (onglet, fenêtre, groupe…) :
/// reconnue par l'application qui l'a émise, jamais interprétée par Cortex.
///
/// Forme attendue : `genre:jeton` (ASCII, 256 caractères au plus) — par
/// exemple `frost:tab/9f3a…` ou `desktop:win/42`. Le jeton ne contient ni URL
/// ni titre : c'est une clé retournée par l'application, pas un contenu.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct ReferenceOpaque(pub String);

impl ReferenceOpaque {
    /// Construit une référence après validation : non vide, ASCII imprimable
    /// sans blanc, 256 caractères au plus.
    pub fn nouvelle(valeur: impl Into<String>) -> Resultat<Self> {
        let valeur = valeur.into();
        if valeur.is_empty() || valeur.len() > 256 {
            return Err(Erreur::Autre("référence opaque vide ou trop longue".into()));
        }
        if !valeur
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b' ' && b != b'"' && b != b'\\')
        {
            return Err(Erreur::Autre(format!(
                "caractère interdit dans la référence opaque : {valeur:?}"
            )));
        }
        Ok(ReferenceOpaque(valeur))
    }
}

impl fmt::Display for ReferenceOpaque {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

use crate::erreur::{Erreur, Resultat};
