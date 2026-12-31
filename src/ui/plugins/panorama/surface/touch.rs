//! Le doigt sur le Panorama : des prises à sa taille, un survol qui part avec
//! lui, et des points de pages où la page affichée glisse comme une goutte.

use std::time::Instant;

use iced::advanced::{
    Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
    widget::{Operation, Tree, tree},
};
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Vector, touch, window};
use wonderful_iced::motion::{Pace, Spring};

use crate::ui::Msg;

/// Hauteur des points de pages, et largeur de chacun : ils se touchent aussi,
/// mais un glisser fait de même, ils restent sous la cible de 9 mm.
pub(super) const PAGER: f32 = 44.0;

/// Le contenu se tire-t-il sous `p` (curseur, réglette) ? Un geste qui part de
/// là est à lui : ni changement de page, ni appui long.
pub(super) fn grabs(
    content: &Element<'_, Msg>,
    tree: &Tree,
    layout: Layout<'_>,
    p: Point,
    viewport: &Rectangle,
    renderer: &iced::Renderer,
) -> bool {
    matches!(
        content.as_widget().mouse_interaction(
            tree,
            layout,
            mouse::Cursor::Available(p),
            viewport,
            renderer,
        ),
        mouse::Interaction::Grab | mouse::Interaction::Grabbing
    )
}

/// Contenu (curseur, interrupteur, case) qui se prend sur `height` de haut,
/// sans changer de dessin : au-dessus et au-dessous, le doigt compte comme
/// dessus.
pub(super) fn reach<'a>(content: impl Into<Element<'a, Msg>>, height: f32) -> Element<'a, Msg> {
    Element::new(Finger {
        content: content.into(),
        kind: Kind::Reach(height),
    })
}

/// Surface où le survol s'en va avec le doigt : l'hôte garde le pointeur là où
/// il s'est levé, et le dernier bouton touché resterait allumé.
pub(super) fn lifts<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    Element::new(Finger {
        content: content.into(),
        kind: Kind::Lifts,
    })
}

#[derive(Clone, Copy)]
enum Kind {
    Reach(f32),
    Lifts,
}

struct Finger<'a> {
    content: Element<'a, Msg>,
    kind: Kind,
}

#[derive(Default)]
struct State {
    /// Le doigt s'est levé, la souris n'a pas bougé depuis.
    away: bool,
}

/// Le doigt au-dessus ou au-dessous de `inner`, ramené à sa hauteur.
fn onto(cursor: mouse::Cursor, outer: Rectangle, inner: Rectangle) -> mouse::Cursor {
    match cursor.position_over(outer) {
        Some(p) if !inner.contains(p) => {
            mouse::Cursor::Available(Point::new(p.x, inner.center_y()))
        }
        _ => cursor,
    }
}

impl Finger<'_> {
    fn cursor(&self, away: bool, cursor: mouse::Cursor, layout: Layout<'_>) -> mouse::Cursor {
        match self.kind {
            Kind::Lifts if away => mouse::Cursor::Unavailable,
            Kind::Lifts => cursor,
            Kind::Reach(_) => onto(cursor, layout.bounds(), inner(layout).bounds()),
        }
    }
}

fn inner(layout: Layout<'_>) -> Layout<'_> {
    layout.children().next().unwrap_or(layout)
}

impl Widget<Msg, iced::Theme, iced::Renderer> for Finger<'_> {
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
        let size = self.content.as_widget().size();
        match self.kind {
            Kind::Reach(_) => Size::new(size.width, Length::Shrink),
            Kind::Lifts => size,
        }
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = child.size();
        let height = match self.kind {
            Kind::Reach(h) => h.min(limits.max().height).max(size.height),
            Kind::Lifts => size.height,
        };
        let child = child.move_to(Point::new(0.0, (height - size.height) / 2.0));
        layout::Node::with_children(Size::new(size.width, height), vec![child])
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        op: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], inner(layout), renderer, op);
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
        let state = tree.state.downcast_mut::<State>();
        if matches!(
            event,
            Event::Mouse(_) | Event::Touch(touch::Event::FingerPressed { .. })
        ) {
            state.away = false;
        }
        let cursor = self.cursor(state.away, cursor, layout);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            inner(layout),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // Après le contenu : le bouton se déclenche encore sous le doigt.
        if matches!(
            event,
            Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
        ) {
            tree.state.downcast_mut::<State>().away = true;
            shell.request_redraw();
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let away = tree.state.downcast_ref::<State>().away;
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            inner(layout),
            self.cursor(away, cursor, layout),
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
        let away = tree.state.downcast_ref::<State>().away;
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            inner(layout),
            self.cursor(away, cursor, layout),
            viewport,
        );
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            inner(layout),
            renderer,
            viewport,
            translation,
        )
    }
}

/// Points de pages : la page affichée en trait, les autres en point. Le trait
/// s'étire jusqu'à la page choisie puis se ramasse ; un appui y mène. `plate` :
/// fond, pour des points posés sur un contenu.
pub(super) fn dots<'a>(
    n: usize,
    current: usize,
    fg: Color,
    accent: Color,
    plate: Option<Color>,
    go: impl Fn(usize) -> Msg + 'a,
) -> Element<'a, Msg> {
    Element::new(Dots {
        n,
        current,
        fg,
        accent,
        plate,
        go: Box::new(go),
    })
}

/// Le bord qui mène part d'abord, l'autre le rattrape.
const LEAD: Pace = Pace::new(180, 0.0);
const FOLLOW: Pace = Pace::new(340, 0.0);
const DOT: f32 = 10.0;
/// Demi-longueur du trait.
const HALF: f32 = 13.0;

struct Dots<'a> {
    n: usize,
    current: usize,
    fg: Color,
    accent: Color,
    plate: Option<Color>,
    go: Box<dyn Fn(usize) -> Msg + 'a>,
}

struct Slide {
    /// Bords du trait, comptés en pages.
    left: Spring,
    right: Spring,
    /// Point appuyé.
    pressed: Option<usize>,
}

/// Page sous l'abscisse `x` (relative aux points).
fn dot_at(x: f32, n: usize) -> Option<usize> {
    let i = (x / PAGER).floor();
    (i >= 0.0 && i < n as f32).then_some(i as usize)
}

impl Widget<Msg, iced::Theme, iced::Renderer> for Dots<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Slide>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Slide {
            left: Spring::rest(self.current as f32),
            right: Spring::rest(self.current as f32),
            pressed: None,
        })
    }
    fn diff(&self, tree: &mut Tree) {
        let s = tree.state.downcast_mut::<Slide>();
        let to = self.current as f32;
        if s.left.target() != to {
            let (left, right) = if to > s.left.target() {
                (FOLLOW, LEAD)
            } else {
                (LEAD, FOLLOW)
            };
            let now = Instant::now();
            s.left.retarget(to, left.effective(), now);
            s.right.retarget(to, right.effective(), now);
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }
    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.n as f32 * PAGER, PAGER)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _viewport: &Rectangle,
    ) {
        let s = tree.state.downcast_mut::<Slide>();
        let b = layout.bounds();
        let under = cursor
            .position_over(b)
            .and_then(|p| dot_at(p.x - b.x, self.n));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if under.is_some() =>
            {
                s.pressed = under;
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => {
                if let Some(i) = s.pressed.take()
                    && under == Some(i)
                {
                    shell.publish((self.go)(i));
                    shell.capture_event();
                }
            }
            Event::Touch(touch::Event::FingerLost { .. }) => s.pressed = None,
            _ => {}
        }
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        if !s.left.done(now) || !s.right.done(now) {
            shell.request_redraw();
        }
    }
    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let s = tree.state.downcast_ref::<Slide>();
        let now = Instant::now();
        let b = layout.bounds();
        let center = |at: f32| b.x + (at + 0.5) * PAGER;
        let (left, right) = (
            center(s.left.value(now)) - HALF,
            center(s.right.value(now)) + HALF,
        );
        let mut pill = |from: f32, to: f32, height: f32, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: from,
                        y: b.center_y() - height / 2.0,
                        width: to - from,
                        height,
                    },
                    border: Border::default().rounded(height / 2.0),
                    ..Default::default()
                },
                color,
            );
        };
        if let Some(plate) = self.plate {
            pill(b.x, b.x + b.width, DOT * 2.2, plate);
        }
        for i in 0..self.n {
            let c = center(i as f32);
            // Sous le trait, translucide, un point ferait tache.
            if c + DOT / 2.0 < left || c - DOT / 2.0 > right {
                pill(
                    c - DOT / 2.0,
                    c + DOT / 2.0,
                    DOT,
                    Color {
                        a: 0.5 * self.fg.a,
                        ..self.fg
                    },
                );
            }
        }
        pill(left, right, DOT, self.accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_above_the_slider_takes_it() {
        let outer = Rectangle::new(Point::new(10.0, 100.0), Size::new(200.0, 64.0));
        let inner = Rectangle::new(Point::new(10.0, 119.0), Size::new(200.0, 26.0));
        let at = |x, y| onto(mouse::Cursor::Available(Point::new(x, y)), outer, inner).position();
        // Au-dessus et au-dessous : à la même abscisse, sur le curseur.
        assert_eq!(at(50.0, 102.0), Some(Point::new(50.0, 132.0)));
        assert_eq!(at(50.0, 160.0), Some(Point::new(50.0, 132.0)));
        // Dessus, ou dehors : rien ne change.
        assert_eq!(at(50.0, 125.0), Some(Point::new(50.0, 125.0)));
        assert_eq!(at(50.0, 300.0), Some(Point::new(50.0, 300.0)));
    }

    /// Joue un geste du doigt sur `view` (400 × 200) ; les messages publiés, et
    /// ce que le pointeur trouve ensuite là où le doigt s'est levé.
    fn finger(view: Element<'_, Msg>, path: &[Point]) -> (Vec<Msg>, mouse::Interaction) {
        use iced::advanced::renderer::Headless;
        use std::task::{Context, Poll, Waker};
        let new = std::pin::pin!(<iced::Renderer as Headless>::new(
            iced::Font::DEFAULT,
            16.0.into(),
            Some("tiny-skia"),
        ));
        let Poll::Ready(Some(renderer)) = new.poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("no software renderer");
        };
        let size = Size::new(400.0, 200.0);
        let mut view = view;
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        let id = touch::Finger(1);
        let first = path[0];
        let last = path[path.len() - 1];
        let mut events = vec![touch::Event::FingerPressed {
            id,
            position: first,
        }];
        events.extend(
            path[1..]
                .iter()
                .map(|&position| touch::Event::FingerMoved { id, position }),
        );
        events.push(touch::Event::FingerLifted { id, position: last });
        let area = Rectangle::with_size(size);
        let mut sent = Vec::new();
        for event in events {
            let (touch::Event::FingerPressed { position, .. }
            | touch::Event::FingerMoved { position, .. }
            | touch::Event::FingerLifted { position, .. }
            | touch::Event::FingerLost { position, .. }) = event;
            view.as_widget_mut().update(
                &mut tree,
                &Event::Touch(event),
                Layout::new(&node),
                mouse::Cursor::Available(position),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut sent),
                &area,
            );
        }
        let left = view.as_widget().mouse_interaction(
            &tree,
            Layout::new(&node),
            mouse::Cursor::Available(last),
            &area,
            &renderer,
        );
        (sent, left)
    }

    #[test]
    fn a_dragged_slider_does_not_turn_the_page() {
        use super::super::{PMsg, swipe, wrap};
        use iced::widget::{Space, column};
        let page = || {
            let bar = wonderful_iced::slider(0.0..=1.0, 0.0)
                .on_change(|v| wrap(PMsg::Seek(v)))
                .on_release(wrap(PMsg::SeekEnd));
            let content = column![reach(bar, 64.0), Space::new().height(Length::Fill)];
            swipe::swipe(content, swipe::Axis::Horizontal, |d| {
                wrap(PMsg::PlayerPage(d as usize))
            })
            .into()
        };
        let across = |y| [380.0, 300.0, 200.0, 40.0].map(|x| Point::new(x, y));
        let seeks = |sent: &[Msg]| {
            sent.iter()
                .filter(|m| format!("{m:?}").contains("Seek"))
                .count()
        };
        let turns = |sent: &[Msg]| {
            sent.iter()
                .filter(|m| format!("{m:?}").contains("PlayerPage"))
                .count()
        };
        // Pris au ras du haut, hors du dessin du curseur : il se règle.
        let (sent, _) = finger(page(), &across(4.0));
        assert!(seeks(&sent) >= 3 && turns(&sent) == 0, "{sent:?}");
        // À côté : la page tourne.
        let (sent, _) = finger(page(), &across(150.0));
        assert!(seeks(&sent) == 0 && turns(&sent) == 1, "{sent:?}");
    }

    #[test]
    fn a_button_acts_then_goes_out() {
        use super::super::{PMsg, wrap};
        let key = || {
            iced::widget::button(iced::widget::Space::new().width(100).height(60))
                .on_press(wrap(PMsg::Pressed))
        };
        let at = [Point::new(50.0, 30.0)];
        let (sent, left) = finger(lifts(key()), &at);
        assert_eq!(sent.len(), 1);
        assert_eq!(left, mouse::Interaction::None);
        // Sans `lifts`, il resterait survolé.
        assert_ne!(finger(key().into(), &at).1, mouse::Interaction::None);
    }

    #[test]
    fn each_dot_has_its_own_width() {
        assert_eq!(dot_at(0.0, 3), Some(0));
        assert_eq!(dot_at(PAGER * 1.5, 3), Some(1));
        assert_eq!(dot_at(PAGER * 3.0, 3), None);
        assert_eq!(dot_at(-1.0, 3), None);
    }
}
