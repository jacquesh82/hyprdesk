# KDisk

A disk usage analyzer for Linux, written in Rust with iced: see what takes up
space, go into it, and send it to the trash.

![Home folder drawn as rings, next to its folders sorted by size](screenshots/rings.png)

- **Rings or map**: each folder in proportion to its size, several levels at
  once. Point to read a name and a size, click to go in.
- **No waiting between folders**: the whole tree is read once, by several
  threads, and kept in memory. Going into a folder, or back up, does not read
  the disk again.
- **By file type**: images, videos, sounds, documents, code, archives. Click a
  type to list its largest files.
- **Largest files**: every file of 1 MiB or more under the current folder,
  biggest first.
- **Space on disk, or file sizes**: sparse files and hard links are counted for
  what they really use. Other mounted volumes are left out of a scan.
- **To the trash, never deleted**: two clicks, and the figures follow. Your home
  folder, mount points and folders you cannot write to have no trash button.
- **Partitions and formatting**: the disk drawn to scale, to create, resize,
  rename, format or delete a partition, or erase a whole disk (GPT or MBR), in
  ext4, Btrfs, XFS, exFAT, FAT32 or NTFS depending on the tools installed. What
  erases data asks you to type the name of the volume, and the disk of the
  running system cannot be changed. UDisks2 does the work.
- **In the terminal too**: `hyprdisk --print ~/Downloads`.

![The same folder as a map, next to its largest files](screenshots/map.png)

KDisk is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for [Hyprland](https://hyprland.org) and for
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), and takes its colors
when that desktop is there. It also runs on its own, in any Linux Wayland or X11
session.

The others of the family: [KFiles](https://github.com/jacquesh82/kfiles) · [KTerm](https://github.com/jacquesh82/kterm) · [KNotes](https://github.com/jacquesh82/knotes) · [KCalc](https://github.com/jacquesh82/kcalc) · [KPerf](https://github.com/jacquesh82/kperf) · [KStore](https://github.com/jacquesh82/hyprdesk/tree/main/kapps/kstore) · [HyprIndex](https://github.com/jacquesh82/hyprindex).

> **This repository is a mirror.** KDisk is developed in the hyprdesk
> repository (`kapps/kdisk`), which is the source of truth, and synced here
> by `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

Packages for Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`) and Arch
Linux (`.pkg.tar.zst`) come with each
[hyprdesk release](https://github.com/jacquesh82/hyprdesk/releases/latest): take the one named
`hyprdisk`; it does not need the desktop. It joins the releases after
0.5.2; until then, build it from source.

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-disk
bash packaging/hyprdisk/install.sh        # ~/.local: binary, hyprdisk link, menu entry, icon
```

`bash packaging/hyprdisk/uninstall.sh` removes it.

## Use

```sh
hyprdisk                    # the window, on your home folder
hyprdisk /var               # on this folder
hyprdisk --print ~/Videos   # a summary in the terminal, no window
hyprdisk --json ~/Videos    # the same, for a script
hyprdisk --print --apparent # file sizes instead of space on disk
```

| Keys | |
|---|---|
| `F5`, `Ctrl+R` | Read the folder again |
| `Ctrl+L` | Type a path |
| `Alt+↑`, `Backspace` | Parent folder |
| `Esc` | Stop the scan, or cancel |

Folders you cannot read are skipped, and the total then says "at least". The
interface follows `HYPRDESK_LANG` (`fr` or `en`), or the system language. The
chosen chart and measure are kept in `~/.local/state/hyprdisk/etat.json`.

## License

GPL-3.0-or-later. The Mindlog font is under the SIL Open Font License
(`assets/fonts/mindlog/OFL.txt`).
