# Plugins de HyprTerm

Un plugin est un fichier Lua qui rend une table. Ceux livrés avec HyprTerm
(`crates/hyprterm-plugin/plugins/`) passent par la même API que les vôtres :
ils servent d'exemples.

## Plugins livrés

| Plugin | Ce qu'il fait | Raccourci |
|---|---|---|
| `search` | cherche un texte ou une expression régulière dans l'historique | Ctrl+Maj+F |
| `notify-done` | prévient quand une commande longue finit dans un terminal que vous ne regardez pas | — |
| `links` | Ctrl+clic copie un identifiant de commit, une adresse IP, une couleur | — |
| `keyring` | remplit un mot de passe du trousseau quand un programme en demande un | Ctrl+Maj+K |
| `ssh` | ouvre une connexion vers un hôte de `~/.ssh/config` | Ctrl+Maj+S |
| `screen` | reprend une session GNU Screen, ou en ouvre une | Ctrl+Maj+G |
| `containers` | ouvre un shell dans un conteneur en marche | — |

Tous s'allument, se coupent et se règlent dans **Préférences → Plugins** ou par
`hyprterm plugin enable|disable <id>`.

## Écrire un plugin

`~/.config/hyprterm/plugins/bonjour.lua` (ou `bonjour/init.lua`) :

```lua
return {
    api = 1,
    name = "Bonjour",
    permissions = { "send_text" },
    options = { nom = "toi" },
    actions = {
        {
            id = "dire",
            label = "Dire bonjour",
            key = "ctrl+alt+b",
            run = function(o, ctx)
                ht.send_text("echo bonjour " .. o.nom, ctx.pane)
            end,
        },
    },
}
```

Il apparaît dans **Préférences → Plugins**, coupé. L'allumer montre ses
permissions ; s'il en demande une de plus ensuite, il est coupé jusqu'à votre
accord. Une fois allumé, son action est dans la palette (Ctrl+Maj+P), son
raccourci dans **Préférences → Raccourcis**, son option dans sa page.

Les plugins sont cherchés dans `~/.config/hyprterm/plugins`, puis
`~/.local/share/hyprterm/plugins`, puis `/usr/share/hyprterm/plugins`. Un
fichier du même nom qu'un plugin livré le remplace.

### Ce qu'un plugin peut rendre

| Champ | Rôle |
|---|---|
| `name`, `description`, `api` | son nom, ce qu'il fait, version de l'API (1) |
| `permissions` | ce qu'il demande (ci-dessous) |
| `options`, `labels` | réglages (booléen, nombre, texte) et leur nom affiché |
| `actions` | commandes : palette, raccourcis |
| `hints` | motifs (expressions régulières) : Ctrl+clic et menu contextuel |
| `menu(o, ctx)` | lignes ajoutées au menu contextuel |
| `profiles(o)` | entrées ajoutées au sélecteur de profils |
| `status(o, ctx)` | court texte et état de l'onglet |
| `on_command_end`, `on_cwd`, `on_title`, `on_bell`, `on_password` | événements |

Le premier argument des fonctions est la table des options. `ctx` porte
`pane`, `focused` et, avec `read_screen`, `cwd`, `title` et `selection`.

### Permissions

| Permission | Donne |
|---|---|
| `read_screen` | le texte du terminal, la sélection, le dossier, les commandes |
| `send_text` | taper dans un terminal |
| `exec` | lancer des programmes sur votre machine |
| `secrets` | faire remplir un mot de passe du trousseau ; le plugin ne le voit jamais |

Sans permission, une fonction échoue avec un message qui dit laquelle manque.

### API `ht`

`hyprterm.meta.lua`, que HyprTerm pose dans `~/.config/hyprterm/plugins`,
décrit chaque fonction pour l'éditeur (LuaLS) :
`ht.new_tab`, `ht.new_window`, `ht.split`, `ht.focus`, `ht.send_text`,
`ht.notify`, `ht.clipboard`, `ht.search`, `ht.pick_profile`,
`ht.fill_secret`, `ht.open_url`, `ht.screen_text`, `ht.theme`, `ht.option`,
`ht.exec`, `ht.spawn`.

### Limites

Chaque plugin tourne dans son fil, avec son propre Lua sans accès aux
fichiers, 32 Mio de mémoire et un temps borné par appel : un plugin bloqué ne
fige pas le terminal. `ht.exec` attend 5 secondes par défaut, 30 au plus.
