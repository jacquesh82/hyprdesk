## At a glance

| | Supported | Notes |
| --- | --- | --- |
| Compositor | Hyprland **0.57+** | hyprdesk reads and writes Hyprland's Lua configuration (`hyprland.lua`) |
| Architecture | x86_64, aarch64 | Release packages are x86_64; aarch64 builds from source |
| Init and session | systemd, or OpenRC with elogind | Started by `hyprdesk start` from `hyprland.lua`; OpenRC tried on Artix and Gentoo |
| Graphics | A Vulkan or GL driver | See [NVIDIA](#nvidia) below |
| Building | Rust **1.99+**, ~4 GiB free | Only to build the repository, LYRA or myMFA |

## Distributions

Two things decide: Hyprland 0.57 or newer, and glibc 2.39 or newer for the
release packages. Checked in December 2026:

| Distribution | @VERSION@ release package | Where Hyprland 0.57 comes from |
| --- | --- | --- |
| Arch Linux, Artix | `.pkg.tar.zst` (x86_64), or `makepkg -si` with the PKGBUILD | The distribution |
| Debian sid | `.deb` (amd64) | The distribution |
| Fedora 43, 44, 45 | `.rpm` (x86_64) | A COPR, such as `nett00n/hyprland` |
| Gentoo | [`packaging/gentoo`](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/gentoo) (amd64) | hyproverlay |
| NixOS unstable | [`packaging/nix`](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/nix) (x86_64) | The distribution |

The `.deb` also installs on Debian 13, Debian testing, Ubuntu 24.04 and
26.04, and the `.rpm` is made for openSUSE too, but Hyprland 0.57 has to come
from elsewhere there. Each application (`hyprfiles`, `hyprterm`, `hyprperf`,
`hyprstore`, `hyprnote`, `hyprcalc`, `hyprdisk`) has its own package in the three formats,
and installs without the desktop.

The installer works with pacman, apt, dnf and zypper; on another
distribution, build from source with `./scripts/install_nightly_build.sh`.
hyprdesk is developed on Arch Linux, and every push is built and tested on
Ubuntu by the CI. hyprdesk is not on the AUR yet.

## Login managers

- **In the current session** mode keeps your login manager and session: Kinesis
  starts from `hyprland.lua`.
- **Full install** mode uses greetd with the Kinesis login screen, and
  declares a “hyprdesk” session that any login manager can offer. Going back
  to *in the current session* restores your previous login manager.

## freedesktop.org standards

Wherever hyprdesk can serve a freedesktop interface, it is the default:
notifications (`org.freedesktop.Notifications`, with the `Inhibit` /
`Inhibited` extension so an application can ask for silence), the tray
(`org.kde.StatusNotifierWatcher`), the polkit agent, the Secret Service
(`org.freedesktop.secrets`, through myMFA), accessibility (`org.a11y.Bus`),
the portals, default apps (`hyprdesk-mimeapps.list`) and XDG autostart.
KFiles answers `org.freedesktop.FileManager1`. A service another program
already holds is left in place until you hand it over from Settings, and an
explicit choice is never touched. `hyprdesk doctor`, in its *freedesktop
services* section, lists who holds each one.

## Portals

hyprdesk ships its own portal backend (`hyprdesk-portal`), written against
the xdg-desktop-portal 1.22 interfaces. In a hyprdesk session
(`XDG_CURRENT_DESKTOP=hyprdesk:Hyprland`), its preferences file decides which
backend serves each interface. xdg-desktop-portal-hyprland still produces
the screen-sharing stream (hyprdesk replaces its picker), and
xdg-desktop-portal-gtk stays as the fallback.

## NVIDIA

The proprietary driver works. After a driver update, reboot before starting
a new session: until then the kernel module and the libraries do not match,
and every new hyprdesk surface draws black (see
[Troubleshooting](Troubleshooting#starting)).

## Optional programs

A missing optional program only turns off its own feature; `hyprdesk doctor`
lists them. The table, with package names per distribution, is in
[Installation](Installation#optional-programs).
