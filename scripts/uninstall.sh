#!/usr/bin/env bash
# shellcheck disable=SC1111
# (SC1111 : “ ” typographiques des traductions anglaises.)
# Désinstallation de Kinesis : défait ce que scripts/install.sh a posé.
#
#   ./scripts/uninstall.sh             récapitulatif, confirmation, puis désinstallation
#   ./scripts/uninstall.sh --dry-run   ce qui serait fait, sans rien toucher
#
#   --purge        efface aussi la configuration de Kinesis (hyprdesk.lua,
#                  hyprdesk/, fonds d'écran importés, état, cache) ; sans elle,
#                  une réinstallation retrouve vos réglages
#   --lyra         désinstalle aussi LYRA, l'assistante IA (hyprpanel)
#   --mymfa        désinstalle aussi myMFA, le trousseau ; gnome-keyring
#                  reprend la main (vos secrets restent dans le coffre myMFA)
#   --restore      remet tout comme avant Kinesis, d'après l'état d'origine
#                  gardé par install.sh (~/.local/state/hyprdesk/origine) :
#                  fichiers de ~/.config/hypr, kitty, GTK, applications par
#                  défaut, services --user (activés, masqués, lancés), fichiers
#                  système (écran de connexion, PAM, clavier, polkit, GPU) ;
#                  ce qui est apparu depuis est rangé, jamais effacé, dans
#                  ~/hyprdesk-avant-restauration-<date>/. Implique --purge,
#                  et --lyra / --mymfa s'ils n'étaient pas là avant
#   --remove-packages  avec --restore : retire aussi, sans question, les
#                  paquets installés pour Kinesis (sinon : demandé)
#   --yes          sans confirmation (obligatoire sans terminal)
#   --dry-run      liste les actions sans rien modifier
#   --lang fr|en   langue des messages (sans : celle du système)
#   --compositor kinesis|hyprland  quand les deux bureaux sont installés :
#                  celui à désinstaller ; l'autre garde ses programmes, les
#                  applications et le thème
#   --mode full|session   le mode d'installation à défaire (sans : celui que
#                  l'installation a retenu, clé install_mode ; à défaut, full
#                  si l'écran de connexion de Kinesis est en place)
#
# Selon le mode (MLG-423) : « installation complète » (full) rend l'écran de
# connexion d'avant et retire la session « hyprdesk » ; « dans la session courante »
# (hyprland) laisse le gestionnaire de connexion tel quel (un écran de
# Kinesis resté en place est tout de même rendu). Dans les deux, la ligne
# de démarrage est retirée de hyprland.lua.
#
# Ce qui est défait : l'écran de connexion (si Kinesis l'avait remplacé : le
# gestionnaire d'avant revient), le service systemd utilisateur, le binaire et
# la police, les lignes posées dans hyprland.lua et binds.lua (démarrage,
# SUPER + L rendu à hyprlock, raccourcis qui appellent Kinesis mis en
# commentaire, services « gérés par hyprdesk » remis en marche), le thème des
# applications (kitty, Thunar). Copie de chaque fichier modifié :
# <fichier>.avant-desinstallation-hyprdesk.bak ; retour arrière si Hyprland
# signale une nouvelle erreur au rechargement.
# Restent en place : inputs.lua, monitors.lua, binds.lua et autostart.lua, que
# hyprland.lua charge (configuration Hyprland ordinaire, à vous).
set -Eeuo pipefail
cd "$(dirname "$0")/.."

PURGE=0
LYRA=0
MYMFA=0
YES=0
DRY=0
RESTORE=0
REMOVE_PKGS=0
MODE=""
MODE_FROM=""
COMPOSITEUR=""
while [ $# -gt 0 ]; do
    case "$1" in
        --purge) PURGE=1 ;;
        --lyra) LYRA=1 ;;
        --mymfa) MYMFA=1 ;;
        --restore) RESTORE=1 ;;
        --remove-packages) REMOVE_PKGS=1 ;;
        --yes|-y) YES=1 ;;
        --dry-run|-n) DRY=1 ;;
        --lang) case "${2:-}" in fr|en) UI="$2" ;; *) echo "--lang fr|en" >&2; exit 2 ;; esac; shift ;;
        --compositor) case "${2:-}" in kinesis|hyprland) COMPOSITEUR="$2" ;; *) echo "--compositor kinesis|hyprland" >&2; exit 2 ;; esac; shift ;;
        --mode) case "${2:-}" in full|hyprland) MODE="$2" MODE_FROM=explicit ;; session) MODE=hyprland MODE_FROM=explicit ;; *) echo "--mode full|session" >&2; exit 2 ;; esac; shift ;;
        -h|--help) sed -n '4,50p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "argument inconnu / unknown argument : $1 (--help)" >&2; exit 2 ;;
    esac
    shift
done
[[ -n "${UI:-}" ]] || { [[ "${LANG:-}" == fr* ]] && UI=fr || UI=en; }
export UI

# deps.sh : ui.sh, et hyprdesk_root_bin (binaire à lancer en root).
# shellcheck disable=SC2034
HYPRDESK_ROOT="$PWD"
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
t() { hyprdesk_t "$@"; }
# shellcheck source=origine.sh disable=SC1091
source scripts/origine.sh
# install-plan.sh : le mode retenu (plan_mode_resolve) et ses libellés.
# shellcheck source=install-plan.sh disable=SC1091
source scripts/install-plan.sh

CFG="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
STATE="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/hyprdesk"
BIN_DIR="$HOME/.local/bin"
UNIT_DIR="$CFG/systemd/user"
HYPR_DIR="$CFG/hypr"
HYPR_CONF="$HYPR_DIR/hyprland.lua"
BAK_SUFFIX=".avant-desinstallation-hyprdesk.bak"
BIN="$(command -v hyprdesk 2>/dev/null || echo "$BIN_DIR/hyprdesk")"
IN_SESSION=0

# Le bureau à désinstaller, et l'autre s'il est là (AUTRE).
LA_HYPRLAND=0 LA_KINESIS=0
[[ -x "$BIN_DIR/hyprdesk" || -x "${HYPRDESK_RACINE:-}/usr/bin/hyprdesk" ]] && LA_HYPRLAND=1
[[ -x "${HYPRDESK_RACINE:-}$KINESIS_DOSSIER/kinesis" ]] && LA_KINESIS=1
if [[ -z "$COMPOSITEUR" ]]; then
    if ((LA_HYPRLAND && LA_KINESIS)); then
        hd_die_line "$(t "deux bureaux sont installés, sur Hyprland et sur Kinesis : dire lequel retirer, --compositor hyprland ou --compositor kinesis" "two desktops are installed, on Hyprland and on Kinesis: say which one to remove, --compositor hyprland or --compositor kinesis")"
        exit 2
    fi
    if ((LA_KINESIS)); then COMPOSITEUR=kinesis; else COMPOSITEUR=hyprland; fi
fi
export HYPRDESK_COMPOSITEUR="$COMPOSITEUR"
KINESIS=0
AUTRE="$LA_KINESIS"
if [[ "$COMPOSITEUR" == kinesis ]]; then
    KINESIS=1
    AUTRE="$LA_HYPRLAND"
    BIN="$KINESIS_DOSSIER/kinesis_desktop"
    if [[ "$RESTORE" == 1 ]]; then
        hd_die_line "$(t "--restore : sans objet avec Kinesis, qui ne touche pas à la configuration de Hyprland" "--restore: not applicable with Kinesis, which leaves the Hyprland configuration alone")"
        exit 2
    fi
elif [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]] && ! hyprdesk_session_kinesis && command -v hyprctl >/dev/null 2>&1; then
    IN_SESSION=1
fi
if ((AUTRE)) && [[ "$RESTORE" == 1 ]]; then
    hd_die_line "$(t "--restore : l'autre bureau (kinesis_desktop) s'en sert encore ; le désinstaller d'abord (--compositor kinesis)" "--restore: the other desktop (kinesis_desktop) still needs it; uninstall it first (--compositor kinesis)")"
    exit 2
fi
# L'écran de connexion est-il celui de ce bureau-ci ?
greeter_ici() {
    hyprdesk_greeter_ours || return 1
    if grep -qsE "^[[:space:]]*command[[:space:]]*=.*$KINESIS_DOSSIER/" "${HYPRDESK_RACINE:-}/etc/greetd/config.toml"; then
        ((KINESIS))
    else
        ((!KINESIS || !AUTRE))
    fi
}

if [[ "$RESTORE" == 1 ]]; then
    if ! origine_exists; then
        hd_die_line "$(t "aucun état d'origine (${ORIGINE_DIR/#$HOME/\~}) : Kinesis a été installé avant cette option. Désinstallation ordinaire : sans --restore" "no original state (${ORIGINE_DIR/#$HOME/\~}): Kinesis was installed before this option existed. Regular uninstall: without --restore")"
        exit 1
    fi
    PURGE=1
    origine_cmd_was hyprpanel-chat || LYRA=1
    origine_cmd_was mymfa || MYMFA=1
    KEEP="$HOME/hyprdesk-avant-restauration-$(date +%Y-%m-%d_%H-%M-%S)"
fi
[[ "$REMOVE_PKGS" == 1 && "$RESTORE" == 0 ]] && { echo "--remove-packages : avec / with --restore" >&2; exit 2; }

TODO=()
# do_ <description> <commande…> : affichée, exécutée hors --dry-run.
do_() {
    local what="$1"; shift
    if [[ "$DRY" == 1 ]]; then
        hd_info "$(t "ferait :" "would:") $what"
        return 0
    fi
    if "$@" >/dev/null 2>&1; then
        hd_ok "$what"
    else
        hd_warn "$what — $(t "échec" "failed")"
        return 1
    fi
}
rm_path() { # rm_path <chemin…> : seulement ce qui existe
    local p
    for p in "$@"; do
        [[ -e "$p" || -L "$p" ]] || continue
        do_ "$(t "supprimé :" "removed:") ${p/#$HOME/\~}" rm -rf -- "$p" || true
    done
}
backup_once() {
    [[ -f "$1" && ! -f "$1$BAK_SUFFIX" ]] && cp -p "$1" "$1$BAK_SUFFIX"
    return 0
}

# Mode d'installation à défaire : --mode, sinon celui retenu, sinon full si
# l'écran de connexion de hyprdesk est en place, sinon hyprland.
plan_mode_resolve
[[ "$MODE_FROM" != default ]] || MODE=hyprland
# Vrai si <fichier> appartient à un paquet installé : il part avec le paquet,
# jamais retiré à la main (le gestionnaire de paquets le réclamerait).
pkg_owned() {
    case "$(hyprdesk_pm)" in
        pacman) pacman -Qqo "$1" >/dev/null 2>&1 ;;
        apt-get) dpkg-query -S "$1" >/dev/null 2>&1 ;;
        dnf|zypper) rpm -qf "$1" >/dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}
pkg_installed() {
    case "$(hyprdesk_pm)" in
        pacman) pacman -Qq "$1" >/dev/null 2>&1 ;;
        apt-get) grep -q "install ok installed" < <(dpkg-query -W -f='${Status}' "$1" 2>/dev/null) ;;
        dnf|zypper) rpm -q "$1" >/dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}
pkg_remove_cmd() {
    local p=hyprdesk a
    # Chaque application autonome a son paquet (MLG-700) ; avant la 0.5.2,
    # elles étaient dans hyprdesk et hyprdesk-apps.
    for a in "${HYPRDESK_APPS[@]}"; do ((!AUTRE)) && pkg_installed "$a" && p+=" $a"; done
    pkg_installed hyprdesk-apps && p+=" hyprdesk-apps"
    case "$(hyprdesk_pm)" in
        pacman) echo "sudo pacman -R $p" ;;
        apt-get) echo "sudo apt-get remove $p" ;;
        dnf) echo "sudo dnf remove $p" ;;
        zypper) echo "sudo zypper remove $p" ;;
    esac
}
# rm_system <fichier> <description> : fichier système posé par install.sh,
# retiré avec sudo ; laissé au paquet s'il lui appartient.
rm_system() {
    local f="$1" what="$2"
    [[ -e "$f" ]] || return 0
    if pkg_owned "$f"; then
        hd_note "$what : $(t "fichier du paquet hyprdesk, retiré avec lui" "file of the hyprdesk package, removed with it") ($f)"
        PKG_KEPT=1
    elif [[ "$DRY" == 1 ]]; then
        hd_info "$(t "ferait :" "would:") sudo rm $f"
    elif hd_sudo_ready "$(t "retirer" "remove") $what" && hyprdesk_root rm -f "$f"; then
        hd_ok "$(t "retiré :" "removed:") $what ($f)"
    else
        hd_warn "$(t "non retiré :" "not removed:") $what — sudo rm $f"
    fi
}
PKG_KEPT=0
lyra_bins() {
    local b
    for b in hyprpanel-chat hyprpanel; do [[ -x "$BIN_DIR/$b" ]] && echo "$BIN_DIR/$b"; done
    return 0
}

# -- Récapitulatif -----------------------------------------------------------------------
BANNER=("$(t "Défait ce que scripts/install.sh a posé." "Undoes what scripts/install.sh set up.")")
[[ "$DRY" == 1 ]] && BANNER+=("$(t "Essai à blanc : rien ne sera modifié." "Dry run: nothing will change.")")
hd_banner "$(hyprdesk_produit) · $(t "désinstallation" "uninstall")" "${BANNER[@]}"
hd_section "📋" "Ce qui sera fait" "What will happen"
case "$MODE_FROM" in
    explicit) MODE_WHY="$(t "--mode" "--mode")" ;;
    retained) MODE_WHY="$(t "retenu par l'installation" "kept by the install")" ;;
    greeter) MODE_WHY="$(t "écran de connexion de Kinesis en place" "Kinesis login screen in place")" ;;
    *) MODE_WHY="$(t "aucun mode retenu" "no mode kept")" ;;
esac
hd_info "$(t "mode :" "mode:") $(plan_mode_label "$MODE") ($MODE_WHY)"
if greeter_ici; then
    if [[ "$MODE" == full ]]; then
        hd_info "$(t "écran de connexion : retour au gestionnaire d'avant (sudo)" "login screen: back to the previous display manager (sudo)")"
    else
        hd_info "$(t "écran de connexion de Kinesis en place malgré le mode « dans la session courante » : le gestionnaire d'avant revient aussi (sudo)" "Kinesis login screen in place despite the “in the current session” mode: the previous display manager comes back too (sudo)")"
    fi
elif [[ "$MODE" == full ]]; then
    hd_info "$(t "écran de connexion : celui de Kinesis n'est plus en place, rien à rendre" "login screen: the Kinesis one is no longer in place, nothing to give back")"
elif ((KINESIS)); then
    hd_info "$(t "écran de connexion gardé tel quel" "login screen kept as it is")"
else
    hd_info "$(t "écran de connexion et session Hyprland gardés tels quels" "login screen and Hyprland session kept as they are")"
fi
if ((AUTRE)); then
    hd_note "$(t "l'autre bureau est installé : applications, thème, LYRA et myMFA restent pour lui" "the other desktop is installed: applications, theme, LYRA and myMFA stay for it")"
fi
if ((KINESIS)); then
    hd_info "$(t "Kinesis, le bureau et la session « kinesis_desktop » retirés ($KINESIS_DOSSIER)" "Kinesis, the desktop and the “kinesis_desktop” session removed ($KINESIS_DOSSIER)")"
else
hd_info "$(t "démarrage de Kinesis retiré de hyprland.lua" "Kinesis startup removed from hyprland.lua")"
hd_info "$(t "service hyprdesk arrêté et retiré ; binaires (${HYPRDESK_BINARIES[*]}), applications ($(hyprdesk_apps_noms "${HYPRDESK_APPS[@]}")) et police supprimés" "hyprdesk service stopped and removed; binaries (${HYPRDESK_BINARIES[*]}), applications ($(hyprdesk_apps_noms "${HYPRDESK_APPS[@]}")) and font deleted")"
[[ "$RESTORE" == 1 ]] || hd_info "$(t "hyprland.lua et binds.lua nettoyés (copie de sauvegarde d'abord)" "hyprland.lua and binds.lua cleaned up (backup copy first)")"
[[ "$RESTORE" == 1 ]] || hd_info "$(t "thème des applications retiré (kitty, Thunar, GTK, Qt)" "application theme removed (kitty, Thunar, GTK, Qt)")"
fi # sans Kinesis
if [[ "$RESTORE" == 1 ]]; then
    hd_info "$(t "tout remis comme avant Kinesis (--restore), état d'origine du" "everything put back as before Kinesis (--restore), original state from") $(sed -n 's/^date //p' "$ORIGINE_DIR/manifest")"
    hd_note "$(t "ce qui a changé depuis (vos retouches comprises) est rangé dans" "what changed since (your own edits included) is moved to") ${KEEP/#$HOME/\~}/"
    grep -q '^partielle' "$ORIGINE_DIR/manifest" \
        && hd_warn "$(t "état d'origine pris alors que Kinesis était déjà là : retour à ce moment-là" "original state taken while Kinesis was already there: back to that moment")"
fi
if ((KINESIS)); then
    if [[ "$PURGE" == 1 ]]; then
        hd_info "$(t "réglages de Kinesis et du bureau effacés : ~/.config/kinesis (--purge)" "Kinesis and desktop settings deleted: ~/.config/kinesis (--purge)")"
    else
        hd_note "$(t "réglages gardés (~/.config/kinesis) : --purge pour les effacer" "settings kept (~/.config/kinesis): --purge to delete them")"
    fi
elif [[ "$PURGE" == 1 ]]; then
    hd_info "$(t "configuration de Kinesis effacée (--purge)" "Kinesis configuration deleted (--purge)")"
else
    hd_note "$(t "configuration gardée (hyprdesk.lua, hyprdesk/) : --purge pour l'effacer" "configuration kept (hyprdesk.lua, hyprdesk/): --purge to delete it")"
fi
[[ "$LYRA" == 1 ]] && hd_info "$(t "LYRA désinstallée (--lyra)" "LYRA uninstalled (--lyra)")"
[[ "$LYRA" == 0 && -n "$(lyra_bins)" ]] && hd_note "$(t "LYRA gardée : --lyra pour la retirer aussi" "LYRA kept: --lyra to remove her too")"
[[ "$MYMFA" == 1 ]] && hd_info "$(t "myMFA désinstallé, gnome-keyring rétabli (--mymfa)" "myMFA uninstalled, gnome-keyring restored (--mymfa)")"
[[ "$MYMFA" == 0 && -x "$BIN_DIR/mymfa" ]] && hd_note "$(t "myMFA gardé : --mymfa pour le retirer aussi" "myMFA kept: --mymfa to remove it too")"

if [[ "$DRY" == 0 && "$YES" == 0 ]]; then
    if [[ -t 0 ]]; then
        printf '\n  %s?%s ' "$C_ACCENT$C_BOLD" "$C_RESET"
        read -r -p "$(t "Désinstaller $(hyprdesk_produit) ? [o/N] " "Uninstall $(hyprdesk_produit)? [y/N] ")" reply
        [[ "$reply" =~ ^[oOyY] ]] || { hd_info "$(t "rien n'a été modifié" "nothing was changed")"; exit 0; }
    else
        hd_die_line "$(t "sans terminal : relancez avec --yes" "no terminal: run again with --yes")"
        exit 2
    fi
fi

# -- 1. Écran de connexion (avant le binaire, qui sait le défaire) ----------------------
# En root : le binaire du paquet ou la copie root de l'écran de connexion,
# jamais celui de ~/.local/bin, modifiable par l'utilisateur (MLG-152).
hd_section "🖥" "Écran de connexion" "Login screen"
ROOT_BIN="$(hyprdesk_root_bin || true)"
if greeter_ici && [[ -z "$ROOT_BIN" ]] && ! hyprdesk_root_helper greeter >/dev/null; then
    hd_ko "$(t "aucun binaire hyprdesk appartenant à root (/usr/bin ou /usr/local/bin) : écran de connexion non rétabli, désinstallation arrêtée" "no root-owned hyprdesk binary (/usr/bin or /usr/local/bin): login screen not restored, uninstall stopped")"
    hd_hint "$(t "après avoir vérifié le binaire : sudo install -o root -g root -m0755 <binaire> /usr/local/bin/hyprdesk, puis relancer" "after checking the binary: sudo install -o root -g root -m0755 <binary> /usr/local/bin/hyprdesk, then run again")"
    exit 1
elif greeter_ici; then
    if [[ "$DRY" == 1 ]]; then
        hd_info "$(t "ferait :" "would:") sudo $ROOT_BIN greeter setup restore"
    elif hd_sudo_ready "$(t "rendre l'écran de connexion d'avant" "restore the previous login screen")" \
        && hyprdesk_greeter_root "$ROOT_BIN" restore; then
        hd_ok "$(t "gestionnaire de connexion d'avant rétabli" "previous display manager restored")"
        TODO+=("$(t "redémarrer pour retrouver l'écran de connexion d'avant :" "reboot to get the previous login screen back:") $(hyprdesk_reboot_hint)")
    else
        hd_ko "$(t "écran de connexion non rétabli : désinstallation arrêtée (rien d'autre n'a changé)" "login screen not restored: uninstall stopped (nothing else changed)")"
        hd_cmd "sudo $ROOT_BIN greeter setup restore"
        exit 1
    fi
elif [[ "$MODE" == full ]]; then
    hd_ok "$(t "celui de Kinesis n'est plus en place : rien à rendre" "the Kinesis one is no longer in place: nothing to give back")"
elif ((KINESIS)); then
    hd_ok "$(t "votre gestionnaire de connexion reste, rien à faire" "your login manager stays, nothing to do")"
else
    hd_ok "$(t "dans la session courante : votre gestionnaire de connexion reste, rien à faire" "in the current session: your login manager stays, nothing to do")"
fi
if ((!KINESIS)); then
# La session « hyprdesk » retirée (MLG-381) : XDG_CURRENT_DESKTOP revient à sa
# valeur d'origine à la prochaine connexion, celle que pose Hyprland.
rm_system /usr/share/wayland-sessions/hyprdesk.desktop "$(t "session « hyprdesk »" "“hyprdesk” session")"
# Les préférences du portail de hyprdesk retirées (MLG-382) : le portail
# reprend ses choix par défaut ; la copie de l'utilisateur part avec
# ~/.config/xdg-desktop-portal (section Fichiers).
rm_system /usr/share/xdg-desktop-portal/hyprdesk-portals.conf "$(t "préférences du portail" "portal preferences")"
# La déclaration du backend et son activation D-Bus (MLG-384), copie système.
rm_system /usr/share/xdg-desktop-portal/portals/hyprdesk.portal "$(t "déclaration du backend de portail" "portal backend declaration")"
rm_system /usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.hyprdesk.service "$(t "activation D-Bus du backend de portail" "portal backend D-Bus activation")"
fi # sans Kinesis

# -- 2. myMFA et LYRA (demandés) ----------------------------------------------------------
# Lancé par D-Bus, sans unit à arrêter.
mymfa_stop() { pkill -u "$(id -u)" -f '(^|/)mymfa daemon$' 2>/dev/null || true; }
if [[ "$MYMFA" == 1 ]]; then
    hd_section "🔑" "myMFA" "myMFA"
    # gnome-keyring reprend le Secret Service (comme Réglages → Mots de passe).
    if hyprdesk_systemd_user; then
        do_ "$(t "gnome-keyring démasqué" "gnome-keyring unmasked")" \
            systemctl --user unmask gnome-keyring-daemon.service gnome-keyring-daemon.socket || true
        do_ "$(t "mymfa.service arrêté et désactivé" "mymfa.service stopped and disabled")" \
            systemctl --user disable --now mymfa.service || true
    else
        do_ "$(t "myMFA arrêté" "myMFA stopped")" mymfa_stop || true
    fi
    rm_path "$BIN_DIR/mymfa" "$UNIT_DIR/mymfa.service" "$UNIT_DIR/mymfa.service.d" \
        "$DATA/dbus-1/services/today.mindlog.MyMfa1.service" "$DATA/hyprdesk/src/mindlog.mymfa.clients"
    [[ "$DRY" == 1 ]] || systemctl --user start gnome-keyring-daemon.socket >/dev/null 2>&1 || true
    for d in /usr/lib/security /usr/lib64/security "/usr/lib/$(uname -m)-linux-gnu/security"; do
        [[ -f "$d/pam_mymfa.so" ]] && TODO+=("$(t "module PAM de myMFA (retirer d'abord ses lignes de /etc/pam.d) : sudo rm $d/pam_mymfa.so" "myMFA PAM module (remove its lines from /etc/pam.d first): sudo rm $d/pam_mymfa.so")")
    done
    hd_note "$(t "le coffre de myMFA n'est pas effacé : vos secrets y restent" "the myMFA vault is not deleted: your secrets stay in it")"
fi
if [[ "$LYRA" == 1 ]]; then
    hd_section "🤖" "LYRA" "LYRA"
    if [[ -f "$UNIT_DIR/hyprpanel.service" ]] && hyprdesk_systemd_user; then
        do_ "$(t "hyprpanel.service arrêté et désactivé" "hyprpanel.service stopped and disabled")" \
            systemctl --user disable --now hyprpanel.service || true
    fi
    # shellcheck disable=SC2046
    rm_path $(lyra_bins) "$UNIT_DIR/hyprpanel.service" "$DATA/hyprdesk/src/mindlog.hyprland_tools"
fi

# Kinesis : ni service, ni ligne dans hyprland.lua, tout est dans ses dossiers.
# Une session en cours continue, sur les programmes déjà chargés.
if ((KINESIS)); then
    hd_section "🗑" "Kinesis et le bureau" "Kinesis and the desktop"
    KINESIS_PAQUET="$(kinesis_tenu_par)"
    if ((!AUTRE)) && [[ -x "$BIN" ]]; then
        do_ "$(t "thème des applications retiré" "application theme removed")" "$BIN" app-theme remove || true
    fi
    if [[ -n "$KINESIS_PAQUET" ]]; then
        case "$(hyprdesk_pm)" in
            pacman) KINESIS_CMD="sudo pacman -R" ;;
            apt-get) KINESIS_CMD="sudo apt-get remove" ;;
            *) KINESIS_CMD="sudo $(hyprdesk_pm) remove" ;;
        esac
        for a in "${HYPRDESK_APPS[@]}"; do
            if ((!AUTRE)) && pkg_installed "$a"; then KINESIS_PAQUET+=" $a"; fi
        done
        TODO+=("$(t "retirer le paquet :" "remove the package:") $KINESIS_CMD $KINESIS_PAQUET")
    elif [[ "$DRY" == 1 ]]; then
        hd_info "$(t "ferait :" "would:") sudo rm — $(kinesis_fichiers "${HYPRDESK_RACINE:-}$KINESIS_LISTE" | grep -c .) $(t "fichiers de" "files of") $KINESIS_LISTE"
    elif [[ ! -f "${HYPRDESK_RACINE:-}$KINESIS_LISTE" ]]; then
        hd_ok "$(t "rien à retirer dans $KINESIS_DOSSIER" "nothing to remove in $KINESIS_DOSSIER")"
    elif hd_sudo_ready "$(t "retirer Kinesis et le bureau" "remove Kinesis and the desktop")" && kinesis_retire; then
        hd_ok "$(t "Kinesis, le bureau et la session retirés" "Kinesis, the desktop and the session removed")"
    else
        hd_ko "$(t "Kinesis non retiré : relancer la désinstallation" "Kinesis not removed: run the uninstall again")"
        exit 1
    fi
    rm_path "$STATE/install-options-kinesis" "$STATE/install-commit-kinesis"
    if hyprdesk_session_kinesis; then
        TODO+=("$(t "la session en cours continue jusqu'à la déconnexion ; choisir ensuite une autre session" "the current session goes on until you log out; then choose another session")")
    fi
else
# -- 3. Service et démon ------------------------------------------------------------------
hd_section "⚙" "Arrêt de Kinesis" "Stopping Kinesis"
if [[ "$IN_SESSION" == 1 && -x "$BIN" && "$DRY" == 0 ]] && "$BIN" status >/dev/null 2>&1; then
    # Fenêtres rendues au tiling avant l'arrêt (mode « pas de bureau »).
    "$BIN" hide >/dev/null 2>&1 || true
    sleep 0.5
fi
# Le superviseur d'abord : lui en vie, le démon reviendrait.
stop_hyprdesk() {
    systemctl --user disable --now hyprdesk.service hyprdesk-portal.service >/dev/null 2>&1 || true
    demons | xargs -r kill 2>/dev/null || true
    for _ in $(seq 1 30); do
        [[ -n "$(demons)" ]] || break
        sleep 0.5
    done
    if ! hyprdesk_session_kinesis && "$BIN" status >/dev/null 2>&1; then "$BIN" quit >/dev/null 2>&1 || true; fi
    # Le backend de portail aussi (MLG-384) ; son activation D-Bus part avec
    # le fichier retiré ci-dessous.
    pgrep -u "$(id -u)" -x hyprdesk-portal | sans_kinesis | xargs -r kill 2>/dev/null || true
}
# Les programmes de kinesis_desktop ont les mêmes noms : ceux de sa session,
# ouverte à côté, ne sont pas à arrêter.
sans_kinesis() {
    local p
    while read -r p; do
        [[ "$(readlink "/proc/$p/exe" 2>/dev/null)" == "$KINESIS_DOSSIER"/* ]] || echo "$p"
    done
}
demons() { pgrep -u "$(id -u)" -f '(^|/)(hyprdesk|kinesis_desktop)( .*)? start$' | sans_kinesis; }
do_ "$(t "Kinesis et son portail arrêtés, plus lancés à la connexion" "Kinesis and its portal stopped, no longer started at login")" \
    stop_hyprdesk || true
rm_path "$UNIT_DIR/hyprdesk.service" "$UNIT_DIR/hyprdesk.service.d" \
    "$UNIT_DIR/hyprdesk-portal.service" \
    "$DATA/dbus-1/services/org.freedesktop.impl.portal.desktop.hyprdesk.service" \
    "$DATA/xdg-desktop-portal/portals/hyprdesk.portal"
[[ "$DRY" == 1 ]] || systemctl --user daemon-reload >/dev/null 2>&1 || true

# -- 4. hyprland.lua et binds.lua ---------------------------------------------------------
hd_section "📝" "Configuration Hyprland" "Hyprland configuration"
HAS_HYPRLOCK=0
command -v hyprlock >/dev/null 2>&1 && HAS_HYPRLOCK=1
# Nettoie un fichier Lua de Hyprland ; la sortie va sur stdout.
clean_lua() {
    awk -v hyprlock="$HAS_HYPRLOCK" '
        # Démarrage posé par install.sh : le commentaire et sa suite, puis la ligne.
        /-- hyprdesk : démarrage à la connexion/ { skip = 1; next }
        skip && /^[[:space:]]*--/ { next }
        { skip = 0 }
        /systemctl --user start hyprdesk\.service/ { next }
        /^[[:space:]]*hl\.exec_cmd\("[^"]*hyprdesk start"\)/ { next }
        /^[[:space:]]*-- hyprdesk : verrouillage \(écrit par scripts\/install\.sh\)/ { next }
        # Services mis en commentaire par hyprdesk : remis en marche.
        /^[[:space:]]*-- hl\.exec_cmd\(.*\)[[:space:]]*--.*(géré par hyprdesk|retiré : hyprdesk)/ {
            match($0, /^[[:space:]]*/); ind = substr($0, 1, RLENGTH)
            line = substr($0, RLENGTH + 1); sub(/^-- /, "", line)
            sub(/\)[[:space:]]*--.*$/, ")", line)
            print ind line; next
        }
        # SUPER + L : rendu à hyprlock s il est là.
        /^[[:space:]]*hl\.bind\(.*exec_cmd\("[^"]*hyprdesk lock"\)/ && hyprlock == 1 {
            sub(/exec_cmd\("[^"]*hyprdesk lock"\)/, "exec_cmd(\"hyprlock\")")
            sub(/description = "hyprdesk : verrouiller"/, "description = \"Verrouiller (hyprlock)\"")
            print; next
        }
        # Raccourcis et lancements qui appellent hyprdesk, sur une ligne : en commentaire.
        /^[[:space:]]*hl\.(bind|exec_cmd)\(.*"[^"]*hyprdesk( [^"]*)?"/ && /\)[[:space:]]*(--.*)?$/ {
            match($0, /^[[:space:]]*/)
            print substr($0, 1, RLENGTH) "-- " substr($0, RLENGTH + 1) " -- hyprdesk désinstallé"; next
        }
        { print }
    ' "$1" | awk '
        # Bloc de démarrage resté vide : retiré.
        { lines[NR] = $0 }
        END {
            for (i = 1; i <= NR; i++) {
                if (lines[i] ~ /^hl\.on\("hyprland\.start", function\(\)[[:space:]]*$/ && lines[i + 1] ~ /^end\)[[:space:]]*$/) { i++; continue }
                print lines[i]
            }
        }'
}
config_errors() { [[ "$IN_SESSION" == 1 ]] && hyprctl configerrors 2>/dev/null | grep -v '^[[:space:]]*$' || true; }
EDITED=()
ERRORS_BEFORE="$(config_errors)"
# --restore : ces fichiers reviennent tels qu'avant hyprdesk (plus bas).
CLEAN_FILES=("$HYPR_CONF" "$HYPR_DIR/binds.lua" "$HYPR_DIR/autostart.lua")
# Agent polkit rendu à hyprdesk (MLG-703) : les fichiers où ses lancements ont
# été mis en commentaire (ui/startup.lua…) sont nettoyés eux aussi.
POLKIT_REC="$STATE/polkit-take"
if [[ -f "$POLKIT_REC" ]]; then
    while read -r kind a _; do
        [[ "$kind" == file && -f "$a" && " ${CLEAN_FILES[*]} " != *" $a "* ]] && CLEAN_FILES+=("$a")
    done < "$POLKIT_REC"
fi
[[ "$RESTORE" == 1 ]] && CLEAN_FILES=() && hd_ok "$(t "remis comme avant plus bas (--restore)" "put back as before further down (--restore)")"
for f in "${CLEAN_FILES[@]}"; do
    [[ -f "$f" ]] || continue
    new="$(clean_lua "$f")"
    if [[ "$new" == "$(cat "$f")" ]]; then
        hd_ok "${f/#$HOME/\~} : $(t "rien à retirer" "nothing to remove")"
        continue
    fi
    if [[ "$DRY" == 1 ]]; then
        hd_info "$(t "ferait :" "would:") ${f/#$HOME/\~}"
        diff <(cat "$f") <(printf '%s\n' "$new") | sed -n 's/^< /      - /p; s/^> /      + /p' | head -20 || true
        continue
    fi
    backup_once "$f"
    printf '%s\n' "$new" > "$f"
    EDITED+=("$f")
    hd_ok "${f/#$HOME/\~} $(t "nettoyé (copie :" "cleaned up (backup:") ${f##*/}$BAK_SUFFIX)"
done
if ((${#EDITED[@]} > 0)) && [[ "$IN_SESSION" == 1 ]]; then
    hyprctl reload >/dev/null 2>&1 || true
    sleep 0.5
    if [[ "$(config_errors)" != "$ERRORS_BEFORE" ]]; then
        # Une erreur nouvelle : les fichiers d'avant reviennent.
        for f in "${EDITED[@]}"; do cp -p "$f$BAK_SUFFIX" "$f"; done
        hyprctl reload >/dev/null 2>&1 || true
        hd_warn "$(t "Hyprland signalait une erreur : fichiers remis comme avant" "Hyprland reported an error: files put back as they were")"
        TODO+=("$(t "nettoyer hyprland.lua à la main (lignes « hyprdesk »)" "clean up hyprland.lua by hand (“hyprdesk” lines)")")
    else
        hd_ok "$(t "Hyprland rechargé, sans nouvelle erreur" "Hyprland reloaded, no new error")"
    fi
fi
# Ses services : réactivés (ou démasqués), puis lancés au prochain démarrage
# de session ; --restore les remet par l'état d'origine.
if [[ -f "$POLKIT_REC" && "$RESTORE" != 1 ]] && hyprdesk_systemd_user; then
    while read -r kind a b; do
        [[ "$kind" == unit && -n "$a" ]] || continue
        if [[ "$b" == masked ]]; then
            do_ "$(t "$a démasqué (agent polkit d'avant)" "$a unmasked (previous polkit agent)")" systemctl --user unmask "$a" || true
        else
            do_ "$(t "$a réactivé (agent polkit d'avant)" "$a re-enabled (previous polkit agent)")" systemctl --user enable "$a" || true
        fi
    done < "$POLKIT_REC"
fi
[[ "$DRY" == 1 || ! -f "${POLKIT_REC:-}" ]] || rm -f "$POLKIT_REC"
if [[ -f "$STATE/install-options" ]] && grep -qx -- --remove-hyprpaper "$STATE/install-options"; then
    TODO+=("$(t "fond d'écran : hyprpaper avait été retiré à l'installation" "wallpaper: hyprpaper was removed at install time") — $(
        if hyprdesk_systemd_user; then echo "systemctl --user enable --now hyprpaper.service"
        else echo 'hl.exec_cmd("hyprpaper") (hyprland.lua)'; fi)")
fi

# -- 5. Thème des applications ------------------------------------------------------------
# Tout ce que le moteur de thème a posé (blocs et imports GTK 3/4, inclusion
# kitty, Thunar, Qt, fragments Hyprland), retiré par hyprdesk lui-même tant
# que son binaire est là (il connaît les fichiers réglés et ses marqueurs) ;
# sinon, motifs connus. Aussi avant --restore : une origine plus ancienne ne
# couvre pas tous ces fichiers.
if ((!AUTRE)); then
hd_section "🎨" "Thème des applications" "Application theme"
strip_lines() { # strip_lines <fichier> <motif awk> : lignes de hyprdesk retirées
    local f="$1" re="$2"
    [[ -f "$f" ]] && grep -Eq "$re" "$f" || return 0
    if [[ "$DRY" == 1 ]]; then hd_info "$(t "ferait :" "would:") ${f/#$HOME/\~}"; return 0; fi
    backup_once "$f"
    grep -Ev "$re" "$f" > "$f.hyprdesk-tmp" || true
    mv -f "$f.hyprdesk-tmp" "$f"
    hd_ok "${f/#$HOME/\~} $(t "nettoyé" "cleaned up")"
}
strip_block() { # strip_block <fichier> : bloc du moteur de thème retiré
    local f="$1"
    [[ -f "$f" ]] && grep -q '\[hyprdesk-theme-engine\] début du bloc' "$f" || return 0
    if [[ "$DRY" == 1 ]]; then hd_info "$(t "ferait :" "would:") ${f/#$HOME/\~}"; return 0; fi
    backup_once "$f"
    awk '/\[hyprdesk-theme-engine\] début du bloc/{skip=1} !skip{print} /\[hyprdesk-theme-engine\] fin du bloc/{skip=0}' \
        "$f" > "$f.hyprdesk-tmp" || true
    mv -f "$f.hyprdesk-tmp" "$f"
    hd_ok "${f/#$HOME/\~} $(t "nettoyé" "cleaned up")"
}
REMOVED_OK=0
if [[ -x "$BIN" ]]; then
    REMOVE_ARGS=(app-theme remove)
    [[ "$DRY" == 1 ]] && REMOVE_ARGS+=(--dry-run)
    if REMOVED="$("$BIN" "${REMOVE_ARGS[@]}" 2>&1)"; then
        while IFS= read -r line; do
            [[ -n "$line" ]] || continue
            if [[ "$DRY" == 1 ]]; then hd_info "$(t "ferait :" "would:") ${line//$HOME/\~}"; else hd_ok "${line//$HOME/\~}"; fi
        done <<< "$REMOVED"
        REMOVED_OK=1
    else
        hd_warn "$(t "thème des applications : retrait par Kinesis impossible, motifs connus" "application theme: removal by Kinesis failed, known patterns") ($REMOVED)"
    fi
fi
# Repli (binaire absent ou en échec) et restes d'avant le moteur de thème ;
# à blanc, seulement si hyprdesk n'a pas déjà listé ses actions.
if [[ "$REMOVED_OK" == 0 || "$DRY" == 0 ]]; then
    strip_lines "$CFG/kitty/kitty.conf" '^# Thème de hyprdesk \(|^# \[hyprdesk-theme-engine\]|^include .*hyprdesk-theme\.conf'
    for css in "$CFG/gtk-3.0/gtk.css" "$CFG/gtk-4.0/gtk.css"; do
        strip_block "$css"
        strip_lines "$css" '^/\* Thème de Thunar par hyprdesk|^/\* \[hyprdesk-theme-engine\]|^@import url\(".*hyprdesk-thunar\.css"\);'
    done
    rm_path "$CFG/kitty/hyprdesk-theme.conf" "$CFG/gtk-3.0/hyprdesk-thunar.css" \
        "$CFG"/qt6ct/colors/hyprdesk-*.conf "$CFG/hypr/theme/hyprland.conf" "$CFG/hypr/theme/hyprlock.conf"
    [[ "$DRY" == 1 ]] || rmdir "$CFG/hypr/theme" 2>/dev/null || true
fi
fi # sans l'autre bureau
[[ "$RESTORE" == 1 ]] && hd_note "$(t "fichiers d'avant Kinesis remis plus bas (--restore)" "files from before Kinesis put back further down (--restore)")"

# -- 5 bis. Comme avant (--restore) --------------------------------------------------------
if [[ "$RESTORE" == 1 ]]; then
    hd_section "⏪" "Comme avant Kinesis" "As before Kinesis"
    [[ "$DRY" == 1 ]] || mkdir -p "$KEEP"
    origine_restore "$KEEP"
    if [[ "$DRY" == 0 ]]; then
        # L'état d'origine part avec la config (--purge) : une copie reste.
        cp -a "$ORIGINE_DIR" "$KEEP/origine"
        if [[ "$IN_SESSION" == 1 ]]; then
            hyprctl reload >/dev/null 2>&1 || true
            hd_ok "$(t "Hyprland rechargé" "Hyprland reloaded")"
        fi
        TODO+=("$(t "état d'avant la restauration, et l'état d'origine :" "state before the restore, and the original state:") ${KEEP/#$HOME/\~}/")
        TODO+=("$(t "se reconnecter pour repartir d'une session propre" "log out and back in to start from a clean session")")
    fi
fi

fi # sans Kinesis
# -- 6. Fichiers ---------------------------------------------------------------------------
hd_section "🗑" "Fichiers" "Files"
# Les binaires du bureau (scripts/deps.sh, HYPRDESK_BINARIES, MLG-442), ceux
# que install.sh pose en compilation.
((KINESIS)) || for b in "${HYPRDESK_BINARIES[@]}" hyprdesk-greeter; do rm_path "$BIN_DIR/$b"; done
# Les Réglages en programme (MLG-799) : le lien, l'entrée de menu, l'icône.
if ((!KINESIS)) && [[ -L "$BIN_DIR/$HYPRDESK_REGLAGES" ]]; then
    rm_path "$BIN_DIR/$HYPRDESK_REGLAGES" "$DATA/applications/$HYPRDESK_REGLAGES.desktop" \
        "$DATA/icons/hicolor/scalable/apps/$HYPRDESK_REGLAGES.svg"
fi
# Applications autonomes posées pour l'utilisateur : chacune par son script
# (binaire, commande, entrée .desktop, icône, licences) ; les notes restent.
for a in "${HYPRDESK_APPS[@]}"; do
    ((!AUTRE)) || break
    [[ -e "$BIN_DIR/$(hyprdesk_app "$a" 2)" || -e "$BIN_DIR/$(hyprdesk_app "$a" 6)" || -L "$BIN_DIR/$a" ]] || continue
    do_ "$(hyprdesk_apps_noms "$a") $(t "retiré" "removed")" bash "packaging/$a/uninstall.sh" --bin-dir "$BIN_DIR" || true
done
((KINESIS)) || rm_path "$DATA/fonts/hyprdesk"
((AUTRE)) || rm_path "$CFG/hyprpanel/context.d/hyprdesk.md" "$CFG/hyprdesk-mimeapps.list"
# HyprNote, éditeur par défaut des fichiers texte (MLG-706) : ses lignes
# partent avec lui, les autres choix restent.
if ((!AUTRE)) && grep -qF "=$HYPRNOTE_DESKTOP" "$CFG/mimeapps.list" 2>/dev/null; then
    do_ "$(t "KNotes n'est plus l'éditeur par défaut des fichiers texte" "KNotes is no longer the default text editor")" \
        hyprdesk_hyprnote_defaults_remove "$CFG/mimeapps.list" || true
fi
if ((!KINESIS)); then
# Copies root de la compilation (/usr/local/bin : écran de connexion,
# gestes root), rendues inutiles une fois l'écran de connexion rétabli.
rm_system /usr/local/bin/hyprdesk "$(t "copie root de Kinesis" "root copy of Kinesis")"
for b in kgreeter hyprdesk-greeter; do
    rm_system "/usr/local/bin/$b" "$(t "copie root de l'écran de connexion" "root copy of the login screen")"
done
# Helper root de la compilation (MLG-507) et sa politique polkit.
rm_system /usr/local/bin/hyprdesk-helper "$(t "helper root de Kinesis" "Kinesis root helper")"
rm_system /usr/share/polkit-1/actions/io.github.jacquesh82.hyprdesk.helper-local.policy "$(t "politique polkit du helper root" "root helper polkit policy")"
# Sélecteur du partage d'écran (MLG-428) : le bloc de hyprdesk retiré de
# xdph.conf (copie d'abord ; un sélecteur choisi par vous reste) et son
# lanceur, qui appelle hyprdesk-portal --selecteur-partage, retiré ensuite.
XDPH_CONF="$HYPR_DIR/xdph.conf"
XDPH_MARK="# hyprdesk : sélecteur du partage d'écran au thème (MLG-428)"
if [[ -f "$XDPH_CONF" ]] && grep -qxF "$XDPH_MARK" "$XDPH_CONF"; then
    if [[ "$DRY" == 1 ]]; then
        hd_info "$(t "ferait :" "would:") ${XDPH_CONF/#$HOME/\~} $(t "sans le sélecteur de Kinesis" "without the Kinesis picker")"
    else
        backup_once "$XDPH_CONF"
        awk -v mark="$XDPH_MARK" '
            $0 == mark { skip = 1; next }
            skip && /^screencopy[[:space:]]*\{[[:space:]]*$/ { next }
            skip && /custom_picker_binary.*hyprdesk-share-picker/ { next }
            skip && /^\}[[:space:]]*$/ { skip = 0; next }
            { skip = 0; print }
        ' "$XDPH_CONF" > "$XDPH_CONF.hyprdesk-tmp" && mv -f "$XDPH_CONF.hyprdesk-tmp" "$XDPH_CONF"
        # Fichier créé par hyprdesk, resté vide : retiré.
        grep -q '[^[:space:]]' "$XDPH_CONF" || rm -f -- "$XDPH_CONF"
        hd_ok "${XDPH_CONF/#$HOME/\~} : $(t "sélecteur de Kinesis retiré" "Kinesis picker removed")"
        TODO+=("$(t "partage d'écran : xdph relit xdph.conf à la prochaine connexion" "screen sharing: xdph reads xdph.conf again at the next login")")
    fi
fi
rm_path "$DATA/hyprdesk/hyprdesk-share-picker"
fi # sans Kinesis
[[ "$DRY" == 1 ]] || { command -v fc-cache >/dev/null 2>&1 && fc-cache -f >/dev/null 2>&1; } || true
# Sources, état et cache servent aux deux bureaux : gardés tant que l'autre est là.
if [[ "$PURGE" == 1 ]]; then
    if ((KINESIS)); then
        rm_path "$CFG/kinesis" "$DATA/kinesis_desktop"
    else
        rm_path "$HYPR_DIR/hyprdesk.lua" "$HYPR_DIR/hyprdesk.meta.lua" "$HYPR_DIR/hyprdesk"
    fi
    ((AUTRE)) || rm_path "$DATA/hyprdesk" "$STATE" "$CACHE"
elif ((KINESIS)); then
    ((AUTRE)) || rm_path "$CACHE"
    hd_note "$(t "gardés pour une réinstallation :" "kept for a reinstall:") ~/.config/kinesis"
elif ((AUTRE)); then
    hd_note "$(t "gardés pour une réinstallation :" "kept for a reinstall:") ~/.config/hypr/hyprdesk.lua, ~/.config/hypr/hyprdesk/"
else
    rm_path "$CACHE"
    hd_note "$(t "gardés pour une réinstallation :" "kept for a reinstall:") ~/.config/hypr/hyprdesk.lua, ~/.config/hypr/hyprdesk/, ${DATA/#$HOME/\~}/hyprdesk"
fi

# -- Bilan ---------------------------------------------------------------------------------
hd_section "📝" "Ce qu'il reste à faire" "What is left to do"
if ((!KINESIS)) && { [[ "$PKG_KEPT" == 1 ]] || pkg_owned /usr/bin/hyprdesk; }; then
    TODO+=("$(t "le paquet hyprdesk reste installé (binaires de /usr/bin, session « hyprdesk ») : $(pkg_remove_cmd) le retire" "the hyprdesk package stays installed (binaries in /usr/bin, “hyprdesk” session): $(pkg_remove_cmd) removes it")")
fi
((!KINESIS)) && [[ "$MODE" == hyprland ]] && TODO+=("$(t "votre session Hyprland continue sans Kinesis dès la prochaine connexion (ou hyprctl reload)" "your Hyprland session goes on without Kinesis from the next login (or hyprctl reload)")")
((KINESIS)) || [[ "$RESTORE" == 1 ]] || TODO+=("$(t "restent à vous, chargés par hyprland.lua : inputs.lua, monitors.lua, binds.lua, autostart.lua (--restore : tout comme avant)" "yours to keep, loaded by hyprland.lua: inputs.lua, monitors.lua, binds.lua, autostart.lua (--restore: everything as before)")")
i=1
for item in "${TODO[@]}"; do
    printf '  %s%d.%s %s\n' "$C_ACCENT$C_BOLD" "$i" "$C_RESET" "$item"
    i=$((i + 1))
done
echo
if [[ "$DRY" == 1 ]]; then
    hd_panel "$C_CYAN" "$C_CYAN$C_BOLD$I_INFO $(t "essai à blanc : rien n'a été modifié" "dry run: nothing was changed")$C_RESET" \
        "$(t "relancez sans --dry-run pour désinstaller" "run again without --dry-run to uninstall")"
else
    hd_panel "$C_GREEN" "$C_GREEN$C_BOLD$I_OK $(t "$PRODUIT est désinstallé" "$PRODUIT is uninstalled")$C_RESET" \
        "$(t "pour revenir : ./scripts/install.sh" "to come back: ./scripts/install.sh")"
fi
echo
