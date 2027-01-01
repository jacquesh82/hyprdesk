//! Onglet Performances : capteurs à gauche, détail du capteur choisi à droite.

use hyprdesk_perfmon::format::{debit, duree, octets};
use hyprdesk_perfmon::historique::Anneau;
use hyprdesk_perfmon::psi::Sante;
use iced::widget::{Space, button, canvas, column, container, mouse_area, row, scrollable, text};
use iced::{Alignment, Color, Element, Fill, Length, mouse};

use super::courbe::Courbe;
use super::mesure;
use crate::app::{App, Capteur, Message};
use crate::langue::{fr, t};

pub fn vue(app: &App) -> Element<'_, Message> {
    let Some(r) = &app.releve else {
        return Space::new().into();
    };
    let d = &app.design;
    let h = &app.hist;
    let mut liste: Vec<(Capteur, String, String, &Anneau, Color)> = vec![
        (
            Capteur::Cpu,
            t("Processeur").into(),
            format!("{:.0} %", r.cpu.total),
            &h.cpu,
            d.accent,
        ),
        (
            Capteur::Memoire,
            t("Mémoire").into(),
            format!(
                "{} / {}",
                octets(r.memoire.utilisee(), fr()),
                octets(r.memoire.totale, fr())
            ),
            &h.memoire,
            d.succes,
        ),
    ];
    for disque in &r.disques {
        if let Some((l, _)) = h.disques.get(&disque.nom) {
            liste.push((
                Capteur::Disque(disque.nom.clone()),
                format!("{} {}", t("Disque"), disque.nom),
                format!("{:.0} %", disque.occupation),
                l,
                d.alerte,
            ));
        }
    }
    for i in &r.interfaces {
        if let Some((rx, _)) = h.reseau.get(&i.nom) {
            liste.push((
                Capteur::Reseau(i.nom.clone()),
                format!("{} {}", t("Réseau"), i.nom),
                debit(i.recu + i.envoye, fr()),
                rx,
                d.danger,
            ));
        }
    }
    if let Some(g) = r.gpu {
        liste.push((
            Capteur::Gpu,
            t("Carte graphique").into(),
            format!("{:.0} %", g.charge),
            &h.gpu,
            d.accent,
        ));
    }
    let gauche = column(liste.into_iter().map(|(c, nom, valeur, a, couleur)| {
        let choisi = app.capteur == c;
        let mini = canvas(Courbe {
            series: vec![(a, couleur)],
            echelle: matches!(c, Capteur::Cpu | Capteur::Memoire | Capteur::Gpu).then_some(100.0),
            grille: Color::TRANSPARENT,
        })
        .width(64)
        .height(36);
        button(
            row![
                mini,
                column![text(nom).size(14), text(valeur).size(12).color(d.discret)].spacing(2)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .padding(8)
        .style(d.element(choisi))
        .on_press(Message::Capteur(c))
        .into()
    }))
    .spacing(4)
    .width(260);

    let detail = match &app.capteur {
        Capteur::Cpu => cpu(app),
        Capteur::Memoire => memoire(app),
        Capteur::Disque(n) => disque(app, n),
        Capteur::Reseau(n) => reseau(app, n),
        Capteur::Gpu => gpu(app),
    };
    row![
        scrollable(gauche).height(Fill),
        container(scrollable(detail).height(Fill).spacing(10))
            .padding(16)
            .width(Fill)
            .height(Fill)
            .style(d.carte())
    ]
    .spacing(12)
    .into()
}

fn grande<'a>(app: &'a App, a: &'a Anneau, c: Color, echelle: Option<f32>) -> Element<'a, Message> {
    canvas(Courbe {
        series: vec![(a, c)],
        echelle,
        grille: app.design.trait_,
    })
    .width(Fill)
    .height(220)
    .into()
}

fn titre<'a>(app: &App, t: &'a str, sous: String) -> Element<'a, Message> {
    row![
        text(t).size(24),
        Space::new().width(Fill),
        text(sous).size(13).color(app.design.discret)
    ]
    .align_y(Alignment::Center)
    .into()
}

fn grille_mesures(items: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    let mut lignes = column![].spacing(12);
    let mut it = items.into_iter().peekable();
    while it.peek().is_some() {
        let r: Vec<_> = it
            .by_ref()
            .take(4)
            .map(|e| container(e).width(Length::FillPortion(1)).into())
            .collect();
        lignes = lignes.push(row(r).spacing(16));
    }
    lignes.into()
}

fn pression(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let h = &app.hist;
    let r = app.releve.as_ref();
    let v = |i: usize| {
        r.and_then(|r| [r.pression.cpu, r.pression.memoire, r.pression.io][i])
            .map_or("—".into(), |p| format!("{:.1} %", p.some))
    };
    // Sous tension, le bouton prend l'accent (MLG-589).
    let tendu = r.is_some_and(|r| r.pression.sante() != Sante::Fluide);
    column![
        row![
            text(t("Pression")).size(16),
            Space::new().width(Fill),
            button(text(t("Qui met la pression ?")).size(12))
                .padding([4, 10])
                .style(if tendu {
                    button::primary
                } else {
                    button::secondary
                })
                .on_press(Message::OuvrirCoupables),
        ]
        .align_y(Alignment::Center),
        mouse_area(
            canvas(Courbe {
                series: vec![
                    (&h.psi[0], d.accent),
                    (&h.psi[1], d.succes),
                    (&h.psi[2], d.alerte)
                ],
                echelle: Some(25.0),
                grille: d.trait_,
            })
            .width(Fill)
            .height(80)
        )
        .interaction(mouse::Interaction::Pointer)
        .on_press(Message::OuvrirCoupables),
        grille_mesures(vec![
            mesure(app, t("Attente processeur"), v(0)),
            mesure(app, t("Attente mémoire"), v(1)),
            mesure(app, t("Attente disque"), v(2)),
        ]),
    ]
    .spacing(8)
    .into()
}

fn cpu(app: &App) -> Element<'_, Message> {
    let r = app.releve.as_ref().expect("relevé");
    let d = &app.design;
    let coeurs = r.cpu.coeurs.len();
    let par_ligne = if coeurs > 16 { 8 } else { 4 };
    let mut grille = column![].spacing(6);
    for (i, bloc) in app.hist.coeurs.chunks(par_ligne).enumerate() {
        grille = grille.push(
            row(bloc.iter().enumerate().map(|(j, a)| {
                let n = i * par_ligne + j;
                column![
                    text(format!("{n}")).size(10).color(d.discret),
                    canvas(Courbe {
                        series: vec![(a, d.niveau(a.derniere().unwrap_or(0.0)))],
                        echelle: Some(100.0),
                        grille: d.trait_,
                    })
                    .width(Fill)
                    .height(42)
                ]
                .width(Length::FillPortion(1))
                .into()
            }))
            .spacing(6),
        );
    }
    let (c1, c5, c15) = r.charge;
    column![
        titre(app, t("Processeur"), r.cpu.modele.clone()),
        grande(app, &app.hist.cpu, d.accent, Some(100.0)),
        grille_mesures(vec![
            mesure(app, t("Utilisation"), format!("{:.0} %", r.cpu.total)),
            mesure(
                app,
                t("Fréquence"),
                r.cpu
                    .frequence
                    .map_or("—".into(), |f| format!("{:.2} GHz", f / 1000.0))
            ),
            mesure(app, t("Charge"), format!("{c1:.2} {c5:.2} {c15:.2}")),
            mesure(app, t("Cœurs"), coeurs.to_string()),
            mesure(
                app,
                t("Température"),
                r.temperature_cpu
                    .map_or("—".into(), |c| format!("{c:.0} °C"))
            ),
            mesure(app, t("Tâches"), r.processus.to_string()),
            mesure(app, t("Allumé depuis"), duree(r.allume, fr())),
        ]),
        grille,
        pression(app),
        jour(app, true),
    ]
    .spacing(16)
    .into()
}

/// Les dernières 24 h (MLG-529) : courbe d'une mesure par minute ; sous le
/// processeur, les groupes qui ont le plus consommé.
fn jour(app: &App, processeur: bool) -> Element<'_, Message> {
    let d = &app.design;
    let Some(j) = app.jour.as_ref().filter(|j| j.minutes >= 2) else {
        return column![
            text(t("Dernières 24 h")).size(16),
            text(t(
                "L'historique se remplit : un relevé par minute, tenu par hyprdesk (Règles → Garder 24 h d'historique)."
            ))
            .size(12)
            .color(d.discret),
        ]
        .spacing(6)
        .into();
    };
    let heures = j.minutes as f32 / 60.0;
    let mut c = column![
        row![
            text(t("Dernières 24 h")).size(16),
            Space::new().width(Fill),
            text(if heures >= 1.0 {
                format!("{heures:.0} h {}", t("relevées"))
            } else {
                format!("{} min {}", j.minutes, t("relevées"))
            })
            .size(12)
            .color(d.discret),
        ]
        .align_y(Alignment::Center),
        canvas(Courbe {
            series: vec![(
                if processeur { &j.cpu } else { &j.memoire },
                if processeur { d.accent } else { d.succes },
            )],
            echelle: Some(100.0),
            grille: d.trait_,
        })
        .width(Fill)
        .height(120),
    ]
    .spacing(8);
    if processeur && !j.gourmands.is_empty() {
        c = c.push(text(t("Les plus gourmands")).size(13).color(d.discret));
        for (nom, cpu, mem) in &j.gourmands {
            c = c.push(
                row![
                    text(hyprdesk_perfmon::cgroup::desechapper(nom))
                        .size(13)
                        .width(Length::FillPortion(4)),
                    text(format!("{:.2} {}", cpu / 100.0, t("cœur(s) en moyenne")))
                        .size(12)
                        .width(Length::FillPortion(2)),
                    text(format!("{} {}", t("jusqu'à"), octets(*mem, fr())))
                        .size(12)
                        .color(d.discret)
                        .width(Length::FillPortion(2)),
                ]
                .spacing(8),
            );
        }
    }
    c.into()
}

fn memoire(app: &App) -> Element<'_, Message> {
    let r = app.releve.as_ref().expect("relevé");
    let d = &app.design;
    let m = r.memoire;
    let f = fr();
    let mut items = vec![
        mesure(app, t("Utilisée"), octets(m.utilisee(), f)),
        mesure(app, t("Disponible"), octets(m.disponible, f)),
        mesure(app, t("Cache"), octets(m.cache, f)),
        mesure(
            app,
            t("Échange"),
            format!(
                "{} / {}",
                octets(m.swap_utilise(), f),
                octets(m.swap_total, f)
            ),
        ),
    ];
    if m.zswap > 0 {
        items.push(mesure(app, t("Compressée (zswap)"), octets(m.zswap, f)));
    }
    let volumes = column(r.montages.iter().map(|v| {
        let pris = v.total.saturating_sub(v.libre);
        let pct = pris as f32 / v.total.max(1) as f32 * 100.0;
        row![
            text(v.point.clone()).size(13).width(Length::FillPortion(2)),
            iced::widget::progress_bar(0.0..=100.0, pct)
                .length(Length::FillPortion(3))
                .girth(8),
            text(format!(
                "{} {} / {}",
                octets(v.libre, f),
                t("libre"),
                octets(v.total, f)
            ))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(2)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(6);
    column![
        titre(app, t("Mémoire"), octets(m.totale, f)),
        grande(app, &app.hist.memoire, d.succes, Some(100.0)),
        grille_mesures(items),
        text(t("Échange")).size(16),
        canvas(Courbe {
            series: vec![(&app.hist.swap, d.alerte)],
            echelle: Some(100.0),
            grille: d.trait_,
        })
        .width(Fill)
        .height(60),
        text(t("Volumes")).size(16),
        volumes,
        pression(app),
        jour(app, false),
    ]
    .spacing(16)
    .into()
}

fn disque<'a>(app: &'a App, nom: &str) -> Element<'a, Message> {
    let r = app.releve.as_ref().expect("relevé");
    let d = &app.design;
    let Some(x) = r.disques.iter().find(|x| x.nom == nom) else {
        return Space::new().into();
    };
    let Some((l, e)) = app.hist.disques.get(nom) else {
        return Space::new().into();
    };
    column![
        titre(app, t("Disque"), nom.to_string()),
        canvas(Courbe {
            series: vec![(l, d.accent), (e, d.alerte)],
            echelle: None,
            grille: d.trait_,
        })
        .width(Fill)
        .height(220),
        grille_mesures(vec![
            mesure(app, t("Lecture"), debit(x.lecture, fr())),
            mesure(app, t("Écriture"), debit(x.ecriture, fr())),
            mesure(app, t("Activité"), format!("{:.0} %", x.occupation)),
        ]),
        pression(app),
    ]
    .spacing(16)
    .into()
}

fn reseau<'a>(app: &'a App, nom: &str) -> Element<'a, Message> {
    let r = app.releve.as_ref().expect("relevé");
    let d = &app.design;
    let Some(x) = r.interfaces.iter().find(|x| x.nom == nom) else {
        return Space::new().into();
    };
    let Some((rx, tx)) = app.hist.reseau.get(nom) else {
        return Space::new().into();
    };
    column![
        titre(app, t("Réseau"), nom.to_string()),
        canvas(Courbe {
            series: vec![(rx, d.accent), (tx, d.danger)],
            echelle: None,
            grille: d.trait_,
        })
        .width(Fill)
        .height(220),
        grille_mesures(vec![
            mesure(app, t("Reçu"), debit(x.recu, fr())),
            mesure(app, t("Envoyé"), debit(x.envoye, fr())),
        ]),
    ]
    .spacing(16)
    .into()
}

fn gpu(app: &App) -> Element<'_, Message> {
    let r = app.releve.as_ref().expect("relevé");
    let d = &app.design;
    let Some(g) = r.gpu else {
        return Space::new().into();
    };
    column![
        titre(app, t("Carte graphique"), String::new()),
        grande(app, &app.hist.gpu, d.accent, Some(100.0)),
        grille_mesures(vec![
            mesure(app, t("Utilisation"), format!("{:.0} %", g.charge)),
            mesure(
                app,
                t("Mémoire vidéo"),
                format!(
                    "{:.1} / {:.1} GiB",
                    g.vram_utilisee / 1024.0,
                    g.vram_totale / 1024.0
                )
            ),
            mesure(
                app,
                t("Température"),
                g.temperature.map_or("—".into(), |c| format!("{c:.0} °C"))
            ),
        ]),
        text(t("Mémoire vidéo")).size(16),
        canvas(Courbe {
            series: vec![(&app.hist.vram, d.succes)],
            echelle: Some(100.0),
            grille: d.trait_,
        })
        .width(Fill)
        .height(80),
    ]
    .spacing(16)
    .into()
}
