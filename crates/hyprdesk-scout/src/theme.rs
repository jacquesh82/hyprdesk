use crate::config::{Appearance, Settings};
use hyprdesk_theme_client::Palette;
use iced::{Background, Border, Color, Theme, theme};

#[derive(Clone, Copy)]
pub struct Design {
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub accent: Color,
    pub selection: Color,
    pub danger: Color,
    pub success: Color,
    pub dark: bool,
}

impl Design {
    pub fn new(settings: &Settings, palette: Option<&Palette>) -> Self {
        let palette = palette.filter(|_| settings.appearance == Appearance::Hyprdesk);
        let dark = palette.map_or(settings.appearance != Appearance::Light, Palette::is_dark);
        let pick = |name, dark_hex, light_hex| {
            palette
                .and_then(|p| p.slot(name))
                .map(|p| Color::from_rgb8(p.r, p.g, p.b))
                .unwrap_or_else(|| rgb(if dark { dark_hex } else { light_hex }))
        };
        let background = pick("bg", 0x121621, 0xf1f0f7);
        let surface = pick("surface", 0x1b2130, 0xf9f8fd);
        let raised = pick("surface_raised", 0x252c3d, 0xffffff);
        let ink = readable(
            pick("fg", 0xf2f4fc, 0x232336),
            [background, surface, raised],
        );
        let muted = readable(
            pick("fg_muted", 0xaab4cc, 0x5b6076),
            [background, surface, raised],
        );
        let accent = settings
            .accent
            .as_deref()
            .and_then(|value| {
                let hex = value.strip_prefix('#')?;
                if hex.len() != 6 {
                    return None;
                }
                u32::from_str_radix(hex, 16).ok().map(rgb)
            })
            .unwrap_or_else(|| pick("accent", 0xb5a9ff, 0x5e46b0));
        let accent = readable(accent, [background, surface, raised]);
        Self {
            background,
            surface,
            raised,
            ink,
            muted,
            accent,
            dark,
            line: mix(surface, muted, 0.28),
            selection: mix(surface, accent, 0.21),
            danger: readable(
                pick("danger", 0xff9eaa, 0xa11b3a),
                [background, surface, raised],
            ),
            success: readable(
                pick("success", 0x89d9ab, 0x247044),
                [background, surface, raised],
            ),
        }
    }

    pub fn border(self, radius: f32) -> Border {
        Border {
            radius: radius.into(),
            width: 1.,
            color: self.line,
        }
    }
}

pub fn theme(d: Design) -> Theme {
    Theme::custom(
        "HyprFiles",
        theme::Palette {
            background: d.background,
            text: d.ink,
            primary: d.accent,
            success: d.success,
            danger: d.danger,
            warning: rgb(if d.dark { 0xffc77d } else { 0x805012 }),
        },
    )
}

pub fn mix(a: Color, b: Color, amount: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * amount,
        a.g + (b.g - a.g) * amount,
        a.b + (b.b - a.b) * amount,
    )
}

fn readable(color: Color, surfaces: [Color; 3]) -> Color {
    let worst = |color| {
        surfaces
            .iter()
            .map(|surface| contrast(color, *surface))
            .fold(f32::INFINITY, f32::min)
    };
    let best = if worst(Color::WHITE) >= worst(Color::BLACK) {
        Color::WHITE
    } else {
        Color::BLACK
    };
    (0..=20)
        .map(|step| mix(color, best, step as f32 / 20.))
        .find(|color| worst(*color) >= 4.5)
        .unwrap_or(best)
}

pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = |color: Color| {
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn fill(color: Color) -> Option<Background> {
    Some(Background::Color(color))
}
