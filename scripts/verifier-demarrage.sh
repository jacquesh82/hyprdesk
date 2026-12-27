#!/usr/bin/env bash
# Essai de scripts/demarrage.sh sur des hyprland.lua jetables, lancé par
# scripts/verify.sh : la ligne de démarrage posée, remplacée ou laissée.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=demarrage.sh disable=SC1091
source scripts/demarrage.sh
d="$(mktemp -d)"
trap 'rm -rf -- "$d"' EXIT
cmd='hl.exec_cmd("/home/x/.local/bin/hyprdesk start")'
ancienne="hl.exec_cmd(\"sh -c 'systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE XDG_CURRENT_DESKTOP; systemctl --user start hyprdesk.service'\")"
fails=0

# essai <nom> <état attendu> <contenu> <résultat attendu>
essai() {
    local etat rendu
    printf '%s\n' "$3" > "$d/hyprland.lua"
    etat="$(demarrage_etat "$d/hyprland.lua" "$cmd")"
    rendu="$(demarrage_poser "$d/hyprland.lua" "$cmd")"
    if [[ "$etat" != "$2" || "$rendu" != "$4" ]]; then
        printf 'KO %s : état %s, attendu %s\n' "$1" "$etat" "$2" >&2
        diff <(printf '%s\n' "$4") <(printf '%s\n' "$rendu") >&2 || true
        fails=$((fails + 1))
        return
    fi
    # Une deuxième installation ne change plus rien.
    printf '%s\n' "$rendu" > "$d/hyprland.lua"
    if [[ "$(demarrage_poser "$d/hyprland.lua" "$cmd")" != "$rendu" ]]; then
        printf 'KO %s : change encore au second passage\n' "$1" >&2
        fails=$((fails + 1))
    fi
}

bloc="hl.on(\"hyprland.start\", function()
    -- $START_MARK (écrit par scripts/install.sh)
    $cmd
    hl.exec_cmd(\"nm-applet\")
end)"
essai "bloc, ligne de la 0.4" ancien "hl.on(\"hyprland.start\", function()
    -- $START_MARK (écrit par scripts/install.sh) : environnement
    -- transmis à systemd, puis le service, sans attendre graphical-session.target.
    $ancienne
    hl.exec_cmd(\"nm-applet\")
end)" "$bloc"
essai "bloc ajouté par la 0.4" ancien "require(\"monitors\")

-- $START_MARK (écrit par scripts/install.sh) : environnement de la session
-- transmis à systemd, puis le service, sans attendre graphical-session.target,
-- que toutes les distributions n'activent pas sous Hyprland.
hl.on(\"hyprland.start\", function()
    $ancienne
end)" "require(\"monitors\")

-- $START_MARK (écrit par scripts/install.sh)
hl.on(\"hyprland.start\", function()
    $cmd
end)"
essai "autre copie du programme" ancien "${bloc//\/home\/x\/.local\/bin//usr/bin}" "$bloc"
essai "déjà en place" bon "$bloc" "$bloc"
essai "bloc sans hyprdesk" vide "hl.on(\"hyprland.start\", function()
    hl.exec_cmd(\"nm-applet\")
end)" "$bloc"
essai "sans bloc" vide 'require("inputs")' "require(\"inputs\")

hl.on(\"hyprland.start\", function()
    -- $START_MARK (écrit par scripts/install.sh)
    $cmd
end)"
perso='hl.exec_cmd("uwsm app -- systemctl --user start hyprdesk.service")'
essai "ligne de l'utilisateur" utilisateur "$perso" "$perso"
essai "ligne coupée" vide "hl.on(\"hyprland.start\", function()
    -- $ancienne
end)" "hl.on(\"hyprland.start\", function()
    -- $START_MARK (écrit par scripts/install.sh)
    $cmd
    -- $ancienne
end)"
[[ "$(demarrage_etat "$d/rien.lua" "$cmd")" == absent ]] || { echo "KO fichier absent" >&2; fails=$((fails + 1)); }

# unite <nom> <attendu> <dossier…> : l'unit d'un paquet qui lance autre chose.
unite() {
    local nom="$1" attendu="$2" rendu
    shift 2
    rendu="$(demarrage_unite_autre /home/x/.local/bin/hyprdesk "$@" || true)"
    [[ "$rendu" == "$attendu" ]] && return
    printf 'KO %s : « %s », attendu « %s »\n' "$nom" "$rendu" "$attendu" >&2
    fails=$((fails + 1))
}
mkdir -p "$d/vide" "$d/paquet" "$d/meme"
printf '[Service]\nExecStart=/usr/bin/hyprdesk daemon --replace\n' > "$d/paquet/hyprdesk.service"
printf '[Service]\nExecStart=/home/x/.local/bin/hyprdesk start\n' > "$d/meme/hyprdesk.service"
unite "aucune unit de paquet" "" "$d/vide"
unite "unit d'un paquet" "$d/paquet/hyprdesk.service" "$d/vide" "$d/paquet"
unite "unit du même programme" "" "$d/meme"
unite "la première seule compte" "" "$d/meme" "$d/paquet"
((fails == 0)) || { printf '%d essai(s) en échec\n' "$fails" >&2; exit 1; }
echo "ligne de démarrage : essais ok"
