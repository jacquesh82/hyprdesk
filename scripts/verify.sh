#!/usr/bin/env bash
# Boucle de vérification reproductible, sans démarrer le démon de la session.
set -euo pipefail
cd "$(dirname "$0")/.."
# Aucun essai ne s'adresse au compositeur de la session, ni à sa base.
unset HYPRLAND_INSTANCE_SIGNATURE KINESIS_SOCKET
cargo fmt --all -- --check
# Scripts d'installation (MLG-442) : syntaxe, puis shellcheck comme la CI.
# La table des dépendances et la liste des binaires sont comparées aux
# paquets, à doctor et au workspace par cargo test (src/doctor.rs,
# src/companion.rs).
# Les composants autonomes (MLG-461) : packaging/<composant>/, et leur
# essai à sec après la compilation (scripts/verifier-composants.sh).
for f in scripts/*.sh packaging/*.sh packaging/*/*.sh packaging/*/PKGBUILD; do
    bash -n "$f"
done
if command -v shellcheck >/dev/null; then
    shellcheck scripts/*.sh packaging/*.sh packaging/*/*.sh
fi
bash scripts/verifier-demarrage.sh
bash scripts/verifier-connexion.sh
bash scripts/verifier-compositeur.sh
bash scripts/verifier-mise-a-jour.sh
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace
bash scripts/verifier-composants.sh target/debug
if command -v dbus-run-session >/dev/null && [[ "${HYPRDESK_SKIP_DBUS:-0}" != "1" ]]; then
    # Le programme de test compilé plus haut, lancé tel quel (MLG-807). « cargo
    # test » sans --workspace choisit d'autres options pour les dépendances :
    # il recompilait tout avant le premier essai.
    essais="$(cargo test --locked --workspace --lib --no-run --message-format=json 2>/dev/null \
        | sed -n '/"kind":\["lib"\],"crate_types":\["lib"\],"name":"hyprdesk",/s/.*"executable":"\([^"]*\)".*/\1/p')"
    [[ -x "$essais" ]] || { echo "programme de test de hyprdesk introuvable : « $essais »" >&2; exit 1; }
    # essai_bus <essai> : sur un bus privé à lui. Un nom inconnu lancerait zéro
    # essai avec succès : il est refusé.
    essai_bus() {
        local sortie
        sortie="$(dbus-run-session -- "${avant[@]}" "$essais" "$1" --exact --ignored --test-threads=1 2>&1)" \
            && [[ "$sortie" == *"1 passed"* ]] || { printf '%s\n' "$sortie" >&2; echo "KO $1" >&2; exit 1; }
        echo "ok $1"
    }
    avant=(env)
    for t in \
        bus::tests::appels_sur_le_bus \
        tray::tests::native_watcher_lifecycle \
        notifications::tests::serveur_sur_le_bus \
        a11y::bus::tests::pont_sur_le_bus \
        a11y::daemon::tests::pont_suit_le_lecteur_d_ecran \
        portal_socle::tests::socle_sur_le_bus \
        globalmenu::tests::registrar_sur_le_bus \
        portal_socle::tests::session_sur_le_bus \
        portal_socle::tests::wallpaper_sur_le_bus \
        portal_socle::tests::inhibit_sur_le_bus \
        portal_socle::tests::access_sur_le_bus \
        portal_socle::tests::appchooser_sur_le_bus \
        portal_socle::tests::screenshot_sur_le_bus \
        portal_socle::tests::versions_sur_le_bus \
        portal_relance::tests::xdph_sur_le_bus \
        portal_raccourcis_bus::tests::raccourcis_sur_le_bus \
        portal_raccourcis_bus::tests::dialogue_de_liaison_sur_le_bus \
        portal_raccourcis_bus::tests::touches_changees_sur_le_bus \
        portal_impression_bus::tests::impression_sur_le_bus \
        portal_lanceur_bus::tests::lanceur_sur_le_bus \
        portal_compte_bus::tests::compte_sur_le_bus \
        portal_usb_bus::tests::usb_sur_le_bus \
        portal_screencast_bus::tests::relais_sur_le_bus \
        portal_bureau_distant_bus::tests::bureau_distant_sur_le_bus \
        permission_store::tests::magasin_sur_le_bus \
        filechooser::bus::tests::abandon_sur_le_bus \
        portal_fichiers::tests::filechooser_sans_le_demon; do
        essai_bus "$t"
    done
    # Le bus « système » de cet essai est le bus privé : jamais le vrai logind.
    # L'adresse n'est connue que dans le bus privé : guillemets simples voulus.
    # shellcheck disable=SC2016
    avant=(sh -c 'DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS exec "$@"' sh)
    essai_bus logind::tests::logind_factice_sur_le_bus
    if command -v dbus-test-tool >/dev/null; then
        # Service activable d'essai, lu par le bus privé à son démarrage.
        services="$(mktemp -d)"
        mkdir -p "$services/dbus-1/services"
        printf '[D-BUS Service]\nName=%s\nExec=/usr/bin/dbus-test-tool echo --name=%s\n' \
            today.mindlog.hyprdesk.Relance today.mindlog.hyprdesk.Relance \
            > "$services/dbus-1/services/today.mindlog.hyprdesk.Relance.service"
        avant=(env)
        XDG_DATA_HOME="$services" essai_bus bus::tests::relance_sur_le_bus
        rm -rf -- "$services"
    fi
fi
if [[ "${1:-}" == "--visual" ]]; then
    output="${2:-/tmp/hyprdesk-visual}"
    for width in 1440 900 640; do
        xvfb-run -a -s '-screen 0 3000x2000x24' env -u WAYLAND_DISPLAY \
            WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan HYPRDESK_PREVIEW_WIDTH="$width" \
            target/debug/kinesis_desktop preview "$output/$width"
        for scene in desktop typography icons wallpaper widgets bar effects volume calendar workspaces screens launcher apps assistant plugins share launcher-idle launcher-hover launcher-top launcher-left launcher-right launcher-popup chat theme bureau launcher-opening launcher-menu-opening launcher-launching launcher-bright launcher-dark launcher-menu-long layouts tour veille osd mode-launcher mode-hidden animations animations-effets polkit impression impression-sans-cups lanceur compte usb bureau-distant notifications notifications-resume probleme recherche presse-papiers reglages son energie performance fenetres-style fenetres-style-windows fenetres-style-macos fenetres-style-kinesis fenetres-assistant-modele fenetres-assistant-fenetres fenetres-assistant-mosaique fenetres-assistant-gestes fenetres-assistant-resume fenetres-assistant-fait date-heure reseau bluetooth menu-icone proprietes menu-dock-long fenetres connexion luminosite plugin-config applications lanceur-central clavier-souris raccourcis-applications ecran-connexion mots-de-passe ia-services smartui a-propos stockage stockage-occupation stockage-carte stockage-menage langue-region raccourcis raccourcis-essentiels raccourcis-ajout raccourcis-personnels bar-idle bar-hover bar-pressed bar-workspace-switch bar-controls bar-notifications bar-notifications-clavier acces-clavier bar-menu-switch bar-menu-closing bar-menu-shell bar-menu-help bar-menu-desktop bar-menu-global bar-menu-workspaces bar-menu-window bar-bottom bar-overflow bar-still bar-graphite-idle bar-graphite-pressed bar-graphite-switch bar-graphite-bottom bar-graphite-urgent bar-graphite-edit bar-island-idle bar-island-hover bar-island-bottom bar-island-still bar-island-pressed bar-island-switch bar-island-notif bar-island-activity bar-island-urgent bar-convex-idle bar-convex-pressed bar-convex-switch bar-convex-urgent bar-convex-controls bar-convex-calendar bar-convex-opening bar-convex-bottom bar-convex-still bar-convex-merge bar-convex-settings bar-convex-launcher bar-convex-sides bar-convex-dock-shown bar-convex-notification controls-desktop overview menu-fenetre menu-espace bar-menu-notification bar-menu-module bar-selector-relief bar-selector-rail bar-selector-miniatures bar-selector-icones bar-selector-notif reglages-valeur-saisie reglages-notifications forcer-quitter forcer-quitter-confirmation ilots ilots-connu reglages-echelle widgets-tailles widgets-petits icones-sombres icones-teintees reglages-icones reglages-composants reglages-surfaces reglages-coins reglages-permissions coup-doeil-texte coup-doeil-image coup-doeil-dossier coup-doeil-dossier-calcul coup-doeil-pdf coup-doeil-video coup-doeil-son coup-doeil-onde coup-doeil-ouvrir-avec coup-doeil-page coup-doeil-page-source coup-doeil-document coup-doeil-modele expose expose-filtre sauvegarde sauvegarde-restaurer sauvegarde-a-faire sauvegarde-destinations sauvegarde-dossiers bar-sauvegarde bar-partage installation installation-avancement recherche-mots applications-mots reglages-concentration reglages-temps-ecran reglages-accessibilite reglages-confidentialite reglages-confidentialite-capture reglages-utilisateurs reglages-comptes-internet reglages-comptes-internet-connexion reglages-imprimantes carte-workspaces carte-workspaces-globe; do
            test -s "$output/$width/$scene.png"
        done
    done
fi
