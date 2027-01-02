[Version française](INSTALL.fr.md)

# Packages, components and mirrors

The [README](../README.md#installation) covers the installer, which is all
most people need. This page lists what the packages hold, how each piece
installs on its own, and where the optional programs come from.

## Release packages

Each release on the
[releases page](https://github.com/jacquesh82/hyprdesk/releases/latest)
carries one package for the desktop and one per application, each as `.deb` (amd64), `.rpm` (x86_64) and
`.pkg.tar.zst` (x86_64):

| Package | What it holds | Needs the desktop |
| --- | --- | --- |
| `hyprdesk` | The desktop: daemon, lock and login screens, polkit agent, portals, theme engine, file index | — |
| `hyprfiles` | KFiles, the file manager | no |
| `hyprterm` | KTerm, the terminal | no |
| `hyprperf` | KPerf, the system monitor | no |
| `hyprstore` | KStore, the software center (preview) | no |
| `hyprnote` | KNotes, the text editor | no |
| `hyprcalc` | KCalc, the calculator | no |
| `hyprdisk` (after 0.5.2) | KDisk, the disk usage analyzer | no |

Until 0.5.1, the `hyprdesk` package also held KFiles, KTerm, KPerf
and KStore, and `hyprdesk-apps` held KNotes and KCalc. **When you
update by hand, install the packages of the applications you use along with
`hyprdesk`**: updating `hyprdesk` alone removes the four it used to hold.
`scripts/update.sh` does it for you.

The packages need Hyprland 0.57 and glibc 2.39 or newer. Two more recipes
install the same release: **Gentoo**, with OpenRC or systemd
([`packaging/gentoo`](../packaging/gentoo)), and **NixOS** unstable
([`packaging/nix`](../packaging/nix)). Each release also carries
`SHA256SUMS`, its Sigstore signature, and a CycloneDX bill of materials
(`hyprdesk.cdx.json`); the installer always checks the checksum, and the
signature when `cosign` is installed. On Arch,
[`packaging/arch/PKGBUILD`](../packaging/arch/PKGBUILD) builds the release
tag with `makepkg -si`. hyprdesk is not on the AUR yet.

## Two desktops, two packages

The same code makes two desktops, each with its compositor and its package:

| | `hyprdesk` | `kinesis_desktop` |
| --- | --- | --- |
| Compositor | Hyprland, from the distribution | Kinesis, in the package |
| Session | “hyprdesk” | “kinesis_desktop” |
| Desktop settings | `~/.config/hypr/hyprdesk/settings.lua` | `~/.config/kinesis/kinesis.db` |
| Screens, keyboard, shortcuts, rules | Lua files next to `hyprland.lua` | `~/.config/kinesis/kinesis.db` |
| Programs | `/usr/bin` | `/usr/lib/kinesis_desktop`, `kinesis_desktop`, `kinesis-settings` and `kinesis` commands |
| Screen sharing | `xdg-desktop-portal-hyprland` | `xdg-desktop-portal-wlr` |
| X11 applications | through Hyprland's package | `xwayland`, recommended |
| Night light | `hyprsunset` | not yet |

They share no file: both install side by side, and the login screen offers both
sessions. On Debian and Ubuntu, where a package name cannot hold a `_`, the
second one is `kinesis-desktop`.

The installer asks which one to install (`--compositor kinesis|hyprland`),
Kinesis first. `scripts/update.sh` and `scripts/uninstall.sh` take the same
option, for a computer that has both. `kinesis_desktop` joins the releases with
0.6.0. Until then, `scripts/install_nightly_build.sh` builds the desktop and
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), at the commit
written in [`scripts/versions.sh`](../scripts/versions.sh), and installs the
same files as the package; their list, `/usr/lib/kinesis_desktop/fichiers`, is
what the uninstaller removes. Allow 8 GiB of free space and two long builds.

To make the packages yourself:

```bash
bash scripts/kinesis.sh sources ../mindlog.kinesis
scripts/package.sh --conteneur --bureaux --kinesis ../mindlog.kinesis
```

The packages land in `dist/`. `--conteneur` builds in Debian 13 (Docker), so
that they also serve older distributions; `--bureaux` leaves the applications
out. Kinesis's own installer (`session/install.sh`) also installs
`kinesis-portals.conf`: remove what it installed before you install the package
(`sudo session/install.sh --remove`).

## What gets installed

The package puts its binaries in `/usr/bin`, a
build of the repository in `~/.local/bin`: `hyprdesk` (the daemon and its
commands), `hyprdesk-lock`, `kgreeter`, `hyprdesk-polkit`,
`hyprdesk-theme-engine`, `hyprdesk-portal` (the freedesktop portals),
`hyprdesk-index` (the file index behind `:f`, MLG-465),
`hyprdesk-screensaver`, and `hyprdesk-helper` (administrator steps). Each
application adds its binary and a link: `hyprfiles`, `hyprterm`, `hyprperf`,
`hyprstore`, `hyprnote`, `hyprcalc`, `hyprdisk`. `install.sh`, `update.sh`, and
`uninstall.sh` handle them all the same way, and the install report checks
each one.

On Kinesis, everything is in `/usr/lib/kinesis_desktop` and the desktop's
program is called `kinesis_desktop` (`hyprdesk` stays there as a link).

## One application, built from source

Each has a folder under
[`packaging/`](../packaging/) with an `install.sh` for `~/.local/bin`: for
example `bash packaging/hyprfiles/install.sh` after
`cargo build --release --locked -p hyprdesk-scout`. The list, with the crate
of each, is in [`packaging/applications.tsv`](../packaging/applications.tsv). On
Arch, `makepkg -si` in [`packaging/hyprfiles/`](../packaging/hyprfiles/) or
[`packaging/hyprterm/`](../packaging/hyprterm/) builds that application alone.

## Public mirrors

KFiles, KTerm, KPerf, KNotes, KCalc, KDisk and
HyprIndex (the file index daemon, `crates/hyprdesk-index`) each have their own
repository ([kfiles](https://github.com/jacquesh82/kfiles),
[kterm](https://github.com/jacquesh82/kterm),
[kperf](https://github.com/jacquesh82/kperf),
[knotes](https://github.com/jacquesh82/knotes),
[kcalc](https://github.com/jacquesh82/kcalc),
[kdisk](https://github.com/jacquesh82/kdisk),
[hyprindex](https://github.com/jacquesh82/hyprindex)), with their
packaging and CI. This repository stays the source of truth: every
push to `main` touching them is synced by `scripts/miroir.sh`
(`.github/workflows/miroirs.yml`, manifests in `packaging/miroirs/`), one
commit per sync citing the hyprdesk commit. Issues and pull requests go here.

## Other components alone

Five more binaries run without the
hyprdesk daemon, each with its own `install.sh` and `uninstall.sh` in
`packaging/<component>/`, built from this repository or given with
`--binary`, with `--bin-dir`, `--dry-run`, and their dependencies from the
table below (offered like the installer does; root steps through `pkexec`
or `sudo`):

| Component | Folder | Runs without the daemon | What the script sets up |
| --- | --- | --- | --- |
| Lock screen, `hyprdesk-lock` | [`packaging/lock/`](../packaging/lock/) | yes: default colors and wallpaper (the daemon's `lock.json` is absent) | the binary, `/etc/pam.d/hyprdesk-lock` (never overwritten); prints the `hl.bind` and `hypridle` lines; PKGBUILD |
| Login screen, `kgreeter` | [`packaging/greeter/`](../packaging/greeter/) | yes: greetd starts it before any session, and it opens any session | root copies in `/usr/local/bin` of `kgreeter` and of `hyprdesk`, used only as the `greeter setup` tool (the daemon is never started); greetd, `/etc/greetd`, PAM, the switch at next boot (`--no-enable` skips it) |
| Polkit agent, `hyprdesk-polkit` | [`packaging/polkit/`](../packaging/polkit/) | yes, with its own user service or a line of `hyprland.lua` (the daemon supervises it otherwise) | the binary, `hyprdesk-polkit.service`, enabled and started; it steps aside when hyprdesk is installed; PKGBUILD |
| Theme engine, `hyprdesk-theme-engine` | [`packaging/theme-engine/`](../packaging/theme-engine/) | yes: a command line, no Lua, no iced | the binary only; PKGBUILD |
| Portal, `hyprdesk-portal` | [`packaging/portal/`](../packaging/portal/) | yes (MLG-462): it draws its own cards, file dialog and Quick Look included, at the default theme; only Wallpaper needs the desktop | the binary, its D-Bus activation, `hyprdesk.portal` (without Wallpaper), the preferences of the session's desktop (`~/.config/xdg-desktop-portal/<desktop>-portals.conf`, only when missing), then the portal restarted when no request is pending; PKGBUILD |

When the hyprdesk package is installed, the scripts stop: it already
provides these binaries. `scripts/install.sh` installs everything as
before, and takes over a standalone polkit agent installed earlier.

## Optional dependencies

They come from one table,
[`packaging/dependances.tsv`](../packaging/dependances.tsv): one line per
program, with the feature it serves and its package on each distribution.

| Program     | Feature                        | Arch                | Debian, Ubuntu     | Fedora             | openSUSE        |
| ----------- | ------------------------------ | ------------------- | ------------------ | ------------------ | --------------- |
| `restic`    | Backup                         | `restic`            | `restic`           | `restic`           | `restic`        |
| `tesseract` | Live Text (OCR)                | `tesseract`         | `tesseract-ocr`    | `tesseract`        | `tesseract-ocr` |
| `soffice`   | Quick Look of office documents | `libreoffice-fresh` | `libreoffice-core` | `libreoffice-core` | `libreoffice`   |

The installer and `update.sh` read it and offer what is missing
(`--optional-deps ask|all|none`). On Arch, a package outside the official
repositories comes with its `yay -S` or `paru -S` line when one of them is
installed. `hyprdesk doctor`
and the packages' dependency lists follow the same table. A missing program
only turns off its own feature.
