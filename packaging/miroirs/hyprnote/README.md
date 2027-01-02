# KNotes

A text editor for Linux, for notes, Markdown and configuration files, written in
Rust with iced.
Your notes are ordinary `.md` and `.txt` files in an ordinary folder: no
database, no account, no format of its own.

![A Markdown note open side by side: the text on the left, its preview on the right, the list of notes in the sidebar](screenshots/split.png)

- **Just write**: a new note takes its file name from its first line, and
  saves itself a second after you stop typing. Give it a name and it keeps it.
- **Markdown or plain text**: one click turns a note from `.md` to `.txt` and
  back. Markdown gets colors as you type, a toolbar, lists that continue on
  Enter, and a preview (tables, checkboxes, code) alone or side by side.
- **Select and copy, even while reading**: drag across the preview to select
  its text, over headings, lists, tables and code. Hover a block to copy it, or
  a heading to copy its whole section, as Markdown; “Copy all” takes the
  document.
- **Outline**: the headings of the note in the side pane. Click one to go
  there; the section you are in stays marked. **Read** opens it by itself, and
  leaving Read brings back the panel you had.
- **Find anything**: search every note at once, without caring about case or
  accents (`ete` finds `Été`), or inside the open note.
- **Nothing lost**: files are replaced atomically. If a note changed on disk
  while you were editing it (a sync tool, another editor), KNotes asks
  instead of overwriting. Deleting a note moves it to the trash.
- **Any text file**: open one from your file manager or the terminal. Outside
  the notes folder, nothing is written until you press `Ctrl + S`. JSON, YAML,
  XML, INI and TOML files get syntax colors and a monospace font. Line
  numbers and line wrapping are one click away.
- **Files of any size**: gigabytes of logs open at once and can be edited, a few
  megabytes at a time.
- **Made for JSON and XML**: auto format re-indents a document or the selection
  without changing its content, and the right-click menu copies the JSON path or
  the XPath under the cursor.
- **Column selection**: `Alt` + drag selects a rectangle, then typing, pasting
  and deleting work on every line.
- **Ask LYRA**: a side panel to summarize, explain, proofread, translate or
  continue the open document (or its selection), or ask anything about it.
  Changes come back as suggestions, shown line by line: you apply them, one
  `Ctrl + Z` undoes them. Needs [LYRA](https://github.com/jacquesh82/hyprdesk)
  (KChat, the `hyprpanel-chat` command), or hyprdesk and the AI service you chose there.
- **Plugins**: Lua files in `~/.config/hyprnote/plugins`, on the `hn.*` API
  (read the document, a panel of their own, suggested changes, questions to
  the AI). Each one shows the permissions it asks for and waits until you turn
  it on; “Ask LYRA” is itself such a plugin. The “Plugins” tab opens the
  folder, with the API annotations for your editor.

![Search across notes: each result shows the line that matches](screenshots/search.png)

KNotes is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for [Hyprland](https://hyprland.org) and for
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), and takes its colors
when that desktop is there. It also runs on its own, in any Linux Wayland or X11
session.

The others of the family: [KFiles](https://github.com/jacquesh82/kfiles) · [KTerm](https://github.com/jacquesh82/kterm) · [KCalc](https://github.com/jacquesh82/kcalc) · [KDisk](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/miroirs/hyprdisk) · [KPerf](https://github.com/jacquesh82/kperf) · [KStore](https://github.com/jacquesh82/hyprdesk/tree/main/kapps/kstore) · [HyprIndex](https://github.com/jacquesh82/hyprindex).

> **This repository is a mirror.** KNotes is developed in the hyprdesk
> repository (`kapps/knotes`), which is the source of truth, and synced here
> by `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

Packages for Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`) and Arch
Linux (`.pkg.tar.zst`) come with each
[hyprdesk release](https://github.com/jacquesh82/hyprdesk/releases/latest): take the one named
`hyprnote`; it does not need the desktop.
This page follows the latest code, so a release may lack its newest features.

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
hyprnote --new-window        # one more window, on a new note
```

The **Outline** tab lists the headings of a Markdown note, in the editor and
in the preview alike.

In the preview, double-click selects a word, triple-click a paragraph, and
`Shift`-click extends the selection. What you select is copied as it reads;
copying a block, a section or the document gives the Markdown source, and a
code block gives its code alone. The same choices are in the right-click menu,
in the editor too.

The notes pane has a **Files** tab: a folder tree with KFiles' icons.
Click a file to open it in a tab; right-click to create, rename, move to the
trash or show it in KFiles. Drag files out to other applications, or drop
them on KNotes to open them. ←, →, ↑, ⌂ and ⟳ go back, forward, up, home
and reload.

The **Search** tab searches the files under the explorer's root with
KFiles' query language: `rapport ext:md`, `content:"to do" NOT path:old`,
`type:image size:>1mb`, `modified:last-week`… A `content:` search lists the
matching lines; click one to open the file there.

A file opened while a KNotes window is on the current workspace becomes a
tab in that window; on another workspace it gets its own window. Opening a
file that is already open brings its window and tab forward instead of
editing it twice.

| Shortcut | |
|---|---|
| `Ctrl + N` | New note |
| `Ctrl + T` / `Ctrl + W` | New tab / close tab |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Next / previous tab |
| `Ctrl + Shift + N` | New window |
| `Ctrl + Shift + E` | Show the file explorer |
| `Ctrl + Shift + H` | Search the files |
| `Alt + ←` / `Alt + →` / `Alt + ↑` | Explorer: back / forward / parent folder |
| `Ctrl + S` | Save now |
| `Ctrl + Shift + C` | Copy the whole document |
| `Ctrl + F` / `Ctrl + Shift + F` | Find in the note / in every note |
| `Ctrl + Z` / `Ctrl + Shift + Z` | Undo / redo |
| `Ctrl + Shift + I` | Auto format (JSON, XML) |
| `Alt` + drag, `Alt + Shift` + arrows | Column selection |
| `Ctrl + B`, `I`, `E`, `K` | Bold, italic, code, link |
| `Tab` / `Shift + Tab` | Indent / unindent |
| `Ctrl + +`, `-`, `0` | Text size |
| `Ctrl + Shift + L` | Summarize with LYRA |

Notes are in `Notes`, inside your Documents folder. To use another one, set
`"dossier"` to its full path in `~/.config/hyprnote/config.json`. The interface
follows `HYPRDESK_LANG` (`fr` or `en`), or the system language.

Files up to 4 MiB open in the editor, in UTF-8. Larger ones, even larger than
your memory, open in a reader: KNotes reads only the part on screen and
indexes lines in the background, so the start shows at once. Syntax colors,
line numbers and wrapping still apply; very long lines are shown in pieces.
`Ctrl + F` searches the whole file, `Ctrl + G` goes to a line, `Page Up/Down`
and `Ctrl + Home/End` move through it, and `Shift`-click then `Ctrl + C`
copies whole lines (up to 64 MiB). Binary files are refused rather than
shown garbled.

To change such a file, select lines and press **Edit** (with no selection, the
lines on screen): they go into the editor, up to 4 MiB at a time. **Done**
(`Esc`) gives them back, marked by an accent bar. Changes wait in memory over
the file on disk, with `Ctrl + Z` and `Ctrl + Shift + Z`; `Ctrl + S` writes a
new copy beside the file, after checking there is room for it, then swaps it
in. If the file changed on disk meanwhile, nothing is overwritten.

## License

GPL-3.0-or-later. The Mindlog font is under the SIL Open Font License
(`assets/fonts/mindlog/OFL.txt`).
