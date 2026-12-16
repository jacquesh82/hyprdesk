## First checks

| Command | Tells you |
| --- | --- |
| `hyprdesk status` | What the session looks like to hyprdesk |
| `hyprdesk doctor` | Missing dependencies, duplicated autostart entries, what a missing program turns off |
| `journalctl --user -u hyprdesk -n 50` | The daemon's last messages |
| `hyprdesk check [file]` | Whether a Lua configuration is valid, without touching the running daemon |
| `hyprdesk keys` | Every active shortcut with the line that defines it |

**Settings → Hyprland configuration** flags errors, duplicate bindings and
programs that overlap with built-in services; its **History** tab returns to
any snapshot of the last 30 days (also `hyprdesk config history` and
`hyprdesk config rollback <id|date> --yes`).

## Installing

**The install failed.** `~/.local/state/hyprdesk/install-<date>.log` holds the
failed step and its full output. Fix the cause, then run the installer again.

**myMFA is missing.** Check **Settings → Passwords** and the install log. If
the installer cannot reach the myMFA repository, run it again with
`HYPRDESK_MYMFA_SRC` pointing to a local checkout.

**Hyprbars is missing.** Check that `git`, `make` and `g++` are installed:
hyprdesk builds the plugin on its own after each Hyprland update. Otherwise,
from a terminal inside Hyprland, run `hyprpm update`, then `hyprpm add https://github.com/hyprwm/hyprland-plugins`.

## Starting

**hyprdesk won't start.** Read `journalctl --user -u hyprdesk -n 50` and run
`hyprdesk doctor`.

**A configuration error.** hyprdesk reports the file and line and keeps the
last working configuration. Validate a file with `hyprdesk check <file>`.

**Every hyprdesk surface is black (NVIDIA).** This usually follows a driver
update without a reboot: the loaded kernel module and the user-space
libraries no longer match. `nvidia-smi` then answers *Failed to initialize
NVML: Driver/library version mismatch*. Hyprland, started earlier, keeps
working, but every new GPU program draws black. Reboot; restarting hyprdesk
alone does not help.

## Shortcuts

**A shortcut does nothing.**

1. Look for a conflict in **Settings → Shortcuts** or with `hyprdesk keys`.
2. Check what the keyboard really sends, with a key viewer such as `wev`.
   Some keyboards have a Mac mode that swaps the Super and Alt keys:
   `SUPER + D` then arrives as `ALT + D`. Switch the keyboard back to its
   Windows/Linux mode.
3. Note that `wtype` and similar tools do not trigger Hyprland shortcuts, so
   they cannot be used to test one.

## Apps and dialogs

**An app's dialogs are not in hyprdesk's theme** (file dialog, printing,
screen sharing…). Check that `echo $XDG_CURRENT_DESKTOP` starts with
`hyprdesk`, that the portal backend runs
(`systemctl --user status hyprdesk-portal`), then restart the app.

**Ctrl+O does nothing.** Open **Settings → Applications** and choose another
file dialog: a choice that cannot work in this session is greyed out, with
the reason.

**Programs start twice at login.** XDG autostart is on by default since
0.3.0. **Settings → Autostart** shows each entry and whether it is skipped
because `hyprland.lua`, hyprdesk or a systemd service already starts it;
`hyprdesk config set autostart off` turns XDG autostart off.

**A disk is missing from HyprFiles.** USB and removable drives appear under
*Removable devices*, other disks under *Locations*, mounted or not; mounting
an internal disk asks for an administrator password. Disks the system itself
uses (`/`, `/home`, `/boot`…) are reached through *File system*, and a locked
encrypted volume is not listed.

## Going back

**Restore the previous login screen:** `sudo hyprdesk greeter setup restore`.

**Undo everything:** `./scripts/uninstall.sh --restore` puts the system back
as it was before hyprdesk.

## Still stuck?

[Open an issue](https://github.com/jacquesh82/hyprdesk/issues) with what you
expected, what happened, and the shortest way to reproduce it. **Settings →
About** copies the versions to include.
