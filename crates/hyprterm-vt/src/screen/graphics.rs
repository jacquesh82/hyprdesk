// Portage de la partie graphique de kitty/screen.c
// (screen_handle_graphics_command, scroll_past_image, INDEX_GRAPHICS) —
// Copyright (C) 2016-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Images de l'écran : commandes du protocole graphique, défilement avec le
//! texte, et ce qu'en voit le rendu.

use super::Screen;
use crate::graphics::command::GraphicsCommand;
use crate::graphics::io::GraphicsIo;
use crate::graphics::placeholders::{self, Run};
use crate::graphics::refs::{CellImage, Scroll};
use crate::graphics::{CellSize, Context, GraphicsManager, ImageId, ImagePixels, ImagePlacement};
use crate::parser::Handler;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::time::Instant;

/// Lignes vides poussées dans l'historique par une image plus haute que
/// l'écran : sa hauteur vient du programme, elle ne doit pas le remplir.
const MAX_BLANK_LINES_SCROLLED_PAST_IMAGE: usize = 10_000;

impl Screen {
    /// Donne accès aux fichiers des images transmises par `t=f`, `t=t` et
    /// `t=s` ; sans quoi elles sont refusées. Voir
    /// [`graphics::io::system`](crate::graphics::io::system).
    pub fn set_graphics_io(&mut self, io: Box<dyn GraphicsIo>) {
        self.graphics_io = io;
    }

    /// Mémoire que les images d'une grille peuvent prendre avant que les
    /// moins utiles soient retirées (320 Mio par défaut).
    pub fn set_graphics_storage_limit(&mut self, bytes: usize) {
        self.main_graphics.set_storage_limit(bytes);
        self.alt_graphics.set_storage_limit(bytes);
    }

    pub(super) fn cell_size(&self) -> CellSize {
        CellSize::new(self.cell_width, self.cell_height)
    }

    pub(crate) fn graphics(&self) -> &GraphicsManager {
        if self.on_alt {
            &self.alt_graphics
        } else {
            &self.main_graphics
        }
    }

    pub(crate) fn graphics_mut(&mut self) -> &mut GraphicsManager {
        if self.on_alt {
            &mut self.alt_graphics
        } else {
            &mut self.main_graphics
        }
    }

    // Rendu {{{

    /// Images à dessiner, dans l'ordre, quand la vue est remontée de
    /// `scrolled_by` lignes dans l'historique. Ne coûte rien tant qu'aucune
    /// image n'a été transmise.
    pub fn image_placements(&self, scrolled_by: usize) -> Vec<ImagePlacement> {
        let graphics = self.graphics();
        if graphics.is_empty() {
            return Vec::new();
        }
        let scrolled_by = scrolled_by.min(self.history.count());
        let cells = self.cell_images(scrolled_by);
        graphics.placements(&cells, scrolled_by, self.lines, self.cell_size())
    }

    /// Pixels affichés d'une image, partagés avec le moteur : à relire quand
    /// [`ImagePlacement::revision`] change. `None` si l'image n'existe plus.
    pub fn image_pixels(&self, image: ImageId) -> Option<ImagePixels> {
        self.main_graphics
            .pixels(image.0)
            .or_else(|| self.alt_graphics.pixels(image.0))
    }

    /// Fait avancer les animations visibles ; vrai s'il faut redessiner.
    pub fn tick_animations(&mut self, now: Instant) -> bool {
        match self.visible_animations() {
            Some(visible) => self.graphics_mut().tick(now, &visible),
            None => false,
        }
    }

    /// Quand appeler [`Self::tick_animations`] ; `None` si rien de visible
    /// ne bouge. Peut être déjà passé.
    pub fn next_animation_deadline(&self) -> Option<Instant> {
        self.graphics().next_deadline(&self.visible_animations()?)
    }

    fn visible_animations(&self) -> Option<BTreeSet<u64>> {
        self.graphics().has_active_animations().then(|| {
            self.image_placements(self.scrolled_by)
                .iter()
                .map(|p| p.image.0)
                .collect()
        })
    }

    /// Images posées par les cellules U+10EEEE de la vue. Quand un
    /// placement se règle sur l'une d'elles, celles qui sont hors de la vue
    /// comptent aussi.
    fn cell_images(&self, scrolled_by: usize) -> Vec<CellImage> {
        let top = -(scrolled_by as i64);
        let mut runs: Vec<Run> = Vec::new();
        let rows = if self.graphics().has_virtual_parents() {
            let history = if self.on_alt { 0 } else { self.history.count() };
            -(history as i64)..self.lines as i64
        } else {
            top..top + self.lines as i64
        };
        for row in rows {
            let (cells, attrs) = if row < 0 {
                let y = (-row - 1) as usize;
                (self.history.line(y), self.history.attrs(y))
            } else {
                let y = row as usize;
                (
                    Cow::Borrowed(self.linebuf().line(y)),
                    self.linebuf().attrs(y),
                )
            };
            if attrs.has_image_placeholders {
                placeholders::runs(&cells, row, &self.store, &mut runs);
            }
        }
        let cell = self.cell_size();
        runs.iter()
            .filter_map(|run| self.graphics().cell_image(run, cell))
            .collect()
    }

    // }}}

    pub(super) fn run_graphics_command(&mut self, payload: &[u8]) {
        let (g, data) = match GraphicsCommand::parse(payload) {
            Ok(v) => v,
            Err(e) => return self.report_error(&e),
        };
        let before = (self.cursor.x, self.cursor.y);
        let mut cursor = before;
        let mut log = Vec::new();
        let cell = self.cell_size();
        let graphics = if self.on_alt {
            &mut self.alt_graphics
        } else {
            &mut self.main_graphics
        };
        let response = graphics.handle_command(
            &g,
            &data,
            Context {
                cell,
                cursor: &mut cursor,
                io: &mut *self.graphics_io,
                log: &mut log,
            },
        );
        for msg in log {
            self.report_error(&msg);
        }
        if let Some(r) = response {
            self.write_apc(&r);
        }
        if cursor == before {
            return;
        }
        (self.cursor.x, self.cursor.y) = cursor;
        let in_margins = self.cursor_within_margins();
        if self.cursor.x >= self.columns {
            self.cursor.x = 0;
            self.cursor.y = self.cursor.y.saturating_add(1);
        }
        if self.cursor.y > self.margin_bottom {
            self.scroll_past_image(self.cursor.y - self.margin_bottom);
        }
        self.ensure_bounds(false, in_margins);
    }

    /// Fait monter l'écran de `count` lignes après une image plus haute que
    /// la place. Contrairement à [`Self::scroll`], ne s'arrête pas une fois
    /// la zone vide : les images doivent monter de tout le compte pour finir
    /// au-dessus du curseur.
    fn scroll_past_image(&mut self, count: usize) {
        let add_to_history = !self.on_alt && self.margin_top == 0;
        let n = count.min(self.lines);
        for _ in 0..n {
            self.index_up();
        }
        let mut rest = count - n;
        if rest > 0 && add_to_history {
            // La zone est vide : plus haut, tout est déjà perdu.
            let n = rest
                .min(self.history.ynum())
                .min(MAX_BLANK_LINES_SCROLLED_PAST_IMAGE);
            for _ in 0..n {
                self.index_up();
            }
            rest -= n;
        }
        if rest > 0 {
            self.scroll_graphics(-i64::try_from(rest).unwrap_or(i64::MAX), add_to_history);
        }
    }

    /// Fait suivre aux images un défilement de la zone de `amount` lignes.
    pub(super) fn scroll_graphics(&mut self, amount: i64, with_history: bool) {
        if self.graphics().is_empty() {
            return;
        }
        let limit = if self.on_alt {
            0
        } else {
            -(self.history.ynum() as i64)
        };
        let s = Scroll {
            amount,
            limit,
            margin_top: self.margin_top,
            margin_bottom: self.margin_bottom,
            has_margins: self.margin_top != 0 || self.margin_bottom != self.lines - 1,
            with_history,
        };
        let cell = self.cell_size();
        self.graphics_mut().scroll(&s, cell);
    }
}
