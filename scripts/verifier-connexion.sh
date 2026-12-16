#!/usr/bin/env bash
# Essai de la lecture du gestionnaire de connexion (scripts/deps.sh) sur de
# fausses machines, lancé par scripts/verify.sh. Les mêmes cas que les tests
# de crates/hyprdesk-hote : les deux lectures doivent dire la même chose.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
d="$(mktemp -d)"
trap 'rm -rf -- "$d"' EXIT
fails=0

# machine <nom> <systemd|openrc|rien> : une racine vide, et celle de l'essai.
machine() {
    HYPRDESK_RACINE="$d/$1"
    mkdir -p "$HYPRDESK_RACINE"/etc/{systemd/system,init.d,conf.d,runlevels/default,greetd}
    case "$2" in
        systemd) mkdir -p "$HYPRDESK_RACINE/run/systemd/system" ;;
        openrc) mkdir -p "$HYPRDESK_RACINE/run/openrc" ;;
    esac
}
niveau() { ln -s "/etc/init.d/$1" "$HYPRDESK_RACINE/etc/runlevels/default/$1"; }
# attendu <gestionnaire ou vide> <oui|non : l'écran est celui de hyprdesk>
attendu() {
    local dm ours=non
    dm="$(hyprdesk_dm)"
    hyprdesk_greeter_ours && ours=oui
    [[ "$dm" == "$1" && "$ours" == "$2" ]] && return 0
    printf 'KO %s : « %s », %s ; attendu « %s », %s\n' "${HYPRDESK_RACINE##*/}" "$dm" "$ours" "$1" "$2" >&2
    fails=$((fails + 1))
}
conf() { printf '# Écrit par hyprdesk\n[default_session]\ncommand = "%s"\n' "$1" > "$HYPRDESK_RACINE/etc/greetd/config.toml"; }
notre="env LANG=C start-hyprland -- --config /etc/greetd/hyprdesk-hyprland.lua"

machine systemd systemd
attendu "" non
lien="$HYPRDESK_RACINE/etc/systemd/system/display-manager.service"
ln -s /usr/lib/systemd/system/gdm.service "$lien"
attendu gdm non
ln -sf /usr/lib/systemd/system/greetd.service "$lien"
conf tuigreet
attendu greetd non
conf "$notre"
attendu greetd oui

machine artix openrc
conf "$notre"
printf 'depend() {\n\tprovide xdm display-manager\n}\n' > "$HYPRDESK_RACINE/etc/init.d/monecran"
printf '# provide display-manager\nbefore display-manager\n' > "$HYPRDESK_RACINE/etc/init.d/autre"
niveau autre
attendu "" non
niveau greetd
attendu greetd oui
# Bascule restée à mi-chemin : l'ancien est rendu.
niveau monecran
attendu monecran non
rm "$HYPRDESK_RACINE/etc/runlevels/default/monecran"
niveau ly
attendu ly non

machine gentoo openrc
conf "$notre"
: > "$HYPRDESK_RACINE/etc/init.d/display-manager"
reglage="$HYPRDESK_RACINE/etc/conf.d/display-manager"
printf 'CHECKVT=7\n#DISPLAYMANAGER="xdm"\nDISPLAYMANAGER="GDM" # le mien\n' > "$reglage"
attendu "" non
niveau display-manager
attendu gdm non
printf 'DISPLAYMANAGER=greetd\n' > "$reglage"
attendu greetd oui

machine autre rien
conf "$notre"
niveau greetd
attendu "" non
hyprdesk_greeter_probe ""
[[ "$HYPRDESK_GREETER" == unavailable && -n "$HYPRDESK_GREETER_WHY" ]] \
    || { echo "KO sans init : écran de connexion proposé" >&2; fails=$((fails + 1)); }

((fails == 0)) || exit 1
echo "gestionnaire de connexion : scripts conformes"
