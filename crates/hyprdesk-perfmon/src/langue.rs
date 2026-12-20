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
    ("Groupes et règles inactifs", "Groups and rules inactive"),
    ("Activer les groupes", "Turn on groups"),
    (
        "Toute la session vit dans un seul groupe, qui appartient à root. Une fois activés, vos applications ont chacune le leur : il se plafonne, se gèle ou s'arrête d'un bloc.",
        "The whole session lives in a single group, owned by root. Once turned on, each of your applications gets its own: it can be capped, frozen or stopped as a whole.",
    ),
    (
        "Le noyau doit monter les cgroups v2 sur /sys/fs/cgroup. Avec OpenRC : rc_cgroup_mode=\"unified\" dans /etc/rc.conf, puis redémarrer.",
        "cgroups v2 must be mounted on /sys/fs/cgroup. With OpenRC: rc_cgroup_mode=\"unified\" in /etc/rc.conf, then restart.",
    ),
    (
        "HyprPerf ne tourne dans aucune session d'elogind : installer et démarrer elogind, puis rouvrir la session.",
        "HyprPerf is not running in an elogind session: install and start elogind, then log in again.",
    ),
    (
        "hyprdesk-helper manque : c'est lui qui donne à la session ses propres groupes. Il vient avec le paquet hyprdesk.",
        "hyprdesk-helper is missing: it is what gives the session its own groups. It comes with the hyprdesk package.",
    ),
    (
        "Le gestionnaire systemd de la session (user@.service) ne répond pas.",
        "The systemd manager of the session (user@.service) does not answer.",
    ),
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
    (
        "Ailleurs (terminal, script) : hyprperf run <groupe> -- <commande>",
        "Elsewhere (terminal, script): hyprperf run <group> -- <command>",
    ),
    ("Ajouter", "Add"),
    ("Aller à la fenêtre", "Go to window"),
    ("Applications", "Applications"),
    ("Arbre", "Tree"),
    (
        "Aucune règle : chaque application va dans sa propre scope, sous app.slice.",
        "No rule: each application goes into its own scope, under app.slice.",
    ),
    (
        "Automatique (démon hyprdesk)",
        "Automatic (hyprdesk daemon)",
    ),
    ("Coup de pouce au premier plan", "Foreground boost"),
    ("Dernières 24 h", "Last 24 hours"),
    ("Dossier", "Folder"),
    (
        "En profil « économie », les groupes Arrière-plan sont plafonnés à un cœur, rendus ensuite.",
        "In the “power saver” profile, Background groups are capped at one core, then released.",
    ),
    ("Environnement", "Environment"),
    ("Exécutable", "Executable"),
    (
        "Freiner l'arrière-plan en économie d'énergie",
        "Slow the background down when saving power",
    ),
    ("Garder 24 h d'historique", "Keep 24 hours of history"),
    ("Ignorées :", "Ignored:"),
    (
        "L'historique se remplit : un relevé par minute, tenu par hyprdesk (Règles → Garder 24 h d'historique).",
        "History is filling up: one reading per minute, kept by hyprdesk (Rules → Keep 24 hours of history).",
    ),
    (
        "La fenêtre active passe devant les autres pour le processeur (CPUWeight=300), la précédente revient à sa place.",
        "The active window gets ahead of the others for the processor (CPUWeight=300); the previous one goes back to its place.",
    ),
    ("Lancé depuis", "Running for"),
    (
        "Le Lanceur, le Dock, le bureau, le Panorama et « hyprdesk launch » lancent chaque application dans sa propre scope : elle se plafonne, se gèle ou s'arrête d'un bloc dans Groupes.",
        "The Launcher, the Dock, the desktop, the Panorama and “hyprdesk launch” start each application in its own scope: it can be capped, frozen or stopped as a whole in Groups.",
    ),
    (
        "Les applications (app.slice) sont freinées avant d'occuper toute la mémoire : il en reste pour le bureau, qui reste réactif.",
        "Applications (app.slice) are slowed down before they take all the memory: some is left for the desktop, which stays responsive.",
    ),
    ("Les plus gourmands", "Heaviest"),
    ("Liste", "List"),
    (
        "Mettre en sommeil les applications oubliées",
        "Put forgotten applications to sleep",
    ),
    ("Programme → groupe", "Program → group"),
    (
        "Protéger le bureau sous pression mémoire",
        "Protect the desktop under memory pressure",
    ),
    (
        "Prévenir d'un emballement",
        "Warn about runaway applications",
    ),
    ("Retirer", "Remove"),
    ("Terminer l'application", "End application"),
    (
        "Un programme lancé par hyprdesk va dans son groupe. Les groupes proposés par LYRA y ajoutent leurs programmes.",
        "A program started by hyprdesk goes into its group. Groups suggested by LYRA add their programs here.",
    ),
    (
        "Un relevé par minute (processeur, mémoire, groupes les plus gourmands), montré dans Performances.",
        "One reading per minute (processor, memory, heaviest groups), shown in Performance.",
    ),
    (
        "Une application qui tient plusieurs cœurs longtemps sans être au premier plan : notification avec Plafonner, Geler, Terminer, Ignorer.",
        "An application holding several cores for a long time without being in the foreground: notification with Cap, Freeze, End, Ignore.",
    ),
    (
        "Une application sans fenêtre visible qui calcule encore passe tout en bas pour le processeur (CPUWeight=10), jamais gelée.",
        "An application with no visible window that keeps computing drops to the bottom for the processor (CPUWeight=10), never frozen.",
    ),
    ("Une scope par application", "One scope per application"),
    ("après", "after"),
    ("au-delà de", "above"),
    ("cœur(s)", "core(s)"),
    ("cœur(s) en moyenne", "core(s) on average"),
    ("fenêtres", "windows"),
    ("fichiers ouverts", "open files"),
    ("groupe", "group"),
    ("jusqu'à", "up to"),
    ("min", "min"),
    ("pendant", "for"),
    ("programme (firefox, cargo…)", "program (firefox, cargo…)"),
    ("relevées", "recorded"),
    ("Proc.", "Proc."),
    ("Processus d'arrière-plan", "Background processes"),
    ("Qui met la pression ?", "What is causing pressure?"),
    ("Attente", "Waiting for"),
    ("du temps sur 10 s", "of the time over 10 s"),
    ("tout bloqué", "everything stalled"),
    (
        "Classés sur la mémoire vive et l'échange : ce que rend un arrêt.",
        "Ranked by RAM plus swap: what ending them gives back.",
    ),
    (
        "Classés sur le processeur (% d'un cœur).",
        "Ranked by CPU (% of one core).",
    ),
    (
        "Classés sur les lectures et écritures disque.",
        "Ranked by disk reads and writes.",
    ),
    ("Relevé en cours…", "Measuring…"),
    (
        "Rien ne pèse sur cette ressource.",
        "Nothing weighs on this resource.",
    ),
    ("dont en échange", "of which swapped"),
    ("attend", "waits"),
    ("tient la session", "holds the session"),
    ("protégé", "protected"),
    ("terminé", "ended"),
    (
        "Classement figé sous le pointeur",
        "Order frozen under the pointer",
    ),
    ("système", "system"),
    ("par processus", "per process"),
    ("proc.", "proc."),
];
