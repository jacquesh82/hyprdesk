#!/usr/bin/env bash
# Paquets de hyprdesk : .deb (Debian, Ubuntu), .rpm (Fedora, openSUSE) et
# .pkg.tar.zst (Arch Linux), dans dist/ ; le bureau (hyprdesk, sur Hyprland),
# un par application autonome (packaging/applications.tsv), et avec --kinesis
# le bureau de Kinesis (kinesis_desktop, packaging/kinesis_desktop/).
#
#   scripts/package.sh                 les trois
#   scripts/package.sh deb rpm         seulement ceux-là
#   scripts/package.sh --release 2     itération du paquet (défaut : 1)
#   scripts/package.sh --no-build      réutilise target/dist/hyprdesk (profil dist : LTO complet)
#   scripts/package.sh --conteneur     compile dans un conteneur Debian 13 (paquets publiés)
#   scripts/package.sh --kinesis <dossier>   aussi kinesis_desktop, avec le
#                                      Kinesis de ces sources ; celles de la CI :
#                                      scripts/kinesis.sh sources <dossier>
#   scripts/package.sh --bureaux       les bureaux seuls, sans les applications
#   CARGO_BUILD_JOBS=4 CONTENEUR_OPTIONS="--memory 12g" scripts/package.sh --conteneur
#                                      ménage la machine (le LTO complet est lourd)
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
KINESIS=""
APPLICATIONS=1
while [ $# -gt 0 ]; do
    case "$1" in
        deb|rpm) FORMATS+=("$1") ;;
        arch|archlinux|pacman) FORMATS+=(archlinux) ;;
        --release) RELEASE="${2:?--release attend un nombre}"; shift ;;
        --no-build) BUILD=0 ;;
        --conteneur) CONTENEUR=1 ;;
        --bureaux) APPLICATIONS=0 ;;
        --kinesis)
            KINESIS="$(cd "${2:?--kinesis attend le dossier des sources}" && pwd)"
            [ -f "$KINESIS/crates/kinesis/Cargo.toml" ] || { echo "--kinesis : $KINESIS n'a pas les sources de Kinesis" >&2; exit 2; }
            shift ;;
        -h|--help) sed -n '2,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "argument inconnu : $1 (deb, rpm, arch, --release N, --no-build, --conteneur, --kinesis <dossier>, --bureaux)" >&2; exit 2 ;;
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
# Ce que cargo compile : tout, ou les seuls programmes des bureaux.
CIBLES=()
[ "$APPLICATIONS" = 1 ] || CIBLES=(-p hyprdesk -p kgreeter -p hyprdesk-index -p hyprdesk-screensaver -p hyprdesk-helper)
if [ "$BUILD" = 1 ] && [ "$CONTENEUR" = 1 ]; then
    echo "== build release (Debian 13, glibc $GLIBC_MAX)"
    # shellcheck disable=SC2086 # plusieurs options possibles
    docker run --rm ${CONTENEUR_OPTIONS:-} -v "$PWD:/src:ro" -v "$CARGO_TARGET_DIR:/cible" -w /src \
        -e CARGO_BUILD_JOBS -e CARGO_PROFILE_DIST_LTO -e CARGO_PROFILE_DIST_CODEGEN_UNITS -e APPLICATIONS="$APPLICATIONS" \
        ${KINESIS:+-v "$KINESIS:/kinesis:ro"} -e AVEC_KINESIS="${KINESIS:+1}" \
        -e CARGO_TARGET_DIR=/cible -e PROPRIO="$(id -u):$(id -g)" "$BUILD_IMAGE" bash -euc '
            apt-get -qq update
            apt-get -y -qq install --no-install-recommends pkg-config libpam0g-dev \
                libwayland-dev libxkbcommon-dev libegl-dev libfontconfig-dev libssl-dev >/dev/null
            trap "chown -R $PROPRIO /cible" EXIT
            cargo build --profile dist --locked "$@"
            [ "$APPLICATIONS" = 0 ] || cargo build --profile dist --locked -p hyprdesk-note -p hyprdesk-calc -p hyprdesk-disk
            [ -z "$AVEC_KINESIS" ] || {
                cd /kinesis
                CARGO_TARGET_DIR=/cible/kinesis cargo build --release --locked -p kinesis -p hyprctl
            }' construire "${CIBLES[@]}"
elif [ "$BUILD" = 1 ]; then
    # Prérequis manquants (paquets, Rust assez récente) : installés d'abord.
    # HYPRDESK_ROOT est lu par deps.sh, sourcé juste après.
    # shellcheck disable=SC2034
    HYPRDESK_ROOT="$PWD"
    # shellcheck source=deps.sh disable=SC1091
    source scripts/deps.sh
    hyprdesk_deps
    echo "== build release"
    cargo build --profile dist --locked "${CIBLES[@]}"
    [ "$APPLICATIONS" = 0 ] || cargo build --profile dist --locked -p hyprdesk-note -p hyprdesk-calc -p hyprdesk-disk
    if [ -n "$KINESIS" ]; then
        echo "== build de Kinesis"
        # Cible à part, depuis son dossier (son .cargo/config.toml) : rien
        # n'est écrit chez lui.
        cible="$(realpath -m "${CARGO_TARGET_DIR:-target}")/kinesis"
        (cd "$KINESIS" && CARGO_TARGET_DIR="$cible" cargo build --release --locked -p kinesis -p hyprctl)
    fi
fi
BIN="${CARGO_TARGET_DIR:-target}/dist/kinesis_desktop"
[ -x "$BIN" ] || { echo "$BIN absent : lancer sans --no-build" >&2; exit 1; }

# Un même paquet sert plusieurs distributions : pas de lien vers une
# bibliothèque dont le numéro change de l'une à l'autre (libcrypt.so.1 sous
# Debian, .so.2 sous Arch et Fedora) ; elle se charge à l'exécution.
for b in "$(dirname "$BIN")"/{hyprdesk*,kinesis*,kgreeter}; do
    [[ -f "$b" && -x "$b" ]] || continue
    if grep -qE 'NEEDED.*libcrypt\.so' < <(objdump -p "$b" 2>/dev/null); then
        echo "$b : lié à libcrypt, le paquet ne démarrerait pas partout" >&2
        exit 1
    fi
done

# Version minimale de la glibc : la plus haute version de symbole GLIBC_x.y
# requise, tous programmes confondus.
GLIBC="$(for b in "$(dirname "$BIN")"/{hyprdesk*,kinesis*,kgreeter}; do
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
for b in hyprdesk-lock kgreeter hyprdesk-polkit hyprdesk-portal hyprdesk-theme-engine hyprdesk-index hyprdesk-screensaver; do
    [ -x "$(dirname "$BIN")/$b" ] || { echo "$(dirname "$BIN")/$b absent : lancer sans --no-build" >&2; exit 1; }
    install -m755 "$(dirname "$BIN")/$b" "$STAGE/usr/bin/$b"
    strip --strip-unneeded "$STAGE/usr/bin/$b" 2>/dev/null || true
done
ln -s kgreeter "$STAGE/usr/bin/hyprdesk-greeter" # son nom jusqu'à la 0.5.2
# Helper root (MLG-507) : seul binaire lancé en root par hyprdesk, et sa
# politique polkit, générée par lui (une action par famille de verbes).
[ -x "$(dirname "$BIN")/hyprdesk-helper" ] || { echo "$(dirname "$BIN")/hyprdesk-helper absent : lancer sans --no-build" >&2; exit 1; }
install -m755 "$(dirname "$BIN")/hyprdesk-helper" "$STAGE/usr/bin/hyprdesk-helper"
strip --strip-unneeded "$STAGE/usr/bin/hyprdesk-helper" 2>/dev/null || true
mkdir -p "$STAGE/usr/share/polkit-1/actions"
"$STAGE/usr/bin/hyprdesk-helper" policy --path /usr/bin/hyprdesk-helper \
    > "$STAGE/usr/share/polkit-1/actions/io.github.jacquesh82.hyprdesk.helper.policy"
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

# Paquet hyprdesk : le bureau seul.
CONFIGS=("$DIST/nfpm.yaml")
sed -e "s#@VERSION@#$VERSION#" -e "s#@RELEASE@#$RELEASE#" -e "s#@ARCH@#$ARCH#" \
    -e "s#@GLIBC@#$GLIBC#g" -e "s#@STAGE@#$STAGE#g" -e "s#@MAINTAINER@#$MAINTAINER#" \
    packaging/nfpm.yaml.in > "$DIST/nfpm.yaml"

# Applications autonomes (MLG-700) : un paquet chacune, d'après
# packaging/applications.tsv et packaging/nfpm-application.yaml.in. Même
# version, même release que hyprdesk.
# Première version où hyprdesk ne les contient plus : les paquets refusent un
# hyprdesk plus ancien, qui a les mêmes fichiers (test de src/companion.rs).
SEPARATION=0.5.2

# suggestions <nom> <colonne de dependances.tsv> [raison] : ses dépendances
# facultatives, en liste YAML.
suggestions() {
    local motif
    case "$1" in
        hyprfiles) motif="KFiles :|Coup d'œil :" ;;
        hyprterm) motif="KTerm :" ;;
        *) return 0 ;;
    esac
    grep -v '^#' packaging/dependances.tsv | awk -F '\t' -v m="$motif" -v c="$2" -v r="${3:-}" '
        $8 ~ m && $c != "-" && !vu[$c]++ {
            gsub(/\|/, " | ", $c); f = $8; gsub(/"/, "", f)
            printf "%s\"%s%s\"", (n++ ? ", " : ""), $c, (r ? ": " f : "")
        }'
}
# contenu <dossier> : chaque fichier et chaque lien sous <dossier>/usr.
contenu() {
    local f
    find "$1/usr" \( -type f -o -type l \) | LC_ALL=C sort | while IFS= read -r f; do
        if [[ -L "$f" ]]; then
            printf '  - src: "%s"\n    dst: "%s"\n    type: symlink\n' "$(readlink -- "$f")" "${f#"$1"}"
        else
            printf '  - src: "%s"\n    dst: "%s"\n    file_info:\n      mode: 0%s\n' "$f" "${f#"$1"}" "$(stat -c %a "$f")"
        fi
    done
}
# glibc_requise <binaire> : celle de l'application seule, pas du bureau.
glibc_requise() {
    (objdump -T "$1" 2>/dev/null || strings "$1") \
        | grep -o 'GLIBC_[0-9]\+\(\.[0-9]\+\)\+' | sed 's/GLIBC_//' | sort -uV | tail -1
}
# remplir <marqueur> <valeur>, dans TEXTE.
remplir() { TEXTE="${TEXTE//"@$1@"/"$2"}"; }

while IFS=$'\t' read -r nom binaire libelle _ requiert crate; do
    bash "packaging/$nom/install.sh" --prefix "$STAGE/$nom/usr" --binary "$(dirname "$BIN")/$binaire"
    strip --strip-unneeded "$STAGE/$nom/usr/bin/$binaire" 2>/dev/null || true
    TEXTE="$(cat packaging/nfpm-application.yaml.in)"
    remplir NOM "$nom"
    remplir LIBELLE "$libelle"
    remplir CONTENU "$(contenu "$STAGE/$nom")"
    [[ "$requiert" == - ]] && requiert="" || requiert=", ${requiert//,/, }"
    remplir REQUIERT "$requiert"
    remplir DEB_SUGGESTS "$(suggestions "$nom" 5)"
    remplir RPM_SUGGESTS "$(suggestions "$nom" 6)"
    remplir ARCH_SUGGESTS "$(suggestions "$nom" 4 raison)"
    # $crate : nom du paquet Arch de l'application seule, avant MLG-700.
    case "$nom" in
        hyprnote|hyprcalc)
            # hyprdesk-apps les réunissait (0.5.0 et 0.5.1).
            remplir DEB_BREAKS ""
            remplir DEB_CONFLICTS hyprdesk-apps
            remplir DEB_REPLACES hyprdesk-apps
            remplir RPM_CONFLICTS hyprdesk-apps
            remplir RPM_REPLACES hyprdesk-apps
            remplir ARCH_CONFLICTS hyprdesk-apps
            remplir ARCH_REPLACES hyprdesk-apps ;;
        hyprdisk)
            # Aucune version d'avant : rien à remplacer.
            remplir DEB_BREAKS ""
            remplir DEB_CONFLICTS ""
            remplir DEB_REPLACES ""
            remplir RPM_CONFLICTS ""
            remplir RPM_REPLACES ""
            remplir ARCH_CONFLICTS ""
            remplir ARCH_REPLACES "" ;;
        *)
            remplir DEB_BREAKS "\"hyprdesk (<< $SEPARATION)\""
            remplir DEB_CONFLICTS ""
            remplir DEB_REPLACES "\"hyprdesk (<< $SEPARATION)\""
            remplir RPM_CONFLICTS "\"hyprdesk < $SEPARATION\""
            remplir RPM_REPLACES ""
            remplir ARCH_CONFLICTS "\"hyprdesk<$SEPARATION\", $crate"
            remplir ARCH_REPLACES "$crate" ;;
    esac
    remplir VERSION "$VERSION"
    remplir RELEASE "$RELEASE"
    remplir ARCH "$ARCH"
    remplir GLIBC "$(glibc_requise "$STAGE/$nom/usr/bin/$binaire")"
    remplir MAINTAINER "$MAINTAINER"
    printf '%s\n' "$TEXTE" > "$DIST/nfpm-$nom.yaml"
    CONFIGS+=("$DIST/nfpm-$nom.yaml")
done < <([ "$APPLICATIONS" = 0 ] || grep -v '^#' packaging/applications.tsv)

# kinesis_desktop (MLG-793) : le même bureau sur Kinesis, avec Kinesis. Un
# gabarit par format : Debian n'accepte pas de « _ » dans un nom de paquet.
if [ -n "$KINESIS" ]; then
    SOI="$STAGE/kinesis_desktop"
    PROGRAMMES="${CARGO_TARGET_DIR:-target}/kinesis/release"
    bash packaging/kinesis_desktop/install.sh --racine "$SOI" --bureau "$(dirname "$BIN")" \
        --kinesis "$PROGRAMMES" --credits "$KINESIS/CREDITS.md"
    SA_GLIBC="$({ echo "$GLIBC"; for b in kinesis hyprctl; do glibc_requise "$PROGRAMMES/$b"; done; } | sort -uV | tail -1)"
    if [ "$CONTENEUR" = 1 ] && [ "$(printf '%s\n' "$SA_GLIBC" "$GLIBC_MAX" | sort -V | tail -1)" != "$GLIBC_MAX" ]; then
        echo "kinesis_desktop : glibc $SA_GLIBC requise, $GLIBC_MAX au plus attendue" >&2
        exit 1
    fi
    for f in "${FORMATS[@]}"; do
        TEXTE="$(cat packaging/kinesis_desktop/nfpm.yaml.in)"
        nom=kinesis_desktop
        [ "$f" != deb ] || nom=kinesis-desktop
        remplir NOM "$nom"
        remplir CONTENU "$(contenu "$SOI")"
        remplir SURCHARGES "$(bash packaging/kinesis_desktop/surcharges.sh)"
        remplir VERSION "$VERSION"
        remplir RELEASE "$RELEASE"
        remplir ARCH "$ARCH"
        remplir GLIBC "$SA_GLIBC"
        remplir MAINTAINER "$MAINTAINER"
        printf '%s\n' "$TEXTE" > "$DIST/nfpm-kinesis_desktop.$f.yaml"
        CONFIGS+=("$DIST/nfpm-kinesis_desktop.$f.yaml")
    done
fi

for c in "${CONFIGS[@]}"; do
    if grep -q '@[A-Z_]\+@' < <(grep -v '^\s*#' "$c"); then
        echo "marqueur non remplacé dans $c" >&2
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
    for c in "${CONFIGS[@]}"; do
        case "$c" in *kinesis_desktop."$f".yaml) ;; *kinesis_desktop.*) continue ;; esac
        nfpm_run package --config "$c" --packager "$f" --target "$DIST/"
    done
done
rm -rf "$STAGE"
ls -l "$DIST"/*.deb "$DIST"/*.rpm "$DIST"/*.pkg.tar.zst 2>/dev/null || true
