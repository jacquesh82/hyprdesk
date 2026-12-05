//! Couleurs de HyprPerf : la palette publiée par `hyprdesk-theme-engine`
//! (lue par `hyprdesk-theme-client`), sinon un thème sombre par défaut.

use hyprdesk_theme_client::Palette;
use iced::widget::{button, container};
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
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::custom(
            "HyprPerf",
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
                radius: 10.0.into(),
            },
            ..Default::default()
        }
    }

    /// Bandeau d'état (santé, message).
    pub fn pastille(&self, c: Color) -> impl Fn(&Theme) -> container::Style + 'static {
        move |_| container::Style {
            background: Some(Background::Color(Color { a: 0.18, ..c })),
            border: Border {
                color: Color { a: 0.5, ..c },
                width: 1.0,
                radius: 999.0.into(),
            },
            text_color: Some(c),
            ..Default::default()
        }
    }

    /// Élément de liste ou onglet : choisi ou non.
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
                text_color: e,
                border: Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }
    }

    /// Couleur d'une charge (0 … 100 %).
    pub fn niveau(&self, pct: f32) -> Color {
        if pct >= 90.0 {
            self.danger
        } else if pct >= 70.0 {
            self.alerte
        } else {
            self.accent
        }
    }
}
