//! Trame de vidéo découpée en bandes horizontales.
//!
//! iced_wgpu 0.14 téléverse une image de moins de 2 Mio dans le dessin même
//! (`image/cache.rs`, `MAX_SYNC_SIZE`) ; au-delà, en tâche de fond, et il ne
//! la dessine qu'une fois arrivée. Chaque trame étant une image neuve (3,7 Mo
//! en 720p), la vidéo disparaissait une image ou deux : elle clignotait. En
//! bandes plus petites, la trame est affichée dès le dessin qui la reçoit,
//! comme les fonds vidéo du bureau (`video::Tiles`).

use iced::{
    ContentFit, Element, Length, advanced::graphics::core::Bytes, widget, widget::image::Handle,
};

/// Taille, en octets, à partir de laquelle une image arrive en retard.
pub const SYNC_UPLOAD: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Bands {
    width: u32,
    height: u32,
    /// De haut en bas, avec leur nombre de lignes.
    strips: Vec<(Handle, u32)>,
}

impl Bands {
    /// Une trame RGBA de `width × height × 4` octets ; les bandes en sont
    /// des tranches, sans recopie.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        let data = Bytes::from(rgba);
        let row = width.max(1) as usize * 4;
        let band = ((SYNC_UPLOAD - 1) / row).max(1) * row;
        let strips = (0..data.len())
            .step_by(band)
            .map(|start| {
                let end = (start + band).min(data.len());
                let rows = ((end - start) / row) as u32;
                (Handle::from_rgba(width, rows, data.slice(start..end)), rows)
            })
            .collect();
        Self {
            width,
            height,
            strips,
        }
    }

    /// La trame entière, centrée, au plus grand dans la place donnée.
    pub fn view<'a, M: 'a>(&self) -> Element<'a, M> {
        let bands = self.clone();
        widget::responsive(move |size| {
            let (w, h) = (bands.width.max(1) as f32, bands.height.max(1) as f32);
            let scale = (size.width / w).min(size.height / h);
            let scale = if scale.is_finite() && scale > 0. {
                scale
            } else {
                1.
            };
            let strips = widget::column(bands.strips.iter().map(|(handle, rows)| {
                widget::image(handle.clone())
                    .content_fit(ContentFit::Fill)
                    .width(w * scale)
                    .height(*rows as f32 * scale)
                    .into()
            }));
            widget::container(strips).center(Length::Fill).into()
        })
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_band_is_small_enough_to_be_drawn_at_once() {
        for (w, h) in [(1280, 720), (720, 1280), (64, 64)] {
            let bands = Bands::from_rgba(w, h, vec![0; (w * h * 4) as usize]);
            assert_eq!(bands.strips.iter().map(|(_, rows)| rows).sum::<u32>(), h);
            assert!(
                bands
                    .strips
                    .iter()
                    .all(|(_, rows)| ((w * rows * 4) as usize) < SYNC_UPLOAD)
            );
        }
    }
}
