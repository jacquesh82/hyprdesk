#!/usr/bin/env bash
# Pack SmartUI par défaut (MLG-519) : les icônes de fichiers et
# d'emplacements livrées avec hyprdesk, posées au démarrage dans le thème
# de chacun (seulement celles qui y manquent), puis colorisées à sa couleur.
# Personne n'a à dessiner la première version.
#
# Ce script reprend le pack dessiné sur ce poste comme nouveau pack par
# défaut : il copie ses icônes dans assets/icons/smartui-pack/, note leur
# accent et les types ajoutés, et régénère la liste embarquée dans le
# binaire (src/smartui_pack_default.rs).
#
#   bash scripts/pack-defaut.sh            depuis ~/.local/share/icons/hyprdesk-smartui
#   bash scripts/pack-defaut.sh <thème>    depuis un autre dossier de thème
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
theme="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/icons/hyprdesk-smartui}"
dest="$root/assets/icons/smartui-pack"
list="$root/src/smartui_pack_default.rs"

for ctx in mimetypes places; do
    [[ -d "$theme/scalable/$ctx" ]] || { echo "pas de $theme/scalable/$ctx" >&2; exit 1; }
done
accent="$(tr -d '[:space:]' < "$theme/pack-accent" 2>/dev/null || true)"
[[ "$accent" =~ ^#[0-9a-fA-F]{6}$ ]] || { echo "accent du pack illisible : $theme/pack-accent" >&2; exit 1; }

# Rien d'actif dans une icône livrée (même règle que crate::smartui::extract_svg).
if grep -lisE '<script|<image|<foreignObject|@import|javascript:|[[:space:]]on[a-z]+[[:space:]]*=' \
    "$theme"/scalable/{mimetypes,places}/*.svg; then
    echo "icône active refusée (ci-dessus)" >&2
    exit 1
fi

rm -rf "$dest"
mkdir -p "$dest/mimetypes" "$dest/places"
cp "$theme"/scalable/mimetypes/*.svg "$dest/mimetypes/"
cp "$theme"/scalable/places/*.svg "$dest/places/"
echo "${accent,,}" > "$dest/accent"
# Types ajoutés dont l'icône est livrée.
: > "$dest/extra.tsv"
if [[ -f "$theme/pack-extra.tsv" ]]; then
    while IFS=$'\t' read -r name what; do
        [[ -f "$dest/mimetypes/$name.svg" ]] && printf '%s\t%s\n' "$name" "$what" >> "$dest/extra.tsv"
    done < "$theme/pack-extra.tsv"
fi

{
    echo "//! Pack SmartUI par défaut (MLG-519), embarqué dans le binaire."
    echo "//! Généré par scripts/pack-defaut.sh : ne pas modifier à la main."
    echo
    echo "/// Accent avec lequel les icônes livrées sont colorisées."
    echo "pub const ACCENT: &str = \"${accent,,}\";"
    echo
    echo "/// Types ajoutés au pack livré (\`nom<TAB>description\`)."
    echo "pub const EXTRAS: &str = include_str!(\"../assets/icons/smartui-pack/extra.tsv\");"
    echo
    echo "/// (contexte, nom, SVG) de chaque icône livrée."
    echo "pub const ICONS: &[(&str, &str, &str)] = &["
    for ctx in places mimetypes; do
        for f in "$dest/$ctx"/*.svg; do
            name="$(basename "$f" .svg)"
            echo "    (\"$ctx\", \"$name\", include_str!(\"../assets/icons/smartui-pack/$ctx/$name.svg\")),"
        done
    done
    echo "];"
} > "$list"

n_m=$(find "$dest/mimetypes" -name "*.svg" | wc -l)
n_p=$(find "$dest/places" -name "*.svg" | wc -l)
echo "pack par défaut : $n_p emplacements, $n_m types, accent ${accent,,} ($(du -sh "$dest" | cut -f1))"
