//! Onglet Destinations : ajouter un disque, un dossier ou un serveur ; les
//! profils connus, celui qui sert, et le mot de passe de chacun.

use iced::widget::{column, radio, row, text_input};
use iced::{Alignment, Element, Length};

use super::super::super::{App, Msg as UiMsg};
use super::{Msg, State, wrap};
use crate::backup::tableau::Depot;
use crate::backup::{Availability, Destination, live};

impl App {
    pub(super) fn backup_destinations<'a>(&'a self, st: &'a State) -> Element<'a, UiMsg> {
        let pr = &st.probe;
        let ink = self.ink();
        let dim = ink.dim;
        let now = chrono::Utc::now().timestamp();
        let can_switch = st.can_switch() && st.scan.is_none();
        let tr = crate::i18n::tr;
        let mut col = column![].spacing(10);

        // — Profils —
        if !pr.depots.is_empty() {
            col = col.push(self.section("Profils de sauvegarde"));
            col = col.push(self.backup_small(
                tr("Les copies vont au profil actif. Les autres gardent leurs copies et leurs réglages.")
                    .to_string(),
                dim,
            ));
            for d in &pr.depots {
                let mut card = self.backup_depot(d, now, false);
                if let Some(form) = self.backup_link_form(st, d) {
                    card = card.push(form);
                }
                let mut actions = row![].spacing(8);
                if d.active {
                    actions = actions.push(self.backup_quiet(
                        "Désactiver le profil",
                        can_switch.then_some(Msg::DestClear),
                    ));
                } else {
                    actions = actions.push(self.backup_button(
                        "Activer le profil",
                        can_switch.then(|| Msg::SelectRepository(d.repo.clone())),
                    ));
                    if needs_password(d) && st.link.as_deref() != Some(d.repo.as_str()) {
                        actions = actions.push(self.backup_quiet(
                            "Donner le mot de passe",
                            Some(Msg::LinkRepository(d.repo.clone())),
                        ));
                    }
                }
                col = col.push(self.backup_card(card.push(actions.wrap()), None));
            }
        }

        // — Ajouter —
        col = col.push(self.section("Ajouter une destination"));
        if pr.foreign_repo {
            col = col.push(self.backup_small(
                tr("Un dépôt restic a déjà servi sur ce poste (cache ~/.cache/restic) : pour le reprendre, donnez sa destination puis son mot de passe.")
                    .to_string(),
                dim,
            ));
        }
        if pr.disks.is_empty() {
            col = col.push(self.backup_small(tr("Aucun disque externe branché.").to_string(), dim));
        } else {
            let mut disks = row![].spacing(8);
            for m in &pr.disks {
                let name = m
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| m.to_string_lossy().into_owned());
                disks = disks.push(self.backup_button_owned(
                    crate::tr!("Utiliser « {d} »", d = name),
                    can_switch.then(|| Msg::UseDisk(m.clone())),
                ));
            }
            col = col.push(disks.wrap());
        }
        col = col.push(
            row![
                self.focusable(
                    text_input(
                        tr("/chemin/du/dossier ou sftp:utilisateur@hôte:/chemin"),
                        &st.dest_draft,
                    )
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(Length::Fill)
                    .on_input(|v| wrap(Msg::DestDraft(v)))
                    .on_submit(wrap(Msg::DestApply)),
                ),
                self.backup_quiet(
                    "Choisir",
                    (can_switch && !st.dest_draft.trim().is_empty()).then_some(Msg::DestApply),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        if st.scan.is_some() {
            col = col.push(self.backup_small(tr("Recherche des dépôts Restic…").into(), dim));
        }
        col = col.push(self.backup_small(
            tr("SFTP : restic se connecte par ssh sans terminal ; il faut une clé sans phrase de passe ou un agent SSH.")
                .to_string(),
            dim,
        ));
        col.into()
    }

    /// Créer le dépôt, ou s'y relier : le mot de passe va au trousseau.
    fn backup_link_form<'a>(&'a self, st: &'a State, d: &'a Depot) -> Option<Element<'a, UiMsg>> {
        let pr = &st.probe;
        let asked = match &st.link {
            Some(repo) => *repo == d.repo,
            None => d.active,
        };
        if !asked || !needs_password(d) || !pr.secret_tool || pr.restic.is_none() {
            return None;
        }
        let warn = crate::ui::tone::warning();
        let tr = crate::i18n::tr;
        if d.availability == Availability::DiskAbsent {
            return Some(self.backup_small(
                tr("Branchez ce disque pour donner son mot de passe.").to_string(),
                warn,
            ));
        }
        let ready = st.can_switch() && st.scan.is_none();
        let mut form = column![].spacing(8);
        // La vraie cause : pas d'entrée, trousseau verrouillé ou injoignable.
        let cause = (!d.keyring.missing())
            .then(|| d.keyring.problem(&d.repo, pr.keyring_owner.as_deref()))
            .flatten();
        let words = match (cause, d.exists) {
            (Some(c), _) => c,
            (None, Some(false)) => {
                tr("Aucun dépôt ici encore : créez-le, son mot de passe ira au trousseau.")
                    .to_string()
            }
            (None, _) => {
                tr("Un dépôt chiffré : donnez son mot de passe pour lire et écrire ses copies.")
                    .to_string()
            }
        };
        form = form.push(self.backup_small(words, warn));
        if d.exists != Some(true) {
            form = form.push(self.backup_button(
                "Créer le dépôt (mot de passe tiré au hasard)",
                ready.then_some(Msg::Init(false)),
            ));
        }
        form = form.push(
            row![
                self.focusable(
                    text_input(
                        if d.exists == Some(false) {
                            tr("ou un mot de passe à vous")
                        } else {
                            tr("mot de passe d'un dépôt existant")
                        },
                        &st.password_draft,
                    )
                    .secure(true)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(260)
                    .on_input(|v| wrap(Msg::PasswordDraft(v)))
                    .on_submit(wrap(Msg::Init(true))),
                ),
                self.backup_quiet(
                    if d.exists == Some(false) {
                        "Créer"
                    } else {
                        "Relier"
                    },
                    (ready && !st.password_draft.trim().is_empty()).then_some(Msg::Init(true)),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        );
        Some(form.into())
    }

    /// Choix du dépôt d'où restaurer, quand il y en a plusieurs.
    pub(super) fn backup_source_choice<'a>(
        &'a self,
        depots: &'a [Depot],
        chosen: &Depot,
    ) -> Element<'a, UiMsg> {
        let current = depots.iter().position(|d| d.repo == chosen.repo);
        row(depots.iter().enumerate().map(|(i, d)| {
            self.focusable(
                radio(d.name(), i, current, move |v| {
                    wrap(Msg::RestoreFrom(depots[v].repo.clone()))
                })
                .font(self.font)
                .size(crate::ui::tokens::ts(14.0)),
            )
        }))
        .spacing(14)
        .wrap()
        .into()
    }
}

/// Le dépôt est à créer ou à relier. Un trousseau fermé n'est pas un mot de
/// passe manquant, sauf si l'entrée y est illisible.
fn needs_password(d: &Depot) -> bool {
    let local_new = d.exists == Some(false) && !matches!(d.dest, Destination::Sftp(_));
    local_new
        || matches!(
            d.keyring,
            live::Keyring::Missing | live::Keyring::Unreadable(_)
        )
}
