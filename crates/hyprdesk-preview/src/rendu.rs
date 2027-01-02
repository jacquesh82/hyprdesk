//! L'aperçu d'un chemin, produit hors du fil de l'interface (MLG-462) : ce
//! que le Coup d'œil montre, décodé et prêt à dessiner, sans iced. Le démon,
//! le portail et HyprFiles en font leurs images (`image::Handle` d'iced…).
//!
//! Le rendu est abandonnable : `garder` répond faux dès que l'aperçu a été
//! quitté ou qu'un autre fichier est demandé ; la conversion en cours
//! (LibreOffice, `pdftoppm`, `ffmpeg`) est alors tuée et rien n'entre au
//! cache.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crate::dirstats::{self as ds, Gardé};
use crate::modele::{self, Modèle};
use crate::quicklook::{self as ql, DirStats, Kind, MediaInfo, Tok};

/// Une image décodée : largeur, hauteur, pixels RGBA (8 bits, ligne à ligne).
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    pub largeur: u32,
    pub hauteur: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    pub fn de(largeur: u32, hauteur: u32, rgba: Vec<u8>) -> Pixels {
        Pixels {
            largeur,
            hauteur,
            rgba,
        }
    }

    /// L'image réduite pour tenir dans `côté` ; telle quelle si elle y tient.
    pub fn réduite(self, côté: u32) -> Pixels {
        if self.largeur.max(self.hauteur) <= côté {
            return self;
        }
        let (w, h) = fit(self.largeur, self.hauteur, côté);
        match ::image::RgbaImage::from_raw(self.largeur, self.hauteur, self.rgba) {
            Some(image) => Pixels::de(w, h, ::image::imageops::thumbnail(&image, w, h).into_raw()),
            None => Pixels::de(0, 0, Vec::new()),
        }
    }
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pixels({}×{})", self.largeur, self.hauteur)
    }
}

/// Une page HTML rendue (MLG-436) : la capture de toute sa hauteur.
#[derive(Debug, Clone)]
pub struct PageRendue {
    pub image: Pixels,
    /// La page dépasse `ql::PAGE_MAX_H` : son début seul est montré.
    pub truncated: bool,
}

/// Ce que l'aperçu montre du contenu.
#[derive(Debug, Clone)]
pub enum Corps {
    Image(Pixels),
    /// Images d'une animation et leur durée.
    Trames(Vec<(Pixels, Duration)>),
    /// Image vectorielle (SVG) : l'interface la lit par son chemin.
    Vecteur(PathBuf),
    Texte {
        lignes: Vec<Vec<(Tok, String)>>,
        suite: bool,
    },
    Dossier(DirStats),
    /// Les premières pages d'un PDF ou d'un document converti (MLG-416).
    Pages(Vec<Pixels>),
    /// Un son : sa pochette s'il en a une.
    Son(Option<Pixels>),
    /// Un modèle 3D : de quoi le tourner, et son image fixe.
    Modèle(Arc<Modèle>, Pixels),
    /// La fiche seule.
    Fiche,
    /// Le chemin n'existe plus.
    Absent,
}

/// L'aperçu d'un chemin. Nom, emplacement, icône, date lisible et
/// application par défaut sont l'affaire de l'interface.
#[derive(Debug, Clone)]
pub struct Aperçu {
    pub kind: Kind,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    pub mime: Option<String>,
    pub corps: Corps,
    /// Ce qui manque à un aperçu complet (outil absent, image illisible).
    pub note: Option<String>,
    /// Son ou vidéo : ce qu'en dit `ffprobe`.
    pub media: Option<MediaInfo>,
    /// Page HTML : son rendu ; `corps` garde la source colorée.
    pub page: Option<PageRendue>,
    /// Son sans pochette : ses crêtes, de 0 à 1 (MLG-437).
    pub onde: Option<Vec<f32>>,
    /// Un dossier : son occupation gardée en cache (MLG-417).
    pub gardé: Option<Gardé>,
}

impl Aperçu {
    /// Pour une vignette (MLG-735) : images réduites à `côté`, une page
    /// longue coupée à son début, la première page seule d'un document.
    pub fn réduit(mut self, côté: u32) -> Aperçu {
        self.corps = match self.corps {
            Corps::Image(p) => Corps::Image(p.réduite(côté)),
            Corps::Trames(v) => Corps::Trames(
                v.into_iter()
                    .take(1)
                    .map(|(p, d)| (p.réduite(côté), d))
                    .collect(),
            ),
            Corps::Pages(v) => {
                Corps::Pages(v.into_iter().take(1).map(|p| p.réduite(côté)).collect())
            }
            Corps::Son(p) => Corps::Son(p.map(|p| p.réduite(côté))),
            Corps::Modèle(_, p) => Corps::Image(p.réduite(côté)),
            c => c,
        };
        self.page = self.page.map(|mut page| {
            // Toute la hauteur réduite à la vignette serait un filet.
            let p = &mut page.image;
            let haut = p.hauteur.min(p.largeur);
            p.rgba.truncate(p.largeur as usize * haut as usize * 4);
            p.hauteur = haut;
            page.image = page.image.réduite(côté);
            page
        });
        self
    }

    /// La fiche a sa grande icône : rien d'autre à montrer du contenu.
    pub fn veut_une_icône(&self) -> bool {
        matches!(
            self.corps,
            Corps::Fiche | Corps::Dossier(_) | Corps::Son(None)
        ) && self.onde.is_none()
    }
}

/// Ce que le rendu demande à son hôte : le type MIME d'un fichier (base de
/// données partagée du poste), la présence d'un programme, et le dossier du
/// cache de l'occupation des dossiers.
pub struct Milieu<'a> {
    pub mime: &'a dyn Fn(&Path) -> Option<String>,
    pub présent: &'a dyn Fn(&str) -> bool,
    pub cache_occupation: &'a Path,
}

/// L'aperçu de `path`, abandonné dès que `garder` devient faux. `still` :
/// mouvement réduit, une image animée reste sur sa première image.
pub fn charger_tant_que(
    path: &Path,
    still: bool,
    milieu: &Milieu<'_>,
    garder: &dyn Fn() -> bool,
) -> Aperçu {
    let présent = milieu.présent;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let mut c = Aperçu {
        kind: Kind::Other,
        size: None,
        modified: None,
        mime: None,
        corps: Corps::Fiche,
        note: None,
        media: None,
        page: None,
        onde: None,
        gardé: None,
    };
    let Ok(meta) = std::fs::metadata(path) else {
        c.corps = Corps::Absent;
        return c;
    };
    c.modified = meta.modified().ok();
    if meta.is_file() {
        c.size = Some(meta.len());
    }
    let mime = (!meta.is_dir()).then(|| (milieu.mime)(path)).flatten();
    c.mime = mime.clone();
    c.kind = ql::kind_of(&name, mime.as_deref(), meta.is_dir()).unwrap_or_else(|| {
        if meta.is_file() {
            ql::sniff(&head(path))
        } else {
            Kind::Other
        }
    });
    c.corps = match c.kind {
        Kind::Image { animated } => {
            let frames = (animated && !still).then(|| frames(path)).flatten();
            match frames {
                Some(f) => Corps::Trames(f),
                None => match still_image(path) {
                    Some(h) => Corps::Image(h),
                    None => {
                        c.note = Some(crate::i18n::tr("Image illisible.").to_string());
                        Corps::Fiche
                    }
                },
            }
        }
        Kind::Vector => Corps::Vecteur(path.to_path_buf()),
        Kind::Text(s) if meta.is_file() => match ql::read_text(path) {
            Some((lines, more)) => {
                let mut in_block = false;
                let lignes = lines
                    .iter()
                    .map(|l| ql::highlight(l, s, &mut in_block))
                    .collect();
                Corps::Texte {
                    lignes,
                    suite: more,
                }
            }
            None => Corps::Fiche,
        },
        Kind::Dir => {
            c.gardé = ds::lire_gardé(milieu.cache_occupation, path);
            Corps::Dossier(ql::dir_stats(
                path,
                200_000,
                Instant::now() + Duration::from_millis(1500),
            ))
        }
        // Les premières pages, qui défilent (MLG-416).
        Kind::Pdf => {
            c.note = ql::missing_note(c.kind, présent);
            match c
                .note
                .is_none()
                .then(|| render_pages(path, path, &meta, présent, garder))
            {
                Some(Some((pages, total))) => {
                    c.note = ql::pages_more_note(total, pages.len());
                    Corps::Pages(pages)
                }
                Some(None) => {
                    c.note = Some(crate::tr!(
                        "Aperçu indisponible : {outil} n'a pas pu lire ce fichier.",
                        outil = ql::Tool::Pdftoppm.program()
                    ));
                    Corps::Fiche
                }
                None => Corps::Fiche,
            }
        }
        // Converti en PDF par LibreOffice, puis comme un PDF (MLG-416).
        Kind::Office if meta.is_file() => {
            c.note = ql::office_missing_note(présent);
            let pdf = c
                .note
                .is_none()
                .then(|| office_pdf(path, &meta, garder))
                .flatten();
            let pages = pdf
                .as_deref()
                .and_then(|pdf| render_pages(pdf, path, &meta, présent, garder));
            match pages {
                Some((pages, total)) => {
                    c.note = ql::pages_more_note(total, pages.len());
                    Corps::Pages(pages)
                }
                None => {
                    if c.note.is_none() && garder() {
                        let outil = if pdf.is_none() {
                            "LibreOffice"
                        } else {
                            ql::Tool::Pdftoppm.program()
                        };
                        c.note = Some(crate::tr!(
                            "Aperçu indisponible : {outil} n'a pas pu lire ce fichier.",
                            outil = outil
                        ));
                    }
                    Corps::Fiche
                }
            }
        }
        Kind::Video | Kind::Audio => {
            c.note = ql::missing_note(c.kind, présent);
            if matches!(c.kind, Kind::Video | Kind::Audio) && présent("ffprobe") {
                c.media = ql::run_tool("ffprobe", &ql::ffprobe_args(path), TOOL_LIMIT)
                    .and_then(|o| ql::parse_ffprobe(&o));
            }
            // Un son sans pochette n'a rien à demander à ffmpeg.
            let wants = c.kind != Kind::Audio || c.media.as_ref().is_some_and(|m| m.cover);
            let tool = wants.then(|| ql::thumb_tool(c.kind, présent)).flatten();
            let at = match c.kind {
                Kind::Video => ql::video_seek(c.media.as_ref().and_then(|m| m.duration)),
                _ => None,
            };
            let thumb = tool.and_then(|t| thumbnail(t, path, &meta, at));
            if let (Some(t), None) = (tool, &thumb) {
                c.note.get_or_insert_with(|| {
                    crate::tr!(
                        "Aperçu indisponible : {outil} n'a pas pu lire ce fichier.",
                        outil = t.program()
                    )
                });
            }
            // Un son sans pochette : sa forme d'onde (MLG-437).
            if c.kind == Kind::Audio && thumb.is_none() && présent("ffmpeg") {
                c.onde = onde(path, &meta, garder);
            }
            match (c.kind, thumb) {
                (Kind::Audio, cover) => Corps::Son(cover),
                (_, Some(h)) => Corps::Image(h),
                (_, None) => Corps::Fiche,
            }
        }
        Kind::Modèle if meta.is_file() => match modèle(path, garder) {
            Ok((m, p)) => Corps::Modèle(m, p),
            Err(r) => {
                c.note = Some(r.note());
                Corps::Fiche
            }
        },
        _ => Corps::Fiche,
    };
    // Une page HTML (MLG-436) : son rendu par Firefox ; la source colorée
    // reste lue (bouton « Source »), et montrée si Firefox manque.
    if meta.is_file() && ql::is_html(&name, c.mime.as_deref()) {
        match ql::page_missing_note(présent) {
            Some(note) => c.note = Some(note),
            None => {
                c.page = render_page(path, &meta);
                if c.page.is_none() {
                    c.note = Some(crate::tr!(
                        "Aperçu indisponible : {outil} n'a pas pu lire ce fichier.",
                        outil = ql::PAGE_TOOL
                    ));
                }
            }
        }
        if c.page.as_ref().is_some_and(|p| p.truncated) {
            c.note = Some(crate::tr!(
                "Page longue : ses {px} premiers pixels sont montrés.",
                px = ql::PAGE_MAX_H
            ));
        }
    }
    c
}

/// Côté de l'image fixe d'un modèle 3D.
const MODÈLE_CÔTÉ: u32 = 640;

/// Un modèle 3D et son image fixe, fond transparent.
fn modèle(
    path: &Path,
    garder: &dyn Fn() -> bool,
) -> Result<(Arc<Modèle>, Pixels), modele::Refus> {
    let m = modele::lire(path, garder)?;
    let p = crate::rendu3d::dessiner(
        &m,
        &Default::default(),
        MODÈLE_CÔTÉ,
        MODÈLE_CÔTÉ,
        2,
        &|| true,
    )
    .ok_or(modele::Refus::Illisible)?;
    Ok((Arc::new(m), p))
}

/// Les 4 premiers Kio d'un fichier ordinaire.
fn head(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut buf = Vec::with_capacity(4096);
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(4096).read_to_end(&mut buf);
    }
    buf
}

/// Côté au-delà duquel une image est réduite avant d'être montrée.
pub const IMG_MAX: u32 = 1600;
/// Pixels au-delà desquels une image n'est pas décodée.
pub const IMG_MAX_PIXELS: u64 = 80_000_000;
/// Images d'une animation gardées au plus, et leur poids total.
const ANIM_MAX_FRAMES: usize = 400;
const ANIM_MAX_BYTES: usize = 160 * 1024 * 1024;
/// Côté des images d'une animation (réduites pour tenir en mémoire).
const ANIM_SIDE: u32 = 760;

/// Temps laissé à `pdftoppm` pour les premières pages d'un PDF.
const PAGES_LIMIT: Duration = Duration::from_secs(15);

/// Les premières pages de `pdf` (au plus `ql::PAGES_MAX`), dans le cache
/// sous la clé de `key` (le PDF lui-même, ou le document converti : chemin,
/// date, taille), et le nombre de pages du PDF s'il se lit (`pdfinfo`).
fn render_pages(
    pdf: &Path,
    key: &Path,
    meta: &std::fs::Metadata,
    présent: &dyn Fn(&str) -> bool,
    garder: &dyn Fn() -> bool,
) -> Option<(Vec<Pixels>, Option<u32>)> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let at = |n: u32| ql::pages_cache_file(&dir, key, meta.mtime(), meta.len(), n);
    let total = présent("pdfinfo")
        .then(|| ql::run_tool_tant_que("pdfinfo", &[pdf.into()], TOOL_LIMIT, garder))
        .flatten()
        .and_then(|o| ql::parse_pdfinfo_pages(&o));
    if !at(1).is_file() {
        // Écrites dans un dossier de travail, puis renommées : jamais de page
        // à moitié écrite dans le cache.
        let work = ql::office_work_dir().join(format!("pages-{}", std::process::id()));
        let _lock = PAGES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).ok()?;
        std::fs::create_dir_all(&dir).ok()?;
        let (prog, args) = ql::pages_command(pdf, &work.join("p"));
        // Un outil arrêté au délai a pu écrire ses premières pages : gardées.
        let _ = ql::run_tool_tant_que(&prog, &args, PAGES_LIMIT, garder);
        // Abandonné : rien n'entre au cache, une page coupée non plus.
        if !garder() {
            let _ = std::fs::remove_dir_all(&work);
            return None;
        }
        let names: Vec<String> = std::fs::read_dir(&work)
            .ok()?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let order = ql::page_order(&names, "p");
        // La dernière d'un outil arrêté peut être incomplète : écartée.
        let keep = if order.len() < ql::PAGES_MAX as usize
            && total.is_some_and(|t| t as usize > order.len())
        {
            order.len().saturating_sub(1)
        } else {
            order.len()
        };
        for (i, n) in order.iter().take(keep).enumerate() {
            let _ = std::fs::rename(work.join(n), at(i as u32 + 1));
        }
        let _ = std::fs::remove_dir_all(&work);
        ql::prune_cache(&dir);
    }
    let pages: Vec<Pixels> = (1..=ql::PAGES_MAX)
        .map(at)
        .take_while(|p| p.is_file())
        .map_while(|p| still_image(&p))
        .collect();
    (!pages.is_empty()).then_some((pages, total))
}

/// Pages en cours d'écriture : un rendu à la fois (même dossier de travail).
static PAGES_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Une conversion LibreOffice à la fois : sur un profil déjà ouvert, la
/// seconde serait passée à la première.
static OFFICE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// PDF d'un document de bureautique, converti par LibreOffice sur un profil
/// à part, dans le cache (repris si le document n'a pas changé). Abandonné,
/// LibreOffice est tué.
fn office_pdf(path: &Path, meta: &std::fs::Metadata, garder: &dyn Fn() -> bool) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let out = ql::office_cache_file(&dir, path, meta.mtime(), meta.len());
    if out.is_file() {
        return Some(out);
    }
    let _lock = OFFICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !garder() {
        return None;
    }
    let profile = ql::office_profile_dir();
    let work = ql::office_work_dir().join(format!("office-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).ok()?;
    std::fs::create_dir_all(&profile).ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    let (prog, args) = ql::office_command(path, &work, &profile);
    let ok = ql::run_tool_tant_que(&prog, &args, ql::OFFICE_LIMIT, garder).is_some();
    let pdf = ql::office_output(&work, path);
    let ok = ok && pdf.is_file() && std::fs::rename(&pdf, &out).is_ok();
    let _ = std::fs::remove_dir_all(&work);
    if !ok {
        return None;
    }
    ql::prune_cache(&dir);
    Some(out)
}

/// Temps laissé à Firefox pour rendre une page (profil neuf compris).
const PAGE_LIMIT: Duration = Duration::from_secs(12);

/// Un rendu de page à la fois : Firefox refuse un profil déjà ouvert.
static PAGE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Rendu d'une page HTML par Firefox sans interface, dans le cache (repris
/// si la page n'a pas changé) : toute sa hauteur, ou son début au-delà de
/// `ql::PAGE_MAX_H`. JavaScript et réseau coupés par le profil
/// (`ql::page_prefs`).
fn render_page(path: &Path, meta: &std::fs::Metadata) -> Option<PageRendue> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let out = ql::page_cache_file(&dir, path, meta.mtime(), meta.len());
    if !out.is_file() {
        let _lock = PAGE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let profile = ql::page_profile_dir();
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::create_dir_all(&profile).ok()?;
        // Réécrit à chaque rendu : un réglage changé ailleurs ne rouvre pas
        // le réseau.
        std::fs::write(profile.join("user.js"), ql::page_prefs()).ok()?;
        // Écrite à côté puis renommée : jamais de capture à moitié écrite
        // dans le cache.
        let tmp = out.with_extension("part.png");
        let run = |limit: Option<u32>| {
            let _ = std::fs::remove_file(&tmp);
            let (prog, args) = ql::page_command(path, &tmp, &profile, limit);
            ql::run_tool(&prog, &args, PAGE_LIMIT).is_some() && tmp.is_file()
        };
        let mut ok = run(None);
        // Une page plus haute que la borne : rendue de nouveau, bornée.
        if ok && ::image::image_dimensions(&tmp).is_ok_and(|(_, h)| h > ql::PAGE_MAX_H) {
            ok = run(Some(ql::PAGE_MAX_H));
        }
        if !ok || std::fs::rename(&tmp, &out).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        ql::prune_cache(&dir);
    }
    let img = ::image::ImageReader::open(&out)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?
        .to_rgba8();
    let truncated = ql::page_truncated(img.height());
    Some(PageRendue {
        image: Pixels::de(img.width(), img.height(), img.into_raw()),
        truncated,
    })
}

/// Temps laissé à un outil de vignette ou à `ffprobe`.
const TOOL_LIMIT: Duration = Duration::from_secs(8);

/// Vignette d'un PDF, d'une vidéo ou d'une pochette, faite par `tool` dans
/// le cache (reprise si le fichier n'a pas changé).
fn thumbnail(
    tool: ql::Tool,
    path: &Path,
    meta: &std::fs::Metadata,
    at: Option<Duration>,
) -> Option<Pixels> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let out = ql::cache_file(&dir, path, meta.mtime(), meta.len());
    if !out.is_file() {
        std::fs::create_dir_all(&dir).ok()?;
        // Écrite à côté puis renommée : la grille de HyprFiles et un Coup
        // d'œil peuvent demander le même fichier, aucun ne lit une image
        // à moitié écrite.
        static NUMÉRO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NUMÉRO.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let brouillon = out.with_extension(format!("{}-{n}.png", std::process::id()));
        let (prog, args) = ql::thumb_command(tool, path, &brouillon, at);
        let fait = ql::run_tool(&prog, &args, TOOL_LIMIT).is_some()
            && std::fs::rename(&brouillon, &out).is_ok();
        if !fait {
            let _ = std::fs::remove_file(&brouillon);
            return None;
        }
        ql::prune_cache(&dir);
    }
    still_image(&out)
}

/// La vignette d'une vidéo pour une grille de fichiers, réduite à `côté` :
/// la même image que le Coup d'œil, dans le même cache, sans le reste de
/// l'aperçu (`ffprobe` n'est lancé que si `ffmpeg` a besoin de la durée).
/// Une extraction commencée va à son terme : le défilement suivant la
/// trouve au cache. `None` : aucun outil, ou fichier illisible.
pub fn vignette_vidéo(
    path: &Path, côté: u32, présent: &dyn Fn(&str) -> bool
) -> Option<Pixels> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let tool = ql::thumb_tool(Kind::Video, présent)?;
    let at = (tool == ql::Tool::Ffmpeg && présent("ffprobe"))
        .then(|| ql::run_tool("ffprobe", &ql::ffprobe_args(path), TOOL_LIMIT))
        .flatten()
        .and_then(|o| ql::parse_ffprobe(&o))
        .and_then(|m| ql::video_seek(m.duration));
    let p = thumbnail(tool, path, &meta, at)?;
    Some(p.réduite(côté))
}

/// Forme d'onde d'un son (MLG-437) : ses crêtes, reprises du cache si le
/// fichier n'a pas changé ; sinon décodé par ffmpeg (abandonné avec
/// l'aperçu), réduit, gardé. `None` : illisible, ou silence complet.
fn onde(path: &Path, meta: &std::fs::Metadata, garder: &dyn Fn() -> bool) -> Option<Vec<f32>> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let out = ql::onde_cache_file(&dir, path, meta.mtime(), meta.len());
    if let Ok(o) = std::fs::read(&out) {
        return Some(ql::crêtes_des_octets(&o)).filter(|c| c.iter().any(|x| *x > 0.0));
    }
    std::fs::create_dir_all(&dir).ok()?;
    let brut = out.with_extension("u8");
    let lu = ql::run_tool_tant_que("ffmpeg", &ql::onde_args(path, &brut), TOOL_LIMIT, garder)
        .and_then(|_| std::fs::read(&brut).ok());
    let _ = std::fs::remove_file(&brut);
    let c = ql::crêtes(&lu?, ql::ONDE_BARRES);
    if c.is_empty() {
        return None;
    }
    let _ = std::fs::write(&out, ql::crêtes_en_octets(&c));
    ql::prune_cache(&dir);
    Some(c).filter(|c| c.iter().any(|x| *x > 0.0))
}

/// Une image fixe, réduite à [`IMG_MAX`] de côté.
fn still_image(path: &Path) -> Option<Pixels> {
    let (w, h) = ::image::image_dimensions(path).ok()?;
    if u64::from(w) * u64::from(h) > IMG_MAX_PIXELS {
        return None;
    }
    let img = ::image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let img = if w > IMG_MAX || h > IMG_MAX {
        img.thumbnail(IMG_MAX, IMG_MAX)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(Pixels::de(rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Les images d'un GIF ou d'un WebP animé, réduites ; `None` : une seule
/// image (à montrer fixe), ou illisible.
fn frames(path: &Path) -> Option<Vec<(Pixels, Duration)>> {
    use ::image::AnimationDecoder;
    let f = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let decoded: ::image::Frames = match ext.as_str() {
        "gif" => ::image::codecs::gif::GifDecoder::new(f).ok()?.into_frames(),
        "webp" => {
            let d = ::image::codecs::webp::WebPDecoder::new(f).ok()?;
            if !d.has_animation() {
                return None;
            }
            d.into_frames()
        }
        _ => return None,
    };
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for fr in decoded.take(ANIM_MAX_FRAMES) {
        let fr = fr.ok()?;
        let (n, d) = fr.delay().numer_denom_ms();
        let ms = n.checked_div(d).unwrap_or(100);
        // Comme les navigateurs : une durée de 10 ms ou moins vaut 100 ms.
        let delay = Duration::from_millis(if ms <= 10 { 100 } else { u64::from(ms) });
        let buf = fr.into_buffer();
        let buf = if buf.width() > ANIM_SIDE || buf.height() > ANIM_SIDE {
            let (w, h) = fit(buf.width(), buf.height(), ANIM_SIDE);
            ::image::imageops::resize(&buf, w, h, ::image::imageops::FilterType::Triangle)
        } else {
            buf
        };
        bytes += buf.as_raw().len();
        if bytes > ANIM_MAX_BYTES {
            break;
        }
        out.push((Pixels::de(buf.width(), buf.height(), buf.into_raw()), delay));
    }
    (out.len() > 1).then_some(out)
}

/// Dimensions réduites pour tenir dans `side` × `side`, proportions gardées.
fn fit(w: u32, h: u32, side: u32) -> (u32, u32) {
    if w >= h {
        (side, (h * side / w.max(1)).max(1))
    } else {
        ((w * side / h.max(1)).max(1), side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_modèle_et_son_image() {
        let d = std::env::temp_dir().join(format!("hyprdesk-glb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let milieu = Milieu {
            mime: &|_| None,
            présent: &|_| false,
            cache_occupation: &d,
        };
        let f = d.join("a.glb");
        std::fs::write(&f, modele::essais::carré("", "")).unwrap();
        let a = charger_tant_que(&f, true, &milieu, &|| true);
        assert!(matches!(&a.corps, Corps::Modèle(m, _) if m.triangles.len() == 2));
        assert!(a.note.is_none() && !a.veut_une_icône());
        // Une vignette ne garde que l'image.
        assert!(matches!(a.réduit(100).corps, Corps::Image(p) if p.largeur == 100));
        std::fs::write(&f, "pas un modèle").unwrap();
        let a = charger_tant_que(&f, true, &milieu, &|| true);
        assert!(matches!(a.corps, Corps::Fiche) && a.note.is_some());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn reduction_proportionnelle() {
        assert_eq!(fit(1520, 760, 760), (760, 380));
        assert_eq!(fit(100, 400, 200), (50, 200));
    }
}
