//! Onglet Règles (MLG-526, MLG-528) : une scope par application, les règles
//! programme → groupe, et ce que le démon hyprdesk fait seul.

use hyprdesk_perfmon::regles::Config;
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, rule, scrollable, text, text_input,
};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, Message};
use crate::langue::t;

/// Réglages modifiés par `f`, envoyés d'un bloc.
fn avec(app: &App, f: impl FnOnce(&mut Config)) -> Message {
    let mut c = app.config.clone();
    f(&mut c);
    Message::Reglages(Box::new(c))
}

/// Interrupteur et sa phrase d'explication.
fn interrupteur<'a>(
    app: &'a App,
    etat: bool,
    libelle: &'static str,
    detail: &'static str,
    poser: fn(&mut Config, bool),
) -> Element<'a, Message> {
    column![
        checkbox(etat)
            .label(t(libelle))
            .on_toggle(move |b| avec(app, |c| poser(c, b))),
        row![
            Space::new().width(26),
            text(t(detail)).size(12).color(app.design.discret)
        ],
    ]
    .spacing(2)
    .into()
}

/// Liste de valeurs proposées (minutes, cœurs) autour d'une valeur.
fn choix<T: Copy + PartialEq + ToString + 'static>(
    valeurs: &'static [T],
    actuelle: T,
    suffixe: &'static str,
    poser: impl Fn(T) -> Message + 'static,
) -> Element<'static, Message> {
    #[derive(Clone, PartialEq)]
    struct C<T>(T, String);
    impl<T> std::fmt::Display for C<T> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.1)
        }
    }
    let lib = move |v: T| C(v, format!("{} {}", v.to_string(), t(suffixe)));
    let options: Vec<C<T>> = valeurs.iter().map(|v| lib(*v)).collect();
    pick_list(options, Some(lib(actuelle)), move |c: C<T>| poser(c.0))
        .text_size(13)
        .padding([4, 8])
        .into()
}

pub fn vue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let c = &app.config;

    // Groupes où placer un programme : les slices de la personne.
    let mut groupes: Vec<String> = app
        .noeuds
        .iter()
        .filter(|n| n.reglable && n.genre() == "slice")
        .map(|n| n.unite().to_string())
        .filter(|u| u != "app.slice" && u != "session.slice" && u != "background.slice")
        .collect();
    groupes.sort();
    groupes.dedup();

    let liste = if c.regles.is_empty() {
        column![
            text(t(
                "Aucune règle : chaque application va dans sa propre scope, sous app.slice."
            ))
            .size(13)
            .color(d.discret)
        ]
    } else {
        column(c.regles.iter().enumerate().map(|(i, r)| {
            row![
                text(&r.programme)
                    .size(14)
                    .font(iced::Font::MONOSPACE)
                    .width(Length::FillPortion(2)),
                text("→").size(14).color(d.discret),
                text(&r.groupe).size(14).width(Length::FillPortion(3)),
                button(text(t("Retirer")).size(12))
                    .padding([4, 10])
                    .style(iced::widget::button::secondary)
                    .on_press(Message::RetirerRegle(i)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        }))
        .spacing(6)
    };
    let ajout = row![
        text_input(t("programme (firefox, cargo…)"), &app.regle_programme)
            .on_input(Message::RegleProgramme)
            .on_submit(Message::AjouterRegle)
            .padding(6)
            .width(Length::FillPortion(2)),
        pick_list(groupes, app.regle_groupe.clone(), Message::RegleGroupe)
            .placeholder(t("groupe"))
            .padding(6)
            .width(Length::FillPortion(3)),
        button(text(t("Ajouter")).size(13))
            .padding([6, 14])
            .style(iced::widget::button::primary)
            .on_press_maybe(
                (!app.regle_programme.trim().is_empty() && app.regle_groupe.is_some())
                    .then_some(Message::AjouterRegle)
            ),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let ignores = (!c.emballement_ignores.is_empty()).then(|| {
        row(c.emballement_ignores.iter().map(|p| {
            let p2 = p.clone();
            button(text(format!("{p}  ✕")).size(12))
                .padding([3, 8])
                .style(iced::widget::button::secondary)
                .on_press(avec(app, move |c| {
                    c.emballement_ignores.retain(|x| *x != p2)
                }))
                .into()
        }))
        .spacing(6)
    });

    let mut auto = column![
        interrupteur(
            app,
            c.premier_plan,
            "Coup de pouce au premier plan",
            "La fenêtre active passe devant les autres pour le processeur (CPUWeight=300), la précédente revient à sa place.",
            |c, b| c.premier_plan = b,
        ),
        interrupteur(
            app,
            c.emballement,
            "Prévenir d'un emballement",
            "Une application qui tient plusieurs cœurs longtemps sans être au premier plan : notification avec Plafonner, Geler, Terminer, Ignorer.",
            |c, b| c.emballement = b,
        ),
        row![
            Space::new().width(26),
            text(t("au-delà de")).size(12).color(d.discret),
            choix(&[1.0f32, 2.0, 4.0, 8.0], c.emballement_coeurs, "cœur(s)", {
                let c = c.clone();
                move |v| {
                    let mut c = c.clone();
                    c.emballement_coeurs = v;
                    Message::Reglages(Box::new(c))
                }
            }),
            text(t("pendant")).size(12).color(d.discret),
            choix(&[2u32, 5, 10, 30], c.emballement_minutes, "min", {
                let c = c.clone();
                move |v| {
                    let mut c = c.clone();
                    c.emballement_minutes = v;
                    Message::Reglages(Box::new(c))
                }
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(10);
    if let Some(i) = ignores {
        auto = auto.push(
            row![
                Space::new().width(26),
                text(t("Ignorées :")).size(12).color(d.discret),
                i
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    auto = auto
        .push(interrupteur(
            app,
            c.sommeil,
            "Mettre en sommeil les applications oubliées",
            "Une application sans fenêtre visible qui calcule encore passe tout en bas pour le processeur (CPUWeight=10), jamais gelée.",
            |c, b| c.sommeil = b,
        ))
        .push(
            row![
                Space::new().width(26),
                text(t("après")).size(12).color(d.discret),
                choix(&[10u32, 15, 30, 60, 120], c.sommeil_minutes, "min", {
                    let c = c.clone();
                    move |v| {
                        let mut c = c.clone();
                        c.sommeil_minutes = v;
                        Message::Reglages(Box::new(c))
                    }
                }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .push(interrupteur(
            app,
            c.protection,
            "Protéger le bureau sous pression mémoire",
            "Les applications (app.slice) sont freinées avant d'occuper toute la mémoire : il en reste pour le bureau, qui reste réactif.",
            |c, b| c.protection = b,
        ))
        .push(interrupteur(
            app,
            c.economie,
            "Freiner l'arrière-plan en économie d'énergie",
            "En profil « économie », les groupes Arrière-plan sont plafonnés à un cœur, rendus ensuite.",
            |c, b| c.economie = b,
        ))
        .push(interrupteur(
            app,
            c.historique,
            "Garder 24 h d'historique",
            "Un relevé par minute (processeur, mémoire, groupes les plus gourmands), montré dans Performances.",
            |c, b| c.historique = b,
        ));

    container(
        scrollable(
            column![
                text(t("Règles")).size(22),
                interrupteur(
                    app,
                    c.scopes,
                    "Une scope par application",
                    "Le Lanceur, le Dock, le bureau, le Panorama et « hyprdesk launch » lancent chaque application dans sa scope systemd : elle se plafonne, se gèle ou s'arrête d'un bloc dans Groupes.",
                    |c, b| c.scopes = b,
                ),
                rule::horizontal(1),
                text(t("Programme → groupe")).size(16),
                text(t(
                    "Un programme lancé par hyprdesk va dans son groupe. Les groupes proposés par LYRA y ajoutent leurs programmes."
                ))
                .size(12)
                .color(d.discret),
                liste,
                ajout,
                text(t("Ailleurs (terminal, script) : hyprperf run <groupe> -- <commande>"))
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .color(d.discret),
                rule::horizontal(1),
                text(t("Automatique (démon hyprdesk)")).size(16),
                auto,
            ]
            .spacing(12)
            .padding(iced::Padding {
                right: 12.0,
                ..Default::default()
            }),
        )
        .height(Fill),
    )
    .padding(16)
    .width(Fill)
    .height(Fill)
    .style(d.carte())
    .into()
}
