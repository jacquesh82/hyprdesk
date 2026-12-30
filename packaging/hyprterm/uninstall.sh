#!/usr/bin/env bash
# Retire ce que packaging/hyprterm/install.sh a posé (et HyprTerm de
# xdg-terminals.list).
set -euo pipefail
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
while (($#)); do
    case $1 in
        --prefix) bin_dir="${2:?missing prefix}/bin"; data_dir="$2/share"; shift 2 ;;
        --bin-dir) bin_dir="${2:?missing binary directory}"; shift 2 ;;
        --data-dir) data_dir="${2:?missing data directory}"; shift 2 ;;
        *) printf 'Unknown option %s\n' "$1" >&2; exit 2 ;;
    esac
done
id=io.github.jacquesh82.HyprTerm
if [[ -L "$bin_dir/hyprterm" && $(readlink -- "$bin_dir/hyprterm") =~ ^(kinesis-term|hyprdesk-term)$ ]]; then
    rm -f -- "$bin_dir/hyprterm"
fi
# hyprdesk-term : le programme jusqu'à la 0.5.2, un lien depuis.
rm -rf -- "$data_dir/licenses/hyprdesk-term"
rm -f -- "$bin_dir/kinesis-term" "$bin_dir/hyprdesk-term" "$data_dir/applications/$id.desktop" \
    "$data_dir/icons/hicolor/scalable/apps/$id.svg" "$data_dir/metainfo/$id.metainfo.xml" \
    "$data_dir/licenses/kinesis-term/OFL-Mindlog-Terminal.txt" \
    "$data_dir/licenses/kinesis-term/OFL-Mindlog.txt"
list="$config_dir/xdg-terminals.list"
if [[ -f "$list" ]] && grep -qxF "$id.desktop" -- "$list"; then
    grep -vxF "$id.desktop" -- "$list" > "$list.tmp" || true
    mv -f -- "$list.tmp" "$list"
fi
