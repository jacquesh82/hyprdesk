//! Menu de l'application active (MLG-366) : juste après le menu « hyprdesk »,
//! un titre au nom de l'application de la fenêtre active, comme le menu
//! d'application de macOS. Il ne demande rien à l'application : tout vient
//! de son `.desktop`, du paquet qui l'a installée et du compositeur. Il vaut
//! donc pour toutes, GTK4/libadwaita et Electron compris, qui n'exportent
//! pas de menu global.
//!
//! Entrées : « À propos de … » (nom, version et paquet, description), «
//! Nouvelle fenêtre » et les autres actions du `.desktop`, « Masquer … » et «
//! Masquer les autres » (les fenêtres vont aux réduites, comme le bouton du
//! même nom), « Quitter … » (fermeture propre de toutes ses fenêtres, avec
//! confirmation quand il y en a plusieurs).

use std::path::Path;

use crate::config::MenuEntry;
use crate::hypr::Client;
use crate::launch::{AppInfo, DesktopEntry};

/// « Nouvelle fenêtre » : l'application relancée, ou son action `new-window`.
const NEW_WINDOW: i64 = 1;
const HIDE: i64 = 2;
const HIDE_OTHERS: i64 = 3;
const QUIT: i64 = 4;
/// Action du `.desktop` de rang `i` (dans `DesktopEntry::actions`) : `ACTION + i`.
const ACTION: i64 = 100;

/// Longueur de la description dans « À propos ».
const COMMENT_MAX: usize = 48;

/// Application d'une fenêtre, telle que le menu la nomme et la sert.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Target {
    /// Classe de la fenêtre active : ses fenêtres sont celles de l'application.
    pub class: String,
    /// Identifiant de l'application installée (nom du `.desktop`), s'il est connu.
    pub id: Option<String>,
    pub name: String,
    pub entry: Option<DesktopEntry>,
    pub package: Package,
}

/// D'où vient l'application : ce que « À propos » en dit.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Package {
    /// Paquet du système qui possède son `.desktop` : nom, version.
    Owned { name: String, version: String },
    /// `.desktop` du dossier personnel : installée hors du gestionnaire de paquets.
    User,
    /// `pacman` absent : la version ne peut pas être lue (`hyprdesk doctor`).
    NoPacman,
    /// Aucun paquet ne la possède, ou pas de `.desktop`.
    #[default]
    Unknown,
}

/// Application installée d'une classe de fenêtre : `StartupWMClass`, puis
/// le nom du `.desktop` (complet, ou son dernier segment :
/// `org.mozilla.firefox` pour `firefox`), puis son nom affiché.
pub(in crate::ui) fn find_app<'a>(class: &str, apps: &'a [AppInfo]) -> Option<&'a AppInfo> {
    let lc = class.to_lowercase();
    if lc.is_empty() {
        return None;
    }
    let suffix = format!(".{lc}");
    apps.iter()
        .find(|a| {
            a.wm_class
                .as_deref()
                .is_some_and(|w| w.eq_ignore_ascii_case(class))
        })
        .or_else(|| apps.iter().find(|a| a.id.to_lowercase() == lc))
        .or_else(|| apps.iter().find(|a| a.id.to_lowercase().ends_with(&suffix)))
        .or_else(|| apps.iter().find(|a| a.name.to_lowercase() == lc))
}

/// Nom d'une application sans `.desktop` : le dernier segment de sa classe
/// (`org.gnome.Nautilus` → `Nautilus`), initiale en capitale.
fn class_name(class: &str) -> String {
    let last = class.rsplit('.').find(|s| !s.is_empty()).unwrap_or(class);
    let mut c = last.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Titre du menu pour la fenêtre de classe `class`.
pub(in crate::ui) fn title(class: &str, apps: &[AppInfo]) -> String {
    find_app(class, apps)
        .map(|a| a.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| class_name(class))
}

/// Paquet d'après la sortie de `pacman -Qo <fichier>` (`LC_ALL=C`) :
/// « <fichier> is owned by <paquet> <version> ».
fn parse_owner(out: &str) -> Option<(String, String)> {
    let (_, rest) = out.lines().next()?.split_once(" is owned by ")?;
    let mut it = rest.split_whitespace();
    let (name, version) = (it.next()?, it.next()?);
    Some((name.to_string(), version.to_string()))
}

/// Paquet du `.desktop` `file`. Sous le dossier personnel, l'application ne
/// vient pas d'un paquet.
fn package(file: &Path) -> Package {
    if std::env::var_os("HOME").is_some_and(|h| !h.is_empty() && file.starts_with(&h)) {
        return Package::User;
    }
    if !crate::launch::executable("pacman") {
        return Package::NoPacman;
    }
    std::process::Command::new("pacman")
        .arg("-Qo")
        .arg(file)
        .env("LC_ALL", "C")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_owner(&String::from_utf8_lossy(&o.stdout)))
        .map_or(Package::Unknown, |(name, version)| Package::Owned {
            name,
            version,
        })
}

/// Application de la classe `class`, lue sur disque (`.desktop`, paquet) :
/// à l'ouverture du menu, hors du fil de l'interface.
pub(in crate::ui) fn read(class: &str, apps: &[AppInfo]) -> Target {
    let id = find_app(class, apps).map(|a| a.id.clone()).or_else(|| {
        let file = crate::launch::find_desktop_file(class)
            .or_else(|| crate::launch::find_desktop_file(&class.to_lowercase()))?;
        Some(file.file_stem()?.to_string_lossy().into_owned())
    });
    let file = id.as_deref().and_then(crate::launch::find_desktop_file);
    let entry = id.as_deref().and_then(crate::launch::desktop_entry);
    Target {
        class: class.to_string(),
        name: entry
            .as_ref()
            .map(|e| e.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| title(class, apps)),
        id,
        entry,
        package: file.as_deref().map_or(Package::Unknown, package),
    }
}

/// Fenêtres de l'application (`class`), hors de celles que hyprdesk a
/// mises de côté (`STASH`).
fn windows<'a>(clients: &'a [Client], class: &str) -> impl Iterator<Item = &'a Client> + 'a {
    let class = class.to_string();
    clients
        .iter()
        .filter(move |c| c.class == class && c.workspace != crate::hypr::STASH)
}

/// Fenêtres des autres applications sur les espaces affichés (`shown`) :
/// celles que « Masquer les autres » réduit.
fn others<'a>(
    clients: &'a [Client],
    class: &'a str,
    shown: &'a [String],
) -> impl Iterator<Item = &'a Client> + 'a {
    clients
        .iter()
        .filter(move |c| c.class != class && shown.contains(&c.workspace))
}

/// Texte tenu à `max` caractères, points de suspension compris.
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Entrées du menu de l'application `t`. `clients` : les fenêtres ouvertes ;
/// `shown` : les espaces affichés par les écrans.
pub(in crate::ui) fn entries(t: &Target, clients: &[Client], shown: &[String]) -> Vec<MenuEntry> {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    let info = |label: String, detail: Option<String>| MenuEntry::Item {
        label,
        detail,
        icon: None,
        checked: None,
        enabled: false,
        action: None,
        confirm: None,
    };
    let item = |label: String, icon: Option<String>, enabled: bool, action: i64| MenuEntry::Item {
        label,
        detail: None,
        icon,
        checked: None,
        enabled,
        action: Some(action),
        confirm: None,
    };
    let name = &t.name;

    // « À propos » : une colonne d'informations (HIG MENU-03), sans action.
    let mut about = vec![MenuEntry::Header(name.clone())];
    if let Some(c) = t.entry.as_ref().and_then(|e| e.comment.as_deref()) {
        about.push(info(clip(c, COMMENT_MAX), None));
    }
    about.push(match &t.package {
        Package::Owned { version, .. } => info(tr("Version"), Some(version.clone())),
        _ => info(tr("Version"), Some(tr("inconnue"))),
    });
    about.push(match &t.package {
        Package::Owned { name, .. } => info(tr("Paquet"), Some(name.clone())),
        Package::User => info(
            tr("Paquet"),
            Some(tr("installée dans le dossier personnel")),
        ),
        Package::NoPacman => info(tr("Paquet"), Some(tr("pacman absent"))),
        Package::Unknown => info(tr("Paquet"), Some(tr("aucun"))),
    });
    let mut out = vec![
        MenuEntry::Submenu {
            label: crate::tr!("À propos de {name}", name = name),
            icon: None,
            enabled: true,
            children: about,
        },
        MenuEntry::Separator,
    ];

    // Lancer : « Nouvelle fenêtre » (l'action `new-window` du `.desktop`
    // quand elle existe), puis les autres actions, dans leur ordre. Sans
    // application connue, la ligne reste là, inactive.
    let actions = t
        .entry
        .as_ref()
        .map(|e| e.actions.as_slice())
        .unwrap_or(&[]);
    let own_new = actions.iter().position(|a| a.id == "new-window");
    out.push(item(
        tr("Nouvelle fenêtre"),
        None,
        t.id.is_some(),
        own_new.map_or(NEW_WINDOW, |i| ACTION + i as i64),
    ));
    for (i, a) in actions.iter().enumerate() {
        if Some(i) != own_new {
            out.push(item(a.name.clone(), None, true, ACTION + i as i64));
        }
    }
    out.push(MenuEntry::Separator);

    // Masquer : les fenêtres vont aux réduites ; les commandes restent à
    // leur place, inactives quand il n'y a rien à masquer.
    let own: Vec<&Client> = windows(clients, &t.class).collect();
    let hideable = own.iter().any(|c| c.workspace != crate::hypr::MINIMIZED);
    out.push(item(
        crate::tr!("Masquer {name}", name = name),
        None,
        hideable,
        HIDE,
    ));
    out.push(item(
        tr("Masquer les autres"),
        None,
        others(clients, &t.class, shown).next().is_some(),
        HIDE_OTHERS,
    ));
    out.push(MenuEntry::Separator);

    // Quitter : toutes ses fenêtres fermées proprement (le compositeur leur
    // demande de se fermer : un document non enregistré pose sa question).
    let n = own.len();
    out.push(MenuEntry::Item {
        label: crate::tr!("Quitter {name}", name = name),
        detail: None,
        icon: None,
        checked: None,
        enabled: n > 0,
        action: Some(QUIT),
        confirm: (n > 1).then(|| {
            crate::tr!(
                "Quitter {name} et fermer ses {n} fenêtres ?",
                name = name,
                n = n
            )
        }),
    });
    out
}

/// Ce que fait l'entrée `action` du menu de `t`.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::ui) enum Act {
    /// Relancer l'application (`Msg::LauncherLaunch`).
    Launch(String),
    /// Une action du `.desktop` : sa commande, prête pour `sh -c`.
    Run(String),
    /// Ces fenêtres aux réduites.
    Hide(Vec<String>),
    /// Ces fenêtres fermées.
    Close(Vec<String>),
    None,
}

/// L'effet de l'entrée `action`, lu sur l'état présent des fenêtres.
pub(in crate::ui) fn act(
    t: &Target,
    action: i64,
    clients: &[Client],
    shown: &[String],
    terminal: &str,
) -> Act {
    let addresses = |it: &mut dyn Iterator<Item = &Client>| -> Vec<String> {
        it.map(|c| c.address.clone()).collect()
    };
    match action {
        NEW_WINDOW => t.id.clone().map_or(Act::None, Act::Launch),
        HIDE => Act::Hide(addresses(
            &mut windows(clients, &t.class).filter(|c| c.workspace != crate::hypr::MINIMIZED),
        )),
        HIDE_OTHERS => Act::Hide(addresses(&mut others(clients, &t.class, shown))),
        QUIT => Act::Close(addresses(&mut windows(clients, &t.class))),
        n if n >= ACTION => t
            .entry
            .as_ref()
            .and_then(|e| {
                let a = e.actions.get(usize::try_from(n - ACTION).ok()?)?;
                Some(Act::Run(crate::launch::action_command(e, a, terminal)))
            })
            .unwrap_or(Act::None),
        _ => Act::None,
    }
}

impl crate::ui::App {
    /// Espaces affichés par les écrans : ceux dont « Masquer les autres »
    /// réduit les fenêtres.
    pub(in crate::ui) fn shown_workspaces(&self) -> Vec<String> {
        self.monitors
            .iter()
            .filter(|m| !m.workspace.is_empty())
            .map(|m| m.workspace.clone())
            .collect()
    }

    /// Applique l'entrée `action` du menu de l'application `t`, d'après les
    /// fenêtres ouvertes à cet instant.
    pub(in crate::ui) fn app_menu_act(
        &mut self,
        t: &Target,
        action: i64,
    ) -> iced::Task<crate::ui::Msg> {
        use crate::ui::Msg;
        use iced::Task;
        let shown = self.shown_workspaces();
        let blocking = |work: Box<dyn FnOnce() + Send>| {
            Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(work).await;
                },
                |_| Msg::Noop,
            )
        };
        match act(t, action, &self.clients, &shown, &self.cfg.general.terminal) {
            Act::Launch(id) => Task::done(Msg::LauncherLaunch(id)),
            // Comme une action du menu du dock : le rebond du dock quand
            // l'application est connue et qu'aucun lancement n'est suivi.
            Act::Run(command) => match t
                .id
                .clone()
                .filter(|id| !self.launcher_runtime.launches.contains_key(id))
            {
                Some(id) => {
                    let feedback = self.launcher_launch_started(id.clone());
                    let token = self.launcher_runtime.launches[&id].started;
                    Task::batch([
                        feedback,
                        Task::done(Msg::LauncherResolved(id, token, command)),
                    ])
                }
                None => self.run_from_desktop(command, true),
            },
            Act::Hide(addresses) => blocking(Box::new(move || {
                for a in addresses {
                    if let Err(e) = crate::hypr::move_window(&a, crate::hypr::MINIMIZED) {
                        tracing::warn!("{}", crate::tr!("fenêtre : {e}", e = e));
                    }
                }
            })),
            Act::Close(addresses) => blocking(Box::new(move || {
                for a in addresses {
                    let _ = crate::hypr::close_window(&a);
                }
            })),
            Act::None => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::DesktopAction;

    fn app(id: &str, name: &str, wm_class: Option<&str>) -> AppInfo {
        AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: name.into(),
            icon: None,
            wm_class: wm_class.map(String::from),
            mime_types: Vec::new(),
            categories: Vec::new(),
            available: true,
        }
    }

    fn client(address: &str, class: &str, workspace: &str) -> Client {
        Client {
            address: address.into(),
            class: class.into(),
            title: String::new(),
            workspace: workspace.into(),
            monitor: "A".into(),
        }
    }

    fn firefox() -> Target {
        Target {
            class: "firefox".into(),
            id: Some("firefox".into()),
            name: "Firefox".into(),
            entry: Some(DesktopEntry {
                name: "Firefox".into(),
                exec: "firefox %u".into(),
                comment: Some("Naviguer sur le Web".into()),
                actions: vec![
                    DesktopAction {
                        id: "new-private-window".into(),
                        name: "Nouvelle fenêtre privée".into(),
                        icon: None,
                        exec: "firefox --private-window %u".into(),
                    },
                    DesktopAction {
                        id: "new-window".into(),
                        name: "Nouvelle fenêtre".into(),
                        icon: None,
                        exec: "firefox --new-window %u".into(),
                    },
                ],
                ..Default::default()
            }),
            package: Package::Owned {
                name: "firefox".into(),
                version: "140.0-1".into(),
            },
        }
    }

    fn items(e: &[MenuEntry]) -> Vec<(String, bool, Option<i64>)> {
        e.iter()
            .filter_map(|x| match x {
                MenuEntry::Item {
                    label,
                    enabled,
                    action,
                    ..
                } => Some((label.clone(), *enabled, *action)),
                _ => None,
            })
            .collect()
    }

    /// La classe d'une fenêtre trouve son application : `StartupWMClass`,
    /// le nom du `.desktop` (entier ou son dernier segment), son nom ; sinon
    /// le titre est tiré de la classe.
    #[test]
    fn application_d_une_classe() {
        let apps = [
            app("org.gnome.Nautilus", "Fichiers", None),
            app("code-oss", "Code - OSS", Some("code-oss")),
            app("org.mozilla.firefox", "Firefox", None),
            app("kitty", "kitty", None),
            app("other", "Signal", None),
        ];
        assert_eq!(title("code-oss", &apps), "Code - OSS");
        assert_eq!(title("org.gnome.Nautilus", &apps), "Fichiers");
        assert_eq!(title("firefox", &apps), "Firefox");
        assert_eq!(title("kitty", &apps), "kitty");
        assert_eq!(title("signal", &apps), "Signal");
        assert_eq!(title("org.example.Inconnue", &apps), "Inconnue");
        assert_eq!(title("zed", &apps), "Zed");
        assert!(find_app("", &apps).is_none());
    }

    #[test]
    fn paquet_selon_pacman() {
        assert_eq!(
            parse_owner("/usr/share/applications/firefox.desktop is owned by firefox 140.0-1\n"),
            Some(("firefox".into(), "140.0-1".into()))
        );
        assert_eq!(parse_owner("error: No package owns /opt/x.desktop\n"), None);
        assert_eq!(parse_owner(""), None);
    }

    /// À propos (nom, description, version, paquet), puis « Nouvelle
    /// fenêtre » — l'action `new-window` du `.desktop` — et les autres
    /// actions ; Masquer, Masquer les autres ; Quitter, confirmé quand
    /// l'application a plusieurs fenêtres.
    #[test]
    fn menu_d_une_application() {
        let t = firefox();
        let clients = [
            client("0x1", "firefox", "1"),
            client("0x2", "firefox", "2"),
            client("0x3", "kitty", "1"),
            client("0x4", "kitty", "3"),
            client("0x5", "firefox", crate::hypr::STASH),
        ];
        let shown = ["1".to_string()];
        let e = entries(&t, &clients, &shown);
        let Some(MenuEntry::Submenu {
            label, children, ..
        }) = e.first()
        else {
            panic!("« À propos » attendu en tête");
        };
        assert_eq!(label, &crate::tr!("À propos de {name}", name = "Firefox"));
        assert!(matches!(&children[0], MenuEntry::Header(n) if n == "Firefox"));
        let about = items(children);
        assert_eq!(about[0].0, "Naviguer sur le Web");
        assert!(
            about
                .iter()
                .all(|(_, enabled, action)| !enabled && action.is_none())
        );
        assert!(children.iter().any(|x| matches!(x,
            MenuEntry::Item { detail: Some(d), .. } if d == "140.0-1")));
        let it = items(&e);
        // « Nouvelle fenêtre » une seule fois : celle du `.desktop` (rang 1).
        assert_eq!(
            it[0],
            (
                crate::i18n::tr("Nouvelle fenêtre").into(),
                true,
                Some(ACTION + 1)
            )
        );
        assert_eq!(
            it[1],
            ("Nouvelle fenêtre privée".into(), true, Some(ACTION))
        );
        assert_eq!(it.len(), 5);
        assert!(it[2..].iter().all(|(_, enabled, _)| *enabled));
        let quit = e.last().unwrap();
        assert!(matches!(
            quit,
            MenuEntry::Item {
                action: Some(QUIT),
                confirm: Some(_),
                ..
            }
        ));

        assert_eq!(
            act(&t, ACTION + 1, &clients, &shown, "kitty"),
            Act::Run("firefox --new-window".into())
        );
        // Ses fenêtres hors de la réserve de hyprdesk ; les autres, celles
        // des espaces affichés seulement.
        assert_eq!(
            act(&t, HIDE, &clients, &shown, "kitty"),
            Act::Hide(vec!["0x1".into(), "0x2".into()])
        );
        assert_eq!(
            act(&t, HIDE_OTHERS, &clients, &shown, "kitty"),
            Act::Hide(vec!["0x3".into()])
        );
        assert_eq!(
            act(&t, QUIT, &clients, &shown, "kitty"),
            Act::Close(vec!["0x1".into(), "0x2".into()])
        );
        assert_eq!(act(&t, ACTION + 9, &clients, &shown, "kitty"), Act::None);
    }

    /// Une seule fenêtre : Quitter sans confirmation. Toutes réduites :
    /// Masquer inactive. Rien d'autre à l'écran : Masquer les autres
    /// inactive. Application sans `.desktop` : « Nouvelle fenêtre » inactive,
    /// version inconnue.
    #[test]
    fn entrees_inactives_selon_l_etat() {
        let t = Target {
            class: "zed".into(),
            name: "Zed".into(),
            ..Default::default()
        };
        let clients = [client("0x1", "zed", crate::hypr::MINIMIZED)];
        let e = entries(&t, &clients, &["1".to_string()]);
        let it = items(&e);
        let find = |a: i64| it.iter().find(|x| x.2 == Some(a)).map(|x| x.1);
        assert_eq!(find(NEW_WINDOW), Some(false));
        assert_eq!(find(HIDE), Some(false));
        assert_eq!(find(HIDE_OTHERS), Some(false));
        assert_eq!(find(QUIT), Some(true));
        assert!(matches!(
            e.last().unwrap(),
            MenuEntry::Item { confirm: None, .. }
        ));
        let Some(MenuEntry::Submenu { children, .. }) = e.first() else {
            panic!();
        };
        assert!(children.iter().any(|x| matches!(x,
            MenuEntry::Item { detail: Some(d), .. } if *d == crate::i18n::tr("inconnue"))));
        assert_eq!(act(&t, NEW_WINDOW, &clients, &[], "kitty"), Act::None);
    }
}
