# iced_layershell 0.19.1 — copie complétée par hyprdesk

Ajout : événements iced du glisser-déposer de fichiers, à partir de ceux
ajoutés à layershellev (voir vendor/layershellev/HYPRDESK.md).

- entrée : position, puis un `window::Event::FileHovered` par fichier de l'offre (chemin vide si elle n'en porte pas ou si la liste n'est pas encore lue ; redits quand elle arrive) ;
- sortie sans dépôt : `window::Event::CursorLeft`, puis `FilesHoveredLeft` ;
- mouvement : `CursorMoved` ; sortie : `FilesHoveredLeft` ;
- dépôt : position, puis un `window::Event::FileDropped(chemin)` par fichier, puis `FilesHoveredLeft` (même sans fichier : aucune cible ne reste allumée).

`reexport::set_dnd_portal` (layershellev) : crochet du portail de transfert,
pour les fichiers lâchés par une application Flatpak (MLG-643).

Fichiers touchés : `src/event.rs`, `src/conversion.rs`, `src/multi_window.rs`.

Ajout : lecture du presse-papiers par `wl-paste` (`src/clipboard.rs`). Le
data device ajouté à layershellev pour le glisser-déposer reçoit la
sélection à la place de celui de smithay-clipboard (Hyprland n'en sert
qu'un par client) : sans ce détour, Ctrl+V ne collait rien dans les champs
texte. Repli sur smithay-clipboard si `wl-paste` manque ou échoue ; rien
quand le presse-papiers est désactivé (`disable_clipboard`).

Ajout : `renderer_information()` (`src/lib.rs`), le moteur obtenu à la
création du compositeur (`src/multi_window.rs`). `ICED_BACKEND` dit quoi
essayer, wgpu retombe sur tiny-skia sans le dire : Réglages → Performance
affiche ainsi le moteur qui tourne vraiment. `set_backend()` donne la liste
des moteurs à essayer sans passer par `ICED_BACKEND`, dont hériteraient les
sous-processus du démon.

Ajout : `damage` (`src/lib.rs`, `src/multi_window.rs`). L'original redessine
et présente toutes les surfaces après chaque lot de messages ; l'application
peut déclarer, message par message, les surfaces qu'il touche
(`damage::all/only/none`). Un lot dont un message n'a rien déclaré redessine
tout, comme l'original (MLG-131).

Ajout : écriture du presse-papiers par `wl-copy`, et smithay-clipboard relié
seulement si wl-clipboard manque (`src/clipboard.rs`). Son fil tournait sa
propre boucle sur la connexion Wayland partagée, réveillé par chaque événement
des surfaces (≈ 44 fois/s au repos, MLG-136).

Ajout : `title` et `app_id` dans `IcedXdgWindowSettings`
(`src/actions.rs`), transmis aux fenêtres xdg de layershellev (voir
vendor/layershellev/HYPRDESK.md). L'original imposait un titre vide et ne
dérivait plus `Copy` faute de chaînes (MLG-164).

Ajout : `parent_handle` et `modal` dans `IcedXdgWindowSettings`, transmis à
layershellev (parent xdg-foreign, modalité xdg-dialog : dialogues du portail
rattachés à l'application, MLG-434).

Correction : surface reconfigurée après un échec de présentation
(`src/multi_window.rs`, MLG-588), comme l'écran de verrouillage
(vendor/iced_sessionlock, MLG-175). L'original se contentait de journaliser
`Lost`, `Outdated`, `Timeout` ou `Other`. Au réveil d'une mise en veille
(pilote NVIDIA), chaque dessin de chaque surface attendait alors une seconde
avant d'échouer en `Timeout`, pour toujours : le démon ne traitait plus rien,
lanceur et raccourcis muets. La taille mémorisée est désormais oubliée et un
nouveau dessin demandé : la surface est reconfigurée au dessin suivant.
Si les échecs se suivent, `WindowState::present_failed` (vendor/layershellev)
espace les essais et dit quand reconfigurer (MLG-630).

Ajout : `watch`, module d'iced_graphics (vendor/iced_graphics), autour des
appels au compositeur graphique (`src/multi_window.rs`,
`src/multi_window/window_manager.rs`, MLG-687). wgpu attend sans limite la fin
des travaux de la carte avant de configurer ou de détruire une surface ; si le
pilote en a perdu un (réveil d'une veille, NVIDIA), la boucle ne revient
jamais. Chaque appel au compositeur graphique est compté : un autre fil voit
par `watch::running_call()` qu'un même appel dure, et l'application décide
(hyprdesk : `src/gel.rs`, relance du démon).

## Redessin après le chargement d'une image (MLG-596)

`run_action` ignorait `window::Action::RedrawAll` et `RelayoutAll`. Le
moteur wgpu d'iced 0.14 charge pourtant les images dans un fil à part et
envoie justement ces actions quand l'image est prête : elle n'apparaissait
qu'au prochain événement de la surface (dans le dialogue Ouvrir, l'aperçu
d'une image attendait que la souris quitte la ligne). `RedrawAll` demande
désormais un dessin de toutes les surfaces ; `RelayoutAll` reconstruit
leurs interfaces puis les redessine, comme `Action::Reload`.

## Origine

- Archive de départ : `iced_layershell-0.19.1.crate`, https://static.crates.io/crates/iced_layershell/iced_layershell-0.19.1.crate
- Empreinte (sha256) de l'archive : `51b59e8af02bf4c51db2ee5d130293e6e1e5ac4ae9f74a1e57990a19221aa0d5` (la somme que crates.io publie pour cette version)
- Dépôt amont : https://github.com/waycrate/exwlshelleventloop ; l'archive ne porte pas de `.cargo_vcs_info.json`, le commit amont exact n'est donc pas connu : l'archive vérifiée fait référence.
- Modifications de hyprdesk : `patches/hyprdesk.patch` (diff de l'archive à cette copie). `scripts/verifier-vendor.sh` retélécharge l'archive, vérifie l'empreinte, applique le correctif et compare à la copie ; la CI le lance (MLG-151). Après une modification voulue : `scripts/verifier-vendor.sh --regenerer`, puis la décrire ci-dessus.
- Veille : suivre les versions publiées de `iced_layershell` sur crates.io (et les avis RustSec, qui ne couvrent plus cette copie) ; à chaque nouvelle version, repartir de l'archive et réappliquer le correctif.

## Licence

- Code d'origine : MIT © waycrate/exwlshelleventloop — texte dans `LICENSE` ;
- Modifications hyprdesk : décrites ci-dessus ;
- Redistribution sous MIT.

Correction : une opération de widget (focus au clavier, défilement) demande
un nouveau dessin (`src/multi_window.rs`, MLG-806). L'original l'applique sans
rien redessiner : quand elle arrivait après le dessin demandé par son message,
l'anneau de focus restait à l'ancienne place jusqu'à l'événement suivant.
