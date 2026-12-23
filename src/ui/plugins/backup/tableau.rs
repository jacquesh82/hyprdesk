//! Onglet Vue d'ensemble : l'état en une phrase, ce qu'il reste à faire, où
//! sont les données (chaque dépôt), le fonctionnement et l'activité.

use iced::widget::{Space, column, container, progress_bar, row};
use iced::{Alignment, Color, Element, Length};

use super::super::super::{App, Msg as UiMsg, color};
use super::{Msg, State, wrap};
use crate::backup::tableau::{self, Depot, Level, Obstacle, Step};
use crate::backup::{self, Availability, Summary, live};
use crate::i18n::text;

/// Lignes d'activité montrées avant « Tout l'historique ».
const ACTIVITE: usize = 5;
/// Copies de la frise.
const FRISE: usize = 30;

/// Date et heure locales d'un horodatage Unix.
pub(super) fn date(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

impl App {
    /// Jauge fine, de 0 à 1.
    pub(super) fn backup_gauge<'a>(&self, ratio: f32, tone: Color) -> Element<'a, UiMsg> {
        let track = color(self.cfg.general.theme.fg, 0.15);
        progress_bar(0.0..=1.0, ratio.clamp(0.0, 1.0))
            .girth(6)
            .length(Length::Fill)
            .style(move |_| progress_bar::Style {
                background: track.into(),
                bar: tone.into(),
                border: iced::Border::default().rounded(3),
            })
            .into()
    }

    pub(super) fn backup_dashboard<'a>(&'a self, st: &'a State) -> Element<'a, UiMsg> {
        let pr = &st.probe;
        let o = backup::options(&self.cfg.general);
        let now = chrono::Utc::now().timestamp();
        let ink = self.ink();
        let (fg, dim) = (ink.fg, ink.dim);
        let has_sources = pr.sources.iter().any(live::Source::passed);
        let automatic = o.schedule != backup::Schedule::Off;
        let mut col = column![self.backup_state_card(st, now, has_sources)].spacing(10);

        // — À faire —
        let active = pr.depots.iter().find(|d| d.active);
        let steps = tableau::steps(
            active,
            pr.restic.is_some(),
            pr.secret_tool,
            has_sources,
            automatic,
        );
        if !steps.is_empty() {
            col = col.push(self.section("À faire"));
            let mut list = column![].spacing(8).width(Length::Fill);
            for (i, step) in steps.iter().enumerate() {
                let action = match step {
                    Step::ChooseDestination
                    | Step::CreateRepository(_)
                    | Step::LinkRepository(_) => {
                        Some(("Ouvrir les destinations", Msg::Show("destinations")))
                    }
                    Step::ChooseFolders => Some(("Choisir les dossiers", Msg::Show("contenu"))),
                    Step::ChooseSchedule => Some(("Chaque jour", Msg::Schedule("daily"))),
                    Step::UnlockKeyring => Some(("Réessayer", Msg::Refresh)),
                    Step::PlugDisk(_) | Step::InstallRestic | Step::InstallSecretTool => None,
                };
                let mut line = row![
                    text(format!("{}. {}", i + 1, step.text()))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg)
                        .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center);
                if let Some((label, msg)) = action {
                    line = line.push(self.backup_quiet(label, Some(msg)));
                }
                list = list.push(line);
            }
            col = col.push(self.backup_card(list, None));
        }

        // — Où sont vos données —
        if !pr.depots.is_empty() {
            col = col.push(self.section("Où sont vos données"));
            for d in &pr.depots {
                col = col.push(self.backup_card(self.backup_depot(d, now, true), None));
            }
        }

        // — Fonctionnement —
        if active.is_some() {
            col = col.push(self.section("Fonctionnement"));
            let folders = pr.sources.iter().filter(|s| s.passed()).count();
            let check = active.and_then(|d| tableau::last_check(&d.state));
            let tiles = [
                ("Dossiers sauvegardés", folders.to_string(), folders == 0),
                (
                    "Fréquence",
                    crate::i18n::tr(super::schedule_label(o.schedule)).to_string(),
                    false,
                ),
                (
                    "Prochaine copie",
                    match pr.next {
                        Some(n) if n > now => date(n),
                        Some(_) => crate::i18n::tr("imminente").to_string(),
                        None if automatic => crate::i18n::tr("en attente").to_string(),
                        None => crate::i18n::tr("à la demande").to_string(),
                    },
                    automatic && pr.next.is_none(),
                ),
                (
                    "Dernière vérification",
                    match check {
                        Some(r) => format!(
                            "{} · {}",
                            live::result_text(r),
                            backup::ago_text(now - r.ended)
                        ),
                        None => crate::i18n::tr("jamais").to_string(),
                    },
                    check.is_some_and(|r| r.result != backup::RESULT_OK),
                ),
            ];
            let warn = crate::ui::tone::warning();
            col = col.push(
                row(tiles.into_iter().map(|(label, value, bad)| {
                    self.backup_card(
                        column![
                            self.backup_small(crate::i18n::tr(label).to_string(), dim),
                            text(value)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(15.0))
                                .color(if bad { warn } else { fg }),
                        ]
                        .spacing(4)
                        .width(150),
                        None,
                    )
                }))
                .spacing(8)
                .wrap(),
            );
        }
        self.backup_activity(st, col).into()
    }

    /// L'état d'ensemble, la copie en cours et les gestes principaux.
    fn backup_state_card<'a>(
        &'a self,
        st: &'a State,
        now: i64,
        has_sources: bool,
    ) -> Element<'a, UiMsg> {
        let pr = &st.probe;
        let ink = self.ink();
        let v = tableau::verdict(&pr.depots, now);
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let tone = match v.level {
            Level::Good => crate::ui::tone::success(),
            Level::Busy => accent,
            Level::Attention => crate::ui::tone::warning(),
            Level::Danger => crate::ui::tone::danger(),
        };
        let dot = container(Space::new().width(12).height(12)).style(move |_| container::Style {
            background: Some(tone.into()),
            border: iced::Border::default().rounded(6),
            ..Default::default()
        });
        let mut words = column![
            text(v.title)
                .font(self.title_font())
                .size(crate::ui::tokens::ts(17.0))
                .color(ink.fg)
        ]
        .spacing(4)
        .width(Length::Fill);
        if !v.detail.is_empty() {
            words = words.push(self.backup_small(v.detail, ink.dim));
        }
        let mut card = column![row![dot, words].spacing(12).align_y(Alignment::Center)].spacing(12);
        // La copie suivie en direct, d'où qu'elle vienne.
        let running = matches!(pr.summary, Summary::Running { .. });
        if running && let Some(r) = &pr.state.running {
            card = card.push(self.backup_gauge(r.percent as f32, accent));
            for l in live::progress_lines(r, now) {
                card = card.push(self.backup_small(l, ink.dim));
            }
        }
        let can_run = pr.depots.iter().any(|d| d.active)
            && pr.restic.is_some()
            && pr.password
            && !running
            && pr.availability != Some(Availability::DiskAbsent);
        let retry = matches!(
            pr.summary,
            Summary::Failed { .. } | Summary::Interrupted { .. }
        );
        let mut actions = row![].spacing(8);
        if running {
            actions = actions.push(if st.stopping {
                self.backup_small(
                    crate::i18n::tr("Arrêt en cours : restic finit proprement…").to_string(),
                    ink.dim,
                )
            } else {
                self.backup_button("Arrêter", Some(Msg::Stop))
            });
        } else {
            actions = actions.push(self.backup_button(
                if retry {
                    "Réessayer"
                } else {
                    "Sauvegarder maintenant"
                },
                (can_run && has_sources).then_some(Msg::RunNow),
            ));
        }
        actions = actions
            .push(self.backup_quiet(
                "Restaurer…",
                (!pr.depots.is_empty()).then_some(Msg::Show("restaurer")),
            ))
            .push(self.backup_quiet("Vérifier le dépôt", can_run.then_some(Msg::Check)));
        self.backup_card(card.push(actions.wrap()), Some(tone))
    }

    /// Un dépôt : ce qu'il est, son état, sa dernière copie, sa place.
    /// `restore` : avec le bouton Restaurer.
    pub(super) fn backup_depot<'a>(
        &'a self,
        d: &'a Depot,
        now: i64,
        restore: bool,
    ) -> iced::widget::Column<'a, UiMsg> {
        let ink = self.ink();
        let (ok, warn) = (crate::ui::tone::success(), crate::ui::tone::warning());
        let mut head = row![
            text(d.name())
                .font(self.title_font())
                .size(crate::ui::tokens::ts(15.0))
                .color(ink.fg)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if d.active {
            head = head.push(self.backup_badge("Profil actif", ink.accent));
        }
        head = head.push(match d.availability {
            Availability::Ready => self.backup_badge("Accessible", ok),
            Availability::DiskAbsent => self.backup_badge("Débranché", warn),
            Availability::Remote => self.backup_badge("Serveur distant", ink.dim),
        });
        match d.obstacle() {
            Some(Obstacle::NoRepository) => {
                head = head.push(self.backup_badge("Dépôt à créer", warn));
            }
            _ if d.keyring == live::Keyring::Present => {}
            _ if d.keyring.missing() => {
                head = head.push(self.backup_badge("Mot de passe à donner", warn));
            }
            _ => head = head.push(self.backup_badge("Trousseau fermé", warn)),
        }
        let mut col = column![
            head.wrap(),
            super::super::super::selectable::selectable(d.repo.clone())
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim),
        ]
        .spacing(6)
        .width(Length::Fill);
        col = col.push(match d.state.last_success {
            Some(t) => self.backup_small(
                crate::tr!(
                    "Dernière copie {t} · {d} · {s} ajoutés",
                    t = backup::ago_text(now - t),
                    d = date(t),
                    s = backup::size_text(d.state.last_added)
                ),
                ink.fg,
            ),
            None => self.backup_small(
                crate::i18n::tr("Aucune copie faite depuis ce poste.").to_string(),
                ink.fg,
            ),
        });
        if d.state.last_unreadable > 0 {
            col = col.push(self.backup_small(
                crate::tr!(
                    "{n} fichiers illisibles à la dernière copie",
                    n = d.state.last_unreadable
                ),
                warn,
            ));
        }
        if let Summary::Failed { .. } = &d.summary {
            col = col.push(self.backup_small(
                backup::summary_text(&d.summary, now),
                crate::ui::tone::danger(),
            ));
        }
        if let Some(n) = d.copies {
            col =
                col.push(self.backup_small(crate::tr!("{n} copies dans le dépôt", n = n), ink.dim));
        }
        if let Some(e) = d.space.as_ref().filter(|e| e.total > 0) {
            let ratio = e.used as f32 / e.total as f32;
            col = col.push(self.backup_gauge(ratio, if ratio > 0.9 { warn } else { ink.accent }));
            col = col.push(self.backup_small(
                crate::tr!(
                    "{l} libres sur {t}",
                    l = backup::size_text(e.avail),
                    t = backup::size_text(e.total)
                ),
                if ratio > 0.9 { warn } else { ink.dim },
            ));
        }
        if restore && d.obstacle().is_none() {
            col = col.push(self.backup_quiet(
                "Restaurer depuis ce dépôt",
                Some(Msg::RestoreFrom(d.repo.clone())),
            ));
        }
        col
    }

    /// Frise des dernières copies de tous les dépôts, puis leur détail.
    fn backup_activity<'a>(
        &'a self,
        st: &'a State,
        mut col: iced::widget::Column<'a, UiMsg>,
    ) -> iced::widget::Column<'a, UiMsg> {
        let all = tableau::history(&st.probe.depots);
        if all.is_empty() {
            return col;
        }
        let ink = self.ink();
        let (ok, warn, bad) = (
            crate::ui::tone::success(),
            crate::ui::tone::warning(),
            crate::ui::tone::danger(),
        );
        col = col.push(self.section("Activité"));
        let shown = &all[..all.len().min(FRISE)];
        // La hauteur redit la couleur : une copie qui n'a pas abouti est basse.
        let bar = |r: &backup::Record| -> Element<'a, UiMsg> {
            let (tone, height) = match r.result.as_str() {
                backup::RESULT_OK => (ok, 24),
                backup::RESULT_PARTIAL => (warn, 24),
                backup::RESULT_INTERRUPTED => (warn, 10),
                _ => (bad, 10),
            };
            container(Space::new().width(10).height(height))
                .style(move |_| container::Style {
                    background: Some(tone.into()),
                    border: iced::Border::default().rounded(2),
                    ..Default::default()
                })
                .into()
        };
        col = col.push(
            row(shown.iter().rev().map(|(_, r)| bar(r)))
                .spacing(4)
                .align_y(Alignment::End)
                .height(24),
        );
        let count = |f: &dyn Fn(&str) -> bool| shown.iter().filter(|(_, r)| f(&r.result)).count();
        col = col.push(self.backup_small(
            crate::tr!(
                "{n} dernières opérations : {a} réussies, {p} avec des fichiers illisibles, {e} non abouties",
                n = shown.len(),
                a = count(&|r| r == backup::RESULT_OK),
                p = count(&|r| r == backup::RESULT_PARTIAL),
                e = count(&|r| r != backup::RESULT_OK && r != backup::RESULT_PARTIAL)
            ),
            ink.dim,
        ));
        let limit = if st.all_history { all.len() } else { ACTIVITE };
        let several = st.probe.depots.len() > 1;
        for (d, r) in all.iter().take(limit) {
            let failed = !matches!(
                r.result.as_str(),
                backup::RESULT_OK | backup::RESULT_PARTIAL
            );
            let open = st.expanded == Some(r.started);
            let mut line = row![self.backup_small(
                live::record_line(r),
                if r.result == backup::RESULT_FAILED {
                    bad
                } else {
                    ink.fg
                }
            )]
            .spacing(10)
            .align_y(Alignment::Center);
            if several {
                line = line.push(self.backup_small(d.name(), ink.dim));
            }
            if failed && !r.message.is_empty() {
                line = line.push(self.backup_quiet(
                    if open { "Masquer" } else { "Détails" },
                    Some(Msg::ToggleRecord(r.started)),
                ));
            }
            col = col.push(line.wrap());
            if failed && open {
                col = col.push(
                    container(
                        super::super::super::selectable::selectable(r.message.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(ink.dim),
                    )
                    .padding([0, 16]),
                );
            }
        }
        if all.len() > limit {
            col = col.push(self.backup_quiet("Tout l'historique", Some(Msg::AllHistory)));
        }
        col
    }

    /// Pastille d'état : un mot, sur un voile de sa couleur.
    fn backup_badge<'a>(&self, label: &'static str, tone: Color) -> Element<'a, UiMsg> {
        container(
            text(crate::i18n::tr(label))
                .font(self.font)
                .size(crate::ui::tokens::ts(11.0))
                .color(self.ink().fg),
        )
        .padding([2, 8])
        .style(move |_| container::Style {
            background: Some(Color { a: 0.18, ..tone }.into()),
            border: iced::Border::default()
                .rounded(999)
                .width(1)
                .color(Color { a: 0.6, ..tone }),
            ..Default::default()
        })
        .into()
    }

    /// Carte : un voile léger, liseré de `tone` s'il est donné.
    pub(super) fn backup_card<'a>(
        &self,
        content: impl Into<Element<'a, UiMsg>>,
        tone: Option<Color>,
    ) -> Element<'a, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let full = tone.is_some();
        let card = container(content)
            .padding(14)
            .style(move |_| container::Style {
                background: Some(
                    Color {
                        a: if full { 0.1 } else { 0.05 },
                        ..tone.unwrap_or(fg)
                    }
                    .into(),
                ),
                border: iced::Border::default().rounded(10).width(1).color(Color {
                    a: if full { 0.5 } else { 0.12 },
                    ..tone.unwrap_or(fg)
                }),
                ..Default::default()
            });
        card.into()
    }

    /// Petit texte de la page.
    pub(super) fn backup_small<'a>(&self, t: String, c: Color) -> Element<'a, UiMsg> {
        text(t)
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(c)
            .into()
    }

    /// Bouton secondaire : un seul geste principal par carte.
    pub(super) fn backup_quiet<'a>(&self, label: &'a str, msg: Option<Msg>) -> Element<'a, UiMsg> {
        let on = msg.is_some();
        self.focusable_when(
            iced::widget::button(
                text(label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
            .style(iced::widget::button::secondary)
            .on_press_maybe(msg.map(wrap)),
            on,
        )
    }
}
