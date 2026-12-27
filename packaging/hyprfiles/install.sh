#!/usr/bin/env bash
set -euo pipefail

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$here/../.." && pwd)
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
binary="$root/${CARGO_TARGET_DIR:-target}/release/hyprdesk-scout"
if [[ "${CARGO_TARGET_DIR:-}" = /* ]]; then
    binary="$CARGO_TARGET_DIR/release/hyprdesk-scout"
fi
make_default=0
while (($#)); do
    case $1 in
        --prefix) bin_dir="${2:?missing prefix}/bin"; data_dir="$2/share"; shift 2 ;;
        --bin-dir) bin_dir="${2:?missing binary directory}"; shift 2 ;;
        --data-dir) data_dir="${2:?missing data directory}"; shift 2 ;;
        --binary) binary="${2:?missing binary path}"; shift 2 ;;
        --default) make_default=1; shift ;;
        *) printf 'Unknown option %s\n' "$1" >&2; exit 2 ;;
    esac
done

id=io.github.jacquesh82.HyprFiles
[[ -x "$binary" ]] || { printf 'Build first with cargo build --release --locked -p hyprdesk-scout\n' >&2; exit 1; }
mkdir -p -- "$bin_dir"
if [[ -e "$bin_dir/hyprfiles" || -L "$bin_dir/hyprfiles" ]]; then
    [[ -L "$bin_dir/hyprfiles" && $(readlink -- "$bin_dir/hyprfiles") == hyprdesk-scout ]] || {
        printf 'Name already in use %s/hyprfiles\n' "$bin_dir" >&2; exit 1;
    }
fi
staged=$(mktemp "$bin_dir/.hyprdesk-scout.XXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m755 -- "$binary" "$staged"
mv -fT -- "$staged" "$bin_dir/hyprdesk-scout"
ln -snf -- hyprdesk-scout "$bin_dir/hyprfiles"
install -Dm644 -- "$here/$id.desktop" "$data_dir/applications/$id.desktop"
install -Dm644 -- "$here/$id.svg" "$data_dir/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 -- "$here/$id.metainfo.xml" "$data_dir/metainfo/$id.metainfo.xml"
install -Dm644 -- "$root/assets/fonts/mindlog/OFL.txt" "$data_dir/licenses/hyprdesk-scout/OFL-Mindlog.txt"

if ((make_default)); then
    xdg-mime default "$id.desktop" inode/directory
    # « Afficher dans le dossier » des autres applications : elles passent par
    # le bus de session, pas par l'application par défaut (MLG-789).
    XDG_DATA_HOME="$(realpath -- "$data_dir")" "$(realpath -- "$bin_dir")/hyprdesk-scout" --show-in-folder on || true
fi
