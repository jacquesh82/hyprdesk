//! Glisser entre le bureau et HyprFiles (MLG-515), côté bureau : protocole
//! dans `hyprdesk_files::bridge`.
//!
//! - **Arrivée** : HyprFiles demande (`drop-query`) ce qui est sous le
//!   pointeur. Le bureau répond par un dossier (icône de dossier, ou ~/Bureau
//!   quand `desktop_files` est actif), la Corbeille, une prise en charge
//!   (icônes-raccourcis sans `desktop_files`), ou rien (pas de bureau
//!   visible, une fenêtre au-dessus). Pour ~/Bureau, les icônes sont posées
//!   d'avance dans les cases sous le pointeur ; HyprFiles fait le transfert.
//! - **Départ** : des icônes de fichiers lâchées sur une fenêtre HyprFiles
//!   lui sont passées (`kinesis-scout drop`) ; ailleurs, elles changent de
//!   case comme avant.

use std::path::PathBuf;

use iced::window::Id;
use iced::{Point, Task};
use serde_json::Value;

use hyprdesk_files::bridge::{self, DeskTarget};
use hyprdesk_files::transfer::Keys;

use super::DMsg;
use crate::config::IconKind;
use crate::layout;
use crate::ui::{App, DesktopMode, DropEvent, Msg};

/// Classe Wayland des fenêtres HyprFiles.
const HYPRFILES: &str = "io.github.jacquesh82.HyprFiles";

/// Fenêtre visible sous un point global (classe, titre) : la plus récemment
/// active de celles qui le couvrent, sur un des espaces affichés de l'écran
/// (le spécial ouvert et l'espace normal dessous).
pub(in crate::ui) fn window_at(
    clients: &Value,
    x: f32,
    y: f32,
    workspaces: &[String],
) -> Option<(String, String)> {
    clients
        .as_array()?
        .iter()
        .filter(|c| c["mapped"].as_bool() != Some(false) && c["hidden"].as_bool() != Some(true))
        .filter(|c| {
            c["workspace"]["name"]
                .as_str()
                .is_some_and(|w| workspaces.iter().any(|s| s == w))
        })
        .filter(|c| {
            let (Some(at), Some(size)) = (c["at"].as_array(), c["size"].as_array()) else {
                return false;
            };
            let n = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
            let (wx, wy, ww, wh) = (n(&at[0]), n(&at[1]), n(&size[0]), n(&size[1]));
            x >= wx && y >= wy && x < wx + ww && y < wy + wh
        })
        .min_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX))
        .map(|c| {
            (
                c["class"].as_str().unwrap_or_default().to_string(),
                c["title"].as_str().unwrap_or_default().to_string(),
            )
        })
}

/// Espaces affichés sur l'écran : le spécial ouvert, l'espace normal dessous.
fn shown(m: &crate::hypr::Monitor) -> Vec<String> {
    [&m.workspace, &m.base]
        .into_iter()
        .filter(|w| !w.is_empty())
        .cloned()
        .collect()
}

/// Pointeur et fenêtres, demandés à Hyprland (hors du fil de l'interface).
async fn pointer_and_clients() -> (Option<(f32, f32)>, Value) {
    tokio::task::spawn_blocking(|| {
        (
            crate::hypr::cursor_pos(),
            hyprpanel_core::ipc::query_json("clients").unwrap_or_default(),
        )
    })
    .await
    .unwrap_or_default()
}

impl App {
    /// `drop-query` reçue de HyprFiles.
    pub(in crate::ui) fn desk_drop_query(&mut self, query: String) -> Task<Msg> {
        let Some((keys, paths)) = bridge::parse_query(&query) else {
            crate::control::answer_drop(bridge::reply_line(None));
            return Task::none();
        };
        // Les touches comptent pour HyprFiles, qui fait le transfert.
        let _ = keys;
        Task::perform(pointer_and_clients(), move |(at, clients)| {
            Msg::Desk(DMsg::DropAt {
                paths,
                at,
                clients: std::sync::Arc::new(clients),
            })
        })
    }

    /// Pointeur connu : la réponse à HyprFiles.
    pub(in crate::ui) fn desk_drop_at(
        &mut self,
        paths: Vec<PathBuf>,
        at: Option<(f32, f32)>,
        clients: &Value,
    ) -> Task<Msg> {
        let (target, task) = match at {
            Some((x, y)) => self.desk_target(&paths, x, y, clients),
            None => (None, Task::none()),
        };
        crate::control::answer_drop(bridge::reply_line(target.as_ref()));
        task
    }

    /// Surface de bureau relevé (plein bureau, icônes affichées) sous le
    /// point global, et le point dans ses coordonnées.
    fn desk_under(&self, x: f32, y: f32) -> Option<(Id, Point)> {
        let m = self.monitors.iter().find(|m| {
            x >= m.x && y >= m.y && x < m.x + m.width as f32 && y < m.y + m.height as f32
        })?;
        let (&win, _) = self
            .surfaces
            .iter()
            .find(|(id, name)| **name == m.name && self.raised.contains(id))?;
        let full = self
            .applied
            .get(&m.name)
            .is_some_and(|(mode, _)| *mode == DesktopMode::FullDesktop);
        (full && self.cfg.plugin_on("icons")).then(|| (win, Point::new(x - m.x, y - m.y)))
    }

    fn desk_target(
        &mut self,
        paths: &[PathBuf],
        x: f32,
        y: f32,
        clients: &Value,
    ) -> (Option<DeskTarget>, Task<Msg>) {
        let Some((win, p)) = self.desk_under(x, y) else {
            return (None, Task::none());
        };
        let Some(m) = self.monitor(win).cloned() else {
            return (None, Task::none());
        };
        // Une fenêtre (HyprFiles lui-même, une autre) couvre le point : le
        // dépôt ne va pas au bureau caché dessous.
        if window_at(clients, x, y, &shown(&m)).is_some() {
            return (None, Task::none());
        }
        // Icône sous le pointeur : un dossier reçoit, la Corbeille jette.
        if let Some(def) = self.icon_at(win, p).map(|i| &self.cfg.icons[i]) {
            if def.id == crate::desktop_files::TRASH_ID {
                return (Some(DeskTarget::Trash), Task::none());
            }
            if let IconKind::Path(dir) = &def.kind
                && dir.is_dir()
            {
                return (Some(DeskTarget::Folder(dir.clone())), Task::none());
            }
        }
        self.cursor.insert(win, p);
        if self.cfg.general.desktop_files
            && let Some(dir) = crate::desktop_files::desktop_dir_cached()
        {
            // Les icônes à venir prennent les cases sous le pointeur : leur
            // place est notée avant que les fichiers n'arrivent.
            for (n, path) in paths.iter().enumerate() {
                if path.parent() == Some(dir.as_path()) {
                    continue;
                }
                let (Some(name), Some(cell)) = (path.file_name(), self.drop_cell(win, n as u16))
                else {
                    continue;
                };
                let id = crate::desktop_files::icon_id(&name.to_string_lossy());
                self.layout
                    .set(layout::key(&m.name, &m.workspace, &id), cell);
            }
            self.layout.save();
            return (Some(DeskTarget::Folder(dir)), Task::none());
        }
        // Bureau sans dossier : comme un dépôt venu d'ailleurs, des icônes
        // qui pointent vers les fichiers.
        let tasks: Vec<Task<Msg>> = paths
            .iter()
            .map(|path| self.on_drop(win, DropEvent::File(path.clone())))
            .collect();
        (Some(DeskTarget::Taken), Task::batch(tasks))
    }

    /// Icône posée sous le point (coordonnées de la surface).
    fn icon_at(&self, win: Id, p: Point) -> Option<usize> {
        let g = &self.cfg.general.grid;
        let size = self.size_of(win);
        let (cols, rows) = layout::grid_dims(size.width, size.height, g.cell, g.gap, g.margin);
        let (rl, rt, _, _) = self.reserved(win);
        let cell = layout::cell_at(p.x - rl, p.y - rt, g.cell, g.gap, g.margin, cols, rows)?;
        self.placed(win)
            .into_iter()
            .find(|(_, c)| *c == cell)
            .map(|(i, _)| i)
    }

    /// Icônes lâchées : vers HyprFiles si une de ses fenêtres est sous le
    /// pointeur (fichiers seulement), sinon changement de case.
    pub(in crate::ui) fn icon_release(&mut self, win: Id, icon: usize) -> Task<Msg> {
        let files = self.dragged_files(win, icon);
        let (Some(p), Some(m)) = (self.cursor.get(&win).copied(), self.monitor(win)) else {
            self.drop_icon(win, icon);
            return Task::none();
        };
        if files.is_empty() {
            self.drop_icon(win, icon);
            return Task::none();
        }
        let m = m.clone();
        let keys = Keys {
            ctrl: self.mods.control(),
            shift: self.mods.shift(),
        };
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    // Le pointeur au relâchement, demandé à Hyprland : au-dessus
                    // d'une fenêtre, le bureau ne reçoit pas toujours le dernier
                    // mouvement. Le point vu par le bureau à défaut.
                    let (gx, gy) = crate::hypr::cursor_pos()
                        .filter(|&(x, y)| {
                            x >= m.x
                                && y >= m.y
                                && x < m.x + m.width as f32
                                && y < m.y + m.height as f32
                        })
                        .unwrap_or((m.x + p.x, m.y + p.y));
                    let clients = hyprpanel_core::ipc::query_json("clients").unwrap_or_default();
                    (
                        window_at(&clients, gx, gy, &shown(&m)),
                        Point::new(gx - m.x, gy - m.y),
                    )
                })
                .await
                .unwrap_or((None, p))
            },
            move |(window, at)| {
                Msg::Desk(DMsg::IconDropAt {
                    win,
                    icon,
                    at,
                    window,
                    keys,
                })
            },
        )
    }

    /// Fenêtre sous les icônes lâchées connue.
    pub(in crate::ui) fn icon_drop_at(
        &mut self,
        win: Id,
        icon: usize,
        at: Point,
        window: Option<(String, String)>,
        keys: Keys,
    ) -> Task<Msg> {
        tracing::debug!(?window, x = at.x, y = at.y, "icônes lâchées");
        if let Some((_, title)) = window.filter(|(class, _)| class == HYPRFILES) {
            let files = self.dragged_files(win, icon);
            // Un raccourci (icône ajoutée, pas un fichier du dossier Bureau)
            // n'est pas le fichier : sans touche, il est copié, pour que le
            // fichier ne quitte pas sa place sous l'icône. Maj déplace quand même.
            let shortcut = self.moving_icons(win, icon).iter().any(|&i| {
                self.cfg
                    .icons
                    .get(i)
                    .is_some_and(|d| !d.id.starts_with("desk:"))
            });
            let keys = if shortcut && !keys.ctrl && !keys.shift {
                Keys {
                    ctrl: true,
                    shift: false,
                }
            } else {
                keys
            };
            let args = bridge::drop_args(&files, keys, Some(&title));
            return Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        std::process::Command::new(crate::filemanager::scout_program())
                            .args(&args)
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::piped())
                            .output()
                            .map_err(|e| e.to_string())
                            .and_then(|o| {
                                o.status
                                    .success()
                                    .then_some(())
                                    .ok_or_else(|| String::from_utf8_lossy(&o.stderr).into_owned())
                            })
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                },
                |r| {
                    if let Err(e) = r {
                        tracing::warn!("{}", crate::tr!("dépôt dans HyprFiles : {e}", e = e));
                    }
                    Msg::Noop
                },
            );
        }
        self.cursor.insert(win, at);
        self.drop_icon(win, icon);
        Task::none()
    }

    /// Fichiers des icônes glissées avec `icon` (les lanceurs n'en ont pas).
    fn dragged_files(&self, win: Id, icon: usize) -> Vec<PathBuf> {
        self.moving_icons(win, icon)
            .into_iter()
            .filter_map(|i| match &self.cfg.icons.get(i)?.kind {
                IconKind::Path(path) => Some(path.clone()),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::window_at;
    use crate::config::{IconDef, IconKind};
    use crate::ui::desktop::selection::tests::{center, desk};
    use hyprdesk_files::bridge::DeskTarget;
    use serde_json::json;
    use std::sync::Arc;

    /// Dépôt de HyprFiles sur la case (c, r) du bureau d'essai.
    fn target_at(
        app: &mut crate::ui::App,
        c: u16,
        r: u16,
        clients: serde_json::Value,
    ) -> Option<DeskTarget> {
        let p = center(c, r);
        app.desk_target(&[std::path::PathBuf::from("/tmp/x")], p.x, p.y, &clients)
            .0
    }

    #[test]
    fn depot_sur_un_dossier_ou_la_corbeille() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-pont-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mut app, _) = desk(&[(0, 0), (0, 1)]);
        let mut cfg = (*app.cfg).clone();
        cfg.icons[0].kind = IconKind::Path(dir.clone());
        cfg.icons[1] = IconDef {
            id: crate::desktop_files::TRASH_ID.into(),
            ..crate::desktop_files::trash_icon(false, String::new())
        };
        cfg.icons[1].pos = Some((0, 1));
        app.cfg = Arc::new(cfg);
        assert_eq!(
            target_at(&mut app, 0, 0, json!([])),
            Some(DeskTarget::Folder(dir.clone()))
        );
        assert_eq!(
            target_at(&mut app, 0, 1, json!([])),
            Some(DeskTarget::Trash)
        );
        // Une fenêtre couvre le point : le bureau caché dessous ne prend rien.
        let over = json!([{ "class": "kitty", "title": "t", "at": [0, 0], "size": [400, 400],
            "workspace": { "name": "1" }, "mapped": true, "hidden": false, "focusHistoryID": 0 }]);
        assert_eq!(target_at(&mut app, 0, 0, over), None);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn pas_de_bureau_releve_pas_de_depot() {
        let (mut app, win) = desk(&[(0, 0)]);
        app.raised.remove(&win);
        assert_eq!(target_at(&mut app, 0, 0, json!([])), None);
    }

    fn ws(name: &str) -> Vec<String> {
        vec![name.to_string()]
    }

    #[test]
    fn fenetre_la_plus_recente_sous_le_point() {
        let clients = json!([
            { "class": "kitty", "title": "a", "at": [0, 0], "size": [800, 600],
              "workspace": { "name": "1" }, "mapped": true, "hidden": false, "focusHistoryID": 2 },
            { "class": "io.github.jacquesh82.HyprFiles", "title": "Documents · HyprFiles",
              "at": [100, 100], "size": [400, 300], "workspace": { "name": "1" },
              "mapped": true, "hidden": false, "focusHistoryID": 0 },
            { "class": "firefox", "title": "f", "at": [0, 0], "size": [2000, 2000],
              "workspace": { "name": "2" }, "mapped": true, "hidden": false, "focusHistoryID": 1 },
            { "class": "cachée", "title": "h", "at": [0, 0], "size": [2000, 2000],
              "workspace": { "name": "1" }, "mapped": true, "hidden": true, "focusHistoryID": 0 }
        ]);
        assert_eq!(
            window_at(&clients, 150.0, 150.0, &ws("1")),
            Some((
                "io.github.jacquesh82.HyprFiles".into(),
                "Documents · HyprFiles".into()
            ))
        );
        assert_eq!(
            window_at(&clients, 700.0, 50.0, &ws("1")).map(|w| w.0),
            Some("kitty".into())
        );
        assert_eq!(window_at(&clients, 900.0, 900.0, &ws("1")), None);
        // Un espace spécial ouvert par-dessus l'espace normal : les deux comptent.
        let both = vec!["special:magic".to_string(), "1".to_string()];
        let special = json!([{ "class": "io.github.jacquesh82.HyprFiles", "title": "s",
            "at": [0, 0], "size": [300, 300], "workspace": { "name": "special:magic" },
            "focusHistoryID": 0 }]);
        assert_eq!(
            window_at(&special, 10.0, 10.0, &both).map(|w| w.1),
            Some("s".into())
        );
        assert_eq!(window_at(&special, 10.0, 10.0, &ws("1")), None);
        assert_eq!(
            window_at(&clients, 900.0, 900.0, &ws("2")).map(|w| w.0),
            Some("firefox".into())
        );
    }
}
