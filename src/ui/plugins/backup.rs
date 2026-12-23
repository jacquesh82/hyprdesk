//! Paquet intégré « Sauvegarde » (MLG-374) : la page du service de
//! sauvegarde du cœur (`crate::backup`), en quatre onglets (MLG-781).
//!
//! - Vue d'ensemble ([`tableau`]) : l'état en une phrase, ce qu'il reste à
//!   faire, où sont les données (tous les dépôts, l'actif et les autres), le
//!   fonctionnement et l'activité ; suivie sans geste (disque branché, copie
//!   lancée ailleurs).
//! - Restaurer ([`restaurer`]) : depuis n'importe quel dépôt lisible, à côté
//!   de l'original ou dans un dossier.
//! - Destinations ([`destinations`]) : profils, ajout, mot de passe.
//! - Dossiers et fréquence : ce qui est copié, quand, exclusions, rétention.
//!
//! La page ne fait que lire l'état partagé et commander le service : une
//! copie tourne dans son propre processus (`hyprdesk backup run`), page
//! fermée ou non.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::path::PathBuf;

use crate::backup::tableau::{self as moteur, Depot};
use crate::backup::{self, Availability, Destination, Summary, live, profiles};
use crate::i18n::text;
use iced::widget::{button, column, radio, row, text_input};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};

mod destinations;
mod restaurer;
mod tableau;

pub const TABS: &[super::SubTab] = &[
    ("apercu", "Vue d'ensemble"),
    ("restaurer", "Restaurer"),
    ("destinations", "Destinations"),
    ("contenu", "Dossiers et fréquence"),
];

/// Fréquences proposées : valeur du réglage, libellé.
const SCHEDULES: [(&str, &str); 3] = [
    ("off", "À la demande"),
    ("hourly", "Toutes les heures"),
    ("daily", "Chaque jour"),
];

fn schedule_label(s: backup::Schedule) -> &'static str {
    SCHEDULES
        .iter()
        .find(|(id, _)| *id == s.id())
        .map_or("", |(_, label)| label)
}

pub const INFO: PluginInfo = PluginInfo {
    id: "backup",
    label: "Sauvegarde",
    icon: "hyprdesk-backup",
    summary: "Où sont vos copies et dans quel état ; restaurer, destinations, dossiers et fréquence.",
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
    /// Disques amovibles montés.
    pub disks: Vec<PathBuf>,
    /// Tous les dépôts connus, l'actif d'abord.
    pub depots: Vec<Depot>,
    pub state: backup::State,
    pub summary: Summary,
    /// Un cache restic existe déjà (`~/.cache/restic`) sans destination
    /// réglée : un dépôt d'avant hyprdesk, à reprendre.
    pub foreign_repo: bool,
    /// Réponse du trousseau pour le dépôt réglé, et qui le tient.
    pub keyring: live::Keyring,
    pub keyring_owner: Option<String>,
    /// Prochaine copie automatique.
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
            disks: Vec::new(),
            depots: Vec::new(),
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

/// Champs saisis, appliqués ensemble par « Appliquer ». Les dossiers, eux, se
/// choisissent dans le sélecteur de fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Exclude,
    KeepHourly,
    KeepDaily,
    KeepWeekly,
}

impl Field {
    pub const ALL: [Field; 4] = [
        Field::Exclude,
        Field::KeepHourly,
        Field::KeepDaily,
        Field::KeepWeekly,
    ];

    /// Clé du registre `design_options` (`backup.<clé>`).
    pub fn key(self) -> &'static str {
        match self {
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
    pub drafts: [String; 4],
    /// création du dépôt en cours.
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
    /// Tout l'historique montré.
    pub all_history: bool,
    /// Dépôt d'où restaurer, s'il a été choisi.
    pub restore_from: Option<String>,
    /// Restaurer dans `folder_draft` plutôt qu'à côté de l'original.
    pub to_folder: bool,
    pub folder_draft: String,
    /// Restauration en cours : l'élément et son avancement.
    pub restoring: Option<(PathBuf, backup::Progress)>,
    /// Dépôt dont on donne le mot de passe (`None` : l'actif).
    pub link: Option<String>,
    /// Suivi en cours : une relecture plus ancienne ne se poursuit pas.
    pub watch: u64,
}

impl State {
    fn can_switch(&self) -> bool {
        !self.busy
            && !self.reading
            && self.new_password.is_none()
            && !matches!(self.probe.summary, Summary::Running { .. })
    }

    /// Dépôt d'où restaurer : le choisi, sinon le premier lisible.
    fn restore_depot(&self) -> Option<&Depot> {
        self.restore_from
            .as_ref()
            .and_then(|r| self.probe.depots.iter().find(|d| d.repo == *r))
            .or_else(|| moteur::restore_default(&self.probe.depots))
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
    /// Copies lues, et de quel dépôt.
    Snapshots(String, Result<Vec<backup::Snapshot>, String>),
    AllSnapshots,
    /// Parcourt la copie de ce rang (dans `snapshots`).
    OpenSnapshot(usize),
    CloseSnapshot,
    Browse(PathBuf),
    /// Contenu d'un dossier d'une copie (son identifiant).
    Listed(String, PathBuf, Result<Vec<(backup::Node, bool)>, String>),
    /// Passe à un autre dossier sauvegardé de la copie.
    Root(PathBuf),
    /// Restaure cet élément de la copie parcourue.
    Restore(PathBuf),
    Restored(Result<PathBuf, String>),
    /// Avancement de la restauration à redessiner.
    Pulse,
    /// Ouvre le dossier qui contient l'élément restauré.
    Reveal(PathBuf),
    /// Montre un onglet de la page.
    Show(&'static str),
    /// Restaure depuis ce dépôt : ses copies sont lues aussitôt.
    RestoreFrom(String),
    ToFolder(bool),
    FolderDraft(String),
    /// Donne le mot de passe de ce dépôt (onglet Destinations).
    LinkRepository(String),
    AllHistory,
    /// Ajoute ou retire un dossier du réglage.
    AddSources(Vec<PathBuf>),
    /// Ouvre le sélecteur de dossiers du bureau, puis son résultat.
    PickSources,
    SourcesPicked(Result<Vec<PathBuf>, String>),
    RemoveSource(PathBuf),
    /// Relecture légère : chaque seconde pendant une copie, sinon toutes les
    /// cinq secondes (disque branché, copie lancée ailleurs).
    Tick(u64),
    Live(backup::Options, u64, Box<backup::State>, Vec<PathBuf>),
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
    s.root = PathBuf::new();
    s.dir = PathBuf::new();
    s.reading = false;
    s.restored = None;
}

/// Lit le contenu de `dir` dans la copie, hors du fil de l'interface.
fn list_dir(o: backup::Options, snapshot: String, dir: PathBuf) -> Task<UiMsg> {
    let at = dir.clone();
    let id = snapshot.clone();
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
        move |r| wrap(Msg::Listed(id.clone(), at.clone(), r)),
    )
}

/// Valeurs d'un réglage à liste, telles que la page les montre.
fn list_text(v: &str) -> String {
    backup::split_list(v).join(", ")
}

/// Relit l'état du service pour ces réglages ; `detected` : dépôts déjà
/// trouvés par la page.
pub fn read(g: &crate::config::General, detected: Vec<String>) -> Probe {
    let o = &backup::options(g);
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
    let depots = moteur::depots(g, &mounts, repositories.into_iter().chain(detected), |r| {
        // Déjà demandé au trousseau pour le profil actif.
        match &dest {
            Some(d) if d.repository() == r => keyring.clone(),
            _ => live::keyring(r),
        }
    });
    let held = depots.iter().all(|d| d.keyring == live::Keyring::Present);
    Probe {
        restic: backup::restic_version(),
        secret_tool,
        password: secret_tool && keyring == live::Keyring::Present,
        keyring_owner: (!held).then(live::keyring_owner).flatten(),
        keyring,
        next: backup::echeance::prochaine(o),
        sources,
        sources_error,
        availability,
        disks: backup::removable_mounts(&mounts),
        depots,
        state: backup::load_state(o),
        summary: backup::summary(o),
        foreign_repo,
    }
}

/// Relit l'état, hors du fil de l'interface.
pub fn load(app: &App) -> Task<UiMsg> {
    let o = backup::options(&app.cfg.general);
    let g = app.cfg.general.clone();
    let detected = app
        .panel
        .as_ref()
        .map(|p| p.backup.detected.clone())
        .unwrap_or_default();
    let settings = o;
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || read(&g, detected))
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
    s.dest_draft.clear();
    s.password_draft.clear();
    for (i, f) in Field::ALL.iter().enumerate() {
        let name = format!("backup.{}", f.key());
        s.drafts[i] = match f {
            Field::Exclude => list_text(&crate::design_options::choice(&g, &name)),
            _ => format!("{}", crate::design_options::num(&g, &name).round() as i64),
        };
    }
    s.outcome = None;
}

/// Dit ce que ces réglages donnent comme copies automatiques (pas pendant les
/// tests : le trousseau de l'utilisateur serait lu).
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

/// Relecture légère de l'état (sans processus), un peu plus tard.
fn tick(watch: u64, running: bool) -> Task<UiMsg> {
    let wait = std::time::Duration::from_secs(if running { 1 } else { 5 });
    Task::perform(async move { tokio::time::sleep(wait).await }, move |_| {
        wrap(Msg::Tick(watch))
    })
}

/// Redessine la jauge d'une restauration.
fn pulse() -> Task<UiMsg> {
    Task::perform(
        async { tokio::time::sleep(std::time::Duration::from_millis(500)).await },
        |()| wrap(Msg::Pulse),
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

    /// Pose une option `backup.*`, enregistre, et dit ce que deviennent les copies si la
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
            p.backup.link = None;
            p.backup.restore_from = None;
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

    /// Pose les dossiers sauvegardés, enregistrés aussitôt.
    fn backup_set_sources(&mut self, v: &[String]) -> Result<Task<UiMsg>, String> {
        if let Some(p) = self.panel.as_mut() {
            p.backup.outcome = None;
        }
        self.backup_set("sources", &v.join(", "))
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
            .style(button::secondary)
            .on_press_maybe(msg.map(wrap)),
            on,
        )
    }

    pub(in crate::ui) fn backup_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(st) = self.panel.as_ref().map(|p| &p.backup).filter(|s| s.loaded) else {
            return text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        // Communs aux onglets : le mot de passe à noter, le dernier résultat.
        let mut col = column![].spacing(10);
        if let Some(pw) = &st.new_password {
            let card = column![
                self.backup_small(
                    crate::i18n::tr(
                        "Mot de passe du dépôt, rangé dans le trousseau. Notez-le ailleurs : sans lui, la sauvegarde est illisible. Il ne sera plus montré.",
                    )
                    .to_string(),
                    ink.fg,
                ),
                super::super::selectable::selectable(pw.clone())
                    .font(iced::Font::MONOSPACE)
                    .size(crate::ui::tokens::ts(15.0))
                    .color(ink.fg),
                self.backup_button("C'est noté", Some(Msg::PasswordNoted)),
            ]
            .spacing(8);
            col = col.push(self.backup_card(card, Some(ink.accent)));
        }
        if let Some((ok, m)) = &st.outcome {
            let tone = if *ok {
                ink.accent
            } else {
                crate::ui::tone::warning()
            };
            col = col.push(self.backup_small(m.clone(), tone));
        }
        let page = if self.on_subtab(INFO.id, "restaurer") {
            self.backup_restore_page(st)
        } else if self.on_subtab(INFO.id, "destinations") {
            self.backup_destinations(st)
        } else if self.on_subtab(INFO.id, "contenu") {
            self.backup_content(st)
        } else {
            self.backup_dashboard(st)
        };
        col.push(page).into()
    }

    /// Onglet Dossiers et fréquence.
    fn backup_content<'a>(&'a self, st: &'a State) -> Element<'a, UiMsg> {
        let g = &self.cfg.general;
        let ink = self.ink();
        let (fg, dim) = (ink.fg, ink.dim);
        let warn = crate::ui::tone::warning();
        let font = self.font;
        let pr = &st.probe;
        let o = backup::options(g);
        let home = backup::home();
        let mut col = column![self.section("Dossiers")].spacing(10);
        // Liste effective : le réglage, puis ce qu'ajoute HyprFiles.
        if let Some(e) = &pr.sources_error {
            col = col.push(self.backup_small(
                crate::tr!("Sélections de HyprFiles illisibles : {e}", e = e),
                warn,
            ));
        } else if pr.sources.is_empty() {
            col = col.push(self.backup_small(
                crate::i18n::tr("Aucun dossier choisi : rien ne serait copié.").into(),
                warn,
            ));
        }
        for src in &pr.sources {
            let mut line = row![
                text(live::tilde(&src.path, &home))
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                self.backup_small(
                    crate::tr!("ajouté par {o}", o = live::source_origin_text(src.origin)),
                    dim
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if let Some(n) = live::source_note(src, &home) {
                line = line
                    .push(self.backup_small(n, if src.covered_by.is_some() { dim } else { warn }));
            }
            line = line.push(iced::widget::Space::new().width(Length::Fill));
            line = line.push(self.backup_quiet(
                "Retirer",
                Some(match src.origin {
                    live::SourceOrigin::HyprFiles => Msg::RemoveSelection(src.path.clone()),
                    live::SourceOrigin::Settings => Msg::RemoveSource(src.path.clone()),
                }),
            ));
            col = col.push(line);
        }
        let mut add =
            row![self.backup_button("Ajouter des dossiers…", Some(Msg::PickSources))].spacing(8);
        if !o.source_paths(&home).contains(&home) {
            add = add.push(self.backup_quiet(
                "Ajouter tout le dossier personnel",
                Some(Msg::AddSources(vec![home.clone()])),
            ));
        }
        col = col.push(add.wrap());
        // Un champ saisi, appliqué avec les autres par « Appliquer ».
        let draft = |f: Field| -> Element<'a, UiMsg> {
            let at = Field::ALL.iter().position(|x| *x == f).unwrap_or(0);
            let Some(opt) = crate::design_options::find(&format!("backup.{}", f.key())) else {
                return iced::widget::Space::new().into();
            };
            let wide = f == Field::Exclude;
            let input = text_input(
                match f {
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
        let dirty = Field::ALL.iter().enumerate().any(|(i, f)| {
            let name = format!("backup.{}", f.key());
            let cur = match f {
                Field::Exclude => list_text(&crate::design_options::choice(g, &name)),
                _ => format!("{}", crate::design_options::num(g, &name).round() as i64),
            };
            st.drafts[i].trim() != cur
        });
        // Exclusions et nombre de copies gardées : les valeurs d'origine
        // conviennent, le détail est avancé (MLG-620).
        col = col.push(self.adv("Exclusions et conservation", || {
            column![
                draft(Field::Exclude),
                self.backup_small(
                    crate::i18n::tr(
                        "Toujours exclus : caches (dont les dossiers marqués CACHEDIR.TAG, comme les target/ de cargo), corbeille, node_modules, environnements Python, stockage des conteneurs, et tout dossier qui contient un fichier .nobackup.",
                    )
                    .to_string(),
                    dim,
                ),
                draft(Field::KeepHourly),
                draft(Field::KeepDaily),
                draft(Field::KeepWeekly),
                self.backup_button("Appliquer", dirty.then_some(Msg::Apply)),
            ]
            .spacing(10)
        }));

        // — Fréquence —
        col = col.push(self.section("Fréquence"));
        let current = SCHEDULES.iter().position(|(id, _)| *id == o.schedule.id());
        col = col.push(
            row(SCHEDULES.iter().enumerate().map(|(i, (_, label))| {
                self.focusable(
                    radio(crate::i18n::tr(label), i, current, move |v| {
                        wrap(Msg::Schedule(SCHEDULES[v].0))
                    })
                    .font(font)
                    .size(crate::ui::tokens::ts(14.0)),
                )
            }))
            .spacing(14)
            .wrap(),
        );
        let now = chrono::Utc::now().timestamp();
        col = col.push(match pr.next {
            Some(n) => self.backup_small(live::next_text(n, now), dim),
            None if o.schedule == backup::Schedule::Off => self.backup_small(
                crate::i18n::tr("Copies à la demande seulement.").to_string(),
                dim,
            ),
            None => self.backup_small(
                crate::i18n::tr(
                    "Copies automatiques en attente : le dépôt est à créer ou à relier.",
                )
                .to_string(),
                warn,
            ),
        });
        col = col.push(self.backup_small(
            crate::i18n::tr("La sauvegarde automatique utilise le profil actif.").into(),
            dim,
        ));
        col.into()
    }

    /// Réglages du dépôt d'où l'on restaure, actif ou non.
    fn backup_restore_options(&self) -> Option<(String, backup::Options)> {
        let repo = self.panel.as_ref()?.backup.restore_depot()?.repo.clone();
        let o = profiles::options_for(&self.cfg.general, &repo, &backup::home());
        Some((repo, o))
    }

    /// Montre un onglet de la page.
    fn backup_show(&self, tab: &'static str) -> Task<UiMsg> {
        Task::done(UiMsg::Panel(PanelMsg::SubTab(INFO.id, tab)))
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
                let watch = crate::storage::revision();
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.loaded = true;
                p.backup.probe = *probe;
                p.backup.watch = watch;
                if !running {
                    p.backup.stopping = false;
                }
                if p.tab == INFO.id {
                    tick(watch, running)
                } else {
                    Task::none()
                }
            }
            Msg::Tick(watch) => match self.panel.as_ref() {
                Some(p) if p.tab == INFO.id && p.backup.watch == watch => {
                    let o = backup::options(&self.cfg.general);
                    let settings = o.clone();
                    Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let mounts = std::fs::read_to_string("/proc/self/mounts")
                                    .unwrap_or_default();
                                (backup::load_state(&o), backup::removable_mounts(&mounts))
                            })
                            .await
                            .unwrap_or_default()
                        },
                        move |(st, disks)| {
                            wrap(Msg::Live(settings.clone(), watch, Box::new(st), disks))
                        },
                    )
                }
                _ => Task::none(),
            },
            Msg::Live(o, watch, st, disks) => {
                if o != backup::options(&self.cfg.general)
                    || self.panel.as_ref().is_none_or(|p| p.backup.watch != watch)
                {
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
                let was = matches!(p.backup.probe.summary, Summary::Running { .. });
                let moved = disks != p.backup.probe.disks;
                if let Some(d) = p.backup.probe.depots.iter_mut().find(|d| d.active) {
                    d.state = (*st).clone();
                    d.summary = summary.clone();
                }
                p.backup.probe.state = *st;
                p.backup.probe.summary = summary;
                if moved || (was && !running) {
                    // Disque branché ou retiré, fin d'une copie : tout est relu.
                    load(self)
                } else {
                    tick(watch, running)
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
            Msg::Show(tab) => self.backup_show(tab),
            Msg::RestoreFrom(repo) => {
                let show = self.backup_show("restaurer");
                let Some(p) = self.panel.as_mut().filter(|p| !p.backup.reading) else {
                    return show;
                };
                let st = &mut p.backup;
                if st.restore_depot().is_none_or(|d| d.repo != repo) {
                    forget_browse(st);
                }
                st.restore_from = Some(repo);
                let ready = st.snapshots.is_none()
                    && st.probe.restic.is_some()
                    && st.restore_depot().is_some_and(|d| d.obstacle().is_none());
                if ready {
                    Task::batch([show, Task::done(wrap(Msg::LoadSnapshots))])
                } else {
                    show
                }
            }
            Msg::ToFolder(on) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.to_folder = on;
                }
                Task::none()
            }
            Msg::FolderDraft(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.folder_draft = v;
                }
                Task::none()
            }
            Msg::LinkRepository(repo) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.link = Some(repo);
                    p.backup.password_draft.clear();
                }
                self.backup_show("destinations")
            }
            Msg::AllHistory => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.all_history = true;
                }
                Task::none()
            }
            Msg::PickSources => {
                if cfg!(test) {
                    return Task::none();
                }
                let title = crate::i18n::tr("Dossiers à sauvegarder").to_string();
                Task::perform(
                    crate::portal::pick_folders(title, Some(backup::home())),
                    |r| wrap(Msg::SourcesPicked(r)),
                )
            }
            Msg::SourcesPicked(Err(e)) => fail(
                self,
                crate::tr!("Le sélecteur de dossiers ne s'est pas ouvert : {e}", e = e),
            ),
            Msg::SourcesPicked(Ok(v)) | Msg::AddSources(v) => {
                let home = backup::home();
                let o = backup::options(&self.cfg.general);
                let mut known = o.source_paths(&home);
                let mut list = o.sources;
                for p in v {
                    let text = live::tilde(&p, &home);
                    // Le réglage est une liste à virgules : un tel nom y
                    // deviendrait deux dossiers.
                    if backup::split_list(&text) != [text.as_str()] {
                        return fail(
                            self,
                            crate::tr!(
                                "« {p} » ne peut pas être ajouté : son nom contient une virgule ou un retour à la ligne, ou finit par une espace. Ajoutez son dossier parent.",
                                p = text
                            ),
                        );
                    }
                    if !known.contains(&p) {
                        list.push(text);
                        known.push(p);
                    }
                }
                if list == backup::options(&self.cfg.general).sources {
                    // Annulé, ou déjà dans la liste.
                    return Task::none();
                }
                self.backup_set_sources(&list)
                    .unwrap_or_else(|e| fail(self, e))
            }
            Msg::RemoveSource(path) => {
                let home = backup::home();
                let mut v = backup::options(&self.cfg.general).sources;
                v.retain(|s| backup::expand(s.trim(), &home) != path);
                self.backup_set_sources(&v)
                    .unwrap_or_else(|e| fail(self, e))
            }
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
                            // Plusieurs : montrés parmi les profils, à choisir.
                            _ => {
                                st.outcome = Some((
                                    true,
                                    crate::i18n::tr(
                                        "Plusieurs dépôts trouvés : activez celui à utiliser.",
                                    )
                                    .to_string(),
                                ));
                                return load(self);
                            }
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
                let link = self.panel.as_ref().and_then(|p| p.backup.link.clone());
                let o = match link {
                    Some(r) => profiles::options_for(&self.cfg.general, &r, &backup::home()),
                    None => backup::options(&self.cfg.general),
                };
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
                        p.backup.link = None;
                        p.backup.outcome = Some((true, crate::i18n::tr("Dépôt prêt.").to_string()));
                        // Les copies automatiques attendaient un dépôt.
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
                        Field::Exclude => list_text(&drafts[i]),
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
                let Some((repo, o)) = self.backup_restore_options() else {
                    return Task::none();
                };
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.reading = true;
                p.backup.outcome = None;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || backup::all_snapshots(&o))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| wrap(Msg::Snapshots(repo.clone(), r)),
                )
            }
            Msg::Snapshots(repo, r) => {
                // Réponse d'un dépôt quitté entre-temps : ignorée.
                let Some(p) = self
                    .panel
                    .as_mut()
                    .filter(|p| p.backup.restore_depot().is_some_and(|d| d.repo == repo))
                else {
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
                let Some((_, o)) = self.backup_restore_options() else {
                    return Task::none();
                };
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
            Msg::Root(dir) => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.root = dir.clone();
                }
                Task::done(wrap(Msg::Browse(dir)))
            }
            Msg::Browse(dir) => {
                let Some((_, o)) = self.backup_restore_options() else {
                    return Task::none();
                };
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
            Msg::Listed(id, dir, r) => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                // Réponse d'un dossier quitté entre-temps : ignorée.
                if p.backup.dir != dir || p.backup.snapshot.as_ref().is_none_or(|s| s.id != id) {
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
                let Some((_, o)) = self.backup_restore_options() else {
                    return Task::none();
                };
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                let Some(snap) = p.backup.snapshot.clone() else {
                    return Task::none();
                };
                let folder = p.backup.to_folder.then(|| {
                    let v = p.backup.folder_draft.trim();
                    let v = if v.is_empty() {
                        crate::i18n::tr("~/Restauration")
                    } else {
                        v
                    };
                    backup::expand(v, &backup::home())
                });
                if folder.as_ref().is_some_and(|f| !f.is_absolute()) {
                    p.backup.outcome = Some((
                        false,
                        crate::i18n::tr("Dossier de restauration : chemin absolu ou ~/… attendu")
                            .to_string(),
                    ));
                    return Task::none();
                }
                let progress = backup::Progress::default();
                p.backup.reading = true;
                p.backup.outcome = None;
                p.backup.restored = None;
                p.backup.restoring = Some((path.clone(), progress.clone()));
                let done = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            backup::restore_to(&o, &snap, &path, folder.as_deref(), &progress)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::Restored(r)),
                );
                Task::batch([done, pulse()])
            }
            // La jauge se relit à chaque message, jusqu'à la fin.
            Msg::Pulse => match self.panel.as_ref() {
                Some(p) if p.backup.restoring.is_some() => pulse(),
                _ => Task::none(),
            },
            Msg::Restored(r) if self.panel.is_none() => {
                if let Err(e) = r {
                    tracing::warn!("{}", crate::tr!("sauvegarde : {e}", e = e));
                }
                Task::none()
            }
            Msg::Restored(r) => {
                let o = self.backup_restore_options().map(|(_, o)| o);
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.reading = false;
                p.backup.restoring = None;
                match r {
                    Ok(dest) => {
                        p.backup.restored = Some(dest);
                        // L'élément restauré existe maintenant : relu.
                        match (o, p.backup.snapshot.as_ref().map(|s| s.id.clone())) {
                            (Some(o), Some(id)) => list_dir(o, id, p.backup.dir.clone()),
                            _ => Task::none(),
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

    /// Un dépôt lisible, prêt à restaurer.
    fn depot(repo: &str, active: bool) -> Depot {
        Depot {
            repo: repo.into(),
            dest: Destination::parse(repo, &backup::home()).unwrap(),
            active,
            availability: Availability::Ready,
            keyring: live::Keyring::Present,
            state: backup::State::default(),
            summary: Summary::Never,
            exists: Some(true),
            copies: Some(2),
            space: Some(crate::volumes::Espace {
                total: 100,
                used: 95,
                avail: 5,
            }),
        }
    }

    /// Dessine chaque onglet de la page.
    fn draw(a: &mut App) {
        for (t, _) in TABS {
            a.subtabs.insert(INFO.id, t);
            let _ = a.backup_page();
        }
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
        {
            let p = &mut a.panel.as_mut().unwrap().backup;
            p.loaded = true;
            p.probe.restic = Some("0.20.0".into());
            p.probe.depots = vec![depot("/srv/a", true), depot("/srv/b", false)];
        }
        // Copies d'un autre dépôt que celui choisi : ignorées.
        let _ = a.backup_update(Msg::Snapshots("/srv/b".into(), Ok(Vec::new())));
        assert!(st(&a).snapshots.is_none());
        let _ = a.backup_update(Msg::Snapshots(
            "/srv/a".into(),
            Ok(vec![
                snap("ancienne", "2026-11-27T10:00:00+01:00"),
                snap("recente", "2026-11-28T18:00:00+01:00"),
            ]),
        ));
        assert_eq!(st(&a).snapshots.as_ref().map(Vec::len), Some(2));
        let _ = a.backup_update(Msg::OpenSnapshot(1));
        assert_eq!(st(&a).snapshot.as_ref().unwrap().id, "recente");
        assert_eq!(st(&a).root, home);
        assert_eq!(st(&a).dir, home);
        assert!(st(&a).nodes.is_none(), "lecture en cours");
        // Réponse d'un autre dossier : ignorée.
        let docs = home.join("Documents");
        let _ = a.backup_update(Msg::Listed("recente".into(), docs.clone(), Ok(Vec::new())));
        assert!(st(&a).nodes.is_none());
        // Le même dossier d'une autre copie aussi.
        let _ = a.backup_update(Msg::Listed("ancienne".into(), home.clone(), Ok(Vec::new())));
        assert!(st(&a).nodes.is_none());
        let _ = a.backup_update(Msg::Listed(
            "recente".into(),
            home.clone(),
            Ok(vec![(node(&docs, backup::NodeKind::Dir), true)]),
        ));
        assert_eq!(st(&a).nodes.as_ref().map(Vec::len), Some(1));
        let _ = a.backup_update(Msg::Browse(docs.clone()));
        assert_eq!(st(&a).dir, docs);
        assert!(st(&a).nodes.is_none());
        // La page se dessine à chaque étape.
        draw(&mut a);
        let _ = a.backup_update(Msg::Restored(Ok(home.join("Documents/a (copie).txt"))));
        assert!(st(&a).restored.is_some());
        let _ = a.backup_update(Msg::Restored(Err("disque absent".into())));
        assert_eq!(st(&a).outcome, Some((false, "disque absent".into())));
        let _ = a.backup_update(Msg::CloseSnapshot);
        assert!(st(&a).snapshot.is_none());
        draw(&mut a);
        // Un autre dépôt : ses copies à lui seront lues, le profil reste.
        let _ = a.backup_update(Msg::RestoreFrom("/srv/b".into()));
        assert!(st(&a).snapshots.is_none());
        assert_eq!(st(&a).restore_depot().unwrap().repo, "/srv/b");
        assert!(backup::options(&a.cfg.general).destination.is_empty());
    }

    /// Restaurer dans un dossier : chemin relatif refusé, jauge jusqu'à la fin.
    #[test]
    fn restaurer_dans_un_dossier() {
        let mut a = app();
        {
            let p = &mut a.panel.as_mut().unwrap().backup;
            p.loaded = true;
            p.probe.restic = Some("0.20.0".into());
            p.probe.depots = vec![depot("/srv/a", true)];
            p.snapshots = Some(vec![snap("x", "2026-11-28T18:00:00+01:00")]);
            p.snapshot = Some(snap("x", "2026-11-28T18:00:00+01:00"));
            p.root = backup::home();
            p.dir = backup::home();
        }
        let _ = a.backup_update(Msg::ToFolder(true));
        let _ = a.backup_update(Msg::FolderDraft("relatif".into()));
        let _ = a.backup_update(Msg::Restore(backup::home()));
        assert!(matches!(st(&a).outcome, Some((false, _))));
        assert!(st(&a).restoring.is_none());
        let _ = a.backup_update(Msg::FolderDraft("/tmp/retour".into()));
        let _ = a.backup_update(Msg::Restore(backup::home()));
        assert!(st(&a).restoring.is_some() && st(&a).reading);
        draw(&mut a);
        let _ = a.backup_update(Msg::Restored(Ok("/tmp/retour/u".into())));
        assert!(st(&a).restoring.is_none() && !st(&a).reading);
        draw(&mut a);
    }

    /// Ce qui empêche de restaurer se dit, onglet par onglet.
    #[test]
    fn obstacles_dessines() {
        let mut a = app();
        a.panel.as_mut().unwrap().backup.loaded = true;
        draw(&mut a);
        for f in [
            (|d| d.availability = Availability::DiskAbsent) as fn(&mut Depot),
            |d| d.exists = Some(false),
            |d| d.keyring = live::Keyring::Missing,
            |d| d.keyring = live::Keyring::Locked,
        ] {
            let mut d = depot("/run/media/u/T7/x", true);
            f(&mut d);
            let p = &mut a.panel.as_mut().unwrap().backup;
            p.probe.secret_tool = true;
            p.probe.restic = Some("0.20.0".into());
            p.probe.depots = vec![d];
            draw(&mut a);
        }
        let _ = a.backup_update(Msg::LinkRepository("/run/media/u/T7/x".into()));
        assert_eq!(st(&a).link.as_deref(), Some("/run/media/u/T7/x"));
        draw(&mut a);
    }

    #[test]
    fn dossiers_ajoutes_et_retires() {
        let mut a = app();
        let sources = |a: &App| backup::options(&a.cfg.general).sources;
        let _ = a.backup_update(Msg::RemoveSource(backup::home()));
        assert!(sources(&a).is_empty());
        let docs = backup::home().join("Mes documents");
        let _ = a.backup_update(Msg::SourcesPicked(Ok(vec!["/srv/x".into(), docs])));
        assert_eq!(sources(&a), ["/srv/x", "~/Mes documents"]);
        // Annulé, ou déjà là : rien ne change.
        let _ = a.backup_update(Msg::SourcesPicked(Ok(Vec::new())));
        let _ = a.backup_update(Msg::SourcesPicked(Ok(vec!["/srv/x".into()])));
        assert_eq!(sources(&a).len(), 2);
        // Un nom à virgule couperait la liste : refusé, et dit.
        let _ = a.backup_update(Msg::SourcesPicked(Ok(vec!["/srv/a, b".into()])));
        assert_eq!(sources(&a).len(), 2);
        assert!(matches!(st(&a).outcome, Some((false, _))));
        let _ = a.backup_update(Msg::SourcesPicked(Err("portail absent".into())));
        assert!(matches!(st(&a).outcome, Some((false, _))));
        draw(&mut a);
        let _ = a.backup_update(Msg::AddSources(vec![backup::home()]));
        assert_eq!(sources(&a), ["/srv/x", "~/Mes documents", "~"]);
        let _ = a.backup_update(Msg::RemoveSource(backup::home().join("Mes documents")));
        let _ = a.backup_update(Msg::RemoveSource(backup::home()));
        assert_eq!(backup::options(&a.cfg.general).sources, ["/srv/x"]);
        let _ = a.backup_update(Msg::RemoveSource("/srv/x".into()));
        assert!(backup::options(&a.cfg.general).sources.is_empty());
    }

    #[test]
    fn destination_choisie() {
        let mut a = app();
        a.panel.as_mut().unwrap().backup.snapshots =
            Some(vec![snap("x", "2026-11-28T18:00:00+01:00")]);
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
        assert!(st(&a).busy, "réglage en cours");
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
        let _ = a.backup_update(Msg::AddSources(vec![backup::home()]));
        assert_eq!(backup::options(&a.cfg.general).sources, ["~"]);
        let _ = a.backup_update(Msg::RemoveSource(backup::home()));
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
        let _ = a.backup_update(Msg::Live(o.clone(), 99, Box::default(), Vec::new()));
        assert!(
            matches!(st(&a).probe.summary, Summary::Running { .. }),
            "relecture périmée"
        );
        let watch = st(&a).watch;
        let _ = a.backup_update(Msg::Live(o, watch, Box::default(), Vec::new()));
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
