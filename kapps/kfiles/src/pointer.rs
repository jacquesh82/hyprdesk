//! Le pointeur à l'échelle de la fenêtre : où tombe un clic droit (menu
//! contextuel), où part et où va un glissé (glisser-déposer).
//!
//! `mouse_area` ne donne pas ces positions, et suivre chaque mouvement du
//! pointeur rebâtirait la vue sans cesse. `Pointer` enveloppe la fenêtre
//! entière et publie, en coordonnées de la fenêtre :
//! - les appuis (droit et gauche), avant que le contenu ne les traite : le
//!   message de l'élément cliqué arrive après, la position est déjà connue ;
//! - les mouvements, seulement quand `tracking` le demande (un glissé est en
//!   cours) ;
//! - le relâchement gauche, après le contenu : une cible de dépôt passe
//!   avant la fin du glissé.
//!
//! Aucun événement n'est capturé : le contenu les reçoit comme avant.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

#[derive(Debug, Clone, Copy)]
pub enum PointerEvent {
    RightPress(Point),
    LeftPress(Point),
    Move(Point),
    LeftRelease,
}

pub struct Pointer<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    on_event: Box<dyn Fn(PointerEvent) -> Message + 'a>,
    tracking: bool,
}

pub fn pointer<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    on_event: impl Fn(PointerEvent) -> Message + 'a,
) -> Pointer<'a, Message, Theme, Renderer> {
    Pointer {
        content: content.into(),
        on_event: Box::new(on_event),
        tracking: false,
    }
}

impl<Message, Theme, Renderer> Pointer<'_, Message, Theme, Renderer> {
    /// Publie aussi les mouvements du pointeur.
    pub fn tracking(mut self, tracking: bool) -> Self {
        self.tracking = tracking;
        self
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Pointer<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
{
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
        let before = match (event, cursor.position()) {
            (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)), Some(at)) => {
                Some(PointerEvent::RightPress(at))
            }
            (Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), Some(at)) => {
                Some(PointerEvent::LeftPress(at))
            }
            (Event::Mouse(mouse::Event::CursorMoved { position }), _) if self.tracking => {
                Some(PointerEvent::Move(*position))
            }
            _ => None,
        };
        if let Some(event) = before {
            shell.publish((self.on_event)(event));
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
        if let Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) = event {
            shell.publish((self.on_event)(PointerEvent::LeftRelease));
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

impl<'a, Message, Theme, Renderer> From<Pointer<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(pointer: Pointer<'a, Message, Theme, Renderer>) -> Self {
        Element::new(pointer)
    }
}
