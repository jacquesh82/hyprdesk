# Architecture de HyprFiles

Le workspace Hyprdesk accueille le paquet autonome `hyprdesk-scout`. Son interface utilise Iced 0.14 avec WGPU et les fenêtres natives de winit. Le binaire reste utilisable sans démon Hyprdesk. `hyprfiles` est son alias à l’installation.

## Décisions techniques

- ADR 01 — Un paquet Cargo et des modules séparés pour le modèle, le système de fichiers, les opérations, la configuration, les aperçus et l’interface. Le verrou Cargo et les correctifs du renderer restent partagés avec Hyprdesk.
- ADR 02 — `iced::daemon` gère les fenêtres ordinaires et Coup d’œil. Les onglets conservent leurs chemins, sélections et modèles de vue. Les demandes asynchrones portent les identifiants de leurs destinataires et de leurs révisions.
- ADR 03 — Les listes, la grille et les colonnes utilisent la hauteur logique du contenu avec des entretoises. Iced dispose les widgets de la fenêtre visible et d’une marge bornée. La mesure de la zone visible et les événements de défilement alimentent ce calcul.
- ADR 04 — La crate existante `hyprdesk-theme-client` fournit la palette Hyprdesk. Le rôle Fichiers et le catalogue Desktop Entry fournissent les points d’intégration avec le lanceur et les résultats de recherche.
- ADR 05 — Iced expose la réception de fichiers via les événements de fenêtre du backend. La disponibilité réelle de ces événements sous Wayland et l’émission d’un glisser-déposer doivent être validées avec un client externe. Le data device de `layershellev` pilote les surfaces du bureau et ne s’applique pas aux fenêtres winit.

## Acceptation

- Le binaire autonome ouvre les dossiers réels et conserve le contexte de chaque onglet.
- Les quatre modes rendent la sélection et Coup d’œil partage l’aperçu de la galerie.
- Les opérations préservent les fichiers existants et exposent leurs erreurs. Les tests couvrent les conflits, les noms non UTF-8 et les liens.
- Les grandes vues sont virtualisées, les tâches périmées sont ignorées et aucune horloge périodique d’interface ne tourne au repos.
- Le lanceur peut découvrir le fichier Desktop Entry et la préférence du gestionnaire système reste modifiable par l’utilisateur.

Références [Iced 0.14](https://docs.rs/iced/0.14.0/iced/) et [client de thème Hyprdesk](../THEME-CLIENT.md).

- ADR 06 — Les recherches directes parcourent le dossier demandé, sans franchir les volumes ni suivre les liens de répertoires. Limites de profondeur, de nombre d’entrées et de résultats. L’analyse de contenu demande explicitement un filtre `content:`.
- ADR 07 — Le socket Unix privé accepte des requêtes versionnées contenant les octets des chemins. « Afficher dans le dossier » (FileManager1) est servi par un processus sans fenêtre, `hyprdesk-scout --show-in-folder serve`, que le bus lance à la demande et qui s’arrête après 30 s ; son fichier de service est posé dans le dossier de l’utilisateur (`--show-in-folder on`), par hyprdesk quand HyprFiles est le gestionnaire choisi. [Interface Freedesktop](https://wiki.freedesktop.org/Specifications/file-manager-interface/)
- ADR 08 — Les métadonnées de tags utilisent des identifiants stables. La base SQLite sert de repli par chemin et identité de fichier. Les renommages et déplacements pilotés par le moteur mettent à jour les données de repli.
