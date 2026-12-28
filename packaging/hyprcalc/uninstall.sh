#!/usr/bin/env bash
# Retire ce que packaging/hyprcalc/install.sh a posé.
set -euo pipefail
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
while (($#)); do
    case $1 in
        --prefix) bin_dir="${2:?missing prefix}/bin"; data_dir="$2/share"; shift 2 ;;
        --bin-dir) bin_dir="${2:?missing binary directory}"; shift 2 ;;
        --data-dir) data_dir="${2:?missing data directory}"; shift 2 ;;
        *) printf 'Unknown option %s\n' "$1" >&2; exit 2 ;;
    esac
done
id=io.github.jacquesh82.HyprCalc
if [[ -L "$bin_dir/hyprcalc" && $(readlink -- "$bin_dir/hyprcalc") =~ ^(kinesis-calc|hyprdesk-calc)$ ]]; then
    rm -f -- "$bin_dir/hyprcalc"
fi
# hyprdesk-calc : le programme jusqu'à la 0.5.2, un lien depuis.
rm -rf -- "$data_dir/licenses/hyprdesk-calc"
rm -f -- "$bin_dir/kinesis-calc" "$bin_dir/hyprdesk-calc" "$data_dir/applications/$id.desktop" \
    "$data_dir/icons/hicolor/scalable/apps/$id.svg" \
    "$data_dir/licenses/kinesis-calc/OFL-Mindlog.txt"
