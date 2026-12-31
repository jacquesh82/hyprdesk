# shellcheck shell=bash
# Kinesis, le compositeur, et le bureau qui va avec : kinesis_desktop.
# Sourcé par scripts/install.sh, update.sh et uninstall.sh après deps.sh et
# versions.sh ; la CI s'en sert aussi, seul, pour prendre les sources :
#
#   bash scripts/kinesis.sh sources <dossier>
#
#   kinesis_paquet <pm>          le nom du paquet (Debian n'accepte pas de « _ »)
#   kinesis_publie <version>     cette release a-t-elle ce paquet ?
#   kinesis_tenu_par             le paquet installé qui tient ses fichiers
#   kinesis_sources <dossier>    les sources de Kinesis, au commit épinglé
#   kinesis_compile <sources> <cible>
#   kinesis_archive <bureau> <kinesis> <credits> <archive.tar>
#                                les fichiers du paquet, avec leur liste
#   kinesis_pose <archive.tar>   en root, d'une seule autorisation
#   kinesis_clavier <disposition> <variante> <options>
#                                ces réglages, pour « kinesis config apply »
#   kinesis_retire               ce que kinesis_pose a posé, d'après la liste
#
# Compilé, kinesis_desktop va aux mêmes endroits que son paquet : ses chemins
# sont dans les programmes (hyprdesk_compositeur::bureau::DOSSIER). Sa liste
# de fichiers tient lieu de base de paquets.

KINESIS_DOSSIER=/usr/lib/kinesis_desktop
KINESIS_LISTE=$KINESIS_DOSSIER/fichiers

kinesis_paquet() {
    if [[ "$1" == apt-get ]]; then echo kinesis-desktop; else echo kinesis_desktop; fi
}

kinesis_publie() {
    [[ -n "$1" ]] && hyprdesk_version_ge "$1" "$KINESIS_PAQUET_DEPUIS"
}

kinesis_tenu_par() {
    local f="${HYPRDESK_RACINE:-}$KINESIS_DOSSIER/kinesis"
    [[ -e "$f" ]] || return 0
    if command -v pacman >/dev/null 2>&1; then
        pacman -Qqo "$f" 2>/dev/null || true
    elif command -v dpkg-query >/dev/null 2>&1; then
        dpkg-query -S "$f" 2>/dev/null | cut -d: -f1 | head -1 || true
    elif command -v rpm >/dev/null 2>&1; then
        rpm -qf --qf '%{NAME}\n' "$f" 2>/dev/null | grep -v ' ' || true
    fi
}

# Le commit de scripts/versions.sh, et lui seulement : pas de branche suivie,
# pas d'archive prise sans contrôle.
kinesis_sources() {
    local dir="$1"
    command -v git >/dev/null 2>&1 || { echo "git requis pour télécharger Kinesis" >&2; return 1; }
    if [[ ! -d "$dir/.git" ]]; then
        mkdir -p -- "$dir" && git -C "$dir" init -q || return 1
    fi
    git -C "$dir" fetch -q --depth 1 "$KINESIS_REPO" "$KINESIS_REF" \
        && git -C "$dir" checkout -q --detach FETCH_HEAD \
        && git -C "$dir" log -1 --format='Kinesis : %h %s' || return 1
    [[ -z "$KINESIS_COMMIT" || "$(git -C "$dir" rev-parse HEAD)" == "$KINESIS_COMMIT" ]] \
        || { echo "Kinesis : commit $(git -C "$dir" rev-parse HEAD), attendu $KINESIS_COMMIT" >&2; return 1; }
}

# Depuis son dossier : il a son .cargo/config.toml. Rien n'est écrit chez lui.
kinesis_compile() {
    local src="$1" cible
    cible="$(realpath -m -- "$2")"
    (cd -- "$src" && CARGO_TARGET_DIR="$cible" cargo build --release --locked -p kinesis -p hyprctl)
}

kinesis_archive() {
    local bureau="$1" kinesis="$2" credits="$3" archive="$4" racine pam rc=0
    racine="$(mktemp -d)" || return 1
    (
        set -e
        # Ces dossiers finissent dans /usr : lisibles par tous.
        umask 022
        bash packaging/kinesis_desktop/install.sh --racine "$racine/r" --bureau "$bureau" \
            --kinesis "$kinesis" --credits "$credits"
        # La pile du verrou, que le paquet pose à son installation.
        pam="$(hyprdesk_lock_pam_source)"
        if [[ -n "$pam" && ! -e "${HYPRDESK_RACINE:-}/etc/pam.d/kinesis_desktop-lock" ]]; then
            install -Dm644 "$pam" "$racine/r/etc/pam.d/kinesis_desktop-lock"
        fi
        cd "$racine/r"
        : > ".$KINESIS_LISTE"
        find . \( -type f -o -type l \) | sed 's/^\.//' | LC_ALL=C sort > "$racine/liste"
        mv -- "$racine/liste" ".$KINESIS_LISTE"
        chmod 644 ".$KINESIS_LISTE"
        # Les fichiers seuls, sans les dossiers : pour un dossier de l'archive
        # déjà là, tar en root met ses droits à 700 le temps de l'extraction,
        # même avec --no-overwrite-dir. /usr serait fermé à tout le monde, et
        # le resterait si l'extraction s'arrêtait.
        sed 's,^/,,' ".$KINESIS_LISTE" \
            | tar --owner=0 --group=0 --numeric-owner --no-recursion -cf "$archive" -T -
    ) || rc=1
    rm -rf -- "$racine"
    return "$rc"
}

# kinesis_fichiers <liste> : ses chemins, ceux de ce paquet seulement.
kinesis_fichiers() {
    [[ -f "$1" ]] || return 0
    grep -E '^/(usr/(lib|share|bin)|etc/pam\.d)/' -- "$1" \
        | grep -E 'kinesis' | grep -vE '(^|/)\.\.(/|$)' || true
}

kinesis_pose() {
    local archive="$1" racine="${HYPRDESK_RACINE:-}/" nouvelle f
    local -a perimes=()
    nouvelle="$(mktemp)" || return 1
    tar -xOf "$archive" "${KINESIS_LISTE#/}" > "$nouvelle" || { rm -f -- "$nouvelle"; return 1; }
    # Ce que la version d'avant avait et que celle-ci n'a plus. La pile PAM
    # reste : elle n'est posée que la première fois, et peut avoir été réglée.
    while IFS= read -r f; do
        [[ "$f" == /etc/* ]] || perimes+=("${racine%/}$f")
    done < <(LC_ALL=C comm -23 <(kinesis_fichiers "${racine%/}$KINESIS_LISTE") <(kinesis_fichiers "$nouvelle"))
    rm -f -- "$nouvelle"
    # L'archive n'a aucun dossier (kinesis_archive) : /usr et les siens gardent
    # leurs droits, même si l'extraction s'arrête ; ceux qui manquent sont créés
    # lisibles par tous. Un programme qui tourne est remplacé, pas réécrit.
    # shellcheck disable=SC2016 # développé par le sh lancé en root
    hyprdesk_root /bin/sh -c '
        umask 022
        tar -C "$1" --no-overwrite-dir -xpf "$2" || exit 1
        shift 2
        [ $# -eq 0 ] || rm -f -- "$@"
        ! command -v fc-cache >/dev/null 2>&1 || fc-cache -f /usr/share/fonts/kinesis_desktop >/dev/null 2>&1 || true
    ' kinesis-pose "$racine" "$archive" "${perimes[@]}"
}

# Vide compris : une variante d'avant ne reste pas sur une autre disposition.
kinesis_clavier() {
    local n v sep='['
    for n in layout variant options; do
        v="$(printf '%s' "${1:-}" | tr -cd 'A-Za-z0-9_:,.()+-')"
        printf '%s\n {"kind": "setting", "name": "keyboard.%s", "value": "%s"}' "$sep" "$n" "$v"
        sep=','
        shift || true
    done
    printf '\n]\n'
}

kinesis_retire() {
    local racine="${HYPRDESK_RACINE:-}" f
    local -a l=()
    while IFS= read -r f; do l+=("$racine$f"); done < <(kinesis_fichiers "$racine$KINESIS_LISTE")
    ((${#l[@]} > 0)) || return 0
    # shellcheck disable=SC2016 # développé par le sh lancé en root
    hyprdesk_root /bin/sh -c '
        r=$1; shift
        rm -f -- "$@" "$r/etc/pam.d/kinesis_desktop-lock"
        for d in lib/kinesis_desktop share/kinesis_desktop share/fonts/kinesis_desktop \
            share/licenses/kinesis_desktop share/doc/kinesis_desktop; do
            [ ! -d "$r/usr/$d" ] || find "$r/usr/$d" -depth -type d -empty -delete
        done
    ' kinesis-retire "$racine" "${l[@]}"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    set -euo pipefail
    cd "$(dirname "$0")/.."
    # shellcheck source=versions.sh disable=SC1091
    source scripts/versions.sh
    [[ "${1:-}" == sources && -n "${2:-}" ]] || { echo "usage : scripts/kinesis.sh sources <dossier>" >&2; exit 2; }
    kinesis_sources "$2"
fi
