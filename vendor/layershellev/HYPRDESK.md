# layershellev 0.19.1 — copie complétée par hyprdesk

Ajout : glisser-déposer de fichiers vers les surfaces (`src/dnd.rs`).

- `wl_data_device_manager` lié après le siège (facultatif) ;
- `DispatchMessage::{DndEnter, DndMotion, DndLeave, DndDrop}` (`src/events.rs`) ;
- dès l'entrée, la liste `text/uri-list` est lue auprès de la source dans un fil à part (3 s au plus par lecture), pour ne pas figer la boucle : attendue 30 ms à l'entrée et portée par `DndEnter { paths }`, sinon redite par un second `DndEnter` au premier mouvement qui la trouve lue ; resservie au dépôt. Wayland crée une offre par surface survolée : une lecture par surface.
- liste KDE (`application/x-kde4-urilist`) et déplacement acceptés, lecture bornée en taille et en durée, attente du dépôt ramenée à 1 s ; `set_dnd_portal` pose un crochet qui échange la clé du portail d'une application Flatpak contre de vrais chemins, quand ceux de la liste ne s'ouvrent pas ici (MLG-643) ;
- `leave` reçu après `drop` (wlroots l'envoie) n'émet pas de `DndLeave` : la surface est déjà servie.

À reporter lors d'une mise à jour (ou à proposer en amont : waycrate/exwlshelleventloop).

Ajout : titre et `app_id` des fenêtres xdg (`NewXdgWindowSettings` dans `src/events.rs`,
appliqués dans `src/lib.rs`). L'original laissait l'`app_id` vide : les règles de
Hyprland ne pouvaient pas reconnaître la fenêtre d'aperçu du Panorama
(app_id `hyprdesk-panorama-preview`, flottante et centrée, MLG-164).

Ajout : dialogues rattachés et modaux (MLG-434). `NewXdgWindowSettings` porte
`parent_handle` (handle xdg-foreign v2 que l'application a exporté, le
`wayland:<handle>` d'un portail) et `modal`. `src/lib.rs` lie, s'ils sont
annoncés, `zxdg_importer_v2` et `xdg_wm_dialog_v1` ; à la création de la
fenêtre, `import_toplevel(handle).set_parent_of(surface)` et
`get_xdg_dialog(toplevel).set_modal()`, objets gardés avec le toplevel
(`DialogLinks`) et détruits avant lui. Sans ces protocoles, la fenêtre s'ouvre
sans parent ni modalité. Les dialogues du portail de hyprdesk (cartes du
dialogue de fichiers, Wallpaper, Background) deviennent ainsi de vraies
fenêtres, déplaçables par Hyprland.

Ajout : rappel de trame perdu (`FRAME_STALL` dans `src/lib.rs`). Une surface
attend le rappel `wl_surface.frame` avant de redessiner ; Hyprland ne répond pas
toujours à un rappel demandé pendant que l'écran est éteint (DPMS) ou la session
verrouillée, et la surface restait alors figée pour de bon (barre arrêtée sur
l'heure du déverrouillage, Panorama qui ne montre plus rien de ce qu'on touche).
Un rappel sans réponse depuis une seconde est tenu pour perdu : la surface
redessine, et en redemande un.

Ajout : écran éteint et échecs répétés (`src/power.rs`, MLG-630). Écran éteint
(DPMS), Hyprland ne rend plus les tampons : `FRAME_STALL` faisait dessiner quand
même, la présentation échouait, la chaîne d'échange était refaite (MLG-588) et
l'ancienne gardait sa mémoire, environ 5 Mo/s jusqu'à l'arrêt du démon.
`wlr-output-power-management` (facultatif) dit quels écrans sont éteints : leurs
surfaces attendent, puis sont redessinées dès le rallumage. Pour toute autre
panne, `WindowState::present_failed` espace les essais (0, 2, 4… 30 s) et ne fait
refaire la chaîne d'échange qu'aux échecs 1, 2, 4, 8… depuis le dernier rappel
de trame.

## Origine

- Archive de départ : `layershellev-0.19.1.crate`, https://static.crates.io/crates/layershellev/layershellev-0.19.1.crate
- Empreinte (sha256) de l'archive : `69fbd3ced50d91a5a118e3e00f49c72040ea6b48b78b159a3936104fc2632925` (la somme que crates.io publie pour cette version)
- Dépôt amont : https://github.com/waycrate/exwlshelleventloop ; l'archive ne porte pas de `.cargo_vcs_info.json`, le commit amont exact n'est donc pas connu : l'archive vérifiée fait référence.
- Modifications de hyprdesk : `patches/hyprdesk.patch` (diff de l'archive à cette copie). `scripts/verifier-vendor.sh` retélécharge l'archive, vérifie l'empreinte, applique le correctif et compare à la copie ; la CI le lance (MLG-151). Après une modification voulue : `scripts/verifier-vendor.sh --regenerer`, puis la décrire ci-dessus.
- Veille : suivre les versions publiées de `layershellev` sur crates.io (et les avis RustSec, qui ne couvrent plus cette copie) ; à chaque nouvelle version, repartir de l'archive et réappliquer le correctif.

## Licence

- Code d'origine : MIT © waycrate/exwlshelleventloop — texte dans `LICENSE` ;
- Modifications hyprdesk : décrites ci-dessus ;
- Redistribution sous MIT.
