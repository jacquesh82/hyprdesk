//! Vues de HyprPerf : en-tête (onglets, santé), puis l'onglet choisi.

mod coupables;
pub mod courbe;
mod groupes;
mod perf;
mod procs;
mod regles;
pub mod style;

use hyprdesk_perfmon::cgroup::{self, Moteur};
use hyprdesk_perfmon::natif::{self, Manque};
use hyprdesk_perfmon::psi::Sante;
use iced::widget::{
    Space, button, center, column, container, mouse_area, opaque, row, stack, text,
};
use iced::{Alignment, Color, Element, Fill, Length, mouse};

use crate::app::{App, Message, Onglet};
use crate::langue::t;

/// Onglets sans objet tant que la session n'a pas de groupes.
fn sans_groupes(o: Onglet) -> bool {
    matches!(o, Onglet::Groupes | Onglet::Regles) && !cgroup::groupes_disponibles()
}

/// Pourquoi les groupes manquent, et le bouton qui les active s'il suffit.
fn activation(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let manque = match cgroup::moteur() {
        Moteur::Natif => natif::manque(),
        Moteur::Systemd => None,
    };
    let raison = match manque {
        Some(Manque::Activation) => {
            "Toute la session vit dans un seul groupe, qui appartient à root. Une fois activés, vos applications ont chacune le leur : il se plafonne, se gèle ou s'arrête d'un bloc."
        }
        Some(Manque::CgroupV2) => {
            "Le noyau doit monter les cgroups v2 sur /sys/fs/cgroup. Avec OpenRC : rc_cgroup_mode=\"unified\" dans /etc/rc.conf, puis redémarrer."
        }
        Some(Manque::Session) => {
            "HyprPerf ne tourne dans aucune session d'elogind : installer et démarrer elogind, puis rouvrir la session."
        }
        Some(Manque::Helper) => {
            "hyprdesk-helper manque : c'est lui qui donne à la session ses propres groupes. Il vient avec le paquet hyprdesk."
        }
        None => "Le gestionnaire systemd de la session (user@.service) ne répond pas.",
    };
    let bouton = (manque == Some(Manque::Activation)).then(|| {
        button(text(t("Activer les groupes")).size(13))
            .padding([6, 14])
            .style(iced::widget::button::primary)
            .on_press(Message::ActiverGroupes)
    });
    center(
        column![
            text(t("Groupes et règles inactifs")).size(18),
            text(t(raison))
                .size(13)
                .color(d.discret)
                .align_x(Alignment::Center)
                .width(Length::Fixed(520.0)),
            bouton,
        ]
        .spacing(12)
        .align_x(Alignment::Center),
    )
    .into()
}

pub fn vue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let onglets = row(Onglet::TOUS.iter().map(|&o| {
        // Grisé, mais ouvrable : l'onglet dit pourquoi.
        let titre = text(o.titre()).size(14);
        button(if sans_groupes(o) {
            titre.color(d.discret)
        } else {
            titre
        })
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
            // Sous tension, la flèche dit qu'un clic montre qui en est la
            // cause (MLG-589).
            let l = if s == Sante::Fluide {
                l.to_string()
            } else {
                format!("{l}  ›")
            };
            mouse_area(
                container(text(l).size(13))
                    .padding([4, 12])
                    .style(d.pastille(c)),
            )
            .interaction(mouse::Interaction::Pointer)
            .on_press(Message::OuvrirCoupables)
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
        o if sans_groupes(o) => activation(app),
        Onglet::Performances => perf::vue(app),
        Onglet::Processus => procs::vue(app),
        Onglet::Groupes => groupes::vue(app),
        Onglet::Regles => regles::vue(app),
    };
    let fenetre = container(column![entete, corps].spacing(12))
        .padding(14)
        .width(Fill)
        .height(Fill)
        .style({
            let f = d.fond;
            move |_| container::Style {
                background: Some(f.into()),
                ..Default::default()
            }
        });
    let Some(r) = app.coupables else {
        return fenetre.into();
    };
    // Panneau par-dessus, sur un voile : un clic hors du panneau le ferme.
    let voile =
        mouse_area(
            container(Space::new())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.45).into()),
                    ..Default::default()
                }),
        )
        .on_press(Message::Coupables(None));
    stack![
        fenetre,
        opaque(voile),
        center(opaque(
            mouse_area(coupables::panneau(app, r))
                .on_enter(Message::SurvolCoupables(true))
                .on_exit(Message::SurvolCoupables(false))
        ))
        .padding(40),
    ]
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
