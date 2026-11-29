#!/usr/bin/env bash
# Moteur de thème de hyprdesk seul (hyprdesk-theme-engine, MLG-461), sans le
# démon : packs, palette, application aux applications (GTK, Qt, kitty…),
# outils de LYRA. Il ne lie ni Lua, ni iced, ni l'index (docs/THEME-ENGINE.md
# §12) ; ses packs livrés sont dans le binaire, ceux de l'utilisateur dans
# ~/.local/share/hyprdesk/themes. Rien d'autre à poser : ni service, ni
# fichier système. gsettings et hyprctl, s'ils sont là, servent au
# rechargement à chaud (--mode hot).
#
#   bash packaging/theme-engine/install.sh            compile et pose
#   bash packaging/theme-engine/install.sh --dry-run  dit ce qui serait fait
#
# Options : --binary <hyprdesk-theme-engine>, --bin-dir <dossier>,
# --prefix <dossier> (paquet), --dry-run, --no-deps.
# Retrait : packaging/theme-engine/uninstall.sh.
set -euo pipefail
# shellcheck source=../composant.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../composant.sh"

comp_parse "$0" "$@"
for a in "${COMP_REST[@]}"; do comp_unknown "$a"; done

comp_banner "hyprdesk-theme-engine" "Moteur de thème, sans le démon." "Theme engine, without the daemon."
comp_packaged hyprdesk-theme-engine && exit 0
comp_build hyprdesk-theme-engine
hd_step "📥" "Pose" "Install"
comp_place "$COMP_BUILT/hyprdesk-theme-engine" "$COMP_BIN_DIR"
comp_optdeps

hd_section "🎨" "Premiers pas" "First steps"
engine="$COMP_BIN_DIR/hyprdesk-theme-engine"
[[ -z "$COMP_PREFIX" ]] || engine=hyprdesk-theme-engine
hd_cmd "$engine list"
hd_cmd "$engine use <pack> --variant dark --mode dry-run"
hd_cmd "$engine doctor"
