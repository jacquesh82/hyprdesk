#!/usr/bin/env bash
# shellcheck disable=SC2034,SC1111
# (SC2034 : variables lues par les scripts qui sourcent celui-ci, install.sh
#  notamment, à travers ui.sh et hyprdesk_deps ; SC1111 : “ ” typographiques
#  des traductions anglaises, pas des guillemets bash.)
# Prérequis de construction de hyprdesk : installe ce qui manque au lieu de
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
                dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed" || echo "$p"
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
    for f in /usr/bin/hyprdesk /usr/local/bin/hyprdesk; do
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
    greeter="$(dirname -- "$1")/hyprdesk-greeter"
    [[ ! -x "$greeter" ]] \
        || hyprdesk_root install -o root -g root -m0755 "$greeter" /usr/local/bin/hyprdesk-greeter
}

# Binaires dédiés installés à côté de hyprdesk : écran de verrouillage,
# écran de connexion, agent polkit, backend de portail (MLG-384), moteur de
# thème (chacun ne lie que son code ; MLG-230 pour le moteur).
# shellcheck disable=SC2034 # lue par les scripts qui sourcent celui-ci
HYPRDESK_COMPANIONS=(hyprdesk-lock hyprdesk-greeter hyprdesk-polkit hyprdesk-portal hyprdesk-theme-engine)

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

hyprdesk_install_packages() {
    local pm="$1"; shift
    # Notés dans l'état d'origine : uninstall.sh --restore propose de les retirer.
    if command -v origine_note_pkgs >/dev/null 2>&1; then origine_note_pkgs "$@"; fi
    case "$pm" in
        pacman) hyprdesk_root pacman -S --needed --noconfirm "$@" ;;
        apt-get) hyprdesk_root apt-get update -qq && hyprdesk_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "$@" >/dev/null ;;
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

# Installe ou met à jour Hyprland par la distribution (Arch : mise à jour
# complète, pacman n'acceptant pas de mise à jour partielle).
hyprdesk_upgrade_hyprland() {
    case "${1:-$(hyprdesk_pm)}" in
        pacman) hyprdesk_root pacman -Syu --needed --noconfirm hyprland ;;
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
            "$(hyprdesk_t "hyprdesk se construit pour x86_64 et aarch64" "hyprdesk builds for x86_64 and aarch64")" ;;
    esac
    if systemctl --user show-environment >/dev/null 2>&1; then
        hd_ok "$(hyprdesk_t "systemd utilisateur" "systemd user manager")"
    else
        _pf_ko "$(hyprdesk_t "systemd utilisateur injoignable" "systemd user manager unreachable")" \
            "$(hyprdesk_t "lancer depuis une session ouverte (pas su ni sudo -i)" "run from a logged-in session (not su or sudo -i)")"
    fi
    v="$(hyprdesk_hyprland_installed || true)"
    if [ -z "$v" ]; then
        _pf_ko "$(hyprdesk_t "Hyprland absent" "Hyprland not installed")" \
            "$(hyprdesk_t "installer Hyprland $hmin ou plus (paquet hyprland), puis relancer" "install Hyprland $hmin or newer (hyprland package), then run again")" hypr
    elif ! hyprdesk_version_ge "$v" "$hmin"; then
        _pf_ko "$(hyprdesk_t "Hyprland $v installé : $hmin ou plus requis" "Hyprland $v installed: $hmin or newer required")" \
            "$(hyprdesk_t "mettre à jour (Arch : sudo pacman -Syu), se reconnecter, relancer l'installation" "update it (Arch: sudo pacman -Syu), log out and back in, run the install again")" hypr
    else
        hd_ok "Hyprland $v $(hyprdesk_t "installé" "installed") (≥ $hmin)"
    fi
    run="$(hyprdesk_hyprland_running || true)"
    if [ -z "$run" ]; then
        hd_warn "$(hyprdesk_t "hors d'une session Hyprland : hyprdesk démarrera à la prochaine connexion" "outside a Hyprland session: hyprdesk starts at next login")"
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
    unset -f _pf_ko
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
    hd_step "📦" "Prérequis de construction" "Build prerequisites" \
        "Paquets système, Hyprland ${HYPRDESK_HYPRLAND_MIN:-0.57}+, Rust récente : seul ce qui manque est installé." \
        "System packages, Hyprland ${HYPRDESK_HYPRLAND_MIN:-0.57}+, recent Rust: only what is missing gets installed."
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
    # l'ancien jusqu'à la reconnexion.
    local hmin="${HYPRDESK_HYPRLAND_MIN:-0.57}" hnow=""
    hnow="$(hyprdesk_hyprland_installed || true)"
    if [ -n "$hnow" ] && hyprdesk_version_ge "$hnow" "$hmin"; then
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
                hd_hint "$(hyprdesk_t "hyprdesk refusera de démarrer tant que Hyprland n'est pas en $hmin" "hyprdesk will refuse to start until Hyprland is $hmin")"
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

# Nom du paquet sur cette distribution, depuis le nom Arch de `hyprdesk doctor`
# (vide : pas d'équivalent).
hyprdesk_pkg_name() { # <gestionnaire> <paquet Arch>
    local p="$2"
    case "$1" in
        apt-get)
            case "$p" in
                libsecret) p=libsecret-tools ;; networkmanager) p=network-manager ;;
                bluez-utils) p=bluez ;; pacman-contrib) p="" ;; libnotify) p=libnotify-bin ;;
                glib2) p=libglib2.0-bin ;; polkit) p=polkitd ;; hyprland) p=hyprland ;;
                poppler) p=poppler-utils ;; tesseract) p=tesseract-ocr ;; xorg-xrdb) p=x11-xserver-utils ;;
                tesseract-data-fra) p=tesseract-ocr-fra ;; tesseract-data-eng) p=tesseract-ocr-eng ;;
            esac ;;
        dnf)
            case "$p" in
                networkmanager) p=NetworkManager ;; bluez-utils) p=bluez ;; pacman-contrib) p="" ;;
                libnotify) p=libnotify ;; glib2) p=glib2 ;;
                poppler) p=poppler-utils ;; xorg-xrdb) p=xrdb ;;
                tesseract-data-fra) p=tesseract-langpack-fra ;; tesseract-data-eng) p=tesseract-langpack-eng ;;
            esac ;;
        zypper)
            case "$p" in
                networkmanager) p=NetworkManager ;; bluez-utils) p=bluez ;; pacman-contrib) p="" ;;
                libsecret) p=libsecret-tools ;; libnotify) p=libnotify-tools ;; glib2) p=glib2-tools ;;
                poppler) p=poppler-tools ;; tesseract) p=tesseract-ocr ;; xorg-xrdb) p=xrdb ;;
                tesseract-data-fra) p=tesseract-ocr-traineddata-french ;;
                tesseract-data-eng) p=tesseract-ocr-traineddata-english ;;
            esac ;;
    esac
    echo "$p"
}

# Vrai si le paquet est dans les dépôts configurés (installable sans AUR, PPA…).
hyprdesk_pkg_available() { # <gestionnaire> <paquet>
    [ -n "$2" ] || return 1
    case "$1" in
        pacman) pacman -Si -- "$2" >/dev/null 2>&1 ;;
        apt-get) apt-cache policy -- "$2" 2>/dev/null | grep -q 'Candidate: [^(]' ;;
        dnf) dnf -q list --available -- "$2" >/dev/null 2>&1 ;;
        zypper) zypper -q info -- "$2" 2>/dev/null | grep -q '^Name' ;;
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
