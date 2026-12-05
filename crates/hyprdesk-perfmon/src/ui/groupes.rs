//! Onglet Groupes (arbre des cgroups, plafonds, gel) et onglet Règles.

use hyprdesk_perfmon::cgroup::{self, Noeud, Prereglage};
use hyprdesk_perfmon::format::octets;
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, Champ, Lyra, Message};
use crate::langue::{fr, t};

pub fn vue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let entete = row![
        text(t("Nom"))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(6)),
        text("CPU")
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(1)),
        text(t("Mémoire"))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(2)),
        text(t("Tâches"))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(1)),
        text(t("Plafonds"))
            .size(12)
            .color(d.discret)
            .width(Length::FillPortion(3)),
    ]
    .padding([0, 6]);
    let arbre = column(app.noeuds.iter().map(|n| ligne(app, n))).spacing(1);
    let gauche = column![
        row![
            checkbox(app.systeme_entier)
                .label(t("Système entier"))
                .on_toggle(Message::SystemeEntier),
            Space::new().width(Fill),
            button(text(t("Proposer des groupes avec LYRA")).size(13))
                .padding([6, 12])
                .style(iced::widget::button::primary)
                .on_press_maybe(
                    (!matches!(app.lyra, Lyra::EnCours)).then_some(Message::DemanderLyra)
                ),
        ]
        .align_y(Alignment::Center),
        container(column![entete, scrollable(arbre).height(Fill)].spacing(4))
            .padding(8)
            .height(Fill)
            .style(d.carte()),
    ]
    .spacing(10)
    .width(Length::FillPortion(3));
    let panneau = if matches!(app.lyra, Lyra::Repos) {
        detail(app)
    } else {
        lyra(app)
    };
    let droite = container(scrollable(panneau))
        .padding(16)
        .width(Length::FillPortion(2))
        .height(Fill)
        .style(d.carte());
    row![gauche, droite].spacing(12).into()
}

/// Résumé des plafonds en place.
fn plafonds(n: &Noeud) -> String {
    let p = &n.plafonds;
    let mut v = Vec::new();
    if let Some(c) = p.cpu_max {
        v.push(format!("CPU ≤ {c:.1}"));
    }
    if let Some(w) = p.cpu_poids.filter(|w| *w != 100) {
        v.push(format!("{} {w}", t("Priorité").to_lowercase()));
    }
    if let Some(h) = p.mem_haute {
        v.push(format!("≈{}", octets(h, fr())));
    }
    if let Some(m) = p.mem_max {
        v.push(format!("≤{}", octets(m, fr())));
    }
    v.join(" · ")
}

fn ligne<'a>(app: &'a App, n: &'a Noeud) -> Element<'a, Message> {
    let d = &app.design;
    let retrait = "   ".repeat(n.profondeur);
    let mut nom = format!("{retrait}{}", n.nom());
    if n.gele {
        nom.push_str(&format!(" ❄ {}", t("gelé")));
    }
    let couleur = if n.reglable { d.encre } else { d.discret };
    button(
        row![
            text(nom)
                .size(13)
                .color(couleur)
                .width(Length::FillPortion(6)),
            text(format!("{:.1}", n.cpu))
                .size(13)
                .color(if n.cpu >= 100.0 { d.alerte } else { couleur })
                .width(Length::FillPortion(1)),
            text(octets(n.memoire, fr()))
                .size(13)
                .color(couleur)
                .width(Length::FillPortion(2)),
            text(n.taches.to_string())
                .size(13)
                .color(couleur)
                .width(Length::FillPortion(1)),
            text(plafonds(n))
                .size(12)
                .color(d.discret)
                .width(Length::FillPortion(3)),
        ]
        .align_y(Alignment::Center),
    )
    .padding([3, 6])
    .width(Fill)
    .style(d.element(app.groupe.as_ref() == Some(&n.chemin)))
    .on_press(Message::ChoisirGroupe(n.chemin.clone()))
    .into()
}

fn champ<'a>(
    app: &'a App,
    libelle: &'static str,
    c: Champ,
    valeur: &'a str,
) -> Element<'a, Message> {
    column![
        text(t(libelle)).size(12).color(app.design.discret),
        text_input(t("vide : sans plafond"), valeur)
            .on_input(move |v| Message::Champ(c, v))
            .on_submit(Message::Appliquer)
            .padding(6),
    ]
    .spacing(3)
    .into()
}

fn detail(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let Some(n) = app.groupe_choisi() else {
        return column![
            text(t("Choisissez un groupe dans l'arbre.")).color(d.discret),
            Space::new().height(24),
            nouveau(app),
        ]
        .into();
    };
    let f = fr();
    let pression = |p: Option<hyprdesk_perfmon::psi::Psi>| {
        p.map_or("—".into(), |p| format!("{:.1} %", p.some))
    };
    let mut col = column![
        text(n.nom()).size(20),
        text(n.chemin.clone()).size(11).color(d.discret),
        row![
            super::mesure(app, "CPU", format!("{:.1} %", n.cpu)),
            super::mesure(app, t("Mémoire"), octets(n.memoire, f)),
            super::mesure(app, t("Tâches"), n.taches.to_string()),
            super::mesure(app, t("Attente processeur"), pression(n.pression_cpu)),
            super::mesure(app, t("Attente mémoire"), pression(n.pression_memoire)),
        ]
        .spacing(18),
    ]
    .spacing(10);
    if !n.reglable {
        col = col.push(
            text(t(
                "Ce groupe appartient au gestionnaire système : il se lit, il ne se règle pas d'ici.",
            ))
            .size(13)
            .color(d.discret),
        );
        return col.push(Space::new().height(24)).push(nouveau(app)).into();
    }
    let e = &app.edition;
    let unite = n.unite().to_string();
    let gel = button(text(t(if n.gele { "Dégeler" } else { "Geler" })).size(13))
        .padding([6, 12])
        .style(iced::widget::button::secondary)
        .on_press(Message::Geler(unite.clone(), !n.gele));
    // Une slice regroupe : l'arrêter arrêterait tout ce qu'elle contient.
    let arreter = (n.genre() != "slice").then(|| {
        button(text(t("Arrêter")).size(13))
            .padding([6, 12])
            .style(iced::widget::button::danger)
            .on_press(Message::Arreter(unite.clone()))
    });
    col = col
        .push(text(t("Plafonds")).size(16))
        .push(
            row![
                container(champ(
                    app,
                    "Plafond processeur (cœurs)",
                    Champ::Quota,
                    &e.quota
                ))
                .width(Length::FillPortion(1)),
                container(champ(
                    app,
                    "Poids processeur (100 par défaut)",
                    Champ::Poids,
                    &e.poids
                ))
                .width(Length::FillPortion(1)),
            ]
            .spacing(10),
        )
        .push(
            row![
                container(champ(
                    app,
                    "Mémoire haute (freinage)",
                    Champ::Haute,
                    &e.haute
                ))
                .width(Length::FillPortion(1)),
                container(champ(app, "Mémoire max (plafond dur)", Champ::Max, &e.max))
                    .width(Length::FillPortion(1)),
            ]
            .spacing(10),
        )
        .push(
            row![
                container(champ(app, "Mémoire protégée", Champ::Basse, &e.basse))
                    .width(Length::FillPortion(1)),
                container(champ(app, "Tâches max", Champ::Taches, &e.taches))
                    .width(Length::FillPortion(1)),
            ]
            .spacing(10),
        )
        .push(
            row![
                if e.transitoire {
                    // Scope d'un programme : systemd range ses réglages sous
                    // /run, et elle disparaît avec lui.
                    Element::from(
                        text(t(
                            "Le temps de ce programme : une scope ne passe pas le redémarrage",
                        ))
                        .size(12)
                        .color(app.design.discret),
                    )
                } else {
                    checkbox(e.garder)
                        .label(t("Garder après redémarrage"))
                        .on_toggle(Message::Garder)
                        .into()
                },
                Space::new().width(Fill),
                button(text(t("Appliquer")).size(13))
                    .padding([6, 14])
                    .style(iced::widget::button::primary)
                    .on_press(Message::Appliquer),
            ]
            .align_y(Alignment::Center),
        )
        .push({
            let mut r = row![gel].spacing(8);
            if let Some(a) = arreter {
                r = r.push(a);
            }
            r
        });
    if n.genre() == "slice" {
        col = col.push(
            column![
                text(t("Lancer dedans :")).size(12).color(d.discret),
                text(format!(
                    "systemd-run --user --scope --slice={} -- <commande>",
                    n.unite()
                ))
                .size(12)
                .font(iced::Font::MONOSPACE),
            ]
            .spacing(4),
        );
    }
    col.push(Space::new().height(24)).push(nouveau(app)).into()
}

fn nom_prereglage(p: Prereglage) -> &'static str {
    match p {
        Prereglage::ArrierePlan => t("Arrière-plan"),
        Prereglage::Plafonne => t("Plafonné"),
        Prereglage::Interactif => t("Interactif"),
        Prereglage::Compilation => t("Compilation"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Choix(Prereglage);

impl std::fmt::Display for Choix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(nom_prereglage(self.0))
    }
}

/// Formulaire « Nouveau groupe » (slice depuis un préréglage).
fn nouveau(app: &App) -> Element<'_, Message> {
    let choix: Vec<Choix> = Prereglage::TOUS.iter().map(|p| Choix(*p)).collect();
    let apercu = app
        .releve
        .as_ref()
        .map(|r| {
            app.prereglage
                .proprietes(hyprdesk_perfmon::coeurs(), r.memoire.totale)
                .iter()
                .map(|p| p.systemd())
                .collect::<Vec<_>>()
                .join("  ")
        })
        .unwrap_or_default();
    column![
        text(t("Nouveau groupe")).size(16),
        row![
            text_input(t("Nom du groupe"), &app.nom_groupe)
                .on_input(Message::NomGroupe)
                .on_submit(Message::Creer)
                .padding(6),
            pick_list(choix, Some(Choix(app.prereglage)), |c| Message::Prereglage(
                c.0
            )),
            button(text(t("Créer")).size(13))
                .padding([6, 14])
                .style(iced::widget::button::primary)
                .on_press_maybe(cgroup::unite_groupe(&app.nom_groupe).map(|_| Message::Creer)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text(apercu)
            .size(11)
            .font(iced::Font::MONOSPACE)
            .color(app.design.discret),
    ]
    .spacing(8)
    .into()
}

/// Onglet Règles (lot 2) : l'état des lieux et le geste possible aujourd'hui.
pub fn regles(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let groupes: Vec<&Noeud> = app
        .noeuds
        .iter()
        .filter(|n| n.reglable && n.genre() == "slice")
        .collect();
    let liste = column(groupes.into_iter().map(|n| {
        row![
            text(n.nom()).size(14).width(Length::FillPortion(2)),
            text(plafonds(n))
                .size(12)
                .color(d.discret)
                .width(Length::FillPortion(3)),
            text(format!(
                "systemd-run --user --scope --slice={} -- …",
                n.unite()
            ))
            .size(11)
            .font(iced::Font::MONOSPACE)
            .width(Length::FillPortion(4)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(6);
    container(
        scrollable(
            column![
                text(t("Règles")).size(22),
                text(t(
                    "Les règles d'affectation (application → groupe) arrivent avec le lot 2 : le lanceur de hyprdesk posera chaque application dans sa scope, puis dans le groupe choisi."
                ))
                .size(14),
                text(t(
                    "Aujourd'hui, Hyprland lance les applications dans la scope de la session : elles ne peuvent pas en être sorties sans droits. Pour placer un programme dans un groupe, lancez-le ainsi :"
                ))
                .size(14)
                .color(d.discret),
                text(t("Groupes")).size(16),
                liste,
            ]
            .spacing(12),
        )
        .height(Fill),
    )
    .padding(16)
    .width(Fill)
    .height(Fill)
    .style(d.carte())
    .into()
}

/// Propositions de LYRA : chacune se crée ou s'ignore, rien n'est posé seul.
fn lyra(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let fermer = button(text(t("Fermer")).size(13))
        .padding([6, 12])
        .style(iced::widget::button::secondary)
        .on_press(Message::FermerLyra);
    let entete = row![
        text(t("Groupes proposés par LYRA")).size(20),
        Space::new().width(Fill),
        fermer
    ]
    .align_y(Alignment::Center);
    let corps: Element<'_, Message> = match &app.lyra {
        Lyra::Repos => Space::new().into(),
        Lyra::EnCours => text(t(
            "LYRA étudie la machine et ce qui y tourne… (une minute environ)",
        ))
        .color(d.discret)
        .into(),
        Lyra::Erreur(e) => text(e.clone()).color(d.danger).into(),
        Lyra::Pret(r) => {
            let mut c = column![].spacing(12);
            if !r.remarques.is_empty() {
                c = c.push(text(r.remarques.clone()).size(13).color(d.discret));
            }
            if r.propositions.is_empty() {
                c = c.push(text(t("Aucun groupe de plus à proposer.")).size(13));
            }
            for (i, p) in r.propositions.iter().enumerate() {
                let props = p
                    .proprietes
                    .iter()
                    .map(|x| x.systemd())
                    .collect::<Vec<_>>()
                    .join("  ");
                let mut carte = column![
                    row![
                        text(p.nom.clone()).size(16),
                        Space::new().width(Fill),
                        text(p.unite.clone()).size(11).color(d.discret),
                    ]
                    .align_y(Alignment::Center),
                    text(p.pourquoi.clone()).size(13),
                    text(props).size(11).font(iced::Font::MONOSPACE),
                ]
                .spacing(6);
                if !p.programmes.is_empty() {
                    carte = carte.push(
                        text(format!("{} {}", t("Programmes :"), p.programmes.join(", ")))
                            .size(12)
                            .color(d.discret),
                    );
                }
                for a in &p.avertissements {
                    carte = carte.push(text(format!("⚠ {a}")).size(11).color(d.alerte));
                }
                carte = carte.push(
                    row![
                        button(text(t("Créer")).size(13))
                            .padding([6, 14])
                            .style(iced::widget::button::primary)
                            .on_press(Message::CreerProposition(i)),
                        button(text(t("Ignorer")).size(13))
                            .padding([6, 12])
                            .style(iced::widget::button::secondary)
                            .on_press(Message::IgnorerProposition(i)),
                    ]
                    .spacing(8),
                );
                c = c.push(container(carte).padding(12).width(Fill).style(d.carte()));
            }
            c.into()
        }
    };
    column![entete, corps].spacing(14).into()
}
