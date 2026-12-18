#!/usr/bin/env bash
# Essai à sec des scripts d'installation des composants autonomes (MLG-461,
# packaging/<composant>/install.sh et uninstall.sh), lancé par
# scripts/verify.sh après la compilation :
#
#   bash scripts/verifier-composants.sh [<dossier des binaires construits>]
#
# Chaque script tourne en --dry-run dans un dossier personnel jetable, sans
# bus de session ni Wayland (systemctl --user ne joint aucun gestionnaire),
# avec un /usr/bin vide à la place du paquet : il doit finir sans erreur,
# dire ce qu'il ferait (la compilation, les gestes root, les services) et
# n'écrire nulle part. Rien n'est installé, rien n'est lancé en root.
set -euo pipefail
cd "$(dirname "$0")/.."
bins="${1:-target/debug}"
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/home" "$tmp/run" "$tmp/sys"
fails=0

# essai <code attendu> <motif attendu|-> <script> <arguments…>
essai() {
    local want="$1" motif="$2" script="$3" rc=0 out
    shift 3
    out="$(env -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE \
        -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_STATE_HOME -u HD_LOG -u HYPRDESK_ROOT_VIA \
        HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" HYPRDESK_COMP_SYSTEM_BIN="$tmp/sys" \
        RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" \
        HYPRDESK_COLOR=0 UI=fr bash "$script" "$@" </dev/null 2>&1)" || rc=$?
    if [[ "$rc" != "$want" ]]; then
        printf 'KO %s %s : code %s, attendu %s\n%s\n' "$script" "$*" "$rc" "$want" "$out" >&2
        fails=$((fails + 1))
    elif [[ "$motif" != - && "$out" != *"$motif"* ]]; then
        printf 'KO %s %s : « %s » absent de la sortie\n%s\n' "$script" "$*" "$motif" "$out" >&2
        fails=$((fails + 1))
    else
        printf 'ok %s %s\n' "$script" "$*"
    fi
}

# composant:binaire:ce que dit l'essai avec --binary
for spec in \
    "lock:hyprdesk-lock:/etc/pam.d/hyprdesk-lock" \
    "greeter:hyprdesk-greeter:greeter setup install" \
    "polkit:hyprdesk-polkit:hyprdesk-polkit.service" \
    "theme-engine:hyprdesk-theme-engine:hyprdesk-theme-engine list" \
    "portal:hyprdesk-portal:org.freedesktop.impl.portal.desktop.hyprdesk.service"; do
    IFS=: read -r c b motif <<< "$spec"
    essai 0 "--bin $b" "packaging/$c/install.sh" --dry-run
    essai 0 "$motif" "packaging/$c/install.sh" --dry-run --no-deps --binary "$bins/$b"
    essai 0 - "packaging/$c/uninstall.sh" --dry-run
    essai 0 "Options" "packaging/$c/install.sh" --help
    essai 2 - "packaging/$c/install.sh" --dry-run --option-inconnue
done
# Paquet (PKGBUILD) : tout sous le préfixe, ni root ni service.
for spec in lock:hyprdesk-lock polkit:hyprdesk-polkit theme-engine:hyprdesk-theme-engine portal:hyprdesk-portal; do
    IFS=: read -r c b <<< "$spec"
    essai 0 "$tmp/pkg/bin" "packaging/$c/install.sh" --dry-run --prefix "$tmp/pkg" --binary "$bins/$b"
done
essai 0 "$tmp/pkg/lib/systemd/user/hyprdesk-polkit.service" packaging/polkit/install.sh \
    --dry-run --prefix "$tmp/pkg" --binary "$bins/hyprdesk-polkit"
# Portail (MLG-462) : déclaration et activation sous le préfixe, Exec sur
# /usr/bin ; sans le bureau, la déclaration n'a pas Wallpaper ; préférences
# du bureau de la session dites, jamais écrites en essai à sec.
essai 0 "$tmp/pkg/share/xdg-desktop-portal/portals/hyprdesk.portal" packaging/portal/install.sh \
    --dry-run --prefix "$tmp/pkg" --binary "$bins/hyprdesk-portal"
essai 0 "sans le bureau hyprdesk, pas de Wallpaper" packaging/portal/install.sh \
    --dry-run --no-deps --binary "$bins/hyprdesk-portal"
XDG_CURRENT_DESKTOP=Essai:Autre essai 0 "xdg-desktop-portal/essai-portals.conf" packaging/portal/install.sh \
    --dry-run --no-deps --binary "$bins/hyprdesk-portal"
# L'écran de connexion se pose dans /usr/local/bin, nulle part ailleurs.
essai 2 - packaging/greeter/install.sh --dry-run --prefix "$tmp/pkg"
# Paquet hyprdesk installé : il fournit déjà le composant, rien n'est posé.
install -m755 /dev/null "$tmp/sys/hyprdesk-lock"
install -m755 /dev/null "$tmp/sys/hyprdesk-portal"
essai 0 "déjà fourni par le paquet hyprdesk" packaging/lock/install.sh --dry-run
essai 0 "déjà fourni par le paquet hyprdesk" packaging/portal/install.sh --dry-run
rm -f -- "$tmp/sys/hyprdesk-lock" "$tmp/sys/hyprdesk-portal"

# Essai à sec : rien d'écrit dans le dossier personnel ni sous le préfixe.
written="$(find "$tmp/home" "$tmp/run" -mindepth 1 2>/dev/null | head -5)"
[[ ! -e "$tmp/pkg" ]] || written+=" $tmp/pkg"
if [[ -n "${written// /}" ]]; then
    printf 'KO essai à sec : fichiers écrits : %s\n' "$written" >&2
    fails=$((fails + 1))
fi
((fails == 0)) || { printf '%d essai(s) en échec\n' "$fails" >&2; exit 1; }
echo "composants autonomes : essais à sec ok"
