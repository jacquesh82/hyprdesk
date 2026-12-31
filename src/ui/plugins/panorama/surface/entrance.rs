//! Entrées du Panorama, avec `wonderful_iced` : les zones d'une page arrivent
//! l'une après l'autre, un volet glisse depuis son bord, un titre qui change
//! sort d'un flou.
//!
//! Les zones et les volets ne font que se déplacer (`Look` sans fondu, flou ni
//! échelle) : `wonderful_iced` les dessine alors directement. Un fondu les
//! ferait passer par une image, trop lourd pour des courbes redessinées en
//! continu, et iced panique quand un `canvas::Cache` (instruments, relief des
//! boutons) change de moteur de rendu. Le fondu est réservé au texte.

use std::time::Duration;

use iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
    widget::{Operation, Tree, tree},
};
use iced::{Element, Event, Length, Rectangle, Size, Vector};
use wonderful_iced::layer::Look;
use wonderful_iced::motion::Pace;

use crate::ui::Msg;

/// Course d'une zone qui arrive, et retard de chacune sur la précédente.
const RUN: f32 = 56.0;
const STEP: Duration = Duration::from_millis(45);
/// Au-delà, les zones suivantes arrivent ensemble.
const STEPS: u32 = 8;
const WAVE: Pace = Pace::new(460, 0.12);
const SLIDE: Pace = Pace::new(320, 0.0);

/// Contenu décalé de `offset` à son premier affichage, sans fondu.
fn from<'a>(
    content: impl Into<Element<'a, Msg>>,
    offset: Vector,
    pace: Pace,
) -> wonderful_iced::Layer<'a, Msg, iced::Theme, iced::Renderer> {
    wonderful_iced::layer(content)
        .from(Look {
            offset,
            ..Look::PLAIN
        })
        .pace(pace)
}

/// Zone de rang `rank` d'une page : elle arrive après les précédentes, dans le
/// sens où les pages défilent, à chaque nouvelle `key`. `still` : posée tout
/// de suite (mouvement coupé, ou fenêtre vidéo dont le trou ne bouge pas).
pub(super) fn wave<'a>(
    content: impl Into<Element<'a, Msg>>,
    key: String,
    rank: usize,
    landscape: bool,
    still: bool,
) -> Element<'a, Msg> {
    let run = if still { 0.0 } else { RUN };
    let offset = if landscape {
        Vector::new(run, 0.0)
    } else {
        Vector::new(0.0, run)
    };
    let delay = STEP * (rank as u32).min(STEPS);
    keyed(key, from(content, offset, WAVE).delay(delay))
}

/// Volet ou pastille qui glisse depuis `offset` jusqu'à sa place.
pub(super) fn slide<'a>(
    content: impl Into<Element<'a, Msg>>,
    offset: Vector,
    still: bool,
) -> Element<'a, Msg> {
    from(content, if still { Vector::ZERO } else { offset }, SLIDE).into()
}

/// Texte qui sort d'un flou quand `key` change (titre du morceau). Seulement
/// du texte : voir l'en-tête du module.
pub(super) fn title<'a>(content: iced::widget::Text<'a>, key: String) -> Element<'a, Msg> {
    keyed(key, wonderful_iced::appear(content))
}

/// Contenu dont l'état repart de zéro quand `key` change : iced garde l'état
/// d'un widget tant que son type et son rang ne bougent pas, et une entrée ne
/// se jouerait qu'une fois.
fn keyed<'a>(key: String, content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    Element::new(Keyed {
        key,
        content: content.into(),
    })
}

struct Keyed<'a> {
    key: String,
    content: Element<'a, Msg>,
}

struct Key(String);

impl Widget<Msg, iced::Theme, iced::Renderer> for Keyed<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Key>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Key(self.key.clone()))
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let shown = tree.state.downcast_mut::<Key>();
        if shown.0 == self.key {
            tree.diff_children(std::slice::from_ref(&self.content));
        } else {
            shown.0.clone_from(&self.key);
            tree.children = self.children();
        }
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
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
        op: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, op);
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
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, iced::Theme, iced::Renderer>> {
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
    use iced::widget::text_input;

    /// État de `text_input` gardé tant que la clé reste, neuf quand elle change.
    #[test]
    fn a_new_key_starts_the_content_over() {
        type Field =
            text_input::State<<iced::Renderer as iced::advanced::text::Renderer>::Paragraph>;
        let view = |key: &str| keyed(key.into(), text_input("", ""));
        let focused = |tree: &Tree| tree.children[0].state.downcast_ref::<Field>().is_focused();

        let mut tree = Tree::new(view("a"));
        tree.children[0].state.downcast_mut::<Field>().focus();
        tree.diff(view("a"));
        assert!(focused(&tree), "même clé : l'état reste");
        tree.diff(view("b"));
        assert!(!focused(&tree), "autre clé : l'état repart de zéro");
    }
}
