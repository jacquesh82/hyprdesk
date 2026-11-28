# Performance de HyprFiles

## Mesures reproductibles

- Mesurer le démarrage à chaud et à froid et relever le matériel, le compositeur, la résolution, le facteur d’échelle et le backend GPU.
- Générer un dossier isolé de 100 000 fichiers. Mesurer le scan, le tri et le nombre de widgets rendus en haut et au milieu de la liste et de la grille.
- Relever RSS et PSS dans `/proc/PID/smaps_rollup`. Relever CPU, commutations et nombre de fils au repos et pendant une copie avec `pidstat -p PID 1`.
- Tester les ouvertures successives de dossiers et les annulations sur un volume de test.
- Mesurer les temps d’interaction et de présentation en session Wayland, à l’échelle native et fractionnaire.

Les objectifs sont 300 ms à chaud, une seconde à froid, 100 ms pour la navigation en cache, 150 Mo RSS au repos et 60 images par seconde quand l’affichage bouge. Toute mesure publiée doit distinguer le scan du système de fichiers, le rendu et le coût du compositeur.


## Mesures de développement

Le test release `scan_100k` a énuméré, inspecté et trié 100 000 fichiers vides en 99 ms sur tmpfs avec un Intel Core i5-13600K. La création du jeu de fichiers précède la mesure. La virtualisation est testée à plusieurs offsets et lors d’un retour vers un petit dossier.

```sh
cargo test --release --locked -p hyprdesk-scout scan_100k -- --ignored --nocapture
```

Le rendu fonctionnel a été vérifié en X11 isolé sous Xvfb et avec un client Wayland natif sous Cage. Ces essais utilisent le renderer de secours Tiny-Skia. Ils couvrent les modes, les raccourcis, Coup d’œil, plusieurs fenêtres et l’IPC. Les mesures de latence d’affichage, de mémoire GPU et de scaling par écran restent dans le périmètre des mesures à compléter.
