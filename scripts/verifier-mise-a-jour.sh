#!/usr/bin/env bash
# Essai de « update.sh --release » (la mise à jour que hyprdesk lance seul,
# MLG-804), lancé par scripts/verify.sh : un dépôt distant factice, sa release
# et un pas de plus sur sa branche. Ni réseau, ni installation : curl, cosign
# et install.sh sont des doublures.
set -euo pipefail
cd "$(dirname "$0")/.."
racine="$PWD"
d="$(mktemp -d)"
trap 'rm -rf -- "$d"' EXIT
export HOME="$d/home" XDG_STATE_HOME="$d/etat" XDG_DATA_HOME="$d/donnees" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=essai GIT_AUTHOR_EMAIL=essai@example.invalid GIT_COMMITTER_NAME=essai GIT_COMMITTER_EMAIL=essai@example.invalid
unset HYPRLAND_INSTANCE_SIGNATURE HYPRDESK_REQUIRE_SIGNATURE
fails=0
attendu() { # attendu <cas> <voulu> <obtenu>
    [[ "$2" == "$3" ]] && return 0
    printf 'KO %s : « %s » ; attendu « %s »\n' "$1" "$3" "$2" >&2
    fails=$((fails + 1))
}

mkdir -p "$HOME" "$d/bin" "$d/amont/scripts" "$d/amont/packaging"
cp scripts/*.sh "$d/amont/scripts/"
cp packaging/*.tsv "$d/amont/packaging/"
version() { printf '[package]\nname = "hyprdesk"\nversion = "%s"\n' "$1" > "$d/amont/Cargo.toml"; }
enregistre() { git -C "$d/amont" add -A && git -C "$d/amont" commit -qm "$1"; }
# install.sh note ce qui le lance : son commit, et l'exigence de signature.
cat > "$d/amont/scripts/install.sh" <<FIN
#!/usr/bin/env bash
echo "\$(git rev-parse HEAD) signature=\${HYPRDESK_REQUIRE_SIGNATURE:-0}" >> "$d/installe"
FIN
chmod +x "$d/amont/scripts/install.sh"
git init -q -b main "$d/amont"
version 9.0.0; enregistre ancienne
git clone -q "$d/amont" "$d/clone"
version 9.1.0; enregistre release
git -C "$d/amont" tag v9.1.0
release="$(git -C "$d/amont" rev-parse HEAD)"
version 9.2.0; enregistre "après la release"

# cosign : accepte le seul commit écrit dans $d/signe.
# shellcheck disable=SC2016
printf '#!/bin/sh\nwhile [ $# -gt 0 ]; do case "$1" in -o) echo x > "$2"; shift ;; esac; shift; done\n' > "$d/bin/curl"
cat > "$d/bin/cosign" <<FIN
#!/bin/sh
echo "\$*" >> "$d/cosign"
case " \$* " in *" --certificate-github-workflow-sha \$(cat "$d/signe") "*) exit 0 ;; esac
exit 1
FIN
chmod +x "$d/bin/curl" "$d/bin/cosign"

lance() { # lance <options…> : code de sortie, dépôt et installation remis à neuf avant
    git -C "$d/clone" reset -q --hard "$depart"
    rm -f "$d/installe" "$d/cosign"
    rc=0
    (cd "$d/clone" && PATH="$chemin" ./scripts/update.sh --yes --optional-deps none "$@") >"$d/sortie" 2>&1 </dev/null || rc=$?
}
depart="$(git -C "$d/clone" rev-parse HEAD)"
chemin="$d/bin:$PATH"

echo "$release" > "$d/signe"
lance --release 9.1.0
attendu "signée : dépôt au commit de la release, pas à la tête de main" "$release" "$(git -C "$d/clone" rev-parse HEAD)"
attendu "signée : installée depuis ce commit, paquets signés exigés" "$release signature=1" "$(cat "$d/installe" 2>/dev/null)"
grep -q 'refs/tags/v9.1.0' "$d/cosign" || attendu "identité vérifiée" "le tag v9.1.0" "$(cat "$d/cosign")"

echo 0000000000000000000000000000000000000000 > "$d/signe"
lance --release 9.1.0
attendu "signée pour un autre commit : refusée" 1 "$rc"
attendu "signée pour un autre commit : dépôt inchangé" "$depart" "$(git -C "$d/clone" rev-parse HEAD)"
attendu "signée pour un autre commit : rien lancé" "" "$(cat "$d/installe" 2>/dev/null)"

# Sans cosign : les programmes du poste, moins lui.
mkdir "$d/sans"
IFS=: read -ra dossiers <<<"$PATH"
for x in "${dossiers[@]}"; do
    for p in "$x"/*; do
        [[ -x "$p" && ! -e "$d/sans/${p##*/}" && "${p##*/}" != cosign ]] && ln -s "$p" "$d/sans/${p##*/}"
    done
done
ln -sf "$d/bin/curl" "$d/sans/curl"
chemin="$d/sans"
echo "$release" > "$d/signe"
lance --release 9.1.0
attendu "sans cosign : refusée" 1 "$rc"
attendu "sans cosign : dépôt inchangé" "$depart" "$(git -C "$d/clone" rev-parse HEAD)"
attendu "sans cosign : rien lancé" "" "$(cat "$d/installe" 2>/dev/null)"
chemin="$d/bin:$PATH"

lance --release 9.9.9
attendu "release absente : refusée" "1 $depart" "$rc $(git -C "$d/clone" rev-parse HEAD)"
lance --release '9.1.0; x'
attendu "version mal formée : refusée" 2 "$rc"

# Lancée à la main, sans --release : la tête de la branche, comme avant.
lance
attendu "à la main : tête de main" "$(git -C "$d/amont" rev-parse HEAD) signature=0" "$(cat "$d/installe" 2>/dev/null)"

if ((fails)); then
    echo "--- dernière sortie de update.sh" >&2
    tail -20 "$d/sortie" >&2
    exit 1
fi
echo "mise à jour automatique : signature exigée (${racine##*/})"
