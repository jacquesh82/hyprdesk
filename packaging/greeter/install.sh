#!/usr/bin/env bash
# Écran de connexion de hyprdesk seul (hyprdesk-greeter, MLG-461), sans le
# démon : greetd le lance sous le compte « greeter », avant toute session,
# dans un Hyprland réduit (cage en secours). Il ouvre n'importe quelle
# session de /usr/share/wayland-sessions, pas seulement hyprdesk.
#
#   bash packaging/greeter/install.sh            compile, pose, met en place
#   bash packaging/greeter/install.sh --dry-run  dit ce qui serait fait
#
# La mise en place (greetd, /etc/greetd, /etc/pam.d/greetd, bascule du
# gestionnaire de connexion) est celle de « hyprdesk greeter setup », dans le
# binaire principal : ce script l'embarque comme outil, sans démarrer le
# démon. Les deux binaires sont posés en root dans /usr/local/bin (le compte
# greeter ne lit pas ~/.local/bin, et rien n'est lancé en root depuis un
# dossier que l'utilisateur peut modifier, MLG-152) :
#   - /usr/local/bin/hyprdesk-greeter, que lance greetd ;
#   - /usr/local/bin/hyprdesk, l'outil de mise en place (en root) ;
#   - greetd installé s'il manque, et cage sans Hyprland (greeter setup
#     packages) ;
#   - le profil de l'écran (clavier, thème, écrans, langue) pris dans la
#     session (greeter setup profile), puis /etc/greetd et PAM (greeter
#     setup install) ;
#   - la bascule vers greetd au prochain démarrage (greeter setup enable),
#     refusée tant qu'il manque une pièce ; --no-enable : pas de bascule ;
#   - mpv, ffmpeg (fonds vidéo) et fprintd (empreinte) proposés s'ils manquent.
# Paquet hyprdesk installé (/usr/bin/hyprdesk) : il fait déjà tout cela
# (Réglages → Écran de connexion), le script s'arrête.
#
# Options : --binary <hyprdesk-greeter> (hyprdesk construit à côté),
# --dry-run, --no-deps, --optional-deps ask|all|none, --no-enable. Ni
# --bin-dir ni --prefix : /usr/local/bin est le seul emplacement que greetd
# et la mise en place acceptent hors paquet.
# Retrait (gestionnaire d'avant rétabli) : packaging/greeter/uninstall.sh.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

ENABLE=1
comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do
    case "$a" in
        --no-enable) ENABLE=0 ;;
        *) comp_unknown "$a" ;;
    esac
done
if [[ -n "$COMP_PREFIX" || "$COMP_BIN_DIR" != "$HOME/.local/bin" ]]; then
    hd_die_line "$(hyprdesk_t "ni --prefix ni --bin-dir : l'écran de connexion se pose dans /usr/local/bin" "neither --prefix nor --bin-dir: the login screen goes into /usr/local/bin")"
    exit 2
fi
ROOT_DIR=/usr/local/bin

comp_banner "hyprdesk-greeter" "Écran de connexion (greetd), sans le démon." "Login screen (greetd), without the daemon."
if comp_packaged hyprdesk; then
    hd_hint "$(hyprdesk_t "mise en place : Réglages → Écran de connexion, ou sudo hyprdesk greeter setup install puis enable" "setup: Settings → Login screen, or sudo hyprdesk greeter setup install then enable")"
    exit 0
fi
comp_build hyprdesk hyprdesk-greeter
if [[ -n "$COMP_BINARY" && ! -x "$COMP_BUILT/hyprdesk" ]] && ((COMP_DRY == 0)); then
    hd_die_line "$(hyprdesk_t "hyprdesk absent à côté de $COMP_BINARY : il fait la mise en place" "hyprdesk missing next to $COMP_BINARY: it does the setup")"
    exit 1
fi

hd_step "📥" "Copies root" "Root copies" \
    "$ROOT_DIR/hyprdesk-greeter (lancé par greetd) et $ROOT_DIR/hyprdesk (mise en place)." \
    "$ROOT_DIR/hyprdesk-greeter (started by greetd) and $ROOT_DIR/hyprdesk (setup)."
if ((COMP_DRY)); then
    hd_info "$(hyprdesk_t "ferait, en root :" "would, as root:")"
    hd_cmd "install -o root -g root -m0755 $COMP_BUILT/hyprdesk $ROOT_DIR/hyprdesk"
    hd_cmd "install -o root -g root -m0755 $COMP_BUILT/hyprdesk-greeter $ROOT_DIR/hyprdesk-greeter"
else
    hd_sudo_ready "$(hyprdesk_t "poser l'écran de connexion" "install the login screen")"
    hd_run "$(hyprdesk_t "copies root" "root copies") ($ROOT_DIR)" hyprdesk_root_install_build "$COMP_BUILT/hyprdesk"
    hyprdesk_root_owned "$ROOT_DIR/hyprdesk-greeter" \
        || { hd_die_line "$ROOT_DIR/hyprdesk-greeter : $(hyprdesk_t "absent ou modifiable par d'autres que root" "missing or writable by others than root")"; exit 1; }
fi
SETUP="$ROOT_DIR/hyprdesk"

hd_step "📦" "greetd" "greetd"
hyprdesk_greeter_probe "$(hyprdesk_pm)"
if [[ "$HYPRDESK_GREETER" == ready ]]; then
    hd_ok "$(hyprdesk_t "greetd présent, et de quoi porter l'écran (Hyprland ou cage)" "greetd present, and something to carry the screen (Hyprland or cage)")"
elif ((COMP_NO_DEPS)); then
    hd_warn "$(hyprdesk_t "greetd ou cage absent (--no-deps) : la bascule sera refusée" "greetd or cage missing (--no-deps): the switch will be refused")"
else
    comp_root_act "$(hyprdesk_t "paquet greetd" "greetd package")" "$SETUP" greeter setup packages
fi

hd_step "🖥" "Mise en place" "Setup" \
    "Profil de la session, /etc/greetd, /etc/pam.d/greetd$( ((ENABLE)) && hyprdesk_t ", bascule au prochain démarrage" ", switch at next boot")." \
    "Session profile, /etc/greetd, /etc/pam.d/greetd$( ((ENABLE)) && hyprdesk_t ", bascule au prochain démarrage" ", switch at next boot")."
if ((COMP_DRY)); then
    profile="<$(hyprdesk_t "profil" "profile").json>"
    hd_info "$(hyprdesk_t "ferait : profil de la session" "would: session profile")"
    hd_cmd "$COMP_BUILT/hyprdesk greeter setup profile $profile"
else
    profile="$(mktemp --suffix=.json)"
    trap 'rm -f -- "$profile"' EXIT
    hd_run "$(hyprdesk_t "profil de la session" "session profile")" "$COMP_BUILT/hyprdesk" greeter setup profile "$profile"
    chmod 644 "$profile"
fi
comp_root_act "$(hyprdesk_t "configuration de greetd" "greetd configuration")" "$SETUP" greeter setup install "$profile"
if ((ENABLE)); then
    if comp_root_act "$(hyprdesk_t "bascule vers greetd" "switch to greetd")" "$SETUP" greeter setup enable; then
        ((COMP_DRY)) || hd_ok "$(hyprdesk_t "activé : il s'affichera au prochain démarrage" "enabled: shown at next boot")"
    else
        hd_warn "$(hyprdesk_t "bascule refusée : le gestionnaire de connexion en place reste (voir le journal)" "switch refused: the current login manager stays (see the log)")"
        ENABLE=0
    fi
else
    hd_note "$(hyprdesk_t "pas de bascule (--no-enable) ; plus tard : sudo $SETUP greeter setup enable" "no switch (--no-enable); later: sudo $SETUP greeter setup enable")"
fi

comp_optdeps mpv ffmpeg fprintd

hd_section "📝" "Ensuite" "Next"
hd_note "$(hyprdesk_t "essai sans greetd : $ROOT_DIR/hyprdesk-greeter --demo --window" "try it without greetd: $ROOT_DIR/hyprdesk-greeter --demo --window")"
if ((ENABLE)); then
    while IFS=$'\t' read -r phrase _; do hd_warn "$phrase"; done < <(hyprdesk_autologin_notes)
fi
((ENABLE)) && hd_note "$(hyprdesk_t "redémarrer pour le voir :" "reboot to see it:") $(hyprdesk_reboot_hint)"
hd_note "$(hyprdesk_t "retour en arrière : bash packaging/greeter/uninstall.sh" "undo: bash packaging/greeter/uninstall.sh")"
