#!/usr/bin/env bash
# Pose les fichiers du paquet kinesis_desktop sous une racine (MLG-793).
#
#   packaging/kinesis_desktop/install.sh --racine <dossier> --bureau <dossier> --kinesis <dossier>
#
#   --racine   où poser (/ n'est pas accepté : le paquet s'en charge)
#   --bureau   les programmes compilés de hyprdesk
#   --kinesis  les programmes compilés de Kinesis (kinesis, hyprctl)
#   --credits  le CREDITS.md de Kinesis
#
# Lancé par scripts/package.sh. Les préférences PAM viennent du gabarit nfpm.
set -euo pipefail
cd "$(dirname "$0")/../.."
racine="" bureau="" kinesis="" credits=""
while [ $# -gt 0 ]; do
    case "$1" in
        --racine) racine="${2:?}"; shift ;;
        --bureau) bureau="${2:?}"; shift ;;
        --kinesis) kinesis="${2:?}"; shift ;;
        --credits) credits="${2:?}"; shift ;;
        *) echo "argument inconnu : $1" >&2; exit 2 ;;
    esac
    shift
done
[[ -n "$racine" && "$racine" != / && -n "$bureau" && -n "$kinesis" ]] \
    || { echo "usage : install.sh --racine <dossier> --bureau <dossier> --kinesis <dossier> [--credits <fichier>]" >&2; exit 2; }

lib="$racine/usr/lib/kinesis_desktop"
part="$racine/usr/share"
nom=kinesis_desktop
# Les compagnons gardent leur nom : ils se cherchent côte à côte
# (src/companion.rs), et le dossier dit à qui ils sont.
for b in kinesis_desktop hyprdesk-lock kgreeter hyprdesk-polkit hyprdesk-portal \
    hyprdesk-theme-engine hyprdesk-index hyprdesk-screensaver hyprdesk-helper; do
    [[ -x "$bureau/$b" ]] || { echo "$bureau/$b absent" >&2; exit 1; }
    install -Dm755 "$bureau/$b" "$lib/$b"
done
for b in kinesis hyprctl; do
    [[ -x "$kinesis/$b" ]] || { echo "$kinesis/$b absent" >&2; exit 1; }
    install -Dm755 "$kinesis/$b" "$lib/$b"
done
strip --strip-unneeded "$lib"/* 2>/dev/null || true
# Leurs noms jusqu'à la 0.5.2 : raccourcis et greetd déjà réglés avec.
ln -s "$nom" "$lib/hyprdesk"
ln -s kgreeter "$lib/hyprdesk-greeter"
install -Dm755 packaging/kinesis_desktop/session "$lib/session"
mkdir -p "$racine/usr/bin"
ln -s "../lib/$nom/$nom" "$racine/usr/bin/$nom"
# Kinesis se règle par sa commande, dans sa session ou hors d'elle.
ln -s "../lib/$nom/kinesis" "$racine/usr/bin/kinesis"
# Les Réglages : le bureau sous un second nom (src/ui/reglages.rs), avec son
# entrée de menu. Une fenêtre comme une autre, même bureau arrêté (MLG-800).
ln -s "../lib/$nom/$nom" "$racine/usr/bin/kinesis-settings"

mkdir -p "$part/polkit-1/actions"
"$lib/hyprdesk-helper" policy --path "/usr/lib/$nom/hyprdesk-helper" \
    > "$part/polkit-1/actions/io.github.jacquesh82.kinesis-desktop.helper.policy"
chmod 644 "$part/polkit-1/actions"/*
a=assets/kinesis_desktop
install -Dm644 "$a/$nom.desktop" "$part/wayland-sessions/$nom.desktop"
install -Dm644 "$a/kinesis-settings.desktop" "$part/applications/kinesis-settings.desktop"
install -Dm644 packaging/reglages/hyprdesk-settings.svg \
    "$part/icons/hicolor/scalable/apps/kinesis-settings.svg"
install -Dm644 "$a/$nom.portal" "$part/xdg-desktop-portal/portals/$nom.portal"
install -Dm644 "$a/kinesis-portals.conf" "$part/xdg-desktop-portal/kinesis-portals.conf"
install -Dm644 "$a/$nom-portal.dbus.service" \
    "$part/dbus-1/services/org.freedesktop.impl.portal.desktop.$nom.service"
for m in common-auth system-auth; do
    install -Dm644 "packaging/pam/hyprdesk-lock.$m" "$part/$nom/pam/$nom-lock.$m"
done
install -Dm644 assets/greeter/fond.mp4 "$part/$nom/greeter/fond.mp4"
install -Dm644 -t "$part/fonts/$nom/Mindlog" assets/fonts/mindlog/*.ttf
install -Dm644 assets/fonts/mindlog/OFL.txt "$part/licenses/$nom/OFL-Mindlog.txt"
install -Dm644 LICENSE "$part/licenses/$nom/LICENSE"
[[ -z "$credits" ]] || install -Dm644 "$credits" "$part/licenses/$nom/CREDITS-Kinesis.md"
for d in PLUGINS.md PLUGINS.en.md; do install -Dm644 "docs/$d" "$part/doc/$nom/$d"; done
