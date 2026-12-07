# HyprTerm

Terminal de hyprdesk : moteur porté de [kitty](https://sw.kovidgoyal.net/kitty/)
(`crates/hyprterm-vt`), application à la manière de gnome-terminal
(`crates/hyprdesk-term`). Il marche seul, sur n'importe quel bureau Wayland, et
suit le thème de hyprdesk quand celui-ci est là. Il fonctionne aussi en
application autonome sous Windows 11 x64.

## Windows 11 x64

Télécharger [hyprterm-windows-x64.exe](https://github.com/jacquesh82/hyprterm/releases/latest/download/hyprterm-windows-x64.exe)
sur le miroir HyprTerm, puis ouvrir le fichier. Windows PowerShell s'ouvre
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
hyprterm --standalone            un processus à part
```

## Un serveur pour toutes les fenêtres

Le premier HyprTerm devient le serveur (`$XDG_RUNTIME_DIR/hyprterm/control.sock`,
dossier privé, pair vérifié). Les lancements suivants lui passent leur ligne de
commande, leur dossier et leur environnement, puis s'arrêtent : la fenêtre
s'ouvre en quelques dizaines de millisecondes, sans recharger les polices.
`--standalone` lance un processus à part.

## Onglets et panneaux

Les onglets tiennent lieu de barre de titre : glisser un onglet le déplace,
le tirer hors de la barre le détache dans une nouvelle fenêtre, clic du milieu
le ferme, clic droit ouvre son menu (déplacer, détacher, envoyer dans une autre
fenêtre). Tiré sur une autre fenêtre HyprTerm, il s'y range : près d'un bord
d'un panneau, il partage ce panneau de ce côté (gauche, droite, haut, bas) avec
tous ses panneaux à lui ; au milieu d'un panneau ou dans la barre, il devient un
onglet. La fenêtre visée montre la place qu'il prendra ; ses programmes
continuent, et la fenêtre qu'il quitte se ferme si elle reste vide. Sous
Wayland la fenêtre d'origine garde le pointeur pendant le glisser : la fenêtre
visée est trouvée par l'IPC de Hyprland, et sans lui l'onglet est détaché.

Dès qu'un onglet a plusieurs panneaux, chacun porte une poignée ⠿ en haut à
droite : tirée, elle emmène ce seul panneau, vers un bord d'un autre panneau
de sa fenêtre ou d'une autre, en onglet (milieu d'un panneau, barre), ou dans
une nouvelle fenêtre hors de HyprTerm ; relâchée sur lui-même, il reste. Un point signale une activité dans un onglet caché ; un point rouge,
une sonnerie. Le vide de la barre déplace la fenêtre, un double clic l'agrandit.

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

La liste ne s'offre qu'au shell : pas dans vim, less ou un programme lancé
depuis lui. HyprTerm ne demande rien au shell et ne lit pas son historique.
L'option se coupe dans le menu ≡ → « Complétion à la saisie » (Ctrl+clic sur
un mot compris) ; le choix est retenu dans
`~/.local/state/hyprterm/options.json`.

## Suggestion de l'historique (texte fantôme)

Pendant que vous tapez une commande, HyprTerm montre en gris, après le
curseur, la suite la plus probable — comme un éditeur de code. Rien n'est
écrit dans le shell tant que vous n'acceptez pas.

| Touche | Effet |
|---|---|
| `→` ou `Fin` | accepter toute la suite |
| `Ctrl+→` | accepter le mot suivant |
| toute autre touche | continuer à taper : la suite se recalcule |

- La suite vient de vos commandes passées, jamais d'un modèle : l'historique
  de bash, zsh et fish, et celui que HyprTerm tient lui-même
  (`~/.local/state/hyprterm/history.jsonl`, lisible par vous seul), où chaque
  commande est notée avec son dossier.
- Ordre de préférence : une commande déjà lancée dans le même dossier, puis
  celle qui suit d'habitude la commande précédente, puis la plus récente. Une
  commande que le shell n'a pas trouvée (faute de frappe) n'est plus
  proposée.
- Une commande tapée avec une espace en tête n'est ni notée ni proposée.
- Il faut l'intégration au shell (ci-dessous) : sans elle HyprTerm ne sait
  pas où commence la ligne de commande, et ne propose rien. Aujourd'hui,
  c'est donc bash ; fish a son propre texte fantôme.
- Quand une suite est proposée, la liste de complétion ne s'ouvre plus
  d'elle-même ; `Ctrl+Espace` l'ouvre toujours.
- L'option se coupe dans le menu ≡ → « Suggestion de l'historique » ; coupée,
  HyprTerm ne note plus les commandes.

## Intégration au shell

Quand HyprTerm lance votre shell de connexion et que c'est bash, il y charge
un petit script qui lui fait marquer l'invite, le début de la saisie, la
commande lancée et son code de sortie (OSC 133), et annoncer son dossier
(OSC 7). HyprTerm sait ainsi exactement ce qui est en cours de saisie.

- Aucun de vos fichiers n'est modifié : le script vit dans
  `$XDG_RUNTIME_DIR/hyprterm/shell-integration/` et arrive par
  l'environnement (`ENV` et `--posix`, méthode de kitty). Vos fichiers de
  démarrage (`/etc/profile`, `~/.bash_profile`, `~/.bashrc`…) sont lus comme
  d'habitude, et une invite recomposée à chaque fois (starship) est gérée.
- Une commande tapée avec une espace en tête, que bash ne garde pas dans son
  historique, n'est pas annoncée à HyprTerm.
- fish (4 et suivants) émet déjà ces marques : rien n'y est chargé. Les
  autres shells (zsh compris, pour l'instant) et les commandes lancées par
  `-e` ne reçoivent rien.
- L'option se coupe dans le menu ≡ → « Intégration au shell » ; elle vaut
  pour les terminaux ouverts ensuite.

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
| Ctrl+clic | Ouvrir le lien ; sur un autre mot, l'insérer à l'invite | les deux, HyprTerm |
| Ctrl+Espace | Ouvrir la liste de complétion | HyprTerm |

Les profils (MLG-453) les rendront réglables.
