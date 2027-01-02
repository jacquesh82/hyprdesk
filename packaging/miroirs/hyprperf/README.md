# KPerf

A system monitor and task manager for Linux, written in Rust with iced, that
also manages **cgroups**, with or without systemd.

![Performance: CPU curve, speed, load, temperature, one curve per core; memory, disks, network and GPU on the left](screenshots/performance.png)

- **Performance**: processor (per core, frequency, temperature, pressure),
  memory and swap, every disk and network interface, graphics card (NVIDIA,
  AMD, Intel), with 60-second curves and the last 24 hours when the history
  is kept. When the machine stalls, the health badge or the Pressure curve
  opens *What is causing pressure?*: applications and processes ranked on
  the resource being waited for (memory counts RAM plus swap), each with
  *End* or *Kill*; the session and the desktop are protected
  (`hyprperf --pressure` opens it directly).
- **Processes**: by application (one entry per window, with its child
  processes, *Go to window* under Hyprland and Kinesis), as a list or as a tree; end,
  stop, resume, change priority; details (executable, folder, age, open
  files, environment).
- **Groups**: your cgroups (slices and scopes), their CPU weight and
  quota, memory floor and ceiling, task limit; freeze, thaw, stop. *Keep
  after restart* writes a persistent drop-in; otherwise a change lasts until
  the next login.
- **Rules**: run a program in a group (`hyprperf run <group> -- <command>`),
  and program → group rules applied by hyprdesk's launcher.
- **Without systemd** (OpenRC…): KPerf manages cgroups v2 itself. It needs
  elogind, polkit and `hyprdesk-helper` (hyprdesk package), which gives your
  session its own cgroup; without them, Groups and Rules say what is missing.
- **Suggestions**: groups proposed from what is running (builds, browsers,
  virtual machines…), checked before anything is created.
- **One window**: opening KPerf again raises the open window on the tab
  asked for.

![Processes: list sorted by CPU, with user, memory, disk, priority and systemd group of each process](screenshots/processes.png)

![Groups: the cgroup tree of the session with CPU, memory, tasks and limits, and a new group from a preset](screenshots/groups.png)

![Rules: one scope per application, program → group rules, and what the hyprdesk daemon does on its own](screenshots/rules.png)

KPerf is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for [Hyprland](https://hyprland.org) and for
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), where
`SUPER + ALT + Delete` opens it and its daemon adds a foreground boost, runaway warnings, a memory guard for the desktop and
the 24-hour history. It also runs on its own, in any Linux session.

The others of the family: [KFiles](https://github.com/jacquesh82/kfiles) · [KTerm](https://github.com/jacquesh82/kterm) · [KNotes](https://github.com/jacquesh82/knotes) · [KCalc](https://github.com/jacquesh82/kcalc) · [KDisk](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/miroirs/hyprdisk) · [KStore](https://github.com/jacquesh82/hyprdesk/tree/main/kapps/kstore) · [HyprIndex](https://github.com/jacquesh82/hyprindex).

> **This repository is a mirror.** KPerf is developed in the hyprdesk
> repository (`kapps/kperf`), which is the source of truth. Every
> push to hyprdesk's `main` that touches KPerf is synced here by
> `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

Packages for Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`) and Arch
Linux (`.pkg.tar.zst`) come with each
[hyprdesk release](https://github.com/jacquesh82/hyprdesk/releases/latest): take the one named
`hyprperf`; it does not need the desktop.
This page follows the latest code, so a release may lack its newest features.

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-perfmon
bash packaging/hyprperf/install.sh        # ~/.local: binary, hyprperf link, menu entry, icon
```

`bash packaging/hyprperf/uninstall.sh` removes it.

## Use

```sh
hyprperf                                  # the window
hyprperf --tab groupes                    # performances, processus, groupes, regles
hyprperf --sort ram                       # cpu, ram, disk, gpu
hyprperf snapshot                         # the machine and what runs on it, as text
hyprperf propose                          # suggested groups, nothing created
hyprperf run compilation -- cargo build   # run a command in a group
```

Settings live in `~/.config/hyprperf/config.json`, the history in
`~/.local/state/hyprperf/historique.jsonl`. The interface follows
`HYPRDESK_LANG` (`fr` or `en`), or the system language.

## License

GPL-3.0-or-later. The Mindlog font is under the SIL Open Font License
(`assets/fonts/mindlog/OFL.txt`).
