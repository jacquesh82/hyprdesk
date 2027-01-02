//! Interface : un démon iced_layershell, UNE surface par écran.
//!
//! Au repos, chaque surface vit sur le calque `background` et dessine le fond
//! d'écran du workspace affiché (elle remplace hyprpaper). Appelée, elle reste
//! sous les fenêtres, met de côté celles du workspace, prend le clavier et
//! affiche icônes et widgets en fondu. Masquée, elle restitue les fenêtres.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, Timelike};
use iced::futures::{SinkExt, Stream};
use plugins::launcher::grid as apps_grid;
mod accessible;
mod behind;
mod chat;
pub(crate) mod color_picker;
mod context;
mod convex;
mod curves;
mod design;
mod desktop;
mod edit;
mod engine;
mod etats;
mod glass;
mod hyprlists;
mod hyprset;
// Le jeu de glyphes sert aussi à l'écran de verrouillage (HIG ICO-07).
pub(crate) mod icons;
mod kinetic;
mod launch_front;
mod lens;
pub(crate) mod menu;
mod mymfa;
mod mymfa_fenetre;
pub(crate) mod tokens;
pub(crate) mod tone;
pub use mymfa_fenetre::run as run_mymfa_fenetre;
mod controls;
mod dirstats;
mod expose;
pub(crate) mod filechooser;
mod focus;
mod force_quit;
pub mod install_wizard;
mod islands;
mod key_conflict;
mod occupation_graphe;
mod osd;
mod overview;
mod panel;
pub(crate) mod plugins;
pub mod polkit;
pub(crate) mod portail_apparence;
pub mod preview;
mod problem;
pub(crate) mod quicklook;
mod quicklook_demon;
pub mod reglages;
mod screens_off;
mod search;
mod selectable;
mod settings_layout;
mod settings_search;
mod space_map;
mod switcher;
mod toasts;
mod tour;
mod widget_view;
mod wizard;

use crate::i18n::text;
use iced::widget::{Space, Stack, column, container, image, svg};
use iced::window::Id;
use iced::{
    Background, Border, Color, Element, Event, Font, Length, Padding, Point, Size, Subscription,
    Task, keyboard, mouse,
};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::lua::LuaHandle;
use crate::config::resolve::{Desktop, resolve};
use crate::config::{
    self, Config, Fit, HookEvent, IconDef, Mode, Rgba, RunningApps, ShowOn, Transition, WallSource,
    WidgetKind,
};
use crate::hypr::{self, Client, Monitor};
use crate::launch::AppInfo;
use crate::layout::Layout;
use crate::settings::Settings as DeskSettings;
use crate::{control, launch, widgets};
use panel::{Panel, PanelMsg};
// Barre et Panorama sont des plugins : leur surface vit dans `plugins::<id>`.
use plugins::bar::{popover, surface as bar};
use plugins::panorama::surface as panorama;

const NAMESPACE: &str = "hyprdesk";
const DRAG_THRESHOLD: f32 = 6.0;
/// Deux clics sur la même icône dans ce délai : double clic.
const DOUBLE_CLICK: Duration = Duration::from_millis(450);
/// Icônes de l'interface, dans l'ordre de `App::ui_imgs` : commandes média, puis réglages.
const UI_ICONS: [&str; 10] = [
    "media-skip-backward",
    "media-playback-pause",
    "media-playback-start",
    "media-skip-forward",
    "preferences-system",
    "user-desktop",
    "audio-volume-muted",
    "audio-volume-low",
    "audio-volume-medium",
    "audio-volume-high",
];
/// Décalage vertical du contenu au début d'une transition « glissement ».
pub(super) const SLIDE_PX: f32 = 48.0;

/// Clé du cache d'images décodées : fichier, taille cible, ajustement.
/// Clé du cache d'images décodées : fichier, taille cible, ajustement, flou (mode verre).
/// Image ou vidéo, taille de l'écran, ajustement, flou (mode verre), place de
/// l'écran dans la disposition si la scène est étalée sur tous les écrans,
/// et taille du canevas de cette disposition (les trames vidéo la demandent).
type WallKey = (
    PathBuf,
    u32,
    u32,
    Fit,
    bool,
    Option<crate::span::Placement>,
    Option<(u32, u32)>,
);

/// État d'un fichier de fond (date, taille) ; rien s'il manque.
type WallStamp = Option<(std::time::SystemTime, u64)>;

fn wall_stamp(path: &std::path::Path) -> WallStamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Mode verre : l'image est décodée à 1/BLUR_DOWNSCALE de sa taille puis
/// légèrement floutée ; l'agrandissement par le GPU achève le flou, pour un
/// coût négligeable.
const BLUR_DOWNSCALE: u32 = 8;

/// Glisser-déposer de fichiers sur une surface.
#[derive(Debug, Clone)]
pub enum DropEvent {
    /// Un fichier survole la surface (le compositeur dit lequel).
    Hover(PathBuf),
    Left,
    File(PathBuf),
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Msg {
    Control(control::Command),
    Hypr(hypr::Update),
    /// État périodique du démon d'index (loupe du dock, page Réglages).
    IndexStatus(Option<crate::ui::plugins::index::StatusView>),
    Apps(Vec<AppInfo>),
    ClassIcons(u64, Vec<(String, Option<PathBuf>)>),
    FocusWindow(String),
    OpenPanel,
    /// Message venu d'un clic sur un écran (dock, barre) : ce qu'il ouvre
    /// s'ouvre sur cet écran.
    On(String, Box<Msg>),
    Panel(PanelMsg),
    /// Options de Hyprland (rendu unique, `hyprset.rs`).
    HyprSet(hyprset::Msg),
    /// Courbes d'animation (paquet Animations, onglet Courbes).
    Curves(curves::Msg),
    /// Tiroir de l'assistant (LYRA, protocole serve).
    Chat(chat::ChatMsg),
    SettingsLoaded(u64, DeskSettings),
    /// Réponse du moteur de thème : palette du pack actif (MLG-231).
    ThemeEngine(engine::Outcome),
    /// Le moteur de thème a changé hors du démon.
    ThemeEngineChanged,
    /// Barre : aller au workspace (écran, nom).
    BarWorkspace(String, String),
    /// Barre : molette sur les workspaces (écran, ±1).
    BarScroll(String, i32),
    /// Barre : rangement des fenêtres (`dwindle`, `master`…).
    SetLayout(String),
    /// Workspaces d'un écran : combien, dans quel univers (le reste demeure).
    SetSpace(crate::univers::Space),
    /// Tous les workspaces de cet écran à la fois (Kinesis).
    Atlas,
    BarAnchor(Id, String, iced::Rectangle),
    ConvexFrameReady(Id),
    /// Coins actifs (MLG-364).
    Corner(plugins::desktop::corners::CMsg),
    ConvexHover(String, convex::Part, bool),
    ConvexHide(String, convex::Part, u64),
    /// Bande de réveil du dock convexe : entrée (true) ou sortie.
    ConvexWake(String, bool),
    ConvexClose(String, convex::Part),
    PopoverShown(Id),
    MotionSettled,
    /// Barre : modules cachés par le débordement, largeur pleine mesurée, et
    /// étendue horizontale `(début, fin)` de chaque zone — coordonnées du
    /// contenu de la barre, pour peindre pilules et niches derrière elles.
    /// `(0.0, 0.0)` : zone vide.
    BarLayout(Id, Vec<usize>, u32, [(f32, f32); 3]),
    /// Pointeur sur une barre masquée hors survol (MLG-277).
    BarReveal(Id, bool),
    /// Délai écoulé : montrer ou masquer la barre (génération du survol).
    BarRevealApply(Id, u64, bool),
    /// La barre parue tient le clavier : son premier module prend le focus (HIG ENT-02).
    BarFocusFirst(Id),
    /// Région de saisie de la capsule Island ; les côtés restent traversants.
    BarIslandInput(Id, iced::Rectangle),
    ControlToggle(String),
    ControlToggled(u64, String, Result<(), String>),
    VolumeMute,
    VolumeStep(i32),
    VolumeSet(f32),
    VolumeValue(Option<(f32, bool)>),
    /// Réglages ouverts : glisser un module de la barre (zone, rang).
    BarDragStart(usize, usize),
    /// Survol pendant le glisser : place d'insertion (zone, rang).
    BarDragOver(usize, usize),
    /// Sortie d'une zone de dépôt (barre ou liste des réglages).
    BarDragLeave(usize),
    BarDragCancel,
    /// Relâché : le module va à la place survolée.
    BarDragEnd,
    /// Luminosité relue (rétroéclairage, écrans DDC/CI).
    LightValue(bar::Light),
    /// Molette sur le module : pas en pour cent.
    LightStep(bar::LightTarget, i32),
    /// Curseur déplacé (affichage seulement).
    LightSet(bar::LightTarget, f32),
    /// Curseur relâché : la valeur s'applique.
    LightApply(bar::LightTarget),
    /// Micro coupé ou rétabli.
    MicMute,
    MicSet(f32),
    /// Choisit la sortie ou l'entrée par défaut (id PipeWire).
    AudioDefault(u32),
    AudioValue(bar::Audio),
    /// Ouvre l'assistant IA (LYRA), sans changer le mode du bureau.
    OpenAssistant,
    /// Demande à LYRA (titre de la conversation, texte) : régler un conflit.
    AskLyra(String, String),
    /// Lanceur : survol d'une entrée (écran, clé, contenu de la bulle), ou sortie.
    LauncherHover(Option<(String, String, plugins::dock::PopupContent, usize)>),
    /// Position relative dans le dock (écran, rang continu), ou sortie du dock.
    LauncherPointer(String, Option<f32>),
    LauncherAnchor(String, String, iced::Rectangle),
    LauncherShown(String),
    LauncherPopupOpen(u64),
    LauncherPopupMeasured(Id, f32),
    LauncherPopupShown(Id),
    LauncherLaunchExpired(String, Instant),
    LauncherResolved(String, Instant, String),
    /// La commande a été envoyée (`Ok`), ou Hyprland l'a refusée : la cause.
    LauncherDispatched(String, Instant, Result<(), String>),
    /// Fin du délai de fermeture de la bulle (jeton du survol).
    LauncherPopupClose(u64),
    LauncherPopupHover(bool),
    /// Fenêtre choisie dans la bulle d'une application regroupée.
    LauncherPick(String),
    /// Lanceur : lance une application épinglée (id `.desktop`).
    LauncherLaunch(String),
    /// Lanceur : application regroupée (écran, classe), fenêtre suivante.
    LauncherApp(String, String),
    /// Case du dock activée (clic ou Entrée) : le dock rend le clavier,
    /// puis l'action de la case.
    LauncherActivate(Box<Msg>),
    /// Écrans détectés (désactivés compris).
    Screens(Vec<crate::screens::Screen>),
    /// Seconde écoulée pendant qu'un changement d'écrans attend confirmation.
    ScreensTick,
    /// Ouvre (ou referme) un menu sous un module de la barre : (barre, clé du module, contenu).
    OpenPopover(Id, String, popover::Request),
    PopoverReady(u64, Id, String, popover::Kind),
    ClosePopover,
    PopoverMeasured(Id, f32),
    DashboardSample(Id, Box<popover::continuity::Sample>),
    /// Géométrie des fenêtres relue (MLG-338) : le glissé d'une fenêtre
    /// flottante n'émet aucun événement de Hyprland.
    WindowGeos(Vec<hypr::WindowGeo>),
    DashboardCommand(control::Command),
    Popover(popover::PMsg),
    /// Appelle une fonction Lua d'un widget (on_click, on_scroll) puis le relève.
    LuaCall(String, usize, Option<i64>),
    /// Relève un widget tout de suite.
    Repoll(String),
    IconResolved(u64, String, Option<PathBuf>),
    TrayItems(Vec<crate::tray::TrayItem>),
    /// (barre, bus, chemin, secondaire)
    TrayActivate(Id, String, String, bool),
    /// Raccourcis installés : conflits (raccourci, action déjà liée) et raccourcis universels.
    KeysInstalled(Result<hypr::KeyReport, String>),
    ConfigChanged,
    ConfigLoaded(Result<Arc<Config>, String>),
    /// Génération, icônes du bureau, puis icônes des commandes média.
    IconsResolved(u64, Vec<launch::Resolved>, Vec<Option<PathBuf>>),
    /// Fond décodé, ou l'erreur et l'état du fichier au début de la lecture.
    WallLoaded(WallKey, Result<DecodedWall, (String, WallStamp)>),
    /// Capture de l'écran sous une surface (menu, Réglages) : le fond de sa
    /// lentille (MLG-275).
    Behind(Id, Option<Arc<behind::Behind>>),
    /// Trame suivante d'un fond vidéo (boucle ffmpeg, par clé de fond).
    VideoFrame(WallKey, crate::video::Frame),
    Rotate,
    /// L'affichage à l'écran (OSD) s'efface-t-il ?
    OsdTick,
    /// Le temps de la carte des workspaces est passé (numéro du changement).
    SpaceMapEnd(u64),
    /// Temps d'écran (MLG-482) : la session devient inactive ou reprend
    /// (`ext-idle-notify-v1`).
    ScreenIdle(bool),
    /// Temps d'écran : relevé régulier (comptes, rappels, enregistrement).
    ScreenTick,
    /// Temps d'écran : réglages, enregistrement, jour lu sur le disque.
    ScreenTimeInit(
        crate::screentime::Prefs,
        bool,
        chrono::NaiveDate,
        crate::screentime::Day,
    ),
    /// Trousseau myMFA : état, demandes de déverrouillage, carte.
    Mymfa(mymfa::MMsg),
    /// Panorama des écrans bandeau (MLG-164).
    Panorama(panorama::PMsg),
    MymfaF(mymfa_fenetre::FMsg),
    /// Bulles de notifications.
    Toasts(toasts::TMsg),
    /// Fenêtre de détail d'un problème.
    Problem(problem::PrMsg),
    /// Conflits de raccourcis posés en question (MLG-209).
    KeyConflict(key_conflict::KcMsg),
    /// Assistant de configuration.
    Wizard(wizard::WMsg),
    /// Lanceur avec recherche.
    Search(search::SMsg),
    /// Clic droit sur un widget (Réglages ouverts).
    WidgetContext(Id, String),
    IconMenu(context::CMsg),
    /// Clic droit dans un champ de saisie : surface, sélection à copier,
    /// saisie permise (MLG-309).
    EditMenu(Id, bool, bool),
    /// Clic droit sur un bouton du dock : écran, clé du bouton (MLG-307).
    DockMenu(String, String),
    /// Clic droit sur une application de la grille du Lanceur (MLG-308).
    GridMenu(String),
    Switcher(switcher::SwMsg),
    /// Boîte « Forcer à quitter » (HIG ENT-10).
    ForceQuit(force_quit::FqMsg),
    /// Carte des îlots (MLG-894).
    Islands(islands::IslMsg),
    /// Coup d'œil sur un fichier (MLG-362).
    QuickLook(quicklook::QlMsg),
    /// Répétition d'Entrée maintenue : sans effet dans la boîte « Forcer à
    /// quitter », un appui ordinaire partout ailleurs.
    EnterRepeat(Id),
    /// Écran « Espaces de travail » (organisation des fenêtres).
    Overview(overview::OMsg),
    /// Exposé : les fenêtres de l'espace en vignettes (MLG-363).
    Expose(expose::ExMsg),
    /// Ouvre l'écran « Espaces de travail » depuis un menu de la barre.
    BarOrganize,
    /// Calendrier : mois suivant (+1), précédent (-1), en cours (0).
    CalendarMonth(i32),
    /// Registrar du menu global (MLG-367) : nom pris, inscription changée…
    GlobalMenu(crate::globalmenu::Notice),
    /// Menu exporté par l'application active, relu (MLG-367).
    GlobalMenuRead(Option<crate::globalmenu::Menu>),
    /// `input:follow_mouse` relu (MLG-418).
    FollowMouse(Option<i64>),
    /// Menu du tray relu pendant qu'il est ouvert (clé du popover, entrées).
    MenuRefreshed(String, Vec<config::MenuEntry>),
    /// Touches de modification (relâcher Alt valide le sélecteur de fenêtres).
    Modifiers(keyboard::Modifiers),
    Frame,
    Poll,
    WidgetValue(u64, String, widgets::Value),
    Resized(Id, Size),
    Closed(Id),
    Cursor(Id, Point),
    /// Glisser-déposer de fichiers sur une surface (survol, sortie, dépôt).
    Drop(Id, DropEvent),
    Released,
    Key(Id, keyboard::Key),
    /// Une surface a perdu le clavier (le dock ouvert au clavier le rend).
    KeyboardLeft(Id),
    /// Le bureau : icônes, fond, fantômes (`desktop`).
    Desk(desktop::DMsg),
    /// Fenêtre glissée par sa barre de titre : trame, puis pointeur relevé
    /// (MLG-634).
    SnapDragTick,
    SnapDragAt(Option<(f32, f32)>),
    /// Clic sur un widget, réglages ouverts : sélection et début de glissé.
    WidgetPress(Id, String),
    /// Clic sur le fond d'un widget, réglages fermés : son contenu lié
    /// s'ouvre (HIG SYS-10).
    WidgetOpen(String),
    Hover(String, bool),
    Launch(usize),
    Media(String, &'static str),
    /// Plein écran ajusté aux tiroirs : fenêtres retenues en plus, relâchées.
    DrawerFullscreen(Vec<String>, Vec<String>),
    /// Fenêtres flottantes retenues hors des tiroirs (`hypr::fit_drawer_floats`).
    DrawerFloats(hypr::FloatHeld),
    /// Pack d'icônes SmartUI recolorisé à l'accent du thème : icônes à
    /// relire, `desktop.json` à republier (HyprFiles).
    PackRecolored,
    Noop,
    /// Le lecteur d'écran active un nœud (`DoAction`, HIG ACC-01) : sa clé.
    A11yAction(String),
}

/// Pulsation d'une action en cours, `secs` après son début : de 1 à 0,35 et
/// retour, en 1,2 s ; une variation d'opacité, sans mouvement (HIG SYS-07).
fn pulse(secs: f32) -> f32 {
    0.675 + 0.325 * (secs * std::f32::consts::TAU / 1.2).cos()
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Fade {
    from: f32,
    to: f32,
    start: Instant,
    dur: Duration,
}

impl Fade {
    fn value(&self, now: Instant) -> f32 {
        if self.dur.is_zero() {
            return self.to;
        }
        let p = (now.saturating_duration_since(self.start).as_secs_f32() / self.dur.as_secs_f32())
            .clamp(0.0, 1.0);
        // Courbe du thème (MLG-271), ease-out cubique sans thème.
        let e = tokens::ease(p);
        self.from + (self.to - self.from) * e
    }
    fn done(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) >= self.dur
    }
    /// Il restait du mouvement à dessiner à la trame `last` : l'arrivée d'un
    /// fondu fini depuis compte, sinon il se figerait juste avant.
    fn moved_since(&self, last: Option<Instant>) -> bool {
        last.is_none_or(|t| self.start + self.dur >= t)
    }
}

/// Ce qu'un écran affiche comme fond : une image décodée ou un aplat.
#[derive(Debug, Clone, PartialEq)]
enum Wall {
    Image(WallKey),
    Color(Rgba),
}

#[derive(Debug)]
struct Shown {
    current: Wall,
    prev: Option<Wall>,
    since: Instant,
}

#[derive(Debug)]
struct Rot {
    files: Vec<PathBuf>,
    idx: usize,
    next: Instant,
}

/// Plus grande taille d'une icône d'application du lanceur (grille 60,
/// suggestions 64), en pixels logiques (HIG ICO-01).
const LAUNCHER_ICON_MAX: f32 = 64.0;

/// Nom nu d'une icône que le jeu de hyprdesk dessine, quand `want_icon` la
/// prend dans le jeu plutôt que dans le thème : symbolique ou propre à
/// hyprdesk, même demandée comme icône d'application.
fn builtin_glyph(name: &str) -> Option<&str> {
    let bare = name.strip_prefix(APP_ICON_KEY).unwrap_or(name);
    let symbolic = bare.ends_with("-symbolic") || bare.starts_with("hyprdesk-");
    (symbolic && icons::get(bare).is_some()).then_some(bare)
}

/// Taille en pixels réels à chercher dans le thème : la taille affichée à
/// l'échelle entière de l'écran (HIG ICO-01).
pub(in crate::ui) fn icon_px(display: f32, scale: u16) -> u16 {
    (display.max(1.0) * f32::from(scale.max(1)))
        .ceil()
        .min(1024.0) as u16
}

/// Échelle entière des icônes : la plus haute des écrans, arrondie au-dessus
/// (1,6 donne 2), bornée à 1..=3.
fn icon_scale_of(scales: impl Iterator<Item = f64>) -> u16 {
    scales
        .filter(|s| s.is_finite())
        .fold(1.0_f64, f64::max)
        .ceil()
        .clamp(1.0, 3.0) as u16
}

/// Préfixe des icônes nommées demandées comme icônes d'application
/// (`App::app_icon_key`, HIG ICO-04).
const APP_ICON_KEY: &str = "app:";

#[derive(Debug, Clone, Copy)]
enum IconImg {
    None,
    Raster(usize),
    Vector(usize),
}

/// Widget glissé à la souris, réglages ouverts.
#[derive(Debug)]
struct WidgetDrag {
    win: Id,
    id: String,
    start: Point,
    from: config::Placement,
    moved: bool,
}

/// Glisser d'un module de barre : (zone, rang) d'origine, place survolée.
type BarDrag = ((usize, usize), Option<(usize, usize)>);

pub struct App {
    lua: LuaHandle,
    config_path: PathBuf,
    cfg: Arc<Config>,
    config_error: Option<String>,
    font: Font,
    monitors: Vec<Monitor>,
    /// Surface → nom d'écran.
    surfaces: HashMap<Id, String>,
    sizes: HashMap<Id, Size>,
    visible: bool,
    /// Surfaces dont le contenu de bureau est actif.
    raised: HashSet<Id>,
    fade: Option<Fade>,
    panel_fade: Option<Fade>,
    hover_fades: HashMap<String, Fade>,
    /// Dernière trame d'animation traitée ([`Self::frame_damage`]).
    last_frame: Option<Instant>,
    walls: HashMap<WallKey, image::Handle>,
    /// Trame courante des fonds vidéo, en bandes (voir `video::Tiles` : sans
    /// elles, le fond clignote).
    video_walls: HashMap<WallKey, crate::video::Tiles>,
    loading: HashSet<WallKey>,
    /// Fonds illisibles, avec l'état du fichier à l'échec : ni relus ni
    /// annoncés de nouveau tant qu'il n'a pas changé (MLG-638).
    wall_failed: HashMap<PathBuf, WallStamp>,
    shown: HashMap<String, Shown>,
    /// Capture sous la surface ouverte qui en a demandé une (MLG-275).
    behind: Option<(Id, Arc<behind::Behind>)>,
    rot: HashMap<usize, Rot>,
    /// Voir `UI_ICONS`.
    ui_imgs: Vec<IconImg>,
    rasters: Vec<image::Handle>,
    /// Images matricielles qui sont des icônes d'application : rendues au
    /// masque unique (HIG ICO-04).
    app_rasters: HashSet<usize>,
    /// Échelle des icônes au dernier chargement : un écran d'une autre
    /// échelle les fait relire (HIG ICO-01).
    icon_scale_seen: u16,
    /// Apparence des icônes d'application au dernier chargement : un
    /// réglage, une variante ou un accent changés les font relire (HIG
    /// ICO-10).
    icon_appearance_seen: icons::Appearance,
    /// Variante du pack actif (`dark` ou `light`), connue à la première
    /// réponse du moteur de thème.
    theme_variant: Option<String>,
    vectors: Vec<svg::Handle>,
    icons_gen: u64,
    values: HashMap<String, widgets::Value>,
    last_poll: HashMap<String, Instant>,
    pending_widgets: HashSet<String>,
    widget_generation: u64,
    layout: Layout,
    /// Le bureau : icônes, sélection, glissés (`desktop`).
    desk: desktop::State,
    /// Fenêtre glissée par sa barre de titre, et la zone qu'elle vise.
    snap_drag: Option<plugins::desktop::SnapDrag>,
    /// Hyprbars chargé par hyprdesk (plein bureau, option `hyprbars`).
    hyprbars_on: bool,
    /// Style de ses boutons ; inconnu s'il était déjà chargé au démarrage.
    hyprbars_look: Option<crate::window_profile::Style>,
    /// Focus et bords posés dans Hyprland en plein bureau (`desktop_focus`) :
    /// vide quand ses valeurs sont en place.
    focus_applied: crate::desktop_focus::Values,
    cursor: HashMap<Id, Point>,
    wdrag: Option<WidgetDrag>,
    /// Réglages de l'écran ⚙ (relus depuis settings.lua seul).
    settings: DeskSettings,
    settings_revision: Arc<std::sync::atomic::AtomicU64>,
    panel: Option<Panel>,
    /// Tiroir de l'assistant ; `chat_session` relance le moteur à chaque ouverture.
    chat: Option<chat::ChatPanel>,
    chat_session: u64,
    /// Onglet choisi dans chaque paquet de réglages (retenu d'une ouverture à l'autre).
    subtabs: HashMap<&'static str, &'static str>,
    /// Sections avancées dépliées dans les Réglages, par leur clé (HIG LAY-01).
    adv_open: std::collections::HashSet<String>,
    /// Endroits avancés affichés en configuration de base : modifiés (`true`)
    /// ou atteints par la recherche, un lien (`plugins::avance`, MLG-620).
    adv_shown: std::collections::HashMap<plugins::avance::Place, bool>,
    /// Dernier paquet consulté dans le tiroir des réglages : c'est sur lui
    /// que le tiroir rouvre (HIG PAT-09).
    panel_tab: &'static str,
    /// Volets ouverts dernièrement, le plus récent d'abord (accueils des
    /// dispositions des Réglages, MLG-616) ; le temps de la session.
    reglages_recents: Vec<&'static str>,
    /// Dock survolé par une application qu'il peut épingler (HIG DAT-04) :
    /// sa surface et l'application.
    dock_drop: Option<(Id, String)>,
    /// Dernier retrait du bureau ou du dock, que sa bulle peut annuler (HIG
    /// PAT-12).
    shell_undo: Option<context::ShellUndo>,
    /// Applications installées (liste des raccourcis, icônes des fenêtres).
    apps: Arc<Vec<AppInfo>>,
    clients: Vec<Client>,
    /// Icône par classe de fenêtre ; invalidées avec `icons_gen`.
    class_imgs: HashMap<String, IconImg>,
    class_pending: HashSet<String>,
    theme: iced::Theme,
    /// Raccourcis : conflits, pris à hyprland.lua, laissés (`crate::keymap`).
    key_report: crate::keymap::Report,
    /// La submap « hyprdesk » est active (raccourcis de Hyprland suspendus).
    in_submap: bool,
    /// Surfaces passées au-dessus des fenêtres (mode verre seulement).
    /// Fenêtres mises de côté pendant que le bureau est affiché.
    windows: crate::windows::WindowManager,
    /// Fenêtres ouvertes pendant la session bureau : le bureau les contient.
    session_windows: HashSet<String>,
    /// Programme lancé du plein bureau : sa fenêtre passe devant.
    launch_front: launch_front::LaunchFront,
    /// Parmi elles, celles OUVERTES sur le bureau (pas celles qu'on y a
    /// ramenées) : flottantes, elles suivent le bureau quand il est masqué
    /// (`hypr::DESK`) et reviennent avec lui.
    desk_windows: HashSet<String>,
    /// Affichage à l'écran des touches de volume et de luminosité.
    osd: Option<osd::Osd>,
    /// Carte des workspaces, le temps d'un changement.
    space_map: Option<space_map::SpaceMap>,
    /// Carte d'authentification polkit ouverte.
    polkit: Option<polkit::Dialog>,
    /// Trousseau myMFA : état connu, carte de déverrouillage ouverte.
    pub(crate) mfa: crate::mymfa::State,
    mfa_dialog: Option<mymfa::Dialog>,
    /// Panorama : surfaces, pages, propositions (MLG-164).
    panorama: panorama::State,
    mfa_fenetre: Option<mymfa_fenetre::Fenetre>,
    /// Accueil myMFA de l'ouverture de session (création du coffre, ou
    /// dernière saisie avant le sceau) encore à faire ; démarrage du démon.
    mfa_greet: Option<std::time::Instant>,
    /// Bulles de notifications (si hyprdesk tient le nom du démon).
    toasts: toasts::Toasts,
    /// Problème affiché (sans assistant pour le prendre).
    problem: Option<problem::Problem>,
    /// Origines des problèmes tus jusqu'à la fin de la session (HIG PRES-13).
    problem_muted: std::collections::HashSet<String>,
    /// Conflits de raccourcis en question (installation, remise à zéro).
    key_conflict: Option<key_conflict::KeyConflict>,
    /// « Plus tard » : la question ne revient qu'au prochain démarrage.
    key_conflict_later: bool,
    /// Fenêtre de la visite guidée (au-dessus de tout), pendant la visite.
    tour_win: Option<Id>,
    /// Assistant de configuration ouvert.
    wizard: Option<wizard::Wizard>,
    /// Astuces (HIG DAT-07) : montrées, fonctions servies ; `None` en aperçu.
    tips: Option<crate::tips::State>,
    /// Lanceur avec recherche ouvert.
    search: Option<search::Search>,
    /// État du démon d'index (loupe du dock : pastille et bulle).
    index_status: Option<crate::ui::plugins::index::StatusView>,
    /// Calendrier du popover : mois affiché, relatif au mois en cours.
    cal_months: i32,
    /// Sélecteur de fenêtres (Alt+Tab) ouvert.
    switcher: Option<switcher::Switcher>,
    /// Boîte « Forcer à quitter » ouverte (HIG ENT-10).
    force_quit: Option<force_quit::ForceQuit>,
    /// Carte des îlots (`hyprdesk islands`, MLG-894), si ouverte.
    islands: Option<islands::Islands>,
    /// Coup d'œil ouvert (MLG-362).
    quicklook: Option<quicklook::QuickLook>,
    /// Écran « Espaces de travail » ouvert (organisation des fenêtres).
    overview: Option<overview::Overview>,
    /// Exposé ouvert (MLG-363).
    expose: Option<expose::Expose>,
    /// Coins actifs (MLG-364) : leurs surfaces et leur survol.
    corners: plugins::desktop::corners::Corners,
    /// Menu contextuel d'une icône du bureau ouvert.
    icon_menu: Option<context::IconMenu>,
    /// Surfaces de la barre native.
    bar_surfaces: HashMap<Id, bar::BarSurface>,
    convex_frames: HashMap<Id, String>,
    convex_runtime: convex::Runtime,
    bar_anchors: HashMap<(Id, String), iced::Rectangle>,
    control_actions: HashMap<String, Option<String>>,
    /// Début de l'action en cours d'une commande à bascule : sa pulsation
    /// en part (HIG SYS-07).
    control_since: HashMap<String, Instant>,
    bar_hidden: HashMap<Id, Vec<usize>>,
    bar_full_width: HashMap<Id, u32>,
    /// Barres trop pleines pour un bouton par rangement : celui en cours
    /// reste seul. Vaut jusqu'à la relecture de la configuration.
    bar_layouts_folded: HashSet<Id>,
    /// Barres recréées par-dessus un plein écran (HIG PAT-03).
    bar_over_fullscreen: HashSet<Id>,
    /// Barres masquées hors survol : montrée, génération du dernier survol.
    bar_reveal: HashMap<Id, (bool, u64)>,
    /// Étendues mesurées des zones de chaque barre (voir `Msg::BarLayout`) :
    /// le fond de zones d'un style (pilules, niches) s'y peint derrière.
    bar_zone_extents: HashMap<Id, [(f32, f32); 3]>,
    /// Poses de démonstration, jamais activées par le démon de session.
    bar_preview: Option<(usize, bool)>,
    workspaces: Vec<hypr::Workspace>,
    /// Fenêtres avec géométrie : minimaps de l'écran d'organisation et des
    /// miniatures du sélecteur de la barre.
    ws_geos: Vec<hypr::WindowGeo>,
    /// Workspaces où une fenêtre est en vrai plein écran (HIG PAT-01).
    fullscreen_spaces: HashSet<String>,
    /// Géométrie des fenêtres, à chaque relecture des fenêtres : une surface
    /// de verre ne peint le fond d'écran sous elle que si aucune fenêtre n'y
    /// passe (MLG-338).
    window_geos: Vec<hypr::WindowGeo>,
    /// Dernière relecture de ces géométries (rappel périodique).
    ws_geos_at: Option<Instant>,
    /// Fenêtres marquées urgentes par Hyprland (adresses) ; une fenêtre
    /// redevient visible ou ferme, elle sort de là.
    urgent: HashSet<String>,
    active_window: Option<(String, String)>,
    /// Temps d'écran : le relevé du démon (MLG-482).
    pub(crate) screentime: crate::screentime::Tracker,
    /// Heure du dernier ménage (corbeille, vieux jours du temps d'écran).
    chores_at: Option<(chrono::NaiveDate, u32)>,
    /// Menu global (MLG-367) : la table du registrar tenu par le démon
    /// (réglage `bar.global_menu`), le menu exporté par l'application
    /// active, le programme qui tient le registrar à la place de hyprdesk.
    global_registry: Option<crate::globalmenu::Shared>,
    global_menu: Option<crate::globalmenu::Menu>,
    global_taken: Option<crate::globalmenu::Owner>,
    /// `input:follow_mouse` en vigueur (MLG-418) : le menu global
    /// automatique n'est actif que si le focus ne suit pas la souris.
    follow_mouse: Option<i64>,
    /// Arbre d'accessibilité de la page des Réglages (HIG ACC-01) : ouvert
    /// le temps d'un dessin de la page pour l'arbre, ses primitives y
    /// déposent leurs nœuds ; fermé (`None`) pendant le dessin de l'écran.
    a11y_collect: std::cell::RefCell<Option<accessible::Collect>>,
    volume: Option<(f32, bool)>,
    /// Écrans éteints à la main (`hyprdesk screens-off`) : volume de départ
    /// (encore inconnu : `None`) ; un volume différent les rallume.
    screens_off: Option<Option<(f32, bool)>>,
    /// Touches de modification tenues (Maj + Tab : champ précédent).
    mods: keyboard::Modifiers,
    /// Module de barre en cours de déplacement : (zone, rang) d'origine, et
    /// place d'insertion survolée.
    bar_drag: Option<BarDrag>,

    /// Module Luminosité ; dernière relecture des écrans DDC/CI (lente).
    light: bar::Light,
    light_ddc_at: Option<Instant>,
    /// Micro et périphériques audio (menu Son).
    audio: bar::Audio,
    /// Mode du bureau de chaque workspace (absent : no-desktop), mémorisé
    /// d'une session à l'autre (`layout.toml`, hors aperçu).
    ws_modes: HashMap<String, DesktopMode>,
    persist_modes: bool,
    /// Mode appliqué à chaque écran, et workspace qu'il affichait alors.
    applied: HashMap<String, (DesktopMode, String)>,
    /// Fenêtres étiquetées sans barre Hyprbars (écrans hors plein bureau).
    nobar: HashSet<String>,
    /// Marges posées dans Hyprland pour dégager les contrôles du bureau, par
    /// écran (haut, droite, bas, gauche) : vide hors du bureau avec les fenêtres.
    window_gaps: Vec<(String, [i32; 4])>,
    /// Fenêtres en plein écran ramenées à la zone hors des tiroirs (agrandies
    /// pour Hyprland, plein écran pour l'application) : rendues à la fermeture.
    fs_held: HashSet<String>,
    /// Fenêtres flottantes décalées hors d'un tiroir, à remettre en place.
    float_held: hypr::FloatHeld,
    /// Écran du clic en cours de traitement (`Msg::On`).
    click_monitor: Option<String>,
    /// Règle Hyprland posée pour LYRA (rectangle du tiroir), si elle l'est.
    lyra_rule: Option<(i32, i32, i32, i32)>,
    /// Cartes d'identification des écrans (surface, « numéro\nnom\nmodèle »).
    identify: Vec<(Id, String)>,
    /// Tables gamma des écrans (Réglages → Couleurs des écrans).
    gamma: crate::colors::Gamma,
    /// Réglages de couleur envoyés en dernier (None : rien encore).
    colors_applied: Option<crate::colors::Wanted>,
    /// Mire plein écran sur tous les écrans.
    color_test: plugins::colors::ColorTest,
    /// Accord de deux écrans en cours.
    accord: Option<plugins::screens::accord::Accord>,
    /// Assistant de Réglages → Fenêtres → Style.
    fenetres_assistant: Option<plugins::windows::assistant::Assistant>,
    identify_gen: u64,
    /// Surfaces du lanceur, une par écran où le bureau est affiché.
    launcher_surfaces: HashMap<Id, plugins::dock::LauncherSurface>,
    launcher_runtime: plugins::dock::Runtime,
    /// Barre qui tient le clavier (raccourci `keys.focus_bar`, HIG ENT-02).
    bar_keyboard: Option<Id>,
    /// Bulle du lanceur (nom d'une entrée, ou fenêtres d'une application).
    launcher_popup: Option<plugins::dock::Popup>,
    launcher_popup_token: u64,
    launcher_popup_hover: bool,
    /// Écrans tels que Hyprland les voit, pour l'onglet Écrans.
    screens: Vec<crate::screens::Screen>,
    /// Changement d'écrans appliqué mais pas confirmé : disposition d'avant
    /// et échéance du retour automatique.
    screens_pending: Option<(Vec<crate::screens::Screen>, Instant)>,
    /// Ce que le compositeur a refusé des derniers réglages, avec ses raisons.
    refus: Option<String>,
    popover: Option<popover::Popover>,
    menu_request: u64,
    /// Icônes du thème par nom (symboliques teintées), résolues à la demande.
    named_icons: HashMap<String, IconImg>,
    named_pending: HashSet<String>,
    tray: Vec<crate::tray::TrayItem>,
    /// Images fournies par les applications de la zone de notification : clé → (empreinte, image).
    tray_imgs: HashMap<String, (u64, image::Handle)>,
    /// Police de l'interface (barre, menus) : celle de la config, sinon Mindlog.
    ui_family: &'static str,
    /// Heures affichées au dernier relevé (`clock_signature`) : un `Poll`
    /// ne redessine que si elles ont changé (MLG-131).
    last_clock: String,
    /// Session verrouillée (`hyprdesk lock` tourne) : relevé à chaque `Poll`.
    locked: bool,
    /// Saisies en cours des options de Hyprland (couleurs, côtés, texte).
    opt_drafts: HashMap<String, String>,
    /// Saisies refusées : chemin → message.
    opt_errors: HashMap<String, String>,
    /// Sélecteur de couleur ouvert : option (magasin, chemin) et rang de sa
    /// couleur dans un dégradé (HIG SEL-02).
    opt_picker: Option<(hyprset::Store, String, usize, color_picker::Picker)>,
    /// Valeurs en vigueur des options `hypr` (`hl.get_config`).
    hypr_current: std::collections::BTreeMap<String, String>,
    /// Ce que définit hyprland.lua (lignes, valeurs), relu à l'ouverture
    /// des Réglages.
    hypr_source: Option<Arc<crate::hyprsrc::Source>>,
    /// Aperçu ou essais : rien n'est écrit dans les fichiers de Hyprland.
    preview: bool,
    /// Programme des Réglages (`reglages.rs`, MLG-797) : l'interface seule. Le
    /// bureau, à part, tient la session et applique ce qui est enregistré.
    fenetre: bool,
    /// Programme des Réglages, bureau arrêté.
    sans_bureau: bool,
    /// `settings.lua` a été lu : `settings` en vient, il peut être récrit.
    reglages_lus: bool,
    /// Nom de la courbe d'animation en cours de création.
    curve_name: String,
    /// Première synchronisation avec le moteur de thème faite.
    engine_synced: bool,
    /// Watcher de la zone de notification : nom demandé, hôte annoncé
    /// (MLG-440).
    tray_suivi: crate::tray::Suivi,
}

/// Surfaces qu'un message peut changer (MLG-131, `iced_layershell::damage`) :
/// par défaut toutes ; les messages fréquents qui ne changent rien, ou qu'une
/// surface, le disent.
enum Damage {
    All,
    None,
    Only(Vec<Id>),
}

/// Premier démarrage (posé par main) : l'assistant de configuration s'ouvre
/// une fois l'interface prête (la visite guidée reste proposée ensuite).
pub static OPEN_WIZARD_AT_START: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn run(config_path: PathBuf) -> Result<(), iced_layershell::Error> {
    // Fichiers lâchés par une application Flatpak (MLG-643) : ses chemins ne
    // s'ouvrent pas ici, le portail donne les vrais.
    iced_layershell::reexport::set_dnd_portal(hyprdesk_dnd::portal_files);
    daemon(
        move || App::boot(config_path.clone()),
        || NAMESPACE.to_string(),
        App::update,
        App::view,
    )
    .subscription(App::subscription)
    // Fils d'exécution réglés (Réglages → Performance), pas un par cœur.
    .executor::<crate::render::Executor>()
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .theme(|app: &App, _| Some(app.theme.clone()))
    // Titre des fenêtres ordinaires (xdg) ; les surfaces layer-shell n'en ont pas.
    .title(|app: &App, id| {
        app.panorama_title(id)
            .or_else(|| app.quicklook_title(id))
            .or_else(|| app.problem_title(id))
    })
    .settings(Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
}

// ---------------------------------------------------------------------------
// Petits utilitaires

fn color(c: Rgba, alpha: f32) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, (c.3 as f32 / 255.0) * alpha.clamp(0.0, 1.0))
}

fn index_of<T>(slice: &[T], item: &T) -> usize {
    (item as *const T as usize - slice.as_ptr() as usize) / std::mem::size_of::<T>().max(1)
}

fn intern_font(name: &str) -> &'static str {
    static FONTS: std::sync::LazyLock<std::sync::Mutex<HashMap<String, &'static str>>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));
    let mut fonts = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    fonts
        .entry(name.to_string())
        .or_insert_with(|| Box::leak(name.to_string().into_boxed_str()))
}

fn chrono_locale() -> chrono::Locale {
    crate::i18n::chrono_locale()
}

/// Formats d'heure affichés depuis le démarrage (`format_now`) : leur texte
/// dit si l'horloge a changé depuis le dernier dessin.
static CLOCK_FORMATS: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Date formatée sans paniquer sur un format invalide.
fn format_now(fmt: &str) -> String {
    if let Ok(mut f) = CLOCK_FORMATS.lock()
        && !f.contains(fmt)
    {
        f.insert(fmt.to_string());
    }
    format_raw(fmt)
}

fn format_raw(fmt: &str) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    // Heure sur 12 ou 24 heures (Réglages → Langue et région, MLG-469).
    let now = Local::now();
    let fmt = crate::region::clock_format(fmt, now.hour(), chrono_locale());
    if write!(s, "{}", now.format_localized(&fmt, chrono_locale())).is_err() {
        return format!("format invalide : {fmt}");
    }
    s
}

/// Texte de toutes les heures affichées : change à la minute pour `%H:%M`,
/// à la seconde si un format en montre.
fn clock_signature() -> String {
    let formats: Vec<String> = CLOCK_FORMATS
        .lock()
        .map(|f| f.iter().cloned().collect())
        .unwrap_or_default();
    formats
        .iter()
        .map(|f| format_raw(f))
        .collect::<Vec<_>>()
        .join("\u{1}")
}

/// Images (et vidéos si `videos`) d'un dossier de fonds, triées.
fn list_images(dir: &std::path::Path, videos: bool) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        matches!(e.to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp")
                            || (videos && crate::video::is_video(p))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Décode et met à l'échelle une image de fond (hors thread UI).
#[derive(Debug, Clone)]
pub struct DecodedWall {
    handle: image::Handle,
    backdrop: plugins::dock::Backdrop,
}

fn decode_wall(key: &WallKey) -> Result<DecodedWall, String> {
    let (path, w, h, fit, blur, span, _canvas) = key;
    let img = ::image::open(path).map_err(|e| format!("{} : {e}", path.display()))?;
    // Scène étalée : la part de cet écran, à sa taille (l'ajustement ne joue plus).
    let (img, fit) = match span {
        Some(p) => (crate::span::cut(&img, *w, *h, *p), &Fit::Fill),
        None => (img, fit),
    };
    let img = if *blur {
        img.thumbnail(
            (img.width() / BLUR_DOWNSCALE).max(1),
            (img.height() / BLUR_DOWNSCALE).max(1),
        )
    } else {
        img
    };
    let (w, h) = if *blur {
        (
            &((*w / BLUR_DOWNSCALE).max(1)),
            &((*h / BLUR_DOWNSCALE).max(1)),
        )
    } else {
        (w, h)
    };
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let (tw, th) = (*w as f32, *h as f32);
    use ::image::imageops::FilterType;
    let img = match fit {
        Fit::Fill => img.resize_exact(*w, *h, FilterType::Triangle),
        Fit::Center => img,
        Fit::Cover | Fit::Contain => {
            // Remplir : zoom réglé (MLG-280).
            let s = if *fit == Fit::Cover {
                crate::wallpaper_fx::cover_scale((tw / iw).max(th / ih))
            } else {
                (tw / iw).min(th / ih)
            };
            let (nw, nh) = (
                (iw * s).round().max(1.0) as u32,
                (ih * s).round().max(1.0) as u32,
            );
            img.resize_exact(nw, nh, FilterType::Triangle)
        }
    };
    // Remplir : recadré autour du point focal réglé (MLG-280).
    let img = if *fit == Fit::Cover && span.is_none() {
        crate::wallpaper_fx::crop_focal(img, *w, *h)
    } else {
        img
    };
    let img = if *blur { img.fast_blur(2.5) } else { img };
    // Traitement de l'image (luminosité, saturation, contraste, vignette),
    // teinte moyenne pour le verre.
    let rgba = crate::wallpaper_fx::grade(img.to_rgba8());
    tokens::set_wall_color(crate::wallpaper_fx::average(&rgba));
    let backdrop = plugins::dock::Backdrop::from_rgba(&rgba);
    Ok(DecodedWall {
        handle: image::Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw()),
        backdrop,
    })
}

/// Clé de lecture d'un fond vidéo : ce qui change les trames décodées.
/// Hors scène étalée, la trame est la vidéo entière et chaque écran en
/// recadre sa part au rendu : taille d'écran et ajustement n'y entrent pas,
/// et les écrans qui montrent la même vidéo partagent un seul ffmpeg (deux
/// écrans, dont un en portrait, en lançaient deux sur le même fichier).
fn video_source(key: &WallKey) -> WallKey {
    let (path, w, h, _fit, blur, place, canvas) = key;
    match place {
        Some(_) => (path.clone(), *w, *h, Fit::Fill, *blur, *place, *canvas),
        None => (path.clone(), 0, 0, Fit::Cover, *blur, None, None),
    }
}

/// Recette ffmpeg d'une clé de lecture (`video_source`) : trame entière au
/// grand côté borné (divisé par le flou du mode verre), ou part étalée à la
/// taille de l'écran ; flou demandé.
fn video_recipe(key: &WallKey) -> crate::video::Recipe {
    let (path, w, h, _fit, blur, place, canvas) = key;
    let whole = place.is_none();
    let (w, h) = match (whole, *blur) {
        (true, true) => (1920 / BLUR_DOWNSCALE, 1920 / BLUR_DOWNSCALE),
        (true, false) => (1920, 1920),
        (false, true) => {
            crate::video::target_size(w / BLUR_DOWNSCALE, h / BLUR_DOWNSCALE, u32::MAX)
        }
        (false, false) => crate::video::target_size(*w, *h, 1920),
    };
    crate::video::Recipe {
        path: path.clone(),
        w,
        h,
        // Cadence réglée (MLG-280), 30 sous le flou.
        fps: if *blur {
            30
        } else {
            crate::wallpaper_fx::current().fps.clamp(5, 60)
        },
        blur: (*blur).then_some(2.5),
        span: (*canvas).zip(*place),
        whole,
    }
}

/// Boucle d'un fond vidéo : trames du décodeur partagé, en messages du
/// bureau (une souscription par clé affichée).
fn video_wall(key: &WallKey) -> impl Stream<Item = Msg> + use<> {
    let k = key.clone();
    let recipe = video_recipe(key);
    iced::stream::channel(2, async move |mut tx| {
        use iced::futures::StreamExt;
        let mut frames = Box::pin(crate::video::frames(recipe));
        while let Some(f) = frames.next().await {
            if tx.send(Msg::VideoFrame(k.clone(), f)).await.is_err() {
                break;
            }
        }
    })
}

fn watch_stream(path: &std::path::Path) -> impl Stream<Item = ()> + use<> {
    let path = path.to_path_buf();
    iced::stream::channel(
        4,
        async move |mut out: iced::futures::channel::mpsc::Sender<()>| {
            use notify::{RecursiveMode, Watcher};
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
            let dir = path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let modules = dir.join("hyprdesk");
            // Widgets installés : ailleurs que la configuration sur Kinesis.
            let annexe = config::dossier_annexe(&dir);
            let (target, mods) = (path.clone(), [modules.clone(), annexe.clone()]);
            // Historique de la configuration (MLG-138) : un fichier suivi a
            // changé ; instantané `main` s'il ne vient pas de hyprdesk, en
            // tâche de fond, regroupé.
            let (htx, mut hrx) = tokio::sync::mpsc::unbounded_channel::<()>();
            let config = path.clone();
            tokio::spawn(async move {
                while hrx.recv().await.is_some() {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    while hrx.try_recv().is_ok() {}
                    let _ = tokio::task::spawn_blocking(crate::history::on_change).await;
                }
            });
            let (reglages, historique) = (tx.clone(), htx.clone());
            config::depot::suivre(&path, move || {
                historique.send(()).is_ok() && reglages.send(()).is_ok()
            });
            let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                let Ok(ev) = res else { return };
                if matches!(ev.kind, notify::EventKind::Access(_)) {
                    return;
                }
                if ev
                    .paths
                    .iter()
                    .any(|p| crate::history::may_track(&config, p))
                {
                    let _ = htx.send(());
                }
                if ev
                    .paths
                    .iter()
                    .any(|p| p == &target || mods.iter().any(|m| p.starts_with(m)))
                {
                    let _ = tx.send(());
                }
            });
            let mut watcher = match watcher {
                Ok(w) => w,
                Err(e) => {
                    tracing::error!("{}", crate::tr!("surveillance de la config : {e}", e = e));
                    return;
                }
            };
            if let Err(e) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
                tracing::error!(
                    "{}",
                    crate::tr!("surveillance de {p0} : {e}", p0 = dir.display(), e = e)
                );
            }
            if modules.is_dir() {
                let _ = watcher.watch(&modules, RecursiveMode::Recursive);
            }
            if annexe != modules && annexe.is_dir() {
                let _ = watcher.watch(&annexe, RecursiveMode::Recursive);
            }
            while rx.recv().await.is_some() {
                // Les éditeurs écrivent en plusieurs fois : on regroupe.
                tokio::time::sleep(Duration::from_millis(200)).await;
                while rx.try_recv().is_ok() {}
                let _ = out.send(()).await;
            }
            drop(watcher);
        },
    )
}

fn listen(event: Event, _status: iced::event::Status, id: Id) -> Option<Msg> {
    match event {
        Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Msg::Cursor(id, position)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Msg::Released),
        // Entrée maintenue : sa répétition est mise à part, pour qu'elle ne
        // confirme pas ce que le premier appui vient d'armer (HIG ENT-10).
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            repeat: true,
            ..
        }) => Some(Msg::EnterRepeat(id)),
        Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => Some(Msg::Key(id, key)),
        Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Msg::Modifiers(m)),
        Event::Window(iced::window::Event::Unfocused) => Some(Msg::KeyboardLeft(id)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------

impl App {
    fn boot(config_path: PathBuf) -> (Self, Task<Msg>) {
        Self::boot_with(config_path, false)
    }

    /// Le programme des Réglages (`reglages.rs`) : la configuration et le
    /// thème, rien de ce que tient le bureau.
    fn boot_fenetre(config_path: PathBuf) -> (Self, Task<Msg>) {
        let mut app = Self::neuve(config_path, false, true);
        // Lus avant d'ouvrir : un réglage changé aussitôt s'ajoute à ceux du
        // fichier. Illisibles, rien ne s'enregistre ([`Self::save`]).
        match config::lua::load_settings_only(&app.config_path) {
            Ok(c) => {
                app.settings = DeskSettings::from_config(&c);
                app.reglages_lus = true;
            }
            Err(e) => tracing::warn!("{}", crate::tr!("settings.lua : {e}", e = e)),
        }
        let t = app.load_config().chain(engine::lecture());
        (app, t)
    }

    /// Applications installées, lues hors du fil de l'interface.
    fn applications() -> Task<Msg> {
        Task::perform(
            async {
                tokio::task::spawn_blocking(launch::installed_apps)
                    .await
                    .unwrap_or_default()
            },
            Msg::Apps,
        )
    }

    fn neuve(config_path: PathBuf, preview: bool, fenetre: bool) -> Self {
        // Ni fenêtres, ni couleurs d'écran, ni état du bureau à tenir.
        let seule = preview || fenetre;
        App {
            lua: LuaHandle::spawn(),
            config_path,
            cfg: Arc::new(Config::default()),
            config_error: None,
            font: crate::fonts::DEFAULT,
            monitors: Vec::new(),
            surfaces: HashMap::new(),
            sizes: HashMap::new(),
            visible: false,
            raised: HashSet::new(),
            fade: None,
            panel_fade: None,
            hover_fades: HashMap::new(),
            last_frame: None,
            walls: HashMap::new(),
            video_walls: HashMap::new(),
            loading: HashSet::new(),
            wall_failed: HashMap::new(),
            shown: HashMap::new(),
            behind: None,
            rot: HashMap::new(),
            ui_imgs: Vec::new(),
            rasters: Vec::new(),
            app_rasters: HashSet::new(),
            icon_scale_seen: 1,
            icon_appearance_seen: icons::Appearance::Default,
            theme_variant: None,
            vectors: Vec::new(),
            icons_gen: 0,
            values: HashMap::new(),
            last_poll: HashMap::new(),
            pending_widgets: HashSet::new(),
            widget_generation: 0,
            layout: Layout::load(),
            desk: desktop::State::default(),
            snap_drag: None,
            // État réel : une instance précédente a pu le laisser chargé.
            hyprbars_on: !seule && crate::hyprbars::loaded(),
            hyprbars_look: None,
            focus_applied: Vec::new(),
            cursor: HashMap::new(),
            wdrag: None,
            settings: DeskSettings::default(),
            settings_revision: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            index_status: None,
            panel: None,
            chat: None,
            chat_session: 0,
            subtabs: HashMap::new(),
            adv_open: Default::default(),
            adv_shown: Default::default(),
            panel_tab: plugins::desktop::INFO.id,
            reglages_recents: Vec::new(),
            dock_drop: None,
            shell_undo: None,
            apps: Arc::new(Vec::new()),
            clients: Vec::new(),
            urgent: HashSet::new(),
            class_imgs: HashMap::new(),
            class_pending: HashSet::new(),
            theme: make_theme(&Config::default()),
            key_report: Default::default(),
            in_submap: false,
            windows: if seule {
                crate::windows::WindowManager::disabled()
            } else {
                crate::windows::WindowManager::spawn()
            },
            session_windows: HashSet::new(),
            launch_front: launch_front::LaunchFront::default(),
            desk_windows: HashSet::new(),
            osd: None,
            space_map: None,
            polkit: None,
            mfa: Default::default(),
            mfa_dialog: None,
            panorama: Default::default(),
            mfa_fenetre: None,
            mfa_greet: Some(std::time::Instant::now()),
            toasts: Default::default(),
            problem: None,
            problem_muted: Default::default(),
            key_conflict: None,
            key_conflict_later: false,
            tour_win: None,
            wizard: None,
            tips: (!seule).then(|| crate::tips::State::load(&crate::tips::state_path())),
            search: None,
            icon_menu: None,
            switcher: None,
            force_quit: None,
            islands: None,
            quicklook: None,
            overview: None,
            expose: None,
            corners: Default::default(),
            ws_geos: Vec::new(),
            window_geos: Vec::new(),
            fullscreen_spaces: Default::default(),
            ws_geos_at: None,
            cal_months: 0,
            bar_surfaces: HashMap::new(),
            convex_frames: HashMap::new(),
            convex_runtime: Default::default(),
            bar_anchors: HashMap::new(),
            control_actions: HashMap::new(),
            control_since: HashMap::new(),
            bar_hidden: HashMap::new(),
            bar_full_width: HashMap::new(),
            bar_layouts_folded: HashSet::new(),
            bar_over_fullscreen: HashSet::new(),
            bar_reveal: HashMap::new(),
            bar_zone_extents: HashMap::new(),
            bar_preview: None,
            workspaces: Vec::new(),
            active_window: None,
            screentime: crate::screentime::Tracker::default(),
            chores_at: None,
            global_registry: None,
            global_menu: None,
            global_taken: None,
            follow_mouse: None,
            a11y_collect: Default::default(),
            volume: None,
            screens_off: None,
            light: bar::Light::default(),

            bar_drag: None,
            mods: keyboard::Modifiers::default(),
            light_ddc_at: None,
            audio: bar::Audio::default(),
            ws_modes: if seule {
                HashMap::new()
            } else {
                Layout::load()
                    .modes()
                    .iter()
                    .filter_map(|(w, m)| Some((w.clone(), DesktopMode::parse(m)?)))
                    .collect()
            },
            persist_modes: !seule,
            applied: HashMap::new(),
            nobar: HashSet::new(),
            window_gaps: Vec::new(),
            fs_held: HashSet::new(),
            float_held: Default::default(),
            click_monitor: None,
            lyra_rule: None,
            identify: Vec::new(),
            gamma: if seule {
                crate::colors::Gamma::disabled()
            } else {
                crate::colors::Gamma::spawn()
            },
            colors_applied: None,
            color_test: Default::default(),
            accord: None,
            fenetres_assistant: None,
            identify_gen: 0,
            launcher_surfaces: HashMap::new(),
            launcher_runtime: plugins::dock::Runtime::default(),
            bar_keyboard: None,
            launcher_popup: None,
            launcher_popup_token: 0,
            launcher_popup_hover: false,
            screens: Vec::new(),
            screens_pending: None,
            refus: None,
            popover: None,
            menu_request: 0,
            named_icons: HashMap::new(),
            named_pending: HashSet::new(),
            tray: Vec::new(),
            tray_imgs: HashMap::new(),
            ui_family: crate::fonts::FAMILY,
            last_clock: String::new(),
            locked: false,
            opt_drafts: HashMap::new(),
            opt_errors: HashMap::new(),
            opt_picker: None,
            hypr_current: Default::default(),
            hypr_source: None,
            preview,
            fenetre,
            // Tant qu'il n'a pas répondu.
            sans_bureau: fenetre,
            reglages_lus: false,
            curve_name: String::new(),
            engine_synced: false,
            tray_suivi: crate::tray::Suivi::default(),
        }
    }

    fn boot_with(config_path: PathBuf, preview: bool) -> (Self, Task<Msg>) {
        let mut app = Self::neuve(config_path, preview, false);
        let apps = Self::applications();
        // Watcher de la zone de notification pris dès le démarrage, avant
        // tout relevé : ni verrou ni écran éteint ne le retardent (MLG-440).
        let tray = app.tray_sync();
        let mut tasks = vec![tray, app.load_config(), apps];
        if !preview {
            tasks.push(app.read_follow_mouse());
        }
        if !preview && OPEN_WIZARD_AT_START.swap(false, std::sync::atomic::Ordering::Relaxed) {
            // Écrans et configuration connus d'abord ; la version courte
            // (la personnalisation attend les Réglages, HIG DAT-01).
            tasks.push(Task::perform(
                tokio::time::sleep(Duration::from_secs(2)),
                |_| Msg::Wizard(wizard::WMsg::OpenFirstRun),
            ));
        }
        let t = Task::batch(tasks);
        (app, t)
    }

    /// Après une remise par défaut (`crate::defaults`) : état mémorisé relu
    /// (positions d'icônes, modes de bureau), places des fenêtres et
    /// notifications oubliées si la remise les visait, configuration relue.
    pub(in crate::ui) fn after_defaults(&mut self, target: &str) -> Task<Msg> {
        // Programme des Réglages : l'état remis à zéro est tenu par le bureau.
        if self.fenetre {
            let bureau = reglages::au_bureau(control::Command::Defaults(target.to_string()));
            return Task::batch([bureau, self.load_config()]);
        }
        let all = target == "all";
        if !self.preview {
            self.layout = Layout::load();
            if all || matches!(target, "desktop" | "import") {
                self.ws_modes = self
                    .layout
                    .modes()
                    .iter()
                    .filter_map(|(w, m)| Some((w.clone(), DesktopMode::parse(m)?)))
                    .collect();
            }
        }
        if all {
            self.toasts.command("clear");
            self.toasts.command("dnd off");
        }
        let forget = if all || target == "windows" {
            Self::window_result(self.windows.forget())
        } else {
            Task::none()
        };
        Task::batch([forget, self.load_config()])
    }

    fn load_config(&self) -> Task<Msg> {
        let (lua, path) = (self.lua.clone(), self.config_path.clone());
        let p2 = path.clone();
        let settings_revision = self
            .settings_revision
            .load(std::sync::atomic::Ordering::Acquire);
        let settings = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config::lua::load_settings_only(&p2)).await
            },
            move |r| match r {
                Ok(Ok(c)) => Msg::SettingsLoaded(settings_revision, DeskSettings::from_config(&c)),
                Ok(Err(e)) => {
                    tracing::warn!("{}", crate::tr!("settings.lua : {e}", e = e));
                    Msg::Noop
                }
                Err(_) => Msg::Noop,
            },
        );
        Task::batch([
            Task::perform(
                async move {
                    let mut cfg = lua.load(path).await?;
                    // Dossier Bureau en icônes (réglage desktop_files), hors du fil de l'interface.
                    let cfg = tokio::task::spawn_blocking(move || {
                        crate::desktop_files::augment(&mut cfg);
                        cfg
                    })
                    .await
                    .map_err(|e| e.to_string())?;
                    Ok(Arc::new(cfg))
                },
                Msg::ConfigLoaded,
            ),
            settings,
        ])
    }

    /// Suite d'[`Self::install_config`] dans le programme des Réglages :
    /// l'apparence de la fenêtre et les images de ses pages. Raccourcis,
    /// veille, composants, règles et fichiers de Hyprland sont au bureau.
    fn config_en_fenetre(&mut self, old: &Config) -> Task<Msg> {
        let (o, n) = (&old.general, &self.cfg.general);
        let icones = self.icons_gen == 0
            || old.icons != self.cfg.icons
            || o.icon_theme != n.icon_theme
            || o.launcher.smartui != n.launcher.smartui
            || o.icon_pack != n.icon_pack;
        // Ce que la page tire du compositeur se relit une fois que le bureau y a
        // porté le changement.
        let apres = || {
            Task::future(async { tokio::time::sleep(Duration::from_millis(1200)).await })
                .discard::<Msg>()
        };
        let touches = (o.keys != n.keys && self.panel.as_ref().is_some_and(|p| p.tab == "keys"))
            .then(|| apres().chain(self.keys_load()));
        let options = (o.hypr != n.hypr).then(|| apres().chain(self.load_hypr_current()));
        let theme = self.sync_theme_engine(o.theme != n.theme);
        let mut tasks = vec![theme];
        tasks.extend(touches);
        tasks.extend(options);
        if icones {
            tasks.push(self.reload_icons());
        }
        Task::batch(tasks)
    }

    /// Remplace la config effective en ne refaisant que ce qui a changé : un
    /// réglage modifié en direct, ou un rechargement identique, ne fait ni
    /// clignoter les icônes ni repartir le diaporama.
    fn install_config(&mut self, cfg: Arc<Config>) -> Task<Msg> {
        let old = std::mem::replace(&mut self.cfg, cfg);
        crate::i18n::apply(&self.cfg.general.language);
        crate::region::apply(&self.cfg.general);
        // Thème SmartUI : avant toute recherche d'icône.
        crate::smartui::configure(
            self.cfg.general.launcher.smartui,
            self.cfg.general.icon_pack,
            self.cfg.general.icon_theme.as_deref(),
        );
        let n_owned = self.cfg.general.clone();
        let (o, n) = (&old.general, &n_owned);
        if o.font != n.font || o.font_rendering != n.font_rendering || self.icons_gen == 0 {
            // Police de l'utilisateur, sinon celle du pack (MLG-270), à la
            // graisse du thème. Les noms de police doivent vivre aussi
            // longtemps que le programme.
            let typo = tokens::design().typography.clone();
            self.ui_family = match n.font.as_ref().or(typo.family.as_ref()) {
                Some(f) => intern_font(f),
                None => crate::fonts::FAMILY,
            };
            self.font = self.body_font();
        }
        if o.theme != n.theme {
            self.theme = make_theme(&self.cfg);
        }
        if old.wallpapers != self.cfg.wallpapers {
            self.rot.clear();
        }
        // Cadrage ou traitement du fond changés (MLG-280) : à redécoder.
        if crate::wallpaper_fx::set(crate::wallpaper_fx::Treatment::of(&self.cfg.general)) {
            self.walls.clear();
            self.shown.clear();
        }
        if self.fenetre {
            return self.config_en_fenetre(&old);
        }
        let mut tasks = Vec::new();
        if !self.preview && (self.icons_gen == 0 || crate::desktop_context::changed(o, n)) {
            let cfg = self.cfg.clone();
            let change = crate::desktop_context::next_change();
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::desktop_context::publish_change(change, &cfg.general)
                    })
                    .await
                },
                |result| {
                    match result {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => tracing::warn!(%error, "desktop.json"),
                        Err(error) => tracing::warn!(%error, "desktop.json"),
                    }
                    Msg::Noop
                },
            ));
        }
        // Couleur du pack changée (la sienne ou l'accent du thème qu'il suit),
        // ou démarrage : le pack livré complète celui de l'utilisateur, puis
        // tout est recolorisé sur place, sans le fournisseur IA.
        let pack_accent = crate::smartui_pack::pack_accent(n);
        if !self.preview
            && (crate::smartui_pack::pack_accent(o) != pack_accent || self.icons_gen == 0)
        {
            let accent = pack_accent;
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || crate::smartui_pack::refresh(&accent)).await
                },
                |r| match r {
                    Ok(Ok(true)) => Msg::PackRecolored,
                    Ok(Err(error)) => {
                        tracing::warn!(%error, "pack SmartUI : accent");
                        Msg::Noop
                    }
                    _ => Msg::Noop,
                },
            ));
        }
        tasks.push(self.apply_screen_colors());
        // Coins actifs réglés autrement (MLG-364).
        tasks.push(self.sync_corners());
        let widgets_changed = old.widgets.len() != self.cfg.widgets.len()
            || old
                .widgets
                .iter()
                .zip(&self.cfg.widgets)
                .any(|(a, b)| !a.same_content(b));
        if widgets_changed {
            // Fonctions Lua seulement renumérotées : leurs valeurs restent,
            // le temps d'en redemander.
            if !old.same_but_tiling(&self.cfg) {
                self.values.clear();
            }
            // Plus de valeur : plus de fondu de bascule à suivre (HIG SYS-06).
            self.hover_fades.retain(|k, _| !k.starts_with("toggle:"));
            self.last_poll.clear();
            if self.visible {
                tasks.push(Task::done(Msg::Poll));
            }
        }
        // SmartUI design activé ou coupé : toutes les icônes sont relues.
        // Taille d'icône du bureau ou du dock changée : relues à la nouvelle
        // taille, une matricielle agrandie serait floue (HIG ICO-01).
        let icons_changed = old.icons != self.cfg.icons
            || o.icon_theme != n.icon_theme
            || o.grid.icon_size != n.grid.icon_size
            || o.launcher.size != n.launcher.size
            || crate::design_options::num(o, "dock.magnify")
                != crate::design_options::num(n, "dock.magnify")
            || o.terminal != n.terminal
            || o.launcher.smartui != n.launcher.smartui
            || o.icon_pack != n.icon_pack
            || self.icon_appearance() != self.icon_appearance_seen
            || self.icons_gen == 0;
        if icons_changed {
            tasks.push(self.reload_icons());
        } else if o.running_apps != n.running_apps || o.launcher.pinned != n.launcher.pinned {
            tasks.push(self.resolve_class_icons());
        }
        if o.show_on != n.show_on || o.primary != n.primary || o.window_profile != n.window_profile
        {
            tasks.push(self.sync_raised());
        }
        // Premier chargement (catalogue vide avant), raccourcis ou flou modifiés.
        if o.keys != n.keys
            // Chaque style du plein bureau a ses touches.
            || crate::window_profile::style(&old) != crate::window_profile::style(&self.cfg)
            || o.apps_launcher.unified != n.apps_launcher.unified
            || o.theme.blurred_namespaces() != n.theme.blurred_namespaces()
            || old.catalog.is_empty()
        {
            tasks.push(self.install_keys());
        } else if !crate::config::keys_answers_path(&self.config_path).exists() {
            // Remise à zéro sans changement de raccourcis : les réponses sont
            // effacées, les conflits du dernier relevé sont redemandés (MLG-209).
            self.key_conflict_later = false;
            tasks.push(self.review_key_conflicts());
        }
        if o.workspaces != n.workspaces
            || o.workspace_monitors != n.workspace_monitors
            || o.primary != n.primary
            || old.assigns != self.cfg.assigns
            || o.disabled_plugins != n.disabled_plugins
            || old.catalog.is_empty()
        {
            tasks.push(self.install_rules());
            // Le nombre de workspaces de chaque écran en vient aussi.
            if crate::univers::on(&self.cfg) || crate::univers::on(&old) {
                tasks.push(self.sync_tiling());
            }
        }
        if old.bar != self.cfg.bar
            || o.primary != n.primary
            || o.disabled_plugins != n.disabled_plugins
        {
            if old
                .bar
                .as_ref()
                .map(|b| (b.style, b.convex.attached_panels))
                != self
                    .cfg
                    .bar
                    .as_ref()
                    .map(|b| (b.style, b.convex.attached_panels))
            {
                tasks.push(self.destroy_popover());
                if let Some(s) = self.search.take() {
                    tasks.push(iced::window::close(s.win));
                }
            }
            tasks.push(self.sync_bars());
            tasks.push(self.sync_launchers());
            tasks.push(self.close_launcher_popup());
            self.last_poll.retain(|k, _| !k.starts_with("bar:"));
            tasks.push(Task::done(Msg::Poll));
        }
        if o.panorama != n.panorama || o.disabled_plugins != n.disabled_plugins {
            tasks.push(self.sync_bars());
            tasks.push(self.sync_panorama());
            tasks.push(self.sync_pip());
        }
        let idle_changed = o.idle != n.idle;
        if old.components != self.cfg.components
            || idle_changed
            || o.clipboard_history != n.clipboard_history
            || o.screen_reader != n.screen_reader
            || old.catalog.is_empty()
        {
            // Composants de session : lancés, arrêtés ou relancés selon la config ;
            // hypridle s'y ajoute quand hyprdesk gère la veille (`crate::idle`).
            let mut defs = self.cfg.components.clone();
            if let Err(e) = crate::idle::write(&n.idle) {
                tracing::warn!("{}", crate::tr!("configuration de hypridle : {e}", e = e));
            }
            if let Some(d) = crate::idle::component(&n.idle)
                && !defs.iter().any(|c| c.name == d.name)
            {
                defs.push(d);
            }
            // Capot tenu par hyprdesk : inhibiteur logind et raccourcis.
            let idle = n.idle.clone();
            tasks.push(Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(move || {
                        crate::lid::tenir(&idle);
                        crate::lid::install_binds(&idle)
                    })
                    .await;
                },
                |_| Msg::Noop,
            ));
            // Agent polkit : processus à part, sans Lua (`hyprdesk polkit-ui`) ;
            // le mot de passe d'administration ne passe pas par le démon.
            let pk = polkit::component();
            if !defs.iter().any(|c| c.name == pk.name) {
                defs.push(pk);
            }
            // Historique du presse-papiers : cliphist, sauf veilleur déjà en route.
            if let Some(d) = crate::clipboard::component(n.clipboard_history)
                && !defs.iter().any(|c| c.name == d.name)
            {
                defs.push(d);
            }
            // Lecteur d'écran : Orca, tant que le réglage est en place (MLG-483).
            if let Some(d) = crate::a11y::desktop::component(n.screen_reader)
                && !defs.iter().any(|c| c.name == d.name)
            {
                defs.push(d);
            }
            // Serveur d'outils de LYRA, sauf s'il tourne déjà sans hyprdesk.
            if let Some(d) = crate::assistant::component()
                && !self.preview
                && !defs.iter().any(|c| c.name == d.name)
            {
                defs.push(d);
            }
            // Délais changés, composant identique : relire le fichier.
            let reload_idle = idle_changed
                && crate::idle::effective(&o.idle).manage
                && crate::idle::effective(&n.idle).manage;
            tasks.push(Task::perform(
                async move {
                    crate::session::sync(&defs).await;
                    if reload_idle {
                        crate::session::restart(crate::idle::COMPONENT).await;
                    }
                },
                |_| Msg::Noop,
            ));
        }
        // Démarrage automatique XDG : une fois par session Hyprland (marqueur),
        // au premier chargement ou quand le réglage vient d'être activé.
        if n.autostart && (!o.autostart || old.catalog.is_empty()) {
            // Sans doublon (MLG-422) : ce que hyprland.lua, autostart.lua, les
            // composants de hyprdesk ou systemd lancent déjà est sauté.
            let terminal = n.terminal.clone();
            let cfg = self.cfg.clone();
            let config_path = self.config_path.clone();
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let components = crate::autostart::components_of(&cfg);
                        crate::autostart::launch_all(&terminal, &config_path, &components)
                    })
                    .await
                    .unwrap_or_default()
                },
                |names| {
                    if !names.is_empty() {
                        tracing::info!(
                            "{}",
                            crate::tr!("démarrage automatique : {n}", n = names.join(", "))
                        );
                    }
                    Msg::Noop
                },
            ));
        }
        // Démon d'index (recherche `:f`) lancé avec hyprdesk : au premier
        // chargement, quelques secondes après l'ouverture de session, ou
        // aussitôt le réglage activé. Déjà en route (il survit aux
        // redémarrages de hyprdesk) : rien à faire. Tenu par hyprdesk, il
        // est relancé dès qu'il meurt, avec les réglages du moment (MLG-378).
        if !self.preview {
            crate::fileindex::proto::tenir(
                n.index_autostart
                    .then(|| crate::fileindex::depuis_general(n)),
            );
        }
        if !self.preview && n.index_autostart && (!o.index_autostart || old.catalog.is_empty()) {
            let reglage = crate::fileindex::depuis_general(n);
            let delai = if old.catalog.is_empty() { 5 } else { 0 };
            tasks.push(Task::perform(
                async move {
                    tokio::time::sleep(std::time::Duration::from_secs(delai)).await;
                    tokio::task::spawn_blocking(move || {
                        crate::fileindex::proto::ensure_daemon(&reglage)
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                },
                |r| {
                    if let Err(e) = r {
                        tracing::warn!("{}", crate::tr!("index : {m}", m = e));
                    }
                    Msg::Noop
                },
            ));
        }
        if o.suspend_binds != n.suspend_binds {
            tasks.push(self.sync_submap());
        }
        // LYRA en tiroir : règle Hyprland sur sa fenêtre.
        tasks.push(self.sync_lyra_drawer());
        // Moteur de thème (MLG-231), puis thème appliqué aux autres
        // applications (kitty…) : après le moteur, qui pose le pack actif.
        let theme_changed = old.general.theme != self.cfg.general.theme;
        let engine = self.sync_theme_engine(theme_changed);
        if plugins::apptheme::effective(&old) != plugins::apptheme::effective(&self.cfg)
            || (crate::apptheme::options(&old.general)
                != crate::apptheme::options(&self.cfg.general)
                && !plugins::apptheme::effective(&self.cfg).is_empty())
            || (theme_changed && !plugins::apptheme::effective(&self.cfg).is_empty())
        {
            tasks.push(engine.chain(self.sync_app_themes(false)));
        } else {
            tasks.push(engine);
        }
        // Layouts de Hyprland réglés dans hyprdesk (paquet « Layouts »).
        if plugins::layouts::effective(&old) != plugins::layouts::effective(&self.cfg) {
            tasks.push(self.sync_tiling());
        }
        // Animations et effets de Hyprland réglés dans hyprdesk (paquet « Animations »).
        if plugins::animations::effective(&old) != plugins::animations::effective(&self.cfg) {
            tasks.push(self.sync_fx());
        }
        // Autres options de Hyprland (fenêtres, groupes, curseur…). Une option
        // retirée demande de relire la config de Hyprland.
        if old.general.hypr != self.cfg.general.hypr {
            let removed = old
                .general
                .hypr
                .options
                .keys()
                .any(|k| !self.cfg.general.hypr.options.contains_key(k));
            tasks.push(self.sync_hypr(removed));
        }
        // État de l'écran de verrouillage (valeurs résolues : le verrou n'exécute pas de Lua).
        tasks.push(self.sync_lock_state());
        // Contexte de l'assistant IA (LYRA), tenu à jour hors du fil de l'interface.
        let (cfg, path) = (self.cfg.clone(), self.config_path.clone());
        tasks.push(Task::perform(
            async move {
                let _ = tokio::task::spawn_blocking(move || {
                    crate::assistant::write_context(&cfg, &path)
                })
                .await;
            },
            |_| Msg::Noop,
        ));
        // Icônes, widgets ou grille changés : la place des contrôles aussi.
        tasks.push(self.sync_window_gaps());
        tasks.push(self.refresh_walls());
        Task::batch(tasks)
    }

    /// (Ré)installe les raccourcis de hyprdesk dans Hyprland.
    fn install_keys(&self) -> Task<Msg> {
        let keys = self.cfg.general.keys.clone();
        let unified = self.cfg.general.apps_launcher.unified;
        let blurred = self.cfg.general.theme.blurred_namespaces();
        let config_path = self.config_path.clone();
        let layouts = crate::tiling::in_use(&plugins::layouts::effective(&self.cfg));
        let look = crate::window_profile::style(&self.cfg);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let source = crate::keymap::load_source(&config_path);
                    hypr::install_keys(&keys, unified, &blurred, &source, &layouts, look)
                        .map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            Msg::KeysInstalled,
        )
    }

    /// (Ré)installe les workspaces permanents et l'affectation des applications.
    fn install_rules(&self) -> Task<Msg> {
        self.install_rules_with(Vec::new())
    }

    /// Pose les règles, puis ramène les écrans `added` (tout juste branchés)
    /// sur leur workspace par défaut.
    fn install_rules_with(&self, added: Vec<String>) -> Task<Msg> {
        // Paquet « Workspaces » coupé : aucune règle (les anciennes sont retirées).
        let (n, rules) = if self.cfg.plugin_on("workspaces") {
            (self.cfg.general.workspaces, self.cfg.assigns.clone())
        } else {
            (None, Vec::new())
        };
        // Principal : cible des workspaces dont la règle vise un écran absent.
        let (placement, primary) = if self.cfg.plugin_on("workspaces") {
            let primary = self
                .primary_monitor()
                .or_else(|| self.cfg.general.primary.clone())
                .unwrap_or_default();
            (self.workspace_placement(), Some(primary))
        } else {
            (Vec::new(), None)
        };
        // Chaque écran compte ses workspaces : ses règles viennent avec les
        // rangements, et celles des applications nomment leur écran.
        let moved = crate::univers::on(&self.cfg).then(|| {
            let mut rules = rules.clone();
            for r in &mut rules {
                r.workspace = self.workspace_target(&r.workspace);
            }
            rules
        });
        Task::perform(
            async move {
                match tokio::task::spawn_blocking(move || {
                    if let Some(rules) = moved.filter(|_| crate::univers::served()) {
                        return hypr::install_rules(None, &[], &rules, None, &[]);
                    }
                    hypr::install_rules(n, &placement, &rules, primary.as_deref(), &added)
                })
                .await
                {
                    Ok(Err(e)) => {
                        tracing::warn!("{}", crate::tr!("règles de workspace : {e}", e = e))
                    }
                    Err(e) => tracing::warn!("{}", crate::tr!("règles de workspace : {e}", e = e)),
                    Ok(Ok(())) => {}
                }
            },
            |_| Msg::Noop,
        )
    }

    /// Écran de chaque workspace, `primary` résolu ; le premier de chaque
    /// écran est son workspace par défaut.
    pub(super) fn workspace_placement(&self) -> Vec<hypr::Placement> {
        let primary = self.primary_monitor();
        let mut out = Vec::new();
        for (mon, list) in &self.cfg.general.workspace_monitors {
            let mon = if mon == "primary" {
                match &primary {
                    Some(p) => p.clone(),
                    None => continue,
                }
            } else {
                mon.clone()
            };
            // Écran absent (configuration d'un autre poste, écran débranché) :
            // ses workspaces restent libres plutôt qu'invisibles. Les règles
            // sont reposées quand les écrans changent.
            if !self.monitors.is_empty() && !self.monitors.iter().any(|m| m.name == mon) {
                continue;
            }
            for (i, ws) in list.iter().enumerate() {
                out.push((ws.clone(), mon.clone(), i == 0));
            }
        }
        out
    }

    /// Submap « hyprdesk » active si et seulement si le bureau est affiché
    /// et que la suspension des raccourcis est demandée.
    fn sync_submap(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        // Dès qu'une fenêtre est ouverte depuis le bureau, ses raccourcis
        // habituels doivent pouvoir agir sur elle.
        let want = self.visible
            && self.mode() == DesktopMode::FullDesktop
            && self.cfg.general.suspend_binds
            && self.session_windows.is_empty()
            && !self
                .target_monitor()
                .is_some_and(|m| self.windows_shown_on(&m));
        if want == self.in_submap {
            return Task::none();
        }
        self.in_submap = want;
        Self::window_result(self.windows.submap(want))
    }

    /// Focus et bords du style en vigueur (`window_profile`) : posés tant
    /// qu'un écran est en plein bureau, les valeurs d'avant rendues en sortant
    /// (hors du fil de l'interface). Comme Hyprbars, les options de Hyprland sont globales.
    fn sync_desktop_focus(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        if self.preview {
            return Task::none();
        }
        let full = self
            .applied
            .values()
            .any(|(m, _)| *m == DesktopMode::FullDesktop);
        let want = if full {
            crate::desktop_focus::values(&crate::window_profile::prefs(&self.cfg))
        } else {
            Vec::new()
        };
        if want == self.focus_applied {
            return Task::none();
        }
        self.focus_applied = want.clone();
        let done = crate::desktop_focus::ORDER.run(move || {
            if want.is_empty() {
                crate::desktop_focus::restore()
            } else {
                crate::desktop_focus::apply(&want)
            }
        });
        Task::perform(
            async move { done.await.unwrap_or_else(|e| Err(e.to_string())) },
            |r| {
                if let Err(e) = r {
                    tracing::warn!("{}", crate::tr!("focus du bureau : {e}", e = e));
                }
                Msg::Noop
            },
        )
    }

    /// Hyprbars : chargé en plein bureau si l'option est active, déchargé
    /// sinon (hors du fil de l'interface).
    fn sync_hyprbars(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        // Aperçu et tests : lancés depuis une session Hyprland, ils y
        // chargeraient le plugin, que le démon n'attend pas et laisserait.
        if self.preview {
            return Task::none();
        }
        let bars = crate::window_profile::prefs(&self.cfg).bars;
        // Recompilé dès que Hyprland est mis à jour, sauf chemin réglé ; rien
        // tant que le plein bureau n'a pas servi (le style par défaut a des
        // barres, même pour qui reste en mosaïque).
        // Sans greffon, rien à compiler.
        crate::hyprbars_build::watch(
            crate::compositeur::actuel().greffons()
                && bars
                && (self.hyprbars_on
                    || self.cfg.general.hyprbars
                    || self.cfg.general.window_profile.full_desktop())
                && self.cfg.general.hyprbars_path.trim().is_empty(),
        );
        // Plugin global : chargé dès qu'un écran est en plein bureau.
        let want = bars
            && self
                .applied
                .values()
                .any(|(m, _)| *m == DesktopMode::FullDesktop);
        // Autre style : le plugin ne sait pas retirer ses boutons, il est
        // déchargé puis rechargé.
        let look = crate::window_profile::style(&self.cfg);
        let reload = want && self.hyprbars_on && self.hyprbars_look != Some(look);
        if want == self.hyprbars_on && !reload {
            return self.sync_bar_tags();
        }
        self.hyprbars_on = want;
        self.hyprbars_look = want.then_some(look);
        let custom = self.cfg.general.hyprbars_path.clone();
        let (fg, bg) = (self.cfg.general.theme.fg, self.cfg.general.theme.bg);
        let blur_optimizations = self.blur_optimizations();
        // Étiquettes posées après le chargement (la règle doit exister) ;
        // toutes retirées au déchargement.
        let (tag, untag): (Vec<String>, Vec<String>) = if want {
            let w = self.nobar_wanted();
            self.nobar = w.clone();
            (w.into_iter().collect(), Vec::new())
        } else {
            (
                Vec::new(),
                std::mem::take(&mut self.nobar).into_iter().collect(),
            )
        };
        let done = crate::hyprbars::ORDER.run(move || {
            if want {
                let r = crate::hyprbars::show(&custom, reload, blur_optimizations, look, fg, bg);
                crate::hyprbars::set_tags(&tag, &[], true);
                r
            } else {
                crate::hyprbars::set_tags(&[], &untag, false);
                crate::hyprbars::unload(&custom, blur_optimizations)
            }
        });
        Task::perform(
            async move { done.await.unwrap_or_else(|e| Err(e.to_string())) },
            |r| {
                if let Err(e) = r {
                    tracing::warn!("{}", e);
                }
                Msg::Noop
            },
        )
    }

    /// Flou optimisé réglé (Hyprland : activé par défaut), rendu au
    /// déchargement de Hyprbars.
    fn blur_optimizations(&self) -> bool {
        !matches!(
            self.cfg
                .general
                .fx
                .options
                .get("decoration.blur.new_optimizations"),
            Some(crate::tiling::OptValue::Bool(false))
        )
    }

    /// Fenêtres qui ne doivent pas avoir de barre Hyprbars : celles dont le
    /// workspace n'est affiché par aucun écran en plein bureau, et les
    /// applications écartées (`hyprbars_exclude`).
    fn nobar_wanted(&self) -> HashSet<String> {
        let full: Vec<&String> = self
            .applied
            .values()
            .filter(|(m, _)| *m == DesktopMode::FullDesktop)
            .map(|(_, ws)| ws)
            .collect();
        self.clients
            .iter()
            .filter(|c| {
                !full.contains(&&c.workspace)
                    || self
                        .cfg
                        .general
                        .hyprbars_exclude
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(&c.class))
            })
            .map(|c| c.address.clone())
            .collect()
    }

    /// Hyprbars chargé : étiquettes mises à jour (seulement les différences).
    fn sync_bar_tags(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        if !self.hyprbars_on {
            return Task::none();
        }
        let want = self.nobar_wanted();
        let add: Vec<String> = want.difference(&self.nobar).cloned().collect();
        let remove: Vec<String> = self
            .nobar
            .difference(&want)
            .filter(|a| self.clients.iter().any(|c| &c.address == *a))
            .cloned()
            .collect();
        self.nobar = want;
        if add.is_empty() && remove.is_empty() {
            return Task::none();
        }
        drop(crate::hyprbars::ORDER.run(move || crate::hyprbars::set_tags(&add, &remove, false)));
        Task::none()
    }

    /// Écran où ouvrir les Réglages, LYRA ou le lanceur : celui du clic,
    /// sinon l'écran actif, sinon le principal.
    pub(super) fn target_monitor(&self) -> Option<String> {
        self.click_monitor
            .clone()
            .filter(|n| self.monitors.iter().any(|m| &m.name == n))
            .or_else(|| {
                self.monitors
                    .iter()
                    .find(|m| m.focused)
                    .map(|m| m.name.clone())
            })
            .or_else(|| self.primary_monitor())
    }

    /// Surface du bureau sur l'écran cible (la première à défaut).
    pub(super) fn target_surface(&self) -> Option<(Id, String)> {
        let target = self.target_monitor();
        self.surfaces
            .iter()
            .find(|(_, n)| Some(*n) == target.as_ref())
            .or_else(|| self.surfaces.iter().next())
            .map(|(id, n)| (*id, n.clone()))
    }

    /// Écran principal effectif : celui réglé s'il est branché, sinon celui
    /// placé en 0×0, sinon le premier.
    pub(super) fn primary_monitor(&self) -> Option<String> {
        let p = self.cfg.general.primary.as_deref();
        self.monitors
            .iter()
            .find(|m| Some(m.name.as_str()) == p)
            .or_else(|| self.monitors.iter().find(|m| m.x == 0.0 && m.y == 0.0))
            .or_else(|| self.monitors.first())
            .map(|m| m.name.clone())
    }

    /// Écrit l'état de l'écran de verrouillage (valeurs résolues, part de
    /// chaque écran pour une scène étalée). À chaque config et changement d'écrans.
    fn sync_lock_state(&self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        let primary = self.primary_monitor();
        let ws = self
            .monitors
            .iter()
            .find(|m| Some(&m.name) == primary.as_ref())
            .map(|m| m.workspace.clone())
            .unwrap_or_else(|| "1".into());
        let mut lock =
            crate::lock::state::from_config(&self.cfg, primary.as_deref().unwrap_or(""), &ws);
        // Fond propre de chaque écran (son workspace affiché), pour le verrouillage.
        let own: Vec<Option<PathBuf>> = self
            .monitors
            .iter()
            .map(|m| {
                let d = config::resolve::resolve(&self.cfg, &m.name, &m.workspace);
                match d.wallpaper.map(|w| &w.source) {
                    Some(WallSource::Path(p)) => Some(p.clone()),
                    Some(WallSource::Rotate { dir, .. }) => crate::lock::state::first_image(dir),
                    _ => None,
                }
            })
            .collect();
        // Scène étalée au verrouillage : la part de chaque écran, dans l'ordre de Hyprland.
        let screens: Vec<crate::span::Screen> = self
            .monitors
            .iter()
            .map(|m| crate::span::Screen {
                name: m.name.clone(),
                rect: crate::span::Rect {
                    x: m.x,
                    y: m.y,
                    w: m.width as f32,
                    h: m.height as f32,
                },
                scale: m.scale,
            })
            .collect();
        Task::perform(
            async move {
                let _ = tokio::task::spawn_blocking(move || {
                    crate::lock::state::prepare_span(&mut lock, &screens, &own);
                    crate::lock::state::write(&lock)
                })
                .await;
            },
            |_| Msg::Noop,
        )
    }

    /// Les fenêtres (en mosaïque, agrandies, en plein écran) laissent la place
    /// des tiroirs ouverts : réglages, assistant, fenêtre de LYRA ; sinon, les
    /// marges de Hyprland et le plein écran entier reviennent.
    fn sync_window_gaps(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        // launcher-only : le dock en bas ; réglages ouverts, quel que soit le
        // mode : le tiroir à droite.
        let panel_on = self.panel.as_ref().map(|p| p.win);
        let chat_on = self
            .chat
            .as_ref()
            .filter(|c| c.surface.is_some())
            .map(|c| c.win);
        let mut want: Vec<(String, [i32; 4])> = self
            .surfaces
            .iter()
            .filter_map(|(id, mon)| {
                // Le lanceur réserve lui-même sa place (zone exclusive de sa surface).
                let mut m = [0; 4];
                // Réglages ou assistant : chacun à sa largeur de tiroir.
                if panel_on == Some(*id) {
                    m[1] = m[1].max(self.panel_width().round() as i32);
                } else if chat_on == Some(*id) {
                    m[1] = m[1].max(self.chat_width().round() as i32);
                }
                // LYRA en fenêtre (tiroir épinglé sur l'écran principal) : sa place.
                if let Some(r) = self.lyra_window_margin(mon) {
                    m[1] = m[1].max(r);
                }
                (m != [0; 4]).then(|| (mon.clone(), m))
            })
            .collect();
        want.sort();
        let launchers = self.sync_launchers();
        if want == self.window_gaps {
            return launchers;
        }
        self.window_gaps = want.clone();
        // Les marges posées, le plein écran suit : ramené hors des tiroirs
        // ouverts, rendu en entier sur l'écran d'un tiroir refermé.
        let drawers: Vec<String> = want.iter().map(|(m, _)| m.clone()).collect();
        let held = self.fs_held.clone();
        let floats = self.fit_drawer_floats();
        Task::batch([
            launchers,
            floats,
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        hypr::set_desktop_gaps(&want);
                        hypr::fit_drawer_fullscreen(&drawers, &held)
                    })
                    .await
                    .unwrap_or_default()
                },
                |(added, dropped)| Msg::DrawerFullscreen(added, dropped),
            ),
        ])
    }

    /// Fenêtres flottantes sur l'écran d'un tiroir : décalées hors de lui (la
    /// mosaïque, elle, suit les marges) ; remises en place quand il se ferme.
    fn fit_drawer_floats(&self) -> Task<Msg> {
        if self.window_gaps.is_empty() && self.float_held.is_empty() {
            return Task::none();
        }
        let screens: Vec<hypr::DrawerScreen> = self
            .monitors
            .iter()
            .map(|m| hypr::DrawerScreen {
                workspace: m.workspace.clone(),
                rect: (m.x as i32, m.y as i32, m.width as i32, m.height as i32),
                right: self
                    .window_gaps
                    .iter()
                    .find(|(n, _)| *n == m.name)
                    .map_or(0, |(_, g)| g[1]),
            })
            .collect();
        let held = self.float_held.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || hypr::fit_drawer_floats(&screens, &held))
                    .await
                    .unwrap_or_default()
            },
            Msg::DrawerFloats,
        )
    }

    /// Place à laisser à droite de `mon` pour la fenêtre de LYRA présentée en
    /// tiroir (règle posée et fenêtre ouverte, hors workspace spécial).
    fn lyra_window_margin(&self, mon: &str) -> Option<i32> {
        let (x, _, _, _) = self.lyra_rule?;
        let m = self.monitors.iter().find(|m| m.name == mon)?;
        let right = m.x as i32 + m.width as i32;
        (x > m.x as i32 && x < right && self.lyra_window_open()).then_some(right - x)
    }

    /// Fenêtre de LYRA (`lyra`) ouverte et visible (pas réduite).
    fn lyra_window_open(&self) -> bool {
        self.clients.iter().any(|c| {
            c.class == crate::assistant::LYRA_APP_ID && !c.workspace.starts_with("special:")
        })
    }

    /// Plein écran sur l'écran d'un tiroir : agrandi pour Hyprland (dans les
    /// marges du tiroir), plein écran pour l'application.
    fn fit_drawer_fullscreen(&self) -> Task<Msg> {
        let drawers: Vec<String> = self.window_gaps.iter().map(|(m, _)| m.clone()).collect();
        let held = self.fs_held.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || hypr::fit_drawer_fullscreen(&drawers, &held))
                    .await
                    .unwrap_or_default()
            },
            |(added, dropped)| Msg::DrawerFullscreen(added, dropped),
        )
    }

    /// Écoute des événements bruts (souris, clavier) : bureau affiché
    /// (glisser-déposer, clavier), menu ou réglages ouverts (Échap), et toute
    /// surface qui prend le clavier seule — recherche, sélecteur de fenêtres,
    /// carte myMFA, dock — même bureau masqué. Jamais pour la seule barre :
    /// chaque mouvement de souris coûterait un rendu de toutes les surfaces.
    fn listens_to_events(&self) -> bool {
        !self.raised.is_empty()
            || self.popover.is_some()
            || self.panel.is_some()
            || self.chat_shown()
            || self.search.is_some()
            || self.switcher.is_some()
            || self.force_quit.is_some()
            || self.islands.is_some()
            || self.quicklook.is_some()
            || self.overview.is_some()
            || self.expose.is_some()
            || self.wizard.is_some()
            || self.mfa_dialog.is_some()
            || self.mfa_fenetre.is_some()
            || !self.launcher_surfaces.is_empty()
            || self.launcher_runtime.focus.is_some()
            || self.bar_keyboard.is_some()
            || self.panorama.module_sheet_keyboard.is_some()
    }

    /// Mode du bureau, tel que l'utilisateur le nomme.
    /// Mode de l'écran visé (celui du clic, sinon l'écran actif) : celui du
    /// workspace qu'il affiche.
    pub(super) fn mode(&self) -> DesktopMode {
        self.target_monitor()
            .map(|m| self.monitor_mode(&m))
            .unwrap_or(DesktopMode::NoDesktop)
    }

    /// Essais : un écran « A » (workspace 1) dans ce mode, sans transition.
    #[cfg(test)]
    pub(super) fn test_mode(&mut self, mode: DesktopMode) {
        if self.monitors.is_empty() {
            self.monitors.push(Monitor {
                dpms_off: false,
                name: "A".into(),
                width: 1440,
                height: 900,
                workspace: "1".into(),
                base: String::new(),
                focused: true,
                reserved: (0.0, 0.0, 0.0, 0.0),
                universe: None,
                x: 0.0,
                y: 0.0,
                scale: 1.0,
            });
        }
        let (name, ws) = self
            .monitors
            .iter()
            .find(|m| m.focused)
            .map(|m| (m.name.clone(), m.workspace.clone()))
            .unwrap_or_default();
        self.ws_modes.insert(ws.clone(), mode);
        let id = match self.surfaces.iter().find(|(_, n)| **n == name) {
            Some((id, _)) => *id,
            None => {
                let id = Id::unique();
                self.surfaces.insert(id, name.clone());
                id
            }
        };
        if mode == DesktopMode::NoDesktop {
            self.raised.remove(&id);
        } else {
            self.raised.insert(id);
        }
        self.applied.insert(name, (mode, ws));
        self.visible = mode != DesktopMode::NoDesktop;
    }

    /// Une fenêtre s'affiche-t-elle sur cet écran, hors du bureau ? Un
    /// scratchpad ouvert par-dessus, par exemple : le bureau ne doit alors
    /// pas prendre le clavier pour lui seul, ni suspendre les raccourcis.
    fn windows_shown_on(&self, monitor: &str) -> bool {
        let Some(m) = self.monitors.iter().find(|m| m.name == monitor) else {
            return false;
        };
        m.workspace.starts_with("special:")
            && self.clients.iter().any(|c| c.workspace == m.workspace)
    }

    /// Une fenêtre de hyprdesk est ouverte (Coup d'œil en fenêtre, MLG-435 ;
    /// le dialogue de fichiers est celui du socle du portail, MLG-462) : un
    /// bureau levé n'y garde pas le clavier exclusif, qui l'empêcherait
    /// d'avoir le clavier.
    fn own_window_open(&self) -> bool {
        self.quicklook.as_ref().is_some_and(|q| q.fenetre)
    }

    /// Mode d'un workspace que rien n'a réglé : celui du profil de fenêtres
    /// (MLG-631). Les scratchpads n'ont pas de bureau à eux.
    fn default_mode(&self, ws: &str) -> DesktopMode {
        if self.cfg.general.window_profile.full_desktop() && !ws.starts_with("special:") {
            DesktopMode::FullDesktop
        } else {
            DesktopMode::NoDesktop
        }
    }

    /// Mode mémorisé d'un workspace, sinon celui du profil.
    fn ws_mode(&self, ws: &str) -> DesktopMode {
        self.ws_modes
            .get(ws)
            .copied()
            .unwrap_or_else(|| self.default_mode(ws))
    }

    /// Mode voulu d'un écran : celui du workspace affiché ; écran imposé en
    /// no-desktop : jamais de bureau ; workspace spécial ouvert par-dessus :
    /// le mode en place ne change pas.
    pub(super) fn monitor_mode(&self, name: &str) -> DesktopMode {
        let Some(m) = self.monitors.iter().find(|m| m.name == name) else {
            return DesktopMode::NoDesktop;
        };
        let ws = m.mode_workspace();
        if ws.is_empty() {
            return self.applied_mode(name);
        }
        if self.cfg.general.forced_mode(name, ws) == Some("no-desktop") {
            return DesktopMode::NoDesktop;
        }
        // Le Panorama tient son écran : le profil n'y met pas de bureau.
        if self.cfg.general.window_profile.full_desktop()
            && !self.ws_modes.contains_key(ws)
            && self.is_panorama(name)
        {
            return DesktopMode::NoDesktop;
        }
        self.ws_mode(ws)
    }

    /// Rangements proposés par la barre : ceux que connaît le compositeur.
    /// Aucun si le paquet Layouts, qui les pose sur Hyprland, est coupé.
    pub(super) fn bar_layouts(&self) -> &'static [&'static str] {
        let compositor = crate::compositeur::actuel();
        if compositor.retient_le_rangement() || self.cfg.plugin_on(plugins::layouts::INFO.id) {
            compositor.rangements()
        } else {
            &[]
        }
    }

    /// Les workspaces de cet écran, s'il compte les siens.
    pub(super) fn space_on(&self, name: &str) -> Option<crate::univers::Space> {
        self.monitors.iter().find(|m| m.name == name)?.universe
    }

    /// Ce que l'on montre d'un workspace : son nom, sinon son numéro sur son
    /// écran.
    pub(super) fn ws_label(&self, name: &str) -> String {
        let w = self.workspaces.iter().find(|w| w.name == name);
        w.map_or_else(|| name.to_string(), hypr::Workspace::label)
    }

    /// Le workspace d'une affectation, écran compris (`DP-4~2`).
    pub(super) fn workspace_target(&self, ws: &str) -> String {
        crate::univers::migrate(ws, &self.cfg.general, self.primary_monitor().as_deref())
    }

    /// Change les workspaces d'un écran : la barre répond aussitôt, le
    /// compositeur a le dernier mot.
    pub(super) fn set_space(&mut self, screen: String, s: crate::univers::Space) -> Task<Msg> {
        // Dit dans hyprdesk.lua, il l'emporte sur les réglages.
        let locked = self.cfg.keys_user.contains("screen_workspaces");
        if let Some(now) = self
            .monitors
            .iter_mut()
            .find(|m| m.name == screen)
            .and_then(|m| m.universe.as_mut())
            .filter(|_| !locked)
        {
            now.shape = s.shape.or(now.shape);
            now.count = s.count.or(now.count);
        }
        Task::done(plugins::layouts::wrap(plugins::layouts::Msg::Space(
            screen, s,
        )))
    }

    /// `hyprdesk layout|universe|workspaces …` : pour l'écran actif. L'écran
    /// ne montre pas toujours ce qui change : on le dit.
    fn space_command(&mut self, command: &control::Command) -> Task<Msg> {
        use crate::univers::{MAX, Shape, Space as Own, cycle};
        let Some(screen) = self.target_monitor() else {
            return Task::none();
        };
        let step = |v: &str| match v {
            "next" => Some(false),
            "prev" => Some(true),
            _ => None,
        };
        let (msg, said) = match command {
            control::Command::Layout(v) => {
                let known = self.bar_layouts();
                let here = self
                    .layout_on(&screen)
                    .and_then(|l| known.iter().copied().find(|k| *k == l));
                let name = match step(v) {
                    Some(back) => match cycle(known, here, back) {
                        Some(n) => n.to_string(),
                        None => return Task::none(),
                    },
                    None => v.clone(),
                };
                let plan = plugins::bar::surface::PLANS.iter().find(|p| p.name == name);
                let said =
                    plan.map_or_else(|| name.clone(), |p| crate::i18n::tr(p.label).to_string());
                (Msg::SetLayout(name), said)
            }
            _ => {
                let Some(now) = self.space_on(&screen) else {
                    return Task::none();
                };
                if self.cfg.keys_user.contains("screen_workspaces") {
                    return Task::none();
                }
                match command {
                    control::Command::Universe(v) => {
                        let shape = match step(v) {
                            Some(back) => cycle(&Shape::ALL, now.shape, back),
                            None => Shape::parse(v),
                        };
                        let Some(shape) = shape else {
                            return Task::none();
                        };
                        let s = Own {
                            shape: Some(shape),
                            count: None,
                        };
                        (Msg::SetSpace(s), crate::i18n::tr(shape.label()).to_string())
                    }
                    control::Command::Workspaces(v) => {
                        let Ok(n) = v.parse::<i32>() else {
                            return Task::none();
                        };
                        let from = if v.starts_with(['+', '-']) {
                            now.count.unwrap_or(1) as i32
                        } else {
                            0
                        };
                        let n = from.saturating_add(n).clamp(1, MAX as i32) as u32;
                        let s = Own {
                            shape: None,
                            count: Some(n),
                        };
                        (Msg::SetSpace(s), crate::tr!("{n} workspaces", n = n))
                    }
                    _ => return Task::none(),
                }
            }
        };
        let say = if self.preview {
            Task::none()
        } else {
            Task::perform(
                async move {
                    let say = move || hypr::notify(1, 1200, &said);
                    let _ = tokio::task::spawn_blocking(say).await;
                },
                |_| Msg::Noop,
            )
        };
        Task::batch([Task::done(Msg::On(screen, Box::new(msg))), say])
    }

    /// Rangement de l'espace affiché par cet écran.
    pub(super) fn layout_on(&self, name: &str) -> Option<&str> {
        let shown = &self.monitors.iter().find(|m| m.name == name)?.workspace;
        let w = self.workspaces.iter().find(|w| w.name == *shown)?;
        Some(w.layout.as_str()).filter(|l| !l.is_empty())
    }

    /// Mode appliqué à un écran (surfaces, fenêtres) à la dernière synchronisation.
    pub(super) fn applied_mode(&self, name: &str) -> DesktopMode {
        self.applied
            .get(name)
            .map(|(m, _)| *m)
            .unwrap_or(DesktopMode::NoDesktop)
    }

    /// Retient le mode d'un workspace (et l'écrit, hors aperçu).
    fn store_mode(&mut self, ws: &str, mode: DesktopMode) {
        // Le mode du profil ne s'écrit pas : changer de profil le change.
        let changed = if mode == self.default_mode(ws) {
            self.ws_modes.remove(ws).is_some()
        } else {
            self.ws_modes.insert(ws.to_string(), mode) != Some(mode)
        };
        if changed && self.persist_modes {
            let mut l = Layout::load();
            l.set_modes(
                self.ws_modes
                    .iter()
                    .map(|(w, m)| (w.clone(), m.as_str().to_string()))
                    .collect(),
            );
            l.save();
        }
    }

    /// Le bureau affiché apparaît-il sur cet écran (`show_on`) ?
    fn shows_on(&self, monitor: &str) -> bool {
        // Écran (ou workspace affiché) imposé en no-desktop : jamais de bureau.
        let ws = self
            .monitors
            .iter()
            .find(|m| m.name == monitor)
            .map(|m| m.mode_workspace())
            .unwrap_or("");
        if self.cfg.general.forced_mode(monitor, ws) == Some("no-desktop") {
            return false;
        }
        // Chaque écran suit le mode du workspace qu'il affiche.
        if self.monitor_mode(monitor) == DesktopMode::NoDesktop {
            return false;
        }
        match self.cfg.general.show_on {
            ShowOn::All => true,
            ShowOn::Focused => self.monitors.iter().any(|m| m.focused && m.name == monitor),
            ShowOn::Primary => self.primary_monitor().as_deref() == Some(monitor),
        }
    }

    /// Aligne les écrans sur leur mode (`sync_modes`).
    fn sync_raised(&mut self) -> Task<Msg> {
        self.sync_modes()
    }

    /// Chaque écran prend le mode du workspace qu'il affiche (MLG-98) :
    /// surface levée ou rendue au fond, fenêtres du workspace mises de côté
    /// (plein bureau) ou rendues, clavier ; le fondu ne joue que quand le
    /// bureau apparaît ou disparaît partout à la fois.
    fn sync_modes(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        use DesktopMode::{FullDesktop as Full, LauncherOnly as Launcher, NoDesktop as No};
        let mut tasks: Vec<Task<Msg>> = Vec::new();
        // Arrivée sur un workspace (ou un écran) à mode imposé : la règle
        // reprend la main ; un changement à la main reste tant qu'on y est.
        for m in self.monitors.clone() {
            if m.workspace.is_empty() || m.workspace.starts_with("special:") {
                continue;
            }
            let arrived = self
                .applied
                .get(&m.name)
                .is_none_or(|(_, ws)| ws != &m.workspace);
            if arrived
                && let Some(w) = self
                    .cfg
                    .general
                    .forced_mode(&m.name, &m.workspace)
                    .and_then(DesktopMode::parse)
                    .filter(|w| *w != No)
            {
                self.store_mode(&m.workspace, w);
            }
        }
        let focused = self
            .monitors
            .iter()
            .find(|m| m.focused)
            .map(|m| m.name.clone());
        let was_visible = self.visible;
        let wanted: Vec<(Id, String, DesktopMode)> = self
            .surfaces
            .iter()
            .map(|(id, mon)| {
                let w = if self.shows_on(mon) {
                    self.monitor_mode(mon)
                } else {
                    No
                };
                (*id, mon.clone(), w)
            })
            .collect();
        let now_visible = wanted.iter().any(|(_, _, w)| *w != No);
        let mut pull_desk = false;
        for (id, mon, want) in &wanted {
            let Some(m) = self.monitors.iter().find(|m| &m.name == mon).cloned() else {
                continue;
            };
            let (had, had_ws) = self
                .applied
                .get(mon)
                .cloned()
                .unwrap_or((No, m.workspace.clone()));
            let ws_changed = had_ws != m.workspace;
            // Workspaces dont les fenêtres reprennent leur configuration.
            let scope: Vec<String> = [had_ws.clone(), m.workspace.clone(), m.base.clone()]
                .into_iter()
                .filter(|w| !w.is_empty())
                .collect();
            match (had, *want) {
                (a, b) if a == b => {
                    if b == Full && ws_changed {
                        // Bureau affiché, on change de workspace : ses fenêtres
                        // flottent à leur tour.
                        tasks.push(self.stash_workspace(&m));
                    }
                    if b != No && ws_changed {
                        self.fire(HookEvent::Workspace, "workspace", &m);
                        self.clear_selection();
                    }
                }
                (No, b) => {
                    self.raised.insert(*id);
                    self.fire(HookEvent::Show, "show", &m);
                    if b == Full {
                        tasks.push(self.stash_workspace(&m));
                        pull_desk = true;
                    }
                }
                (a, No) => {
                    let _ = a;
                    self.fire(HookEvent::Hide, "hide", &m);
                    tasks.extend(self.release_desk_windows_in(scope));
                    tasks.push(self.restore_stash(Some(mon)));
                    // Ailleurs le bureau reste : cet écran redescend tout de
                    // suite ; sinon, à la fin du fondu.
                    if now_visible {
                        self.raised.remove(id);
                        tasks.extend(self.lower_surface(*id));
                    }
                    tasks.push(Task::done(Msg::KeyboardInteractivityChange {
                        id: *id,
                        keyboard_interactivity: KeyboardInteractivity::None,
                    }));
                }
                (Launcher, Full) => {
                    tasks.push(self.stash_workspace(&m));
                    pull_desk = true;
                }
                (Full, _) => {
                    // Vers le mode lanceur : les fenêtres du bureau reprennent
                    // leur configuration, les autres reviennent.
                    tasks.extend(self.release_desk_windows_in(scope));
                    tasks.push(self.restore_stash(Some(mon)));
                }
                _ => {}
            }
            // L'écran quitte le mode lanceur : le dock qui tenait le clavier
            // (ouvert au clavier) le rend, sinon aucune fenêtre ne le reçoit.
            if had == Launcher
                && *want != Launcher
                && self
                    .launcher_runtime
                    .focus
                    .as_ref()
                    .is_some_and(|(f, _)| f == mon)
            {
                tasks.push(self.launcher_release());
            }
            self.applied
                .insert(mon.clone(), (*want, m.workspace.clone()));
        }
        // Fondu : seulement quand le bureau apparaît ou disparaît partout.
        if now_visible != was_visible {
            self.visible = now_visible;
            let from = self.fade_value();
            self.fade = Some(Fade {
                from,
                to: if now_visible { 1.0 } else { 0.0 },
                start: Instant::now(),
                dur: self.fade_duration(),
            });
            if now_visible {
                self.clear_selection();
                self.last_poll.clear();
                tasks.push(Task::done(Msg::Poll));
            } else {
                self.desk.drag = None;
                self.desk.hovered = None;
                self.session_windows.clear();
                tasks.push(self.finish_fade());
            }
            tasks.push(self.refresh_walls());
        } else if wanted
            .iter()
            .any(|(id, _, w)| *w != No && !self.raised.contains(id))
        {
            tasks.push(self.refresh_walls());
        }
        // Fenêtres en attente du bureau : elles reviennent en plein bureau.
        if pull_desk {
            tasks.extend(self.bring_back_desk_windows());
        }
        // Clavier : l'écran actif seulement ; exclusif sur un bureau vide.
        for (id, mon, want) in &wanted {
            if *want == No || !self.raised.contains(id) {
                continue;
            }
            let kb = if Some(mon) != focused.as_ref() {
                KeyboardInteractivity::None
            } else if *want == Launcher
                || !self.session_windows.is_empty()
                || self.windows_shown_on(mon)
                || self.own_window_open()
            {
                KeyboardInteractivity::OnDemand
            } else {
                KeyboardInteractivity::Exclusive
            };
            tasks.push(Task::done(Msg::KeyboardInteractivityChange {
                id: *id,
                keyboard_interactivity: kb,
            }));
        }
        tasks.push(self.sync_submap());
        tasks.push(self.sync_hyprbars());
        tasks.push(self.sync_desktop_focus());
        tasks.push(self.sync_window_gaps());
        self.publish_status();
        Task::batch(tasks)
    }

    // Le bureau est la RACINE des fenêtres : il reste toujours dessous. En
    // plein bureau, les fenêtres du workspace flottent par-dessus, organisées,
    // et celles qu'on ouvre depuis le bureau s'ouvrent dessus. Le mode verre
    // n'est qu'un effet sur le fond (fond d'écran flouté et teinté).

    /// Redescend une surface au repos (fond d'écran seul, plein écran).
    /// La surface du bureau reste plein écran : seul son contenu suit la zone
    /// réservée par les barres (pas de redimensionnement, pas de saut du fond).
    fn lower_surface(&mut self, _id: Id) -> Vec<Task<Msg>> {
        Vec::new()
    }

    /// Zone réservée par les barres sur l'écran d'une surface (gauche, haut, droite, bas).
    fn reserved(&self, id: Id) -> (f32, f32, f32, f32) {
        // La fenêtre des Réglages n'a pas de barre à contourner.
        if self.fenetre {
            return Default::default();
        }
        self.monitor(id).map(|m| m.reserved).unwrap_or_default()
    }

    /// Plein bureau sur cet écran (MLG-55) : les fenêtres du workspace
    /// affiché passent en flottant par-dessus le bureau, à la place qu'elles
    /// avaient la dernière fois sur ce workspace, sinon organisées dans la
    /// zone utile ; elles font partie du bureau (raccourcis actifs) jusqu'à
    /// la sortie du mode, où elles reprennent leur configuration d'origine.
    fn stash_workspace(&mut self, m: &Monitor) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        if m.workspace.is_empty() || m.workspace.starts_with("special:") {
            return Task::none();
        }
        for c in self.clients.iter().filter(|c| c.workspace == m.workspace) {
            self.session_windows.insert(c.address.clone());
            self.desk_windows.insert(c.address.clone());
        }
        const MARGIN: f32 = 24.0;
        let (l, t, r, b) = m.reserved;
        let area = (
            (m.x + l + MARGIN) as i32,
            (m.y + t + MARGIN) as i32,
            (m.width as f32 - l - r - 2.0 * MARGIN) as i32,
            (m.height as f32 - t - b - 2.0 * MARGIN) as i32,
        );
        Self::window_result(
            self.windows
                .arrange(m.workspace.clone(), area, self.title_bars()),
        )
    }

    /// Barres de titre voulues : le chemin réglé de Hyprbars.
    fn title_bars(&self) -> Option<String> {
        crate::window_profile::prefs(&self.cfg)
            .bars
            .then(|| self.cfg.general.hyprbars_path.clone())
    }

    /// `hyprdesk window snap <touche>` (MLG-633) : ancre la fenêtre active en
    /// plein bureau ; en mosaïque, la touche passe à la voisine.
    fn snap_window(&mut self, key: crate::window_snap::Key) -> Task<Msg> {
        let style = crate::window_profile::style(&self.cfg);
        let desks = self
            .full_desks()
            .into_iter()
            .map(|(m, _, area)| (m.workspace.clone(), area))
            .collect();
        Self::window_result(self.windows.snap(crate::windows::Snap {
            key,
            desks,
            title: self.title_bars(),
            bare: self.cfg.general.hyprbars_exclude.clone(),
            minimize: style != crate::window_profile::Style::Macos,
            swap: style == crate::window_profile::Style::Macos,
        }))
    }

    fn restore_stash(&mut self, monitor: Option<&str>) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        Self::window_result(self.windows.restore(monitor))
    }

    fn window_result(reply: tokio::sync::oneshot::Receiver<Result<(), String>>) -> Task<Msg> {
        Task::perform(
            async move {
                reply.await.unwrap_or_else(|_| {
                    Err(crate::i18n::tr("gestionnaire de fenêtres arrêté").into())
                })
            },
            |r| {
                if let Err(e) = r {
                    tracing::error!("{}", crate::tr!("fenêtres : {e}", e = e));
                }
                Msg::Noop
            },
        )
    }

    /// Rejoue l'apparition du bureau (aperçu d'une transition).
    fn replay_fade(&mut self) {
        if self.visible {
            self.fade = Some(Fade {
                from: 0.0,
                to: 1.0,
                start: Instant::now(),
                dur: self.fade_duration(),
            });
        }
    }

    /// Rejoue un fondu enchaîné sur un écran, depuis l'aplat de fond (aperçu).
    fn replay_crossfade(&mut self, monitor: &str) {
        let bgc = self.cfg.general.background;
        if let Some(s) = self.shown.get_mut(monitor) {
            s.prev = Some(Wall::Color(bgc));
            s.since = Instant::now();
        }
    }

    /// La barre où va le clavier : celle de l'écran actif, sinon la première.
    fn focused_bar(&self) -> Option<Id> {
        let focused = self
            .monitors
            .iter()
            .find(|m| m.focused)
            .map(|m| m.name.clone());
        self.bar_surfaces
            .iter()
            .find(|(_, s)| Some(&s.monitor) == focused.as_ref())
            .or_else(|| self.bar_surfaces.iter().next())
            .map(|(id, _)| *id)
    }

    /// Le centre de notifications s'ouvre sur la barre de l'écran actif et
    /// prend le clavier (raccourci `keys.focus_notifications`, HIG ENT-02) ;
    /// déjà ouvert, il reste. Sans barre (bureau masqué), rien à ouvrir : la
    /// carte est ancrée à la barre.
    fn focus_notifications(&mut self) -> Task<Msg> {
        // Des bulles à l'écran : leur pile prend le clavier d'abord ; pressé
        // encore, le raccourci la rend et ouvre le centre (HIG ENT-01).
        if let Some(task) = self.toasts_focus() {
            return task;
        }
        let release = self.toasts_release();
        let Some(bar) = self.focused_bar() else {
            return release;
        };
        Task::batch([
            release,
            self.open_popover(bar, "notifications".into(), popover::Kind::Notifications),
        ])
    }

    /// Clé du module horloge de la barre (l'identifiant de son widget), pour
    /// y ancrer la carte Calendrier (HIG SYS-10).
    fn bar_clock_key(&self) -> Option<String> {
        self.cfg
            .bar
            .iter()
            .flat_map(|b| b.zones.iter().chain(b.portrait.iter().flatten()))
            .flatten()
            .find_map(|it| match it {
                config::BarItem::Widget(id)
                    if self
                        .cfg
                        .widgets
                        .iter()
                        .any(|w| &w.id == id && w.type_id == "clock") =>
                {
                    Some(id.clone())
                }
                _ => None,
            })
    }

    /// Contenu lié d'un widget du bureau, ouvert d'un clic sur son fond
    /// (HIG SYS-10) : horloge et calendrier, la carte Calendrier de la barre
    /// active (ancrée à son horloge si elle en a une) ; système, Réglages ›
    /// Performance ; média, le lecteur au premier plan.
    fn widget_open(&mut self, id: &str) -> Task<Msg> {
        let Some(w) = self.cfg.widgets.iter().find(|w| w.id == id) else {
            return Task::none();
        };
        match &w.kind {
            WidgetKind::Clock { .. } | WidgetKind::Calendar => {
                // Ancrée à l'horloge de la barre active si elle en a une
                // (clé du module : l'identifiant du widget), sinon au centre
                // de la barre.
                let Some(bar) = self.focused_bar() else {
                    return Task::none();
                };
                let key = self.bar_clock_key().unwrap_or_else(|| "clock".into());
                Task::done(Msg::OpenPopover(bar, key, popover::Request::Calendar))
            }
            // HyprPerf s'il est là ; sinon Réglages → Performances.
            WidgetKind::System { .. } => self
                .open_perfmon(&["--tab", "performances"])
                .unwrap_or_else(|| {
                    Task::done(Msg::Control(control::Command::Settings(
                        "performance".into(),
                    )))
                }),
            WidgetKind::Media { .. } => match self.values.get(id) {
                Some(widgets::Value::Media(Some(mi))) => {
                    Task::perform(widgets::media_raise(mi.bus.clone()), |_| Msg::Noop)
                }
                _ => Task::none(),
            },
            _ => Task::none(),
        }
    }

    /// Ouvre HyprPerf (`kapps/kperf`) par Hyprland ; `None` s'il
    /// n'est pas installé (l'appelant garde son repli).
    pub(super) fn open_perfmon(&self, args: &[&str]) -> Option<Task<Msg>> {
        let cmd = crate::companion::perfmon_command(args)?;
        Some(Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    if let Err(e) = crate::hypr::exec(&cmd) {
                        tracing::warn!("KPerf : {e}");
                    }
                })
                .await
            },
            |_| Msg::Noop,
        ))
    }

    /// `hyprdesk menu <type>` : ouvre le menu du premier module de ce type sur la
    /// barre de l'écran actif (accès clavier, comme la barre de menus macOS).
    fn open_menu_by_type(&mut self, kind: &str) -> Task<Msg> {
        let Some(bar_id) = self.focused_bar() else {
            return Task::none();
        };
        // Titres des menus (module `menus`) : `hyprdesk menu windows`, et
        // ceux du menu exporté par l'application active : `hyprdesk menu
        // global:<id>` (MLG-367).
        if let Some((key, _, request)) = plugins::bar::menus::live_titles(self)
            .into_iter()
            .find(|(k, ..)| *k == kind || k.strip_prefix("menus:") == Some(kind))
        {
            return Task::done(Msg::OpenPopover(bar_id, key, request));
        }
        let items: Vec<config::BarItem> = self
            .cfg
            .bar
            .iter()
            .flat_map(|b| {
                let zones = if self.bar_vertical(&self.bar_surfaces[&bar_id].monitor) {
                    b.portrait.as_ref().unwrap_or(&b.zones)
                } else {
                    &b.zones
                };
                zones.iter().flatten().cloned()
            })
            .collect();
        for it in items {
            let req = match &it {
                config::BarItem::Workspaces if kind == "workspaces" => {
                    Some(("workspaces".into(), popover::Request::Workspaces))
                }
                config::BarItem::Desktop if kind == "desktop" => {
                    Some(("desktop".into(), popover::Request::Desktop))
                }
                config::BarItem::Volume if kind == "volume" => {
                    Some(("volume".to_string(), popover::Request::Volume))
                }
                config::BarItem::Brightness if matches!(kind, "brightness" | "luminosite") => {
                    Some(("brightness".to_string(), popover::Request::Brightness))
                }
                config::BarItem::Tray if kind == "tray" => self.tray.iter().find_map(|t| {
                    t.menu.clone().map(|m| {
                        (
                            format!("tray:{}", t.key),
                            popover::Request::Tray {
                                bus: t.bus.clone(),
                                menu_path: m,
                            },
                        )
                    })
                }),
                config::BarItem::Widget(id) => self
                    .cfg
                    .widgets
                    .iter()
                    .find(|w| &w.id == id && w.type_id == kind)
                    .and_then(|w| match &w.kind {
                        config::WidgetKind::Controls => {
                            Some((id.clone(), popover::Request::Widget(id.clone())))
                        }
                        config::WidgetKind::Clock { .. } | config::WidgetKind::Calendar => {
                            Some((id.clone(), popover::Request::Calendar))
                        }
                        config::WidgetKind::Lua { menu: Some(f), .. } => Some((
                            id.clone(),
                            popover::Request::LuaMenu {
                                widget: id.clone(),
                                func: *f,
                            },
                        )),
                        _ => None,
                    }),
                _ => None,
            };
            if let Some((key, req)) = req {
                return Task::done(Msg::OpenPopover(bar_id, key, req));
            }
        }
        Task::none()
    }

    /// Résout les icônes des classes de fenêtres pas encore connues.
    fn resolve_class_icons(&mut self) -> Task<Msg> {
        let off = self.cfg.general.running_apps == RunningApps::Off;
        let pinned = &self.cfg.general.launcher.pinned;
        if off && pinned.is_empty() {
            return Task::none();
        }
        // Fenêtres ouvertes, et applications épinglées au lanceur (même fermées).
        let missing: Vec<String> = self
            .clients
            .iter()
            .filter(|_| !off)
            .map(|c| c.class.clone())
            .chain(pinned.iter().cloned())
            .filter(|c| !self.class_imgs.contains_key(c) && !self.class_pending.contains(c))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if missing.is_empty() {
            return Task::none();
        }
        self.class_pending.extend(missing.iter().cloned());
        // Taille affichée la plus grande (dock grossi au survol), à l'échelle
        // de l'écran (HIG ICO-01).
        let px = self.class_icon_px();
        let (apps, theme, gen_, look) = (
            self.apps.clone(),
            self.cfg.general.icon_theme.clone(),
            self.icons_gen,
            self.icon_appearance(),
        );
        // SmartUI design : les nouvelles applications du lanceur reçoivent leur icône.
        let auto = self.smartui_auto(missing.clone());
        let resolve = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    missing
                        .into_iter()
                        .map(|c| {
                            let p = launch::icon_for_class(&c, &apps, theme.as_deref(), px);
                            icons::prepare_app_raster(p.as_deref(), look);
                            (c, p)
                        })
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default()
            },
            move |l| Msg::ClassIcons(gen_, l),
        );
        Task::batch([resolve, auto])
    }

    /// Relit toutes les icônes (bureau, barre, lanceur, notifications) :
    /// thème changé, SmartUI activé, ou une icône SmartUI ajoutée.
    /// Icônes du bureau, pour SmartUI design : identifiant `.desktop` d'une
    /// application, nom d'icône d'une commande. Fichiers et dossiers n'en
    /// sont pas : le pack des fichiers (Thème → Thèmes) les dessine.
    pub(super) fn smartui_desktop_names(&self) -> Vec<String> {
        self.cfg
            .icons
            .iter()
            .filter_map(|d| match &d.kind {
                crate::config::IconKind::App(id) => Some(id.clone()),
                crate::config::IconKind::Exec { .. } => d
                    .icon
                    .clone()
                    .filter(|n| !n.contains('/') && !crate::smartui::is_symbolic(n)),
                // Fichiers et dossiers : leurs icônes sont celles du pack
                // (Thème → Thèmes), jamais des tuiles d'applications.
                crate::config::IconKind::Path(_) => None,
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(super) fn reload_icons(&mut self) -> Task<Msg> {
        self.desk.icons.clear();
        self.desk.imgs.clear();
        self.clear_selection();
        self.icons_gen += 1;
        self.icon_scale_seen = self.icon_scale();
        self.icon_appearance_seen = self.icon_appearance();
        // Les matricielles préparées sont relues, à la nouvelle apparence.
        icons::forget_app_rasters();
        let (gen_, cfg, scale, look) = (
            self.icons_gen,
            self.cfg.clone(),
            self.icon_scale(),
            self.icon_appearance_seen,
        );
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let g = &cfg.general;
                    let icons = cfg
                        .icons
                        .iter()
                        .map(|d| {
                            let r = launch::resolve(
                                d,
                                g.icon_theme.as_deref(),
                                icon_px(f32::from(g.grid.icon_size), scale),
                                &g.terminal,
                            );
                            // Applications seulement : les autres icônes du
                            // bureau se chargent telles quelles.
                            if matches!(d.kind, crate::config::IconKind::App(_)) {
                                icons::prepare_app_raster(r.image.as_deref(), look);
                            }
                            r
                        })
                        .collect::<Vec<_>>();
                    // Jeu de hyprdesk d'abord, comme `want_icon` : le thème ne
                    // sert qu'aux noms que le jeu ne dessine pas.
                    let media = UI_ICONS
                        .iter()
                        .map(|n| {
                            icons::get(n)
                                .is_none()
                                .then(|| launch::lookup_icon(n, g.icon_theme.as_deref(), 24))
                                .flatten()
                        })
                        .collect::<Vec<_>>();
                    (icons, media)
                })
                .await
                .unwrap_or_default()
            },
            move |(icons, media)| Msg::IconsResolved(gen_, icons, media),
        )
    }

    fn monitor(&self, id: Id) -> Option<&Monitor> {
        let name = self.surfaces.get(&id)?;
        self.monitors.iter().find(|m| &m.name == name)
    }

    fn desktop_of(&self, id: Id) -> Option<(&Monitor, Desktop<'_>)> {
        let m = self.monitor(id)?;
        let mut d = resolve(&self.cfg, &m.name, &m.workspace);
        self.keep_widgets_of(&m.name, &mut d);
        Some((m, d))
    }

    /// Plusieurs écrans : chaque widget sur son écran (principal par défaut,
    /// ou l'écran choisi, et l'écran principal ou rien s'il est débranché).
    fn keep_widgets_of(&self, monitor: &str, d: &mut Desktop<'_>) {
        let primary = self.primary_monitor();
        let connected: Vec<&str> = self.monitors.iter().map(|m| m.name.as_str()).collect();
        d.widgets
            .retain(|w| w.on_screen(monitor, primary.as_deref(), &connected));
    }

    /// Taille de la zone de contenu du bureau : la surface moins la zone réservée.
    fn size_of(&self, id: Id) -> Size {
        let full = self
            .sizes
            .get(&id)
            .copied()
            .or_else(|| {
                self.monitor(id)
                    .map(|m| Size::new(m.width as f32, m.height as f32))
            })
            .unwrap_or(Size::new(1920.0, 1080.0));
        let (l, t, r, b) = self.reserved(id);
        Size::new(
            (full.width - l - r).max(1.0),
            (full.height - t - b).max(1.0),
        )
    }

    fn fade_value(&self) -> f32 {
        match self.fade {
            Some(f) => f.value(Instant::now()),
            None if self.visible => 1.0,
            None => 0.0,
        }
    }

    fn animating(&self) -> bool {
        if self.convex_options().is_none() && self.toasts_animating() {
            return true;
        }
        if self
            .search
            .as_ref()
            .filter(|s| s.shown && self.convex_options().is_none())
            .and_then(|s| s.visibility)
            .is_some_and(|f| !f.done(Instant::now()) || f.from != f.to)
        {
            return true;
        }

        // Ouverture du lanceur (MLG-278).
        if self
            .search
            .as_ref()
            .and_then(|s| s.opening)
            .is_some_and(|f| !f.done(Instant::now()))
        {
            return true;
        }
        (self.convex_options().is_none() && self.launcher_animating()) || self.fade.is_some()
            || self.shown.values().any(|s| s.prev.is_some())
            // Jusqu'à ce que Frame solde le fondu (fermeture comprise).
            || self.panel_fade.is_some()
            || self.hover_fades.values().any(|f| !f.done(Instant::now()))
            // Une commande à bascule pulse jusqu'à la fin de son action (HIG SYS-07).
            || (!self.control_since.is_empty() && self.cfg.general.transition != Transition::None)
            || self
                .popover
                .as_ref()
                .is_some_and(|p| (p.attached.is_none() || p.change.is_some()) && p.animating(Instant::now()))
            || self
                .overview
                .as_ref()
                .is_some_and(|o| o.animating(Instant::now()))
            // Entrée du Coup d'œil (MLG-362).
            || self
                .quicklook
                .as_ref()
                .is_some_and(|q| !q.opening.done(Instant::now()))
            // Entrée et sortie de l'Exposé (MLG-363).
            || self.expose_animating()
            || self
                .space_map
                .as_ref()
                .is_some_and(|c| c.animating(Instant::now()))
    }

    /// Millisecondes d'un fondu de survol ou de fermeture : celles réglées, dans
    /// la limite de 220 ; 90 au plus en mouvement réduit, où il ne reste qu'un
    /// fondu court (HIG FON-07).
    fn motion_millis(fade_ms: u64, reduced: bool) -> u64 {
        let ms = fade_ms.min(220);
        if reduced { ms.min(90) } else { ms }
    }

    /// Durée d'un fondu de survol ou de fermeture : nulle sans transition,
    /// courte en mouvement réduit (HIG FON-07).
    fn motion_duration(&self) -> Duration {
        if self.cfg.general.transition == Transition::None {
            Duration::ZERO
        } else {
            Duration::from_millis(Self::motion_millis(
                self.cfg.general.fade_ms,
                crate::ui::tokens::motion().reduced,
            ))
        }
    }

    /// Part « allumée » d'une commande à bascule, de 0 à 1 : suit le fondu
    /// lancé quand son état change (HIG SYS-06).
    pub(in crate::ui) fn toggle_progress(&self, id: &str, active: bool) -> f32 {
        self.hover_fades
            .get(&format!("toggle:{id}"))
            .map(|f| f.value(Instant::now()))
            .unwrap_or(if active { 1.0 } else { 0.0 })
    }

    /// Opacité d'une commande dont l'action est en cours : elle pulse sans
    /// fin jusqu'à la réponse ; rien sans transition, où le libellé d'attente
    /// reste (HIG SYS-07).
    pub(in crate::ui) fn pending_pulse(&self, id: &str) -> Option<f32> {
        if self.cfg.general.transition == Transition::None {
            return None;
        }
        let since = self.control_since.get(id)?;
        Some(pulse(
            Instant::now()
                .saturating_duration_since(*since)
                .as_secs_f32(),
        ))
    }

    fn hover_value(&self, key: &str) -> f32 {
        self.hover_fades
            .get(key)
            .map(|f| f.value(Instant::now()))
            .unwrap_or(0.0)
    }

    fn close_panel(&mut self) -> Task<Msg> {
        self.fenetres_assistant = None;
        self.bar_drag = None;
        // La valeur d'un curseur en cours de saisie se referme avec le tiroir
        // (HIG SEL-08).
        if let Some(p) = self.panel.as_mut() {
            p.slider = None;
        }
        // Visite en cours : sa fenêtre part avec le tiroir (elle reste à voir).
        if let Some(w) = self.tour_win.take() {
            if let Some(p) = self.panel.as_mut() {
                p.tour = None;
            }
            return Task::batch([iced::window::close(w), self.close_panel()]);
        }
        // Capture en cours : Hyprland retrouve ses raccourcis.
        let end = if self
            .panel
            .as_ref()
            .is_some_and(|p| p.keys.capture.is_some())
        {
            self.keys_capture_end()
        } else {
            Task::none()
        };
        // Programme des Réglages : fermer le volet, c'est quitter. Personne ne
        // rétablirait plus un affichage pas encore gardé : il l'est maintenant.
        if self.fenetre {
            return end.chain(self.screens_revert()).chain(iced::exit());
        }
        let from = self
            .panel_fade
            .map(|f| f.value(Instant::now()))
            .unwrap_or(1.0);
        self.panel_fade = Some(Fade {
            from,
            to: 0.0,
            start: Instant::now(),
            dur: self.motion_duration(),
        });
        Task::batch([end, Task::done(Msg::Frame)])
    }

    fn hooks(&self, ev: HookEvent) -> Vec<usize> {
        self.cfg
            .hooks
            .iter()
            .filter(|(e, _)| *e == ev)
            .map(|(_, f)| *f)
            .collect()
    }

    fn fire(&self, ev: HookEvent, name: &str, monitor: &Monitor) {
        self.lua
            .hook(self.hooks(ev), name, &monitor.name, &monitor.workspace);
    }

    pub(super) fn publish_status(&self) {
        let screens: Vec<String> = self
            .monitors
            .iter()
            .map(|m| format!("{}:{}", m.name, m.workspace))
            .collect();
        control::set_status(crate::tr!(
            "{mode} (pid {pid}) — écrans {screens} — config {state} ({path})\nagent polkit : {polkit}",
            mode = self.mode().as_str(),
            pid = std::process::id(),
            screens = screens.join(" "),
            state = match &self.config_error {
                None => "ok".to_string(),
                Some(e) => crate::tr!("en erreur : {e}", e = e),
            },
            path = self.config_path.display(),
            polkit = crate::polkit::state().text()
        ));
    }

    // -- Affichage / masquage ------------------------------------------------

    /// Plein bureau sur le workspace de l'écran visé.
    fn show(&mut self) -> Task<Msg> {
        self.set_mode(DesktopMode::FullDesktop)
    }

    fn fade_duration(&self) -> Duration {
        match self.cfg.general.transition {
            Transition::None => Duration::ZERO,
            _ => Duration::from_millis(self.cfg.general.fade_ms),
        }
    }

    fn crossfade(&self) -> Duration {
        Duration::from_millis(self.cfg.general.crossfade_ms)
    }

    /// Mode du workspace de l'écran visé (celui du clic, sinon l'actif) ;
    /// les autres écrans gardent le leur.
    fn set_mode(&mut self, mode: DesktopMode) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        let Some(ws) = self
            .target_monitor()
            .and_then(|n| self.monitors.iter().find(|m| m.name == n))
            .map(|m| m.mode_workspace().to_string())
            .filter(|w| !w.is_empty())
        else {
            return Task::none();
        };
        self.store_mode(&ws, mode);
        self.sync_modes()
    }

    /// Bureau affiché sous les fenêtres, qui restent (ou reviennent) en place.
    fn show_with_windows(&mut self) -> Task<Msg> {
        self.set_mode(DesktopMode::LauncherOnly)
    }

    fn hide(&mut self) -> Task<Msg> {
        self.set_mode(DesktopMode::NoDesktop)
    }

    /// Sortie du plein bureau (bureau masqué ou mode lanceur) : les fenêtres
    /// du bureau reprennent leur configuration d'origine — en mosaïque sur
    /// leur workspace si le plein bureau les avait fait flotter — et restent
    /// visibles, comme des fenêtres ordinaires (MLG-55).
    fn release_desk_windows_in(&mut self, workspaces: Vec<String>) -> Vec<Task<Msg>> {
        let here: Vec<String> = self
            .desk_windows
            .iter()
            .filter(|a| {
                self.clients
                    .iter()
                    .find(|c| &c.address == *a)
                    .is_none_or(|c| workspaces.contains(&c.workspace))
            })
            .cloned()
            .collect();
        for a in here {
            self.desk_windows.remove(&a);
            self.session_windows.remove(&a);
        }
        vec![Self::window_result(
            self.windows.release_workspaces(workspaces),
        )]
    }

    /// Taille d'une fenêtre flottante sur le bureau : 60 % × 70 % de l'écran actif.
    fn desk_window_size(&self) -> (u32, u32) {
        self.monitors
            .iter()
            .find(|m| m.focused)
            .or_else(|| self.monitors.first())
            .map(|m| {
                (
                    (m.width as f32 * 0.6) as u32,
                    (m.height as f32 * 0.7) as u32,
                )
            })
            .unwrap_or((1200, 800))
    }

    /// Fenêtres en attente dans `hypr::DESK` : elles reviennent sur le bureau
    /// affiché et en refont partie (elles repartiront s'il est masqué).
    fn bring_back_desk_windows(&mut self) -> Vec<Task<Msg>> {
        let parked: Vec<String> = self
            .clients
            .iter()
            .filter(|c| c.workspace == hypr::DESK)
            .map(|c| c.address.clone())
            .collect();
        if parked.is_empty() {
            return Vec::new();
        }
        for a in &parked {
            self.session_windows.insert(a.clone());
            self.desk_windows.insert(a.clone());
        }
        let mut tasks = vec![Self::window_result(self.windows.unpark())];
        for id in self.raised.iter().copied().collect::<Vec<_>>() {
            tasks.push(Task::done(Msg::KeyboardInteractivityChange {
                id,
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
            }));
        }
        tasks.push(self.sync_submap());
        tasks
    }

    /// En fin de fondu sortant, les surfaces redescendent sur `background`.
    fn finish_fade(&mut self) -> Task<Msg> {
        let now = Instant::now();
        let Some(f) = self.fade else {
            return Task::none();
        };
        if !f.done(now) {
            return Task::none();
        }
        self.fade = None;
        if self.visible {
            return Task::none();
        }
        let ids: Vec<Id> = self.raised.drain().collect();
        let tasks: Vec<Task<Msg>> = ids
            .into_iter()
            .flat_map(|id| self.lower_surface(id))
            .collect();
        Task::batch(tasks)
    }

    // -- Écrans ----------------------------------------------------------------

    fn set_monitors(&mut self, list: Vec<Monitor>) -> Task<Msg> {
        if list.is_empty() {
            return Task::none();
        }
        let old = std::mem::replace(&mut self.monitors, list);
        let mut tasks = Vec::new();
        // Échelle des icônes changée (écran branché, échelle réglée) : les
        // icônes d'application sont relues à la bonne taille (HIG ICO-01).
        // `reload_icons` vide toutes les poignées à son retour et redemande
        // classes et icônes nommées.
        if self.icon_scale() != self.icon_scale_seen {
            tasks.push(self.reload_icons());
        }
        // Un espace redevenu actif sur son écran montre ses fenêtres urgentes :
        // leur losange quitte la barre.
        if !self.urgent.is_empty() {
            self.urgent.retain(|a| {
                !self.clients.iter().any(|c| {
                    &c.address == a
                        && self
                            .monitors
                            .iter()
                            .any(|m| m.name == c.monitor && m.workspace == c.workspace)
                })
            });
        }
        // Disposition ou workspace affiché changés (ou premiers écrans connus) :
        // l'état du verrouillage suit (fond de chaque écran).
        // Le workspace affiché compte aussi : son fond est celui du verrouillage.
        let geometry = |l: &[Monitor]| -> Vec<(String, i64, i64, u32, u32, i64, String)> {
            l.iter()
                .map(|m| {
                    (
                        m.name.clone(),
                        m.x as i64,
                        m.y as i64,
                        m.width,
                        m.height,
                        (m.scale * 100.0) as i64,
                        m.workspace.clone(),
                    )
                })
                .collect()
        };
        if geometry(&old) != geometry(&self.monitors) {
            tasks.push(self.sync_lock_state());
        }
        // Écran branché pendant la session : le signaler, il se règle dans Réglages → Écrans.
        if !old.is_empty() && self.cfg.plugin_on("screens") {
            for m in self
                .monitors
                .iter()
                .filter(|m| !old.iter().any(|o| o.name == m.name))
            {
                tracing::info!("{}", crate::tr!("nouvel écran : {p0}", p0 = m.name));
                let name = m.name.clone();
                tasks.push(Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(move || {
                            hypr::notify(
                                1,
                                8000,
                                &crate::tr!("hyprdesk : nouvel écran {name} — Réglages → Écrans pour le placer", name = name),
                            )
                        })
                        .await;
                    },
                    |_| Msg::Noop,
                ));
            }
        }
        if self.panel.is_some() {
            tasks.push(Self::detect_screens());
        }
        for m in &self.monitors {
            if !self.surfaces.values().any(|n| n == &m.name) {
                let id = Id::unique();
                self.surfaces.insert(id, m.name.clone());
                tracing::info!(
                    "{}",
                    crate::tr!(
                        "surface pour {p0} ({p1}x{p2})",
                        p0 = m.name,
                        p1 = m.width,
                        p2 = m.height
                    )
                );
                tasks.push(Task::done(Msg::NewLayerShell {
                    settings: NewLayerShellSettings {
                        size: Some((0, 0)),
                        layer: Layer::Background,
                        anchor: LsAnchor::Top | LsAnchor::Bottom | LsAnchor::Left | LsAnchor::Right,
                        exclusive_zone: Some(-1),
                        keyboard_interactivity: KeyboardInteractivity::None,
                        output_option: OutputOption::OutputName(m.name.clone()),
                        namespace: Some(NAMESPACE.into()),
                        ..Default::default()
                    },
                    id,
                }));
            }
        }
        let gone: Vec<Id> = self
            .surfaces
            .iter()
            .filter(|(_, n)| !self.monitors.iter().any(|m| &m.name == *n))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.surfaces.remove(&id);
            self.raised.remove(&id);
            tasks.push(iced::window::close(id));
        }
        tasks.push(self.refresh_walls());
        tasks.push(self.sync_bars());
        tasks.push(self.sync_corners());
        tasks.push(self.sync_panorama());
        // Écrans relus (EDID, taille physique, tactiles) : rôle et propositions.
        tasks.push(panorama::detect_task());
        tasks.push(self.sync_lyra_drawer());
        let names = |l: &[Monitor]| l.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        // Écrans changés : placement à refaire, et workspaces d'un écran parti
        // (règles d'autres sources comprises) à reloger. Un écran branché en
        // cours de session revient sur son workspace (MLG-158) ; pas au
        // démarrage, où l'écran affiche peut-être un workspace choisi exprès.
        if names(&old) != names(&self.monitors) && self.cfg.plugin_on("workspaces") {
            let added: Vec<String> = if old.is_empty() {
                Vec::new()
            } else {
                self.monitors
                    .iter()
                    .filter(|m| !old.iter().any(|o| o.name == m.name))
                    .map(|m| m.name.clone())
                    .collect()
            };
            tasks.push(self.install_rules_with(added));
            if crate::univers::on(&self.cfg) {
                tasks.push(self.sync_tiling());
            }
        }
        // Chaque écran prend le mode du workspace qu'il affiche.
        tasks.push(self.sync_modes());
        // Espace affiché en plein écran, ou qui ne l'est plus : le dock change
        // de calque (HIG PAT-01).
        if self.dock_cover_changed() {
            tasks.push(self.sync_launchers());
        }
        // La barre aussi (HIG PAT-03).
        if self.bar_cover_changed() {
            tasks.push(self.sync_bars());
        }
        if self.visible {
            tasks.push(Task::done(Msg::Poll));
        }
        tasks.push(self.space_map_follow(&old));
        Task::batch(tasks)
    }

    // -- Fonds d'écran ---------------------------------------------------------

    fn rot_file(
        &mut self,
        idx: usize,
        dir: &std::path::Path,
        interval: Duration,
        shuffle: bool,
    ) -> Option<PathBuf> {
        let r = self.rot.entry(idx).or_insert_with(|| {
            // Le diaporama reste image-seul ; les vidéos se choisissent une à une.
            let mut files = list_images(dir, false);
            if shuffle {
                use rand::seq::SliceRandom;
                files.shuffle(&mut rand::rng());
            }
            if files.is_empty() {
                tracing::warn!(
                    "{}",
                    crate::tr!("rotation : aucune image dans {p0}", p0 = dir.display())
                );
            }
            Rot {
                files,
                idx: 0,
                next: Instant::now() + interval,
            }
        });
        r.files.get(r.idx % r.files.len().max(1)).cloned()
    }

    fn refresh_walls(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        let cfg = self.cfg.clone();
        let monitors = self.monitors.clone();
        // Canevas des scènes étalées : tous les écrans, positions de Hyprland.
        let rect = |m: &Monitor| crate::span::Rect {
            x: m.x,
            y: m.y,
            w: m.width as f32,
            h: m.height as f32,
        };
        let canvas = crate::span::canvas(&monitors.iter().map(rect).collect::<Vec<_>>());
        for m in &monitors {
            let d = resolve(&cfg, &m.name, &m.workspace);
            let place = |rule: &config::WallpaperRule| {
                canvas
                    .filter(|_| rule.span)
                    .map(|c| crate::span::placement(c, rect(m)))
            };
            // Mode verre, bureau affiché : le même fond, flouté.
            let blur = self.visible
                && d.mode == Mode::Glass
                && self
                    .surfaces
                    .iter()
                    .any(|(id, n)| n == &m.name && self.raised.contains(id));
            let want = match (d.wallpaper, d.wallpaper_idx) {
                (None, _) | (_, None) => Wall::Color(cfg.general.background),
                (Some(rule), Some(idx)) => match &rule.source {
                    WallSource::Color(c) => Wall::Color(*c),
                    WallSource::Path(p) => Wall::Image((
                        // Fond propre au mode clair ou sombre (MLG-280).
                        self.mode_wallpaper().unwrap_or_else(|| p.clone()),
                        m.width,
                        m.height,
                        rule.fit,
                        blur,
                        place(rule),
                        canvas.map(|c| (c.w.round() as u32, c.h.round() as u32)),
                    )),
                    WallSource::Rotate {
                        dir,
                        interval,
                        shuffle,
                    } => match self.rot_file(idx, dir, *interval, *shuffle) {
                        Some(p) => Wall::Image((
                            p,
                            m.width,
                            m.height,
                            rule.fit,
                            blur,
                            place(rule),
                            canvas.map(|c| (c.w.round() as u32, c.h.round() as u32)),
                        )),
                        None => Wall::Color(cfg.general.background),
                    },
                },
            };
            if self.shown.get(&m.name).is_some_and(|s| s.current == want) {
                continue;
            }
            if let Wall::Image(key) = &want {
                if crate::video::is_video(&key.0) {
                    // Fond vidéo : la boucle ffmpeg apporte les trames ; le
                    // fond est affiché tout de suite (couleur de fond, puis
                    // premières trames) et l'ancien fond reste en fondu.
                } else if !self.walls.contains_key(key) {
                    // On garde l'ancien fond jusqu'à la fin du décodage, et
                    // tant qu'un fichier illisible n'a pas changé.
                    if self
                        .wall_failed
                        .get(&key.0)
                        .is_some_and(|s| *s == wall_stamp(&key.0))
                    {
                        continue;
                    }
                    if self.loading.insert(key.clone()) {
                        let k = key.clone();
                        tasks.push(Task::perform(
                            async move {
                                let k2 = k.clone();
                                let r = tokio::task::spawn_blocking(move || {
                                    // L'état d'avant la lecture : un fichier
                                    // complété entre-temps sera relu.
                                    let stamp = wall_stamp(&k2.0);
                                    decode_wall(&k2).map_err(|e| (e, stamp))
                                })
                                .await
                                .unwrap_or_else(|e| Err((e.to_string(), wall_stamp(&k.0))));
                                (k, r)
                            },
                            |(k, r)| Msg::WallLoaded(k, r),
                        ));
                    }
                    continue;
                }
            }
            let prev = self.shown.remove(&m.name).map(|s| s.current);
            self.shown.insert(
                m.name.clone(),
                Shown {
                    current: want,
                    prev,
                    since: Instant::now(),
                },
            );
        }
        // Le cache ne garde que les images affichées (courantes ou en fondu).
        let used: HashSet<&WallKey> = self
            .shown
            .values()
            .flat_map(|s| [Some(&s.current), s.prev.as_ref()])
            .flatten()
            .filter_map(|w| {
                if let Wall::Image(k) = w {
                    Some(k)
                } else {
                    None
                }
            })
            .collect();
        let keep: HashSet<WallKey> = used.into_iter().cloned().collect();
        self.walls
            .retain(|k, _| keep.contains(k) || self.loading.contains(k));
        self.video_walls.retain(|k, _| keep.contains(k));
        self.launcher_runtime
            .backdrops
            .retain(|k, _| self.walls.contains_key(k) || self.video_walls.contains_key(k));
        Task::batch(tasks)
    }

    // -- Widgets ---------------------------------------------------------------

    /// Menu du tray ouvert : relu toutes les 2 s (LayoutUpdated, cases cochées…).
    fn refresh_tray_menu(&mut self) -> Task<Msg> {
        let now = Instant::now();
        if let Some(p) = self.popover.as_mut()
            && let popover::Kind::Menu {
                source: popover::MenuSource::Tray { bus, menu_path },
                ..
            } = &p.kind
            && now.duration_since(p.refreshed) >= Duration::from_secs(2)
        {
            p.refreshed = now;
            let (bus, path, key) = (bus.clone(), menu_path.clone(), p.key.clone());
            return Task::perform(
                async move { crate::tray::menu(&bus, &path).await },
                move |r| match r {
                    Ok(e) => Msg::MenuRefreshed(key.clone(), e),
                    Err(_) => Msg::Noop,
                },
            );
        }
        Task::none()
    }

    /// Quelque chose de l'écran `monitor` se voit : ni session verrouillée,
    /// ni écran éteint, ni fenêtre en plein écran par-dessus le bureau.
    pub(in crate::ui) fn screen_visible(&self, monitor: &str) -> bool {
        if self.locked {
            return false;
        }
        let Some(m) = self.monitors.iter().find(|m| m.name == monitor) else {
            return true;
        };
        !m.dpms_off
            && !self.workspaces.iter().any(|w| {
                w.fullscreen && w.monitor == m.name && (w.name == m.workspace || w.name == m.base)
            })
    }

    /// Une fenêtre en vrai plein écran (pas seulement agrandie) couvre
    /// l'espace affiché de l'écran `monitor` : les calques `top` passent
    /// dessous (HIG PAT-01).
    pub(in crate::ui) fn fullscreen_on(&self, monitor: &str) -> bool {
        self.monitors.iter().any(|m| {
            m.name == monitor
                && (self.fullscreen_spaces.contains(&m.workspace)
                    || (!m.base.is_empty() && self.fullscreen_spaces.contains(&m.base)))
        })
    }

    /// Watcher de la zone de notification tenu par le démon, module de la
    /// barre ou non (MLG-419) : demandé dès le démarrage, et suivi à chaque
    /// relevé avant l'attente du verrou et des écrans éteints (MLG-440) ;
    /// l'hôte suit la barre.
    fn tray_sync(&mut self) -> Task<Msg> {
        let shows_tray = self.bar_has(&config::BarItem::Tray);
        match self.tray_suivi.à_servir(shows_tray) {
            Some(host) if !self.preview => Task::perform(crate::tray::serve(host), |_| Msg::Noop),
            _ => Task::none(),
        }
    }

    fn poll(&mut self) -> Task<Msg> {
        self.poll_at(crate::lock::running())
    }

    /// Relevé périodique, `locked` : le verrou tourne.
    fn poll_at(&mut self, locked: bool) -> Task<Msg> {
        let tray = self.tray_sync();
        // Verrouillée ou écrans éteints : les relevés attendent (rien ne se
        // voit), seuls l'état du verrou et le watcher sont suivis (MLG-136).
        self.locked = locked;
        // Un écran éteint se relit à chaque relevé : Hyprland ne dit pas qu'il
        // se rallume, et le bureau le croirait éteint pour de bon.
        let dark = self.monitors.iter().filter(|m| m.dpms_off).count();
        let screens = if dark > 0 {
            Task::perform(crate::hypr::monitors_async(), |list| {
                if list.is_empty() {
                    Msg::Noop
                } else {
                    Msg::Hypr(hypr::Update::Monitors(list))
                }
            })
        } else {
            Task::none()
        };
        if self.locked || (dark > 0 && dark == self.monitors.len()) {
            // Éteints à la main sans suivi du volume : lui seul se relit
            // encore, il les rallume (`idle_wake_volume`).
            let watched = bar::VOLUME_WATCH.load(std::sync::atomic::Ordering::Relaxed);
            let volume = if self.screens_off.is_some() && !watched {
                Task::perform(bar::read_volume(), Msg::VolumeValue)
            } else {
                Task::none()
            };
            return Task::batch([tray, screens, volume]);
        }
        let refresh = self.refresh_tray_menu();
        // Minimaps vivantes (écran d'organisation, miniatures du sélecteur) :
        // les événements fenêtres rafraîchissent, un rappel périodique les
        // garde à jour même si un événement a été manqué.
        let fresh = if self.overview.is_some()
            || self.cfg.general.workspace_selector == crate::config::WsSelector::Miniatures
        {
            let now = Instant::now();
            let stale = self
                .ws_geos_at
                .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(5));
            if stale {
                self.ws_geos_at = Some(now);
                Task::perform(crate::hypr::window_geometries_async(), |l| {
                    Msg::Overview(crate::ui::overview::OMsg::Geos(l))
                })
            } else {
                Task::none()
            }
        } else {
            Task::none()
        };
        // Verre qui réfracte sur la barre ou le dock : le fond d'écran n'est
        // peint dessous que sans fenêtre derrière (MLG-338). Une fenêtre
        // flottante glissée n'émet rien : relue ici, une fois par relevé.
        let geos = if crate::ui::lens::available()
            && [crate::config::Place::Bar, crate::config::Place::Dock]
                .into_iter()
                .any(|p| crate::ui::tokens::glass(p).refraction > 0.0)
        {
            Task::perform(crate::hypr::window_geometries_async(), Msg::WindowGeos)
        } else {
            Task::none()
        };
        Task::batch([tray, screens, refresh, fresh, geos, self.poll_widgets()])
    }

    fn poll_widgets(&mut self) -> Task<Msg> {
        let now = Instant::now();
        if self.desk_folder_changed(now) {
            return Task::done(Msg::ConfigChanged);
        }
        let mut seen = HashSet::new();
        let mut tasks = Vec::new();
        let raised: Vec<Id> = self.raised.iter().copied().collect();
        let cfg = self.cfg.clone();
        // Widgets à relever : ceux des bureaux affichés, et ceux de la barre (toujours visible).
        let mut todo: Vec<&config::WidgetDef> = Vec::new();
        for id in raised.into_iter().filter(|_| cfg.plugin_on("widgets")) {
            let Some(m) = self.monitor(id) else { continue };
            let mut d = resolve(&cfg, &m.name, &m.workspace);
            self.keep_widgets_of(&m.name, &mut d);
            todo.extend(d.widgets);
        }
        let bar_ids = self.bar_widget_ids();
        todo.extend(cfg.widgets.iter().filter(|w| bar_ids.contains(&w.id)));
        let controls_visible = todo.iter().any(|w| matches!(w.kind, WidgetKind::Controls));
        if controls_visible {
            todo.extend(
                cfg.widgets
                    .iter()
                    .filter(|w| crate::widgets::controls::SOURCES.contains(&w.type_id.as_str())),
            );
        }
        if (self.bar_has(&config::BarItem::Volume)
            || controls_visible
            || self.panorama_volume_shown())
            && !bar::VOLUME_WATCH.load(std::sync::atomic::Ordering::Relaxed)
            && !self.pending_widgets.contains("bar:volume")
            && self
                .last_poll
                .get("bar:volume")
                .is_none_or(|t| now.duration_since(*t) >= Duration::from_secs(2))
        {
            self.pending_widgets.insert("bar:volume".into());
            self.last_poll.insert("bar:volume".into(), now);
            tasks.push(Task::perform(bar::read_volume(), Msg::VolumeValue));
        }
        if (self.bar_has(&config::BarItem::Brightness) || controls_visible)
            && !self.pending_widgets.contains("bar:light")
            && self
                .last_poll
                .get("bar:light")
                .is_none_or(|t| now.duration_since(*t) >= Duration::from_secs(2))
        {
            self.pending_widgets.insert("bar:light".into());
            self.last_poll.insert("bar:light".into(), now);
            // Écrans DDC/CI : relus toutes les 30 s (ddcutil est lent).
            let known = self
                .light_ddc_at
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(30))
                .then(|| self.light.displays.clone());
            if known.is_none() {
                self.light_ddc_at = Some(now);
            }
            tasks.push(Task::perform(bar::read_light(known), Msg::LightValue));
        }
        let shows_tray = self.bar_has(&config::BarItem::Tray);
        if shows_tray
            && !self.pending_widgets.contains("bar:tray")
            && self
                .last_poll
                .get("bar:tray")
                .is_none_or(|t| now.duration_since(*t) >= Duration::from_secs(2))
        {
            self.pending_widgets.insert("bar:tray".into());
            self.last_poll.insert("bar:tray".into(), now);
            tasks.push(Task::perform(
                async {
                    tokio::time::timeout(Duration::from_secs(4), crate::tray::items())
                        .await
                        .unwrap_or_default()
                },
                Msg::TrayItems,
            ));
        }
        {
            for w in todo {
                if self.pending_widgets.contains(&w.id) || !seen.insert(w.id.clone()) {
                    continue;
                }
                if self
                    .last_poll
                    .get(&w.id)
                    .is_some_and(|t| now.duration_since(*t) < w.interval)
                {
                    continue;
                }
                let wid = w.id.clone();
                let generation = self.widget_generation;
                let task: Option<Task<Msg>> = match &w.kind {
                    WidgetKind::Clock { .. }
                    | WidgetKind::Calendar
                    | WidgetKind::Controls
                    | WidgetKind::Launcher => None,
                    WidgetKind::System { show } => {
                        // Lignes selon la taille du widget (HIG SYS-15).
                        let show = widgets::system_items(show, w.family);
                        Some(Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || widgets::sample_system(&show))
                                    .await
                                    .map(widgets::Value::Sys)
                                    .unwrap_or_else(|e| widgets::Value::Error(e.to_string()))
                            },
                            move |v| Msg::WidgetValue(generation, wid.clone(), v),
                        ))
                    }
                    WidgetKind::Media { player } => {
                        let p = player.clone();
                        // La position ne sert qu'aux grandes tailles (HIG SYS-15) :
                        // ailleurs, elle changerait la valeur à chaque relevé et
                        // redessinerait tout pendant la lecture.
                        let progress = matches!(
                            w.family,
                            crate::config::WidgetFamily::Large
                                | crate::config::WidgetFamily::XLarge
                        );
                        Some(Task::perform(
                            async move {
                                let mut v = tokio::time::timeout(
                                    Duration::from_secs(3),
                                    widgets::media(&p),
                                )
                                .await
                                .unwrap_or_else(|_| {
                                    widgets::Value::Error(
                                        crate::i18n::tr("MPRIS : délai dépassé").into(),
                                    )
                                });
                                if !progress && let widgets::Value::Media(Some(mi)) = &mut v {
                                    mi.position = None;
                                }
                                v
                            },
                            move |v| Msg::WidgetValue(generation, wid.clone(), v),
                        ))
                    }
                    WidgetKind::Command { exec, timeout } => {
                        let (c, t) = (exec.clone(), *timeout);
                        Some(Task::perform(
                            async move { widgets::run_command(&c, t).await },
                            move |v| Msg::WidgetValue(generation, wid.clone(), v),
                        ))
                    }
                    WidgetKind::Lua { func, .. } => {
                        let (lua, f) = (self.lua.clone(), *func);
                        Some(Task::perform(
                            async move {
                                match lua.render(f).await {
                                    Ok(r) => widgets::Value::Rich(r),
                                    Err(e) => widgets::Value::Error(e),
                                }
                            },
                            move |v| Msg::WidgetValue(generation, wid.clone(), v),
                        ))
                    }
                };
                if let Some(t) = task {
                    self.last_poll.insert(w.id.clone(), now);
                    self.pending_widgets.insert(w.id.clone());
                    tasks.push(t);
                }
            }
        }
        Task::batch(tasks)
    }

    // -- Icônes ----------------------------------------------------------------

    fn builtin_icon(&mut self, name: &str) -> IconImg {
        match icons::get(name) {
            Some(handle) => {
                self.vectors.push(handle);
                IconImg::Vector(self.vectors.len() - 1)
            }
            None => IconImg::None,
        }
    }

    /// Handle iced pour une image d'icône (SVG ou matricielle), créé une fois.
    fn handle_for(&mut self, p: Option<&std::path::Path>) -> IconImg {
        match p {
            // Icône SmartUI : relue en mémoire, une icône revalidée au même
            // chemin ne doit pas reprendre l'ancienne image en cache.
            Some(p) if crate::smartui::owns(p) => match std::fs::read(p) {
                Ok(bytes) => {
                    self.vectors.push(svg::Handle::from_memory(bytes));
                    IconImg::Vector(self.vectors.len() - 1)
                }
                Err(_) => IconImg::None,
            },
            Some(p) if p.extension().is_some_and(|e| e == "svg" || e == "svgz") => {
                self.vectors.push(svg::Handle::from_path(p));
                IconImg::Vector(self.vectors.len() - 1)
            }
            Some(p) => {
                self.rasters.push(image::Handle::from_path(p));
                IconImg::Raster(self.rasters.len() - 1)
            }
            None => IconImg::None,
        }
    }

    /// Icône d'application (HIG ICO-04) : un SVG est découpé au masque
    /// unique dans sa source, à l'apparence voulue (HIG ICO-10) ; une image
    /// matricielle est marquée, et rendue arrondie par `icon_named` et
    /// `img_element`.
    fn app_handle_for(&mut self, p: Option<&std::path::Path>) -> IconImg {
        let look = self.icon_appearance();
        let masked = p
            .filter(|p| p.extension().is_some_and(|e| e == "svg"))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|src| icons::app_svg(&src, icons::APP_ICON_MASK, look));
        if let Some(src) = masked {
            self.vectors
                .push(svg::Handle::from_memory(src.into_bytes()));
            return IconImg::Vector(self.vectors.len() - 1);
        }
        // Matricielle à une autre apparence que par défaut : ses pixels
        // passés à la matrice, préparés hors du fil de l'interface (HIG
        // ICO-10).
        if let Some(h) = p
            .filter(|p| icons::is_raster(p) && !crate::smartui::owns(p))
            .and_then(|p| icons::app_raster(p, look))
        {
            self.rasters.push(h);
            self.app_rasters.insert(self.rasters.len() - 1);
            return IconImg::Raster(self.rasters.len() - 1);
        }
        let img = self.handle_for(p);
        if let IconImg::Raster(i) = img {
            self.app_rasters.insert(i);
        }
        img
    }

    /// Rayon d'une image matricielle de côté `size` : le masque unique si
    /// c'est une icône d'application (HIG ICO-04).
    fn raster_radius(&self, i: usize, size: f32) -> f32 {
        if self.app_rasters.contains(&i) {
            size * icons::APP_ICON_MASK
        } else {
            0.0
        }
    }

    /// Police de l'interface, à la graisse voulue.
    /// Graisse de la barre et des titres : celle des titres du pack,
    /// semibold par défaut (HIG TYP-05).
    pub(super) fn title_font(&self) -> Font {
        self.ui_font(tokens::weight(tokens::design().typography.title_weight))
    }

    /// Police du titre de page : Bold, réservé à ce titre, que le reste des
    /// titres soit en semibold (HIG TYP-05) ; un pack qui graisse davantage
    /// ses titres garde sa graisse.
    pub(super) fn page_title_font(&self) -> Font {
        self.ui_font(tokens::weight(
            tokens::design().typography.title_weight.max(700),
        ))
    }

    /// Police du texte courant : graisse du thème, un cran au-dessus quand
    /// le rendu du texte renforce le trait (MLG-371) — le moteur de texte de
    /// hyprdesk n'a ni hinting ni assombrissement des fûts.
    pub(super) fn body_font(&self) -> Font {
        let mut w = tokens::design().typography.weight;
        if crate::textrender::setting(&self.cfg.general.font_rendering).weight()
            == crate::textrender::Weight::Stronger
        {
            w = (w + 100).min(900);
        }
        self.ui_font(tokens::weight(w))
    }

    pub(super) fn ui_font(&self, weight: iced::font::Weight) -> Font {
        Font {
            family: iced::font::Family::Name(self.ui_family),
            weight,
            ..Font::DEFAULT
        }
    }

    /// Icône du thème par nom ; les icônes symboliques sont teintées (`tint`).
    pub(super) fn icon_named<'a>(
        &self,
        name: &str,
        size: f32,
        tint: Color,
    ) -> Option<Element<'a, Msg>> {
        self.icon_named_as(name, size, tint)
    }

    /// [`App::icon_named`], pour une vue d'autres messages (composants : Coup
    /// d'œil, menus communs).
    pub(super) fn icon_named_as<'a, M: 'a>(
        &self,
        name: &str,
        size: f32,
        tint: Color,
    ) -> Option<Element<'a, M>> {
        match self.named_icons.get(name).copied()? {
            IconImg::Vector(i) => {
                let bare = name.strip_prefix(APP_ICON_KEY).unwrap_or(name);
                let symbolic = bare.ends_with("-symbolic") || icons::get(bare).is_some();
                Some(
                    svg(self.vectors[i].clone())
                        .width(size)
                        .height(size)
                        .style(move |_, _| svg::Style {
                            color: symbolic.then_some(tint),
                        })
                        .into(),
                )
            }
            IconImg::Raster(i) => Some(
                image(self.rasters[i].clone())
                    .width(size)
                    .height(size)
                    .border_radius(self.raster_radius(i, size))
                    .into(),
            ),
            IconImg::None => None,
        }
    }

    /// `icon_named` à côté d'un texte de graisse `weight` (HIG ICO-12) : un
    /// glyphe du jeu prend le trait de cette graisse, une icône du thème
    /// reste telle quelle. Le glyphe résolu par `want_icon` reste la clé :
    /// la variante, de contenu stable, est rastérisée une fois par iced.
    pub(super) fn icon_named_weighted<'a>(
        &self,
        name: &str,
        size: f32,
        tint: Color,
        weight: iced::font::Weight,
    ) -> Option<Element<'a, Msg>> {
        let builtin = builtin_glyph(name).filter(|_| {
            weight != iced::font::Weight::Normal && self.named_icons.contains_key(name)
        });
        match builtin {
            Some(bare) => icons::glyph_weighted(bare, size, tint, weight),
            None => self.icon_named(name, size, tint),
        }
    }

    /// Échelle entière des icônes d'après les écrans (HIG ICO-01).
    pub(super) fn icon_scale(&self) -> u16 {
        icon_scale_of(self.monitors.iter().map(|m| f64::from(m.scale)))
    }

    /// Apparence des icônes d'application (HIG ICO-10) : le réglage
    /// `icons.appearance`, `auto` résolu par la variante du pack actif (à
    /// défaut, la clarté du fond du thème, comme `mode_wallpaper`) ; la
    /// teinte prend l'accent de la palette en place.
    pub(super) fn icon_appearance(&self) -> icons::Appearance {
        let g = &self.cfg.general;
        let dark = match &self.theme_variant {
            Some(v) => v == "dark",
            None => crate::theme_engine::color::luminance(g.theme.bg) <= 0.4,
        };
        icons::Appearance::resolve(
            &crate::design_options::choice(g, "icons.appearance"),
            dark,
            tone::rgba("accent"),
        )
    }

    /// Relit les icônes d'application déjà chargées si leur apparence a
    /// changé (variante du thème, accent) ; rien avant le premier chargement.
    pub(super) fn refresh_icon_appearance(&mut self) -> Task<Msg> {
        if self.icons_gen > 0 && self.icon_appearance() != self.icon_appearance_seen {
            self.reload_icons()
        } else {
            Task::none()
        }
    }

    /// Taille cherchée d'une icône de classe : la plus grande affichée (dock
    /// grossi au survol, 48 au moins), à l'échelle (HIG ICO-01).
    pub(super) fn class_icon_px(&self) -> u16 {
        let dock = f32::from(self.cfg.general.launcher.size)
            * (crate::design_options::num(&self.cfg.general, "dock.magnify") as f32).max(1.0);
        icon_px(dock.max(48.0), self.icon_scale())
    }

    /// Clé d'une icône nommée demandée comme icône d'application : elle prend
    /// le masque unique, le même nom demandé ailleurs non (HIG ICO-04).
    pub(super) fn app_icon_key(name: &str) -> String {
        format!("{APP_ICON_KEY}{name}")
    }

    /// Résout une icône par nom (une fois), hors du thread UI.
    pub(super) fn want_icon(&mut self, name: &str) -> Task<Msg> {
        if self.named_icons.contains_key(name) || self.named_pending.contains(name) {
            return Task::none();
        }
        // Icône d'interface : le jeu de hyprdesk d'abord (cohérence graphique),
        // sans passer par le thème d'icônes ; jugée sur le nom nu, même
        // demandée comme icône d'application (sans masque alors).
        if let Some(bare) = builtin_glyph(name) {
            let img = self.builtin_icon(bare);
            self.named_icons.insert(name.to_string(), img);
            return Task::none();
        }
        self.named_pending.insert(name.to_string());
        // Taille en pixels réels (HIG ICO-01) : le lanceur affiche ses
        // icônes jusqu'à 64, les autres icônes nommées vers 32.
        let px = icon_px(
            if name.starts_with(APP_ICON_KEY) {
                LAUNCHER_ICON_MAX
            } else {
                32.0
            },
            self.icon_scale(),
        );
        let (key, n, theme, gen_) = (
            name.to_string(),
            name.strip_prefix(APP_ICON_KEY).unwrap_or(name).to_string(),
            self.cfg.general.icon_theme.clone(),
            self.icons_gen,
        );
        // Icône d'application : préparée à son apparence (HIG ICO-10).
        let look = name
            .starts_with(APP_ICON_KEY)
            .then(|| self.icon_appearance());
        Task::perform(
            async move {
                let n2 = n;
                let p = tokio::task::spawn_blocking(move || {
                    // Repli : le thème par défaut. Jamais la version en couleur
                    // d'une icône symbolique : elle détonnerait dans la barre.
                    let p = launch::lookup_icon(&n2, theme.as_deref(), px)
                        .or_else(|| launch::lookup_icon(&n2, Some("Adwaita"), px));
                    if let Some(look) = look {
                        icons::prepare_app_raster(p.as_deref(), look);
                    }
                    p
                })
                .await
                .ok()
                .flatten();
                (key, p)
            },
            move |(n, p)| Msg::IconResolved(gen_, n, p),
        )
    }

    /// Icône d'interface de `UI_ICONS` (index `idx`) : le glyphe de hyprdesk,
    /// teinté `tint` comme toute commande ; à défaut seulement, l'icône du
    /// thème, sans teinte, fondue de `alpha`.
    fn ui_icon(&self, idx: usize, size: f32, alpha: f32, tint: Color) -> Option<Element<'_, Msg>> {
        match UI_ICONS.get(idx).filter(|n| icons::get(n).is_some()) {
            Some(name) => icons::glyph(name, size, tint),
            None => self.img_element(
                self.ui_imgs.get(idx).copied().unwrap_or(IconImg::None),
                size,
                alpha,
            ),
        }
    }

    fn img_element(&self, img: IconImg, size: f32, alpha: f32) -> Option<Element<'_, Msg>> {
        match img {
            IconImg::Raster(i) => Some(
                image(self.rasters[i].clone())
                    .width(size)
                    .height(size)
                    .opacity(alpha)
                    .border_radius(self.raster_radius(i, size))
                    .into(),
            ),
            IconImg::Vector(i) => Some(
                svg(self.vectors[i].clone())
                    .width(size)
                    .height(size)
                    .opacity(alpha)
                    .into(),
            ),
            IconImg::None => None,
        }
    }

    /// Fenêtre au premier plan, la souris dessus.
    fn bring_front(addr: String) -> Task<Msg> {
        Task::perform(
            async move {
                if let Ok(Err(e)) =
                    tokio::task::spawn_blocking(move || hypr::bring_front(&addr)).await
                {
                    tracing::warn!("{}", crate::tr!("focus : {e}", e = e));
                }
            },
            |_| Msg::Noop,
        )
    }

    fn launch(&mut self, idx: usize) -> Task<Msg> {
        self.launch_from(None, idx)
    }

    /// Lance l'icône `idx` du bureau `desk` : la fenêtre s'ouvre sur le
    /// workspace de cet écran (pas sur celui qui a le focus, souvent
    /// l'autre écran), donc dans son dock. Le bureau garde son mode.
    pub(super) fn launch_from(&mut self, desk: Option<Id>, idx: usize) -> Task<Msg> {
        let Some(r) = self.desk.icons.get(idx) else {
            return Task::none();
        };
        let cmd = r.command.clone();
        let target = desk.and_then(|d| self.monitor(d)).cloned();
        self.run_from_desktop_on(cmd, true, target.as_ref(), |_| Msg::Noop)
    }

    /// Lance une commande depuis le bureau. S'il reste affiché, la fenêtre
    /// s'y ouvre flottante et centrée (option `float_launched`) : le bureau
    /// la contient.
    pub(super) fn run_from_desktop(&self, cmd: String, stays: bool) -> Task<Msg> {
        self.run_from_desktop_result(cmd, stays, |_| Msg::Noop)
    }

    pub(super) fn run_from_desktop_result(
        &self,
        cmd: String,
        stays: bool,
        then: impl FnOnce(Result<(), String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        self.run_from_desktop_on(cmd, stays, None, then)
    }

    /// `target` : écran du bureau d'où l'on lance (son workspace reçoit la
    /// fenêtre, sa taille la dimensionne) ; sinon l'écran qui a le focus.
    /// `then` reçoit `Err` et la cause quand Hyprland refuse la commande,
    /// pour qui doit l'annoncer (HIG PAT-08).
    pub(super) fn run_from_desktop_on(
        &self,
        cmd: String,
        stays: bool,
        target: Option<&Monitor>,
        then: impl FnOnce(Result<(), String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        let screen = target.or_else(|| self.monitors.iter().find(|m| m.focused));
        let size = (stays && self.cfg.general.float_launched)
            .then(|| {
                screen.map(|m| {
                    (
                        (m.width as f32 * 0.6) as u32,
                        (m.height as f32 * 0.7) as u32,
                    )
                })
            })
            .flatten();
        let ws = target.map(|m| m.workspace.clone());
        tracing::info!("{}", crate::tr!("lancement : {cmd}", cmd = cmd));
        let from = target.map_or_else(|| self.mode(), |m| self.monitor_mode(&m.name));
        if from == DesktopMode::FullDesktop {
            self.launch_front.arm(Instant::now());
        }
        Task::perform(
            async move {
                let r = tokio::task::spawn_blocking(move || {
                    // Une scope par application (HyprPerf, MLG-526) : le
                    // groupe de sa règle, sinon app.slice.
                    // Sans XDG_ACTIVATION_TOKEN : GTK rejouerait celui de son premier
                    // lancement, déjà consommé ; sans lui il en demande un neuf.
                    let cmd = hyprdesk_perfmon::regles::commande_de_lancement(&cmd, None);
                    match (size, ws) {
                        (Some((w, h)), ws) => hypr::exec_floating(&cmd, w, h, ws.as_deref()),
                        (None, Some(ws)) => hypr::exec_on(&cmd, &ws),
                        (None, None) => hypr::exec(&cmd),
                    }
                })
                .await;
                match r {
                    Ok(Err(e)) => {
                        tracing::warn!("{}", crate::tr!("lancement : {e}", e = e));
                        Err(e.to_string())
                    }
                    Err(e) => {
                        tracing::warn!("{}", crate::tr!("lancement : {e}", e = e));
                        Err(e.to_string())
                    }
                    Ok(Ok(())) => Ok(()),
                }
            },
            then,
        )
    }

    // -- Mise à jour -------------------------------------------------------------

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let started = Instant::now();
        let name = msg_name(&msg);
        // Commande reçue (raccourci, CLI) : nommée dans le journal, pour
        // savoir si un raccourci est arrivé jusqu'ici (MLG-206).
        if let Msg::Control(c) = &msg {
            tracing::debug!(command = c.as_str(), "commande reçue");
            // Essai de la visite guidée (HIG DAT-11).
            self.tour_note(c);
        }
        self.count_msg(&msg);
        let mut damage = self.damage_of(&msg);
        // Une trame qui solde une animation (surface fermée, fenêtres
        // replacées) redessine tout, une fois.
        let before = matches!(msg, Msg::Frame).then(|| self.frame_state());
        let t = self.update_inner(msg);
        if before.is_some_and(|b| b != self.frame_state()) {
            damage = Damage::All;
        }
        // Rien à redessiner, ou seulement des bureaux (trame vidéo) : l'arbre
        // d'accessibilité, fait de la barre et du dock, n'a pas changé.
        let still = !matches!(damage, Damage::All);
        match damage {
            Damage::All => iced_layershell::damage::all(),
            Damage::None => iced_layershell::damage::none(),
            Damage::Only(ids) => iced_layershell::damage::only(ids),
        }
        self.publish_status();
        if !still {
            self.a11y_publish();
        }
        self.voice_publish();
        let t = Task::batch([
            t,
            self.sync_hyprbars(),
            self.sync_desktop_focus(),
            self.sync_drag_ghost(),
            self.panorama_look_desk(),
        ]);
        tracing::trace!(
            message = name,
            update_us = started.elapsed().as_micros() as u64,
            "UI update"
        );
        t
    }

    /// Surfaces que `msg` peut changer, avant de le traiter (MLG-131). Tout
    /// message non listé redessine tout : un oubli coûte, il ne casse rien.
    /// Un glissé est en cours : les mouvements du pointeur passent jusqu'à
    /// `update` (sinon l'abonnement les écarte, pour ne pas tout redessiner à
    /// chaque mouvement). Le lasso du bureau en est (MLG-511) : sans lui, son
    /// rectangle ne suivait pas le pointeur.
    pub(in crate::ui) fn tracks_pointer(&self) -> bool {
        self.desk.tracks_pointer()
            || self.wdrag.is_some()
            || self.overview.as_ref().is_some_and(|o| o.press.is_some())
            || self.expose.as_ref().is_some_and(|e| e.press.is_some())
    }

    /// Surfaces dont une animation est en cours, ou finie depuis la dernière
    /// trame (MLG-805). Une animation nouvelle s'ajoute ici et dans
    /// [`Self::animating`] : `chaque_animation_redessine_sa_surface` le vérifie.
    fn frame_damage(&mut self) -> Damage {
        // Panneaux du style Convexe : barre, cadre et dock bougent ensemble.
        if self.convex_options().is_some() && self.convex_animating() {
            return Damage::All;
        }
        let now = Instant::now();
        let last = self.last_frame.replace(now);
        let mut ids: HashSet<Id> = HashSet::new();
        // Le bureau apparaît ou disparaît : son fond, et le dock avec lui.
        if self.fade.is_some() {
            ids.extend(self.surfaces.keys());
            ids.extend(self.launcher_surfaces.keys());
        }
        // Fondu enchaîné d'un fond d'écran.
        ids.extend(
            self.surfaces
                .iter()
                .filter(|(_, m)| self.shown.get(*m).is_some_and(|s| s.prev.is_some()))
                .map(|(id, _)| *id),
        );
        if self.panel_fade.is_some() {
            ids.extend(self.panel.as_ref().map(|p| p.surface));
        }
        // Commandes à bascule : dans un menu de la barre, un widget du bureau
        // ou un panneau du style Convexe.
        let mut controls =
            !self.control_since.is_empty() && self.cfg.general.transition != Transition::None;
        for (key, _) in self.hover_fades.iter().filter(|(_, f)| f.moved_since(last)) {
            if let Some(rest) = key.strip_prefix("desktop:") {
                ids.extend(
                    self.surfaces
                        .keys()
                        .filter(|id| rest.starts_with(&format!("{id:?}:"))),
                );
            } else if let Some(rest) = key.strip_prefix("dock-wave:") {
                ids.extend(self.docks_of(|m| rest.starts_with(&format!("{m}:"))));
            } else if key.starts_with("toggle:") {
                controls = true;
            } else {
                return Damage::All;
            }
        }
        if controls {
            ids.extend(self.popover.as_ref().map(|p| p.win));
            ids.extend(self.convex_frames.keys());
            if self
                .cfg
                .widgets
                .iter()
                .any(|w| matches!(w.kind, WidgetKind::Controls))
            {
                ids.extend(self.surfaces.keys());
            }
        }
        // Dock : apparition, lancements en cours, bulle.
        let docks = &self.launcher_runtime.docks;
        ids.extend(self.docks_of(|m| docks.get(m).is_some_and(|f| f.moved_since(last))));
        if !self.launcher_runtime.launches.is_empty() {
            ids.extend(self.launcher_surfaces.keys());
            ids.extend(self.launcher_popup.as_ref().map(|p| p.id));
        }
        ids.extend(
            self.launcher_popup
                .as_ref()
                .filter(|p| p.fade.moved_since(last))
                .map(|p| p.id),
        );
        // Ses trames suivent le dessin d'une surface : sans elle, plus aucune.
        if self.launcher_animating() && self.convex_options().is_none() {
            ids.extend(self.launcher_driver());
        }
        if self.toasts_animating() {
            ids.extend(self.toasts.win);
        }
        // La barre s'efface derrière un menu qui sort d'elle.
        if let Some(p) = self.popover.as_ref().filter(|p| p.animating(now)) {
            ids.extend([p.win, p.bar]);
        }
        ids.extend(
            self.search
                .as_ref()
                .filter(|s| {
                    [s.visibility, s.opening]
                        .iter()
                        .flatten()
                        .any(|f| f.moved_since(last))
                })
                .map(|s| s.win),
        );
        ids.extend(
            self.overview
                .as_ref()
                .filter(|o| o.visibility.moved_since(last))
                .map(|o| o.win),
        );
        ids.extend(
            self.expose
                .as_ref()
                .filter(|e| e.visibility.moved_since(last))
                .map(|e| e.win),
        );
        ids.extend(
            self.quicklook
                .as_ref()
                .filter(|q| q.opening.moved_since(last))
                .map(|q| q.win),
        );
        ids.extend(
            self.space_map
                .as_ref()
                .filter(|c| c.moved_since(last))
                .map(|c| c.win),
        );
        Damage::Only(ids.into_iter().collect())
    }

    fn docks_of(&self, monitor: impl Fn(&str) -> bool) -> Vec<Id> {
        self.launcher_surfaces
            .iter()
            .filter(|(_, s)| monitor(&s.monitor))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Le dock dont le dessin donne les trames ([`Self::subscription`]) :
    /// celui de l'écran actif, sinon le premier, sinon la bulle.
    fn launcher_driver(&self) -> Option<Id> {
        let focused = self
            .monitors
            .iter()
            .find(|m| m.focused)
            .map(|m| m.name.as_str());
        self.launcher_surfaces
            .iter()
            .find(|(_, s)| Some(s.monitor.as_str()) == focused)
            .or_else(|| self.launcher_surfaces.iter().next())
            .map(|(id, _)| *id)
            .or_else(|| self.launcher_popup.as_ref().map(|p| p.id))
    }

    /// Ce qu'une trame solde quand une animation se termine.
    fn frame_state(&self) -> impl PartialEq + use<> {
        (
            [
                self.panel.is_some(),
                self.launcher_popup.is_some(),
                self.popover.is_some(),
                self.toasts.win.is_some(),
                self.search.is_some(),
                self.overview.is_some(),
                self.expose.is_some(),
                self.fade.is_some(),
            ],
            self.launcher_runtime.launches.len(),
            self.shown.values().filter(|s| s.prev.is_some()).count(),
        )
    }

    fn damage_of(&mut self, msg: &Msg) -> Damage {
        match msg {
            Msg::Frame => self.frame_damage(),
            Msg::SpaceMapEnd(turn) => match &self.space_map {
                Some(c) if c.is_turn(*turn) => Damage::Only(vec![c.win]),
                _ => Damage::None,
            },
            // Courbes, onde et halo du Panorama : ses surfaces seules.
            Msg::Panorama(panorama::PMsg::GraphFrame) => Damage::Only(
                self.panorama
                    .surfaces
                    .keys()
                    .chain(self.panorama.halo.keys())
                    .copied()
                    .chain(self.panorama.preview.map(|p| p.win))
                    .collect(),
            ),
            Msg::Noop
            | Msg::DrawerFullscreen(..)
            | Msg::DrawerFloats(..)
            // Lu toutes les trois secondes par la fenêtre des Réglages.
            | Msg::Control(control::Command::SettingsState) => Damage::None,
            // Fantôme de HyprFiles : sa surface seule, à chaque trame.
            Msg::Desk(desktop::DMsg::GhostTick) | Msg::SnapDragTick => Damage::None,
            Msg::SnapDragAt(at) => match self.snap_drag_damage(*at) {
                Some(id) => Damage::Only(vec![id]),
                None => Damage::None,
            },
            // Seule la zone d'ancrage change, et sa surface se ferme.
            Msg::Hypr(hypr::Update::TitleDrag(_)) => Damage::None,
            Msg::Desk(desktop::DMsg::GhostAt(_)) => match self.files_ghost_surface() {
                Some(id) => Damage::Only(vec![id]),
                None => Damage::None,
            },
            // Temps d'écran : des comptes, rien à l'écran (le volet ouvert
            // se relit lui-même).
            Msg::ScreenIdle(_) | Msg::ScreenTick | Msg::ScreenTimeInit(..) => Damage::None,
            // Relevés : rien à redessiner s'ils n'ont pas changé.
            Msg::VolumeValue(v) if *v == self.volume => Damage::None,
            Msg::LightValue(l) if *l == self.light => Damage::None,
            Msg::TrayItems(items) if *items == self.tray => Damage::None,
            Msg::IndexStatus(st) if *st == self.index_status => Damage::None,
            // Fenêtres immobiles : le verre n'a rien à redessiner (MLG-338).
            Msg::WindowGeos(l) if *l == self.window_geos => Damage::None,
            // État de Hyprland inchangé (titre de fenêtre, rafale déjà vue).
            Msg::Hypr(hypr::Update::ActiveWindow(w)) if *w == self.active_window => Damage::None,
            Msg::Hypr(hypr::Update::Workspaces(l)) if *l == self.workspaces => Damage::None,
            Msg::GlobalMenuRead(m) if *m == self.global_menu => Damage::None,
            Msg::GlobalMenu(crate::globalmenu::Notice::Changed) => Damage::None,
            Msg::WidgetValue(generation, id, v)
                if *generation != self.widget_generation || self.values.get(id) == Some(v) =>
            {
                Damage::None
            }
            // Relevé périodique : les valeurs reviennent par leurs propres
            // messages ; seule l'horloge, lue au dessin, compte ici.
            Msg::Poll => {
                let now = clock_signature();
                if now == self.last_clock {
                    Damage::None
                } else {
                    self.last_clock = now;
                    Damage::All
                }
            }
            // Échéance des bulles : rien à redessiner si aucune n'expire.
            Msg::Toasts(toasts::TMsg::Tick)
                if !self.toasts.list.iter().any(|t| {
                    toasts::lifetime_for(&self.cfg.general, t)
                        .is_some_and(|l| t.since.elapsed() >= l)
                }) =>
            {
                Damage::None
            }
            Msg::Rotate => {
                let now = Instant::now();
                if self.rot.values().any(|r| now >= r.next) {
                    Damage::All
                } else {
                    Damage::None
                }
            }
            // Trame vidéo : les seuls bureaux des écrans qui montrent ce fond.
            Msg::VideoFrame(source, _) => {
                let monitors: HashSet<&str> = self
                    .shown
                    .iter()
                    .filter(|(_, s)| {
                        [Some(&s.current), s.prev.as_ref()]
                            .into_iter()
                            .flatten()
                            .any(|w| matches!(w, Wall::Image(k) if video_source(k) == *source))
                    })
                    .map(|(m, _)| m.as_str())
                    .collect();
                Damage::Only(
                    self.surfaces
                        .iter()
                        .filter(|(_, m)| monitors.contains(m.as_str()))
                        .map(|(id, _)| *id)
                        .collect(),
                )
            }
            // Lecteur du Coup d'œil (MLG-437) : sa seule fenêtre, trente fois
            // par seconde pendant une vidéo.
            Msg::QuickLook(
                quicklook::QlMsg::Lecteur(..)
                | quicklook::QlMsg::Glisse(_)
                | quicklook::QlMsg::Volume(_),
            ) => match &self.quicklook {
                Some(q) => Damage::Only(vec![q.win]),
                None => Damage::None,
            },
            _ => Damage::All,
        }
    }

    fn update_inner(&mut self, msg: Msg) -> Task<Msg> {
        kinetic::note_event(&msg);
        match msg {
            Msg::IndexStatus(st) => {
                self.index_status = st.clone();
                if let Some(p) = self.panel.as_mut() {
                    p.index.status = st;
                }
                Task::none()
            }
            Msg::Control(c) => match c {
                // Le raccourci d'un mode y mène, ou rend no-desktop s'il y est déjà.
                control::Command::Toggle => {
                    if self.mode() == DesktopMode::FullDesktop {
                        self.hide()
                    } else {
                        self.show()
                    }
                }
                // Ouvert au clavier, le dock prend le clavier (première case
                // choisie) : aucune souris nécessaire pour s'en servir.
                control::Command::ToggleLauncher => {
                    if self.mode() == DesktopMode::LauncherOnly {
                        self.hide()
                    } else {
                        let grab = self.launcher_grab_focused();
                        Task::batch([self.show_with_windows(), grab])
                    }
                }
                control::Command::Show => self.show(),
                control::Command::Hide => self.hide(),
                // Au clavier (raccourci, hyprdesk launcher-only), le dock prend
                // le clavier ; d'un clic (barre), il le laisse aux fenêtres.
                control::Command::LauncherOnly => {
                    if self.mode() == DesktopMode::LauncherOnly || self.click_monitor.is_some() {
                        return self.show_with_windows();
                    }
                    let grab = self.launcher_grab_focused();
                    Task::batch([self.show_with_windows(), grab])
                }
                // Mode suivant (SUPER + D, MLG-108) : au clavier, le dock
                // prend le clavier en launcher-only, comme SUPER + ALT + D.
                control::Command::Cycle => match self.mode().next() {
                    DesktopMode::LauncherOnly if self.click_monitor.is_none() => {
                        let grab = self.launcher_grab_focused();
                        Task::batch([self.show_with_windows(), grab])
                    }
                    m => self.set_mode(m),
                },
                control::Command::Reload => self.load_config(),
                control::Command::Quit | control::Command::Restart => {
                    if self.in_submap {
                        drop(self.windows.submap(false));
                    }
                    // Les barres de titre et le focus du style partent avec lui.
                    let bars = std::mem::take(&mut self.hyprbars_on)
                        .then(|| self.cfg.general.hyprbars_path.clone());
                    let blur = self.blur_optimizations();
                    // Rien ne doit rester de côté après l'arrêt, ni caché avec le
                    // bureau, ni flottant à cause de lui.
                    Self::window_result(self.windows.release())
                        .chain(Self::window_result(self.windows.unpark()))
                        .chain(self.restore_stash(None))
                        .chain(Task::perform(
                            async move {
                                crate::session::stop_all().await;
                                if let Ok(Err(e)) = crate::desktop_focus::ORDER
                                    .run(crate::desktop_focus::restore)
                                    .await
                                {
                                    tracing::warn!("{e}");
                                }
                                if let Some(custom) = bars
                                    && let Ok(Err(e)) = crate::hyprbars::ORDER
                                        .run(move || crate::hyprbars::unload(&custom, blur))
                                        .await
                                {
                                    tracing::warn!("{e}");
                                }
                                let _ = tokio::task::spawn_blocking(hypr::remove_keys).await;
                                let _ = tokio::task::spawn_blocking(hypr::remove_rules).await;
                                let _ = tokio::task::spawn_blocking(|| {
                                    crate::lid::install_binds(&Default::default())
                                })
                                .await;
                                let _ = tokio::task::spawn_blocking(|| hypr::set_desktop_gaps(&[]))
                                    .await;
                            },
                            |_| Msg::Noop,
                        ))
                        .chain(iced::exit())
                }
                control::Command::Status => Task::none(),
                // `hyprdesk a11y dump` : l'arbre est calculé même sans
                // lecteur d'écran, puis la commande est réveillée.
                control::Command::A11yDump => {
                    crate::a11y::publish(self.a11y_surfaces());
                    crate::a11y::dumped().notify_waiters();
                    Task::none()
                }
                control::Command::ScreensOff => self.screens_off(),
                control::Command::Identify(true) => Self::detect_screens().chain(Task::done(
                    plugins::screens::wrap(plugins::screens::Msg::Identify),
                )),
                control::Command::Identify(false) => self.close_identify(),
                control::Command::SettingsState => {
                    match serde_json::to_string(&self.etat_reglages()) {
                        Ok(j) => control::answer_state(&j),
                        Err(e) => tracing::warn!("{e}"),
                    }
                    Task::none()
                }
                control::Command::DropQuery(q) => self.desk_drop_query(q),
                control::Command::DragGhost(q) => self.files_ghost_request(&q),
                control::Command::FilesSelection(q) => self.panorama_look_files(&q),
                control::Command::ColorTest => {
                    self.colors_update(if self.color_test.wins.is_empty() {
                        plugins::colors::Msg::TestOpen
                    } else {
                        plugins::colors::Msg::TestClose
                    })
                }
                control::Command::ScreenMatch(a) => self.accord_command(&a),
                control::Command::ForgetWindowPlaces => Self::window_result(self.windows.forget()),
                control::Command::Defaults(t) => self.after_defaults(&t),
                control::Command::Problem(t) => self.show_problem(t, false),
                control::Command::ProblemShow(t) => self.show_problem(t, true),
                control::Command::Osd(line) => match osd::parse(&line) {
                    Some((kind, value, muted)) => self.show_osd(kind, value, muted),
                    None => Task::none(),
                },
                control::Command::Menu(kind) => {
                    self.open_menu_by_type(crate::widgets::plugins::canonical(&kind))
                }
                control::Command::Assistant => self.open_assistant(),
                // Visite guidée : les réglages s'ouvrent, puis la première étape.
                control::Command::Search => self.toggle_search(),
                control::Command::Files => self.open_search_with(":f "),
                control::Command::Clipboard => self.open_search_with(":clip "),
                // Le même raccourci referme le visualiseur (MLG-365).
                control::Command::Characters
                    if self
                        .search
                        .as_ref()
                        .is_some_and(|s| crate::charview::query(&s.query).is_some()) =>
                {
                    self.close_search()
                }
                control::Command::Characters => self.open_search_with(":e "),
                control::Command::Mymfa(a) => match a.as_str() {
                    "lock" => self.mfa_update(mymfa::MMsg::Lock),
                    "setup" => self.mfa_update(mymfa::MMsg::Setup(None)),
                    a if a.starts_with("setup ") => {
                        self.mfa_update(mymfa::MMsg::Setup(Some(a[6..].trim().into())))
                    }
                    "open" => self.mfa_fenetre_open(),
                    "codes" => self.open_search_with(":2fa "),
                    "logins" => self.open_search_with(":mdp "),
                    _ => self.mfa_update(mymfa::MMsg::Ask),
                },
                control::Command::Apps => self.toggle_apps(),
                control::Command::Panorama(a) => self.panorama_command(&a),
                control::Command::Ask(origin, text) => self.show_problem_from(&origin, text, true),
                control::Command::Notifications(a) => {
                    self.toasts.command(&a);
                    // Le résumé du Silence (HIG PAT-20) se pose par `dnd off` : la couche suit.
                    self.sync_toasts()
                }
                control::Command::Overview => {
                    let cmd = self.cfg.general.overview_command.trim().to_string();
                    if cmd.is_empty() {
                        // SUPER+Tab : l'écran « Espaces de travail » (Alt+Tab
                        // garde le sélecteur de fenêtres).
                        if self.overview.is_some() {
                            return self.close_overview();
                        }
                        self.open_overview()
                    } else {
                        Task::perform(
                            async move {
                                let _ = tokio::task::spawn_blocking(move || hypr::exec(&cmd)).await;
                            },
                            |_| Msg::Noop,
                        )
                    }
                }
                control::Command::Expose(all) => self.expose_toggle(all),
                c @ (control::Command::Layout(_)
                | control::Command::Universe(_)
                | control::Command::Workspaces(_)) => self.space_command(&c),
                control::Command::Switch(back) => self.switch_windows(back),
                control::Command::Snap(key) => self.snap_window(key),
                // Boîte « Forcer à quitter » (HIG ENT-10) : ouvre, ou referme.
                control::Command::ForceQuit => self.force_quit_toggle(),
                control::Command::Islands => self.islands_toggle(),
                // Coup d'œil (MLG-362) : le premier chemin, les autres en voisins.
                // Comme « Forcer à quitter », la même commande referme la carte
                // (fermeture sans clavier, utile aux scripts et aux essais).
                control::Command::QuickLook(paths) => {
                    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
                    if self.quicklook.as_ref().is_some_and(|q| q.paths == paths) {
                        return self.close_quicklook();
                    }
                    // Centré sur la fenêtre qui le demande (gestionnaire de
                    // fichiers, terminal), focalisée juste avant lui (MLG-435).
                    self.quicklook_open(paths, 0, crate::portal_fenetre::Ancre::Précédente)
                }
                // Accès clavier complet (HIG ENT-01) : bascule, enregistre, annonce.
                control::Command::KeyboardAccess => self.keyboard_access_toggle(),
                control::Command::Wizard => self.open_wizard(),
                control::Command::Tour => {
                    let o = self.open_panel();
                    Task::batch([
                        o,
                        Task::done(Msg::Panel(PanelMsg::Tour(tour::TourMsg::Start))),
                    ])
                }
                // Les Réglages dans leur programme (MLG-799).
                control::Command::Settings(page) if self.reglages_en_fenetre() => {
                    self.ouvrir_reglages(&page)
                }
                control::Command::ToggleSettings if self.reglages_en_fenetre() => {
                    self.ouvrir_reglages(reglages::BASCULE)
                }
                control::Command::Focus(kind)
                    if kind == "settings" && self.reglages_en_fenetre() =>
                {
                    self.ouvrir_reglages("")
                }
                // Les réglages s'ouvrent sans changer le mode du bureau.
                control::Command::Settings(tab) if tab.starts_with('?') => {
                    // « ?mots » : Réglages ouverts sur la recherche.
                    let o = self.open_panel();
                    let q = tab[1..].trim().to_string();
                    Task::batch([o, Task::done(Msg::Panel(PanelMsg::Search(q)))])
                }
                // Le raccourci fait comme le bouton de la barre : un second
                // appui referme le tiroir.
                control::Command::ToggleSettings => self.toggle_panel(),
                // Le clavier va à une surface du shell (HIG ENT-02). Contrairement
                // à `toggle-settings`, rien ne se referme et le mode du bureau ne
                // bascule pas : la surface s'ouvre s'il le faut et prend le clavier.
                control::Command::Focus(kind) => match kind.as_str() {
                    "bar" => self.bar_focus(),
                    "dock" => self.launcher_focus(),
                    "notifications" => self.focus_notifications(),
                    "settings" => self.focus_panel(),
                    _ => Task::none(),
                },
                control::Command::Settings(tab) => {
                    let s = Task::none();
                    let o = self.open_panel();
                    // « paquet/onglet?mots » : la page d'un résultat du
                    // lanceur, ses mots surlignés.
                    let (tab, mots) = tab.split_once('?').unwrap_or((tab.as_str(), ""));
                    // « paquet/onglet » ; paquet inconnu : l'onglet Bureau.
                    let (pkg, sub) = tab.split_once('/').unwrap_or((tab, ""));
                    let tab = plugins::find(pkg).map_or("desktop", |p| p.id);
                    if let Some(sub) = plugins::find_tab(tab, sub) {
                        self.subtabs.insert(tab, sub);
                        // Un onglet avancé demandé par son nom s'affiche.
                        self.adv_reveal(tab, Some(sub), None);
                    }
                    let trouve = settings_search::search(mots, |id| self.cfg.plugin_on(id))
                        .into_iter()
                        .find(|e| e.page == tab && (sub.is_empty() || e.tab == Some(sub)));
                    if let Some(e) = trouve {
                        return Task::batch([
                            s,
                            o,
                            Task::done(Msg::Panel(PanelMsg::Search(mots.to_string())))
                                .chain(Task::done(Msg::Panel(PanelMsg::SearchOpen(e)))),
                        ]);
                    }
                    // Une page demandée se montre : la recherche laissée dans la
                    // fenêtre la cacherait.
                    if let Some(p) = self.panel.as_mut() {
                        p.search.clear();
                        p.search_list = false;
                    }
                    Task::batch([s, o, Task::done(Msg::Panel(PanelMsg::Tab(tab)))])
                }
            },
            Msg::Hypr(hypr::Update::Monitors(list)) => self.set_monitors(list),
            Msg::Hypr(hypr::Update::Workspaces(list)) => {
                // La vue d'ensemble garde sa carte choisie (HIG ENT-14).
                let before = self.overview.is_some().then(|| self.overview_cards());
                self.workspaces = list;
                if let Some(before) = before {
                    self.overview_follow(&before);
                }
                // Plein écran sur l'écran d'un tiroir : ramené hors du tiroir ;
                // fenêtres retenues : relâchées dès qu'elles en sortent.
                let drawer_fs = self
                    .workspaces
                    .iter()
                    .any(|w| w.fullscreen && self.window_gaps.iter().any(|(m, _)| *m == w.monitor));
                if drawer_fs || !self.fs_held.is_empty() {
                    self.fit_drawer_fullscreen()
                } else {
                    Task::none()
                }
            }
            Msg::Hypr(hypr::Update::ActiveWindow(w)) => {
                // Temps d'écran : le temps passé va à l'application d'avant.
                if !self.preview {
                    let locked = crate::lock::running();
                    self.screentime.focus(
                        w.as_ref().map(|(class, _)| class.as_str()),
                        Instant::now(),
                        chrono::Local::now().naive_local(),
                        locked,
                    );
                }
                self.active_window = w;
                // Menu global : celui de la nouvelle fenêtre active (MLG-367),
                // et le coup de pouce de HyprPerf à sa scope (MLG-528).
                let global = if self.preview {
                    self.global_menu_refresh()
                } else {
                    Task::batch([
                        self.global_menu_refresh(),
                        Task::perform(
                            async {
                                let pid = hypr::active_window_pid_async().await.map(|(_, p)| p);
                                let _ = tokio::task::spawn_blocking(move || {
                                    crate::perfmon_veille::premier_plan(pid)
                                })
                                .await;
                            },
                            |_| Msg::Noop,
                        ),
                    ])
                };
                // Focus qui suit la souris en plein bureau : Hyprland ne met au
                // premier plan qu'au clic ; la fenêtre survolée qui prend le
                // focus passe devant ici. Chaque événement compte : deux
                // fenêtres de même classe et de même titre ne se distinguent
                // pas, et l'active déjà devant n'en bouge pas.
                if self.active_window.is_some()
                    && !self.focus_applied.is_empty()
                    && crate::window_profile::prefs(&self.cfg).focus.mode
                        == crate::config::FocusMode::Mouse
                {
                    return Task::batch([
                        global,
                        Task::perform(
                            async {
                                let _ =
                                    tokio::task::spawn_blocking(crate::desktop_focus::raise_active)
                                        .await;
                            },
                            |_| Msg::Noop,
                        ),
                    ]);
                }
                global
            }
            Msg::GlobalMenu(n) => self.global_menu_notice(n),
            Msg::GlobalMenuRead(m) => {
                self.global_menu = m;
                Task::none()
            }
            Msg::FollowMouse(f) => self.follow_mouse_known(f),
            // Partage d'écran (MLG-479) : le mode Concentration choisi pour
            // lui s'allume au début, s'éteint à la fin ; la couche des bulles
            // suit (résumé des retenues).
            Msg::Hypr(hypr::Update::Screencasts(n)) => {
                if self.toasts.share_changed(n > 0) {
                    self.sync_toasts()
                } else {
                    Task::none()
                }
            }
            Msg::Hypr(hypr::Update::TitleDrag(d)) => self.title_drag(d),
            Msg::Hypr(hypr::Update::Island(name)) => Self::islands_open(Some(name)),
            Msg::Hypr(hypr::Update::Urgent(addr)) => {
                // La relecture des fenêtres suit dans le flux : la barre saura
                // où placer son losange.
                self.urgent.insert(addr.clone());
                // Application déjà ouverte, relancée du bureau : sa fenêtre
                // revient devant, même mise de côté ou réduite.
                if self.clients.iter().any(|c| c.address == addr)
                    && self.launch_front.take(Instant::now())
                {
                    return self
                        .update_inner(Msg::FocusWindow(addr.clone()))
                        .chain(Self::bring_front(addr));
                }
                Task::none()
            }
            Msg::BarWorkspace(mon, ws) => {
                let focus = Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(move || {
                            hypr::focus_monitor(&mon);
                            hypr::focus_workspace(&ws)
                        })
                        .await;
                    },
                    |_| Msg::Noop,
                );
                Task::batch([focus, self.close_popover()])
            }
            // Molette sur le sélecteur : coupée par le réglage (MLG-279).
            Msg::BarScroll(..)
                if !crate::design_options::flag(&self.cfg.general, "workspaces.wheel") =>
            {
                Task::none()
            }
            Msg::BarScroll(mon, dir) => Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(move || {
                        hypr::focus_monitor(&mon);
                        hypr::focus_workspace(if dir > 0 { "+1" } else { "-1" })
                    })
                    .await;
                },
                |_| Msg::Noop,
            ),
            // Le bouton répond aussitôt ; le compositeur a le dernier mot. Un
            // espace qui a son propre rangement (Réglages → Layouts) le garde.
            Msg::SetLayout(name) => {
                // Choisi dans la barre d'un écran : pour cet écran seul.
                let screen = self.click_monitor.clone();
                let own = &self.cfg.general.tiling.workspaces;
                for w in &mut self.workspaces {
                    if screen.as_ref().is_none_or(|s| *s == w.monitor)
                        && (w.local.is_some()
                            || !own.contains_key(&w.name) && !own.contains_key(&w.id.to_string()))
                    {
                        w.layout.clone_from(&name);
                    }
                }
                if let Some(screen) = screen {
                    let key = crate::tiling::screen_key(&screen);
                    Task::done(plugins::layouts::wrap(plugins::layouts::Msg::Workspace(
                        key,
                        Some(name),
                    )))
                } else if crate::compositeur::actuel().retient_le_rangement() {
                    Task::perform(
                        async move {
                            let set = move || hypr::set_layout(&name);
                            let _ = tokio::task::spawn_blocking(set).await;
                            hypr::workspaces_async().await
                        },
                        |list| Msg::Hypr(hypr::Update::Workspaces(list)),
                    )
                } else {
                    // Le même réglage que la page Layouts.
                    Task::done(plugins::layouts::wrap(plugins::layouts::Msg::Default(
                        Some(name),
                    )))
                }
            }
            Msg::SetSpace(space) => match self.target_monitor() {
                Some(screen) => self.set_space(screen, space),
                None => Task::none(),
            },
            Msg::Atlas => Task::perform(
                async {
                    let open = || crate::hypr::dispatch_kinesis("kinesis.dsp.atlas()");
                    let _ = tokio::task::spawn_blocking(open).await;
                },
                |_| Msg::Noop,
            ),
            Msg::VolumeMute => self.volume_action(vec![
                "set-mute".into(),
                "@DEFAULT_AUDIO_SINK@".into(),
                "toggle".into(),
            ]),
            Msg::VolumeStep(d) => self.volume_action(vec![
                "set-volume".into(),
                "-l".into(),
                "1.5".into(),
                "@DEFAULT_AUDIO_SINK@".into(),
                format!("{}%{}", d.abs(), if d > 0 { "+" } else { "-" }),
            ]),
            Msg::VolumeValue(v) => {
                self.pending_widgets.remove("bar:volume");
                self.volume = v;
                self.screens_wake(v)
            }
            Msg::MicMute => self.mic_action(vec![
                "set-mute".into(),
                "@DEFAULT_AUDIO_SOURCE@".into(),
                "toggle".into(),
            ]),
            Msg::MicSet(v) => {
                if let Some(cur) = self.audio.mic.as_mut() {
                    cur.0 = v;
                }
                self.mic_action(vec![
                    "set-volume".into(),
                    "@DEFAULT_AUDIO_SOURCE@".into(),
                    format!("{v:.2}"),
                ])
            }
            Msg::AudioDefault(id) => {
                let is_output = self.audio.outputs.iter().any(|d| d.id == id);
                let list = if is_output {
                    &mut self.audio.outputs
                } else {
                    &mut self.audio.inputs
                };
                for d in list.iter_mut() {
                    d.default = d.id == id;
                }
                // Le volume affiché suit le nouveau périphérique.
                let after = self.volume_action(vec!["set-default".into(), id.to_string()]);
                after.chain(Task::perform(bar::read_audio(), Msg::AudioValue))
            }
            Msg::LauncherApp(monitor, class) => self.launcher_focus_app(&monitor, &class),
            Msg::LauncherActivate(msg) => self.launcher_activate(*msg),
            Msg::OpenAssistant => self.open_assistant(),
            Msg::AskLyra(origin, text) => {
                let close = if self.panel.is_some() {
                    self.close_panel()
                } else {
                    Task::none()
                };
                Task::batch([close, self.show_problem_from(&origin, text, true)])
            }
            Msg::LauncherHover(spec) => self.launcher_hover(spec),
            Msg::LauncherPointer(monitor, position) => self.launcher_pointer(&monitor, position),
            Msg::LauncherAnchor(monitor, key, bounds) => self.launcher_anchor(monitor, key, bounds),
            Msg::LauncherShown(monitor) => {
                if !self.convex_auto_hide()
                    && self
                        .launcher_runtime
                        .docks
                        .get(&monitor)
                        .is_some_and(|f| f.to == 0.0)
                {
                    let fade = self.launcher_transition(0.0, 1.0, 180);
                    self.launcher_runtime.docks.insert(monitor.clone(), fade);
                }
                Task::batch(
                    self.launcher_surfaces
                        .iter()
                        .filter(|(_, s)| s.monitor == monitor)
                        .map(|(id, _)| self.convex_dock_input(*id)),
                )
            }
            Msg::LauncherPopupOpen(token) => self.launcher_popup_open(token),
            Msg::LauncherPopupShown(id) => self.launcher_popup_shown(id),
            Msg::LauncherPopupMeasured(id, height) => {
                if self.launcher_popup.as_ref().is_some_and(|p| p.id == id) {
                    self.launcher_fit_popup(Some(height))
                } else {
                    Task::none()
                }
            }
            // Fin d'un lancement du dock ou de la grille : annoncée, jamais
            // en silence (HIG PAT-08, STA-01).
            Msg::LauncherLaunchExpired(id, token) => {
                self.launcher_launch_ended(&id, token, plugins::dock::LaunchEnd::NoWindow)
            }
            Msg::LauncherResolved(id, token, command) => {
                if !self
                    .launcher_runtime
                    .launches
                    .get(&id)
                    .is_some_and(|l| l.started == token)
                {
                    return Task::none();
                }
                if command.is_empty() {
                    return self.launcher_launch_ended(
                        &id,
                        token,
                        plugins::dock::LaunchEnd::Unresolved,
                    );
                }
                self.run_from_desktop_result(command, true, move |sent| {
                    Msg::LauncherDispatched(id, token, sent)
                })
            }
            Msg::LauncherDispatched(id, token, Err(cause)) => {
                self.launcher_launch_ended(&id, token, plugins::dock::LaunchEnd::Refused(cause))
            }
            // Commande partie : le lancement suit sa fenêtre jusqu'au délai.
            Msg::LauncherDispatched(.., Ok(())) => Task::none(),
            Msg::LauncherPopupClose(token) => self.launcher_popup_timeout(token),
            Msg::LauncherPopupHover(on) => self.launcher_popup_hover(on),
            Msg::LauncherPick(address) => {
                let close = self.close_launcher_popup();
                let focus = self.update_inner(Msg::FocusWindow(address));
                Task::batch([close, focus])
            }
            Msg::LauncherLaunch(id) => self.launcher_launch(&id),
            Msg::AudioValue(a) => {
                self.audio = a;
                Task::none()
            }
            Msg::Screens(list) => {
                if !list.is_empty() {
                    self.screens = list;
                    // Image en miroir : sa section avancée se montre.
                    self.adv_sweep(plugins::screens::INFO.id);
                }
                Task::none()
            }
            Msg::ScreensTick => self.screens_tick(),
            Msg::Hypr(hypr::Update::Reloaded) => {
                // Une relecture de la config Hyprland efface nos raccourcis, nos règles et notre submap.
                // Les règles de marge ont disparu avec la relecture : les reposer.
                self.window_gaps.clear();
                self.lyra_rule = None;
                // Le focus du bureau est revenu à celui des fichiers : reposé
                // au passage suivant, d'après un nouvel instantané.
                crate::desktop_focus::forget();
                self.focus_applied.clear();
                let idle = self.cfg.general.idle.clone();
                let bars = self
                    .hyprbars_on
                    .then(|| crate::window_profile::style(&self.cfg));
                let (fg, bg) = (self.cfg.general.theme.fg, self.cfg.general.theme.bg);
                let tagged: Vec<String> = self.nobar.iter().cloned().collect();
                let mut t = vec![
                    // Hyprbars oublie ses boutons à chaque relecture.
                    Task::perform(
                        async move {
                            // La règle « sans barre » revient avec les boutons :
                            // étiquettes reposées pour la réévaluation.
                            if let Some(look) = bars
                                && let Ok(Err(e)) = crate::hyprbars::ORDER
                                    .run(move || {
                                        let r = crate::hyprbars::add_buttons(look, fg, bg);
                                        crate::hyprbars::set_tags(&tagged, &[], true);
                                        r
                                    })
                                    .await
                            {
                                tracing::warn!("{}", e);
                            }
                        },
                        |_| Msg::Noop,
                    ),
                    self.install_keys(),
                    self.install_rules(),
                    Task::perform(
                        async move {
                            let _ = tokio::task::spawn_blocking(move || {
                                crate::lid::install_binds(&idle)
                            })
                            .await;
                        },
                        |_| Msg::Noop,
                    ),
                    self.sync_window_gaps(),
                    self.sync_lyra_drawer(),
                    self.sync_tiling(),
                    self.sync_fx(),
                    self.sync_hypr(false),
                    // Menu global automatique : le focus a pu changer (MLG-418).
                    self.read_follow_mouse(),
                ];
                if self.in_submap {
                    self.in_submap = false;
                    t.push(self.sync_submap());
                }
                Task::batch(t)
            }
            Msg::KeysInstalled(r) => {
                match r {
                    Ok(report) => {
                        // Conflits nouveaux : dits une fois, à l'installation.
                        // Ceux avec Hyprland passent par la fenêtre (question,
                        // ou réponse déjà donnée) : pas de notification en plus.
                        let fresh: Vec<String> = report
                            .issues
                            .iter()
                            .filter(|i| !self.key_report.issues.contains(i))
                            .map(|i| i.message())
                            .collect();
                        let notify: Vec<String> = report
                            .issues
                            .iter()
                            .filter(|i| !self.key_report.issues.contains(i))
                            .filter(|i| matches!(i.kind, crate::keymap::Kind::Duplicate(_)))
                            .map(|i| i.message())
                            .collect();
                        if !fresh.is_empty() {
                            tracing::warn!(
                                "{}",
                                crate::tr!("raccourcis en conflit : {p0}", p0 = fresh.join(" ; "))
                            );
                            if !notify.is_empty() {
                                hypr::notify(
                                    0,
                                    10000,
                                    &crate::tr!(
                                        "hyprdesk : raccourcis en conflit (Réglages → Raccourcis, ou hyprdesk keys) — {p0}",
                                        p0 = notify.join(" ; ")
                                    ),
                                );
                            }
                        }
                        self.key_report = report;
                        return self.review_key_conflicts();
                    }
                    Err(e) => tracing::warn!("{}", crate::tr!("raccourcis : {e}", e = e)),
                }
                Task::none()
            }
            Msg::Hypr(hypr::Update::Clients(list, geos)) => {
                let mut tasks = Vec::new();
                // Plein écran venu ou parti : le dock change de calque (HIG PAT-01).
                self.fullscreen_spaces = geos
                    .iter()
                    .filter(|g| g.fullscreen)
                    .map(|g| g.workspace.clone())
                    .collect();
                self.window_geos = geos.clone();
                if self.dock_cover_changed() {
                    tasks.push(self.sync_launchers());
                }
                if self.bar_cover_changed() {
                    tasks.push(self.sync_bars());
                }
                // Plein écran venu ou parti : les coins actifs aussi (MLG-364).
                tasks.push(self.sync_corners());
                // Bureau vide seulement : avec les fenêtres, une nouvelle fenêtre
                // est une fenêtre ordinaire (mise de côté si on revient au bureau vide).
                if self.visible {
                    // Fenêtre ouverte sur un bureau affiché : le bureau la contient ;
                    // elle reçoit le clavier et ses raccourcis habituels.
                    let fresh: Vec<Client> = list
                        .iter()
                        .filter(|c| !self.clients.iter().any(|o| o.address == c.address))
                        .filter(|c| c.workspace != hypr::STASH && c.workspace != hypr::DESK)
                        .cloned()
                        .collect();
                    for c in fresh {
                        let surfaces: Vec<Id> = self
                            .surfaces
                            .iter()
                            .filter(|(id, n)| {
                                self.raised.contains(id)
                                    && self.applied_mode(n) == DesktopMode::FullDesktop
                                    && self
                                        .monitors
                                        .iter()
                                        .any(|m| &m.name == *n && m.workspace == c.workspace)
                            })
                            .map(|(id, _)| *id)
                            .collect();
                        if surfaces.is_empty() {
                            continue;
                        }
                        self.session_windows.insert(c.address.clone());
                        self.desk_windows.insert(c.address.clone());
                        // Ouverte sur le bureau : flottante et centrée (déjà le cas
                        // si hyprdesk l'a lancée) ; en mosaïque à la sortie.
                        let float = Self::window_result(self.windows.float(
                            vec![c.address.clone()],
                            self.desk_window_size(),
                            true,
                        ));
                        // Première fenêtre de l'écran actif : le bureau, qui
                        // tient le clavier, le lui laisse (terminal ouvert par un
                        // raccourci de Hyprland).
                        let first = self
                            .monitors
                            .iter()
                            .any(|m| m.focused && m.workspace == c.workspace)
                            && !self.clients.iter().any(|o| o.workspace == c.workspace);
                        // Lancée du bureau : devant, une fois à sa place.
                        tasks.push(if self.launch_front.take(Instant::now()) || first {
                            float.chain(Self::bring_front(c.address.clone()))
                        } else {
                            float
                        });
                        for id in surfaces {
                            tasks.push(Task::done(Msg::KeyboardInteractivityChange {
                                id,
                                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                            }));
                        }
                    }
                    tasks.push(self.sync_submap());
                }
                self.session_windows
                    .retain(|address| list.iter().any(|c| &c.address == address));
                self.desk_windows
                    .retain(|address| list.iter().any(|c| &c.address == address));
                // Une fenêtre fermée n'est plus urgente.
                self.urgent.retain(|a| list.iter().any(|c| &c.address == a));
                tasks.push(self.sync_submap());
                let lyra_before = self.lyra_window_open();
                // La boîte « Forcer à quitter » suit les fenêtres (HIG ENT-10).
                self.force_quit_refresh(&list);
                self.clients = list;
                // Fenêtre arrivée sur un écran Panorama : à l'écran principal.
                tasks.push(self.panorama_degage());
                // Fenêtre de LYRA ouverte ou fermée : sa place dans les marges.
                if self.lyra_window_open() != lyra_before {
                    tasks.push(self.sync_window_gaps());
                } else {
                    // Fenêtre ouverte, passée en flottant ou recentrée près d'un
                    // tiroir : ramenée hors de lui.
                    tasks.push(self.fit_drawer_floats());
                }
                // Minimap vivante : fenêtres ouvertes, fermées, déplacées.
                if self.overview.is_some()
                    || self.cfg.general.workspace_selector == crate::config::WsSelector::Miniatures
                {
                    // Géométries de la même lecture (MLG-135).
                    tasks.push(Task::done(Msg::Overview(crate::ui::overview::OMsg::Geos(
                        geos,
                    ))));
                }
                tasks.push(self.launcher_frame());
                tasks.push(self.sync_raised());
                tasks.push(self.resolve_class_icons());
                Task::batch(tasks)
            }
            Msg::Apps(list) => {
                self.apps = Arc::new(list);
                // Meilleures correspondances classe → .desktop : on recommence.
                self.class_imgs.clear();
                self.class_pending.clear();
                self.resolve_class_icons()
            }
            Msg::ClassIcons(gen_, list) => {
                if gen_ == self.icons_gen {
                    for (class, p) in list {
                        self.class_pending.remove(&class);
                        let img = self.app_handle_for(p.as_deref());
                        self.class_imgs.insert(class, img);
                    }
                }
                Task::none()
            }
            // Le lanceur ne change jamais de mode. En full-desktop, la fenêtre
            // choisie revient seule de côté, par-dessus le bureau, comme une
            // fenêtre ouverte depuis lui ; les autres restent de côté.
            Msg::FocusWindow(addr) => {
                let back = if self.mode() == DesktopMode::FullDesktop {
                    self.session_windows.insert(addr.clone());
                    // Ramenée sur le bureau : flottante par-dessus lui, puis
                    // rendue à sa configuration d'origine à la sortie.
                    self.desk_windows.insert(addr.clone());
                    let mut t = vec![
                        Self::window_result(self.windows.restore_window(&addr)),
                        Self::window_result(self.windows.float(
                            vec![addr.clone()],
                            self.desk_window_size(),
                            false,
                        )),
                    ];
                    for id in self.raised.iter().copied().collect::<Vec<_>>() {
                        t.push(Task::done(Msg::KeyboardInteractivityChange {
                            id,
                            keyboard_interactivity: KeyboardInteractivity::OnDemand,
                        }));
                    }
                    t.push(self.sync_submap());
                    Task::batch(t)
                } else {
                    Task::none()
                };
                let focus = Task::perform(
                    async move {
                        if let Ok(Err(e)) =
                            tokio::task::spawn_blocking(move || hypr::focus_window(&addr)).await
                        {
                            tracing::warn!("{}", crate::tr!("focus : {e}", e = e));
                        }
                    },
                    |_| Msg::Noop,
                );
                back.chain(focus)
            }
            // Les réglages s'ouvrent sans changer le mode du bureau.
            Msg::OpenPanel if self.reglages_en_fenetre() => self.ouvrir_reglages(reglages::BASCULE),
            Msg::OpenPanel => self.toggle_panel(),
            Msg::On(monitor, inner) => {
                self.click_monitor = Some(monitor);
                let t = self.update_inner(*inner);
                self.click_monitor = None;
                t
            }
            Msg::Panel(m) => self.panel_update(m),
            Msg::Chat(m) => self.chat_update(m),
            Msg::SettingsLoaded(revision, s) => {
                if revision
                    == self
                        .settings_revision
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    self.settings = s;
                    self.reglages_lus = true;
                }
                Task::none()
            }
            Msg::ConfigChanged => self.load_config(),
            Msg::ThemeEngine(r) => self.on_theme_engine(r),
            Msg::ThemeEngineChanged => self.on_theme_engine_changed(),
            Msg::ConfigLoaded(Ok(cfg)) => {
                self.widget_generation += 1;
                // Un rangement choisi dans la barre n'y change rien d'autre :
                // vidée ou remesurée, elle glisserait un instant sous le
                // pointeur, et le clic suivant tomberait à côté.
                if !self.cfg.same_but_tiling(&cfg) {
                    self.values.clear();
                    self.bar_hidden.clear();
                    self.bar_full_width.clear();
                    self.bar_layouts_folded.clear();
                    self.bar_zone_extents.clear();
                }
                // Les ancres des modules restent : un module ne republie la
                // sienne que si elle bouge (`motion::anchor`). Vidées ici, un
                // titre resté en place n'en avait plus, et sa carte s'ouvrait
                // au centre de l'écran (MLG-335). Un module déplacé la
                // republie ; une barre recréée aussi.
                self.control_actions.clear();
                self.control_since.clear();
                self.hover_fades.retain(|k, _| !k.starts_with("toggle:"));
                self.last_poll.clear();
                self.menu_request += 1;
                let close = self.destroy_popover();
                tracing::info!(
                    "{}",
                    crate::tr!(
                        "config chargée : {p0} fonds, {p1} icônes, {p2} widgets",
                        p0 = cfg.wallpapers.len(),
                        p1 = cfg.icons.len(),
                        p2 = cfg.widgets.len()
                    )
                );
                if self.config_error.take().is_some() {
                    hypr::notify(
                        3,
                        2500,
                        crate::i18n::tr("hyprdesk : configuration rechargée"),
                    );
                }
                // Config lue sur le disque (enregistrée) : les fichiers de
                // Hyprland générés par hyprdesk la suivent (rien si à jour).
                // Le programme des Réglages les laisse au bureau ; une base, il
                // l'écrit aussi, pour montrer un refus sur la page.
                let files = match self.fenetre && !crate::declarations::ici() {
                    true => Task::none(),
                    false => self.sync_genfiles(&cfg),
                };
                // Accessibilité portée aux applications (GSettings, MLG-483).
                let a11y = match self.fenetre {
                    true => Task::none(),
                    false => self.sync_a11y_desktop(&cfg),
                };
                // Réglages → Écrans ouvert : la mise à l'échelle des
                // applications relue (`config set app_scaling`, MLG-372),
                // le temps que Hyprland relise system.lua.
                let echelle = if self.panel.as_ref().is_some_and(|p| p.tab == "screens") {
                    plugins::screens::load_scaling(
                        cfg.general.app_scaling.clone(),
                        cfg.general.hypr.env.clone(),
                        std::time::Duration::from_millis(1500),
                    )
                } else {
                    Task::none()
                };
                Task::batch([close, self.install_config(cfg), files, a11y, echelle])
            }
            Msg::ConfigLoaded(Err(e)) => {
                tracing::error!("{}", crate::tr!("config : {e}", e = e));
                hypr::notify(4, 10000, &format!("hyprdesk : {e}"));
                self.config_error = Some(e);
                Task::none()
            }
            Msg::IconsResolved(gen_, list, media) => {
                if gen_ != self.icons_gen {
                    return Task::none();
                }
                self.rasters.clear();
                self.app_rasters.clear();
                self.vectors.clear();
                // Une application du bureau prend le masque unique (HIG
                // ICO-04) ; un fichier, un dossier, une commande non.
                let apps: Vec<bool> = list
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        self.cfg
                            .icons
                            .get(i)
                            .is_some_and(|d| matches!(d.kind, config::IconKind::App(_)))
                    })
                    .collect();
                self.desk.imgs = list
                    .iter()
                    .zip(apps)
                    .map(|(r, app)| {
                        if app {
                            self.app_handle_for(r.image.as_deref())
                        } else {
                            self.handle_for(r.image.as_deref())
                        }
                    })
                    .collect();
                self.ui_imgs = media
                    .iter()
                    .zip(UI_ICONS)
                    .map(|(p, name)| match p {
                        Some(p) => self.handle_for(Some(p)),
                        None => self.builtin_icon(name),
                    })
                    .collect();
                self.desk.icons = list;
                // SmartUI design : les applications du bureau reçoivent aussi leur
                // icône (chacune essayée une fois par session).
                let desk_apps = self.smartui_desktop_names();
                let smart = self.smartui_auto(desk_apps);
                // Les poignées des fenêtres et des icônes nommées vivaient dans les vecteurs vidés plus haut.
                self.class_imgs.clear();
                self.class_pending.clear();
                self.named_icons.clear();
                self.named_pending.clear();
                let mut again: Vec<Task<Msg>> = bar::STATIC_ICONS
                    .iter()
                    .map(|n| self.want_icon(n))
                    .collect();
                let names: Vec<String> = self
                    .values
                    .values()
                    .filter_map(|v| {
                        if let widgets::Value::Rich(r) = v {
                            r.icon.clone()
                        } else {
                            None
                        }
                    })
                    .chain(self.tray.iter().filter_map(|t| t.icon_name.clone()))
                    .collect();
                for n in names {
                    again.push(self.want_icon(&n));
                }
                again.push(self.resolve_class_icons());
                // Le Panorama ne redemande ses icônes qu'à sa synchro : sans
                // cette relance, ses tuiles restaient sur l'initiale.
                again.push(self.panorama_want_icons());
                again.push(smart);
                Task::batch(again)
            }
            Msg::Behind(id, b) => {
                self.behind = b.map(|b| (id, b));
                Task::none()
            }
            Msg::WallLoaded(key, r) => {
                self.loading.remove(&key);
                match r {
                    Ok(decoded) => {
                        self.wall_failed.remove(&key.0);
                        self.launcher_runtime
                            .backdrops
                            .insert(key.clone(), decoded.backdrop);
                        self.walls.insert(key, decoded.handle);
                    }
                    Err((e, stamp)) => {
                        // Un même fichier échoue une fois par écran : une
                        // seule annonce.
                        if self.wall_failed.insert(key.0, stamp) == Some(stamp) {
                            return Task::none();
                        }
                        tracing::warn!("{}", crate::tr!("fond d'écran : {e}", e = e));
                        hypr::notify(
                            0,
                            5000,
                            &crate::tr!("hyprdesk : fond d'écran illisible — {e}", e = e),
                        );
                        return Task::none();
                    }
                }
                self.refresh_walls()
            }
            Msg::VideoFrame(source, f) => {
                // Trame d'une lecture : pour chaque écran qui montre encore ce
                // fond (la souscription s'arrête juste après un changement).
                // Les bandes sont partagées, pas recopiées.
                let keys: Vec<WallKey> = self
                    .shown
                    .values()
                    .filter_map(|s| match &s.current {
                        Wall::Image(k) if video_source(k) == source => Some(k.clone()),
                        _ => None,
                    })
                    .collect();
                for key in keys {
                    if let Some(b) = &f.backdrop {
                        self.launcher_runtime
                            .backdrops
                            .insert(key.clone(), b.clone());
                    }
                    self.video_walls.insert(key, f.tiles.clone());
                }
                Task::none()
            }
            Msg::OsdTick => self.osd_tick(),
            Msg::SpaceMapEnd(turn) => self.space_map_end(turn),
            Msg::ScreenIdle(idle) => {
                let locked = crate::lock::running();
                self.screentime.set_idle(
                    idle,
                    Instant::now(),
                    chrono::Local::now().naive_local(),
                    locked,
                );
                Task::none()
            }
            Msg::ScreenTick => self.screentime_tick(),
            Msg::ScreenTimeInit(prefs, recording, date, day) => {
                self.screentime.prefs = prefs;
                self.screentime.recording = recording;
                self.screentime.resume(date, day);
                Task::none()
            }
            Msg::Mymfa(m) => self.mfa_update(m),
            Msg::Panorama(m) => self.panorama_update(m),
            Msg::MymfaF(m) => self.mfa_fenetre_update(m),
            Msg::Toasts(m) => self.toasts_update(m),
            Msg::Problem(m) => self.problem_update(m),
            Msg::KeyConflict(m) => self.key_conflict_update(m),
            Msg::Wizard(m) => self.wizard_update(m),
            // Menu ouvert sur la grille : Entrée choisit dans le menu, pas
            // l'application du champ de recherche (qui garde le clavier).
            Msg::Search(search::SMsg::Launch(_) | search::SMsg::LaunchApp(_))
                if self.grid_menu_open() =>
            {
                Task::none()
            }
            Msg::Search(m) => self.search_update(m),
            Msg::HyprSet(m) => self.hyprset_update(m),
            Msg::Curves(m) => self.curves_update(m),
            Msg::WidgetContext(win, id) => {
                self.wdrag = None;
                self.open_widget_menu(win, id)
            }
            Msg::IconMenu(m) => self.icon_menu_update(m),
            Msg::EditMenu(surface, can_copy, editable) => {
                self.open_edit_menu(surface, can_copy, editable)
            }
            Msg::DockMenu(monitor, key) => self.open_dock_menu(&monitor, &key),
            Msg::GridMenu(id) => self.open_grid_menu(id),
            Msg::Switcher(m) => self.switcher_update(m),
            Msg::ForceQuit(m) => self.force_quit_update(m),
            Msg::Islands(m) => self.islands_update(m),
            Msg::QuickLook(m) => self.quicklook_update(m),
            Msg::EnterRepeat(id) => {
                if self.force_quit.as_ref().is_some_and(|f| f.win == id)
                    || self.quicklook.as_ref().is_some_and(|q| q.win == id)
                {
                    Task::none()
                } else {
                    self.update_inner(Msg::Key(
                        id,
                        keyboard::Key::Named(keyboard::key::Named::Enter),
                    ))
                }
            }
            Msg::Overview(m) => self.overview_update(m),
            Msg::Expose(m) => self.expose_update(m),
            Msg::BarOrganize => Task::batch([self.close_popover(), self.open_overview()]),
            Msg::MenuRefreshed(key, new) => {
                if let Some(p) = self.popover.as_mut()
                    && p.key == key
                    && let popover::Kind::Menu {
                        entries,
                        source: popover::MenuSource::Tray { .. },
                    } = &mut p.kind
                    && *entries != new
                {
                    *entries = new;
                    // Choix au clavier (HIG ACC-01) : oublié s'il ne désigne
                    // plus une entrée qu'on choisit.
                    if p.keyed.is_some_and(|i| {
                        !entries.get(i).is_some_and(|e| popover::keyable(e, false))
                    }) {
                        p.keyed = None;
                    }
                    if p.keyed_sub.is_some_and(|(i, j)| {
                        !matches!(entries.get(i), Some(config::MenuEntry::Submenu { children, .. })
                            if children.get(j).is_some_and(|e| popover::keyable(e, true)))
                    }) {
                        p.keyed_sub = None;
                    }
                    // Colonne ouverte (HIG MENU-03) : refermée si sa ligne a disparu.
                    if p.sub.is_some_and(|i| {
                        !matches!(entries.get(i), Some(config::MenuEntry::Submenu { .. }))
                    }) {
                        p.sub = None;
                        p.sub_timer = None;
                        return self.refresh_popover_anchor();
                    }
                }
                Task::none()
            }
            Msg::CalendarMonth(d) => {
                self.cal_months = if d == 0 {
                    0
                } else {
                    (self.cal_months + d).clamp(-1200, 1200)
                };
                Task::none()
            }
            Msg::Modifiers(m) => {
                self.mods = m;
                if self.switcher.is_some() && !m.alt() && !m.logo() && !m.control() {
                    return self.switcher_commit();
                }
                Task::none()
            }
            Msg::Rotate => {
                let now = Instant::now();
                let cfg = self.cfg.clone();
                let mut changed = false;
                for (idx, r) in self.rot.iter_mut() {
                    if now >= r.next
                        && let Some(WallSource::Rotate { interval, .. }) =
                            cfg.wallpapers.get(*idx).map(|w| &w.source)
                    {
                        r.idx = (r.idx + 1) % r.files.len().max(1);
                        r.next = now + *interval;
                        changed = true;
                    }
                }
                if changed {
                    self.refresh_walls()
                } else {
                    Task::none()
                }
            }
            Msg::Frame => {
                let now = Instant::now();
                let mut closed = Task::none();
                if let Some(f) = self.panel_fade
                    && f.done(now)
                {
                    self.panel_fade = None;
                    if f.to == 0.0
                        && let Some(p) = self.panel.take()
                    {
                        // Le tiroir fermé : sa surface disparaît, sa place revient aux fenêtres.
                        closed = Task::batch([
                            iced::window::close(p.surface),
                            self.close_identify(),
                            self.sync_raised(),
                            self.sync_window_gaps(),
                        ]);
                    }
                }
                self.hover_fades.retain(|_, f| f.to > 0.0 || !f.done(now));
                let cf = self.crossfade();
                for s in self.shown.values_mut() {
                    if s.prev.is_some() && now.duration_since(s.since) >= cf {
                        s.prev = None;
                    }
                }
                let launcher = self.launcher_frame();
                Task::batch([
                    closed,
                    launcher,
                    self.popover_frame(),
                    self.search_frame(),
                    self.convex_frame_tick(),
                    self.toasts_frame(),
                    self.overview_frame(),
                    self.expose_frame(),
                    self.space_map_frame(),
                    self.finish_fade(),
                ])
            }
            Msg::Poll => self.poll(),
            Msg::WidgetValue(generation, id, v) => {
                self.pending_widgets.remove(&id);
                if generation != self.widget_generation
                    || !self.cfg.widgets.iter().any(|w| w.id == id)
                {
                    return Task::none();
                }
                let t = match &v {
                    widgets::Value::Rich(r) => r
                        .icon
                        .clone()
                        .map(|i| self.want_icon(&i))
                        .unwrap_or_else(Task::none),
                    _ => Task::none(),
                };
                // Bascule : l'état passe en fondu d'un trait à l'autre (HIG SYS-06).
                let was = match self.values.get(&id) {
                    Some(widgets::Value::Rich(r)) => r.toggled,
                    _ => None,
                };
                let now = match &v {
                    widgets::Value::Rich(r) => r.toggled,
                    _ => None,
                };
                let key = format!("toggle:{id}");
                match (was, now) {
                    (Some(was), Some(on)) if was != on => {
                        let from = self.toggle_progress(&id, was);
                        self.hover_fades.insert(
                            key,
                            Fade {
                                from,
                                to: if on { 1.0 } else { 0.0 },
                                start: Instant::now(),
                                dur: self.motion_duration(),
                            },
                        );
                    }
                    (_, None) | (None, _) => {
                        self.hover_fades.remove(&key);
                    }
                    _ => {}
                }
                self.values.insert(id, v);
                t
            }
            Msg::IconResolved(gen_, name, path) => {
                if gen_ == self.icons_gen {
                    self.named_pending.remove(&name);
                    // Icône demandée comme icône d'application (clé
                    // `app_icon_key`) : le masque unique (HIG ICO-04) ; le même
                    // nom demandé ailleurs (notification, statut) reste tel quel.
                    let img = match (path, name.strip_prefix(APP_ICON_KEY)) {
                        (Some(p), Some(_)) => self.app_handle_for(Some(&p)),
                        (Some(p), None) => self.handle_for(Some(&p)),
                        (None, bare) => self.builtin_icon(bare.unwrap_or(&name)),
                    };
                    self.named_icons.insert(name, img);
                }
                Task::none()
            }
            Msg::OpenPopover(bar_id, key, req) => {
                if self.convex_options().is_some_and(|o| o.attached_panels) {
                    if let popover::Request::Widget(ref widget) = req
                        && self
                            .cfg
                            .widgets
                            .iter()
                            .any(|w| w.id == *widget && matches!(w.kind, WidgetKind::Controls))
                        && let Some(b) = self.bar_surfaces.get(&bar_id)
                    {
                        let monitor = b.monitor.clone();
                        return self.convex_toggle(monitor, convex::Part::Right);
                    }
                    if let popover::Request::LuaMenu { ref widget, .. } = req
                        && self
                            .cfg
                            .widgets
                            .iter()
                            .any(|w| w.id == *widget && w.type_id == "notifications")
                    {
                        return self.open_popover(bar_id, key, popover::Kind::Notifications);
                    }
                }

                let toggling = self
                    .popover
                    .as_ref()
                    .is_some_and(|p| p.bar == bar_id && p.key == key && !p.closing());
                self.menu_request += 1;
                let request = self.menu_request;
                if toggling {
                    return self.close_popover();
                }
                match req {
                    // Ouverture immédiate ; le relevé des périphériques affine
                    // ensuite la carte via la mesure de son contenu.
                    popover::Request::Widget(widget) => {
                        if !self
                            .cfg
                            .widgets
                            .iter()
                            .any(|w| w.id == widget && matches!(w.kind, WidgetKind::Controls))
                        {
                            return Task::none();
                        }
                        Task::batch([
                            Task::done(Msg::PopoverReady(
                                request,
                                bar_id,
                                key,
                                popover::Kind::Widget(widget),
                            )),
                            Task::perform(bar::read_audio(), Msg::AudioValue),
                        ])
                    }
                    popover::Request::Volume => Task::batch([
                        Task::done(Msg::PopoverReady(
                            request,
                            bar_id,
                            key,
                            popover::Kind::Volume,
                        )),
                        Task::perform(bar::read_audio(), Msg::AudioValue),
                    ]),
                    popover::Request::Overflow => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Overflow(self.bar_overflow_items(bar_id)),
                    )),
                    popover::Request::Workspaces => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Workspaces,
                    )),
                    popover::Request::Desktop => {
                        let Some(s) = self.bar_surfaces.get(&bar_id) else {
                            return Task::none();
                        };
                        let entries = plugins::bar::menus::desktop_entries(self, &s.monitor);
                        Task::done(Msg::PopoverReady(
                            request,
                            bar_id,
                            key,
                            popover::Kind::Menu {
                                entries,
                                source: popover::MenuSource::Module,
                            },
                        ))
                    }
                    // Menu « hyprdesk » (HIG MENU-01) : rien à lire, le contenu
                    // est fixe ; seule « Mettre à la corbeille » dépend de
                    // l'icône du bureau sélectionnée (HIG MENU-04).
                    popover::Request::Shell => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Menu {
                            entries: plugins::bar::menus::entries(self.selected_file()),
                            source: popover::MenuSource::Shell,
                        },
                    )),
                    // Menu de l'application active (MLG-366) : son `.desktop`
                    // et son paquet lus hors du fil de l'interface ; sans
                    // fenêtre active, rien.
                    popover::Request::App => {
                        let Some(class) = self
                            .active_window
                            .as_ref()
                            .map(|(c, _)| c.clone())
                            .filter(|c| !c.is_empty())
                        else {
                            return Task::none();
                        };
                        let apps = self.apps.clone();
                        let clients = self.clients.clone();
                        let shown = self.shown_workspaces();
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    let t = plugins::bar::appmenu::read(&class, &apps);
                                    let e = plugins::bar::appmenu::entries(&t, &clients, &shown);
                                    (t, e)
                                })
                                .await
                                .ok()
                            },
                            move |r| match r {
                                Some((t, entries)) => Msg::PopoverReady(
                                    request,
                                    bar_id,
                                    key.clone(),
                                    popover::Kind::Menu {
                                        entries,
                                        source: popover::MenuSource::App(Box::new(t)),
                                    },
                                ),
                                None => Msg::Noop,
                            },
                        )
                    }
                    // Menu exporté par l'application active (MLG-367) : le
                    // sous-menu lu à l'application à chaque ouverture.
                    popover::Request::Global { service, path, id } => {
                        self.global_menu_open(request, bar_id, key, service, path, id)
                    }
                    // Menu contextuel d'un module de barre (HIG ENT-07) : les
                    // commandes du module, lues à l'ouverture ; hors d'un
                    // module qui en a un, rien.
                    popover::Request::ModuleMenu(module) => {
                        let entries = plugins::bar::menus::module_entries(self, &module);
                        if entries.is_empty() {
                            return Task::none();
                        }
                        Task::done(Msg::PopoverReady(
                            request,
                            bar_id,
                            key,
                            popover::Kind::Menu {
                                entries,
                                source: popover::MenuSource::Module,
                            },
                        ))
                    }
                    // Menu « Aide » (HIG MENU-05) : contenu fixe ; « Documentation »
                    // ne s'active que si le paquet a installé le guide.
                    popover::Request::Help => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Menu {
                            entries: plugins::bar::menus::help_entries(),
                            source: popover::MenuSource::Shell,
                        },
                    )),
                    popover::Request::Brightness => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Brightness,
                    )),
                    popover::Request::Calendar => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Calendar,
                    )),
                    // Vue étendue de la bulle de la pilule Island (HIG
                    // SYS-13) : la notification cliquée, rien à lire.
                    popover::Request::Activity { id } => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Activity(id),
                    )),
                    // Choix de la fin du Silence (HIG PAT-04) : la carte de menu.
                    popover::Request::Silence => Task::done(Msg::PopoverReady(
                        request,
                        bar_id,
                        key,
                        popover::Kind::Menu {
                            entries: toasts::silence_menu(&crate::focus::Modes::load()),
                            source: popover::MenuSource::Silence,
                        },
                    )),
                    popover::Request::LuaMenu { widget, func } => {
                        let lua = self.lua.clone();
                        Task::perform(async move { lua.menu(func).await }, move |r| match r {
                            Ok(entries) => Msg::PopoverReady(
                                request,
                                bar_id,
                                key.clone(),
                                popover::Kind::Menu {
                                    entries,
                                    source: popover::MenuSource::Lua {
                                        widget: widget.clone(),
                                    },
                                },
                            ),
                            Err(e) => {
                                tracing::warn!(
                                    "{}",
                                    crate::tr!("menu de {widget} : {e}", widget = widget, e = e)
                                );
                                hypr::notify(
                                    0,
                                    5000,
                                    &crate::tr!(
                                        "hyprdesk : menu de « {widget} » — {e}",
                                        widget = widget,
                                        e = e
                                    ),
                                );
                                Msg::Noop
                            }
                        })
                    }
                    popover::Request::Windows => {
                        let (workspaces, apps) = (self.workspaces.clone(), self.apps.clone());
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    plugins::bar::window::read_all(&workspaces, &apps)
                                })
                                .await
                                .unwrap_or_default()
                            },
                            move |(active, addresses, entries)| {
                                Msg::PopoverReady(
                                    request,
                                    bar_id,
                                    key.clone(),
                                    popover::Kind::Menu {
                                        entries,
                                        source: popover::MenuSource::Windows { active, addresses },
                                    },
                                )
                            },
                        )
                    }
                    popover::Request::Window => {
                        let workspaces = self.workspaces.clone();
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    plugins::bar::window::read(&workspaces)
                                })
                                .await
                                .ok()
                                .flatten()
                            },
                            move |r| match r {
                                Some((address, entries)) => Msg::PopoverReady(
                                    request,
                                    bar_id,
                                    key.clone(),
                                    popover::Kind::Menu {
                                        entries,
                                        source: popover::MenuSource::Window { address },
                                    },
                                ),
                                None => Msg::Noop,
                            },
                        )
                    }
                    popover::Request::Tray { bus, menu_path } => Task::perform(
                        {
                            let (b, m) = (bus.clone(), menu_path.clone());
                            async move { crate::tray::menu(&b, &m).await }
                        },
                        move |r| match r {
                            Ok(entries) => Msg::PopoverReady(
                                request,
                                bar_id,
                                key.clone(),
                                popover::Kind::Menu {
                                    entries,
                                    source: popover::MenuSource::Tray {
                                        bus: bus.clone(),
                                        menu_path: menu_path.clone(),
                                    },
                                },
                            ),
                            Err(e) => {
                                tracing::warn!(
                                    "{}",
                                    crate::tr!("menu de la zone de notification : {e}", e = e)
                                );
                                Msg::Noop
                            }
                        },
                    ),
                }
            }
            Msg::PopoverReady(request, bar_id, key, kind) => {
                if request != self.menu_request {
                    return Task::none();
                }
                self.open_popover(bar_id, key, kind)
            }
            Msg::ClosePopover => {
                self.menu_request += 1;
                self.close_popover()
            }
            Msg::PopoverMeasured(win, height) => self.fit_popover(win, height),
            Msg::WindowGeos(l) => {
                if self.window_geos == l {
                    return Task::none();
                }
                self.window_geos = l;
                Task::none()
            }
            Msg::DashboardSample(id, sample) => {
                if let Some(dashboard) = self.popover.as_mut().and_then(|p| p.dashboard.as_mut())
                    && dashboard.id == id
                {
                    dashboard.update(*sample);
                }
                Task::none()
            }
            Msg::DashboardCommand(command) => {
                self.menu_request += 1;
                let close = self.destroy_popover();
                Task::batch([close, self.update_inner(Msg::Control(command))])
            }
            Msg::Popover(m) => self.popover_update(m),
            Msg::LuaCall(widget, func, arg) => {
                let lua = self.lua.clone();
                Task::perform(
                    async move {
                        if let Err(e) = lua.call(func, arg).await {
                            tracing::warn!("{widget} : {e}");
                        }
                        widget
                    },
                    Msg::Repoll,
                )
            }
            Msg::Repoll(widget) => {
                self.last_poll.remove(&widget);
                self.poll()
            }
            Msg::BarDragStart(z, i) => {
                let b = self
                    .settings
                    .bar
                    .get_or_insert_with(|| crate::settings::BarSettings::from_config(&self.cfg));
                self.bar_drag = b.can_drag_entry((z, i)).then_some(((z, i), None));
                Task::none()
            }
            Msg::BarAnchor(id, key, bounds) => {
                self.bar_anchors.insert((id, key), bounds);
                self.refresh_popover_anchor()
            }
            Msg::BarLayout(id, hidden, full, zones) => {
                self.bar_hidden.insert(id, hidden);
                let mut resize = Task::none();
                if full > 0 && self.bar_folds_layouts(id, full) {
                    self.bar_layouts_folded.insert(id);
                } else if full > 0 {
                    self.bar_full_width.insert(id, full);
                    resize = self.bar_fit_content(id, full);
                }
                self.bar_zone_extents.insert(id, zones);
                Task::batch([resize, self.refresh_popover_anchor()])
            }
            Msg::BarReveal(id, hover) => self.bar_hover(id, hover),
            Msg::BarRevealApply(id, generation, show) => {
                let reveal = self.bar_reveal_apply(id, generation, show);
                // Barre masquée hors survol à laquelle le raccourci a donné le
                // clavier (HIG ENT-02) : parue, son premier module est choisi.
                if show && self.bar_keyboard == Some(id) {
                    // Au tour suivant : la barre est dessinée quand le focus se pose.
                    return Task::batch([reveal, Task::done(Msg::BarFocusFirst(id))]);
                }
                reveal
            }
            Msg::BarFocusFirst(id) => self.bar_focus_first(id),
            Msg::BarIslandInput(id, bounds) => self.bar_input(id, Some(bounds)),
            Msg::ControlToggle(id) => {
                if self.control_actions.get(&id).is_some_and(Option::is_none) {
                    return Task::none();
                }
                let Some(config::WidgetKind::Lua {
                    toggle: Some(func), ..
                }) = self
                    .cfg
                    .widgets
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| &w.kind)
                else {
                    return Task::none();
                };
                let (lua, func, generation) = (self.lua.clone(), *func, self.widget_generation);
                self.control_actions.insert(id.clone(), None);
                self.control_since.insert(id.clone(), Instant::now());
                Task::perform(async move { lua.call(func, None).await }, move |r| {
                    Msg::ControlToggled(generation, id.clone(), r)
                })
            }
            Msg::ControlToggled(generation, id, result) => {
                if generation != self.widget_generation {
                    return Task::none();
                }
                // La pulsation s'arrête à la réponse (HIG SYS-07) ; une
                // nouvelle configuration a déjà tout vidé.
                self.control_since.remove(&id);
                match result {
                    Ok(()) => {
                        self.control_actions.remove(&id);
                    }
                    Err(error) => {
                        self.control_actions.insert(id.clone(), Some(error));
                    }
                }
                self.last_poll.remove(&id);
                self.poll()
            }
            Msg::BarDragOver(z, i) => {
                if let Some((from, over)) = self.bar_drag.as_mut() {
                    *over = self
                        .settings
                        .bar
                        .as_ref()
                        .filter(|b| b.can_drop_entry(*from, (z, i)))
                        .map(|_| (z, i));
                }
                Task::none()
            }
            Msg::BarDragLeave(z) => {
                if let Some((_, over)) = self.bar_drag.as_mut()
                    && over.is_some_and(|(zone, _)| z == usize::MAX || zone == z)
                {
                    *over = None;
                }
                Task::none()
            }
            Msg::BarDragCancel => {
                self.bar_drag = None;
                Task::none()
            }
            Msg::BarDragEnd => {
                if self.finish_bar_drag() {
                    self.commit_reload()
                } else {
                    Task::none()
                }
            }
            Msg::LightValue(l) => {
                self.pending_widgets.remove("bar:light");
                self.light = l;
                // Le bandeau Affichage du centre de contrôle n'existe qu'une
                // fois la luminosité de l'écran connue (DDC/CI répond après
                // l'ouverture) : la carte reprend sa hauteur.
                if self.popover.as_ref().is_some_and(|p| p.dashboard.is_some()) {
                    return self.refresh_popover_anchor();
                }
                Task::none()
            }
            Msg::LightSet(t, v) => {
                self.light.set_level(t, v);
                Task::none()
            }
            Msg::LightApply(t) => {
                let v = self.light.level(t).unwrap_or(0.0);
                match self.light.set_level(t, v) {
                    Some(raw) => Task::perform(
                        bar::apply_light(self.light.clone(), t, raw),
                        Msg::LightValue,
                    ),
                    None => Task::none(),
                }
            }
            Msg::LightStep(t, d) => {
                let v = self.light.level(t).unwrap_or(0.0) + d as f32 / 100.0;
                // L'écran ne descend jamais au noir complet par la molette.
                let floor = if t == bar::LightTarget::Kbd {
                    0.0
                } else {
                    0.01
                };
                match self.light.set_level(t, v.max(floor)) {
                    Some(raw) => Task::perform(
                        bar::apply_light(self.light.clone(), t, raw),
                        Msg::LightValue,
                    ),
                    None => Task::none(),
                }
            }
            Msg::VolumeSet(v) => {
                if let Some(cur) = self.volume.as_mut() {
                    cur.0 = v;
                }
                self.volume_action(vec![
                    "set-volume".into(),
                    "@DEFAULT_AUDIO_SINK@".into(),
                    format!("{v:.2}"),
                ])
            }
            Msg::TrayItems(items) => {
                self.pending_widgets.remove("bar:tray");
                self.tray_imgs
                    .retain(|key, _| items.iter().any(|item| &item.key == key));
                let mut tasks = Vec::new();
                for t in &items {
                    if let Some((w, h, data)) = &t.pixmap {
                        use std::hash::{Hash, Hasher};
                        let mut hs = std::collections::hash_map::DefaultHasher::new();
                        data.hash(&mut hs);
                        let fp = hs.finish();
                        if self.tray_imgs.get(&t.key).is_none_or(|(f, _)| *f != fp) {
                            self.tray_imgs.insert(
                                t.key.clone(),
                                (fp, image::Handle::from_rgba(*w, *h, data.clone())),
                            );
                        }
                    } else if let Some(n) = &t.icon_name {
                        self.tray_imgs.remove(&t.key);
                        tasks.push(self.want_icon(n));
                    }
                }
                self.tray = items;
                Task::batch(tasks)
            }
            Msg::TrayActivate(_bar, bus, path, secondary) => Task::perform(
                async move {
                    let (x, y) = tokio::task::spawn_blocking(hypr::cursor_pos)
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    crate::tray::activate(bus, path, secondary, x as i32, y as i32).await;
                },
                |_| Msg::Noop,
            ),
            Msg::Resized(id, size) => {
                self.sizes.insert(id, size);
                // Coup d'œil : la vidéo suit la taille de la fenêtre (MLG-437).
                self.quicklook_resized(id, size);
                // Panorama : les zones bougent, la vidéo et les trous suivent.
                let pip = if self.panorama_owns(id) {
                    self.panorama.regions.remove(&id);
                    self.sync_pip()
                } else {
                    Task::none()
                };
                Task::batch([self.convex_frame_input(id), self.convex_dock_input(id), pip])
            }
            Msg::Closed(id) => {
                if self.panorama_closed(id) {
                    return self.sync_pip();
                }
                if let Some(t) = self.accord_perdu(id) {
                    return t;
                }
                if self.osd.as_ref().is_some_and(|o| o.win == id) {
                    self.osd = None;
                    return Task::none();
                }
                if self.space_map.as_ref().is_some_and(|c| c.win == id) {
                    self.space_map = None;
                    return Task::none();
                }
                if self.toasts.win == Some(id) {
                    self.toasts.win = None;
                    self.toasts.keyboard = false;
                    return Task::none();
                }
                if self.problem.as_ref().is_some_and(|p| p.win == id) {
                    self.problem = None;
                    return Task::none();
                }
                if self.key_conflict.as_ref().is_some_and(|k| k.win == id) {
                    self.key_conflict = None;
                    return Task::none();
                }
                if self.tour_win == Some(id) {
                    self.tour_win = None;
                    return Task::none();
                }
                if self.wizard.as_ref().is_some_and(|w| w.win == id) {
                    self.wizard = None;
                    return Task::none();
                }
                if self.search.as_ref().is_some_and(|s| s.win == id) {
                    self.search = None;
                    return Task::none();
                }
                if self.switcher.as_ref().is_some_and(|s| s.win == id) {
                    self.switcher = None;
                    return Task::none();
                }
                if self.force_quit.as_ref().is_some_and(|f| f.win == id) {
                    self.force_quit = None;
                    return Task::none();
                }
                if self.islands.as_ref().is_some_and(|i| i.win == id) {
                    self.islands = None;
                    return Task::none();
                }
                // Fenêtre du Coup d'œil fermée par Hyprland (MLG-435) : comme
                // Échap (clavier rendu au dialogue, bureau levé resynchronisé).
                if self.quicklook.as_ref().is_some_and(|q| q.win == id) {
                    return self.quicklook_closed();
                }
                if self.expose.as_ref().is_some_and(|e| e.win == id) {
                    self.expose = None;
                    return Task::none();
                }
                if self
                    .icon_menu
                    .as_ref()
                    .is_some_and(|m| m.win == id || m.catcher == id)
                {
                    return self.close_icon_menu();
                }
                if self.mfa_dialog.as_ref().is_some_and(|d| d.win == id) {
                    if let Some(mut d) = self.mfa_dialog.take() {
                        d.wipe();
                    }
                    return Task::none();
                }
                if self.mfa_fenetre.as_ref().is_some_and(|f| f.win == id) {
                    self.mfa_fenetre_oublier();
                    return Task::none();
                }
                if self
                    .popover
                    .as_ref()
                    .is_some_and(|p| p.win == id || p.catcher == id)
                {
                    // Fermé par le compositeur : on referme l'autre surface aussi.
                    return self.destroy_popover();
                }
                if self.panel.as_ref().is_some_and(|p| p.surface == id) {
                    self.panel = None;
                    self.panel_fade = None;
                    self.fenetres_assistant = None;
                    return Task::batch([self.close_identify(), self.sync_window_gaps()]);
                }
                // Tiroir de l'assistant fermé : caché seulement, la session continue.
                if let Some(c) = self.chat.as_mut().filter(|c| c.surface == Some(id)) {
                    c.surface = None;
                    return self.sync_window_gaps();
                }
                if self.launcher_popup.as_ref().is_some_and(|p| p.id == id) {
                    self.launcher_popup = None;
                    return Task::none();
                }
                self.launcher_surfaces.remove(&id);
                self.bar_surfaces.remove(&id);
                self.bar_over_fullscreen.remove(&id);
                self.corners.forget(id);
                // Barre disparue : elle ne tient plus le clavier.
                if self.bar_keyboard == Some(id) {
                    self.bar_keyboard = None;
                }
                self.convex_frames.remove(&id);
                self.surfaces.remove(&id);
                self.raised.remove(&id);
                self.sizes.remove(&id);
                Task::none()
            }
            Msg::Drop(id, ev) => self.on_drop(id, ev),
            Msg::Cursor(id, p) => {
                self.cursor.insert(id, p);
                self.expose_cursor(id, p);
                if let Some(d) = self.wdrag.as_mut()
                    && d.win == id
                {
                    let (dx, dy) = (p.x - d.start.x, p.y - d.start.y);
                    if d.moved || dx.abs() + dy.abs() > DRAG_THRESHOLD {
                        d.moved = true;
                        let mut np = d.from.clone();
                        np.x = (d.from.x + dx).round();
                        np.y = (d.from.y + dy).round();
                        let wid = d.id.clone();
                        self.settings.place_widget(&wid, np);
                        let next = self.settings.apply_to(&self.cfg);
                        return self.install_config(Arc::new(next));
                    }
                    return Task::none();
                }
                self.desk_cursor(id, p)
            }
            // Exposé : clic sur une vignette, ou dépôt sur un espace.
            Msg::Released if self.expose.as_ref().is_some_and(|e| e.press.is_some()) => {
                self.expose_release()
            }
            // Écran « Espaces de travail » : clic ou dépôt d'une fenêtre glissée.
            Msg::Released if self.overview.as_ref().is_some_and(|o| o.press.is_some()) => {
                self.overview_release()
            }
            Msg::Released if self.wdrag.is_some() => {
                let moved = self.wdrag.take().is_some_and(|d| d.moved);
                if moved {
                    // Le glisser d'un widget a servi : plus d'astuce (HIG DAT-07).
                    if let Some(p) = self.panel.as_mut() {
                        p.widgets.tip = None;
                    }
                    let used = self.tip_used("reglages-glisser-widget");
                    Task::batch([used, self.panel_update(PanelMsg::Commit)])
                } else {
                    Task::none()
                }
            }
            Msg::KeyboardLeft(id) => {
                // Le volet des Réglages ne tient plus le clavier : une fenêtre
                // l'a repris ; son raccourci le lui rendra (HIG ENT-02).
                if let Some(p) = self.panel.as_mut().filter(|p| p.surface == id) {
                    p.keyboard = false;
                }
                // La barre qui tient le clavier l'a laissé à autre chose que
                // son menu (une fenêtre, un clic) : elle le rend.
                let menu_of_bar = self
                    .popover
                    .as_ref()
                    .is_some_and(|p| p.bar == id && !p.closing());
                if self.bar_keyboard == Some(id) && !menu_of_bar {
                    return self.bar_release(id);
                }
                // Le panneau des réglages du Panorama a laissé le clavier : il
                // lâche sa prise et reste affiché (le toucher la reprend).
                if self.panorama.module_sheet_keyboard == Some(id) {
                    self.panorama.module_sheet_keyboard = None;
                    return Task::done(Msg::KeyboardInteractivityChange {
                        id,
                        keyboard_interactivity:
                            iced_layershell::reexport::KeyboardInteractivity::None,
                    });
                }
                self.launcher_keyboard_left(id)
            }
            Msg::Released if self.bar_drag.is_some() => self.update_inner(Msg::BarDragEnd),
            Msg::Released => self.desk_released(),
            Msg::Key(id, key) => {
                // Boîte « Forcer à quitter » (HIG ENT-10) : sa surface tient le
                // clavier seule, ses touches lui reviennent d'abord — flèches haut
                // et bas changent de ligne, Entrée arme puis tue, Échap recule.
                if self.force_quit.as_ref().is_some_and(|f| f.win == id) {
                    use keyboard::key::Named;
                    return match key {
                        keyboard::Key::Named(Named::Escape) => {
                            self.force_quit_update(force_quit::FqMsg::Cancel)
                        }
                        keyboard::Key::Named(Named::Enter) => {
                            self.force_quit_update(force_quit::FqMsg::Force)
                        }
                        keyboard::Key::Named(Named::ArrowDown) => {
                            self.force_quit_update(force_quit::FqMsg::Move(true))
                        }
                        keyboard::Key::Named(Named::ArrowUp) => {
                            self.force_quit_update(force_quit::FqMsg::Move(false))
                        }
                        _ => Task::none(),
                    };
                }
                // Carte des îlots : Échap referme, le reste va au nom.
                if self.islands.as_ref().is_some_and(|i| i.win == id) {
                    return match key {
                        keyboard::Key::Named(keyboard::key::Named::Escape) => {
                            self.islands_update(islands::IslMsg::Cancel)
                        }
                        _ => Task::none(),
                    };
                }
                // Exposé (MLG-363) : flèches, Entrée, frappe, Échap.
                if self.expose.as_ref().is_some_and(|e| e.win == id) {
                    return self.expose_key(&key);
                }
                // Coup d'œil (MLG-362) : Espace ou Échap referme, Entrée ouvre,
                // les flèches passent au fichier voisin.
                // (touches tenues par la carte, `QuickLook::touche`).
                if self.quicklook.as_ref().is_some_and(|q| q.win == id) {
                    return self.quicklook_key(&key);
                }
                // Réglages d'un module sur le Panorama : sa surface tient le
                // clavier pour son champ, qui a déjà reçu la touche ; Échap
                // referme le panneau.
                if self.panorama.module_sheet_keyboard == Some(id) {
                    return match key {
                        keyboard::Key::Named(keyboard::key::Named::Escape) => self.panorama_update(
                            plugins::panorama::surface::PMsg::ModuleSettings(None),
                        ),
                        _ => Task::none(),
                    };
                }
                // Menu ouvert : flèches, Tab, Entrée et Échap sont à lui (MLG-306).
                if let Some(t) = self.icon_menu_key(&key, self.mods.shift()) {
                    return t;
                }
                // Menu de la barre : flèches, Tab, Entrée et Espace le
                // parcourent (HIG ACC-01) ; Échap garde son chemin.
                if let Some(t) = self.popover_menu_key(id, &key, self.mods.shift()) {
                    return t;
                }
                if self.bar_drag.is_some()
                    && key == keyboard::Key::Named(keyboard::key::Named::Escape)
                {
                    self.bar_drag = None;
                    return Task::none();
                }
                // Capture d'un raccourci (Réglages → Raccourcis) : les touches
                // vont à la capture, Échap compris.
                if self
                    .panel
                    .as_ref()
                    .is_some_and(|p| p.keys.capture.is_some())
                {
                    return Task::none();
                }
                // Assistant de configuration : Échap le ferme (les choix restent).
                if self.wizard.is_some()
                    && key == keyboard::Key::Named(keyboard::key::Named::Escape)
                {
                    return self.wizard_update(wizard::WMsg::Finish);
                }
                // Tab la parcourt ; Entrée et Espace vont à ses commandes.
                if self.wizard.as_ref().is_some_and(|w| w.win == id) {
                    return if key == keyboard::Key::Named(keyboard::key::Named::Tab) {
                        self.wizard_tab(self.mods.shift(), self.mods.control())
                    } else {
                        Task::none()
                    };
                }
                // Carte myMFA : Échap l'annule ; Entrée referme « Coffre prêt » ; Tab
                // passe du mot de passe à sa confirmation et retour.
                if self.mfa_dialog.is_some()
                    && key == keyboard::Key::Named(keyboard::key::Named::Escape)
                {
                    return self.close_mfa_dialog();
                }
                if self.mfa_fenetre.is_some()
                    && key == keyboard::Key::Named(keyboard::key::Named::Escape)
                {
                    return self.mfa_fenetre_close();
                }
                if self.mfa_ready_open() && key == keyboard::Key::Named(keyboard::key::Named::Enter)
                {
                    return self.mfa_update(mymfa::MMsg::Submit);
                }
                if self.mfa_dialog.is_some()
                    && key == keyboard::Key::Named(keyboard::key::Named::Tab)
                {
                    return self.mfa_update(mymfa::MMsg::Tab);
                }
                // Écran « Espaces de travail » : Échap referme (ou annule le
                // renommage), Entrée ouvre l'espace choisi, les flèches et Tab
                // choisissent.
                if self.overview.is_some() {
                    return self.overview_key(&key, self.mods.shift());
                }
                // Sélecteur de fenêtres : Échap annule, Entrée valide, flèches et Tab.
                if self.switcher.is_some() {
                    use keyboard::key::Named;
                    return match key {
                        keyboard::Key::Named(Named::Escape) => self.close_switcher(),
                        keyboard::Key::Named(Named::Enter) => self.switcher_commit(),
                        keyboard::Key::Named(Named::ArrowDown | Named::Tab) => {
                            self.switch_windows(false)
                        }
                        keyboard::Key::Named(Named::ArrowUp) => self.switch_windows(true),
                        _ => Task::none(),
                    };
                }
                // Recherche ouverte : Échap la ferme, les flèches choisissent.
                if self.search.is_some() {
                    use keyboard::key::Named;
                    return match key {
                        keyboard::Key::Named(Named::Escape) => self.close_search(),
                        // `:f` : Espace ouvre le Coup d'œil quand la sélection
                        // a été déplacée aux flèches, Maj + Espace toujours.
                        keyboard::Key::Named(Named::Space) => self.search_space_key(),
                        keyboard::Key::Named(Named::ArrowDown) => self.search_move(true),
                        keyboard::Key::Named(Named::ArrowUp) => self.search_move(false),
                        // Grille : gauche et droite d'une tuile (le champ garde
                        // ces touches quand on y tape).
                        // Caractères (`:e`, MLG-365) : la grille aussi.
                        keyboard::Key::Named(Named::ArrowRight)
                            if self
                                .search
                                .as_ref()
                                .is_some_and(|s| s.grid || s.chars_query().is_some()) =>
                        {
                            self.search_step(1)
                        }
                        keyboard::Key::Named(Named::ArrowLeft)
                            if self
                                .search
                                .as_ref()
                                .is_some_and(|s| s.grid || s.chars_query().is_some()) =>
                        {
                            self.search_step(-1)
                        }
                        _ => Task::none(),
                    };
                }
                // La pile des bulles tient le clavier (HIG ENT-01) : elle
                // garde ses touches.
                if self.toasts.keyboard && self.toasts.win == Some(id) {
                    return self.toasts_key(&key);
                }
                // La barre tient le clavier (raccourci `keys.focus_bar`, HIG
                // ENT-02) : elle garde ses touches.
                if self.bar_keyboard == Some(id) {
                    return self.bar_key(id, &key);
                }
                // Le dock tient le clavier : il garde ses touches.
                if self.launcher_surfaces.contains_key(&id)
                    || (self.bar_surfaces.contains_key(&id)
                        && self.launcher_runtime.focus.is_some())
                {
                    return self.launcher_key(id, &key);
                }
                if key == keyboard::Key::Named(keyboard::key::Named::Escape) {
                    // Alerte d'un problème : au-dessus de tout, Échap la ferme
                    // comme son bouton (HIG PRES-01).
                    if self.problem.is_some() {
                        return self.problem_update(problem::PrMsg::Close);
                    }
                    if self.icon_menu.is_some() {
                        return self.close_icon_menu();
                    }
                    if self.popover.is_some() {
                        self.menu_request += 1;
                        return self.close_popover();
                    }
                    // La valeur d'un curseur se saisit (HIG SEL-08) : Échap
                    // referme son champ avant le tiroir.
                    if self.panel.as_ref().is_some_and(|p| p.slider.is_some()) {
                        return self.panel_update(PanelMsg::SliderClose);
                    }
                    if self.panel.is_some() {
                        return self.close_panel();
                    }
                    if self.chat_shown() {
                        return self.close_chat();
                    }
                    // Échap ne change pas de mode : il retire la sélection.
                    self.clear_selection();
                    return Task::none();
                }
                if self
                    .popover
                    .as_ref()
                    .is_some_and(|p| p.win == id && p.dashboard.is_some())
                {
                    return popover::continuity::handle_key(
                        &key,
                        self.mods.shift(),
                        self.mods.control(),
                    );
                }
                // Carte Notifications et vue étendue d'une activité : Tab et
                // Maj + Tab parcourent leurs commandes sans en sortir (HIG
                // ENT-01).
                if key == keyboard::Key::Named(keyboard::key::Named::Tab)
                    && self.popover.as_ref().is_some_and(|p| {
                        p.win == id
                            && matches!(
                                p.kind,
                                popover::Kind::Notifications | popover::Kind::Activity(_)
                            )
                    })
                {
                    return focus::step(
                        iced::advanced::widget::Id::new(toasts::POPOVER_SCOPE),
                        self.mods.shift(),
                    );
                }
                // Le panneau a ses propres champs de saisie : pas de navigation
                // dessous ; Tab et Maj + Tab passent d'un champ à l'autre.
                if self.panel.is_some() || self.chat_shown() {
                    if key == keyboard::Key::Named(keyboard::key::Named::Tab) {
                        // Le tiroir : Tab ne sort pas du volet et atteint ses
                        // commandes enveloppées (HIG ENT-01) ; la conversation
                        // seule garde le parcours de ses champs.
                        let in_chat = self.chat.as_ref().is_some_and(|c| c.surface == Some(id));
                        return if self.panel.is_some() && !in_chat && self.mods.control() {
                            self.panel_focus_jump(self.mods.shift())
                        } else if self.panel.is_some() && !in_chat {
                            self.panel_focus_step(self.mods.shift())
                        } else if self.mods.shift() {
                            iced::widget::operation::focus_previous()
                        } else {
                            iced::widget::operation::focus_next()
                        };
                    }
                    return Task::none();
                }
                // Bureau : Tab descend dans le dock (Échap y remonte).
                if key == keyboard::Key::Named(keyboard::key::Named::Tab)
                    && let Some(monitor) = self.surfaces.get(&id).cloned()
                {
                    return self.launcher_grab(&monitor, false);
                }
                self.navigate(id, &key)
            }
            Msg::Desk(m) => self.desk_update(m),
            Msg::SnapDragTick => self.snap_drag_tick(),
            Msg::SnapDragAt(at) => self.snap_drag_at(at),
            Msg::WidgetOpen(id) => self.widget_open(&id),
            Msg::WidgetPress(win, wid) => {
                let Some(from) = self
                    .cfg
                    .widgets
                    .iter()
                    .find(|w| w.id == wid)
                    .map(|w| w.placement())
                else {
                    return Task::none();
                };
                let start = self.cursor.get(&win).copied().unwrap_or(Point::ORIGIN);
                if let Some(p) = self.panel.as_mut() {
                    p.select_widget(&wid);
                    // Son éditeur est dans l'onglet « Sur ce bureau ».
                    self.subtabs.insert(plugins::widgets::INFO.id, "bureau");
                    self.panel_tab = plugins::widgets::INFO.id;
                }
                self.wdrag = Some(WidgetDrag {
                    win,
                    id: wid,
                    start,
                    from,
                    moved: false,
                });
                Task::none()
            }
            Msg::Hover(key, on) => {
                let from = self.hover_value(&key);
                self.hover_fades.insert(
                    key,
                    Fade {
                        from,
                        to: if on { 1.0 } else { 0.0 },
                        start: Instant::now(),
                        dur: self.motion_duration(),
                    },
                );
                Task::none()
            }
            Msg::Launch(i) => self.launch(i),
            Msg::Media(bus, method) => {
                for w in &self.cfg.widgets {
                    if matches!(w.kind, WidgetKind::Media { .. }) {
                        self.last_poll.remove(&w.id);
                    }
                }
                Task::perform(widgets::media_control(bus, method), |_| Msg::Noop).chain(
                    Task::perform(tokio::time::sleep(Duration::from_millis(150)), |_| {
                        Msg::Poll
                    }),
                )
            }
            Msg::ConvexFrameReady(id) => self.convex_frame_input(id),
            Msg::Corner(m) => self.corners_update(m),
            Msg::ConvexHover(m, p, inside) => self.convex_hover(m, p, inside),
            Msg::ConvexHide(m, p, t) => self.convex_hide(m, p, Some(t)),
            Msg::ConvexWake(m, inside) => self.convex_wake(m, inside),
            Msg::ConvexClose(m, p) => self.convex_hide(m, p, None),
            Msg::PopoverShown(id) => self.popover_shown(id),
            Msg::MotionSettled => Task::batch([
                self.launcher_frame(),
                self.convex_frame_tick(),
                self.popover_frame(),
                self.search_frame(),
                self.toasts_frame(),
            ]),
            Msg::DrawerFullscreen(added, dropped) => {
                for a in dropped {
                    self.fs_held.remove(&a);
                }
                self.fs_held.extend(added);
                Task::none()
            }
            Msg::DrawerFloats(held) => {
                self.float_held = held;
                Task::none()
            }
            Msg::PackRecolored => {
                let cfg = self.cfg.clone();
                let change = crate::desktop_context::next_change();
                let publish = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::desktop_context::publish_change(change, &cfg.general)
                        })
                        .await
                    },
                    |_| Msg::Noop,
                );
                let mut tasks = vec![self.reload_icons(), publish];
                if self.panel.is_some() {
                    tasks.push(plugins::theme_icons::load());
                }
                Task::batch(tasks)
            }
            Msg::Noop => Task::none(),
            Msg::A11yAction(key) => self.a11y_action(&key),
            // Messages layer-shell : traités par iced_layershell.
            _ => Task::none(),
        }
    }

    /// Ce que les pages des Réglages suivent tant qu'elles sont affichées :
    /// dans le tiroir du bureau comme dans leur programme (`reglages.rs`).
    fn abonnements_reglages(&self) -> Vec<Subscription<Msg>> {
        let mut subs = Vec::new();
        // Confidentialité et sécurité ouvert (MLG-485) : qui se sert de la
        // caméra, du micro ou de l'écran, relevé toutes les 3 s.
        if self.panel.as_ref().is_some_and(|p| p.tab == "privacy") {
            subs.push(
                iced::time::every(Duration::from_secs(3))
                    .map(|_| plugins::privacy::wrap(plugins::privacy::Msg::Tick)),
            );
        }
        // Capture d'un raccourci : chaque touche, sans modificateurs appliqués.
        if self
            .panel
            .as_ref()
            .is_some_and(|p| p.keys.capture.is_some())
        {
            subs.push(iced::event::listen_with(|e, _, _| match e {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    ..
                }) => Some(plugins::keys::wrap(plugins::keys::Msg::CaptureKey(
                    key,
                    physical_key,
                    modifiers,
                ))),
                _ => None,
            }));
        }
        if self.screens_pending.is_some() {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::ScreensTick));
        }
        // Couleurs des écrans ouvertes : problèmes des tables et programmes
        // gênants revus (un wlsunset lancé après coup apparaît, killswitch).
        if self.panel.as_ref().is_some_and(|p| p.tab == "colors") {
            subs.push(
                iced::time::every(Duration::from_secs(3))
                    .map(|_| plugins::colors::wrap(plugins::colors::Msg::Status)),
            );
        }
        subs
    }

    fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            Subscription::run(control::server_stream).map(Msg::Control),
            // État du démon d'index : la loupe du dock affiche la pastille.
            Subscription::run(crate::ui::plugins::index::status_stream),
            // Trousseau myMFA : état et demandes de déverrouillage (sans client : rien).
            Subscription::run(mymfa::stream).map(|e| Msg::Mymfa(mymfa::MMsg::Event(e))),
            // Démon de notifications (bulles) ; inactif si un autre tient le nom.
            Subscription::run(toasts::stream).map(|e| Msg::Toasts(toasts::TMsg::Event(e))),
            // Pont d'accessibilité (AT-SPI) : servi seulement si un lecteur
            // d'écran le demande (HIG ACC-01).
            Subscription::run(crate::a11y::daemon::stream).map(|()| Msg::Noop),
            // `DoAction` du pont : le clic du nœud désigné.
            Subscription::run(crate::a11y::requests).map(Msg::A11yAction),
            Subscription::run(control::signal_stream).map(Msg::Control),
            Subscription::run(hypr::stream).map(Msg::Hypr),
            Subscription::run_with(self.config_path.clone(), |path: &PathBuf| {
                watch_stream(path.as_path())
            })
            .map(|_| Msg::ConfigChanged),
            // Moteur de thème : un thème posé hors du démon (MLG-231).
            Subscription::run(engine::stream).map(|_| Msg::ThemeEngineChanged),
            iced::window::resize_events().map(|(id, s)| Msg::Resized(id, s)),
            iced::window::close_events().map(Msg::Closed),
        ];
        // La carte des îlots prend le curseur dès qu'elle paraît.
        if self.islands.is_some() {
            subs.push(
                iced::window::open_events().map(|id| Msg::Islands(islands::IslMsg::Shown(id))),
            );
        }
        // Mise à jour de hyprdesk depuis son dépôt cloné (MLG-506) : relancée
        // quand le réglage change.
        if self.cfg.general.self_update != crate::self_update::Mode::Off {
            subs.push(
                Subscription::run_with(
                    (
                        self.config_path.clone(),
                        self.cfg.general.self_update,
                        self.cfg.general.self_update_hours,
                    ),
                    crate::self_update::stream,
                )
                .map(|()| Msg::Noop),
            );
        }
        // Copies automatiques (MLG-626).
        let sauvegarde = crate::backup::options(&self.cfg.general);
        if sauvegarde.schedule != crate::backup::Schedule::Off
            && !sauvegarde.destination.trim().is_empty()
        {
            subs.push(
                Subscription::run_with(
                    (
                        self.config_path.clone(),
                        sauvegarde.destination.trim().to_string(),
                        sauvegarde.schedule.id(),
                    ),
                    crate::backup::echeance::stream,
                )
                .map(|()| Msg::Noop),
            );
        }
        if let Some(dashboard) = self
            .popover
            .as_ref()
            .filter(|p| !p.closing())
            .and_then(|p| p.dashboard.as_ref())
        {
            subs.push(Subscription::run_with(
                dashboard.id,
                popover::continuity::samples,
            ));
        }
        subs.extend(self.accord_subscription());
        // Cast vers la zone vidéo (MLG-217, MLG-218) : page du téléphone et
        // récepteur YouTube, tant qu'un écran Panorama est là.
        if self.cfg.plugin_on("panorama")
            && crate::panorama::cast::enabled(&self.cfg)
            && !self.panorama_monitors().is_empty()
        {
            subs.push(Subscription::run(crate::panorama::cast::stream).map(Msg::Control));
        }
        // Menu global (MLG-367) : le registrar tenu tant que le réglage est
        // activé, que la barre soit affichée ou non ; l'abonnement retiré, le
        // nom est rendu.
        if self.global_menu_enabled() {
            subs.push(Subscription::run(crate::globalmenu::stream).map(Msg::GlobalMenu));
        }
        // Webradio : niveaux du son pour la barre « flux vocal ».
        if self.panorama.radio.is_some() {
            subs.push(
                Subscription::run(crate::panorama::radio_play::levels)
                    .map(|l| Msg::Panorama(panorama::PMsg::Levels(l))),
            );
        }
        // LYRA vocale : écoute du mot « Lyra » (bouton micro du Panorama, ou
        // module de barre `voice`).
        // Sans endroit où la voir (Panorama coupé, module `voice` absent de la
        // barre) ou sans LYRA, le micro reste fermé.
        if self.voice_allowed() && crate::voice::ready() {
            // Micro choisi : changer de micro relance l'écoute.
            subs.push(
                Subscription::run_with(
                    self.cfg.general.panorama.voice_mic.clone(),
                    |mic: &String| crate::voice::stream(mic.clone()),
                )
                .map(|e| Msg::Panorama(panorama::PMsg::Voice(e))),
            );
        }
        // Fonds vidéo affichés : une boucle ffmpeg par clé de lecture (une
        // pour tous les écrans qui montrent la même vidéo ; une par écran
        // pour une scène étalée).
        // Écran caché (verrou, DPMS, plein écran) : sa lecture s'arrête, la
        // dernière trame reste affichée, et ffmpeg repart à la reprise
        // (MLG-132).
        let mut video_keys: HashSet<WallKey> = HashSet::new();
        for (monitor, s) in &self.shown {
            if let Wall::Image(k) = &s.current
                && crate::video::is_video(&k.0)
                && self.screen_visible(monitor)
            {
                video_keys.insert(video_source(k));
            }
        }
        for k in video_keys {
            subs.push(Subscription::run_with(k.clone(), |key: &WallKey| {
                video_wall(key)
            }));
        }
        // Échéance des bulles : seulement s'il y en a une qui expire (une bulle
        // persistante ne réveillait plus rien d'autre, deux fois par seconde
        // indéfiniment — MLG-136).
        // Lecteur du Coup d'œil (MLG-437) : il vit tant que sa demande est là.
        // Image animée du Coup d'œil (MLG-362), hors mouvement réduit : la
        // carte tient ses abonnements.
        if let Some(s) = self.quicklook_subscription() {
            subs.push(s);
        }
        if self.toasts.list.iter().any(|t| t.lifetime().is_some()) {
            subs.push(
                iced::time::every(Duration::from_millis(500))
                    .map(|_| Msg::Toasts(toasts::TMsg::Tick)),
            );
        }
        // Fin programmée du Silence (HIG PAT-04) : un message à l'échéance,
        // et rien d'autre tant qu'elle n'est pas atteinte.
        if let Some(until) = self.toasts.dnd.then_some(self.toasts.dnd_until).flatten() {
            subs.push(
                Subscription::run_with(until, |until: &i64| toasts::silence_ends(*until))
                    .map(Msg::Toasts),
            );
        }
        // Temps d'écran (MLG-482) : inactivité de la session et relevé
        // toutes les 30 s ; le ménage horaire (corbeille) s'y accroche.
        if !self.preview {
            subs.push(Subscription::run(crate::screentime::idle_stream).map(Msg::ScreenIdle));
            subs.push(iced::time::every(Duration::from_secs(30)).map(|_| Msg::ScreenTick));
            // Veille de HyprPerf (MLG-528, MLG-529) : groupes, emballements,
            // historique ; n'émet rien.
            subs.push(Subscription::run(crate::perfmon_veille::boucle).map(|()| Msg::Noop));
        }
        // Modes Concentration programmés (MLG-479) : relevés toutes les 30 s
        // tant que hyprdesk tient le service de notifications.
        if self.toasts.active {
            subs.push(
                iced::time::every(Duration::from_secs(30))
                    .map(|_| Msg::Toasts(toasts::TMsg::Schedule)),
            );
        }
        if self.osd.is_some() {
            subs.push(iced::time::every(Duration::from_millis(250)).map(|_| Msg::OsdTick));
        }
        if self.snap_drag.is_some() {
            subs.push(iced::time::every(desktop::FILES_GHOST_TICK).map(|_| Msg::SnapDragTick));
        }
        if self.desk.files_ghost.is_some() {
            subs.push(
                iced::time::every(desktop::FILES_GHOST_TICK)
                    .map(|_| Msg::Desk(desktop::DMsg::GhostTick)),
            );
        }
        if self.panorama_ticking() {
            subs.push(
                iced::time::every(panorama::TICK).map(|_| Msg::Panorama(panorama::PMsg::Tick)),
            );
            if let Some(frame) = self.panorama_pace() {
                subs.push(
                    iced::time::every(frame).map(|_| Msg::Panorama(panorama::PMsg::GraphFrame)),
                );
            }
        }
        if self.listens_to_events() {
            let tracking = self.tracks_pointer();
            subs.push(iced::event::listen_with(listen).with(tracking).filter_map(
                |(tracking, msg)| {
                    if !tracking && matches!(msg, Msg::Cursor(..)) {
                        None
                    } else {
                        Some(msg)
                    }
                },
            ));
        }
        // Conflits de raccourcis : capture d'une autre combinaison (MLG-209).
        if self
            .key_conflict
            .as_ref()
            .is_some_and(|k| k.capture.is_some())
        {
            subs.push(iced::event::listen_with(|e, _, _| match e {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    ..
                }) => Some(Msg::KeyConflict(key_conflict::KcMsg::CaptureKey(
                    key,
                    physical_key,
                    modifiers,
                ))),
                _ => None,
            }));
        }
        // Volume : suivi des événements de PipeWire plutôt qu'un wpctl toutes
        // les 2 s (MLG-134).
        if !self.raised.is_empty() || self.cfg.bar.is_some() || self.screens_off.is_some() {
            subs.push(Subscription::run(bar::volume_stream).map(Msg::VolumeValue));
        }
        if !self.raised.is_empty() {
            subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Msg::Poll));
        } else if self.cfg.bar.is_some() {
            // La barre reste visible : horloge et relevés continuent, à 1 Hz.
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::Poll));
        }
        if self.animating() {
            if self.launcher_animating() && self.convex_options().is_none() {
                let driver = self.launcher_driver();
                subs.push(
                    iced::event::listen_raw(|event, _, id| {
                        matches!(
                            event,
                            Event::Window(iced::window::Event::RedrawRequested(_))
                        )
                        .then_some(id)
                    })
                    .with(driver)
                    .filter_map(|(driver, id)| {
                        driver
                            .is_none_or(|driver| driver == id)
                            .then_some(Msg::Frame)
                    }),
                );
            } else {
                subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Msg::Frame));
            }
        }
        if !self.rot.is_empty() {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::Rotate));
        }
        subs.extend(self.abonnements_reglages());
        subs.push(self.chat_subscription());
        // Applications relues quand leurs dossiers changent : un lanceur
        // ajouté par le portail DynamicLauncher (MLG-430), une application
        // installée paraissent aussitôt dans le Lanceur et le dock.
        if !self.preview {
            subs.push(Subscription::run(launch::apps_changes).map(Msg::Apps));
        }
        // Glisser-déposer de fichiers : toujours écouté ; pendant un survol, la
        // position du pointeur est suivie pour savoir où déposer.
        subs.push(iced::event::listen_with(|e, _, id| match e {
            Event::Window(iced::window::Event::FileHovered(p)) => {
                Some(Msg::Drop(id, DropEvent::Hover(p)))
            }
            Event::Window(iced::window::Event::FilesHoveredLeft) => {
                Some(Msg::Drop(id, DropEvent::Left))
            }
            Event::Window(iced::window::Event::FileDropped(p)) => {
                Some(Msg::Drop(id, DropEvent::File(p)))
            }
            _ => None,
        }));
        if self.desk.drop_hover.is_some() {
            subs.push(iced::event::listen_with(|e, _, id| match e {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Msg::Cursor(id, position))
                }
                _ => None,
            }));
        }
        Subscription::batch(subs)
    }

    // -- Vue ---------------------------------------------------------------------

    fn view(&self, id: Id) -> Element<'_, Msg> {
        // Clic droit dans un champ de saisie : menu d'édition (MLG-309).
        edit::zone(self.view_surface(id), id)
    }

    fn view_surface(&self, id: Id) -> Element<'_, Msg> {
        // Surcharges de l'écran de cette surface (MLG-272).
        tokens::enter_screen(self.surface_screen(id));
        if self.convex_frames.contains_key(&id) {
            return iced::widget::sensor(self.view_convex_frame_on(&self.convex_frames[&id]))
                .key(id)
                .on_show(move |_| Msg::ConvexFrameReady(id))
                .into();
        }
        if self.corners.owns(id) {
            return self.view_corner(id);
        }
        if self.bar_surfaces.contains_key(&id) {
            // Aux opérations, la barre se nomme : le focus y est borné (HIG ENT-02).
            return container(self.view_bar(id))
                .id(plugins::bar::keyboard::scope(id))
                .into();
        }
        if self.panorama_owns(id) {
            // Aux opérations, la surface se nomme : le focus du champ des
            // réglages d'un module y reste borné.
            return container(self.view_panorama(id))
                .id(plugins::panorama::surface::scope(id))
                .into();
        }
        if self.panel.as_ref().is_some_and(|p| p.surface == id) {
            return self.view_panel();
        }
        if self.chat.as_ref().is_some_and(|c| c.surface == Some(id)) {
            return self.view_chat();
        }
        if self.launcher_popup.as_ref().is_some_and(|p| p.id == id) {
            return self.view_launcher_popup();
        }
        if let Some((_, label)) = self.identify.iter().find(|(i, _)| *i == id) {
            return self.view_identify(label);
        }
        if let Some(v) = self.view_accord(id) {
            return v;
        }
        if let Some((mon, img)) = self.color_test_of(id) {
            return self.view_color_test(mon, img);
        }
        if let Some(s) = self.launcher_surfaces.get(&id) {
            let Some(m) = self.monitors.iter().find(|m| m.name == s.monitor) else {
                return Space::new().into();
            };
            // Dock masqué hors survol (MLG-279) : une fine bande au bord.
            if self.dock_hides(id) && !self.bar_revealed(id) {
                return iced::widget::mouse_area(
                    Space::new().width(Length::Fill).height(Length::Fill),
                )
                .on_enter(Msg::BarReveal(id, true))
                .into();
            }
            let dock = self.view_launcher(m, self.fade_value());
            if self.dock_hides(id) {
                return iced::widget::mouse_area(dock)
                    .on_enter(Msg::BarReveal(id, true))
                    .on_exit(Msg::BarReveal(id, false))
                    .into();
            }
            return dock;
        }
        if self.osd.as_ref().is_some_and(|o| o.win == id) {
            return self.view_osd();
        }
        if self.space_map.as_ref().is_some_and(|c| c.win == id) {
            return self.view_space_map();
        }
        if self.polkit.as_ref().is_some_and(|d| d.win == id) {
            return self.view_polkit();
        }
        if self.mfa_dialog.as_ref().is_some_and(|d| d.win == id) {
            return self.view_mfa_dialog();
        }
        if self.mfa_fenetre.as_ref().is_some_and(|f| f.win == id) {
            return self.view_mfa_fenetre();
        }
        if self.toasts.win == Some(id) {
            return self.view_toasts();
        }
        if self.problem.as_ref().is_some_and(|p| p.win == id) {
            return self.view_problem();
        }
        if self.key_conflict.as_ref().is_some_and(|k| k.win == id) {
            return self.view_key_conflict();
        }
        if self.tour_win == Some(id) {
            return self.view_tour();
        }
        if self.wizard.as_ref().is_some_and(|w| w.win == id) {
            return self.view_wizard();
        }
        if self.search.as_ref().is_some_and(|s| s.win == id) {
            return self.view_search();
        }
        if self.switcher.as_ref().is_some_and(|s| s.win == id) {
            return self.view_switcher();
        }
        if self.force_quit.as_ref().is_some_and(|f| f.win == id) {
            return self.view_force_quit();
        }
        if self.islands.as_ref().is_some_and(|i| i.win == id) {
            return self.view_islands();
        }
        if self.quicklook.as_ref().is_some_and(|q| q.win == id) {
            return self.view_quicklook();
        }
        if self.overview.as_ref().is_some_and(|o| o.win == id) {
            return kinetic::probe(self.view_overview(), id);
        }
        if self.expose.as_ref().is_some_and(|e| e.win == id) {
            return self.view_expose();
        }
        if let Some(m) = &self.icon_menu {
            if m.win == id {
                return self.view_icon_menu();
            }
            if m.catcher == id {
                return self.view_icon_catcher();
            }
        }
        if let Some(p) = &self.popover {
            if p.win == id {
                return self.view_popover();
            }
            if p.catcher == id {
                return self.view_catcher();
            }
        }
        if self.is_drag_ghost(id) {
            return self.view_drag_ghost();
        }
        if self.is_snap_preview(id) {
            return self.view_snap_preview();
        }
        if self.is_files_ghost(id) {
            return self.view_files_ghost();
        }
        // Le bureau de cet écran (plugin « Bureau »).
        self.view_desktop(id)
    }

    fn view_wall(&self, monitor: &str, t: f32) -> Element<'_, Msg> {
        if self.cfg.wallpapers.is_empty()
            && self.cfg.general.background == config::General::default().background
        {
            return container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| design::wallpaper())
                .into();
        }
        let Some(s) = self.shown.get(monitor) else {
            let c = color(self.cfg.general.background, t);
            return container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| bg(c))
                .into();
        };
        let base = color(self.cfg.general.background, t);
        let cf = self.crossfade().as_secs_f32();
        let p = if cf <= 0.0 {
            1.0
        } else {
            (Instant::now().duration_since(s.since).as_secs_f32() / cf).clamp(0.0, 1.0)
        };
        let mut layers = vec![
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| bg(base))
                .into(),
        ];
        if let Some(prev) = &s.prev {
            layers.push(self.wall_element(prev, t));
            layers.push(self.wall_element(&s.current, t * p));
        } else {
            layers.push(self.wall_element(&s.current, t));
        }
        Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn wall_element(&self, w: &Wall, alpha: f32) -> Element<'_, Msg> {
        match w {
            Wall::Color(c) => {
                let c = color(*c, alpha);
                container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(move |_| bg(c))
                    .into()
            }
            // Vidéo : la trame en bandes, couvrant l'écran (ffmpeg l'a déjà
            // cadrée à ses proportions).
            Wall::Image(key) if self.video_walls.contains_key(key) => {
                self.video_walls[key].view(alpha)
            }
            Wall::Image(key) => match self.walls.get(key) {
                Some(h) => {
                    let fit = match key.3 {
                        Fit::Cover => iced::ContentFit::Cover,
                        Fit::Contain => iced::ContentFit::Contain,
                        Fit::Fill => iced::ContentFit::Fill,
                        Fit::Center => iced::ContentFit::None,
                    };
                    image(h.clone())
                        .content_fit(if key.4 { iced::ContentFit::Cover } else { fit })
                        .filter_method(image::FilterMethod::Linear)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .opacity(alpha)
                        .into()
                }
                None => Space::new().into(),
            },
        }
    }
}

impl App {}

/// Les trois modes du bureau, dans l'ordre du bouton Bureau de la barre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DesktopMode {
    /// Fond d'écran seul, fenêtres comme d'habitude.
    NoDesktop,
    /// Fenêtres en place, le lanceur (dock) accessible en bas.
    LauncherOnly,
    /// Bureau complet : icônes, widgets, dock ; fenêtres mises de côté.
    FullDesktop,
}

impl DesktopMode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            DesktopMode::NoDesktop => "no-desktop",
            DesktopMode::LauncherOnly => "launcher-only",
            DesktopMode::FullDesktop => "full-desktop",
        }
    }

    pub fn parse(s: &str) -> Option<DesktopMode> {
        Some(match s {
            "no-desktop" => DesktopMode::NoDesktop,
            "launcher-only" => DesktopMode::LauncherOnly,
            "full-desktop" => DesktopMode::FullDesktop,
            _ => return None,
        })
    }

    /// Mode suivant du bouton : no-desktop → launcher-only → full-desktop → no-desktop.
    pub(super) fn next(self) -> Self {
        match self {
            DesktopMode::NoDesktop => DesktopMode::LauncherOnly,
            DesktopMode::LauncherOnly => DesktopMode::FullDesktop,
            DesktopMode::FullDesktop => DesktopMode::NoDesktop,
        }
    }
}

/// Diagnostic : messages traités par type, relevé toutes les 5 s ; un trafic
/// anormal (> 1500 messages, soit 300/s) est signalé dans le journal.
static MSG_STATS: std::sync::Mutex<Option<(Instant, HashMap<&'static str, u32>)>> =
    std::sync::Mutex::new(None);

fn msg_name(m: &Msg) -> &'static str {
    match m {
        Msg::Control(_) => "Control",
        Msg::Hypr(hypr::Update::Monitors(_)) => "Hypr::Monitors",
        Msg::Hypr(hypr::Update::Clients(..)) => "Hypr::Clients",
        Msg::Hypr(hypr::Update::Workspaces(_)) => "Hypr::Workspaces",
        Msg::Hypr(hypr::Update::ActiveWindow(_)) => "Hypr::ActiveWindow",
        Msg::Hypr(hypr::Update::Reloaded) => "Hypr::Reloaded",
        Msg::Hypr(hypr::Update::Screencasts(_)) => "Hypr::Screencasts",
        Msg::Hypr(hypr::Update::TitleDrag(_)) => "Hypr::TitleDrag",
        Msg::Poll => "Poll",
        Msg::Frame => "Frame",
        Msg::Rotate => "Rotate",
        Msg::OsdTick => "OsdTick",
        Msg::SpaceMapEnd(..) => "SpaceMapEnd",
        Msg::ScreenIdle(_) => "ScreenIdle",
        Msg::ScreenTick => "ScreenTick",
        Msg::Toasts(..) => "Toasts",
        Msg::Problem(..) => "Problem",
        Msg::Search(..) => "Search",
        Msg::Desk(desktop::DMsg::IconContext(..)) => "IconContext",
        Msg::WidgetContext(..) => "WidgetContext",
        Msg::Desk(desktop::DMsg::Context(..)) => "DeskContext",
        Msg::IconMenu(..) => "IconMenu",
        Msg::EditMenu(..) => "EditMenu",
        Msg::DockMenu(..) => "DockMenu",
        Msg::GridMenu(..) => "GridMenu",
        Msg::Switcher(..) => "Switcher",
        Msg::ForceQuit(..) => "ForceQuit",
        Msg::QuickLook(..) => "QuickLook",
        Msg::EnterRepeat(..) => "EnterRepeat",
        Msg::CalendarMonth(..) => "CalendarMonth",
        Msg::MenuRefreshed(..) => "MenuRefreshed",
        Msg::GlobalMenu(..) => "GlobalMenu",
        Msg::GlobalMenuRead(..) => "GlobalMenuRead",
        Msg::FollowMouse(..) => "FollowMouse",
        Msg::Modifiers(..) => "Modifiers",
        Msg::WidgetValue(..) => "WidgetValue",
        Msg::Cursor(..) => "Cursor",
        Msg::Resized(..) => "Resized",
        Msg::IconResolved(..) => "IconResolved",
        Msg::TrayItems(_) => "TrayItems",
        Msg::VolumeValue(_) => "VolumeValue",
        Msg::AudioValue(_) => "AudioValue",
        Msg::WallLoaded(..) => "WallLoaded",
        Msg::Behind(..) => "Behind",
        Msg::DrawerFullscreen(..) => "DrawerFullscreen",
        Msg::DrawerFloats(..) => "DrawerFloats",
        Msg::Noop => "Noop",
        Msg::ConfigChanged | Msg::ConfigLoaded(_) => "Config",
        _ => "autre",
    }
}

impl App {
    fn count_msg(&self, m: &Msg) {
        let Ok(mut g) = MSG_STATS.lock() else { return };
        let (start, map) = g.get_or_insert_with(|| (Instant::now(), HashMap::new()));
        *map.entry(msg_name(m)).or_default() += 1;
        if start.elapsed() >= Duration::from_secs(5) {
            let total: u32 = map.values().sum();
            if total > 1500 {
                let mut v: Vec<_> = map.iter().map(|(k, n)| (*n, *k)).collect();
                v.sort_by(|a, b| b.cmp(a));
                tracing::warn!(
                    "{}",
                    crate::tr!(
                        "trafic élevé : {total} messages en 5 s — {top}",
                        total = total,
                        top = format!("{:?}", &v[..v.len().min(6)])
                    )
                );
            }
            *g = Some((Instant::now(), HashMap::new()));
        }
    }
}

/// Thème iced des contrôles (panneau Réglages) tiré des couleurs de la config.
fn make_theme(cfg: &Config) -> iced::Theme {
    let th = &cfg.general.theme;
    iced::Theme::custom(
        "hyprdesk",
        iced::theme::Palette {
            background: color(th.bg, 1.0),
            text: color(th.fg, 1.0),
            // Commandes : le slot `action` du pack (MLG-267), l'accent à
            // défaut ; états lisibles sur le fond du thème (MLG-266 : ok et
            // attention étaient fixes, pensés pour un fond sombre).
            primary: crate::ui::tone::get("action")
                .map_or(color(th.accent, 1.0), |c| color(c, 1.0)),
            success: crate::ui::tone::success(),
            warning: crate::ui::tone::warning(),
            danger: crate::ui::tone::danger(),
        },
    )
}

pub(super) fn bg(c: Color) -> container::Style {
    container::Style {
        background: Some(c.into()),
        ..Default::default()
    }
}

/// Vérifie la config sans lancer le démon (`hyprdesk check`).
pub fn check(path: &std::path::Path) -> Result<Config, String> {
    config::lua::load_file(path).map(|l| l.config)
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    /// En mouvement réduit, les fondus de survol et de fermeture restent courts
    /// (HIG FON-07).
    #[test]
    fn fondu_court_en_mouvement_reduit() {
        assert_eq!(App::motion_millis(150, false), 150);
        assert_eq!(App::motion_millis(150, true), 90);
        assert_eq!(App::motion_millis(400, false), 220);
        assert_eq!(App::motion_millis(50, true), 50, "déjà court : inchangé");
    }

    fn app() -> App {
        App::boot_with(PathBuf::from("/tmp/hyprdesk-ui-test/config.lua"), true).0
    }

    /// L'assistant du style n'écrit rien avant « Appliquer », et rend tout.
    #[test]
    fn assistant_du_style_applique_et_rend() {
        use crate::window_profile::Profile;
        use plugins::windows::assistant::{Changement, Etape, Msg as A};
        let mut a = app();
        a.panel = Some(panel::Panel::new(Id::unique()));
        let mut souris = crate::inputs::Inputs {
            kb_layout: "fr".into(),
            ..Default::default()
        };
        souris.natural_scroll = false;
        a.panel.as_mut().unwrap().input.cur = Some(souris.clone());
        let avant = a.settings.clone();
        let lues = |a: &App| a.panel.as_ref().unwrap().input.cur.clone().unwrap();
        for m in [
            A::Ouvrir,
            A::Modele(Profile::Macos),
            A::Changer(Changement::DoubleClic(false)),
            A::Aller(Etape::Resume),
        ] {
            let _ = a.style_assistant_update(m);
        }
        assert_eq!(a.settings, avant);
        assert_eq!(lues(&a), souris);
        let _ = a.style_assistant_update(A::Appliquer);
        assert_eq!(a.cfg.general.window_profile, Profile::Macos);
        assert!(!a.cfg.general.icon_double_click);
        assert!(lues(&a).natural_scroll);
        assert_eq!(lues(&a).kb_layout, "fr");
        let _ = a.style_assistant_update(A::Annuler);
        assert_eq!(a.settings, avant);
        assert_eq!(lues(&a), souris);
    }

    /// Un aperçu ou un test lancé depuis une session Hyprland n'y charge pas
    /// Hyprbars : le démon de la session ne le retirerait pas.
    #[test]
    fn un_apercu_ne_charge_pas_hyprbars() {
        let mut a = app();
        assert!(crate::window_profile::prefs(&a.cfg).bars);
        a.test_mode(DesktopMode::FullDesktop);
        let _ = a.sync_hyprbars();
        assert!(!a.hyprbars_on);
    }

    /// Démon démarré pendant le verrou, écrans éteints (MLG-440) : le nom
    /// du watcher est demandé au démarrage, et le relevé le suit encore
    /// alors que les modules attendent la fin du verrou.
    #[test]
    fn watcher_pris_au_demarrage_meme_verrouille() {
        let mut a = app();
        assert!(a.tray_suivi.demandé(), "demandé au démarrage, sans relevé");
        assert!(!a.tray_suivi.hôte(), "pas d'hôte sans barre");
        a.test_mode(DesktopMode::FullDesktop);
        a.monitors[0].dpms_off = true;
        a.tray_suivi = crate::tray::Suivi::default();
        let _ = a.poll_at(true);
        assert!(a.locked);
        assert!(
            a.tray_suivi.demandé(),
            "verrou simulé et écrans éteints : le relevé demande le watcher"
        );
    }

    /// Apparence des icônes : `auto` suit la variante du thème, les autres
    /// valeurs s'imposent, la teinte prend l'accent (HIG ICO-10).
    #[test]
    fn apparence_des_icones() {
        use icons::Appearance;
        let accent = crate::config::Rgba(10, 132, 255, 255);
        assert_eq!(Appearance::resolve("auto", true, accent), Appearance::Dark);
        assert_eq!(
            Appearance::resolve("auto", false, accent),
            Appearance::Default
        );
        assert_eq!(
            Appearance::resolve("default", true, accent),
            Appearance::Default
        );
        assert_eq!(Appearance::resolve("dark", false, accent), Appearance::Dark);
        assert_eq!(
            Appearance::resolve("tinted", true, accent),
            Appearance::Tinted(accent)
        );
        assert_eq!(Appearance::resolve("?", false, accent), Appearance::Default);
        let mut a = app();
        a.theme_variant = Some("dark".into());
        assert_eq!(a.icon_appearance(), Appearance::Dark);
        a.theme_variant = Some("light".into());
        assert_eq!(a.icon_appearance(), Appearance::Default);
    }

    /// Une icône d'application matricielle prend l'apparence : ses pixels,
    /// passés à la matrice, remplacent le chemin ; à l'apparence par défaut,
    /// elle se charge telle quelle (HIG ICO-10).
    #[test]
    fn icones_matricielles_a_l_apparence() {
        let mut a = app();
        let dir = std::env::temp_dir().join(format!("hyprdesk-apparence-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("b.png");
        ::image::RgbaImage::from_pixel(2, 2, ::image::Rgba([255, 255, 255, 255]))
            .save(&png)
            .unwrap();
        a.theme_variant = Some("dark".into());
        let IconImg::Raster(i) = a.app_handle_for(Some(&png)) else {
            panic!("matricielle")
        };
        match &a.rasters[i] {
            image::Handle::Rgba { pixels, .. } => assert_eq!(pixels[..4], [204, 204, 204, 255]),
            h => panic!("pixels attendus : {h:?}"),
        }
        assert!(a.app_rasters.contains(&i), "masque unique");
        a.theme_variant = Some("light".into());
        let IconImg::Raster(j) = a.app_handle_for(Some(&png)) else {
            panic!("matricielle")
        };
        assert!(
            matches!(a.rasters[j], image::Handle::Path(..)),
            "telle quelle"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Une variante changée relit les icônes d'application déjà chargées,
    /// une variante identique non (HIG ICO-10).
    #[test]
    fn variante_changee_relit_les_icones() {
        let mut a = app();
        a.theme_variant = Some("light".into());
        let _ = a.reload_icons();
        let before = a.icons_gen;
        let _ = a.refresh_icon_appearance();
        assert_eq!(a.icons_gen, before, "rien n'a changé");
        a.theme_variant = Some("dark".into());
        let _ = a.refresh_icon_appearance();
        assert_eq!(a.icons_gen, before + 1, "relues à la nouvelle variante");
        assert_eq!(a.icon_appearance_seen, icons::Appearance::Dark);
    }

    /// Icônes cherchées à la taille affichée et à l'échelle entière de
    /// l'écran (HIG ICO-01).
    #[test]
    fn taille_des_icones_a_l_echelle() {
        let mut a = app();
        Arc::make_mut(&mut a.cfg).general.launcher.size = 96;
        let magnify = crate::design_options::num(&a.cfg.general, "dock.magnify").max(1.0);
        assert_eq!(
            a.class_icon_px(),
            (96.0 * magnify as f32).ceil() as u16,
            "dock grossi"
        );
        Arc::make_mut(&mut a.cfg).general.launcher.size = 24;
        assert!(a.class_icon_px() >= 48, "48 au moins");
        assert_eq!(icon_scale_of([1.0, 1.6].into_iter()), 2);
        assert_eq!(icon_scale_of([1.0].into_iter()), 1);
        assert_eq!(icon_scale_of(std::iter::empty()), 1);
        assert_eq!(icon_scale_of([3.5, f64::NAN].into_iter()), 3);
        assert_eq!(icon_px(60.0, 2), 120);
        assert_eq!(icon_px(LAUNCHER_ICON_MAX, 1), 64);
        assert_eq!(icon_px(0.0, 0), 1);
    }

    /// Icônes d'application au masque unique (HIG ICO-04) : un SVG est
    /// découpé, une matricielle marquée ; la même image chargée hors
    /// application ne l'est pas ; une icône symbolique demandée comme icône
    /// d'application garde le glyphe de hyprdesk.
    #[test]
    fn icones_d_application_au_masque_unique() {
        let mut app = app();
        let dir = std::env::temp_dir().join(format!("hyprdesk-masque-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svg_path, png) = (dir.join("a.svg"), dir.join("a.png"));
        std::fs::write(
            &svg_path,
            r#"<svg viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#,
        )
        .unwrap();
        std::fs::write(&png, b"").unwrap();
        let before = app.vectors.len();
        assert!(matches!(
            app.app_handle_for(Some(&svg_path)),
            IconImg::Vector(_)
        ));
        assert_eq!(app.vectors.len(), before + 1);
        let IconImg::Raster(i) = app.app_handle_for(Some(&png)) else {
            panic!("matricielle")
        };
        assert!((app.raster_radius(i, 48.0) - 48.0 * icons::APP_ICON_MASK).abs() < 0.01);
        let IconImg::Raster(j) = app.handle_for(Some(&png)) else {
            panic!("matricielle")
        };
        assert_eq!(app.raster_radius(j, 48.0), 0.0, "hors application");
        let key = App::app_icon_key("system-file-manager-symbolic");
        let _ = app.want_icon(&key);
        assert!(app.named_icons.contains_key(&key), "glyphe aussitôt");
        assert!(app.icon_named(&key, 16.0, Color::WHITE).is_some());
        // HIG ICO-12 : la variante graissée d'un glyphe résolu ne crée aucune
        // entrée ; un nom non résolu reste absent, quelle que soit la graisse.
        let (n, v) = (app.named_icons.len(), app.vectors.len());
        let semibold = iced::font::Weight::Semibold;
        assert!(
            app.icon_named_weighted(&key, 16.0, Color::WHITE, semibold)
                .is_some()
        );
        assert_eq!((app.named_icons.len(), app.vectors.len()), (n, v));
        assert!(
            app.icon_named_weighted("go-up-symbolic", 16.0, Color::WHITE, semibold)
                .is_none()
        );
        assert_eq!(builtin_glyph(&key), Some("system-file-manager-symbolic"));
        assert_eq!(builtin_glyph("window-close"), None, "nom de thème");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Les commandes d'interface ont toutes leur glyphe au jeu de hyprdesk :
    /// aucune ne vient du thème d'icônes, en couleur.
    #[test]
    fn icones_interface_du_jeu() {
        for n in UI_ICONS {
            assert!(icons::get(n).is_some(), "{n}");
        }
    }

    fn monitor(name: &str, focused: bool) -> Monitor {
        Monitor {
            dpms_off: false,
            name: name.into(),
            width: 1440,
            height: 900,
            workspace: "1".into(),
            base: String::new(),
            focused,
            reserved: (0.0, 0.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
            scale: 1.0,
        }
    }

    #[test]
    fn fond_video_suspendu_quand_rien_ne_se_voit() {
        let mut app = app();
        app.monitors = vec![monitor("DP-1", true)];
        assert!(app.screen_visible("DP-1"));
        app.workspaces = vec![crate::hypr::Workspace {
            id: 1,
            name: "1".into(),
            monitor: "DP-1".into(),
            windows: 1,
            fullscreen: true,
            layout: String::new(),
            local: None,
        }];
        assert!(!app.screen_visible("DP-1"), "plein écran par-dessus");
        app.workspaces[0].fullscreen = false;
        app.monitors[0].dpms_off = true;
        assert!(!app.screen_visible("DP-1"), "écran éteint");
        app.monitors[0].dpms_off = false;
        app.locked = true;
        assert!(!app.screen_visible("DP-1"), "session verrouillée");
    }

    #[test]
    fn surfaces_touchees_par_les_messages_frequents() {
        let mut app = app();
        // Relevé identique : rien à redessiner ; changé : tout.
        app.volume = Some((0.5, false));
        assert!(matches!(
            app.damage_of(&Msg::VolumeValue(Some((0.5, false)))),
            Damage::None
        ));
        assert!(matches!(
            app.damage_of(&Msg::VolumeValue(Some((0.6, false)))),
            Damage::All
        ));
        // Horloge : le premier relevé dessine, le suivant dans la même
        // minute non.
        let _ = format_now("%H:%M");
        app.last_clock.clear();
        assert!(matches!(app.damage_of(&Msg::Poll), Damage::All));
        let again = app.damage_of(&Msg::Poll);
        assert!(
            matches!(again, Damage::None) || clock_signature() != app.last_clock,
            "deuxième relevé dans la même minute"
        );
        // Message ordinaire : tout, par prudence.
        assert!(matches!(app.damage_of(&Msg::OpenPanel), Damage::All));
        // Trame d'une vidéo que personne ne montre : aucune surface.
        let source: WallKey = (
            PathBuf::from("/tmp/fond.mp4"),
            0,
            0,
            Fit::Cover,
            false,
            None,
            None,
        );
        let frame = crate::video::Frame {
            tiles: crate::video::Tiles::new(1, 1, vec![0; 4]),
            backdrop: None,
        };
        assert!(matches!(
            app.damage_of(&Msg::VideoFrame(source, frame)),
            Damage::Only(ref ids) if ids.is_empty()
        ));
    }

    /// Une trame d'animation redessine la surface qui bouge, jusqu'à son
    /// arrivée comprise, et pas les autres (MLG-805).
    #[test]
    fn chaque_animation_redessine_sa_surface() {
        let trame = |app: &mut App| match app.damage_of(&Msg::Frame) {
            Damage::Only(ids) => ids.into_iter().collect::<HashSet<Id>>(),
            Damage::None => HashSet::new(),
            Damage::All => panic!("tout l'écran est redessiné"),
        };
        let court = |dur: u64| Fade {
            from: 0.0,
            to: 1.0,
            start: Instant::now(),
            dur: Duration::from_millis(dur),
        };
        let mut app = app();
        app.monitors = vec![monitor("A", true), monitor("B", false)];
        let [bureau_a, bureau_b, dock_a, dock_b] = [(); 4].map(|_| Id::unique());
        app.surfaces = HashMap::from([(bureau_a, "A".into()), (bureau_b, "B".into())]);
        for (id, m) in [(dock_a, "A"), (dock_b, "B")] {
            app.launcher_surfaces.insert(
                id,
                plugins::dock::LauncherSurface {
                    monitor: m.into(),
                    position: crate::config::LauncherPosition::Bottom,
                    thickness: 64,
                    over_fullscreen: false,
                },
            );
        }
        assert!(!app.animating());
        assert!(trame(&mut app).is_empty(), "rien ne bouge");

        // Survol d'une icône du bureau : ce bureau, et son arrivée quand le
        // fondu finit entre deux trames ; puis plus rien.
        app.hover_fades
            .insert(format!("desktop:{bureau_b:?}:3"), court(15));
        assert!(app.animating());
        assert_eq!(trame(&mut app), HashSet::from([bureau_b]));
        std::thread::sleep(Duration::from_millis(25));
        assert!(!app.animating());
        assert_eq!(trame(&mut app), HashSet::from([bureau_b]), "l'arrivée");
        assert!(trame(&mut app).is_empty(), "arrivé");
        app.hover_fades.clear();

        // Loupe du dock de B : lui, et celui de l'écran actif, dont le dessin
        // donne les trames.
        app.hover_fades.insert("dock-wave:B:0".into(), court(9_000));
        assert!(app.launcher_animating());
        assert_eq!(app.launcher_driver(), Some(dock_a));
        assert_eq!(trame(&mut app), HashSet::from([dock_a, dock_b]));
        app.hover_fades.clear();

        // Bureau qui apparaît : fonds et docks.
        app.fade = Some(court(9_000));
        assert_eq!(
            trame(&mut app),
            HashSet::from([bureau_a, bureau_b, dock_a, dock_b])
        );
        app.fade = None;

        // Fond d'écran qui change sur A.
        app.shown.insert(
            "A".into(),
            Shown {
                current: Wall::Color(app.cfg.general.background),
                prev: Some(Wall::Color(app.cfg.general.background)),
                since: Instant::now(),
            },
        );
        assert!(app.animating());
        assert_eq!(trame(&mut app), HashSet::from([bureau_a]));
        app.shown.clear();

        // Lancement en cours, bascule en attente sans rien qui la montre.
        let _ = app.launcher_launch_started("firefox".into());
        assert_eq!(trame(&mut app), HashSet::from([dock_a, dock_b]));
        app.launcher_runtime.launches.clear();
        app.control_since.insert("wifi".into(), Instant::now());
        assert!(app.animating());
        assert!(trame(&mut app).is_empty());
        app.control_since.clear();

        // Surfaces à elles : espaces, Exposé, tiroir des réglages.
        let win = Id::unique();
        app.overview = Some(overview::Overview::new(win, "A".into(), court(9_000)));
        assert_eq!(trame(&mut app), HashSet::from([win]));
        app.overview = None;
        app.expose = Some(expose::Expose::new(win, "A".into(), false, court(9_000)));
        assert_eq!(trame(&mut app), HashSet::from([win]));
        app.expose = None;
        let _ = app.update_inner(Msg::OpenPanel);
        let tiroir = app.panel.as_ref().expect("tiroir ouvert").surface;
        app.panel_fade = Some(court(9_000));
        assert_eq!(trame(&mut app), HashSet::from([tiroir]));

        // La trame qui solde une fermeture change l'état : tout est redessiné.
        let avant = app.frame_state();
        app.panel_fade = Some(Fade {
            from: 1.0,
            to: 0.0,
            ..court(0)
        });
        let _ = app.update_inner(Msg::Frame);
        assert!(app.panel.is_none() && avant != app.frame_state());
    }

    #[test]
    fn graphite_drag_shared_by_settings_and_bar_reorders_and_cancels() {
        let mut app = app();
        app.settings.bar = Some(crate::settings::BarSettings {
            style: config::BarStyle::Graphite,
            zones: [
                vec![],
                vec![crate::settings::BarEntry::new("launcher")],
                vec![
                    crate::settings::BarEntry::new("volume"),
                    crate::settings::BarEntry::new("clock"),
                ],
            ],
            ..Default::default()
        });
        let initial = app.settings.bar.clone();
        let _ = app.update_inner(Msg::BarDragStart(1, 0));
        assert!(app.bar_drag.is_none(), "launcher stays fixed");
        let _ = app.update_inner(Msg::BarDragStart(2, 0));
        let _ = app.update_inner(Msg::BarDragOver(2, 2));
        let _ = app.update_inner(Msg::BarDragLeave(2));
        let _ = app.update_inner(Msg::Released);
        assert!(app.bar_drag.is_none());
        assert_eq!(app.settings.bar, initial, "release outside cancels");
        let _ = app.update_inner(Msg::BarDragStart(2, 0));
        let _ = app.update_inner(Msg::BarDragOver(2, 2));
        let _ = app.update_inner(Msg::Key(
            Id::unique(),
            keyboard::Key::Named(keyboard::key::Named::Escape),
        ));
        assert!(app.bar_drag.is_none());
        assert_eq!(app.settings.bar, initial, "Escape cancels");
        let _ = app.update_inner(Msg::BarDragStart(2, 0));
        let _ = app.update_inner(Msg::BarDragOver(2, 2));
        let _ = app.update_inner(Msg::BarDragEnd);
        assert!(app.bar_drag.is_none());
        let b = app.settings.bar.as_ref().unwrap();
        assert_eq!(b.zones[2][0].type_id, "clock");
        assert_eq!(b.zones[2][1].type_id, "volume");
        assert_eq!(b.zones[1][0].type_id, "launcher");
    }

    #[test]
    fn controls_sources_follow_widget_visibility_and_disable() {
        fn load(source: &str) -> config::lua::Loaded {
            config::lua::load_chunks(
                &[(source.into(), "test.lua".into(), config::Origin::User)],
                std::path::Path::new("/tmp/hyprdesk-control-tests"),
            )
            .unwrap()
        }
        let mut app = app();
        let desk = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(desk, "A".into());
        app.cfg = Arc::new(load("hd.widget('controls',{id='center',screen='all'})").config);
        let _ = app.poll_widgets();
        assert!(
            app.pending_widgets.is_empty(),
            "hidden desktop must not poll controls"
        );
        app.raised.insert(desk);
        let _ = app.poll_widgets();
        assert!(app.pending_widgets.contains("bar:volume"));
        for kind in widgets::controls::SOURCES {
            assert!(
                app.pending_widgets
                    .contains(&format!("bar:controls:{kind}"))
            );
        }
        app.pending_widgets.clear();
        app.last_poll.clear();
        Arc::make_mut(&mut app.cfg)
            .general
            .disabled_plugins
            .insert("widgets".into());
        let _ = app.poll_widgets();
        assert!(
            app.pending_widgets.is_empty(),
            "disabled desktop widgets must stop polling"
        );
        app.cfg = Arc::new(load("hd.widget('controls',{id='center'}) hd.disable('center')").config);
        let _ = app.poll_widgets();
        assert!(
            app.pending_widgets.is_empty(),
            "disabled controls must stop all owned polling"
        );
        app.cfg = Arc::new(load("hd.bar({right={'controls'}})").config);
        app.bar_surfaces.insert(
            Id::unique(),
            bar::BarSurface {
                monitor: "A".into(),
                position: config::BarPosition::Top,
                height: 44,
                margin: 0,
                ..Default::default()
            },
        );
        let _ = app.poll_widgets();
        assert!(app.pending_widgets.contains("bar:volume"));
        app.pending_widgets.clear();
        app.last_poll.clear();
        Arc::make_mut(&mut app.cfg)
            .general
            .disabled_plugins
            .insert("bar".into());
        let _ = app.poll_widgets();
        assert!(
            app.pending_widgets.is_empty(),
            "disabled bar must stop its widgets and their dependencies"
        );
    }

    /// Modes imposés : arriver sur le workspace imposé change le mode, en
    /// repartir le rend ; un écran imposé en no-desktop n'a jamais de bureau.
    #[test]
    fn forced_modes_follow_the_focus() {
        let mut app = app();
        let mut cfg = (*app.cfg).clone();
        cfg.general
            .forced_modes
            .insert("ws:5".into(), "full-desktop".into());
        cfg.general
            .forced_modes
            .insert("B".into(), "no-desktop".into());
        app.cfg = std::sync::Arc::new(cfg);
        let on = |ws: &str| Monitor {
            dpms_off: false,
            workspace: ws.into(),
            ..monitor("A", true)
        };
        let _ = app.set_monitors(vec![on("1"), monitor("B", false)]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        let _ = app.set_monitors(vec![on("5"), monitor("B", false)]);
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
        assert!(app.shows_on("A") && !app.shows_on("B"));
        // Sur place, un changement à la main reste.
        app.fade = None;
        let _ = app.set_mode(DesktopMode::LauncherOnly);
        let _ = app.set_monitors(vec![on("5"), monitor("B", false)]);
        assert_eq!(app.mode(), DesktopMode::LauncherOnly);
        // En repartant : le mode d'avant (no-desktop).
        app.fade = None;
        let _ = app.set_monitors(vec![on("2"), monitor("B", false)]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
    }

    /// Workspace 5 imposé en plein bureau, deux écrans : seul l'écran qui
    /// l'affiche passe en plein bureau ; l'autre garde le mode de son
    /// workspace, même quand il a le focus.
    #[test]
    fn forced_workspace_only_on_its_screen() {
        let mut app = app();
        let mut cfg = (*app.cfg).clone();
        cfg.general
            .forced_modes
            .insert("ws:5".into(), "full-desktop".into());
        app.cfg = std::sync::Arc::new(cfg);
        let at = |name: &str, ws: &str, focused: bool| Monitor {
            dpms_off: false,
            workspace: ws.into(),
            ..monitor(name, focused)
        };
        let _ = app.set_monitors(vec![at("DP-1", "1", true), at("HDMI-A-2", "6", false)]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        let _ = app.set_monitors(vec![at("DP-1", "5", true), at("HDMI-A-2", "6", false)]);
        assert_eq!(app.monitor_mode("DP-1"), DesktopMode::FullDesktop);
        assert_eq!(app.monitor_mode("HDMI-A-2"), DesktopMode::NoDesktop);
        assert!(app.shows_on("DP-1") && !app.shows_on("HDMI-A-2"));
        // Focus sur l'autre écran : chacun garde le sien.
        let _ = app.set_monitors(vec![at("DP-1", "5", false), at("HDMI-A-2", "6", true)]);
        assert_eq!(
            app.mode(),
            DesktopMode::NoDesktop,
            "écran actif : workspace 6"
        );
        assert_eq!(app.monitor_mode("DP-1"), DesktopMode::FullDesktop);
        // Changement à la main : le workspace de l'écran actif seulement.
        app.fade = None;
        let _ = app.set_mode(DesktopMode::LauncherOnly);
        assert_eq!(app.monitor_mode("HDMI-A-2"), DesktopMode::LauncherOnly);
        assert_eq!(app.monitor_mode("DP-1"), DesktopMode::FullDesktop);
        // DP-1 quitte le 5 : le workspace 2 n'a jamais été réglé.
        let _ = app.set_monitors(vec![at("DP-1", "2", true), at("HDMI-A-2", "6", false)]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        assert_eq!(app.monitor_mode("HDMI-A-2"), DesktopMode::LauncherOnly);
    }

    /// Chaque workspace garde son mode : on le retrouve en y revenant.
    #[test]
    fn each_workspace_keeps_its_mode() {
        let mut app = app();
        let on = |ws: &str| Monitor {
            dpms_off: false,
            workspace: ws.into(),
            ..monitor("A", true)
        };
        app.surfaces.insert(Id::unique(), "A".into());
        let _ = app.set_monitors(vec![on("1")]);
        let _ = app.set_mode(DesktopMode::FullDesktop);
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
        let _ = app.set_monitors(vec![on("2")]);
        assert_eq!(
            app.mode(),
            DesktopMode::NoDesktop,
            "workspace 2 jamais réglé"
        );
        assert!(!app.visible);
        let _ = app.set_mode(DesktopMode::LauncherOnly);
        let _ = app.set_monitors(vec![on("1")]);
        assert_eq!(
            app.mode(),
            DesktopMode::FullDesktop,
            "le 1 retrouve le sien"
        );
        assert!(app.visible);
        let _ = app.set_monitors(vec![on("2")]);
        assert_eq!(app.mode(), DesktopMode::LauncherOnly, "le 2 aussi");
    }

    /// Profil Windows 11 ou macOS (MLG-631) : plein bureau d'office, la
    /// mosaïque à la demande — et retenue ; un mode imposé garde le dernier mot.
    #[test]
    fn profil_en_plein_bureau_d_office() {
        use crate::window_profile::Profile;
        let mut app = app();
        let on = |ws: &str| Monitor {
            dpms_off: false,
            workspace: ws.into(),
            ..monitor("A", true)
        };
        let set = |app: &mut App, p: Profile| {
            let mut cfg = (*app.cfg).clone();
            cfg.general.window_profile = p;
            cfg.general
                .forced_modes
                .insert("ws:9".into(), "no-desktop".into());
            let _ = app.install_config(std::sync::Arc::new(cfg));
        };
        app.surfaces.insert(Id::unique(), "A".into());
        let _ = app.set_monitors(vec![on("1")]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        set(&mut app, Profile::Windows);
        assert_eq!(app.applied_mode("A"), DesktopMode::FullDesktop, "aussitôt");
        // Super+D : mosaïque, retenue en revenant sur ce workspace.
        let _ = app.set_mode(DesktopMode::NoDesktop);
        assert_eq!(app.ws_modes.get("1"), Some(&DesktopMode::NoDesktop));
        let _ = app.set_monitors(vec![on("2")]);
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
        let _ = app.set_monitors(vec![on("1")]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        // Le mode du profil ne se retient pas : il suit le profil.
        let _ = app.set_mode(DesktopMode::FullDesktop);
        assert!(app.ws_modes.is_empty());
        let _ = app.set_monitors(vec![on("9")]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop, "imposé");
        let _ = app.set_monitors(vec![on("1")]);
        set(&mut app, Profile::Hyprland);
        assert_eq!(app.applied_mode("A"), DesktopMode::NoDesktop);
    }

    /// Scratchpad (workspace spécial) ouvert par-dessus : le sélecteur de mode
    /// règle le workspace normal de l'écran, sans attendre qu'il se referme.
    #[test]
    fn mode_selector_works_under_a_scratchpad() {
        let mut app = app();
        let magic = Monitor {
            dpms_off: false,
            workspace: "special:magic".into(),
            base: "1".into(),
            ..monitor("A", true)
        };
        app.surfaces.insert(Id::unique(), "A".into());
        let _ = app.set_monitors(vec![magic.clone()]);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        let _ = app.set_mode(DesktopMode::LauncherOnly);
        assert_eq!(app.mode(), DesktopMode::LauncherOnly);
        assert!(app.visible);
        app.fade = None;
        let _ = app.set_mode(DesktopMode::NoDesktop);
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        // Le scratchpad refermé : le workspace 1 a le mode réglé dessous.
        app.fade = None;
        let _ = app.set_mode(DesktopMode::FullDesktop);
        let _ = app.set_monitors(vec![monitor("A", true)]);
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
    }

    /// Plein bureau sous un scratchpad garni : la fenêtre du scratchpad garde
    /// le clavier et ses raccourcis (pas de submap) ; refermé sur un bureau
    /// vide, le bureau reprend la main.
    #[test]
    fn full_desktop_leaves_keyboard_to_a_scratchpad() {
        let mut app = app();
        let magic = Monitor {
            dpms_off: false,
            workspace: "special:magic".into(),
            base: "1".into(),
            ..monitor("A", true)
        };
        app.surfaces.insert(Id::unique(), "A".into());
        app.clients = vec![hypr::Client {
            address: "0x9".into(),
            class: "kitty".into(),
            title: String::new(),
            workspace: "special:magic".into(),
            monitor: "A".into(),
        }];
        let _ = app.set_monitors(vec![magic]);
        let _ = app.set_mode(DesktopMode::FullDesktop);
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
        assert!(app.windows_shown_on("A"));
        assert!(!app.in_submap, "raccourcis gardés pour le scratchpad");
        app.clients.clear();
        let _ = app.set_monitors(vec![monitor("A", true)]);
        assert!(!app.windows_shown_on("A"));
        assert!(app.in_submap, "bureau vide : raccourcis suspendus");
    }

    /// Plein bureau : Alt+Tab vers une fenêtre cachée quitte le bureau ;
    /// vers une fenêtre ouverte sur le bureau, le bureau reste.
    #[test]
    fn alt_tab_in_full_desktop() {
        let w = |a: &str, stashed: bool| crate::switcher::Win {
            address: a.into(),
            class: "kitty".into(),
            title: String::new(),
            workspace: if stashed {
                hypr::STASH.into()
            } else {
                "1".into()
            },
            focus: 0,
            stashed,
            minimized: false,
        };
        let open = |app: &mut App, wins: Vec<crate::switcher::Win>| {
            app.switcher = Some(switcher::Switcher {
                win: Id::unique(),
                wins,
                selected: 0,
                loading: false,
                back: false,
            });
        };
        let mut app = app();
        app.test_mode(DesktopMode::FullDesktop);
        app.session_windows.insert("0xd".into());
        open(&mut app, vec![w("0xd", false)]);
        let _ = app.switcher_commit();
        assert_eq!(app.mode(), DesktopMode::FullDesktop, "fenêtre du bureau");
        open(&mut app, vec![w("0x1", true)]);
        let _ = app.switcher_commit();
        // Aucun changement de mode demandé : le bureau reste affiché.
        assert_eq!(
            app.mode(),
            DesktopMode::FullDesktop,
            "fenêtre hors du bureau : le mode ne change pas"
        );
    }

    /// Une bascule passe d'un état à l'autre en fondu, et pulse tant que son
    /// action est en cours ; rien de tout cela sans transition (HIG SYS-06,
    /// SYS-07).
    #[test]
    fn bascule_en_fondu_et_pulsation_pendant_l_action() {
        assert!((pulse(0.0) - 1.0).abs() < 1e-6, "part de l'état plein");
        assert!((pulse(0.6) - 0.35).abs() < 1e-4, "creux à mi-période");
        let mut app = app();
        Arc::make_mut(&mut app.cfg).general.transition = Transition::Fade;
        Arc::make_mut(&mut app.cfg).widgets.push(config::WidgetDef {
            family: Default::default(),
            origin: config::Origin::User,
            sel: config::Selector::default(),
            id: "wifi".into(),
            type_id: "network".into(),
            kind: config::WidgetKind::Calendar,
            anchor: config::Anchor::Right,
            x: 0.0,
            y: 0.0,
            size: 0.0,
            interval: Duration::from_secs(60),
            card: false,
            in_bar: true,
            screen: Default::default(),
            if_missing: Default::default(),
        });
        let toggled = |on| {
            widgets::Value::Rich(config::Rendered {
                toggled: Some(on),
                ..Default::default()
            })
        };
        let generation = app.widget_generation;
        let _ = app.update_inner(Msg::WidgetValue(generation, "wifi".into(), toggled(false)));
        assert_eq!(
            app.toggle_progress("wifi", false),
            0.0,
            "premier état : pas de fondu"
        );
        let _ = app.update_inner(Msg::WidgetValue(generation, "wifi".into(), toggled(true)));
        let fade = app.hover_fades["toggle:wifi"];
        assert_eq!((fade.from, fade.to), (0.0, 1.0), "allumé en fondu");
        assert!(!fade.dur.is_zero());
        // Action en cours : pulsation, arrêtée par la réponse.
        app.control_since.insert("wifi".into(), Instant::now());
        assert!(app.pending_pulse("wifi").is_some());
        assert!(app.animating(), "la pulsation demande des images");
        Arc::make_mut(&mut app.cfg).general.transition = Transition::None;
        assert_eq!(
            app.pending_pulse("wifi"),
            None,
            "sans transition : le libellé reste"
        );
        let _ = app.update_inner(Msg::ControlToggled(
            generation.wrapping_add(1),
            "wifi".into(),
            Ok(()),
        ));
        assert!(
            !app.control_since.is_empty(),
            "réponse d'une ancienne configuration : ignorée"
        );
        let _ = app.update_inner(Msg::ControlToggled(generation, "wifi".into(), Ok(())));
        assert!(
            app.control_since.is_empty(),
            "la réponse arrête la pulsation"
        );
        // Valeur qui n'est plus une bascule : le fondu s'efface.
        let _ = app.update_inner(Msg::WidgetValue(
            generation,
            "wifi".into(),
            widgets::Value::Error("x".into()),
        ));
        assert!(!app.hover_fades.contains_key("toggle:wifi"));
        assert_eq!(app.toggle_progress("wifi", false), 0.0);
    }

    /// Réglages fermés, le fond d'un widget qui a un contenu lié s'ouvre
    /// d'un clic ; les autres restent inertes (HIG SYS-10).
    #[test]
    fn le_fond_d_un_widget_ouvre_son_contenu() {
        let mut app = app();
        let widget = |id: &str, kind| config::WidgetDef {
            family: Default::default(),
            origin: config::Origin::User,
            sel: config::Selector::default(),
            id: id.into(),
            type_id: id.into(),
            kind,
            anchor: config::Anchor::Right,
            x: 0.0,
            y: 0.0,
            size: 0.0,
            interval: Duration::from_secs(60),
            card: true,
            in_bar: false,
            screen: Default::default(),
            if_missing: Default::default(),
        };
        let calendar = widget("calendar", config::WidgetKind::Calendar);
        let controls = widget("controls", config::WidgetKind::Controls);
        assert!(app.widget_link(&calendar));
        assert!(!app.widget_link(&controls), "fait de commandes");
        let media = widget(
            "media",
            config::WidgetKind::Media {
                player: String::new(),
            },
        );
        app.values
            .insert("media".into(), widgets::Value::Media(None));
        assert!(!app.widget_link(&media), "aucun lecteur : rien à ouvrir");
        Arc::make_mut(&mut app.cfg).widgets.push(calendar);
        // La carte Calendrier s'ancre à l'horloge de la barre, s'il y en a une.
        {
            let cfg = Arc::make_mut(&mut app.cfg);
            cfg.widgets.retain(|w| w.type_id != "clock");
            if let Some(bar) = cfg.bar.as_mut() {
                for zone in bar.zones.iter_mut() {
                    zone.retain(|it| !matches!(it, config::BarItem::Widget(_)));
                }
            }
        }
        assert_eq!(
            app.bar_clock_key(),
            None,
            "pas d'horloge : centre de la barre"
        );
        if app.cfg.bar.is_some() {
            let cfg = Arc::make_mut(&mut app.cfg);
            let mut clock = widget("horloge", config::WidgetKind::Calendar);
            clock.type_id = "clock".into();
            cfg.widgets.push(clock);
            cfg.bar.as_mut().unwrap().zones[0].push(config::BarItem::Widget("horloge".into()));
            assert_eq!(app.bar_clock_key().as_deref(), Some("horloge"));
        }
        // Sans barre, le calendrier n'a nulle part où s'ouvrir.
        let _ = app.update_inner(Msg::WidgetOpen("calendar".into()));
        let _ = app.update_inner(Msg::WidgetOpen("inconnu".into()));
    }

    /// MLG-335 : une config relue garde les ancres des modules de barre ; un
    /// titre de menu resté en place ne republie pas la sienne, sa carte
    /// s'ouvrait au centre de l'écran.
    /// MLG-338 : le fond d'écran n'est peint sous une surface de verre que si
    /// aucune fenêtre de l'espace affiché n'y passe ; sinon il la cachait.
    #[test]
    fn fenetre_derriere_une_surface() {
        let mut app = app();
        let mut m = monitor("DP-1", true);
        m.x = 1000.0;
        app.monitors = vec![m];
        let geo = |ws: &str, rect| hypr::WindowGeo {
            address: "0x1".into(),
            class: "kitty".into(),
            title: String::new(),
            workspace: ws.into(),
            floating: false,
            rect,
            fullscreen: false,
        };
        let drawer = iced::Rectangle::new(iced::Point::new(900.0, 40.0), Size::new(500.0, 800.0));
        assert!(!app.window_behind("DP-1", drawer), "aucune fenêtre");
        // Fenêtre à gauche de l'écran (coordonnées globales : écran en x = 1000).
        app.window_geos = vec![geo("1", (1000, 40, 800, 800))];
        assert!(!app.window_behind("DP-1", drawer), "à côté, pas derrière");
        app.window_geos = vec![geo("1", (1000, 40, 1000, 800))];
        assert!(app.window_behind("DP-1", drawer), "elle passe derrière");
        // Sur un autre espace : invisible, donc pas derrière.
        app.window_geos = vec![geo("2", (1000, 40, 1440, 900))];
        assert!(!app.window_behind("DP-1", drawer));
        assert!(
            app.window_behind("HDMI-A-1", drawer),
            "écran inconnu : occupé"
        );
    }

    #[test]
    fn config_relue_garde_les_ancres_de_la_barre() {
        let mut app = app();
        let bar = Id::unique();
        let rect = iced::Rectangle::new(iced::Point::new(56.0, 0.0), Size::new(70.0, 36.0));
        app.bar_anchors.insert((bar, "menus:windows".into()), rect);
        let cfg = app.cfg.clone();
        let _ = app.update_inner(Msg::ConfigLoaded(Ok(cfg)));
        assert_eq!(
            app.bar_anchors.get(&(bar, "menus:windows".into())),
            Some(&rect)
        );
    }

    #[test]
    fn an_old_result_cannot_repopulate_the_new_configuration() {
        let mut app = app();
        app.widget_generation = 2;
        app.pending_widgets.insert("removed-widget".into());
        let _ = app.update_inner(Msg::WidgetValue(
            1,
            "removed-widget".into(),
            widgets::Value::Text("stale".into()),
        ));
        assert!(app.values.is_empty());
        assert!(app.pending_widgets.is_empty());
    }

    #[test]
    fn a_settings_reload_cannot_overwrite_a_newer_edit() {
        let mut app = app();
        app.settings.font = Some("Adwaita Sans".into());
        app.settings_revision
            .store(2, std::sync::atomic::Ordering::Release);
        let _ = app.update_inner(Msg::SettingsLoaded(1, DeskSettings::default()));
        assert_eq!(app.settings.font.as_deref(), Some("Adwaita Sans"));
    }

    #[test]
    fn desktop_cycles_through_three_modes() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        let cycle = |app: &mut App| {
            let _ = app.update_inner(Msg::Control(control::Command::Cycle));
            app.mode()
        };
        // no-desktop → launcher-only → full-desktop → no-desktop.
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        assert_eq!(cycle(&mut app), DesktopMode::LauncherOnly);
        assert!(app.raised.contains(&a), "le lanceur est affiché");
        assert!(!app.in_submap, "les raccourcis de Hyprland restent actifs");
        assert_eq!(cycle(&mut app), DesktopMode::FullDesktop);
        assert!(app.in_submap);
        assert_eq!(cycle(&mut app), DesktopMode::NoDesktop);
        assert!(!app.in_submap);
    }

    #[test]
    fn each_mode_key_goes_there_or_back_to_no_desktop() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        let key = |app: &mut App, c: control::Command| {
            let _ = app.update_inner(Msg::Control(c));
            app.mode()
        };
        use control::Command::{Hide, Toggle, ToggleLauncher};
        assert_eq!(key(&mut app, ToggleLauncher), DesktopMode::LauncherOnly);
        assert_eq!(key(&mut app, Toggle), DesktopMode::FullDesktop);
        assert_eq!(key(&mut app, ToggleLauncher), DesktopMode::LauncherOnly);
        assert_eq!(key(&mut app, ToggleLauncher), DesktopMode::NoDesktop);
        assert_eq!(key(&mut app, Toggle), DesktopMode::FullDesktop);
        assert_eq!(key(&mut app, Toggle), DesktopMode::NoDesktop);
        assert_eq!(key(&mut app, Hide), DesktopMode::NoDesktop);
    }

    #[test]
    fn settings_never_change_the_mode_and_always_close() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        app.sizes.insert(a, Size::new(1440.0, 900.0));
        Arc::make_mut(&mut app.cfg).general.transition = Transition::None;
        // no-desktop : les réglages s'ouvrent dans leur surface, sans bureau.
        let _ = app.update_inner(Msg::Control(control::Command::Settings("desktop".into())));
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        assert!(app.raised.is_empty(), "le bureau n'est pas affiché");
        let surface = app.panel.as_ref().map(|p| p.surface).unwrap();
        assert_ne!(surface, a, "le tiroir a sa propre surface");
        assert!(
            app.window_gaps[0].1[1] > 0,
            "les fenêtres laissent la place du tiroir"
        );
        // Changer de mode ne ferme pas les réglages.
        let _ = app.update_inner(Msg::Control(control::Command::Show));
        let _ = app.update_inner(Msg::Control(control::Command::Hide));
        assert!(app.panel.is_some());
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        // Repères d'« Identifier » posés depuis Écrans : retirés avec le tiroir.
        app.identify.push((Id::unique(), "1\nA\n".into()));
        // Fermeture : soldée au tick suivant, même si le fondu est déjà fini.
        let _ = app.update_inner(Msg::Panel(panel::PanelMsg::Close));
        let _ = app.update_inner(Msg::Frame);
        assert!(app.panel.is_none() && app.panel_fade.is_none());
        assert!(
            app.identify.is_empty(),
            "les repères partent avec les réglages"
        );
        assert!(app.window_gaps.is_empty());
        assert!(!app.animating(), "plus aucune animation en attente");
    }

    /// `hyprdesk settings bureau/raccourcis` : le paquet et son onglet ;
    /// l'onglet choisi est retenu, un onglet inconnu laisse le premier.
    #[test]
    fn settings_ouvre_un_onglet() {
        let mut app = app();
        let win = Id::unique();
        app.surfaces.insert(win, "DP-1".into());
        let _ = app.update_inner(Msg::Control(control::Command::Settings(
            "raccourcis/hyprdesk".into(),
        )));
        assert_eq!(app.subtab("keys"), "hyprdesk");
        assert_eq!(app.subtab("bar"), "general");
        let _ = app.update_inner(Msg::Panel(PanelMsg::SubTab("bar", "modules")));
        assert_eq!(app.subtab("bar"), "modules");
        let _ = app.update_inner(Msg::Control(control::Command::Settings(
            "barre/nimporte".into(),
        )));
        assert_eq!(app.subtab("bar"), "modules");
        assert_eq!(app.subtab("apps"), "");
    }

    #[test]
    fn the_app_launcher_hears_its_keys_with_the_desktop_hidden() {
        let mut app = app();
        app.monitors = vec![monitor("A", true)];
        assert_eq!(app.mode(), DesktopMode::NoDesktop);
        assert!(!app.listens_to_events(), "barre seule : rien à écouter");
        // SUPER + R bureau masqué : flèches, Entrée et Échap doivent arriver.
        let _ = app.update_inner(Msg::Control(control::Command::Search));
        assert!(app.search.is_some());
        assert!(app.listens_to_events());
        let _ = app.update_inner(Msg::Key(
            Id::unique(),
            keyboard::Key::Named(keyboard::key::Named::Escape),
        ));
        assert!(app.search.is_none());
        assert!(!app.listens_to_events());
    }

    #[test]
    fn the_launcher_never_changes_the_mode() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        app.sizes.insert(a, Size::new(1440.0, 900.0));
        // launcher-only : fenêtre choisie dans le dock, puis réglages.
        let _ = app.update_inner(Msg::Control(control::Command::LauncherOnly));
        let _ = app.update_inner(Msg::FocusWindow("0x1".into()));
        assert_eq!(app.mode(), DesktopMode::LauncherOnly);
        let _ = app.update_inner(Msg::OpenPanel);
        assert_eq!(app.mode(), DesktopMode::LauncherOnly);
        assert!(app.panel.is_some());
        let [_, right, _, _] = app.window_gaps[0].1;
        assert!(right > 0, "tiroir dégagé : {right}");
        assert_eq!(app.launcher_surfaces.len(), 1, "lanceur dans sa surface");
        // full-desktop : la fenêtre choisie revient seule, le mode reste.
        let _ = app.update_inner(Msg::Control(control::Command::Hide));
        let _ = app.update_inner(Msg::Control(control::Command::Show));
        let _ = app.update_inner(Msg::FocusWindow("0x2".into()));
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
        assert!(app.session_windows.contains("0x2"));
        assert!(
            app.desk_windows.contains("0x2"),
            "ramenée en plein bureau : flottante, rendue à la sortie"
        );
        assert!(!app.in_submap, "la fenêtre rendue garde ses raccourcis");
    }

    #[test]
    fn the_settings_button_toggles_the_drawer() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        app.sizes.insert(a, Size::new(1440.0, 900.0));
        let _ = app.update_inner(Msg::OpenPanel);
        assert!(app.panel_open(), "premier clic : ouvert");
        let _ = app.update_inner(Msg::OpenPanel);
        assert!(!app.panel_open(), "second clic : fermé");
        let _ = app.update_inner(Msg::OpenPanel);
        assert!(app.panel_open(), "troisième clic : rouvert");
        // `hyprdesk settings` ouvre toujours, sans refermer.
        let _ = app.update_inner(Msg::Control(control::Command::Settings("desktop".into())));
        assert!(app.panel_open());
        // Le raccourci (`toggle-settings`) referme, puis rouvre.
        let _ = app.update_inner(Msg::Control(control::Command::ToggleSettings));
        assert!(!app.panel_open(), "second appui du raccourci : fermé");
        let _ = app.update_inner(Msg::Control(control::Command::ToggleSettings));
        assert!(app.panel_open(), "troisième appui : rouvert");
    }

    /// HIG ENT-02 : le raccourci du volet ouvre les Réglages ou, déjà ouverts,
    /// les laisse ouverts et leur rend le clavier ; le mode ne change pas.
    #[test]
    fn the_settings_shortcut_opens_the_drawer_and_never_closes_it() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        app.sizes.insert(a, Size::new(1440.0, 900.0));
        let mode = app.mode();
        let focus = || Msg::Control(control::Command::Focus("settings".into()));
        let _ = app.update_inner(focus());
        assert!(app.panel_open(), "fermé : il s'ouvre");
        let surface = app.panel.as_ref().unwrap().surface;
        // Pressé deux fois : il tient le clavier, rien à refaire, il ne se referme pas.
        let _ = app.update_inner(focus());
        let p = app.panel.as_ref().unwrap();
        assert!(app.panel_open() && p.keyboard);
        assert_eq!(p.surface, surface);
        // Une fenêtre a repris le clavier : le raccourci le rend au volet,
        // qui renaît (une couche « à la demande » ne le prend qu'à son apparition).
        let _ = app.update_inner(Msg::KeyboardLeft(surface));
        assert!(!app.panel.as_ref().unwrap().keyboard);
        let _ = app.update_inner(focus());
        let p = app.panel.as_ref().unwrap();
        assert!(app.panel_open() && p.keyboard);
        assert_ne!(p.surface, surface);
        assert_eq!(app.mode(), mode);
    }

    #[test]
    fn windows_keep_clear_of_the_controls() {
        let mut app = app();
        let a = Id::unique();
        app.monitors = vec![monitor("A", true)];
        app.surfaces.insert(a, "A".into());
        app.sizes.insert(a, Size::new(1440.0, 900.0));
        {
            let cfg = Arc::make_mut(&mut app.cfg);
            cfg.widgets.push(config::WidgetDef {
                family: Default::default(),
                origin: config::Origin::User,
                sel: config::Selector::default(),
                id: "calendar".into(),
                type_id: "calendar".into(),
                kind: config::WidgetKind::Calendar,
                anchor: config::Anchor::Right,
                x: 0.0,
                y: 0.0,
                size: 0.0,
                interval: Duration::from_secs(60),
                card: true,
                in_bar: false,
                screen: Default::default(),
                if_missing: Default::default(),
            });
        }
        let _ = app.update_inner(Msg::Control(control::Command::LauncherOnly));
        // Le lanceur a sa surface (zone réservée) : aucune règle de marge.
        assert!(app.window_gaps.is_empty());
        assert_eq!(app.launcher_surfaces.len(), 1);
        assert_eq!(app.launcher_surfaces.values().next().unwrap().monitor, "A");
        // Bureau vide, puis masqué : plus aucune marge.
        let _ = app.update_inner(Msg::Control(control::Command::Show));
        assert_eq!(
            app.launcher_surfaces.len(),
            1,
            "full-desktop : lanceur aussi"
        );
        let _ = app.update_inner(Msg::Control(control::Command::Hide));
        assert!(
            app.launcher_surfaces.is_empty(),
            "no-desktop : pas de lanceur"
        );
    }

    #[test]
    fn the_bar_adapts_to_narrow_and_vertical_screens() {
        let mut app = app();
        let tall = Monitor {
            dpms_off: false,
            width: 1440,
            height: 2560,
            ..monitor("V", false)
        };
        let wide = Monitor {
            dpms_off: false,
            width: 2560,
            height: 1440,
            ..monitor("H", true)
        };
        app.monitors = vec![tall, wide];
        Arc::make_mut(&mut app.cfg).bar = Some(config::BarDef {
            shape: Default::default(),
            global_menu: crate::config::GlobalMenu::Off,
            monitors: None,
            position: config::BarPosition::Top,
            height: 40,
            margin: 0,
            zones: Default::default(),
            portrait: None,
            compact: config::BarCompact::Auto,
            style: config::BarStyle::Continuite,
            colors: Default::default(),
            convex: Default::default(),
        });
        assert!(app.bar_vertical("V") && !app.bar_vertical("H"));
        assert!(app.bar_compact("V") && !app.bar_compact("H"));
        Arc::make_mut(&mut app.cfg).bar.as_mut().unwrap().compact = config::BarCompact::Never;
        assert!(!app.bar_compact("V"));
        Arc::make_mut(&mut app.cfg).bar.as_mut().unwrap().compact = config::BarCompact::Always;
        assert!(app.bar_compact("H"));
    }

    #[test]
    fn primary_desktop_ignores_focus() {
        let mut app = app();
        let (a, b) = (Id::unique(), Id::unique());
        let at = |name: &str, focused: bool, x: f32| Monitor {
            dpms_off: false,
            x,
            ..monitor(name, focused)
        };
        app.surfaces.insert(a, "A".into());
        app.surfaces.insert(b, "B".into());
        app.ws_modes.insert("1".into(), DesktopMode::FullDesktop);
        {
            let g = &mut Arc::make_mut(&mut app.cfg).general;
            g.show_on = ShowOn::Primary;
            g.primary = Some("B".into());
        }
        let _ = app.set_monitors(vec![at("A", true, 0.0), at("B", false, 1440.0)]);
        assert_eq!(app.raised, HashSet::from([b]));
        // Le focus change d'écran : le bureau reste sur le principal.
        let _ = app.set_monitors(vec![at("A", false, 0.0), at("B", true, 1440.0)]);
        let _ = app.set_monitors(vec![at("A", true, 0.0), at("B", false, 1440.0)]);
        assert_eq!(app.raised, HashSet::from([b]));
        // Principal débranché : repli sur l'écran en 0×0.
        let _ = app.set_monitors(vec![at("A", true, 0.0)]);
        assert_eq!(app.primary_monitor().as_deref(), Some("A"));
        assert!(app.raised.contains(&a));
    }

    #[test]
    fn focused_desktop_follows_monitor_focus() {
        let mut app = app();
        let (a, b) = (Id::unique(), Id::unique());
        app.monitors = vec![monitor("A", true), monitor("B", false)];
        app.surfaces.insert(a, "A".into());
        app.surfaces.insert(b, "B".into());
        Arc::make_mut(&mut app.cfg).general.show_on = ShowOn::Focused;
        app.test_mode(DesktopMode::FullDesktop);
        let _ = app.set_monitors(vec![monitor("A", false), monitor("B", true)]);
        assert_eq!(app.raised, HashSet::from([b]));
    }

    /// Bureau masqué : ses fenêtres redeviennent ordinaires (configuration
    /// d'origine, MLG-55) ; celles qu'une version d'avant a rangées dans DESK
    /// reviennent au prochain affichage.
    #[test]
    fn desk_windows_follow_the_desktop() {
        let mut app = app();
        app.test_mode(DesktopMode::FullDesktop);
        app.session_windows.insert("0x1".into());
        app.desk_windows.insert("0x1".into());
        let _ = app.hide();
        assert!(app.desk_windows.is_empty() && app.session_windows.is_empty());
        // Restées dans DESK : elles reviennent au prochain affichage, du bureau à nouveau.
        app.clients = vec![hypr::Client {
            address: "0x1".into(),
            class: "kitty".into(),
            title: String::new(),
            workspace: hypr::DESK.into(),
            monitor: "A".into(),
        }];
        app.fade = None;
        let _ = app.show();
        assert!(app.desk_windows.contains("0x1") && app.session_windows.contains("0x1"));
    }

    /// Mode lanceur : les fenêtres du bureau redeviennent ordinaires ; une
    /// fenêtre restée dans DESK (version d'avant MLG-55) ne revient qu'avec
    /// le plein bureau.
    #[test]
    fn desk_windows_only_in_full_desktop() {
        let mut app = app();
        app.test_mode(DesktopMode::FullDesktop);
        app.session_windows.insert("0x1".into());
        app.desk_windows.insert("0x1".into());
        let _ = app.show_with_windows();
        assert_eq!(app.mode(), DesktopMode::LauncherOnly);
        assert!(app.desk_windows.is_empty() && !app.session_windows.contains("0x1"));
        app.clients = vec![hypr::Client {
            address: "0x1".into(),
            class: "kitty".into(),
            title: String::new(),
            workspace: hypr::DESK.into(),
            monitor: "A".into(),
        }];
        // Depuis le bureau masqué, le mode lanceur ne les ramène pas.
        let _ = app.hide();
        app.fade = None;
        let _ = app.show_with_windows();
        assert!(app.desk_windows.is_empty());
        // Le plein bureau, si.
        let _ = app.show();
        assert_eq!(app.mode(), DesktopMode::FullDesktop);
        assert!(app.desk_windows.contains("0x1"));
    }

    #[test]
    fn closing_the_last_launched_window_restores_shortcut_suspension() {
        let mut app = app();
        app.test_mode(DesktopMode::FullDesktop);
        app.session_windows.insert("0x1".into());
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Clients(Vec::new(), Vec::new())));
        assert!(app.session_windows.is_empty());
        assert!(app.in_submap);
    }

    /// HIG ENT-01 : `hyprdesk keyboard-access` bascule l'accès clavier
    /// complet, l'enregistre dans les réglages et l'annonce à l'écran, sans
    /// jauge ; une seconde fois, il revient.
    #[test]
    fn bascule_de_l_acces_clavier() {
        let mut app = app();
        assert!(app.cfg.general.keyboard_access);
        let _ = app.update_inner(Msg::Control(control::Command::KeyboardAccess));
        assert!(!app.cfg.general.keyboard_access);
        assert_eq!(app.settings.keyboard_access, Some(false));
        let note = app.osd.as_ref().and_then(|o| o.note.clone());
        assert_eq!(
            note.map(|n| n.1),
            Some(crate::i18n::tr("Accès clavier complet : désactivé").to_string())
        );
        let _ = app.update_inner(Msg::Control(control::Command::KeyboardAccess));
        assert!(app.cfg.general.keyboard_access);
        assert_eq!(app.settings.keyboard_access, Some(true));
        assert!(app.osd.as_ref().is_some_and(|o| o.note.is_some()));
    }

    /// MLG-437 : un son ou une vidéo a son lecteur (sa demande dans les
    /// abonnements), qui finit l'indicateur à sa première image ; passer à
    /// un autre fichier ou fermer retire la demande (le lecteur est tué) ;
    /// ce que dit un lecteur périmé est ignoré ; la trame suit la fenêtre.
    #[test]
    fn coup_d_oeil_lecture() {
        use quicklook::{LecteurÉv, QlMsg};
        let mut app = app();
        let paths = vec![
            "/f.mp4".to_string(),
            "/s.mp3".to_string(),
            "/a.txt".to_string(),
        ];
        let _ = app.update_inner(Msg::Control(control::Command::QuickLook(paths)));
        let win = app.quicklook.as_ref().map(|q| q.win).unwrap();
        let rendu = |app: &App| app.quicklook.as_ref().unwrap().rendus.en_cours;
        let n = rendu(&app).map(|r| r.numéro).unwrap();
        let d = app
            .quicklook
            .as_ref()
            .and_then(|q| q.demande_lecteur())
            .expect("lecteur demandé");
        assert_eq!(d.chemin, std::path::PathBuf::from("/f.mp4"));
        assert_eq!(d.numéro, n);
        assert_eq!(Some(d.boîte), app.quicklook_boîte());
        assert_eq!((d.volume, d.muet), (100.0, false));
        // Il retient la veille d'après le réglage `idle_video` (défaut : on)
        // et la politique du poste.
        assert!(app.cfg.general.idle.video);
        assert_eq!(
            d.veille,
            crate::idle_video::coup_d_oeil_retient(&app.cfg.general.idle, crate::policy::get())
        );
        // Le lecteur tourne : ses commandes passent ; la fenêtre grandit, la
        // boîte suit.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let ev = |n, e| Msg::QuickLook(QlMsg::Lecteur(n, e));
        let _ = app.update_inner(ev(n, LecteurÉv::Commandes(tx)));
        let _ = app.update_inner(Msg::Resized(win, iced::Size::new(1200.0, 900.0)));
        let boîte = quicklook::boîte_de((1200.0, 900.0), 1.0);
        assert_eq!(
            rx.try_recv().ok(),
            Some(crate::media_player::Commande::Boîte(boîte.0, boîte.1))
        );
        // Sa première image finit l'ouverture et se montre ; elle ne redessine
        // que la fenêtre du Coup d'œil.
        assert!(rendu(&app).is_some());
        let trame = crate::video::Tiles::from_rgba(16, 2, vec![255; 16 * 2 * 4]);
        let m = ev(n, LecteurÉv::Trame(trame.clone()));
        assert!(matches!(app.damage_of(&m), Damage::Only(ids) if ids == vec![win]));
        let _ = app.update_inner(m);
        assert!(rendu(&app).is_none());
        assert!(app.quicklook.as_ref().and_then(|q| q.vidéo()).is_some());
        // La fiche lue ensuite est gardée (même rendu).
        let c = quicklook::load(std::path::Path::new("/f.mp4"), None, true);
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Loaded(n, Box::new(c))));
        assert!(app.quicklook.as_ref().unwrap().content.is_some());
        // Fichier suivant : un autre lecteur, l'ancien périmé ; réglage
        // `idle_video` coupé entre-temps : il ne retient plus la veille.
        Arc::make_mut(&mut app.cfg).general.idle.video = false;
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::ArrowRight),
        ));
        let d2 = app
            .quicklook
            .as_ref()
            .and_then(|q| q.demande_lecteur())
            .expect("lecteur du son");
        assert_eq!(d2.chemin, std::path::PathBuf::from("/s.mp3"));
        assert_ne!(d2.numéro, n);
        assert!(!d2.veille);
        let _ = app.update_inner(ev(n, LecteurÉv::Trame(trame)));
        assert!(app.quicklook.as_ref().and_then(|q| q.vidéo()).is_none());
        // libmpv absente : dite sous l'aperçu, l'ouverture finie.
        let _ = app.update_inner(ev(
            d2.numéro,
            LecteurÉv::État(crate::media_player::État {
                sans_libmpv: true,
                ..Default::default()
            }),
        ));
        assert!(rendu(&app).is_none());
        assert!(
            app.quicklook
                .as_ref()
                .and_then(|q| q.lecture_note())
                .unwrap()
                .contains("libmpv")
        );
        let _ = app.update_inner(ev(d2.numéro, LecteurÉv::Arrêté(None)));
        assert!(
            app.quicklook
                .as_ref()
                .and_then(|q| q.demande_lecteur())
                .is_none(),
            "lecteur arrêté : plus d'abonnement"
        );
        // Un texte : aucun lecteur ; fermer non plus.
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::ArrowRight),
        ));
        assert!(
            app.quicklook
                .as_ref()
                .and_then(|q| q.demande_lecteur())
                .is_none()
        );
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::ArrowLeft),
        ));
        assert!(
            app.quicklook
                .as_ref()
                .and_then(|q| q.demande_lecteur())
                .is_some()
        );
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Close));
        assert!(
            app.quicklook
                .as_ref()
                .and_then(|q| q.demande_lecteur())
                .is_none()
        );
    }

    /// MLG-437 : les commandes d'un son ou d'une vidéo — K et le clic sur
    /// l'image basculent lecture et pause, la barre de position ne cherche
    /// qu'au relâcher, le volume et M (muet) passent au lecteur et restent
    /// pour le fichier suivant ; rien avant que le lecteur soit prêt ;
    /// Espace ferme toujours.
    #[test]
    fn coup_d_oeil_commandes() {
        use crate::media_player::{Commande, État};
        use quicklook::{LecteurÉv, QlMsg};
        let mut app = app();
        let paths = vec!["/f.mp4".to_string(), "/g.mkv".to_string()];
        let _ = app.update_inner(Msg::Control(control::Command::QuickLook(paths)));
        let win = app.quicklook.as_ref().map(|q| q.win).unwrap();
        let n = app
            .quicklook
            .as_ref()
            .and_then(|q| q.demande_lecteur())
            .unwrap()
            .numéro;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let ev = |n, e| Msg::QuickLook(QlMsg::Lecteur(n, e));
        let _ = app.update_inner(ev(n, LecteurÉv::Commandes(tx)));
        let reçues = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Commande>| {
            std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>()
        };
        let k = || Msg::Key(win, keyboard::Key::Character("k".into()));
        let m = || Msg::Key(win, keyboard::Key::Character("m".into()));
        // Pas encore prêt : ni commandes ni barre.
        let _ = app.update_inner(k());
        assert!(reçues(&mut rx).is_empty());
        assert!(app.quicklook.as_ref().and_then(|q| q.jouable()).is_none());
        let prêt = État {
            prêt: true,
            durée: Some(12.0),
            position: 1.5,
            image: Some((640, 360)),
            volume: 100.0,
            ..Default::default()
        };
        let _ = app.update_inner(ev(n, LecteurÉv::État(prêt.clone())));
        assert!(app.quicklook.as_ref().and_then(|q| q.jouable()).is_some());
        // K, puis le clic sur l'image.
        let _ = app.update_inner(k());
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Bascule));
        assert_eq!(reçues(&mut rx), [Commande::Bascule, Commande::Bascule]);
        // La barre glissée ne cherche qu'au relâcher, et y reste.
        let glisse = Msg::QuickLook(QlMsg::Glisse(7.25));
        assert!(matches!(app.damage_of(&glisse), Damage::Only(ids) if ids == vec![win]));
        let _ = app.update_inner(glisse);
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Glisse(5.0)));
        assert!(reçues(&mut rx).is_empty());
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Aller));
        assert_eq!(reçues(&mut rx), [Commande::Position(5.0)]);
        let l = app.quicklook.as_ref().and_then(|q| q.jouable()).unwrap();
        assert_eq!(
            (l.glisse, l.état.as_ref().map(|é| é.position)),
            (None, Some(5.0))
        );
        // Volume, M ; bouger le volume rend le son.
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Volume(30.0)));
        let _ = app.update_inner(m());
        assert_eq!(
            reçues(&mut rx),
            [Commande::Volume(30.0), Commande::Muet(true)]
        );
        let _ = app.update_inner(Msg::QuickLook(QlMsg::Volume(40.0)));
        assert_eq!(
            reçues(&mut rx),
            [Commande::Volume(40.0), Commande::Muet(false)]
        );
        let _ = app.update_inner(m());
        assert_eq!(reçues(&mut rx), [Commande::Muet(true)]);
        // Ctrl + K n'est pas K.
        app.mods = keyboard::Modifiers::CTRL;
        let _ = app.update_inner(k());
        app.mods = keyboard::Modifiers::empty();
        assert!(reçues(&mut rx).is_empty());
        // Le fichier suivant part au volume et au muet choisis.
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::ArrowRight),
        ));
        let d = app
            .quicklook
            .as_ref()
            .and_then(|q| q.demande_lecteur())
            .unwrap();
        assert_eq!((d.volume, d.muet), (40.0, true));
        assert!(
            app.quicklook.as_ref().and_then(|q| q.jouable()).is_none(),
            "pas encore prêt"
        );
        // Un lecteur en erreur n'a pas de commandes.
        let _ = app.update_inner(ev(
            d.numéro,
            LecteurÉv::État(État {
                erreur: Some("illisible".into()),
                ..prêt
            }),
        ));
        assert!(app.quicklook.as_ref().and_then(|q| q.jouable()).is_none());
        // Espace ferme toujours.
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::Space),
        ));
        assert!(app.quicklook.is_none());
    }

    /// MLG-362 : `hyprdesk quicklook` ouvre la carte sur le premier chemin ;
    /// les flèches passent au voisin (bornées aux extrémités), un aperçu
    /// arrivé pour un autre chemin est jeté, Espace referme.
    #[test]
    fn coup_d_oeil() {
        let mut app = app();
        let paths = vec!["/a.txt".to_string(), "/b.txt".to_string()];
        let _ = app.update_inner(Msg::Control(control::Command::QuickLook(paths)));
        let win = app.quicklook.as_ref().map(|q| q.win).unwrap();
        assert!(app.listens_to_events());
        let key = |n| keyboard::Key::Named(n);
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::ArrowLeft)));
        assert_eq!(app.quicklook.as_ref().unwrap().index, 0);
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::ArrowRight)));
        assert_eq!(app.quicklook.as_ref().unwrap().index, 1);
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::ArrowDown)));
        assert_eq!(app.quicklook.as_ref().unwrap().index, 1);
        // Une vraie fenêtre hors du lanceur (MLG-435), un rendu en cours.
        assert!(app.quicklook.as_ref().unwrap().fenetre);
        assert_eq!(app.quicklook_title(win), Some(quicklook::window_title()));
        let rendu = |app: &App| app.quicklook.as_ref().unwrap().rendus.en_cours;
        let n = rendu(&app).map(|r| r.numéro).unwrap();
        assert!(app.quicklook.as_ref().is_some_and(|q| q.animating()));
        // L'aperçu du premier chemin arrive trop tard : jeté (rendu périmé),
        // le rendu du second reste attendu.
        let late = quicklook::load(std::path::Path::new("/a.txt"), None, true);
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Loaded(
            n - 1,
            Box::new(late),
        )));
        assert!(app.quicklook.as_ref().unwrap().content.is_none());
        assert!(rendu(&app).is_some());
        let now = quicklook::load(std::path::Path::new("/b.txt"), None, true);
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Loaded(n, Box::new(now))));
        assert!(app.quicklook.as_ref().unwrap().content.is_some());
        assert!(rendu(&app).is_none());
        assert!(!app.quicklook.as_ref().is_some_and(|q| q.animating()));
        // « Ouvrir avec… » : Échap ne referme que le menu ; sans application
        // connue pour le type, une ligne grisée, que Entrée ne lance pas.
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::OpenWithMenu));
        assert_eq!(app.quicklook.as_ref().unwrap().open_with, Some(None));
        assert!(!app.quicklook_open_with_lines().is_empty());
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::ArrowDown)));
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Enter)));
        assert!(app.quicklook.is_some());
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Escape)));
        assert!(
            app.quicklook
                .as_ref()
                .is_some_and(|q| q.open_with.is_none())
        );
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Space)));
        assert!(app.quicklook.is_none());
        // La même commande rouvre, puis referme ; d'autres chemins remplacent.
        let cmd = |p: &[&str]| {
            Msg::Control(control::Command::QuickLook(
                p.iter().map(|s| s.to_string()).collect(),
            ))
        };
        let _ = app.update_inner(cmd(&["/a.txt", "/b.txt"]));
        assert!(app.quicklook.is_some());
        let _ = app.update_inner(cmd(&["/c.txt"]));
        assert_eq!(
            app.quicklook.as_ref().map(|q| q.paths.clone()),
            Some(vec![PathBuf::from("/c.txt")])
        );
        let _ = app.update_inner(cmd(&["/c.txt"]));
        assert!(app.quicklook.is_none());
    }

    /// MLG-417 : le Coup d'œil d'un dossier montre son occupation gardée
    /// sans la recalculer ; « Rafraîchir » la recalcule (un calcul à la fois,
    /// l'ancien chiffre montré en attendant, un résultat périmé ignoré) ;
    /// gardée mais périmée (racine modifiée), elle se recalcule d'elle-même ;
    /// passer à un autre fichier abandonne le calcul.
    #[test]
    fn coup_d_oeil_occupation() {
        use std::sync::Arc;
        let d = std::env::temp_dir().join(format!("hyprdesk-ql-occ-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("photos")).unwrap();
        std::fs::write(d.join("photos/a.png"), vec![0u8; 4000]).unwrap();
        std::fs::write(d.join("notes.md"), "abc").unwrap();
        let autre = d.join("notes.md");
        let (st, _) = crate::dirstats::get(
            &dirstats::dossier_cache(),
            &d,
            true,
            &Default::default(),
            &|| true,
        )
        .unwrap();
        let mut app = app();
        let _ = app.update_inner(Msg::Control(control::Command::QuickLook(vec![
            d.display().to_string(),
            autre.display().to_string(),
        ])));
        let win = app.quicklook.as_ref().map(|q| q.win).unwrap();
        let rendu = |app: &App| {
            app.quicklook
                .as_ref()
                .and_then(|q| q.rendus.en_cours)
                .map(|r| r.numéro)
                .unwrap()
        };
        let occ = |app: &App| app.quicklook.as_ref().unwrap().occupation.clone();
        let calcul = |app: &App| occ(app).and_then(|o| o.calcul.en_cours).map(|r| r.numéro);
        // Le cache est lu avec l'aperçu, montré tel quel, sans parcours.
        let c = quicklook::load(&d, None, true);
        assert!(c.gardé.as_ref().is_some_and(|g| g.périmé.is_none()));
        let n = rendu(&app);
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Loaded(n, Box::new(c))));
        let o = occ(&app).expect("occupation du dossier");
        assert_eq!(o.stats.as_deref(), Some(&st));
        assert_eq!(calcul(&app), None);
        assert!(!app.quicklook.as_ref().is_some_and(|q| q.animating()));
        // Rafraîchir : un calcul, un seul ; l'ancien chiffre reste montré.
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Rafraîchir));
        let m = calcul(&app).expect("calcul lancé");
        assert!(app.quicklook.as_ref().is_some_and(|q| q.animating()));
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Rafraîchir));
        assert_eq!(calcul(&app), Some(m));
        assert!(occ(&app).unwrap().stats.is_some());
        // L'arbre d'accessibilité dit l'occupation en lignes ; son
        // « Rafraîchir » n'agit pas pendant un calcul.
        let nœuds = app.a11y_surfaces();
        let ql = nœuds.iter().find(|n| n.key == "quicklook").unwrap();
        let dump = format!("{ql:?}");
        assert!(dump.contains("Images : 3,9 Ko, 1 fichier"), "{dump}");
        // Un résultat d'un autre numéro est ignoré ; le bon remplace.
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Occupation(m + 5, None)));
        assert_eq!(calcul(&app), Some(m));
        let mut neuf = st.clone();
        neuf.files = 99;
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Occupation(
            m,
            Some(Arc::new(neuf)),
        )));
        let o = occ(&app).unwrap();
        assert_eq!((o.stats.unwrap().files, o.calcul.en_cours), (99, None));
        // Un autre fichier : l'occupation tombe, son résultat tardif aussi.
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::ArrowRight),
        ));
        assert!(occ(&app).is_none());
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Occupation(m, None)));
        assert!(occ(&app).is_none());
        // Retour au dossier, modifié depuis : le cache est périmé, un calcul
        // part de lui-même, le chiffre gardé montré en attendant.
        let t = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::open(&d).unwrap().set_modified(t).unwrap();
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::ArrowLeft),
        ));
        let n = rendu(&app);
        let c = quicklook::load(&d, None, true);
        let _ = app.update_inner(Msg::QuickLook(quicklook::QlMsg::Loaded(n, Box::new(c))));
        assert!(calcul(&app).is_some());
        assert!(occ(&app).unwrap().stats.is_some());
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::Space),
        ));
        assert!(app.quicklook.is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// HIG ENT-10 : la boîte « Forcer à quitter » choisit l'application active,
    /// referme le commutateur, se confirme en deux temps (Échap recule d'abord
    /// sur la confirmation), suit les fenêtres et ne vise que les siennes.
    #[test]
    fn forcer_a_quitter() {
        let client = |class: &str, address: &str| hypr::Client {
            address: address.into(),
            class: class.into(),
            title: String::new(),
            workspace: "1".into(),
            monitor: "DP-1".into(),
        };
        let open = |app: &mut App| {
            let _ = app.update_inner(Msg::Control(control::Command::ForceQuit));
            app.force_quit
                .as_ref()
                .map(|f| f.win)
                .expect("boîte ouverte")
        };
        let press = |app: &mut App, win: Id, key: keyboard::key::Named| {
            let _ = app.update_inner(Msg::Key(win, keyboard::Key::Named(key)));
        };

        let mut app = app();
        app.clients = vec![
            client("foot", "0x1"),
            client("firefox", "0x2"),
            client("foot", "0x3"),
        ];
        app.active_window = Some(("firefox".into(), "Titre".into()));
        app.switcher = Some(switcher::Switcher {
            win: Id::unique(),
            wins: Vec::new(),
            selected: 0,
            loading: false,
            back: false,
        });
        let win = open(&mut app);
        // Deux cartes à clavier exclusif ne se superposent pas.
        assert!(app.switcher.is_none());
        let f = app.force_quit.as_ref().unwrap();
        assert_eq!((f.apps.len(), f.selected, f.confirm), (2, Some(0), false));
        assert_eq!(f.apps[0].class, "firefox");
        assert_eq!(force_quit::targets(&app.clients, "firefox"), vec!["0x2"]);

        // Deux temps : Entrée arme, Échap désarme sans refermer.
        press(&mut app, win, keyboard::key::Named::Enter);
        assert!(app.force_quit.as_ref().unwrap().confirm);
        // Entrée maintenue : sa répétition ne confirme pas.
        let _ = app.update_inner(Msg::EnterRepeat(win));
        assert!(app.force_quit.as_ref().is_some_and(|f| f.confirm));
        press(&mut app, win, keyboard::key::Named::Escape);
        assert!(!app.force_quit.as_ref().unwrap().confirm);
        // Armer, puis changer de ligne : la confirmation ne tient plus.
        press(&mut app, win, keyboard::key::Named::Enter);
        press(&mut app, win, keyboard::key::Named::ArrowDown);
        let f = app.force_quit.as_ref().unwrap();
        assert_eq!(
            (f.selected, f.confirm, f.apps[1].windows),
            (Some(1), false, 2)
        );
        // Échap referme ; un second appel de la commande aussi.
        press(&mut app, win, keyboard::key::Named::Escape);
        assert!(app.force_quit.is_none());
        open(&mut app);
        let _ = app.update_inner(Msg::Control(control::Command::ForceQuit));
        assert!(app.force_quit.is_none());

        // La boîte suit les fenêtres : la ligne choisie reste sur son
        // application, celle qui n'a plus de fenêtre disparaît.
        let win = open(&mut app);
        press(&mut app, win, keyboard::key::Named::ArrowDown);
        assert_eq!(app.force_quit.as_ref().unwrap().selected, Some(1));
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Clients(
            vec![client("foot", "0x1")],
            Vec::new(),
        )));
        let f = app.force_quit.as_ref().expect("toujours ouverte");
        assert_eq!(
            (f.selected, f.apps.len(), f.apps[0].class.as_str()),
            (Some(0), 1, "foot")
        );
        // Sans fenêtre : la boîte le dit, « Forcer à quitter » est sans effet.
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Clients(Vec::new(), Vec::new())));
        assert!(app.force_quit.as_ref().unwrap().apps.is_empty());
        press(&mut app, win, keyboard::key::Named::Enter);
        assert!(!app.force_quit.as_ref().unwrap().confirm);
        assert!(app.force_quit.as_ref().unwrap().selected.is_none());

        // Confirmé : la boîte se referme (les fenêtres visées, les siennes
        // seulement, sont celles de `targets`).
        app.clients = vec![client("foot", "0x1"), client("firefox", "0x2")];
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Clients(
            app.clients.clone(),
            Vec::new(),
        )));
        let f = app.force_quit.as_ref().unwrap();
        assert_eq!(f.apps.len(), 2);
        let _ = app.update_inner(Msg::ForceQuit(force_quit::FqMsg::Pick(1)));
        let _ = app.update_inner(Msg::ForceQuit(force_quit::FqMsg::Force));
        assert_eq!(
            app.force_quit.as_ref().map(|f| (f.selected, f.confirm)),
            Some((Some(1), true))
        );
        let _ = app.update_inner(Msg::ForceQuit(force_quit::FqMsg::Force));
        assert!(app.force_quit.is_none());
        // Fermée par ailleurs (surface disparue) : plus d'état.
        let _ = open(&mut app);
        let w = app.force_quit.as_ref().unwrap().win;
        let _ = app.update_inner(Msg::Closed(w));
        assert!(app.force_quit.is_none());
        // Le commutateur, ouvert ensuite, referme la boîte.
        let _ = open(&mut app);
        let _ = app.update_inner(Msg::Control(control::Command::Switch(false)));
        assert!(app.force_quit.is_none() && app.switcher.is_some());
    }

    /// MLG-363 : `hyprdesk expose` montre les fenêtres de l'espace affiché de
    /// l'écran actif, la plus récemment active choisie ; les flèches vont à la
    /// voisine, la frappe filtre (sans accents), Échap efface le filtre puis
    /// referme ; Entrée affiche la fenêtre choisie et referme.
    #[test]
    fn expose_des_fenetres() {
        use crate::expose::Win as EWin;
        let mut app = app();
        app.monitors = vec![monitor("DP-1", true)];
        let _ = app.update_inner(Msg::Control(control::Command::Expose(false)));
        let win = app.expose.as_ref().map(|e| e.win).unwrap();
        assert!(app.listens_to_events());
        assert!(app.expose_layout().0.is_empty(), "pas encore lues");
        let w = |a: &str, title: &str, ws: &str, rect, focus| EWin {
            address: a.into(),
            stable_id: String::new(),
            class: "kitty".into(),
            title: title.into(),
            workspace: ws.into(),
            monitor: 0,
            rect,
            focus,
        };
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Loaded(vec![
            w("0xa", "Éditeur", "1", (0, 0, 700, 900), 1),
            w("0xb", "Courrier", "1", (720, 0, 720, 900), 0),
            w("0xc", "Ailleurs", "2", (0, 0, 1440, 900), 2),
        ])));
        let (slots, titles) = app.expose_layout();
        assert!(titles.is_empty());
        let mut shown: Vec<usize> = slots.iter().map(|(i, _)| *i).collect();
        shown.sort();
        assert_eq!(shown, vec![0, 1], "l'espace affiché seulement");
        let x = |i: usize| slots.iter().find(|(j, _)| *j == i).unwrap().1.x;
        assert!(x(0) < x(1), "l'ordre de l'écran est gardé");
        let sel = |app: &App| app.expose.as_ref().unwrap().selected;
        assert_eq!(sel(&app), Some(1), "la fenêtre active d'abord");
        let key = |n| keyboard::Key::Named(n);
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::ArrowLeft)));
        assert_eq!(sel(&app), Some(0));
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::ArrowLeft)));
        assert_eq!(sel(&app), Some(0), "bord");
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Tab)));
        assert_eq!(sel(&app), Some(1));
        // Frappe : filtre sans accents ; rien ne répond : aucune vignette.
        let ch = |c: &str| keyboard::Key::Character(c.into());
        let _ = app.update_inner(Msg::Key(win, ch("e")));
        let _ = app.update_inner(Msg::Key(win, ch("d")));
        assert_eq!(app.expose.as_ref().unwrap().query, "ed");
        assert_eq!(sel(&app), Some(0), "le choix suit le filtre");
        let _ = app.update_inner(Msg::Key(win, ch("z")));
        assert!(app.expose_layout().0.is_empty());
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Backspace)));
        assert_eq!(app.expose_layout().0.len(), 1);
        // Échap : efface le filtre, l'Exposé reste.
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Escape)));
        assert!(app.expose.as_ref().unwrap().query.is_empty());
        assert_eq!(app.expose_layout().0.len(), 2);
        assert_eq!(app.expose.as_ref().unwrap().visibility.to, 1.0);
        // Entrée : affiche la fenêtre choisie, la sortie commence.
        let _ = app.update_inner(Msg::Key(win, key(keyboard::key::Named::Enter)));
        assert!(app.expose.as_ref().is_none_or(|e| e.visibility.to == 0.0));
        // Tous les espaces : une section par espace, dans l'ordre.
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Dismiss));
        app.expose = None;
        let _ = app.update_inner(Msg::Control(control::Command::Expose(true)));
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Loaded(vec![
            w("0xa", "Éditeur", "1", (0, 0, 700, 900), 1),
            w("0xc", "Ailleurs", "2", (0, 0, 1440, 900), 2),
        ])));
        let (slots, titles) = app.expose_layout();
        assert_eq!(slots.len(), 2);
        let names: Vec<&str> = titles.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["1", "2"]);
        // Capture reçue : gardée pour sa fenêtre ; celle d'une surface
        // refermée, ou un échec, ne change rien.
        let win = app.expose.as_ref().map(|e| e.win).unwrap();
        let px = iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);
        let shot = |w, a: &str, h| Msg::Expose(expose::ExMsg::Shot(w, a.into(), h));
        let _ = app.update_inner(shot(win, "0xa", Some(px.clone())));
        let _ = app.update_inner(shot(Id::unique(), "0xc", Some(px)));
        let _ = app.update_inner(shot(win, "0xc", None));
        let keys: Vec<&String> = app.expose.as_ref().unwrap().shots.keys().collect();
        assert_eq!(keys, ["0xa"]);
        let _ = app.update_inner(Msg::Control(control::Command::Expose(true)));
        assert!(app.expose.as_ref().is_none_or(|e| e.visibility.to == 0.0));
    }

    /// Barre, rangements : le bouton répond aussitôt, pour tous les espaces
    /// sauf celui qui a le sien.
    #[test]
    fn rangement_choisi_dans_la_barre() {
        let mut app = app();
        app.monitors = vec![monitor("DP-1", true)];
        let shown = app.monitors[0].workspace.clone();
        let json = serde_json::json!([
            {"id": 1, "name": shown, "monitor": "DP-1", "tiledLayout": "dwindle"},
            {"id": 77, "name": "77", "monitor": "DP-1", "tiledLayout": "monocle"},
            {"id": 78, "name": "78", "monitor": "DP-1"},
        ]);
        let list = hypr::parse_workspaces(&json);
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Workspaces(list)));
        assert_eq!(app.layout_on("DP-1"), Some("dwindle"));
        assert_eq!(app.layout_on("inconnu"), None);
        let own = &mut std::sync::Arc::make_mut(&mut app.cfg)
            .general
            .tiling
            .workspaces;
        own.insert("77".into(), "monocle".into());
        let _ = app.update_inner(Msg::SetLayout("master".into()));
        assert_eq!(app.layout_on("DP-1"), Some("master"));
        let layouts: Vec<&str> = app.workspaces.iter().map(|w| w.layout.as_str()).collect();
        assert_eq!(layouts, ["master", "monocle", "master"]);
    }

    /// Choisi dans la barre d'un écran, le rangement ne change que cet écran.
    #[test]
    fn rangement_choisi_pour_un_seul_ecran() {
        let mut app = app();
        let json = serde_json::json!([
            {"id": 1, "name": "1", "monitor": "DP-1", "tiledLayout": "dwindle"},
            {"id": 3, "name": "3", "monitor": "DP-2", "tiledLayout": "dwindle"},
            {"id": 4, "name": "4", "monitor": "DP-1", "tiledLayout": "dwindle"},
        ]);
        let list = hypr::parse_workspaces(&json);
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Workspaces(list)));
        let set = Msg::SetLayout("scrolling".into());
        let _ = app.update_inner(Msg::On("DP-1".into(), Box::new(set)));
        let on = |app: &App, m: &str| -> Vec<String> {
            let shown = app.workspaces.iter().filter(|w| w.monitor == m);
            shown.map(|w| w.layout.clone()).collect()
        };
        assert_eq!(on(&app, "DP-1"), ["scrolling", "scrolling"]);
        assert_eq!(on(&app, "DP-2"), ["dwindle"]);
    }

    /// Barre trop pleine : le nom du rangement se retire d'abord,
    /// la barre ne devient compacte qu'ensuite.
    #[test]
    fn rangements_replies_avant_la_barre_compacte() {
        let id = Id::unique();
        let read = |lua: &str| {
            let chunk = [(lua.into(), "test.lua".into(), config::Origin::User)];
            let dir = std::path::Path::new("/tmp/hyprdesk-ui-test");
            config::lua::load_chunks(&chunk, dir).unwrap().config
        };
        let with_bar = |lua: &str| {
            let mut app = app();
            app.monitors = vec![monitor("DP-1", true)];
            app.cfg = Arc::new(read(lua));
            app.bar_surfaces.insert(
                id,
                bar::BarSurface {
                    monitor: "DP-1".into(),
                    ..Default::default()
                },
            );
            app
        };
        let measured = |w| Msg::BarLayout(id, Vec::new(), w, Default::default());
        let lua = "hd.widget('lua', {render=function() return 'x' end}) \
                   hd.bar({right={'desktop'}})";
        let mut app = with_bar(lua);
        let _ = app.update_inner(measured(1400));
        assert!(!app.bar_layouts_folded.contains(&id));
        let _ = app.update_inner(measured(1430));
        assert!(app.bar_layouts_folded.contains(&id));
        assert!(!app.bar_compact("DP-1"), "repliés, la barre reste entière");
        let _ = app.update_inner(measured(1320));
        assert!(!app.bar_compact("DP-1"));
        // Un rangement choisi relit la configuration : rien ne se déplie.
        let mut cfg = read(lua);
        assert_ne!(cfg.widgets, app.cfg.widgets, "fonctions renumérotées");
        cfg.general.tiling.layout = Some("master".into());
        cfg.keys_settings.insert("tiling.layout".into());
        app.values
            .insert("lua".into(), widgets::Value::Text("x".into()));
        let _ = app.update_inner(Msg::ConfigLoaded(Ok(Arc::new(cfg.clone()))));
        assert!(app.bar_layouts_folded.contains(&id));
        assert!(app.values.contains_key("lua"), "les modules restent pleins");
        let _ = app.update_inner(measured(1430));
        assert!(app.bar_compact("DP-1"), "repliés, cela ne suffit plus");
        cfg.bar.as_mut().unwrap().height += 4;
        let _ = app.update_inner(Msg::ConfigLoaded(Ok(Arc::new(cfg))));
        assert!(app.bar_layouts_folded.is_empty() && !app.bar_compact("DP-1"));
        assert!(!app.values.contains_key("lua"));
        // Sans l'interrupteur du bureau, rien à replier.
        let mut app = with_bar("hd.bar({right={'clock'}})");
        let _ = app.update_inner(measured(1430));
        assert!(app.bar_layouts_folded.is_empty() && app.bar_compact("DP-1"));
    }

    /// MLG-363 : la rangée des espaces de l'écran surmonte les vignettes ;
    /// une vignette glissée sur un autre espace y envoie sa fenêtre (elle
    /// quitte la vue) et le départ s'annule ; un clic sans glisser l'affiche ;
    /// Échap pendant le glisser l'interrompt.
    #[test]
    fn expose_glisser_vers_un_espace() {
        use crate::expose::Win as EWin;
        let mut app = app();
        app.monitors = vec![monitor("DP-1", true)];
        let ws = |id: i64, name: &str, mon: &str| crate::hypr::Workspace {
            id,
            name: name.into(),
            monitor: mon.into(),
            windows: 0,
            fullscreen: false,
            layout: String::new(),
            local: None,
        };
        app.workspaces = vec![
            ws(2, "2", "DP-1"),
            ws(1, "1", "DP-1"),
            ws(3, "3", "HDMI-A-1"),
        ];
        let _ = app.update_inner(Msg::Control(control::Command::Expose(false)));
        let win = app.expose.as_ref().map(|e| e.win).unwrap();
        let w = |a: &str, title: &str, rect, focus| EWin {
            address: a.into(),
            stable_id: String::new(),
            class: "kitty".into(),
            title: title.into(),
            workspace: "1".into(),
            monitor: 0,
            rect,
            focus,
        };
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Loaded(vec![
            w("0xa", "Éditeur", (0, 0, 700, 900), 0),
            w("0xb", "Courrier", (720, 0, 720, 900), 1),
        ])));
        let (names, strip, strip_h) = {
            let e = app.expose.as_ref().unwrap();
            app.expose_strip(e)
        };
        assert_eq!(names, ["1", "2"], "les espaces de cet écran");
        assert!(strip_h > 0.0);
        let (slots, _) = app.expose_layout();
        let bottom = strip.iter().map(|s| s.y + s.h).fold(0.0, f32::max);
        assert!(slots.iter().all(|(_, s)| s.y > bottom), "sous la rangée");
        let center = |i: usize| {
            let (x, y) = slots.iter().find(|(j, _)| *j == i).unwrap().1.center();
            iced::Point::new(x, y)
        };
        let (sx, sy) = strip[1].center();
        // Glisser « Éditeur » sur l'espace 2.
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Grab(0)));
        assert!(app.listens_to_events());
        let _ = app.update_inner(Msg::Cursor(win, center(0)));
        let _ = app.update_inner(Msg::Cursor(win, iced::Point::new(sx, sy)));
        let _ = app.update_inner(Msg::Released);
        let e = app.expose.as_ref().unwrap();
        assert!(e.press.is_none());
        assert_eq!(e.wins[0].workspace, "2");
        assert_eq!(
            e.undo.as_ref().map(|u| (u.from.as_str(), u.to.as_str())),
            Some(("1", "2"))
        );
        assert_eq!(e.visibility.to, 1.0, "l'Exposé reste ouvert");
        let shown: Vec<usize> = app.expose_layout().0.iter().map(|(i, _)| *i).collect();
        assert_eq!(shown, vec![1], "la fenêtre déposée quitte la vue");
        // Annuler : elle revient.
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Undo));
        let e = app.expose.as_ref().unwrap();
        assert!(e.undo.is_none());
        assert_eq!(e.wins[0].workspace, "1");
        assert_eq!(app.expose_layout().0.len(), 2);
        // Déposée sur son propre espace, ou hors de la rangée : rien.
        let (cx, cy) = strip[0].center();
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Grab(1)));
        let _ = app.update_inner(Msg::Cursor(win, center(1)));
        let _ = app.update_inner(Msg::Cursor(win, iced::Point::new(cx, cy)));
        let _ = app.update_inner(Msg::Released);
        assert!(app.expose.as_ref().unwrap().undo.is_none());
        assert_eq!(app.expose.as_ref().unwrap().wins[1].workspace, "1");
        // Échap pendant le glisser : interrompu, l'Exposé reste.
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Grab(1)));
        let _ = app.update_inner(Msg::Key(
            win,
            keyboard::Key::Named(keyboard::key::Named::Escape),
        ));
        let e = app.expose.as_ref().unwrap();
        assert!(e.press.is_none() && e.visibility.to == 1.0);
        // Clic sans glisser : la fenêtre est affichée, la sortie commence.
        let _ = app.update_inner(Msg::Expose(expose::ExMsg::Grab(1)));
        let _ = app.update_inner(Msg::Released);
        assert!(app.expose.as_ref().is_none_or(|e| e.visibility.to == 0.0));
    }

    /// Fond illisible (MLG-638) : ni relu ni annoncé de nouveau tant que le
    /// fichier n'a pas changé ; complété, il est relu.
    #[test]
    fn fond_illisible_pas_relu_en_boucle() {
        let path =
            std::env::temp_dir().join(format!("hyprdesk-fond-casse-{}.png", std::process::id()));
        std::fs::write(&path, b"pas une image").unwrap();
        let mut a = app();
        a.test_mode(DesktopMode::FullDesktop);
        let mut cfg = (*a.cfg).clone();
        cfg.wallpapers = vec![config::WallpaperRule {
            origin: config::Origin::User,
            sel: config::Selector::default(),
            source: WallSource::Path(path.clone()),
            fit: Fit::Cover,
            span: false,
            span_lock: false,
        }];
        a.cfg = Arc::new(cfg);
        a.loading.clear();
        let _ = a.refresh_walls();
        let key = a.loading.iter().next().cloned().expect("décodage lancé");
        assert!(decode_wall(&key).is_err());
        // Échec déjà retenu (par un autre écran) : pas de seconde annonce.
        let stamp = wall_stamp(&path);
        a.wall_failed.insert(path.clone(), stamp);
        let _ = a.update_inner(Msg::WallLoaded(key, Err(("illisible".into(), stamp))));
        a.loading.clear();
        let _ = a.refresh_walls();
        assert!(a.loading.is_empty(), "pas relu tant qu'il n'a pas changé");
        std::fs::write(&path, "un contenu plus long, changé depuis").unwrap();
        let _ = a.refresh_walls();
        assert_eq!(a.loading.len(), 1, "relu après un changement");
        let _ = std::fs::remove_file(&path);
    }
}
