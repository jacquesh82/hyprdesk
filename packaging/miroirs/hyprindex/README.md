# HyprIndex

A file name index daemon for Linux, written in Rust: answers "where is that
file?" from the first letter, across your home and your mounted drives
(ext4, btrfs, xfs, NTFS, FAT…), the way `plocate` does, but kept fresh live.

- **Trigram index** of every name, built by a parallel walk of each volume
  (it never crosses mount points), with `.gitignore` respected and build
  caches skipped (`.git`, `node_modules`, `target`, `.cache`…).
- **Live**: inotify watches the volumes it can, within a cap that leaves
  half of `fs.inotify.max_user_watches` to the rest of your session; a
  periodic rescan covers the rest (6 h by default).
- **Small footprint**: the index survives restarts as a compressed snapshot
  in `~/.cache/hyprdesk/index/`, and leaves RAM after 10 idle minutes.
- **Bounded resource use** (`--resources`): `minimal` scans with one thread
  at nice 19, uses the disk only when it is idle, and pauses so the scan
  stays under about a quarter of a core; `low`, the default, uses half the
  cores (4 at most) at nice 10 and low disk priority; `normal` uses every
  thread at normal priority. Under systemd, the daemon's cgroup also gets a
  kernel-enforced CPU limit: a quarter of a core for `minimal`, as many cores
  as scan threads for `low`.
- **One daemon per session**, on a private unix socket (JSON lines).

HyprIndex is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for [Hyprland](https://hyprland.org) and for
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), where it serves the
launcher's `:f` search, KFiles and the file chooser. It also runs on its own, in any Linux session.

The others of the family: [KFiles](https://github.com/jacquesh82/kfiles) · [KTerm](https://github.com/jacquesh82/kterm) · [KNotes](https://github.com/jacquesh82/knotes) · [KCalc](https://github.com/jacquesh82/kcalc) · [KDisk](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/miroirs/hyprdisk) · [KPerf](https://github.com/jacquesh82/kperf) · [KStore](https://github.com/jacquesh82/hyprdesk/tree/main/kapps/kstore).

> **This repository is a mirror.** HyprIndex is developed in the hyprdesk
> repository (`crates/hyprdesk-index`), which is the source of truth. Every
> push to hyprdesk's `main` that touches HyprIndex is synced here by
> `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-index
install -Dm755 target/release/hyprdesk-index ~/.local/bin/hyprdesk-index
```

To index at login, start `hyprdesk-index` with your session. This works with
any init system. In a desktop that reads XDG autostart entries:

```sh
mkdir -p ~/.config/autostart
printf '[Desktop Entry]\nType=Application\nName=HyprIndex\nExec=%s\n' \
  "$HOME/.local/bin/hyprdesk-index" > ~/.config/autostart/hyprindex.desktop
```

In Hyprland, add `hl.exec_cmd("~/.local/bin/hyprdesk-index")` to the
`hyprland.start` handler of `hyprland.lua`.

With systemd, the user unit of this repository also restarts it if it stops:

```sh
install -Dm644 hyprindex.service ~/.config/systemd/user/hyprindex.service
systemctl --user daemon-reload && systemctl --user enable --now hyprindex
```

With hyprdesk, there is nothing to do: hyprdesk installs `hyprdesk-index`
and starts it with your `index.*` settings.

## Use

```sh
hyprdesk-index                                  # the daemon: home + mounted drives
hyprdesk-index --paths ~/Documents,/media/disk --resources minimal
hyprdesk-index query invoice 2026               # paths whose name matches
hyprdesk-index query --json --limit 50 .pdf     # JSON: path, name, size, mtime, fs
hyprdesk-index status                           # phase, files, volumes, watches, profile
hyprdesk-index rebuild                          # full rescan
hyprdesk-index stop                             # save the snapshot and exit
hyprdesk-index --help                           # every option
```

After 10 minutes without a query the daemon unloads the index from memory
(`status` then reports phase `decharge` with the last file count) and
reloads it from its snapshot on the next query. `query` waits for the index
to be ready, up to a minute, and never prints "no results" for a search it
could not run: if the index is still loading or being built for the first
time, it says so on stderr and exits with code 75 (`EX_TEMPFAIL`, try again
later). During a periodic rescan, the index in memory keeps being served.

Daemon options: `--paths a,b` (roots; default: home and mounted drives),
`--exclude name,name`, `--exclude-regex re,re`, `--exclude-ext iso,vdi`,
`--exclude-cat vidéos,archives` (categories by their French names: documents,
images, vidéos, programmes, audio, archives, autres), `--max-size MiB`, `--interval seconds`,
`--max-watches n`, `--resources minimal|low|normal`. `HYPRDESK_LOG` sets the
log level (`info` by default); messages follow `HYPRDESK_LANG` (`fr` or
`en`), or the system language.

## License

GPL-3.0-or-later.
