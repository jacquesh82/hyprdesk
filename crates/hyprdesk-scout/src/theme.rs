use crate::config::{Appearance, Settings};
use hyprdesk_theme_client::{Palette, desktop::Preferences};
use iced::{Background, Border, Color, Font, Theme, font, theme};

#[derive(Clone, Copy)]
pub struct Design {
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub accent: Color,
    pub warning: Color,
    pub typography: Typography,
    pub selection: Color,
    pub danger: Color,
    pub success: Color,
    pub dark: bool,
}

impl Design {
    pub fn new(
        settings: &Settings,
        palette: Option<&Palette>,
        desktop: Option<&Preferences>,
    ) -> Self {
        let typography = Typography::new(settings, palette, desktop);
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
            line: palette
                .and_then(|p| p.slot("border"))
                .map_or_else(|| mix(surface, muted, 0.28), |c| composite(surface, c)),
            selection: palette.and_then(|p| p.slot("accent_muted")).map_or_else(
                || mix(surface, accent, 0.21),
                |c| {
                    let selected = composite(surface, c);
                    if contrast(selected, ink) >= 4.5 {
                        selected
                    } else {
                        mix(surface, accent, 0.12)
                    }
                },
            ),
            warning: readable(
                pick("warning", 0xffc77d, 0x805012),
                [background, surface, raised],
            ),
            typography,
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

#[derive(Clone, Copy)]
pub struct Typography {
    pub body: Font,
    pub title: Font,
    pub mono: Font,
    pub body_size: f32,
    pub caption_size: f32,
    pub title_size: f32,
}

impl Typography {
    fn new(settings: &Settings, palette: Option<&Palette>, desktop: Option<&Preferences>) -> Self {
        let follows = settings.appearance == Appearance::Hyprdesk;
        let palette = palette.filter(|_| follows);
        let desktop = desktop.filter(|_| follows);
        let design = palette.and_then(|p| p.design.as_ref()?.typography.as_ref());
        let fonts = palette.and_then(|p| p.fonts.as_ref());
        let family = desktop
            .and_then(|d| d.font.as_deref())
            .or_else(|| design.and_then(|d| d.family.as_deref()))
            .or_else(|| fonts.and_then(|f| f.family.as_deref()))
            .and_then(intern_font)
            .unwrap_or("Mindlog");
        let mono = design
            .and_then(|d| d.mono_family.as_deref())
            .or_else(|| fonts.and_then(|f| f.mono_family.as_deref()))
            .and_then(intern_font)
            .map_or(Font::MONOSPACE, Font::with_name);
        let factor = settings.text_size / 14. * desktop.map_or(1., |d| d.text_scale);
        let scaled = |size: f32| (size * factor).clamp(10., 36.);
        let body = design
            .and_then(|d| d.body)
            .or_else(|| fonts.and_then(|f| f.size).map(|size| size as f32))
            .unwrap_or(14.);
        Self {
            body: Font {
                weight: weight(design.and_then(|d| d.weight).unwrap_or(400)),
                ..Font::with_name(family)
            },
            title: Font {
                weight: weight(design.and_then(|d| d.title_weight).unwrap_or(600)),
                ..Font::with_name(family)
            },
            mono,
            body_size: scaled(body),
            caption_size: scaled(design.and_then(|d| d.caption).unwrap_or(12.)),
            title_size: scaled(design.and_then(|d| d.title).unwrap_or(17.)),
        }
    }
}

fn composite(background: Color, foreground: hyprdesk_theme_client::Color) -> Color {
    mix(
        background,
        Color::from_rgb8(foreground.r, foreground.g, foreground.b),
        f32::from(foreground.a) / 255.,
    )
}

fn weight(value: u16) -> font::Weight {
    match value {
        0..=150 => font::Weight::Thin,
        151..=250 => font::Weight::ExtraLight,
        251..=350 => font::Weight::Light,
        351..=450 => font::Weight::Normal,
        451..=550 => font::Weight::Medium,
        551..=650 => font::Weight::Semibold,
        651..=750 => font::Weight::Bold,
        751..=850 => font::Weight::ExtraBold,
        _ => font::Weight::Black,
    }
}

fn intern_font(name: &str) -> Option<&'static str> {
    static FONTS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    if name.is_empty() || name.len() > 128 {
        return None;
    }
    let mut fonts = FONTS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(font) = fonts.iter().copied().find(|font| *font == name) {
        return Some(font);
    }
    if fonts.len() >= 64 {
        return None;
    }
    let name = Box::leak(name.to_string().into_boxed_str());
    fonts.push(name);
    Some(name)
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
            warning: d.warning,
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
