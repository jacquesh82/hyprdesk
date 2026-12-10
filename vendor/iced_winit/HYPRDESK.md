# iced_winit 0.14.1 — copie complétée par hyprdesk

Correction : surface reconfigurée après un `Timeout` de présentation
(`src/lib.rs`, MLG-588). L'original ne reconfigure la surface que sur
`Outdated` ou `Lost` ; sur `Timeout`, il journalise et redemande un dessin
de toutes les fenêtres sur la même chaîne d'échange. Au réveil d'une mise
en veille (pilote NVIDIA, erreur `semsurf` du noyau), cette chaîne ne rend
plus d'image : chaque dessin attendait une seconde pour rien, et toutes les
fenêtres du processus (HyprTerm, serveur unique) restaient figées. Le
`Timeout` suit désormais le chemin d'`Outdated` : nouvelle configuration,
donc nouvelle chaîne d'échange, puis nouveau dessin de cette seule fenêtre.

## Origine

- Archive de départ : `iced_winit-0.14.1.crate`, https://static.crates.io/crates/iced_winit/iced_winit-0.14.1.crate
- Empreinte (sha256) de l'archive : `7589888c8e951899cc688247a69933bb7a0511f0b4b2e122ac3fcd5dacb37f72` (la somme que crates.io publie pour cette version)
- Dépôt amont : https://github.com/iced-rs/iced, commit `38237dd294da3256c2ac4d3f8288fc73956c91e0` (`.cargo_vcs_info.json` de l'archive).
- Modifications de hyprdesk : `patches/hyprdesk.patch` (diff de l'archive à cette copie). `scripts/verifier-vendor.sh` retélécharge l'archive, vérifie l'empreinte, applique le correctif et compare à la copie ; la CI le lance (MLG-151). Après une modification voulue : `scripts/verifier-vendor.sh --regenerer`, puis la décrire ci-dessus.
- Veille : suivre les versions publiées de `iced_winit` sur crates.io (et les avis RustSec, qui ne couvrent plus cette copie) ; à chaque nouvelle version d'iced, vérifier si l'amont reconfigure enfin la surface après un `Timeout`, sinon repartir de l'archive et réappliquer le correctif.

## Licence

- Code d'origine : MIT © Héctor Ramón, contributeurs d'iced — texte dans `LICENSE` (l'archive n'en porte pas) ;
- Modifications hyprdesk : décrites ci-dessus ;
- Redistribution sous MIT.
