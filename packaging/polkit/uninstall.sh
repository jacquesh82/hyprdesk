#!/usr/bin/env bash
# Retire l'agent polkit posé par packaging/polkit/install.sh (MLG-461) : le
# service utilisateur (arrêté, désactivé), son unit, et hyprdesk-polkit de
# ~/.local/bin (--bin-dir, --prefix), sauf si hyprdesk y est installé (son
# démon s'en sert). --dry-run : dit ce qui serait fait.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do comp_unknown "$a"; done

comp_banner "hyprdesk-polkit" "Retrait de l'agent polkit." "Removing the polkit agent."
hd_step "⚙" "Service" "Service"
unit="$(comp_unit_dir)/hyprdesk-polkit.service"
if [[ -e "$unit" ]]; then
    if [[ -z "$COMP_PREFIX" ]]; then
        comp_act "$(hyprdesk_t "service arrêté et désactivé" "service stopped and disabled")" \
            systemctl --user disable --now hyprdesk-polkit.service || true
    fi
    comp_remove "$unit"
    [[ -n "$COMP_PREFIX" ]] || ((COMP_DRY)) || systemctl --user daemon-reload 2>/dev/null || true
else
    hd_ok "$(hyprdesk_t "pas de service à retirer" "no service to remove")"
fi
hd_step "🗑" "Fichiers" "Files"
if [[ -x "$COMP_BIN_DIR/hyprdesk" ]]; then
    hd_note "$(hyprdesk_t "hyprdesk-polkit gardé : hyprdesk est installé et son démon s'en sert" "hyprdesk-polkit kept: hyprdesk is installed and its daemon uses it")"
else
    comp_remove "$COMP_BIN_DIR/hyprdesk-polkit"
fi
