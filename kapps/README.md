# KApps

The applications of hyprdesk and `kinesis_desktop` that are programs of their
own. All but KGreeter run without the desktop; crates they share with it live in [`crates/`](../crates).

| Folder | Application | Command | Crate | Page |
| --- | --- | --- | --- | --- |
| [`kfiles`](kfiles) | **KFiles**, the file manager | `hyprfiles` | `hyprdesk-scout` | [README](../packaging/miroirs/hyprfiles/README.md), [repository](https://github.com/jacquesh82/kfiles) |
| [`kterm`](kterm) | **KTerm**, the terminal | `hyprterm` | `hyprdesk-term` | [README](../packaging/miroirs/hyprterm/README.md), [repository](https://github.com/jacquesh82/kterm) |
| [`kperf`](kperf) | **KPerf**, the system monitor | `hyprperf` | `hyprdesk-perfmon` | [README](../packaging/miroirs/hyprperf/README.md), [repository](https://github.com/jacquesh82/kperf) |
| [`kstore`](kstore) | **KStore**, the software center | `hyprstore` | `hyprdesk-store` | [README](kstore/README.md) |
| [`knotes`](knotes) | **KNotes**, the text editor | `hyprnote` | `hyprdesk-note` | [README](../packaging/miroirs/hyprnote/README.md), [repository](https://github.com/jacquesh82/knotes) |
| [`kcalc`](kcalc) | **KCalc**, the calculator | `hyprcalc` | `hyprdesk-calc` | [README](../packaging/miroirs/hyprcalc/README.md), [repository](https://github.com/jacquesh82/kcalc) |
| [`kdisk`](kdisk) | **KDisk**, the disk usage analyzer | `hyprdisk` | `hyprdesk-disk` | [README](../packaging/miroirs/hyprdisk/README.md), [repository](https://github.com/jacquesh82/kdisk) |
| [`kchat`](kchat) | **KChat**, the window of LYRA, the AI assistant | `hyprpanel-chat` | `hyprpanel-chat` | [README](kchat/README.md) |
| [`kgreeter`](kgreeter) | **KGreeter**, the login screen (greetd) | `kgreeter` | `kgreeter` | [README](kgreeter/README.md) |

KGreeter comes with the desktop, not in a package of its own: the desktop sets
it up (Settings → Login screen), and the screen itself is in the desktop's
library (`src/greeter_ui.rs`), which it shares themes, fonts and PAM with.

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
