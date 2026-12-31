//! Générateur de données synthétiques reproductibles.
//!
//! Pour les tests et les benchmarks : un générateur pseudo-aléatoire
//! déterministe (LCG, graine explicite), un corpus multilingue FR/EN de
//! titres et de descripteurs plausibles, et des fabriques d'événements,
//! de contextes et de requêtes de décision. Aucune dépendance externe :
//! la reproductibilité prime la qualité statistique.
//!
//! Activé par la fonction `generateur` de `cortex-core`.

use crate::decision::{Choix, GenreDecision, RequeteDecision};
use crate::evenement::{EcranId, EspaceId, Evenement, EvenementGenre, FenetreId};
use crate::ids::{IdEvenement, ReferenceOpaque};
use crate::valeur::{DeCouples, Traits, Valeur};

/// Générateur pseudo-aléatoire déterministe (PCG-like, 64 bits).
#[derive(Debug, Clone)]
pub struct Aleatoire(pub u64);

impl Aleatoire {
    /// Nouveau générateur depuis une graine.
    pub fn nouveau(graine: u64) -> Self {
        Aleatoire(graine ^ 0x9e3779b97f4a7c15)
    }

    /// Prochain entier 64 bits.
    pub fn u64(&mut self) -> u64 {
        // xorshift64* : période complète, reproductible, sans dépendance.
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    /// Prochain flottant dans `[0, 1)`.
    pub fn f64(&mut self) -> f64 {
        (self.u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Entier dans `[0, n)` ; renvoie 0 si `n == 0`.
    pub fn sous(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.u64() % n as u64) as usize
        }
    }

    /// Élément d'une tranche.
    pub fn element<'a, T>(&mut self, tranche: &'a [T]) -> &'a T {
        &tranche[self.sous(tranche.len())]
    }
}

/// Applications plausibles d'un bureau de développement.
pub const APPLICATIONS: &[&str] = &[
    "org.qutebrowser.qutebrowser",
    "Alacritty",
    "code",
    "thunar",
    "obsidian",
    "Signal",
];

/// Titres de fenêtres et d'onglets, FR et EN mêlés.
pub const TITRES: &[&str] = &[
    "Documentation Rust — std::sync",
    "The Rust Programming Language",
    "cargo doc — Guide de référence",
    "Wayland protocol documentation",
    "Smithay — compositor library",
    "Comparatif SSD NVMe — 3 modèles",
    "Test SSD Samsung 990 Pro",
    "ASUS - Fiche produit SSD",
    "Le Monde — À la une",
    "Hacker News",
    "Notes de réunion — Cortex",
    "Kubernetes concepts — Services",
    "tokio — runtime asynchrone Rust",
    "Mesures p95 — tableau de bord",
    "Recette — gratin dauphinois",
];

/// Descripteurs sémantiques d'onglets (extraits volontairement indexés).
pub const DESCRIPTEURS: &[&str] = &[
    "documentation du langage rust std sync arc mutex thread safety",
    "guide d'installation de cargo crates dépendances registre",
    "protocole wayland compositeur surfaces surfaces entrées sorties",
    "comparatif de disques ssd nvme performances prix capacité",
    "actualités journal quotidien politique société international",
    "service kubernetes déploiement cluster réseau ingress pod",
    "runtime asynchrone rust tokio tâches futures canaux timers",
    "recette de cuisine gratin pommes de terre fromage four",
];

/// Genres d'actions utilisateur plausibles.
pub const ACTIONS: &[&str] = &[
    "ouvrir_terminal",
    "ouvrir_editeur",
    "changer_espace",
    "regrouper_onglets",
    "chercher_fichier",
    "verrouiller_session",
];

/// Génère un corpus d'onglets synthétiques : références, titres, groupes.
pub fn onglets(graine: u64, n: usize) -> Vec<(ReferenceOpaque, &'static str, &'static str)> {
    let mut a = Aleatoire::nouveau(graine);
    (0..n)
        .map(|i| {
            (
                ReferenceOpaque::nouvelle(format!("frost:tab/gen{i}")).unwrap(),
                *a.element(TITRES),
                *a.element(DESCRIPTEURS),
            )
        })
        .collect()
}

/// Génère une séquence d'événements de bureau synthétiques, cohérente
/// (fermetures référencent des fenêtres ouvertes).
pub fn evenements_bureau(graine: u64, n: usize) -> Vec<Evenement> {
    let mut a = Aleatoire::nouveau(graine);
    let mut vivantes: Vec<FenetreId> = Vec::new();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let ouvrir = vivantes.is_empty() || a.f64() < 0.6;
        if ouvrir {
            let f = FenetreId(1000 + a.u64() % 10_000);
            vivantes.push(f);
            out.push(Evenement::nouvelle(
                IdEvenement(i as u64),
                "hyprdesk",
                EvenementGenre::FenetreOuverte {
                    fenetre: f,
                    application: Some((*a.element(APPLICATIONS)).to_string()),
                    titre: Some((*a.element(TITRES)).to_string()),
                    espace: Some(EspaceId(1 + a.sous(6) as u64)),
                    ecran: Some(EcranId(if a.f64() < 0.5 { "DP-1" } else { "DP-2" }.into())),
                },
            ));
        } else {
            let idx = a.sous(vivantes.len());
            let f = vivantes.remove(idx);
            out.push(Evenement::nouvelle(
                IdEvenement(i as u64),
                "hyprdesk",
                EvenementGenre::FenetreFermee { fenetre: f },
            ));
        }
    }
    out
}

/// Génère une requête de décision synthétique avec `k` choix plausibles.
pub fn requete_decision(graine: u64, k: usize) -> RequeteDecision {
    let mut a = Aleatoire::nouveau(graine);
    let mut choix: Vec<Choix> = [
        "group_tabs",
        "compare_products",
        "create_workspace",
        "open_terminal",
        "ignore",
    ]
    .iter()
    .take(k.max(2))
    .map(|c| Choix {
        id: (*c).to_string(),
        etiquette: None,
        sensible: *c == "open_terminal",
        meta: Traits::de([("cout", Valeur::Entier(1))]),
    })
    .collect();
    if choix.len() > k {
        choix.truncate(k);
    }
    let mut r = RequeteDecision::nouvelle("kinesis-frost", GenreDecision::SuggestionAction, choix);
    r.context = Traits::de([
        ("tab_count", Valeur::Entier(2 + a.sous(40) as i64)),
        ("similarity", Valeur::Nombre(a.f64())),
        ("activity", Valeur::Texte((*a.element(ACTIONS)).to_string())),
    ]);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministe_par_graine() {
        let mut a1 = Aleatoire::nouveau(42);
        let mut a2 = Aleatoire::nouveau(42);
        for _ in 0..100 {
            assert_eq!(a1.u64(), a2.u64());
        }
        let mut a3 = Aleatoire::nouveau(43);
        assert_ne!(Aleatoire::nouveau(42).u64(), a3.u64());
    }

    #[test]
    fn evenements_coherents() {
        for graine in [1u64, 7, 12345] {
            let evts = evenements_bureau(graine, 200);
            assert_eq!(evts.len(), 200);
            // Les fermetures référencent toujours des fenêtres ouvertes
            // plus tôt dans la séquence (invariant du générateur).
            let mut ouvertes: Vec<u64> = Vec::new();
            for e in &evts {
                match &e.genre {
                    EvenementGenre::FenetreOuverte { fenetre, .. } => ouvertes.push(fenetre.0),
                    EvenementGenre::FenetreFermee { fenetre } => {
                        assert!(ouvertes.contains(&fenetre.0), "fermeture sans ouverture");
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn requetes_bornees() {
        let r = requete_decision(9, 3);
        assert_eq!(r.choices.len(), 3);
        assert!(r.context.contains_key("tab_count"));
    }
}
