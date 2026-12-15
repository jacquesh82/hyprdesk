**hyprdesk 0.4.0, released on 2026-12-15.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.4.0) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.4.0/CHANGELOG.md#040---2026-12-15) ·
[Installation](Installation)

hyprdesk 0.4 brings HyprPerf, a system monitor that tunes the session's
cgroups for real, with one scope per application, rules, automatic care by
the daemon and suggestions from LYRA. HyprFiles becomes the Open and Save
dialog of every application and gains archives with encryption, Undo and
Redo, checksums, Recent files and a window arranged by dragging its blocks.
HyprTerm learns shell integration, ghost text from history, completion while
typing and split tabs. Settings can be arranged six ways and gain a Remote
desktop pane (wayvnc or RustDesk, on the local network). The Panorama gets
News and a Cinema mode, file search keeps answering while its index is
built or rescanned, and hyprdesk no longer depends on KDE.

## HyprPerf, the system monitor

- **A new application.** `hyprdesk-perfmon` (link `hyprperf`, launcher
  entry, `SUPER + ALT + Delete`) sits next to HyprFiles and HyprTerm.
  Performance shows CPU, memory, disks, network, GPU (Intel cards included)
  and the kernel's pressure, summed up as Smooth, Under pressure or
  Saturated, with 24 hours of history.
- **Processes by application.** One entry per window with its children, then
  background processes by unit: end, kill, suspend, resume, change
  priority, go to the window. List and Tree views stay.
- **What is causing pressure?** Clicking the health badge or the Pressure
  curve opens a panel ranking applications and processes on the resource
  the machine waits for most, with *End* for each; Hyprland, the desktop,
  systemd and HyprPerf itself are protected.
- **Groups for real.** The Groups tab shows the session's cgroup tree and
  sets CPU limit and weight, memory high / max / protected and task limit
  on systemd user units, for the session or kept; it freezes, thaws, stops,
  and creates groups from presets. « Suggest groups with LYRA » proposes
  groups for this machine, each checked before it is shown and applied only
  by a click.
- **One scope per application, and rules.** The Launcher, the Dock, the
  desktop, the Panorama and `hyprdesk launch` start each application in its
  own systemd scope. The Rules tab sends a program to a group
  (`firefox → browsers.slice`); `hyprperf run <group> -- <command>` does the
  same from a terminal.
- **Automatic care by the daemon**, each rule switchable: more CPU for the
  focused window, a notification for an application holding two cores in
  the background, applications kept below the memory the desktop needs,
  background groups capped in the power-saver profile.

## HyprFiles

- **The Open and Save dialog of every application.** Through the hyprdesk
  portal, the file dialog is a HyprFiles window with favourites, volumes,
  tabs, the four views, search, tags and Quick Look, centred over its
  application and modal when asked. The desktop behind it is blurred or
  dimmed (`dialog_backdrop`).
- **Archives.** The Compression plugin makes .zip, .7z and tar archives,
  with AES-256 encryption for .zip and .7z (7-Zip). An archive opens in
  its own view as a tree, to extract all of it or only what is ticked.
- **Undo and Redo** for every operation, 32 levels each (Ctrl+Z,
  Ctrl+Shift+Z or Ctrl+Y); created items go to the Trash when undone.
- **More in Get Info:** an Actions section, a clickable path, and the
  Checksums plugin (MD5, SHA-1, SHA-256, SHA-512, paste one to verify it).
- **Recent files** shared with GTK and Qt/KDE applications, **search by
  path** (`prod/lora/madison/modeles/`), a **status bar** with the free
  space of the volume, **resizable list columns** with Permissions and
  Owner, a **Home folder** button.
- **Arrange the window by dragging its blocks:** toolbar, path bar, status
  bar, sidebar and inspector go to any edge, in any order.
- **Open with, Compress and Extract** in the context menu, set the default
  application from « Open with… », double-click an image or a video for
  Quick Look, which plays videos and animated images, and the shortcut sets
  of Windows Explorer, Finder or Nautilus.
- **Drag and drop with every kind of application,** Flatpak ones included,
  and a Terminal plugin that opens a folder in the terminal of your choice.

## HyprTerm

- **Shell integration for bash,** loaded automatically without touching
  your startup files.
- **Ghost text from history:** the likely end of the command in grey, Right
  or End to accept it.
- **Completion while typing:** files, `PATH` commands and words already on
  screen; Ctrl+click on a word inserts it at the prompt.
- **Split tabs:** *Split with* from a tab's menu, or drag a tab onto another.
- **File paths open in HyprFiles** with Ctrl + click, and a log
  (`~/.local/state/hyprterm/hyprterm.log`) keeps the trace of a freeze or a
  crash.

## Settings and remote desktop

- **Six layouts for Settings,** picked from the header: the grouped list, a
  home page with status tiles, one collapsible category at a time, three
  levels with a back link, an icon grid, or an icon rail with search first.
- **Settings → Remote desktop** lets another machine on the local network
  see the screen and, if you allow it, take control: **wayvnc** (the
  default, always encrypted, with your session password or a VNC password)
  or **RustDesk** (through hyprdesk's RemoteDesktop portal, approval on
  screen, by password or both). Both are optional dependencies.

## Panorama

- **News** in the central zone: headlines of RSS or Atom feeds, a swipe
  away from the video player.
- **Cinema mode** gives a film its real format over the strip's full height.
- A video switched to Picture-in-Picture or fullscreen can stay in the
  browser; page dots, platform tiles and added zones are better placed.

## File search

- Search answers **while the index is first built**, **during a rescan**,
  and an **interrupted scan picks up where it stopped**.
- The index daemon is **capped by its cgroup**, so the `minimal` profile
  really keeps to a quarter of a core.

## Also

- **Desktop and HyprTerm no longer freeze after waking from sleep**
  (NVIDIA driver).
- **« Update » opens an update window** with its steps and a progress bar,
  instead of a terminal.
- The portal backend no longer outlives its bus, the desktop Trash opens
  HyprFiles' trash, images in panels and dialogs no longer wait for the
  pointer to move, and the install no longer stops when the AGS HyprPanel
  bar is installed.

## Removed

- **No more KDE dependency.** The Phone feature (KDE Connect) and the KDE
  file dialog are gone; `kdeconnect` and `xdg-desktop-portal-kde` are no
  longer offered by the installer. A saved `file_dialog = "kde"` means the
  default dialog, and a `phone` module left in the bar is skipped.

## Upgrading from 0.3.5

Run `./scripts/update.sh`, or install the package. Applications get their
own systemd scope when they are next launched. Remote desktop needs one of
the optional `wayvnc` or `rustdesk`; encrypted archives need 7-Zip (`7zip`).
