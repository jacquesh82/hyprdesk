# Composer un bandeau Panorama

Les réglages sont dans **Réglages → Panorama** :

- **Style** : quatre compositions de départ, image de fond, couleurs, police,
  opacité des cartes et contours, arrondis, espacement, marges et taille du texte.
- **Composition** : activer la composition libre, ajouter ou retirer des zones,
  choisir leur widget et régler position et dimensions en pourcentage.
- **Raccourcis** : grille tactile, nombre de colonnes, nom, icône et commande de
  chaque touche. Les commandes ne sont exécutées qu'au clic ou au toucher.
- **Pages** : pages classiques et dispositions partagées ; sources vidéo et veille.
- **Écrans** : attribution du rôle, tactile et fenêtre Panorama interactive.
- **Modules** : modules de la bande du profil Raccourcis, réglages de Météo,
  de Hue, de Notes et les touches du StreamDeck.

## Au doigt

Sur la bande, une commande fait **9 mm** (64 px sur une dalle de 7,1 px/mm),
moins si la zone est trop petite pour l'accueillir.

- **La progression se tire** : le lecteur saute à l'endroit où le doigt se lève.
- **Un curseur ne tourne pas la page** : le geste latéral commencé dessus le
  règle, et un appui prolongé n'ouvre pas les réglages du module.
- **La cloche du bord droit** ouvre les notifications, d'un appui ou en tirant.

Code : `src/ui/plugins/panorama/surface/touch.rs` (prise élargie, points de
page), `src/panorama/layout.rs` (`target`).

## Modules

Panorama est un plugin de hyprdesk ; ses **modules** sont ce que la bande du
profil Raccourcis montre côte à côte (elle défile de côté, la tuile « + »
ajoute ou retire un module) :

| Module | Widget | Rôle |
| --- | --- | --- |
| Notes | `notes` | Lance l'éditeur réglé sur le workspace actif de l'écran choisi |
| Terminal | `terminal` | Ouvre une fenêtre KTerm dans la zone d'accueil du côte à côte |
| Lumières | `hue` | Pont Philips Hue local : pièces, lampes, curseurs, « Tout éteindre » |
| LYRA vocale | `voice` | Micro de LYRA : ouvrir, couper, dernière phrase entendue |
| Météo | `meteo` | Le temps qu'il fait, les heures à venir et les jours suivants (wttr.in, Open-Meteo en secours) |
| Musique | `media` | Lecture en cours (MPRIS) |
| Plateformes vidéo | `playlist` | Services du lecteur |
| Horloge, Calendrier, Système | `clock`, `calendar`, `system` | Widgets du Panorama |
| Coup d'œil | `quicklook` | Aperçu des fichiers choisis dans KFiles ou sur le bureau |
| StreamDeck | `streamdeck` | Pavé de touches carrées : un appui lance la commande de la touche |

Les modules se partagent la largeur de la bande ; trop nombreux, elle défile.
Un média en cours se loge sous le sélecteur de profils, au-dessus des touches :
vidéo et radio en 16:9, musique d'un lecteur du bureau sur une ligne (sauf si le
module Musique est déjà dans la bande). Le pont Hue s'appaire dans Réglages →
Plugins → Modules (bouton du pont, puis « Appairer ») ; sa clé reste dans
`$XDG_STATE_HOME/hyprdesk/hue.json` (0600). Options des modules :
`plugin_options.panorama`, clés `hue.hidden` (pièces masquées),
`notes.command`, `notes.monitor`, `meteo.city`, `streamdeck.keys`.

Les points des pages du carrousel restent en bas au centre, sous la bande
des modules, dès qu'il y a au moins deux pages.

La tuile **Terminal** ouvre le côte à côte au besoin, puis place une nouvelle
fenêtre KTerm dans la zone d'accueil. **Rendre la fenêtre** la remet sur le
bureau avec la session en cours.

La tuile Météo montre le temps qu'il fait (glyphe du jour ou de la nuit,
température, lieu), la ligne ressentie · vent · humidité, puis les heures à
venir et les jours suivants — de ce qui tient : la rangée des heures cède
avant celle des jours. Le bulletin vient de [wttr.in](https://wttr.in)
(JSON, sans compte ni clé), pour la ville réglée sur le Panorama (appui long
sur la tuile) ou dans Réglages → Plugins → Modules — un nom (`Paris, France`),
un code postal, des coordonnées (`45.76,4.83`) ; vide : la position déduite de
l'adresse IP. Quand wttr.in ne répond pas (sa source tombe parfois : « HTTP
500 »), [Open-Meteo](https://open-meteo.com) prend le relais, lui aussi sans
compte ni clé — pour une ville réglée seulement : il ne déduit pas la position
de l'adresse IP. Le bulletin
se relit toutes les quinze minutes tant que la tuile est à l'écran, ou d'un
appui sur elle. Les relevés des heures se placent d'après l'heure de la
machine : celle du lieu par défaut ; pour un lieu lointain, la rangée part d'un
autre moment de sa journée (le jour et la nuit des glyphes, eux, suivent le
lieu).

### Régler un module sur le Panorama

Un **appui long sur la tuile d'un module** — zone d'une composition, carte de
la bande du profil Raccourcis, tuile du catalogue « + » — ouvre ses réglages
dans un panneau de la bande. Dans la zone d'accueil du côte à côte, qui a déjà
sa barre d'édition (appui long : déplacer, retirer), une touche « Configurer »
s'y ajoute. Même panneau pour tous les modules, un rang par réglage : la ville
de Météo, la commande et l'écran de Notes. Un module sans réglage le dit, et
« Réglages complets… » ouvre Réglages → Panorama → Modules sur l'écran
principal — où le pont Hue s'appaire.

C'est la seule fois où le Panorama prend le clavier : un réglage à saisir
emprunte le clavier de l'ordinateur le temps de la frappe. **Entrée enregistre
et le rend aussitôt** ; Échap referme le panneau ; toucher le champ le reprend.
Le module peut répondre à ce qui vient d'être enregistré — la météo dit le
lieu que le service a trouvé (« Rezé » pour « nantes ») : sa réponse lue, le
panneau se referme de lui-même. En erreur (ville inconnue), il reste, pour
corriger. Oublié, il se referme après trois minutes sans toucher.

Chaque module déclare ses réglages une fois, sans interface
(`src/panorama/modules/settings.rs`) ; leurs valeurs sont les options des
modules, ci-dessus.

Code : logique dans `src/panorama/modules/`, tuiles dans
`src/ui/plugins/panorama/surface/modules/`, réglages dans
`src/ui/plugins/panorama/modules.rs`.

### Coup d'œil

L'aperçu de tous les fichiers choisis dans KFiles ou sur le bureau, au
choix le plus récent des deux : un seul fichier est montré en grand, plusieurs
en mosaïque (60 vignettes au plus, le nombre total est dit). Une vignette
touchée passe en grand, « Mosaïque » y revient, « Coup d'œil » ouvre la
fenêtre d'aperçu, qui lit les sons et les vidéos. Les rendus sont ceux du Coup
d'œil (images, PDF, documents, textes, vidéos, sons, dossiers) ; ils ne sont
lus que si le module est à l'écran.

KFiles dit sa sélection au démon par la socket de commande :
`files-selection <total> <uri>…` (`hyprdesk_files::bridge`).

### StreamDeck

La version logicielle d'un bloc de touches à écran (Elgato Stream Deck) pour
l'écran tactile : un pavé de touches carrées sur un bloc noir, comme
l'appareil. Il se pose comme les autres modules — dans la **zone d'accueil du
côte à côte** (le « + » de la zone, puis StreamDeck, seul ou à côté d'autres
modules), dans la bande du profil Raccourcis, ou comme widget d'une zone
d'une composition.

- **Un appui** sur une touche lance sa commande, au relâcher : celle-ci part
  comme celle d'un raccourci du Panorama (`hyprdesk media play-pause`,
  `hyprdesk osd mic toggle`, `hyprdesk lock`, un script…). Éteindre et
  redémarrer s'arment d'un premier appui : un second, dans les quatre
  secondes, lance.
- **Un appui long** sur une touche ouvre son réglage dans un panneau de la
  bande : son nom, son icône (un nom du jeu de hyprdesk ou du thème d'icônes,
  un fichier), sa commande. Sur une **case libre**, l'appui long y pose une
  touche. Le pavé du panneau montre la page en cours : une case la choisit,
  celle réglée se marque et montre la touche telle qu'elle est en train d'être
  saisie. **Enregistrer** pose la touche et referme le panneau ; **Libérer la
  case** l'efface.
- **La bibliothèque** (« Ou une touche prête : ») remplit les trois champs
  d'un coup — lecture, piste suivante, volume, micro, verrouiller, capture
  d'écran, ne pas déranger, fenêtres, applications… — : tout se règle au
  doigt, sans clavier. Un nom et une icône sont facultatifs : une touche peut
  ne montrer que son icône.
- **Quinze touches par page**, 5 colonnes × 3 rangées (l'inverse sur une tuile
  haute), quatre pages au plus. Avec plusieurs pages, un **glisser** sur le
  pavé — ou ses points, sous la grille — change de page ; les gestes autour
  (pages du Panorama, préréglages de la zone) lui cèdent.

Sur le pavé vide, un avis dit par où commencer. Les touches se règlent aussi
au clavier dans Réglages → Panorama → Modules (la liste, un ajout en première
case libre, la bibliothèque). Elles sont retenues dans
`plugin_options.panorama`, clé `streamdeck.keys` : une ligne par case depuis
la première page, `nom|icône|commande`, `||` pour une case libre — une
commande peut contenir des `|`, tout ce qui suit le second est à elle :

```lua
hd.config({ plugin_options = { panorama = {
  ["streamdeck.keys"] = [[
Lecture|media-playback-start-symbolic|hyprdesk media play-pause
Muet|audio-volume-muted-symbolic|hyprdesk osd volume toggle
||
Verrouiller|system-lock-screen-symbolic|hyprdesk lock
]],
} } })
```

Code : `src/panorama/modules/streamdeck.rs` (touches, pages, bibliothèque),
tuile et panneau dans `src/ui/plugins/panorama/surface/modules/streamdeck.rs`.

## Compositions de départ

| Préréglage | Composition | Style |
| --- | --- | --- |
| `forest` | Raccourcis, courbes système, horloge à aiguilles | Vert sombre, accent menthe ; choisir votre photo dans Image de fond |
| `telemetry` | Horloge à volets, cadrans système, calendrier, lecteur compact | Fond lumineux bleu/violet, accent jaune |
| `studio` | Grande horloge, pochette et vinyle, grille de raccourcis | Bleu/violet, zones sans contour |
| `applications` | Source web/vidéo et lecteur compact | Surface sombre, zones larges |

Appliquer un préréglage remplace sa composition et ses réglages de style, en
conservant l'image choisie et les raccourcis personnels. Les douze raccourcis de
départ ouvrent les fonctions existantes de hyprdesk ; ils sont modifiables.

La zone Vidéo héberge une fenêtre Chromium, avec les services et le profil du
navigateur configurés dans Pages. Les applications natives comme OBS restent
des fenêtres gérées par Hyprland.

**Mode Cinéma** (profil Vidéo, colonne Plateformes, quand une fenêtre vidéo est
posée) : hyprdesk mesure le format de l'image affichée en écartant ses bandes
noires, puis donne au lecteur ce format sur toute la hauteur du bandeau. Un film
2,39:1 passe ainsi de 800×450 à 1076×450 sur un bandeau 1600×450. Le menu et la
colonne s'effacent : autour de la vidéo, le bandeau devient noir, avec seulement
une croix dans le coin. Rien n'est rogné, et la fenêtre ne déborde jamais sur
l'écran voisin. Un appui à côté de la vidéo, ou sur la croix, rend la
composition. Fermer la vidéo, ouvrir une autre source ou changer de profil la
rend aussi.

## Profil Vidéo

- **À gauche**, les commandes : reculer, lire, avancer ; le volume, sur une
  barre à tirer ; suivant et côte à côte ; l'interrupteur qui ramène ici les
  vidéos du navigateur en PiP ou en plein écran. Si la place manque, la grille
  des touches les remplace.
- **Au milieu**, tant que rien ne joue, les plateformes en grandes tuiles.
- **À droite**, l'envoi depuis le téléphone. Le code à scanner ne s'affiche
  qu'après un appui et s'efface au bout de trois minutes : qui le scanne pilote
  le lecteur. Pendant une lecture, la colonne montre ce qui joue, **Mode
  Cinéma**, **Fermer** et les autres plateformes.

## Profil Musique

- **À gauche**, précédent, lecture et suivant ; le volume, sur une barre à
  tirer ; micro et côte à côte.
- **Au milieu**, les services en grandes tuiles tant que rien ne joue. Un
  lecteur du bureau (MPRIS) y montre sa pochette, le titre et l'avancée, qui se
  tire au doigt ; une webradio, son niveau sonore.
- **À droite**, les webradios : genres, favoris, résultats. Pendant une lecture,
  deux onglets : les services (Playlist) et les webradios.

## Profil Système

- **À gauche**, verrouiller, éteindre les écrans, mettre en veille, mettre à
  jour, redémarrer, éteindre. Redémarrer et éteindre demandent un second appui.
- **Au milieu**, l'état des mises à jour, le nombre de paquets, l'avancée, et de
  quoi chercher ou lancer la mise à jour.
- **À droite**, les paquets en attente par source, celui qui s'installe en
  évidence. Quand le système est à jour, les derniers paquets mis à jour par
  pacman, par jour.

Code : `src/ui/plugins/panorama/surface/` (`music.rs`, `power.rs`,
`dashboard.rs` pour les touches), `src/updates.rs`.

## Styles des widgets

- Horloge : `digital`, `flip`, `analog`, avec secondes et date indépendantes.
- Système : `cards`, `gauges`, `graphs`. Mesures : `cpu`, `ram`, `disk`, `load`,
  `uptime`, `cpu_temp`, `gpu_temp`. Les températures viennent de hwmon ; un
  capteur absent affiche **—**. Aucun chiffre n'est inventé. Les courbes
  conservent 15 à 600 relevés d'une seconde lorsque Panorama est affiché.
- Page Système (`perf`) : un bloc par sujet — processeur, carte graphique,
  réseau, mémoire, stockage — et les blocs montrés se partagent tout l'écran.
  Le bouton aux curseurs ouvre le choix de ce qui s'affiche ; le même choix est
  dans Réglages → Panorama → Style. Un appui sur un bloc (sauf Réseau) ouvre
  le gestionnaire des tâches, trié sur cette mesure. La valeur d'une courbe se
  lit sous la souris. Les disques branchés s'affichent d'eux-mêmes ; `-disk:/dossier`
  en retire un. Une ancienne page Système non retouchée devient celle-ci.
- Média : `standard`, `vinyl`, `compact`. Le lecteur et la pochette viennent de
  MPRIS ; les boutons pilotent le lecteur en cours.
- Calendrier : mois courant, date du jour mise en évidence.
- Raccourcis : 2 à 8 colonnes, jusqu'à 64 touches.
- `widget:<identifiant>` : instance déjà configurée dans le catalogue de widgets,
  y compris un widget Lua personnel. Sa source et son intervalle restent ceux
  de cette instance ; Panorama partage ses données et ses actions.

## Configuration Lua

```lua
hd.config({ panorama = {
  screens = { "DP-3" },
  layout = "dashboard",
  design = {
    preset = "studio",
    wallpaper = "~/.wallpapers/bandeau.jpg",
    dimming = 0.35,
    background = "#111032",
    foreground = "#f1f5ff",
    accent = "#a4aeff",
    font_family = "DejaVu Sans",
    card_opacity = 0.05,
    border_opacity = 0,
    radius = 18,
    gap = 12,
    padding = 20,
    text_scale = 1,
    effects = false,
    controls = false,
    clock_style = "digital",
    seconds = true,
    date = true,
    system_style = "graphs",
    metrics = "cpu,ram,cpu_temp,gpu_temp",
    indicators = "cpu,cpu_hist,cpu_temp,gpu,gpu_hist,ram,top,uptime,kperf",
    history_seconds = 120,
    media_style = "vinyl",
    shortcut_columns = 4,
    tiles = {
      { widget = "clock", x = 0,    y = 0, w = 0.25, h = 1 },
      { widget = "media", x = 0.27, y = 0, w = 0.46, h = 1 },
      { widget = "shortcuts", x = 0.75, y = 0, w = 0.25, h = 1 },
    },
    shortcuts = {
      { name = "Fichiers", icon = "system-file-manager-symbolic", command = "hyprdesk files" },
      { name = "Lecture", icon = "media-playback-start-symbolic", command = "hyprdesk media play-pause" },
    },
  },
} })
```

Les coordonnées des zones vont de 0 à 1 et restent dans le bandeau. Une zone
mesure au moins 5 % sur chaque axe ; la composition contient 1 à 16 zones.
Le portrait inverse les axes de composition en gardant les widgets droits.
Les zones peuvent se superposer : la dernière apparaît au-dessus. Les marges
et espacements sont exprimés en pixels logiques. Une couleur ou police vide
hérite du thème. L'image est cadrée en conservant ses proportions.

### Voile autour de la vidéo

Quand une vidéo joue dans la zone Vidéo, un voile sombre couvre le reste de
la surface en fondu ; la fenêtre vidéo, sous son trou, n'est jamais voilée.
La souris sur le Panorama l'atténue, il revient quand elle part (la fenêtre
vidéo reçoit le pointeur : la survoler compte comme partir).

```lua
hd.config({ panorama = {
  video_dim = {
    on = true,          -- défaut
    level = 55,         -- intensité en % (10..90)
    scope = "all",      -- all : fond et zones | background : fond seul
    paused = false,     -- garder le voile en pause
    fade = 600,         -- durée du fondu, ms (0..3000)
    hover = 35,         -- % du voile gardé sous la souris (100 : inchangé)
  },
} })
```

Réglages → Panorama → Lecteur → Vidéo, ou `hyprdesk config set
panorama.video_dim.<champ>`. Peint par `fx::Stage` sur le complément des
trous vidéo (`ui/plugins/panorama/surface/fx.rs`).

`controls = false` masque les commandes superposées du bandeau ; les réglages
restent accessibles depuis le lanceur et `hyprdesk settings panorama`.
`effects = false` enlève le décor géométrique ; `transition = "none"` dans la
configuration générale désactive également les mouvements d'interaction.

## Ligne de commande

```sh
hyprdesk config set panorama.design.preset studio
hyprdesk config set panorama.design.clock_style analog
hyprdesk config set panorama.design.wallpaper ~/.wallpapers/foret.jpg
hyprdesk config set panorama.design.card_opacity 0.15
hyprdesk config set panorama.design.metrics cpu,ram,cpu_temp,gpu_temp
hyprdesk config set panorama.design.system_style graphs
hyprdesk config set panorama.design.tiles '[{"widget":"clock","x":0,"y":0,"w":0.4,"h":1},{"widget":"system","x":0.42,"y":0,"w":0.58,"h":1}]'
hyprdesk panorama preview 1920x540
```

Toutes les propriétés de `design` sont exposées par `hyprdesk config list
panorama`. Les tableaux `tiles` et `shortcuts` utilisent du JSON en CLI.
Une entrée incorrecte est refusée avant l'écriture de la configuration.

## Vérification visuelle isolée

Les scènes `panorama-forest`, `panorama-telemetry`, `panorama-studio`,
`panorama-applications`, `panorama-video-veil` (vidéo posée et voile),
`panorama-config-style`, `panorama-config-composition`,
`panorama-config-shortcuts` et `panorama-config-video` utilisent les vrais rendus avec des données de
démonstration, sans lancer les raccourcis ni les applications. Le StreamDeck
a `panorama-streamdeck` (deux pages dans la zone d'accueil),
`panorama-streamdeck-vide`, `panorama-streamdeck-bande` et
`panorama-streamdeck-reglages` (le panneau d'une touche) ; `panorama-config-modules`
montre Réglages → Panorama → Modules jusqu'aux touches du StreamDeck.

```sh
HYPRDESK_PREVIEW_SCENES=panorama-studio,panorama-telemetry \
HYPRDESK_PREVIEW_WIDTH=1920 HYPRDESK_PREVIEW_HEIGHT=540 \
hyprdesk preview /tmp/panorama-design
```
