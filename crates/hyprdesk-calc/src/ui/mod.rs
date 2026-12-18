//! Vues de HyprCalc : en-tête (modes), puis les touches, le graphe et
//! l'historique, placés selon la fenêtre ([`Plan`]).

mod graphe;
pub mod style;

use hyprdesk_calc::{Angle, format};
use iced::widget::{
    Space, button, column, container, responsive, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Fill, Length, Size};

use crate::app::{App, CHAMP, Memoire, Message, Mode};
use crate::langue::{fr, t};
use style::Touche;

/// Espace entre les touches.
const ECART: f32 = 6.0;
/// Espace entre les blocs.
const BLOC: f32 = 10.0;
/// Hauteur de l'expression, et de la barre sous elle.
const ECRAN: f32 = 104.0;
const BARRE: f32 = 28.0;
/// Une touche grandit avec la fenêtre, jusque-là.
const TOUCHE_MAX: Size = Size::new(96.0, 60.0);
/// Place qu'il faut au moins à l'historique, au graphe au-dessus des touches
/// et au graphe à côté d'elles.
const HISTORIQUE: Size = Size::new(250.0, 150.0);
const GRAPHE_HAUTEUR: f32 = 300.0;
const GRAPHE_LARGEUR: f32 = 320.0;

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
    let corps = responsive(|taille| corps(app, Plan::new(app, taille)));
    let fond = d.fond;
    container(column![container(modes).center_x(Fill), corps].spacing(12))
        .padding(14)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(fond.into()),
            ..Default::default()
        })
        .into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Pas la place.
    Aucune,
    Dessous,
    Cote,
}

/// Où va chaque chose pour une taille de fenêtre. Les touches ont une taille
/// bornée ; ce qui reste va au graphe et à l'historique.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    taille: Size,
    /// Les deux pavés l'un à côté de l'autre (mode scientifique).
    paves_cote: bool,
    touche: Size,
    /// Largeur de la calculatrice : celle de ses touches.
    largeur: f32,
    graphe: Place,
    historique: Place,
}

impl Plan {
    fn new(app: &App, taille: Size) -> Self {
        let sci = app.mode == Mode::Scientifique;
        let (l, h) = (taille.width, taille.height);
        let pave = |touche: f32, n: f32| n * touche + (n - 1.0) * ECART;
        // La hauteur sous l'expression et la barre.
        let reste = (h - ECRAN - BARRE - 2.0 * BLOC).max(0.0);
        // L'un sous l'autre seulement dans une colonne étroite et haute.
        let paves_cote = sci && (l >= pave(42.0, 8.0) || reste < pave(30.0, 12.0));
        let (colonnes, lignes) = match (sci, paves_cote) {
            (true, true) => (8.0, 6.0),
            (true, false) => (4.0, 12.0),
            (false, _) => (4.0, 6.0),
        };
        let graphe = if !sci {
            Place::Aucune
        } else if l >= pave(46.0, 8.0) + 12.0 + GRAPHE_LARGEUR {
            Place::Cote
        } else if reste >= pave(40.0, lignes) + BLOC + GRAPHE_HAUTEUR {
            Place::Dessous
        } else {
            Place::Aucune
        };
        let a_cote = graphe == Place::Cote && app.graphe_visible;
        let au_dessus = graphe == Place::Dessous && app.graphe_visible;
        let largeur_max = pave(if sci { 72.0 } else { TOUCHE_MAX.width }, colonnes);
        let largeur = if a_cote {
            (l * 0.5).clamp(pave(46.0, 8.0), largeur_max)
        } else {
            l.min(largeur_max)
        };
        // L'historique : à côté des touches si le graphe n'y est pas, sinon
        // sous elles.
        let historique = if !a_cote && l >= largeur + 12.0 + HISTORIQUE.width {
            Place::Cote
        } else if !au_dessus && reste >= pave(40.0, lignes) + BLOC + HISTORIQUE.height {
            Place::Dessous
        } else {
            Place::Aucune
        };
        let pris = if au_dessus {
            GRAPHE_HAUTEUR + BLOC
        } else if historique == Place::Dessous && app.historique_visible {
            HISTORIQUE.height + BLOC
        } else {
            0.0
        };
        let touche = Size::new(
            (largeur - (colonnes - 1.0) * ECART) / colonnes,
            ((reste - pris - (lignes - 1.0) * ECART) / lignes).clamp(16.0, TOUCHE_MAX.height),
        );
        Self {
            taille,
            paves_cote,
            touche,
            largeur,
            graphe,
            historique,
        }
    }

    /// Le graphe prend la place des touches.
    fn graphe_seul(&self, app: &App) -> bool {
        app.mode == Mode::Scientifique && self.graphe == Place::Aucune && app.graphe_seul
    }
}

fn corps(app: &App, p: Plan) -> Element<'_, Message> {
    let h = p.taille.height;
    let graphe = |ou| app.mode == Mode::Scientifique && p.graphe == ou && app.graphe_visible;
    let passe = |ou| p.historique == ou && app.historique_visible;
    if p.graphe_seul(app) {
        return column![
            ecran(app),
            barre(app, &p),
            graphe::vue(app, h - ECRAN - BARRE)
        ]
        .spacing(BLOC)
        .into();
    }
    let commun = grille(app, &pave(), p.touche);
    let touches: Element<'_, Message> = match app.mode {
        Mode::Standard => commun,
        Mode::Scientifique if p.paves_cote => row![grille(app, &SCIENTIFIQUE, p.touche), commun]
            .spacing(ECART)
            .into(),
        Mode::Scientifique => column![grille(app, &SCIENTIFIQUE, p.touche), commun]
            .spacing(ECART)
            .into(),
    };
    let mut calc = column![ecran(app), barre(app, &p)]
        .spacing(BLOC)
        .width(p.largeur);
    if graphe(Place::Dessous) {
        calc = calc.push(graphe::vue(app, GRAPHE_HAUTEUR));
    }
    calc = calc.push(touches);
    if passe(Place::Dessous) {
        calc = calc.push(historique(app, Fill));
    }
    if graphe(Place::Cote) {
        return row![calc, graphe::vue(app, h)].spacing(12).into();
    }
    // Sans graphe, rien ne demande toute la fenêtre : le bloc reste groupé,
    // au milieu.
    let bloc: Element<'_, Message> = if passe(Place::Cote) {
        let haut = calc_hauteur(app, &p);
        row![calc, historique(app, Length::Fixed(haut))]
            .spacing(12)
            .into()
    } else {
        calc.into()
    };
    container(bloc).center(Fill).into()
}

/// Hauteur de l'expression, de la barre et des touches.
fn calc_hauteur(app: &App, p: &Plan) -> f32 {
    let lignes = if app.mode == Mode::Scientifique && !p.paves_cote {
        12.0
    } else {
        6.0
    };
    ECRAN + BARRE + 2.0 * BLOC + lignes * p.touche.height + (lignes - 1.0) * ECART
}

/// L'expression, et sous elle son résultat ou ce qui ne va pas.
fn ecran(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let dessous = if let Some(e) = &app.erreur {
        text(e.clone()).size(16).color(d.danger)
    } else if app.tracable() {
        text(t("Entrée : tracer la courbe"))
            .size(14)
            .color(d.discret)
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
    .padding([12, 16])
    .width(Fill)
    .height(ECRAN)
    .style(d.carte())
    .into()
}

/// Mémoire, unité d'angle, graphe, historique.
fn barre<'a>(app: &'a App, p: &Plan) -> Element<'a, Message> {
    let d = &app.design;
    let marge = if p.largeur < 380.0 { 6 } else { 9 };
    let petit = move |s: &'static str, m: Option<Message>, choisi: bool| {
        button(text(s).size(13))
            .padding([4, marge])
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
    .height(BARRE)
    .align_y(Alignment::Center);
    if app.mode == Mode::Scientifique {
        // Une étiquette courte : deux unités, l'une ou l'autre.
        for (a, nom) in [(Angle::Degres, "deg"), (Angle::Radians, "rad")] {
            r = r.push(petit(nom, Some(Message::Angle(a)), app.angle == a));
        }
        let seul = p.graphe == Place::Aucune;
        let choisi = if seul {
            app.graphe_seul
        } else {
            app.graphe_visible
        };
        r = r.push(petit(
            t("Graphe"),
            Some(Message::BasculerGraphe(seul)),
            choisi,
        ));
    }
    if p.historique != Place::Aucune && !p.graphe_seul(app) {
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
    [f("e", "e"), f("x", "x"), f("nCr", "ncr("), f("nPr", "npr(")],
];

fn grille<'a>(app: &'a App, lignes: &[Ligne], touche: Size) -> Element<'a, Message> {
    let d = &app.design;
    // Le texte suit la touche, sans dépasser sa taille de lecture.
    let grand = (touche.height * 0.42).clamp(12.0, 21.0);
    let petit = (touche.height * 0.36)
        .min(touche.width * 0.3)
        .clamp(11.0, 16.0);
    column(lignes.iter().map(|l| {
        row(l.iter().map(|(nom, m, genre)| {
            let taille = if *genre == Touche::Fonction {
                petit
            } else {
                grand
            };
            button(text(*nom).size(taille).width(Fill).height(Fill).center())
                .width(touche.width)
                .height(touche.height)
                .padding(0)
                .style(d.touche(*genre))
                .on_press(m.clone())
                .into()
        }))
        .spacing(ECART)
        .into()
    }))
    .spacing(ECART)
    .into()
}

fn historique(app: &App, hauteur: Length) -> Element<'_, Message> {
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
        .width(if hauteur == Fill {
            Fill
        } else {
            Length::Fixed(HISTORIQUE.width)
        })
        .height(hauteur)
        .style(d.carte())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Demande;

    fn plan(mode: Mode, l: f32, h: f32) -> Plan {
        let d = Demande {
            mode: Some(mode),
            ..Default::default()
        };
        Plan::new(&App::essai(d), Size::new(l, h))
    }

    /// De la plus petite fenêtre à un écran entier : les touches restent
    /// dans leurs bornes, rien ne dépasse.
    #[test]
    fn touches_bornees_et_rien_ne_depasse() {
        for mode in Mode::TOUS {
            for l in (312..3400).step_by(37) {
                for h in (402..2000).step_by(41) {
                    let (l, h) = (l as f32, h as f32);
                    let p = plan(mode, l, h);
                    let sci = mode == Mode::Scientifique;
                    let (c, n) = match (sci, p.paves_cote) {
                        (true, true) => (8.0, 6.0),
                        (true, false) => (4.0, 12.0),
                        _ => (4.0, 6.0),
                    };
                    let t = p.touche;
                    assert!(t.width <= TOUCHE_MAX.width && t.height <= TOUCHE_MAX.height);
                    assert!(t.width >= 33.0 && t.height >= 30.0, "{l}×{h} : {t:?}");
                    assert!((c * t.width + (c - 1.0) * ECART - p.largeur).abs() < 0.01);
                    let mut large = p.largeur;
                    let mut haut = ECRAN + BARRE + 2.0 * BLOC + n * t.height + (n - 1.0) * ECART;
                    match p.graphe {
                        Place::Cote => large += 12.0 + GRAPHE_LARGEUR,
                        Place::Dessous => haut += BLOC + GRAPHE_HAUTEUR,
                        Place::Aucune => {}
                    }
                    match p.historique {
                        Place::Cote => large += 12.0 + HISTORIQUE.width,
                        Place::Dessous => haut += BLOC + HISTORIQUE.height,
                        Place::Aucune => {}
                    }
                    assert!(large <= l + 0.01, "{mode:?} {l}×{h} : large {large}");
                    assert!(haut <= h + 0.01, "{mode:?} {l}×{h} : haut {haut}");
                }
            }
        }
    }

    #[test]
    fn chaque_chose_a_sa_place() {
        // La fenêtre de départ, puis une colonne haute, puis une petite.
        let p = plan(Mode::Scientifique, 932.0, 628.0);
        assert_eq!((p.graphe, p.historique), (Place::Cote, Place::Dessous));
        let p = plan(Mode::Scientifique, 600.0, 1300.0);
        assert_eq!((p.graphe, p.historique), (Place::Dessous, Place::Aucune));
        let p = plan(Mode::Scientifique, 400.0, 500.0);
        assert_eq!((p.graphe, p.historique), (Place::Aucune, Place::Aucune));
        let p = plan(Mode::Standard, 1258.0, 1294.0);
        assert_eq!(p.historique, Place::Cote);
        assert_eq!(p.touche, TOUCHE_MAX);
    }
}
