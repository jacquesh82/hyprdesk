#!/usr/bin/env bash
# Retire l'écran de connexion posé par packaging/greeter/install.sh
# (MLG-461). D'abord le gestionnaire de connexion d'avant rétabli
# (greeter setup restore, en root, activé avant que greetd soit coupé) :
# s'il ne peut pas l'être, rien d'autre n'est touché, pour ne jamais laisser
# la machine sans écran de connexion. Puis les copies root de
# /usr/local/bin : hyprdesk-greeter, et hyprdesk sauf si hyprdesk est
# installé pour l'utilisateur (il s'en sert pour ses gestes root). Les
# fichiers de /etc/greetd restent (greetd coupé, ils ne servent plus).
# --dry-run : dit ce qui serait fait.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do comp_unknown "$a"; done
ROOT_DIR=/usr/local/bin

comp_banner "hyprdesk-greeter" "Retrait de l'écran de connexion." "Removing the login screen."
hd_step "🖥" "Gestionnaire de connexion" "Display manager"
dm=""
[[ -L /etc/systemd/system/display-manager.service ]] \
    && dm="$(basename "$(readlink -f /etc/systemd/system/display-manager.service)")"
if [[ "$dm" == greetd.service ]] && grep -qs hyprdesk /etc/greetd/config.toml; then
    if ! hyprdesk_root_owned "$ROOT_DIR/hyprdesk"; then
        hd_ko "$(hyprdesk_t "$ROOT_DIR/hyprdesk absent ou pas à root : gestionnaire d'avant non rétabli, rien n'est retiré" "$ROOT_DIR/hyprdesk missing or not root-owned: previous display manager not restored, nothing removed")"
        exit 1
    fi
    comp_root_act "$(hyprdesk_t "retour au gestionnaire de connexion d'avant" "back to the previous display manager")" \
        "$ROOT_DIR/hyprdesk" greeter setup restore || {
        hd_ko "$(hyprdesk_t "gestionnaire d'avant non rétabli (aucun autre installé ?) : rien n'est retiré" "previous display manager not restored (none other installed?): nothing removed")"
        hd_cmd "sudo $ROOT_DIR/hyprdesk greeter setup restore"
        exit 1
    }
    ((COMP_DRY)) || hd_note "$(hyprdesk_t "redémarrer pour le retrouver : systemctl reboot" "reboot to get it back: systemctl reboot")"
else
    hd_ok "$(hyprdesk_t "l'écran de hyprdesk n'est pas en place${dm:+ ($dm)} : rien à rendre" "the hyprdesk screen is not in place${dm:+ ($dm)}: nothing to give back")"
fi

hd_step "🗑" "Copies root" "Root copies"
rm_root() {
    [[ -e "$1" ]] || return 0
    comp_root_act "$(hyprdesk_t "retiré :" "removed:") $1" rm -f -- "$1" \
        || hd_warn "$(hyprdesk_t "$1 non retiré : sudo rm $1" "$1 not removed: sudo rm $1")"
}
rm_root "$ROOT_DIR/hyprdesk-greeter"
if [[ -x "$HOME/.local/bin/hyprdesk" ]]; then
    hd_note "$(hyprdesk_t "$ROOT_DIR/hyprdesk gardé : hyprdesk est installé et s'en sert (scripts/uninstall.sh le retire)" "$ROOT_DIR/hyprdesk kept: hyprdesk is installed and uses it (scripts/uninstall.sh removes it)")"
else
    rm_root "$ROOT_DIR/hyprdesk"
fi
