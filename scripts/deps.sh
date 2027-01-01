#!/usr/bin/env bash
# shellcheck disable=SC2034,SC1111
# (SC2034 : variables lues par les scripts qui sourcent celui-ci, install.sh
#  notamment, à travers ui.sh et hyprdesk_deps ; SC1111 : “ ” typographiques
#  des traductions anglaises, pas des guillemets bash.)
# Prérequis de construction de Kinesis : installe ce qui manque au lieu de
# s'arrêter sur une erreur de compilation.
#
#   scripts/deps.sh              vérifie et installe ce qui manque
#   scripts/deps.sh --dry-run    montre seulement ce qui serait fait
#   source scripts/deps.sh       (install.sh, package.sh) puis : hyprdesk_deps
#
# 1. Paquets système, selon la distribution (pacman, apt, dnf, zypper) :
#    compilateur C (Lua embarqué), pkg-config, PAM de développement (libpam.so
#    est lié à la compilation), xkbcommon et Wayland de développement (cherchés
#    par pkg-config à la compilation), et les bibliothèques chargées à l'exécution
#    (Wayland, xkbcommon, Vulkan, EGL, fontconfig, xdg-utils). Seuls les
#    paquets absents sont installés, avec sudo.
# 2. Rust : au moins la `rust-version` de Cargo.toml. Une toolchain trop
#    ancienne (celle de la distribution, ou rustup sur une vieille version)
#    n'est pas remplacée : rustup installe la dernière stable dans le dossier
#    personnel (~/.cargo, ~/.rustup), sans sudo, et la construction l'utilise.
#
# HYPRDESK_NO_DEPS=1 (ou --no-deps pour install.sh) saute cette étape.

# Habillage (couleurs, icônes, étapes, attente) et hyprdesk_t.
# shellcheck source=ui.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/ui.sh"

# Le nom du produit, le même sur les deux compositeurs (MLG-822). Commandes,
# paquets et sessions gardent le leur : hyprdesk sur Hyprland, kinesis_desktop
# avec Kinesis.
# shellcheck disable=SC2034 # lu par install.sh, update.sh, uninstall.sh et wizard.sh
PRODUIT=Kinesis
# Avec son mode, comme Réglages → À propos : les deux peuvent être installés.
hyprdesk_produit() {
    if [[ "$(hyprdesk_compositeur)" == kinesis ]]; then hyprdesk_t "$PRODUIT (mode natif)" "$PRODUIT (native mode)"
    else hyprdesk_t "$PRODUIT (mode Hyprland)" "$PRODUIT (Hyprland mode)"; fi
}

# Version minimale de Rust : celle de Cargo.toml.
hyprdesk_rust_min() {
    sed -n 's/^rust-version = "\(.*\)"/\1/p' "${HYPRDESK_ROOT:-.}/Cargo.toml" | head -1
}

# Vrai si la version $1 est au moins $2.
hyprdesk_version_ge() {
    [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -1)" = "$2" ]
}

# Version de rustc utilisée par cargo (vide si aucune).
hyprdesk_rust_now() {
    rustc --version 2>/dev/null | awk '{print $2}' | sed 's/-.*//' || true
}

hyprdesk_pm() {
    for pm in pacman apt-get dnf zypper; do
        command -v "$pm" >/dev/null 2>&1 && { echo "$pm"; return; }
    done
}

# Paquets requis par gestionnaire.
hyprdesk_packages() {
    case "$1" in
        pacman) echo "base-devel pkgconf pam wayland libxkbcommon vulkan-icd-loader libglvnd fontconfig openssl git xdg-utils curl" ;;
        apt-get) echo "build-essential pkg-config libpam0g-dev libxkbcommon-dev libwayland-dev libwayland-client0 libwayland-egl1 libxkbcommon0 libvulkan1 libegl1 fontconfig libfontconfig-dev libssl-dev git xdg-utils curl ca-certificates" ;;
        dnf) echo "gcc make pkgconf-pkg-config pam-devel libxkbcommon-devel wayland-devel libwayland-client libwayland-egl libxkbcommon vulkan-loader libglvnd-egl fontconfig fontconfig-devel openssl-devel git xdg-utils curl" ;;
        zypper) echo "gcc make pkg-config pam-devel libxkbcommon-devel wayland-devel libwayland-client0 libwayland-egl1 libxkbcommon0 libvulkan1 libEGL1 fontconfig fontconfig-devel libopenssl-devel git xdg-utils curl" ;;
    esac
}

# Paquets absents parmi la liste.
hyprdesk_missing() {
    local pm="$1"; shift
    local p
    case "$pm" in
        pacman) pacman -T "$@" 2>/dev/null || true ;;
        apt-get)
            for p in "$@"; do
                grep -q "install ok installed" < <(dpkg-query -W -f='${Status}' "$p" 2>/dev/null) || echo "$p"
            done ;;
        dnf|zypper)
            for p in "$@"; do
                rpm -q --whatprovides "$p" >/dev/null 2>&1 || echo "$p"
            done ;;
    esac
}

# Exécute en root : directement ; par pkexec quand l'assistant iced conduit
# l'installation et qu'un agent polkit tient la session (HYPRDESK_ROOT_VIA=pkexec,
# MLG-423 : l'autorisation se demande dans une fenêtre) ; sinon par sudo.
# pkexec part du dossier de root avec un environnement vidé : la commande est
# relancée depuis le dossier courant (chemins relatifs du dépôt).
hyprdesk_root() {
    if [ "$(id -u)" = 0 ]; then
        "$@"
    elif [ "${HYPRDESK_ROOT_VIA:-}" = pkexec ] && command -v pkexec >/dev/null 2>&1; then
        # shellcheck disable=SC2016
        pkexec /bin/sh -c 'cd -- "$1" || exit 1; shift; exec "$@"' hyprdesk-root "$PWD" "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    else
        hd_die_line "$(hyprdesk_t "sudo introuvable : lancer en root « $* »" "sudo not found: run as root “$*”")"
        return 1
    fi
}

# Helper root de hyprdesk (MLG-507) qui connaît la famille de gestes $1
# (`hyprdesk-helper verbs`) : son chemin, paquet d'abord ; rien sinon.
hyprdesk_root_helper() {
    local h verbs
    local -a ou=(/usr/bin /usr/local/bin)
    [[ "$(hyprdesk_compositeur)" == kinesis ]] && ou=(/usr/lib/kinesis_desktop)
    for h in "${ou[@]/%//hyprdesk-helper}"; do
        if hyprdesk_root_owned "$h" && verbs="$("$h" verbs 2>/dev/null)" && grep -qx "$1" <<<"$verbs"; then
            echo "$h"
            return 0
        fi
    done
    return 1
}

# Geste de l'écran de connexion en root (packages, install [profil], enable,
# restore) : par le helper root s'il le connaît, sinon par le hyprdesk de
# root $1 (`greeter setup …`, ancien chemin).
hyprdesk_greeter_root() {
    local bin="$1" h
    shift
    if h="$(hyprdesk_root_helper greeter)"; then
        hyprdesk_root "$h" greeter "$@"
    else
        hyprdesk_root "$bin" greeter setup "$@"
    fi
}

# Pile PAM du verrouillage (MLG-153), /etc/pam.d/hyprdesk-lock : celle du
# dépôt qui suit la pile du système (system-auth : Arch, Fedora ;
# common-auth et common-account : Debian, Ubuntu, openSUSE). Rien : aucune
# ne convient, le verrou se replie sur « login ». Lue par install.sh
# (compilation) et packaging/lock/install.sh (MLG-461).
hyprdesk_lock_pam_source() {
    if [[ -f /etc/pam.d/system-auth ]]; then
        echo packaging/pam/hyprdesk-lock.system-auth
    elif [[ -f /etc/pam.d/common-auth && -f /etc/pam.d/common-account ]]; then
        echo packaging/pam/hyprdesk-lock.common-auth
    fi
}

# Session « hyprdesk » (MLG-381) : la copie système comparée à celle du dépôt,
# assets/hyprdesk.desktop. Une copie d'avant (Exec=Hyprland, sans le veilleur
# start-hyprland : avertissement au démarrage de Hyprland 0.57, MLG-459) est
# remise à jour, pas seulement une copie absente. Affiche absente, a-jour ou
# differente.
HYPRDESK_SESSION_FILE=/usr/share/wayland-sessions/hyprdesk.desktop
hyprdesk_session_state() {
    if [[ ! -e "$HYPRDESK_SESSION_FILE" ]]; then
        echo absente
    elif cmp -s assets/hyprdesk.desktop "$HYPRDESK_SESSION_FILE"; then
        echo a-jour
    else
        echo differente
    fi
}

# Pose (ou remet à jour) la session « hyprdesk », en root (hyprdesk_root).
hyprdesk_session_install() {
    hyprdesk_root install -o root -g root -m0644 assets/hyprdesk.desktop "$HYPRDESK_SESSION_FILE"
}

# Vrai si $1 est un exécutable ordinaire (pas un lien) appartenant à root,
# dans un dossier appartenant à root, ni l'un ni l'autre modifiable par le
# groupe ou les autres : un binaire que l'utilisateur ne peut pas remplacer.
hyprdesk_root_owned() {
    local f="$1" d
    [[ -f "$f" && -x "$f" && ! -L "$f" ]] || return 1
    d="$(dirname "$f")"
    [[ "$(stat -c %u "$f")" == 0 && "$(stat -c %u "$d")" == 0 ]] || return 1
    (( (8#$(stat -c %a "$f") & 8#022) == 0 && (8#$(stat -c %a "$d") & 8#022) == 0 ))
}

# Binaire hyprdesk à lancer en root (MLG-152) : jamais celui de ~/.local/bin,
# que tout programme de l'utilisateur peut remplacer. Celui du paquet
# (/usr/bin), sinon la copie root de l'écran de connexion (/usr/local/bin).
# Rien : code 1 (compilation : hyprdesk_root_install_build d'abord).
hyprdesk_root_bin() {
    local f
    local -a ou=(/usr/bin/hyprdesk /usr/local/bin/hyprdesk)
    # Le second : une installation d'avant MLG-871.
    [[ "$(hyprdesk_compositeur)" == kinesis ]] \
        && ou=(/usr/lib/kinesis_desktop/kinesis_desktop /usr/lib/kinesis_desktop/hyprdesk)
    for f in "${ou[@]}"; do
        hyprdesk_root_owned "$f" && { echo "$f"; return 0; }
    done
    return 1
}

# Compilation depuis le dépôt : le binaire construit, installé en root dans
# /usr/local/bin avant tout appel en root (qui vise alors cette copie).
hyprdesk_root_install_build() {
    hyprdesk_root install -o root -g root -m0755 "$1" /usr/local/bin/hyprdesk || return 1
    # Écran de connexion en binaire dédié (lancé par greetd), s'il a été
    # construit à côté : même copie root.
    local greeter
    greeter="$(dirname -- "$1")/kgreeter"
    [[ -x "$greeter" ]] || return 0
    # Son nom jusqu'à la 0.5.2 reste un lien : greetd peut encore le lancer.
    hyprdesk_root install -o root -g root -m0755 "$greeter" /usr/local/bin/kgreeter \
        && hyprdesk_root ln -sfn kgreeter /usr/local/bin/hyprdesk-greeter
}

# Binaires dédiés installés à côté de hyprdesk : écran de verrouillage,
# écran de connexion, agent polkit, backend de portail (MLG-384), moteur de
# thème, démon d'index de fichiers, économiseur d'écran (chacun ne lie que son
# code ; MLG-230 pour le moteur, MLG-465 pour l'index, MLG-489 pour
# l'économiseur).
# shellcheck disable=SC2034 # lue par les scripts qui sourcent celui-ci
HYPRDESK_COMPANIONS=(hyprdesk-lock kgreeter hyprdesk-polkit hyprdesk-portal hyprdesk-theme-engine hyprdesk-index hyprdesk-screensaver)

# Les binaires du bureau (MLG-442), dans l'ordre de la pose : les dédiés, puis
# hyprdesk en dernier (il ne lance les autres que s'ils sont là). Posés, mis à
# jour et retirés de la même façon par install.sh, update.sh et uninstall.sh ;
# un test (src/companion.rs) compare la liste aux [[bin]] de Cargo.toml et aux
# crates du workspace. Les sous-commandes qui tournent en processus à part
# (hyprdesk media-player, hyprdesk-portal --selecteur-partage) sont dans ces
# binaires : rien d'autre à poser. C'est tout ce que contient le paquet
# hyprdesk : les applications autonomes sont plus bas.
HYPRDESK_BINARIES=(hyprdesk-lock kgreeter hyprdesk-polkit hyprdesk-portal hyprdesk-theme-engine hyprdesk-index hyprdesk-screensaver hyprdesk)
# hyprdesk_construit <dossier construit> <binaire> : son fichier. cargo
# construit le bureau sous le nom kinesis_desktop (MLG-871) ; sur Hyprland il
# se pose sous le nom hyprdesk, /usr/bin/kinesis_desktop étant à l'autre paquet.
hyprdesk_construit() {
    if [[ "$2" == hyprdesk ]]; then echo "$1/kinesis_desktop"; else echo "$1/$2"; fi
}
# Binaires root seulement (MLG-507), jamais posés pour l'utilisateur : le
# helper des gestes d'administration, posé par root (/usr/bin par le paquet,
# /usr/local/bin par install.sh) avec sa politique polkit.
# shellcheck disable=SC2034 # lue par src/companion.rs (test)
HYPRDESK_ROOT_BINARIES=(hyprdesk-helper)
# Les crates qui les construisent (cargo build -p).
HYPRDESK_CRATES=(hyprdesk kgreeter hyprdesk-index hyprdesk-screensaver hyprdesk-helper)

# -- Applications autonomes : packaging/applications.tsv (MLG-700) --------------
# HyprFiles, HyprTerm, HyprPerf, HyprStore, HyprNote, HyprCalc et HyprDisk : au choix,
# cochées par défaut (--<nom> | --no-<nom>). À part des binaires ci-dessus, que
# hyprdesk attend tous : celles-ci peuvent manquer. Compilation : leur script
# (packaging/<nom>/install.sh) ; release : leur paquet, du même nom.

# Les lignes de la table, sans commentaires.
hyprdesk_apps_rows() {
    grep -v -e '^#' -e '^[[:space:]]*$' -- "$(dirname "${BASH_SOURCE[0]}")/../packaging/applications.tsv"
}
# shellcheck disable=SC2034 # lue aussi par les scripts qui sourcent celui-ci
mapfile -t HYPRDESK_APPS < <(hyprdesk_apps_rows | cut -f1)

# hyprdesk_app <nom> <colonne> : 2 binaire, 3 français, 4 anglais, 5 requiert,
# 6 crate (et nom du programme jusqu'à la 0.5.2).
hyprdesk_app() { hyprdesk_apps_rows | awk -F '\t' -v n="$1" -v c="$2" '$1 == n { print $c }'; }
# hyprdesk_app_label <nom> : son libellé, dans la langue des messages.
hyprdesk_app_label() { hyprdesk_t "$(hyprdesk_app "$1" 3)" "$(hyprdesk_app "$1" 4)"; }
# hyprdesk_apps_noms <nom…> : leurs noms affichés (« KFiles, KTerm »), le début
# du libellé. Le nom technique reste pour ce qui se tape : paquet, option.
hyprdesk_apps_noms() {
    local a l out=""
    for a in "$@"; do
        l="$(hyprdesk_app_label "$a")"
        out+="${out:+, }${l%%,*}"
    done
    printf '%s' "$out"
}
# hyprdesk_app_there <dossier> <nom> : son binaire et sa commande y sont, sous
# le nom d'aujourd'hui ou celui d'avant (MLG-822).
hyprdesk_app_there() {
    local b
    b="$(readlink -- "$1/$2")" || return 1
    [[ -x "$1/$b" && ( "$b" == "$(hyprdesk_app "$2" 2)" || "$b" == "$(hyprdesk_app "$2" 6)" ) ]]
}

# hyprdesk_apps_place <dossier construit> <dossier cible> <nom…>
hyprdesk_apps_place() {
    local src="$1" dst="$2" a
    shift 2
    for a in "$@"; do
        bash "$(dirname "${BASH_SOURCE[0]}")/../packaging/$a/install.sh" \
            --bin-dir "$dst" --binary "$src/$(hyprdesk_app "$a" 2)" || return 1
    done
}

# hyprdesk_apps_missing <dossier> : celles qui manquent, un nom par ligne.
hyprdesk_apps_missing() {
    local a
    for a in "${HYPRDESK_APPS[@]}"; do
        hyprdesk_app_there "$1" "$a" || echo "$a"
    done
    return 0
}

# hyprdesk_apps_remove <dossier> [--si-paquet] : retire les copies de
# l'utilisateur ; --si-paquet : seulement celles que /usr/bin fournit (elles
# passeraient devant dans le PATH). Écrit les noms retirés.
hyprdesk_apps_remove() {
    local dir="$1" a b v
    for a in "${HYPRDESK_APPS[@]}"; do
        b="$(hyprdesk_app "$a" 2)" v="$(hyprdesk_app "$a" 6)"
        [[ -e "$dir/$b" || -e "$dir/$v" || -L "$dir/$a" ]] || continue
        [[ "${2:-}" != --si-paquet || -x "/usr/bin/$b" || -x "/usr/bin/$v" ]] || continue
        bash "$(dirname "${BASH_SOURCE[0]}")/../packaging/$a/uninstall.sh" --bin-dir "$dir" || continue
        echo "$a"
    done
    return 0
}

# hyprdesk_build_args <nom…> : les options de cargo build pour le bureau et
# ces applications, une par ligne.
hyprdesk_build_args() {
    local x
    for x in "${HYPRDESK_CRATES[@]}"; do printf '%s\n' -p "$x"; done
    for x in "$@"; do printf '%s\n' -p "$(hyprdesk_app "$x" 6)"; done
}

# HyprNote, éditeur des fichiers texte : ces types (MLG-706), déclarés aussi
# par son .desktop (src/companion.rs le vérifie). Il en devient l'éditeur par
# défaut là où la personne n'en a pas choisi.
HYPRNOTE_TYPES=(text/plain text/markdown application/json application/yaml application/x-yaml application/xml application/toml text/csv text/tab-separated-values text/x-log)
HYPRNOTE_DESKTOP=io.github.jacquesh82.HyprNote.desktop

# hyprdesk_mime_choice <type> : l'application choisie pour ce type, rien
# sinon. Un choix est une ligne de [Default Applications] d'un mimeapps.list de
# configuration (le sien, celui de l'administrateur), pour le type ou l'un de
# ses alias (application/x-yaml ↔ application/yaml) ; ce que le système prend
# faute de choix (la première application qui se déclare, le défaut de la
# distribution) n'en est pas un.
hyprdesk_mime_choice() {
    local cfg="${XDG_CONFIG_HOME:-$HOME/.config}" d desk f app
    local -a types=("$1") dirs files desks
    IFS=: read -ra dirs <<< "${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
    for d in "${dirs[@]}"; do
        [[ -r "$d/mime/aliases" ]] || continue
        mapfile -t -O "${#types[@]}" types < <(awk -v t="$1" '$1 == t { print $2 } $2 == t { print $1 }' "$d/mime/aliases")
    done
    IFS=: read -ra desks <<< "${XDG_CURRENT_DESKTOP:-}"
    IFS=: read -ra dirs <<< "${XDG_CONFIG_DIRS:-/etc/xdg}"
    for d in "$cfg" "${dirs[@]}"; do
        for desk in "${desks[@]}"; do
            [[ -n "$desk" ]] && files+=("$d/${desk,,}-mimeapps.list")
        done
        files+=("$d/mimeapps.list")
    done
    # Celui de hyprdesk (« Toujours ouvrir avec »), et l'ancien emplacement.
    files+=("$cfg/hyprdesk-mimeapps.list" "${XDG_DATA_HOME:-$HOME/.local/share}/applications/mimeapps.list")
    for f in "${files[@]}"; do
        [[ -r "$f" ]] || continue
        app="$(awk -v t="${types[*]}" '
            BEGIN { n = split(t, l, " "); for (i = 1; i <= n; i++) voulu[l[i]] = 1 }
            /^[ \t]*\[/ { dans = ($0 ~ /^[ \t]*\[Default Applications\][ \t]*$/); next }
            dans {
                k = $0; sub(/[ \t]*=.*/, "", k); sub(/^[ \t]+/, "", k)
                if (!(k in voulu) || index($0, "=") == 0) next
                v = substr($0, index($0, "=") + 1); gsub(/^[ \t;]+|[ \t;]+$/, "", v)
                sub(/;.*/, "", v)
                if (v != "") { print v; exit }
            }' "$f")"
        [[ -n "$app" ]] && { echo "$app"; return 0; }
    done
    return 0
}

# hyprdesk_hyprnote_defaults : HyprNote par défaut pour chaque type de
# HYPRNOTE_TYPES sans choix. Une ligne par type : « pose<TAB>type », ou
# « garde<TAB>type<TAB>application choisie ».
hyprdesk_hyprnote_defaults() {
    local m app
    command -v xdg-mime >/dev/null 2>&1 || return 0
    for m in "${HYPRNOTE_TYPES[@]}"; do
        app="$(hyprdesk_mime_choice "$m")"
        if [[ -n "$app" ]]; then
            printf 'garde\t%s\t%s\n' "$m" "$app"
        elif xdg-mime default "$HYPRNOTE_DESKTOP" "$m" >/dev/null 2>&1; then
            printf 'pose\t%s\n' "$m"
        fi
    done
    return 0
}

# hyprdesk_hyprnote_defaults_remove <mimeapps.list> : retire de
# [Default Applications] les lignes qui donnent HyprNote seul à un type de
# HYPRNOTE_TYPES (désinstallation) ; le système reprend son choix d'avant.
hyprdesk_hyprnote_defaults_remove() {
    local f="$1" tmp
    [[ -f "$f" ]] || return 0
    tmp="$(mktemp "$f.XXXXXX")" || return 1
    if awk -v t="${HYPRNOTE_TYPES[*]}" -v app="$HYPRNOTE_DESKTOP" '
        BEGIN { n = split(t, l, " "); for (i = 1; i <= n; i++) voulu[l[i]] = 1 }
        /^[ \t]*\[/ { dans = ($0 ~ /^[ \t]*\[Default Applications\][ \t]*$/) }
        dans && index($0, "=") {
            k = $0; sub(/[ \t]*=.*/, "", k); sub(/^[ \t]+/, "", k)
            v = substr($0, index($0, "=") + 1); gsub(/^[ \t;]+|[ \t;]+$/, "", v)
            if ((k in voulu) && v == app) next
        }
        { print }' "$f" > "$tmp" && mv -f -- "$tmp" "$f"; then
        return 0
    fi
    rm -f -- "$tmp"
    return 1
}

# hyprdesk_symbols_split <dossier construit> <dossier des symboles> <binaire…> :
# compilation, met à part la table des symboles de chaque binaire puis l'en
# allège (MLG-739). La pile d'un processus figé ou d'un vidage mémoire se lit
# ensuite avec ses noms de fonctions, retrouvée par le BuildID :
#   gdb -iex "set debug-file-directory <dossier>" -p <pid>
#   addr2line -Cfe <dossier>/.build-id/ab/cdef….debug 0x1234
# Les trois dernières versions de chaque binaire sont gardées. Code 1 si une
# étape manque : le binaire reste alors entier, donc utilisable.
hyprdesk_symbols_split() {
    local src="$1" dst="$2" b id debug rc=0 old
    shift 2
    command -v objcopy >/dev/null 2>&1 && command -v readelf >/dev/null 2>&1 || return 1
    for b in "$@"; do
        id="$(readelf -n -- "$src/$b" 2>/dev/null | sed -n 's/^ *Build ID: \([0-9a-f]\{40\}\)$/\1/p' | head -1)"
        [[ -n "$id" ]] || { rc=1; continue; }
        debug="$dst/.build-id/${id:0:2}/${id:2}.debug"
        # Déjà allégé par une installation précédente, rien de neuf à garder.
        [[ "$(readelf -SW -- "$src/$b" 2>/dev/null)" == *' .symtab '* ]] || { [[ -f "$dst/$b/$id" ]] || rc=1; continue; }
        mkdir -p -- "$dst/$b" "${debug%/*}" || return 1
        if objcopy --only-keep-debug -- "$src/$b" "$dst/$b/.$id" \
            && mv -f -- "$dst/$b/.$id" "$dst/$b/$id" \
            && ln -sfn -- "../../$b/$id" "$debug" \
            && objcopy --strip-all -- "$src/$b" "$src/.$b.$$" \
            && mv -f -- "$src/.$b.$$" "$src/$b"; then
            while IFS= read -r old; do
                rm -f -- "$dst/$b/$old" "$dst/.build-id/${old:0:2}/${old:2}.debug"
            done < <(find "$dst/$b" -maxdepth 1 -type f ! -name '.*' -printf '%T@ %f\n' | sort -rn | tail -n +4 | cut -d' ' -f2)
        else
            rm -f -- "$dst/$b/.$id" "$src/.$b.$$"
            rc=1
        fi
    done
    return "$rc"
}

# hyprdesk_bins_place <dossier construit> <dossier cible> : compilation, pose
# de tous les binaires du bureau. Chaque copie remplace l'ancienne d'un coup
# (mv), jamais un binaire à moitié écrit. Code 1 au premier binaire absent ou
# impossible à poser.
hyprdesk_bins_place() {
    local src="$1" dst="$2" b f stage
    mkdir -p -- "$dst" || return 1
    for b in "${HYPRDESK_BINARIES[@]}"; do
        f="$(hyprdesk_construit "$src" "$b")"
        [[ -x "$f" ]] || { hd_ko "$b : $(hyprdesk_t "absent de" "missing from") $src"; return 1; }
        stage="$(mktemp "$dst/.hyprdesk-install.XXXXXX")" || return 1
        if ! install -m755 -- "$f" "$stage" || ! mv -f -- "$stage" "$dst/$b"; then
            rm -f -- "$stage"
            return 1
        fi
    done
    # Le nom de KGreeter jusqu'à la 0.5.2.
    ln -sfn -- kgreeter "$dst/hyprdesk-greeter"
}

# Les Réglages en programme (MLG-799) : hyprdesk sous un second nom, son
# entrée de menu et son icône.
HYPRDESK_REGLAGES=hyprdesk-settings

# hyprdesk_reglages_place <dossier des binaires> [données] : compilation, pose
# le lien, l'entrée et l'icône pour l'utilisateur. Un fichier du même nom qui
# n'est pas ce lien reste.
hyprdesk_reglages_place() {
    local dir="$1" data="${2:-${XDG_DATA_HOME:-$HOME/.local/share}}" n="$HYPRDESK_REGLAGES" ici
    ici="$(dirname "${BASH_SOURCE[0]}")/../packaging/reglages"
    if [[ -e "$dir/$n" && ! -L "$dir/$n" ]]; then
        hd_ko "$dir/$n : $(hyprdesk_t "nom déjà pris" "name already in use")"
        return 1
    fi
    ln -sfn -- hyprdesk "$dir/$n" \
        && install -Dm644 -- "$ici/$n.desktop" "$data/applications/$n.desktop" \
        && install -Dm644 -- "$ici/$n.svg" "$data/icons/hicolor/scalable/apps/$n.svg"
}

# hyprdesk_reglages_remove <dossier des binaires> [données] : les retire.
# Écrit le nom retiré.
hyprdesk_reglages_remove() {
    local dir="$1" data="${2:-${XDG_DATA_HOME:-$HOME/.local/share}}" n="$HYPRDESK_REGLAGES"
    [[ -L "$dir/$n" ]] || return 0
    rm -f -- "${dir:?}/$n" "$data/applications/$n.desktop" \
        "$data/icons/hicolor/scalable/apps/$n.svg" && echo "$n"
}

# hyprdesk_bins_missing <dossier> : les binaires absents du dossier, un par
# ligne.
hyprdesk_bins_missing() {
    local dir="$1" b
    for b in "${HYPRDESK_BINARIES[@]}"; do
        [[ -x "$dir/$b" ]] && continue
        # Un paquet d'avant MLG-871 : KGreeter y a son ancien nom.
        [[ "$b" == kgreeter && -x "$dir/hyprdesk-greeter" ]] || echo "$b"
    done
    return 0
}

# hyprdesk_bins_differ <dossier construit> <dossier cible> : les binaires de
# la cible qui ne sont pas ceux de la construction (absents compris).
hyprdesk_bins_differ() {
    local src="$1" dst="$2" b
    for b in "${HYPRDESK_BINARIES[@]}"; do
        cmp -s -- "$(hyprdesk_construit "$src" "$b")" "$dst/$b" || echo "$b"
    done
    return 0
}

# hyprdesk_bins_clear_user <dossier> : paquet installé, les copies de
# l'utilisateur (installations d'avant, ou une compilation) passeraient
# devant /usr/bin dans le PATH : chaque binaire que le paquet fournit est
# retiré du dossier. Écrit les noms retirés ; ceux que le paquet ne fournit
# pas restent.
hyprdesk_bins_clear_user() {
    local dir="$1" b
    for b in "${HYPRDESK_BINARIES[@]}" hyprdesk-greeter; do
        [[ -e "$dir/$b" || -L "$dir/$b" ]] || continue
        [[ -x "/usr/bin/$b" ]] || continue
        rm -f -- "${dir:?}/$b" || continue
        echo "$b"
    done
    return 0
}

# --- Dépendances externes : packaging/dependances.tsv (MLG-442) ---------------
# La source unique, que doctor et les paquets suivent (tests de
# src/doctor.rs). Colonnes : nom, rôle, sonde, arch, deb, rpm, suse, fonction,
# function, bureau.

hyprdesk_deps_table() {
    printf '%s' "${HYPRDESK_DEPS_TABLE:-$(dirname "${BASH_SOURCE[0]}")/../packaging/dependances.tsv}"
}

# Les lignes de la table, sans commentaires ni celles de l'autre bureau
# (dernière colonne).
hyprdesk_deps_rows() {
    local autre=kinesis_desktop
    [[ "$(hyprdesk_compositeur)" == kinesis ]] && autre=hyprdesk
    grep -v -e '^#' -e '^[[:space:]]*$' -e $'\t'"$autre\$" -- "$(hyprdesk_deps_table)" 2>/dev/null || true
}

# hyprdesk_session_kinesis : vrai dans une session Kinesis (elle signe la sienne
# « kinesis… »).
hyprdesk_session_kinesis() { [[ "${HYPRLAND_INSTANCE_SIGNATURE:-}" == kinesis* ]]; }

# hyprdesk_compositeur : hyprland ou kinesis, comme src/compositeur.rs. Celui
# que l'installation a choisi (HYPRDESK_COMPOSITEUR, plan_compositeur_resolve
# de scripts/install-plan.sh) ; sinon la session le dit par sa signature ; hors
# session, ce qui est installé, Hyprland d'abord.
hyprdesk_compositeur() {
    case "${HYPRDESK_COMPOSITEUR:-}" in
        kinesis|hyprland) echo "$HYPRDESK_COMPOSITEUR"; return 0 ;;
    esac
    case "${HYPRLAND_INSTANCE_SIGNATURE:-}" in
        kinesis*) echo kinesis ;;
        ?*) echo hyprland ;;
        *)
            if ! type -P Hyprland >/dev/null && ! type -P start-hyprland >/dev/null \
                && { type -P kinesis >/dev/null || [[ -x "${HYPRDESK_RACINE:-}/usr/lib/kinesis_desktop/kinesis" ]] \
                    || [[ -x "${HYPRDESK_RACINE:-}/usr/lib/kinesis/kinesis" ]]; }; then
                echo kinesis
            else
                echo hyprland
            fi ;;
    esac
}

# Dossiers où le chargeur trouve une bibliothèque (ceux de doctor).
hyprdesk_lib_dirs() {
    local d
    local -a v=()
    IFS=: read -r -a v <<< "${LD_LIBRARY_PATH:-}"
    for d in "${v[@]}" /usr/lib /usr/lib64 /lib /lib64 /usr/local/lib /usr/lib/x86_64-linux-gnu \
        /usr/lib/aarch64-linux-gnu /usr/lib/riscv64-linux-gnu /usr/lib/i386-linux-gnu; do
        [[ -n "$d" ]] && echo "$d"
    done
}

# hyprdesk_probe <sonde> : vrai si la dépendance est là (prog:a,b, fichier:/a,/b,
# lib:liba.so.2,liba.so ; « - » : jamais).
hyprdesk_probe() {
    local kind="${1%%:*}" x d
    local -a list=()
    [[ "$1" == *:* ]] || return 1
    IFS=, read -r -a list <<< "${1#*:}"
    case "$kind" in
        prog) for x in "${list[@]}"; do type -P -- "$x" >/dev/null 2>&1 && return 0; done ;;
        fichier) for x in "${list[@]}"; do [[ -e "$x" ]] && return 0; done ;;
        lib)
            while IFS= read -r d; do
                for x in "${list[@]}"; do [[ -e "$d/$x" ]] && return 0; done
            done < <(hyprdesk_lib_dirs) ;;
    esac
    return 1
}

# Colonne de paquet du gestionnaire (arch sans gestionnaire reconnu).
hyprdesk_deps_column() {
    case "$1" in
        apt-get) echo 5 ;; dnf) echo 6 ;; zypper) echo 7 ;; *) echo 4 ;;
    esac
}

# hyprdesk_pkg_pick <gestionnaire> <a|b> : le premier paquet que les dépôts
# proposent, sinon le premier nommé.
hyprdesk_pkg_pick() {
    local alt
    local -a alts=()
    IFS='|' read -r -a alts <<< "$2"
    for alt in "${alts[@]}"; do
        hyprdesk_pkg_available "$1" "$alt" && { echo "$alt"; return 0; }
    done
    echo "${alts[0]:-}"
}

# hyprdesk_optdeps_missing [<gestionnaire>] : les dépendances facultatives
# absentes, une par ligne : nom, paquet de la table pour ce gestionnaire
# (a|b possible), fonction dans la langue des messages, séparés par des
# tabulations. Celles qui sont sans objet ici (« - ») ne sont pas dites.
# HYPRDESK_DEPS_ONLY="<nom> <nom>…" : seulement ces lignes de la table,
# requises comme facultatives (installation d'un composant autonome,
# packaging/composant.sh, MLG-461). HYPRDESK_DEPS_SKIP="<nom>…" : jamais
# celles-ci (--no-widget-deps). Jamais proposés non plus : NetworkManager quand
# un autre programme tient le réseau, power-profiles-daemon à côté d'un autre
# gestionnaire d'énergie (MLG-645).
hyprdesk_optdeps_missing() {
    local pm="${1-$(hyprdesk_pm)}" col name role probe fr en pkg line
    local -a c=()
    col="$(hyprdesk_deps_column "$pm")"
    while IFS= read -r line; do
        IFS=$'\t' read -r -a c <<< "$line"
        name="${c[0]}" role="${c[1]}" probe="${c[2]}" pkg="${c[$((col - 1))]}" fr="${c[7]}" en="${c[8]}"
        if [[ -n "${HYPRDESK_DEPS_ONLY:-}" ]]; then
            [[ " $HYPRDESK_DEPS_ONLY " == *" $name "* && ( "$role" == facultatif || "$role" == requis ) && "$pkg" != - ]] || continue
        else
            [[ "$role" == facultatif && "$pkg" != - ]] || continue
        fi
        [[ " ${HYPRDESK_DEPS_SKIP:-} " == *" $name "* ]] && continue
        hyprdesk_probe "$probe" && continue
        case "$name" in
            nmcli) hyprdesk_network_holder >/dev/null && continue ;;
            powerprofilesctl) hyprdesk_power_holder >/dev/null && continue ;;
        esac
        printf '%s\t%s\t%s\n' "$name" "$pkg" "$(hyprdesk_t "$fr" "$en")"
    done < <(hyprdesk_deps_rows)
    return 0
}

# --- Programmes des widgets de la barre (MLG-645) -----------------------------
# Réseau, Bluetooth, batterie et énergie : ces widgets se cachent sans eux.
# L'installation les propose à part, cochés (--widget-deps), puis démarre
# leurs services. Noms de packaging/dependances.tsv ; les paquets deb et rpm
# les recommandent (test de src/doctor.rs).
# shellcheck disable=SC2034 # lue par install.sh et install-plan.sh
HYPRDESK_WIDGET_DEPS="nmcli bluetoothctl bluetoothd powerprofilesctl brightnessctl"

# hyprdesk_network_holder : le programme, autre que NetworkManager, qui tient
# le réseau ; code 1 s'il n'y en a pas. Deux gestionnaires à la fois peuvent
# couper la connexion : changer de l'un à l'autre reste à l'utilisateur.
hyprdesk_network_holder() {
    local p
    pgrep -x NetworkManager >/dev/null 2>&1 && return 1
    # systemd-networkd : le noyau coupe les noms à 15 caractères.
    for p in dhcpcd systemd-network connmand iwd wicd dhclient wpa_supplicant; do
        pgrep -x "$p" >/dev/null 2>&1 || continue
        [[ "$p" == systemd-network ]] && p=systemd-networkd
        echo "$p"
        return 0
    done
    # netifrc (OpenRC) : une interface réglée sans démon.
    for p in /etc/runlevels/*/net.*; do
        [[ -e "$p" && "$p" != */net.lo ]] && { echo netifrc; return 0; }
    done
    return 1
}

# hyprdesk_power_holder : un autre gestionnaire d'énergie, dont le paquet
# entre en conflit avec power-profiles-daemon ; code 1 sinon.
hyprdesk_power_holder() {
    local p
    for p in tlp tuned auto-cpufreq; do
        type -P -- "$p" >/dev/null 2>&1 && { echo "$p"; return 0; }
    done
    return 1
}

# Système d'init, comme crates/hyprdesk-hote : systemd, openrc, ou rien.
# HYPRDESK_RACINE : racine lue à la place de / (scripts/verifier-connexion.sh).
hyprdesk_init() {
    if [[ -d "${HYPRDESK_RACINE:-}/run/systemd/system" ]]; then echo systemd
    elif [[ -d "${HYPRDESK_RACINE:-}/run/openrc" ]]; then echo openrc; fi
}

# Vrai si un systemd d'utilisateur répond.
hyprdesk_systemd_user() { systemctl --user show-environment >/dev/null 2>&1; }

# La commande de redémarrage à écrire à l'utilisateur.
hyprdesk_reboot_hint() {
    if [[ "$(hyprdesk_init)" == systemd ]]; then echo "systemctl reboot"
    elif command -v loginctl >/dev/null 2>&1; then echo "loginctl reboot"
    else echo "sudo reboot"; fi
}

# Gestionnaire de connexion qui part au démarrage (gdm, greetd…), rien s'il n'y
# en a pas. Même lecture que crates/hyprdesk-hote, que les scripts ne peuvent
# pas appeler avant l'installation.
hyprdesk_dm() {
    local r="${HYPRDESK_RACINE:-}" f n dm=""
    case "$(hyprdesk_init)" in
        systemd)
            f="$r/etc/systemd/system/display-manager.service"
            [[ -L "$f" ]] && dm="$(basename "$(readlink "$f")" .service)" ;;
        openrc)
            if [[ -e "$r/etc/init.d/display-manager" ]]; then
                # Gentoo : un script pour tous, réglé dans conf.d.
                [[ -L "$r/etc/runlevels/default/display-manager" ]] \
                    && dm="$(sed -n 's/^[[:space:]]*DISPLAYMANAGER=["'\'']\{0,1\}\([A-Za-z0-9_-]*\).*/\1/p' \
                        "$r/etc/conf.d/display-manager" 2>/dev/null | tail -n 1 | tr '[:upper:]' '[:lower:]')"
            else
                # Artix, Alpine : un script chacun ; greetd en dernier.
                for f in "$r"/etc/runlevels/default/*; do
                    n="${f##*/}"
                    case "$n" in
                        greetd) dm="${dm:-greetd}"; continue ;;
                        gdm|sddm|lightdm|ly) ;;
                        *) grep -qsE '^[[:space:]]*provide[[:space:]]+([^#]*[[:space:]])?display-manager([[:space:]]|$)' \
                            "$r/etc/init.d/$n" || continue ;;
                    esac
                    [[ -n "$dm" && "$dm" != greetd ]] || dm="$n"
                done
            fi ;;
    esac
    [[ -z "$dm" ]] || echo "$dm"
}

# Vrai si l'écran de connexion de hyprdesk est en place : greetd, et sa
# commande est la nôtre (un autre écran peut s'en servir).
hyprdesk_greeter_ours() {
    [[ "$(hyprdesk_dm)" == greetd ]] \
        && grep -qsE '^[[:space:]]*command[[:space:]]*=.*hyprdesk' "${HYPRDESK_RACINE:-}/etc/greetd/config.toml"
}

# hyprdesk_greeter_chez_kinesis [programme] : vrai si l'écran de connexion en
# place lance un programme (celui-là) du dossier de Kinesis. Il est nommé par la
# commande de greetd, ou par la configuration du compositeur qui le porte.
hyprdesk_greeter_chez_kinesis() {
    local d="${HYPRDESK_RACINE:-}/etc/greetd" p="/usr/lib/kinesis_desktop/${1:-}"
    hyprdesk_greeter_ours || return 1
    grep -qF "$p" < <(grep -hE '^[[:space:]]*command[[:space:]]*=' "$d/config.toml" 2>/dev/null
        grep -hvE '^[[:space:]]*--' "$d/hyprdesk-hyprland.lua" 2>/dev/null)
}
# Vrai si cet écran n'est pas KGreeter alors que Kinesis l'apporte : celui du
# paquet hyprdesk, ou le programme d'avant MLG-871.
hyprdesk_greeter_perime() {
    hyprdesk_greeter_ours \
        && [[ -x "${HYPRDESK_RACINE:-}/usr/lib/kinesis_desktop/kgreeter" ]] \
        && ! hyprdesk_greeter_chez_kinesis kgreeter
}

# Consoles qui ouvrent une session toutes seules et lancent Hyprland : elles
# partiraient en même temps que l'écran de connexion. Une par ligne :
# « <terminal> <compte> <fichier du réglage> ».
hyprdesk_autologin() {
    local r="${HYPRDESK_RACINE:-}" l f t vt compte
    # compte_de <fichier…> : celui du dernier agetty --autologin, hors commentaires.
    compte_de() {
        sed -nE "s/^[^#]*[[:space:]\"'](--autologin[=[:space:]]+|-a[[:space:]]*)([A-Za-z_][A-Za-z0-9_.-]*).*/\2 /p" "$@" 2>/dev/null | tail -n 1
    }
    # lance_hyprland <compte> : son profil le fait, ou ne se laisse pas lire.
    lance_hyprland() {
        local maison p
        maison="$r$(awk -F: -v u="$1" '$1 == u { print $6; exit }' "$r/etc/passwd" 2>/dev/null)"
        [[ "$maison" != "$r" ]] || return 1
        [[ -r "$maison" && -x "$maison" ]] || return 0
        for p in .bash_profile .bash_login .profile .bashrc .zprofile .zlogin .zshrc .config/fish/config.fish; do
            grep -qsiE '^[^#]*(hyprland|hyprdesk)' "$maison/$p" && return 0
        done
        return 1
    }
    signaler() {
        compte="${2% }"
        [[ -z "$compte" ]] || ! lance_hyprland "$compte" || echo "$1 $compte ${3#"$r"}"
    }
    case "$(hyprdesk_init)" in
        systemd)
            # greetd arrête la console de son propre terminal.
            vt="$(sed -nE 's/^[[:space:]]*vt[[:space:]]*=[[:space:]]*([0-9]+).*/\1/p' "$r/etc/greetd/config.toml" 2>/dev/null | tail -n 1)"
            for l in "$r"/etc/systemd/system/getty.target.wants/getty@tty*.service; do
                t="${l##*@}" t="${t%.service}"
                [[ -L "$l" && "$t" != "tty${vt:-1}" ]] || continue
                for f in "$r/etc/systemd/system/getty@$t.service.d"/*.conf "$r"/etc/systemd/system/getty@.service.d/*.conf; do
                    [[ -n "$(compte_de "$f")" ]] || continue
                    signaler "$t" "$(compte_de "$f")" "$f"
                    break
                done
            done ;;
        openrc)
            for l in "$r"/etc/runlevels/*/agetty.tty*; do
                [[ -L "$l" ]] || continue
                t="${l##*/agetty.}"
                for f in "$r/etc/conf.d/agetty.$t" "$r/etc/conf.d/agetty"; do
                    [[ -n "$(compte_de "$f")" ]] || continue
                    signaler "$t" "$(compte_de "$f")" "$f"
                    break
                done
            done
            # Consoles tenues par inittab (Gentoo, Alpine).
            while read -r l; do
                [[ "$l" =~ (tty[0-9]+) ]] || continue
                signaler "${BASH_REMATCH[1]}" "$(compte_de <(echo "$l"))" "$r/etc/inittab"
            done < <(grep -E '^[^#]*:respawn:' "$r/etc/inittab" 2>/dev/null) ;;
    esac
    return 0
}

# Le dire à l'utilisateur, une phrase par console : « <phrase>\t<fichier> ».
hyprdesk_autologin_notes() {
    local t compte f
    while read -r t compte f; do
        printf '%s\t%s\n' "$(hyprdesk_t \
            "la console $t ouvre la session de $compte toute seule et lance Hyprland, en même temps que l'écran de connexion : retirez --autologin de $f" \
            "console $t logs $compte in by itself and starts Hyprland, alongside the login screen: remove --autologin from $f")" "$f"
    done < <(hyprdesk_autologin)
}

# Ce qu'il faut à l'écran de connexion, un par ligne : greetd, et cage quand
# Hyprland n'est pas là pour le porter.
hyprdesk_greeter_needs() {
    echo greetd
    # Kinesis choisi : il porte l'écran de connexion, installé ou sur le point
    # de l'être.
    [[ "$(hyprdesk_compositeur)" == kinesis ]] && return 0
    command -v start-hyprland >/dev/null 2>&1 || command -v Hyprland >/dev/null 2>&1 \
        || [[ -x "${HYPRDESK_RACINE:-}/usr/lib/kinesis_desktop/kinesis" ]] \
        || [[ -x "${HYPRDESK_RACINE:-}/usr/lib/kinesis/kinesis" ]] || echo cage
}

# hyprdesk_greeter_probe <gestionnaire de paquets> : pose
#   HYPRDESK_GREETER      ready | installable | unavailable
#   HYPRDESK_GREETER_WHY  la raison, quand il n'est pas possible
# shellcheck disable=SC2034 # lues par install-plan.sh et install.sh
hyprdesk_greeter_probe() {
    local p absents=()
    HYPRDESK_GREETER=ready HYPRDESK_GREETER_WHY=""
    if [[ -z "$(hyprdesk_init)" ]]; then
        HYPRDESK_GREETER=unavailable
        HYPRDESK_GREETER_WHY="$(hyprdesk_t "l'écran de connexion de Kinesis demande systemd ou OpenRC" "the Kinesis login screen needs systemd or OpenRC")"
        return 0
    fi
    for p in $(hyprdesk_greeter_needs); do
        command -v "$p" >/dev/null 2>&1 && continue
        HYPRDESK_GREETER=installable
        { [[ -n "${1:-}" ]] && hyprdesk_pkg_available "$1" "$p"; } || absents+=("$p")
    done
    ((${#absents[@]} > 0)) || return 0
    HYPRDESK_GREETER=unavailable
    HYPRDESK_GREETER_WHY="$(hyprdesk_t "absent, et pas dans les dépôts de ${1:-la distribution} :" "missing, and not in the ${1:-distribution} repositories:") ${absents[*]}"
}

# hyprdesk_with_companions <gestionnaire> <paquet…> : les paquets, et ceux
# qu'Arch n'entraîne pas, un par ligne : python-gobject, sans lequel
# powerprofilesctl ne démarre pas ; sous OpenRC, les services (Artix :
# bluez → bluez-openrc).
hyprdesk_with_companions() {
    local pm="$1" p
    shift
    printf '%s\n' "$@"
    [[ "$pm" == pacman ]] || return 0
    for p in "$@"; do
        [[ "$p" == power-profiles-daemon ]] && echo python-gobject
    done
    [[ "$(hyprdesk_init)" == openrc ]] || return 0
    for p in "$@"; do
        hyprdesk_pkg_available "$pm" "$p-openrc" && echo "$p-openrc"
    done
    return 0
}

# hyprdesk_services_of <paquet…> : les services à démarrer pour ces paquets,
# un par ligne, au nom que leur donne l'init en place.
hyprdesk_services_of() {
    local init p s names
    init="$(hyprdesk_init)"
    for p in "$@"; do
        case "$p" in
            networkmanager|network-manager|NetworkManager) names="NetworkManager network-manager" ;;
            bluez) names="bluetooth bluetoothd" ;;
            power-profiles-daemon) names="power-profiles-daemon" ;;
            *) continue ;;
        esac
        for s in $names; do
            case "$init" in
                systemd) systemctl cat "$s.service" >/dev/null 2>&1 || continue ;;
                openrc) [[ -e "/etc/init.d/$s" ]] || continue ;;
                *) continue ;;
            esac
            echo "$s"
            break
        done
    done
    return 0
}

# hyprdesk_services_start <service…> : démarrés, et à chaque démarrage. Un
# seul geste root : sous pkexec, une seule autorisation.
hyprdesk_services_start() {
    case "$(hyprdesk_init)" in
        systemd) hyprdesk_root systemctl enable --now "$@" ;;
        openrc)
            # shellcheck disable=SC2016 # évalué par le sh lancé en root
            hyprdesk_root sh -c 'rc=0
for s in "$@"; do rc-update add "$s" default && rc-service --ifstopped "$s" start || rc=1; done
exit $rc' hyprdesk-services "$@" ;;
        *) return 1 ;;
    esac
}

# hyprdesk_optdeps_count : « présentes/sondées », comme le dit doctor.
hyprdesk_optdeps_count() {
    local n=0 m=0 probe
    while IFS=$'\t' read -r _ _ probe _; do
        [[ "$probe" == - ]] && continue
        m=$((m + 1))
        hyprdesk_probe "$probe" && n=$((n + 1))
    done < <(hyprdesk_deps_rows)
    echo "$n/$m"
}

# hyprdesk_optdeps_scan [<gestionnaire>] : relève les dépendances facultatives
# absentes et les classe (OPT_PKGS : installables depuis les dépôts, noms de
# la distribution ; OPT_MANUAL : hors des dépôts ; OPT_NUM : paquet de chaque
# ligne numérotée) ; affiche la liste numérotée.
OPT_PKGS=() OPT_MANUAL=() OPT_NUM=()
hyprdesk_optdeps_scan() {
    local pm="${1-$(hyprdesk_pm)}" aur="" name spec feature dpkg i=0 seen=" "
    OPT_PKGS=() OPT_MANUAL=() OPT_NUM=()
    [[ "$pm" == pacman ]] && aur="$(hyprdesk_aur_helper || true)"
    while IFS=$'\t' read -r name spec feature; do
        [[ -n "$name" ]] || continue
        dpkg=""
        [[ -n "$pm" ]] && dpkg="$(hyprdesk_pkg_pick "$pm" "$spec")"
        if [[ -n "$dpkg" ]] && hyprdesk_pkg_available "$pm" "$dpkg"; then
            i=$((i + 1))
            printf '  %s%2d%s %s%s%s — %s %s(%s)%s\n' "$C_ACCENT$C_BOLD" "$i" "$C_RESET" "$C_BOLD" "$name" "$C_RESET" \
                "$feature" "$C_GREY" "$dpkg" "$C_RESET"
            OPT_NUM+=("$dpkg")
            [[ "$seen" == *" $dpkg "* ]] || { OPT_PKGS+=("$dpkg"); seen+="$dpkg "; }
        else
            dpkg="${spec%%|*}"
            printf '   %s—%s %s%s%s — %s %s(%s)%s\n' "$C_GREY" "$C_RESET" "$C_BOLD" "$name" "$C_RESET" "$feature" "$C_GREY" \
                "$dpkg, $(hyprdesk_t "absent des dépôts" "not in the repositories")${aur:+ : $aur -S $dpkg}" "$C_RESET"
            [[ " ${OPT_MANUAL[*]} " == *" $dpkg "* ]] || OPT_MANUAL+=("$dpkg")
        fi
    done < <(hyprdesk_optdeps_missing "$pm")
    return 0
}

# hyprdesk_optdeps_offer <ask|all|none> [<gestionnaire>] : après
# hyprdesk_optdeps_scan, installe celles des dépôts selon le choix (ask :
# toutes, aucune, ou les numéros de la liste). Code 1 si l'installation
# choisie n'a pas abouti ; OPT_CHOSEN : les paquets choisis.
OPT_CHOSEN=()
hyprdesk_optdeps_offer() {
    local mode="$1" pm="${2-$(hyprdesk_pm)}" reply n
    OPT_CHOSEN=()
    ((${#OPT_PKGS[@]} > 0)) || return 0
    case "$mode" in
        all) OPT_CHOSEN=("${OPT_PKGS[@]}") ;;
        none) hd_note "$(hyprdesk_t "non installées (--optional-deps none)" "not installed (--optional-deps none)")" ;;
        ask)
            printf '  %s?%s ' "$C_ACCENT$C_BOLD" "$C_RESET"
            read -r -p "$(hyprdesk_t "Installer : [T]outes, [n]on, ou les numéros (ex. 1 3) ? " "Install: [A]ll, [n]one, or the numbers (e.g. 1 3)? ")" reply || reply=n
            case "$reply" in
                ""|[tTaAoOyY]*) OPT_CHOSEN=("${OPT_PKGS[@]}") ;;
                [nN]*) ;;
                *)
                    # Numéros de la liste.
                    for n in $reply; do
                        if [[ "$n" =~ ^[0-9]+$ ]] && ((n >= 1 && n <= ${#OPT_NUM[@]})); then
                            OPT_CHOSEN+=("${OPT_NUM[$((n - 1))]}")
                        fi
                    done ;;
            esac ;;
    esac
    ((${#OPT_CHOSEN[@]} > 0)) || return 0
    mapfile -t OPT_CHOSEN < <(hyprdesk_with_companions "$pm" "${OPT_CHOSEN[@]}" | awk '!seen[$0]++')
    hd_sudo_ready "$(hyprdesk_t "installer les dépendances facultatives" "install the optional dependencies")" \
        && hd_run "$(hyprdesk_t "installation de" "installing") ${OPT_CHOSEN[*]}" hyprdesk_install_packages "$pm" "${OPT_CHOSEN[@]}" \
        || return 1
    # Sur Arch, un paquet installé ne démarre pas son service. Un échec ici
    # n'annule rien : les programmes sont là.
    local -a services=()
    mapfile -t services < <(hyprdesk_services_of "${OPT_CHOSEN[@]}")
    ((${#services[@]} == 0)) \
        || hd_run "$(hyprdesk_t "démarrage des services" "starting the services") ${services[*]}" hyprdesk_services_start "${services[@]}" \
        || hd_warn "$(hyprdesk_t "services à démarrer à la main :" "services to start by hand:") ${services[*]}"
    return 0
}

# hyprdesk_check_commit <dossier> <commit attendu> <nom> (MLG-154) : la copie
# git est-elle au commit épinglé par scripts/versions.sh ? Commit attendu vide
# (référence passée à la main) : signalé, accepté. Différent : code 1.
hyprdesk_check_commit() {
    local dir="$1" want="$2" what="$3" got
    got="$(git -C "$dir" rev-parse 'HEAD^{commit}' 2>/dev/null)" || {
        hd_ko "$what : $(hyprdesk_t "copie git illisible" "unreadable git copy") ($dir)"
        return 1
    }
    if [[ -z "$want" ]]; then
        hd_warn "$what : $(hyprdesk_t "référence choisie à la main, commit non vérifié" "reference chosen by hand, commit not checked") (${got:0:12})"
        return 0
    fi
    [[ "$got" == "$want" ]] && return 0
    hd_ko "$what : $(hyprdesk_t "commit $got, attendu $want (étiquette déplacée ou dépôt substitué) : rien n'est compilé" "commit $got, expected $want (tag moved or repository substituted): nothing is built")"
    return 1
}

# Valeurs de scripts/versions.sh lues comme données (MLG-151) : le fichier
# d'une autre révision (update.sh, avant le git pull) n'est jamais exécuté.
#   hyprdesk_versions_get <texte de versions.sh> <NOM> → la valeur par défaut
# Seules les lignes NOM="${HYPRDESK_NOM:-valeur}" sont reconnues ; une valeur
# hors de [A-Za-z0-9._/-] est refusée (vide).
hyprdesk_versions_get() {
    local text="$1" name="$2" v
    v="$(printf '%s\n' "$text" | sed -n "s/^$name=\"\\\${HYPRDESK_$name:-\\([^}\"]*\\)}\"\$/\\1/p" | head -1)"
    [[ "$v" =~ ^[A-Za-z0-9._/-]*$ ]] || v=""
    printf '%s' "$v"
}

# Lecteur d'empreintes digitales (MLG-214) : son nom s'il y en a un, rien sinon.
# fprintd présent : ce qu'il voit. Sinon, les périphériques USB : un fabricant
# de lecteurs connu (Goodix, Validity, Upek, Egis, FPC, Focaltech, AuthenTec…),
# ou un nom de produit qui le dit (Synaptics et Elan font aussi des pavés).
hyprdesk_fingerprint_reader() {
    local d v p name
    if command -v fprintd-list >/dev/null 2>&1; then
        name="$(fprintd-list "${USER:-$(id -un)}" 2>/dev/null | sed -n 's/^Fingerprints for user .* on \(.*\) (.*$/\1/p' | head -1)"
        [ -n "$name" ] && { printf '%s' "$name"; return 0; }
    fi
    for d in /sys/bus/usb/devices/*; do
        [ -r "$d/idVendor" ] || continue
        v="$(cat "$d/idVendor" 2>/dev/null)"
        p="$(cat "$d/product" 2>/dev/null)"
        case "$v" in
            27c6|138a|147e|1c7a|298d|10a5|2808|08ff|2541)
                printf '%s' "${p:-$(hyprdesk_t "lecteur d'empreintes" "fingerprint reader") ($v)}"; return 0 ;;
            06cb|04f3|0483)
                case "$(printf '%s' "$p" | tr '[:upper:]' '[:lower:]')" in
                    *finger*|*fprint*|*prometheus*|*biometric*) printf '%s' "$p"; return 0 ;;
                esac ;;
        esac
    done
    return 1
}

# hyprdesk_refresh_repos <gestionnaire> : la liste des paquets à jour, une
# fois par installation (HYPRDESK_REPOS_FRESH), avant d'en installer. Sans
# elle, une liste vieille de quelques semaines nomme des versions que les
# miroirs n'ont plus : tout échoue (« failed retrieving file », MLG-704).
# Arch n'accepte pas de rafraîchir sans mettre à jour (mise à jour partielle) :
# le système entier est mis à jour, comme pour Hyprland.
hyprdesk_refresh_repos() {
    [[ "${HYPRDESK_REPOS_FRESH:-0}" == 1 ]] && return 0
    case "$1" in
        pacman) hyprdesk_root pacman -Syu --noconfirm ;;
        apt-get) hyprdesk_root apt-get update -qq ;;
        dnf) hyprdesk_root dnf makecache -q ;;
        zypper) hyprdesk_root zypper --non-interactive --quiet refresh ;;
        *) return 0 ;;
    esac || return 1
    export HYPRDESK_REPOS_FRESH=1
}

hyprdesk_install_packages() {
    local pm="$1"; shift
    # Notés dans l'état d'origine : uninstall.sh --restore propose de les retirer.
    if command -v origine_note_pkgs >/dev/null 2>&1; then origine_note_pkgs "$@"; fi
    hyprdesk_refresh_repos "$pm" || return 1
    case "$pm" in
        pacman) hyprdesk_root pacman -S --needed --noconfirm "$@" ;;
        apt-get) hyprdesk_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "$@" >/dev/null ;;
        dnf) hyprdesk_root dnf install -y -q "$@" ;;
        zypper) hyprdesk_root zypper --non-interactive --quiet install "$@" ;;
    esac
}

# Version de Hyprland installée (binaire) et de la session en cours.
hyprdesk_hyprland_installed() {
    command -v Hyprland >/dev/null 2>&1 \
        && Hyprland --version 2>/dev/null | head -1 | awk '{print $2}' | sed 's/^v//'
}
hyprdesk_hyprland_running() {
    [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && command -v hyprctl >/dev/null 2>&1 \
        && hyprctl -j version 2>/dev/null | sed -n 's/.*"tag": *"v\{0,1\}\([0-9.]*\).*/\1/p' | head -1
}

# ABI du Hyprland qui tourne : son commit et les versions des bibliothèques
# hypr* de sa compilation. Un paquet recompilé (0.57.2-2 → 0.57.2-3) peut la
# changer sans changer de version, et Hyprland refuse alors les plugins
# compilés avant (« Version mismatch »). Sans abiHash : la version.
hyprdesk_hyprland_abi() {
    local abi
    [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && command -v hyprctl >/dev/null 2>&1 || return 1
    abi="$(hyprctl -j version 2>/dev/null | sed -n 's/.*"abiHash": *"\([^"]*\)".*/\1/p' | head -1)"
    if [ -n "$abi" ]; then printf '%s\n' "$abi"; else hyprdesk_hyprland_running; fi
}

# Installe ou met à jour Hyprland par la distribution (Arch : mise à jour
# complète, pacman n'acceptant pas de mise à jour partielle).
hyprdesk_upgrade_hyprland() {
    case "${1:-$(hyprdesk_pm)}" in
        pacman) hyprdesk_root pacman -Syu --needed --noconfirm hyprland && export HYPRDESK_REPOS_FRESH=1 ;;
        apt-get) hyprdesk_root apt-get update -qq && hyprdesk_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq hyprland >/dev/null ;;
        dnf) hyprdesk_root dnf install -y -q hyprland && hyprdesk_root dnf upgrade -y -q hyprland ;;
        zypper) hyprdesk_root zypper --non-interactive --quiet install hyprland ;;
        *) return 1 ;;
    esac
}

# Contrôles préalables, AVANT toute modification : critères de base. Un échec
# arrête l'installation avec la marche à suivre ; code 0 si tout va bien,
# 1 sinon, 3 si seul Hyprland est trop ancien (l'assistant propose la mise à jour).
hyprdesk_preflight() {
    local fails=0 only_hypr=1 hmin="${HYPRDESK_HYPRLAND_MIN:-0.57}" v run free
    _pf_ko() { # _pf_ko <constat> [<marche à suivre>] [hypr]
        hd_ko "$1"
        [ -n "${2:-}" ] && hd_hint "$2"
        fails=$((fails + 1))
        [ "${3:-}" = hypr ] || only_hypr=0
    }
    # Kinesis : la release choisie a-t-elle son paquet ? Compilé, il va aux
    # mêmes endroits que le paquet : jamais par-dessus.
    _pf_kinesis() {
        local v p
        if [ "${FROM_SOURCE:-0}" = 1 ]; then
            p="$(kinesis_tenu_par)"
            [ -z "$p" ] || _pf_ko "$(hyprdesk_t "le paquet $p est déjà installé : la compilation irait par-dessus" "the $p package is already installed: the build would overwrite it")" \
                "$(hyprdesk_t "garder le paquet (./scripts/install.sh), ou le retirer d'abord" "keep the package (./scripts/install.sh), or remove it first")"
        else
            v="$(sed -n 's/^version = "\(.*\)"/\1/p' "${HYPRDESK_ROOT:-.}/Cargo.toml" | head -1)"
            kinesis_publie "$v" || _pf_ko "$(hyprdesk_t "la release $v n'a pas le paquet kinesis_desktop (à partir de la $KINESIS_PAQUET_DEPUIS)" "the $v release has no kinesis_desktop package (from $KINESIS_PAQUET_DEPUIS on)")" \
                "$(hyprdesk_t "le compiler avec Kinesis : ./scripts/install_nightly_build.sh ; ou rester sur Hyprland $hmin ou plus : --compositor hyprland" "build it with Kinesis: ./scripts/install_nightly_build.sh; or stay on Hyprland $hmin or newer: --compositor hyprland")"
        fi
    }
    # Titre d'étape, sauf si l'appelant l'a déjà posé (HD_PREFLIGHT_HEADER=0).
    if [ "${HD_PREFLIGHT_HEADER:-1}" != 0 ]; then
        hd_step "🔎" "Contrôles préalables" "Preflight checks" \
            "Rien n'est modifié tant que ces critères de base ne sont pas tous remplis." \
            "Nothing is changed until all these basic criteria are met."
    fi
    if [ "$(id -u)" = 0 ]; then
        _pf_ko "$(hyprdesk_t "lancé en root" "running as root")" \
            "$(hyprdesk_t "lancer en utilisateur : sudo sera demandé quand il le faut" "run as your user: sudo is asked when needed")"
    else
        hd_ok "$(hyprdesk_t "utilisateur :" "user:") $(id -un)"
    fi
    case "$(uname -m)" in
        x86_64|aarch64) hd_ok "$(hyprdesk_t "architecture :" "architecture:") $(uname -m)" ;;
        *) _pf_ko "$(hyprdesk_t "architecture non prise en charge :" "unsupported architecture:") $(uname -m)" \
            "$(hyprdesk_t "Kinesis se construit pour x86_64 et aarch64" "Kinesis builds for x86_64 and aarch64")" ;;
    esac
    # Ouverte par logind ou elogind : systemd n'est pas requis (MLG-627).
    if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -w "$XDG_RUNTIME_DIR" ]; then
        hd_ok "$(hyprdesk_t "session ouverte :" "logged-in session:") $XDG_RUNTIME_DIR"
    else
        _pf_ko "$(hyprdesk_t "session utilisateur absente (XDG_RUNTIME_DIR)" "no user session (XDG_RUNTIME_DIR)")" \
            "$(hyprdesk_t "lancer depuis une session ouverte (pas su ni sudo -i)" "run from a logged-in session (not su or sudo -i)")"
    fi
    # Sans systemd : ce que demandent les groupes de HyprPerf. Jamais bloquant.
    if [ ! -d /run/systemd/system ]; then
        if [ ! -f /sys/fs/cgroup/cgroup.controllers ]; then
            hd_warn "$(hyprdesk_t "cgroups v2 absents de /sys/fs/cgroup : groupes de KPerf inactifs (OpenRC : rc_cgroup_mode=\"unified\" dans /etc/rc.conf)" "cgroups v2 not found on /sys/fs/cgroup: KPerf groups inactive (OpenRC: rc_cgroup_mode=\"unified\" in /etc/rc.conf)")"
        elif [ ! -d /run/systemd/sessions ]; then
            hd_warn "$(hyprdesk_t "elogind ne tourne pas : ni veille ni groupes de KPerf" "elogind is not running: no sleep and no KPerf groups")"
        else
            hd_ok "$(hyprdesk_t "sans systemd : elogind et cgroups v2 présents" "without systemd: elogind and cgroups v2 found")"
        fi
    fi
    local compositeur
    compositeur="$(hyprdesk_compositeur)"
    v="$(hyprdesk_hyprland_installed || true)"
    # Comment avoir Kinesis : l'option, si cette installation peut le donner.
    local kinesis="./scripts/install_nightly_build.sh --compositor kinesis"
    if declare -F plan_kinesis_possible >/dev/null && plan_kinesis_possible; then kinesis="--compositor kinesis"; fi
    if [ "$compositeur" = kinesis ]; then
        hd_ok "$(hyprdesk_t "compositeur : Kinesis, installé avec le bureau (Hyprland n'est pas demandé)" "compositor: Kinesis, installed with the desktop (Hyprland is not needed)")"
        if declare -F kinesis_publie >/dev/null; then _pf_kinesis; fi
    elif [ -z "$v" ]; then
        _pf_ko "$(hyprdesk_t "Hyprland absent" "Hyprland not installed")" \
            "$(hyprdesk_t "installer Hyprland $hmin ou plus (paquet hyprland), puis relancer ; ou choisir Kinesis, qui vient avec le bureau : $kinesis" "install Hyprland $hmin or newer (hyprland package), then run again; or choose Kinesis, which comes with the desktop: $kinesis")" hypr
    elif ! hyprdesk_version_ge "$v" "$hmin"; then
        _pf_ko "$(hyprdesk_t "Hyprland $v installé : $hmin ou plus requis" "Hyprland $v installed: $hmin or newer required")" \
            "$(hyprdesk_t "mettre à jour (Arch : sudo pacman -Syu), se reconnecter, relancer l'installation" "update it (Arch: sudo pacman -Syu), log out and back in, run the install again")" hypr
    else
        hd_ok "Hyprland $v $(hyprdesk_t "installé" "installed") (≥ $hmin)"
    fi
    run="$(hyprdesk_hyprland_running || true)"
    if [ "$compositeur" = kinesis ] && hyprdesk_session_kinesis; then
        hd_ok "$(hyprdesk_t "session Kinesis" "Kinesis session")"
    elif [ "$compositeur" = kinesis ]; then
        hd_warn "$(hyprdesk_t "hors d'une session Kinesis : le bureau s'ouvrira à la prochaine connexion, session « kinesis_desktop »" "outside a Kinesis session: the desktop opens at next login, “kinesis_desktop” session")"
    elif [ -z "$run" ]; then
        hd_warn "$(hyprdesk_t "hors d'une session Hyprland : Kinesis démarrera à la prochaine connexion" "outside a Hyprland session: Kinesis starts at next login")"
    elif ! hyprdesk_version_ge "$run" "$hmin"; then
        _pf_ko "$(hyprdesk_t "session en Hyprland $run : $hmin ou plus requis" "session runs Hyprland $run: $hmin or newer required")" \
            "$(hyprdesk_t "se reconnecter pour passer à la version installée, puis relancer" "log out and back in to run the installed version, then run again")" hypr
    else
        hd_ok "$(hyprdesk_t "session Hyprland" "Hyprland session") $run"
    fi
    if [ "${HYPRDESK_NO_DEPS:-0}" != 1 ]; then
        if [ -z "$(hyprdesk_pm)" ]; then
            _pf_ko "$(hyprdesk_t "gestionnaire de paquets non reconnu (pacman, apt, dnf, zypper)" "unknown package manager (pacman, apt, dnf, zypper)")" \
                "$(hyprdesk_t "installer les prérequis à la main, puis relancer avec --no-deps" "install the prerequisites by hand, then run with --no-deps")"
        else
            hd_ok "$(hyprdesk_t "gestionnaire de paquets :" "package manager:") $(hyprdesk_pm)"
        fi
    fi
    free="$(df -Pk "${HYPRDESK_ROOT:-.}" 2>/dev/null | awk 'NR == 2 {print int($4 / 1048576)}')"
    local need="${HYPRDESK_DISK_MIN:-4}"
    if [ -n "$free" ] && [ "$free" -lt "$need" ]; then
        _pf_ko "$(hyprdesk_t "espace libre : $free Gio ($need Gio requis pour la compilation)" "free space: $free GiB ($need GiB needed to build)")" \
            "$(hyprdesk_t "libérer de la place (cargo clean dans d'anciens projets, cache des paquets…)" "free some space (cargo clean in old projects, package cache…)")"
    else
        hd_ok "$(hyprdesk_t "espace libre :" "free space:") ${free:-?} $(hyprdesk_t "Gio" "GiB")"
    fi
    if command -v curl >/dev/null 2>&1; then
        if curl -sfSo /dev/null --max-time 8 https://index.crates.io/config.json 2>/dev/null \
            && curl -sfSo /dev/null --max-time 8 https://github.com 2>/dev/null; then
            hd_ok "$(hyprdesk_t "réseau (crates.io, GitHub)" "network (crates.io, GitHub)")"
        else
            _pf_ko "$(hyprdesk_t "crates.io ou GitHub injoignable" "crates.io or GitHub unreachable")" \
                "$(hyprdesk_t "la compilation télécharge ses dépendances : vérifier la connexion" "the build downloads its dependencies: check the connection")"
        fi
    else
        hd_warn "$(hyprdesk_t "curl absent : réseau non vérifié (curl sera installé avec les prérequis)" "no curl: network not checked (curl is installed with the prerequisites)")"
    fi
    hyprdesk_deps_report
    unset -f _pf_ko _pf_kinesis
    if [ "$fails" -gt 0 ]; then
        hd_panel "$C_RED" \
            "$C_RED$C_BOLD$I_KO $(hyprdesk_t "Installation arrêtée avant toute modification" "Install stopped before changing anything")$C_RESET" \
            "$(hyprdesk_t "$fails critère(s) non rempli(s) : suivez les ➜ ci-dessus, puis relancez" "$fails check(s) failed: follow the ➜ above, then run again")" \
            "$C_BOLD./scripts/install.sh$C_RESET"
        [ "$only_hypr" = 1 ] && return 3
        return 1
    fi
    return 0
}

# Prérequis absents, un par ligne : paquets système, puis Rust si elle manque ou
# date. Lecture seule. Hyprland a son propre contrôle (hyprdesk_preflight).
hyprdesk_prereqs_missing() {
    local pm="${1-$(hyprdesk_pm)}" min now
    # shellcheck disable=SC2046
    [ -z "$pm" ] || hyprdesk_missing "$pm" $(hyprdesk_packages "$pm")
    min="$(hyprdesk_rust_min)" now="$(hyprdesk_rust_now)"
    { [ -n "$now" ] && hyprdesk_version_ge "$now" "$min"; } || echo "Rust ≥ $min"
}

# Ce qui manque, dit dès les contrôles préalables, avant toute question et toute
# modification : les prérequis, puis les facultatives. Jamais bloquant :
# hyprdesk_deps et l'étape « Dépendances facultatives » les installent.
hyprdesk_deps_report() {
    local pm liste
    pm="$(hyprdesk_pm)"
    if [ "${HYPRDESK_NO_DEPS:-0}" = 1 ]; then
        hd_warn "$(hyprdesk_t "prérequis non vérifiés (--no-deps)" "prerequisites not checked (--no-deps)")"
    elif [ -n "$pm" ]; then
        liste="$(hyprdesk_prereqs_missing "$pm" | paste -sd, - | sed 's/,/, /g')"
        if [ -z "$liste" ]; then
            hd_ok "$(hyprdesk_t "prérequis : tous présents" "prerequisites: all present")"
        else
            hd_info "$(hyprdesk_t "prérequis à installer :" "prerequisites to install:") $liste"
        fi
    fi
    liste="$(hyprdesk_optdeps_missing "$pm" | cut -f1 | paste -sd, - | sed 's/,/, /g')"
    if [ -z "$liste" ]; then
        hd_ok "$(hyprdesk_t "dépendances facultatives : toutes présentes" "optional dependencies: all present")"
    else
        hd_info "$(hyprdesk_t "dépendances facultatives absentes :" "missing optional dependencies:") $liste"
    fi
}

# rustup-init de l'architecture, téléchargé avec son empreinte publiée
# (static.rust-lang.org, HTTPS imposé), vérifié, puis lancé : pas de
# « curl | sh » d'un script qu'on n'a pas contrôlé.
hyprdesk_rustup_init() {
    local triple tmp url
    case "$(uname -m)" in
        x86_64) triple=x86_64-unknown-linux-gnu ;;
        aarch64) triple=aarch64-unknown-linux-gnu ;;
        *) echo "architecture non prise en charge : $(uname -m)" >&2; return 1 ;;
    esac
    url="https://static.rust-lang.org/rustup/dist/$triple/rustup-init"
    tmp="$(mktemp -d)"
    if ! curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/rustup-init" "$url" \
        || ! curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/rustup-init.sha256" "$url.sha256"; then
        rm -rf "$tmp"; return 1
    fi
    if [ "$(awk '{print $1}' "$tmp/rustup-init.sha256")" != "$(sha256sum "$tmp/rustup-init" | awk '{print $1}')" ]; then
        echo "rustup-init : empreinte différente de celle publiée, non lancé" >&2
        rm -rf "$tmp"; return 1
    fi
    chmod +x "$tmp/rustup-init"
    local rc=0
    RUSTUP_INIT_SKIP_PATH_CHECK=yes "$tmp/rustup-init" -y -q --profile minimal --default-toolchain stable --no-modify-path || rc=$?
    rm -rf "$tmp"
    return "$rc"
}

hyprdesk_deps() {
    local dry=0
    [ "${1:-}" = "--dry-run" ] && dry=1
    local hyp="Hyprland ${HYPRDESK_HYPRLAND_MIN:-0.57}+, "
    local HYPRDESK_DEPS_NO_HYPRLAND="${HYPRDESK_DEPS_NO_HYPRLAND:-0}"
    # Sur Kinesis, Hyprland n'est ni demandé ni installé (QUO-17).
    [ "$(hyprdesk_compositeur)" = kinesis ] && HYPRDESK_DEPS_NO_HYPRLAND=1
    [ "$HYPRDESK_DEPS_NO_HYPRLAND" = 1 ] && hyp=""
    hd_step "📦" "Prérequis de construction" "Build prerequisites" \
        "Paquets système, ${hyp}Rust récente : seul ce qui manque est installé." \
        "System packages, ${hyp}recent Rust: only what is missing gets installed."
    HD_HINT="$(hyprdesk_t "un prérequis n'a pas pu s'installer : vérifiez la connexion et le gestionnaire de paquets, ou installez-le à la main puis relancez avec --no-deps" \
                         "a prerequisite could not be installed: check the connection and the package manager, or install it by hand and run again with --no-deps")"
    if [ "${HYPRDESK_NO_DEPS:-0}" = 1 ]; then
        hd_warn "$(hyprdesk_t "non vérifiés (--no-deps) : la compilation dira s'il manque quelque chose" "not checked (--no-deps): the build will tell if something is missing")"
        return 0
    fi

    # -- Paquets système ------------------------------------------------------
    local pm missing
    pm="$(hyprdesk_pm)"
    if [ -z "$pm" ]; then
        hd_warn "$(hyprdesk_t "gestionnaire de paquets non reconnu (pacman, apt, dnf, zypper)" "unknown package manager (pacman, apt, dnf, zypper)")"
        hd_hint "$(hyprdesk_t "il faut un compilateur C, pkg-config, PAM (développement), Wayland, xkbcommon, Vulkan, EGL, fontconfig et xdg-utils" \
                             "needed: a C compiler, pkg-config, PAM (development), Wayland, xkbcommon, Vulkan, EGL, fontconfig and xdg-utils")"
    else
        # shellcheck disable=SC2046
        missing="$(hyprdesk_missing "$pm" $(hyprdesk_packages "$pm") | tr '\n' ' ' | sed 's/ *$//')"
        if [ -z "$missing" ]; then
            hd_ok "$(hyprdesk_t "paquets système présents" "system packages present") ($pm)"
        elif [ "$dry" = 1 ]; then
            hd_info "$(hyprdesk_t "à installer ($pm) :" "to install ($pm):") $missing"
        else
            hd_info "$(hyprdesk_t "manquants :" "missing:") $C_BOLD$missing$C_RESET"
            hd_sudo_ready "$(hyprdesk_t "installer les paquets" "install the packages")" || return 1
            # shellcheck disable=SC2086
            hd_run "$(hyprdesk_t "installation des paquets" "installing packages") ($pm)" hyprdesk_install_packages "$pm" $missing || {
                hd_hint "$(hyprdesk_t "à la main :" "by hand:") $(hyprdesk_install_hint "$pm") $missing"
                return 1
            }
        fi
    fi

    # -- Hyprland -------------------------------------------------------------------
    # 0.57 au moins (API Lua) : en 0.56, hyprdesk le ferait planter en posant ses
    # raccourcis. Mis à jour par la distribution ; la session en cours garde
    # l'ancien jusqu'à la reconnexion. Un composant autonome qui ne demande
    # pas le démon (packaging/composant.sh) saute ce contrôle :
    # HYPRDESK_DEPS_NO_HYPRLAND=1.
    local hmin="${HYPRDESK_HYPRLAND_MIN:-0.57}" hnow=""
    hnow="$(hyprdesk_hyprland_installed || true)"
    if [ "${HYPRDESK_DEPS_NO_HYPRLAND:-0}" = 1 ]; then
        :
    elif [ -n "$hnow" ] && hyprdesk_version_ge "$hnow" "$hmin"; then
        hd_ok "Hyprland $hnow (≥ $hmin)"
    elif [ -n "$pm" ]; then
        hd_warn "$(hyprdesk_t "Hyprland ${hnow:-absent} : $hmin ou plus est requis" "Hyprland ${hnow:-missing}: $hmin or newer is required")"
        if [ "$dry" = 1 ]; then
            case "$pm" in
                pacman) hd_info "$(hyprdesk_t "mettrait le système à jour (pacman -Syu hyprland : Arch n'accepte pas de mise à jour partielle)" "would update the system (pacman -Syu hyprland: Arch does not support partial upgrades)")" ;;
                *) hd_info "$(hyprdesk_t "mettrait hyprland à jour ($pm)" "would update hyprland ($pm)")" ;;
            esac
        else
            hd_sudo_ready "$(hyprdesk_t "mettre Hyprland à jour" "update Hyprland")" || return 1
            hd_run "$(hyprdesk_t "mise à jour de Hyprland" "updating Hyprland") ($pm)" hyprdesk_upgrade_hyprland "$pm" || true
            hnow="$(hyprdesk_hyprland_installed || true)"
            if [ -n "$hnow" ] && hyprdesk_version_ge "$hnow" "$hmin"; then
                hd_ok "$(hyprdesk_t "Hyprland $hnow installé" "Hyprland $hnow installed")"
                hd_hint "$(hyprdesk_t "reconnectez-vous ensuite pour l'utiliser" "log out and back in afterwards to use it")"
            else
                hd_ko "$(hyprdesk_t "Hyprland ${hnow:-absent} : la distribution ne fournit pas encore $hmin" "Hyprland ${hnow:-missing}: the distribution does not ship $hmin yet")"
                hd_hint "$(hyprdesk_t "Kinesis refusera de démarrer tant que Hyprland n'est pas en $hmin" "Kinesis will refuse to start until Hyprland is $hmin")"
            fi
        fi
    fi

    # -- Rust ---------------------------------------------------------------------
    local min now
    min="$(hyprdesk_rust_min)"
    now="$(hyprdesk_rust_now)"
    if [ -n "$now" ] && hyprdesk_version_ge "$now" "$min"; then
        hd_ok "Rust $now (≥ $min)"
        return 0
    fi
    hd_warn "$(hyprdesk_t "Rust ${now:-absente} : $min ou plus est requise" "Rust ${now:-missing}: $min or newer is required")"
    if [ "$dry" = 1 ]; then
        if command -v rustup >/dev/null 2>&1; then
            hd_info "$(hyprdesk_t "rustup : installerait la toolchain stable et l'utiliserait" "rustup: would install and use the stable toolchain")"
        else
            hd_info "$(hyprdesk_t "installerait rustup dans ~/.cargo (sans sudo), toolchain stable" "would install rustup in ~/.cargo (no sudo), stable toolchain")"
        fi
        return 0
    fi
    if ! command -v rustup >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/rustup" ]; then
        export PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! command -v rustup >/dev/null 2>&1; then
        # rustup de la distribution (paquet signé) quand il ne heurte pas une
        # Rust déjà installée par elle ; sinon rustup-init, vérifié par son
        # empreinte publiée avant d'être lancé (MLG-151), dans ~/.cargo, sans
        # sudo, à côté de la Rust de la distribution, sans la retirer.
        local pm
        pm="$(hyprdesk_pm)"
        if ! command -v rustc >/dev/null 2>&1 && [ -n "$pm" ] && hyprdesk_pkg_available "$pm" rustup \
            && hd_sudo_ready "$(hyprdesk_t "installer rustup (paquet de la distribution)" "install rustup (distribution package)")" \
            && hd_run "$(hyprdesk_t "rustup, paquet de la distribution" "rustup, distribution package")" hyprdesk_install_packages "$pm" rustup; then
            hd_run "$(hyprdesk_t "Rust stable par rustup" "Rust stable through rustup")" \
                rustup -q toolchain install stable --profile minimal || return 1
        else
            hd_run "$(hyprdesk_t "installation de rustup dans ~/.cargo (sans sudo), empreinte vérifiée" "installing rustup in ~/.cargo (no sudo), checksum verified")" \
                hyprdesk_rustup_init || {
                hd_hint "$(hyprdesk_t "voir https://rustup.rs, puis relancer" "see https://rustup.rs, then run again")"
                return 1
            }
            export PATH="$HOME/.cargo/bin:$PATH"
        fi
    else
        hd_run "$(hyprdesk_t "Rust stable par rustup" "Rust stable through rustup")" \
            rustup -q toolchain install stable --profile minimal || return 1
    fi
    # Cette construction utilise la stable de rustup, même si la toolchain par
    # défaut, ou la Rust de la distribution (/usr/bin), reste plus ancienne.
    PATH="$(dirname "$(command -v rustup)"):$PATH"
    export PATH
    export RUSTUP_TOOLCHAIN=stable
    now="$(hyprdesk_rust_now)"
    if [ -z "$now" ] || ! hyprdesk_version_ge "$now" "$min"; then
        hd_ko "$(hyprdesk_t "Rust ${now:-absente} après installation, $min requise" "Rust ${now:-missing} after installing, $min required")"
        return 1
    fi
    hd_ok "$(hyprdesk_t "Rust $now (stable de rustup)" "Rust $now (rustup stable)")"
    case ":$PATH:" in
        *":$HOME/.cargo/bin:"*) ;;
        *) hd_note "$(hyprdesk_t "(ajoutez ~/.cargo/bin à votre PATH pour les prochaines constructions)" "(add ~/.cargo/bin to your PATH for future builds)")" ;;
    esac
}

# Nom du paquet sur cette distribution, depuis son nom Arch : la colonne du
# gestionnaire dans packaging/dependances.tsv (a|b : le premier des dépôts ;
# la ligne du même nom d'abord), sinon le même nom (vide : pas d'équivalent).
hyprdesk_pkg_name() { # <gestionnaire> <paquet Arch>
    local pm="$1" p="$2" col spec="" line
    local -a c=()
    col="$(hyprdesk_deps_column "$pm")"
    # La ligne du même nom d'abord (mpv : le lecteur, pas libmpv).
    while IFS= read -r line; do
        IFS=$'\t' read -r -a c <<< "$line"
        [[ "${c[3]:-}" == "$p" ]] || continue
        [[ -z "$spec" || "${c[0]}" == "$p" ]] && spec="${c[$((col - 1))]:-}"
        [[ "${c[0]}" == "$p" ]] && break
    done < <(hyprdesk_deps_rows)
    case "$spec" in
        "") echo "$p" ;;
        -) echo "" ;;
        *"|"*) hyprdesk_pkg_pick "$pm" "$spec" ;;
        *) echo "$spec" ;;
    esac
}

# Vrai si le paquet est dans les dépôts configurés (installable sans AUR, PPA…).
hyprdesk_pkg_available() { # <gestionnaire> <paquet>
    [ -n "$2" ] || return 1
    case "$1" in
        pacman) pacman -Si -- "$2" >/dev/null 2>&1 ;;
        apt-get) grep -q 'Candidate: [^(]' < <(apt-cache policy -- "$2" 2>/dev/null) ;;
        dnf) dnf -q list --available -- "$2" >/dev/null 2>&1 ;;
        zypper) grep -q '^Name' < <(zypper -q info -- "$2" 2>/dev/null) ;;
        *) return 1 ;;
    esac
}

# Assistant AUR présent (Arch) : yay ou paru, sinon rien.
hyprdesk_aur_helper() {
    local h
    for h in paru yay; do command -v "$h" >/dev/null 2>&1 && { echo "$h"; return; }; done
}

# Commande d'installation à proposer à la main, selon le gestionnaire.
hyprdesk_install_hint() {
    case "${1:-$(hyprdesk_pm)}" in
        pacman) echo "sudo pacman -S --needed" ;;
        apt-get) echo "sudo apt install" ;;
        dnf) echo "sudo dnf install" ;;
        zypper) echo "sudo zypper install" ;;
        *) echo "sudo <gestionnaire> install" ;;
    esac
}

# Lancé directement (et non sourcé) : vérifie et installe.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    set -euo pipefail
    HYPRDESK_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
    hyprdesk_deps "${1:-}"
fi
