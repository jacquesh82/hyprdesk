//! Rectangle de sélection (« lasso ») sur la grille et la liste.
//!
//! `Lasso` enveloppe le contenu défilant d'une vue : ses coordonnées sont
//! celles du contenu, défilement compris, et l'application en déduit les
//! éléments couverts par le seul calcul du pas (grille ou liste). Un appui
//! gauche sur le fond (pas sur un élément, qui se glisse) ouvre le lasso ;
//! il s'active après quelques pixels de glissé, publie son rectangle à chaque
//! mouvement, puis une dernière fois au relâchement. Un simple clic sur le
//! fond publie `on_click` (vider la sélection).

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Background, Border, Color, Element, Event, Length, Point, Rectangle, Size, Vector};

/// Glissé minimal avant d'ouvrir le lasso : un clic tremblé reste un clic.
const THRESHOLD: f32 = 4.;

pub struct Lasso<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    on_select: Box<dyn Fn(Rectangle, bool) -> Message + 'a>,
    on_click: Option<Message>,
    color: Color,
}

pub fn lasso<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    on_select: impl Fn(Rectangle, bool) -> Message + 'a,
) -> Lasso<'a, Message, Theme, Renderer> {
    Lasso {
        content: content.into(),
        on_select: Box::new(on_select),
        on_click: None,
        color: Color::from_rgb(0.4, 0.6, 1.),
    }
}

impl<Message, Theme, Renderer> Lasso<'_, Message, Theme, Renderer> {
    pub fn on_click(mut self, message: Message) -> Self {
        self.on_click = Some(message);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

#[derive(Default)]
struct State {
    /// Point d'appui, en coordonnées du contenu.
    start: Option<Point>,
    /// Dernière position connue du pointeur.
    current: Point,
    active: bool,
}

impl State {
    fn rectangle(&self) -> Option<Rectangle> {
        let start = self.start?;
        let (x, y) = (start.x.min(self.current.x), start.y.min(self.current.y));
        Some(Rectangle {
            x,
            y,
            width: (start.x - self.current.x).abs(),
            height: (start.y - self.current.y).abs(),
        })
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Lasso<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
    Message: Clone,
{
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
        renderer: &Renderer,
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
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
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
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let dragging = tree.state.downcast_ref::<State>().start.is_some();
        // Pendant un glissé, le lasso garde la main : les éléments survolés
        // ne réagissent pas.
        if !dragging {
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
            // Un appui pris par un élément lui revient : il le sélectionne
            // et peut le glisser (glisser-déposer), le lasso n'en part pas.
            if shell.is_event_captured() {
                return;
            }
        }
        let bounds = layout.bounds();
        let local = |point: Point| Point::new(point.x - bounds.x, point.y - bounds.y);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(position) = cursor.position_over(bounds) {
                    state.start = Some(local(position));
                    state.current = local(position);
                    state.active = false;
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.start.is_some() => {
                if let Some(position) = cursor.position() {
                    state.current = local(position);
                }
                if let (Some(start), false) = (state.start, state.active) {
                    state.active = start.distance(state.current) >= THRESHOLD;
                }
                if state.active
                    && let Some(rectangle) = state.rectangle()
                {
                    shell.publish((self.on_select)(rectangle, false));
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.start.is_some() =>
            {
                if state.active {
                    if let Some(rectangle) = state.rectangle() {
                        shell.publish((self.on_select)(rectangle, true));
                    }
                } else if let Some(message) = &self.on_click {
                    shell.publish(message.clone());
                }
                *state = State::default();
                shell.request_redraw();
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().active {
            return mouse::Interaction::Crosshair;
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
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<State>();
        let Some(rectangle) = state.rectangle().filter(|_| state.active) else {
            return;
        };
        let bounds = layout.bounds();
        let rectangle = Rectangle {
            x: rectangle.x + bounds.x,
            y: rectangle.y + bounds.y,
            ..rectangle
        };
        let Some(visible) = rectangle.intersection(&bounds) else {
            return;
        };
        // Couche à part : au-dessus des textes et des vignettes.
        renderer.with_layer(*viewport, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: visible,
                    border: Border {
                        color: self.color,
                        width: 1.,
                        radius: 3.0.into(),
                    },
                    ..renderer::Quad::default()
                },
                Background::Color(Color {
                    a: 0.16,
                    ..self.color
                }),
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Lasso<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a + Clone,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(lasso: Lasso<'a, Message, Theme, Renderer>) -> Self {
        Element::new(lasso)
    }
}
