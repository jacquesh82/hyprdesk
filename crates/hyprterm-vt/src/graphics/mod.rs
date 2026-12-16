// Portage du protocole graphique de kitty (kitty/graphics.c, graphics.h) —
// Copyright (C) 2017-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Protocole graphique de kitty (`APC G … ST`).
//!
//! Chaque grille (principale, alternative) a son [`GraphicsManager`] : les
//! images transmises, leurs images d'animation et leurs placements. Les
//! placements sont tenus en cellules, par rapport au haut de l'écran ;
//! négatifs, ils sont dans l'historique.
//!
//! Le rendu ne voit que [`ImagePlacement`] et [`ImagePixels`], par l'écran :
//! [`Screen::image_placements`](crate::Screen::image_placements),
//! [`Screen::image_pixels`](crate::Screen::image_pixels),
//! [`Screen::tick_animations`](crate::Screen::tick_animations) et
//! [`Screen::next_animation_deadline`](crate::Screen::next_animation_deadline).
//!
//! Écarts avec kitty : les données restent en mémoire (pas de cache sur
//! disque), bornées par les mêmes quotas ; les images posées par U+10EEEE
//! sont déduites des cellules à chaque rendu au lieu d'être retenues ; les
//! formats indexés (`f=8`, `f=16`) sont refusés.

mod animation;
pub mod command;
pub mod io;
mod load;
pub(crate) mod placeholders;
pub(crate) mod refs;
#[cfg(test)]
mod tests;

use command::GraphicsCommand;
use io::{GraphicsIo, Medium, ReadRequest};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// Plus grande largeur ou hauteur d'une image.
pub(crate) const MAX_IMAGE_DIMENSION: u32 = 10_000;
/// Pixels gardés par grille avant éviction.
const DEFAULT_STORAGE_LIMIT: usize = 320 * 1024 * 1024;
/// Plus grande quantité de données d'une transmission.
const MAX_DATA_SZ: usize = 4 * 100_000_000;
const PARENT_DEPTH_LIMIT: usize = 8;
/// Bornes propres à ce portage : sans elles, des images ou des placements
/// minuscules, qui ne pèsent rien dans le quota, rempliraient la mémoire.
const MAX_IMAGES: usize = 16_384;
const MAX_REFS_PER_IMAGE: usize = 16_384;
const MAX_FRAMES_PER_IMAGE: usize = 65_536;

const RGB: u32 = 24;
const RGBA: u32 = 32;
const PNG: u32 = 100;

/// Taille d'une cellule en pixels, jamais nulle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellSize {
    pub width: u32,
    pub height: u32,
}

impl CellSize {
    pub fn new(width: usize, height: usize) -> Self {
        let clamp = |v: usize| v.clamp(1, 65_535) as u32;
        CellSize {
            width: clamp(width),
            height: clamp(height),
        }
    }
}

/// Identifiant stable d'une image, propre à un écran et jamais réutilisé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageId(pub u64);

/// Rectangle en pixels, origine en haut à gauche.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PixelRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Une image à dessiner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImagePlacement {
    pub image: ImageId,
    /// Change quand les pixels affichés changent (image d'animation,
    /// nouvelle transmission) : tant qu'elle ne bouge pas, une texture déjà
    /// créée reste bonne.
    pub revision: u64,
    /// Partie de l'image à montrer, en pixels de l'image.
    pub source: PixelRect,
    /// Où la dessiner, en pixels depuis le coin de la grille ; peut en
    /// dépasser, au rendu de rogner.
    pub dest: PixelRect,
    /// Négatif : sous le texte. Sous `i32::MIN / 2` : sous les fonds de
    /// cellule aussi.
    pub z: i32,
}

/// Pixels d'une image, partagés sans copie.
#[derive(Debug, Clone)]
pub struct ImagePixels {
    pub width: u32,
    pub height: u32,
    pub revision: u64,
    /// `width * height` pixels RVBA, alpha non prémultiplié.
    pub rgba: Arc<[u8]>,
}

/// Image d'animation, ou image entière pour la première.
#[derive(Debug, Clone)]
struct Frame {
    id: u32,
    /// Durée d'affichage en millisecondes ; 0 : jamais montrée seule.
    gap: u32,
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    base_frame_id: u32,
    bgcolor: u32,
    /// Données en RVB (3 octets par pixel), sinon RVBA.
    opaque: bool,
    alpha_blend: bool,
    transient: bool,
    data: Arc<[u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnimationState {
    Stopped,
    /// Le programme envoie encore des images : attendre après la dernière.
    Loading,
    Running,
}

/// Pixels affichés d'une image.
#[derive(Debug, Clone)]
struct Displayed {
    opaque: bool,
    data: Arc<[u8]>,
    /// Version RVBA d'une image RVB, faite à la première demande.
    rgba: OnceLock<Arc<[u8]>>,
}

/// Un placement.
#[derive(Debug, Clone, PartialEq)]
struct ImageRef {
    id: u64,
    client_id: u32,
    src_x: f32,
    src_y: f32,
    src_width: f32,
    src_height: f32,
    cell_x_offset: u32,
    cell_y_offset: u32,
    num_cols: u32,
    num_rows: u32,
    effective_num_cols: u32,
    effective_num_rows: u32,
    z_index: i32,
    start_row: i64,
    start_column: i64,
    /// (image, placement) par rapport auquel celui-ci est posé.
    parent: Option<(u64, u64)>,
    parent_offset: (i32, i32),
    /// Modèle pour les cellules U+10EEEE, jamais affiché lui-même.
    is_virtual: bool,
}

#[derive(Debug)]
struct Image {
    internal_id: u64,
    client_id: u32,
    client_number: u32,
    width: u32,
    height: u32,
    /// `None` tant que les données ne sont pas là.
    root: Option<Frame>,
    extra: Vec<Frame>,
    frame_id_counter: u32,
    ref_id_counter: u64,
    refs: BTreeMap<u64, ImageRef>,
    /// Rang du dernier usage, pour l'éviction.
    atime: u64,
    used_storage: usize,
    displayed: Option<Displayed>,
    revision: u64,
    animation_state: AnimationState,
    animation_duration: u64,
    /// 0 : première image ; n : `extra[n - 1]`.
    current_frame_index: usize,
    current_frame_shown_at: Option<Instant>,
    current_loop: u32,
    max_loops: u32,
}

impl Image {
    fn new(internal_id: u64) -> Self {
        Image {
            internal_id,
            client_id: 0,
            client_number: 0,
            width: 0,
            height: 0,
            root: None,
            extra: Vec::new(),
            frame_id_counter: 0,
            ref_id_counter: 0,
            refs: BTreeMap::new(),
            atime: 0,
            used_storage: 0,
            displayed: None,
            revision: 0,
            animation_state: AnimationState::Stopped,
            animation_duration: 0,
            current_frame_index: 0,
            current_frame_shown_at: None,
            current_loop: 0,
            max_loops: 0,
        }
    }

    fn cache_bytes(&self) -> usize {
        self.root
            .iter()
            .chain(&self.extra)
            .map(|f| f.data.len())
            .sum()
    }
}

/// Transmission en cours.
#[derive(Debug, Default)]
struct Load {
    /// Image attendue, tant que des morceaux doivent encore arriver.
    image: Option<u64>,
    /// Commande qui a ouvert la transmission.
    start: GraphicsCommand,
    buf: Vec<u8>,
    /// Octets acceptés en transmission directe.
    capacity: usize,
    data_sz: usize,
    width: u32,
    height: u32,
    opaque: bool,
}

impl Load {
    fn release(&mut self) {
        self.image = None;
        self.buf = Vec::new();
        self.capacity = 0;
    }
}

/// Ce dont une commande a besoin hors du gestionnaire.
pub(crate) struct Context<'a> {
    pub cell: CellSize,
    /// Curseur (colonne, ligne), déplacé par les placements.
    pub cursor: &'a mut (usize, usize),
    pub io: &'a mut dyn GraphicsIo,
    pub log: &'a mut Vec<String>,
}

/// Réponse « introuvable » et autres échecs : texte `CODE:message`.
type Outcome<T> = Result<T, String>;

const IMAGE_FILE_ERROR: &str = "EBADF:Failed to read image file";

/// Images d'une grille.
#[derive(Debug)]
pub(crate) struct GraphicsManager {
    images: BTreeMap<u64, Image>,
    image_id_counter: u64,
    use_counter: u64,
    load: Load,
    storage_limit: usize,
    used_storage: usize,
    /// Octets de toutes les images d'animation.
    cache_bytes: usize,
    /// Taille de cellule avec laquelle les placements ont été calculés.
    cell: Option<CellSize>,
    /// Des placements ont disparu depuis le dernier ménage des enfants.
    refs_removed: bool,
}

impl GraphicsManager {
    /// `first_id` sépare les identifiants d'image des deux grilles.
    pub fn new(first_id: u64) -> Self {
        GraphicsManager {
            images: BTreeMap::new(),
            image_id_counter: first_id,
            use_counter: 0,
            load: Load::default(),
            storage_limit: DEFAULT_STORAGE_LIMIT,
            used_storage: 0,
            cache_bytes: 0,
            cell: None,
            refs_removed: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    pub fn set_storage_limit(&mut self, bytes: usize) {
        self.storage_limit = bytes;
        if self.used_storage > bytes {
            self.apply_storage_quota(None);
        }
    }

    /// Pixels affichés d'une image.
    pub fn pixels(&self, id: u64) -> Option<ImagePixels> {
        let img = self.images.get(&id)?;
        let d = img.displayed.as_ref()?;
        let rgba = if d.opaque {
            d.rgba
                .get_or_init(|| load::rgb_to_rgba(&d.data).into())
                .clone()
        } else {
            d.data.clone()
        };
        Some(ImagePixels {
            width: img.width,
            height: img.height,
            revision: img.revision,
            rgba,
        })
    }

    // Images {{{

    fn touch(&mut self) -> u64 {
        self.use_counter += 1;
        self.use_counter
    }

    fn by_client_id(&self, id: u32) -> Option<u64> {
        if id == 0 {
            return None;
        }
        self.images
            .values()
            .find(|i| i.client_id == id)
            .map(|i| i.internal_id)
    }

    /// La plus récente des images de ce numéro.
    fn by_client_number(&self, number: u32) -> Option<u64> {
        if number == 0 {
            return None;
        }
        self.images
            .values()
            .rev()
            .find(|i| i.client_number == number)
            .map(|i| i.internal_id)
    }

    fn by_command(&self, g: &GraphicsCommand) -> Option<u64> {
        if g.id != 0 {
            self.by_client_id(g.id)
        } else {
            self.by_client_number(g.image_number)
        }
    }

    fn free_client_id(&self) -> u32 {
        let used: BTreeSet<u32> = self.images.values().map(|i| i.client_id).collect();
        (1..).find(|id| !used.contains(id)).unwrap_or(u32::MAX)
    }

    fn remove_image(&mut self, id: u64) {
        if let Some(img) = self.images.remove(&id) {
            self.used_storage = self.used_storage.saturating_sub(img.used_storage);
            self.cache_bytes = self.cache_bytes.saturating_sub(img.cache_bytes());
            self.refs_removed = true;
        }
    }

    fn remove_images(&mut self, skip: Option<u64>, predicate: impl Fn(&Image) -> bool) {
        let gone: Vec<u64> = self
            .images
            .values()
            .filter(|i| Some(i.internal_id) != skip && predicate(i))
            .map(|i| i.internal_id)
            .collect();
        for id in gone {
            self.remove_image(id);
        }
    }

    /// Ménage avant un ajout : images sans données, ou que rien ne peut plus
    /// désigner.
    fn trim_for_add(&mut self) {
        self.remove_images(None, |i| {
            i.root.is_none() || (i.client_id == 0 && i.refs.is_empty())
        });
    }

    /// Images sans données ou sans placement, sauf `skip`.
    fn trim(&mut self, skip: Option<u64>) {
        self.remove_images(skip, |i| i.root.is_none() || i.refs.is_empty());
    }

    fn apply_storage_quota(&mut self, added: Option<u64>) {
        self.trim(added);
        if self.used_storage < self.storage_limit && self.images.len() <= MAX_IMAGES {
            return;
        }
        let mut order: Vec<(bool, u64, u64)> = self
            .images
            .values()
            .map(|i| {
                let transient = i.root.as_ref().is_some_and(|f| f.transient);
                (!transient, i.atime, i.internal_id)
            })
            .collect();
        order.sort_unstable();
        for (_, _, id) in order {
            if self.used_storage <= self.storage_limit && self.images.len() <= MAX_IMAGES {
                break;
            }
            self.remove_image(id);
        }
        if self.images.is_empty() {
            self.used_storage = 0;
        }
    }

    // }}}

    // Chargement {{{

    /// Prépare une transmission. Le tampon grandit avec les données reçues,
    /// jamais d'après la seule taille annoncée.
    fn start_load(&mut self, g: &GraphicsCommand, image: u64) -> Outcome<()> {
        self.load.release();
        let mut l = Load {
            image: None,
            start: *g,
            width: g.data_width,
            height: g.data_height,
            ..Load::default()
        };
        let fmt = format_of(g);
        match fmt {
            PNG => {
                if g.data_sz as usize > MAX_DATA_SZ {
                    return Err("EINVAL:PNG data size too large".to_owned());
                }
                l.data_sz = if g.data_sz == 0 {
                    1024 * 100
                } else {
                    g.data_sz as usize
                };
            }
            RGB | RGBA => {
                l.opaque = fmt == RGB;
                // Dimensions déjà bornées à MAX_IMAGE_DIMENSION.
                l.data_sz = pixel_bytes(g.data_width, g.data_height, l.opaque);
                if l.data_sz == 0 {
                    return Err("EINVAL:Zero width/height not allowed".to_owned());
                }
            }
            _ => return Err(format!("EINVAL:Unknown image format: {fmt}")),
        }
        l.image = Some(image);
        l.capacity = l.data_sz + if g.compressed != 0 { 1024 } else { 10 };
        self.load = l;
        Ok(())
    }

    /// Reçoit un morceau ou lit le fichier ; vrai si tout est là.
    fn load_data(
        &mut self,
        g: &GraphicsCommand,
        payload: &[u8],
        ctx: &mut Context<'_>,
    ) -> Outcome<bool> {
        let fmt = format_of(g);
        let l = &mut self.load;
        let medium = match g.transmission_type {
            0 | b'd' => {
                if l.capacity.saturating_sub(l.buf.len()) < payload.len() {
                    let needed = l.buf.len() + payload.len();
                    if needed > MAX_DATA_SZ || fmt != PNG {
                        return Err("EFBIG:Too much data".to_owned());
                    }
                    l.capacity = (2 * l.capacity).min(MAX_DATA_SZ).max(needed);
                }
                if l.buf.try_reserve(payload.len()).is_err() {
                    return Err("ENOMEM:Out of memory".to_owned());
                }
                l.buf.extend_from_slice(payload);
                return Ok(g.more == 0);
            }
            b'f' => Medium::File,
            b't' => Medium::TemporaryFile,
            b's' => Medium::SharedMemory,
            t => {
                return Err(format!(
                    "EINVAL:Unknown transmission type: {}",
                    char::from(t)
                ));
            }
        };
        if payload.len() > 2048 {
            return Err("EINVAL:Filename too long".to_owned());
        }
        // Données à décompresser : il les faut toutes. Sinon, lire plus que
        // la taille attendue ne sert à rien.
        let max = if g.compressed != 0 || fmt == PNG {
            MAX_DATA_SZ
        } else {
            l.data_sz
        };
        let req = ReadRequest {
            medium,
            name: payload,
            size: g.data_sz as usize,
            offset: u64::from(g.data_offset),
            max,
        };
        match ctx.io.read(&req) {
            Ok(data) if data.len() <= max => {
                l.buf = data;
                Ok(true)
            }
            Ok(_) => Err(IMAGE_FILE_ERROR.to_owned()),
            Err(e) => {
                // Le détail ne va qu'au journal : le programme n'a pas à
                // savoir ce qui existe ou non.
                ctx.log.push(format!("Failed to read image file: {e}"));
                Err(IMAGE_FILE_ERROR.to_owned())
            }
        }
    }

    /// Décompresse ce qui vient d'être chargé et vérifie sa taille.
    fn process_data(&mut self, g: &GraphicsCommand) -> Outcome<()> {
        let l = &mut self.load;
        l.image = None;
        if g.compressed == b'z' {
            l.buf = load::inflate_zlib(&l.buf, l.data_sz)?;
        }
        if format_of(g) == PNG {
            let d = load::decode_png(&l.buf)?;
            l.width = d.width;
            l.height = d.height;
            l.data_sz = d.rgba.len();
            l.buf = d.rgba;
        }
        if l.buf.len() < l.data_sz {
            return Err(if matches!(g.transmission_type, b'f' | b't' | b's') {
                // La taille lue en dirait trop sur le fichier.
                IMAGE_FILE_ERROR.to_owned()
            } else {
                format!(
                    "ENODATA:Insufficient image data: {} < {}",
                    l.buf.len(),
                    l.data_sz
                )
            });
        }
        l.buf.truncate(l.data_sz);
        Ok(())
    }

    /// `a=t`, `a=T`, `a=q` : rend l'image, `None` s'il manque des morceaux.
    fn add(
        &mut self,
        g: &GraphicsCommand,
        payload: &[u8],
        client_id: u32,
        is_query: bool,
        ctx: &mut Context<'_>,
    ) -> Outcome<Option<u64>> {
        let direct = matches!(g.transmission_type, 0 | b'd');
        let mut g = *g;
        let id = match self.load.image.filter(|_| direct) {
            Some(id) => {
                let more = g.more;
                g = self.load.start;
                g.more = more;
                if !self.images.contains_key(&id) {
                    return Err(
                        "EILSEQ:More payload loading refers to non-existent image".to_owned()
                    );
                }
                id
            }
            None => {
                self.load.release();
                self.load.start = g;
                self.load.start.id = client_id;
                if g.data_width > MAX_IMAGE_DIMENSION || g.data_height > MAX_IMAGE_DIMENSION {
                    return Err(too_large());
                }
                self.trim_for_add();
                let id = self.open_image(client_id, g.image_number);
                g.id = self.images.get(&id).map_or(0, |i| i.client_id);
                self.start_load(&g, id)?;
                id
            }
        };
        if !self.load_data(&g, payload, ctx)? {
            return Ok(None);
        }
        self.process_data(&g)?;
        let l = &self.load;
        let required = pixel_bytes(l.width, l.height, l.opaque);
        if l.data_sz != required {
            return Err(format!(
                "EINVAL:Image dimensions: {}x{} do not match data size: {}, expected size: {required}",
                l.width, l.height, l.data_sz
            ));
        }
        let (width, height, opaque) = (l.width, l.height, l.opaque);
        let data: Arc<[u8]> = if is_query {
            Arc::from([])
        } else {
            std::mem::take(&mut self.load.buf).into()
        };
        let Some(img) = self.images.get_mut(&id) else {
            return Ok(None);
        };
        img.width = width;
        img.height = height;
        img.frame_id_counter += 1;
        let frame = Frame {
            id: img.frame_id_counter,
            gap: 0,
            width,
            height,
            x: 0,
            y: 0,
            base_frame_id: 0,
            bgcolor: 0,
            opaque,
            alpha_blend: false,
            transient: g.transient(),
            data,
        };
        if !is_query {
            img.used_storage = required;
            self.used_storage += required;
            self.cache_bytes += required;
        }
        img.root = Some(frame);
        if !is_query {
            img.show_current_frame(Instant::now());
        }
        Ok(Some(id))
    }

    /// Image de cet identifiant, vidée, ou nouvelle image.
    fn open_image(&mut self, client_id: u32, number: u32) -> u64 {
        let atime = self.touch();
        if let Some(id) = self.by_client_id(client_id)
            && let Some(img) = self.images.get_mut(&id)
        {
            self.used_storage = self.used_storage.saturating_sub(img.used_storage);
            self.cache_bytes = self.cache_bytes.saturating_sub(img.cache_bytes());
            self.refs_removed = true;
            *img = Image {
                client_id: img.client_id,
                client_number: img.client_number,
                frame_id_counter: img.frame_id_counter,
                ref_id_counter: img.ref_id_counter,
                revision: img.revision + 1,
                atime,
                ..Image::new(id)
            };
            return id;
        }
        self.image_id_counter += 1;
        let mut img = Image::new(self.image_id_counter);
        img.atime = atime;
        img.client_number = number;
        img.client_id = if client_id == 0 && number != 0 {
            self.free_client_id()
        } else {
            client_id
        };
        let id = img.internal_id;
        self.images.insert(id, img);
        id
    }

    // }}}

    /// Exécute une commande ; rend la réponse à envoyer (contenu de l'APC).
    pub fn handle_command(
        &mut self,
        g: &GraphicsCommand,
        payload: &[u8],
        mut ctx: Context<'_>,
    ) -> Option<String> {
        self.rescale(ctx.cell);
        let ans = self.dispatch(g, payload, &mut ctx);
        self.prune_orphans();
        ans
    }

    fn dispatch(
        &mut self,
        g: &GraphicsCommand,
        payload: &[u8],
        ctx: &mut Context<'_>,
    ) -> Option<String> {
        if g.id != 0 && g.image_number != 0 {
            return respond(
                g,
                Err("EINVAL:Must not specify both image id and image number"),
                "",
            );
        }
        let has_target = g.id != 0 || g.image_number != 0;
        let mut action = g.action;
        if action == 0 && self.load.image.is_some() && self.load.start.action == b'f' {
            // Un morceau de suite ne dit pas l'action : celle du premier.
            action = b'f';
        }
        match action {
            0 | b't' | b'T' | b'q' => self.handle_transmission(g, payload, ctx),
            b'a' | b'f' => {
                if !has_target && self.load.image.is_none() {
                    ctx.log
                        .push("Add frame data command without image id or number".to_owned());
                    return None;
                }
                let target = self.load.image.or_else(|| self.by_command(g));
                let Some(id) = target.filter(|id| self.images.contains_key(id)) else {
                    return respond(g, Err(&no_such_image(g)), "");
                };
                if action == b'a' {
                    self.control_animation(id, g);
                    return None;
                }
                let mut ag = *g;
                ag.action = action;
                if !has_target {
                    // Morceau de suite : la réponse désigne quand même
                    // l'image.
                    ag.id = self.load.start.id;
                    ag.image_number = self.load.start.image_number;
                }
                let result = self.add_frame(&mut ag, id, payload, ctx);
                if result.is_err() || self.load.image.is_none() {
                    self.load.release();
                }
                if ag.num_lines == 0 {
                    ag.num_lines = self.load.start.num_lines;
                }
                ag.quiet = if g.quiet != 0 {
                    g.quiet
                } else {
                    self.load.start.quiet
                };
                respond_loaded(&ag, &result)
            }
            b'p' => {
                if !has_target {
                    ctx.log
                        .push("Put graphics command without image id or number".to_owned());
                    return None;
                }
                let (image_id, result) = self.put(g, None, ctx);
                let rg = GraphicsCommand { id: image_id, ..*g };
                respond(&rg, result.as_ref().map(|()| true).map_err(|e| &**e), "")
            }
            b'd' => {
                self.delete(g, ctx);
                None
            }
            b'c' => {
                if !has_target {
                    ctx.log
                        .push("Compose frame data command without image id or number".to_owned());
                    return None;
                }
                let result = match self.by_command(g) {
                    Some(id) => self.compose_frames(id, g),
                    None => Err(no_such_image(g)),
                };
                respond(g, result.as_ref().map(|()| true).map_err(|e| &**e), "")
            }
            a => {
                ctx.log.push(format!(
                    "Unknown graphics command action: {}",
                    char::from(a)
                ));
                None
            }
        }
    }

    fn handle_transmission(
        &mut self,
        g: &GraphicsCommand,
        payload: &[u8],
        ctx: &mut Context<'_>,
    ) -> Option<String> {
        let is_query = g.action == b'q';
        // Une question est répondue sous l'identifiant qu'elle porte, sans
        // toucher à l'image qui l'a déjà.
        let asked = GraphicsCommand {
            id: g.id,
            quiet: g.quiet,
            ..GraphicsCommand::default()
        };
        if is_query && g.id == 0 {
            ctx.log
                .push("Query graphics command without image id".to_owned());
            return None;
        }
        if is_query && g.report_supported != 0 {
            return respond(&asked, Ok(true), &supported_keys(g));
        }
        let client_id = if is_query { 0 } else { g.id };
        let result = self.add(g, payload, client_id, is_query, ctx);
        if result.is_err() || self.load.image.is_none() {
            self.load.release();
        }
        if g.quiet != 0 {
            self.load.start.quiet = g.quiet;
        }
        let start = self.load.start;
        let ans = respond_loaded(if is_query { &asked } else { &start }, &result);
        let added = result.ok().flatten();
        if start.action == b'T'
            && let Some(id) = added
        {
            // L'échec du placement reste muet : la réponse est déjà faite.
            let _ = self.put(&start, Some(id), ctx);
        }
        if is_query {
            self.trim_for_add();
        }
        if self.used_storage > self.storage_limit || self.images.len() > MAX_IMAGES {
            self.apply_storage_quota(added);
        }
        ans
    }
}

fn format_of(g: &GraphicsCommand) -> u32 {
    if g.format == 0 { RGBA } else { g.format }
}

/// Octets d'une image ; les dimensions sont bornées par l'appelant.
fn pixel_bytes(width: u32, height: u32, opaque: bool) -> usize {
    width as usize * height as usize * bpp(opaque)
}

fn bpp(opaque: bool) -> usize {
    if opaque { 3 } else { 4 }
}

fn too_large() -> String {
    format!("EINVAL:Image too large, width or height greater than {MAX_IMAGE_DIMENSION}")
}

fn no_such_image(g: &GraphicsCommand) -> String {
    format!(
        "ENOENT:Animation command refers to non-existent image with id: {} and number: {}",
        g.id, g.image_number
    )
}

fn respond_loaded(g: &GraphicsCommand, result: &Outcome<Option<u64>>) -> Option<String> {
    respond(
        g,
        result.as_ref().map(Option::is_some).map_err(|e| &**e),
        "",
    )
}

/// Compose une réponse. `Ok(false)` : rien n'est encore fait, se taire.
fn respond(g: &GraphicsCommand, result: Result<bool, &str>, extra_keys: &str) -> Option<String> {
    use std::fmt::Write;
    if g.quiet > 1 || (g.quiet == 1 && result.is_ok()) {
        return None;
    }
    if (g.id == 0 && g.image_number == 0) || result == Ok(false) {
        return None;
    }
    let mut s = String::from("G");
    let mut sep = "";
    if g.id != 0 {
        let _ = write!(s, "i={}", g.id);
        sep = ",";
    }
    if g.image_number != 0 {
        let _ = write!(s, "{sep}I={}", g.image_number);
    }
    if g.placement_id != 0 {
        let _ = write!(s, ",p={}", g.placement_id);
    }
    if g.num_lines != 0 && matches!(g.action, b'f' | b'a') {
        let _ = write!(s, ",r={}", g.num_lines);
    }
    match result {
        Ok(_) => {
            s.push_str(extra_keys);
            s.push_str(";OK");
        }
        Err(msg) => {
            s.push(';');
            // Le texte peut venir d'un décodeur : rien qui puisse clore la
            // séquence ou en ouvrir une autre.
            s.extend(
                msg.chars()
                    .take(511)
                    .map(|c| if (' '..='~').contains(&c) { c } else { '?' }),
            );
        }
    }
    Some(s)
}

/// Réponse à `a=q,e=…` : les clés de la question que cette action comprend.
fn supported_keys(g: &GraphicsCommand) -> String {
    use std::fmt::Write;
    let action = g.report_supported;
    if !b"tTqpdfac".contains(&action) {
        return String::new();
    }
    let mut s = format!(",e={}", char::from(action));
    let flag = |s: &mut String, key: char, v: u8| {
        if v != 0 {
            let _ = write!(s, ",{key}={}", char::from(v));
        }
    };
    let num = |s: &mut String, key: char, v: i64| {
        if v != 0 {
            let _ = write!(s, ",{key}={v}");
        }
    };
    let nums = |s: &mut String, keys: &[(char, u32)]| {
        for &(k, v) in keys {
            num(s, k, v.into());
        }
    };
    let one = |v: u32| if v == 1 { 1 } else { 0 };
    let up_to = |v: u32, max: u32| if v <= max { v } else { 0 };
    if matches!(action, b't' | b'T' | b'q' | b'f') {
        flag(&mut s, 't', g.transmission_type);
        flag(&mut s, 'o', g.compressed);
        if matches!(g.format, RGB | RGBA | PNG) {
            num(&mut s, 'f', g.format.into());
        }
        nums(
            &mut s,
            &[
                ('s', up_to(g.data_width, MAX_IMAGE_DIMENSION)),
                ('v', up_to(g.data_height, MAX_IMAGE_DIMENSION)),
                ('S', g.data_sz),
                ('O', g.data_offset),
                ('N', one(g.usage_hints)),
            ],
        );
    }
    match action {
        b'f' => {
            nums(
                &mut s,
                &[
                    ('x', g.x_offset),
                    ('y', g.y_offset),
                    ('c', g.num_cells),
                    ('r', g.num_lines),
                ],
            );
            num(&mut s, 'z', g.gap().into());
            nums(&mut s, &[('X', one(g.blend_mode())), ('Y', g.bgcolor())]);
        }
        b'T' | b'p' => {
            nums(
                &mut s,
                &[
                    ('p', g.placement_id),
                    ('x', g.x_offset),
                    ('y', g.y_offset),
                    ('w', g.width),
                    ('h', g.height),
                    ('X', g.cell_x_offset),
                    ('Y', g.cell_y_offset),
                    ('c', g.num_cells),
                    ('r', g.num_lines),
                    ('C', one(g.cursor_movement)),
                    ('U', one(g.unicode_placement)),
                ],
            );
            num(&mut s, 'z', g.z_index.into());
            nums(&mut s, &[('P', g.parent_id), ('Q', g.parent_placement_id)]);
            num(&mut s, 'H', g.offset_from_parent_x.into());
            num(&mut s, 'V', g.offset_from_parent_y.into());
        }
        b'd' => {
            flag(&mut s, 'd', g.delete_action);
            nums(
                &mut s,
                &[('p', g.placement_id), ('x', g.x_offset), ('y', g.y_offset)],
            );
            num(&mut s, 'z', g.z_index.into());
        }
        b'a' => {
            nums(
                &mut s,
                &[
                    ('s', up_to(g.animation_state(), 3)),
                    ('v', g.loop_count()),
                    ('r', g.frame_number()),
                    ('c', g.other_frame_number()),
                ],
            );
            num(&mut s, 'z', g.gap().into());
        }
        b'c' => nums(
            &mut s,
            &[
                ('r', g.frame_number()),
                ('c', g.other_frame_number()),
                ('x', g.x_offset),
                ('y', g.y_offset),
                ('w', g.width),
                ('h', g.height),
                ('X', g.cell_x_offset),
                ('Y', g.cell_y_offset),
                ('C', one(g.compose_mode())),
            ],
        ),
        _ => {}
    }
    s
}
