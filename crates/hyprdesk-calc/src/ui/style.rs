//! Couleurs de HyprCalc : la palette publiée par `hyprdesk-theme-engine`
//! (lue par `hyprdesk-theme-client`), sinon un thème sombre par défaut.

use hyprdesk_theme_client::Palette;
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Theme};

#[derive(Debug, Clone, Copy)]
pub struct Design {
    pub fond: Color,
    pub surface: Color,
    pub releve: Color,
    pub encre: Color,
    pub discret: Color,
    pub trait_: Color,
    pub accent: Color,
    pub succes: Color,
    pub alerte: Color,
    pub danger: Color,
    pub sombre: bool,
}

fn rgb(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Design {
    pub fn new(p: Option<&Palette>) -> Self {
        let sombre = p.is_none_or(Palette::is_dark);
        let pick = |n: &str, d: u32, l: u32| {
            p.and_then(|p| p.slot(n))
                .map(|c| Color::from_rgb8(c.r, c.g, c.b))
                .unwrap_or_else(|| rgb(if sombre { d } else { l }))
        };
        let encre = pick("fg", 0xf2f4fc, 0x232336);
        Self {
            fond: pick("bg", 0x121621, 0xf1f0f7),
            surface: pick("surface", 0x1b2130, 0xf9f8fd),
            releve: pick("surface_raised", 0x252c3d, 0xffffff),
            encre,
            discret: pick("fg_muted", 0xaab4cc, 0x5b6076),
            trait_: Color { a: 0.12, ..encre },
            sombre,
            accent: pick("accent", 0xb5a9ff, 0x5e46b0),
            succes: pick("success", 0x6fd3a0, 0x1f8a55),
            alerte: pick("warning", 0xf2c46d, 0xa66a00),
            danger: pick("danger", 0xff7b8a, 0xc0303f),
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::custom(
            "HyprCalc",
            iced::theme::Palette {
                background: self.fond,
                text: self.encre,
                primary: self.accent,
                success: self.succes,
                warning: self.alerte,
                danger: self.danger,
            },
        )
    }

    /// Couleur de la courbe `i` : la première prend l'accent du thème, les
    /// autres des teintes distinctes sur fond clair comme sur fond sombre.
    pub fn courbe(&self, i: usize) -> Color {
        const SOMBRE: [u32; 5] = [0xffb454, 0x5fd7a7, 0xff8fa3, 0x6cc7f5, 0xd7e36b];
        const CLAIR: [u32; 5] = [0xb35c00, 0x0f7a52, 0xb3263e, 0x1466a8, 0x66700a];
        match i.checked_sub(1) {
            None => self.accent,
            Some(i) => rgb(if self.sombre { SOMBRE } else { CLAIR }[i % 5]),
        }
    }

    /// Carte (surface arrondie).
    pub fn carte(&self) -> impl Fn(&Theme) -> container::Style + 'static {
        let (s, t) = (self.surface, self.trait_);
        move |_| container::Style {
            background: Some(Background::Color(s)),
            border: Border {
                color: t,
                width: 1.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }

    /// Onglet, bascule ou ligne : choisi ou non.
    pub fn element(
        &self,
        choisi: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (a, e, r) = (self.accent, self.encre, self.releve);
        move |_, st| {
            let fond = if choisi {
                Some(Background::Color(Color { a: 0.22, ..a }))
            } else if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                Some(Background::Color(r))
            } else {
                None
            };
            button::Style {
                background: fond,
                text_color: if st == button::Status::Disabled {
                    Color { a: 0.35, ..e }
                } else {
                    e
                },
                border: Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }
    }

    /// Touche du pavé.
    pub fn touche(
        &self,
        genre: Touche,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (a, e, r, s, f) = (
            self.accent,
            self.encre,
            self.releve,
            self.surface,
            self.fond,
        );
        move |_, st| {
            let survol = matches!(st, button::Status::Hovered);
            let appui = matches!(st, button::Status::Pressed);
            let (fond, texte) = match genre {
                Touche::Chiffre => (r, e),
                Touche::Fonction => (s, e),
                Touche::Operateur => (Color { a: 0.18, ..a }, e),
                Touche::Egal => (a, f),
            };
            let fond = match (genre, survol, appui) {
                (_, false, false) => fond,
                (Touche::Egal, _, _) => Color {
                    a: if appui { 0.7 } else { 0.85 },
                    ..fond
                },
                _ => Color {
                    a: if appui { 0.4 } else { 0.3 },
                    ..a
                },
            };
            button::Style {
                background: Some(Background::Color(fond)),
                text_color: texte,
                border: Border {
                    radius: 10.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }
    }

    /// Champ de saisie sans cadre, posé sur une carte.
    pub fn champ(&self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + 'static {
        let (e, d, a) = (self.encre, self.discret, self.accent);
        move |_, _| text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            icon: d,
            placeholder: Color { a: 0.7, ..d },
            value: e,
            selection: Color { a: 0.35, ..a },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touche {
    Chiffre,
    Fonction,
    Operateur,
    Egal,
}
