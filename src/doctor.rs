//! Dépendances externes de hyprdesk (`hyprdesk doctor`, Réglages → Bureau →
//! Dépendances).
//!
//! hyprdesk dessine lui-même ce qui se voit, mais confie à d'autres outils ce
//! qui ne se voit pas (veille, presse-papiers, captures…) : chacun est relevé
//! ici, avec ce qui en dépend et le paquet qui le fournit. Un outil absent
//! n'empêche rien de démarrer ; la fonction qui en dépend reste simplement
//! inopérante.
//!
//! La source unique de ces dépendances est `packaging/dependances.tsv`
//! (MLG-442) : nom, rôle, sonde, paquet par distribution, fonction. Les
//! scripts d'installation et de mise à jour la lisent ; [`DEPS`] et les
//! paquets (PKGBUILD, .SRCINFO, nfpm) la suivent, ce que vérifient les tests
//! de ce module.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::compositeur::Compositeur;

/// Comment savoir qu'une dépendance est là : un des programmes dans le PATH,
/// un des fichiers présent, ou une des bibliothèques dans les dossiers du
/// chargeur (cherchée sans être chargée : ses dépendances restent hors du
/// démon).
#[derive(Debug)]
pub enum Probe {
    Program(&'static [&'static str]),
    File(&'static [&'static str]),
    Library(&'static [&'static str]),
}

/// Dossiers où le chargeur dynamique trouve une bibliothèque par son nom :
/// ceux de `LD_LIBRARY_PATH`, puis ceux des distributions (multiarch Debian
/// compris).
pub fn library_dirs(ld_library_path: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = ld_library_path
        .unwrap_or("")
        .split(':')
        .filter(|d| !d.is_empty())
        .map(str::to_string)
        .collect();
    for d in [
        "/usr/lib",
        "/usr/lib64",
        "/lib",
        "/lib64",
        "/usr/local/lib",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/lib/riscv64-linux-gnu",
        "/usr/lib/i386-linux-gnu",
    ] {
        if !v.iter().any(|x| x == d) {
            v.push(d.to_string());
        }
    }
    v
}

#[derive(Debug)]
pub struct Dep {
    /// Nom affiché (programme ou composant).
    pub name: &'static str,
    pub probe: Probe,
    /// Paquet qui la fournit (Arch Linux).
    pub package: &'static str,
    /// Ce qui en dépend, en français (clé de traduction).
    pub feature: &'static str,
    /// Sans elle, hyprdesk ne fonctionne pas du tout.
    pub essential: bool,
}

pub const DEPS: &[Dep] = &[
    Dep {
        name: "hyprdesk-theme-engine",
        probe: Probe::Program(&["hyprdesk-theme-engine"]),
        package: "hyprdesk",
        feature: "Moteur de thème en ligne de commande : packs, palette, outils de LYRA",
        essential: false,
    },
    Dep {
        name: "curl",
        probe: Probe::Program(&["curl"]),
        package: "curl",
        feature: "Services IA, Mindlog.ID et Météo du Panorama : appels aux API (SmartUI design, connexion, wttr.in, Open-Meteo)",
        essential: false,
    },
    Dep {
        name: "secret-tool",
        probe: Probe::Program(&["secret-tool"]),
        package: "libsecret",
        feature: "Services IA, Sauvegarde et Mindlog.ID : clés, mot de passe et jeton dans le trousseau",
        essential: false,
    },
    Dep {
        name: "hyprctl",
        probe: Probe::Program(&["hyprctl"]),
        package: "hyprland",
        feature: "Hyprland : fenêtres, workspaces, raccourcis",
        essential: true,
    },
    Dep {
        name: "wpctl",
        probe: Probe::Program(&["wpctl"]),
        package: "wireplumber",
        feature: "Son : volume, sorties et entrées",
        essential: false,
    },
    Dep {
        name: "nmcli",
        probe: Probe::Program(&["nmcli"]),
        package: "networkmanager",
        feature: "Réseau : Wi-Fi, Ethernet, VPN",
        essential: false,
    },
    Dep {
        name: "bluetoothctl",
        probe: Probe::Program(&["bluetoothctl"]),
        package: "bluez-utils",
        feature: "Bluetooth",
        essential: false,
    },
    Dep {
        name: "bluetoothd",
        probe: Probe::File(&[
            "/usr/lib/bluetooth/bluetoothd",
            "/usr/libexec/bluetooth/bluetoothd",
        ]),
        package: "bluez",
        feature: "Bluetooth : service des appareils (BlueZ)",
        essential: false,
    },
    Dep {
        name: "powerprofilesctl",
        probe: Probe::Program(&["powerprofilesctl"]),
        package: "power-profiles-daemon",
        feature: "Profils d'énergie",
        essential: false,
    },
    Dep {
        name: "hypridle",
        probe: Probe::Program(&["hypridle"]),
        package: "hypridle",
        feature: "Veille et verrouillage automatique",
        essential: false,
    },
    Dep {
        name: "checkupdates",
        probe: Probe::Program(&["checkupdates"]),
        package: "pacman-contrib",
        feature: "Mises à jour en attente (Arch)",
        essential: false,
    },
    Dep {
        name: "ddcutil",
        probe: Probe::Program(&["ddcutil"]),
        package: "ddcutil",
        feature: "Luminosité des écrans externes (DDC/CI)",
        essential: false,
    },
    Dep {
        name: "brightnessctl",
        probe: Probe::Program(&["brightnessctl"]),
        package: "brightnessctl",
        feature: "Assombrir l'écran à l'inactivité",
        essential: false,
    },
    Dep {
        name: "wayvnc",
        probe: Probe::Program(&["wayvnc"]),
        package: "wayvnc",
        feature: "Bureau à distance par VNC (Réglages → Bureau à distance)",
        essential: false,
    },
    Dep {
        name: "rustdesk",
        probe: Probe::Program(&["rustdesk"]),
        package: "rustdesk",
        feature: "Bureau à distance par RustDesk (Réglages → Bureau à distance)",
        essential: false,
    },
    Dep {
        name: "polkit-agent-helper-1",
        probe: Probe::File(&[
            "/usr/lib/polkit-1/polkit-agent-helper-1",
            "/usr/libexec/polkit-agent-helper-1",
            "/usr/lib/polkit-agent-helper-1",
        ]),
        package: "polkit",
        feature: "Authentification administrateur (agent polkit)",
        essential: false,
    },
    Dep {
        name: "pkexec",
        probe: Probe::Program(&["pkexec"]),
        package: "polkit",
        feature: "Mises à jour, assistant d'installation, groupes de HyprPerf sans systemd : autorisation (pkexec)",
        essential: false,
    },
    Dep {
        name: "xdg-mime",
        probe: Probe::Program(&["xdg-mime"]),
        package: "xdg-utils",
        feature: "Ouverture des fichiers hors de hyprdesk (xdg-open)",
        essential: false,
    },
    Dep {
        name: "xdg-desktop-portal-hyprland",
        probe: Probe::File(&["/usr/share/xdg-desktop-portal/portals/hyprland.portal"]),
        package: "xdg-desktop-portal-hyprland",
        feature: "Partage d'écran par les applications",
        essential: false,
    },
    Dep {
        name: "xdg-desktop-portal",
        probe: Probe::File(&[
            "/usr/lib/xdg-desktop-portal",
            "/usr/libexec/xdg-desktop-portal",
        ]),
        package: "xdg-desktop-portal",
        feature: "Dialogue de fichiers unique pour toutes les applications (portail)",
        essential: false,
    },
    Dep {
        name: "xdg-desktop-portal-gtk",
        probe: Probe::File(&["/usr/share/xdg-desktop-portal/portals/gtk.portal"]),
        package: "xdg-desktop-portal-gtk",
        feature: "Sélecteur de fichiers des applications ; apparence, accessibilité et verrous caméra et micro (portails Settings et Lockdown)",
        essential: false,
    },
    Dep {
        name: "lp",
        // `lp` et `lpstat` viennent du même paquet (`crate::cups`).
        probe: Probe::Program(&[crate::cups::LP]),
        package: "cups",
        feature: "Impression depuis les applications (portail Print) : files et envoi par CUPS",
        essential: false,
    },
    Dep {
        name: "ipptool",
        probe: Probe::Program(&[crate::cups::IPPTOOL]),
        package: "cups",
        feature: "Impression depuis les applications : formats et options des imprimantes (CUPS)",
        essential: false,
    },
    Dep {
        name: "cupsd",
        // Le serveur : sans lui, ni files ni travaux (`crate::printers`). Sur
        // Debian et Fedora, `lp` vient d'un paquet client à part.
        probe: Probe::File(&["/usr/sbin/cupsd", "/usr/bin/cupsd"]),
        package: "cups",
        feature: "Imprimantes et scanners : serveur d'impression CUPS (files, ajout, travaux, page de test)",
        essential: false,
    },
    Dep {
        name: "hyprshot",
        probe: Probe::Program(&["hyprshot"]),
        package: "hyprshot",
        feature: "Captures d'écran",
        essential: false,
    },
    Dep {
        name: "hyprpicker",
        probe: Probe::Program(&["hyprpicker"]),
        package: "hyprpicker",
        feature: "Pipette des applications (portail Screenshot)",
        essential: false,
    },
    Dep {
        name: "wf-recorder",
        probe: Probe::Program(&["wf-recorder"]),
        package: "wf-recorder",
        feature: "Enregistrement de l'écran",
        essential: false,
    },
    Dep {
        name: "slurp",
        probe: Probe::Program(&["slurp"]),
        package: "slurp",
        feature: "Enregistrement d'une zone de l'écran",
        essential: false,
    },
    Dep {
        name: "grim",
        probe: Probe::Program(&["grim"]),
        package: "grim",
        feature: "Exposé : aperçus des fenêtres (sinon icônes)",
        essential: false,
    },
    Dep {
        name: "ffmpeg",
        probe: Probe::Program(&["ffmpeg"]),
        package: "ffmpeg",
        feature: "Fonds d'écran vidéo (bureau, verrouillage, connexion)",
        essential: false,
    },
    Dep {
        name: "xrdb",
        probe: Probe::Program(&["xrdb"]),
        package: "xorg-xrdb",
        feature: "Mise à l'échelle des applications X11 (Xft.dpi, curseur) : Réglages → Écrans",
        essential: false,
    },
    Dep {
        name: "pango-view",
        probe: Probe::Program(&["pango-view"]),
        package: "pango",
        feature: "Rendu du texte : aperçu dans Réglages → Thème → Texte",
        essential: false,
    },
    Dep {
        name: "restic",
        probe: Probe::Program(&["restic"]),
        package: "restic",
        feature: "Sauvegarde : copies du dossier personnel (Réglages → Sauvegarde)",
        essential: false,
    },
    Dep {
        name: "cosign",
        probe: Probe::Program(&["cosign"]),
        package: "cosign",
        feature: "Mise à jour de hyprdesk : signature des releases (obligatoire pour l'installation automatique)",
        essential: false,
    },
    Dep {
        name: "pdftoppm",
        probe: Probe::Program(&["pdftoppm"]),
        package: "poppler",
        feature: "Coup d'œil : pages des PDF et des documents de bureautique",
        essential: false,
    },
    Dep {
        name: "ffmpegthumbnailer",
        probe: Probe::Program(&["ffmpegthumbnailer"]),
        package: "ffmpegthumbnailer",
        feature: "Coup d'œil : vignette des vidéos (sinon ffmpeg)",
        essential: false,
    },
    Dep {
        name: "firefox",
        probe: Probe::Program(&["firefox"]),
        package: "firefox",
        feature: "Coup d'œil : rendu des pages HTML (sinon leur source)",
        essential: false,
    },
    Dep {
        name: "soffice",
        probe: Probe::Program(&["soffice"]),
        package: "libreoffice-fresh",
        feature: "Coup d'œil : pages des documents de bureautique (docx, odt, xlsx, pptx…)",
        essential: false,
    },
    Dep {
        name: "ffprobe",
        probe: Probe::Program(&["ffprobe"]),
        package: "ffmpeg",
        feature: "Coup d'œil : durée, titre et pochette des sons et des vidéos",
        essential: false,
    },
    Dep {
        name: "libmpv",
        // Les noms que le lecteur charge (`media_player::BIBLIOTHÈQUES`).
        probe: Probe::Library(&crate::media_player::BIBLIOTHÈQUES),
        package: "mpv",
        feature: "Coup d'œil : lecture des sons et des vidéos (libmpv)",
        essential: false,
    },
    Dep {
        name: "mpv",
        probe: Probe::Program(&["mpv"]),
        package: "mpv",
        feature: "Fond vidéo fluide de l'écran de connexion (rendu GPU)",
        essential: false,
    },
    Dep {
        name: "tesseract",
        probe: Probe::Program(&["tesseract"]),
        package: "tesseract",
        feature: "Texte en direct : copier le texte d'une capture (OCR)",
        essential: false,
    },
    Dep {
        name: "tesseract-fra",
        probe: Probe::File(&[
            "/usr/share/tessdata/fra.traineddata",
            "/usr/share/tesseract/tessdata/fra.traineddata",
            "/usr/share/tesseract-ocr/5/tessdata/fra.traineddata",
            "/usr/share/tesseract-ocr/4.00/tessdata/fra.traineddata",
        ]),
        package: "tesseract-data-fra",
        feature: "Texte en direct : lecture du français",
        essential: false,
    },
    Dep {
        name: "tesseract-eng",
        probe: Probe::File(&[
            "/usr/share/tessdata/eng.traineddata",
            "/usr/share/tesseract/tessdata/eng.traineddata",
            "/usr/share/tesseract-ocr/5/tessdata/eng.traineddata",
            "/usr/share/tesseract-ocr/4.00/tessdata/eng.traineddata",
        ]),
        package: "tesseract-data-eng",
        feature: "Texte en direct : lecture de l'anglais",
        essential: false,
    },
    Dep {
        name: "wvkbd",
        probe: Probe::Program(&["wvkbd-mobintl", "wvkbd-deskintl", "wvkbd"]),
        package: "wvkbd",
        feature: "Clavier virtuel (accessibilité)",
        essential: false,
    },
    Dep {
        name: "fprintd",
        probe: Probe::File(&[
            "/usr/share/dbus-1/system-services/net.reactivated.Fprint.service",
            "/usr/lib/fprintd",
            "/usr/libexec/fprintd",
        ]),
        package: "fprintd",
        feature: "Empreinte digitale au verrouillage",
        essential: false,
    },
    Dep {
        name: "greetd",
        probe: Probe::Program(&["greetd"]),
        package: "greetd",
        feature: "Écran de connexion (hyprdesk greeter)",
        essential: false,
    },
    Dep {
        name: "cage",
        probe: Probe::Program(&["cage"]),
        package: "cage",
        feature: "Écran de connexion graphique (cage -s -- hyprdesk greeter)",
        essential: false,
    },
    Dep {
        name: "udisksctl",
        probe: Probe::Program(&["udisksctl"]),
        package: "udisks2",
        feature: "Supports amovibles (montage, éjection)",
        essential: false,
    },
    Dep {
        name: "wl-paste",
        probe: Probe::Program(&["wl-paste"]),
        package: "wl-clipboard",
        feature: "Presse-papiers ; emoji et symboles (insertion)",
        essential: false,
    },
    Dep {
        name: "cliphist",
        probe: Probe::Program(&["cliphist"]),
        package: "cliphist",
        feature: "Historique du presse-papiers",
        essential: false,
    },
    Dep {
        name: "hyprsunset",
        probe: Probe::Program(&["hyprsunset"]),
        package: "hyprsunset",
        feature: "Éclairage nocturne",
        essential: false,
    },
    Dep {
        name: "notify-send",
        probe: Probe::Program(&["notify-send"]),
        package: "libnotify",
        feature: "Notifications des captures, de la batterie et de LYRA",
        essential: false,
    },
    Dep {
        name: "xdg-user-dir",
        probe: Probe::Program(&["xdg-user-dir"]),
        package: "xdg-user-dirs",
        feature: "Dossiers Images et Vidéos des captures",
        essential: false,
    },
    Dep {
        name: "gio",
        probe: Probe::Program(&["gio"]),
        package: "glib2",
        feature: "Corbeille du bureau",
        essential: false,
    },
    Dep {
        name: "gsettings",
        probe: Probe::Program(&["gsettings"]),
        package: "glib2",
        feature: "Accessibilité, Confidentialité et Temps d'écran : réglages passés aux applications (GSettings)",
        essential: false,
    },
    Dep {
        name: "gsettings-desktop-schemas",
        probe: Probe::File(&["/usr/share/glib-2.0/schemas/org.gnome.desktop.privacy.gschema.xml"]),
        package: "gsettings-desktop-schemas",
        feature: "Schémas des réglages du bureau : contraste, mouvement, taille du texte, verrous caméra et micro, fichiers récents",
        essential: false,
    },
    Dep {
        name: "pw-dump",
        probe: Probe::Program(&["pw-dump"]),
        package: "pipewire",
        feature: "Témoin de la caméra, du micro et de l'écran : qui s'en sert (PipeWire)",
        essential: false,
    },
    Dep {
        name: "accountsservice",
        probe: Probe::File(&["/usr/lib/accounts-daemon", "/usr/libexec/accounts-daemon"]),
        package: "accountsservice",
        feature: "Utilisateurs et groupes : comptes de la machine, avatar, administrateur, mot de passe (AccountsService)",
        essential: false,
    },
    Dep {
        name: "avahi-daemon",
        probe: Probe::Program(&["avahi-daemon"]),
        package: "avahi",
        feature: "Imprimantes et scanners : découverte des imprimantes du réseau (DNS-SD)",
        essential: false,
    },
    Dep {
        name: "ippfind",
        probe: Probe::Program(&["ippfind"]),
        package: "cups",
        feature: "Imprimantes et scanners : recherche des imprimantes IPP du réseau",
        essential: false,
    },
    Dep {
        name: "scanimage",
        probe: Probe::Program(&["scanimage"]),
        package: "sane",
        feature: "Imprimantes et scanners : scanners et numérisation (SANE)",
        essential: false,
    },
    Dep {
        name: "orca",
        probe: Probe::Program(&["orca"]),
        package: "orca",
        feature: "Lecteur d'écran (Réglages → Accessibilité)",
        essential: false,
    },
    Dep {
        name: "pacman",
        probe: Probe::Program(&["pacman"]),
        package: "pacman",
        feature: "Menu de l'application : version et paquet de l'application active",
        essential: false,
    },
    Dep {
        name: "rfkill",
        probe: Probe::Program(&["rfkill"]),
        package: "util-linux",
        feature: "Mode avion",
        essential: false,
    },
    Dep {
        name: "bsdtar",
        probe: Probe::Program(&["bsdtar"]),
        package: "libarchive",
        feature: "Import de packs d'icônes ; HyprFiles : ouvrir et créer des archives",
        essential: false,
    },
    Dep {
        name: "7z",
        probe: Probe::Program(&["7z", "7za", "7zz"]),
        package: "7zip",
        feature: "HyprFiles : archives 7z et RAR",
        essential: false,
    },
    Dep {
        name: "lspci",
        probe: Probe::Program(&["lspci"]),
        package: "pciutils",
        feature: "Cartes graphiques : nom du modèle",
        essential: false,
    },
    Dep {
        name: "openssl",
        probe: Probe::Program(&["openssl"]),
        package: "openssl",
        feature: "Bureau à distance par VNC : connexion chiffrée",
        essential: false,
    },
    Dep {
        name: "pactl",
        probe: Probe::Program(&["pactl"]),
        package: "libpulse",
        feature: "Son : volume suivi en direct (sinon relu toutes les 2 s)",
        essential: false,
    },
    Dep {
        name: "wayle",
        probe: Probe::Program(&["wayle"]),
        package: "wayle",
        feature: "Notifications par wayle (sans lui, hyprdesk les affiche)",
        essential: false,
    },
];

/// Ce que Kinesis met à la place de [`HYPRLAND_SEUL`] : son propre `hyprctl`,
/// livré avec lui dans le paquet kinesis_desktop, le portail wlr pour le partage
/// d'écran, et Xwayland, que le paquet d'Hyprland demande de lui-même.
pub const KINESIS: &[Dep] = &[
    Dep {
        name: "hyprctl",
        probe: Probe::Program(&["hyprctl"]),
        package: "kinesis_desktop",
        feature: "Kinesis : fenêtres, écrans, raccourcis",
        essential: true,
    },
    Dep {
        name: "xdg-desktop-portal-wlr",
        probe: Probe::File(&["/usr/share/xdg-desktop-portal/portals/wlr.portal"]),
        package: "xdg-desktop-portal-wlr",
        feature: "Partage d'écran par les applications, sur Kinesis",
        essential: false,
    },
    Dep {
        name: "Xwayland",
        probe: Probe::Program(&["Xwayland"]),
        package: "xorg-xwayland",
        feature: "Applications X11, sur Kinesis",
        essential: false,
    },
];

/// Les dépendances sans objet sur Kinesis : hyprctl et le portail viennent avec
/// Hyprland, hyprsunset passe par un protocole que Kinesis n'a pas, et Kinesis
/// porte lui-même l'écran de connexion (`cage`).
pub const HYPRLAND_SEUL: &[&str] = &[
    "hyprctl",
    "xdg-desktop-portal-hyprland",
    "hyprsunset",
    "cage",
];

/// Les dépendances du bureau sur ce compositeur ; celles de Kinesis d'abord.
pub fn deps(c: Compositeur) -> Vec<&'static Dep> {
    match c {
        Compositeur::Hyprland => DEPS.iter().collect(),
        Compositeur::Kinesis => KINESIS
            .iter()
            .chain(DEPS.iter().filter(|d| !HYPRLAND_SEUL.contains(&d.name)))
            .collect(),
    }
}

/// Une dépendance relevée : ce qui l'a trouvée (programme ou chemin), sinon rien.
#[derive(Debug, Clone)]
pub struct Status {
    pub dep: &'static Dep,
    pub found: Option<String>,
}

fn probe_with(
    p: &Probe,
    has_program: impl Fn(&str) -> bool,
    has_file: impl Fn(&str) -> bool,
) -> Option<String> {
    match p {
        Probe::Program(names) => names.iter().find(|n| has_program(n)).map(|n| n.to_string()),
        Probe::File(paths) => paths.iter().find(|f| has_file(f)).map(|f| f.to_string()),
        Probe::Library(names) => {
            let dirs = library_dirs(std::env::var("LD_LIBRARY_PATH").ok().as_deref());
            names
                .iter()
                .flat_map(|n| dirs.iter().map(move |d| format!("{d}/{n}")))
                .find(|p| has_file(p))
        }
    }
}

/// Dépendance `name` présente (relevé récent).
pub fn has(name: &str) -> bool {
    cached()
        .iter()
        .any(|st| st.dep.name == name && st.found.is_some())
}

/// Relève toutes les dépendances, maintenant.
pub fn check() -> Vec<Status> {
    let compositeur = crate::compositeur::actuel();
    // Hors de sa session, les programmes de Kinesis ne sont pas dans le PATH.
    let programme = |n: &str| {
        crate::launch::executable(n)
            || compositeur == Compositeur::Kinesis
                && crate::compositeur::programme_kinesis(n).is_some()
    };
    deps(compositeur)
        .into_iter()
        .map(|dep| Status {
            dep,
            found: probe_with(&dep.probe, programme, |f| Path::new(f).exists()),
        })
        .collect()
}

/// Relevé récent (quelques secondes) : l'écran Réglages le redessine souvent.
pub fn cached() -> Vec<Status> {
    static CACHE: Mutex<Option<(Instant, Vec<Status>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match &*c {
        Some((at, list)) if at.elapsed() < Duration::from_secs(5) => list.clone(),
        _ => {
            let list = check();
            *c = Some((Instant::now(), list.clone()));
            list
        }
    }
}

/// Rapport texte pour `hyprdesk doctor`.
pub fn report(list: &[Status]) -> String {
    let width = list.iter().map(|s| s.dep.name.len()).max().unwrap_or(0);
    let mut out = format!(
        "{}\n\n",
        crate::i18n::tr("hyprdesk doctor — dépendances externes")
    );
    for s in list {
        let feature = crate::i18n::tr(s.dep.feature);
        match &s.found {
            Some(_) => out.push_str(&format!("  ✓ {:<width$}  {feature}\n", s.dep.name)),
            None => {
                let pkg = crate::tr!("paquet : {p}", p = s.dep.package);
                let tag = if s.dep.essential {
                    format!(" — {}", crate::i18n::tr("indispensable"))
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "  ✗ {:<width$}  {feature} ({pkg}){tag}\n",
                    s.dep.name
                ));
            }
        }
    }
    let present = list.iter().filter(|s| s.found.is_some()).count();
    out.push('\n');
    out.push_str(&crate::tr!(
        "{n}/{m} présentes ; une dépendance absente rend seulement sa fonction inopérante.",
        n = present,
        m = list.len()
    ));
    out
}

/// Le helper root (MLG-507) : celui que hyprdesk lance par pkexec pour ses
/// gestes d'administration, et les familles qu'il connaît.
pub fn helper_report() -> String {
    let installed = hyprdesk_helper::trust::installed();
    if installed.is_empty() {
        return crate::tr!(
            "Helper root : absent ({a} ou {b}) — les gestes d'administration passent par pkexec direct. Installez le paquet hyprdesk, ou relancez scripts/install.sh.",
            a = hyprdesk_helper::trust::PACKAGED,
            b = hyprdesk_helper::trust::LOCAL
        );
    }
    let mut out = String::new();
    for path in installed {
        let families: Vec<&str> = hyprdesk_helper::Family::ALL
            .into_iter()
            .filter(|f| hyprdesk_helper::client::helper_for(*f) == Some(path))
            .map(hyprdesk_helper::Family::word)
            .collect();
        out.push_str(&crate::tr!(
            "Helper root : {p} — gestes : {f}",
            p = path,
            f = if families.is_empty() {
                "—".to_string()
            } else {
                families.join(", ")
            }
        ));
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Les absentes, une par ligne : nom, paquet (Arch), fonction traduite,
/// séparés par des tabulations (`hyprdesk doctor --missing`, scripts/install.sh).
pub fn missing_tsv(list: &[Status]) -> String {
    list.iter()
        .filter(|s| s.found.is_none())
        .map(|s| {
            format!(
                "{}\t{}\t{}\n",
                s.dep.name,
                s.dep.package,
                crate::i18n::tr(s.dep.feature)
            )
        })
        .collect()
}

/// Une dépendance indispensable manque.
pub fn essential_missing(list: &[Status]) -> bool {
    list.iter().any(|s| s.dep.essential && s.found.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sondes_programme_et_fichier() {
        let p = Probe::Program(&["absent", "present"]);
        assert_eq!(
            probe_with(&p, |n| n == "present", |_| false).as_deref(),
            Some("present")
        );
        assert_eq!(probe_with(&p, |_| false, |_| true), None);
        let f = Probe::File(&["/a", "/b"]);
        assert_eq!(
            probe_with(&f, |_| true, |p| p == "/b").as_deref(),
            Some("/b")
        );
        // Bibliothèque : cherchée par son nom dans les dossiers du chargeur,
        // le premier nom trouvé d'abord.
        let l = Probe::Library(&["libmpv.so.2", "libmpv.so"]);
        assert_eq!(
            probe_with(
                &l,
                |_| true,
                |p| p == "/usr/lib/x86_64-linux-gnu/libmpv.so.2"
            )
            .as_deref(),
            Some("/usr/lib/x86_64-linux-gnu/libmpv.so.2")
        );
        assert_eq!(
            probe_with(&l, |_| true, |p| p == "/usr/lib/libmpv.so").as_deref(),
            Some("/usr/lib/libmpv.so")
        );
        assert_eq!(probe_with(&l, |_| true, |_| false), None);
    }

    #[test]
    fn dossiers_du_chargeur() {
        let d = library_dirs(Some("/opt/mpv/lib::/usr/lib"));
        assert_eq!(d[0], "/opt/mpv/lib");
        // Pas de doublon, pas de dossier vide ; ceux des distributions suivent.
        assert_eq!(d.iter().filter(|x| *x == "/usr/lib").count(), 1);
        assert!(!d.iter().any(String::is_empty));
        assert!(d.contains(&"/usr/lib/x86_64-linux-gnu".to_string()));
        assert_eq!(library_dirs(None)[0], "/usr/lib");
    }

    #[test]
    fn rapport_et_indispensables() {
        let list: Vec<Status> = DEPS
            .iter()
            .map(|dep| Status {
                dep,
                found: (dep.name != "hypridle").then(|| dep.name.to_string()),
            })
            .collect();
        let r = report(&list);
        assert!(r.contains("✗ hypridle"));
        assert!(r.contains("hypridle)"), "le paquet est indiqué : {r}");
        assert!(r.contains(&format!("{}/{}", DEPS.len() - 1, DEPS.len())));
        assert!(!essential_missing(&list));
        assert_eq!(
            missing_tsv(&list).lines().collect::<Vec<_>>(),
            vec!["hypridle\thypridle\tVeille et verrouillage automatique"]
        );
        let none: Vec<Status> = DEPS.iter().map(|dep| Status { dep, found: None }).collect();
        assert!(essential_missing(&none));
    }

    #[test]
    fn noms_uniques_et_fonctions_traduites() {
        let mut names: Vec<&str> = DEPS.iter().map(|d| d.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), DEPS.len());
        let missing =
            crate::i18n::untranslated("doctor", DEPS.iter().chain(KINESIS).map(|d| d.feature));
        assert!(missing.is_empty(), "sans traduction : {missing:#?}");
    }

    #[test]
    fn kinesis_n_exige_rien_de_hyprland() {
        // Sur Hyprland, la liste d'avant, à l'identique.
        let hyprland: Vec<&str> = deps(Compositeur::Hyprland).iter().map(|d| d.name).collect();
        let avant: Vec<&str> = DEPS.iter().map(|d| d.name).collect();
        assert_eq!(hyprland, avant);
        // Sur Kinesis, celles d'Hyprland cèdent la place aux siennes.
        let kinesis = deps(Compositeur::Kinesis);
        assert_eq!(
            kinesis.len(),
            DEPS.len() - HYPRLAND_SEUL.len() + KINESIS.len()
        );
        for d in &kinesis {
            assert!(
                !["hyprland", "xdg-desktop-portal-hyprland"].contains(&d.package),
                "{}",
                d.name
            );
        }
        let essentielles: Vec<_> = kinesis.iter().filter(|d| d.essential).collect();
        assert_eq!(essentielles.len(), 1);
        assert_eq!(essentielles[0].package, "kinesis_desktop");
    }

    // --- La table des dépendances (MLG-442) -----------------------------------
    //
    // `packaging/dependances.tsv` est la source que lisent les scripts
    // d'installation et de mise à jour ; doctor et les paquets la suivent.

    /// Une ligne de la table : nom, rôle, sonde, paquets (arch, deb, rpm,
    /// suse), fonction en français et en anglais, bureau.
    struct Ligne {
        nom: &'static str,
        rôle: &'static str,
        sonde: &'static str,
        arch: &'static str,
        deb: &'static str,
        rpm: &'static str,
        suse: &'static str,
        fonction: &'static str,
        function: &'static str,
        bureau: &'static str,
    }

    const TABLE: &str = include_str!("../packaging/dependances.tsv");
    /// Paquets toujours là, hors des comparaisons avec les paquets.
    const TOUJOURS_LÀ: &[&str] = &["hyprdesk", "pacman", "-"];

    fn table() -> Vec<Ligne> {
        TABLE
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                assert_eq!(c.len(), 10, "ligne de 10 colonnes attendue : {l:?}");
                assert!(
                    c.iter().all(|x| !x.is_empty() && x.trim() == *x),
                    "colonne vide ou bordée d'espaces : {l:?}"
                );
                Ligne {
                    nom: c[0],
                    rôle: c[1],
                    sonde: c[2],
                    arch: c[3],
                    deb: c[4],
                    rpm: c[5],
                    suse: c[6],
                    fonction: c[7],
                    function: c[8],
                    bureau: c[9],
                }
            })
            .collect()
    }

    /// La sonde de doctor, écrite comme dans la table.
    fn sonde_écrite(p: &Probe) -> String {
        let (k, v): (&str, &[&str]) = match p {
            Probe::Program(v) => ("prog", v),
            Probe::File(v) => ("fichier", v),
            Probe::Library(v) => ("lib", v),
        };
        format!("{k}:{}", v.join(","))
    }

    #[test]
    fn la_table_et_doctor_concordent() {
        let t = table();
        let mut noms: Vec<&str> = t.iter().map(|l| l.nom).collect();
        noms.sort();
        let n = noms.len();
        noms.dedup();
        assert_eq!(noms.len(), n, "noms en double dans la table");
        // `hyprctl` de Kinesis vient avec lui, d'aucune distribution.
        let siennes = KINESIS.iter().filter(|d| d.name != "hyprctl");
        for dep in DEPS.iter().chain(siennes) {
            let l = t
                .iter()
                .find(|l| l.nom == dep.name)
                .unwrap_or_else(|| panic!("{} : absente de packaging/dependances.tsv", dep.name));
            let rôle = if dep.essential {
                "requis"
            } else if dep.package == "hyprdesk" {
                "compagnon"
            } else {
                "facultatif"
            };
            assert_eq!(l.rôle, rôle, "{} : rôle", dep.name);
            assert_eq!(l.sonde, sonde_écrite(&dep.probe), "{} : sonde", dep.name);
            assert_eq!(l.arch, dep.package, "{} : paquet Arch", dep.name);
            assert_eq!(l.fonction, dep.feature, "{} : fonction", dep.name);
        }
        // La colonne « bureau » suit [`HYPRLAND_SEUL`] et [`KINESIS`].
        for l in &t {
            let voulu = if HYPRLAND_SEUL.contains(&l.nom) {
                "hyprdesk"
            } else if KINESIS.iter().any(|d| d.name == l.nom) {
                "kinesis_desktop"
            } else {
                "tous"
            };
            assert_eq!(l.bureau, voulu, "{} : bureau", l.nom);
        }
        for l in &t {
            assert!(
                ["requis", "facultatif", "compagnon", "suggéré"].contains(&l.rôle),
                "{} : rôle inconnu {}",
                l.nom,
                l.rôle
            );
            // Sondée par la table, sondée par doctor ; un paquet seulement
            // suggéré n'a pas de sonde.
            assert_eq!(
                l.sonde == "-",
                l.rôle == "suggéré",
                "{} : sonde et rôle",
                l.nom
            );
            if l.sonde != "-" {
                assert!(
                    DEPS.iter().chain(KINESIS).any(|d| d.name == l.nom),
                    "{} : sondée par la table, absente de doctor (DEPS)",
                    l.nom
                );
            }
            // La fonction d'une dépendance sondée est traduite par doctor :
            // la colonne anglaise reprend sa traduction.
            if l.sonde != "-" {
                assert_eq!(
                    hyprdesk_i18n::tr_in(hyprdesk_i18n::Lang::En, l.fonction),
                    l.function,
                    "{} : la colonne anglaise suit locales/en.toml",
                    l.nom
                );
            }
            for p in [l.arch, l.deb, l.rpm, l.suse] {
                assert!(
                    !p.contains(' ') && !p.starts_with('|') && !p.ends_with('|'),
                    "{} : paquet mal écrit {p:?}",
                    l.nom
                );
            }
        }
    }

    /// Un widget livré ne lance que des programmes de la table, ou du socle
    /// de toute distribution, et ne cherche pas un programme par le shell
    /// (`hd.has` le fait) : un oubli se voyait par un triangle dans la barre.
    #[test]
    fn les_programmes_des_widgets_sont_declares() {
        const SOCLE: &[&str] = &["sh", "cat", "mkdir", "pgrep", "pkill", "lsblk", "%q"];
        let connus: Vec<&str> = DEPS
            .iter()
            .flat_map(|d| match d.probe {
                Probe::Program(p) => p.to_vec(),
                _ => Vec::new(),
            })
            .chain(table().iter().map(|l| l.nom))
            // Réglages avancés du paquet « blueman ».
            .chain(["blueman-manager"])
            .collect();
        let dossier = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/widgets/integres");
        let mut vus = 0;
        for f in std::fs::read_dir(dossier).unwrap().flatten() {
            let texte = std::fs::read_to_string(f.path()).unwrap();
            for appel in ["hd.exec(", "hd.spawn("] {
                for reste in texte.split(appel).skip(1) {
                    let reste = reste.strip_prefix("string.format(").unwrap_or(reste);
                    let Some(cmd) = reste.strip_prefix('"') else {
                        continue;
                    };
                    let cmd = cmd.strip_prefix("LC_ALL=C ").unwrap_or(cmd);
                    let prog = cmd.split([' ', '"']).next().unwrap_or_default();
                    vus += 1;
                    assert!(
                        SOCLE.contains(&prog) || connus.contains(&prog),
                        "{} : « {prog} » absent de packaging/dependances.tsv",
                        f.path().display()
                    );
                }
            }
        }
        assert!(vus > 30, "appels des widgets non reconnus : {vus}");
    }

    /// Une ligne qui n'appartient qu'à une application autonome : son paquet
    /// la suggère, pas celui de hyprdesk (MLG-700).
    fn d_une_application(l: &Ligne) -> bool {
        ["HyprFiles : ", "HyprTerm : "]
            .iter()
            .any(|a| l.fonction.starts_with(a))
    }

    /// Les paquets d'une colonne de la table pour ce bureau, hors de ceux
    /// toujours là et de ceux des applications autonomes.
    fn paquets(
        bureau: &str,
        col: impl Fn(&Ligne) -> &'static str,
    ) -> std::collections::BTreeSet<String> {
        table()
            .iter()
            .filter(|l| l.bureau == "tous" || l.bureau == bureau)
            .filter(|l| !d_une_application(l))
            .map(col)
            .filter(|p| !TOUJOURS_LÀ.contains(p))
            .map(str::to_string)
            .collect()
    }

    /// Un nom de paquet tel que l'écrit un fichier de paquet : sans la raison
    /// (« paquet: raison »), ni la contrainte de version, alternatives sans
    /// espaces (`a | b` → `a|b`).
    fn nom_de_paquet(entrée: &str) -> String {
        let e = entrée.trim().trim_matches(|c| c == '"' || c == '\'');
        let e = e.split(": ").next().unwrap_or(e);
        let e = e.split(" (").next().unwrap_or(e);
        let e = e.split(">=").next().unwrap_or(e);
        e.split('|').map(str::trim).collect::<Vec<_>>().join("|")
    }

    /// Les entrées d'un tableau bash du PKGBUILD (`nom=( … )`).
    fn tableau_pkgbuild(texte: &str, nom: &str) -> Vec<String> {
        let début = texte
            .find(&format!("\n{nom}=("))
            .unwrap_or_else(|| panic!("PKGBUILD : {nom} introuvable"));
        let reste = &texte[début + nom.len() + 3..];
        let fin = reste.find("\n)").expect("PKGBUILD : tableau non fermé");
        let mut v = Vec::new();
        let mut it = reste[..fin].split('\'');
        it.next();
        while let Some(x) = it.next() {
            v.push(x.to_string());
            it.next();
        }
        v
    }

    /// Une liste de `overrides.<paquet>.<clé>` dans le gabarit de nfpm.
    fn liste_nfpm(texte: &str, paquet: &str, clé: &str) -> Vec<String> {
        let mut dans_overrides = false;
        let mut dans_paquet = false;
        let mut dans_clé = false;
        let mut v = Vec::new();
        for ligne in texte.lines() {
            if ligne.trim_start().starts_with('#') || ligne.trim().is_empty() {
                continue;
            }
            let retrait = ligne.len() - ligne.trim_start().len();
            match retrait {
                0 => dans_overrides = ligne == "overrides:",
                2 => dans_paquet = dans_overrides && ligne.trim() == format!("{paquet}:"),
                4 => dans_clé = dans_paquet && ligne.trim() == format!("{clé}:"),
                _ if dans_clé => {
                    if let Some(x) = ligne.trim().strip_prefix("- ") {
                        v.push(x.to_string());
                    }
                }
                _ => {}
            }
        }
        v
    }

    fn noms(v: &[String]) -> std::collections::BTreeSet<String> {
        v.iter().map(|x| nom_de_paquet(x)).collect()
    }

    /// `requis` ∪ `proposés` couvre la colonne, et `proposés` ne nomme rien
    /// d'autre que la colonne et les applications autonomes, toutes nommées.
    fn concorde(
        quoi: &str,
        colonne: &std::collections::BTreeSet<String>,
        requis: &std::collections::BTreeSet<String>,
        proposés: &std::collections::BTreeSet<String>,
    ) {
        let absents: Vec<_> = colonne
            .iter()
            .filter(|p| !requis.contains(*p) && !proposés.contains(*p))
            .collect();
        assert!(
            absents.is_empty(),
            "{quoi} : paquets de packaging/dependances.tsv absents : {absents:?}"
        );
        let applis: std::collections::BTreeSet<&str> =
            include_str!("../packaging/applications.tsv")
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split('\t').next())
                .collect();
        for a in &applis {
            assert!(proposés.contains(*a), "{quoi} : {a} n'est pas suggéré");
        }
        let inconnus: Vec<_> = proposés
            .iter()
            .filter(|p| !colonne.contains(*p) && !applis.contains(p.as_str()))
            .collect();
        assert!(
            inconnus.is_empty(),
            "{quoi} : paquets absents de packaging/dependances.tsv : {inconnus:?}"
        );
    }

    /// MLG-463 : HyprFiles, installable seul, propose les outils de
    /// l'aperçu qu'il partage avec le Coup d'œil (crate `hyprdesk-preview`) :
    /// chaque ligne « Coup d'œil » de la table a son paquet Arch dans les
    /// optdepends de `packaging/hyprfiles/PKGBUILD`.
    /// De même dans sa fonction du PKGBUILD de hyprdesk, avec ses propres
    /// lignes (« HyprFiles : »).
    #[test]
    fn hyprfiles_propose_les_outils_de_l_apercu() {
        let seul = include_str!("../packaging/hyprfiles/PKGBUILD");
        let commun = include_str!("../packaging/arch/PKGBUILD");
        let commun = commun.split_once("\npackage_hyprfiles() {").unwrap().1;
        let commun = commun[..commun.find("\n}").unwrap()].replace("\n  ", "\n");
        for (quoi, pkgbuild, préfixes) in [
            ("packaging/hyprfiles/PKGBUILD", seul, &["Coup d'œil :"][..]),
            (
                "packaging/arch/PKGBUILD",
                commun.as_str(),
                &["Coup d'œil :", "HyprFiles :"][..],
            ),
        ] {
            let proposés = noms(&tableau_pkgbuild(pkgbuild, "optdepends"));
            let outils: Vec<&str> = table()
                .into_iter()
                .filter(|l| préfixes.iter().any(|p| l.fonction.contains(p)))
                .map(|l| l.arch)
                .collect();
            assert!(outils.len() >= 5, "lignes « Coup d'œil » : {outils:?}");
            for paquet in outils {
                assert!(
                    proposés.contains(paquet),
                    "{quoi} : {paquet} absent des optdepends"
                );
            }
        }
    }

    #[test]
    fn les_paquets_suivent_la_table() {
        let pkgbuild = include_str!("../packaging/arch/PKGBUILD");
        let srcinfo = include_str!("../packaging/arch/.SRCINFO");
        let nfpm = include_str!("../packaging/nfpm.yaml.in");
        let arch = paquets("hyprdesk", |l| l.arch);
        let deb = paquets("hyprdesk", |l| l.deb);
        let rpm = paquets("hyprdesk", |l| l.rpm);
        // Une colonne openSUSE lisible : rien d'autre à comparer (le rpm de
        // nfpm porte les noms de Fedora).
        assert!(!paquets("hyprdesk", |l| l.suse).is_empty());

        let opt = tableau_pkgbuild(pkgbuild, "optdepends");
        concorde(
            "PKGBUILD",
            &arch,
            &noms(&tableau_pkgbuild(pkgbuild, "depends")),
            &noms(&opt),
        );
        // .SRCINFO reprend les optdepends du PKGBUILD, à la lettre.
        // Ceux de hyprdesk : avant la première application (« pkgname = »).
        let src: Vec<String> = srcinfo
            .split("\npkgname = ")
            .next()
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("\toptdepends = "))
            .map(str::to_string)
            .collect();
        assert_eq!(src, opt, ".SRCINFO : optdepends différents du PKGBUILD");
        concorde(
            "nfpm archlinux",
            &arch,
            &noms(&liste_nfpm(nfpm, "archlinux", "depends")),
            &noms(&liste_nfpm(nfpm, "archlinux", "suggests")),
        );
        for (paquet, colonne) in [("deb", &deb), ("rpm", &rpm)] {
            let mut proposés = noms(&liste_nfpm(nfpm, paquet, "recommends"));
            proposés.extend(noms(&liste_nfpm(nfpm, paquet, "suggests")));
            assert!(!proposés.is_empty(), "nfpm {paquet} : liste illisible");
            concorde(
                &format!("nfpm {paquet}"),
                colonne,
                &noms(&liste_nfpm(nfpm, paquet, "depends")),
                &proposés,
            );
        }
    }

    /// Le paquet kinesis_desktop (MLG-793) : ses dépendances sont celles de
    /// hyprdesk sans celles d'Hyprland, plus les siennes. Les listes viennent
    /// de `surcharges.sh`, que lance scripts/package.sh.
    #[test]
    fn kinesis_desktop_ne_depend_pas_d_hyprland() {
        let o = std::process::Command::new("bash")
            .arg("packaging/kinesis_desktop/surcharges.sh")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let texte = String::from_utf8(o.stdout).unwrap();
        for (format, colonne) in [
            ("archlinux", paquets("kinesis_desktop", |l| l.arch)),
            ("deb", paquets("kinesis_desktop", |l| l.deb)),
            ("rpm", paquets("kinesis_desktop", |l| l.rpm)),
        ] {
            let requis = noms(&liste_nfpm(&texte, format, "depends"));
            let mut proposés = noms(&liste_nfpm(&texte, format, "recommends"));
            proposés.extend(noms(&liste_nfpm(&texte, format, "suggests")));
            concorde(
                &format!("kinesis_desktop {format}"),
                &colonne,
                &requis,
                &proposés,
            );
            for p in ["hyprland", "xdg-desktop-portal-hyprland", "hyprsunset"] {
                assert!(
                    !requis.contains(p) && !proposés.contains(p),
                    "{format} : {p}"
                );
            }
            assert!(proposés.contains("xdg-desktop-portal-wlr"), "{format}");
            // Tout ce que hyprdesk requiert, sauf Hyprland ; et logind, que
            // hyprdesk recommande et dont Kinesis reçoit l'écran.
            let nfpm = include_str!("../packaging/nfpm.yaml.in");
            let mut siens = noms(&liste_nfpm(nfpm, format, "depends"));
            siens.remove("hyprland");
            if format == "deb" {
                let recommandés = noms(&liste_nfpm(nfpm, format, "recommends"));
                siens.extend(recommandés.into_iter().filter(|p| p.contains("logind")));
            }
            assert_eq!(requis, siens, "{format} : depends");
        }
        assert!(!texte.contains("Hyprland"), "{texte}");
    }

    /// MLG-645 : les programmes des widgets Réseau, Bluetooth et énergie, que
    /// l'installation propose cochés (`HYPRDESK_WIDGET_DEPS` de deps.sh), sont
    /// recommandés, donc installés d'office, par les paquets deb et rpm.
    #[test]
    fn les_programmes_des_widgets_sont_recommandes() {
        let deps = include_str!("../scripts/deps.sh");
        let nfpm = include_str!("../packaging/nfpm.yaml.in");
        let liste = deps
            .lines()
            .find_map(|l| l.strip_prefix("HYPRDESK_WIDGET_DEPS=\""))
            .and_then(|l| l.strip_suffix('"'))
            .expect("deps.sh : HYPRDESK_WIDGET_DEPS introuvable");
        let deb = noms(&liste_nfpm(nfpm, "deb", "recommends"));
        let rpm = noms(&liste_nfpm(nfpm, "rpm", "recommends"));
        let t = table();
        for nom in liste.split(' ') {
            let l = t
                .iter()
                .find(|l| l.nom == nom)
                .unwrap_or_else(|| panic!("{nom} : absent de packaging/dependances.tsv"));
            assert_eq!(l.rôle, "facultatif", "{nom} : rôle");
            assert!(
                deb.contains(l.deb),
                "{nom} : {} non recommandé (deb)",
                l.deb
            );
            assert!(
                rpm.contains(l.rpm),
                "{nom} : {} non recommandé (rpm)",
                l.rpm
            );
        }
    }

    #[test]
    fn nom_de_paquet_lu_des_fichiers() {
        assert_eq!(nom_de_paquet("'greetd: full desktop mode'"), "greetd");
        assert_eq!(
            nom_de_paquet("\"firefox-esr | firefox\""),
            "firefox-esr|firefox"
        );
        assert_eq!(nom_de_paquet("\"libc6 (>= @GLIBC@)\""), "libc6");
        assert_eq!(nom_de_paquet("\"glibc>=@GLIBC@\""), "glibc");
        assert_eq!(nom_de_paquet("\"mpv: Coup d'œil, lecture : sons\""), "mpv");
    }
}
