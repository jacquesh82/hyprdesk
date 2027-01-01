#!/usr/bin/env bash
# shellcheck disable=SC2034,SC1111,SC2153
# (SC2034 : variables lues par ui.sh et deps.sh sourcés (HYPRDESK_ROOT,
#  HD_HINT, MYMFA_NEW…), shellcheck ne voit pas les scripts entre eux ;
#  SC2153 : LYRA_REF et MYMFA_REF viennent de versions.sh sourcé ;
#  SC1111 : “ ” typographiques des traductions anglaises.)
# Installation de Kinesis sur la machine locale.
#
#   ./scripts/install.sh               au terminal : l'assistant (mode, langue,
#                                      clavier, options, récapitulatif), puis
#                                      l'installation avec les choix faits. Sous
#                                      Wayland, l'assistant iced de Kinesis ; à
#                                      la première installation, le paquet de la
#                                      release est d'abord téléchargé et vérifié
#                                      pour l'ouvrir (rien n'est installé avant
#                                      vos choix). Sinon, ou avec --no-gui, au
#                                      terminal, la raison dite
#   ./scripts/install.sh [options]     installation directe, sans assistant (aussi
#                                      sans terminal : scripts, conteneurs)
#
# Kinesis est installé depuis la release de la version de ce dépôt
# (Cargo.toml, pas « la dernière » : scripts relus et paquet vont ensemble) :
# le paquet précompilé (deb, rpm ou pkg.tar.zst selon le gestionnaire de
# paquets) est téléchargé depuis GitHub, vérifié AVANT toute élévation —
# empreinte de SHA256SUMS, et signature cosign de SHA256SUMS quand cosign
# est installé (HYPRDESK_REQUIRE_SIGNATURE=1 l'exige) — puis installé
# (/usr/bin/hyprdesk). Pour compiler le dépôt en l'état (dernier commit, ou
# l'arbre de travail modifié — hors release) : ./scripts/install_nightly_build.sh,
# ou --from-source ici (binaire dans ~/.local/bin).
#
# Deux compositeurs (MLG-823), au choix (--compositor) :
#   kinesis   par défaut : le paquet kinesis_desktop, qui apporte le
#             compositeur Kinesis et le bureau. Rien d'autre n'est demandé ;
#             Hyprland, s'il est là, reste avec sa session. En compilation, les
#             sources de Kinesis sont prises au commit de scripts/versions.sh ;
#   hyprland  le paquet hyprdesk, sur votre Hyprland : 0.57 ou plus, installé
#             avant (contrôle préalable, bloquant).
# Un bureau déjà installé garde le sien quand l'installation est relancée.
#
# Rien n'est lancé en root depuis ~/.local/bin, que tout programme de
# l'utilisateur peut remplacer (MLG-152) : les étapes root visent
# /usr/bin/hyprdesk (paquet) ou, en compilation, la copie installée en root
# dans /usr/local/bin.
#
# Deux modes (MLG-423), retenus dans la configuration (install_mode) et
# changeables en relançant l'installation : « installation complète » (full :
# écran de connexion Kinesis par greetd, sessions déclarées dans
# wayland-sessions), le défaut avec le compositeur Kinesis ; ou « dans la
# session courante » (session, ou hyprland, son ancien nom : votre session et
# votre gestionnaire de connexion restent), le défaut sur Hyprland. Sur
# Hyprland, le bureau démarre par hyprland.lua dans les deux cas. Il tient
# dialogue de fichiers, applications par défaut et
# portails. LYRA et myMFA ne s'installent que demandés (cochés dans
# l'assistant, ou --lyra, --mymfa) ; déjà présents, ils sont gardés et suivis.
# Choix et étapes : scripts/install-plan.sh, source unique des interfaces.
# Désinstallation : ./scripts/uninstall.sh.
#
#   --compositor kinesis|hyprland
#                            le compositeur (sans : celui du bureau déjà
#                            installé, sinon kinesis ; hyprland demande
#                            Hyprland 0.57 ou plus)
#   --mode full|session      installation complète, ou dans la session courante
#                            (sans : le mode retenu, sinon full si l'écran de
#                            connexion de Kinesis est déjà là ; sinon, première
#                            installation : full avec Kinesis si greetd est
#                            possible ici, session sur Hyprland). « hyprland »,
#                            l'ancien nom de « session », marche encore
#   --defaults               choix par défaut, sans assistant
#   --no-gui                 assistant au terminal même sous Wayland
#   --plan                   imprime les choix et les étapes (format de
#                            scripts/install-plan.sh) sans rien modifier
#   --lang fr|en|auto        langue de Kinesis et de ces messages (sans : la langue
#                            de Kinesis ne change pas, messages dans celle du système)
#   --keyboard L[:V[:O]]     clavier de la session (inputs.lua), ex. fr:azerty
#   --system-keyboard        le même clavier pour le système (localectl : GDM, TTY…)
#   --no-deps                ne pas installer les prérequis manquants
#   --no-autostart           ne pas ajouter le démarrage à la connexion
#   --no-lock-key            ne pas poser SUPER + L -> hyprdesk lock
#   --remove-hyprpaper       retirer hyprpaper de l'autostart (Kinesis dessine le fond)
#   --keep-polkit-agent      garder l'agent polkit déjà lancé (polkit-kde…) ; sinon
#                            celui de Kinesis prend sa place (MLG-703)
#   --greeter                comme --mode full
#   --no-greeter             l'écran de connexion n'est pas touché cette fois,
#                            quel que soit le mode (update.sh)
#   --optional-deps ask|all|none
#                            dépendances facultatives absentes (veille, captures,
#                            écran de connexion…) : proposées à l'étape dédiée
#                            (ask, par défaut au terminal), toutes installées, ou non
#   --widget-deps | --no-widget-deps  programmes des widgets Réseau, Bluetooth et
#                            énergie (NetworkManager, bluez, power-profiles-daemon,
#                            brightnessctl) : installés et leurs services démarrés
#                            (coché dans l'assistant), ou laissés de côté ; sans
#                            l'un ni l'autre : avec les dépendances facultatives
#   --<application> | --no-<application>  installer une application autonome, ou
#                            non : hyprfiles, hyprterm, hyprperf, hyprstore, hyprnote,
#                            hyprcalc, hyprdisk (installées par défaut, cochées dans
#                            l'assistant ; non : une copie déjà là reste)
#   --no-apps                aucune application : le bureau seul
#   --lyra | --no-lyra       installer LYRA, l'assistante IA, ou non (sans l'un ni
#                            l'autre : gardée si déjà là). KChat, sa fenêtre, est compilé
#                            depuis kapps/kchat ; son serveur d'outils depuis
#                            mindlog.hyprland_tools, à la release de
#                            scripts/versions.sh (dépôt, tag ou branche, dossier :
#                            HYPRDESK_LYRA_REPO, _REF, _SRC)
#   --mymfa | --no-mymfa     installer myMFA, le trousseau (mots de passe, codes 2FA),
#                            ou non (sans l'un ni l'autre : gardé si déjà là ; dépôt
#                            public, à la release de scripts/versions.sh :
#                            HYPRDESK_MYMFA_REPO, _REF, _SRC)
#   --fingerprint | --no-fingerprint  lecteur d'empreintes détecté : installer
#                            fprintd, déverrouiller au doigt, proposer d'enregistrer
#                            un doigt (par défaut quand un lecteur est là), ou non
#   --no-hyprbars            ne pas installer Hyprbars, les barres de titre du plein
#                            bureau (plugin Hyprland compilé par hyprpm ; installé
#                            par défaut, refait par update.sh quand Hyprland change)
#   --from-source            compile Kinesis depuis ce dépôt (dernier commit ou
#                            arbre de travail) au lieu d'installer la release ;
#                            c'est ce que fait scripts/install_nightly_build.sh
#   --verbose                sortie complète des commandes (sinon : journal)
#
# Étapes numérotées : contrôles préalables (arrêt avant toute modification si un
# critère de base manque : root, architecture, systemd utilisateur, Hyprland 0.57+,
# gestionnaire de paquets, espace disque, réseau), prérequis (scripts/deps.sh),
# compilation, police, binaire dans ~/.local/bin, configuration, langue,
# clavier, dépendances facultatives, service systemd utilisateur, démarrage à
# la connexion (hyprland.lua, sans dépendre de graphical-session.target),
# SUPER + L, hyprpaper, écran de connexion ; puis un bilan vérifié point par
# point et la liste de ce qu'il reste à faire (code de sortie non nul si
# l'essentiel manque). Sorties complètes : ~/.local/state/hyprdesk/install-*.log.
# Chaque modification de hyprland.lua est précédée d'une copie de sauvegarde.
# Couleurs : HYPRDESK_COLOR=0|1, NO_COLOR ; icônes ASCII : HYPRDESK_ASCII=1.
set -Eeuo pipefail
cd "$(dirname "$0")/.."

LANG_CHOICE=""
KEYBOARD=""
SYSTEM_KEYBOARD=0
AUTOSTART=1
LOCK_KEY=1
REMOVE_HYPRPAPER=0
POLKIT_TAKE=1
GREETER=""
MODE=""
MODE_FROM=""
COMPOSITEUR=""
COMPOSITEUR_FROM=""
PLAN_ONLY=0
NO_GUI=0
REMOVE_HYPRPAPER_SET=0
GREETER_KEEP=0
OPT_DEPS=""
WIDGET_DEPS=""
declare -A APP_WANT=()
LYRA=auto
MYMFA=auto
HYPRBARS=1
FINGERPRINT=auto
ARGC=$#
ORIG_ARGS=("$@")
while [ $# -gt 0 ]; do
    case "$1" in
        --defaults) ;;
        --lang) LANG_CHOICE="${2:?--lang fr|en|auto}"; shift ;;
        --keyboard) KEYBOARD="${2:?--keyboard disposition[:variante[:options]]}"; shift ;;
        --system-keyboard) SYSTEM_KEYBOARD=1 ;;
        --no-deps) export HYPRDESK_NO_DEPS=1 ;;
        # Compiler le dépôt (install_nightly_build.sh) n'est pas une réponse
        # de l'assistant : il s'ouvre quand même, et l'installation qu'il
        # relance compile aussi (FROM_SOURCE exporté, hérité par
        # wizard.sh et par « hyprdesk install-wizard »).
        --from-source) FROM_SOURCE=1; export FROM_SOURCE; ARGC=$((ARGC - 1)) ;;
        --no-autostart) AUTOSTART=0 ;;
        --no-lock-key) LOCK_KEY=0 ;;
        --remove-hyprpaper) REMOVE_HYPRPAPER=1; REMOVE_HYPRPAPER_SET=1 ;;
        --keep-polkit-agent) POLKIT_TAKE=0 ;;
        --compositor) COMPOSITEUR="${2:?--compositor kinesis|hyprland}"; COMPOSITEUR_FROM=explicit; shift ;;
        --mode) MODE="${2:?--mode full|session}"; MODE_FROM=explicit; shift ;;
        --greeter) GREETER=yes ;;
        --no-greeter) GREETER=no; GREETER_KEEP=1 ;;
        --plan) PLAN_ONLY=1 ;;
        --no-gui) NO_GUI=1 ;;
        --optional-deps) OPT_DEPS="${2:?--optional-deps ask|all|none}"; shift ;;
        --widget-deps) WIDGET_DEPS=1 ;;
        --no-widget-deps) WIDGET_DEPS=0 ;;
        --no-apps) while IFS=$'\t' read -r app _; do APP_WANT[$app]=0; done < <(grep -v '^#' packaging/applications.tsv) ;;
        # Options de la 0.5, retenues par des installations (install-options).
        --note-calc) APP_WANT[hyprnote]=1 APP_WANT[hyprcalc]=1 ;;
        --no-note-calc) APP_WANT[hyprnote]=0 APP_WANT[hyprcalc]=0 ;;
        --lyra) LYRA=1 ;;
        --no-lyra) LYRA=0 ;;
        --mymfa) MYMFA=1 ;;
        --no-mymfa) MYMFA=0 ;;
        --no-hyprbars) HYPRBARS=0 ;;
        --fingerprint) FINGERPRINT=1 ;;
        --no-fingerprint) FINGERPRINT=0 ;;
        --verbose) export HYPRDESK_VERBOSE=1 ;;
        -h|--help) sed -n '7,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
        # Applications autonomes : --<nom> | --no-<nom> (packaging/applications.tsv).
        *) app="${1#--}"; app="${app#no-}"
            if [[ "$1" == --* ]] && grep -q "^$app"$'\t' packaging/applications.tsv; then
                [[ "$1" == --no-* ]] && APP_WANT[$app]=0 || APP_WANT[$app]=1
            else
                echo "argument inconnu / unknown argument : $1 (--help)" >&2; exit 2
            fi ;;
    esac
    shift
done
case "$LANG_CHOICE" in ""|fr|en|auto) ;; *) echo "--lang : fr, en ou auto" >&2; exit 2 ;; esac
[[ "$MODE" == session ]] && MODE=hyprland
case "$MODE" in ""|full|hyprland) ;; *) echo "--mode : full ou session" >&2; exit 2 ;; esac
case "$COMPOSITEUR" in ""|kinesis|hyprland) ;; *) echo "--compositor : kinesis ou hyprland" >&2; exit 2 ;; esac
if [[ "$GREETER" == yes ]]; then
    [[ "$MODE" == hyprland ]] && { echo "--greeter et --mode hyprland : contradictoires / contradictory" >&2; exit 2; }
    MODE=full MODE_FROM=explicit
fi
# Sans option (ou --no-gui seul), au terminal : un assistant pose les
# questions, puis relance ce script avec les options choisies. Sous Wayland,
# celui de hyprdesk, en iced (« hyprdesk install-wizard », MLG-423), quand le
# binaire en place l'a ; sinon, ou avec --no-gui, celui du terminal
# (scripts/wizard.sh, qui ne revient pas), la raison dite en une ligne. Les
# deux lisent le même modèle (scripts/install-plan.sh).
if { [[ "$ARGC" == 0 ]] || [[ "$ARGC" == 1 && "$NO_GUI" == 1 ]]; } \
    && [[ -t 0 && -t 1 ]] && [[ "${HYPRDESK_WIZARD:-1}" != 0 ]]; then
    gui_t() { if [[ "${LANG:-}" == fr* ]]; then printf '%s' "$1"; else printf '%s' "$2"; fi; }
    GUI_WHY="" GUI_BIN=""
    # D'abord ce qui manque, quel que soit l'assistant : celui d'un Kinesis
    # déjà installé a les pages de sa version (MLG-831). Un sous-shell : le
    # reste du script source ces fichiers plus loin, à son heure.
    printf '\n%s\n' "$(gui_t "Prérequis et dépendances :" "Prerequisites and dependencies:")"
    (
        HYPRDESK_ROOT="$PWD"
        # shellcheck source=ui.sh disable=SC1091
        source scripts/ui.sh
        # shellcheck source=deps.sh disable=SC1091
        source scripts/deps.sh
        hyprdesk_deps_report
    ) || true
    if [[ "$NO_GUI" == 1 ]]; then
        :
    elif [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
        GUI_WHY="$(gui_t "hors Wayland" "outside Wayland")"
    else
        gui_probe() { [[ "$(timeout 10 "$1" install-wizard --probe 2>/dev/null)" == "install-wizard 1" ]]; }
        # Un binaire en place, ou celui que la compilation du dépôt a laissé.
        for GUI_CAND in "$(command -v hyprdesk 2>/dev/null || true)" "$HOME/.local/bin/hyprdesk" /usr/bin/hyprdesk /usr/lib/kinesis_desktop/{kinesis_desktop,hyprdesk} target/release/kinesis_desktop; do
            [[ -n "$GUI_CAND" && -x "$GUI_CAND" ]] || continue
            if gui_probe "$GUI_CAND"; then
                GUI_BIN="$GUI_CAND"
                break
            fi
        done
        # Première installation (ou binaire d'avant l'assistant) : le binaire
        # vient d'abord, comme l'installation l'obtiendra (paquet de la
        # release de ce dépôt, vérifié avant tout), extrait dans le cache sans
        # rien installer ni demander root. L'installation que l'assistant
        # lance reprend ce paquet (HYPRDESK_RELEASE_PKG) au lieu de le
        # retélécharger. Chaque échec dit sa raison, et l'assistant texte
        # prend le relais.
        GUI_CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/hyprdesk/install-wizard"
        gui_fetch() {
            local rel pm url pkg nom=hyprdesk dedans=usr/bin/hyprdesk
            # shellcheck source=release.sh disable=SC1091
            source scripts/release.sh
            rel="$(release_version)"
            [[ -n "$rel" ]] || { GUI_WHY="$(gui_t "version illisible dans Cargo.toml" "unreadable version in Cargo.toml")"; return 1; }
            for pm in pacman apt-get dnf zypper ""; do command -v "$pm" >/dev/null 2>&1 && break; done
            printf '%s\n' "$(gui_t "Assistant d'installation : Kinesis n'est pas encore là. Le paquet de la release $rel est téléchargé et vérifié pour l'ouvrir ; rien n'est installé avant vos choix." \
                "Install assistant: Kinesis is not here yet. The $rel release package is downloaded and verified to open it; nothing is installed before your choices.")"
            # Le paquet du compositeur proposé d'abord : l'installation le
            # reprend si c'est lui qui est choisi.
            # shellcheck disable=SC2016 # développé par le bash appelé
            if [[ "$(bash -c 'HYPRDESK_ROOT=$PWD; source scripts/deps.sh; source scripts/install-plan.sh
                    plan_compositeur_resolve; echo "$COMPOSITEUR"' 2>/dev/null)" == kinesis ]]; then
                nom=kinesis_desktop dedans=usr/lib/kinesis_desktop/kinesis_desktop
                [[ "$pm" != apt-get ]] || nom=kinesis-desktop
            fi
            url="$(release_pkg_url "$rel" "$pm" "$nom" || true)"
            [[ -n "$url" ]] || { GUI_WHY="$(gui_t "pas de paquet $rel pour $(uname -m)${pm:+ / $pm}, ou GitHub injoignable" "no $rel package for $(uname -m)${pm:+ / $pm}, or GitHub unreachable")"; return 1; }
            rm -rf -- "$GUI_CACHE"
            mkdir -p "$GUI_CACHE/root" || { GUI_WHY="$(gui_t "cache $GUI_CACHE impossible à créer" "cannot create the $GUI_CACHE cache")"; return 1; }
            pkg="$GUI_CACHE/$(basename "$url")"
            printf '  … %s\n' "$(gui_t "téléchargement de $(basename "$url")" "downloading $(basename "$url")")"
            curl -fsSL --proto '=https' --max-time 300 -o "$pkg" "$url" \
                || { GUI_WHY="$(gui_t "téléchargement de $(basename "$url") impossible" "could not download $(basename "$url")")"; return 1; }
            printf '  … %s\n' "$(gui_t "empreinte et signature" "checksum and signature")"
            release_verify "$rel" "$pkg" > "$GUI_CACHE/verification.log" 2>&1 \
                || { rm -f -- "$pkg"; GUI_WHY="$(gui_t "paquet refusé, empreinte ou signature invalide ($GUI_CACHE/verification.log)" "package refused, invalid checksum or signature ($GUI_CACHE/verification.log)")"; return 1; }
            export HYPRDESK_RELEASE_PKG="$pkg"
            release_pkg_extract "$pkg" "$pm" "$GUI_CACHE/root" "$dedans" \
                || { GUI_WHY="$(gui_t "binaire illisible dans le paquet (tar, bsdtar ou rpm2cpio manquant ?)" "unreadable binary in the package (tar, bsdtar or rpm2cpio missing?)")"; return 1; }
            gui_probe "$GUI_CACHE/root/$dedans" \
                || { GUI_WHY="$(gui_t "la release $rel n'a pas l'assistant iced, ou il ne se lance pas ici" "the $rel release has no iced assistant, or it does not start here")"; return 1; }
            printf '  ✓ %s\n' "$(gui_t "paquet vérifié, ouverture de l'assistant" "package verified, opening the assistant")"
            GUI_BIN="$GUI_CACHE/root/$dedans"
        }
        [[ -n "$GUI_BIN" ]] || gui_fetch || true
    fi
    if [[ -n "$GUI_BIN" ]]; then
        # 75 : l'assistant n'a pas pu s'ouvrir et rien n'a été lancé ;
        # sinon, le code de l'installation qu'il a conduite (ou 0 : annulée).
        GUI_RC=0
        [[ "$GUI_BIN" == "$GUI_CACHE"/* ]] || printf '\n%s\n' "$(gui_t \
            "L'assistant s'ouvre avec le Kinesis déjà installé ($("$GUI_BIN" --version 2>/dev/null)) : ses pages sont celles de cette version." \
            "The assistant opens from the Kinesis already installed ($("$GUI_BIN" --version 2>/dev/null)): its pages are those of that version.")"
        "$GUI_BIN" install-wizard --script-dir "$PWD" || GUI_RC=$?
        if [[ "$GUI_RC" != 75 ]]; then
            [[ "$GUI_BIN" == "$GUI_CACHE"/* ]] && rm -rf -- "$GUI_CACHE"
            exit "$GUI_RC"
        fi
        GUI_WHY="$(gui_t "l'assistant iced ne s'est pas ouvert (message ci-dessus)" "the iced assistant did not open (message above)")"
    fi
    # Repli texte : le paquet déjà vérifié reste pour l'installation, pas
    # le binaire extrait.
    [[ -n "${GUI_CACHE:-}" ]] && rm -rf -- "${GUI_CACHE:?}/root"
    [[ -n "$GUI_WHY" ]] && printf '%s\n' "$(gui_t "Assistant au terminal : $GUI_WHY." "Terminal assistant: $GUI_WHY.")"
    # shellcheck source=wizard.sh disable=SC1091
    source scripts/wizard.sh
fi
case "$OPT_DEPS" in ""|ask|all|none) ;; *) echo "--optional-deps : ask, all ou none" >&2; exit 2 ;; esac
# Sans choix : proposées au terminal, laissées de côté sans terminal.
if [[ -z "$OPT_DEPS" ]]; then [[ -t 0 ]] && OPT_DEPS=ask || OPT_DEPS=none; fi

# Langue des messages : celle choisie, sinon celle du système.
UI=fr
if [[ "$LANG_CHOICE" == en ]] || { [[ "$LANG_CHOICE" != fr ]] && [[ "${LANG:-}" != fr* ]]; }; then
    UI=en
fi
export UI

HYPRDESK_ROOT="$PWD"
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
# shellcheck source=versions.sh disable=SC1091
source scripts/versions.sh
# shellcheck source=release.sh disable=SC1091
source scripts/release.sh
# shellcheck source=install-plan.sh disable=SC1091
source scripts/install-plan.sh
# shellcheck source=demarrage.sh disable=SC1091
source scripts/demarrage.sh
# Avec Kinesis (QUO-17) : sa session ouvre le bureau, il n'a pas de greffon, et
# hyprland.lua n'est pas lu. Rien n'y est donc écrit.
plan_compositeur_resolve
KINESIS=0
if [[ "$COMPOSITEUR" == kinesis ]]; then
    KINESIS=1
    HYPRBARS=0 AUTOSTART=0 LOCK_KEY=0 REMOVE_HYPRPAPER=0 POLKIT_TAKE=0
fi
t() { hyprdesk_t "$@"; }

# Environnement de la session transmis à systemd avant d'y lancer un service :
# WAYLAND_DISPLAY et HYPRLAND_INSTANCE_SIGNATURE du terminal ;
# XDG_CURRENT_DESKTOP seulement s'il nomme hyprdesk. Sinon c'est celui dont
# le terminal a hérité (« Hyprland », d'avant env.lua) : celui de systemd,
# posé par env.lua ou réparé par le démon (MLG-421), fait foi.
# Appelée par relancer, lui-même passé par nom à hd_run.
# shellcheck disable=SC2329,SC2317
import_session_env() {
    local vars=(WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE) d="${XDG_CURRENT_DESKTOP:-}"
    case ":${d,,}:" in *:hyprdesk:*) vars+=(XDG_CURRENT_DESKTOP) ;; esac
    systemctl --user import-environment "${vars[@]}" 2>/dev/null || true
}

# Mode d'installation (MLG-423) et, d'après lui, l'écran de connexion :
# installation complète → celui de Kinesis ; session courante → celui en place.
# --no-greeter : pas touché cette fois, quel que soit le mode.
plan_mode_resolve
if [[ -z "$GREETER" ]]; then
    [[ "$MODE" == full ]] && GREETER=yes || GREETER=no
fi

BIN_DIR="$HOME/.local/bin"
BIN="$BIN_DIR/hyprdesk"
UNIT_DIR="$HOME/.config/systemd/user"
FONT_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/fonts/hyprdesk/Mindlog"
HYPR_CONF="${XDG_CONFIG_HOME:-$HOME/.config}/hypr/hyprland.lua"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# Ce qu'on tape, et le nom du paquet : hyprdesk, ou kinesis_desktop.
# SUFFIXE : chacun retient ses options et son commit (scripts/update.sh).
BUREAU=hyprdesk
SUFFIXE=""
if ((KINESIS)); then
    BUREAU=kinesis_desktop
    SUFFIXE=-kinesis
    BIN=/usr/bin/kinesis_desktop
fi

# LYRA et myMFA sans choix explicite : gardés (et mis à jour) s'ils sont déjà
# là, laissés de côté sinon (installation minimale par défaut).
if [[ "$LYRA" == auto ]]; then
    { command -v hyprpanel-chat >/dev/null 2>&1 || [[ -x "$BIN_DIR/hyprpanel-chat" ]]; } && LYRA=1 || LYRA=0
fi
if [[ "$MYMFA" == auto ]]; then
    { command -v mymfa >/dev/null 2>&1 || [[ -x "$BIN_DIR/mymfa" ]]; } && MYMFA=1 || MYMFA=0
fi

# Copie de sauvegarde de hyprland.lua, une fois par étape.
BACKUPS=()
backup() {
    cp -p "$HYPR_CONF" "$HYPR_CONF.avant-hyprdesk-$1.bak"
    BACKUPS+=("$HYPR_CONF.avant-hyprdesk-$1.bak")
}

# Empreinte : seulement si un lecteur est là (auto : oui).
FP_READER="$(hyprdesk_fingerprint_reader 2>/dev/null || true)"
[[ "$FINGERPRINT" == auto ]] && { [[ -n "$FP_READER" ]] && FINGERPRINT=1 || FINGERPRINT=0; }
[[ "$FINGERPRINT" == 1 && -z "$FP_READER" ]] && FINGERPRINT=0
# Nombre d'étapes : celles du modèle qui ont lieu avec ces options.
HD_STEP_TOTAL="$(plan_step_count)"

# --plan : les choix et les étapes, pour l'assistant iced ; rien n'est modifié.
if [[ "$PLAN_ONLY" == 1 ]]; then
    plan_print
    exit 0
fi

# LYRA : KChat (kapps/kchat, dans ce dépôt) et les sources de son serveur
# d'outils ; place à prévoir pour compiler si elle manque.
LYRA_REPO="${HYPRDESK_LYRA_REPO:-https://github.com/jacquesh82/mindlog.hyprland_tools}"
# LYRA_REF : la release publiée avec cette version de hyprdesk (scripts/versions.sh).
LYRA_SRC="${HYPRDESK_LYRA_SRC:-${XDG_DATA_HOME:-$HOME/.local/share}/hyprdesk/src/mindlog.hyprland_tools}"
lyra_bin() {
    command -v hyprpanel-chat 2>/dev/null || { [[ -x "$BIN_DIR/hyprpanel-chat" ]] && echo "$BIN_DIR/hyprpanel-chat"; } || true
}
# Le serveur de LYRA : celui posé dans $BIN_DIR, sinon celui qui accompagne
# hyprpanel-chat. Jamais un « hyprpanel » pris au PATH : la barre HyprPanel
# d'AGS (ags-hyprpanel-git) pose /usr/bin/hyprpanel, dont « init » échoue
# et arrêtait l'installation (MLG-552).
lyra_serveur() {
    local chat
    if [[ -x "$BIN_DIR/hyprpanel" ]]; then
        echo "$BIN_DIR/hyprpanel"
        return 0
    fi
    chat="$(lyra_bin)"
    [[ -n "$chat" && -x "$(dirname "$chat")/hyprpanel" ]] && echo "$(dirname "$chat")/hyprpanel"
    return 0
}
# Ce que KChat installé a pour sources : l'arbre git de kapps/kchat. Vide avec
# des changements non commités, ou sans git : on recompile.
KCHAT_REPERE="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk/kchat-sources"
kchat_sources() {
    [[ -z "$(git status --porcelain -- kapps/kchat 2>/dev/null)" ]] || return 0
    git rev-parse -q --verify HEAD:kapps/kchat 2>/dev/null || true
}
kchat_a_jour() {
    local s
    s="$(kchat_sources)"
    [[ -n "$(lyra_bin)" && -n "$s" && "$(cat "$KCHAT_REPERE" 2>/dev/null)" == "$s" ]]
}
if [[ "$LYRA" == 1 ]] && [[ -z "$(lyra_bin)" ]]; then
    export HYPRDESK_DISK_MIN=8
fi
# Kinesis compilé en plus du bureau : autant.
if ((KINESIS)) && [[ "${FROM_SOURCE:-0}" == 1 ]]; then
    export HYPRDESK_DISK_MIN=$((${HYPRDESK_DISK_MIN:-4} + 4))
fi

hd_log_init
hd_banner "$PRODUIT ${VERSION:+$VERSION }· $(t "installation" "installation")" \
    "$(t "compositeur : $(plan_compositeur_label "$COMPOSITEUR")" "compositor: $(plan_compositeur_label "$COMPOSITEUR")")$(
        [[ "$COMPOSITEUR_FROM" != repli ]] || t " (Kinesis : pas encore dans la release $VERSION, install_nightly_build.sh le compile)" " (Kinesis: not in the $VERSION release yet, install_nightly_build.sh builds it)")" \
    "$(t "$HD_STEP_TOTAL étapes, puis un bilan et ce qu'il reste à faire." "$HD_STEP_TOTAL steps, then a report and what is left to do.")" \
    "$(t "Journal complet : $HD_LOG" "Full log: $HD_LOG")"

# État d'origine (MLG-210) : avant toute modification, de quoi tout remettre
# comme avant (./scripts/uninstall.sh --restore).
# shellcheck source=origine.sh disable=SC1091
source scripts/origine.sh
origine_capture || hd_warn "$(t "sans état d'origine, « uninstall.sh --restore » ne pourra pas tout remettre" "without the original state, “uninstall.sh --restore” will not be able to put everything back")"

# Arrêt sur erreur : quelle étape, pourquoi, que faire.
# Appelée par « trap 'on_error $LINENO' ERR » plus bas.
# shellcheck disable=SC2329,SC2317
on_error() {
    local rc=$? line="$1"
    trap - ERR
    set +e
    hd_event fail "$HD_STEP_N" "$HD_STEP_NAME" "$line"
    printf '\e[?25h'
    local lines=(
        "$C_RED$C_BOLD$I_KO $(t "Installation arrêtée" "Install stopped") — $(t "étape" "step") $HD_STEP_N/$HD_STEP_TOTAL : $HD_STEP_NAME$C_RESET"
        "$C_GREY$(t "install.sh, ligne $line, code $rc" "install.sh, line $line, code $rc")$C_RESET"
    )
    [[ -n "$HD_HINT" ]] && lines+=("$C_YELLOW$I_HINT$C_RESET $HD_HINT")
    lines+=(
        "$C_YELLOW$I_HINT$C_RESET $(t "journal complet :" "full log:") $C_BOLD$HD_LOG$C_RESET"
        "$C_YELLOW$I_HINT$C_RESET $(t "après correction, relancez : les étapes déjà faites sont refaites sans dommage" "once fixed, run again: steps already done are safely redone")"
        "   $C_BOLD./scripts/install.sh$C_RESET"
    )
    ((${#BACKUPS[@]} > 0)) && lines+=("$C_GREY$(t "hyprland.lua sauvegardé avant modification :" "hyprland.lua backed up before changes:") ${BACKUPS[*]}$C_RESET")
    hd_panel "$C_RED" "${lines[@]}" >&2
    exit "$rc"
}
trap 'on_error $LINENO' ERR
trap 'printf "\e[?25h\n"; hd_die_line "$(t "interrompu (Ctrl+C) à l étape $HD_STEP_N/$HD_STEP_TOTAL : $HD_STEP_NAME" "interrupted (Ctrl+C) at step $HD_STEP_N/$HD_STEP_TOTAL: $HD_STEP_NAME")"; exit 130' INT

# -- Contrôles préalables : rien n'est modifié si un critère de base manque ---------
PREFLIGHT=0
hyprdesk_preflight || PREFLIGHT=$?
[[ "$PREFLIGHT" == 0 ]] || { trap - ERR; exit 1; }

# -- Prérequis -------------------------------------------------------------------------
hyprdesk_deps

# -- Release ou compilation ------------------------------------------------------------
# Par défaut : le paquet précompilé de la release de ce dépôt (pas de Rust
# requis pour hyprdesk), vérifié avant sudo. --from-source : compilation du
# dépôt en l'état.
if [[ "${FROM_SOURCE:-0}" == 1 ]]; then
    plan_step build \
        "cargo build --release : 3 à 10 min la première fois, quelques secondes ensuite." \
        "cargo build --release: 3 to 10 min the first time, a few seconds afterwards."
    HD_HINT="$(t "lisez l'erreur ci-dessus ; une bibliothèque de développement absente se règle en relançant sans --no-deps" \
                 "read the error above; a missing development library is fixed by running again without --no-deps")"
    # Le bureau et les applications choisies, rien d'autre.
    mapfile -t APPS < <(plan_apps)
    mapfile -t BUILD_ARGS < <(hyprdesk_build_args "${APPS[@]}")
    hd_run "$(t "compilation du bureau" "building the desktop")${APPS[*]:+, $(hyprdesk_apps_noms "${APPS[@]}")}" \
        env CARGO_PROFILE_RELEASE_STRIP=none cargo build --release --locked "${BUILD_ARGS[@]}"
    # Symboles à part, binaires allégés comme avant : la pile d'un gel reste
    # lisible (MLG-739). Jamais bloquant.
    SYMBOLS="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk/symboles"
    SYMBOLS_OF=("${HYPRDESK_COMPANIONS[@]}" kinesis_desktop)
    for a in "${APPS[@]}"; do SYMBOLS_OF+=("$(hyprdesk_app "$a" 2)"); done
    hyprdesk_symbols_split "${CARGO_TARGET_DIR:-target}/release" "$SYMBOLS" "${SYMBOLS_OF[@]}" \
        || hd_warn "$(t "symboles de débogage non gardés (binutils absent ?)" "debug symbols not kept (binutils missing?)")"
    PKG_FILE=""
    if ((KINESIS)); then
        # Kinesis, au commit épinglé, puis le tout aux places du paquet.
        KINESIS_SRC="${HYPRDESK_KINESIS_SRC:-${XDG_DATA_HOME:-$HOME/.local/share}/hyprdesk/src/mindlog.kinesis}"
        HD_HINT="$(t "Kinesis n'a pas pu être compilé : lisez l'erreur ci-dessus ; --compositor hyprland s'en passe (Hyprland 0.57 ou plus)" \
                     "Kinesis could not be built: read the error above; --compositor hyprland does without it (Hyprland 0.57 or newer)")"
        if [[ -n "${HYPRDESK_KINESIS_SRC:-}" ]]; then
            hd_ok "$(t "sources locales de Kinesis :" "local Kinesis sources:") $KINESIS_SRC"
        else
            [[ -n "$KINESIS_COMMIT" ]] || hd_warn "$(t "Kinesis : référence choisie à la main ($KINESIS_REF), commit non vérifié" "Kinesis: reference chosen by hand ($KINESIS_REF), commit not checked")"
            hd_run "$(t "sources de Kinesis" "Kinesis sources") (${KINESIS_REF:0:12})" kinesis_sources "$KINESIS_SRC"
        fi
        KINESIS_CIBLE="${CARGO_TARGET_DIR:-target}/kinesis"
        hd_run "$(t "compilation de Kinesis" "building Kinesis")" kinesis_compile "$KINESIS_SRC" "$KINESIS_CIBLE"
        KINESIS_TAR="$(mktemp --suffix=.tar)"
        hd_run "$(t "assemblage de kinesis_desktop" "assembling kinesis_desktop")" \
            kinesis_archive "${CARGO_TARGET_DIR:-target}/release" "$KINESIS_CIBLE/release" "$KINESIS_SRC/CREDITS.md" "$KINESIS_TAR"
        hd_sudo_ready "$(t "installer kinesis_desktop dans /usr/lib/kinesis_desktop" "install kinesis_desktop into /usr/lib/kinesis_desktop")" || exit 1
        hd_run "$(t "installation de kinesis_desktop" "installing kinesis_desktop")" kinesis_pose "$KINESIS_TAR"
        rm -f -- "$KINESIS_TAR"
        mkdir -p "${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk"
        git rev-parse HEAD > "${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk/install-commit-kinesis" 2>/dev/null || true
        hd_ok "$("$BIN" --version) → $KINESIS_DOSSIER"
    # Pile PAM du verrouillage, que le paquet pose sinon (postinstall.sh) :
    # sans elle, hyprdesk se replie sur « login ». Jamais écrasée.
    elif [[ ! -e /etc/pam.d/hyprdesk-lock ]]; then
        PAM_LOCK_SRC="$(hyprdesk_lock_pam_source)"
        if [[ -n "$PAM_LOCK_SRC" ]] \
            && hd_sudo_ready "$(t "poser la pile PAM du verrouillage" "install the lock screen PAM stack")" \
            && hd_run "$(t "pile PAM du verrouillage" "lock screen PAM stack") (/etc/pam.d/hyprdesk-lock)" \
                hyprdesk_root install -o root -g root -m0644 "$PAM_LOCK_SRC" /etc/pam.d/hyprdesk-lock; then
            hd_ok "$(t "verrouillage : /etc/pam.d/hyprdesk-lock" "lock screen: /etc/pam.d/hyprdesk-lock")"
        else
            hd_warn "$(t "/etc/pam.d/hyprdesk-lock non posé : le verrouillage passe par « login »" "/etc/pam.d/hyprdesk-lock not installed: the lock screen uses “login”")"
        fi
    fi
else
    plan_step release \
        "Le paquet précompilé de la version de ce dépôt, téléchargé depuis GitHub et vérifié." \
        "The prebuilt package of this repository's version, downloaded from GitHub and verified."
    HD_HINT="$(t "rejoignable ? réseau, ou install_nightly_build.sh pour compiler le dépôt" \
                 "reachable? network, or install_nightly_build.sh to build this repository")"
    REL="$(release_version)"
    [[ -n "$REL" ]] || { hd_die_line "$(t "version illisible dans Cargo.toml" \
        "unreadable version in Cargo.toml")"; exit 1; }
    PM="$(hyprdesk_pm)"
    PAQUET=hyprdesk
    ((!KINESIS)) || PAQUET="$(kinesis_paquet "$PM")"
    PKG_URL="$(release_pkg_url "$REL" "$PM" "$PAQUET" || true)"
    [[ -n "$PKG_URL" ]] || { hd_die_line "$(t "pas de paquet $PAQUET $REL pour $(uname -m) / $PM : install_nightly_build.sh compile le dépôt" \
        "no $PAQUET $REL package for $(uname -m) / $PM: install_nightly_build.sh builds this repository")"; exit 1; }
    PKG_FILE="$(mktemp -d)/$(basename "$PKG_URL")"
    # Le paquet que l'assistant a déjà téléchargé pour s'ouvrir (première
    # installation) : repris tel quel, et vérifié de nouveau ci-dessous.
    if [[ -f "${HYPRDESK_RELEASE_PKG:-}" && "$(basename "$HYPRDESK_RELEASE_PKG")" == "$(basename "$PKG_URL")" ]] \
        && cp -- "$HYPRDESK_RELEASE_PKG" "$PKG_FILE"; then
        hd_ok "$(t "paquet déjà téléchargé pour l'assistant :" "package already downloaded for the assistant:") $(basename "$PKG_URL")"
        rm -f -- "$HYPRDESK_RELEASE_PKG"
    else
        hd_run "$(t "téléchargement de" "downloading") $PAQUET $REL" \
            curl -fsSL --proto '=https' --max-time 300 -o "$PKG_FILE" "$PKG_URL"
    fi
    # Vérifié avant toute élévation : un paquet refusé n'atteint jamais sudo.
    if ! hd_run "$(t "empreinte et signature du paquet" "package checksum and signature")" release_verify "$REL" "$PKG_FILE"; then
        hd_die_line "$(t "paquet $PAQUET $REL refusé : empreinte ou signature invalide, ou release non vérifiable (détail : $HD_LOG) ; install_nightly_build.sh compile le dépôt" \
            "$PAQUET $REL package refused: invalid checksum or signature, or unverifiable release (details: $HD_LOG); install_nightly_build.sh builds this repository")"
        exit 1
    fi
    hd_sudo_ready "$(t "installer le paquet $PAQUET $REL" "install the $PAQUET $REL package")" || exit 1
    hd_run "$(t "installation du paquet" "installing the package")" release_pkg_install "$PM" "$PKG_FILE"
    hd_ok "$PAQUET $REL → $( ((KINESIS)) && echo "$BIN" || echo /usr/bin/hyprdesk)"
fi

if ((!KINESIS)); then
# -- Police ----------------------------------------------------------------------------
plan_step font \
    "Les icônes de la barre et des Réglages ; dans $FONT_DIR." "Bar and Settings icons; into $FONT_DIR."
mkdir -p "$FONT_DIR"
install -m644 assets/fonts/mindlog/*.ttf assets/fonts/mindlog/OFL.txt "$FONT_DIR/"
hd_ok "$(t "police copiée" "font copied")"
if command -v fc-cache >/dev/null 2>&1; then
    hd_run "$(t "cache des polices" "font cache")" fc-cache -f "$FONT_DIR"
fi

# -- Binaire ---------------------------------------------------------------------------
# Paquet : /usr/bin/hyprdesk (root) est la référence, sans copie dans
# ~/.local/bin. Compilation : ~/.local/bin/hyprdesk, pour la session
# seulement (jamais lancé en root, MLG-152).
[[ "${FROM_SOURCE:-0}" == 1 ]] || BIN=/usr/bin/hyprdesk
plan_step binary "$BIN" "$BIN"
HD_HINT="$(t "vérifiez que $BIN_DIR est accessible en écriture" "check that $BIN_DIR is writable")"
mkdir -p "$BIN_DIR"
if [[ "${FROM_SOURCE:-0}" == 1 ]]; then
    # Les binaires du bureau (HYPRDESK_BINARIES, MLG-442) : les dédiés d'abord
    # (verrouillage, connexion, polkit, portail, moteur de thème), hyprdesk en
    # dernier : il ne lance les autres que s'ils sont là. Chaque copie remplace
    # l'ancienne d'un coup (mv), jamais un binaire à moitié écrit.
    hyprdesk_bins_place "${CARGO_TARGET_DIR:-target}/release" "$BIN_DIR"
    BINS_STALE="$(hyprdesk_bins_differ "${CARGO_TARGET_DIR:-target}/release" "$BIN_DIR" | tr '\n' ' ')"
    [[ -z "$BINS_STALE" ]] || { hd_die_line "$(t "binaires différents de la compilation :" "binaries differ from the build:") $BINS_STALE"; false; }
    hd_ok "$(t "${#HYPRDESK_BINARIES[@]} binaires posés dans" "${#HYPRDESK_BINARIES[@]} binaries installed in") ${BIN_DIR/#$HOME/\~} : ${HYPRDESK_BINARIES[*]}"
    hyprdesk_reglages_place "$BIN_DIR"
    # Commit de la compilation, pour update.sh (seconde ligne « modifie » :
    # arbre de travail modifié, compilé tel quel).
    INSTALL_STATE="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk"
    mkdir -p "$INSTALL_STATE"
    { git rev-parse HEAD 2>/dev/null || echo inconnu; [[ -n "$(git status --porcelain --untracked-files=no 2>/dev/null)" ]] && echo modifie; } \
        > "$INSTALL_STATE/install-commit" || true
else
    # Une ancienne copie dans ~/.local/bin (installations d'avant, ou une
    # compilation) passerait devant /usr/bin dans le PATH : chaque binaire
    # que le paquet fournit y est retiré.
    while IFS= read -r b; do
        hd_note "$(t "ancienne copie retirée : $BIN_DIR/$b (le paquet fait foi)" "old copy removed: $BIN_DIR/$b (the package is the reference)")"
    done < <(hyprdesk_bins_clear_user "$BIN_DIR"; hyprdesk_reglages_remove "$BIN_DIR")
    BINS_ABSENT="$(hyprdesk_bins_missing /usr/bin | tr '\n' ' ')"
    [[ -z "$BINS_ABSENT" ]] \
        || hd_warn "$(t "absents du paquet, dans /usr/bin :" "missing from the package, in /usr/bin:") $BINS_ABSENT"
fi
hd_ok "$("$BIN" --version 2>/dev/null || echo hyprdesk) → $BIN"
fi # sans Kinesis
mkdir -p "$BIN_DIR"

# -- Applications autonomes --------------------------------------------------------------
# HyprFiles, HyprTerm, HyprPerf, HyprStore, HyprNote, HyprCalc, HyprDisk
# (packaging/applications.tsv, MLG-700) : au choix, cochées par défaut ;
# compilées avec le dépôt, ou chacune par son paquet de la release, vérifié
# comme celui de hyprdesk. Jamais bloquant : sans elles, hyprdesk est complet.
# HyprNote devient l'éditeur des fichiers texte (texte, Markdown, YAML, JSON,
# XML…) là où aucun n'est choisi ; un éditeur choisi reste (MLG-706).
mapfile -t APPS < <(plan_apps)
APPS_DONE=()
if ((${#APPS[@]} > 0)); then
    plan_step apps \
        "celles que vous avez choisies, chacune indépendante du bureau." \
        "the ones you chose, each independent from the desktop."
    HD_HINT="$(t "relancez l'installation : seules celles qui manquent sont en cause" "run the install again: only the missing ones are concerned")"
    if [[ "${FROM_SOURCE:-0}" == 1 ]]; then
        APPS_DIR="$BIN_DIR"
        for a in "${APPS[@]}"; do
            hd_run "$(hyprdesk_app_label "$a")" hyprdesk_apps_place "${CARGO_TARGET_DIR:-target}/release" "$BIN_DIR" "$a" \
                && APPS_DONE+=("$a")
        done
    else
        APPS_DIR=/usr/bin
        # Téléchargées et vérifiées une à une, puis installées d'un coup (une
        # seule autorisation).
        APPS_TMP="$(mktemp -d)"
        RELEASE_CACHE="$APPS_TMP"
        APPS_PKGS=() APPS_READY=()
        for a in "${APPS[@]}"; do
            APP_URL="$(release_pkg_url "$REL" "$PM" "$a" || true)"
            if [[ -z "$APP_URL" ]]; then
                # Jusqu'à la 0.5.1, le paquet hyprdesk contenait les quatre premières.
                if hyprdesk_app_there /usr/bin "$a"; then
                    APPS_DONE+=("$a")
                else
                    hd_note "$(t "la release $REL n'a pas le paquet $a" "the $REL release does not have the $a package")"
                fi
                continue
            fi
            APP_FILE="$APPS_TMP/$(basename "$APP_URL")"
            if hd_run "$(t "téléchargement de" "downloading") $(hyprdesk_apps_noms "$a") $REL" \
                    curl -fsSL --proto '=https' --max-time 300 -o "$APP_FILE" "$APP_URL" \
                && hd_run "$(t "empreinte et signature de" "checksum and signature of") $(hyprdesk_apps_noms "$a")" release_verify "$REL" "$APP_FILE"; then
                APPS_PKGS+=("$APP_FILE") APPS_READY+=("$a")
            fi
        done
        if ((${#APPS_PKGS[@]} > 0)) \
            && hd_sudo_ready "$(t "installer les applications :" "install the applications:") $(hyprdesk_apps_noms "${APPS_READY[@]}")" \
            && hd_run "$(t "installation des paquets" "installing the packages")" release_pkg_install "$PM" "${APPS_PKGS[@]}"; then
            APPS_DONE+=("${APPS_READY[@]}")
        fi
        rm -rf -- "$APPS_TMP"
        RELEASE_CACHE=""
        # Copies de l'utilisateur : elles passeraient devant /usr/bin.
        while IFS= read -r b; do
            hd_note "$(t "ancienne copie retirée : $BIN_DIR/$b (le paquet fait foi)" "old copy removed: $BIN_DIR/$b (the package is the reference)")"
        done < <(hyprdesk_apps_remove "$BIN_DIR" --si-paquet)
    fi
    if ((${#APPS_DONE[@]} > 0)); then
        if [[ "$APPS_DIR" == "$BIN_DIR" ]] && command -v update-desktop-database >/dev/null 2>&1; then
            update-desktop-database "${XDG_DATA_HOME:-$HOME/.local/share}/applications" >>"$HD_LOG" 2>&1 || true
        fi
        hd_ok "$(hyprdesk_apps_noms "${APPS_DONE[@]}") → ${APPS_DIR/#$HOME/\~}"
        if [[ " ${APPS_DONE[*]} " == *" hyprnote "* ]]; then
            POSES=()
            while IFS=$'\t' read -r quoi m app; do
                if [[ "$quoi" == pose ]]; then
                    POSES+=("$m")
                elif [[ "$app" != "$HYPRNOTE_DESKTOP" ]]; then
                    hd_note "$(t "éditeur choisi gardé pour $m :" "chosen editor kept for $m:") ${app%.desktop}"
                fi
            done < <(hyprdesk_hyprnote_defaults)
            if ((${#POSES[@]} > 0)); then
                hd_ok "$(t "KNotes ouvre par défaut :" "KNotes opens by default:") ${POSES[*]}"
            fi
        fi
    fi
fi
# Voulues et absentes : dites ici, reprises à la fin (« Facultatif »).
APPS_KO=()
for a in "${APPS[@]}"; do
    [[ " ${APPS_DONE[*]:-} " == *" $a "* ]] || APPS_KO+=("$a")
done
((${#APPS_KO[@]} == 0)) \
    || hd_warn "$(t "non installées, Kinesis continue sans elles :" "not installed, Kinesis goes on without them:") $(hyprdesk_apps_noms "${APPS_KO[@]}")"

# -- Helper root -----------------------------------------------------------------------
# MLG-507 : le seul binaire que hyprdesk lance en root, posé par root dans
# /usr/local/bin (jamais celui de ~/.local/bin, MLG-152), avec sa politique
# polkit (une action par famille de gestes), en une seule autorisation. Rien à
# faire s'il est à jour ; sans droits root (installation sans terminal), les
# gestes d'administration gardent leur ancien chemin (pkexec direct). Paquet :
# le helper et sa politique sont dans le paquet, pas d'étape. Avec Kinesis, de
# même : ils sont dans son dossier.
if [[ "${FROM_SOURCE:-0}" == 1 ]] && ((!KINESIS)); then
    plan_step helper \
        "Gestes root (imprimantes, groupes, ménage, langues, GPU, mises à jour, écran de connexion, groupes de KPerf sans systemd) : un binaire vérifié, une autorisation polkit par geste." \
        "Root actions (printers, groups, cleanup, languages, GPU, updates, login screen, KPerf groups without systemd): one checked binary, one polkit authorization per action."
    HELPER_BUILD="${CARGO_TARGET_DIR:-target}/release/hyprdesk-helper"
    HELPER_DST=/usr/local/bin/hyprdesk-helper
    HELPER_POLICY=/usr/share/polkit-1/actions/io.github.jacquesh82.hyprdesk.helper-local.policy
    if [[ -x "$HELPER_BUILD" ]]; then
        HELPER_POLICY_NEW="$(mktemp)"
        "$HELPER_BUILD" policy --path "$HELPER_DST" > "$HELPER_POLICY_NEW"
        # shellcheck disable=SC2016 # $1…$4 : développés par le sh lancé en root
        if cmp -s "$HELPER_BUILD" "$HELPER_DST" && cmp -s "$HELPER_POLICY_NEW" "$HELPER_POLICY"; then
            hd_ok "$(t "helper root à jour" "root helper up to date") ($HELPER_DST)"
        elif hd_sudo_ready "$(t "poser le helper root de Kinesis" "install the Kinesis root helper")" \
            && hd_run "$(t "helper root et sa politique polkit" "root helper and its polkit policy") ($HELPER_DST)" \
                hyprdesk_root /bin/sh -c 'install -o root -g root -m0755 "$1" "$2" && install -o root -g root -m0644 "$3" "$4"' \
                    hyprdesk-helper-install "$HELPER_BUILD" "$HELPER_DST" "$HELPER_POLICY_NEW" "$HELPER_POLICY"; then
            hd_ok "$(t "helper root posé" "root helper installed") ($HELPER_DST)"
        else
            hd_warn "$(t "helper root non posé : les gestes d'administration gardent leur ancien chemin (pkexec direct)" \
                         "root helper not installed: administrator actions keep their former path (direct pkexec)")"
            [[ "$(hyprdesk_init)" == systemd ]] \
                || hd_note "$(t "sans lui et sans systemd, les groupes de KPerf (plafonds, gel, règles) restent inactifs ; un administrateur peut le poser une fois pour tous les comptes" \
                                "without it and without systemd, KPerf groups (caps, freeze, rules) stay inactive; an administrator can install it once for every account")"
        fi
        rm -f "$HELPER_POLICY_NEW"
    fi
fi

# -- Session ----------------------------------------------------------------------------
# Le bureau se déclare (MLG-381) : une session « hyprdesk » dans wayland-sessions,
# DesktopNames=hyprdesk;Hyprland — les gestionnaires de connexion et le greeter
# en tirent XDG_CURRENT_DESKTOP=hyprdesk:Hyprland, Hyprland ne posant la variable
# que si elle manque. Dossier système : c'est là que le greeter de hyprdesk
# (compte « greeter ») comme GDM/SDDM lisent les sessions ; le paquet pose la
# même copie. Bureau complet seulement (MLG-423) : dans Hyprland, la session
# de l'utilisateur reste, et env.lua nomme hyprdesk dans XDG_CURRENT_DESKTOP.
# Une copie qui diffère de celle du dépôt est remise à jour, pas seulement une
# copie absente (MLG-459) : celle d'avant lançait Hyprland sans son veilleur
# start-hyprland, d'où l'avertissement de Hyprland 0.57 au démarrage.
if [[ "$MODE" == full ]]; then
    if ((KINESIS)); then
        plan_step session \
            "la session « kinesis_desktop », dans /usr/share/wayland-sessions." \
            "the “kinesis_desktop” session, in /usr/share/wayland-sessions."
    else
        plan_step session \
            "la session « hyprdesk » déclarée dans /usr/share/wayland-sessions, bureaux hyprdesk:Hyprland." \
            "the “hyprdesk” session declared in /usr/share/wayland-sessions, hyprdesk:Hyprland desktops."
    fi
    SESSION_STATE="$(hyprdesk_session_state)"
    if [[ "$COMPOSITEUR" == kinesis ]]; then
        # Celle d'Hyprland ne mènerait nulle part ici.
        if [[ -e /usr/share/wayland-sessions/kinesis_desktop.desktop || -e /usr/share/wayland-sessions/kinesis-hyprdesk.desktop ]]; then
            hd_ok "$(t "session « kinesis_desktop » en place" "“kinesis_desktop” session in place")"
        else
            hd_warn "$(t "session « kinesis_desktop » absente : le paquet kinesis_desktop la pose" \
                         "“kinesis_desktop” session missing: the kinesis_desktop package installs it")"
        fi
    elif [[ "$SESSION_STATE" == a-jour ]]; then
        hd_ok "$(t "session « hyprdesk » à jour (Hyprland par start-hyprland)" "“hyprdesk” session up to date (Hyprland through start-hyprland)")"
    elif hd_sudo_ready "$(t "déclarer la session « hyprdesk »" "declare the “hyprdesk” session")" \
        && hd_run "$(t "session « hyprdesk »" "“hyprdesk” session") (/usr/share/wayland-sessions)" \
            hyprdesk_session_install; then
        if [[ "$SESSION_STATE" == differente ]]; then
            hd_ok "$(t "session « hyprdesk » remise à jour : Hyprland par start-hyprland à la prochaine connexion" \
                        "“hyprdesk” session updated: Hyprland through start-hyprland at next login")"
        else
            hd_ok "$(t "bureaux hyprdesk;Hyprland : XDG_CURRENT_DESKTOP en tiendra compte à la prochaine connexion" \
                        "hyprdesk;Hyprland desktops: XDG_CURRENT_DESKTOP will follow at next login")"
        fi
    elif [[ "$SESSION_STATE" == differente ]]; then
        hd_warn "$(t "session « hyprdesk » d'avant gardée (Hyprland sans start-hyprland : avertissement au démarrage) ; à refaire : sudo install -m0644 assets/hyprdesk.desktop $HYPRDESK_SESSION_FILE" \
                     "old “hyprdesk” session kept (Hyprland without start-hyprland: warning at startup); again: sudo install -m0644 assets/hyprdesk.desktop $HYPRDESK_SESSION_FILE")"
    else
        hd_warn "$(t "session « hyprdesk » non posée : env.lua nomme tout de même hyprdesk dans XDG_CURRENT_DESKTOP ; à refaire avec le paquet" \
                     "“hyprdesk” session not installed: env.lua still names hyprdesk in XDG_CURRENT_DESKTOP; again with the package")"
    fi
fi

# -- Préférences du portail ---------------------------------------------------------------
# Le bureau hyprdesk a ses préférences de portail (MLG-382) : capture et
# raccourcis globaux à hyprland, le reste à gtk ; la copie de l'utilisateur
# (choix du dialogue de fichiers, Réglages → Applications) l'emporte sur elle.
# Celles de Kinesis sont posées avec lui.
if ((KINESIS)); then
    :
elif [[ -e /usr/share/xdg-desktop-portal/hyprdesk-portals.conf ]]; then
    hd_ok "$(t "préférences du portail déjà posées par le paquet" "portal preferences already installed by the package")"
else
    mkdir -p /usr/share/xdg-desktop-portal 2>/dev/null || true
    if hd_sudo_ready "$(t "poser les préférences du portail de Kinesis" "install Kinesis's portal preferences")" \
        && hd_run "$(t "préférences du portail" "portal preferences") (/usr/share/xdg-desktop-portal)" \
            hyprdesk_root install -o root -g root -m0644 assets/hyprdesk-portals.conf /usr/share/xdg-desktop-portal/hyprdesk-portals.conf; then
        hd_ok "$(t "capture et raccourcis globaux à hyprland, le reste à gtk" "capture and global shortcuts to hyprland, the rest to gtk")"
    else
        hd_warn "$(t "préférences du portail non posées : à refaire avec le paquet" \
                     "portal preferences not installed: again with the package")"
    fi
fi

# -- Configuration ---------------------------------------------------------------------
# Les chemins « ~/.config/… » sont affichés tels quels : tilde volontaire.
# shellcheck disable=SC2088
if ((KINESIS)); then
    plan_step config \
        "réglages de départ rangés dans ~/.config/kinesis/kinesis.db s'il n'y en a pas ; ceux qui y sont restent." \
        "starting settings stored in ~/.config/kinesis/kinesis.db if there are none; existing ones are kept."
else
plan_step config \
    "configuration de départ créée s'il n'y en a pas (hyprdesk.lua commenté, bureau dans les Réglages) ; une configuration existante est gardée." \
    "starting configuration created if there is none (commented hyprdesk.lua, desktop in Settings); an existing configuration is kept."
fi
HD_HINT="$(t "hyprdesk check signale une erreur dans ~/.config/hypr/hyprdesk.lua : corrigez la ligne indiquée dans le journal" \
             "hyprdesk check reports an error in ~/.config/hypr/hyprdesk.lua: fix the line shown in the log")"
hd_run "$(t "configuration de départ" "starter configuration")" "$BIN" init
# Les réglages de Kinesis sont dans sa base : pas de Lua à écrire à côté.
((KINESIS)) || hd_run "$(t "définitions pour l'éditeur (stubs Lua)" "editor definitions (Lua stubs)")" "$BIN" stubs
hd_run "$(t "configuration vérifiée" "configuration checked")" "$BIN" check
# Mode retenu : doctor et Réglages le montrent ; relancer l'installation le change.
if "$BIN" config set install_mode "$MODE" >>"$HD_LOG" 2>&1; then
    hd_ok "$(t "mode :" "mode:") $(plan_mode_label "$MODE")"
else
    hd_note "$(t "mode $(plan_mode_label "$MODE") non retenu : ce binaire ne connaît pas encore install_mode (release antérieure)" \
                 "$(plan_mode_label "$MODE") mode not kept: this binary does not know install_mode yet (older release)")"
fi

# Applications par défaut : HyprTerm et HyprFiles, livrés avec hyprdesk,
# deviennent le terminal et le gestionnaire de fichiers tant que
# l'utilisateur n'en a pas choisi d'autres (une valeur du système, « kitty
# (système) », n'est pas un choix). Un choix fait dans Réglages → Applications
# ou par hyprdesk config n'est jamais remplacé. config set apps.<rôle> pose
# aussi la valeur du système : xdg-terminals.list, et inode/directory dans
# hyprdesk-mimeapps.list (le mimeapps.list commun reste tel quel).
for spec in "terminal:io.github.jacquesh82.HyprTerm:HyprTerm:kinesis-term" \
            "files:io.github.jacquesh82.HyprFiles:HyprFiles:kinesis-scout"; do
    IFS=: read -r role app_id app_name app_bin <<< "$spec"
    current="$(HYPRDESK_LANG=fr "$BIN" config get "apps.$role" 2>/dev/null || true)"
    if [[ -n "$current" && "$current" != *" (système)" ]]; then
        hd_note "$(t "$app_name non imposé : $current, choisi, est gardé" "$app_name not forced: $current, chosen, is kept")"
    elif [[ ! -x "$BIN_DIR/$app_bin" && ! -x "/usr/bin/$app_bin" ]] \
        || ! "$BIN" config set "apps.$role" "$app_id" >>"$HD_LOG" 2>&1; then
        hd_note "$(t "$app_name absent : ${current% (système)} reste en place" "$app_name missing: ${current% (système)} stays")"
    else
        hd_ok "$(t "$app_name par défaut" "$app_name by default")${current:+ ($(t "au lieu de" "instead of") ${current% (système)})}"
    fi
done

# -- LYRA --------------------------------------------------------------------------------
if [[ "$LYRA" == 1 ]]; then
    plan_step lyra \
        "Le tiroir IA du dock, « Demander à LYRA », SmartUI. Compilée ici : 3 à 8 min la première fois." \
        "The dock's AI drawer, “Ask LYRA”, SmartUI. Built here: 3 to 8 min the first time."
    HD_HINT="$(t "LYRA n'a pas pu s'installer : relancez, ou installez sans elle (--no-lyra) ; Kinesis marche sans, seules les fonctions IA restent coupées" \
                 "LYRA could not be installed: run again, or install without her (--no-lyra); Kinesis works without, only the AI features stay off")"
    # KChat, la fenêtre de LYRA : kapps/kchat, son propre espace de travail.
    if kchat_a_jour; then
        hd_ok "$(t "KChat déjà installé :" "KChat already installed:") $(lyra_bin)"
    elif [[ -n "$(lyra_bin)" ]] && ! command -v cargo >/dev/null 2>&1; then
        hd_note "$(t "KChat gardé tel quel : cargo est absent, sa nouvelle version ne peut pas être compilée" "KChat kept as is: cargo is missing, its new version cannot be built")"
    else
        hd_run "$(t "compilation de KChat" "building KChat")" \
            cargo build --release --locked --manifest-path kapps/kchat/Cargo.toml --target-dir kapps/kchat/target
        install -Dm755 kapps/kchat/target/release/hyprpanel-chat "$BIN_DIR/hyprpanel-chat"
        mkdir -p "$(dirname "$KCHAT_REPERE")"
        kchat_sources > "$KCHAT_REPERE"
        hd_ok "$(t "KChat installé :" "KChat installed:") $BIN_DIR/hyprpanel-chat"
    fi
    # Son serveur d'outils (hyprpanel), dans mindlog.hyprland_tools.
    if [[ -n "$(lyra_serveur)" ]]; then
        hd_ok "$(t "serveur d'outils déjà installé :" "tool server already installed:") $(lyra_serveur)"
    else
        mkdir -p "$(dirname "$LYRA_SRC")"
        if [[ -n "${HYPRDESK_LYRA_SRC:-}" ]]; then
            hd_ok "$(t "sources locales :" "local sources:") $LYRA_SRC"
        elif [[ -d "$LYRA_SRC/.git" ]]; then
            hd_run "$(t "mise à jour des sources" "updating the sources") ($LYRA_REF)" \
                bash -c "git -C '$LYRA_SRC' fetch -q --depth 1 origin '$LYRA_REF' && git -C '$LYRA_SRC' checkout -q FETCH_HEAD"
        else
            # Le tag de scripts/versions.sh, et lui seulement : ni repli sur
            # main, ni archive téléchargée sans contrôle (MLG-154).
            rm -rf "$LYRA_SRC"
            command -v git >/dev/null 2>&1 || { hd_die_line "$(t "git requis pour télécharger LYRA" "git is required to download LYRA")"; false; }
            hd_run "$(t "téléchargement des sources" "downloading the sources") ($LYRA_REF)" \
                git clone -q --depth 1 -b "$LYRA_REF" -- "$LYRA_REPO" "$LYRA_SRC"
        fi
        # Le commit obtenu est celui épinglé par versions.sh, sinon rien n'est compilé.
        [[ -n "${HYPRDESK_LYRA_SRC:-}" ]] || hyprdesk_check_commit "$LYRA_SRC" "$LYRA_COMMIT" LYRA
        hd_run "$(t "compilation du serveur d'outils" "building the tool server")" \
            cargo build --release --locked --manifest-path "$LYRA_SRC/Cargo.toml" -p hyprpanel-server
        install -Dm755 "$LYRA_SRC/target/release/hyprpanel" "$BIN_DIR/hyprpanel"
        hd_ok "$(t "serveur d'outils installé :" "tool server installed:") $BIN_DIR/hyprpanel"
    fi
    # Configuration (jamais écrasée) et service d'intégration (hyprpanel).
    HP="$(lyra_serveur)"
    if [[ -n "$HP" ]]; then
        # Sortie tue : hyprpanel init affiche son jeton d'accès.
        hd_run "$(t "configuration de LYRA" "LYRA configuration")" bash -c "'$HP' init >/dev/null 2>&1 && '$(lyra_bin)' init >/dev/null 2>&1"
        # hyprdesk lance et relance ce serveur lui-même (src/assistant.rs) : le
        # service systemd des versions d'avant s'efface.
        if [[ -f "$UNIT_DIR/hyprpanel.service" ]]; then
            systemctl --user disable --now hyprpanel.service >/dev/null 2>&1 || true
        fi
        hd_ok "$(t "serveur d'outils de LYRA (hyprpanel) : lancé par Kinesis" "LYRA tool server (hyprpanel): started by Kinesis")"
    fi
    if ! command -v claude >/dev/null 2>&1 && ! command -v codex >/dev/null 2>&1 && ! command -v zcode >/dev/null 2>&1; then
        hd_warn "$(t "aucun abonnement trouvé (Claude Code, Codex ou Zcode) : LYRA en a besoin pour répondre" "no subscription found (Claude Code, Codex or Zcode): LYRA needs one to answer")"
    fi
fi

# -- myMFA ---------------------------------------------------------------------------
# Trousseau myMFA : client Linux (démon, Secret Service, module PAM) du dépôt
# public mindlog.mymfa.clients : sans accès, l'étape est sautée, rien ne bloque.
MYMFA_SRC="${HYPRDESK_MYMFA_SRC:-${XDG_DATA_HOME:-$HOME/.local/share}/hyprdesk/src/mindlog.mymfa.clients}"
MYMFA_NEW=0
mymfa_bin() {
    command -v mymfa 2>/dev/null || { [[ -x "$BIN_DIR/mymfa" ]] && echo "$BIN_DIR/mymfa"; } || true
}
# Installé pour de bon : le binaire, et son activation D-Bus (sans elle,
# hyprdesk ne le voit pas : « client Linux absent »).
mymfa_ready() {
    [[ -n "$(mymfa_bin)" ]] || return 1
    local d
    for d in "${XDG_DATA_HOME:-$HOME/.local/share}/dbus-1/services" /usr/share/dbus-1/services /usr/local/share/dbus-1/services; do
        [[ -f "$d/today.mindlog.MyMfa1.service" ]] && return 0
    done
    return 1
}
# Le démon répond ; sinon, un essai de remise en route avant de conclure : le
# bus relit ses fichiers d'activation (dbus-broker ne suit pas un dossier créé
# après son lancement : ServiceUnknown à la première installation), puis l'unit
# est démarrée. Un démon installé qui ne répond toujours pas est réinstallé.
mymfa_answers() {
    local b i
    b="$(mymfa_bin)"
    [[ -n "$b" ]] || return 1
    "$b" status >/dev/null 2>&1 && return 0
    busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true
    timeout 20 systemctl --user start mymfa.service >/dev/null 2>&1 || true
    for i in 1 2 3 4 5 6; do
        "$b" status >/dev/null 2>&1 && return 0
        sleep 0.5
    done
    return 1
}
# Dépôt public : le premier accès qui marche, sans rien demander (HTTPS, clé
# SSH, ou gh connecté). Rend « https|ssh <url> » ou « gh <dépôt> ».
MYMFA_GH=lelabnet-creator/mindlog.mymfa.clients
mymfa_access() {
    local r
    if GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=true timeout 15 \
        git ls-remote --heads "https://github.com/$MYMFA_GH.git" >/dev/null 2>&1; then
        echo "https https://github.com/$MYMFA_GH.git"; return
    fi
    for r in ${HYPRDESK_MYMFA_REPO:-} git@github.com:$MYMFA_GH.git; do
        if GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=8" \
            git ls-remote --heads "$r" >/dev/null 2>&1; then
            echo "ssh $r"; return
        fi
    done
    if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 \
        && gh repo view "$MYMFA_GH" >/dev/null 2>&1; then
        echo "gh $MYMFA_GH"; return
    fi
}
# Dossier des modules PAM de la distribution (Arch, Fedora, Debian multiarch).
pam_dir() {
    local d
    for d in /usr/lib/security /usr/lib64/security "/usr/lib/$(uname -m)-linux-gnu/security" "/lib/$(uname -m)-linux-gnu/security"; do
        [[ -f "$d/pam_unix.so" ]] && { echo "$d"; return; }
    done
    echo /usr/lib/security
}
[[ "$MYMFA" == 1 ]] || hd_log_note "myMFA : non demandé (--mymfa pour l'installer)"
if [[ "$MYMFA" == 1 ]]; then
    plan_step mymfa \
        "Mots de passe et codes 2FA dans le lanceur (:mdp, :2fa), coffre ouvert à la connexion." \
        "Passwords and 2FA codes in the launcher (:mdp, :2fa), vault opened at login."
    if mymfa_ready && mymfa_answers; then
        hd_ok "$(t "déjà installé :" "already installed:") $(mymfa_bin)"
        hd_log_note "myMFA : déjà installé ($(mymfa_bin)), répond"
    else
        if mymfa_ready; then
            hd_warn "$(t "myMFA installé mais le démon ne répond pas : installation refaite" "myMFA installed but the daemon does not answer: installing again")"
            hd_log_note "myMFA : $(mymfa_bin) installé, démon muet même après relecture du bus et démarrage de l'unit — réinstallation ; $( "$(mymfa_bin)" status 2>&1 | tail -1 )"
        elif [[ -n "$(mymfa_bin)" ]]; then
            hd_warn "$(t "myMFA présent mais pas enregistré auprès de D-Bus : installation à refaire" "myMFA present but not registered with D-Bus: install again")"
            hd_log_note "myMFA : $(mymfa_bin) sans activation D-Bus, réinstallation"
        fi
        MYMFA_OK=0
        if [[ -n "${HYPRDESK_MYMFA_SRC:-}" ]] && [[ -d "$MYMFA_SRC/linux" ]]; then
            hd_ok "$(t "sources locales :" "local sources:") $MYMFA_SRC"
            MYMFA_OK=1
        elif [[ -d "$MYMFA_SRC/.git" ]]; then
            if hd_run "$(t "mise à jour des sources" "updating the sources") ($MYMFA_REF)" \
                env GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=8" \
                bash -c "git -C '$MYMFA_SRC' fetch -q --depth 1 origin '$MYMFA_REF' && git -C '$MYMFA_SRC' checkout -q FETCH_HEAD"; then
                MYMFA_OK=1
            fi
        else
            # Dépôt public : le premier accès qui marche (HTTPS, SSH, gh).
            read -r MYMFA_HOW MYMFA_REPO <<< "$(mymfa_access)"
            if [[ -n "${MYMFA_REPO:-}" ]]; then
                mkdir -p "$(dirname "$MYMFA_SRC")"
                hd_log_note "myMFA : dépôt joint par $MYMFA_HOW ($MYMFA_REPO)"
                case "$MYMFA_HOW" in
                    gh) MYMFA_CLONE=(gh repo clone "$MYMFA_REPO" "$MYMFA_SRC" -- -q --depth 1 -b "$MYMFA_REF") ;;
                    https) MYMFA_CLONE=(env GIT_TERMINAL_PROMPT=0 git clone -q --depth 1 -b "$MYMFA_REF" -- "$MYMFA_REPO" "$MYMFA_SRC") ;;
                    *) MYMFA_CLONE=(env GIT_SSH_COMMAND="ssh -o BatchMode=yes" git clone -q --depth 1 -b "$MYMFA_REF" -- "$MYMFA_REPO" "$MYMFA_SRC") ;;
                esac
                if hd_run "$(t "téléchargement des sources" "downloading the sources") ($MYMFA_REF)" "${MYMFA_CLONE[@]}"; then
                    MYMFA_OK=1
                fi
            else
                hd_warn "$(t "dépôt de myMFA inaccessible : étape sautée" "myMFA repository unreachable: step skipped")"
                hd_hint "$(t "un accès réseau au dépôt $MYMFA_GH, ou HYPRDESK_MYMFA_SRC=<copie des sources>, puis relancer" "network access to the $MYMFA_GH repository, or HYPRDESK_MYMFA_SRC=<copy of the sources>, then run again")"
                hd_log_note "myMFA : dépôt public $MYMFA_GH inaccessible (HTTPS, SSH, gh absent ou non connecté) — étape sautée"
            fi
        fi
        # Sources téléchargées : au commit épinglé par versions.sh, sinon rien
        # n'est compilé ni installé (son module PAM finit en root, MLG-154).
        if [[ "$MYMFA_OK" == 1 ]] && [[ -z "${HYPRDESK_MYMFA_SRC:-}" ]] \
            && ! hyprdesk_check_commit "$MYMFA_SRC" "$MYMFA_COMMIT" myMFA; then
            MYMFA_OK=0
            hd_warn "$(t "myMFA non installé : le reste continue sans lui" "myMFA not installed: the rest goes on without it")"
        fi
        if [[ "$MYMFA_OK" == 1 ]]; then
            # Son propre script : compilation, binaire, unit, activation D-Bus, démon.
            if hd_run "$(t "compilation et installation de myMFA" "building and installing myMFA")" \
                bash "$MYMFA_SRC/linux/scripts/installer.sh"; then
                MYMFA_NEW=1
                hd_ok "$(t "installé :" "installed:") $BIN_DIR/mymfa"
            elif mymfa_ready && mymfa_answers; then
                # Installé, seul son contrôle final a échoué (démon pas encore
                # joignable) : remis en route ici, l'étape est réussie.
                MYMFA_NEW=1
                hd_ok "$(t "installé, démon remis en route :" "installed, daemon restarted:") $BIN_DIR/mymfa"
                hd_log_note "myMFA : installer.sh a échoué sur le démon, qui répond après relecture du bus et démarrage de l'unit"
            else
                hd_warn "$(t "myMFA ne s'est pas installé : le reste continue sans lui" "myMFA did not install: the rest goes on without it")"
                hd_hint "$(t "le détail (réponse du démon, journal de l'unit) est dans" "details (daemon answer, unit journal) in") $HD_LOG"
                hd_log_note "myMFA : échec de linux/scripts/installer.sh (voir ci-dessus)"
            fi
        fi
    fi
    # Module PAM : le coffre s'ouvre à la connexion (l'écran de connexion de
    # hyprdesk pose ses lignes dans /etc/pam.d/greetd quand il le trouve).
    # Compilé depuis les sources vérifiées ci-dessus (commit épinglé), puis
    # posé en root, propriété de root ; sa livraison par un paquet signé
    # reste à faire (MLG-154).
    PAM_LIB="$MYMFA_SRC/linux/target/release/libpam_mymfa.so"
    PAM_DEST="$(pam_dir)/pam_mymfa.so"
    PAM_SRC_OK=1
    if [[ -z "${HYPRDESK_MYMFA_SRC:-}" ]] && [[ -d "$MYMFA_SRC/.git" ]] \
        && ! hyprdesk_check_commit "$MYMFA_SRC" "$MYMFA_COMMIT" "myMFA (PAM)"; then
        PAM_SRC_OK=0
    fi
    if [[ "$PAM_SRC_OK" == 1 ]] && [[ -n "$(mymfa_bin)" ]] && [[ -f "$PAM_LIB" ]] && ! cmp -s "$PAM_LIB" "$PAM_DEST"; then
        if hd_sudo_ready "$(t "installer le module PAM de myMFA" "install the myMFA PAM module")" \
            && hd_run "$(t "module PAM" "PAM module") ($PAM_DEST)" hyprdesk_root install -D -o root -g root -m0755 "$PAM_LIB" "$PAM_DEST"; then
            hd_ok "$(t "coffre ouvert à la connexion (avec l'écran de connexion de Kinesis)" "vault opened at login (with the Kinesis login screen)")"
        else
            hd_warn "$(t "module PAM non installé : le coffre se déverrouillera à la main" "PAM module not installed: the vault will be unlocked by hand")"
        fi
    elif [[ -f "$PAM_DEST" ]]; then
        hd_ok "$(t "module PAM en place :" "PAM module in place:") $PAM_DEST"
    fi
fi

# -- Hyprbars ------------------------------------------------------------------------
# Barres de titre des fenêtres en plein bureau : plugin de Hyprland
# (hyprwm/hyprland-plugins) compilé par hyprpm contre la version de Hyprland
# qui tourne. Pas de « hyprpm enable » : hyprdesk le charge lui-même en plein
# bureau et le décharge en sortant (src/hyprbars.rs).
hyprbars_so() {
    local f
    for f in /var/cache/hyprpm/"${USER:-$(id -un)}"/hyprland-plugins/hyprbars.so \
             /usr/lib/hyprland/plugins/hyprbars.so /usr/lib/hyprland/plugins/libhyprbars.so \
             /usr/lib/hyprland-plugins/hyprbars.so /usr/lib64/hyprland/plugins/hyprbars.so \
             /usr/local/lib/hyprland/plugins/hyprbars.so "$HOME/.local/share/hyprland/plugins/hyprbars.so"; do
        [[ -f "$f" ]] && { echo "$f"; return; }
    done
}
if [[ "$HYPRBARS" == 1 ]]; then
    plan_step hyprbars \
        "Barres de titre des fenêtres en plein bureau (plugin Hyprland compilé par hyprpm, 2 à 5 min)." \
        "Window title bars in full desktop (Hyprland plugin built by hyprpm, 2 to 5 min)."
    if [[ -n "$(hyprbars_so)" ]]; then
        hd_ok "$(t "déjà installé :" "already installed:") $(hyprbars_so)"
    elif [[ -z "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
        hd_warn "$(t "hors d'une session Hyprland : hyprpm compile contre la version qui tourne, étape sautée" "outside a Hyprland session: hyprpm builds against the running version, step skipped")"
    else
        HB_PM="$(hyprdesk_pm)"
        HB_OK=1
        # hyprpm (paquet à part sur Arch) et de quoi compiler les plugins.
        if ! command -v hyprpm >/dev/null 2>&1 || ! command -v cmake >/dev/null 2>&1 \
            || ! command -v meson >/dev/null 2>&1 || ! command -v cpio >/dev/null 2>&1; then
            HB_PKGS=()
            for p in hyprpm cmake meson cpio; do
                command -v "$p" >/dev/null 2>&1 && continue
                n="$(hyprdesk_pkg_name "$HB_PM" "$p")"
                [[ -n "$HB_PM" ]] && hyprdesk_pkg_available "$HB_PM" "$n" && HB_PKGS+=("$n")
            done
            if ((${#HB_PKGS[@]} > 0)); then
                hd_sudo_ready "$(t "installer ${HB_PKGS[*]}" "install ${HB_PKGS[*]}")" \
                    && hd_run "$(t "paquets" "packages") ${HB_PKGS[*]}" hyprdesk_install_packages "$HB_PM" "${HB_PKGS[@]}" || HB_OK=0
            fi
            command -v hyprpm >/dev/null 2>&1 || { HB_OK=0; hd_warn "$(t "hyprpm introuvable (ni installé, ni dans les dépôts) : étape sautée" "hyprpm not found (not installed, not in the repositories): step skipped")"; }
        fi
        if [[ "$HB_OK" == 1 ]]; then
            # hyprpm appelle sudo (ou doas) lui-même, plusieurs fois, pour écrire
            # dans /var/cache/hyprpm : au premier plan (HYPRDESK_VERBOSE), une
            # invite de mot de passe reste visible au lieu d'être effacée par
            # l'animation ; jeton sudo redemandé avant chaque appel et entretenu
            # pendant l'étape. Ses questions [Y/n] sont posées à l'utilisateur
            # (plus de « yes | » qui les acceptait d'office, MLG-154) : sans
            # terminal, l'étape est sautée.
            hb_keep=""
            if [[ "$(id -u)" != 0 ]] && command -v sudo >/dev/null 2>&1; then
                (while sleep 45; do sudo -n true 2>/dev/null || exit; done) &
                hb_keep=$!
            fi
            # Au premier plan, l'entrée reliée au terminal (hd_run la ferme) :
            # l'utilisateur répond lui-même aux questions de hyprpm.
            hb_hyprpm() { # hb_hyprpm <libellé> <arguments de hyprpm…>
                local label="$1" rc=0; shift
                # hyprpm appelle sudo lui-même : au terminal, même sous pkexec.
                HYPRDESK_ROOT_VIA=sudo hd_sudo_ready "$label" || return 1
                hd_info "$label"
                printf '\n### %s — %s\n$ hyprpm %s\n' "$(date +%T)" "$label" "$*" >>"$HD_LOG"
                hyprpm "$@" > >(tee -a "$HD_LOG") 2>&1 || rc=$?
                if [[ "$rc" == 0 ]]; then hd_ok "$label"; else hd_ko "$label"; fi
                return "$rc"
            }
            HB_REPO=https://github.com/hyprwm/hyprland-plugins
            # Révision : celle de versions.sh si elle est fixée, sinon le commit
            # que les commit_pins (SHA) du dépôt de hyprwm associent au
            # Hyprland qui tourne.
            HB_ADD=(add "$HB_REPO")
            [[ -n "${HYPRLAND_PLUGINS_REV:-}" ]] && HB_ADD+=("$HYPRLAND_PLUGINS_REV")
            if [[ ! -t 0 ]]; then
                hd_warn "$(t "sans terminal : hyprpm pose des questions, étape sautée" "no terminal: hyprpm asks questions, step skipped")"
            else
                hb_hyprpm "$(t "en-têtes de Hyprland (hyprpm update)" "Hyprland headers (hyprpm update)")" update || true
                if [[ -z "$(hyprbars_so)" ]]; then
                    hb_hyprpm "$(t "compilation des plugins (hyprpm add hyprland-plugins)" "building the plugins (hyprpm add hyprland-plugins)")" "${HB_ADD[@]}" \
                        || { [[ -z "$(hyprbars_so)" ]] \
                             && hb_hyprpm "$(t "nouvel essai (hyprpm add)" "second try (hyprpm add)")" "${HB_ADD[@]}"; } || true
                fi
            fi
            [[ -n "$hb_keep" ]] && kill "$hb_keep" 2>/dev/null
            if [[ -n "$(hyprbars_so)" ]]; then
                hd_ok "$(t "installé :" "installed:") $(hyprbars_so)"
                hd_note "$(t "à activer dans Réglages → Bureau (barres de titre en plein bureau)" "turn it on in Settings → Desktop (title bars in full desktop)")"
                # ABI de Hyprland compilée : update.sh recompile quand elle change.
                mkdir -p "${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk"
                hyprdesk_hyprland_abi > "${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk/hyprbars-hyprland" || true
            else
                hd_warn "$(t "Hyprbars ne s'est pas installé : le reste continue sans lui" "Hyprbars did not install: the rest goes on without it")"
                hd_hint "$(t "à la main, dans un terminal (hyprpm demande le mot de passe) : hyprpm update && hyprpm add https://github.com/hyprwm/hyprland-plugins" "by hand, in a terminal (hyprpm asks for the password): hyprpm update && hyprpm add https://github.com/hyprwm/hyprland-plugins")"
            fi
        fi
    fi
fi

if [[ -n "$LANG_CHOICE" ]]; then
    plan_step language
    "$BIN" config set language "$LANG_CHOICE" >>"$HD_LOG" 2>&1
    hd_ok "$(t "Kinesis en :" "Kinesis in:") $LANG_CHOICE"
fi

if [[ -n "$KEYBOARD" ]]; then
    if ((KINESIS)); then
        plan_step keyboard "rangé dans kinesis.db." "stored in kinesis.db."
    else
        plan_step keyboard \
            "inputs.lua, chargé par hyprland.lua." "inputs.lua, loaded by hyprland.lua."
    fi
    HD_HINT="$(t "disposition ou variante inconnue : localectl list-x11-keymap-layouts (et -variants <disposition>)" \
                 "unknown layout or variant: localectl list-x11-keymap-layouts (and -variants <layout>)")"
    IFS=: read -r KB_LAYOUT KB_VARIANT KB_OPTIONS <<< "$KEYBOARD"
    if ((KINESIS)); then
        KB_JSON="$(mktemp --suffix=.json)"
        kinesis_clavier "$KB_LAYOUT" "${KB_VARIANT:-}" "${KB_OPTIONS:-}" > "$KB_JSON"
        hd_run "$(t "clavier" "keyboard") $KB_LAYOUT${KB_VARIANT:+ ($KB_VARIANT)}" "$KINESIS_DOSSIER/kinesis" config apply "$KB_JSON"
        rm -f -- "$KB_JSON"
    else
        hd_run "$(t "clavier" "keyboard") $KB_LAYOUT${KB_VARIANT:+ ($KB_VARIANT)}" "$BIN" keyboard "$KB_LAYOUT" "${KB_VARIANT:-}" "${KB_OPTIONS:-}"
    fi
    # inputs.lua n'agit que si hyprland.lua le charge.
    if ((!KINESIS)) && [[ -f "$HYPR_CONF" ]] && [[ -f "$CONFIG_DIR/inputs.lua" ]] && ! grep -qE '^[[:space:]]*require\("inputs"\)' "$HYPR_CONF"; then
        backup clavier
        printf '\n-- hyprdesk : clavier et souris (Réglages → Clavier et souris ; écrit par scripts/install.sh)\nrequire("inputs")\n' >> "$HYPR_CONF"
        hd_ok "$(t "require(\"inputs\") ajouté à hyprland.lua" "require(\"inputs\") added to hyprland.lua")"
    fi
    if [[ "$SYSTEM_KEYBOARD" == 1 ]]; then
        if command -v localectl >/dev/null 2>&1; then
            if hd_sudo_ready "$(t "changer le clavier du système" "change the system keyboard")" \
                && hyprdesk_root localectl set-x11-keymap "$KB_LAYOUT" "" "${KB_VARIANT:-}" "${KB_OPTIONS:-}" >>"$HD_LOG" 2>&1; then
                hd_ok "$(t "clavier du système :" "system keyboard:") $KB_LAYOUT ${KB_VARIANT:-}"
            else
                hd_warn "$(t "clavier du système non modifié (localectl)" "system keyboard unchanged (localectl)")"
            fi
        else
            hd_warn "$(t "localectl absent : clavier du système non modifié" "no localectl: system keyboard unchanged")"
        fi
    fi
fi

# -- Dépendances facultatives ----------------------------------------------------------
plan_step optional \
    "Une absente rend seulement sa fonction inopérante ; celles des dépôts peuvent être installées ici." \
    "A missing one only disables its feature; those in the repositories can be installed here."
PM="$(hyprdesk_pm)"
# « || true » : sans helper AUR, AUR reste vide et on continue.
# shellcheck disable=SC2015
AUR="$( [[ "$PM" == pacman ]] && hyprdesk_aur_helper || true)"
# La table packaging/dependances.tsv (MLG-442), source unique que doctor et
# les paquets suivent : sondée ici, sans dépendre du binaire en place.
# OPT_PKGS (installables depuis les dépôts), OPT_MANUAL (hors des dépôts) et
# OPT_NUM (choix par numéros) : scripts/deps.sh, hyprdesk_optdeps_scan.
"$BIN" doctor >>"$HD_LOG" 2>&1 || true
# Ceux des widgets d'abord, sans autre question : choisis dans l'assistant ou
# par --widget-deps (MLG-645). Refusés : absents de la liste qui suit.
if [[ "$WIDGET_DEPS" == 1 ]]; then
    HYPRDESK_DEPS_ONLY="$HYPRDESK_WIDGET_DEPS" hyprdesk_optdeps_scan "$PM"
    hyprdesk_optdeps_offer all "$PM" \
        || hd_warn "$(t "programmes des widgets non installés : le reste continue sans eux" "widget programs not installed: the rest goes on without them")"
elif [[ "$WIDGET_DEPS" == 0 ]]; then
    HYPRDESK_DEPS_SKIP="$HYPRDESK_WIDGET_DEPS"
fi
DOCTOR="$(hyprdesk_optdeps_count)"
hyprdesk_optdeps_scan "$PM"
if ((${#OPT_PKGS[@]} == 0 && ${#OPT_MANUAL[@]} == 0)); then
    hd_ok "$(t "toutes présentes" "all present") (${DOCTOR:-?})"
elif ((${#OPT_PKGS[@]} == 0)); then
    hd_info "${DOCTOR:-?} $(t "présentes ; les autres ne sont pas dans les dépôts de $PM" "present; the others are not in the $PM repositories")"
else
    hd_info "${DOCTOR:-?} $(t "présentes ; installables :" "present; installable:") $C_BOLD${OPT_PKGS[*]}$C_RESET"
    if hyprdesk_optdeps_offer "$OPT_DEPS" "$PM"; then
        if ((${#OPT_CHOSEN[@]} > 0)); then
            DOCTOR="$(hyprdesk_optdeps_count)"
            hd_ok "${DOCTOR:-?} $(t "présentes désormais" "present now")"
        fi
    else
        hd_warn "$(t "installation incomplète : le reste continue sans elles" "install incomplete: the rest goes on without them")"
    fi
fi
# Relevé à jour pour le bilan, ceux des widgets refusés compris.
if ((${#OPT_CHOSEN[@]} > 0)) || [[ -n "${HYPRDESK_DEPS_SKIP:-}" ]]; then
    HYPRDESK_DEPS_SKIP=""
    hyprdesk_optdeps_scan "$PM" >/dev/null
fi
# Ce que ce relevé change pour la suite.
has_cmd() { command -v "$1" >/dev/null 2>&1; }
hyprdesk_greeter_probe "$PM"
printf '   %s%s%s\n' "$C_GREY" "$(t "Pour la suite :" "Next:")" "$C_RESET"
case "$HYPRDESK_GREETER" in
    ready) hd_note "$I_OK $(t "greetd présent : l'écran de connexion de Kinesis est possible (étape « Écran de connexion »)" "greetd present: the Kinesis login screen is possible (“Login screen” step)")" ;;
    installable) hd_note "$I_DOT $(t "écran de connexion de Kinesis : demande greetd (installé seulement si vous le choisissez)" "Kinesis login screen: needs greetd (installed only if you choose it)")" ;;
    *) hd_note "$I_DOT $(t "écran de connexion de Kinesis : non proposé," "Kinesis login screen: not offered,") $HYPRDESK_GREETER_WHY" ;;
esac
((${#OPT_PKGS[@]} + ${#OPT_MANUAL[@]} > 0)) \
    && hd_note "$I_DOT $(t "fonctions encore inopérantes : leurs dépendances restent dans « Ce qu'il reste à faire »" "features still off: their dependencies stay in “What is left to do”")"

# -- Supervision -------------------------------------------------------------------------
# `hyprdesk start` tient le démon et le relance après un plantage, avec ou sans
# systemd (MLG-626). hyprland.lua le lance ; l'unit systemd ne reste que pour
# une session sans cette ligne, ou dont la ligne, écrite à la main, la démarre.
# La session de Kinesis lance elle-même le bureau, et son paquet déclare le
# portail : rien à faire ici.
UNIT=0
SYSTEMD_USER=0
if hyprdesk_systemd_user; then SYSTEMD_USER=1; fi
if ((!KINESIS)); then
START_CMD="hl.exec_cmd(\"$BIN start\")"
START_STATE="$(demarrage_etat "$HYPR_CONF" "$START_CMD")"
case "$START_STATE" in
    absent | utilisateur) UNIT=1 ;;
    ancien | vide) [[ "$AUTOSTART" == 1 ]] || UNIT=1 ;;
esac
plan_step service \
    "hyprdesk start relance Kinesis s'il s'arrête, avec ou sans systemd." \
    "hyprdesk start restarts Kinesis if it stops, with or without systemd."
HD_HINT="$(t "Kinesis ne démarre pas : hyprdesk logs -n 50" "Kinesis does not start: hyprdesk logs -n 50")"
# Le portail et LYRA ne démarrent plus par l'unit de hyprdesk.
rm -f "$UNIT_DIR/hyprdesk.service.d/portail.conf" "$UNIT_DIR/hyprdesk.service.d/lyra.conf"
# Agent polkit posé seul avant (packaging/polkit, MLG-461) : le démon tient
# désormais l'agent, son service s'efface, jamais deux agents à la fois.
if [[ -f "$UNIT_DIR/hyprdesk-polkit.service" ]]; then
    systemctl --user disable --now hyprdesk-polkit.service >/dev/null 2>&1 || true
    rm -f "$UNIT_DIR/hyprdesk-polkit.service"
    hd_note "$(t "agent polkit seul (hyprdesk-polkit.service) retiré : le démon le lance désormais" "standalone polkit agent (hyprdesk-polkit.service) removed: the daemon runs it from now on")"
fi
if ((UNIT && SYSTEMD_USER)); then
    # Paquet : ExecStart sur /usr/bin/hyprdesk (comme l'unit du paquet), pas
    # sur une copie de ~/.local/bin. Surcharges locales (hyprdesk.service.d) :
    # jamais écrasées.
    mkdir -p "$UNIT_DIR"
    if [[ "${FROM_SOURCE:-0}" == 1 ]]; then
        install -m644 assets/hyprdesk.service "$UNIT_DIR/hyprdesk.service"
    else
        sed -e 's#%h/\.local/bin/hyprdesk#/usr/bin/hyprdesk#' assets/hyprdesk.service > "$UNIT_DIR/hyprdesk.service"
        chmod 644 "$UNIT_DIR/hyprdesk.service"
    fi
    systemctl --user daemon-reload
    systemctl --user enable hyprdesk.service >/dev/null 2>&1
    hd_ok "$(t "service systemd gardé : hyprland.lua ne lance pas hyprdesk start" "systemd service kept: hyprland.lua does not run hyprdesk start")"
elif ((UNIT)); then
    hd_warn "$(t "rien ne lancera Kinesis à la connexion ; à ajouter dans hl.on(\"hyprland.start\", …) :" "nothing will start Kinesis at login; add inside hl.on(\"hyprland.start\", …):")"
    hd_cmd "$START_CMD"
else
    hd_ok "$(t "Kinesis se relance lui-même, sans service systemd" "Kinesis restarts itself, without a systemd service")"
fi

# -- Backend de portail -------------------------------------------------------------------
# Le socle du backend (MLG-384) : hyprdesk-portal tient le nom du backend sur
# le bus de session, qui le lance à la première demande ; redémarrer ou mettre
# à jour le démon ne le coupe pas.
plan_step portal \
    "hyprdesk-portal tient le nom du backend ; les interfaces servies par Kinesis s'y branchent." \
    "hyprdesk-portal holds the backend name; Kinesis's portal interfaces plug into it."
# L'unit des versions d'avant (MLG-627) : retirée sans arrêter le socle, une
# demande peut être en cours. Le démon le relance à son démarrage.
if [[ -f "$UNIT_DIR/hyprdesk-portal.service" ]]; then
    systemctl --user disable hyprdesk-portal.service >/dev/null 2>&1 || true
    rm -f "$UNIT_DIR/hyprdesk-portal.service"
    if ((SYSTEMD_USER)); then systemctl --user daemon-reload; fi
fi
# L'activation D-Bus : la copie du paquet est en /usr/share (Exec sur
# /usr/bin) ; en source, la copie de l'utilisateur, Exec sur le compagnon
# en place. Jamais les deux : la copie utilisateur masque celle du système.
DBUS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/dbus-1/services"
if [[ "${FROM_SOURCE:-0}" == 1 ]]; then
    mkdir -p "$DBUS_DIR"
    sed -e "s#Exec=/usr/bin/hyprdesk-portal#Exec=$BIN_DIR/hyprdesk-portal#" \
        assets/hyprdesk-portal.dbus.service \
        > "$DBUS_DIR/org.freedesktop.impl.portal.desktop.hyprdesk.service"
elif [[ -e /usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.hyprdesk.service ]]; then
    # Reste d'une compilation ou du portail seul : il nommerait un binaire
    # absent, et l'unit retirée ci-dessus. Plus aucun portail ne démarrerait.
    rm -f "$DBUS_DIR/org.freedesktop.impl.portal.desktop.hyprdesk.service"
fi
# La déclaration du backend auprès du portail : copie du paquet en /usr/share
# ; sinon, copie de l'utilisateur (données) ou copie système par root.
PORTALS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/xdg-desktop-portal/portals"
if [[ -e /usr/share/xdg-desktop-portal/portals/hyprdesk.portal ]]; then
    hd_ok "$(t "déclaration du backend déjà posée par le paquet" "backend declaration already installed by the package")"
elif [[ "${FROM_SOURCE:-0}" != 1 ]] \
    && hd_sudo_ready "$(t "déclarer le backend au portail" "declare the backend to the portal")" \
    && hd_run "$(t "déclaration du backend" "backend declaration") (/usr/share/xdg-desktop-portal/portals)" \
        hyprdesk_root install -D -o root -g root -m0644 assets/hyprdesk.portal \
        /usr/share/xdg-desktop-portal/portals/hyprdesk.portal; then
    hd_ok "$(t "backend déclaré : org.freedesktop.impl.portal.desktop.hyprdesk" \
               "backend declared: org.freedesktop.impl.portal.desktop.hyprdesk")"
    # La copie du portail seul (packaging/portal, MLG-462), sans Wallpaper,
    # passerait devant celle du système : retirée.
    if [[ "$(head -n1 "$PORTALS_DIR/hyprdesk.portal" 2>/dev/null)" == "# hyprdesk-portal seul"* ]]; then
        rm -f "$PORTALS_DIR/hyprdesk.portal"
    fi
else
    mkdir -p "$PORTALS_DIR"
    install -m644 assets/hyprdesk.portal "$PORTALS_DIR/hyprdesk.portal"
    hd_ok "$(t "backend déclaré dans" "backend declared in") ${PORTALS_DIR/#$HOME/\~}"
fi
hd_ok "$(t "backend de portail installé, lancé par D-Bus" "portal backend installed, started by D-Bus")"
fi # sans Kinesis

if ((KINESIS)); then
    if hyprdesk_session_kinesis; then
        # Le superviseur reste, le bureau repart avec les programmes neufs ;
        # Kinesis, lui, garde les fenêtres jusqu'à la prochaine connexion.
        # `restart` rend la main avant que le bureau réponde : l'attendre, sinon
        # le bilan le dit en panne.
        # shellcheck disable=SC2329,SC2317
        relancer_kinesis() {
            "$BIN" restart || return 1
            sleep 1
            for _ in $(seq 1 20); do
                "$BIN" status >/dev/null 2>&1 && return 0
                sleep 0.5
            done
            return 1
        }
        hd_run "$(t "redémarrage du bureau" "restarting the desktop")" relancer_kinesis \
            || hd_warn "$(t "le bureau reprendra la nouvelle version à la prochaine connexion" "the desktop takes the new version at next login")"
    fi
elif [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
    # Le socle et le portail ne sont pas relancés ici : le démon, à son
    # démarrage, relance un hyprdesk-portal remplacé d'abord, puis
    # xdg-desktop-portal, sans demande en cours (MLG-439).
    # Le superviseur lancé depuis $BIN reste en place, et avec lui une prise
    # en main par VNC : seul le démon est relancé. Un autre (ancienne unit,
    # autre copie du programme) s'arrête, puis Hyprland lance le bon.
    # shellcheck disable=SC2329,SC2317
    relancer() {
        local sup='(^|/)hyprdesk( .*)? start$'
        if ((UNIT && SYSTEMD_USER)); then
            import_session_env
            systemctl --user restart hyprdesk.service
            return
        fi
        if systemctl --user -q is-active hyprdesk.service 2>/dev/null; then
            systemctl --user stop hyprdesk.service
        elif pgrep -u "$(id -u)" -f "^$BIN( .*)? start\$" >/dev/null && "$BIN" restart >/dev/null 2>&1; then
            return 0
        fi
        pkill -u "$(id -u)" -f "$sup" 2>/dev/null || true
        for _ in $(seq 1 30); do
            pgrep -u "$(id -u)" -f "$sup" >/dev/null || break
            sleep 0.5
        done
        hyprctl dispatch "hl.dsp.exec_cmd(\"$BIN start\")" >/dev/null
    }
    # Passée par nom à hd_run juste après.
    # shellcheck disable=SC2329,SC2317
    wait_ready() {
        relancer || return 1
        sleep 1
        for _ in $(seq 1 20); do
            "$BIN" status >/dev/null 2>&1 && return 0
            sleep 0.5
        done
        return 1
    }
    hd_run "$(t "démarrage de Kinesis" "starting Kinesis")" wait_ready \
        || hd_warn "$(t "Kinesis ne répond pas encore : voir le bilan" "Kinesis does not answer yet: see the report")"
else
    hd_info "$(t "hors d'une session Hyprland : Kinesis démarrera à la prochaine connexion" \
                 "outside a Hyprland session: Kinesis starts at next login")"
fi

# -- Agent polkit (MLG-703) ----------------------------------------------------------------
# polkit n'accepte qu'un agent par session, le premier inscrit : un autre
# (polkit-kde, hyprpolkitagent…) laissait celui de hyprdesk « occupé ». Ses
# lancements sont coupés là où ils sont (hyprland.lua et ce qu'il charge,
# services --user), puis il s'arrête si celui de hyprdesk attend la place ;
# la désinstallation les remet (polkit-take, dans le dossier d'état).
if [[ "$POLKIT_TAKE" == 1 ]]; then
    plan_step polkit \
        "Un seul agent par session : celui de Kinesis demande les mots de passe d'administration." \
        "One agent per session: the Kinesis one asks for administrator passwords."
    POLKIT_OK=1
    POLKIT_OUT="$("$BIN" polkit-take 2>&1)" || POLKIT_OK=0
    printf '%s\n' "$POLKIT_OUT" >>"$HD_LOG"
    while IFS= read -r l; do
        [[ -n "$l" ]] || continue
        l="${l#hyprdesk polkit-take : }"
        if [[ "$POLKIT_OK" == 1 ]]; then hd_ok "$l"; else hd_warn "$l"; fi
    done <<< "$POLKIT_OUT"
    [[ "$POLKIT_OK" == 1 ]] \
        || hd_hint "$(t "ce qui lance encore un autre agent : hyprdesk polkit-take --dry-run" "what still starts another agent: hyprdesk polkit-take --dry-run")"
fi

if [[ "$AUTOSTART" == 1 ]]; then
    plan_step autostart \
        "Une ligne dans hyprland.lua, la même avec systemd, OpenRC ou un autre." \
        "One line in hyprland.lua, the same with systemd, OpenRC or another one."
    if [[ ! -f "$HYPR_CONF" ]]; then
        hd_warn "$(t "hyprland.lua absent" "hyprland.lua missing")"
        hd_hint "$(t "ajoutez dans hl.on(\"hyprland.start\", …) :" "add inside hl.on(\"hyprland.start\", …):")"
        hd_cmd "$START_CMD"
    elif [[ "$START_STATE" == bon ]]; then
        hd_ok "$(t "déjà en place" "already set")"
    elif [[ "$START_STATE" == utilisateur ]]; then
        hd_ok "$(t "votre ligne démarre hyprdesk.service : gardée, elle marche encore" "your line starts hyprdesk.service: kept, it still works")"
        hd_note "$(t "la nouvelle forme, sans systemd :" "the new form, without systemd:")"
        hd_cmd "$START_CMD"
    else
        backup demarrage
        demarrage_poser "$HYPR_CONF" "$START_CMD" > "$HYPR_CONF.hyprdesk-tmp" \
            && mv -f "$HYPR_CONF.hyprdesk-tmp" "$HYPR_CONF"
        if [[ "$START_STATE" == ancien ]]; then
            hd_ok "$(t "ligne remplacée : hyprdesk start, sans systemd" "line replaced: hyprdesk start, without systemd")"
        else
            hd_ok "$(t "ajouté à hyprland.lua" "added to hyprland.lua")"
        fi
    fi
fi

# L'unit des versions d'avant s'en va en dernier, la ligne en place : une
# installation interrompue laisse toujours de quoi démarrer.
if ((!KINESIS && !UNIT)) && [[ -f "$HYPR_CONF" ]] && grep -v '^[[:space:]]*--' "$HYPR_CONF" | grep -F -- "$START_CMD" >/dev/null; then
    if ((SYSTEMD_USER)); then
        systemctl --user disable hyprdesk.service >/dev/null 2>&1 || true
    fi
    if ((SYSTEMD_USER)) && [[ "${FROM_SOURCE:-0}" == 1 ]] && UNIT_AUTRE="$(demarrage_unite_autre "$BIN")"; then
        # Un paquet installé à côté de la compilation : son unit lancerait
        # l'autre version. La nôtre reste devant, désactivée.
        mkdir -p "$UNIT_DIR"
        install -m644 assets/hyprdesk.service "$UNIT_DIR/hyprdesk.service"
        hd_note "$(t "$UNIT_AUTRE lance une autre version : hyprdesk.service, désactivé, vise $BIN" "$UNIT_AUTRE starts another version: hyprdesk.service, disabled, points to $BIN")"
    else
        rm -f "$UNIT_DIR/hyprdesk.service"
    fi
    if [[ ! -e "$UNIT_DIR/hyprdesk.service" && -d "$UNIT_DIR/hyprdesk.service.d" ]] && ! rmdir "$UNIT_DIR/hyprdesk.service.d" 2>/dev/null; then
        hd_note "$(t "réglages gardés mais sans effet : $UNIT_DIR/hyprdesk.service.d (une variable se pose par hl.env dans hyprland.lua)" "settings kept but no longer used: $UNIT_DIR/hyprdesk.service.d (set a variable with hl.env in hyprland.lua)")"
    fi
    if ((SYSTEMD_USER)); then systemctl --user daemon-reload; fi
fi

LOCK_CMD="$BIN lock"
# Raccourcis rangés par hyprdesk dans binds.lua (MLG-111) : cherchés dans les
# deux fichiers, la ligne ajoutée va dans binds.lua s'il existe.
BINDS_CONF="$(dirname "$HYPR_CONF")/binds.lua"
LOCK_FILES=("$HYPR_CONF")
[[ -f "$BINDS_CONF" ]] && LOCK_FILES+=("$BINDS_CONF")
LOCK_TARGET="$HYPR_CONF"
[[ -f "$BINDS_CONF" ]] && LOCK_TARGET="$BINDS_CONF"
# Raccourci SUPER + L : « mainMod .. " + L" » ou « "SUPER + L" ».
LOCK_KEY_RE='hl\.bind\((mainMod[[:space:]]*\.\.[[:space:]]*"[[:space:]]*\+[[:space:]]*L"|"SUPER[[:space:]]*\+[[:space:]]*L")'
if [[ "$LOCK_KEY" == 1 ]]; then
    plan_step lockkey
    if [[ ! -f "$HYPR_CONF" ]]; then
        hd_warn "$(t "hyprland.lua absent ; à ajouter :" "hyprland.lua missing; to add:")"
        hd_cmd "hl.bind(\"SUPER + L\", hl.dsp.exec_cmd(\"$LOCK_CMD\"))"
    elif grep -Eq "$LOCK_KEY_RE.*hyprdesk lock" "${LOCK_FILES[@]}"; then
        hd_ok "$(t "déjà en place" "already set")"
    elif grep -Eq "$LOCK_KEY_RE.*exec_cmd\(\"hyprlock\"\)" "${LOCK_FILES[@]}"; then
        backup lock
        for f in "${LOCK_FILES[@]}"; do
            sed -E -i "/$LOCK_KEY_RE/ s#exec_cmd\(\"hyprlock\"\)#exec_cmd(\"$LOCK_CMD\")#" "$f"
        done
        hd_ok "$(t "hyprlock remplacé par hyprdesk lock" "hyprlock replaced by hyprdesk lock")"
    elif grep -Eq "$LOCK_KEY_RE" "${LOCK_FILES[@]}"; then
        hd_warn "$(t "SUPER + L sert déjà à autre chose : laissé tel quel" "SUPER + L is already used: left as is")"
    else
        backup lock
        printf '\n-- hyprdesk : verrouillage (écrit par scripts/install.sh)\nhl.bind("SUPER + L", hl.dsp.exec_cmd("%s"), { description = "hyprdesk : verrouiller" })\n' \
            "$LOCK_CMD" >> "$LOCK_TARGET"
        hd_ok "$(t "ajouté à $(basename "$LOCK_TARGET")" "added to $(basename "$LOCK_TARGET")")"
    fi
fi

if [[ "$REMOVE_HYPRPAPER" == 1 ]]; then
    plan_step hyprpaper \
        "Kinesis dessine lui-même le fond d'écran." "Kinesis draws the wallpaper itself."
    DONE_PAPER=0
    if [[ -f "$HYPR_CONF" ]] && grep -qE '^[[:space:]]*hl\.exec_cmd\(.*hyprpaper' "$HYPR_CONF"; then
        backup hyprpaper
        sed -E -i 's/^([[:space:]]*)(hl\.exec_cmd\(.*hyprpaper.*)$/\1-- \2 -- retiré : hyprdesk dessine le fond d'\''écran/' "$HYPR_CONF"
        hd_ok "$(t "lignes hyprpaper mises en commentaire" "hyprpaper lines commented out")"
        DONE_PAPER=1
    fi
    if systemctl --user is-enabled hyprpaper.service >/dev/null 2>&1; then
        systemctl --user disable --now hyprpaper.service >/dev/null 2>&1 || true
        hd_ok "$(t "hyprpaper.service désactivé" "hyprpaper.service disabled")"
        DONE_PAPER=1
    fi
    [[ "$DONE_PAPER" == 1 ]] || hd_ok "$(t "hyprpaper n'était pas lancé" "hyprpaper was not started")"
fi

# -- Écran de connexion ----------------------------------------------------------------
if [[ "$MODE" == full ]]; then
    plan_step greeter \
        "Installation complète : l'écran de Kinesis (greetd) à la place de GDM, SDDM…" \
        "Full install: the Kinesis screen (greetd) instead of GDM, SDDM…"
elif ((KINESIS)); then
    plan_step greeter \
        "Le gestionnaire de connexion en place reste ; il propose la session « kinesis_desktop »." \
        "The current login manager stays; it offers the “kinesis_desktop” session."
else
    plan_step greeter \
        "Dans la session courante : le gestionnaire de connexion en place reste." \
        "In the current session: the login manager in place stays."
fi
DM="$(hyprdesk_dm)"
GREETER_NEW=0
GREETER_REMPLACE=0
GREETER_RESTORED=0
GREETER_WHY=""
if hyprdesk_greeter_ours && [[ "$MODE" == hyprland && "$MODE_FROM" == explicit && "$GREETER_KEEP" != 1 ]]; then
    # Passage au mode « dans la session courante » : le gestionnaire d'avant revient
    # (greeter setup restore ne coupe greetd qu'une fois l'autre activé).
    GREETER=no
    ROOT_BIN="$(hyprdesk_root_bin || true)"
    if [[ -n "$ROOT_BIN" ]] && hd_sudo_ready "$(t "rendre le gestionnaire de connexion d'avant" "give back the previous login manager")" \
        && hd_run "$(t "retour au gestionnaire de connexion d'avant" "back to the previous login manager")" \
            hyprdesk_greeter_root "$ROOT_BIN" restore; then
        DM="$(hyprdesk_dm)"
        GREETER_RESTORED=1
        hd_ok "$(t "rendu :" "given back:") ${DM:-$(t "connexion en console" "console login")} $(t "(au prochain démarrage)" "(at next boot)")"
    else
        hd_warn "$(t "l'écran de Kinesis reste en place (voir le journal) ; à la main : sudo $BUREAU greeter setup restore" \
                     "the Kinesis login screen stays (see the log); by hand: sudo $BUREAU greeter setup restore")"
    fi
elif ((KINESIS)) && [[ "$MODE" == full && "$GREETER_KEEP" != 1 ]] && hyprdesk_greeter_perime; then
    # greetd est déjà là : sa configuration seule est refaite.
    hd_info "$(t "l'écran en place lance un programme d'avant : remplacé par KGreeter" "the current screen starts an earlier program: replaced with KGreeter")"
    GREETER=yes
    GREETER_REMPLACE=1
elif hyprdesk_greeter_ours; then
    hd_ok "$(t "déjà l'écran de Kinesis (greetd)" "already the Kinesis login screen (greetd)")"
    GREETER=no
elif [[ "$HYPRDESK_GREETER" == unavailable ]]; then
    GREETER_WHY="$HYPRDESK_GREETER_WHY"
    [[ "$GREETER" == yes ]] && hd_warn "$(t "--greeter demandé, mais" "--greeter asked, but") $GREETER_WHY"
    hd_info "$(t "non proposé :" "not offered:") $GREETER_WHY"
    GREETER=no
fi
if [[ "$GREETER" == no ]] && ! hyprdesk_greeter_ours && [[ -z "$GREETER_WHY" ]]; then
    hd_info "$(t "inchangé" "unchanged")${DM:+ ($DM)}"
fi
if [[ "$GREETER" == yes ]]; then
    # Langue de l'écran de connexion : celle choisie, si la locale existe.
    GREETER_LANG="${LANG:-}"
    case "$LANG_CHOICE" in
        fr) grep -qi '^fr_FR\.utf-\?8$' < <(locale -a 2>/dev/null) && GREETER_LANG=fr_FR.UTF-8 ;;
        en) grep -qi '^en_US\.utf-\?8$' < <(locale -a 2>/dev/null) && GREETER_LANG=en_US.UTF-8 ;;
    esac
    PROFILE="$(mktemp --suffix=.json)"
    LANG="$GREETER_LANG" "$BIN" greeter setup profile "$PROFILE" >>"$HD_LOG" 2>&1
    chmod 644 "$PROFILE"
    # Binaire lancé en root : jamais celui de ~/.local/bin (MLG-152). Paquet :
    # /usr/bin/hyprdesk ; compilation : le binaire construit, installé d'abord
    # en root dans /usr/local/bin (c'est aussi celui que lance greetd). Avec
    # Kinesis, celui de son dossier, root dans les deux cas.
    ROOT_BIN=""
    if [[ "${FROM_SOURCE:-0}" == 1 ]] && ((!KINESIS)); then
        hd_sudo_ready "$(t "installer l'écran de connexion" "install the login screen")" \
            && hd_run "$(t "binaire root de l'écran de connexion" "login screen root binary") (/usr/local/bin/hyprdesk)" \
                hyprdesk_root_install_build "${CARGO_TARGET_DIR:-target}/release/kinesis_desktop" \
            && ROOT_BIN=/usr/local/bin/hyprdesk
    else
        ROOT_BIN="$(hyprdesk_root_bin || true)"
    fi
    [[ -n "$ROOT_BIN" ]] || hd_warn "$(t "aucun binaire hyprdesk appartenant à root : rien n'est lancé en root" "no root-owned hyprdesk binary: nothing is run as root")"
    if [[ -n "$ROOT_BIN" ]] && hd_sudo_ready "$(t "installer l'écran de connexion" "install the login screen")" \
        && { [[ "$HYPRDESK_GREETER" == ready ]] || ((GREETER_REMPLACE)) \
            || hd_run "$(t "paquet greetd" "greetd package")" hyprdesk_greeter_root "$ROOT_BIN" packages; } \
        && hd_run "$(t "configuration de greetd" "greetd configuration")" hyprdesk_greeter_root "$ROOT_BIN" install "$PROFILE" \
        && { ((GREETER_REMPLACE)) \
            || hd_run "$(t "bascule vers greetd" "switch to greetd")" hyprdesk_greeter_root "$ROOT_BIN" enable; }; then
        GREETER_NEW=1
        hd_ok "$(t "activé : il s'affichera au prochain démarrage" "enabled: shown at next boot")"
        hd_note "$(t "retour en arrière : sudo $BUREAU greeter setup restore" "undo: sudo $BUREAU greeter setup restore")"
    else
        hd_warn "$(t "écran de connexion non mis en place ; rien n'est basculé tant que « enable » n'a pas réussi" \
                     "login screen not set up; nothing is switched until “enable” succeeds")"
    fi
    rm -f "$PROFILE"
fi

# -- Empreinte digitale (MLG-214) ------------------------------------------------------
FP_TODO=""
if [[ "$FINGERPRINT" == 1 ]]; then
    plan_step fingerprint \
        "Lecteur détecté : fprintd installé, déverrouillage au doigt (le mot de passe marche toujours)." \
        "Reader detected: fprintd installed, unlock with a finger (the password still works)."
    hd_ok "$(t "lecteur :" "reader:") $FP_READER"
    FP_OK=1
    if ! command -v fprintd-list >/dev/null 2>&1; then
        FP_PM="$(hyprdesk_pm)"
        if [[ -n "$FP_PM" ]] && hd_sudo_ready "$(t "installer fprintd" "install fprintd")" \
            && hd_run "$(t "paquet fprintd" "fprintd package")" hyprdesk_install_packages "$FP_PM" fprintd; then
            :
        else
            FP_OK=0
            hd_warn "$(t "fprintd non installé : empreinte laissée de côté" "fprintd not installed: fingerprint skipped")"
            FP_TODO="$(t "empreinte : installer fprintd" "fingerprint: install fprintd")|$(hyprdesk_install_hint "${FP_PM:-}") fprintd"
        fi
    else
        hd_ok "$(t "fprintd déjà présent" "fprintd already present")"
    fi
    if [[ "$FP_OK" == 1 ]]; then
        hd_run "$(t "déverrouillage au doigt activé" "fingerprint unlock enabled")" "$BIN" config set lock_fingerprint on || true
        # Aucun doigt enregistré : proposé tout de suite, sinon dans les Réglages.
        if grep -q -- ' - #' < <(fprintd-list "${USER:-$(id -un)}" 2>/dev/null); then
            hd_ok "$(t "empreinte déjà enregistrée" "fingerprint already enrolled")"
        elif [[ -t 0 && -t 1 ]]; then
            printf '\n  %s?%s ' "$C_ACCENT$C_BOLD" "$C_RESET"
            read -r -p "$(t "Enregistrer un doigt maintenant (index droit, une dizaine de passages) ? [O/n] " "Enroll a finger now (right index, about ten swipes)? [Y/n] ")" FP_REPLY || FP_REPLY=n
            if [[ ! "$FP_REPLY" =~ ^[nN] ]]; then
                if fprintd-enroll; then
                    hd_ok "$(t "empreinte enregistrée" "fingerprint enrolled")"
                else
                    hd_warn "$(t "enregistrement interrompu" "enrollment interrupted")"
                    FP_TODO="$(t "empreinte : enregistrer un doigt (Réglages → Verrouillage → Empreintes digitales)" "fingerprint: enroll a finger (Settings → Lock → Fingerprints)")|fprintd-enroll"
                fi
            else
                FP_TODO="$(t "empreinte : enregistrer un doigt (Réglages → Verrouillage → Empreintes digitales)" "fingerprint: enroll a finger (Settings → Lock → Fingerprints)")|fprintd-enroll"
            fi
        else
            FP_TODO="$(t "empreinte : enregistrer un doigt (Réglages → Verrouillage → Empreintes digitales)" "fingerprint: enroll a finger (Settings → Lock → Fingerprints)")|fprintd-enroll"
        fi
    fi
fi

# == Bilan vérifié et ce qu'il reste à faire ==========================================
trap - ERR
set +e
FAILED=0
TODO=()     # « texte|commande »
OPTIONAL=() # idem, facultatif
todo() { TODO+=("$1|${2:-}"); }
optional() { OPTIONAL+=("$1|${2:-}"); }
[[ -n "$FP_TODO" ]] && optional "${FP_TODO%%|*}" "${FP_TODO#*|}"

hd_section "📋" "Bilan" "Report"
# check <essentiel 0|1> <libellé fr> <libellé en> <correction fr> <correction en> <commande…>
check() {
    local essential="$1" fr="$2" en="$3" fix_fr="$4" fix_en="$5"; shift 5
    if "$@" >/dev/null 2>&1; then
        hd_ok "$(t "$fr" "$en")"
    else
        if [[ "$essential" == 1 ]]; then
            hd_ko "$(t "$fr" "$en")"
            FAILED=$((FAILED + 1))
        else
            hd_warn "$(t "$fr" "$en")"
        fi
        if [[ -n "$fix_fr" ]]; then
            hd_hint "$(t "$fix_fr" "$fix_en")"
            [[ "$essential" == 1 ]] && todo "$(t "$fix_fr" "$fix_en")"
        fi
    fi
    return 0
}
JOURNAL="$BUREAU logs -n 50"
check 1 "binaire $BIN ($("$BIN" --version 2>/dev/null))" "binary $BIN ($("$BIN" --version 2>/dev/null))" \
    "relancez l'installation" "run the install again" test -x "$BIN"
# Tous les binaires du bureau, là où ils doivent être
# (MLG-442) : ~/.local/bin en compilation, /usr/bin avec le paquet.
BINS_DIR="$(dirname "$BIN")"
((!KINESIS)) || BINS_DIR="$KINESIS_DOSSIER"
check 1 "binaires du bureau dans $BINS_DIR (${HYPRDESK_BINARIES[*]})" \
    "desktop binaries in $BINS_DIR (${HYPRDESK_BINARIES[*]})" \
    "absents : $(hyprdesk_bins_missing "$BINS_DIR" | tr '\n' ' ')— relancez l'installation" \
    "missing: $(hyprdesk_bins_missing "$BINS_DIR" | tr '\n' ' ')— run the install again" \
    test -z "$(hyprdesk_bins_missing "$BINS_DIR")"
if ((KINESIS)); then
    check 1 "compositeur Kinesis, dans $KINESIS_DOSSIER" "Kinesis compositor, in $KINESIS_DOSSIER" \
        "relancez l'installation" "run the install again" "$KINESIS_DOSSIER/kinesis" --types
    check 1 "session « kinesis_desktop » à l'écran de connexion" "“kinesis_desktop” session on the login screen" \
        "relancez l'installation" "run the install again" test -f /usr/share/wayland-sessions/kinesis_desktop.desktop
fi
check 1 "configuration valide" "valid configuration" \
    "$( ((KINESIS)) && echo "voyez ce que dit $BUREAU check" || echo "corrigez ~/.config/hypr/hyprdesk.lua (hyprdesk check dit où)")" \
    "$( ((KINESIS)) && echo "see what $BUREAU check says" || echo "fix ~/.config/hypr/hyprdesk.lua (hyprdesk check says where)")" "$BIN" check
if ((UNIT && SYSTEMD_USER)); then
    check 1 "service activé à la connexion" "service enabled at login" \
        "activez-le : systemctl --user enable hyprdesk" "enable it: systemctl --user enable hyprdesk" \
        systemctl --user is-enabled hyprdesk.service
fi
IN_SESSION=0
# Dans la session de l'autre compositeur, ce bureau-ci ne tourne pas.
if ((KINESIS)); then hyprdesk_session_kinesis && IN_SESSION=1
elif [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then IN_SESSION=1; fi
HYPR_RUN=""
if [[ "$IN_SESSION" == 1 ]]; then
    # Hyprland de la session en cours : hyprdesk refuse de démarrer sous 0.57.
    HYPR_RUN="$(hyprdesk_hyprland_running || true)"
    [[ "$COMPOSITEUR" == kinesis ]] || check 1 "Hyprland ${HYPR_RUN:-?} en cours (0.57 ou plus)" "running Hyprland ${HYPR_RUN:-?} (0.57 or newer)" \
        "mettez Hyprland à jour, puis reconnectez-vous : Kinesis démarrera" "update Hyprland, then log out and back in: Kinesis will start" \
        hyprdesk_version_ge "${HYPR_RUN:-0}" 0.57
    check 1 "Kinesis en marche (il répond)" "Kinesis running (it answers)" \
        "voir pourquoi : $JOURNAL" "see why: $JOURNAL" "$BIN" status
    # Le $(…) doit être évalué par le bash -c appelé, pas par ce script.
    NOM_COMPOSITEUR=Hyprland
    [[ "$COMPOSITEUR" == kinesis ]] && NOM_COMPOSITEUR=Kinesis
    # shellcheck disable=SC2016
    check 1 "$NOM_COMPOSITEUR sans erreur de configuration" "$NOM_COMPOSITEUR config without errors" \
        "erreurs signalées par : hyprctl configerrors" "errors listed by: hyprctl configerrors" \
        bash -c '[[ -z "$(hyprctl configerrors 2>/dev/null | grep -v "^$")" ]]'
fi
if [[ "$AUTOSTART" == 1 ]]; then
    check 1 "démarrage à la connexion dans hyprland.lua" "start at login in hyprland.lua" \
        "ajoutez la ligne de démarrage (voir l'étape « Démarrage à la connexion »)" "add the start line (see the “Start at login” step)" \
        grep -Eq "^[^-]*(hyprdesk start|hyprdesk[.]service)" "$HYPR_CONF"
fi
if [[ "$LOCK_KEY" == 1 ]]; then
    check 0 "SUPER + L verrouille avec Kinesis" "SUPER + L locks with Kinesis" \
        "SUPER + L déjà pris : liez hyprdesk lock à une autre touche dans hyprland.lua" "SUPER + L already taken: bind hyprdesk lock to another key in hyprland.lua" \
        grep -Eq "$LOCK_KEY_RE.*hyprdesk lock" "${LOCK_FILES[@]}"
fi
if [[ -n "$LANG_CHOICE" ]]; then
    check 0 "langue : $LANG_CHOICE" "language: $LANG_CHOICE" "" "" \
        bash -c "[[ \"\$('$BIN' config get language)\" == '$LANG_CHOICE' ]]"
fi
if [[ -n "$KEYBOARD" ]]; then
    check 0 "clavier : $KB_LAYOUT ${KB_VARIANT:-}" "keyboard: $KB_LAYOUT ${KB_VARIANT:-}" \
        "Réglages → Clavier et souris" "Settings → Keyboard and mouse" \
        bash -c "if (($KINESIS)); then '$KINESIS_DOSSIER/kinesis' config list | grep -F 'keyboard.layout' | grep -qF '\"$KB_LAYOUT\"'; exit; fi; grep -q 'kb_layout = \"$KB_LAYOUT\"' '$CONFIG_DIR/inputs.lua' && grep -qE '^[[:space:]]*require\\(\"inputs\"\\)' '$HYPR_CONF'"
fi
if [[ "$POLKIT_TAKE" == 1 && "$IN_SESSION" == 1 ]]; then
    check 0 "agent polkit : celui de Kinesis" "polkit agent: the Kinesis one" \
        "ce qui lance encore un autre agent : hyprdesk polkit-take --dry-run" \
        "what still starts another agent: hyprdesk polkit-take --dry-run" \
        "$BIN" polkit-take --check
fi
if [[ "$REMOVE_HYPRPAPER" == 1 ]]; then
    check 0 "hyprpaper retiré de l'autostart" "hyprpaper removed from autostart" "" "" \
        bash -c "! grep -qE '^[[:space:]]*hl\\.exec_cmd\\(.*hyprpaper' '$HYPR_CONF'"
fi
if [[ "$LYRA" == 1 ]]; then
    check 0 "LYRA, l'assistante IA" "LYRA, the AI assistant" \
        "relancez l'installation (voir l'étape LYRA)" "run the install again (see the LYRA step)" \
        bash -c "[[ -n \"\$(command -v hyprpanel-chat || ls '$BIN_DIR/hyprpanel-chat' 2>/dev/null)\" ]]"
    if [[ "$IN_SESSION" == 1 ]] && [[ -n "$(lyra_serveur)" ]]; then
        check 0 "serveur d'outils de LYRA (hyprpanel) en marche" "LYRA tool server (hyprpanel) running" \
            "voir pourquoi : $JOURNAL" "see why: $JOURNAL" \
            pgrep -u "$(id -u)" -f 'hyprpanel serve$'
    fi
fi
if [[ "$MYMFA" == 1 ]]; then
    # Visible au bilan : installé (binaire et activation D-Bus), puis répond.
    check 0 "myMFA, le trousseau, installé" "myMFA, the keyring, installed" \
        "voir l'étape myMFA (accès au dépôt public : réseau, ou HYPRDESK_MYMFA_SRC=<copie des sources>)" \
        "see the myMFA step (access to the public repository: network, or HYPRDESK_MYMFA_SRC=<copy of the sources>)" \
        mymfa_ready
    if mymfa_ready; then
        MYMFA_WHY="mymfa daemon"
        ((SYSTEMD_USER)) && MYMFA_WHY="journalctl --user -u mymfa -n 50"
        check 0 "myMFA, le trousseau, répond" "myMFA, the keyring, answers" \
            "voir pourquoi : $MYMFA_WHY" "see why: $MYMFA_WHY" \
            mymfa_answers
    fi
fi
if [[ "$HYPRBARS" == 1 ]] && [[ "$IN_SESSION" == 1 ]]; then
    check 0 "Hyprbars, les barres de titre" "Hyprbars, the title bars" \
        "voir l'étape Hyprbars (hyprpm update && hyprpm add https://github.com/hyprwm/hyprland-plugins)" \
        "see the Hyprbars step (hyprpm update && hyprpm add https://github.com/hyprwm/hyprland-plugins)" \
        bash -c "[[ -n \"$(hyprbars_so)\" ]]"
fi
if [[ "$GREETER" == yes ]] || hyprdesk_greeter_ours; then
    check 0 "écran de connexion de Kinesis (greetd)" "Kinesis login screen (greetd)" \
        "réessayez : sudo $BUREAU greeter setup enable" "try again: sudo $BUREAU greeter setup enable" hyprdesk_greeter_ours
fi
hd_info "$(t "dépendances facultatives : ${DOCTOR:-?} présentes" "optional dependencies: ${DOCTOR:-?} present")"
if ((${#BACKUPS[@]} > 0)); then
    hd_note "$(t "sauvegardes de hyprland.lua :" "hyprland.lua backups:") ${BACKUPS[*]##*/}"
fi

# Ce qu'il reste à faire pour que hyprdesk tourne.
HYPR_INST="$(hyprdesk_hyprland_installed || true)"
if [[ "$COMPOSITEUR" == kinesis ]]; then
    if [[ "$IN_SESSION" == 1 ]]; then
        :
    elif [[ -n "$DM" || "$GREETER_NEW" == 1 ]]; then
        todo "$(t "à l'écran de connexion, choisissez la session « kinesis_desktop » : elle ouvre Kinesis et le bureau" "on the login screen, choose the “kinesis_desktop” session: it opens Kinesis and the desktop")"
    else
        todo "$(t "pas d'écran de connexion ici : ouvrez le bureau depuis une console" "no login screen here: open the desktop from a console")" "$KINESIS_DOSSIER/session"
    fi
elif [[ "$IN_SESSION" == 0 ]]; then
    todo "$(t "ouvrez une session Hyprland : Kinesis s'y lance tout seul" "log in to a Hyprland session: Kinesis starts by itself")"
elif [[ -n "$HYPR_INST" && -n "$HYPR_RUN" && "$HYPR_INST" != "$HYPR_RUN" ]]; then
    todo "$(t "reconnectez-vous : la session tourne en Hyprland $HYPR_RUN, $HYPR_INST est installé" \
              "log out and back in: the session runs Hyprland $HYPR_RUN, $HYPR_INST is installed")"
fi
if [[ "$GREETER_NEW" == 1 ]]; then
    todo "$(t "redémarrez pour voir l'écran de connexion de Kinesis" "reboot to see the Kinesis login screen")" "$(hyprdesk_reboot_hint)"
fi
if hyprdesk_greeter_ours; then
    while IFS=$'\t' read -r phrase fichier; do
        todo "$phrase" "sudoedit $fichier"
    done < <(hyprdesk_autologin_notes)
fi
if [[ "$GREETER_RESTORED" == 1 ]]; then
    todo "$(t "redémarrez pour retrouver votre gestionnaire de connexion" "reboot to get your login manager back")" "$(hyprdesk_reboot_hint)"
fi
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *)
        case "${SHELL##*/}" in
            fish) PATH_CMD="fish_add_path ~/.local/bin" ;;
            zsh) PATH_CMD="echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.zshrc" ;;
            *) PATH_CMD="echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc" ;;
        esac
        # « ~/.local/bin » affiché tel quel : tilde volontaire.
        # shellcheck disable=SC2088
        ((KINESIS)) || optional "$(t "~/.local/bin dans le PATH, pour taper hyprdesk dans un terminal" "~/.local/bin in PATH, to type hyprdesk in a terminal")" "$PATH_CMD" ;;
esac
if ((${#OPT_PKGS[@]} > 0)); then
    optional "$(t "dépendances facultatives absentes (voir l'étape Dépendances facultatives)" "missing optional dependencies (see the Optional dependencies step)")" \
        "$(hyprdesk_install_hint "$PM") ${OPT_PKGS[*]}"
fi
if ! has_cmd nmcli && NET_HOLDER="$(hyprdesk_network_holder)"; then
    mapfile -t NM_PKGS < <(hyprdesk_with_companions "$PM" "$(hyprdesk_pkg_name "$PM" networkmanager)")
    optional "$(t "widget Réseau : il lui faut NetworkManager, à activer à la place de $NET_HOLDER, qui tient le réseau" "Network widget: it needs NetworkManager, to enable instead of $NET_HOLDER, which runs the network")" \
        "$(hyprdesk_install_hint "$PM") ${NM_PKGS[*]}"
fi
if ((${#OPT_MANUAL[@]} > 0)); then
    if [[ -n "$AUR" ]]; then
        optional "$(t "hors des dépôts officiels (AUR)" "outside the official repositories (AUR)")" "$AUR -S ${OPT_MANUAL[*]}"
    else
        optional "$(t "hors des dépôts de la distribution, à installer à la main :" "outside the distribution repositories, to install by hand:") ${OPT_MANUAL[*]}"
    fi
fi
if [[ "$GREETER" == no ]] && ! hyprdesk_greeter_ours && [[ -z "$GREETER_WHY" ]]; then
    optional "$(t "installation complète : écran de connexion de Kinesis, session « $BUREAU »" "full install: Kinesis login screen, “$BUREAU” session")" "./scripts/install.sh --mode full"
fi
if [[ "$LYRA" == 1 ]] && ! command -v claude >/dev/null 2>&1 && ! command -v codex >/dev/null 2>&1 && ! command -v zcode >/dev/null 2>&1; then
    optional "$(t "LYRA : un abonnement Claude Code, Codex ou Zcode, puis Réglages → IA" "LYRA: a Claude Code, Codex or Zcode subscription, then Settings → AI")" "npm install -g @anthropic-ai/claude-code && claude"
fi
if [[ "$MYMFA" == 1 ]] && [[ -n "$(mymfa_bin)" ]] && [[ "$("$(mymfa_bin)" status 2>/dev/null)" == *absent* ]]; then
    optional "$(t "myMFA : créer le coffre, ou reprendre la sauvegarde du web" "myMFA: create the vault, or restore the web backup")" "$BUREAU settings mots-de-passe"
fi
if [[ "$MYMFA" == 1 ]] && ! mymfa_ready; then
    optional "$(t "myMFA : dépôt public non joint à l'installation, à retenter (réseau, ou HYPRDESK_MYMFA_SRC)" "myMFA: public repository not reached during install, try again (network, or HYPRDESK_MYMFA_SRC)")" "./scripts/install.sh --mymfa"
fi
if ((${#APPS_KO[@]} > 0)); then
    optional "$(t "applications à retenter :" "applications to try again:") $(hyprdesk_apps_noms "${APPS_KO[@]}")" \
        "./scripts/$([[ "${FROM_SOURCE:-0}" == 1 ]] && echo install_nightly_build.sh || echo install.sh) ${APPS_KO[*]/#/--}"
fi
if [[ "$LYRA" == 0 ]]; then
    optional "$(t "LYRA, l'assistante IA (tiroir du dock, « Demander à LYRA »)" "LYRA, the AI assistant (dock drawer, “Ask LYRA”)")" "./scripts/install.sh --lyra"
fi
if [[ "$MYMFA" == 0 ]]; then
    optional "$(t "myMFA, le trousseau (mots de passe, codes 2FA)" "myMFA, the keyring (passwords, 2FA codes)")" "./scripts/install.sh --mymfa"
fi
((KINESIS)) || optional "$(t "lignes conseillées pour hyprland.lua (raccourcis, règles)" "suggested hyprland.lua lines (shortcuts, rules)")" "hyprdesk snippet"

print_list() { # print_list <élément…>
    local i=1 item text cmd
    for item in "$@"; do
        text="${item%%|*}" cmd="${item#*|}"
        printf '  %s%d.%s %s\n' "$C_ACCENT$C_BOLD" "$i" "$C_RESET" "$text"
        [[ -n "$cmd" ]] && hd_cmd "$cmd"
        i=$((i + 1))
    done
}
hd_section "📝" "Ce qu'il reste à faire" "What is left to do"
if ((${#TODO[@]} > 0)); then
    print_list "${TODO[@]}"
else
    hd_ok "$(t "rien : $PRODUIT est prêt" "nothing: $PRODUIT is ready")"
fi
if ((${#OPTIONAL[@]} > 0)); then
    printf '\n  %s%s%s\n' "$C_GREY" "$(t "Facultatif :" "Optional:")" "$C_RESET"
    print_list "${OPTIONAL[@]}"
fi

hd_section "⌨" "Premiers pas" "First steps"
key() { printf '  %s%-18s%s %s\n' "$C_ACCENT$C_BOLD" "$1" "$C_RESET" "$2"; }
key "SUPER + D" "$(t "bureau (widgets, fond)" "desktop (widgets, wallpaper)")"
key "SUPER + R" "$(t "lanceur d'applications" "application launcher")"
key "SUPER + SHIFT + D" "$(t "Réglages" "Settings")"
[[ "$LOCK_KEY" == 1 ]] && key "SUPER + L" "$(t "verrouiller" "lock")"

# Pour scripts/update.sh : commit installé et options de cette installation ;
# pour le démon : le dépôt cloné.
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk"
mkdir -p "$STATE_DIR"
git rev-parse HEAD > "$STATE_DIR/installed-commit" 2>/dev/null || rm -f "$STATE_DIR/installed-commit"
# Dépôt cloné d'où vient cette installation : le démon y relève les releases
# et y lance scripts/update.sh (MLG-506, réglage self_update).
if HD_CLONE="$(git rev-parse --show-toplevel 2>/dev/null)" && [[ -f "$HD_CLONE/scripts/update.sh" ]]; then
    printf '%s\n' "$HD_CLONE" > "$STATE_DIR/install-root"
else
    rm -f "$STATE_DIR/install-root"
fi
# Le compositeur choisi ou déduit : une mise à jour n'en change pas.
[[ "$COMPOSITEUR_FROM" == explicit ]] || ORIG_ARGS+=(--compositor "$COMPOSITEUR")
printf '%s\n' "${ORIG_ARGS[@]}" > "$STATE_DIR/install-options$SUFFIXE"

# Verdict.
if ((FAILED > 0)); then
    hd_event end failed
    hd_panel "$C_RED" \
        "$C_RED$C_BOLD$I_KO $(t "$PRODUIT n'est pas encore fonctionnel : $FAILED point(s) essentiel(s) en échec" "$PRODUIT is not working yet: $FAILED essential check(s) failed")$C_RESET" \
        "$(t "suivez « Ce qu'il reste à faire » ci-dessus ; journal :" "follow “What is left to do” above; log:") $HD_LOG"
    echo
    exit 1
elif ((${#TODO[@]} > 0)); then
    hd_event end todo
    hd_panel "$C_YELLOW" \
        "$C_YELLOW$C_BOLD$I_WARN $(t "$PRODUIT est installé : encore ${#TODO[@]} action(s) pour qu'il tourne" "$PRODUIT is installed: ${#TODO[@]} action(s) left before it runs")$C_RESET" \
        "$(t "voir « Ce qu'il reste à faire » ci-dessus" "see “What is left to do” above")"
else
    hd_event end ok
    hd_panel "$C_GREEN" \
        "$C_GREEN$C_BOLD$I_OK $(t "$PRODUIT est installé et fonctionne" "$PRODUIT is installed and running")$C_RESET" \
        "$(t "Réglages : SUPER + SHIFT + D, ou le bouton du dock" "Settings: SUPER + SHIFT + D, or the dock button")"
fi
echo
exit 0
