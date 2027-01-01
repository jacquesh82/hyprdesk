//! L'aperçu Markdown (NOTE.28, NOTE.29) : les blocs d'iced, avec des textes
//! qui se sélectionnent et un bouton « Copier » au survol. Et l'onglet Plan
//! du volet (NOTE.30).

use std::sync::LazyLock;

use iced::widget::markdown::{self, Item, Settings};
use iced::widget::{Space, button, column, container, hover, row, scrollable, svg, text, tooltip};
use iced::{Color, Element, Fill, Font, Padding, Theme, font};

use super::{Carte, MINDLOG};
use crate::app::{App, Commande, Copie, DEFILE_APERCU, Message, VUE_APERCU};
use crate::langue::t;
use hyprdesk_note::blocs::Genre;
use hyprdesk_selection::{Appui, Blocs, Geste, Zone};

/// Marge de droite, où le bouton de copie ne couvre jamais le texte.
const MARGE: f32 = 34.0;

static ICONE: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg::Handle::from_memory(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linejoin="round" stroke-linecap="round"><rect x="5.7" y="5.7" width="8" height="8" rx="1.6"/><path d="M10.3 3.2A1.6 1.6 0 0 0 8.8 2.3H3.9a1.6 1.6 0 0 0-1.6 1.6v4.9a1.6 1.6 0 0 0 .9 1.5"/></svg>"##
            .as_slice(),
    )
});

pub fn apercu(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let mut style = markdown::Style::from_palette(app.design.theme().palette());
    style.font = MINDLOG;
    style.inline_code_color = d.succes;
    style.code_block_font = Font::MONOSPACE;
    let mut reglages = Settings::with_text_size(app.config.taille, style);
    reglages.code_size = (app.config.taille * 0.9).into();
    let fond = Color {
        a: 0.35,
        ..d.accent
    };
    let mut col = column![]
        .spacing(reglages.spacing)
        .padding(Padding::from([12, 18]).right(6))
        .width(Fill);
    let mut montres = Vec::new();
    for (i, c) in app.apercu.blocs.iter().enumerate() {
        // Du HTML, par exemple : iced ne le montre pas.
        if c.items().is_empty() {
            continue;
        }
        let blocs = Blocs::new(i, fond);
        let titre = matches!(app.apercu.doc.blocs[i].genre, Genre::Titre(_));
        let haut = if titre && !montres.is_empty() {
            app.config.taille / 2.0
        } else {
            0.0
        };
        let vue: Element<'_, Appui> = markdown::view_with(c.items(), reglages, &blocs);
        let corps = container(vue.map(move |a| match a {
            Appui::Lien(u) => Message::Lien(u),
            Appui::Copier(_) => Message::Commande(Commande::CopierPartie(Copie::Bloc(Some(i)))),
        }))
        .width(Fill)
        .padding(Padding::ZERO.top(haut).right(MARGE));
        // Un filet ne se copie pas.
        let filet = matches!(c.items(), [Item::Rule]);
        montres.push(i);
        col = col.push(if filet {
            corps.into()
        } else {
            hover(corps, bouton_copier(app, i, titre, haut))
        });
    }
    scrollable(Zone::new(
        VUE_APERCU,
        col,
        montres,
        app.apercu.version,
        app.ordre_apercu,
        Message::GesteApercu,
    ))
    .id(DEFILE_APERCU)
    .width(Fill)
    .height(Fill)
    .into()
}

/// Dans la marge, en haut du bloc survolé.
fn bouton_copier(app: &App, i: usize, titre: bool, haut: f32) -> Element<'_, Message> {
    let d = &app.design;
    let encre = d.discret;
    let (nom, copie) = if titre {
        (t("Copier la section"), Copie::Section(Some(i)))
    } else {
        (t("Copier le bloc"), Copie::Bloc(Some(i)))
    };
    let icone = svg(ICONE.clone())
        .width(14)
        .height(14)
        .style(move |_: &Theme, _| svg::Style { color: Some(encre) });
    let b = button(icone)
        .padding(4)
        .style(d.element(false))
        .on_press(Message::Commande(Commande::CopierPartie(copie)));
    let bulle = container(text(nom).size(12))
        .padding([3, 8])
        .style(d.carte());
    container(tooltip(b, bulle, tooltip::Position::Left))
        .width(Fill)
        .align_right(Fill)
        .padding(Padding::ZERO.top(haut).right(6))
        .into()
}

/// Le menu du clic droit dans l'aperçu.
pub fn menu(app: &App, bloc: Option<usize>) -> (Element<'_, Message>, f32) {
    let cmd = |c| Some(Message::Commande(c));
    let partie = |c: Copie| Some(Message::Commande(Commande::CopierPartie(c)));
    let mut m = Carte::new(&app.design);
    let choisi = app.choix_apercu.is_some();
    m.entree(
        t("Copier"),
        "Ctrl+C",
        choisi.then_some(Message::GesteApercu(Geste::Copier)),
    );
    m.trait_();
    m.entree(
        t("Copier le bloc"),
        "",
        bloc.and_then(|b| partie(Copie::Bloc(Some(b)))),
    );
    m.entree(
        t("Copier la section"),
        "",
        bloc.and_then(|b| partie(Copie::Section(Some(b)))),
    );
    m.entree(
        t("Copier tout le document"),
        "Ctrl+Maj+C",
        partie(Copie::Document),
    );
    m.trait_();
    m.entree(
        t("Tout sélectionner"),
        "Ctrl+A",
        cmd(Commande::ToutSelectionnerApercu),
    );
    m.finir()
}

// ---- Plan ----

/// Les titres de la note, en retrait selon leur niveau.
pub fn plan(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let titres = &app.apercu.doc.titres;
    let vide = if !app.note.markdown {
        Some(t("Le plan montre les titres d'une note Markdown (.md)."))
    } else if titres.is_empty() {
        Some(t("Aucun titre. Une ligne « # Titre » en fait un."))
    } else {
        None
    };
    if let Some(s) = vide {
        return container(text(s).size(13).color(d.discret))
            .padding(8)
            .height(Fill)
            .into();
    }
    let courant = app.titre_courant();
    let haut = titres.iter().map(|t| t.niveau).min().unwrap_or(1);
    let lignes = titres.iter().enumerate().map(|(i, titre)| {
        let n = titre.niveau - haut;
        let nom = if titre.texte.is_empty() {
            t("Sans titre")
        } else {
            titre.texte.as_str()
        };
        let mut nom = text(nom).size(13).wrapping(text::Wrapping::None);
        nom = if n == 0 {
            nom.font(Font {
                weight: font::Weight::Bold,
                ..MINDLOG
            })
        } else {
            nom.color_maybe((n > 1).then_some(d.discret))
        };
        button(row![Space::new().width(f32::from(n) * 14.0), nom])
            .clip(true)
            .width(Fill)
            .padding([5, 8])
            .style(d.element(courant == Some(i)))
            .on_press(Message::Titre(i))
            .into()
    });
    scrollable(column(lignes).spacing(1).padding(Padding::ZERO.right(8)))
        .height(Fill)
        .into()
}
