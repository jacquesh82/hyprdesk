//! Paquet intégré « Sauvegarde » (MLG-374) : la page du service de
//! sauvegarde du cœur (`crate::backup`). Destination (disque externe monté,
//! dossier ou SFTP), création du dépôt et mot de passe au trousseau, état de
//! la dernière copie, « Sauvegarder maintenant », fréquence (minuteur
//! systemd refait à chaque changement), dossiers, exclusions et rétention.
//!
//! La page ne fait que lire l'état partagé et commander le service : une
//! copie tourne dans son propre processus (`hyprdesk backup run`), page
//! fermée ou non.
//!
//! Suivi en direct (MLG-460) : panneau « En cours » relu chaque seconde
//! (jauge, fichiers et octets, débit, temps, fichier en cours), Arrêter,
//! Réessayer, prochaine copie, historique, vérification du dépôt ; liste
//! effective des dossiers sauvegardés, sélections de HyprFiles comprises.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::backup::{self, Availability, Destination, Summary, live, profiles};
use crate::i18n::text;
use iced::widget::{button, column, container, progress_bar, radio, row, text_input};
use iced::{Alignment, Color, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "backup",
    label: "Sauvegarde",
    icon: "hyprdesk-backup",
    summary: "Sauvegardes Restic par dépôt : sources, fréquence et historique.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Backup(m)))
}

/// Ce que la page relit du système (hors du fil de l'interface).
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    /// Version de restic (`None` : absent).
    pub restic: Option<String>,
    pub secret_tool: bool,
    /// Le trousseau a le mot de passe du dépôt réglé.
    pub password: bool,
    /// Disponibilité de la destination réglée (`None` : aucune).
    pub availability: Option<Availability>,
    pub timer: bool,
    /// Disques amovibles montés.
    pub disks: Vec<PathBuf>,
    /// Dépôts trouvés à proximité de la destination active.
    pub repositories: Vec<String>,
    pub state: backup::State,
    pub summary: Summary,
    /// Un cache restic existe déjà (`~/.cache/restic`) sans destination
    /// réglée : un dépôt d'avant hyprdesk, à reprendre.
    pub foreign_repo: bool,
    /// Réponse du trousseau pour le dépôt réglé, et qui le tient.
    pub keyring: live::Keyring,
    pub keyring_owner: Option<String>,
    /// Prochaine copie prévue par le minuteur.
    pub next: Option<i64>,
    /// Dossiers effectivement sauvegardés (réglage et HyprFiles).
    pub sources: Vec<live::Source>,
    /// Registre des sélections de HyprFiles illisible.
    pub sources_error: Option<String>,
}

impl Default for Probe {
    fn default() -> Self {
        Probe {
            restic: None,
            secret_tool: false,
            password: false,
            availability: None,
            timer: false,
            disks: Vec::new(),
            repositories: Vec::new(),
            state: backup::State::default(),
            summary: Summary::Unconfigured,
            foreign_repo: false,
            keyring: live::Keyring::Missing,
            keyring_owner: None,
            next: None,
            sources: Vec::new(),
            sources_error: None,
        }
    }
}

/// Champs saisis, appliqués ensemble par « Appliquer ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Sources,
    Exclude,
    KeepHourly,
    KeepDaily,
    KeepWeekly,
}

impl Field {
    pub const ALL: [Field; 5] = [
        Field::Sources,
        Field::Exclude,
        Field::KeepHourly,
        Field::KeepDaily,
        Field::KeepWeekly,
    ];

    /// Clé du registre `design_options` (`backup.<clé>`).
    pub fn key(self) -> &'static str {
        match self {
            Field::Sources => "sources",
            Field::Exclude => "exclude",
            Field::KeepHourly => "keep_hourly",
            Field::KeepDaily => "keep_daily",
            Field::KeepWeekly => "keep_weekly",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    pub probe: Probe,
    /// Destination saisie (dossier ou `sftp:…`).
    pub dest_draft: String,
    pub detected: Vec<String>,
    pub scan: Option<u64>,
    /// Mot de passe d'un dépôt existant, pour s'y relier.
    pub password_draft: String,
    /// Champs de `Field`, dans l'ordre de `Field::ALL`.
    pub drafts: [String; 5],
    /// Création du dépôt ou pose du minuteur en cours.
    pub busy: bool,
    /// Mot de passe tiré au hasard, montré une fois.
    pub new_password: Option<String>,
    /// Résultat de la dernière action : (réussi, message).
    pub outcome: Option<(bool, String)>,
    /// Restauration : copies du dépôt (`None` : pas encore lues).
    pub snapshots: Option<Vec<backup::Snapshot>>,
    /// Toutes les copies montrées (sinon les plus récentes).
    pub all_snapshots: bool,
    /// Copie parcourue, son dossier de départ et le dossier affiché.
    pub snapshot: Option<backup::Snapshot>,
    pub root: PathBuf,
    pub dir: PathBuf,
    /// Contenu du dossier affiché, et si chaque élément existe encore sur
    /// le disque (`None` : lecture en cours).
    pub nodes: Option<Vec<(backup::Node, bool)>>,
    /// Lecture du dépôt ou restauration en cours.
    pub reading: bool,
    /// Dernier élément restauré.
    pub restored: Option<PathBuf>,
    /// Arrêt de la copie demandé, en attente de sa fin.
    pub stopping: bool,
    /// Copie de l'historique dépliée (son début).
    pub expanded: Option<i64>,
}

/// Copies montrées avant « Toutes les copies ».
const RECENT: usize = 12;

impl State {
    fn can_switch(&self) -> bool {
        !self.busy
            && !self.reading
            && self.new_password.is_none()
            && !matches!(self.probe.summary, Summary::Running { .. })
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(backup::Options, Box<Probe>),
    /// Relit l'état (et, copie en cours, recommence deux secondes après
    /// tant que la page est ouverte).
    Refresh,
    DestDraft(String),
    DestApply,
    /// Dépôt sur un disque monté.
    UseDisk(PathBuf),
    Detected(u64, String, Result<Vec<String>, String>),
    SelectRepository(String),
    DestClear,
    PasswordDraft(String),
    /// Crée le dépôt (ou s'y relie) : `true` avec le mot de passe saisi,
    /// `false` avec un mot de passe tiré au hasard.
    Init(bool),
    InitDone(Result<Option<String>, String>),
    /// Le mot de passe montré une fois a été noté : on le cache.
    PasswordNoted,
    RunNow,
    RunStarted(Result<(), String>),
    Schedule(&'static str),
    Draft(Field, String),
    Apply,
    Rescheduled(Result<String, String>),
    /// Lit les copies du dépôt.
    LoadSnapshots,
    Snapshots(Result<Vec<backup::Snapshot>, String>),
    AllSnapshots,
    /// Parcourt la copie de ce rang (dans `snapshots`).
    OpenSnapshot(usize),
    CloseSnapshot,
    Browse(PathBuf),
    Listed(PathBuf, Result<Vec<(backup::Node, bool)>, String>),
    /// Restaure cet élément de la copie parcourue, à côté de l'original.
    Restore(PathBuf),
    Restored(Result<PathBuf, String>),
    /// Ouvre le dossier qui contient l'élément restauré.
    Reveal(PathBuf),
    /// Relecture légère de l'état pendant une copie (chaque seconde).
    Tick,
    Live(backup::Options, Box<backup::State>),
    /// Arrête proprement la copie en cours.
    Stop,
    Stopped(Result<String, String>),
    /// `restic check`, dans son propre processus.
    Check,
    /// Retire une sélection de HyprFiles de la sauvegarde.
    RemoveSelection(PathBuf),
    SelectionRemoved(backup::Options, Result<Vec<PathBuf>, String>),
    /// Déplie ou replie le détail d'une copie de l'historique.
    ToggleRecord(i64),
}

/// Oublie le parcours (destination changée : un autre dépôt).
fn forget_browse(s: &mut State) {
    s.snapshots = None;
    s.all_snapshots = false;
    s.snapshot = None;
    s.nodes = None;
    s.reading = false;
    s.restored = None;
}

/// Lit le contenu de `dir` dans la copie, hors du fil de l'interface.
fn list_dir(o: backup::Options, snapshot: String, dir: PathBuf) -> Task<UiMsg> {
    let at = dir.clone();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                backup::list(&o, &snapshot, &dir).map(|nodes| {
                    nodes
                        .into_iter()
                        .map(|n| {
                            let here = std::fs::symlink_metadata(&n.path).is_ok();
                            (n, here)
                        })
                        .collect()
                })
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        },
        move |r| wrap(Msg::Listed(at.clone(), r)),
    )
}

/// Valeurs d'un réglage à liste, telles que la page les montre.
fn list_text(v: &str) -> String {
    backup::split_list(v).join(", ")
}

/// Relit l'état du service pour ces réglages.
pub fn read(o: &backup::Options) -> Probe {
    let home = backup::home();
    let dest = o.destination(&home);
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let secret_tool = backup::secret_tool_present();
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".cache"))
        .join("restic");
    let foreign_repo = dest.is_none()
        && std::fs::read_dir(&cache)
            .map(|d| d.flatten().any(|e| e.path().is_dir()))
            .unwrap_or(false);
    let keyring = dest
        .as_ref()
        .map_or(live::Keyring::Missing, |d| live::keyring(&d.repository()));
    let (sources, sources_error) = live::sources(o);
    let timer = backup::timer_active();
    let availability = dest.as_ref().map(|d| d.availability(&mounts));
    let repositories = match &dest {
        Some(Destination::Disk(path)) if availability == Some(Availability::Ready) => {
            let root = backup::mount_of(path, &mounts).map(PathBuf::from);
            profiles::discover(root.as_deref().unwrap_or(path)).unwrap_or_default()
        }
        Some(Destination::Folder(path)) => {
            let root = if profiles::is_repository(path) {
                path.parent().unwrap_or(path)
            } else {
                path
            };
            profiles::discover(root).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    Probe {
        restic: backup::restic_version(),
        secret_tool,
        password: secret_tool && keyring == live::Keyring::Present,
        keyring_owner: (keyring != live::Keyring::Present)
            .then(live::keyring_owner)
            .flatten(),
        keyring,
        next: timer.then(live::next_run).flatten(),
        sources,
        sources_error,
        availability,
        timer,
        disks: backup::removable_mounts(&mounts),
        repositories,
        state: backup::load_state(o),
        summary: backup::summary(o),
        foreign_repo,
    }
}

/// Relit l'état, hors du fil de l'interface.
pub fn load(app: &App) -> Task<UiMsg> {
    let o = backup::options(&app.cfg.general);
    let settings = o.clone();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || read(&o))
                .await
                .unwrap_or_default()
        },
        move |p| wrap(Msg::Loaded(settings.clone(), Box::new(p))),
    )
}

/// Champs remplis depuis la configuration à l'arrivée sur la page.
pub(in crate::ui) fn init_fields(app: &mut App) {
    let g = app.cfg.general.clone();
    let Some(p) = app.panel.as_mut() else {
        return;
    };
    let s = &mut p.backup;
    s.scan = None;
    s.dest_draft = crate::design_options::choice(&g, "backup.destination");
    s.password_draft.clear();
    for (i, f) in Field::ALL.iter().enumerate() {
        let name = format!("backup.{}", f.key());
        s.drafts[i] = match f {
            Field::Sources | Field::Exclude => list_text(&crate::design_options::choice(&g, &name)),
            _ => format!("{}", crate::design_options::num(&g, &name).round() as i64),
        };
    }
    s.outcome = None;
}

/// Pose ou retire le minuteur selon ces réglages (jamais pendant les tests :
/// ils ne touchent pas aux unités systemd de l'utilisateur).
fn reschedule(o: backup::Options) -> Task<UiMsg> {
    if cfg!(test) {
        return Task::none();
    }
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || backup::schedule(&o))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        |r| wrap(Msg::Rescheduled(r)),
    )
}

/// Lance une copie dans son propre processus (`hyprdesk backup run`) : elle
/// survit à la fermeture des Réglages et tient l'état partagé à jour.
fn spawn_run(config: &std::path::Path, what: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .arg("--config")
        .arg(config)
        .args(["backup", what, "--origin", "settings"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Ramassé à sa fin, sans bloquer l'interface.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Relecture différée (copie en cours, ou lancée à l'instant).
fn later(ms: u64) -> Task<UiMsg> {
    Task::perform(
        async move { tokio::time::sleep(std::time::Duration::from_millis(ms)).await },
        |_| wrap(Msg::Refresh),
    )
}

/// Relecture légère de l'état (sans processus), une seconde après.
fn tick() -> Task<UiMsg> {
    Task::perform(
        async move { tokio::time::sleep(std::time::Duration::from_millis(1000)).await },
        |_| wrap(Msg::Tick),
    )
}

/// Arrête la copie en cours (attend sa fin), hors du fil de l'interface.
fn stop_task(o: backup::Options) -> Task<UiMsg> {
    if cfg!(test) {
        return Task::none();
    }
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || live::stop(&o))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        |r| wrap(Msg::Stopped(r)),
    )
}

impl App {
    fn scan_backup_destination(&mut self, root: PathBuf, fallback: String) -> Task<UiMsg> {
        let Some(p) = self
            .panel
            .as_mut()
            .filter(|p| p.backup.can_switch() && p.backup.scan.is_none())
        else {
            return Task::none();
        };
        let id = crate::storage::revision();
        p.backup.scan = Some(id);
        p.backup.detected.clear();
        p.backup.outcome = None;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    profiles::discover(&root).map_err(|e| format!("{} · {e}", root.display()))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |result| wrap(Msg::Detected(id, fallback.clone(), result)),
        )
    }

    fn select_backup_repository(&mut self, value: &str) -> Result<Task<UiMsg>, String> {
        if self
            .panel
            .as_ref()
            .is_none_or(|p| !p.backup.can_switch() || p.backup.scan.is_some())
        {
            return Ok(Task::none());
        }
        let task = self.backup_set("destination", value)?;
        init_fields(self);
        Ok(task)
    }

    fn backup_button<'a>(&self, label: &'a str, msg: Option<Msg>) -> Element<'a, UiMsg> {
        let on = msg.is_some();
        self.focusable_when(
            button(
                text(label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
            .on_press_maybe(msg.map(wrap)),
            on,
        )
    }

    /// Pose une option `backup.*`, enregistre, et refait le minuteur si la
    /// destination ou la fréquence ont changé.
    fn backup_set(&mut self, key: &str, value: &str) -> Result<Task<UiMsg>, String> {
        let before = backup::options(&self.cfg.general);
        crate::design_options::set(
            &mut self.settings,
            &self.cfg,
            &format!("backup.{key}"),
            value,
        )?;
        let saved = self.commit();
        let after = backup::options(&self.cfg.general);
        if before.destination.trim() != after.destination.trim()
            && let Some(p) = self.panel.as_mut()
        {
            forget_browse(&mut p.backup);
            p.backup.loaded = false;
            p.backup.expanded = None;
            p.backup.stopping = false;
        }
        if backup::needs_reschedule(&before, &after) {
            if let Some(p) = self.panel.as_mut() {
                p.backup.busy = true;
            }
            Ok(saved.chain(reschedule(after)))
        } else {
            Ok(saved.chain(load(self)))
        }
    }

    /// Restauration : les copies par date, le parcours d'une copie, la
    /// restauration d'un élément à côté de l'original.
    fn backup_restore_section<'a>(&'a self, st: &'a State, ready: bool) -> Element<'a, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let font = self.font;
        let small = move |t: String, c: Color| -> Element<'a, UiMsg> {
            text(t)
                .font(font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
                .into()
        };
        let mut col = column![self.section("Restaurer")].spacing(10);
        if !ready {
            col = col.push(small(
                crate::i18n::tr(
                    "Les copies se parcourent une fois la destination choisie et le dépôt prêt.",
                )
                .to_string(),
                dim,
            ));
            return col.into();
        }
        if let Some(r) = &st.restored {
            col = col.push(
                row![
                    small(crate::tr!("Restauré : {p}", p = r.display()), fg),
                    self.backup_button("Montrer", Some(Msg::Reveal(r.clone()))),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .wrap(),
            );
        }
        let Some(list) = &st.snapshots else {
            col = col.push(small(
                crate::i18n::tr(
                    "Retrouvez un fichier ou un dossier tel qu'il était à une date : il revient à côté de l'original, qui n'est pas touché.",
                )
                .to_string(),
                dim,
            ));
            col = col.push(if st.reading {
                small(crate::i18n::tr("Lecture des copies…").to_string(), dim)
            } else {
                self.backup_button("Parcourir les copies", Some(Msg::LoadSnapshots))
            });
            return col.into();
        };
        // À l'heure locale (une copie faite ailleurs garde son instant).
        let date = |s: &backup::Snapshot| {
            s.time
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        };
        let Some(snap) = &st.snapshot else {
            if list.is_empty() {
                col = col.push(small(
                    crate::i18n::tr("Aucune copie encore.").to_string(),
                    dim,
                ));
                return col.into();
            }
            let now = chrono::Utc::now().timestamp();
            let limit = if st.all_snapshots { list.len() } else { RECENT };
            for (i, s) in backup::recent_first(list, limit) {
                col = col.push(
                    row![
                        text(date(s))
                            .font(font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                        small(backup::ago_text(now - s.time.timestamp()), dim),
                        iced::widget::Space::new().width(Length::Fill),
                        self.backup_button("Parcourir", Some(Msg::OpenSnapshot(i))),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
            if list.len() > limit {
                col = col.push(self.backup_button_owned(
                    crate::tr!("Toutes les copies ({n})", n = list.len()),
                    Some(Msg::AllSnapshots),
                ));
            }
            return col.into();
        };
        // Une copie parcourue.
        col = col.push(
            row![
                text(crate::tr!("Copie du {d}", d = date(snap)))
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                iced::widget::Space::new().width(Length::Fill),
                self.backup_button("Autres copies", Some(Msg::CloseSnapshot)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        let up = backup::browse_up(&st.dir, &st.root);
        col = col.push(
            text(st.dir.to_string_lossy().into_owned())
                .font(font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col = col.push(
            row![
                self.backup_button("Dossier parent", up.map(Msg::Browse)),
                self.backup_button(
                    "Restaurer ce dossier",
                    // Le dossier de départ (le dossier personnel) : trop gros
                    // pour revenir d'un bloc à côté de lui-même.
                    (!st.reading && st.dir != st.root).then(|| Msg::Restore(st.dir.clone())),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        );
        let Some(nodes) = &st.nodes else {
            col = col.push(small(crate::i18n::tr("Lecture…").to_string(), dim));
            return col.into();
        };
        if nodes.is_empty() {
            col = col.push(small(crate::i18n::tr("Dossier vide.").to_string(), dim));
        }
        for (n, here) in nodes {
            let is_dir = n.kind == backup::NodeKind::Dir;
            let name: Element<'_, UiMsg> = if is_dir {
                self.focusable(
                    button(
                        text(format!("{}/", n.name))
                            .font(font)
                            .size(crate::ui::tokens::ts(13.0)),
                    )
                    .padding([2, 0])
                    .style(move |_, status| button::Style {
                        background: None,
                        text_color: if matches!(status, button::Status::Hovered) {
                            color(g.theme.accent, 1.0)
                        } else {
                            fg
                        },
                        ..Default::default()
                    })
                    .on_press(wrap(Msg::Browse(n.path.clone()))),
                )
            } else {
                text(n.name.clone())
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg)
                    .into()
            };
            let mut line = row![name].spacing(10).align_y(Alignment::Center);
            if !is_dir {
                line = line.push(small(backup::size_text(n.size), dim));
            }
            if !here {
                line = line.push(small(crate::i18n::tr("supprimé depuis").to_string(), warn));
            }
            line = line.push(iced::widget::Space::new().width(Length::Fill));
            line = line.push(self.backup_button(
                "Restaurer",
                (!st.reading).then(|| Msg::Restore(n.path.clone())),
            ));
            col = col.push(line);
        }
        col.into()
    }

    fn backup_button_owned<'a>(&self, label: String, msg: Option<Msg>) -> Element<'a, UiMsg> {
        let on = msg.is_some();
        self.focusable_when(
            button(
                text(label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
            .on_press_maybe(msg.map(wrap)),
            on,
        )
    }

    pub(in crate::ui) fn backup_page(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let accent = color(g.theme.accent, 1.0);
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let font = self.font;
        let Some(st) = self.panel.as_ref().map(|p| &p.backup).filter(|s| s.loaded) else {
            return text("Lecture…")
                .font(font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim)
                .into();
        };
        let pr = &st.probe;
        let small = move |t: String, c: Color| -> Element<'_, UiMsg> {
            text(t)
                .font(font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
                .into()
        };
        let o = backup::options(g);
        let home = backup::home();
        let dest = o.destination(&home);
        let repo = dest.as_ref().map(Destination::repository);
        let now = chrono::Utc::now().timestamp();

        let mut col = column![self.section("Sauvegarde des données")].spacing(10);
        // — Destination —
        col = col.push(self.section("Destination"));
        let can_switch = st.can_switch() && st.scan.is_none();
        match &dest {
            None => {
                col = col.push(small(
                    crate::i18n::tr("Aucune : choisissez un disque externe ou un dossier.")
                        .to_string(),
                    fg,
                ));
            }
            Some(d) => {
                if pr.availability == Some(Availability::DiskAbsent) {
                    col = col.push(small(
                        crate::i18n::tr(
                            "Disque absent : les copies attendent qu'il soit branché, sans échec.",
                        )
                        .to_string(),
                        warn,
                    ));
                }
                if matches!(d, backup::Destination::Sftp(_)) {
                    col = col.push(small(
                        crate::i18n::tr(
                            "SFTP : restic se connecte par ssh sans terminal ; il faut une clé sans phrase de passe ou un agent SSH.",
                        )
                        .to_string(),
                        dim,
                    ));
                }
            }
        }
        if pr.foreign_repo {
            col = col.push(small(
                crate::i18n::tr(
                    "Un dépôt restic a déjà servi sur ce poste (cache ~/.cache/restic) : pour le reprendre, donnez sa destination puis son mot de passe.",
                )
                .to_string(),
                dim,
            ));
        }
        if pr.disks.is_empty() {
            col = col.push(small(
                crate::i18n::tr("Aucun disque externe branché.").to_string(),
                dim,
            ));
        } else {
            let mut disks = row![].spacing(8);
            for m in &pr.disks {
                let name = m
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| m.to_string_lossy().into_owned());
                let label = crate::tr!("Utiliser « {d} »", d = name);
                disks = disks.push(
                    self.focusable_when(
                        button(text(label).font(font).size(crate::ui::tokens::ts(13.0)))
                            .padding([6, 14])
                            .on_press_maybe(can_switch.then(|| wrap(Msg::UseDisk(m.clone())))),
                        can_switch,
                    ),
                );
            }
            col = col.push(disks.wrap());
        }
        col = col.push(
            row![
                self.focusable(
                    text_input(
                        crate::i18n::tr("/chemin/du/dossier ou sftp:utilisateur@hôte:/chemin"),
                        &st.dest_draft,
                    )
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(Length::Fill)
                    .on_input(|v| wrap(Msg::DestDraft(v)))
                    .on_submit(wrap(Msg::DestApply)),
                ),
                self.backup_button(
                    "Choisir",
                    (can_switch && !st.dest_draft.trim().is_empty()).then_some(Msg::DestApply),
                ),
                self.backup_button(
                    "Désactiver le profil",
                    (can_switch && dest.is_some()).then_some(Msg::DestClear),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );

        let repositories: BTreeSet<&str> = pr
            .repositories
            .iter()
            .chain(&st.detected)
            .map(String::as_str)
            .chain(profiles::saved_repositories(&g.plugin_options))
            .chain(repo.as_deref())
            .collect();
        if st.scan.is_some() {
            col = col.push(small(
                crate::i18n::tr("Recherche des dépôts Restic…").into(),
                dim,
            ));
        }
        if !repositories.is_empty() {
            col = col.push(self.section("Profils de sauvegarde"));
        }
        for repository in repositories {
            let active = repo.as_deref() == Some(repository);
            let mut line = row![
                super::super::selectable::selectable(repository.to_string())
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg)
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if active {
                line = line.push(small(crate::i18n::tr("Profil actif").into(), dim));
            } else {
                let switch = can_switch.then(|| Msg::SelectRepository(repository.to_owned()));
                line = line.push(self.backup_button("Activer le profil", switch));
            }
            col = col.push(line.wrap());
        }
        let detected_repository = repo
            .as_ref()
            .is_some_and(|repo| pr.repositories.contains(repo) || st.detected.contains(repo));
        // Dépôt à créer ou à relier : le mot de passe va au trousseau.
        if dest.is_some() && !pr.password && pr.secret_tool && pr.restic.is_some() {
            // La vraie cause : pas d'entrée, trousseau verrouillé ou injoignable.
            let cause = repo
                .as_deref()
                .and_then(|r| pr.keyring.problem(r, pr.keyring_owner.as_deref()));
            col = col.push(small(
                match cause {
                    Some(c) if !pr.keyring.missing() => c,
                    _ => crate::i18n::tr(
                        "Saisissez le mot de passe du dépôt pour le relier au profil actif.",
                    )
                    .to_string(),
                },
                warn,
            ));
            let ready = can_switch && pr.availability != Some(Availability::DiskAbsent);
            col = col.push(
                row![
                    self.focusable(
                        text_input(
                            crate::i18n::tr("mot de passe d'un dépôt existant"),
                            &st.password_draft
                        )
                        .secure(true)
                        .font(font)
                        .size(crate::ui::tokens::ts(13.0))
                        .padding(6)
                        .width(220)
                        .on_input(|v| wrap(Msg::PasswordDraft(v)))
                        .on_submit(wrap(Msg::Init(true))),
                    ),
                    self.backup_button(
                        "Relier",
                        (ready && !st.password_draft.trim().is_empty()).then_some(Msg::Init(true)),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .wrap(),
            );
            if !detected_repository {
                col = col.push(self.backup_button(
                    "Créer le dépôt (mot de passe tiré au hasard)",
                    ready.then_some(Msg::Init(false)),
                ));
            }
        }
        if let Some(pw) = &st.new_password {
            let card = column![
                small(
                    crate::i18n::tr(
                        "Mot de passe du dépôt, rangé dans le trousseau. Notez-le ailleurs : sans lui, la sauvegarde est illisible. Il ne sera plus montré.",
                    )
                    .to_string(),
                    fg,
                ),
                super::super::selectable::selectable(pw.clone())
                    .font(iced::Font::MONOSPACE)
                    .size(crate::ui::tokens::ts(15.0))
                    .color(fg),
                self.backup_button("C'est noté", Some(Msg::PasswordNoted)),
            ]
            .spacing(8);
            col = col.push(container(card).padding(12).style(move |_| {
                container::Style {
                    background: Some(Color { a: 0.12, ..accent }.into()),
                    border: iced::Border::default()
                        .rounded(10)
                        .width(1)
                        .color(Color { a: 0.4, ..accent }),
                    ..Default::default()
                }
            }));
        }

        // Outils absents : dits, avec le paquet à installer.
        if pr.restic.is_none() {
            col = col.push(small(
                crate::i18n::tr(
                    "restic n'est pas installé : installez le paquet restic pour sauvegarder.",
                )
                .to_string(),
                warn,
            ));
        }
        if !pr.secret_tool {
            col = col.push(small(
                crate::i18n::tr(
                    "secret-tool est absent (paquet libsecret) : le mot de passe du dépôt ne peut pas être rangé dans le trousseau.",
                )
                .to_string(),
                warn,
            ));
        }
        if let Some((ok, m)) = &st.outcome {
            col = col.push(small(m.clone(), if *ok { accent } else { warn }));
        }

        // — État —
        col = col.push(self.section("État"));
        let tone = match &pr.summary {
            Summary::Failed { .. }
            | Summary::Late { .. }
            | Summary::Waiting { .. }
            | Summary::Interrupted { .. } => warn,
            Summary::Running { .. } => accent,
            _ => fg,
        };
        col = col.push(
            text(backup::summary_text(&pr.summary, now))
                .font(font)
                .size(crate::ui::tokens::ts(15.0))
                .color(tone),
        );
        if let Some(last) = pr.state.last_success
            && let Some(t) = chrono::DateTime::from_timestamp(last, 0)
        {
            let local = t.with_timezone(&chrono::Local);
            let mut line = crate::tr!(
                "{d} · {s} ajoutés",
                d = local.format("%Y-%m-%d %H:%M").to_string(),
                s = backup::size_text(pr.state.last_added)
            );
            if pr.state.last_unreadable > 0 {
                line += &crate::tr!(" ; {n} fichiers illisibles", n = pr.state.last_unreadable);
            }
            col = col.push(small(line, dim));
        }
        if dest.is_some() {
            col = col.push(small(
                if o.schedule == backup::Schedule::Off {
                    crate::i18n::tr("Copies à la demande : pas de minuteur.").to_string()
                } else if pr.timer {
                    crate::i18n::tr("Minuteur actif (hyprdesk-backup.timer).").to_string()
                } else {
                    crate::i18n::tr(
                        "Minuteur arrêté : choisissez de nouveau la fréquence pour le poser.",
                    )
                    .to_string()
                },
                if o.schedule != backup::Schedule::Off && !pr.timer {
                    warn
                } else {
                    dim
                },
            ));
        }
        if let Some(n) = pr.next.filter(|_| pr.timer && dest.is_some()) {
            col = col.push(small(live::next_text(n, now), dim));
        }
        let running = matches!(pr.summary, Summary::Running { .. });
        // — En cours — : la copie suivie en direct, d'où qu'elle vienne.
        if running && let Some(r) = &pr.state.running {
            col = col.push(self.section("Suivi en direct"));
            let track = color(g.theme.fg, 0.15);
            col = col.push(
                progress_bar(0.0..=1.0, r.percent.clamp(0.0, 1.0) as f32)
                    .girth(8)
                    .length(Length::Fill)
                    .style(move |_| progress_bar::Style {
                        background: track.into(),
                        bar: accent.into(),
                        border: iced::Border::default().rounded(4),
                    }),
            );
            for (i, l) in live::progress_lines(r, now).into_iter().enumerate() {
                col = col.push(if i == 0 {
                    text(l)
                        .font(font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg)
                        .into()
                } else {
                    small(l, dim)
                });
            }
            col = col.push(if st.stopping {
                small(
                    crate::i18n::tr("Arrêt en cours : restic finit proprement…").to_string(),
                    dim,
                )
            } else {
                self.backup_button("Arrêter", Some(Msg::Stop))
            });
        }
        let can_run = dest.is_some()
            && pr.restic.is_some()
            && pr.password
            && !running
            && pr.availability != Some(Availability::DiskAbsent);
        let has_sources = pr.sources.iter().any(live::Source::passed);
        let retry = matches!(
            pr.summary,
            Summary::Failed { .. } | Summary::Interrupted { .. }
        );
        col = col.push(
            row![
                self.backup_button(
                    if retry {
                        "Réessayer"
                    } else {
                        "Sauvegarder maintenant"
                    },
                    (can_run && has_sources).then_some(Msg::RunNow)
                ),
                self.backup_button("Vérifier le dépôt", can_run.then_some(Msg::Check)),
            ]
            .spacing(8)
            .wrap(),
        );

        // — Historique —
        if !pr.state.history.is_empty() {
            col = col.push(self.section("Historique"));
            for r in pr.state.recent(10) {
                let bad = matches!(
                    r.result.as_str(),
                    backup::RESULT_FAILED | backup::RESULT_INTERRUPTED
                );
                let mut line = row![small(
                    backup::live::record_line(r),
                    if r.result == backup::RESULT_FAILED {
                        warn
                    } else {
                        fg
                    }
                )]
                .spacing(10)
                .align_y(Alignment::Center);
                if bad && !r.message.is_empty() {
                    line = line.push(self.backup_button(
                        if st.expanded == Some(r.started) {
                            "Masquer"
                        } else {
                            "Détails"
                        },
                        Some(Msg::ToggleRecord(r.started)),
                    ));
                }
                col = col.push(line);
                if bad && st.expanded == Some(r.started) {
                    col = col.push(
                        container(
                            super::super::selectable::selectable(r.message.clone())
                                .font(font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(dim),
                        )
                        .padding([0, 16]),
                    );
                }
            }
        }

        // — Restaurer —
        col = col.push(
            self.backup_restore_section(st, dest.is_some() && pr.restic.is_some() && pr.password),
        );

        // — Fréquence —
        col = col.push(self.section("Fréquence"));
        let labels: [(&'static str, &'static str); 3] = [
            ("off", "À la demande"),
            ("hourly", "Toutes les heures"),
            ("daily", "Chaque jour"),
        ];
        let current = labels.iter().position(|(id, _)| *id == o.schedule.id());
        col = col.push(
            row(labels.iter().enumerate().map(|(i, (_, label))| {
                self.focusable(
                    radio(crate::i18n::tr(label), i, current, move |v| {
                        wrap(Msg::Schedule(labels[v].0))
                    })
                    .font(font)
                    .size(crate::ui::tokens::ts(14.0)),
                )
            }))
            .spacing(14)
            .wrap(),
        );
        if dest.is_some() {
            col = col.push(small(
                crate::i18n::tr("La sauvegarde automatique utilise le profil actif.").into(),
                dim,
            ));
        }

        // — Dossiers —
        col = col.push(self.section("Dossiers"));
        // Liste effective : le réglage, puis ce qu'ajoute HyprFiles.
        col = col.push(small(
            crate::i18n::tr("Dossiers sauvegardés à chaque copie :").to_string(),
            dim,
        ));
        for src in &pr.sources {
            let mut line = row![
                text(live::tilde(&src.path, &home))
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                small(
                    crate::tr!("ajouté par {o}", o = live::source_origin_text(src.origin)),
                    dim
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if let Some(n) = live::source_note(src, &home) {
                line = line.push(small(n, if src.covered_by.is_some() { dim } else { warn }));
            }
            line = line.push(iced::widget::Space::new().width(Length::Fill));
            if src.origin == live::SourceOrigin::HyprFiles {
                line = line.push(
                    self.backup_button("Retirer", Some(Msg::RemoveSelection(src.path.clone()))),
                );
            }
            col = col.push(line.wrap());
        }
        if let Some(e) = &pr.sources_error {
            col = col.push(small(
                crate::tr!("Sélections de HyprFiles illisibles : {e}", e = e),
                warn,
            ));
        } else if !has_sources {
            col = col.push(small(
                crate::i18n::tr("Aucune source de sauvegarde disponible.").into(),
                dim,
            ));
        }
        // Un champ saisi, appliqué avec les autres par « Appliquer ».
        let draft = |f: Field| -> Element<'_, UiMsg> {
            let at = Field::ALL.iter().position(|x| *x == f).unwrap_or(0);
            let Some(opt) = crate::design_options::find(&format!("backup.{}", f.key())) else {
                return iced::widget::Space::new().into();
            };
            let wide = matches!(f, Field::Sources | Field::Exclude);
            let input = text_input(
                match f {
                    Field::Sources => "~/Documents",
                    Field::Exclude => crate::i18n::tr("*.iso, ~/Vidéos/brouillons"),
                    _ => "",
                },
                &st.drafts[at],
            )
            .font(font)
            .size(crate::ui::tokens::ts(13.0))
            .padding(6)
            .width(if wide {
                Length::Fill
            } else {
                Length::Fixed(90.0)
            })
            .on_input(move |v| wrap(Msg::Draft(f, v)))
            .on_submit(wrap(Msg::Apply));
            self.field(opt.label, "", self.focusable(input))
        };
        col = col.push(draft(Field::Sources));
        // Exclusions et nombre de copies gardées : les valeurs d'origine
        // conviennent, le détail est avancé (MLG-620).
        col = col.push(self.adv("Exclusions et conservation", || {
            column![
                draft(Field::Exclude),
                small(
                    crate::i18n::tr(
                        "Toujours exclus : caches (dont les dossiers marqués CACHEDIR.TAG, comme les target/ de cargo), corbeille, node_modules, environnements Python, stockage des conteneurs, et tout dossier qui contient un fichier .nobackup.",
                    )
                    .to_string(),
                    dim,
                ),
                draft(Field::KeepHourly),
                draft(Field::KeepDaily),
                draft(Field::KeepWeekly),
            ]
            .spacing(10)
        }));
        let dirty = Field::ALL.iter().enumerate().any(|(i, f)| {
            let name = format!("backup.{}", f.key());
            let cur = match f {
                Field::Sources | Field::Exclude => {
                    list_text(&crate::design_options::choice(g, &name))
                }
                _ => format!("{}", crate::design_options::num(g, &name).round() as i64),
            };
            st.drafts[i].trim() != cur
        });
        col = col.push(self.backup_button("Appliquer", dirty.then_some(Msg::Apply)));
        col.into()
    }

    pub(in crate::ui) fn backup_update(&mut self, m: Msg) -> Task<UiMsg> {
        let fail = |app: &mut App, e: String| {
            if let Some(p) = app.panel.as_mut() {
                p.backup.busy = false;
                p.backup.outcome = Some((false, e));
            }
            Task::none()
        };
        match m {
            Msg::Loaded(o, probe) => {
                if o != backup::options(&self.cfg.general) {
                    return Task::none();
                }
                let running = matches!(probe.summary, Summary::Running { .. });
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.loaded = true;
                p.backup.probe = *probe;
                if !running {
                    p.backup.stopping = false;
                }
                if running && p.tab == INFO.id {
                    tick()
                } else {
                    Task::none()
                }
            }
            Msg::Tick => match self.panel.as_ref() {
                Some(p) if p.tab == INFO.id => {
                    let o = backup::options(&self.cfg.general);
                    let settings = o.clone();
                    Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || backup::load_state(&o))
                                .await
                                .unwrap_or_default()
                        },
                        move |st| wrap(Msg::Live(settings.clone(), Box::new(st))),
                    )
                }
                _ => Task::none(),
            },
            Msg::Live(o, st) => {
                if o != backup::options(&self.cfg.general) {
                    return Task::none();
                }
                let repo = o.destination(&backup::home()).map(|d| d.repository());
                let summary = backup::summarize_for(
                    &st,
                    repo.as_deref(),
                    o.schedule,
                    chrono::Utc::now().timestamp(),
                    backup::copy_alive,
                );
                let running = matches!(summary, Summary::Running { .. });
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.probe.state = *st;
                p.backup.probe.summary = summary;
                if running {
                    tick()
                } else {
                    // Fin de la copie : tout est relu (historique, minuteur).
                    load(self)
                }
            }
            Msg::Stop => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.stopping = true;
                    p.backup.outcome = None;
                }
                stop_task(backup::options(&self.cfg.general))
            }
            Msg::Stopped(r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.stopping = false;
                    p.backup.outcome = Some(match r {
                        Ok(m) => (true, m),
                        Err(e) => (false, e),
                    });
                }
                load(self)
            }
            Msg::Check => {
                let r = if cfg!(test) {
                    Ok(())
                } else {
                    spawn_run(&self.config_path, "check")
                };
                Task::done(wrap(Msg::RunStarted(r)))
            }
            Msg::RemoveSelection(path) => {
                if cfg!(test) {
                    return Task::none();
                }
                let o = backup::options(&self.cfg.general);
                let settings = o.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            backup::selections::edit(&o, false, vec![path])
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| wrap(Msg::SelectionRemoved(settings.clone(), r)),
                )
            }
            Msg::SelectionRemoved(o, _) if o != backup::options(&self.cfg.general) => Task::none(),
            Msg::SelectionRemoved(_, r) => match r {
                Ok(_) => {
                    if let Some(p) = self.panel.as_mut() {
                        p.backup.outcome = Some((
                            true,
                            crate::i18n::tr("Retiré de la sauvegarde.").to_string(),
                        ));
                    }
                    load(self)
                }
                Err(e) => fail(self, e),
            },
            Msg::ToggleRecord(at) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.expanded = (p.backup.expanded != Some(at)).then_some(at);
                }
                Task::none()
            }
            Msg::Refresh => match self.panel.as_ref() {
                Some(p) if p.tab == INFO.id => load(self),
                _ => Task::none(),
            },
            Msg::DestDraft(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.dest_draft = v;
                }
                Task::none()
            }
            Msg::DestApply => {
                let Some(st) = self
                    .panel
                    .as_ref()
                    .map(|p| &p.backup)
                    .filter(|st| st.can_switch() && st.scan.is_none())
                else {
                    return Task::none();
                };
                let v = st.dest_draft.trim().to_string();
                match Destination::parse(&v, &backup::home()) {
                    Some(Destination::Disk(path) | Destination::Folder(path)) => {
                        self.scan_backup_destination(path, v)
                    }
                    Some(Destination::Sftp(_)) => self
                        .select_backup_repository(&v)
                        .unwrap_or_else(|e| fail(self, e)),
                    None if v.is_empty() => Task::none(),
                    None => fail(
                        self,
                        crate::tr!(
                            "« {v} » : chemin absolu, ~/… ou sftp:utilisateur@hôte:/chemin attendu",
                            v = v
                        ),
                    ),
                }
            }
            Msg::UseDisk(mount) => {
                let fallback = backup::disk_destination(&mount);
                self.scan_backup_destination(mount, fallback)
            }
            Msg::Detected(id, fallback, result) => {
                let Some(st) = self
                    .panel
                    .as_mut()
                    .filter(|p| p.tab == INFO.id)
                    .map(|p| &mut p.backup)
                    .filter(|st| st.scan == Some(id))
                else {
                    return Task::none();
                };
                st.scan = None;
                match result {
                    Ok(repositories) => {
                        st.detected = repositories;
                        if !st.can_switch() {
                            return Task::none();
                        }
                        let selected = match st.detected.as_slice() {
                            [] => fallback,
                            [repo] => repo.clone(),
                            _ => return Task::none(),
                        };
                        self.select_backup_repository(&selected)
                            .unwrap_or_else(|e| fail(self, e))
                    }
                    Err(e) => fail(self, e),
                }
            }
            Msg::SelectRepository(repo) => self
                .select_backup_repository(&repo)
                .unwrap_or_else(|e| fail(self, e)),
            Msg::DestClear => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.detected.clear();
                }
                self.select_backup_repository("")
                    .unwrap_or_else(|e| fail(self, e))
            }
            Msg::PasswordDraft(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.password_draft = v;
                }
                Task::none()
            }
            Msg::Init(own) => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                if !p.backup.can_switch() || p.backup.scan.is_some() {
                    return Task::none();
                }
                let password = if own {
                    let pw = std::mem::take(&mut p.backup.password_draft);
                    if pw.trim().is_empty() {
                        return Task::none();
                    }
                    Some(pw)
                } else {
                    None
                };
                p.backup.busy = true;
                p.backup.outcome = None;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || backup::init(&o, password))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::InitDone(r)),
                )
            }
            Msg::InitDone(r) => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.busy = false;
                match r {
                    Ok(pw) => {
                        p.backup.new_password = pw;
                        p.backup.outcome = Some((true, crate::i18n::tr("Dépôt prêt.").to_string()));
                        // Le minuteur attendait un dépôt : posé maintenant.
                        Task::batch([reschedule(o), load(self)])
                    }
                    Err(e) => {
                        p.backup.outcome = Some((false, e));
                        load(self)
                    }
                }
            }
            Msg::PasswordNoted => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.new_password = None;
                }
                Task::none()
            }
            Msg::RunNow => {
                let r = if cfg!(test) {
                    Ok(())
                } else {
                    spawn_run(&self.config_path, "run")
                };
                Task::done(wrap(Msg::RunStarted(r)))
            }
            Msg::RunStarted(r) => match r {
                Ok(()) => {
                    if let Some(p) = self.panel.as_mut() {
                        p.backup.outcome = None;
                    }
                    later(1500)
                }
                Err(e) => fail(self, e),
            },
            Msg::Schedule(id) => self
                .backup_set("schedule", id)
                .unwrap_or_else(|e| fail(self, e)),
            Msg::Draft(f, v) => {
                if let Some(p) = self.panel.as_mut()
                    && let Some(i) = Field::ALL.iter().position(|x| *x == f)
                {
                    p.backup.drafts[i] = v;
                }
                Task::none()
            }
            Msg::Apply => {
                let Some(drafts) = self.panel.as_ref().map(|p| p.backup.drafts.clone()) else {
                    return Task::none();
                };
                let before = backup::options(&self.cfg.general);
                let mut settings = self.settings.clone();
                for (i, f) in Field::ALL.iter().enumerate() {
                    let name = format!("backup.{}", f.key());
                    let v = match f {
                        Field::Sources | Field::Exclude => list_text(&drafts[i]),
                        _ => drafts[i].trim().to_string(),
                    };
                    if let Err(e) = crate::design_options::set(&mut settings, &self.cfg, &name, &v)
                    {
                        let label = crate::design_options::find(&name)
                            .map_or("", |o| crate::i18n::tr(o.label));
                        return fail(self, format!("{label} : {e}"));
                    }
                }
                self.settings = settings;
                let saved = self.commit();
                let after = backup::options(&self.cfg.general);
                if let Some(p) = self.panel.as_mut() {
                    let changed = before != after;
                    p.backup.loaded &= !changed;
                    p.backup.outcome = changed
                        .then(|| (true, crate::i18n::tr("Réglages enregistrés.").to_string()));
                }
                saved.chain(load(self))
            }
            Msg::LoadSnapshots => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.reading = true;
                p.backup.outcome = None;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || backup::snapshots(&o))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::Snapshots(r)),
                )
            }
            Msg::Snapshots(r) => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.reading = false;
                match r {
                    Ok(list) => p.backup.snapshots = Some(list),
                    Err(e) => p.backup.outcome = Some((false, e)),
                }
                Task::none()
            }
            Msg::AllSnapshots => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.all_snapshots = true;
                }
                Task::none()
            }
            Msg::OpenSnapshot(i) => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                let Some(snap) = p.backup.snapshots.as_ref().and_then(|l| l.get(i)).cloned() else {
                    return Task::none();
                };
                let root = backup::browse_root(&snap, &backup::home());
                p.backup.root = root.clone();
                p.backup.dir = root.clone();
                p.backup.nodes = None;
                let id = snap.id.clone();
                p.backup.snapshot = Some(snap);
                list_dir(o, id, root)
            }
            Msg::CloseSnapshot => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.snapshot = None;
                    p.backup.nodes = None;
                }
                Task::none()
            }
            Msg::Browse(dir) => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                let Some(id) = p.backup.snapshot.as_ref().map(|s| s.id.clone()) else {
                    return Task::none();
                };
                p.backup.dir = dir.clone();
                p.backup.nodes = None;
                list_dir(o, id, dir)
            }
            Msg::Listed(dir, r) => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                // Réponse d'un dossier quitté entre-temps : ignorée.
                if p.backup.dir != dir {
                    return Task::none();
                }
                match r {
                    Ok(nodes) => p.backup.nodes = Some(nodes),
                    Err(e) => {
                        p.backup.nodes = Some(Vec::new());
                        p.backup.outcome = Some((false, e));
                    }
                }
                Task::none()
            }
            Msg::Restore(path) => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                let Some(snap) = p.backup.snapshot.clone() else {
                    return Task::none();
                };
                p.backup.reading = true;
                p.backup.outcome = None;
                p.backup.restored = None;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || backup::restore(&o, &snap, &path))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::Restored(r)),
                )
            }
            Msg::Restored(r) => {
                let o = backup::options(&self.cfg.general);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.reading = false;
                match r {
                    Ok(dest) => {
                        p.backup.restored = Some(dest);
                        // L'élément restauré existe maintenant : relu.
                        match p.backup.snapshot.as_ref().map(|s| s.id.clone()) {
                            Some(id) => list_dir(o, id, p.backup.dir.clone()),
                            None => Task::none(),
                        }
                    }
                    Err(e) => {
                        p.backup.outcome = Some((false, e));
                        Task::none()
                    }
                }
            }
            Msg::Reveal(path) => {
                let dir = path.parent().map(PathBuf::from).unwrap_or(path);
                if !cfg!(test)
                    && let Err(e) = crate::launch::open_path(&dir)
                {
                    tracing::warn!("{}", crate::tr!("sauvegarde : {e}", e = e));
                }
                Task::none()
            }
            Msg::Rescheduled(r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.busy = false;
                    p.backup.outcome = Some(match r {
                        Ok(m) => (true, m),
                        Err(e) => (false, e),
                    });
                }
                load(self)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::boot_with(
            PathBuf::from("/tmp/hyprdesk-backup-ui-tests/config.lua"),
            true,
        )
        .0;
        let mut p = super::super::super::panel::Panel::new(iced::window::Id::unique());
        p.tab = INFO.id;
        app.panel = Some(p);
        init_fields(&mut app);
        app
    }

    fn st(app: &App) -> &State {
        &app.panel.as_ref().unwrap().backup
    }

    fn snap(id: &str, time: &str) -> backup::Snapshot {
        backup::Snapshot {
            id: id.into(),
            short_id: id.into(),
            time: chrono::DateTime::parse_from_rfc3339(time).unwrap(),
            paths: vec![backup::home().to_string_lossy().into_owned()],
            hostname: "poste".into(),
            files: 3,
            bytes: 10,
        }
    }

    fn node(path: &std::path::Path, kind: backup::NodeKind) -> backup::Node {
        backup::Node {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            kind,
            path: path.to_path_buf(),
            size: 5,
            mtime: None,
        }
    }

    #[test]
    fn parcours_d_une_copie() {
        let mut a = app();
        let home = backup::home();
        let _ = a.backup_update(Msg::Snapshots(Ok(vec![
            snap("ancienne", "2026-11-27T10:00:00+01:00"),
            snap("recente", "2026-11-28T18:00:00+01:00"),
        ])));
        assert_eq!(st(&a).snapshots.as_ref().map(Vec::len), Some(2));
        let _ = a.backup_update(Msg::OpenSnapshot(1));
        assert_eq!(st(&a).snapshot.as_ref().unwrap().id, "recente");
        assert_eq!(st(&a).root, home);
        assert_eq!(st(&a).dir, home);
        assert!(st(&a).nodes.is_none(), "lecture en cours");
        // Réponse d'un autre dossier : ignorée.
        let docs = home.join("Documents");
        let _ = a.backup_update(Msg::Listed(docs.clone(), Ok(Vec::new())));
        assert!(st(&a).nodes.is_none());
        let _ = a.backup_update(Msg::Listed(
            home.clone(),
            Ok(vec![(node(&docs, backup::NodeKind::Dir), true)]),
        ));
        assert_eq!(st(&a).nodes.as_ref().map(Vec::len), Some(1));
        let _ = a.backup_update(Msg::Browse(docs.clone()));
        assert_eq!(st(&a).dir, docs);
        assert!(st(&a).nodes.is_none());
        // La page se dessine à chaque étape.
        let _ = a.backup_page();
        let _ = a.backup_update(Msg::Restored(Ok(home.join("Documents/a (copie).txt"))));
        assert!(st(&a).restored.is_some());
        let _ = a.backup_update(Msg::Restored(Err("disque absent".into())));
        assert_eq!(st(&a).outcome, Some((false, "disque absent".into())));
        let _ = a.backup_update(Msg::CloseSnapshot);
        assert!(st(&a).snapshot.is_none());
        let _ = a.backup_page();
    }

    #[test]
    fn destination_choisie() {
        let mut a = app();
        let _ = a.backup_update(Msg::Snapshots(Ok(vec![snap(
            "x",
            "2026-11-28T18:00:00+01:00",
        )])));
        let disk = PathBuf::from("/run/media/u/Disque");
        let _ = a.backup_update(Msg::UseDisk(disk.clone()));
        let scan = st(&a).scan.unwrap();
        let _ = a.backup_update(Msg::Detected(
            scan,
            backup::disk_destination(&disk),
            Ok(Vec::new()),
        ));
        assert_eq!(
            crate::design_options::choice(&a.cfg.general, "backup.destination"),
            backup::disk_destination(&disk)
        );
        // Un autre dépôt : le parcours de l'ancien est oublié.
        assert!(st(&a).snapshots.is_none());
        assert!(st(&a).busy, "minuteur à refaire");
        let _ = a.backup_update(Msg::Rescheduled(Ok("ok".into())));
        assert!(!st(&a).busy);
        // Chemin relatif refusé, rien de changé.
        let _ = a.backup_update(Msg::DestDraft("relatif/x".into()));
        let _ = a.backup_update(Msg::DestApply);
        assert!(matches!(st(&a).outcome, Some((false, _))));
        assert_eq!(
            crate::design_options::choice(&a.cfg.general, "backup.destination"),
            backup::disk_destination(&disk)
        );
        // Rétention : nombre attendu.
        let _ = a.backup_update(Msg::Draft(Field::KeepDaily, "beaucoup".into()));
        let _ = a.backup_update(Msg::Apply);
        assert!(matches!(st(&a).outcome, Some((false, _))));
        let _ = a.backup_update(Msg::Draft(Field::KeepDaily, "7".into()));
        let _ = a.backup_update(Msg::Apply);
        assert_eq!(backup::options(&a.cfg.general).keep.daily, 7);
        let _ = a.backup_update(Msg::DestClear);
        assert!(backup::options(&a.cfg.general).destination.is_empty());
    }

    #[test]
    fn multiple_repositories_and_empty_sources() {
        let mut a = app();
        let disk = PathBuf::from("/media/test");
        let first = "/media/test/a".to_owned();
        let second = "/media/test/b".to_owned();
        let _ = a.backup_update(Msg::UseDisk(disk.clone()));
        let scan = st(&a).scan.unwrap();
        let _ = a.backup_update(Msg::Detected(
            scan,
            backup::disk_destination(&disk),
            Ok(vec![first.clone(), second]),
        ));
        assert_eq!(st(&a).detected.len(), 2);
        assert!(backup::options(&a.cfg.general).destination.is_empty());
        let _ = a.backup_update(Msg::SelectRepository(first.clone()));
        let _ = a.backup_update(Msg::Rescheduled(Ok(String::new())));
        assert_eq!(backup::options(&a.cfg.general).destination, first);
        let _ = a.backup_update(Msg::Draft(Field::Sources, "~".into()));
        let _ = a.backup_update(Msg::Apply);
        assert_eq!(backup::options(&a.cfg.general).sources, ["~"]);
        let _ = a.backup_update(Msg::Draft(Field::Sources, String::new()));
        let _ = a.backup_update(Msg::Apply);
        init_fields(&mut a);
        assert!(st(&a).drafts[0].is_empty());
        assert!(
            backup::options(&a.cfg.general)
                .source_paths(&backup::home())
                .is_empty()
        );
    }

    /// MLG-460 : copie suivie en direct, arrêt, historique déplié, dossiers
    /// effectifs ; la page se dessine à chaque étape.
    #[test]
    fn suivi_en_direct() {
        let mut a = app();
        let now = chrono::Utc::now().timestamp();
        let home = backup::home();
        {
            let p = &mut a.panel.as_mut().unwrap().backup;
            p.loaded = true;
            p.probe.sources = vec![live::Source {
                path: home.join("Pictures"),
                origin: live::SourceOrigin::HyprFiles,
                covered_by: Some(home.clone()),
                missing: false,
                excluded: false,
            }];
            p.probe.state.running = Some(backup::Running {
                pid: 1,
                started: now - 10,
                percent: 0.3,
                total_files: 10,
                ..Default::default()
            });
            p.probe.summary = Summary::Running { percent: 0.3 };
            p.probe.state.record(backup::Record {
                started: now - 3600,
                ended: now - 3500,
                result: backup::RESULT_FAILED.into(),
                message: "trousseau verrouillé".into(),
                ..Default::default()
            });
        }
        let _ = a.backup_page();
        let _ = a.backup_update(Msg::Stop);
        assert!(st(&a).stopping);
        let _ = a.backup_page();
        let _ = a.backup_update(Msg::ToggleRecord(now - 3600));
        assert_eq!(st(&a).expanded, Some(now - 3600));
        let _ = a.backup_page();
        let _ = a.backup_update(Msg::ToggleRecord(now - 3600));
        assert_eq!(st(&a).expanded, None);
        // La copie s'est finie : l'état relu ne la montre plus en cours.
        let o = backup::options(&a.cfg.general);
        let _ = a.backup_update(Msg::Live(o, Box::default()));
        assert!(!matches!(st(&a).probe.summary, Summary::Running { .. }));
        let _ = a.backup_update(Msg::Stopped(Ok("arrêtée".into())));
        assert!(!st(&a).stopping);
        assert_eq!(st(&a).outcome, Some((true, "arrêtée".into())));
        let _ = a.backup_page();
    }

    #[test]
    fn listes_montrees() {
        assert_eq!(
            list_text("~ ,~/Documents\n/srv/x,"),
            "~, ~/Documents, /srv/x"
        );
        assert_eq!(list_text(""), "");
    }

    #[test]
    fn champs_du_registre() {
        // Chaque champ de la page est une option `backup.*` du registre.
        for f in Field::ALL {
            assert!(
                crate::design_options::find(&format!("backup.{}", f.key())).is_some(),
                "{}",
                f.key()
            );
        }
        // Les fréquences de la page sont celles que comprend le service.
        for id in ["off", "hourly", "daily"] {
            assert!(backup::Schedule::ALL.contains(&id), "{id}");
        }
    }
}
