**hyprdesk 0.3.3, released on 2026-12-03.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.3) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.3.3/CHANGELOG.md#033---2026-12-03) ·
[Installation](Installation)

hyprdesk installed from a `git clone` now checks GitHub for new releases and
offers to update itself. HyprFiles asks for the password when an operation
needs root, shows transfer progress, and gains rubber-band selection and
drag-and-drop. HyprTerm tabs dock into another window to split it. HyprIndex
keeps large homes in a memory-mapped file and in a cgroup of its own, and the
screens no longer turn themselves back on at night.

## hyprdesk updates itself

- **From a cloned repository.** When hyprdesk was installed from a
  `git clone`, it checks GitHub for a newer release once a day (the
  frequency can be set from 1 hour to 30 days) and compares it with its own
  version. Without a cloned repository nothing is checked: packages follow
  the system's updates.
- **Three modes.** *Notify me* (the default) shows one notification per new
  version, with **Update**, which opens `scripts/update.sh` in a terminal,
  and **What's new**, which opens the release page. *Install by itself* runs
  `update.sh --yes` in the background (the password is asked through
  pkexec) and the restarted desktop reports the outcome. *Don't check*
  turns it off.
- **Where.** Settings → About → hyprdesk updates shows the latest release
  and when it was checked, with **Check now**, **Update…** and **What's
  new**. The settings are `self_update` and `self_update_hours`, also
  through `hyprdesk config`; `hyprdesk self-update` checks by hand and
  `--install` runs the update.

## HyprFiles

- **Administrator rights.** A copy, move, rename, new folder, link or
  deletion refused for lack of rights offers to finish the remaining items
  as administrator. The password is asked in a dialog, asked again when
  wrong, and never kept.
- **Transfer progress.** Copies and moves show a progress bar by bytes, in
  the operations panel and in the footer, also as administrator, and can be
  cancelled.
- **Selection and drag-and-drop.** Dragging from an empty area draws a
  selection rectangle (Ctrl or Shift adds), in the grid, the list and the
  columns. Dragging an item moves the selection onto a folder, a pane, a
  sidebar place or the trash: moved on the same volume, copied across
  volumes, Ctrl copies, Shift moves.
- **Context menu.** Right-click opens a real menu at the pointer.

## HyprTerm

A tab dragged over another HyprTerm window docks there: near a pane's edge
it splits that pane on that side, in the middle it becomes a tab. Each pane
of a split tab has a grip that moves it alone, to another place, another
window or a new one. The programs keep running.

## HyprIndex

- **File-backed index.** When the index would take too much memory, it
  moves to a memory-mapped file queried in place. On a home of 1.6 million
  entries: 63 MB at rest instead of 491 MB, with the same answers. The
  `index.storage` setting (`auto`, `ram`, `disk`) is in Settings → Files
  index → Storage.
- **Its own cgroup.** The index daemon runs in a systemd scope of its own,
  softly capped at an eighth of the RAM, and is the first to go when memory
  runs out.
- **Memory held in check.** Rescans no longer build a second index: a
  rescan peaks at 557 MB instead of 1.6 GB.

## Storage

Storage → Cleanup gains **Clean all…**: everything the tab offers, in a row,
confirmed by a second click.

## Fixes

- **Screens off.** Hyprland 0.57.2 sends a "resumed" to idle rules whenever
  the focus changes, which turned the screens back on every 25 minutes all
  night. They now wake on real input only.
- **Notification buttons.** A notification with buttons and a body of two
  lines squeezed the buttons until their labels vanished.
- **Dimming** without a backlight no longer dims the network LED, and tests
  no longer rewrite the session's hypridle configuration.

## Upgrading from 0.3.2

Run `./scripts/update.sh`. If you install from a `git clone`, this update
records where the repository is, and the next releases will be announced by
a notification. Nothing else is turned on for you.
