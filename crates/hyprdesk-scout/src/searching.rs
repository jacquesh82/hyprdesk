//! Animation d'une recherche en cours : une loupe survole de petites fiches,
//! qui se soulèvent et s'éclairent à son passage. En petit ([`dots`]), trois
//! points quand des résultats sont déjà affichés.
//!
//! Le widget demande lui-même ses images : la vue n'est pas rebâtie, et rien
//! ne tourne une fois la recherche finie.

use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{
    Background, Border, Color, Element, Event, Length, Point, Rectangle, Shadow, Size, Vector,
    window,
};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(33);
/// Une réponse plus rapide n'affiche rien : pas de clignotement.
const DELAY: f32 = 0.15;
const FADE: f32 = 0.25;

const COLUMNS: usize = 5;
const ROWS: usize = 3;
const CARD: Size = Size::new(20., 25.);
const GAP: Vector = Vector::new(18., 15.);
const MARGIN: f32 = 18.;
const LENS: f32 = 19.;

#[derive(Clone, Copy)]
pub struct Colors {
    pub ink: Color,
    pub accent: Color,
}

pub struct Searching {
    colors: Colors,
    small: bool,
}

pub fn lens(colors: Colors) -> Searching {
    Searching {
        colors,
        small: false,
    }
}

pub fn dots(colors: Colors) -> Searching {
    Searching {
        colors,
        small: true,
    }
}

struct State {
    start: Instant,
    now: Instant,
}

fn alpha(color: Color, opacity: f32) -> Color {
    Color {
        a: color.a * opacity.clamp(0., 1.),
        ..color
    }
}

fn mix(from: Color, to: Color, part: f32) -> Color {
    let blend = |a: f32, b: f32| a + (b - a) * part;
    Color {
        r: blend(from.r, to.r),
        g: blend(from.g, to.g),
        b: blend(from.b, to.b),
        a: blend(from.a, to.a),
    }
}

/// Centre de la loupe à `time` secondes, dans un cadre de taille `size` : une
/// courbe qui ne se referme pas et passe par toutes les fiches.
fn lens_at(time: f32, size: Size) -> Point {
    let turn = time * 1.5;
    Point::new(
        size.width / 2. + (size.width / 2. - LENS - 8.) * turn.sin(),
        size.height / 2. + (size.height / 2. - LENS - 10.) * (turn * 1.62 + 0.6).sin(),
    )
}

/// Éclat d'une fiche selon sa distance à la loupe : 1 dessous, 0 au loin.
fn glow(distance: f32) -> f32 {
    let part = (1. - distance / (LENS * 2.1)).clamp(0., 1.);
    part * part * (3. - 2. * part)
}

impl Searching {
    fn size(&self) -> Size {
        if self.small {
            return Size::new(26., 12.);
        }
        Size::new(
            COLUMNS as f32 * CARD.width + (COLUMNS - 1) as f32 * GAP.x + 2. * MARGIN,
            ROWS as f32 * CARD.height + (ROWS - 1) as f32 * GAP.y + 2. * MARGIN,
        )
    }
}

fn quad<Renderer: renderer::Renderer>(
    renderer: &mut Renderer,
    bounds: Rectangle,
    radius: f32,
    fill: Color,
    line: Option<(Color, f32)>,
) {
    let (color, width) = line.unwrap_or((Color::TRANSPARENT, 0.));
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border {
                color,
                width,
                radius: radius.into(),
            },
            shadow: Shadow::default(),
            snap: false,
        },
        Background::Color(fill),
    );
}

fn disc(center: Point, radius: f32) -> Rectangle {
    Rectangle::new(
        Point::new(center.x - radius, center.y - radius),
        Size::new(2. * radius, 2. * radius),
    )
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Searching
where
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let now = Instant::now();
        tree::State::new(State { start: now, now })
    }

    fn size(&self) -> Size<Length> {
        let size = Searching::size(self);
        Size::new(Length::Fixed(size.width), Length::Fixed(size.height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = Searching::size(self);
        layout::atomic(limits, size.width, size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            tree.state.downcast_mut::<State>().now = *now;
            shell.request_redraw_at(*now + FRAME);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let time = state
            .now
            .saturating_duration_since(state.start)
            .as_secs_f32();
        let shown = ((time - DELAY) / FADE).clamp(0., 1.);
        if shown == 0. {
            return;
        }
        let Colors { ink, accent } = self.colors;
        let bounds = layout.bounds();
        let origin = Vector::new(bounds.x, bounds.y);
        if self.small {
            for index in 0..3 {
                let wave = ((time * 5. - index as f32 * 0.8).sin() + 1.) / 2.;
                let center = Point::new(4. + index as f32 * 9., 7. - 2. * wave) + origin;
                let color = alpha(accent, shown * (0.35 + 0.65 * wave));
                quad(renderer, disc(center, 2.5), 2.5, color, None);
            }
            return;
        }
        let lens = lens_at(time, bounds.size()) + origin;
        for index in 0..COLUMNS * ROWS {
            let (column, row) = ((index % COLUMNS) as f32, (index / COLUMNS) as f32);
            let center = Point::new(
                MARGIN + CARD.width / 2. + column * (CARD.width + GAP.x),
                MARGIN + CARD.height / 2. + row * (CARD.height + GAP.y),
            ) + origin;
            let glow = glow(center.distance(lens));
            let scale = 1. + 0.22 * glow;
            let size = Size::new(CARD.width * scale, CARD.height * scale);
            let corner = Point::new(
                center.x - size.width / 2.,
                center.y - size.height / 2. - 3. * glow,
            );
            let color = mix(ink, accent, glow);
            quad(
                renderer,
                Rectangle::new(corner, size),
                4. * scale,
                alpha(color, shown * (0.06 + 0.2 * glow)),
                Some((alpha(color, shown * (0.22 + 0.7 * glow)), 1.2)),
            );
            // Les lignes de texte de la fiche.
            for (line, part) in [1., 0.75, 0.9].into_iter().enumerate() {
                let bar = Rectangle::new(
                    corner + Vector::new(4.5 * scale, (6.5 + 5. * line as f32) * scale),
                    Size::new((CARD.width - 9.) * scale * part, 1.6 * scale),
                );
                quad(
                    renderer,
                    bar,
                    0.8,
                    alpha(color, shown * (0.2 + 0.6 * glow)),
                    None,
                );
            }
        }
        // Le manche : des disques serrés, un rectangle ne se tourne pas.
        let slope = std::f32::consts::FRAC_1_SQRT_2;
        for step in 0..14 {
            let reach = LENS + 1. + step as f32;
            let center = lens + Vector::new(reach * slope, reach * slope);
            quad(renderer, disc(center, 2.6), 2.6, alpha(accent, shown), None);
        }
        quad(
            renderer,
            disc(lens, LENS),
            LENS,
            alpha(accent, 0.12 * shown),
            Some((alpha(accent, shown), 3.)),
        );
    }
}

impl<'a, Message, Theme, Renderer> From<Searching> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(searching: Searching) -> Self {
        Element::new(searching)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lens_stays_in_its_frame_and_lights_every_card() {
        let size = Searching::size(&lens(Colors {
            ink: Color::WHITE,
            accent: Color::WHITE,
        }));
        let mut lit = [0f32; COLUMNS * ROWS];
        for step in 0..600 {
            let at = lens_at(step as f32 / 30., size);
            assert!(at.x >= LENS && at.x + LENS <= size.width);
            assert!(at.y >= LENS && at.y + LENS <= size.height);
            for (index, best) in lit.iter_mut().enumerate() {
                let center = Point::new(
                    MARGIN + CARD.width / 2. + (index % COLUMNS) as f32 * (CARD.width + GAP.x),
                    MARGIN + CARD.height / 2. + (index / COLUMNS) as f32 * (CARD.height + GAP.y),
                );
                *best = best.max(glow(center.distance(at)));
            }
        }
        assert!(lit.iter().all(|best| *best > 0.2), "{lit:?}");
    }
}
