//! Événements publiés par les applications clientes.
//!
//! Chaque application (bureau, navigateur, futur outil) publie les
//! événements de son domaine qui lui sont autorisés : fenêtres, espaces,
//! écrans côté bureau ; onglets et groupes côté navigateur. Les mises à
//! jour sont incrémentales — aucune interrogation permanente du système.
//!
//! Confidentialité : un événement marqué [`Evenement::prive`] (navigation
//! privée, profil isolé) est refusé par le service et ne laisse aucune
//! trace — ni cache, ni journal, ni apprentissage. L'application hôte
//! reste propriétaire de ses données ; elle n'envoie que des descripteurs
//! et des références opaques ([`ReferenceOpaque`]), jamais les contenus.

use crate::ids::{IdEvenement, IdProfil, ReferenceOpaque};
use serde::{Deserialize, Serialize};

/// Identifiant d'une fenêtre, tel que nommé par sa source (compositœur ou
/// navigateur) : opaque pour Cortex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct FenetreId(pub u64);

/// Identifiant d'un espace de travail, tel que nommé par sa source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct EspaceId(pub u64);

/// Identifiant d'un écran (connecteur ou nom logique : `DP-1`, `ecran-1`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct EcranId(pub String);

/// Genre d'événement, avec ses détails typés.
///
/// Sérialisé en MessagePack et JSON sous la forme
/// `{ "genre": "fenetre_ouverte", "details": { … } }` : le tag est stable,
/// l'ajout d'un genre est une extension compatible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "genre", content = "details", rename_all = "snake_case")]
pub enum EvenementGenre {
    /// Une fenêtre est apparue.
    FenetreOuverte {
        fenetre: FenetreId,
        application: Option<String>,
        titre: Option<String>,
        espace: Option<EspaceId>,
        ecran: Option<EcranId>,
    },
    /// Une fenêtre a disparu.
    FenetreFermee { fenetre: FenetreId },
    /// Une fenêtre a reçu le focus.
    FenetreActivee {
        fenetre: FenetreId,
        application: Option<String>,
        titre: Option<String>,
        espace: Option<EspaceId>,
        ecran: Option<EcranId>,
    },
    /// Le titre d'une fenêtre a changé (changement de document, de projet).
    FenetreRenommee { fenetre: FenetreId, titre: String },
    /// Une fenêtre a été déplacée ou re-disposée par l'utilisateur.
    FenetrePlacee {
        fenetre: FenetreId,
        espace: Option<EspaceId>,
        ecran: Option<EcranId>,
        disposition: Option<String>,
    },
    /// Un espace de travail est devenu actif sur un écran.
    EspaceActive {
        espace: EspaceId,
        nom: Option<String>,
        ecran: Option<EcranId>,
    },
    /// Un espace de travail a été créé.
    EspaceCree {
        espace: EspaceId,
        nom: Option<String>,
    },
    /// Un espace de travail a été fermé.
    EspaceFerme { espace: EspaceId },
    /// Un écran a été connecté ou rendu actif.
    EcranConnecte {
        ecran: EcranId,
        largeur: u32,
        hauteur: u32,
    },
    /// Un écran a été déconnecté.
    EcranDeconnecte { ecran: EcranId },
    /// Une application a été lancée.
    ApplicationLancee { application: String },
    /// Un onglet est apparu dans le navigateur (référence opaque, jamais d'URL).
    OngletOuvert {
        reference: ReferenceOpaque,
        titre: Option<String>,
        groupe: Option<ReferenceOpaque>,
    },
    /// Un onglet a disparu.
    OngletFerme { reference: ReferenceOpaque },
    /// Un onglet est devenu actif.
    OngletActif {
        reference: ReferenceOpaque,
        fenetre: Option<FenetreId>,
    },
    /// L'application fournit un descripteur sémantique d'un objet autorisé
    /// (titre de document, extrait volontairement indexé) — jamais un
    /// contenu complet : le service borne la taille et ne conserve que
    /// l'embedding.
    OngletDecrit {
        reference: ReferenceOpaque,
        descripteur: String,
    },
    /// L'utilisateur a effectué une action nommée (séquence d'habitudes).
    ActionEffectuee {
        action: String,
        reference: Option<ReferenceOpaque>,
    },
}

/// Un événement publié par une application cliente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evenement {
    /// Identifiant attribué à l'émission.
    pub id: IdEvenement,
    /// Estampille en millisecondes depuis l'époque Unix.
    pub estampille: u64,
    /// Application émettrice (`hyprdesk`, `kinesis`, `frost`…).
    pub application: String,
    /// Profil d'isolation, si l'application en déclare un.
    pub profil: Option<IdProfil>,
    /// Contexte privé (navigation privée, profil isolé) : le service refuse
    /// l'événement et ne conserve aucune trace.
    pub prive: bool,
    /// Genre et détails.
    pub genre: EvenementGenre,
}

impl Evenement {
    /// Construit un événement avec l'estampille courante.
    pub fn nouvelle(
        id: IdEvenement,
        application: impl Into<String>,
        genre: EvenementGenre,
    ) -> Self {
        Evenement {
            id,
            estampille: estampille_courante(),
            application: application.into(),
            profil: None,
            prive: false,
            genre,
        }
    }

    /// Attribue un profil d'isolation.
    pub fn avec_profil(mut self, profil: IdProfil) -> Self {
        self.profil = Some(profil);
        self
    }

    /// Marque l'événement comme privé : refusé par le service.
    pub fn prive(mut self) -> Self {
        self.prive = true;
        self
    }
}

/// Estampille courante en millisecondes depuis l'époque Unix.
pub fn estampille_courante() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_json() {
        let e = Evenement::nouvelle(
            IdEvenement(1),
            "hyprdesk",
            EvenementGenre::FenetreOuverte {
                fenetre: FenetreId(42),
                application: Some("org.qutebrowser.qutebrowser".into()),
                titre: Some("Documentation Rust".into()),
                espace: Some(EspaceId(2)),
                ecran: Some(EcranId("DP-1".into())),
            },
        );
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("fenetre_ouverte"));
        let e2: Evenement = serde_json::from_str(&json).unwrap();
        assert_eq!(e, e2);
    }

    #[test]
    fn evenement_prive_marque() {
        let e = Evenement::nouvelle(
            IdEvenement(2),
            "frost",
            EvenementGenre::OngletOuvert {
                reference: ReferenceOpaque::nouvelle("frost:tab/1").unwrap(),
                titre: None,
                groupe: None,
            },
        )
        .prive();
        assert!(e.prive);
    }
}
