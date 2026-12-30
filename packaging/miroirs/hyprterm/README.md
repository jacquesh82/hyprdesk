# HyprTerm

A terminal emulator for Wayland and Windows, written in Rust with [iced](https://iced.rs).
Its engine is a port of [kitty](https://sw.kovidgoyal.net/kitty/)'s core:
escape codes, the kitty keyboard protocol, wide characters and emoji,
scrollback reflowed on resize, hyperlinks, shell integration marks. The
application provides tabs, panes like kitty and a right-click menu.

![HyprTerm: three tabs in the title bar, a shell and vim side by side](screenshots/tabs-and-panes.png)

HyprTerm is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
complete desktop environment for Hyprland built on the
[freedesktop.org](https://www.freedesktop.org) standards. It also runs on
its own on any Wayland desktop and on Windows 11 x64. When
hyprdesk is there, HyprTerm follows its theme live (16 ANSI colors, accent,
font) and its `SUPER + Return` shortcut opens it.

> **This repository is a mirror.** HyprTerm is developed in the hyprdesk
> repository (`crates/hyprdesk-term`, `crates/hyprterm-*`), which is the
> source of truth. Every push to hyprdesk's `main` that touches HyprTerm is
> synced here by `scripts/miroir.sh`; the synced commit is in
> [`HYPRDESK_SYNC`](HYPRDESK_SYNC). Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Windows 11 x64

Download [hyprterm-windows-x64.exe](https://github.com/jacquesh82/kinesis-term/releases/latest/download/hyprterm-windows-x64.exe) from the
[latest release](https://github.com/jacquesh82/kinesis-term/releases/latest) and open it. HyprTerm starts Windows PowerShell by default and supports tabs, split panes and scrollback.

```powershell
.\hyprterm-windows-x64.exe -d "$env:USERPROFILE\Documents"
.\hyprterm-windows-x64.exe -e cmd.exe
.\hyprterm-windows-x64.exe -e pwsh.exe
.\hyprterm-windows-x64.exe -e wsl.exe
```

`pwsh.exe` and `wsl.exe` require PowerShell 7 or WSL respectively. Use the
`+` button or Ctrl+Shift+T to open a tab. Each launch from a shortcut or
shell opens its own HyprTerm instance. Moving tabs and panes between
windows by dragging is available on Hyprland.

## Linux integration

HyprTerm follows the freedesktop.org conventions, like the desktop around it:

- a **desktop entry** and **AppStream** metainfo
  (`io.github.jacquesh82.HyprTerm`);
- the **XDG base directories** for its configuration and state;
- `--default` adds it to `xdg-terminals.list`, so `xdg-terminal-exec` and
  every *Open in terminal* start HyprTerm;
- hyperlinks (OSC 8) open with your default app through `xdg-open`, and the
  folder the shell announces (OSC 7) is where new tabs and panes start;
- Ctrl + click on a file path shows it in HyprFiles (the folder opened, a
  file selected), even when the output broke it across lines; relative paths
  resolve from the shell's folder, a `:line:column` suffix is ignored.
  Without HyprFiles, the default file manager opens the folder.

## Install on Linux

```sh
curl -fsSL https://raw.githubusercontent.com/jacquesh82/kinesis-term/main/install.sh | bash
```

It installs the latest release under `~/.local` (or builds from source when
there is none for your machine). Add `-s -- --default` after `bash` to make
HyprTerm your default terminal; `-s -- --uninstall` removes it again.

From a release by hand: download `hyprterm-<version>-x86_64-linux.tar.gz` and copy
its `usr/` tree under `/usr` or `~/.local`.

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-term
bash packaging/hyprterm/install.sh            # ~/.local/bin/hyprterm
bash packaging/hyprterm/install.sh --default  # also the default terminal (xdg-terminals.list)
```

Arch Linux:

```sh
cd packaging/hyprterm && makepkg -si
```

`kitty-terminfo` is recommended: with it, programs see `TERM=xterm-kitty` and
use kitty's protocols.

## Use on Linux

```
hyprterm                  a window with your shell
hyprterm -d ~/project     in this folder
hyprterm -e htop          this program instead of the shell (--hold keeps the window)
hyprterm --tab            a tab in the last window
```

![Right-click menu: copy, paste, split, close, new tab or window](screenshots/context-menu.png)

Tabs and panes move with the mouse. Drag a tab along the bar to reorder it,
out of the bar to open it in a new window, or onto another HyprTerm window:
near a pane's edge it splits that pane on that side, in the middle or in the
bar it becomes a tab, and the target shows where it will go. Each pane of a
split tab has a ⠿ grip in its top-right corner that moves that pane alone,
within its window or to another one. Programs keep running. On Hyprland the
target window is found through its IPC; elsewhere a dragged tab is detached.

Shortcuts are kitty's and gnome-terminal's; see
[docs/hyprterm/README.md](docs/hyprterm/README.md) (in French).

## Code signing policy

For releases carrying a SignPath signature, free code signing is provided by
[SignPath.io](https://signpath.io/), with a certificate from the
[SignPath Foundation](https://signpath.org/). The HyprTerm maintainer
[@jacquesh82](https://github.com/jacquesh82) commits and reviews changes and
approves each signing request.

HyprTerm processes terminal input and output locally. The app opens links
through the system handler at the user's request. Programs run in the terminal
manage their own network connections.

GitHub Actions builds the executable from the tagged source on a GitHub-hosted
Windows runner. It verifies the timestamped Authenticode signature and
computes the SHA-256 checksum of the signed file before publishing it.

<details>
<summary>SignPath setup for maintainers</summary>

- In SignPath, configure the GitHub origin for `jacquesh82/kinesis-term`, workflow
  `.github/workflows/ci.yml`, with origin verification and manual release
  approval. Use the [artifact configuration](.github/signpath/artifact-configuration.xml)
  as the project's default. It checks the executable name, product name and
  version before signing.
- In the mirror's GitHub Actions settings, set `SIGNPATH_ORGANIZATION_ID`,
  `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG` as variables.
  Store the token for a SignPath CI user with submitter access as the
  `SIGNPATH_API_TOKEN` Actions secret.
- Dispatch the workflow manually to build a candidate with Windows metadata.
  Push a release tag that matches the Cargo package version to request
  production signing. Approve the request in SignPath within four hours,
  while the workflow is waiting. The Windows signature is required for the
  release.

</details>

## License

GPL-3.0. The engine (`crates/hyprterm-vt`) is ported from kitty, GPL-3.0
only, and keeps Kovid Goyal's copyright notices. The Mindlog and Mindlog
Terminal fonts are under the SIL Open Font License 1.1.
