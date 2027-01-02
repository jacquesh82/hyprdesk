use crate::{
    fs::{Signal, cancelled},
    model::{Entry, Kind},
};
use iced::widget::image::Handle;
use rustix::fs::{CWD, Mode, OFlags};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Clone)]
pub enum Preview {
    Image {
        handle: Handle,
        dimensions: (u32, u32),
    },
    /// Un GIF, un PNG animé (APNG) ou un WebP animé : ses images, jouées en
    /// boucle (MLG-603).
    Animation {
        frames: std::sync::Arc<Animation>,
        dimensions: (u32, u32),
    },
    Text(String),
    Markdown(Vec<iced::widget::markdown::Item>),
    Link(PathBuf),
    Hex {
        elf: bool,
        content: String,
    },
    Details,
    /// Une page d'un document de bureautique converti par LibreOffice, par
    /// la crate commune du Coup d'œil (MLG-463) : `page` sur les `pages`
    /// premières rendues.
    Document {
        handle: Handle,
        dimensions: (u32, u32),
        page: u32,
        pages: u32,
        note: Option<String>,
    },
    /// Une page HTML rendue par Firefox, et sa source (montrée seule si
    /// Firefox manque, avec la note qui le dit).
    Web {
        image: Option<(Handle, (u32, u32))>,
        source: String,
        note: Option<String>,
    },
    /// Un son ou une vidéo : vignette ou pochette, sinon forme d'onde, et ce
    /// qu'en dit `ffprobe`.
    Media {
        image: Option<(Handle, (u32, u32))>,
        wave: Vec<f32>,
        facts: Vec<(&'static str, String)>,
        note: Option<String>,
    },
    /// Un modèle 3D (GLB), qu'on tourne à la souris, et son image fixe.
    Model {
        model: std::sync::Arc<hyprdesk_preview::modele::Modèle>,
        image: Handle,
    },
    /// Le contenu d'une archive (MLG-592) ; `locked` : ses noms sont
    /// chiffrés, la fenêtre d'archive demandera le mot de passe.
    Archive {
        tree: std::sync::Arc<crate::archive_content::Tree>,
        truncated: bool,
        locked: bool,
    },
}

/// Les images d'une animation, chacune avec sa durée, et l'instant d'où se
/// compte la lecture.
#[derive(Debug)]
pub struct Animation {
    pub frames: Vec<(Handle, Duration)>,
    pub total: Duration,
    pub epoch: Instant,
}

impl Animation {
    /// L'image à montrer maintenant.
    pub fn current(&self) -> &Handle {
        self.at(self.epoch.elapsed())
    }

    /// L'image à `elapsed` du début, la boucle comprise.
    pub fn at(&self, elapsed: Duration) -> &Handle {
        let total = self.total.as_millis().max(1);
        let mut left = elapsed.as_millis() % total;
        for (handle, delay) in &self.frames {
            let delay = delay.as_millis();
            if left < delay {
                return handle;
            }
            left -= delay;
        }
        &self.frames[0].0
    }

    /// Le délai le plus court entre deux images : le rythme du rafraîchissement.
    pub fn tick(&self) -> Duration {
        self.frames
            .iter()
            .map(|(_, delay)| *delay)
            .min()
            .unwrap_or(FRAME_DEFAULT)
    }
}

/// Le délai d'une image qui n'en dit pas (ou presque pas) : 100 ms, comme les
/// navigateurs.
const FRAME_DEFAULT: Duration = Duration::from_millis(100);
/// Bornes d'une animation : nombre d'images et mémoire de ses images réduites.
const FRAMES_MAX: usize = 600;
const FRAMES_BYTES: usize = 192 * 1024 * 1024;
/// Grand côté sous lequel une animation trop longue est coupée plutôt que
/// réduite encore.
const FRAMES_EDGE_MIN: u32 = 320;

/// Les images d'une animation, réduites à `edge` et tenues dans `budget`
/// octets : une animation qui déborde est réduite de moitié, images déjà lues
/// comprises, et n'est coupée qu'une fois petite (MLG-636).
pub(crate) fn collect_frames(
    frames: image::Frames<'_>,
    (width, height): (u32, u32),
    edge: u32,
    budget: usize,
    cancel: &Signal,
) -> Result<Vec<(Handle, Duration)>, String> {
    let bytes = |(w, h): (u32, u32)| w as usize * h as usize * 4;
    // Chaque image tient sous le seuil d'un téléversement immédiat : au-delà,
    // elle arrive en retard et l'animation clignote (voir `bands`).
    let sync = ((crate::bands::SYNC_UPLOAD - 1) as f64
        / (f64::from(width) * f64::from(height) * 4.).max(1.))
    .sqrt();
    let scale = (f64::from(edge) / f64::from(width.max(height).max(1)))
        .min(sync)
        .min(1.);
    let side = |v: u32| ((f64::from(v) * scale) as u32).max(1);
    let mut size = (side(width), side(height));
    let mut out: Vec<(image::RgbaImage, Duration)> = Vec::new();
    for frame in frames {
        if cancelled(cancel).is_err() {
            return Err("Cancelled / Annulé".into());
        }
        let Ok(frame) = frame else {
            break;
        };
        let (numer, denom) = frame.delay().numer_denom_ms();
        let millis = u64::from(numer) / u64::from(denom.max(1));
        let delay = if millis <= 10 {
            FRAME_DEFAULT
        } else {
            Duration::from_millis(millis)
        };
        while (out.len() + 1) * bytes(size) > budget && size.0.max(size.1) / 2 >= FRAMES_EDGE_MIN {
            size = ((size.0 / 2).max(1), (size.1 / 2).max(1));
            for (image, _) in &mut out {
                *image = image::imageops::thumbnail(image, size.0, size.1);
            }
        }
        if out.len() >= FRAMES_MAX || (out.len() + 1) * bytes(size) > budget {
            break;
        }
        let image = frame.into_buffer();
        let image = if image.dimensions() == size {
            image
        } else {
            image::imageops::thumbnail(&image, size.0, size.1)
        };
        out.push((image, delay));
    }
    Ok(out
        .into_iter()
        .map(|(image, delay)| {
            let (w, h) = image.dimensions();
            (Handle::from_rgba(w, h, image.into_raw()), delay)
        })
        .collect())
}

/// Les images d'un GIF, d'un APNG ou d'un WebP animé, réduites à `edge` ;
/// `None` : une image fixe (ou illisible, que le rendu ordinaire dira).
fn animation(entry: &Entry, edge: u32, cancel: &Signal) -> Option<Result<Preview, String>> {
    use image::{AnimationDecoder, ImageDecoder, codecs};
    use std::io::Cursor;
    if entry.size > 64 * 1024 * 1024 {
        return None;
    }
    // Le début dit s'il y a une animation, sans lire toute une grande image
    // fixe : un PNG animé déclare `acTL` avant ses données, un WebP `ANIM`.
    let head = read_prefix(&entry.path, 256 * 1024).ok()?;
    let find = |needle: &[u8]| head.windows(needle.len()).position(|w| w == needle);
    match image::guess_format(&head).ok()? {
        image::ImageFormat::Gif => {}
        image::ImageFormat::Png => match (find(b"acTL"), find(b"IDAT")) {
            (Some(actl), Some(idat)) if actl < idat => {}
            (Some(_), None) => {}
            _ => return None,
        },
        image::ImageFormat::WebP if find(b"ANIM").is_some() => {}
        _ => return None,
    }
    let data = read_prefix(&entry.path, 64 * 1024 * 1024).ok()?;
    let reader = || Cursor::new(data.as_slice());
    let (dimensions, frames) = match image::guess_format(&data).ok()? {
        image::ImageFormat::Gif => {
            let decoder = codecs::gif::GifDecoder::new(reader()).ok()?;
            (decoder.dimensions(), decoder.into_frames())
        }
        image::ImageFormat::Png => {
            let decoder = codecs::png::PngDecoder::new(reader()).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            (decoder.dimensions(), decoder.apng().ok()?.into_frames())
        }
        image::ImageFormat::WebP => {
            let decoder = codecs::webp::WebPDecoder::new(reader()).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            (decoder.dimensions(), decoder.into_frames())
        }
        _ => return None,
    };
    let (width, height) = dimensions;
    if width == 0 || height == 0 || width > 12_000 || height > 12_000 {
        return None;
    }
    let out = match collect_frames(frames, dimensions, edge, FRAMES_BYTES, cancel) {
        Ok(out) => out,
        Err(error) => return Some(Err(error)),
    };
    if out.len() < 2 {
        // Une seule image : le rendu ordinaire suffit.
        return None;
    }
    let total = out.iter().map(|(_, delay)| *delay).sum();
    Some(Ok(Preview::Animation {
        frames: std::sync::Arc::new(Animation {
            frames: out,
            total,
            epoch: Instant::now(),
        }),
        dimensions,
    }))
}

/// Au-delà, une archive lue d'un bout à l'autre (tar compressé) n'est pas
/// listée pour l'aperçu.
const STREAMED_ARCHIVE: u64 = 512 * 1024 * 1024;

/// L'aperçu d'une archive : sa liste ; sinon sa fiche (outil absent,
/// archive trop longue à lire).
fn archive_preview(entry: &Entry, cancel: &Signal) -> Result<Preview, String> {
    let indexed = crate::archive_content::indexed(&entry.path);
    if !indexed && entry.size > STREAMED_ARCHIVE {
        return Ok(Preview::Details);
    }
    match crate::archive_content::list(&entry.path, None, cancel) {
        Ok(listing) => Ok(Preview::Archive {
            tree: std::sync::Arc::new(crate::archive_content::Tree::build(&listing.members)),
            truncated: listing.truncated,
            locked: false,
        }),
        Err(error) if crate::archive::locked(&error).is_some() => Ok(Preview::Archive {
            tree: Default::default(),
            truncated: false,
            locked: true,
        }),
        Err(_) if cancelled(cancel).is_err() => Err("Cancelled".into()),
        Err(_) => Ok(Preview::Details),
    }
}

pub trait PreviewProvider {
    fn supports(&self, entry: &Entry) -> bool;
    fn load(&self, entry: &Entry, edge: u32, cancel: &Signal) -> Result<Preview, String>;
}

struct Raster;
struct Vector;
struct Text;
struct Pdf(u32);

impl PreviewProvider for Raster {
    fn supports(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Image && !is_svg(entry)
    }

    fn load(&self, entry: &Entry, edge: u32, cancel: &Signal) -> Result<Preview, String> {
        let file = open_regular(&entry.path).map_err(|e| e.to_string())?;
        if file.metadata().map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
            return Err("Image exceeds 64 MiB / Image de plus de 64 Mio".into());
        }
        let mut reader = image::ImageReader::new(BufReader::new(file))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(12_000);
        limits.max_image_height = Some(12_000);
        limits.max_alloc = Some(112 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().map_err(|e| e.to_string())?;
        cancelled(cancel).map_err(|e| e.to_string())?;
        let dimensions = (image.width(), image.height());
        let rgba = if image.width().max(image.height()) > edge {
            image.thumbnail(edge, edge).into_rgba8()
        } else {
            image.into_rgba8()
        };
        let handle = Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw());
        Ok(Preview::Image { handle, dimensions })
    }
}

fn is_svg(entry: &Entry) -> bool {
    entry
        .path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

impl PreviewProvider for Vector {
    fn supports(&self, entry: &Entry) -> bool {
        is_svg(entry)
    }

    fn load(&self, entry: &Entry, edge: u32, cancel: &Signal) -> Result<Preview, String> {
        let data = read_prefix(&entry.path, 512 * 1024 + 1).map_err(|e| e.to_string())?;
        if data.len() > 512 * 1024 || data.starts_with(&[0x1f, 0x8b]) {
            return Err("SVG exceeds preview limits / SVG hors limites d’aperçu".into());
        }
        cancelled(cancel).map_err(|e| e.to_string())?;
        render_svg(&data, edge)
    }
}

pub fn render_svg(data: &[u8], edge: u32) -> Result<Preview, String> {
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers {
        image_href: resvg::usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree =
        resvg::usvg::Tree::from_data(data, &options, &resolvers).map_err(|e| e.to_string())?;
    let size = tree.size();
    let scale = edge as f32 / size.width().max(size.height());
    let width = (size.width() * scale).ceil().max(1.) as u32;
    let height = (size.height() * scale).ceil().max(1.) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).ok_or("SVG allocation failed")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        })
        .collect();
    Ok(Preview::Image {
        handle: Handle::from_rgba(width, height, rgba),
        dimensions: (size.width() as u32, size.height() as u32),
    })
}

impl PreviewProvider for Text {
    fn supports(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Text
    }

    fn load(&self, entry: &Entry, _edge: u32, cancel: &Signal) -> Result<Preview, String> {
        cancelled(cancel).map_err(|e| e.to_string())?;
        let content = read_text(&entry.path, 64 * 1024)
            .map_err(|e| e.to_string())?
            .ok_or("Binary content / Contenu binaire")?;
        let markdown = entry
            .path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
        if markdown {
            Ok(Preview::Markdown(
                iced::widget::markdown::parse(&content).collect(),
            ))
        } else {
            Ok(Preview::Text(content))
        }
    }
}

impl PreviewProvider for Pdf {
    fn supports(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Pdf
    }

    fn load(&self, entry: &Entry, edge: u32, cancel: &Signal) -> Result<Preview, String> {
        let input = open_regular(&entry.path).map_err(|error| error.to_string())?;
        if input.metadata().map_err(|error| error.to_string())?.len() > 64 * 1024 * 1024 {
            return Err("PDF exceeds 64 MiB / PDF de plus de 64 Mio".into());
        }
        let mut output = tempfile::tempfile().map_err(|error| error.to_string())?;
        let page = self.0.to_string();
        let edge = edge.min(1600).to_string();
        let mut backend = Command::new("prlimit")
            .args([
                "--as=536870912",
                "--cpu=4",
                "--fsize=16777216",
                "--",
                "pdftoppm",
            ])
            .args([
                "-q",
                "-hide-annotations",
                "-f",
                &page,
                "-l",
                &page,
                "-scale-to",
                &edge,
                "-png",
                "-singlefile",
                "-",
            ])
            .stdin(input)
            .stdout(output.try_clone().map_err(|error| error.to_string())?)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("Poppler · {error}"))?;
        let start = Instant::now();
        loop {
            if cancelled(cancel).is_err() || start.elapsed() > Duration::from_secs(5) {
                let _ = backend.kill();
                let _ = backend.wait();
                return Err(
                    "PDF preview cancelled or timed out / Aperçu PDF annulé ou délai dépassé"
                        .into(),
                );
            }
            match backend.try_wait().map_err(|error| error.to_string())? {
                Some(status) if status.success() => break,
                Some(status) => return Err(format!("Poppler · {status}")),
                None => std::thread::sleep(Duration::from_millis(25)),
            }
        }
        output
            .seek(SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
        let mut reader =
            image::ImageReader::with_format(BufReader::new(output), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1600);
        limits.max_image_height = Some(1600);
        limits.max_alloc = Some(20 * 1024 * 1024);
        reader.limits(limits);
        let rgba = reader
            .decode()
            .map_err(|error| format!("PDF · {error}"))?
            .into_rgba8();
        let dimensions = (rgba.width(), rgba.height());
        Ok(Preview::Image {
            handle: Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw()),
            dimensions,
        })
    }
}

/// L'aperçu fixe de `entry` (vignettes : la première image d'une animation).
pub fn load(entry: &Entry, edge: u32, cancel: &Signal) -> Result<Preview, String> {
    load_inner(entry, edge, 1, false, false, cancel)
}

/// Un fichier que la grille et la galerie montrent par son contenu : une
/// image ou une vidéo. Un lien garde son icône.
pub fn has_thumbnail(entry: &Entry) -> bool {
    !entry.link && !entry.is_dir() && (entry.kind == Kind::Image || is_video(entry))
}

pub fn is_video(entry: &Entry) -> bool {
    common_kind(&entry.name.to_string_lossy()) == Some(Common::Video)
}

/// La vignette de `entry` ; `None` : illisible, l'icône du type reste.
pub fn thumbnail(entry: &Entry, edge: u32, cancel: &Signal) -> Option<Handle> {
    if is_video(entry) {
        cancelled(cancel).ok()?;
        return hyprdesk_preview::rendu::vignette_vidéo(&entry.path, edge, &executable)
            .map(|p| pixels(p).0);
    }
    match load(entry, edge, cancel) {
        Ok(Preview::Image { handle, .. }) => Some(handle),
        _ => None,
    }
}

/// L'aperçu de `entry` ; `page` : la page d'un PDF ou d'un document ;
/// `hex` : un binaire inconnu se montre en hexadécimal (option des
/// préférences), sinon sa fiche.
pub fn load_page(
    entry: &Entry,
    edge: u32,
    page: u32,
    hex: bool,
    cancel: &Signal,
) -> Result<Preview, String> {
    load_inner(entry, edge, page, hex, true, cancel)
}

fn load_inner(
    entry: &Entry,
    edge: u32,
    page: u32,
    hex: bool,
    animate: bool,
    cancel: &Signal,
) -> Result<Preview, String> {
    cancelled(cancel).map_err(|e| e.to_string())?;
    if entry.link {
        return fs::read_link(&entry.path)
            .map(Preview::Link)
            .map_err(|e| e.to_string());
    }
    if entry.is_dir() || entry.kind == Kind::Special {
        return Ok(Preview::Details);
    }
    if crate::archive::is_archive(&entry.path) {
        return archive_preview(entry, cancel);
    }
    if animate
        && entry.kind == Kind::Image
        && !entry.link
        && let Some(preview) = animation(entry, edge, cancel)
    {
        return preview;
    }
    // Le commun avant le texte : une page HTML est aussi du texte.
    let providers: [&dyn PreviewProvider; 5] = [&Vector, &Raster, &Shared(page), &Text, &Pdf(page)];
    if let Some(provider) = providers.iter().find(|provider| provider.supports(entry)) {
        return provider.load(entry, edge, cancel);
    }
    if let Some(content) = read_text(&entry.path, 16 * 1024).map_err(|e| e.to_string())? {
        return Ok(Preview::Text(content));
    }
    // Un binaire inconnu : sa fiche, son début en hexadécimal sur demande.
    if !hex {
        return Ok(Preview::Details);
    }
    let data = read_prefix(&entry.path, 256).map_err(|e| e.to_string())?;
    let mut content = String::new();
    use std::fmt::Write;
    for (row, bytes) in data.chunks(16).enumerate() {
        let _ = write!(content, "{:04x}   ", row * 16);
        for byte in bytes {
            let _ = write!(content, "{byte:02x} ");
        }
        content.push('\n');
    }
    Ok(Preview::Hex {
        elf: data.starts_with(b"\x7fELF"),
        content,
    })
}

// --- Rendus de la crate commune du Coup d'œil (MLG-463) ---------------------

/// Ce que HyprFiles demande à la crate commune `hyprdesk-preview`, celle du
/// Coup d'œil de hyprdesk et du dialogue de fichiers : mêmes outils
/// facultatifs (LibreOffice, Firefox, ffmpeg), mêmes caches, mêmes notes
/// quand un outil manque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Common {
    /// Document de bureautique (docx, xlsx, odt, pptx…).
    Office,
    /// Page HTML.
    Web,
    Video,
    Audio,
    /// Modèle 3D (GLB).
    Model,
}

/// Le rendu commun d'un fichier d'après son nom ; `None` : HyprFiles le
/// rend lui-même (image, texte, PDF) ou n'en montre que la fiche.
pub fn common_kind(name: &str) -> Option<Common> {
    use hyprdesk_preview::categories::{CAT_AUDIO, CAT_VIDEOS, categorie_de};
    use hyprdesk_preview::quicklook::{self as ql, Kind as QlKind};
    if ql::is_html(name, None) {
        return Some(Common::Web);
    }
    match ql::kind_of(name, None, false) {
        Some(QlKind::Office) => Some(Common::Office),
        Some(QlKind::Modèle) => Some(Common::Model),
        // Un nom que le Coup d'œil lit déjà comme texte (`.ts`…) le reste.
        Some(_) => None,
        None => match categorie_de(name) {
            CAT_VIDEOS => Some(Common::Video),
            CAT_AUDIO => Some(Common::Audio),
            _ => None,
        },
    }
}

/// L'étape du rendu d'un fichier, pour l'indicateur de chargement et le
/// délai au-delà duquel il est abandonné (ceux du Coup d'œil).
pub fn step(entry: &Entry) -> hyprdesk_preview::quicklook::Étape {
    hyprdesk_preview::quicklook::Étape::de(&entry.name.to_string_lossy())
}

/// Un programme dans le PATH (outil facultatif d'un rendu).
pub fn executable(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let runnable = |p: &Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return runnable(Path::new(program));
    }
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| runnable(&d.join(program))))
}

struct Shared(u32);

impl PreviewProvider for Shared {
    fn supports(&self, entry: &Entry) -> bool {
        common_kind(&entry.name.to_string_lossy()).is_some()
    }

    fn load(&self, entry: &Entry, _edge: u32, cancel: &Signal) -> Result<Preview, String> {
        use hyprdesk_preview::{dirstats, rendu};
        let name = entry.name.to_string_lossy().into_owned();
        let common = common_kind(&name).ok_or("Preview unavailable / Aperçu indisponible")?;
        // Le type du son ou de la vidéo d'après son extension : HyprFiles
        // ne lit pas la base MIME du poste.
        let mime = |_: &Path| {
            let ext = Path::new(&name)
                .extension()?
                .to_string_lossy()
                .to_lowercase();
            match common {
                Common::Video => Some(format!("video/{ext}")),
                Common::Audio => Some(format!("audio/{ext}")),
                Common::Office | Common::Web | Common::Model => None,
            }
        };
        let cache = dirstats::cache_dir();
        let milieu = rendu::Milieu {
            mime: &mime,
            présent: &executable,
            cache_occupation: &cache,
        };
        let keep = || cancelled(cancel).is_ok();
        let preview = rendu::charger_tant_que(&entry.path, true, &milieu, &keep);
        cancelled(cancel).map_err(|e| e.to_string())?;
        from_common(common, preview, self.0)
    }
}

fn pixels(p: hyprdesk_preview::rendu::Pixels) -> (Handle, (u32, u32)) {
    let dimensions = (p.largeur, p.hauteur);
    (Handle::from_rgba(p.largeur, p.hauteur, p.rgba), dimensions)
}

/// L'aperçu commun traduit pour HyprFiles ; `page` : celle d'un document
/// (bornée aux pages rendues). Une fiche seule devient l'échec qui dit
/// pourquoi (outil absent, fichier illisible).
pub fn from_common(
    common: Common,
    preview: hyprdesk_preview::rendu::Aperçu,
    page: u32,
) -> Result<Preview, String> {
    use hyprdesk_preview::quicklook as ql;
    use hyprdesk_preview::rendu::Corps;
    let unavailable = |note: Option<String>| {
        note.unwrap_or_else(|| "Preview unavailable / Aperçu indisponible".into())
    };
    let note = preview.note;
    match (common, preview.corps) {
        (_, Corps::Absent) => Err("File not found / Fichier introuvable".into()),
        (Common::Office, Corps::Pages(pages)) if !pages.is_empty() => {
            let count = pages.len() as u32;
            let page = page.clamp(1, count);
            let Some(image) = pages.into_iter().nth(page as usize - 1) else {
                return Err(unavailable(note));
            };
            let (handle, dimensions) = pixels(image);
            Ok(Preview::Document {
                handle,
                dimensions,
                page,
                pages: count,
                note,
            })
        }
        (Common::Office, _) => Err(unavailable(note)),
        (Common::Model, Corps::Modèle(model, image)) => Ok(Preview::Model {
            model,
            image: pixels(image).0,
        }),
        (Common::Model, _) => Err(unavailable(note)),
        (Common::Web, corps) => {
            let source = match corps {
                Corps::Texte { lignes, suite } => {
                    let mut text = lignes
                        .iter()
                        .map(|line| line.iter().map(|(_, s)| s.as_str()).collect::<String>())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if suite {
                        text.push_str("\n…");
                    }
                    text
                }
                _ => String::new(),
            };
            let image = preview.page.map(|p| pixels(p.image));
            if image.is_none() && source.is_empty() {
                return Err(unavailable(note));
            }
            Ok(Preview::Web {
                image,
                source,
                note,
            })
        }
        (Common::Video | Common::Audio, corps) => {
            let image = match corps {
                Corps::Image(p) | Corps::Son(Some(p)) => Some(pixels(p)),
                _ => None,
            };
            let mut facts = Vec::new();
            if let Some(m) = preview.media {
                if let Some(d) = m.duration {
                    facts.push(("Duration", ql::format_duration(d)));
                }
                if let Some((w, h)) = m.size {
                    facts.push(("Dimensions", format!("{w} × {h}")));
                }
                for (label, value) in [("Title", m.title), ("Artist", m.artist), ("Album", m.album)]
                {
                    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
                        facts.push((label, value));
                    }
                }
            }
            Ok(Preview::Media {
                image,
                wave: preview.onde.unwrap_or_default(),
                facts,
                note,
            })
        }
    }
}

pub fn open_regular(path: &Path) -> io::Result<File> {
    let fd = rustix::fs::openat(
        CWD,
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::Error::other("Not a regular file"))
    }
}

fn read_prefix(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_regular(path)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn read_text(path: &Path, limit: u64) -> io::Result<Option<String>> {
    let mut bytes = read_prefix(path, limit + 1)?;
    let truncated = bytes.len() as u64 > limit;
    bytes.truncate(limit as usize);
    if bytes.iter().any(|byte| matches!(byte, 0..=8 | 14..=31)) {
        return Ok(None);
    }
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(err) if truncated && err.error_len().is_none() => {
            std::str::from_utf8(&bytes[..err.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return Ok(None),
    };
    let mut text = text.to_owned();
    if truncated {
        text.push_str("\n…");
    }
    Ok(Some(text))
}

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct Key {
    path: PathBuf,
    modified: Option<SystemTime>,
    length: u64,
    edge: u32,
}

impl Key {
    pub fn new(entry: &Entry, edge: u32) -> Self {
        Self {
            path: entry.path.clone(),
            modified: entry.modified,
            length: entry.size,
            edge,
        }
    }
}

#[derive(Default)]
pub struct Thumbnails {
    values: std::collections::HashMap<Key, (Option<Handle>, u64)>,
    generation: u64,
}

impl Thumbnails {
    pub fn get(&self, key: &Key) -> Option<&Handle> {
        self.values.get(key)?.0.as_ref()
    }

    pub fn needs(&mut self, key: &Key) -> bool {
        self.generation += 1;
        if let Some((_, seen)) = self.values.get_mut(key) {
            *seen = self.generation;
            false
        } else {
            true
        }
    }

    pub fn insert(&mut self, key: Key, image: Option<Handle>) {
        self.generation += 1;
        self.values.insert(key, (image, self.generation));
        if self.values.len() > 192
            && let Some(oldest) = self
                .values
                .iter()
                .min_by_key(|(_, (_, age))| age)
                .map(|(key, _)| key.clone())
        {
            self.values.remove(&oldest);
        }
    }
}
