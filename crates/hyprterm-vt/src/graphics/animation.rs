// Portage des animations et de la composition de kitty/graphics.c —
// Copyright (C) 2017-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Images d'animation : chargement (`a=f`), commande (`a=a`), composition
//! (`a=c`), suppression (`d=f`) et avance dans le temps.

use super::command::GraphicsCommand;
use super::{
    AnimationState, Context, Displayed, Frame, GraphicsManager, Image, MAX_FRAMES_PER_IMAGE,
    MAX_IMAGE_DIMENSION, Outcome, bpp, pixel_bytes, too_large,
};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Durée d'une image d'animation qui n'en donne pas, en millisecondes.
const DEFAULT_GAP: u32 = 40;
/// Longueur d'une chaîne d'images superposées.
const MAX_CHAIN: usize = 32;

/// Une image d'animation recomposée en entier.
pub(super) struct Coalesced {
    pub(super) data: Arc<[u8]>,
    opaque: bool,
    transient: bool,
}

/// Côté d'une composition : tampon d'une image de `stride` pixels de large.
pub(super) struct Surface<T> {
    pub(super) data: T,
    pub(super) stride: u32,
    pub(super) opaque: bool,
    pub(super) x: u32,
    pub(super) y: u32,
}

/// Division arrondie par 255 (`premult.h` de kitty), exacte jusqu'à 255².
fn div255(x: u32) -> u32 {
    let y = x + 128;
    (y + (y >> 8)) >> 8
}

/// Pose une rangée de pixels sur une autre.
fn copy_or_blend_row(
    under: &mut [u8],
    under_opaque: bool,
    over: &[u8],
    over_opaque: bool,
    blend: bool,
) {
    let (u, o) = (bpp(under_opaque), bpp(over_opaque));
    if !blend && under_opaque == over_opaque {
        let n = under.len().min(over.len());
        under[..n].copy_from_slice(&over[..n]);
        return;
    }
    for (d, s) in under.chunks_exact_mut(u).zip(over.chunks_exact(o)) {
        let a = if over_opaque { 255 } else { u32::from(s[3]) };
        if !blend {
            d[..3].copy_from_slice(&s[..3]);
            if !under_opaque {
                d[3] = a as u8;
            }
        } else if under_opaque {
            for c in 0..3 {
                d[c] = div255(u32::from(s[c]) * a + u32::from(d[c]) * (255 - a)) as u8;
            }
        } else {
            let da = u32::from(d[3]);
            let denom = a * 255 + da * (255 - a);
            if denom == 0 {
                continue;
            }
            for c in 0..3 {
                let n = u32::from(s[c]) * a * 255 + u32::from(d[c]) * da * (255 - a);
                d[c] = (n as f32 / denom as f32).round_ties_even() as u8;
            }
            d[3] = div255(denom) as u8;
        }
    }
}

/// Pose le rectangle `width` × `height` de `over` sur `under`, rogné aux
/// bords de `under`.
pub(super) fn compose(
    under: &mut Surface<&mut [u8]>,
    over: &Surface<&[u8]>,
    width: u32,
    height: u32,
    blend: bool,
) {
    let width = width.min(under.stride.saturating_sub(under.x)) as usize;
    if width == 0 {
        return;
    }
    let (u, o) = (bpp(under.opaque), bpp(over.opaque));
    let start = |stride: u32, x: u32, y: usize, px: usize| (y * stride as usize + x as usize) * px;
    for row in 0..height as usize {
        let us = start(under.stride, under.x, under.y as usize + row, u);
        let os = start(over.stride, over.x, over.y as usize + row, o);
        let (Some(d), Some(s)) = (
            under.data.get_mut(us..us + width * u),
            over.data.get(os..os + width * o),
        ) else {
            break;
        };
        copy_or_blend_row(d, under.opaque, s, over.opaque, blend);
    }
}

impl Frame {
    fn bytes(&self) -> usize {
        self.data.len()
    }

    /// Pose cette image partielle sur une image entière.
    fn compose_over(&self, under: &mut [u8], under_opaque: bool, stride: u32) {
        compose(
            &mut Surface {
                data: under,
                stride,
                opaque: under_opaque,
                x: self.x,
                y: self.y,
            },
            &Surface {
                data: &self.data,
                stride: self.width,
                opaque: self.opaque,
                x: 0,
                y: 0,
            },
            self.width,
            self.height,
            self.alpha_blend && !self.opaque,
        );
    }

    /// Devient une image entière, qui ne dépend d'aucune autre.
    fn make_full(&mut self, width: u32, height: u32, c: Coalesced) {
        self.x = 0;
        self.y = 0;
        self.width = width;
        self.height = height;
        self.base_frame_id = 0;
        self.bgcolor = 0;
        self.alpha_blend = false;
        self.opaque = c.opaque;
        self.transient = c.transient;
        self.data = c.data;
    }
}

impl Image {
    /// Image numéro `n`, comptée à partir de 1.
    fn frame(&self, n: u32) -> Option<&Frame> {
        match n {
            0 => None,
            1 => self.root.as_ref(),
            _ => self.extra.get(n as usize - 2),
        }
    }

    fn frame_mut(&mut self, n: u32) -> Option<&mut Frame> {
        match n {
            0 => None,
            1 => self.root.as_mut(),
            _ => self.extra.get_mut(n as usize - 2),
        }
    }

    fn frame_by_id(&self, id: u32) -> Option<&Frame> {
        self.root.iter().chain(&self.extra).find(|f| f.id == id)
    }

    fn current_frame(&self) -> Option<&Frame> {
        self.frame(self.current_frame_index as u32 + 1)
    }

    fn set_gap(&mut self, n: u32, gap: i32) {
        let gap = gap.max(0) as u32;
        let Some(f) = self.frame_mut(n) else { return };
        let old = std::mem::replace(&mut f.gap, gap);
        self.animation_duration =
            self.animation_duration.saturating_sub(old.into()) + u64::from(gap);
    }

    pub(super) fn coalesce(&self, f: &Frame) -> Option<Coalesced> {
        self.coalesce_impl(f, 0)
    }

    fn coalesce_impl(&self, f: &Frame, depth: usize) -> Option<Coalesced> {
        if depth > MAX_CHAIN {
            return None;
        }
        if f.base_frame_id != 0 {
            let base = self.frame_by_id(f.base_frame_id)?;
            let mut c = self.coalesce_impl(base, depth + 1)?;
            f.compose_over(Arc::make_mut(&mut c.data), c.opaque, self.width);
            c.transient |= f.transient;
            return Some(c);
        }
        let full = (f.x, f.y, f.width, f.height) == (0, 0, self.width, self.height);
        let data = if full {
            f.data.clone()
        } else {
            let size = pixel_bytes(self.width, self.height, f.opaque);
            let mut canvas = vec![0; size];
            if f.bgcolor != 0 {
                let color = f.bgcolor.to_be_bytes();
                let n = bpp(f.opaque);
                for px in canvas.chunks_exact_mut(n) {
                    px.copy_from_slice(&color[..n]);
                }
            }
            f.compose_over(&mut canvas, f.opaque, self.width);
            canvas.into()
        };
        Some(Coalesced {
            data,
            opaque: f.opaque,
            transient: f.transient,
        })
    }

    fn display(&mut self, data: Arc<[u8]>, opaque: bool, now: Instant) {
        self.displayed = Some(Displayed {
            opaque,
            data,
            rgba: OnceLock::new(),
        });
        self.revision += 1;
        self.current_frame_shown_at = Some(now);
    }

    /// Affiche l'image courante de l'animation.
    pub(super) fn show_current_frame(&mut self, now: Instant) {
        let Some(f) = self.current_frame() else {
            return;
        };
        if let Some(c) = self.coalesce(f) {
            self.display(c.data, c.opaque, now);
        }
    }

    /// La recomposition de `frame` coûte-t-elle plus que deux images
    /// entières, ou passe-t-elle par cinq images ?
    fn reference_chain_too_large(&self, frame: &Frame) -> bool {
        let area = |f: &Frame| u64::from(f.width) * u64::from(f.height);
        let limit = u64::from(self.width) * u64::from(self.height) * 2;
        let mut drawn = area(frame);
        let mut f = frame;
        let mut n = 1;
        while drawn < limit && n < 5 && f.base_frame_id != 0 {
            let Some(base) = self.frame_by_id(f.base_frame_id) else {
                break;
            };
            f = base;
            drawn += area(f);
            n += 1;
        }
        n >= 5 || drawn >= limit
    }

    fn chain_is_transient(&self, frame: &Frame) -> bool {
        let mut next = Some(frame);
        for _ in 0..=MAX_CHAIN {
            match next {
                Some(f) if f.transient => return true,
                Some(f) if f.base_frame_id != 0 => next = self.frame_by_id(f.base_frame_id),
                _ => return false,
            }
        }
        false
    }

    fn is_animatable(&self) -> bool {
        self.animation_state != AnimationState::Stopped
            && !self.extra.is_empty()
            && self.animation_duration != 0
            && (self.max_loops == 0 || self.current_loop < self.max_loops)
    }

    /// Prochaine image à montrer : (index, boucles faites). `None` si
    /// l'animation attend la suite ou a fini.
    fn next_frame(&self) -> Option<(usize, u32)> {
        let count = self.extra.len() + 1;
        let (mut idx, mut loops) = (self.current_frame_index, self.current_loop);
        for _ in 0..2 * count {
            idx = (idx + 1) % count;
            if idx == 0 {
                loops = loops.saturating_add(1);
                if self.animation_state == AnimationState::Loading
                    || (self.max_loops != 0 && loops >= self.max_loops)
                {
                    return None;
                }
            }
            if self.frame(idx as u32 + 1).is_some_and(|f| f.gap > 0) {
                return Some((idx, loops));
            }
        }
        None
    }

    /// Quand montrer l'image suivante.
    fn next_frame_at(&self) -> Option<Instant> {
        if !self.is_animatable() {
            return None;
        }
        self.next_frame()?;
        let gap = self.current_frame()?.gap;
        self.current_frame_shown_at?
            .checked_add(Duration::from_millis(gap.into()))
    }
}

impl GraphicsManager {
    /// Une image peut-elle changer avec le temps ?
    pub fn has_active_animations(&self) -> bool {
        self.images.values().any(|i| i.next_frame_at().is_some())
    }

    /// Montre les images dont l'heure est venue, parmi `visible` ; vrai si
    /// l'une a changé.
    pub fn tick(&mut self, now: Instant, visible: &BTreeSet<u64>) -> bool {
        let mut changed = false;
        for id in visible {
            let Some(img) = self.images.get_mut(id) else {
                continue;
            };
            if img.next_frame_at().is_none_or(|at| at > now) {
                continue;
            }
            if let Some((index, loops)) = img.next_frame() {
                img.current_frame_index = index;
                img.current_loop = loops;
                img.show_current_frame(now);
                // Même si la recomposition échoue, ne pas y revenir aussitôt.
                img.current_frame_shown_at = Some(now);
                changed = true;
            }
        }
        changed
    }

    pub fn next_deadline(&self, visible: &BTreeSet<u64>) -> Option<Instant> {
        visible
            .iter()
            .filter_map(|id| self.images.get(id)?.next_frame_at())
            .min()
    }

    fn frames_limit(&self) -> usize {
        self.storage_limit.saturating_mul(5)
    }

    /// `a=f` : charge une image d'animation, ou la retouche. `g` repart avec
    /// le numéro d'image retenu ; `None` s'il manque des morceaux.
    pub(super) fn add_frame(
        &mut self,
        ag: &mut GraphicsCommand,
        id: u64,
        payload: &[u8],
        ctx: &mut Context<'_>,
    ) -> Outcome<Option<u64>> {
        let Some(img) = self.images.get(&id) else {
            return Ok(None);
        };
        let frame_count = img.extra.len() as u32 + 1;
        let direct = matches!(ag.transmission_type, 0 | b'd');
        let continues = direct && self.load.image == Some(id);
        let mut g = if continues {
            GraphicsCommand {
                more: ag.more,
                ..self.load.start
            }
        } else {
            *ag
        };
        if g.num_lines == 0 || g.num_lines > frame_count + 1 {
            g.num_lines = frame_count + 1;
        }
        let number = g.num_lines;
        if continues {
            self.load.start.num_lines = number;
        } else {
            ag.num_lines = number;
            self.load.release();
            self.load.start = g;
            if g.data_width > MAX_IMAGE_DIMENSION || g.data_height > MAX_IMAGE_DIMENSION {
                return Err(too_large());
            }
            self.start_load(&g, id)?;
        }
        if !self.load_data(&g, payload, ctx)? {
            return Ok(None);
        }
        self.process_data(&g)?;
        self.store_frame(&g, id, number, number > frame_count)?;
        Ok(Some(id))
    }

    /// Range l'image d'animation qui vient d'être chargée.
    fn store_frame(
        &mut self,
        g: &GraphicsCommand,
        id: u64,
        number: u32,
        is_new: bool,
    ) -> Outcome<()> {
        let limit = self.frames_limit();
        let l = &mut self.load;
        let (width, height, opaque) = (l.width, l.height, l.opaque);
        let needed = pixel_bytes(width, height, opaque);
        if l.data_sz < needed {
            return Err(format!(
                "ENODATA:Insufficient image data {} < {needed}",
                l.data_sz
            ));
        }
        let mut data = std::mem::take(&mut l.buf);
        data.truncate(needed);
        let (img_width, img_height) = self.images.get(&id).map_or((0, 0), |i| (i.width, i.height));
        if width > img_width {
            return Err(format!(
                "EINVAL:Frame width {width} larger than image width: {img_width}"
            ));
        }
        if height > img_height {
            return Err(format!(
                "EINVAL:Frame height {height} larger than image height: {img_height}"
            ));
        }
        if is_new && self.cache_bytes + needed > limit {
            self.trim(Some(id));
            if self.cache_bytes + needed > limit {
                return Err("ENOSPC:Cache size exceeded cannot add new frames".to_owned());
            }
        }
        let Some(img) = self.images.get_mut(&id) else {
            return Ok(());
        };
        let mut frame = Frame {
            id: 0,
            gap: match g.gap() {
                0 => DEFAULT_GAP,
                gap => gap.max(0) as u32,
            },
            width,
            height,
            x: g.x_offset,
            y: g.y_offset,
            base_frame_id: 0,
            bgcolor: g.bgcolor(),
            opaque,
            alpha_blend: g.blend_mode() != 1 && !opaque,
            transient: g.transient(),
            data: data.into(),
        };
        if is_new {
            if img.extra.len() >= MAX_FRAMES_PER_IMAGE {
                return Err("ENOSPC:Too many frames".to_owned());
            }
            img.frame_id_counter += 1;
            frame.id = img.frame_id_counter;
            let base_number = g.other_frame_number();
            if base_number != 0 {
                let Some(base) = img.frame(base_number) else {
                    return Err(format!("EINVAL:No frame with number: {base_number} found"));
                };
                if base.base_frame_id != 0 && img.reference_chain_too_large(base) {
                    // Chaîne trop longue à recomposer : image entière.
                    let Some(mut c) = img.coalesce(base) else {
                        return Err(format!(
                            "EINVAL:Failed to get data from frame referenced by frame: {number}"
                        ));
                    };
                    frame.compose_over(Arc::make_mut(&mut c.data), c.opaque, img.width);
                    c.transient |= frame.transient;
                    frame.make_full(img.width, img.height, c);
                } else {
                    frame.base_frame_id = base.id;
                    frame.transient |= img.chain_is_transient(base);
                }
            }
            img.animation_duration += u64::from(frame.gap);
            self.cache_bytes += frame.bytes();
            img.extra.push(frame);
            return Ok(());
        }
        if g.gap() != 0 {
            img.set_gap(number, frame.gap as i32);
        }
        let Some(target) = img.frame(number) else {
            return Err(format!("EINVAL:No frame with number: {number} found"));
        };
        let Some(mut c) = img.coalesce(target) else {
            return Err(format!(
                "EINVAL:No data associated with frame number: {number}"
            ));
        };
        frame.compose_over(Arc::make_mut(&mut c.data), c.opaque, img.width);
        c.transient |= frame.transient;
        self.replace_frame(id, number, c);
        Ok(())
    }

    /// Remplace les données de l'image `number` par une image entière, et
    /// l'affiche si elle est à l'écran.
    fn replace_frame(&mut self, id: u64, number: u32, c: Coalesced) {
        let Some(img) = self.images.get_mut(&id) else {
            return;
        };
        let (width, height) = (img.width, img.height);
        let is_current = number as usize == img.current_frame_index + 1;
        let shown = is_current.then(|| (c.data.clone(), c.opaque));
        let Some(f) = img.frame_mut(number) else {
            return;
        };
        let old = f.bytes();
        f.make_full(width, height, c);
        self.cache_bytes = self.cache_bytes.saturating_sub(old) + f.bytes();
        if let Some((data, opaque)) = shown {
            img.display(data, opaque, Instant::now());
        }
    }

    /// `a=a`.
    pub(super) fn control_animation(&mut self, id: u64, g: &GraphicsCommand) {
        let now = Instant::now();
        let Some(img) = self.images.get_mut(&id) else {
            return;
        };
        if g.gap() != 0 {
            img.set_gap(g.frame_number(), g.gap());
        }
        if g.other_frame_number() != 0 {
            let idx = g.other_frame_number() as usize - 1;
            if idx != img.current_frame_index && idx <= img.extra.len() {
                img.current_frame_index = idx;
                img.show_current_frame(now);
            }
        }
        if g.animation_state() != 0 {
            let was_stopped = img.animation_state == AnimationState::Stopped;
            match g.animation_state() {
                1 => img.animation_state = AnimationState::Stopped,
                2 => img.animation_state = AnimationState::Loading,
                3 => img.animation_state = AnimationState::Running,
                _ => {}
            }
            if was_stopped && img.animation_state != AnimationState::Stopped {
                img.current_frame_shown_at = Some(now);
            }
            img.current_loop = 0;
        }
        if g.loop_count() != 0 {
            img.max_loops = g.loop_count() - 1;
        }
    }

    /// `a=c` : copie un rectangle d'une image d'animation dans une autre.
    pub(super) fn compose_frames(&mut self, id: u64, g: &GraphicsCommand) -> Outcome<()> {
        let Some(img) = self.images.get(&id) else {
            return Ok(());
        };
        let (src_n, dest_n) = (g.frame_number(), g.other_frame_number());
        let missing = |kind: &str, n: u32| {
            format!(
                "ENOENT:No {kind} frame number {n} exists in image id: {}",
                img.client_id
            )
        };
        let src = img.frame(src_n).ok_or_else(|| missing("source", src_n))?;
        let dest = img
            .frame(dest_n)
            .ok_or_else(|| missing("destination", dest_n))?;
        let or = |v: u32, default: u32| if v == 0 { default } else { v };
        let (width, height) = (or(g.width, img.width), or(g.height, img.height));
        let (dx, dy) = (g.x_offset, g.y_offset);
        let (sx, sy) = (g.cell_x_offset, g.cell_y_offset);
        let outside = |x: u32, y: u32| {
            u64::from(x) + u64::from(width) > u64::from(img.width)
                || u64::from(y) + u64::from(height) > u64::from(img.height)
        };
        if outside(dx, dy) {
            return Err("EINVAL:The destination rectangle is out of bounds".to_owned());
        }
        if outside(sx, sy) {
            return Err("EINVAL:The source rectangle is out of bounds".to_owned());
        }
        if src_n == dest_n && sx.abs_diff(dx) < width && sy.abs_diff(dy) < height {
            return Err(
                "EINVAL:The source and destination rectangles overlap and the src and destination frames are the same"
                    .to_owned(),
            );
        }
        let Some(s) = img.coalesce(src) else {
            return Err(format!("EINVAL:Failed to get data for src frame: {src_n}"));
        };
        let Some(mut d) = img.coalesce(dest) else {
            return Err(format!(
                "EINVAL:Failed to get data for destination frame: {dest_n}"
            ));
        };
        compose(
            &mut Surface {
                data: Arc::make_mut(&mut d.data),
                stride: img.width,
                opaque: d.opaque,
                x: dx,
                y: dy,
            },
            &Surface {
                data: &s.data,
                stride: img.width,
                opaque: s.opaque,
                x: sx,
                y: sy,
            },
            width,
            height,
            g.compose_mode() == 0 && !s.opaque,
        );
        d.transient |= s.transient;
        self.replace_frame(id, dest_n, d);
        Ok(())
    }

    /// `d=f` : supprime une image d'animation. Rend vrai s'il faut supprimer
    /// l'image entière (`d=F` sur la dernière).
    pub(super) fn delete_frame(&mut self, id: u64, g: &GraphicsCommand) -> Outcome<bool> {
        let Some(img) = self.images.get(&id) else {
            return Ok(false);
        };
        if img.extra.is_empty() {
            return Ok(g.delete_action == b'F');
        }
        let number = g.frame_number().clamp(1, img.extra.len() as u32 + 1);
        let Some(victim) = img.frame(number) else {
            return Ok(false);
        };
        let (victim_id, victim_bytes) = (victim.id, victim.bytes());
        let dependents: Vec<u32> = (2..=img.extra.len() as u32 + 1)
            .filter(|&n| img.frame(n).is_some_and(|f| f.base_frame_id == victim_id))
            .collect();
        let failed = || format!("Failed to preserve frames that depend on deleted frame: {number}");
        // Les images posées sur celle-ci deviennent entières : elles
        // grossissent, d'autant moins la place libérée.
        let full = pixel_bytes(img.width, img.height, false);
        let growth: usize = dependents
            .iter()
            .filter_map(|&n| img.frame(n))
            .map(|f| full.saturating_sub(f.bytes()))
            .sum();
        let growth = growth.saturating_sub(victim_bytes);
        if growth > 0 && self.cache_bytes + growth > self.frames_limit() {
            self.trim(Some(id));
            if self.cache_bytes + growth > self.frames_limit() {
                return Err(failed());
            }
        }
        let Some(img) = self.images.get_mut(&id) else {
            return Ok(false);
        };
        let (width, height) = (img.width, img.height);
        for n in dependents {
            let Some(mut c) = img.frame(n).and_then(|f| img.coalesce(f)) else {
                return Err(failed());
            };
            if let Some(f) = img.frame_mut(n) {
                c.transient |= f.transient;
                let old = f.bytes();
                f.make_full(width, height, c);
                self.cache_bytes = self.cache_bytes.saturating_sub(old) + f.bytes();
            }
        }
        let removed = if number == 1 {
            let first = img.extra.remove(0);
            img.root.replace(first)
        } else {
            Some(img.extra.remove(number as usize - 2))
        };
        if let Some(f) = removed {
            self.cache_bytes = self.cache_bytes.saturating_sub(f.bytes());
            img.animation_duration = img.animation_duration.saturating_sub(f.gap.into());
        }
        let removed_index = number as usize - 1;
        if img.current_frame_index > img.extra.len() {
            img.current_frame_index = img.extra.len();
            img.show_current_frame(Instant::now());
        } else if img.current_frame_index > removed_index {
            img.current_frame_index -= 1;
        } else if img.current_frame_index == removed_index {
            img.show_current_frame(Instant::now());
        }
        Ok(false)
    }
}
