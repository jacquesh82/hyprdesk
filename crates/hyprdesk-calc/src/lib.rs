//! HyprCalc — moteur de la calculatrice de hyprdesk.
//!
//! Sans iced ni autre dépendance : la fenêtre (binaire `hyprdesk-calc`,
//! fonction `ui`), la ligne de commande et le lanceur de hyprdesk partagent
//! le même calcul. Rien n'est exécuté : une expression est analysée en arbre
//! ([`analyse`]), puis évaluée ([`calcul`]).
//!
//! - [`analyse`] : texte → [`Expr`], erreurs situées ;
//! - [`calcul`] : [`Expr`] → `f64`, angles en degrés ou en radians ;
//! - [`format`] : nombre → texte (12 chiffres significatifs) ;
//! - [`courbe`] : points d'une fonction de x, coupée aux discontinuités.

pub mod analyse;
pub mod calcul;
pub mod courbe;
pub mod erreur;
pub mod format;

pub use analyse::{Expr, Syntaxe, analyser};
pub use calcul::{Angle, Contexte};
pub use erreur::{Erreur, Genre};

pub const APP_ID: &str = "io.github.jacquesh82.HyprCalc";

/// Analyse et calcule une expression.
pub fn evaluer(source: &str, syntaxe: Syntaxe, ctx: &Contexte) -> Result<f64, Erreur> {
    analyser(source, syntaxe)?.valeur(ctx)
}
