# hyprdesk

[Version française](README.fr.md)

[![Checks](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml/badge.svg)](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
![Hyprland 0.57+](https://img.shields.io/badge/Hyprland-0.57%2B-58e1ff)
![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-dea584)

**A complete desktop environment for [Hyprland](https://hyprland.org),
built on the freedesktop.org standards, that stays out of your way until
you call it.**

![hyprdesk desktop: KFiles showing a Pictures folder as thumbnails, KTerm with a colored git log, over the top bar, desktop icons, clock, calendar, and the dock](assets/screenshots/desktop.png)

hyprdesk turns Hyprland into a full desktop without giving up tiling. It
includes a bar, dock, launcher, desktop icons and widgets, notifications,
login and lock screens, and a settings drawer. It is all native Rust: a
daemon draws the desktop, and small dedicated binaries handle the lock
screen, the login screen, the polkit agent and the theme engine. You
configure it from the drawer or in Lua.

It is a real desktop, not a set of widgets on top of a compositor: it
follows the [freedesktop.org](https://www.freedesktop.org) specifications,
names itself as the session's desktop, and serves what apps expect from GNOME
or KDE (portals, notifications, tray, polkit, Secret Service, AT-SPI). GTK,
Qt, Electron and Flatpak apps find their dialogs in place, drawn by hyprdesk.

Your windows stay tiled. Press `SUPER + D` and the desktop comes up over
them; leave it and they go back where they were. hyprdesk also writes
Hyprland's configuration for you: shortcuts, keyboard, screens, layouts.
Hyprland checks every write, and any change can be rolled back.

[Highlights](#highlights) · [Installation](#installation) · [Quick start](#quick-start) · [Configuration](#configuration) · [Themes](docs/THEMES.md) · [User guide](docs/GUIDE.md) · [Contributing](#contributing)

[![Login on the hyprdesk greetd screen over a looping video, SUPER + D through dock and full desktop, a file found with the :f search, LYRA fixing a duplicate shortcut after approval, SmartUI proposing new icons, a myMFA code filled into a form, then the closing card](assets/screenshots/hyprdesk-demo.gif)](assets/screenshots/hyprdesk-demo.mp4)

<sub>70-second film; click it for the video with sound.</sub>

**New in 0.6.0:** hyprdesk comes in two desktops, on Hyprland and
[on Kinesis](#on-kinesis-kinesis_desktop), our own compositor. Settings open
in their own window, [KDisk](#its-own-applications) shows what takes up space
on your disks, and the Panorama answers the finger. KFiles manages partitions
and pauses its copies, and the applications take Kinesis names. Three security
fixes concern imported themes, automatic updates and D-Bus.
[Release notes](https://github.com/jacquesh82/hyprdesk/wiki/Release-Notes-0.6.0)

Since 0.5, hyprdesk also runs [without systemd](#also-on-board), and windows
can behave [the Windows 11 or the macOS way](#windows-your-way).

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

hyprdesk comes with native applications that share its theme. Each one has
its own package, runs without hyprdesk, and is checked by default in the
installer.

| Application | What it does |
| --- | --- |
| **[KFiles](docs/hyprfiles/README.md)** ([repository](https://github.com/jacquesh82/kfiles)) | File manager: tabs, four views with zoom, thumbnails for images and videos, Quick Look, Get Info with access rights, Btrfs compression and backup, encrypted archives, and a hyprdesk, macOS, or Windows 11 behavior in one click |
| **[KTerm](docs/hyprterm/README.md)** ([repository](https://github.com/jacquesh82/kterm)) | Terminal with kitty's engine: profiles, split tabs where the keyboard follows the mouse, command palette, sandboxed Lua plugins, images, passwords from the keyring |
| **KNotes** ([repository](https://github.com/jacquesh82/knotes)) | Text editor for notes, Markdown and configuration files: tabs and windows, file explorer and search, outline, syntax colors (JSON, YAML, XML, TOML, INI), JSON path and XPath, auto format, column selection, files of any size (gigabytes of logs), LYRA and Lua plugins |
| **KCalc** ([repository](https://github.com/jacquesh82/kcalc)) | Standard and scientific calculator with graphs of up to six functions, also usable from the terminal (`hyprcalc '2*(3+4)'`) |
| **KDisk** | Disk usage analyzer: rings or map of any folder, file types, largest files, and the trash in two clicks; the whole tree is kept in memory, so entering a folder is immediate. Also in the terminal (`hyprdisk --print`, `--json`) |
| **KPerf** ([repository](https://github.com/jacquesh82/kperf)) | System monitor that caps, freezes, or stops each application as a group |
| **KStore** (preview) | Software center: browses and searches the pacman repositories (Arch), with AppStream descriptions and screenshots; installing comes in a later release |

| ![KNotes: a Markdown note with its text on the left and its preview on the right, next to the list of notes](packaging/miroirs/hyprnote/screenshots/split.png) | ![KCalc in scientific mode: the keys and the history on the left, three functions drawn in different colors on the right](packaging/miroirs/hyprcalc/screenshots/scientific.png) |
| --- | --- |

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
[the theme engine](docs/THEMES.md).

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

`SUPER + E` opens [KFiles](docs/hyprfiles/README.md) (`hyprdesk files`).
The dock's loupe, `:f` in the launcher, or `hyprdesk find` searches an index
of your home and mounted volumes by name, path, or category, in
milliseconds; inotify keeps it fresh. The launcher also finds apps by
generic name, keywords, and command (“scout”, “files”…).

Press **Space** on a file for **Quick Look**, a real window you move with
`ALT + drag`. It shows images, PDFs, office documents (first pages through
LibreOffice), web pages as rendered (Firefox headless, network and
JavaScript off), 3D models (GLB) you turn with the mouse, and plays video
and audio with a seek bar, volume, and `K` to pause. On a folder, it charts what takes the space, by category and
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

Beyond the portals, hyprdesk names itself in `XDG_CURRENT_DESKTOP`, follows
the XDG base directories, desktop entries, icon themes, default apps and
autostart, serves the StatusNotifierItem tray, the Secret Service (through
myMFA), idle inhibition and AT-SPI, and drives media players through MPRIS.
KFiles follows the Trash specification and answers
`org.freedesktop.FileManager1`, so **Show in folder** from any app opens it.
Files copied or dragged pass between any apps, Flatpak sandboxes included.

| ![Print dialog for a PDF: printer, pages, copies, two-sided, orientation, paper size, color, and pages per sheet, with a preview of the sheet](assets/screenshots/print-dialog.png) | ![A browser asks to add a web app launcher: icon, editable name, address, and Cancel and Add buttons](assets/screenshots/add-launcher.png) |
| --- | --- |

### Also on board

- **With or without systemd.** hyprdesk also runs on OpenRC with elogind
  (tried on Artix and Gentoo). One startup line, `hyprdesk start`, restarts
  the desktop after a crash and keeps its log (`hyprdesk logs`).
- **Login, lock, and keyring.** An optional greetd login screen with a video
  background, and a native lock screen with PAM and fingerprints. Both are
  small dedicated binaries: restarting or updating hyprdesk never takes them
  down. The optional **myMFA** keyring adds passwords and 2FA codes (`:2fa`,
  `:mdp` in the launcher), serves the Secret Service, and unlocks at login.
- **Backup** of your home with restic, to a disk or folder, with a bar
  module and restore from Settings. **Permissions** granted to apps can be
  reviewed and revoked there too.
- **Lua all the way.** Settings save to `settings.lua`; `hyprdesk.lua` takes
  precedence for dotfiles and reloads on save. Widgets and bar modules are
  plain Lua files, and about a dozen plugins ship with hyprdesk (network,
  Bluetooth, battery, updates, captures, night light, GPU passthrough…).
- **Safe to try.** The installer records your original state, and
  `./scripts/uninstall.sh --restore` puts back every file, service, and
  package. Each Settings page has a **Defaults…** button, and
  `hyprdesk export` packs your whole setup into one archive.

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
| ![Settings → Backup: last backup 12 minutes ago, Back up now and Browse backups buttons, an external disk as destination, and an hourly schedule](assets/screenshots/settings-backup.png) | |

</details>

## Installation

Run the installer from a terminal, in a graphical session or a console. It
checks your system and shows the selected options before making changes.

| Requirement     | Details                                                                        |
| --------------- | ------------------------------------------------------------------------------ |
| System          | Linux on x86_64 or aarch64, systemd or OpenRC with elogind, and `sudo` access   |
| Compositor      | Kinesis, installed with the desktop; or Hyprland 0.57+, installed beforehand   |
| Graphics        | a Vulkan or GL driver                                                          |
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
instead. The setup assistant first asks for the compositor, the program that
displays the windows:

- **Kinesis** (the default): the `kinesis_desktop` package brings the
  compositor and the desktop together. Nothing else is needed, and a Hyprland
  already there keeps its session.
- **Hyprland**: the `hyprdesk` package, on your own Hyprland. Version 0.57 or
  newer must be installed first; the installer stops before any change if it
  is not.

`--compositor kinesis|hyprland` answers in advance. A desktop already
installed keeps its compositor when you run the installer again.
Releases carry `kinesis_desktop` since 0.6.0. Then comes how to install the
desktop:

- **Full install** (the default with Kinesis on a first install): the Kinesis
  login screen (greetd) and its session entries. It replaces your login
  manager, which comes back if you switch modes or uninstall.
- **In the current session** (the default on Hyprland): your login manager and
  session stay. Kinesis starts from `hyprland.lua`; with the Kinesis
  compositor, a “kinesis_desktop” session is added to the list.

What the computer is missing, prerequisites and optional programs, is listed
right after the compositor is chosen, before anything changes.

In both modes, the file dialog, default apps, and portals follow hyprdesk.
Run the installer again (`--mode full|session`) to switch; choosing the
current session gives back your previous login manager. The assistant then
asks for your language, keyboard, and integrations. By default it installs
the desktop with its applications, each one its own checkbox
(`--no-hyprterm`, `--no-apps`…); LYRA and myMFA stay off until you pick them.

Under Wayland the assistant is a hyprdesk window. On a first install, the
release package is downloaded and verified first to open it, and nothing is
installed before you confirm. Administrator steps go through your polkit
agent. Outside Wayland, or with `--no-gui`, the same questions are asked in
the terminal. On first launch, a visual wizard walks through screens,
keyboard, theme, bar, and default apps.

### Packages

| Package | Debian, Ubuntu (amd64) | Fedora, openSUSE (x86_64) | Arch Linux (x86_64) | Repository |
| --- | --- | --- | --- | --- |
| **The desktop** (`hyprdesk`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdesk_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdesk-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdesk-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/hyprdesk](https://github.com/jacquesh82/hyprdesk) |
| **The desktop on Kinesis** (`kinesis_desktop`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/kinesis-desktop_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/kinesis_desktop-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/kinesis_desktop-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/hyprdesk](https://github.com/jacquesh82/hyprdesk) |
| **KFiles** (`hyprfiles`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprfiles_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprfiles-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprfiles-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kfiles](https://github.com/jacquesh82/kfiles) |
| **KTerm** (`hyprterm`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprterm_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprterm-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprterm-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kterm](https://github.com/jacquesh82/kterm) |
| **KNotes** (`hyprnote`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprnote_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprnote-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprnote-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/knotes](https://github.com/jacquesh82/knotes) |
| **KCalc** (`hyprcalc`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprcalc_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprcalc-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprcalc-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kcalc](https://github.com/jacquesh82/kcalc) |
| **KDisk** (`hyprdisk`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdisk_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdisk-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdisk-0.6.0-1-x86_64.pkg.tar.zst) | in hyprdesk |
| **KPerf** (`hyprperf`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprperf_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprperf-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprperf-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kperf](https://github.com/jacquesh82/kperf) |
| **KStore (preview)** (`hyprstore`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprstore_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprstore-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprstore-0.6.0-1-x86_64.pkg.tar.zst) | in hyprdesk |

The `hyprdesk` package holds the desktop alone; each application installs
with it or on its own
([release page](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.6.0)).
The application repositories are mirrors of this one, with their own
packaging and CI; so is [hyprindex](https://github.com/jacquesh82/hyprindex),
the file index of the `hyprdesk` package. Issues and pull requests go here.
**Updating by hand from 0.5.1? Install the applications' packages along with
`hyprdesk`**, or it removes KFiles, KTerm, KPerf, and KStore;
`scripts/update.sh` does it for you. **Gentoo** ([`packaging/gentoo`](packaging/gentoo))
and **NixOS** ([`packaging/nix`](packaging/nix)) have recipes for the same
release. The packages need Hyprland 0.57 and glibc 2.39: Arch, Artix, Debian
13 and sid, Ubuntu 24.04 and later, Fedora 43 and later.

[Packages, components and mirrors](docs/INSTALL.md) lists what each package
installs, how to build one application or component alone (lock screen,
login screen, polkit agent, portal, theme engine), the public mirrors, and
the optional programs the installer offers.

### On Kinesis: kinesis_desktop

hyprdesk is the desktop for Hyprland. The same desktop exists for
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), our compositor in
Rust, under the name `kinesis_desktop`: its own package, session, command and
dependencies, with nothing from Hyprland. Both install side by side. The
installer picks it by default; releases carry it since 0.6.0.
[Two desktops, two packages](docs/INSTALL.md#two-desktops-two-packages) tells
what sets them apart and how to build it.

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
| `CTRL + F2` / `F3` / `F8` / `F6`          | Give the keyboard to the bar, the dock, the notifications, or Settings (`CTRL + F1`: Full Keyboard Access) |
| `ALT + SUPER + Escape`                    | Open "Force Quit": one row per application, confirmed in two steps, then its windows are killed      |
| `SUPER + SHIFT + L`                       | Open or close LYRA, the AI assistant                                                                 |
| `SUPER + R`                               | `:f` searches files, `:r` settings, `:clip` the clipboard history, `:2fa`/`:mdp` the myMFA keyring   |
| `SUPER + E`                               | Open files (KFiles)                                                                               |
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
| `hyprdesk settings [page]`                       | Open Settings, or jump to a page (also `hyprdesk-settings [page]`, or `kinesis-settings` on Kinesis, even with the desktop stopped) |
| `hyprdesk files` / `find` / `index query <word>` | Open KFiles, the file search, or search in the terminal     |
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

## Documentation

- [User guide](docs/GUIDE.md): every feature in detail, installer options,
  troubleshooting
- [Packages, components and mirrors](docs/INSTALL.md)
- [The theme engine](docs/THEMES.md): what follows the theme, packs, commands,
  your own apps; its [specification](docs/THEME-ENGINE.md) and
  [integrating an app with the theme](docs/THEME-CLIENT.md) (French)
- [Panorama configuration](docs/PANORAMA.md) (French)
- [Advanced guide](docs/ADVANCED.md): architecture and configuration
  reference
- [Writing a plugin](docs/WRITING_PLUGINS.md) and
  [plugin internals](docs/PLUGINS.en.md)
- [SDK](docs/SDK.md): every way to extend, drive and integrate with
  hyprdesk, and the [command socket](docs/CONTROL.md) reference (French)
- [Wiki](https://github.com/jacquesh82/hyprdesk/wiki): installation,
  compatibility, troubleshooting, and the notes of each release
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

The repository is a Cargo workspace. The `hyprdesk` package holds the
daemon, its command line, and the dedicated binaries in `src/bin/`
(`hyprdesk-lock`, `kgreeter`, `hyprdesk-polkit`,
`hyprdesk-theme-engine`). Under [`kapps/`](kapps/README.md) live
the stand-alone applications: KFiles, KTerm, KPerf, KStore, KNotes, KCalc,
KDisk, and KChat, LYRA's window (a workspace of its own). Under `crates/` live
the file index (`hyprdesk-index`) and the libraries they share, such as `hyprdesk-files`
(file objects, icons, search), `kthemes` (the palette for other
apps), `hyprdesk-auth` (PAM, fprintd), `hyprdesk-i18n` (translations), and
`hyprdesk-compositeur` (what tells Hyprland from Kinesis).
The [development guide](docs/ADVANCED.md#development) and the
[contributing guide](CONTRIBUTING.md) cover builds, checks, and pull
requests.

## Credits and license

Copyright © 2026 Jacques HULLU. hyprdesk is free software, released under the
[GNU General Public License, version 3 or any later version](LICENSE)
(GPL-3.0-or-later).

- [Hyprland](https://hyprland.org), the compositor hyprdesk lives in;
- [Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), the one
  `kinesis_desktop` lives in;
- [iced](https://github.com/iced-rs/iced), the GUI toolkit, with patched
  copies of [exwlshelleventloop](https://github.com/waycrate/exwlshelleventloop)'s
  `layershellev`, `iced_layershell`, and `sessionlockev` under `vendor/` (MIT);
- the [Mindlog typeface](https://github.com/jacquesh82/mindlog.fonts),
  bundled under the [SIL Open Font License 1.1](assets/fonts/mindlog/OFL.txt);
- [mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools),
  home of LYRA's tool server and of the `hyprpanel-core` Hyprland IPC library;
- the myMFA keyring, from
  [mindlog.mymfa.clients](https://github.com/lelabnet-creator/mindlog.mymfa.clients).

The full dependency list lives in `Cargo.lock`.
