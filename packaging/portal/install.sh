#!/usr/bin/env bash
# shellcheck disable=SC1111 # “ ” typographiques des traductions anglaises
# Backend des portails freedesktop de hyprdesk seul (hyprdesk-portal,
# MLG-462), sans le démon : dialogue de fichiers et son Coup d'œil (Espace),
# captures et pipette, sélecteur du partage d'écran, raccourcis globaux,
# impression, permissions, choix d'application, lanceurs, compte, USB,
# inhibition de la veille, arrière-plan. Il dessine lui-même ses cartes, au
# thème par défaut sans la configuration de hyprdesk.
#
#   bash packaging/portal/install.sh            compile, pose, déclare, relance
#   bash packaging/portal/install.sh --dry-run  dit ce qui serait fait
#
# Ce qui est posé :
#   - hyprdesk-portal dans ~/.local/bin (--bin-dir, --prefix) ;
#   - hyprdesk-portal.service dans ~/.config/systemd/user, activé
#     (graphical-session.target), et son activation D-Bus
#     (~/.local/share/dbus-1/services) : le frontend le démarre à la
#     première demande, même sans graphical-session.target ;
#   - la déclaration du backend, ~/.local/share/xdg-desktop-portal/portals/
#     hyprdesk.portal, sans Wallpaper (le fond d'écran se pose par le bureau
#     hyprdesk) ;
#   - les préférences du portail pour le bureau de la session,
#     ~/.config/xdg-desktop-portal/<bureau>-portals.conf, seulement si ce
#     fichier n'existe pas (sinon c'est un choix : gardé, les lignes à y
#     mettre sont affichées) ;
#   - le socle et le frontend relancés (hyprdesk-portal relancer), seulement
#     sans demande en cours ;
#   - xdg-desktop-portal, xdg-desktop-portal-gtk (repli) et les outils du
#     Coup d'œil proposés s'ils manquent (packaging/dependances.tsv).
#
# Options : --binary <hyprdesk-portal>, --bin-dir <dossier>, --prefix
# <dossier> (paquet : l'unit, l'activation et la déclaration sous le
# préfixe, Exec sur /usr/bin ; ni préférences ni relance), --dry-run,
# --no-deps, --optional-deps ask|all|none, --no-service (sans l'unit
# systemd : l'activation D-Bus seule), --no-preferences (sans
# <bureau>-portals.conf).
# Retrait : packaging/portal/uninstall.sh.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"
# shellcheck source=portail.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/portail.sh"

SERVICE=1
PREFS=1
comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do
    case "$a" in
        --no-service) SERVICE=0 ;;
        --no-preferences) PREFS=0 ;;
        *) comp_unknown "$a" ;;
    esac
done
[[ -z "$COMP_PREFIX" ]] || PREFS=0

comp_banner "hyprdesk-portal" "Portails freedesktop, sans le démon." "Freedesktop portals, without the daemon."
comp_packaged hyprdesk-portal && exit 0
if [[ -z "$COMP_PREFIX" ]] && systemctl --user -q is-enabled hyprdesk.service 2>/dev/null; then
    hd_ok "$(hyprdesk_t "hyprdesk est installé : son installation pose déjà le portail, rien à poser" "hyprdesk is installed: its installation already sets up the portal, nothing to install")"
    exit 0
fi
comp_build hyprdesk-portal
hd_step "📥" "Pose" "Install"
comp_place "$COMP_BUILT/hyprdesk-portal" "$COMP_BIN_DIR"

exec_bin="$COMP_BIN_DIR/hyprdesk-portal"
[[ -z "$COMP_PREFIX" ]] || exec_bin=/usr/bin/hyprdesk-portal

hd_step "⚙" "Service" "Service" \
    "Activation D-Bus et service utilisateur : le frontend démarre le portail à la demande." \
    "D-Bus activation and user service: the frontend starts the portal on demand."
portail_ecrire "$(portail_dbus_dir)/$PORTAIL_DBUS" "$(portail_dbus_service "$exec_bin" "$SERVICE")"
if ((SERVICE)); then
    portail_ecrire "$(comp_unit_dir)/$PORTAIL_UNIT" \
        "$(sed -e "s#^ExecStart=.*#ExecStart=$exec_bin#" -e 's#^Description=.*#Description=hyprdesk - backend des portails freedesktop (sans le démon)#' assets/hyprdesk-portal.service)"
    if [[ -z "$COMP_PREFIX" ]]; then
        comp_act "$(hyprdesk_t "units relues" "units reloaded")" systemctl --user daemon-reload
        comp_act "$(hyprdesk_t "service activé à la connexion" "service enabled at login")" \
            systemctl --user enable "$PORTAIL_UNIT"
    fi
fi

hd_step "🧭" "Déclaration" "Declaration" \
    "hyprdesk.portal : les interfaces que le frontend confie à ce backend." \
    "hyprdesk.portal: the interfaces the frontend hands to this backend."
portail_ecrire "$(portail_portals_dir)/hyprdesk.portal" "$(portail_declaration)"
hd_note "$(hyprdesk_t "sans le bureau hyprdesk, pas de Wallpaper : le fond d'écran se pose par lui" "without the hyprdesk desktop, no Wallpaper: the wallpaper is set through it")"

if ((PREFS)); then
    hd_step "🎛" "Préférences" "Preferences" \
        "Le bureau de la session confie ces interfaces à hyprdesk, gtk ou hyprland en repli." \
        "The session's desktop hands these interfaces to hyprdesk, gtk or hyprland as fallback."
    bureau="$(portail_bureau)"
    if [[ -z "$bureau" ]]; then
        hd_warn "$(hyprdesk_t "XDG_CURRENT_DESKTOP vide : préférences non posées ; à relancer dans la session" "XDG_CURRENT_DESKTOP empty: preferences not written; run again inside the session")"
    else
        conf="$(portail_prefs_fichier "$bureau")"
        if [[ -e "$conf" ]] && ! portail_prefs_notres "$conf"; then
            hd_ok "$(hyprdesk_t "préférences en place, gardées telles quelles : ${conf/#$HOME/\~}" "preferences in place, kept as they are: ${conf/#$HOME/\~}")"
            hd_note "$(hyprdesk_t "lignes à y mettre, sous [preferred] :" "lines to put there, under [preferred]:")"
            while IFS= read -r l; do hd_cmd "$l"; done < <(portail_lignes)
        else
            portail_ecrire "$conf" "$(portail_prefs "$bureau")"
        fi
    fi
fi

if [[ -z "$COMP_PREFIX" ]]; then
    hd_step "🔄" "Relance" "Restart" \
        "Le socle remplacé, puis le frontend, pour qu'il lise la déclaration ; jamais pendant une demande." \
        "The replaced backend, then the frontend, so it reads the declaration; never during a request."
    if [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}${WAYLAND_DISPLAY:-}" ]]; then
        hd_info "$(hyprdesk_t "hors d'une session : le portail lira tout à la prochaine connexion" "outside a session: the portal reads everything at next login")"
    elif ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait :" "would:") $exec_bin relancer"
    else
        comp_session_env
        "$exec_bin" relancer || hd_warn "$(hyprdesk_t "relance remise à la prochaine connexion" "restart left to next login")"
    fi
fi

comp_optdeps xdg-desktop-portal xdg-desktop-portal-gtk pdftoppm ffmpegthumbnailer ffprobe libmpv soffice firefox

hd_section "🗂" "Vérifier" "Check"
hd_note "$(hyprdesk_t "essai : Ctrl+O dans une application GTK ou Firefox ; Espace y montre le Coup d'œil" "try it: Ctrl+O in a GTK application or Firefox; Space shows Quick Look")"
hd_cmd "gdbus introspect --session --dest org.freedesktop.impl.portal.desktop.hyprdesk --object-path /org/freedesktop/portal/desktop | grep interface"
