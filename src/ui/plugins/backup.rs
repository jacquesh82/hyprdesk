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
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::path::PathBuf;

use crate::backup::{self, Availability, Summary};
use crate::i18n::text;
use iced::widget::{button, column, container, radio, row, text_input};
use iced::{Alignment, Color, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "backup",
    label: "Sauvegarde",
    icon: "drive-removable-media",
    summary: "Copies du dossier personnel par restic : destination, fréquence, état de la dernière copie.",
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
    pub state: backup::State,
    pub summary: Summary,
    /// Un cache restic existe déjà (`~/.cache/restic`) sans destination
    /// réglée : un dépôt d'avant hyprdesk, à reprendre.
    pub foreign_repo: bool,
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
            state: backup::State::default(),
            summary: Summary::Unconfigured,
            foreign_repo: false,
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
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<Probe>),
    /// Relit l'état (et, copie en cours, recommence deux secondes après
    /// tant que la page est ouverte).
    Refresh,
    DestDraft(String),
    DestApply,
    /// Dépôt sur un disque monté.
    UseDisk(PathBuf),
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
    Probe {
        restic: backup::restic_version(),
        secret_tool,
        password: secret_tool
            && dest
                .as_ref()
                .is_some_and(|d| backup::has_password(&d.repository())),
        availability: dest.as_ref().map(|d| d.availability(&mounts)),
        timer: backup::timer_active(),
        disks: backup::removable_mounts(&mounts),
        state: backup::load_state(),
        summary: backup::summary(o),
        foreign_repo,
    }
}

/// Relit l'état, hors du fil de l'interface.
pub fn load(app: &App) -> Task<UiMsg> {
    let o = backup::options(&app.cfg.general);
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || read(&o))
                .await
                .unwrap_or_default()
        },
        |p| wrap(Msg::Loaded(Box::new(p))),
    )
}

/// Champs remplis depuis la configuration à l'arrivée sur la page.
pub(in crate::ui) fn init_fields(app: &mut App) {
    let g = app.cfg.general.clone();
    let Some(p) = app.panel.as_mut() else {
        return;
    };
    let s = &mut p.backup;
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
fn spawn_run() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .args(["backup", "run"])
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

impl App {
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
        let mut tasks = vec![saved];
        if backup::needs_reschedule(&before, &after) {
            if let Some(p) = self.panel.as_mut() {
                p.backup.busy = true;
            }
            tasks.push(reschedule(after));
        } else {
            tasks.push(load(self));
        }
        Ok(Task::batch(tasks))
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
        let now = chrono::Utc::now().timestamp();

        let mut col = column![self.section("Sauvegarde des données")].spacing(10);
        col = col.push(small(
            crate::i18n::tr(
                "hyprdesk copie votre dossier personnel avec restic vers un disque externe, un dossier ou un serveur SFTP. Les copies sont chiffrées par un mot de passe gardé dans le trousseau ; un fichier se restaure à côté de l'original, jamais par-dessus.",
            )
            .to_string(),
            dim,
        ));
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
            Summary::Failed { .. } | Summary::Late { .. } | Summary::Waiting { .. } => warn,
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
        let running = matches!(pr.summary, Summary::Running { .. });
        let can_run = dest.is_some()
            && pr.restic.is_some()
            && pr.password
            && !running
            && pr.availability != Some(Availability::DiskAbsent);
        col =
            col.push(self.backup_button("Sauvegarder maintenant", can_run.then_some(Msg::RunNow)));

        // — Destination —
        col = col.push(self.section("Destination"));
        match &dest {
            None => {
                col = col.push(small(
                    crate::i18n::tr("Aucune : choisissez un disque externe ou un dossier.")
                        .to_string(),
                    fg,
                ));
            }
            Some(d) => {
                col = col.push(
                    super::super::selectable::selectable(d.repository())
                        .font(font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg),
                );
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
        let repo = dest.as_ref().map(|d| d.repository());
        if pr.disks.is_empty() {
            col = col.push(small(
                crate::i18n::tr("Aucun disque externe branché.").to_string(),
                dim,
            ));
        } else {
            let mut disks = row![].spacing(8);
            for m in &pr.disks {
                let target = backup::disk_destination(m);
                let name = m
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| m.to_string_lossy().into_owned());
                let chosen = repo.as_deref() == Some(target.as_str());
                let label = if chosen {
                    crate::tr!("« {d} » (choisi)", d = name)
                } else {
                    crate::tr!("Utiliser « {d} »", d = name)
                };
                disks = disks.push(
                    self.focusable_when(
                        button(text(label).font(font).size(crate::ui::tokens::ts(13.0)))
                            .padding([6, 14])
                            .on_press_maybe((!chosen).then(|| wrap(Msg::UseDisk(m.clone())))),
                        !chosen,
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
                    (st.dest_draft.trim() != o.destination.trim()
                        && !st.dest_draft.trim().is_empty())
                    .then_some(Msg::DestApply),
                ),
                self.backup_button("Retirer", dest.is_some().then_some(Msg::DestClear)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );

        // Dépôt à créer ou à relier : le mot de passe va au trousseau.
        if dest.is_some() && !pr.password && pr.secret_tool && pr.restic.is_some() {
            col = col.push(small(
                crate::i18n::tr(
                    "Mot de passe du dépôt absent du trousseau : créez le dépôt, ou reliez un dépôt existant avec son mot de passe.",
                )
                .to_string(),
                warn,
            ));
            let ready = !st.busy && pr.availability != Some(Availability::DiskAbsent);
            col = col.push(
                row![
                    self.backup_button(
                        "Créer le dépôt (mot de passe tiré au hasard)",
                        ready.then_some(Msg::Init(false)),
                    ),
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

        // — Dossiers et conservation —
        col = col.push(self.section("Dossiers et conservation"));
        for (i, f) in Field::ALL.iter().enumerate() {
            let Some(opt) = crate::design_options::find(&format!("backup.{}", f.key())) else {
                continue;
            };
            let f = *f;
            let wide = matches!(f, Field::Sources | Field::Exclude);
            let input = text_input(
                match f {
                    Field::Sources => crate::i18n::tr("~ (dossier personnel)"),
                    Field::Exclude => crate::i18n::tr("*.iso, ~/Vidéos/brouillons"),
                    _ => "",
                },
                &st.drafts[i],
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
            col = col.push(self.field(opt.label, "", self.focusable(input)));
        }
        col = col.push(small(
            crate::i18n::tr(
                "Toujours exclus : caches (dont les dossiers marqués CACHEDIR.TAG, comme les target/ de cargo), corbeille, node_modules, environnements Python, stockage des conteneurs, et tout dossier qui contient un fichier .nobackup.",
            )
            .to_string(),
            dim,
        ));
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
            Msg::Loaded(probe) => {
                let running = matches!(probe.summary, Summary::Running { .. });
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.backup.loaded = true;
                p.backup.probe = *probe;
                if running && p.tab == INFO.id {
                    later(2000)
                } else {
                    Task::none()
                }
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
                let v = self
                    .panel
                    .as_ref()
                    .map(|p| p.backup.dest_draft.trim().to_string())
                    .unwrap_or_default();
                if !v.is_empty() && backup::Destination::parse(&v, &backup::home()).is_none() {
                    return fail(
                        self,
                        crate::tr!(
                            "« {v} » : chemin absolu, ~/… ou sftp:utilisateur@hôte:/chemin attendu",
                            v = v
                        ),
                    );
                }
                self.backup_set("destination", &v)
                    .unwrap_or_else(|e| fail(self, e))
            }
            Msg::UseDisk(mount) => {
                let v = backup::disk_destination(&mount);
                if let Some(p) = self.panel.as_mut() {
                    p.backup.dest_draft = v.clone();
                }
                self.backup_set("destination", &v)
                    .unwrap_or_else(|e| fail(self, e))
            }
            Msg::DestClear => {
                if let Some(p) = self.panel.as_mut() {
                    p.backup.dest_draft.clear();
                }
                self.backup_set("destination", "")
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
                let r = if cfg!(test) { Ok(()) } else { spawn_run() };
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
                for (i, f) in Field::ALL.iter().enumerate() {
                    let name = format!("backup.{}", f.key());
                    let v = match f {
                        Field::Sources | Field::Exclude => list_text(&drafts[i]),
                        _ => drafts[i].trim().to_string(),
                    };
                    if let Err(e) =
                        crate::design_options::set(&mut self.settings, &self.cfg, &name, &v)
                    {
                        let label = crate::design_options::find(&name)
                            .map_or("", |o| crate::i18n::tr(o.label));
                        return fail(self, format!("{label} : {e}"));
                    }
                }
                let saved = self.commit();
                let after = backup::options(&self.cfg.general);
                if let Some(p) = self.panel.as_mut() {
                    p.backup.outcome = (before != after)
                        .then(|| (true, crate::i18n::tr("Réglages enregistrés.").to_string()));
                }
                Task::batch([saved, load(self)])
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
