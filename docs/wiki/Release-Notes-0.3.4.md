**hyprdesk 0.3.4, released on 2026-12-03.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.4) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.3.4/CHANGELOG.md#034---2026-12-03) ·
[Installation](Installation)

Every administrator action of hyprdesk now goes through `hyprdesk-helper`, a
small root binary that checks each request again as root, with a password
dialog that says what it is for. The login screen setup reads your files with
your own rights and no longer decodes images as root. The password dialog
waits for the screen saver to end instead of showing over it.

## One root helper for administrator actions

Until now, each administrator action ran `pkexec` on a system tool
(`lpadmin`, `gpasswd`, `paccache`…), on a shell script, or on hyprdesk
itself, and the password dialog only said "run a program as root".

- **One small binary.** `hyprdesk-helper` has no interface, no iced and no
  Lua. It knows a fixed list of actions, checks every argument before the
  password is asked and again as root (printer queues and addresses, user
  and group names, `locale.gen` lines, PCI addresses, file paths), never
  runs a shell, and only starts the system's own tools, with a reduced
  environment.
- **A dialog that says what it is for.** Each kind of action has its own
  polkit action: managing printers, managing user groups, cleaning up the
  system, adding a language, setting the updates password, changing the GPU
  driver, updating the system, configuring the login screen. Groups, the
  updates password and the login screen ask for the password every time;
  the others keep the authorization for a few minutes.
- **What goes through it.** Printers (add, remove, pause, discovery), user
  groups, Storage → Cleanup (package cache, journals), Region (generating a
  language), Updates (the password rule, and the system repositories with
  pacman, APT, DNF or Zypper; the AUR keeps `yay` or `paru`, which call
  pacman themselves), the passthrough GPU switch and its boot choice, and the
  whole login screen setup.
- **Only a root-owned helper is run.** hyprdesk starts the one in `/usr/bin`
  (package), else the one in `/usr/local/bin` (installed as root by
  `install.sh`), never a copy you can replace. `hyprdesk doctor` shows which
  one is used and for what.
- **Nothing breaks on the way.** Until a root helper that knows an action is
  installed, hyprdesk keeps the former path. The service that applies the
  GPU driver chosen for boot now starts the helper; a service written by an
  older hyprdesk keeps working.

## Login screen

- **Your files, your rights.** The profile prepared by Settings → Login
  screen and a video background are read as you, never as root, with size
  limits (1 MiB, 64 MiB for an image, 1 GiB for a video).
- **No image decoded as root.** hyprdesk decodes and resizes the background
  image as you, into a JPEG; the helper only copies it after checking its
  header.
- **Scripts.** `install.sh`, `update.sh` and `uninstall.sh` go through the
  helper when it is there.

## Fixes

- **Password dialog and screen saver.** A password request that arrived
  while the screen saver was running opened on top of it, visible but
  unusable (the screen saver keeps the keyboard). The dialog now waits for
  the screen saver to end, and shows as soon as you move.

## Upgrading from 0.3.3

Run `./scripts/update.sh`. A new step, "Root helper for administrator
actions", installs `hyprdesk-helper` and its polkit policy as root, with a
single password. With the package, the helper comes in `/usr/bin`.
