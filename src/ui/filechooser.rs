//! Dialogue de fichiers hyprdesk (MLG-380) : la carte qui répond aux
//! demandes `OpenFile`, `SaveFile` et `SaveFiles` du portail, en composant
//! iced ([`Dialogue`], MLG-462) que le socle `hyprdesk-portal` monte
//! (`portal_fichiers`) ; `hyprdesk preview` la dessine à l'apparence du démon.
//!
//! Chaque demande ouvre une carte du calque overlay, centrée, clavier
//! exclusif, matière des menus du thème : barre latérale (dossier
//! personnel, Récents, signets partagés avec GTK, volumes, l'ordinateur),
//! liste du dossier (dossiers d'abord, ordre naturel, filtres du demandeur,
//! cachés à Ctrl+H), champ du nom (enregistrement) ou du chemin (ouverture :
//! sa frappe choisit la ligne qui commence ainsi, Tab complète), filtres et
//! `choices`, confirmation avant d'écraser. Entrée valide, Échap annule.
//! Espace montre la ligne au Coup d'œil (MLG-362) ; Ctrl + F cherche dans
//! l'index des fichiers (`:f`) ; les images ont leur vignette ; la carte
//! s'ouvre sur l'écran de l'application qui demande, sinon l'écran actif.
//!
//! Une seule carte à la fois : une demande arrivée pendant qu'une carte est
//! ouverte est lâchée, et le service la relaie aussitôt à gtk.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::widget::{Space, text_input};
use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, text};
use iced::window::Id;
use iced::{Alignment, Border, Color, Element, Length, Shadow, Task, Vector};

use super::quicklook::{Apparence, icône_de};
use super::{Fade, color};
use crate::filechooser::bus::{Answer, Event, Responder};
use crate::filechooser::{self as fc, Choice, Entry, Method, NameError, Request};
use crate::ui::tokens::Shown as _;

const WIDTH: f32 = 860.0;
const HEIGHT: f32 = 560.0;
/// Marge de l'aperçu autour de la carte, pour son ombre et son entrée (en
/// fenêtre, l'ombre est celle de Hyprland).
const SHADOW: f32 = 24.0;
const SIDE_W: f32 = 190.0;
/// Hauteur d'une ligne de la liste (le défilement suit la ligne choisie).
pub const ROW_H: f32 = 30.0;
pub const INPUT_ID: &str = "hyprdesk-filechooser-input";
const LIST_ID: &str = "hyprdesk-filechooser-list";
const DOUBLE_CLICK: Duration = Duration::from_millis(450);
/// Attente d'un index des fichiers qui se charge (déchargé après
/// inactivité, rechargé en quelques secondes) avant de dire la recherche
/// impossible.
const ATTENTE_INDEX: Duration = Duration::from_secs(30);
/// Panneau d'aperçu (MLG-415) : sa largeur.
const PANEL_W: f32 = 280.0;
/// Fenêtre du dialogue plus étroite : le panneau se replie seul, la liste
/// garde ses colonnes (nom, taille, date).
pub const PANEL_MIN_WINDOW: f32 = 1020.0;
/// Largeur de la fenêtre à l'ouverture, panneau déplié.
const WIDTH_PANEL: f32 = WIDTH + PANEL_W + 12.0;
// Ouvert déplié, la fenêtre le permet (vérifié à la compilation).
const _: () = assert!(WIDTH_PANEL >= PANEL_MIN_WINDOW);
/// Lignes d'un texte montrées au panneau (la suite au Coup d'œil).
const PANEL_TEXT_LINES: usize = 40;

/// Ce que la liste montre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Dir(PathBuf),
    /// Les fichiers récents (`recently-used.xbel`), du plus récent au plus ancien.
    Recent,
    /// Les résultats de l'index des fichiers pour ces mots (Ctrl + F).
    Search(String),
}

/// Une entrée de la barre latérale.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub label: String,
    pub icon: &'static str,
    pub at: Location,
}

/// Un dossier lu, hors du fil de l'interface.
#[derive(Debug, Clone)]
pub struct Listing {
    pub at: Location,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
}

/// La carte ouverte.
pub struct FileChooser {
    pub win: Id,
    /// Le champ a pris le focus à la première entrée du clavier dans la
    /// fenêtre (MLG-434) ; ensuite iced le garde d'une prise à l'autre.
    pub field_ready: bool,
    /// Numéro de la demande chez le service (`Event::Close`).
    pub id: u64,
    pub req: Request,
    reply: Responder,
    pub places: Vec<Place>,
    pub at: Location,
    pub entries: Vec<Entry>,
    /// Dossier illisible : ce que la liste dit à la place.
    pub error: Option<String>,
    pub loading: bool,
    pub hidden: bool,
    /// Filtres du menu : ceux de l'application, puis « Tous les fichiers »
    /// et les types offerts par hyprdesk (`fc::offered_filters`, MLG-414).
    pub filters: Vec<fc::Filter>,
    /// Filtre en place : indice dans `filters`.
    pub filter: Option<usize>,
    pub choices: Vec<Choice>,
    /// Nom à enregistrer, ou chemin saisi à l'ouverture.
    pub field: String,
    /// Nom proposé par l'application (gardé quand on change de dossier).
    pub proposed: String,
    /// Ligne choisie au clavier : indice dans [`FileChooser::shown`].
    pub cursor: Option<usize>,
    /// Lignes retenues (choix multiple, Ctrl + clic).
    pub picked: BTreeSet<PathBuf>,
    /// Fichiers qui existent déjà : la carte demande avant d'écraser.
    pub confirm: Option<Vec<PathBuf>>,
    /// Ce qui empêche de valider (nom vide, introuvable…).
    pub notice: Option<String>,
    pub opening: Fade,
    /// Défilement de la liste et hauteur visible.
    pub offset: f32,
    pub view_h: f32,
    last_click: Option<(usize, Instant)>,
    /// Vignettes des images de la liste, lues hors du fil de l'interface.
    pub thumbs: HashMap<PathBuf, iced::widget::image::Handle>,
    /// Recherche en cours : l'emplacement d'avant, où Échap revient.
    pub before: Option<Location>,
    /// Panneau d'aperçu de la ligne choisie (MLG-415).
    pub panel: Panel,
    /// Ordre de la liste, choisi à l'en-tête des colonnes (retenu,
    /// `sort_state_path`).
    pub sort: fc::Sort,
    /// Récents et recherche gardent leur ordre (récence, pertinence) tant
    /// qu'on n'a pas cliqué un en-tête ici.
    pub resorted: bool,
}

/// Le panneau d'aperçu (MLG-415) : la vue compacte du Coup d'œil sur la
/// ligne choisie. Ses rendus sont ceux du Coup d'œil (`quicklook::load_tant_que`,
/// même cache), lus hors du fil de l'interface, numérotés (`ql::Rendus` :
/// indicateur passé le seuil, périmés ignorés, fiche après le délai) ; une
/// image animée y reste sur sa première image, une vidéo sur sa vignette,
/// rien n'y joue.
pub struct Panel {
    /// Déplié par l'utilisateur (état retenu, `panel_state_path`) ; la
    /// fenêtre trop étroite le replie sans changer ce choix.
    pub wanted: bool,
    /// Le chemin dont l'aperçu est demandé (la ligne choisie).
    pub asked: Option<PathBuf>,
    /// L'aperçu lu ; celui d'avant reste, estompé, jusqu'au suivant.
    pub content: Option<super::quicklook::Content>,
    pub rendus: crate::quicklook::Rendus,
    /// Dépli : fondu (court en mouvement réduit).
    pub fade: Fade,
    /// Un dossier choisi : son occupation (MLG-417), du cache puis du
    /// calcul, en vue compacte.
    pub occupation: Option<super::dirstats::Occupation>,
}

/// Le dialogue fermé, quelle que soit la façon : ses rendus et le calcul
/// d'occupation en cours sont abandonnés (outil tué, rien de gardé).
impl Drop for Panel {
    fn drop(&mut self) {
        panel_next_gen();
    }
}

/// Génération des rendus du panneau, à part de celle du Coup d'œil : l'un
/// n'abandonne pas les conversions de l'autre. Chaque demande l'avance ; un
/// outil lancé pour une autre génération est tué.
static PANEL_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn panel_next_gen() -> u64 {
    PANEL_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

/// Le panneau se montre-t-il ? Voulu, et la fenêtre assez large (largeur
/// encore inconnue : celle de l'ouverture, qui le permet).
pub fn panel_shown(wanted: bool, window_w: Option<f32>) -> bool {
    wanted && window_w.is_none_or(|w| w >= PANEL_MIN_WINDOW)
}

/// Où l'état du panneau est retenu : `$XDG_STATE_HOME/hyprdesk/file-dialog-preview`.
pub fn panel_state_path() -> PathBuf {
    crate::layout::state_dir().join("file-dialog-preview")
}

/// L'état retenu, lu : déplié sauf « hidden » (une fonction livrée se voit
/// sans réglage).
pub fn panel_wanted_of(s: &str) -> bool {
    s.trim() != "hidden"
}

/// Ce qui s'écrit pour un état.
pub fn panel_state_text(wanted: bool) -> &'static str {
    if wanted { "shown\n" } else { "hidden\n" }
}

/// Où l'ordre de la liste est retenu : `$XDG_STATE_HOME/hyprdesk/file-dialog-sort`.
pub fn sort_state_path() -> PathBuf {
    crate::layout::state_dir().join("file-dialog-sort")
}

fn sort_load() -> fc::Sort {
    fc::Sort::of_text(&std::fs::read_to_string(sort_state_path()).unwrap_or_default())
}

fn sort_save(s: fc::Sort) {
    let p = sort_state_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&p, s.text()) {
        tracing::warn!("dialogue de fichiers : ordre de la liste non retenu : {e}");
    }
}

fn panel_load() -> bool {
    panel_wanted_of(&std::fs::read_to_string(panel_state_path()).unwrap_or_default())
}

fn panel_save(wanted: bool) {
    let p = panel_state_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&p, panel_state_text(wanted)) {
        tracing::warn!("dialogue de fichiers : état du panneau non retenu : {e}");
    }
}

/// Les lignes de la fiche du panneau : (libellé, valeur), dans l'ordre.
pub fn panel_facts(c: &super::quicklook::Content) -> Vec<(&'static str, String)> {
    use super::quicklook::Body;
    let mut out: Vec<(&'static str, String)> = Vec::new();
    match (&c.body, &c.mime) {
        (Body::Dir(_), _) => out.push(("Type", crate::i18n::tr("Dossier").to_string())),
        (_, Some(m)) => out.push(("Type", m.clone())),
        _ => {}
    }
    if let Body::Dir(st) = &c.body {
        out.push(("Contenu", super::quicklook::dir_line(st)));
    }
    if let Some(s) = c.size {
        out.push(("Taille", short_size(s)));
    }
    if let Some(m) = &c.media {
        if let Some(d) = m.duration {
            out.push(("Durée", crate::quicklook::format_duration(d)));
        }
        if let Some((w, h)) = m.size {
            out.push(("Dimensions", format!("{w} × {h}")));
        }
    }
    if let Some(d) = &c.modified {
        out.push(("Modifié", d.clone()));
    }
    if !c.location.is_empty() {
        out.push(("Emplacement", c.location.clone()));
    }
    out
}

#[derive(Debug, Clone)]
pub enum FcMsg {
    /// Demande du service.
    Bus(Event),
    Listed(Box<Listing>),
    Go(Location),
    /// Dossier parent.
    Up,
    Click(usize),
    Field(String),
    /// Entrée.
    Accept,
    /// Le bouton de validation (en choix de dossier, il choisit le dossier
    /// au lieu d'y entrer).
    AcceptButton,
    Cancel,
    Filter(FilterItem),
    Choice(usize, String),
    Hidden(bool),
    /// Clic sur l'en-tête d'une colonne : trier par elle, ou inverser le sens.
    SortBy(fc::SortKey),
    /// Écraser (vrai) ou revenir (faux).
    Confirm(bool),
    Scrolled(f32, f32),
    /// Vignettes lues pour cet emplacement.
    Thumbs(Location, Vec<(PathBuf, iced::widget::image::Handle)>),
    /// Espace : la ligne au Coup d'œil.
    QuickLook,
    /// Ctrl + F : chercher dans l'index, ou revenir.
    Search,
    /// Bouton « Aperçu » ou Ctrl + Maj + P : le panneau d'aperçu se replie
    /// ou se déplie (MLG-415).
    TogglePanel,
    /// L'aperçu du rendu numéroté du panneau est lu.
    PanelLoaded(u64, Box<super::quicklook::Content>),
    /// Horloge du panneau : indicateur, délai, fondu.
    PanelTick,
    /// L'occupation du dossier choisi, du calcul numéroté (MLG-417) ;
    /// `None` : dossier illisible.
    PanelOccupation(u64, Option<std::sync::Arc<crate::dirstats::Stats>>),
    /// « Rafraîchir » l'occupation du dossier choisi.
    PanelRafraîchir,
    /// Rien à faire (une tâche sans suite).
    Rien,
}

/// Un filtre du menu (son indice et son nom).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterItem(pub usize, pub String);

impl std::fmt::Display for FilterItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Une option d'une liste de `choices` (identifiant, texte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptItem(pub String, pub String);

impl std::fmt::Display for OptItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn home() -> PathBuf {
    super::quicklook::shown_home().unwrap_or_else(|| "/".into())
}

/// Les emplacements de la barre latérale : dossier personnel, Récents, les
/// signets GTK (partagés avec le gestionnaire de fichiers) qui sont des
/// dossiers locaux, les volumes montés, l'ordinateur. `is_dir` dit si un
/// signet existe encore.
pub fn places(
    home: &Path,
    bookmarks: &str,
    mountinfo: &str,
    user: &str,
    is_dir: impl Fn(&Path) -> bool,
) -> Vec<Place> {
    let mut out = vec![
        Place {
            label: crate::i18n::tr("Dossier personnel").to_string(),
            icon: "user-home",
            at: Location::Dir(home.to_path_buf()),
        },
        Place {
            label: crate::i18n::tr("Récents").to_string(),
            icon: "document-open-recent",
            at: Location::Recent,
        },
    ];
    for b in crate::filedialog::gtk_bookmarks(bookmarks) {
        let Some(p) = fc::path_of_uri(&b.uri) else {
            continue;
        };
        if p == home || !is_dir(&p) || out.iter().any(|x| x.at == Location::Dir(p.clone())) {
            continue;
        }
        let label = b.name.clone().unwrap_or_else(|| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string())
        });
        out.push(Place {
            label,
            icon: "folder",
            at: Location::Dir(p),
        });
    }
    for m in fc::mounts(mountinfo, user) {
        out.push(Place {
            label: m.name,
            icon: "drive-removable-media",
            at: Location::Dir(m.path),
        });
    }
    out.push(Place {
        label: crate::i18n::tr("Ordinateur").to_string(),
        icon: "drive-harddisk",
        at: Location::Dir(PathBuf::from("/")),
    });
    out
}

/// Icône d'une ligne, d'après ce qui est déjà lu (aucun accès au disque).
pub fn entry_icon(e: &Entry, home: &Path) -> &'static str {
    if e.dir {
        return if e.path == home {
            "user-home"
        } else {
            "folder"
        };
    }
    match e.mime.as_deref() {
        Some(m) if m.starts_with("image/") => "image-x-generic",
        Some(m) if m.starts_with("audio/") => "audio-x-generic",
        Some(m) if m.starts_with("video/") => "video-x-generic",
        Some("application/pdf") => "application-pdf",
        _ => "text-x-generic",
    }
}

/// Taille courte d'une ligne : « 1,4 Mo », sans le compte des octets.
pub fn short_size(n: u64) -> String {
    let full = super::context::human_size(n);
    match full.split_once(" (") {
        Some((short, _)) => short.to_string(),
        None => full,
    }
}

/// Défilement qui garde visible la ligne `top..top + h` dans une vue de
/// hauteur `view` défilée de `offset`.
pub fn follow(offset: f32, view: f32, top: f32, h: f32) -> f32 {
    if view <= 0.0 {
        return offset;
    }
    if top < offset {
        top
    } else if top + h > offset + view {
        (top + h - view).max(0.0)
    } else {
        offset
    }
}

/// Ce que montre un emplacement, lu sur le disque.
pub fn list(at: &Location) -> Listing {
    let mime = |p: &Path| crate::launch::mime_type(p);
    match at {
        Location::Dir(d) => match fc::read_dir(d, mime) {
            Ok(entries) => Listing {
                at: at.clone(),
                entries,
                error: None,
            },
            Err(e) => Listing {
                at: at.clone(),
                entries: Vec::new(),
                error: Some(crate::tr!("Dossier illisible : {e}", e = e)),
            },
        },
        // Les résultats de l'index arrivent par `search_index`.
        Location::Search(_) => Listing {
            at: at.clone(),
            entries: Vec::new(),
            error: None,
        },
        Location::Recent => {
            let roots = crate::filedialog::Roots::from_env();
            let xbel =
                std::fs::read_to_string(roots.data.join("recently-used.xbel")).unwrap_or_default();
            let entries = fc::recent_files(&xbel)
                .into_iter()
                .filter_map(|path| {
                    let meta = std::fs::metadata(&path).ok()?;
                    let dir = meta.is_dir();
                    Some(Entry {
                        name: path.file_name()?.to_string_lossy().into_owned(),
                        mime: if dir { None } else { mime(&path) },
                        dir,
                        size: meta.len(),
                        modified: meta.modified().ok(),
                        path,
                    })
                })
                .collect();
            Listing {
                at: at.clone(),
                entries,
                error: None,
            }
        }
    }
}

/// Images dont la liste montre une vignette : celles que hyprdesk sait lire,
/// pas trop lourdes, [`THUMBS_MAX`] au plus, dans l'ordre de la liste.
pub fn thumb_candidates(entries: &[&Entry]) -> Vec<PathBuf> {
    entries
        .iter()
        .filter(|e| !e.dir && e.size <= THUMB_MAX_BYTES)
        .filter(|e| {
            matches!(
                e.mime.as_deref(),
                Some("image/png" | "image/jpeg" | "image/webp" | "image/gif" | "image/bmp")
            )
        })
        .take(THUMBS_MAX)
        .map(|e| e.path.clone())
        .collect()
}

/// Images d'une liste lues au plus.
pub const THUMBS_MAX: usize = 240;
/// Poids au-delà duquel une image n'a pas de vignette.
const THUMB_MAX_BYTES: u64 = 40 * 1024 * 1024;
/// Côté d'une vignette.
const THUMB: u32 = 36;

/// La vignette d'une image (réduite, pixels bornés) ; `None` si illisible.
fn thumb(path: &Path) -> Option<iced::widget::image::Handle> {
    let (w, h) = ::image::image_dimensions(path).ok()?;
    if u64::from(w) * u64::from(h) > 80_000_000 {
        return None;
    }
    let img = ::image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?
        .thumbnail(THUMB, THUMB)
        .to_rgba8();
    Some(iced::widget::image::Handle::from_rgba(
        img.width(),
        img.height(),
        img.into_raw(),
    ))
}

/// Les entrées de la liste d'après les résultats de l'index : classées par
/// la recherche floue commune (comme `:f`), sans accès au disque.
pub fn entries_of_hits(q: &str, hits: &[crate::fileindex::index::Hit]) -> Vec<Entry> {
    let names: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
    let order = if q.trim().is_empty() {
        (0..hits.len()).collect()
    } else {
        crate::search::rank(q.trim(), &names, hits.len())
    };
    order
        .into_iter()
        .filter_map(|i| hits.get(i))
        .map(|h| {
            let path = PathBuf::from(&h.path);
            let dir = h.kind == crate::fileindex::index::KIND_DIR;
            Entry {
                name: h.name.clone(),
                mime: if dir {
                    None
                } else {
                    crate::launch::mime_type(&path)
                },
                dir,
                size: h.size,
                modified: (h.mtime > 0)
                    .then(|| std::time::UNIX_EPOCH + Duration::from_secs(h.mtime.unsigned_abs())),
                path,
            }
        })
        .collect()
}

impl FileChooser {
    /// La carte d'une demande, sur son dossier de départ (rien n'est lu ici).
    pub fn new(win: Id, id: u64, req: Request, reply: Responder, places: Vec<Place>) -> Self {
        let home = home();
        let start = req.start_folder(&home);
        let proposed = if req.method == Method::Save {
            req.start_name()
        } else {
            String::new()
        };
        let filters = fc::offered_filters(&req.filters, req.directory, |s| {
            crate::i18n::tr(s).to_string()
        });
        let filter = req.current_filter.or((!filters.is_empty()).then_some(0));
        let now = Instant::now();
        FileChooser {
            win,
            id,
            field_ready: false,
            choices: req.choices.clone(),
            req,
            reply,
            places,
            at: Location::Dir(start),
            entries: Vec::new(),
            error: None,
            loading: true,
            hidden: false,
            filters,
            filter,
            field: proposed.clone(),
            proposed,
            cursor: None,
            picked: BTreeSet::new(),
            confirm: None,
            notice: None,
            opening: Fade {
                from: 0.0,
                to: 1.0,
                start: now,
                dur: crate::ui::tokens::duration(180),
            },
            offset: 0.0,
            view_h: 0.0,
            last_click: None,
            thumbs: HashMap::new(),
            before: None,
            panel: Panel {
                wanted: panel_load(),
                asked: None,
                content: None,
                rendus: Default::default(),
                fade: Fade {
                    from: 1.0,
                    to: 1.0,
                    start: now,
                    dur: Duration::ZERO,
                },
                occupation: None,
            },
            sort: sort_load(),
            resorted: false,
        }
    }

    /// Le chemin que le panneau d'aperçu montre : la ligne choisie.
    pub fn panel_target(&self) -> Option<PathBuf> {
        self.cursor
            .and_then(|i| self.shown().get(i).map(|e| e.path.clone()))
    }

    /// Largeur de la carte encadrée (aperçu) et de la fenêtre à l'ouverture.
    fn card_width(&self) -> f32 {
        if self.panel.wanted {
            WIDTH_PANEL
        } else {
            WIDTH
        }
    }

    /// Le dossier où l'on est (Récents : le dossier personnel).
    pub fn folder(&self) -> PathBuf {
        match &self.at {
            Location::Dir(d) => d.clone(),
            Location::Recent | Location::Search(_) => match &self.before {
                Some(Location::Dir(d)) => d.clone(),
                _ => home(),
            },
        }
    }

    /// L'ordre choisi s'applique-t-il ici ? Toujours dans un dossier ;
    /// Récents et recherche, après un clic sur un en-tête.
    pub fn sort_applies(&self) -> bool {
        matches!(self.at, Location::Dir(_)) || self.resorted
    }

    /// Les lignes montrées : filtre, cachés, dossiers seuls en choix de
    /// dossier, dans l'ordre choisi à l'en-tête ; Récents gardent sinon leur
    /// ordre (le plus récent d'abord), la recherche celui de l'index.
    pub fn shown(&self) -> Vec<&Entry> {
        let mut v = self.shown_unsorted();
        // `visible` range déjà par nom : pas de second tri pour rien.
        let by_name = matches!(self.at, Location::Dir(_)) && self.sort == fc::Sort::default();
        if self.sort_applies() && !by_name {
            fc::sort_entries(&mut v, self.sort);
        }
        v
    }

    fn shown_unsorted(&self) -> Vec<&Entry> {
        let filter = self.filter.and_then(|i| self.filters.get(i));
        match self.at {
            Location::Dir(_) => fc::visible(&self.entries, filter, self.hidden, self.req.directory),
            Location::Recent | Location::Search(_) => self
                .entries
                .iter()
                .filter(|e| self.hidden || !e.hidden())
                .filter(|e| {
                    if self.req.directory {
                        e.dir
                    } else {
                        e.dir || filter.is_none_or(|f| f.accepts(&e.name, e.mime.as_deref()))
                    }
                })
                .collect(),
        }
    }

    fn reset_cursor(&mut self) {
        self.cursor = None;
        // En enregistrement, la ligne du fichier proposé est choisie.
        if self.req.method == Method::Save && !self.field.is_empty() {
            let f = self.field.clone();
            self.cursor = self.shown().iter().position(|e| e.name == f);
        }
    }

    /// Ce que valide la carte à l'ouverture : les lignes retenues, sinon
    /// celle du curseur.
    fn selection(&self) -> Vec<Entry> {
        let shown = self.shown();
        if self.req.multiple && !self.picked.is_empty() {
            return shown
                .into_iter()
                .filter(|e| self.picked.contains(&e.path))
                .cloned()
                .collect();
        }
        self.cursor
            .and_then(|i| shown.get(i).copied().cloned())
            .into_iter()
            .collect()
    }

    fn chosen_filter(&self) -> Option<fc::Filter> {
        self.filter.and_then(|i| self.filters.get(i).cloned())
    }

    fn accept_label(&self) -> String {
        if let Some(l) = &self.req.accept_label {
            return l.clone();
        }
        match self.req.method {
            Method::Open if self.req.directory => crate::i18n::tr("Choisir").to_string(),
            Method::Open => crate::i18n::tr("Ouvrir").to_string(),
            Method::Save | Method::SaveMany => crate::i18n::tr("Enregistrer").to_string(),
        }
    }
}

/// Espace montre-t-il la ligne choisie au Coup d'œil (MLG-434) ? Oui quel
/// que soit le focus (champ ou liste après un clic), sauf pendant une
/// saisie : un nom à enregistrer, une recherche, ou un nom tapé à
/// l'ouverture (champ non vide). `SaveFiles` n'a pas de champ. Rien à
/// montrer : non.
pub fn space_shows_quicklook(method: Method, field: &str, searching: bool, rows: usize) -> bool {
    rows > 0
        && !searching
        && match method {
            Method::Open => field.is_empty(),
            Method::Save => false,
            Method::SaveMany => true,
        }
}

/// Titre de la fenêtre du dialogue (MLG-434) : celui de la demande, sinon
/// son action. Il sert aussi à retrouver la fenêtre pour la centrer.
pub fn window_title(req: &Request) -> String {
    let t = req.title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    match req.method {
        Method::Open if req.directory => crate::i18n::tr("Choisir").to_string(),
        Method::Open => crate::i18n::tr("Ouvrir").to_string(),
        Method::Save | Method::SaveMany => crate::i18n::tr("Enregistrer").to_string(),
    }
}

/// Texte d'un nom refusé.
fn name_error(e: NameError) -> String {
    match e {
        NameError::Empty => crate::i18n::tr("Donnez un nom au fichier.").to_string(),
        NameError::Reserved => crate::i18n::tr("Ce nom est réservé.").to_string(),
        NameError::NoFolder => crate::i18n::tr("Ce dossier n'existe pas.").to_string(),
    }
}

/// Ce que fait une validation.
enum Act {
    Go(PathBuf),
    Answer(Vec<PathBuf>),
    Confirm(Vec<PathBuf>),
    Notice(String),
    Nothing,
}

impl FileChooser {
    /// Ce que veut dire Entrée (ou le bouton, `button`) dans l'état présent.
    fn decide(&self, button: bool) -> Act {
        let home = home();
        let folder = self.folder();
        let typed = self.field.trim();
        match self.req.method {
            Method::Open => {
                if !typed.is_empty() && !matches!(self.at, Location::Search(_)) {
                    let p = fc::resolve_typed(typed, &folder, &home);
                    if p.is_dir() {
                        return if self.req.directory && button {
                            Act::Answer(vec![p])
                        } else {
                            Act::Go(p)
                        };
                    }
                    if p.exists() && !self.req.directory {
                        return Act::Answer(vec![p]);
                    }
                    // La frappe a choisi une ligne : elle compte.
                    let low = typed.to_lowercase();
                    let hit = self
                        .cursor
                        .and_then(|i| self.shown().get(i).copied().cloned())
                        .filter(|e| e.name.to_lowercase().starts_with(&low));
                    return match hit {
                        Some(e) => self.open_entries(vec![e], button),
                        None => Act::Notice(crate::tr!("Introuvable : {n}", n = typed)),
                    };
                }
                let sel = self.selection();
                if sel.is_empty() {
                    return if self.req.directory {
                        Act::Answer(vec![folder])
                    } else {
                        Act::Nothing
                    };
                }
                self.open_entries(sel, button)
            }
            Method::Save => {
                // Un dossier choisi dans la liste, le nom laissé tel quel : on y entre.
                if let Some(e) = self
                    .cursor
                    .and_then(|i| self.shown().get(i).copied().cloned())
                    && e.dir
                    && !button
                    && (typed.is_empty() || typed == self.proposed)
                    && e.name != typed
                {
                    return Act::Go(e.path);
                }
                match fc::save_target(&folder, &self.field, &home) {
                    Ok(t) if t.is_dir() => Act::Go(t),
                    Ok(t) if t.exists() => Act::Confirm(vec![t]),
                    Ok(t) => Act::Answer(vec![t]),
                    Err(e) => Act::Notice(name_error(e)),
                }
            }
            Method::SaveMany => {
                let sel = self.selection();
                let into = match sel.as_slice() {
                    [e] if e.dir && !button => return Act::Go(e.path.clone()),
                    [e] if e.dir => e.path.clone(),
                    _ => folder,
                };
                let (targets, taken) = fc::save_many(&into, &self.req.files, |p| p.exists());
                if taken.is_empty() {
                    Act::Answer(targets)
                } else {
                    Act::Confirm(targets)
                }
            }
        }
    }

    /// Valider des lignes à l'ouverture : un dossier seul s'ouvre (sauf au
    /// bouton d'un choix de dossier), sinon les fichiers (ou dossiers) partent.
    fn open_entries(&self, sel: Vec<Entry>, button: bool) -> Act {
        if let [e] = sel.as_slice()
            && e.dir
            && !(self.req.directory && button)
        {
            return Act::Go(e.path.clone());
        }
        let paths: Vec<PathBuf> = sel
            .into_iter()
            .filter(|e| e.dir == self.req.directory)
            .map(|e| e.path)
            .collect();
        if paths.is_empty() {
            Act::Nothing
        } else {
            Act::Answer(paths)
        }
    }
}

/// Une demande en attente derrière la carte ouverte (MLG-424) : dite
/// ouverte au service, elle reste à hyprdesk et s'ouvre à la fermeture de la
/// carte.
pub struct Pending {
    pub id: u64,
    pub req: Box<Request>,
    reply: Responder,
}

/// Icônes nommées que la carte montre, résolues par l'hôte à l'ouverture.
const ICÔNES: &[&str] = &[
    "user-home",
    "document-open-recent",
    "folder",
    "drive-removable-media",
    "drive-harddisk",
    "image-x-generic",
    "audio-x-generic",
    "video-x-generic",
    "application-pdf",
    "text-x-generic",
];

/// Ce que la carte demande à son hôte (le socle du portail, le démon pour
/// ses aperçus) : ce qu'elle ne fait pas elle-même.
#[derive(Debug)]
pub enum Sortie {
    /// Ouvrir la fenêtre de la carte (vraie fenêtre de dialogue, MLG-434).
    Ouvrir {
        settings: iced_layershell::actions::IcedXdgWindowSettings,
        id: Id,
    },
    /// Le Coup d'œil sur ces lignes, centré sur le dialogue : ouvert, ou
    /// repris s'il l'est déjà (il suit la ligne choisie).
    CoupDOeil {
        paths: Vec<PathBuf>,
        at: usize,
        ancre: crate::portal_fenetre::Ancre,
    },
    /// Refermer le Coup d'œil (Espace de nouveau, autre carte).
    FermerCoupDOeil,
    /// Résoudre ces icônes nommées (thème d'icônes de l'hôte).
    Icônes(Vec<&'static str>),
}

/// Ce que l'hôte dit à la carte pour décider, à chaque message.
#[derive(Debug, Clone, Default)]
pub struct Contexte {
    pub icon_theme: Option<String>,
    /// Réglage de l'index des fichiers (Ctrl + F le démarre s'il manque).
    pub index: crate::fileindex::IndexConfig,
    pub mods: iced::keyboard::Modifiers,
    /// Largeur de la fenêtre de la carte, si Hyprland l'a dite.
    pub largeur: Option<f32>,
    /// Un Coup d'œil est ouvert (Espace le referme, les flèches le font
    /// suivre).
    pub coup_d_oeil: bool,
}

/// Le dialogue de fichiers en composant iced (MLG-462) : la carte ouverte,
/// les demandes en attente derrière elle (une carte à la fois, MLG-424),
/// ses messages, ses touches et sa vue. L'hôte lui passe les demandes du
/// service (`FcMsg::Bus`), son contexte, et fait ce qu'elle lui rend
/// ([`Dialogue::sorties`]).
#[derive(Default)]
pub struct Dialogue {
    pub carte: Option<FileChooser>,
    pub file: std::collections::VecDeque<Pending>,
    ctx: Contexte,
    sorties: Vec<Sortie>,
}

impl Dialogue {
    /// Un message de la carte (ou du service), dans ce contexte.
    pub fn update(&mut self, m: FcMsg, ctx: Contexte) -> Task<FcMsg> {
        self.ctx = ctx;
        self.filechooser_update(m)
    }

    /// Une touche dans la fenêtre de la carte.
    pub fn touche(&mut self, key: &iced::keyboard::Key, ctx: Contexte) -> Task<FcMsg> {
        self.ctx = ctx;
        self.filechooser_key(key)
    }

    /// Le contexte a changé sans message (fenêtre redimensionnée) : le
    /// panneau d'aperçu suit.
    pub fn suivre(&mut self, ctx: Contexte) -> Task<FcMsg> {
        self.ctx = ctx;
        self.filechooser_panel_follow()
    }

    /// La fenêtre `id` s'est fermée : si c'est la carte, annulé, et la
    /// suivante s'ouvre (`None` : une autre fenêtre).
    pub fn fermée(&mut self, id: Id, ctx: Contexte) -> Option<Task<FcMsg>> {
        self.ctx = ctx;
        self.filechooser_closed(id)
    }

    /// Ce que l'hôte doit faire, depuis le dernier appel.
    pub fn sorties(&mut self) -> Vec<Sortie> {
        std::mem::take(&mut self.sorties)
    }

    /// Le titre de la fenêtre de la carte, si `id` est la sienne.
    pub fn titre(&self, id: Id) -> Option<String> {
        self.carte
            .as_ref()
            .filter(|f| f.win == id)
            .map(|f| window_title(&f.req))
    }

    /// La fenêtre de la carte ouverte.
    pub fn fenêtre(&self) -> Option<Id> {
        self.carte.as_ref().map(|f| f.win)
    }

    /// Le panneau d'aperçu anime-t-il (horloge `FcMsg::PanelTick`) ?
    pub fn animé(&self, largeur: Option<f32>) -> bool {
        self.carte.as_ref().is_some_and(|f| {
            panel_shown(f.panel.wanted, largeur)
                && (f.panel.rendus.en_cours.is_some()
                    || f.panel
                        .occupation
                        .as_ref()
                        .is_some_and(|o| o.calcul.en_cours.is_some())
                    || !f.panel.fade.done(Instant::now()))
        })
    }

    fn sortir(&mut self, s: Sortie) -> Task<FcMsg> {
        self.sorties.push(s);
        Task::none()
    }
}

impl Dialogue {
    /// Une demande du service : la carte s'ouvre. Une seule carte à la fois
    /// (MLG-424) : une demande de la même application remplace la sienne
    /// (l'ancienne finit « autre »), celle d'une autre passe à la suite. Le
    /// repli sur gtk ne vaut que sans interface.
    fn filechooser_bus(&mut self, ev: Event) -> Task<FcMsg> {
        match ev {
            Event::Ask { id, req, reply } => {
                // Dite ouverte tout de suite : le service ne la relaie pas.
                reply.shown();
                if let Some(open) = self.carte.as_ref() {
                    if open.req.same_caller(&req) {
                        tracing::info!(
                            "dialogue de fichiers : demande {id} ({}) remplace la {}",
                            req.app_id,
                            open.id
                        );
                        let Some(old) = self.carte.take() else {
                            return Task::none();
                        };
                        // Lâchée sans réponse : « autre » pour l'application.
                        let close = iced::window::close(old.win);
                        drop(old);
                        return Task::batch([close, self.filechooser_open(id, req, reply)]);
                    }
                    let pending = Pending { id, req, reply };
                    match self
                        .file
                        .iter()
                        .position(|p| p.req.same_caller(&pending.req))
                    {
                        Some(i) => self.file[i] = pending,
                        None => self.file.push_back(pending),
                    }
                    tracing::info!(
                        "dialogue de fichiers : demande {id} à la suite ({} en attente)",
                        self.file.len()
                    );
                    return Task::none();
                }
                self.filechooser_open(id, req, reply)
            }
            Event::Close { id } => {
                // En attente : retirée sans réponse (le service a répondu).
                self.file.retain(|p| p.id != id);
                match self.carte.take() {
                    // L'application renonce : la carte se ferme sans réponse
                    // (le service a déjà répondu « autre ») ; la suivante
                    // s'ouvre.
                    Some(f) if f.id == id => {
                        Task::batch([iced::window::close(f.win), self.filechooser_next()])
                    }
                    other => {
                        self.carte = other;
                        Task::none()
                    }
                }
            }
        }
    }

    /// La carte suivante, s'il y a une demande en attente.
    fn filechooser_next(&mut self) -> Task<FcMsg> {
        if self.carte.is_some() {
            return Task::none();
        }
        match self.file.pop_front() {
            Some(p) => self.filechooser_open(p.id, p.req, p.reply),
            None => Task::none(),
        }
    }

    /// Ouvre la carte d'une demande.
    fn filechooser_open(&mut self, id: u64, req: Box<Request>, reply: Responder) -> Task<FcMsg> {
        let home = home();
        let roots = crate::filedialog::Roots::from_env();
        let places = places(
            &home,
            &std::fs::read_to_string(roots.gtk_bookmarks()).unwrap_or_default(),
            &std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(),
            &std::env::var("USER").unwrap_or_default(),
            Path::is_dir,
        );
        let win = Id::unique();
        // Une vraie fenêtre de dialogue (MLG-434) : rattachée à la fenêtre de
        // l'application (`parent_window`), modale pour elle seule si elle le
        // demande ; flottante, centrée sur l'application par la règle et
        // `portal_fenetre::centrer`, déplaçable par Hyprland.
        let parent = crate::portal_fenetre::Parent::parse(&req.parent_window);
        let titre = window_title(&req);
        // Panneau d'aperçu déplié (MLG-415) : la fenêtre s'ouvre plus large,
        // la liste garde sa place.
        let w = if panel_load() { WIDTH_PANEL } else { WIDTH };
        let taille = (w as u32, HEIGHT as u32);
        let mut settings = crate::portal_fenetre::réglages(&titre, taille, &parent);
        settings.modal &= req.modal;
        let qui = crate::portal_fenetre::Demandeur {
            parent,
            app_id: req.app_id.clone(),
            pid: None,
        };
        if !cfg!(test) {
            std::thread::spawn(move || {
                crate::portal_fenetre::poser_règle();
                crate::portal_fenetre::centrer(&titre, taille, &qui);
            });
        }
        reply.shown();
        self.carte = Some(FileChooser::new(win, id, *req, reply, places));
        self.sorties.push(Sortie::FermerCoupDOeil);
        self.sorties.push(Sortie::Ouvrir { settings, id: win });
        self.sorties.push(Sortie::Icônes(ICÔNES.to_vec()));
        Task::batch([
            self.filechooser_load(),
            iced::widget::operation::focus(INPUT_ID),
        ])
    }

    fn filechooser_load(&mut self) -> Task<FcMsg> {
        let Some(f) = self.carte.as_mut() else {
            return Task::none();
        };
        f.loading = true;
        let at = f.at.clone();
        Task::perform(
            async move { tokio::task::spawn_blocking(move || list(&at)).await.ok() },
            |l| match l {
                Some(l) => FcMsg::Listed(Box::new(l)),
                None => FcMsg::Rien,
            },
        )
    }

    /// Vignettes des images montrées, lues par paquets hors du fil de
    /// l'interface (les premières lignes d'abord).
    fn filechooser_thumbs(&mut self) -> Task<FcMsg> {
        let Some(f) = self.carte.as_ref() else {
            return Task::none();
        };
        let todo: Vec<PathBuf> = thumb_candidates(&f.shown())
            .into_iter()
            .filter(|p| !f.thumbs.contains_key(p))
            .collect();
        let tasks: Vec<Task<FcMsg>> = todo
            .chunks(16)
            .map(|chunk| {
                let (chunk, at) = (chunk.to_vec(), f.at.clone());
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            chunk
                                .into_iter()
                                .filter_map(|p| thumb(&p).map(|h| (p, h)))
                                .collect::<Vec<_>>()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |v| FcMsg::Thumbs(at.clone(), v),
                )
            })
            .collect();
        Task::batch(tasks)
    }

    /// Interroge l'index des fichiers (démarré s'il manque, comme `:f`) pour
    /// la recherche en cours ; la réponse revient en `Listed`.
    fn filechooser_search(&mut self) -> Task<FcMsg> {
        let reglage = self.ctx.index.clone();
        let Some(f) = self.carte.as_mut() else {
            return Task::none();
        };
        let Location::Search(q) = f.at.clone() else {
            return Task::none();
        };
        if q.trim().is_empty() {
            f.entries.clear();
            f.loading = false;
            f.cursor = None;
            return Task::none();
        }
        f.loading = true;
        let kinds = f
            .req
            .directory
            .then(|| vec![crate::fileindex::index::KIND_DIR]);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    use crate::fileindex::proto;
                    // index en chargement : « Lecture… » le temps qu'il
                    // soit prêt, jamais « Dossier vide » pour une recherche
                    // non faite (MLG-477)
                    let rep = proto::ensure_daemon(&reglage).and_then(|_| {
                        proto::request_prete(
                            &proto::Request::Query {
                                q: q.trim().to_string(),
                                limit: proto::LIMIT_DEFAULT,
                                kinds,
                                cat: None,
                                root: None,
                            },
                            ATTENTE_INDEX,
                        )
                        .map_err(|e| e.to_string())
                    });
                    let (entries, error) = match rep {
                        Ok(proto::Reply::Hits { hits, .. }) => (entries_of_hits(&q, &hits), None),
                        Ok(proto::Reply::Err(m)) | Err(m) => (
                            Vec::new(),
                            Some(crate::tr!("Index des fichiers : {m}", m = m)),
                        ),
                        Ok(_) => (Vec::new(), None),
                    };
                    Listing {
                        at: Location::Search(q),
                        entries,
                        error,
                    }
                })
                .await
                .ok()
            },
            |l| match l {
                Some(l) => FcMsg::Listed(Box::new(l)),
                None => FcMsg::Rien,
            },
        )
    }

    /// Répond et ferme la carte.
    fn filechooser_answer(&mut self, a: Answer) -> Task<FcMsg> {
        match self.carte.take() {
            Some(f) => {
                f.reply.send(a);
                Task::batch([iced::window::close(f.win), self.filechooser_next()])
            }
            None => Task::none(),
        }
    }

    /// La surface de la carte s'est fermée sans réponse : annulé, et la
    /// suivante s'ouvre. `None` : pas la surface de la carte.
    fn filechooser_closed(&mut self, id: Id) -> Option<Task<FcMsg>> {
        if self.carte.as_ref().is_some_and(|f| f.win == id) {
            if let Some(f) = self.carte.take() {
                f.reply.send(Answer::Cancelled);
            }
            return Some(self.filechooser_next());
        }
        None
    }

    fn filechooser_scroll(&mut self) -> Task<FcMsg> {
        use iced::widget::operation::{AbsoluteOffset, scroll_to};
        let Some(f) = self.carte.as_mut() else {
            return Task::none();
        };
        let Some(i) = f.cursor else {
            return Task::none();
        };
        let to = follow(f.offset, f.view_h, i as f32 * ROW_H, ROW_H);
        if (to - f.offset).abs() < 0.5 {
            return Task::none();
        }
        f.offset = to;
        scroll_to(LIST_ID, AbsoluteOffset { x: 0.0, y: to })
    }

    fn filechooser_act(&mut self, act: Act) -> Task<FcMsg> {
        match act {
            Act::Go(p) => self.filechooser_update(FcMsg::Go(Location::Dir(p))),
            Act::Answer(paths) => {
                let Some(f) = self.carte.as_ref() else {
                    return Task::none();
                };
                let a = Answer::Chosen {
                    paths,
                    choices: f.choices.clone(),
                    filter: f.chosen_filter(),
                };
                self.filechooser_answer(a)
            }
            Act::Confirm(paths) => {
                if let Some(f) = self.carte.as_mut() {
                    f.confirm = Some(paths);
                }
                Task::none()
            }
            Act::Notice(n) => {
                if let Some(f) = self.carte.as_mut() {
                    f.notice = Some(n);
                }
                Task::none()
            }
            Act::Nothing => Task::none(),
        }
    }

    /// Un message de la carte ; le panneau d'aperçu suit ensuite la ligne
    /// choisie, quel que soit le geste qui l'a changée (MLG-415).
    fn filechooser_update(&mut self, m: FcMsg) -> Task<FcMsg> {
        let t = self.filechooser_step(m);
        Task::batch([t, self.filechooser_panel_follow()])
    }

    /// Largeur de la fenêtre du dialogue, si Hyprland l'a déjà dite.
    fn filechooser_window_w(&self) -> Option<f32> {
        self.carte.as_ref()?;
        self.ctx.largeur
    }

    /// Le panneau d'aperçu est-il montré (voulu, fenêtre assez large) ?
    fn filechooser_panel_shown(&self) -> bool {
        self.carte
            .as_ref()
            .is_some_and(|f| panel_shown(f.panel.wanted, self.filechooser_window_w()))
    }

    /// Le panneau suit la ligne choisie : un rendu nouveau si elle a changé
    /// (le précédent devient périmé, son outil est tué), rien s'il est replié.
    fn filechooser_panel_follow(&mut self) -> Task<FcMsg> {
        if !self.filechooser_panel_shown() {
            return Task::none();
        }
        let theme = self.ctx.icon_theme.clone();
        let Some(f) = self.carte.as_mut() else {
            return Task::none();
        };
        let target = f.panel_target();
        if target == f.panel.asked {
            return Task::none();
        }
        f.panel.asked = target.clone();
        // L'occupation du dossier d'avant : son calcul est abandonné avec la
        // génération (MLG-417).
        f.panel.occupation = None;
        let g = panel_next_gen();
        let Some(path) = target else {
            f.panel.rendus.en_cours = None;
            return Task::none();
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let n = f
            .panel
            .rendus
            .commence(crate::quicklook::Étape::de(&name), Instant::now());
        let garder = move || PANEL_GEN.load(std::sync::atomic::Ordering::SeqCst) == g;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    // Image du moment seulement : une animation reste sur sa
                    // première image, comme en mouvement réduit.
                    super::quicklook::load_tant_que(&path, theme.as_deref(), true, &garder)
                })
                .await
                .ok()
            },
            move |c| match c {
                Some(c) => FcMsg::PanelLoaded(n, Box::new(c)),
                None => FcMsg::Rien,
            },
        )
    }

    /// Calcule l'occupation du dossier choisi (MLG-417), hors du fil de
    /// l'interface, gardée ensuite en cache ; abandonnée avec la génération
    /// du panneau (autre ligne, repli, fermeture). Rien s'il en court déjà un.
    fn filechooser_occupation(&mut self) -> Task<FcMsg> {
        let Some(o) = self
            .carte
            .as_mut()
            .and_then(|f| f.panel.occupation.as_mut())
        else {
            return Task::none();
        };
        let Some(n) = o.commence(Instant::now()) else {
            return Task::none();
        };
        let g = PANEL_GEN.load(std::sync::atomic::Ordering::SeqCst);
        super::dirstats::calcul(
            o.root.clone(),
            n,
            move || PANEL_GEN.load(std::sync::atomic::Ordering::SeqCst) == g,
            FcMsg::PanelOccupation,
        )
    }

    fn filechooser_step(&mut self, m: FcMsg) -> Task<FcMsg> {
        if let FcMsg::Bus(ev) = m {
            return self.filechooser_bus(ev);
        }
        let Some(f) = self.carte.as_mut() else {
            return Task::none();
        };
        match m {
            FcMsg::Bus(_) | FcMsg::Rien => Task::none(),
            FcMsg::Listed(l) => {
                if l.at == f.at {
                    f.entries = l.entries;
                    f.error = l.error;
                    f.loading = false;
                    f.reset_cursor();
                    // Une recherche : le premier résultat est choisi.
                    if matches!(f.at, Location::Search(_)) && !f.shown().is_empty() {
                        f.cursor = Some(0);
                    }
                    return Task::batch([self.filechooser_scroll(), self.filechooser_thumbs()]);
                }
                Task::none()
            }
            FcMsg::Go(at) => {
                if at == f.at && !f.loading {
                    return Task::none();
                }
                f.at = at;
                f.entries.clear();
                f.error = None;
                f.cursor = None;
                f.picked.clear();
                f.confirm = None;
                f.notice = None;
                f.offset = 0.0;
                f.last_click = None;
                f.thumbs.clear();
                f.resorted = false;
                if !matches!(f.at, Location::Search(_)) {
                    f.before = None;
                }
                // Le chemin saisi a servi ; le nom à enregistrer reste.
                f.field = if f.req.method == Method::Save {
                    let typed = f.field.trim();
                    if typed.contains('/') || typed.starts_with('~') {
                        f.proposed.clone()
                    } else {
                        f.field.clone()
                    }
                } else {
                    String::new()
                };
                use iced::widget::operation::{AbsoluteOffset, scroll_to};
                Task::batch([
                    scroll_to(LIST_ID, AbsoluteOffset { x: 0.0, y: 0.0 }),
                    self.filechooser_load(),
                ])
            }
            FcMsg::Up => match &f.at {
                Location::Dir(d) => match d.parent() {
                    Some(p) => {
                        let p = p.to_path_buf();
                        self.filechooser_update(FcMsg::Go(Location::Dir(p)))
                    }
                    None => Task::none(),
                },
                Location::Recent | Location::Search(_) => Task::none(),
            },
            FcMsg::Click(i) => {
                let now = Instant::now();
                let double = f
                    .last_click
                    .is_some_and(|(j, at)| j == i && now.duration_since(at) < DOUBLE_CLICK);
                let Some(e) = f.shown().get(i).copied().cloned() else {
                    return Task::none();
                };
                f.notice = None;
                f.confirm = None;
                if double {
                    f.last_click = None;
                    f.cursor = Some(i);
                    if f.req.method == Method::Save && !e.dir {
                        f.field = e.name.clone();
                    }
                    if f.req.method == Method::Open {
                        f.field.clear();
                        let act = f.open_entries(vec![e], false);
                        return self.filechooser_act(act);
                    }
                    if e.dir {
                        return self.filechooser_act(Act::Go(e.path));
                    }
                    let act = f.decide(false);
                    return self.filechooser_act(act);
                }
                f.last_click = Some((i, now));
                if f.req.multiple && self.ctx.mods.control() {
                    if !f.picked.remove(&e.path) {
                        f.picked.insert(e.path.clone());
                    }
                } else {
                    f.picked = [e.path.clone()].into();
                }
                f.cursor = Some(i);
                match f.req.method {
                    Method::Save if !e.dir => f.field = e.name,
                    Method::Open => f.field.clear(),
                    _ => {}
                }
                Task::none()
            }
            FcMsg::Field(s) => {
                f.notice = None;
                f.confirm = None;
                // Espace dans un champ vide, à l'ouverture : la touche ouvre
                // le Coup d'œil (`filechooser_key`, qui la reçoit aussi le
                // champ focalisé) ; le champ ne la garde pas.
                if s == " "
                    && space_shows_quicklook(
                        f.req.method,
                        &f.field,
                        matches!(f.at, Location::Search(_)),
                        1,
                    )
                {
                    return Task::none();
                }
                f.field = s;
                if matches!(f.at, Location::Search(_)) {
                    f.at = Location::Search(f.field.clone());
                    f.cursor = None;
                    return self.filechooser_search();
                }
                // À l'ouverture, la frappe choisit la première ligne qui
                // commence ainsi (un chemin saisi, non).
                let t = f.field.trim().to_lowercase();
                if f.req.method == Method::Open
                    && !t.is_empty()
                    && !t.contains('/')
                    && !t.starts_with('~')
                    && let Some(i) = f
                        .shown()
                        .iter()
                        .position(|e| e.name.to_lowercase().starts_with(&t))
                {
                    f.cursor = Some(i);
                    f.picked.clear();
                    return self.filechooser_scroll();
                }
                Task::none()
            }
            FcMsg::Accept | FcMsg::AcceptButton => {
                if let Some(paths) = f.confirm.clone() {
                    return self.filechooser_act(Act::Answer(paths));
                }
                let act = f.decide(matches!(m, FcMsg::AcceptButton));
                self.filechooser_act(act)
            }
            FcMsg::Cancel => self.filechooser_answer(Answer::Cancelled),
            FcMsg::Filter(FilterItem(i, _)) => {
                f.filter = Some(i);
                f.cursor = None;
                f.picked.clear();
                self.filechooser_thumbs()
            }
            FcMsg::Choice(i, v) => {
                if let Some(c) = f.choices.get_mut(i) {
                    c.value = v;
                }
                Task::none()
            }
            FcMsg::Hidden(on) => {
                f.hidden = on;
                f.cursor = None;
                self.filechooser_thumbs()
            }
            FcMsg::SortBy(key) => {
                // La ligne choisie reste choisie, à sa nouvelle place.
                let keep = f
                    .cursor
                    .and_then(|i| f.shown().get(i).map(|e| e.path.clone()));
                f.sort = if f.sort_applies() {
                    f.sort.clicked(key)
                } else {
                    fc::Sort {
                        key,
                        descending: key != fc::SortKey::Name,
                    }
                };
                f.resorted = true;
                f.last_click = None;
                sort_save(f.sort);
                f.cursor = keep.and_then(|p| f.shown().iter().position(|e| e.path == p));
                self.filechooser_scroll()
            }
            FcMsg::Confirm(yes) => match f.confirm.take() {
                Some(paths) if yes => self.filechooser_act(Act::Answer(paths)),
                _ => Task::none(),
            },
            FcMsg::Scrolled(y, h) => {
                f.offset = y;
                f.view_h = h;
                Task::none()
            }
            FcMsg::Thumbs(at, v) => {
                if at == f.at {
                    f.thumbs.extend(v);
                }
                Task::none()
            }
            // Espace : le Coup d'œil, centré sur la fenêtre du dialogue ; déjà
            // ouvert (le dialogue a repris le clavier), Espace le referme.
            FcMsg::QuickLook => {
                if self.ctx.coup_d_oeil {
                    return self.sortir(Sortie::FermerCoupDOeil);
                }
                let shown = f.shown();
                if shown.is_empty() {
                    return Task::none();
                }
                let paths: Vec<PathBuf> = shown.iter().map(|e| e.path.clone()).collect();
                let at = f.cursor.unwrap_or(0);
                let ancre = crate::portal_fenetre::Ancre::Dialogue(window_title(&f.req));
                self.sortir(Sortie::CoupDOeil { paths, at, ancre })
            }
            FcMsg::TogglePanel => {
                // Fenêtre trop étroite : le panneau est replié par elle, le
                // bouton grisé le dit ; le choix retenu ne change pas.
                let narrow = self.ctx.largeur.is_some_and(|w| w < PANEL_MIN_WINDOW);
                if narrow {
                    return Task::none();
                }
                f.panel.wanted = !f.panel.wanted;
                // Retenu d'une ouverture à l'autre (en test, l'état est un
                // dossier temporaire : `layout::state_dir`).
                panel_save(f.panel.wanted);
                if f.panel.wanted {
                    f.panel.fade = Fade {
                        from: 0.0,
                        to: 1.0,
                        start: Instant::now(),
                        dur: crate::ui::tokens::duration(180),
                    };
                } else {
                    // Replié : le rendu en cours est abandonné, son outil tué.
                    panel_next_gen();
                    f.panel.asked = None;
                    f.panel.content = None;
                    f.panel.rendus.en_cours = None;
                    f.panel.occupation = None;
                }
                Task::none()
            }
            FcMsg::PanelLoaded(n, c) => {
                if f.panel.rendus.termine(n) && f.panel.asked.as_ref() == Some(&c.path) {
                    let mut c = *c;
                    // Un dossier : son occupation gardée, montrée tout de
                    // suite, calculée si elle manque ou est périmée (MLG-417).
                    let mut calcul = false;
                    if matches!(c.body, super::quicklook::Body::Dir(_)) {
                        let o = super::dirstats::Occupation::de(c.path.clone(), c.gardé.take());
                        calcul = o.à_calculer();
                        f.panel.occupation = Some(o);
                    }
                    f.panel.content = Some(c);
                    if calcul {
                        return self.filechooser_occupation();
                    }
                }
                Task::none()
            }
            FcMsg::PanelOccupation(n, st) => {
                if let Some(o) = f.panel.occupation.as_mut() {
                    o.reçoit(n, st);
                }
                Task::none()
            }
            FcMsg::PanelRafraîchir => self.filechooser_occupation(),
            // Un rendu trop long est abandonné pour la fiche, avec la raison
            // (comme au Coup d'œil).
            FcMsg::PanelTick => {
                if let Some(gone) = f.panel.rendus.abandonne_si_dépassé(Instant::now())
                    && let Some(path) = f.panel.asked.clone()
                {
                    panel_next_gen();
                    let note = crate::tr!(
                        "Aperçu abandonné : le rendu a dépassé {s} s.",
                        s = gone.étape.délai().as_secs()
                    );
                    let theme = self.ctx.icon_theme.as_deref();
                    f.panel.content = Some(super::quicklook::fiche(&path, theme, note));
                }
                Task::none()
            }
            FcMsg::Search => {
                if f.req.method != Method::Open {
                    return Task::none();
                }
                if matches!(f.at, Location::Search(_)) {
                    let back = f.before.take().unwrap_or(Location::Dir(home()));
                    return self.filechooser_update(FcMsg::Go(back));
                }
                f.before = Some(f.at.clone());
                f.at = Location::Search(f.field.trim().to_string());
                f.entries.clear();
                f.error = None;
                f.cursor = None;
                f.picked.clear();
                f.confirm = None;
                f.notice = None;
                f.thumbs.clear();
                Task::batch([
                    self.filechooser_search(),
                    iced::widget::operation::focus(INPUT_ID),
                ])
            }
        }
    }

    /// Touches de la carte : Entrée valide, Échap annule (ou revient de la
    /// confirmation), flèches haut et bas changent de ligne, Alt + haut
    /// remonte, Tab complète le chemin saisi, Ctrl + H montre les cachés,
    /// Ctrl + L va au champ, Ctrl + A retient tout en choix multiple.
    /// Ctrl + Maj + P replie ou déplie le panneau d'aperçu (MLG-415, comme
    /// Maj + Cmd + P dans le Finder) ; le panneau suit ensuite la ligne.
    fn filechooser_key(&mut self, key: &iced::keyboard::Key) -> Task<FcMsg> {
        let t = self.filechooser_key_step(key);
        Task::batch([t, self.filechooser_panel_follow()])
    }

    fn filechooser_key_step(&mut self, key: &iced::keyboard::Key) -> Task<FcMsg> {
        use iced::keyboard::{Key, key::Named};
        let Some(f) = self.carte.as_mut() else {
            return Task::none();
        };
        let (ctrl, alt) = (self.ctx.mods.control(), self.ctx.mods.alt());
        match key {
            Key::Named(Named::Escape) if f.confirm.is_some() => {
                self.filechooser_update(FcMsg::Confirm(false))
            }
            Key::Named(Named::Escape) if matches!(f.at, Location::Search(_)) => {
                self.filechooser_update(FcMsg::Search)
            }
            Key::Named(Named::Escape) => self.filechooser_update(FcMsg::Cancel),
            // Espace : le Coup d'œil, que le champ ait le focus ou non (après
            // un clic sur une ligne, il ne l'a plus), sauf pendant une saisie
            // (MLG-434). Le Coup d'œil prend alors le clavier : son Espace le
            // referme et rend le clavier au dialogue (`close_quicklook`).
            Key::Named(Named::Space)
                if space_shows_quicklook(
                    f.req.method,
                    &f.field,
                    matches!(f.at, Location::Search(_)),
                    f.shown().len(),
                ) =>
            {
                self.filechooser_update(FcMsg::QuickLook)
            }
            Key::Named(Named::Enter) => self.filechooser_update(FcMsg::Accept),
            Key::Named(Named::ArrowUp) if alt => self.filechooser_update(FcMsg::Up),
            Key::Named(n @ (Named::ArrowUp | Named::ArrowDown | Named::Home | Named::End)) => {
                let n_rows = f.shown().len();
                if n_rows == 0 {
                    return Task::none();
                }
                let last = n_rows - 1;
                let to = match (n, f.cursor) {
                    (Named::Home, _) => 0,
                    (Named::End, _) => last,
                    (Named::ArrowDown, None) => 0,
                    (Named::ArrowDown, Some(i)) => (i + 1).min(last),
                    (_, Some(i)) => i.saturating_sub(1),
                    (_, None) => last,
                };
                f.cursor = Some(to);
                f.confirm = None;
                f.notice = None;
                let e = f.shown()[to].clone();
                f.picked = [e.path.clone()].into();
                match f.req.method {
                    Method::Save if !e.dir => f.field = e.name,
                    Method::Open => f.field.clear(),
                    _ => {}
                }
                // Coup d'œil ouvert : il suit la ligne choisie, à sa place.
                let follow = self.ctx.coup_d_oeil.then(|| {
                    let paths: Vec<PathBuf> = f.shown().iter().map(|e| e.path.clone()).collect();
                    let ancre = crate::portal_fenetre::Ancre::Dialogue(window_title(&f.req));
                    (paths, ancre)
                });
                match follow {
                    Some((paths, ancre)) => Task::batch([
                        self.filechooser_scroll(),
                        self.sortir(Sortie::CoupDOeil {
                            paths,
                            at: to,
                            ancre,
                        }),
                    ]),
                    None => self.filechooser_scroll(),
                }
            }
            Key::Named(Named::Tab) => {
                let typed = f.field.clone();
                let (dir_part, partial) = match typed.rfind('/') {
                    Some(i) => (&typed[..=i], &typed[i + 1..]),
                    None => ("", typed.as_str()),
                };
                let names: Vec<(String, bool)> = if dir_part.is_empty() {
                    f.entries
                        .iter()
                        .filter(|e| f.hidden || !e.hidden() || partial.starts_with('.'))
                        .map(|e| (e.name.clone(), e.dir))
                        .collect()
                } else {
                    let d = fc::resolve_typed(dir_part, &f.folder(), &home());
                    std::fs::read_dir(d)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| {
                            (
                                e.file_name().to_string_lossy().into_owned(),
                                e.path().is_dir(),
                            )
                        })
                        .collect()
                };
                let done = match fc::complete(partial, names.iter().map(|(n, _)| n.as_str())) {
                    Some(c) => c,
                    None => partial.to_string(),
                };
                let mut out = format!("{dir_part}{done}");
                // Un seul dossier qui commence ainsi : la barre suit, pour la suite.
                let matching: Vec<&(String, bool)> =
                    names.iter().filter(|(n, _)| n.starts_with(&done)).collect();
                if let [(n, true)] = matching.as_slice()
                    && *n == done
                {
                    out.push('/');
                }
                if out == typed {
                    return Task::none();
                }
                let caret = iced::widget::operation::move_cursor_to_end(INPUT_ID);
                Task::batch([self.filechooser_update(FcMsg::Field(out)), caret])
            }
            Key::Character(c)
                if ctrl && self.ctx.mods.shift() && c.as_str().eq_ignore_ascii_case("p") =>
            {
                self.filechooser_update(FcMsg::TogglePanel)
            }
            Key::Character(c) if ctrl && c.as_str().eq_ignore_ascii_case("f") => {
                self.filechooser_update(FcMsg::Search)
            }
            Key::Character(c) if ctrl && c.as_str().eq_ignore_ascii_case("h") => {
                let on = !f.hidden;
                self.filechooser_update(FcMsg::Hidden(on))
            }
            Key::Character(c) if ctrl && c.as_str().eq_ignore_ascii_case("l") => Task::batch([
                iced::widget::operation::focus(INPUT_ID),
                iced::widget::operation::select_all(INPUT_ID),
            ]),
            Key::Character(c) if ctrl && f.req.multiple && c.as_str().eq_ignore_ascii_case("a") => {
                let all: BTreeSet<PathBuf> = f
                    .shown()
                    .iter()
                    .filter(|e| e.dir == f.req.directory)
                    .map(|e| e.path.clone())
                    .collect();
                f.picked = all;
                Task::none()
            }
            _ => Task::none(),
        }
    }
}

impl Dialogue {
    /// La carte ; `framed` : encadrée comme la fenêtre l'est par Hyprland
    /// (l'aperçu), sinon elle remplit sa fenêtre. `largeur` : celle de la
    /// fenêtre, si Hyprland l'a dite (le panneau se replie en dessous de
    /// [`PANEL_MIN_WINDOW`]).
    pub fn vue<'a>(
        &'a self,
        look: &dyn Apparence,
        largeur: Option<f32>,
        framed: bool,
    ) -> Element<'a, FcMsg> {
        let font = look.police();
        let Some(f) = &self.carte else {
            return Space::new().into();
        };
        // En fenêtre, l'entrée est celle de Hyprland : pas de fondu ici.
        let a = if framed {
            f.opening.value(Instant::now()).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let th = look.thème();
        let fg = color(th.fg, a);
        let dim = Color { a: 0.6 * a, ..fg };
        let faint = Color { a: 0.12 * a, ..fg };
        let accent = color(th.accent, a);
        let bg = color(
            th.bg,
            th.shown(crate::config::Place::Menus).opacity.max(0.97) * a,
        );
        let ts = crate::ui::tokens::ts;
        let home = home();
        let wrap = |m: FcMsg| m;

        // Tête : titre de la demande, l'application qui demande.
        let title = if f.req.title.trim().is_empty() {
            f.accept_label()
        } else {
            f.req.title.clone()
        };
        let mut head = row![
            text(title)
                .font(look.police_titre())
                .size(ts(15.0))
                .color(fg)
                .width(Length::Fill)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if !f.req.app_id.is_empty() {
            head = head.push(
                text(f.req.app_id.clone())
                    .font(font)
                    .size(ts(12.0))
                    .color(dim),
            );
        }

        // Champ : le nom à enregistrer, ou un chemin (ou un début de nom) à
        // l'ouverture. Sans `SaveFiles`, qui n'a pas de nom à donner.
        let edge = Color { a: 0.22 * a, ..fg };
        let field: Option<Element<'_, FcMsg>> = (f.req.method != Method::SaveMany).then(|| {
            let placeholder = match f.req.method {
                Method::Save => crate::i18n::tr("Nom du fichier"),
                _ => crate::i18n::tr("Tapez un nom ou un chemin (~/…, /…)"),
            };
            let input = text_input(placeholder, &f.field)
                .id(INPUT_ID)
                .font(font)
                .size(ts(13.0))
                .padding([7, 10])
                .width(Length::Fill)
                .on_input(move |s| wrap(FcMsg::Field(s)))
                .style(move |_, status| text_input::Style {
                    background: Color { a: 0.06 * a, ..fg }.into(),
                    border: Border::default()
                        .rounded(super::design::SMALL_RADIUS)
                        .width(1)
                        .color(match status {
                            text_input::Status::Focused { .. } => accent,
                            _ => edge,
                        }),
                    icon: fg,
                    placeholder: dim,
                    value: fg,
                    selection: Color {
                        a: 0.4 * a,
                        ..accent
                    },
                });
            let label = match f.req.method {
                Method::Save => crate::i18n::tr("Enregistrer sous :"),
                _ => crate::i18n::tr("Aller à :"),
            };
            row![text(label).font(font).size(ts(13.0)).color(dim), input]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
        });

        let shown_is_empty = f.shown().is_empty();
        // Où l'on est, et le dossier parent.
        let here = match &f.at {
            Location::Dir(d) => super::quicklook::tilde(d),
            Location::Recent => crate::i18n::tr("Récents").to_string(),
            Location::Search(q) => crate::tr!("Recherche dans l'index : {q}", q = q),
        };
        let up = button(text("↑").font(font).size(ts(13.0)))
            .padding([4, 10])
            .style(button::secondary)
            .on_press_maybe(
                matches!(&f.at, Location::Dir(d) if d.parent().is_some()).then(|| wrap(FcMsg::Up)),
            );
        let small = |label: String, msg: Option<FcMsg>| {
            button(text(label).font(font).size(ts(12.0)))
                .padding([4, 10])
                .style(button::secondary)
                .on_press_maybe(msg.map(wrap))
        };
        let searching = matches!(f.at, Location::Search(_));
        let mut crumb = row![
            up,
            text(here)
                .font(font)
                .size(ts(12.0))
                .color(dim)
                .width(Length::Fill)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        // Les gestes du clavier ont aussi leur bouton : Coup d'œil (Espace),
        // recherche dans l'index (Ctrl + F, à l'ouverture).
        crumb = crumb.push(small(
            crate::i18n::tr("Coup d'œil (Espace)").to_string(),
            (!shown_is_empty).then_some(FcMsg::QuickLook),
        ));
        if f.req.method == Method::Open {
            crumb = crumb.push(small(
                if searching {
                    crate::i18n::tr("Fermer la recherche").to_string()
                } else {
                    crate::i18n::tr("Rechercher (Ctrl+F)").to_string()
                },
                Some(FcMsg::Search),
            ));
        }
        // Panneau d'aperçu (MLG-415) : bouton à bascule, à l'accent quand il
        // est déplié ; grisé quand la fenêtre est trop étroite, la bulle dit
        // pourquoi et le raccourci.
        let window_w = if framed { None } else { largeur };
        let narrow = window_w.is_some_and(|w| w < PANEL_MIN_WINDOW);
        let panel_on = panel_shown(f.panel.wanted, window_w);
        let toggle = button(crate::i18n::text("Aperçu").font(font).size(ts(12.0)))
            .padding([4, 10])
            .style(move |t, st| {
                if panel_on {
                    button::Style {
                        background: Some(
                            Color {
                                a: if matches!(st, button::Status::Hovered) {
                                    0.30
                                } else {
                                    0.22
                                },
                                ..accent
                            }
                            .into(),
                        ),
                        border: Border::default().rounded(super::design::SMALL_RADIUS),
                        text_color: fg,
                        ..Default::default()
                    }
                } else {
                    button::secondary(t, st)
                }
            })
            .on_press_maybe((!narrow).then(|| wrap(FcMsg::TogglePanel)));
        let tip = if narrow {
            crate::i18n::tr("Fenêtre trop étroite pour l'aperçu : élargissez-la")
        } else {
            crate::i18n::tr("Afficher ou masquer l'aperçu (Ctrl+Maj+P)")
        };
        let tip = container(text(tip).font(font).size(ts(12.0)).color(fg))
            .padding([4, 8])
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(super::design::SMALL_RADIUS)
                    .width(1)
                    .color(edge),
                ..Default::default()
            });
        crumb = crumb.push(iced::widget::tooltip(
            toggle,
            tip,
            iced::widget::tooltip::Position::Bottom,
        ));
        let crumb = crumb.push(
            checkbox(f.hidden)
                .label(crate::i18n::tr("Cachés"))
                .font(font)
                .text_size(ts(12.0))
                .on_toggle(move |on| wrap(FcMsg::Hidden(on))),
        );

        // Barre latérale.
        let mut side = column![].spacing(2);
        for p in &f.places {
            let on = p.at == f.at;
            let icon: Element<'_, FcMsg> = icône_de(look, p.icon, 16.0, fg)
                .unwrap_or_else(|| Space::new().width(16).height(16).into());
            side = side.push(
                button(
                    row![
                        icon,
                        text(p.label.clone())
                            .font(font)
                            .size(ts(13.0))
                            .color(fg)
                            .wrapping(iced::widget::text::Wrapping::None),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .width(Length::Fill)
                .style(move |_, st| button::Style {
                    background: (on || matches!(st, button::Status::Hovered)).then(|| {
                        Color {
                            a: if on { 0.22 } else { 0.08 },
                            ..accent
                        }
                        .into()
                    }),
                    border: Border::default().rounded(super::design::SMALL_RADIUS),
                    text_color: fg,
                    ..Default::default()
                })
                .on_press(wrap(FcMsg::Go(p.at.clone()))),
            );
        }
        let side = container(scrollable(side).height(Length::Fill))
            .width(SIDE_W)
            .height(Length::Fill);

        // La liste.
        let shown = f.shown();
        let body: Element<'_, FcMsg> = if let Some(e) = &f.error {
            container(text(e.clone()).font(font).size(ts(13.0)).color(dim))
                .center(Length::Fill)
                .into()
        } else if shown.is_empty() {
            let msg = if f.loading {
                crate::i18n::tr("Lecture…")
            } else {
                crate::i18n::tr("Dossier vide")
            };
            container(text(msg).font(font).size(ts(13.0)).color(dim))
                .center(Length::Fill)
                .into()
        } else {
            let mut list = column![];
            for (i, e) in shown.iter().enumerate() {
                let on = f.cursor == Some(i) || f.picked.contains(&e.path);
                let icon: Element<'_, FcMsg> = match f.thumbs.get(&e.path) {
                    Some(h) => iced::widget::image(h.clone())
                        .width(24)
                        .height(24)
                        .content_fit(iced::ContentFit::Cover)
                        .border_radius(4.0)
                        .into(),
                    None => icône_de(look, entry_icon(e, &home), 18.0, fg)
                        .unwrap_or_else(|| Space::new().width(18).height(18).into()),
                };
                let icon = container(icon).center_x(24).center_y(24);
                let size = if e.dir {
                    String::new()
                } else {
                    short_size(e.size)
                };
                let when = e.modified.map(super::quicklook::date).unwrap_or_default();
                list = list.push(
                    button(
                        row![
                            icon,
                            text(e.name.clone())
                                .font(font)
                                .size(ts(13.0))
                                .color(fg)
                                .width(Length::Fill)
                                .wrapping(iced::widget::text::Wrapping::None),
                            text(size)
                                .font(font)
                                .size(ts(12.0))
                                .color(dim)
                                .width(80)
                                .align_x(iced::alignment::Horizontal::Right)
                                .wrapping(iced::widget::text::Wrapping::None),
                            text(when)
                                .font(font)
                                .size(ts(12.0))
                                .color(dim)
                                .width(170)
                                .wrapping(iced::widget::text::Wrapping::None),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .padding([0, 10])
                    .height(ROW_H)
                    .width(Length::Fill)
                    .style(move |_, st| button::Style {
                        background: (on || matches!(st, button::Status::Hovered)).then(|| {
                            Color {
                                a: if on { 0.24 } else { 0.08 },
                                ..accent
                            }
                            .into()
                        }),
                        border: Border::default().rounded(super::design::SMALL_RADIUS),
                        text_color: fg,
                        ..Default::default()
                    })
                    .on_press(wrap(FcMsg::Click(i))),
                );
            }
            // En-tête des colonnes, aligné sur les lignes : un clic trie par
            // la colonne, un second inverse le sens ; la flèche dit l'ordre.
            let applies = f.sort_applies();
            let head = |label: &str, key: fc::SortKey, w: Length, right: bool| {
                let active = applies && f.sort.key == key;
                let label = if active {
                    let arrow = if f.sort.descending { "↓" } else { "↑" };
                    if right {
                        format!("{arrow} {}", crate::i18n::tr(label))
                    } else {
                        format!("{} {arrow}", crate::i18n::tr(label))
                    }
                } else {
                    crate::i18n::tr(label).to_string()
                };
                let t = text(label)
                    .font(font)
                    .size(ts(12.0))
                    .width(Length::Fill)
                    .wrapping(iced::widget::text::Wrapping::None);
                let t = if right {
                    t.align_x(iced::alignment::Horizontal::Right)
                } else {
                    t
                };
                button(t)
                    .padding(0)
                    .width(w)
                    .style(move |_, st| button::Style {
                        background: None,
                        text_color: if active || matches!(st, button::Status::Hovered) {
                            fg
                        } else {
                            dim
                        },
                        ..Default::default()
                    })
                    .on_press(wrap(FcMsg::SortBy(key)))
            };
            let header = container(
                row![
                    Space::new().width(24),
                    head("Nom", fc::SortKey::Name, Length::Fill, false),
                    head("Taille", fc::SortKey::Size, Length::Fixed(80.0), true),
                    head(
                        "Modifié",
                        fc::SortKey::Modified,
                        Length::Fixed(170.0),
                        false
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([6, 10]);
            let rule = container(Space::new().height(1))
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(faint.into()),
                    ..Default::default()
                });
            column![
                header,
                rule,
                scrollable(list)
                    .id(LIST_ID)
                    .on_scroll(move |v| wrap(FcMsg::Scrolled(
                        v.absolute_offset().y,
                        v.bounds().height
                    )))
                    .width(Length::Fill)
                    .height(Length::Fill),
            ]
            .spacing(2)
            .into()
        };
        let body = container(body)
            .padding(4)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Color { a: 0.04 * a, ..fg }.into()),
                border: Border::default()
                    .rounded(super::design::SMALL_RADIUS)
                    .width(1)
                    .color(faint),
                ..Default::default()
            });
        let mut middle = row![side, body].spacing(12).height(Length::Fill);
        if panel_on {
            middle = middle.push(self.filechooser_panel(look, f, fg, dim, faint, accent, a));
        }

        // Pied : filtres et options de l'application, puis les commandes ; ou
        // la confirmation avant d'écraser.
        let btn = |label: String, primary: bool, msg: FcMsg| {
            button(text(label).font(font).size(ts(13.0)))
                .padding([6, 14])
                .style(if primary {
                    button::primary
                } else {
                    button::secondary
                })
                .on_press(wrap(msg))
        };
        let foot: Element<'_, FcMsg> = match &f.confirm {
            Some(paths) => {
                let q = match paths.as_slice() {
                    [p] => crate::tr!(
                        "« {n} » existe déjà. Le remplacer ?",
                        n = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ),
                    _ => {
                        let n = paths.iter().filter(|p| p.exists()).count();
                        crate::tr!("{n} fichiers existent déjà. Les remplacer ?", n = n)
                    }
                };
                row![
                    text(q)
                        .font(font)
                        .size(ts(13.0))
                        .color(accent)
                        .width(Length::Fill)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                    btn(
                        crate::i18n::tr("Annuler").to_string(),
                        false,
                        FcMsg::Confirm(false)
                    ),
                    btn(
                        crate::i18n::tr("Remplacer").to_string(),
                        true,
                        FcMsg::Confirm(true)
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            }
            None => {
                let mut r = row![].spacing(10).align_y(Alignment::Center);
                if !f.filters.is_empty() {
                    let items: Vec<FilterItem> = f
                        .filters
                        .iter()
                        .enumerate()
                        .map(|(i, x)| FilterItem(i, x.name.clone()))
                        .collect();
                    let sel = f.filter.and_then(|i| items.get(i).cloned());
                    r = r.push(
                        pick_list(items, sel, move |x| wrap(FcMsg::Filter(x)))
                            .font(font)
                            .text_size(ts(13.0))
                            .padding([5, 10]),
                    );
                }
                for (i, c) in f.choices.iter().enumerate() {
                    if c.is_check() {
                        r = r.push(
                            checkbox(c.value == "true")
                                .label(c.label.clone())
                                .font(font)
                                .text_size(ts(13.0))
                                .on_toggle(move |on| {
                                    wrap(FcMsg::Choice(i, if on { "true" } else { "false" }.into()))
                                }),
                        );
                    } else {
                        let items: Vec<OptItem> = c
                            .options
                            .iter()
                            .map(|(id, l)| OptItem(id.clone(), l.clone()))
                            .collect();
                        let sel = items.iter().find(|o| o.0 == c.value).cloned();
                        r = r.push(
                            row![
                                text(c.label.clone()).font(font).size(ts(13.0)).color(dim),
                                pick_list(items, sel, move |o: OptItem| {
                                    wrap(FcMsg::Choice(i, o.0))
                                })
                                .font(font)
                                .text_size(ts(13.0))
                                .padding([5, 10]),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        );
                    }
                }
                r = r.push(Space::new().width(Length::Fill));
                r = r.push(btn(
                    crate::i18n::tr("Annuler").to_string(),
                    false,
                    FcMsg::Cancel,
                ));
                r = r.push(btn(f.accept_label(), true, FcMsg::AcceptButton));
                r.into()
            }
        };

        let mut inner = column![head].spacing(12);
        if let Some(field) = field {
            inner = inner.push(field);
        }
        inner = inner.push(crumb).push(middle);
        if let Some(n) = &f.notice {
            inner = inner.push(text(n.clone()).font(font).size(ts(12.0)).color(accent));
        }
        inner = inner.push(foot);
        if !framed {
            // La fenêtre du dialogue (MLG-434) : la carte la remplit ; la
            // bordure, les coins, l'ombre et l'entrée sont ceux de Hyprland,
            // comme pour toute fenêtre.
            return container(inner.width(Length::Fill).height(Length::Fill))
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
        let card = container(inner.width(Length::Fill).height(Length::Fill))
            .padding(18)
            .width(f.card_width())
            .height(HEIGHT)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(super::design::RADIUS)
                    .width(1)
                    .color(faint),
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
            ..iced::Padding::ZERO
        }))
        .padding(SHADOW)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }

    /// Le panneau d'aperçu (MLG-415) : l'image (première page, vignette d'une
    /// vidéo, pochette ou forme d'onde d'un son, début d'un texte, icône), puis
    /// la fiche du fichier. L'indicateur du Coup d'œil pendant un rendu qui
    /// dure ; l'aperçu précédent estompé en attendant le suivant.
    #[allow(clippy::too_many_arguments)]
    fn filechooser_panel<'a>(
        &'a self,
        look: &dyn Apparence,
        f: &'a FileChooser,
        fg: Color,
        dim: Color,
        faint: Color,
        accent: Color,
        a: f32,
    ) -> Element<'a, FcMsg> {
        use super::quicklook::Body;
        let font = look.police();
        let ts = crate::ui::tokens::ts;
        let now = Instant::now();
        let a = a * f.panel.fade.value(now).clamp(0.0, 1.0);
        let fg = Color { a: fg.a * a, ..fg };
        let dim = Color {
            a: dim.a * a,
            ..dim
        };
        let accent = Color {
            a: accent.a * a,
            ..accent
        };
        let name = f
            .panel
            .asked
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let c = f
            .panel
            .content
            .as_ref()
            .map(|c| (c, f.panel.asked.as_ref() == Some(&c.path)));
        let inside: Element<'a, FcMsg> = match (f.panel.rendus.indicateur(now), c) {
            (Some(r), _) => super::quicklook::indicateur(look, r, now, &name, fg, dim, accent),
            (None, _) if f.panel.asked.is_none() => container(
                crate::i18n::text("Aucune sélection")
                    .font(font)
                    .size(ts(13.0))
                    .color(dim),
            )
            .center(Length::Fill)
            .into(),
            (None, None) => Space::new().width(Length::Fill).height(Length::Fill).into(),
            (None, Some((c, fresh))) => {
                // L'aperçu d'avant, en attendant le suivant : estompé.
                let kept = if fresh { 1.0 } else { 0.5 };
                let k = a * kept;
                let ink = Color {
                    a: fg.a * kept,
                    ..fg
                };
                let picture = |h: iced::widget::image::Handle| -> Element<'a, FcMsg> {
                    container(
                        iced::widget::image(h)
                            .content_fit(iced::ContentFit::ScaleDown)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .opacity(k)
                            .border_radius(super::design::SMALL_RADIUS),
                    )
                    .center(Length::Fill)
                    .into()
                };
                let icon = || -> Element<'a, FcMsg> {
                    container(super::quicklook::file_icon(look, c, 96.0, ink, k))
                        .center(Length::Fill)
                        .into()
                };
                let visual: Element<'a, FcMsg> = if let Some(p) = &c.page {
                    // Page HTML : le haut de sa capture, qui défile.
                    scrollable(
                        iced::widget::image(p.image.clone())
                            .content_fit(iced::ContentFit::Contain)
                            .width(Length::Fill)
                            .opacity(k)
                            .border_radius(super::design::SMALL_RADIUS),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
                } else {
                    match &c.body {
                        Body::Image(h) => picture(h.clone()),
                        Body::Frames(fr) => match fr.first() {
                            Some((h, _)) => picture(h.clone()),
                            None => icon(),
                        },
                        // La première page d'un PDF ou d'un document.
                        Body::Pages(p) => match p.first() {
                            Some(h) => picture(h.clone()),
                            None => icon(),
                        },
                        Body::Vector(h) => container(
                            iced::widget::svg(h.clone())
                                .content_fit(iced::ContentFit::Contain)
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .opacity(k),
                        )
                        .center(Length::Fill)
                        .into(),
                        // Le début d'un texte ; la suite au Coup d'œil.
                        Body::Text { lines, .. } => {
                            let mut col = column![].spacing(1);
                            for l in lines.iter().take(PANEL_TEXT_LINES) {
                                let s: String = l.iter().map(|(_, s)| s.as_str()).collect();
                                col = col.push(
                                    text(s)
                                        .font(iced::Font::MONOSPACE)
                                        .size(ts(12.0))
                                        .color(ink)
                                        .wrapping(iced::widget::text::Wrapping::None),
                                );
                            }
                            container(col)
                                .padding([4, 6])
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .clip(true)
                                .into()
                        }
                        Body::Audio(Some(h)) => container(
                            iced::widget::image(h.clone())
                                .width(180)
                                .height(180)
                                .content_fit(iced::ContentFit::Cover)
                                .opacity(k)
                                .border_radius(super::design::SMALL_RADIUS),
                        )
                        .center(Length::Fill)
                        .into(),
                        Body::Audio(None) if c.onde.is_some() => {
                            let crêtes = c.onde.clone().unwrap_or_default();
                            container(super::quicklook::onde_vue(
                                &crêtes, 0.0, None, ink, accent, k,
                            ))
                            .center(Length::Fill)
                            .into()
                        }
                        Body::Audio(None) | Body::Dir(_) | Body::Facts | Body::Missing => icon(),
                    }
                };
                // La fiche : nom, puis ce qu'on sait du fichier.
                let mut sheet = column![
                    text(c.name.clone())
                        .font(look.police_titre())
                        .size(ts(13.0))
                        .color(ink)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                ]
                .spacing(4)
                .width(Length::Fill);
                if matches!(c.body, Body::Missing) {
                    sheet = sheet.push(
                        crate::i18n::text("Introuvable : déplacé ou supprimé ?")
                            .font(font)
                            .size(ts(12.0))
                            .color(dim),
                    );
                }
                // Un dossier (MLG-417) : son occupation, en compact, sous la
                // fiche ; son total y remplace la ligne « Contenu ».
                let occupation = f
                    .panel
                    .occupation
                    .as_ref()
                    .filter(|o| fresh && o.root == c.path);
                let chiffré = occupation.is_some_and(|o| o.stats.is_some());
                for (label, value) in panel_facts(c) {
                    if chiffré && label == "Contenu" {
                        continue;
                    }
                    sheet = sheet.push(
                        row![
                            crate::i18n::text(label)
                                .font(font)
                                .size(ts(12.0))
                                .color(dim)
                                .width(86),
                            text(value)
                                .font(font)
                                .size(ts(12.0))
                                .color(ink)
                                .width(Length::Fill)
                                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                        ]
                        .spacing(8),
                    );
                }
                if let Some(note) = &c.note {
                    sheet = sheet.push(
                        text(note.clone())
                            .font(font)
                            .size(ts(12.0))
                            .color(accent)
                            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                    );
                }
                match (&c.body, occupation) {
                    // Un dossier : l'icône en petit, la fiche et le graphique,
                    // qui défilent si le panneau est trop court.
                    (Body::Dir(_), Some(o)) => scrollable(
                        column![
                            container(super::quicklook::file_icon(look, c, 64.0, ink, k))
                                .center_x(Length::Fill),
                            sheet,
                            super::dirstats::vue(
                                look,
                                c,
                                Some(o),
                                None,
                                true,
                                FcMsg::PanelRafraîchir,
                                now,
                                k,
                            ),
                        ]
                        .spacing(10)
                        .padding(iced::Padding {
                            right: 10.0,
                            ..iced::Padding::ZERO
                        }),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
                    _ => column![
                        container(visual).width(Length::Fill).height(Length::Fill),
                        sheet
                    ]
                    .spacing(10)
                    .into(),
                }
            }
        };
        container(inside)
            .padding(10)
            .width(PANEL_W)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Color { a: 0.04 * a, ..fg }.into()),
                border: Border::default()
                    .rounded(super::design::SMALL_RADIUS)
                    .width(1)
                    .color(faint),
                ..Default::default()
            })
            .into()
    }

    /// Aperçu (`hyprdesk preview`) : la carte d'une demande, son dossier lu
    /// aussitôt (les scènes n'exécutent pas les tâches).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::ui) fn exemple(
        &mut self,
        icon_theme: Option<&str>,
        req: Request,
        at: PathBuf,
        bookmarks: &str,
        confirm: bool,
        choisi: Option<PathBuf>,
    ) {
        // Les signets viennent de l'aperçu, jamais du poste.
        let places = places(&home(), bookmarks, "", "", Path::is_dir);
        let mut f = FileChooser::new(Id::unique(), 0, req, Responder::detached(), places);
        f.opening = Fade {
            from: 1.0,
            to: 1.0,
            start: Instant::now(),
            dur: Duration::ZERO,
        };
        f.at = Location::Dir(at);
        let l = list(&f.at);
        f.entries = l.entries;
        f.error = l.error;
        f.loading = false;
        f.reset_cursor();
        if let Some(i) = choisi.and_then(|c| f.shown().iter().position(|e| e.path == c)) {
            f.cursor = Some(i);
        }
        if f.cursor.is_none() && !f.shown().is_empty() {
            f.cursor = Some(1.min(f.shown().len() - 1));
        }
        // Les vignettes, lues aussitôt.
        for p in thumb_candidates(&f.shown()) {
            if let Some(h) = thumb(&p) {
                f.thumbs.insert(p, h);
            }
        }
        if confirm {
            f.confirm = f
                .cursor
                .and_then(|i| f.shown().get(i).map(|e| vec![e.path.clone()]));
        }
        // Le panneau d'aperçu (MLG-415), déplié, sur la ligne choisie, lu
        // aussitôt.
        f.panel.wanted = true;
        f.panel.asked = f.panel_target();
        f.panel.content = f
            .panel
            .asked
            .as_deref()
            .map(|p| super::quicklook::load(p, icon_theme, true));
        // Un dossier (MLG-417) : son occupation calculée sur place, hors du
        // cache, datée de trois heures.
        if let Some(p) = f
            .panel
            .content
            .as_ref()
            .filter(|c| matches!(c.body, super::quicklook::Body::Dir(_)))
            .map(|c| c.path.clone())
        {
            let st = crate::dirstats::scan(&p, &crate::dirstats::Limits::default(), &|| true).map(
                |mut st| {
                    st.computed -= 3 * 3600;
                    std::sync::Arc::new(st)
                },
            );
            let mut o = super::dirstats::Occupation::de(p, None);
            o.stats = st;
            f.panel.occupation = Some(o);
        }
        self.carte = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espace_et_coup_d_oeil() {
        // À l'ouverture, champ vide : le Coup d'œil, champ focalisé ou non.
        assert!(space_shows_quicklook(Method::Open, "", false, 3));
        // Un nom tapé, une recherche, un nom à enregistrer : Espace s'écrit.
        assert!(!space_shows_quicklook(Method::Open, "rapport", false, 3));
        assert!(!space_shows_quicklook(Method::Open, "", true, 3));
        assert!(!space_shows_quicklook(Method::Save, "", false, 3));
        assert!(!space_shows_quicklook(Method::Save, "nom.txt", false, 3));
        // SaveFiles n'a pas de champ : toujours, hors recherche.
        assert!(space_shows_quicklook(Method::SaveMany, "", false, 1));
        // Rien à montrer : rien.
        assert!(!space_shows_quicklook(Method::Open, "", false, 0));
    }

    #[test]
    fn emplacements_de_la_barre_laterale() {
        let home = Path::new("/home/u");
        let bookmarks = "file:///home/u/Projets Mes projets\nfile:///home/u\nfile:///gone\nsftp://srv/x\nfile:///home/u/Projets\nfile:///home/u/Images\n";
        let mountinfo = "36 1 8:1 / /run/media/u/CLÉ rw - vfat /dev/sdb1 rw\n";
        let p = places(home, bookmarks, mountinfo, "u", |p| p != Path::new("/gone"));
        let labels: Vec<&str> = p.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels.len(), 6, "{labels:?}");
        assert_eq!(p[0].at, Location::Dir(home.into()));
        assert_eq!(p[1].at, Location::Recent);
        // Signet nommé, sans doublon, le dossier personnel et l'absent sautés.
        assert_eq!(labels[2], "Mes projets");
        assert_eq!(labels[3], "Images");
        assert_eq!(p[4].at, Location::Dir("/run/media/u/CLÉ".into()));
        assert_eq!(p[4].icon, "drive-removable-media");
        assert_eq!(p[5].at, Location::Dir("/".into()));
    }

    #[test]
    fn icones_des_lignes_sans_disque() {
        let e = |name: &str, dir: bool, mime: Option<&str>| Entry {
            name: name.into(),
            path: PathBuf::from("/h").join(name),
            dir,
            size: 0,
            modified: None,
            mime: mime.map(String::from),
        };
        let home = Path::new("/h/u");
        assert_eq!(entry_icon(&e("u", true, None), home), "user-home");
        assert_eq!(entry_icon(&e("d", true, None), home), "folder");
        assert_eq!(
            entry_icon(&e("a.png", false, Some("image/png")), home),
            "image-x-generic"
        );
        assert_eq!(
            entry_icon(&e("a.pdf", false, Some("application/pdf")), home),
            "application-pdf"
        );
        assert_eq!(
            entry_icon(&e("a.ogg", false, Some("audio/ogg")), home),
            "audio-x-generic"
        );
        assert_eq!(entry_icon(&e("a", false, None), home), "text-x-generic");
    }

    #[test]
    fn taille_courte() {
        assert!(!short_size(1_468_006).contains('('));
        assert!(short_size(1_468_006).starts_with("1"));
        assert_eq!(short_size(12), super::super::context::human_size(12));
    }

    #[test]
    fn defilement_qui_suit_la_ligne() {
        // Visible : rien ne bouge ; au-dessus : la ligne en haut ; dessous : en bas.
        assert_eq!(follow(0.0, 300.0, 60.0, 30.0), 0.0);
        assert_eq!(follow(120.0, 300.0, 60.0, 30.0), 60.0);
        assert_eq!(follow(0.0, 300.0, 300.0, 30.0), 30.0);
        // Hauteur encore inconnue : rien.
        assert_eq!(follow(10.0, 0.0, 900.0, 30.0), 10.0);
    }

    #[test]
    fn vignettes_des_images_seules() {
        let e = |name: &str, dir: bool, mime: Option<&str>, size: u64| Entry {
            name: name.into(),
            path: PathBuf::from("/d").join(name),
            dir,
            size,
            modified: None,
            mime: mime.map(String::from),
        };
        let all = [
            e("a.png", false, Some("image/png"), 10),
            e("b.svg", false, Some("image/svg+xml"), 10),
            e("c.jpg", false, Some("image/jpeg"), THUMB_MAX_BYTES + 1),
            e("d", true, None, 0),
            e("e.webp", false, Some("image/webp"), 10),
            e("f.txt", false, Some("text/plain"), 10),
        ];
        let refs: Vec<&Entry> = all.iter().collect();
        assert_eq!(
            thumb_candidates(&refs),
            vec![PathBuf::from("/d/a.png"), PathBuf::from("/d/e.webp")]
        );
        let many: Vec<Entry> = (0..THUMBS_MAX + 5)
            .map(|i| e(&format!("{i}.png"), false, Some("image/png"), 1))
            .collect();
        let refs: Vec<&Entry> = many.iter().collect();
        assert_eq!(thumb_candidates(&refs).len(), THUMBS_MAX);
    }

    #[test]
    fn resultats_de_l_index() {
        use crate::fileindex::index::{Hit, KIND_DIR, KIND_FILE};
        let hit = |path: &str, kind, mtime| Hit {
            path: path.into(),
            name: path.rsplit('/').next().unwrap().into(),
            kind,
            size: 7,
            mtime,
            fs: "ext4".into(),
        };
        let hits = [
            hit("/h/notes-vieilles.txt", KIND_FILE, 0),
            hit("/h/notes", KIND_DIR, 1_700_000_000),
        ];
        let e = entries_of_hits("notes", &hits);
        assert_eq!(e.len(), 2);
        // Le nom exact d'abord ; le dossier sans type, la date d'après l'époque.
        assert_eq!(e[0].name, "notes");
        assert!(e[0].dir && e[0].mime.is_none());
        assert_eq!(
            e[0].modified,
            Some(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        );
        assert!(e[1].modified.is_none());
        assert_eq!(e[1].path, PathBuf::from("/h/notes-vieilles.txt"));
    }

    #[test]
    fn ecran_de_l_application() {
        // La fenêtre de l'application qui demande, où le dialogue se centre
        // (MLG-434, `portal_fenetre::géométrie_de` ; l'écran d'un calque
        // n'est plus à choisir) : classe égale à l'identifiant, ou à son
        // dernier segment, casse ignorée.
        let c = |class: &str, x: i32| {
            serde_json::json!({"class": class, "pid": 1, "at": [x, 0], "size": [800, 600],
                "focusHistoryID": 0, "mapped": true, "hidden": false})
        };
        let clients = serde_json::json!([
            c("foot", 0),
            c("firefox", 2560),
            c("org.gnome.TextEditor", 960)
        ]);
        let x =
            |app_id: &str| crate::portal_fenetre::géométrie_de(&clients, app_id, None).map(|g| g.x);
        assert_eq!(x("org.mozilla.firefox"), Some(2560));
        assert_eq!(x("org.gnome.TextEditor.desktop"), Some(960));
        assert_eq!(x(""), None);
        assert_eq!(x("org.inconnu.App"), None);
    }

    #[test]
    fn titre_de_la_fenetre() {
        use crate::i18n::tr;
        let vide = std::collections::HashMap::new();
        let mut r = Request::parse(Method::Open, "app", "", "", &vide);
        assert_eq!(window_title(&r), tr("Ouvrir"));
        r.directory = true;
        assert_eq!(window_title(&r), tr("Choisir"));
        r.title = "  Importer des photos ".into();
        assert_eq!(window_title(&r), "Importer des photos");
        let r = Request::parse(Method::Save, "app", "", "", &vide);
        assert_eq!(window_title(&r), tr("Enregistrer"));
    }

    #[test]
    fn panneau_d_apercu_montre_et_retenu() {
        // Voulu et fenêtre assez large (ou encore inconnue) : montré.
        assert!(panel_shown(true, None));
        assert!(panel_shown(true, Some(PANEL_MIN_WINDOW)));
        assert!(!panel_shown(true, Some(PANEL_MIN_WINDOW - 1.0)));
        assert!(!panel_shown(false, Some(2000.0)));
        // Déplié par défaut ; seul « hidden » le replie ; aller-retour.
        assert!(panel_wanted_of(""));
        assert!(panel_wanted_of("n'importe quoi"));
        assert!(!panel_wanted_of("hidden\n"));
        for on in [true, false] {
            assert_eq!(panel_wanted_of(panel_state_text(on)), on);
        }
    }

    #[test]
    fn fiche_du_panneau() {
        use super::super::quicklook::Body;
        let dir = std::env::temp_dir().join(format!("hyprdesk-fc-fiche-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("d")).unwrap();
        std::fs::write(dir.join("d/x.txt"), "xyz").unwrap();
        std::fs::write(dir.join("n.txt"), "bonjour").unwrap();
        let labels = |c: &super::super::quicklook::Content| -> Vec<&'static str> {
            panel_facts(c).into_iter().map(|(l, _)| l).collect()
        };
        // Un fichier : type, taille, date, emplacement.
        let c = super::super::quicklook::load(&dir.join("n.txt"), None, true);
        assert_eq!(labels(&c), ["Type", "Taille", "Modifié", "Emplacement"]);
        // Un dossier : son contenu, pas de taille de fichier.
        let c = super::super::quicklook::load(&dir.join("d"), None, true);
        assert!(matches!(c.body, Body::Dir(_)));
        assert_eq!(labels(&c), ["Type", "Contenu", "Modifié", "Emplacement"]);
        // Un son ou une vidéo : durée et dimensions de ffprobe.
        let mut c = super::super::quicklook::fiche(&dir.join("n.txt"), None, String::new());
        c.media = Some(crate::quicklook::MediaInfo {
            duration: Some(Duration::from_secs(75)),
            size: Some((1920, 1080)),
            ..Default::default()
        });
        let f = panel_facts(&c);
        assert!(f.contains(&("Dimensions", "1920 × 1080".into())));
        assert!(f.iter().any(|(l, _)| *l == "Durée"));
        // Un chemin disparu : son nom et son emplacement seulement.
        let c = super::super::quicklook::fiche(&dir.join("parti"), None, String::new());
        assert_eq!(labels(&c), ["Emplacement"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dossier_illisible_et_recents() {
        let l = list(&Location::Dir("/nonexistent/hyprdesk-fc".into()));
        assert!(l.entries.is_empty());
        assert!(l.error.is_some());
    }

    /// MLG-462 : le dialogue en composant, sans démon (l'hôte du socle) :
    /// la demande se dit ouverte et demande sa fenêtre ; une autre
    /// application passe à la suite ; `Close` ouvre la suivante ; Espace
    /// demande le Coup d'œil, ou le referme quand il est ouvert ; Échap
    /// annule.
    #[test]
    fn dialogue_en_composant_et_ses_sorties() {
        use crate::filechooser::bus::{Answer, Event, Responder};
        use iced::keyboard::{Key, key::Named};
        let dir = std::env::temp_dir().join(format!("hyprdesk-fc-comp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let req = |app: &str| {
            let mut r = Request::parse(
                Method::Open,
                app,
                "",
                "Titre",
                &std::collections::HashMap::new(),
            );
            r.current_folder = Some(dir.clone());
            Box::new(r)
        };
        let mut d = Dialogue::default();
        let ctx = Contexte::default;
        let ask = |d: &mut Dialogue, id, r| {
            let (reply, shown, answer) = Responder::channel();
            let _ = d.update(FcMsg::Bus(Event::Ask { id, req: r, reply }), ctx());
            (shown, answer)
        };
        let ouvre = |s: &[Sortie]| s.iter().any(|s| matches!(s, Sortie::Ouvrir { .. }));

        let (mut shown1, _a1) = ask(&mut d, 1, req("app"));
        assert!(shown1.try_recv().is_ok(), "dite ouverte tout de suite");
        let s = d.sorties();
        assert!(ouvre(&s), "la fenêtre de la carte est demandée");
        assert!(
            s.iter()
                .any(|s| matches!(s, Sortie::Icônes(v) if !v.is_empty()))
        );
        let win1 = d.fenêtre().unwrap();
        assert_eq!(d.titre(win1).as_deref(), Some("Titre"));

        // Une autre application : à la suite, sans fenêtre.
        let (mut shown2, mut a2) = ask(&mut d, 2, req("autre"));
        assert!(shown2.try_recv().is_ok());
        assert!(!ouvre(&d.sorties()));
        assert_eq!(d.file.len(), 1);

        // L'application 1 renonce : la carte 2 s'ouvre.
        let _ = d.update(FcMsg::Bus(Event::Close { id: 1 }), ctx());
        assert!(ouvre(&d.sorties()));
        assert_eq!(d.carte.as_ref().map(|f| f.id), Some(2));
        assert!(d.file.is_empty());

        // Le dossier lu : Espace demande le Coup d'œil sur la ligne.
        let l = list(&Location::Dir(dir.clone()));
        let _ = d.update(FcMsg::Listed(Box::new(l)), ctx());
        let _ = d.touche(&Key::Named(Named::Space), ctx());
        assert!(
            d.sorties()
                .iter()
                .any(|s| matches!(s, Sortie::CoupDOeil { paths, .. } if paths.len() == 1))
        );
        // Ouvert : Espace le referme.
        let ouvert = Contexte {
            coup_d_oeil: true,
            ..Contexte::default()
        };
        let _ = d.touche(&Key::Named(Named::Space), ouvert);
        assert!(
            d.sorties()
                .iter()
                .any(|s| matches!(s, Sortie::FermerCoupDOeil))
        );

        // Échap : annulé, plus de carte.
        let _ = d.touche(&Key::Named(Named::Escape), ctx());
        assert_eq!(a2.try_recv(), Ok(Answer::Cancelled));
        assert!(d.carte.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
