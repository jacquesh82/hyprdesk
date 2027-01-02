# KFiles

A file manager for Linux, written in Rust with [iced](https://iced.rs):
Wayland or X11, WGPU with a software fallback.

- **Four views**: icons, list, columns and gallery, with zoom. Each folder
  remembers its view, its sort order and its icon size.
- **Quick Look**: Space shows images, PDFs, office documents, video, sound, web
  pages and 3D models (`.glb`) that you turn with the mouse.
- **Copies you control**: pause, resume or stop a copy, a move or an archive, with
  its speed and the time left. A folder moved to another disk is compared with the
  original before the original goes.
- **Search** by name, type, date, size or content, with the folder of each result
  in a Location column.
- **Get Info**: size and contents of a folder, access rights, Btrfs compression,
  backup.
- **Disks**: mount and eject, see what takes up space, and create, resize, format
  or delete partitions. What erases data asks you to type the volume's name.
- **Tabs, tags, encrypted archives, network places** through plugins, and the
  habits of hyprdesk, macOS or Windows 11 in one click.

![KFiles showing a Pictures folder with thumbnails, favorites and devices in the sidebar](screenshots/pictures.png)

![Quick Look in KFiles: an office document converted by LibreOffice, a video thumbnail and the waveform of a sound, with duration and tags](screenshots/quick-look.png)

KFiles is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
complete desktop environment for [Hyprland](https://hyprland.org) and
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), built on the
[freedesktop.org](https://www.freedesktop.org) standards. It also runs on
its own, in any Linux session. When
hyprdesk is there, KFiles follows its theme live and `SUPER + E` opens it.

The others of the family: [KTerm](https://github.com/jacquesh82/kterm) · [KNotes](https://github.com/jacquesh82/knotes) · [KCalc](https://github.com/jacquesh82/kcalc) · [KDisk](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/miroirs/hyprdisk) · [KPerf](https://github.com/jacquesh82/kperf) · [KStore](https://github.com/jacquesh82/hyprdesk/tree/main/kapps/kstore) · [HyprIndex](https://github.com/jacquesh82/hyprindex).

> **This repository is a mirror.** KFiles is developed in the hyprdesk
> repository (`kapps/kfiles`), which is the source of truth. Every
> push to hyprdesk's `main` that touches KFiles is synced here by
> `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## freedesktop.org standards

KFiles follows the freedesktop.org specifications, so it shares its state
with the rest of the desktop instead of keeping its own:

- the **Trash** specification (`Trash/files` and `.trashinfo`), the same
  trash as every other file manager;
- the **XDG base and user directories** (`user-dirs.dirs`) for its places,
  and the **icon themes**;
- drives mounted and ejected through **UDisks2**, passwords of network
  places kept in the **Secret Service**;
- `org.freedesktop.FileManager1` answered, so **Show in folder** from any app
  opens KFiles, whether it is running or not (without hyprdesk, turn it on with
  `hyprfiles --show-in-folder on`);
- **Undo / Redo** (Ctrl+Z, Ctrl+Shift+Z): moves, renames, copies, the
  Trash and tags, with nothing ever deleted by an undo;
- **Recent** files shared with GTK and Qt/KDE applications, and recorded
  when files are opened or chosen;
- **search by path**: type `prod/lora/models/` to jump to that folder,
  wherever it is;
- the **file chooser** of the hyprdesk portal: `hyprfiles choose` reads a
  request (JSON, one line) on standard input, opens a KFiles window with
  a name field, filters, the application's options and Cancel/Open (or
  Save), and writes the answer on standard output; any portal backend can
  use it the same way;
- a **desktop entry** and **AppStream** metainfo
  (`io.github.jacquesh82.HyprFiles`); `--default` makes it the
  `inode/directory` handler in `mimeapps.list`.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/jacquesh82/kfiles/main/install.sh | bash
```

It installs the latest release under `~/.local` (or builds from source when
there is none for your machine). Add `-s -- --default` after `bash` to make
KFiles open your folders; `-s -- --uninstall` removes it again.

That release is 0.1.0, older than what this page describes: to get all of it, add
`-s -- --from-source`.

Packages for Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`) and Arch
Linux (`.pkg.tar.zst`) come with each
[hyprdesk release](https://github.com/jacquesh82/hyprdesk/releases/latest): take the one named
`hyprfiles`; it does not need the desktop.
This page follows the latest code, so a release may lack its newest features.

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
