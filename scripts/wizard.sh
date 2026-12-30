#!/usr/bin/env bash
# shellcheck disable=SC2034,SC2015,SC1111
# (SC2034 : HYPRDESK_ROOT lu par deps.sh sourcé plus bas ; SC2015 : les
# « cond && affiche || affiche » du récapitulatif sont voulus, les deux branches
# affichent ; SC1111 : “ ” typographiques des traductions anglaises.)
# Assistant d'installation de Kinesis, sourcé par scripts/install.sh lancé
# sans option au terminal (on ne lance pas ce fichier soi-même).
#
# 7 étapes : langue, compositeur, contrôles préalables, mode, clavier, options,
# récapitulatif ; puis install.sh est relancé avec les options choisies : ses
# étapes numérotées, le bilan et ce qu'il reste à faire. Questions, valeurs
# par défaut et options passées à install.sh viennent du modèle
# (scripts/install-plan.sh), le même que celui de l'assistant iced.
#
# Interface : whiptail s'il est là (paquet libnewt / whiptail / newt), aux
# couleurs de Kinesis ; sinon questions au terminal, en couleur. Un critère
# de base manquant arrête tout juste après la langue. Rien n'est modifié avant
# la confirmation finale.
#   HYPRDESK_INSTALLER_TUI=0   questions au terminal même avec whiptail
#   HYPRDESK_COLOR=0 / NO_COLOR, HYPRDESK_ASCII=1   voir scripts/ui.sh
UI=fr
[[ "${LANG:-}" == fr* ]] || UI=en
export UI
HYPRDESK_ROOT="$PWD"
# shellcheck source=deps.sh disable=SC1091
source scripts/deps.sh
# shellcheck source=install-plan.sh disable=SC1091
source scripts/install-plan.sh
t() { hyprdesk_t "$@"; }

TUI=0
command -v whiptail >/dev/null 2>&1 && [[ "${HYPRDESK_INSTALLER_TUI:-1}" != 0 ]] && TUI=1
TITLE=" Kinesis "
WIZ_N=0
WIZ_TOTAL=7
WIZ_NAME=""

# Couleurs de whiptail : fond sombre, accent violet de hyprdesk.
export NEWT_COLORS='
root=white,black
roottext=brightmagenta,black
window=white,black
shadow=black,black
border=magenta,black
title=brightmagenta,black
textbox=white,black
acttextbox=white,black
label=white,black
button=black,magenta
actbutton=white,magenta
compactbutton=brightmagenta,black
listbox=white,black
actlistbox=black,magenta
sellistbox=brightmagenta,black
actsellistbox=black,brightmagenta
checkbox=white,black
actcheckbox=black,magenta
entry=white,black
disentry=gray,black
helpline=black,magenta
emptyscale=,black
fullscale=,magenta
'

# wiz <titre fr> <titre en> : passe à l'étape suivante de l'assistant.
wiz() {
    WIZ_N=$((WIZ_N + 1))
    WIZ_NAME="$(t "$1" "$2")"
    if [[ "$TUI" == 0 ]]; then
        printf '\n%s%s %d/%d%s %s  %s%s%s\n' "$C_ACCENT$C_BOLD" "$I_STEP" "$WIZ_N" "$WIZ_TOTAL" "$C_RESET" \
            "$(hd_progress "$WIZ_N" "$WIZ_TOTAL")" "$C_BOLD" "$WIZ_NAME" "$C_RESET"
    fi
}
# Bandeau du haut de l'écran whiptail : où l'on en est.
backtitle() {
    local bar="" i
    for ((i = 1; i <= WIZ_TOTAL; i++)); do
        if ((i <= WIZ_N)); then bar+="$I_FULL"; else bar+="$I_EMPTY"; fi
    done
    printf ' Kinesis · %s   %s  %s %d/%d : %s' "$(t "assistant d'installation" "setup assistant")" "$bar" \
        "$(t "étape" "step")" "$WIZ_N" "$WIZ_TOTAL" "$WIZ_NAME"
}
wt() { whiptail --backtitle "$(backtitle)" --title "$TITLE" "$@"; }
# Dimensions des boîtes : celles demandées, réduites à la taille du terminal.
wh() { local l; l="$(tput lines 2>/dev/null || echo 24)"; ((l - 2 < $1)) && echo $((l - 2)) || echo "$1"; }
ww() { local c; c="$(tput cols 2>/dev/null || echo 80)"; ((c - 4 < $1)) && echo $((c - 4)) || echo "$1"; }

# -- Briques d'interface (whiptail, ou terminal) --------------------------------

# menu <texte> <défaut> <clé> <libellé> [<clé> <libellé>…] : la clé choisie.
menu() {
    local text="$1" def="$2"; shift 2
    if [[ "$TUI" == 1 ]]; then
        wt --default-item "$def" --ok-button "$(t "Suivant" "Next")" --cancel-button "$(t "Quitter" "Quit")" \
            --menu "$text" "$(wh 22)" "$(ww 74)" 12 "$@" 3>&1 1>&2 2>&3
        return
    fi
    local keys=() i=1 n mark
    printf '   %s\n' "$text" >&2
    while [ $# -gt 0 ]; do
        keys+=("$1")
        mark=""
        [[ "$1" == "$def" ]] && mark=" $C_GREEN$(t "(par défaut)" "(default)")$C_RESET"
        printf '   %s%2d%s  %s%s\n' "$C_ACCENT$C_BOLD" "$i" "$C_RESET" "$2" "$mark" >&2
        i=$((i + 1)); shift 2
    done
    read -r -p "   $C_ACCENT$C_BOLD?$C_RESET $(t "numéro (Entrée : défaut)" "number (Enter: default)") " n
    if [[ -z "$n" ]]; then echo "$def"; return; fi
    [[ "$n" =~ ^[0-9]+$ ]] && (( n >= 1 && n <= ${#keys[@]} )) && { echo "${keys[$((n - 1))]}"; return; }
    echo "$def"
}

# input <texte> <défaut>
input() {
    if [[ "$TUI" == 1 ]]; then
        wt --inputbox "$1" "$(wh 10)" "$(ww 74)" "$2" 3>&1 1>&2 2>&3
        return
    fi
    local v
    read -r -p "   $C_ACCENT$C_BOLD?$C_RESET $1 [$2] " v
    echo "${v:-$2}"
}

# checklist <texte> <clé> <libellé> <on|off> […] : clés cochées, séparées par des espaces.
checklist() {
    local text="$1"; shift
    if [[ "$TUI" == 1 ]]; then
        wt --separate-output --ok-button "$(t "Suivant" "Next")" --cancel-button "$(t "Quitter" "Quit")" \
            --checklist "$text" "$(wh 22)" "$(ww 78)" 10 "$@" 3>&1 1>&2 2>&3 | tr '\n' ' '
        return
    fi
    local out=() a box
    printf '   %s\n' "$(t "Répondez o (oui) ou n (non) ; Entrée : la valeur en majuscule." "Answer y (yes) or n (no); Enter: the capitalised value.")" >&2
    while [ $# -gt 0 ]; do
        local def="n"; [[ "$3" == on ]] && def="o"
        read -r -p "   $C_ACCENT$I_DOT$C_RESET $2 ? [$( [[ "$def" == o ]] && t "O/n" "Y/n" || t "o/N" "y/N")] " a
        a="${a:-$def}"
        if [[ "$a" =~ ^[oOyY] ]]; then out+=("$1"); box="$C_GREEN$I_OK$C_RESET"; else box="$C_GREY—$C_RESET"; fi
        # La réponse remplace la question : ✔ choisi, — non.
        printf '\e[1A\r\e[K   %s %s\n' "$box" "$2" >&2
        shift 3
    done
    echo "${out[*]:-}"
}

# yesno <texte> [<oui> <non>] : vrai pour oui.
yesno() {
    if [[ "$TUI" == 1 ]]; then
        wt --yes-button "${2:-$(t "Oui" "Yes")}" --no-button "${3:-$(t "Non" "No")}" --yesno "$1" "$(wh 26)" "$(ww 80)"
        return
    fi
    local a
    printf '%s\n' "$1" | sed 's/^/   /' >&2
    read -r -p "   $C_ACCENT$C_BOLD?$C_RESET ${2:-$(t "Continuer" "Continue")} ? [$(t "o/N" "y/N")] " a
    [[ "$a" =~ ^[oOyY] ]]
}

# message <texte> [<bouton>] : à lire, puis Entrée.
message() {
    if [[ "$TUI" == 1 ]]; then
        wt --ok-button "${2:-$(t "Suivant" "Next")}" --msgbox "$1" "$(wh 26)" "$(ww 80)"
        return
    fi
    printf '%s\n' "$1" | sed 's/^/   /' >&2
}

quit() {
    [[ "$TUI" == 1 ]] && clear 2>/dev/null
    echo
    hd_info "$(t "Assistant quitté : rien n'a été modifié." "Assistant closed: nothing was changed.")"
    exit 1
}

# -- 1. Langue -----------------------------------------------------------------------
if [[ "$TUI" == 0 ]]; then
    hd_banner "Kinesis · $(t "assistant d'installation" "setup assistant")" \
        "$(t "7 étapes, puis l'installation. Rien n'est modifié avant la confirmation." \
             "7 steps, then the install. Nothing is changed before you confirm.")"
fi
# Le modèle : compositeur et mode retenus ou déduits, sondes (rien n'est modifié).
COMPOSITEUR="" COMPOSITEUR_FROM=""
plan_compositeur_resolve
plan_mode_resolve
plan_probe
# items_of <id> : « valeur libellé » des options proposées d'un choix.
items_of() {
    local v st l d
    while IFS=$'\037' read -r v st l d; do
        [[ "$st" == offered ]] && printf '%s\n%s\n' "$v" "$l"
    done < <(plan_options "$1")
}
PLAN_TEXT="$(plan_choices)"
plan_choice lang
mapfile -t ITEMS < <(items_of lang)
wiz "Langue" "Language"
# whiptail efface le relevé que install.sh vient d'afficher : redit ici en bref,
# en entier à l'étape 3 (MLG-831).
LANG_TEXT="Langue / Language"
if [[ "$TUI" == 1 ]]; then
    MANQUE="$(hyprdesk_prereqs_missing | paste -sd, - | sed 's/,/, /g')"
    LANG_TEXT+="
$(t "Prérequis" "Prerequisites") : ${MANQUE:-$(t "tous présents" "all present")}
$(t "Dépendances facultatives absentes" "Missing optional dependencies") : $(hyprdesk_optdeps_missing "$(hyprdesk_pm)" | grep -c .)"
fi
LANG_CHOICE="$(menu "$LANG_TEXT" "$UI" "${ITEMS[@]}")" || quit
case "$LANG_CHOICE" in fr) UI=fr ;; en) UI=en ;; esac
WIZ_NAME="$(t "Langue" "Language")"
# Libellés du modèle dans la langue choisie.
PLAN_TEXT="$(plan_choices)"

# choix_enum <id> <défaut de repli> : demande un choix du modèle ; les options
# non proposées sont dites, avec leur raison.
choix_enum() {
    local texte defaut="$2" v st l d
    local -a items=()
    plan_choice "$1"
    texte="$PC_LABEL ($PC_DETAIL)"
    while IFS=$'\037' read -r v st l d; do
        if [[ "$st" == offered ]]; then
            items+=("$v" "$l")
            [[ "$v" == "$PC_VALUE" ]] && defaut="$v"
            texte+="
  · $l${d:+ : $d}"
        else
            texte+="
  · $l : $(t "non proposé" "not offered") ($d)"
        fi
    done < <(plan_options "$1")
    menu "$texte" "$defaut" "${items[@]}"
}

# -- 2. Compositeur --------------------------------------------------------------------
# Avant les contrôles : Hyprland n'est demandé que s'il est choisi.
wiz "Compositeur" "Compositor"
COMPOSITEUR="$(choix_enum compositor hyprland)" || quit
COMPOSITEUR_FROM=explicit
plan_compositeur_resolve
MODE="" MODE_FROM=""
plan_mode_resolve
plan_probe
PLAN_TEXT="$(plan_choices)"

# -- 3. Contrôles préalables : rien ne va plus loin si un critère de base manque ------
wiz "Contrôles et dépendances" "Checks and dependencies"
WELCOME="$(t "Bienvenue ! Cet assistant installe le bureau sur $(plan_compositeur_label "$COMPOSITEUR")." "Welcome! This assistant installs the desktop on $(plan_compositeur_label "$COMPOSITEUR").")

$(t "  1. Langue                  ✔
  2. Compositeur             ✔
  3. Contrôles, dépendances  ← maintenant
  4. Mode : complète (greetd), ou dans la session courante
  5. Clavier
  6. Options
  7. Récapitulatif, puis installation (5 à 10 min la première fois)" \
"  1. Language                ✔
  2. Compositor              ✔
  3. Checks, dependencies    ← now
  4. Mode: full (greetd), or in the current session
  5. Keyboard
  6. Options
  7. Summary, then install (5 to 10 min the first time)")

$(t "Rien n'est modifié avant votre confirmation à l'étape 7. À la fin, un bilan
dit ce qui marche et ce qu'il reste à faire." "Nothing is changed before you confirm at step 7. At the end, a report
says what works and what is left to do.")

$(if [[ "$COMPOSITEUR" == kinesis ]]; then t "Essai sans risque : Kinesis et le bureau ont leurs dossiers et leur session ;
votre configuration Hyprland n'est ni lue ni modifiée. Pour revenir en
arrière, à tout moment :
  ./scripts/uninstall.sh              retire Kinesis et le bureau" \
"Risk-free trial: Kinesis and the desktop have their own folders and session;
your Hyprland configuration is neither read nor changed. To go back, at any
time:
  ./scripts/uninstall.sh              removes Kinesis and the desktop"
else t "Essai sans risque : avant de toucher à quoi que ce soit, l'installation
sauvegarde l'état actuel (configuration Hyprland, thèmes, applications par
défaut, services, écran de connexion, paquets ajoutés). Pour revenir en
arrière, à tout moment :
  ./scripts/uninstall.sh --restore    tout remis comme avant Kinesis" \
"Risk-free trial: before touching anything, the install backs up the current
state (Hyprland configuration, themes, default applications, services, login
screen, added packages). To go back, at any time:
  ./scripts/uninstall.sh --restore    everything put back as before Kinesis"
fi)"
PREFLIGHT=0
REPORT=""
if [[ "$TUI" == 1 ]]; then
    message "$WELCOME

$(t "Suivant : contrôles préalables (quelques secondes)." "Next: preflight checks (a few seconds).")" || quit
    # Texte sans couleurs pour whiptail.
    REPORT="$(hd_plain; HD_PREFLIGHT_HEADER=0 hyprdesk_preflight 2>&1)" || PREFLIGHT=$?
else
    printf '%s\n' "$WELCOME" | sed 's/^/   /'
    echo
    HD_PREFLIGHT_HEADER=0 hyprdesk_preflight || PREFLIGHT=$?
fi
if [[ "$PREFLIGHT" == 3 ]] && [[ -n "$(hyprdesk_pm)" ]]; then
    # Seul Hyprland est trop ancien : proposé ici, puis reconnexion.
    if yesno "$REPORT

$(t "Seul Hyprland bloque. Le mettre à jour maintenant ?
Ensuite : se reconnecter, puis relancer l'assistant." "Only Hyprland is blocking. Update it now?
Then: log out and back in, and run the assistant again.")" "$(t "Mettre à jour" "Update")" "$(t "Quitter" "Quit")"; then
        [[ "$TUI" == 1 ]] && clear 2>/dev/null
        hd_step "⬆" "Mise à jour de Hyprland" "Updating Hyprland"
        hd_sudo_ready "$(t "mettre Hyprland à jour" "update Hyprland")" || exit 1
        hd_run "$(t "mise à jour de Hyprland" "updating Hyprland")" hyprdesk_upgrade_hyprland || exit 1
        hd_ok "Hyprland $(hyprdesk_hyprland_installed || echo '?')"
        hd_panel "$C_YELLOW" "$C_YELLOW$C_BOLD$I_WARN $(t "Il reste à faire :" "Left to do:")$C_RESET" \
            "1. $(t "fermez la session et reconnectez-vous" "log out and back in")" \
            "2. $(t "relancez" "run again") $C_BOLD./scripts/install.sh$C_RESET"
        echo
    fi
    exit 1
elif [[ "$PREFLIGHT" != 0 ]]; then
    if [[ "$TUI" == 1 ]]; then
        message "$REPORT" "$(t "Quitter" "Quit")" || true
        clear 2>/dev/null
        # Le même bilan au terminal, en couleur, pour le garder sous les yeux.
        hyprdesk_preflight || true
    fi
    exit 1
fi
if [[ "$TUI" == 1 ]]; then
    message "$REPORT

$(t "Tout est en ordre. Suivant : le mode d'installation." "All good. Next: the install mode.")" || quit
fi

# Les facultatives absentes : décidé ici, l'installation ne s'arrête plus pour
# le demander. Rien ne manque : rien à demander.
OPT_DEPS_CHOISIES=""
if [[ -n "$(hyprdesk_optdeps_missing "$(hyprdesk_pm)")" ]]; then
    OPT_DEPS_CHOISIES="$(choix_enum optional_deps ask)" || quit
fi

# -- 4. Mode d'installation ---------------------------------------------------------
wiz "Mode d'installation" "Install mode"
MODE="$(choix_enum mode hyprland)" || quit
MODE_FROM=explicit

# -- 5. Clavier ---------------------------------------------------------------------
wiz "Clavier" "Keyboard"
plan_choice keyboard
KB_TEXT="$PC_LABEL"
KB_HELP="$PC_DETAIL"
CURRENT="$PC_VALUE"
mapfile -t KB_ITEMS < <(items_of keyboard)
KB_ITEMS+=(other "$(t "Autre…" "Other…")")
KEYBOARD="$(menu "$KB_TEXT" "$CURRENT" "${KB_ITEMS[@]}")" || quit
if [[ "$KEYBOARD" == other ]]; then
    KEYBOARD="$(input "$KB_HELP" "$CURRENT")" || quit
fi

# -- 6. Options ----------------------------------------------------------------------
# Les oui/non du modèle : proposés cochés ou non d'après leur valeur par
# défaut ; ceux déjà en place ou indisponibles vont au récapitulatif.
wiz "Options" "Options"
BOOL_IDS=()
CHECK_ITEMS=()
while IFS=$'\037' read -r tp id k st v a l d; do
    [[ "$tp" == choice && "$k" == bool ]] || continue
    BOOL_IDS+=("$id")
    [[ "$st" == offered ]] || continue
    CHECK_ITEMS+=("$id" "$l${d:+ ($d)}" "$([[ "$v" == 1 ]] && echo on || echo off)")
done < <(printf '%s\n' "$PLAN_TEXT" | tr '\t' '\037')
OPTIONS="$(checklist "$(t "Options à activer (espace : cocher, Entrée : suivant)" "Options to enable (space: toggle, Enter: next)")" \
    "${CHECK_ITEMS[@]}")" || quit
has() { [[ " $OPTIONS " == *" $1 "* ]]; }

# -- 7. Récapitulatif ------------------------------------------------------------
wiz "Récapitulatif" "Summary"
# Options de install.sh : celles du modèle pour chaque réponse.
ARGS=()
add_args() { local x; while IFS= read -r x; do [[ -n "$x" ]] && ARGS+=("$x"); done < <(plan_args_for "$@"); }
plan_choice compositor && add_args enum "$PC_ARG" "$COMPOSITEUR"
plan_choice mode && add_args enum "$PC_ARG" "$MODE"
[[ -z "$OPT_DEPS_CHOISIES" ]] || { plan_choice optional_deps && add_args enum "$PC_ARG" "$OPT_DEPS_CHOISIES"; }
plan_choice lang && add_args enum "$PC_ARG" "$LANG_CHOICE"
plan_choice keyboard && add_args text "$PC_ARG" "$KEYBOARD"
for id in "${BOOL_IDS[@]}"; do
    plan_choice "$id" && [[ "$PC_STATE" == offered ]] || continue
    if has "$id"; then add_args bool "$PC_ARG" 1; else add_args bool "$PC_ARG" 0; fi
done
# Où l'état d'origine est (ou sera) gardé ; déjà là : celui d'une installation précédente.
ORIGINE_DIR_SHOWN="${XDG_STATE_HOME:-$HOME/.local/state}/hyprdesk/origine"
if [[ -f "$ORIGINE_DIR_SHOWN/manifest" ]]; then
    ORIGINE_DIR_SHOWN="${ORIGINE_DIR_SHOWN/#$HOME/\~}, $(t "déjà gardé le" "already kept on") $(sed -n 's/^date \(.\{10\}\).*/\1/p' "$ORIGINE_DIR_SHOWN/manifest")"
else
    ORIGINE_DIR_SHOWN="${ORIGINE_DIR_SHOWN/#$HOME/\~}"
fi
# Colonnes alignées en caractères (printf et ${#x} peuvent compter des octets).
row() { local n=$((34 - $(hd_strlen "$1"))); ((n < 1)) && n=1; printf '  %s%*s%s\n' "$1" "$n" "" "$2"; }
ROWS="$(row "$(t "Compositeur" "Compositor")" "$(plan_compositeur_label "$COMPOSITEUR")")
$(row "$(t "Mode" "Mode")" "$(plan_mode_label "$MODE")")
$(row "$(t "Langue" "Language")" "$LANG_CHOICE")
$(row "$(t "Clavier" "Keyboard")" "$KEYBOARD")"
for id in "${BOOL_IDS[@]}"; do
    plan_choice "$id" || continue
    case "$PC_STATE" in
        offered) if has "$id"; then V="$(t "oui" "yes")"; else V="$(t "non" "no")"; fi ;;
        *) V="$PC_DETAIL" ;;
    esac
    # Libellé court : avant la virgule ou la parenthèse.
    L="${PC_LABEL%%,*}"; L="${L%% (*}"
    ROWS+="
$(row "$L" "$V")"
done
SUMMARY="$(t "Contrôles préalables : tout est en ordre ✔" "Preflight checks: all good ✔")

$ROWS

$( # Avec Kinesis, rien à remettre comme avant : ses fichiers sont à part.
    retour="./scripts/uninstall.sh --restore"
    [[ "$COMPOSITEUR" != kinesis ]] || retour="./scripts/uninstall.sh"
    t "Ensuite : compilation et installation en étapes numérotées (5 à 10 min la
première fois), puis un bilan dit ce qu'il reste à faire. sudo est demandé
pour les paquets, le clavier du système et l'écran de connexion. Le mode se
change en relançant l'installation.

Sauvegarde avant toute modification (${ORIGINE_DIR_SHOWN}) ; marche
arrière à tout moment : $retour (essai : --dry-run)." "Then: build and install in numbered steps (5 to 10 min the first time).
Then a report says what is left to do. sudo is asked
for packages, the system keyboard and the login screen. The mode is changed
by running the install again.

Backed up before any change (${ORIGINE_DIR_SHOWN}); go back at any
time: $retour (try first: --dry-run).")"
yesno "$SUMMARY" "$(t "Installer" "Install")" "$(t "Annuler" "Cancel")" || quit

# -- Installation et bilan ------------------------------------------------------
[[ "$TUI" == 1 ]] && clear 2>/dev/null
hd_note "scripts/install.sh ${ARGS[*]}"
exec scripts/install.sh "${ARGS[@]}"
