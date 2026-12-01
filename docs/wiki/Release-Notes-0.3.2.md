**hyprdesk 0.3.2, released on 2026-12-01.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.2) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.3.2/CHANGELOG.md#032---2026-12-01) ·
[Installation](Installation)

Settings fills in six more panes: Printers & Scanners, Users & Groups,
Internet Accounts, Screen Time, Accessibility, and Privacy & Security, with
a live indicator of who uses the camera, the microphone or the screen. The
screen saver gains HyprScene: animated scenes, your own `.hyprscene` files,
and a delay that starts them before the lock. The Panorama Weather tile
keeps working when wttr.in is down.

## Printers & Scanners

- **Printers.** CUPS queues, installed and discovered, with their state in
  plain language and their ink levels. Set your default printer, print a
  test page, see pending jobs and cancel them.
- **Adding a printer, without a driver.** IPP Everywhere, from a search of
  the network (DNS-SD; the pane can turn Avahi on) or from an address typed
  by hand. Removing, pausing and resuming ask for the administrator password
  (pkexec).
- **Scanners.** SANE scanners are listed, and one page scans to
  Pictures/Scans. `sane-airscan` adds driverless network scanners.

## Users & Groups

The machine's accounts, from AccountsService: full name, avatar, standard
or administrator, locking, password (hashed locally, never sent in clear),
creating and deleting accounts, all through polkit. Open sessions come from
systemd-logind. Groups list what each system group grants; memberships and
user groups can be changed.

## Internet Accounts

Sign in with Mindlog.ID. hyprdesk is a native OAuth 2.1 / OpenID Connect
client: the consent page opens in your browser, the refresh token is kept
in the system keyring (Secret Service) and rotated, and signing out revokes
it. GNOME Online Accounts is not used.

## Screen Time

Time spent today, hour by hour and application by application, and the
week. A break reminder (every 20 to 90 minutes of activity) and a daily
limit arrive as notifications. Time stops after a minute of inactivity, a
playing video counts as activity, and nothing is counted while the session
is locked. Data stays on the machine for 30 days, and recording follows the
desktop's *remember application usage* setting.

## Accessibility

The Orca screen reader, increased contrast, reduced transparency and
motion, text size, Hyprland's magnifier, pointer size and full keyboard
access, in one place. Contrast, motion, text size and the screen reader
reach applications through GSettings and the Settings portal.

## Privacy & Security

- **Permissions.** What each application was allowed through the portals
  (camera, microphone, location, screenshot, background), each removable;
  camera, microphone and location can be turned off for every application.
- **Right now.** Who is using the camera, the microphone or the screen, portal
  or not, in the pane and in a new *Camera and microphone* bar module.
- **Screen capture.** Programs can be made to ask before capturing the
  screen (Hyprland's `ecosystem:enforce_permissions`), from the next
  session.
- **Housekeeping.** Recent files (remember, keep for, clear), automatic
  trash emptying, and session locking, polkit agent, Secret Service, disk
  encryption, firewall and Secure Boot at a glance.

## Screen saver: HyprScene

- **Scenes.** HyprDream and HyprFlow are drawn live, one surface per screen.
  A key, a click, a touch or a real mouse movement closes them. A screen
  saver is never a lock.
- **Your own scenes.** `.hyprscene` files, made with
  `hyprdesk-screensaver pack` and added from Settings → Screen Saver (*Add a
  scene…*) or with `hyprdesk-screensaver install`. Settings previews them,
  removes them, and says why a file was refused.
- **Before the lock.** Settings → Screen Saver → Trigger picks the active
  scene and *Start after*. It stops on resume, before the lock and before
  the screens turn off, and is left out when the lock would come first.
- `hyprdesk-screensaver` is a standalone binary, shipped in every package.

## Fixes

- **Panorama Weather.** wttr.in answers “HTTP 500” to every request when
  its own source is down. With a city set, the forecast now comes from
  Open-Meteo instead (no account or key), and a wttr.in error says why.
- **Packages.** The CUPS print server (`cups`) is now offered on Debian,
  Fedora and openSUSE, where only the client was; `hyprdesk doctor` checks
  it.

## Upgrading from 0.3.1

Run `./scripts/update.sh`. It offers the new optional dependencies
(`accountsservice`, `avahi`, `cups`, `sane`, `orca`, `gsettings-desktop-schemas`,
`pipewire` tools). Nothing is turned on for you: the screen saver's *Start
after* is *Never*, Screen Time reminders and limits are off, and screen
capture permissions apply only once enabled, from the next session.
