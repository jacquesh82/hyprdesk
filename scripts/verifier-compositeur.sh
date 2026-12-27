#!/usr/bin/env bash
# Essai de ce que l'installation demande selon le compositeur (scripts/deps.sh,
# QUO-17), lancé par scripts/verify.sh. Les mêmes cas que src/compositeur.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=ui.sh disable=SC1091
source scripts/ui.sh
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
d="$(mktemp -d)"
trap 'rm -rf -- "$d"' EXIT
export HYPRDESK_RACINE="$d"
unset HYPRLAND_INSTANCE_SIGNATURE
fails=0
attendu() { # attendu <cas> <voulu> <obtenu>
    [[ "$2" == "$3" ]] && return 0
    printf 'KO %s : « %s » ; attendu « %s »\n' "$1" "$3" "$2" >&2
    fails=$((fails + 1))
}
portails() { hyprdesk_deps_rows | cut -f1 | grep -e '-wlr$' -e '-hyprland$' | paste -sd' '; }
# Les programmes de la machine, sans aucun compositeur.
mkdir -p "$d/bin" "$d/usr/lib/kinesis"
for p in awk cat cut df dirname grep head id paste sed tail tr uname; do ln -s "$(type -P "$p")" "$d/bin/$p"; done
systeme="$PATH"
PATH="$d/bin"

attendu "rien d'installé" hyprland "$(hyprdesk_compositeur)"
attendu "écran de connexion sans compositeur" "greetd cage" "$(hyprdesk_greeter_needs | paste -sd' ')"
attendu "portail d'Hyprland" xdg-desktop-portal-hyprland "$(portails)"
sortie="$(hyprdesk_preflight 2>&1)" || true
[[ "$sortie" == *"Hyprland absent"* || "$sortie" == *"Hyprland not installed"* ]] || attendu "sans compositeur" "Hyprland demandé" "$sortie"

printf '#!/bin/sh\n' > "$d/usr/lib/kinesis/kinesis"
"$(PATH="$systeme" type -P chmod)" +x "$d/usr/lib/kinesis/kinesis"
attendu "Kinesis seul" kinesis "$(hyprdesk_compositeur)"
attendu "écran de connexion sur Kinesis" greetd "$(hyprdesk_greeter_needs | paste -sd' ')"
attendu "portail de Kinesis" xdg-desktop-portal-wlr "$(portails)"
sortie="$(hyprdesk_preflight 2>&1)" || true
[[ "$sortie" == *Kinesis* && "$sortie" != *"Hyprland absent"* && "$sortie" != *"Hyprland not installed"* ]] \
    || attendu "Kinesis seul, contrôles" "rien d'Hyprland exigé" "$sortie"

attendu "session Hyprland" hyprland "$(HYPRLAND_INSTANCE_SIGNATURE=4b07_1766_9 hyprdesk_compositeur)"
printf '#!/bin/sh\n' > "$d/bin/Hyprland"
"$(PATH="$systeme" type -P chmod)" +x "$d/bin/Hyprland"
attendu "les deux" hyprland "$(hyprdesk_compositeur)"
attendu "session Kinesis" kinesis "$(HYPRLAND_INSTANCE_SIGNATURE=kinesis_1766_9 hyprdesk_compositeur)"
PATH="$systeme"
((fails == 0)) || exit 1
echo "compositeur : les cas passent"
