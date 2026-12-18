[Version française](THEMES.fr.md)

# The theme engine

`hyprdesk-theme-engine` is a small dedicated binary that owns the theme. It
finds the theme packs, works out the full palette, writes each app's files,
reloads the apps, and reports what happened. Settings → Theme, the setup
wizard, `hyprdesk config set theme.*`, and LYRA all go through it: the
active pack is the reference, and the `theme.*` settings mirror it. A theme
set from the command line shows up in Settings, and the other way round.

## What follows the theme

| App | What the engine writes | When it shows |
| --- | --- | --- |
| Hyprland | A generated fragment: borders, gaps, rounding, blur, animations | At once (`hyprctl reload`); `--mode hot` previews without writing |
| hyprdesk, lock and login screens | Nothing: they read the published palette | At once |
| GTK 3 and 4 | Your base GTK theme recoloured to the pack, installed as `hyprdesk-<pack>` | At once in open GTK 3 apps, Brave and Firefox included |
| Qt | `qt6ct/colors/hyprdesk.conf`; pick it once in qt6ct | When the app restarts |
| kitty, hyprlock | An included file, a sourced fragment | At once, at the next lock |
| Fonts, icons, cursors, sounds | The GNOME settings and the hyprdesk keys | At once; cursors at the next session |
| Any other app | A file declared by the pack (`[targets.<name>]`) | Through a bounded reload: signal, socket, gsettings |

You choose which apps take the theme in **Settings → Theme modules**.
Uninstalling removes everything the engine wrote and puts your base GTK
theme back.

## Packs

Seven packs ship with hyprdesk: **Ardoise** (the default), **Clair**,
**Verre**, **Ambre**, **Encre**, **Forêt**, and **Contraste élevé**. A pack
is a folder with a `theme.toml` manifest and optional templates and
wallpapers. It sets semantic colours (background, surface, text, accent,
success, warning, danger…) for a dark and a light variant, the opacity and
blur of each hyprdesk surface, a few Hyprland options, and the fonts, icons,
cursors, and sounds. Missing colours are derived with readable contrast, and
a pack can inherit from another one.

```toml
[meta]
id = "sauge"
name = "Sauge"
version = "1.0.0"

[inherits]
themes = ["ardoise"]

[palette]
bg = "#18201b"
fg = "#eef3ee"
accent = "#8fbf9a"

[variant.light]
palette.bg = "#f3f6f2"
palette.fg = "#18201b"

[effects.bar]
opacity = 0.80
blur = true
```

Your packs go in `~/.local/share/hyprdesk/themes/<id>/` and win over the
system and bundled ones. With `hyprdesk-theme-engine watch` running, the
active theme follows each save.

**A pack never runs code.** Reloads are limited to a fixed list (signal,
kitty socket, gsettings, hyprctl), Hyprland options come from an allow-list
and fit on one line, and rendered files are checked line by line: no
`exec`, `source`, `bind`, or `env`. A `.hyprtheme` archive is size-bounded,
so a pack from someone else is safe to install. If an app fails to take the
theme, its files and settings roll back; the other apps keep the new one.

## Commands

```bash
hyprdesk-theme-engine list                        # packs, origin, active one
hyprdesk-theme-engine use verre --variant light   # switch theme
hyprdesk-theme-engine use foret --mode dry-run    # see what would change, write nothing
hyprdesk-theme-engine verify                      # check text and accent contrast
hyprdesk-theme-engine recolor --from ~/Images/sea.jpg   # build a pack from an image
hyprdesk-theme-engine install sauge.hyprtheme     # add a pack (archive or folder)
hyprdesk-theme-engine export sauge --out sauge.hyprtheme
hyprdesk-theme-engine palette --format css        # the palette as json, env, css, or hex
```

`HYPRDESK_THEME=clair:light` overrides the active theme for one command,
like `GTK_THEME`. `hyprdesk-theme-engine --help` lists every command, and
the [specification](THEME-ENGINE.md) (French) covers the manifest,
templates, and targets in full.

## Your own apps

After every theme change the engine publishes the resolved palette to
`~/.local/state/hyprdesk/theme-engine/palette.json`, with a revision number
that only moves when the colours do. Apps started from hyprdesk also get
`HYPRDESK_BG`, `HYPRDESK_FG`, `HYPRDESK_ACCENT`, and the other `HYPRDESK_*`
variables. A Rust app can follow the theme live with the
`hyprdesk-theme-client` crate, which needs neither the daemon nor iced.
[Integrating an app with the theme](THEME-CLIENT.md) (French) picks the
right channel for each kind of app.
