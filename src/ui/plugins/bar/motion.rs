//! Mouvement local de la barre : dessin et redessins uniquement pendant le geste.
//! Positions sur les ressorts de `wonderful_iced` (un geste repris en route
//! garde sa vitesse), opacités en fondu.
//! Les dispositions et les boîtes de clic ne suivent jamais les transformations.
use std::time::{Duration, Instant};

use iced::advanced::{
    Clipboard, Layout, Renderer, Shell, Widget, layout, mouse, renderer,
    widget::{Tree, tree},
};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Transformation, Vector};
use wonderful_iced::motion::{Pace, Spring};

use crate::ui::{Fade, Msg};

/// Hauteur de la montée d'une touche soulevée (style Graphite), en pixels.
pub(in crate::ui) const LIFT_PX: f32 = 4.0;
/// Fraction de la montée au survol d'une touche inactive.
const HOVER_LIFT: f32 = 0.25;

/// Aspect de la capsule qui suit le module survolé.
/// Rayon d'une touche de rail et de sa capsule glissante : un rectangle
/// arrondi, comme les capsules des modules — jamais un rond, même sur une
/// touche carrée (espace de travail à un chiffre).
pub(in crate::ui) fn key_radius(height: f32) -> f32 {
    (height * 0.32).min(crate::ui::design::SMALL_RADIUS)
}

#[derive(Clone, Copy)]
pub(in crate::ui) enum RailLook {
    /// Capsule remplie (Continuité).
    Fill(Color),
}

pub(in crate::ui) fn anchor<'a>(
    content: impl Into<Element<'a, Msg>>,
    bar: iced::window::Id,
    key: String,
    duration: Duration,
) -> Element<'a, Msg> {
    // Les menus (`menus`) : chaque titre a sa propre pression, pas la rangée.
    let press = !matches!(
        key.as_str(),
        "window" | "workspaces" | "tray" | "desktop" | "menus"
    );
    Element::new(Motion {
        content: content.into(),
        anchor: Some((bar, key)),
        rail: None,
        press,
        lift: None,
        raised: false,
        ink: Color::TRANSPARENT,
        duration,
        inert: false,
        transform: None,
    })
}

pub(in crate::ui) fn press<'a>(
    content: impl Into<Element<'a, Msg>>,
    duration: Duration,
) -> Element<'a, Msg> {
    Element::new(Motion {
        content: content.into(),
        anchor: None,
        rail: None,
        press: true,
        lift: None,
        raised: false,
        ink: Color::TRANSPARENT,
        duration,
        inert: false,
        transform: None,
    })
}

pub(in crate::ui) fn rail<'a>(
    content: impl Into<Element<'a, Msg>>,
    selected: Option<usize>,
    eligible: Vec<bool>,
    look: RailLook,
    duration: Duration,
) -> Element<'a, Msg> {
    Element::new(Motion {
        content: content.into(),
        anchor: None,
        rail: Some((selected, eligible, look)),
        press: false,
        lift: None,
        raised: false,
        ink: Color::TRANSPARENT,
        duration,
        inert: false,
        transform: None,
    })
}

/// Touche soulevée (Graphite) : monte quand elle devient active ou survolée,
/// redescend sinon ; l'ancienne touche part de la hauteur affichée, sans
/// rejouer les transitions intermédiaires. Les boîtes de clic ne bougent pas.
pub(in crate::ui) fn lift<'a>(
    content: impl Into<Element<'a, Msg>>,
    raised: bool,
    ink: Color,
    duration: Duration,
) -> Element<'a, Msg> {
    Element::new(Motion {
        content: content.into(),
        anchor: None,
        rail: None,
        press: true,
        lift: Some(duration),
        raised,
        ink,
        duration,
        inert: false,
        transform: None,
    })
}

pub(in crate::ui) fn inert<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    Element::new(Motion {
        content: content.into(),
        anchor: None,
        rail: None,
        press: false,
        lift: None,
        raised: false,
        ink: Color::TRANSPARENT,
        duration: Duration::ZERO,
        inert: true,
        transform: None,
    })
}

pub(in crate::ui) fn surface<'a>(
    content: impl Into<Element<'a, Msg>>,
    scale: f32,
    offset: Vector,
    pivot: iced::Point,
) -> Element<'a, Msg> {
    Element::new(Motion {
        content: content.into(),
        anchor: None,
        rail: None,
        press: false,
        lift: None,
        raised: false,
        ink: Color::TRANSPARENT,
        duration: Duration::ZERO,
        inert: false,
        transform: Some((scale, offset, pivot)),
    })
}

/// Pixels par unité de ressort : il s'arrête à un millième d'unité, soit un
/// dixième de pixel. Compté en pixels, il redessinerait la barre pour rien.
const UNIT: f32 = 100.0;

/// Allure d'un ressort qui dure `share` fois `duration` ; immédiate sans
/// mouvement ou en mouvement réduit.
fn pace(duration: Duration, share: f32, bounce: f32) -> Pace {
    Pace {
        duration: duration.mul_f32(share),
        bounce,
    }
    .effective()
}

/// Les deux bords de la capsule sur un axe. Celui de devant part plus vite :
/// elle s'étire en route comme une goutte, puis se rassemble.
#[derive(Clone, Copy, Debug)]
struct Span {
    near: Spring,
    far: Spring,
}

impl Span {
    fn rest(at: f32, length: f32) -> Self {
        Self {
            near: Spring::rest(at / UNIT),
            far: Spring::rest((at + length) / UNIT),
        }
    }

    fn retarget(&mut self, at: f32, length: f32, now: Instant, duration: Duration) {
        let (near, far) = (at / UNIT, (at + length) / UNIT);
        let lead = pace(duration, 0.9, 0.15);
        let follow = pace(duration, 1.4, 0.1);
        let forward = near > self.near.target();
        self.near
            .retarget(near, if forward { follow } else { lead }, now);
        self.far
            .retarget(far, if forward { lead } else { follow }, now);
    }

    /// Début et longueur, en pixels.
    fn value(&self, now: Instant) -> (f32, f32) {
        let (near, far) = (self.near.value(now), self.far.value(now));
        (near * UNIT, ((far - near) * UNIT).max(0.0))
    }

    fn done(&self, now: Instant) -> bool {
        self.near.done(now) && self.far.done(now)
    }
}

/// Course de la capsule vers `to`.
#[derive(Clone, Copy, Debug)]
struct Travel {
    to: Rectangle,
    x: Span,
    y: Span,
}

impl Travel {
    fn rest(to: Rectangle) -> Self {
        Self {
            to,
            x: Span::rest(to.x, to.width),
            y: Span::rest(to.y, to.height),
        }
    }

    fn retarget(&mut self, to: Rectangle, now: Instant, duration: Duration) {
        self.to = to;
        self.x.retarget(to.x, to.width, now, duration);
        self.y.retarget(to.y, to.height, now, duration);
    }

    fn value(&self, now: Instant) -> Rectangle {
        if self.done(now) {
            return self.to;
        }
        let ((x, width), (y, height)) = (self.x.value(now), self.y.value(now));
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    fn done(&self, now: Instant) -> bool {
        self.x.done(now) && self.y.done(now)
    }
}

#[derive(Default)]
struct State {
    anchor: Option<(iced::window::Id, String, Rectangle)>,
    travel: Option<Travel>,
    visibility: Option<Fade>,
    press: Option<Spring>,
    lift: Option<Spring>,
}

impl State {
    fn retarget(&mut self, target: Option<Rectangle>, now: Instant, duration: Duration) {
        if let Some(to) = target
            && self.travel.is_none_or(|t| t.to != to)
        {
            // Invisible, elle naît sur place au lieu de traverser la barre.
            let hidden = self
                .visibility
                .is_none_or(|f| f.to == 0.0 && f.value(now) <= 0.0);
            match &mut self.travel {
                Some(travel) if !hidden => travel.retarget(to, now, duration),
                travel => *travel = Some(Travel::rest(to)),
            }
        }
        let to = if target.is_some() { 1.0 } else { 0.0 };
        if self.visibility.is_none_or(|f| f.to != to) {
            self.visibility = Some(Fade {
                from: self.visibility.map_or(0.0, |f| f.value(now)),
                to,
                start: now,
                dur: duration.min(Duration::from_millis(100)),
            });
        }
    }

    fn animating(&self, now: Instant) -> bool {
        self.visibility.is_some_and(|f| !f.done(now))
            || self.press.is_some_and(|f| !f.done(now))
            || self.lift.is_some_and(|f| !f.done(now))
            || self.travel.is_some_and(|t| !t.done(now))
    }

    /// Recible la montée de la touche : elle part toujours de la hauteur
    /// affichée, les changements rapides convergent sans rejouer les étapes.
    fn retarget_lift(&mut self, to: f32, now: Instant, dur: Duration) {
        let lift = self.lift.get_or_insert_with(|| Spring::rest(0.0));
        if lift.target() != to {
            lift.retarget(to, pace(dur, 1.0, 0.2), now);
        }
    }

    /// L'appui s'enfonce net ; relâché, il revient avec un léger rebond.
    fn retarget_press(&mut self, to: f32, now: Instant, dur: Duration) {
        let press = self.press.get_or_insert_with(|| Spring::rest(0.0));
        if press.target() != to {
            let (share, bounce) = if to > 0.0 { (1.0, 0.0) } else { (1.8, 0.35) };
            press.retarget(to, pace(dur, share, bounce), now);
        }
    }
}

struct Motion<'a> {
    content: Element<'a, Msg>,
    anchor: Option<(iced::window::Id, String)>,
    rail: Option<(Option<usize>, Vec<bool>, RailLook)>,
    press: bool,
    /// Touche soulevée : la durée de sa montée (`None` : sans lift).
    lift: Option<Duration>,
    /// La touche est la clé de l'espace actif.
    raised: bool,
    /// Encre du reflet d'arête d'une touche soulevée.
    ink: Color,
    duration: Duration,
    inert: bool,
    transform: Option<(f32, Vector, iced::Point)>,
}

impl Widget<Msg, iced::Theme, iced::Renderer> for Motion<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        if self.inert {
            return;
        }
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        if self.inert {
            return;
        }
        let now = Instant::now();
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        if let Some((bar, key)) = &self.anchor {
            let value = (*bar, key.clone(), bounds);
            if state.anchor.as_ref() != Some(&value) {
                state.anchor = Some(value);
                shell.publish(Msg::BarAnchor(*bar, key.clone(), bounds));
            }
        }
        if let Some((selected, eligible, _)) = &self.rail {
            let target = layout.children().enumerate().find_map(|(i, child)| {
                let b = child.bounds();
                let active = selected.map_or_else(
                    || eligible.get(i).copied().unwrap_or(false) && cursor.is_over(b),
                    |s| i == s,
                );
                (active && b.width > 0.0 && b.intersects(viewport))
                    .then_some(b - Vector::new(bounds.x, bounds.y))
            });
            state.retarget(target, now, self.duration);
        }
        if self.press {
            let to = match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    if cursor.is_over(bounds) =>
                {
                    Some(1.0)
                }
                Event::Mouse(
                    mouse::Event::ButtonReleased(mouse::Button::Left) | mouse::Event::CursorLeft,
                )
                | Event::Window(iced::window::Event::Unfocused) => Some(0.0),
                Event::Mouse(mouse::Event::CursorMoved { .. }) if !cursor.is_over(bounds) => {
                    Some(0.0)
                }
                _ => None,
            };
            if let Some(to) = to {
                state.retarget_press(to, now, self.duration.min(Duration::from_millis(90)));
            }
        }
        if let Some(dur) = self.lift {
            // Cible : la touche active est soulevée, une touche survolée monte
            // d'un pixel ; sinon elle reste gravée au niveau de la surface.
            let hovered = !matches!(cursor, mouse::Cursor::Unavailable) && cursor.is_over(bounds);
            let to = if self.raised {
                1.0
            } else if hovered {
                HOVER_LIFT
            } else {
                0.0
            };
            state.retarget_lift(to, now, dur);
        }
        if state.animating(now) && bounds.intersects(viewport) {
            shell.request_redraw();
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.inert {
            return mouse::Interaction::default();
        }
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        if let Some((_, _, look)) = self.rail
            && let Some(travel) = state.travel
        {
            let rect = if self.duration.is_zero() {
                travel.to
            } else {
                travel.value(now)
            } + Vector::new(layout.bounds().x, layout.bounds().y);
            let visibility = state.visibility.map_or(0.0, |f| {
                if self.duration.is_zero() {
                    f.to
                } else {
                    f.value(now)
                }
            });
            let radius = key_radius(rect.height);
            match look {
                RailLook::Fill(fill) => renderer.fill_quad(
                    renderer::Quad {
                        bounds: rect,
                        border: Border::default().rounded(radius),
                        ..Default::default()
                    },
                    Color {
                        a: fill.a * visibility,
                        ..fill
                    },
                ),
            }
        }
        let press = state.press.map_or(0.0, |f| {
            if self.duration.is_zero() {
                0.0
            } else {
                f.value(now)
            }
        });
        let lift = self.lift.map_or(0.0, |_| {
            state.lift.map_or(0.0, |f| {
                if self.duration.is_zero() {
                    f.target()
                } else {
                    f.value(now)
                }
            })
        });
        let b = layout.bounds();
        if lift > 0.0 {
            let radius = crate::ui::design::SMALL_RADIUS.min(b.height / 2.0);
            // Le creux laissé au sol par la touche soulevée.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: b.x + 2.5,
                        y: b.y + 2.5,
                        width: (b.width - 5.0).max(0.0),
                        height: (b.height - 5.0).max(0.0),
                    },
                    border: Border::default().rounded(radius),
                    ..Default::default()
                },
                Color::from_rgba(0.0, 0.0, 0.0, 0.10 * lift),
            );
            // Ombre courte portée sous la touche, entre elle et la surface.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: b.x + 2.0,
                        y: b.y - LIFT_PX * lift + 2.0,
                        width: (b.width - 4.0).max(0.0),
                        height: (b.height - 4.0).max(0.0),
                    },
                    border: Border::default().rounded(radius),
                    shadow: iced::Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.30 * lift),
                        offset: Vector::new(0.0, 2.0),
                        blur_radius: 5.0,
                    },
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
        let (scale, offset, pivot) =
            self.transform
                .unwrap_or((1.0, Vector::ZERO, iced::Point::new(0.5, 0.5)));
        let center = iced::Point::new(b.x + b.width * pivot.x, b.y + b.height * pivot.y);
        // La touche soulevée monte ; l'appui l'enfonce d'un pixel.
        let sink = if self.lift.is_some() { press } else { 0.0 };
        let ty = -LIFT_PX * lift + sink;
        let transform = Transformation::translate(center.x + offset.x, center.y + offset.y + ty)
            * Transformation::scale(scale * (1.0 - 0.03 * press))
            * Transformation::translate(-center.x, -center.y);
        renderer.with_transformation(transform, |renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        });
        if lift > 0.0 {
            // Reflet fin sur l'arête de la touche soulevée.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: b.x + 2.0,
                        y: b.y - LIFT_PX * lift,
                        width: (b.width - 4.0).max(0.0),
                        height: 1.0,
                    },
                    ..Default::default()
                },
                Color {
                    a: (0.12 + 0.30 * lift) * self.ink.a,
                    ..self.ink
                },
            );
        }
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Msg, iced::Theme, iced::Renderer>> {
        if self.inert {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Point;

    const DUR: Duration = Duration::from_millis(180);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Une touche de 28 px, à `x`.
    fn key(x: f32) -> Rectangle {
        Rectangle::new(Point::new(x, 0.0), Size::new(28.0, 28.0))
    }

    #[test]
    fn la_capsule_reprend_sa_course_sans_saut_et_s_arrete() {
        let now = Instant::now();
        let mut s = State::default();
        s.retarget(Some(key(0.0)), now, DUR);
        s.retarget(Some(key(100.0)), now + ms(200), DUR);
        let half = now + ms(260);
        let (before, speed) = (
            s.travel.unwrap().value(half),
            s.travel.unwrap().x.far.sample(half).1,
        );
        assert!(before.x > 0.0 && before.x < 100.0, "{before:?}");
        // Reprise en route : même place, même vitesse.
        s.retarget(Some(key(200.0)), half, DUR);
        let after = s.travel.unwrap().value(half);
        assert!((after.x - before.x).abs() < 0.01 && (after.width - before.width).abs() < 0.01);
        assert!((s.travel.unwrap().x.far.sample(half).1 - speed).abs() < 0.01);
        // Plus aucun redessin une demi-seconde après, exactement à sa place.
        assert!(!s.animating(half + ms(600)));
        assert_eq!(s.travel.unwrap().value(half + ms(600)), key(200.0));
        s.retarget(None, half + ms(600), DUR);
        assert_eq!(s.visibility.unwrap().to, 0.0);
        assert!(!s.animating(half + ms(900)));
    }

    #[test]
    fn la_capsule_s_etire_vers_sa_cible_dans_les_deux_sens() {
        for (from, to) in [(0.0, 100.0), (100.0, 0.0)] {
            let now = Instant::now();
            let mut s = State::default();
            s.retarget(Some(key(from)), now, DUR);
            s.retarget(Some(key(to)), now + ms(200), DUR);
            let travel = s.travel.unwrap();
            assert!(travel.value(now + ms(260)).width > 32.0, "{from} vers {to}");
            for n in 0..700 {
                let r = travel.value(now + ms(200 + n));
                assert!(r.width > 20.0, "écrasée à {n} ms : {r:?}");
                assert!(
                    r.x > -4.0 && r.x + r.width < 132.0,
                    "sortie à {n} ms : {r:?}"
                );
                assert_eq!(r.height, 28.0);
            }
        }
    }

    #[test]
    fn la_capsule_disparue_renait_sous_le_pointeur() {
        let now = Instant::now();
        let mut s = State::default();
        s.retarget(Some(key(0.0)), now, DUR);
        s.retarget(None, now + ms(300), DUR);
        s.retarget(Some(key(900.0)), now + ms(900), DUR);
        assert_eq!(s.travel.unwrap().value(now + ms(900)), key(900.0));
    }

    #[test]
    fn no_motion_uses_the_target_immediately() {
        let now = Instant::now();
        let mut s = State::default();
        s.retarget(Some(key(24.0)), now, Duration::ZERO);
        s.retarget(Some(key(90.0)), now, Duration::ZERO);
        s.retarget_press(1.0, now, Duration::ZERO);
        assert_eq!(s.travel.unwrap().value(now), key(90.0));
        assert_eq!(s.visibility.unwrap().value(now), 1.0);
        assert!(!s.animating(now));
    }

    #[test]
    fn la_touche_redescend_de_sa_hauteur_affichee() {
        let now = Instant::now();
        let dur = ms(170);
        let mut s = State::default();
        s.retarget_lift(1.0, now, dur);
        let half = now + ms(60);
        let visible = s.lift.unwrap().value(half);
        assert!(visible > 0.1 && visible < 1.0);
        // La redescente part de la hauteur affichée.
        s.retarget_lift(0.0, half, dur);
        assert!((s.lift.unwrap().value(half) - visible).abs() < 1e-4);
        assert_eq!(s.lift.unwrap().target(), 0.0);
        // Sans mouvement : la touche saute à sa hauteur cible.
        s.retarget_lift(1.0, half, Duration::ZERO);
        assert_eq!(s.lift.unwrap().value(half), 1.0);
    }

    #[test]
    fn l_appui_revient_et_s_arrete() {
        let now = Instant::now();
        let mut s = State::default();
        s.retarget_press(1.0, now, ms(90));
        assert!(s.press.unwrap().value(now + ms(90)) > 0.9);
        s.retarget_press(0.0, now + ms(90), ms(90));
        assert!(!s.animating(now + ms(700)));
        assert_eq!(s.press.unwrap().value(now + ms(700)), 0.0);
    }
}
