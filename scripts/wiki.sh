#!/usr/bin/env bash
# Wiki GitHub de hyprdesk (github.com/jacquesh82/hyprdesk/wiki), en anglais,
# assemblé depuis ce dépôt, qui fait foi (MLG-471). Deux sources :
#
# - les docs anglaises de docs/, lues au tag de la release (git show) et
#   recopiées sans réécriture ; leurs liens sont refaits : vers une autre
#   doc publiée, la page du wiki ; vers le reste du dépôt, le fichier au tag
#   (images par raw.githubusercontent.com, pour qu'elles s'affichent) ;
# - les pages écrites pour le wiki, dans docs/wiki/ (arbre de travail) :
#   accueil, installation, notes de version, dépannage, compatibilité,
#   barre latérale et pied de page. @VERSION@ y devient la version (0.3.0)
#   et @TAG@ le tag (v0.3.0).
#
#   bash scripts/wiki.sh                     assemble, montre ce qui changerait
#   bash scripts/wiki.sh --push              assemble, commite, pousse le wiki
#   bash scripts/wiki.sh --tag v0.3.0        un autre tag que le dernier
#   bash scripts/wiki.sh --out <dossier>     garde les pages assemblées là
#
# Le dépôt du wiki (hyprdesk.wiki.git) n'existe qu'une fois une première page
# créée dans l'interface de GitHub ; le script le dit s'il manque. Chaque
# passe est un commit du wiki qui cite le tag et le commit de hyprdesk.
#
# Options : --push, --tag <tag>, --out <dossier>, --remote <url> (sinon
# https://github.com/jacquesh82/hyprdesk.wiki.git).
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
depot="jacquesh82/hyprdesk"
push=0
tag=""
out=""
remote=""
while (($#)); do
    case "$1" in
        --push) push=1; shift ;;
        --tag) tag="${2:?--tag <tag>}"; shift 2 ;;
        --out) out="${2:?--out <dossier>}"; shift 2 ;;
        --remote) remote="${2:?--remote <url>}"; shift 2 ;;
        -h|--help) sed -n '2,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "option inconnue : $1" >&2; exit 2 ;;
    esac
done
cd "$root"
[[ -n "$tag" ]] || tag="$(git describe --tags --abbrev=0 --match 'v[0-9]*')"
git rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "tag inconnu : $tag" >&2; exit 2; }
version="${tag#v}"
commit="$(git rev-parse --short "$tag^{commit}")"
[[ -n "$remote" ]] || remote="https://github.com/$depot.wiki.git"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
[[ -n "$out" ]] || out="$tmp/pages"
rm -rf "$out"
mkdir -p "$out"

# Pages tirées de docs/ au tag : chemin dans le dépôt, nom de la page.
publiees=(
    "docs/GUIDE.md:User-Guide"
    "docs/ADVANCED.md:Advanced-Guide"
    "docs/WRITING_PLUGINS.md:Writing-a-Plugin"
    "docs/PLUGINS.en.md:Plugin-Internals"
)

python3 -I - "$root" "$out" "$tag" "$version" "$commit" "$depot" "${publiees[@]}" <<'PY'
import os, posixpath, re, subprocess, sys

root, out, tag, version, commit, depot, *pairs = sys.argv[1:]
pages = dict(pair.split(":", 1) for pair in pairs)
# Le README est l'accueil du dépôt ; dans le wiki, c'est Home.
pages["README.md"] = "Home"
blob = f"https://github.com/{depot}/blob/{tag}/"
raw = f"https://raw.githubusercontent.com/{depot}/{tag}/"
images = (".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp")

def show(path):
    return subprocess.run(["git", "-C", root, "show", f"{tag}:{path}"],
                          check=True, capture_output=True, text=True).stdout

def target(source, link, image):
    if re.match(r"^[a-z][a-z0-9+.-]*:", link, re.I) or link.startswith(("#", "/")):
        return link
    path, _, anchor = link.partition("#")
    if not path:
        return link
    path = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
    anchor = f"#{anchor}" if anchor else ""
    if path in pages and not image:
        return pages[path] + anchor
    base = raw if image or path.lower().endswith(images) else blob
    return base + path + anchor

link = re.compile(r"(!?)\[((?:[^\[\]]|\[[^\]]*\])*)\]\(([^)\s]+)((?:\s+\"[^\"]*\")?)\)")

def rewrite(source, text):
    def one(m):
        return f"{m[1]}[{m[2]}]({target(source, m[3], m[1] == '!')}{m[4]})"
    # Les blocs de code restent tels quels (le code en ligne peut être le
    # texte d'un lien, il n'est pas mis à part).
    parts = re.split(r"(^```.*?^```)", text, flags=re.S | re.M)
    return "".join(p if i % 2 else link.sub(one, p) for i, p in enumerate(parts))

for source, page in pages.items():
    if page == "Home":
        continue
    text = rewrite(source, show(source))
    banner = (f"> Generated from [`{source}`]({blob}{source}) at {tag}. "
              "Edit it in the repository: this page is rewritten at each release.\n\n")
    with open(os.path.join(out, page + ".md"), "w") as f:
        f.write(banner + text)

wiki = os.path.join(root, "docs", "wiki")
for name in sorted(os.listdir(wiki)):
    if not name.endswith(".md"):
        continue
    with open(os.path.join(wiki, name)) as f:
        text = f.read()
    text = text.replace("@VERSION@", version).replace("@TAG@", tag).replace("@COMMIT@", commit)
    with open(os.path.join(out, name), "w") as f:
        f.write(text)
PY

# Liens internes : chaque (Page) du wiki doit viser une page assemblée.
manquantes="$(grep -ohE '\]\([A-Z][A-Za-z0-9.-]*(#[^)]*)?\)' "$out"/*.md \
    | sed -E 's/^\]\(([^#)]*).*/\1/' | sort -u \
    | while read -r p; do [[ -f "$out/$p.md" ]] || echo "$p"; done)"
[[ -z "$manquantes" ]] || { echo "pages visées mais absentes : $manquantes" >&2; exit 1; }

echo "$(find "$out" -name '*.md' | wc -l) pages pour $tag ($commit) dans $out"
if git ls-remote -q "$remote" >/dev/null 2>&1; then
    git clone -q --depth 1 "$remote" "$tmp/wiki"
else
    echo "le wiki n'existe pas encore : créer une première page sur https://github.com/$depot/wiki" >&2
    ((push == 0)) || exit 1
    exit 0
fi
find "$tmp/wiki" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
cp "$out"/*.md "$tmp/wiki/"
git -C "$tmp/wiki" add -A
if git -C "$tmp/wiki" diff --cached --quiet; then
    echo "wiki déjà à jour"
    exit 0
fi
git -C "$tmp/wiki" diff --cached --stat | tail -n 20
((push)) || { echo "(--push pour publier)"; exit 0; }
git -C "$tmp/wiki" commit -q -m "Wiki $tag (hyprdesk $commit)"
git -C "$tmp/wiki" push -q origin HEAD
echo "publié : https://github.com/$depot/wiki"
