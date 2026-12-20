**hyprdesk 0.5.2, released on 2026-12-18.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.5.2) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.5.2/CHANGELOG.md#052---2026-12-18) ·
[Installation](Installation)

Every application now has a package of its own, and HyprNote grows from a
notepad into a text editor. HyprFiles gets a Get Info window in tabs and zoom,
HyprTerm hands the keyboard to the pane under the mouse, Gentoo and NixOS get
recipes, and the packages install on Debian 13, Ubuntu 24.04 and Fedora 43
again.

## One package per application

The `hyprdesk` package now holds the desktop alone. HyprFiles, HyprTerm,
HyprPerf, HyprStore, HyprNote and HyprCalc come as `hyprfiles`, `hyprterm`,
`hyprperf`, `hyprstore`, `hyprnote` and `hyprcalc`, in deb, rpm and Arch
formats, and install without the desktop. `hyprdesk-apps` is gone.

The setup assistant has a new **Applications** page: each one is a checkbox,
checked by default, with its own option (`--no-hyprterm`…); `--no-apps`
installs the desktop alone. Before a release, each package is now installed
alone on a bare Debian, Ubuntu, Fedora, Arch and openSUSE, checked and
removed, then all of them together.

## HyprNote, a text editor

- **Tabs and windows**: a file opened while HyprNote is on the current
  workspace becomes a tab; a file already open comes forward instead of
  opening twice. `Ctrl + T`, `Ctrl + W`, `Ctrl + Tab`, and
  `Ctrl + Shift + N` for one more window.
- **A file explorer** (`Ctrl + Shift + E`), built with HyprFiles' components:
  folder tree, back and forward, create, rename, trash, drag files in and
  out. A **Search** tab (`Ctrl + Shift + H`) takes HyprFiles' query language
  (`ext:`, `type:`, `content:`, `size:`, `modified:`…) and opens a match at
  its line.
- **Syntax colors** for JSON, YAML, XML, INI and TOML (systemd units and
  `.desktop` files included), taken from the theme's terminal colors; line
  numbers, and wrapping on or off.
- **For configuration files**: copy the JSON path or the XPath under the
  cursor, re-indent a JSON or XML document (`Ctrl + Shift + I`), and select
  a column with `Alt + drag` to type on every line at once.
- **Files of any size**: a file over 4 MiB, even larger than memory, opens at
  once; search runs over the whole file. Edit a range of lines, and
  `Ctrl + S` writes a new copy and swaps it in: a 2.5 GB log saves in
  seconds.
- **LYRA** in a side panel: summarize, explain, proofread, translate or
  continue the document or the selection. Changes come back as a suggestion
  you apply or discard. **Lua plugins**, like HyprTerm's, on the `hn.*` API.
- HyprNote becomes the default editor of text, Markdown, YAML, JSON, XML,
  TOML, CSV and log files that have none yet; an editor you chose stays.
  The Panorama's Notes tile opens it.

## HyprFiles, HyprTerm, HyprPerf

- **Get Info in tabs**: General, Contents (size per type of file), Access
  rights (owner, group and the nine boxes, optionally for a whole folder),
  Compression (Btrfs transparent compression per item) and Backup (is it
  backed up, and through which folder).
- **Zoom in HyprFiles**: `Ctrl` + wheel, `Ctrl` + `+` / `-` / `0`, or the
  slider in the status bar, from 32 to 192 px; pictures grow up to 8 times
  in the gallery and Quick Look.
- **HyprTerm**: in a split tab, the pane under the pointer takes the
  keyboard, like kitty's `focus_follows_mouse`. On by default.
- **HyprPerf**: the columns of the Processes tab can be resized.

## New distributions

- **Gentoo**, with OpenRC or systemd: `gui-apps/hyprdesk-bin` from
  `packaging/gentoo`, with Hyprland from hyproverlay.
- **NixOS** unstable: a flake in `packaging/nix` with
  `programs.hyprdesk.enable`.
- The packages are built on Debian 13 and ask for glibc 2.39 instead of 2.43:
  they install on Fedora 43, Debian 13 and Ubuntu 24.04 again. Hyprland 0.57
  is still needed.

## Fixed

- **Copy and drag between any applications**: files copied in HyprFiles
  paste into Flatpak applications, cut files from Dolphin move instead of
  being copied, text dragged onto HyprTerm is typed at the prompt, and an
  application that stops answering no longer freezes the window you paste
  into.
- **Lock screen frozen after suspend**: when the NVIDIA driver loses work on
  waking, the lock screen is replaced within about ten seconds by one drawn
  without the graphics card; the session stays locked.
- **The setup hands the polkit agent to hyprdesk**: another agent
  (polkit-kde, hyprpolkitagent…) is found where it starts, turned off and
  given back at uninstall. `--keep-polkit-agent` keeps it.
- **Packages installed from an up-to-date list**: the setup refreshes the
  package list before installing anything.
- **Login screen on small screens**: from 640×480 up, the name, the password
  and the messages always fit.
- **Panorama pages** can no longer hold overlapping panes.
- In HyprFiles, `Ctrl` + digits work on a French keyboard, and long names in
  the grid keep their ending.

## Upgrading from 0.5.1

Run `./scripts/update.sh`: it installs the packages of the applications you
had along with the desktop. **If you update by hand, install them with
`hyprdesk`**, in the same command (`pacman -U`, `apt install`, `dnf install`
with every file): updating `hyprdesk` alone removes HyprFiles, HyprTerm,
HyprPerf and HyprStore, which it used to hold. Your settings stay as they
are. Log out once, so that the whole session runs the new version.
