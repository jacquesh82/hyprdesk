**hyprdesk 0.5.0, released on 2026-12-16.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.5.0) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.5.0/CHANGELOG.md#050---2026-12-16) ·
[Installation](Installation)

hyprdesk 0.5 runs without systemd: one startup line, `hyprdesk start`, serves
every init system, and the whole desktop, login screen and resource groups
included, has been tried on OpenRC (Artix). Two applications join it:
HyprNote, a notepad for plain text and Markdown, and HyprCalc, a scientific
calculator with graphs. In full desktop, windows can behave the Windows 11 or
the macOS way, with matching title bars and snapping by keyboard or mouse.
HyprTerm gains profiles, preferences, plugins and images, HyprFiles behavior
profiles and video thumbnails, the Panorama a YouTube module, and LYRA can
drive the whole desktop.

## Without systemd: OpenRC

- **One startup line for every init system.** `hyprdesk start` restarts the
  daemon after a crash and runs the parts that used to be user services.
  `hyprdesk restart` restarts the daemon, `hyprdesk logs [-f]` shows its log.
  The installer replaces the startup line of earlier versions.
- **Tried on Artix with OpenRC and elogind.** Printer discovery, remote
  control and the firewall state use `rc-service` and `rc-update` there, and
  `hyprdesk doctor` gains a “Host system” section.
- **The login screen too.** Settings → Login screen installs it, switches to
  it and goes back, to the previous login manager or to the console login.
- **Resource groups without systemd.** HyprPerf manages cgroups v2 itself:
  caps, freeze, stop, presets, rules, foreground boost and memory guard,
  without administrator rights for the active session.
- **The graphics card chosen in the `gpu` widget is kept at boot** by
  `/etc/init.d/hyprdesk-gpu`.
- **Sleep and power off go through logind or elogind**, also from a script:
  `hyprdesk power suspend|hibernate|reboot|poweroff`. Automatic backups are
  launched by hyprdesk, which catches up a missed one.

With systemd, HyprPerf's groups still go through its user manager.

## HyprNote and HyprCalc

- **[HyprNote](https://github.com/jacquesh82/hyprnote)**, a notepad for plain
  text and Markdown: colors as you type, a preview alone or side by side,
  search across every note, automatic saving. Notes are ordinary `.md` and
  `.txt` files, and a note changed elsewhere is never overwritten silently.
- **[HyprCalc](https://github.com/jacquesh82/hyprcalc)**, a standard and
  scientific calculator: up to six functions drawn next to the keys, a
  history, degrees or radians, and `hyprcalc '2*(3+4)'` in the terminal.
- **Both are optional.** The installer offers them, checked by default
  (`--no-note-calc` leaves them out), from a separate `hyprdesk-apps`
  package. Your default application for text files is kept. Both also run
  without hyprdesk.

## Windows

- **Three styles: Hyprland, Windows 11 or macOS**, in Settings → Windows →
  Style. Each sets what brings a window to the front, what the first click
  does, title bars, edges and keys, and keeps your own changes. Tiled
  workspaces are never touched.
- **Title bars that match**: title on the left and buttons on the right, or
  red, yellow and green dots on the left. hyprdesk now builds the title bar
  plugin itself, and rebuilds it after each Hyprland update.
- **Snapping**, in full desktop: `Super + arrows` (Windows 11) or
  `Ctrl + Super + arrows` (macOS), or drag the title bar to an edge or a
  corner. `hyprdesk window snap` does it from a script.
- **A launched program comes to the front**, with the keyboard.

## HyprTerm

- **Profiles, preferences and a command palette**: `Ctrl + ,` and
  `Ctrl + Shift + P`; `hyprterm config` does it from a script.
- **Plugins**: search in the history, an alert when a long command ends, SSH
  hosts, containers, and your own in sandboxed Lua.
- **Images, animations and larger text** (kitty graphics protocol, OSC 66).
- **Passwords from the keyring** when `sudo` or `ssh` asks for one
  (`Ctrl + Shift + K`), **GNU Screen sessions** (`Ctrl + Shift + G`), and
  control from a script with `hyprterm @`, off until you allow it.

## HyprFiles

- **Behavior profiles**: hyprdesk, macOS or Windows 11 shortcuts, view and
  path bar in one click.
- **Videos show one of their pictures** in the Icons and Gallery views.
- Double-clicking an image or a video opens its default application again;
  Space opens Quick Look, which no longer flickers on videos.
- Remembered network passwords go straight to the Secret Service, without
  `secret-tool`.

## Also

- **YouTube module in the Panorama**: views gained, pace and engagement of one
  channel, without an account.
- **LYRA knows the whole desktop**: windows, captures, themes, backups,
  Panorama, HyprTerm. Anything that replaces a setting asks you first. Needs
  the matching version of mindlog.hyprland_tools.
- **The installer offers the programs of the Network, Bluetooth and power
  widgets**, and a first start no longer shows warnings for missing ones.
- **Settings put everyday options first**; fine-tuning is folded at the bottom
  of each page.
- **Memory no longer fills up while the screens are off**, and closed previews
  give their memory back.
- Pasting works again in HyprFiles and HyprTerm after a window is closed.

## Upgrading from 0.4.0

Run `./scripts/update.sh`, or install the package. With the installer, the
startup line in `hyprland.lua` becomes `hyprdesk start`; if you wrote your own,
it keeps working, and `hyprdesk.service` stays for one version. To add
HyprNote and HyprCalc to an existing setup, run the installer again or install
the `hyprdesk-apps` package. With the Hyprland profile, a workspace in full
desktop now behaves the Windows 11 way; choose “My settings” in Settings →
Windows → Style to keep the previous behavior.
