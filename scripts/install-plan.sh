#!/usr/bin/env bash
# shellcheck disable=SC2034,SC1111
# (SC2034 : PLAN_* lues par install.sh et wizard.sh, qui sourcent ce fichier ;
#  SC1111 : “ ” typographiques des traductions anglaises.)
# Modèle de l'installation (MLG-423) : les choix et les étapes, source unique
# des deux interfaces. Sourcé par scripts/install.sh après deps.sh (hyprdesk_t,
# hyprdesk_pm, sondes) ; on ne lance pas ce fichier soi-même.
#
#   - l'assistant texte (scripts/wizard.sh) en tire ses questions, leurs
#     valeurs par défaut et son récapitulatif ;
#   - install.sh en tire le nombre, l'ordre et le titre de ses étapes
#     (plan_step <id>) ;
#   - « install.sh --plan [options] » l'imprime, sans rien modifier, pour
#     l'assistant iced (src/install_plan.rs, qui lit le même format).
#
# Format de --plan : une ligne par élément, champs séparés par une tabulation.
#   plan    1
#   choice  <id> <type> <état> <valeur> <option> <libellé> <détail>
#   option  <id du choix> <valeur> <état> <libellé> <détail>
#   check   <id> <ok|todo|bad> <libellé> <détail>
#   step    <id> <icône> <libellé>
# check : ce poste, relevé avant toute question. ok : rempli ; todo : à
# installer (id « prereq », un par prérequis manquant) ; bad : l'installation
# s'arrêterait dessus. Un hyprdesk d'avant saute ces lignes.
# <type> : enum (une valeur parmi les lignes option), bool (1 ou 0), text
# (texte libre, lignes option = suggestions). <état> : offered (question
# posée), kept (déjà en place, pas de question), unavailable (pas proposé,
# le détail dit pourquoi). <option> : ce que le choix donne à install.sh —
# « --x » suivi de la valeur (enum, text), « <si oui>|<si non> » (bool, un
# côté peut être vide).

PLAN_FORMAT=1

# Kinesis : son commit, sa première release, ses fichiers.
# shellcheck source=versions.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/versions.sh"
# shellcheck source=kinesis.sh disable=SC1091
source "$(dirname "${BASH_SOURCE[0]}")/kinesis.sh"

# -- Compositeur --------------------------------------------------------------------
# kinesis (défaut) : le paquet kinesis_desktop, qui apporte Kinesis et le
# bureau ; hyprland : le paquet hyprdesk, sur un Hyprland 0.57 ou plus déjà
# installé. Les deux s'installent côte à côte, chacun sa session.

# plan_compositeur_resolve : COMPOSITEUR et COMPOSITEUR_FROM.
#   explicit   --compositor
#   session    la session Kinesis en cours
#   installed  celui du bureau déjà là : une mise à jour n'en change jamais
#   default    kinesis
#   repli      hyprland, cette release n'ayant pas encore le paquet de Kinesis
plan_compositeur_resolve() {
    local r="${HYPRDESK_RACINE:-}" sur_hyprland=0 sur_kinesis=0
    if [[ -n "${COMPOSITEUR:-}" ]]; then
        COMPOSITEUR_FROM="${COMPOSITEUR_FROM:-explicit}"
    else
        # Pas par le PATH : dans sa session, celui de Kinesis passe devant.
        [[ -x "$HOME/.local/bin/hyprdesk" || -x "$r/usr/bin/hyprdesk" ]] && sur_hyprland=1
        [[ -x "$r$KINESIS_DOSSIER/kinesis" ]] && sur_kinesis=1
        if hyprdesk_session_kinesis; then
            COMPOSITEUR=kinesis COMPOSITEUR_FROM=session
        elif [[ "$sur_hyprland" == 1 && ( "$sur_kinesis" == 0 || -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ) ]]; then
            COMPOSITEUR=hyprland COMPOSITEUR_FROM=installed
        elif [[ "$sur_kinesis" == 1 ]]; then
            COMPOSITEUR=kinesis COMPOSITEUR_FROM=installed
        elif plan_kinesis_possible; then
            COMPOSITEUR=kinesis COMPOSITEUR_FROM=default
        else
            COMPOSITEUR=hyprland COMPOSITEUR_FROM=repli
        fi
    fi
    export HYPRDESK_COMPOSITEUR="$COMPOSITEUR"
}

# Compilé, ou dans la release de ce dépôt.
plan_kinesis_possible() {
    [[ "${FROM_SOURCE:-0}" == 1 ]] || kinesis_publie "$(plan_version)"
}
plan_version() { sed -n 's/^version = "\(.*\)"/\1/p' "${HYPRDESK_ROOT:-.}/Cargo.toml" | head -1; }

plan_compositeur_label() {
    case "$1" in
        kinesis) echo "Kinesis" ;;
        hyprland) echo "Hyprland" ;;
    esac
}
# Hyprland demandé, et ce qui est là.
plan_hyprland_detail() {
    local v min="${HYPRDESK_HYPRLAND_MIN:-0.57}"
    v="$(hyprdesk_hyprland_installed || true)"
    if [[ -z "$v" ]]; then
        hyprdesk_t "Hyprland $min ou plus requis : absent, à installer d'abord" "Hyprland $min or newer required: missing, install it first"
    elif ! hyprdesk_version_ge "$v" "$min"; then
        hyprdesk_t "Hyprland $min ou plus requis : $v installé, à mettre à jour d'abord" "Hyprland $min or newer required: $v installed, update it first"
    else
        hyprdesk_t "le bureau sur votre Hyprland $v ($min ou plus requis)" "the desktop on your Hyprland $v ($min or newer required)"
    fi
}

# -- Mode d'installation ------------------------------------------------------------
# full : bureau complet (écran de connexion hyprdesk par greetd, session
# « hyprdesk » dans wayland-sessions) ; hyprland : dans la session Hyprland de
# l'utilisateur, son gestionnaire de connexion gardé. Dans les deux, hyprdesk
# démarre par hyprland.lua et tient dialogue de fichiers, applications par
# défaut et portails (MLG-421).

# Binaire hyprdesk déjà là (sondes : mode retenu, écran de connexion).
plan_bin() {
    local b
    if [[ "$(hyprdesk_compositeur)" == kinesis ]]; then
        # Le second nom : une installation d'avant MLG-871.
        for b in kinesis_desktop hyprdesk; do
            b="${HYPRDESK_RACINE:-}$KINESIS_DOSSIER/$b"
            [[ ! -x "$b" ]] || { echo "$b"; break; }
        done
        return 0
    fi
    command -v hyprdesk 2>/dev/null || { [[ -x "$HOME/.local/bin/hyprdesk" ]] && echo "$HOME/.local/bin/hyprdesk"; } || true
}

# Mode retenu dans la configuration (clé install_mode), vide sinon : binaire
# absent ou d'avant MLG-423.
plan_mode_retained() {
    local b v
    b="$(plan_bin)"
    [[ -n "$b" ]] || return 0
    v="$("$b" config get install_mode 2>/dev/null | head -1 | tr -d '[:space:]')" || true
    case "$v" in full|hyprland) echo "$v" ;; esac
}

# plan_mode_resolve : MODE et MODE_FROM (explicit, retained, greeter, default).
# Explicite, sinon retenu, sinon « full » si l'écran de Kinesis est déjà là ;
# sinon, d'après le compositeur : « full » avec Kinesis, qui vient avec sa
# session et son écran de connexion, « hyprland » sur Hyprland, déjà ouvert.
# Kinesis déjà installé sans mode retenu, ou greetd impossible ici : le
# gestionnaire de connexion en place reste.
plan_mode_resolve() {
    if [[ -n "${MODE:-}" ]]; then
        MODE_FROM="${MODE_FROM:-explicit}"
        return 0
    fi
    MODE="$(plan_mode_retained)"
    if [[ -n "$MODE" ]]; then
        MODE_FROM=retained
    elif hyprdesk_greeter_ours; then
        MODE=full MODE_FROM=greeter
    else
        MODE=hyprland MODE_FROM=default
        if [[ "$(hyprdesk_compositeur)" == kinesis && -z "$(plan_bin)" ]]; then
            hyprdesk_greeter_probe "$(hyprdesk_pm)"
            [[ "$HYPRDESK_GREETER" == unavailable ]] || MODE=full
        fi
    fi
}

plan_mode_label() {
    case "$1" in
        full) hyprdesk_t "Installation complète" "Full install" ;;
        hyprland) hyprdesk_t "Dans la session courante" "In the current session" ;;
    esac
}
plan_mode_detail() {
    local kinesis=""
    [[ "$(hyprdesk_compositeur)" == kinesis ]] && kinesis=-kinesis
    case "$1$kinesis" in
        full-kinesis) hyprdesk_t "écran de connexion Kinesis (greetd) et ses entrées de session ; il ouvre « kinesis_desktop »" \
                                 "Kinesis login screen (greetd) and its session entries; it opens “kinesis_desktop”" ;;
        hyprland-kinesis) hyprdesk_t "votre gestionnaire de connexion et votre session restent ; la session « kinesis_desktop » s'ajoute à la liste" \
                                     "your login manager and session stay; the “kinesis_desktop” session is added to the list" ;;
        full) hyprdesk_t "écran de connexion Kinesis (greetd), session « hyprdesk », Kinesis par défaut pour les services du bureau" \
                         "Kinesis login screen (greetd), “hyprdesk” session, Kinesis by default for desktop services" ;;
        hyprland) hyprdesk_t "votre session Hyprland et votre gestionnaire de connexion restent ; Kinesis démarre depuis hyprland.lua" \
                             "your Hyprland session and login manager stay; Kinesis starts from hyprland.lua" ;;
    esac
}

# -- Sondes ------------------------------------------------------------------------
# plan_probe : ce qui est déjà là ou proposable, sans rien modifier.
#   PLAN_KB_CURRENT        clavier en vigueur (Hyprland, sinon localectl, sinon us)
#   PLAN_DM                gestionnaire de connexion en place (GDM, SDDM…), vide sinon
#   PLAN_GREETER           ours | ready | installable | unavailable
#   PLAN_GREETER_WHY       raison quand il n'est pas proposable
#   PLAN_HAS_LYRA, PLAN_HAS_MYMFA, PLAN_HAS_HYPRBARS, PLAN_HAS_HYPRPAPER   0 | 1
#   PLAN_APPS              applications autonomes déjà là, « nom » séparés par des espaces
#   PLAN_FP_READER         nom du lecteur d'empreintes, vide sans lecteur
#   PLAN_POLKIT_OTHER      autre agent polkit lancé ou activé (MLG-703), vide sinon
plan_probe() {
    local l v f pm
    PLAN_KB_CURRENT=""
    if command -v hyprctl >/dev/null 2>&1 && [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
        l="$(hyprctl -j getoption input:kb_layout 2>/dev/null | sed -n 's/.*"str": *"\([^"]*\)".*/\1/p')"
        v="$(hyprctl -j getoption input:kb_variant 2>/dev/null | sed -n 's/.*"str": *"\([^"]*\)".*/\1/p')"
        [[ -n "$l" && "$l" != "[[EMPTY]]" ]] && PLAN_KB_CURRENT="$l${v:+:$v}"
        PLAN_KB_CURRENT="${PLAN_KB_CURRENT//\[\[EMPTY\]\]/}"
    fi
    if [[ -z "$PLAN_KB_CURRENT" ]] && command -v localectl >/dev/null 2>&1; then
        l="$(localectl status 2>/dev/null | sed -n 's/.*X11 Layout: *//p' || true)"
        v="$(localectl status 2>/dev/null | sed -n 's/.*X11 Variant: *//p' || true)"
        [[ -n "$l" ]] && PLAN_KB_CURRENT="$l${v:+:$v}"
    fi
    PLAN_KB_CURRENT="${PLAN_KB_CURRENT:-us}"

    PLAN_DM="$(hyprdesk_dm)"
    case "$PLAN_DM" in gdm|gdm3) PLAN_DM=GDM ;; sddm) PLAN_DM=SDDM ;; lightdm) PLAN_DM=LightDM ;; esac
    PLAN_GREETER_WHY=""
    pm="$(hyprdesk_pm)"
    if hyprdesk_greeter_ours; then
        PLAN_GREETER=ours
    else
        hyprdesk_greeter_probe "$pm"
        PLAN_GREETER="$HYPRDESK_GREETER" PLAN_GREETER_WHY="$HYPRDESK_GREETER_WHY"
    fi

    PLAN_HAS_LYRA=0
    { command -v hyprpanel-chat >/dev/null 2>&1 || [[ -x "$HOME/.local/bin/hyprpanel-chat" ]]; } && PLAN_HAS_LYRA=1
    PLAN_HAS_MYMFA=0
    { command -v mymfa >/dev/null 2>&1 || [[ -x "$HOME/.local/bin/mymfa" ]]; } && PLAN_HAS_MYMFA=1
    PLAN_APPS=""
    for l in "${HYPRDESK_APPS[@]}"; do
        { hyprdesk_app_there "$HOME/.local/bin" "$l" || hyprdesk_app_there /usr/bin "$l"; } && PLAN_APPS+=" $l"
    done
    PLAN_HAS_HYPRBARS=0
    for f in /var/cache/hyprpm/"${USER:-$(id -un)}"/hyprland-plugins/hyprbars.so /usr/lib/hyprland/plugins/hyprbars.so; do
        [[ -f "$f" ]] && { PLAN_HAS_HYPRBARS=1; break; }
    done
    PLAN_HAS_HYPRPAPER=0
    { grep -qE '^[[:space:]]*hl\.exec_cmd\(.*hyprpaper' "${XDG_CONFIG_HOME:-$HOME/.config}/hypr/hyprland.lua" 2>/dev/null \
        || systemctl --user is-enabled hyprpaper.service >/dev/null 2>&1; } && PLAN_HAS_HYPRPAPER=1
    PLAN_FP_READER="$(hyprdesk_fingerprint_reader 2>/dev/null || true)"
    PLAN_POLKIT_OTHER=""
    for l in polkit-kde-authentication-agent-1 polkit-gnome-authentication-agent-1 hyprpolkitagent lxpolkit polkit-mate-authentication-agent-1; do
        # Nom de processus tronqué à 15 caractères par le noyau.
        if pgrep -u "$(id -u)" -x "${l:0:15}" >/dev/null 2>&1 \
            || systemctl --user is-enabled "$l.service" >/dev/null 2>&1; then
            PLAN_POLKIT_OTHER="$l"
            break
        fi
    done
    PLAN_PROBED=1
}

# Dispositions de clavier proposées (valeur, libellé), l'actuelle en tête.
plan_keyboards() {
    local cur="$1" k l
    printf '%s\t%s\n' "$cur" "$(hyprdesk_t "Actuel" "Current") : $cur"
    while IFS='|' read -r k l; do
        [[ "$k" == "$cur" ]] || printf '%s\t%s\n' "$k" "$l"
    done <<'KB'
fr|Français (AZERTY)
fr:oss|Français (AZERTY, variante OSS)
fr:bepo|Français (BÉPO)
be|Belge (AZERTY)
ch:fr|Suisse romand
ca:fr|Canadien français
us|English (US, QWERTY)
us:intl|English (US, international)
gb|English (UK)
de|Deutsch (QWERTZ)
es|Español
it|Italiano
KB
}

# -- Sortie ------------------------------------------------------------------------
# Un champ : sans tabulation ni fin de ligne.
plan_field() {
    local s="${1//$'\t'/ }"
    printf '%s' "${s//$'\n'/ }"
}
plan_line() {
    local out="" a first=1
    for a in "$@"; do
        if [[ "$first" == 1 ]]; then first=0; else out+=$'\t'; fi
        out+="$(plan_field "$a")"
    done
    printf '%s\n' "$out"
}

# plan_bool <variable> : 1 ou 0 d'après sa valeur (1, auto compté non).
plan_b() { [[ "${1:-0}" == 1 ]] && echo 1 || echo 0; }

# plan_choices : les choix, valeurs d'après les options déjà lues (install.sh
# les a posées : MODE, LANG_CHOICE, KEYBOARD, LYRA…), sondes faites.
plan_choices() {
    [[ "${PLAN_PROBED:-0}" == 1 ]] || plan_probe
    local state detail v k l
    # Compositeur.
    case "${COMPOSITEUR_FROM:-}" in
        session|installed) detail="$(hyprdesk_t "celui de votre bureau actuel ; l'autre s'installe à côté" "the one your desktop uses now; the other installs alongside")" ;;
        *) detail="$(hyprdesk_t "ce qui affiche les fenêtres ; les deux peuvent être installés, chacun sa session" "what displays the windows; both can be installed, each with its session")" ;;
    esac
    plan_line choice compositor enum offered "$COMPOSITEUR" --compositor "$(hyprdesk_t "Compositeur" "Compositor")" "$detail"
    state=offered detail="$(hyprdesk_t "installé avec le bureau, sans rien demander d'autre (recommandé)" "installed with the desktop, nothing else needed (recommended)")"
    if ! plan_kinesis_possible; then
        state=unavailable
        detail="$(hyprdesk_t "pas encore dans la release $(plan_version) : ./scripts/install_nightly_build.sh le compile" "not in the $(plan_version) release yet: ./scripts/install_nightly_build.sh builds it")"
    fi
    plan_line option compositor kinesis "$state" "$(plan_compositeur_label kinesis)" "$detail"
    plan_line option compositor hyprland offered "$(plan_compositeur_label hyprland)" "$(plan_hyprland_detail)"
    # Mode.
    plan_line choice mode enum offered "$MODE" --mode \
        "$(hyprdesk_t "Mode d'installation" "Install mode")" \
        "$(hyprdesk_t "changeable en relançant l'installation" "can be changed by running the install again")"
    state=offered detail="$(plan_mode_detail full)"
    if [[ "$PLAN_GREETER" == unavailable ]]; then
        state=unavailable detail="$PLAN_GREETER_WHY"
    elif [[ "$PLAN_GREETER" == installable ]]; then
        detail+="$(hyprdesk_t " (installe greetd)" " (installs greetd)")"
    elif [[ "$PLAN_GREETER" == ours ]]; then
        detail+="$(hyprdesk_t " (déjà en place)" " (already set)")"
    fi
    [[ -n "$PLAN_DM" && "$PLAN_GREETER" != ours && "$state" == offered ]] \
        && detail+="$(hyprdesk_t " ; remplace $PLAN_DM" "; replaces $PLAN_DM")"
    plan_line option mode full "$state" "$(plan_mode_label full)" "$detail"
    detail="$(plan_mode_detail hyprland)"
    [[ "$PLAN_GREETER" == ours ]] \
        && detail+="$(hyprdesk_t " ; l'écran de Kinesis rend la place au gestionnaire de connexion d'avant" "; the Kinesis screen gives way to the previous login manager")"
    plan_line option mode hyprland offered "$(plan_mode_label hyprland)" "$detail"
    # Langue.
    v="${LANG_CHOICE:-$UI}"
    plan_line choice lang enum offered "$v" --lang "$(hyprdesk_t "Langue" "Language")" ""
    plan_line option lang fr offered "Français" ""
    plan_line option lang en offered "English" ""
    plan_line option lang auto offered "$(hyprdesk_t "Langue du système" "System language")" ""
    # Clavier.
    plan_line choice keyboard text offered "${KEYBOARD:-$PLAN_KB_CURRENT}" --keyboard \
        "$(hyprdesk_t "Clavier de la session (et de l'écran de connexion)" "Session keyboard (and login screen)")" \
        "$(hyprdesk_t "disposition[:variante] xkb, ex. pt, de:nodeadkeys" "xkb layout[:variant], e.g. pt, de:nodeadkeys")"
    while IFS=$'\t' read -r k l; do
        plan_line option keyboard "$k" offered "$l" ""
    done < <(plan_keyboards "${KEYBOARD:-$PLAN_KB_CURRENT}")
    plan_line choice syskb bool offered "$(plan_b "$SYSTEM_KEYBOARD")" "--system-keyboard|" \
        "$(hyprdesk_t "Même clavier pour le système (TTY, autre écran de connexion)" "Same keyboard system-wide (TTY, other login screens)")" ""
    # Applications autonomes (packaging/applications.tsv, MLG-700) : cochées,
    # chacune son choix et son paquet. Déjà là, elles sont gardées et mises à
    # jour, sauf --no-<nom>.
    local a
    for a in "${HYPRDESK_APPS[@]}"; do
        v=0
        plan_app_wanted "$a" && v=1
        if [[ " $PLAN_APPS " == *" $a "* && "$v" == 1 ]]; then state=kept detail="$(hyprdesk_t "déjà là" "already there")"
        elif [[ "${FROM_SOURCE:-0}" == 1 ]]; then state=offered detail="$(hyprdesk_t "compilé avec Kinesis" "built with Kinesis")"
        else state=offered detail="$(hyprdesk_t "paquet $a" "$a package")"; fi
        plan_line choice "$a" bool "$state" "$v" "--$a|--no-$a" "$(hyprdesk_app_label "$a")" "$detail"
    done
    # Composants facultatifs.
    if [[ "$PLAN_HAS_LYRA" == 1 ]]; then state=kept v=1 detail="$(hyprdesk_t "déjà installée" "already installed")"
    else state=offered v="$(plan_b "$LYRA")" detail="$(hyprdesk_t "avec KChat, compilée ici, 3 à 8 min" "with KChat, built here, 3 to 8 min")"; fi
    plan_line choice lyra bool "$state" "$v" "--lyra|--no-lyra" \
        "$(hyprdesk_t "LYRA, l'assistante IA" "LYRA, the AI assistant")" "$detail"
    if [[ "$PLAN_HAS_MYMFA" == 1 ]]; then state=kept v=1 detail="$(hyprdesk_t "déjà installé" "already installed")"
    else state=offered v="$(plan_b "$MYMFA")" detail="$(hyprdesk_t "dépôt public GitHub" "public GitHub repository")"; fi
    plan_line choice mymfa bool "$state" "$v" "--mymfa|--no-mymfa" \
        "$(hyprdesk_t "myMFA, le trousseau (mots de passe, codes 2FA)" "myMFA, the keyring (passwords, 2FA codes)")" "$detail"
    if [[ "$PLAN_HAS_HYPRBARS" == 1 ]]; then state=kept v=1 detail="$(hyprdesk_t "déjà installé" "already installed")"
    else state=offered v="$(plan_b "$HYPRBARS")" detail="$(hyprdesk_t "plugin Hyprland, hyprpm, 2 à 5 min" "Hyprland plugin, hyprpm, 2 to 5 min")"; fi
    # Kinesis n'a pas de greffon et ne lit pas hyprland.lua (QUO-17).
    local compositeur chez_kinesis=""
    compositeur="$(hyprdesk_compositeur)"
    if [[ "$compositeur" == kinesis ]]; then
        chez_kinesis="$(hyprdesk_t "sans objet sur Kinesis" "not needed on Kinesis")"
        state=unavailable v=0 detail="$chez_kinesis"
    fi
    plan_line choice hyprbars bool "$state" "$v" "|--no-hyprbars" \
        "$(hyprdesk_t "Hyprbars, barres de titre en plein bureau" "Hyprbars, title bars in full desktop")" "$detail"
    if [[ -n "$PLAN_FP_READER" ]]; then
        v=1
        [[ "$FINGERPRINT" == 0 ]] && v=0
        plan_line choice fingerprint bool offered "$v" "--fingerprint|--no-fingerprint" \
            "$(hyprdesk_t "Déverrouiller au doigt" "Unlock with a finger")" \
            "$(hyprdesk_t "$PLAN_FP_READER : installe fprintd, enregistre un doigt" "$PLAN_FP_READER: installs fprintd, enrolls a finger")"
    else
        plan_line choice fingerprint bool unavailable 0 "--fingerprint|--no-fingerprint" \
            "$(hyprdesk_t "Déverrouiller au doigt" "Unlock with a finger")" \
            "$(hyprdesk_t "aucun lecteur détecté" "no reader detected")"
    fi
    # Programmes des widgets de la barre (MLG-645) : cochés quand il en manque.
    local manquants tenu
    manquants="$(HYPRDESK_DEPS_ONLY="$HYPRDESK_WIDGET_DEPS" hyprdesk_optdeps_missing "$(hyprdesk_pm)" | cut -f1 | paste -sd, - | sed 's/,/, /g')"
    if [[ -n "$manquants" ]]; then
        state=offered v=1 detail="$(hyprdesk_t "absents : $manquants" "missing: $manquants")"
        [[ "${WIDGET_DEPS:-}" == 0 ]] && v=0
    else
        state=kept v=1 detail="$(hyprdesk_t "déjà là" "already there")"
    fi
    if ! hyprdesk_probe prog:nmcli && tenu="$(hyprdesk_network_holder)"; then
        detail+="$(hyprdesk_t " ; sans NetworkManager, $tenu tient le réseau" "; without NetworkManager, $tenu runs the network")"
    fi
    plan_line choice widget_deps bool "$state" "$v" "--widget-deps|--no-widget-deps" \
        "$(hyprdesk_t "Programmes des widgets (réseau, Bluetooth, énergie)" "Widget programs (network, Bluetooth, power)")" "$detail"
    # Réglages de l'installation.
    # Avant le premier paquet, la liste des dépôts est mise à jour (MLG-704) ;
    # sur Arch, c'est le système entier.
    local refresh=""
    [[ "$(hyprdesk_pm)" == pacman ]] \
        && refresh="$(hyprdesk_t "avant le premier paquet installé, le système est mis à jour (pacman -Syu : Arch n'accepte pas de mise à jour partielle)" "before the first package is installed, the system is updated (pacman -Syu: Arch does not support partial upgrades)")"
    # Nommés d'emblée, comme les facultatives plus bas.
    local prerequis
    PLAN_MISSING="$(hyprdesk_prereqs_missing)"
    prerequis="$(printf '%s' "$PLAN_MISSING" | paste -sd, - | sed 's/,/, /g')"
    if [[ -n "$prerequis" ]]; then
        detail="$(hyprdesk_t "manquants : $prerequis" "missing: $prerequis")"
        # Rust seule vient de rustup : le système n'est pas mis à jour pour elle.
        [[ -z "$refresh" || "$prerequis" == Rust* ]] || detail+=" — $refresh"
    else
        detail="$(hyprdesk_t "tous présents" "all present")"
    fi
    plan_line choice deps bool offered "$([[ "${HYPRDESK_NO_DEPS:-0}" == 1 ]] && echo 0 || echo 1)" "|--no-deps" \
        "$(hyprdesk_t "Installer les prérequis manquants (paquets, Rust récente)" "Install missing prerequisites (packages, recent Rust)")" "$detail"
    # Celles qui manquent, d'après packaging/dependances.tsv (MLG-442).
    local absentes
    absentes="$(hyprdesk_optdeps_missing "$(hyprdesk_pm)" | cut -f1 | paste -sd, - | sed 's/,/, /g')"
    if [[ -n "$absentes" ]]; then
        detail="$(hyprdesk_t "absentes : $absentes" "missing: $absentes")"
    else
        detail="$(hyprdesk_t "toutes présentes" "all present")"
    fi
    [[ -n "$refresh" && -n "$absentes" ]] && detail+=" — $refresh"
    plan_line choice optional_deps enum offered "${OPT_DEPS:-ask}" --optional-deps \
        "$(hyprdesk_t "Dépendances facultatives absentes (veille, captures, Bluetooth…)" "Missing optional dependencies (idle, screenshots, Bluetooth…)")" "$detail"
    plan_line option optional_deps ask offered "$(hyprdesk_t "Proposées à leur étape" "Offered at their step")" ""
    plan_line option optional_deps all offered "$(hyprdesk_t "Toutes installées" "All installed")" ""
    plan_line option optional_deps none offered "$(hyprdesk_t "Laissées de côté" "Left out")" ""
    state=offered
    [[ "$compositeur" == kinesis ]] && state=unavailable
    plan_line choice autostart bool "$state" "$(plan_b "$AUTOSTART")" "|--no-autostart" \
        "$(hyprdesk_t "Démarrer Kinesis à la connexion" "Start Kinesis at login")" "$chez_kinesis"
    plan_line choice lockkey bool "$state" "$(plan_b "$LOCK_KEY")" "|--no-lock-key" \
        "$(hyprdesk_t "SUPER + L verrouille avec Kinesis" "SUPER + L locks with Kinesis")" "$chez_kinesis"
    # Proposé seulement quand un autre agent est là ; sinon, rien à rendre.
    [[ -n "$PLAN_POLKIT_OTHER" && "$compositeur" != kinesis ]] && plan_line choice polkit bool offered "$(plan_b "$POLKIT_TAKE")" "|--keep-polkit-agent" \
        "$(hyprdesk_t "Agent polkit de Kinesis, à la place de $PLAN_POLKIT_OTHER" "Kinesis polkit agent, instead of $PLAN_POLKIT_OTHER")" \
        "$(hyprdesk_t "un seul agent par session ; l'autre n'est plus lancé, la désinstallation le remet" "one agent per session; the other is no longer started, uninstalling puts it back")"
    v="$(plan_b "$REMOVE_HYPRPAPER")"
    [[ "$REMOVE_HYPRPAPER_SET" == 0 ]] && v="$PLAN_HAS_HYPRPAPER"
    [[ "$compositeur" == kinesis ]] && v=0
    plan_line choice hyprpaper bool "$state" "$v" "--remove-hyprpaper|" \
        "$(hyprdesk_t "Retirer hyprpaper (Kinesis dessine le fond)" "Remove hyprpaper (Kinesis draws the wallpaper)")" "$chez_kinesis"
}

# plan_args_for <type> <option> <valeur> : les options de install.sh pour une
# réponse, une par ligne (même règle que Choice::args_for de src/install_plan.rs).
plan_args_for() {
    local on off a
    case "$1" in
        bool)
            on="${2%%|*}" off="${2#*|}"
            [[ "$2" == *"|"* ]] || off=""
            if [[ "$3" == 1 ]]; then a="$on"; else a="$off"; fi
            [[ -n "$a" ]] && printf '%s\n' "$a"
            ;;
        *) [[ -n "$2" && -n "$3" ]] && printf '%s\n%s\n' "$2" "$3" ;;
    esac
    return 0
}

# Le plan des choix lu ligne à ligne : champs séparés par \037 (une tabulation
# dans IFS fusionnerait les champs vides).
# plan_choice <id> : PC_KIND, PC_STATE, PC_VALUE, PC_ARG, PC_LABEL, PC_DETAIL
# d'après PLAN_TEXT (sortie de plan_choices) ; faux si le choix manque.
plan_choice() {
    local t id k st v a l d
    while IFS=$'\037' read -r t id k st v a l d; do
        if [[ "$t" == choice && "$id" == "$1" ]]; then
            PC_KIND="$k" PC_STATE="$st" PC_VALUE="$v" PC_ARG="$a" PC_LABEL="$l" PC_DETAIL="$d"
            return 0
        fi
    done < <(printf '%s\n' "$PLAN_TEXT" | tr '\t' '\037')
    return 1
}
# plan_options <id> : « valeur\037état\037libellé\037détail » de ses options.
plan_options() {
    printf '%s\n' "$PLAN_TEXT" | tr '\t' '\037' | awk -F '\037' -v id="$1" \
        '$1 == "option" && $2 == id { print $3 "\037" $4 "\037" $5 "\037" $6 }'
}

# plan_app_wanted <nom> : vrai si l'application est voulue. APP_WANT (tableau
# associatif, options --<nom> | --no-<nom> d'install.sh) ; sans choix : oui.
declare -gA APP_WANT 2>/dev/null || true
plan_app_wanted() { [[ "${APP_WANT[$1]:-1}" == 1 ]]; }
# plan_apps : celles qui le sont, un nom par ligne.
plan_apps() {
    local a
    for a in "${HYPRDESK_APPS[@]}"; do plan_app_wanted "$a" && echo "$a"; done
    return 0
}

# -- Étapes ------------------------------------------------------------------------
# id|icône|titre fr|titre en, dans l'ordre d'install.sh.
PLAN_STEPS="preflight|🔎|Contrôles préalables|Preflight checks
deps|📦|Prérequis de construction|Build prerequisites
build|🦀|Compilation|Build
release|🏷|Release|Release
font|🔤|Police Mindlog|Mindlog font
binary|📥|Binaire|Binary
apps|🧰|Applications|Applications
helper|🛡|Helper root des gestes d'administration|Root helper for administrator actions
session|🖥|Session|Session
config|🛠|Configuration|Configuration
lyra|🤖|LYRA, l'assistante IA|LYRA, the AI assistant
mymfa|🔑|myMFA, le trousseau|myMFA, the keyring
hyprbars|🪟|Hyprbars, les barres de titre|Hyprbars, the title bars
language|🌍|Langue|Language
keyboard|⌨|Clavier|Keyboard
optional|🩺|Dépendances facultatives|Optional dependencies
service|🔁|Supervision de Kinesis|Kinesis supervision
portal|🧩|Backend de portail|Portal backend
polkit|🛡|Agent polkit|Polkit agent
autostart|🚀|Démarrage à la connexion|Start at login
lockkey|🔐|Raccourci de verrouillage (SUPER + L)|Lock shortcut (SUPER + L)
hyprpaper|🖼|hyprpaper retiré de l'autostart|hyprpaper removed from autostart
greeter|🚪|Écran de connexion|Login screen
fingerprint|👆|Empreinte digitale|Fingerprint"

# plan_step_on <id> : vrai si l'étape a lieu avec les options lues.
plan_step_on() {
    # Avec Kinesis, tout est dans son dossier et sa session lance le bureau :
    # police, programmes, helper, portail et démarrage viennent avec lui.
    if [[ "$(hyprdesk_compositeur)" == kinesis ]]; then
        case "$1" in
            font|binary|helper|hyprbars|service|portal|polkit|autostart|lockkey|hyprpaper) return 1 ;;
        esac
    fi
    case "$1" in
        build) [[ "${FROM_SOURCE:-0}" == 1 ]] ;;
        release) [[ "${FROM_SOURCE:-0}" != 1 ]] ;;
        # Paquet : le helper et sa politique sont dans le paquet (MLG-507).
        helper) [[ "${FROM_SOURCE:-0}" == 1 ]] ;;
        apps) [[ -n "$(plan_apps)" ]] ;;
        session) [[ "$MODE" == full ]] ;;
        lyra) [[ "$LYRA" == 1 ]] ;;
        mymfa) [[ "$MYMFA" == 1 ]] ;;
        hyprbars) [[ "$HYPRBARS" == 1 ]] ;;
        language) [[ -n "$LANG_CHOICE" ]] ;;
        keyboard) [[ -n "$KEYBOARD" ]] ;;
        autostart) [[ "$AUTOSTART" == 1 ]] ;;
        lockkey) [[ "$LOCK_KEY" == 1 ]] ;;
        hyprpaper) [[ "$REMOVE_HYPRPAPER" == 1 ]] ;;
        polkit) [[ "${POLKIT_TAKE:-1}" == 1 ]] ;;
        fingerprint) [[ "$FINGERPRINT" == 1 ]] ;;
        *) return 0 ;;
    esac
}

# plan_steps : « id|icône|titre » des étapes qui auront lieu, dans l'ordre.
plan_steps() {
    local id icon fr en
    while IFS='|' read -r id icon fr en; do
        if plan_step_on "$id"; then
            printf '%s|%s|%s\n' "$id" "$icon" "$(hyprdesk_t "$fr" "$en")"
        fi
    done <<< "$PLAN_STEPS"
}

# plan_step_count : nombre d'étapes (HD_STEP_TOTAL d'install.sh).
plan_step_count() { plan_steps | wc -l | tr -d ' '; }

# plan_step <id> [<détail fr> <détail en>] : ouvre l'étape (hd_step) avec
# l'icône et le titre du modèle.
plan_step() {
    local id icon fr en
    while IFS='|' read -r id icon fr en; do
        if [[ "$id" == "$1" ]]; then
            shift
            HD_STEP_ID="$id"
            hd_step "$icon" "$fr" "$en" "$@"
            return 0
        fi
    done <<< "$PLAN_STEPS"
    hd_step "•" "$1" "$1"
}

# plan_checks : ce poste, avec les critères de hyprdesk_preflight (deps.sh), qui
# les revérifie au lancement. Le réseau n'y est pas : hors ligne, l'attendre
# retarderait l'ouverture de l'assistant.
plan_checks() {
    local state v min p need="${HYPRDESK_DISK_MIN:-4}"
    v="$(uname -m)" state=ok
    case "$v" in x86_64|aarch64) ;; *) state=bad ;; esac
    plan_line check arch "$state" "$(hyprdesk_t "Architecture" "Architecture")" "$v"
    if [[ -n "${XDG_RUNTIME_DIR:-}" && -w "$XDG_RUNTIME_DIR" ]]; then
        state=ok v="${XDG_SESSION_TYPE:-$(hyprdesk_t "ouverte" "open")}"
    else
        state=bad v="$(hyprdesk_t "absente" "missing")"
    fi
    plan_line check session "$state" "$(hyprdesk_t "Session utilisateur" "User session")" "$v"
    state=ok v="$(hyprdesk_pm)"
    if [[ -z "$v" ]]; then
        v="$(hyprdesk_t "non reconnu" "unknown")"
        [[ "${HYPRDESK_NO_DEPS:-0}" == 1 ]] || state=bad
    fi
    plan_line check pm "$state" "$(hyprdesk_t "Gestionnaire de paquets" "Package manager")" "$v"
    # Absente ou trop ancienne, Rust est dans les prérequis manquants.
    v="$(hyprdesk_rust_now)" min="$(hyprdesk_rust_min)"
    if [[ -n "$v" ]] && hyprdesk_version_ge "$v" "$min"; then
        plan_line check rust ok "Rust" "$v (≥ $min)"
    fi
    v="$(df -Pk "${HYPRDESK_ROOT:-.}" 2>/dev/null | awk 'NR == 2 {print int($4 / 1048576)}')" || v=""
    if [[ -n "$v" ]]; then
        state=ok
        ((v >= need)) || state=bad
        plan_line check disk "$state" "$(hyprdesk_t "Espace libre" "Free space")" \
            "$(hyprdesk_t "$v Gio ($need requis)" "$v GiB ($need required)")"
    fi
    while IFS= read -r p; do
        [[ -z "$p" ]] || plan_line check prereq todo "$p" ""
    done <<< "${PLAN_MISSING-$(hyprdesk_prereqs_missing)}"
}

# plan_print : le plan complet, au format décrit en tête.
plan_print() {
    local id icon label
    plan_line plan "$PLAN_FORMAT"
    plan_choices
    plan_checks
    while IFS='|' read -r id icon label; do
        plan_line step "$id" "$icon" "$label"
    done < <(plan_steps)
}
