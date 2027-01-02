**A complete desktop environment for [Hyprland](https://hyprland.org), built on the freedesktop.org standards, that stays out of your way until you call it.**

![hyprdesk desktop: KFiles showing a Pictures folder as thumbnails, KTerm with a colored git log, over the top bar, desktop icons, clock, calendar, and the dock](https://raw.githubusercontent.com/jacquesh82/hyprdesk/main/assets/screenshots/desktop.png)

hyprdesk turns Hyprland into a full desktop without giving up tiling: a bar,
a dock, a launcher, desktop icons and widgets, notifications, login and lock
screens, and a settings drawer. It is all native Rust. Your windows stay
tiled; press `SUPER + D` and the desktop comes up over them, leave it and
they go back where they were. hyprdesk also writes Hyprland's configuration
for you (shortcuts, keyboard, screens, layouts), and Hyprland checks every
write.

## A real freedesktop.org desktop

hyprdesk is a desktop environment, not a set of widgets on top of a
compositor. It follows the [freedesktop.org](https://www.freedesktop.org)
specifications, names itself as the session's desktop
(`XDG_CURRENT_DESKTOP=hyprdesk:Hyprland`), and serves the interfaces apps
expect from GNOME or KDE, drawn in hyprdesk's theme:

- **XDG portals**: its own backend, `hyprdesk-portal`, for the file dialog,
  Open with, permissions, screenshots and color picker, screen sharing,
  global shortcuts, printing, background apps, app launchers, USB devices,
  name and avatar, remote control, and wallpaper;
- **Notifications**, the **StatusNotifierItem** tray with its menus, the
  **polkit** agent, the **Secret Service** (myMFA), idle inhibition, and
  accessibility through **AT-SPI**;
- **XDG files**: desktop entries, icon themes, base and user directories,
  default apps in `hyprdesk-mimeapps.list`, and `~/.config/autostart`;
- media players driven through **MPRIS**, recent files from
  `recently-used.xbel` in the file dialog; KFiles follows the **Trash**
  specification and answers `org.freedesktop.FileManager1`, so *Show in
  folder* from any app opens it.

GTK, Qt, Electron and Flatpak apps find their dialogs and services in place.
`hyprdesk doctor` shows who holds each interface in your session; see
[Compatibility](Compatibility#freedesktoporg-standards).

## Current release: @VERSION@

hyprdesk now comes in two desktops: on Hyprland, and on Kinesis, our own
compositor, as `kinesis_desktop`. Settings open in a window of their own, KDisk
shows what takes up space on your disks, and the Panorama answers the finger.
KFiles manages partitions, remembers the view of every folder and pauses its
copies. Settings → Backup restores from any repository. The applications take
Kinesis names, and three security fixes concern imported themes, automatic
updates and D-Bus.

Since 0.5, every application has a package of its own, KNotes is a text editor
with tabs and a file explorer, and hyprdesk runs without systemd, on OpenRC
with elogind. In full desktop, windows can behave the Windows 11 or the macOS
way, with matching title bars and snapping.

[What's new in @VERSION@](Release-Notes-@VERSION@) ·
[What's new in 0.5.0](Release-Notes-0.5.0) ·
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/@TAG@) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/CHANGELOG.md)

## Start here

| | |
| --- | --- |
| **[Installation](Installation)** | Requirements, packages, the setup assistant, updating and uninstalling, first shortcuts |
| **[User guide](User-Guide)** | Every feature in detail: modes, Settings, search, Panorama, LYRA, the keyring |
| **[Troubleshooting](Troubleshooting)** | First checks, known problems and their fixes |
| **[Compatibility](Compatibility)** | Systems, Hyprland versions, graphics and portals |

## Going further

- [Advanced guide](Advanced-Guide): architecture and the configuration reference
- [Writing a plugin](Writing-a-Plugin) and [plugin internals](Plugin-Internals)
- In the repository, in French for now:
  [SDK](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/docs/SDK.md),
  [command socket](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/docs/CONTROL.md),
  [Panorama](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/docs/PANORAMA.md),
  [theme engine](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/docs/THEME-ENGINE.md) and
  [integrating an app with the theme](https://github.com/jacquesh82/hyprdesk/blob/@TAG@/docs/THEME-CLIENT.md)

## Programs that also run on their own

| Program | What it is | Repository |
| --- | --- | --- |
| **KFiles** (`hyprfiles`) | The file manager, native Rust and iced | [jacquesh82/kfiles](https://github.com/jacquesh82/kfiles) |
| **KTerm** (`hyprterm`) | The terminal, with an engine ported from kitty | [jacquesh82/kterm](https://github.com/jacquesh82/kterm) |
| **KPerf** (`hyprperf`) | The system monitor, with groups per application | [jacquesh82/kperf](https://github.com/jacquesh82/kperf) |
| **KNotes** (`hyprnote`) | The text editor, for notes, Markdown and configuration files | [jacquesh82/knotes](https://github.com/jacquesh82/knotes) |
| **KCalc** (`hyprcalc`) | The calculator, scientific and graphing | [jacquesh82/kcalc](https://github.com/jacquesh82/kcalc) |
| **HyprIndex** (`hyprdesk-index`) | The file index behind the `:f` search | [jacquesh82/hyprindex](https://github.com/jacquesh82/hyprindex) |

These repositories are mirrors: [hyprdesk](https://github.com/jacquesh82/hyprdesk)
stays the source of truth, and issues and pull requests go there.

## Help and feedback

Open an [issue](https://github.com/jacquesh82/hyprdesk/issues) with what you
expected, what happened and the shortest way to reproduce it. **Settings →
About** copies the hyprdesk, system, Hyprland and LYRA versions for your
report.
