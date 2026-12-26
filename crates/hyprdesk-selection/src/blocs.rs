//! Les blocs Markdown d'iced, avec des textes qui se sélectionnent.

use iced::widget::markdown::{self, Bullet, HeadingLevel, Settings, Text, Uri, Viewer};
use iced::widget::{button, checkbox, column, container, row, scrollable, text};
use iced::{Alignment, Color, Element, Fill, Pixels, Renderer, Theme};

use crate::{Role, Texte};

/// Ce que les blocs disent à l'application.
#[derive(Debug, Clone)]
pub enum Appui {
    Lien(Uri),
    /// Le code du bloc dont on a pressé le bouton.
    Copier(String),
}

/// Les textes d'un bloc, façon iced, mais sélectionnables.
#[derive(Clone, Copy)]
pub struct Blocs {
    bloc: usize,
    fond: Color,
    /// Profondeur de liste, pour le retrait une fois copié.
    niveau: usize,
    cellule: bool,
    /// Bouton de copie sous chaque bloc de code : son nom et sa taille.
    bouton: Option<(&'static str, f32)>,
}

impl Blocs {
    /// Les textes du bloc `bloc` ; `fond` : la couleur de la sélection.
    pub fn new(bloc: usize, fond: Color) -> Self {
        Self {
            bloc,
            fond,
            niveau: 0,
            cellule: false,
            bouton: None,
        }
    }

    /// Sous chaque bloc de code, un bouton qui le copie.
    pub fn bouton_code(mut self, nom: &'static str, taille: f32) -> Self {
        self.bouton = Some((nom, taille));
        self
    }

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
    fn point<'a>(&self, reglages: Settings, b: &'a Bullet) -> Element<'a, Appui> {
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

impl<'a> Viewer<'a, Appui, Theme, Renderer> for Blocs {
    fn on_link_click(url: Uri) -> Appui {
        Appui::Lien(url)
    }

    fn image(
        &self,
        reglages: Settings,
        _url: &'a Uri,
        _titre: &'a str,
        alt: &Text,
    ) -> Element<'a, Appui> {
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
    ) -> Element<'a, Appui> {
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

    fn paragraph(&self, reglages: Settings, texte: &Text) -> Element<'a, Appui> {
        self.texte(reglages, texte, reglages.text_size).into()
    }

    fn code_block(
        &self,
        r: Settings,
        _langage: Option<&'a str>,
        code: &'a str,
        _lignes: &'a [Text],
    ) -> Element<'a, Appui> {
        let affiche = code.strip_suffix('\n').unwrap_or(code).to_owned();
        let morceaux = std::sync::Arc::from([text::Span::new(affiche)]);
        let texte =
            Texte::new(morceaux, r.code_size, self.bloc, self.fond).police(r.style.code_block_font);
        let barre = scrollable::Scrollbar::default()
            .width(r.code_size / 2)
            .scroller_width(r.code_size / 2);
        let cadre = container(
            scrollable(container(texte).padding(r.code_size))
                .direction(scrollable::Direction::Horizontal(barre)),
        )
        .width(Fill)
        .padding(r.code_size / 4)
        .style(container::dark);
        let Some((nom, taille)) = self.bouton else {
            return cadre.into();
        };
        let copier = button(text(nom).size(taille))
            .padding([1, 6])
            .style(button::text)
            .on_press(Appui::Copier(code.to_owned()));
        column![cadre, container(copier).width(Fill).align_x(Alignment::End)]
            .spacing(2)
            .into()
    }

    fn unordered_list(&self, r: Settings, points: &'a [Bullet]) -> Element<'a, Appui> {
        column(points.iter().map(|b| {
            let tete: Element<'a, Appui> = match b {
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

    fn ordered_list(&self, r: Settings, premier: u64, points: &'a [Bullet]) -> Element<'a, Appui> {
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
    ) -> Element<'a, Appui> {
        let cellules = Self {
            cellule: true,
            ..*self
        };
        markdown::table(&cellules, r, colonnes, rangees)
    }
}
