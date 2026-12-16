//! Vues de HyprCalc : en-tête (modes), puis le pavé ou le graphe.

mod graphe;
pub mod style;

use hyprdesk_calc::{Angle, format};
use iced::widget::{
    Space, button, column, container, responsive, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Fill, Length};

use crate::app::{App, CHAMP, Memoire, Message, Mode};
use crate::langue::{fr, t};
use style::Touche;

/// Largeur à partir de laquelle un volet tient à côté du pavé ou du graphe.
const LARGE: f32 = 640.0;

pub fn vue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let modes = row(Mode::TOUS.iter().map(|&m| {
        button(text(m.titre()).size(14))
            .padding([6, 12])
            .style(d.element(app.mode == m))
            .on_press(Message::Mode(m))
            .into()
    }))
    .spacing(4);
    let corps: Element<'_, Message> = match app.mode {
        Mode::Graphique => responsive(|taille| graphe::vue(app, taille.width >= LARGE)).into(),
        _ => responsive(|taille| {
            let large = taille.width >= LARGE;
            let pave = calculatrice(app, large);
            if large && app.historique_visible {
                row![pave, historique(app)].spacing(12).into()
            } else {
                pave
            }
        })
        .into(),
    };
    let fond = d.fond;
    container(column![modes, corps].spacing(12))
        .padding(14)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(fond.into()),
            ..Default::default()
        })
        .into()
}

fn calculatrice(app: &App, large: bool) -> Element<'_, Message> {
    let commun = grille(app, &pave());
    let touches: Element<'_, Message> = match app.mode {
        Mode::Scientifique if large => row![grille(app, &SCIENTIFIQUE), commun].spacing(8).into(),
        // Fenêtre étroite : les deux pavés l'un sous l'autre.
        Mode::Scientifique => column![grille(app, &SCIENTIFIQUE), commun]
            .spacing(8)
            .into(),
        _ => commun,
    };
    column![ecran(app), barre(app, large), touches]
        .spacing(10)
        .width(Fill)
        .height(Fill)
        .into()
}

/// L'expression, et sous elle son résultat ou ce qui ne va pas.
fn ecran(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let dessous = if let Some(e) = &app.erreur {
        text(e.clone()).size(16).color(d.danger)
    } else {
        let v = if app.fraiche { None } else { app.apercu };
        text(v.map_or(String::new(), |v| format!("= {}", format::lisible(v, fr()))))
            .size(18)
            .color(d.discret)
    };
    let copiable = app.apercu.is_some();
    container(
        column![
            text_input(t("Expression"), &app.saisie)
                .id(CHAMP)
                .on_input(Message::Saisie)
                .on_submit(Message::Egal)
                .size(32)
                .padding(0)
                .align_x(Alignment::End)
                .style(d.champ()),
            row![
                button(text(if app.copie { t("Copié") } else { t("Copier") }).size(12))
                    .padding([3, 8])
                    .style(d.element(app.copie))
                    .on_press_maybe(copiable.then_some(Message::Copier)),
                Space::new().width(Fill),
                dessous,
            ]
            .height(26)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    )
    .padding([14, 16])
    .width(Fill)
    .style(d.carte())
    .into()
}

/// Mémoire, unité d'angle, historique.
fn barre(app: &App, large: bool) -> Element<'_, Message> {
    let d = &app.design;
    let petit = |s: &'static str, m: Option<Message>, choisi: bool| {
        button(text(s).size(13))
            .padding([4, 9])
            .style(d.element(choisi))
            .on_press_maybe(m)
    };
    let pleine = app.memoire.is_some();
    let mut r = row![
        petit(
            "MC",
            pleine.then_some(Message::Memoire(Memoire::Vider)),
            false
        ),
        petit(
            "MR",
            pleine.then_some(Message::Memoire(Memoire::Rappeler)),
            pleine
        ),
        petit("M+", Some(Message::Memoire(Memoire::Ajouter)), false),
        petit("M−", Some(Message::Memoire(Memoire::Retirer)), false),
        Space::new().width(Fill),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if app.mode == Mode::Scientifique {
        for (a, nom) in [(Angle::Degres, t("Degrés")), (Angle::Radians, t("Radians"))] {
            r = r.push(petit(nom, Some(Message::Angle(a)), app.angle == a));
        }
    }
    if large {
        r = r.push(petit(
            t("Historique"),
            Some(Message::BasculerHistorique),
            app.historique_visible,
        ));
    }
    r.into()
}

type Ligne = [(&'static str, Message, Touche); 4];

/// Pavé commun. La touche décimale suit la langue.
fn pave() -> [Ligne; 6] {
    let c = |s: &'static str| (s, Message::Touche(s), Touche::Chiffre);
    let o = |s: &'static str| (s, Message::Touche(s), Touche::Operateur);
    [
        [
            ("C", Message::Effacer, Touche::Fonction),
            ("(", Message::Touche("("), Touche::Fonction),
            (")", Message::Touche(")"), Touche::Fonction),
            ("⌫", Message::Retour, Touche::Fonction),
        ],
        [c("7"), c("8"), c("9"), o("÷")],
        [c("4"), c("5"), c("6"), o("×")],
        [c("1"), c("2"), c("3"), o("−")],
        [c("0"), c(if fr() { "," } else { "." }), o("%"), o("+")],
        [
            ("ans", Message::Touche("ans"), Touche::Fonction),
            ("π", Message::Touche("π"), Touche::Fonction),
            ("√", Message::Touche("√("), Touche::Fonction),
            ("=", Message::Egal, Touche::Egal),
        ],
    ]
}

const fn f(nom: &'static str, texte: &'static str) -> (&'static str, Message, Touche) {
    (nom, Message::Touche(texte), Touche::Fonction)
}

const SCIENTIFIQUE: [Ligne; 6] = [
    [
        f("sin", "sin("),
        f("cos", "cos("),
        f("tan", "tan("),
        f("x²", "²"),
    ],
    [
        f("asin", "asin("),
        f("acos", "acos("),
        f("atan", "atan("),
        f("xʸ", "^"),
    ],
    [
        f("sinh", "sinh("),
        f("cosh", "cosh("),
        f("tanh", "tanh("),
        f("1/x", "^(-1)"),
    ],
    [
        f("ln", "ln("),
        f("log", "log("),
        f("log₂", "log2("),
        f("10ˣ", "10^("),
    ],
    [
        f("∛", "cbrt("),
        f("eˣ", "e^("),
        f("|x|", "abs("),
        f("n!", "!"),
    ],
    [
        f("e", "e"),
        f("mod", " mod "),
        f("nCr", "ncr("),
        f("nPr", "npr("),
    ],
];

fn grille<'a>(app: &'a App, lignes: &[Ligne]) -> Element<'a, Message> {
    let d = &app.design;
    column(lignes.iter().map(|l| {
        row(l.iter().map(|(nom, m, genre)| {
            let taille = if *genre == Touche::Fonction { 16 } else { 20 };
            button(text(*nom).size(taille).width(Fill).height(Fill).center())
                .width(Fill)
                .height(Fill)
                .padding(0)
                .style(d.touche(*genre))
                .on_press(m.clone())
                .into()
        }))
        .spacing(8)
        .height(Fill)
        .into()
    }))
    .spacing(8)
    .width(Fill)
    .height(Fill)
    .into()
}

fn historique(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let entete = row![
        text(t("Historique")).size(14).color(d.discret),
        Space::new().width(Fill),
        button(text(t("Vider")).size(12))
            .padding([3, 8])
            .style(d.element(false))
            .on_press_maybe((!app.historique.is_empty()).then_some(Message::ViderHistorique)),
    ]
    .align_y(Alignment::Center);
    let liste: Element<'_, Message> = if app.historique.is_empty() {
        text(t("Aucun calcul pour l'instant"))
            .size(13)
            .color(d.discret)
            .into()
    } else {
        // Le plus récent en haut. L'expression ou le résultat se reprend.
        scrollable(
            column(app.historique.iter().enumerate().rev().map(|(i, (e, v))| {
                column![
                    button(text(e.as_str()).size(13).color(d.discret))
                        .padding([2, 8])
                        .style(d.element(false))
                        .on_press(Message::Reprendre(i, false)),
                    button(text(format::lisible(*v, fr())).size(17))
                        .padding([2, 8])
                        .style(d.element(false))
                        .on_press(Message::Reprendre(i, true)),
                ]
                .width(Fill)
                .align_x(Alignment::End)
                .into()
            }))
            .spacing(8)
            .padding(iced::Padding::ZERO.right(10)),
        )
        .height(Fill)
        .into()
    };
    container(column![entete, liste].spacing(10))
        .padding(12)
        .width(Length::Fixed(250.0))
        .height(Fill)
        .style(d.carte())
        .into()
}
