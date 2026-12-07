# hyprdesk-store — Spécification produit, UX/UI et architecture technique

> **Nom public :** HyprStore  
> **Nom technique :** `hyprdesk-store`  
> **Projet parent :** Hyprdesk  
> **Nature :** centre logiciel universel pour Linux, natif, open source, écrit en Rust  
> **Statut :** spécification de conception — version 1.0, 5 décembre 2026  
> **Public :** développeurs, designers et agents de développement IA

---

## 1. Vision et positionnement

HyprStore est le centre logiciel de Hyprdesk. Il doit permettre de découvrir, installer, mettre à jour, lancer et désinstaller des logiciels Linux sans avoir à connaître les commandes propres à chaque distribution. Il présente une vision centrée sur les applications plutôt que sur les paquets techniques, tout en conservant une vue avancée pour les administrateurs et développeurs.

HyprStore n'est pas une nouvelle distribution, un nouveau format de paquet, un dépôt central obligatoire ou un remplacement des gestionnaires existants. C'est une couche d'orchestration et de présentation qui délègue les opérations aux gestionnaires natifs et universels disponibles sur la machine. Aucune conversion automatique entre formats n'est effectuée.

La promesse utilisateur est simple : **une application, plusieurs sources, une interface cohérente, un choix explicite et sécurisé.**

### 1.1 Objectifs

- Offrir une expérience moderne comparable à un magasin d'applications de bureau, sans enfermer l'utilisateur dans un écosystème propriétaire.
- Fonctionner en priorité sous Arch Linux / Hyprland et s'étendre progressivement à Debian, Ubuntu, Fedora, openSUSE, Alpine et Void.
- Supporter les installations natives, Flatpak, AppImage et, selon maturité, Snap, Nix, Guix, AUR et les outils de développement.
- Réunir les variantes d'une même application sans masquer leur provenance, leurs versions, leur confinement ou leurs différences de permissions.
- Rester léger, réactif, accessible, utilisable hors ligne pour les données locales déjà disponibles.
- Ne pas introduire de service cloud indispensable, de compte obligatoire, de télémétrie par défaut ou de dépôt propriétaire imposé.
- Préserver l'intégrité de l'OS et respecter les mécanismes de sécurité et de verrouillage des gestionnaires sous-jacents.

### 1.2 Non-objectifs

- Résoudre conjointement les dépendances de plusieurs gestionnaires de paquets : chacun conserve son propre solveur et son propre périmètre.
- Promettre une transaction atomique globale, un rollback universel ou une sandbox inexistante.
- Installer des paquets Debian sur Arch ou des RPM sur Debian sans environnement explicitement isolé.
- Remplacer un terminal, un gestionnaire de versions de langages ou un gestionnaire d'images de conteneurs complet.
- Héberger ou republier des logiciels tiers sans autorisation.
- Déduire qu'un paquet est sûr simplement parce qu'il est signé, populaire ou open source.

### 1.3 Principes de produit

1. Local-first : catalogue en cache, inventaire et historique locaux.
2. Native-first pour l'intégration système ; choix de source configurable pour les applications.
3. Un privilège minimal : interface non root, élévation strictement limitée aux opérations système.
4. Transparence : origine, mainteneur, signature, permissions, dépendances et impacts visibles.
5. Dégradation élégante : l'absence d'un backend n'empêche pas les autres de fonctionner.
6. Pas d'installation silencieuse ni de modification implicite des dépôts ou clés de confiance.
7. Les fonctions inconnues sont indiquées comme telles, jamais simulées.

## 2. Utilisateurs et parcours

| Profil | Attente | Mode privilégié |
|---|---|---|
| Utilisateur de bureau | Trouver un logiciel, l'installer et le lancer | Applications |
| Power user | Comparer les sources, contrôler versions et permissions | Applications + détails avancés |
| Développeur | Installer des outils CLI et environnements isolés | Outils développeurs |
| Administrateur | Auditer l'inventaire, les impacts et mises à jour | Paquets + historique |
| Mainteneur Hyprdesk | Tester des backends et diagnostiquer les intégrations | Diagnostics |

### 2.1 Parcours de référence

- **Installer VLC :** rechercher VLC → ouvrir sa fiche → comparer dépôt natif et Flatpak → choisir la source → voir le plan → autoriser si nécessaire → suivre l'installation → lancer.
- **Mettre à jour Arch :** ouvrir Mises à jour → consulter la mise à niveau système complète → visualiser les changements → confirmer → suivre la transaction Pacman. Ne jamais encourager une mise à niveau partielle.
- **Installer un AppImage :** importer un fichier ou choisir une source approuvée → vérifier l'origine et l'intégrité disponible → confirmer les risques → intégrer au menu → lancer en tant qu'utilisateur.
- **Installer un paquet AUR :** consulter PKGBUILD et fichiers associés → approuver une révision précise → construire sans privilège root → présenter le paquet généré → autoriser son installation native.
- **Désinstaller :** sélectionner l'installation exacte (source et périmètre) → afficher dépendances et données conservées → confirmer → exécuter → vérifier l'état réel.

## 3. Périmètre fonctionnel

### 3.1 Catalogue et découverte

- Accueil avec recherche, catégories, nouveautés issues des métadonnées disponibles, applications installées récemment et sélections locales éditoriales identifiées comme telles.
- Recherche par nom, identifiant AppStream, nom du paquet, alias, résumé, catégorie, source et mainteneur lorsqu'il est connu.
- Filtres : catégorie, backend, source officielle/communautaire, installé, architecture compatible, licence connue, périmètre, niveau de confinement connu.
- Tri par pertinence, nom, version au sein d'une même source, date de mise à jour si disponible ; aucun classement de popularité inventé.
- Pagination ou virtualisation ; résultats partiels utilisables pendant l'indexation.
- Les bibliothèques et paquets système sont masqués dans le mode Applications mais accessibles dans le mode avancé.

### 3.2 Fiche d'application

Chaque fiche représente une application logique et contient :

| Zone | Contenu |
|---|---|
| En-tête | Icône, nom, résumé, éditeur si vérifié/disponible, état installé |
| Actions | Installer, ouvrir, mettre à jour, désinstaller selon état et capacités |
| Source | Sélecteur de variante, dépôt, backend, architecture, branche, périmètre |
| Présentation | Description, captures d'écran, catégories, licence, site officiel |
| Informations | Version candidate, version installée, taille téléchargement/disque si connue |
| Sécurité | Provenance, vérification cryptographique, permissions, confinement, avertissements |
| Technique | Identifiant du paquet, dépendances, conflits, liste de fichiers si supportée |
| Historique | Changements de versions et notes de publication si disponibles |

Pour une application installée depuis plusieurs sources, toutes les installations sont représentées séparément. Le bouton Ouvrir utilise le lanceur de l'installation choisie, sans interpréter une commande provenant d'une métadonnée distante comme une commande shell.

### 3.3 Bibliothèque

- Inventaire des applications installées, paquets explicitement installés et paquets techniques en mode expert.
- Identification du backend d'origine, de la version, de la portée utilisateur/système/profil et du dépôt si connu.
- Filtres : installé, mise à jour disponible, source non disponible, installation externe, orphelin si le backend fournit cette information.
- L'inventaire est rafraîchi depuis les gestionnaires réels ; SQLite n'est jamais la source de vérité de l'installation.
- Export JSON et CSV de l'inventaire, sans secrets ni informations d'authentification.
- Ne pas supprimer automatiquement les dépendances orphelines : présenter un plan séparé.

### 3.4 Mises à jour

- Vue unifiée présentant les mises à jour par backend, par périmètre et par type : application, runtime, paquet système, firmware si extension future.
- Séparer mises à jour de sécurité déclarées par une source autorisée et mises à jour ordinaires ; état inconnu si absence de données.
- Afficher le dernier rafraîchissement, les éventuels échecs de collecte, les tailles estimées et l'impact sur les services lorsque le backend le signale.
- Les opérations « Tout mettre à jour » produisent plusieurs transactions indépendantes ; succès et échecs sont suivis individuellement.
- Pas de mise à jour automatique en MVP. Les notifications passives et vérifications périodiques peuvent être activées ultérieurement.
- Le redémarrage de l'OS, de la session ou d'un service n'est jamais effectué sans consentement explicite.

### 3.5 Sources et dépôts

- Lister les sources configurées et leur statut : activée, désactivée, indisponible, authentification requise, erreur de confiance.
- Lire les dépôts existants via des APIs dédiées lorsque possible.
- Ajouter ou modifier une source uniquement via une action explicite et un backend capable de le faire correctement.
- Prévisualiser URL, identité et empreinte de clé lorsqu'elles sont disponibles ; distinguer clé approuvée et simplement présentée.
- Ne jamais ajouter automatiquement Flathub, AUR, Snap Store ou une source tierce sans consentement.
- Les modifications des dépôts système restent hors MVP ; l'utilisateur est dirigé vers le mécanisme officiel lorsque nécessaire.

### 3.6 Centre des opérations

Une file d'opérations accessible en permanence regroupe : préparation, autorisation, téléchargement, installation, vérification, résultat et diagnostic. L'utilisateur peut naviguer dans le catalogue pendant une opération. Les transactions sont sérialisées au minimum par gestionnaire et domaine de verrouillage (ex. base dpkg partagée), sans court-circuiter les verrous natifs.

Chaque opération expose : horodatage, action, cible exacte, backend, progression lorsqu'elle est fiable, phase courante, possibilité d'annulation et résultat. Les erreurs sont traduites en messages actionnables, accompagnés d'un détail technique expurgé.

## 4. UX/UI — direction artistique et ergonomie

### 4.1 Intention visuelle

HyprStore doit s'intégrer au bureau Hyprdesk : interface native, calme, précise, moderne, fluide. La cohérence avec le thème actif de Hyprdesk prime sur une reproduction littérale d'un magasin commercial. Pas d'effet de transparence imposé, pas de décor excessif, pas de webview.

- Design inspiré des centres logiciels modernes et de la sobriété des interfaces de bureau contemporaines.
- Mode sombre et clair, thème système par défaut, accent repris de Hyprdesk si l'intégration est disponible.
- Fond légèrement différencié entre navigation, contenu et surfaces interactives.
- Icônes conformes à la spécification FreeDesktop, avec fallback intégré pour les applications dépourvues d'icône.
- Transitions courtes (120–200 ms indicatifs), respect de la préférence de réduction des animations.
- Captures d'écran et icônes réelles ; aucun visuel trompeur représentant une autre application.

### 4.2 Tokens de design (fallback proposé)

Les valeurs sont des valeurs initiales et non une exigence de branding définitive. Si Hyprdesk fournit des tokens partagés, ceux-ci doivent les remplacer.

| Token | Clair | Sombre |
|---|---|---|
| background | `#F5F6F8` | `#111318` |
| surface | `#FFFFFF` | `#191C23` |
| surface-raised | `#EEF0F4` | `#222631` |
| text-primary | `#171B25` | `#F1F3F8` |
| text-secondary | `#505966` | `#ABB3C2` |
| border | `#DCE0E7` | `#343A46` |
| accent | `#245DC8` | `#8BB5FF` |
| success | `#176B45` | `#77D4A3` |
| warning | `#92510B` | `#FFC477` |
| danger | `#B42333` | `#FF8794` |

Échelle : espacements 4/8/12/16/24/32/48 px logiques ; angles 8/12/16 px ; corps 14–15 px ; titres de page 26–30 px ; titre de carte 16 px ; métadonnées 12–13 px. Les contrastes sont vérifiés en test, y compris pour les textes posés sur la couleur d'accent. Police : système, fallback sans-serif lisible ; respecter le facteur d'échelle du bureau.

### 4.3 Structure de fenêtre

```text
┌──────────────────────────────────────────────────────────────────────────┐
│ HyprStore       [ Rechercher applications et paquets…       Ctrl+K ]  ⚙ │
├─────────────────┬────────────────────────────────────────────────────────┤
│ DÉCOUVRIR       │ Découvrir                                              │
│  Accueil        │ Trouvez le logiciel adapté à votre environnement.      │
│  Applications   │                                                        │
│  Catégories     │ [ Toutes ] [ Développement ] [ Multimédia ] [...]      │
│                 │                                                        │
│ MA BIBLIOTHÈQUE │  ┌─────────────────┐ ┌─────────────────┐               │
│  Installées     │  │ Icône  VLC      │ │ Icône  Inkscape │               │
│  Mises à jour 3 │  │ Multimédia      │ │ Création        │               │
│  Opérations     │  │ Natif · Flatpak │ │ Natif · Flatpak │               │
│                 │  │ [Installer]     │ │ [Ouvrir]        │               │
│ AVANCÉ          │  └─────────────────┘ └─────────────────┘               │
│  Paquets        │                                                        │
│  Sources        │                                                        │
│  Paramètres     │                                                        │
├─────────────────┴────────────────────────────────────────────────────────┤
│ Arch Linux · x86_64    Catalogue actualisé     ↑ 1 opération en cours    │
└──────────────────────────────────────────────────────────────────────────┘
```

Dimensions proposées : fenêtre confortable à 1200×800 px logiques, navigation latérale 220–248 px, largeur minimale testée 760 px. Sous 900 px, réduire la navigation à des icônes accessibles ou un tiroir. Sous 760 px, ne pas promettre un usage mobile ; privilégier défilement et actions accessibles. Support Wayland/Hyprland en priorité, X11 selon la prise en charge du toolkit. Ne pas imposer de décoration client incompatible avec les règles de fenêtre Hyprland.

### 4.4 Écrans détaillés

#### Accueil

- Barre de recherche globale toujours disponible ; raccourci `Ctrl+K`.
- Bandeau discret uniquement lorsqu'un problème réel nécessite une action (catalogue obsolète, backend absent, réseau indisponible).
- Grille de cartes : icône 48 px, nom, résumé sur deux lignes maximum, sources disponibles, action adaptée à l'état.
- Rubriques : découvrir, catégories, récemment installées, mises à jour disponibles. Les sections sans données sont omises.
- Aucun carrousel publicitaire ou classement financé.

#### Résultats de recherche

Vue grille pour les applications ; vue tableau pour les paquets. Afficher un compteur, des filtres réinitialisables et l'état de chaque source pendant la recherche. Un résultat provenant d'une source indisponible mais mise en cache doit être marqué comme potentiellement obsolète.

#### Détail et sélection de source

```text
[Retour]             VLC media player                       [Installer]
                     Lecteur multimédia libre

 Source : [ Dépôt Arch officiel ▾ ]         Portée : système
 ┌───────────────────────────────────────────────────────────────────┐
 │ Natif / Arch     version A     intégration système   recommandé* │
 │ Flatpak          version B     sandbox / permissions visibles     │
 │ AppImage         version C     autonome / non confiné par défaut  │
 └───────────────────────────────────────────────────────────────────┘
 * Motif : préférence locale et source configurée compatible.

 [Présentation] [Sécurité & permissions] [Informations techniques]
 [Capture 1] [Capture 2]                     Version / Licence / Taille
 Description                                 Éditeur / Dépôt / Signature
```

Les versions A/B/C sont des exemples de présentation, pas des versions réelles. Toute recommandation est expliquée et modifiable. Ne pas comparer lexicalement les versions de deux écosystèmes différents.

#### Prévisualisation d'installation

Fenêtre modale ou panneau latéral présentant : application et source, version cible, téléchargements, espace disque estimé, paquets ajoutés/supprimés/modifiés, changements sensibles, portée et élévation nécessaire. Les inconnues sont visibles. Si un backend ne peut fournir un plan suffisamment fiable, afficher cette limitation ; refuser les transactions système destructrices non prévisualisables.

Actions : Annuler, Continuer. Une modification du plan après confirmation impose une nouvelle confirmation avant exécution.

#### Mises à jour

Tableau groupé par backend avec lignes développables, versions actuelles/candidates, statut de sécurité déclaré, taille et détails. Sur Arch, proposer une transaction système cohérente plutôt qu'une sélection arbitraire de paquets. Un résumé global ne masque pas les erreurs d'une source.

#### Sources et paramètres

Navigation secondaire : Général, Apparence, Sources, Préférences d'installation, Réseau, Notifications, Confidentialité, Avancé, À propos. Une page Diagnostics expose les capacités détectées, versions des backends, erreurs récentes, état des caches et export expurgé.

### 4.5 États UI obligatoires

| État | Comportement |
|---|---|
| Premier lancement | Détection progressive ; proposer des sources optionnelles, sans activation automatique |
| Chargement | Squelettes légers, interface navigable |
| Hors ligne | Catalogue en cache, date de fraîcheur et actions indisponibles explicitées |
| Aucun résultat | Proposer de modifier la recherche ou les filtres |
| Backend absent | Expliquer son absence et les capacités alternatives |
| Autorisation refusée | Aucune installation déclarée réussie ; possibilité de réessayer |
| Gestionnaire occupé | Afficher attente ou conflit ; ne jamais supprimer son verrou |
| Transaction partielle | Résultat par backend et procédure de récupération adaptée |
| Annulation | Distinguer annulation avant modification et interruption en cours |
| Échec de signature | Blocage par défaut ; pas de contournement dans l'interface |

### 4.6 Accessibilité et internationalisation

- Navigation clavier complète, focus visible, ordre logique et accès à toutes les actions.
- `Ctrl+K` recherche, `Esc` ferme une modale si autorisé, `Ctrl+R` rafraîchit les données, `Alt+Left` revient à la page précédente.
- Statuts exprimés en texte, pas seulement par couleur ; labels accessibles pour les icônes.
- Cible WCAG 2.2 AA pour les contrastes et interactions pertinents ; tester l'accessibilité réellement exposée par Iced et la plateforme, sans promettre une conformité non démontrée.
- Anglais et français dès le MVP, fichiers de traduction séparés, pluriels et formats locaux, pas de texte métier codé en dur.

## 5. Architecture logicielle

### 5.1 Choix techniques proposés

| Domaine | Choix |
|---|---|
| Langage | Rust stable, édition 2024 si compatible avec la MSRV retenue |
| Interface | Iced, rendu natif, architecture Elm (Message / update / view) |
| Async | Tokio ou intégration runtime supportée par la version d'Iced retenue |
| IPC Linux | D-Bus via zbus ; API versionnée |
| Persistance | SQLite via rusqlite ou sqlx, migrations versionnées |
| Métadonnées | AppStream XML/YAML, Desktop Entry, métadonnées natives et Flatpak |
| HTTP | reqwest avec TLS, limites et délais explicites |
| Sérialisation | serde / serde_json |
| Logs | tracing, journald selon le composant |
| Erreurs | thiserror ; erreurs structurées dans le domaine |
| Internationalisation | Fluent ou solution équivalente testée |
| Tests | cargo test, fixtures, mocks, intégration en VM jetable |

Ne pas figer des versions de dépendances non validées. Le dépôt doit conserver Cargo.lock, documenter sa MSRV et contrôler les licences et vulnérabilités des dépendances.

### 5.2 Découpage logique

```mermaid
flowchart TD
  UI[hyprdesk-store GUI / Iced] --> CORE[Core orchestration]
  CORE --> CAT[Catalogue et résolution d'identités]
  CORE --> PLAN[Planificateur et transactions]
  CORE --> REG[Registry des backends]
  CAT --> DB[(SQLite / cache local)]
  CAT --> META[AppStream / Desktop Entry]
  REG --> N[Pacman / APT / DNF / Zypper / APK / XBPS]
  REG --> F[Flatpak / AppImage / Snap]
  REG --> X[Nix / Guix / AUR / extensions]
  PLAN --> N
  PLAN --> F
  PLAN --> X
  N --> PRIV[PackageKit / mécanisme privilégié dédié]
  PRIV --> AUTH[Polkit / gestionnaires natifs]
  UI --> INTEG[Hyprdesk / XDG / notifications]
```

- GUI : état de présentation, navigation, dialogues, thèmes ; aucune logique de résolution native.
- Core : règles métier, identité, préférences, politiques, planification et événements.
- Registry : découverte et capacités des adaptateurs ; sélection d'un seul chemin d'exécution par gestionnaire natif et opération.
- Catalogue : collecte, normalisation, cache, index de recherche, déduplication prudente.
- Exécuteur : contrôle de concurrence, processus, erreurs, événements et vérification après transaction.
- Backend : traduction de requêtes typées vers l'API ou le gestionnaire réel.
- Service privilégié : optionnel, minimal, indépendant de la GUI, uniquement si les mécanismes existants ne suffisent pas.

### 5.3 Workspace Rust

```text
hyprdesk-store/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── LICENSES/
├── crates/
│   ├── store-app/              # binaire hyprdesk-store, UI Iced
│   ├── store-core/             # entités, use cases, politiques
│   ├── store-catalog/          # AppStream, identité, recherche
│   ├── store-backend-api/      # contrats, capacités, événements
│   ├── store-backend-pacman/
│   ├── store-backend-packagekit/
│   ├── store-backend-flatpak/
│   ├── store-backend-appimage/
│   ├── store-backend-apt/      # phases suivantes
│   ├── store-backend-dnf/
│   ├── store-backend-zypper/
│   ├── store-backend-apk/
│   ├── store-backend-xbps/
│   ├── store-backend-nix/
│   ├── store-backend-aur/
│   ├── store-storage/
│   ├── store-platform/         # XDG, desktop entries, intégration Hyprdesk
│   ├── store-helper/           # optionnel : service privilégié minimal
│   └── store-cli/              # optionnel : diagnostic / automation locale
├── assets/
├── locales/{en,fr}/
├── packaging/{arch,deb,rpm}/
├── tests/{fixtures,integration,e2e}/
└── docs/{architecture,security,adr,backend-guide}/
```

Les crates prévues après MVP ne doivent pas être créées comme des stubs trompeurs présentés comme opérationnels. Les fonctionnalités non compilées ou non qualifiées restent désactivées.

## 6. Backends et compatibilité

### 6.1 Matrice de livraison

| Backend | Périmètre | Intégration privilégiée | Priorité |
|---|---|---|---|
| Pacman / ALPM | Système Arch | libalpm et mécanisme natif contrôlé ; PackageKit si qualifié | P0 |
| Flatpak | Utilisateur / système | libflatpak ou CLI structurée, helper Flatpak | P0 |
| AppImage | Utilisateur | gestion locale de fichiers et Desktop Entry | P0 |
| PackageKit | Natif, selon distribution | D-Bus, capacités du backend actif | P1 |
| APT / dpkg | Debian / Ubuntu | PackageKit qualifié ou adaptateur APT spécifique | P1 |
| DNF / RPM | Fedora / RHEL compatibles | API/daemon disponible ou adaptateur versionné | P1 |
| Zypper / RPM | openSUSE / SUSE | API/CLI qualifiée ou PackageKit | P1 |
| APK | Alpine et dérivées | apk-tools, adaptateur selon version | P1 |
| XBPS | Void Linux | outils XBPS | P1 |
| Nix | Profil utilisateur | nix profile et mécanismes de version natifs | P2 |
| Snap | Système / utilisateur selon snapd | API REST snapd locale | P2 |
| AUR | Construction locale + ALPM | RPC AUR, makepkg non-root, installation native | P2 |
| Guix | Profil utilisateur | guix package / APIs disponibles | P3 |
| Homebrew | Préfixe utilisateur | brew | P3 |
| Conda / Pixi / Cargo / uv | Environnements de développement | adaptateurs spécialisés | P3 |
| OCI / Distrobox | Environnements isolés | Podman/Docker, Distrobox | P3 séparé |
| Portage, EOPKG, Slackware, etc. | Distributions spécifiques | contributions qualifiées | P3 |
| bootc, rpm-ostree, OSTree | Systèmes immuables | opérations image/système dédiées | P3 séparé |

P0 = MVP Arch ; P1 = extension multi-distribution ; P2 = fonctionnalités avancées ; P3 = extension optionnelle. Une priorité n'est pas une affirmation de support déjà réalisé.

### 6.2 Détection et choix de backend

1. Lire `/etc/os-release` et utiliser `ID` / `ID_LIKE` comme indices, pas comme preuve de compatibilité.
2. Détecter l'architecture et les exécutables ou services effectivement disponibles.
3. Identifier les versions, protocoles et capacités ; tester une opération non destructive.
4. Déterminer le type de système (mutable/immuable), les scopes et les contraintes de permission.
5. Choisir un adaptateur natif qualifié ; PackageKit est une possibilité, pas une garantie universelle.
6. Activer les backends universels disponibles ; détecter les sources déjà configurées.
7. Publier un diagnostic explicite. Ne pas installer un gestionnaire de paquets de manière implicite.

### 6.3 Particularités par famille

**Pacman/ALPM.** Utiliser les métadonnées et le solveur natif ; préserver les clés, hooks et fichiers de configuration. Ne jamais déclencher un simple rafraîchissement des bases suivi d'une installation isolée qui provoquerait une mise à niveau partielle. Les mises à niveau complètes et leurs impacts doivent être clairement affichés. Respecter les transactions externes et le verrou de base.

**APT/dpkg.** Respecter la distinction entre téléchargement, dépaquetage et configuration. Ne pas tuer un dpkg actif ni supprimer son verrou. Prévoir un état « configuration requise » si une transaction nécessite une interaction non gérée. Ne pas lancer automatiquement des commandes de réparation sans plan et validation.

**DNF/Zypper/APK/XBPS.** Utiliser les mécanismes de résolution et de comparaison des versions propres à chaque système. Les options de transaction, d'annulation, de simulation et de rollback doivent être testées par version. RPM seul n'est pas un solveur de dépendances universel.

**PackageKit.** Utiliser les capacités et rôles réellement annoncés par le backend D-Bus. Suivre la transaction native, ses signaux et son résultat ; ne pas lancer en parallèle une transaction directe sur la même base. Gérer explicitement les cas où simulation ou informations détaillées ne sont pas disponibles.

**Flatpak.** Identifiant complet incluant type, nom, architecture et branche ; distinguer les installations système, utilisateur et installations nommées. Afficher les remotes, runtimes et permissions effectives lorsqu'elles sont accessibles. Une sandbox Flatpak n'est pas une garantie d'absence d'accès sensible. Le nettoyage des runtimes inutilisés est une opération distincte.

**AppImage.** Pas de catalogue universel garanti. Sources autorisées, fichiers importés ou manifestes approuvés. Télécharger sans exécuter, vérifier checksum/signature selon la provenance, utiliser une destination contrôlée, créer un lanceur local, puis laisser l'utilisateur lancer explicitement le binaire. Mise à jour uniquement via un mécanisme identifié et fiable ; sinon afficher « mise à jour non gérée ». L'absence de sandbox par défaut est clairement signalée.

**AUR.** Dépôt communautaire de recettes, non équivalent aux dépôts binaires officiels. Présenter PKGBUILD, .SRCINFO, fichiers d'installation et révision Git ; télécharger et construire sous un compte non privilégié, idéalement dans un environnement de build isolé. L'analyse statique et la revue sont une aide, pas une preuve de sécurité. Pas de build ou installation AUR automatique en arrière-plan.

**Nix/Guix.** Gérer explicitement le profil choisi et son état. Ne pas assimiler isolation de build à isolation d'exécution. Rollback de profil uniquement lorsqu'il est disponible et sans prétendre restaurer les données applicatives.

**Snap.** Utiliser snapd et afficher les modes de confinement connus, canaux et révisions. Les snaps classiques peuvent disposer d'un accès étendu. Ne pas modifier le calendrier des mises à jour snapd sans demande explicite.

## 7. Modèle de données et contrat backend

### 7.1 Entités

| Entité | Rôle et champs principaux |
|---|---|
| AppIdentity | ID interne stable, AppStream IDs, aliases, liens de rapprochement et provenance |
| AppMetadata | Nom, résumé, description, catégories, icône, captures, licence, URLs, locale, origine |
| PackageRef | Backend, source ID, identifiant natif opaque, architecture, branche éventuelle, scope |
| PackageCandidate | PackageRef, version opaque, tailles optionnelles, disponibilité, état de confiance |
| InstalledInstance | Référence, version, profil/installation, état réel, identifiant du lanceur |
| Source | Type, identité, URI publique expurgée, état, politique de confiance |
| Capabilities | Recherche, inventaire, planification, installation, annulation, rollback, permissions, etc. |
| TransactionPlan | ID, action, cible, modifications, estimation, avertissements, empreinte de fraîcheur |
| Operation | ID, plan, état, événements, résultat, dates, erreur structurée |
| TrustAssessment | Origine, preuve d'intégrité, signature, confiance du dépôt, confinement, inconnues |

Une application peut contenir plusieurs PackageRef, et une PackageRef peut produire plusieurs composants AppStream. Les versions sont des chaînes opaques ; le backend seul détermine leur ordre selon son propre écosystème.

### 7.2 Contrat Rust indicatif

```rust
// Pseudo-code de conception : les types auxiliaires et détails async
// seront définis dans store-backend-api. Pas une API déjà implémentée.
#[async_trait::async_trait]
pub trait PackageBackend: Send + Sync {
    fn id(&self) -> BackendId;
    async fn probe(&self) -> Result<BackendStatus, BackendError>;
    async fn capabilities(&self) -> Result<Capabilities, BackendError>;
    async fn refresh(&self, ctx: &OperationContext) -> Result<RefreshReport, BackendError>;
    async fn search(&self, query: &SearchQuery) -> Result<Vec<PackageCandidate>, BackendError>;
    async fn details(&self, target: &PackageRef) -> Result<PackageDetails, BackendError>;
    async fn installed(&self) -> Result<Vec<InstalledInstance>, BackendError>;
    async fn updates(&self) -> Result<Vec<UpdateCandidate>, BackendError>;
    async fn plan(&self, request: &OperationRequest) -> Result<TransactionPlan, BackendError>;
    async fn execute(&self, plan: &ApprovedPlan, ctx: &OperationContext)
        -> Result<TransactionResult, BackendError>;
}
```

Les capacités optionnelles (gestion de dépôts, rollback, réglage des permissions, lancement, annulation native) sont représentées par des interfaces spécialisées ou des capacités explicites. Une opération non supportée renvoie `UnsupportedCapability` et n'est pas présentée comme disponible.

`OperationContext` transporte identifiant de corrélation, canal d'événements et demande d'annulation coopérative. `ApprovedPlan` représente un consentement local lié à une action, une cible, un scope, une empreinte et une durée de validité ; le helper ne doit jamais considérer ce type comme une preuve d'autorisation Polkit suffisante.

### 7.3 Exemple d'identité JSON

```json
{
  "app_id": "org.videolan.VLC",
  "display_name": "VLC media player",
  "variants": [
    {
      "backend": "pacman",
      "source_id": "arch:extra",
      "native_id": "vlc",
      "scope": "system",
      "arch": "x86_64"
    },
    {
      "backend": "flatpak",
      "source_id": "user:flathub",
      "native_id": "app/org.videolan.VLC/x86_64/stable",
      "scope": "user",
      "arch": "x86_64"
    }
  ]
}
```

Exemple illustratif : le nom exact du dépôt et les variantes disponibles doivent provenir du catalogue local réel.

### 7.4 Déduplication

- Rapprochement fort par AppStream ID et références de composants explicitement déclarées, avec contrôle de provenance.
- Rapprochement secondaire par desktop ID ou mapping upstream vérifiable.
- Une similarité de nom ou d'icône n'est jamais suffisante pour fusionner deux logiciels.
- Les cas ambigus restent distincts ; les rapprochements manuels sont traçables et réversibles.
- Les forks, éditions propriétaires/libres et versions aux fonctions différentes ne sont pas fusionnés silencieusement.

### 7.5 Politique de sélection de source

Filtrer d'abord sur disponibilité, architecture, compatibilité OS et politiques de confiance. Appliquer ensuite le choix explicite utilisateur, la préférence mémorisée pour cette application, puis la préférence globale. Par défaut : source native officielle compatible, Flatpak configuré, puis autres sources autorisées. Cette hiérarchie est configurable et ne constitue pas un classement universel de sécurité.

Afficher le motif de sélection. Ne pas basculer silencieusement vers un autre backend si l'installation échoue. Une migration entre formats (ex. natif vers Flatpak) est une nouvelle installation distincte ; pas de migration automatique des données ni de suppression de l'ancienne source.

## 8. Transactions, exécution et résilience

### 8.1 Cycle de vie

```mermaid
stateDiagram-v2
  [*] --> Requested
  Requested --> Planning
  Planning --> AwaitingConfirmation
  Planning --> Failed
  AwaitingConfirmation --> Cancelled
  AwaitingConfirmation --> Authorizing
  Authorizing --> Queued
  Authorizing --> Failed
  Authorizing --> Cancelled
  Queued --> Revalidating
  Queued --> Cancelled
  Revalidating --> AwaitingConfirmation: plan modifié
  Revalidating --> Running: plan inchangé
  Revalidating --> Failed
  Running --> Verifying
  Running --> RecoveryRequired
  Running --> Failed
  Running --> Cancelled: si annulation sûre confirmée
  Verifying --> Succeeded
  Verifying --> RecoveryRequired
  Verifying --> Failed
  Succeeded --> [*]
  Cancelled --> [*]
  Failed --> [*]
  RecoveryRequired --> [*]
```

Une opération utilisateur peut correspondre à un ensemble d'opérations enfants. Pour « tout mettre à jour », l'état parent peut être `PartiallySucceeded` lorsque certaines opérations réussissent et d'autres échouent. Un résultat inconnu après perte de communication est `OutcomeUnknown` jusqu'à réconciliation avec l'état du backend.

### 8.2 Invariants

- La résolution s'effectue dans le gestionnaire natif ; le plan HyprStore décrit les effets observés, il n'invente pas de solution.
- Revalider la fraîcheur du plan sous le contrôle du backend avant mutation. Lorsque l'API permet de préparer et conserver une transaction native, utiliser cette transaction ; sinon documenter les limites de prévisualisation.
- Ne pas poursuivre si le gestionnaire réel est occupé, si la cible a changé, si le dépôt a disparu ou si une vérification d'intégrité échoue.
- L'annulation est coopérative et dépend de la phase. Ne pas envoyer de signal brutal au processus d'installation système pour répondre à une action UI.
- Le résultat de la commande n'est pas seul suffisant : relire l'inventaire natif et signaler toute divergence.
- L'historique enregistre le plan approuvé, les phases, les effets constatés et les erreurs, sans stocker les secrets.
- Si la GUI se ferme pendant une transaction native, le service concerné ou un superviseur doit en conserver la responsabilité et permettre la réconciliation lors du prochain lancement ; ne pas promettre la reprise d'un processus qui ne peut être repris.

### 8.3 Progression et erreurs

Les événements sont typés : `PhaseChanged`, `Progress`, `PackageChanged`, `Warning`, `AuthorizationRequired`, `UserInputRequired`, `Completed`. Progression indéterminée si le backend ne fournit pas de valeur fiable. Un pourcentage ne doit jamais passer à 100 % avant confirmation de la fin de transaction.

| Code métier | Comportement |
|---|---|
| `BackendUnavailable` | Désactiver les actions concernées ; proposer diagnostics |
| `UnsupportedCapability` | Masquer ou désactiver la fonction avec explication |
| `Busy` | Afficher conflit, attendre si sûr ou réessayer manuellement |
| `NetworkUnavailable` | Afficher état hors ligne ; ne pas répéter indéfiniment |
| `AuthenticationDenied` | Stopper l'opération, aucune élévation de contournement |
| `SignatureInvalid` | Bloquer la transaction ou le fichier |
| `PlanChanged` | Replanifier et demander une nouvelle confirmation |
| `DependencyConflict` | Afficher le conflit retourné par le solveur |
| `InsufficientSpace` | Afficher espace nécessaire/connu, ne rien supprimer automatiquement |
| `RecoveryRequired` | Présenter les actions officielles adaptées au backend |
| `OutcomeUnknown` | Réconcilier avant toute nouvelle mutation conflictuelle |

## 9. Sécurité et modèle de confiance

### 9.1 Frontières de confiance

| Acteur / donnée | Niveau de confiance |
|---|---|
| GUI et configuration utilisateur | Non privilégiées, potentiellement modifiables |
| Métadonnées de catalogue, images, descriptions | Non fiables ; contenu à parser et afficher passivement |
| Dépôt configuré | Confiance conditionnelle, selon politique et preuves disponibles |
| Gestionnaire natif | Autorité sur son état, ses transactions et sa politique de signatures |
| Helper système | Surface privilégiée minimale, requêtes strictement validées |
| Fichiers AppImage / recettes AUR | Code tiers potentiellement hostile |

Les menaces prioritaires sont : injection de commandes, élévation de privilèges, confusion de paquets, substitution de sources, dépendances malveillantes, contournement des vérifications de signature, attaques par liens symboliques, épuisement de ressources, métadonnées malformées et incohérences de transaction.

### 9.2 Privilèges et IPC

- La GUI, le catalogue, les téléchargements utilisateur et le build AUR ne fonctionnent jamais en root.
- Privilégier les services existants (PackageKit, Flatpak, snapd) et leurs autorisations natives.
- Si un helper propre est indispensable, l'installer comme composant système détenu par root, activé par D-Bus et soumis à Polkit. Les identités appelantes proviennent du bus, jamais d'un UID fourni par le client.
- Exposer uniquement des actions métier fermées et versionnées (`prepare`, `execute`, `status`, `cancel` si supportée). Aucun endpoint `exec`, aucun chemin de binaire ou argument libre fourni par la GUI.
- Valider identifiants, architecture, scopes, source, plan, fraîcheur et autorisation dans le composant de confiance. La base SQLite de la GUI ne constitue pas une source fiable pour une action privilégiée.
- Séparer autorisations d'installation, désinstallation, mise à niveau et modification de dépôts. Ne pas accorder une autorisation globale permanente.
- Utiliser des chemins d'exécutables contrôlés et des arguments séparés avec `Command` ou APIs équivalentes ; environnement minimal contrôlé. Pas de `sh -c` avec données utilisateur, pas de mot de passe sudo stocké ou transmis dans les logs.
- Ne pas créer de processus root avec un `PATH`, des plugins, des chemins de configuration ou des variables de chargement hérités sans contrôle de l'utilisateur.

### 9.3 Chaîne d'approvisionnement

- Respecter les vérifications cryptographiques natives ; ne pas désactiver les signatures, TLS ou contrôles de dépôts.
- Présenter séparément : type de source, éditeur revendiqué/vérifié, signature du paquet ou de métadonnées, checksum, confiance configurée et mode de confinement. Une signature de dépôt ne prouve pas l'absence de vulnérabilité.
- Ne jamais traiter le checksum téléchargé avec un fichier depuis la même source comme une authentification indépendante de l'éditeur.
- Pour les fichiers importés, les empreintes peuvent servir à identifier le contenu ; une provenance non vérifiée reste non vérifiée. Avertissement explicite avant exécution d'un binaire tiers ; aucun lancement automatique.
- AUR : revue d'une révision précise, build non-root et isolé si possible, validation du paquet produit avant installation. Aucun contrôle statique ne garantit la sécurité d'une recette arbitraire.
- Respecter les licences et mentions de redistribution ; ne pas attribuer automatiquement un badge open source si la licence est absente ou ambiguë.

### 9.4 Traitement des entrées non fiables

- Pas de scripts, JavaScript ou HTML actif dans les descriptions ; rendre un sous-ensemble de markup assaini.
- Limiter tailles, profondeur XML, décompression, dimensions et nombre d'images ; interdire les entités XML externes et les accès fichiers arbitraires.
- Vérifier les URLs, protocoles et redirections ; aucun accès réseau à une destination locale sensible par simple instruction de métadonnée.
- Pour les fichiers gérés, utiliser des chemins canonisés, créations atomiques, permissions restrictives et protections contre les symlinks et traversées de répertoires ; éviter les écritures privilégiées depuis des chemins modifiables par l'utilisateur.
- Une action d'ouverture de lien utilise le navigateur par défaut, pas un shell. Un Desktop Entry est traité conformément à sa spécification, pas exécuté comme script arbitraire.

### 9.5 Confidentialité

Aucune télémétrie par défaut. Les recherches sont locales autant que possible ; lorsqu'une source distante reçoit une requête, sa politique est expliquée. Aucun envoi de l'inventaire installé à un service central. Les URLs contenant tokens, identifiants d'authentification, chemins personnels et autres secrets sont expurgés avant export de logs. Si une authentification à un dépôt privé est ajoutée, utiliser un mécanisme système de stockage des secrets ou le mécanisme officiel du backend, pas une colonne SQLite en clair.

## 10. Persistance locale et intégration au bureau

### 10.1 Répertoires XDG

| Type | Emplacement par défaut |
|---|---|
| Configuration | `$XDG_CONFIG_HOME/hyprdesk-store/config.toml` |
| Données persistantes | `$XDG_DATA_HOME/hyprdesk-store/` |
| Cache catalogue et médias | `$XDG_CACHE_HOME/hyprdesk-store/` |
| Historique et état | `$XDG_STATE_HOME/hyprdesk-store/` |
| IPC temporaire si nécessaire | `$XDG_RUNTIME_DIR/hyprdesk-store/` |
| AppImages gérées | `$XDG_DATA_HOME/hyprdesk-store/appimages/` |
| Lanceurs utilisateur | `$XDG_DATA_HOME/applications/` |

Respecter les valeurs XDG réelles et leurs fallbacks standards. Préfixer les lanceurs générés par HyprStore et ne pas écraser ceux d'un autre gestionnaire. Écrire uniquement dans les espaces gérés ; ne jamais supprimer les données utilisateur d'une application par défaut.

### 10.2 Stockage

SQLite stocke les tables `sources`, `apps`, `app_aliases`, `variants`, `installed_snapshots`, `update_snapshots`, `operations`, `operation_events`, `metadata_cache`. Les snapshots sont horodatés. Les écritures sont transactionnelles, les migrations testées, les index utiles documentés. FTS5 si disponible et adapté aux langues prises en charge ; une stratégie alternative est prévue si la compilation ne le fournit pas.

Le cache est reconstructible. Configuration et historique sont séparés du cache afin qu'une purge n'efface pas les préférences et l'audit. Une base corrompue est isolée puis reconstruite ; aucune mutation système n'est déclenchée pour réparer le cache.

### 10.3 Configuration proposée

```toml
[ui]
theme = "system"
locale = "auto"
reduce_motion = "system"

[catalog]
refresh_on_launch = true
cache_max_age_hours = 24

[preferences]
preferred_sources = ["native-official", "flatpak", "appimage"]
default_scope = "ask"
show_technical_packages = false

[security]
allow_community_builds = false
allow_unverified_downloads = false

[updates]
automatic_install = false
notify = false

[privacy]
telemetry = false
```

Ces paramètres sont des exemples de conception. Les politiques système plus strictes priment sur les réglages utilisateur ; `allow_unverified_downloads` ne doit jamais désactiver les contrôles cryptographiques obligatoires d'un gestionnaire natif.

### 10.4 Hyprdesk et standards Linux

- Nom de binaire : `hyprdesk-store`. Nom visible : HyprStore. Identifiant Desktop Entry proposé : `today.mindlog.hyprdesk.Store` (à valider avec le namespace du projet parent).
- Intégration dans le lanceur Hyprdesk, avec icône du thème et catégorie System/PackageManager selon spécification.
- Prise en charge de l'ouverture d'une fiche par `hyprdesk-store --search <query>` et `--app <appstream-id>` ; ces commandes ouvrent une vue, elles n'installent rien.
- Notifications via `org.freedesktop.Notifications` lorsque disponible ; pas de notification intrusive ni de démarrage automatique non consenti.
- Thème et préférences Hyprdesk via interface documentée si elle existe ; conserver un fonctionnement autonome lorsque Hyprdesk est absent.
- Support de `appstream://` éventuel après validation du mécanisme d'association de protocoles ; aucune URL ne déclenche une installation sans confirmation.
- L'application s'appuie sur les fichiers Desktop Entry, Icon Theme et XDG Base Directory ; aucune dépendance obligatoire à GNOME ou KDE.

## 11. Performances, robustesse et qualité

### 11.1 Cibles mesurables (proposées, à valider)

| Indicateur | Cible sur machine de référence |
|---|---|
| Premier affichage interactif, cache chaud | ≤ 1,5 s |
| Recherche locale, p95 | ≤ 200 ms sur 100 000 variantes indexées |
| Réactivité de l'UI | aucune attente réseau ou transaction sur le thread UI |
| Mémoire au repos | ≤ 180 Mio RSS pour la GUI, hors backends externes |
| Fluidité | viser 60 images/s sur matériel de référence, sans animations inutiles |
| Cache des images | plafond configurable, 256 Mio par défaut proposé |
| Rafraîchissement | tâches bornées, annulation et timeout adaptés au backend |

Protocole proposé : machine Linux x86_64, 4 cœurs, 8 Gio de RAM, SSD, rendu matériel, environnement Wayland ; relever versions système et toolkit. Les cibles ne sont pas des mesures obtenues. Prévoir benchmarks avec cache froid, accès réseau dégradé et grand catalogue. Virtualiser les listes, charger les médias à la demande et limiter la concurrence. La configuration ne doit pas limiter arbitrairement une transaction native déjà engagée ; distinguer timeout de collecte et supervision des opérations système.

### 11.2 Tests

- Unitaires : identité, mapping, tri, politique de sources, parsing, états de transaction et permissions.
- Tests de contrat : chaque backend doit valider ses capacités annoncées, types d'erreur, absence de mutation pendant les opérations de lecture et conformité du résultat.
- Intégration en VM jetable : Arch, Ubuntu/Debian, Fedora, openSUSE, Alpine, Void selon phase ; ne jamais exécuter les tests destructifs sur le poste développeur par défaut.
- E2E : installation, lancement, mises à jour, désinstallation, dépôt absent, source inconnue, annulation, erreur réseau, verrou externe, échec de signature, disque plein, redémarrage de l'UI pendant opération.
- Sécurité : fuzzing des parseurs, entrées malformées, injection d'arguments, traversée de chemins, courses sur fichiers, contrôles Polkit et refus d'actions hors contrat.
- UI : contrastes, clavier, échelles 100/125/150/200 %, petites fenêtres, traduction, mode sombre/clair, images absentes et RTL ultérieur.
- CI : `cargo fmt --check`, `cargo clippy`, tests, analyse des dépendances et licences, build reproductible dans la mesure du possible, SBOM des artefacts publiés.

## 12. Packaging de HyprStore lui-même

- Première livraison : package natif Arch contenant le binaire, Desktop Entry, icônes, traductions, métadonnées AppStream et éventuel composant Polkit/D-Bus séparé.
- Ensuite : paquets DEB et RPM qualifiés par distribution ; AppImage ou Flatpak éventuellement pour le front-end uniquement, si l'accès au gestionnaire hôte est réellement supporté et sécurisé. Un logiciel isolé ne doit pas obtenir un accès général à l'hôte simplement pour contourner sa sandbox.
- Dépendances natives optionnelles détectées dynamiquement lorsque possible ; afficher les composants absents au lieu de les installer silencieusement.
- Les mises à jour du store lui-même passent par le mécanisme d'installation existant. Pas d'auto-updater privilégié parallèle.
- Artefacts signés, empreintes publiées, changelog, instructions de migration/désinstallation et inventaire des fichiers déployés.
- Licence du projet à décider explicitement par le propriétaire ; aucune licence n'est imposée par cette spécification.

## 13. Feuille de route

| Phase | Livrables | Conditions de sortie |
|---|---|---|
| P0.1 | Workspace Rust, UI Iced, catalogue fixture et navigation | UI utilisable, tests unitaires, aucune fausse opération réelle |
| P0.2 | Lecture Arch/Pacman, AppStream, inventaire et recherche | Concordance avec le gestionnaire réel sur VM Arch |
| P0.3 | Transactions Arch avec autorisation et prévisualisation | Installation/désinstallation/mise à niveau complète testées et sécurisées |
| P0.4 | Flatpak utilisateur/système, sources configurées, permissions | Transactions, mises à jour, périmètres et erreurs testés |
| P0.5 | Import AppImage, intégration bureau, historique et diagnostics | Import sans exécution automatique, suppression sûre, provenance affichée |
| P0.6 | Intégration Hyprdesk, packaging et QA | Première release MVP publiable |
| P1 | PackageKit et autres distributions natives | Matrice de qualification publique par backend/OS/version |
| P2 | AUR, Nix, Snap et contrôles avancés | Modèle de confiance spécifique validé avant activation |
| P3 | Guix, outils développeurs, autres distributions, systèmes immuables | Modules indépendants, contributions et tests dédiés |

Le mode avancé reste subordonné aux fonctions réellement supportées. Prioriser un MVP fiable sur trois backends plutôt que quinze adaptateurs fragiles.

## 14. Critères d'acceptation du MVP

- [ ] Le lancement ne nécessite pas root et ne modifie aucun dépôt ni configuration système.
- [ ] La GUI détecte Arch Linux, les gestionnaires disponibles et les capacités réelles.
- [ ] Le catalogue affiche applications natives et Flatpak configurés, en distinguant leurs origines.
- [ ] La recherche locale, les filtres, la fiche, le choix de source et les états hors ligne fonctionnent.
- [ ] L'inventaire reflète les versions réellement installées, y compris les installations faites hors HyprStore.
- [ ] Une application disponible en deux formats présente deux variantes et deux périmètres distincts.
- [ ] Une installation native est autorisée via un mécanisme sûr, prévisualisée autant que le backend le permet, puis vérifiée après exécution.
- [ ] Les opérations Arch n'introduisent pas de mise à niveau partielle.
- [ ] Une transaction système concurrente est respectée et aucun verrou natif n'est supprimé.
- [ ] Une erreur de signature ou un refus d'autorisation bloque l'opération.
- [ ] Les opérations Flatpak respectent remote, branche, architecture, périmètre et permissions disponibles.
- [ ] Un AppImage importé n'est jamais exécuté automatiquement ; son lanceur et ses fichiers gérés peuvent être retirés proprement.
- [ ] Une désinstallation ne supprime pas automatiquement les données personnelles ou les dépendances non approuvées.
- [ ] Le centre des opérations affiche les succès, échecs et états inconnus sans fausse progression.
- [ ] Après une fermeture imprévue, l'inventaire et les opérations incertaines sont réconciliés.
- [ ] Les préférences, l'historique, les caches et les exports respectent XDG et la confidentialité.
- [ ] La GUI fonctionne en français/anglais, en clair/sombre et au clavier.
- [ ] Les tests de sécurité et E2E de la phase P0 passent en VM jetable.
- [ ] Les backends non livrés ne sont jamais présentés comme opérationnels.
- [ ] Le paquet Arch est installable et désinstallable via le gestionnaire natif, avec documentation utilisateur et développeur.

## 15. Consignes de réalisation pour un agent de développement IA

Utiliser ce document comme cahier des charges. Commencer par inspecter le dépôt Hyprdesk réellement disponible, ses conventions, son thème, ses licences et ses interfaces. Ne pas supposer qu'une API d'intégration existe. Documenter les écarts et prendre des décisions techniques réversibles sous forme d'ADR.

Réaliser les phases dans l'ordre, avec un incrément compilable et testable à chaque étape. Construire d'abord l'UI et les contrats avec des fixtures clairement identifiées ; connecter ensuite un backend réel en lecture seule ; ajouter les mutations uniquement après validation du plan et du modèle de privilèges. Maintenir une matrice de capacités par backend et une documentation de chaque limitation.

Ne jamais simuler un succès d'installation, inventer une version, une signature ou une permission, utiliser une commande shell construite depuis une chaîne non fiable, ni désactiver la sécurité du gestionnaire natif pour faire passer un test. Toute fonctionnalité non implémentée doit être explicitement indisponible. Les tests destructifs sont exécutés uniquement dans des environnements jetables avec un consentement et un périmètre explicites.

**Definition of Done :** code compilable, formaté, testé, documenté, avec état UI réel, contrôles de sécurité pertinents, diagnostic exploitable, aucune régression des parcours existants et livraison native vérifiée. Les tâches restantes sont consignées dans le dépôt, pas cachées derrière une interface fictive.

## 16. Décisions et hypothèses ouvertes

| Sujet | Proposition retenue dans ce document | À confirmer |
|---|---|---|
| Nom | HyprStore / `hyprdesk-store` | Identifiant et identité visuelle finale |
| Interface | Rust + Iced | Version, compatibilité avec les composants Hyprdesk |
| MVP | Arch + Flatpak + AppImage | Priorité d'un support Debian/Fedora dès v1 |
| Abstraction native | PackageKit si qualifié ; adaptateurs spécialisés sinon | Stratégie exacte d'élévation Arch et API ALPM |
| Catalogue | Local-first, AppStream, sources configurées | Politique de catalogues AppImage approuvés |
| AUR | Optionnel, désactivé par défaut | Exigences de revue et environnement de build |
| Licence | Non décidée | Licence du code et des ressources |
| Thème | Tokens Hyprdesk si disponibles, fallback proposé | Contrat d'intégration au thème parent |
| Sécurité | Polkit/services natifs, pas de GUI root | Revue de sécurité du helper et des IPC |
| Données | SQLite local | Besoin éventuel de synchronisation multi-postes, hors MVP |

Il s'agit d'une conception proposée, pas d'un audit du dépôt existant ni d'une garantie que toutes les intégrations sont déjà disponibles. Les versions, APIs, capacités et comportements effectifs des distributions doivent être qualifiés avant publication.

## 17. Références techniques

Documentation officielle à consulter pendant l'implémentation (les cinq premières familles de références ont notamment été utilisées pour cadrer les contrats d'intégration) :

- AppStream — https://www.freedesktop.org/software/appstream/docs/
- PackageKit, API D-Bus et transactions — https://packagekit.freedesktop.org/doc/
- Flatpak — https://docs.flatpak.org/en/latest/
- libflatpak — https://docs.flatpak.org/en/latest/libflatpak-api-reference.html
- Arch Linux, Pacman et AUR — https://wiki.archlinux.org/title/Pacman ; https://wiki.archlinux.org/title/Arch_User_Repository ; https://man.archlinux.org/man/alpm.7.en
- XDG Base Directory — https://specifications.freedesktop.org/basedir-spec/latest/
- Desktop Entry — https://specifications.freedesktop.org/desktop-entry-spec/latest/
- Icon Theme — https://specifications.freedesktop.org/icon-theme-spec/latest/
- Polkit — https://www.freedesktop.org/software/polkit/docs/latest/
- AppImage — https://docs.appimage.org/
- Nix — https://nix.dev/manual/nix/
- Iced — https://iced.rs/
- Rust — https://doc.rust-lang.org/
- APT — https://manpages.debian.org/apt
- DNF — https://dnf.readthedocs.io/
- Snap — https://snapcraft.io/docs
- WCAG 2.2 — https://www.w3.org/TR/WCAG22/

---

**HyprStore — One desktop. Every package ecosystem. Your choice.**
