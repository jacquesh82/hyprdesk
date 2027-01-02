# KCalc

A calculator for Linux, written in Rust with iced: standard, or scientific
with graphs.

![Scientific mode: the keys and the history on the left, three functions drawn in different colors on the right](screenshots/scientific.png)

- **Write it as you think it**: `2π`, `3(1+2)`, `√9`, `5!`, `200+10%`. The
  result shows while you type, and Enter keeps it in the history.
- **Scientific**: trigonometry in degrees or radians, hyperbolic functions,
  logarithms in any base, powers, roots, factorials, combinations.
- **Graph, next to the keys**: type an expression with `x`, press Enter, and it
  is drawn. Up to six functions. Drag to move, scroll to zoom (one
  axis at a time with Shift or Ctrl), point at a curve to read its
  coordinates. Curves are cut where the function jumps: no false vertical line
  in `tan(x)` or `1/x`.
- **Fits any window**: keys keep a comfortable size, and the graph and the
  history take the rest. In a small window, the Graph button swaps the keys for
  the curves.
- **Honest results**: `0.1 + 0.2 − 0.3` is 0, `sin(180°)` is 0, `tan(90°)` is
  an error. 12 digits are shown, and the next operation uses the full
  precision.
- **In the terminal too**: `hyprcalc '2*(3+4)'` prints 14.

![Standard mode](screenshots/standard.png)

KCalc is part of **[hyprdesk](https://github.com/jacquesh82/hyprdesk)**, a
desktop for [Hyprland](https://hyprland.org) and for
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), and takes its colors
when that desktop is there. It also runs on its own, in any Linux Wayland or X11
session.

The others of the family: [KFiles](https://github.com/jacquesh82/kfiles) · [KTerm](https://github.com/jacquesh82/kterm) · [KNotes](https://github.com/jacquesh82/knotes) · [KDisk](https://github.com/jacquesh82/hyprdesk/tree/main/packaging/miroirs/hyprdisk) · [KPerf](https://github.com/jacquesh82/kperf) · [KStore](https://github.com/jacquesh82/hyprdesk/tree/main/kapps/kstore) · [HyprIndex](https://github.com/jacquesh82/hyprindex).

> **This repository is a mirror.** KCalc is developed in the hyprdesk
> repository (`kapps/kcalc`), which is the source of truth, and synced here
> by `scripts/miroir.sh`; the synced commit is in [`HYPRDESK_SYNC`](HYPRDESK_SYNC).
> Please open issues and pull requests on
> [hyprdesk](https://github.com/jacquesh82/hyprdesk/issues).

## Install

Packages for Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`) and Arch
Linux (`.pkg.tar.zst`) come with each
[hyprdesk release](https://github.com/jacquesh82/hyprdesk/releases/latest): take the one named
`hyprcalc`; it does not need the desktop.

From source, with Rust 1.99 or later:

```sh
cargo build --release --locked -p hyprdesk-calc
bash packaging/hyprcalc/install.sh        # ~/.local: binary, hyprcalc link, menu entry, icon
```

`bash packaging/hyprcalc/uninstall.sh` removes it.

## Use

```sh
hyprcalc                                # the window, in the last mode used
hyprcalc --mode scientific              # standard, scientific, graph (curves first)
hyprcalc --plot 'x^2-1' --plot 'sin(x)' # draw functions
hyprcalc '2*(3+4)'                      # print the result, no window
hyprcalc --rad 'sin(pi/6)'              # angles in radians (degrees otherwise)
```

| | |
|---|---|
| Operators | `+ - * / ^ mod`, `!`, `%`, `²`, `³` (also `× ÷ − √ ∛`) |
| Angles | `sin cos tan asin acos atan`, `sinh cosh tanh asinh acosh atanh` |
| Logarithms | `ln`, `log` (base 10, or `log(x, b)`), `log2`, `exp` |
| Others | `sqrt cbrt abs floor ceil round min max ncr npr` |
| Constants | `pi`, `e`, `tau`, `phi`; `ans` is the last result |

In French, the comma is the decimal separator and `;` separates arguments. The
graph always uses radians. Calculations use 64-bit floating point.

The history and functions are kept in `~/.local/state/hyprcalc/etat.json`. The
interface follows `HYPRDESK_LANG` (`fr` or `en`), or the system language.

The calculation engine is a library without dependencies
(`kapps/kcalc`, without its default features).

## License

GPL-3.0-or-later. The Mindlog font is under the SIL Open Font License
(`assets/fonts/mindlog/OFL.txt`).
