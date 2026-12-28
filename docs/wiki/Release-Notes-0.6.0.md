**hyprdesk 0.6.0, released on 2026-12-28.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.6.0) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.6.0/CHANGELOG.md#060---2026-12-28) ·
[Installation](Installation)

Settings open in a window of their own, HyprDisk joins the applications, and
HyprFiles manages partitions and remembers the view of every folder. Settings
→ Backup becomes a dashboard that restores from any repository. Two security
fixes concern imported themes and automatic updates: updating is recommended.

## Security

- **Importing a theme could run a command.** Without asking, an imported theme
  could replace the command that reloads kitty when the theme changes, or drop
  a program or a launcher in a visible folder of your home, such as `~/bin`
  (hidden folders were already left alone). A theme now only brings colors,
  values and images. A complete setup asks for your consent as soon as it
  brings settings, scripts or launchers. If you imported a theme from someone
  you do not trust, check Kitty's *Reload command* in the application
  theme settings (`pkill -USR1 -x kitty` by default), and look for files you
  do not know in `~/bin`.
- **Automatic updates require a signature.** With *Install by itself*,
  hyprdesk pulled the latest code and ran its scripts before checking
  anything. It now moves to the commit of the release only, once `cosign` has
  confirmed that the release is signed for that commit. Without `cosign`, it
  tells you about the new version instead of installing it.

## Settings in their own window

- **`hyprdesk-settings`** is an ordinary window: it moves, resizes and sits in
  the taskbar, with its own entry in the application menu. The bar, the
  launcher, the shortcut and `hyprdesk settings [page]` open it on the right
  page. It also opens when the desktop is stopped. The drawer is still there:
  Settings → Desktop → "Settings in their own window".
- **Everyday settings first**: what is measured in pixels, written as a
  pattern or tied to rare hardware moves to the advanced settings, in one fold
  at the bottom of each page. An advanced setting you changed stays visible,
  and search finds them all, Hyprland's own options included.
- **Backup**: a dashboard says whether your data is safe, what is left to do
  and where every copy is. Restore from any repository, also from another
  profile or another restic tool, up to the whole backup.

## HyprDisk

A disk usage analyzer, as an application of its own (`hyprdisk`). Pick your
home folder, the system or a volume, and see what takes up space: rings or
map, by file type, by folder, and the largest files. The whole tree is read
once and kept in memory, so entering a folder is immediate. Files go to the
trash in two clicks. In the terminal: `hyprdisk --print` and `--json`.

## HyprFiles

- **Partitions and formatting**, shared with HyprDisk: the disk is drawn to
  scale; create, resize, rename, format or delete a partition, or erase a
  whole disk. What erases data asks you to type the name of the volume, and
  the disk of the running system cannot be changed.
- **Every folder remembers its view**, sort order and icon size.
- **Search finds deep folders**: the hyprdesk index first, then the disk,
  level by level, up to 5 million items; an incomplete search says so.
- **Tabs that look like tabs**, a **Location** column for search results,
  recent files and the trash, and a menu on the volumes of the side bar.
- ***Show in folder*** from a browser or a chat application opens HyprFiles
  when it is your file manager, even if Nautilus or Dolphin is installed.

## HyprNote, HyprTerm, LYRA, Panorama

- **HyprNote**: select and copy in the Markdown preview, copy a block, a
  section or the whole document, and an outline of the headings.
- **HyprTerm**: tint a terminal in one of eight colors to recognize a server
  at a glance. `Ctrl` + click on a path works inside programs that take the
  mouse, such as Claude Code, vim or htop. A graphics card that stops
  answering after a suspend no longer freezes every window.
- **LYRA**: the text of the conversation can be selected and copied, from one
  message to the next.
- **Panorama**: windows no longer open on its screen; they go to the main
  one. A Quick Look module previews the files selected in HyprFiles. The
  layout picker that opened with a swipe is gone: the layout is set in
  Settings → Panorama.

## Fixed

- **The setup wizard works from the keyboard**: Tab reaches every control,
  `Ctrl + Tab` goes from the page to the buttons, Enter means *Next*.
- **Animations redraw only what moves**, instead of every surface of every
  screen: opening Exposé draws 47 surface frames instead of 117.
- **The keyboard focus ring** no longer lags behind, in Settings and the bar.
- **HyprFiles lists NVMe volumes** that UDisks2 does not tie to a drive.
- **Installer**: an older package no longer takes over a build from source.

## On Kinesis

The same desktop also runs on
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), under the name
`kinesis_desktop`, with its own package and nothing from Hyprland. It is in
development: this release does not carry that package. Nothing changes on
Hyprland.

## Upgrading from 0.5.2

Run `./scripts/update.sh`. HyprDisk is new, so the update does not add it by
itself: `./scripts/install.sh --hyprdisk`, or its package. To keep automatic
updates, install `cosign`. Your settings stay as they are. Close the
applications left open, such as HyprFiles and HyprTerm, or log out once, so
that everything runs the new version.

From 0.5.1 or older, by hand: install the packages of the applications you
use along with `hyprdesk`, or updating it removes HyprFiles, HyprTerm,
HyprPerf and HyprStore. `./scripts/update.sh` does it for you.
