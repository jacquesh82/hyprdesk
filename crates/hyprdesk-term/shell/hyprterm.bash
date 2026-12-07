# HyprTerm — intégration du shell pour bash (MLG-574).
#
# HyprTerm lance bash avec `--posix` et `ENV` pointé sur ce fichier : en mode
# posix, un bash interactif ne lit que `$ENV`. Le fichier quitte le mode
# posix, charge les fichiers de démarrage habituels, puis pose les marques
# OSC 133 (invite, début de saisie, commande lancée, commande finie) et le
# dossier courant (OSC 7). Aucun fichier de l'utilisateur n'est modifié.
#
# Méthode reprise de l'intégration de kitty (shell-integration/bash/kitty.bash,
# Copyright (C) Kovid Goyal, GPLv3).

if [[ "$-" != *i* || -z "$HYPRTERM_SHELL_INTEGRATION" ]]; then
    builtin return 0 2>/dev/null || builtin exit 0
fi
builtin unset HYPRTERM_SHELL_INTEGRATION

# L'ENV de l'utilisateur, s'il en avait un.
if [[ -n "${HYPRTERM_ORIG_ENV+x}" ]]; then
    builtin export ENV="$HYPRTERM_ORIG_ENV"
    builtin unset HYPRTERM_ORIG_ENV
else
    builtin unset ENV
fi

builtin set +o posix
# Quitter le mode posix ne défait pas cette option.
builtin shopt -u inherit_errexit 2>/dev/null
# HISTFILE n'a été posé que pour éviter le ~/.sh_history du mode posix.
if [[ -n "$HYPRTERM_BASH_UNEXPORT_HISTFILE" ]]; then
    builtin export -n HISTFILE
    builtin unset HYPRTERM_BASH_UNEXPORT_HISTFILE
fi

# Fichiers de démarrage, comme bash les aurait lus. Le `source` reste hors de
# toute fonction : un `declare` de ces fichiers doit rester global.
if builtin shopt -q login_shell; then
    if [[ -f /etc/profile && -r /etc/profile ]]; then
        builtin source /etc/profile
    fi
    for _ht_f in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
        if [[ -f "$_ht_f" && -r "$_ht_f" ]]; then
            builtin source "$_ht_f"
            builtin break
        fi
    done
else
    for _ht_f in /etc/bash.bashrc /etc/bash/bashrc; do
        if [[ -f "$_ht_f" && -r "$_ht_f" ]]; then
            builtin source "$_ht_f"
            builtin break
        fi
    done
    if [[ -f "$HOME/.bashrc" && -r "$HOME/.bashrc" ]]; then
        builtin source "$HOME/.bashrc"
    fi
fi
builtin unset _ht_f

_ht_mark_a='\[\e]133;A\a\]'
_ht_mark_b='\[\e]133;B\a\]'

# Encode « % », « ; » et les caractères de contrôle ; résultat dans REPLY.
_ht_enc() {
    builtin local s="$1"
    s=${s//%/%25}
    s=${s//;/%3B}
    s=${s//$'\n'/%0A}
    s=${s//$'\r'/%0D}
    s=${s//$'\t'/%09}
    s=${s//$'\e'/%1B}
    s=${s//$'\a'/%07}
    REPLY=${s//[[:cntrl:]]/}
}

# Avant l'invite, en premier : code de sortie de la commande, dossier.
_ht_precmd_first() {
    builtin local s="$?"
    builtin printf '\e]133;D;%s\a' "$s"
    # Dernière entrée de l'historique à ce moment : si elle n'a pas changé
    # quand la commande suivante part, celle-ci n'y est pas entrée (espace
    # en tête, doublon ignoré) et ne sera pas annoncée.
    _ht_seen="$(HISTTIMEFORMAT='' builtin history 1)"
    _ht_enc "$PWD"
    builtin printf '\e]7;file://%s%s\a' "${HOSTNAME:-localhost}" "$REPLY"
    builtin return "$s"
}

# Avant l'invite, en dernier (après ce qui recompose PS1) : marques autour
# de l'invite, et annonce de la commande au moment où elle part.
_ht_precmd_last() {
    PS1=${PS1//"$_ht_mark_a"/}
    PS1=${PS1//"$_ht_mark_b"/}
    PS1="$_ht_mark_a$PS1$_ht_mark_b"
    [[ "$PS0" == *'_ht_preexec'* ]] || PS0+='$(_ht_preexec)'
}

# Développé dans PS0, juste avant l'exécution : la ligne de commande.
_ht_preexec() {
    builtin local c
    c="$(HISTTIMEFORMAT='' builtin history 1)"
    if [[ "$c" == "$_ht_seen" ]]; then
        builtin printf '\e]133;C\a'
        builtin return
    fi
    # « numéro, « * » ou espace, espace, commande » : une espace en tête de
    # la commande est gardée, HyprTerm ne retient pas ces commandes-là.
    [[ "$c" =~ ^[[:space:]]*[0-9]+[*\ ]\ (.*)$ ]] && c="${BASH_REMATCH[1]}"
    _ht_enc "$c"
    builtin printf '\e]133;C;cmdline_url=%s\a' "$REPLY"
}

if [[ "$(builtin declare -p PROMPT_COMMAND 2>/dev/null)" == 'declare -a'* ]]; then
    PROMPT_COMMAND=(_ht_precmd_first "${PROMPT_COMMAND[@]}" _ht_precmd_last)
else
    PROMPT_COMMAND="_ht_precmd_first${PROMPT_COMMAND:+;$PROMPT_COMMAND}"$'\n'"_ht_precmd_last"
fi
