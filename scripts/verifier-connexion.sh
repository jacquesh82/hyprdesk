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

# consoles <lignes attendues de hyprdesk_autologin, jointes par « ; »>
consoles() {
    local lu
    lu="$(hyprdesk_autologin | paste -sd';')"
    [[ "$lu" == "$1" ]] && return 0
    printf 'KO %s : consoles « %s » ; attendu « %s »\n' "${HYPRDESK_RACINE##*/}" "$lu" "$1" >&2
    fails=$((fails + 1))
}
# comptes : lea lance Hyprland depuis son profil, tom non.
comptes() {
    mkdir -p "$HYPRDESK_RACINE"/home/{lea,tom}
    printf 'lea:x:1000:1000::/home/lea:/bin/bash\ntom:x:1001:1001::/home/tom:/bin/bash\n' > "$HYPRDESK_RACINE/etc/passwd"
    # shellcheck disable=SC2016 # écrit tel quel
    echo '[ "$(tty)" = /dev/tty1 ] && exec start-hyprland' > "$HYPRDESK_RACINE/home/lea/.bash_profile"
    echo '# exec Hyprland' > "$HYPRDESK_RACINE/home/tom/.profile"
}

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
# ecran <oui|non : il vient de Kinesis> <oui|non : à remplacer par KGreeter>
ecran() {
    local k=non p=non
    hyprdesk_greeter_chez_kinesis && k=oui
    hyprdesk_greeter_perime && p=oui
    [[ "$k" == "$1" && "$p" == "$2" ]] && return 0
    printf 'KO %s : écran chez Kinesis « %s », à remplacer « %s » ; attendu « %s », « %s »\n' "${HYPRDESK_RACINE##*/}" "$k" "$p" "$1" "$2" >&2
    fails=$((fails + 1))
}
porte() { printf -- '-- /usr/lib/kinesis_desktop/kgreeter\nhl.exec_cmd("sh -c %s")\n' "'$1; fin'" > "$HYPRDESK_RACINE/etc/greetd/hyprdesk-hyprland.lua"; }
porte "/usr/bin/hyprdesk greeter"
ecran non non # Kinesis absent
mkdir -p "$HYPRDESK_RACINE/usr/lib/kinesis_desktop"
install -m755 /dev/null "$HYPRDESK_RACINE/usr/lib/kinesis_desktop/kgreeter"
ecran non oui
porte /usr/lib/kinesis_desktop/hyprdesk-greeter
ecran oui oui
porte /usr/lib/kinesis_desktop/kgreeter
ecran oui non
conf tuigreet
ecran non non
conf "$notre"

comptes
unites="$HYPRDESK_RACINE/etc/systemd/system"
mkdir -p "$unites"/getty.target.wants "$unites"/getty@tty{1,2,3}.service.d
for n in 1 2; do
    ln -s /usr/lib/systemd/system/getty@.service "$unites/getty.target.wants/getty@tty$n.service"
done
for n in 1 3; do
    # shellcheck disable=SC2016 # écrit tel quel
    printf '[Service]\nExecStart=\nExecStart=-/sbin/agetty --autologin lea --noclear %%I $TERM\n' \
        > "$unites/getty@tty$n.service.d/auto.conf"
done
# tty1 est celui de greetd, qui arrête sa console ; tty3 ne part pas seul.
consoles ""
cp "$unites/getty@tty1.service.d/auto.conf" "$unites/getty@tty2.service.d/auto.conf"
consoles "tty2 lea /etc/systemd/system/getty@tty2.service.d/auto.conf"

machine artix openrc
comptes
printf 'agetty_options="--autologin lea --noclear"\n' > "$HYPRDESK_RACINE/etc/conf.d/agetty.tty1"
printf 'agetty_options="-a tom"\n' > "$HYPRDESK_RACINE/etc/conf.d/agetty.tty2"
printf '#agetty_options="--autologin lea"\n' > "$HYPRDESK_RACINE/etc/conf.d/agetty.tty3"
consoles ""
niveau agetty.tty1
niveau agetty.tty2
niveau agetty.tty3
consoles "tty1 lea /etc/conf.d/agetty.tty1"
rm "$HYPRDESK_RACINE"/etc/runlevels/default/agetty.tty*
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
comptes
printf '#c1:12345:respawn:/sbin/agetty -a lea 38400 tty1 linux\nc2:2345:respawn:/sbin/agetty -a lea 38400 tty2 linux\nc3:2345:respawn:/sbin/agetty 38400 tty3 linux\n' \
    > "$HYPRDESK_RACINE/etc/inittab"
consoles "tty2 lea /etc/inittab"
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
