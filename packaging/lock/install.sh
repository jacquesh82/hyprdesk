#!/usr/bin/env bash
# shellcheck disable=SC1111 # “ ” typographiques des traductions anglaises
# Écran de verrouillage de hyprdesk seul (hyprdesk-lock, MLG-461), sans le
# démon : ext-session-lock-v1, mot de passe par PAM, empreinte en option.
# Sans le démon, il prend les couleurs et le fond par défaut (l'état que le
# démon prépare, lock.json, est absent : src/lock/state.rs).
#
#   bash packaging/lock/install.sh               compile, pose, PAM
#   bash packaging/lock/install.sh --dry-run     dit ce qui serait fait
#
# Ce qui est posé :
#   - hyprdesk-lock dans ~/.local/bin (--bin-dir, --prefix) ;
#   - /etc/pam.d/hyprdesk-lock, en root, s'il n'existe pas (jamais écrasé) :
#     la pile du système, authentification puis phase account ; sans lui, le
#     verrou se replie sur la pile de hyprlock, puis sur « login » ;
#   - fprintd et hypridle proposés s'ils manquent (packaging/dependances.tsv).
# hyprland.lua n'est pas modifié : les lignes à y mettre (raccourci,
# hypridle) sont affichées à la fin.
#
# Options : --binary <hyprdesk-lock>, --bin-dir <dossier>, --prefix <dossier>
# (paquet : ni root ni PAM, le PKGBUILD pose la pile), --dry-run, --no-deps,
# --optional-deps ask|all|none, --no-pam (sans /etc/pam.d/hyprdesk-lock).
# Retrait : packaging/lock/uninstall.sh.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

PAM=1
comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do
    case "$a" in
        --no-pam) PAM=0 ;;
        *) comp_unknown "$a" ;;
    esac
done
[[ -z "$COMP_PREFIX" ]] || PAM=0

comp_banner "hyprdesk-lock" "Écran de verrouillage, sans le démon." "Lock screen, without the daemon."
comp_packaged hyprdesk-lock && exit 0
comp_build hyprdesk-lock
hd_step "📥" "Pose" "Install"
comp_place "$COMP_BUILT/hyprdesk-lock" "$COMP_BIN_DIR"

if ((PAM)); then
    hd_step "🔐" "Pile PAM" "PAM stack" \
        "/etc/pam.d/hyprdesk-lock : authentification et phase account du système." \
        "/etc/pam.d/hyprdesk-lock: the system's authentication and account phase."
    if [[ -e /etc/pam.d/hyprdesk-lock ]]; then
        hd_ok "$(hyprdesk_t "déjà en place, gardée telle quelle : /etc/pam.d/hyprdesk-lock" "already in place, kept as is: /etc/pam.d/hyprdesk-lock")"
    else
        src="$(hyprdesk_lock_pam_source)"
        if [[ -z "$src" ]]; then
            hd_warn "$(hyprdesk_t "ni system-auth ni common-auth : le verrou passera par « login »" "neither system-auth nor common-auth: the lock uses “login”")"
        elif comp_root_act "$(hyprdesk_t "pile PAM du verrouillage" "lock screen PAM stack") (/etc/pam.d/hyprdesk-lock)" \
            install -o root -g root -m0644 "$src" /etc/pam.d/hyprdesk-lock; then
            ((COMP_DRY)) || hd_ok "$(hyprdesk_t "verrouillage : /etc/pam.d/hyprdesk-lock ($(basename "$src"))" "lock screen: /etc/pam.d/hyprdesk-lock ($(basename "$src"))")"
        else
            hd_warn "$(hyprdesk_t "/etc/pam.d/hyprdesk-lock non posé : le verrou passe par « login »" "/etc/pam.d/hyprdesk-lock not installed: the lock uses “login”")"
        fi
    fi
fi

comp_optdeps fprintd hypridle

hd_section "⌨" "Pour verrouiller" "To lock"
lock="$COMP_BIN_DIR/hyprdesk-lock"
[[ -z "$COMP_PREFIX" ]] || lock=/usr/bin/hyprdesk-lock
hd_note "$(hyprdesk_t "raccourci, dans hyprland.lua :" "shortcut, in hyprland.lua:")"
hd_cmd "hl.bind(\"SUPER + L\", hl.dsp.exec_cmd(\"$lock\"))"
hd_note "$(hyprdesk_t "veille, dans ~/.config/hypr/hypridle.conf (general) :" "idle, in ~/.config/hypr/hypridle.conf (general):")"
hd_cmd "lock_cmd = pidof hyprdesk-lock || $lock"
hd_note "$(hyprdesk_t "essai : $lock (le mot de passe de la session déverrouille)" "try it: $lock (the session password unlocks)")"
