#!/usr/bin/env bash
# Miroirs publics des applications autonomes de hyprdesk (HyprTerm,
# HyprFiles, HyprIndex, HyprPerf, HyprNote, HyprCalc, HyprDisk) : chacune a son dépôt GitHub, tenu à jour depuis ce dépôt-ci,
# qui fait foi. Le manifeste packaging/miroirs/<nom>.liste dit ce qui part ;
# les fichiers gardent leurs chemins, si bien que les include_bytes! vers
# assets/ ou locales/ marchent tels quels. Le Cargo.toml racine du miroir est
# généré (espace de travail réduit aux crates utiles, mêmes correctifs
# [patch.crates-io], même profil de release), Cargo.lock repris de hyprdesk
# puis élagué par cargo, sans changer une version.
#
#   bash scripts/miroir.sh hyprterm                  assemble, montre ce qui changerait
#   bash scripts/miroir.sh --check hyprterm          … et compile et teste le miroir
#   bash scripts/miroir.sh --push hyprterm hyprfiles assemble, commite, pousse
#
# Chaque synchronisation est un commit du miroir qui cite le commit de
# hyprdesk (fichier HYPRDESK_SYNC) et les commits venus depuis la précédente.
# Le workflow .github/workflows/miroirs.yml le lance à chaque push sur main ;
# il s'authentifie par une clé de déploiement du miroir (MIROIR_<NOM>_KEY).
#
# Options : --push, --check, --remote <url> (sinon git@github.com:<depot>.git,
# ou https://github.com/<depot>.git avec --https), --work <dossier> (clone du
# miroir gardé entre deux passes ; sinon un dossier jetable).
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
push=0
check=0
https=0
remote=""
work=""
names=()
while (($#)); do
    case "$1" in
        --push) push=1; shift ;;
        --check) check=1; shift ;;
        --https) https=1; shift ;;
        --remote) remote="${2:?--remote <url>}"; shift 2 ;;
        --work) work="${2:?--work <dossier>}"; shift 2 ;;
        -h|--help) sed -n '2,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) echo "option inconnue : $1" >&2; exit 2 ;;
        *) names+=("$1"); shift ;;
    esac
done
((${#names[@]})) || { echo "usage : scripts/miroir.sh [--push] [--check] <hyprterm|hyprfiles|hyprindex|hyprperf|hyprnote|hyprcalc|hyprdisk>…" >&2; exit 2; }
if ((${#names[@]} > 1)) && [[ -n "$remote" ]]; then
    echo "--remote ne vaut que pour un seul miroir" >&2
    exit 2
fi

# Lecture du manifeste : variables depot, paquet, membres[], patches[],
# chemins[], modele.
lire() {
    local f="$root/packaging/miroirs/$1.liste" cle reste
    [[ -f "$f" ]] || { echo "pas de manifeste : $f" >&2; return 1; }
    depot="" paquet="" modele="" installeur="" membres=() patches=() chemins=()
    while read -r cle reste; do
        [[ -z "$cle" || "$cle" == \#* ]] && continue
        case "$cle" in
            depot) depot="$reste" ;;
            paquet) paquet="$reste" ;;
            modele) modele="$reste" ;;
            installeur) installeur="$reste" ;;
            membre) membres+=("$reste") ;;
            patch) patches+=("$reste") ;;
            chemin) chemins+=("$reste") ;;
            *) echo "$f : clé inconnue « $cle »" >&2; return 1 ;;
        esac
    done < "$f"
    [[ -n "$depot" && -n "$paquet" && ${#membres[@]} -gt 0 ]] || {
        echo "$f : depot, paquet et au moins un membre sont requis" >&2
        return 1
    }
}

# Chemins de hyprdesk dont dépend le miroir (pour le journal des commits).
sources() {
    printf '%s\n' "${membres[@]}" "${chemins[@]}"
    local p
    for p in "${patches[@]}"; do printf 'vendor/%s\n' "$p"; done
    [[ -n "$modele" ]] && printf 'packaging/miroirs/%s\n' "$modele"
    printf 'packaging/miroirs/%s.liste\nscripts/miroir.sh\nCargo.lock\n' "$nom"
    [[ -n "$installeur" ]] && printf 'packaging/miroirs/installeur.sh\n'
    return 0
}

# Cargo.toml racine du miroir.
cargo_toml() {
    local m p
    echo "# Généré par scripts/miroir.sh de hyprdesk (https://github.com/jacquesh82/hyprdesk),"
    echo "# qui fait foi : une modification faite ici serait écrasée à la synchronisation"
    echo "# suivante. Proposez-la plutôt à hyprdesk."
    echo "[workspace]"
    echo 'resolver = "3"'
    echo "members = ["
    for m in "${membres[@]}"; do printf '    "%s",\n' "$m"; done
    echo "]"
    for m in "${membres[@]}"; do
        if grep -qx "name = \"$paquet\"" "$m/Cargo.toml"; then
            printf 'default-members = ["%s"]\n' "$m"
        fi
    done
    if ((${#patches[@]})); then
        echo
        echo "# Correctifs d'iced repris de hyprdesk (vendor/*/HYPRDESK.md)."
        echo "[patch.crates-io]"
        for p in "${patches[@]}"; do printf '%s = { path = "vendor/%s" }\n' "$p" "$p"; done
    fi
    echo
    # Profils de hyprdesk, tels quels.
    sed -n '/^\[profile\./,$p' "$root/Cargo.toml"
}

assembler() {
    local dest="$1" c p
    cd "$root"
    for c in "${membres[@]}" "${chemins[@]}"; do
        [[ -e "$c" ]] || { echo "$nom : chemin absent de hyprdesk : $c" >&2; return 1; }
        mkdir -p -- "$dest/$(dirname -- "$c")"
        # Fichiers suivis par git seulement : ni target/, ni brouillons.
        git ls-files -z -- "$c" | while IFS= read -r -d '' f; do
            mkdir -p -- "$dest/$(dirname -- "$f")"
            cp -p -- "$f" "$dest/$f"
        done
    done
    for p in "${patches[@]}"; do
        git ls-files -z -- "vendor/$p" | while IFS= read -r -d '' f; do
            mkdir -p -- "$dest/$(dirname -- "$f")"
            cp -p -- "$f" "$dest/$f"
        done
    done
    if [[ -n "$modele" ]]; then
        (cd "packaging/miroirs/$modele" && git ls-files -z .) | while IFS= read -r -d '' f; do
            mkdir -p -- "$dest/$(dirname -- "$f")"
            cp -p -- "packaging/miroirs/$modele/$f" "$dest/$f"
        done
    fi
    if [[ -n "$installeur" ]]; then
        # install.sh en une ligne : le modèle commun, rempli pour ce miroir.
        local i_nom i_paquet i_binaire i_lien i_bureau i_role i_role_txt
        read -r i_nom i_paquet i_binaire i_lien i_bureau i_role i_role_txt <<< "$installeur"
        sed -e "s|@NOM@|$i_nom|g" -e "s|@DEPOT@|$depot|g" -e "s|@PAQUET@|$i_paquet|g" -e "s|@BINAIRE@|$i_binaire|g" \
            -e "s|@LIEN@|$i_lien|g" -e "s|@BUREAU@|$i_bureau|g" -e "s|@ROLE@|$i_role|g" \
            -e "s|@ROLE_TXT@|${i_role_txt//_/ }|g" \
            packaging/miroirs/installeur.sh > "$dest/install.sh"
        chmod 755 "$dest/install.sh"
    fi
    (cd "$dest" && cargo_toml > Cargo.toml)
    cp -- Cargo.lock "$dest/Cargo.lock"
    # Élagage du verrou : cargo retire ce que l'espace réduit n'atteint
    # plus, sans changer une version (--locked refuserait tout ajout).
    cd "$dest"
    if ! cargo metadata --format-version 1 --offline >/dev/null 2>&1; then
        cargo metadata --format-version 1 >/dev/null
    fi
    if ! cargo metadata --format-version 1 --locked --offline >/dev/null 2>&1 \
        && ! cargo metadata --format-version 1 --locked >/dev/null; then
        echo "$nom : Cargo.lock du miroir incohérent" >&2
        return 1
    fi
    cd "$root"
}

synchro() {
    nom="$1"
    lire "$nom"
    local tmp clone url head last log msg
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/miroir-$nom.XXXXXX")"
    # shellcheck disable=SC2064
    trap "rm -rf -- '$tmp'" RETURN
    clone="${work:+$work/$nom}"
    clone="${clone:-$tmp/clone}"
    url="$remote"
    if [[ -z "$url" ]]; then
        if ((https)); then url="https://github.com/$depot.git"; else url="git@github.com:$depot.git"; fi
    fi
    if [[ -d "$clone/.git" ]]; then
        git -C "$clone" fetch -q origin && git -C "$clone" reset -q --hard origin/main 2>/dev/null || true
    else
        rm -rf -- "$clone"
        if ! git clone -q "$url" "$clone" 2>/dev/null; then
            echo "$nom : miroir vide ou injoignable, premier commit" >&2
            git init -q -b main "$clone"
            git -C "$clone" remote add origin "$url"
        fi
    fi
    assembler "$tmp/export"
    head="$(git -C "$root" rev-parse HEAD)"
    last="$(cat "$clone/HYPRDESK_SYNC" 2>/dev/null || true)"
    printf '%s\n' "$head" > "$tmp/export/HYPRDESK_SYNC"
    # Le miroir devient l'export : ce qui n'en fait plus partie s'en va.
    find "$clone" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf -- {} +
    cp -a -- "$tmp/export/." "$clone/"
    git -C "$clone" add -A
    if git -C "$clone" diff --cached --quiet; then
        echo "$nom : à jour ($depot, hyprdesk@${head:0:9})"
        return 0
    fi
    if [[ -n "$last" ]] && git -C "$root" cat-file -e "$last^{commit}" 2>/dev/null; then
        mapfile -t src < <(sources)
        log="$(git -C "$root" log --no-merges --format='- %h %<(100,trunc)%s' "$last..$head" -- "${src[@]}")"
    else
        log="- première synchronisation"
    fi
    msg="Synchro depuis hyprdesk@${head:0:9}

${log:-- fichiers générés seulement}

Source : https://github.com/jacquesh82/hyprdesk/commit/$head"
    git -C "$clone" diff --cached --stat | tail -1
    if ((check)); then
        (cd "$clone" && cargo build --locked --release -p "$paquet" && cargo test --locked --workspace)
    fi
    if ((push)); then
        git -C "$clone" -c user.name="${GIT_AUTHOR_NAME:-hyprdesk-miroir}" \
            -c user.email="${GIT_AUTHOR_EMAIL:-hyprdesk-miroir@users.noreply.github.com}" \
            commit -q -m "$msg"
        git -C "$clone" push -q origin HEAD:main
        echo "$nom : poussé vers $depot (hyprdesk@${head:0:9})"
    else
        echo "$nom : changements prêts dans $clone (sans --push, rien n'est envoyé)"
        echo "$msg" | head -12
        if [[ -z "$work" ]]; then
            echo "(dossier jetable : --work <dossier> pour le garder)"
        fi
    fi
}

for n in "${names[@]}"; do
    synchro "$n"
done
