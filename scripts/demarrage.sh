#!/usr/bin/env bash
# La ligne de hyprland.lua qui démarre hyprdesk (MLG-627), sourcée par
# scripts/install.sh, essayée par scripts/verifier-demarrage.sh :
#
#   hl.exec_cmd("<chemin>/hyprdesk start")
#
# Les versions jusqu'à la 0.4 posaient une ligne qui démarrait
# hyprdesk.service : elle est remplacée. Une ligne écrite autrement est à
# l'utilisateur : gardée, et l'unit systemd avec elle.

START_MARK="hyprdesk : démarrage à la connexion"
START_OLD_RE="hl[.]exec_cmd[(]\"sh -c 'systemctl --user import-environment [A-Z_ ]+; systemctl --user start hyprdesk[.]service'\"[)]"
START_NEW_RE='hl[.]exec_cmd[(]"[^"]*hyprdesk start"[)]'

# demarrage_etat <hyprland.lua> <commande> : absent (pas de fichier), bon
# (la commande est là), ancien (la ligne d'avant, ou celle d'une autre copie
# du programme), utilisateur (une autre ligne démarre hyprdesk.service), vide.
demarrage_etat() {
    local actives
    [[ -f "$1" ]] || { echo absent; return; }
    actives="$(grep -v '^[[:space:]]*--' "$1" || true)"
    if grep -qF -- "$2" <<< "$actives"; then
        echo bon
    elif grep -Eq -- "$START_OLD_RE|$START_NEW_RE" <<< "$actives"; then
        echo ancien
    elif grep -q 'hyprdesk[.]service' <<< "$actives"; then
        echo utilisateur
    else
        echo vide
    fi
}

# demarrage_poser <hyprland.lua> <commande> : le fichier avec la commande, sur
# la sortie. Ligne d'avant : même place, même retrait. Sinon en tête du bloc
# hl.on("hyprland.start", …), ou dans un bloc neuf à la fin.
demarrage_poser() {
    case "$(demarrage_etat "$1" "$2")" in
        ancien)
            awk -v mark="$START_MARK" -v cmd="$2" -v old="$START_OLD_RE" -v new="$START_NEW_RE" '
                index($0, "-- " mark) {
                    print substr($0, 1, index($0, "--") - 1) "-- " mark " (écrit par scripts/install.sh)"
                    suite = 1; next
                }
                suite && /^[[:space:]]*-- (transmis à systemd|que toutes les distributions)/ { next }
                { suite = 0 }
                $0 !~ /^[[:space:]]*--/ && ($0 ~ old || $0 ~ new) {
                    match($0, /^[[:space:]]*/)
                    print substr($0, 1, RLENGTH) cmd; next
                }
                { print }' "$1"
            ;;
        vide)
            awk -v mark="$START_MARK" -v cmd="$2" '
                function pose() {
                    print "    -- " mark " (écrit par scripts/install.sh)"
                    print "    " cmd
                    fait = 1
                }
                { print }
                !fait && /^hl\.on\("hyprland\.start", function\(\)/ { pose() }
                END {
                    if (!fait) {
                        print "\nhl.on(\"hyprland.start\", function()"
                        pose()
                        print "end)"
                    }
                }' "$1"
            ;;
        *) cat -- "$1" ;;
    esac
}

# demarrage_unite_autre <programme> [dossier…] : la première hyprdesk.service
# du système (celle d'un paquet) qui lance un autre programme ; code 1 sans
# elle. Retirer l'unit de ~/.config/systemd/user la découvrirait : un
# « systemctl --user start hyprdesk » lancerait une vieille version, qui
# refuse la configuration d'aujourd'hui (ni barre, ni icônes).
demarrage_unite_autre() {
    local prog="$1" d
    shift
    (($#)) || set -- /etc/systemd/user /usr/local/lib/systemd/user /usr/lib/systemd/user
    for d in "$@"; do
        [[ -f "$d/hyprdesk.service" ]] || continue
        # systemd ne lit que la première trouvée.
        awk -F'[= ]' -v p="$prog" '$1 == "ExecStart" && $2 == p { ok = 1 } END { exit !ok }' \
            "$d/hyprdesk.service" && return 1
        printf '%s\n' "$d/hyprdesk.service"
        return 0
    done
    return 1
}
