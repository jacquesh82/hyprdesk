#!/usr/bin/env bash
# Paquets de hyprdesk : .deb (Debian, Ubuntu), .rpm (Fedora, openSUSE) et
# .pkg.tar.zst (Arch Linux), dans dist/.
#
#   scripts/package.sh                 les trois
#   scripts/package.sh deb rpm         seulement ceux-là
#   scripts/package.sh --release 2     itération du paquet (défaut : 1)
#   scripts/package.sh --no-build      réutilise target/dist/hyprdesk (profil dist : LTO complet)
#   scripts/package.sh --conteneur     compile dans un conteneur Debian 13 (paquets publiés)
#   MAINTAINER="Nom <mail>" scripts/package.sh   (défaut : Jacques HULLU)
#
# Un seul outil, nfpm, produit les trois formats depuis packaging/nfpm.yaml.in :
# celui du PATH s'il est installé, sinon son image Docker (version épinglée).
#
# Construit ici, le binaire est lié à la glibc de cette machine : la version
# minimale requise est relevée dans ses symboles et inscrite dans les
# dépendances, pour que apt ou dnf refusent proprement un système trop ancien.
# Avec --conteneur (la CI), il est lié à la glibc 2.41 de Debian 13 : Fedora 43
# (2.42) a Hyprland 0.57 et refusait les paquets faits sous Ubuntu 26.04 (2.43).
set -euo pipefail
cd "$(dirname "$0")/.."

# Épinglée par condensat (MLG-151) : une étiquette déplacée ne change pas
# l'outil qui assemble les paquets publiés.
NFPM_IMAGE="goreleaser/nfpm:v2.48.0@sha256:d57a1452e7a019896b355f7b1ec67262278f6c503631f652d4fce7aef9ac8df7"
# Image officielle de Rust sous Debian 13, la version de Rust du job rust de
# la CI ; épinglée de même.
BUILD_IMAGE="rust:1.99.1-trixie@sha256:8a4e90c7946b74626488b1446f712c0fe0ed1a596cbd3d871684bc9c5433ae07"
GLIBC_MAX=2.41
FORMATS=()
RELEASE=1
BUILD=1
CONTENEUR=0
while [ $# -gt 0 ]; do
    case "$1" in
        deb|rpm) FORMATS+=("$1") ;;
        arch|archlinux|pacman) FORMATS+=(archlinux) ;;
        --release) RELEASE="${2:?--release attend un nombre}"; shift ;;
        --no-build) BUILD=0 ;;
        --conteneur) CONTENEUR=1 ;;
        -h|--help) sed -n '2,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "argument inconnu : $1 (deb, rpm, arch, --release N, --no-build, --conteneur)" >&2; exit 2 ;;
    esac
    shift
done
[ ${#FORMATS[@]} -gt 0 ] || FORMATS=(deb rpm archlinux)
case "$RELEASE" in ''|*[!0-9]*) echo "--release : nombre entier attendu" >&2; exit 2 ;; esac

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
[ -n "$VERSION" ] || { echo "version introuvable dans Cargo.toml" >&2; exit 1; }
case "$(uname -m)" in
    x86_64) ARCH=amd64 ;;
    aarch64) ARCH=arm64 ;;
    *) echo "architecture non prise en charge : $(uname -m)" >&2; exit 1 ;;
esac
MAINTAINER="${MAINTAINER:-Jacques HULLU <jacquesh82@users.noreply.github.com>}"

if [ "$CONTENEUR" = 1 ]; then
    # Cible à part : les objets de cette machine ont une autre glibc.
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/debian13"
    mkdir -p "$CARGO_TARGET_DIR"
fi
if [ "$BUILD" = 1 ] && [ "$CONTENEUR" = 1 ]; then
    echo "== build release (Debian 13, glibc $GLIBC_MAX)"
    docker run --rm -v "$PWD:/src:ro" -v "$CARGO_TARGET_DIR:/cible" -w /src \
        -e CARGO_TARGET_DIR=/cible -e PROPRIO="$(id -u):$(id -g)" "$BUILD_IMAGE" bash -euc '
            apt-get -qq update
            apt-get -y -qq install --no-install-recommends pkg-config libpam0g-dev \
                libwayland-dev libxkbcommon-dev libegl-dev libfontconfig-dev libssl-dev >/dev/null
            trap "chown -R $PROPRIO /cible" EXIT
            cargo build --profile dist --locked
            cargo build --profile dist --locked -p hyprdesk-note -p hyprdesk-calc'
elif [ "$BUILD" = 1 ]; then
    # Prérequis manquants (paquets, Rust assez récente) : installés d'abord.
    # HYPRDESK_ROOT est lu par deps.sh, sourcé juste après.
    # shellcheck disable=SC2034
    HYPRDESK_ROOT="$PWD"
    # shellcheck source=deps.sh disable=SC1091
    source scripts/deps.sh
    hyprdesk_deps
    echo "== build release"
    cargo build --profile dist --locked
    cargo build --profile dist --locked -p hyprdesk-note -p hyprdesk-calc
fi
BIN="${CARGO_TARGET_DIR:-target}/dist/hyprdesk"
[ -x "$BIN" ] || { echo "$BIN absent : lancer sans --no-build" >&2; exit 1; }

# Un même paquet sert plusieurs distributions : pas de lien vers une
# bibliothèque dont le numéro change de l'une à l'autre (libcrypt.so.1 sous
# Debian, .so.2 sous Arch et Fedora) ; elle se charge à l'exécution.
for b in "$(dirname "$BIN")"/hyprdesk*; do
    [[ -f "$b" && -x "$b" ]] || continue
    if grep -qE 'NEEDED.*libcrypt\.so' < <(objdump -p "$b" 2>/dev/null); then
        echo "$b : lié à libcrypt, le paquet ne démarrerait pas partout" >&2
        exit 1
    fi
done

# Version minimale de la glibc : la plus haute version de symbole GLIBC_x.y
# requise, tous programmes confondus.
GLIBC="$(for b in "$(dirname "$BIN")"/hyprdesk*; do
        [[ -f "$b" && -x "$b" ]] || continue
        objdump -T "$b" 2>/dev/null || strings "$b"
    done | grep -o 'GLIBC_[0-9]\+\(\.[0-9]\+\)\+' | sed 's/GLIBC_//' | sort -uV | tail -1)"
[ -n "$GLIBC" ] || { echo "version de glibc requise introuvable dans $BIN" >&2; exit 1; }
if [ "$CONTENEUR" = 1 ] && [ "$(printf '%s\n' "$GLIBC" "$GLIBC_MAX" | sort -V | tail -1)" != "$GLIBC_MAX" ]; then
    echo "glibc $GLIBC requise, $GLIBC_MAX au plus attendue" >&2
    exit 1
fi

DIST=dist
STAGE="$DIST/stage"
rm -rf "$STAGE"
mkdir -p "$STAGE/usr/bin" "$STAGE/usr/lib/systemd/user" \
    "$STAGE/usr/share/xdg-desktop-portal/portals" "$STAGE/usr/share/dbus-1/services"
install -m755 "$BIN" "$STAGE/usr/bin/hyprdesk"
strip --strip-unneeded "$STAGE/usr/bin/hyprdesk" 2>/dev/null || true
# Binaires dédiés : écran de verrouillage, écran de connexion, agent polkit,
# backend de portail (MLG-384), moteur de thème (MLG-230), démon d'index
# (MLG-465).
for b in hyprdesk-lock hyprdesk-greeter hyprdesk-polkit hyprdesk-portal hyprdesk-theme-engine hyprdesk-index hyprdesk-screensaver; do
    [ -x "$(dirname "$BIN")/$b" ] || { echo "$(dirname "$BIN")/$b absent : lancer sans --no-build" >&2; exit 1; }
    install -m755 "$(dirname "$BIN")/$b" "$STAGE/usr/bin/$b"
    strip --strip-unneeded "$STAGE/usr/bin/$b" 2>/dev/null || true
done
# Helper root (MLG-507) : seul binaire lancé en root par hyprdesk, et sa
# politique polkit, générée par lui (une action par famille de verbes).
[ -x "$(dirname "$BIN")/hyprdesk-helper" ] || { echo "$(dirname "$BIN")/hyprdesk-helper absent : lancer sans --no-build" >&2; exit 1; }
install -m755 "$(dirname "$BIN")/hyprdesk-helper" "$STAGE/usr/bin/hyprdesk-helper"
strip --strip-unneeded "$STAGE/usr/bin/hyprdesk-helper" 2>/dev/null || true
mkdir -p "$STAGE/usr/share/polkit-1/actions"
"$STAGE/usr/bin/hyprdesk-helper" policy --path /usr/bin/hyprdesk-helper \
    > "$STAGE/usr/share/polkit-1/actions/io.github.jacquesh82.hyprdesk.helper.policy"
bash packaging/hyprfiles/install.sh --prefix "$STAGE/usr" --binary "$(dirname "$BIN")/hyprdesk-scout"
bash packaging/hyprterm/install.sh --prefix "$STAGE/usr" --binary "$(dirname "$BIN")/hyprdesk-term"
bash packaging/hyprperf/install.sh --prefix "$STAGE/usr" --binary "$(dirname "$BIN")/hyprdesk-perfmon"
bash packaging/hyprstore/install.sh --prefix "$STAGE/usr" --binary "$(dirname "$BIN")/hyprdesk-store"
# Backend de portail (MLG-384) : le .portal du backend et son activation
# D-Bus, Exec sur /usr/bin.
install -m644 assets/hyprdesk.portal "$STAGE/usr/share/xdg-desktop-portal/portals/hyprdesk.portal"
install -m644 assets/hyprdesk-portal.dbus.service \
    "$STAGE/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.hyprdesk.service"
# Unit systemd utilisateur, transition vers `hyprdesk start` (MLG-627).
sed -e 's#%h/\.local/bin/hyprdesk#/usr/bin/hyprdesk#' \
    -e 's#posée par scripts/install.sh#installée par le paquet hyprdesk#' \
    assets/hyprdesk.service > "$STAGE/usr/lib/systemd/user/hyprdesk.service"
grep -q '^ExecStart=/usr/bin/hyprdesk ' "$STAGE/usr/lib/systemd/user/hyprdesk.service" \
    || { echo "unit systemd : ExecStart non réécrit" >&2; exit 1; }

# HyprNote et HyprCalc (MLG-679, MLG-683) : leur paquet, hyprdesk-apps, au
# choix à l'installation. Même version, même release que hyprdesk.
for l in hyprnote:hyprdesk-note hyprcalc:hyprdesk-calc; do
    bash "packaging/${l%%:*}/install.sh" --prefix "$STAGE/apps/usr" --binary "$(dirname "$BIN")/${l#*:}"
    strip --strip-unneeded "$STAGE/apps/usr/bin/${l#*:}" 2>/dev/null || true
done

for c in nfpm nfpm-apps; do
    sed -e "s#@VERSION@#$VERSION#" -e "s#@RELEASE@#$RELEASE#" -e "s#@ARCH@#$ARCH#" \
        -e "s#@GLIBC@#$GLIBC#g" -e "s#@STAGE@#$STAGE#g" -e "s#@MAINTAINER@#$MAINTAINER#" \
        "packaging/$c.yaml.in" > "$DIST/$c.yaml"
    if grep -q '@[A-Z]\+@' < <(grep -v '^\s*#' "$DIST/$c.yaml"); then
        echo "marqueur non remplacé dans $DIST/$c.yaml" >&2
        exit 1
    fi
done

nfpm_run() {
    if command -v nfpm >/dev/null 2>&1; then
        nfpm "$@"
    elif command -v docker >/dev/null 2>&1; then
        docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/src" -w /src "$NFPM_IMAGE" "$@"
    else
        echo "nfpm introuvable : l'installer (https://nfpm.goreleaser.com) ou installer Docker" >&2
        exit 1
    fi
}

echo "== hyprdesk $VERSION-$RELEASE ($ARCH, glibc >= $GLIBC)"
for f in "${FORMATS[@]}"; do
    nfpm_run package --config "$DIST/nfpm.yaml" --packager "$f" --target "$DIST/"
    nfpm_run package --config "$DIST/nfpm-apps.yaml" --packager "$f" --target "$DIST/"
done
rm -rf "$STAGE"
ls -l "$DIST"/hyprdesk[-_]* 2>/dev/null || true
