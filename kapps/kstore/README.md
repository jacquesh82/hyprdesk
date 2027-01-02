# KStore

The software center of [hyprdesk](../../README.md) and `kinesis_desktop`, written
in Rust with iced. **This is a preview**: it shows software, it does not install
any yet.

- **Browse and search** the pacman repositories (Arch), with the descriptions and
  screenshots of AppStream.
- **Your machine, read without changing anything**: installed packages, sources,
  and a Diagnostics page on the system, the tools and the caches.
- **Coming later**: installing and updating, then Flatpak and AppImage in the same
  catalogue.

## Install

Packages for Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`) and Arch
Linux (`.pkg.tar.zst`) come with each
[hyprdesk release](https://github.com/jacquesh82/hyprdesk/releases/latest): take
the one named `hyprstore`. It does not need the desktop.

From source, at the root of this repository, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-store
bash packaging/hyprstore/install.sh        # ~/.local: binary, hyprstore link, menu entry, icon
```

`bash packaging/hyprstore/uninstall.sh` removes it.

## Use

```sh
hyprstore                          # the window
hyprstore --search vlc             # a search, already open
hyprstore --app org.videolan.VLC   # an application, by its AppStream identifier
hyprstore --page installees        # a page: applications, categories, installees…
hyprstore --diagnostics            # the system and its tools, as text
hyprstore --demo                   # with made-up data, to look around
```

KStore has no repository of its own: it is developed here, and
[issues](https://github.com/jacquesh82/hyprdesk/issues) go here too.

## License

GPL-3.0-or-later.
