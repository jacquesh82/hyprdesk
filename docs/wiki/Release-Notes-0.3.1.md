**hyprdesk 0.3.1, released on 2026-12-01.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.1) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.3.1/CHANGELOG.md#031---2026-12-01) ·
[Installation](Installation)

Focus fills in. Named modes silence notifications except those of the
applications they allow. They turn on at set times or during a screen share,
and applications can request silence themselves. Storage → Clean-up finds
build areas and coding-agent leftovers, the file dialog sorts its columns,
the Panorama gains a software Stream Deck, and the file index no longer
answers “no results” while it loads.

## Focus

Settings → Focus (Power & Notifications) is no longer “to come”.

- **Modes.** “Do not disturb” is the plain Silence; “Work” and “Night” ship
  with hyprdesk, and *Add a mode* creates more. Each mode lets through the
  notifications of the applications it allows. Those can be applications
  that have already notified, applications whose desktop entry declares
  `X-GNOME-UsesNotifications=true`, or any installed application picked from
  a menu, matched by its desktop entry id.
- **When.** On demand (one hour, until this evening, until turned off), at set
  times (from… to…, the end may fall the next day, on chosen days), or
  during a screen share. *Turn on automatically → During a screen share*
  picks the mode, which turns off when the share ends. A mode turned off by
  hand waits for its next range.
- **Everywhere.** Modes appear in the Silence card of the control centre,
  whose tile takes the mode's name. From the command line, use
  `hyprdesk notifications focus [<mode> [1h|soir] | off]`; `focus` alone
  lists them.
- **Critical alerts** keep their bypass, set application by application on
  the same page.

## Applications can ask for silence

The notification server now serves `Inhibit`, `UnInhibit` and the `Inhibited`
property of `org.freedesktop.Notifications`, the KDE extension other daemons
also serve. A presentation or screen-recording tool can hold silence while
it works. Notifications are held as under Silence, critical ones excepted,
until the application lets go or leaves the bus, and the summary of what was
held then shows. The Silence tile and Settings → Focus say who holds it.
`Inhibited` is also true during Silence and Focus modes.

## Everyday desktop

- **Storage → Clean-up** lists *Build areas* (folders tagged `CACHEDIR.TAG`:
  cargo targets, npm, gradle, uv, pytest caches…, largest first; *Empty
  debug* keeps cargo's `release` binaries). It also lists *Coding agents*:
  old versions, conversations older than 30 days and idle temporary folders
  of Claude Code, Codex and Zcode. Project memory and settings are never
  touched.
- **File dialog**: a Name / Size / Modified header sorts the list, a second
  click reverses it, and the order is kept between openings.
- **Panorama: StreamDeck**, a pad of square keys for the touchscreen. It has
  up to four pages of 15 keys and a library of ready-made keys (media,
  volume, lock, screenshot, do not disturb…). A long-press edits a key.
- **Panorama: picture-in-picture**. A PiP window titled by its page (CANAL+:
  “Mode PIP (Picture-in-Picture)”) is recognised. A browser window that
  looks like a PiP without being recognised gets a card offering to take it
  in. Settings → Panorama → Player → Video lists the added and ignored
  titles.
- **Settings**: *Advanced configuration* sits once at the foot of the
  navigation instead of at the top of every pane.

## Fixes

- Panorama shortcut key names (“Veille des écrans”…) stay inside their key,
  on two lines when needed.
- The file index no longer answers “no results” for a file it holds while
  it reloads after inactivity. `hyprdesk index query` waits, then says the
  search was not made (exit code 75) instead of returning an empty list.
  Half-written snapshots left by a killed daemon are removed at start-up.
- In the preview, saving from a Panorama module panel no longer resets the
  whole Panorama below it.

## Upgrading from 0.3.0

Run `./scripts/update.sh`. Nothing is turned on for you: no Focus mode is
scheduled, and *During a screen share* is set to *Never* until you choose a
mode. Focus modes are kept in `~/.local/state/hyprdesk/concentration`, and
resetting notifications in Settings forgets them too.
