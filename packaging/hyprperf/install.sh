#!/usr/bin/env bash
# Pose HyprPerf : binaire kinesis-perfmon, lien hyprperf, entrée .desktop,
# icône, licence de sa police.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$here/../.." && pwd)
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
binary="$root/${CARGO_TARGET_DIR:-target}/release/kinesis-perfmon"
if [[ "${CARGO_TARGET_DIR:-}" = /* ]]; then
    binary="$CARGO_TARGET_DIR/release/kinesis-perfmon"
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
id=io.github.jacquesh82.HyprPerf
[[ -x "$binary" ]] || { printf 'Build first with cargo build --release --locked -p hyprdesk-perfmon\n' >&2; exit 1; }
mkdir -p -- "$bin_dir"
if [[ -e "$bin_dir/hyprperf" || -L "$bin_dir/hyprperf" ]]; then
    [[ -L "$bin_dir/hyprperf" && $(readlink -- "$bin_dir/hyprperf") =~ ^(kinesis-perfmon|hyprdesk-perfmon)$ ]] || {
        printf 'Name already in use %s/hyprperf\n' "$bin_dir" >&2; exit 1;
    }
fi
staged=$(mktemp "$bin_dir/.kinesis-perfmon.XXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m755 -- "$binary" "$staged"
mv -fT -- "$staged" "$bin_dir/kinesis-perfmon"
ln -snf -- kinesis-perfmon "$bin_dir/hyprperf"
# Son nom jusqu'à la 0.5.2, gardé en lien : raccourcis et scripts l'appellent.
ln -snf -- kinesis-perfmon "$bin_dir/hyprdesk-perfmon"
rm -rf -- "$data_dir/licenses/hyprdesk-perfmon"
install -Dm644 -- "$here/$id.desktop" "$data_dir/applications/$id.desktop"
install -Dm644 -- "$here/$id.svg" "$data_dir/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 -- "$root/assets/fonts/mindlog/OFL.txt" "$data_dir/licenses/kinesis-perfmon/OFL-Mindlog.txt"
# Sans systemd, hyprdesk-helper donne à la session ses groupes (dans un paquet
# en construction, la machine ne dit rien de celle qui l'installera).
if [[ "$bin_dir" == "$HOME"/* && ! -d /run/systemd/system \
    && ! -x /usr/bin/hyprdesk-helper && ! -x /usr/local/bin/hyprdesk-helper ]]; then
    printf 'Without systemd, groups and rules need hyprdesk-helper (hyprdesk package)\n'
fi
