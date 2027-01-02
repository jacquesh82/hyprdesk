# Changelog

All notable changes to hyprdesk are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **A map of the workspaces when you change** — in the middle of the screen, all
  the workspaces of that screen appear where they stand in its universe (in a
  row, in a grid, on the plane or around the globe), with their windows, and a
  frame travels from the one you leave to the one you reach. On the globe it
  goes over the edge when that is shorter. The map fades on its own and lets
  clicks and keys through; with reduced motion the frame does not travel.
- **3D models in Quick Look** — Space on a `.glb` file shows the model, on the
  desktop, in the file dialog and in KFiles. Drag to turn it, scroll or pinch to
  zoom, drag with the right or middle button (or two fingers) to move it,
  double-click to go back to the first view. It needs no tool and no graphics
  card. The model is shown at rest: its animations do not play.

- **Five layouts that keep what you arranged** — on Kinesis, going from one
  layout to another and back loses nothing: sizes, order and places return, for
  each workspace. Tiles never go below the smallest size of their window, and
  resize together. `ALT + CTRL + L` goes to the next layout of the screen
  (MLG-873 to MLG-879).
- **Islands on the free plane** — on Kinesis, windows that go together can be
  named, moved and laid out as one: `ALT + I` makes an island of the active
  window and those stuck to it, `ALT + SHIFT + I` undoes it, `ALT + CTRL + I`
  changes its layout, and `ALT + CTRL + SHIFT` with the left button drags it
  (MLG-881).
- **A map of the free plane** — on Kinesis, `ALT + N` shows it in a corner; a
  click leads the view there. It stays off until you ask (MLG-882).

- **Islands have a name, a color and a card** — on Kinesis, `SUPER + I` opens a
  card that groups the active window with those stuck to it, or all the windows
  in view, under a name and one of eight colors; it also renames, changes the
  color, ungroups, and lists the islands of the screen to go to one or join it.
  The frame and the name of an island stay visible, close up and from afar:
  drag the name to move the whole island, click it to go there, right-click it
  to open the card (MLG-892, MLG-894).
- **`SUPER` + wheel zooms the plane** — on Kinesis, around the pointer, without
  opening the overview first (MLG-893).

### Changed

- **The wheel changes workspace on `SUPER + ALT`** — on Kinesis, when your
  workspaces are on `SUPER`, whose wheel now zooms. Nothing changes on Hyprland,
  nor if your workspaces are on another key (MLG-893).
- **KNotes opens the outline when you read** — the **Read** view shows the note's
  outline in the side panel. Leaving it brings back the panel as it was, unless
  you changed it meanwhile.
- **The desktop's program is called `kinesis_desktop`, and the login screen
  KGreeter** — `hyprdesk` and `hyprdesk-greeter` become `kinesis_desktop` and
  `kgreeter`, which joins the applications in `kapps/`. The earlier names still
  work: shortcuts, scripts and a login screen already set up need no change. On
  Hyprland the desktop's command stays `hyprdesk`. Settings folders do not move.
  Installing again in full mode replaces a login screen that still starts an
  earlier program (MLG-871).
- **The theme library is now KThemes** — `hyprdesk-theme-client`, which lets
  other applications follow the theme, becomes the `kthemes` crate. Only the
  name changes: an application that uses it replaces the old name in its
  `Cargo.toml` and in its code.
- **The infinite plane is now a single plane** — on Kinesis, this universe used
  to be a grid of workspaces that could grow. Each screen now has one plane
  without edges: every window floats, the view moves over it like a camera and
  follows the keyboard to the nearest window, a window held at the edge of the
  screen takes the view along, and resizing a window pushes the ones stuck to
  it. The workspace numbers become places on the plane, so the bar and the
  Panorama keep working, and switching from the grid and back moves nothing
  (MLG-849).
- **The touchpad leads the infinite plane** — on Kinesis, three fingers move the
  view in every direction and it glides on when they leave. Pinching with three
  fingers, or with two outside a window, zooms the plane around the pointer and
  stops at 100%. A gesture set in Settings comes first (MLG-852).
- **The mouse turns the globe** — on Kinesis, once zoomed out, drag the background
  or an empty screen with the left button, or anything with the right or middle
  one, to turn the ball; in a row or a grid, the view follows the hand. A plain
  click still goes where it lands (MLG-867).
- **The infinite plane is bare** — no screen is drawn on it any more, near or far:
  only a dot for each place you marked (MLG-860). A window that leaves it for a
  tiled screen takes that screen's layout instead of staying floating (MLG-864).
- **The bar's desktop menu asks for the universe first** — on Kinesis, the
  layout comes after it, and only where it does something: on the infinite plane
  every window floats, so the menu no longer offers a layout there, and the
  bar's button says **Infinite plane** instead of a layout that is not in use.
- **The bar's figures roll** — the volume, the brightness, the clock and the
  counts on the modules roll to their new value instead of jumping, and a new
  count grows out of its corner. In the sound and brightness menus and the
  desktop's control center, the sliders and the **Mute** switch move on a spring
  (MLG-868).
- **The login screen moves gently** — the form, then the power buttons, fade in;
  each question comes in when it is asked; the clock rolls at the minute; a ring
  turns while the password is checked, and an error shakes its message. Nothing
  moves with reduced motion, once the screen is installed again from Settings →
  Login screen (MLG-869).
- **KApps: the stand-alone applications together, with KChat** — KFiles, KTerm,
  KPerf, KStore, KNotes, KCalc and KDisk now live in `kapps/`, each under its
  own name. LYRA's window joins them as **KChat** (it was `hyprpanel-chat`, in
  mindlog.hyprland_tools) and is updated with the desktop. Commands, packages,
  settings and the `hyprpanel-chat` command do not change.

### Fixed

- **The free layout stays on its screen in a row, a grid or a globe** — on
  Kinesis, windows piled up below the screen and changing workspace led the view
  away from where you were. Only the infinite plane has no edges now (MLG-891).
- **The bar's menu shows all the workspaces again** — on Kinesis, its entry for
  seeing them from afar did nothing.
- **Monocle can be the default layout on Kinesis** — chosen in Settings →
  Layouts, it was never passed on to Kinesis, which kept the previous one
  (MLG-886).
- **KTerm: drag a tab onto the terminal to split it** — a tab dropped on the
  terminal of its own window always went to a new window; only another window
  could be split that way. The tab shown before now comes back while you drag,
  and dropping near an edge of one of its panes splits it on that side, with
  the same preview. In the middle of a pane, or outside KTerm, the tab still
  gets its own window (MLG-865).
- **LYRA starts Claude Code again with a Corsair XENEON EDGE plugged in** — the
  screen's serial number ends with a NUL byte, which ended up in the context
  given to LYRA and stopped Claude Code from starting ("nul byte found in
  provided data").
- **KTerm uses much less memory** — about 55 MB less when it opens, and 90 MB
  less after a lot of output (measured with an NVIDIA card: 170 MB instead of
  225, 185 instead of 275). It no longer loads OpenGL next to Vulkan, its
  scrollback takes up to ten times less room, and closing a tab or clearing the
  scrollback gives the memory back to the system. A program that animates
  colours no longer makes it grow without end. The other windows of the desktop
  that draw with Vulkan also skip OpenGL (MLG-848).
- **The Panorama's curves cost less** — they were redrawn 30 times a second for
  figures that change once a second, even with the session locked. They now
  glide at 10 images a second, and stop when nobody can see the screen.
- **Closing Settings gives the whole screen back** — on Kinesis, changing the
  layout or the universe of a screen while the Settings or assistant drawer was
  open left its room reserved after it closed: windows stopped short of the
  right side. Closing the drawer without changing anything could also lose the
  layout and the universe of the screen.
- **The Panorama's System page tells the truth from the start** — its curves
  began at zero, and the programs using the most memory showed names such as
  `session-30` or `python3`. The desktop now counts as one line, and services
  have a readable name. The load no longer overflows its column.
- **Installing with Kinesis ends without a false alarm** — the installer checked
  the desktop before it had finished restarting and said it was not working. It
  now waits for it, and no longer prints a `START_CMD: unbound variable` error.
- **KFiles moves a folder to another disk** — it only knew how to move files
  there, and a folder stopped with an error. The folder is now copied, compared
  with the original, then removed from the first disk. If something in it cannot
  be read or removed, KFiles says so before copying and offers to go on as
  administrator.
- **KFiles no longer looks stuck at the end of a move to another disk** — the
  bar was full while the copy was still being compared with the original, which
  can take as long as the copy. That step is now shown and counted. Disk images
  with empty space count for what they really hold.
- **Sending a window to the next screen works when workspaces are on ALT** — the
  shortcut was `ALT + ALT + ;`, the same keys as going to the next screen, so it was
  never set. It is now `SUPER + ALT + ;`.
- **Running the tests on Kinesis no longer erases your screens** — `cargo test`
  started from a Kinesis session wrote to the real `kinesis.db`: screens
  forgotten, keyboard back to `us`, touchscreen no longer tied to its screen.
- **Panorama answers the finger** — buttons only gave way under the mouse, and
  the last one touched stayed lit. Dragging a slider sideways no longer turns
  the page, and holding it no longer opens the module's settings. With a split
  screen, the profile icons no longer cover the first zone's header.
- **Title bars in the Windows 11 and macOS styles on Kinesis** — the desktop
  only knew the Hyprbars plugin, which Kinesis does not load, so windows had no
  title bar and Settings hid the choice. Kinesis now draws them in the chosen
  style: signs on the right for Windows 11, lights on the left for macOS. The
  Kinesis installed with this desktop draws them, and also resizes windows by
  their edges.
- **Touch reaches the Panorama under Kinesis** — the screen chosen for the
  touchscreen was dropped on the way to Kinesis, which would have used the first
  monitor instead. It needs a Kinesis that reads touchscreens.
- **Each screen has its own layout again** — picked in the bar under Kinesis, a
  layout changed on every screen. It now changes on the screen of that bar, and
  is kept. Settings → Layouts has a list per screen, to change it or to go back
  to the default one.
- **The Panorama video fills its zone on any screen** — under Kinesis, a pinned
  window counted from the first screen, so the video stood beside its zone, or
  out of sight. Kinesis now places it on the screen it is asked for.
- **The Panorama is below the windows** — it was above them, so a window that
  reached its screen vanished behind it. Nothing can be behind it now. A video
  or a guest window that no zone shows (another page, a panel open over it)
  waits in a hidden workspace, its sound goes on, and it comes back with its
  zone.
- **Panorama keeps its page dots in the Shortcuts profile** — the page selector
  at the bottom centre was hidden there, which left no visible way to the other
  pages. It now shows under the module strip.
- **Installing Kinesis from source no longer closes `/usr`** — extracting the
  archive as root set `/usr` and its folders to mode 700 for a moment. If the
  install stopped right then, no program could start for ordinary users, `sudo`
  included. The archive now holds files only, and a failing progress animation no
  longer stops the command it was waiting for (MLG-832).
- **Installer messages name the applications** — KFiles, KTerm… instead of their
  package names, and the progress line stays on one line at any terminal width
  (MLG-833).

### Added

- **KTerm: a menu on a pane's handle** — right-click the ⠿ handle of a pane to
  split or maximize it, move it to a new tab or another window, tint it or
  close it, as on a tab (MLG-866).
- **KTerm: each terminal of a tab has its own tint** — right-click inside a
  terminal to tint that one only; the tab's line then shows every colour it
  holds. Right-clicking the tab still tints all its terminals at once.
- **KTerm saves the layout of a window** — ≡ → **Save the layout…** keeps its
  tabs, the panes of each with their place and size, and for every terminal its
  folder, profile, tint and the program it was opened with. **Open a layout…**
  brings it back in a window of its own, or as tabs in the current one with
  Shift+Enter; `hyprterm --layout NAME` does the same from a script or at
  startup. Commands typed in a shell are not run again.
- **Choose what the Panorama's System page shows** — processor, graphics card,
  network, memory, disks, programs using the most memory, time since startup:
  each reading has its switch, on the page itself or in Settings → Panorama →
  Style. The blocks you keep share the whole screen.
- **Each screen has its own layout, workspaces and universe** (on Kinesis) — a
  screen counts its workspaces from 1, so `ALT + 3` opens the third one of the
  screen you are on and leaves the others alone. Its universe says how they are
  laid out: in a row, in a grid, on an endless plane, or on a globe you can walk
  around, which the overview shows as a ball. The bar's **desktop** menu sets all
  of it for its screen, and so do **Settings → Layouts** and
  `hyprdesk layout | universe | workspaces`. `SUPER + ALT` drives it from the
  keyboard: arrows for the next workspace, with `SHIFT` to take the window along,
  `Space` for the layout, `U` for the universe, `A` for the overview. Rules that
  sent an application to a workspace keep working and now name the screen too.
- **Pause, resume and stop in KFiles** — copies, moves and archives have these
  buttons next to the path and in Operations, also when they run as
  administrator. KFiles shows the speed, the time left and when it will be done.
- **The basic actions of a window style, on one page** — Settings → Windows →
  Style now shows, under the chosen style, how to handle a window, a workspace,
  the workspace zoom (Kinesis) and a screen, with the keys that really work on
  this computer. Setting the focus, title bars, edges and style keys by hand moves
  to the advanced settings.
- **Window behavior, step by step** — Settings → Windows → Style → *Choose step
  by step…* asks four short questions: Hyprland, Windows 11 or macOS, how windows
  respond, mouse and keyboard, then a summary of what will change. Nothing is
  written before *Apply*, and *Restore previous state* puts it all back.
- **Panorama fits the finger** — on a strip screen, controls are now 9 mm high:
  profile selector, player buttons, video services, radio stations and genres,
  free-zone header, notifications, lights. The profile pill and the page dots
  slide from one choice to the next. The track's progress can be dragged, and
  the cover stands beside the title where it did not fit above. The bell on the
  right edge opens the notifications with a tap too.
- **Panorama moves** — cards come in one after the other when the page changes,
  the notifications drawer and the now-playing pill slide in, values and the
  digital clock roll from one figure to the next, gauges follow with a spring.
  Lists show placeholders while they load, and layouts, sorting and music tabs
  are segmented selectors. Reduced motion turns the movement off.
- **The setup window opens on a Prerequisites step** — it shows the state of the
  computer, what is missing and the optional dependencies, with a button to check
  again. The steps are now numbered in a column on the left: a step already seen
  opens again with a click. The terminal shows during the install only (MLG-833).
- **The applications take Kinesis names** — HyprFiles, HyprTerm, HyprPerf,
  HyprStore, HyprNote, HyprCalc and HyprDisk are now shown as KFiles, KTerm,
  KPerf, KStore, KNotes, KCalc and KDisk: windows, menus, Settings, installer and
  documentation. Searching the old name in the launcher still finds them. The
  commands (`hyprfiles`, `hyprterm`…), packages, settings folders and application
  identifiers do not change. The public repositories follow: `kfiles`, `kterm`,
  `kperf`, `knotes`, `kcalc`, with the old addresses redirected (MLG-830).
- **The installer lists missing dependencies as soon as it starts** — in the
  terminal, before either assistant opens. The window may come from an older
  Kinesis already installed, whose pages did not show them first (MLG-831).
- **The installer brings Kinesis** — the setup assistant now asks for the
  compositor first, in its window and in the terminal (`--compositor
  kinesis|hyprland`). Kinesis is the default: the `kinesis_desktop` package holds
  the compositor and the desktop, and needs no Hyprland. Hyprland remains a
  choice, on version 0.57 or newer installed beforehand; without it, the
  installer stops before any change and says what to do. A desktop already
  installed keeps its compositor. `install_nightly_build.sh` builds Kinesis too,
  at a commit pinned in `scripts/versions.sh`, and installs the same files as the
  package. `update.sh` and `uninstall.sh` follow the desktop in use, or the one
  named by `--compositor`; removing one leaves the other, its applications and
  its theme in place. Releases publish the `kinesis_desktop` packages from 0.6.0
  on (MLG-823).
- **Settings in their own window: `hyprdesk-settings`** — Settings are now a
  program with an ordinary window that moves, resizes and sits in the taskbar
  like any other, with its own entry and icon in the application menu. The bar,
  the launcher, the shortcut and `hyprdesk settings [page]` all open it, on the
  right page; a second call brings the same window forward. It also opens when
  the desktop is stopped: changes are saved and applied at the next start, and a
  “Start” button launches it. A screen change that was not confirmed is undone
  when the window closes. The drawer is still there: Settings → Desktop →
  “Settings in their own window”, or `hyprdesk config set settings_window off`.
  `hyprdesk-settings` is the `hyprdesk` program under a second name, so it takes
  no extra space (MLG-797, MLG-798, MLG-799).
- **Settings on Kinesis: `kinesis-settings`** — the same window, under its own
  name, menu entry and icon, in the `kinesis_desktop` package. It shows only what
  Kinesis has: no Hyprland configuration page, no Hyprland plugins, no Hyprbars.
  Navigation, search, the guided tour, LYRA and `kinesis_desktop config list`
  follow the same rule. Screen colors work there; the night light widget is not
  offered, because it drives hyprsunset, which only works on Hyprland. Widgets
  can read `hd.compositor` (MLG-800).
- **Desktop mode and window layout in the bar** — one button shows what is in
  place on this screen: the icon of the desktop mode, then the icon and name of
  the layout. A click opens a menu where every choice has its name: the three
  desktop modes, and each layout the compositor knows (dwindle, master, scrolling
  and monocle, plus the boundless canvas, `free`, on Kinesis). On Hyprland the
  layout is the same setting as Settings → Layouts, and it leaves the bar when
  that plugin is off; a workspace with its own layout keeps it. When the bar runs
  out of room, the layout name goes first (MLG-818).
- **Settings stay in front and move by their header** — the window opens
  floating, centered, above the others and on every workspace, and is dragged by
  its header. The dialogs it opens come in front of it (MLG-820).
- **On Kinesis, desktop settings live in `kinesis.db`** — bar, dock, theme,
  icons, widgets, launcher and every other desktop setting are read and written
  in Kinesis's own database, through its socket, instead of
  `~/.config/kinesis/hyprdesk/settings.lua`. Only what changed is written,
  Kinesis keeps the history, and what it refuses is shown with its reason. A
  change made elsewhere is applied at once. A hand-written `hyprdesk.lua` and
  its modules move there too: `kinesis_desktop config lua` shows it,
  `config lua export <folder>` and `config lua import <file|folder>` take it out
  and back. Existing files are taken over at the first start and kept under the
  name `….avant-kinesis-db`; widgets, themes, calibrations and reset copies now
  go to `~/.local/share/kinesis_desktop`. Nothing changes on Hyprland (MLG-802).
- **On Kinesis, Settings also hold the compositor, without any Lua file** —
  windows, borders, effects, animations, rules, environment, keyboard and mouse,
  screens, shortcuts and startup programs are declared to Kinesis through its
  socket. They apply at once and survive a new login; nothing is written in
  `~/.config/kinesis` any more, and the files an earlier version left there are
  kept under the name `….avant-kinesis-db`. What Settings no longer hold is
  forgotten; what you declared yourself with `kinesis config` is never touched.
  A refusal is shown on the page with Kinesis's reason, and the rest is still
  saved. A screen layout that nobody confirms is undone by Kinesis itself, even
  if the desktop is gone. Kinesis's own shortcuts can be turned off and back on;
  they cannot change keys yet. An option Kinesis does not have says so instead
  of showing a control without effect. When Kinesis stops answering, a command
  gives up after about ten seconds instead of a minute (MLG-801).
- **kinesis_desktop: the desktop on Kinesis, in its own package** — hyprdesk is
  the desktop on Hyprland; on the Kinesis compositor it is `kinesis_desktop`,
  with its own package, session, command and dependencies. The package brings
  [Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis) and needs
  nothing from Hyprland; the two install side by side. Texts,
  `doctor` and the login screen use the name of the desktop that is running.
  The package is built with `scripts/package.sh --kinesis <folder>` and is not
  published yet (MLG-793).
- **Login screen on Kinesis** — on a machine without Hyprland, the hyprdesk login
  screen runs on Kinesis, and cage is no longer needed there. Sessions whose
  program is not installed (`TryExec`) are no longer offered: on such a machine,
  the first one is “kinesis_desktop” (QUO-18).
- **hyprdesk on Kinesis: installation and diagnosis** — hyprdesk recognises the
  compositor in use. On Kinesis, `hyprdesk doctor`, the installer and Settings no
  longer ask for Hyprland, its portal, hyprpm or Hyprbars: screen sharing goes
  through `xdg-desktop-portal-wlr`, the portal preferences are Kinesis's
  (`kinesis-portals.conf`), and the graphics card is the one Kinesis reports.
  Nothing changes on Hyprland (QUO-17).
- **LYRA: select and copy in the conversation** — the text of the drawer can now
  be selected with the mouse, from one message to the next: replies, your own
  messages, code, commands to confirm and errors (double-click for a word,
  triple-click for a paragraph, Shift-click to extend; the view scrolls when
  you drag past its edge). Copy with Ctrl + C, a right click, or **Copy
  selection** above the input. A reply being written keeps the selection. This
  replaces the **Select** button, which turned one reply into plain text.
- **HyprFiles: a menu on the volumes of the side bar** — right-click a disk to
  see how full it is, open, mount or unmount it, see what takes up space in
  HyprDisk, format it or manage its partitions (MLG-787).
- **HyprFiles and HyprDisk: partitions and formatting** — the disk is drawn to
  scale; create, resize, rename, format or delete a partition, or erase a whole
  disk (GPT or MBR), in ext4, Btrfs, XFS, exFAT, FAT32 or NTFS depending on the
  tools installed. What erases data asks you to type the name of the volume, and
  the disk of the running system cannot be changed. UDisks2 does the work and
  asks for authentication (MLG-787).
- **HyprFiles: Show in folder from other applications** — a browser or a chat
  application asks the session bus, not the default file manager, and Nautilus,
  Dolphin or Thunar answered. When HyprFiles is the chosen file manager,
  hyprdesk now hands it these requests, whether it is open or not, and gives
  them back when you choose another one. Without hyprdesk:
  `hyprdesk-scout --show-in-folder on` (MLG-789).
- **HyprFiles: tabs that look like tabs** — each tab is now an outlined shape
  holding its icon, its name and its close button, on a darker strip. The open
  tab joins the pane below it, with an accent line on top and a bolder name. A
  long name no longer runs over the next tab: it is cut, and shows on hover.
  When there are too many tabs to fit, the strip scrolls to the open one
  (MLG-790).
- **HyprFiles: a Location column** — search results, recent files and the trash
  show the folder of each item in list view. Click its header to sort by
  folder; a path that is too long keeps its end, the whole of it shows on
  hover (MLG-788).
- **Panorama: no window on its screen** — a window that opens on a Panorama
  screen, is dragged there or was already there moves to the main screen, on
  the workspace it shows, and keeps the focus. Windows the Panorama hosts
  itself (video player, picture-in-picture, guest window) stay (MLG-786).
- **Panorama: Quick Look module** — previews every file selected in HyprFiles
  or on the desktop, in the free zone of the side-by-side view, in the modules
  band or as a widget of a layout. A single file is shown large, several as a
  grid; tap a thumbnail to enlarge it (MLG-735).
- **HyprDisk** — a disk usage analyzer, as an application of its own (command
  `hyprdisk`, package `hyprdisk`, checked by default in the installer). Pick
  your home folder, the system or a mounted volume, and see what takes up
  space: as rings or as a map, by file type, by folder, and as a list of the
  largest files, filtered by type with a click on the legend. The whole tree
  is read once, by several threads and without a time limit, then kept in
  memory: entering a folder or going back up no longer reads the disk again.
  Sizes are the space taken on the disk, or the length of the files.
  Folders and files go to the trash in two clicks, and the figures follow.
  In the terminal, `hyprdisk --print` and `--json`.
- **HyprNote: select and copy in the preview** — the rendered Markdown can now
  be selected with the mouse, across headings, lists, tables and code
  (double-click for a word, triple-click for a paragraph, Shift-click to
  extend), and copied with Ctrl + C. The view scrolls when you drag past its
  edge (MLG-740).
- **HyprNote: copy a block, a section or the whole document** — hover a block
  of the preview for its copy button, use the right-click menu in the preview
  or the editor, or "Copy all" in the header (Ctrl + Shift + C). You get the
  Markdown source; a code block gives its code alone (MLG-741).
- **HyprNote: outline** — an Outline tab in the side pane lists the headings of
  a Markdown note. A click goes there in the editor and in the preview, and the
  current section stays marked (MLG-742).
- **HyprTerm: tint a terminal** — right-click a tab and pick one of eight
  colors: the terminal background takes the tint and the tab is marked, so a
  server or a project is recognized at a glance. The tint applies to every
  pane of the tab, follows the terminal when it moves to another tab or
  window, and holds when the theme changes (MLG-767).

- **Settings → Backup: an overview of your data** — the page now opens on a
  dashboard: one sentence says whether your data is safe, then what is left to
  do, where every copy is (each known repository, active or not: plugged in or
  not, last backup, number of backups, free space) and the recent activity. A
  disk plugged in or a backup started elsewhere shows up by itself (MLG-781).
- **Settings → Backup: restore from any repository** — also from a profile that
  is not the active one, and from backups made by another restic tool; next to
  the original or in a folder of your choice, up to the whole backup, with its
  progress. When a repository cannot be read, the page says why (MLG-781).

- **HyprFiles: every folder remembers its view** — icons, list, columns or
  gallery, sort order and icon size come back as you left them in the folder,
  after a restart too, and follow a folder renamed or moved in HyprFiles.
  Folders you never set use the default view. *Sort and filter* resets the view
  of the folder; Settings forgets them all or turns this off (MLG-783).

- **Automatic align & color** — a window across two screens can break into a
  step, or change tint, when the layout and the panels disagree. The new button
  in Settings → Screens, next to “Automatic layout”, opens an assistant: choose
  the two screens, point your phone at the code, and take one photo of the test
  chart shown on both. hyprdesk measures the offset along the shared edge and the
  colour difference, shows them, and applies them if you agree; position and
  colours can then be touched up by eye, or put back. The page the phone opens is
  served by your computer on the local network only, while the assistant is open
  and behind a code drawn each time; the photo stays in memory. No phone: choose a photo, or adjust by eye. Also
  `hyprdesk screen-match`. Colours need gamma tables: with `AQ_NO_ATOMIC=1`,
  Hyprland has none, so only the position changes and the assistant says why
  (MLG-827).

### Changed

- **The Panorama's Music, Shortcuts and System profiles use the whole strip** —
  Music has the big playback keys and the volume bar of the Video profile, its
  services as large tiles, and a full view of what is playing, with a progress
  bar to drag. In Shortcuts, keys fill their block, modules share the width, and
  playing media no longer replaces the keys. System has six large keys, a card
  that says where updates stand, and the packages in columns; when everything is
  up to date, it lists the latest updates (pacman).
- **The Panorama's Video and System pages use the whole strip** — while nothing
  plays, platforms are large tiles in the middle. Playback keys are bigger, the
  volume is a bar to drag, and the right column shows what is playing. The code
  for the phone appears only after a tap and goes away after three minutes. The
  System page has one block per subject instead of eight small graphs; a page
  you had changed yourself stays as it is.
- **Installer: the Kinesis name, a clearer mode, missing dependencies up front**
  — the assistants, the steps, the final report, `update.sh` and `uninstall.sh`
  now say Kinesis; commands, packages and sessions keep their names. The install
  mode is either **full install** (Kinesis login screen through greetd, with its
  session entries), the default with Kinesis on a first install, or **in the
  current session**, the default on Hyprland (`--mode full|session`; `hyprland`
  still works). A desktop already installed keeps its mode, and without systemd
  or OpenRC the current session is used. Missing prerequisites and optional
  programs are named in the preflight checks and on the first page of the
  assistant, before anything changes; the terminal assistant asks about the
  optional ones there (MLG-829).
- **Screens plan** — disabled screens are drawn too, dimmed, to the right of the
  active ones; a click opens their settings. Each screen's label shrinks to fit
  its tile, and drops its last lines on a very flat one (MLG-826).
- **One name: the applications are now `kinesis-…`** — the programs of the seven
  stand-alone applications change prefix: `kinesis-scout` (HyprFiles),
  `kinesis-term` (HyprTerm), `kinesis-perfmon` (HyprPerf), `kinesis-store`
  (HyprStore), `kinesis-note` (HyprNote), `kinesis-calc` (HyprCalc) and
  `kinesis-disk` (HyprDisk). The `hyprfiles`, `hyprterm`… commands, the packages
  and your settings do not change, and the `hyprdesk-…` names keep working as
  links (MLG-822).
- **One place for what tells the two desktops apart** — hyprdesk (Hyprland) and
  kinesis_desktop (Kinesis) share their code; the session, its sockets, its
  `hyprctl` and what each compositor can do now come from a single crate, used
  by the desktop and by the applications. kinesis_desktop always runs the
  `hyprctl` of its own package, even from a service that does not have the
  session's PATH.
- **Settings → Backup** is now split in four tabs: Overview, Restore,
  Destinations, Folders and frequency. Folders to back up are picked in the
  file dialog, several at once, instead of typed (MLG-781).
- **Settings: everyday settings first** — in every pane, what is measured in
  pixels or milliseconds, written as a pattern or a command, or tied to rare
  hardware now belongs to the advanced settings, in one fold at the bottom of
  the page; accessibility and security stay in plain sight. The Hyprland
  configuration pane is advanced as a whole. In the basic configuration, the
  foot of a pane names what it hides and shows it in one click (MLG-620).
- **Settings: an advanced setting in use is never out of reach** — in the basic
  configuration, an advanced tab or section you changed stays visible, marked
  with the flask. Search finds every setting, says which ones are advanced, and
  opens them without turning the advanced configuration on; Hyprland's own
  options are now searchable too (MLG-620).

### Removed

- **Panorama: layout picker** — swiping up from the bottom edge no longer
  covers the screen with the layout tiles. The layout is set in Settings →
  Panorama (MLG-736).

### Fixed

- **Setup assistant on a bare system** — reading the installation plan stopped
  without a word when `localectl` could not answer. The assistant now opens, with
  the default keyboard (MLG-823).
- **No more “No such file or directory” at each start on Kinesis** — the desktop
  looked for a compositor configuration file to take over, which
  `kinesis_desktop` does not have (MLG-800).
- **A page asked for while a search is open is shown** — with words left in the
  search field, `hyprdesk settings screens` changed the title but kept the search
  results (MLG-800).
- The window rules of the dimmed backdrop behind dialogs were never applied:
  `no_border` does not exist, and Hyprland refuses the whole rule for one unknown
  field. It is now `border_size = 0`, and a refused rule is logged (MLG-820).
- **Animations redraw only what moves** — every frame of a fade, of the dock's
  magnifier or of the Panorama's charts redrew every surface of every screen.
  Opening Exposé now draws 47 surface frames instead of 117, with the animated
  surface as smooth as before (MLG-805).
- **The setup wizard works from the keyboard** — only Esc did anything. Tab
  and Shift + Tab now reach every control of the page, Ctrl + Tab goes from the
  page to the buttons and the steps, Space or Enter activates, the arrows set
  a slider or a list, and Enter alone means *Next* (MLG-806).
- The keyboard focus ring sometimes stayed on the previous control until the
  next event, in the wizard, Settings and the bar (MLG-806).
- **Security: automatic updates require a signature** — with *Install by
  itself*, hyprdesk pulled the latest code and ran its scripts before checking
  anything. It now moves to the commit of the release only, once `cosign` has
  confirmed that the release is signed for that commit; without `cosign`, it
  tells you about the new version instead of installing it (MLG-804).
- `scripts/update.sh` stopped without a word when hyprdesk was not installed;
  it now offers to install it, as intended (MLG-804).
- **Security: importing a theme could run a command** — an imported theme
  could replace the reload command of an application theme, or drop a program or
  a launcher in the home folder, without asking. A theme now
  only brings colors, values and images. A complete setup asks for your consent
  as soon as it brings settings, scripts or launchers, and Lua hidden behind a
  comment on the same line no longer goes unnoticed (MLG-795).
- **Notifications without quotes** — the short messages hyprdesk hands to the
  compositor (“example configuration created”) no longer appear between quotation
  marks (MLG-793).
- **HyprNote: code blocks of the preview use a monospace font** — they were
  shown in the text font.
- **HyprFiles: NVMe volumes are listed** — UDisks2 does not always tie them to a
  drive, and HyprFiles left them out: no way to mount or unmount them
  (MLG-787).
- **HyprFiles: search finds deep folders** — a search now asks the hyprdesk index
  first. When the index finds nothing, does not answer, or gives a path that no
  longer exists, HyprFiles looks on the disk: from the old location, going up
  one folder at a time without reading any folder twice. The disk search goes
  level by level and up to 5 million items (500,000 before, which a large home
  folder exceeds), and an incomplete search says so instead of "No results".
  While it runs, a magnifier glides over small cards.
  Direct search, the former default, can be chosen again in Settings → Plugins.
- **Installer: an older package no longer takes over a build from source** —
  with a hyprdesk package installed next to `~/.local/bin/hyprdesk`,
  `systemctl --user start hyprdesk` ran the package's version, which refused
  the current settings: no bar, no icons. The installer now keeps its own
  `hyprdesk.service`, disabled, in front of the package's.
- **HyprTerm: a silent graphics card no longer freezes every window** — after
  a suspend, the NVIDIA driver may never finish the work it was given, and
  HyprTerm waited for it without a limit, with all its windows, the keyboard
  and remote control. It now asks the card first, for one second at most:
  without an answer, drawing is suspended and tried again later, while typing,
  shells, tabs and `hyprterm @` go on. Drawing also stops before a suspend and
  resumes after it. A lost surface no longer ends HyprTerm. The log names the
  graphics engine in use and any drawing step that does not finish (MLG-739).
- **Panorama: System module scrolls smoothly** — in the side-by-side zone and
  in the modules band, the curves of the System module now scroll
  continuously, as on a System page, instead of jumping once per second. Its
  readings are also taken when no page shows System.
- **HyprTerm: Ctrl + click on a path works inside programs that take the
  mouse** — in Claude Code's full-screen view, vim or htop, the click went to
  the program and nothing opened. A path that exists, or a `file://` link, now
  shows in HyprFiles there too; anything else still goes to the program.
  `file://` links show in HyprFiles instead of opening the file (MLG-738).

### Security

- **A call arriving at the wrong moment can no longer block the desktop's
  portals** — while a service added or removed an object, reading its properties
  could leave both waiting forever: screen captures, shortcuts or file choosers
  asked by applications then got no answer until a restart. zbus 5.19.3 fixes it
  (RUSTSEC-2026-0752, MLG-854).
- **A program can no longer cut the desktop off from D-Bus with one message** —
  any local program allowed to write to a desktop service could end its
  connection, or make it use up to 3 GiB of memory. zbus 5.19.2 and zvariant
  5.15.2 fix it (RUSTSEC-2026-0740, RUSTSEC-2026-0741, MLG-825).

## [0.5.2] - 2026-12-18

Every application now has a package of its own: the `hyprdesk` package holds
the desktop alone, and HyprFiles, HyprTerm, HyprPerf, HyprStore, HyprNote and
HyprCalc install with it or without it. HyprNote grows from a notepad into a
text editor: tabs and windows, a file explorer and search, syntax colors,
files of any size, column selection, LYRA and Lua plugins. HyprFiles gets a
Get Info window in tabs and zoom; HyprTerm passes the keyboard to the pane
under the mouse. Gentoo and NixOS get recipes, and the packages install on
Debian 13, Ubuntu 24.04 and Fedora 43 again.

### Added

- **Gentoo and NixOS** — hyprdesk now has a recipe for each, which installs the
  programs of the release. On Gentoo, with OpenRC or systemd,
  `gui-apps/hyprdesk-bin` from `packaging/gentoo`, with Hyprland from
  hyproverlay (MLG-696). On NixOS unstable, a flake in `packaging/nix` with
  `programs.hyprdesk.enable` (MLG-697).
- **HyprFiles: Get Info in tabs** — the Get Info window no longer repeats
  the right-click actions; it is split into tabs. *General* gives a
  folder's full size and file count, and the total of a multiple
  selection. *Contents* shows size and number of items per type (images,
  videos, sounds, documents, code, archives, other) for a folder or a
  whole selection. *Access rights* shows owner and group by name, with
  read/write/execute boxes for owner, group and others, applied on demand,
  optionally to everything inside a folder (files keep their execute bit).
  *Compression* sets Btrfs transparent compression per item (volume
  default, zstd, lzo, zlib or none), can recompress existing data with
  btrfs-progs, and creates an archive. *Backup* tells whether each item is
  in the Hyprdesk backup, and through which folder, to add or remove it or
  browse its versions. The window keeps its height from tab to tab; the
  side inspector keeps its actions (MLG-732).
- **HyprTerm: the keyboard follows the mouse between panes** — in a tab
  split into panes, the pane the pointer enters takes the keyboard (accent
  border) without a click, like kitty's `focus_follows_mouse`. Nothing moves
  while a button is held (selection, divider, dragged pane or tab), nor
  with a menu, a confirmation, the picker or the find bar being typed in.
  On by default; Preferences → Behaviour, or
  `hyprterm config set focus_follows_mouse false` (MLG-727).
- **HyprNote editor context menu** — right-click in the editor for Undo,
  Redo, Cut, Copy, Paste and Select all, with their shortcuts; entries
  that can do nothing are greyed out. A right-click outside the selection
  first moves the cursor there. Copy, cut and paste now go through the
  application, so the keyboard and the menu do the same (MLG-728).
- **Copy the path under the cursor in HyprNote** — “Copy JSON path” in JSON
  and YAML documents (`$.store.book[1].title`, odd keys as `$['a b']`) and
  “Copy XPath” in XML (`/catalog/book[2]/title`, `/@id` on an attribute),
  also while the document is still being written (MLG-729).
- **Auto format in HyprNote** — the context menu or `Ctrl + Shift + I`
  re-indents a JSON or XML document, or the selection: key order, numbers,
  strings, attributes and comments are kept as written, text-only XML
  elements stay on one line and `xml:space="preserve"` is left alone. An
  invalid document is not touched; the status bar says on which line it
  breaks. One undo step (MLG-730).
- **Column selection in HyprNote** — `Alt + drag`, or `Alt + Shift` and the
  arrow keys, selects a rectangle across lines. Typing and pasting write on
  every line (a multi-line clipboard is spread one line per line), Backspace
  and Delete work on every line, copy and cut take the rectangle; writing
  past the end of a short line pads it with spaces. Escape, a plain click
  or an arrow key go back to the normal selection. The context menu shows
  the gesture (MLG-731).
- **HyprNote opens files of any size** — a file over 4 MiB, even larger
  than memory, opens read-only instead of being refused. Only the lines on
  screen are read, and an index is built in the background. Search runs over
  the whole file, you can go to a line, and lines can be selected and copied
  (up to 64 MiB). A single minified JSON line of gigabytes is shown in
  colored pieces. The reader tells you when the file changes on disk and
  reloads it where you were (MLG-711).
- **HyprNote edits files of any size** — in a file over 4 MiB, Edit puts the
  selected lines (or the lines on screen) into the editor; Done (Esc) gives
  them back to the file, marked by an accent bar until saved. Changes stay in
  memory over the file on disk, with Undo and Redo (Ctrl+Z, Ctrl+Shift+Z).
  Ctrl+S writes a new copy next to the file, showing its progress, after
  checking there is room for it, then swaps it in: a 2.5 GB log saves in
  seconds. Leaving with changes still asks first (MLG-712).
- **The Panorama's Notes tile opens HyprNote** — with no command set, the
  tile starts a new note in HyprNote (a tab if HyprNote is already on that
  workspace), with HyprNote's icon. A command you set still wins; clear it
  to go back to HyprNote (MLG-726).
- **HyprNote file explorer** — a built-in plugin, written with HyprFiles'
  components: the notes pane gains a “Files” tab (`Ctrl + Shift + E`) with
  a folder tree, the same file icons as HyprFiles and the desktop, and the
  current file shown. Its root follows the current file, or stays where you
  put it (↑, “Use as root”). A click opens a file in a tab; right-click to
  create, rename (open tabs follow), move to the trash, copy the path or
  show it in HyprFiles. Drag a file from the tree to another application,
  and drop files on HyprNote to open them — dropping from HyprFiles did
  nothing before. It can be turned off in the Plugins tab (MLG-720 to 722).
  HyprFiles' icon lookup (design, then icon theme) now lives in
  `hyprdesk-files`, shared by both (MLG-719).
- **Explorer navigation in HyprNote** — back, forward, parent folder, home
  folder and reload buttons head the Files tab, with tooltips, and greyed
  out when they would do nothing; `Alt + ←/→/↑`, `Alt + Home` and `F5` do
  the same when the pane has the focus (MLG-723).
- **HyprFiles' search in HyprNote** — a third “Search” tab
  (`Ctrl + Shift + H`) searches under the explorer's root with the same
  query language as HyprFiles: words in names, `ext:`, `type:`, `path:`,
  `content:`, `size:`, `modified:`, `OR`, `NOT`, quotes, secrets and
  caches never searched. Results come as they are found; `content:` lists
  the matching lines, and a click opens the file in a tab at that line, the
  word selected. A folder found becomes the explorer's root. The query
  language moved from HyprFiles to `hyprdesk-files`, shared by both
  (MLG-724).

- **Syntax colors in HyprNote** — JSON, YAML, XML, INI and TOML files (and
  systemd units, `.desktop` files, `Cargo.lock`…) are colored as you type:
  keys, strings, numbers, booleans, comments, tags and attributes, sections.
  They open in a monospace font, and the `.md` / `.txt` button gives way to the
  name of the format: a `config.yml` is never renamed `config.md` (MLG-707).
- **Line numbers in HyprNote** — the “Line numbers” button shows them in a
  margin, facing the first row of each line when it wraps; the cursor's line
  stands out. The choice is kept (MLG-708, MLG-709).
- **Wrap or not in HyprNote** — the “Wrap lines” button: off, long lines
  scroll sideways (touchpad, Shift + wheel) and the view follows the cursor
  (MLG-710).
- **Ask LYRA in HyprNote** — the “LYRA” button opens a panel to talk with LYRA
  about the open document, or its selection: summarize, explain, proofread,
  translate, continue, or any question. A change LYRA makes comes back as a
  suggestion, shown line by line, that you apply (one `Ctrl + Z` undoes it) or
  discard; nothing is written behind your back. The question goes to the AI
  service chosen for “HyprNote” in Settings → AI → Other AI services (LYRA by
  default), or straight to LYRA without hyprdesk (MLG-715, MLG-716).
- **Lua plugins in HyprNote** — like HyprTerm's: files in
  `~/.config/hyprnote/plugins` on the `hn.*` API (read the document, describe a
  panel, suggest changes, ask the AI), each with the permissions it shows; a
  user plugin waits until it is turned on in the “Plugins” tab. “Ask LYRA” is
  itself a plugin, written on that API (MLG-713, MLG-714).
- **Zoom in HyprFiles** — `Ctrl` + wheel, `Ctrl` + `+` / `-` / `0`, or the
  slider at the end of the status bar change the size of the icons in the grid
  (32 to 192 px), and of the rows in the list and the columns; the selected
  item stays in place, and a large enough list shows thumbnails. In the gallery
  and Quick Look, the picture itself grows, up to 8 times, around the middle of
  the view (MLG-699).
- **Every application in the installer** — HyprFiles, HyprTerm, HyprPerf,
  HyprStore, HyprNote and HyprCalc each have their own checkbox in the setup
  assistant (a new “Applications” page) and their own option
  (`--hyprterm` / `--no-hyprterm`…); `--no-apps` installs the desktop alone
  (MLG-700).
- **Resizable columns in HyprPerf** — in the Processes tab, drag the line
  before a column to change its width (the name takes what is left);
  double-click it to restore the default. The widths are kept in
  `~/.config/hyprperf/colonnes.json`. A long name is now cut at the edge of its
  column instead of running over the next ones (MLG-705).

### Changed

- **HyprNote tabs and windows** — a file opened while a HyprNote window is
  on the current workspace becomes a tab in that window; on another
  workspace it opens a new window. A file already open brings its window and
  tab forward instead of opening twice. Tabs: `Ctrl + T`, `Ctrl + W`,
  `Ctrl + Tab` / `Ctrl + Shift + Tab` (or `Ctrl + Page Down / Up`), the
  “Tab” button of the notes list; each tab keeps its text, undo history and
  search, and quitting asks about every tab with unsaved text (MLG-718). One
  more window: `Ctrl + Shift + N`, the “Window” button, the launcher's
  “New Window” action or `hyprnote --new-window` (MLG-717).
- **HyprNote opens text files by default** — text (`.txt`, `.ini`), Markdown,
  YAML, JSON, XML, TOML, CSV, TSV and log files open in HyprNote, which now
  declares them all. The installer makes it their default editor only where
  none was chosen: an editor set in a `mimeapps.list` (yours or the
  administrator's) stays, and is named in the summary. Before, the
  application that opened text and Markdown files stayed in every case.
  Uninstalling hyprdesk removes these defaults (MLG-706).
- **One package per application** — the `hyprdesk` package (deb, rpm, Arch) now
  holds the desktop alone. The applications come as `hyprfiles`, `hyprterm`,
  `hyprperf`, `hyprstore`, `hyprnote` and `hyprcalc`, which also install without
  the desktop; `hyprdesk-apps` is gone, replaced by the last two. **When
  updating by hand, install the packages of the applications you use along with
  `hyprdesk`**: updating `hyprdesk` alone removes HyprFiles, HyprTerm, HyprPerf
  and HyprStore (MLG-700).
- **Packages tested one by one before a release** — on Debian, Ubuntu, Fedora,
  Arch and openSUSE, each package is installed alone on a bare system, checked
  and removed, then all of them together; a failure stops the release
  (MLG-700).
- **Applications on openSUSE** — their rpm packages ask for libraries rather
  than Fedora package names, and install there too (MLG-700).

### Fixed

- **Packages refused on Fedora 43, Debian 13 and Ubuntu 24.04** — the release
  packages asked for glibc 2.43; they are now built on Debian 13 and ask for
  2.39. Hyprland 0.57 is still needed (MLG-691).

- **Copy and drag between any applications** — files copied in HyprFiles (or
  with “Copy file” on the desktop) now paste into Flatpak applications, which
  get access to them through the document portal, and Nautilus and Dolphin
  know whether they were cut or copied. Cut files from Dolphin move instead of
  being copied, and files dropped or pasted from a sandbox arrive with a path
  that opens. Files copied in a Qt application paste as paths in HyprTerm and
  in text fields, text dragged from any application onto HyprTerm is typed
  at the prompt, and old X11 applications find a text type they know. An
  application that stops answering no longer freezes the window you paste
  into (MLG-643).
- **Lock screen frozen after suspend** — when the NVIDIA driver lost work on
  waking, the lock screen could freeze and leave no way back into the session.
  It is now replaced within about ten seconds by one drawn without the graphics
  card; the session stays locked throughout (MLG-698).

- **JSON in HyprNote shown without colors** — three causes. A backup copy
  such as `credentials.json.avant-cle` opened as plain text: an unknown
  suffix now lets the extension before it speak (`.bak`, `~`, `.j2`…). Keys
  took the theme's accent, which a warm theme makes almost the color of the
  text: syntax colors now come from the theme's terminal colors, as in
  HyprTerm (blue keys, green strings, magenta numbers). And a theme change
  left the open note in the old colors (MLG-725).

- **Panorama pages without overlapping panes** — a page saved with one pane on
  top of another (the clock over a full-screen weather pane) is separated when
  read: the larger pane shrinks to the biggest part the other leaves free (the
  weather keeps the right of the screen). In Settings → Panorama → Pages, the
  position and size sliders stop at the edge of the neighbouring panes, so a
  pane can no longer be pushed over another (MLG-615).
- **Packages installed from an up-to-date list** — the setup installed
  packages from the list of the last update: weeks old, it named versions the
  mirrors no longer had, and every optional dependency failed (“failed
  retrieving file”). The list is now refreshed once, before the first package
  installed; on Arch, which does not support partial upgrades, that means a
  full `pacman -Syu`, as the assistant says (MLG-704).
- **The setup hands the polkit agent to hyprdesk** — polkit accepts one agent
  per session, and another one (polkit-kde, hyprpolkitagent…) left the hyprdesk
  one waiting: the report only said “held by”. A new “Polkit agent” step finds
  what starts the other agent — a line of `hyprland.lua` or of a file it loads
  (such as `ui/startup.lua`), an enabled `--user` service — turns it off, stops
  the running one and checks that the hyprdesk agent took over; uninstalling
  puts it all back. `--keep-polkit-agent` keeps the other agent, and
  `hyprdesk polkit-take --dry-run` tells what would change (MLG-703).
- **`Ctrl` + digits in HyprFiles on a French keyboard** — `Ctrl` + `1` to `5`
  did nothing unless Shift was held; the digit row and the numeric keypad now
  work (MLG-699).
- **File names in the HyprFiles grid** — long names were cut at both ends; they
  are now shortened to the width of their cell and keep their ending (MLG-699).
- **Login screen on small screens** — from 640×480 up, the name, the password
  and the messages are always visible, whatever the place of the form and the
  text size. The clock shrinks, then gives way, along with the logo; the power
  buttons move under the form instead of sliding beneath it. At 640×480 the
  password field used to fall outside the form (MLG-702).

## [0.5.1] - 2026-12-17

A maintenance release. The 0.5.0 packages did not start on Arch and Fedora
unless an old library was there; these do. Full desktop mode now installs on
OpenRC, the login screen also works where greetd uses another account than
Arch does, and the desktop recovers by itself when the NVIDIA driver does not
come back from suspend.

### Added

- **Full desktop mode on OpenRC** — `install.sh`, `uninstall.sh` (with
  `--restore`) and `packaging/greeter` set up the hyprdesk login screen and
  give the previous login manager back there too. A greetd that runs another
  greeter is no longer mistaken for the hyprdesk screen, and cage is no longer
  required next to Hyprland (MLG-656).
- **File index capped without systemd** — with elogind, the index daemon now
  enters a group of its own in the session and gets the same processor and
  memory caps as under systemd, as soon as HyprPerf groups are active (MLG-688).
- **Warning about consoles that log in by themselves** — when a console opens a
  session and starts Hyprland on its own, the installer says so and names the
  file to change: it would start alongside the hyprdesk login screen (MLG-689).

### Changed

- **Login screen: refusals in plain words** — “Password rejected, try again.”
  instead of `pam_authenticate: AUTH_ERR`; an expired password or a closed
  account is told too (MLG-689).

### Fixed

- **Package that did not start on Arch and Fedora** — the published packages
  asked for `libcrypt.so.1`, which these distributions no longer ship by
  default: hyprdesk stopped with “cannot open shared object file”. The library
  is now looked up when a password is changed, whatever its version (MLG-690).
- **Login screen refused on Debian and Gentoo** — hyprdesk only knew the
  `greeter` account of Arch, and said a piece was missing. It now uses the one
  the greetd package created, `greetd` or `_greetd` included (MLG-689).
- **Desktop frozen after suspend** — when the NVIDIA driver lost work on
  waking, the daemon waited for it forever: the bar, the dock and the Panorama
  stayed frozen, and `hyprdesk restart` did nothing. hyprdesk now notices
  within about ten seconds and restarts by itself, and a requested stop or
  restart always completes (MLG-687).

## [0.5.0] - 2026-12-16

hyprdesk 0.5 runs without systemd: one startup line, `hyprdesk start`, serves
every init system, and the whole desktop, login screen and resource groups
included, has been tried on OpenRC (Artix). Two applications join it:
HyprNote, a notepad for plain text and Markdown, and HyprCalc, a scientific
calculator with graphs. In full desktop, windows can behave the Windows 11 or
the macOS way, with matching title bars and snapping by keyboard or mouse.
HyprTerm gains profiles, preferences, plugins and images, HyprFiles behavior
profiles and video thumbnails, the Panorama a YouTube module, and LYRA can
drive the whole desktop.

### Added

- **HyprNote and HyprCalc** — two new applications, each with its own
  repository. [HyprNote](https://github.com/jacquesh82/hyprnote) is a notepad
  for plain text and Markdown, whose notes are ordinary files.
  [HyprCalc](https://github.com/jacquesh82/hyprcalc) is a standard, scientific
  and graphing calculator, also usable from the terminal. The
  installer offers both, checked by default (`--no-note-calc` leaves them
  out); releases ship them as a separate `hyprdesk-apps` package. Your default
  application for text and Markdown files is kept (MLG-677, MLG-678, MLG-679,
  MLG-681, MLG-682, MLG-683).
- **HyprFiles behavior profiles** — Settings → Behavior sets HyprFiles up the
  hyprdesk, macOS or Windows 11 way in one click: shortcuts, default view and
  place of the path bar. Your own changes are kept for each profile, and
  “Restore this profile” brings its presets back. Existing settings stay as
  they are. In Open and Save dialogs, Enter now always confirms, even with
  the Finder shortcuts (MLG-647).
- **HyprFiles follows the desktop** — the “Same as the desktop” behavior takes
  the window profile chosen in hyprdesk (Settings → Windows → Style) and
  changes with it, in windows already open. New installs start with it;
  existing ones keep their profile until you choose it (MLG-648).
- **HyprTerm: profiles, preferences and a command palette** — `Ctrl + ,`
  opens a Preferences window for behavior, profiles (font, colors, cursor,
  program, starting folder), shortcuts, plugins and passwords; changes apply
  at once to open windows. `Ctrl + Shift + P` searches every command,
  `Ctrl + Shift + O` opens a tab or a pane with a profile. hyprdesk gets a
  Settings → Terminal page with the essentials, and `hyprterm config` does it
  all from a script (MLG-453, MLG-454).
- **HyprTerm plugins** — search in the history (`Ctrl + Shift + F`), an alert
  when a long command ends in a terminal you are not looking at, SSH hosts,
  containers, and copying commit ids, IP addresses or colors with a click.
  Write your own in Lua, sandboxed, with permissions you grant one by one
  (MLG-453).
- **GNU Screen sessions in HyprTerm** — `Ctrl + Shift + G` lists them: Enter
  resumes one in a tab, Shift + Enter in a pane, or start a new one (MLG-642).
- **Passwords in HyprTerm** — when `sudo` or `ssh` asks for one,
  `Ctrl + Shift + K` fills it in from the session keyring. HyprTerm refuses
  when nothing is asking, so it is never shown on screen (MLG-447).
- **Images and larger text in HyprTerm** — the kitty graphics protocol, with
  animations (`kitten icat`, `yazi`, `timg`), and text sizing (OSC 66)
  (MLG-455).
- **Drive HyprTerm from a script** — `hyprterm @` lists, opens, reads and
  types in terminals. It is off until you allow it in Preferences → Behavior,
  with a password if you want one (MLG-455).
- **LYRA knows the whole desktop** — it can now arrange windows, take
  screenshots, manage notifications, themes, backups and the Panorama, go
  back in the configuration history, find files, and set up HyprTerm. Reading
  or typing in a terminal and anything that replaces settings always asks you
  first. Needs the matching version of mindlog.hyprland_tools (MLG-644).
- **Window styles: Hyprland, Windows 11 or macOS** — Settings → Windows →
  Style picks how windows behave, with presets for what brings a window to
  the front, what the first click does, title bars, edges and snapping. The
  Windows 11 and macOS profiles open every workspace in full desktop; with
  the Hyprland profile, a workspace in full desktop now behaves the
  Windows 11 way by default (macOS and your previous settings, “My
  settings”, are one click away). Tiled workspaces are never touched, nor are
  the bar, dock, theme and wallpaper. Each style keeps your changes, and
  Restore gives its presets back (MLG-631).
- **Title bars that match the window style** — in full desktop, Windows 11
  puts the title on the left and minimize, maximize, close on the right;
  macOS puts red, yellow and green dots on the left, with a centered title.
  A double click on the title bar maximizes. A list in Settings → Windows →
  Style turns the bar off for applications that draw their own. New windows
  leave room for their title bar (MLG-632).
- **Snap windows with the keyboard** — in full desktop, the arrow keys send
  a window to a half, a quarter, maximized, and back to its previous size:
  Super + arrows with the Windows 11 style, Ctrl + Super + arrows with macOS.
  On a tiled workspace the same keys move to the next window, or swap with
  it. Each style also brings its own keys (Alt + Tab, Alt + F4; or Super + W,
  Super + H), only where your Hyprland configuration has nothing: the others
  are listed in the Style tab with a Take button. With Windows 11, the window
  switcher also shows minimized windows. New commands: `hyprdesk window snap
  <left|right|up|down|restore>` and `hyprdesk window hide` (MLG-633).
- **Snap windows with the mouse** — in full desktop, drag a window by its
  title bar to the left or right edge for a half, to a corner for a quarter,
  to the top to maximize it: the area lights up before you let go. Drag it
  away and it takes its previous size back, title bar under the pointer. It
  needs the Hyprbars built by hyprdesk, which rebuilds it once by itself;
  the window edges option in the Style tab turns it off (MLG-634).
- **YouTube module in the Panorama** — follows one channel: views gained,
  pace of each video, engagement, publishing rhythm, and every video
  compared with the median of its format (videos and Shorts apart), with a
  list sorted by date, views, pace or engagement. It works without an
  account, from the channel's public feed (15 latest videos); an optional
  YouTube Data v3 key, entered in Settings → Plugins → Modules → YouTube,
  adds subscribers, channel views, comments, the 50 latest videos and the
  next milestone. Gains are computed from readings kept on the computer
  (MLG-619).
- **The installer offers the programs of the Network, Bluetooth and power
  widgets** — one question, checked by default, in both setup assistants
  (`--widget-deps`, `--no-widget-deps`). It installs NetworkManager, BlueZ,
  power-profiles-daemon and brightnessctl, then starts their services, with
  systemd or OpenRC. NetworkManager is left out when another program already
  runs the network. The deb and rpm packages now recommend these programs
  instead of suggesting them; on Arch, where `bluez` was missing from the
  optional dependencies, the package prints the command (MLG-645).
- **`hyprdesk power <suspend|hibernate|reboot|poweroff>`** — asks logind, or
  elogind, over D-Bus. The Panorama shortcuts, the Stream Deck keys, the
  Session widget and the idle settings now use it; commands already saved as
  `systemctl suspend` keep working (MLG-625).
- **`hyprdesk start`: hyprdesk supervises itself** — one startup line for
  every init system. It restarts the daemon after a crash and runs wayvnc, so
  restarting the daemon no longer cuts a VNC connection. `hyprdesk restart`
  restarts the daemon, `hyprdesk logs [-f]` shows its log (MLG-626).

### Changed

- **HyprFiles: double-clicking an image or a video opens its default
  application again** — Quick Look took its place (MLG-595), so *Always use
  for this file type* seemed to do nothing. The setting is gone; Space still
  opens Quick Look (MLG-641).
- HyprFiles: the menu of a file lists its default application first, in bold,
  as does *Open with…* (MLG-641).
- **hyprdesk starts without systemd** — the installer writes one line,
  `hl.exec_cmd("<path>/hyprdesk start")`, and replaces the one of earlier
  versions. The user services of hyprdesk, its portal and LYRA's tool server
  are no longer needed: D-Bus starts the portal, hyprdesk runs the tool server.
  A startup line you wrote yourself keeps working: `hyprdesk.service` stays for
  one version and runs `hyprdesk start`. The log is now `hyprdesk logs`
  (MLG-627).
- **hyprdesk runs on OpenRC** (tried on Artix, with elogind) — printer
  discovery, remote control and the firewall state use `rc-service` and
  `rc-update` there, the date page reads the time zone itself, and `hyprdesk
  doctor` gains a “Host system” section (MLG-628).
- **hyprdesk login screen on OpenRC** (tried on Artix) — Settings → Login
  screen installs it, switches to it and goes back, to the previous login
  manager or to the console login. The session opens with a D-Bus session bus
  even where the system starts none. cage is only installed when Hyprland is
  missing, and Hyprland's news window no longer opens on the login screen
  (MLG-655).
- **GPU driver kept for boot on OpenRC** — the `gpu` widget can keep its choice
  for the next boots there too: hyprdesk installs `/etc/init.d/hyprdesk-gpu`,
  which runs before the login screen (MLG-654).
- **HyprPerf: groups and rules without systemd** — where systemd does not run,
  HyprPerf manages cgroups v2 itself: one group per application, caps, freeze,
  stop, presets, rules, foreground boost and memory guard. `hyprdesk-helper
  cgroup delegate` hands the user the cgroup of their own elogind session;
  polkit allows it without a password for the active session, so accounts
  without administrator rights have groups too. Groups are kept in
  `~/.config/hyprperf/groupes`. With systemd, its user manager still does the
  work, since it owns that tree.
- **Automatic backups are launched by hyprdesk**, not by a systemd timer: a
  missed one is caught up when the session opens. The timer and the wayvnc
  unit of earlier versions are taken over, then removed (MLG-626).
- **No more `busctl`, `systemd-inhibit` or `systemctl suspend`** — hyprdesk
  talks to D-Bus and logind itself, a first step towards running without
  systemd. The lid and video inhibitors are taken again when logind restarts
  (MLG-624, MLG-625).
- **Settings: everyday settings first in Bar, Launcher, Theme and Backup** —
  fine-tuning (bar shape, margins, layer and colours, launcher dimensions,
  per-surface material and opacity, backup exclusions and retention) now
  belongs to the advanced settings, folded at the bottom of each page. In the
  basic configuration, the foot of a pane names what it hides and shows it in
  one click (MLG-620).
- **HyprFiles talks to the keyring directly** — passwords of remembered network
  connections no longer go through `secret-tool` (package `libsecret`):
  HyprFiles speaks to the Secret Service itself, over an encrypted session.
  Passwords already saved are found as before, and a locked keyring now leaves
  two minutes to answer its prompt (MLG-447).

### Fixed

- **HyprFiles shows a picture from each video instead of a generic icon** — in
  the Icons and Gallery views, as it already did for images. Needs
  `ffmpegthumbnailer` or `ffmpeg` (MLG-686).
- **HyprFiles: videos and large animated images no longer flicker in Quick
  Look** — each image reached the graphics card one or two frames late and
  left a blank in the meantime (MLG-640).
- HyprFiles: *Always use for this file type* also applies when hyprdesk had
  already set another application for that type (MLG-641).
- **HyprFiles gives back the memory of a preview you closed** — closing Quick
  Look or Get Info kept the preview loaded, up to 384 MiB for an animated
  image, and kept redrawing the window at the pace of the animation. A long
  animation is now also kept within 192 MiB by showing it smaller, instead
  of being cut short (MLG-636).
- The colour of the media widget no longer decodes every cover again at each
  reading when two players are open (MLG-637).
- A wallpaper that cannot be read is tried, and reported, once until the file
  changes, instead of again at each workspace change (MLG-638).
- Switching windows could leave the keyboard with the previous window: the
  switcher now waits until its card has closed (MLG-633).
- The first window opened on an empty full desktop, for instance a terminal
  from a Hyprland shortcut, now gets the keyboard (MLG-633).
- `hyprdesk quit` in full desktop gives back Hyprland's focus options and
  unloads the title bars; toggling full desktop quickly, or restarting after
  a crash, no longer leaves windows without their title bar (MLG-632).
- A maximized window is no longer remembered as a place you chose (MLG-633).
- `hyprdesk preview` no longer loads the title bars into the running Hyprland
  session, where they stayed on every window (MLG-685).
- **The password window takes the keyboard as soon as it opens** — its field
  was focused before it existed, so a click was needed first (MLG-628).
- **HyprPerf no longer offers to end a group that holds the session** — “End
  the application” on the background group of Hyprland would have closed
  everything (MLG-628).
- **No more warnings in the bar on a first start** — the Network, Bluetooth
  and Battery widgets hide when NetworkManager, bluetoothctl or
  power-profiles-daemon is absent, instead of reporting an error; on Debian
  and Ubuntu, Night light, Capture and On-screen keyboard did it too. Plugins
  get `hd.has("program")`. The starting desktop now offers HyprTerm and
  HyprPerf, which come with hyprdesk, instead of kitty and htop. bsdtar, 7z,
  lspci, openssl and pactl join the optional dependencies (MLG-635).
- **HyprFiles, HyprTerm: pasting works again after a window is closed** —
  once the first window of the application was closed, nothing could be
  pasted into the search field, the address bar or any other field until it
  was restarted: Hyprland sent the clipboard to the drag-and-drop connection
  instead. In HyprFiles, Ctrl+L or Ctrl+F followed by Ctrl+V without
  releasing Ctrl now pastes into the field, not into the folder (MLG-621).
- **Hyprbars comes back on its own after a Hyprland update** — a Hyprland
  package rebuilt under the same version number (0.57.2-2 → 0.57.2-3)
  refused the title bars plugin (“Version mismatch”), while `update.sh`
  reported it up to date. hyprdesk now builds the plugin itself, without root
  or `hyprpm`, as soon as Hyprland's headers change, and keeps one copy per
  Hyprland ABI; `update.sh` compares the ABI too (MLG-622).
- **Full desktop: a launched program comes to the front** — its window takes
  the focus and the pointer moves onto it, instead of staying on the icon and
  giving the keyboard back to the window below. An application that was
  already open brings its window back the same way. `cursor:no_warps` is
  respected (MLG-623).
- **HyprFiles comes to the front when asked for again** — opening a folder
  from the desktop, the dock or another application while HyprFiles was
  already open added a tab to a window left behind the others, without the
  keyboard. Its window now comes to the front with the focus and the pointer
  on it (`cursor:no_warps` is respected) (MLG-623).
- **Bar: the urgent-window diamond shows up** — Hyprland announces an urgent
  window without the `0x` of its address, which never matched a known window
  (MLG-623).
- **Memory no longer fills up while the screens are off** — hyprdesk kept
  drawing on screens turned off and rebuilt its image buffers about once a
  second, until the system killed it. Nothing is drawn on a screen that is
  off; everything is redrawn when it comes back (MLG-630).

## [0.4.0] - 2026-12-15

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

### Added

- **Settings layout: six ways to arrange Settings** — a drop-down in the
  Settings header (and `settings_layout` in `hyprdesk config`) picks how the
  fifty panes are reached: the original grouped list (default), a home
  page with status tiles, recent panes and categories (Windows 11), one
  collapsible category at a time (macOS, One UI), three levels — home,
  category, pane — with a back link (iPhone, Android), an icon grid where
  search lights up matching panes (classic System Preferences), or an icon
  rail with search first (GNOME, KDE). All but the list sort the panes into
  the same nine categories (MLG-616).
- **Settings → Remote desktop: let another machine take control** — a new
  pane in the General group lets another machine on the local network see
  the screen and, if you allow it, type and click for you, through one of
  two servers, one at a time. **wayvnc** (VNC, ISC licence, the default)
  runs as a user service kept by hyprdesk (`hyprdesk-wayvnc.service`),
  always encrypted (TLS with a self-signed certificate whose fingerprint
  the pane shows, or RSA-AES), with your session password (PAM) or a
  dedicated VNC password as approval, an optional view-only mode and a
  choice of shared screen; connected machines are listed and can be
  disconnected. **RustDesk** (AGPL-3.0) goes through hyprdesk's
  RemoteDesktop portal, so each session meets the “Remote control” card
  and shows in the Bar with **Stop**; hyprdesk keeps it on the local
  network only (direct IP, no public ID or relay server) and sets its
  approval: on-screen acceptance, password, or both, plus the permanent
  password. RustDesk is configured as root through a new `remote` family of
  `hyprdesk-helper` (one administrator prompt per change, the password
  passed on standard input, never on a command line). `wayvnc` and
  `rustdesk` are new optional dependencies (install, update, `hyprdesk
  doctor`, packages), and doctor's “Remote control” line tells which
  server is on (MLG-607).
- **HyprTerm: a log for freezes and crashes** — launched from the
  launcher, HyprTerm left no trace when it froze or stopped after a
  resume from suspend. It now keeps
  `~/.local/state/hyprterm/hyprterm.log`: warnings and errors from the
  graphics stack (surface lost, presentation timing out), any panic with
  its location and stack, each resume from suspend, and any message that
  blocks the server for more than two seconds (MLG-612).
- **HyprTerm: split a tab with the active one** — a tab's menu offers
  *Split with “title”*: the clicked tab's panes join the tab that was
  active, beside its current pane when both halves keep at least 40
  columns, below it otherwise. Its terminals keep running, and the merged
  tab becomes the current one with the joined pane focused (MLG-608).
- **HyprTerm: tab menu without switching** — right-clicking a tab opens
  its menu but leaves the current tab in place (only a left click selects
  a tab); the menu's moves, split, detach and close act on the clicked
  tab, shaded while its menu is open (MLG-610).
- **HyprTerm: drag a tab onto another to split them** — in the tab bar,
  holding a dragged tab over the middle of another tab outlines it in the
  accent colour; released there, the dragged tab joins it as with *Split
  with* (beside, or below when too narrow). Past the middle, on the far
  side, tabs still swap places as before (MLG-611).
- **Panorama: Cinema mode** — in the Video profile, a *Cinema mode* button
  in the Platforms column measures the picture's real format (black bars
  left out, snapped to 4:3, 16:9, 1.85, 2, 2.2, 2.35, 2.39 or 2.76), then
  gives the player that format over the strip's full height: a 2.39:1 film
  grows from 800×450 to 1076×450 on a 1600×450 strip, nothing cropped.
  Around it the strip turns black, with only a close cross in the corner;
  a tap beside the video, or the cross, brings the layout back (MLG-606).
- **HyprFiles Quick Look: drag a zoomed picture** — once zoomed in, the
  picture follows the pointer when dragged (open then closed hand cursor);
  the scroll bars still work (MLG-605).
- **HyprFiles Terminal plugin** — *Open in terminal* becomes a plugin
  (Plugins panel): on the background menu and now on a folder's menu, with
  the terminal of your choice: like the desktop (HyprTerm by default),
  any installed terminal among eleven known ones (HyprTerm, kitty,
  Alacritty, foot, WezTerm, Ghostty, GNOME Console, GNOME Terminal,
  Konsole, Xfce Terminal, xterm), or a command of your own. Each known
  terminal gets the folder and the program to run through its own options,
  so single-instance terminals open in the right folder; terminal
  applications (`Terminal=true`) open there too (MLG-593).
- **HyprFiles Quick Look plays videos and animations** — sounds and videos
  start on their own when Quick Look opens (and stop when it closes); a
  click on the picture plays or pauses; animated GIF, APNG and WebP images
  loop at their own pace (up to 600 frames) in Quick Look and the
  inspector, while thumbnails stay still (MLG-603).
- **HyprFiles: Undo and Redo** — every undoable operation now records
  reversible steps: created, copied, linked or archived items go to the
  Trash when undone (instead of being deleted, so nothing is lost and they
  can be redone), moves and renames go back, items moved to the Trash are
  restored, tags are set or removed again, and copied folders can be undone
  too. *Redo* (Ctrl+Shift+Z or Ctrl+Y) redoes what *Undo* (Ctrl+Z) just
  undid; both appear in the main menu and the background menu while there
  is something to undo or redo; 32 levels each (MLG-602).
- **Drag and drop with every kind of application** — files dragged out of
  HyprFiles (or HyprTerm) are offered as a URI list, its KDE variant, plain
  text (one path per line, for editors, terminals and chats) and through the
  portal's file transfer (`application/vnd.portal.filetransfer`), so
  Flatpak applications can read them outside their sandbox; copy, move and
  ask are all allowed, so targets that only move (or ask, like KDE) no
  longer refuse the drop. Drops received from other applications accept
  KDE URI lists, Firefox links and text made of existing paths, and an
  *ask* drop is resolved as a copy. Each step is traced in
  `$XDG_RUNTIME_DIR/hyprdesk-dnd.log` (`HYPRDESK_DND_TRACE=0` turns it off)
  (MLG-599).
- **Open and Save dialogs sit over their application** — the HyprFiles
  chooser is centred over the calling window, attached to it (xdg-foreign)
  and modal (xdg-dialog) when the application asks for it. The vendored
  `iced_winit` now exposes each window's `xdg_toplevel`
  (`iced_winit::platform::wayland::xdg_toplevel`, proposed upstream). A new
  setting, *Settings → Applications → Background* (`dialog_backdrop`:
  `blur`, the default, `dim` or `none`), blurs or dims the desktop behind
  portal dialogs (MLG-600).
- **HyprFiles: Recent** — a *Recent* place lists the files shared with GTK
  (`recently-used.xbel`, also KDE Frameworks 6) and older Qt/KDE
  applications (`RecentDocuments`), newest first. Files opened in HyprFiles
  or chosen through the dialog are recorded there, so iced applications get
  a recent list too; nothing is recorded when *remember recent files* is
  off. The portal's own dialog reads both lists (MLG-600).
- **HyprFiles: search by path** — typing part of a path in the search
  (`prod/lora/madison/modeles/`) finds it: the index first, otherwise a
  breadth-first walk of folders only, shallowest first; a trailing `/`
  means the folder itself, otherwise the last name is a beginning; case is
  ignored, and `/`, `~/`, `./` anchor the path (MLG-601).
- **HyprPerf: what is causing pressure** — clicking the health badge
  (*Under pressure*, *Saturated*, now ending in ›), the Pressure curve or its
  *What is causing pressure?* button opens a panel on the resource the
  machine waits for most (memory, CPU or disk; switchable). Applications
  (systemd scopes) and processes are ranked on it — memory counts RAM plus
  swap, what ending them gives back — with each application's own stall
  time. *End* stops an application through systemd (or SIGTERM to its
  processes), and ends or kills (after confirmation) a process; Hyprland,
  the desktop, systemd and HyprPerf itself are protected, and the session
  scope is never ended in one click. `hyprperf --pressure` opens it
  directly; Escape or a click outside closes it. Nothing moves under the
  pointer: the panel keeps its size, rows keep their height, and the order
  freezes while the pointer is on it (an ended row stays, marked ended,
  instead of shifting the next ones) (MLG-589).
- **HyprFiles: path bar and status bar, two blocks** — the status line
  under the path is now its own block in Layout mode: the path bar (path,
  operations in progress) and the status bar (content, selection, hidden
  files, sort, free space) each go to the top or the bottom, in any order.
  A layout saved before keeps its look: the status bar sits right after
  the path bar (MLG-591).
- **Open and Save dialogs are HyprFiles** — when HyprFiles is installed,
  the file dialog of every application (hyprdesk portal, FileChooser) is a
  HyprFiles window: favorites and XDG folders, volumes to mount, network
  places, tabs, the four views, Back/Forward, the clickable path, search,
  tags, Quick Look, New folder and the keyboard shortcuts, with the dialog
  bar at the bottom: file name (Save), the application's filters and
  options, Cancel and Open/Save/Select. A file opened (double-click,
  Enter) is chosen; with nothing selected, Enter validates the name or the
  folder shown; Escape cancels; replacing a file asks first. The window
  floats, opens in the folder the application asks for, and a running
  HyprFiles takes the request (otherwise one starts for it and quits with
  it). If the application gives up, the window closes. Without HyprFiles,
  or if it does not answer within 2 s, the previous dialog takes over;
  `HYPRDESK_FILECHOOSER=carte` keeps it. Contract in
  `hyprdesk_files::chooser`, shared with the portal (MLG-597).
- **HyprFiles: double-click an image or a video for Quick Look** — on by
  default, a new setting (Settings, *Double-click an image or a video: Quick
  Look*) opens images and videos in Quick Look instead of their default
  application, from a double-click or Enter; when Quick Look is already
  open, it simply follows the item. Sounds and documents keep their
  application; Open with stays in the menu (MLG-595).
- **HyprFiles: archive view** — with the Compression plugin on,
  double-clicking an archive (or pressing Enter on it) opens it in its own
  window instead of extracting it straight away: its content as a tree with
  sizes and dates, folders to unfold, boxes to tick. *Extract selection*
  takes only what is ticked (a ticked folder takes its content), *Extract
  all* takes everything, into the folder typed or picked with *Choose…*
  (the desktop folder chooser), by default the archive's own folder. An
  archive with encrypted names asks for its password before showing
  anything; one with encrypted content asks for it next to the destination.
  Quick Look and gallery mode show the same tree, read only, with *Open
  archive…*; Get Info sums it up. Extract here stays in the context menu,
  archive managers in Open with; with the plugin off, the default
  application of the type opens it, as before (MLG-590, MLG-592).
- **HyprFiles: Compression plugin, with encryption** — Compress… and Extract
  here become the Compression plugin (on by default, in Plugins). Formats:
  .zip, .7z, .tar.gz, .tar.xz, .tar.zst, .tar.bz2 and .tar; extraction also
  reads .rar and the other usual tar variants. "Encrypt with a password"
  (password and confirmation) makes a .zip in AES-256, or a .7z in AES-256
  with encrypted file names; other formats are greyed out meanwhile.
  Extracting an encrypted archive asks for its password, says when it is
  wrong and asks again; other archives of the same batch go on. Encryption
  uses 7-Zip (`7zip`), which receives the password on its standard input,
  never on its command line; without it the switch says what to install
  (MLG-586).
- **HyprFiles: status bar** — under the path, a status line shows the
  folder's content (folders and files, or what is happening: loading,
  partial results, a message), the selection with the size of its files,
  then hidden files shown or hidden and the sort (both clickable), and the
  free space of the volume with a usage gauge, red past 90 % (MLG-585).
- **HyprFiles: Actions in Get Info** — Get Info ends with an Actions
  section listing what can be done with the item (open, open with, Quick
  Look, cut, copy, rename, compress or extract, tags, links, backup, move to
  Trash…), the same as the right-click menu, as compact buttons grouped
  like the menu. Get Info content no longer runs under its scroll bar
  (MLG-584).
- **HyprFiles: Checksums plugin** — Get Info on a file gains a Checksums
  section: "Compute checksums" reads the file once per algorithm, in
  parallel, and shows MD5, SHA-1, SHA-256 and SHA-512; a click copies one.
  Paste a checksum (alone, as a `sha256sum` line or `sha256:` prefixed) to
  verify it: the algorithm is recognised by its length and the result says
  Matches or Does not match. Pasting starts the computation; changing the
  selection stops it. On by default, switchable in Plugins. The Get Info
  window no longer repeats its own title (MLG-582).
- **HyprFiles: Home folder button** — a house button after "Parent folder"
  in the toolbar opens the home folder, highlighted when you are already
  there; Alt+Home does the same in every shortcut set (MLG-580).
- **HyprFiles: clickable path in Get Info** — each folder of the Path field
  is a link: a click opens that folder with the next step of the path
  selected, and a click on the item's name opens its folder with the item
  selected. The Get Info window closes, and the path wraps between its
  folders (MLG-579).
- **Quick Look: set the default application from "Open with…"** — the
  menu now starts with a "Set as default application" checkbox showing the
  file type (`image/png`…). Tick it, then pick an application: the file
  opens with it, and it becomes the default for that type in
  `hyprdesk-mimeapps.list`, as the portal's "Always open with" does. The
  box is unticked each time the menu opens, and absent for an unknown type
  (MLG-578).
- **HyprFiles: resizable list columns, shown or hidden at will** — in the
  List view, drag the edge before a column header to widen or narrow it;
  double-click that edge to restore its width. Right-click the header (or
  open the Actions menu) to tick the columns to show: Size, Type, Modified,
  and two new ones hidden by default, Permissions (`drwxr-xr-x`) and Owner.
  The choice and widths are saved and shared by every window; when the
  window is too narrow, the rightmost columns still fold away (MLG-577).
- **HyprTerm: ghost text from history** — while a command is typed, the
  most likely continuation shows in grey after the cursor, as in a code
  editor: Right or End accepts it, Ctrl+Right accepts one word. It comes
  from past commands only (bash, zsh and fish histories, plus HyprTerm's
  own `history.jsonl`, which records each command with its directory):
  same directory first, then what usually follows the previous command,
  then the most recent; a command the shell did not find is no longer
  offered, and one typed with a leading space is never kept. Needs the
  shell integration (bash). Window menu → “History suggestion” turns it
  off (MLG-575).
- **HyprTerm: automatic shell integration for bash** — the login shell
  HyprTerm starts loads a small script that marks the prompt, the start of
  the input, the command being run and its exit status (OSC 133) and reports
  its directory (OSC 7), so HyprTerm knows exactly what is being typed. No
  user file is touched: the script lives in the runtime directory and comes
  through the environment; the usual startup files are still read and
  prompts rebuilt each time (starship) are handled. A command typed with a
  leading space is not reported. fish already emits these marks; other
  shells and `-e` commands get nothing. Window menu → “Shell integration”
  turns it off (MLG-574).
- **HyprTerm: completion while typing, and Ctrl+click to insert a word** —
  at the shell prompt, two typed letters open a list under the cursor with
  what can finish the word: files and folders of the current directory (or
  of the path being typed), `PATH` commands at the start of a line, and
  words already shown in the terminal (branch names, the file of an error
  message), most recent first. Down enters the list, Enter or Tab accepts,
  Esc closes; until a suggestion is chosen every key still goes to the
  shell, so its own completion and history are untouched. Ctrl+Space opens
  the list on demand. Ctrl+click on any word on screen inserts it at the
  prompt (links still open). Nothing is offered inside vim, less or a
  running program. The option lives in the window menu, “Completion while
  typing”, and is remembered (MLG-573).
- **HyprFiles: Open with, Compress and Extract in the context menu** —
  the menu of selected items offers up to three applications that open
  all of their types (“Open with Firefox”…), read from the installed
  `.desktop` files and the `mimeapps.list` chain, and “Open with…”, a
  searchable list of every application with “Always use for this file
  type”. “Compress…” asks for the archive name, the format following its
  extension (.zip, .tar.gz, .tar.xz, .tar.zst, .7z, with buttons to switch);
  “Extract here” unpacks an archive next to it, into a folder named after
  it when it holds several items. Both run as tracked operations that can
  be cancelled and never overwrite an existing name; Undo removes a new
  archive (MLG-564).
- **HyprFiles: rearrange the window by dragging its blocks** — Settings →
  Window layout → Arrange blocks… (also in the command palette) turns
  the window into a layout mode: each block shows its name and can be
  dragged to another edge or between two others. Files stay in the
  middle; the toolbar and status bar go to the top or bottom, the sidebar
  and inspector to the left or right, in any order, and the sidebar
  sections reorder the same way. Done or Esc leaves the mode, Reset
  layout goes back to the start; the layout is kept in `config.json`
  (MLG-563).
- **HyprFiles: Backspace goes up a folder, and keyboard shortcut sets** —
  Backspace opens the parent folder. Settings → Keyboard shortcuts also
  offers the shortcuts of Windows Explorer, Finder (⌘ read as Ctrl) or
  Nautilus; menus, toolbar tooltips and the guided tour show the keys of
  the chosen set, and Settings sums up its main ones (MLG-559).
- **News in the Panorama's central zone** — the video player of the
  Panorama gets a second page, News: swipe it sideways or tap the dots
  under it. It lists the latest headlines of RSS or Atom feeds, newest
  first, re-read every ten minutes; tapping one opens the article in the
  browser. A video that comes in takes the whole zone back. Feeds are set
  in Settings → Plugins → Modules → News (each one is read before it is
  added; Le Monde and franceinfo by default), or by a long press on the
  tile. News is also a module of the strip, of the side zone and of free
  compositions (MLG-558).
- **« Don't relocate a PiP or fullscreen video here »** — a checkbox under
  the keys of the Panorama's shortcuts block, Video profile (and in Settings → Plugins → Modules → Video
  zone): checked, a browser video switched to Picture-in-Picture or
  fullscreen stays in the browser instead of moving into the player, and
  unrecognised PiP windows are no longer offered (MLG-557).
- **HyprPerf, the system monitor of hyprdesk** — a new standalone binary,
  `hyprdesk-perfmon` (link `hyprperf`, launcher entry), next to HyprFiles
  and HyprTerm. Performance shows CPU (total, per core, speed,
  temperature), memory, disks, network, GPU and the kernel's pressure
  (PSI), summed up as Smooth / Under pressure / Saturated. Processes is a
  task manager: sort, filter, end, kill, suspend, resume, change priority,
  and see the group of each process. Groups shows the cgroup tree of the
  session with CPU, memory and pressure per unit, and tunes systemd user
  units for real: CPU limit and weight, memory high / max / protected,
  task limit, for this session or kept, freeze and thaw, stop, and new
  groups (slices) from presets. The system widget of the desktop and of
  the bar now opens HyprPerf, and the Panorama's task list gains « Open
  HyprPerf »; both read the same code as HyprPerf (MLG-524).
  `SUPER + ALT + Delete` opens it from anywhere (`keys.perfmon`, set in
  Settings → Shortcuts; `hyprdesk perfmon` on the command line).
- **LYRA suggests resource groups for this machine** — in HyprPerf's
  Groups tab, « Suggest groups with LYRA » sends a snapshot of the machine
  and of what runs on it (heaviest programs, pressure, existing groups and
  limits, delegated controllers) to the AI service chosen for « HyprPerf
  groups » in Settings → AI (LYRA by default, through the new
  `hyprdesk ai-ask`). Each suggestion is checked against the machine
  before it is shown (allowed properties only, limits bounded, every
  correction stated) and is created or dismissed by a click; nothing is
  applied on its own. `hyprdesk-perfmon snapshot` and `propose` give the
  same to LYRA in a conversation (MLG-525).
- **One scope per application, and rules** — the Launcher, the Dock, the
  desktop, the Panorama and `hyprdesk launch` start each application in its
  own systemd scope (`app-hyprdesk-<name>-<n>.scope`), so HyprPerf caps,
  freezes or stops it as a whole. HyprPerf's new Rules tab sends a program
  to a group (`firefox → browsers.slice`); groups created from LYRA's
  suggestions add their programs there. `hyprperf run <group> -- <command>`
  does the same from a terminal or a script. Rules live in
  `~/.config/hyprperf/config.json` (MLG-526).
- **HyprPerf's Processes tab by application** — one entry per window with
  its child processes, then background processes grouped by unit, as in
  GNOME's and Windows' task managers; « Go to window » and « End
  application ». List and Tree views are still there; outside Hyprland,
  where there are no windows to gather, the List comes first. A selected process
  shows its executable, folder, age, open files and, on demand, its
  environment (MLG-527).
- **Automatic resource care by the hyprdesk daemon** (Rules tab, each one
  can be turned off) — the focused window gets more CPU (weight 300,
  restored when the focus leaves); an application holding more than two
  cores for five minutes in the background raises a notification with Cap,
  Freeze, End and Ignore; applications (`app.slice`) are kept below the
  memory the desktop needs (`MemoryHigh`); in the power-saver profile,
  Background groups are capped at one core. Putting forgotten applications
  to sleep (lowest CPU weight, never frozen) is available, off by default
  (MLG-528).
- **24 hours of history in HyprPerf** — the daemon records CPU, memory and
  the heaviest groups once a minute; Performance shows the curve of the
  last 24 hours and what weighed most. HyprPerf now keeps one window:
  opening it again (shortcut, `--tab`) raises it on the tab asked for.
  Intel graphics cards (i915, xe) are shown too, their load estimated from
  their frequency. LYRA gets `hyprdesk_perf_snapshot`,
  `hyprdesk_perf_propose` and `hyprdesk_perf_open` (MLG-529).

### Fixed

- **Panorama: one row of page dots, in the centre** — with the Video
  profile, the player's own two dots sat in the centre while the
  carousel's sat under the platforms. Only the carousel's remain, in the
  centre; they move under the platforms while a video fills its zone.
  Swiping the empty player sideways still shows News (MLG-613).
- **Panorama: the platform tiles are centred in their block** instead
  of leaving the spare width on the right (MLG-614).
- **Panorama pages: an added zone no longer lands on another** — it
  takes the largest free space, or the largest zone gives it half its
  place (MLG-615).
- **HyprTerm: file paths open in HyprFiles** — Ctrl + click on a path in the
  output shows it in HyprFiles: a folder opens, a file is selected in its
  folder. A path broken across lines, by the terminal or by the program
  re-indenting its next line (Markdown lists), is put back together; a
  relative path resolves from the shell's folder, and a `:line:column`
  suffix is dropped. The pointer turns into a hand over it with Ctrl held,
  and the right-click menu offers *Show in HyprFiles* and *Copy path*.
  Before, only web addresses and OSC 8 links reacted (MLG-598).
- **Images that appeared only when the pointer moved** — in the Open dialog,
  the preview of a selected image waited for the pointer to leave the row.
  The GPU renderer loads images in the background and then asks for a
  redraw; the layer-shell and session-lock runtimes ignored that request,
  so the image stayed hidden until the next input event. They now redraw
  (and re-lay out, when asked) every surface, wherever hyprdesk shows an
  image: file dialog, Quick Look, panels, lock screen (MLG-596).
- **Desktop and HyprTerm frozen after waking from sleep** — after a suspend
  (NVIDIA driver), every frame of every surface waited one second before
  failing with a presentation timeout, forever: the launcher (Super+R) and
  the terminal shortcut did nothing, HyprTerm windows froze. The surface is
  now reconfigured after a failed presentation, as the lock screen already
  was (MLG-588).
- **HyprFiles: a disabled plugin leaves the command palette** — with
  Compression off, Ctrl+P no longer offers Compress… and Extract here, which
  did nothing anymore (MLG-587).
- **HyprFiles: "Always use for this file type" was out of sight** — in the
  "Open with…" window the switch sat below every other application; it now
  sits under the search field, with the file type it changes (MLG-581).
- **HyprFiles: the Get Info thumbnail shows in every view** — it only read
  the grid's thumbnails, made in Icons and Gallery views for visible items:
  in List view it stayed an icon, in Icons view it came late. Get Info now
  uses the current item's preview (the one Quick Look shows, loaded as soon
  as the panel is open) and falls back on the grid thumbnail (MLG-566).
- **HyprFiles: a double-clicked file opens in its own application** — a
  compressed `.blend` opened a file manager instead of Blender: `xdg-open`
  does not know hyprdesk, so it guesses the type from the content with
  `file`, which sees `application/zstd`. HyprFiles now picks the default
  application itself, from the type given by the name (as “Open with”
  does), and keeps `xdg-open` as a fallback (MLG-565).
- **HyprFiles: clicking a tag is instant** — a tag in the sidebar used to
  walk the whole home folder (capped at 500,000 entries, so it could also
  miss files). Tagged files are now kept in a register in `tags.sqlite`,
  updated when a tag is set or removed and when HyprFiles moves a file; a
  search that requires a tag reads it (0.1 ms instead of seconds). The
  disk is walked once per root, to pick up tags set before (MLG-560).
- **The portal backend no longer outlives its bus** — `hyprdesk-portal`
  only stopped on SIGTERM or SIGINT. A D-Bus daemon that goes away (a
  private bus from `dbus-run-session`, a closed session) does not kill the
  services it activated, so each one stayed alive, still connected to
  Hyprland's event socket: 51 of them had piled up on one machine. The
  backend now exits when its bus connection closes (MLG-555).
- **The desktop Trash opens HyprFiles' trash** — clicking the Trash icon
  on the desktop opened Thunar even with HyprFiles as the file manager:
  HyprFiles only takes local paths, so GIO handed `trash:///` to another
  manager. When HyprFiles is the chosen file manager, the icon now opens
  its Trash view; other file managers still get `trash:///` (MLG-553).
- **File search keeps answering during a rescan** — the index daemon drops
  its index from memory after ten idle minutes. When the periodic rescan
  (every six hours) started in that state, it rebuilt the index from
  scratch and refused every search until the end: tens of minutes without
  `:f` results on a home of millions of files. A rescan now reloads the
  saved index first, which keeps answering while the scan brings it up to
  date. An index rebuilt from scratch no longer overwrites the saved one
  before it is complete, even when the daemon is stopped mid-scan
  (reinstall, restart), so the next daemon no longer starts over. An
  external disk unplugged during a scan, or plugged back since, no longer
  makes the saved index obsolete: it is reloaded and the disk is added by a
  survey. The file system shown for the files of a root that follows an
  absent disk was also wrong (MLG-523).
- **File search works while the index is first built** — during a scan
  from scratch (first run, saved index unusable), the daemon refused every
  search until the end: more than seven hours on a home of millions of
  files with the `minimal` resources profile. It now searches what the scan
  has already seen; `:f` shows those results under « Indexing… », and
  `hyprdesk index query` warns on stderr that results may be incomplete. A
  search with no match still answers « being built », never « no result »;
  a search that finds the index held by the scan (merge to disk, a dozen
  seconds) answers « being built » after one second instead of failing as
  « index daemon unreachable » (MLG-550).
- **An interrupted file index scan picks up where it stopped** — stopping
  the index daemon mid-scan (reinstall, reboot, hyprdesk restarted,
  resources profile changed) used to throw the whole scan away: hours on a
  home of millions of files with an external hard disk, and a periodic
  rescan that never got to the end. The scan now walks each root in small
  slices and keeps a resume point, written every ten minutes and whenever
  the daemon stops. At the next start, the partial index is served at once
  and the scan goes on from that point; a rescan of the saved index also
  keeps what it had already checked. A resume point taken with other
  roots or filters is dropped (MLG-551).
- **Install no longer stops at the LYRA step when the AGS HyprPanel bar is
  installed** — the `ags-hyprpanel-git` package puts its own `hyprpanel` in
  `/usr/bin`. With `/usr/bin` ahead of `~/.local/bin` in `PATH`, the
  installer ran that one's `init`, which failed, and the install stopped
  at step 9 with the binaries already replaced. It now only runs LYRA's
  server: the one it installed in `~/.local/bin`, or the one next to
  `hyprpanel-chat` (MLG-552).

### Removed

- **No more KDE dependency** — the **Phone** feature (KDE Connect: battery
  module in the bar, ring, clipboard, “Send to …” from Share and Quick
  Look, `hyprdesk phone`, `hd.phones()`) is gone, and so is the **KDE**
  choice of the file dialog (Settings → Applications, `file_dialog = "kde"`).
  `kdeconnect` and `xdg-desktop-portal-kde` are no longer offered by the
  installer. A saved `file_dialog = "kde"` now means the default
  (hyprdesk's dialog) without an error; KDE bookmarks (`user-places.xbel`)
  still join GTK's. Sending a video from the phone to the Panorama (cast)
  has nothing to do with KDE and stays (MLG-617).

### Changed

- **HyprFiles: the Actions button opens a menu** — the ⋯ button (and the
  Menu key) no longer opens a window of buttons but a drop-down menu under
  the button, like the right-click menus: what applies to the selection,
  then the folder (create, paste, sort, hidden files), the window, the view
  (sidebar, inspector, list columns) and the application, with shortcuts.
  It scrolls when longer than the window (MLG-583).
- **The file index daemon is capped by its cgroup** — the `index.resources`
  profile only set priorities (nice, disk class, pauses in the scan), and
  only the scan was paced: on a home of 3.7 million files, the daemon still
  used 40 % of a core during a rescan in the `minimal` profile, which
  promises a quarter. The daemon's systemd scope now carries a CPU limit
  enforced by the kernel for the whole process, next to its memory
  threshold: 25 % of a core and the lowest CPU weight for `minimal`, as many
  cores as scan threads and a low weight for `low`, nothing more for
  `normal`. A daemon started from a unit of its own (a hand-installed
  `hyprdesk-index.service` or `hyprindex.service`) sets the missing limits
  on that unit itself, leaving any value written in the unit alone.
  Settings → Index shows the limits in force (MLG-522).
- **« Update » opens an update window instead of a terminal** — the
  « hyprdesk X is available » notification and Settings → About used to
  run `scripts/update.sh` in the configured terminal. They now open the
  install window in an update mode (`hyprdesk install-wizard --update`):
  no questions, the update starts at once, its steps are listed with a
  progress bar (the reinstall of hyprdesk shows its own steps under it),
  then the report. The script still runs in the window's built-in
  terminal, where sudo asks for the password. Hyprland launches the
  window, outside `hyprdesk.service`, which the update restarts on the
  way. If Hyprland cannot launch it, the terminal opens as before.
  « What's new » still opens the release page in the default browser
  (MLG-554).

## [0.3.5] - 2026-12-04

The desktop and HyprFiles now share their file rules: select several desktop
icons the HyprFiles way, drag files between the two, copy and paste through
the system clipboard, and get the same icon for a file everywhere. hyprdesk
ships the SmartUI icon pack for file types and places, drawn in the SmartUI
style and coloured with the theme accent or a colour of its own, and can
import an icon theme from an archive.

### Added

- **Select several desktop icons, as in HyprFiles** — the desktop only
  selected one icon at a time. It now follows the HyprFiles rules: Ctrl+click
  adds or removes an icon, Shift+click selects from the last clicked icon to
  this one (in grid order, column by column), Ctrl+A selects every icon,
  Shift+arrows extend the selection, and dragging from an empty part of the
  desktop draws a selection rectangle (with Ctrl or Shift held, it adds to
  the selection). A click on the empty desktop or Escape clears it. Dragging
  one selected icon moves the whole selection, each icon keeping its place
  relative to the others; the icon under the pointer shows how many icons
  move. A plain click on an icon of a multiple selection keeps the selection
  for a drag and reduces it to that icon if you release without dragging.
  Enter opens every selected icon. Right-clicking an icon outside the
  selection selects it alone (MLG-511).
- **Drag files between the desktop and HyprFiles** — dragging file icons
  from the desktop onto a HyprFiles window now drops them in the folder it
  shows. Files from the Desktop folder (`desktop_files`) are moved on the
  same disk and copied to another; desktop shortcuts are copied, so the file
  stays where the icon points (Shift moves it anyway, Ctrl copies). Items
  dragged out of HyprFiles and released on the desktop go into the folder
  icon under the pointer, to the Trash icon, or into the Desktop folder at
  that spot (with `desktop_files`); otherwise they become desktop shortcuts.
  HyprFiles does the copy or move itself: same rules, same name-conflict
  dialog, and Undo. A window over the desktop at the release point takes
  nothing. HyprFiles alone, without hyprdesk, is unchanged (MLG-515).
- **SmartUI icon pack for files and places** — hyprdesk now ships icons for
  file types and places in the SmartUI style: 123 file types (generic
  families and common types: Python, Rust, JSON, Markdown, office
  documents, archives, images, audio, video…) and 14 places (folder, home,
  XDG folders, trash…). Each file type is a white sheet with a small
  application-style badge in the type's usual hue (Python blue and yellow,
  PDF red, spreadsheet green…); each place is a folder in a gradient of the
  accent with its own emblem. The icons are built into the binary and
  copied at startup into the `hyprdesk-smartui` icon theme
  (`~/.local/share/icons/hyprdesk-smartui`, FreeDesktop.org format,
  `scalable/mimetypes` and `scalable/places`), only the ones missing there,
  so nobody has to draw the first version. The desktop, the drag ghost,
  Quick Look and HyprFiles use them, GTK and Qt applications too, and XDG
  folders (Music, Documents, Downloads…) get their own icon.
  Settings → Theme → Themes has a new Icons section. It shows the lookup
  order (1. HyprDesk SmartUI, 2. the base theme, system or chosen, 3.
  hicolor) and has a « Use the SmartUI pack » switch (`icon_pack`, on by
  default). The pack follows the theme accent: when the accent changes, the
  icons are recoloured in place without the AI provider, and the usual hues
  of file types stay. « Follow the theme accent » off gives the pack its
  own colour: a swatch, the colour picker or `#rrggbb` (`icon_pack_accent`).
  The pack can be redrawn or completed with the AI provider, in the
  background with live progress and a preview: « Complete from my files »
  looks in the home folder for file types the pack does not draw yet (up to
  the 60 most frequent), « Add a type » takes extensions (`.iso, blend`),
  and « Draw the missing icons » or « Redraw all » include them. From a
  terminal: `hyprdesk smartui pack [--force] [--only <name>,…] [--list]
  [--discover] [--add iso,blend]`. `scripts/pack-defaut.sh` takes the pack
  drawn on a machine as the new default.
  The pack stays separate from the SmartUI application icons, which remain
  in AI → SmartUI design (`launcher_smartui`): file types and folders no
  longer appear there, and application tiles drawn earlier under a pack
  name (`user-home`, `text-x-generic`, an old `application-pdf` tile…) are
  moved to `~/.cache/hyprdesk/smartui/retirees` so they stop hiding the
  file icon (MLG-519).
- **Import an icon theme** — the same Icons section chooses the icon theme
  and imports a FreeDesktop.org icon theme from an archive (`.tar.gz`,
  `.tar.xz`, `.tar.zst`, `.zip`…) or a folder into `~/.local/share/icons`;
  themes already installed are not overwritten, and a single imported theme
  becomes the icon theme (MLG-520).
- **HyprFiles: Refresh button** — the toolbar has a Refresh button next to
  Back, Forward and Parent folder (F5 still works) (MLG-517).
- **HyprFiles: completion in the address bar** — while typing a path after
  Ctrl+L, the folders that complete it are listed under the field. Tab
  completes (the common part first, like a shell), the arrows pick one,
  Enter opens it, a click completes. `~` and paths relative to the shown
  folder work; hidden folders are offered once you type a dot (MLG-518).

### Changed

- **HyprFiles copies and cuts through the system clipboard** — Cut and
  Copy used to keep files inside HyprFiles only, so nothing could be pasted
  on the desktop, in Nautilus or in Dolphin, and files copied there could not
  be pasted in HyprFiles. Cut and Copy now put the files in the Wayland
  clipboard as `text/uri-list`, and Paste reads files copied by HyprFiles or
  by another file manager (`x-special/gnome-copied-files` included, so a
  Nautilus cut is moved, not copied). After cut files are pasted, the
  clipboard is emptied so they are not pasted twice. Paste only shows in the
  menus when the clipboard holds files. If the clipboard cannot be reached,
  HyprFiles keeps its own copy as before (MLG-510).
- **Shared rules for file objects** — a new `hyprdesk-files` crate holds the
  rules HyprFiles uses for selection (click, Ctrl, Shift, lasso), for moving
  or copying a drop (same volume, Ctrl, Shift) and for the file clipboard, so
  that the desktop can follow the same rules (MLG-509).

### Fixed

- **A dragged desktop icon stays visible over windows** — it used to slide
  under HyprFiles just as you were about to drop it there. The release over a
  window is also read from Hyprland, so a drop on HyprFiles no longer misses
  now and then (MLG-515).
- **Items dragged out of HyprFiles stay visible** — once the pointer leaves
  the HyprFiles window, the desktop draws their icon, name and count under
  the pointer, over every window and across screens, until the drop
  (MLG-515).
- **One icon per file type, on the desktop and in HyprFiles** — a file now
  shows the same icon on the desktop, in HyprFiles, in Quick Look and while
  dragged. Files outside a few broad families (scripts, web pages, archives,
  office documents…) all showed the generic document icon, and HyprFiles
  only knew a dozen families. Both now look for the file's MIME type first
  (SmartUI design, then the icon theme), then its generic family, then the
  generic icon, in the system icon theme (GTK settings, else gsettings) when
  hyprdesk does not set one (MLG-515).
- **Folders keep a folder icon** — without an icon theme, the SmartUI
  design draws documents but not folders: folders showed a document icon.
  A folder now never falls back to a document icon; when neither the design
  nor the theme has one, the desktop and HyprFiles show the same built-in
  image (MLG-515).
- **Opening HyprFiles from another workspace** — with HyprFiles already open
  on one workspace, launching it (or opening a folder from the desktop) on
  another did nothing visible: the request went to the existing window. It
  now goes to a HyprFiles window on the workspace you are on, or opens a new
  one there (MLG-515).

## [0.3.4] - 2026-12-03

Every administrator action of hyprdesk now goes through `hyprdesk-helper`, a
small root binary that checks each request again as root, with a password
dialog that says what it is for. The login screen setup reads your files with
your own rights and no longer decodes images as root. The password dialog
waits for the screen saver to end instead of showing over it.

### Security

- **Administrator actions go through a small root helper** — adding,
  removing or pausing a printer, turning printer discovery on, changing user
  groups, clearing the package cache or the journals, generating a language,
  setting the updates password rule, switching the passthrough GPU's driver,
  updating the system packages (pacman, APT, DNF, Zypper) and setting up the
  login screen (greetd, its configuration, PAM, switching to it and back) no
  longer run `pkexec` on the system tool, a shell script or hyprdesk itself:
  hyprdesk calls `hyprdesk-helper`, a small binary with no interface that
  checks every argument again as root, never runs a shell and only uses the
  system's own tools. Each kind of action has its own polkit action, so the
  password dialog says what it is for (“…to add, remove or configure a
  printer”) instead of “run a program as root”. The package installs it in
  `/usr/bin` with its policy; `install.sh` installs it as root in
  `/usr/local/bin`. The service that applies the GPU driver chosen for boot
  now starts the helper; a service written by an older hyprdesk keeps
  working. Until a root helper is installed that knows an action, hyprdesk
  keeps the former path. `hyprdesk doctor` shows which helper is used
  (MLG-507).
- **Login screen files are read with your rights** — the prepared profile
  and a video background are read as you, never as root, with size limits,
  and the background image is decoded and resized by hyprdesk as you: the
  helper only copies a checked JPEG, and nothing decodes an image as root
  any more (MLG-507).

### Fixed

- **The administrator password window no longer shows over the screen
  saver** — a polkit request that arrived while the screen saver was running
  opened on top of it, visible but unusable (the screen saver keeps the
  keyboard). The window now waits for the screen saver to stop, and shows as
  soon as you move (MLG-508).

## [0.3.3] - 2026-12-03

hyprdesk installed from a `git clone` now checks GitHub for new releases and
offers to update itself. HyprFiles asks for the password when an operation
needs root, shows transfer progress, and gains rubber-band selection and
drag-and-drop. HyprTerm tabs dock into another window to split it. HyprIndex
keeps large homes in a memory-mapped file and in a cgroup of its own, and the
screens no longer turn themselves back on at night.

### Added

- **hyprdesk updates itself from its cloned repository** — installed from a
  `git clone`, hyprdesk checks GitHub for a newer release at a regular
  interval (once a day by default) and compares it with its own version. By
  default a notification offers **Update** (opens `scripts/update.sh` in a
  terminal) and **What's new** (the release page), once per version; the
  `install` mode runs `update.sh --yes` in the background, outside
  `hyprdesk.service`, and the next daemon reports the outcome. Settings →
  About → hyprdesk updates shows the latest release, **Check now** and
  **Update…**, the mode and the check frequency (`self_update`,
  `self_update_hours`, `hyprdesk config`); `hyprdesk self-update [--install]`
  checks by hand. `install.sh` remembers the repository it ran from
  (MLG-506).
- **HyprTerm: drop a tab on another window to split it** — a tab dragged out
  of its bar and over another HyprTerm window docks there: near a pane's edge
  it splits that pane on that side (left, right, top, bottom), bringing all
  its own panes along; in the middle of a pane or in the bar it becomes a
  tab. The target window shows where it will go, the programs keep running,
  and the window it leaves closes when empty. Each pane of a split tab has a
  grip in its top-right corner that moves that pane alone the same way,
  within its window or to another one, or out to a new window. Wayland
  keeps the pointer in the source window during the drag, so the target is
  found through Hyprland's IPC; without it the tab is detached as before
  (MLG-496).
- **HyprIndex: file-backed index for large volumes** — when the index would
  take more than half of the daemon's budget or of the available memory, it
  moves to a memory-mapped file (`base.hdb` next to the snapshot) and is
  queried in place: entries sorted by path, a sorted trigram table and flat
  postings, read through the kernel's page cache, which takes the pages back
  under pressure. Changes seen by the watcher stay in a small in-memory
  overlay, saved on its own and merged into a new file as it grows; the
  first scan switches over as it goes, so it never holds the whole index in
  memory. On a home of 1.6 million entries: 63 MB of anonymous memory at
  rest instead of 491 MB, 52 MB to reload instead of 487 MB, same answers.
  New setting `index.storage` (`auto` by default, `ram`, `disk`), also in
  Settings → Files index → Storage, where the status line says which one is
  in use (MLG-501).
- **Storage → Cleanup: “Clean all…”** — next to “Reload”, one button cleans
  everything the tab offers in a row (trash, thumbnails, caches, package
  cache and journals, coding agents' leftovers, whole build areas), leaving
  out items whose cleanup is blocked; one failure does not stop the others
  and the report names them. Confirmed by a second click like every gesture
  that deletes (MLG-502).
- **HyprFiles asks for the password when an operation needs root** — a
  copy, move, rename, new folder, link or deletion refused for lack of
  rights no longer stops at « access denied »: HyprFiles offers to finish
  the remaining items as administrator, asks for the password and runs them
  through `sudo` (wrong password asked again, the password is never kept).
  Right-click opens a real context menu at the pointer instead of the
  centred « Actions » dialog (MLG-504).
- **HyprFiles: transfer progress** — copies and moves show a progress bar
  by bytes, in the operations panel and as a strip in the footer, also
  when they run as administrator; they can be cancelled (MLG-504).
- **HyprFiles: rubber-band selection and drag-and-drop** — dragging from an
  empty area draws a selection rectangle (Ctrl or Shift adds to the
  selection), in the grid, the list and the columns; in the grid the gaps
  between icons and in the list the size, type and date columns count as
  empty. Dragging from an item moves the selection: onto a folder of the
  view, the background of a pane, a place of the sidebar or the trash;
  moved on the same volume and copied across volumes, Ctrl copies and
  Shift moves. A label follows the pointer and the target folder is
  highlighted. Dragging out to other applications is not possible yet
  (MLG-505).

### Changed

- **HyprIndex runs in its own cgroup** — with a systemd user manager, the
  index daemon is started in a transient scope of its own
  (`hyprdesk-index-….scope`) instead of sharing hyprdesk's: its memory is
  accounted apart from the desktop's, softly capped at an eighth of the RAM
  (between 512 MB and 4 GB, `MemoryHigh`) so the kernel reclaims its pages
  first, and it volunteers as the first victim of an out-of-memory
  (`oom_score_adj` 500). Without a user manager it starts directly, as
  before (MLG-500).

### Fixed

- **Notification buttons no longer lose their labels** — a notification
  bubble with action buttons only made room for one line of body text: a
  body that wrapped onto a second line squeezed the buttons to a few pixels
  and their labels vanished. The bubble now counts the second line (MLG-506).

- **HyprIndex: memory held in check on large homes** — on a home of 1.6
  million entries the index daemon peaked at 5.3 GB and stayed above 1 GB
  for an index of about 470 MB. A rescan no longer builds a second index
  next to the first: it walks the volume onto the live index in batches,
  which keeps answering, and removes what it did not see again; the walk
  stores its entries packed instead of one string each; trigram lists are
  sized exactly; compaction happens in place. The snapshot is written and
  read as a stream, without a full copy in memory, and freed memory is
  handed back to the system (glibc arenas and mmap threshold, `malloc_trim`
  after loading, rescans, saves and unloading). Directory opens reported by
  inotify — tens of thousands per walk — are dropped before they queue, and
  the event queue is bounded: an overflow means a rescan, not unbounded
  memory. Measured: a rescan peaks at 557 MB instead of 1.6 GB and the
  daemon rests at 515 MB instead of climbing past 1.2 GB (MLG-497, MLG-498).

- **Screens off: the screens no longer turn themselves back on** — Hyprland
  sends a "resumed" to every idle rule that honours inhibitors whenever the
  focus changes or a window opens or closes; the screen saver handing the
  focus back as the screens went off was enough, every 25 minutes all night.
  Turning the screens off no longer turns them back on: a sister rule with
  the same delay, which ignores inhibitors, wakes them on real input only.
  The screen saver no longer starts when every screen is already off
  (Panorama → Screens off, `hyprdesk idle screens-on`), and a volume change
  that wakes the screens is logged with the volume before and after
  (MLG-493).
- **Tests no longer rewrite the session's hypridle configuration** — a test
  applying Settings wrote its own test binary as `lock_cmd` (MLG-494).
- **Dim on a desktop without a backlight** — `brightnessctl` dimmed the
  network LED; dimming now targets the backlight only (MLG-495).

## [0.3.2] - 2026-12-01

Settings fills in six more panes: Printers & Scanners (CUPS, driverless IPP
Everywhere, SANE), Users & Groups, Internet Accounts (Mindlog.ID sign-in),
Screen Time, Accessibility, and Privacy & Security with a live camera,
microphone and screen-capture indicator. The screen saver gains HyprScene:
animated scenes, your own `.hyprscene` files, and a delay that starts them
before the lock. The Panorama Weather tile falls back on Open-Meteo when
wttr.in is down.

### Added

- **Settings → Printers & Scanners** — CUPS queues (installed and
  discovered) with their state in plain language and ink levels (IPP
  `marker-*`), the user's default printer (`lpoptions -d`), test page,
  pending jobs and cancelling; driverless adding with IPP Everywhere, from a
  DNS-SD search (`ippfind`, Avahi, which the pane can turn on) or an address
  typed by hand; removing, pausing and resuming under pkexec; SANE scanners
  and one-page scanning to Pictures/Scans. Optional dependencies
  `avahi-daemon`, `ippfind`, `scanimage`, suggested `sane-airscan`
  (MLG-488).
- **Settings → Users & Groups** — the machine's accounts from AccountsService
  (`org.freedesktop.Accounts`): full name, avatar, standard or administrator,
  locking, password (hashed by libxcrypt, never sent in clear), creating and
  deleting accounts, all through polkit; open sessions from systemd-logind;
  groups from `/etc/group` with what each system group grants, memberships
  and user groups changed by `gpasswd`, `groupadd` and `groupdel` under
  pkexec. Without AccountsService the list is read from passwd (MLG-486).
- **Settings → Internet Accounts** — Mindlog.ID sign-in: hyprdesk is a
  native OAuth 2.1 / OpenID Connect client of `idp.mindlog.today`
  (dynamically registered public client, PKCE S256, loopback redirect on
  `127.0.0.1:47231-47240`); the consent page opens in the browser, the
  identity comes from `userinfo`, the refresh token is kept in the Secret
  Service and rotated, the access token stays in memory; check, sign-out by
  revocation, link to the account screen (MLG-487).
- Optional dependency `accountsservice` in the dependency table, `hyprdesk
  doctor` and the packages (MLG-486).
- Who is using the camera, the microphone or the screen right now, portal or
  not: a *Right now* section in Settings → Privacy & Security and a *Camera
  and microphone* bar module, read from PipeWire streams and from programs
  that open `/dev/video*` or ALSA directly (MLG-485).
- Settings → Privacy & Security → *Screen capture*: programs must ask before
  capturing the screen (Hyprland's `ecosystem:enforce_permissions`, with the
  desktop's own programs allowed and every rule adjustable); applies from the
  next session (MLG-485).
- **Settings → Screen Time** — time spent today, hour by hour and
  application by application (named and drawn from the desktop entry of the
  window's `app_id`), the week, a break reminder (20 to 90 minutes of
  activity; five minutes away count as a break) and a daily limit, both sent
  through `org.freedesktop.Notifications`. Time stops after a minute of
  inactivity reported by the compositor (`ext-idle-notify-v1`, inhibitors
  honoured: a playing video counts) and while the session is locked.
  Recording follows `org.gnome.desktop.privacy remember-app-usage`; data
  stays in `~/.local/state/hyprdesk/temps-ecran` for 30 days (MLG-482).
- **Settings → Accessibility** — screen reader (Orca started and supervised
  by hyprdesk, `screen_reader`), increased contrast, reduced transparency
  and motion, text size, Hyprland's magnifier, pointer size and full
  keyboard access in one place. Contrast, motion, text size and the screen
  reader now reach applications through GSettings (`high-contrast`, exposed
  by the Settings portal as `org.freedesktop.appearance contrast`;
  `enable-animations`; `text-scaling-factor`; `screen-reader-enabled` and
  `toolkit-accessibility`, from which `org.a11y.Status` follows) (MLG-483).
- **Settings → Privacy & Security** — portal permissions by type (camera,
  microphone, location, screenshot, background), each removable; camera,
  microphone and location turned off for every application through the
  Lockdown portal's keys; the shared recent files list (remember, keep for,
  clear) and automatic trash emptying per the Trash spec, done by hyprdesk
  once an hour; session locking, polkit agent, Secret Service, disk
  encryption, firewall and Secure Boot at a glance (MLG-484).
- **Settings → Screen Saver: HyprScene** — animated scenes drawn live
  (HyprDream, HyprFlow; no video, no download), one surface per screen,
  closed by a key, a click, a touch or a real mouse movement; never a lock.
  They come from `hyprdesk-screensaver`, a standalone binary with its own
  crate that runs without hyprdesk, now shipped in every package. Your own
  scenes are `.hyprscene` files (`hyprdesk-screensaver pack`, `validate`,
  `install`, `list`, `run`), kept in `~/.local/share/hyprdesk/scenes`;
  Settings lists them with a preview, adds one through the portal's file
  picker, removes one after confirming, and says why a file was refused
  (MLG-489).
- **Screen saver before the lock** — Settings → Screen Saver → Trigger picks
  the active scene and *Start after* (`idle_screensaver`, seconds, 0: never;
  `idle_screensaver_scene`). The hypridle configuration hyprdesk writes
  starts the scene after that delay, stops it on resume, before locking (so
  before suspend too) and before the screens turn off, and leaves it out
  when the lock would come first; a playing video holds it back like the
  other steps. Lock → Idle recalls the delay and the scene (MLG-490).

### Changed

- Settings → Applications lists screenshot and background permissions too
  (MLG-484).
- Settings → Privacy & Security says what the portal really covers: its
  answers and the camera, microphone and location switches only bind
  applications that go through it (sandboxed ones must; Brave or Chromium
  installed by the system open the camera directly) (MLG-485).
- Hyprland's recommended permissions now also allow hyprpicker and
  wf-recorder, and hyprdesk wherever it is installed (`~/.local/bin` for a
  development build) (MLG-485).
- Packages: `gsettings-desktop-schemas`, `orca` and `pipewire` (`pw-dump`)
  are new optional dependencies (Arch optdepends, deb and rpm suggests), and `hyprdesk doctor`
  checks them along with `gsettings`. The descriptions of glib2, util-linux
  (disk encryption status) and xdg-desktop-portal-gtk (Settings and Lockdown
  portals) now say what they do (MLG-482 to MLG-485).
- Packages: the CUPS print server (`cups`) is now offered on Debian, Fedora
  and openSUSE too, where only the client was (`cups-client`): without it,
  Settings → Printers & Scanners has no queues. `hyprdesk doctor` checks
  `cupsd`; the descriptions of `cups` and `curl` (Panorama Weather) say
  what they serve (MLG-492).

### Fixed

- **Panorama: the Weather tile no longer stops on “wttr.in : HTTP 500”** —
  wttr.in answers 500 “weather data source not available” to every request
  when its own source is down. With a city set, the forecast now comes from
  Open-Meteo instead (geocoding of the name, postcode or coordinates, then
  the current conditions, three-hourly readings and three days; no account
  or key). A wttr.in error now shows the reason it gives, not only the code;
  without a city, the message suggests setting one (MLG-491).

## [0.3.1] - 2026-12-01

Focus fills in: named modes (Do not disturb, Work, Night, your own) that
let chosen applications through, turn on at set times or during a screen
share, and that applications can request themselves over
`org.freedesktop.Notifications`. Storage → Clean-up now finds build areas
and coding-agent leftovers, the file dialog sorts by name, size or date, the
Panorama gains a software Stream Deck and takes in page-titled PiP windows,
and the file index no longer answers “no results” while it loads.

### Added

- **Settings → Focus: turn on during a screen share** — *Turn on
  automatically → During a screen share* picks the mode that turns on when
  an application shares or records the screen (a video call through the
  portal, OBS…, from Hyprland's `screencast` events, with xdph's PipeWire
  streams read at start-up); it turns off when the share ends unless it was
  changed meanwhile, and a mode already on stays as it is. *Never* by
  default. The Silence tile says “during the share” (MLG-479).

- **Settings → Focus** — the pane announced as “to come” is filled. *Right
  now* says which mode is on and until when, with *Turn off*. *Modes*:
  “Do not disturb” (the plain Silence), “Work” and “Night”, and *Add a
  mode* for more; each lets through the notifications of its allowed
  applications — those that have notified, those whose desktop entry
  declares `X-GNOME-UsesNotifications=true`, and any installed application
  picked from a menu (keyed by desktop entry id, matched against the
  `desktop-entry` hint) — and can turn on at set times (from… to…, the end
  may fall the next day, on chosen days; turned off by hand, it waits for
  the next range). *Critical alerts* sets the Silence bypass per
  application. Modes also appear in the Silence card of the control centre,
  whose tile takes the name of the mode on; `hyprdesk notifications focus
  [<mode> [1h|soir] | off]` lists, turns on and off. Stored in
  `~/.local/state/hyprdesk/concentration` (MLG-479).

- **Notifications: applications can ask for silence** — the notification
  server serves the `Inhibit` / `UnInhibit` methods and the `Inhibited`
  property of `org.freedesktop.Notifications` (KDE extension): while a
  request is held, notifications are held as under Silence (critical ones
  excepted), until `UnInhibit` or until the application leaves the bus;
  the summary of held notifications then shows. `Inhibited` is also true
  during Silence and Focus modes (MLG-479).

- **Settings → Storage → Clean-up: build areas and coding agents** — two new
  sections. *Build areas* lists the folders build tools recreate on demand,
  found under the home folder by their `CACHEDIR.TAG` (cargo `target`
  folders, npm, gradle, uv, pytest, ruff caches…), largest first, with when
  each was last written; Python environments, installed tools
  (`~/.local/share`) and the caches already listed one by one are left out.
  A cargo target offers *Empty debug*, which removes its `debug` folders
  (cross-compiled ones included) and keeps the `release` binaries — usually
  over 95 % of the weight — or *Remove all*; a target whose build is running
  (its `.cargo-lock` held) offers nothing until it finishes, and every
  removal checks the tag, the home folder and the lock again at the click.
  *Coding agents* shows, for Claude Code, Codex and Zcode when installed:
  old versions (the one in use and those of running sessions stay),
  conversations older than 30 days (Claude Code project memory and settings
  are never touched), the `/tmp` working folders of Claude Code sessions
  idle for 2 days, and Zcode logs older than 7 days (MLG-478).

- **File dialog: sortable columns** — the list has a column header (Name,
  Size, Modified) aligned on the rows: a click sorts by that column, a second
  click reverses the order, and an arrow shows the column and direction in
  use. Name sorts A to Z first, Size and Modified largest or newest first;
  folders stay on top either way, and an unknown date goes last. The chosen
  order is kept from one opening to the next
  (`$XDG_STATE_HOME/hyprdesk/file-dialog-sort`). Recents keep their recency
  order and index search its ranking until a header is clicked there. The
  selected row stays selected at its new place.
- **Panorama: StreamDeck, a software Stream Deck for the touchscreen** — the
  Elgato Stream Deck MK. 2 as a Panorama module: a pad of square keys on a
  black block, 15 per page (5 × 3; 3 × 5 on a tall tile), up to four pages.
  A tap runs the key's command on release, like a Panorama shortcut (power
  off and reboot arm for a second tap); a long-press on a key opens its
  settings in the band's panel (name, icon — a hyprdesk or theme icon name,
  or a file — and command), a long-press on a free slot adds a key there, and
  a sideways swipe (or the page dots) changes page. A library of ready-made
  keys (play, next, volume, mute, microphone, lock, screenshot, do not
  disturb, windows, apps…) fills the three fields at once, so a deck can be
  composed by touch alone; the panel's mini pad picks the slot and previews
  the key as it is typed. The module sits in the free zone of the
  side-by-side view (its “+” picker), in the Shortcuts profile strip, or as a
  zone widget, and its keys are also editable with the keyboard in Settings →
  Panorama → Modules. Keys are the module option `plugin_options.panorama` →
  `streamdeck.keys`: one line per slot from the first page,
  `name|icon|command`, `||` for a free slot. Preview scenes
  `panorama-streamdeck`, `panorama-streamdeck-vide`,
  `panorama-streamdeck-bande` and `panorama-streamdeck-reglages`;
  `panorama-config-modules` now shows the Notes and StreamDeck sections (the
  Hue bridge counts as read there).
- **Panorama: unrecognised picture-in-picture windows are offered** — when a
  browser window looks like a PiP without being recognised (no browser name
  at the end of its title, not a web app, and a video playing, the
  compositor calling it video, or its title mentioning PiP), a card on its
  screen offers to take it into the Panorama (its title is remembered, and
  every window that bears it is taken in), to ignore that title for good, or
  to think about it later (not offered again before hyprdesk restarts).
  **Settings → Panorama → Player → Video** gains a *Picture-in-picture (PiP)*
  section: the titles recognised out of the box, a switch for the offers,
  the added titles (with a field to add one by hand) and the ignored titles,
  each removable. Stored as `pip_offer`, `pip_titles` and `pip_ignored` in
  the Panorama settings (MLG-476).

### Fixed

- **Panorama: shortcut key names stay inside their keys** — “Veille des
  écrans”, “Mettre en veille”, “Mettre à jour” ran out of their key in the
  System profile. A key's name now wraps on two lines at most, between
  words, and shrinks when its longest word does not fit; the icon stays at
  the same height from one key to the next. Same for the player's platform
  tiles (MLG-481).
- **File index: no more false "no results"** — after 10 minutes without a
  query the index daemon unloads the index from memory, and the next query
  got an empty "loading" answer that `hyprdesk index query`, `hyprdesk-index
  query` and the file dialog read as "no results" (or "Empty folder"), for a
  file that was indexed. They now wait for the index (up to a minute in a
  terminal, 30 s in the dialog, which shows "Reading…" meanwhile) and, if it
  is still not ready, say the search was not run (exit code 75 in a
  terminal) instead of reporting nothing found. A periodic rescan keeps
  serving the index in memory rather than empty answers, and `index status`
  reports an unloaded index as `decharge` with its last file count and
  volumes instead of 0 files — shown in **Settings → File index** and the
  dock's search button. At startup the daemon removes the half-written
  snapshots (`snapshot.tmp<pid>`, hundreds of MB) left by a daemon killed
  while saving, and a failed save no longer leaves one behind (MLG-477).
- **Preview: saving from a Panorama module panel reset the whole Panorama**
  under the panel — the profile, the pages, the side-by-side view went back
  to the default composition, so a tap on “Save” (Météo's city, Notes'
  command, a Stream Deck key) looked like it had gone through to the screen
  below. The preview never seeded its pending settings, which `apply_to`
  writes back into the configuration on every save even when empty; the
  daemon seeds them at load. The preview now seeds the Panorama and module
  settings from the scene's configuration before the panel saves.
- **Panorama: a page-titled PiP window was not taken in** — PiP detection
  required an exact title (“Picture-in-Picture”, “Picture in picture”…),
  but a Document Picture-in-Picture window carries the title its page
  chooses (CANAL+: “Mode PIP (Picture-in-Picture)”). A browser window whose
  title contains one of the PiP names is now a PiP, unless the browser signs
  it (“… – Brave”, “… — Mozilla Firefox”): an ordinary page about PiP stays
  a browser window (MLG-476).

### Changed

- **Settings: *Advanced configuration* sits once at the foot of the
  navigation** instead of at the top of every pane (MLG-479).

## [0.3.0] - 2026-11-29

hyprdesk answers applications itself: its own portal backend now serves
the file dialog, printing, screen sharing, screenshots, global shortcuts,
app launchers, USB devices, your name and avatar, and remote control, each
card in hyprdesk's theme and nothing passing before you allow it. Files,
the file index and the terminal become programs of their own (HyprFiles,
HyprIndex, HyprTerm, with public mirrors), components install alone, phone
continuity comes through KDE Connect, Settings follows the macOS sidebar,
and two panes fill in: Storage, to see what takes up space and win it
back, and Language & Region (MLG-375 to MLG-469).

### Added

- **Settings → Storage: disks, what takes up space, and cleanup**
  (MLG-467, MLG-468). The pane announced “to come” fills in three tabs.
  *Disks* lists every volume on the computer, mounted or not (`lsblk`), with
  its file system, mount point and a used/free gauge (orange past 90 %);
  removable drives mount, unmount and eject (`udisksctl`), and “Analyze”
  opens a mounted volume. *Usage* analyses any folder — typed path, the
  folder picker, or shortcuts to Home and mounted volumes — split by file
  type, then by folder as rings (one ring per level, like GNOME's Disk
  Usage Analyzer) or as a map (nested rectangles, “squarified”): hover to
  read, click to go into a folder; the list below keeps the same colours,
  with Open and Move to Trash. *Tidy-up* measures what can be reclaimed
  without touching documents: the trash on every mounted disk, thumbnails,
  application caches one by one (Git repositories and worktrees are left
  out), the pacman package cache (`paccache -rk2`, with what it would free)
  and the systemd journals (`journalctl --vacuum-size=500M`), the last two
  through pkexec. Every action that deletes asks for a second click. The
  folder tree comes from the same walk as the figures
  (`dirstats::scan_arbre`) and is cached beside them.
- **Settings → Language & Region** (MLG-469): the language of hyprdesk and
  of applications (`LANG`), the region of formats (`LC_TIME`,
  `LC_NUMERIC`, `LC_MONETARY`, `LC_PAPER`, `LC_MEASUREMENT`) with a
  preview, the first day of the week and 24- or 12-hour time, applied to
  hyprdesk's calendars and clocks (Bar, widgets, Panorama). A missing
  locale is generated when chosen (`/etc/locale.gen`, `locale-gen`, through
  pkexec).
- **Remote control, only once you allow it, and stopped from the Bar**
  (MLG-429): the `hyprdesk-portal` host now serves the portal's
  RemoteDesktop interface. When a remote-control app (RustDesk, Deskflow,
  a VNC or RDP server going through the portal) asks for the keyboard and
  pointer, hyprdesk's "Remote control" card names the app, what it will be
  able to do and the shared screen, and warns that it will type and click
  for you; nothing passes before "Allow". Granted input goes through
  Hyprland's virtual keyboard and pointer (your keyboard layout is kept),
  and through an EIS server for apps that use libei (`ConnectToEIS`, with
  libeis). Touch is not offered: Hyprland has no virtual touchscreen.
  While a session lasts, the Bar's new "Remote control" module shows it,
  with **Stop**, which closes the session, its screen stream and its
  virtual devices. Screen sharing for every app now goes through the host,
  relayed to xdg-desktop-portal-hyprland (still the fallback), which keeps
  the stream and hyprdesk's picker. `hyprdesk doctor` has a "Remote control
  (keyboard and pointer)" line.

- **HyprFiles previews office documents, web pages, audio and video**
  (MLG-463): the preview takes its renderings from the common Quick Look
  crate (`crates/hyprdesk-preview`), like hyprdesk's Quick Look and file
  dialog: the first pages of a docx, xlsx, odt or pptx through LibreOffice
  (paged with **Page**), HTML pages through Firefox (their source without
  it), video thumbnails, covers or waveforms with duration, title and artist,
  and **Play** in the preview through libmpv (`hyprdesk-scout media-player`,
  a process of its own). A missing tool is named in the preview. Folder
  usage is computed by the same crate, with the shared cache, so HyprFiles
  installed alone shows it too. The loading label says what is happening
  (rendering, converting the document), and a rendering that takes too long
  is given up. An unknown binary shows its card; its hexadecimal dump is now
  an option of the settings, off by default. The HyprFiles package offers
  the same optional tools as Quick Look (`packaging/hyprfiles/PKGBUILD`,
  checked against `packaging/dependances.tsv`).

- **The file index runs in its own binary, with a resource setting**
  (MLG-465): the daemon behind `:f` is now `hyprdesk-index`, installed with
  the other dedicated binaries; it links neither iced nor Lua, and
  `hyprdesk index daemon` hands over to it. The new `index.resources`
  setting (Settings → Index → Resource use, `hyprdesk config set
  index.resources`, `--resources` on the binary) bounds what it takes:
  `minimal` (one thread, nice 19, idle I/O class, pauses that keep the scan
  under about a quarter of a core), `low` (the default: half the cores, 4 at
  most, nice 10, lowest best-effort I/O) or `normal` (all threads, normal
  priority). The daemon sets its own priority, so one started by hand or by
  `hyprdesk-index.service` follows the setting too; changing it in Settings
  restarts the daemon, and `hyprdesk index status` shows the active profile.
  The `low` default scans with at most 4 threads, where the walker used up to
  12 before.
- **HyprIndex, the file index on its own** (MLG-466): the index is now its
  own crate, `crates/hyprdesk-index` (library and `hyprdesk-index` binary),
  which depends on neither hyprdesk, iced nor Lua; hyprdesk uses it as
  `crate::fileindex` and gives it the machine policy. Alone, the binary is
  also its own client (`hyprdesk-index query <word>`, `status`, `rebuild`,
  `stop`). Public mirror:
  [jacquesh82/hyprindex](https://github.com/jacquesh82/hyprindex), synced
  like HyprFiles and HyprTerm, with a systemd user unit, CI and releases.
- **Components installed alone** (MLG-461): the lock screen, the login
  screen, the polkit agent and the theme engine each get an `install.sh` and
  an `uninstall.sh` in `packaging/<component>/`, on the HyprFiles model, to
  run them without the hyprdesk desktop or its daemon. Each builds its
  binary (or takes one with `--binary`), places it (`--bin-dir`), offers the
  dependencies it needs from `packaging/dependances.tsv`, and does its root
  steps through `pkexec` or `sudo`; `--dry-run` shows everything without
  changing anything. The lock screen sets `/etc/pam.d/hyprdesk-lock` up; the
  login screen sets greetd up with `hyprdesk greeter setup` (the `hyprdesk`
  binary comes along in `/usr/local/bin` as its setup tool, the daemon is
  never started); the polkit agent gets its own user service, which steps
  aside when hyprdesk itself is installed. The lock screen, polkit agent and
  theme engine also have a PKGBUILD. The portal followed with MLG-462
  (`packaging/portal/`, below). The full install is unchanged, and takes
  over a standalone polkit agent or portal.
  `scripts/verify.sh` checks the scripts (`bash -n`, shellcheck) and dry-runs
  each of them (`scripts/verifier-composants.sh`).
- **HyprTerm** (MLG-446 to MLG-454): a terminal emulator of its own, whose
  engine is ported from kitty (escape codes, kitty keyboard protocol, wide
  characters and emoji, scrollback reflowed on resize, hyperlinks, shell
  integration marks) and drawn by iced. It follows the desktop theme live —
  the theme engine now publishes 16 ANSI colors (`ansi_0` … `ansi_15`) —,
  uses the Mindlog Terminal font (embedded, now with italics, braille and
  sextants), selects with the mouse (word, line, rectangle), copies to the
  primary selection and the clipboard, opens links with Ctrl + click, and
  lets programs use the mouse and OSC 52. Its throughput matches kitty's.
  Installed as `hyprdesk-term` with a `hyprterm` link, it works without
  hyprdesk on any Wayland desktop, and appears in Settings → Applications →
  Terminal. One server holds every window (MLG-452): a second `hyprterm`
  hands its command, folder and environment over and exits, the window
  opening in a few tens of milliseconds. Tabs make the title bar (drag to
  reorder, drag out to detach, move to another window from their menu),
  tabs split into panes like kitty, a new tab or pane opens in the current
  folder, closing a terminal with a running program asks first, and a
  right-click menu copies, pastes, opens links and splits. Shortcuts are
  kitty's and gnome-terminal's (`docs/hyprterm/README.md`).
- **Public mirrors of HyprFiles and HyprTerm**:
  [jacquesh82/hyprfiles](https://github.com/jacquesh82/hyprfiles) and
  [jacquesh82/hyprterm](https://github.com/jacquesh82/hyprterm), each a
  standalone workspace that builds alone, with its packaging (install
  script, PKGBUILD), CI and releases on tags. hyprdesk stays the source of
  truth: `scripts/miroir.sh` assembles each mirror from its manifest
  (`packaging/miroirs/*.liste`) and the `Miroirs` workflow syncs it on every
  push to `main` that touches it, one commit citing the hyprdesk commit.
- **HyprTerm and HyprFiles by default**: the installer makes them the
  terminal and the file manager (Settings → Applications, `xdg-terminals.list`
  and `inode/directory` in `hyprdesk-mimeapps.list`) unless another one was
  chosen; a system value such as kitty or Thunar is not a choice, a choice
  made in Settings is never replaced.
- **Open a terminal** (MLG-454): `SUPER + Return` (`keys.terminal`) runs the
  new `hyprdesk term`, the terminal chosen in Settings → Applications.
- **Your own shortcuts** (MLG-445): Settings → Shortcuts gets an **Add a
  shortcut** button (also found by the Settings search). It captures a key
  combination, then opens an application (searched by name, keyword or
  command), runs a command, opens a file, a folder or an address, or does a
  hyprdesk action. Conflicts are reported before saving, with **Replace** or
  **Cancel**. The shortcuts are kept in `keys.custom` of `settings.lua`, set
  by hyprdesk in every desktop mode, never written into `hyprland.lua`; they
  are listed with the origin “personal”, and can be edited, turned off and
  deleted. `hyprdesk config get|set|unset keys.custom.<combo>` lists, adds and
  removes them; `hyprdesk keys` shows them; `hyprdesk launch <app>` is new.
- **USB devices, opened only once you allow it** (MLG-433): the
  `hyprdesk-portal` host now serves the portal's Usb interface. When a
  sandboxed app (a Flatpak firmware flasher, a 3D printer or board tool)
  asks to open a USB device, hyprdesk's "Access to a USB device" card opens
  as a real window attached to the app: the app, the device named from udev
  (vendor and product), its IDs, whether it wants to read or also write, and
  one checkbox per device when there are several. "Allow" lets the portal
  open the device for the app; "Decline", Escape or closing the window give
  nothing, and Enter alone never allows. "Remember this choice" keeps the
  grant, so the same request goes through without asking; remembered grants
  are listed and can be removed in Settings → Applications → Application
  permissions. `hyprdesk doctor` has an "App access to USB devices" line.
- **Sharing your name and avatar, only when you say so** (MLG-426): the
  `hyprdesk-portal` host now serves the portal's Account interface. When an
  app asks who you are (to sign what you share, to fill in a profile),
  hyprdesk's "Personal information" card opens as a real window attached
  to the app: who is asking, the reason it gives, your avatar, your full
  name and your user name. "Share" gives them to the app; "Decline", Escape or
  closing the window give nothing, and Enter alone never shares. The name
  and avatar come from AccountsService when it is running, otherwise from
  your account (GECOS field) and `~/.face`. xdg-desktop-portal-gtk stays as
  the fallback (`hyprdesk;gtk`); your own choice in the portal preferences
  is kept. `hyprdesk doctor` has a "Name and avatar shared with apps" line.

- **Adding app launchers, confirmed by hyprdesk** (MLG-430): the
  `hyprdesk-portal` host now serves the portal's DynamicLauncher interface.
  When an app offers to add a launcher — a browser's "Install as app" for a
  web app, a software center — hyprdesk's "Add a launcher" card opens as a
  real window attached to the app: the launcher's icon, its name in a field
  you can edit, and the web app's address. "Add" confirms, "Cancel" or
  Escape do not; an empty name cannot be added. Only software centers
  (GNOME Software, KDE Discover) and hyprdesk may add a launcher without the
  card. The launcher shows up right away in the Launcher and the dock:
  hyprdesk now reloads its list of applications as soon as an app is
  installed, added or removed, without a restart. xdg-desktop-portal-gtk
  stays as the fallback (`hyprdesk;gtk`); your own choice in the portal
  preferences is kept. `hyprdesk doctor` has an "Application launcher
  installs" line.

- **Printing in hyprdesk's theme** (MLG-425): the `hyprdesk-portal` host
  now serves the portal's Print interface. When an app prints through the
  portal (Firefox, LibreOffice, Papers, Flatpak apps…), hyprdesk's print
  dialog opens as a real window attached to the app: printer and its state
  in plain words, pages (all, current, selection, a range), copies, two-sided
  and color when the printer supports them, orientation, paper size, pages
  per sheet, and the sheet drawn to scale — with the real first page when
  the app sends the document straight away. The job goes to CUPS with `lp`
  (CUPS is only read otherwise: no queue or default is ever changed), and a
  notification says when it was sent, printed, or stopped and why. Without
  CUPS, or without a printer, the dialog says so and only allows Cancel.
  xdg-desktop-portal-gtk stays as the fallback (`hyprdesk;gtk`); your own
  choice in the portal preferences is kept. `hyprdesk doctor` has an
  "Application printing" line with the state of CUPS, and the portal is not
  restarted while a print job is being sent.
- **SUPER + E opens HyprFiles** (MLG-441): a new default shortcut,
  `keys.files`, opens HyprFiles (`hyprdesk-scout`) in every desktop mode
  (`hyprdesk files`). Without HyprFiles, the file manager chosen in
  Settings → Applications opens instead, and `hyprdesk doctor` and
  Settings → Applications say so. It is set in Settings → Shortcuts or with
  `hyprdesk config set keys.files <combo|none>`, with the usual conflict
  detection. A `SUPER + E` already bound in `hyprland.lua` or a file it loads
  (`binds.lua`) is reported by `hyprdesk hyprland-check` as a duplicate of
  hyprdesk's shortcut, and `hyprdesk hyprland-fix binds.lua:<line>` comments
  it out, after a check by Hyprland.
- **Global shortcuts for apps, bound by hyprdesk** (MLG-431): the
  `hyprdesk-portal` host now serves the portal's GlobalShortcuts interface
  (version 2). When an app (OBS, Discord, a music player, a browser…) asks
  for a global shortcut for the first time, hyprdesk's binding dialog opens
  as a real window: the proposed key (the app's preference when it is free,
  otherwise a free one next to it), "Change" to record another combination,
  "No key", and conflicts with hyprdesk's or Hyprland's shortcuts said in
  plain words. Once bound, the key works at once, even while the desktop is
  shown, and the app is told when it is pressed and released; the choice is
  remembered, so the app is not asked again. A combination already used by
  hyprdesk or Hyprland is never bound. Settings → Keyboard & mouse →
  Keyboard lists every app's shortcuts under "Application shortcuts", to
  change a key, remove it, or forget the app. xdg-desktop-portal-hyprland,
  which bound no key at all, stays as the fallback (`hyprdesk;hyprland`);
  your own choice in the portal preferences is kept. `hyprdesk doctor` has
  an "Application global shortcuts" line, and the portal is restarted only
  when no app holds a global shortcuts session.
- **Screen sharing in hyprdesk's theme** (MLG-428): when an app shares the
  screen (a video call in a browser, OBS…), the choice now opens hyprdesk's
  "Share Screen" card, a real dialog window, instead of
  xdg-desktop-portal-hyprland's Qt picker: screens and windows with live
  thumbnails, or an area drawn with slurp, and a box to let the app resume
  the share without asking again. xdg-desktop-portal-hyprland still produces
  the stream; hyprdesk adds its picker to `~/.config/hypr/xdph.conf` when the
  daemon starts (an existing file is copied once to `.avant-hyprdesk.bak`,
  a picker you chose is kept) and restarts xdph only when nothing is being
  shared. A new "Screen sharing" bar module shows, only during a share, what
  is shared. `hyprdesk doctor` says who picks the screen or window, xdph's
  version and whether grim and slurp are missing.
- **Screenshots and color picking requested by apps, by hyprdesk**
  (MLG-427): the `hyprdesk-portal` host now serves the portal's Screenshot
  interface (version 3, with targets). An interactive request opens a
  "Screenshot" card in hyprdesk's theme, as a real dialog window: an area, a
  window, the entire screen or the active window. The picture is taken with
  hyprdesk's own capture tools (hyprshot, grim), saved in Pictures/Captures
  and handed to the app; nothing is copied to the clipboard. Permission for
  non-interactive screenshots stays with the portal's permission store and
  hyprdesk's permission card. `PickColor` uses hyprpicker when installed;
  otherwise a notification and `hyprdesk doctor` say it is missing. The
  portal preferences now give Screenshot to `hyprdesk;hyprland`, so
  hyprland still answers if hyprdesk's host is missing.
- **Permission requests and "Open With", in hyprdesk's theme** (MLG-388):
  the `hyprdesk-portal` host now serves the portal's Access and AppChooser
  interfaces, as real windows like its other dialogs (movable with
  Alt + drag, attached to the app and modal for it alone). The permission
  card (camera, location, screenshots, background image, running in the
  background) shows the app, the request and its choices; Enter never
  grants, Escape or closing the window denies. The "Open With" card lists
  the apps in Quick Look's order, follows `UpdateChoices`, and its "Always
  open this type with this application" box writes `hyprdesk-mimeapps.list`,
  never the shared `mimeapps.list`. Settings → Applications → Application
  permissions says who answers these requests and lists the camera,
  microphone and location permissions apps have received, each removable.
  Both interfaces are declared in `hyprdesk.portal` and added to the portal
  preferences only where no line exists; `hyprdesk doctor` lists them under
  "freedesktop services".
- **Hot corners can ask for a modifier key** (MLG-412): as on macOS, each
  corner can require ⌘ Super, ⌥ Alt, ⌃ Ctrl or ⇧ Shift to be held down, on
  hover as on click, so it no longer fires by accident (Settings → Desktop →
  Hot corners, under each corner's action; `corners.<corner>_modifier`).
  A corner never has the keyboard: the core (`src/modkeys.rs`) asks
  Hyprland's `hl.is_key_down` when the delay has run out, then again while
  the pointer stays in the corner. No bind is added, so none of the user's
  shortcuts is consumed or changed. Without a key, nothing changes.
- **Phone continuity through KDE Connect** (MLG-375): a "Phone" bar module,
  added once to the bar and hidden until a paired phone is reachable, shows
  its battery (amber at 20 %, red at 10 %, unless charging); its menu rings
  the phone ("Find my phone") and sends it the clipboard. Quick Look gets
  "Send to …" for files (so the `:f` search too), next to the desktop's
  "Share…". A core service (`src/kdeconnect.rs`) talks to `kdeconnectd` on
  the session bus, followed live by signals rather than `kdeconnect-cli`, and
  never starts it by D-Bus activation; the clipboard is shared both ways
  by `kdeconnectd` itself and the phone's notifications land in the
  notification centre. `hyprdesk phone [list | ring | clipboard | send]`;
  `hyprdesk doctor` reports a missing or stopped `kdeconnectd` and each
  device's plugins.
- **Folder usage, as a chart** (MLG-417): Quick Look on a folder, the file
  dialog's preview pane and HyprFiles show what a folder holds — a stacked
  bar by category (images, videos, sounds, documents, code, archives, other)
  with its legend (size, number of files, share), the largest subfolders as
  gauges, and how old the figures are ("computed 3 h ago") with a "Refresh"
  button. A core service (`src/dirstats.rs`) walks the folder off the UI
  thread, bounded in entries, time and depth, without following links or
  crossing file systems, and keeps a dated cache shared by every surface
  (stale after 24 h or when the folder changes). Thunar gets it through its
  "Quick Look" action; HyprFiles and other file managers through
  `hyprdesk dirstats <folder> [--refresh] [--json]`. Partial counts say "at
  least"; the screen reader reads the chart as lines of text.
- **Preview pane in the file dialog** (MLG-415): hyprdesk's file dialog
  shows the selected row in a pane to the right of the list — a compact
  Quick Look (picture, first page of a PDF or document, video thumbnail,
  cover or waveform of a sound, start of a text) above the file's facts
  (type, size, duration, dimensions, date, location). It follows the
  selection with Quick Look's renders and cache, off the UI thread, and its
  indicator while they take time; nothing plays in it. The “Preview” button
  and Ctrl + Shift + P fold and unfold it, and the choice is remembered; a
  window narrower than 1020 px folds it by itself. Space still opens Quick
  Look, typing stays in the field.
- **Idle waits for a video to end**: every hypridle step hyprdesk writes
  (dim, lock, screens off, suspend) now carries a `condition_cmd` —
  `hyprdesk idle video-playing`, re-checked every 5 s (`condition_retry`).
  While a video plays, the step defers; when playback ends or pauses, idle
  resumes within seconds. Players that inhibit themselves were already
  honored by hypridle (Wayland `idle-inhibit` for mpv; the
  `org.freedesktop.ScreenSaver` name hypridle holds, for Chromium, Firefox
  and VLC; the Inhibit portal served by hyprdesk-portal, held as a logind
  `idle` block inhibitor). The hold catches the ones that ask nothing — a
  front-end that omits inhibition, a browser that drops it: detection goes
  through MPRIS (`PlaybackStatus` “Playing”, `crate::idle_video`) — video
  players by bus name (mpv, VLC, Celluloid, SMPlayer, Haruna, Totem, Kodi…),
  browsers (Brave, Chromium, Firefox…) treated as video, a `xesam:url`
  naming a video file, and the `mpris:trackid` a browser leaves behind the
  playerctld mirror. No bus or unreachable player: idle proceeds — when in
  doubt, it guards. The lock never waits for a video when a workstation
  policy enforces locking (`policy::idle_lock_max`). New setting `idle_video`
  (on by default, Verrouillage → Veille) and new command `hyprdesk idle
  video-playing` (exit 0 while a video plays, names the players).
- **The macOS panes hyprdesk does not have yet, announced “to come”**:
  Concentration (`focus`, the Do Not Disturb of the notification centre is
  already in place), Screen Time (`screentime`), Accessibility (`accessibility`,
  where the existing AT-SPI bridge, Full Keyboard Access and Theme's
  contrast/transparency/motion settings will gather), Privacy & Security
  (`privacy`), Screen Saver (`screensaver`), Users & Groups (`users`),
  Internet Accounts (`accounts`) and Printers & Scanners (`printers`). Each
  opens on a common body (`plugins::a_venir`): « Ce volet arrive dans une
  version future de hyprdesk » and the list of what the pane will cover.
  Each is navigable like any page — sidebar, settings search,
  `hyprdesk settings <id>` (aliases: `concentration`, `temps-ecran`,
  `stockage`, `langue`, `a11y`, `securite`, `economiseur`, `utilisateurs`,
  `goa`, `cups`…), keyboard, accessibility tree, `hyprdesk config
  plugin.<id>` — and drawn glyphs join the icon set (printer, disk, shield,
  hourglass, globe, two users, flag, accessibility figure, starry screen).
  Filling one, later, is replacing its `a_venir` call with the real page.
- **Background portal served by hyprdesk**: a sandboxed application that
  wants to run in the background (or autostart) meets a themed card —
  « Autoriser » / « Fermer » with a checkbox to also launch it at login.
  `EnableAutostart` writes a marked entry in `~/.config/autostart/`,
  visible and manageable in Settings → Autostart; `hyprdesk-portals.conf`
  routes `org.freedesktop.impl.portal.Background` to hyprdesk.
  `GetAppState` stays empty (window tracking remains the frontend's own;
  reported).
- **Inhibit portal served by hyprdesk**: a sandboxed application (Flatpak
  video player, burner…) asking to prevent system sleep gets a real
  `systemd-inhibit` hold per request — released when the application closes
  its request, or with the portal companion. `CreateMonitor` publishes the
  end-of-session object and `QueryEndResponse` is honored;
  `hyprdesk-portals.conf` routes `org.freedesktop.impl.portal.Inhibit` to
  hyprdesk.
- **Wallpaper portal served by hyprdesk**: the “Set as wallpaper” action of
  image viewers, browsers, and Flatpak applications reaches hyprdesk. A
  preview-and-confirm card (themed: image shown, destination choice —
  desktop, lock screen, or both — overriding what the app asked for) opens
  in the portal companion; the image is copied to hyprdesk's wallpaper
  folder (`~/.local/share/hyprdesk/fonds/`) and set through the usual
  `wallpaper` and `lock_image` settings; cancelling leaves nothing behind.
  The portal file declares the interface and `hyprdesk-portals.conf` routes
  `org.freedesktop.impl.portal.Wallpaper` to hyprdesk.
- **Portal backend foundation**: a dedicated `hyprdesk-portal` companion
  binary holds the backend name
  (`org.freedesktop.impl.portal.desktop.hyprdesk`) on the session bus —
  started with the hyprdesk service (`Wants=`) or activated by D-Bus — so
  restarting or upgrading the daemon never cuts the backend. It ships with
  its `hyprdesk.portal` declaration (`UseIn=hyprdesk;Hyprland`), D-Bus
  activation file, and systemd user unit; packages, `scripts/install.sh`,
  `scripts/uninstall.sh` and `hyprdesk doctor` know it. The reusable
  `Request` model of the backend API (published at the handle path,
  `Close` honored) moves into the socle; no portal interface is served yet —
  FileChooser stays where it is until it is wired, the socle holds the name
  and waits.
- **Default apps in the hyprdesk desktop's own file**: the choice made in
  Settings → Applications (and the first-run wizard) goes to
  `~/.config/hyprdesk-mimeapps.list`, read before the common
  `mimeapps.list` files of the MIME Applications specification — the
  common file is no longer modified (`xdg-mime` is out: file opening, the
  “Open with” suggestions and `hyprdesk open <role>` all read the
  hyprdesk file first, then the specification's chain, desktop files
  before shared ones, [Removed Associations] honored). Uninstalling
  removes the file.
- **Portal preferences for the hyprdesk desktop**:
  `/usr/share/xdg-desktop-portal/hyprdesk-portals.conf` ships with the
  package (or is installed by `scripts/install.sh`): screen capture and
  global shortcuts stay with hyprland, everything else with gtk. The
  file-dialog choice of Settings → Applications now writes the user's
  `hyprdesk-portals.conf` — the value previously written to
  `hyprland-portals.conf` moves over at daemon start and Hyprland's own file
  is left alone — and `hyprdesk doctor` says which preferences file the
  portal really reads.
- **hyprdesk declared as a desktop (XDG)**: a “hyprdesk” session joins
  `/usr/share/wayland-sessions` — shipped by the package, or installed by
  `scripts/install.sh` — declaring the `hyprdesk;Hyprland` desktops. At
  session start `XDG_CURRENT_DESKTOP` is `hyprdesk:Hyprland`, Hyprland only
  setting “Hyprland” when the variable is missing: freedesktop integration
  can now be named after hyprdesk (`hyprdesk-portals.conf`,
  `hyprdesk-mimeapps.list`). The hyprdesk greeter passes the session's
  `DesktopNames` as `XDG_CURRENT_DESKTOP` to the session it opens, lists the
  “hyprdesk” and “Hyprland” sessions first, and reads `XDG_DATA_HOME` as
  well. The launcher, the dock and their pickers respect `OnlyShowIn` /
  `NotShowIn` against the declared desktops. Uninstalling removes the
  session: the original value comes back at next login.
- **Weather module in the Panorama** (`meteo`): the Shortcuts profile strip
  shows the current conditions (icon for day or night, temperature, place,
  feels-like, wind, humidity), then the hours to come and the next days —
  whichever fit. The forecast comes from wttr.in (JSON, no account or key)
  through `curl`; the tile reads it again every fifteen minutes while it is
  on screen, or on a tap. The city is set on the Panorama (long press on the
  tile) or in Settings → Plugins → Modules (`plugin_options.panorama`, key
  `meteo.city`; empty: the location worked out from the IP address). Thirteen
  weather glyphs join the icon set (sun, moon, clouds, rain, snow, storm…).
  Preview scenes: `panorama-meteo`, `panorama-meteo-accueil`.
- **Module settings on the Panorama**: a long press on a module's tile — zone
  of a composition, card of the Shortcuts profile strip, catalogue tile —
  opens its settings in a panel on the strip; the welcome zone's edit bar
  gains a « Configurer » key. One panel for every module, one row per setting,
  each module declaring its settings once (`src/panorama/modules/settings.rs`):
  the Weather city, the Notes command and screen. A module without settings
  says so and sends to « Full settings… », which opens Settings → Panorama →
  Modules on the main screen. A setting to type is the one case where the
  Panorama takes the keyboard: it borrows it for the typing, Enter saves and
  gives it back at once, Escape closes, touching the field takes it again. A
  module may answer what was just saved — the Weather says the place the
  service found (« Rezé » for « nantes »); once read, the panel closes by
  itself. On an error (unknown city) it stays, to correct; left alone, it
  closes after three minutes. Preview scenes: `panorama-meteo-reglages`,
  `panorama-notes-reglages`.
- **Dock opacity on the Dock page**: Settings → Dock → Appearance gains
  « Background opacity » (slider, Blur, Adaptive), the same setting as
  Theme → Surfaces → Dock (`theme.effects.dock`), where the glass material
  stays.

### Changed

- **Quick Look renderers in a shared crate** (MLG-462, first step): what
  Quick Look shows of a path and how it makes it — file type, highlighted
  text, `ffprobe`, waveform, thumbnails, PDF pages, Office documents through
  LibreOffice, HTML pages through Firefox, folder usage and its cache, the
  `media-player` process, file categories, the rendering indicator — moves
  to `crates/hyprdesk-preview`, which depends on neither iced, nor
  iced_layershell, nor the daemon. The daemon draws from it unchanged; the
  portal's file dialog and HyprFiles are next. Second step: the Quick Look
  card is now a self-contained iced component (`ui::quicklook::QuickLook`:
  its state, messages, keys, view and subscriptions; the host lends it its
  fonts, theme, icons and menu, and does what it hands back: close and give
  the keyboard back, show in folder, launch an application), mounted by the
  daemon (`ui/quicklook_demon.rs`) and ready for the portal. Nothing changes
  on screen: the Quick Look and file dialog preview scenes render
  pixel-identical. Third step: the portal draws the file dialog
  itself. `hyprdesk-portal` no longer hands each FileChooser call to the
  daemon: the card is an iced component (`ui::filechooser::Dialogue`), hosted
  by the portal in its own thread (`src/portal_fichiers.rs`), started on the
  first request and stopped when idle, with the same theme as the daemon
  (settings, active theme pack, fonts, icon theme). Everything stays: filters,
  preview pane, Space for Quick Look (now shown by the portal too, with
  `hyprdesk-portal media-player` for videos), Ctrl+F through the file index,
  saving with overwrite confirmation, one card at a time, a request dropped
  by `Request.Close` or by the app leaving the bus closes its card. With the
  daemon stopped or restarting, Ctrl+O still opens hyprdesk's dialog instead
  of GTK's. Fourth step: the daemon no longer serves the dialog at all. Its
  private name `today.mindlog.hyprdesk.FileChooser` and the portal's relay to
  it are gone; `hyprdesk doctor` says the card is shown by `hyprdesk-portal`
  without the daemon, and warns when an older daemon still holds that name
  (restart hyprdesk). A bus test checks that FileChooser answers with no
  daemon on the bus (`portal_fichiers::tests::filechooser_sans_le_demon`, in
  `scripts/verify.sh`). Fifth step: the portal installs alone.
  `packaging/portal/install.sh` and `uninstall.sh` (on `packaging/composant.sh`,
  with a PKGBUILD) place `hyprdesk-portal`, its user service and D-Bus
  activation, `hyprdesk.portal` without Wallpaper (the wallpaper is set
  through the desktop), the preferences of the session's desktop when it
  has none, and restart the backend and the frontend when no request is
  pending (`hyprdesk-portal relancer`, through `src/portal_relance.rs`).
  Ctrl+F no longer needs the `hyprdesk` binary: the portal starts the file
  index itself (`hyprdesk-portal index daemon`). Weight, measured on the
  release build: 41.7 MiB (43,719,680 bytes), up from 28.1 MiB before
  MLG-462 (the dialog, Quick Look and their renderers are drawn in it now);
  `ldd` is unchanged, the C library only (libc, libm, libgcc_s), Wayland,
  xkbcommon, Vulkan, fontconfig and libmpv being opened at run time; it
  links the hyprdesk library and so its 395-crate graph (`cargo tree -e
  normal`, `hyprdesk-preview` included), of which the linker keeps what the
  portal reaches. The old private name no longer appears in the binary.
- **Install and update scripts: every binary and every optional dependency,
  from one list** (MLG-442): optional dependencies now come from a single
  table, `packaging/dependances.tsv` (the feature, the package on Arch,
  Debian/Ubuntu, Fedora and openSUSE, and the command, file or library
  probed). `scripts/install.sh` offers what is missing from it at the
  "Optional dependencies" step (`--optional-deps ask|all|none`, the terminal
  and iced assistants show the missing ones), and `scripts/update.sh` lists
  them, then offers those still missing after an update (same option). The
  table now covers what the recent features need: mpv and libmpv (Quick
  Look playback), Firefox (HTML), LibreOffice (office documents),
  hyprpicker, restic, KDE Connect, Tesseract, ffmpegthumbnailer, Poppler,
  and CUPS (`lp`, `ipptool`) for printing, which `hyprdesk doctor` now
  reports, as well as `pkexec`. `hyprdesk doctor`, the PKGBUILD, `.SRCINFO`
  and the deb, rpm and Arch packages are checked against it by the tests.
  All the repository's binaries (`hyprdesk`, `hyprdesk-lock`,
  `hyprdesk-greeter`, `hyprdesk-polkit`, `hyprdesk-portal`,
  `hyprdesk-theme-engine`, `hyprdesk-scout` and its `hyprfiles` link) are
  installed, updated and removed the same way by `install.sh`, `update.sh`
  and `uninstall.sh`, from the package or from a build; a test compares the
  list with the workspace. A build install now remembers its commit, so
  `update.sh` rebuilds when the repository has moved on, or when a binary
  is missing; only `hyprdesk.service` is restarted, and hyprdesk restarts
  the portal backend, then the portal, with no request in progress.
  The AUR package now ships `hyprdesk-portal` and its portal files.
  `uninstall.sh` also removes the root copies of a build (`/usr/local/bin`)
  and hyprdesk's screen sharing picker from `xdph.conf`.

- **XDG autostart is on by default, without duplicates** (MLG-422): the
  applications of `~/.config/autostart` and `/etc/xdg/autostart` now start
  once per session out of the box, on new installs as on existing ones
  that never chose (hyprdesk is the default for the freedesktop services it
  provides). An entry is skipped when something else already starts its
  program: systemd's own `xdg-desktop-autostart.target`, an active line of
  `hyprland.lua`, `autostart.lua`, a hyprdesk component, a systemd user
  service (active or enabled), or a polkit agent or notification daemon
  that hyprdesk replaces. Settings → Autostart → Applications, `hyprdesk
  autostart list` and a new `hyprdesk doctor` section say what is started,
  what is skipped and why. An explicit `autostart = false` is kept.
- **Settings navigation follows the macOS System Settings sidebar** (the
  osimulator « macOS 27 » organisation): sixteen groups in the pane order —
  « Réseau et Bluetooth » (Network, Bluetooth), « Énergie et notifications »
  (Power, Notifications, Sound, and the to-come Concentration and Screen
  Time), « Général » (About opens it, like macOS General: Storage, Autostart,
  Language & Region, Date and time, Backup, History, Sharing), « Apparence »
  (Theme, Theme modules, Animations), « Accessibilité », « Centre de
  contrôle » (Bar, Panorama, Modules), « Assistant » (LYRA), « Spotlight »
  (Launcher, File index), « Confidentialité et sécurité », « Bureau et Dock »
  (Desktop, Dock, Icons, Widgets, Applications), « Fenêtres » (tiling, which
  macOS folds into Desktop & Dock), « Écrans et fond d'écran » (Screens,
  Screen colours, Wallpaper, Screen Saver), « Verrouillage et comptes »
  (Lock screen, Passwords, Login screen, Users & Groups, Internet Accounts),
  « Clavier et souris », « Imprimantes et scanners », and at the end
  « Configuration » (Installed, Performance, Hyprland configuration). The
  panes hyprdesk does not have yet open on the common “to come” body (see
  Added); the others keep their ids and labels (`hyprdesk settings <id>`,
  `hyprdesk config plugin.<id>`, preview scenes, the tour); `BUILTIN`
  follows the navigation order, so the settings search, `hyprdesk config` and
  LYRA's prompt read the sidebar top to bottom (a test keeps BUILTIN and the
  groups in step).

### Fixed

- **The install assistant shows its terminal**: `install.sh` now runs in a
  terminal on the right of the assistant window (HyprTerm's engine), so
  `sudo` asks for the password where you can see and type it, and the final
  report stays readable there. Before the install starts, that panel shows
  the command the answers give and how root steps will be asked. Enter
  moves to the next page, then starts the install.
- **HyprTerm no longer dies when started detached**: opened by `setsid` (or
  as a session leader without a terminal), the program's pseudo-terminal
  became the caller's controlling terminal and the caller got `SIGHUP`.
- **The nightly install opens the assistant again**:
  `install_nightly_build.sh` passes `--from-source` to `install.sh`, which
  took it for a choice made in advance and skipped the assistant (mode,
  login screen, LYRA…) without a word. It now opens, and the install it
  runs still builds the repository instead of the published release.
- **No more “Hyprland was started without start-hyprland” warning**
  (MLG-459): the “hyprdesk” session now starts Hyprland through
  `start-hyprland`, Hyprland's watchdog (`Exec=start-hyprland`, as in
  Hyprland 0.57's own session; `TryExec=Hyprland` keeps it offered). The
  hyprdesk login screen runs the session's command as it is.
  `scripts/install.sh` and `scripts/update.sh` now update the session in
  `/usr/share/wayland-sessions` when it differs from the repository's, not
  only when it is missing (root through pkexec or sudo, as before); the AUR
  `PKGBUILD` ships the session too. `hyprdesk doctor` (Installation) says
  whether Hyprland runs under the watchdog, and when a session starts it
  directly: the “hyprdesk” session is updated by `update.sh`; inside
  Hyprland, the advice is to pick a session that goes through
  `start-hyprland`, and your login manager is left alone. The warning goes
  away at the next login.
- **Apps found by their other names in the launcher** (MLG-443): the
  launcher's search (list and grid) no longer compares only an app's name.
  It also looks at the generic name and keywords of its `.desktop` entry, in
  your language, at the program it runs and at its identifier, each a little
  behind the name, and shows under the app what matched when it is not the
  name (“Keyword: scout”, “Command: hyprdesk-scout”). “scout” now finds
  HyprFiles, whose entry also gains keywords (`scout`, `files`, `folders`;
  `fichiers`, `dossiers`, `explorateur` in French). The app pickers of
  Settings (desktop icons, workspace rules) follow the same rule.

- **Portal versions read as 0, and the portal restarted before its backend**
  (MLG-439): every interface of the `hyprdesk-portal` host now publishes
  its `version` property under the name the specification uses (it was
  `Version`, which the portal never reads), with the version of the
  xdg-desktop-portal 1.22 interface files. After an install or update, the
  daemon first restarts a `hyprdesk-portal` whose program was replaced,
  then the portal, and only when no request goes through them (an open
  dialog, a held inhibition); the portal is also restarted when its view no
  longer matches the host (Screenshot seen as version 2 with no target).
  `hyprdesk doctor` compares, in a new section, the version the portal sees
  with the host's.

- **File dialog that never opened (Ctrl+O doing nothing)**: a file-dialog
  choice is written only if that portal implementation really serves the
  dialog on the bus — GNOME's does not outside a GNOME session, although its
  `.portal` file claims it; Settings → Applications greys it out with the
  reason and `hyprdesk config set file_dialog` refuses it. « Each
  application's own » leaves no file-dialog line behind (hyprdesk no longer
  backs up its own portal file), the carry-over from `hyprland-portals.conf`
  follows the setting instead of the old file's value, and the daemon brings
  `hyprdesk-portals.conf` back in line with the setting at start.
  `hyprdesk doctor` names the implementation the running portal will hand
  the dialog to, checks that it serves it, and says which preferences file
  that portal reads according to its own `XDG_CURRENT_DESKTOP`.

## [0.2.1] - 2026-11-25

Menus after Apple's guidelines, a bar laid out like the macOS menu bar,
focus control on the full desktop, per-surface materials in the theme, and
fixes for glass surfaces, desktop widgets and GTK themes (MLG-258 to
MLG-342).

### Added

- **Focus on the full desktop** (MLG-327): Settings → Desktop → « Focus on
  the full desktop » (`hd.config({ focus = { … } })`, `focus.*` in
  `hyprdesk config`). « On click »: the clicked window takes the keyboard and
  comes to the front, hovering changes nothing; « When the mouse hovers over
  it »: the hovered window takes the keyboard and comes to the front, also
  between floating windows, after an optional distance; « As outside the
  desktop » leaves Hyprland's own setting. Also: whether the click that
  brings a window forward reaches it, whether an application may come to the
  front by itself, and where the focus goes when a window closes. Hyprland
  only brings a window to the front on a click: following the mouse,
  hyprdesk brings the hovered window forward itself. Set while a screen shows
  the full desktop; the previous values come back when leaving it, and after
  a Hyprland reload.
- `hyprdesk menu hyprdesk | windows | workspaces | help` opens the bar's menus
  (the `menus` module), like a click on their title.

- **Menus, after Apple's « Menus and actions » guidelines** (MLG-306 to
  MLG-311):
  - one menu component for the bar and every right-click menu: at most
    three groups split by a line, an icon per item, a pressed state
    distinct from hover, destructive items in red, keyboard navigation
    (arrows, Home/End, Enter, Escape);
  - **dock menu** — right-click an app in the dock: its open windows
    (with their workspace), New window, the app's own `.desktop` actions
    (e.g. « New private window »), pin or unpin, close its windows;
  - **app actions** — the same menu on right-click in the launcher grid,
    and `.desktop` actions in the menu of an app icon on the desktop;
  - **edit menu** — right-click in any text field: Cut, Copy, Paste,
    Select all (Cut/Copy greyed without a selection or in a password
    field, Paste greyed with an empty clipboard);
  - **Share…** on desktop files: copy the file (paste it in a file manager
    or chat), send it by email (`xdg-email`), send it to a phone paired
    with KDE Connect;
  - **window menu** — click the active window's title in the bar:
    minimize, maximize, fullscreen, floating, on all workspaces, move to
    another workspace, close.

- **Per-screen overrides** (MLG-281): bar height and text scale for one
  screen, chosen by output name or logical resolution (e.g. a 36 px bar on
  a 2570×720 strip) — `screen.<screen>.bar_height` / `.text_scale` keys,
  Settings → Screens, and `[screens."…"] bar_height` in theme packs (your
  own setting wins).
- **Wallpaper framing and treatment** (MLG-280): focal point and zoom for
  « fill », brightness, saturation, contrast and vignette applied when the
  image is decoded; speed and frame rate of video wallpapers; glass tinted
  by the wallpaper's average colour; a light-mode and a dark-mode wallpaper
  in your own settings. `wallpaper.*` keys, Settings → Theme → Components,
  and pack keys.
- **Component appearance** (MLG-279), one registry for CLI keys, theme
  packs and Settings → Theme → Components: dock icon spacing, hover
  magnification, auto-hide and active-app marker; workspace selector as
  numbers or dots, capsule width, wheel switching, occupied marker;
  quick-settings columns and width; notification corner, width, visible
  count, display time and stacking; monitoring alert threshold and gauges;
  clock date line; media cover art (size, card tint from the cover); lock
  screen clock position and panel density.
- **Launcher shape** (MLG-278): card width and maximum height (results
  scroll inside), corner radius, padding, grid columns, row height, visible
  results; what shows before typing (most launched, pinned apps, or the
  field alone); backdrop dimming; opening effect (fade, grow, slide,
  instant) and duration; card at the centre or the top with an offset;
  selection radius, outline and shadow; clicking outside to close; glass
  effect quality. `launcher.*` keys, `launcher_shape = { … }`, Settings →
  Launcher → Launcher shape, and pack `[launcher]` keys.
- **Bar shape** (MLG-277). Left and right edges (vertical bar: stacked
  zones and workspaces, menus opening beside it); length (whole edge, fit
  content, pixels or a percentage) with bounds and alignment; side margins
  for a floating bar; detached groups; corner radius, inner padding, module
  spacing, icon and text size; auto-hide on every style with show/hide
  delays and a reveal zone; reserved space on or off; layer (over windows,
  over fullscreen, under windows). New `bar.*` keys, `hd.bar { shape = … }`,
  a Shape section in Settings → Bar, and pack `[bar]` keys.
- **Theme packs carry shape and layout** (MLG-276). `[bar]`, `[dock]`,
  `[launcher]`, `[workspaces]`, `[lock]`, `[desktop]`, `[notifications]`,
  `[widgets]`, `[controls]` sections set hyprdesk settings (bar thickness and
  edge, dock position and size, launcher style, workspace selector…) when
  the pack is chosen, through the same validated keys as `hyprdesk config`
  and an appearance-only allowlist (never shortcuts, commands or apps).
- **Surface roles and accessibility preferences** (MLG-282, from Apple's
  Human Interface Guidelines). Theme packs give each surface a role —
  `transparent`, `glass_clear`, `glass_regular`, `content_surface` — and a
  fallback material for when it cannot see what is behind it; a stable
  `content` surface sits under launcher results and the Settings detail
  inside their glass; lists fade under the edges of their surface; a
  transparent bar picks its text colour from the wallpaper behind it. New
  colour roles (`focus`, `separator`, `error`, `text_primary`,
  `text_secondary`) and text styles (`label`, `metric`). Settings → Theme →
  Accessibility adds increased contrast and text size next to reduced
  transparency and motion.
- **True glass refraction** (MLG-275). With a theme that asks for refraction
  (the bundled Verre does), hyprdesk's surfaces now bend, blur and tint what
  is really behind them on the GPU (approach of iced_glass, MIT): desktop
  widget cards over the wallpaper and icons; the bar, the dock and the
  full-desktop launcher over their slice of the wallpaper; bar menus and
  Settings over a capture of the screen taken as they open (frozen while
  open). Software rendering keeps the simulated rim. `hyprdesk preview` takes
  `HYPRDESK_PREVIEW_PACK=<pack>` to try a pack.
- **Theme glass on every bar style, true tabular figures, contrast notice**
  (MLG-274). Island's capsule and Convex's niches get the theme's highlight
  and refraction rim; clocks and monitoring use the font's real `tnum`
  figures (vendored iced_graphics passes the OpenType feature); Settings →
  Theme → Colours flags text or accent colours below the contrast targets
  (your own colours are never rewritten).
- **Theme design tokens** (MLG-267 to 273). A theme pack now covers the whole
  look of the desktop, not just colours and opacities:
  - glass: `[glass]` tint, highlight (optionally following the pointer),
    edge refraction, rim and shadow, drawn by hyprdesk over the bar, menus,
    Settings, launcher and widget cards; reusable `light`, `tinted`, `dense`
    presets (and the pack's own) per surface; Hyprland blur size and passes.
    The bundled Verre pack uses them;
  - palette: `action` and `selection` slots, distinct from the accent;
  - contrast: text and UI-marker targets (4.5:1, 3:1) enforced on the pack's
    slots, minimum density of readable surfaces, reduced transparency;
  - typography: sizes per role (every hyprdesk text follows its role),
    weights, line height, tabular figures for clocks and monitoring, pack font
    family;
  - interaction states: hover, pressed, selected, keyboard focus ring,
    disabled — launcher results and tiles;
  - motion: reference duration, easing of all fades, scale and offset of bar
    menus, reduced motion;
  - per-screen overrides: `[screens."DP-1"]` or `[screens."2570x720"]`
    surface effects and text scale.
  Templates read them (`fonts.*`, `motion.*`, `states.*`, `contrast.*`,
  `effects.<surface>.refraction`…), `palette.json` publishes them, and
  Settings → Theme gains Accessibility (reduced transparency, reduced motion;
  `theme.reduced_transparency`, `theme.reduced_motion`).
- **Window borders follow the theme pack in a hyprdesk session** (MLG-264).
  With theme-coloured borders on (Settings → Windows), a pack with its own
  Hyprland template (Nacre…) now gives `appearance.lua` its border, group and
  shadow colours, gradients and alphas included, for the current variant;
  packs without one keep the accent gradient.
- **Adaptive transparency** (MLG-261). A theme pack can declare
  `adaptive = true` (and an `opacity_max` cap) on a surface: over a busy or
  bright wallpaper, the bar and desktop widgets thicken their glass just
  enough to keep text at 4.5:1 where the wallpaper behind them is least
  favourable, measured once per wallpaper. Settings → Theme → Transparency
  has an **Adaptive** switch for the bar and widgets and shows the cap and
  the bar's current opacity; CLI key `theme.effects.<surface>.adaptive`
  (`off`, `on` or a cap). The launcher already adapted and still does.
- **Bar colours that follow light/dark mode** (MLG-263). A bar or module
  colour can name a slot of the theme pack's palette (`active`, `focus`…),
  which changes with the variant, or a fixed dark/light pair
  (`#2dd4bf/#006b5f`): in `hd.bar({ colors = … })`, `hyprdesk config set
  bar.color.accent active`, and Settings → Bar → Colours (theme slot chips,
  **By mode** button; **Choose…** then sets the current mode's colour).

- **Compare blur variants on screen** (MLG-262). Hyprland has no
  refraction and screenshots do not show blur, so the variant (Prism, Water,
  Fluid…) is chosen by eye: `hyprdesk fx compare blur.variant 4,5,6` (or
  `all`, `--seconds`, `--rounds`) sets each value live with its name in a
  Hyprland notification, then puts yours back (Ctrl-C too). Settings →
  Animations → Effects has a **Compare on screen** button.
- **Settings → Theme → Surfaces** (MLG-336, MLG-337): material
  (Transparent, Clear glass, Glass, Opaque surface, or the theme's) and
  opacity for each surface — bar, dock, launcher, Settings and LYRA —, also
  as `theme.effects.<surface>.material`. The Surfaces slider now wins over the
  bar's own opacity, the dock's readability floor follows « Adaptive », and
  the launcher's search and grid carry its opacity.
- **Settings → Theme → Components in tabs** (MLG-332), one per part of the
  desktop (bar and widgets, quick settings, notifications, wallpaper, lock);
  a search shows every section.

### Changed

- **The launcher opens as a centered card in every mode by default**
  (MLG-322): `apps_style` defaults to `spotlight` instead of `auto` (large
  sheet on the full desktop); `sheet` and `auto` stay available.
- **Desktop is a plugin like the others** (MLG-324): Settings list it first
  in the « Plugins » group, with Bar, Dock, Launcher and Panorama (it stays
  in the core: it cannot be turned off). Wallpaper moves to « Appearance »
  and desktop icons to « Plugins », next to widgets; the former « Desktop »
  group is gone. In the code, the desktop surface and its widget layout live
  in `src/ui/plugins/desktop/` (`surface.rs`, `layout.rs`).
- **Bar laid out like the macOS menu bar** (MLG-313), Continuity style:
  - one even slab, edge to edge: no darker islands under its zones (they
    stay with « detached groups »), no accent fill on modules that are on
    (Wi-Fi, Bluetooth — their icon tells the state), no track under the
    desktop-mode switch, a hover that lightens the bar;
  - the « hyprdesk » menu shows the hyprdesk logo, in the bar's ink, like
    the Apple menu;
  - default layout: menus on the left, the active window in the middle,
    status icons, Control Centre and the clock at the right end; Session
    lives in the hyprdesk menu and the workspace numbers are hidden (the
    Workspaces menu lists them; add the `workspaces` module back from
    Settings → Bar). A bar still on the former default (clock in the
    middle) moves to it once at start-up.
- **The bar menus are a module, `menus`** (MLG-317): placed, moved or removed from
  Settings → Bar like any other module (never in « More controls »). Every
  bar gets it once at start-up, first on the left as before; a Continuity
  bar with an empty middle moves its active window there.
- The « Window » bar menu becomes **« Windows »** (MLG-315): every open window,
  grouped by workspace (minimised ones last, the active one ticked), with
  its application icon; a click focuses it and goes to its workspace
  (a minimised window comes back to the shown one). Like the macOS Window
  menu, it starts with the active window's commands (minimise, maximise,
  fullscreen, floating, on all workspaces, move to workspace, close); the
  active window's title in the middle of the bar is a plain label.
- The Continuity control center no longer overflows (MLG-321): labels are
  cut to their tile, the card takes its height again once the screen's
  brightness is known (DDC/CI answers after it opens), and a scroll bar, if
  any, sits beside the tiles.
- The unread-notifications badge sits on the notifications (bell) module,
  no longer on the clock (MLG-330); the clock opens the calendar.
- The Workspaces menu shows each workspace's desktop mode (windows only,
  launcher only, full desktop) (MLG-328); the Windows menu names the window
  its commands act on (MLG-329).
- Settings → Bar marks the Graphite, Island and Convex styles « In
  development » and only lists them with advanced settings on (the style in
  use always shows) (MLG-331).
- **Windows and hyprdesk share their corners** (MLG-320): Hyprland's
  `decoration.rounding` defaults to 12 px when neither Effects nor the theme
  pack set it, and the Settings drawer uses the same radius.
- The launcher opens again with **SUPER + R** by default (MLG-319)
  (SUPER + Space since the macOS shortcuts); `keys.search` still changes it.
- Settings open again with **SUPER + SHIFT + D** by default (MLG-316) (SUPER + comma
  since the macOS shortcuts); `keys.settings` still changes it.
- Opening Settings no longer changes the bar (MLG-314): modules become draggable only
  on the Bar page, and without darker islands under the zones.
- **Continuity control center, laid out like macOS's** (MLG-318): a narrow card under
  its bar module instead of the full-width dashboard. Wi-Fi and Bluetooth
  in one tile (round toggle in the accent colour, network or device below;
  the title opens the details), a Silence tile, two square tiles (night
  light and screenshot when their widgets are there, otherwise lock and
  screens), Display and Sound bands with thick sliders (the speaker symbol
  mutes, the side button opens the sound card and its output choice), and
  the track playing. Calendar, notifications, system and network stay on
  their own cards and modules.
- The Sound page's mute button reads « Couper le son » / « Rétablir le
  son » (« Mute » / « Unmute »), so that « Couper » is the edit menu's Cut.
- **The dock is a plugin of its own** (MLG-305): Settings → Dock (Content,
  Appearance with its style — spacing, magnification, auto-hide, active
  marker, formerly in Theme → Components —, Pinned), turned off on its own
  (`hyprdesk config set plugin.dock off`). The Launcher plugin now only
  holds the application launcher (Applications, Shape, Shortcut) and is
  part of the core. An old `disabled_plugins = { "launcher" }` turns the
  dock off, as before.
- **Default bar** (MLG-341), Continuity style: menus on the left, the
  active window and workspaces in the center, then tray, media, network,
  Bluetooth, battery, volume, desktop, notifications, control center and
  clock. Modules that hide themselves when idle (keyboard, night light,
  brightness, removable media, captures, updates) are no longer placed by
  default: Settings → Bar adds them.

### Fixed

- **The window border goes around the Hyprbars title bar** (MLG-326): it
  used to round itself under the bar, around the content only; hyprdesk now
  sets `bar_precedence_over_border` by default.
- **Hyprbars title bar in one colour on the active window** (MLG-325):
  Hyprland's optimised blur painted itself over a bar that is « part of the
  window », leaving a translucent rectangle inside a rim of the bar colour.
  hyprdesk turns `decoration.blur.new_optimizations` off while Hyprbars is
  loaded and gives the configured value back when it unloads.

- **Theme engine** (MLG-266): a pack's `[wallpaper]` was documented but
  silently ignored — it is now applied (per variant too) when the pack or its
  variant changes; `[fonts]`, `[icons]`, `[cursors]`, `[sounds]` took the
  farthest ancestor's instead of the closest, and `[fonts]` now merges field
  by field; an effect giving only `blur` (in a variant) reset the opacity to 1;
  the iced theme's success and warning colours were fixed, dark-theme colours.

- **`hyprdesk-theme-engine use --mode dry-run` no longer applies the theme**
  (MLG-258): it wrote the active theme before the dry run, and the daemon's
  watcher then applied the pack for real.
- **Inherited templates are read from the parent pack** (MLG-259): a pack
  with `[inherits]` looked for its parent's templates in its own folder (and
  lost a parent's `template` when it only redeclared `reload`); templates are
  now looked up from the pack to its ancestors, target declarations merge
  field by field.
- **`generate` covers every file and follows the active variant** (MLG-260):
  files outside `~/.config` (installed GTK theme) and gsettings values made it
  fail; it now names them after their XDG root and lists settings in
  `gsettings.txt`. `generate` and `apply` resolve the active theme's variant
  instead of the system colour scheme.
- **Unreadable menus in GTK and Electron apps** (MLG-342, e.g. MarkText):
  the theme engine recoloured Adwaita from `/usr/share/themes/Adwaita`, an
  empty stub, so the installed `hyprdesk-<pack>` theme had no styles and
  menus no background. Adwaita is now extracted from GTK (`gresource`) and
  recoloured like any base theme.
- **Desktop widgets no longer overlap** (MLG-340) when the screen changes
  size or the Settings drawer opens: each one takes the free spot nearest its
  anchor.
- **Two-line desktop icon names** (MLG-339) fit inside their background and
  the selection; longer names end with an ellipsis.
- **Glass and clear glass show the windows behind** the bar, dock, launcher
  and Settings (MLG-338) instead of a slice of wallpaper.
- **Bar menus no longer open in the middle of the screen** after a config
  reload (MLG-335).
- **Permanent workspaces stay on the primary screen** (MLG-333): workspaces
  1 to N no longer move to the focused secondary screen on a config reload.

## [0.2.0] - 2026-11-22

The theme engine at the centre: one pack drives Hyprland, hyprdesk, GTK,
Qt, kitty and iced apps, applied in full from Settings (Hyprland options,
fonts, icons, cursors, sounds), readable on light themes too, with a new
Theme modules page, a LYRA shortcut, touchpad gestures and the advanced
settings reorganised (MLG-142 to MLG-255).

### Added

- **A theme's Hyprland options apply from Settings** (MLG-255). Picking a
  pack that declares `[hyprland.options]` (rounding, gaps, borders, blur,
  animations) now writes them at the top of `appearance.lua`; your own
  window and animation settings, written after, still win.
- **iced applications card** (MLG-252, Settings → Theme modules): hyprdesk
  and iced apps linked to `hyprdesk-theme-client` follow the theme palette
  live; the card shows it (and where `palette.json` lives), with no switch
  since there is nothing to turn off.
- **LYRA shortcut** (MLG-220): `SUPER + SHIFT + L` opens LYRA, the AI
  assistant, and closes it when shown, in every mode (`keys.assistant`,
  Settings → Shortcuts).
- **Touchpad gestures** (MLG-142, Settings → Keyboard and mouse → Gestures): fingers
  and direction bound to an action (switch workspace, special workspace,
  move, resize, close, fullscreen, floating, cursor zoom), written as
  `hl.gesture` in `inputs.lua`; the raw `gestures.*` options follow under
  advanced settings.
- **Per-device settings** (MLG-142, Keyboard and mouse → Devices, advanced): speed,
  acceleration, natural scrolling, left-handed, tap to click, keyboard layout
  or bound screen for one keyboard, mouse, touchpad or tablet (`hl.device`),
  chosen from the connected devices.
- **Layer and workspace rules** (MLG-144, Windows → Rules, advanced) next to window
  rules: the layer rules taken over from `hyprland.lua` were kept but could
  not be seen.
- **Hyprland plugins** (MLG-144, Hyprland configuration → Hyprland plugins,
  advanced): `hyprpm` repositories and plugins, on/off switch, loaded state,
  update and add a repository in a terminal, `hyprpm reload` added to
  startup when missing.
- **Permissions** (MLG-144, Hyprland configuration → Permissions, advanced):
  `ecosystem.enforce_permissions` with its `hl.permission` rules, the
  recommended ones (grim, the portal, hyprdesk, hyprpm) in one click, and a
  warning when enforcement would block every screen capture.
- `hl.gesture`, `hl.device` and `hl.permission` in `hyprland.lua` are taken
  over like options and rules; a gesture whose action is a Lua function stays
  there, and the page names its lines.

### Changed

- **App theming becomes Theme modules** (MLG-253): the Settings menu entry,
  the page and its texts now name what each card is, a module of the theme
  engine (`hyprdesk-theme-engine`) that carries the theme to an
  application. `hyprdesk settings theme-modules` opens the page; the old names
  still work.
- **Advanced settings reorganised and marked everywhere** (MLG-212). The *Effects*
  package becomes Animations → Desktop (desktop transitions, wallpaper
  crossfade; `hyprdesk settings effets` still leads there), Theme → Effects
  becomes Theme → Transparency, so only Animations → Effects keeps the name.
  Curves, Desktop, Transparency, window Groups, Environment, Hyprland plugins,
  Permissions and Devices are advanced tabs. Raw Hyprland options on a basic
  page (cursor, gestures) only show with advanced settings, in a cyan frame;
  the cyan dot also marks tabs and packages in the narrow drawer.
- Mouse page: the “No acceleration” warning pointed to an Advanced tab that
  no longer exists.
- **Advanced settings visible from the menu** (MLG-212): a cyan flask
  replaces the cyan dots; every package that holds advanced settings shows
  the flask and how many (advanced tabs and framed sections) while advanced
  settings are on; the “Advanced” badge carries it too.
- **More settings moved to advanced** (MLG-212): Desktop → Forced modes and
  Dependencies, Performance → hyprdesk engine, AI → Other AI services; fine
  effect settings (rounding shape, dimming strength, blur variant, size,
  passes, vibrancy, noise, shadow and glow range and falloff, wobble
  intensity); window border details (gaps between workspaces, ungrouped
  colours, resize on border, grab area, cursor on border, shadow colour);
  file index exclusions, file types and safety rescan; per-channel gamma,
  calibration file and reference image (Screen colours); adding a
  third-party plugin; each bar module's colour.

- **The theme engine holds the truth** (MLG-231 to MLG-235). The active pack
  and its variant are the reference; the `theme.*` settings mirror them.
  Picking or tweaking a theme in hyprdesk (Settings, wizard, `hyprdesk
  config set theme.*`) sets the matching engine pack, or a `perso` user pack;
  a theme set outside hyprdesk (`hyprdesk-theme-engine use`, LYRA) is copied
  back and every surface follows. The palette is published on every theme
  change, app themes (kitty, GTK, Thunar, Qt) use the active pack,
  Settings → Theme lists the engine packs (installed ones included), and
  `theme.preset` takes a pack name or id.
- **GTK apps follow the theme live, Brave and Firefox included** (MLG-237,
  MLG-248): the GTK target installs your base GTK theme recoloured to the
  pack (`~/.local/share/themes/hyprdesk-<pack>`) and selects it; open GTK 3
  apps reload it at once. Compiled themes such as Dracula-Pro were barely
  affected by redefined named colours. Unchecking GTK or uninstalling puts
  the base theme back; `--restore` also restores `gtk-theme`.
- **Qt colour scheme under a stable name** (MLG-247): `qt6ct/colors/hyprdesk.conf`,
  pick it once in qt6ct; the old per-pack files are removed.
- **Status colours follow the theme**: warning, success and danger (and the
  bar's warning and critical defaults) come from the active pack, readable
  on light themes too (they were fixed colours, 1.5:1 on *Clair*).
- `HYPRDESK_*` theme variables now reach launched applications (they are
  started by Hyprland, not by hyprdesk) and follow theme changes.
- The default theme is exactly the *Ardoise* pack: menus opacity 0.90
  (was 0.94).

### Removed

- **Thunar app theme** (MLG-251): the Thunar card in Settings → App
  theming is gone. The GTK 3 and 4 card already recolours the base GTK
  theme that Thunar follows, so the Thunar-only stylesheet only competed
  with it. The `@import` it left at the top of `gtk-3.0/gtk.css` and
  `hyprdesk-thunar.css` are removed on the next theme pass; `thunar` in
  `app_themes` is still accepted and ignored.

### Fixed

- **State colours on light themes** (MLG-250): success, warning, danger and
  secondary text no longer come out almost black on a light background
  (Clair: `#00821d`, `#a55f00`, `#d72730`, `#636877`). The contrast search
  now moves away from the background and stops at the closest readable
  shade, keeping hue and colour; dark themes are unchanged.
- **Bundled themes follow the theme engine in full** (MLG-254). Clair now
  sets GTK, Brave and Firefox to light mode instead of dark (the pack had no
  `default_variant`; a pack that declares none now takes it from its
  background). Picking a theme in Settings applies everything the pack
  declares (fonts, icons, cursors, sounds, its own targets), a pack with a
  different light or dark version offers it under its tile, and the seven
  packs declare complete metadata. `hyprdesk-theme-engine use` no longer
  copies a bundled pack to your folder; an unchanged copy left by an earlier
  version is ignored, so it no longer hides fixes or shows as “yours”.
- **Install, uninstall and restore with the theme engine** (MLG-230,
  MLG-243 to MLG-246):
  - `hyprdesk-theme-engine` is installed with the other dedicated binaries
    (from source in `~/.local/bin`, in `/usr/bin` by the packages), removed
    by the uninstaller and listed by `hyprdesk doctor`.
  - Uninstalling removes what the theme engine set (GTK 3 and 4 blocks and
    imports, kitty include, Thunar, Qt colours, Hyprland fragments) through
    the new `hyprdesk app-theme remove [--dry-run]`, keeping your own rules;
    GTK apps no longer keep hyprdesk's colours after an uninstall.
  - `--restore` also puts back `gtk-4.0/gtk.css`, Qt colour schemes and the
    GNOME settings the engine sets (colour scheme, accent, font, icons,
    cursor, sounds); an older original state gets them recorded at the next
    install, marked as late.
  - App themes again pass effective options to the engine (`~/` expanded,
    defaults applied): the kitty.conf include is set by default again, and
    an emptied reload command means none.
- **Theme engine** (MLG-221 to MLG-229):
  - `hyprdesk-theme-engine watch` no longer re-applies the theme in a loop
    (it woke on its own state files: about 250 reloads a second); it follows
    every user pack, starts without an active theme, and a second instance
    applies once and exits instead of taking over the socket.
  - The GTK reload sets `color-scheme` and `accent-color` with one
    `gsettings` call each; the accent becomes the nearest GNOME named
    colour (it was always failing).
  - The daemon's file options (`kitty.file`, `kitty.conf`, `thunar.file`,
    `thunar.conf`) and reload commands are honoured again, and a pack's
    declared reload runs for its own targets.
  - Packs can no longer run commands: Hyprland option values must fit on one
    line, variant options go through the allow-list, and rendered
    `hyprland`, `hyprlock` and `kitty` templates are checked line by line;
    generic outputs refuse autostart, services, scripts and launchers.
    Pack options now reach the persistent fragment; `--mode hot` no longer
    writes it.
  - Failed settings roll back to their own previous value, together with the
    files of the same target.
  - Symlinked dotfiles are written through instead of being replaced, and a
    symlinked `~/.config` no longer blocks every write.
  - Archive headers and the decompressed stream are bounded (a crafted
    `.hyprtheme` could ask for gigabytes).
  - `hyprdesk-theme-client` follows `palette.json` without polling.
  - Atomic writes use a per-process temporary file and reach the disk; the
    palette revision is computed under a lock.

## [0.1.9] - 2026-11-21

Safe to try and easy to undo: original state restored in one command, the
whole setup exported, every component back to its defaults, shortcut
conflicts asked instead of guessed, and a lock screen that survives hyprdesk
restarts (MLG-202 to MLG-210).

### Added

- **Back to exactly how it was before hyprdesk.** Before changing anything,
  `install.sh` saves the original state once in
  `~/.local/state/hyprdesk/origine/`: the user files it may touch
  (`~/.config/hypr`, kitty, GTK, default applications, user services), the
  system files (login screen, PAM, keyboard, polkit, GPU) and the packages
  already installed. `./scripts/uninstall.sh --restore` puts all of it back;
  whatever appeared since is moved to `~/hyprdesk-avant-restauration-<date>/`,
  never deleted, and packages installed for hyprdesk are offered for removal
  (`--remove-packages` skips the question). `--dry-run` shows the plan.
- **Shortcut conflicts asked, not guessed.** When a hyprdesk shortcut
  (`SUPER + D`…) is already bound in the Hyprland configuration, a window
  asks for each one: take it for hyprdesk, keep the existing binding (the
  hyprdesk one then only works with the desktop shown), or capture another
  combination. Answers are remembered; a new conflict, after an update or
  because another tool took the combination, is asked again. Installing or
  resetting the shortcuts clears the answers.
- **Setup wizard: backup and going back.** The wizard says when the
  configuration from before hyprdesk was saved, and **Undo the wizard**
  restores the configuration from before it was opened (also in History).
- **Guided tour, block by block.** The first time Settings opens, a tour
  presents each major theme in a few paragraphs while the drawer opens on
  it. Run it again from the **Guided tour** button or with `hyprdesk tour`.
- **Graphics card: one button to apply.** Settings → Performance → Graphics
  card now applies a new choice the right way: restart hyprdesk (a few
  seconds, windows stay open) or log out and back in when Hyprland's card
  changes, after a confirmation.
- **The export carries the whole hyprdesk and Hyprland setup** (MLG-203).
  `hyprdesk export` and Settings → Sharing now include `hyprland.lua`, every
  local file it `require`s and the scripts those files reference. They also
  include My themes, screen calibrations, icon positions and desktop modes,
  and every image the settings point to (icons, lock image, SmartUI icons).
  - On import, the Hyprland files are checked by Hyprland and count as code
    needing consent. `monitors.lua` stays opt-in (`--screens`), and home-folder
    paths are rewritten for the new machine.
  - The theme-only export adds the font, icon theme, app theming and lock
    image.

- **Default configuration for each component** (MLG-202). Every Settings
  page that keeps something in hyprdesk has a **Defaults…** button. On the
  command line, `hyprdesk config reset <component>|all [--yes]` previews the
  reset without `--yes`. A reset does three things:
  - settings go back to the starting desktop;
  - the Hyprland files the component holds are rewritten: `binds.lua`,
    `inputs.lua` (keyboard layout kept), `monitors.lua` and `autostart.lua`;
  - remembered state is forgotten.

  The full reset also clears kept notifications and sets custom themes and
  widgets aside. The reset no longer replaces `hyprdesk.lua`.

### Changed

- **Dedicated binaries for authentication.** The lock screen
  (`hyprdesk-lock`), the login screen (`hyprdesk-greeter`) and the polkit
  agent (`hyprdesk-polkit`) are now separate executables installed next to
  `hyprdesk`. Each one only links its own code: no daemon, no Lua, no file
  index (about 27–32 MB stripped instead of 69 MB). PAM and fprintd code
  lives in the `hyprdesk-auth` crate and translations in `hyprdesk-i18n`,
  neither of which depends on iced or Lua. `hyprdesk lock`,
  `hyprdesk greeter` and `hyprdesk polkit-ui` keep working: they hand over
  to the dedicated binary when it is installed, and run in-process
  otherwise. hypridle, the lid action, the polkit component and the greetd
  configuration launch the dedicated binaries directly; the greeter binary
  must pass the same root-ownership check as `hyprdesk`.

- **README rewritten as a short overview** (MLG-210). A new description,
  the major features up front, then installation and a quick start. Every
  detail moved to a user guide, [docs/GUIDE.md](docs/GUIDE.md) and
  [docs/GUIDE.fr.md](docs/GUIDE.fr.md).
- **The Panorama no longer shows its layout bar by default** (MLG-209). The
  1 | 1×2 | 1×3 | 2×2 | 3×3 | ✦ selector and the hide button are now off
  unless *Show strip screen controls* is on in the Panorama settings
  (`panorama.design.controls`). Split layouts now honour that setting too;
  before, they always showed the selector in the last zone's header.

### Fixed

- **Lock screen killed when hyprdesk restarts.** Started by hypridle, the
  lock screen lived in `hyprdesk.service`'s cgroup: an update or a restart of
  the service killed it, leaving Hyprland locked with no way to unlock (seen
  on wake-up). It now moves into its own systemd scope
  (`hyprdesk-lock-<pid>.scope`).
- **Lock screen waiting forever after a refused lock.** When Hyprland
  refused the lock (`ext_session_lock_v1.finished`), `hyprdesk lock` kept
  running without locking and held its instance lock, so the session could
  never be locked again. The event is now handled (vendored `sessionlockev`)
  and the process exits.

## [0.1.8] - 2026-11-21

Composable Panorama, `binds.lua` managed by hyprdesk, fingerprints from
Settings, and shortcut and screenshot fixes (MLG-160 to MLG-207).

### Changed

- **App theming on by default** (MLG-207). Every supported application
  (kitty, Thunar) takes hyprdesk's theme from the start; unchecking them all
  in Settings → App theming (`app_themes = {}`) is kept as “none”.
- **Default configuration: screenshots, SUPER + drag, 5 workspaces**
  (MLG-204). A new “Screenshots” essential binds Print (area),
  SUPER + Print (screen) and ALT + Print (window) to `hyprdesk capture`,
  wherever hyprland.lua has no screenshot binding of its own (hyprshot,
  grimblast or `hyprdesk capture`). With the desktop shown, moving and
  resizing windows with SUPER + mouse works again: the submap no longer
  suspends the hyprland.lua binding, hyprdesk binds it there too (same for
  the other essentials that make sense on the desktop). The starting desktop
  keeps 5 permanent workspaces.
- **`hyprdesk.lua` optional, sample fully commented** (MLG-199). A first
  installation writes the starting desktop (icons, widgets, bar) to
  `settings.lua`, adjustable in Settings, and a `hyprdesk.lua` with comments
  only. `hyprdesk.lua` is no longer recreated once `settings.lua` exists, and
  the configuration loads without it. `config reset` puts the starting
  desktop back instead of emptying the settings.
- **`binds.lua` managed by hyprdesk** (MLG-198). It is regenerated from what
  it really defines (variables replaced by their value, loops unrolled, one
  binding per line; section comments, commented-out code and disabled
  bindings kept; a binding whose action is a Lua function is kept as
  written). A hand-written file is copied once, then taken over at startup;
  Hyprland checks every write and everything is put back on a new error.
  `hyprdesk binds generate [--write]` previews or applies it.
- **Settings: English identifiers, consistent listing** (MLG-193). The
  bundled widgets are renamed `network`, `battery`, `keyboard`, `player`,
  `updates`, `nightlight`, `removable` and `voice` (were `reseau`,
  `batterie`, `clavier`, `lecteur`, `majs`, `nuit`, `supports`, `voix`);
  values `apps_style = sheet | spotlight`, `bar.style = continuity |
  convex`, `workspace_selector = thumbnails | icons`, `perf.profile =
  balanced | quality`; key `panorama.stream_mood` (was
  `flux_ambiance`). The old names are still read everywhere (hyprdesk.lua,
  settings.lua, replacement files `<old>.lua`, `hyprdesk config`) and
  rewritten on the next save. `hyprdesk config list` now shows booleans as
  `on | off`, describes every key (colours, effects, layouts, widgets,
  packages…), prints `—` for any unset value and lists each key once.

### Added

- **Fingerprints from Settings.** Settings → Lock enrolls and deletes your
  fingerprints with fprintd, without leaving hyprdesk.
- **Panorama: profiles for the shortcuts block** (MLG-172). The shortcuts
  block opens with a selector of four coloured icons — Video, Music, Remote,
  Settings (`panorama.design.shortcut_profile = video | audio | remote |
  system`). Video and Music bring their own composition: the menu on the
  left, the player at 16:9 over the full height (720p on a 2560×720 strip),
  then a playlist column of the services (video sources, or the new
  `music_sources`: Spotify, Deezer, YouTube Music, Qobuz, Radio France).
  Their keys are built in (±10 s, play, fullscreen, volume, mute, next;
  previous/next, output, microphone); Remote is a directional pad whose
  arrows, OK and Back go to the active window (`hyprdesk key <key>
  [mods]`); Settings keeps the personal shortcuts and composition.
  `hyprdesk panorama icons music` has SmartUI draw the music services.
- **Panorama background image: Browse…** opens the file chooser (portal).
- **Panorama: composable pages** (MLG-172). After the default view, the
  carousel holds pages, each with its own composition (`pages = { { name =
  "System", tiles = { … } } }`); by default a System page with six metric
  graphs. Settings → Panorama → Pages adds, renames, orders and removes
  pages; Compose edits any of them in the Composition tab. New tiles:
  `metric:<cpu|ram|disk|load|uptime|cpu_temp|gpu_temp>[:gauges|cards]`
  (one metric per tile) and `playlist`. Old widget-name pages still load.
  The default layout is now the composition.
- **Panorama metrics: colours, smooth curves, NVIDIA** (MLG-172). Each
  metric has its own colour (CPU cyan, RAM violet, GPU green…) in graphs
  and gauges; curves are smoothed (Catmull-Rom), with a soft glow and a dot
  on the latest value; they scroll continuously (30 fps while graphs are on
  screen) instead of jumping every second, and slide out on the left. NVIDIA cards (proprietary driver, absent from hwmon)
  are read through `nvidia-smi`: new `gpu` (load) and `vram` metrics, and
  `gpu_temp` falls back to it. The System page shows eight graphs.
- **LYRA voice** (MLG-172). A microphone button in the Panorama (next to
  the profiles) turns it on: hyprdesk listens for the word “Lyra” (Vosk,
  small French and English models, offline), sends the request to LYRA —
  its drawer opens — and reads the answer aloud with Piper (local neural
  voices, French siwis and English lessac), in the language of the request;
  listening pauses while LYRA speaks. Commands are approved on their own in
  voice mode; only dangerous ones (high risk) are asked aloud, and
  “yes”/“no” answers. Settings → Panorama → LYRA voice: on/off, the
  microphone (PipeWire, `panorama.voice_mic`), a voice test. Everything installs on first use in
  `~/.local/share/hyprdesk/voice` (~350 MB, no root): `hyprdesk voice setup
  | say [--en] <text> | status`; `panorama.voice` (on/off), `hyprdesk
  panorama voice on|off|toggle|ask <fr|en> <text>`.
- **Webradio “voice stream” bar, task manager, LYRA halo** (MLG-172).
  Radios (favourites, Radio Browser results, stream addresses) now play in
  mpv without a window; the player zone shows a “voice stream” bar — the
  sound scrolls in mirrored bars over a background that breathes with the
  bass, mids and highs (read from the PipeWire output monitor); three moods,
  Aurora, Sunset, Ocean (`panorama.flux_ambiance`). Play/Pause and Close
  drive mpv. Tapping a metric tile opens a task manager over the page:
  running programs sorted by CPU, memory, GPU, VRAM (`nvidia-smi pmon`) or
  disk, with “End” (second tap confirms, own programs only). LYRA voice:
  a dedicated wake detector for “Lyra”, automatic gain for distant
  microphones, the last heard sentence shown on the microphone button, and
  a conversation halo around the screens while LYRA listens, thinks or
  speaks (`panorama.voice_halo` screens | panorama | off,
  `panorama.voice_halo_color` lyra | accent). LYRA's context now covers
  every Panorama setting and command.
- **Panorama: Remote profile removed** (MLG-172). The shortcuts block keeps
  Video, Music and Settings; a configuration still on `remote` opens the
  Video profile. In a vertical strip the player is 16:9 across the width
  and the playlist takes the remaining height.
- **Panorama zone on an ordinary screen** (MLG-172). Settings → Screens →
  a screen → “Set a Panorama zone”: horizontal (top, bottom) or vertical
  (left, right) strip, 10 to 50 % of the screen. The Panorama sits in that
  strip with an exclusive zone, so windows — maximised ones too — stop
  before it, as on a second screen; the screen keeps its bar and desktop
  (`panorama.zone = { screen, side, size }`, CLI `panorama.zone
  DP-2:bottom:0.25 | none`). The task manager header is fixed, on a band,
  with the sorted column marked; rows alternate.
- **Panorama: no dead ends** (MLG-172). Page changes slide in from the
  side of the gesture; when a video or a radio plays out of sight (another
  page, the Settings profile), a “now playing” pill (title, ⏯, ✕) stays at
  the bottom; the Remote profile keeps the player zone and its keys go to
  the player; the task manager shows the metric on a third and the list on
  two thirds, and tapping the metric (or ✕) goes back
  (`hyprdesk panorama tasks <metric>|close`). A composition without a
  shortcuts block (Settings profile) shows a compact profile bar, so the
  other profiles stay one tap away; a radio playing when hyprdesk restarts
  (update) resumes on its own.
- **Panorama sources configured in Settings, only usable platforms
  shown** (MLG-172). Settings → Panorama → Sources edits the three lists
  (Video, Music, Webradio): add, order, remove, icons, default list. The
  Panorama only shows platforms that need no account and those you are
  signed in to — read from the browser profile (session cookie names,
  never values; Netflix, Spotify, Deezer, Prime Video, Max, Canal+…);
  platforms whose sign-in cannot be read stay visible. Each source can be
  forced (`show = "on" | "off"`), and “Sign in” opens it in the browser.
- **Playing a new media stops the previous one**: every MPRIS player still
  playing is paused before a Panorama source starts.
- **Panorama Music: Playlist and Webradio tabs, music on request through
  LYRA** (MLG-172). The Music column has two tabs: the music services, and
  Webradio — favourite radios (FIP, France Inter, franceinfo, France
  Culture, France Musique, Nova, TSF Jazz by default, ★ to keep a station)
  and the latest search in the free Radio Browser directory, or a web
  service opened in the player (Radio Garden, radio.net, TuneIn; Settings →
  Panorama, `panorama.webradio`, `panorama.radios`). LYRA plays on request:
  `hyprdesk panorama music <search>` opens the results page of the active
  platform, `hyprdesk panorama radio <name or genre>` plays the first
  matching station, `hyprdesk panorama open <url> [name]` opens an
  address. The profile buttons show their name below on hover.
- **Panorama: missing source icons are drawn automatically** (MLG-172).
  A video or music source without an icon gets one from SmartUI in the
  background (once per session and source), shown as soon as it is ready.
- **Panorama player: one source at a time, framing and memory per source**
  (MLG-172). Opening a source replaces the previous one, even while it is
  still opening (its window is closed when it shows up); tapping the playing
  source again does not relaunch it; a player window left by a previous
  hyprdesk is taken back or closed. Frame (services column) zooms and moves
  the window behind the player zone so only the video shows — the strip
  hides the rest — remembered per source (`zoom`, `dx`, `dy`). When a
  source starts playing, its video goes fullscreen inside the player zone
  on its own: hyprdesk finds the video (the region that moves between
  three captures of the window), then tries a double-click on it, the F
  key, and the usual places of the fullscreen button, checks each try, and
  remembers what worked for the source (`fs`); pages without a video
  (music) are left alone. `hyprdesk panorama fullscreen` does it on
  demand. The Fullscreen key goes to the player window. The Play key turns into Pause while
  playing; the page dots sit at the bottom centre, translucent without a
  recent touch.
- **Screens split into zones** (MLG-172). Wayland cannot cut one output into
  several logical monitors, so hyprdesk does it with a Hyprland Lua layout
  (`lua:hyprdesk-zones-…`): Settings → Screens → Screen → Zones offers 1,
  1×2, 1×3, 2×2 and 3×3, with zone 1 at 1/2 or 1/3 of the long side in 1×2
  and 1×3, and draws the split screen. Each window keeps its zone (the one
  under the mouse when it opens) and is tiled there; maximizing or going
  fullscreen (shortcut or the app itself) only covers its zone — the app
  believes it is fullscreen (client-only fullscreen state). SUPER + CTRL +
  SHIFT + arrow sends the window to the neighbouring zone. Saved as
  `hd.config({ screen_zones = { ["DP-2"] = "1x2:1/3" } })`, written to
  `layouts.lua` and applied live. The Panorama gets the same splits
  (`layout = "1x2" | "1x3" | "2x2" | "3x3"`, `first = "1/2" | "1/3"`, up to
  nine zones), and its Video zone keeps the browser window in its frame when
  it goes fullscreen.
- **Panorama: every layout keeps its own settings, gestures, SmartUI icons**
  (MLG-172). Each split (1×2, 1×3, 2×2, 3×3) keeps its zone widgets and
  zone-1 share (`zones = { ["2x2"] = { panes = {…} } }`, CLI
  `panorama.zones.<layout>.panes|first`); Settings → Panorama → Pages
  configures any layout without activating it. The composed view (split or
  free composition) is the first entry of a carousel followed by the pages:
  swipe sideways between them; swipe up opens a layout picker (one tile per
  layout with its diagram), swipe down hides the Panorama. Video sources are
  square tiles with an icon (initial until one exists); `hyprdesk panorama
  icons [sources|shortcuts|all] [--force]` — or the Settings button — has
  SmartUI (LYRA by default) draw the source and shortcut icons and writes
  them to the config. Sources and touch shortcuts can be reordered;
  `panorama.sources` is a CLI key; LYRA's context lists every Panorama key
  and command, so a plain request is enough.
- **Render card for Hyprland and hyprdesk** (MLG-171, Settings → Performance →
  Graphics card). Hyprland draws every frame on one card; when the screens
  are plugged into another one, every frame is copied across (an iGPU at
  full load for two 1440p 144 Hz screens on the discrete card). The tab
  lists the cards (driver, connected screens, the one rendering now, read
  from Hyprland's log), warns when the screens are on another card, and
  sets `hyprland_gpu` (PCI address): `env.lua` finds the card by that
  address at every Hyprland start (`cardN` numbers change, `by-path` names
  contain the `:` separator) and puts it first in `AQ_DRM_DEVICES`, the
  others after it; a missing card (vfio) falls back to the others. hyprdesk
  gets a new default, **Like Hyprland**: it renders on the same card
  (`HYPRDESK_WGPU_PCI`, adapter picked by PCI id in the vendored
  iced_wgpu), so its surfaces are never copied either. Also `hyprdesk
  config set hyprland_gpu <0000:01:00.0|auto>` and `gpu hyprland`.
- **Composable Panorama.** Configurable forest, telemetry, studio and applications
  compositions: freely positioned panes, background images, colors, fonts,
  transparent cards, analog/flip clocks, real gauges and history graphs,
  calendar, vinyl player and editable touch shortcuts. Settings, Lua and
  `panorama.design.*` CLI keys share validation and persistence; see
  [Panorama configuration](docs/PANORAMA.md).
- **Cinematic Panorama.** A theme-colored surface with a perspective floor,
  projected 3D crystal and orbiting lights, glass artwork and cards, magnetic
  controls, spring page transitions and swipe snap-back. Local animation stops
  when idle; `transition = "none"` disables motion. Isolated preview scenes
  cover media, system, clock, split layout, video sources and reduced motion.
- **Panorama for strip screens** (MLG-164). A very wide screen (aspect
  ratio of 2.5:1 or more, landscape or portrait: 2560×720, 1920×480,
  1280×400…), touch or not, gets a full-screen Panorama: pages you swipe
  with a finger or the mouse (media player over MPRIS, system, clock), page
  dots, and an idle clock after `sleep_minutes` without playback or touch.
  No screen model is hard-coded: hyprdesk offers the role once when such a
  screen shows up, ties the touch device to it (screen maker in the device
  name, a single candidate, or the screen where “Yes” is tapped) through
  `inputs.lua`, and remembers a refusal by EDID id, not by port. The
  Panorama surface never takes keyboard focus, the bar leaves that screen,
  and it can be tucked away behind a small handle to use the screen for
  windows. **Settings → Panorama** (in Bar and launcher), `hd.config({
  panorama = { screens, pages, declined, sleep_minutes } })`,
  `hyprdesk config set panorama.*` and `hyprdesk panorama
  [toggle|show|hide|page <n|id>|detect]`. A **preview** shows the Panorama
  in a floating window with the live player and system, to try it without
  a strip screen: Settings → Panorama → Preview (2560×720, 1920×480,
  1280×400, 720×2560 portrait) or `hyprdesk panorama preview [WxH]`; the
  window can be resized and the layout follows. **Split screen**: one page
  at a time, or the screen split into 2 or 3 zones (1 | 2 | 3 buttons on
  the screen, `layout = "split2"`), each zone with its own widget chosen
  with ◀ ▶ (media, system, clock, video). The new **Video** widget opens a
  service (Free TV, Netflix, Disney+, HBO Max, Canal+, Prime Video,
  YouTube; list editable in Settings → Panorama) in a Chromium browser app
  window with the usual profile, then floats, pins and places it exactly
  in its zone, borderless; the Panorama surface leaves a hole there
  (picture and input). Also in the preview window. `hyprdesk panorama
  layout <single|split2|split3>`, `hyprdesk panorama video <n|name|close>`,
  `hyprdesk config set panorama.layout|panes|browser`.
- **GPU switch in the bar** (MLG-162). On a passthrough machine, the new
  `gpu` widget shows the NVIDIA GPU reserved for VMs (VFIO, VM when a VM
  holds it, NVIDIA) and switches it live between vfio-pci and the nvidia
  driver (CUDA, NVENC, containers), without rebooting. Every switch asks
  whether it is for this session only or also for the next boots; a boot
  choice is kept in `/etc/hyprdesk/gpu-boot` and applied early by
  `hyprdesk-gpu.service`, the kernel command line is never edited. Two
  nvidia modes: compute only (nvidia_drm stays unloaded, so going back to
  vfio-pci works live) and display (DISPLAY in the bar: nvidia_drm is
  loaded and the screens plugged into the card light up, Hyprland picks
  them up live). In display mode Hyprland holds the card, so the menu only
  offers to change the driver for the next boot. nvidia is released with
  rmmod. Also `hyprdesk gpu [status | nvidia | display | vfio | toggle]
  [--boot | --next-boot]` (root part through pkexec) and `hd.gpus()` for
  plugins. Hidden without passthrough; added once to the bar.
- **Update progress in the bar** (MLG-161). While an update runs, the
  updates widget shows its progress instead of “…”: “42 %” in compact mode,
  a thin gauge and the percentage in detailed mode (option `detaille`,
  Settings → Plugins → Updates → Configure); the tooltip and the menu give
  the source, the phase (downloading, checking, installing, finishing) and
  the package in progress. `hyprdesk updates --upgrade` follows the package
  managers' output as it runs (pacman and yay / paru, apt, dnf, zypper,
  flatpak); the progress never goes backwards. Plugins can draw the same
  gauge by returning `progress` (0 to 1) from `render`.
- **One password per update** (MLG-160). An optional polkit rule
  (`/etc/polkit-1/rules.d/50-hyprdesk-updates.rules`) keeps the pkexec
  authorisation of package managers (pacman, apt-get, dnf, zypper) for
  5 minutes for the same process: the steps of one update, or yay / paru
  calling pkexec several times, ask for the password once. Any other
  command still asks; the password is kept nowhere. Off by default; switch
  in Settings → Plugins → Updates → Configure, in the widget menu, or
  `hyprdesk updates --polkit on|off`.

### Fixed

- **One screenshot at a time** (MLG-207). Pressing a capture shortcut again
  while an area is being selected (or the screen is frozen) no longer stacks
  a second capture on top: the extra press is ignored. The next capture is
  possible as soon as the selection ends, without waiting for the
  notification.
- **Shortcuts no longer written twice** (MLG-206). When the original lines of
  `binds.lua` (clipboard script, power menu, hyprshot…) were switched back
  on, they were replaced again by their hyprdesk equivalent, already
  written: SUPER + V, SUPER + W, SUPER + SHIFT + Q and SUPER + Print ended up
  twice and ran twice (a menu opened and closed at once). The original is now
  only switched off when its hyprdesk equivalent is there, and
  `hyprdesk binds sync` (run at startup) removes a hyprdesk shortcut written
  twice.
- **Conflict with a shortcut set at runtime** (MLG-206). A shortcut bound
  in Hyprland but written in no file was reported as coming from
  `hyprland.lua`. `hyprdesk keys` and Settings → Shortcuts now say it is
  found in neither `hyprland.lua` nor `binds.lua`, and that `hyprctl reload`
  removes it.

## [0.1.7] - 2026-11-18

Lock screen fix release (MLG-159).

### Fixed

- **The lock screen fits a Panorama strip** (MLG-164). On a short or very
  wide screen (2560×720, 1920×480…), the lock screen's column (clock, user,
  password) overflowed; it now lays out in a row — clock on the left, user
  and password on the right — with a smaller avatar and drift.
- **Identify markers leave with Settings** (MLG-147). Closing Settings left
  the Screens → Identify markers on every screen until their two-minute
  timeout; they are now removed with it.
- **The lock screen accepts the right password again** (MLG-159). Waking
  from sleep, the lock screen refused the correct password. Without
  `/etc/pam.d/hyprdesk-lock` (build from source: only the package installs
  it), hyprdesk fell back on the `hyprlock` PAM service, whose Arch file only
  declares `auth include login`. Since MLG-153, `pam_acct_mgmt` runs after
  authentication: with no account phase, Linux-PAM takes the one of `other`
  (`pam_deny`), hence a systematic refusal. hyprdesk now falls back on
  `hyprlock` only when its file declares an account phase (`account`,
  `-account`, `@include`), otherwise on `login`; `install.sh --from-source`
  installs `/etc/pam.d/hyprdesk-lock` like the package, never overwriting it.

## [0.1.6] - 2026-11-17

Performance and robustness release (MLG-126, MLG-156 to MLG-158).

### Added

- **The file index starts with hyprdesk** (MLG-157). New setting
  `index.autostart` (on by default; Settings → Index): the `:f` index daemon
  is launched a few seconds after the session opens, at low CPU and I/O
  priority, instead of on the first search. Off: started on the first `:f`,
  as before.

### Fixed

- **"The index daemon is not responding" on the first `:f`** (MLG-157). The
  daemon loaded its snapshot (hundreds of MB in memory) before opening its
  socket, and the launcher gave up after 3 s under memory pressure although
  the daemon went on starting. The socket now opens first, the snapshot loads
  in the background (also after the idle unload), and the launcher shows
  "Loading the index…" and asks again on its own. A single daemon per session
  (lock file), launches serialised, and its exit is reaped: no more zombie
  `hyprdesk` process.

- **Drawers open at once** (MLG-156). Opening the LYRA or Settings drawer
  could freeze the desktop for up to 4 s: iced re-read every system font for
  each new surface (its SVG cache is per renderer). The SVG font database is
  now shared by the whole process and loaded only for an SVG that contains
  text; icons no longer need it. Local copies `vendor/iced_wgpu` and
  `vendor/iced_tiny_skia`, checked by `scripts/verifier-vendor.sh`.

- **Tray icons no longer cost a fifth of a CPU core** (MLG-126). An
  application publishing only a 1024 × 1024 icon (ZCode, Electron) turned
  into four million D-Bus values, cloned and converted every 2 s. The
  StatusNotifierItem properties are now decoded straight into typed fields;
  a property of an unexpected type is read on its own and only it is
  ignored.

- **A replugged screen comes back to its workspace** (MLG-158). A dedicated
  screen (say HDMI-A-2 → workspace 6) unplugged then plugged back landed on
  a new workspace 11: Hyprland picks a workspace for an arriving screen
  before hyprdesk puts back its default rule, and takes the first free
  number not bound to another screen (7 to 10 being bound to the primary).
  After a screen is plugged in during the session, hyprdesk now brings it
  back to its default workspace; the windows of the stray workspace follow,
  and focus returns to the window that had it.

## [0.1.5] - 2026-11-16

Security hardening release (MLG-150 to MLG-155).

### Security

- **Imported archives never run their Lua unchecked** (MLG-150). **Check**
  (`--dry-run`) only compiles the archive's Lua; the import reads its
  settings in a sandbox (no files, no commands, no loading outside the
  archive, memory capped). A theme carries no code. A full setup whose
  `hyprdesk.lua` or plugins would run with your rights needs an explicit
  consent (toggle in **Sharing**, `--trust-code`). AI services declared by an
  archive are ignored. Links and special files are refused.
- **Third-party plugins are reviewed before installation** (MLG-154): they
  land in a quarantine outside the plugin folders; a review card shows the
  source, the commit, the SHA-256 and the start of the code. Git sources must
  be `https://` or ssh; `#<commit>` pins a revision.
- **Verifiable releases** (MLG-151): `SHA256SUMS`, its keyless cosign
  signature, a CycloneDX SBOM and a build provenance attestation are
  published with each release; `install.sh` installs the repository's version
  and checks checksum (and signature with cosign) before any `sudo`. CI
  actions pinned by SHA, read-only token by default, release gated on the
  checks, `cargo deny` and Dependabot. `update.sh` no longer sources remote
  code; rustup is checksum-verified; LYRA and myMFA are pinned by commit.
- **Nothing user-writable runs as root** (MLG-152): root steps and `pkexec`
  only run `/usr/bin/hyprdesk` or a root-owned `/usr/local/bin/hyprdesk`.
- **Lock and login** (MLG-153): fingerprint unlock is off by default and
  labelled "instead of the password" (through a `hyprdesk-fingerprint` PAM
  service when present, otherwise followed by the PAM account phase, and
  logged); PAM account phase after the password, growing delay after three
  failures; `/etc/pam.d/hyprdesk-lock` shipped by the packages; idle locking
  on by default (5 min); the lid only suspends once the lock holds; no `/tmp`
  fallback; passwords zeroized in memory; safer greeter restore and atomic
  writes of `/etc/pam.d/greetd` and `config.toml`.
- **polkit agent in its own process** (MLG-153): `hyprdesk polkit-ui`,
  without Lua, supervised by the daemon; the request details (command,
  program) can be unfolded and only polkit itself may call the agent.
- **Sensitive data** (MLG-154, MLG-155): the 2FA QR capture is decoded in
  memory (no file); clipboard history is off by default, text only, 100
  items, with a **Clear** button; SmartUI automatic icons are opt-in and name
  their AI provider; plain `http://` AI endpoints only towards localhost; a
  failed update opens a window with **Ask LYRA** instead of reaching LYRA on
  its own, with the log framed as untrusted data and credentials masked; AUR
  packages are no longer built in one click without review (`yay -Sua`).
- **Private runtime files**: state files, sockets and the Wi-Fi key file live
  in a checked private runtime folder (never a shared `/tmp`); the file index
  is stored 0600 in a 0700 folder and its daemon reads requests bounded.
- **Machine policy**: `/etc/hyprdesk/policy.toml` (root-owned) can forbid
  fingerprint unlock, third-party plugins, removable-media indexing and
  clipboard history, and enforce a maximum idle-lock delay.

### Added

- Lua API: `hd.runtime_dir`, `hd.write_private(path, data)`.
- `SECURITY.md`: response times, release verification, trust model.

## [0.1.4] - 2026-11-16

### Added

- **Screens: drag to place** (MLG-147): screens move with the mouse on the
  Settings → Screens plan, snapping to the edges and centres of their
  neighbours (Shift: no snapping), with arrow buttons for a pixel-exact
  adjustment (Shift: 10 px). Overlapping positions are refused.
- **Identify shows alignment guides** (MLG-147): each screen gets a band on
  every edge it shares with a neighbour (with the segment's ends), and grid
  lines at the same global coordinates on all screens, so misalignment is
  visible across the seam. Click-through; Identify again removes them.
- **Advanced settings marked in cyan** (MLG-148): a dot in the menu for
  advanced packages and tabs, an "Advanced" badge on their pages, a cyan
  frame around advanced option sections.
- **About updated** (MLG-149): renderer in use, lines taken over from
  `hyprland.lua`, history; the Lua files of `~/.config/hypr` (generated or
  yours) with Open folder and History buttons; What's new.
- **Setup wizard** (MLG-145). A large card over the dimmed desktop walks
  through ten visual steps: language, primary screen (proportional layout
  map), keyboard layout (keycap cards and a try-it field), theme cards,
  wallpaper thumbnails and theme-coloured borders, bar style (Continuité,
  Graphite, Island, Convex, with captures) and position, permanent
  workspaces, opaque or glass desktop and Desktop-folder icons, performance
  profiles and renderer, an idle timeline (dim → lock → screens off → sleep)
  that warns when the session would lock after the screens turn off, default
  terminal, browser and file manager, then a summary. Each choice goes
  through the existing settings and applies at once; a history snapshot
  (“Setup assistant”) taken on opening backs **Undo the wizard**. It opens
  on the first launch instead of Settings (the guided tour stays offered
  there), from the **Assistant** button in the Settings header, and with
  `hyprdesk wizard`.
- **Animations → Curves** (MLG-143): your curves (taken over from
  `hyprland.lua` or created here) drawn and editable — Bézier control
  points or spring mass, stiffness and damping — next to hyprdesk's
  catalogue; they are written to `animations.lua` and offered for every
  animated element. A curve in use cannot be deleted.

- **hyprdesk writes the Hyprland settings it manages** (MLG-137, MLG-139).
  Effects, animations, curves, layouts, borders, rules, environment and the
  new options below are written to generated files, one per domain
  (`appearance.lua`, `animations.lua`, `layouts.lua`, `rules.lua`,
  `env.lua`, `system.lua`, plus an advanced block in `inputs.lua`), loaded at
  the end of `hyprland.lua`. They used to be applied live only, so
  `hyprland.lua` showed values that were not running. At startup (and with
  `hyprdesk hyprland-adopt [--dry-run]`) the lines of `hyprland.lua` on those
  domains are taken over: values imported, lines commented with
  `-- [hyprdesk]`; computed values (`os.getenv`…) stay. Every write is
  checked by reloading Hyprland and rolled back on a new config error, and
  the history keeps the previous state.
- **Settings → Windows** (MLG-141): gaps (one value or four sides), border
  size and gradients, borders in theme colours, resize on border, snapping,
  window rules editor (class/title, floating, pinned, opacity, border
  colour, size, idle inhibit, workspace), tabbed groups and their bar.
- **Keyboard and mouse → Cursor, Gestures, Advanced** (MLG-142): cursor
  theme and size (applied at once), hiding, warping, zoom; workspace swipe;
  no acceleration, scroll method and speed, touchpad drag options.
- **Configuration → Environment, Behaviour, Advanced** (MLG-144):
  environment variables, `misc` options (DPMS wake, focus, swallowing,
  logo, session lock restore…), binds options, XWayland, rendering,
  ecosystem and debug.
- One renderer for every Hyprland option in Settings, telling where a value
  comes from: set here, the `hyprland.lua` line, or Hyprland's default.

- **Settings → Performance → hyprdesk engine.** How hyprdesk itself draws and
  runs, applied on restart (a "Restart hyprdesk" button appears when the
  settings differ from the running process):
  - **Rendering engine**: hardware (wgpu, Vulkan or OpenGL, falling back to
    software when no card is usable) or software (tiny-skia, CPU). The page
    shows the engine actually obtained and warns about a silent fallback.
  - **Graphics card**: power-saving (integrated, default) or powerful
    (discrete). iced asked for the most powerful card by default, which wakes
    a hybrid laptop's discrete GPU just to draw a bar.
  - **Worker threads**: 4 by default instead of one per core (iced's tokio
    executor started 20 idle threads on a 20-core CPU).
  CLI and MCP keys: `renderer`, `gpu`, `worker_threads`. External
  `ICED_BACKEND` / `WGPU_POWER_PREF` still win and are shown as forced; the
  daemon no longer passes them on to the processes it starts.
- **Configuration history with rollback** (MLG-138). Before every write to a
  configuration file (`hyprland.lua`, `binds.lua`, `autostart.lua`,
  `monitors.lua`, `inputs.lua`, `hyprdesk.lua`, `hyprdesk/settings.lua` and
  any top-level `*.lua` generated by hyprdesk), hyprdesk snapshots them under
  `$XDG_STATE_HOME/hyprdesk/history/`, tagged with the reason (Settings,
  tidy-up, shortcuts, autostart, reset, import, command line); the daemon also
  snapshots manual edits. Identical states are not stored again, a series of
  writes with the same reason within 60 s keeps a single "before" snapshot,
  and snapshots older than 30 days are pruned (the newest is always kept).
  **Settings → Hyprland configuration → History** lists them by day, shows
  which files changed and an excerpt of the diff against the current state,
  and reverts with a two-step confirmation; Hyprland is reloaded and the
  rollback is undone if it reports a new error. CLI:
  `hyprdesk config history [--json]`, `hyprdesk config diff <id>`,
  `hyprdesk config rollback <id|YYYY-MM-DD[THH:MM]> [--yes]`.

- **Settings → Performance.** A new package lists the Hyprland 0.57 options
  that cost CPU or GPU time — blur (passes, xray, popups, special workspace),
  shadow, glow, motion blur, wobble, animations, animated resizes and drags,
  VFR, direct scanout, new render scheduling — each with its cost and what
  each profile does with it. Three priority profiles set them at once:
  **Performance** (no blur, shadow or animation), **Balanced** (light blur,
  costliest effects off) and **Visual quality** (every effect, finer blur).
  Profiles write the same settings as the Animations package, so any option
  can still be adjusted afterwards; "Back to hyprland.lua" removes them all.
  CLI: `hyprdesk config set perf.profile performance|equilibre|rendu|hyprland`.
  Without Hyprland blur (Performance profile, a setting here or
  hyprland.lua), the Settings drawer turns opaque so it stays readable.

- **Bar styles Island and Convex** (inspired by
  [minflair](https://github.com/t4lentles5/minflair), GPL-3.0). **Island**
  shows a single centered black capsule (112 × 28 px, margin 8), empty at
  rest like the supplied reference. Hover reveals the configured modules;
  live notifications temporarily expand the center. Transparent sides pass
  clicks through to the desktop. **Convex** carves the edge into a full-width
  slab with three rounded notches joined by 4 px bezier bridges, following
  the measured zones. Both share the existing modules, panels, overflow and
  multi-monitor machinery; only the skin changes. The strip now reports the
  measured zone extents (`Msg::BarLayout`) and the style paints its zone
  background behind them. New preview scenes `bar-island-*` and
  `bar-convex-*`.

### Changed

- **Settings navigation reorganised** for the many new settings: ten groups,
  one topic each — Desktop; Bar and launcher; Appearance (themes,
  animations, effects); Windows (windows, workspaces, layouts); Screens;
  Keyboard and mouse (with Shortcuts); Sound and network; System;
  Applications; Configuration. **History** is now its own entry
  (Configuration → History) instead of a tab of the Hyprland configuration,
  and the Advanced tab of Hyprland configuration shows with advanced
  settings only. Advanced Hyprland options no longer sit in catch-all tabs:
  they appear, with advanced settings on, on the page where one looks for
  them — mouse and touchpad options under Mouse and Touchpad, workspace
  navigation under Workspaces, shortcut timing under Shortcuts, wake and
  lock restore under Lock → Idle, logo and default wallpaper under
  Wallpaper, advanced blur under Animations → Effects, focus, fullscreen and
  swallowing in a new Windows → Behaviour tab.

- **Readable `settings.lua`** (MLG-146): settings grouped in commented
  sections (Desktop, Appearance, Shortcuts, Launcher, Hyprland, Performance,
  Lock and idle, Applications and AI, File index, Session) and long tables
  spread over several indented lines.

- **Config consistency fixes** (MLG-140):
  - `binds.lua` agrees with what hyprdesk handles: combinations hyprdesk
    takes (unified launcher, media and capture keys, `keys.take`) are
    disabled there with `-- [hyprdesk off]`, and shortcuts that start a tool
    hyprdesk replaces (clipboard picker, window switcher, power menu,
    hyprshot) now call hyprdesk, the old line kept as a comment
    (`hyprdesk binds sync [--dry-run]`, also at startup). New command
    `hyprdesk clipboard` opens the search on `:clip`.
  - Tidy-up of `hyprland.lua` finds commented-out old screens and workspace
    rules that contradict the running config, stale `hyprdmc` mentions,
    redundant `systemctl --user import-environment`, and config files
    nothing reads any more (`hypridle.conf`, `hyprpaper.conf`, archived to
    `~/.local/state/hyprdesk/archive`). Fixes go through the history and a
    checked Hyprland reload.
  - Idle: a warning (Lock → Idle, tidy-up) when the screens turn off before
    the session locks; the delays are left as set.
  - Settings → Workspaces explains a workspace assigned beyond the permanent
    ones; Mouse warns when “No acceleration” overrides the profile; every
    Settings entry has its icon.

- **Idle and background cost** (MLG-131 to MLG-136, measured with pidstat):
  - A message now redraws only the surfaces it touches: a video frame redraws
    the desktops showing it, unchanged readings (volume, tray, widgets, index
    state) and clock polls within the same minute redraw nothing. Every
    surface used to be redrawn and presented after any message.
  - The video wallpaper stops decoding while nothing shows it (session
    locked, screen off, fullscreen window on top) and resumes afterwards.
  - Polling waits while the session is locked or every screen is off.
  - Hyprland events are read in bursts: v1/v2 duplicates and the events of
    one gesture trigger a single read of each state, and windows and their
    geometries come from one `clients` query.
  - Volume follows PipeWire events (`pactl subscribe`) instead of running
    `wpctl` every 2 s.
  - The clipboard writes through `wl-copy`; smithay-clipboard, whose thread
    woke up with every Wayland event (≈ 44 times/s), is only connected when
    wl-clipboard is missing. The screen-colours thread sleeps until asked
    instead of waking every 120 ms. Notification bubbles tick only while one
    can expire; the file index state is sent only when it changes.

- **Settings navigation.** Performance moves from Appearance to System, next
  to Energy, and splits into two tabs: *Hyprland effects* (profiles and
  options) and *hyprdesk engine*.

- **Convex motion rendering.** Retained widgets now animate only their host at the compositor's frame cadence instead of rebuilding every desktop on a 16 ms timer. Drawer and dock springs retain velocity when reversing. Icons react to pointer proximity and presses; controls receive local hover feedback. Menus, notifications and dock tooltips share the local reveal driver, and ordinary pointer movement no longer rebuilds the desktop. Text stays at a constant raster size during transitions.

- **Convex interaction and performance.** Auto-hide dock with an immediate edge reveal, independent left/right drawers available on hover, dark opaque defaults, and a notification drawer revealed downward from the top center. Surface opening animations now start after presentation instead of being consumed by window creation. `convex.auto_hide` is configurable in Settings/Lua/CLI; hover transitions use a short close grace period and stop drawing at rest.

- **Convex reference animation.** Continuous screen frame with rounded inner corners, attached dock, side drawers and a launcher revealed from the bottom edge. The frame passes pointer events through to windows. Settings → Bar, Lua (`bar.convex`) and CLI expose frame thickness, corner radius, animation duration and attached panels. Zero duration and reduced motion are immediate; canvases cache their idle geometry. The selected bar height scales the notches; empty side groups no longer stretch a lone clock across the screen.

- **License.** hyprdesk is now distributed under the GNU General Public
  License, version 3 or any later version (GPL-3.0-or-later), instead of
  MIT. Releases up to 0.1.3 remain available under MIT. The vendored
  `layershellev` and `iced_layershell` stay under their MIT license.

## [0.1.3] - 2026-11-15

### Added

- **Video badge.** Settings → Wallpaper marks video wallpapers with a
  small play badge on their thumbnail.

### Fixed

- **Video wallpapers no longer flicker.** Each frame is split into strips
  under 2 MiB that iced uploads synchronously, so no empty frame shows
  between two images — on the desktop, the lock screen, and the login
  screen without mpv. Frames are capped to the source resolution.
- **“Browse” opens a folder picker.** The wallpaper folder is chosen
  through the XDG desktop portal (`org.freedesktop.portal.FileChooser`),
  which shows the active implementation's dialog (GTK, GNOME, KDE…).

### Changed

- **README.** The demo is now the final 70-second film (GIF, linking to the
  video with sound), and every screenshot was retaken from the current
  interface.

## [0.1.2] - 2026-11-15

### Added

- **Video wallpapers.** A rule takes an image or a looping video
  (mp4, m4v, mkv, webm, mov, avi) — desktop, lock screen, and login screen
  alike. Decoded by ffmpeg into RGBA frames at a refresh-aligned pace
  (the largest frame rate that divides the screen's refresh rate, so it
  never beats), looped seamlessly, restarted on failure; scaled, cropped and
  blurred per rule, spanning screens like images do. The login screen goes
  further: its background video is played by mpv on the GPU when present
  (transparent greeter on top, buttery motion at any refresh rate), a
  bundled loop ships as the default, and the login form can sit
  on any of nine screen anchors (Settings shows the grid; demo overrides
  `HYPRDESK_GREETER_VIDEO` and `HYPRDESK_GREETER_ANCHOR`).
- **Settings.** The wallpaper and login-screen pickers list videos with
  thumbnails (first frame), the login page warns when mpv/ffmpeg are
  missing, and `hyprdesk doctor` reports both.

## [0.1.1] - 2026-11-14

### Added

- **Indexed file search.** An inverted trigram index of every file on the
  home and mounted volumes (ext4, btrfs, xfs, mounted NTFS/FAT), served by a
  background daemon: instant answers in the launcher (`:f`, or the dock's
  loupe, or `hyprdesk files`), kept fresh by inotify with a periodic rescan
  fallback, persisted as a compressed snapshot and unloaded after ten idle
  minutes. Results carry name, type, path and size; filters by kind (files,
  folders, links) and by category (documents, images, videos, programs,
  audio, archives); Enter opens with the default application.
- **File index settings.** A dedicated Settings screen: graphically edited
  roots, exclusions by name or regular expression (validated on entry),
  ignored extensions and categories, maximum indexed size per file, safety
  rescan interval, and the snapshot's location and size.
- **Dock loupe.** In the Graphite bar, the loupe opens the file search and
  carries the index state as a small mark (accent: ready, amber: scanning,
  none: down); hover says the file count.
- **Installers.** `scripts/install.sh` installs the latest published release
  as a prebuilt package (deb, rpm, or pkg.tar.zst) instead of building from
  source; `scripts/install_nightly_build.sh` builds this repository as it
  stands (last commit, or the working tree) — outside releases;
  `scripts/update.sh` follows published releases.
- **Assistant and agents.** `hyprdesk context` documents
  `hyprdesk index query <word> [--json]`, `status` and `rebuild`, so LYRA
  and MCP agents can search the index.

## [0.1.0] - 2026-11-13

First release.

### Added

- **Desktop on demand, per workspace.** One key brings back the desktop —
  wallpaper, icons and widgets — under the windows, which float over it
  arranged on the screen or where they were last left, then return to their
  tiled layout when the desktop closes. Each workspace has its own desktop
  and mode, remembered across sessions. Wallpapers per workspace and per
  screen, with slideshows and crossfades; hyprdesk replaces hyprpaper.
- **Bar and dock.** A native bar with its reserved space in every mode:
  workspaces, active window, volume, brightness (external screens over
  DDC/CI), keyboard layout, media player, calendar with month navigation,
  tray with submenus at any depth, night light, pending updates, and any
  plugin in compact form; modules are rearranged by dragging them. A dock
  at the bottom: open windows (grouped by application, restored by a click),
  then the Applications, LYRA and Settings buttons.
- **Launcher.** `SUPER + R` in every mode: fuzzy search over all
  applications, ranked by use, with a full-screen application grid on the
  desktop and a centered card elsewhere. `:clip` searches the clipboard
  history, `:2fa` and `:mdp` the myMFA vault.
- **Lock screen.** `ext-session-lock-v1`, so Hyprland enforces the lock; a
  separate process without Lua, which checks the password through PAM with
  a hand-written binding, in parallel with fprintd fingerprint reading. The
  buffer is wiped and the password never logged. Configurable from Settings
  (wallpaper, contents, idle delays, laptop lid).
- **Login screen (greeter).** A graphical greeter for greetd, speaking its
  IPC protocol, listing the Wayland and X sessions, running under a minimal
  Hyprland or cage. Session selector, demo mode, suspend / restart / shut
  down; installed and configured in place of GDM through `pkexec hyprdesk
  greeter setup`, with a one-step restore.
- **myMFA keyring integration.** hyprdesk is the interface of the myMFA
  Linux client (every tab of its window: Codes, Passwords, Activity,
  Dashboard, Device, Settings, and the QR Scanner): its daemon serves the
  Secret Service
  from the myMFA vault, and the `pam_mymfa` module opens the vault at
  login. Unlock card in hyprdesk's own style, `mymfa` bar module,
  `hyprdesk mymfa` commands, and Settings → Passwords: create the vault or
  install the web backup, import gnome-keyring secrets and take its place,
  with a one-button way back.
- **Hyprbars title bars.** In full-desktop mode only: compiled by hyprpm at
  installation (rebuilt by `update.sh` when Hyprland changes), loaded when
  a screen enters full desktop and unloaded otherwise, with close, maximize
  and minimize buttons; a minimized window waits in the dock.
- **LYRA, the AI assistant in the desktop.** A drawer one click away on the
  dock, that knows the screens, workspaces, shortcuts and settings, explains
  what is going on and fixes it with you, showing every command before it
  runs. Several conversations, visible reasoning, text paste. Runs on an
  existing subscription (Claude Code, Codex or Zcode) — no API key; other
  AI providers are configurable per feature, and SmartUI design redraws the
  application icons in one consistent style.
- **Themes and application theme.** Bundled themes (Ardoise, Glass, Encre,
  Forêt, Ambre, Clair), themes created from an image, effects per location.
  The hyprdesk theme applied to other applications: kitty and Thunar out of
  the box, and a configurable plugin (color file, include line, reload
  command) for anything else.
- **Per-screen colors.** Brightness, contrast, gamma and per-channel gains
  through gamma tables, with `.cal` (ArgyllCMS) and `.icc`/`.icm` profiles
  entrusted to Hyprland; full-screen test pattern across all screens to
  compare them (`hyprdesk color-test`).
- **English interface.** French is the source language and the key; the
  English catalog (`locales/en.toml`) is embedded in the binary, and a test
  keeps it complete. `hd.config({ language = "auto" | "fr" | "en" })`.
- **Guided installer.** `scripts/install.sh`: a five-step wizard (language,
  prerequisites, keyboard, options, summary), numbered steps with progress,
  a verified end-of-install report, nothing modified before confirmation,
  and options to run unattended (`--defaults`, `--lang`, `--no-mymfa`…).
- **Packaging.** DEB, RPM and Arch packages built with nfpm
  (`scripts/package.sh`), with the complete dependency lists picked out of
  the binary and the code.
- **Command line.** One binary, several roles: `daemon`, `show`/`hide`/
  `toggle`/`cycle`, `settings`, `theme`, `wallpaper`, `export`/`import`,
  `config`, `reload`, `status`, `check`, `doctor`, `lock`, `greeter`,
  `preview`, `open`, `context`, `assistant`, `mymfa`, `color-test`,
  `init`, `stubs`, `snippet`.
- **Plugins and widgets.** Plug-and-play widget plugins in Lua: drop a file
  in a folder, no recompiling; catalog and placement in the settings, text
  inputs and image entries in plugin menus, options and commands behind
  “Configure”. Built-in clock, calendar, system stats and media player;
  documented in `docs/PLUGINS.md` and `docs/WRITING_PLUGINS.md`.
- **Settings, applied live.** One drawer, grouped pages, every change
  applied without reload and saved on its own: screens on a scaled plan
  (12-second revert), keyboard and mouse with a test area, workspaces and
  application assignments, layouts (Dwindle, Master, Scrolling, Monocle,
  plus Lua layouts), animations and effects, sound per application, network
  and Bluetooth (Wi-Fi, VPN, airplane mode, pairing), power profiles and
  battery alerts, date and time, autostart (hyprdesk components,
  `hyprland.lua` lines, XDG), default applications, guided tour.
- **Session essentials.** Single instance per session with an exclusive
  lock and a systemd user service; supervised components (`hd.component`)
  restarted when they crash; native Alt+Tab switcher and window overview;
  notifications with history and Do Not Disturb; polkit agent; screenshots
  and screen recording; clipboard history; volume and brightness OSD;
  removable media; idle and sleep through hypridle; accessibility (high
  contrast theme, virtual keyboard).
- **`hyprdesk doctor` and `hyprland.lua` maintenance.** External
  dependencies listed as present or missing with what needs them; cleanup
  of `hyprland.lua` (parse errors, duplicate bindings and autostarts,
  programs that duplicate hyprdesk), each point with its fix and a safe
  “clean all”; setup export/import, in full or theme only.
