// Portage des placements de kitty/graphics.c (pose, parents, défilement,
// effacement, quotas) — Copyright (C) 2017-2026 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Placements : pose, position à l'écran, défilement, effacement.

use super::command::GraphicsCommand;
use super::placeholders::Run;
use super::{
    CellSize, Context, GraphicsManager, Image, ImageId, ImagePlacement, ImageRef,
    MAX_REFS_PER_IMAGE, Outcome, PARENT_DEPTH_LIMIT, PixelRect,
};

/// Défilement de la grille.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scroll {
    /// Lignes ; négatif : vers le haut.
    pub amount: i64,
    /// Ligne au-dessus de laquelle plus rien n'est gardé (≤ 0).
    pub limit: i64,
    pub margin_top: usize,
    pub margin_bottom: usize,
    pub has_margins: bool,
    /// L'historique bouge aussi.
    pub with_history: bool,
}

/// Un placement sans position (parent disparu, ou cellules absentes).
enum Unresolved {
    /// Le parent n'existe plus.
    Orphan,
    /// Le parent est virtuel et ses cellules ne sont nulle part.
    NotShown,
}

/// Image posée par des cellules U+10EEEE.
pub(crate) struct CellImage {
    pub image: u64,
    /// Placement virtuel dont elle vient.
    pub virtual_ref: u64,
    pub row: i64,
    pub column: i64,
    pub placement: ImagePlacement,
}

impl ImageRef {
    fn new(id: u64) -> Self {
        ImageRef {
            id,
            client_id: 0,
            src_x: 0.0,
            src_y: 0.0,
            src_width: 0.0,
            src_height: 0.0,
            cell_x_offset: 0,
            cell_y_offset: 0,
            num_cols: 0,
            num_rows: 0,
            effective_num_cols: 0,
            effective_num_rows: 0,
            z_index: 0,
            start_row: 0,
            start_column: 0,
            parent: None,
            parent_offset: (0, 0),
            is_virtual: false,
        }
    }

    /// Nombre de cellules couvertes ; ce que la commande ne dit pas se
    /// déduit de la taille de l'image.
    fn update_extent(&mut self, cell: CellSize) {
        let (cw, ch) = (f64::from(cell.width), f64::from(cell.height));
        let (sw, sh) = (f64::from(self.src_width), f64::from(self.src_height));
        let (xo, yo) = (f64::from(self.cell_x_offset), f64::from(self.cell_y_offset));
        let (cols, rows) = (f64::from(self.num_cols), f64::from(self.num_rows));
        // `as` sature et rend 0 pour un quotient indéfini.
        self.effective_num_cols = match (self.num_cols, self.num_rows) {
            (0, 0) => ((sw + xo).trunc() / cw).ceil() as u32,
            (0, _) => ((ch * rows + yo) * sw / sh / cw).ceil() as u32,
            (c, _) => c,
        };
        self.effective_num_rows = match (self.num_cols, self.num_rows) {
            (0, 0) => ((sh + yo).trunc() / ch).ceil() as u32,
            (_, 0) => ((cw * cols + xo) * sh / sw / ch).ceil() as u32,
            (_, r) => r,
        };
    }

    /// Ligne qui suit la dernière couverte.
    fn end_row(&self) -> i64 {
        self.start_row
            .saturating_add(i64::from(self.effective_num_rows))
    }

    fn end_column(&self) -> i64 {
        self.start_column
            .saturating_add(i64::from(self.effective_num_cols))
    }

    /// Rectangle à l'écran, ligne 0 en haut de la grille, posé en (`row`,
    /// `column`).
    fn dest_rect(&self, row: i64, column: i64, cell: CellSize) -> PixelRect {
        let (cw, ch) = (f64::from(cell.width), f64::from(cell.height));
        let (sw, sh) = (f64::from(self.src_width), f64::from(self.src_height));
        let x = column as f64 * cw + f64::from(self.cell_x_offset);
        let y = row as f64 * ch + f64::from(self.cell_y_offset);
        let right = (column + i64::from(self.num_cols)) as f64 * cw;
        let bottom = (row + i64::from(self.num_rows)) as f64 * ch;
        let (width, height) = match (self.num_cols, self.num_rows) {
            (0, 0) => (sw, sh),
            (0, _) => ((bottom - y) * sw / sh, bottom - y),
            (_, 0) => (right - x, (right - x) * sh / sw),
            _ => (right - x, bottom - y),
        };
        PixelRect {
            x: x as f32,
            y: y as f32,
            width: width as f32,
            height: height as f32,
        }
    }

    /// Pixels de l'image par pixel de l'écran, en hauteur.
    fn source_scale(&self, cell: CellSize) -> f32 {
        let h = self.dest_rect(0, 0, cell).height;
        if h > 0.0 { self.src_height / h } else { 1.0 }
    }

    /// Rogne aux lignes `top..=bottom` ; vrai s'il ne reste rien.
    fn clip_to_rows(&mut self, top: i64, bottom: i64, cell: CellSize) -> bool {
        if self.end_row() <= top || self.start_row > bottom {
            return true;
        }
        let scale = self.source_scale(cell);
        let ch = cell.height as f32;
        if self.start_row < top {
            let clipped = (top - self.start_row) as u32;
            let amount = scale * (ch * clipped as f32 - self.cell_y_offset as f32);
            if self.src_height <= amount {
                return true;
            }
            self.src_y += amount;
            self.src_height -= amount;
            self.drop_rows(clipped);
            self.cell_y_offset = 0;
            self.start_row = top;
        }
        if self.end_row() - 1 > bottom {
            let clipped = (self.end_row() - 1 - bottom) as u32;
            // La dernière ligne peut n'être couverte qu'en partie : partir
            // de la hauteur qui reste visible.
            let visible = ch * self.effective_num_rows.saturating_sub(clipped) as f32
                - self.cell_y_offset as f32;
            let height = scale * visible;
            if height <= 0.0 {
                return true;
            }
            self.src_height = self.src_height.min(height);
            self.drop_rows(clipped);
        }
        false
    }

    fn drop_rows(&mut self, n: u32) {
        self.effective_num_rows = self.effective_num_rows.saturating_sub(n);
        if self.num_rows != 0 {
            // Jamais 0, qui voudrait dire « à déduire ».
            self.num_rows = self.num_rows.saturating_sub(n).max(1);
        }
    }

    fn within(&self, top: i64, bottom: i64) -> bool {
        self.start_row >= top && self.end_row() - 1 <= bottom
    }

    fn outside(&self, top: i64, bottom: i64) -> bool {
        self.end_row() <= top || self.start_row > bottom
    }

    /// Fait défiler ; vrai si le placement disparaît.
    fn scroll(&mut self, s: &Scroll, cell: CellSize) -> bool {
        if self.is_virtual {
            return false;
        }
        if !s.has_margins {
            if s.amount > 0 && !s.with_history && self.end_row() <= 0 {
                // L'historique ne bouge pas.
                return false;
            }
            self.start_row = self.start_row.saturating_add(s.amount);
            return self.end_row() <= s.limit;
        }
        let (top, bottom) = (s.margin_top as i64, s.margin_bottom as i64);
        if !self.within(top, bottom) {
            return false;
        }
        self.start_row = self.start_row.saturating_add(s.amount);
        self.clip_to_rows(top, bottom, cell) || self.outside(top, bottom)
    }
}

fn covers(start: i64, end: i64, one_based: u32) -> bool {
    let at = i64::from(one_based) - 1;
    start <= at && at < end
}

impl GraphicsManager {
    // Pose {{{

    fn get_ref(&self, (img, r): (u64, u64)) -> Option<(&Image, &ImageRef)> {
        let img = self.images.get(&img)?;
        Some((img, img.refs.get(&r)?))
    }

    /// Vérifie la chaîne des parents de `me`, dont le parent serait
    /// `parent`.
    fn check_ancestry(&self, me: (u64, u64), parent: (u64, u64)) -> Outcome<()> {
        let mut next = Some(parent);
        let mut depth = 0;
        while let Some(p) = next {
            if depth >= PARENT_DEPTH_LIMIT {
                return Err("ETOODEEP:Too many levels of parent references".to_owned());
            }
            depth += 1;
            if p == me {
                return Err("ECYCLE:This parent reference creates a cycle".to_owned());
            }
            let Some(img) = self.images.get(&p.0) else {
                return Err(format!(
                    "ENOENT:One of the ancestors of this ref with image id: {} not found",
                    p.0
                ));
            };
            let Some(r) = img.refs.get(&p.1) else {
                return Err(format!(
                    "ENOENT:One of the ancestors of this ref with image id: {} and ref id: {} not found",
                    p.0, p.1
                ));
            };
            next = r.parent;
        }
        Ok(())
    }

    fn find_parent(&self, g: &GraphicsCommand) -> Outcome<(u64, u64)> {
        let id = g.parent_id;
        let Some(img) = self.by_client_id(id).and_then(|i| self.images.get(&i)) else {
            return Err(format!(
                "ENOPARENT:Put command refers to a parent image with id: {id} that does not exist"
            ));
        };
        let Some((&first, _)) = img.refs.first_key_value() else {
            return Err(format!(
                "ENOPARENT:Put command refers to a parent image with id: {id} that has no placements"
            ));
        };
        if g.parent_placement_id == 0 {
            return Ok((img.internal_id, first));
        }
        img.refs
            .values()
            .find(|r| r.client_id == g.parent_placement_id)
            .map(|r| (img.internal_id, r.id))
            .ok_or_else(|| {
                format!(
                    "ENOPARENT:Put command refers to a parent image placement with id: {id} and placement id: {} that does not exist",
                    g.parent_placement_id
                )
            })
    }

    /// Pose une image au curseur. Rend aussi l'identifiant sous lequel
    /// répondre.
    pub(super) fn put(
        &mut self,
        g: &GraphicsCommand,
        image: Option<u64>,
        ctx: &mut Context<'_>,
    ) -> (u32, Outcome<()>) {
        if g.unicode_placement != 0 && g.parent_id != 0 {
            return (
                g.id,
                Err(
                    "EINVAL:Put command creating a virtual placement cannot refer to a parent"
                        .to_owned(),
                ),
            );
        }
        let Some(img) = image
            .or_else(|| self.by_command(g))
            .and_then(|id| self.images.get(&id))
        else {
            return (
                g.id,
                Err(format!(
                    "ENOENT:Put command refers to non-existent image with id: {} and number: {}",
                    g.id, g.image_number
                )),
            );
        };
        if img.root.is_none() {
            return (
                img.client_id,
                Err(format!(
                    "ENOENT:Put command refers to image with id: {} that could not load its data",
                    g.id
                )),
            );
        }
        let (image_id, client_id) = (img.internal_id, img.client_id);
        match self.put_at(g, image_id, ctx) {
            Ok(()) => (client_id, Ok(())),
            Err(e) => (g.id, Err(e)),
        }
    }

    fn put_at(&mut self, g: &GraphicsCommand, id: u64, ctx: &mut Context<'_>) -> Outcome<()> {
        let cell = ctx.cell;
        let parent = if g.parent_id == 0 {
            None
        } else {
            Some(self.find_parent(g)?)
        };
        let Some(img) = self.images.get(&id) else {
            return Ok(());
        };
        // Un placement de même identifiant est déplacé, pas doublé.
        let existing = if g.placement_id != 0 && img.client_id != 0 {
            img.refs
                .values()
                .find(|r| r.client_id == g.placement_id)
                .map(|r| r.id)
        } else {
            None
        };
        let ref_id = existing.unwrap_or(img.ref_id_counter + 1);
        if let Some(parent) = parent {
            if parent == (id, ref_id) {
                return Err("EINVAL:Put command refers to itself as its own parent".to_owned());
            }
            self.check_ancestry((id, ref_id), parent)?;
        }
        let atime = self.touch();
        let Some(img) = self.images.get_mut(&id) else {
            return Ok(());
        };
        img.atime = atime;
        img.ref_id_counter = img.ref_id_counter.max(ref_id);
        if existing.is_none() && img.refs.len() >= MAX_REFS_PER_IMAGE {
            img.refs.pop_first();
            self.refs_removed = true;
        }
        let (w, h) = (img.width as f32, img.height as f32);
        let or = |v: u32, default: f32| if v == 0 { default } else { v as f32 };
        let (x, y) = (g.x_offset as f32, g.y_offset as f32);
        let is_virtual = g.unicode_placement != 0;
        let mut r = ImageRef {
            client_id: if img.client_id == 0 {
                0
            } else {
                g.placement_id
            },
            src_x: x,
            src_y: y,
            src_width: or(g.width, w).min(w - x.min(w)),
            src_height: or(g.height, h).min(h - y.min(h)),
            cell_x_offset: g.cell_x_offset.min(cell.width - 1),
            cell_y_offset: g.cell_y_offset.min(cell.height - 1),
            num_cols: g.num_cells,
            num_rows: g.num_lines,
            z_index: g.z_index,
            start_row: if is_virtual { 0 } else { ctx.cursor.1 as i64 },
            start_column: if is_virtual { 0 } else { ctx.cursor.0 as i64 },
            parent,
            parent_offset: (g.offset_from_parent_x, g.offset_from_parent_y),
            is_virtual,
            ..ImageRef::new(ref_id)
        };
        r.update_extent(cell);
        if parent.is_none() && g.cursor_movement != 1 && !is_virtual {
            // L'écran se charge de ramener le curseur dans ses bornes.
            let (x, y) = &mut *ctx.cursor;
            *x = x.saturating_add(r.effective_num_cols as usize);
            *y = y.saturating_add(r.effective_num_rows.saturating_sub(1) as usize);
        }
        // Un parent donné après coup peut allonger la chaîne d'un enfant
        // au-delà de ce qui se résout.
        self.refs_removed |= parent.is_some();
        img.refs.insert(ref_id, r);
        Ok(())
    }

    // }}}

    // Rendu {{{

    /// Y a-t-il un placement posé par rapport à un placement virtuel ?
    pub fn has_virtual_parents(&self) -> bool {
        self.images
            .values()
            .flat_map(|i| i.refs.values())
            .filter_map(|r| r.parent)
            .any(|p| self.get_ref(p).is_some_and(|(_, r)| r.is_virtual))
    }

    /// Placement des cellules U+10EEEE d'une rangée : l'image est ajustée à
    /// la boîte du placement virtuel, dont la rangée montre une tranche.
    pub fn cell_image(&self, run: &Run, cell: CellSize) -> Option<CellImage> {
        let img = self.images.get(&self.by_client_id(run.image_id)?)?;
        let model = img
            .refs
            .values()
            .find(|r| r.is_virtual && [0, r.client_id].contains(&run.placement_id))?;
        let (iw, ih) = (img.width.max(1), img.height.max(1));
        let or = |v: u32, default: u32| if v == 0 { default } else { v };
        let box_cols = or(model.num_cols, iw.div_ceil(cell.width));
        let box_rows = or(model.num_rows, ih.div_ceil(cell.height));
        let (cw, ch) = (f64::from(cell.width), f64::from(cell.height));
        let (bw, bh) = (f64::from(box_cols) * cw, f64::from(box_rows) * ch);
        let (iw, ih) = (f64::from(iw), f64::from(ih));
        // Ajustée en gardant les proportions, centrée dans l'autre sens.
        let scale = if iw * bh > ih * bw { bw / iw } else { bh / ih };
        let (xo, yo) = ((bw - iw * scale) / 2.0, (bh - ih * scale) / 2.0);

        let mut r = ImageRef::new(0);
        r.start_row = run.row;
        r.start_column = run.column as i64;
        r.num_rows = 1;
        r.num_cols = u32::try_from(run.columns).ok()?;
        // Tranche voulue, en pixels de la boîte : [x, x + w[ × [y, y + h[.
        let (mut x, mut y) = (f64::from(run.img_column) * cw, f64::from(run.img_row) * ch);
        let (mut w, h) = (f64::from(r.num_cols) * cw, ch);
        let mut visible_h = h;
        // Coin hors de l'image : commencer là où elle commence.
        if x < xo {
            let offset = (xo - x) as u32;
            r.cell_x_offset = offset % cell.width;
            let skipped = offset / cell.width;
            r.start_column += i64::from(skipped);
            r.num_cols = r.num_cols.checked_sub(skipped).filter(|&n| n > 0)?;
            w -= xo - x;
            x = xo;
        }
        if y < yo {
            let offset = (yo - y) as u32;
            if offset >= cell.height {
                return None;
            }
            r.cell_y_offset = offset;
            visible_h -= yo - y;
            y = yo;
        }
        // De l'autre côté, seules les cellules entièrement vides partent.
        let (right, bottom) = (xo + iw * scale, yo + ih * scale);
        if x + w > right {
            let empty = (x + w - right) as u32 / cell.width;
            r.num_cols = r.num_cols.checked_sub(empty).filter(|&n| n > 0)?;
            w -= f64::from(empty) * cw;
        }
        if y + visible_h > bottom && (y + visible_h - bottom) as u32 >= cell.height {
            return None;
        }
        let (src_x, src_y) = ((x - xo) / scale, (y - yo) / scale);
        let (src_w, src_h) = (w / scale, visible_h / scale);
        r.src_x = src_x as f32;
        r.src_y = src_y as f32;
        r.src_width = src_w as f32;
        r.src_height = src_h as f32;
        // Le curseur se dessine par-dessus.
        r.z_index = -1;
        Some(CellImage {
            image: img.internal_id,
            virtual_ref: model.id,
            row: r.start_row,
            column: r.start_column,
            placement: img.placement(&r, r.start_row, r.start_column, cell),
        })
    }

    /// Ligne et colonne d'un placement, parents compris.
    fn position(&self, r: &ImageRef, cell_images: &[CellImage]) -> Result<(i64, i64), Unresolved> {
        let (mut x, mut y) = (0i64, 0i64);
        let mut r = r;
        for _ in 0..=PARENT_DEPTH_LIMIT {
            let Some(parent) = r.parent else {
                return Ok((r.start_row + y, r.start_column + x));
            };
            x += i64::from(r.parent_offset.0);
            y += i64::from(r.parent_offset.1);
            let Some((img, p)) = self.get_ref(parent) else {
                return Err(Unresolved::Orphan);
            };
            if p.is_virtual {
                let cells = || {
                    cell_images
                        .iter()
                        .filter(|c| (c.image, c.virtual_ref) == (img.internal_id, p.id))
                };
                let (Some(row), Some(column)) = (
                    cells().map(|c| c.row).min(),
                    cells().map(|c| c.column).min(),
                ) else {
                    return Err(Unresolved::NotShown);
                };
                return Ok((row + y, column + x));
            }
            r = p;
        }
        Err(Unresolved::Orphan)
    }

    /// Placements visibles, dans l'ordre du dessin. `cell_images` : ceux
    /// des cellules U+10EEEE, cachées comprises.
    pub fn placements(
        &self,
        cell_images: &[CellImage],
        scrolled_by: usize,
        lines: usize,
        cell: CellSize,
    ) -> Vec<ImagePlacement> {
        let shift = scrolled_by as f32 * cell.height as f32;
        let screen_height = lines as f32 * cell.height as f32;
        let mut found: Vec<(i32, u64, u64, ImagePlacement)> = Vec::new();
        let mut push = |ref_id: u64, mut p: ImagePlacement| {
            p.dest.y += shift;
            let (s, d) = (p.source, p.dest);
            let drawable = |v: f32| v.is_finite() && v > 0.0;
            if d.y < screen_height
                && d.y + d.height > 0.0
                && [s.width, s.height, d.width, d.height]
                    .into_iter()
                    .all(drawable)
            {
                found.push((p.z, p.image.0, ref_id, p));
            }
        };
        for c in cell_images {
            push(u64::MAX, c.placement);
        }
        for img in self.images.values() {
            for r in img.refs.values().filter(|r| !r.is_virtual) {
                if let Ok((row, column)) = self.position(r, cell_images) {
                    push(r.id, img.placement(r, row, column, cell));
                }
            }
        }
        // Tri stable : les tranches d'une image restent de haut en bas.
        found.sort_by_key(|f| (f.0, f.1, f.2));
        found.into_iter().map(|f| f.3).collect()
    }

    // }}}

    // Défilement et effacement {{{

    /// Recalcule les placements si la taille de la cellule a changé.
    pub fn rescale(&mut self, cell: CellSize) {
        if self.cell == Some(cell) {
            return;
        }
        let known = self.cell.replace(cell).is_some();
        if !known {
            return;
        }
        for r in self.images.values_mut().flat_map(|i| i.refs.values_mut()) {
            r.cell_x_offset = r.cell_x_offset.min(cell.width - 1);
            r.cell_y_offset = r.cell_y_offset.min(cell.height - 1);
            r.update_extent(cell);
        }
    }

    /// Retire les placements dont le parent n'existe plus, puis leurs
    /// images restées sans placement.
    pub(super) fn prune_orphans(&mut self) {
        while std::mem::take(&mut self.refs_removed) {
            let orphans: Vec<(u64, u64)> = self
                .images
                .values()
                .flat_map(|i| i.refs.values().map(move |r| (i.internal_id, r)))
                .filter(|(_, r)| r.parent.is_some())
                .filter(|(_, r)| matches!(self.position(r, &[]), Err(Unresolved::Orphan)))
                .map(|(i, r)| (i, r.id))
                .collect();
            for (img_id, ref_id) in orphans {
                let Some(img) = self.images.get_mut(&img_id) else {
                    continue;
                };
                img.refs.remove(&ref_id);
                self.refs_removed = true;
                if img.refs.is_empty() {
                    self.remove_image(img_id);
                }
            }
        }
    }

    pub fn scroll(&mut self, s: &Scroll, cell: CellSize) {
        if self.images.is_empty() {
            return;
        }
        self.rescale(cell);
        let mut unreachable = Vec::new();
        for img in self.images.values_mut() {
            let before = img.refs.len();
            img.refs.retain(|_, r| !r.scroll(s, cell));
            self.refs_removed |= img.refs.len() != before;
            if img.refs.is_empty() && img.client_id == 0 && img.client_number == 0 {
                unreachable.push(img.internal_id);
            }
        }
        for id in unreachable {
            self.remove_image(id);
        }
        self.prune_orphans();
    }

    /// Retire les placements que `matches` retient (identifiant de l'image
    /// donné). Une image touchée et restée sans placement part aussi si
    /// `free_images`, ou si rien ne peut plus la désigner.
    fn remove_refs(
        &mut self,
        free_images: bool,
        free_only_matched: bool,
        matches: impl Fn(&ImageRef, u32) -> bool,
    ) {
        let mut gone = Vec::new();
        for img in self.images.values_mut() {
            let (before, client_id) = (img.refs.len(), img.client_id);
            img.refs.retain(|_, r| !matches(r, client_id));
            let matched = img.refs.len() != before;
            self.refs_removed |= matched;
            if (matched || !free_only_matched)
                && img.refs.is_empty()
                && (free_images || client_id == 0)
            {
                gone.push(img.internal_id);
            }
        }
        for id in gone {
            self.remove_image(id);
        }
    }

    /// Retire ce qui est à l'écran, ou tout (`all`), historique compris.
    pub fn clear(&mut self, all: bool) {
        self.remove_refs(true, false, |r, _| {
            !r.is_virtual && (all || r.end_row() > 0)
        });
        self.prune_orphans();
    }

    /// Déplace tout de `rows` lignes (redimensionnement de la grille).
    pub fn shift(&mut self, rows: i64) {
        for r in self.images.values_mut().flat_map(|i| i.refs.values_mut()) {
            if !r.is_virtual {
                r.start_row = r.start_row.saturating_add(rows);
            }
        }
    }

    /// `a=d`.
    pub(super) fn delete(&mut self, g: &GraphicsCommand, ctx: &mut Context<'_>) {
        if self.load.image.is_some() {
            self.load.release();
        }
        let in_range = |id: u32| id != 0 && (g.x_offset..=g.y_offset).contains(&id);
        if g.placement_id == 0 {
            // Images sans placement : le filtrage des placements ne les
            // verrait pas.
            match g.delete_action {
                b'R' => self.remove_images(None, |i| in_range(i.client_id) && i.refs.is_empty()),
                b'I' | b'N' => {
                    let id = if g.delete_action == b'I' {
                        self.by_client_id(g.id)
                    } else {
                        self.by_client_number(g.image_number)
                    };
                    if let Some(id) = id
                        && self.images.get(&id).is_some_and(|i| i.refs.is_empty())
                    {
                        self.remove_image(id);
                        return;
                    }
                }
                _ => {}
            }
        }
        let free = g.delete_action.is_ascii_uppercase();
        let at_x = |r: &ImageRef, x: u32| covers(r.start_column, r.end_column(), x);
        let at_y = |r: &ImageRef, y: u32| covers(r.start_row, r.end_row(), y);
        let (x, y) = (g.x_offset, g.y_offset);
        match g.delete_action {
            0 | b'a' | b'A' => {
                self.remove_refs(free, true, |r, _| !r.is_virtual && r.end_row() > 0);
            }
            b'i' | b'I' => self.remove_refs(free, true, |r, id| {
                g.id != 0 && id == g.id && [0, r.client_id].contains(&g.placement_id)
            }),
            b'r' | b'R' => self.remove_refs(free, true, |_, id| in_range(id)),
            b'p' | b'P' => {
                self.remove_refs(free, true, |r, _| !r.is_virtual && at_x(r, x) && at_y(r, y))
            }
            b'q' | b'Q' => self.remove_refs(free, true, |r, _| {
                !r.is_virtual && r.z_index == g.z_index && at_x(r, x) && at_y(r, y)
            }),
            b'x' | b'X' => self.remove_refs(free, true, |r, _| !r.is_virtual && at_x(r, x)),
            b'y' | b'Y' => self.remove_refs(free, true, |r, _| !r.is_virtual && at_y(r, y)),
            b'z' | b'Z' => {
                self.remove_refs(free, true, |r, _| !r.is_virtual && r.z_index == g.z_index);
            }
            b'c' | b'C' => {
                let (cx, cy) = (ctx.cursor.0 as i64, ctx.cursor.1 as i64);
                self.remove_refs(free, true, |r, _| {
                    !r.is_virtual
                        && (r.start_column..r.end_column()).contains(&cx)
                        && (r.start_row..r.end_row()).contains(&cy)
                });
            }
            b'n' | b'N' => {
                let Some(id) = self.by_client_number(g.image_number) else {
                    return;
                };
                let Some(img) = self.images.get_mut(&id) else {
                    return;
                };
                img.refs
                    .retain(|_, r| g.placement_id != 0 && g.placement_id != r.client_id);
                self.refs_removed = true;
                if img.refs.is_empty() && (free || img.client_id == 0) {
                    self.remove_image(id);
                }
            }
            b'f' | b'F' => {
                if g.id == 0 && g.image_number == 0 {
                    ctx.log
                        .push("Delete frame data command without image id or number".to_owned());
                    return;
                }
                let Some(id) = self.by_command(g) else {
                    ctx.log.push(format!(
                        "Animation command refers to non-existent image with id: {} and number: {}",
                        g.id, g.image_number
                    ));
                    return;
                };
                match self.delete_frame(id, g) {
                    Ok(true) => self.remove_image(id),
                    Ok(false) => {}
                    Err(e) => ctx.log.push(e),
                }
            }
            a => ctx.log.push(format!(
                "Unknown graphics command delete action: {}",
                char::from(a)
            )),
        }
    }

    // }}}
}

impl Image {
    fn placement(&self, r: &ImageRef, row: i64, column: i64, cell: CellSize) -> ImagePlacement {
        ImagePlacement {
            image: ImageId(self.internal_id),
            revision: self.revision,
            source: PixelRect {
                x: r.src_x,
                y: r.src_y,
                width: r.src_width,
                height: r.src_height,
            },
            dest: r.dest_rect(row, column, cell),
            z: r.z_index,
        }
    }
}
