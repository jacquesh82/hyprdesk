//! Zoom des vues : taille des icônes (grille), des lignes (liste,
//! colonnes), et image agrandie (galerie, Coup d'œil).

use crate::model::Mode;
use iced::{
    Point,
    mouse::ScrollDelta,
    widget::{
        Id,
        scrollable::{RelativeOffset, Viewport},
    },
};
use std::ops::RangeInclusive;

/// Icônes de la grille, en px : au plus la taille où celles du thème sont
/// rendues.
pub const ICON: RangeInclusive<f32> = 32. ..=192.;
pub const ICON_DEFAULT: f32 = 56.;
const ICON_STEPS: &[f32] = &[32., 40., 48., 56., 64., 80., 96., 112., 128., 160., 192.];

/// Icônes des lignes de la liste et des colonnes, en px.
pub const ROW: RangeInclusive<f32> = 16. ..=64.;
pub const ROW_DEFAULT: f32 = 21.;
const ROW_STEPS: &[f32] = &[16., 21., 26., 32., 40., 48., 64.];

/// Image agrandie ; 1 : ajustée à sa place.
pub const PICTURE: RangeInclusive<f32> = 1. ..=8.;
const PICTURE_STEPS: &[f32] = &[1., 1.25, 1.5, 2., 2.5, 3., 4., 5., 6., 8.];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    /// D'un cran, vers plus grand (> 0) ou plus petit.
    Step(i32),
    Reset,
    /// Curseur de la barre d'état.
    Set(f32),
    Wheel(ScrollDelta),
}

/// Ce que règle le zoom dans une vue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    Icon,
    Row,
    Picture,
}

impl Scale {
    pub fn of(mode: Mode) -> Self {
        match mode {
            Mode::Icons => Self::Icon,
            Mode::List | Mode::Columns => Self::Row,
            Mode::Gallery => Self::Picture,
        }
    }

    pub fn range(self) -> RangeInclusive<f32> {
        match self {
            Self::Icon => ICON,
            Self::Row => ROW,
            Self::Picture => PICTURE,
        }
    }

    pub fn default(self) -> f32 {
        match self {
            Self::Icon => ICON_DEFAULT,
            Self::Row => ROW_DEFAULT,
            Self::Picture => 1.,
        }
    }

    fn steps(self) -> &'static [f32] {
        match self {
            Self::Icon => ICON_STEPS,
            Self::Row => ROW_STEPS,
            Self::Picture => PICTURE_STEPS,
        }
    }

    /// La valeur après `zoom` ; `wheel` garde la fraction de cran que la
    /// molette ou le pavé tactile n'a pas encore faite.
    pub fn apply(self, value: f32, zoom: Zoom, wheel: &mut f32) -> f32 {
        let count = match zoom {
            Zoom::Reset => return self.default(),
            Zoom::Set(value) => return value.clamp(*self.range().start(), *self.range().end()),
            Zoom::Step(count) => count,
            Zoom::Wheel(delta) => {
                let turned = match delta {
                    ScrollDelta::Lines { y, .. } => y,
                    ScrollDelta::Pixels { y, .. } => y / 40.,
                };
                // Sens inverse : ce qui restait de l'autre sens ne compte plus.
                if turned * *wheel < 0. {
                    *wheel = 0.;
                }
                *wheel += turned;
                let whole = wheel.trunc();
                *wheel -= whole;
                whole as i32
            }
        };
        let mut value = value;
        for _ in 0..count.unsigned_abs().min(20) {
            let next = if count > 0 {
                self.steps().iter().find(|step| **step > value + 0.01)
            } else {
                self.steps().iter().rfind(|step| **step < value - 0.01)
            };
            let Some(next) = next else { break };
            value = *next;
        }
        value
    }
}

/// Une image qu'on agrandit et qu'on déplace au glissé (MLG-605).
#[derive(Debug, Clone)]
pub struct Magnifier {
    pub zoom: f32,
    /// Zone défilante de l'image agrandie.
    pub scroll: Id,
    /// Dernière position du pointeur sur l'image, et celle d'où le glissé
    /// repart s'il est en cours.
    cursor: Point,
    pan: Option<Point>,
    /// Point de l'image au milieu de la vue, et taille de l'image en vues,
    /// sur chaque axe.
    center: (f32, f32),
    extent: (f32, f32),
    /// Taille du contenu à la dernière mesure.
    content: (f32, f32),
    wheel: f32,
}

impl Default for Magnifier {
    fn default() -> Self {
        Self {
            zoom: 1.,
            scroll: Id::unique(),
            cursor: Point::ORIGIN,
            pan: None,
            center: (0.5, 0.5),
            extent: (1., 1.),
            content: (0., 0.),
            wheel: 0.,
        }
    }
}

impl Magnifier {
    /// Change d'échelle ; rend où défiler pour garder le milieu de la vue.
    pub fn zoom(&mut self, zoom: Zoom) -> Option<RelativeOffset> {
        let before = self.zoom;
        self.zoom = Scale::Picture.apply(before, zoom, &mut self.wheel);
        if self.zoom <= 1. {
            *self = Self {
                scroll: self.scroll.clone(),
                wheel: self.wheel,
                ..Self::default()
            };
            return None;
        }
        if self.zoom == before {
            return None;
        }
        let grow = self.zoom / before;
        self.extent = (self.extent.0 * grow, self.extent.1 * grow);
        let at = |center: f32, extent: f32| {
            if extent <= 1. {
                0.5
            } else {
                ((center * extent - 0.5) / (extent - 1.)).clamp(0., 1.)
            }
        };
        Some(RelativeOffset {
            x: at(self.center.0, self.extent.0),
            y: at(self.center.1, self.extent.1),
        })
    }

    pub fn scrolled(&mut self, view: Viewport) {
        let (offset, bounds, content) =
            (view.absolute_offset(), view.bounds(), view.content_bounds());
        self.measured(
            (offset.x, offset.y),
            (bounds.width, bounds.height),
            (content.width, content.height),
        );
    }

    fn measured(&mut self, offset: (f32, f32), bounds: (f32, f32), content: (f32, f32)) {
        // Première mesure après un zoom : la vue n'a pas encore défilé là où
        // `zoom` l'envoie, le milieu demandé reste le bon.
        let resized =
            (content.0 - self.content.0).abs() > 0.5 || (content.1 - self.content.1).abs() > 0.5;
        self.content = content;
        let axis = |offset: f32, bounds: f32, content: f32| {
            let content = content.max(1.);
            (
                ((offset + bounds / 2.) / content).clamp(0., 1.),
                content / bounds.max(1.),
            )
        };
        let x = axis(offset.0, bounds.0, content.0);
        let y = axis(offset.1, bounds.1, content.1);
        if !resized {
            self.center = (x.0, y.0);
        }
        self.extent = (x.1, y.1);
    }

    pub fn grab(&mut self) {
        self.pan = Some(self.cursor);
    }

    pub fn release(&mut self) {
        self.pan = None;
    }

    pub fn grabbed(&self) -> bool {
        self.pan.is_some()
    }

    /// Le pointeur a bougé ; pendant un glissé, de combien défiler : l'image
    /// suit la main, à l'opposé du défilement.
    pub fn moved(&mut self, to: Point) -> Option<(f32, f32)> {
        self.cursor = to;
        let from = self.pan?;
        self.pan = Some(to);
        Some((from.x - to.x, from.y - to.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(y: f32) -> Zoom {
        Zoom::Wheel(ScrollDelta::Lines { x: 0., y })
    }

    #[test]
    fn crans_et_bornes() {
        let mut wheel = 0.;
        for scale in [Scale::Icon, Scale::Row, Scale::Picture] {
            let (low, high) = (*scale.range().start(), *scale.range().end());
            assert_eq!(scale.apply(low, Zoom::Step(20), &mut wheel), high);
            assert_eq!(scale.apply(high, Zoom::Step(-20), &mut wheel), low);
            assert_eq!(scale.apply(high, Zoom::Step(1), &mut wheel), high);
            assert_eq!(scale.apply(high, Zoom::Reset, &mut wheel), scale.default());
            assert_eq!(scale.apply(low, Zoom::Set(9999.), &mut wheel), high);
            assert!(scale.steps().contains(&scale.default()));
            // D'une valeur du curseur entre deux crans : le cran voisin.
            let between = (scale.steps()[1] + scale.steps()[2]) / 2.;
            assert_eq!(
                scale.apply(between, Zoom::Step(1), &mut wheel),
                scale.steps()[2]
            );
            assert_eq!(
                scale.apply(between, Zoom::Step(-1), &mut wheel),
                scale.steps()[1]
            );
        }
    }

    #[test]
    fn la_molette_fine_cumule() {
        let mut wheel = 0.;
        let icon = Scale::Icon;
        assert_eq!(icon.apply(56., lines(0.5), &mut wheel), 56.);
        assert_eq!(icon.apply(56., lines(0.5), &mut wheel), 64.);
        // Changer de sens repart de zéro.
        assert_eq!(icon.apply(56., lines(0.9), &mut wheel), 56.);
        assert_eq!(icon.apply(56., lines(-1.), &mut wheel), 48.);
        assert_eq!(wheel, 0.);
    }

    #[test]
    fn le_milieu_de_l_image_reste() {
        let mut look = Magnifier::default();
        let at = look.zoom(Zoom::Set(2.)).unwrap();
        assert_eq!((at.x, at.y), (0.5, 0.5));
        // Mesure d'avant le défilement demandé : elle ne décentre pas.
        look.measured((0., 0.), (100., 100.), (200., 200.));
        assert_eq!(look.center, (0.5, 0.5));
        // Vue de 100 sur une image de 200, tout à gauche et en bas.
        look.measured((0., 100.), (100., 100.), (200., 200.));
        let at = look.zoom(Zoom::Set(4.)).unwrap();
        // Le point à 25 % (50 px) est à 100 px sur 400 : défiler de 50 sur 300.
        assert!((at.x - 50. / 300.).abs() < 1e-4, "{at:?}");
        assert!((at.y - 250. / 300.).abs() < 1e-4, "{at:?}");
        assert!(look.zoom(Zoom::Reset).is_none());
        assert_eq!(look.center, (0.5, 0.5));
    }
}
