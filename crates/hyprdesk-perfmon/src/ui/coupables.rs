//! « Qui met la pression ? » (MLG-589) : ouvert par la pastille de santé ou
//! la section Pression, les applications et processus qui pèsent sur la
//! ressource attendue, avec Terminer et Tuer.

use hyprdesk_perfmon::coupables::{self, Groupe};
use hyprdesk_perfmon::format::{debit, octets};
use hyprdesk_perfmon::processus::{Proc, Signal};
use hyprdesk_perfmon::psi::Ressource;
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, Message};
use crate::langue::{fr, t};

/// Lignes montées par section.
const APPLICATIONS: usize = 6;
const PROCESSUS: usize = 12;

fn nom(r: Ressource) -> &'static str {
    match r {
        Ressource::Memoire => t("Mémoire"),
        Ressource::Processeur => t("Processeur"),
        Ressource::Disque => t("Disque"),
    }
}

/// Valeur du poids, et son complément (part en échange).
fn valeur(r: Ressource, mem: u64, swap: u64, cpu: f32, io: f64) -> (String, Option<String>) {
    match r {
        Ressource::Memoire => (
            octets(mem + swap, fr()),
            (swap >= 1 << 20).then(|| format!("{} {}", t("dont en échange"), octets(swap, fr()))),
        ),
        Ressource::Processeur => (format!("{cpu:.0} %"), None),
        Ressource::Disque => (debit(io, fr()), None),
    }
}

fn petit<'a>(
    l: &'static str,
    m: Message,
    style: fn(&iced::Theme, button::Status) -> button::Style,
) -> Element<'a, Message> {
    button(text(t(l)).size(12))
        .padding([4, 10])
        .style(style)
        .on_press(m)
        .into()
}

fn court(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n.saturating_sub(1)).collect::<String>() + "…"
    }
}

pub fn panneau(app: &App, r: Ressource) -> Element<'_, Message> {
    let d = &app.design;
    let pression = app.releve.as_ref().map(|r| r.pression);
    let psi_de = |x: Ressource| {
        pression.and_then(|p| match x {
            Ressource::Memoire => p.memoire,
            Ressource::Processeur => p.cpu,
            Ressource::Disque => p.io,
        })
    };
    let entete = row![
        text(t("Qui met la pression ?")).size(20),
        Space::new().width(Fill),
        button(text("✕").size(14))
            .padding([4, 10])
            .style(button::text)
            .on_press(Message::Coupables(None)),
    ]
    .align_y(Alignment::Center);

    let resume = match psi_de(r) {
        Some(p) => {
            let mut s = format!(
                "{} {} : {:.1} % {}",
                t("Attente"),
                nom(r).to_lowercase(),
                p.some,
                t("du temps sur 10 s")
            );
            if let Some(f) = p.full.filter(|f| *f >= 0.1) {
                s.push_str(&format!(" ({} {f:.1} %)", t("tout bloqué")));
            }
            s
        }
        None => String::new(),
    };
    let choix = row(Ressource::TOUTES.map(|x| {
        let v = psi_de(x).map_or("—".into(), |p| format!("{:.1} %", p.some));
        button(text(format!("{} · {v}", nom(x))).size(13))
            .padding([5, 12])
            .style(d.element(x == r))
            .on_press(Message::Coupables(Some(x)))
            .into()
    }))
    .spacing(4);
    let critere = text(match r {
        Ressource::Memoire => t("Classés sur la mémoire vive et l'échange : ce que rend un arrêt."),
        Ressource::Processeur => t("Classés sur le processeur (% d'un cœur)."),
        Ressource::Disque => t("Classés sur les lectures et écritures disque."),
    })
    .size(12)
    .color(d.discret);

    let mut corps = column![].spacing(6);
    if app.procs.is_empty() {
        corps = corps.push(text(t("Relevé en cours…")).size(13).color(d.discret));
    } else {
        let groupes = coupables::classer(&app.groupes_pression, r, APPLICATIONS);
        if !groupes.is_empty() {
            corps = corps.push(text(t("Applications")).size(15));
            for g in groupes {
                corps = corps.push(ligne_groupe(app, g, r));
            }
            corps = corps.push(Space::new().height(8));
        }
        let procs = coupables::processus(&app.procs, r, PROCESSUS);
        if procs.is_empty() {
            corps = corps.push(
                text(t("Rien ne pèse sur cette ressource."))
                    .size(13)
                    .color(d.discret),
            );
        } else {
            corps = corps.push(text(t("Processus")).size(15));
            for p in procs {
                corps = corps.push(ligne_proc(app, p, r));
            }
        }
    }

    container(
        column![
            entete,
            text(resume).size(13),
            choix,
            critere,
            scrollable(corps).height(Length::Shrink).spacing(10),
        ]
        .spacing(10),
    )
    .padding(18)
    .max_width(820)
    .style(d.carte())
    .into()
}

fn ligne_groupe<'a>(app: &'a App, g: &'a Groupe, r: Ressource) -> Element<'a, Message> {
    let d = &app.design;
    let (v, plus) = valeur(r, g.memoire, g.swap, g.cpu, g.io);
    let attente = g
        .attente(r)
        .filter(|p| p.some >= 0.1)
        .map(|p| format!("{} {:.0} %", t("attend"), p.some))
        .unwrap_or_default();
    let geste: Element<'_, Message> = if g.terminable {
        petit(
            "Terminer",
            Message::TerminerGroupe {
                unite: g.unite().to_string(),
                reglable: g.reglable,
                pids: g.pids.clone(),
            },
            button::primary,
        )
    } else {
        // Session : Hyprland en est ; protégé : le bureau, HyprPerf ;
        // système : pas à la personne ; sinon un service, à terminer
        // processus par processus.
        text(t(if g.session() {
            "tient la session"
        } else if g.protege {
            "protégé"
        } else if g.pids.len() < g.processus {
            "système"
        } else {
            "par processus"
        }))
        .size(12)
        .color(d.discret)
        .into()
    };
    row![
        column![
            text(court(&g.nom(), 40)).size(13),
            text(format!("{} {}", g.processus, t("proc.")))
                .size(11)
                .color(d.discret),
        ]
        .width(Length::FillPortion(5)),
        column![
            text(v).size(13),
            text(plus.unwrap_or_default()).size(11).color(d.discret)
        ]
        .width(Length::FillPortion(3)),
        text(attente)
            .size(12)
            .color(d.alerte)
            .width(Length::FillPortion(2)),
        container(geste)
            .width(Length::FillPortion(3))
            .align_x(iced::alignment::Horizontal::Right),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn ligne_proc<'a>(app: &'a App, p: &'a Proc, r: Ressource) -> Element<'a, Message> {
    let d = &app.design;
    let (v, plus) = valeur(r, p.mem, p.swap, p.cpu, p.io);
    let gestes: Element<'_, Message> = if !p.own {
        text(p.user.clone()).size(12).color(d.discret).into()
    } else if coupables::protege(p) {
        text(t("protégé")).size(12).color(d.discret).into()
    } else if app.kill == Some(p.pid) {
        row![
            petit(
                "Confirmer : tuer",
                Message::Signal(p.pid, Signal::Kill),
                button::danger
            ),
            petit("Annuler", Message::AnnulerKill, button::secondary),
        ]
        .spacing(4)
        .into()
    } else {
        row![
            petit(
                "Terminer",
                Message::Signal(p.pid, Signal::Terminate),
                button::primary
            ),
            petit("Tuer", Message::DemanderKill(p.pid), button::secondary),
        ]
        .spacing(4)
        .into()
    };
    let unite = court(&coupables::nom_unite(p.unit()), 40);
    row![
        column![
            text(format!("{} · PID {}", court(&p.name, 28), p.pid)).size(13),
            text(unite).size(11).color(d.discret),
        ]
        .width(Length::FillPortion(5)),
        column![
            text(v).size(13),
            text(plus.unwrap_or_default()).size(11).color(d.discret)
        ]
        .width(Length::FillPortion(3)),
        Space::new().width(Length::FillPortion(2)),
        container(gestes)
            .width(Length::FillPortion(3))
            .align_x(iced::alignment::Horizontal::Right),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}
