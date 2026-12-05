//! Onglet Processus : le gestionnaire de tâches.

use hyprdesk_perfmon::cgroup::desechapper;
use hyprdesk_perfmon::format::{debit, octets};
use hyprdesk_perfmon::processus::{Proc, Signal};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, Message, Tri};
use crate::langue::{fr, t};

/// Lignes montrées au plus (la liste se filtre au-delà).
const LIGNES: usize = 400;

const COLONNES: [(Tri, &str, u16); 8] = [
    (Tri::Nom, "Nom", 5),
    (Tri::Pid, "PID", 1),
    (Tri::Utilisateur, "Utilisateur", 2),
    (Tri::Cpu, "CPU", 1),
    (Tri::Memoire, "Mémoire", 2),
    (Tri::Disque, "Disque", 2),
    (Tri::Gpu, "GPU", 1),
    (Tri::Priorite, "Priorité", 1),
];

pub fn vue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let outils = row![
        text_input(t("Rechercher un processus"), &app.filtre)
            .on_input(Message::Filtre)
            .padding(8)
            .width(320),
        checkbox(app.tous)
            .label(t("Tous les utilisateurs"))
            .on_toggle(Message::Tous),
        Space::new().width(Fill),
        text(format!(
            "{} {}",
            app.procs_visibles().count(),
            t("Processus").to_lowercase()
        ))
        .size(13)
        .color(d.discret),
    ]
    .spacing(14)
    .align_y(Alignment::Center);

    let entete = row(COLONNES.iter().map(|&(tri, nom, part)| {
        let fleche = if app.tri == tri {
            if app.descendant { " ↓" } else { " ↑" }
        } else {
            ""
        };
        button(
            text(format!("{}{fleche}", t(nom)))
                .size(12)
                .color(d.discret),
        )
        .padding([4, 6])
        .width(Length::FillPortion(part))
        .style(d.element(false))
        .on_press(Message::Tri(tri))
        .into()
    }))
    .push(
        text(t("Groupe"))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(3)),
    );

    let lignes = column(app.procs_visibles().take(LIGNES).map(|p| ligne(app, p))).spacing(1);

    let mut corps = column![
        outils,
        container(column![entete, scrollable(lignes).height(Fill)].spacing(4))
            .padding(8)
            .height(Fill)
            .style(d.carte()),
    ]
    .spacing(10);
    if let Some(p) = app
        .pid
        .and_then(|pid| app.procs.iter().find(|p| p.pid == pid))
    {
        corps = corps.push(actions(app, p));
    }
    corps.into()
}

fn cellule<'a>(s: String, part: u16) -> Element<'a, Message> {
    text(s).size(13).width(Length::FillPortion(part)).into()
}

fn ligne<'a>(app: &'a App, p: &'a Proc) -> Element<'a, Message> {
    let d = &app.design;
    let f = fr();
    let nom = if p.stopped() {
        format!("{} ⏸", p.name)
    } else {
        p.name.clone()
    };
    let gpu = match (p.gpu, p.vram) {
        (Some(g), _) => format!("{g:.0} %"),
        (None, Some(v)) => format!("{v} Mio"),
        _ => String::new(),
    };
    let cpu = text(format!("{:.1}", p.cpu))
        .size(13)
        .color(if p.cpu >= 50.0 {
            d.niveau(p.cpu.min(100.0))
        } else {
            d.encre
        })
        .width(Length::FillPortion(1));
    button(
        row![
            cellule(nom, 5),
            cellule(p.pid.to_string(), 1),
            cellule(p.user.clone(), 2),
            cpu,
            cellule(octets(p.mem, f), 2),
            cellule(
                if p.io > 0.0 {
                    debit(p.io, f)
                } else {
                    String::new()
                },
                2
            ),
            cellule(gpu, 1),
            cellule(p.nice.to_string(), 1),
            text(desechapper(p.unit()))
                .size(12)
                .color(d.discret)
                .width(Length::FillPortion(3)),
        ]
        .spacing(0)
        .align_y(Alignment::Center),
    )
    .padding([3, 6])
    .width(Fill)
    .style(d.element(app.pid == Some(p.pid)))
    .on_press(Message::ChoisirPid(p.pid))
    .into()
}

fn actions<'a>(app: &'a App, p: &'a Proc) -> Element<'a, Message> {
    let d = &app.design;
    let bouton = |l: &'static str, m: Message| {
        button(text(t(l)).size(13))
            .padding([6, 12])
            .style(iced::widget::button::secondary)
            .on_press(m)
    };
    let tuer = if app.kill == Some(p.pid) {
        row![
            button(text(t("Confirmer : tuer")).size(13))
                .padding([6, 12])
                .style(iced::widget::button::danger)
                .on_press(Message::Signal(p.pid, Signal::Kill)),
            bouton("Annuler", Message::AnnulerKill),
        ]
        .spacing(6)
    } else {
        row![bouton("Tuer", Message::DemanderKill(p.pid))]
    };
    let pause = if p.stopped() {
        bouton("Reprendre", Message::Signal(p.pid, Signal::Continue))
    } else {
        bouton("Suspendre", Message::Signal(p.pid, Signal::Stop))
    };
    let cmd = hyprdesk_perfmon::processus::cmdline(p.pid).unwrap_or_default();
    container(
        column![
            row![
                text(format!("{} · PID {}", p.name, p.pid)).size(15),
                Space::new().width(Fill),
                text(format!(
                    "{} {} · {} {}",
                    t("État"),
                    p.state,
                    t("Tâches"),
                    p.threads
                ))
                .size(12)
                .color(d.discret),
            ]
            .align_y(Alignment::Center),
            text(cmd).size(12).color(d.discret),
            row![
                button(text(t("Terminer")).size(13))
                    .padding([6, 12])
                    .style(iced::widget::button::primary)
                    .on_press(Message::Signal(p.pid, Signal::Terminate)),
                tuer,
                pause,
                bouton("Priorité −", Message::Nice(p.pid, p.nice + 5)),
                bouton("Priorité +", Message::Nice(p.pid, p.nice - 5)),
                Space::new().width(Fill),
                bouton("Voir le groupe", Message::VoirGroupe(p.cgroup.clone())),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(6),
    )
    .padding(12)
    .width(Fill)
    .style(d.carte())
    .into()
}
