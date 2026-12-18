//! HyprPerf — bibliothèque de relevés du moniteur système de hyprdesk.
//!
//! Sans iced ni tokio : la barre, les widgets et le Panorama de hyprdesk
//! lisent les mêmes fonctions que la fenêtre HyprPerf (binaire
//! `hyprdesk-perfmon`, fonction `ui`). Tout est bloquant : à appeler hors du
//! fil de l'interface (`spawn_blocking`).
//!
//! - [`systeme`] : processeur, mémoire, disques, réseau, pression (PSI) ;
//! - [`capteurs`] : températures (hwmon) et carte NVIDIA (`nvidia-smi`) ;
//! - [`processus`] : le gestionnaire de tâches (liste, tri, signaux, priorité) ;
//! - [`cgroup`] : arbre des cgroups, plafonds, gel, groupes préréglés ;
//! - [`natif`] : ces groupes sans systemd, cgroups délégués à la personne ;
//! - [`coupables`] : qui met la pression (processus et applications à terminer) ;
//! - [`conseil`] : groupes proposés par LYRA d'après la machine et son usage ;
//! - [`historique`] : anneaux de valeurs pour les courbes.
//!
//! Conception : `design-plans/perfmon/CONCEPTION.md` du dépôt hyprdesk.

pub mod applications;
pub mod capteurs;
pub mod cgroup;
pub mod conseil;
pub mod coupables;
pub mod format;
pub mod historique;
pub mod journal;
pub mod natif;
pub mod processus;
pub mod psi;
pub mod regles;
pub mod systeme;

/// Nom du binaire (lancé par hyprdesk depuis la barre, le bureau, le Panorama).
pub const BINAIRE: &str = "hyprdesk-perfmon";

/// Identifiant d'application Wayland (classe de la fenêtre dans Hyprland).
pub const APP_ID: &str = "io.github.jacquesh82.HyprPerf";

/// Tops d'horloge par seconde (`/proc/<pid>/stat`).
pub(crate) fn clk_tck() -> f64 {
    // SAFETY : sysconf ne lit qu'une constante du système.
    let t = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if t > 0 { t as f64 } else { 100.0 }
}

/// Taille d'une page mémoire (`/proc/<pid>/statm`).
pub(crate) fn page_size() -> u64 {
    // SAFETY : idem.
    let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if p > 0 { p as u64 } else { 4096 }
}

/// Cœurs disponibles.
pub fn coeurs() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Mot protégé pour `sh` : entre apostrophes, les apostrophes échappées.
pub fn sh_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '-' | '.' | '/' | ':' | '=' | '@' | '%' | '+' | ',')
        })
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}
