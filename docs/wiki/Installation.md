## Requirements

| Requirement     | Details                                                                        |
| --------------- | ------------------------------------------------------------------------------ |
| System          | Linux on x86_64 or aarch64, systemd or OpenRC with elogind, and `sudo` access |
| Compositor      | Kinesis, installed with the desktop; or Hyprland 0.57+, installed beforehand   |
| Graphics        | a Vulkan or GL driver                                                          |
| Package manager | pacman (Arch), apt (Debian/Ubuntu), dnf (Fedora), or zypper (openSUSE)         |
| Build           | Rust 1.99+ and ~4 GiB free, only to build the repository or LYRA and myMFA     |

See [Compatibility](Compatibility) for what is tested and what is known.

## The installer

Run it from a terminal, in a graphical session or a console. It checks your
system and shows the selected options before making changes.

```bash
git clone https://github.com/jacquesh82/hyprdesk
cd hyprdesk
./scripts/install.sh
```

`scripts/install.sh` downloads the latest release package, verifies it,
installs it with your package manager and sets up the rest. Under Wayland
the setup assistant is a hyprdesk window; outside Wayland, or with
`--no-gui`, it asks the same questions in the terminal. Nothing is installed
before you confirm, and administrator steps go through your polkit agent.

The assistant first asks for the compositor (`--compositor kinesis|hyprland`):

- **Kinesis** (the default): the `kinesis_desktop` package brings the
  compositor and the desktop together, and needs nothing else.
- **Hyprland**: the `hyprdesk` package, on your own Hyprland, 0.57 or newer,
  installed first.

`kinesis_desktop` joins the releases with 0.6.0; until then,
`./scripts/install_nightly_build.sh` builds it. Then comes how to install the
desktop:

- **Full install** (the default with Kinesis on a first install): the Kinesis
  login screen (greetd) and its session entries. It replaces your login
  manager, which comes back if you switch modes or uninstall.
- **In the current session** (the default on Hyprland): your login manager and
  session stay. Kinesis starts from `hyprland.lua`; with the Kinesis
  compositor, a “kinesis_desktop” session is added to the list.

What the computer is missing, prerequisites and optional programs, is listed
right after the compositor is chosen, before anything changes.

In both modes, the file dialog, default apps and portals follow hyprdesk.
Run the installer again with `--mode full|session` to switch; choosing
the current session gives back your previous login manager. The assistant
then asks for your language, keyboard and integrations. By default it
installs the desktop with its six applications, each one its own checkbox
(`--no-hyprterm`, `--no-apps`…); LYRA and myMFA stay off until you pick them.

On first launch, a visual wizard walks through screens, keyboard, theme, bar
and default apps. Every installer option is in the
[user guide](User-Guide#installation-in-detail).

To build the repository as it stands instead of the release, use
`./scripts/install_nightly_build.sh`.

## Release packages

| Distribution              | @VERSION@ package |
| ------------------------- | ------------- |
| Debian, Ubuntu (amd64)    | [hyprdesk_@VERSION@-1_amd64.deb](https://github.com/jacquesh82/hyprdesk/releases/download/@TAG@/hyprdesk_@VERSION@-1_amd64.deb) |
| Fedora, openSUSE (x86_64) | [hyprdesk-@VERSION@-1.x86_64.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/@TAG@/hyprdesk-@VERSION@-1.x86_64.rpm) |
| Arch Linux (x86_64)       | [hyprdesk-@VERSION@-1-x86_64.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/@TAG@/hyprdesk-@VERSION@-1-x86_64.pkg.tar.zst) |

From 0.5.2 on, the `hyprdesk` package holds the desktop alone, and each
application has a package of its own on the
[release page](https://github.com/jacquesh82/hyprdesk/releases/tag/@TAG@):
`hyprfiles`, `hyprterm`, `hyprperf`, `hyprstore`, `hyprnote` and `hyprcalc`.
They install without the desktop too.

**Gentoo** (OpenRC or systemd) and **NixOS** unstable have their own recipes,
which install the same release:
[`packaging/gentoo`](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/gentoo) and
[`packaging/nix`](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/nix).

Each release also carries `SHA256SUMS`, its Sigstore signature
(`SHA256SUMS.sigstore.json`) and a CycloneDX bill of materials
(`hyprdesk.cdx.json`); the installer checks the signature before installing.
On Arch, [`packaging/arch/PKGBUILD`](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/packaging/arch/PKGBUILD)
builds the release tag with `makepkg -si`. hyprdesk is not on the AUR yet.

### What gets installed

Each package puts its binaries in `/usr/bin` (a build of the repository goes
to `~/.local/bin`):

| Binary | Role |
| --- | --- |
| `hyprdesk` | The daemon that draws the desktop, and every command |
| `hyprdesk-lock` | The lock screen |
| `hyprdesk-greeter` | The login screen (greetd) |
| `hyprdesk-polkit` | The polkit agent |
| `hyprdesk-theme-engine` | The theme engine |
| `hyprdesk-portal` | The freedesktop portal backend |
| `hyprdesk-index` | The file index behind `:f` |
| `hyprdesk-screensaver` | The screen saver |
| `hyprdesk-helper` | Administrator steps, through polkit |
| `kinesis-scout` (`hyprfiles`) | HyprFiles, the file manager (package `hyprfiles`) |
| `kinesis-term` (`hyprterm`) | HyprTerm, the terminal (package `hyprterm`) |
| `kinesis-perfmon` (`hyprperf`) | HyprPerf, the system monitor (package `hyprperf`) |
| `kinesis-store` (`hyprstore`) | HyprStore, the software center (package `hyprstore`) |
| `kinesis-note` (`hyprnote`) | HyprNote, the notepad (package `hyprnote`) |
| `kinesis-calc` (`hyprcalc`) | HyprCalc, the calculator (package `hyprcalc`) |

### Optional programs

A missing program only turns off its own feature. The installer and
`update.sh` offer what is missing (`--optional-deps ask|all|none`), and
`hyprdesk doctor` reports it.

| Program     | Feature                        | Arch                | Debian, Ubuntu     | Fedora             | openSUSE        |
| ----------- | ------------------------------ | ------------------- | ------------------ | ------------------ | --------------- |
| `restic`    | Backup                         | `restic`            | `restic`           | `restic`           | `restic`        |
| `tesseract` | Live Text (OCR)                | `tesseract`         | `tesseract-ocr`    | `tesseract`        | `tesseract-ocr` |
| `soffice`   | Quick Look of office documents | `libreoffice-fresh` | `libreoffice-core` | `libreoffice-core` | `libreoffice`   |

The full list is [`packaging/dependances.tsv`](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/packaging/dependances.tsv).

## Components on their own

Some parts run without the hyprdesk desktop. Each has an `install.sh` and an
`uninstall.sh` in `packaging/<component>/`, and stops if a package already
provides it.

| Component | Folder | Notes |
| --- | --- | --- |
| HyprFiles | [`packaging/hyprfiles/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/hyprfiles) | `makepkg -si` on Arch, or `install.sh` after `cargo build --release --locked -p hyprdesk-scout` |
| HyprTerm | [`packaging/hyprterm/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/hyprterm) | Same, with `-p hyprdesk-term` |
| Lock screen | [`packaging/lock/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/lock) | Default colours and wallpaper; prints the `hl.bind` and `hypridle` lines to add |
| Login screen | [`packaging/greeter/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/greeter) | greetd, PAM, and the switch at next boot (`--no-enable` skips it) |
| Polkit agent | [`packaging/polkit/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/polkit) | Its own user service |
| Theme engine | [`packaging/theme-engine/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/theme-engine) | A command line, no Lua, no iced |
| Portal | [`packaging/portal/`](https://github.com/jacquesh82/hyprdesk/tree/@TAG@/packaging/portal) | Every dialog at the default theme; only Wallpaper needs the desktop |

HyprFiles, HyprTerm, HyprPerf, HyprNote, HyprCalc and HyprIndex also have their
own repositories with their packaging: [kinesis-scout](https://github.com/jacquesh82/kinesis-scout),
[kinesis-term](https://github.com/jacquesh82/kinesis-term),
[kinesis-perfmon](https://github.com/jacquesh82/kinesis-perfmon),
[kinesis-note](https://github.com/jacquesh82/kinesis-note),
[kinesis-calc](https://github.com/jacquesh82/kinesis-calc),
[hyprindex](https://github.com/jacquesh82/hyprindex).

## Update and uninstall

```bash
./scripts/update.sh                # review and apply updates (--check, --yes)
./scripts/uninstall.sh --dry-run   # see what would change, touch nothing
./scripts/uninstall.sh             # summary, confirmation, then uninstall
./scripts/uninstall.sh --restore   # put everything back exactly as before hyprdesk
```

`update.sh` follows published releases. What uninstalling restores is in the
[user guide](User-Guide#uninstalling-and-restoring).

## First shortcuts

| Shortcut              | Action                                                            |
| --------------------- | ----------------------------------------------------------------- |
| `SUPER + D`           | Next mode: hidden → dock → full desktop → hidden                  |
| `SUPER + SHIFT + D`   | Open Settings                                                     |
| `SUPER + R`           | Launcher: `:f` files, `:r` settings, `:clip` clipboard history    |
| `SUPER + E`           | HyprFiles                                                         |
| `SUPER + Return`      | The terminal chosen in Settings → Applications                    |
| `SUPER + SHIFT + L`   | LYRA, the AI assistant                                            |
| `Space`               | Quick Look on the selected file                                   |
| `SUPER + Tab`         | Switch windows                                                    |
| `CTRL + Up`           | Workspaces overview                                               |
| `SUPER + L`           | Lock the session                                                  |
| `SUPER + Escape`      | Emergency exit                                                    |

hyprdesk keeps the shortcuts already in `hyprland.lua` and only adds missing
essentials on free combinations. **Settings → Shortcuts** and
`hyprdesk keys` list every active binding with its source line. The full
table is in the [user guide](User-Guide#shortcuts-and-bindslua).
