#!/usr/bin/env bash
# shellcheck disable=SC2034,SC1111
# (SC2034 : PORTAIL_* lues par les scripts qui sourcent celui-ci ; SC1111 :
#  “ ” typographiques des traductions anglaises.)
# Fichiers du portail seul (MLG-462), communs à packaging/portal/install.sh
# et uninstall.sh. Sourcé après packaging/composant.sh, jamais lancé seul.

PORTAIL_UNIT=hyprdesk-portal.service
PORTAIL_DBUS=org.freedesktop.impl.portal.desktop.hyprdesk.service
PORTAIL_WALLPAPER=org.freedesktop.impl.portal.Wallpaper
# En tête de la déclaration posée ici : scripts/install.sh retire cette
# copie de l'utilisateur (sans Wallpaper) quand il déclare le bureau entier.
PORTAIL_DECLARATION="# hyprdesk-portal seul (packaging/portal/install.sh, MLG-462)"
PORTAIL_MARQUE="# hyprdesk-portal seul (packaging/portal/install.sh, MLG-462) : retiré par packaging/portal/uninstall.sh tant que cette ligne reste en tête."

# portail_data_dir : les données de l'utilisateur, ou <prefix>/share.
portail_data_dir() {
    if [[ -n "$COMP_PREFIX" ]]; then
        printf '%s/share' "$COMP_PREFIX"
    else
        printf '%s' "${XDG_DATA_HOME:-$HOME/.local/share}"
    fi
}

# portail_dbus_dir : où D-Bus lit les activations de la session.
portail_dbus_dir() { printf '%s/dbus-1/services' "$(portail_data_dir)"; }

# portail_portals_dir : où le frontend lit les déclarations des backends.
portail_portals_dir() { printf '%s/xdg-desktop-portal/portals' "$(portail_data_dir)"; }

# portail_ecrire <fichier> <contenu> : écrit d'un coup (copie à côté puis
# renommage), ou dit en essai à sec.
portail_ecrire() {
    local f="$1" contenu="$2" stage
    if ((COMP_DRY)); then
        hd_info "$(hyprdesk_t "ferait : écrire ${f/#$HOME/\~}" "would: write ${f/#$HOME/\~}")"
        return 0
    fi
    mkdir -p -- "$(dirname -- "$f")" || return 1
    stage="$(mktemp "$(dirname -- "$f")/.$(basename -- "$f").XXXXXX")" || return 1
    if ! printf '%s\n' "$contenu" > "$stage" || ! chmod 644 "$stage" || ! mv -fT -- "$stage" "$f"; then
        rm -f -- "$stage"
        return 1
    fi
    hd_ok "${f/#$HOME/\~}"
}

# portail_unit_retirer : l'unit systemd des versions d'avant (MLG-627).
portail_unit_retirer() {
    local unit
    unit="$(comp_unit_dir)/$PORTAIL_UNIT"
    [[ -z "$COMP_PREFIX" && -e "$unit" ]] || return 0
    comp_act "$(hyprdesk_t "service d'avant désactivé" "former service disabled")" \
        systemctl --user disable "$PORTAIL_UNIT" || true
    comp_remove "$unit"
    ((COMP_DRY)) || systemctl --user daemon-reload 2>/dev/null || true
}

# portail_declaration : assets/hyprdesk.portal sans Wallpaper. Le fond
# d'écran se pose par le bureau hyprdesk (`hyprdesk config set wallpaper`,
# dessiné par son démon) : sans lui, Wallpaper reste à un autre backend. Le
# bureau installé, ce script s'arrête et l'installation de hyprdesk déclare
# tout.
portail_declaration() {
    printf '%s\n' "$PORTAIL_DECLARATION"
    sed -e "/^Interfaces=/s#$PORTAIL_WALLPAPER;##" assets/hyprdesk.portal
}

# portail_interfaces : une interface par ligne.
portail_interfaces() {
    portail_declaration | sed -n 's/^Interfaces=//p' | tr ';' '\n' | sed '/^$/d'
}

# portail_lignes : les lignes de [preferred], « interface=backends », comme
# les préférences de hyprdesk (assets/hyprdesk-portals.conf) : capture et
# raccourcis globaux à hyprland en repli, le reste à gtk.
portail_lignes() {
    local i
    while IFS= read -r i; do
        case "$i" in
            *.Screenshot|*.GlobalShortcuts) printf '%s=hyprdesk;hyprland\n' "$i" ;;
            *) printf '%s=hyprdesk;gtk\n' "$i" ;;
        esac
    done < <(portail_interfaces)
}

# portail_bureau : le premier bureau de XDG_CURRENT_DESKTOP, en minuscules
# (le frontend lit <bureau>-portals.conf).
portail_bureau() {
    local d="${XDG_CURRENT_DESKTOP:-}"
    d="${d%%:*}"
    printf '%s' "${d,,}"
}

# portail_prefs_fichier <bureau> : les préférences de l'utilisateur pour ce
# bureau (elles passent devant celles du système).
portail_prefs_fichier() {
    printf '%s/xdg-desktop-portal/%s-portals.conf' "${XDG_CONFIG_HOME:-$HOME/.config}" "$1"
}

# portail_prefs_notres <fichier> : vrai si ce script l'a écrit (marque en tête).
portail_prefs_notres() {
    [[ "$(head -n1 -- "$1" 2>/dev/null)" == "$PORTAIL_MARQUE" ]]
}

# portail_prefs <bureau> : la section [preferred] du
# système pour ce bureau (son « default » et ses autres choix), sans les
# interfaces servies ici, puis les nôtres. Sans fichier du système :
# default=gtk.
portail_prefs() {
    local sys="/usr/share/xdg-desktop-portal/$1-portals.conf" lignes base
    lignes="$(portail_lignes)"
    base=""
    if [[ -r "$sys" ]]; then
        base="$(awk -v ours="$(printf '%s\n' "$lignes" | cut -d= -f1 | paste -sd' ')" '
            BEGIN { n = split(ours, o, " "); for (i = 1; i <= n; i++) skip[o[i]] = 1 }
            /^[[:space:]]*\[/ { sec = $0; gsub(/[[:space:]]/, "", sec); next }
            sec != "[preferred]" || /^[[:space:]]*(#|$)/ { next }
            { k = $0; sub(/=.*/, "", k); gsub(/[[:space:]]/, "", k); if (!(k in skip)) print }
        ' "$sys")"
    fi
    grep -q '^[[:space:]]*default[[:space:]]*=' <<< "$base" || base="default=gtk${base:+$'\n'$base}"
    printf '%s\n[preferred]\n%s\n%s\n' "$PORTAIL_MARQUE" "$base" "$lignes"
}
