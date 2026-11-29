#!/usr/bin/env bash
# Retire le portail posé par packaging/portal/install.sh (MLG-462) : le
# service utilisateur (arrêté, désactivé) et son unit, l'activation D-Bus,
# la déclaration hyprdesk.portal, les préférences <bureau>-portals.conf
# tant qu'elles portent la marque du script en tête (sinon gardées), puis
# le frontend relancé sans demande en cours, et hyprdesk-portal de
# ~/.local/bin (--bin-dir, --prefix). Rien n'est retiré quand hyprdesk est
# installé : le portail fait partie de son installation (scripts/uninstall.sh
# le retire avec lui). --dry-run : dit ce qui serait fait.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"
# shellcheck source=portail.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/portail.sh"

comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do comp_unknown "$a"; done

comp_banner "hyprdesk-portal" "Retrait du portail." "Removing the portal."
if [[ -z "$COMP_PREFIX" ]] && { systemctl --user -q is-enabled hyprdesk.service 2>/dev/null || [[ -x "$COMP_BIN_DIR/hyprdesk" ]]; }; then
    hd_ok "$(hyprdesk_t "hyprdesk est installé : le portail fait partie de son installation, rien à retirer ici (scripts/uninstall.sh)" "hyprdesk is installed: the portal is part of its installation, nothing to remove here (scripts/uninstall.sh)")"
    exit 0
fi

hd_step "⚙" "Service" "Service"
unit="$(comp_unit_dir)/$PORTAIL_UNIT"
if [[ -e "$unit" && -z "$COMP_PREFIX" ]]; then
    comp_act "$(hyprdesk_t "service arrêté et désactivé" "service stopped and disabled")" \
        systemctl --user disable --now "$PORTAIL_UNIT" || true
fi
comp_remove "$unit" "$(portail_dbus_dir)/$PORTAIL_DBUS"
[[ -n "$COMP_PREFIX" ]] || ((COMP_DRY)) || systemctl --user daemon-reload 2>/dev/null || true

hd_step "🧭" "Déclaration" "Declaration"
comp_remove "$(portail_portals_dir)/hyprdesk.portal"
if [[ -z "$COMP_PREFIX" ]]; then
    bureau="$(portail_bureau)"
    conf=""
    [[ -z "$bureau" ]] || conf="$(portail_prefs_fichier "$bureau")"
    if [[ -n "$conf" && -e "$conf" ]]; then
        if portail_prefs_notres "$conf"; then
            comp_remove "$conf"
        else
            hd_note "$(hyprdesk_t "préférences gardées (écrites ou modifiées à la main) : ${conf/#$HOME/\~}" "preferences kept (written or edited by hand): ${conf/#$HOME/\~}")"
        fi
    fi
fi

bin="$COMP_BIN_DIR/hyprdesk-portal"
if [[ -z "$COMP_PREFIX" && -n "${DBUS_SESSION_BUS_ADDRESS:-}${WAYLAND_DISPLAY:-}" && -x "$bin" ]]; then
    hd_step "🔄" "Relance" "Restart" \
        "Le frontend oublie ce backend ; jamais pendant une demande." \
        "The frontend forgets this backend; never during a request."
    if ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait :" "would:") $bin relancer"
    else
        "$bin" relancer || hd_warn "$(hyprdesk_t "relance remise à la prochaine connexion" "restart left to next login")"
    fi
fi

hd_step "🗑" "Fichiers" "Files"
comp_remove "$bin"
