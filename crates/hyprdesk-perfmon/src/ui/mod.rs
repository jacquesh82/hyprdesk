//! Vues de HyprPerf : en-tête (onglets, santé), puis l'onglet choisi.

pub mod courbe;
mod groupes;
mod perf;
mod procs;
mod regles;
pub mod style;

use hyprdesk_perfmon::psi::Sante;
use iced::widget::{Space, button, column, container, row, text};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, Message, Onglet};
use crate::langue::t;

pub fn vue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let onglets = row(Onglet::TOUS.iter().map(|&o| {
        button(text(o.titre()).size(14))
            .padding([6, 14])
            .style(d.element(app.onglet == o))
            .on_press(Message::Onglet(o))
            .into()
    }))
    .spacing(4);
    let sante = app.releve.as_ref().map(|r| r.pression.sante());
    let pastille: Element<'_, Message> = match sante {
        Some(s) => {
            let (c, l) = match s {
                Sante::Fluide => (d.succes, t("Fluide")),
                Sante::SousTension => (d.alerte, t("Sous tension")),
                Sante::Sature => (d.danger, t("Saturé")),
            };
            container(text(l).size(13))
                .padding([4, 12])
                .style(d.pastille(c))
                .into()
        }
        None => Space::new().into(),
    };
    let message: Element<'_, Message> = match &app.message {
        Some((ok, m)) => container(text(m.clone()).size(13))
            .padding([4, 12])
            .style(d.pastille(if *ok { d.succes } else { d.danger }))
            .into(),
        None => Space::new().into(),
    };
    let entete = row![onglets, Space::new().width(Fill), message, pastille]
        .spacing(10)
        .align_y(Alignment::Center);
    let corps = match app.onglet {
        Onglet::Performances => perf::vue(app),
        Onglet::Processus => procs::vue(app),
        Onglet::Groupes => groupes::vue(app),
        Onglet::Regles => regles::vue(app),
    };
    container(column![entete, corps].spacing(12))
        .padding(14)
        .width(Fill)
        .height(Fill)
        .style({
            let f = d.fond;
            move |_| container::Style {
                background: Some(f.into()),
                ..Default::default()
            }
        })
        .into()
}

/// Libellé discret au-dessus d'une valeur.
pub fn mesure<'a>(app: &App, libelle: &'a str, valeur: String) -> Element<'a, Message> {
    column![
        text(libelle).size(12).color(app.design.discret),
        text(valeur).size(16),
    ]
    .spacing(2)
    .width(Length::Shrink)
    .into()
}
