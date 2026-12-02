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
//!
//! Isolation (MLG-500) : le démon tourne dans son propre cgroup
//! (`proto::commande`, unité transitoire de systemd), plafonné à
//! [`budget`] par `MemoryHigh` — sous pression, le noyau reprend d'abord
//! ses pages à lui, pas celles du bureau — et se désigne lui-même comme
//! première victime d'un manque de mémoire ([`ceder_en_oom`]).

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

/// Le démon passe devant le bureau en cas de manque de mémoire : mieux
/// vaut un index relancé qu'une session tuée. Relever son propre
/// `oom_score_adj` ne demande aucun privilège.
pub fn ceder_en_oom() {
    let _ = std::fs::write("/proc/self/oom_score_adj", "500");
}

/// Mémoire totale du poste, en octets (`/proc/meminfo`).
pub fn ram_totale() -> Option<u64> {
    meminfo("MemTotal:")
}

/// Mémoire disponible maintenant, en octets (`MemAvailable`).
pub fn ram_disponible() -> Option<u64> {
    meminfo("MemAvailable:")
}

fn meminfo(cle: &str) -> Option<u64> {
    champ_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?, cle)
}

fn champ_meminfo(texte: &str, cle: &str) -> Option<u64> {
    let ligne = texte.lines().find_map(|l| l.strip_prefix(cle))?;
    let kio: u64 = ligne.split_whitespace().next()?.parse().ok()?;
    Some(kio * 1024)
}

const MIO: u64 = 1024 * 1024;

/// Budget mémoire du démon : un huitième de la RAM, entre 512 Mio et
/// 4 Gio. C'est le `MemoryHigh` de son cgroup ; un index qui ne tient pas
/// dans la moitié de ce budget est servi depuis son fichier (MLG-501).
pub fn budget() -> u64 {
    budget_pour(ram_totale())
}

fn budget_pour(totale: Option<u64>) -> u64 {
    totale.map_or(1024 * MIO, |t| (t / 8).clamp(512 * MIO, 4096 * MIO))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_de_meminfo() {
        let t = "MemTotal:       32768000 kB\nMemFree:  1 kB\nMemAvailable:   16000000 kB\n";
        assert_eq!(champ_meminfo(t, "MemTotal:"), Some(32_768_000 * 1024));
        assert_eq!(champ_meminfo(t, "MemAvailable:"), Some(16_000_000 * 1024));
        assert_eq!(champ_meminfo(t, "SwapTotal:"), None);
        assert!(ram_totale().is_some_and(|t| t > 0));
    }

    #[test]
    fn budget_borne() {
        assert_eq!(budget_pour(Some(32 * 1024 * MIO)), 4096 * MIO);
        assert_eq!(budget_pour(Some(16 * 1024 * MIO)), 2048 * MIO);
        assert_eq!(budget_pour(Some(2 * 1024 * MIO)), 512 * MIO);
        assert_eq!(budget_pour(None), 1024 * MIO);
    }
}
