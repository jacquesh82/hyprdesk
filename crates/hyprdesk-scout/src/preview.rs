use crate::{
    fs::cancelled,
    model::{Entry, Kind},
};
use iced::widget::image::Handle;
use rustix::fs::{CWD, Mode, OFlags};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Clone)]
pub enum Preview {
    Image {
        handle: Handle,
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
}

pub trait PreviewProvider {
    fn supports(&self, entry: &Entry) -> bool;
    fn load(&self, entry: &Entry, edge: u32, cancel: &AtomicBool) -> Result<Preview, String>;
}

struct Raster;
struct Vector;
struct Text;
struct Pdf(u32);

impl PreviewProvider for Raster {
    fn supports(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Image && !is_svg(entry)
    }

    fn load(&self, entry: &Entry, edge: u32, cancel: &AtomicBool) -> Result<Preview, String> {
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

    fn load(&self, entry: &Entry, edge: u32, cancel: &AtomicBool) -> Result<Preview, String> {
        let data = read_prefix(&entry.path, 512 * 1024 + 1).map_err(|e| e.to_string())?;
        if data.len() > 512 * 1024 || data.starts_with(&[0x1f, 0x8b]) {
            return Err("SVG exceeds preview limits / SVG hors limites d’aperçu".into());
        }
        let options = resvg::usvg::Options {
            image_href_resolver: resvg::usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _| None),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        let tree = resvg::usvg::Tree::from_data(&data, &options).map_err(|e| e.to_string())?;
        cancelled(cancel).map_err(|e| e.to_string())?;
        let size = tree.size();
        let scale = edge as f32 / size.width().max(size.height());
        let width = (size.width() * scale).ceil().max(1.) as u32;
        let height = (size.height() * scale).ceil().max(1.) as u32;
        let mut pixmap =
            resvg::tiny_skia::Pixmap::new(width, height).ok_or("SVG allocation failed")?;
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
}

impl PreviewProvider for Text {
    fn supports(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Text
    }

    fn load(&self, entry: &Entry, _edge: u32, cancel: &AtomicBool) -> Result<Preview, String> {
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

    fn load(&self, entry: &Entry, edge: u32, cancel: &AtomicBool) -> Result<Preview, String> {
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

pub fn load(entry: &Entry, edge: u32, cancel: &AtomicBool) -> Result<Preview, String> {
    load_page(entry, edge, 1, cancel)
}

pub fn load_page(
    entry: &Entry,
    edge: u32,
    page: u32,
    cancel: &AtomicBool,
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
    let providers: [&dyn PreviewProvider; 4] = [&Vector, &Raster, &Text, &Pdf(page)];
    if let Some(provider) = providers.iter().find(|provider| provider.supports(entry)) {
        return provider.load(entry, edge, cancel);
    }
    if let Some(content) = read_text(&entry.path, 16 * 1024).map_err(|e| e.to_string())? {
        return Ok(Preview::Text(content));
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
