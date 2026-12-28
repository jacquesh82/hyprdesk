#!/usr/bin/env bash
# Pose HyprNote : binaire kinesis-note, lien hyprnote, entrée .desktop,
# icône, licence de sa police.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$here/../.." && pwd)
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
binary="$root/${CARGO_TARGET_DIR:-target}/release/kinesis-note"
if [[ "${CARGO_TARGET_DIR:-}" = /* ]]; then
    binary="$CARGO_TARGET_DIR/release/kinesis-note"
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
id=io.github.jacquesh82.HyprNote
[[ -x "$binary" ]] || { printf 'Build first with cargo build --release --locked -p hyprdesk-note\n' >&2; exit 1; }
mkdir -p -- "$bin_dir"
if [[ -e "$bin_dir/hyprnote" || -L "$bin_dir/hyprnote" ]]; then
    [[ -L "$bin_dir/hyprnote" && $(readlink -- "$bin_dir/hyprnote") =~ ^(kinesis-note|hyprdesk-note)$ ]] || {
        printf 'Name already in use %s/hyprnote\n' "$bin_dir" >&2; exit 1;
    }
fi
staged=$(mktemp "$bin_dir/.kinesis-note.XXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m755 -- "$binary" "$staged"
mv -fT -- "$staged" "$bin_dir/kinesis-note"
ln -snf -- kinesis-note "$bin_dir/hyprnote"
# Son nom jusqu'à la 0.5.2, gardé en lien : raccourcis et scripts l'appellent.
ln -snf -- kinesis-note "$bin_dir/hyprdesk-note"
rm -rf -- "$data_dir/licenses/hyprdesk-note"
install -Dm644 -- "$here/$id.desktop" "$data_dir/applications/$id.desktop"
install -Dm644 -- "$here/$id.svg" "$data_dir/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 -- "$root/assets/fonts/mindlog/OFL.txt" "$data_dir/licenses/kinesis-note/OFL-Mindlog.txt"
