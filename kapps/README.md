# KApps

The stand-alone applications of hyprdesk and `kinesis_desktop`. Each one runs
without the desktop; crates they share with it live in [`crates/`](../crates).

| Folder | Application | Command | Crate |
| --- | --- | --- | --- |
| [`kfiles`](kfiles) | **KFiles**, the file manager | `hyprfiles` | `hyprdesk-scout` |
| [`kterm`](kterm) | **KTerm**, the terminal | `hyprterm` | `hyprdesk-term` |
| [`kperf`](kperf) | **KPerf**, the system monitor | `hyprperf` | `hyprdesk-perfmon` |
| [`kstore`](kstore) | **KStore**, the software center | `hyprstore` | `hyprdesk-store` |
| [`knotes`](knotes) | **KNotes**, the notepad | `hyprnote` | `hyprdesk-note` |
| [`kcalc`](kcalc) | **KCalc**, the calculator | `hyprcalc` | `hyprdesk-calc` |
| [`kdisk`](kdisk) | **KDisk**, the disk usage analyzer | `hyprdisk` | `hyprdesk-disk` |
| [`kchat`](kchat) | **KChat**, the window of LYRA, the AI assistant | `hyprpanel-chat` | `hyprpanel-chat` |

The names people see start with K; commands, packages, settings folders, and
crates keep their earlier names.

KChat is a workspace of its own, with its own `Cargo.lock`: its interface
(Slint) and model client would add more than 300 packages to the main one.
Build it from the repository root:

```bash
cargo build --release --locked --manifest-path kapps/kchat/Cargo.toml
```

`scripts/install.sh --lyra` builds and installs it, along with LYRA's tool
server (`hyprpanel`, from
[mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools)).
