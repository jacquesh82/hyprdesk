//! Intégration du rôle « Fichiers » de `crate::apps` (`inode/directory`).
//! Scout fournit sa propre navigation et son aperçu. Les gestionnaires
//! externes peuvent s'intégrer avec leurs commandes et menus natifs.
//!
//! - **Afficher dans le dossier** : le dossier du fichier s'ouvre dans le
//!   gestionnaire, le fichier sélectionné — Thunar par son interface
//!   `org.xfce.FileManager` (`DisplayFolderAndSelect`), Nautilus et Dolphin
//!   par `--select`. Un gestionnaire inconnu ouvre le dossier, sans
//!   sélection (le nom `org.freedesktop.FileManager1` est revendiqué par
//!   plusieurs gestionnaires installés ensemble : l'activer ouvrirait l'un
//!   d'eux au hasard, pas celui qui est choisi).
//! - **La même demande faite par une autre application** (navigateur,
//!   messagerie) passe, elle, par ce nom : quand HyprFiles est choisi, son
//!   service est posé pour l'utilisateur, avant ceux du système ; il est
//!   retiré quand on choisit un autre gestionnaire (MLG-789).
//! - **Coup d'œil dans son menu** : une action « Coup d'œil »
//!   (`hyprdesk quicklook %F`) posée dans le gestionnaire choisi — action
//!   personnalisée de Thunar (`uca.xml`, copié d'abord en
//!   `.avant-hyprdesk.bak`), script Nautilus, menu de service Dolphin,
//!   action Nemo. Posée au démarrage du démon et au choix du gestionnaire.
//! - **État** : ce qui est relié, le thème qui le suit, les signets et les
//!   volumes de sa barre latérale (`gvfs` pour les gestionnaires GTK), dans
//!   Réglages → Applications et `hyprdesk doctor`.
//!
//! Service du cœur, comme le Coup d'œil : la recherche de fichiers, le
//! Coup d'œil et les icônes du bureau l'appellent.

use std::path::{Path, PathBuf};

/// Suffixe de la copie d'un fichier d'une autre application.
const BAK: &str = ".avant-hyprdesk.bak";
/// Identifiant de l'action posée dans `uca.xml` de Thunar.
const UCA_ID: &str = "hyprdesk-quicklook";
/// Nom des fichiers posés pour Dolphin et Nemo.
const FILE_ID: &str = "hyprdesk-quicklook";

/// Gestionnaire de fichiers connu, d'après son entrée `.desktop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Scout,
    Thunar,
    Nautilus,
    Dolphin,
    Nemo,
    /// Un autre : le dossier s'ouvre, sans sélection ni action.
    Other,
}

impl Kind {
    /// D'après l'identifiant `.desktop` (`thunar`, `org.gnome.Nautilus`…).
    pub fn of(desktop_id: &str) -> Self {
        let id = desktop_id.trim_end_matches(".desktop").to_ascii_lowercase();
        let last = id.rsplit('.').next().unwrap_or(&id);
        match last {
            "hyprfiles" | "kinesis-scout" | "hyprdesk-scout" => Self::Scout,
            "thunar" => Self::Thunar,
            "nautilus" => Self::Nautilus,
            "dolphin" => Self::Dolphin,
            "nemo" => Self::Nemo,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Scout => "HyprFiles",
            Self::Thunar => "Thunar",
            Self::Nautilus => "Nautilus",
            Self::Dolphin => "Dolphin",
            Self::Nemo => "Nemo",
            Self::Other => "",
        }
    }

    /// Bâti sur GTK : sa barre latérale lit les signets GTK et doit à gvfs
    /// ses volumes montés.
    pub fn gtk(self) -> bool {
        matches!(self, Self::Thunar | Self::Nautilus | Self::Nemo)
    }
}

/// Comment montrer un fichier dans le gestionnaire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reveal {
    Scout {
        program: String,
        path: PathBuf,
    },
    /// Thunar : `DisplayFolderAndSelect(dossier, nom, écran, démarrage)`.
    Xfce {
        folder_uri: String,
        name: String,
    },
    /// Commande du gestionnaire (`nautilus --select <chemin>`).
    Command(Vec<String>),
    /// Le dossier s'ouvre, sans sélection.
    OpenFolder(PathBuf),
}

/// Plan pour montrer `path` (fichier ou dossier) dans le gestionnaire
/// `kind` ; `program` : le programme de son entrée (`nautilus`). La racine,
/// sans dossier parent, s'ouvre elle-même.
pub fn reveal_plan(kind: Kind, program: &str, path: &Path) -> Reveal {
    if kind == Kind::Scout {
        return Reveal::Scout {
            program: program.into(),
            path: path.to_path_buf(),
        };
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Reveal::OpenFolder(path.to_path_buf());
    };
    match kind {
        Kind::Thunar => Reveal::Xfce {
            folder_uri: crate::filechooser::file_uri(parent),
            name: name.to_string_lossy().into_owned(),
        },
        Kind::Nautilus | Kind::Dolphin => Reveal::Command(vec![
            program.to_string(),
            "--select".into(),
            path.display().to_string(),
        ]),
        Kind::Scout | Kind::Nemo | Kind::Other => Reveal::OpenFolder(parent.to_path_buf()),
    }
}

/// Préférence explicite du rôle « Fichiers », puis Scout s’il est livré,
/// puis l’association système (`inode/directory`).
pub fn chosen(apps: &std::collections::BTreeMap<String, String>) -> Option<String> {
    if apps.get("files").is_some_and(|value| value == "@system") {
        return crate::apps::role("files").and_then(crate::apps::system_default);
    }
    apps.get("files")
        .cloned()
        .or_else(|| {
            (scout_installed() && crate::launch::find_desktop_file(SCOUT_DESKTOP_ID).is_some())
                .then(|| SCOUT_DESKTOP_ID.to_owned())
        })
        .or_else(|| crate::apps::role("files").and_then(crate::apps::system_default))
        .map(|v| v.trim_end_matches(".desktop").to_string())
}

/// Programme de l'entrée `.desktop` `id` (premier mot de son `Exec`) ; à
/// défaut, l'identifiant lui-même (une commande).
fn program_of(id: &str) -> String {
    crate::launch::find_desktop_file(id)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| crate::launch::parse_desktop_entry(&s, ""))
        .and_then(|e| crate::launch::exec_program(&e.exec))
        .unwrap_or_else(|| id.to_string())
}

/// Montre `path` dans le gestionnaire choisi, le fichier sélectionné. À
/// appeler hors du fil de l'interface (appel au bus borné à 3 s).
pub fn reveal(
    apps: &std::collections::BTreeMap<String, String>,
    path: &Path,
) -> Result<(), String> {
    let id = chosen(apps).unwrap_or_default();
    let kind = Kind::of(&id);
    let plan = reveal_plan(kind, &program_of(&id), path);
    run(plan)
}

fn run(plan: Reveal) -> Result<(), String> {
    match plan {
        Reveal::Xfce { folder_uri, name } => {
            let r: Result<(), String> = crate::bus::appeler(
                crate::bus::Bus::Session,
                crate::bus::Activation::Permise,
                crate::bus::Cible {
                    nom: "org.xfce.FileManager",
                    chemin: "/org/xfce/FileManager",
                    iface: "org.xfce.FileManager",
                },
                "DisplayFolderAndSelect",
                &(folder_uri.as_str(), name.as_str(), "", ""),
            );
            if r.is_ok() {
                return Ok(());
            }
            // Thunar injoignable : le dossier, sans sélection.
            match crate::filechooser::path_of_uri(&folder_uri) {
                Some(dir) => crate::launch::open_path_checked(&dir),
                None => Err(folder_uri),
            }
        }
        Reveal::Scout { program, path } => {
            detached(&program, [std::ffi::OsStr::new("reveal"), path.as_os_str()])
        }
        Reveal::Command(argv) => {
            let (prog, args) = argv.split_first().ok_or("commande vide")?;
            detached(prog, args)
        }
        Reveal::OpenFolder(dir) => crate::launch::open_path_checked(&dir),
    }
}

fn detached(
    program: &str,
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) -> Result<(), String> {
    use std::process::{Command, Stdio};
    Command::new("setsid")
        .arg("-f")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("{program} : {e}"))
        .and_then(|status| {
            status
                .success()
                .then_some(())
                .ok_or_else(|| format!("{program} : {status}"))
        })
}

pub const SCOUT_DESKTOP_ID: &str = "io.github.jacquesh82.HyprFiles";

/// Ouvre un dossier avec le gestionnaire choisi dans Hyprdesk.
pub fn browse(
    apps: &std::collections::BTreeMap<String, String>,
    path: &Path,
) -> Result<(), String> {
    if let Some(id) = chosen(apps)
        && Kind::of(&id) == Kind::Scout
    {
        detached(
            &program_of(&id),
            [std::ffi::OsStr::new("open"), path.as_os_str()],
        )
    } else {
        crate::launch::open_path_checked(path)
    }
}

// -- Raccourci des fichiers (`keys.files`, MLG-441) -----------------------------

/// Programme de HyprFiles.
const SCOUT_PROGRAM: &str = "kinesis-scout";

/// Le programme de HyprFiles tel qu'il est installé : son nom, ou celui
/// d'avant pour un HyprFiles plus ancien que hyprdesk.
pub fn scout_program() -> String {
    crate::companion::dans_le_path(SCOUT_PROGRAM).unwrap_or_else(|| SCOUT_PROGRAM.into())
}

/// HyprFiles est installé (`kinesis-scout` dans le PATH).
pub fn scout_installed() -> bool {
    crate::companion::dans_le_path(SCOUT_PROGRAM).is_some()
}

/// Ce que `hyprdesk files` ouvre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesOpen {
    /// HyprFiles, sans argument : sa dernière fenêtre, ou une neuve.
    Scout,
    /// kinesis-scout absent : le gestionnaire choisi dans Réglages →
    /// Applications (identifiant de son entrée).
    Chosen(String),
    /// Ni l'un ni l'autre : le dossier personnel, par l'association du système.
    Home,
}

/// HyprFiles d'abord ; sans lui, le gestionnaire choisi — pas une entrée de
/// HyprFiles restée sans son programme.
pub fn files_plan(scout: bool, chosen: Option<&str>) -> FilesOpen {
    if scout {
        return FilesOpen::Scout;
    }
    match chosen.filter(|id| Kind::of(id) != Kind::Scout) {
        Some(id) => FilesOpen::Chosen(id.to_string()),
        None => FilesOpen::Home,
    }
}

/// Nom lisible d'un gestionnaire (`Thunar`, sinon son identifiant).
fn manager_name(id: &str) -> String {
    match Kind::of(id) {
        Kind::Other => id.to_string(),
        k => k.label().to_string(),
    }
}

/// Ouvre les fichiers (`hyprdesk files`, raccourci `keys.files`).
/// `command` : la commande du rôle « Fichiers » (`crate::apps::command`).
pub fn open_files(
    apps: &std::collections::BTreeMap<String, String>,
    command: impl FnOnce() -> Option<String>,
) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into());
    match files_plan(scout_installed(), chosen(apps).as_deref()) {
        FilesOpen::Scout => {
            let scout = scout_program();
            crate::hypr::exec(&scout).or_else(|_| detached(&scout, [""; 0]))
        }
        FilesOpen::Chosen(id) => match command() {
            Some(cmd) => {
                crate::hypr::exec(&cmd).map_err(|e| format!("{} : {e}", manager_name(&id)))
            }
            None => crate::launch::open_path_checked(&home),
        },
        FilesOpen::Home => crate::launch::open_path_checked(&home),
    }
}

/// Ligne d'état du raccourci des fichiers (vrai : en ordre) ; aucune s'il est
/// coupé.
pub fn files_key_line(key: &str, scout: bool, chosen: Option<&str>) -> Option<(bool, String)> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    Some(match files_plan(scout, chosen) {
        FilesOpen::Scout => (
            true,
            crate::tr!("{k} ouvre HyprFiles (kinesis-scout)", k = k),
        ),
        FilesOpen::Chosen(id) => (
            false,
            crate::tr!(
                "kinesis-scout absent : {k} ouvre {m}, le gestionnaire choisi (Réglages → Applications)",
                k = k,
                m = manager_name(&id)
            ),
        ),
        FilesOpen::Home => (
            false,
            crate::tr!(
                "kinesis-scout absent et aucun gestionnaire choisi : {k} ouvre le dossier personnel",
                k = k
            ),
        ),
    })
}

// -- Action « Coup d'œil » dans le menu du gestionnaire -------------------------

/// Dossiers où vivent les actions des gestionnaires.
#[derive(Debug, Clone)]
pub struct Roots {
    /// `$XDG_CONFIG_HOME` (`~/.config`).
    pub config: PathBuf,
    /// `$XDG_DATA_HOME` (`~/.local/share`).
    pub data: PathBuf,
}

impl Roots {
    pub fn from_env() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let var = |k: &str, d: &str| {
            std::env::var_os(k)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(d))
        };
        Self {
            config: var("XDG_CONFIG_HOME", ".config"),
            data: var("XDG_DATA_HOME", ".local/share"),
        }
    }
}

/// Fichier qui porte l'action de `kind` ; `label` : nom du menu (le nom du
/// script, pour Nautilus).
pub fn action_file(kind: Kind, roots: &Roots, label: &str) -> Option<PathBuf> {
    Some(match kind {
        Kind::Thunar => roots.config.join("Thunar/uca.xml"),
        Kind::Nautilus => roots.data.join("nautilus/scripts").join(label),
        Kind::Dolphin => roots
            .data
            .join("kio/servicemenus")
            .join(format!("{FILE_ID}.desktop")),
        Kind::Nemo => roots
            .data
            .join("nemo/actions")
            .join(format!("{FILE_ID}.nemo_action")),
        Kind::Scout | Kind::Other => return None,
    })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `exe` pour une ligne `Exec` : entre guillemets s'il le faut.
fn exec_word(exe: &str) -> String {
    if exe
        .chars()
        .any(|c| c.is_whitespace() || "\"'\\$`".contains(c))
    {
        format!(
            "\"{}\"",
            exe.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$")
                .replace('`', "\\`")
        )
    } else {
        exe.to_string()
    }
}

/// Bloc `<action>` de Thunar : tous les fichiers et dossiers, `%F`.
pub fn uca_action(exe: &str, label: &str, description: &str) -> String {
    format!(
        "<action>\n\t<icon>image-x-generic</icon>\n\t<name>{}</name>\n\t<submenu></submenu>\n\t\
         <unique-id>{UCA_ID}</unique-id>\n\t<command>{} quicklook %F</command>\n\t\
         <description>{}</description>\n\t<range></range>\n\t<patterns>*</patterns>\n\t\
         <directories/>\n\t<audio-files/>\n\t<image-files/>\n\t<other-files/>\n\t\
         <text-files/>\n\t<video-files/>\n</action>\n",
        xml_escape(label),
        xml_escape(&crate::launch::sh_quote(exe)),
        xml_escape(description),
    )
}

/// `uca.xml` avec l'action de hyprdesk : remplacée si elle y est (le
/// chemin du binaire suit), sinon ajoutée avant `</actions>` ; un fichier
/// vide ou sans `</actions>` devient un fichier neuf. Les autres actions
/// restent à l'octet près.
pub fn uca_with(xml: &str, action: &str) -> String {
    let marker = format!("<unique-id>{UCA_ID}</unique-id>");
    if let Some(at) = xml.find(&marker)
        && let Some(start) = xml[..at].rfind("<action>")
        && let Some(end) = xml[at..]
            .find("</action>")
            .map(|e| at + e + "</action>".len())
    {
        let end = if xml[end..].starts_with('\n') {
            end + 1
        } else {
            end
        };
        return format!("{}{action}{}", &xml[..start], &xml[end..]);
    }
    match xml.rfind("</actions>") {
        Some(close) => format!("{}{action}{}", &xml[..close], &xml[close..]),
        None => {
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n{action}</actions>\n")
        }
    }
}

/// Script Nautilus : les chemins de la sélection (une ligne chacun), sinon
/// les noms reçus (dossier courant).
pub fn nautilus_script(exe: &str) -> String {
    let exe = crate::launch::sh_quote(exe);
    format!(
        "#!/bin/sh\n# Posé par hyprdesk (MLG-369) : Coup d'œil sur la sélection.\n\
         if [ -n \"$NAUTILUS_SCRIPT_SELECTED_FILE_PATHS\" ]; then\n\
         \tIFS='\n'\n\tset -f\n\
         \texec {exe} quicklook $NAUTILUS_SCRIPT_SELECTED_FILE_PATHS\n\
         fi\nexec {exe} quicklook \"$@\"\n"
    )
}

/// Menu de service Dolphin (KIO) : tous les types, `%F`.
pub fn dolphin_servicemenu(exe: &str, label: &str) -> String {
    format!(
        "# Posé par hyprdesk (MLG-369).\n[Desktop Entry]\nType=Service\n\
         MimeType=all/all;\nActions=quicklook;\nX-KDE-Priority=TopLevel\n\n\
         [Desktop Action quicklook]\nName={label}\nIcon=image-x-generic\n\
         Exec={} quicklook %F\n",
        exec_word(exe)
    )
}

/// Action Nemo : une sélection, tout type.
pub fn nemo_action(exe: &str, label: &str, description: &str) -> String {
    format!(
        "# Posé par hyprdesk (MLG-369).\n[Nemo Action]\nName={label}\n\
         Comment={description}\nExec={} quicklook %F\nIcon-Name=image-x-generic\n\
         Selection=notnone\nExtensions=any;\n",
        exec_word(exe)
    )
}

/// Ce que la pose a fait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Posed {
    /// Action neuve dans ce fichier.
    Created(PathBuf),
    /// Déjà là ; mise à jour (chemin du binaire) ou inchangée.
    Kept(PathBuf),
}

fn bak_of(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(BAK);
    PathBuf::from(s)
}

/// Pose l'action « Coup d'œil » dans le gestionnaire `kind`. `exe` : le
/// binaire de hyprdesk. Un fichier d'une autre application (`uca.xml`, ou
/// un fichier du même nom qui n'est pas le nôtre) est copié une fois en
/// `.avant-hyprdesk.bak` avant d'être écrit. `None` : gestionnaire sans
/// action connue.
pub fn pose_action(kind: Kind, roots: &Roots, exe: &str) -> Result<Option<Posed>, String> {
    let label = crate::i18n::tr("Coup d'œil");
    let description = crate::i18n::tr("Aperçu du fichier par hyprdesk (Espace)");
    let Some(path) = action_file(kind, roots, label) else {
        return Ok(None);
    };
    let old = std::fs::read_to_string(&path).ok();
    let next = match kind {
        Kind::Thunar => uca_with(
            old.as_deref().unwrap_or(""),
            &uca_action(exe, label, description),
        ),
        Kind::Nautilus => nautilus_script(exe),
        Kind::Dolphin => dolphin_servicemenu(exe, label),
        Kind::Nemo => nemo_action(exe, label, description),
        Kind::Scout | Kind::Other => return Ok(None),
    };
    let ours = |s: &str| s.contains(UCA_ID) || s.contains("Posé par hyprdesk (MLG-369)");
    let existed = old.as_deref().is_some_and(ours);
    if old.as_deref() != Some(next.as_str()) {
        // Le fichier d'une autre application est gardé tel qu'il était.
        if let Some(o) = &old
            && (kind == Kind::Thunar || !ours(o))
        {
            let bak = bak_of(&path);
            if !bak.exists() {
                std::fs::write(&bak, o).map_err(|e| format!("{} : {e}", bak.display()))?;
            }
        }
        crate::apptheme::write_if_changed(&path, &next)?;
    }
    // Nautilus lance un script exécutable ; KIO (KF6) n'offre qu'un menu de
    // service exécutable.
    if matches!(kind, Kind::Nautilus | Kind::Dolphin) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    }
    Ok(Some(if existed {
        Posed::Kept(path)
    } else {
        Posed::Created(path)
    }))
}

/// L'action est posée pour `kind` (fichier présent et porteur de l'action).
pub fn action_posed(kind: Kind, roots: &Roots) -> Option<PathBuf> {
    let path = action_file(kind, roots, crate::i18n::tr("Coup d'œil"))?;
    let s = std::fs::read_to_string(&path).ok()?;
    (s.contains(UCA_ID) || s.contains("Posé par hyprdesk (MLG-369)")).then_some(path)
}

/// Au démarrage du démon : l'action suit le gestionnaire choisi et le
/// binaire en place. Rend le message à montrer quand elle vient d'être posée.
pub fn settle(apps: &std::collections::BTreeMap<String, String>) -> Result<Option<String>, String> {
    let Some(id) = chosen(apps) else {
        return Ok(None);
    };
    let kind = Kind::of(&id);
    let roots = Roots::from_env();
    if let Err(e) = settle_show(kind == Kind::Scout && scout_installed(), &roots.data) {
        tracing::warn!("{}", crate::tr!("gestionnaire de fichiers : {e}", e = e));
    }
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hyprdesk".into());
    Ok(match pose_action(kind, &roots, &exe)? {
        Some(Posed::Created(_)) => Some(crate::tr!(
            "« Coup d'œil » ajouté au menu contextuel de {m}",
            m = kind.label()
        )),
        _ => None,
    })
}

/// « Afficher dans le dossier » demandé par les autres applications
/// (`org.freedesktop.FileManager1`) : à HyprFiles s'il est choisi, sinon aux
/// services du système. Le service d'un autre est gardé.
fn settle_show(scout: bool, data: &Path) -> Result<(), String> {
    use hyprdesk_files::show;
    if scout {
        if show::owner(data).map_err(|e| e.to_string())? == show::Owner::Other {
            return Ok(());
        }
        // Un HyprFiles qui ne connaît pas le service refuse l'option : rien
        // n'est posé.
        return run_to_end(&scout_program(), [show::OPTION, "on"]);
    }
    if show::disable(data).map_err(|e| e.to_string())? {
        // dbus-broker ne relit les services que si on le lui demande.
        let _: Result<(), String> = crate::bus::appeler(
            crate::bus::Bus::Session,
            crate::bus::Activation::Jamais,
            crate::bus::Cible {
                nom: "org.freedesktop.DBus",
                chemin: "/org/freedesktop/DBus",
                iface: "org.freedesktop.DBus",
            },
            "ReloadConfig",
            &(),
        );
    }
    Ok(())
}

/// Lance `program` et attend sa fin ; son erreur est la sienne.
fn run_to_end<const N: usize>(program: &str, args: [&str; N]) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program} : {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&out.stderr);
    Err(format!(
        "{program} : {}",
        error.lines().next().unwrap_or_default()
    ))
}

// -- État : Réglages → Applications, doctor -------------------------------------

/// `~/…` pour un chemin du dossier personnel.
fn tilde(p: &Path) -> String {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    match p.strip_prefix(&home) {
        Ok(rest) if !home.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => p.display().to_string(),
    }
}

/// Signets GTK (`~/.config/gtk-3.0/bookmarks`) : la barre latérale des
/// gestionnaires GTK les montre.
pub fn gtk_bookmarks(roots: &Roots) -> usize {
    std::fs::read_to_string(roots.config.join("gtk-3.0/bookmarks"))
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0)
}

/// gvfs est là (volumes montés et corbeille des gestionnaires GTK).
pub fn has_gvfs() -> bool {
    [
        "/usr/lib/gvfs/gvfsd",
        "/usr/libexec/gvfsd",
        "/usr/lib/gvfsd",
    ]
    .iter()
    .any(|p| Path::new(p).exists())
}

/// Relevé du gestionnaire choisi.
#[derive(Debug, Clone, Default)]
pub struct Etat {
    /// Identifiant de l'entrée choisie (`thunar`), aucun s'il n'y en a pas.
    pub id: Option<String>,
    /// Un gestionnaire est installé (catégorie `FileManager` ou type
    /// `inode/directory`).
    pub any_installed: bool,
    pub action: Option<PathBuf>,
    pub bookmarks: usize,
    pub gvfs: bool,
    /// Le thème des applications couvre sa boîte à outils (GTK ou Qt).
    pub themed: bool,
    /// HyprFiles est installé (MLG-441).
    pub scout: bool,
    /// Le raccourci des fichiers (`keys.files`) ; vide : coupé.
    pub files_key: String,
    /// « Afficher dans le dossier » des autres applications va à HyprFiles
    /// (MLG-789).
    pub shows: bool,
}

/// Relevé (fichiers seulement, sans appel au bus).
pub fn etat(cfg: &crate::config::Config, apps: &[crate::launch::AppInfo]) -> Etat {
    let roots = Roots::from_env();
    let id = chosen(&cfg.general.apps);
    let kind = id.as_deref().map(Kind::of).unwrap_or(Kind::Other);
    let any_installed =
        crate::apps::role("files").is_some_and(|r| !crate::apps::candidates(r, apps).is_empty());
    let target = if kind == Kind::Dolphin { "qt" } else { "gtk" };
    Etat {
        id,
        any_installed,
        action: action_posed(kind, &roots),
        bookmarks: gtk_bookmarks(&roots),
        gvfs: has_gvfs(),
        themed: cfg.plugin_on(crate::apptheme::PLUGIN)
            && cfg.general.app_themes.iter().any(|t| t == target),
        scout: scout_installed(),
        files_key: cfg.general.keys.files.clone(),
        shows: hyprdesk_files::show::owner(&roots.data)
            .is_ok_and(|o| o == hyprdesk_files::show::Owner::HyprFiles),
    }
}

/// Lignes d'état (vrai : en ordre), pour Réglages et doctor : le
/// gestionnaire choisi, puis le raccourci des fichiers.
pub fn lines(e: &Etat) -> Vec<(bool, String)> {
    let mut out = manager_lines(e);
    out.extend(files_key_line(&e.files_key, e.scout, e.id.as_deref()));
    out
}

fn manager_lines(e: &Etat) -> Vec<(bool, String)> {
    use crate::i18n::tr;
    let Some(id) = &e.id else {
        return vec![(
            false,
            if e.any_installed {
                tr("Aucun gestionnaire de fichiers choisi : « Fichiers » ci-dessus").to_string()
            } else {
                tr("Aucun gestionnaire de fichiers installé : Thunar est proposé").to_string()
            },
        )];
    };
    let kind = Kind::of(id);
    let name = if kind == Kind::Other {
        id.as_str()
    } else {
        kind.label()
    };
    let mut out = Vec::new();
    out.push(match kind {
        Kind::Scout | Kind::Thunar | Kind::Nautilus | Kind::Dolphin => (
            true,
            crate::tr!(
                "Afficher dans le dossier : {m} ouvre le dossier, le fichier sélectionné",
                m = name
            ),
        ),
        _ => (
            false,
            crate::tr!(
                "Afficher dans le dossier : {m} ouvre le dossier, sans sélection",
                m = name
            ),
        ),
    });
    if kind == Kind::Scout {
        out.push(if e.shows {
            (
                true,
                tr("Afficher dans le dossier, depuis une autre application : HyprFiles")
                    .to_string(),
            )
        } else {
            (
                false,
                tr("Afficher dans le dossier, depuis une autre application : un autre gestionnaire répond")
                    .to_string(),
            )
        });
        out.push((true, tr("Coup d'œil : espace dans HyprFiles").to_string()));
        out.push((
            true,
            tr("Thème : HyprFiles suit la palette publiée par hyprdesk").to_string(),
        ));
        return out;
    }
    out.push(match (&e.action, kind) {
        (_, Kind::Other) => (
            false,
            crate::tr!("Coup d'œil : pas d'action connue pour {m}", m = name),
        ),
        (Some(p), _) => (
            true,
            crate::tr!(
                "Coup d'œil dans le menu contextuel de {m} ({p})",
                m = name,
                p = tilde(p)
            ),
        ),
        (None, _) => (
            false,
            crate::tr!(
                "Coup d'œil : action absente du menu de {m} (posée au prochain démarrage)",
                m = name
            ),
        ),
    });
    let toolkit = if kind == Kind::Dolphin { "Qt" } else { "GTK" };
    out.push(if e.themed {
        (
            true,
            crate::tr!("Thème : suit le thème {t} des applications", t = toolkit),
        )
    } else {
        (
            false,
            crate::tr!(
                "Thème : cible {t} coupée (Réglages → Modules du thème)",
                t = toolkit
            ),
        )
    });
    if kind.gtk() {
        out.push((
            true,
            crate::tr!(
                "Barre latérale : {n} signet(s) GTK, partagés avec le dialogue de fichiers",
                n = e.bookmarks
            ),
        ));
        out.push(if e.gvfs {
            (
                true,
                tr("Barre latérale : volumes montés (gvfs)").to_string(),
            )
        } else {
            (
                false,
                tr("Barre latérale : gvfs absent, ni volumes montés ni corbeille (paquet gvfs)")
                    .to_string(),
            )
        });
    }
    out
}

/// Bloc de `hyprdesk doctor`.
pub fn rapport(e: &Etat) -> String {
    let mut s = crate::i18n::tr("Gestionnaire de fichiers").to_string();
    for (ok, l) in lines(e) {
        s.push_str(&format!("\n  {} {l}", if ok { "✓" } else { "✗" }));
    }
    s
}

/// Commande qui installe un gestionnaire (Thunar et gvfs) avec celui de la
/// distribution ; `None` sans gestionnaire de paquets connu.
pub fn install_argv(has: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let argv: &[&str] = if has("pacman") {
        &["sudo", "pacman", "-S", "--needed", "thunar", "gvfs"]
    } else if has("apt-get") {
        &["sudo", "apt-get", "install", "thunar", "gvfs"]
    } else if has("dnf") {
        &["sudo", "dnf", "install", "Thunar", "gvfs"]
    } else {
        return None;
    };
    Some(argv.iter().map(|a| a.to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestionnaire_d_apres_son_entree() {
        assert_eq!(Kind::of("thunar"), Kind::Thunar);
        assert_eq!(Kind::of("org.xfce.Thunar.desktop"), Kind::Thunar);
        assert_eq!(Kind::of("org.gnome.Nautilus"), Kind::Nautilus);
        assert_eq!(Kind::of("org.kde.dolphin"), Kind::Dolphin);
        assert_eq!(Kind::of("nemo"), Kind::Nemo);
        assert_eq!(Kind::of("pcmanfm"), Kind::Other);
        assert!(Kind::Thunar.gtk() && !Kind::Dolphin.gtk());
    }

    #[test]
    fn plan_pour_afficher_dans_le_dossier() {
        let p = Path::new("/home/moi/Mes images/chat.png");
        assert_eq!(
            reveal_plan(Kind::Thunar, "thunar", p),
            Reveal::Xfce {
                folder_uri: "file:///home/moi/Mes%20images".into(),
                name: "chat.png".into(),
            }
        );
        assert_eq!(
            reveal_plan(Kind::Nautilus, "nautilus", p),
            Reveal::Command(vec![
                "nautilus".into(),
                "--select".into(),
                "/home/moi/Mes images/chat.png".into()
            ])
        );
        assert_eq!(
            reveal_plan(Kind::Dolphin, "dolphin", p),
            Reveal::Command(vec![
                "dolphin".into(),
                "--select".into(),
                "/home/moi/Mes images/chat.png".into()
            ])
        );
        // Inconnu : le dossier seul ; la racine s'ouvre elle-même.
        assert_eq!(
            reveal_plan(Kind::Other, "pcmanfm", p),
            Reveal::OpenFolder("/home/moi/Mes images".into())
        );
        assert_eq!(
            reveal_plan(Kind::Thunar, "thunar", Path::new("/")),
            Reveal::OpenFolder("/".into())
        );
        // Un dossier est sélectionné dans son parent.
        assert_eq!(
            reveal_plan(Kind::Thunar, "thunar", Path::new("/home/moi/Projets")),
            Reveal::Xfce {
                folder_uri: "file:///home/moi".into(),
                name: "Projets".into(),
            }
        );
    }

    const UCA: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n<action>\n\t<icon>utilities-terminal</icon>\n\t<name>Open Terminal Here</name>\n\t<unique-id>1772390230213352-1</unique-id>\n\t<command>exo-open --working-directory %f --launch TerminalEmulator</command>\n\t<directories/>\n</action>\n</actions>\n";

    #[test]
    fn scout_reveals_a_raw_linux_path() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/essai \xff".to_vec()));
        assert_eq!(Kind::of(SCOUT_DESKTOP_ID), Kind::Scout);
        assert_eq!(
            reveal_plan(Kind::Scout, "kinesis-scout", &path),
            Reveal::Scout {
                program: "kinesis-scout".into(),
                path
            }
        );
    }

    #[test]
    fn action_thunar_ajoutee_puis_mise_a_jour() {
        let a = uca_action("/usr/bin/hyprdesk", "Coup d'œil", "Aperçu");
        assert!(a.contains("<command>'/usr/bin/hyprdesk' quicklook %F</command>"));
        let once = uca_with(UCA, &a);
        // L'action d'avant reste à l'octet près, la nôtre la suit.
        assert!(once.starts_with(&UCA[..UCA.find("</actions>").unwrap()]));
        assert!(once.ends_with("</action>\n</actions>\n"));
        assert_eq!(
            once.matches("<unique-id>hyprdesk-quicklook</unique-id>")
                .count(),
            1
        );
        // Reposée : rien ne change ; binaire déplacé : la commande suit.
        assert_eq!(uca_with(&once, &a), once);
        let b = uca_action("/home/moi/.local/bin/hyprdesk", "Coup d'œil", "Aperçu");
        let moved = uca_with(&once, &b);
        assert_eq!(moved.matches("<action>").count(), 2);
        assert!(moved.contains("'/home/moi/.local/bin/hyprdesk' quicklook %F"));
        assert!(!moved.contains("'/usr/bin/hyprdesk'"));
        assert!(moved.contains("Open Terminal Here"));
    }

    #[test]
    fn action_thunar_dans_un_fichier_neuf_et_echappee() {
        let a = uca_action("/opt/a&b/hyprdesk", "A <b>", "x");
        assert!(a.contains("<name>A &lt;b&gt;</name>"));
        assert!(a.contains("'/opt/a&amp;b/hyprdesk'"));
        let neuf = uca_with("", &a);
        assert!(neuf.starts_with("<?xml"));
        assert!(neuf.contains("<actions>\n<action>"));
        assert!(neuf.ends_with("</actions>\n"));
    }

    #[test]
    fn script_nautilus_menu_dolphin_et_action_nemo() {
        let s = nautilus_script("/usr/bin/hyprdesk");
        assert!(s.starts_with("#!/bin/sh\n"));
        assert!(
            s.contains("exec '/usr/bin/hyprdesk' quicklook $NAUTILUS_SCRIPT_SELECTED_FILE_PATHS")
        );
        assert!(s.contains("exec '/usr/bin/hyprdesk' quicklook \"$@\""));
        let d = dolphin_servicemenu("/usr/bin/hyprdesk", "Coup d'œil");
        assert!(d.contains("Type=Service\n"));
        assert!(d.contains("MimeType=all/all;\n"));
        assert!(d.contains("Name=Coup d'œil\n"));
        assert!(d.contains("Exec=/usr/bin/hyprdesk quicklook %F\n"));
        let d = dolphin_servicemenu("/home/moi/mon bin/hyprdesk", "x");
        assert!(d.contains("Exec=\"/home/moi/mon bin/hyprdesk\" quicklook %F\n"));
        let n = nemo_action("/usr/bin/hyprdesk", "Coup d'œil", "Aperçu");
        assert!(n.contains("[Nemo Action]\n"));
        assert!(n.contains("Exec=/usr/bin/hyprdesk quicklook %F\n"));
        assert!(n.contains("Selection=notnone\n"));
    }

    fn roots(tag: &str) -> Roots {
        let base =
            std::env::temp_dir().join(format!("hyprdesk-filemanager-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        Roots {
            config: base.join("config"),
            data: base.join("data"),
        }
    }

    #[test]
    fn pose_dans_thunar_garde_une_copie() {
        let r = roots("thunar");
        let uca = r.config.join("Thunar/uca.xml");
        std::fs::create_dir_all(uca.parent().unwrap()).unwrap();
        std::fs::write(&uca, UCA).unwrap();
        let p = pose_action(Kind::Thunar, &r, "/usr/bin/hyprdesk").unwrap();
        assert_eq!(p, Some(Posed::Created(uca.clone())));
        assert_eq!(std::fs::read_to_string(bak_of(&uca)).unwrap(), UCA);
        assert!(action_posed(Kind::Thunar, &r).is_some());
        // Deuxième pose : rien de neuf, la copie reste celle d'avant hyprdesk.
        let p = pose_action(Kind::Thunar, &r, "/home/moi/.local/bin/hyprdesk").unwrap();
        assert_eq!(p, Some(Posed::Kept(uca.clone())));
        assert_eq!(std::fs::read_to_string(bak_of(&uca)).unwrap(), UCA);
        let now = std::fs::read_to_string(&uca).unwrap();
        assert!(now.contains("Open Terminal Here"));
        assert!(now.contains("'/home/moi/.local/bin/hyprdesk' quicklook %F"));
        assert!(action_posed(Kind::Nautilus, &r).is_none());
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn pose_d_un_script_executable_et_gestionnaire_inconnu() {
        use std::os::unix::fs::PermissionsExt;
        let r = roots("nautilus");
        let Some(Posed::Created(p)) = pose_action(Kind::Nautilus, &r, "/usr/bin/hyprdesk").unwrap()
        else {
            panic!("script attendu");
        };
        assert!(p.starts_with(r.data.join("nautilus/scripts")));
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o111,
            0o111
        );
        // Aucune copie pour un fichier qui est le nôtre.
        assert!(!bak_of(&p).exists());
        assert_eq!(
            pose_action(Kind::Other, &r, "/usr/bin/hyprdesk").unwrap(),
            None
        );
        let _ = std::fs::remove_dir_all(r.config.parent().unwrap());
    }

    #[test]
    fn lignes_d_etat() {
        let none = Etat::default();
        let l = lines(&none);
        assert_eq!(l.len(), 1);
        assert!(!l[0].0 && l[0].1.contains("Thunar"));
        let e = Etat {
            id: Some("thunar".into()),
            any_installed: true,
            action: Some("/x/uca.xml".into()),
            bookmarks: 3,
            gvfs: false,
            themed: true,
            ..Default::default()
        };
        let l = lines(&e);
        assert!(l[0].0 && l[0].1.contains("sélectionné"));
        assert!(l[1].0 && l[1].1.contains("Thunar"));
        assert!(l[2].0 && l[2].1.contains("GTK"));
        assert!(l.iter().any(|(ok, t)| !ok && t.contains("gvfs")));
        let d = Etat {
            id: Some("org.kde.dolphin".into()),
            ..e
        };
        let l = lines(&d);
        assert!(l[2].1.contains("Qt"));
        assert!(!l.iter().any(|(_, t)| t.contains("gvfs")));
        assert!(rapport(&d).starts_with("Gestionnaire de fichiers\n  ✓ "));
    }

    #[test]
    fn raccourci_des_fichiers() {
        // MLG-441 : HyprFiles d'abord, le gestionnaire choisi sans lui, le
        // dossier personnel sans aucun ; une entrée de HyprFiles sans son
        // programme ne compte pas.
        assert_eq!(files_plan(true, Some("thunar")), FilesOpen::Scout);
        assert_eq!(
            files_plan(false, Some("thunar")),
            FilesOpen::Chosen("thunar".into())
        );
        assert_eq!(files_plan(false, Some(SCOUT_DESKTOP_ID)), FilesOpen::Home);
        assert_eq!(files_plan(false, None), FilesOpen::Home);
        // Ce que doctor et Réglages → Applications en disent.
        let (ok, t) = files_key_line("SUPER + E", true, Some(SCOUT_DESKTOP_ID)).unwrap();
        assert!(
            ok && t.contains("SUPER + E") && t.contains("kinesis-scout"),
            "{t}"
        );
        let (ok, t) = files_key_line("SUPER + E", false, Some("thunar")).unwrap();
        assert!(!ok && t.contains("absent") && t.contains("Thunar"), "{t}");
        let (ok, t) = files_key_line("SUPER + E", false, None).unwrap();
        assert!(!ok && t.contains("dossier personnel"), "{t}");
        assert!(files_key_line("", true, None).is_none());
        // Dans le relevé, après le gestionnaire.
        let e = Etat {
            id: Some("thunar".into()),
            files_key: "SUPER + E".into(),
            ..Default::default()
        };
        let l = lines(&e);
        assert!(
            l.last().unwrap().1.contains("kinesis-scout absent"),
            "{l:?}"
        );
        assert!(rapport(&e).contains("✗ kinesis-scout absent"));
    }

    #[test]
    fn installation_proposee_selon_la_distribution() {
        let arch = install_argv(|p| p == "pacman").unwrap();
        assert_eq!(arch.join(" "), "sudo pacman -S --needed thunar gvfs");
        let deb = install_argv(|p| p == "apt-get").unwrap();
        assert_eq!(deb.join(" "), "sudo apt-get install thunar gvfs");
        assert!(install_argv(|_| false).is_none());
    }
}
