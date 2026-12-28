# Conception — paquets, widgets et lanceur
*[English version](PLUGINS.en.md)*

hyprdesk est découpé en **paquets** : chaque fonction réglable (bureau,
icônes, lanceur, fond d'écran, widgets, barre, écrans, workspaces, effets) est
un module autonome, livré avec le binaire avec le statut de *paquet intégré*
(`builtin: true`). Ce document décrit le contrat d'un paquet, celui d'un
widget, et la place du lanceur.

| Notion | Où | Ce que c'est |
|---|---|---|
| **Paquet de réglages** | `src/ui/plugins/<id>.rs` | une entrée de l'écran Réglages : manifeste, messages, état, vue, mise à jour, clés CLI |
| **Widget** | `src/widgets/`, `src/ui/widget_view.rs` | un élément posé sur le bureau ou dans la barre, alimenté par une source de données |
| **Plugin de widget** | `~/.config/hypr/hyprdesk/widgets/<nom>.lua` | un widget écrit en Lua, détecté sans recompiler |
| **Bureau** | `src/ui/desktop/` | le bureau de chaque écran (fond, icônes, widgets), du cœur |
| **Dock** | `src/ui/plugins/dock.rs`, `dock/` | le dock du bureau : widget autonome, seul contrôle du mode `launcher-only` |
| **Lanceur** | `src/ui/plugins/launcher.rs`, `launcher/` | le lanceur d'applications (grande feuille ou carte centrée), du cœur |

### Plugins à surface : Bureau, Barre, Dock, Lanceur, Panorama

Cinq paquets posent une surface à l'écran en plus de leur page de Réglages.
Chacun tient dans son dossier, rangé de la même façon — sauf la surface du
bureau, un composant du cœur dans `src/ui/desktop/` :

| Chemin | Rôle |
|---|---|
| `src/ui/plugins/<id>.rs` | racine : manifeste (`INFO`), messages, page de Réglages, déclaration des sous-modules |
| `src/ui/plugins/<id>/surface.rs` (ou `surface/`) | ce que le plugin pose à l'écran |
| `src/ui/plugins/<id>/…` | ses autres pièces : modules, styles, menus, mouvement |
| `src/<id>/` | logique sans interface servant aussi hors de l'UI (CLI, LYRA, verrou) — aujourd'hui `src/panorama/` |

- **Bureau** : sa surface est le composant `src/ui/desktop/`. Tout son état
  est dans `desktop::State` (`App::desk`), ses messages dans `DMsg`
  (`Msg::Desk`), traités par `App::desk_update`. Ses pièces : `surface.rs`
  (le bureau d'un écran : fond, voile du mode verre, icônes et widgets, à
  côté du tiroir des Réglages), `view.rs` (dessin des icônes), `grid.rs`
  (cases, clavier), `selection.rs` (sélection, lasso), `drop.rs` (dépôts),
  `bridge.rs` (glissés de et vers HyprFiles), `ghost.rs` (ce qu'on glisse,
  au-dessus des fenêtres), `layout.rs` (disposition des widgets sans
  chevauchement). Le plugin, lui, tient la page de Réglages,
  `snap_preview.rs` (la zone où se posera une fenêtre glissée) et
  `corners.rs` (coins actifs :
  un carré de 2 px au calque `Overlay` par coin réglé et par écran, aucun sur
  un écran en plein écran ni au coin touché par un écran voisin ; l'action
  part après `corners.delay`, le coin s'allume puis attend que le pointeur
  le quitte ; un coin peut demander une touche tenue enfoncée,
  `corners.<coin>_modifier`, lue au cœur par `src/modkeys.rs` sans aucun
  raccourci posé). Sa page : Affichage, Modes imposés, Coins actifs (schéma de
  l'écran, une action par coin : Exposé, plein bureau, Lanceur, centre de
  notifications, verrouillage, écrans éteints, Panorama, et sous elle la
  touche à tenir : ⌘ Super, ⌥ Alt, ⌃ Ctrl, ⇧ Maj), Session,
  Dépendances. Il fait partie du cœur (`CORE_PLUGINS`) :
  le shell n'existe pas sans lui. Les Réglages le rangent en tête du groupe
  « Plugins », avec les autres plugins du shell.
- **Barre** : `surface.rs` (zones, modules, actions), `layout.rs` (mesure,
  débordement), `motion.rs` (mouvement local), `style/` (Continuité,
  Graphite, Island, Convexe), `popover.rs` + `popover/` (menus déroulants),
  `window.rs` (menu de la fenêtre active, sur son titre).
  `src/bar_offer.rs` ajoute à la barre réglée les modules livrés après coup.
- **Dock** : `surface.rs` (le dock et la carte des fenêtres),
  `lifecycle.rs`, `keyboard.rs`, `motion.rs`, `contrast.rs`. Sa page :
  Contenu, Apparence (avec le style : options `dock.*` du registre
  `design_options`), Modules (applications épinglées et boutons ;
  « Ajouter au dock… » ne propose que ce qui n'y est pas). Le couper retire le dock de tous les écrans
  et de la barre ; un ancien `disabled_plugins = { "launcher" }` est lu comme
  `"dock"`.
- **Lanceur** : `grid.rs` (grande feuille et carte centrée, `hyprdesk apps`,
  bouton du dock, `keys.search`) ; le moteur de recherche (`ui/search.rs`)
  reste partagé. Sa page : Applications, Forme, Raccourci. Il fait partie du
  cœur (`CORE_PLUGINS`) : couper le dock ne le coupe pas.
  **Coup d'œil** (mode `:f`, loupe du dock comprise) : Espace sur un résultat
  choisi aux flèches, ou Maj+Espace à tout moment, ouvre l'aperçu du fichier
  (carte du cœur `src/ui/quicklook.rs`, composant iced autonome — état,
  messages, touches, vue, abonnements — que le démon monte par
  `src/ui/quicklook_demon.rs` en lui prêtant son apparence ; ses rendus, sans
  interface, dans la crate commune `crates/hyprdesk-preview`, partagée avec
  le portail et HyprFiles, MLG-462) ; ←/→
  passent au résultat voisin, Entrée ouvre, « Ouvrir avec… » liste les
  applications du type. Image, texte et code, PDF (`pdftoppm`), vidéo
  (`ffmpegthumbnailer` ou `ffmpeg`), son (`ffprobe`), dossier ; un outil absent
  ramène la fiche et le dit (carte et `hyprdesk doctor`). Aussi Espace sur une
  icône du bureau, et `hyprdesk quicklook <chemin>…`. Hors du lanceur, c'est
  une vraie fenêtre (MLG-435, classe `hyprdesk-dialog`) que Hyprland déplace
  (Alt + glisser) : centrée sur la fenêtre qui l'a demandée (dialogue de
  fichiers ; pour la commande, celle focalisée avant, comme un gestionnaire
  de fichiers), sinon sur l'écran actif, et gardée dans l'écran ; elle garde
  taille et place d'un fichier à l'autre (`portal_fenetre::placer`). Depuis
  le lanceur, elle reste une carte overlay : son voile plein écran couvre les
  fenêtres. Un rendu qui dure plus de 150 ms montre un indicateur animé, au
  thème, avec le nom du fichier et « Chargement… » ou « Conversion… » (PDF,
  document, vidéo) ; un autre fichier ou Échap l'abandonne, un résultat périmé est
  ignoré, un rendu de plus de 20 s (60 s pour un document) rend la fiche avec la raison
  (`quicklook::Rendus`). Une page HTML (MLG-436) est montrée rendue : Firefox
  sans interface en fait une capture de toute sa hauteur (`firefox --headless
  --screenshot`, 1024 px de large, bornée à 12 000 px), qui défile, avec son
  CSS et ses images relatifs ; un profil propre
  (`~/.cache/hyprdesk/quicklook-page-profile`, `quicklook::page_prefs`) coupe
  JavaScript et tout le réseau, boucle locale comprise ; la capture va dans le
  cache borné des vignettes. Le bouton « Source » montre le texte coloré,
  « Page » y revient. Sans Firefox, la source, et la carte comme `hyprdesk
  doctor` disent de l'installer. Chromium et Brave sans interface ne rendent
  pas sur un profil neuf ; une vue web (WebKitGTK) demanderait ses crates.
  Un PDF montre ses dix premières pages, l'une sous l'autre, qui défilent
  (`pdftoppm`, `quicklook::pages_command`, nombre de pages par `pdfinfo`).
  Un document de bureautique (MLG-416 : docx, doc, odt, rtf, xlsx, xls, ods,
  pptx, ppt, odp, odg…) est converti en PDF par LibreOffice sans interface
  (`soffice --headless --convert-to pdf`, `quicklook::office_command`), sur un
  profil à part (`-env:UserInstallation`, `~/.cache/hyprdesk/quicklook-office-profile`)
  qui ne joint ni ne gêne un LibreOffice ouvert, puis montré comme un PDF ;
  PDF et pages vont au cache borné, par chemin, taille et date. La conversion
  tourne hors du fil de l'interface, une à la fois, bornée à 45 s (rendu
  abandonné à 60 s), et LibreOffice est tué avec ses descendants quand
  l'aperçu passe à un autre fichier ou se ferme (`run_tool_tant_que`). Sans
  LibreOffice, la fiche, et la carte comme `hyprdesk doctor` disent de
  l'installer.
  Une vidéo ou un son se lit (MLG-437) : la vignette ou la pochette d'abord,
  puis le lecteur, un processus à part (`hyprdesk media-player`,
  `crates/hyprdesk-preview/src/media_player.rs` : libmpv chargée à l'exécution, rendu logiciel en
  mémoire, trames et état sur un tube), lancé à l'ouverture et tué à la
  fermeture comme au fichier suivant. L'image remplit la place de la fenêtre,
  à sa taille, suivie au redimensionnement. Lecture et pause au clic sur
  l'image, au bouton et par K (Espace ferme toujours) ; barre de position
  cliquable et glissable, temps écoulé et durée ; muet au bouton et par M,
  volume au curseur, gardés au fichier suivant. Un son montre sa pochette,
  sinon sa forme d'onde aux couleurs du thème (ffmpeg, en cache), avec titre
  et artiste. Tant qu'une vidéo joue, le lecteur retient la veille par
  `org.freedesktop.ScreenSaver.Inhibit` (tenu par hypridle, comme pour
  Firefox ou VLC) et la rend à la pause, à la fin et à la fermeture ; un son
  seul ne la retient pas ; même réglage que la veille pendant les vidéos
  (`idle_video`), et rien quand la politique du poste impose le verrouillage.
  Sans libmpv (paquet `mpv`), la vignette et « Lecture indisponible »,
  et `hyprdesk doctor` le dit.
  **Afficher dans le dossier** (MLG-369, service du cœur `src/filemanager.rs`) :
  Ctrl+Entrée sur un résultat de `:f` ou dans le Coup d'œil, son bouton, et le
  menu d'une icône du bureau ouvrent le dossier dans le gestionnaire choisi
  (rôle « Fichiers »), le fichier sélectionné ; `hyprdesk reveal <chemin>`.
  Le gestionnaire reçoit aussi « Coup d'œil » dans son menu contextuel (action
  Thunar, script Nautilus, menu de service Dolphin, action Nemo), état dans
  Réglages → Applications et `hyprdesk doctor`.
  **Occupation d'un dossier** (MLG-417, calcul dans la crate commune
  `crates/hyprdesk-preview/src/dirstats.rs`,
  vue partagée `src/ui/dirstats.rs`) : le Coup d'œil d'un dossier montre une
  barre empilée par catégorie (Images, Vidéos, Sons, Documents, Code,
  Archives, Autres ; couleurs tirées de l'accent, 3:1 sur le fond), sa
  légende (taille, fichiers, part : la couleur ne porte jamais seule le sens),
  les plus gros sous-dossiers en jauges, ce qui manque au compte (« au
  moins »), l'âge (« calculé il y a 3 h ») et « Rafraîchir ». Parcours hors du
  fil de l'interface, borné (10 millions d'entrées, 60 s, profondeur 64),
  sans suivre de lien ni changer de disque, liens durs comptés une fois ;
  cache daté commun dans `$XDG_CACHE_HOME/hyprdesk/dirstats/` (périmé à 24 h
  ou quand le dossier change : recalcul de lui-même, l'ancien chiffre montré
  en attendant), abandonné au fichier suivant ou à la fermeture. Le panneau
  du dialogue de fichiers en montre une vue compacte ; Thunar l'a par son
  action « Coup d'œil », qui vaut aussi pour un dossier ; HyprFiles la montre
  dans l'inspecteur et le Coup d'œil d'un dossier, par `hyprdesk dirstats
  <dossier> --json` (même cache ; sans hyprdesk, il le dit). L'équivalent
  texte est lu par le lecteur d'écran et imprimé par `hyprdesk dirstats
  <dossier> [--refresh] [--json]`.
- **Panorama** : `surface/` (pages, gestes, tuiles dans `surface/modules/`),
  `design.rs` et `modules.rs` (onglets de Réglages) ; logique dans
  `src/panorama/` (voir [PANORAMA.md](PANORAMA.md)).

Le code de ces plugins reste sous `src/ui/` : il étend `App`, dont les
champs sont privés au module `ui`.

**Menus.** Un seul composant, `src/ui/menu.rs` : lignes, séparateurs,
titres, icônes, état pressé, action destructive en rouge, parcours au
clavier. Les menus de la barre (`popover.rs`) et la carte du clic droit
(`src/ui/context.rs` : bureau, icônes, widgets, dock, grille du Lanceur,
partage d'un fichier) s'en servent ; un menu de plugin fait de même plutôt
que de redessiner ses lignes. Le menu d'édition des champs de saisie
(`src/ui/edit.rs`) enveloppe la vue de chaque surface : aucun champ n'a
rien à déclarer.

**Exposé** (cœur du shell, à côté de l'écran « Espaces de travail » et du
sélecteur ; pas un plugin) : `hyprdesk expose [all]`, `keys.expose`
(CTRL + Down), quatre doigts vers le haut, menu « hyprdesk » de la barre. Les
fenêtres de l'espace en vignettes sans recouvrement (`src/expose.rs`, logique ;
`src/ui/expose.rs`, carte overlay), capturées par `grim -T` (icône si `grim`
manque, dit au pied et dans `hyprdesk doctor`) ; frappe qui filtre, flèches,
Entrée, glisser sur un espace de la rangée du haut pour y envoyer la fenêtre.

**Dialogue de fichiers hyprdesk** (cœur, implémentation FileChooser du
portail ; pas un plugin) : Réglages → Applications → Dialogue de fichiers,
`file_dialog = "hyprdesk"` (préférences du portail `hyprdesk;gtk`), le défaut
sans choix fait, à la première installation comme sur une installation
existante (MLG-418 ; posé une fois en entier, marque
`dialogue-de-fichiers.defaut`) ; `gtk`, `kde` ou `none` (chaque application
garde le sien) restent tels quels. Le socle
`hyprdesk-portal` sert l'interface sous le nom du backend et montre lui-même
la carte, sans le démon (MLG-462) : `src/filechooser/`, logique et service ;
`src/ui/filechooser.rs`, la carte en composant iced (`Dialogue` : demandes,
file, touches, vue ; l'hôte fait ce qu'elle lui rend, `Sortie`) ;
`src/portal_fichiers.rs`, son hôte dans le socle, un démon iced dans un fil
lancé à la première demande et arrêté au repos, qui monte aussi le Coup
d'œil, au thème du démon (`src/ui/portail_apparence.rs` : configuration,
thème actif du moteur, polices, icônes). Démon arrêté ou en redémarrage, le
dialogue reste celui de hyprdesk ; carte non ouverte : la demande part à
gtk. Le démon ne sert plus rien du dialogue : son ancien nom privé
`today.mindlog.hyprdesk.FileChooser` a disparu, et `hyprdesk doctor` signale
un démon d'avant qui le tiendrait encore.
Une carte à la fois : la demande d'une autre application passe à la suite,
celle de la même application remplace la sienne ; une demande abandonnée
(`Request.Close`, ou l'application qui quitte le bus) ferme sa carte
(MLG-424).
Espace montre la ligne choisie au Coup d'œil, champ focalisé ou non (après
un clic sur une ligne), sauf pendant une saisie (nom à enregistrer, nom tapé,
recherche) ; le Coup d'œil, fenêtre centrée sur le dialogue (MLG-435), se
referme au second Espace et rend le clavier au dialogue
(`space_shows_quicklook`, MLG-434) ; le dialogue repris en main, ses flèches
font suivre le Coup d'œil, son Espace le referme. Ctrl + F cherche dans l'index des fichiers.
Un panneau d'aperçu, à droite de la liste, montre la ligne choisie en vue
compacte du Coup d'œil (MLG-415) : image, première page d'un PDF ou d'un
document, vignette d'une vidéo (rien n'y joue), pochette ou forme d'onde d'un
son, début d'un texte, puis la fiche du fichier ; mêmes rendus et même cache
que le Coup d'œil, lus hors du fil de l'interface, avec son indicateur quand
ils durent. Le bouton « Aperçu » et Ctrl + Maj + P le replient ou le
déplient ; l'état est retenu (`$XDG_STATE_HOME/hyprdesk/file-dialog-preview`) ;
une fenêtre plus étroite que 1020 px le replie d'elle-même, sans changer ce
choix. Le
menu des types offre toujours « Tous les fichiers », Images, Documents,
Vidéos, Sons et Archives (extensions de l'index `:f`, types MIME), après les
filtres de l'application, dont celui qu'elle demande reste choisi ; la
réponse porte le filtre choisi (`current_filter`, MLG-414). Le
fichier système `hyprdesk.portal` qui la déclare vient avec le paquet ;
Réglages et `hyprdesk doctor` disent son état.

**Dialogues du portail** (cœur, `src/portal_fenetre.rs` ; pas un plugin,
MLG-434) : chaque dialogue que hyprdesk sert pour le portail (FileChooser,
Wallpaper, Background, Access, AppChooser et ceux à venir, tous dans le
socle `hyprdesk-portal` : depuis MLG-462, le dialogue de fichiers et son Coup
d'œil ne passent plus par le démon, voir `src/portal_fichiers.rs` ; le socle s'installe seul, `packaging/portal/`) est une vraie fenêtre `xdg_toplevel`, pas un calque : Hyprland
la déplace (Alt + glisser, `movewindow`), elle flotte, porte la bordure, les
coins et l'ombre de toute fenêtre. Classe unique `hyprdesk-dialog`, une seule
règle de fenêtre (`règle_lua` : flottante, centrée), posée par le processus
qui ouvre le dialogue. Rattachée à la fenêtre de l'application quand le
portail donne `parent_window = "wayland:<handle>"` (handle importé par
xdg-foreign v2, `zxdg_importer_v2`) et alors modale pour elle seule
(xdg-dialog v1, `xdg_wm_dialog_v1`) : les autres fenêtres restent
utilisables. Centrée sur l'application (par pid, sinon par `app_id`, sur
l'espace de travail du dialogue), puis focalisée (`hl.dsp.focus`) : Échap,
Entrée et la saisie lui reviennent. Fermée par Hyprland, elle répond
« annulé » ; `Request.Close` et le départ de l'application du bus la
ferment. Un dialogue à venir naît de la même façon, dans iced_layershell
(vendoré : `parent_handle`, `modal`) qui ouvre ses fenêtres xdg à côté de
ses calques :

```rust
let réglages = portal_fenetre::réglages(&titre, taille, &Parent::parse(&parent_window));
std::thread::spawn(move || {
    portal_fenetre::poser_règle();
    portal_fenetre::centrer(&titre, taille, &demandeur);
});
Task::done(Msg::NewBaseWindow { settings: réglages, id })
```

`hyprdesk doctor` (section « Dialogues du portail ») dit si le compositeur
annonce xdg-foreign v2 et xdg-dialog v1 ; sans eux le dialogue s'ouvre
quand même, sans parent ou sans modalité.

**Permissions et « Ouvrir avec »** (cœur, portails Access et AppChooser ;
pas un plugin, MLG-388) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.Access` (`portal_socle::Permissions`) et
`org.freedesktop.impl.portal.AppChooser` (`portal_socle::ChoixApplication`),
déclarés dans `hyprdesk.portal` et confiés à hyprdesk par les préférences du
portail (`hyprdesk;gtk`, ajoutées seulement si la ligne manque : une ligne
présente est un choix, gardé). Les deux cartes sont des dialogues du portail
(`src/portal_carte.rs`, fenêtres de `portal_fenetre`, voir plus haut).
La carte de permission (caméra, position, capture d'écran, fond d'écran,
arrière-plan…) montre l'icône et le nom de l'application, le titre, le
sous-titre, le corps et les choix de la demande (case à cocher ou liste),
« Refuser » et le bouton d'accord aux libellés de l'application ; Entrée
n'accorde pas, Échap et la fenêtre fermée refusent ; le frontend garde la
réponse dans son magasin de permissions, le socle n'y écrit pas (logique pure
`src/portal_access.rs`). La carte « Ouvrir avec » liste les applications
proposées dans l'ordre du Coup d'œil (`quicklook::apps_for` : la dernière
choisie, puis celle du type, puis par nom ; sans liste utilisable, celles du
type) ; flèches, Entrée, double clic ou « Ouvrir » ; `UpdateChoices` la met à
jour ouverte ; la case « Toujours ouvrir ce type avec cette application »
écrit `hyprdesk-mimeapps.list` (`apps::toujours_ouvrir_avec`), jamais le
`mimeapps.list` commun (logique pure `src/portal_appchooser.rs`).
Réglages → Applications → Permissions des applications dit qui répond aux
deux interfaces (`fdo_services::qui_répond`) et liste les permissions caméra,
micro et position accordées par application, chacune retirable (cœur
`src/permission_store.rs`, `org.freedesktop.impl.portal.PermissionStore`) ;
`hyprdesk doctor` (« Services freedesktop ») a une ligne par interface.

**Capture d'écran et pipette** (cœur, portail Screenshot ; pas un plugin,
MLG-427) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.Screenshot` en version 3 (`portal_socle::Capture`,
logique pure `src/portal_screenshot.rs`), déclaré dans `hyprdesk.portal` et
confié à hyprdesk avec hyprland en repli (`hyprdesk;hyprland` ; dans la copie
écrite par hyprdesk, l'ancienne ligne `hyprland` qu'il y avait mise passe à
`hyprdesk;hyprland`, toute autre valeur reste). L'accord d'une capture non
interactive est gardé par le frontend : il lit le magasin de permissions
(table `screenshot`), pose la question par la carte de permission (portail
Access) et passe `permission_store_checked` ; sans cet indice, le socle lit
lui-même le magasin (`permission_store::valeurs_sur`), sans jamais y écrire,
et pose la question si rien n'y est rangé. Une capture interactive ouvre la
carte « Capture d'écran » (même dialogue que la carte de permission) : une
zone, une fenêtre, tout l'écran ou la fenêtre active, « Annuler » ou
« Capturer ». La capture passe par les outils de `hyprdesk capture`
(hyprshot sur sa sortie, sans enregistrement, copie ni bulle ; grim pour
l'écran entier ; même verrou de sélection), rangée dans Images/Captures, et
son `uri` est rendue. `AvailableTargets` suit les outils présents. La pipette
(`PickColor`) est hyprpicker (`-f hex`) ; absent, une bulle le dit et
`hyprdesk doctor` le liste. Ligne « Capture d'écran et pipette » de
« Services freedesktop ».

**Partage d'écran** (cœur, portail ScreenCast ; pas un plugin, MLG-428) :
xdg-desktop-portal-hyprland garde l'interface ScreenCast et produit le flux
PipeWire (`ScreenCast=hyprdesk;hyprland` depuis MLG-429 : le socle relaie chaque appel à xdph, voir « Contrôle à distance ») ; hyprdesk en sert le dialogue, par le
sélecteur que xdph lance (`screencopy:custom_picker_binary` de
`~/.config/hypr/xdph.conf`), seule voie qui désigne une fenêtre exactement.
Au démarrage du démon, `portal_screencast::poser` écrit le lanceur
`~/.local/share/hyprdesk/hyprdesk-share-picker` (`hyprdesk-portal
--selecteur-partage`) puis ajoute un bloc `screencopy { … }` à `xdph.conf`
(fichier créé s'il manque ; un fichier déjà là est copié une fois en
`.avant-hyprdesk.bak` et ses réglages gardés ; un sélecteur choisi par
l'utilisateur n'est jamais remplacé) ; xdph est relancé pour le lire
seulement s'il n'a ni demande, ni session, ni flux dans PipeWire, attendu
10 min au plus, sinon au prochain démarrage. La carte « Partager l'écran »
(vraie fenêtre de dialogue, centrée sur l'application qui demande, retrouvée
dans l'arbre du frontend) a trois onglets : Écrans (vignettes `grim -o`),
Fenêtres (vignettes `grim -T`, comme l'Exposé) et Zone (tracée avec slurp ;
absent, la carte le dit) ; la case « Permettre à … de reprendre ce partage
sans redemander » donne le drapeau `r` de xdph : le choix est gardé par xdph
et le frontend, rien côté hyprdesk. Échap, « Annuler » ou la fenêtre fermée
refusent. Pendant un partage, le module « Partage d'écran » du plugin Barre
(`assets/widgets/integres/screencast.lua`, `hd.screencast()`, événements
`screencast>>` d'Hyprland, état de départ lu dans PipeWire) montre son icône
à l'accent et ce qui est partagé ; caché sinon. Il n'arrête pas le partage :
xdph ne prévient ni le portail ni l'application d'une fermeture venue de
dehors, l'arrêt reste à l'application. Ligne « Partage d'écran (choix de
l'écran ou de la fenêtre) » de « Services freedesktop ». Son voisin « Caméra
et micro » (`assets/widgets/integres/privacy.lua`, `hd.media_in_use()`,
MLG-485) montre la caméra, sinon le micro, tant qu'un programme s'en sert :
le relevé du cœur (`src/media_use.rs`) lit les flux de PipeWire (`pw-dump`)
et les programmes qui ouvrent `/dev/video*` ou une capture ALSA eux-mêmes,
portail ou non ; caché sinon, son menu nomme les programmes.

**Raccourcis globaux des applications** (cœur, portail GlobalShortcuts ; pas
un plugin, MLG-431) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.GlobalShortcuts` en version 2
(`portal_raccourcis_bus::Raccourcis`, logique pure `src/portal_raccourcis.rs`),
déclaré dans `hyprdesk.portal` et confié à hyprdesk avec hyprland en repli
(`hyprdesk;hyprland` ; dans la copie écrite par hyprdesk, l'ancienne ligne
`hyprland` qu'il y avait mise passe à `hyprdesk;hyprland`, toute autre valeur
reste). xdg-desktop-portal-hyprland n'en est plus que le repli : il ne lit
pas la touche que l'application préfère, ne pose aucune touche, ne rend
jamais un raccourci et confond deux applications hors bac à sable de même
identifiant. Une application est reconnue par son `app_id`, sinon par le
programme qui l'a ouverte (`programme:<nom>`). Ses raccourcis déjà choisis
lui sont rendus aussitôt avec leur touche (`~/.config/hypr/hyprdesk/global-shortcuts.json`,
fichier de hyprdesk) ; les nouveaux ouvrent le dialogue de liaison
(`src/portal_raccourcis_carte.rs`, vraie fenêtre de dialogue) : une ligne par
raccourci, la touche proposée (la préférence de l'application si elle est
libre, sinon une voisine libre), « Changer » (saisie d'une combinaison,
Hyprland passant le temps de la saisie dans la submap vide
`hyprdesk-capture`), « Sans touche », le conflit dit en clair (« déjà pris
par hyprdesk : … », « par Hyprland : … », « par <application> : … ») ;
« Lier » (seulement sans conflit), « Ne pas lier » (retenu, plus jamais
redemandé), « Annuler » (rien retenu). Le socle pose lui-même les liaisons
des sessions vivantes dans Hyprland (table Lua `__hyprdesk_gs`, à part de
`__hyprdesk_binds` ; deux liaisons par touche, à l'appui et au relâchement,
`hl.dsp.event("hyprdesk-gs:p|r:<app>:<id>")`, actives bureau affiché) et lit
ces événements sur la socket2 pour émettre `Activated` et `Deactivated` à la
seule session qui tient le raccourci ; une combinaison tenue par hyprdesk ou
par Hyprland n'est jamais posée ; elles sont retirées à la fermeture de la
session ou au départ de l'application. Réglages → Clavier et souris →
Clavier, section « Raccourcis des applications » : chaque application et ses
raccourcis, « Capturer », « Retirer la touche », « Oublier » ; un changement
annonce `ShortcutsChanged` aux seules sessions touchées, et
`ConfigureShortcuts` ouvre cette page. Ligne « Raccourcis globaux des
applications » de « Services freedesktop ».

**Impression des applications** (cœur, portail Print ; pas un plugin,
MLG-425) : le socle `hyprdesk-portal` sert `org.freedesktop.impl.portal.Print`
(`portal_impression_bus::Impression`, logique pure `src/portal_impression.rs`),
déclaré dans `hyprdesk.portal` et confié à hyprdesk avec gtk en repli
(`hyprdesk;gtk` ; une ligne déjà présente est un choix et reste). CUPS est lu
par un service du cœur partagé (`src/cups.rs` : `lpstat` en `LC_ALL=C`,
attributs IPP des files et des travaux par `ipptool`, que la page
« Imprimantes et scanners » lit aussi) ; la boîte d'impression n'écrit que
par `lp` : jamais `lpadmin` ni `lpoptions`, gestes réservés à la page
Imprimantes et scanners (`src/printers.rs`, MLG-488). `PreparePrint` ouvre la boîte d'impression
(`src/portal_impression_carte.rs`, vraie fenêtre de dialogue rattachée à
l'application) : imprimante et son état dit en clair, pages (toutes, page
actuelle, sélection, plage « 1-3, 5 »), copies et assemblage, recto verso et
couleur seulement si la file les sait, orientation, format (formats de la
file, nommés lisiblement), pages par feuille, la feuille dessinée à
l'échelle ; il rend les réglages au format de GtkPrintSettings et
GtkPageSetup avec un jeton (usage unique, une heure). `Print` copie d'abord
le fichier reçu (`$XDG_RUNTIME_DIR/hyprdesk/impression/`, 0600), l'envoie
sans boîte avec un jeton valide (l'application a déjà rendu les pages
choisies : ni `page-ranges` ni orientation repassés), avec la boîte sinon
(première page rendue par `pdftoppm`, plage bornée par `pdfinfo`,
`page-ranges` passé à CUPS), puis l'efface ; réponse 0 dès que CUPS a pris
le travail, suivi ensuite toutes les 2 s (10 min au plus) et dit par une
bulle : envoyé, imprimé, arrêté avec la raison de CUPS, interrompu. Sans
CUPS (absent, arrêté, sans imprimante), la boîte le dit et ne permet
qu'« Annuler ». Pas d'impression dans un fichier (`output-uri`). Ligne
« Impression des applications » de « Services freedesktop », avec l'état de
CUPS et ses files.

**Ajout de lanceurs d'applications** (cœur, portail DynamicLauncher ; pas
un plugin, MLG-430) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.DynamicLauncher` version 1
(`portal_lanceur_bus::Lanceurs`, logique pure `src/portal_lanceur.rs`),
déclaré dans `hyprdesk.portal` et confié à hyprdesk avec gtk en repli
(`hyprdesk;gtk` ; une ligne déjà présente est un choix et reste).
`PrepareInstall` ouvre la carte « Ajouter un lanceur »
(`src/portal_lanceur_carte.rs`, vraie fenêtre de dialogue rattachée à
l'application) : l'icône reçue (PNG, JPEG ou SVG), le nom proposé dans un
champ qui a le focus (sauf `editable_name` faux), l'adresse d'une application
web ; « Ajouter » (ou Entrée dans le champ) rend le nom choisi, nettoyé, et
l'icône telle que reçue, grisé tant que le nom est vide ; « Annuler » ou
Échap rendent 1. `SupportedLauncherTypes` vaut 3 (application et application
web). `RequestInstallToken` (installer sans carte) n'est accordé qu'aux
logithèques (`org.gnome.Software`, `org.kde.discover`) et à hyprdesk.
`Install` et `Uninstall` restent au frontend, comme le veut la spec : il
écrit le `.desktop` (`$XDG_DATA_HOME/xdg-desktop-portal/applications/`, lié
depuis `applications/`) et l'icône (`Icon=` en chemin absolu). Le démon
relit la liste des applications dès que ses dossiers changent
(`launch::apps_changes`, empreinte relevée toutes les 2 s hors du fil de
l'interface) : le lanceur paraît aussitôt dans le Lanceur et le dock, trouvé
par son nom, et par `GenericName`, `Keywords` et la commande de `Exec` que
l'application a écrits (MLG-443). Ligne « Ajout de lanceurs d'applications »
de « Services freedesktop ».

**Nom et avatar donnés aux applications** (cœur, portail Account ; pas un
plugin, MLG-426) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.Account` version 1
(`portal_compte_bus::Comptes`, logique pure `src/portal_compte.rs`),
déclaré dans `hyprdesk.portal` et confié à hyprdesk avec gtk en repli
(`hyprdesk;gtk` ; une ligne déjà présente est un choix et reste).
`GetUserInformation` ouvre la carte « Informations personnelles »
(`src/portal_compte_carte.rs`, vraie fenêtre de dialogue rattachée à
l'application) : qui demande, la raison donnée (`reason`, nettoyée, 400
caractères au plus, ou « L'application ne dit pas pourquoi »), l'avatar (un
disque à l'initiale sans avatar), le nom complet et l'identifiant ;
« Partager » rend `id`, `name` et `image` (adresse `file://` de l'avatar,
passée à une application isolée par le portail de documents du frontend) ;
« Refuser », Échap ou la fenêtre fermée rendent 1 ; Entrée ne partage pas.
Le compte est lu par le service du cœur `src/compte.rs`, que l'écran de
verrouillage reprend et que la page « Utilisateurs et groupes » reprend
(`src/users.rs`, MLG-486) : AccountsService (`RealName`, `IconFile`) seulement s'il tourne
déjà (jamais démarré pour lire un nom), sinon passwd (champ GECOS) ;
l'avatar d'AccountsService, sinon `/var/lib/AccountsService/icons/<id>`,
`~/.face`, `~/.face.icon`, s'il est une image montrable (PNG, JPEG, GIF,
WebP, BMP, ICO ; 10 Mio au plus). Le journal ne garde que la provenance du
nom et de l'avatar, jamais leur contenu. Ligne « Nom et avatar donnés aux
applications » de « Services freedesktop ».

**Accès des applications aux périphériques USB** (cœur, portail Usb ; pas
un plugin, MLG-433) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.Usb` version 1 (`portal_usb_bus::Usb`, logique
pure `src/portal_usb.rs`), déclaré dans `hyprdesk.portal` et confié à
hyprdesk (`hyprdesk;gtk` ; gtk ne sert pas Usb, une ligne déjà présente est
un choix et reste). Le frontend trie ce que l'application peut voir (règles
`enumerable-devices` de son bac à sable, refus de la table `usb` du
magasin), puis `AcquireDevices` ouvre la carte « Accès à un périphérique
USB » (`src/portal_usb_carte.rs`, vraie fenêtre de dialogue rattachée à
l'application) : l'application, chaque périphérique nommé d'après udev
(fabricant et produit de la base de données, sinon ce qu'il annonce ; à
défaut « Périphérique USB 1d6b:0002 »), ses identifiants, l'accès demandé
(lecture seule, lecture et écriture) et son nœud ; une case par périphérique
quand ils sont plusieurs ; « Se souvenir de ce choix pour … » ; « Refuser »
ou « Autoriser ». « Autoriser » rend dans `devices` (`a(sa{sv})`) le
sous-ensemble coché, avec `writable` ; le frontend ouvre lui-même les nœuds
(`O_RDONLY` ou `O_RDWR`) et remet les descripteurs par
`FinishAcquireDevices` : aucun ne passe par hyprdesk. « Refuser », Échap ou
la fenêtre fermée rendent 1 ; Entrée n'autorise pas. Un accord retenu est
rangé au magasin de permissions dans la table `hyprdesk-usb` (clé du
frontend `usb:<fabricant>/<produit>/<série>`, valeurs `yes`, `ro` ou `rw`,
le nom) : la même demande passe ensuite sans carte, une demande d'écriture
sur un accord en lecture repose la question. Ces accords sont listés et
retirables dans Réglages → Applications → Permissions des applications.
Ligne « Accès des applications aux périphériques USB » de « Services
freedesktop ».

**Contrôle à distance** (cœur, portail RemoteDesktop ; pas un plugin,
MLG-429) : le socle `hyprdesk-portal` sert
`org.freedesktop.impl.portal.RemoteDesktop` (`portal_bureau_distant_bus`,
logique pure `src/portal_bureau_distant.rs`), déclaré dans `hyprdesk.portal`
et confié à hyprdesk (`hyprdesk;gtk` ; une ligne déjà présente est un choix
et reste). xdph ne sert pas RemoteDesktop et Hyprland 0.57 ne prend aucun
évènement par EIS : les gestes accordés passent par le clavier virtuel
(`zwp_virtual_keyboard_v1`, keymap du siège telle quelle, keysyms retrouvés
par libxkbcommon chargée à l'exécution) et le pointeur virtuel
(`zwlr_virtual_pointer_v1`, un par écran partagé pour le mouvement absolu)
de Hyprland (`src/portal_injection.rs`). Le tactile n'est pas proposé
(`AvailableDeviceTypes` = clavier | pointeur : Hyprland n'a pas d'écran
tactile virtuel). Le socle est aussi serveur EIS (`ConnectToEIS`,
`src/portal_eis.rs`, libeis chargée à l'exécution) : version 2 avec
libeis, 1 sans ; un siège « hyprdesk » n'offre que les capacités accordées,
l'appareil absolu a une région par flux de l'écran. L'écran d'une session
passe par ScreenCast, que le socle sert **en relais** vers xdph
(`src/portal_screencast_bus.rs`, aux mêmes chemins : le frontend 1.22
envoie `ScreenCast.SelectSources` d'une session RemoteDesktop au backend
ScreenCast) ; xdph garde le flux PipeWire et lance toujours le sélecteur de
hyprdesk, et le partage d'écran de toutes les applications passe par ce
relais (`hyprdesk;hyprland` : xdph en repli). À `Start`, la carte
« Contrôle à distance » (`src/portal_bureau_distant_carte.rs`, vraie
fenêtre) nomme l'application, ce qu'elle pourra faire (cases Clavier,
Pointeur), l'écran choisi, avertit qu'elle pourra taper et cliquer à votre
place ; « Se souvenir » si l'application le demande (`restore_data` de
hyprdesk, qui imbrique celle de xdph) ; « Refuser » ou « Autoriser » ;
Entrée n'autorise pas. Pendant une session, le module « Contrôle à
distance » du plugin Barre (`assets/widgets/integres/remotedesktop.lua`,
proposé par `bar_offer::OFFERED`) montre une icône à l'accent,
l'application dans l'info-bulle et **Arrêter** dans son menu : le socle
ferme la session (signal `Closed`), sa session miroir chez xdph (le flux
s'arrête), son serveur EIS et ses périphériques virtuels. L'état est publié
par le socle sur son nom (`org.hyprdesk.BureauDistant`, propriété
`Sessions`, signal `Changed`), lu sans processus (`hd.remote_desktop()`) ;
démon absent, le service répond toujours selon la spécification. Lignes
« Contrôle à distance (clavier et pointeur) » et « Partage d'écran » de
« Services freedesktop ».

**Versions et relance du portail** (cœur, MLG-439 ; `src/portal_relance.rs`)
: chaque interface du socle publie `version`, sous le nom de la spec
(`#[zbus(property, name = "version")]` : zbus l'écrirait sinon `Version`,
que le frontend ne lit pas), à la version des fichiers d'interface de
xdg-desktop-portal 1.22 (`portal_socle::VERSIONS` : Screenshot 3,
GlobalShortcuts 2, les autres 1 — seuls Screenshot et GlobalShortcuts sont
lus par le frontend, qui fixe la sienne à son démarrage ; il ne publie
DynamicLauncher que s'il en a trouvé une implémentation à son démarrage). Au démarrage du démon, un socle dont le programme a été remplacé
est relancé d'abord, puis le frontend ; le frontend aussi quand ses
préférences ont changé ou que sa vue ne concorde pas avec le socle ; jamais
pendant une demande en cours (objet `request/…` au frontend ou au socle :
dialogue ouvert, inhibition tenue), une session de raccourcis globaux du
socle (l'application la garde le temps de sa vie et ne la rouvrirait pas),
une impression en cours d'envoi (copie du fichier reçu d'un socle vivant
dans le dossier d'envoi : avec un jeton, aucun objet `request/…` ne la dit),
ni quand xdph tient une demande ou une session. Section « Portail : versions du socle et
vue du frontend » de `hyprdesk doctor`.

**Menu global** (cœur, registrar `com.canonical.AppMenu.Registrar` ; pas
un plugin) : `hd.bar({ global_menu = "auto" | true | false })`, Réglages →
Barre → Général, `config set bar.global_menu auto|on|off` (une application
Qt qui voit le registrar cache sa propre barre de menus). Automatique par
défaut (MLG-418) : actif seulement quand le focus ne suit pas la souris
(`input:follow_mouse` différent de 1, relu à chaque relecture de Hyprland et
au choix de Réglages → Clavier et souris), sans quoi le menu changerait dès
que la souris quitte la fenêtre ; la page Barre et `hyprdesk doctor` disent
pourquoi. Le démon tient le nom tant que le menu est actif et le rend sinon
(`src/globalmenu.rs`, table des inscriptions, menu d'une fenêtre par le
processus de l'application) ; la barre montre, après le menu de
l'application active, les titres du premier niveau de son menu exporté et
leur carte, lue par le client dbusmenu de la zone de notification
(`src/tray.rs`), raccourcis à droite (`src/ui/plugins/bar/globalmenu.rs`).
`hyprdesk menu global:<id>` ouvre un titre. `hyprdesk doctor` dit qui tient
le registrar, les fenêtres inscrites et l'absence de `appmenu-gtk-module`
(GTK 3).

**Emoji et symboles** (cœur, mode `:e` du lanceur ; pas un plugin) :
`hyprdesk characters`, `keys.characters` (SUPER + CTRL + Space), menu
« hyprdesk » de la barre. Grille par catégorie avec les récents, recherche
par nom en français et en anglais, teintes de peau (`src/charview.rs`, données
embarquées `assets/charview/chars.tsv` refaites par `scripts/charview-data.py`
depuis Unicode et CLDR). Entrée colle dans la fenêtre active (`wl-copy` puis
Contrôle-V, Contrôle-Maj-V dans un terminal) sans toucher au presse-papiers :
son contenu est gardé puis remis (`wl-paste`, son type principal), le
caractère de passage n'entre pas dans cliphist (`wl-copy --sensitive`) ;
Maj + Entrée copie seulement ;
`wl-clipboard` absent : dit au pied et dans `hyprdesk doctor`.

**Texte en direct** (cœur, `src/ocr.rs` ; pas un plugin) : `hyprdesk capture
texte`, CTRL + Impr (essentiel « Capturer · texte »), entrée « Copier le texte
d'une zone » du menu Capture de la barre, action « Copier le texte » de la
notification d'une capture. Zone choisie avec `slurp`, capturée par `grim` à
l'échelle 2, lue par `tesseract` dans les langues du système (français et
anglais par défaut) ; texte au presse-papiers et début dans une bulle. Une
langue du système sans ses données est dite dans la bulle ; `tesseract`
absent : entrée grisée, bulle « Installer » (commande de la distribution dans
le terminal), ligne de `hyprdesk doctor`.

**Rendu du texte** (cœur, `src/textrender.rs` ; pas un plugin) : Réglages →
Thème → Texte, `hyprdesk config set font_rendering`. Préréglages « Net »,
« Doux (façon macOS) », « Écran haute densité », ou les quatre réglages
(lissage, ordre des sous-pixels, hinting, épaisseur) ; par défaut, à une
première installation, choisi d'après la densité des écrans. Une
installation existante sans valeur reçoit une fois « Laisser chaque
application » (`system`, marque `rendu-du-texte.decide` de l'état) : une
mise à jour ne change pas son rendu (MLG-410, `src/new_default.rs`). Posé pour toutes les applications : fichier
fontconfig tenu par hyprdesk (`~/.config/fontconfig/conf.d/50-hyprdesk-rendu.conf`),
gsettings de GTK (valeurs d'avant gardées), `kdeglobals` avec le thème Qt de
KDE, `FREETYPE_PROPERTIES` dans `env.lua` pour le trait renforcé ; l'interface
de hyprdesk passe alors à la graisse au-dessus. « Laisser chaque application »
remet tout. Aperçu rendu par `pango-view` ; un `fonts.conf` qui l'emporte est
dit dans la page et dans `hyprdesk doctor`.

**Mise à l'échelle des applications** (cœur, `src/scaling.rs` ; pas un
plugin) : Réglages → Écrans, sous l'échelle de chaque écran, et
`hyprdesk config set app_scaling auto|system`. À une première installation
(`auto`, défaut), dès qu'un écran n'est pas à 100 % : XWayland sans étirement
(`xwayland.force_zero_scaling` dans `system.lua`, cédé à une valeur réglée à
la main), `Xft.dpi` et `Xcursor.size` posés par `xrdb` pour les clients X11,
`GDK_SCALE` entier dans `env.lua` (GTK ne le lit que sous X11) ; toujours :
`ELECTRON_OZONE_PLATFORM_HINT=auto` (Electron en Wayland natif) et curseur de
GTK (gsettings `cursor-size`, `cursor-theme`, valeurs d'avant gardées) aligné
sur `XCURSOR_SIZE`. `system` remet tout ; une installation existante sans
valeur le reçoit une fois (marque `echelle.decidee` de l'état), comme le
veut MLG-410 pour un défaut qui touche d'autres applications ; une
installation se dit existante quand le démon a déjà tourné (marques
`first-start`, `bar-offered`), pas d'après `settings.lua`, que
`hyprdesk init` écrit avant le premier démarrage. La page et `hyprdesk doctor` listent
les fenêtres XWayland ouvertes et ce qui les rend floues.

**Sauvegarde** (cœur, `src/backup.rs`, vue de tous les dépôts dans
`src/backup/tableau.rs` ; page `src/ui/plugins/backup.rs` et ses onglets
`backup/{tableau,restaurer,destinations}.rs`,
module de barre `assets/widgets/integres/backup.lua`) : Réglages →
Sauvegarde, `hyprdesk backup …`, `config set backup.*`. Le dossier personnel
copié par `restic` vers un disque externe, un dossier ou `sftp:`, à l'heure
ou chaque jour (par hyprdesk ; une copie manquée est rattrapée à l'ouverture de session), mot de passe du
dépôt au trousseau (`secret-tool`) ; restauration d'un fichier ou d'un
dossier à côté de l'original ou dans un dossier choisi, depuis n'importe quel
dépôt connu, actif ou non. Un seul état (`state.json`) lu par la page, le
module de barre (`hd.backup_status`, ajouté une fois à la barre : dernière
copie, pourcentage, échec en rouge, disque absent en ambre ; menu
« Sauvegarder maintenant ») et `hyprdesk doctor` ; `restic` absent est dit
dans les trois.

**Services freedesktop** (cœur, `src/fdo_services.rs` ; pas un plugin) :
hyprdesk est le choix par défaut de chaque interface freedesktop qu'il sert
(MLG-419), un choix explicite restant tel quel. Le démon tient le watcher
`org.kde.StatusNotifierWatcher` que la barre ait la zone de notification ou
non (`IsStatusNotifierHostRegistered` dit si elle la montre) ; les
préférences du portail qu'il écrit confient le fond d'écran et l'inhibition
de veille à `hyprdesk;gtk` quand leur ligne manque. `hyprdesk doctor`
(section « Services freedesktop ») dit qui tient les notifications, la zone
de notification, l'agent polkit, le Secret Service, les interfaces du
portail, le menu global, AT-SPI, les applications par défaut et le
démarrage XDG.

**Bureau XDG** (cœur, `src/xdg_desktop.rs`, MLG-421) : `XDG_CURRENT_DESKTOP`
nomme hyprdesk, hyprdesk lancé dans une session Hyprland ordinaire comme
session « hyprdesk », quel que soit le gestionnaire de connexion. `env.lua`
pose `hyprdesk:Hyprland` avant l'import dans systemd et D-Bus (et
`system.lua` tait l'avertissement « géré de l'extérieur » de Hyprland) ; au
démarrage, le démon répare une valeur qui ne nomme pas hyprdesk : son
environnement, celui de systemd et de D-Bus, celui de Hyprland (applications
lancées), et relance le portail s'il tourne avec une valeur fausse. Un choix
explicite (`XDG_CURRENT_DESKTOP` dans `hypr.env`) n'est jamais touché. La
ligne « Bureau XDG » de `hyprdesk doctor` dit d'où vient la valeur et ce qui
a été réparé.

## 1. Paquets de réglages

### Contrat

Un paquet est un module de `src/ui/plugins/` qui expose :

```rust
pub const INFO: PluginInfo = PluginInfo {
    id: "screens",            // identifiant stable : onglet, `hyprdesk settings screens`
    label: "Écrans",          // navigation
    icon: "video-display",    // glyphe (ui/icons.rs) ou icône du thème
    summary: "Détection, disposition, …",
    builtin: true,            // livré avec hyprdesk
};

#[derive(Debug, Clone)]
pub enum Msg { … }                         // ses messages, rien d'autre
pub fn wrap(m: Msg) -> UiMsg { … }         // enveloppe vers l'application
pub struct State { … }                     // son état d'écran (facultatif)

impl App {
    pub(in crate::ui) fn tab_screens(&self) -> Element<'_, UiMsg>;       // vue
    pub(in crate::ui) fn screens_update(&mut self, m: Msg) -> Task<UiMsg>; // mise à jour
}
```

Le paquet ne connaît que ses propres messages. Il en émet par `wrap(Msg::…)`;
s'il doit parler à un autre paquet, il passe par `super::autre::wrap(…)`, ce
qui rend la dépendance visible.

### Registre et coquille

`src/ui/plugins/mod.rs` est le **registre** :

- `BUILTIN` : les manifestes, dans l'ordre de la navigation ;
- `PluginMsg` : une variante par paquet, enveloppée dans `PanelMsg::Plugin` ;
- `update`, `view`, `on_show` : le routage vers le paquet concerné ;
- `find` : retrouve un paquet par identifiant ou par alias (`fond`,
  `écrans`…), pour `hyprdesk settings <paquet>`.

`src/ui/panel.rs` est la **coquille** du tiroir : sa surface (couche propre
au-dessus des fenêtres), l'ouverture et la fermeture, la navigation
construite depuis `BUILTIN`, et les aides partagées (`section`, `field`,
`apply`, `commit`, `commit_reload`, `panel_ctx`). Elle ne contient aucun
réglage : ses seuls messages sont `Tab`, `Close`, `Commit` et `Plugin(..)`.

### Cycle d'un réglage

1. La vue émet `wrap(Msg::X)`.
2. La mise à jour du paquet modifie `App::settings` (le modèle de
   `src/settings.rs`, miroir de `settings.lua`).
3. Elle appelle l'une des aides de la coquille :
   - `apply()` : la configuration effective change en mémoire, sans
     enregistrer. C'est ce qui sert pendant le glissé d'un curseur.
   - `commit()` : comme `apply()`, puis écrit `~/.config/hypr/hyprdesk/settings.lua`.
   - `commit_reload()` : écrit, puis relit toute la configuration. C'est
     nécessaire quand du Lua doit être réexécuté, par exemple pour activer un
     widget.
4. Le démon surveille `hyprdesk/` : une écriture venue d'ailleurs (CLI,
   éditeur) est relue de la même façon.

Chez `kinesis_desktop`, il n'y a pas de `settings.lua` : les mêmes réglages sont
dans `kinesis.db`. Un paquet n'a rien à y changer, tant qu'il passe par
`apply()` et `commit()` et qu'il lit un fichier de configuration par
`crate::config::depot`, jamais par `std::fs`.

`settings.lua` est chargé **avant** `hyprdesk.lua` : ce que l'utilisateur écrit
à la main garde le dernier mot, et `field(…, "clé")` le signale dans la vue.
`settings.lua` est aussi relu **seul**, sans `hyprdesk.lua`, pour l'état de
l'écran. Un réglage qui vise un élément de `hyprdesk.lua` doit donc survivre à
cette lecture solitaire (c'est le cas de `hd.place` et de `hd.disable`).

### Ligne de commande

Chaque paquet déclare ses clés dans `src/cli_config.rs` (table `KEYS`, champ
`plugin`). Une clé, c'est un nom, une aide, et trois fonctions : lire la valeur
effective, écrire dans `Settings`, retirer. `hyprdesk config` les range par
paquet, dans l'ordre de `BUILTIN`, et écrit le même `settings.lua` que l'écran
Réglages :

```sh
hyprdesk config                       # toutes les clés, par paquet, valeurs effectives
hyprdesk config list screens          # un paquet
hyprdesk config get launcher_group
hyprdesk config set show_on primary
hyprdesk config set keys.launcher "SUPER + ALT + D"
hyprdesk config set assign.firefox 2 silent   # clé dynamique (workspaces)
hyprdesk config set widget.calendar on        # clé dynamique (widgets)
hyprdesk config unset show_on                 # retour à la valeur par défaut
```

Clés par paquet :

| Paquet | Clés |
|---|---|
| `desktop` | `show_on`, `mode`, `glass_opacity`, `icon_scope`, `icon_double_click`, `float_launched`, `focus`, `window_profile`, `full_desktop_style`, `font`, `font_size` |
| `keys` | `suspend_binds`, `keys.toggle`, `keys.launcher`, `keys.hide`, `keys.settings`, `keys.lock`, `keys.leave`, `keys.switch`, `keys.search`, `keys.overview`, `keys.focus_bar`, `keys.focus_dock`, `keys.focus_notifications`, `keys.focus_settings`, `keys.force_quit`, `keys.files`, `keys.custom.<combinaison>`, `keys.keyboard_access`, `keys.take`, `keys.media`, `keys.essentials`, `keys.essentials_off` |
| `input` | `keyboard_access` |
| `accessibility` | `screen_reader` |
| `icons` | `grid.icon_size`, `grid.cell`, `icon_theme` |
| `dock` | `running_apps`, `launcher_group` |
| `launcher` | `apps_style`, `apps_suggestions`, `apps_categories`, `apps_unified`, `launcher.<forme>` |
| `wallpaper` | `wallpaper` (image ou `#couleur`, tous les bureaux), `wallpaper.fit`, `wallpaper.span` (`on` : étalée sur tous les écrans) |
| `widgets` | `widget.<type>` (`on` / `off`) |
| `bar` | `bar`, `bar.position`, `bar.height`, `bar.monitor` (`all`, `primary`, ou des écrans séparés par des virgules) |
| `screens` | `primary` |
| `workspaces` | `workspaces`, `workspace.<n>` (écran : connecteur, `primary`, `auto`), `assign.<app>`, `workspace_selector` (`relief`, `rail`, `miniatures`, `icones`) |
| `layouts` | `layout`, `layout.<n>`, `dwindle.<option>`, `master.<option>`, `scrolling.<option>` |
| `apptheme` | `app_themes` (`kitty`, `gtk`, `qt`, `none` ; toutes par défaut) |
| `animations` (onglet Bureau) | `transition`, `fade_ms`, `crossfade_ms` |
| `theme` | `theme.preset` (pack du moteur de thème : nom ou identifiant), `theme.name`, `theme.fg`, `theme.bg`, `theme.accent`, `background`, `theme.effects.<endroit>.opacity` (0..1), `theme.effects.<endroit>.blur` (endroits : `bar`, `menus`, `launcher`, `settings`, `widgets` — sans flou) |
| `dock` (apparence) | `dock.<style>`, `launcher_position`, `launcher_size`, `launcher_pinned`, `launcher_show_settings`, `launcher_show_assistant` |
| `apps` | `apps.<rôle>` (`browser`, `terminal`, `files`, `editor`, `image`, `video`, `audio`, `pdf`, `mail`, `ai`) |
| `assistant` | `assistant_mode` (`window`, `terminal`) |
| `plugins` | `plugin.<id>` (`on` / `off`) |

La disposition des écrans (position, rotation, mode) reste dans l'écran
Réglages. Chaque changement y est appliqué à chaud, puis doit être confirmé
avant d'être écrit dans `monitors.lua`. Une écriture aveugle depuis la ligne
de commande n'aurait pas ce filet de sécurité.

### Navigation et configuration avancée

La navigation des Réglages range les paquets par groupes (`plugins::GROUPS`),
sur le modèle de la barre latérale des Réglages Système de macOS : Réseau et
Bluetooth, Énergie et notifications, Général, Apparence, Accessibilité,
Centre de contrôle, Assistant, Spotlight, Confidentialité et sécurité,
Bureau et Dock, Fenêtres, Écrans et fond d'écran, Verrouillage et comptes,
Clavier et souris, Imprimantes et scanners, Configuration. Un nouveau paquet
s'ajoute à un groupe (un test vérifie que chaque paquet est dans un seul, et
que les libellés de groupes sont uniques). Tiroir large : les onglets du paquet
choisi s'affichent sous lui, en sous-entrées ; tiroir étroit : en pastilles
au-dessus de la page.

Les volets des Réglages Système de macOS sans contenu encore figurent dans la
navigation à leur place, annoncés « à venir » (corps commun
`plugins::a_venir` : bandeau « Ce volet arrive dans une version future de
hyprdesk » et la liste de ce que le volet couvrira) : `screensaver`
Économiseur d'écran (dans Écrans et fond d'écran). Il se remplira dans une
version future : le module du paquet remplace l'appel `a_venir` par sa vraie page.

« Configuration avancée » (au pied de la navigation du tiroir, une fois pour tous les paquets ; clé `advanced_settings`) : cochée,
tout est affiché ; décochée, l'essentiel. Sont alors masqués les paquets de
`ADVANCED_ONLY`, les onglets de `ADVANCED_TABS`, et les champs qu'une vue
entoure de `self.adv(…)`, sauf ceux qui sont modifiés ou cherchés (ci-dessous). Rien ne disparaît de la configuration : seul
l'affichage change.

Marquage, partout (tiroir large ou étroit) : fiole cyan (icône
`hyprdesk-advanced`) à côté d'un onglet avancé, et, configuration avancée
affichée, à côté de chaque paquet qui contient de l'avancé avec leur nombre
(`plugins::adv_count` : onglets avancés, sections de `ADVANCED_PLACES`,
groupes repliés de `FOLDED_GROUPS`, appels `self.adv(…)` comptés dans
`ADV_SOURCES`) ; pastille « Avancé » en
tête de page ; section avancée repliée derrière un triangle de divulgation
intitulé (`self.adv("Titre", …)`, HIG LAY-01). Règle : un onglet fait seulement d'options brutes de
Hyprland, de fichiers ou de réglages d'expert est avancé (● ci-dessous) ;
sur une page de base, les options brutes de Hyprland (`hyprset::GROUPS` hors
`BASIC_GROUPS`) se replient derrière leurs triangles (`App::hyprset_tab`,
`App::hyprset_folded`), ou se rangent dans la section avancée que l'onglet a
déjà (`MERGED_GROUPS`). Le test
`options_brutes_marquees_avancees` le vérifie.

Quotidien ou avancé (MLG-620) : un réglage est avancé s'il s'exprime en
pixels, en millisecondes, en motif ou en commande, s'il affine un réglage déjà
présent, s'il dépend du matériel ou d'un cas rare, ou s'il peut casser la
session. L'accessibilité et la sécurité restent de base. Les réglages avancés
d'un onglet tiennent dans un seul repli, en bas de la page. En configuration
de base, le pied du volet nomme ce qui est masqué (`plugins::adv_hidden`) et
porte « Afficher les réglages avancés ».

Un réglage avancé en service reste à portée (`plugins/avance.rs`). Modifié, son
onglet ou sa section s'affiche aussi en configuration de base, avec la fiole et
la mention « modifié » ; trouvé par la recherche, il s'affiche jusqu'à la
fermeture du tiroir. `avance::PLACES` dit, pour chaque endroit, comment on le
sait modifié : des clés de `hyprdesk config` comparées au bureau de départ, ou
un test ; `Trace::None` pour une action ou un diagnostic. Un nouvel onglet
avancé ou un nouveau `self.adv("…")` s'y ajoute (test
`chaque_endroit_a_sa_trace`). Le relevé se fait à l'ouverture du tiroir et à
l'arrivée sur une page : remettre la valeur d'origine ne fait pas disparaître
le réglage sous le curseur.

La recherche (`settings_search.rs`) parcourt tout, options de Hyprland
comprises, et marque « Avancé » ce que la configuration de base masque. Elle
situe chaque libellé en suivant les appels entre fonctions de vue : une section
avancée écrite `self.adv("Titre", || self.ma_vue())` est reconnue sans rien
déclarer.

### Onglets des paquets chargés

| Paquet | Onglets |
|---|---|
| Bureau | Affichage (focus, barres de titre et voile en avancé) · Modules (widgets du bureau) · Modes imposés ● · Session ● · Dépendances ● |
| Thème | Thèmes · Couleurs · Texte (police, taille ; rendu du texte en avancé) · Surfaces (accessibilité, bureau, verrouillage ; matériau et opacité de chaque surface en avancé) · Composants (dimensions et retouches fines en avancé) |
| Animations | Animations (durée, courbe et style de chacune en avancé) · Courbes ● · Effets (réglages fins en avancé) · Bureau (transition ; durée des fondus en avancé) |
| Fenêtres | Apparence · Comportement ● · Règles (fenêtres ; couches et workspaces en avancé) · Groupes ● |
| Clavier et souris | Clavier · Souris · Pavé tactile · Curseur · Gestes · Périphériques ● |
| Configuration de Hyprland ● | Ménage · Environnement ● · Plugins Hyprland ● · Permissions ● · Avancé ● |
| Dock | Contenu · Apparence · Modules |
| Lanceur | Applications · Forme ● · Raccourci |
| Barre | Général (forme, marges, couche et menus en avancé) · Modules · Couleurs ● |
| Écrans | Disposition · Écran (un clic sur le plan y mène) |
| Workspaces | Nombre et écrans · Applications |
| Layouts | Général · Dwindle · Master · Scrolling · Personnalisés |
| Widgets | Sur ce bureau (un widget choisi sur le bureau y mène) · Disponibles |

### Ajouter un paquet

1. Créer `src/ui/plugins/<id>.rs` avec `INFO`, `Msg`, `wrap`, l'état si besoin,
   la vue et `<id>_update`.
2. Le déclarer dans `plugins/mod.rs` : `pub mod`, une ligne dans `BUILTIN`, une
   variante dans `PluginMsg`, un bras dans `update`, `view` et, si besoin,
   `on_show`.
3. Si le paquet a un état d'écran, ajouter son champ à `Panel` (`panel.rs`).
   S'il a beaucoup de réglages, les répartir en onglets : une constante
   `TABS` (`(identifiant, libellé)`), un bras dans `plugins::tabs`, et la vue
   n'affiche que l'onglet de `self.subtab(INFO.id)`. Le tiroir dessine les
   pastilles et retient le choix ; `hyprdesk settings <paquet>/<onglet>`
   l'ouvre directement.
4. Persister dans `Settings` (`src/settings.rs`) : le champ, `from_config`,
   `apply_to` et `to_lua`. Côté Lua, la clé doit être reconnue dans
   `config/lua.rs` et documentée dans `assets/hyprdesk.meta.lua`.
5. Déclarer les clés CLI dans `cli_config.rs`.
6. Ajouter un test du paquet, et une scène dans l'aperçu
   (`ui/preview.rs`, `scripts/verify.sh`).

Le test `plugins::tests::registre` vérifie que les identifiants sont uniques.
Le test `cli_config::tests::chaque_cle_appartient_a_un_paquet` vérifie que
chaque clé CLI pointe vers un paquet existant.

### Paquets intégrés

| id | Libellé | Règle | Domaine hors interface |
|---|---|---|---|
| `desktop` | Bureau | écrans où le bureau s'affiche, mode, police, session | `config::General` |
| `keys` | Raccourcis | tous les raccourcis actifs (hors plein bureau, bureau affiché), ceux de hyprdesk, essentiels de fenêtres, de workspaces et d'écrans posés par hyprdesk | `keymap.rs`, `essentials.rs` |
| `icons` | Icônes | raccourcis d'applications, taille, thème | `launch.rs`, `layout.rs` |
| `dock` | Dock | fenêtres affichées, regroupement, style | — (widget, § 3) |
| `launcher` | Lanceur | présentation, suggestions, forme, raccourci | `search.rs` |
| `theme` | Thème | couleurs, fonds, effet de chaque endroit (opacité, flou), mode du bureau, voile du verrouillage ; thèmes livrés et « Thèmes personnels » | `theme.rs`, `config::Theme` |
| `apptheme` | Modules du thème | les modules du moteur de thème qui portent le thème jusqu'à d'autres logiciels (kitty : `~/.config/kitty/hyprdesk-theme.conf`, inclus à la fin de kitty.conf, relu par SIGUSR1) ; une application = un module `apptheme/<id>.rs` qui expose `TARGET`, listé dans `apptheme::TARGETS` | `apptheme/` |
| `wallpaper` | Fond d'écran | image, diaporama, couleur ; portée | `config::WallpaperRule` |
| `widgets` | Widgets | activation, placement | `widgets/` (§ 2) |
| `bar` | Barre | position, hauteur, écrans, modules | `bar_offer.rs` (surface : `ui/plugins/bar/`) |
| `screens` | Écrans | détection, disposition, orientation, mode, écran principal | `screens.rs` → `monitors.lua` |
| `workspaces` | Workspaces | workspaces permanents, affectation des applications, style du sélecteur de la barre, écran « Espaces de travail » | `hypr.rs` (règles Hyprland), `ui/overview.rs` |
| `layouts` | Layouts | layout par défaut et par workspace, options de Dwindle, Master, Scrolling, layouts personnalisés (`lua:<nom>`), raccourcis de chaque layout | `tiling.rs` |
| `apps` | Applications | applications par défaut (navigateur, terminal, fichiers, éditeur, images, vidéo, audio, PDF, mail, IA), appliquées au système (`xdg-mime`) ; seules les applications installées sont proposées (programme de `TryExec` / `Exec` présent), reconnues au type de fichier du rôle ou à leur catégorie freedesktop (`WebBrowser`, `TextEditor`, `FileManager`, `Email`, `TerminalEmulator`), un choix devenu absent est signalé « non installée » | `apps.rs` |
| `terminal` | Terminal | l'essentiel de HyprTerm (comportement, profil de départ, plugins), lu et écrit par `hyprterm config` ; bouton vers ses Préférences | `companion.rs` (`term_command`) → `hyprdesk-term` |
| `assistant` | IA | onglets Assistant (LYRA, mindlog.hyprland_tools, avec Claude Code, Codex ou Zcode, et le contexte de hyprdesk), Autres services IA (fournisseurs, fournisseur de chaque fonction, clés au trousseau) et SmartUI design (icônes redessinées par l'IA, thème `hyprdesk-smartui`, génération automatique) | `assistant.rs`, `ai_services.rs`, `smartui.rs` |
| `share` | Partage | export / import d'un setup ou du thème seul (archive) | `share.rs` |
| `remote` | Bureau à distance | prise en main du bureau depuis le réseau local, par wayvnc (VNC, tenu par `hyprdesk start`, TLS ou RSA-AES, mot de passe du compte ou VNC, lecture seule, écran, clients) ou RustDesk (par le portail RemoteDesktop : carte d'accord et module de barre ; réseau local seul, accord, mot de passe permanent, par `hyprdesk-helper remote`) ; un seul serveur à la fois | `wayvnc.rs`, `rustdesk.rs` |
| `plugins` | Plugins | état et activation des paquets, plugins Lua : actifs, tiers, ajout, retrait | `widgets/plugins.rs` |
| `about` | À propos | version, système, Hyprland, LYRA, fichiers de configuration, dépendances, thème SmartUI ; copie pour un rapport de bogue | `doctor.rs` |
| `notifications` | Notifications | par application : l'autorisation d'afficher (interrupteur « Autoriser », coupé = révoquée) et le style de remise (bannières, alertes, aucune) ; effacement de l'historique, à confirmation. La page relit l'état gardé à chaque ouverture et écrit dans le fichier des autorisations, celui que lit la réception | `notifications.rs` (`Authorizations`, `Delivery`) |
| `screentime` | Temps d'écran | temps du jour par heure et par application (nom et icône de l'entrée de bureau de l'`app_id`), la semaine, rappel de pause et limite du jour (notifications) ; enregistrement selon `remember-app-usage`, historique effaçable | `screentime.rs` (`Tracker`, inactivité `ext-idle-notify-v1`) |
| `accessibility` | Accessibilité | lecteur d'écran (Orca supervisé, `screen_reader`), contraste, transparence, mouvement, taille du texte, loupe de Hyprland, pointeur, accès clavier ; portés aux applications par GSettings | `a11y/desktop.rs` |
| `privacy` | Confidentialité et sécurité | permissions des portails par type (retirables), verrous Lockdown (caméra, micro, localisation), fichiers récents et corbeille automatique (spec Trash), état de sécurité (verrouillage, polkit, Secret Service, chiffrement, pare-feu, Secure Boot) | `privacy.rs`, `permission_store.rs` |
| `users` | Utilisateurs et groupes | comptes de la machine par AccountsService (nom complet, avatar, administrateur, verrouillage, mot de passe haché par libxcrypt, création, suppression), sessions ouvertes par logind, groupes de `/etc/group` (appartenances, création, suppression par `gpasswd`, `groupadd`, `groupdel` sous pkexec) ; passwd en lecture sans AccountsService | `users.rs`, `compte.rs` |
| `accounts` | Comptes Internet | Mindlog.ID : connexion OAuth 2.1 / OpenID Connect native à idp.mindlog.today (client public enregistré dynamiquement, PKCE S256, retour sur la boucle locale), identité par `userinfo`, jeton de rafraîchissement au Secret Service, vérification, déconnexion par révocation ; `mindlog_id::jeton()` sert un jeton d'accès valable aux modules | `mindlog_id.rs` |
| `printers` | Imprimantes et scanners | files de CUPS (permanentes et découvertes), état en clair, encres (`marker-*` d'IPP), imprimante par défaut de l'utilisateur (`lpoptions -d`), page de test, travaux en attente et annulation ; ajout sans pilote en IPP Everywhere (recherche DNS-SD par `ippfind`, adresse à la main), retrait, suspension, reprise et allumage d'Avahi sous pkexec ; scanners de SANE (`scanimage -L`) et numérisation d'une page vers Images/Numérisations | `printers.rs`, `cups.rs` |
| `storage` | Stockage | onglets Disques (tous les volumes, montés ou non, lus par `lsblk` ; monter, démonter, éjecter par `udisksctl` ; « Analyser » un volume monté), Occupation (répartition d'un dossier par type de fichiers, plus gros sous-dossiers où l'on descend, fil d'Ariane, ouvrir ou mettre à la corbeille) et Ménage (corbeille, vignettes, caches des applications un par un — dépôts Git écartés —, cache des paquets par `paccache` et journaux par `journalctl --vacuum-size`, ces deux-là par `pkexec` ; zones de compilation marquées `CACHEDIR.TAG` — cibles cargo, dont « Vider debug » qui garde `release`, écartées pendant une compilation (`.cargo-lock`) — ; agents de code : anciennes versions, conversations de plus de 30 jours et fichiers des sessions finies de Claude Code, Codex et Zcode) ; chaque geste qui efface se confirme d'un second clic | `volumes.rs`, `menage/` (`zones.rs`, `agents.rs`), `dirstats` |

Le **domaine** (modèle, Lua, règles Hyprland, `monitors.lua`) ne dépend pas de
l'interface. Le paquet fait le lien entre les deux. C'est ce qui permettra plus
tard d'en faire des *crates* séparées : le domaine d'abord, l'interface
ensuite. Pour l'instant, les paquets sont des modules du binaire, parce que
leurs vues ont besoin de l'état de l'application (`App`).

## 2. Widgets

### Modèle

Un widget, c'est un **type** et une **instance** :

- **Type** (`config::WidgetType`, catalogue `Config::catalog`) :
  - intégré, déclaré dans `widgets::BUILTINS` : `controls`, `clock`, `calendar`,
    `system`, `media`, `command`, `lua` ;
  - ou plugin Lua détecté (§ 2.3).
- **Instance** (`config::WidgetDef`) : un type et ses options, plus son
  placement (`anchor` sur une grille 3×3, décalages `x`/`y`, `size`, `card`).
  Elle porte aussi sa portée (`workspace`, `monitor`) et son origine
  (`hyprdesk.lua` ou `settings.lua`).

Identifiants. Une instance déclarée sans `id` reçoit `<type>#<n>`, compté
par type **et** par origine : un widget ajouté depuis les réglages ne décale
pas ceux de `hyprdesk.lua`. Les modules de la barre ont leurs propres
identifiants (`bar:<zone>:<n>`) et ne comptent pas.

### Cycle de vie

1. **Déclaration** : `hd.widget("calendar", { anchor = "right" })` dans
   `hyprdesk.lua`, ou activation dans Réglages → Widgets (écrit dans
   `settings.lua`).
2. **Placement** : `hd.place("calendar#0", { … })` repositionne un widget de
   `hyprdesk.lua` sans toucher au fichier.
3. **Désactivation** : `hd.disable("calendar#0")` éteint un widget de
   `hyprdesk.lua`. Rallumer retire la ligne.
4. **Relevé** : l'ordonnanceur (`ui/mod.rs`, `poll`) relève chaque widget à
   son `interval`, hors du thread de l'interface, et seulement si le widget est
   visible. Les résultats d'une configuration périmée sont ignorés (numéro de
   génération).
5. **Rendu** : `ui/widget_view.rs` traduit la valeur (`widgets::Value` : texte,
   lignes système, média, contenu riche) en éléments iced, dans sa carte.
   L'horloge, le calendrier, le système et le média ont en propre une option
   `family` (`small`, `medium` par défaut, `large`, `xlarge`) : chaque taille
   ajoute une couche d'information (`clock_layers`, `calendar_months`,
   `media_layers`, `widgets::system_items` pour les lignes relevées) au lieu
   d'agrandir la précédente. Elle n'est pas une option commune : les plugins
   et les widgets commande ou Lua n'ont qu'une taille.

### Plugins Lua

Un plugin est un fichier `<nom>.lua` ou un dossier `<nom>/init.lua`. Dossiers
de recherche, le premier trouvé l'emporte :

1. `~/.config/hypr/hyprdesk/widgets`
2. `~/.local/share/hyprdesk/widgets`
3. `/usr/share/hyprdesk/widgets`

Les plugins livrés (`network`, `bluetooth`, `battery`, `capture`, `keyboard`, `player`, `updates`, `removable`, `nightlight`, `gpu`, `vkbd`, `mymfa`, `notifications`,
`session`, `index`, `voice`) sont intégrés au binaire, et un fichier du même nom les remplace.

```lua
return {
    name = "VPN", description = "État du VPN", interval = 5, anchor = "top-right",
    options = { interface = "wg0" },          -- valeurs par défaut des options
    render = function(o)                      -- texte, ou table riche :
        return { icon = "network-vpn-symbolic", tooltip = "VPN actif", state = "active" }
    end,                                      -- state : normal, active, warning, critical, hidden
    on_click  = function(o) end,
    on_scroll = function(o, sens) end,        -- +1 / -1
    menu = function(o) return { { header = "VPN" }, { label = "Couper", action = function() end } } end,
}
```

Une tâche longue peut rendre `progress` (nombre de 0 à 1) : la barre dessine
une jauge fine dans le module, à la couleur de son état, avant le texte
(le plugin `updates` s'en sert pendant une mise à jour, option `detaille`).

Un compte peut rendre `badge` (entier) : la barre le pose en ovale sur le
module, comme les non-lues des notifications, « 99+ » au-delà de 99 ; 0 ou
rien, pas d'ovale (le plugin `updates` y met le nombre de paquets en attente).

Une entrée de menu peut aussi être un **champ de saisie** : `{ input = "Mot de passe",
label = "Wi-Fi « Maison »", secret = true, action = function(texte) … end }`. Entrée
appelle l'action avec le texte saisi, puis le menu se ferme ; `secret` masque la saisie,
qui est effacée de la mémoire de hyprdesk dès l'envoi. Une entrée `{ image = "/chemin.png" }`
(ou `file:///…`) affiche une image, une pochette par exemple : seulement un fichier local,
rien n'est téléchargé.

Le même plugin sert sur le bureau et dans la barre (`hd.bar({ right = { "vpn" } })`).
Aides disponibles : `hd.has` (le premier des programmes nommés qui est
installé, sinon `nil` ; à demander avant `hd.exec`, où un programme absent
est une erreur), `hd.exec` (sortie d'une commande, temps borné) et
`hd.spawn` (lancement par Hyprland) ; `hd.exe` est le chemin du hyprdesk en
cours, pour l'appeler sans dépendre du PATH (`hd.spawn(hd.exe .. " lock")`). Le Lua s'exécute sur un thread dédié,
avec un budget de temps par appel. Un plugin en erreur est signalé dans les
réglages sans bloquer les autres.

Un `render` appelé toutes les quelques secondes ne devrait pas lancer de
processus : pour l'état du système, hyprdesk tient à jour par D-Bus (signaux,
pas de sondage) des instantanés lus aussitôt. `hd.network()` (NetworkManager :
état, Wi-Fi activé, connexions actives avec SSID et force du signal),
`hd.bluetooth()` (BlueZ : adaptateur allumé, appareils appairés ou connectés,
batterie), `hd.power_profile()` (profil d'énergie actif et proposés) rendent
`nil` si le service est injoignable : le plugin retombe alors sur `hd.exec`.
S'y ajoutent `hd.batteries()` (`/sys/class/power_supply`), `hd.gpus()` (GPU
NVIDIA basculables entre vfio-pci et nvidia, lus dans sysfs ; widget `gpu`),
`hd.index_status()`
(démon d'index, `nil` s'il est arrêté) et `hd.notifications()` (`nil` si un
autre démon que hyprdesk affiche les notifications). Les champs sont décrits
dans `hyprdesk.meta.lua` ; les widgets intégrés `network`, `bluetooth`,
`battery`, `notifications` et `index` s'en servent, et gardent `nmcli` ou
`bluetoothctl` pour les actions de leurs menus.

### Barre

Les modules de la barre sont des widgets placés dans une zone (`left`,
`center`, `right`) de `hd.bar`, avec `in_bar = true`. Certains sont propres à
la barre et ne sont pas des widgets : `menus` (les menus du shell, dont celui
de l'application active, `bar::appmenu`, MLG-366), `workspaces`, `window`, `volume`, `brightness` (luminosité : rétroéclairage ou écrans externes par DDC/CI), `tray`,
`desktop`. `hd.bar({ monitor = "primary" })` affiche la barre sur l'écran
principal.

La barre s'adapte à chaque écran :

- **Mode compact** (`compact = "auto" | "always" | "never"`, `auto` par
  défaut) : quand la largeur mesurée des modules dépasse l'espace disponible ou sur un écran vertical, le titre de
  fenêtre est raccourci, l'horloge réduite à l'heure, et les icônes perdent
  leur libellé (volume, plugins).
- **Modules des écrans verticaux** (`portrait = { left, center, right }`) :
  ils se règlent aussi dans Barre → Modules → Écrans verticaux.
- **Style** (`style = "continuity" | "graphite" | "island" | "convex"`) : une barre complète par
  style, un module de rendu dans `src/ui/plugins/bar/style/`. `continuite` (défaut)
  est le verre fumé à capsule glissante ; `graphite` est une lame acrylique
  neutre usinée — bloc arrondi flottant au-dessus du bord, modules gravés
  dans la surface, espace actif surélevé — et impose ses touches en relief
  (le sélecteur de workspaces ne s'applique qu'à Continuité). Choisir un
  style pose aussi sa **composition** (Graphite : titre de l'application à
  gauche, espaces centrés, réseau/batterie/volume + horloge courte + centre
  de contrôle à droite) et sa **géométrie** (bas, 40 px, marge 10 px) — en
  Réglages, au CLI (`bar.style`) et dans `hd.bar` quand aucune zone n'est
  écrite. Les champs et zones ajustés ensuite restent prioritaires.
- **Marge** (`margin = 0..32`, 0 par défaut en Continuité) : distance entre
  la barre et le bord de l'écran ; la zone réservée aux fenêtres la compte.

Les modules sont mesurés avant leur placement. L'horloge reste au centre géométrique ; les modules excédentaires se retrouvent dans « Autres commandes », dans leur ordre d'origine. Les contrôles critiques, le workspace, l'horloge et le centre de contrôle sont prioritaires. Le mode d'édition garde les zones originales pour déplacer les modules.

`controls` est un **widget intégré**, enregistré dans le catalogue Widgets. Il peut être activé et placé sur le bureau avec `hd.widget("controls", { anchor = "top-right" })`, ou ajouté dans une zone de `hd.bar` comme tout widget. Il se retire et se sauvegarde par les réglages ordinaires des widgets et de la barre. Sa désactivation arrête ses relevés ; ses sources partagées continuent uniquement si un autre widget actif les utilise. Il réutilise les widgets `network`, `bluetooth` et `battery` déjà présents. Si l'un manque, une instance interne est créée, sans carte supplémentaire sur le bureau. Les opérations audio et luminosité restent celles des modules natifs. Un plugin peut exposer `on_toggle(o)` et rendre `toggled = true | false` pour proposer un interrupteur confirmé dans cette composition ; ses clics et menus habituels gardent leur rôle.

## 3. Le dock

Le dock était jusqu'ici un morceau du bureau, puis du paquet Lanceur. C'est
désormais un **widget autonome**, avec son paquet (`dock`) ; le lanceur
d'applications qu'ouvre son bouton est le paquet `launcher` :

- **Rôle.** C'est le dock en bas au centre, avec les fenêtres ouvertes puis le
  bouton ⚙. C'est le seul contrôle du mode `launcher-only`, où les fenêtres
  en mosaïque lui laissent sa place (règle `gaps_out` par écran).
- **Fenêtres affichées** (`running_apps`) :
  - `off` : seulement le bouton des réglages ;
  - `workspace` : les fenêtres du workspace affiché ;
  - `all` : toutes les fenêtres, y compris celles mises de côté, pour pouvoir
    les rappeler.
- **Regroupement** (`launcher_group`) :
  - `none` : une entrée par fenêtre ;
  - `app` : une entrée par application, c'est-à-dire par classe de fenêtre,
    donc par binaire. Des points indiquent le nombre de fenêtres, et un clic
    donne le focus à la plus récemment utilisée ;
  - `workspace` : les fenêtres rangées sous le numéro de leur workspace.
- **Règle d'or.** L'utiliser ne change jamais le mode du bureau :
  - en `launcher-only`, un clic donne le focus à la fenêtre ;
  - en `full-desktop`, la fenêtre choisie revient seule par-dessus le bureau,
    et les autres restent de côté ;
  - ⚙ ouvre les Réglages dans leur fenêtre (`settings_window = false` : dans un tiroir du bureau).

## 4. Les trois modes du bureau

| Mode | Fenêtres | Visible | Raccourci |
|---|---|---|---|
| `no-desktop` | normales | fond d'écran | SUPER + CTRL + D |
| `launcher-only` | en place, dégagent le lanceur | lanceur | SUPER + ALT + D |
| `full-desktop` | mises de côté (`special:hyprdesk`) | icônes, widgets, lanceur | SUPER + D |

Le raccourci du mode en cours rend `no-desktop`. Le bouton Bureau de la barre
passe d'un mode au suivant : `no-desktop → launcher-only → full-desktop`. Ni
le lanceur ni les réglages ne changent le mode.

## 5. Activer, couper, ajouter

Le paquet **Plugins** montre tout ce qui est installé :

- **Paquets intégrés.** Chacun a un interrupteur. Couper un paquet
  (`disabled_plugins`, ou `hyprdesk config set plugin.bar off`) le retire de
  la navigation **et** coupe sa fonction : pas de barre, pas de lanceur, pas
  de règles de workspaces, pas d'icônes ni de widgets sur le bureau, fond uni,
  pas d'avis de nouvel écran ; Panorama coupé : ni surface ni proposition
  d'écran bandeau, lecture (vidéo, radio) arrêtée, commandes `hyprdesk
  panorama …` sans effet, et LYRA vocale n'écoute plus — sauf si le module de
  barre `voice` est posé, qui la montre et la commande sans le Panorama. `Config::plugin_on(id)` est le seul test, posé
  au point où chaque fonction agit. Bureau, Modules, Thème et Plugins forment
  le cœur et restent toujours actifs (`CORE_PLUGINS`).
- **Plugins Lua.** Chacun indique s'il est actif et d'où il vient : intégré,
  livré, ou tiers (avec son chemin). Un plugin tiers s'installe depuis un
  fichier `.lua`, un dossier `init.lua` ou un dépôt git (https:// ou ssh
  seulement ; `#<commit>` à la fin de l'URL épingle une révision), dans
  `~/.config/hypr/hyprdesk/widgets/`. Il passe d'abord en quarantaine
  (`widgets::plugins::fetch`, hors des dossiers de plugins : rien n'est
  chargé) ; la carte de relecture montre la source, le commit, l'empreinte
  SHA-256 et le début du code, et l'installation n'a lieu qu'après accord
  (`widgets::plugins::confirm`). `third_party_plugins = false` dans
  `/etc/hyprdesk/policy.toml` l'interdit sur le poste. Le
  retirer le déplace dans `.retired/`, d'où on peut le remettre.
- **Configurer.** Un plugin qui déclare des `options` a un bouton
  « Configurer » : chaque option s'y règle (interrupteur pour un booléen,
  champ pour un nombre ou un texte). Le réglage va dans
  `hd.config({ plugin_options = { <plugin> = { <option> = <valeur> } } })` et
  vaut pour chaque instance du plugin, sauf les options écrites sur
  l'instance elle-même. « Valeurs du plugin » revient aux valeurs par
  défaut. Pour le plugin `updates`, on y voit aussi les commandes de relevé et
  de mise à jour de chaque source, modifiables
  (`hd.config({ update_commands = { aur = { upgrade = "…" } } })`).

Un paquet *compilé* tiers n'est pas chargeable à chaud. L'extension d'un tiers
passe donc par les plugins Lua, ou par une contribution au registre `BUILTIN`.

## 6. Lanceur : sa propre couche

Le lanceur a une surface par écran, sur la couche `Top` de Hyprland, au-dessus
des fenêtres. Sa **zone réservée** (comme la barre) fait que les fenêtres lui
laissent sa place, sans règle de marge. Infobulles et liste des fenêtres d'une
application regroupée s'ouvrent dans une **bulle**, elle aussi une surface
(`Overlay`) placée au curseur. Un délai de 250 ms laisse le temps de passer du
lanceur à la bulle. Réglages : bord (`bottom`, `top`, `left`, `right`),
taille, applications épinglées, boutons de l'assistant et des réglages.

## 7. Assistant IA et LYRA

Le paquet `assistant` ouvre **LYRA** (`hyprpanel-chat`, dépôt
mindlog.hyprland_tools). LYRA travaille avec l'abonnement choisi pour le rôle
`ai` (Claude Code, Codex, Zcode). hyprdesk lui fournit son environnement :

- `hyprdesk context` : modes et raccourcis, paquets, applications par défaut,
  lanceur, workspaces, barre, widgets, fichiers, commandes ;
- le même texte dans `~/.config/hyprpanel/context.d/hyprdesk.md`, tenu à
  jour à chaque changement de configuration.

Contrat attendu côté LYRA, détecté dans son `--help` :

- `--provider <zcode|claude_code|codex>` : fournisseur de la session ;
- lecture des fichiers de `~/.config/hyprpanel/context.d/*.md`, **ajoutés**
  au contexte (sans remplacer le rôle de LYRA).

Tant que LYRA ne les propose pas, elle garde son propre choix de fournisseur,
et le contexte attend dans `context.d`.

### Le tiroir de l'assistant (protocole `serve`)

Quand LYRA propose `hyprpanel-chat serve` (vu dans son `--help`) et que
l'assistant s'ouvre « dans sa fenêtre », hyprdesk **dessine lui-même** la
conversation dans un tiroir au format des Réglages (même couche, en-tête,
cartes, Échap) ; LYRA garde tout le moteur : fournisseurs, outils,
confirmations, mémoire, périmètre, `context.d`. Un seul tiroir à la fois.
Sans `serve`, LYRA s'ouvre dans sa fenêtre, placée comme le tiroir.

Le moteur est un processus enfant, lancé à l'ouverture et arrêté à la
fermeture. Il dialogue en **JSON Lines** (un objet par ligne, distingué par
`type` ; champs inconnus ignorés) — code : `src/chat.rs`, vue : `src/ui/chat.rs`.

| Sens | `type` | Champs |
|---|---|---|
| → LYRA | `hello` | `client`, `protocol` (1), `language` |
| → LYRA | `message` | `id`, `text`, `attachments` [`{path}`] |
| → LYRA | `confirm` | `request`, `accept` |
| → LYRA | `choice` | `request`, `value` |
| → LYRA | `cancel`, `new_conversation` | — |
| → LYRA | `provider` | `value` |
| ← LYRA | `ready` | `protocol`, `provider`, `providers`, `fs` |
| ← LYRA | `turn_start` / `turn_end` | `id` (+ `text` complet en fin) |
| ← LYRA | `delta` | `text` (Markdown, au fil de l'eau) |
| ← LYRA | `thinking` / `progress` | `active` / `phase`, `fraction` |
| ← LYRA | `tool` | `id`, `name`, `summary`, `status` (`running`, `done`, `error`), `result` |
| ← LYRA | `confirm_request` | `id`, `command`, `reason`, `risk` (`low`, `high`) |
| ← LYRA | `choice_request` | `id`, `kind`, `prompt`, `options` [`{label, value, preview}`] |
| ← LYRA | `error` | `message`, `fatal` |

Une confirmation n'est **jamais** acceptée par défaut : elle attend le clic.
Pour essayer sans LYRA : `HYPRDESK_CHAT_ENGINE="hyprdesk chat-mock"` dans
l'environnement du démon (faux moteur : texte en flux, un outil, une
confirmation si le message parle de « gaps », un choix s'il parle de « couleur »).

## 8. Partager un setup

`hyprdesk export [fichier] [--theme]` et `hyprdesk import
<archive> [--theme] [--dry-run] [--screens] [--trust-code]`, ou le paquet **Partage**, qui
propose deux portées : **tout le setup**, ou **le thème seul**.

- **L'archive** (tout le setup) contient tout ce que tiennent hyprdesk et
  Hyprland (MLG-203), avec un `manifest.json` :
  - `hyprdesk.lua`, `settings.lua`, les plugins tiers, « Thèmes personnels »
    (`hyprdesk/themes/`), les calibrations d'écran (`hyprdesk/calibration/`) ;
  - `hypr/` : `hyprland.lua`, chacun de ses `require` locaux, suivis de
    proche en proche dans le texte sans rien exécuter (`binds.lua`,
    `inputs.lua`, `monitors.lua`, `autostart.lua`, les fichiers générés,
    les vôtres), et les fichiers du dossier qu'ils citent
    (`~/.config/hypr/scripts/…`) ;
  - `state/layout.toml` : positions des icônes, mode du bureau de chaque
    workspace ;
  - les **images** des fonds d'écran (`wallpapers/`) et les autres fichiers
    cités par chemin dans les réglages (`files/` : icônes, image du
    verrouillage, thème d'icônes SmartUI…).

  Les services d'IA et leurs clés, les mots de passe, l'appairage des
  lumières et les réglages du système (son, réseau, connexion) n'y sont pas.
- **À l'import** :
  - la configuration importée est vérifiée avant tout changement : la
    vérification (`--dry-run`, bouton **Vérifier**) compile le Lua sans
    jamais l'exécuter ;
  - le Lua de l'archive n'est lu que dans un bac à sable (ni fichiers, ni
    commandes) ; le thème seul n'emporte ni code, ni commande, et ne dépose
    que des images ;
  - tout le setup recopie `hyprdesk.lua`, les réglages (raccourcis et
    widgets lancent des commandes), les plugins, les fichiers cités et la
    configuration de Hyprland (raccourcis, démarrage, scripts), qui agiront
    ensuite avec vos droits : l'import l'annonce et demande votre accord
    (`--trust-code`, ou la case du paquet **Partage**) ;
  - la configuration de Hyprland est posée d'un bloc et vérifiée par
    Hyprland (rendue telle quelle sur erreur) ; `monitors.lua` seulement avec
    `--screens` (case « Appliquer aussi la disposition des écrans ») ;
  - les chemins du dossier personnel d'origine sont réécrits vers le vôtre ;
  - l'état (positions des icônes, modes de bureau) remplace le vôtre ;
  - les services d'IA de l'archive sont ignorés : les vôtres restent ;
  - la configuration en place est sauvegardée dans `hyprdesk/backups/` ;
  - les fonds sont copiés dans `~/.local/share/hyprdesk/wallpapers/<archive>/`,
    et leurs chemins réécrits ;
  - les plugins, thèmes, calibrations et fichiers cités déjà présents sont
    gardés (rien n'est écrasé).

### Le thème seul

Un **thème** (`theme.rs`) réunit ce qui se voit : nom, couleurs (texte,
surfaces, accent, fond sans image), fonds d'écran, effet de chaque endroit
(opacité du fond et flou Hyprland de la barre, des menus, du lanceur, des
réglages ; opacité des widgets), mode du bureau et voile du verre, voile,
flou et image du verrouillage, transitions, police et taille, thème
d'icônes, modules du thème (cibles et options).

- **Export** (`--theme`, ou « Thème seul ») : le thème **effectif** (réglages
  et `hyprdesk.lua` confondus), écrit dans un `settings.lua` qui ne contient
  que lui, avec les images de ses fonds ; `manifest.json` porte
  `kind = "theme"` et un résumé (`theme` : nom, couleurs).
- **Import** : seul le thème change ; barre, raccourcis, widgets, plugins et
  écrans restent en place. Une archive de thème s'importe toujours ainsi ;
  le thème d'une archive complète aussi, sur demande (`--theme`). Un fond
  qui n'est ni dans l'archive ni présent sur la machine est écarté.
- **Thèmes personnels** : des archives de thème rangées dans `hyprdesk/themes/`
  (paquet Thème : « Enregistrer dans les thèmes personnels », un clic pour appliquer).
  Les thèmes livrés (`theme::PRESETS`) changent couleurs et effets, pas les
  fonds.

### Scènes multi-écrans

Une **scène** est une image pensée pour toute la disposition des écrans.

- **Découpe automatique** (`span.rs`) : `hd.wallpaper({ path = …, span = true })`
  (ou « Étaler sur tous les écrans », ou `wallpaper.span on`). Le canevas
  englobe les écrans tels que Hyprland les place (positions et tailles
  logiques) ; l'image le couvre, centrée, et chaque écran en montre sa part.
  Une disposition en L, empilée ou décalée reste continue ; les zones du
  canevas sans écran ne se voient pas. Un diaporama s'étale de même.
- **Résolution** : choisir une image trop petite pour les écrans visés (ou
  pour tout le canevas si elle est étalée) affiche un avertissement, non
  bloquant : facteur d'agrandissement et taille conseillée, en pixels
  physiques (échelle de Hyprland comprise).
- **Thème tiré d'une scène** (`theme::create`, `hyprdesk theme new`, ou
  « Créer depuis une image » dans le paquet Thème) : couleurs extraites de
  l'image (surfaces dans la teinte des ombres, accent dans la teinte vive
  dominante), scène étalée, surfaces translucides et floutées ; rangé dans
  Thèmes personnels. La source peut être une image, ou un **pack** (dossier ou
  `.zip`) dont le `manifest.json` désigne la scène maîtresse (`master`) et
  son nom (`theme`) : les découpes figées du pack sont ignorées, la découpe
  se fait selon les écrans réels.
- **Verrouillage** : il montre la scène entière (même image que le bureau),
  sauf image propre (`lock_image`). La découpe par écran au verrouillage
  viendra quand l'écran de verrouillage saura quelle sortie porte chaque
  surface.
- `hyprdesk wallpaper split <image> [dossier] [--scale N]` écrit la part de
  chaque écran (`<écran>.png`), pour un autre outil ou pour vérifier.

## 9. Langue de l'interface (i18n)

hyprdesk parle français (langue source) ou anglais :
`hd.config({ language = "auto" | "fr" | "en" })`, Réglages → Bureau → Langue, ou
`hyprdesk config set language en`. `auto` suit `LC_ALL`, `LC_MESSAGES` puis `LANG`
(français si la langue est le français, anglais sinon). Une langue choisie vaut
aussi pour les dates ; `auto` laisse les dates suivre `LC_TIME`.

**Le texte français est la clé** (à la manière de gettext) : le catalogue
`locales/en.toml`, intégré au binaire, associe chaque texte français à sa
traduction. Un texte absent s'affiche en français : rien ne casse.

- **Vues (Rust)** : `text` vient de `crate::i18n` (et non d'iced) dans les vues ;
  il traduit tout texte présent au catalogue, littéral ou calculé. Les autres
  libellés passent par `crate::i18n::tr("…")` (`radio`, `.label`, `text_input`,
  `placeholder`, champs `label: …`) ; un texte à trous s'écrit
  `crate::tr!("Écran {mon}", mon = m)`. Les constantes (`INFO`, `TABS`, widgets
  intégrés) sont traduites à l'affichage.
- **Ligne de commande** : messages en `tr!`, aides traduites ligne à ligne
  (`i18n::tr_lines`, colonnes comprises).
- **Plugins Lua** : `hd.t("texte")` traduit, `hd.lang()` rend `"fr"` ou `"en"`
  pour un plugin qui a ses propres textes.
- **Restent en français** : journaux, fichiers générés (`settings.lua`,
  `monitors.lua`), contexte transmis à LYRA.
- **Vérification** : `i18n::tests::catalogue_complet` (textes marqués dans
  `src/` et `assets/`), `registres_traduits` (paquets, onglets, widgets),
  `aide_traduite` et `aide_config_traduite`. Pour compléter le catalogue :
  `HYPRDESK_I18N_TODO=manque.toml HYPRDESK_I18N_TODO_DIR=dossier cargo test i18n`
  écrit les entrées manquantes, à traduire puis ajouter à `locales/en.toml`.
