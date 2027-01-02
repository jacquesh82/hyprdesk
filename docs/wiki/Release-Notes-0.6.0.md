**hyprdesk 0.6.0, released on 2026-12-31.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.6.0) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.6.0/CHANGELOG.md#060---2026-12-31) ·
[Installation](Installation)

hyprdesk now comes in two desktops: on Hyprland, as before, and on Kinesis, our
own compositor. Settings open in a window of their own, KDisk joins the
applications, the Panorama answers the finger, and KFiles manages partitions
and pauses its copies. Four security fixes concern imported themes, automatic
updates and D-Bus: updating is recommended.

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
- **A program can no longer cut the desktop off from D-Bus with one message**,
  or make it use up to 3 GiB of memory (RUSTSEC-2026-0740, RUSTSEC-2026-0741).
- **A call arriving at the wrong moment can no longer block** the desktop's
  portal.

## The desktop on Kinesis

- **`kinesis_desktop`** is the same desktop on
  [Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), a compositor
  written in Rust. This is the first release with its package, which brings the
  compositor and needs nothing from Hyprland. Both desktops install side by
  side, and nothing changes on Hyprland.
- **The installer asks which one you want.** Kinesis is the default on a first
  install; Hyprland 0.57 or newer remains a choice. A desktop already installed
  keeps its compositor.
- **Settings also hold the compositor**: windows, effects, rules, keyboard,
  screens, shortcuts and startup programs apply at once, without any Lua file.
  A screen layout that nobody confirms is undone.
- **Each screen has its own layout, workspaces and universe**: a row, a grid, a
  globe, or an infinite plane where every window floats and the view moves like
  a camera. Three fingers lead it, and the mouse turns the globe.
- **Five layouts** — dwindle, master, scrolling, monocle and free — keep what you
  arranged when you go from one to another. `ALT + CTRL + L` takes the next one.
- **On the free plane**, `ALT + I` makes an island of windows that move and
  settle together, and `ALT + N` shows a map in a corner.
- **A map of the workspaces** appears for a moment when you change.
- Not there yet: the night light.

## One set of names

HyprFiles, HyprTerm, HyprPerf, HyprStore, HyprNote, HyprCalc and HyprDisk are
now **KFiles, KTerm, KPerf, KStore, KNotes, KCalc and KDisk**. The commands
(`hyprfiles`, `hyprterm`…), the packages and your settings do not change, and
the launcher still finds the old names.

The desktop's own program is now `kinesis_desktop`, and the login screen
**KGreeter** (`kgreeter`). The earlier names still work, and on Hyprland the
command stays `hyprdesk`. LYRA's window joins the applications as **KChat**;
its command is still `hyprpanel-chat`.

## Settings

- **A window of their own**: `hyprdesk-settings` moves, resizes and sits in the
  taskbar, with its own entry in the application menu. It also opens when the
  desktop is stopped. The drawer is still there: Settings → Desktop →
  "Settings in their own window".
- **Everyday settings first**: what is measured in pixels, written as a
  pattern or tied to rare hardware moves to the advanced settings. An advanced
  setting you changed stays visible, and search finds them all.
- **Window behavior, step by step**: four short questions choose the Hyprland,
  Windows 11 or macOS way, and one page shows the basic actions with the keys
  that really work on your computer.
- **Backup**: a dashboard says whether your data is safe, what is left to do
  and where every copy is. Restore from any repository, also from another
  profile or another restic tool, up to the whole backup.
- **Automatic align & color**: one photo of two screens, taken with your phone,
  lines them up and matches their colors.

## KDisk

A disk usage analyzer, as an application of its own (`hyprdisk`). Pick your
home folder, the system or a volume, and see what takes up space: rings or
map, by file type, by folder, and the largest files. The whole tree is read
once and kept in memory, so entering a folder is immediate. Files go to the
trash in two clicks. In the terminal: `hyprdisk --print` and `--json`.

## KFiles

- **Pause, resume and stop** copies, moves and archives. KFiles shows the
  speed, the time left and when it will be done.
- **Moving a folder to another disk** works: it is copied, compared with the
  original, then removed from the first disk.
- **Partitions and formatting**, shared with KDisk: the disk is drawn to
  scale; create, resize, rename, format or delete a partition, or erase a
  whole disk. What erases data asks you to type the name of the volume, and
  the disk of the running system cannot be changed.
- **Every folder remembers its view**, sort order and icon size.
- **Search finds deep folders**: the hyprdesk index first, then the disk,
  level by level, up to 5 million items; an incomplete search says so.
- **Tabs that look like tabs**, a **Location** column for search results,
  recent files and the trash, and a menu on the volumes of the side bar.
- **3D models** (`.glb`) in Quick Look: Space shows the model, drag to turn it.
- ***Show in folder*** from a browser or a chat application opens KFiles
  when it is your file manager, even if Nautilus or Dolphin is installed.

## Panorama

- **It fits the finger**: controls are 9 mm high on a strip screen, the track's
  progress can be dragged, and a tap on the bell opens the notifications.
- **It moves**: cards come in one after the other, figures roll, gauges follow
  with a spring. Reduced motion turns this off.
- **It stays below the windows**, and windows no longer open on its screen:
  they go to the main one.
- **A Quick Look module** previews the files selected in KFiles.
- **The System page** shows what you choose, and its curves cost less: they
  stop when nobody can see the screen.
- The layout picker that opened with a swipe is gone: the layout is set in
  Settings → Panorama.

## KNotes, KTerm, LYRA, the bar

- **KNotes**: select and copy in the Markdown preview, copy a block, a
  section or the whole document, and an outline of the headings,
  which opens by itself in the **Read** view.
- **KTerm**: tint a terminal in one of eight colors to recognize a server
  at a glance. `Ctrl` + click on a path works inside programs that take the
  mouse, such as Claude Code, vim or htop. A graphics card that stops
  answering after a suspend no longer freezes every window.
- **KTerm** also splits when you drag a tab onto its terminal, has a menu on
  each pane's handle, saves the layout of a window, and uses much less memory.
- **LYRA**: the text of the conversation can be selected and copied, from one
  message to the next.
- **The bar** shows the desktop mode and the window layout of its screen, and
  changes them from a menu. Its figures roll to their new value.

## Fixed

- **The setup wizard works from the keyboard**: Tab reaches every control,
  `Ctrl + Tab` goes from the page to the buttons, Enter means *Next*.
- **Animations redraw only what moves**, instead of every surface of every
  screen: opening Exposé draws 47 surface frames instead of 117.
- **Sending a window to the next screen** works when workspaces are on `ALT`:
  the shortcut is now `SUPER + ALT + ;`.
- **KFiles lists NVMe volumes** that UDisks2 does not tie to a drive.
- **Installer**: missing dependencies are listed before anything changes, and
  an older package no longer takes over a build from source.

## Upgrading from 0.5.2

Run `./scripts/update.sh`. You stay on Hyprland; to try Kinesis next to it, run
`./scripts/install.sh --compositor kinesis`. KDisk is new, so the update does
not add it by itself: `./scripts/install.sh --hyprdisk`, or its package. To
keep automatic updates, install `cosign`. Your settings stay as they are. Close
the applications left open, such as KFiles and KTerm, or log out once, so that
everything runs the new version.

From 0.5.1 or older, by hand: install the packages of the applications you
use along with `hyprdesk`, or updating it removes KFiles, KTerm, KPerf and
KStore. `./scripts/update.sh` does it for you.
