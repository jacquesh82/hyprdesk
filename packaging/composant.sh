#!/usr/bin/env bash
# shellcheck disable=SC2034,SC1111
# (SC2034 : COMP_* lues par les scripts qui sourcent celui-ci ; SC1111 : “ ”
#  typographiques des traductions anglaises.)
# Socle des scripts d'installation des composants autonomes (MLG-461) :
# packaging/lock, packaging/greeter, packaging/polkit et
# packaging/theme-engine. Sourcé, jamais lancé seul. Chaque composant
# s'installe sans le démon hyprdesk, sur le modèle de packaging/hyprfiles/.
#
# Options communes (comp_parse) :
#   --binary <fichier>     binaire déjà construit (sinon : cargo build
#                          --release --locked --bin <nom>, prérequis de
#                          construction compris : scripts/deps.sh)
#   --bin-dir <dossier>    où poser le binaire (défaut : ~/.local/bin)
#   --prefix <dossier>     paquet (PKGBUILD) : <dossier>/bin, <dossier>/share,
#                          <dossier>/lib ; ni root, ni service activé, ni
#                          dépendance proposée
#   --dry-run              dit ce qui serait fait, sans rien écrire ni lancer
#   --no-deps              ni prérequis de construction, ni dépendances
#   --optional-deps ask|all|none
#                          dépendances du composant (packaging/dependances.tsv)
#                          absentes : proposées (ask, au terminal), toutes
#                          installées, ou non
#   -h, --help             l'aide du script
# Les gestes root passent par hyprdesk_root (pkexec ou sudo, scripts/deps.sh).

# shellcheck source=../scripts/deps.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/../scripts/deps.sh"

COMP_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
HYPRDESK_ROOT="$COMP_ROOT"
COMP_BINARY=""
COMP_BIN_DIR="$HOME/.local/bin"
COMP_PREFIX=""
COMP_DRY=0
COMP_NO_DEPS=0
COMP_OPT_DEPS=""
COMP_REST=()

# comp_abs <chemin> : le chemin absolu (le script travaille depuis le dépôt).
comp_abs() {
    case "$1" in
        /*) printf '%s' "$1" ;;
        *) printf '%s/%s' "$PWD" "$1" ;;
    esac
}

# comp_parse <script> <arguments…> : options communes ; les autres restent
# dans COMP_REST, à lire par le composant. --help imprime l'en-tête du script.
comp_parse() {
    local script="$1"; shift
    while (($#)); do
        case "$1" in
            --binary) COMP_BINARY="$(comp_abs "${2:?--binary <fichier>}")"; shift 2 ;;
            --bin-dir) COMP_BIN_DIR="$(comp_abs "${2:?--bin-dir <dossier>}")"; shift 2 ;;
            --prefix) COMP_PREFIX="$(comp_abs "${2:?--prefix <dossier>}")"; COMP_BIN_DIR="$COMP_PREFIX/bin"; shift 2 ;;
            --dry-run) COMP_DRY=1; shift ;;
            --no-deps) COMP_NO_DEPS=1; export HYPRDESK_NO_DEPS=1; shift ;;
            --optional-deps) COMP_OPT_DEPS="${2:?--optional-deps ask|all|none}"; shift 2 ;;
            -h|--help) sed -n '2,/^set /p' "$script" | grep '^#' | grep -v '^# shellcheck' | sed 's/^# \{0,1\}//'; exit 0 ;;
            *) COMP_REST+=("$1"); shift ;;
        esac
    done
    case "$COMP_OPT_DEPS" in
        "") [[ -t 0 ]] && COMP_OPT_DEPS=ask || COMP_OPT_DEPS=none ;;
        ask|all|none) ;;
        *) echo "--optional-deps : ask, all ou none" >&2; exit 2 ;;
    esac
    cd "$COMP_ROOT" || exit 1
}

# comp_unknown : arrêt sur la première option que le composant ne connaît pas.
comp_unknown() {
    printf '%s\n' "$(hyprdesk_t "option inconnue : $1 (--help)" "unknown option: $1 (--help)")" >&2
    exit 2
}

# comp_packaged <binaire> : vrai si le paquet hyprdesk le fournit déjà
# (/usr/bin), hors construction d'un paquet : une copie dans ~/.local/bin
# passerait devant lui dans le PATH. Le script s'arrête alors, sans rien poser.
# HYPRDESK_COMP_SYSTEM_BIN : un autre dossier que /usr/bin, pour les essais
# à sec de scripts/verify.sh sur un poste où le paquet est installé.
COMP_SYSTEM_BIN="${HYPRDESK_COMP_SYSTEM_BIN:-/usr/bin}"
comp_packaged() {
    [[ -z "$COMP_PREFIX" && -x "$COMP_SYSTEM_BIN/$1" && "$COMP_BIN_DIR" != "$COMP_SYSTEM_BIN" ]] || return 1
    hd_ok "$(hyprdesk_t "déjà fourni par le paquet hyprdesk : $COMP_SYSTEM_BIN/$1 ; rien à poser" "already provided by the hyprdesk package: $COMP_SYSTEM_BIN/$1; nothing to install")"
}

# comp_banner <composant> <ligne fr> <ligne en>
comp_banner() {
    hd_banner "hyprdesk · $1" "$(hyprdesk_t "$2" "$3")" \
        "$( ((COMP_DRY)) && hyprdesk_t "Essai à sec : rien n'est écrit ni lancé." "Dry run: nothing is written or started.")"
}

# comp_act <libellé> <commande…> : lancée (journal, attente animée), ou dite
# en essai à sec.
comp_act() {
    local label="$1"; shift
    if ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait :" "would:") $label"
        hd_cmd "$*"
        return 0
    fi
    hd_run "$label" "$@"
}

# comp_root_act <libellé> <commande…> : la même, en root par hyprdesk_root
# (pkexec quand l'assistant conduit, sinon sudo ; jamais en essai à sec).
comp_root_act() {
    local label="$1"; shift
    if ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait, en root :" "would, as root:") $label"
        hd_cmd "$*"
        return 0
    fi
    hd_sudo_ready "$label" && hd_run "$label" hyprdesk_root "$@"
}

# comp_build_dir : le dossier de la construction du dépôt.
comp_build_dir() {
    if [[ "${CARGO_TARGET_DIR:-}" == /* ]]; then
        printf '%s/release' "$CARGO_TARGET_DIR"
    else
        printf '%s/%s/release' "$COMP_ROOT" "${CARGO_TARGET_DIR:-target}"
    fi
}

# comp_build <binaire…> : COMP_BUILT (dossier des binaires) ; --binary donné :
# son dossier, sans compiler. Sinon prérequis (sans le contrôle de Hyprland,
# que seul le démon demande), puis cargo build des seuls binaires nommés.
COMP_BUILT=""
comp_build() {
    local b
    hd_step "🔨" "Binaire" "Binary"
    if [[ -n "$COMP_BINARY" ]]; then
        COMP_BUILT="$(dirname -- "$COMP_BINARY")"
        if [[ -x "$COMP_BINARY" ]]; then
            hd_ok "$(hyprdesk_t "binaire donné :" "given binary:") $COMP_BINARY"
        elif ((COMP_DRY)); then
            hd_warn "$(hyprdesk_t "binaire donné absent : $COMP_BINARY" "given binary missing: $COMP_BINARY")"
        else
            hd_die_line "$(hyprdesk_t "binaire absent ou non exécutable : $COMP_BINARY" "binary missing or not executable: $COMP_BINARY")"
            return 1
        fi
        return 0
    fi
    COMP_BUILT="$(comp_build_dir)"
    if ((COMP_NO_DEPS == 0)); then
        HYPRDESK_DEPS_NO_HYPRLAND=1 hyprdesk_deps "$( ((COMP_DRY)) && echo --dry-run)" || return 1
    fi
    local args=(cargo build --release --locked)
    for b in "$@"; do args+=(--bin "$b"); done
    comp_act "$(hyprdesk_t "compilation de" "building") $*" "${args[@]}" || return 1
    if ((COMP_DRY == 0)); then
        for b in "$@"; do
            [[ -x "$COMP_BUILT/$b" ]] || { hd_die_line "$b : $(hyprdesk_t "absent de" "missing from") $COMP_BUILT"; return 1; }
        done
    fi
}

# comp_place <binaire construit> <dossier> : posé d'un coup (copie à côté,
# puis renommage), jamais un binaire à moitié écrit.
comp_place() {
    local src="$1" dst="$2" name stage
    name="$(basename -- "$src")"
    if ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait : $name posé dans $dst" "would: install $name into $dst")"
        return 0
    fi
    mkdir -p -- "$dst" || return 1
    stage="$(mktemp "$dst/.$name.XXXXXX")" || return 1
    if ! install -m755 -- "$src" "$stage" || ! mv -fT -- "$stage" "$dst/$name"; then
        rm -f -- "$stage"
        return 1
    fi
    hd_ok "$name → ${dst/#$HOME/\~}/$name"
}

# comp_optdeps <nom…> : les dépendances du composant (lignes de
# packaging/dependances.tsv), absentes, proposées comme le fait install.sh.
comp_optdeps() {
    local pm
    hd_step "🧩" "Dépendances" "Dependencies" \
        "Celles du composant, d'après packaging/dependances.tsv." \
        "The component's own, from packaging/dependances.tsv."
    if [[ -n "$COMP_PREFIX" ]]; then
        hd_note "$(hyprdesk_t "paquet : les dépendances sont celles du PKGBUILD" "package: the dependencies are the PKGBUILD's")"
        return 0
    fi
    if ((COMP_NO_DEPS)); then
        hd_note "$(hyprdesk_t "non vérifiées (--no-deps)" "not checked (--no-deps)")"
        return 0
    fi
    if (($# == 0)); then
        hd_ok "$(hyprdesk_t "aucune dépendance propre" "no dependency of its own")"
        return 0
    fi
    pm="$(hyprdesk_pm)"
    HYPRDESK_DEPS_ONLY="$*" hyprdesk_optdeps_scan "$pm"
    if ((${#OPT_PKGS[@]} == 0 && ${#OPT_MANUAL[@]} == 0)); then
        hd_ok "$(hyprdesk_t "toutes présentes :" "all present:") $*"
    elif ((${#OPT_PKGS[@]} == 0)); then
        hd_info "$(hyprdesk_t "les absentes ne sont pas dans les dépôts de ${pm:-la distribution}" "the missing ones are not in the ${pm:-distribution} repositories")"
    elif ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "proposerait :" "would offer:") ${OPT_PKGS[*]} (--optional-deps $COMP_OPT_DEPS)"
    else
        hyprdesk_optdeps_offer "$COMP_OPT_DEPS" "$pm" \
            || hd_warn "$(hyprdesk_t "installation incomplète : le composant marche sans elles, leur fonction non" "install incomplete: the component works without them, their feature does not")"
    fi
    return 0
}

# comp_bureau : le bureau hyprdesk est installé ; il tient alors lui-même
# l'agent polkit et le portail.
comp_bureau() {
    [[ -x "$HOME/.local/bin/hyprdesk" || -x "$COMP_BIN_DIR/hyprdesk" || -x "$COMP_SYSTEM_BIN/hyprdesk" ]]
}

# comp_session_env : l'environnement de la session transmis à systemd avant
# d'y démarrer un service (comme import_session_env d'install.sh).
comp_session_env() {
    systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE XDG_CURRENT_DESKTOP 2>/dev/null || true
}

# comp_unit_dir : les units systemd utilisateur (paquet : <prefix>/lib/systemd/user).
comp_unit_dir() {
    if [[ -n "$COMP_PREFIX" ]]; then
        printf '%s/lib/systemd/user' "$COMP_PREFIX"
    else
        printf '%s/systemd/user' "${XDG_CONFIG_HOME:-$HOME/.config}"
    fi
}

# comp_remove <fichier…> : retirés (dits en essai à sec).
comp_remove() {
    local f
    for f in "$@"; do
        if [[ ! -e "$f" && ! -L "$f" ]]; then
            hd_ok "$(hyprdesk_t "absent, rien à retirer :" "missing, nothing to remove:") ${f/#$HOME/\~}"
            continue
        fi
        if ((COMP_DRY)); then
            hd_info "$(hyprdesk_t "ferait : retirer" "would: remove") ${f/#$HOME/\~}"
        else
            rm -f -- "$f" && hd_ok "$(hyprdesk_t "retiré :" "removed:") ${f/#$HOME/\~}"
        fi
    done
}
