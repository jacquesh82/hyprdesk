#!/usr/bin/env bash
# Recettes Gentoo et NixOS (MLG-696, MLG-697) : elles téléchargent les paquets
# d'une release, donc leurs empreintes ne se calculent qu'une fois celle-ci
# publiée. À lancer après chaque release, puis à proposer en pull request.
#
#   scripts/maj-recettes.sh              la version de Cargo.toml
#   scripts/maj-recettes.sh 0.5.1        une autre version publiée
#   scripts/maj-recettes.sh --verifier   contrôle sans rien télécharger : les
#                                        deux recettes visent la même version
#
# Les paquets sont comparés au SHA256SUMS de la release avant d'être repris.
# Depuis la 0.5.2 : le bureau et un paquet par application
# (packaging/applications.tsv, MLG-700). Une application arrivée depuis la
# dernière release est ajoutée aux deux recettes, après celle qui la précède
# dans la table.
set -euo pipefail
cd "$(dirname "$0")/.."

PAQUETS=(hyprdesk)
while IFS=$'\t' read -r nom _; do
    [[ -n "$nom" && "$nom" != \#* ]] && PAQUETS+=("$nom")
done < packaging/applications.tsv

GENTOO=packaging/gentoo/gui-apps/hyprdesk-bin
NIX=packaging/nix/package.nix

ebuild_version() {
    local f v=""
    for f in "$GENTOO"/hyprdesk-bin-*.ebuild; do
        v="${f##*/hyprdesk-bin-}"
    done
    echo "${v%.ebuild}"
}
nix_version() { sed -n 's/^  version = "\(.*\)";$/\1/p' "$NIX"; }

if [[ "${1:-}" == --verifier ]]; then
    e="$(ebuild_version)" n="$(nix_version)"
    [[ -n "$e" && "$e" == "$n" ]] || { echo "recettes : Gentoo $e, NixOS $n" >&2; exit 1; }
    for a in "${PAQUETS[@]}"; do
        g=0 x=0
        grep -q "^DIST $a-$e-1-x86_64.pkg.tar.zst " "$GENTOO/Manifest" && g=1
        grep -q "^    $a = " "$NIX" && x=1
        if ((g && x)); then
            continue
        elif ((g || x)) || [[ "$a" == hyprdesk ]]; then
            echo "recettes : $a $e absent du Manifest Gentoo ou de $NIX" >&2
            exit 1
        fi
        # Application arrivée après cette release : ni l'une ni l'autre recette
        # ne peut en avoir l'empreinte. À ajouter aux deux à la prochaine.
        echo "recettes : $a attend la release suivante (absente de la $e)"
    done
    ! grep -q 'lib.fakeHash' "$NIX" || { echo "recettes : empreinte manquante dans $NIX" >&2; exit 1; }
    echo "recettes Gentoo et NixOS cohérentes (hyprdesk $e)"
    exit 0
fi

V="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
[[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version attendue : X.Y.Z" >&2; exit 2; }
URL="https://github.com/jacquesh82/hyprdesk/releases/download/v$V"
TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT

curl -fsSL -o "$TMP/SHA256SUMS" "$URL/SHA256SUMS"
declare -A sri=()
manifest=""
for a in "${PAQUETS[@]}"; do
    f="$a-$V-1-x86_64.pkg.tar.zst"
    curl -fsSL -o "$TMP/$f" "$URL/$f"
    sha="$(sha256sum "$TMP/$f" | cut -d' ' -f1)"
    grep -qE "^$sha [ *](\./)?$f$" "$TMP/SHA256SUMS" \
        || { echo "$f : empreinte différente de SHA256SUMS" >&2; exit 1; }
    sri[$a]="sha256-$(openssl dgst -sha256 -binary "$TMP/$f" | base64 -w0)"
    manifest+="DIST $f $(stat -c %s "$TMP/$f") BLAKE2B $(b2sum "$TMP/$f" | cut -d' ' -f1) SHA512 $(sha512sum "$TMP/$f" | cut -d' ' -f1)"$'\n'
done

# Les deux recettes sont préparées à part : rien n'est écrit si l'une échoue.
ancienne="$(ebuild_version)"
cp "$GENTOO/hyprdesk-bin-$ancienne.ebuild" "$TMP/ebuild"
cp "$NIX" "$TMP/package.nix"
sed -i "s/^  version = \".*\";$/  version = \"$V\";/" "$TMP/package.nix"
avant=""
for a in "${PAQUETS[@]}"; do
    if ! grep -q "^    $a = " "$TMP/package.nix"; then
        sed -i -e "/^    $avant = /a\\    $a = \"\";" -e "/^    \"$avant\"$/a\\    \"$a\"" "$TMP/package.nix"
    fi
    if ! grep -qF "/$a-\${PV}-1-" "$TMP/ebuild" && [[ "$a" != hyprdesk ]]; then
        sed -i "/\/$avant-\${PV}-1-/{p;s|/$avant-|/$a-|}" "$TMP/ebuild"
    fi
    sed -i "s|^\(    $a = \).*;$|\1\"${sri[$a]}\";|" "$TMP/package.nix"
    if [[ "$a" != hyprdesk ]]; then
        { grep -q "^    $a = \"sha256-" "$TMP/package.nix" && grep -qx "    \"$a\"" "$TMP/package.nix" \
            && grep -qF "/$a-\${PV}-1-" "$TMP/ebuild"; } \
            || { echo "recettes : $a n'a pas pu être ajouté" >&2; exit 1; }
    fi
    avant="$a"
done
[[ "$ancienne" == "$V" ]] \
    || mv "$GENTOO/hyprdesk-bin-$ancienne.ebuild" "$GENTOO/hyprdesk-bin-$V.ebuild"
cat "$TMP/ebuild" > "$GENTOO/hyprdesk-bin-$V.ebuild"
printf '%s' "$manifest" > "$GENTOO/Manifest"
cat "$TMP/package.nix" > "$NIX"

bash "$0" --verifier
