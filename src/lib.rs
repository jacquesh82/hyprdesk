//! hyprdesk — bibliothèque commune aux binaires : `hyprdesk` (démon et
//! client), `hyprdesk-lock` (écran de verrouillage), `kgreeter`
//! (écran de connexion) et `hyprdesk-polkit` (agent d'authentification).
//!
//! Chaque binaire ne lie que le code qu'il atteint : l'écran de verrouillage
//! n'embarque ni le démon, ni Lua, ni l'index de fichiers.

pub mod a11y;
pub mod accord;
pub mod adopt;
pub mod ai_services;
pub mod apps;
pub mod apptheme;
pub mod assistant;
pub mod autostart;
pub mod backup;
pub mod bar_offer;
pub mod binds_file;
pub mod brightness;
pub mod bus;
pub mod capture;
pub mod charview;
pub mod chat;
pub mod cli_config;
pub mod cli_tools;
pub mod clipboard;
pub mod colors;
pub mod compositeur;
pub mod compte;
pub mod config;
pub mod control;
pub mod cups;
pub mod custom_keys;
pub mod declarations;
pub mod defaults;
pub mod design_options;
pub mod desktop_context;
pub mod desktop_files;
pub mod desktop_focus;
// Occupation d'un dossier et lecteur des médias : crate commune des aperçus (MLG-462).
pub use hyprdesk_preview::dirstats;
pub mod doctor;
pub mod essentials;
pub mod expose;
pub mod fdo_services;
pub mod filechooser;
pub mod filedialog;
pub mod fileindex;
pub mod filemanager;
pub mod focus;
pub mod fonts;
pub mod fx;
pub mod gel;
pub mod genfiles;
pub mod globalmenu;
pub mod gpu;
pub mod greeter;
pub mod greeter_setup;
pub mod greeter_ui;
pub mod gsettings;
pub mod history;
pub mod hote;
pub mod hypr;
pub mod hyprbars;
pub mod hyprbars_build;
pub mod hyprcheck;
pub mod hyprpm;
pub mod hyprscene;
pub mod hyprset;
pub mod hyprsrc;
pub mod hyprwrite;
pub mod i18n;
pub mod icon_import;
pub mod idle;
pub mod idle_video;
pub mod in_order;
pub mod inputs;
pub mod install_plan;
pub mod keymap;
pub mod kinesis_db;
pub mod launch;
pub mod layout;
pub mod lid;
pub mod lock;
pub mod logind;
pub mod menage;
pub use hyprdesk_preview::media_player;
pub mod media_use;
pub mod mindlog_id;
pub mod modkeys;
pub mod mymfa;
pub mod new_default;
pub mod notifications;
pub mod ocr;
pub mod osd;
pub mod panorama;
pub mod perf;
pub mod perfmon_veille;
pub mod permission_store;
pub mod policy;
pub mod polkit;
pub mod polkit_take;
pub mod portal;
pub mod portal_access;
pub mod portal_appchooser;
pub mod portal_bureau_distant;
pub mod portal_bureau_distant_bus;
pub mod portal_bureau_distant_carte;
pub mod portal_capture_entrees;
pub mod portal_capture_entrees_wayland;
pub mod portal_carte;
pub mod portal_compte;
pub mod portal_compte_bus;
pub mod portal_compte_carte;
pub mod portal_eis;
pub mod portal_fenetre;
pub mod portal_fichiers;
pub mod portal_hyprfiles;
pub mod portal_impression;
pub mod portal_impression_bus;
pub mod portal_impression_carte;
pub mod portal_injection;
pub mod portal_lanceur;
pub mod portal_lanceur_bus;
pub mod portal_lanceur_carte;
pub mod portal_partage;
pub mod portal_raccourcis;
pub mod portal_raccourcis_bus;
pub mod portal_raccourcis_carte;
pub mod portal_relance;
pub mod portal_screencast;
pub mod portal_screencast_bus;
pub mod portal_screenshot;
pub mod portal_socle;
pub mod portal_usb;
pub mod portal_usb_bus;
pub mod portal_usb_carte;
pub mod printers;
pub mod privacy;
pub mod processes;
pub mod procfs;
pub mod quicklook;
pub mod region;
pub mod render;
pub mod render_gpu;
pub mod rustdesk;
pub mod scaling;
pub mod screens;
pub mod screentime;
pub mod search;
pub mod self_update;
pub mod session;
pub mod session_start;
pub mod settings;
pub mod settings_layout;
pub mod share;
pub mod single;
pub mod smartui;
pub mod smartui_pack;
pub mod sources;
pub mod span;
pub mod storage;
pub mod superviseur;
pub mod switcher;
pub mod takeover;
pub mod textrender;
pub mod theme;
pub mod theme_engine;
pub mod tiling;
pub mod tips;
pub mod tray;
pub mod ui;
pub mod univers;
pub mod update_progress;
pub mod updates;
pub mod users;
pub mod video;
pub mod voice;
pub mod voile;
pub mod volumes;
pub mod wallpaper_fx;
pub mod wayvnc;
pub mod widgets;
pub mod window_profile;
pub mod window_snap;
pub mod windows;
pub mod xdg_desktop;
pub mod zones;

// Traductions : `crate::tr!` et `crate::i18n` partout dans le code.
pub use hyprdesk_i18n::tr;

/// Aide de la ligne de commande (`hyprdesk --help`).
pub const USAGE: &str = "\
hyprdesk — bureau à la demande pour Hyprland

Usage : hyprdesk [--config <fichier>] [commande]

Commandes :
  start             lance hyprdesk et le garde en marche : la ligne de démarrage
                    à mettre dans hyprland.lua
  daemon            lance le démon seul (par défaut) ; une seule instance par session
  daemon --replace  remplace proprement l'instance en place
  toggle            full-desktop, ou no-desktop s'il y est déjà
  toggle-launcher   launcher-only, ou no-desktop s'il y est déjà
  show | hide       full-desktop (fenêtres mises de côté) / no-desktop
  launcher-only     fenêtres en place, lanceur (dock) accessible en bas
  cycle             mode suivant : no-desktop → launcher-only → full-desktop
  settings [paquet[/onglet] | ?mots]
                    ouvre l'écran Réglages (ex. bureau/raccourcis, ou « ?gamma » : sur la recherche), sans changer le mode
  toggle-settings   ouvre les Réglages, ou les referme s'ils sont ouverts (raccourci keys.settings)
  focus <surface>  le clavier va à une surface du shell : bar (barre), dock, notifications,
                    settings (Réglages) ; rien ne se referme, le mode ne change pas
  force-quit        ouvre la boîte « Forcer à quitter » (raccourci keys.force_quit), ou la
                    referme : une ligne par application, confirmation en deux temps
  islands           ouvre la carte des îlots : nommer et colorer un groupe de fenêtres du plan
                    libre, aller à un autre ou y entrer ; ou la referme (Kinesis)
  keyboard-access   bascule l'accès clavier complet : Tab atteint chaque commande des Réglages
                    (raccourci keys.keyboard_access)
  a11y dump         imprime l'arbre d'accessibilité des surfaces, tel qu'un lecteur d'écran le lit
  assistant         ouvre ou referme l'assistant (tiroir LYRA), sans changer le mode
  search            ouvre ou referme le lanceur avec recherche (toutes les applications)
  find              ouvre ou referme la recherche de fichiers (loupe du dock, :f)
  quicklook <chemin>…
                    Coup d'œil : aperçu du premier fichier ; Espace ou Échap referme, les flèches passent au suivant, Entrée ouvre, Ctrl + Entrée affiche dans le dossier ; la même commande referme
  dirstats <dossier> [--refresh] [--json]
                    occupation d'un dossier : par catégorie de fichiers et par sous-dossier, gardée en cache (--refresh : recalculer)
  browse [chemin]   ouvre le gestionnaire de fichiers choisi
  reveal <chemin>   Afficher dans le dossier : le gestionnaire de fichiers choisi ouvre le dossier, le fichier sélectionné
  files             ouvre les fichiers : KFiles (kinesis-scout), sinon le gestionnaire choisi
                    dans Réglages → Applications (raccourci keys.files, SUPER + E)
  term              ouvre un terminal : celui choisi dans Réglages → Applications
                    (KTerm, kitty… ; raccourci keys.terminal, SUPER + Return)
  perfmon [--tab <onglet>]
                    ouvre KPerf, le moniteur système : performances, processus, groupes
                    (raccourci keys.perfmon, SUPER + ALT + Delete)
  backup [status]   sauvegarde des données (restic) : état, destination, mot de passe au trousseau, prochaine copie
  backup init [--password-stdin] | run | schedule | snapshots
                    crée le dépôt ou s'y relie (mot de passe tiré au hasard, montré une fois), copie maintenant,
                    dit ce que donne backup.schedule, liste les copies
  backup status --follow | stop | check
                    suit la copie en cours en direct ; l'arrête proprement (dépôt déverrouillé, copie
                    notée interrompue) ; vérifie le dépôt (restic check)
  backup ls <copie> <dossier> | restore <copie> <chemin>
                    parcourt une copie ; restaure à côté de l'original, jamais par-dessus (copie : début d'identifiant, ou latest)
  apps              ouvre ou referme la grille des applications (plein écran, catégories)
  overview          vue d'ensemble des fenêtres (overview_command, sinon le sélecteur)
  expose [all]      Exposé : les fenêtres de l'espace en vignettes (all : tous les espaces) ;
                    flèches, Entrée, frappe pour filtrer, Échap ; la même commande referme
                    (raccourci keys.expose, quatre doigts vers le haut)
  characters        emoji et symboles : le lanceur en mode :e (catégories, récents, teintes) ;
                    Entrée insère dans la fenêtre active, Maj + Entrée copie seulement
                    (raccourci keys.characters, SUPER + CTRL + Space) ; la même commande referme
  notifications [list | dnd [on [1h|soir] | off] | focus [<mode> [1h|soir] | off] | clear]
                    notifications de hyprdesk : historique, Ne pas déranger (une heure, jusqu'à ce soir),
                    modes Concentration (focus seul : la liste)
  ask <titre> <texte>
                    demande à LYRA (nouvelle conversation, affichée)
  switch [prev]     sélecteur de fenêtres (Alt+Tab, keys.switch) : ouvre, ou passe
                    à la fenêtre suivante (prev : précédente)
  tour              ouvre les réglages sur la visite guidée
  wizard            assistant de configuration : les premiers réglages, étape par étape
                    (paquet : desktop, icons, launcher, wallpaper, widgets, bar,
                    screens, workspaces, effects, theme…)
  export [fichier] [--theme] [--screens]
                    archive du setup à partager (configs, plugins, fonds d'écran ;
                    --theme : le thème seul — couleurs, fonds, effets ;
                    --screens : monitors.lua aussi)
  import <archive> [--theme] [--dry-run] [--screens]
                    applique un setup partagé (sauvegarde l'actuel d'abord) ;
                    --theme : n'en prendre que le thème (une archive de thème
                    ne change jamais que le thème)
  theme [list]      « Thèmes personnels »
  theme new <image|pack.zip|dossier> [--name NOM]
                    crée un thème depuis une scène : couleurs tirées de l'image,
                    scène étalée sur tous les écrans (bureau et verrouillage)
  theme apply <nom|archive>
                    applique un thème (le reste de la configuration ne change pas)
  fx compare <effet> [a,b,c|all] [--seconds N] [--rounds N]
                    compare un effet à l'œil : chaque valeur posée en direct et
                    nommée à l'écran (ex. : fx compare blur.variant 4,5,6),
                    puis la valeur d'origine remise
  wallpaper split <image> [dossier] [--scale N]
                    découpe une scène selon la disposition des écrans : une
                    image par écran (<écran>.png) ; --scale 2 pour du HiDPI
  context           décrit l'environnement hyprdesk (Markdown), pour un assistant IA
  lock              verrouille la session (écran de verrouillage de hyprdesk)
  open <rôle>       lance l'application par défaut : browser, terminal, files, editor,
                    image, video, audio, pdf, mail, ai
  launch <app>      lance une application par l'identifiant de son .desktop (ex. org.mozilla.firefox)
  config            réglages en ligne de commande, par paquet :
                    config [list [paquet]] | get <clé> | set <clé> <valeur> | unset <clé>
                    config history | diff <id> | rollback <id|date> [--yes] : historique sur 30 jours
  menu <module>     ouvre un menu de la barre (volume, clock, tray, reseau, session…)
  osd <volume|mic|brightness|kbd> <+N|-N|toggle>
                    règle le son ou la luminosité (touches XF86, keys.media)
  media <play-pause|next|previous|status|seek ±N>
                    commande le lecteur en cours (MPRIS) ; status : son état
                    (clé=valeur) ; seek : avance ou recule de N secondes
  voice [setup|say [--en] <texte>|status]
                    LYRA vocale : installe Piper et Vosk (hors ligne), fait
                    parler la voix, ou dit si tout est prêt
  key <touche> [mods]
                    envoie une touche à la fenêtre active (télécommande du
                    Panorama) : key Up, key Return, key f, key Tab SHIFT
  capture <zone|fenetre|ecran>
                    capture d'écran (Images/Captures, copiée ; touches Impr)
  capture texte [image]
                    copie le texte d'une zone ou d'une image (tesseract ; CTRL + Impr)
  capture enregistrer [zone] | capture arreter
                    enregistre l'écran actif ou une zone (Vidéos/Enregistrements),
                    ou arrête l'enregistrement en cours
  greeter [--tty | --demo] [--window]
                    écran de connexion pour greetd (connexion, choix de l'environnement) ;
                    --tty : au terminal ; --demo : sans greetd, pour l'essayer ;
                    --window : fenêtre ordinaire plein écran (cage, sans layer-shell)
  install-wizard [--script-dir <dépôt>] [--dry-run]
                    assistant d'installation (scripts/install.sh sous Wayland) : mêmes
                    choix et étapes que l'assistant texte ; --dry-run : simulé, rien n'est lancé
  greeter setup <status|profile|packages|install|enable|restore>
                    met l'écran de hyprdesk à la place de GDM (en root ; Réglages →
                    Écran de connexion) ; restore : revient au gestionnaire d'avant
  mymfa <open|unlock|setup|lock|codes|logins>
                    trousseau myMFA : fenêtre complète, déverrouillage, création du coffre, verrouillage, lanceur sur
                    les codes 2FA (:2fa) ou les mots de passe (:mdp)
  panorama [toggle|show|hide|page <n|id>|detect|preview [LxH]|icons [sources|music|shortcuts|all] [--force]|fullscreen]
                    Panorama des écrans bandeau tactiles : afficher, escamoter, aller à une
                    page ; detect : relit les écrans et refait les propositions ;
                    preview : aperçu en fenêtre flottante (2560x720 par défaut) ;
                    icons : icônes des sources vidéo et des raccourcis dessinées par SmartUI (LYRA)
  panorama layout <single|1x2|1x3|2x2|3x3|dashboard> | video <n|nom|close>
                    une page, l'écran découpé en zones ou la composition ; ouvre une source du
                    widget Vidéo (Free TV, Netflix…) dans sa zone, ou la ferme
  polkit-ui         agent d'authentification polkit de la session (lancé par le démon)
  polkit-agent      agent d'authentification polkit au terminal (essai, ou session sans démon)
  updates [--upgrade | --refresh | --report]
                    paquets à mettre à jour (pacman, AUR, apt, dnf, zypper, flatpak) ;
                    --upgrade : mise à jour non interactive (pkexec), échec confié au démon
  self-update [--install]
                    hyprdesk installé depuis un dépôt cloné : dernière release de GitHub
                    comparée à cette version (code 10 : mise à jour disponible) ;
                    --install : lance scripts/update.sh
  gpu [status | nvidia | display | vfio | toggle] [--boot | --next-boot] [--device <adresse>]
                    GPU NVIDIA réservé aux VM : bascule à chaud entre vfio-pci et nvidia
                    (pkexec) ; --boot : garde aussi ce pilote aux prochains démarrages
                    display : nvidia avec les écrans branchés sur la carte (nvidia_drm)
                    --next-boot : pilote des prochains démarrages, sans basculer maintenant
  reload            relit la configuration
  status            état du démon
  quit              arrête le démon
  restart           relance le démon
  logs [-f] [-n <lignes>]
                    journal de hyprdesk (-f : en direct)
  chat-mock         faux moteur d'assistant (protocole serve, pour essais)
  preview [dossier] aperçu isolé ; capture les vues si un dossier est fourni
  check [fichier]   exécute et vérifie la configuration sans modifier le démon
  doctor            dépendances externes : présentes, absentes, et ce qui en dépend
  doctor --missing  les absentes, une par ligne (nom, paquet Arch, fonction ; tabulations)
  autostart [list | add | remove | on | off <commande>]
                    démarrage automatique (autostart.lua, hyprland.lua, XDG)
  hyprland-check [--json]
                    ménage de hyprland.lua : erreurs, doublons, conflits avec hyprdesk
  hyprland-fix (--safe | <ligne>… | <fichier>:<ligne>… | backups)
                    applique les corrections du ménage (copie de hyprland.lua d'abord ;
                    binds.lua:28 : une ligne d'un fichier que hyprland.lua charge)
  polkit-take [--dry-run | --check]
                    rend l'agent polkit à hyprdesk : coupe les lancements d'un autre agent
                    (hyprland.lua et ce qu'il charge, services --user, processus)
  window-places [forget]
                    places des fenêtres choisies en plein bureau ; les oublier
  icons [list | add app|path|exec <valeur> | remove <id>]
                    icônes du bureau
  app-theme [status | apply]
                    thème de hyprdesk appliqué aux applications (kitty, GTK, Qt)
  color-test        mire plein écran des couleurs sur tous les écrans (ouvre ou ferme)
  screen-match [<référence> <écran>]
                    accorde deux écrans voisins (position, couleurs) d'après une photo (ouvre ou ferme)
  screens-off       éteint tous les écrans sans mettre la machine en veille ;
                    un changement de volume les rallume (idle_wake_volume)
  colors [list | set <écran> <réglage> <valeur> | reset <écran> | calibration <écran> <fichier>|none | diag | free [--disable]]
                    couleurs de chaque écran (luminosité, contraste, gamma, canaux, calibration)
  power <suspend|hibernate|reboot|poweroff>
                    veille, hibernation, redémarrage, extinction (logind ou elogind)
  lid [status | close | open]
                    capot du portable : état et effet de sa fermeture (Réglages → Verrouillage → Veille)
  window minimize | maximize | close | hide | snap <left|right|up|down|restore>
                    fenêtre active : réduire (le dock la rappelle), agrandir, fermer
  keys              raccourcis de hyprdesk : où ils agissent, conflits avec hyprland.lua
  binds [split]     raccourcis de hyprland.lua à ranger dans binds.lua (fait au démarrage)
  init              écrit la configuration d'exemple si aucune n'existe
  keyboard [disposition [variante [options]]]
                    clavier de la session : sans argument, celui en vigueur ;
                    sinon appliqué et écrit dans inputs.lua (ex. keyboard fr azerty)
  stubs [dossier]   écrit les définitions LuaLS (hyprdesk.meta.lua) pour l'autocomplétion
  snippet           lignes à ajouter à hyprland.lua (raccourci, flou, démarrage)
  index daemon      démon d'indexation des fichiers (recherche :f du lanceur) ;
                    options : --paths /a,/b --exclude nom --interval secondes
  index query <mot> cherche dans l'index (--limit N) : nom, type, chemin, taille
  index status      état de l'indexation (JSON) ; rebuild : rescan complet ;
                    stop : arrêt propre (sauvegarde du snapshot)

Configuration : $HYPRDESK_CONFIG, sinon ~/.config/hypr/hyprdesk.lua";

/// Extrait de `hyprland.lua` (`hyprdesk snippet`).
pub const SNIPPET: &str = r#"-- hyprdesk : à ajouter dans ~/.config/hypr/hyprland.lua

-- Démarrage, dans le bloc hl.on("hyprland.start", …), avec systemd, OpenRC ou
-- un autre : hyprdesk se relance seul après un plantage et remplace hyprpaper.
-- Une seule instance tourne : une ligne de trop ne fait rien.
hl.exec_cmd("hyprdesk start")

-- Les raccourcis de hyprdesk (SUPER + D par défaut) sont installés par
-- hyprdesk lui-même : voir hd.config({ keys = … }) ou Réglages → Bureau.
--
-- Bureau affiché, les raccourcis de Hyprland sont suspendus (submap
-- « hyprdesk ») : ils n'agissent plus sur les fenêtres cachées. Pour en
-- garder un actif sur le bureau, marquez-le submap_universal, par exemple
-- le changement de workspace (le bureau suit alors le workspace) :
hl.bind(mainMod .. " + ampersand", hl.dsp.focus({ workspace = 1 }), { submap_universal = true })
hl.bind(mainMod .. " + Right",     hl.dsp.focus({ workspace = "+1" }), { submap_universal = true })

-- Captures : ajouter submap_universal AUX raccourcis existants (ne pas les dupliquer).
-- Sans cette option, Print et les autres raccourcis de capture sont suspendus sur le bureau.
-- Exemples :
-- hl.bind("Print", hl.dsp.exec_cmd("hyprshot -m region --clipboard-only"), { submap_universal = true })
-- hl.bind("SUPER + Print", hl.dsp.exec_cmd("hyprshot -m output -m active"), { submap_universal = true })

-- Barre de hyprdesk (hd.bar) : flou derrière elle, comme une barre classique.
hl.layer_rule({ name = "hyprdesk-bar-blur", match = { namespace = "^hyprdesk-bar$" }, blur = true, ignore_alpha = 0.2 })
"#;

pub mod companion;
