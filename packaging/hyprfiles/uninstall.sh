#!/usr/bin/env bash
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

id=io.github.jacquesh82.HyprFiles
if [[ -L "$bin_dir/hyprfiles" && $(readlink -- "$bin_dir/hyprfiles") =~ ^(kinesis-scout|hyprdesk-scout)$ ]]; then
    rm -f -- "$bin_dir/hyprfiles"
fi
if [[ -x "$bin_dir/kinesis-scout" ]]; then
    XDG_DATA_HOME="$(realpath -- "$data_dir")" "$(realpath -- "$bin_dir")/kinesis-scout" --show-in-folder off || true
fi
# hyprdesk-scout : le programme jusqu'à la 0.5.2, un lien depuis.
rm -rf -- "$data_dir/licenses/hyprdesk-scout"
rm -f -- "$bin_dir/kinesis-scout" "$bin_dir/hyprdesk-scout" "$data_dir/applications/$id.desktop" \
    "$data_dir/icons/hicolor/scalable/apps/$id.svg" "$data_dir/metainfo/$id.metainfo.xml" \
    "$data_dir/licenses/kinesis-scout/OFL-Mindlog.txt"
