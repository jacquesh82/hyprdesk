# KTerm

Terminal de hyprdesk : moteur porté de [kitty](https://sw.kovidgoyal.net/kitty/)
(`crates/hyprterm-vt`), application à la manière de gnome-terminal
(`crates/hyprdesk-term`). Il marche seul, sur n'importe quel bureau Wayland, et
suit le thème de hyprdesk quand celui-ci est là. Il fonctionne aussi en
application autonome sous Windows 11 x64.

## Windows 11 x64

Télécharger [hyprterm-windows-x64.exe](https://github.com/jacquesh82/kterm/releases/latest/download/hyprterm-windows-x64.exe)
sur le miroir KTerm, puis ouvrir le fichier. Windows PowerShell s'ouvre
par défaut. Ctrl+Maj+T ajoute un onglet et Ctrl+Maj+Entrée partage le panneau.

```powershell
.\hyprterm-windows-x64.exe -d "$env:USERPROFILE\Documents"
.\hyprterm-windows-x64.exe -e cmd.exe
.\hyprterm-windows-x64.exe -e pwsh.exe
.\hyprterm-windows-x64.exe -e wsl.exe
```

Les deux dernières commandes nécessitent PowerShell 7 et WSL,
respectivement. Chaque lancement externe ouvre sa propre instance.
Le serveur commun (`--tab`) et le glisser-déposer entre fenêtres reposent
sur les intégrations Linux décrites plus bas.

## Linux

```
hyprterm                         une fenêtre, le shell de l'utilisateur
hyprterm -d ~/projet             dans ce dossier
hyprterm -e htop                 ce programme au lieu du shell (--hold : garder la fenêtre)
hyprterm --tab                   un onglet dans la dernière fenêtre
hyprterm -p Serveurs             avec ce profil
hyprterm --preferences           les préférences
hyprterm --standalone            un processus à part
```

## Un serveur pour toutes les fenêtres

Le premier KTerm devient le serveur (`$XDG_RUNTIME_DIR/hyprterm/control.sock`,
dossier privé, pair vérifié). Les lancements suivants lui passent leur ligne de
commande, leur dossier et leur environnement, puis s'arrêtent : la fenêtre
s'ouvre en quelques dizaines de millisecondes, sans recharger les polices.
`--standalone` lance un processus à part.

## Onglets et panneaux

Les onglets tiennent lieu de barre de titre : glisser un onglet le déplace,
le tirer hors de la barre le détache dans une nouvelle fenêtre, clic du milieu
le ferme, clic droit ouvre son menu (déplacer, détacher, envoyer dans une autre
fenêtre). Tiré sur le terminal de sa propre fenêtre, il le partage : l'onglet
affiché juste avant revient à l'écran (sinon son voisin), et près d'un bord
d'un de ses panneaux l'onglet tiré prend cette moitié ; au milieu, il se
détache. Tiré sur une autre fenêtre KTerm, il s'y range : près d'un bord
d'un panneau, il partage ce panneau de ce côté (gauche, droite, haut, bas) avec
tous ses panneaux à lui ; au milieu d'un panneau ou dans la barre, il devient un
onglet. La fenêtre visée montre la place qu'il prendra ; ses programmes
continuent, et la fenêtre qu'il quitte se ferme si elle reste vide. Sous
Wayland la fenêtre d'origine garde le pointeur pendant le glisser : la fenêtre
visée est trouvée par l'IPC de Hyprland, et sans lui l'onglet est détaché.

Dès qu'un onglet a plusieurs panneaux, chacun porte une poignée ⠿ en haut à
droite : tirée, elle emmène ce seul panneau, vers un bord d'un autre panneau
de sa fenêtre ou d'une autre, en onglet (milieu d'un panneau, barre), ou dans
une nouvelle fenêtre hors de KTerm ; relâchée sur lui-même, il reste. Clic droit
sur la poignée : le menu de ce panneau (partager, agrandir, déplacer dans un
onglet ou une autre fenêtre, teinter, fermer).

Un point signale une activité dans un onglet caché ; un point rouge,
une sonnerie. Le vide de la barre déplace la fenêtre, un double clic l'agrandit.

Clic droit dans un terminal, rangée « Teinte de ce terminal » : une pastille de
couleur teinte son fond et marque son onglet, pour reconnaître d'un coup d'œil
un serveur ou un projet ; « × » la retire. Chaque panneau d'un onglet peut avoir
la sienne : le trait de l'onglet montre alors toutes ses couleurs. Le clic droit
sur l'onglet teinte d'un coup tous ses terminaux. Un nouveau panneau prend la
teinte de celui qu'il partage ; elle suit le terminal quand il change d'onglet ou
de fenêtre, et s'en va avec lui, sauf dans une composition enregistrée.

Un onglet se partage en panneaux (à la kitty) : séparations déplaçables à la
souris, liseré d'accent sur le panneau qui a le clavier. Un nouveau panneau
ou un nouvel onglet s'ouvre dans le dossier du panneau courant.

Fermer un terminal où tourne encore un programme lancé depuis le shell (`vim`,
`make`…) demande confirmation : Entrée ferme, Échap annule.

Clic droit dans un terminal (quand le programme ne prend pas la souris) ou
Maj+F10 : copier, coller, ouvrir ou copier un lien, partager, fermer.

## Complétion à la saisie

À l'invite du shell, dès deux lettres tapées, une liste s'ouvre sous le
curseur avec ce qui peut finir le mot : les fichiers et dossiers du dossier
courant (ou du chemin commencé), les commandes du `PATH` en début de ligne,
et les mots déjà affichés dans le terminal — nom de branche, fichier d'un
message d'erreur, identifiant —, les plus récents d'abord.

| Touche | Effet |
|---|---|
| Bas | Entrer dans la liste, proposition suivante |
| Haut | Proposition précédente ; au-dessus de la première, retour à la frappe |
| Entrée, Tab | Valider la proposition choisie |
| Échap | Fermer la liste |
| Ctrl+Espace | Ouvrir la liste à la demande, même sans rien de tapé |

Tant qu'aucune proposition n'est choisie, Entrée, Tab, Haut et Échap vont au
shell comme d'habitude : la liste ne gêne ni la complétion du shell ni son
historique. Un clic sur une proposition la valide aussi.

**Ctrl+clic sur un mot** de l'écran l'insère à l'invite, sans le retaper ni
le copier ; s'il prolonge le mot en cours de frappe, il le finit. Sur un
lien, Ctrl+clic ouvre toujours le lien.

**Ctrl+clic sur un chemin** qui existe, ou sur un lien `file://`, le montre
dans KFiles, même quand un programme a pris la souris (Claude Code en
plein écran, vim). Ctrl+Alt+clic laisse alors le clic au programme.

La liste ne s'offre qu'au shell : pas dans vim, less ou un programme lancé
depuis lui. KTerm ne demande rien au shell et ne lit pas son historique.
L'option se coupe dans **Préférences → Comportement** (Ctrl+clic sur un mot
compris).

## Suggestion de l'historique (texte fantôme)

Pendant que vous tapez une commande, KTerm montre en gris, après le
curseur, la suite la plus probable — comme un éditeur de code. Rien n'est
écrit dans le shell tant que vous n'acceptez pas.

| Touche | Effet |
|---|---|
| `→` ou `Fin` | accepter toute la suite |
| `Ctrl+→` | accepter le mot suivant |
| toute autre touche | continuer à taper : la suite se recalcule |

- La suite vient de vos commandes passées, jamais d'un modèle : l'historique
  de bash, zsh et fish, et celui que KTerm tient lui-même
  (`~/.local/state/hyprterm/history.jsonl`, lisible par vous seul), où chaque
  commande est notée avec son dossier.
- Ordre de préférence : une commande déjà lancée dans le même dossier, puis
  celle qui suit d'habitude la commande précédente, puis la plus récente. Une
  commande que le shell n'a pas trouvée (faute de frappe) n'est plus
  proposée.
- Une commande tapée avec une espace en tête n'est ni notée ni proposée.
- Il faut l'intégration au shell (ci-dessous) : sans elle KTerm ne sait
  pas où commence la ligne de commande, et ne propose rien. Aujourd'hui,
  c'est donc bash ; fish a son propre texte fantôme.
- Quand une suite est proposée, la liste de complétion ne s'ouvre plus
  d'elle-même ; `Ctrl+Espace` l'ouvre toujours.
- L'option se coupe dans **Préférences → Comportement** ; coupée, KTerm ne
  note plus les commandes.

## Intégration au shell

Quand KTerm lance votre shell de connexion et que c'est bash, il y charge
un petit script qui lui fait marquer l'invite, le début de la saisie, la
commande lancée et son code de sortie (OSC 133), et annoncer son dossier
(OSC 7). KTerm sait ainsi exactement ce qui est en cours de saisie.

- Aucun de vos fichiers n'est modifié : le script vit dans
  `$XDG_RUNTIME_DIR/hyprterm/shell-integration/` et arrive par
  l'environnement (`ENV` et `--posix`, méthode de kitty). Vos fichiers de
  démarrage (`/etc/profile`, `~/.bash_profile`, `~/.bashrc`…) sont lus comme
  d'habitude, et une invite recomposée à chaque fois (starship) est gérée.
- Une commande tapée avec une espace en tête, que bash ne garde pas dans son
  historique, n'est pas annoncée à KTerm.
- fish (4 et suivants) émet déjà ces marques : rien n'y est chargé. Les
  autres shells (zsh compris, pour l'instant) et les commandes lancées par
  `-e` ne reçoivent rien.
- L'option se coupe dans **Préférences → Comportement** ; elle vaut pour les
  terminaux ouverts ensuite.

## Raccourcis

Ceux de kitty (`kitty_mod` = Ctrl+Maj) et de gnome-terminal. Quand ils
divergent, kitty l'emporte pour les panneaux et les onglets, gnome-terminal
pour ce que kitty n'a pas. Les chiffres et les crochets se lisent à leur place
sur le clavier : Alt+1 est la touche « & » d'un clavier AZERTY.

| Raccourci | Action | Origine |
|---|---|---|
| Ctrl+Maj+T | Nouvel onglet | les deux |
| Ctrl+Maj+N | Nouvelle fenêtre | les deux |
| Ctrl+Maj+Entrée | Nouveau panneau (côte à côte ou dessous, selon la place) | kitty |
| Ctrl+Maj+W | Fermer le panneau (l'onglet s'il est seul) | kitty |
| Ctrl+Maj+Q | Fermer l'onglet | kitty |
| Ctrl+PgSuiv, Ctrl+Tab, Ctrl+Maj+→ | Onglet suivant | gnome-terminal, kitty |
| Ctrl+PgPréc, Ctrl+Maj+Tab, Ctrl+Maj+← | Onglet précédent | gnome-terminal, kitty |
| Alt+1 … Alt+9 | Onglet 1 à 9 | gnome-terminal |
| Ctrl+Maj+PgSuiv, Ctrl+Maj+. | Déplacer l'onglet à droite | gnome-terminal, kitty |
| Ctrl+Maj+PgPréc, Ctrl+Maj+, | Déplacer l'onglet à gauche | gnome-terminal, kitty |
| Ctrl+Maj+] / Ctrl+Maj+[ | Panneau suivant / précédent | kitty |
| Ctrl+Maj+1 … 9 | Panneau 1 à 9 | kitty |
| Ctrl+Maj+L | Agrandir le panneau à tout l'onglet, ou rétablir | kitty (disposition « stack ») |
| Ctrl+Maj+C / Ctrl+Maj+V | Copier / coller | les deux |
| Maj+Inser, clic du milieu | Coller la sélection primaire | xterm |
| Ctrl+Maj+↑ / ↓ | Défiler d'une ligne | kitty |
| Maj+PgPréc / PgSuiv | Défiler d'une page | les deux |
| Maj+Début / Fin, Ctrl+Maj+Début / Fin | Haut / bas de l'historique | kitty |
| Ctrl++ / Ctrl+- / Ctrl+0 | Texte plus grand, plus petit, normal | gnome-terminal |
| Ctrl+Maj+= / Ctrl+Maj+- / Ctrl+Maj+Retour arrière | Idem | kitty |
| F11, Ctrl+Maj+F11 | Plein écran | gnome-terminal, kitty |
| Ctrl+Maj+F10 | Agrandir la fenêtre | kitty |
| Maj+F10, touche Menu | Menu contextuel | gnome-terminal |
| Ctrl+clic | Ouvrir le lien ; sur un autre mot, l'insérer à l'invite | les deux, KTerm |
| Ctrl+Espace | Ouvrir la liste de complétion | KTerm |
| Ctrl+Maj+P | Palette : toutes les commandes, cherchées par leur nom | KTerm |
| Ctrl+Maj+O | Nouvel onglet avec un profil (Maj+Entrée : dans un panneau) | KTerm |
| Ctrl+, | Préférences | gnome-terminal |
| Ctrl+Maj+F | Rechercher (plugin `search`) | gnome-terminal |
| Ctrl+Maj+G | Sessions GNU Screen (plugin `screen`) | KTerm |
| Ctrl+Maj+K | Remplir un mot de passe (plugin `keyring`) | KTerm |
| Ctrl+Maj+S | Se connecter par SSH (plugin `ssh`) | KTerm |

Tous se changent dans **Préférences → Raccourcis** : cliquer sur une ligne,
taper la combinaison. Une combinaison déjà prise est signalée avant.

## Compositions

Une composition garde l'arrangement d'une fenêtre pour la rouvrir plus tard :
**≡ → Enregistrer la composition…**, un nom, Entrée. Un nom déjà pris est
signalé, et Entrée remplace l'ancienne.

- Elle retient les onglets et leur ordre, les panneaux de chacun avec leur
  place et leurs proportions, le panneau agrandi, celui qui a le clavier et la
  taille de la fenêtre ; pour chaque terminal, son dossier, son profil, sa
  teinte et le programme demandé à son ouverture (`-e`, connexion SSH, session
  GNU Screen…).
- Elle ne retient pas ce qui était affiché, ni une commande tapée dans un
  shell : le shell rouvre dans le même dossier, sans la relancer.
- **≡ → Ouvrir une composition…** : Entrée l'ouvre dans sa fenêtre, Maj+Entrée
  ajoute ses onglets à la fenêtre courante, « × » la supprime (deux clics).
- Un dossier ou un profil qui n'existe plus est signalé ; le terminal s'ouvre
  alors dans votre dossier personnel, ou avec le profil par défaut.
- `hyprterm --layout NOM` la rouvre d'un script, d'un raccourci du bureau ou au
  démarrage ; avec `--tab`, dans la dernière fenêtre.

Les deux commandes n'ont pas de raccourci au départ : **Préférences →
Raccourcis** leur en donne un. Les compositions sont dans
`~/.config/hyprterm/compositions.json`, lisible par vous seul. La place de la
fenêtre à l'écran revient au bureau.

## Préférences et profils

**≡ → Préférences** (Ctrl+,) règle le comportement, les profils, les
raccourcis, les plugins et les mots de passe ; tout s'applique aussitôt aux
fenêtres ouvertes. Sous hyprdesk, **Réglages → Terminal** montre l'essentiel.

Un profil réunit police, taille, couleurs, curseur, historique, programme et
dossier de départ. Ce qu'il ne dit pas vient du profil « Par défaut ». Les
profils se choisissent par Ctrl+Maj+O, le menu ≡, ou `hyprterm -p NOM`.

En ligne de commande :

```sh
hyprterm config list                          # réglages et valeurs
hyprterm config set completion false
hyprterm config add-profile Serveurs
hyprterm config set profile.Serveurs.size 13
hyprterm config unset completion              # revient à la valeur de départ
```

Deux fichiers dans `~/.config/hyprterm/`, qui rendent chacun une table Lua :
`settings.lua`, écrit par les préférences, et `hyprterm.lua`, le vôtre, que
KTerm ne modifie jamais. Quand les deux disent la même chose,
`settings.lua` l'emporte ; « revenir à la valeur de départ » rend la main au
vôtre. Une valeur fausse est signalée, jamais bloquante.

```lua
-- ~/.config/hyprterm/hyprterm.lua
return {
    default_profile = "default",
    shortcuts = { new_tab = { "ctrl+shift+t", "ctrl+t" } },
    plugins = { ["notify-done"] = { after = 30 } },
    profiles = {
        default = { size = 12, cursor = "beam" },
        Serveurs = { command = { "ssh", "web1" }, background = "#1d1020" },
    },
}
```

## Plugins

Recherche, alerte de fin de commande, SSH, GNU Screen, conteneurs et trousseau
sont des plugins, allumés au départ. Les vôtres s'écrivent en Lua :
[PLUGINS.md](PLUGINS.md).

### GNU Screen

Ctrl+Maj+G liste les sessions : Entrée en reprend une dans un onglet,
Maj+Entrée dans un panneau, et la dernière ligne en ouvre une nouvelle. Une
session déjà attachée ailleurs est partagée ; l'option « Détacher la session
des autres terminaux » du plugin la prend pour soi.

### Mots de passe

Quand un programme demande un mot de passe (`sudo`, `ssh`…), Ctrl+Maj+K en
remplit un du trousseau de la session (GNOME Keyring, KWallet, KeePassXC…).
Hors d'une telle demande, KTerm refuse : le mot de passe s'afficherait. Ils
se rangent et se retirent dans **Préférences → Mots de passe**.

## Images et texte agrandi

KTerm affiche les images du protocole graphique de kitty, animations
comprises (`kitten icat`, `yazi`, `timg`…), et le texte de taille variable
(OSC 66).

## Commande à distance

`hyprterm @` pilote les terminaux ouverts depuis un script :

```sh
hyprterm @ ls                                   # fenêtres, onglets, panneaux (JSON)
n=$(hyprterm @ split --right --cwd ~/projet)    # rend le numéro du terminal
hyprterm @ send-text --pane "$n" --enter 'make test'
hyprterm @ get-text --pane "$n" --lines 50
```

Elle est refusée au départ, parce qu'elle permet de lire et de taper dans vos
terminaux. **Préférences → Comportement** la permet, avec ou sans mot de passe
(`HYPRTERM_PASSWORD`, ou `--password-file`). `hyprterm @ --help` liste les
commandes.
