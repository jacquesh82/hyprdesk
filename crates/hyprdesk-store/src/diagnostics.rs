//! Rapport de diagnostic (page Diagnostics, `--diagnostics`) : système,
//! outils et capacités détectés, back-ends actifs, état des caches,
//! erreurs récentes. Ne modifie rien.

use crate::chemins::Chemins;
use crate::config::Config;
use crate::detection::Detection;
use crate::erreur::taille;
use crate::langue::{nombre, t, tf};
use crate::registre::{DiagnosticBackend, Registre};
use crate::stockage::{Catalogue, ErreurPassee, EtatCatalogue, Historique};

#[derive(Debug, Clone)]
pub struct Rapport {
    pub detection: Detection,
    pub backends: Vec<DiagnosticBackend>,
    pub catalogue: Result<EtatCatalogue, String>,
    /// Base du catalogue mise de côté à l'ouverture (illisible).
    pub catalogue_refait: Option<std::path::PathBuf>,
    /// Collections AppStream indexées : fichier, back-end, composants, erreur.
    pub collections: Vec<crate::catalogue::CollectionIndexee>,
    /// pacman actif sans collection AppStream (archlinux-appstream-data).
    pub appstream_absent: bool,
    pub operations: Result<u64, String>,
    pub erreurs: Vec<ErreurPassee>,
    pub config: Option<String>,
    pub chemins: Chemins,
}

impl Rapport {
    /// Rassemble le rapport ; ouvre les bases (les crée si besoin, dans les
    /// dossiers de HyprStore seulement).
    pub fn rassembler(chemins: &Chemins, registre: &Registre) -> Self {
        let catalogue = Catalogue::ouvrir(&chemins.base_catalogue());
        let historique = Historique::ouvrir(&chemins.base_historique());
        let (operations, erreurs) = match &historique {
            Ok(h) => (
                h.nombre_operations().map_err(|e| e.to_string()),
                h.erreurs_recentes(5).unwrap_or_default(),
            ),
            Err(e) => (Err(e.to_string()), Vec::new()),
        };
        let collections = catalogue
            .as_ref()
            .ok()
            .and_then(|c| c.collections().ok())
            .unwrap_or_default();
        let pacman = registre.get(crate::modele::BackendId::Pacman).is_some();
        let appstream_absent = pacman
            && crate::catalogue::collections(
                &crate::catalogue::Racines::systeme(),
                &[crate::modele::BackendId::Pacman],
            )
            .is_empty();
        Self {
            collections,
            appstream_absent,
            detection: Detection::lancer(chemins),
            backends: registre.diagnostics(),
            catalogue_refait: catalogue
                .as_ref()
                .ok()
                .and_then(|c| c.ouverture.mise_de_cote.clone()),
            catalogue: catalogue
                .map_err(|e| e.to_string())
                .and_then(|c| c.etat().map_err(|e| e.to_string())),
            operations,
            erreurs,
            config: Config::lire(&chemins.fichier_config()).avertissement,
            chemins: chemins.clone(),
        }
    }

    pub fn texte(&self) -> String {
        let mut o = format!("{} {}\n", crate::NOM, crate::VERSION);
        let mut ligne = |s: String| {
            o.push_str(&s);
            o.push('\n');
        };

        ligne(String::new());
        ligne(t("Système").into());
        let d = &self.detection;
        let os =
            d.os.as_ref()
                .map(|o| {
                    let nom = o.name.clone().or(o.id.clone()).unwrap_or_default();
                    match &o.version_id {
                        Some(v) => format!("{nom} {v}"),
                        None => nom,
                    }
                })
                .unwrap_or_else(|| t("os-release illisible").into());
        ligne(format!("  {os} — {}", d.arch));
        ligne(format!(
            "  {}",
            if d.mutabilite.immuable {
                tf(
                    "système immuable ({})",
                    &[&d.mutabilite.raison.clone().unwrap_or_default()],
                )
            } else {
                t("système modifiable").into()
            }
        ));
        ligne(format!(
            "  {}",
            match (&d.elevation.pkexec, &d.elevation.helper) {
                (Some(_), Some(h)) if d.elevation.paquets() => {
                    tf("élévation : pkexec et {} (paquets)", &[&h.display()])
                }
                (Some(_), Some(h)) => tf(
                    "élévation : {} sans la famille « packages » : installation système indisponible",
                    &[&h.display()],
                ),
                (Some(_), None) =>
                    t("élévation : hyprdesk-helper absent : installation système indisponible",)
                        .into(),
                (None, _) => {
                    t("élévation : pkexec absent : installation système indisponible").into()
                }
            }
        ));

        ligne(String::new());
        ligne(t("Outils détectés").into());
        for f in &d.familles {
            let tete = match (&f.version, &f.sonde) {
                (Some(v), Ok(_)) => format!("{} {v}", f.id.nom()),
                _ => f.id.nom().to_string(),
            };
            match &f.sonde {
                Ok(s) => ligne(format!("  {tete} — {s}")),
                Err(e) => ligne(format!("  {tete} — {} : {e}", t("absent"))),
            }
            if !f.annexes.is_empty() {
                ligne(format!(
                    "    {}",
                    tf("outils : {}", &[&f.annexes.join(", ")])
                ));
            }
            if f.presente() {
                ligne(format!(
                    "    {}",
                    tf("capacités possibles : {}", &[&f.capacites.texte()])
                ));
            }
        }

        ligne(String::new());
        ligne(t("Back-ends actifs").into());
        if self.backends.is_empty() {
            ligne(format!("  {}", t("Aucun back-end disponible.")));
        }
        for b in &self.backends {
            ligne(format!(
                "  {}{}",
                b.name,
                if b.demo() {
                    format!(
                        " — {}",
                        t("démonstration : données fictives, aucune opération réelle")
                    )
                } else {
                    String::new()
                }
            ));
            // Fraîcheur des bases, verrou, panne : ce que dit la sonde.
            match &b.status {
                Ok(st) if !st.demo => {
                    if let Some(d) = &st.detail {
                        ligne(format!("    {d}"));
                    }
                }
                Ok(_) => {}
                Err(e) => ligne(format!("    {} ({e})", t("indisponible"))),
            }
            ligne(format!(
                "    {}",
                tf("capacités : {}", &[&b.capabilities.texte()])
            ));
        }

        ligne(String::new());
        ligne(t("Caches").into());
        match &self.catalogue {
            Ok(c) => {
                ligne(format!(
                    "  {}",
                    tf(
                        "catalogue : {} applications, {} sources, {}",
                        &[&c.applications, &c.sources, &taille(c.octets)],
                    )
                ));
                ligne(format!(
                    "  {}",
                    if c.plein_texte {
                        t("recherche plein texte (FTS5)")
                    } else {
                        t("recherche simple (FTS5 absent)")
                    }
                ));
                ligne(format!("  {}", c.chemin.display()));
            }
            Err(e) => ligne(format!("  {}", tf("catalogue illisible : {}", &[e]))),
        }
        for c in &self.collections {
            let etat = match &c.erreur {
                Some(e) => e.clone(),
                None => nombre(c.composants as usize, t("{} composant"), t("{} composants")),
            };
            ligne(format!(
                "  AppStream ({}) {} — {etat}",
                c.backend, c.fichier
            ));
        }
        if self.appstream_absent {
            ligne(format!(
                "  {}",
                t(
                    "aucune collection AppStream pour pacman : installer archlinux-appstream-data pour les fiches d'applications des dépôts"
                )
            ));
        }
        if let Some(p) = &self.catalogue_refait {
            ligne(format!(
                "  {}",
                tf("base illisible mise de côté : {}", &[&p.display()])
            ));
        }

        ligne(String::new());
        ligne(t("Historique").into());
        match &self.operations {
            Ok(n) => ligne(format!(
                "  {}",
                nombre(*n as usize, t("{} opération"), t("{} opérations"))
            )),
            Err(e) => ligne(format!("  {}", tf("historique illisible : {}", &[e]))),
        }
        for e in &self.erreurs {
            ligne(format!("  {} — {}", e.operation, e.erreur));
        }
        if let Some(c) = &self.config {
            ligne(String::new());
            ligne(tf("Configuration ignorée (valeurs par défaut) : {}", &[c]));
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapport_complet_et_demo_signalee() {
        let d = tempfile::tempdir().unwrap();
        let ch = Chemins::sous(d.path());
        let r = Rapport::rassembler(&ch, &Registre::demo_seule());
        let txt = r.texte();
        for attendu in [
            "Système",
            "Outils détectés",
            "Pacman",
            "Flatpak",
            "AppImage",
            "Back-ends actifs",
            "Démonstration (fixture) — démonstration",
            "Caches",
            "recherche plein texte (FTS5)",
            "Historique",
            "0 opération",
        ] {
            assert!(txt.contains(attendu), "« {attendu} » absent :\n{txt}");
        }
        assert!(!txt.contains("{}"), "{txt}");
    }

    #[test]
    fn configuration_invalide_signalee() {
        let d = tempfile::tempdir().unwrap();
        let ch = Chemins::sous(d.path());
        std::fs::create_dir_all(&ch.config).unwrap();
        std::fs::write(ch.fichier_config(), "[[[").unwrap();
        let txt = Rapport::rassembler(&ch, &Registre::vide()).texte();
        assert!(txt.contains("Configuration ignorée"), "{txt}");
        assert!(txt.contains("Aucun back-end disponible."));
    }
}
