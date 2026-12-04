**hyprdesk 0.3.5, released on 2026-12-04.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.5) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.3.5/CHANGELOG.md#035---2026-12-04) ·
[Installation](Installation)

The desktop and HyprFiles now share their file rules: select several desktop
icons the HyprFiles way, drag files between the two, copy and paste through
the system clipboard, and get the same icon for a file everywhere. hyprdesk
ships the SmartUI icon pack for file types and places, drawn in the SmartUI
style and coloured with the theme accent or a colour of its own, and can
import an icon theme from an archive.

## Desktop and HyprFiles, one set of rules

- **Select several desktop icons.** Ctrl+click adds or removes an icon,
  Shift+click selects a range (in grid order, column by column), Ctrl+A
  selects everything, Shift+arrows extend the selection, and dragging from
  an empty part of the desktop draws a selection rectangle. Dragging one
  selected icon moves them all, each keeping its place; Enter opens them
  all.
- **Drag files both ways.** Desktop icons dropped on a HyprFiles window go
  into the folder it shows: files from the Desktop folder are moved on the
  same disk and copied to another, shortcuts are copied (Shift moves, Ctrl
  copies). Items dragged out of HyprFiles go into the folder icon under the
  pointer, to the Trash, into the Desktop folder, or become shortcuts.
  HyprFiles does the copy itself, with its name-conflict dialog and Undo.
  The dragged items stay visible over windows and across screens.
- **The system clipboard.** Cut and Copy in HyprFiles put the files in the
  Wayland clipboard, and Paste reads files copied by another file manager
  (Nautilus and Dolphin included; a Nautilus cut is moved, not copied).
- **The same icon everywhere.** A file shows the icon of its MIME type, then
  of its family, on the desktop, in HyprFiles, in Quick Look and while
  dragged, from the SmartUI design first, then the icon theme (the system
  one when hyprdesk does not set one). Folders never fall back to a document
  icon.
- **Opening HyprFiles from another workspace** now opens it on the
  workspace you are on.
- **HyprFiles toolbar and address bar.** A Refresh button sits next to Back,
  Forward and Parent folder; while typing a path after Ctrl+L, the folders
  that complete it are listed, Tab completes like a shell.

## SmartUI icon pack

- **Shipped, not drawn.** 123 file types and 14 places in the SmartUI
  style come with hyprdesk and are copied at startup into the
  `hyprdesk-smartui` icon theme (FreeDesktop.org format), only the ones
  missing there. Each file type is a white sheet with a badge in the type's
  usual hue (Python blue and yellow, PDF red…); each place is an accent
  folder with its own emblem. GTK and Qt applications use them too.
- **Its own switch and colour.** Settings → Theme → Themes → Icons has
  « Use the SmartUI pack » (`icon_pack`). The pack follows the theme
  accent, recoloured in place without the AI provider; turn « Follow the
  theme accent » off to pick a swatch, a colour or `#rrggbb`
  (`icon_pack_accent`).
- **Complete it.** « Complete from my files » finds the file types in your
  home folder that the pack does not draw yet, « Add a type » takes
  extensions; both are drawn by the AI provider in the background with a
  live preview. From a terminal: `hyprdesk smartui pack --discover`,
  `--add iso,blend`, `--only`, `--force`.
- **Apart from application icons.** SmartUI application icons stay in
  AI → SmartUI design, which no longer lists files and folders. Older
  application tiles drawn under a pack name are moved to
  `~/.cache/hyprdesk/smartui/retirees`, so they stop hiding the file icon.

## Icon themes

- **Import an icon theme** from an archive (`.tar.gz`, `.tar.xz`,
  `.tar.zst`, `.zip`…) or a folder, in the same Icons section. Installed
  themes are not overwritten, and a single imported theme becomes the icon
  theme.

## Upgrading from 0.3.4

Run `./scripts/update.sh`, or install the package. The SmartUI pack is
copied into your icon theme at the next start of hyprdesk; icons you drew
before are kept.
