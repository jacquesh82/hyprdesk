# Guide d'utilisation de hyprdesk

[English version](GUIDE.md) · [Retour au README](../README.fr.md)

Ce guide détaille chaque fonction de hyprdesk. Pour l'architecture et la
liste complète des clés de configuration, voir le
[guide avancé](ADVANCED.md) (en anglais).

- [Installation en détail](#installation-en-détail)
- [Désinstaller et tout restaurer](#désinstaller-et-tout-restaurer)
- [Ce que hyprdesk remplace](#ce-que-hyprdesk-remplace)
- [Le bureau et ses modes](#le-bureau-et-ses-modes)
- [Raccourcis et binds.lua](#raccourcis-et-bindslua)
- [Régler Hyprland depuis les Réglages](#régler-hyprland-depuis-les-réglages)
- [Contrôles de session et récupération](#contrôles-de-session-et-récupération)
- [Recherche de fichiers](#recherche-de-fichiers)
- [Panorama](#panorama)
- [LYRA et SmartUI](#lyra-et-smartui)
- [Le trousseau myMFA](#le-trousseau-mymfa)
- [Widgets et plugins](#widgets-et-plugins)
- [Dépannage](#dépannage)

## Installation en détail

Deux chemins : le **paquet de la dernière release** (recommandé, aucun
compilateur pour hyprdesk), ou **compiler le dépôt en l'état** avec
`scripts/install_nightly_build.sh` (le dernier commit, ou votre arbre de
travail modifié).

`scripts/install.sh` télécharge le paquet de la release et l'installe avec
votre gestionnaire de paquets. Installation manuelle :
`apt install ./hyprdesk_*.deb`, `dnf install hyprdesk-*.rpm` ou
`pacman -U hyprdesk-*.pkg.tar.zst`. Toutes les versions sont sur la
[page des releases](https://github.com/jacquesh82/hyprdesk/releases).

L'assistant propose la langue et le clavier, passe en revue les dépendances et
demande quelles intégrations activer. Par défaut, il n'installe que le bureau :
l'écran de connexion, LYRA et myMFA restent décochés tant que vous ne les
choisissez pas, et rien ne change hors de votre session. Si Hyprland est plus
ancien que 0.57, l'assistant propose de le mettre à jour ; reconnectez-vous
ensuite à Hyprland.

Sa première question est le compositeur (`--compositor kinesis|hyprland`).
**Kinesis**, par défaut, vient avec le bureau et ne demande pas Hyprland ;
**Hyprland** demande la version 0.57 ou plus, installée avant. La seconde est le
mode. **Installation complète** (`--mode full`, le choix par défaut avec
Kinesis, à la première installation) pose l'écran de connexion Kinesis
(greetd) et ses entrées de session. **Dans la session courante**
(`--mode session`, le choix par défaut sur Hyprland) garde votre session et
votre gestionnaire de connexion ; sur Hyprland, le bureau démarre depuis
`hyprland.lua`. Le mode est retenu (`install_mode`),
montré par `hyprdesk doctor` (section « Installation ») et par Réglages → À
propos ; relancer l'installation le change.

Sous Wayland, `./scripts/install.sh` sans option ouvre l'assistant dans une
fenêtre de hyprdesk (`hyprdesk install-wizard`), au thème du bureau. Ses
étapes sont numérotées à gauche, et celles déjà vues se rouvrent d'un clic :
les prérequis d'abord (l'état du poste, ce qui manque), puis les mêmes
questions, le récapitulatif, et enfin l'avancement avec le terminal. À la première installation, hyprdesk n'est pas encore là : le
paquet de la release est d'abord téléchargé et vérifié (empreinte, signature
si cosign est là), et l'assistant s'ouvre depuis le cache, sans rien
installer ; l'installation reprend ensuite ce paquet. Avec un agent polkit
dans la session, les étapes administrateur passent par lui (pkexec) ; sinon
par sudo au terminal, et le récapitulatif le dit. Hors Wayland, avec
`--no-gui`, ou si l'assistant ne peut pas s'ouvrir (release sans lui, réseau),
les questions sont posées au terminal et la raison est dite en une ligne.

Installé par le paquet seul, hyprdesk affiche les deux modes après
l'installation : dans la session courante, les lignes de `hyprdesk snippet`
(`hyprdesk start`) ; installation complète, en plus
`sudo hyprdesk greeter setup enable`. `hyprdesk config set install_mode
hyprland|full` retient le mode pour doctor et Réglages.

Le paquet installe ses binaires dans `/usr/bin` ; `--from-source` les
compile dans `~/.local/bin`. À côté de `hyprdesk` (le démon et ses
commandes), trois binaires dédiés s'occupent de l'authentification :
`hyprdesk-lock` (verrouillage), `kgreeter` (écran de connexion) et
`hyprdesk-polkit` (agent polkit). Chacun ne contient que son propre code (ni
démon, ni Lua, ni index de fichiers), et `hyprdesk lock`, `hyprdesk greeter`
et `hyprdesk polkit-ui` leur passent la main. Un quatrième,
`hyprdesk-theme-engine`, tient le thème : Réglages → Thème et
`hyprdesk config set theme.*` passent par le même moteur. Un autre les
accompagne : `hyprdesk-portal`, le backend des portails freedesktop
(dialogue de fichiers, captures, sélecteur du partage d'écran, raccourcis
globaux, impression…). Les applications (KFiles, KTerm, KPerf,
KStore, KNotes, KCalc, KDisk) ont chacune leur paquet, à côté de celui du
bureau. `install.sh`, `update.sh` et
`uninstall.sh` les posent, les mettent à jour et les retirent tous de la
même façon, par le paquet comme en compilation ; le bilan de l'installation
vérifie que chacun est en place.

Cinq d'entre eux s'installent aussi seuls, sans le bureau ni son démon :
`bash packaging/lock/install.sh` (verrouillage et sa pile PAM),
`packaging/greeter/install.sh` (écran de connexion par greetd ; le binaire
`hyprdesk` l'accompagne dans `/usr/local/bin`, comme seul outil de mise en
place), `packaging/polkit/install.sh` (agent polkit, démarré par son
propre service ou une ligne de hyprland.lua), `packaging/theme-engine/install.sh` (moteur de thème) et
`packaging/portal/install.sh` (le backend des portails, MLG-462).
Chacun a son `uninstall.sh`, `--dry-run` pour voir ce qui changerait,
`--binary` pour un binaire déjà construit, et propose ses propres
dépendances, prises dans la table ci-dessous.

**Le portail seul.** `hyprdesk-portal` dessine lui-même ses cartes —
dialogue de fichiers avec son panneau d'aperçu, Coup d'œil (Espace) et
Ctrl+F par l'index des fichiers, qu'il lance lui-même
(`hyprdesk-portal index daemon`) —, au thème par défaut sans les réglages
de hyprdesk. Le script pose le binaire (41,7 Mio, lié à la seule
bibliothèque C ; Wayland, Vulkan, les polices et libmpv sont ouverts à
l'exécution), son activation D-Bus et
`hyprdesk.portal`, puis relance le socle et le frontend sans demande en
cours (`hyprdesk-portal relancer`). Wallpaper n'est pas déclaré : le fond
d'écran se pose par le bureau hyprdesk. Le frontend n'emploie que le
backend que nomment les préférences du bureau : le script écrit
`~/.config/xdg-desktop-portal/<bureau>-portals.conf` s'il n'existe pas (le
`default` du fichier du système gardé), et sinon affiche les lignes à
ajouter sous `[preferred]` ; avec le PKGBUILD, les y mettre soi-même :

```ini
org.freedesktop.impl.portal.FileChooser=hyprdesk;gtk
org.freedesktop.impl.portal.Inhibit=hyprdesk;gtk
org.freedesktop.impl.portal.Background=hyprdesk;gtk
org.freedesktop.impl.portal.Access=hyprdesk;gtk
org.freedesktop.impl.portal.AppChooser=hyprdesk;gtk
org.freedesktop.impl.portal.Screenshot=hyprdesk;hyprland
org.freedesktop.impl.portal.GlobalShortcuts=hyprdesk;hyprland
org.freedesktop.impl.portal.Print=hyprdesk;gtk
org.freedesktop.impl.portal.DynamicLauncher=hyprdesk;gtk
org.freedesktop.impl.portal.Account=hyprdesk;gtk
org.freedesktop.impl.portal.Usb=hyprdesk;gtk
```

`uninstall.sh` ne retire ce fichier que tant que sa première ligne est la
marque du script.

Les dépendances facultatives (captures, OCR, Coup d'œil avec mpv, Firefox
ou LibreOffice, sauvegarde par restic, impression par CUPS…)
viennent d'une seule table,
[`packaging/dependances.tsv`](../packaging/dependances.tsv) : la fonction,
le paquet sur Arch, Debian et Ubuntu, Fedora et openSUSE, et ce qui est
sondé. L'installation dit celles qui manquent, avec les prérequis, dès ses
contrôles préalables, avant toute modification ; son étape « Dépendances
facultatives » les installe (`--optional-deps ask|all|none`), `update.sh` propose
celles qui manquent encore après une mise à jour, et `hyprdesk doctor` comme
les paquets suivent la même table.

Le script ajoute aussi une ligne de démarrage à `hyprland.lua`, la même avec
systemd, OpenRC ou un autre : `hl.exec_cmd("<chemin>/hyprdesk start")`.
hyprdesk se supervise ensuite lui-même : il revient après un plantage et tient
son journal (`hyprdesk logs`). La ligne des versions jusqu'à la 0.4, qui
démarrait `hyprdesk.service`, est remplacée et le service retiré ; une ligne
écrite par vous est gardée, avec le service qu'elle démarre. Le script crée
`~/.config/hypr/hyprdesk.lua` s'il manque et sauvegarde `hyprland.lua`
avant d'y toucher (`hyprland.lua.avant-hyprdesk-*.bak`). Le bilan final
montre les composants en marche et ce qu'il reste à faire.

Le bureau se déclare aussi comme tel : une session « hyprdesk » s'ajoute à
`/usr/share/wayland-sessions` (par le paquet, ou par `scripts/install.sh`
avec sudo), avec les bureaux `hyprdesk;Hyprland`. Au démarrage de la session,
`XDG_CURRENT_DESKTOP` vaut `hyprdesk:Hyprland` — Hyprland ne posant
« Hyprland » que si la variable manque — et les applications filtrées par
bureau (`OnlyShowIn`, `NotShowIn`) continuent de s'afficher : le lanceur et
le dock montent ce qui vaut pour ces bureaux. Retirer la session
(désinstallation) rend la valeur d'origine à la prochaine connexion.

La session lance Hyprland par `start-hyprland`, le veilleur de Hyprland,
comme la session de Hyprland lui-même : Hyprland 0.57 avertit au démarrage
quand il est lancé directement (« Hyprland was started without
start-hyprland »). `scripts/install.sh` et `scripts/update.sh` remettent à
jour une session qui diffère de celle du dépôt, pas seulement une session
absente ; le changement vaut à la prochaine connexion. Dans Hyprland,
`hyprdesk doctor` signale une session à vous qui lance Hyprland directement
et donne le conseil, sans toucher à votre gestionnaire de connexion.

Au premier démarrage, un assistant de configuration visuel passe en revue
l'essentiel : langue, écrans, clavier, applications par défaut. Chaque choix
s'applique aussitôt ; le bouton Fermer de son en-tête, ou Échap, le quitte à
toute étape. Sans souris : Entrée passe à l'étape suivante, Tab atteint chaque
commande de la page et Espace ou Entrée l'actionne, Ctrl + Tab va de la page
aux boutons et aux étapes. La personnalisation attend : thème et fond d'écran, barre,
bureau, performance et veille gardent leurs réglages par défaut. Le bouton
**Assistant** des Réglages ou `hyprdesk wizard` rouvrent l'assistant avec
toutes ses étapes.

### Options d'installation

```bash
./scripts/install.sh --help
```

Avec des options, ou sans terminal, l'assistant est sauté. L'installateur
peut installer les dépendances de construction qui manquent et utiliser rustup
dans `~/.cargo` si la Rust du système est trop ancienne.

| Option | Ce qu'elle contrôle |
| --- | --- |
| `--compositor kinesis\|hyprland` | le compositeur : `kinesis` installe `kinesis_desktop`, qui l'apporte ; `hyprland` installe `hyprdesk`, sur un Hyprland 0.57 ou plus déjà là. Sans elle : celui de la session ou du bureau déjà installé, sinon `kinesis` si la release a son paquet (à partir de la 0.6.0) ou en compilation, sinon `hyprland`. `update.sh` et `uninstall.sh` l'ont aussi, pour une machine qui a les deux bureaux |
| `--mode full\|session` | installation complète (écran de connexion Kinesis par greetd, entrées de session) ou dans la session courante (votre session et votre gestionnaire de connexion restent). Sans elle : le mode retenu à la dernière installation, sinon `full` si l'écran de connexion de Kinesis est déjà là ; sinon, à la première installation, `full` avec Kinesis si greetd est possible ici, `session` sur Hyprland. Retenu dans la configuration (`install_mode`, où `session` s'écrit `hyprland`, son ancien nom, encore accepté) ; relancer l'installation le change (revenir à `session` rend le gestionnaire de connexion d'avant) |
| `--defaults` | choix par défaut, sans assistant |
| `--plan` | imprime les choix et les étapes (format de `scripts/install-plan.sh`) sans rien modifier |
| `--lang fr\|en\|auto` | langue de l'interface et de l'installateur |
| `--keyboard fr:azerty` | clavier de la session, `disposition[:variante[:options]]` |
| `--system-keyboard` | applique la même disposition à tout le système |
| `--greeter` / `--no-greeter` | `--greeter` vaut `--mode full` ; `--no-greeter` laisse l'écran de connexion tel quel cette fois, quel que soit le mode |
| `--optional-deps ask\|all\|none` | comment traiter les dépendances facultatives |
| `--widget-deps` / `--no-widget-deps` | installe les programmes des widgets Réseau, Bluetooth et énergie (NetworkManager, bluez, power-profiles-daemon, brightnessctl) et démarre leurs services, ou les laisse de côté. Coché dans l'assistant. NetworkManager n'est pas proposé quand un autre programme tient le réseau (dhcpcd, systemd-networkd, iwd…), ni power-profiles-daemon à côté de TLP, tuned ou auto-cpufreq |
| `--hyprfiles`, `--hyprterm`, `--hyprperf`, `--hyprstore`, `--hyprnote`, `--hyprcalc`, `--hyprdisk` / `--no-…` | installe cette application, ou la laisse de côté. Chacune a sa case dans l'assistant, cochée par défaut, et se met à jour avec hyprdesk. KNotes devient l'éditeur par défaut des fichiers texte (texte, Markdown, YAML, JSON, XML, TOML, CSV, journaux) qui n'en ont pas encore ; un éditeur que vous avez choisi le reste |
| `--no-apps` | écarte les six : le bureau seul |
| `--lyra` / `--no-lyra` | installe l'assistante LYRA, ou non (non, sauf demandée ; gardée si déjà là) |
| `--mymfa` / `--no-mymfa` | installe le trousseau myMFA, l'intégration Secret Service et le module PAM, ou non (non, sauf demandé ; gardé si déjà là) |
| `--no-hyprbars` | passe le plugin de barres de titre Hyprbars |
| `--fingerprint` / `--no-fingerprint` | lecteur d'empreintes détecté (par défaut : oui) : installe fprintd, déverrouille au doigt, propose d'enregistrer un doigt |
| `--from-source` | compile hyprdesk depuis ce dépôt au lieu d'installer la release (ce que fait `scripts/install_nightly_build.sh`) |
| `--no-deps` | gérez les prérequis vous-même ; `scripts/deps.sh --dry-run` les vérifie |
| `--no-autostart` | passe l'entrée de démarrage de Hyprland |
| `--no-lock-key` | passe le raccourci de verrouillage `SUPER + L` |
| `--remove-hyprpaper` | retire hyprpaper du démarrage automatique |
| `--keep-polkit-agent` | garde l'agent polkit déjà lancé (polkit-kde, hyprpolkitagent…) au lieu de celui de hyprdesk |
| `--verbose` | sortie complète des commandes au terminal |

### Intégrations

- **LYRA** vit dans **KChat**, compilé depuis [`kapps/kchat`](../kapps/README.md). Son serveur d'outils (`hyprpanel`) vient de [mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools) : l'installateur en compile la release publiée avec cette version de hyprdesk ([`scripts/versions.sh`](../scripts/versions.sh)). `HYPRDESK_LYRA_SRC` pointe vers une copie locale, `HYPRDESK_LYRA_REF` choisit un autre tag ou une branche (`main` suit le développement).
- **myMFA** est un trousseau pour mots de passe et codes 2FA. `HYPRDESK_MYMFA_SRC` pointe vers une copie locale de [mindlog.mymfa.clients](https://github.com/lelabnet-creator/mindlog.mymfa.clients), `HYPRDESK_MYMFA_REF` choisit un autre tag ou une branche que la release du client Linux de `scripts/versions.sh`. Si l'installateur n'atteint pas le dépôt, il en note la raison au journal et continue.
- **Hyprbars** ajoute les boutons réduire, agrandir et fermer en bureau complet. hyprdesk le compile lui-même, sans mot de passe, contre le Hyprland installé, et le recompile en arrière-plan à chaque mise à jour de Hyprland (il faut `git`, `make` et `g++`).

`HYPRDESK_INSTALLER_TUI=0` remplace whiptail par des questions au terminal.
`NO_COLOR=1` ou `HYPRDESK_COLOR=0` coupe les couleurs, et `HYPRDESK_ASCII=1`
choisit les icônes ASCII.

### Mettre à jour

Depuis le dépôt cloné, `./scripts/update.sh` relève puis applique les mises à
jour. Le script réutilise les options de votre installation et s'arrête si le
dossier contient des modifications locales. `--check` ne donne que le relevé
(code de sortie `10` : mise à jour disponible), `--yes` applique sans
question. Installé par le paquet, il suit la release publiée ; compilé
depuis le dépôt (`install_nightly_build.sh`), il recompile quand le dépôt a
avancé depuis le commit de la compilation, ou qu'un binaire manque. Les
dépendances facultatives absentes sont dites, puis proposées après la mise
à jour (`--optional-deps ask|all|none` ; `none` sans terminal ou avec
`--yes`). Seul hyprdesk est relancé : à son démarrage, hyprdesk
relance un backend de portail remplacé, puis le portail, sans demande en
cours, et xdg-desktop-portal-hyprland sans partage d'écran en cours.

Installé depuis un dépôt cloné, hyprdesk relève aussi de lui-même les
releases publiées sur GitHub, une fois par jour par défaut (Réglages → À
propos → Mises à jour de hyprdesk, ou `self_update` et `self_update_hours`).
Par défaut, une notification paraît, dont le bouton **Mettre à jour** ouvre
`scripts/update.sh` dans un terminal ; `install` lance plutôt
`update.sh --yes --release X.Y.Z` en arrière-plan (le mot de passe
administrateur peut être demandé, hyprdesk redémarre à la fin, le compte
rendu arrive en notification) ; `off` coupe le relevé. Avec `install`, rien
n'est tiré ni installé si [cosign](https://docs.sigstore.dev/) ne confirme pas
que la release est signée, et pour ce commit précis : sans cosign, hyprdesk se
contente de vous prévenir. `hyprdesk self-update` relève à la
main (code de sortie `10` : mise à jour disponible), `--install` lance
`update.sh`.

## Désinstaller et tout restaurer

```bash
./scripts/uninstall.sh --dry-run   # ce qui changerait, sans rien toucher
./scripts/uninstall.sh             # récapitulatif, confirmation, puis désinstallation
./scripts/uninstall.sh --restore   # tout remettre exactement comme avant hyprdesk
```

**Essayer hyprdesk est sans conséquence.** Avant toute modification,
`install.sh` garde une fois pour toutes l'état d'origine dans
`~/.local/state/hyprdesk/origine/`. Cela couvre les fichiers qu'il peut
toucher : `~/.config/hypr`, kitty, GTK, applications par défaut, services
utilisateur activés, masqués ou lancés. Cela couvre aussi les fichiers
système (écran de connexion, PAM, clavier, polkit, GPU) et les paquets
qu'il installe. `--restore` remet le tout. Ce qui est apparu depuis est
rangé dans `~/hyprdesk-avant-restauration-<date>/`, jamais effacé. Les
paquets installés pour hyprdesk sont proposés au retrait
(`--remove-packages` : sans question). Une mise à jour de Hyprland faite à
l'installation n'est pas défaite.

Une désinstallation simple suit le mode d'installation (celui retenu, ou
`--mode full|session`). Installation complète : l'écran de connexion d'avant
revient et la session « hyprdesk » part. Dans la session courante : votre gestionnaire
de connexion reste tel quel. Dans les deux, la ligne de démarrage quitte
`hyprland.lua`, et le service, les binaires et la police sont retirés ; les
fichiers du paquet hyprdesk restent avec lui, et la liste finale donne la
commande qui retire le paquet. Elle ôte
les lignes de hyprdesk de `hyprland.lua` et `binds.lua` : `SUPER + L`
revient à hyprlock. Les services que hyprdesk avait pris en charge (agent
polkit, hyprpaper…) repartent. Chaque fichier modifié est d'abord copié
(`*.avant-desinstallation-hyprdesk.bak`), et la modification est annulée si
Hyprland signale une nouvelle erreur. Votre configuration reste pour une
réinstallation, sauf avec `--purge` ; `--lyra` et `--mymfa` retirent aussi
LYRA et myMFA.

## Ce que hyprdesk remplace

hyprdesk prend en charge ce qui demandait, dans une session, un outil à lui
tout seul. La page Configuration de Hyprland signale ce qui reste en marche,
et LYRA peut le ranger avec vous.

**Remplacés** : hyprdesk fait le travail.

- **Fond d'écran** (`hyprpaper`) : dessiné nativement, par workspace et par
  écran, avec diaporamas et fondus ; l'installateur peut retirer hyprpaper de
  l'autostart. Une image ou une **vidéo en boucle** (mp4, webm…) par règle.
  Le portail Wallpaper est servi par hyprdesk : « Définir comme fond
  d'écran » d'une visionneuse, d'un navigateur ou d'une application Flatpak
  ouvre une carte d'aperçu et de confirmation (destination : bureau, écran
  de verrouillage ou les deux), copie l'image dans les fonds de hyprdesk et
  la pose par le réglage habituel. Le portail Inhibit aussi : une
  application qui empêche la veille (lecteur vidéo, gravure…) la retient
  vraiment, et la lâche à sa demande. Le portail Background : une
  application Flatpak qui veut tourner en arrière-plan ou démarrer avec la
  session passe par une carte « Autoriser / Fermer » (avec la case de
  démarrage automatique) ; l'entrée posée se voit et se règle dans
  Réglages → Démarrage automatique.
- **Écran de connexion** (`GDM`, `SDDM`, `LightDM`) : un greeter sous greetd
  prend la place au prochain démarrage, avec systemd ou OpenRC ; `sudo hyprdesk greeter
  setup restore` revient à l'écran d'avant. Fond image ou **vidéo en boucle**
  (rendue par mpv en GPU quand il est là, décodée par hyprdesk sinon), vidéo
  livrée par défaut, et formulaire placable en neuf points de l'écran.
- **Écran de verrouillage** (`hyprlock`) : verrouillage natif
  (ext-session-lock-v1) avec PAM et empreinte au besoin ; la liaison
  SUPER + L est réécrite vers `hyprdesk lock`. Il tourne dans son propre
  binaire (`hyprdesk-lock`) et sa propre scope systemd : redémarrer ou
  mettre à jour hyprdesk ne l'emporte jamais.
- **Secret Service** (`gnome-keyring`) : avec myMFA, son démon tient le
  Secret Service. hyprdesk importe les secrets de gnome-keyring, masque ses
  unités, et un clic les lui rend.
- **Couleurs des écrans** (`wlsunset`, `gammastep`, `redshift`) : luminosité,
  contraste et gamma par écran, par tables gamma ; `hyprdesk colors free`
  arrête (et peut désactiver) un programme qui les tient encore.
- **Disposition des écrans** (écrite dans `monitors.lua`) : position,
  rotation, échelle, écran principal et branchement à chaud, appliqués en
  direct ; un `monitors.lua` existant est repris, pas écrasé.
- **Accord de deux écrans** : Réglages → Écrans → **Alignement et couleurs
  automatiques** ouvre un assistant, pour une fenêtre coupée en escalier ou qui
  change de teinte d'un écran à l'autre. Choisir les deux écrans, viser le code
  avec le téléphone (même réseau), photographier la mire affichée sur les deux :
  hyprdesk montre le décalage et l'écart de couleur mesurés, puis les corrige.
  La position et les couleurs se retouchent à l'œil, ou reviennent à avant. Sans
  téléphone : choisir une photo, ou régler à l'œil. `hyprdesk screen-match`
  l'ouvre aussi.

**Fournis, en cohabitation** : hyprdesk ne prend le service que si personne
ne le tient. Cela vaut pour le démon de notifications (`mako`, `dunst`…
restent maîtres s'ils tournent), l'agent polkit (un agent déjà enregistré
garde la session) et le StatusNotifierWatcher de la zone de notification.

Quand hyprdesk tient les notifications, chacune s'affiche en haut à droite de
l'écran actif, dans une carte du thème. Une notification critique y reste
jusqu'à ce qu'on la ferme ; les autres y restent au moins la durée réglée
(« Durée d'affichage ») : une application peut demander plus longtemps, jamais
moins. Une notification de basse urgence ne montre pas de
bulle et va directement à l'historique (widget `notifications`), comme toute
notification sous Ne pas déranger, sauf la critique. Une action ou une
fermeture que son application n'a pas reçue est annoncée par une notification
de Hyprland, avec sa cause.

Une action peut se déclarer destructrice — effacer, abandonner — en préfixant
sa clé par `destructive:` (`destructive:erase`, avec `notify-send -A
"destructive:erase=Tout effacer"` par exemple) : la spécification freedesktop
ne définit rien ici, c'est la convention de hyprdesk. Son bouton se distingue
des autres, en rouge comme une entrée de menu destructive, et l'application
reçoit la clé telle quelle quand on l'appelle.

Le Silence (Ne pas déranger) choisit sa fin à l'activation, dans le centre de
contrôle de Continuité : une heure, jusqu'à ce soir (18 h) ou jusqu'à
désactivation. Il s'éteint seul à son échéance, et sa tuile dit jusqu'à quand
(« Silence · jusqu'à 18:00 »). En ligne de commande :
`hyprdesk notifications dnd on [1h|soir]`.

Les modes Concentration (Réglages → Concentration, groupe Énergie et
notifications) sont des Silences nommés. « Ne pas déranger » est le Silence
ordinaire ; « Travail » et « Nuit » sont livrés, et « Ajouter un mode » en crée
d'autres. Chaque mode laisse passer les notifications de ses applications
autorisées : celles qui ont déjà notifié, celles dont l'entrée de bureau
déclare en envoyer (`X-GNOME-UsesNotifications=true`) et toute application
installée choisie au menu « Autoriser une autre application… » — la clé est
l'identifiant de l'entrée de bureau, celui que l'application donne dans
l'indice `desktop-entry` de ses notifications. Un mode s'allume à la demande
(« Activer… » : une heure, jusqu'à ce soir ou jusqu'à désactivation), depuis
la carte Silence du centre de contrôle, ou à heures fixes : « Activer à heures
fixes », de… à… (la fin peut tomber le lendemain), les jours choisis. Il
s'éteint à la fin de sa plage ; éteint à la main, il attend la plage suivante.
Allumé, sa tuile prend son nom. « Allumage automatique → Pendant un partage
d'écran » choisit le mode qui s'allume quand une application partage ou
enregistre l'écran (visioconférence par le portail, OBS… : les événements
`screencast` de Hyprland) ; il s'éteint à la fin du partage, sauf si vous
l'avez changé entre-temps, et un mode déjà allumé reste en place (« Jamais »
par défaut). La même page règle le passage des alertes critiques,
application par application. En ligne de commande :
`hyprdesk notifications focus` (la liste), `hyprdesk notifications focus
<mode> [1h|soir]`, `hyprdesk notifications focus off`.

Une application peut demander le silence elle-même, le temps d'une
présentation ou d'un partage d'écran : hyprdesk sert sur
`org.freedesktop.Notifications` les méthodes `Inhibit` et `UnInhibit` et la
propriété `Inhibited` (extension de KDE, reprise par d'autres serveurs). Tant
qu'une demande est tenue, les notifications sont retenues comme sous le
Silence, critiques exceptées ; elle tombe à `UnInhibit` ou quand l'application
quitte le bus, et le résumé des retenues s'affiche alors. La tuile Silence et
Réglages → Concentration disent qui la tient. `Inhibited` vaut aussi pendant
le Silence et les modes Concentration : une application peut s'y conformer.

Le Temps d'écran (Réglages → Temps d'écran, groupe Énergie et notifications)
montre le temps passé aujourd'hui, heure par heure et application par
application, et la semaine. L'application est celle de la fenêtre active,
nommée par sa classe Hyprland — son `app_id` Wayland, qui est l'identifiant
de son entrée de bureau : les Réglages en tirent nom et icône. Le temps
s'arrête après une minute d'inactivité, telle que le compositeur la signale
(`ext-idle-notify-v1`, qui respecte les inhibiteurs : une vidéo qui joue
compte), et tant que la session est verrouillée. L'enregistrement suit
`org.gnome.desktop.privacy remember-app-usage` ; les données restent sur la
machine (`~/.local/state/hyprdesk/temps-ecran`, 30 jours) et « Effacer
l'historique » les retire. « Rappel de pause » (de 20 à 90 minutes
d'activité ; cinq minutes d'absence comptent comme une pause) et « Limite du
jour » envoient une notification par `org.freedesktop.Notifications`, quel
que soit le démon qui le tient ; rien n'est bloqué.

À la fin du Silence — à son échéance comme quand vous le coupez — une bulle de
hyprdesk résume ce qu'il a retenu : « 3 notifications pendant le Silence », et
« de 2 applications » quand elles viennent de plusieurs. Un clic sur cette bulle
ouvre la liste des notifications et la referme ; sans notification retenue, rien
ne s'affiche.

La première notification d'une application demande, dans sa bulle, l'autorisation
de vous en envoyer : « Refuser » ou « Autoriser », au-dessus de son contenu. La
bulle reste jusqu'à votre réponse ou à sa fermeture ; fermée sans réponse, rien
n'est inscrit et la notification suivante redemande. « Refuser » : plus rien de
cette application, ni bulle ni historique. Tant que l'autorisation n'est pas
donnée, rien n'entre dans l'historique.

Réglages → Notifications (groupe Énergie et notifications) reprend ces décisions, application
par application : l'interrupteur « Autoriser », coupé, révoque l'autorisation
comme un refus ; le style de remise dit ce que devient une notification de
l'application — « Bannières » (la bulle s'efface après son délai), « Alertes »
(la bulle reste jusqu'à sa fermeture) ou « Aucune » (l'historique seul, sans
bulle). Une notification critique garde ses règles quel que soit le style. La
page efface aussi l'historique (« Effacer l’historique », à confirmer).

La première notification critique d'une application explique, dans sa bulle,
qu'elle traverse le Silence et reste jusqu'à sa fermeture ; son bouton
« Bloquer pendant le Silence » refuse ce passage à cette application : sous
Silence, ses critiques vont alors à l'historique seules. Fermer la bulle sans
refuser garde le passage. `hyprdesk config reset all --yes` oublie ces
décisions.

Chaque notification gardée dans l'historique est **non lue** jusqu'à ce que
vous ouvriez une liste : la carte Notifications de la barre, le centre de
contrôle de Continuité ou le volet des notifications du Panorama. Leur nombre
figure dans un petit ovale posé sur l'horloge de la barre, à son coin le plus
proche du bord de l'écran (« 99+ » au-delà de 99) ; l'info-bulle de l'horloge
dit le compte. Une notification de basse urgence ou reçue sous Silence, sans
bulle, compte ; une notification transitoire, non. Sans horloge dans la barre,
les listes restent la source. L'état publié
(`$XDG_RUNTIME_DIR/hyprdesk-notifications.txt`) porte le compte dans sa ligne
`unread=N` ; `count=N` reste la longueur de l'historique.

En style de barre `island`, une bulle vivante remplace l'horloge de la pilule
centrale. Un clic sur la pilule ouvre alors la notification en entier — son
corps et ses actions —, avec « Toutes les notifications » et « Calendrier » en
pied de carte : une bulle critique occupe la pilule jusqu'à sa fermeture, le
calendrier de l'horloge reste à portée. Sans bulle vivante, le clic ouvre le
calendrier.

**Orchestrés** : l'outil externe reste, hyprdesk le pilote. Cela vaut pour
`hypridle` (configuration écrite et supervisée), `cliphist` + `wl-clipboard`
(l'historique derrière `:clip`), `hyprsunset` (éclairage nocturne),
`hyprshot` et `wf-recorder` (captures, enregistrement). La barre, le dock et
le lanceur sont natifs aussi. La page Configuration de Hyprland signale les
barres en double (waybar, ags, eww), et une liaison de lanceur existante est
reprise.

Depuis le dock ou la grille des applications, l'icône choisie pulse jusqu'à
l'ouverture de sa fenêtre. Un lancement refusé, une application introuvable :
une notification de Hyprland le dit aussitôt. Sans aucune fenêtre au bout de
cinq secondes, une notification plus discrète propose de relancer
l'application.

Une application se glisse aussi depuis un gestionnaire de fichiers (son
fichier `.desktop`) sur le dock : le dock s'entoure de la couleur d'accent, et
l'application s'épingle en fin de dock au dépôt.

Retirer une application du dock, ou une icône ou un widget du bureau, montre
une bulle « Annuler le retrait » : tant qu'elle est là, elle remet l'élément
à sa place. Elle suit le délai des notifications, et n'existe que lorsque
hyprdesk affiche les notifications.

Un fichier posé sur le bureau prend l'icône de son type dans le thème
d'icônes. Si le thème n'en a pas, il prend celle de l'application qui
l'ouvre, son extension (`MD`, `ZIP`…) en capsule sur le bas.

## Le bureau et ses modes

En tuiles, les fenêtres couvrent l'écran : `SUPER + D` (deux fois : le dock,
puis le bureau complet) ramène le fond d'écran, les icônes et les widgets.
Les fenêtres passent en flottant par-dessus le bureau le temps de
l'utiliser, et retrouvent leur mosaïque quand vous le quittez.

Une fenêtre en plein écran ne cache pas le dock pour de bon : il se retire
au bord de l'écran, et paraît par-dessus la fenêtre quand le pointeur
touche ce bord. Une fenêtre seulement agrandie le laisse à sa place. La
barre fait de même : en plein écran, elle se retire au bord et revient au
survol, avec ses menus. Un menu ouvert à l'entrée ou à la sortie du plein
écran se referme. Une barre réglée sur le calque « par-dessus » reste
visible.

Le mode du bureau est mémorisé par workspace, d'une session à l'autre. Avec
plusieurs écrans, chacun suit le workspace qu'il affiche. **Réglages → Bureau →
Modes imposés** fixe le mode d'un écran ou d'un workspace précis. Une fenêtre
déplacée ou redimensionnée en bureau complet garde sa place, par application
et par workspace ; « Oublier ces places » les efface (**Réglages → Bureau**).

**Style des fenêtres : Hyprland, Windows 11 ou macOS.** **Réglages →
Fenêtres → Style** choisit le comportement des fenêtres, et d'elles seules :
la barre, le dock, le thème et le fond d'écran restent les vôtres.

| Profil | Un workspace s'ouvre | En bureau complet |
| --- | --- | --- |
| Hyprland (défaut) | en mosaïque | à la manière de Windows 11 ; macOS ou vos réglages au choix |
| Windows 11 | en bureau complet | un clic met la fenêtre devant et agit dedans |
| macOS | en bureau complet | le premier clic ne fait que mettre la fenêtre devant |

**Choisir pas à pas…**, en haut de la page, demande le profil, la façon dont les
fenêtres répondent, la souris et le clavier, puis montre ce qui changera. Rien
n'est écrit avant **Appliquer** ; **Revenir à avant** remet tout.

**Gestes de base** montre, sous le style choisi, comment manipuler une fenêtre,
un workspace, son zoom (avec Kinesis) et un écran. Ce sont les touches qui
agissent vraiment ici : une touche coupée ou prise ailleurs n'y figure pas. Le
réglage à la main (focus, barres de titre, bords, touches du style) est dans les
réglages avancés de la page ; une section modifiée y reste visible.

Un workspace en mosaïque garde toujours le comportement de Hyprland, et un
mode imposé l'emporte toujours sur le profil. Les deux styles ajoutent des
barres de titre, redimensionnent les fenêtres par leurs bords et les
aimantent entre elles. Ce que vous changez (dans **Style**, ou le focus dans
**Réglages → Bureau**) est gardé pour ce style ; **Rétablir** rend ses
préréglages. **Mes réglages** reprend le focus et les barres de titre réglés
avant les profils. En ligne de commande : `hyprdesk config set
window_profile windows`, `hyprdesk config set full_desktop_style macos`. Le
focus et les bords sont des options globales de Hyprland : tant qu'un écran
est en bureau complet, ils valent aussi pour un écran voisin en mosaïque.

**Barres de titre.** Style Windows 11 : titre à gauche, réduire, agrandir et
fermer à droite. Style macOS : pastilles rouge, jaune et verte à gauche, titre
au centre ; la verte met en plein écran, Super + F en sort. Un double clic sur
la barre maximise la fenêtre. Si une application
dessine déjà sa barre, coupez celle de hyprdesk dans **Style**
(`hyprbars_exclude`).

**Ancrer une fenêtre au clavier.** En bureau complet, les flèches envoient la
fenêtre sur une moitié de l'écran, un quart, ou la maximisent ; vers le bord
opposé, elle reprend sa taille d'avant.

| | Windows 11 | macOS |
| --- | --- | --- |
| Ancrer | Super + flèches | Ctrl + Super + flèches |
| Fermer la fenêtre | Alt + F4 | Super + W |
| Changer de fenêtre | Alt + Tab, réduites comprises | Super + Tab |
| Réduire | Super + bas, sur une fenêtre ordinaire | Super + M |
| Masquer l'application | | Super + H |

Sur un workspace en mosaïque, les touches d'ancrage passent à la fenêtre
voisine (Windows 11) ou l'échangent (macOS). hyprdesk ne pose ces raccourcis
que là où votre configuration n'a rien : **Style** liste les autres, avec
**Prendre** pour les lui donner. En ligne de commande : `hyprdesk window snap
<left|right|up|down|restore>`, `hyprdesk window hide`.

**Ancrer une fenêtre à la souris.** En bureau complet, glissez la fenêtre par
sa barre de titre : contre le bord gauche ou droit, elle prend une moitié de
l'écran ; dans un coin, un quart ; en haut, elle est maximisée. La zone
s'éclaire avant le relâchement. Glissée ailleurs, la fenêtre reprend sa taille
d'avant. L'option des bords, dans **Style**, coupe cet ancrage
(`window_edges`). Il demande le Hyprbars compilé par hyprdesk : une fenêtre
sans cette barre de titre s'ancre au clavier.

**Navigation au clavier dans le dock.** Ouvrez le dock en mode lanceur seul,
ou par Tab depuis le bureau complet, pour lui donner le clavier. Flèches, Tab
et Maj + Tab changent de case, Début et Fin vont aux bouts, Entrée ou Espace
activent une case. Échap referme le dock ou rend le clavier au bureau
complet.

**Navigation au clavier dans le centre de contrôle.** Tab et Maj + Tab
passent d'un contrôle au suivant ; Ctrl+Tab et Ctrl+Maj + Tab sautent au
premier contrôle du groupe suivant ou précédent ; Page précédente et Page
suivante font défiler les cartes.

**Bascules du centre de contrôle.** Wi-Fi, Bluetooth et les autres commandes
à bascule passent de l'état éteint à l'état allumé en fondu ; tant que la
bascule est en cours, la commande pulse doucement, jusqu'à la réponse. Avec
la transition « Aucune » (Réglages → Animations → Bureau), le changement est
immédiat et la commande affiche « En cours… ». **Thème → Composants →
Réglages rapides → Commandes compactes** réduit Wi-Fi et Bluetooth à leur
symbole : le survol dit le titre et l'état, le clic bascule, le clic droit
(ou le bouton « › » du centre Continuité) ouvre le menu.

**Le clavier à chaque surface.** Quatre raccourcis posent le clavier sur une
surface du shell, sans en refermer ni changer de mode : `CTRL + F2` va à la
barre de l'écran actif, `CTRL + F3` au dock (bureau masqué, il paraît sous les
fenêtres, qui restent en place), `CTRL + F8` donne le clavier aux bulles à l'écran, sinon ouvre le centre de
notifications,
`CTRL + F6` ouvre le volet des Réglages et pose le focus sur son premier champ.
Pressé deux fois, la barre et le dock rendent le clavier aux fenêtres ; le
centre et le volet, qui restent ouverts, le gardent. Un menu de la barre
ouvert au clavier choisit sa première entrée : flèches haut et bas, Tab et
Maj + Tab, Début et Fin passent d'une entrée à l'autre, flèche droite ouvre un
sous-menu et y descend, flèche gauche en remonte, Entrée ou Espace activent
l'entrée, Échap referme le menu ; un lecteur d'écran annonce l'entrée choisie.
Dans le menu Aide, le champ de recherche garde le clavier : flèches haut et
bas passent à ses entrées, Tab ramène au champ.
Dans le volet, Tab et
Maj + Tab ne sortent pas du tiroir : ils passent par ses champs et par les
commandes de son en-tête (Fermer, Visite guidée, Assistant, effacer la
recherche), que l'anneau de focus désigne et qu'Entrée ou Espace activent ; un
clic de souris retire l'anneau.

**Visite guidée.** Chaque bloc de la visite se termine par un essai : un
geste réel, comme changer de mode, ouvrir l'écran des espaces ou la grille
des applications (« Essayer », ou votre raccourci), ou changer l'un des
réglages présentés dans le tiroir, derrière. « Fait » le confirme ; « Suivant »
reste toujours possible.

**Accès clavier complet.** Activé par défaut, il fait atteindre au Tab chaque
commande des Réglages, pas seulement les champs de saisie. `CTRL + F1` le
bascule partout (`hyprdesk keyboard-access`) et l'affichage à l'écran annonce
« Accès clavier complet : activé » ou « désactivé » ; coupé, Tab ne va plus
qu'aux champs. Dans le tiroir, Tab passe aussi par la navigation des pages et
leurs onglets, et le contenu défile jusqu'à la commande atteinte ; Ctrl + Tab
saute de la navigation au contenu, et retour. Sur un curseur, les flèches
règlent la valeur au pas du réglage, Entrée ouvre sa saisie ; sur une liste
déroulante, elles passent à l'option voisine sans ouvrir la liste.
Le réglage est dans **Réglages → Clavier et souris → Clavier**
(`keyboard_access`), le raccourci dans **Réglages → Raccourcis**
(`keys.keyboard_access`).

**Notifications au clavier.** Dans le centre de notifications, Tab et
Maj + Tab passent d'une carte à l'autre sans sortir du centre : Entrée ouvre
ce que la carte annonce (ou son menu court quand elle ne mène nulle part), et
l'anneau atteint aussi « Fermer », les actions et les liens du pied. Des
bulles à l'écran, `CTRL + F8` leur donne d'abord le clavier : Tab parcourt
leurs commandes, Entrée active, Échap rend le clavier aux fenêtres ; pressé
encore, il le rend et ouvre le centre. Le temps du parcours, les bulles
n'expirent pas ; une action choisie ou le départ de la dernière bulle rend
aussi le clavier.

**Navigation au clavier dans la barre.** Flèches, Tab et Maj + Tab passent d'un
module activable au suivant : ceux qu'ouvre un clic gauche (menus, volume,
horloge…). Entrée ou Espace ouvrent le module choisi ; son menu prend le
clavier, la barre le retrouve à sa fermeture ; Échap le rend aux fenêtres.

**Forcer une application à quitter.** `ALT + SUPER + Escape` ouvre la boîte
« Forcer à quitter » : une ligne par application — son icône, son nom, le
nombre de ses fenêtres —, l'application active choisie d'abord (`hyprdesk
force-quit` en ligne de commande). Flèches haut et bas changent de ligne ;
Entrée ou le bouton demandent la confirmation — « Forcer « foot » à quitter
(3 fenêtres) ? » — et un second Entrée tue ses fenêtres ; Échap ou
« Annuler » recule d'abord sur la confirmation, puis referme la boîte. Sous
Hyprland, une classe d'application rassemble souvent plusieurs processus :
ils sont tous tués, d'où le nombre. Le raccourci se règle dans
**Réglages → Raccourcis** (`keys.force_quit`), dans tous les modes du bureau.

**Ouvrir les fichiers.** `SUPER + E` ouvre KFiles (`kinesis-scout`), dans
tous les modes du bureau (`hyprdesk files` en ligne de commande). Sans
KFiles, c'est le gestionnaire choisi dans **Réglages → Applications** qui
s'ouvre, et `hyprdesk doctor` le dit. Le raccourci se règle dans
**Réglages → Raccourcis** (`keys.files`, `none` le coupe). Si `hyprland.lua`
ou un fichier qu'il charge (`binds.lua`) lie déjà `SUPER + E`, `hyprdesk
hyprland-check` le signale comme doublon, et `hyprdesk hyprland-fix
binds.lua:<ligne>` met la ligne en commentaire.

**Ouvrir un terminal.** `SUPER + Return` ouvre le terminal choisi dans
**Réglages → Applications** (`hyprdesk term` en ligne de commande) : KTerm,
le terminal de hyprdesk, y figure dès qu'il est installé, à côté de kitty ou
foot. Le raccourci se règle dans **Réglages → Raccourcis** (`keys.terminal`,
`none` le coupe) ; une ligne de `hyprland.lua` déjà sur `SUPER + Return` est
signalée par `hyprdesk hyprland-check` comme pour `SUPER + E`. **Réglages →
Terminal** réunit l'essentiel de KTerm, ses profils et ses plugins ; ses
Préférences (`Ctrl + ,`) ont le reste.

**Moniteur système.** `SUPER + ALT + Suppr` ouvre KPerf (`hyprdesk
perfmon`, ou `hyprperf`) : performances, processus, groupes de ressources.
Le raccourci se règle dans **Réglages → Raccourcis** (`keys.perfmon`, `none`
le coupe). Le rouvrir lève la fenêtre déjà ouverte.

Chaque application lancée par hyprdesk (Lanceur, Dock, bureau, Panorama)
tourne dans son propre groupe (cgroup), que KPerf plafonne, gèle ou arrête
d'un bloc. L'onglet **Règles** de KPerf envoie un programme dans un
groupe (`firefox → navigateurs.slice`) et dit ce que le démon fait seul :
plus de processeur pour la fenêtre active, une alerte quand une application
d'arrière-plan tient plusieurs cœurs pendant des minutes, une garde mémoire
pour le bureau, les groupes Arrière-plan freinés en économie d'énergie, et
24 h d'historique montrées dans Performances. Depuis un terminal :
`hyprperf run <groupe> -- <commande>`. Groupes et règles marchent avec ou
sans systemd, et sans droits d'administration. Sous OpenRC, hyprdesk les
active à l'ouverture de la session ; s'ils sont inactifs, l'onglet
**Groupes** dit pourquoi et propose **Activer les groupes**.

**Ajouter ses propres raccourcis.** En tête de **Réglages → Raccourcis**, le
bouton **Ajouter un raccourci** (la recherche des Réglages le trouve aussi)
capture d'abord la combinaison, puis demande ce qu'elle fait : ouvrir une
application (cherchée par son nom, un mot-clé ou sa commande), lancer une
commande, ouvrir un fichier, un dossier ou une adresse, ou une action de
hyprdesk (Exposé, capture d'une zone, mode du bureau, presse-papiers…). Une
combinaison déjà prise (raccourci de hyprdesk, essentiel, ligne de
`hyprland.lua` ou de `binds.lua`) est signalée avant l'enregistrement :
**Remplacer** désactive l'autre raccourci (une ligne de `hyprland.lua` est
prise par hyprdesk, `keys.take`), **Annuler** garde tout tel quel. Ces
raccourcis sont tenus dans la configuration de hyprdesk (`keys.custom` de
`settings.lua`) et posés par hyprdesk, partout ; `hyprland.lua` n'est jamais
écrit. Ils apparaissent en tête de la liste avec l'origine « personnel », et
se modifient, se désactivent ou se suppriment de là. En ligne de commande :
`hyprdesk config get keys.custom` les liste, `hyprdesk config set
keys.custom.SUPER+T app firefox` en ajoute un (`command <commande>`,
`open <chemin ou adresse>`, `hyprdesk <action>` ; `off` et `on` le coupent et
le rétablissent), `hyprdesk config unset keys.custom.SUPER+T` le retire.
`hyprdesk launch <application>` lance une application par l'identifiant de
son `.desktop`.

### Réglages d'accessibilité

Réglages → Accessibilité rassemble ce qui rend le bureau accessible, et le
porte aux applications par les clés que lisent les bureaux freedesktop
(GSettings, où le portail Settings de xdg-desktop-portal et les boîtes à
outils les trouvent) :

- **Lecteur d'écran (Orca)** (`screen_reader`) : hyprdesk lance Orca, le tient
  en marche (relancé s'il s'arrête, `orca --replace`) et pose
  `screen-reader-enabled` et `toolkit-accessibility`, dont le lanceur du bus
  AT-SPI tire `org.a11y.Status` : les applications ouvrent leur arbre
  d'accessibilité. Sans Orca installé, la page dit quel paquet installer. En
  ligne de commande : `hyprdesk config set screen_reader on`.
- **Affichage** : contraste renforcé (`high-contrast`, que le portail Settings
  expose en `org.freedesktop.appearance contrast`), transparence réduite,
  mouvement réduit (`enable-animations` coupé) et taille du texte
  (`text-scaling-factor`, lu par GTK, Firefox et Chromium) — les réglages de
  Thème → Accessibilité.
- **Loupe** : le zoom de Hyprland autour du pointeur (`cursor:zoom_factor`).
- Taille du **pointeur** (`XCURSOR_SIZE`) et **accès clavier complet**.

hyprdesk n'écrit une clé que s'il a quelque chose à dire : au démarrage,
seules les valeurs qui diffèrent du défaut (une valeur réglée ailleurs, avec
gnome-tweaks par exemple, reste) ; ensuite, celles que vous changez.

### Lecteur d'écran (Orca)

hyprdesk décrit ses surfaces à un lecteur d'écran par le bus d'accessibilité
(AT-SPI), sans réglage : dès qu'Orca démarre — même après le bureau —, le
démon s'y annonce ; sans lecteur d'écran, rien n'est servi. Orca lit :

- la **barre des menus** : ses modules et leurs menus, l'entrée choisie au
  clavier, les sous-menus ; le **dock** (seul ou logé dans la barre) : ses
  applications et ses titres d'espace, la case choisie au clavier ;
- le **lanceur** (son champ et le résultat choisi) et le **commutateur de
  fenêtres** (la fenêtre choisie) ;
- les **Réglages** : le champ de recherche, les pages, le titre et les
  onglets de la page, puis son contenu — libellés des rangées, curseurs
  (nommés par leur libellé, leur valeur en description), interrupteurs
  (cochés ou non, grisés quand ils ne s'actionnent pas), sections avancées
  (dépliées ou repliées) ;
- l'**écran de verrouillage** : le champ du mot de passe au focus, son état
  et les indicateurs affichés dessous.

Les boutons, entrées de menu, pages et onglets des Réglages s'activent aussi
par l'action du lecteur d'écran, comme d'un clic. `hyprdesk a11y dump` imprime
l'arbre tel qu'Orca le reçoit.

Ce qu'Orca ne lit pas encore : la frappe dans un champ (le texte saisi, le
mot de passe caractère par caractère : pas d'interface `Text`) ; la valeur
d'un curseur se lit en description, sans interface `Value` pour la régler
depuis le lecteur d'écran ; les commandes du contenu des Réglages (curseurs,
interrupteurs, triangles) ne s'actionnent pas par l'action du lecteur d'écran,
seulement au clavier ; les listes déroulantes, boutons et champs de ce contenu
ne sont lus que par le libellé de leur rangée, et les titres de section, les
boutons radio et l'interrupteur « Configuration avancée » ne sont pas lus ;
le contenu d'une page suit l'ordre où elle le construit, qui diffère parfois
de l'affichage (Plugins, Widgets) ; une commande sans libellé à elle (rangée
d'une animation personnalisée : interrupteur et curseur) n'est pas montrée ;
les fenêtres à part (greeter, myMFA) et les cartes du Panorama ne sont pas
décrites.

### Confidentialité et sécurité

Réglages → Confidentialité et sécurité dit ce que les applications peuvent
demander, ce que le bureau retient, et comment le poste est protégé :

- **En ce moment** : qui se sert de la caméra, du micro et de l'écran, relevé
  sur les appareils eux-mêmes toutes les 3 secondes, portail ou non — les
  flux de PipeWire (`pw-dump` : caméra, micro, partage d'écran par le
  portail) et les programmes qui ouvrent `/dev/video*` ou une capture ALSA
  directement, comme Brave et Chromium. Le module « Caméra et micro » de la
  barre montre le même témoin, « Partage d'écran » celui de l'écran.
- **Permissions des applications** : ce que les applications ont reçu par les
  portails (caméra, micro, localisation, capture d'écran, arrière-plan), lu
  dans le magasin des permissions (`org.freedesktop.impl.portal.PermissionStore`),
  par type ; « Retirer » en retire une, et l'application redemandera.
  Caméra, micro et localisation se coupent d'un coup (« Les applications
  peuvent le demander ») : le portail Lockdown lit `disable-camera`,
  `disable-microphone` et `org.gnome.system.location enabled`, et refuse sans
  demander. Tout cela ne vaut que pour les applications qui passent par le
  portail : une application isolée (Flatpak, Snap) y est obligée, une
  application installée par le système ouvre la caméra et le micro
  directement et ne demande que dans ses propres réglages.
- **Capture de l'écran** : « Les programmes demandent avant de capturer
  l'écran » allume le contrôle de Hyprland (`ecosystem:enforce_permissions`).
  Sans lui, tout programme de la session lit l'écran par les protocoles de
  capture de Hyprland (screencopy) sans rien demander ; avec lui, Hyprland
  demande pour chaque programme qui n'a pas de règle `permission`. L'allumer
  pose les règles des programmes du bureau (grim, le portail de Hyprland,
  hyprpicker, wf-recorder, hyprdesk là où il est installé) ; chaque règle se
  règle (autoriser, demander, refuser) ou se retire. Hyprland ne lit ce
  contrôle qu'à son démarrage : il vaut à la prochaine ouverture de session,
  et le volet le dit. Le partage d'écran des applications passe, lui, par le
  portail, et hyprdesk demande à chaque fois quoi montrer.
- **Historique** : la liste des fichiers récents partagée par les
  applications (`recently-used.xbel`, spec Desktop Bookmark) — la retenir ou
  non, combien de temps, l'effacer — et la corbeille (spec Trash) : vidée
  seule de ce qui y est depuis plus longtemps que la durée choisie
  (`remove-old-trash-files`, `old-files-age`), relevée par hyprdesk une fois
  par heure.
- **Sécurité** : le verrouillage de la session, qui répond à
  l'authentification d'administration (agent polkit) et aux mots de passe des
  applications (Secret Service), le chiffrement du disque système
  (dm-crypt), le pare-feu (firewalld, ufw, nftables ou iptables actif) et le
  démarrage sécurisé (Secure Boot) ; un poste administré
  (`/etc/hyprdesk/policy.toml`) est signalé.

### Utilisateurs et groupes

Réglages → Utilisateurs et groupes montre les comptes de la machine tels que
les lisent les écrans de connexion, l'écran de verrouillage et les
applications qui demandent votre nom (portail Account) : ceux
d'AccountsService (`org.freedesktop.Accounts`). « Ouvrir » sur un compte
change son nom complet, son avatar, son type (standard ou administrateur),
son mot de passe (haché sur place par libxcrypt, jamais envoyé en clair),
le verrouille ou le supprime, avec ou sans ses fichiers ; « Ajouter un
compte… » en crée un. Chaque geste passe par polkit, donc par la fenêtre
d'authentification de hyprdesk. Le dernier administrateur garde son droit,
et le compte de la session ne se supprime pas d'ici.

Les groupes sont ceux de `/etc/group` : les groupes de personnes, et ceux du
système qui ouvrent un droit au bureau (imprimantes, ports série, machines
virtuelles, Docker…), avec ce qu'ils ouvrent. Un interrupteur ajoute ou
retire le compte ouvert d'un groupe (`gpasswd` sous pkexec, effet à la
prochaine ouverture de session) ; un groupe de personnes se crée et se
supprime. Sans AccountsService (paquet `accountsservice`), la liste vient de
passwd et les comptes ne se changent pas d'ici ; `hyprdesk doctor` le dit.

### Comptes Internet

Réglages → Comptes Internet tient les comptes en ligne dont hyprdesk se
sert. Le premier est **Mindlog.ID**, l'identité de la plateforme mindlog
(idp.mindlog.today). « Se connecter avec Mindlog.ID… » ouvre la page de
consentement de l'IdP dans le navigateur : si une session mindlog y est
déjà ouverte, un clic sur « Autoriser » suffit, et rien ne se tape dans
hyprdesk. Le retour arrive sur la machine même (`127.0.0.1`, ports 47231 à
47240), le code est échangé avec PKCE, et l'identité (handle, email) vient
de l'IdP.

hyprdesk ne demande que le profil ; un module qui aura besoin de plus
(agenda, relations…) le demandera à son arrivée. Le jeton de
rafraîchissement est rangé dans le trousseau (Secret Service, `secret-tool`),
le jeton d'accès reste en mémoire. « Vérifier » relit l'identité, « Se
déconnecter » révoque le jeton chez l'IdP et l'efface du trousseau, « Gérer
le compte… » ouvre l'écran du compte (sessions, applications connectées).
Après 60 jours sans usage, le volet demande de se reconnecter.

### Imprimantes et scanners

Réglages → Imprimantes et scanners montre les imprimantes de CUPS, celles
que lisent la boîte d'impression de hyprdesk et les applications : leur
état en clair (prête, plus de papier, capot ouvert…), le niveau de leurs
cartouches quand l'imprimante le dit, et les travaux en attente, qu'on
annule un à un. « Par défaut » choisit votre imprimante par défaut
(`~/.cups/lpoptions`), « Page de test » envoie celle de CUPS.

CUPS sert sans installation les imprimantes IPP qu'il découvre sur le
réseau ; « Installer » les rend permanentes. « Chercher sur le réseau »
trouve les imprimantes IPP par DNS-SD (Avahi : si la découverte est coupée,
le volet propose de l'allumer), et « Ajouter » les installe sans pilote, en
IPP Everywhere, le standard des imprimantes AirPrint et Mopria. Une adresse
`ipp://` ou `ipps://` se saisit aussi à la main. Ajouter, retirer, suspendre
ou reprendre demande une autorisation d'administration. Une imprimante qui
ne parle pas IPP Everywhere demande son pilote et system-config-printer.

Les scanners sont ceux de SANE (paquet `sane` ; `sane-airscan` pour les
scanners réseau eSCL et WSD, soit la plupart des multifonctions récents).
« Numériser » enregistre une page en PNG dans Images/Numérisations, à la
résolution et en couleur ou niveaux de gris, au choix.

### Bureau à distance

Réglages → Bureau à distance laisse une autre machine du réseau local voir
l'écran et, si vous le permettez, taper et cliquer à votre place. Deux
serveurs, un seul à la fois :

- **wayvnc** (VNC, licence ISC, proposé d'abord) : un client VNC à jour
  (TigerVNC, Remmina) se connecte à l'adresse affichée, port 5900. Par
  défaut la connexion est chiffrée (TLS, certificat auto-signé dont le
  volet montre l'empreinte, ou RSA-AES). L'accord est le mot de passe :
  celui de votre session, ou un mot de passe VNC propre (gardé dans
  `~/.config/hyprdesk/wayvnc/config`, lisible par vous seul). Les clients
  qui refusent ce chiffrement (VNC Viewer de RealVNC, VLC, beaucoup
  d'applications Android) demandent « Compatibilité avec tous les clients
  VNC » : mot de passe VNC classique (8 premiers caractères) et Apple DH ;
  le mot de passe reste protégé, l'image et les frappes passent en clair
  sur le réseau local.
  « Lecture seule » montre l'écran sans clavier ni souris ; « Écran
  partagé » choisit l'écran. Les machines connectées sont listées, avec
  « Déconnecter ». wayvnc tourne dans votre session
  (`hyprdesk-wayvnc.service`), sans droits d'administration.
- **RustDesk** (licence AGPL-3.0) : le client RustDesk de l'autre machine
  se connecte par l'adresse IP affichée. hyprdesk le limite au réseau local
  (aucun serveur d'ID ni de relais public) et règle l'accord : accepter
  chaque connexion à l'écran, mot de passe seul (accès sans surveillance),
  ou les deux. Chaque session passe aussi par la carte « Contrôle à
  distance » de hyprdesk et se voit dans la barre, avec Arrêter. RustDesk se
  règle en root : chaque changement demande le mot de passe d'un
  administrateur.

Un pare-feu actif (ufw, firewalld) est signalé : ouvrez le port au réseau
local. Les paquets `wayvnc` et `rustdesk` sont proposés à l'installation,
et `hyprdesk doctor` dit lequel est allumé.

## Raccourcis et binds.lua

Partout où hyprdesk écrit un raccourci, les modificateurs viennent dans cet
ordre : CTRL, ALT, SHIFT, SUPER. La configuration accepte une combinaison dans
n'importe quel ordre.

**Réglages → Raccourcis** et `hyprdesk keys` montrent toutes les liaisons
actives, hors plein bureau et bureau affiché, avec leur ligne d'origine dans
`hyprland.lua`. hyprdesk respecte les liaisons en place, sauf celles que vous
lui confiez et son `SUPER + R` par défaut, que l'on peut désactiver.

Là où `hyprland.lua` n'a pas un raccourci essentiel, hyprdesk le pose sur une
combinaison libre, sans modifier le fichier. Les essentiels couvrent
fenêtres, workspaces, écrans et captures : workspaces 1 à 10, workspace
précédent, maximiser, réduire (`SUPER + M`), épingler, échanger, onglets de
groupe, écran suivant, captures par `Impr`… Chacun se coupe dans **Réglages → Raccourcis → Fenêtres
et workspaces**. Pour changer un raccourci de hyprdesk ou un essentiel
réglable, cliquez sur **Capturer** puis appuyez sur la nouvelle
combinaison ; **Par défaut** rend sa valeur d'origine.

<a id="raccourcis-de-lécran"></a>Sur Kinesis, `SUPER` agit sur les fenêtres et
`SUPER + ALT` sur l'écran où vous êtes :

| Raccourci | Action |
|---|---|
| `ALT + 1` … `ALT + 0` | Workspace 1 à 10 de cet écran |
| `SUPER + ALT + flèche` | Workspace voisin dans cette direction |
| `SUPER + ALT + MAJ + flèche` | Le même, en emportant la fenêtre |
| `SUPER + ALT + Espace` (avec `MAJ` : précédente) | Disposition suivante |
| `SUPER + ALT + U` (avec `MAJ` : précédent) | Univers suivant |
| `SUPER + ALT + A` | Voir tous les workspaces de l'écran |
| `SUPER` + molette | Approcher, reculer autour de la souris |
| `SUPER + ALT` + molette | Workspace suivant, précédent (si vos workspaces sont sur `SUPER`) |
| `SUPER + I` | Nommer et colorer un groupe de fenêtres |

Au démarrage, hyprdesk range les lignes `hl.bind` de `hyprland.lua` dans
`binds.lua`, à côté, que `hyprland.lua` charge par `require("binds")`. Les
commentaires qui les annoncent et les locales dont elles se servent, comme
`mainMod`, suivent. Une copie est gardée
(`hyprland.lua.avant-hyprdesk-binds.bak`), et tout est remis en place si
Hyprland signale une nouvelle erreur.

`binds.lua` est tenu par hyprdesk. Chaque changement fait dans Réglages →
Raccourcis le régénère d'après ce qu'il définit vraiment : variables
remplacées par leur valeur, boucles dépliées, un raccourci par ligne. Vos
commentaires de section et les raccourcis désactivés sont gardés. Un
fichier écrit à la main est d'abord copié
(`binds.lua.avant-hyprdesk-binds.bak`). Aperçu : `hyprdesk binds generate` ;
application : `hyprdesk binds generate --write`.

## Régler Hyprland depuis les Réglages

- **Savoir où l'on est.** Le titre du tiroir nomme le paquet affiché
  (« Barre », « Bureau »…) ; « Réglages » reste en surline.
- **Trouver un réglage.** Le champ de recherche de l'en-tête des Réglages
  filtre les réglages dès la frappe ; la colonne de navigation ne garde
  alors que les paquets qui ont une correspondance, avec leur nombre. Dès
  qu'il contient une requête, un bouton Clear à droite l'efface et rend la
  main au champ. Le lanceur les trouve aussi : `:r opacité` (ou `:reglages
  opacité`) liste les pages, onglets et libellés qui correspondent ; Entrée
  ou un clic referme le lanceur et ouvre le tiroir sur le paquet, les mots
  cherchés surlignés. La valeur d'un curseur se saisit aussi : un clic sur
  elle ouvre un champ ; Entrée la pose et l'enregistre, Échap le referme.
- **Faites le bureau vôtre.** Fonds d'écran et diaporamas par écran ou par
  workspace, raccourcis d'applications et de fichiers, thème tiré d'une
  image. Les modules de la barre se réorganisent au glisser, le dock
  regroupe les fenêtres par application. Les modules du thème portent le
  thème jusqu'à kitty et aux applications GTK, Qt et iced.
- **Choisir une couleur.** Partout où une couleur se règle (thème, barre,
  fond d'écran, options de Hyprland, Panorama), la pastille de la couleur
  en cours ouvre le sélecteur de couleur : elle se surligne dès le clic,
  « Appliquer » pose la couleur choisie et « Annuler » referme sans rien
  changer.
- **Écrans et saisie.** Disposez les écrans, réglez clavier et pavé
  tactile. Un changement de disposition des écrans revient seul au bout de
  12 secondes si vous ne le gardez pas.
- **Les écrans et leurs workspaces** (sur Kinesis). Chaque écran a une
  disposition, de 1 à 10 workspaces comptés à partir de 1, et un univers :
  **Aligné** (côte à côte), **Grille**, **Plan infini** (sans bords) ou **Globe**
  (on en fait le tour). Le plan infini n'a pas de workspaces : toutes les
  fenêtres flottent sur un seul plan, la vue s'y déplace comme une caméra, et
  les numéros sont des lieux où revenir. Au pavé tactile, trois doigts mènent la
  vue partout, et pincer à trois doigts (à deux hors d'une fenêtre) zoome le
  plan ; un geste des Réglages passe avant. À la souris, `SUPER` + molette zoome
  autour du pointeur et `SUPER` + glisser sur le vide déplace la vue. Tout se règle dans le menu **bureau**
  de la barre (l'univers d'abord, puis la disposition, sauf sur le plan infini
  qui n'en suit aucune), dans
  **Réglages → Layouts**, ou par `hyprdesk layout next`, `hyprdesk universe globe`
  et `hyprdesk workspaces 6`. Voir [les raccourcis](#raccourcis-de-lécran).
  Quand vous changez de workspace, leur carte paraît un instant au centre de
  l'écran : un cadre y va de celui que vous quittez à celui où vous arrivez.
- **Îlots de fenêtres** (sur Kinesis). Sur le plan infini, ou en disposition
  libre, des fenêtres qui vont ensemble forment un îlot, avec un nom et une
  couleur : son cadre et son nom se voient de près comme de loin. `SUPER + I`
  ouvre sa carte : elle réunit la fenêtre active et celles qui lui sont collées
  (ou toutes celles en vue), renomme, change la couleur, défait, et liste les
  îlots de l'écran pour y aller ou y entrer. À la souris, glisser le nom déplace
  tout l'îlot, un clic y mène, un clic droit ouvre la carte.
- **Layouts et zones.** Choisissez un layout par workspace, ou par écran sur
  Kinesis (Dwindle, Master, Scrolling ou Monocle). **Réglages → Écrans → Zones** découpe un écran en
  1×2, 1×3, 2×2 ou 3×3. Chaque fenêtre reste dans sa zone, et maximiser ne
  couvre que cette zone. `SUPER + CTRL + SHIFT + flèche` envoie une fenêtre
  dans la zone voisine.
- **Apparence et comportement.** Animations, bordures, marges, règles de
  fenêtres, groupes, curseur, gestes du pavé tactile (doigts et sens →
  workspace, déplacer, redimensionner, plein écran…, ou une surface de
  hyprdesk), environnement et
  délais de veille. hyprdesk les écrit dans des fichiers générés chargés
  par `hyprland.lua`. « Mouvement réduit » (Thème → Accessibilité) l'emporte sur les
  animations réglées : fenêtres et calques ne glissent ni ne grossissent
  plus, les workspaces changent en fondu, et le dock ne grossit plus au
  survol.
- **Gestes système.** Comme sur macOS, quatre gestes sont posés d'emblée
  dans **Réglages → Clavier et souris → Gestes** : trois doigts vers le haut
  ouvrent la vue d'ensemble, quatre doigts pincés les applications, écartés
  le bureau, quatre doigts vers la gauche le centre de notifications. Un
  geste déjà réglé sur les mêmes doigts et un sens qui le recouvre (vertical
  couvre le haut) garde sa place ; un geste supprimé n'est pas reposé, et
  « Par défaut… » les remet.
- **Disposition des Réglages** (liste déroulante de l'en-tête, à côté de la
  recherche ; `hyprdesk config set settings_layout <valeur>`) : six façons
  de ranger les cinquante volets, à choisir selon ses habitudes. Toutes
  sauf la première rangent les volets en neuf catégories (Réseau et
  partage, Écrans et apparence, Bureau et fenêtres, Son et notifications,
  Clavier et souris, Recherche et IA, Comptes et sécurité, Système,
  Avancé).
  - **Liste par groupes** (`liste`, par défaut) : la barre latérale
    d'origine.
  - **Accueil et catégories** (`accueil`, à la Windows 11) : une page
    d'accueil avec des tuiles d'état, les volets récents et les catégories.
  - **Catégories repliables** (`replis`, à la macOS et One UI) : une
    catégorie ouverte à la fois, avec les onglets du volet ouvert.
  - **Trois niveaux** (`niveaux`, à l'iPhone et Android) : accueil, puis
    catégorie, puis volet, un écran à la fois avec « ‹ » pour revenir.
  - **Grille d'icônes** (`grille`, à l'ancienne Préférences Système) : tous
    les volets en icônes ; la recherche allume ceux qui correspondent.
  - **Recherche d'abord** (`recherche`, à la GNOME et KDE) : un rail
    d'icônes, la recherche en tête, les volets récents.
- **Configuration avancée** (interrupteur au pied de la navigation des Réglages, une fois pour toutes les pages) : ce qui ne
  sert qu'à l'expert, marqué en cyan — une fiole à côté de l'onglet et, avec
  le nombre de réglages avancés, à côté de chaque paquet qui en contient,
  une pastille « Avancé » en tête de page. Les sections avancées d'une page
  sont repliées derrière un triangle de divulgation intitulé (« ▸ ») : un
  clic déploie la section dans la page, sans cadre ; une recherche les
  déploie toutes, pour montrer ses correspondances. On y trouve les courbes
  d'animation, les
  transitions du bureau, le comportement et les groupes de fenêtres, les
  règles de couches et de workspaces, les réglages par périphérique
  (vitesse, accélération, défilement, disposition d'un seul clavier ou
  d'une seule souris), les variables d'environnement, les **plugins
  Hyprland** (hyprpm : activer ou couper chaque plugin, mettre à jour,
  ajouter un dépôt, recharger au démarrage) et les **permissions**
  (autoriser, refuser ou demander pour la capture d'écran, le chargement de
  plugins et les claviers, les conseillées en un clic). Dans les listes de
  règles, un champ numérique refuse tout autre texte : la saisie reste au
  champ et l'erreur s'affiche dessous.
- **Performance.** Un profil de rendu (Performance, Équilibré ou Rendu
  graphique) échange les effets contre la charge du processeur et de la
  carte graphique. **Réglages → Performance → Carte graphique** montre la
  carte sur laquelle Hyprland dessine et prévient quand vos écrans sont
  branchés sur une autre. Il peut fixer Hyprland sur une carte
  (`hyprland_gpu`). hyprdesk dessine sur la même carte par défaut ; son
  moteur de rendu et ses fils d'exécution se règlent au même endroit.

### Menus de la barre

La barre commence par ses menus, dans tous ses styles : **hyprdesk**, le
menu de l'application active (à son nom), **Fenêtre**, **Espaces** et **Aide**. Ils font partie de la barre et non du catalogue
des modules : toujours en tête, jamais dans « Autres commandes », et la page
Réglages → Barre ne les déplace pas.

Un clic ouvre un menu ; tant qu'il est ouvert, passer la souris sur un autre
titre ouvre le sien, sans clic, comme sur macOS.

- **hyprdesk** rassemble les commandes du shell : À propos de hyprdesk,
  Réglages…, Verrouiller, Mettre à la corbeille, Espaces de travail, Organiser
  les fenêtres…, puis Mise en veille…, Redémarrer… et Éteindre… Redémarrer,
  éteindre et mettre à la corbeille demandent une confirmation. « Mettre à la
  corbeille » vise l'icône du bureau sélectionnée (clic ou flèches) quand
  c'est un fichier ou un dossier ; sans cela, elle reste affichée et inactive.
- Le **menu de l'application** porte le nom, en gras, de l'application de la
  fenêtre active, comme sur macOS ; sans fenêtre active, il se retire. Il vaut
  pour toutes les applications, GTK4/libadwaita et Electron compris : il ne
  demande rien à l'application, tout vient de son `.desktop`, de son paquet
  et du compositeur. « À propos de … » montre sa description, sa version et
  son paquet (lus par `pacman` ; sans lui, version inconnue, et
  `hyprdesk doctor` le signale). Suivent « Nouvelle fenêtre » et les autres
  actions du `.desktop`, « Masquer … » (ses fenêtres vont aux réduites),
  « Masquer les autres » (les fenêtres des autres applications sur les
  espaces affichés) et « Quitter … », qui ferme proprement toutes ses
  fenêtres, avec une confirmation quand il y en a plusieurs. Au clavier :
  `hyprdesk menu app`.
- **Fenêtre** est le menu de la fenêtre active, le même que celui de son
  titre dans la barre. Un clic droit sur une fenêtre de l'aperçu des espaces
  ouvre ce menu pour cette fenêtre. Sans fenêtre active, il reste affiché
  et inactif.
  « Fermer toutes les fenêtres » ferme celles de son application ; inactive
  quand elle n'en a qu'une.
- **Espaces** est la carte des espaces de travail de l'écran.
- **Aide** vient en dernier. Son champ de recherche, en tête, reçoit le
  clavier : la saisie validée (Entrée) ouvre la recherche des Réglages sur ces
  mots. Suivent « Visite guidée… » (la visite des Réglages), « Raccourcis
  clavier » (leur page des raccourcis) et « Documentation », qui ouvre le
  guide du shell quand le paquet l'a installé
  (`/usr/share/doc/hyprdesk/GUIDE.fr.md`) ; sinon elle reste affichée et
  inactive. Le menu se termine par « À propos de hyprdesk ».

Ces commandes restent aussi à leur emplacement d'origine : titre de la
fenêtre, centre de contrôle, carte des espaces.

Un clic droit ouvre aussi un menu court — deux commandes au plus, toutes
présentes ailleurs dans l'interface ; une commande qui ne s'applique pas se
retire. Sur le titre ou le fond d'une carte de l'aperçu des espaces :
« Afficher l'espace », « Renommer… ». Sur une carte de notification du centre :
« Ouvrir » (quand la carte mène quelque part) et « Fermer ». Sur un module de
la barre : « Couper le son » ou « Rétablir le son », puis « Réglages du son… »
(volume), « Réglages d'énergie… » (luminosité), « Réglages de date et
d'heure… » (horloge et calendrier), « Tout marquer comme lu » (sans non-lue,
l'entrée se retire) et « Ne pas déranger » (widget de notifications sans
fonction `menu`) ; sur le titre de la fenêtre active, le menu **Fenêtre**.

Une ligne suivie d'un chevron « › » ouvre un sous-menu, à un seul niveau. Il
s'ouvre au survol (au clic sur un écran tactile), dans une colonne à côté de
la liste, qui ne bouge pas ; près du bord droit de l'écran, la colonne passe
à gauche. « Déplacer vers l'espace », dans le menu **Fenêtre**, y liste tous
les autres espaces. Les menus de la zone de notification gardent en sous-menu
ceux du premier niveau de l'application ; les niveaux en dessous restent
aplatis en en-têtes (« Fichier › Récents »).

### Styles de barre

La barre propose deux styles. Continuité conserve sa barre Unix et son dock
flottant séparé. `style = "graphite"` intègre le lanceur dans une barre des
tâches rectangulaire en bas (48 pixels logiques, sans marge) : Démarrer,
Recherche, Vue des tâches et applications sont centrés sur l'écran ; les
widgets sont à droite par défaut, avec heure et date sur deux lignes. Les
modules peuvent être ajoutés ou glissés à gauche, au centre ou à droite, dans
la barre comme dans Réglages → Barre → Modules. Les épingles et actions du
lanceur sont partagées ; aucun second dock flottant n'est créé sur ces
écrans.

## Contrôles de session et récupération

- **Démarrage automatique** liste les programmes supervisés par hyprdesk, les
  entrées éligibles du bloc `hl.on("hyprland.start", …)` de `hyprland.lua`,
  et les entrées XDG. Les programmes de hyprdesk vont dans `autostart.lua`,
  chargé par `require("autostart")`. « Lancer » essaie une commande. Les
  entrées XDG sont lancées une fois par session par défaut ; celle que
  `hyprland.lua`, hyprdesk ou un service systemd de l'utilisateur lance déjà
  est dite « sautée », avec la raison (aussi dans `hyprdesk doctor`).
  `hyprdesk config set autostart off` le coupe pour de bon.
- **Couleurs des écrans** règle luminosité, contraste, gamma et chaque canal.
  Il accepte les courbes `.cal` (ArgyllCMS) et confie les profils `.icc` ou
  `.icm` à Hyprland via `monitors.lua`. `hyprdesk color-test` affiche la mire
  plein écran, `hyprdesk colors diag` diagnostique les conflits de tables
  gamma. La page peut arrêter un programme qui les tient, avec une option
  séparée pour désactiver aussi son service utilisateur ou son entrée de
  démarrage automatique.
- **Capot du portable** choisit ce qui se passe sur batterie, sur secteur, ou
  avec un écran externe branché : comme le système, mise en veille,
  hibernation, verrouillage, extinction de l'écran du portable, ou rien.
  hyprdesk verrouille avant de mettre en veille.
- **Verrouillage** règle l'écran de verrouillage, et enregistre ou supprime
  vos empreintes avec fprintd sans quitter hyprdesk. L'assombrissement du fond
  est un plancher : sur une image comme sur une couleur, le voile monte seul
  jusqu'à un contraste de 4,5:1 avec le texte, et se renforce après 20 s sans
  saisie, sans toucher au texte. À « Mouvement réduit » (Thème →
  Accessibilité), le contenu ne dérive plus, et la touche multimédia
  Lecture et pause agit comme le bouton du morceau en cours. Le texte suit
  la taille réglée (Thème → Accessibilité), à l'écran de verrouillage comme
  à l'écran de connexion une fois son profil réinstallé. À l'onglet
  **Veille**, les délais d'assombrissement, de verrouillage, d'extinction
  des écrans et de mise en veille sont écrits pour `hypridle` et supervisés ;
  une lecture vidéo (mpv, VLC, SMPlayer, un navigateur — repérée par MPRIS)
  retient chaque étape tant qu'elle dure, même si le lecteur ne se signale
  pas d'eux-mêmes : hypridle la redemande toutes les 5 s (`hyprdesk idle
  video-playing`) et la veille reprend à la fin de la lecture ou à la pause.
  Le réglage `idle_video` coupe la retenue ; le verrou n'attend pas une
  vidéo quand la politique du poste impose le verrouillage. Les lecteurs qui
  demandent eux-mêmes d'être tenus (écran de veille D-Bus, portail Inhibit,
  inhibition Wayland) étaient déjà écoutés.
- **Configuration de Hyprland** signale les erreurs, les liaisons ou démarrages
  en double, et les programmes qui font doublon avec les services intégrés.
  « Tout ranger » sauvegarde `hyprland.lua` et applique les corrections sûres.
  Son onglet **Historique** garde 30 jours d'instantanés de la configuration
  (un avant chaque modification, et après chaque modification à la main) et
  permet d'y revenir ; aussi `hyprdesk config history`, `diff <id>` et
  `rollback <id|date> --yes`.

### Configuration par défaut

Chaque page des Réglages qui garde quelque chose dans hyprdesk a son bouton
**Par défaut…** (en haut à droite). En ligne de commande,
`hyprdesk config reset <composant>` montre l'aperçu, puis `--yes`
applique. Un composant revient à sa configuration par défaut : ses réglages
sont rendus à ceux du bureau de départ, et les fichiers de Hyprland qu'il
tient sont réécrits :

- Raccourcis : `binds.lua` sans raccourci coupé ;
- Clavier et souris : `inputs.lua` aux valeurs de Hyprland, disposition du
  clavier gardée ;
- Écrans : `monitors.lua` en mode préféré ;
- Démarrage automatique : `autostart.lua` vide.

Son état mémorisé est oublié : positions des icônes, modes de bureau, places
des fenêtres, lancements. Les autres composants ne bougent pas.

**Réglages → À propos** ou `hyprdesk config reset all --yes` font tout à la
fois. Ils effacent en plus les notifications gardées et mettent de côté les
thèmes et les widgets perso.

`hyprdesk.lua` n'est jamais touché : une clé qu'il fixe garde sa valeur, et
la remise le signale. Les fichiers remplacés sont copiés sous
`~/.config/hypr/hyprdesk/sauvegardes/<date>/`, et l'historique permet d'y
revenir. Le son, le réseau, l'énergie et les autres réglages du système
n'ont pas de configuration par défaut propre : hyprdesk n'en garde rien.

### Exporter et importer

`hyprdesk export [fichier]` et **Réglages → Partage** emballent un setup
entier dans une archive. Elle contient les réglages, plugins, thèmes et
l'état de hyprdesk ; `hyprland.lua`, chaque fichier local qu'il `require`
et les scripts que ces fichiers appellent ; et chaque image que les réglages
désignent. `hyprdesk import <archive>` le restaure. Les fichiers de Hyprland
importés sont vérifiés par Hyprland et comptent comme du code à accepter.
`monitors.lua` ne s'applique qu'avec `--screens`, et les chemins du dossier
personnel sont réécrits pour la nouvelle machine. `--theme` n'exporte que le
thème : couleurs, police, thème d'icônes, modules du thème et image du
verrouillage.

## Recherche de fichiers

La loupe du dock (ou `:f` dans le lanceur, ou `hyprdesk find`) cherche dans
un index de tous vos fichiers, home et volumes montés (NTFS, FAT…) compris,
par nom, chemin ou catégorie : réponse en quelques millisecondes. Filtrez par
nature (fichiers, dossiers, liens) et par catégorie (documents, images,
vidéos, programmes…). Le résultat sélectionné porte un aperçu : la vignette
d'une image, les premières lignes d'un texte, et la date de modification. Si
aucune application n'ouvre le fichier, une notification en dit la cause.

Le champ de recherche du lanceur porte la loupe dans tous ses modes (`:f`,
`:clip`, `:2fa`, `:mdp`, `:r` compris) et, dès qu'il contient une requête, un bouton
Clear à droite : un clic efface la requête et rend la main au champ.

Au bas du lanceur, une astuce d'une phrase présente parfois l'un de ses
modes (`:f`, `:r`, `:clip`) : au plus une par jour, une seule fois chacune,
et plus jamais pour un mode que vous avez déjà tapé. L'écran des espaces fait
de même pour le glisser d'une fenêtre vers un autre espace, la bulle du
survol d'une icône du dock, pour son menu au clic droit, et la page Widgets
des Réglages, pour le glisser d'un widget sur le bureau.

Une fenêtre déposée sur un autre espace se ramène par « Annuler le
déplacement », dans la ligne qui prend alors la place de l'astuce ; Échap,
pendant le glisser, l'interrompt sans fermer l'écran des espaces.

L'index vit en arrière-plan, tenu à jour par inotify et un rescan
périodique. Il se règle dans **Réglages → Index de fichiers** : racines,
exclusions par nom ou par expression régulière, extensions et catégories à
ignorer, taille maximale par fichier. Au terminal :
`hyprdesk index query <mot>`, `index status` (JSON) et `index rebuild` ;
`--json` donne des résultats structurés.

Une ouverture impossible (aucune application pour ce type de fichier,
chemin injoignable…) est annoncée par une notification de Hyprland, avec
sa cause.

## Panorama

Un écran très allongé (2560×720, 1920×480, 1280×400…, à l'horizontale ou à
la verticale), tactile ou non, devient un plein écran à pages qu'on fait
glisser au doigt ou à la souris. hyprdesk le propose de lui-même au
branchement d'un tel écran, y rattache le tactile, en retire la barre et ne
prend jamais le clavier aux fenêtres. Escamotez-le pour rendre l'écran aux
fenêtres.

- **Pas d'écran bandeau ?** **Réglages → Écrans → un écran → Définir une
  zone Panorama** réserve une bande (en haut, en bas, à gauche ou à droite,
  de 10 à 50 % de l'écran) sur un écran ordinaire ; les fenêtres s'arrêtent
  avant. Ou essayez-le en fenêtre flottante avec `hyprdesk panorama preview`.
- **Compositions.** Les compositions forest, telemetry, studio, applications
  et cinématique placent librement horloges, lecteur, jauges, graphiques,
  calendrier et raccourcis tactiles. Après la vue principale, le carrousel
  porte d'autres pages, chacune avec sa composition. Glisser vers le haut
  ouvre le choix de disposition, vers le bas escamote le Panorama.
- **Zones.** Le Panorama se découpe jusqu'à neuf zones (de 1×2 à 3×3),
  chacune avec son widget. Chaque disposition garde ses propres réglages.
- **Vidéo et musique.** Le widget Vidéo lit Free TV, Netflix, Disney+, HBO
  Max… dans sa zone, dans une fenêtre d'application du navigateur posée là
  et cadrée pour ne montrer que la vidéo. Seules les plateformes utilisables
  sont listées (sans compte, ou connecté). Le profil Musique ajoute les
  services de streaming et les webradios (favorites et annuaire Radio
  Browser), lues sans fenêtre derrière une barre « flux vocal ».
- **Incrustation (PiP).** Quand Panorama est affiché, il accueille les
  fenêtres PiP et les vidéos mises en plein écran depuis les autres écrans,
  une à la fois. Retirer la vidéo, ou quitter le plein écran, rend la
  fenêtre à son workspace avec sa place d'avant. Ce retour se coupe dans
  **Réglages → Panorama → Lecteur → Vidéo**.
  Une PiP se reconnaît à son titre (« Picture-in-Picture », « Incrustation
  vidéo »… dans le titre). Une page peut choisir le sien (CANAL+ : « Mode
  PIP (Picture-in-Picture) ») : si une fenêtre de navigateur ressemble à
  une PiP sans être reconnue, une carte propose de l'accueillir (son titre
  est retenu) ou d'ignorer ce titre. Les titres ajoutés et ignorés se
  suivent, s'ajoutent et se retirent dans la section **Incrustations (PiP)**
  du même onglet.
- **Voile vidéo.** Pendant la lecture, un voile sombre se pose autour de la
  vidéo pour la détacher et reposer les yeux ; il s'atténue quand la souris
  passe sur le Panorama. Intensité, portée, pause, durée du fondu et
  atténuation sous la souris se règlent dans **Réglages → Panorama →
  Lecteur → Vidéo**.
- **Système.** Les tuiles de mesure (processeur, mémoire, GPU et VRAM via
  `nvidia-smi`, disque, températures) tracent des courbes fluides en
  direct. Toucher l'une d'elles ouvre un gestionnaire de tâches trié selon
  cette mesure.
- **Commandes.** Le sélecteur de disposition et le bouton d'escamotage sont
  masqués par défaut ; cochez **Afficher les commandes du bandeau** pour les
  voir sur le Panorama.

| ![Composition Telemetry : horloge à volets, lecteur et jauges circulaires](../assets/screenshots/panorama-telemetry.png) | ![Voile sombre autour de la vidéo en lecture, sur les zones horloge et système](../assets/screenshots/panorama-video-veil.png) |
| --- | --- |
| ![Composition Studio : grande horloge et lecteur](../assets/screenshots/panorama-studio.png) | ![Panorama sur un bandeau 2560×720 en trois zones](../assets/screenshots/panorama-split.png) |

Tous les réglages sont dans **Réglages → Panorama**, `hyprdesk config set
panorama.*` et `hyprdesk panorama`. [Composer un bandeau Panorama](PANORAMA.md)
détaille modules, compositions et clés Lua.

## LYRA et SmartUI

Ouvrez LYRA depuis le dock, ou lancez `hyprdesk assistant`. L'assistante
explique un réglage ou aide à résoudre un problème avec le contexte de la
session : écrans, workspaces, raccourcis, applications. `hyprdesk context`
montre ce que hyprdesk lui fournit.

Quand LYRA propose une commande ou un changement, vous le relisez et
l'approuvez dans le tiroir. Certains changements viennent avec un aperçu en
direct, à accepter ou à rejeter. Des boutons « Demander à LYRA » ouvrent une
conversation déjà remplie des détails utiles ; les scripts font de même avec
`hyprdesk ask <titre> <texte>`.

Choisissez Claude Code, Codex ou Zcode dans **Réglages → IA → Assistant** :
LYRA passe par l'abonnement CLI que vous avez déjà. **Réglages → IA → Autres
services IA** choisit les fournisseurs des autres fonctions IA : Anthropic,
OpenAI, Z.ai, et tout endpoint compatible OpenAI comme Ollama. Les clés API
de ces fournisseurs restent dans le trousseau de la session.

**Voix.** Le bouton micro du Panorama active la voix de LYRA. hyprdesk
attend le mot « Lyra » (Vosk, hors ligne), transmet la demande, et lit la
réponse avec les voix locales de Piper, en français ou en anglais. Seules
les commandes à risque élevé sont confirmées à voix haute. Les modèles
s'installent au premier usage dans `~/.local/share/hyprdesk/voice`
(~350 Mo, sans root) ; voir `hyprdesk voice setup | say | status`.

Le **SmartUI design** redessine les icônes des applications dans un style
cohérent. Les icônes validées forment le thème `hyprdesk-smartui` sous
`~/.local/share/icons`, utilisé partout : bureau, dock, lanceur, barre et
notifications. La génération automatique est active par défaut quand LYRA est
installée. Le style par défaut demande un carré plein cadre, sans coins
arrondis, reflet ni ombre : hyprdesk y pose son masque unique, le même pour
toutes les icônes d'application.

L'**apparence des icônes** (Réglages → Thème → Couleurs, ou
`hyprdesk config set icons.appearance auto|default|dark|tinted`) les accorde
au thème : *Automatique* les assombrit avec un thème sombre, *Sombre*
toujours, *Teintée* les passe en niveaux de gris colorés de l'accent. Le
dessin de chaque icône reste le même. Un SVG que le masque ne sait pas
découper, ou compressé (`.svgz`), reste tel quel.

![Tiroir de LYRA : aperçu en direct et demande d'approbation d'une commande](../assets/screenshots/assistant-chat.png)

| Assistant | Autres services IA | SmartUI design |
| --- | --- | --- |
| ![Assistant et abonnement CLI](../assets/screenshots/assistant-settings.png) | ![Fournisseurs](../assets/screenshots/settings-ai-services.png) | ![Génération des icônes SmartUI](../assets/screenshots/settings-smartui.png) |

## Le trousseau myMFA

myMFA est un trousseau facultatif de mots de passe et de codes 2FA. Il est
installé avec hyprdesk depuis son
[dépôt public](https://github.com/lelabnet-creator/mindlog.mymfa.clients)
quand vous le demandez (`--mymfa`, ou coché dans l'assistant). Son démon
tient le Secret Service : les secrets que vos applications confient vont au
coffre myMFA, et le module `pam_mymfa` peut ouvrir ce coffre à la connexion.
hyprdesk en est l'interface :

- **La fenêtre myMFA** (`hyprdesk mymfa window`) montre les codes 2FA, les
  mots de passe, le tableau de bord et l'activité du coffre, cet appareil,
  ses réglages, et un scanner qui ajoute un compte depuis un QR (image ou
  capture d'écran). Le module `mymfa` de la barre montre l'état du coffre,
  et une carte de déverrouillage au style de hyprdesk répond aux
  applications qui le réclament.
- **Le lanceur** trouve codes et mots de passe avec `:2fa` et `:mdp`. La
  copie est faite par le démon lui-même, et un mot de passe copié s'efface
  du presse-papiers au bout de 30 secondes. Une copie refusée est annoncée
  par une notification de Hyprland, avec sa cause.

L'historique se lit dans la carte Notifications de la barre (widget
`notifications`), la carte « Notifications » du centre de contrôle Continuité
et le volet droit de Panorama. Il est groupé par application : une boîte par
application, son nom en en-tête, les plus récentes en haut.
- **Réglages → Mots de passe** crée le coffre, ou installe la sauvegarde de
  [l'application web myMFA](https://app.mymfa.mindlog.today). Il peut aussi
  reprendre le Secret Service de gnome-keyring (import de ses secrets, puis
  arrêt), avec un bouton pour revenir en arrière.
- L'onglet **Appareil** lie le coffre de cette machine à celui du web,
  fusionne les deux, et montre le journal de synchronisation.

## Widgets et plugins

Activez les widgets dans **Réglages → Widgets** ou ajoutez-les à votre
configuration Lua. Chaque rangée de la galerie montre un aperçu du widget,
en données simulées (l'heure, la date, deux jauges, un morceau…) ; un widget
commande, Lua ou plugin, dont le rendu n'est connu qu'une fois lancé, y
montre une forme provisoire. Les widgets intégrés sont `clock`, `calendar`, `system`,
`media` (MPRIS), `command` (sortie périodique d'une commande), `lua` (sortie
d'une fonction en ligne) et `controls` (le centre de contrôle). Un widget du
bureau va sur l'écran principal par défaut ; on peut viser un écran précis,
ou tous, et choisir s'il déménage ou se masque quand l'écran est débranché.
Un clic sur le fond d'un widget ouvre son contenu : l'horloge et le
calendrier ouvrent la carte Calendrier de la barre, le widget système
Réglages → Performance, le widget média le lecteur en cours ; ses boutons
gardent leur action.

L'horloge, le calendrier, le système et le média ont quatre tailles
(**Taille du widget** dans le détail d'un widget, ou l'option `family` :
`small`, `medium`, `large`, `xlarge`). Chaque taille ajoute une information
sans grossir la précédente ; **Moyen**, par défaut, est l'affichage habituel.
La **Taille du texte** reste un réglage à part.

| Widget | Petit | Moyen | Grand | Très grand |
| --- | --- | --- | --- | --- |
| Horloge | l'heure | + la date | + le jour de l'année et la semaine | + la grille du mois |
| Calendrier | le jour et sa date | le mois | + le mois suivant | + les deux mois suivants |
| Système | la première jauge | les mesures choisies | + charge et durée d'allumage | + le disque racine |
| Média | la pochette et lecture/pause | + titre, artiste, commandes | + la progression | + l'album et le lecteur |

```lua
hd.widget("clock", { family = "large" })
hd.widget("clock", { screen = "DP-2", if_missing = "primary" })
hd.widget("calendar", { screen = "DP-2", if_missing = "hide" })
hd.widget("controls", {})
```

La barre propose `menus` (les menus hyprdesk, Fenêtres, Espaces et Aide),
`workspaces`, `window`, `volume`, `brightness`, `tray` et `desktop`. Ajoutez n'importe quel widget dans **Réglages → Barre →
Modules**, ou dans une zone de `hd.bar`. Les modules qui débordent restent
accessibles dans **Autres commandes**. Pour ajouter un widget ou un plugin
en Lua : [Écrire un plugin](WRITING_PLUGINS.md) (en anglais).

| Plugin livré | Rôle | S'appuie sur |
| --- | --- | --- |
| `network` | Réseaux filaire et Wi-Fi, VPN, WireGuard, mode avion | NetworkManager |
| `bluetooth` | Recherche, appariement et gestion des appareils | bluetoothctl |
| `battery` | État des batteries, alertes et profils d'énergie | sysfs, power-profiles-daemon |
| `capture` | Captures d'écran et enregistrement | hyprshot, wf-recorder |
| `keyboard` | Voir et changer de disposition clavier | Hyprland |
| `player` | Morceau en cours et commandes de lecture | MPRIS |
| `updates` | Mises à jour en attente, progression en direct, un seul mot de passe par mise à jour (règle polkit facultative) | pacman/AUR, apt, dnf, zypper, flatpak |
| `removable` | Ouvrir et éjecter les disques amovibles | udisks2 |
| `nightlight` | Éclairage nocturne, à la demande ou selon un horaire | hyprsunset |
| `vkbd` | Clavier virtuel | wvkbd |
| `notifications` | Dernières notifications (un clic sur l'une d'elles lance son action par défaut, ou ouvre son application) et Ne pas déranger | hyprdesk ou wayle |
| `session` | Verrouiller, mettre en veille, déconnecter, redémarrer, éteindre | systemd, verrouillage hyprdesk |
| `gpu` | Bascule à chaud une carte en passthrough entre VFIO et le pilote NVIDIA (masqué sans passthrough) | vfio-pci, nvidia |

L'installateur place deux exemples modifiables, `meteo` et `notes`, dans
`~/.config/hypr/hyprdesk/widgets/`.

## Dépannage

- **L'installation échoue.** Le journal `~/.local/state/hyprdesk/install-<date>.log`
  montre l'étape fautive et sa sortie complète ; corrigez, puis relancez.
- **hyprdesk ne démarre pas.** `hyprdesk logs -n 50`, puis
  `hyprdesk doctor`.
- **Une erreur de configuration.** hyprdesk signale le fichier et la ligne et
  garde la dernière configuration valide. `hyprdesk check [fichier]` vérifie
  un fichier sans toucher au démon.
- **myMFA est absent.** Vérifiez **Réglages → Mots de passe** et le journal
  d'installation. Si l'installateur n'atteint pas le dépôt myMFA, relancez-le
  avec `HYPRDESK_MYMFA_SRC` pointant vers une copie locale.
- **Hyprbars est absent.** Vérifiez que `git`, `make` et `g++` sont là :
  hyprdesk le compile seul et annonce un échec par une notification. Sinon,
  dans un terminal sous Hyprland : `hyprpm update`, puis
  `hyprpm add https://github.com/hyprwm/hyprland-plugins`.
- **Revenir à l'écran de connexion d'avant.** `sudo hyprdesk greeter setup restore`.
- **Tout défaire.** `./scripts/uninstall.sh --restore`.
