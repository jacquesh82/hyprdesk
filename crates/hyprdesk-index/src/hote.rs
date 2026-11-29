//! Ce que l'hôte de l'index sait et la crate non : la politique du poste.
//!
//! hyprdesk lit sa politique (`/etc/hyprdesk/policy.toml`, vérifiée root) et
//! la confie ici au démarrage ([`installer`]) ; un `hyprdesk-index` lancé
//! seul, sans hyprdesk, garde les défauts : volumes amovibles indexés.

use std::sync::OnceLock;

/// Réponses de l'hôte.
#[derive(Debug, Clone, Copy)]
pub struct Hote {
    /// Les volumes amovibles (clés USB, disques montés sous /media et
    /// /run/media) entrent-ils dans les racines par défaut ?
    pub amovibles: fn() -> bool,
}

static HOTE: OnceLock<Hote> = OnceLock::new();

/// Pose l'hôte, une fois, avant le premier calcul des racines par défaut.
/// Un second appel est sans effet.
pub fn installer(h: Hote) {
    let _ = HOTE.set(h);
}

/// Volumes amovibles indexés par défaut (vrai sans hôte).
pub fn amovibles() -> bool {
    HOTE.get().is_none_or(|h| (h.amovibles)())
}

#[cfg(test)]
mod tests {
    #[test]
    fn sans_hote_les_amovibles_sont_indexes() {
        // les tests de la crate ne posent jamais d'hôte
        assert!(super::amovibles());
    }
}
