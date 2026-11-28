//! Dialogue de fichiers unique (MLG-368) : un même dialogue d'ouverture et
//! d'enregistrement pour toutes les applications, celui d'une implémentation
//! du portail `xdg-desktop-portal` (FileChooser) choisie dans Réglages →
//! Applications (`file_dialog = "gtk" | "kde" | "gnome"`, vide : chaque
//! application garde le sien).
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
//! `hyprdesk doctor` dit si le portail répond, et si l'implémentation choisie
//! est installée et répond ([`rapport`]).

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
/// garantit l'égalité) : la capture et les raccourcis globaux restent à
/// hyprland, le reste à gtk. Sert de base quand le fichier système n'est pas
/// encore posé.
const PORTE_SYSTEM: &str = r"# Préférences du portail pour le bureau hyprdesk (MLG-382) : la capture
# (écran, fenêtre) et les raccourcis globaux restent à hyprland ; le reste à
# gtk, dialogue de fichiers compris (le choix de Réglages → Applications
# écrit la copie de l'utilisateur, ~/.config/xdg-desktop-portal/). Les
# interfaces servies par hyprdesk lui reviendront avec son backend
# (MLG-384 et suivants).
[preferred]
default=gtk
org.freedesktop.impl.portal.ScreenCast=hyprland
org.freedesktop.impl.portal.Screenshot=hyprland
org.freedesktop.impl.portal.GlobalShortcuts=hyprland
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
}

impl Backend {
    pub const ALL: [Backend; 3] = [Backend::Gtk, Backend::Kde, Backend::Gnome];

    /// Valeur de `file_dialog`, et nom du fichier `<id>.portal`.
    pub fn id(self) -> &'static str {
        match self {
            Backend::Gtk => "gtk",
            Backend::Kde => "kde",
            Backend::Gnome => "gnome",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backend::Gtk => "GTK",
            Backend::Kde => "KDE",
            Backend::Gnome => "GNOME",
        }
    }

    /// Paquet qui le fournit (Arch Linux).
    pub fn package(self) -> &'static str {
        match self {
            Backend::Gtk => "xdg-desktop-portal-gtk",
            Backend::Kde => "xdg-desktop-portal-kde",
            Backend::Gnome => "xdg-desktop-portal-gnome",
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

/// Le choix réglé (`file_dialog`) : `None` pour « chaque application ».
pub fn choice(value: &str) -> Option<Backend> {
    Backend::from_id(value)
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
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let dir = |var: &str, rel: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(rel))
        };
        let dirs = |var: &str, defaut: &str| {
            std::env::var(var)
                .unwrap_or_else(|_| defaut.to_string())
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
pub fn installed(roots: &Roots) -> Vec<Backend> {
    Backend::ALL
        .into_iter()
        .filter(|b| {
            std::fs::read_to_string(
                roots
                    .system
                    .join("portals")
                    .join(format!("{}.portal", b.id())),
            )
            .is_ok_and(|c| portal_interfaces(&c).contains(&FILECHOOSER))
        })
        .collect()
}

// --- Préférences du portail ---------------------------------------------------

/// Préférences du portail avec le dialogue `b` : celles de `base` (le
/// fichier en place, ou celui du système), la ligne du dialogue remplacée ou
/// ajoutée en tête de `[preferred]`. Rejouée sur son résultat, ne change rien.
pub fn portals_conf(base: &str, b: Backend) -> String {
    let line = format!("{FILECHOOSER}={}", b.id());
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
    out.join("\n") + "\n"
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

/// Reprise (MLG-382) : la valeur du dialogue posée par les versions d'avant
/// dans hyprland-portals.conf part dans hyprdesk-portals.conf, et le fichier
/// de hyprland redevient celui d'avant hyprdesk (sa copie
/// `.avant-hyprdesk.bak`, ou il saute) — hyprdesk ne le touche plus. Rien à
/// faire si l'ancien fichier n'est pas le nôtre. Rend le message à signaler.
pub fn reprise(roots: &Roots) -> Result<Option<String>, String> {
    let conf = roots.portals_conf();
    let ancien = roots.ancien_conf();
    let Ok(texte) = std::fs::read_to_string(&ancien) else {
        return Ok(None);
    };
    if !texte.starts_with(MARK) {
        return Ok(None);
    }
    if !conf.exists() {
        let base = std::fs::read_to_string(roots.system_conf())
            .unwrap_or_else(|_| PORTE_SYSTEM.to_string());
        let contenu = match chosen_in_conf(&texte).as_deref().and_then(choice) {
            Some(b) => portals_conf(&base, b),
            None => base,
        };
        write(&conf, &contenu)?;
    }
    clear_portal_conf(&ancien)?;
    Ok(Some(crate::tr!(
        "dialogue de fichiers repris de hyprland-portals.conf : {c}",
        c = conf.display()
    )))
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
            write(&conf, &portals_conf(&base, b))?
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
    if portal_changed && !cfg!(test) {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "try-restart", "xdg-desktop-portal.service"])
            .status();
    }
    Ok(done)
}

/// Retire le fichier du portail posé par hyprdesk : celui d'avant revient,
/// ou le fichier saute s'il n'y en avait pas.
fn clear_portal_conf(conf: &Path) -> Result<bool, String> {
    let ours = std::fs::read_to_string(conf).is_ok_and(|t| t.starts_with(MARK));
    if !ours {
        return Ok(false);
    }
    let bak = bak_of(conf);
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
    /// L'implémentation choisie répond sur le bus.
    pub backend_ok: bool,
    /// Ce que le fichier du portail désigne.
    pub in_conf: Option<String>,
    /// Thème de plateforme Qt de la session.
    pub qt_theme: Option<String>,
    /// Signets du dialogue choisi.
    pub bookmarks: usize,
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
    Etat {
        installed: installed(roots),
        portal: portal_version(),
        backend_ok: b.is_some_and(backend_responds),
        in_conf: std::fs::read_to_string(roots.portals_conf())
            .ok()
            .and_then(|t| chosen_in_conf(&t)),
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

/// L'implémentation répond (démarrée au besoin par le bus).
pub fn backend_responds(b: Backend) -> bool {
    busctl(&[
        "call",
        &b.bus_name(),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Peer",
        "Ping",
    ])
    .is_some()
}

/// Lignes d'état (Réglages et `doctor`) : le portail, le dialogue choisi,
/// Qt et les signets.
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
                p0 = Backend::ALL.map(|b| b.package()).join(", ")
            ),
        ),
    });
    let Some(b) = b else {
        out.push((
            true,
            crate::i18n::tr("dialogue : celui de chaque application").to_string(),
        ));
        return out;
    };
    if !e.installed.contains(&b) {
        out.push((
            false,
            crate::tr!(
                "dialogue {l} : non installé (paquet {p})",
                l = b.label(),
                p = b.package()
            ),
        ));
    } else if !e.backend_ok {
        out.push((
            false,
            crate::tr!(
                "dialogue {l} : installé, ne répond pas sur le bus",
                l = b.label()
            ),
        ));
    } else if e.in_conf.as_deref() != Some(b.id()) {
        out.push((
            false,
            crate::tr!(
                "dialogue {l} : pas encore posé dans hyprdesk-portals.conf (choisissez-le de nouveau)",
                l = b.label()
            ),
        ));
    } else {
        out.push((true, crate::tr!("dialogue {l} : en place", l = b.label())));
    }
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

/// Section « Dialogue de fichiers » de `hyprdesk doctor`.
pub fn rapport(value: &str) -> String {
    let roots = Roots::from_env();
    let b = choice(value);
    let e = etat(&roots, b);
    let mut s = crate::i18n::tr("Dialogue de fichiers (Réglages → Applications) :").to_string();
    for (ok, l) in lines(&e, b) {
        s += &format!("\n  {} {l}", if ok { "✓" } else { "✗" });
    }
    // Quel fichier le portail lit vraiment (MLG-382), dans l'ordre de
    // xdg-desktop-portal : bureaux déclarés, dossier par dossier.
    let desktops = crate::autostart::current_desktops();
    s += &match conf_lu(&roots, &desktops) {
        Some(p) => format!(
            "\n  {} {}",
            "✓",
            crate::tr!("le portail lit : {f}", f = p.display())
        ),
        None => format!(
            "\n  {} {}",
            "✓",
            crate::i18n::tr("aucun fichier de préférences : choix par défaut du portail")
        ),
    };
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
        assert_eq!(choice(""), None);
    }

    #[test]
    fn preferences_du_portail() {
        let c = portals_conf(SYSTEM, Backend::Kde);
        assert_eq!(
            c,
            format!("{MARK}\n[preferred]\n{FILECHOOSER}=kde\ndefault=hyprland;gtk\n")
        );
        // Rejouée, rien ne bouge ; un autre choix remplace la ligne.
        assert_eq!(portals_conf(&c, Backend::Kde), c);
        let g = portals_conf(&c, Backend::Gtk);
        assert_eq!(g.matches(FILECHOOSER).count(), 1);
        assert_eq!(chosen_in_conf(&g).as_deref(), Some("gtk"));
        // Sans base : les préférences livrées pour hyprdesk (MLG-382) —
        // capture et raccourcis globaux à hyprland, le reste à gtk.
        let vide = portals_conf("", Backend::Gnome);
        assert!(vide.contains("default=gtk"));
        assert!(vide.contains("org.freedesktop.impl.portal.ScreenCast=hyprland"));
        assert!(vide.ends_with("=gnome\n"));
        // Les autres préférences de l'utilisateur restent.
        let perso =
            "[preferred]\ndefault=hyprland;kde\norg.freedesktop.impl.portal.Secret=kwallet\n";
        let p = portals_conf(perso, Backend::Gtk);
        assert!(p.contains("Secret=kwallet") && p.contains("default=hyprland;kde"));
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
        // Les versions d'avant ont écrit hyprland-portals.conf (choix gtk).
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
        let msg = reprise(&r).unwrap().expect("reprise faite");
        assert!(msg.contains("hyprland-portals.conf"), "{msg}");
        assert!(!ancien.exists());
        let conf = std::fs::read_to_string(r.portals_conf()).unwrap();
        assert_eq!(chosen_in_conf(&conf).as_deref(), Some("gtk"));
        assert!(conf.contains("ScreenCast=hyprland"));
        // Le fichier d'hyprland d'avant l'utilisateur revient de sa copie.
        std::fs::write(&ancien, format!("{MARK}\n[preferred]\n{FILECHOOSER}=kde\n")).unwrap();
        std::fs::write(bak_of(&ancien), "[preferred]\n").unwrap();
        reprise(&r).unwrap().expect("reprise du choix");
        assert_eq!(std::fs::read_to_string(&ancien).unwrap(), "[preferred]\n");
        // Un fichier de hyprland qui n'est pas le nôtre reste à lui.
        std::fs::write(&ancien, "[preferred]\ndefault=gtk\n").unwrap();
        let _ = std::fs::remove_file(r.portals_conf());
        assert_eq!(reprise(&r).unwrap(), None);
        assert_eq!(
            std::fs::read_to_string(&ancien).unwrap(),
            "[preferred]\ndefault=gtk\n"
        );
        assert!(!r.portals_conf().exists());
        // Rejouée sans ancien fichier : rien.
        let _ = std::fs::remove_file(&ancien);
        assert_eq!(reprise(&r).unwrap(), None);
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
