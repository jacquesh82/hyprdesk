use iced::{
    Color, Font, Length, Pixels, Rectangle, Renderer, Size, Theme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        text::{self, Paragraph as _},
        widget::{Operation, Tree, tree},
    },
    alignment,
    widget::text as widget_text,
};
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

pub struct Filename<'a> {
    name: Cow<'a, str>,
    font: Font,
    size: Pixels,
    color: Color,
    /// Trop long, le texte perd son début plutôt que sa fin.
    end: bool,
}

#[derive(Default)]
struct State {
    name: String,
    width: f32,
    paragraph: Paragraph,
}

impl<'a> Filename<'a> {
    pub fn new(name: impl Into<Cow<'a, str>>, font: Font, size: f32, color: Color) -> Self {
        Self {
            name: name.into(),
            font,
            size: Pixels(size),
            color,
            end: false,
        }
    }

    /// Garde la fin du texte quand il se coupe : un chemin.
    pub fn keep_end(mut self) -> Self {
        self.end = true;
        self
    }

    fn paragraph(&self, content: &str) -> Paragraph {
        Paragraph::with_text(text::Text {
            content,
            bounds: Size::INFINITE,
            size: self.size,
            line_height: text::LineHeight::default(),
            font: self.font,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        })
    }

    fn fitted(&self, width: f32) -> Paragraph {
        let full = self.paragraph(&self.name);
        if full.min_width() <= width {
            return full;
        }

        let mut fitted = self.paragraph("…");
        if fitted.min_width() > width {
            return self.paragraph("");
        }
        let mut label = String::with_capacity(self.name.len() + "…".len());
        let boundaries: Vec<_> = self.name.grapheme_indices(true).map(|(at, _)| at).collect();
        let mut lo = 1;
        let mut hi = boundaries.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            label.clear();
            // `mid` : combien de lettres restent.
            if self.end {
                label.push('…');
                label.push_str(&self.name[boundaries[boundaries.len() - mid]..]);
            } else {
                label.push_str(&self.name[..boundaries[mid]]);
                label.push('…');
            }
            let candidate = self.paragraph(&label);
            if candidate.min_width() <= width {
                fitted = candidate;
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        fitted
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Filename<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        layout::sized(limits, Length::Fill, Length::Shrink, |limits| {
            let width = limits.max().width;
            if state.width != width
                || state.name != self.name.as_ref()
                || state.paragraph.font() != self.font
                || state.paragraph.size() != self.size
            {
                self.name.as_ref().clone_into(&mut state.name);
                state.width = width;
                state.paragraph = self.fitted(width);
            }
            state.paragraph.min_bounds()
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if let Some(clip) = bounds.intersection(viewport) {
            let state = tree.state.downcast_ref::<State>();
            widget_text::draw(
                renderer,
                style,
                bounds,
                &state.paragraph,
                widget_text::Style {
                    color: Some(self.color),
                },
                &clip,
            );
        }
    }

    fn operate(
        &mut self,
        _: &mut Tree,
        layout: Layout<'_>,
        _: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.text(None, layout.bounds(), &self.name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_measured_width_without_breaking_graphemes() {
        let text = "Cafe\u{301} 🧑‍💻 — justificatif de déplacement.pdf";
        let filename = Filename::new(text, Font::DEFAULT, 16., Color::WHITE);
        let width = filename.paragraph("Cafe\u{301}…").min_width() + 0.1;
        let fitted = filename.fitted(width);
        assert!(fitted.min_width() <= width);
        assert_eq!(fitted.buffer().lines[0].text(), "Cafe\u{301}…");

        let path = Filename::new("~/a/b/cafe\u{301}", Font::DEFAULT, 16., Color::WHITE).keep_end();
        let width = path.paragraph("…/cafe\u{301}").min_width() + 0.1;
        assert_eq!(path.fitted(width).buffer().lines[0].text(), "…/cafe\u{301}");

        let full = filename.fitted(filename.paragraph(text).min_width());
        assert_eq!(full.buffer().lines[0].text(), text);
        assert_eq!(filename.fitted(0.).min_width(), 0.);
    }
}
