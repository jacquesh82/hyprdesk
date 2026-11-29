//! Coup d'œil (MLG-362, `hyprdesk quicklook <chemin>…`) : la carte d'aperçu
//! d'un fichier. Espace ou Échap la referme, les flèches passent au fichier
//! voisin de la liste d'origine, Entrée ouvre.
//!
//! C'est une vraie fenêtre (MLG-435), de la classe des dialogues
//! (`portal_fenetre::CLASSE` : flottante, centrée), que Hyprland déplace
//! (Alt + glisser) : centrée sur la fenêtre qui l'a ouverte (dialogue de
//! fichiers, gestionnaire de fichiers), sinon sur l'écran actif ; elle garde
//! sa taille et sa place d'un fichier à l'autre. Depuis le lanceur seul, elle
//! reste un calque overlay au clavier exclusif : le lanceur est un voile
//! plein écran au-dessus de toutes les fenêtres, qui la cacherait.
//!
//! Ce qu'elle montre d'un chemin se décide dans `crate::quicklook`, et se lit
//! hors du fil de l'interface ; un rendu qui dépasse 150 ms montre un
//! indicateur (« Chargement… », « Conversion… »), un rendu périmé est ignoré,
//! un rendu trop long abandonné pour la fiche. Un type sans aperçu a sa
//! fiche (grande icône, nom, taille, date, emplacement) : jamais une carte
//! vide.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::media_player as mp;
use crate::quicklook::{self as ql, Kind, Tok};
use crate::ui::tokens::Shown as _;
use iced::widget::{button, column, container, image, row, scrollable, svg, text};
use iced::window::Id;
use iced::{Alignment, Border, Color, Element, Font, Length, Shadow, Task, Vector};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::menu::{Item, Line};
use super::{App, Fade, Msg, color};

pub const NAMESPACE: &str = "hyprdesk-quicklook";
const WIDTH: f32 = 820.0;
const HEIGHT: f32 = 620.0;
/// Marge de la surface autour de la carte, pour son ombre et son entrée.
const SHADOW: f32 = 24.0;
/// Côté au-delà duquel une image est réduite avant d'être montrée.
const IMG_MAX: u32 = 1600;
/// Pixels au-delà desquels une image n'est pas décodée.
const IMG_MAX_PIXELS: u64 = 80_000_000;
/// Images d'une animation gardées au plus, et leur poids total.
const ANIM_MAX_FRAMES: usize = 400;
const ANIM_MAX_BYTES: usize = 160 * 1024 * 1024;
/// Côté des images d'une animation (réduites pour tenir en mémoire).
const ANIM_SIDE: u32 = 760;
/// Taille de la grande icône de la fiche.
const ICON: u16 = 128;
/// Menu « Ouvrir avec… » : largeur, hauteur au-delà de laquelle il défile.
const MENU_W: f32 = 280.0;
const MENU_MAX_H: f32 = 330.0;
/// Cadence de l'horloge d'une image animée.
pub const ANIM_TICK: Duration = Duration::from_millis(40);

/// La carte ouverte.
pub struct QuickLook {
    pub win: Id,
    /// Liste d'origine (résultats de `:f`, icônes du bureau…) : les flèches
    /// y passent au voisin.
    pub paths: Vec<PathBuf>,
    pub index: usize,
    /// Aperçu lu, celui de `paths[index]` ou du précédent tant que le
    /// nouveau n'est pas là (pas d'éclair de carte vide entre deux).
    pub content: Option<Content>,
    /// Entrée de la carte : fondu, et léger glissé hors mouvement réduit.
    pub opening: Fade,
    /// Début de l'animation de l'image montrée.
    pub anim_start: Instant,
    /// Menu « Ouvrir avec… » ouvert, et l'entrée choisie au clavier.
    pub open_with: Option<Option<usize>>,
    /// Vraie fenêtre (MLG-435) ; sinon calque overlay (depuis le lanceur).
    pub fenetre: bool,
    /// Rendus demandés : celui en cours (indicateur), les périmés ignorés.
    pub rendus: ql::Rendus,
    /// Page HTML : sa source colorée montrée au lieu de son rendu (bouton
    /// « Source », MLG-436) ; revient au rendu au fichier suivant.
    pub source: bool,
    /// Lecture d'un son ou d'une vidéo (MLG-437), volume et muet gardés
    /// d'un fichier à l'autre.
    pub média: Média,
    /// Un dossier : son occupation (MLG-417), du cache puis du calcul.
    pub occupation: Option<super::dirstats::Occupation>,
}

/// Sons et vidéos du Coup d'œil (MLG-437) : le lecteur du fichier montré,
/// et le volume choisi.
#[derive(Debug, Clone)]
pub struct Média {
    pub lecture: Option<Lecture>,
    pub volume: f64,
    pub muet: bool,
}

impl Default for Média {
    fn default() -> Self {
        Média {
            lecture: None,
            volume: 100.0,
            muet: false,
        }
    }
}

/// Le lecteur d'un fichier (`hyprdesk media-player`) : il vit tant que sa
/// demande est dans les abonnements de l'interface, il est tué quand elle en
/// sort (fermeture, autre fichier).
#[derive(Debug, Clone)]
pub struct Lecture {
    pub demande: Demande,
    /// Commandes vers le lecteur, une fois qu'il tourne.
    pub commandes: Option<tokio::sync::mpsc::UnboundedSender<mp::Commande>>,
    pub état: Option<mp::État>,
    /// Dernière image rendue (vidéo, pochette).
    pub trame: Option<crate::video::Tiles>,
    /// Le lecteur s'est arrêté (fin, erreur, libmpv absente).
    pub arrêté: bool,
    /// Barre de position tenue : la position montrée tant qu'elle n'est
    /// pas relâchée (une seule recherche, au relâcher).
    pub glisse: Option<f64>,
}

impl Lecture {
    /// Envoie une commande au lecteur (perdue s'il ne tourne pas encore ou
    /// plus).
    pub fn envoie(&self, c: mp::Commande) {
        if let Some(tx) = &self.commandes {
            let _ = tx.send(c);
        }
    }
}

/// Ce qu'on demande au lecteur. Seuls le chemin et le numéro du rendu
/// l'identifient : la boîte, le volume et le muet de départ changent sans
/// relancer la lecture.
#[derive(Debug, Clone)]
pub struct Demande {
    pub chemin: PathBuf,
    pub numéro: u64,
    pub boîte: (u32, u32),
    pub volume: f64,
    pub muet: bool,
    /// Une vidéo qui joue retient la veille (`idle_video::coup_d_oeil_retient`).
    pub veille: bool,
}

impl std::hash::Hash for Demande {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.chemin.hash(h);
        self.numéro.hash(h);
    }
}

/// Ce que le lecteur fait savoir.
#[derive(Debug, Clone)]
pub enum LecteurÉv {
    /// Il tourne : ses commandes passent par là.
    Commandes(tokio::sync::mpsc::UnboundedSender<mp::Commande>),
    Trame(crate::video::Tiles),
    État(mp::État),
    /// Il s'est arrêté ; la raison s'il n'a pas pu démarrer.
    Arrêté(Option<String>),
}

/// Une page HTML rendue (MLG-436) : la capture de toute sa hauteur.
#[derive(Debug, Clone)]
pub struct Page {
    pub image: image::Handle,
    /// La page dépasse `ql::PAGE_MAX_H` : son début seul est montré.
    pub truncated: bool,
}

/// Ce que la carte montre d'un chemin.
#[derive(Debug, Clone)]
pub struct Content {
    pub path: PathBuf,
    pub kind: Kind,
    pub name: String,
    pub size: Option<u64>,
    pub modified: Option<String>,
    /// Dossier qui le contient, `~` pour le dossier personnel.
    pub location: String,
    /// Grande icône de la fiche (thème d'icônes).
    pub icon: Option<PathBuf>,
    pub body: Body,
    /// Ce qui manque à un aperçu complet (outil absent, image illisible).
    pub note: Option<String>,
    /// Type MIME, et l'application qui l'ouvre par défaut (« Ouvrir avec… »).
    pub mime: Option<String>,
    pub default_app: Option<String>,
    /// Son ou vidéo : ce qu'en dit `ffprobe`.
    pub media: Option<ql::MediaInfo>,
    /// Page HTML : son rendu ; `body` garde la source colorée.
    pub page: Option<Page>,
    /// Son sans pochette : ses crêtes, de 0 à 1 (MLG-437).
    pub onde: Option<Arc<Vec<f32>>>,
    /// Un dossier : son occupation gardée en cache (MLG-417).
    pub gardé: Option<super::dirstats::Gardé>,
}

#[derive(Debug, Clone)]
pub enum Body {
    Image(image::Handle),
    /// Images d'une animation et leur durée.
    Frames(Arc<Vec<(image::Handle, Duration)>>),
    Vector(svg::Handle),
    Text {
        lines: Arc<Vec<Vec<(Tok, String)>>>,
        more: bool,
    },
    Dir(ql::DirStats),
    /// Les premières pages d'un PDF ou d'un document converti (MLG-416),
    /// l'une sous l'autre.
    Pages(Arc<Vec<image::Handle>>),
    /// Un son : sa pochette s'il en a une, ses titre, artiste et album.
    Audio(Option<image::Handle>),
    /// La fiche seule.
    Facts,
    /// Le chemin n'existe plus.
    Missing,
}

#[derive(Debug, Clone)]
pub enum QlMsg {
    /// L'aperçu du rendu numéroté (`ql::Rendus`) est lu.
    Loaded(u64, Box<Content>),
    /// Fichier voisin : -1 précédent, +1 suivant.
    Move(isize),
    /// Entrée ou « Ouvrir » : l'application par défaut, puis la carte se ferme.
    Open,
    /// Espace, Échap.
    Close,
    /// Horloge d'une image animée, et de l'indicateur de rendu.
    Tick,
    /// Bouton « Ouvrir avec… » : le menu s'ouvre ou se ferme.
    OpenWithMenu,
    /// Menu ouvert : entrée suivante (vrai) ou précédente.
    MenuStep(bool),
    /// Menu ouvert : Entrée lance l'entrée choisie.
    MenuChoose,
    /// Ouvre le fichier avec cette application (identifiant `.desktop`).
    OpenWith(String),
    /// Commande prête (`Exec` de l'application, avec le fichier).
    Run(String),
    /// Ctrl + Entrée ou « Afficher dans le dossier » : le gestionnaire de
    /// fichiers, le fichier sélectionné (MLG-369), puis la carte se ferme.
    Reveal,
    /// Page HTML : bouton « Source » ou « Page » (MLG-436).
    Source,
    /// Le lecteur du rendu numéroté (MLG-437).
    Lecteur(u64, LecteurÉv),
    /// Lecture ↔ pause : clic sur l'image, bouton, touche K (MLG-437) ;
    /// au bout, la lecture reprend au début.
    Bascule,
    /// Barre de position tenue : la position montrée, en secondes.
    Glisse(f64),
    /// Barre de position relâchée : la lecture va à la position montrée.
    Aller,
    /// Volume, de 0 à 100 ; le bouger rend le son.
    Volume(f64),
    /// Muet ↔ son : bouton, touche M.
    Muet,
    /// L'occupation du dossier montré, calculée par le calcul numéroté
    /// (MLG-417) ; `None` : dossier illisible.
    Occupation(u64, Option<Arc<crate::dirstats::Stats>>),
    /// « Rafraîchir » l'occupation du dossier montré.
    Rafraîchir,
    /// « Envoyer à <téléphone> » (MLG-375) : le fichier montré part par KDE
    /// Connect (identifiant, nom de l'appareil) ; la carte reste ouverte.
    SendToPhone(String, String),
}

/// Dossier personnel montré par l'aperçu (`hyprdesk preview`) : son dossier
/// de démonstration, posé une fois au lancement, pour qu'une capture ne
/// montre aucun chemin du poste (MLG-457). Ailleurs, jamais posé.
static SHOWN_HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(super) fn show_home_as(home: PathBuf) {
    let _ = SHOWN_HOME.set(home);
}

/// Le dossier personnel tel que l'interface le montre : `$HOME`, ou celui de
/// l'aperçu.
pub(super) fn shown_home() -> Option<PathBuf> {
    SHOWN_HOME
        .get()
        .cloned()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

pub(super) fn tilde(p: &Path) -> String {
    let home = shown_home();
    match home.as_deref().and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

pub(super) fn date(t: std::time::SystemTime) -> String {
    let d: chrono::DateTime<chrono::Local> = t.into();
    d.format_localized("%-d %B %Y, %H:%M", crate::lock::locale())
        .to_string()
}

/// Lit l'aperçu d'un chemin (hors du fil de l'interface). `still` : mouvement
/// réduit, une image animée reste sur sa première image.
pub fn load(path: &Path, icon_theme: Option<&str>, still: bool) -> Content {
    load_tant_que(path, icon_theme, still, &|| true)
}

/// Génération des aperçus : chaque demande, fermeture ou abandon l'avance ;
/// une conversion lancée pour une autre génération est abandonnée, son
/// outil tué (MLG-416).
static GÉNÉRATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Une génération nouvelle : les conversions en cours sont abandonnées.
/// Rend son numéro.
fn nouvelle_génération() -> u64 {
    GÉNÉRATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

/// [`load`], abandonné dès que `garder` devient faux : l'aperçu a été
/// quitté, ou un autre fichier demandé (la conversion est tuée).
pub fn load_tant_que(
    path: &Path,
    icon_theme: Option<&str>,
    still: bool,
    garder: &dyn Fn() -> bool,
) -> Content {
    // Sans thème d'icônes réglé, le repli des autres surfaces (`want_icon`) :
    // Adwaita, qui a dossiers et types génériques ; hicolor ne les a pas.
    let icon_theme = icon_theme.or(Some("Adwaita"));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let location = path.parent().map(tilde).unwrap_or_default();
    let mut c = Content {
        path: path.to_path_buf(),
        kind: Kind::Other,
        name,
        size: None,
        modified: None,
        location,
        icon: None,
        body: Body::Facts,
        note: None,
        mime: None,
        default_app: None,
        media: None,
        page: None,
        onde: None,
        gardé: None,
    };
    let Ok(meta) = std::fs::metadata(path) else {
        c.body = Body::Missing;
        c.icon = crate::launch::lookup_icon("text-x-generic", icon_theme, ICON);
        return c;
    };
    c.modified = meta.modified().ok().map(date);
    if meta.is_file() {
        c.size = Some(meta.len());
    }
    let mime = (!meta.is_dir())
        .then(|| crate::launch::mime_type(path))
        .flatten();
    c.default_app = mime.as_deref().and_then(ql::default_app);
    c.mime = mime.clone();
    c.kind = ql::kind_of(&c.name, mime.as_deref(), meta.is_dir()).unwrap_or_else(|| {
        if meta.is_file() {
            ql::sniff(&head(path))
        } else {
            Kind::Other
        }
    });
    c.body = match c.kind {
        Kind::Image { animated } => {
            let frames = (animated && !still).then(|| frames(path)).flatten();
            match frames {
                Some(f) => Body::Frames(Arc::new(f)),
                None => match still_image(path) {
                    Some(h) => Body::Image(h),
                    None => {
                        c.note = Some(crate::i18n::tr("Image illisible.").to_string());
                        Body::Facts
                    }
                },
            }
        }
        Kind::Vector => Body::Vector(svg::Handle::from_path(path)),
        Kind::Text(s) if meta.is_file() => match ql::read_text(path) {
            Some((lines, more)) => {
                let mut in_block = false;
                let lines = lines
                    .iter()
                    .map(|l| ql::highlight(l, s, &mut in_block))
                    .collect();
                Body::Text {
                    lines: Arc::new(lines),
                    more,
                }
            }
            None => Body::Facts,
        },
        Kind::Dir => {
            c.gardé = super::dirstats::lire_gardé(path);
            Body::Dir(ql::dir_stats(
                path,
                200_000,
                Instant::now() + Duration::from_millis(1500),
            ))
        }
        // Les premières pages, qui défilent (MLG-416).
        Kind::Pdf => {
            c.note = ql::missing_note(c.kind, crate::launch::executable);
            match c
                .note
                .is_none()
                .then(|| render_pages(path, path, &meta, garder))
            {
                Some(Some((pages, total))) => {
                    c.note = ql::pages_more_note(total, pages.len());
                    Body::Pages(Arc::new(pages))
                }
                Some(None) => {
                    c.note = Some(crate::tr!(
                        "Aperçu indisponible : {outil} n'a pas pu lire ce fichier.",
                        outil = ql::Tool::Pdftoppm.program()
                    ));
                    Body::Facts
                }
                None => Body::Facts,
            }
        }
        // Converti en PDF par LibreOffice, puis comme un PDF (MLG-416).
        Kind::Office if meta.is_file() => {
            c.note = ql::office_missing_note(crate::launch::executable);
            let pdf = c
                .note
                .is_none()
                .then(|| office_pdf(path, &meta, garder))
                .flatten();
            let pages = pdf
                .as_deref()
                .and_then(|pdf| render_pages(pdf, path, &meta, garder));
            match pages {
                Some((pages, total)) => {
                    c.note = ql::pages_more_note(total, pages.len());
                    Body::Pages(Arc::new(pages))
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
                    Body::Facts
                }
            }
        }
        Kind::Video | Kind::Audio => {
            let present = crate::launch::executable;
            c.note = ql::missing_note(c.kind, present);
            if matches!(c.kind, Kind::Video | Kind::Audio) && present("ffprobe") {
                c.media = ql::run_tool("ffprobe", &ql::ffprobe_args(path), TOOL_LIMIT)
                    .and_then(|o| ql::parse_ffprobe(&o));
            }
            // Un son sans pochette n'a rien à demander à ffmpeg.
            let wants = c.kind != Kind::Audio || c.media.as_ref().is_some_and(|m| m.cover);
            let tool = wants.then(|| ql::thumb_tool(c.kind, present)).flatten();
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
            if c.kind == Kind::Audio && thumb.is_none() && present("ffmpeg") {
                c.onde = onde(path, &meta, garder).map(Arc::new);
            }
            match (c.kind, thumb) {
                (Kind::Audio, cover) => Body::Audio(cover),
                (_, Some(h)) => Body::Image(h),
                (_, None) => Body::Facts,
            }
        }
        _ => Body::Facts,
    };
    // Une page HTML (MLG-436) : son rendu par Firefox ; la source colorée
    // reste lue (bouton « Source »), et montrée si Firefox manque.
    if meta.is_file() && ql::is_html(&c.name, c.mime.as_deref()) {
        let present = crate::launch::executable;
        match ql::page_missing_note(present) {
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
    if matches!(c.body, Body::Facts | Body::Dir(_) | Body::Audio(None)) && c.onde.is_none() {
        c.icon = crate::launch::file_image(path, icon_theme, ICON);
    }
    c
}

/// La fiche seule d'un chemin (sans lire son contenu) et ce qui manque à son
/// aperçu : un rendu abandonné (MLG-435).
pub fn fiche(path: &Path, icon_theme: Option<&str>, note: String) -> Content {
    let icon_theme = icon_theme.or(Some("Adwaita"));
    let meta = std::fs::metadata(path).ok();
    Content {
        path: path.to_path_buf(),
        kind: Kind::Other,
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string()),
        size: meta.as_ref().filter(|m| m.is_file()).map(|m| m.len()),
        modified: meta.as_ref().and_then(|m| m.modified().ok()).map(date),
        location: path.parent().map(tilde).unwrap_or_default(),
        icon: crate::launch::file_image(path, icon_theme, ICON),
        body: if meta.is_some() {
            Body::Facts
        } else {
            Body::Missing
        },
        note: Some(note),
        mime: None,
        default_app: None,
        media: None,
        page: None,
        onde: None,
        gardé: None,
    }
}

/// Temps laissé à `pdftoppm` pour les premières pages d'un PDF.
const PAGES_LIMIT: Duration = Duration::from_secs(15);

/// Les premières pages de `pdf` (au plus `ql::PAGES_MAX`), dans le cache
/// sous la clé de `key` (le PDF lui-même, ou le document converti : chemin,
/// date, taille), et le nombre de pages du PDF s'il se lit (`pdfinfo`).
fn render_pages(
    pdf: &Path,
    key: &Path,
    meta: &std::fs::Metadata,
    garder: &dyn Fn() -> bool,
) -> Option<(Vec<image::Handle>, Option<u32>)> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let at = |n: u32| ql::pages_cache_file(&dir, key, meta.mtime(), meta.len(), n);
    let total = crate::launch::executable("pdfinfo")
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
    let pages: Vec<image::Handle> = (1..=ql::PAGES_MAX)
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
fn render_page(path: &Path, meta: &std::fs::Metadata) -> Option<Page> {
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
    Some(Page {
        image: image::Handle::from_rgba(img.width(), img.height(), img.into_raw()),
        truncated,
    })
}

/// Titre de la fenêtre du Coup d'œil : la retrouver pour la placer.
/// Largeur et hauteur de la carte autour de l'image : marges, tête (nom et
/// boutons), barre des commandes de lecture, pied (faits, note) et leurs
/// espacements.
const CADRE: (f32, f32) = (36.0, 176.0);

/// Place laissée à l'image d'une fenêtre de taille `fenêtre` (points), en
/// pixels à l'échelle `échelle` ; jamais nulle.
pub fn boîte_de(fenêtre: (f32, f32), échelle: f32) -> (u32, u32) {
    let l = ((fenêtre.0 - CADRE.0).max(64.0) * échelle).round() as u32;
    let h = ((fenêtre.1 - CADRE.1).max(64.0) * échelle).round() as u32;
    (l, h)
}

/// Le lecteur d'une demande (abonnement, MLG-437) : `hyprdesk media-player`
/// lancé, ses trames et son état relayés, ses commandes transmises. Tué
/// (`kill_on_drop`) quand l'abonnement tombe : fermeture, autre fichier.
pub fn lecteur(d: &Demande) -> impl iced::futures::Stream<Item = Msg> + use<> {
    // Le binaire en cours, même remplacé depuis (mise à jour).
    lecteur_par(PathBuf::from("/proc/self/exe"), d.clone())
}

/// [`lecteur`], par le programme donné (essai : le binaire construit).
fn lecteur_par(programme: PathBuf, d: Demande) -> impl iced::futures::Stream<Item = Msg> {
    iced::stream::channel(
        4,
        async move |mut tx: iced::futures::channel::mpsc::Sender<Msg>| {
            use iced::futures::SinkExt;
            let n = d.numéro;
            let ev = move |e: LecteurÉv| Msg::QuickLook(QlMsg::Lecteur(n, e));
            let args = mp::arguments(&mp::Options {
                fichier: d.chemin.clone(),
                boîte: d.boîte,
                volume: d.volume,
                muet: d.muet,
                pause: false,
                veille: d.veille,
            });
            let mut cmd = tokio::process::Command::new(&programme);
            cmd.args(&args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true);
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(ev(LecteurÉv::Arrêté(Some(e.to_string())))).await;
                    return;
                }
            };
            let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take())
            else {
                let _ = tx.send(ev(LecteurÉv::Arrêté(None))).await;
                return;
            };
            let (ctx, mut crx) = tokio::sync::mpsc::unbounded_channel::<mp::Commande>();
            tokio::spawn(async move {
                use tokio::io::AsyncWriteExt;
                while let Some(c) = crx.recv().await {
                    if stdin.write_all(c.ligne().as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
            if tx.send(ev(LecteurÉv::Commandes(ctx))).await.is_err() {
                return;
            }
            loop {
                let m = match mp::lire_message_async(&mut stdout).await {
                    Ok(mp::Message::Trame {
                        largeur,
                        hauteur,
                        rgba,
                    }) => LecteurÉv::Trame(crate::video::Tiles::from_rgba(largeur, hauteur, rgba)),
                    Ok(mp::Message::État(é)) => LecteurÉv::État(é),
                    Err(_) => {
                        let _ = child.wait().await;
                        let _ = tx.send(ev(LecteurÉv::Arrêté(None))).await;
                        return;
                    }
                };
                if tx.send(ev(m)).await.is_err() {
                    return;
                }
            }
        },
    )
}

pub fn window_title() -> String {
    crate::i18n::tr("Coup d'œil").to_string()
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
) -> Option<image::Handle> {
    use std::os::unix::fs::MetadataExt;
    let dir = ql::cache_dir();
    let out = ql::cache_file(&dir, path, meta.mtime(), meta.len());
    if !out.is_file() {
        std::fs::create_dir_all(&dir).ok()?;
        let (prog, args) = ql::thumb_command(tool, path, &out, at);
        if ql::run_tool(&prog, &args, TOOL_LIMIT).is_none() {
            let _ = std::fs::remove_file(&out);
            return None;
        }
        ql::prune_cache(&dir);
    }
    still_image(&out)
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

/// Les 4 premiers Kio d'un fichier ordinaire.
fn head(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut buf = Vec::with_capacity(4096);
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(4096).read_to_end(&mut buf);
    }
    buf
}

/// Une image fixe, réduite à [`IMG_MAX`] de côté.
fn still_image(path: &Path) -> Option<image::Handle> {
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
    Some(image::Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

/// Les images d'un GIF ou d'un WebP animé, réduites ; `None` : une seule
/// image (à montrer fixe), ou illisible.
fn frames(path: &Path) -> Option<Vec<(image::Handle, Duration)>> {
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
        out.push((
            image::Handle::from_rgba(buf.width(), buf.height(), buf.into_raw()),
            delay,
        ));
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

/// Image d'une animation à montrer `elapsed` après son début (en boucle).
pub fn frame_at(delays: &[Duration], elapsed: Duration) -> usize {
    let total: Duration = delays.iter().sum();
    if total.is_zero() || delays.is_empty() {
        return 0;
    }
    let mut t = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
    for (i, d) in delays.iter().enumerate() {
        if t < *d {
            return i;
        }
        t -= *d;
    }
    delays.len() - 1
}

impl App {
    /// `hyprdesk quicklook <chemin>…` : ouvre la carte sur le premier chemin
    /// (les autres sont ses voisins), ou la reprend s'il y en a une : la
    /// fenêtre garde alors sa taille et sa place. Le commutateur et « Forcer
    /// à quitter » se referment. `ancre` : sur quoi centrer la fenêtre.
    pub(super) fn quicklook_open(
        &mut self,
        paths: Vec<PathBuf>,
        index: usize,
        ancre: crate::portal_fenetre::Ancre,
    ) -> Task<Msg> {
        if paths.is_empty() {
            return Task::none();
        }
        let index = index.min(paths.len() - 1);
        if let Some(q) = self.quicklook.as_mut() {
            if q.paths == paths && q.index == index {
                return Task::none();
            }
            q.paths = paths;
            q.index = index;
            q.open_with = None;
            q.source = false;
            return self.quicklook_load();
        }
        let win = Id::unique();
        let now = Instant::now();
        // Depuis le lanceur, un calque : son voile plein écran, au-dessus de
        // toutes les fenêtres et au clavier exclusif, cacherait une fenêtre.
        let fenetre = self.search.is_none();
        self.quicklook = Some(QuickLook {
            win,
            paths,
            index,
            content: None,
            opening: Fade {
                from: 0.0,
                to: 1.0,
                start: now,
                dur: crate::ui::tokens::duration(180),
            },
            anim_start: now,
            open_with: None,
            fenetre,
            rendus: ql::Rendus::default(),
            source: false,
            média: Média::default(),
            occupation: None,
        });
        if fenetre {
            // Une vraie fenêtre (MLG-435) : la règle des dialogues la fait
            // flotter, centrée sur l'écran actif ; `placer` la centre sur son
            // ancre et lui donne le clavier. Hyprland la déplace.
            let titre = window_title();
            let taille = (WIDTH as u32, HEIGHT as u32);
            let settings = crate::portal_fenetre::réglages(
                &titre,
                taille,
                &crate::portal_fenetre::Parent::Aucun,
            );
            if !cfg!(test) {
                std::thread::spawn(move || {
                    crate::portal_fenetre::poser_règle();
                    crate::portal_fenetre::placer(&titre, taille, &ancre);
                });
            }
            return Task::batch([
                self.close_switcher(),
                self.close_force_quit(),
                Task::done(Msg::NewBaseWindow { settings, id: win }),
                self.sync_modes(),
                self.quicklook_load(),
            ]);
        }
        let _ = ancre;
        Task::batch([
            self.close_switcher(),
            self.close_force_quit(),
            Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((
                        (WIDTH + 2.0 * SHADOW) as u32,
                        (HEIGHT + 2.0 * SHADOW) as u32,
                    )),
                    layer: Layer::Overlay,
                    anchor: LsAnchor::empty(),
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::Exclusive,
                    output_option: OutputOption::Active,
                    namespace: Some(NAMESPACE.into()),
                    ..Default::default()
                },
                id: win,
            }),
            self.quicklook_load(),
        ])
    }

    /// Lit l'aperçu du chemin choisi, hors du fil de l'interface. Un rendu
    /// numéroté commence (le précédent devient périmé) : l'indicateur paraît
    /// s'il dure.
    fn quicklook_load(&mut self) -> Task<Msg> {
        let Some(q) = self.quicklook.as_mut() else {
            return Task::none();
        };
        let Some(path) = q.paths.get(q.index).cloned() else {
            return Task::none();
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let n = q.rendus.commence(ql::Étape::de(&name), Instant::now());
        // Un son ou une vidéo (d'après le nom) : son lecteur part tout de
        // suite, à côté de la vignette ; celui d'avant s'arrête (MLG-437).
        q.média.lecture = None;
        // L'occupation du dossier d'avant : son calcul est abandonné avec la
        // génération (MLG-417).
        q.occupation = None;
        if ql::se_lit(&name) {
            self.quicklook_play(n, path.clone());
        }
        let theme = self.cfg.general.icon_theme.clone();
        let still = crate::ui::tokens::motion().reduced;
        let g = nouvelle_génération();
        let garder = move || GÉNÉRATION.load(std::sync::atomic::Ordering::SeqCst) == g;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    load_tant_que(&path, theme.as_deref(), still, &garder)
                })
                .await
                .ok()
            },
            move |c| match c {
                Some(c) => Msg::QuickLook(QlMsg::Loaded(n, Box::new(c))),
                None => Msg::Noop,
            },
        )
    }

    /// Calcule l'occupation du dossier montré (MLG-417), hors du fil de
    /// l'interface, gardée ensuite en cache ; abandonnée avec la génération
    /// (autre fichier, fermeture). Rien s'il en court déjà un.
    fn quicklook_occupation(&mut self) -> Task<Msg> {
        let Some(o) = self.quicklook.as_mut().and_then(|q| q.occupation.as_mut()) else {
            return Task::none();
        };
        let Some(n) = o.commence(Instant::now()) else {
            return Task::none();
        };
        let g = GÉNÉRATION.load(std::sync::atomic::Ordering::SeqCst);
        super::dirstats::calcul(
            o.root.clone(),
            n,
            move || GÉNÉRATION.load(std::sync::atomic::Ordering::SeqCst) == g,
            |n, st| Msg::QuickLook(QlMsg::Occupation(n, st)),
        )
    }

    /// Afficher dans le dossier (MLG-369) : le gestionnaire de fichiers
    /// choisi ouvre le dossier de `path`, le fichier sélectionné ; l'échec
    /// est montré.
    pub(super) fn reveal_path(&self, path: PathBuf) -> Task<Msg> {
        let apps = self.cfg.general.apps.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::filemanager::reveal(&apps, &path))
                    .await
                    .unwrap_or(Err("tâche interrompue".into()))
            },
            |r| {
                if let Err(e) = r {
                    tracing::warn!("{}", crate::tr!("afficher dans le dossier : {e}", e = e));
                    crate::hypr::notify(
                        0,
                        8000,
                        &crate::tr!("Affichage dans le dossier impossible : {e}", e = e),
                    );
                }
                Msg::Noop
            },
        )
    }

    pub(super) fn close_quicklook(&mut self) -> Task<Msg> {
        let was_window = self.quicklook.as_ref().is_some_and(|q| q.fenetre);
        let close = self.close_quicklook_surface();
        if was_window {
            // Le bureau levé reprend son clavier exclusif, s'il l'avait.
            Task::batch([close, self.sync_modes()])
        } else {
            close
        }
    }

    /// La surface du Coup d'œil est fermée (par Hyprland pour la fenêtre) :
    /// la suite de `close_quicklook`, sans fermer de nouveau la surface.
    pub(super) fn quicklook_closed(&mut self) -> Task<Msg> {
        let Some(q) = self.quicklook.take() else {
            return Task::none();
        };
        nouvelle_génération();
        if !q.fenetre {
            return Task::none();
        }
        if let Some(titre) = self
            .filechooser
            .as_ref()
            .map(|f| super::filechooser::window_title(&f.req))
            .filter(|_| !cfg!(test))
        {
            std::thread::spawn(move || crate::portal_fenetre::focaliser(&titre));
        }
        self.sync_modes()
    }

    fn close_quicklook_surface(&mut self) -> Task<Msg> {
        // Une conversion en cours est abandonnée, son outil tué.
        nouvelle_génération();
        match self.quicklook.take() {
            // La recherche de `:f` reprend la saisie là où elle était.
            Some(q) if self.search.is_some() => Task::batch([
                iced::window::close(q.win),
                iced::widget::operation::focus(super::search::INPUT_ID),
            ]),
            // Ouvert depuis le dialogue de fichiers (MLG-380) : sa fenêtre
            // reprend le clavier de Hyprland (MLG-434 : sinon il va à la
            // fenêtre sous la souris), son champ celui de la carte.
            Some(q) if self.filechooser.is_some() => {
                if let Some(titre) = self
                    .filechooser
                    .as_ref()
                    .map(|f| super::filechooser::window_title(&f.req))
                    .filter(|_| !cfg!(test))
                {
                    std::thread::spawn(move || crate::portal_fenetre::focaliser(&titre));
                }
                Task::batch([
                    iced::window::close(q.win),
                    iced::widget::operation::focus(super::filechooser::INPUT_ID),
                ])
            }
            Some(q) => iced::window::close(q.win),
            None => Task::none(),
        }
    }

    /// Lignes du menu « Ouvrir avec… » : les applications du type,
    /// l'application par défaut en tête ; aucune : une ligne grisée.
    pub(super) fn quicklook_open_with_lines(&self) -> Vec<Line<QlMsg>> {
        let Some(c) = self.quicklook.as_ref().and_then(|q| q.content.as_ref()) else {
            return Vec::new();
        };
        let mime = match (&c.mime, c.kind) {
            (Some(m), _) => m.as_str(),
            (None, Kind::Dir) => "inode/directory",
            (None, _) => "application/octet-stream",
        };
        let apps = ql::apps_for(mime, &self.apps, c.default_app.as_deref());
        if apps.is_empty() {
            return vec![
                Item::new(
                    crate::i18n::tr("Aucune application pour ce type"),
                    "",
                    QlMsg::Close,
                )
                .enabled(false)
                .into(),
            ];
        }
        apps.iter()
            .map(|a| {
                let default = c.default_app.as_deref() == Some(a.id.as_str());
                Item::new(
                    a.name.clone(),
                    a.icon.as_deref().unwrap_or(""),
                    QlMsg::OpenWith(a.id.clone()),
                )
                .detail(default.then(|| crate::i18n::tr("par défaut").to_string()))
                .into()
            })
            .collect()
    }

    /// Une image animée est montrée, mouvement non réduit, ou un rendu est
    /// en cours (seuil et animation de l'indicateur, délai) : l'horloge tourne.
    pub(super) fn quicklook_animating(&self) -> bool {
        let Some(q) = self.quicklook.as_ref() else {
            return false;
        };
        q.rendus.en_cours.is_some()
            || q.occupation
                .as_ref()
                .is_some_and(|o| o.calcul.en_cours.is_some())
            || (matches!(q.content.as_ref().map(|c| &c.body), Some(Body::Frames(_)))
                && !crate::ui::tokens::motion().reduced)
    }

    /// Le lecteur du rendu `numéro` pour `chemin` (MLG-437) : sa demande
    /// entre dans les abonnements, qui le lancent.
    fn quicklook_play(&mut self, numéro: u64, chemin: PathBuf) {
        let boîte = self.quicklook_boîte();
        let veille =
            crate::idle_video::coup_d_oeil_retient(&self.cfg.general.idle, crate::policy::get());
        let Some(q) = self.quicklook.as_mut() else {
            return;
        };
        q.média.lecture = Some(Lecture {
            demande: Demande {
                chemin,
                numéro,
                boîte,
                volume: q.média.volume,
                muet: q.média.muet,
                veille,
            },
            commandes: None,
            état: None,
            trame: None,
            arrêté: false,
            glisse: None,
        });
    }

    /// Le lecteur du fichier montré, s'il lit (prêt, sans erreur) : ses
    /// commandes se montrent et répondent (MLG-437).
    pub(super) fn quicklook_jouable(&self) -> Option<&Lecture> {
        let q = self.quicklook.as_ref()?;
        let l = q.média.lecture.as_ref()?;
        let é = l.état.as_ref()?;
        (q.paths.get(q.index) == Some(&l.demande.chemin)
            && !l.arrêté
            && é.prêt
            && é.erreur.is_none()
            && !é.sans_libmpv)
            .then_some(l)
    }

    /// Commandes de lecture (MLG-437) : vers le lecteur du fichier montré,
    /// s'il lit ; volume et muet gardés pour le fichier suivant.
    fn quicklook_commande(&mut self, m: QlMsg) {
        if self.quicklook_jouable().is_none() {
            return;
        }
        let Some(q) = self.quicklook.as_mut() else {
            return;
        };
        let média = &mut q.média;
        let Some(l) = média.lecture.as_mut() else {
            return;
        };
        match m {
            QlMsg::Bascule => l.envoie(mp::Commande::Bascule),
            QlMsg::Glisse(s) => l.glisse = Some(s.max(0.0)),
            QlMsg::Aller => {
                if let Some(s) = l.glisse.take() {
                    l.envoie(mp::Commande::Position(s));
                    // La barre reste où on l'a lâchée jusqu'à l'état suivant.
                    if let Some(é) = l.état.as_mut() {
                        é.position = s;
                        é.fin = false;
                    }
                }
            }
            QlMsg::Volume(v) => {
                let v = mp::volume_borné(v);
                média.volume = v;
                l.demande.volume = v;
                l.envoie(mp::Commande::Volume(v));
                // Bouger le volume rend le son, comme ailleurs.
                if média.muet && v > 0.0 {
                    média.muet = false;
                    l.demande.muet = false;
                    l.envoie(mp::Commande::Muet(false));
                }
            }
            QlMsg::Muet => {
                média.muet = !média.muet;
                l.demande.muet = média.muet;
                l.envoie(mp::Commande::Muet(média.muet));
            }
            _ => {}
        }
    }

    /// Place laissée à l'image, en pixels de l'écran (la plus haute échelle
    /// des écrans : une vidéo reste nette sur un écran HiDPI).
    pub(super) fn quicklook_boîte(&self) -> (u32, u32) {
        let fenêtre = self
            .quicklook
            .as_ref()
            .filter(|q| q.fenetre)
            .and_then(|q| self.sizes.get(&q.win))
            .map(|s| (s.width, s.height))
            .unwrap_or((WIDTH, HEIGHT));
        let échelle = self
            .monitors
            .iter()
            .map(|m| m.scale)
            .filter(|s| s.is_finite() && *s > 0.0)
            .fold(1.0_f32, f32::max);
        boîte_de(fenêtre, échelle)
    }

    /// La fenêtre du Coup d'œil a changé de taille : la trame suit.
    pub(super) fn quicklook_resized(&mut self, id: Id) {
        if self.quicklook.as_ref().is_none_or(|q| q.win != id) {
            return;
        }
        let boîte = self.quicklook_boîte();
        if let Some(l) = self
            .quicklook
            .as_mut()
            .and_then(|q| q.média.lecture.as_mut())
        {
            l.demande.boîte = boîte;
            l.envoie(mp::Commande::Boîte(boîte.0, boîte.1));
        }
    }

    /// La demande du lecteur en cours, pour les abonnements : il vit tant
    /// qu'elle y est.
    pub(super) fn quicklook_lecteur(&self) -> Option<Demande> {
        self.quicklook
            .as_ref()?
            .média
            .lecture
            .as_ref()
            .filter(|l| !l.arrêté)
            .map(|l| l.demande.clone())
    }

    /// Ce que dit le lecteur du rendu `n` ; celui d'un autre rendu est
    /// périmé (son abonnement est déjà tombé).
    fn quicklook_lecteur_év(&mut self, n: u64, év: LecteurÉv) {
        let boîte = self.quicklook_boîte();
        let Some(q) = self.quicklook.as_mut() else {
            return;
        };
        let Some(l) = q.média.lecture.as_mut().filter(|l| l.demande.numéro == n) else {
            return;
        };
        match év {
            LecteurÉv::Commandes(tx) => {
                // La fenêtre a pu changer depuis la demande.
                if boîte != l.demande.boîte {
                    let _ = tx.send(mp::Commande::Boîte(boîte.0, boîte.1));
                    l.demande.boîte = boîte;
                }
                l.commandes = Some(tx);
            }
            LecteurÉv::Trame(t) => {
                // La première image finit l'ouverture (l'indicateur).
                l.trame = Some(t);
                q.rendus.termine(n);
            }
            LecteurÉv::État(é) => {
                // Un son sans image est ouvert dès qu'il est prêt ; un échec
                // finit l'ouverture aussi.
                if (é.prêt && é.image.is_none()) || é.erreur.is_some() || é.sans_libmpv {
                    q.rendus.termine(n);
                }
                l.état = Some(é);
            }
            LecteurÉv::Arrêté(raison) => {
                if let Some(r) = raison {
                    tracing::warn!("{}", crate::tr!("Coup d'œil : lecteur : {r}", r = r));
                    l.état.get_or_insert_with(Default::default).erreur = Some(r);
                }
                l.arrêté = true;
                q.rendus.termine(n);
            }
        }
    }

    /// L'image de la vidéo qui joue, pour le chemin montré (pas une
    /// pochette : un son garde sa présentation).
    pub(super) fn quicklook_vidéo(&self) -> Option<&crate::video::Tiles> {
        let q = self.quicklook.as_ref()?;
        let l = q.média.lecture.as_ref()?;
        let son = l.état.as_ref().is_some_and(|é| é.pochette)
            || q.content
                .as_ref()
                .is_some_and(|c| c.path == l.demande.chemin && c.kind == Kind::Audio);
        (q.paths.get(q.index) == Some(&l.demande.chemin) && !son)
            .then_some(l.trame.as_ref())
            .flatten()
    }

    /// Ce qui manque à la lecture, dit sous l'aperçu.
    pub(super) fn quicklook_lecture_note(&self) -> Option<String> {
        let é = self
            .quicklook
            .as_ref()?
            .média
            .lecture
            .as_ref()?
            .état
            .as_ref()?;
        if é.sans_libmpv {
            return Some(
                crate::i18n::tr("Lecture indisponible : installer mpv (libmpv).").to_string(),
            );
        }
        é.erreur
            .as_ref()
            .map(|e| crate::tr!("Lecture impossible : {e}", e = e))
    }

    /// Titre de la fenêtre du Coup d'œil (aucun pour les autres surfaces).
    pub(in crate::ui) fn quicklook_title(&self, id: Id) -> Option<String> {
        self.quicklook
            .as_ref()
            .filter(|q| q.win == id && q.fenetre)
            .map(|_| window_title())
    }

    pub(super) fn quicklook_update(&mut self, m: QlMsg) -> Task<Msg> {
        match m {
            QlMsg::Loaded(n, c) => {
                // Un rendu périmé (autre fichier, abandonné) est ignoré ; celui
                // dont le lecteur a déjà montré une image reste attendu.
                if let Some(q) = self.quicklook.as_mut()
                    && (q.rendus.termine(n)
                        || q.média
                            .lecture
                            .as_ref()
                            .is_some_and(|l| l.demande.numéro == n))
                    && q.paths.get(q.index) == Some(&c.path)
                {
                    // Un son ou une vidéo que le nom ne disait pas : le type
                    // lu le dit.
                    let lire =
                        matches!(c.kind, Kind::Video | Kind::Audio) && q.média.lecture.is_none();
                    let path = c.path.clone();
                    let mut c = *c;
                    // Un dossier : son occupation gardée, montrée tout de
                    // suite ; calculée si elle manque ou est périmée (MLG-417).
                    let dossier = matches!(c.body, Body::Dir(_));
                    if dossier {
                        q.occupation = Some(super::dirstats::Occupation::de(
                            path.clone(),
                            c.gardé.take(),
                        ));
                    }
                    q.content = Some(c);
                    q.anim_start = Instant::now();
                    if lire {
                        self.quicklook_play(n, path);
                    }
                    if dossier
                        && self
                            .quicklook
                            .as_ref()
                            .and_then(|q| q.occupation.as_ref())
                            .is_some_and(|o| o.à_calculer())
                    {
                        return self.quicklook_occupation();
                    }
                }
                Task::none()
            }
            QlMsg::Occupation(n, st) => {
                if let Some(o) = self.quicklook.as_mut().and_then(|q| q.occupation.as_mut()) {
                    o.reçoit(n, st);
                }
                Task::none()
            }
            QlMsg::Rafraîchir => self.quicklook_occupation(),
            QlMsg::Lecteur(n, év) => {
                self.quicklook_lecteur_év(n, év);
                Task::none()
            }
            m @ (QlMsg::Bascule
            | QlMsg::Glisse(_)
            | QlMsg::Aller
            | QlMsg::Volume(_)
            | QlMsg::Muet) => {
                self.quicklook_commande(m);
                Task::none()
            }
            QlMsg::Move(d) => {
                let Some(q) = self.quicklook.as_mut() else {
                    return Task::none();
                };
                let to = ql::neighbor(q.paths.len(), q.index, d);
                if to == q.index {
                    return Task::none();
                }
                q.index = to;
                q.open_with = None;
                q.source = false;
                self.quicklook_load()
            }
            QlMsg::Source => {
                if let Some(q) = self.quicklook.as_mut() {
                    q.source = !q.source;
                }
                Task::none()
            }
            QlMsg::SendToPhone(id, name) => {
                if let Some(p) = self
                    .quicklook
                    .as_ref()
                    .and_then(|q| q.paths.get(q.index))
                    .filter(|p| p.is_file())
                {
                    crate::kdeconnect::share_in_background(id, name, p.clone());
                }
                Task::none()
            }
            QlMsg::Open => {
                let path = self
                    .quicklook
                    .as_ref()
                    .and_then(|q| q.paths.get(q.index))
                    .cloned();
                let close = self.close_quicklook();
                match path {
                    Some(p) => Task::batch([
                        close,
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    crate::launch::open_path_checked(&p)
                                })
                                .await
                                .unwrap_or(Err("tâche interrompue".into()))
                            },
                            |r| {
                                if let Err(e) = r {
                                    // L'échec est montré, pas seulement
                                    // journalisé (HIG PAT-11).
                                    tracing::warn!("{}", crate::tr!("ouverture : {e}", e = e));
                                    crate::hypr::notify(
                                        0,
                                        8000,
                                        &crate::tr!("Ouverture impossible : {e}", e = e),
                                    );
                                }
                                Msg::Noop
                            },
                        ),
                    ]),
                    None => close,
                }
            }
            QlMsg::Close => self.close_quicklook(),
            QlMsg::OpenWithMenu => {
                let Some(q) = self.quicklook.as_mut() else {
                    return Task::none();
                };
                if q.open_with.take().is_some() {
                    return Task::none();
                }
                q.open_with = Some(None);
                let lines = self.quicklook_open_with_lines();
                let icons = super::menu::icons(&lines);
                Task::batch(icons.iter().map(|n| self.want_icon(n)).collect::<Vec<_>>())
            }
            QlMsg::MenuStep(down) => {
                let lines = self.quicklook_open_with_lines();
                if let Some(q) = self.quicklook.as_mut()
                    && let Some(sel) = q.open_with.as_mut()
                {
                    *sel = super::menu::step(&lines, *sel, down);
                }
                Task::none()
            }
            QlMsg::MenuChoose => {
                let lines = self.quicklook_open_with_lines();
                let chosen = self
                    .quicklook
                    .as_ref()
                    .and_then(|q| q.open_with.flatten())
                    .and_then(|i| match lines.get(i) {
                        Some(Line::Item(it)) if it.enabled => Some(it.msg.clone()),
                        _ => None,
                    });
                match chosen {
                    Some(m) => self.quicklook_update(m),
                    None => Task::none(),
                }
            }
            QlMsg::OpenWith(id) => {
                let path = self
                    .quicklook
                    .as_ref()
                    .and_then(|q| q.paths.get(q.index))
                    .cloned();
                let close = self.close_quicklook();
                let Some(path) = path else {
                    return close;
                };
                let open = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let entry = crate::launch::find_desktop_file(&id)
                                .and_then(|f| std::fs::read_to_string(f).ok())
                                .and_then(|s| {
                                    crate::launch::parse_desktop_entry(&s, crate::i18n::code())
                                })?;
                            Some(ql::exec_with(&entry.exec, &path))
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    |cmd| match cmd {
                        Some(cmd) => Msg::QuickLook(QlMsg::Run(cmd)),
                        None => Msg::Noop,
                    },
                );
                Task::batch([close, open])
            }
            QlMsg::Run(cmd) => self.run_from_desktop(cmd, false),
            QlMsg::Reveal => {
                let path = self
                    .quicklook
                    .as_ref()
                    .and_then(|q| q.paths.get(q.index))
                    .cloned();
                let close = self.close_quicklook();
                match path {
                    Some(p) => Task::batch([close, self.reveal_path(p)]),
                    None => close,
                }
            }
            // Le rendu suivant choisit l'image du moment ; un rendu trop long
            // est abandonné pour la fiche, avec la raison.
            QlMsg::Tick => {
                let theme = self.cfg.general.icon_theme.clone();
                if let Some(q) = self.quicklook.as_mut()
                    && let Some(gone) = q.rendus.abandonne_si_dépassé(Instant::now())
                    && let Some(path) = q.paths.get(q.index)
                {
                    // L'outil qui tournait encore est tué.
                    nouvelle_génération();
                    let note = crate::tr!(
                        "Aperçu abandonné : le rendu a dépassé {s} s.",
                        s = gone.étape.délai().as_secs()
                    );
                    q.content = Some(fiche(path, theme.as_deref(), note));
                }
                Task::none()
            }
        }
    }

    pub(in crate::ui) fn view_quicklook(&self) -> Element<'_, Msg> {
        let Some(q) = &self.quicklook else {
            return iced::widget::Space::new().into();
        };
        let now = Instant::now();
        // En fenêtre, l'entrée est celle de Hyprland : pas de fondu ici.
        let a = if q.fenetre {
            1.0
        } else {
            q.opening.value(now).clamp(0.0, 1.0)
        };
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, a);
        let dim = Color { a: 0.6 * a, ..fg };
        let accent = color(th.accent, a);
        let bg = color(
            th.bg,
            th.shown(crate::config::Place::Menus).opacity.max(0.97) * a,
        );
        let ts = crate::ui::tokens::ts;
        let path = q.paths.get(q.index);
        let c = q
            .content
            .as_ref()
            // Le chemin a changé : l'ancien aperçu reste, estompé, jusqu'au nouveau.
            .map(|c| (c, Some(&c.path) == path));
        let name = c.map_or_else(
            || {
                path.and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            },
            |(c, _)| c.name.clone(),
        );
        let mut head = row![
            text(name.clone())
                .font(self.title_font())
                .size(ts(15.0))
                .color(fg)
                .width(Length::Fill)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if q.paths.len() > 1 {
            head = head.push(
                text(format!("{} / {}", q.index + 1, q.paths.len()))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(dim),
            );
        }
        // Page HTML rendue (MLG-436) : « Source » montre le texte coloré,
        // « Page » revient au rendu.
        if let Some((c, true)) = c
            && c.page.is_some()
        {
            let label = if q.source { "Page" } else { "Source" };
            head = head.push(
                button(crate::i18n::text(label).font(self.font).size(ts(13.0)))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(Msg::QuickLook(QlMsg::Source)),
            );
        }
        // Un fichier, un téléphone joignable qui reçoit les fichiers
        // (MLG-375) : « Envoyer à … », depuis le bureau comme depuis la
        // recherche (Espace sur un résultat de `:f`).
        if c.is_some_and(|(c, fresh)| fresh && !matches!(c.kind, Kind::Dir)) {
            for d in crate::sources::kdeconnect::peek()
                .into_iter()
                .filter(|d| d.has(crate::kdeconnect::SHARE))
                .take(2)
            {
                head = head.push(
                    button(
                        text(crate::tr!("Envoyer à {n}", n = d.name))
                            .font(self.font)
                            .size(ts(13.0)),
                    )
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(Msg::QuickLook(QlMsg::SendToPhone(d.id, d.name))),
                );
            }
        }
        head = head.push(
            button(
                crate::i18n::text("Afficher dans le dossier")
                    .font(self.font)
                    .size(ts(13.0)),
            )
            .padding([6, 14])
            .style(button::secondary)
            .on_press(Msg::QuickLook(QlMsg::Reveal)),
        );
        head = head.push(
            button(
                crate::i18n::text("Ouvrir avec…")
                    .font(self.font)
                    .size(ts(13.0)),
            )
            .padding([6, 14])
            .style(button::secondary)
            .on_press(Msg::QuickLook(QlMsg::OpenWithMenu)),
        );
        head = head.push(
            button(crate::i18n::text("Ouvrir").font(self.font).size(ts(13.0)))
                .padding([6, 14])
                .style(button::primary)
                .on_press(Msg::QuickLook(QlMsg::Open)),
        );
        let fresh = c.is_none_or(|(_, f)| f);
        // Un rendu qui dure (MLG-435) : l'indicateur, passé le seuil ; avant
        // lui, l'aperçu précédent estompé, ou rien (pas de clignotement).
        let body: Element<'_, Msg> = match (q.rendus.indicateur(now), c) {
            (Some(r), _) => self.quicklook_indicator(r, now, &name, fg, dim, accent),
            // La vidéo qui joue (MLG-437), à la taille de la fenêtre.
            (None, _) if let Some(t) = self.quicklook_vidéo() => t.view_contain(a),
            (None, None) => iced::widget::Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            (None, Some((c, _))) => {
                self.quicklook_body(q, c, fg, dim, accent, if fresh { a } else { 0.5 * a })
            }
        };
        // Un son ou une vidéo qui lit (MLG-437) : un clic sur l'image met en
        // pause ou reprend, la barre des commandes est sous l'image.
        let commandes = self.quicklook_jouable().map(|l| self.quicklook_barre(l, a));
        let body: Element<'_, Msg> = match commandes {
            Some(_) => iced::widget::mouse_area(body)
                .on_press(Msg::QuickLook(QlMsg::Bascule))
                .into(),
            None => body,
        };
        let facts = c.map(|(c, _)| facts_line(c)).unwrap_or_default();
        let mut foot = column![
            text(facts)
                .font(self.font)
                .size(ts(12.0))
                .color(dim)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        ]
        .spacing(4);
        if let Some(note) = self
            .quicklook_lecture_note()
            .or_else(|| c.and_then(|(c, _)| c.note.clone()))
        {
            foot = foot.push(text(note).font(self.font).size(ts(12.0)).color(accent));
        }
        let mut inner = column![head, container(body).height(Length::Fill)]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill);
        if let Some(barre) = commandes {
            inner = inner.push(barre);
        }
        let inner = inner.push(foot);
        // « Ouvrir avec… » : le menu commun, posé sous les boutons de la tête.
        let inner: Element<'_, Msg> = match q.open_with {
            Some(sel) => {
                let lines = self.quicklook_open_with_lines();
                let ink = self.menu_ink(a);
                let h = super::menu::height(&lines).min(MENU_MAX_H);
                let menu = container(
                    scrollable(self.menu_lines(ink, &lines, sel, Msg::QuickLook))
                        .height(h)
                        .width(Length::Fill),
                )
                .padding(6)
                .width(MENU_W)
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    border: Border::default()
                        .rounded(super::design::SMALL_RADIUS)
                        .width(1)
                        .color(Color { a: 0.16 * a, ..fg }),
                    shadow: Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.35 * a),
                        offset: Vector::new(0.0, 6.0),
                        blur_radius: 18.0,
                    },
                    ..Default::default()
                });
                iced::widget::stack![
                    inner,
                    container(menu)
                        .width(Length::Fill)
                        .align_right(Length::Fill)
                        .padding(iced::Padding {
                            top: 40.0,
                            ..iced::Padding::ZERO
                        }),
                ]
                .into()
            }
            None => inner.into(),
        };
        if q.fenetre {
            // La fenêtre (MLG-435) : la carte la remplit, et suit sa taille ;
            // bordure, coins, ombre et entrée sont ceux de Hyprland, comme
            // pour le dialogue de fichiers.
            return container(inner)
                .padding(18)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    text_color: Some(fg),
                    ..Default::default()
                })
                .into();
        }
        let card = container(inner)
            .padding(18)
            .width(WIDTH)
            .height(HEIGHT)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(super::design::RADIUS)
                    .width(1)
                    .color(Color { a: 0.12 * a, ..fg }),
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.45 * a),
                    offset: Vector::new(0.0, 10.0),
                    blur_radius: 24.0,
                },
                text_color: Some(fg),
                ..Default::default()
            });
        let card = super::glass::over(card, crate::config::Place::Menus, super::design::RADIUS, fg);
        // Entrée : la carte monte de quelques pixels en se dévoilant ; en
        // mouvement réduit, le fondu seul.
        let rise = if crate::ui::tokens::motion().reduced {
            0.0
        } else {
            (1.0 - a) * 14.0
        };
        container(container(card).padding(iced::Padding {
            top: rise,
            bottom: 0.0,
            left: 0.0,
            right: 0.0,
        }))
        .padding(SHADOW)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }

    /// Barre des commandes d'un son ou d'une vidéo (MLG-437) : lecture ou
    /// pause, temps écoulé, position (cliquable, glissable), durée, muet,
    /// volume.
    fn quicklook_barre<'a>(&'a self, l: &'a Lecture, a: f32) -> Element<'a, Msg> {
        use iced::widget::slider;
        let ts = crate::ui::tokens::ts;
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, a);
        let dim = Color { a: 0.6 * a, ..fg };
        let é = l.état.clone().unwrap_or_default();
        let joue = !é.pause && !é.fin;
        let bouton = |icône: &str, repli: &str, msg: QlMsg| -> Element<'a, Msg> {
            let glyphe = self.icon_named(icône, 17.0, fg).unwrap_or_else(|| {
                text(repli.to_string())
                    .font(self.font)
                    .size(ts(15.0))
                    .color(fg)
                    .into()
            });
            button(container(glyphe).center_x(28).center_y(28))
                .padding(0)
                .style(move |_, status| button::Style {
                    background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                        .then(|| Color { a: 0.10 * a, ..fg }.into()),
                    text_color: fg,
                    border: Border::default().rounded(super::design::SMALL_RADIUS),
                    ..Default::default()
                })
                .on_press(Msg::QuickLook(msg))
                .into()
        };
        // Rail fin, à l'accent du thème (comme les curseurs de la barre).
        let style = move |theme: &iced::Theme, status| {
            let mut s = super::design::bar_slider_alpha(theme, status, a);
            s.rail.width = 4.0;
            s.rail.border = Border::default().rounded(2);
            s.handle.shape = slider::HandleShape::Circle { radius: 6.0 };
            s
        };
        let temps = |s: f64| {
            text(ql::temps_de_lecture(s))
                .font(self.font)
                .size(ts(12.0))
                .color(dim)
        };
        let (icône, repli) = if joue {
            ("media-playback-pause-symbolic", "Ⅱ")
        } else {
            ("media-playback-start-symbolic", "▶")
        };
        let position = l.glisse.unwrap_or(é.position);
        let mut barre = row![bouton(icône, repli, QlMsg::Bascule), temps(position)]
            .spacing(10)
            .align_y(Alignment::Center);
        barre = match é.durée.filter(|d| d.is_finite() && *d > 0.0) {
            Some(d) => barre
                .push(
                    slider(0.0..=d, position.clamp(0.0, d), |s| {
                        Msg::QuickLook(QlMsg::Glisse(s))
                    })
                    .on_release(Msg::QuickLook(QlMsg::Aller))
                    .step(0.05)
                    .width(Length::Fill)
                    .style(style),
                )
                .push(temps(d)),
            // Durée inconnue (flux) : pas de barre de position.
            None => barre.push(iced::widget::Space::new().width(Length::Fill)),
        };
        let muet = self.quicklook.as_ref().is_some_and(|q| q.média.muet);
        let volume = self.quicklook.as_ref().map_or(100.0, |q| q.média.volume);
        let icône_son = crate::ui::plugins::bar::surface::volume_icon(Some((
            (volume / 100.0) as f32,
            muet || volume <= 0.0,
        )));
        barre
            .push(bouton(icône_son, if muet { "×" } else { "♪" }, QlMsg::Muet))
            .push(
                slider(0.0..=100.0, if muet { 0.0 } else { volume }, |v| {
                    Msg::QuickLook(QlMsg::Volume(v))
                })
                .step(1.0)
                .width(90)
                .style(style),
            )
            .into()
    }

    /// L'indicateur d'un rendu en cours : trois points à l'accent du thème
    /// qui ondulent (fixes en mouvement réduit), le nom du fichier et ce qui
    /// se passe.
    pub(super) fn quicklook_indicator<'a>(
        &'a self,
        r: ql::Rendu,
        now: Instant,
        name: &str,
        fg: Color,
        dim: Color,
        accent: Color,
    ) -> Element<'a, Msg> {
        let ts = crate::ui::tokens::ts;
        let t = now.saturating_duration_since(r.début).as_secs_f32();
        let still = crate::ui::tokens::motion().reduced;
        let mut dots = row![].spacing(8);
        for i in 0..3 {
            let k = if still {
                0.7
            } else {
                0.3 + 0.7 * (0.5 + 0.5 * (t * 7.0 - i as f32 * 0.9).sin())
            };
            let c = Color {
                a: accent.a * k,
                ..accent
            };
            dots = dots.push(
                container(iced::widget::Space::new().width(10).height(10)).style(move |_| {
                    container::Style {
                        background: Some(c.into()),
                        border: Border::default().rounded(5),
                        ..Default::default()
                    }
                }),
            );
        }
        let what = match r.étape {
            ql::Étape::Chargement => crate::i18n::tr("Chargement…"),
            ql::Étape::Conversion | ql::Étape::Bureautique => crate::i18n::tr("Conversion…"),
        };
        container(
            column![
                dots,
                text(name.to_string())
                    .font(self.font)
                    .size(ts(13.0))
                    .color(fg)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                text(what.to_string())
                    .font(self.font)
                    .size(ts(12.0))
                    .color(dim),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .into()
    }

    fn quicklook_body<'a>(
        &'a self,
        q: &'a QuickLook,
        c: &'a Content,
        fg: Color,
        dim: Color,
        accent: Color,
        a: f32,
    ) -> Element<'a, Msg> {
        let ts = crate::ui::tokens::ts;
        let picture = |h: image::Handle| -> Element<'a, Msg> {
            container(
                image(h)
                    .content_fit(iced::ContentFit::ScaleDown)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .opacity(a)
                    .border_radius(super::design::SMALL_RADIUS),
            )
            .center(Length::Fill)
            .into()
        };
        // Page HTML rendue (MLG-436) : la capture à la largeur de la carte,
        // qui défile ; la source au bouton « Source ».
        if let Some(p) = c.page.as_ref().filter(|_| !q.source) {
            return scrollable(
                image(p.image.clone())
                    .content_fit(iced::ContentFit::Contain)
                    .width(Length::Fill)
                    .opacity(a)
                    .border_radius(super::design::SMALL_RADIUS),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        }
        match &c.body {
            Body::Image(h) => picture(h.clone()),
            // Les pages à la largeur de la carte, l'une sous l'autre, qui
            // défilent (MLG-416).
            Body::Pages(pages) => {
                let mut col = column![].spacing(14).width(Length::Fill);
                for h in pages.iter() {
                    col = col.push(
                        image(h.clone())
                            .content_fit(iced::ContentFit::Contain)
                            .width(Length::Fill)
                            .opacity(a)
                            .border_radius(super::design::SMALL_RADIUS),
                    );
                }
                scrollable(col)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
            Body::Frames(f) => {
                let delays: Vec<Duration> = f.iter().map(|(_, d)| *d).collect();
                let i = if crate::ui::tokens::motion().reduced {
                    0
                } else {
                    frame_at(&delays, q.anim_start.elapsed())
                };
                picture(f[i].0.clone())
            }
            Body::Vector(h) => container(
                svg(h.clone())
                    .content_fit(iced::ContentFit::Contain)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .opacity(a),
            )
            .center(Length::Fill)
            .into(),
            Body::Text { lines, more } => {
                let mono = Font::MONOSPACE;
                let comment = Color { a: 0.5 * a, ..fg };
                let string = super::design::mix(accent, fg, 0.45);
                let number = super::design::mix(accent, fg, 0.2);
                let mut col = column![].spacing(1);
                for l in lines.iter() {
                    let spans: Vec<iced::widget::text::Span<'a, (), Font>> = l
                        .iter()
                        .map(|(t, s)| {
                            let (c, f) = match t {
                                Tok::Plain => (fg, mono),
                                Tok::Comment => (comment, mono),
                                Tok::Str => (string, mono),
                                Tok::Number => (number, mono),
                                Tok::Keyword => (
                                    accent,
                                    Font {
                                        weight: iced::font::Weight::Bold,
                                        ..mono
                                    },
                                ),
                            };
                            iced::widget::span(s.as_str()).color(c).font(f)
                        })
                        .collect();
                    col = col.push(
                        iced::widget::rich_text(spans)
                            .size(ts(12.0))
                            .font(mono)
                            .wrapping(iced::widget::text::Wrapping::None),
                    );
                }
                if *more {
                    col = col.push(
                        crate::i18n::text("… la suite dans l'application.")
                            .font(self.font)
                            .size(ts(12.0))
                            .color(dim),
                    );
                }
                scrollable(container(col).padding([4, 6]))
                    .direction(scrollable::Direction::Both {
                        vertical: scrollable::Scrollbar::default(),
                        horizontal: scrollable::Scrollbar::default(),
                    })
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
            // L'occupation (MLG-417) : du cache, puis du calcul ; la ligne
            // rapide en attendant le premier chiffre.
            Body::Dir(st) => self.dirstats_view(
                c,
                q.occupation.as_ref().filter(|o| o.root == c.path),
                Some(dir_line(st)),
                false,
                Msg::QuickLook(QlMsg::Rafraîchir),
                Instant::now(),
                a,
            ),
            Body::Audio(cover) => {
                // Ce que le lecteur en dit (MLG-437) complète ffprobe : titre
                // et artiste, pochette trouvée par mpv, position.
                let lecture = q
                    .média
                    .lecture
                    .as_ref()
                    .filter(|l| l.demande.chemin == c.path);
                let état = lecture.and_then(|l| l.état.as_ref());
                let info = c.media.clone().unwrap_or_default();
                let title = info
                    .title
                    .clone()
                    .or_else(|| état.and_then(|é| é.titre.clone()))
                    .unwrap_or_else(|| c.name.clone());
                let artist = info
                    .artist
                    .clone()
                    .or_else(|| état.and_then(|é| é.artiste.clone()));
                let by: Vec<String> = [artist, info.album.clone()].into_iter().flatten().collect();
                let trame = lecture
                    .filter(|l| l.état.as_ref().is_some_and(|é| é.pochette))
                    .and_then(|l| l.trame.as_ref());
                let art: Element<'a, Msg> = match (
                    ql::art_du_son(cover.is_some(), trame.is_some(), c.onde.is_some()),
                    cover,
                    trame,
                ) {
                    (ql::ArtSon::Pochette, Some(h), _) => image(h.clone())
                        .width(240)
                        .height(240)
                        .content_fit(iced::ContentFit::Cover)
                        .opacity(a)
                        .border_radius(super::design::SMALL_RADIUS)
                        .into(),
                    (ql::ArtSon::PochetteDuLecteur, _, Some(t)) => {
                        container(t.view_contain(a)).width(240).height(240).into()
                    }
                    (ql::ArtSon::Onde, ..) => {
                        let crêtes = c.onde.clone().unwrap_or_default();
                        let position = lecture
                            .and_then(|l| l.glisse)
                            .or(état.map(|é| é.position))
                            .unwrap_or(0.0);
                        let durée = état
                            .and_then(|é| é.durée)
                            .or(info.duration.map(|d| d.as_secs_f64()));
                        onde_vue(&crêtes, position, durée, fg, accent, a)
                    }
                    _ => self.quicklook_icon(c, fg, a),
                };
                let mut col = column![
                    art,
                    text(title)
                        .font(self.title_font())
                        .size(ts(17.0))
                        .color(fg)
                        .align_x(Alignment::Center)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                ]
                .spacing(10)
                .align_x(Alignment::Center);
                if !by.is_empty() {
                    col = col.push(
                        text(by.join(" — "))
                            .font(self.font)
                            .size(ts(13.0))
                            .color(dim),
                    );
                }
                container(col).center(Length::Fill).into()
            }
            Body::Facts => self.quicklook_sheet(c, None, fg, dim, a),
            Body::Missing => self.quicklook_sheet(
                c,
                Some(crate::i18n::tr("Introuvable : déplacé ou supprimé ?").to_string()),
                fg,
                dim,
                a,
            ),
        }
    }

    /// La fiche : grande icône, nom, ce qu'on sait du chemin.
    fn quicklook_sheet<'a>(
        &'a self,
        c: &'a Content,
        line: Option<String>,
        fg: Color,
        dim: Color,
        a: f32,
    ) -> Element<'a, Msg> {
        let ts = crate::ui::tokens::ts;
        let mut col = column![
            self.quicklook_icon(c, fg, a),
            text(c.name.clone())
                .font(self.title_font())
                .size(ts(17.0))
                .color(fg)
                .align_x(Alignment::Center)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(10)
        .align_x(Alignment::Center);
        if let Some(l) = line {
            col = col.push(text(l).font(self.font).size(ts(13.0)).color(dim));
        }
        container(col).center(Length::Fill).into()
    }

    /// La grande icône d'un chemin (thème d'icônes, sinon pastille de repli).
    fn quicklook_icon<'a>(&'a self, c: &'a Content, fg: Color, a: f32) -> Element<'a, Msg> {
        self.file_icon(c, f32::from(ICON), fg, a)
    }

    /// L'icône d'un chemin à ce côté (aussi le panneau d'aperçu du dialogue
    /// de fichiers, MLG-415).
    pub(super) fn file_icon<'a>(
        &'a self,
        c: &'a Content,
        side: f32,
        fg: Color,
        a: f32,
    ) -> Element<'a, Msg> {
        match &c.icon {
            Some(p) if p.extension().is_some_and(|e| e == "svg") => svg(svg::Handle::from_path(p))
                .width(side)
                .height(side)
                .opacity(a)
                .into(),
            Some(p) => image(image::Handle::from_path(p))
                .width(side)
                .height(side)
                .opacity(a)
                .into(),
            // Aucune image au thème : la pastille de repli, jamais un vide.
            None => {
                let th = &self.cfg.general.theme;
                let accent = color(th.accent, a);
                crate::ui::icons::fallback_icon(
                    &c.name,
                    side,
                    accent,
                    super::design::on_accent(accent, fg, color(th.bg, 1.0)),
                    self.title_font(),
                )
            }
        }
    }
}

/// Forme d'onde d'un son (MLG-437) : une barre par crête, centrée ; les
/// barres déjà jouées à l'accent du thème, les autres estompées.
pub(super) fn onde_vue<'a>(
    crêtes: &[f32],
    position: f64,
    durée: Option<f64>,
    fg: Color,
    accent: Color,
    a: f32,
) -> Element<'a, Msg> {
    const HAUT: f32 = 120.0;
    let jouées = ql::barres_jouées(crêtes.len(), position, durée);
    let reste = Color { a: 0.32 * a, ..fg };
    let barres = row(crêtes.iter().enumerate().map(|(i, &x)| {
        let teinte = if i < jouées { accent } else { reste };
        container(iced::widget::Space::new())
            .width(Length::Fill)
            .height((x.clamp(0.0, 1.0) * HAUT).max(2.0))
            .style(move |_| container::Style {
                background: Some(teinte.into()),
                border: Border::default().rounded(1.5),
                ..Default::default()
            })
            .into()
    }))
    .spacing(2)
    .height(HAUT)
    .align_y(Alignment::Center);
    container(barres).max_width(560).width(Length::Fill).into()
}

/// Pied de la carte : taille, date, emplacement.
pub(super) fn facts_line(c: &Content) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = &c.media {
        if let Some(d) = m.duration {
            parts.push(ql::format_duration(d));
        }
        if let Some((w, h)) = m.size {
            parts.push(format!("{w} × {h}"));
        }
    }
    if let Some(s) = c.size {
        parts.push(super::context::human_size(s));
    }
    if let Some(d) = &c.modified {
        parts.push(crate::tr!("modifié le {d}", d = d));
    }
    if !c.location.is_empty() {
        parts.push(c.location.clone());
    }
    parts.join(" · ")
}

/// Ce que la fiche dit d'un dossier.
pub(super) fn dir_line(st: &ql::DirStats) -> String {
    let items = if st.items == 1 {
        crate::tr!("1 élément").to_string()
    } else {
        crate::tr!("{n} éléments", n = st.items)
    };
    let size = super::context::human_size(st.size);
    if st.complete {
        crate::tr!("{items} · {size}", items = items, size = size)
    } else {
        crate::tr!("{items} · au moins {size}", items = items, size = size)
    }
}

#[cfg(test)]
mod tests {

    /// MLG-437, essai réel (ignoré : il faut le binaire construit et une
    /// vidéo, `HYPRDESK_ESSAI_VIDEO`) : le flux de l'abonnement lance le
    /// lecteur, relaie ses trames et son état, transmet ses commandes, et le
    /// lecteur meurt avec le flux.
    #[test]
    #[ignore]
    fn lecteur_réel() {
        use iced::futures::StreamExt;
        let Ok(vidéo) = std::env::var("HYPRDESK_ESSAI_VIDEO") else {
            return;
        };
        let exe = std::env::current_exe().unwrap();
        let programme = exe.parent().unwrap().parent().unwrap().join("hyprdesk");
        let d = Demande {
            chemin: PathBuf::from(&vidéo),
            numéro: 7,
            boîte: (640, 480),
            volume: 5.0,
            muet: true,
            veille: false,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let mut flux = Box::pin(lecteur_par(programme, d));
            let (mut trames, mut prêt, mut tx) = (0, false, None);
            let fin = tokio::time::Instant::now() + Duration::from_secs(3);
            while let Ok(Some(m)) = tokio::time::timeout_at(fin, flux.next()).await {
                match m {
                    Msg::QuickLook(QlMsg::Lecteur(7, LecteurÉv::Commandes(t))) => tx = Some(t),
                    Msg::QuickLook(QlMsg::Lecteur(7, LecteurÉv::Trame(t))) => {
                        assert_eq!(t.size(), (640, 360));
                        trames += 1;
                    }
                    Msg::QuickLook(QlMsg::Lecteur(7, LecteurÉv::État(é))) => prêt |= é.prêt,
                    m => panic!("message inattendu : {m:?}"),
                }
            }
            assert!(prêt && trames >= 30, "{trames} trames");
            tx.unwrap().send(mp::Commande::Pause).unwrap();
            drop(flux);
        });
        // Le flux tombé, plus aucun lecteur sur ce fichier.
        std::thread::sleep(Duration::from_millis(300));
        let out = std::process::Command::new("pgrep")
            .args([
                "-u",
                &crate::procfs::uid_arg(),
                "-f",
                &format!("media-player --box .* -- {vidéo}"),
            ])
            .output()
            .unwrap();
        assert!(out.stdout.is_empty(), "lecteur resté : {:?}", out);
    }

    /// MLG-437 : la place de l'image dans la fenêtre, à l'échelle de
    /// l'écran, jamais nulle.
    #[test]
    fn boîte_de_l_image() {
        assert_eq!(boîte_de((820.0, 620.0), 1.0), (784, 444));
        assert_eq!(boîte_de((820.0, 620.0), 2.0), (1568, 888));
        let (l, h) = boîte_de((10.0, 10.0), 1.0);
        assert!(l >= 64 && h >= 64);
    }

    use super::*;

    #[test]
    fn image_d_une_animation_selon_le_temps() {
        let d = [Duration::from_millis(100), Duration::from_millis(50)];
        assert_eq!(frame_at(&d, Duration::from_millis(0)), 0);
        assert_eq!(frame_at(&d, Duration::from_millis(99)), 0);
        assert_eq!(frame_at(&d, Duration::from_millis(100)), 1);
        // En boucle.
        assert_eq!(frame_at(&d, Duration::from_millis(160)), 0);
        assert_eq!(frame_at(&[], Duration::from_millis(5)), 0);
    }

    #[test]
    fn reduction_proportionnelle() {
        assert_eq!(fit(1520, 760, 760), (760, 380));
        assert_eq!(fit(100, 400, 200), (50, 200));
    }

    #[test]
    fn fiche_d_un_chemin_disparu_et_d_un_dossier() {
        let c = load(Path::new("/nonexistent/hyprdesk-ql"), None, true);
        assert!(matches!(c.body, Body::Missing));
        assert_eq!(c.name, "hyprdesk-ql");
        let dir = std::env::temp_dir().join(format!("hyprdesk-qlui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn main() {}\n").unwrap();
        let c = load(&dir, None, true);
        assert!(matches!(c.body, Body::Dir(ql::DirStats { items: 1, .. })));
        let c = load(&dir.join("a.rs"), None, true);
        assert!(matches!(&c.body, Body::Text { lines, more: false } if lines.len() == 1));
        assert_eq!(c.size, Some(13));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
