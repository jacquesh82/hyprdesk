#!/usr/bin/env bash
# shellcheck disable=SC2034,SC2005,SC2153,SC1111
# (SC2034 : HYPRDESK_ROOT et HD_STEP_TOTAL lus par deps.sh et ui.sh sourcés ;
#  SC2153 : LYRA_REF et MYMFA_REF viennent de versions.sh sourcé ;
#  SC2005 : t() écrit par printf %s sans saut de ligne — le echo l'ajoute ;
#  SC1111 : “ ” typographiques des traductions anglaises.)
# Mise à jour de Kinesis : relève ce qui a changé, puis l'applique.
#
#   ./scripts/update.sh            relevé, puis mise à jour après confirmation
#   ./scripts/update.sh --check    relevé seulement (code 10 : mise à jour disponible)
#   ./scripts/update.sh --yes      sans question
#   --optional-deps ask|all|none   dépendances facultatives absentes après la
#                                  mise à jour : proposées (ask, par défaut au
#                                  terminal sans --yes), toutes installées, ou
#                                  laissées (none, sans terminal ou avec --yes)
#   --verbose                      sortie complète des commandes
#
# Relevé :
#   - Kinesis, installé par le paquet : la release de la version du dépôt
#     distant (Cargo.toml de la branche suivie, lu comme donnée ; paquet
#     précompilé et vérifié, installé par install.sh) comparée à la version
#     installée ; le dépôt cloné est tiré au passage (scripts, ressources,
#     traductions) ;
#   - Kinesis, compilé depuis le dépôt (install_nightly_build.sh, ou
#     --from-source) : le commit de la compilation (install-commit) comparé à
#     celui que le dépôt aura après le git pull ; recompilé et réinstallé de
#     la même façon ;
#   - dans les deux cas, tous les binaires du bureau (scripts/deps.sh,
#     HYPRDESK_BINARIES : Kinesis et ses binaires dédiés) là où l'installation
#     les pose ; un absent est réinstallé ;
#   - les applications autonomes (packaging/applications.tsv) absentes : dites,
#     jamais réinstallées d'elles-mêmes ; celles de l'installation suivent
#     Kinesis ;
#   - les dépendances facultatives absentes (packaging/dependances.tsv) :
#     dites, puis proposées après la mise à jour ;
#   - Hyprbars (hyprpm) : recompilé quand la version de Hyprland change ;
#   - la session « hyprdesk » (/usr/share/wayland-sessions) qui diffère de
#     celle du dépôt : remise à jour (MLG-459, Hyprland par start-hyprland),
#     sauf en mode « dans la session courante » ;
#   - le serveur d'outils de LYRA et myMFA (KChat, la fenêtre de LYRA, suit
#     Kinesis : install.sh), s'ils ont été installés par Kinesis : leurs sources
#     (~/.local/share/hyprdesk/src) qui ne sont pas à la release attendue par
#     la version de Kinesis tirée (scripts/versions.sh).
# Application : git merge --ff-only du commit relevé ; install.sh avec les options de la
# dernière installation (install-options) ; LYRA et myMFA recompilés s'ils
# ont changé ; copie du binaire de l'écran de connexion rafraîchie ; session
# « hyprdesk » remise à jour ;
# dépendances facultatives proposées ; bilan. Services : install.sh relance
# Kinesis seulement ; le démon, à son démarrage, relance le socle du
# portail remplacé, puis le frontend, sans demande en cours, et xdph sans
# partage en cours (src/portal_relance.rs) : rien d'autre n'est relancé ici.
# Un dépôt modifié localement n'est pas tiré (rien n'est écrasé).
# Rien du dépôt distant n'est exécuté avant la confirmation (le relevé, et
# --check, le lisent comme données). HYPRDESK_REQUIRE_SIGNATURE=1 : le commit
# tiré doit porter une signature valide (git verify-commit), sinon rien n'est
# tiré ni lancé.
#   --compositor kinesis|hyprland   quand les deux bureaux sont installés :
#                     celui à mettre à jour (sans : celui de la session en
#                     cours, scripts/install-plan.sh). kinesis_desktop, compilé,
#                     est recompilé avec Kinesis, au commit de versions.sh.
#   --release X.Y.Z   s'arrête au commit de cette release, au lieu de la tête
#                     de la branche, et seulement si la release est signée pour
#                     ce commit (cosign, scripts/release.sh) ; ses paquets
#                     doivent l'être aussi. C'est la mise à jour que Kinesis
#                     lance seul (self_update = install, src/self_update.rs) :
#                     personne n'est là pour la relire.
set -Eeuo pipefail
cd "$(dirname "$0")/.."

CHECK=0
YES=0
OPT_DEPS=""
RELEASE=""
COMPOSITEUR=""
while [ $# -gt 0 ]; do
    case "$1" in
        --check) CHECK=1 ;;
        --yes|-y) YES=1 ;;
        --optional-deps) OPT_DEPS="${2:?--optional-deps ask|all|none}"; shift ;;
        --compositor) COMPOSITEUR="${2:?--compositor kinesis|hyprland}"; shift ;;
        --release) RELEASE="${2:?--release X.Y.Z}"; shift ;;
        --verbose) export HYPRDESK_VERBOSE=1 ;;
        -h|--help) sed -n '7,64p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "argument inconnu / unknown argument : $1 (--help)" >&2; exit 2 ;;
    esac
    shift
done
case "$COMPOSITEUR" in ""|kinesis|hyprland) ;; *) echo "--compositor : kinesis ou hyprland" >&2; exit 2 ;; esac
case "$OPT_DEPS" in ""|ask|all|none) ;; *) echo "--optional-deps : ask, all ou none" >&2; exit 2 ;; esac
[[ -z "$RELEASE" || "$RELEASE" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "--release : X.Y.Z" >&2; exit 2; }
if [[ -z "$OPT_DEPS" ]]; then
    if ((!YES)) && [[ -t 0 ]]; then OPT_DEPS=ask; else OPT_DEPS=none; fi
fi

UI=fr
[[ "${LANG:-}" == fr* ]] || UI=en
export UI
HYPRDESK_ROOT="$PWD"
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
t() { hyprdesk_t "$@"; }

STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk"
SRC_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/hyprdesk/src"
LYRA_SRC="$SRC_DIR/mindlog.hyprland_tools"
MYMFA_SRC="$SRC_DIR/mindlog.mymfa.clients"
BIN_DIR="$HOME/.local/bin"
hd_log_init
# shellcheck source=install-plan.sh disable=SC1091
source scripts/install-plan.sh
plan_compositeur_resolve
BUREAU=hyprdesk
SUFFIXE=""
[[ "$COMPOSITEUR" != kinesis ]] || BUREAU=kinesis_desktop SUFFIXE=-kinesis
OPTIONS="$STATE_DIR/install-options$SUFFIXE"

hd_banner "$(hyprdesk_produit) · $(t "mise à jour" "update")" \
    "$(t "Relevé de ce qui a changé, puis mise à jour." "What changed, then the update.")" \
    "$(t "Journal complet : $HD_LOG" "Full log: $HD_LOG")"

if ! git rev-parse --git-dir >/dev/null 2>&1; then
    hd_die_line "$(t "pas un dépôt git : la mise à jour suit le dépôt cloné (git clone …)" "not a git repository: updates follow the cloned repository (git clone …)")"
    exit 1
fi

# -- Relevé : hyprdesk --------------------------------------------------------------------
HD_STEP_TOTAL=0
# Étapes annoncées à la fenêtre de mise à jour (hyprdesk install-wizard
# --update, MLG-554), par leur id : relevé, puis ce qu'il y a à appliquer.
hd_event plan update-check "🔎" "$(t "Ce qui a changé" "What changed")"
HD_STEP_ID=update-check
hd_step "🔎" "Ce qui a changé" "What changed"
PENDING=()   # « libellé » des mises à jour à faire
UP="$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null || echo origin/main)"
if ! hd_run "$(t "dépôt du bureau" "desktop repository") ($UP)" git fetch -q "${UP%%/*}"; then
    hd_warn "$(t "dépôt distant injoignable : relevé local seulement" "remote unreachable: local check only")"
fi
HEAD_C="$(git rev-parse HEAD)"
UP_C="$(git rev-parse "$UP" 2>/dev/null || echo "$HEAD_C")"
# shellcheck source=release.sh disable=SC1091
source scripts/release.sh
if [[ -n "$RELEASE" ]]; then
    # Le commit du tag chez le dépôt distant : un tag local ne prouve rien.
    if ! git fetch -q --no-tags "${UP%%/*}" "refs/tags/v$RELEASE" >>"$HD_LOG" 2>&1 \
        || ! UP_C="$(git rev-parse --verify -q 'FETCH_HEAD^{commit}')"; then
        hd_die_line "$(t "tag v$RELEASE introuvable : rien n'est installé" "tag v$RELEASE not found: nothing installed")"
        exit 1
    fi
    if ! hd_run "$(t "signature de la release" "release signature") v$RELEASE" release_verify_commit "$RELEASE" "$UP_C"; then
        hd_die_line "$(t "release v$RELEASE non signée pour le commit ${UP_C:0:12}, ou signature invérifiable : rien n'est installé" \
                         "release v$RELEASE not signed for commit ${UP_C:0:12}, or signature not verifiable: nothing installed")"
        exit 1
    fi
    UP="v$RELEASE"
    # install.sh, lancé plus bas, l'exige alors de chaque paquet.
    export HYPRDESK_REQUIRE_SIGNATURE=1
fi
BEHIND="$(git rev-list --count "HEAD..$UP_C" 2>/dev/null || echo 0)"
AHEAD="$(git rev-list --count "$UP_C..HEAD" 2>/dev/null || echo 0)"
DIRTY="$(git status --porcelain --untracked-files=no)"

# La release publiée pilote la mise à jour de hyprdesk : son paquet
# précompilé est installé par install.sh (scripts/release.sh).
# La version qu'installera install.sh après le git pull : celle du
# Cargo.toml distant (lu comme donnée, validé), sinon du dépôt local.
REL="$(git show "$UP_C:Cargo.toml" 2>/dev/null | sed -n 's/^version = "\([0-9A-Za-z.+-]*\)"$/\1/p' | head -1)"
[[ -n "$REL" ]] || REL="$(release_version)"
# Installation compilée depuis le dépôt (--from-source, retenu dans
# install-options ; sans elles, un binaire dans ~/.local/bin) ou par le paquet.
FROM_SOURCE=0
if [[ -f "$OPTIONS" ]]; then
    grep -qx -- --from-source "$OPTIONS" && FROM_SOURCE=1
elif [[ "$COMPOSITEUR" == kinesis ]]; then
    # Posé par la compilation : aucun paquet ne le tient.
    [[ ! -f "$KINESIS_LISTE" ]] || FROM_SOURCE=1
elif [[ -x "$BIN_DIR/hyprdesk" ]]; then
    FROM_SOURCE=1
fi
# Binaire de la session : compilé (~/.local/bin) ou du paquet (/usr/bin).
INSTALLED_BIN="$BIN_DIR/hyprdesk"
[[ "$FROM_SOURCE" == 1 && -x "$INSTALLED_BIN" ]] || INSTALLED_BIN=/usr/bin/hyprdesk
# Absent (127) : version inconnue, l'installation est proposée plus bas.
[[ "$COMPOSITEUR" != kinesis ]] || INSTALLED_BIN=/usr/bin/kinesis_desktop
INSTALLED_V="$("$INSTALLED_BIN" --version 2>/dev/null | sed -nE 's/^(hyprdesk|kinesis_desktop) //p')" || INSTALLED_V=""
# Les binaires du dépôt, là où l'installation les pose (MLG-442).
BINS_DIR="$BIN_DIR"
[[ "$FROM_SOURCE" == 1 ]] || BINS_DIR=/usr/bin
[[ "$COMPOSITEUR" != kinesis ]] || BINS_DIR="$KINESIS_DOSSIER"
BINS_ABSENT="$(hyprdesk_bins_missing "$BINS_DIR" | tr '\n' ' ' | sed 's/ *$//')"
if [[ -z "$INSTALLED_V" ]]; then
    hd_warn "$(t "version installée inconnue : installation proposée" "installed version unknown: install offered")"
    PENDING+=("hyprdesk")
elif [[ "$FROM_SOURCE" == 1 ]]; then
    # Le commit que la compilation aura : celui du dépôt après le git pull.
    WANT_C="$HEAD_C"
    ((BEHIND > 0)) && [[ -z "$DIRTY" ]] && WANT_C="$UP_C"
    BUILT_C="$(head -1 "$STATE_DIR/install-commit$SUFFIXE" 2>/dev/null || true)"
    if [[ "$BUILT_C" != "$WANT_C" ]]; then
        if [[ -n "$BUILT_C" ]]; then
            hd_info "$(t "$PRODUIT compilé au commit ${BUILT_C:0:12}, dépôt à ${WANT_C:0:12} : à recompiler" \
                         "$PRODUIT built at commit ${BUILT_C:0:12}, repository at ${WANT_C:0:12}: to rebuild")"
        else
            hd_info "$(t "$PRODUIT compilé (v$INSTALLED_V), commit de la compilation inconnu : recompilé à ${WANT_C:0:12}" \
                         "built $PRODUIT (v$INSTALLED_V), build commit unknown: rebuilt at ${WANT_C:0:12}")"
        fi
        PENDING+=("hyprdesk")
    elif [[ -n "$BINS_ABSENT" ]]; then
        hd_info "$(t "binaires absents de $BINS_DIR : $BINS_ABSENT" "binaries missing from $BINS_DIR: $BINS_ABSENT")"
        PENDING+=("hyprdesk")
    else
        hd_ok "$(t "$PRODUIT à jour" "$PRODUIT up to date") (v$INSTALLED_V, ${WANT_C:0:12})"
    fi
    [[ -z "$DIRTY" ]] || hd_note "$(t "modifications locales : la compilation les prendra telles quelles" "local changes: the build takes them as they are")"
elif [[ "$REL" != "$INSTALLED_V" ]]; then
    hd_info "$(t "$PRODUIT : release v$REL disponible (installée : v$INSTALLED_V)" \
                 "$PRODUIT: release v$REL available (installed: v$INSTALLED_V)")"
    PENDING+=("hyprdesk")
else
    hd_ok "$(t "$PRODUIT à jour" "$PRODUIT up to date") (v$INSTALLED_V)"
    # Le paquet installé ne les a pas : une release plus récente les apportera.
    [[ -z "$BINS_ABSENT" ]] \
        || hd_warn "$(t "absents du paquet v$INSTALLED_V, dans /usr/bin : $BINS_ABSENT" "missing from the v$INSTALLED_V package, in /usr/bin: $BINS_ABSENT")"
fi
# Jusqu'à la 0.5.1, le paquet hyprdesk contenait les applications : en partant
# de là, les options retenues décident (toutes, sauf refus), et la mise à jour
# installe leurs paquets (MLG-700).
APPS_SEPAREES=0
if [[ -n "$INSTALLED_V" ]] && hyprdesk_version_ge "$INSTALLED_V" 0.5.2; then APPS_SEPAREES=1; fi
# Applications autonomes absentes (désinstallées, ou jamais choisies).
APPS_ABSENT=()
while IFS= read -r a; do
    hyprdesk_app_there "$BIN_DIR" "$a" || APPS_ABSENT+=("$a")
done < <(hyprdesk_apps_missing /usr/bin)
((${#APPS_ABSENT[@]} == 0)) \
    || hd_note "$(t "applications non installées :" "applications not installed:") $(hyprdesk_apps_noms "${APPS_ABSENT[@]}") (scripts/install.sh --${APPS_ABSENT[0]})"
# Dépendances facultatives (packaging/dependances.tsv) : dites ici, proposées
# après la mise à jour.
OPT_ABSENT="$(hyprdesk_optdeps_missing | cut -f1 | paste -sd, - | sed 's/,/, /g')"
if [[ -n "$OPT_ABSENT" ]]; then
    hd_note "$(t "dépendances facultatives $(hyprdesk_optdeps_count) présentes ; absentes : $OPT_ABSENT" \
                 "optional dependencies $(hyprdesk_optdeps_count) present; missing: $OPT_ABSENT")"
else
    hd_ok "$(t "dépendances facultatives toutes présentes" "optional dependencies all present") ($(hyprdesk_optdeps_count))"
fi
if ((BEHIND > 0)); then
    hd_info "$(t "dépôt : $BEHIND commit(s) à tirer de $UP (scripts et ressources)" \
                 "repository: $BEHIND commit(s) to pull from $UP (scripts and assets)")"
fi
((AHEAD > 0)) && hd_note "$(t "$AHEAD commit(s) locaux pas encore poussés : gardés" "$AHEAD local commit(s) not pushed yet: kept")"
if [[ -n "$DIRTY" ]] && ((BEHIND > 0)); then
    hd_warn "$(t "modifications locales non commitées : le dépôt ne sera pas tiré" "uncommitted local changes: the repository will not be pulled")"
    hd_hint "$(t "les commiter ou les mettre de côté (git stash), puis relancer" "commit them or set them aside (git stash), then run again")"
fi

# -- Relevé : LYRA et myMFA (sources gardées par install.sh) -----------------------------
# Leurs releases : celles de la version de hyprdesk qui sera installée
# (scripts/versions.sh du dépôt distant quand il sera tiré), sinon de la
# version locale. HYPRDESK_LYRA_REF et HYPRDESK_MYMFA_REF passent outre.
# shellcheck source=versions.sh disable=SC1091
source scripts/versions.sh
if ((BEHIND > 0)) && [[ -z "$DIRTY" ]]; then
    # versions.sh distant lu comme données (jamais sourcé, MLG-151) : les
    # valeurs reconnues et validées seulement, les variables HYPRDESK_* de
    # l'environnement passent toujours outre.
    UP_VERSIONS="$(git show "$UP_C:scripts/versions.sh" 2>/dev/null || true)"
    v="$(hyprdesk_versions_get "$UP_VERSIONS" LYRA_REF)";     [[ -n "$v" && -z "${HYPRDESK_LYRA_REF:-}" ]] && LYRA_REF="$v"
    v="$(hyprdesk_versions_get "$UP_VERSIONS" LYRA_COMMIT)";  [[ "$v" =~ ^[0-9a-f]{40}$ && -z "${HYPRDESK_LYRA_REF:-}${HYPRDESK_LYRA_COMMIT:-}" ]] && LYRA_COMMIT="$v"
    v="$(hyprdesk_versions_get "$UP_VERSIONS" MYMFA_REF)";    [[ -n "$v" && -z "${HYPRDESK_MYMFA_REF:-}" ]] && MYMFA_REF="$v"
    v="$(hyprdesk_versions_get "$UP_VERSIONS" MYMFA_COMMIT)"; [[ "$v" =~ ^[0-9a-f]{40}$ && -z "${HYPRDESK_MYMFA_REF:-}${HYPRDESK_MYMFA_COMMIT:-}" ]] && MYMFA_COMMIT="$v"
    unset v UP_VERSIONS
fi
# Le commit d'un tag annoté (FETCH_HEAD désigne l'objet tag) ou d'une branche.
fetched() { git -C "$1" rev-parse 'FETCH_HEAD^{commit}'; }
LYRA_NEW=""
# Commit récupéré conforme à celui épinglé par versions.sh (vide : référence
# passée à la main, non vérifiée) ; sinon la mise à jour est refusée.
pinned() { [[ -z "$2" || "$(fetched "$1")" == "$2" ]]; }
if [[ -d "$LYRA_SRC/.git" ]]; then
    # Le tag de versions.sh seulement : plus de repli sur main (MLG-154).
    REF="$LYRA_REF"
    if git -C "$LYRA_SRC" fetch -q --depth 1 origin "$REF" >/dev/null 2>&1; then
        if ! pinned "$LYRA_SRC" "$LYRA_COMMIT"; then
            hd_ko "LYRA : $(t "le tag $REF désigne $(fetched "$LYRA_SRC"), attendu $LYRA_COMMIT : mise à jour refusée" "tag $REF points to $(fetched "$LYRA_SRC"), expected $LYRA_COMMIT: update refused")"
        elif [[ "$(git -C "$LYRA_SRC" rev-parse HEAD)" != "$(fetched "$LYRA_SRC")" ]]; then
            LYRA_NEW="$(git -C "$LYRA_SRC" log -1 --format='%h %s' FETCH_HEAD)"
            hd_info "LYRA : $(t "nouvelle version" "new version") ($REF) — $LYRA_NEW"
            PENDING+=("LYRA")
        else
            hd_ok "LYRA $(t "à jour" "up to date")"
        fi
    else
        hd_warn "LYRA : $(t "dépôt injoignable" "repository unreachable")"
    fi
elif command -v hyprpanel-chat >/dev/null 2>&1; then
    hd_note "LYRA : $(t "installée hors de Kinesis, non suivie ici" "installed outside Kinesis, not tracked here")"
fi
MYMFA_NEW=""
if [[ -d "$MYMFA_SRC/.git" ]]; then
    if GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=8" \
        git -C "$MYMFA_SRC" fetch -q --depth 1 origin "$MYMFA_REF" >/dev/null 2>&1; then
        if ! pinned "$MYMFA_SRC" "$MYMFA_COMMIT"; then
            hd_ko "myMFA : $(t "le tag $MYMFA_REF désigne $(fetched "$MYMFA_SRC"), attendu $MYMFA_COMMIT : mise à jour refusée" "tag $MYMFA_REF points to $(fetched "$MYMFA_SRC"), expected $MYMFA_COMMIT: update refused")"
        elif [[ "$(git -C "$MYMFA_SRC" rev-parse HEAD)" != "$(fetched "$MYMFA_SRC")" ]]; then
            MYMFA_NEW="$(git -C "$MYMFA_SRC" log -1 --format='%h %s' FETCH_HEAD)"
            hd_info "myMFA : $(t "nouvelle version" "new version") ($MYMFA_REF) — $MYMFA_NEW"
            PENDING+=("myMFA")
        else
            hd_ok "myMFA $(t "à jour" "up to date")"
        fi
    else
        hd_warn "myMFA : $(t "dépôt injoignable" "repository unreachable")"
    fi
elif command -v mymfa >/dev/null 2>&1; then
    hd_note "myMFA : $(t "installé hors de Kinesis, non suivi ici" "installed outside Kinesis, not tracked here")"
fi

# Hyprbars compilé par hyprpm : à refaire quand l'ABI du Hyprland qui tourne
# n'est plus celle de sa compilation (sinon Hyprland refuse le plugin). La
# version ne suffit pas : un paquet recompilé garde la sienne.
HYPRBARS_NEW=""
if [[ "$(hyprdesk_compositeur)" != kinesis && -d "/var/cache/hyprpm/${USER:-$(id -un)}/hyprland-plugins" ]] && command -v hyprpm >/dev/null 2>&1; then
    HB_RUN="$(hyprdesk_hyprland_abi || true)"
    HB_BUILT="$(cat "$STATE_DIR/hyprbars-hyprland" 2>/dev/null || true)"
    # hyprdesk compile lui-même Hyprbars pour chaque ABI, sans root
    # (src/hyprbars_build.rs) : hyprpm n'est utile que s'il n'a pas pu.
    if [[ -n "$HB_RUN" && "$HB_RUN" != "$HB_BUILT" \
        && ! -f "${XDG_DATA_HOME:-$HOME/.local/share}/hyprdesk/hyprbars/$HB_RUN/hyprbars.so" ]]; then
        HYPRBARS_NEW="$HB_RUN"
        hd_info "Hyprbars : $(t "à recompiler pour Hyprland" "to rebuild for Hyprland") $(hyprdesk_hyprland_running || true)"
        PENDING+=("Hyprbars")
    else
        hd_ok "Hyprbars $(t "à jour" "up to date")"
    fi
fi

# Écran de connexion de hyprdesk installé depuis une compilation : il lance
# sa propre copie root du binaire (/usr/local/bin). Avec le paquet, greetd
# lance /usr/bin/hyprdesk, mis à jour par le paquet lui-même ; avec Kinesis,
# le programme de son dossier.
greeter_stale() {
    local status
    [[ "$COMPOSITEUR" != kinesis ]] && [[ -x /usr/local/bin/hyprdesk ]] && [[ -x "$BIN_DIR/hyprdesk" ]] \
        && status="$("$BIN_DIR/hyprdesk" greeter setup status 2>/dev/null)" \
        && grep -q hyprdesk <<<"$status" \
        && { ! cmp -s /usr/local/bin/hyprdesk "$BIN_DIR/hyprdesk" \
            || { [[ -x "$BIN_DIR/hyprdesk-greeter" ]] \
                && ! cmp -s /usr/local/bin/hyprdesk-greeter "$BIN_DIR/hyprdesk-greeter"; }; }
}
if greeter_stale; then
    hd_info "$(t "écran de connexion : sa copie de Kinesis est en retard" "login screen: its copy of Kinesis is behind")"
    PENDING+=("$(t "écran-de-connexion" "login-screen")")
fi

# Session « hyprdesk » posée (bureau complet, ou par le paquet) qui diffère
# de celle du dépôt (MLG-459 : l'ancienne lançait Hyprland sans start-hyprland) :
# remise à jour, sauf en mode « dans la session courante » où elle ne sert pas.
session_stale() {
    [[ "$(hyprdesk_session_state)" == differente && "$(hyprdesk_compositeur)" != kinesis ]] \
        && [[ "$("$INSTALLED_BIN" config get install_mode 2>/dev/null | head -1 | tr -d '[:space:]')" != hyprland ]]
}
if session_stale; then
    hd_info "$(t "session « hyprdesk » : différente de celle du dépôt" "“hyprdesk” session: differs from the repository's")"
    PENDING+=("session")
fi

if ((${#PENDING[@]} == 0)); then
    hd_panel "$C_GREEN" "$C_GREEN$C_BOLD$I_OK $(t "Tout est à jour." "Everything is up to date.")$C_RESET"
    echo
    hd_event end ok
    exit 0
fi
if ((CHECK)); then
    hd_panel "$C_YELLOW" "$C_YELLOW$C_BOLD$I_WARN $(t "Mise à jour disponible :" "Update available:") ${PENDING[*]/#hyprdesk/$PRODUIT}$C_RESET" \
        "$(t "pour l'appliquer :" "to apply it:") $C_BOLD./scripts/update.sh$C_RESET"
    echo
    exit 10
fi
if ((!YES)); then
    if [[ ! -t 0 ]]; then
        hd_die_line "$(t "sans terminal : relancer avec --yes pour appliquer" "no terminal: run again with --yes to apply")"
        exit 2
    fi
    printf '\n  %s?%s ' "$C_ACCENT$C_BOLD" "$C_RESET"
    read -r -p "$(t "Mettre à jour (${PENDING[*]/#hyprdesk/$PRODUIT}) ? [O/n] " "Update (${PENDING[*]/#hyprdesk/$PRODUIT})? [Y/n] ")" a
    [[ -z "$a" || "$a" =~ ^[oOyY] ]] || { hd_info "$(t "rien n'a été modifié" "nothing was changed")"; exit 0; }
fi

# -- Application -----------------------------------------------------------------------------
DONE=()
FAILED=()   # ce qui n'a pas pu être mis à jour (bilan, verdict de la fenêtre)
((BEHIND > 0)) && [[ -z "$DIRTY" ]] && hd_event plan update-pull "⬇" "$(t "Récupération" "Pull")"
[[ " ${PENDING[*]} " == *" hyprdesk "* ]] && hd_event plan update-hyprdesk "📦" "$PRODUIT"
[[ -n "$LYRA_NEW" ]] && hd_event plan update-lyra "🤖" "LYRA"
[[ -n "$MYMFA_NEW" ]] && hd_event plan update-mymfa "🔑" "myMFA"
[[ -n "$HYPRBARS_NEW" ]] && hd_event plan update-hyprbars "🪟" "Hyprbars"
greeter_stale && hd_event plan update-greeter "🚪" "$(t "Écran de connexion" "Login screen")"
session_stale && hd_event plan update-session "🖥" "Session"
if ((BEHIND > 0)) && [[ -z "$DIRTY" && -z "$RELEASE" ]] && [[ "${HYPRDESK_REQUIRE_SIGNATURE:-0}" == 1 ]]; then
    # Rien n'est tiré ni lancé si le commit distant n'est pas signé par une
    # clé de confiance (gpg.ssh.allowedSignersFile ou trousseau GnuPG).
    if ! git verify-commit "$UP_C" >>"$HD_LOG" 2>&1; then
        hd_die_line "$(t "commit $UP_C non signé ou signature non reconnue (HYPRDESK_REQUIRE_SIGNATURE=1) : rien n'est tiré" "commit $UP_C unsigned or signature not trusted (HYPRDESK_REQUIRE_SIGNATURE=1): nothing pulled")"
        exit 1
    fi
    hd_ok "$(t "signature du commit $UP_C vérifiée" "commit $UP_C signature verified")"
fi
if ((BEHIND > 0)) && [[ -z "$DIRTY" ]]; then
    HD_STEP_ID=update-pull
    hd_step "⬇" "Récupération" "Pull"
    # Le commit relevé (et vérifié) plus haut, pas ce que le dépôt distant
    # donnerait maintenant.
    hd_run "git merge --ff-only ${UP_C:0:12}" git merge -q --ff-only "$UP_C"
fi
if [[ " ${PENDING[*]} " == *" hyprdesk "* ]]; then
    # Les options de la dernière installation : mêmes choix, sans repasser
    # par l'écran de connexion (déjà en place ou refusé) ni les questions.
    OPTS=()
    if [[ -f "$OPTIONS" ]]; then
        while IFS= read -r o; do
            # --widget-deps : fait à l'installation, rien à réinstaller.
            [[ -z "$o" || "$o" == --greeter || "$o" == --widget-deps ]] && continue
            # Applications : d'après ce qui est installé (plus bas).
            if ((APPS_SEPAREES)); then
                app="${o#--}"; app="${app#no-}"
                case "$app" in apps|note-calc) continue ;; esac
                [[ " ${HYPRDESK_APPS[*]} " == *" $app "* ]] && continue
            fi
            OPTS+=("$o")
        done < "$OPTIONS"
    fi
    # Une application retirée depuis ne revient pas, une ajoutée suit.
    if ((APPS_SEPAREES)); then
        for a in "${APPS_ABSENT[@]}"; do OPTS+=("--no-$a"); done
    fi
    # Les deux bureaux sont peut-être là : celui-ci, pas l'autre.
    [[ " ${OPTS[*]:-} " == *" --compositor "* ]] || OPTS+=(--compositor "$COMPOSITEUR")
    [[ " ${OPTS[*]:-} " == *" --from-source "* || "$FROM_SOURCE" == 0 ]] || OPTS+=(--from-source)
    [[ " ${OPTS[*]:-} " == *" --no-greeter "* ]] || OPTS+=(--no-greeter)
    [[ " ${OPTS[*]:-} " == *" --optional-deps "* ]] || OPTS+=(--optional-deps none)
    HD_STEP_ID=update-hyprdesk
    hd_step "📦" "Kinesis" "Kinesis"
    hd_note "scripts/install.sh ${OPTS[*]}"
    # Le script relancé : sa version tirée à l'instant. Ses évènements sont
    # ceux d'une sous-étape (HYPRDESK_EVENTS_SCOPE=sub).
    if HYPRDESK_EVENTS_SCOPE=sub scripts/install.sh "${OPTS[@]}"; then
        DONE+=("$PRODUIT $(git rev-parse --short HEAD)")
    else
        hd_ko "$(t "installation incomplète : voir le bilan ci-dessus" "install incomplete: see the report above")"
        FAILED+=("Kinesis")
    fi
fi
HD_STEP_TOTAL=0
if [[ -n "$LYRA_NEW" ]]; then
    HD_STEP_ID=update-lyra
    hd_step "🤖" "LYRA" "LYRA"
    if hd_run "$(t "sources" "sources")" git -C "$LYRA_SRC" checkout -q FETCH_HEAD \
        && hd_run "$(t "compilation du serveur d'outils de LYRA" "building the LYRA tool server")" \
            cargo build --release --locked --manifest-path "$LYRA_SRC/Cargo.toml" -p hyprpanel-server \
        && install -m755 "$LYRA_SRC/target/release/hyprpanel" "$BIN_DIR/"; then
        # hyprdesk relance son serveur d'outils ; s'il est encore tenu par systemd, lui.
        systemctl --user try-restart hyprpanel.service 2>/dev/null || true
        pkill -u "$(id -u)" -f '/hyprpanel serve$' 2>/dev/null || true
        hd_ok "LYRA : $LYRA_NEW"
        DONE+=("LYRA")
    else
        hd_warn "$(t "LYRA non mise à jour (voir le journal)" "LYRA not updated (see the log)")"
        FAILED+=("LYRA")
    fi
fi
if [[ -n "$MYMFA_NEW" ]]; then
    HD_STEP_ID=update-mymfa
    hd_step "🔑" "myMFA" "myMFA"
    if hd_run "$(t "sources" "sources")" git -C "$MYMFA_SRC" checkout -q FETCH_HEAD \
        && hd_run "$(t "compilation et installation de myMFA" "building and installing myMFA")" \
            bash "$MYMFA_SRC/linux/scripts/installer.sh"; then
        hd_ok "myMFA : $MYMFA_NEW"
        DONE+=("myMFA")
        PAM_LIB="$MYMFA_SRC/linux/target/release/libpam_mymfa.so"
        for d in /usr/lib/security /usr/lib64/security "/usr/lib/$(uname -m)-linux-gnu/security" "/lib/$(uname -m)-linux-gnu/security"; do
            if [[ -f "$d/pam_mymfa.so" ]] && ! cmp -s "$PAM_LIB" "$d/pam_mymfa.so"; then
                # « || true » : l'échec de la mise à jour du module n'arrête pas
                # la suite ; l'ancien module reste en place.
                # shellcheck disable=SC2015
                hd_sudo_ready "$(t "mettre à jour le module PAM de myMFA" "update the myMFA PAM module")" \
                    && hd_run "$(t "module PAM" "PAM module")" hyprdesk_root install -D -o root -g root -m0755 "$PAM_LIB" "$d/pam_mymfa.so" || true
            fi
        done
    else
        hd_warn "$(t "myMFA non mis à jour (voir le journal)" "myMFA not updated (see the log)")"
        FAILED+=("myMFA")
    fi
fi
if [[ -n "$HYPRBARS_NEW" ]]; then
    HD_STEP_ID=update-hyprbars
    hd_step "🪟" "Hyprbars" "Hyprbars"
    # Questions de hyprpm posées à l'utilisateur (plus de « yes | », MLG-154) :
    # au premier plan, entrée reliée au terminal ; sans terminal, sautée.
    hb_update() {
        hd_info "$(t "en-têtes et plugins (hyprpm update)" "headers and plugins (hyprpm update)")"
        printf '\n### %s — hyprpm update\n' "$(date +%T)" >>"$HD_LOG"
        hyprpm update > >(tee -a "$HD_LOG") 2>&1
    }
    if [[ ! -t 0 ]]; then
        hd_warn "$(t "sans terminal : hyprpm pose des questions, Hyprbars non recompilé (hyprpm update au terminal)" "no terminal: hyprpm asks questions, Hyprbars not rebuilt (hyprpm update in a terminal)")"
        FAILED+=("Hyprbars")
    elif hd_sudo_ready "$(t "recompiler les plugins de Hyprland (hyprpm)" "rebuild the Hyprland plugins (hyprpm)")" \
        && hb_update; then
        printf '%s\n' "$HYPRBARS_NEW" > "$STATE_DIR/hyprbars-hyprland"
        hd_ok "Hyprbars : Hyprland $(hyprdesk_hyprland_running || true)"
        DONE+=("Hyprbars")
    else
        hd_warn "$(t "Hyprbars non recompilé (voir le journal) : hyprpm update" "Hyprbars not rebuilt (see the log): hyprpm update")"
        FAILED+=("Hyprbars")
    fi
fi
# Écran de connexion : copie du binaire rafraîchie (après la réinstallation).
if greeter_stale; then
    HD_STEP_ID=update-greeter
    hd_step "🚪" "Écran de connexion" "Login screen"
    # Le binaire compilé est d'abord installé en root, puis c'est cette
    # copie root qui est lancée : jamais ~/.local/bin en root (MLG-152).
    if hd_sudo_ready "$(t "mettre à jour l'écran de connexion" "update the login screen")" \
        && hd_run "$(t "copie root du binaire" "root copy of the binary") (/usr/local/bin/hyprdesk)" hyprdesk_root_install_build "$BIN_DIR/hyprdesk" \
        && hd_run "$(t "profil de l'écran de connexion" "login screen profile")" hyprdesk_greeter_root /usr/local/bin/hyprdesk install; then
        DONE+=("$(t "écran de connexion" "login screen")")
    else
        hd_warn "$(t "écran de connexion non mis à jour : sudo hyprdesk greeter setup install" "login screen not updated: sudo hyprdesk greeter setup install")"
        FAILED+=("$(t "écran de connexion" "login screen")")
    fi
fi
# Session « hyprdesk » : la copie du dépôt tiré à l'instant (install.sh l'a
# peut-être déjà posée).
if session_stale; then
    HD_STEP_ID=update-session
    hd_step "🖥" "Session" "Session"
    if hd_sudo_ready "$(t "remettre à jour la session « hyprdesk »" "update the “hyprdesk” session")" \
        && hd_run "$(t "session « hyprdesk »" "“hyprdesk” session") ($HYPRDESK_SESSION_FILE)" hyprdesk_session_install; then
        hd_ok "$(t "Hyprland par start-hyprland à la prochaine connexion" "Hyprland through start-hyprland at next login")"
        DONE+=("session")
    else
        hd_warn "$(t "session non mise à jour : sudo install -m0644 assets/hyprdesk.desktop $HYPRDESK_SESSION_FILE" \
                     "session not updated: sudo install -m0644 assets/hyprdesk.desktop $HYPRDESK_SESSION_FILE")"
        FAILED+=("session")
    fi
fi

# Dépendances facultatives qui manquent après la mise à jour (une version
# nouvelle peut en demander une) : la table tirée à l'instant.
if ((${#DONE[@]} > 0)) && [[ -n "$(hyprdesk_optdeps_missing)" ]]; then
    HD_STEP_ID=update-optional
    hd_step "🩺" "Dépendances facultatives" "Optional dependencies"
    hyprdesk_optdeps_scan
    if ((${#OPT_PKGS[@]} == 0)); then
        hd_info "$(t "absentes des dépôts : à installer à la main" "not in the repositories: to install by hand") (${OPT_MANUAL[*]})"
    elif hyprdesk_optdeps_offer "$OPT_DEPS"; then
        ((${#OPT_CHOSEN[@]} == 0)) || { hd_ok "$(hyprdesk_optdeps_count) $(t "présentes désormais" "present now")"; DONE+=("${OPT_CHOSEN[@]}"); }
    else
        hd_warn "$(t "dépendances facultatives non installées (voir le journal)" "optional dependencies not installed (see the log)")"
        FAILED+=("$(t "dépendances facultatives" "optional dependencies")")
    fi
fi

if ((${#DONE[@]} > 0)); then
    # sed (plutôt que ${var//…}) : joint par la virgule IFS puis « , » -> « ,  ».
    # shellcheck disable=SC2001
    hd_panel "$C_GREEN" "$C_GREEN$C_BOLD$I_OK $(t "Mis à jour :" "Updated:") $(IFS=,; echo "${DONE[*]}" | sed 's/,/, /g')$C_RESET"
else
    hd_panel "$C_YELLOW" "$C_YELLOW$C_BOLD$I_WARN $(t "Rien n'a pu être mis à jour : voir ci-dessus" "Nothing could be updated: see above")$C_RESET"
fi
echo
# Verdict de la fenêtre : tout fait, fait en partie (bilan), ou rien.
if ((${#DONE[@]} == 0)); then
    hd_event end failed
elif ((${#FAILED[@]} > 0)); then
    hd_event end todo
else
    hd_event end ok
fi
