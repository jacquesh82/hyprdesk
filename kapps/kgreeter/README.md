# KGreeter

The login screen of [hyprdesk](../../README.md) and `kinesis_desktop`, for
[greetd](https://git.sr.ht/~kennylevinsen/greetd). A small program of its own,
started before any session: updating or restarting the desktop never takes it down.

- **Opens any session** of `/usr/share/wayland-sessions`, not only ours. Sessions
  whose program is missing are not offered.
- **Looks like your desktop**: theme, language, keyboard and screens come from your
  session, over an image or a looping video.
- **Password or fingerprint**, through PAM.
- **On Kinesis or Hyprland**, or in a plain window under cage when neither is there,
  with a text mode as a last resort.

## Install

It comes with the desktop: choose the **full install**, or turn it on later in
**Settings → Login screen**. Your previous login manager comes back when you turn
it off or uninstall.

Without the desktop:

```sh
bash packaging/greeter/install.sh --dry-run   # what it would do, nothing changed
bash packaging/greeter/install.sh             # builds, installs and sets up greetd
```

## Try it

```sh
kgreeter --demo --window    # in a window, without greetd: nobody is logged in
```

`kgreeter --tty` asks the same questions in a text console.

The screen itself is in the desktop's library
([`src/greeter_ui.rs`](../../src/greeter_ui.rs)), where it shares themes, fonts and
PAM with the lock screen. `hyprdesk-greeter`, its name until 0.5.2, still works.

## License

GPL-3.0-or-later.
