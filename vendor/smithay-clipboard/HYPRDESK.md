# smithay-clipboard 0.7.3 — copie complétée par hyprdesk

Ajout : réception de fichiers glissés (`src/dnd.rs`, MLG-562). Dans une
application iced, le presse-papiers crée le premier `wl_data_device` du
client dès l'ouverture de la première fenêtre ; Hyprland n'envoie les
événements de glisser-déposer qu'à ce premier périphérique
(`dataDeviceForClient`), et l'original les ignorait. Ni HyprFiles ni HyprTerm
ne pouvaient donc recevoir de fichiers.

- `dnd::set_dnd_hook` : un crochet par processus. Sans crochet, rien ne
  change (aucune offre acceptée).
- Avec un crochet, une offre qui propose l'un des types de `dnd::ACCEPTED`
  (`text/uri-list`, `application/x-kde4-urilist`, `text/x-moz-url`, texte)
  est acceptée à l'entrée, le premier de la liste choisi (copie,
  déplacement ou « demander », copie de préférence ; MLG-599) ;
  `DndEvent::{Enter, Motion, Leave, Drop}` portent le pointeur `wl_surface*`
  survolé et la position, `Enter` aussi les types offerts, le type choisi et
  les actions de la source. Hyprland donne le centre de la surface à
  l'entrée : la position juste vient avec le premier mouvement.
- Au dépôt, « demander » est résolu en copie (`finish` l'exige), le type
  choisi est demandé par un tube et lu dans un fil à part (la source peut
  être le même processus, servie par un autre fil), puis l'offre est
  terminée (`finish`) et `DndEvent::Drop` émis avec le type, les octets lus
  et l'action.

À reporter lors d'une mise à jour (ou à proposer en amont :
Smithay/smithay-clipboard).

## Origine

- Archive de départ : `smithay-clipboard-0.7.3.crate`, https://static.crates.io/crates/smithay-clipboard/smithay-clipboard-0.7.3.crate
- Empreinte (sha256) de l'archive : `71704c03f739f7745053bde45fa203a46c58d25bc5c4efba1d9a60e9dba81226` (la somme que crates.io publie pour cette version, aussi dans Cargo.lock)
- Dépôt amont : https://github.com/Smithay/smithay-clipboard, commit `26c2f53f15f6bdc4f41a442d0ae2c2d63bbc617c` (`.cargo_vcs_info.json` de l'archive).
- Modifications de hyprdesk : `patches/hyprdesk.patch` (diff de l'archive à cette copie). `scripts/verifier-vendor.sh` retélécharge l'archive, vérifie l'empreinte, applique le correctif et compare à la copie ; la CI le lance (MLG-151). Après une modification voulue : `scripts/verifier-vendor.sh --regenerer`, puis la décrire ci-dessus.
- Veille : suivre les versions publiées de `smithay-clipboard` sur crates.io (et les avis RustSec, qui ne couvrent plus cette copie) ; à chaque nouvelle version, repartir de l'archive et réappliquer le correctif.

## Licence

- Code d'origine : MIT © 2018 Lucas Timmins & Victor Berger (Smithay) — texte dans `LICENSE` ;
- Modifications hyprdesk : décrites ci-dessus ;
- Redistribution sous MIT.
