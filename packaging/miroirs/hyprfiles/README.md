# HyprFiles

A file manager for Linux, written in Rust with [iced](https://iced.rs):
Wayland or X11, WGPU with a software fallback. Tabs, Quick Look, tags,
removable drives, network places through plugins, the desktop theme.

![HyprFiles showing a Pictures folder with thumbnails, favorites and devices in the sidebar](screenshots/pictures.png)

![Quick Look in HyprFiles: an office document converted by LibreOffice, a video thumbnail and the waveform of a sound, with duration and tags](screenshots/quick-look.png)

HyprFiles is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
complete desktop environment for Hyprland built on the
[freedesktop.org](https://www.freedesktop.org) standards. It also runs on
its own, in any Linux session. When
hyprdesk is there, HyprFiles follows its theme live and `SUPER + E` opens it.

> **This repository is a mirror.** HyprFiles is developed in the hyprdesk
> repository (`crates/hyprdesk-scout`), which is the source of truth. Every
> push to hyprdesk's `main` that touches HyprFiles is synced here by
> `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## freedesktop.org standards

HyprFiles follows the freedesktop.org specifications, so it shares its state
with the rest of the desktop instead of keeping its own:

- the **Trash** specification (`Trash/files` and `.trashinfo`), the same
  trash as every other file manager;
- the **XDG base and user directories** (`user-dirs.dirs`) for its places,
  and the **icon themes**;
- drives mounted and ejected through **UDisks2**, passwords of network
  places kept in the **Secret Service**;
- `org.freedesktop.FileManager1` answered, so **Show in folder** from any app
  opens HyprFiles;
- **Undo / Redo** (Ctrl+Z, Ctrl+Shift+Z): moves, renames, copies, the
  Trash and tags, with nothing ever deleted by an undo;
- **Recent** files shared with GTK and Qt/KDE applications, and recorded
  when files are opened or chosen;
- **search by path**: type `prod/lora/models/` to jump to that folder,
  wherever it is;
- the **file chooser** of the hyprdesk portal: `hyprfiles choose` reads a
  request (JSON, one line) on standard input, opens a HyprFiles window with
  a name field, filters, the application's options and Cancel/Open (or
  Save), and writes the answer on standard output; any portal backend can
  use it the same way;
- a **desktop entry** and **AppStream** metainfo
  (`io.github.jacquesh82.HyprFiles`); `--default` makes it the
  `inode/directory` handler in `mimeapps.list`.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/jacquesh82/kinesis-scout/main/install.sh | bash
```

It installs the latest release under `~/.local` (or builds from source when
there is none for your machine). Add `-s -- --default` after `bash` to make
HyprFiles open your folders; `-s -- --uninstall` removes it again.

From a release by hand: download `hyprfiles-<version>-x86_64-linux.tar.gz` and copy
its `usr/` tree under `/usr` or `~/.local`.

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-scout
bash packaging/hyprfiles/install.sh            # ~/.local/bin/hyprfiles
bash packaging/hyprfiles/install.sh --default  # also the default folder handler
```

Arch Linux:

```sh
cd packaging/hyprfiles && makepkg -si
```

Documentation: [docs/hyprfiles/README.md](docs/hyprfiles/README.md) (in
French), architecture, design system, performance, security.

## License

GPL-3.0-or-later. The Mindlog font is under the SIL Open Font License 1.1.
