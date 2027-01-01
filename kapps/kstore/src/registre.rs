//! Registre des back-ends : qui est là, ce qu'il sait faire, et le texte des
//! diagnostics. Le back-end de démonstration n'y entre que sur demande
//! explicite (`--demo`, essais).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::backend::{Backend, BackendStatus};
use crate::capacites::Capabilities;
use crate::erreur::BackendError;
use crate::langue::{t, tf};
use crate::modele::BackendId;

#[derive(Default, Clone)]
pub struct Registre {
    backends: Vec<Arc<dyn Backend>>,
}

/// Ligne de diagnostic d'un back-end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticBackend {
    pub id: BackendId,
    pub name: String,
    pub status: Result<BackendStatus, BackendError>,
    pub capabilities: Capabilities,
}

impl DiagnosticBackend {
    pub fn demo(&self) -> bool {
        self.id.est_demo() || self.status.as_ref().is_ok_and(|s| s.demo)
    }
}

impl Registre {
    pub fn vide() -> Self {
        Self::default()
    }

    /// Back-ends réels de la machine (pacman ; Flatpak et AppImage
    /// suivent).
    pub fn systeme() -> Self {
        let mut r = Self::vide();
        if let Some(p) = crate::pacman::PacmanBackend::detecter() {
            r.ajouter(Arc::new(p)).expect("registre vide");
        }
        r
    }

    /// La démonstration seule : essais indépendants de la machine.
    pub fn demo_seule() -> Self {
        let mut r = Self::vide();
        r.ajouter(Arc::new(crate::fixture::FixtureBackend::nouveau()))
            .expect("registre vide");
        r
    }

    /// Back-ends réels plus la démonstration (`--demo`).
    pub fn avec_demo() -> Self {
        let mut r = Self::systeme();
        r.ajouter(Arc::new(crate::fixture::FixtureBackend::nouveau()))
            .expect("la démonstration n'est pas déjà inscrite");
        r
    }

    /// Inscrit un back-end ; refuse un second back-end de même famille (un
    /// seul chemin d'exécution par gestionnaire).
    pub fn ajouter(&mut self, b: Arc<dyn Backend>) -> Result<(), BackendError> {
        let id = b.id();
        if self.get(id).is_some() {
            return Err(BackendError::autre(format!(
                "{} : double inscription",
                id.as_str()
            )));
        }
        self.backends.push(b);
        Ok(())
    }

    pub fn get(&self, id: BackendId) -> Option<&Arc<dyn Backend>> {
        self.backends.iter().find(|b| b.id() == id)
    }

    pub fn tous(&self) -> impl Iterator<Item = &Arc<dyn Backend>> {
        self.backends.iter()
    }

    pub fn est_vide(&self) -> bool {
        self.backends.is_empty()
    }

    /// Le registre contient-il des données fictives ?
    pub fn contient_demo(&self) -> bool {
        self.backends.iter().any(|b| b.id().est_demo())
    }

    /// Sonde chaque back-end (non destructif).
    pub fn diagnostics(&self) -> Vec<DiagnosticBackend> {
        self.backends
            .iter()
            .map(|b| DiagnosticBackend {
                id: b.id(),
                name: b.id().nom().to_string(),
                status: b.probe(),
                capabilities: b.capabilities(),
            })
            .collect()
    }

    /// Diagnostics en texte (page Diagnostics, `--diagnostics`).
    pub fn texte_diagnostics(&self) -> String {
        let mut out = format!("{} {}\n\n{}\n", crate::NOM, crate::VERSION, t("Back-ends"));
        let diags = self.diagnostics();
        if diags.is_empty() {
            out.push_str("  ");
            out.push_str(t("Aucun back-end disponible."));
            out.push('\n');
        }
        for d in diags {
            let etat = match &d.status {
                Ok(s) if s.available => {
                    let mut e = t("disponible").to_string();
                    if let Some(v) = &s.version {
                        e.push_str(", ");
                        e.push_str(&tf("version {}", &[v]));
                    }
                    e
                }
                Ok(s) => format!(
                    "{}{}",
                    t("indisponible"),
                    s.detail
                        .as_deref()
                        .map(|d| format!(" ({d})"))
                        .unwrap_or_default()
                ),
                Err(e) => format!("{} ({e})", t("indisponible")),
            };
            out.push_str(&format!("  {} — {etat}\n", d.name));
            if d.demo() {
                out.push_str("    ");
                out.push_str(t(
                    "démonstration : données fictives, aucune opération réelle",
                ));
                out.push('\n');
            }
            out.push_str("    ");
            out.push_str(&tf("capacités : {}", &[&d.capabilities.texte()]));
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systeme_sans_demo() {
        assert!(!Registre::systeme().contient_demo());
        assert!(Registre::avec_demo().contient_demo());
        assert!(
            Registre::vide()
                .texte_diagnostics()
                .contains("Aucun back-end disponible.")
        );
    }

    #[test]
    fn demo_dite_dans_les_diagnostics() {
        let r = Registre::demo_seule();
        assert!(r.contient_demo());
        let diags = r.diagnostics();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].demo());
        let txt = r.texte_diagnostics();
        assert!(txt.contains("Démonstration (fixture)"), "{txt}");
        assert!(txt.contains("données fictives"), "{txt}");
    }

    #[test]
    fn double_inscription_refusee() {
        let mut r = Registre::demo_seule();
        let e = r
            .ajouter(Arc::new(crate::fixture::FixtureBackend::nouveau()))
            .unwrap_err();
        assert_eq!(e.code(), crate::ErrorCode::Other);
        assert_eq!(r.tous().count(), 1);
    }
}
