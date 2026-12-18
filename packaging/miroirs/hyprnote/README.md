# HyprNote

A notepad for Linux, in plain text and Markdown, written in Rust with iced.
Your notes are ordinary `.md` and `.txt` files in an ordinary folder: no
database, no account, no format of its own.

![A Markdown note open side by side: the text on the left, its preview on the right, the list of notes in the sidebar](screenshots/split.png)

- **Just write**: a new note takes its file name from its first line, and
  saves itself a second after you stop typing. Give it a name and it keeps it.
- **Markdown or plain text**: one click turns a note from `.md` to `.txt` and
  back. Markdown gets colors as you type, a toolbar, lists that continue on
  Enter, and a preview (tables, checkboxes, code) alone or side by side.
- **Find anything**: search every note at once, without caring about case or
  accents (`ete` finds `Été`), or inside the open note.
- **Nothing lost**: files are replaced atomically. If a note changed on disk
  while you were editing it (a sync tool, another editor), HyprNote asks
  instead of overwriting. Deleting a note moves it to the trash.
- **Any text file**: open one from your file manager or the terminal. Outside
  the notes folder, nothing is written until you press `Ctrl + S`. JSON, YAML,
  XML, INI and TOML files get syntax colors and a monospace font. Line
  numbers and line wrapping are one click away.

![Search across notes: each result shows the line that matches](screenshots/search.png)

HyprNote is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for Hyprland, and takes its colors when hyprdesk is there. It also runs
on its own, in any Linux Wayland or X11 session.

> **This repository is a mirror.** HyprNote is developed in the hyprdesk
> repository (`crates/hyprdesk-note`), which is the source of truth, and synced here
> by `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-note
bash packaging/hyprnote/install.sh        # ~/.local: binary, hyprnote link, menu entry, icon
```

`bash packaging/hyprnote/uninstall.sh` removes it.

## Use

```sh
hyprnote                     # the window, on the last note
hyprnote --new               # a new note
hyprnote todo.txt            # a file, created when you save it
hyprnote --folder ~/Work     # another notes folder, in its own window
```

| Shortcut | |
|---|---|
| `Ctrl + N` | New note |
| `Ctrl + S` | Save now |
| `Ctrl + F` / `Ctrl + Shift + F` | Find in the note / in every note |
| `Ctrl + Z` / `Ctrl + Shift + Z` | Undo / redo |
| `Ctrl + B`, `I`, `E`, `K` | Bold, italic, code, link |
| `Tab` / `Shift + Tab` | Indent / unindent |
| `Ctrl + +`, `-`, `0` | Text size |

Notes are in `Notes`, inside your Documents folder. To use another one, set
`"dossier"` to its full path in `~/.config/hyprnote/config.json`. The interface
follows `HYPRDESK_LANG` (`fr` or `en`), or the system language.

Files up to 4 MiB, in UTF-8. Anything else is refused rather than damaged.

## License

GPL-3.0-or-later. The Mindlog font is under the SIL Open Font License
(`assets/fonts/mindlog/OFL.txt`).
