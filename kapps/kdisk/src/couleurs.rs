//! Couleurs des graphiques, tirées de l'accent et du fond du thème, en OKLCH
//! (OkLab, Björn Ottosson) : mêmes clartés d'une teinte à l'autre.

use iced::Color;

/// La couleur du `i`-ième sous-dossier direct au niveau `niveau` (1 : le
/// sous-dossier lui-même) : teinte tournant de l'angle d'or à partir de
/// l'accent, plus sombre à chaque niveau ; lisible sur le fond (2:1).
pub fn branche(i: usize, niveau: usize, accent: Color, fond: Color) -> Color {
    let (_, _, h) = vers_oklch(accent);
    let base = if vers_oklch(fond).0 < 0.5 { 0.78 } else { 0.70 };
    let l = (base - 0.07 * niveau.saturating_sub(1) as f32).clamp(0.35, 0.9);
    let c = 0.14 - 0.01 * niveau.min(4) as f32;
    lisible(l, c, h + 137.508 * i as f32, fond, 2.0)
}

/// Une couleur par type de fichiers : l'accent, cinq teintes réparties
/// autour, et un gris pour « Autres » ; lisibles sur le fond (3:1).
pub fn types(accent: Color, fond: Color) -> [Color; 7] {
    let (l, c, h) = vers_oklch(accent);
    let (l, c) = (l.clamp(0.55, 0.82), c.clamp(0.10, 0.16));
    std::array::from_fn(|i| match i {
        6 => lisible(0.6, 0.0, 0.0, fond, 3.0),
        _ => lisible(l, c, h + 60.0 * i as f32, fond, 3.0),
    })
}

/// La clarté s'éloigne de celle du fond jusqu'au contraste demandé.
fn lisible(l: f32, c: f32, h: f32, fond: Color, min: f32) -> Color {
    let sens = if luminance(fond) < 0.18 { 0.02 } else { -0.02 };
    (0..50)
        .map(|k| de_oklch((l + sens * k as f32).clamp(0.0, 1.0), c, h))
        .find(|x| contraste(*x, fond) >= min)
        .unwrap_or_else(|| de_oklch(l, c, h))
}

fn luminance(c: Color) -> f32 {
    let [r, g, b, _] = c.into_linear();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contraste(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// (clarté, chroma, teinte en degrés).
fn vers_oklch(c: Color) -> (f32, f32, f32) {
    let [r, g, b, _] = c.into_linear();
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        a.hypot(b),
        b.atan2(a).to_degrees(),
    )
}

fn de_oklch(l: f32, c: f32, h: f32) -> Color {
    let (b, a) = h.to_radians().sin_cos();
    let (a, b) = (a * c, b * c);
    let x = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let y = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let s = |v: f32| v.clamp(0.0, 1.0);
    Color::from_linear_rgba(
        s(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z),
        s(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z),
        s(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z),
        1.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_et_retour() {
        let c = Color::from_rgb8(0x7a, 0xa2, 0xf7);
        let (l, ch, h) = vers_oklch(c);
        let d = de_oklch(l, ch, h);
        for (a, b) in [(c.r, d.r), (c.g, d.g), (c.b, d.b)] {
            assert!((a - b).abs() < 0.01, "{c:?} {d:?}");
        }
    }

    #[test]
    fn distinctes_et_lisibles() {
        for (accent, fond) in [(0xb5a9ff, 0x121621), (0x5e46b0, 0xf1f0f7)] {
            let rgb = |v: u32| Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8);
            let (accent, fond) = (rgb(accent), rgb(fond));
            let t = types(accent, fond);
            for (i, c) in t.iter().enumerate() {
                assert!(contraste(*c, fond) >= 3.0, "type {i} sur {fond:?}");
                assert!(t[i + 1..].iter().all(|d| d != c));
            }
            for i in 0..8 {
                for n in 1..=5 {
                    assert!(contraste(branche(i, n, accent, fond), fond) >= 2.0);
                }
            }
            let b = |i, n| branche(i, n, accent, fond);
            assert!(b(0, 1) != b(1, 1) && b(0, 1) != b(0, 2));
        }
    }
}
