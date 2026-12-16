//! Onglet Processus : le gestionnaire de tâches.

use hyprdesk_perfmon::applications::{self, Application, Fenetre};
use hyprdesk_perfmon::cgroup::desechapper;
use hyprdesk_perfmon::format::{debit, duree, octets};
use hyprdesk_perfmon::processus::{Proc, Signal};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, Message, Tri, VueProcs};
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
    let vues = row([
        (VueProcs::Applications, "Applications"),
        (VueProcs::Liste, "Liste"),
        (VueProcs::Arbre, "Arbre"),
    ]
    .into_iter()
    .map(|(v, l)| {
        button(text(t(l)).size(13))
            .padding([5, 12])
            .style(d.element(app.vue_procs == v))
            .on_press(Message::VueProcs(v))
            .into()
    }))
    .spacing(2);
    let outils = row![
        vues,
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
        // Vue Applications : la colonne PID compte les processus.
        let nom = if tri == Tri::Pid && app.vue_procs == VueProcs::Applications {
            "Proc."
        } else {
            nom
        };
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

    let liste: Element<'_, Message> = match app.vue_procs {
        VueProcs::Liste => column(app.procs_visibles().take(LIGNES).map(|p| ligne(app, p, 0)))
            .spacing(1)
            .into(),
        VueProcs::Arbre => {
            let procs: Vec<&Proc> = app.procs_visibles().collect();
            let vus: Vec<Proc> = procs.iter().map(|p| (*p).clone()).collect();
            column(
                applications::arbre(&vus)
                    .into_iter()
                    .take(LIGNES)
                    .map(|(prof, i)| ligne(app, procs[i], prof)),
            )
            .spacing(1)
            .into()
        }
        VueProcs::Applications => vue_applications(app),
    };

    let mut corps = column![
        outils,
        container(column![entete, scrollable(liste).height(Fill)].spacing(4))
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

/// Fenêtre d'un processus ou de son plus proche ancêtre qui en a une.
fn fenetre_de(app: &App, pid: i32) -> Option<&Fenetre> {
    let mut p = pid;
    for _ in 0..64 {
        if let Some(f) = app.fenetres.iter().find(|f| f.pid == p) {
            return Some(f);
        }
        p = app.procs.iter().find(|x| x.pid == p)?.ppid;
    }
    None
}

/// Applications à fenêtres, puis arrière-plan par unité (MLG-527).
fn vue_applications(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let procs: Vec<Proc> = app
        .procs
        .iter()
        .filter(|p| app.tous || p.own)
        .cloned()
        .collect();
    let (apps, fond) = applications::regrouper(&procs, &app.fenetres);
    let f = app.filtre.to_lowercase();
    let garde = |a: &Application| {
        f.is_empty()
            || a.nom.to_lowercase().contains(&f)
            || a.fenetres
                .iter()
                .any(|w| w.titre.to_lowercase().contains(&f))
            || a.pids.iter().any(|pid| {
                procs
                    .iter()
                    .find(|p| p.pid == *pid)
                    .is_some_and(|p| p.name.to_lowercase().contains(&f))
            })
    };
    let titre =
        |s: &'static str, n: usize| text(format!("{} ({n})", t(s))).size(13).color(d.discret);
    // Tri de l'en-tête : mémoire et disque ; sinon processeur.
    let cle = |a: &&Application| match app.tri {
        Tri::Memoire => a.mem as f64,
        Tri::Disque => a.io,
        _ => a.cpu as f64,
    };
    let trier = |v: &mut Vec<&Application>| {
        v.sort_by(|a, b| cle(b).total_cmp(&cle(a)));
        if !app.descendant {
            v.reverse();
        }
    };
    let mut apps: Vec<&Application> = apps.iter().filter(|a| garde(a)).collect();
    let mut fond: Vec<&Application> = fond.iter().filter(|a| garde(a)).collect();
    trier(&mut apps);
    trier(&mut fond);
    let mut c = column![titre("Applications", apps.len())].spacing(1);
    for a in apps {
        c = c.push(ligne_app(app, a));
    }
    c = c
        .push(Space::new().height(8))
        .push(titre("Processus d'arrière-plan", fond.len()));
    for a in fond.into_iter().take(LIGNES) {
        c = c.push(ligne_app(app, a));
    }
    c.into()
}

/// Texte coupé à `n` caractères, terminé par « … ».
fn court(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n.saturating_sub(1)).collect::<String>() + "…"
    }
}

fn ligne_app<'a>(app: &'a App, a: &Application) -> Element<'a, Message> {
    let d = &app.design;
    let f = fr();
    let mut nom = court(&a.nom, 44);
    if a.fenetres.len() > 1 {
        nom.push_str(&format!(" · {} {}", a.fenetres.len(), t("fenêtres")));
    } else if let Some(w) = a.fenetres.first().filter(|w| !w.titre.is_empty()) {
        nom.push_str(" — ");
        nom.push_str(&court(&w.titre, 36));
    }
    let choisi = app.pid.is_some_and(|p| a.pids.contains(&p));
    let cpu = text(format!("{:.1}", a.cpu))
        .size(13)
        .color(if a.cpu >= 50.0 {
            d.niveau(a.cpu.min(100.0))
        } else {
            d.encre
        })
        .width(Length::FillPortion(1));
    let mut r = row![
        cellule(nom, 5),
        cellule(a.pids.len().to_string(), 1),
        cellule(String::new(), 2),
        cpu,
        cellule(octets(a.mem, f), 2),
        cellule(
            if a.io > 0.0 {
                debit(a.io, f)
            } else {
                String::new()
            },
            2
        ),
        cellule(String::new(), 1),
        cellule(String::new(), 1),
        text(court(&desechapper(&a.unite), 30))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(3)),
    ]
    .spacing(0)
    .align_y(Alignment::Center);
    if choisi {
        let protegee = app
            .procs
            .iter()
            .any(|p| a.pids.contains(&p.pid) && hyprdesk_perfmon::coupables::protege(p));
        r = r.push(
            row![
                a.fenetres.first().map(|w| {
                    button(text(t("Aller à la fenêtre")).size(12))
                        .padding([3, 8])
                        .style(iced::widget::button::primary)
                        .on_press(Message::AllerFenetre(w.adresse.clone()))
                }),
                // Hyprland ou le bureau dedans (`session-2.scope`) : tout
                // terminer fermerait la session.
                button(text(t("Terminer l'application")).size(12))
                    .padding([3, 8])
                    .style(iced::widget::button::secondary)
                    .on_press_maybe((!protegee).then(|| Message::TerminerApp(a.pids.clone()))),
            ]
            .spacing(6),
        );
    }
    button(r)
        .padding([3, 6])
        .width(Fill)
        .style(d.element(choisi))
        .on_press(Message::ChoisirPid(a.racine()))
        .into()
}

fn cellule<'a>(s: String, part: u16) -> Element<'a, Message> {
    text(s).size(13).width(Length::FillPortion(part)).into()
}

fn ligne<'a>(app: &'a App, p: &'a Proc, profondeur: usize) -> Element<'a, Message> {
    let d = &app.design;
    let f = fr();
    let retrait = if profondeur > 0 {
        format!("{}└ ", "  ".repeat(profondeur.min(12) - 1))
    } else {
        String::new()
    };
    let nom = if p.stopped() {
        format!("{retrait}{} ⏸", p.name)
    } else {
        format!("{retrait}{}", p.name)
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
            text(court(&desechapper(p.unit()), 30))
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
            detail(app, p),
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
                fenetre_de(app, p.pid).map(|w| {
                    button(text(t("Aller à la fenêtre")).size(13))
                        .padding([6, 12])
                        .style(iced::widget::button::secondary)
                        .on_press(Message::AllerFenetre(w.adresse.clone()))
                }),
                hyprdesk_perfmon::cgroup::groupes_disponibles()
                    .then(|| bouton("Voir le groupe", Message::VoirGroupe(p.cgroup.clone()))),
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

/// Exécutable, dossier, âge, fichiers ouverts ; environnement à la demande.
fn detail<'a>(app: &'a App, p: &'a Proc) -> Element<'a, Message> {
    let d = &app.design;
    let Some((_, x)) = app.detail.as_ref().filter(|(pid, _)| *pid == p.pid) else {
        return Space::new().into();
    };
    let mut infos = Vec::new();
    if !x.exe.is_empty() {
        infos.push(format!("{} {}", t("Exécutable"), x.exe));
    }
    if !x.dossier.is_empty() {
        infos.push(format!("{} {}", t("Dossier"), x.dossier));
    }
    infos.push(format!("{} {}", t("Lancé depuis"), duree(x.age, fr())));
    if let Some(n) = x.fichiers {
        infos.push(format!("{n} {}", t("fichiers ouverts")));
    }
    let mut c = column![
        row![
            text(infos.join("  ·  ")).size(12).color(d.discret),
            Space::new().width(Fill),
            checkbox(app.environnement.is_some())
                .label(t("Environnement"))
                .text_size(12)
                .on_toggle_maybe(p.own.then_some(Message::Environnement)),
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(4);
    if let Some(env) = &app.environnement {
        c = c.push(
            container(scrollable(
                text(env.join("\n")).size(11).font(iced::Font::MONOSPACE),
            ))
            .max_height(140)
            .width(Fill),
        );
    }
    c.into()
}
