#!/usr/bin/env bash
# Retire le moteur de thème posé par packaging/theme-engine/install.sh
# (MLG-461) : hyprdesk-theme-engine de ~/.local/bin (--bin-dir, --prefix).
# Les packs de l'utilisateur et les fichiers de thème déjà écrits pour les
# applications restent (hyprdesk-theme-engine les sauvegarde avant d'écrire).
# --dry-run : dit ce qui serait fait.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do comp_unknown "$a"; done

comp_banner "hyprdesk-theme-engine" "Retrait du moteur de thème." "Removing the theme engine."
hd_step "🗑" "Fichiers" "Files"
if [[ -x "$COMP_BIN_DIR/hyprdesk" ]]; then
    hd_note "$(hyprdesk_t "gardé : hyprdesk est installé dans ${COMP_BIN_DIR/#$HOME/\~} et s'en sert (scripts/uninstall.sh le retire avec lui)" "kept: hyprdesk is installed in ${COMP_BIN_DIR/#$HOME/\~} and uses it (scripts/uninstall.sh removes it with hyprdesk)")"
    exit 0
fi
comp_remove "$COMP_BIN_DIR/hyprdesk-theme-engine"
