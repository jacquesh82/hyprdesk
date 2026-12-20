//! Images du protocole graphique de kitty et texte agrandi (OSC 66).
//!
//! Le moteur dit quoi montrer et où ; ici, les pixels deviennent des
//! textures iced, gardées tant que la révision de l'image ne change pas.

use crate::{Metrics, TerminalView, cell_colors};
use hyprterm_vt::graphics::{ImageId, ImagePixels, ImagePlacement, PixelRect};
use hyprterm_vt::multicell::TextBlock;
use iced::advanced::Renderer as _;
use iced::advanced::graphics::core::Bytes;
use iced::advanced::image::{FilterMethod, Handle, Image, Renderer as _};
use iced::advanced::renderer::Quad;
use iced::advanced::text::{self, Renderer as _};
use iced::font::{Style as FontStyle, Weight};
use iced::{Color, Font, Pixels, Point, Rectangle, Size};
use std::collections::{HashMap, HashSet};

/// Au-delà, iced envoie la texture à la carte dans un autre fil et ne dessine
/// rien en attendant : une animation clignoterait. L'image est donc coupée
/// en bandes plus petites.
const BAND: usize = 2 * 1024 * 1024 - 4;

/// Bande d'une image : sa première ligne de pixels, leur nombre, la texture.
#[derive(Debug, Clone)]
struct Band {
    top: u32,
    rows: u32,
    handle: Handle,
}

#[derive(Debug)]
struct Texture {
    revision: u64,
    width: u32,
    height: u32,
    bands: Vec<Band>,
}

/// Textures des images montrées.
#[derive(Debug, Default)]
pub(crate) struct Textures(HashMap<ImageId, Texture>);

/// Pixels partagés avec le moteur, sans copie.
struct Shared(std::sync::Arc<[u8]>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Lignes de pixels par bande.
fn band_rows(width: u32) -> u32 {
    ((BAND / (width.max(1) as usize * 4)) as u32).max(1)
}

fn bands(p: &ImagePixels) -> Vec<Band> {
    let all = Bytes::from_owner(Shared(p.rgba.clone()));
    let line = p.width as usize * 4;
    let step = band_rows(p.width);
    (0..p.height)
        .step_by(step as usize)
        .map(|top| {
            let rows = step.min(p.height - top);
            let bytes = all.slice(top as usize * line..(top + rows) as usize * line);
            Band {
                top,
                rows,
                handle: Handle::from_rgba(p.width, rows, bytes),
            }
        })
        .collect()
}

impl Textures {
    /// Ne garde que les images encore montrées.
    pub(crate) fn keep(&mut self, shown: &[ImagePlacement]) {
        if !self.0.is_empty() {
            let shown: HashSet<ImageId> = shown.iter().map(|p| p.image).collect();
            self.0.retain(|id, _| shown.contains(id));
        }
    }
}

/// Place de l'image entière, d'après ce que montre `source` dans `dest`.
fn whole(source: PixelRect, dest: PixelRect, width: u32, height: u32) -> PixelRect {
    let (sx, sy) = (dest.width / source.width, dest.height / source.height);
    PixelRect {
        x: dest.x - source.x * sx,
        y: dest.y - source.y * sy,
        width: width as f32 * sx,
        height: height as f32 * sy,
    }
}

impl<Message> TerminalView<'_, Message> {
    /// Dessine les images `shown`, rognées à `clip`.
    pub(crate) fn draw_images<'p>(
        &self,
        textures: &mut Textures,
        renderer: &mut iced::Renderer,
        origin: Point,
        clip: Rectangle,
        shown: impl Iterator<Item = &'p ImagePlacement>,
    ) {
        for p in shown {
            if p.source.width <= 0.0 || p.source.height <= 0.0 {
                continue;
            }
            let visible = Rectangle::new(
                Point::new(origin.x + p.dest.x, origin.y + p.dest.y),
                Size::new(p.dest.width, p.dest.height),
            )
            .intersection(&clip);
            let Some(visible) = visible else { continue };
            if textures
                .0
                .get(&p.image)
                .is_none_or(|t| t.revision != p.revision)
            {
                let Some(px) = self.screen.image_pixels(p.image) else {
                    continue;
                };
                if px.width == 0 || px.rgba.len() < px.width as usize * px.height as usize * 4 {
                    continue;
                }
                textures.0.insert(
                    p.image,
                    Texture {
                        revision: p.revision,
                        width: px.width,
                        height: px.height,
                        bands: bands(&px),
                    },
                );
            }
            let t = &textures.0[&p.image];
            let full = whole(p.source, p.dest, t.width, t.height);
            let sy = full.height / t.height as f32;
            // À sa taille : pixel pour pixel. Agrandie ou réduite : lissée.
            let exact = (full.width - t.width as f32).abs() < 0.5 && (sy - 1.0).abs() < 0.001;
            for b in &t.bands {
                let bounds = Rectangle::new(
                    Point::new(origin.x + full.x, origin.y + full.y + b.top as f32 * sy),
                    Size::new(full.width, b.rows as f32 * sy),
                );
                if bounds.intersection(&visible).is_none() {
                    continue;
                }
                renderer.draw_image(
                    Image::new(b.handle.clone())
                        .filter_method(if exact {
                            FilterMethod::Nearest
                        } else {
                            FilterMethod::Linear
                        })
                        .snap(true),
                    bounds,
                    visible,
                );
            }
        }
    }

    /// Texte agrandi, réduit ou aligné dans son bloc. `selected` : la cellule
    /// (ligne, colonne) est sélectionnée.
    pub(crate) fn draw_blocks(
        &self,
        renderer: &mut iced::Renderer,
        origin: Point,
        m: Metrics,
        blocks: &[TextBlock],
        selected: impl Fn(usize, usize) -> bool,
        selected_fg: Color,
    ) {
        let s = self.screen;
        for b in blocks {
            let st = *s.store.styles.get(b.style);
            let (fg, _) = cell_colors(s, &st);
            let fg = if selected(b.rows.start, b.columns.start) {
                selected_fg
            } else {
                fg
            };
            let (pos, font_scale) = place(b, m);
            let pos = Point::new(origin.x + pos.x, origin.y + pos.y);
            let clip = Rectangle::new(
                Point::new(
                    origin.x + b.columns.start as f32 * m.cell_width,
                    origin.y + b.rows.start as f32 * m.cell_height,
                ),
                Size::new(
                    b.columns.len() as f32 * m.cell_width,
                    b.rows.len() as f32 * m.cell_height,
                ),
            );
            let base = self.appearance.font;
            let full = b.scale.max(1) as f32;
            renderer.fill_text(
                text::Text {
                    content: b.text.clone(),
                    bounds: Size::new(f32::INFINITY, m.cell_height * font_scale),
                    size: Pixels(m.font_size * font_scale),
                    line_height: text::LineHeight::Absolute(Pixels(m.cell_height * font_scale)),
                    font: Font {
                        weight: if st.attrs.bold() {
                            Weight::Bold
                        } else {
                            base.weight
                        },
                        style: if st.attrs.italic() {
                            FontStyle::Italic
                        } else {
                            base.style
                        },
                        ..base
                    },
                    align_x: match b.halign {
                        1 => text::Alignment::Right,
                        2 => text::Alignment::Center,
                        _ => text::Alignment::Left,
                    },
                    align_y: iced::alignment::Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                pos,
                fg,
                clip,
            );
            // Souligné et barré, à l'échelle du bloc.
            let thick = (m.cell_height * full / 16.0).round().max(1.0);
            let bottom = origin.y + (b.row as f32 + full) * m.cell_height;
            let mut line = |y: f32, color: Color| {
                let r = Rectangle::new(Point::new(clip.x, y), Size::new(clip.width, thick));
                if let Some(bounds) = r.intersection(&clip) {
                    renderer.fill_quad(
                        Quad {
                            bounds,
                            ..Quad::default()
                        },
                        color,
                    );
                }
            };
            if st.attrs.decoration() > 0 {
                let color = if st.decoration_fg != 0 {
                    crate::rgb(s.colors.resolve(st.decoration_fg, 0))
                } else {
                    fg
                };
                line(bottom - 2.0 * full, color);
            }
            if st.attrs.strike() {
                line(bottom - m.cell_height * full / 2.0, fg);
            }
        }
    }
}

/// Point d'ancrage du texte d'un bloc depuis le coin de la grille (son bord
/// gauche, son milieu ou son bord droit, suivant l'alignement) et taille de
/// police, en multiple de celle de la grille.
fn place(b: &TextBlock, m: Metrics) -> (Point, f32) {
    let scale = b.scale.max(1) as f32;
    let fraction = if b.subscale_n > 0 && b.subscale_n < b.subscale_d {
        f32::from(b.subscale_n) / f32::from(b.subscale_d)
    } else {
        1.0
    };
    let size = scale * fraction;
    let width = scale * b.width.max(1) as f32 * m.cell_width;
    let free = (scale - size) * m.cell_height;
    let x = b.column as f32 * m.cell_width
        + match b.halign {
            1 => width,
            2 => width / 2.0,
            _ => 0.0,
        };
    let y = b.row as f32 * m.cell_height
        + match b.valign {
            1 => free,
            2 => free / 2.0,
            _ => 0.0,
        };
    (Point::new(x, y), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics {
        cell_width: 10.0,
        cell_height: 20.0,
        font_size: 16.0,
    };

    fn block() -> TextBlock {
        TextBlock {
            text: "a".into(),
            row: 1,
            column: 2,
            rows: 1..3,
            columns: 2..4,
            scale: 2,
            width: 1,
            subscale_n: 0,
            subscale_d: 0,
            valign: 0,
            halign: 0,
            style: 0,
            hyperlink: 0,
        }
    }

    #[test]
    fn bloc_agrandi_aligne() {
        assert_eq!(place(&block(), M), (Point::new(20.0, 20.0), 2.0));
        let half = TextBlock {
            subscale_n: 1,
            subscale_d: 2,
            valign: 1,
            halign: 2,
            ..block()
        };
        assert_eq!(place(&half, M), (Point::new(30.0, 40.0), 1.0));
    }

    #[test]
    fn image_coupee_en_bandes() {
        let p = ImagePixels {
            width: 1000,
            height: 1100,
            revision: 1,
            rgba: vec![0; 1000 * 1100 * 4].into(),
        };
        let b = bands(&p);
        assert!(b.len() > 1);
        assert_eq!(b.iter().map(|b| b.rows).sum::<u32>(), 1100);
        assert!(b.iter().all(|b| b.rows as usize * 4000 < 2 * 1024 * 1024));
        assert_eq!(b[1].top, b[0].rows);
        // Plus large que la limite : une ligne à la fois, jamais zéro.
        assert_eq!(band_rows(u32::MAX), 1);
    }

    #[test]
    fn partie_d_image() {
        let source = PixelRect {
            x: 10.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        };
        let dest = PixelRect {
            x: 100.0,
            y: 50.0,
            width: 20.0,
            height: 10.0,
        };
        let w = whole(source, dest, 40, 10);
        assert_eq!((w.x, w.y, w.width, w.height), (80.0, 50.0, 80.0, 10.0));
    }
}
