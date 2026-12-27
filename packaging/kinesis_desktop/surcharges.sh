#!/usr/bin/env bash
# Les dépendances du paquet kinesis_desktop (section « overrides » de nfpm),
# sur la sortie : celles de hyprdesk (packaging/nfpm.yaml.in), sans les paquets
# que packaging/dependances.tsv réserve à hyprdesk, avec ceux qu'elle réserve à
# kinesis_desktop. Les deux listes ne peuvent pas s'écarter l'une de l'autre.
#
# Lancé par scripts/package.sh ; vérifié par les tests de src/doctor.rs.
set -euo pipefail
cd "$(dirname "$0")/../.."
TABLE=packaging/dependances.tsv
LOGIND="default-logind | logind" # systemd ou elogind, sous Debian

# colonne <bureau> <n° de colonne> : les paquets de ce bureau seul.
colonne() {
    awk -F'\t' -v b="$1" -v c="$2" '!/^#/ && $10 == b && $c != "-" { print $c }' "$TABLE" | sort -u
}
# Un paquet qu'une ligne commune demande aussi reste.
hors() {
    comm -23 <(colonne hyprdesk "$1") <(colonne tous "$1")
}

format="" cle=""
while IFS= read -r ligne; do
    case "$ligne" in
        "  deb:") format=5 ;;
        "  rpm:") format=6 ;;
        "  archlinux:") format=4 ;;
    esac
    # L'installation d'Arch a son propre message (packaging/arch), sans objet
    # ici : fc-cache et PAM y sont déjà réglés par le paquet.
    [[ "$ligne" == "    scripts:" || "$ligne" == "      postinstall: "* ]] && continue
    [[ "$ligne" =~ ^[[:space:]]*# ]] && continue
    if [[ "$ligne" =~ ^"    "([a-z]+):$ ]]; then
        cle="${BASH_REMATCH[1]}"
        printf '%s\n' "$ligne"
        # Le partage d'écran et les applications X11 passent par là :
        # recommandés, donc installés d'office, où le format le permet. Kinesis
        # reçoit l'écran et les claviers de logind, sans autre voie.
        if [[ "$cle" == depends && "$format" == 5 ]]; then
            printf '      - "%s"\n' "$LOGIND"
        elif [[ "$cle" == recommends ]]; then
            colonne kinesis_desktop "$format" | sed 's/^/      - /'
        elif [[ "$cle" == suggests && "$format" == 4 ]]; then
            colonne kinesis_desktop 4 | while IFS= read -r p; do
                f="$(awk -F'\t' -v p="$p" '!/^#/ && $4 == p { print $8; exit }' "$TABLE")"
                printf '      - "%s: %s"\n' "$p" "${f%, sur Kinesis}"
            done
        fi
        continue
    fi
    if [[ "$ligne" =~ ^"      - "(.*)$ ]]; then
        nom="${BASH_REMATCH[1]//\"/}"
        nom="${nom%%: *}"
        nom="${nom%% (*}"
        [[ "$nom" == "$LOGIND" ]] && continue
        grep -qxF -- "$nom" < <(hors "$format") && continue
        # Les raisons (Arch) nomment le bureau ; hyprdesk.lua est un fichier.
        ligne="$(sed -E 's/hyprdesk( |\)|$)/kinesis_desktop\1/g' <<< "$ligne")"
    fi
    printf '%s\n' "$ligne"
done < <(sed -n '/^overrides:/,$p' packaging/nfpm.yaml.in)
