# hyprterm-vt

Moteur de terminal de HyprTerm : portage en Rust du cœur de
[kitty](https://sw.kovidgoyal.net/kitty/), sans entrée-sortie ni interface.

| Module | Source kitty | État |
|---|---|---|
| `parser` | `kitty/vt-parser.c` | porté (MLG-448) |
| `charsets`, `charset_tables` | `kitty/charsets.c` | porté (MLG-448) |
| `utf8` | `kitty/charsets.c`, `kitty/simd-string.c` (décodeur scalaire) | porté (MLG-448) |
| `keys`, `keys_fkeys` | `kitty/key_encoding.c`, `glfw/glfw3.h` | porté (MLG-448) |
| `cell`, `store` | `kitty/data-types.h`, `line.h`, `cursor.c` (SGR), `text-cache.c`, `style-table.c` | porté (MLG-449, étape 1) |
| `line`, `linebuf`, `history` | `kitty/line.c`, `line-buf.c`, `history.c` | porté (MLG-449, étape 1), sans réagencement |
| `screen` | `kitty/screen.c` : dessin, curseur, défilement, marges, modes, écran alternatif, réponses | porté (MLG-449, étape 2) |
| `resize`, `Screen::resize` | `screen_resize`, `rewrap.h` | porté (MLG-449, étape 3), d'après les tests |
| `colors`, liens, OSC 133, évènements | `kitty/colors.c`, gestionnaires de `kitty/window.py`, `screen.c` | porté (MLG-449, étape 4) |
| `multicell`, `ansi`, `Screen::text_blocks` | protocole de taille de texte (OSC 66) : `parse-multicell-command.h`, partie multicell de `screen.c`, `line.c` et `resize.c` | porté (MLG-455) |
| `graphics`, `Screen::image_placements` | `kitty/graphics.c`, `graphics.h`, `parse-graphics-command.h`, `png-reader.c`, partie graphique de `screen.c` | porté (MLG-455) |

Référence : kitty au commit `8769fd7` (2026-11-29). Les tests de
`kitty_tests/parser.py` et `kitty_tests/keys.py` sont traduits dans `tests/`,
ceux de `kitty_tests/graphics.py` dans `src/graphics/tests.rs`, ceux de
`kitty_tests/multicell.py` dans `src/screen/multicell_tests.rs`.

## Images

Le moteur décode les images et tient leurs placements ; il n'ouvre aucun
fichier de lui-même. L'appelant :

1. donne l'accès aux fichiers, s'il le veut, par
   `Screen::set_graphics_io(graphics::io::system())` (fichiers ordinaires hors
   de `/proc`, `/sys` et `/dev`, et mémoire partagée ; refusé sous Windows) ;
2. tient `Screen::cell_width` et `cell_height` à jour ;
3. à chaque rendu, dessine `Screen::image_placements(défilement)` dans
   l'ordre, avec les pixels de `Screen::image_pixels`, à relire quand la
   révision change ;
4. appelle `Screen::tick_animations` à l'heure que donne
   `Screen::next_animation_deadline`.

## Texte agrandi

Un OSC 66 dessine un caractère (ou plusieurs, réunis dans une largeur donnée)
dans un bloc de `échelle × largeur` colonnes sur `échelle` lignes. À chaque
rendu, l'appelant :

1. saute, dans le texte des lignes, les cellules où `Cell::is_sized_text` est
   vrai ;
2. dessine `Screen::text_blocks(défilement)` : le texte de chaque bloc à
   `TextBlock::scale` fois la taille de police, multiplié par
   `subscale_n / subscale_d` si la fraction est donnée (`n < d`), aligné selon
   `valign` et `halign` dans le bloc entier (`row`, `column`), et rogné aux
   cellules présentes (`rows`, `columns`).

`Screen::text_block_at` donne le bloc d'une cellule, pour le curseur ou la
souris. Un bloc peut être incomplet : coupé par un bord de l'écran ou de
l'historique, ou dessiné en partie par le programme.

## Licence

kitty est distribué sous GPLv3, sans clause « ou ultérieure » : cette crate
est donc en `GPL-3.0-only`. Chaque fichier porté garde la mention
« Copyright (C) Kovid Goyal <kovid at kovidgoyal.net> ».

## Écarts voulus

- Le réagencement (`resize.rs`) est réécrit d'après les tests de kitty
  (`test_resize`, `test_cursor_after_resize`,
  `test_scrollback_fill_after_resize`) ; l'écran alternatif est recopié sans
  réagencement.
- `line`, `linebuf` et `history` sont écrits en Rust idiomatique d'après
  les tests de kitty (`kitty_tests/datatypes.py`) plutôt que ligne à ligne :
  même encodage des cellules, des styles et des couleurs, mêmes opérations.
- Largeurs et graphèmes : crates `unicode-width` et `unicode-segmentation`
  (UAX 29) au lieu des tables générées de kitty (`char-props`) ; les
  indicateurs régionaux sont larges comme chez kitty.
- Une cellule pèse 20 octets (12 chez kitty, qui range les champs du
  protocole de taille de texte en bits).

- Pas de fil de lecture ni de verrou : l'appelant passe les octets à
  `Parser::feed`, coupés n'importe où.
- Les couleurs dynamiques (OSC 4, 10–19, 104–119) sont tenues par l'écran ;
  chez kitty, c'est le code Python de `window.py`.
- Les charges utiles des protocoles pas encore portés (OSC 72, 2254) sont
  transmises brutes au `Handler`.
- Images : pas de cache sur disque, tout reste en mémoire sous les mêmes
  quotas (320 Mio de pixels par grille, cinq fois plus pour les images
  d'animation), avec en plus un nombre borné d'images, de placements et
  d'images d'animation. Les images posées par U+10EEEE sont déduites des
  cellules à chaque rendu au lieu d'être retenues. Les formats indexés
  (`f=8`, `f=16`) sont refusés. Les profils ICC des PNG sont ignorés.
- Taille de texte : les largeurs et les graphèmes viennent aussi
  d'`unicode-width` et d'`unicode-segmentation` ; une marque d'espacement
  (SARA AM) n'élargit pas le caractère qui la précède. Après un
  redimensionnement, le curseur peut rester juste après la dernière colonne,
  où kitty le ramène sur elle.
- `convert_kp_key_to_normal_key` traite tous les chiffres du pavé numérique
  (kitty n'écrit que `KP_0` et `KP_9`).
