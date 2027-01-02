[English version](INSTALL.md)

# Paquets, composants et miroirs

Le [README](../README.fr.md#installation) présente l'installateur, qui
suffit à la plupart. Cette page dit ce que contiennent les paquets, comment
chaque pièce s'installe seule, et d'où viennent les programmes facultatifs.

## Paquets de la release

Chaque release, sur la
[page des releases](https://github.com/jacquesh82/hyprdesk/releases/latest),
porte un paquet pour le bureau et un par application, chacun en `.deb` (amd64), `.rpm` (x86_64) et
`.pkg.tar.zst` (x86_64) :

| Paquet | Ce qu'il contient | Demande le bureau |
| --- | --- | --- |
| `hyprdesk` | Le bureau : démon, écrans de verrouillage et de connexion, agent polkit, portails, moteur de thème, index de fichiers | — |
| `hyprfiles` | KFiles, le gestionnaire de fichiers | non |
| `hyprterm` | KTerm, le terminal | non |
| `hyprperf` | KPerf, le moniteur système | non |
| `hyprstore` | KStore, le centre logiciel (avant-première) | non |
| `hyprnote` | KNotes, l'éditeur de texte | non |
| `hyprcalc` | KCalc, la calculatrice | non |
| `hyprdisk` (après la 0.5.2) | KDisk, l'analyseur d'occupation des disques | non |

Jusqu'à la 0.5.1, le paquet `hyprdesk` contenait aussi KFiles, KTerm,
KPerf et KStore, et `hyprdesk-apps` KNotes et KCalc. **Pour une
mise à jour à la main, installez avec `hyprdesk` les paquets des
applications dont vous vous servez** : mettre à jour `hyprdesk` seul retire
les quatre qu'il contenait. `scripts/update.sh` s'en charge pour vous.

Les paquets demandent Hyprland 0.57 et glibc 2.39 au moins. Deux autres
recettes installent la même release : **Gentoo**, sous OpenRC ou systemd
([`packaging/gentoo`](../packaging/gentoo)), et **NixOS** unstable
([`packaging/nix`](../packaging/nix)). Chaque release porte aussi
`SHA256SUMS`, sa signature Sigstore et une nomenclature CycloneDX
(`hyprdesk.cdx.json`) ; l'installateur vérifie toujours l'empreinte, et la
signature quand `cosign` est installé. Sur Arch,
[`packaging/arch/PKGBUILD`](../packaging/arch/PKGBUILD) construit le tag de
la release par `makepkg -si`. hyprdesk n'est pas encore sur l'AUR.

## Deux bureaux, deux paquets

Le même code donne deux bureaux, chacun son compositeur et son paquet :

| | `hyprdesk` | `kinesis_desktop` |
| --- | --- | --- |
| Compositeur | Hyprland, demandé à la distribution | Kinesis, dans le paquet |
| Session | « hyprdesk » | « kinesis_desktop » |
| Réglages du bureau | `~/.config/hypr/hyprdesk/settings.lua` | `~/.config/kinesis/kinesis.db` |
| Écrans, clavier, raccourcis, règles | fichiers Lua à côté de `hyprland.lua` | `~/.config/kinesis/kinesis.db` |
| Programmes | `/usr/bin` | `/usr/lib/kinesis_desktop`, commandes `kinesis_desktop`, `kinesis-settings` et `kinesis` |
| Partage d'écran | `xdg-desktop-portal-hyprland` | `xdg-desktop-portal-wlr` |
| Applications X11 | par le paquet d'Hyprland | `xwayland`, conseillé |
| Éclairage nocturne | `hyprsunset` | pas encore |

Aucun fichier n'est commun : les deux s'installent côte à côte, et l'écran de
connexion propose les deux sessions. Sur Debian et Ubuntu, où un nom de paquet
n'accepte pas de `_`, le second s'appelle `kinesis-desktop`.

L'installateur demande lequel poser (`--compositor kinesis|hyprland`), Kinesis
d'abord. `scripts/update.sh` et `scripts/uninstall.sh` ont la même option, pour
une machine qui a les deux. `kinesis_desktop` arrive dans les releases avec la
0.6.0. D'ici là, `scripts/install_nightly_build.sh` compile le bureau et
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), au commit écrit
dans [`scripts/versions.sh`](../scripts/versions.sh), et pose les mêmes fichiers
que le paquet ; leur liste, `/usr/lib/kinesis_desktop/fichiers`, sert à les
retirer. Comptez 8 Gio libres et deux longues compilations.

Pour faire les paquets soi-même :

```bash
bash scripts/kinesis.sh sources ../mindlog.kinesis
scripts/package.sh --conteneur --bureaux --kinesis ../mindlog.kinesis
```

Les paquets arrivent dans `dist/`. `--conteneur` compile dans Debian 13
(Docker), pour qu'ils servent aussi à des distributions plus anciennes ;
`--bureaux` laisse de côté les applications. L'installateur de Kinesis (`session/install.sh`) pose lui aussi
`kinesis-portals.conf` : retirez ce qu'il a posé avant d'installer le paquet
(`sudo session/install.sh --remove`).

## Ce qui est posé

Le paquet pose ses binaires dans `/usr/bin`, une
compilation du dépôt dans `~/.local/bin` : `hyprdesk` (le démon et ses
commandes), `hyprdesk-lock`, `kgreeter`, `hyprdesk-polkit`,
`hyprdesk-theme-engine`, `hyprdesk-portal` (les portails freedesktop),
`hyprdesk-index` (l'index de fichiers de `:f`, MLG-465),
`hyprdesk-screensaver` et `hyprdesk-helper` (gestes d'administration). Chaque
application ajoute son binaire et un lien : `hyprfiles`, `hyprterm`,
`hyprperf`, `hyprstore`, `hyprnote`, `hyprcalc`, `hyprdisk`. `install.sh`, `update.sh` et
`uninstall.sh` les traitent tous de la même façon, et le bilan d'installation
vérifie chacun.

Sur Kinesis, tout est dans `/usr/lib/kinesis_desktop` et le programme du bureau
s'appelle `kinesis_desktop` (`hyprdesk` y reste un lien).

## Une application seule, compilée

Chacune a son dossier dans
[`packaging/`](../packaging/), avec un `install.sh` pour `~/.local/bin` : par
exemple `bash packaging/hyprfiles/install.sh` après
`cargo build --release --locked -p hyprdesk-scout`. La liste, avec la crate
de chacune, est dans [`packaging/applications.tsv`](../packaging/applications.tsv).
Sur Arch, `makepkg -si` dans [`packaging/hyprfiles/`](../packaging/hyprfiles/) ou
[`packaging/hyprterm/`](../packaging/hyprterm/) construit cette application seule.

## Miroirs publics

KFiles, KTerm, KPerf, KNotes, KCalc, KDisk et
HyprIndex (le démon d'index de fichiers, `crates/hyprdesk-index`) ont chacun
leur dépôt ([kfiles](https://github.com/jacquesh82/kfiles),
[kterm](https://github.com/jacquesh82/kterm),
[kperf](https://github.com/jacquesh82/kperf),
[knotes](https://github.com/jacquesh82/knotes),
[kcalc](https://github.com/jacquesh82/kcalc),
[kdisk](https://github.com/jacquesh82/kdisk),
[hyprindex](https://github.com/jacquesh82/hyprindex)), avec leur paquet et
leur CI. Ce dépôt-ci fait foi : chaque push sur
`main` qui les touche est synchronisé par `scripts/miroir.sh`
(`.github/workflows/miroirs.yml`, manifestes dans `packaging/miroirs/`), un
commit par synchronisation qui cite celui de hyprdesk. Les tickets et les
pull requests se font ici.

## Les autres composants seuls

Cinq autres binaires tournent
sans le démon hyprdesk, chacun avec son `install.sh` et son `uninstall.sh`
dans `packaging/<composant>/` : compilé depuis ce dépôt ou donné par
`--binary`, avec `--bin-dir`, `--dry-run`, et ses dépendances prises dans la
table ci-dessous (proposées comme le fait l'installation ; gestes root par
`pkexec` ou `sudo`) :

| Composant | Dossier | Sans le démon | Ce que pose le script |
| --- | --- | --- | --- |
| Verrouillage, `hyprdesk-lock` | [`packaging/lock/`](../packaging/lock/) | oui : couleurs et fond par défaut (le `lock.json` du démon est absent) | le binaire, `/etc/pam.d/hyprdesk-lock` (jamais écrasé) ; affiche les lignes `hl.bind` et `hypridle` ; PKGBUILD |
| Écran de connexion, `kgreeter` | [`packaging/greeter/`](../packaging/greeter/) | oui : greetd le lance avant toute session, et il ouvre n'importe quelle session | copies root dans `/usr/local/bin` de `kgreeter` et de `hyprdesk`, qui ne sert que d'outil `greeter setup` (le démon n'est jamais lancé) ; greetd, `/etc/greetd`, PAM, la bascule au prochain démarrage (`--no-enable` la saute) |
| Agent polkit, `hyprdesk-polkit` | [`packaging/polkit/`](../packaging/polkit/) | oui, avec son propre service utilisateur ou une ligne de `hyprland.lua` (sinon le démon le supervise) | le binaire, `hyprdesk-polkit.service`, activé et démarré ; il s'efface quand hyprdesk est installé ; PKGBUILD |
| Moteur de thème, `hyprdesk-theme-engine` | [`packaging/theme-engine/`](../packaging/theme-engine/) | oui : une ligne de commande, sans Lua ni iced | le binaire seul ; PKGBUILD |
| Portail, `hyprdesk-portal` | [`packaging/portal/`](../packaging/portal/) | oui (MLG-462) : il dessine lui-même ses cartes, dialogue de fichiers et Coup d'œil compris, au thème par défaut ; seul Wallpaper demande le bureau | le binaire, son activation D-Bus, `hyprdesk.portal` (sans Wallpaper), les préférences du bureau de la session (`~/.config/xdg-desktop-portal/<bureau>-portals.conf`, seulement s'il manque), puis le portail relancé sans demande en cours ; PKGBUILD |

Le paquet hyprdesk installé, les scripts s'arrêtent : il fournit déjà ces
binaires. `scripts/install.sh` installe tout comme avant, et reprend un
agent polkit seul posé auparavant.

## Dépendances facultatives

Elles viennent d'une seule table,
[`packaging/dependances.tsv`](../packaging/dependances.tsv) : une ligne par
programme, avec la fonction qu'il sert et son paquet sur chaque
distribution.

| Programme | Fonction | Arch | Debian, Ubuntu | Fedora | openSUSE |
| --- | --- | --- | --- | --- | --- |
| `restic` | Sauvegarde | `restic` | `restic` | `restic` | `restic` |
| `tesseract` | Texte en direct (OCR) | `tesseract` | `tesseract-ocr` | `tesseract` | `tesseract-ocr` |
| `soffice` | Coup d'œil des documents Office | `libreoffice-fresh` | `libreoffice-core` | `libreoffice-core` | `libreoffice` |

L'installateur et `update.sh` la lisent et proposent ce qui manque
(`--optional-deps ask|all|none`). Sur Arch, un paquet hors des dépôts
officiels vient avec sa ligne `yay -S` ou `paru -S` quand l'un d'eux est
installé. `hyprdesk doctor` et les listes de dépendances des paquets suivent
la même table. Un programme absent ne coupe que sa propre fonction.
