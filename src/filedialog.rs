//! Dialogue de fichiers unique (MLG-368) : un même dialogue d'ouverture et
//! d'enregistrement pour toutes les applications, celui d'une implémentation
//! du portail `xdg-desktop-portal` (FileChooser) choisie dans Réglages →
//! Applications (`file_dialog = "gtk" | "kde" | "gnome" | "hyprdesk"`,
//! `"none"` : chaque application garde le sien). « hyprdesk » est la carte de
//! hyprdesk (MLG-380, `filechooser`) : le portail l'appelle par le socle
//! `hyprdesk-portal`, avec gtk en repli (`hyprdesk;gtk`). C'est le défaut
//! (MLG-418, hyprdesk par défaut pour ce qu'il sert de freedesktop) : sans
//! choix, à la première installation comme sur une installation existante ;
//! une valeur posée reste ([`choice`], [`settle_default`]).
//!
//! Ce que le choix pose :
//!
//! - **le portail** : `~/.config/xdg-desktop-portal/hyprdesk-portals.conf`
//!   (préférences de la session hyprdesk, MLG-382), où la ligne
//!   `org.freedesktop.impl.portal.FileChooser=<implémentation>` s'ajoute aux
//!   préférences en place (celles du système quand le fichier n'existe pas),
//!   puis le service du portail est relancé ; le fichier `hyprland-portals.conf`
//!   n'est plus touché — la valeur qu'il portait part dans le fichier de
//!   hyprdesk au démarrage ([`reprise`]) ;
//! - **GTK** : `GTK_USE_PORTAL=1` (GTK 3) et `GDK_DEBUG=portals` (GTK 4),
//!   dans `env.lua` ([`env_vars`]) : valent pour les applications lancées
//!   ensuite ;
//! - **Qt** : le thème de plateforme `xdgdesktopportal` (`env.lua`) quand
//!   aucun n'est réglé ; avec qt5ct ou qt6ct, leur « dialogues standard »
//!   (`standard_dialogs=xdgdesktopportal`) ; un autre thème de plateforme
//!   (`kde`…) est laissé et le dit ([`qt_plan`]) ;
//! - **Electron et Chromium** : le drapeau [`PORTAL_FLAG`] dans les
//!   fichiers `*-flags.conf` des programmes présents ;
//! - **les signets** : ceux du gestionnaire de fichiers rejoignent ceux du
//!   dialogue choisi (`~/.config/gtk-3.0/bookmarks` pour GTK et GNOME,
//!   `~/.local/share/user-places.xbel` pour KDE).
//!
//! Avant la première écriture d'un fichier existant, sa copie va dans
//! `<fichier>.avant-hyprdesk.bak`. Revenir à « chaque application » remet le
//! fichier du portail d'avant (ou retire celui de hyprdesk), la valeur de
//! qt5/6ct d'avant, et retire le drapeau ; les signets ajoutés restent.
//!
//! Un choix n'est écrit que si l'implémentation sert vraiment le dialogue
//! sur le bus (MLG-408, [`verifier`]) : celle de GNOME ne le sert que dans
//! une session GNOME, bien que son `.portal` le déclare. Le fichier du
//! portail suit le réglage ([`accorder`]), jamais une valeur reprise.
//!
//! `hyprdesk doctor` dit si le portail répond, si l'implémentation choisie
//! sert le dialogue, et à laquelle le portail en cours le confiera, d'après
//! le fichier de préférences qu'il lit pour son XDG_CURRENT_DESKTOP
//! ([`rapport`]).

use std::path::{Path, PathBuf};

/// Interface des implémentations du dialogue de fichiers.
pub const FILECHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
/// Drapeau d'Electron et de Chromium : dialogue du portail dès sa version 3
/// (celle qui sait le dossier de départ), sinon le leur.
pub const PORTAL_FLAG: &str = "--xdg-portal-required-version=3";
/// Première ligne du fichier du portail quand hyprdesk l'a écrit.
const MARK: &str = "# hyprdesk : dialogue de fichiers (Réglages → Applications)";
const BAK: &str = ".avant-hyprdesk.bak";
const QT_SECTION: &str = "Appearance";
const QT_KEY: &str = "standard_dialogs";
const QT_PORTAL: &str = "xdgdesktopportal";
/// Préférences du portail livrées pour le bureau hyprdesk (MLG-382), le
/// contenu du fichier système (`assets/hyprdesk-portals.conf`, dont un test
/// garantit l'égalité) : le partage d'écran (relayé par le socle, MLG-429),
/// la capture d'écran et les raccourcis globaux vont à hyprdesk, hyprland
/// en repli ;
/// l'impression (MLG-425), l'ajout d'un lanceur (MLG-430), le partage du
/// nom et de l'avatar (MLG-426), l'accès aux périphériques USB (MLG-433)
/// et le contrôle à distance (MLG-429) à hyprdesk, gtk en repli ; le reste à gtk. Sert de base quand le fichier système n'est pas encore posé.
const PORTE_SYSTEM: &str = r"# Préférences du portail pour le bureau hyprdesk (MLG-382) : le partage
# d'écran reste à hyprland ; le reste à gtk, dialogue de fichiers compris (le
# choix de Réglages → Applications écrit la copie de l'utilisateur,
# ~/.config/xdg-desktop-portal/). Les interfaces servies par hyprdesk lui
# reviennent avec son backend : le fond d'écran (MLG-385), l'inhibition de
# veille (MLG-386), l'arrière-plan des applications (MLG-387), les
# permissions et le choix d'application (MLG-388), l'impression (MLG-425),
# l'ajout d'un lanceur d'application (MLG-430), le partage du nom et de
# l'avatar (MLG-426), l'accès aux périphériques USB (MLG-433), gtk en repli
# (il ne sert pas Usb) ; la capture d'écran et la pipette (MLG-427), les raccourcis
# globaux des applications (MLG-431), hyprland en repli. Le partage d'écran
# et le contrôle à distance (MLG-429) : le socle sert RemoteDesktop (gtk en
# repli, qui ne le sert pas) et relaie ScreenCast à hyprland, qui garde le
# flux et reste en repli.
[preferred]
default=gtk
org.freedesktop.impl.portal.ScreenCast=hyprdesk;hyprland
org.freedesktop.impl.portal.Screenshot=hyprdesk;hyprland
org.freedesktop.impl.portal.GlobalShortcuts=hyprdesk;hyprland
org.freedesktop.impl.portal.Wallpaper=hyprdesk
org.freedesktop.impl.portal.Inhibit=hyprdesk
org.freedesktop.impl.portal.Background=hyprdesk
org.freedesktop.impl.portal.Access=hyprdesk;gtk
org.freedesktop.impl.portal.AppChooser=hyprdesk;gtk
org.freedesktop.impl.portal.Print=hyprdesk;gtk
org.freedesktop.impl.portal.DynamicLauncher=hyprdesk;gtk
org.freedesktop.impl.portal.Account=hyprdesk;gtk
org.freedesktop.impl.portal.Usb=hyprdesk;gtk
org.freedesktop.impl.portal.RemoteDesktop=hyprdesk;gtk
";

/// Fichiers de drapeaux (`~/.config/<fichier>`) et programmes qui les lisent.
const FLAG_FILES: &[(&str, &[&str])] = &[
    ("electron-flags.conf", &["electron"]),
    ("chromium-flags.conf", &["chromium"]),
    ("chrome-flags.conf", &["google-chrome-stable"]),
    ("brave-flags.conf", &["brave"]),
    ("code-flags.conf", &["code"]),
    ("codium-flags.conf", &["codium"]),
];

/// Implémentation du portail qui dessine le dialogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Gtk,
    Kde,
    Gnome,
    /// La carte de hyprdesk (MLG-380), servie par le socle `hyprdesk-portal`.
    Hyprdesk,
}

impl Backend {
    pub const ALL: [Backend; 4] = [
        Backend::Gtk,
        Backend::Kde,
        Backend::Gnome,
        Backend::Hyprdesk,
    ];

    /// Valeur de `file_dialog`, et nom du fichier `<id>.portal`.
    pub fn id(self) -> &'static str {
        match self {
            Backend::Gtk => "gtk",
            Backend::Kde => "kde",
            Backend::Gnome => "gnome",
            Backend::Hyprdesk => crate::filechooser::PORTAL_ID,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backend::Gtk => "GTK",
            Backend::Kde => "KDE",
            Backend::Gnome => "GNOME",
            Backend::Hyprdesk => "hyprdesk",
        }
    }

    /// Paquet qui le fournit (Arch Linux).
    pub fn package(self) -> &'static str {
        match self {
            Backend::Gtk => "xdg-desktop-portal-gtk",
            Backend::Kde => "xdg-desktop-portal-kde",
            Backend::Gnome => "xdg-desktop-portal-gnome",
            Backend::Hyprdesk => "hyprdesk",
        }
    }

    /// Ce que la ligne du dialogue des préférences du portail désigne : la
    /// carte de hyprdesk a gtk en repli (portail sans `hyprdesk.portal` qui
    /// la déclare), les autres sont seules.
    pub fn conf_value(self) -> &'static str {
        match self {
            Backend::Hyprdesk => "hyprdesk;gtk",
            b => b.id(),
        }
    }

    /// Son nom sur le bus de session.
    pub fn bus_name(self) -> String {
        format!("org.freedesktop.impl.portal.desktop.{}", self.id())
    }

    pub fn from_id(s: &str) -> Option<Backend> {
        Backend::ALL.into_iter().find(|b| b.id() == s.trim())
    }

    /// Les signets de ce dialogue sont ceux de KDE (`user-places.xbel`).
    fn kde_places(self) -> bool {
        self == Backend::Kde
    }
}

/// Valeur de `file_dialog` pour « chaque application garde le sien ».
pub const NONE: &str = "none";

/// Le choix réglé (`file_dialog`) : `None` pour « chaque application »
/// ([`NONE`]) ; sans valeur, hyprdesk, le défaut (MLG-418).
pub fn choice(value: &str) -> Option<Backend> {
    match value.trim() {
        "" => Some(DEFAULT),
        NONE => None,
        v => Backend::from_id(v),
    }
}

/// Le dialogue sans choix fait : celui de hyprdesk, gtk en repli tant
/// qu'aucun `hyprdesk.portal` ne le déclare (MLG-418).
pub const DEFAULT: Backend = Backend::Hyprdesk;

/// Valeur de `file_dialog` acceptée : vide (défaut), [`NONE`] ou une
/// implémentation.
pub fn valid(value: &str) -> bool {
    matches!(value.trim(), "" | NONE) || Backend::from_id(value).is_some()
}

/// Valeur à écrire pour le choix `b` (Réglages, `config set`) : un choix
/// explicite, « chaque application » compris, n'est jamais repris par le
/// défaut.
pub fn value_of(b: Option<Backend>) -> String {
    b.map_or(NONE, Backend::id).to_string()
}

/// La ligne qui dit que le défaut est en jeu (aucun choix fait).
pub fn default_line(value: &str) -> Option<String> {
    value.trim().is_empty().then(|| {
        crate::tr!(
            "réglage : {l} par défaut (aucun choix fait)",
            l = DEFAULT.label()
        )
    })
}

/// Défaut sans choix (MLG-418), une seule fois par `mark` (dossier d'état
/// `state`) : tant que `file_dialog` n'a pas de valeur, le défaut est posé en
/// entier ([`apply`] : portail, GTK, Qt, Electron), comme un choix fait dans
/// Réglages. Au démarrage suivant, seul le fichier du portail est tenu
/// d'accord ([`accorder`]). Rend le message à signaler.
pub fn settle_default(
    roots: &Roots,
    state: &Path,
    mark: &str,
    value: &str,
    qt_theme: Option<&str>,
) -> Result<Option<String>, String> {
    let mark = state.join(mark);
    if mark.exists() || !value.trim().is_empty() {
        return Ok(None);
    }
    // Un fichier du portail écrit par l'utilisateur vaut un choix : laissé.
    let conf = std::fs::read_to_string(roots.portals_conf()).ok();
    let done = if conf.is_some_and(|t| !t.starts_with(MARK)) {
        Vec::new()
    } else {
        apply(roots, Some(DEFAULT), qt_theme)?
    };
    std::fs::create_dir_all(state).map_err(|e| format!("{} : {e}", state.display()))?;
    std::fs::write(&mark, "").map_err(|e| format!("{} : {e}", mark.display()))?;
    Ok((!done.is_empty()).then(|| {
        crate::tr!(
            "dialogue de fichiers : {l} par défaut ({d})",
            l = DEFAULT.label(),
            d = done.join(", ")
        )
    }))
}

/// Où sont les fichiers en jeu (les tests en prennent d'autres).
#[derive(Debug, Clone)]
pub struct Roots {
    /// `$XDG_CONFIG_HOME` ou `~/.config`.
    pub config: PathBuf,
    /// `$XDG_CONFIG_DIRS` (défaut : `/etc/xdg`).
    pub config_dirs: Vec<PathBuf>,
    /// `$XDG_DATA_HOME` ou `~/.local/share`.
    pub data: PathBuf,
    /// `$XDG_DATA_DIRS` (défaut : `/usr/local/share:/usr/share`).
    pub data_dirs: Vec<PathBuf>,
    /// Dossier du système : `/usr/share/xdg-desktop-portal`.
    pub system: PathBuf,
}

impl Roots {
    pub fn from_env() -> Roots {
        Roots::from_vars(|k| std::env::var(k).ok())
    }

    /// Les mêmes dossiers d'après un autre environnement : celui du portail
    /// en cours (MLG-408), qui n'est pas forcément celui de hyprdesk.
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Roots {
        let home = PathBuf::from(get("HOME").unwrap_or_default());
        let dir = |var: &str, rel: &str| {
            get(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(rel))
        };
        let dirs = |var: &str, defaut: &str| {
            get(var)
                .unwrap_or_else(|| defaut.to_string())
                .split(':')
                .filter(|d| !d.is_empty())
                .map(PathBuf::from)
                .collect()
        };
        Roots {
            config: dir("XDG_CONFIG_HOME", ".config"),
            config_dirs: dirs("XDG_CONFIG_DIRS", "/etc/xdg"),
            data: dir("XDG_DATA_HOME", ".local/share"),
            data_dirs: dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share"),
            system: PathBuf::from("/usr/share/xdg-desktop-portal"),
        }
    }

    /// Dossiers des fichiers `.portal`, dans l'ordre où le portail les lit :
    /// celui de l'utilisateur, ceux de `$XDG_DATA_DIRS`, puis le dossier du
    /// système s'il n'en fait pas partie.
    pub fn portal_dirs(&self) -> Vec<PathBuf> {
        let mut out = vec![self.data.join("xdg-desktop-portal").join("portals")];
        out.extend(
            self.data_dirs
                .iter()
                .map(|d| d.join("xdg-desktop-portal").join("portals")),
        );
        let system = self.system.join("portals");
        if !out.contains(&system) {
            out.push(system);
        }
        out.dedup();
        out
    }

    /// Préférences du portail pour la session hyprdesk (MLG-382).
    pub fn portals_conf(&self) -> PathBuf {
        self.config
            .join("xdg-desktop-portal")
            .join("hyprdesk-portals.conf")
    }

    /// Le fichier de hyprland, écrit par les versions d'avant MLG-382 :
    /// repris au démarrage ([`reprise`]), plus jamais touché.
    pub fn ancien_conf(&self) -> PathBuf {
        self.config
            .join("xdg-desktop-portal")
            .join("hyprland-portals.conf")
    }

    fn system_conf(&self) -> PathBuf {
        self.system.join("hyprdesk-portals.conf")
    }

    /// Les dossiers que le portail parcourt pour ses préférences, dans son
    /// ordre : configuration de l'utilisateur, configuration du système,
    /// données de l'utilisateur, données du système, dossier système.
    fn dirs_de_conf(&self) -> Vec<PathBuf> {
        let mut v = vec![self.config.join("xdg-desktop-portal")];
        v.extend(
            self.config_dirs
                .iter()
                .map(|d| d.join("xdg-desktop-portal")),
        );
        v.push(self.data.join("xdg-desktop-portal"));
        v.extend(self.data_dirs.iter().map(|d| d.join("xdg-desktop-portal")));
        v.push(self.system.clone());
        v
    }

    pub fn gtk_bookmarks(&self) -> PathBuf {
        self.config.join("gtk-3.0").join("bookmarks")
    }

    pub fn kde_places(&self) -> PathBuf {
        self.data.join("user-places.xbel")
    }

    fn qt_confs(&self) -> [PathBuf; 2] {
        [
            self.config.join("qt5ct").join("qt5ct.conf"),
            self.config.join("qt6ct").join("qt6ct.conf"),
        ]
    }
}

// --- Implémentations installées ---------------------------------------------

/// Interfaces déclarées par un fichier `.portal` (`Interfaces=a;b;`).
pub fn portal_interfaces(content: &str) -> Vec<&str> {
    content
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Interfaces="))
        .flat_map(|v| v.split(';'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Les implémentations installées qui savent dessiner le dialogue.
///
/// Le portail (1.18 et suivants) lit les fichiers `.portal` dans
/// `$XDG_DATA_HOME/xdg-desktop-portal/portals`, puis dans chaque dossier de
/// `$XDG_DATA_DIRS`, le premier fichier d'un nom l'emportant : la copie de
/// l'utilisateur que pose `install.sh` depuis les sources suffit, sans geste
/// root ni release (MLG-380).
pub fn installed(roots: &Roots) -> Vec<Backend> {
    Backend::ALL
        .into_iter()
        .filter(|b| {
            portal_file_of(roots, b.id()).is_some_and(|p| {
                std::fs::read_to_string(p)
                    .is_ok_and(|c| portal_interfaces(&c).contains(&FILECHOOSER))
            })
        })
        .collect()
}

/// Le fichier `<id>.portal` que le portail retient : le premier trouvé dans
/// l'ordre de [`Roots::portal_dirs`].
pub fn portal_file_of(roots: &Roots, id: &str) -> Option<PathBuf> {
    roots
        .portal_dirs()
        .into_iter()
        .map(|d| d.join(format!("{id}.portal")))
        .find(|p| p.is_file())
}

// --- Implémentations qui servent vraiment le dialogue (MLG-408) --------------
//
// Un fichier `.portal` peut déclarer FileChooser sans que l'implémentation
// le serve : xdg-desktop-portal-gnome ne l'expose que dans une session
// GNOME. Le portail la choisit pourtant sur la foi du `.portal`, et chaque
// appel échoue (« No such interface ») : Ctrl+O sans effet.

/// Pourquoi un choix du dialogue est refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    /// Aucun `.portal` qui déclare le dialogue.
    NonInstalle,
    /// Rien ne répond sous son nom sur le bus.
    Muet,
    /// Répond, mais n'expose pas l'interface du dialogue.
    SansDialogue,
}

/// La sortie de `busctl introspect` liste l'interface du dialogue.
pub fn expose_dialogue(introspection: &str) -> bool {
    introspection.lines().any(|l| {
        let mut w = l.split_whitespace();
        w.next() == Some(FILECHOOSER) && w.next() == Some("interface")
    })
}

/// Le choix `b` tient-il ? `introspection` : ce que l'implémentation
/// expose sur le bus (`None` : elle ne répond pas).
pub fn verdict(
    installed: &[Backend],
    b: Backend,
    introspection: Option<&str>,
) -> Result<(), Refus> {
    if !installed.contains(&b) {
        return Err(Refus::NonInstalle);
    }
    match introspection {
        None => Err(Refus::Muet),
        Some(i) if !expose_dialogue(i) => Err(Refus::SansDialogue),
        Some(_) => Ok(()),
    }
}

/// La raison d'un refus, à dire (Réglages, `config set`, `doctor`).
pub fn refus_texte(b: Backend, r: Refus, desktops: &[String]) -> String {
    match r {
        // Le `.portal` du système (geste root du paquet) ne la déclare pas
        // encore : la carte vient avec la release qui le pose.
        Refus::NonInstalle if b == Backend::Hyprdesk => crate::i18n::tr(
            "dialogue hyprdesk : prêt, mais aucun hyprdesk.portal ne le déclare (relancer scripts/install.sh, ou attendre la prochaine version de hyprdesk)",
        )
        .to_string(),
        Refus::Muet if b == Backend::Hyprdesk => crate::i18n::tr(
            "dialogue hyprdesk : hyprdesk-portal ne répond pas sur le bus (réinstallation ?)",
        )
        .to_string(),
        Refus::NonInstalle => crate::tr!(
            "dialogue {l} : non installé (paquet {p})",
            l = b.label(),
            p = b.package()
        ),
        Refus::Muet => crate::tr!(
            "dialogue {l} : installé, ne répond pas sur le bus",
            l = b.label()
        ),
        Refus::SansDialogue
            if b == Backend::Gnome && !desktops.iter().any(|d| d.eq_ignore_ascii_case("gnome")) =>
        {
            crate::tr!(
                "dialogue {l} : indisponible hors de GNOME (il n'y sert pas le dialogue de fichiers)",
                l = b.label()
            )
        }
        Refus::SansDialogue => crate::tr!(
            "dialogue {l} : ne sert pas le dialogue de fichiers (FileChooser absent du bus)",
            l = b.label()
        ),
    }
}

/// Ce que `bus` expose sous l'objet du portail (démarré au besoin par le
/// bus) ; `None` s'il ne répond pas.
fn introspect(bus: &str) -> Option<String> {
    busctl(&["introspect", bus, "/org/freedesktop/portal/desktop"])
}

/// Sonde le choix `b` sur le bus de la session. Sans `busctl`, le `.portal`
/// fait foi.
pub fn sonder(installed: &[Backend], b: Backend) -> Result<(), Refus> {
    if installed.contains(&b) && !crate::apptheme::in_path("busctl") {
        return Ok(());
    }
    verdict(installed, b, introspect(&b.bus_name()).as_deref())
}

/// Avant d'écrire un choix (Réglages, `config set file_dialog`) : la raison
/// du refus si `b` ne servirait pas le dialogue.
pub fn verifier(b: Backend) -> Result<(), String> {
    sonder(&installed(&Roots::from_env()), b)
        .map_err(|r| refus_texte(b, r, &crate::autostart::current_desktops()))
}

/// Une implémentation du portail, d'après son fichier `<nom>.portal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portail {
    pub nom: String,
    pub bus: String,
    pub interfaces: Vec<String>,
    pub use_in: Vec<String>,
}

impl Portail {
    pub fn lire(nom: &str, content: &str) -> Portail {
        let liste = |cle: &str| {
            ini_get(content, "portal", cle)
                .unwrap_or_default()
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect::<Vec<_>>()
        };
        Portail {
            nom: nom.to_string(),
            bus: ini_get(content, "portal", "DBusName").unwrap_or_default(),
            interfaces: liste("Interfaces"),
            use_in: liste("UseIn"),
        }
    }

    /// Le `.portal` déclare `iface`.
    pub fn sait(&self, iface: &str) -> bool {
        self.interfaces.iter().any(|i| i == iface)
    }

    #[cfg(test)]
    fn sait_le_dialogue(&self) -> bool {
        self.sait(FILECHOOSER)
    }
}

/// Les implémentations que le portail connaît, par nom : les fichiers
/// `.portal` de [`Roots::portal_dirs`], le premier d'un nom l'emportant
/// (copie de l'utilisateur comprise, MLG-380).
pub fn portails(roots: &Roots) -> Vec<Portail> {
    let mut vus = std::collections::HashSet::new();
    let mut v: Vec<Portail> = roots
        .portal_dirs()
        .into_iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| vus.insert(e.file_name()))
        .filter_map(|e| {
            let p = e.path();
            let nom = p
                .file_name()?
                .to_str()?
                .strip_suffix(".portal")?
                .to_string();
            Some(Portail::lire(&nom, &std::fs::read_to_string(&p).ok()?))
        })
        .collect();
    v.sort_by(|a, b| a.nom.cmp(&b.nom));
    v
}

/// L'implémentation à laquelle le portail confiera le dialogue, dans
/// l'ordre de xdg-desktop-portal : ses préférences (`conf`, la ligne du
/// dialogue, sinon `default` ; « none » : aucune, « * » : la première qui
/// le déclare), sinon l'`UseIn` des `.portal` pour les bureaux déclarés,
/// en dernier recours gtk. Le portail ne regarde que le `.portal`.
pub fn backend_du_portail<'a>(
    conf: Option<&str>,
    portails: &'a [Portail],
    desktops: &[String],
) -> Option<&'a Portail> {
    implementation_du_portail(conf, portails, desktops, FILECHOOSER)
}

/// [`backend_du_portail`] pour une interface `iface` quelconque du portail
/// (MLG-419 : fond d'écran, inhibition de veille).
pub fn implementation_du_portail<'a>(
    conf: Option<&str>,
    portails: &'a [Portail],
    desktops: &[String],
    iface: &str,
) -> Option<&'a Portail> {
    let savent = || portails.iter().filter(|p| p.sait(iface));
    if let Some(v) = conf
        .and_then(|t| ini_get(t, "preferred", iface).or_else(|| ini_get(t, "preferred", "default")))
    {
        for n in v.split(';').map(str::trim).filter(|n| !n.is_empty()) {
            match n {
                "none" => return None,
                "*" => {
                    if let Some(p) = savent().next() {
                        return Some(p);
                    }
                }
                n => {
                    if let Some(p) = savent().find(|p| p.nom == n) {
                        return Some(p);
                    }
                }
            }
        }
    }
    for d in desktops {
        if let Some(p) = savent().find(|p| p.use_in.iter().any(|u| u.eq_ignore_ascii_case(d))) {
            return Some(p);
        }
    }
    savent().find(|p| p.nom == "gtk")
}

/// `NOM=valeur` séparés par des zéros (`/proc/<pid>/environ`).
pub fn parse_environ(raw: &[u8]) -> Vec<(String, String)> {
    raw.split(|c| *c == 0)
        .filter_map(|e| {
            let e = String::from_utf8_lossy(e);
            let (k, v) = e.split_once('=')?;
            Some((k.to_string(), v.to_string()))
        })
        .collect()
}

/// Bureaux déclarés d'une valeur de XDG_CURRENT_DESKTOP.
fn bureaux(v: &str) -> Vec<String> {
    v.split(':')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// Environnement du portail en cours (processus principal du service
/// `xdg-desktop-portal`) ; `None` s'il ne tourne pas.
pub fn portail_en_cours() -> Option<Vec<(String, String)>> {
    let out = std::process::Command::new("systemctl")
        .args([
            "--user",
            "show",
            "-p",
            "MainPID",
            "--value",
            "xdg-desktop-portal.service",
        ])
        .output()
        .ok()?;
    let pid: u32 = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .ok()
        .filter(|p| *p > 0)?;
    Some(parse_environ(
        &std::fs::read(format!("/proc/{pid}/environ")).ok()?,
    ))
}

// --- Préférences du portail ---------------------------------------------------

/// Préférences du portail avec le dialogue `b` : celles de `base` (le
/// fichier en place, ou celui du système), la ligne du dialogue remplacée ou
/// ajoutée en tête de `[preferred]`. Rejouée sur son résultat, ne change rien.
pub fn portals_conf(base: &str, b: Backend) -> String {
    let line = format!("{FILECHOOSER}={}", b.conf_value());
    // Préférences de hyprdesk : sa copie, celles du système qu'il livre, ou
    // rien (les siennes, intégrées).
    let nôtre = base.trim().is_empty()
        || base.starts_with(MARK)
        || base.contains("Préférences du portail pour le bureau hyprdesk");
    let mut out = vec![MARK.to_string()];
    let mut section = String::new();
    let mut placed = false;
    for l in base.lines() {
        let t = l.trim();
        if t == MARK {
            continue;
        }
        if t.starts_with('[') {
            section = t.to_string();
            out.push(l.to_string());
            if section == "[preferred]" && !placed {
                out.push(line.clone());
                placed = true;
            }
            continue;
        }
        if section == "[preferred]" && t.split('=').next().is_some_and(|k| k.trim() == FILECHOOSER)
        {
            continue;
        }
        out.push(l.to_string());
    }
    if !placed {
        out.push("[preferred]".into());
        out.extend(
            PORTE_SYSTEM
                .lines()
                .filter(|l| l.trim() != "[preferred]")
                .map(String::from),
        );
        out.push(line);
    }
    with_served(out, nôtre).join("\n") + "\n"
}

/// Interfaces du portail que hyprdesk sert lui-même (son socle
/// `hyprdesk-portal`) et qu'il prend par défaut (MLG-419) : le fond d'écran
/// (MLG-385), l'inhibition de veille (MLG-386), les permissions et le choix
/// d'application (MLG-388), l'impression (MLG-425), l'ajout d'un lanceur
/// (MLG-430), le partage du nom et de l'avatar (MLG-426), l'accès aux
/// périphériques USB (MLG-433 ; gtk ne le sert pas : personne sans
/// hyprdesk), le contrôle à distance (MLG-429 ; gtk ne le sert pas non
/// plus). gtk en repli, si `hyprdesk.portal` n'est pas posé.
pub const SERVED: [&str; 9] = [
    crate::portal_socle::WALLPAPER,
    crate::portal_socle::INHIBIT,
    crate::portal_access::ACCESS,
    crate::portal_appchooser::APP_CHOOSER,
    crate::portal_impression::PRINT,
    crate::portal_lanceur::DYNAMIC_LAUNCHER,
    crate::portal_compte::ACCOUNT,
    crate::portal_usb::USB,
    crate::portal_bureau_distant::REMOTE_DESKTOP,
];

/// Valeur des lignes de [`SERVED`].
const SERVED_VALUE: &str = "hyprdesk;gtk";

/// Interfaces servies par hyprdesk avec un autre repli que gtk : interface,
/// valeur, et l'ancienne valeur que les préférences livrées par hyprdesk
/// portaient. La capture d'écran et la pipette (MLG-427), les raccourcis
/// globaux des applications (MLG-431), le partage d'écran (MLG-429 : le
/// socle le relaie à xdph, pour l'écran du contrôle à distance) : hyprland
/// en repli, qui les servait seul jusque-là.
pub const SERVED_REPLI: [(&str, &str, &str); 3] = [
    (
        crate::portal_screenshot::SCREENSHOT,
        "hyprdesk;hyprland",
        "hyprland",
    ),
    (
        crate::portal_raccourcis::GLOBAL_SHORTCUTS,
        "hyprdesk;hyprland",
        "hyprland",
    ),
    (
        crate::portal_screencast::SCREENCAST,
        "hyprdesk;hyprland",
        "hyprland",
    ),
];

/// Les lignes de [`SERVED`] et de [`SERVED_REPLI`] absentes de
/// `[preferred]`, ajoutées après celle du dialogue : une copie écrite avant
/// MLG-385 confiait ces interfaces à `default`. Une ligne présente est un
/// choix, elle reste — sauf, dans des préférences écrites par hyprdesk
/// (`nôtre`), l'ancienne valeur qu'il y avait mise lui-même (Screenshot,
/// GlobalShortcuts à hyprland), qui passe à hyprdesk avec son repli.
fn with_served(mut out: Vec<String>, nôtre: bool) -> Vec<String> {
    if nôtre {
        let mut section = String::new();
        for l in out.iter_mut() {
            let t = l.trim().to_string();
            if t.starts_with('[') {
                section = t;
                continue;
            }
            if section != "[preferred]" {
                continue;
            }
            if let Some((k, v)) = t.split_once('=')
                && let Some((_, valeur, ancienne)) =
                    SERVED_REPLI.iter().find(|(i, _, _)| *i == k.trim())
                && v.trim() == *ancienne
            {
                *l = format!("{}={valeur}", k.trim());
            }
        }
    }
    let text = out.join("\n");
    let missing: Vec<String> = SERVED
        .iter()
        .map(|k| (*k, SERVED_VALUE))
        .chain(SERVED_REPLI.iter().map(|(k, v, _)| (*k, *v)))
        .filter(|(k, _)| ini_get(&text, "preferred", k).is_none())
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let at = out
        .iter()
        .position(|l| l.trim().starts_with(&format!("{FILECHOOSER}=")))
        .map(|i| i + 1)
        .unwrap_or(out.len());
    out.splice(at..at, missing);
    out
}

/// Implémentation du dialogue nommée par des préférences du portail.
pub fn chosen_in_conf(text: &str) -> Option<String> {
    ini_get(text, "preferred", FILECHOOSER)
}

/// Le fichier de préférences que le portail lit vraiment (MLG-382) : premier
/// existant dans l'ordre de xdg-desktop-portal — chaque dossier
/// ([`Roots::dirs_de_conf`]), chaque bureau déclaré (XDG_CURRENT_DESKTOP,
/// « hyprdesk » avant « Hyprland »), puis le fichier générique
/// `portals.conf`. Rien : le choix par défaut du portail (UseIn des
/// fichiers `.portal`).
pub fn conf_lu(roots: &Roots, desktops: &[String]) -> Option<PathBuf> {
    for dir in roots.dirs_de_conf() {
        for d in desktops {
            let p = dir.join(format!("{}-portals.conf", d.to_lowercase()));
            if p.is_file() {
                return Some(p);
            }
        }
        let p = dir.join("portals.conf");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Reprise (MLG-382) : le fichier hyprland-portals.conf écrit par les
/// versions d'avant redevient celui d'avant hyprdesk (sa copie
/// `.avant-hyprdesk.bak`, ou il saute) — hyprdesk ne le touche plus — et le
/// choix réglé (`setting`, `file_dialog`) part dans hyprdesk-portals.conf.
/// La valeur que portait l'ancien fichier n'est jamais reprise (MLG-408) :
/// elle a pu venir d'un essai, ou nommer une implémentation qui ne sert pas
/// le dialogue ; seul le réglage fait foi. Rien à faire si l'ancien fichier
/// n'est pas le nôtre. Rend le message à signaler.
pub fn reprise(roots: &Roots, setting: Option<Backend>) -> Result<Option<String>, String> {
    let conf = roots.portals_conf();
    let ancien = roots.ancien_conf();
    let Ok(texte) = std::fs::read_to_string(&ancien) else {
        return Ok(None);
    };
    if !texte.starts_with(MARK) {
        return Ok(None);
    }
    if let Some(b) = setting
        && !conf.exists()
    {
        let base = std::fs::read_to_string(roots.system_conf())
            .unwrap_or_else(|_| PORTE_SYSTEM.to_string());
        write(&conf, &portals_conf(&base, b))?;
    }
    clear_portal_conf(&ancien)?;
    Ok(Some(match setting {
        Some(_) => crate::tr!(
            "dialogue de fichiers repris de hyprland-portals.conf : {c}",
            c = conf.display()
        ),
        None => crate::i18n::tr(
            "hyprland-portals.conf rendu à hyprland (dialogue de fichiers : celui de chaque application)",
        )
        .to_string(),
    }))
}

/// Le fichier du portail suit le réglage (MLG-408) : le nôtre, quand il
/// désigne une autre implémentation que `setting` (reprise d'avant, copie
/// remise en place), est réécrit, ou retiré pour « chaque application ». Le
/// fichier de l'utilisateur reste à lui. Rend le message à signaler.
pub fn accorder(roots: &Roots, setting: Option<Backend>) -> Result<Option<String>, String> {
    let conf = roots.portals_conf();
    let texte = std::fs::read_to_string(&conf).ok();
    if texte.as_deref().is_some_and(|t| !t.starts_with(MARK)) {
        return Ok(None);
    }
    let dit = texte.as_deref().and_then(chosen_in_conf);
    let d_accord = dit.as_deref() == setting.map(Backend::conf_value);
    // D'accord sur le dialogue, notre copie peut encore manquer des
    // interfaces servies par hyprdesk (MLG-419) : elle est complétée.
    let complete = |t: &str| setting.is_none_or(|b| portals_conf(t, b) == t);
    if d_accord && texte.as_deref().is_none_or(complete) {
        return Ok(None);
    }
    let changed = match setting {
        Some(b) => {
            let base = texte
                .or_else(|| std::fs::read_to_string(roots.system_conf()).ok())
                .unwrap_or_else(|| PORTE_SYSTEM.to_string());
            write_portal(&conf, &portals_conf(&base, b))?
        }
        None => clear_portal_conf(&conf)?,
    };
    if !changed {
        return Ok(None);
    }
    relancer_portail();
    if d_accord {
        return Ok(Some(crate::tr!(
            "préférences du portail : interfaces servies par hyprdesk ajoutées ({c})",
            c = conf.display()
        )));
    }
    Ok(Some(crate::tr!(
        "dialogue de fichiers : {c} remis d'accord avec le réglage ({v})",
        c = conf.display(),
        v = setting
            .map(|b| b.label().to_string())
            .unwrap_or_else(|| crate::i18n::tr("celui de chaque application").to_string())
    )))
}

/// Le portail relit ses préférences (hors tests) : relancé après le socle,
/// sans demande en cours (MLG-439, [`crate::portal_relance`]).
fn relancer_portail() {
    crate::portal_relance::relancer_le_portail();
}

// --- Fichiers INI (qt5ct, qt6ct) -------------------------------------------

/// Valeur de `key` dans `[section]`.
pub fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let head = format!("[{section}]");
    let mut inside = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            inside = t == head;
            continue;
        }
        if inside
            && let Some((k, v)) = t.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// `key=value` dans `[section]` (section créée au besoin) ; `None` retire
/// la clé. Le reste du fichier est gardé tel quel.
pub fn ini_set(text: &str, section: &str, key: &str, value: Option<&str>) -> String {
    let head = format!("[{section}]");
    let mut out: Vec<String> = Vec::new();
    let mut inside = false;
    let mut done = false;
    let mut seen = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            if inside
                && !done
                && let Some(v) = value
            {
                out.push(format!("{key}={v}"));
                done = true;
            }
            inside = t == head;
            seen |= inside;
            out.push(l.to_string());
            continue;
        }
        if inside && t.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            if let Some(v) = value.filter(|_| !done) {
                out.push(format!("{key}={v}"));
            }
            done = true;
            continue;
        }
        out.push(l.to_string());
    }
    if let Some(v) = value.filter(|_| !done) {
        if !seen {
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(head);
        }
        out.push(format!("{key}={v}"));
    }
    out.join("\n") + "\n"
}

/// Ce que le choix fait pour les applications Qt, d'après leur thème de
/// plateforme (`QT_QPA_PLATFORMTHEME`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Qt {
    /// Aucun thème réglé : `xdgdesktopportal` dans `env.lua`.
    Env,
    /// qt5ct ou qt6ct : leurs « dialogues standard » passent au portail.
    Ct,
    /// Leur dialogue est déjà celui du portail ou celui qui est choisi.
    Already,
    /// Un autre thème garde son dialogue (son nom).
    Leave(String),
}

pub fn qt_plan(theme: Option<&str>, b: Backend) -> Qt {
    match theme.map(str::trim).unwrap_or("") {
        "" => Qt::Env,
        QT_PORTAL => Qt::Already,
        "qt5ct" | "qt6ct" => Qt::Ct,
        // Le thème de Plasma dessine le dialogue de KDE.
        "kde" if b == Backend::Kde => Qt::Already,
        other => Qt::Leave(other.to_string()),
    }
}

/// Variables d'environnement posées par `env.lua` pour le choix `b`. `get`
/// lit l'environnement de la session : une valeur déjà réglée ailleurs
/// n'est pas écrasée (sauf si c'est celle-ci).
pub fn env_vars(
    b: Option<Backend>,
    get: impl Fn(&str) -> Option<String>,
) -> Vec<(&'static str, &'static str)> {
    let Some(b) = b else {
        return Vec::new();
    };
    let free = |k: &str, v: &str| get(k).is_none_or(|cur| cur.trim().is_empty() || cur == v);
    let mut out = Vec::new();
    for (k, v) in [("GTK_USE_PORTAL", "1"), ("GDK_DEBUG", "portals")] {
        if free(k, v) {
            out.push((k, v));
        }
    }
    let qt = get("QT_QPA_PLATFORMTHEME");
    if matches!(qt_plan(qt.as_deref(), b), Qt::Env)
        || qt.as_deref().map(str::trim) == Some(QT_PORTAL)
    {
        out.push(("QT_QPA_PLATFORMTHEME", QT_PORTAL));
    }
    out
}

// --- Drapeaux d'Electron et de Chromium -------------------------------------

/// `text` avec le drapeau du portail (une ligne par drapeau, comme les
/// lisent les lanceurs d'Arch).
pub fn flags_add(text: &str) -> String {
    if text.lines().any(|l| l.trim() == PORTAL_FLAG) {
        return text.to_string();
    }
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out + PORTAL_FLAG + "\n"
}

/// `text` sans le drapeau du portail.
pub fn flags_remove(text: &str) -> String {
    let kept: Vec<&str> = text.lines().filter(|l| l.trim() != PORTAL_FLAG).collect();
    if kept.is_empty() {
        String::new()
    } else {
        kept.join("\n") + "\n"
    }
}

// --- Signets ---------------------------------------------------------------

/// Un signet : adresse (`file:///…`) et nom affiché éventuel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub uri: String,
    pub name: Option<String>,
}

/// Signets de GTK (`uri [nom]` par ligne).
pub fn gtk_bookmarks(text: &str) -> Vec<Bookmark> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_once(' ') {
            Some((u, n)) => Bookmark {
                uri: u.to_string(),
                name: Some(n.trim().to_string()).filter(|n| !n.is_empty()),
            },
            None => Bookmark {
                uri: l.to_string(),
                name: None,
            },
        })
        .collect()
}

/// Signets de KDE posés par l'utilisateur (`user-places.xbel`) : les
/// emplacements du système (dossier personnel, corbeille…) et ce qui n'est
/// pas un dossier local sont laissés.
pub fn xbel_bookmarks(text: &str) -> Vec<Bookmark> {
    let mut out = Vec::new();
    for block in text.split("<bookmark ").skip(1) {
        let block = block.split("</bookmark>").next().unwrap_or(block);
        let Some(uri) = block
            .split_once("href=\"")
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(u, _)| xml_unescape(u))
        else {
            continue;
        };
        if !uri.starts_with("file://") || block.contains("<isSystemItem>true</isSystemItem>") {
            continue;
        }
        let name = block
            .split_once("<title>")
            .and_then(|(_, r)| r.split_once("</title>"))
            .map(|(t, _)| xml_unescape(t.trim()))
            .filter(|t| !t.is_empty());
        out.push(Bookmark { uri, name });
    }
    out
}

fn same_place(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// Les signets de `add` absents de `have`.
fn missing<'a>(have: &[Bookmark], add: &'a [Bookmark]) -> Vec<&'a Bookmark> {
    add.iter()
        .filter(|b| b.uri.starts_with("file://"))
        .filter(|b| !have.iter().any(|h| same_place(&h.uri, &b.uri)))
        .collect()
}

/// Signets de GTK avec ceux de `add` qui y manquent, à la fin.
pub fn gtk_add(text: &str, add: &[Bookmark]) -> String {
    let have = gtk_bookmarks(text);
    let new = missing(&have, add);
    if new.is_empty() {
        return text.to_string();
    }
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for b in new {
        out += &match &b.name {
            Some(n) => format!("{} {n}\n", b.uri),
            None => format!("{}\n", b.uri),
        };
    }
    out
}

/// Signets de KDE avec ceux de `add` qui y manquent, avant `</xbel>` (fichier
/// créé s'il est vide).
pub fn xbel_add(text: &str, add: &[Bookmark]) -> String {
    let have = xbel_bookmarks(text);
    // Les emplacements du système comptent aussi : pas de second « Home ».
    let all: Vec<Bookmark> = text
        .split("<bookmark href=\"")
        .skip(1)
        .filter_map(|r| r.split_once('"'))
        .map(|(u, _)| Bookmark {
            uri: xml_unescape(u),
            name: None,
        })
        .chain(have)
        .collect();
    let new = missing(&all, add);
    if new.is_empty() {
        return text.to_string();
    }
    let mut entries = String::new();
    for b in new {
        let title = b.name.clone().unwrap_or_else(|| {
            b.uri
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_string()
        });
        entries += &format!(
            " <bookmark href=\"{}\">\n  <title>{}</title>\n </bookmark>\n",
            xml_escape(&b.uri),
            xml_escape(&title)
        );
    }
    match text.rfind("</xbel>") {
        Some(i) => format!("{}{entries}{}", &text[..i], &text[i..]),
        None => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xbel>\n<xbel xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\">\n{entries}</xbel>\n"
        ),
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

// --- Écriture ----------------------------------------------------------------

/// Copie `<fichier>.avant-hyprdesk.bak`, une fois, d'un fichier existant.
fn backup_once(path: &Path) -> Result<(), String> {
    let bak = bak_of(path);
    if path.is_file() && !bak.exists() {
        std::fs::copy(path, &bak).map_err(|e| format!("{} : {e}", bak.display()))?;
    }
    Ok(())
}

fn bak_of(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(BAK);
    PathBuf::from(s)
}

/// Écrit `content` dans `path` s'il change, copie de l'ancien d'abord.
fn write(path: &Path, content: &str) -> Result<bool, String> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(content) {
        return Ok(false);
    }
    backup_once(path)?;
    crate::apptheme::write_if_changed(path, content)
}

/// Écrit le fichier du portail : le nôtre n'est jamais copié (MLG-408) —
/// sa copie reviendrait à « chaque application » avec un ancien choix ; la
/// copie garde le fichier d'avant hyprdesk.
fn write_portal(path: &Path, content: &str) -> Result<bool, String> {
    if std::fs::read_to_string(path).is_ok_and(|t| t.starts_with(MARK)) {
        crate::apptheme::write_if_changed(path, content)
    } else {
        write(path, content)
    }
}

/// Pose le choix `b` (ou le retire, `None`) dans les fichiers de `roots` ;
/// `qt_theme` : `QT_QPA_PLATFORMTHEME` de la session. Rend une ligne par
/// fichier changé. Le portail est relancé s'il le faut (hors tests).
pub fn apply(
    roots: &Roots,
    b: Option<Backend>,
    qt_theme: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    let conf = roots.portals_conf();
    let portal_changed = match b {
        Some(b) => {
            // Base : la copie de l'utilisateur, sinon celle du système, sinon
            // le livré (MLG-382) — la capture et les raccourcis globaux
            // restent à hyprland, le reste à gtk.
            let base = std::fs::read_to_string(&conf)
                .or_else(|_| std::fs::read_to_string(roots.system_conf()))
                .unwrap_or_else(|_| PORTE_SYSTEM.to_string());
            write_portal(&conf, &portals_conf(&base, b))?
        }
        None => {
            let mut changed = clear_portal_conf(&conf)?;
            // Le fichier de hyprland écrit par les versions d'avant
            // (MLG-382) : notre valeur y resterait pour les sessions qui le
            // lisent encore.
            let ancien = roots.ancien_conf();
            if std::fs::read_to_string(&ancien).is_ok_and(|t| t.starts_with(MARK)) {
                changed |= clear_portal_conf(&ancien)?;
            }
            changed
        }
    };
    if portal_changed {
        done.push(conf.display().to_string());
    }
    // Qt par qt5ct / qt6ct.
    for f in roots.qt_confs() {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let next = match b {
            Some(b) if qt_plan(qt_theme, b) == Qt::Ct => {
                ini_set(&text, QT_SECTION, QT_KEY, Some(QT_PORTAL))
            }
            Some(_) => continue,
            // La valeur d'avant hyprdesk, s'il l'avait changée.
            None => match std::fs::read_to_string(bak_of(&f)) {
                // Inchangé depuis : la copie revient à l'octet près.
                Ok(old) if ini_set(&old, QT_SECTION, QT_KEY, Some(QT_PORTAL)) == text => old,
                Ok(old) => ini_set(
                    &text,
                    QT_SECTION,
                    QT_KEY,
                    ini_get(&old, QT_SECTION, QT_KEY).as_deref(),
                ),
                Err(_) => continue,
            },
        };
        if write(&f, &next)? {
            done.push(f.display().to_string());
        }
    }
    // Electron et Chromium.
    for (file, programs) in FLAG_FILES {
        let f = roots.config.join(file);
        let text = std::fs::read_to_string(&f).ok();
        let next = match (b, &text) {
            (Some(_), Some(t)) => flags_add(t),
            // Les tests ne créent rien pour les programmes du poste qui les lance.
            (Some(_), None)
                if !cfg!(test) && programs.iter().any(|p| crate::apptheme::in_path(p)) =>
            {
                flags_add("")
            }
            (None, Some(t)) => match std::fs::read_to_string(bak_of(&f)) {
                // Inchangé depuis : la copie revient à l'octet près (fin de
                // ligne comprise ; un lien vers des dotfiles n'en garde rien).
                Ok(old) if flags_add(&old) == *t => old,
                _ => flags_remove(t),
            },
            _ => continue,
        };
        if (b.is_none() && next.is_empty() && !bak_of(&f).exists()) && f.is_file() {
            // Fichier créé par hyprdesk pour son seul drapeau.
            std::fs::remove_file(&f).map_err(|e| format!("{} : {e}", f.display()))?;
            done.push(f.display().to_string());
        } else if (text.is_some() || !next.is_empty()) && write(&f, &next)? {
            done.push(f.display().to_string());
        }
    }
    // Signets : ceux de l'autre famille rejoignent ceux du dialogue choisi.
    if let Some(b) = b {
        let gtk_path = roots.gtk_bookmarks();
        let kde_path = roots.kde_places();
        let gtk = std::fs::read_to_string(&gtk_path).unwrap_or_default();
        let kde = std::fs::read_to_string(&kde_path).unwrap_or_default();
        let (path, next) = if b.kde_places() {
            (&kde_path, xbel_add(&kde, &gtk_bookmarks(&gtk)))
        } else {
            (&gtk_path, gtk_add(&gtk, &xbel_bookmarks(&kde)))
        };
        let before = if b.kde_places() { &kde } else { &gtk };
        if &next != before && write(path, &next)? {
            done.push(path.display().to_string());
        }
    }
    if portal_changed {
        relancer_portail();
    }
    Ok(done)
}

/// Retire le fichier du portail posé par hyprdesk : celui d'avant revient,
/// ou le fichier saute s'il n'y en avait pas. Une copie qui est elle-même
/// un fichier de hyprdesk (versions d'avant MLG-408) n'est pas celle d'avant
/// hyprdesk : elle part aussi, et avec elle le choix qu'elle portait.
fn clear_portal_conf(conf: &Path) -> Result<bool, String> {
    let ours = std::fs::read_to_string(conf).is_ok_and(|t| t.starts_with(MARK));
    if !ours {
        return Ok(false);
    }
    let bak = bak_of(conf);
    if std::fs::read_to_string(&bak).is_ok_and(|t| t.starts_with(MARK)) {
        std::fs::remove_file(&bak).map_err(|e| format!("{} : {e}", bak.display()))?;
    }
    let r = if bak.is_file() {
        std::fs::rename(&bak, conf)
    } else {
        std::fs::remove_file(conf)
    };
    r.map_err(|e| format!("{} : {e}", conf.display()))?;
    // Le dossier créé pour lui, resté vide, part avec lui.
    if let Some(dir) = conf.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    Ok(true)
}

// --- État et diagnostic ------------------------------------------------------

/// Ce que montrent Réglages → Applications et `hyprdesk doctor`.
#[derive(Debug, Clone, Default)]
pub struct Etat {
    /// Implémentations installées qui savent dessiner le dialogue.
    pub installed: Vec<Backend>,
    /// Version du dialogue du portail ; `None` : le portail ne répond pas.
    pub portal: Option<u32>,
    /// Ce que chaque implémentation installée sert vraiment sur le bus
    /// (MLG-408) : celles qui ne servent pas le dialogue sont grisées.
    pub verdicts: Vec<(Backend, Result<(), Refus>)>,
    /// Ce que le fichier du portail désigne.
    pub in_conf: Option<String>,
    /// Ce fichier est celui de hyprdesk (et non un fichier de l'utilisateur).
    pub conf_ours: bool,
    /// Bureaux déclarés de la session (XDG_CURRENT_DESKTOP).
    pub desktops: Vec<String>,
    /// Thème de plateforme Qt de la session.
    pub qt_theme: Option<String>,
    /// Signets du dialogue choisi.
    pub bookmarks: usize,
}

impl Etat {
    /// Le choix `b` tiendrait-il ?
    pub fn verdict(&self, b: Backend) -> Result<(), Refus> {
        if !self.installed.contains(&b) {
            return Err(Refus::NonInstalle);
        }
        self.verdicts
            .iter()
            .find(|(x, _)| *x == b)
            .map_or(Ok(()), |(_, v)| *v)
    }
}

/// Relève l'état (appels au bus bornés à 3 s : hors du fil de l'interface).
pub fn etat(roots: &Roots, b: Option<Backend>) -> Etat {
    let bookmarks = match b {
        Some(b) if b.kde_places() => std::fs::read_to_string(roots.kde_places())
            .map(|t| xbel_bookmarks(&t).len())
            .unwrap_or(0),
        _ => std::fs::read_to_string(roots.gtk_bookmarks())
            .map(|t| gtk_bookmarks(&t).len())
            .unwrap_or(0),
    };
    let installed = installed(roots);
    let verdicts = installed
        .iter()
        .map(|&x| (x, sonder(&installed, x)))
        .collect();
    let conf = std::fs::read_to_string(roots.portals_conf()).ok();
    Etat {
        portal: portal_version(),
        verdicts,
        installed,
        in_conf: conf.as_deref().and_then(chosen_in_conf),
        conf_ours: conf.as_deref().is_some_and(|t| t.starts_with(MARK)),
        desktops: crate::autostart::current_desktops(),
        qt_theme: std::env::var("QT_QPA_PLATFORMTHEME").ok(),
        bookmarks,
    }
}

fn busctl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("busctl")
        .args(["--user", "--timeout=3"])
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `u 4` → 4 (sortie de `busctl get-property`).
pub fn parse_version(out: &str) -> Option<u32> {
    out.split_whitespace().nth(1)?.parse().ok()
}

/// Version de l'interface FileChooser du portail ; `None` s'il ne répond
/// pas ou n'a aucune implémentation du dialogue.
pub fn portal_version() -> Option<u32> {
    busctl(&[
        "get-property",
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
        "version",
    ])
    .as_deref()
    .and_then(parse_version)
}

/// Le socle du backend tient le nom sur le bus (`hyprdesk-portal`,
/// MLG-384) : le portail peut l'appeler quand une interface lui est confiée.
pub fn socle_responds() -> bool {
    busctl(&[
        "call",
        crate::filechooser::BUS_NAME,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Peer",
        "Ping",
    ])
    .is_some()
}

/// Le nom privé que tenait la carte du démon avant MLG-462 (le socle lui
/// passait chaque appel). Plus rien ne le sert ; `doctor` le cherche
/// seulement pour dire qu'un démon d'avant tourne encore.
pub const ANCIEN_NOM_DE_LA_CARTE: &str = "today.mindlog.hyprdesk.FileChooser";

/// Un démon d'avant MLG-462 tient-il encore l'ancien nom de la carte ?
pub fn ancienne_carte_tenue() -> bool {
    busctl(&[
        "call",
        ANCIEN_NOM_DE_LA_CARTE,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Peer",
        "Ping",
    ])
    .is_some()
}

/// Lignes d'état (Réglages et `doctor`) : le portail, le dialogue choisi,
/// ceux qui ne servent pas le dialogue ici (grisés), Qt et les signets.
pub fn lines(e: &Etat, b: Option<Backend>) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    out.push(match e.portal {
        Some(v) => (
            true,
            crate::tr!("portail : répond (FileChooser v{v})", v = v),
        ),
        None => (
            false,
            crate::tr!(
                "portail : ne répond pas — paquet xdg-desktop-portal, et une implémentation ({p0})",
                p0 = [Backend::Gtk, Backend::Kde, Backend::Gnome]
                    .map(|b| b.package())
                    .join(", ")
            ),
        ),
    });
    match b {
        None => {
            out.push((
                true,
                crate::i18n::tr("dialogue : celui de chaque application").to_string(),
            ));
            if e.conf_ours
                && let Some(x) = &e.in_conf
            {
                out.push((
                    false,
                    crate::tr!(
                        "hyprdesk-portals.conf désigne encore « {x} » : choisissez de nouveau « Celui de chaque application »",
                        x = x
                    ),
                ));
            }
        }
        Some(b) => match e.verdict(b) {
            Err(r) => out.push((false, refus_texte(b, r, &e.desktops))),
            Ok(()) if e.in_conf.as_deref() != Some(b.conf_value()) => out.push((
                false,
                crate::tr!(
                    "dialogue {l} : pas encore posé dans hyprdesk-portals.conf (choisissez-le de nouveau)",
                    l = b.label()
                ),
            )),
            Ok(()) => out.push((true, crate::tr!("dialogue {l} : en place", l = b.label()))),
        },
    }
    // Installés mais sans le dialogue ici : grisés, avec la raison.
    for &x in &e.installed {
        if Some(x) != b
            && let Err(r) = e.verdict(x)
        {
            out.push((true, refus_texte(x, r, &e.desktops)));
        }
    }
    // La carte de hyprdesk, pas encore déclarée au portail : dite aussi.
    if b != Some(Backend::Hyprdesk) && !e.installed.contains(&Backend::Hyprdesk) {
        out.push((
            true,
            refus_texte(Backend::Hyprdesk, Refus::NonInstalle, &e.desktops),
        ));
    }
    let Some(b) = b else {
        return out;
    };
    out.push(match qt_plan(e.qt_theme.as_deref(), b) {
        Qt::Leave(t) => (
            false,
            crate::tr!(
                "Qt : le thème de plateforme « {t} » garde son propre dialogue (QT_QPA_PLATFORMTHEME)",
                t = t
            ),
        ),
        Qt::Ct => (
            true,
            crate::i18n::tr("Qt : par qt5ct / qt6ct (dialogues standard : portail)").to_string(),
        ),
        _ => (true, crate::i18n::tr("Qt : par le portail").to_string()),
    });
    out.push((
        true,
        crate::tr!(
            "signets : {n}, partagés avec le gestionnaire de fichiers",
            n = e.bookmarks
        ),
    ));
    out
}

/// Ce que le portail en cours fera d'un Ctrl+O (MLG-408) : le fichier de
/// préférences qu'il lit d'après son propre XDG_CURRENT_DESKTOP,
/// l'implémentation qu'il en tire, et si elle sert vraiment le dialogue.
/// `introspect` : ce qu'un nom du bus expose (`None` : muet).
pub fn lignes_du_portail(
    roots: &Roots,
    desktops: &[String],
    en_cours: bool,
    setting: Option<Backend>,
    introspect: impl Fn(&str) -> Option<String>,
) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let d = desktops.join(":");
    let lu = conf_lu(roots, desktops);
    out.push((
        true,
        match (&lu, en_cours) {
            (Some(f), true) => crate::tr!(
                "le portail en cours (XDG_CURRENT_DESKTOP={d}) lit : {f}",
                d = d,
                f = f.display()
            ),
            (None, true) => crate::tr!(
                "le portail en cours (XDG_CURRENT_DESKTOP={d}) n'a aucun fichier de préférences : choix par défaut du portail",
                d = d
            ),
            (Some(f), false) => crate::tr!(
                "portail arrêté ; pour XDG_CURRENT_DESKTOP={d}, il lirait : {f}",
                d = d,
                f = f.display()
            ),
            (None, false) => crate::tr!(
                "portail arrêté ; pour XDG_CURRENT_DESKTOP={d}, aucun fichier de préférences : choix par défaut du portail",
                d = d
            ),
        },
    ));
    let texte = lu.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let ps = portails(roots);
    let Some(p) = backend_du_portail(texte.as_deref(), &ps, desktops) else {
        out.push((
            false,
            crate::i18n::tr(
                "le portail n'a aucune implémentation du dialogue de fichiers : Ctrl+O sans effet",
            )
            .to_string(),
        ));
        return out;
    };
    out.push(match introspect(&p.bus) {
        Some(i) if expose_dialogue(&i) => (
            true,
            crate::tr!(
                "le portail confie le dialogue à {n}, qui le sert",
                n = p.nom.clone()
            ),
        ),
        Some(_) => (
            false,
            crate::tr!(
                "le portail confie le dialogue à {n}, qui ne le sert pas (FileChooser absent du bus) : Ctrl+O sans effet — Réglages → Applications → Dialogue de fichiers",
                n = p.nom.clone()
            ),
        ),
        None => (
            false,
            crate::tr!(
                "le portail confie le dialogue à {n}, qui ne répond pas sur le bus : Ctrl+O sans effet",
                n = p.nom.clone()
            ),
        ),
    });
    if let Some(b) = setting
        && p.nom != b.id()
    {
        out.push((
            false,
            crate::tr!(
                "le réglage choisit {l}, le portail {n} : son fichier de préférences n'est pas hyprdesk-portals.conf (le choix vaut dans la session « hyprdesk »)",
                l = b.label(),
                n = p.nom.clone()
            ),
        ));
    }
    out
}

/// Dossiers et bureaux du portail en cours (son environnement), et s'il
/// tourne ; arrêté : ceux de `roots` et de cette session.
pub fn contexte_du_portail(roots: &Roots) -> (Roots, Vec<String>, bool) {
    match portail_en_cours() {
        Some(env) => {
            let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
            (
                Roots::from_vars(get),
                bureaux(&get("XDG_CURRENT_DESKTOP").unwrap_or_default()),
                true,
            )
        }
        None => (roots.clone(), crate::autostart::current_desktops(), false),
    }
}

/// Section « Dialogue de fichiers » de `hyprdesk doctor`.
pub fn rapport(value: &str) -> String {
    let roots = Roots::from_env();
    let b = choice(value);
    let e = etat(&roots, b);
    let mut s = crate::i18n::tr("Dialogue de fichiers (Réglages → Applications) :").to_string();
    let mut all: Vec<(bool, String)> = default_line(value).map(|l| (true, l)).into_iter().collect();
    all.extend(lines(&e, b));
    // Le portail en cours : ses dossiers et ses bureaux, pas ceux de hyprdesk.
    let (proots, pdesktops, en_cours) = contexte_du_portail(&roots);
    all.extend(lignes_du_portail(
        &proots, &pdesktops, en_cours, b, introspect,
    ));
    for (ok, l) in all {
        s += &format!("\n  {} {l}", if ok { "✓" } else { "✗" });
    }
    // Le socle du backend tient-il le nom (MLG-384) ?
    s += &if socle_responds() {
        format!(
            "\n  {} {}",
            "✓",
            crate::tr!(
                "backend de portail : {n} tient son nom",
                n = crate::filechooser::BUS_NAME
            )
        )
    } else {
        format!(
            "\n  {} {}",
            "✗",
            crate::i18n::tr(
                "backend de portail : hyprdesk-portal ne répond pas (réinstallation ?)"
            )
        )
    };
    // La carte de hyprdesk choisie : le socle la montre lui-même, sans le
    // démon (MLG-462) ; un démon d'avant qui tient encore l'ancien nom
    // privé est signalé (il ne sert plus rien, à redémarrer).
    if b == Some(Backend::Hyprdesk) {
        s += &format!(
            "\n  {} {}",
            if socle_responds() { "✓" } else { "✗" },
            crate::i18n::tr("carte du dialogue : montrée par hyprdesk-portal, sans le démon")
        );
        if ancienne_carte_tenue() {
            s += &format!(
                "\n  ✗ {}",
                crate::tr!(
                    "carte du dialogue : un démon d'avant tient encore {n} (redémarrer hyprdesk)",
                    n = ANCIEN_NOM_DE_LA_CARTE
                )
            );
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = "[preferred]\ndefault=hyprland;gtk";
    const XBEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE xbel>
<xbel xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks">
 <bookmark href="file:///home/moi">
  <title>Home</title>
  <info>
   <metadata owner="http://www.kde.org">
    <isSystemItem>true</isSystemItem>
   </metadata>
  </info>
 </bookmark>
 <bookmark href="trash:/">
  <title>Trash</title>
 </bookmark>
 <bookmark href="file:///home/moi/Projets%20A">
  <title>Projets &amp; co</title>
 </bookmark>
</xbel>
"#;

    fn roots(name: &str) -> Roots {
        let base =
            std::env::temp_dir().join(format!("hyprdesk-dialogue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let r = Roots {
            config: base.join("config"),
            config_dirs: Vec::new(),
            data: base.join("data"),
            data_dirs: Vec::new(),
            system: base.join("system"),
        };
        std::fs::create_dir_all(r.system.join("portals")).unwrap();
        std::fs::create_dir_all(&r.config).unwrap();
        std::fs::create_dir_all(&r.data).unwrap();
        r
    }

    #[test]
    fn declaration_de_l_utilisateur_suffit() {
        // MLG-380 : la copie de ~/.local/share (install.sh depuis les
        // sources) déclare le dialogue sans le fichier du système.
        let r = roots("utilisateur");
        assert!(!installed(&r).contains(&Backend::Hyprdesk));
        let user = r.data.join("xdg-desktop-portal").join("portals");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(
            user.join("hyprdesk.portal"),
            format!("[portal]\nInterfaces={FILECHOOSER};\n"),
        )
        .unwrap();
        assert!(installed(&r).contains(&Backend::Hyprdesk));
        // Le premier fichier d'un nom l'emporte : celui de l'utilisateur
        // masque une copie du système qui ne déclarerait pas le dialogue.
        std::fs::write(
            r.system.join("portals").join("hyprdesk.portal"),
            "[portal]\nInterfaces=org.freedesktop.impl.portal.Wallpaper;\n",
        )
        .unwrap();
        assert!(installed(&r).contains(&Backend::Hyprdesk));
        assert_eq!(
            portal_file_of(&r, "hyprdesk"),
            Some(user.join("hyprdesk.portal"))
        );
        // doctor voit le même fichier que le portail.
        let ps = portails(&r);
        let h = ps
            .iter()
            .find(|p| p.nom == "hyprdesk")
            .expect("hyprdesk vu");
        assert!(h.sait_le_dialogue());
        let conf = format!("[preferred]\n{FILECHOOSER}=hyprdesk;gtk\n");
        assert_eq!(
            backend_du_portail(Some(&conf), &ps, &[]).map(|p| p.nom.as_str()),
            Some("hyprdesk")
        );
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn implementations_du_dialogue() {
        let r = roots("impl");
        let p = r.system.join("portals");
        std::fs::write(
            p.join("gtk.portal"),
            "[portal]\nDBusName=x\nInterfaces=org.freedesktop.impl.portal.FileChooser;org.freedesktop.impl.portal.Print;\n",
        )
        .unwrap();
        std::fs::write(
            p.join("gnome.portal"),
            "[portal]\nInterfaces=org.freedesktop.impl.portal.Screenshot;\n",
        )
        .unwrap();
        assert_eq!(installed(&r), vec![Backend::Gtk]);
        assert_eq!(Backend::from_id(" kde "), Some(Backend::Kde));
        // « chaque application » se dit `none` ; sans valeur, le défaut (MLG-418)
        assert_eq!(choice("none"), None);
        assert_eq!(choice(""), Some(Backend::Hyprdesk));
    }

    #[test]
    fn hyprdesk_par_defaut() {
        // MLG-418 : sans choix, le dialogue de hyprdesk ; un choix reste
        assert_eq!(choice(""), Some(DEFAULT));
        assert_eq!(choice("  "), Some(DEFAULT));
        assert_eq!(DEFAULT.conf_value(), "hyprdesk;gtk", "gtk en repli");
        assert_eq!(choice("gtk"), Some(Backend::Gtk));
        assert_eq!(choice("kde"), Some(Backend::Kde));
        assert_eq!(choice(NONE), None);
        // le choix « chaque application » s'écrit, pour ne pas redevenir le défaut
        assert_eq!(value_of(None), "none");
        assert_eq!(value_of(Some(Backend::Gtk)), "gtk");
        assert_eq!(choice(&value_of(None)), None);
        for v in ["", "none", "gtk", "kde", "gnome", "hyprdesk"] {
            assert!(valid(v), "{v}");
        }
        assert!(!valid("qt"));
        assert!(default_line("").is_some_and(|l| l.contains("hyprdesk")));
        assert_eq!(default_line("gtk"), None);
        assert_eq!(default_line("none"), None);
    }

    #[test]
    fn defaut_pose_une_fois() {
        let r = roots("defaut");
        let state = r.config.join("etat");
        // sans choix : le portail désigne hyprdesk, gtk en repli
        let m = settle_default(&r, &state, "m", "", None).unwrap();
        assert!(m.is_some_and(|m| m.contains("hyprdesk")));
        let conf = std::fs::read_to_string(r.portals_conf()).unwrap();
        assert_eq!(
            chosen_in_conf(&conf).as_deref(),
            Some("hyprdesk;gtk"),
            "{conf}"
        );
        assert!(state.join("m").exists());
        // une fois seulement : « chaque application » choisi ensuite n'est pas repris
        apply(&r, None, None).unwrap();
        assert_eq!(settle_default(&r, &state, "m", "", None), Ok(None));
        assert!(!r.portals_conf().exists());
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn defaut_laisse_un_choix() {
        let r = roots("defaut-choix");
        let state = r.config.join("etat");
        // choix explicite (gtk, kde, none) : rien n'est posé
        for v in ["gtk", "kde", "none"] {
            assert_eq!(settle_default(&r, &state, v, v, None), Ok(None), "{v}");
            assert!(!r.portals_conf().exists(), "{v}");
        }
        // fichier du portail écrit par l'utilisateur : laissé tel quel
        let mine = "[preferred]\ndefault=gtk\n";
        write(&r.portals_conf(), mine).unwrap();
        assert_eq!(settle_default(&r, &state, "m", "", None), Ok(None));
        assert_eq!(std::fs::read_to_string(r.portals_conf()).unwrap(), mine);
        assert!(state.join("m").exists(), "tranché une fois");
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn preferences_du_portail() {
        let c = portals_conf(SYSTEM, Backend::Kde);
        // Les interfaces que hyprdesk sert lui reviennent, après le dialogue
        // (MLG-419).
        let w = crate::portal_socle::WALLPAPER;
        let i = crate::portal_socle::INHIBIT;
        let a = crate::portal_access::ACCESS;
        let o = crate::portal_appchooser::APP_CHOOSER;
        // L'impression (MLG-425) : gtk en repli.
        let pr = crate::portal_impression::PRINT;
        // L'ajout d'un lanceur (MLG-430) : gtk en repli aussi.
        let dl = crate::portal_lanceur::DYNAMIC_LAUNCHER;
        // Le partage du nom et de l'avatar (MLG-426) : gtk en repli aussi.
        let ac = crate::portal_compte::ACCOUNT;
        // L'accès aux périphériques USB (MLG-433) : de même.
        let us = crate::portal_usb::USB;
        // La capture d'écran (MLG-427) : hyprland en repli.
        let s = crate::portal_screenshot::SCREENSHOT;
        // Les raccourcis globaux (MLG-431) : hyprland en repli aussi.
        let g = crate::portal_raccourcis::GLOBAL_SHORTCUTS;
        // Le contrôle à distance (MLG-429) : gtk en repli ; le partage
        // d'écran, relayé par le socle : hyprland en repli.
        let rd = crate::portal_bureau_distant::REMOTE_DESKTOP;
        let sc = crate::portal_screencast::SCREENCAST;
        assert_eq!(
            c,
            format!(
                "{MARK}\n[preferred]\n{FILECHOOSER}=kde\n{w}=hyprdesk;gtk\n{i}=hyprdesk;gtk\n{a}=hyprdesk;gtk\n{o}=hyprdesk;gtk\n{pr}=hyprdesk;gtk\n{dl}=hyprdesk;gtk\n{ac}=hyprdesk;gtk\n{us}=hyprdesk;gtk\n{rd}=hyprdesk;gtk\n{s}=hyprdesk;hyprland\n{g}=hyprdesk;hyprland\n{sc}=hyprdesk;hyprland\ndefault=hyprland;gtk\n"
            )
        );
        // La copie de hyprdesk d'avant MLG-431 (celle du poste : raccourcis
        // globaux à hyprland, partage d'écran à hyprland) : la ligne des
        // raccourcis passe à hyprdesk ; celle du partage d'écran aussi depuis
        // que le socle le relaie à xdph (MLG-429 : l'écran du contrôle à
        // distance), une seule fois chacune.
        let avant = format!(
            "{MARK}\n# Préférences du portail pour le bureau hyprdesk (MLG-382)\n[preferred]\n{FILECHOOSER}=hyprdesk;gtk\ndefault=gtk\n{sc}=hyprland\n{s}=hyprdesk;hyprland\n{g}=hyprland\n"
        );
        let n = portals_conf(&avant, Backend::Hyprdesk);
        assert_eq!(
            ini_get(&n, "preferred", g).as_deref(),
            Some("hyprdesk;hyprland")
        );
        assert_eq!(
            ini_get(&n, "preferred", sc).as_deref(),
            Some("hyprdesk;hyprland")
        );
        assert_eq!(n.matches(g).count(), 1);
        assert_eq!(n.matches(sc).count(), 1);
        assert_eq!(portals_conf(&n, Backend::Hyprdesk), n);
        // Un autre choix pour le partage d'écran, ou le fichier de
        // l'utilisateur : gardés.
        let n = portals_conf(
            &format!("{MARK}\n[preferred]\n{sc}=gnome\n"),
            Backend::Hyprdesk,
        );
        assert_eq!(ini_get(&n, "preferred", sc).as_deref(), Some("gnome"));
        let n = portals_conf(&format!("[preferred]\n{sc}=hyprland\n"), Backend::Hyprdesk);
        assert_eq!(ini_get(&n, "preferred", sc).as_deref(), Some("hyprland"));
        // Un autre choix pour les raccourcis, ou le fichier de l'utilisateur :
        // gardés.
        let n = portals_conf(
            &format!("{MARK}\n[preferred]\n{g}=kde\n"),
            Backend::Hyprdesk,
        );
        assert_eq!(ini_get(&n, "preferred", g).as_deref(), Some("kde"));
        let n = portals_conf(&format!("[preferred]\n{g}=hyprland\n"), Backend::Hyprdesk);
        assert_eq!(ini_get(&n, "preferred", g).as_deref(), Some("hyprland"));
        // La copie de hyprdesk d'avant MLG-427 (Screenshot à hyprland, qu'il
        // avait écrit lui-même) passe à hyprdesk avec son repli ; une autre
        // valeur est un choix, gardée.
        let ancienne =
            format!("{MARK}\n[preferred]\n{FILECHOOSER}=hyprdesk;gtk\ndefault=gtk\n{s}=hyprland\n");
        let n = portals_conf(&ancienne, Backend::Hyprdesk);
        assert_eq!(
            ini_get(&n, "preferred", s).as_deref(),
            Some("hyprdesk;hyprland")
        );
        assert_eq!(n.matches(s).count(), 1);
        assert_eq!(portals_conf(&n, Backend::Hyprdesk), n);
        let choisie = format!("{MARK}\n[preferred]\n{s}=gnome\n");
        let n = portals_conf(&choisie, Backend::Hyprdesk);
        assert_eq!(ini_get(&n, "preferred", s).as_deref(), Some("gnome"));
        // Le fichier de l'utilisateur (sans la marque) : sa ligne reste.
        let sien = format!("[preferred]\n{s}=hyprland\n");
        let n = portals_conf(&sien, Backend::Hyprdesk);
        assert_eq!(ini_get(&n, "preferred", s).as_deref(), Some("hyprland"));
        // Une ligne d'impression déjà présente (gtk, ou celle de
        // l'utilisateur) est un choix : gardée, jamais doublée (MLG-425).
        for déjà in [
            format!("{MARK}\n[preferred]\n{FILECHOOSER}=hyprdesk;gtk\n{pr}=gtk\n"),
            format!("[preferred]\n{pr}=gtk\n"),
        ] {
            let n = portals_conf(&déjà, Backend::Hyprdesk);
            assert_eq!(ini_get(&n, "preferred", pr).as_deref(), Some("gtk"), "{n}");
            assert_eq!(n.matches(pr).count(), 1, "{n}");
        }
        // Rejouée, rien ne bouge ; un autre choix remplace la ligne.
        assert_eq!(portals_conf(&c, Backend::Kde), c);
        let g = portals_conf(&c, Backend::Gtk);
        assert_eq!(g.matches(FILECHOOSER).count(), 1);
        assert_eq!(chosen_in_conf(&g).as_deref(), Some("gtk"));
        // Sans base : les préférences livrées pour hyprdesk (MLG-382) — le
        // partage d'écran relayé par hyprdesk, xdph en repli (MLG-429), le
        // reste à gtk.
        let vide = portals_conf("", Backend::Gnome);
        assert!(vide.contains("default=gtk"));
        assert!(vide.contains("org.freedesktop.impl.portal.ScreenCast=hyprdesk;hyprland\n"));
        assert!(vide.contains("org.freedesktop.impl.portal.RemoteDesktop=hyprdesk;gtk\n"));
        assert!(vide.ends_with("=gnome\n"));
        // Les autres préférences de l'utilisateur restent.
        let perso =
            "[preferred]\ndefault=hyprland;kde\norg.freedesktop.impl.portal.Secret=kwallet\n";
        let p = portals_conf(perso, Backend::Gtk);
        assert!(p.contains("Secret=kwallet") && p.contains("default=hyprland;kde"));
        // Une ligne posée pour une interface servie est un choix : gardée.
        let choisi = format!("[preferred]\n{w}=gnome\n");
        let q = portals_conf(&choisi, Backend::Gtk);
        assert!(q.contains(&format!("{w}=gnome")) && !q.contains(&format!("{w}=hyprdesk")));
        assert!(q.contains(&format!("{i}=hyprdesk;gtk")));
        assert_eq!(q.matches(w).count(), 1);
    }

    #[test]
    fn interfaces_servies_par_defaut() {
        // Copie écrite avant MLG-385 (dialogue d'accord, ni fond d'écran ni
        // inhibition) : complétée au démarrage, puis plus rien.
        let r = roots("interfaces-servies");
        let conf = r.portals_conf();
        std::fs::create_dir_all(conf.parent().unwrap()).unwrap();
        let ancien = format!("{MARK}\n[preferred]\n{FILECHOOSER}=hyprdesk;gtk\ndefault=gtk\n");
        std::fs::write(&conf, &ancien).unwrap();
        let msg = accorder(&r, Some(Backend::Hyprdesk))
            .unwrap()
            .expect("copie complétée");
        assert!(msg.contains("interfaces servies par hyprdesk"), "{msg}");
        let t = std::fs::read_to_string(&conf).unwrap();
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_socle::WALLPAPER).as_deref(),
            Some("hyprdesk;gtk")
        );
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_socle::INHIBIT).as_deref(),
            Some("hyprdesk;gtk")
        );
        // Les permissions et le choix d'application (MLG-388) aussi.
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_access::ACCESS).as_deref(),
            Some("hyprdesk;gtk")
        );
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_appchooser::APP_CHOOSER).as_deref(),
            Some("hyprdesk;gtk")
        );
        // L'impression (MLG-425), l'ajout d'un lanceur (MLG-430) et le
        // partage du nom et de l'avatar (MLG-426) aussi.
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_impression::PRINT).as_deref(),
            Some("hyprdesk;gtk")
        );
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_lanceur::DYNAMIC_LAUNCHER).as_deref(),
            Some("hyprdesk;gtk")
        );
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_compte::ACCOUNT).as_deref(),
            Some("hyprdesk;gtk")
        );
        assert_eq!(
            ini_get(&t, "preferred", crate::portal_usb::USB).as_deref(),
            Some("hyprdesk;gtk")
        );
        assert_eq!(chosen_in_conf(&t).as_deref(), Some("hyprdesk;gtk"));
        assert_eq!(accorder(&r, Some(Backend::Hyprdesk)).unwrap(), None);
        // Le portail confie alors le fond d'écran à hyprdesk s'il le déclare,
        // à gtk sinon (gtk ne le sert pas : personne).
        let ps = [
            Portail::lire(
                "hyprdesk",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.Wallpaper;org.freedesktop.impl.portal.Inhibit;\n",
            ),
            Portail::lire(
                "gtk",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.Inhibit;\n",
            ),
        ];
        let w = crate::portal_socle::WALLPAPER;
        let i = crate::portal_socle::INHIBIT;
        let nom = |iface: &str, ps: &[Portail]| {
            implementation_du_portail(Some(&t), ps, &[], iface).map(|p| p.nom.clone())
        };
        assert_eq!(nom(w, &ps).as_deref(), Some("hyprdesk"));
        assert_eq!(nom(i, &ps).as_deref(), Some("hyprdesk"));
        assert_eq!(nom(i, &ps[1..]).as_deref(), Some("gtk"));
        assert_eq!(nom(w, &ps[1..]), None);
        // Un `hyprdesk.portal` d'avant MLG-388 (sans Access) : les
        // permissions retombent sur gtk, qui les sert.
        let anciens = [
            Portail::lire(
                "hyprdesk",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.Wallpaper;\n",
            ),
            Portail::lire(
                "gtk",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.Access;\n",
            ),
        ];
        let a = crate::portal_access::ACCESS;
        assert_eq!(nom(a, &anciens).as_deref(), Some("gtk"));
        assert_eq!(nom(a, &ps[..1]), None);
        // De même pour le choix d'application d'un `.portal` d'avant
        // l'étape 3, qui n'a pas AppChooser.
        let anciens = [
            Portail::lire(
                "hyprdesk",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.Access;\n",
            ),
            Portail::lire(
                "gtk",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.AppChooser;\n",
            ),
        ];
        let o = crate::portal_appchooser::APP_CHOOSER;
        assert_eq!(nom(o, &anciens).as_deref(), Some("gtk"));
        assert_eq!(nom(a, &anciens).as_deref(), Some("hyprdesk"));
        // Le fichier de l'utilisateur, même sans ces lignes, reste à lui.
        let perso = format!("[preferred]\n{FILECHOOSER}=hyprdesk;gtk\n");
        std::fs::write(&conf, &perso).unwrap();
        assert_eq!(accorder(&r, Some(Backend::Hyprdesk)).unwrap(), None);
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), perso);
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn fichiers_ini() {
        let t = "[Appearance]\nstyle=Fusion\nstandard_dialogs=default\n\n[Fonts]\nfixed=x\n";
        let s = ini_set(
            t,
            "Appearance",
            "standard_dialogs",
            Some("xdgdesktopportal"),
        );
        assert_eq!(
            s,
            "[Appearance]\nstyle=Fusion\nstandard_dialogs=xdgdesktopportal\n\n[Fonts]\nfixed=x\n"
        );
        assert_eq!(
            ini_get(&s, "Appearance", "standard_dialogs").as_deref(),
            Some("xdgdesktopportal")
        );
        assert_eq!(ini_get(&s, "Fonts", "standard_dialogs"), None);
        // Clé absente : ajoutée à la fin de sa section.
        let a = ini_set(
            "[Appearance]\nstyle=Fusion\n[Fonts]\n",
            "Appearance",
            "k",
            Some("v"),
        );
        assert_eq!(a, "[Appearance]\nstyle=Fusion\nk=v\n[Fonts]\n");
        // Section absente : créée.
        assert_eq!(
            ini_set("[Fonts]\nx=1", "Appearance", "k", Some("v")),
            "[Fonts]\nx=1\n\n[Appearance]\nk=v\n"
        );
        // Retirée.
        assert_eq!(
            ini_set(&s, "Appearance", "standard_dialogs", None),
            "[Appearance]\nstyle=Fusion\n\n[Fonts]\nfixed=x\n"
        );
    }

    #[test]
    fn reprise_du_fichier_d_hyprland() {
        let r = roots("reprise");
        // Les versions d'avant ont écrit hyprland-portals.conf (choix gtk,
        // celui du réglage).
        let ancien = r.ancien_conf();
        std::fs::create_dir_all(ancien.parent().unwrap()).unwrap();
        std::fs::write(
            &ancien,
            format!("{MARK}\n[preferred]\n{FILECHOOSER}=gtk\ndefault=hyprland;gtk\n"),
        )
        .unwrap();
        // La reprise porte la valeur dans le fichier de hyprdesk, avec la
        // capture et les raccourcis globaux à hyprland, et rend à hyprland
        // son fichier d'avant (aucun ici).
        let msg = reprise(&r, Some(Backend::Gtk))
            .unwrap()
            .expect("reprise faite");
        assert!(msg.contains("hyprland-portals.conf"), "{msg}");
        assert!(!ancien.exists());
        let conf = std::fs::read_to_string(r.portals_conf()).unwrap();
        assert_eq!(chosen_in_conf(&conf).as_deref(), Some("gtk"));
        assert!(conf.contains("ScreenCast=hyprdesk;hyprland"));
        // Le fichier d'hyprland d'avant l'utilisateur revient de sa copie.
        std::fs::write(&ancien, format!("{MARK}\n[preferred]\n{FILECHOOSER}=kde\n")).unwrap();
        std::fs::write(bak_of(&ancien), "[preferred]\n").unwrap();
        reprise(&r, Some(Backend::Gtk))
            .unwrap()
            .expect("reprise du choix");
        assert_eq!(std::fs::read_to_string(&ancien).unwrap(), "[preferred]\n");
        // Un fichier de hyprland qui n'est pas le nôtre reste à lui.
        std::fs::write(&ancien, "[preferred]\ndefault=gtk\n").unwrap();
        let _ = std::fs::remove_file(r.portals_conf());
        assert_eq!(reprise(&r, Some(Backend::Gtk)).unwrap(), None);
        assert_eq!(
            std::fs::read_to_string(&ancien).unwrap(),
            "[preferred]\ndefault=gtk\n"
        );
        assert!(!r.portals_conf().exists());
        // Rejouée sans ancien fichier : rien.
        let _ = std::fs::remove_file(&ancien);
        assert_eq!(reprise(&r, Some(Backend::Gtk)).unwrap(), None);
    }

    #[test]
    fn reprise_d_une_valeur_invalide() {
        // L'ancien fichier nomme GNOME (essai d'avant, implémentation qui
        // ne sert pas le dialogue ici) ; le réglage dit « chaque
        // application » : rien n'est reporté, hyprdesk-portals.conf n'est
        // pas créé, hyprland-portals.conf est rendu.
        let r = roots("reprise-invalide");
        let ancien = r.ancien_conf();
        std::fs::create_dir_all(ancien.parent().unwrap()).unwrap();
        let gnome = format!("{MARK}\n[preferred]\n{FILECHOOSER}=gnome\ndefault=hyprland;gtk\n");
        std::fs::write(&ancien, &gnome).unwrap();
        let msg = reprise(&r, None).unwrap().expect("ancien fichier rendu");
        assert!(msg.contains("hyprland-portals.conf"), "{msg}");
        assert!(!ancien.exists());
        assert!(!r.portals_conf().exists());
        // Une valeur inconnue non plus, et le réglage GTK l'emporte sur elle
        // (le dossier vide est parti avec l'ancien fichier).
        std::fs::create_dir_all(ancien.parent().unwrap()).unwrap();
        std::fs::write(
            &ancien,
            format!("{MARK}\n[preferred]\n{FILECHOOSER}=nimporte\n"),
        )
        .unwrap();
        reprise(&r, Some(Backend::Gtk)).unwrap();
        let conf = std::fs::read_to_string(r.portals_conf()).unwrap();
        assert_eq!(chosen_in_conf(&conf).as_deref(), Some("gtk"));
        assert!(!conf.contains("nimporte"));
        // Le fichier, d'un autre choix que le réglage : remis d'accord.
        std::fs::write(r.portals_conf(), &gnome).unwrap();
        assert!(accorder(&r, Some(Backend::Gtk)).unwrap().is_some());
        let conf = std::fs::read_to_string(r.portals_conf()).unwrap();
        assert_eq!(chosen_in_conf(&conf).as_deref(), Some("gtk"));
        assert_eq!(conf.matches(FILECHOOSER).count(), 1);
        assert!(conf.contains("default=hyprland;gtk"));
        assert!(
            !bak_of(&r.portals_conf()).exists(),
            "le nôtre n'est pas copié"
        );
        // D'accord : rien.
        assert_eq!(accorder(&r, Some(Backend::Gtk)).unwrap(), None);
        // « Chaque application » : notre fichier part.
        assert!(accorder(&r, None).unwrap().is_some());
        assert!(!r.portals_conf().exists());
        assert_eq!(accorder(&r, None).unwrap(), None);
        // Le fichier de l'utilisateur reste à lui, même en désaccord.
        std::fs::create_dir_all(r.portals_conf().parent().unwrap()).unwrap();
        let perso = format!("[preferred]\n{FILECHOOSER}=kde\n");
        std::fs::write(r.portals_conf(), &perso).unwrap();
        assert_eq!(accorder(&r, Some(Backend::Gtk)).unwrap(), None);
        assert_eq!(accorder(&r, None).unwrap(), None);
        assert_eq!(std::fs::read_to_string(r.portals_conf()).unwrap(), perso);
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn chaque_application_n_ecrit_aucun_choix() {
        let r = roots("chaque");
        // KDE puis GTK puis « chaque application » : notre fichier n'est
        // jamais copié, et rien ne désigne plus d'implémentation.
        apply(&r, Some(Backend::Kde), None).unwrap();
        apply(&r, Some(Backend::Gtk), None).unwrap();
        assert!(!bak_of(&r.portals_conf()).exists());
        apply(&r, None, None).unwrap();
        assert!(!r.portals_conf().exists());
        // L'état laissé par les versions d'avant (le poste de Jacques) :
        // notre fichier (gtk) et, en copie, un autre des nôtres (gnome). La
        // copie ne revient pas : aucune ligne du dialogue ne reste.
        let dir = r.portals_conf().parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(r.portals_conf(), portals_conf(SYSTEM, Backend::Gtk)).unwrap();
        std::fs::write(
            bak_of(&r.portals_conf()),
            portals_conf(SYSTEM, Backend::Gnome),
        )
        .unwrap();
        apply(&r, None, None).unwrap();
        assert!(!r.portals_conf().exists());
        assert!(!bak_of(&r.portals_conf()).exists());
        // L'état le dit aussi quand notre fichier désigne encore un choix.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(r.portals_conf(), portals_conf(SYSTEM, Backend::Gnome)).unwrap();
        let e = Etat {
            portal: Some(4),
            in_conf: Some("gnome".into()),
            conf_ours: true,
            ..Etat::default()
        };
        let l = lines(&e, None);
        assert!(l.iter().any(|(ok, t)| !ok && t.contains("gnome")), "{l:?}");
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    const INTRO_GTK: &str = "NAME                                        TYPE      SIGNATURE RESULT/VALUE FLAGS\n\
org.freedesktop.impl.portal.Access          interface -         -            -\n\
org.freedesktop.impl.portal.FileChooser     interface -         -            -\n\
.OpenFile                                   method    osssa{sv} ua{sv}       -\n";
    const INTRO_GNOME: &str = "NAME                                 TYPE      SIGNATURE RESULT/VALUE FLAGS\n\
org.freedesktop.impl.portal.Settings interface -         -            -\n\
.Read                                method    ss        v            -\n";

    #[test]
    fn implementation_absente_ou_muette() {
        let tous = [Backend::Gtk, Backend::Gnome];
        assert!(expose_dialogue(INTRO_GTK));
        assert!(!expose_dialogue(INTRO_GNOME));
        assert!(!expose_dialogue(""));
        assert_eq!(verdict(&tous, Backend::Gtk, Some(INTRO_GTK)), Ok(()));
        // Absente : pas de .portal qui déclare le dialogue.
        assert_eq!(
            verdict(&tous, Backend::Kde, Some(INTRO_GTK)),
            Err(Refus::NonInstalle)
        );
        // Muette : rien ne répond sous son nom.
        assert_eq!(verdict(&tous, Backend::Gtk, None), Err(Refus::Muet));
        // Répond, sans le dialogue : GNOME hors de GNOME.
        assert_eq!(
            verdict(&tous, Backend::Gnome, Some(INTRO_GNOME)),
            Err(Refus::SansDialogue)
        );
        let hypr = vec!["Hyprland".to_string()];
        let t = refus_texte(Backend::Gnome, Refus::SansDialogue, &hypr);
        assert!(t.contains("GNOME") && t.contains("hors"), "{t}");
        let t = refus_texte(Backend::Gnome, Refus::SansDialogue, &["GNOME".to_string()]);
        assert!(!t.contains("hors"), "{t}");
        // Grisée dans l'état, refusée comme choix.
        let e = Etat {
            installed: tous.to_vec(),
            verdicts: vec![
                (Backend::Gtk, Ok(())),
                (Backend::Gnome, Err(Refus::SansDialogue)),
            ],
            in_conf: Some("gtk".into()),
            desktops: hypr,
            ..Etat::default()
        };
        assert_eq!(e.verdict(Backend::Gnome), Err(Refus::SansDialogue));
        assert_eq!(e.verdict(Backend::Kde), Err(Refus::NonInstalle));
        let l = lines(&e, Some(Backend::Gtk));
        assert!(
            l.iter()
                .any(|(ok, t)| *ok && t.contains("GTK") && t.contains("en place"))
        );
        assert!(
            l.iter().any(|(ok, t)| *ok && t.contains("hors de GNOME")),
            "grisée : {l:?}"
        );
        let l = lines(&e, Some(Backend::Gnome));
        assert!(
            l.iter().any(|(ok, t)| !ok && t.contains("hors de GNOME")),
            "{l:?}"
        );
    }

    #[test]
    fn la_carte_de_hyprdesk() {
        // Valeur de `file_dialog` et ligne des préférences : gtk en repli.
        assert_eq!(choice("hyprdesk"), Some(Backend::Hyprdesk));
        let c = portals_conf(SYSTEM, Backend::Hyprdesk);
        assert!(c.contains(&format!("{FILECHOOSER}=hyprdesk;gtk\n")), "{c}");
        assert_eq!(portals_conf(&c, Backend::Hyprdesk), c);
        assert_eq!(chosen_in_conf(&c).as_deref(), Some("hyprdesk;gtk"));
        // Le portail la prend quand son `.portal` la déclare, sinon gtk.
        let gtk = Portail::lire(
            "gtk",
            "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.gtk\nInterfaces=org.freedesktop.impl.portal.FileChooser;\n",
        );
        let avant = Portail::lire(
            "hyprdesk",
            "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.hyprdesk\nInterfaces=org.freedesktop.impl.portal.Wallpaper;\n",
        );
        let apres = Portail::lire("hyprdesk", &crate::filechooser::portal_file());
        let d = vec!["hyprdesk".to_string()];
        let ps = [gtk.clone(), avant];
        assert_eq!(
            backend_du_portail(Some(&c), &ps, &d).map(|p| p.nom.as_str()),
            Some("gtk")
        );
        let ps = [gtk, apres];
        assert_eq!(
            backend_du_portail(Some(&c), &ps, &d).map(|p| p.nom.as_str()),
            Some("hyprdesk")
        );
        // Pas encore déclarée (geste root avant release) : dite sous le
        // choix, grisée, quel que soit le choix.
        let e = Etat {
            installed: vec![Backend::Gtk],
            verdicts: vec![(Backend::Gtk, Ok(()))],
            in_conf: Some("gtk".into()),
            ..Etat::default()
        };
        let attend = |l: &[(bool, String)]| {
            l.iter()
                .any(|(ok, t)| *ok && t.contains("hyprdesk") && t.contains("prochaine version"))
        };
        assert!(attend(&lines(&e, None)), "{:?}", lines(&e, None));
        assert!(attend(&lines(&e, Some(Backend::Gtk))));
        // Choisie et posée : en place, sans la ligne d'attente.
        let e = Etat {
            installed: vec![Backend::Gtk, Backend::Hyprdesk],
            verdicts: vec![(Backend::Gtk, Ok(())), (Backend::Hyprdesk, Ok(()))],
            in_conf: Some("hyprdesk;gtk".into()),
            ..Etat::default()
        };
        let l = lines(&e, Some(Backend::Hyprdesk));
        assert!(
            l.iter()
                .any(|(ok, t)| *ok && t.contains("hyprdesk") && t.contains("en place")),
            "{l:?}"
        );
        assert!(!attend(&l));
        // Choisie, socle muet : la raison est la sienne.
        let t = refus_texte(Backend::Hyprdesk, Refus::Muet, &d);
        assert!(t.contains("hyprdesk-portal"), "{t}");
    }

    #[test]
    fn implementation_choisie_par_le_portail() {
        let gtk = Portail::lire(
            "gtk",
            "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.gtk\nInterfaces=org.freedesktop.impl.portal.FileChooser;org.freedesktop.impl.portal.Print;\nUseIn=gnome\n",
        );
        assert_eq!(gtk.bus, "org.freedesktop.impl.portal.desktop.gtk");
        assert_eq!(gtk.use_in, vec!["gnome"]);
        let ps = vec![
            Portail::lire(
                "gnome",
                "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.gnome\nInterfaces=org.freedesktop.impl.portal.FileChooser;\nUseIn=gnome\n",
            ),
            gtk,
            Portail::lire(
                "hyprland",
                "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.hyprland\nInterfaces=org.freedesktop.impl.portal.Screenshot;\nUseIn=Hyprland\n",
            ),
        ];
        let hypr = vec!["Hyprland".to_string()];
        let nom = |conf: Option<&str>, d: &[String]| {
            backend_du_portail(conf, &ps, d).map(|p| p.nom.clone())
        };
        // hyprland ne sait pas le dialogue : gtk ensuite.
        assert_eq!(nom(Some(SYSTEM), &hypr).as_deref(), Some("gtk"));
        // La ligne du dialogue l'emporte sur default : GNOME, sur la foi
        // du .portal (d'où le Ctrl+O muet).
        let g = format!("[preferred]\n{FILECHOOSER}=gnome\ndefault=gtk\n");
        assert_eq!(nom(Some(&g), &hypr).as_deref(), Some("gnome"));
        assert_eq!(nom(Some("[preferred]\ndefault=none\n"), &hypr), None);
        assert_eq!(
            nom(Some("[preferred]\ndefault=*\n"), &hypr).as_deref(),
            Some("gnome")
        );
        // Sans préférences : UseIn des bureaux déclarés, sinon gtk.
        assert_eq!(nom(None, &["GNOME".to_string()]).as_deref(), Some("gnome"));
        assert_eq!(nom(None, &hypr).as_deref(), Some("gtk"));
        // Un nom sans .portal (hyprdesk, avant sa release) est passé.
        assert_eq!(
            nom(Some("[preferred]\ndefault=hyprdesk;gtk\n"), &hypr).as_deref(),
            Some("gtk")
        );
    }

    #[test]
    fn lignes_du_portail_en_cours() {
        let r = roots("portail-en-cours");
        let p = r.system.join("portals");
        std::fs::write(
            p.join("gnome.portal"),
            "[portal]\nDBusName=bus.gnome\nInterfaces=org.freedesktop.impl.portal.FileChooser;\nUseIn=gnome\n",
        )
        .unwrap();
        std::fs::write(
            p.join("gtk.portal"),
            "[portal]\nDBusName=bus.gtk\nInterfaces=org.freedesktop.impl.portal.FileChooser;\n",
        )
        .unwrap();
        std::fs::create_dir_all(r.config.join("xdg-desktop-portal")).unwrap();
        std::fs::write(r.portals_conf(), portals_conf(SYSTEM, Backend::Gnome)).unwrap();
        let bureau = vec!["hyprdesk".to_string(), "Hyprland".to_string()];
        let bus = |n: &str| match n {
            "bus.gtk" => Some(INTRO_GTK.to_string()),
            "bus.gnome" => Some(INTRO_GNOME.to_string()),
            _ => None,
        };
        let l = lignes_du_portail(&r, &bureau, true, Some(Backend::Gnome), bus);
        assert!(
            l[0].0 && l[0].1.contains("XDG_CURRENT_DESKTOP=hyprdesk:Hyprland"),
            "{l:?}"
        );
        assert!(l[0].1.contains("hyprdesk-portals.conf"), "{l:?}");
        assert!(
            !l[1].0 && l[1].1.contains("gnome") && l[1].1.contains("Ctrl+O"),
            "{l:?}"
        );
        // Le portail d'une session Hyprland ne lit pas le fichier de
        // hyprdesk : gtk, qui sert le dialogue, et le désaccord est dit.
        let l = lignes_du_portail(
            &r,
            &["Hyprland".to_string()],
            false,
            Some(Backend::Gnome),
            bus,
        );
        assert!(l[0].1.contains("arrêté"), "{l:?}");
        assert!(l[1].0 && l[1].1.contains("gtk"), "{l:?}");
        assert!(l.iter().any(|(ok, t)| !ok && t.contains("GNOME")), "{l:?}");
        // Muette.
        let l = lignes_du_portail(&r, &["Hyprland".to_string()], true, None, |_| None);
        assert!(!l[1].0, "{l:?}");
        assert_eq!(l.len(), 2);
        assert_eq!(
            parse_environ(b"HOME=/home/moi\0XDG_CURRENT_DESKTOP=hyprdesk:Hyprland\0VIDE=\0"),
            vec![
                ("HOME".to_string(), "/home/moi".to_string()),
                (
                    "XDG_CURRENT_DESKTOP".to_string(),
                    "hyprdesk:Hyprland".to_string()
                ),
                ("VIDE".to_string(), String::new()),
            ]
        );
        assert_eq!(bureaux("hyprdesk:Hyprland"), bureau);
        let env = parse_environ(b"HOME=/home/moi\0XDG_CONFIG_HOME=/ailleurs\0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let pr = Roots::from_vars(get);
        assert_eq!(pr.config, PathBuf::from("/ailleurs"));
        assert_eq!(pr.data, PathBuf::from("/home/moi/.local/share"));
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn fichier_que_le_portail_lit() {
        let r = roots("conf-lu");
        let desktops = vec!["hyprdesk".to_string(), "Hyprland".to_string()];
        // Rien : le choix par défaut du portail.
        assert_eq!(conf_lu(&r, &desktops), None);
        // Le fichier du système, lu pour hyprland faute de celui de hyprdesk.
        std::fs::write(r.system.join("hyprland-portals.conf"), SYSTEM).unwrap();
        assert_eq!(
            conf_lu(&r, &desktops),
            Some(r.system.join("hyprland-portals.conf"))
        );
        // La copie de l'utilisateur pour hyprdesk l'emporte.
        std::fs::create_dir_all(r.config.join("xdg-desktop-portal")).unwrap();
        std::fs::write(r.portals_conf(), SYSTEM).unwrap();
        assert_eq!(conf_lu(&r, &desktops), Some(r.portals_conf()));
        // Un autre bureau d'abord dans la liste l'emporte à son tour.
        std::fs::write(
            r.config
                .join("xdg-desktop-portal")
                .join("autre-portals.conf"),
            SYSTEM,
        )
        .unwrap();
        assert_eq!(
            conf_lu(&r, &["Autre".to_string()]),
            Some(
                r.config
                    .join("xdg-desktop-portal")
                    .join("autre-portals.conf")
            )
        );
    }

    #[test]
    fn les_preferences_livrees_sont_la_constante() {
        // Le fichier livré et la base de reprise ne doivent pas diverger :
        // MLG-384 et suivants y ajouteront les interfaces de hyprdesk.
        let asset = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("hyprdesk-portals.conf");
        assert_eq!(std::fs::read_to_string(asset).unwrap(), PORTE_SYSTEM);
    }

    #[test]
    fn qt_et_environnement() {
        assert_eq!(qt_plan(None, Backend::Gtk), Qt::Env);
        assert_eq!(qt_plan(Some("qt6ct"), Backend::Gtk), Qt::Ct);
        assert_eq!(qt_plan(Some("kde"), Backend::Kde), Qt::Already);
        assert_eq!(qt_plan(Some("kde"), Backend::Gtk), Qt::Leave("kde".into()));
        assert!(env_vars(None, |_| None).is_empty());
        assert_eq!(
            env_vars(Some(Backend::Gtk), |_| None),
            vec![
                ("GTK_USE_PORTAL", "1"),
                ("GDK_DEBUG", "portals"),
                ("QT_QPA_PLATFORMTHEME", "xdgdesktopportal")
            ]
        );
        // Ce que la session règle ailleurs reste à elle…
        let ailleurs = |k: &str| match k {
            "GDK_DEBUG" => Some("events".to_string()),
            "QT_QPA_PLATFORMTHEME" => Some("kde".to_string()),
            _ => None,
        };
        assert_eq!(
            env_vars(Some(Backend::Gtk), ailleurs),
            vec![("GTK_USE_PORTAL", "1")]
        );
        // …mais une valeur posée par hyprdesk lui-même est reconduite.
        let nous = |k: &str| (k == "QT_QPA_PLATFORMTHEME").then(|| "xdgdesktopportal".to_string());
        assert!(
            env_vars(Some(Backend::Kde), nous)
                .contains(&("QT_QPA_PLATFORMTHEME", "xdgdesktopportal"))
        );
    }

    #[test]
    fn drapeaux() {
        let a = flags_add("--ozone-platform-hint=auto");
        assert_eq!(a, format!("--ozone-platform-hint=auto\n{PORTAL_FLAG}\n"));
        assert_eq!(flags_add(&a), a);
        assert_eq!(flags_remove(&a), "--ozone-platform-hint=auto\n");
        assert_eq!(flags_remove(&flags_add("")), "");
    }

    #[test]
    fn signets() {
        let k = xbel_bookmarks(XBEL);
        assert_eq!(
            k,
            vec![Bookmark {
                uri: "file:///home/moi/Projets%20A".into(),
                name: Some("Projets & co".into())
            }]
        );
        let g = gtk_bookmarks("file:///home/moi/Documents Docs\nfile:///srv\n\n");
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].name.as_deref(), Some("Docs"));
        assert_eq!(g[1].name, None);
        // KDE → GTK : le signet manquant, une fois.
        let gtk = gtk_add("file:///srv", &k);
        assert_eq!(
            gtk,
            "file:///srv\nfile:///home/moi/Projets%20A Projets & co\n"
        );
        assert_eq!(gtk_add(&gtk, &k), gtk);
        // GTK → KDE : avant </xbel>, échappé, sans doubler le dossier personnel.
        let add = gtk_bookmarks("file:///home/moi Moi\nfile:///srv/a<b>\nsftp://x/y\n");
        let x = xbel_add(XBEL, &add);
        assert!(
            x.contains(" <bookmark href=\"file:///srv/a&lt;b&gt;\">\n  <title>a&lt;b&gt;</title>")
        );
        assert_eq!(x.matches("file:///home/moi\"").count(), 1);
        assert!(!x.contains("sftp://") && x.trim_end().ends_with("</xbel>"));
        assert_eq!(xbel_add(&x, &add), x);
        // Fichier absent : créé.
        let neuf = xbel_add("", &add);
        assert!(neuf.starts_with("<?xml") && xbel_bookmarks(&neuf).len() == 2);
    }

    #[test]
    fn version_du_portail() {
        assert_eq!(parse_version("u 4\n"), Some(4));
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn poser_puis_retirer() {
        let r = roots("poser");
        std::fs::write(r.system.join("hyprdesk-portals.conf"), SYSTEM).unwrap();
        let qt6 = r.config.join("qt6ct").join("qt6ct.conf");
        std::fs::create_dir_all(qt6.parent().unwrap()).unwrap();
        std::fs::write(&qt6, "[Appearance]\nstandard_dialogs=gtk3\n").unwrap();
        let flags = r.config.join("electron-flags.conf");
        // Fichier de dotfiles, lié dans ~/.config.
        let dot = r.data.join("dotfiles-electron-flags.conf");
        std::fs::write(&dot, "--ozone-platform-hint=auto").unwrap();
        std::os::unix::fs::symlink(&dot, &flags).unwrap();
        std::fs::create_dir_all(r.config.join("gtk-3.0")).unwrap();
        std::fs::write(r.gtk_bookmarks(), "file:///srv Serveur\n").unwrap();
        std::fs::write(r.kde_places(), XBEL).unwrap();

        let done = apply(&r, Some(Backend::Kde), Some("qt6ct")).unwrap();
        assert_eq!(done.len(), 4, "{done:?}");
        let conf = std::fs::read_to_string(r.portals_conf()).unwrap();
        assert_eq!(chosen_in_conf(&conf).as_deref(), Some("kde"));
        assert!(!bak_of(&r.portals_conf()).exists(), "rien à sauvegarder");
        assert_eq!(
            ini_get(
                &std::fs::read_to_string(&qt6).unwrap(),
                "Appearance",
                "standard_dialogs"
            )
            .as_deref(),
            Some("xdgdesktopportal")
        );
        assert!(bak_of(&qt6).is_file() && bak_of(&flags).is_file());
        assert!(
            std::fs::read_to_string(&flags)
                .unwrap()
                .contains(PORTAL_FLAG)
        );
        let places = std::fs::read_to_string(r.kde_places()).unwrap();
        assert!(places.contains("file:///srv") && places.contains("<title>Serveur</title>"));
        // Rejoué : rien ne change.
        assert!(
            apply(&r, Some(Backend::Kde), Some("qt6ct"))
                .unwrap()
                .is_empty()
        );
        // Retiré : portail d'avant (aucun), valeur qt6ct d'avant, drapeau ôté.
        apply(&r, None, Some("qt6ct")).unwrap();
        assert!(!r.portals_conf().exists());
        assert!(!r.portals_conf().parent().unwrap().exists());
        assert_eq!(
            std::fs::read_to_string(&qt6).unwrap(),
            "[Appearance]\nstandard_dialogs=gtk3\n"
        );
        // À l'octet près, à travers le lien : la fin de ligne absente
        // d'avant reste absente.
        assert!(
            std::fs::symlink_metadata(&flags)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(&flags).unwrap(),
            "--ozone-platform-hint=auto"
        );

        // Un fichier du portail de l'utilisateur revient tel quel.
        let perso = "[preferred]\ndefault=hyprland;kde\n";
        std::fs::create_dir_all(r.portals_conf().parent().unwrap()).unwrap();
        std::fs::write(r.portals_conf(), perso).unwrap();
        apply(&r, Some(Backend::Gtk), None).unwrap();
        assert!(bak_of(&r.portals_conf()).is_file());
        // GTK : les signets de KDE rejoignent ceux de GTK.
        assert!(
            std::fs::read_to_string(r.gtk_bookmarks())
                .unwrap()
                .contains("Projets%20A")
        );
        apply(&r, None, None).unwrap();
        assert_eq!(std::fs::read_to_string(r.portals_conf()).unwrap(), perso);
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }
}
