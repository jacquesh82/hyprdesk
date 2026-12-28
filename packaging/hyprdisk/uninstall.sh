#!/usr/bin/env bash
# Retire ce que packaging/hyprdisk/install.sh a posé.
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
id=io.github.jacquesh82.HyprDisk
if [[ -L "$bin_dir/hyprdisk" && $(readlink -- "$bin_dir/hyprdisk") =~ ^(kinesis-disk|hyprdesk-disk)$ ]]; then
    rm -f -- "$bin_dir/hyprdisk"
fi
# hyprdesk-disk : le programme jusqu'à la 0.5.2, un lien depuis.
rm -rf -- "$data_dir/licenses/hyprdesk-disk"
rm -f -- "$bin_dir/kinesis-disk" "$bin_dir/hyprdesk-disk" "$data_dir/applications/$id.desktop" \
    "$data_dir/icons/hicolor/scalable/apps/$id.svg" \
    "$data_dir/licenses/kinesis-disk/OFL-Mindlog.txt"
