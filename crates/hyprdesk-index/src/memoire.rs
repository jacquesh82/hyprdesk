//! L'allocateur du démon : rendre au système ce que l'index libère
//! (MLG-497).
//!
//! L'index d'un home de 1,6 M entrées pèse ~470 Mo, mais glibc garde pour
//! lui ce qu'on lui rend : après un rescan, un rechargement ou un
//! déchargement, le démon restait à plus d'un Go. Deux réglages au
//! démarrage, puis un `malloc_trim` après chaque grosse libération :
//!
//! - deux arènes au plus : sans plafond, chaque fil (parcours, veille,
//!   service) prend la sienne, et la mémoire libérée par un fil dans
//!   l'arène d'un autre y reste ;
//! - seuil `mmap` fixé à 256 Kio : les gros tableaux (blob des chemins,
//!   postings, lots du parcours) vivent dans leur propre projection, rendue
//!   dès la libération et redimensionnée par `mremap` sans recopie. Sans
//!   seuil fixe, glibc le relève jusqu'à 32 Mio après la première
//!   libération et ces tableaux retombent dans le tas.
//!
//! Hors glibc (musl…), rien : ces fonctions n'y existent pas.

/// Règle l'allocateur ; à appeler au démarrage du démon, avant ses fils.
pub fn regler() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY : mallopt ne touche qu'aux réglages de l'allocateur ; appelé
    // avant la création des autres fils.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
    }
}

/// Rend au système la mémoire libre de toutes les arènes. Quelques
/// millisecondes : réservé aux grosses libérations (index remplacé,
/// déchargé, compacté, snapshot écrit).
pub fn rendre() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY : malloc_trim est sûr à tout moment, il prend les verrous des
    // arènes.
    unsafe {
        libc::malloc_trim(0);
    }
}
