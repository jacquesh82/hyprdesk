//! Langue de HyprStore : le français sert de clé, l'anglais vient de la table
//! ci-dessous (la crate ne dépend pas du catalogue de hyprdesk, pour pouvoir
//! vivre seule). Français si `HYPRDESK_LANG`, sinon `LC_ALL`, `LC_MESSAGES`
//! ou `LANG`, commence par `fr`.

use std::sync::atomic::{AtomicBool, Ordering};

static FR: AtomicBool = AtomicBool::new(true);

/// Choisit la langue au démarrage : `HYPRDESK_LANG`, sinon la langue
/// réglée dans hyprdesk (`language = "fr"|"en"` de
/// `~/.config/hypr/hyprdesk/settings.lua`, si hyprdesk est là), sinon
/// `LC_ALL`, `LC_MESSAGES`, `LANG`.
pub fn choisir() {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let reglage = || {
        let config = var("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| var("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
        let src = std::fs::read_to_string(config.join("hypr/hyprdesk/settings.lua")).ok()?;
        reglage_hyprdesk(&src).filter(|v| v != "auto")
    };
    let choix = var("HYPRDESK_LANG")
        .or_else(reglage)
        .or_else(|| ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(var))
        .unwrap_or_default();
    forcer_fr(choix.to_ascii_lowercase().starts_with("fr"));
}

/// Valeur de `language = "…"` dans un fichier Lua de hyprdesk (hors
/// commentaires, mot entier).
fn reglage_hyprdesk(src: &str) -> Option<String> {
    src.lines()
        .map(|l| l.split("--").next().unwrap_or("").trim())
        .find_map(|l| {
            let reste = l.strip_prefix("language")?.trim_start().strip_prefix('=')?;
            let reste = reste.trim_start();
            let q = reste.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let reste = &reste[1..];
            Some(reste[..reste.find(q)?].to_string())
        })
}

/// Fixe la langue (essais, réglage explicite).
pub fn forcer_fr(fr: bool) {
    FR.store(fr, Ordering::Relaxed);
}

pub fn fr() -> bool {
    FR.load(Ordering::Relaxed)
}

/// Texte dans la langue de l'interface.
pub fn t(s: &'static str) -> &'static str {
    if fr() {
        return s;
    }
    EN.iter().find(|(f, _)| *f == s).map_or(s, |(_, e)| e)
}

/// Modèle à trous `{}` rempli dans l'ordre, après traduction.
pub fn tf(modele: &'static str, valeurs: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut vals = valeurs.iter();
    let mut reste = t(modele);
    while let Some(i) = reste.find("{}") {
        out.push_str(&reste[..i]);
        match vals.next() {
            Some(v) => out.push_str(&v.to_string()),
            None => out.push_str("{}"),
        }
        reste = &reste[i + 2..];
    }
    out.push_str(reste);
    out
}

pub(crate) const EN: &[(&str, &str)] = &[
    // Back-ends.
    ("Démonstration (fixture)", "Demonstration (fixture)"),
    (
        "démonstration : données fictives, aucune opération réelle",
        "demonstration: fictitious data, no real operation",
    ),
    ("disponible", "available"),
    ("indisponible", "unavailable"),
    ("version {}", "version {}"),
    ("Back-ends", "Back-ends"),
    ("Aucun back-end disponible.", "No back-end available."),
    ("capacités : {}", "capabilities: {}"),
    ("aucune", "none"),
    // Capacités.
    ("recherche", "search"),
    ("inventaire", "inventory"),
    ("mises à jour", "updates"),
    ("rafraîchissement", "refresh"),
    ("planification", "planning"),
    ("installation", "install"),
    ("suppression", "removal"),
    ("mise à niveau complète", "full upgrade"),
    ("annulation", "cancellation"),
    ("retour arrière", "rollback"),
    ("dépôts", "repositories"),
    ("permissions", "permissions"),
    ("lancement", "launch"),
    ("périmètre utilisateur", "user scope"),
    ("périmètre système", "system scope"),
    // Erreurs (§8.3).
    ("{} est indisponible : {}", "{} is unavailable: {}"),
    (
        "Fonction non prise en charge par ce back-end : {}",
        "Not supported by this back-end: {}",
    ),
    (
        "Le gestionnaire de paquets est occupé",
        "The package manager is busy",
    ),
    (
        "Le gestionnaire de paquets est occupé : {}",
        "The package manager is busy: {}",
    ),
    ("Réseau indisponible", "Network unavailable"),
    ("Authentification refusée", "Authentication denied"),
    ("Signature invalide : {}", "Invalid signature: {}"),
    (
        "Le plan a changé depuis sa validation : il faut le revoir",
        "The plan changed since it was approved: review it again",
    ),
    (
        "Le plan validé a expiré : il faut le revoir",
        "The approved plan expired: review it again",
    ),
    ("Conflit de dépendances : {}", "Dependency conflict: {}"),
    ("Espace disque insuffisant", "Not enough disk space"),
    (
        "Espace disque insuffisant : {} nécessaires, {} disponibles",
        "Not enough disk space: {} needed, {} available",
    ),
    ("Réparation nécessaire : {}", "Recovery required: {}"),
    (
        "Résultat inconnu : l'état réel sera relu avant toute autre opération",
        "Unknown outcome: the actual state will be read again before any other operation",
    ),
    ("Opération annulée", "Operation cancelled"),
    ("Introuvable : {}", "Not found: {}"),
    (
        "Transition interdite : {} → {}",
        "Forbidden transition: {} → {}",
    ),
    ("Erreur du back-end : {}", "Back-end error: {}"),
    // États (§8.1).
    ("Demandée", "Requested"),
    ("Préparation du plan", "Planning"),
    ("En attente de confirmation", "Awaiting confirmation"),
    ("Autorisation", "Authorizing"),
    ("En file d'attente", "Queued"),
    ("Revérification", "Revalidating"),
    ("En cours", "Running"),
    ("Vérification", "Verifying"),
    ("Réussie", "Succeeded"),
    ("Réussie en partie", "Partially succeeded"),
    ("Annulée", "Cancelled"),
    ("Échouée", "Failed"),
    ("Réparation nécessaire", "Recovery required"),
    ("Résultat inconnu", "Outcome unknown"),
    // Phases.
    ("Résolution", "Resolving"),
    ("Téléchargement", "Downloading"),
    ("Contrôle d'intégrité", "Checking integrity"),
    ("Installation", "Installing"),
    ("Suppression", "Removing"),
    ("Configuration", "Configuring"),
    ("Finalisation", "Finalizing"),
    // Unités.
    ("o", "B"),
    ("Kio", "KiB"),
    ("Mio", "MiB"),
    ("Gio", "GiB"),
    // Détection et diagnostics.
    (
        "pacman introuvable dans le PATH",
        "pacman not found in PATH",
    ),
    ("dépôts : {}", "repositories: {}"),
    (
        "pacman-conf introuvable : dépôts illisibles",
        "pacman-conf not found: repositories unreadable",
    ),
    (
        "base verrouillée par une autre transaction",
        "database locked by another transaction",
    ),
    (
        "flatpak introuvable dans le PATH",
        "flatpak not found in PATH",
    ),
    ("aucun dépôt configuré", "no repository configured"),
    ("dossier géré : {}", "managed folder: {}"),
    ("Système", "System"),
    ("os-release illisible", "os-release unreadable"),
    ("système immuable ({})", "immutable system ({})"),
    ("système modifiable", "mutable system"),
    (
        "élévation : pkexec et {} (paquets)",
        "elevation: pkexec and {} (packages)",
    ),
    (
        "élévation : {} sans la famille « packages » : installation système indisponible",
        "elevation: {} without the “packages” family: system installs unavailable",
    ),
    (
        "élévation : hyprdesk-helper absent : installation système indisponible",
        "elevation: hyprdesk-helper missing: system installs unavailable",
    ),
    (
        "élévation : pkexec absent : installation système indisponible",
        "elevation: pkexec missing: system installs unavailable",
    ),
    ("Outils détectés", "Detected tools"),
    ("absent", "missing"),
    ("outils : {}", "tools: {}"),
    ("capacités possibles : {}", "possible capabilities: {}"),
    ("Back-ends actifs", "Active back-ends"),
    ("Caches", "Caches"),
    (
        "catalogue : {} applications, {} sources, {}",
        "catalogue: {} applications, {} sources, {}",
    ),
    ("recherche plein texte (FTS5)", "full-text search (FTS5)"),
    ("recherche simple (FTS5 absent)", "simple search (no FTS5)"),
    ("catalogue illisible : {}", "catalogue unreadable: {}"),
    (
        "base illisible mise de côté : {}",
        "unreadable database set aside: {}",
    ),
    ("Historique", "History"),
    ("{} opérations", "{} operations"),
    ("historique illisible : {}", "history unreadable: {}"),
    (
        "Configuration ignorée (valeurs par défaut) : {}",
        "Configuration ignored (defaults used): {}",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modele_rempli_dans_l_ordre() {
        forcer_fr(true);
        assert_eq!(tf("Introuvable : {}", &[&"vlc"]), "Introuvable : vlc");
        assert_eq!(
            tf(
                "Espace disque insuffisant : {} nécessaires, {} disponibles",
                &[&1, &2]
            ),
            "Espace disque insuffisant : 1 nécessaires, 2 disponibles"
        );
    }

    #[test]
    fn reglage_de_hyprdesk() {
        let src = "-- language = \"fr\"\nhd.set {\n    languages = \"x\",\n    language = \"en\", -- choisi\n}\n";
        assert_eq!(reglage_hyprdesk(src).as_deref(), Some("en"));
        assert_eq!(reglage_hyprdesk("language='fr'").as_deref(), Some("fr"));
        assert_eq!(reglage_hyprdesk("x = 1"), None);
    }

    #[test]
    fn table_sans_doublon_et_trous_identiques() {
        let mut vus = std::collections::BTreeSet::new();
        for (fr, en) in EN {
            assert!(vus.insert(*fr), "doublon : {fr}");
            assert_eq!(
                fr.matches("{}").count(),
                en.matches("{}").count(),
                "trous différents : {fr}"
            );
        }
    }

    /// Chaque `t("…")` et `tf("…", …)` de la crate a son entrée anglaise.
    #[test]
    fn tous_les_textes_ont_leur_anglais() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut manquants = Vec::new();
        let mut vus = 0;
        let mut fichiers: Vec<_> = std::fs::read_dir(&src)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        while let Some(f) = fichiers.pop() {
            if f.is_dir() {
                fichiers.extend(std::fs::read_dir(&f).unwrap().flatten().map(|e| e.path()));
                continue;
            }
            let tout = std::fs::read_to_string(&f).unwrap();
            let code = tout.split("#[cfg(test)]").next().unwrap();
            for appel in ["t(", "tf("] {
                for (i, _) in code.match_indices(appel) {
                    let avant = code[..i].chars().next_back();
                    if avant.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let reste = code[i + appel.len()..].trim_start();
                    let Some(reste) = reste.strip_prefix('"') else {
                        continue;
                    };
                    let mut lit = String::new();
                    let mut it = reste.chars();
                    while let Some(c) = it.next() {
                        match c {
                            '"' => break,
                            '\\' => {
                                if let Some(n) = it.next() {
                                    lit.push(n);
                                }
                            }
                            c => lit.push(c),
                        }
                    }
                    vus += 1;
                    if !EN.iter().any(|(fr, _)| *fr == lit) {
                        manquants.push(format!("{} : {lit}", f.display()));
                    }
                }
            }
        }
        assert!(vus > 60, "lecture des sources : {vus} textes seulement");
        assert!(
            manquants.is_empty(),
            "sans anglais :\n{}",
            manquants.join("\n")
        );
    }
}
