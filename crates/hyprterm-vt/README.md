# hyprterm-vt

Moteur de terminal de HyprTerm : portage en Rust du cœur de
[kitty](https://sw.kovidgoyal.net/kitty/), sans entrée-sortie ni interface.

| Module | Source kitty | État |
|---|---|---|
| `parser` | `kitty/vt-parser.c` | porté (MLG-448) |
| `charsets`, `charset_tables` | `kitty/charsets.c` | porté (MLG-448) |
| `utf8` | `kitty/charsets.c`, `kitty/simd-string.c` (décodeur scalaire) | porté (MLG-448) |
| `keys`, `keys_fkeys` | `kitty/key_encoding.c`, `glfw/glfw3.h` | porté (MLG-448) |
| écran, lignes, historique | `kitty/screen.c`, `line*.c`, `history.c` | MLG-449 |
| protocole graphique | `kitty/graphics.c` | MLG-455 |

Référence : kitty au commit `8769fd7` (2026-11-29). Les tests de
`kitty_tests/parser.py` et `kitty_tests/keys.py` sont traduits dans `tests/`.

## Licence

kitty est distribué sous GPLv3, sans clause « ou ultérieure » : cette crate
est donc en `GPL-3.0-only`. Chaque fichier porté garde la mention
« Copyright (C) Kovid Goyal <kovid at kovidgoyal.net> ».

## Écarts voulus

- Pas de fil de lecture ni de verrou : l'appelant passe les octets à
  `Parser::feed`, coupés n'importe où.
- Les charges utiles des protocoles pas encore portés (OSC 66, 72, 2254,
  APC G) sont transmises brutes au `Handler`.
- `convert_kp_key_to_normal_key` traite tous les chiffres du pavé numérique
  (kitty n'écrit que `KP_0` et `KP_9`).
