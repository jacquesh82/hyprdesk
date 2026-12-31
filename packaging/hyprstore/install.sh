#!/usr/bin/env bash
# Pose HyprStore : binaire kinesis-store, lien hyprstore, entrée .desktop,
# icône, licence de sa police.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$here/../.." && pwd)
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
binary="$root/${CARGO_TARGET_DIR:-target}/release/kinesis-store"
if [[ "${CARGO_TARGET_DIR:-}" = /* ]]; then
    binary="$CARGO_TARGET_DIR/release/kinesis-store"
fi
while (($#)); do
    case $1 in
        --prefix) bin_dir="${2:?missing prefix}/bin"; data_dir="$2/share"; shift 2 ;;
        --bin-dir) bin_dir="${2:?missing binary directory}"; shift 2 ;;
        --data-dir) data_dir="${2:?missing data directory}"; shift 2 ;;
        --binary) binary="${2:?missing binary path}"; shift 2 ;;
        *) printf 'Unknown option %s\n' "$1" >&2; exit 2 ;;
    esac
done
id=io.github.jacquesh82.HyprStore
[[ -x "$binary" ]] || { printf 'Build first with cargo build --release --locked -p hyprdesk-store\n' >&2; exit 1; }
mkdir -p -- "$bin_dir"
if [[ -e "$bin_dir/hyprstore" || -L "$bin_dir/hyprstore" ]]; then
    [[ -L "$bin_dir/hyprstore" && $(readlink -- "$bin_dir/hyprstore") =~ ^(kinesis-store|hyprdesk-store)$ ]] || {
        printf 'Name already in use %s/hyprstore\n' "$bin_dir" >&2; exit 1;
    }
fi
staged=$(mktemp "$bin_dir/.kinesis-store.XXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m755 -- "$binary" "$staged"
mv -fT -- "$staged" "$bin_dir/kinesis-store"
ln -snf -- kinesis-store "$bin_dir/hyprstore"
# Son nom jusqu'à la 0.5.2, gardé en lien : raccourcis et scripts l'appellent.
ln -snf -- kinesis-store "$bin_dir/hyprdesk-store"
rm -rf -- "$data_dir/licenses/hyprdesk-store"
install -Dm644 -- "$here/$id.desktop" "$data_dir/applications/$id.desktop"
install -Dm644 -- "$here/$id.svg" "$data_dir/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 -- "$root/assets/fonts/mindlog/OFL.txt" "$data_dir/licenses/kinesis-store/OFL-Mindlog.txt"
