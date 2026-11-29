**hyprdesk 0.3.0, released on 2026-11-29.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.0) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.3.0/CHANGELOG.md#030---2026-11-29) ·
[Installation](Installation)

hyprdesk now answers applications itself. Its own portal backend serves the
file dialog, printing, screen sharing, screenshots, global shortcuts, app
launchers, USB devices, your name and avatar, and remote control, each card
in hyprdesk's theme and nothing passing before you allow it. Files, the file
index and the terminal become programs of their own, components install
alone, phone continuity comes through KDE Connect, Settings follows the
macOS sidebar, and two panes fill in: Storage and Language & Region.

## hyprdesk answers applications

`hyprdesk-portal`, a companion binary started with the desktop or by D-Bus,
holds the `org.freedesktop.impl.portal.desktop.hyprdesk` backend. Restarting
or upgrading the daemon never cuts it. Each request opens a real dialog
window attached to the app that asked, in hyprdesk's theme.

| When an app… | hyprdesk shows |
| --- | --- |
| opens or saves a file | its file dialog, now with a preview pane (picture, first page, video thumbnail, waveform, text) and the file's facts |
| prints | its print dialog: printer and state in plain words, pages, copies, layout |
| shares the screen | a “Share Screen” card with live thumbnails of screens and windows, or an area drawn with slurp |
| asks for a screenshot or a colour | a “Screenshot” card: area, window, entire screen or active window |
| wants a global shortcut | a binding dialog with the proposed key, conflicts reported |
| offers to add a launcher (“Install as app”) | an “Add a launcher” card to confirm |
| asks to open a USB device | an “Access to a USB device” card |
| asks who you are | a “Personal information” card: who is asking and why |
| wants to control the keyboard and pointer | a “Remote control” card; a running session is stopped from the bar |
| asks for a permission, or “Open With” | a permission card, or the app chooser |
| wants to run in the background or set the wallpaper | a card to allow it, with autostart or the wallpaper destination |

Sleep inhibition from sandboxed apps becomes a real `systemd-inhibit` hold.
hyprdesk also declares itself as a desktop: a “hyprdesk” session in
`/usr/share/wayland-sessions`, `XDG_CURRENT_DESKTOP=hyprdesk:Hyprland`, its
own portal preferences, and default apps in `~/.config/hyprdesk-mimeapps.list`
(the common `mimeapps.list` is no longer modified).

## Programs of their own

- **HyprTerm**, a new terminal whose engine is ported from kitty (escape
  codes, kitty keyboard protocol, wide characters and emoji, reflowed
  scrollback, hyperlinks, shell integration), drawn by iced and following the
  desktop theme live. `SUPER + Return` opens the terminal chosen in
  Settings → Applications.
- **HyprFiles** previews office documents, web pages, audio and video, shows
  folder usage as a chart, and opens with `SUPER + E`. Internal disks the
  system does not use now appear under Locations, ready to mount.
- **HyprIndex**: the file index behind `:f` runs in its own binary,
  `hyprdesk-index`, with a resource setting (Settings → Index).
- HyprTerm and HyprFiles become the default terminal and file manager unless
  you already chose others in Settings.
- **Public mirrors** for [HyprFiles](https://github.com/jacquesh82/hyprfiles),
  [HyprTerm](https://github.com/jacquesh82/hyprterm) and
  [HyprIndex](https://github.com/jacquesh82/hyprindex), synced from this
  repository.
- **Components installed alone**: the lock screen, login screen, polkit
  agent, theme engine and portal each have their own install and uninstall
  scripts (see [Installation](Installation#components-on-their-own)).

## Settings

- **Navigation follows the macOS System Settings sidebar**: sixteen groups in
  the familiar order. The panes hyprdesk does not have yet (Concentration,
  Screen Time, Accessibility…) are listed as “to come”.
- **Storage**: every disk with its usage; what takes up space in any folder,
  by type, as rings or a map; a tidy-up of the trash, thumbnails, caches,
  package cache and journals, with a second click before anything is
  deleted.
- **Language & Region**: the language of hyprdesk and of applications, the
  region of formats with a preview, the first day of the week and 12- or
  24-hour time. A missing language is generated when you pick it.
- **Your own shortcuts**: **Add a shortcut** captures a key combination and
  opens an app, a file, a folder or an address, runs a command, or does a
  hyprdesk action.
- **Hot corners can require a modifier key** (Super, Alt, Ctrl or Shift), so
  they no longer fire by accident.
- **Dock opacity** on the Dock page.

## Everyday desktop

- **Phone continuity through KDE Connect**: a Phone bar module with the
  battery, “Find my phone”, the clipboard, and “Send to…” in Quick Look.
- **Idle waits for a video to end**: dimming, locking, screens off and
  suspend wait while a video plays, then resume.
- **The launcher finds apps by their other names**: generic name, keywords,
  command and identifier.
- **Panorama**: a weather module, and settings for each module with a long
  press.
- **XDG autostart is on by default**, without starting anything twice.

## Fixes

- The install assistant shows a terminal, so `sudo` asks for the password
  where you can see it.
- HyprTerm no longer dies when started detached.
- No more “Hyprland was started without start-hyprland” warning: the session
  starts Hyprland through its watchdog.
- The file dialog always opens: a portal implementation that does not really
  serve it can no longer be chosen.
- Portal interfaces publish their versions as the specification expects.

## Upgrading from 0.2

Run `./scripts/update.sh`. Things that behave differently afterwards:

- Default apps are written to `~/.config/hyprdesk-mimeapps.list`; your
  common `mimeapps.list` is left alone.
- HyprTerm and HyprFiles become the defaults only if you had not chosen a
  terminal or file manager in Settings.
- XDG autostart entries now start once per session. Settings → Autostart
  shows each one and why it is skipped; `hyprdesk config set autostart off`
  turns it off.
- The “hyprdesk” session starts Hyprland through `start-hyprland`; run the
  installer again to update a session file installed by hand.
