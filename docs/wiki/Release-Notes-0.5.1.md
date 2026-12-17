**hyprdesk 0.5.1, released on 2026-12-17.**
[Download](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.5.1) ·
[Full changelog](https://github.com/jacquesh82/hyprdesk/blob/v0.5.1/CHANGELOG.md#051---2026-12-17) ·
[Installation](Installation)

A maintenance release. The 0.5.0 packages did not start on Arch and Fedora
unless an old library was there; these do. Full desktop mode now installs on
OpenRC, the login screen also works where greetd uses another account than
Arch does, and the desktop recovers by itself when the NVIDIA driver does not
come back from suspend. For the new features of 0.5, see the
[0.5.0 release notes](Release-Notes-0.5.0).

## Fixed

- **The package starts on Arch and Fedora.** The published packages asked for
  `libcrypt.so.1`, which these distributions no longer install by default:
  hyprdesk stopped with “cannot open shared object file”. The library is now
  looked up only when a password is changed, whatever its version.
- **The login screen on Debian and Gentoo.** hyprdesk only knew the `greeter`
  account of Arch, and said a piece was missing. It now uses the account the
  greetd package created, `greetd` or `_greetd` included.
- **A desktop frozen after suspend.** When the NVIDIA driver lost work on
  waking, the bar, the dock and the Panorama stayed frozen, and
  `hyprdesk restart` did nothing. hyprdesk now notices within about ten
  seconds and restarts by itself.

## Without systemd

- **Full desktop mode on OpenRC.** The installer sets up the hyprdesk login
  screen, and uninstalling with `--restore` gives the previous login manager
  back.
- **The file index is capped there too**: with elogind, it gets the same
  processor and memory caps as under systemd once HyprPerf groups are active.
- **A warning about consoles that log in by themselves**: if one starts
  Hyprland on its own, the installer names the file to change.

## Login screen

Refusals are told in plain words: “Password rejected, try again.” instead of
`pam_authenticate: AUTH_ERR`. An expired password or a closed account is told
too.

## What was tried

The packages start on Arch (Artix) and Fedora without any extra library. The
full desktop was tried on Artix with OpenRC, the login screen on Gentoo with
OpenRC. The login screen has not been tried on a Debian system yet.

## Upgrading from 0.5.0

Run `./scripts/update.sh`, or install the package. Nothing to change in your
settings. If you had installed `libxcrypt-compat` only to start hyprdesk, it is
no longer needed. Log out once, so that the whole session runs the new version.
