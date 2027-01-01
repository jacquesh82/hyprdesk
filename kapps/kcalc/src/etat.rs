//! Ce que HyprCalc retient d'une ouverture à l'autre :
//! `$XDG_STATE_HOME/hyprcalc/etat.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Calculs gardés dans l'historique.
pub const HISTORIQUE: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Etat {
    /// `standard` ou `scientifique`.
    pub mode: String,
    pub radians: bool,
    pub historique_visible: bool,
    pub graphe_visible: bool,
    /// (expression, résultat), du plus ancien au plus récent.
    pub historique: Vec<(String, f64)>,
    pub fonctions: Vec<String>,
}

impl Default for Etat {
    fn default() -> Self {
        Self {
            mode: "standard".into(),
            radians: false,
            historique_visible: true,
            graphe_visible: true,
            historique: Vec::new(),
            fonctions: Vec::new(),
        }
    }
}

fn fichier() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = var("XDG_STATE_HOME").or_else(|| Some(var("HOME")?.join(".local/state")))?;
    Some(base.join("hyprcalc/etat.json"))
}

/// Un fichier absent ou abîmé rend l'état de départ.
pub fn lire() -> Etat {
    fichier()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|o| serde_json::from_slice(&o).ok())
        .unwrap_or_default()
}

/// Écrit à part puis renommé : jamais de fichier à moitié écrit.
pub fn ecrire(e: &Etat) -> std::io::Result<()> {
    let f = fichier().ok_or_else(|| std::io::Error::other("HOME"))?;
    let dossier = f.parent().ok_or_else(|| std::io::Error::other("HOME"))?;
    std::fs::create_dir_all(dossier)?;
    let tmp = dossier.join(format!(".etat.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(e)?)?;
    std::fs::rename(&tmp, &f).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}
