//! Langue de HyprPerf : le français sert de clé, l'anglais vient de la table
//! ci-dessous (la crate ne dépend pas du catalogue de hyprdesk, pour pouvoir
//! vivre seule). Français si `LC_ALL`, `LC_MESSAGES` ou `LANG` commence par
//! `fr`.

use std::sync::atomic::{AtomicBool, Ordering};

static FR: AtomicBool = AtomicBool::new(true);

pub fn choisir() {
    let env = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    FR.store(
        env.to_ascii_lowercase().starts_with("fr"),
        Ordering::Relaxed,
    );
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

const EN: &[(&str, &str)] = &[
    ("Performances", "Performance"),
    ("Processus", "Processes"),
    ("Groupes", "Groups"),
    ("Règles", "Rules"),
    ("Fluide", "Smooth"),
    ("Sous tension", "Under pressure"),
    ("Saturé", "Saturated"),
    ("Processeur", "CPU"),
    ("Mémoire", "Memory"),
    ("Disque", "Disk"),
    ("Réseau", "Network"),
    ("Carte graphique", "GPU"),
    ("Utilisation", "Utilization"),
    ("Fréquence", "Speed"),
    ("Charge", "Load"),
    ("Allumé depuis", "Up time"),
    ("Tâches", "Tasks"),
    ("Température", "Temperature"),
    ("Cœurs", "Cores"),
    ("Utilisée", "In use"),
    ("Disponible", "Available"),
    ("Cache", "Cached"),
    ("Échange", "Swap"),
    ("Compressée (zswap)", "Compressed (zswap)"),
    ("Lecture", "Read"),
    ("Écriture", "Write"),
    ("Activité", "Active time"),
    ("Reçu", "Received"),
    ("Envoyé", "Sent"),
    ("Mémoire vidéo", "Video memory"),
    ("Pression", "Pressure"),
    ("Attente processeur", "CPU stall"),
    ("Attente mémoire", "Memory stall"),
    ("Attente disque", "I/O stall"),
    ("Volumes", "Volumes"),
    ("libre", "free"),
    ("Nom", "Name"),
    ("Utilisateur", "User"),
    ("État", "State"),
    ("Priorité", "Priority"),
    ("Groupe", "Group"),
    ("Rechercher un processus", "Search a process"),
    ("Tous les utilisateurs", "All users"),
    ("Terminer", "End task"),
    ("Tuer", "Kill"),
    ("Confirmer : tuer", "Confirm: kill"),
    ("Suspendre", "Suspend"),
    ("Reprendre", "Resume"),
    ("Priorité −", "Priority −"),
    ("Priorité +", "Priority +"),
    ("Voir le groupe", "Show group"),
    ("Annuler", "Cancel"),
    ("Système entier", "Whole system"),
    ("Plafonds", "Limits"),
    ("Plafond processeur (cœurs)", "CPU limit (cores)"),
    (
        "Poids processeur (100 par défaut)",
        "CPU weight (100 by default)",
    ),
    ("Mémoire protégée", "Protected memory"),
    ("Mémoire haute (freinage)", "Memory high (throttle)"),
    ("Mémoire max (plafond dur)", "Memory max (hard limit)"),
    ("Tâches max", "Max tasks"),
    ("vide : sans plafond", "empty: no limit"),
    ("Garder après redémarrage", "Keep after reboot"),
    (
        "Le temps de ce programme : une scope ne passe pas le redémarrage",
        "For this program's lifetime: a scope does not survive a reboot",
    ),
    ("Appliquer", "Apply"),
    ("Geler", "Freeze"),
    ("Dégeler", "Thaw"),
    ("Arrêter", "Stop"),
    ("gelé", "frozen"),
    ("Nouveau groupe", "New group"),
    ("Nom du groupe", "Group name"),
    ("Créer", "Create"),
    ("Arrière-plan", "Background"),
    ("Plafonné", "Capped"),
    ("Interactif", "Interactive"),
    ("Compilation", "Build"),
    (
        "Choisissez un groupe dans l'arbre.",
        "Pick a group in the tree.",
    ),
    (
        "Ce groupe appartient au gestionnaire système : il se lit, il ne se règle pas d'ici.",
        "This group belongs to the system manager: it can be read, not tuned from here.",
    ),
    ("Fait.", "Done."),
    ("valeur illisible", "unreadable value"),
    ("aucun", "none"),
    ("Lancer dedans :", "Run inside:"),
    (
        "Les règles d'affectation (application → groupe) arrivent avec le lot 2 : le lanceur de hyprdesk posera chaque application dans sa scope, puis dans le groupe choisi.",
        "Assignment rules (application → group) come with step 2: the hyprdesk launcher will put each application in its own scope, then in the chosen group.",
    ),
    (
        "Aujourd'hui, Hyprland lance les applications dans la scope de la session : elles ne peuvent pas en être sorties sans droits. Pour placer un programme dans un groupe, lancez-le ainsi :",
        "Today, Hyprland launches applications in the session scope: they cannot be moved out of it without privileges. To place a program in a group, launch it like this:",
    ),
    ("Groupes de HyprPerf", "HyprPerf groups"),
    ("Proposer des groupes avec LYRA", "Suggest groups with LYRA"),
    ("Groupes proposés par LYRA", "Groups suggested by LYRA"),
    (
        "LYRA étudie la machine et ce qui y tourne… (une minute environ)",
        "LYRA is studying the machine and what runs on it… (about a minute)",
    ),
    (
        "Aucun groupe de plus à proposer.",
        "No further group to suggest.",
    ),
    ("Programmes :", "Programs:"),
    ("Ignorer", "Dismiss"),
    ("Fermer", "Close"),
];
