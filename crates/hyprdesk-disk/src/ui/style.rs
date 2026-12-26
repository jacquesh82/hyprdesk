//! Couleurs de HyprDisk : la palette publiée par `hyprdesk-theme-engine`
//! (lue par `hyprdesk-theme-client`), sinon un thème sombre par défaut.

use hyprdesk_disk::couleurs;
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
    /// Une couleur par type de fichiers.
    pub types: [Color; 7],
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
        let surface = pick("surface", 0x1b2130, 0xf9f8fd);
        let accent = pick("accent", 0xb5a9ff, 0x5e46b0);
        Self {
            fond: pick("bg", 0x121621, 0xf1f0f7),
            surface,
            releve: pick("surface_raised", 0x252c3d, 0xffffff),
            encre,
            discret: pick("fg_muted", 0xaab4cc, 0x5b6076),
            trait_: Color { a: 0.12, ..encre },
            accent,
            succes: pick("success", 0x6fd3a0, 0x1f8a55),
            alerte: pick("warning", 0xf2c46d, 0xa66a00),
            danger: pick("danger", 0xff7b8a, 0xc0303f),
            types: couleurs::types(accent, surface),
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::custom(
            "HyprDisk",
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

    /// Les mêmes couleurs pour le panneau des partitions.
    pub fn partitions(&self) -> hyprdesk_partitions::panneau::Style {
        hyprdesk_partitions::panneau::Style {
            surface: self.surface,
            releve: self.releve,
            encre: self.encre,
            discret: self.discret,
            trait_: self.trait_,
            accent: self.accent,
            alerte: self.alerte,
            danger: self.danger,
            succes: self.succes,
            police: iced::Font::with_name("Mindlog"),
            gras: super::GRAS,
            taille: 14.0,
        }
    }

    /// Un volume presque plein se voit.
    pub fn niveau(&self, part: f32) -> Color {
        match part {
            p if p >= 0.95 => self.danger,
            p if p >= 0.85 => self.alerte,
            _ => self.accent,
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

    /// Lieu, onglet ou nom de dossier : choisi ou non.
    pub fn element(
        &self,
        choisi: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (a, e, r) = (self.accent, self.encre, self.releve);
        move |_, st| {
            let survol = matches!(st, button::Status::Hovered | button::Status::Pressed);
            let fond = match (choisi, survol) {
                (true, _) => Some(Color { a: 0.22, ..a }),
                (false, true) => Some(r),
                (false, false) => None,
            };
            bouton(fond, e, None, st)
        }
    }

    /// Geste ordinaire : un contour.
    pub fn geste(&self) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (e, r, t) = (self.encre, self.releve, self.trait_);
        move |_, st| {
            let fond = if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                Color { a: 0.16, ..e }
            } else {
                r
            };
            bouton(Some(fond), e, Some(t), st)
        }
    }

    /// Geste plein, de la couleur `c`.
    pub fn plein(&self, c: Color) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let f = self.fond;
        move |_, st| {
            let a = match st {
                button::Status::Hovered => 0.85,
                button::Status::Pressed => 0.7,
                _ => 1.0,
            };
            bouton(Some(Color { a, ..c }), f, None, st)
        }
    }

    pub fn champ(&self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + 'static {
        let d = *self;
        move |_, st| text_input::Style {
            background: Background::Color(d.surface),
            border: Border {
                color: if matches!(st, text_input::Status::Focused { .. }) {
                    d.accent
                } else {
                    d.trait_
                },
                width: 1.0,
                radius: 8.0.into(),
            },
            icon: d.discret,
            placeholder: Color {
                a: 0.7,
                ..d.discret
            },
            value: d.encre,
            selection: Color {
                a: 0.35,
                ..d.accent
            },
        }
    }
}

fn bouton(
    fond: Option<Color>,
    texte: Color,
    contour: Option<Color>,
    st: button::Status,
) -> button::Style {
    let terne = if st == button::Status::Disabled {
        0.4
    } else {
        1.0
    };
    let voile = |c: Color| Color {
        a: c.a * terne,
        ..c
    };
    button::Style {
        background: fond.map(|c| Background::Color(voile(c))),
        text_color: voile(texte),
        border: Border {
            color: contour.unwrap_or(Color::TRANSPARENT),
            width: if contour.is_some() { 1.0 } else { 0.0 },
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}
