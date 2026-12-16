#!/usr/bin/env bash
# Agent d'authentification polkit de hyprdesk seul (hyprdesk-polkit,
# MLG-461), sans le démon : la carte du mot de passe administrateur (pkexec,
# gestionnaires de paquets, udisks…), au thème par défaut. Avec hyprdesk,
# c'est le démon qui le lance et le supervise ; seul, il démarre par son
# service systemd utilisateur ou, sans systemd, par une ligne de hyprland.lua.
#
#   bash packaging/polkit/install.sh            compile, pose, active le service
#   bash packaging/polkit/install.sh --dry-run  dit ce qui serait fait
#
# Ce qui est posé :
#   - hyprdesk-polkit dans ~/.local/bin (--bin-dir, --prefix) ;
#   - hyprdesk-polkit.service dans ~/.config/systemd/user, activé
#     (graphical-session.target) et démarré dans la session Hyprland en
#     cours ; il s'efface devant le démon quand hyprdesk est installé ;
#   - polkit (polkit-agent-helper-1, pkexec) proposé s'il manque.
# Un seul agent par session : si un autre tient déjà la session
# (hyprpolkitagent, polkit-gnome…), polkit garde celui-là ; à retirer de
# l'autostart pour que celui-ci prenne la main.
#
# Options : --binary <hyprdesk-polkit>, --bin-dir <dossier>, --prefix
# <dossier> (paquet : l'unit dans <prefix>/lib/systemd/user, rien
# d'activé), --dry-run, --no-deps, --optional-deps ask|all|none,
# --no-service (le binaire seul : à lancer soi-même).
# Retrait : packaging/polkit/uninstall.sh.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

SERVICE=1
comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do
    case "$a" in
        --no-service) SERVICE=0 ;;
        *) comp_unknown "$a" ;;
    esac
done

comp_banner "hyprdesk-polkit" "Agent polkit, sans le démon." "Polkit agent, without the daemon."
comp_packaged hyprdesk-polkit && exit 0
if [[ -z "$COMP_PREFIX" ]] && comp_bureau; then
    hd_ok "$(hyprdesk_t "hyprdesk est installé : son démon tient déjà l'agent polkit, rien à poser" "hyprdesk is installed: its daemon already runs the polkit agent, nothing to install")"
    exit 0
fi
# Sans systemd : la ligne de hyprland.lua, dite plus bas, suffit.
if [[ -z "$COMP_PREFIX" ]] && ! command -v systemctl >/dev/null 2>&1; then SERVICE=0; fi
comp_build hyprdesk-polkit
hd_step "📥" "Pose" "Install"
comp_place "$COMP_BUILT/hyprdesk-polkit" "$COMP_BIN_DIR"

if ((SERVICE)); then
    hd_step "⚙" "Service" "Service" \
        "hyprdesk-polkit.service, démarré avec la session graphique." \
        "hyprdesk-polkit.service, started with the graphical session."
    unit_dir="$(comp_unit_dir)"
    exec_bin="$COMP_BIN_DIR/hyprdesk-polkit"
    [[ -z "$COMP_PREFIX" ]] || exec_bin=/usr/bin/hyprdesk-polkit
    if ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait : unit ${unit_dir/#$HOME/\~}/hyprdesk-polkit.service, ExecStart=$exec_bin" "would: unit ${unit_dir/#$HOME/\~}/hyprdesk-polkit.service, ExecStart=$exec_bin")"
    else
        mkdir -p -- "$unit_dir"
        sed -e "s#^ExecStart=.*#ExecStart=$exec_bin#" packaging/polkit/hyprdesk-polkit.service \
            > "$unit_dir/hyprdesk-polkit.service"
        chmod 644 "$unit_dir/hyprdesk-polkit.service"
        hd_ok "$(hyprdesk_t "unit :" "unit:") ${unit_dir/#$HOME/\~}/hyprdesk-polkit.service"
    fi
    if [[ -z "$COMP_PREFIX" ]]; then
        comp_act "$(hyprdesk_t "units relues" "units reloaded")" systemctl --user daemon-reload
        comp_act "$(hyprdesk_t "service activé à la connexion" "service enabled at login")" \
            systemctl --user enable hyprdesk-polkit.service
        if [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
            ((COMP_DRY)) || comp_session_env
            comp_act "$(hyprdesk_t "agent démarré dans cette session" "agent started in this session")" \
                systemctl --user restart hyprdesk-polkit.service || true
        else
            hd_info "$(hyprdesk_t "hors d'une session graphique : l'agent démarrera à la prochaine connexion" "outside a graphical session: the agent starts at next login")"
        fi
    fi
fi

comp_optdeps polkit-agent-helper-1 pkexec

hd_section "🔑" "Vérifier" "Check"
holder="$(pgrep -a -u "$(id -u)" -f 'polkit-.*agent|hyprpolkitagent|lxpolkit' 2>/dev/null | grep -v hyprdesk-polkit | head -1 || true)"
[[ -z "$holder" ]] || hd_warn "$(hyprdesk_t "un autre agent tourne (${holder#* }) : polkit le garde, retirez-le de l'autostart" "another agent runs (${holder#* }): polkit keeps it, remove it from autostart")"
hd_note "$(hyprdesk_t "sous Hyprland sans graphical-session.target (pas d'uwsm) ou sans systemd, à mettre dans hyprland.lua :" "under Hyprland without graphical-session.target (no uwsm) or without systemd, put in hyprland.lua:")"
if [[ -n "$COMP_PREFIX" ]]; then agent=/usr/bin/hyprdesk-polkit; else agent="$COMP_BIN_DIR/hyprdesk-polkit"; fi
hd_cmd "hl.exec_cmd(\"$agent\")"
hd_note "$(hyprdesk_t "essai : pkexec true (la carte demande le mot de passe)" "try it: pkexec true (the card asks for the password)")"
