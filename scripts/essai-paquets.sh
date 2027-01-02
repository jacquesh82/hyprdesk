#!/usr/bin/env bash
# Essaie les paquets de dist/ dans des conteneurs nus : chacun doit marcher
# seul, sans les autres (MLG-700). Rien n'est installé sur cette machine.
#
#   scripts/essai-paquets.sh                      toutes les distributions
#   scripts/essai-paquets.sh fedora:44 …          seulement celles-là
#   PAQUETS=<dossier> scripts/essai-paquets.sh    paquets d'un autre dossier
#
# Pour chaque paquet (hyprdesk, puis packaging/applications.tsv), dans un
# conteneur à lui : installation par le gestionnaire de paquets ; aucun autre
# programme de hyprdesk n'arrive avec lui ; ses bibliothèques, liées ou
# chargées à l'exécution, sont là ; ses commandes répondent ; retrait complet.
# Puis tous les paquets ensemble, dans un dernier conteneur. kinesis_desktop
# (scripts/package.sh --kinesis) est essayé s'il est là : seul, sans rien
# d'Hyprland, puis à côté de hyprdesk.
#   BUREAUX=1 scripts/essai-paquets.sh            les bureaux seulement
set -euo pipefail
cd "$(dirname "$0")/.."

PAQUETS="$(readlink -f "${PAQUETS:-dist}")"
DISTRIBUTIONS=("$@")
((${#DISTRIBUTIONS[@]})) || DISTRIBUTIONS=(debian:sid ubuntu:26.04 fedora:44 archlinux:latest opensuse/tumbleweed:latest)

# Programmes du bureau, et « commande|binaire » de chaque application.
# shellcheck disable=SC2034
HYPRDESK_ROOT="$PWD"
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
# hyprdesk-greeter : le nom de kgreeter jusqu'à la 0.5.2, un lien depuis.
BUREAU="${HYPRDESK_BINARIES[*]} hyprdesk-greeter hyprdesk-helper $HYPRDESK_REGLAGES"

# Dans le conteneur : <gestionnaire> <programmes attendus> <fichiers…>, et APPS,
# les commandes et les programmes de packaging/applications.tsv.
read -r -d '' DEDANS <<'FIN' || true
set -u
pm="$1" attendus="$2"; shift 2
ko() { echo "    ÉCHEC : $*"; exit 1; }
installer() {
    case "$pm" in
        apt) export DEBIAN_FRONTEND=noninteractive
             apt-get -qq update && apt-get -y -qq install --no-install-recommends "$@" ;;
        dnf) dnf -y -q install --setopt=install_weak_deps=False "$@" ;;
        pacman) pacman -Syu --noconfirm && pacman -U --noconfirm "$@" ;;
        zypper) zypper -n --gpg-auto-import-keys ref && zypper -n in --no-recommends --allow-unsigned-rpm "$@" ;;
    esac
}
retirer() {
    case "$pm" in
        apt) apt-get -y -qq remove "$@" ;;
        dnf) dnf -y -q remove "$@" ;;
        pacman) pacman -R --noconfirm "$@" ;;
        zypper) zypper -n rm "$@" ;;
    esac
}
# Les programmes de hyprdesk présents (hyprland, hyprctl… ne sont pas à lui).
presents() {
    local b n
    for b in /usr/bin/hyprdesk /usr/bin/hyprdesk-* /usr/bin/kgreeter $(printf '/usr/bin/%s ' $APPS) /usr/bin/kinesis_desktop; do
        [ -e "$b" ] && { n="${b##*/}"; printf '%s\n' "$n"; }
    done | sort
}
installer "$@" >/tmp/journal 2>&1 || { tail -15 /tmp/journal; ko "installation"; }
voulus="$(printf '%s\n' $attendus | sort)"
[ "$(presents)" = "$voulus" ] || ko "programmes posés : $(presents | tr '\n' ' ')— attendus : $attendus"
for l in libwayland-client.so.0 libwayland-egl.so.1 libxkbcommon.so.0 libvulkan.so.1 libEGL.so.1; do
    ldconfig -p | grep -q "$l" || ko "$l absente : le paquet ne la demande pas"
done
for b in $attendus; do
    manque="$(ldd "/usr/bin/$b" 2>&1 | grep 'not found')" && ko "$b : $manque"
done
for b in $attendus; do
    case "$b" in
        # Les compagnons du bureau n'ont pas tous --version.
        hyprdesk-lock|kgreeter|hyprdesk-greeter|hyprdesk-polkit|hyprdesk-portal|hyprdesk-theme-engine|hyprdesk-index|hyprdesk-screensaver) continue ;;
    esac
    v="$("$b" --version 2>&1 </dev/null | head -1)"
    case "$v" in *[0-9].[0-9]*) ;; *) ko "$b --version : $v" ;; esac
done
# kinesis_desktop : tout est dans son dossier, Kinesis compris.
k=/usr/lib/kinesis_desktop
if [ -d "$k" ]; then
    for b in "$k"/*; do
        [ "${b##*/}" = session ] && continue
        manque="$(ldd "$b" 2>&1 | grep 'not found')" && ko "$b : $manque"
    done
    v="$(kinesis_desktop --version 2>&1 </dev/null | head -1)"
    case "$v" in "kinesis_desktop "[0-9]*) ;; *) ko "kinesis_desktop --version : $v" ;; esac
    for l in hyprdesk:kinesis_desktop hyprdesk-greeter:kgreeter; do
        [ "$(readlink "$k/${l%:*}")" = "${l#*:}" ] || ko "$k/${l%:*} : lien vers ${l#*:} attendu"
    done
    # Kinesis lit une configuration.
    echo 'hl.config({ general = { gaps_in = 4 } })' > /tmp/essai.lua
    "$k/kinesis" check /tmp/essai.lua >/tmp/journal 2>&1 || { tail -5 /tmp/journal; ko "kinesis check"; }
    for f in $(sed -n 's/^\(Try\)\?Exec=\([^ ]*\).*/\2/p' /usr/share/wayland-sessions/kinesis_desktop.desktop \
        /usr/share/dbus-1/services/*kinesis_desktop.service); do
        [ -x "$f" ] || ko "$f, nommé par la session ou le portail, absent"
    done
    [ "$(readlink -f /usr/bin/kinesis)" = "$k/kinesis" ] || ko "commande kinesis absente"
    # Les Réglages, sous leur nom et au menu.
    [ "$(readlink -f /usr/bin/kinesis-settings)" = "$k/kinesis_desktop" ] || ko "commande kinesis-settings absente"
    v="$(kinesis-settings --version 2>&1 </dev/null | head -1)"
    case "$v" in "kinesis-settings "[0-9]*) ;; *) ko "kinesis-settings --version : $v" ;; esac
    for f in applications/kinesis-settings.desktop icons/hicolor/scalable/apps/kinesis-settings.svg; do
        [ -f "/usr/share/$f" ] || ko "/usr/share/$f absent"
    done
    # La session n'emploie que des options que ce Kinesis connaît.
    "$k/kinesis" --help > /tmp/aide 2>&1
    for o in $(sed -n 's/^exec "$dossier\/kinesis"//p' "$k/session" | grep -oE -e '--[a-z-]+'); do
        grep -qwF -e "$o" /tmp/aide || ko "la session emploie $o, que Kinesis n'a pas"
    done
    [ -f /etc/pam.d/kinesis_desktop-lock ] || ko "/etc/pam.d/kinesis_desktop-lock absent"
    case " $attendus " in
        *" hyprdesk "*) ;;
        *) command -v Hyprland >/dev/null && ko "Hyprland est arrivé avec kinesis_desktop"
           [ -e /usr/lib/systemd/user/hyprdesk.service ] && ko "l'unit de hyprdesk est là" ;;
    esac
fi
# Les Réglages en programme (MLG-799) : le lien mène au bureau et se nomme.
case " $attendus " in *" hyprdesk "*)
    [ "$(readlink /usr/bin/hyprdesk-settings)" = hyprdesk ] || ko "lien hyprdesk-settings absent"
    v="$(hyprdesk-settings --version 2>&1 </dev/null | head -1)"
    case "$v" in "hyprdesk-settings "[0-9]*) ;; *) ko "hyprdesk-settings --version : $v" ;; esac
    [ -f /usr/share/applications/hyprdesk-settings.desktop ] || ko "entrée de menu des Réglages absente" ;;
esac
for d in /usr/share/applications/io.github.jacquesh82.Hypr*.desktop; do
    [ -e "$d" ] || continue
    x="$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' "$d" | head -1)"
    command -v "$x" >/dev/null || ko "${d##*/} lance $x, absent"
done
noms=""
for f in "$@"; do n="${f##*/}"; noms="$noms $(printf '%s' "$n" | sed 's/[-_][0-9].*//')"; done
retirer $noms >/tmp/journal 2>&1 || { tail -15 /tmp/journal; ko "retrait"; }
[ -z "$(presents)" ] || ko "restent après le retrait : $(presents | tr '\n' ' ')"
echo "    ok"
FIN

# paquet <nom> <gestionnaire> : son fichier dans PAQUETS.
paquet() {
    local f
    case "$2" in
        apt) f=("$PAQUETS/$1"_[0-9]*.deb) ;;
        dnf|zypper) f=("$PAQUETS/$1"-[0-9]*.rpm) ;;
        pacman) f=("$PAQUETS/$1"-[0-9]*.pkg.tar.zst) ;;
    esac
    [[ ${#f[@]} == 1 && -f "${f[0]}" ]] || { echo "paquet $1 ($2) introuvable ou en double dans $PAQUETS" >&2; return 1; }
    basename "${f[0]}"
}
ECHECS=()
# essai <distribution> <gestionnaire> <titre> <programmes> <paquet…>
essai() {
    local d="$1" pm="$2" titre="$3" attendus="$4" p f fichiers=()
    shift 4
    for p in "$@"; do f="$(paquet "$p" "$pm")" || { ECHECS+=("$d : $p"); return 0; }; fichiers+=("/p/$f"); done
    echo "  $titre"
    timeout 900 docker run --rm -e APPS="$(hyprdesk_apps_rows | cut -f1,2 | tr '\t\n' '  ')" -v "$PAQUETS:/p:ro" "$d" \
        bash -c "$DEDANS" essai "$pm" "$attendus" "${fichiers[@]}" || ECHECS+=("$d : $titre")
}

for d in "${DISTRIBUTIONS[@]}"; do
    case "$d" in
        debian*|ubuntu*) pm=apt ;;
        fedora*) pm=dnf ;;
        archlinux*) pm=pacman ;;
        opensuse*) pm=zypper ;;
        *) echo "distribution inconnue : $d" >&2; exit 2 ;;
    esac
    echo "== $d"
    TOUT=()
    PROGRAMMES=""
    # openSUSE : le rpm du bureau demande des noms de paquets de Fedora
    # (MLG-701) ; les applications seulement, en attendant.
    if [[ "$pm" != zypper ]]; then
        essai "$d" "$pm" "hyprdesk seul" "$BUREAU" hyprdesk
        TOUT+=(hyprdesk)
        PROGRAMMES="$BUREAU"
    fi
    # Un nom Debian n'a pas de « _ ». openSUSE : comme hyprdesk, plus haut.
    nom=kinesis_desktop
    [[ "$pm" == apt ]] && nom=kinesis-desktop
    if [[ "$pm" != zypper ]] && compgen -G "$PAQUETS/${nom}"[-_][0-9]* >/dev/null; then
        essai "$d" "$pm" "$nom seul" kinesis_desktop "$nom"
        essai "$d" "$pm" "$nom à côté de hyprdesk" "$BUREAU kinesis_desktop" hyprdesk "$nom"
    fi
    [[ "${BUREAUX:-0}" == 0 ]] || continue
    while IFS=$'\t' read -r nom binaire _ _ _ ancien; do
        essai "$d" "$pm" "$nom seul" "$nom $binaire $ancien" "$nom"
        TOUT+=("$nom")
        PROGRAMMES+=" $nom $binaire $ancien"
    done < <(grep -v '^#' packaging/applications.tsv)
    # Avant la version de séparation, les applications refusent hyprdesk.
    if hyprdesk_version_ge "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" \
        "$(sed -n 's/^SEPARATION=//p' scripts/package.sh)"; then
        essai "$d" "$pm" "tous ensemble" "$PROGRAMMES" "${TOUT[@]}"
    else
        echo "  tous ensemble : pas avant la version $(sed -n 's/^SEPARATION=//p' scripts/package.sh)"
    fi
done

if ((${#ECHECS[@]})); then
    printf 'ÉCHEC — %s\n' "${ECHECS[@]}" >&2
    exit 1
fi
echo "Chaque paquet marche seul."
