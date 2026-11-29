# HyprFiles

A file manager for Linux, written in Rust with [iced](https://iced.rs):
Wayland or X11, WGPU with a software fallback. Tabs, Quick Look, tags,
removable drives, network places through plugins, the desktop theme.

![HyprFiles showing a Pictures folder with thumbnails, favorites and devices in the sidebar](screenshots/pictures.png)

![Quick Look in HyprFiles: an office document converted by LibreOffice, a video thumbnail and the waveform of a sound, with duration and tags](screenshots/quick-look.png)

HyprFiles is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for Hyprland. It also runs on its own, in any Linux session. When
hyprdesk is there, HyprFiles follows its theme live and `SUPER + E` opens it.

> **This repository is a mirror.** HyprFiles is developed in the hyprdesk
> repository (`crates/hyprdesk-scout`), which is the source of truth. Every
> push to hyprdesk's `main` that touches HyprFiles is synced here by
> `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/jacquesh82/hyprfiles/main/install.sh | bash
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
