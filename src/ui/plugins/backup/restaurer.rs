//! Onglet Restaurer : d'où (un dépôt, actif ou non), vers où, puis les
//! copies par date, le parcours de l'une d'elles et la restauration.

use iced::widget::{Space, button, column, radio, row, text_input};
use iced::{Alignment, Element, Length};

use super::super::super::{App, Msg as UiMsg, color};
use super::{Msg, State, wrap};
use crate::backup::tableau::{Depot, Obstacle};
use crate::backup::{self, live};
use crate::i18n::text;

/// Copies montrées avant « Toutes les copies ».
const RECENT: usize = 12;

/// Date locale d'une copie (faite ailleurs, elle garde son instant).
fn when(s: &backup::Snapshot) -> String {
    super::tableau::date(s.time.timestamp())
}

impl App {
    pub(super) fn backup_restore_page<'a>(&'a self, st: &'a State) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let tr = crate::i18n::tr;
        let mut col = column![
            self.section("Restaurer"),
            self.backup_small(
                tr("Retrouvez un fichier ou un dossier tel qu'il était à une date. Rien n'est jamais remplacé : ce qui revient porte la date de sa copie.")
                    .to_string(),
                ink.dim,
            )
        ]
        .spacing(10);
        let Some(d) = st.restore_depot() else {
            col = col.push(
                self.backup_small(
                    tr("Aucun dépôt connu : ajoutez la destination qui contient vos copies.")
                        .to_string(),
                    ink.fg,
                ),
            );
            col = col.push(
                self.backup_button("Ouvrir les destinations", Some(Msg::Show("destinations"))),
            );
            return col.into();
        };
        if st.probe.depots.len() > 1 {
            col = col.push(self.section("Depuis"));
            col = col.push(self.backup_source_choice(&st.probe.depots, d));
        }
        if let Some(o) = d.obstacle() {
            return col.push(self.backup_obstacle(st, d, o)).into();
        }
        if st.probe.restic.is_none() {
            col = col.push(
                self.backup_small(
                    tr("restic n'est pas installé : installez le paquet restic pour sauvegarder.")
                        .to_string(),
                    crate::ui::tone::warning(),
                ),
            );
            return col.into();
        }
        // — Vers —
        col = col.push(self.section("Vers"));
        let folder = usize::from(st.to_folder);
        col = col.push(
            row([tr("À côté de l'original"), tr("Dans un dossier")]
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    self.focusable(
                        radio(label, i, Some(folder), |v| wrap(Msg::ToFolder(v == 1)))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(14.0)),
                    )
                }))
            .spacing(14)
            .wrap(),
        );
        if st.to_folder {
            col = col.push(
                self.focusable(
                    text_input(tr("~/Restauration"), &st.folder_draft)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .padding(6)
                        .width(Length::Fill)
                        .on_input(|v| wrap(Msg::FolderDraft(v))),
                ),
            );
        }
        // — Restauration en cours, ou la dernière —
        if let Some((path, p)) = &st.restoring {
            let ratio = p.get();
            col = col.push(
                self.backup_card(
                    column![
                        self.backup_small(
                            crate::tr!(
                                "Restauration de {p} : {n} %",
                                p = live::tilde(path, &backup::home()),
                                n = (ratio * 100.0).round() as i64
                            ),
                            ink.fg
                        ),
                        self.backup_gauge(ratio, ink.accent),
                    ]
                    .spacing(8),
                    Some(ink.accent),
                ),
            );
        }
        if let Some(r) = &st.restored {
            col = col.push(
                self.backup_card(
                    row![
                        self.backup_small(crate::tr!("Restauré : {p}", p = r.display()), ink.fg),
                        self.backup_quiet("Montrer", Some(Msg::Reveal(r.clone()))),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .wrap(),
                    Some(crate::ui::tone::success()),
                ),
            );
        }
        match (&st.snapshots, &st.snapshot) {
            (None, _) => {
                col = col.push(self.section("Copies du dépôt"));
                col = col.push(if st.reading {
                    self.backup_small(tr("Lecture des copies…").to_string(), ink.dim)
                } else {
                    self.backup_button("Parcourir les copies", Some(Msg::LoadSnapshots))
                });
            }
            (Some(list), None) => col = col.push(self.backup_snapshots(st, list)),
            (Some(_), Some(snap)) => col = col.push(self.backup_browse(st, snap)),
        }
        col.into()
    }

    /// Pourquoi ce dépôt ne se lit pas maintenant, et quoi faire.
    fn backup_obstacle<'a>(
        &'a self,
        st: &'a State,
        d: &'a Depot,
        o: Obstacle,
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let now = chrono::Utc::now().timestamp();
        let (words, action) = match o {
            Obstacle::Absent => (
                crate::tr!(
                    "« {d} » est débranché. Branchez-le : la page le verra d'elle-même.",
                    d = d.name()
                ),
                None,
            ),
            Obstacle::NoRepository => (
                crate::tr!("« {d} » ne contient encore aucun dépôt.", d = d.name()),
                Some(("Ouvrir les destinations", Msg::Show("destinations"))),
            ),
            Obstacle::NoPassword => (
                crate::tr!(
                    "Les copies de « {d} » sont chiffrées : il faut le mot de passe du dépôt.",
                    d = d.name()
                ),
                Some((
                    "Donner le mot de passe",
                    Msg::LinkRepository(d.repo.clone()),
                )),
            ),
            Obstacle::Keyring => (
                d.keyring
                    .problem(&d.repo, st.probe.keyring_owner.as_deref())
                    .unwrap_or_default(),
                Some(("Réessayer", Msg::Refresh)),
            ),
        };
        let mut card = column![
            text(words)
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.fg)
        ]
        .spacing(10)
        .width(Length::Fill);
        if let Some(t) = d.state.last_success {
            card = card.push(self.backup_small(
                crate::tr!(
                    "Dernière copie {t} · {d}",
                    t = backup::ago_text(now - t),
                    d = super::tableau::date(t)
                ),
                ink.dim,
            ));
        }
        if let Some((label, msg)) = action {
            card = card.push(self.backup_button(label, Some(msg)));
        }
        self.backup_card(card, Some(crate::ui::tone::warning()))
    }

    /// Les copies, de la plus récente à la plus ancienne.
    fn backup_snapshots<'a>(
        &'a self,
        st: &'a State,
        list: &'a [backup::Snapshot],
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let mut col = column![self.section("Copies du dépôt")].spacing(10);
        if list.is_empty() {
            col = col.push(
                self.backup_small(crate::i18n::tr("Aucune copie encore.").to_string(), ink.dim),
            );
            return col.into();
        }
        let now = chrono::Utc::now().timestamp();
        let limit = if st.all_snapshots { list.len() } else { RECENT };
        for (i, s) in backup::recent_first(list, limit) {
            // Taille connue des copies faites par un restic récent.
            let mut about = backup::ago_text(now - s.time.timestamp());
            if s.bytes > 0 {
                about += &format!(" · {}", backup::size_text(s.bytes));
            }
            if !s.hostname.is_empty() {
                about += &format!(" · {}", s.hostname);
            }
            col = col.push(
                row![
                    text(when(s))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.fg),
                    self.backup_small(about, ink.dim),
                    Space::new().width(Length::Fill),
                    self.backup_quiet("Parcourir", Some(Msg::OpenSnapshot(i))),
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
        col.into()
    }

    /// Le contenu d'une copie, dossier par dossier.
    fn backup_browse<'a>(
        &'a self,
        st: &'a State,
        snap: &'a backup::Snapshot,
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let (fg, dim) = (ink.fg, ink.dim);
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let home = backup::home();
        let tr = crate::i18n::tr;
        let mut col = column![
            self.section("Copies du dépôt"),
            row![
                text(crate::tr!("Copie du {d}", d = when(snap)))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                Space::new().width(Length::Fill),
                self.backup_quiet("Autres copies", Some(Msg::CloseSnapshot)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        // Plusieurs dossiers sauvegardés : on passe de l'un à l'autre.
        if snap.paths.len() > 1 {
            col = col.push(
                row(snap.paths.iter().map(|p| {
                    let p = std::path::PathBuf::from(p);
                    self.backup_button_owned(
                        live::tilde(&p, &home),
                        (st.root != p).then(|| Msg::Root(p.clone())),
                    )
                }))
                .spacing(8)
                .wrap(),
            );
        }
        col = col.push(self.backup_small(live::tilde(&st.dir, &home), dim));
        // Le dossier de départ est trop gros pour revenir d'un bloc à côté
        // de lui-même ; dans un dossier choisi, la copie entière peut revenir.
        let whole = st.dir == st.root;
        col = col.push(
            row![
                self.backup_quiet(
                    "Dossier parent",
                    backup::browse_up(&st.dir, &st.root).map(Msg::Browse)
                ),
                self.backup_button(
                    if whole {
                        "Tout restaurer"
                    } else {
                        "Restaurer ce dossier"
                    },
                    (!st.reading && (!whole || st.to_folder)).then(|| Msg::Restore(st.dir.clone())),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        );
        if whole && !st.to_folder {
            col = col.push(self.backup_small(
                tr("Pour tout restaurer, choisissez « Dans un dossier ».").to_string(),
                dim,
            ));
        }
        let Some(nodes) = &st.nodes else {
            col = col.push(self.backup_small(tr("Lecture…").to_string(), dim));
            return col.into();
        };
        if nodes.is_empty() {
            col = col.push(self.backup_small(tr("Dossier vide.").to_string(), dim));
        }
        for (n, here) in nodes {
            let is_dir = n.kind == backup::NodeKind::Dir;
            let name: Element<'_, UiMsg> = if is_dir {
                self.focusable(
                    button(
                        text(format!("{}/", n.name))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0)),
                    )
                    .padding([2, 0])
                    .style(move |_, status| button::Style {
                        background: None,
                        text_color: if matches!(status, button::Status::Hovered) {
                            accent
                        } else {
                            fg
                        },
                        ..Default::default()
                    })
                    .on_press(wrap(Msg::Browse(n.path.clone()))),
                )
            } else {
                text(n.name.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg)
                    .into()
            };
            let mut line = row![name].spacing(10).align_y(Alignment::Center);
            if !is_dir {
                line = line.push(self.backup_small(backup::size_text(n.size), dim));
            }
            if !here {
                line = line.push(self.backup_small(
                    tr("supprimé depuis").to_string(),
                    crate::ui::tone::warning(),
                ));
            }
            line = line.push(Space::new().width(Length::Fill));
            line = line.push(self.backup_quiet(
                "Restaurer",
                (!st.reading).then(|| Msg::Restore(n.path.clone())),
            ));
            col = col.push(line);
        }
        col.into()
    }
}
