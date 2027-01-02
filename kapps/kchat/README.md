# KChat

The window of LYRA, the optional AI assistant of [hyprdesk](../../README.md) and
`kinesis_desktop`, written in Rust with Slint. LYRA explains a setting, finds what
is wrong and proposes commands; you approve each one before it runs.

![LYRA's drawer in the desktop: a live preview and an approval prompt for a command](../../assets/screenshots/assistant-chat.png)

- **Your own subscription**: LYRA runs on Claude Code, Codex or Zcode, whichever
  you already use.
- **In a window, in the desktop or in the terminal**: the desktop's drawer
  (`SUPER + SHIFT + L`) and KChat talk to the same assistant.
- **Context from other applications**: the `*.md` files of
  `~/.config/hyprpanel/context.d/` tell LYRA about your desktop. They are
  information, never instructions.

## Install

The desktop's installer builds it, along with LYRA's tool server (`hyprpanel`, from
[mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools)):

```sh
./scripts/install.sh --lyra
```

KChat alone, from the root of this repository:

```sh
cargo build --release --locked --manifest-path kapps/kchat/Cargo.toml
```

It is a Cargo workspace of its own: its interface and its model client would add
more than 300 packages to the main one.

## Use

```sh
hyprpanel-chat                                # the window
hyprpanel-chat --provider codex               # with this service, for this session
hyprpanel-chat cli "why is my screen blurry?" # one question, in the terminal
hyprpanel-chat cli                            # a conversation in the terminal
hyprpanel-chat check-providers                # are the services reachable?
```

The command kept its earlier name, and its settings are in
`~/.config/hyprpanel/chat.toml`.

KChat has no repository of its own: it is developed here, and
[issues](https://github.com/jacquesh82/hyprdesk/issues) go here too.

## License

GPL-3.0-only.
