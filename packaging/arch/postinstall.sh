#!/bin/sh
# Après installation du paquet hyprdesk Arch construit par nfpm (scripts/package.sh) ;
# même message que hyprdesk.install du PKGBUILD. Pas de fc-cache : hook de fontconfig.
cat <<'MSG'
hyprdesk is installed. Two modes, your choice:
  Inside Hyprland: your Hyprland session and login manager stay.
    systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE
    systemctl --user enable --now hyprdesk.service
    hyprdesk snippet   (hyprland.lua lines: start at login, SUPER + D)
  Full desktop: the same, plus the hyprdesk login screen (needs greetd and cage).
    sudo hyprdesk greeter setup enable
  Mode shown by hyprdesk doctor: hyprdesk config set install_mode hyprland|full
Or, from the repository: ./scripts/install.sh --mode full|hyprland does all of it
(under Wayland, without options: the hyprdesk install assistant).
Optional dependencies (idle, network, screenshots…): hyprdesk doctor
MSG
