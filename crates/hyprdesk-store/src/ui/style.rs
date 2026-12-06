//! Couleurs de HyprStore : la palette publiée par `hyprdesk-theme-engine`
//! (lue par `hyprdesk-theme-client`, suivie en direct), sinon les jetons de
//! la spécification (§4.2), clairs ou sombres.

use hyprdesk_store::config::Theme as Choix;
use hyprdesk_theme_client::Palette;
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Theme};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Design {
    pub sombre: bool,
    pub fond: Color,
    pub surface: Color,
    pub releve: Color,
    pub encre: Color,
    pub discret: Color,
    pub trait_: Color,
    pub accent: Color,
    /// Texte posé sur l'accent.
    pub sur_accent: Color,
    pub succes: Color,
    pub alerte: Color,
    pub danger: Color,
}

fn rgb(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Luminance relative (WCAG).
fn luminance(c: Color) -> f32 {
    let l = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
}

/// Rapport de contraste WCAG entre deux couleurs.
pub fn contraste(a: Color, b: Color) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Design {
    /// `choix` : réglage `ui.theme` ; `System` suit la palette de hyprdesk,
    /// sombre sans elle.
    pub fn new(p: Option<&Palette>, choix: Choix) -> Self {
        let sombre = match choix {
            Choix::Dark => true,
            Choix::Light => false,
            Choix::System => p.is_none_or(Palette::is_dark),
        };
        // La palette ne sert que si son mode est celui retenu.
        let p = p.filter(|p| p.is_dark() == sombre);
        let pick = |n: &str, d: u32, l: u32| {
            p.and_then(|p| p.slot(n))
                .map(|c| Color::from_rgb8(c.r, c.g, c.b))
                .unwrap_or_else(|| rgb(if sombre { d } else { l }))
        };
        let encre = pick("fg", 0xf1f3f8, 0x171b25);
        let accent = pick("accent", 0x8bb5ff, 0x245dc8);
        let fond = pick("bg", 0x111318, 0xf5f6f8);
        // Texte sur l'accent : celui de la palette, sinon le plus lisible
        // des deux extrêmes.
        let sur_accent = p
            .and_then(|p| p.slot("accent_fg"))
            .map(|c| Color::from_rgb8(c.r, c.g, c.b))
            .unwrap_or(
                if contraste(accent, Color::WHITE) >= contraste(accent, rgb(0x111318)) {
                    Color::WHITE
                } else {
                    rgb(0x111318)
                },
            );
        Self {
            sombre,
            fond,
            surface: pick("surface", 0x191c23, 0xffffff),
            releve: pick("surface_raised", 0x222631, 0xeef0f4),
            encre,
            discret: pick("fg_muted", 0xabb3c2, 0x505966),
            trait_: pick("border", 0x343a46, 0xdce0e7),
            accent,
            sur_accent,
            succes: pick("success", 0x77d4a3, 0x176b45),
            alerte: pick("warning", 0xffc477, 0x92510b),
            danger: pick("danger", 0xff8794, 0xb42333),
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::custom(
            "HyprStore",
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

    /// Navigation latérale : fond légèrement différencié du contenu.
    pub fn navigation(&self) -> impl Fn(&Theme) -> container::Style + 'static {
        let s = self.surface;
        move |_| container::Style {
            background: Some(Background::Color(s)),
            ..Default::default()
        }
    }

    /// Bandeau d'état en bas de fenêtre.
    pub fn bandeau(&self) -> impl Fn(&Theme) -> container::Style + 'static {
        let (s, d) = (self.surface, self.discret);
        move |_| container::Style {
            background: Some(Background::Color(s)),
            text_color: Some(d),
            ..Default::default()
        }
    }

    /// Carte d'application.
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

    /// Squelette de chargement.
    pub fn squelette(&self) -> impl Fn(&Theme) -> container::Style + 'static {
        let r = self.releve;
        move |_| container::Style {
            background: Some(Background::Color(r)),
            border: Border {
                radius: 8.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Message qui demande une action (back-end absent, démonstration).
    pub fn avis(&self, c: Color) -> impl Fn(&Theme) -> container::Style + 'static {
        let e = self.encre;
        move |_| container::Style {
            background: Some(Background::Color(Color { a: 0.14, ..c })),
            border: Border {
                color: Color { a: 0.55, ..c },
                width: 1.0,
                radius: 10.0.into(),
            },
            text_color: Some(e),
            ..Default::default()
        }
    }

    /// Pastille (source, état).
    pub fn pastille(&self, c: Color) -> impl Fn(&Theme) -> container::Style + 'static {
        move |_| container::Style {
            background: Some(Background::Color(Color { a: 0.16, ..c })),
            border: Border {
                radius: 999.0.into(),
                ..Default::default()
            },
            text_color: Some(c),
            ..Default::default()
        }
    }

    /// Entrée de la navigation : choisie ou non. Le choix se lit aussi au
    /// texte (gras) et au liseré, pas seulement à la couleur.
    pub fn entree(
        &self,
        choisie: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (a, e, r) = (self.accent, self.encre, self.releve);
        move |_, st| {
            let fond = if choisie {
                Some(Background::Color(Color { a: 0.20, ..a }))
            } else if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                Some(Background::Color(r))
            } else {
                None
            };
            button::Style {
                background: fond,
                text_color: e,
                border: Border {
                    color: if choisie { a } else { Color::TRANSPARENT },
                    width: if choisie { 1.0 } else { 0.0 },
                    radius: 8.0.into(),
                },
                ..Default::default()
            }
        }
    }

    /// Puce de filtre (catégories).
    pub fn puce(
        &self,
        choisie: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let (a, sa, e, t, r) = (
            self.accent,
            self.sur_accent,
            self.encre,
            self.trait_,
            self.releve,
        );
        move |_, st| button::Style {
            background: Some(Background::Color(if choisie {
                a
            } else if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                r
            } else {
                Color::TRANSPARENT
            })),
            text_color: if choisie { sa } else { e },
            border: Border {
                color: if choisie { a } else { t },
                width: 1.0,
                radius: 999.0.into(),
            },
            ..Default::default()
        }
    }

    /// Champ de recherche : liseré d'accent quand il a le focus.
    pub fn recherche(&self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + 'static {
        let (s, t, a, e, d) = (
            self.releve,
            self.trait_,
            self.accent,
            self.encre,
            self.discret,
        );
        move |_, st| text_input::Style {
            background: Background::Color(s),
            border: Border {
                color: if matches!(st, text_input::Status::Focused { .. }) {
                    a
                } else {
                    t
                },
                width: if matches!(st, text_input::Status::Focused { .. }) {
                    2.0
                } else {
                    1.0
                },
                radius: 10.0.into(),
            },
            icon: d,
            placeholder: d,
            value: e,
            selection: Color { a: 0.35, ..a },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Jetons de repli : contrastes WCAG AA du texte, clair et sombre.
    #[test]
    fn contrastes_des_jetons_de_repli() {
        for choix in [Choix::Light, Choix::Dark] {
            let d = Design::new(None, choix);
            assert!(contraste(d.encre, d.fond) >= 4.5, "{choix:?} texte/fond");
            assert!(
                contraste(d.encre, d.surface) >= 4.5,
                "{choix:?} texte/surface"
            );
            assert!(
                contraste(d.discret, d.fond) >= 4.5,
                "{choix:?} discret/fond"
            );
            assert!(
                contraste(d.discret, d.surface) >= 4.5,
                "{choix:?} discret/surface"
            );
            assert!(
                contraste(d.sur_accent, d.accent) >= 4.5,
                "{choix:?} texte sur accent"
            );
        }
        assert!(Design::new(None, Choix::System).sombre);
        assert!(!Design::new(None, Choix::Light).sombre);
    }
}
