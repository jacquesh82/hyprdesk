//! Couleurs de HyprNote : la palette publiée par `hyprdesk-theme-engine`
//! (lue par `hyprdesk-theme-client`), sinon un thème sombre par défaut.

use hyprdesk_theme_client::Palette;
use iced::widget::{button, container, text_input};

use crate::ui::editeur as text_editor;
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
    /// Couleurs de syntaxe, prises aux couleurs de terminal du thème.
    pub syntaxe: Option<crate::coloration::Couleurs>,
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
            accent: pick("accent", 0xb5a9ff, 0x5e46b0),
            succes: pick("success", 0x6fd3a0, 0x1f8a55),
            alerte: pick("warning", 0xf2c46d, 0xa66a00),
            danger: pick("danger", 0xff7b8a, 0xc0303f),
            syntaxe: p.and_then(|p| syntaxe(p, sombre)),
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::custom(
            "HyprNote",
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

    /// Bouton qui mène l'action (un seul par groupe).
    pub fn principal(&self) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (a, f) = (self.accent, self.fond);
        move |_, st| button::Style {
            background: Some(Background::Color(Color {
                a: if st == button::Status::Active {
                    1.0
                } else {
                    0.85
                },
                ..a
            })),
            text_color: f,
            border: Border {
                radius: 8.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Bandeau d'avertissement.
    pub fn bandeau(&self) -> impl Fn(&Theme) -> container::Style + 'static {
        let w = self.alerte;
        move |_| container::Style {
            background: Some(Background::Color(Color { a: 0.14, ..w })),
            border: Border {
                color: Color { a: 0.5, ..w },
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn editeur(&self) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style + 'static {
        let (e, d, a) = (self.encre, self.discret, self.accent);
        move |_, _| text_editor::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            placeholder: Color { a: 0.7, ..d },
            value: e,
            selection: Color { a: 0.35, ..a },
        }
    }
}

/// Les couleurs de syntaxe d'après les couleurs de terminal du thème (ses
/// `ansi_*`), comme HyprTerm colore : clés bleues, chaînes vertes, nombres
/// magenta, mots jaunes, attributs cyan. Sur fond sombre, les teintes
/// claires (8 à 15). L'accent, souvent proche du texte, ne colore plus que
/// les sections. Sans couleurs de terminal : `None`.
fn syntaxe(p: &Palette, sombre: bool) -> Option<crate::coloration::Couleurs> {
    let c = |n: &str| p.slot(n).map(|c| [c.r, c.g, c.b]);
    let ansi = |base: u8| c(&format!("ansi_{}", if sombre { base + 8 } else { base }));
    Some(crate::coloration::Couleurs {
        cle: ansi(4)?,
        chaine: ansi(2)?,
        nombre: ansi(5)?,
        mot: ansi(3)?,
        attribut: ansi(6)?,
        section: c("accent")?,
        commentaire: c("fg_muted").or_else(|| c("ansi_8"))?,
        marque: ansi(5)?,
    })
}
