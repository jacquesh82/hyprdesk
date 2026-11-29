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
| protocole de taille de texte (OSC 66) | `parse-multicell-command.h`, `screen.c` | MLG-455, avec le protocole graphique |
| protocole graphique | `kitty/graphics.c` | MLG-455 |

Référence : kitty au commit `8769fd7` (2026-11-29). Les tests de
`kitty_tests/parser.py` et `kitty_tests/keys.py` sont traduits dans `tests/`.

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
- Les charges utiles des protocoles pas encore portés (OSC 66, 72, 2254,
  APC G) sont transmises brutes au `Handler`.
- `convert_kp_key_to_normal_key` traite tous les chiffres du pavé numérique
  (kitty n'écrit que `KP_0` et `KP_9`).
