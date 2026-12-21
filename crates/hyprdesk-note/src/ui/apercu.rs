//! L'aperçu Markdown (NOTE.28, NOTE.29) : les blocs d'iced, avec des textes
//! qui se sélectionnent et un bouton « Copier » au survol. Et l'onglet Plan
//! du volet (NOTE.30).

use std::sync::LazyLock;

use iced::widget::markdown::{self, Bullet, HeadingLevel, Item, Settings, Text, Uri, Viewer};
use iced::widget::{
    Space, button, checkbox, column, container, hover, row, scrollable, svg, text, tooltip,
};
use iced::{Color, Element, Fill, Font, Padding, Pixels, Renderer, Theme, font};

use super::selection::{Role, Texte, Zone};
use super::{Carte, MINDLOG};
use crate::app::{App, Commande, Copie, DEFILE_APERCU, Message, VUE_APERCU};
use crate::langue::t;
use hyprdesk_note::blocs::Genre;

/// Marge de droite, où le bouton de copie ne couvre jamais le texte.
const MARGE: f32 = 34.0;

static ICONE: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg::Handle::from_memory(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linejoin="round" stroke-linecap="round"><rect x="5.7" y="5.7" width="8" height="8" rx="1.6"/><path d="M10.3 3.2A1.6 1.6 0 0 0 8.8 2.3H3.9a1.6 1.6 0 0 0-1.6 1.6v4.9a1.6 1.6 0 0 0 .9 1.5"/></svg>"##
            .as_slice(),
    )
});

/// Les textes d'un bloc, façon iced, mais sélectionnables.
#[derive(Clone, Copy)]
struct Blocs {
    bloc: usize,
    fond: Color,
    /// Profondeur de liste, pour le retrait une fois copié.
    niveau: usize,
    cellule: bool,
}

impl Blocs {
    fn texte(&self, reglages: Settings, texte: &Text, taille: Pixels) -> Texte {
        Texte::new(texte.spans(reglages.style), taille, self.bloc, self.fond).role(
            if self.cellule {
                Role::Cellule
            } else {
                Role::Texte
            },
        )
    }

    /// Le contenu d'un point de liste, resserré.
    fn point<'a>(&self, reglages: Settings, b: &'a Bullet) -> Element<'a, Message> {
        let (Bullet::Point { items } | Bullet::Task { items, .. }) = b;
        let dedans = Self {
            niveau: self.niveau + 1,
            ..*self
        };
        let r = Settings {
            spacing: reglages.spacing * 0.6,
            ..reglages
        };
        markdown::view_with(items, r, &dedans)
    }

    fn marque(&self, reglages: Settings, vue: String, copie: String) -> Texte {
        let morceaux = std::sync::Arc::from([text::Span::new(vue).font(reglages.style.font)]);
        let retrait = "  ".repeat(self.niveau);
        Texte::new(morceaux, reglages.text_size, self.bloc, self.fond)
            .role(Role::Marque(format!("{retrait}{copie}")))
    }
}

impl<'a> Viewer<'a, Message, Theme, Renderer> for Blocs {
    fn on_link_click(url: Uri) -> Message {
        Message::Lien(url)
    }

    fn image(
        &self,
        reglages: Settings,
        _url: &'a Uri,
        _titre: &'a str,
        alt: &Text,
    ) -> Element<'a, Message> {
        container(self.texte(reglages, alt, reglages.text_size))
            .padding(reglages.spacing.0)
            .style(container::dark)
            .into()
    }

    fn heading(
        &self,
        r: Settings,
        niveau: &'a HeadingLevel,
        texte: &'a Text,
        _i: usize,
    ) -> Element<'a, Message> {
        let taille = match niveau {
            HeadingLevel::H1 => r.h1_size,
            HeadingLevel::H2 => r.h2_size,
            HeadingLevel::H3 => r.h3_size,
            HeadingLevel::H4 => r.h4_size,
            HeadingLevel::H5 => r.h5_size,
            HeadingLevel::H6 => r.h6_size,
        };
        self.texte(r, texte, taille).into()
    }

    fn paragraph(&self, reglages: Settings, texte: &Text) -> Element<'a, Message> {
        self.texte(reglages, texte, reglages.text_size).into()
    }

    fn code_block(
        &self,
        r: Settings,
        _langage: Option<&'a str>,
        code: &'a str,
        _lignes: &'a [Text],
    ) -> Element<'a, Message> {
        let code = code.strip_suffix('\n').unwrap_or(code).to_owned();
        let morceaux = std::sync::Arc::from([text::Span::new(code)]);
        let texte =
            Texte::new(morceaux, r.code_size, self.bloc, self.fond).police(r.style.code_block_font);
        let barre = scrollable::Scrollbar::default()
            .width(r.code_size / 2)
            .scroller_width(r.code_size / 2);
        container(
            scrollable(container(texte).padding(r.code_size))
                .direction(scrollable::Direction::Horizontal(barre)),
        )
        .width(Fill)
        .padding(r.code_size / 4)
        .style(container::dark)
        .into()
    }

    fn unordered_list(&self, r: Settings, points: &'a [Bullet]) -> Element<'a, Message> {
        column(points.iter().map(|b| {
            let tete: Element<'a, Message> = match b {
                Bullet::Point { .. } => self.marque(r, "•".into(), "-".into()).into(),
                // La case se dessine ; sa marque, vide, ne sert qu'à copier.
                Bullet::Task { done, .. } => row![
                    self.marque(
                        r,
                        String::new(),
                        if *done { "- [x]" } else { "- [ ]" }.into()
                    ),
                    container(checkbox(*done).size(r.text_size))
                        .center_y(text::LineHeight::default().to_absolute(r.text_size)),
                ]
                .into(),
            };
            row![tete, self.point(r, b)].spacing(r.spacing).into()
        }))
        .spacing(r.spacing * 0.75)
        .padding([0.0, r.spacing.0])
        .into()
    }

    fn ordered_list(
        &self,
        r: Settings,
        premier: u64,
        points: &'a [Bullet],
    ) -> Element<'a, Message> {
        let dernier = premier.saturating_add(points.len() as u64);
        let chiffres = dernier.to_string().len() as f32;
        let large = r.text_size * ((chiffres / 2.0).ceil() + 1.0);
        column(points.iter().enumerate().map(|(i, b)| {
            let n = format!("{}.", premier.saturating_add(i as u64));
            let marque = self.marque(r, n.clone(), n).a_droite(large);
            row![marque, self.point(r, b)].spacing(r.spacing).into()
        }))
        .spacing(r.spacing * 0.75)
        .into()
    }

    fn table(
        &self,
        r: Settings,
        colonnes: &'a [markdown::Column],
        rangees: &'a [markdown::Row],
    ) -> Element<'a, Message> {
        let cellules = Self {
            cellule: true,
            ..*self
        };
        markdown::table(&cellules, r, colonnes, rangees)
    }
}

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
        let blocs = Blocs {
            bloc: i,
            fond,
            niveau: 0,
            cellule: false,
        };
        let titre = matches!(app.apercu.doc.blocs[i].genre, Genre::Titre(_));
        let haut = if titre && !montres.is_empty() {
            app.config.taille / 2.0
        } else {
            0.0
        };
        let corps = container(markdown::view_with(c.items(), reglages, &blocs))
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
        choisi.then_some(Message::GesteApercu(super::selection::Geste::Copier)),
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
