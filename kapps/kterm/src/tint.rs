//! Teinte d'un terminal (MLG-767) : une couleur mêlée au fond du terminal
//! et posée sur son onglet, choisie dans le menu de l'onglet, pour le
//! reconnaître d'un coup d'œil. Elle est au terminal : elle le suit quand son
//! onglet est déplacé, détaché ou joint à un autre.

use hyprdesk_i18n::tr;

/// Part de la couleur dans le fond : assez pour distinguer deux terminaux,
/// assez peu pour que le texte garde son contraste (voir les essais).
const SHARE: f32 = 0.16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tint {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
}

impl Tint {
    pub const ALL: [Tint; 8] = [
        Tint::Red,
        Tint::Orange,
        Tint::Yellow,
        Tint::Green,
        Tint::Teal,
        Tint::Blue,
        Tint::Purple,
        Tint::Pink,
    ];

    /// Nom, dans la langue de l'interface.
    pub fn label(self) -> &'static str {
        match self {
            Tint::Red => tr("Rouge"),
            Tint::Orange => tr("Orange"),
            Tint::Yellow => tr("Jaune"),
            Tint::Green => tr("Vert"),
            Tint::Teal => tr("Turquoise"),
            Tint::Blue => tr("Bleu"),
            Tint::Purple => tr("Violet"),
            Tint::Pink => tr("Rose"),
        }
    }

    /// Couleur franche (pastille, trait de l'onglet), en 0xRRGGBB.
    pub fn rgb(self) -> u32 {
        match self {
            Tint::Red => 0xe5484d,
            Tint::Orange => 0xf2802e,
            Tint::Yellow => 0xe6c229,
            Tint::Green => 0x46a758,
            Tint::Teal => 0x1fb5ad,
            Tint::Blue => 0x3e8ef7,
            Tint::Purple => 0x8e5ce6,
            Tint::Pink => 0xe255a1,
        }
    }

    /// Le fond `bg` (0xRRGGBB) une fois teinté.
    pub fn over(self, bg: u32) -> u32 {
        let mix = |shift: u32| {
            let (a, b) = ((bg >> shift) & 0xff, (self.rgb() >> shift) & 0xff);
            let v = a as f32 + (b as f32 - a as f32) * SHARE;
            (v.round() as u32) << shift
        };
        mix(16) | mix(8) | mix(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: u32) -> f64 {
        let f = |shift: u32| {
            let v = ((c >> shift) & 0xff) as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Texte lisible (7:1, niveau AAA) sur chaque teinte, thème sombre et
    /// thème clair.
    #[test]
    fn le_texte_reste_lisible() {
        for (fg, bg) in [(0xe6e6ea, 0x0f0f12), (0xdddddd, 0), (0x1f1f24, 0xfafafa)] {
            for t in Tint::ALL {
                let c = contrast(fg, t.over(bg));
                assert!(c >= 7.0, "{t:?} sur {bg:06x} : {c:.1}");
            }
        }
    }

    /// Chaque teinte change le fond, et deux teintes ne donnent pas le même.
    #[test]
    fn teintes_distinctes() {
        for bg in [0, 0x0f0f12, 0xfafafa] {
            let mut seen: Vec<u32> = Tint::ALL.iter().map(|t| t.over(bg)).collect();
            seen.push(bg);
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), Tint::ALL.len() + 1);
        }
    }
}
