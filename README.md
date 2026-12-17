# hyprdesk

[Version française](README.fr.md)

[![Checks](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml/badge.svg)](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
![Hyprland 0.57+](https://img.shields.io/badge/Hyprland-0.57%2B-58e1ff)
![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-dea584)

**A complete desktop environment for [Hyprland](https://hyprland.org),
built on the freedesktop.org standards, that stays out of your way until
you call it.**

![hyprdesk desktop: HyprFiles showing a Pictures folder as thumbnails, HyprTerm with a colored git log, over the top bar, desktop icons, clock, calendar, and the dock](assets/screenshots/desktop.png)

hyprdesk turns Hyprland into a full desktop without giving up tiling. It
includes a bar, dock, launcher, desktop icons and widgets, notifications,
login and lock screens, and a settings drawer. It is all native Rust: a
daemon draws the desktop, and small dedicated binaries handle the lock
screen, the login screen, the polkit agent and the theme engine. You
configure it from the drawer or in Lua.

hyprdesk is now a real desktop, not a set of widgets on top of a
compositor: it follows the [freedesktop.org](https://www.freedesktop.org)
specifications and names itself as the session's desktop
(`XDG_CURRENT_DESKTOP=hyprdesk:Hyprland`). It serves the interfaces apps expect
from GNOME or KDE: the XDG portals (file dialog, screen sharing,
screenshots, printing, global shortcuts…), notifications, the system tray,
the polkit agent, the Secret Service, accessibility through AT-SPI, default
apps and autostart. GTK, Qt, Electron and Flatpak apps find their dialogs
and services in place, drawn by hyprdesk. See
[freedesktop, served by hyprdesk](#freedesktop-served-by-hyprdesk).

Your windows stay tiled. Press `SUPER + D` and the desktop comes up over
them; leave it and they go back where they were. hyprdesk also writes
Hyprland's configuration for you: shortcuts, keyboard, screens, layouts.
Hyprland checks every write, and any change can be rolled back.

[Highlights](#highlights) · [Installation](#installation) · [Quick start](#quick-start) · [Configuration](#configuration) · [Theme engine](#theme-engine) · [User guide](docs/GUIDE.md) · [Contributing](#contributing)

[![Login on the hyprdesk greetd screen over a looping video, SUPER + D through dock and full desktop, a file found with the :f search, LYRA fixing a duplicate shortcut after approval, SmartUI proposing new icons, a myMFA code filled into a form, then the closing card](assets/screenshots/hyprdesk-demo.gif)](assets/screenshots/hyprdesk-demo.mp4)

<sub>70-second film; click it for the video with sound.</sub>

**New in 0.5:** hyprdesk runs [without systemd](#with-or-without-systemd), on
OpenRC; two applications join it, [HyprNote and HyprCalc](#its-own-applications);
and windows can behave [the Windows 11 or the macOS way](#windows-your-way).
[Release notes](https://github.com/jacquesh82/hyprdesk/wiki/Release-Notes-0.5.1)

## Highlights

### A desktop on demand

`SUPER + D` cycles through three modes: hidden, dock only, and full desktop
with wallpaper, icons, and widgets. In full desktop mode your windows float
above it and return to their tiled layout when you leave. Each workspace
remembers its mode across sessions, and each screen follows the workspace it
shows. Wallpapers (images, slideshows, **looping videos**) are set per screen
or workspace, and a theme can be built from any image.

The bar follows macOS: menus on the left, the active window and workspaces
in the center, status icons, the control center and the clock on the right.
Widgets never overlap: when the screen changes size or the Settings drawer
opens, each one moves to the free spot nearest its anchor. A desktop icon's
name wraps onto two lines, and the selection covers all of it.

### Its own applications

hyprdesk comes with native applications that share its theme. Each one also
runs without hyprdesk and has its own repository.

| Application | What it does |
| --- | --- |
| **[HyprFiles](docs/hyprfiles/README.md)** ([repository](https://github.com/jacquesh82/hyprfiles)) | File manager: tabs, four views, thumbnails for images and videos, Quick Look, encrypted archives, and a hyprdesk, macOS, or Windows 11 behavior in one click |
| **[HyprTerm](docs/hyprterm/README.md)** ([repository](https://github.com/jacquesh82/hyprterm)) | Terminal with kitty's engine: profiles, split tabs, command palette, sandboxed Lua plugins, images, passwords from the keyring |
| **HyprPerf** ([repository](https://github.com/jacquesh82/hyprperf)) | System monitor that caps, freezes, or stops each application as a group |
| **HyprNote**, new in 0.5 ([repository](https://github.com/jacquesh82/hyprnote)) | Notepad for plain text and Markdown: live preview, search across notes, and notes that stay ordinary files |
| **HyprCalc**, new in 0.5 ([repository](https://github.com/jacquesh82/hyprcalc)) | Standard and scientific calculator with graphs of up to six functions, also usable from the terminal (`hyprcalc '2*(3+4)'`) |

| ![HyprNote: a Markdown note with its text on the left and its preview on the right, next to the list of notes](packaging/miroirs/hyprnote/screenshots/split.png) | ![HyprCalc in scientific mode: the keys and the history on the left, three functions drawn in different colors on the right](packaging/miroirs/hyprcalc/screenshots/scientific.png) |
| --- | --- |

### With or without systemd

hyprdesk also runs on **OpenRC** with elogind; it has been tried on Artix.
One startup line, `hyprdesk start`, works the same on every init system: it
restarts the desktop after a crash and keeps its log (`hyprdesk logs`).
Sleep and power off go through logind or elogind. The installer, the login
screen, backups, the GPU choice kept at boot, and HyprPerf's groups all work
there too, and `hyprdesk doctor` describes the host system.

### Hyprland, configured from Settings

Arrange monitors, set the keyboard and touchpad, edit shortcuts by pressing
the new combination, choose a layout per workspace, or split a screen into
zones (1×2 up to 3×3). You can also adjust animations, borders, window
rules, the rendering profile, and the GPU that renders each frame.
hyprdesk writes the files `hyprland.lua` loads (`binds.lua`, `inputs.lua`,
`monitors.lua`, `autostart.lua`…) and has Hyprland check each write. If
Hyprland reports a new error, the previous file comes back. Screen changes
revert after 12 seconds unless you keep them, and 30 days of configuration
snapshots let you go back to any point.

### One theme, every app

Pick a theme and Hyprland, hyprdesk, GTK 3 and 4 apps (Brave and Firefox
included), Qt apps, and kitty follow it live, down to fonts, icons,
cursors, and sounds. Seven packs ship with hyprdesk (Ardoise, Clair, Verre,
Ambre, Encre, Forêt, Contraste élevé), and any image can become a new one.
Packs are plain data, never code, so a `.hyprtheme` archive from someone
else is safe to install, and your own apps can follow the palette too. See
the [Theme engine](#theme-engine) chapter.

### Panorama: a second life for strip and touch screens

A very wide screen (2560×720, 1920×480…), touch or not, becomes a full
screen of pages you swipe through. It can show a media player, video and
music services, web radios, system graphs with a task manager, clocks, and
touch shortcuts. A YouTube module follows the views and pace of one channel.
Compositions are free (forest, telemetry, studio, cinematic) and the screen
splits into up to nine zones. No strip screen? Reserve a Panorama band on an ordinary monitor, or try it in a window with
`hyprdesk panorama preview`. A video playing in the Panorama keeps the
session awake, picture-in-picture included.

| ![Panorama on a 2560×720 strip split into three zones: media player, clock, and system cards](assets/screenshots/panorama-split.png) | ![Forest composition: CPU, memory, disk, and load graphs next to an analog clock](assets/screenshots/panorama-forest.png) |
| ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |

### LYRA, an assistant that knows your session

LYRA is optional. It explains a setting or fixes a shortcut conflict using
what hyprdesk knows about your session: monitors, workspaces, shortcuts,
apps. You approve every command it proposes, often with a live preview
first. It runs on your existing Claude Code, Codex, or Zcode subscription.
Say “Lyra” from the Panorama to ask by voice; recognition and speech run
offline. **SmartUI** redraws app icons in one consistent style.

### Every file, one keystroke away

`SUPER + E` opens [HyprFiles](docs/hyprfiles/README.md) (`hyprdesk files`).
The dock's loupe, `:f` in the launcher, or `hyprdesk find` searches an index
of your home and mounted volumes by name, path, or category, in
milliseconds; inotify keeps it fresh. The launcher also finds apps by
generic name, keywords, and command (“scout”, “files”…).

Press **Space** on a file for **Quick Look**, a real window you move with
`ALT + drag`. It shows images, PDFs, office documents (first pages through
LibreOffice), web pages as rendered (Firefox headless, network and
JavaScript off), and plays video and audio with a seek bar, volume, and
`K` to pause. On a folder, it charts what takes the space, by category and
subfolder. A loading indicator appears when a preview takes time.

Every app's **Open** and **Save** dialog is hyprdesk's: a real window
attached to the app, with type filters, a collapsible preview panel, Space
for Quick Look, and `CTRL + F` to search the index.

| ![Quick Look showing an HTML page rendered as in a browser, with its image and style sheet, and Source, Show in folder, Open With, and Open buttons](assets/screenshots/quick-look-web-page.png) | ![Quick Look playing a video, with a seek bar, elapsed time, and volume](assets/screenshots/quick-look-video.png) |
| --- | --- |
| ![Quick Look on a folder: a bar by file category (images, videos, documents, code) and its largest subfolders](assets/screenshots/quick-look-folder.png) | ![hyprdesk's Open dialog for Firefox: sidebar, file list filtered to images, preview panel, and Quick Look and Search buttons](assets/screenshots/file-dialog-open.png) |

### Windows, your way

In full desktop, pick how windows behave in **Settings → Windows → Style**:
Hyprland, **Windows 11**, or **macOS**. Each style sets the title bars and
their buttons, what brings a window to the front, and its keys. Snap a window
to a half, a quarter, or the whole screen with the arrow keys, or by dragging
its title bar to an edge. Tiled workspaces are never touched.

**Exposé** (`CTRL + Down`) lays the workspace's windows out as thumbnails.
**Hot corners** trigger an action, optionally only while a modifier is held.
The bar shows the **active app's menu**, and a **global menu** for apps that
export one (automatic when focus doesn't follow the mouse). **Emoji &
Symbols** opens with `SUPER + CTRL + Space`, and **Live Text**
(`CTRL + Print`) copies the text of any screen area (OCR).

| ![Exposé: the six windows of workspace 1 as thumbnails under the workspace row, with a filter by title or app](assets/screenshots/expose.png) | ![Emoji & Symbols: a search for “main” lists hand emoji, with skin tones for the selected one](assets/screenshots/emoji-symbols.png) |
| --- | --- |

### freedesktop, served by hyprdesk

Wherever hyprdesk can serve a freedesktop interface, it is the default, and
`hyprdesk doctor` shows who holds each one. Portal dialogs are real windows
attached to the app that asked, modal for it alone, and movable with
`ALT + drag`: files, **Open with**, permissions (camera, location…),
screenshots and color picker, **screen sharing** (pick a screen, window, or
area; an indicator sits in the bar while you share), **global shortcuts**
for apps, **printing** through CUPS, background apps, and wallpaper.
Notifications, the system tray, and the polkit agent are hyprdesk's too.

Beyond the portals, hyprdesk follows the specifications a desktop is
expected to follow. It names itself in `XDG_CURRENT_DESKTOP` (and repairs
the variable when a login manager sets another one), reads desktop entries,
icon themes, and the XDG base and user directories, keeps default apps in
`hyprdesk-mimeapps.list`, and starts what `~/.config/autostart` lists. It
serves the StatusNotifierItem tray with its menus, the Secret Service
(through myMFA), idle inhibition, and accessibility through AT-SPI, and it
drives media players through MPRIS. The file dialog lists recent files from
`recently-used.xbel`, and HyprFiles follows the Trash specification and
answers `org.freedesktop.FileManager1`, so **Show in folder** from any app
opens it.

| ![Print dialog for a PDF: printer, pages, copies, two-sided, orientation, paper size, color, and pages per sheet, with a preview of the sheet](assets/screenshots/print-dialog.png) | ![A browser asks to add a web app launcher: icon, editable name, address, and Cancel and Add buttons](assets/screenshots/add-launcher.png) |
| --- | --- |

### Also on board

**Backup** of your home with restic, to a disk or folder, with a bar module
and restore from Settings. **Permissions** granted to apps can be reviewed and revoked in Settings.

![Settings → Backup: last backup 12 minutes ago, Back up now and Browse backups buttons, an external disk as destination, and an hourly schedule](assets/screenshots/settings-backup.png)

### Login, lock, and keyring

hyprdesk offers an optional greetd login screen with a video background,
and a native lock screen with PAM and fingerprints that you enroll from
Settings. The lock screen and the login screen are small dedicated binaries,
so restarting or updating hyprdesk never takes them down. The optional
**myMFA** keyring adds passwords and 2FA codes (`:2fa`, `:mdp` in the
launcher), serves the Secret Service, and unlocks at login.

### Lua all the way

Settings save to `settings.lua`. For dotfiles, `hyprdesk.lua` takes
precedence and reloads on save, and a broken line is reported with its file
and line number. Widgets and bar modules are plain Lua files. About a dozen
plugins ship with hyprdesk: network, Bluetooth, battery, updates with
progress, captures, night light, GPU passthrough switch, and more.
Those not in the default bar can be added from Settings → Bar.

### Safe to try

Before touching anything, the installer records your original state.
`./scripts/uninstall.sh --restore` puts back every file, service, and
package as it was. Each Settings page has a **Defaults…** button, and
`hyprdesk export` packs your whole setup (hyprdesk, Hyprland, themes,
images) into one archive to import on another machine.

<details>
<summary>More screenshots</summary>

| Desktop and dock                                                                                                    | Settings and appearance                                                                                  |
| ------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| ![Monitor arrangement and display settings](assets/screenshots/screens.png)                                         | ![Widget settings with clock, calendar, and system stats on the desktop](assets/screenshots/widgets.png) |
| ![Launcher-only mode](assets/screenshots/mode-launcher.png)                                                         | ![Desktop settings](assets/screenshots/settings-desktop.png)                                             |
| ![Hidden desktop mode](assets/screenshots/mode-hidden.png)                                                          | ![Keyboard and mouse settings](assets/screenshots/settings-input.png)                                    |
| ![Bar settings](assets/screenshots/bar.png)                                                                         | ![Workspace layouts](assets/screenshots/layouts.png)                                                     |
| ![App launcher](assets/screenshots/launcher.png)                                                                    | ![Animation settings](assets/screenshots/settings-animations.png)                                        |
| ![Desktop icons](assets/screenshots/icons.png)                                                                      | ![Dock settings](assets/screenshots/settings-launcher.png)                                               |
| ![Wallpaper settings](assets/screenshots/wallpaper.png)                                                             | ![Theme settings](assets/screenshots/theme.png)                                                          |
| ![Desktop transitions and wallpaper crossfade](assets/screenshots/effects.png)                                      | ![About and system information](assets/screenshots/settings-about.png)                                   |
| ![Telemetry composition: flip clock, player, and circular gauges](assets/screenshots/panorama-telemetry.png)        | ![Studio composition: large clock and the player](assets/screenshots/panorama-studio.png)                |
| ![LYRA’s drawer showing a live preview and an approval prompt for a command](assets/screenshots/assistant-chat.png) | ![SmartUI icon generation settings](assets/screenshots/settings-smartui.png)                             |

</details>

## Installation

Run the installer from a terminal in your Hyprland session. It checks your
system and shows the selected options before making changes.

| Requirement     | Details                                                                        |
| --------------- | ------------------------------------------------------------------------------ |
| System          | Linux on x86_64 or aarch64, systemd or OpenRC with elogind, and `sudo` access   |
| Desktop         | Hyprland 0.57+ and a Vulkan or GL driver                                       |
| Package manager | pacman (Arch), apt (Debian/Ubuntu), dnf (Fedora), or zypper (openSUSE)         |
| Build           | Rust and ~4 GiB free, only to build the repository or LYRA and myMFA           |

```bash
git clone https://github.com/jacquesh82/hyprdesk
cd hyprdesk
./scripts/install.sh
```

`scripts/install.sh` downloads the
[latest release](https://github.com/jacquesh82/hyprdesk/releases/latest)
package, installs it with your package manager, and sets up the rest. To
build this repository as it stands, use `scripts/install_nightly_build.sh`
instead. The setup assistant first asks how to install hyprdesk:

- **Inside Hyprland** (the default on a first install): your Hyprland
  session and login manager stay, and hyprdesk starts from `hyprland.lua`.
- **Full desktop**: the hyprdesk login screen (greetd) and a “hyprdesk”
  session as well.

In both modes, the file dialog, default apps, and portals follow hyprdesk.
Run the installer again (`--mode full|hyprland`) to switch; going back to
*inside Hyprland* gives back your previous login manager. The assistant then
asks for your language, keyboard, and integrations. By default it installs
the desktop with HyprNote and HyprCalc (`--no-note-calc` leaves them out):
LYRA and myMFA stay off until you pick them.

Under Wayland the assistant is a hyprdesk window. On a first install, the
release package is downloaded and verified first to open it, and nothing is
installed before you confirm. Administrator steps go through your polkit
agent. Outside Wayland, or with `--no-gui`, the same questions are asked in
the terminal. On first launch, a visual wizard walks through screens,
keyboard, theme, bar, and default apps.

### Packages

| Distribution              | 0.5.1 release package                                                                                                                       |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Debian, Ubuntu (amd64)    | [hyprdesk_0.5.1-1_amd64.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.5.1/hyprdesk_0.5.1-1_amd64.deb)                   |
| Fedora, openSUSE (x86_64) | [hyprdesk-0.5.1-1.x86_64.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.5.1/hyprdesk-0.5.1-1.x86_64.rpm)                 |
| Arch Linux (x86_64)       | [hyprdesk-0.5.1-1-x86_64.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.5.1/hyprdesk-0.5.1-1-x86_64.pkg.tar.zst) |

HyprNote and HyprCalc come in a separate package, `hyprdesk-apps`, on the
[same release page](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.5.1);
the installer adds it when you keep them checked.

Two more recipes install the same release: **Gentoo**, with OpenRC or systemd
([`packaging/gentoo`](packaging/gentoo)), and **NixOS** unstable
([`packaging/nix`](packaging/nix)). The packages need Hyprland 0.57 and
glibc 2.43 or newer: Arch, Artix, Debian sid, Fedora 44 and later.

Each release also carries `SHA256SUMS`, its Sigstore signature, and a
CycloneDX bill of materials (`hyprdesk.cdx.json`). On Arch,
[`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD) builds the release tag
with `makepkg -si`. It is not on the AUR yet.

**What gets installed.** The package puts its binaries in `/usr/bin`, a
build of the repository in `~/.local/bin`: `hyprdesk` (the daemon and its
commands), `hyprdesk-lock`, `hyprdesk-greeter`, `hyprdesk-polkit`,
`hyprdesk-theme-engine`, `hyprdesk-portal` (the freedesktop portals),
`hyprdesk-index` (the file index behind `:f`, MLG-465), and `hyprdesk-scout`, the HyprFiles file manager, with its `hyprfiles` link. The
0.5.1 package has them all, along with the HyprTerm terminal
(`hyprdesk-term`, `hyprterm` link) and the HyprPerf system monitor
(`hyprdesk-perfmon`, `hyprperf` link). `install.sh`,
`update.sh`, and `uninstall.sh` handle them all the same way, and the
install report checks each one.

**HyprFiles alone.** [`packaging/hyprfiles/`](packaging/hyprfiles/)
packages `hyprdesk-scout` without the desktop: `makepkg -si` in that folder
on Arch, or `bash packaging/hyprfiles/install.sh` after
`cargo build --release --locked -p hyprdesk-scout` for `~/.local/bin`. The
hyprdesk package already includes it, so the two never install side by side.

**HyprTerm alone.** [`packaging/hyprterm/`](packaging/hyprterm/) does the
same for `hyprdesk-term` and its `hyprterm` link (`makepkg -si`, or
`bash packaging/hyprterm/install.sh` after
`cargo build --release --locked -p hyprdesk-term`).

**HyprNote and HyprCalc alone.** [`packaging/hyprnote/`](packaging/hyprnote/)
and [`packaging/hyprcalc/`](packaging/hyprcalc/) each have an `install.sh`, to
run after `cargo build --release --locked -p hyprdesk-note -p hyprdesk-calc`.

**Public mirrors.** HyprFiles, HyprTerm, HyprPerf, HyprNote, HyprCalc and
HyprIndex (the file index daemon, `crates/hyprdesk-index`) each have their own
repository ([hyprfiles](https://github.com/jacquesh82/hyprfiles),
[hyprterm](https://github.com/jacquesh82/hyprterm),
[hyprperf](https://github.com/jacquesh82/hyprperf),
[hyprnote](https://github.com/jacquesh82/hyprnote),
[hyprcalc](https://github.com/jacquesh82/hyprcalc),
[hyprindex](https://github.com/jacquesh82/hyprindex)), with their
packaging and CI. This repository stays the source of truth: every
push to `main` touching them is synced by `scripts/miroir.sh`
(`.github/workflows/miroirs.yml`, manifests in `packaging/miroirs/`), one
commit per sync citing the hyprdesk commit. Issues and pull requests go here.

**Other components alone** (MLG-461, MLG-462). Five more binaries run without the
hyprdesk daemon, each with its own `install.sh` and `uninstall.sh` in
`packaging/<component>/`, built from this repository or given with
`--binary`, with `--bin-dir`, `--dry-run`, and their dependencies from the
table below (offered like the installer does; root steps through `pkexec`
or `sudo`):

| Component | Folder | Runs without the daemon | What the script sets up |
| --- | --- | --- | --- |
| Lock screen, `hyprdesk-lock` | [`packaging/lock/`](packaging/lock/) | yes: default colors and wallpaper (the daemon's `lock.json` is absent) | the binary, `/etc/pam.d/hyprdesk-lock` (never overwritten); prints the `hl.bind` and `hypridle` lines; PKGBUILD |
| Login screen, `hyprdesk-greeter` | [`packaging/greeter/`](packaging/greeter/) | yes: greetd starts it before any session, and it opens any session | root copies in `/usr/local/bin` of `hyprdesk-greeter` and of `hyprdesk`, used only as the `greeter setup` tool (the daemon is never started); greetd, `/etc/greetd`, PAM, the switch at next boot (`--no-enable` skips it) |
| Polkit agent, `hyprdesk-polkit` | [`packaging/polkit/`](packaging/polkit/) | yes, with its own user service or a line of `hyprland.lua` (the daemon supervises it otherwise) | the binary, `hyprdesk-polkit.service`, enabled and started; it steps aside when hyprdesk is installed; PKGBUILD |
| Theme engine, `hyprdesk-theme-engine` | [`packaging/theme-engine/`](packaging/theme-engine/) | yes: a command line, no Lua, no iced | the binary only; PKGBUILD |
| Portal, `hyprdesk-portal` | [`packaging/portal/`](packaging/portal/) | yes (MLG-462): it draws its own cards, file dialog and Quick Look included, at the default theme; only Wallpaper needs the desktop | the binary, its D-Bus activation, `hyprdesk.portal` (without Wallpaper), the preferences of the session's desktop (`~/.config/xdg-desktop-portal/<desktop>-portals.conf`, only when missing), then the portal restarted when no request is pending; PKGBUILD |

When the hyprdesk package is installed, the scripts stop: it already
provides these binaries. `scripts/install.sh` installs everything as
before, and takes over a standalone polkit agent installed earlier.

**Optional dependencies** come from one table,
[`packaging/dependances.tsv`](packaging/dependances.tsv): one line per
program, with the feature it serves and its package on each distribution.

| Program     | Feature                        | Arch                | Debian, Ubuntu     | Fedora             | openSUSE        |
| ----------- | ------------------------------ | ------------------- | ------------------ | ------------------ | --------------- |
| `restic`    | Backup                         | `restic`            | `restic`           | `restic`           | `restic`        |
| `tesseract` | Live Text (OCR)                | `tesseract`         | `tesseract-ocr`    | `tesseract`        | `tesseract-ocr` |
| `soffice`   | Quick Look of office documents | `libreoffice-fresh` | `libreoffice-core` | `libreoffice-core` | `libreoffice`   |

The installer and `update.sh` read it and offer what is missing
(`--optional-deps ask|all|none`). On Arch, a package outside the official
repositories comes with its `yay -S` or `paru -S` line when one of them is
installed. `hyprdesk doctor`
and the packages' dependency lists follow the same table. A missing program
only turns off its own feature.

### Update and uninstall

```bash
./scripts/update.sh                # review and apply updates (--check, --yes)
./scripts/uninstall.sh --dry-run   # see what would change, touch nothing
./scripts/uninstall.sh             # summary, confirmation, then uninstall
./scripts/uninstall.sh --restore   # put everything back exactly as before hyprdesk
```

Installer options, integrations, and what uninstalling restores are covered
in the [user guide](docs/GUIDE.md#installation-in-detail).

## Quick start

| Shortcut                                  | Action                                                                                               |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `SUPER + D`                               | Next mode: hidden → dock → full desktop → hidden                                                     |
| `SUPER + ALT + D`                         | Toggle the dock and keep windows in place                                                            |
| `SUPER + CTRL + D`                        | Hide the desktop and dock                                                                            |
| `SUPER + SHIFT + D`                       | Open Settings                                                                                        |
| `CTRL + F2`                               | Give the keyboard to the bar of the active screen: arrows and Tab from module to module, Enter opens, Escape gives back |
| `CTRL + F3`                               | Give the keyboard to the dock of the active screen (hidden desktop: it appears under the windows)   |
| `CTRL + F8`                               | Give the keyboard to the banners on screen, otherwise open the notification center                  |
| `CTRL + F6`                               | Give the keyboard to the Settings drawer: it opens if closed, and never closes                       |
| `CTRL + F1`                               | Toggle Full Keyboard Access: Tab reaches every control in Settings, or only text fields               |
| `ALT + SUPER + Escape`                    | Open "Force Quit": one row per application, confirmed in two steps, then its windows are killed      |
| `SUPER + SHIFT + L`                       | Open or close LYRA, the AI assistant                                                                 |
| `SUPER + R`                               | `:f` searches files, `:r` settings, `:clip` the clipboard history, `:2fa`/`:mdp` the myMFA keyring   |
| `SUPER + E`                               | Open files (HyprFiles)                                                                               |
| `Space`                                   | Quick Look on the selected file (desktop, file dialog, `:f`)                                         |
| `SUPER + CTRL + Space`                    | Emoji & Symbols                                                                                      |
| `SUPER + Tab`                             | Switch windows (`SUPER + SHIFT + Tab` goes back)                                                     |
| `CTRL + Up`                               | Workspaces overview: drag windows between workspaces                                                 |
| `CTRL + Down`                             | Exposé: the workspace's windows as thumbnails                                                        |
| `Print` / `SUPER + Print` / `ALT + Print` | Capture an area, the screen, or a window                                                             |
| `CTRL + Print`                            | Live Text: copy the text of an area                                                                  |
| `SUPER + L`                               | Lock the session                                                                                     |
| `SUPER + Escape`                          | Emergency exit                                                                                       |

hyprdesk respects the shortcuts already in `hyprland.lua`. Where an
essential one is missing (workspaces 1 to 10, maximize, pin, next screen…),
it adds it on a free combination. **Settings → Shortcuts** and
`hyprdesk keys` list every active binding with its source line.

## Configuration

Open Settings from the dock, or jump to a page with
`hyprdesk settings screens`. Changes apply live and save to `settings.lua`.
Turn on **Advanced configuration** at the foot of the navigation to see every page.

For a setup you keep in your dotfiles, edit `~/.config/hypr/hyprdesk.lua`.
It ships fully commented, takes precedence over Settings, and is optional.

```lua
hd.wallpaper({ path = "~/.wallpapers/default.jpg" })
hd.bar({ left = { "menus", "workspaces", "window" }, right = { "tray", "volume", "session" } })
hd.icon({ app = "firefox" })
hd.widget("clock", { anchor = "top-right", format = "%H:%M" })
```

The [configuration reference](docs/ADVANCED.md#configuration-reference)
lists every key, and [Writing a plugin](docs/WRITING_PLUGINS.md) covers
widgets and bar modules.

### Command line

| Command                                          | Use it to                                                      |
| ------------------------------------------------ | -------------------------------------------------------------- |
| `hyprdesk show` / `launcher-only` / `hide`       | Set the workspace's desktop mode                               |
| `hyprdesk settings [page]`                       | Open Settings, or jump to a page                               |
| `hyprdesk files` / `find` / `index query <word>` | Open HyprFiles, the file search, or search in the terminal     |
| `hyprdesk panorama [show\|hide\|preview]`        | Drive the Panorama, or try it in a window                      |
| `hyprdesk assistant` / `ask <title> <text>`      | Open LYRA, or start a conversation from a script               |
| `hyprdesk config get\|set\|list\|history\|reset` | Read and change settings, browse snapshots, return to defaults |
| `hyprdesk-theme-engine list` / `use <pack>`      | List theme packs, or switch the theme from a script            |
| `hyprdesk export` / `import <archive>`           | Share or restore a whole setup (`--theme` for the theme only)  |
| `hyprdesk check [file]`                          | Validate a Lua configuration without touching the daemon       |
| `hyprdesk status` / `doctor`                     | Inspect the session, or diagnose missing dependencies          |
| `hyprdesk start` / `restart` / `logs [-f]`       | Start hyprdesk, restart its daemon, or read its log            |
| `hyprdesk window snap <left\|right\|up\|down>`     | Snap the active window in full desktop                         |
| `hyprdesk --help`                                | See every command                                              |

## Theme engine

`hyprdesk-theme-engine` is a small dedicated binary that owns the theme. It
finds the theme packs, works out the full palette, writes each app's files,
reloads the apps, and reports what happened. Settings → Theme, the setup
wizard, `hyprdesk config set theme.*`, and LYRA all go through it: the
active pack is the reference, and the `theme.*` settings mirror it. A theme
set from the command line shows up in Settings, and the other way round.

### What follows the theme

| App | What the engine writes | When it shows |
| --- | --- | --- |
| Hyprland | A generated fragment: borders, gaps, rounding, blur, animations | At once (`hyprctl reload`); `--mode hot` previews without writing |
| hyprdesk, lock and login screens | Nothing: they read the published palette | At once |
| GTK 3 and 4 | Your base GTK theme recoloured to the pack, installed as `hyprdesk-<pack>` | At once in open GTK 3 apps, Brave and Firefox included |
| Qt | `qt6ct/colors/hyprdesk.conf`; pick it once in qt6ct | When the app restarts |
| kitty, hyprlock | An included file, a sourced fragment | At once, at the next lock |
| Fonts, icons, cursors, sounds | The GNOME settings and the hyprdesk keys | At once; cursors at the next session |
| Any other app | A file declared by the pack (`[targets.<name>]`) | Through a bounded reload: signal, socket, gsettings |

You choose which apps take the theme in **Settings → Theme modules**.
Uninstalling removes everything the engine wrote and puts your base GTK
theme back.

### Packs

Seven packs ship with hyprdesk: **Ardoise** (the default), **Clair**,
**Verre**, **Ambre**, **Encre**, **Forêt**, and **Contraste élevé**. A pack
is a folder with a `theme.toml` manifest and optional templates and
wallpapers. It sets semantic colours (background, surface, text, accent,
success, warning, danger…) for a dark and a light variant, the opacity and
blur of each hyprdesk surface, a few Hyprland options, and the fonts, icons,
cursors, and sounds. Missing colours are derived with readable contrast, and
a pack can inherit from another one.

```toml
[meta]
id = "sauge"
name = "Sauge"
version = "1.0.0"

[inherits]
themes = ["ardoise"]

[palette]
bg = "#18201b"
fg = "#eef3ee"
accent = "#8fbf9a"

[variant.light]
palette.bg = "#f3f6f2"
palette.fg = "#18201b"

[effects.bar]
opacity = 0.80
blur = true
```

Your packs go in `~/.local/share/hyprdesk/themes/<id>/` and win over the
system and bundled ones. With `hyprdesk-theme-engine watch` running, the
active theme follows each save.

**A pack never runs code.** Reloads are limited to a fixed list (signal,
kitty socket, gsettings, hyprctl), Hyprland options come from an allow-list
and fit on one line, and rendered files are checked line by line: no
`exec`, `source`, `bind`, or `env`. A `.hyprtheme` archive is size-bounded,
so a pack from someone else is safe to install. If an app fails to take the
theme, its files and settings roll back; the other apps keep the new one.

### Commands

```bash
hyprdesk-theme-engine list                        # packs, origin, active one
hyprdesk-theme-engine use verre --variant light   # switch theme
hyprdesk-theme-engine use foret --mode dry-run    # see what would change, write nothing
hyprdesk-theme-engine verify                      # check text and accent contrast
hyprdesk-theme-engine recolor --from ~/Images/sea.jpg   # build a pack from an image
hyprdesk-theme-engine install sauge.hyprtheme     # add a pack (archive or folder)
hyprdesk-theme-engine export sauge --out sauge.hyprtheme
hyprdesk-theme-engine palette --format css        # the palette as json, env, css, or hex
```

`HYPRDESK_THEME=clair:light` overrides the active theme for one command,
like `GTK_THEME`. `hyprdesk-theme-engine --help` lists every command, and
the [specification](docs/THEME-ENGINE.md) (French) covers the manifest,
templates, and targets in full.

### Your own apps

After every theme change the engine publishes the resolved palette to
`~/.local/state/hyprdesk/theme-engine/palette.json`, with a revision number
that only moves when the colours do. Apps started from hyprdesk also get
`HYPRDESK_BG`, `HYPRDESK_FG`, `HYPRDESK_ACCENT`, and the other `HYPRDESK_*`
variables. A Rust app can follow the theme live with the
`hyprdesk-theme-client` crate, which needs neither the daemon nor iced.
[Integrating an app with the theme](docs/THEME-CLIENT.md) (French) picks the
right channel for each kind of app.

## Documentation

- [User guide](docs/GUIDE.md): every feature in detail, installer options,
  troubleshooting
- [Panorama configuration](docs/PANORAMA.md) (French)
- [Advanced guide](docs/ADVANCED.md): architecture and configuration
  reference
- [Theme engine](docs/THEME-ENGINE.md) and
  [integrating an app with the theme](docs/THEME-CLIENT.md) (French)
- [Writing a plugin](docs/WRITING_PLUGINS.md) and
  [plugin internals](docs/PLUGINS.en.md)
- [SDK](docs/SDK.md): every way to extend, drive and integrate with
  hyprdesk, and the [command socket](docs/CONTROL.md) reference (French)
- [Changelog](CHANGELOG.md)

## Contributing

For a bug report, include what you expected, what happened, and the shortest
way to reproduce it. **Settings → About** copies the hyprdesk, system,
Hyprland, and LYRA versions for your report.
[Open an issue](https://github.com/jacquesh82/hyprdesk/issues).

Use **Rust 1.99 or newer** and keep builds locked to `Cargo.lock`.

```bash
cargo test --locked --workspace
bash scripts/verify.sh
cargo run --locked -- preview
```

The repository is a Cargo workspace: the `hyprdesk` package (library, the
`hyprdesk` daemon and CLI, and four dedicated binaries in `src/bin/`:
`hyprdesk-lock`, `hyprdesk-greeter`, `hyprdesk-polkit` and
`hyprdesk-theme-engine`), plus `crates/hyprdesk-auth`
(PAM, fprintd), `crates/hyprdesk-i18n` (translations), and
`crates/hyprdesk-theme-client` (the theme palette for other apps). The
[development guide](docs/ADVANCED.md#development) and the
[contributing guide](CONTRIBUTING.md) cover builds, checks, and pull
requests.

## Credits and license

Copyright © 2026 Jacques HULLU. hyprdesk is free software, released under the
[GNU General Public License, version 3 or any later version](LICENSE)
(GPL-3.0-or-later).

- [Hyprland](https://hyprland.org), the compositor hyprdesk lives in;
- [iced](https://github.com/iced-rs/iced), the GUI toolkit, with patched
  copies of [exwlshelleventloop](https://github.com/waycrate/exwlshelleventloop)'s
  `layershellev`, `iced_layershell`, and `sessionlockev` under `vendor/` (MIT);
- the [Mindlog typeface](https://github.com/jacquesh82/mindlog.fonts),
  bundled under the [SIL Open Font License 1.1](assets/fonts/mindlog/OFL.txt);
- [mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools),
  home of LYRA and of the `hyprpanel-core` Hyprland IPC library;
- the myMFA keyring, from
  [mindlog.mymfa.clients](https://github.com/lelabnet-creator/mindlog.mymfa.clients).

The full dependency list lives in `Cargo.lock`.
