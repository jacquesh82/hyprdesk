#!/bin/sh
# Après installation du paquet hyprdesk Arch construit par nfpm (scripts/package.sh) ;
# même message que hyprdesk.install du PKGBUILD. Pas de fc-cache : hook de fontconfig.
cat <<'MSG'
hyprdesk is installed. Two modes, your choice:
  Inside Hyprland: your Hyprland session and login manager stay.
    hl.exec_cmd("hyprdesk start")   in hl.on("hyprland.start", …) of hyprland.lua
    hyprdesk snippet                (this line and the others, ready to copy)
  Full desktop: the same, plus the hyprdesk login screen (needs greetd and cage).
    sudo hyprdesk greeter setup enable
  Mode shown by hyprdesk doctor: hyprdesk config set install_mode hyprland|full
Or, from the repository: ./scripts/install.sh --mode full|hyprland does all of it
(under Wayland, without options: the hyprdesk install assistant).
Applications, one package each: hyprfiles hyprterm hyprperf hyprstore hyprnote hyprcalc hyprdisk
Optional dependencies (idle, network, screenshots…): hyprdesk doctor
Network, Bluetooth and power widgets of the bar (hidden without their programs):
    sudo pacman -S --needed networkmanager bluez bluez-utils power-profiles-daemon python-gobject brightnessctl
  then enable their services; keep a single network manager running.
MSG
