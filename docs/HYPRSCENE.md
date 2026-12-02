# HyprScene Engine — prototype v0.1

HyprDream et HyprFlow sont des scènes procédurales dessinées avec le Canvas
d'Iced, affichées par le backend graphique existant (wgpu ou repli CPU).
Aucune vidéo, aucun téléchargement, aucun script de scène.

## Binaire autonome

`hyprdesk-screensaver` est sa propre crate, `crates/hyprdesk-screensaver`
(MLG-489), comme `hyprdesk-index` : ni hyprdesk, ni Lua, ni l'index. Elle
embarque ses scènes (`assets/`), sa bibliothèque (format `.hyprscene`,
dossier des scènes) et son binaire, qui demande la fonction `ui` (iced,
layer-shell, active par défaut). hyprdesk ne reprend que la bibliothèque,
sans `ui`, sous `crate::hyprscene`, pour le volet Réglages ; il lance le
binaire posé à côté de lui pour les aperçus. Le binaire tourne sans hyprdesk
installé.

## Essayer (session Hyprland, depuis la racine du dépôt)

```sh
cargo build --locked -p hyprdesk-screensaver
target/debug/hyprdesk-screensaver run hyprdream
target/debug/hyprdesk-screensaver run hyprflow
target/debug/hyprdesk-screensaver run hyprdream --reduced-motion
target/debug/hyprdesk-screensaver stop
```

Le volet Réglages → Économiseur d’écran propose aussi des aperçus, la scène
active et le délai si le binaire est installé à côté de hyprdesk.

Le prototype ouvre une surface overlay par sortie Wayland, avec le même
instant et la même scène recadrée sur chaque écran (mode indépendant).
Une frappe, un clic, un toucher, une molette ou un mouvement significatif de
souris ferme toutes les surfaces. Un socket local par affichage permet
également d'arrêter l'instance. Il ne s'agit **jamais** d'un verrouillage :
hyprdesk-lock et les règles de sécurité existantes ne sont pas modifiés.

## Packages .hyprscene

```sh
target/debug/hyprdesk-screensaver pack crates/hyprdesk-screensaver/assets/hyprdream.json /tmp/dream.hyprscene
target/debug/hyprdesk-screensaver validate /tmp/dream.hyprscene
target/debug/hyprdesk-screensaver run /tmp/dream.hyprscene
```

Le profil v1 est un ZIP canonique à un seul fichier manifest.json, méthode
STORE, produit par la commande pack. Le JSON est limité à 16 KiB, les champs
inconnus sont refusés, le CRC et toutes les métadonnées sont contrôlés par
reconstruction canonique ; aucune extraction sur disque. Un package externe
ne peut choisir que les moteurs intégrés dream et flow. Le manifeste définit
version (1), id, name, kind, accent RGB, rain et fps (1–60).
Les archives ZIP génériques, les textures et shaders embarqués sont
intentionnellement refusés dans cette première version.

## Scènes de l'utilisateur (MLG-489)

Les paquets installés vivent dans `$XDG_DATA_HOME/hyprdesk/scenes`
(`~/.local/share/hyprdesk/scenes`), un fichier `<id>.hyprscene` par scène.

```sh
target/debug/hyprdesk-screensaver install /tmp/dream.hyprscene   # validé, jamais écrasé
target/debug/hyprdesk-screensaver list                           # intégrées puis installées
target/debug/hyprdesk-screensaver run <id>                       # par identifiant
```

L'installation refuse un paquet invalide, un identifiant déjà installé et
ceux des scènes intégrées (`hyprdream`, `hyprflow`) : pour une variante,
changer `id` et `name` dans le manifeste avant `pack`. Réglages →
Économiseur d'écran liste les scènes installées (aperçu, retrait confirmé),
signale un paquet refusé avec sa raison, ajoute un paquet par le sélecteur
de fichiers du portail et ouvre le dossier. Le lecteur du format est dans
la bibliothèque de la crate (`crates/hyprdesk-screensaver/src/lib.rs`), partagé par le binaire et Réglages.

## Déclenchement (MLG-490)

Réglages → Économiseur d'écran → Déclenchement : la **scène active**
(intégrée ou installée) et le délai **Démarrer après** (0 : jamais). Ce sont
les réglages `idle_screensaver` (secondes) et `idle_screensaver_scene`
(identifiant), aussi en ligne de commande :

```sh
hyprdesk config set idle_screensaver 180
hyprdesk config set idle_screensaver_scene nuit-orange
```

Quand hyprdesk gère la veille (`idle_manage`), il les porte dans la
configuration de hypridle qu'il écrit : un déclencheur lance
`hyprdesk-screensaver run <scène>` au délai, `stop` à la reprise ; le
verrouillage (`lock_cmd`, donc aussi avant une mise en veille) et
l'extinction des écrans l'arrêtent d'abord. Il ne démarre pas quand tous
les écrans sont déjà éteints (Panorama → Veille des écrans,
`hyprdesk idle screens-on`). Les écrans éteints par hypridle se rallument
par une règle sœur qui ignore les inhibiteurs : Hyprland envoie une
« reprise » aux règles qui les respectent à chaque changement de focus
(l'économiseur qui rend la main en est un), pas à celle-là. Un délai égal
ou supérieur à celui du verrouillage ne produit rien (le volet le signale),
comme un binaire absent. Une vidéo qui joue retient l'économiseur comme les
autres étapes. Verrouillage → Veille rappelle le délai et la scène.

Avec un hypridle géré à la main (`idle_manage = off`), le même listener
s'écrit soi-même :

```ini
listener {
    timeout = 120
    on-timeout = hyprdesk-screensaver run hyprdream
    on-resume = hyprdesk-screensaver stop
}
```

## Vérification

```sh
cargo test --locked -p hyprdesk-screensaver
cargo clippy --locked -p hyprdesk-screensaver --all-targets -- -D warnings
```

Tests de round-trip, CRC, troncature, bornes, chemins injectés et schéma.
Essai graphique requis sous Hyprland : deux ou trois écrans, portrait,
bandeau, HiDPI, déconnexion/reconnexion, reprise souris/clavier/tactile,
verrouillage simultané, DPMS et charge GPU.

## Roadmap et limites de ce prototype

- Panorama véritable : coordonnées du bureau virtuel, caméra commune et
  raccords entre écrans.
- Art de référence de la mascotte, atlas de sprites, rig et plusieurs
  postures ; la version actuelle est une illustration vectorielle originale.
- Moteur de calques, KTX2/glTF, effets WGSL contrôlés, gestion des ressources,
  audio facultatif, profils GPU adaptatifs.
- Éditeur de scènes et catalogue communautaire, sans exécution de code tiers.
- Validation visuelle et mesure énergie/GPU sur du matériel réel avant
  publication.

Ce prototype ne se présente pas comme un mécanisme de sécurité.
