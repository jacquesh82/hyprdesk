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

Trace : durée d'un échec de présentation (`src/lib.rs`, MLG-612). Chaque
échec de `present` (`Timeout`, `Outdated`, `Lost`) est journalisé
(`log::warn!`) avec la fenêtre, l'erreur et le temps passé à attendre,
ramené à la centaine de ms inférieure. Le journal de HyprTerm
(`~/.local/state/hyprterm/hyprterm.log`) le garde, ce qui montre combien de
temps le fil est resté bloqué au réveil d'une veille.

Correction : le presse-papiers survit à la fenêtre qui l'a ouvert
(`src/clipboard.rs`, `src/lib.rs`, MLG-621). L'original refait la connexion
quand cette fenêtre se ferme ; or Hyprland n'envoie la sélection qu'au
changement de focus ou de contenu, et qu'au premier `wl_data_device` du
client : la fenêtre restante ne pouvait plus rien coller.
`Clipboard::reattach` garde la connexion et la rattache à une autre fenêtre
ouverte (toutes partagent le même affichage).

Ajout : le `xdg_toplevel` de chaque fenêtre (`src/platform.rs`, MLG-600).
iced ne donne d'une fenêtre que ses poignées `raw-window-handle`
(`wl_display`, `wl_surface`) ; or les protocoles qui lient une fenêtre à
une autre — `xdg-foreign` (`set_parent_of`), `xdg-dialog` (`set_modal`),
`xdg-toplevel-icon`, `xdg-toplevel-tag`… — prennent le `xdg_toplevel`, que
winit connaît (`WindowExtWayland::xdg_toplevel`, winit 0.30.13) sans qu'iced
le transmette. Le registre `iced_winit::platform::wayland` le retient à
l'ouverture de la fenêtre et l'oublie à sa fermeture ;
`iced_winit::platform::wayland::xdg_toplevel(window::Id)` le rend (pointeur
`wl_proxy`, valable tant que la fenêtre vit, à utiliser sur la connexion de
winit). HyprFiles s'en sert pour attacher son dialogue Ouvrir / Enregistrer
à la fenêtre de l'application, modal (`hyprdesk-dnd::dialog`).

Proposition amont (issue/PR à ouvrir sur iced-rs/iced) : la même fonction,
sous `#[cfg(all(feature = "wayland", unix))]`, ou mieux un
`window::run_with_xdg_toplevel(id, f)` dans `iced_runtime` sur le modèle de
`window::run` (qui donne déjà les poignées raw-window-handle) — ce qui
évite le registre global. Le correctif reste petit : deux appels dans
`src/lib.rs` (ouverture, fermeture) et `src/platform.rs`.

Correction : une carte muette ne fige plus la boucle (`src/lib.rs`,
`src/window.rs`, MLG-739). `Surface::configure` de wgpu attend sans limite la
fin des travaux de la carte. Après une veille (pilote NVIDIA), ces travaux
peuvent ne jamais finir : au premier changement de taille, le fil unique de
HyprTerm restait dans cet appel, avec toutes ses fenêtres, le clavier et la
commande à distance. La reprise de MLG-588 passait par le même appel. La
boucle demande maintenant `graphics::gpu::ready()` avant de configurer, créer
ou détruire une surface ; sans réponse, la fenêtre garde sa dernière image et
le dessin est retenté plus tard. Fenêtre fermée ou fin du programme pendant
ce temps : la surface est abandonnée, pas détruite. `window::Handle` ne tient
la fenêtre que par une référence faible, pour qu'une surface abandonnée ne la
garde pas ouverte.

Correction : surface perdue (`src/lib.rs`, MLG-739). Sur `Lost`, l'original
configurait la surface neuve avant de détruire l'ancienne : wgpu refusait
(« Invalid surface ») et le programme s'arrêtait, avec tous ses shells. La
surface neuve est créée sans configuration, l'ancienne détruite, puis la
configuration se fait au dessin suivant.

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
