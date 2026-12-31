# shellcheck shell=bash
# Le paquet précompilé d'une release de hyprdesk (construit par le job
# packages de .github/workflows/ci.yml sur un tag v*) et sa vérification.
# Sourcé par scripts/install.sh et scripts/update.sh.
#
#   release_version           → « 0.6.0 », la version de ce dépôt (Cargo.toml) :
#                               celle qu'on installe, pas la dernière publiée —
#                               les scripts relus et le paquet vont ensemble
#   release_latest            → la dernière release publiée (information)
#   release_pkg_url <v> <pm> [<paquet>]
#                             → URL du paquet pour ce gestionnaire (vide : rien
#                               pour cette architecture ou distribution) ;
#                               <paquet> : hyprdesk (défaut), kinesis_desktop
#                               (kinesis-desktop en deb) ou une application de
#                               packaging/applications.tsv
#   release_verify <v> <fichier>
#                             → vérifie le paquet téléchargé (MLG-151) :
#                               empreinte dans SHA256SUMS de la release,
#                               toujours ; signature de SHA256SUMS (cosign,
#                               certificat du workflow ci.yml sur le tag v<v>)
#                               quand cosign est installé, obligatoire avec
#                               HYPRDESK_REQUIRE_SIGNATURE=1. Code 1 : refusé
#                               (à appeler AVANT toute élévation).
#   release_verify_commit <v> <commit>
#                             → la release v<v> est signée, et par une
#                               exécution de ci.yml sur ce commit-là : les
#                               scripts du dépôt à ce commit sont ceux de la
#                               release. cosign obligatoire. Code 1 : refusé
#   release_pkg_install <pm> <fichier…> → installe les paquets vérifiés, d'un
#                               coup (une seule autorisation)
#   release_pkg_extract <fichier> <pm> <dossier> [<programme>]
#                             → extrait <dossier>/usr/bin/hyprdesk (ou
#                               <programme>, sans « / » devant) du paquet
#                               vérifié, sans root ni installation : de quoi
#                               ouvrir l'assistant iced d'une première
#                               installation (MLG-423)
#
# Les paquets sont x86_64 (amd64) et aarch64 (arm64), comme scripts/package.sh.

RELEASE_REPO=jacquesh82/hyprdesk

release_version() {
    sed -n 's/^version = "\([0-9A-Za-z.+-]*\)"$/\1/p' "${HYPRDESK_ROOT:-.}/Cargo.toml" | head -1
}

release_latest() {
    curl -fsSL --proto '=https' --max-time 20 "https://api.github.com/repos/$RELEASE_REPO/releases/latest" \
        | sed -n 's/^.*"tag_name": *"v\([^"]*\)".*/\1/p' | head -1
}

release_arch() {
    case "$(uname -m)" in
        x86_64) echo x86_64 ;;
        aarch64) echo aarch64 ;;
    esac
}

# La description d'une release ; gardée dans RELEASE_CACHE (un dossier), s'il
# est donné : sept paquets, une seule requête.
release_assets() {
    local f="${RELEASE_CACHE:+$RELEASE_CACHE/release-$1.json}"
    [[ -n "$f" && -s "$f" ]] && { cat -- "$f"; return; }
    curl -fsSL --proto '=https' --max-time 30 "https://api.github.com/repos/$RELEASE_REPO/releases/tags/v$1" 2>/dev/null \
        | if [[ -n "$f" ]]; then tee -- "$f"; else cat; fi
}

release_pkg_url() {
    local version="$1" pm="$2" name="${3:-hyprdesk}" arch debarch pat
    arch="$(release_arch)" || return 1
    case "$arch" in
        x86_64) debarch=amd64 ;;
        aarch64) debarch=arm64 ;;
        *) return 1 ;;
    esac
    case "$pm" in
        pacman) pat="/${name}-${version}-[0-9]+-${arch}\\.pkg\\.tar\\.zst$" ;;
        apt-get) pat="/${name}_${version}-[0-9]+_${debarch}\\.deb$" ;;
        dnf) pat="/${name}-${version}-[0-9]+\\.${arch}\\.rpm$" ;;
        zypper) pat="/${name}-${version}-[0-9]+\\.${arch}\\.rpm$" ;;
        *) return 1 ;;
    esac
    release_assets "$version" | grep -o '"browser_download_url": *"[^"]*"' | cut -d'"' -f4 \
        | grep -E "^https://github\\.com/$RELEASE_REPO/releases/download/v${version}/" \
        | grep -E "$pat" | head -1
}

# Message d'un refus, sur la sortie d'erreur (hd_run le garde au journal).
release_refuse() { echo "paquet refusé : $*" >&2; return 1; }

# release_signature <version> <dossier> [options de cosign] : le SHA256SUMS du
# dossier est signé par le workflow ci.yml de ce dépôt, sur ce tag.
release_signature() {
    local version="$1" dir="$2"
    shift 2
    curl -fsSL --proto '=https' --max-time 60 -o "$dir/SHA256SUMS.sigstore.json" \
        "https://github.com/$RELEASE_REPO/releases/download/v${version}/SHA256SUMS.sigstore.json" \
        || release_refuse "signature SHA256SUMS.sigstore.json absente de la release v$version" || return 1
    cosign verify-blob \
        --bundle "$dir/SHA256SUMS.sigstore.json" \
        --certificate-identity "https://github.com/$RELEASE_REPO/.github/workflows/ci.yml@refs/tags/v${version}" \
        --certificate-oidc-issuer https://token.actions.githubusercontent.com \
        "$@" "$dir/SHA256SUMS" >&2 \
        || release_refuse "signature de SHA256SUMS invalide (ni ce dépôt, ni ce tag${1:+, ou pas ce commit})"
}

release_verify_commit() {
    local version="$1" commit="$2" dir rc=0
    [[ "$commit" =~ ^[0-9a-f]{40}$ ]] || release_refuse "commit « $commit »" || return 1
    command -v cosign >/dev/null 2>&1 \
        || release_refuse "cosign absent : la signature de la release v$version ne peut pas être vérifiée" || return 1
    dir="$(mktemp -d)" || return 1
    if curl -fsSL --proto '=https' --max-time 60 -o "$dir/SHA256SUMS" \
        "https://github.com/$RELEASE_REPO/releases/download/v${version}/SHA256SUMS"; then
        release_signature "$version" "$dir" --certificate-github-workflow-sha "$commit" || rc=1
    else
        release_refuse "SHA256SUMS absent de la release v$version" || rc=1
    fi
    rm -rf -- "$dir"
    ((rc == 0)) || return 1
    echo "signature vérifiée : release v$version construite par ci.yml au commit $commit"
}

release_verify() {
    local version="$1" file="$2" dir name base want got
    dir="$(dirname "$file")"
    name="$(basename "$file")"
    base="https://github.com/$RELEASE_REPO/releases/download/v${version}"
    curl -fsSL --proto '=https' --max-time 60 -o "$dir/SHA256SUMS" "$base/SHA256SUMS" \
        || release_refuse "SHA256SUMS absent de la release v$version (release antérieure à la vérification ? --from-source compile le dépôt)" || return 1
    # Une ligne « <empreinte>  <nom> » exactement, pour ce fichier.
    want="$(awk -v n="$name" '$2 == n || $2 == "*" n { print $1 }' "$dir/SHA256SUMS" | head -1)"
    [[ "$want" =~ ^[0-9a-f]{64}$ ]] || release_refuse "$name absent de SHA256SUMS" || return 1
    got="$(sha256sum "$file" | awk '{print $1}')"
    [[ "$got" == "$want" ]] || release_refuse "empreinte de $name : $got, attendue $want" || return 1
    echo "empreinte vérifiée : $name ($got)"
    if command -v cosign >/dev/null 2>&1; then
        release_signature "$version" "$dir" || return 1
        echo "signature vérifiée : SHA256SUMS signé par le workflow ci.yml du tag v$version"
    elif [[ "${HYPRDESK_REQUIRE_SIGNATURE:-0}" == 1 ]]; then
        release_refuse "HYPRDESK_REQUIRE_SIGNATURE=1 et cosign absent : la signature ne peut pas être vérifiée"
        return 1
    else
        echo "signature non vérifiée : cosign absent (empreinte seule ; HYPRDESK_REQUIRE_SIGNATURE=1 l'exige)"
    fi
}

# Les fichiers du paquet déjà présents sans propriétaire : les copies qu'une
# installation depuis les sources pose elle-même (pile PAM du verrouillage,
# session « hyprdesk », install_nightly_build.sh) ou qu'un installeur de
# miroir a laissées. pacman les refuse (« exists in filesystem ») et
# l'installation du paquet échoue ; ce sont les nôtres, le paquet les reprend.
# dpkg et rpm remplacent déjà un fichier sans propriétaire.
release_pacman_orphans() {
    local file="$1" p
    { tar -tf "$file" 2>/dev/null || bsdtar -tf "$file" 2>/dev/null; } \
        | grep -v -e '/$' -e '^\.' \
        | while IFS= read -r p; do
            [[ -e "/$p" || -L "/$p" ]] || continue
            pacman -Qoq "/$p" >/dev/null 2>&1 || echo "/$p"
        done
}

release_pkg_install() {
    local pm="$1"
    shift
    # Ses dépendances viennent des dépôts : leur liste à jour d'abord (MLG-704).
    if declare -F hyprdesk_refresh_repos >/dev/null; then hyprdesk_refresh_repos "$pm" || return 1; fi
    case "$pm" in
        # --overwrite sur ces chemins seulement. Un fichier de backup= (la
        # pile PAM) n'est pas écrasé pour autant : pacman garde la copie en
        # place et pose la sienne en .pacnew si elles diffèrent.
        pacman) local -a over=() ; local p f
                for f in "$@"; do
                    while IFS= read -r p; do
                        over+=(--overwrite "$p")
                        echo "repris par le paquet (fichier sans propriétaire) : $p"
                    done < <(release_pacman_orphans "$f")
                done
                # hyprdesk-apps (0.5.0 et 0.5.1) : ses deux applications ont
                # chacune leur paquet. pacman -U ne remplace pas un paquet en
                # conflit sans le demander : retiré juste avant, dans la même
                # autorisation.
                if [[ "$*" == */hyprnote-* || "$*" == */hyprcalc-* ]] && pacman -Qq hyprdesk-apps >/dev/null 2>&1; then
                    # shellcheck disable=SC2016 # développé par le sh de root
                    hyprdesk_root sh -c 'pacman -R --noconfirm hyprdesk-apps && exec pacman -U --noconfirm "$@"' \
                        hyprdesk-root "${over[@]}" "$@"
                else
                    hyprdesk_root pacman -U --noconfirm "${over[@]}" "$@"
                fi ;;
        apt-get) hyprdesk_root apt-get install -y -q "$@" ;;
        dnf) hyprdesk_root dnf install -y "$@" ;;
        # Paquet rpm non signé (pas de clé de signature nfpm) : zypper le
        # refuserait. Appelé seulement après release_verify, qui a contrôlé
        # l'empreinte (et la signature de SHA256SUMS si cosign est là).
        zypper) hyprdesk_root zypper --non-interactive install --allow-unsigned-rpm "$@" ;;
        *) return 1 ;;
    esac
}

release_pkg_extract() {
    local file="$1" pm="$2" dir="$3" quoi="${4:-usr/bin/hyprdesk}"
    case "$file" in /*) ;; *) file="$PWD/$file" ;; esac
    mkdir -p "$dir" || return 1
    case "$pm" in
        # pkg.tar.zst : tar de GNU lit le zstd s'il est là, bsdtar (libarchive) sinon.
        pacman) tar -xf "$file" -C "$dir" "$quoi" 2>/dev/null \
                    || bsdtar -xf "$file" -C "$dir" "$quoi" 2>/dev/null ;;
        apt-get) dpkg-deb -x "$file" "$dir" 2>/dev/null ;;
        dnf|zypper) { command -v rpm2cpio >/dev/null 2>&1 && command -v cpio >/dev/null 2>&1 \
                        && (cd "$dir" && rpm2cpio "$file" | cpio -idm --quiet "./$quoi") 2>/dev/null; } \
                    || bsdtar -xf "$file" -C "$dir" "./$quoi" 2>/dev/null ;;
        *) return 1 ;;
    esac
    [[ -x "$dir/$quoi" ]]
}
