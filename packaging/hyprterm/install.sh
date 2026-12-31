#!/usr/bin/env bash
# Pose HyprTerm : binaire kinesis-term, lien hyprterm, entrée .desktop,
# icône, métadonnées, licence de sa police ; --default en fait le terminal
# par défaut (xdg-terminals.list, lu par xdg-terminal-exec).
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$here/../.." && pwd)
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
binary="$root/${CARGO_TARGET_DIR:-target}/release/kinesis-term"
if [[ "${CARGO_TARGET_DIR:-}" = /* ]]; then
    binary="$CARGO_TARGET_DIR/release/kinesis-term"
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
id=io.github.jacquesh82.HyprTerm
[[ -x "$binary" ]] || { printf 'Build first with cargo build --release --locked -p hyprdesk-term\n' >&2; exit 1; }
mkdir -p -- "$bin_dir"
if [[ -e "$bin_dir/hyprterm" || -L "$bin_dir/hyprterm" ]]; then
    [[ -L "$bin_dir/hyprterm" && $(readlink -- "$bin_dir/hyprterm") =~ ^(kinesis-term|hyprdesk-term)$ ]] || {
        printf 'Name already in use %s/hyprterm\n' "$bin_dir" >&2; exit 1;
    }
fi
staged=$(mktemp "$bin_dir/.kinesis-term.XXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m755 -- "$binary" "$staged"
mv -fT -- "$staged" "$bin_dir/kinesis-term"
ln -snf -- kinesis-term "$bin_dir/hyprterm"
# Son nom jusqu'à la 0.5.2, gardé en lien : raccourcis et scripts l'appellent.
ln -snf -- kinesis-term "$bin_dir/hyprdesk-term"
rm -rf -- "$data_dir/licenses/hyprdesk-term"
install -Dm644 -- "$here/$id.desktop" "$data_dir/applications/$id.desktop"
install -Dm644 -- "$here/$id.svg" "$data_dir/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 -- "$here/$id.metainfo.xml" "$data_dir/metainfo/$id.metainfo.xml"
install -Dm644 -- "$root/assets/fonts/mindlog-terminal/OFL.txt" "$data_dir/licenses/kinesis-term/OFL-Mindlog-Terminal.txt"
# Mindlog, police de l'interface (onglets, menus), embarquée elle aussi.
install -Dm644 -- "$root/assets/fonts/mindlog/OFL.txt" "$data_dir/licenses/kinesis-term/OFL-Mindlog.txt"
if ((make_default)); then
    list="$config_dir/xdg-terminals.list"
    mkdir -p -- "$config_dir"
    { printf '%s.desktop\n' "$id"; grep -vxF "$id.desktop" -- "$list" 2>/dev/null || true; } > "$list.tmp"
    mv -f -- "$list.tmp" "$list"
fi
