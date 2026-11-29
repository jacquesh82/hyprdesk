#!/usr/bin/env bash
# Retire l'écran de verrouillage posé par packaging/lock/install.sh
# (MLG-461) : hyprdesk-lock de ~/.local/bin (--bin-dir, --prefix), et
# /etc/pam.d/hyprdesk-lock en root, seulement s'il est resté celui du dépôt
# (une pile modifiée est gardée) et que hyprdesk lui-même n'est pas installé
# (il s'en sert aussi). --keep-pam : la pile reste. --dry-run : dit ce qui
# serait fait. Les lignes de hyprland.lua et de hypridle.conf, posées à la
# main, sont à retirer à la main.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

PAM=1
comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do
    case "$a" in
        --keep-pam) PAM=0 ;;
        *) comp_unknown "$a" ;;
    esac
done

comp_banner "hyprdesk-lock" "Retrait de l'écran de verrouillage." "Removing the lock screen."
hd_step "🗑" "Fichiers" "Files"
if [[ -x "$COMP_BIN_DIR/hyprdesk" ]]; then
    hd_note "$(hyprdesk_t "gardé : hyprdesk est installé dans ${COMP_BIN_DIR/#$HOME/\~} et s'en sert (scripts/uninstall.sh le retire avec lui)" "kept: hyprdesk is installed in ${COMP_BIN_DIR/#$HOME/\~} and uses it (scripts/uninstall.sh removes it with hyprdesk)")"
    exit 0
fi
comp_remove "$COMP_BIN_DIR/hyprdesk-lock"

pam=/etc/pam.d/hyprdesk-lock
if ((PAM)) && [[ -e "$pam" ]]; then
    src="$(hyprdesk_lock_pam_source)"
    if [[ -x "$COMP_SYSTEM_BIN/hyprdesk" ]]; then
        hd_note "$(hyprdesk_t "$pam gardé : hyprdesk est installé et s'en sert" "$pam kept: hyprdesk is installed and uses it")"
    elif [[ -z "$src" ]] || ! cmp -s "$src" "$pam"; then
        hd_note "$(hyprdesk_t "$pam gardé : modifié depuis la pose" "$pam kept: changed since it was installed")"
    else
        comp_root_act "$(hyprdesk_t "pile PAM du verrouillage retirée" "lock screen PAM stack removed") ($pam)" rm -f -- "$pam" \
            || hd_warn "$(hyprdesk_t "$pam non retiré : sudo rm $pam" "$pam not removed: sudo rm $pam")"
    fi
fi
hd_note "$(hyprdesk_t "à retirer à la main : la ligne hyprdesk-lock de hyprland.lua (raccourci) et de hypridle.conf (lock_cmd)" "to remove by hand: the hyprdesk-lock line in hyprland.lua (shortcut) and hypridle.conf (lock_cmd)")"
