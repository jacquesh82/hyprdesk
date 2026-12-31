//! Paquet intégré « Raccourcis » (MLG-109) : tous les raccourcis actifs,
//! hors plein bureau et bureau affiché ; ceux de hyprdesk ; les essentiels
//! de fenêtres, de workspaces et d'écrans que hyprdesk pose là où
//! hyprland.lua n'en a pas (`crate::essentials`).
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Space, button, column, container, row, text_input};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::super::etats::Etat;
use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};
use crate::custom_keys::{self as ck, Custom};
use crate::essentials::{CATALOGUE, Category, Group, Line, Origin, State as Ess, pretty};

pub const INFO: PluginInfo = PluginInfo {
    id: "keys",
    label: "Raccourcis",
    icon: "preferences-desktop-keyboard-shortcuts",
    summary: "Tous les raccourcis, hors plein bureau et bureau affiché : ceux de hyprdesk, ceux de hyprland.lua, et les essentiels de fenêtres et de workspaces.",
    builtin: true,
};

/// Onglets du paquet.
pub const TABS: &[super::SubTab] = &[
    ("ensemble", "Vue d'ensemble"),
    ("hyprdesk", "Raccourcis de hyprdesk"),
    ("essentiels", "Fenêtres et workspaces"),
];

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Keys(m)))
}

/// Raccourci réglable : un de hyprdesk (case de `State::keys`), un
/// essentiel (`swap.left`), une ligne de binds.lua (ligne, combinaison lue),
/// ou le raccourci global d'une application (identité, identifiant ; portail
/// GlobalShortcuts, Réglages → Clavier et souris → Clavier).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Hyprdesk(usize),
    Essential(String),
    Bind(usize, (u32, String)),
    Application(String, String),
    /// Le raccourci personnel en cours d'ajout ou de modification (MLG-445).
    New,
}

/// Raccourci qu'on active, désactive ou supprime dans la vue d'ensemble
/// (MLG-116).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// Ligne de binds.lua : (ligne, combinaison lue).
    File(usize, (u32, String)),
    /// Raccourci de hyprdesk (case de `State::keys`).
    Hyprdesk(usize),
    /// Essentiel (`float`).
    Essential(&'static str),
    /// Raccourci personnel (indice dans `keys.custom`, MLG-445).
    Custom(usize),
}

/// Filtre de la vue d'ensemble.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    On,
    Off,
}

/// Ce qui vient d'être fait, affiché en tête de la vue d'ensemble.
#[derive(Debug, Clone)]
pub struct Notice {
    pub text: String,
    pub error: bool,
    /// De quoi annuler une modification de binds.lua.
    pub undo: Option<crate::binds_file::Edited>,
}

/// Combinaison capturée déjà prise par un autre raccourci.
#[derive(Debug, Clone)]
pub struct Clash {
    pub target: Target,
    pub combo: String,
    /// Le raccourci qui la tient, s'il se désactive d'ici.
    pub other: Option<Row>,
    pub what: String,
    pub origin: String,
    /// Tenu par hyprdesk lui-même (raccourci sans case réglable d'ici) :
    /// « Remplacer » n'y peut rien.
    pub hyprdesk: bool,
}

/// Raccourci personnel en cours d'ajout ou de modification (MLG-445) :
/// la combinaison capturée, ce qu'il fait, et ce qu'il remplace.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// Raccourci personnel modifié (sinon : ajouté).
    pub editing: Option<usize>,
    pub combo: String,
    pub kind: ck::Kind,
    /// Application choisie (identifiant), et la recherche qui la trouve.
    pub app: String,
    pub query: String,
    pub command: String,
    pub open: String,
    /// Action de hyprdesk (arguments de `ck::ACTIONS`).
    pub action: String,
    /// Conflit accepté par « Remplacer » : le raccourci à désactiver
    /// (`None` : une ligne de Hyprland, prise par `keys.take`).
    pub replace: Option<Option<Row>>,
    pub error: Option<String>,
}

impl Draft {
    fn of(i: usize, c: &Custom) -> Self {
        let mut d = Draft {
            editing: Some(i),
            combo: c.combo.clone(),
            kind: c.kind,
            ..Default::default()
        };
        *d.target_mut() = c.target.clone();
        d
    }

    fn target_mut(&mut self) -> &mut String {
        match self.kind {
            ck::Kind::App => &mut self.app,
            ck::Kind::Command => &mut self.command,
            ck::Kind::Open => &mut self.open,
            ck::Kind::Hyprdesk => &mut self.action,
        }
    }

    fn target(&self) -> &str {
        match self.kind {
            ck::Kind::App => &self.app,
            ck::Kind::Command => &self.command,
            ck::Kind::Open => &self.open,
            ck::Kind::Hyprdesk => &self.action,
        }
    }

    /// Le raccourci qu'il donnerait.
    pub fn custom(&self) -> Custom {
        Custom::new(&self.combo, self.kind, self.target())
    }
}

/// Une ligne de la vue d'ensemble.
#[derive(Debug, Clone)]
struct Shown {
    row: Option<Row>,
    combo: String,
    what: String,
    origin: String,
    on: bool,
    /// Posé par hyprdesk (couleur d'accent).
    hyprdesk: bool,
    capture: Option<Target>,
    deletable: bool,
    note: Option<String>,
}

/// Raccourcis de hyprdesk (case de `State::keys`) et leur libellé.
const KEY_LABELS: &[(usize, &str)] = &[
    (
        0,
        "Changer de mode (no-desktop → launcher-only → full-desktop)",
    ),
    (3, "launcher-only (lanceur seul)"),
    (4, "no-desktop (masquer)"),
    (1, "Ouvrir les réglages"),
    (6, "Lanceur d'applications (tous les modes)"),
    (9, "Lanceur d'applications en plein bureau (vide : le même)"),
    (7, "Fenêtres (SUPER + Tab ; avec Maj : en arrière)"),
    (8, "Vue d'ensemble des fenêtres"),
    (17, crate::keymap::EXPOSE_LABEL),
    (18, crate::keymap::CHARACTERS_LABEL),
    (19, crate::keymap::FILES_LABEL),
    (20, crate::keymap::TERMINAL_LABEL),
    (21, crate::keymap::PERFMON_LABEL),
    (10, "Ouvrir LYRA (assistant IA)"),
    (5, "Verrouiller la session"),
    (2, "Sortie de secours (bureau affiché)"),
    // Un raccourci par surface du shell (HIG ENT-02).
    (11, crate::keymap::FOCUS_LABELS[0]),
    (12, crate::keymap::FOCUS_LABELS[1]),
    (13, crate::keymap::FOCUS_LABELS[2]),
    (14, crate::keymap::FOCUS_LABELS[3]),
    // Les boîtes de dialogue du shell (HIG ENT-10).
    (15, crate::keymap::DIALOG_LABELS[0]),
    // Accès clavier complet (HIG ENT-01).
    (16, crate::keymap::ACCESS_LABEL),
];

/// Case de `State::keys` d'une clé de configuration (`keys.toggle`).
pub(in crate::ui) fn key_index(key: &str) -> Option<usize> {
    Some(match key {
        "keys.toggle" => 0,
        "keys.settings" => 1,
        "keys.leave" => 2,
        "keys.launcher" => 3,
        "keys.hide" => 4,
        "keys.lock" => 5,
        "keys.search" => 6,
        "keys.switch" => 7,
        "keys.overview" => 8,
        "keys.search_desktop" => 9,
        "keys.assistant" => 10,
        "keys.focus_bar" => 11,
        "keys.focus_dock" => 12,
        "keys.focus_notifications" => 13,
        "keys.focus_settings" => 14,
        "keys.force_quit" => 15,
        "keys.keyboard_access" => 16,
        "keys.expose" => 17,
        "keys.characters" => 18,
        "keys.files" => 19,
        "keys.terminal" => 20,
        "keys.perfmon" => 21,
        _ => return None,
    })
}

/// Valeur réglée d'un raccourci de hyprdesk.
fn key_value(k: &crate::config::Keys, i: usize) -> &str {
    match i {
        0 => &k.toggle,
        1 => &k.settings,
        2 => &k.leave,
        3 => &k.launcher,
        4 => &k.hide,
        5 => &k.lock,
        6 => &k.search,
        7 => &k.switch,
        8 => &k.overview,
        10 => &k.assistant,
        11 => &k.focus_bar,
        12 => &k.focus_dock,
        13 => &k.focus_notifications,
        14 => &k.focus_settings,
        15 => &k.force_quit,
        16 => &k.keyboard_access,
        17 => &k.expose,
        18 => &k.characters,
        19 => &k.files,
        20 => &k.terminal,
        21 => &k.perfmon,
        _ => &k.search_desktop,
    }
}

/// Deux combinaisons écrites (`SUPER + 1`, `SUPER + code:10`) : la même ?
fn same_text(a: &str, b: &str) -> bool {
    match (crate::hypr::parse_combo(a), crate::hypr::parse_combo(b)) {
        (Some(x), Some(y)) => crate::binds_file::same_combo(&x, &y),
        _ => false,
    }
}

/// État propre à ce paquet, porté par le tiroir des réglages.
#[derive(Default)]
pub struct State {
    /// Vue d'ensemble : filtre, recherche, sous-menu ouvert, suppression à
    /// confirmer (MLG-116).
    pub filter: Filter,
    pub query: String,
    pub menu: Option<Row>,
    pub confirm: Option<Row>,
    pub notice: Option<Notice>,
    pub clash: Option<Clash>,
    /// Raccourcis de binds.lua désactivés ici.
    pub disabled: Vec<crate::binds_file::Disabled>,
    /// Raccourci en cours de capture (MLG-110).
    pub capture: Option<Target>,
    /// Numéro de la capture : un délai écoulé d'une capture finie est ignoré.
    pub capture_seq: u64,
    pub keys: [String; 22],
    pub key_error: Option<String>,
    /// Commande de vue d'ensemble en cours de saisie.
    pub overview_cmd: Option<String>,
    /// Vue d'ensemble : bureau affiché (sinon hors plein bureau).
    pub desktop_view: bool,
    /// Raccourci personnel en cours d'ajout ou de modification (MLG-445).
    pub draft: Option<Draft>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    SuspendBinds(bool),
    /// Saisie d'un raccourci (0 changer de mode, 1 réglages, 2 secours, 3 launcher-only, 4 no-desktop…).
    KeyInput(usize, String),
    KeySubmit(usize),
    /// Raccourci en conflit avec hyprland.lua : hyprdesk le prend (keys.take)…
    TakeKey(String),
    /// … ou le rend.
    ReleaseKey(String),
    /// Commande de vue d'ensemble : saisie, puis validée.
    OverviewCmd(String),
    OverviewCmdSubmit,
    /// Vue d'ensemble : bureau affiché, ou hors plein bureau.
    View(bool),
    /// Tous les essentiels, posés ou non.
    Essentials(bool),
    /// Un essentiel : posé ou coupé.
    Essential(&'static str, bool),
    /// Relevé des raccourcis (Hyprland, hyprland.lua), sans rien installer.
    Report(Result<crate::keymap::Report, String>),
    /// Capturer un raccourci : la prochaine combinaison pressée.
    Capture(Target),
    CaptureCancel,
    /// Touche pressée pendant la capture (sans modificateurs appliqués).
    CaptureKey(Key, Physical, Modifiers),
    /// Délai de capture écoulé (numéro de la capture).
    CaptureTimeout(u64),
    /// Revenir à la valeur par défaut.
    Reset(Target),
    /// Vue d'ensemble (MLG-116) : filtre, recherche.
    Filter(Filter),
    Query(String),
    /// Sous-menu « Actions » d'une ligne (aucun : fermé).
    Menu(Option<Row>),
    /// Activer (true) ou désactiver un raccourci.
    Toggle(Row, bool),
    /// Demander (ou abandonner) la suppression d'une ligne de binds.lua…
    AskDelete(Option<Row>),
    /// … puis la faire.
    Delete(Row),
    /// binds.lua modifié (message, de quoi annuler), ou l'erreur.
    Edited(Result<(String, crate::binds_file::Edited), String>),
    Undo,
    Undone(Result<(), String>),
    CloseNotice,
    /// Raccourcis désactivés de binds.lua, relus.
    Disabled(Vec<crate::binds_file::Disabled>),
    /// Combinaison capturée déjà prise : la prendre quand même, ou non.
    ClashReplace,
    ClashCancel,
    /// Raccourcis personnels (MLG-445) : en ajouter un, en modifier un…
    Add,
    Edit(usize),
    /// … ce qu'il fait, sa cible (application choisie, commande, chemin ou
    /// adresse, action), la recherche des applications…
    DraftKind(ck::Kind),
    DraftTarget(String),
    DraftQuery(String),
    /// … puis l'enregistrer, ou y renoncer.
    DraftSave,
    DraftCancel,
}

/// Valeur par défaut d'un raccourci de hyprdesk (case de `State::keys`).
pub fn default_key(i: usize) -> String {
    let k = crate::config::Keys::default();
    match i {
        0 => k.toggle,
        1 => k.settings,
        2 => k.leave,
        3 => k.launcher,
        4 => k.hide,
        5 => k.lock,
        6 => k.search,
        7 => k.switch,
        8 => k.overview,
        10 => k.assistant,
        11 => k.focus_bar,
        12 => k.focus_dock,
        13 => k.focus_notifications,
        14 => k.focus_settings,
        15 => k.force_quit,
        16 => k.keyboard_access,
        17 => k.expose,
        18 => k.characters,
        19 => k.files,
        20 => k.terminal,
        21 => k.perfmon,
        _ => k.search_desktop,
    }
}

/// Nom Hyprland (keysym xkb) d'un caractère sans modificateur.
fn keysym(c: char) -> Option<String> {
    if c.is_ascii_alphanumeric() {
        return Some(c.to_ascii_lowercase().to_string());
    }
    Some(
        match c {
            '&' => "ampersand",
            'é' => "eacute",
            '"' => "quotedbl",
            '\'' => "apostrophe",
            '(' => "parenleft",
            ')' => "parenright",
            '-' => "minus",
            'è' => "egrave",
            '_' => "underscore",
            'ç' => "ccedilla",
            'à' => "agrave",
            'ù' => "ugrave",
            '=' => "equal",
            '+' => "plus",
            ',' => "comma",
            ';' => "semicolon",
            ':' => "colon",
            '!' => "exclam",
            '?' => "question",
            '.' => "period",
            '/' => "slash",
            '\\' => "backslash",
            '*' => "asterisk",
            '$' => "dollar",
            '£' => "sterling",
            '%' => "percent",
            'µ' => "mu",
            '<' => "less",
            '>' => "greater",
            '[' => "bracketleft",
            ']' => "bracketright",
            '{' => "braceleft",
            '}' => "braceright",
            '#' => "numbersign",
            '@' => "at",
            '^' => "asciicircum",
            '~' => "asciitilde",
            '`' => "grave",
            '|' => "bar",
            '²' => "twosuperior",
            '§' => "section",
            '°' => "degree",
            _ => return None,
        }
        .to_string(),
    )
}

/// Touche nommée → keysym de Hyprland ; `None` pour un modificateur seul.
/// Le booléen : la touche peut servir sans modificateur (F1, Impr. écran…).
fn named(n: Named) -> Option<(String, bool)> {
    let s = |v: &str, bare: bool| Some((v.to_string(), bare));
    match n {
        Named::Shift
        | Named::Control
        | Named::Alt
        | Named::AltGraph
        | Named::Super
        | Named::Meta
        | Named::Hyper
        | Named::CapsLock
        | Named::NumLock
        | Named::Fn => None,
        Named::Enter => s("Return", false),
        Named::Tab => s("Tab", false),
        Named::Space => s("space", false),
        Named::Backspace => s("BackSpace", false),
        Named::Delete => s("Delete", false),
        Named::Insert => s("Insert", false),
        Named::Home => s("Home", false),
        Named::End => s("End", false),
        Named::PageUp => s("Page_Up", false),
        Named::PageDown => s("Page_Down", false),
        Named::ArrowLeft => s("left", false),
        Named::ArrowRight => s("right", false),
        Named::ArrowUp => s("up", false),
        Named::ArrowDown => s("down", false),
        Named::Escape => s("Escape", false),
        Named::PrintScreen => s("Print", true),
        Named::Pause => s("Pause", true),
        Named::ScrollLock => s("Scroll_Lock", true),
        Named::ContextMenu => s("Menu", true),
        Named::AudioVolumeUp => s("XF86AudioRaiseVolume", true),
        Named::AudioVolumeDown => s("XF86AudioLowerVolume", true),
        Named::AudioVolumeMute => s("XF86AudioMute", true),
        Named::MediaPlayPause => s("XF86AudioPlay", true),
        Named::MediaTrackNext => s("XF86AudioNext", true),
        Named::MediaTrackPrevious => s("XF86AudioPrev", true),
        Named::MediaStop => s("XF86AudioStop", true),
        Named::BrightnessUp => s("XF86MonBrightnessUp", true),
        Named::BrightnessDown => s("XF86MonBrightnessDown", true),
        other => {
            // F1 à F35.
            let d = format!("{other:?}");
            let f_key =
                d.len() > 1 && d.starts_with('F') && d[1..].chars().all(|c| c.is_ascii_digit());
            f_key.then_some((d, true))
        }
    }
}

/// Combinaison Hyprland d'une touche capturée. `Ok(None)` : un modificateur
/// seul, on attend la suite. La rangée des chiffres et la touche ² passent
/// par leur code physique (`code:10`), juste quelle que soit la disposition.
pub fn combo_of(key: &Key, physical: &Physical, mods: Modifiers) -> Result<Option<String>, String> {
    let code = match physical {
        Physical::Code(c) => match c {
            Code::Digit1 => Some(10),
            Code::Digit2 => Some(11),
            Code::Digit3 => Some(12),
            Code::Digit4 => Some(13),
            Code::Digit5 => Some(14),
            Code::Digit6 => Some(15),
            Code::Digit7 => Some(16),
            Code::Digit8 => Some(17),
            Code::Digit9 => Some(18),
            Code::Digit0 => Some(19),
            Code::Backquote => Some(49),
            _ => None,
        },
        _ => None,
    };
    let (name, bare) = if let Some(c) = code {
        (format!("code:{c}"), false)
    } else {
        match key {
            Key::Named(n) => match named(*n) {
                Some(v) => v,
                None => return Ok(None),
            },
            Key::Character(s) => {
                let c = s.chars().next().unwrap_or(' ');
                match keysym(c) {
                    Some(k) => (k, false),
                    None => {
                        return Err(crate::tr!(
                            "Touche « {s} » non reconnue : essayez une autre combinaison.",
                            s = s.as_str()
                        ));
                    }
                }
            }
            Key::Unidentified => {
                return Err(crate::i18n::tr(
                    "Touche non reconnue : essayez une autre combinaison.",
                )
                .to_string());
            }
        }
    };
    // Toujours dans cet ordre : CTRL, ALT, SHIFT, SUPER (HIG ENT-04).
    let held = |bit: u32| match bit {
        1 => mods.shift(),
        4 => mods.control(),
        8 => mods.alt(),
        64 => mods.logo(),
        _ => false,
    };
    let mut parts: Vec<&str> = crate::hypr::MODIFIER_ORDER
        .iter()
        .filter(|(bit, _)| held(*bit))
        .map(|(_, name)| *name)
        .collect();
    // Sans SUPER, ALT ni CTRL, une touche d'écriture ne servirait plus à écrire.
    if !bare && !(mods.logo() || mods.alt() || mods.control()) {
        return Err(crate::i18n::tr(
            "Ajoutez SUPER, ALT ou CTRL : sans eux, la touche ne servirait plus à écrire.",
        )
        .to_string());
    }
    parts.push(&name);
    Ok(Some(parts.join(" + ")))
}

/// Ce qui est dit d'un raccourci réactivé.
fn enabled_text(what: &str, line: usize) -> String {
    match crate::declarations::ici() {
        true => crate::tr!("« {w} » réactivé.", w = what),
        false => crate::tr!(
            "« {w} » réactivé (binds.lua, ligne {n}).",
            w = what,
            n = line
        ),
    }
}

/// Ce qui est dit d'un raccourci coupé.
fn disabled_text(what: &str, line: usize) -> String {
    match crate::declarations::ici() {
        true => crate::tr!("« {w} » désactivé.", w = what),
        false => crate::tr!(
            "« {w} » désactivé : la ligne {n} reste dans binds.lua, en commentaire.",
            w = what,
            n = line
        ),
    }
}

/// Un état d'essentiel, regroupé dans la rangée des chiffres.
type StateTest = fn(&Ess) -> bool;

/// Change la submap de Hyprland, hors du fil de l'interface.
pub(in crate::ui) fn submap_task(name: Option<&'static str>) -> Task<UiMsg> {
    Task::perform(
        async move {
            let _ = tokio::task::spawn_blocking(move || crate::hypr::set_submap(name)).await;
        },
        |_| UiMsg::Noop,
    )
}

/// Plages de chiffres : « 1 à 7, 9 ».
fn ranges(details: &[&str]) -> String {
    let nums: Vec<u32> = details.iter().filter_map(|d| d.parse().ok()).collect();
    if nums.len() != details.len() || nums.is_empty() {
        return details.join(", ");
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < nums.len() {
        let mut j = i;
        while j + 1 < nums.len() && nums[j + 1] == nums[j] + 1 {
            j += 1;
        }
        out.push(if j > i + 1 {
            crate::tr!("{a} à {b}", a = nums[i], b = nums[j])
        } else if j == i + 1 {
            format!("{}, {}", nums[i], nums[j])
        } else {
            nums[i].to_string()
        });
        i = j + 1;
    }
    out.join(", ")
}

impl App {
    /// Relevé des raccourcis, hors du fil de l'interface (arrivée sur la page).
    pub(in crate::ui) fn keys_load(&self) -> Task<UiMsg> {
        let keys = self.cfg.general.keys.clone();
        let unified = self.cfg.general.apps_launcher.unified;
        let config_path = self.config_path.clone();
        let layouts = crate::tiling::in_use(&super::layouts::effective(&self.cfg));
        let look = crate::window_profile::style(&self.cfg);
        let cp = config_path.clone();
        Task::batch([
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let source = crate::keymap::load_source(&config_path);
                        crate::hypr::key_report(&keys, unified, &source, &layouts, look)
                            .map_err(|e| e.to_string())
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                },
                |r| wrap(Msg::Report(r)),
            ),
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || crate::binds_file::disabled(&cp))
                        .await
                        .unwrap_or_default()
                },
                |d| wrap(Msg::Disabled(d)),
            ),
        ])
    }

    /// Modifie binds.lua hors du fil de l'interface : d'abord `first` (un
    /// autre raccourci désactivé, s'il le faut), puis `edit`.
    fn bind_edit(
        &self,
        first: Option<(usize, (u32, String))>,
        line: usize,
        combo: (u32, String),
        edit: crate::binds_file::Edit,
        done: String,
    ) -> Task<UiMsg> {
        let cp = self.config_path.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    use crate::binds_file::{Edit, edit as run};
                    let before = match &first {
                        Some((n, c)) => Some(run(&cp, *n, c, &Edit::Disable)?),
                        None => None,
                    };
                    let d = run(&cp, line, &combo, &edit)?;
                    Ok((
                        done,
                        match before {
                            Some(b) => b.puis(d)?,
                            None => d,
                        },
                    ))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            |r| wrap(Msg::Edited(r)),
        )
    }

    /// Raccourci de hyprdesk : combinaison réglée (`None` : par défaut).
    pub(in crate::ui) fn set_key(&mut self, i: usize, v: Option<String>) {
        if let Some(p) = self.panel.as_mut()
            && let Some(slot) = p.keys.keys.get_mut(i)
        {
            *slot = v.clone().unwrap_or_else(|| default_key(i));
        }
        let s = &mut self.settings;
        let field = match i {
            0 => &mut s.key_toggle,
            1 => &mut s.key_settings,
            2 => &mut s.key_leave,
            3 => &mut s.key_launcher,
            4 => &mut s.key_hide,
            5 => &mut s.key_lock,
            6 => &mut s.key_search,
            7 => &mut s.key_switch,
            8 => &mut s.key_overview,
            10 => &mut s.key_assistant,
            11 => &mut s.key_focus_bar,
            12 => &mut s.key_focus_dock,
            13 => &mut s.key_focus_notifications,
            14 => &mut s.key_focus_settings,
            15 => &mut s.key_force_quit,
            16 => &mut s.key_keyboard_access,
            17 => &mut s.key_expose,
            18 => &mut s.key_characters,
            19 => &mut s.key_files,
            20 => &mut s.key_terminal,
            21 => &mut s.key_perfmon,
            _ => &mut s.key_search_desktop,
        };
        *field = v;
    }

    /// Essentiel coupé (false) ou posé.
    fn set_essential(&mut self, id: &str, on: bool) {
        let mut off = self.cfg.general.keys.essentials_off.clone();
        off.retain(|o| o != id);
        if !on {
            off.push(id.to_string());
        }
        self.settings.key_essentials_off = Some(off);
    }

    /// Libellé d'un raccourci de la vue d'ensemble (pour les messages).
    fn row_label(&self, r: &Row) -> String {
        match r {
            Row::File(n, c) => self
                .key_report
                .hyprland
                .iter()
                .find(|l| {
                    l.bind.as_ref() == Some(c)
                        && matches!(&l.origin, Origin::HyprlandLua(Some((_, ligne))) if ligne == n)
                })
                .map(|l| l.what.clone())
                .or_else(|| {
                    self.panel.as_ref().and_then(|p| {
                        p.keys
                            .disabled
                            .iter()
                            .find(|d| d.line == *n && &d.combo == c)
                            .map(|d| d.what.clone())
                    })
                })
                .unwrap_or_else(|| crate::tr!("ligne {n}", n = n)),
            Row::Hyprdesk(i) => KEY_LABELS
                .iter()
                .find(|(k, _)| k == i)
                .map(|(_, l)| crate::i18n::tr(l).to_string())
                .unwrap_or_default(),
            Row::Essential(id) => CATALOGUE
                .iter()
                .find(|e| e.id == *id)
                .map(|e| crate::i18n::tr(e.label).to_string())
                .unwrap_or_default(),
            Row::Custom(i) => self
                .cfg
                .general
                .keys
                .custom
                .get(*i)
                .map(|c| self.custom_what(c))
                .unwrap_or_default(),
        }
    }

    /// Ce que fait un raccourci personnel, avec le nom de son application.
    fn custom_what(&self, c: &Custom) -> String {
        let app = (c.kind == ck::Kind::App)
            .then(|| self.apps.iter().find(|a| a.id == c.target.trim()))
            .flatten()
            .map(|a| a.name.as_str());
        c.what(app)
    }

    /// Raccourcis personnels réécrits.
    fn set_custom(&mut self, list: Vec<Custom>) {
        self.settings.key_custom = Some(list);
    }

    /// Active ou désactive un raccourci de la vue d'ensemble.
    fn keys_toggle(&mut self, r: Row, on: bool) -> Task<UiMsg> {
        if let Some(p) = self.panel.as_mut() {
            p.keys.menu = None;
            p.keys.confirm = None;
        }
        let what = self.row_label(&r);
        match r {
            Row::File(n, c) => {
                let (edit, done) = match on {
                    true => (crate::binds_file::Edit::Enable, enabled_text(&what, n)),
                    false => (crate::binds_file::Edit::Disable, disabled_text(&what, n)),
                };
                self.bind_edit(None, n, c, edit, done)
            }
            Row::Hyprdesk(i) => {
                self.set_key(i, if on { None } else { Some(String::new()) });
                self.keys_notice(crate::tr!(
                    "« {w} » {s}.",
                    w = what,
                    s = crate::i18n::tr(if on { "réactivé" } else { "désactivé" })
                ));
                self.commit()
            }
            Row::Essential(id) => {
                self.set_essential(id, on);
                self.keys_notice(crate::tr!(
                    "« {w} » {s}.",
                    w = what,
                    s = crate::i18n::tr(if on { "réactivé" } else { "désactivé" })
                ));
                self.commit()
            }
            Row::Custom(i) => {
                let mut list = self.cfg.general.keys.custom.clone();
                let Some(c) = list.get_mut(i) else {
                    return Task::none();
                };
                // Rétabli sur une combinaison prise depuis : refusé.
                if on && let Some(h) = ck::holder(&self.cfg.general.keys, &c.combo, Some(i)) {
                    self.keys_error(crate::tr!(
                        "{k} sert déjà à « {h} » : modifiez la combinaison de « {w} ».",
                        k = pretty(&c.combo),
                        h = h,
                        w = what
                    ));
                    return Task::none();
                }
                c.off = !on;
                self.set_custom(list);
                self.keys_notice(crate::tr!(
                    "« {w} » {s}.",
                    w = what,
                    s = crate::i18n::tr(if on { "réactivé" } else { "désactivé" })
                ));
                self.commit()
            }
        }
    }

    fn keys_error(&mut self, text: String) {
        if let Some(p) = self.panel.as_mut() {
            p.keys.notice = Some(Notice {
                text,
                error: true,
                undo: None,
            });
        }
    }

    fn keys_notice(&mut self, text: String) {
        if let Some(p) = self.panel.as_mut() {
            p.keys.notice = Some(Notice {
                text,
                error: false,
                undo: None,
            });
        }
    }

    pub(in crate::ui) fn keys_page(&self) -> Element<'_, UiMsg> {
        if self.on_subtab(INFO.id, "hyprdesk") {
            return self.hyprdesk_keys_section();
        }
        if self.on_subtab(INFO.id, "essentiels") {
            return self.essentials_section();
        }
        self.keys_overview()
    }

    /// Bouton « Capturer » : la prochaine combinaison pressée.
    pub(in crate::ui) fn capture_button<'a>(&self, t: Target) -> Element<'a, UiMsg> {
        // Pas pendant une capture (HIG ENT-01) : Entrée, qui peut en être la
        // touche, la relancerait.
        let capturing = self
            .panel
            .as_ref()
            .is_some_and(|p| p.keys.capture.is_some());
        self.focusable_when(
            button(
                text(crate::i18n::tr("Capturer"))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0)),
            )
            .padding([4, 10])
            .style(button::secondary)
            .on_press(wrap(Msg::Capture(t))),
            !capturing,
        )
    }

    /// Bouton « Par défaut », avec la valeur rendue.
    fn reset_button<'a>(&self, t: Target, default: String) -> Element<'a, UiMsg> {
        let label = if default.trim().is_empty() {
            crate::i18n::tr("Par défaut (aucun)").to_string()
        } else {
            crate::tr!("Par défaut ({k})", k = pretty(&default))
        };
        self.focusable(
            button(
                text(label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0)),
            )
            .padding([4, 10])
            .style(button::text)
            .on_press(wrap(Msg::Reset(t))),
        )
    }

    /// Capture en cours : la consigne, l'erreur éventuelle, « Annuler ».
    pub(in crate::ui) fn capture_prompt<'a>(&self) -> Element<'a, UiMsg> {
        let g = &self.cfg.general;
        let accent = color(g.theme.accent, 1.0);
        let warn = crate::ui::tone::warning();
        let mut col = column![
            text(crate::i18n::tr(
                "Appuyez sur la combinaison voulue… (Échap : annuler)"
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(13.0))
            .color(accent),
        ]
        .spacing(4);
        if let Some(e) = self.panel.as_ref().and_then(|p| p.keys.key_error.clone()) {
            col = col.push(
                text(e)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn),
            );
        }
        row![
            container(col)
                .padding([6, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    border: Border::default().rounded(6).width(1).color(accent),
                    ..Default::default()
                }),
            self.focusable(
                button(
                    text(crate::i18n::tr("Annuler"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                )
                .padding([4, 10])
                .style(button::secondary)
                .on_press(wrap(Msg::CaptureCancel))
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// Fin de capture : Hyprland retrouve sa submap (celle du bureau s'il
    /// est affiché).
    pub(in crate::ui) fn keys_capture_end(&mut self) -> Task<UiMsg> {
        if let Some(p) = self.panel.as_mut() {
            p.keys.capture = None;
        }
        let back = self.in_submap.then_some(crate::hypr::SUBMAP);
        submap_task(back)
    }

    /// Combinaison capturée : enregistrée pour sa cible.
    fn keys_apply(&mut self, t: Target, combo: String) -> Task<UiMsg> {
        match t {
            Target::New => self.draft_combo(combo),
            Target::Application(app, id) => super::input::régler_application(
                app,
                id,
                crate::portal_raccourcis::Réglage::Touche(combo),
            ),
            Target::Hyprdesk(i) => {
                if let Some(p) = self.panel.as_mut()
                    && let Some(slot) = p.keys.keys.get_mut(i)
                {
                    *slot = combo;
                }
                self.keys_update(Msg::KeySubmit(i))
            }
            Target::Essential(slot) => {
                let default = self
                    .key_report
                    .essentials
                    .iter()
                    .find(|l| l.slot == slot)
                    .map(|l| l.default.clone());
                let mut map = self.cfg.general.keys.essential_keys.clone();
                if default.as_deref() == Some(combo.as_str()) {
                    map.remove(&slot);
                } else {
                    map.insert(slot, combo);
                }
                self.settings.key_essential_keys = Some(map);
                self.commit()
            }
            Target::Bind(n, c) => {
                // Déjà la combinaison d'un autre raccourci actif : on demande.
                let clash = self
                    .key_report
                    .hyprland
                    .iter()
                    .filter(|l| l.outside || l.desktop)
                    .filter(|l| l.bind.as_ref() != Some(&c))
                    .find(|l| same_text(&l.combo, &combo))
                    .map(|l| {
                        let s = self.shown_active(l);
                        (s.row, s.what, s.origin, s.hyprdesk)
                    });
                if let Some((other, what, origin, hyprdesk)) = clash {
                    if let Some(p) = self.panel.as_mut() {
                        p.keys.clash = Some(Clash {
                            target: Target::Bind(n, c),
                            combo,
                            other,
                            what,
                            origin,
                            hyprdesk,
                        });
                    }
                    return Task::none();
                }
                let what = self.row_label(&Row::File(n, c.clone()));
                let done = crate::tr!("« {w} » : {k}.", w = what, k = pretty(&combo));
                self.bind_edit(None, n, c, crate::binds_file::Edit::Rebind(combo), done)
            }
        }
    }

    /// Qui tient déjà `combo`, d'après le relevé de Hyprland (une ligne de
    /// binds.lua ou de hyprland.lua, un raccourci de hyprdesk, un essentiel,
    /// un raccourci d'application), sinon d'après la configuration (pas
    /// encore posé) : le raccourci à désactiver, s'il se désactive d'ici, ce
    /// qu'il fait, son origine, et s'il est à hyprdesk.
    fn holder_of(
        &self,
        combo: &str,
        except: Option<usize>,
    ) -> Option<(Option<Row>, String, String, bool)> {
        let keys = &self.cfg.general.keys;
        let own = except.and_then(|i| keys.custom.get(i));
        if let Some(l) = self
            .key_report
            .hyprland
            .iter()
            .filter(|l| l.outside || l.desktop)
            .filter(|l| {
                !(l.what.starts_with(ck::MARK)
                    && own.is_some_and(|o| same_text(&o.combo, &l.combo)))
            })
            .find(|l| same_text(&l.combo, combo))
        {
            let s = self.shown_active(l);
            return Some((s.row, s.what, s.origin, s.hyprdesk));
        }
        let what = ck::holder(keys, combo, except)?;
        let row = crate::keymap::actions(keys)
            .into_iter()
            .find(|a| same_text(&a.combo, combo))
            .and_then(|a| key_index(a.key))
            .map(Row::Hyprdesk)
            .or_else(|| {
                keys.custom
                    .iter()
                    .enumerate()
                    .find(|(i, c)| Some(*i) != except && !c.off && same_text(&c.combo, combo))
                    .map(|(i, _)| Row::Custom(i))
            });
        Some((row, what, crate::i18n::tr("hyprdesk").to_string(), true))
    }

    /// Combinaison capturée pour le raccourci personnel en cours : prise,
    /// ou le conflit posé en question (« Remplacer » ou « Annuler »).
    fn draft_combo(&mut self, combo: String) -> Task<UiMsg> {
        let except = self
            .panel
            .as_ref()
            .and_then(|p| p.keys.draft.as_ref())
            .and_then(|d| d.editing);
        let clash = self.holder_of(&combo, except);
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let Some(d) = p.keys.draft.as_mut() else {
            return Task::none();
        };
        d.error = None;
        match clash {
            Some((other, what, origin, hyprdesk)) => {
                p.keys.clash = Some(Clash {
                    target: Target::New,
                    combo,
                    other,
                    what,
                    origin,
                    hyprdesk,
                });
            }
            None => {
                d.combo = combo;
                d.replace = None;
                p.keys.clash = None;
            }
        }
        Task::none()
    }

    /// Enregistre le raccourci personnel en cours (MLG-445) : dans la
    /// configuration de hyprdesk (`keys.custom`), après avoir désactivé ce
    /// qu'il remplace.
    fn draft_save(&mut self) -> Task<UiMsg> {
        let Some(d) = self.panel.as_ref().and_then(|p| p.keys.draft.clone()) else {
            return Task::none();
        };
        let c = d.custom();
        let fail = |app: &mut App, e: String| {
            if let Some(d) = app.panel.as_mut().and_then(|p| p.keys.draft.as_mut()) {
                d.error = Some(e);
            }
            Task::none()
        };
        if d.combo.trim().is_empty() {
            return fail(
                self,
                crate::i18n::tr("Capturez d'abord la combinaison.").to_string(),
            );
        }
        if let Err(e) = c.check() {
            return fail(self, e);
        }
        // Pris entre-temps, sans « Remplacer » accepté.
        if d.replace.is_none()
            && let Some((_, what, _, _)) = self.holder_of(&c.combo, d.editing)
        {
            return fail(
                self,
                crate::tr!(
                    "{k} sert déjà à « {w} » : capturez une autre combinaison.",
                    k = pretty(&c.combo),
                    w = what
                ),
            );
        }
        let mut list = ck::upsert(&self.cfg.general.keys.custom, c.clone(), d.editing);
        let what = self.custom_what(&c);
        let mut tasks = Vec::new();
        match d.replace.clone().flatten() {
            Some(Row::File(n, oc)) => {
                let done = disabled_text(&self.row_label(&Row::File(n, oc.clone())), n);
                tasks.push(self.bind_edit(None, n, oc, crate::binds_file::Edit::Disable, done));
            }
            Some(Row::Hyprdesk(i)) => self.set_key(i, Some(String::new())),
            Some(Row::Essential(id)) => self.set_essential(id, false),
            Some(Row::Custom(j)) => {
                if let Some(o) = list.get_mut(j) {
                    o.off = true;
                }
            }
            // Une ligne de Hyprland ailleurs que dans binds.lua : hyprdesk la
            // prend (déliée avant de poser la sienne, rendue s'il la lâche).
            None if d.replace.is_some() => {
                let mut take = self.cfg.general.keys.take.clone();
                if !take.iter().any(|t| same_text(t, &c.combo)) {
                    take.push(c.combo.clone());
                }
                self.settings.key_take = Some(take);
            }
            None => {}
        }
        self.set_custom(list);
        if let Some(p) = self.panel.as_mut() {
            p.keys.draft = None;
            p.keys.notice = Some(Notice {
                text: crate::tr!(
                    "Raccourci personnel enregistré : {k} → {w}.",
                    k = pretty(&c.combo),
                    w = what
                ),
                error: false,
                undo: None,
            });
        }
        tasks.push(self.commit());
        Task::batch(tasks)
    }

    /// Pastille d'une combinaison.
    fn key_chip<'a>(&self, s: String, c: Color) -> Element<'a, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        container(
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c),
        )
        .padding([2, 8])
        .style(move |_| container::Style {
            background: Some(Color { a: 0.08, ..fg }.into()),
            border: Border::default()
                .rounded(6)
                .width(1)
                .color(Color { a: 0.25, ..c }),
            ..Default::default()
        })
        .into()
    }

    /// Une ligne de la vue d'ensemble, avec ce qu'on peut y faire (MLG-116).
    fn shown_active(&self, l: &crate::essentials::Listed) -> Shown {
        let g = &self.cfg.general;
        let mut s = Shown {
            row: None,
            combo: l.combo.clone(),
            what: crate::i18n::tr(&l.what).to_string(),
            origin: String::new(),
            on: true,
            hyprdesk: l.origin == Origin::Hyprdesk,
            capture: None,
            deletable: false,
            note: None,
        };
        match &l.origin {
            Origin::HyprlandLua(Some((f, n))) => {
                use crate::declarations::raccourcis::{FICHIER, ORIGINE};
                s.origin = match f.as_str() {
                    FICHIER | ORIGINE => f.clone(),
                    _ => format!("{f}:{n}"),
                };
                if let Some(c) = &l.bind {
                    if f == ORIGINE {
                        // Il se coupe et se rétablit, sans plus.
                        s.row = Some(Row::File(*n, c.clone()));
                    } else if crate::binds_file::tenu(f) {
                        s.row = Some(Row::File(*n, c.clone()));
                        s.capture = Some(Target::Bind(*n, c.clone()));
                        s.deletable = true;
                    } else {
                        s.note = Some(crate::tr!(
                            "Dans {f} : hyprdesk n'y touche pas.",
                            f = f.as_str()
                        ));
                    }
                }
            }
            Origin::HyprlandLua(None) => {
                s.origin = crate::i18n::tr("hyprland.lua").to_string();
            }
            Origin::Hyprdesk => {
                // Raccourci personnel (MLG-445) : sa ligne de la configuration.
                if l.what.starts_with(ck::MARK) {
                    s.origin = crate::i18n::tr("personnel").to_string();
                    if let Some(i) = ck::find(&g.keys.custom, &l.combo) {
                        s.what = self.custom_what(&g.keys.custom[i]);
                        s.row = Some(Row::Custom(i));
                        s.deletable = true;
                    }
                } else if let Some(e) = CATALOGUE.iter().find(|e| l.what.starts_with(e.label)) {
                    s.origin = crate::i18n::tr("essentiel (hyprdesk)").to_string();
                    if g.keys.essentials {
                        s.row = Some(Row::Essential(e.id));
                    }
                    s.capture = self
                        .key_report
                        .essentials
                        .iter()
                        .find(|x| {
                            x.id == e.id
                                && !x.slot.is_empty()
                                && same_text(&pretty(&x.combo), &l.combo)
                        })
                        .map(|x| Target::Essential(x.slot.clone()));
                } else {
                    s.origin = crate::i18n::tr("hyprdesk").to_string();
                    let slot = crate::keymap::actions(&g.keys)
                        .into_iter()
                        .find(|a| same_text(&a.combo, &l.combo))
                        .and_then(|a| key_index(a.key))
                        .filter(|i| !key_value(&g.keys, *i).trim().is_empty());
                    if let Some(i) = slot {
                        s.row = Some(Row::Hyprdesk(i));
                        s.capture = Some(Target::Hyprdesk(i));
                    }
                }
            }
        }
        s
    }

    /// Raccourcis désactivés : dans binds.lua, de hyprdesk (combinaison
    /// vidée), essentiels coupés.
    fn shown_disabled(&self) -> Vec<Shown> {
        let g = &self.cfg.general;
        let mut out = Vec::new();
        let Some(p) = &self.panel else {
            return out;
        };
        for d in &p.keys.disabled {
            let m = crate::hypr::modmask_name(d.combo.0 as u64);
            let combo = if m.is_empty() {
                d.combo.1.clone()
            } else {
                format!("{m} + {}", d.combo.1)
            };
            out.push(Shown {
                row: Some(Row::File(d.line, d.combo.clone())),
                combo: pretty(&combo),
                what: d.what.clone(),
                origin: match crate::declarations::ici() {
                    true => crate::declarations::raccourcis::FICHIER.to_string(),
                    false => format!("{}:{}", crate::binds_file::FILE, d.line),
                },
                on: false,
                hyprdesk: false,
                capture: None,
                deletable: true,
                note: None,
            });
        }
        for (i, label) in KEY_LABELS {
            let def = default_key(*i);
            if key_value(&g.keys, *i).trim().is_empty() && !def.is_empty() {
                out.push(Shown {
                    row: Some(Row::Hyprdesk(*i)),
                    combo: pretty(&def),
                    what: crate::i18n::tr(label).to_string(),
                    origin: crate::i18n::tr("hyprdesk").to_string(),
                    on: false,
                    hyprdesk: true,
                    capture: None,
                    deletable: false,
                    note: None,
                });
            }
        }
        if g.keys.essentials {
            for e in CATALOGUE
                .iter()
                .filter(|e| g.keys.essentials_off.iter().any(|o| o == e.id))
            {
                let combo = self
                    .key_report
                    .essentials
                    .iter()
                    .find(|l| l.id == e.id)
                    .map(|l| pretty(&l.combo))
                    .unwrap_or_default();
                out.push(Shown {
                    row: Some(Row::Essential(e.id)),
                    combo,
                    what: crate::i18n::tr(e.label).to_string(),
                    origin: crate::i18n::tr("essentiel (hyprdesk)").to_string(),
                    on: false,
                    hyprdesk: true,
                    capture: None,
                    deletable: false,
                    note: None,
                });
            }
        }
        out
    }

    /// Une ligne : interrupteur, combinaison, action, origine, Capturer,
    /// Actions ; dessous, le sous-menu, la confirmation ou la capture.
    fn bind_row<'a>(&'a self, s: Shown) -> Element<'a, UiMsg> {
        let Some(p) = &self.panel else {
            return Space::new().into();
        };
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = color(g.theme.accent, 1.0);
        let warn = crate::ui::tone::warning();
        let chip_color = if !s.on {
            dim
        } else if s.hyprdesk {
            accent
        } else {
            fg
        };
        let toggle_row = s.row.clone();
        let switch = self.focusable_when(
            self.toggle(s.on)
                .named(&s.what)
                .on_toggle_maybe(toggle_row.map(|r| move |v| wrap(Msg::Toggle(r.clone(), v)))),
            s.row.is_some(),
        );
        let chip: Element<'a, UiMsg> = match &s.capture {
            // Pas pendant une capture : la touche capturée la relancerait.
            Some(t) => self.focusable_when(
                button(self.key_chip(s.combo.clone(), chip_color))
                    .padding(0)
                    .style(button::text)
                    .on_press(wrap(Msg::Capture(t.clone()))),
                !self
                    .panel
                    .as_ref()
                    .is_some_and(|p| p.keys.capture.is_some()),
            ),
            None => self.key_chip(s.combo.clone(), chip_color),
        };
        let mut what = column![
            text(s.what.clone())
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .color(if s.on { fg } else { dim }),
        ]
        .spacing(2);
        if !s.on {
            what = what.push(
                text(Etat::Inactive.libelle())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(11.0))
                    .color(warn),
            );
        }
        let mut line = row![
            switch,
            container(chip).width(Length::FillPortion(4)),
            container(what).width(Length::FillPortion(6)),
            text(s.origin.clone())
                .font(self.font)
                .size(crate::ui::tokens::ts(11.0))
                .color(dim)
                .width(Length::FillPortion(3)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(t) = &s.capture {
            line = line.push(self.capture_button(t.clone()));
        }
        // Raccourci personnel (MLG-445) : tout se change dans son éditeur.
        if let Some(Row::Custom(i)) = s.row {
            line = line.push(
                self.focusable(
                    button(
                        text(crate::i18n::tr("Modifier"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(wrap(Msg::Edit(i))),
                ),
            );
        }
        let menu_open = s.row.is_some() && p.keys.menu == s.row;
        if let Some(r) = &s.row {
            line = line.push(
                self.focusable(
                    button(
                        text(crate::i18n::tr(if menu_open {
                            "Fermer"
                        } else {
                            "Actions"
                        }))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(if menu_open {
                        button::primary
                    } else {
                        button::text
                    })
                    .on_press(wrap(Msg::Menu((!menu_open).then(|| r.clone())))),
                ),
            );
        }
        let mut col = column![line].spacing(8);
        let capturing = s
            .capture
            .as_ref()
            .is_some_and(|t| p.keys.capture.as_ref() == Some(t));
        if capturing {
            col = col.push(self.capture_prompt());
        }
        if let Some(c) = &p.keys.clash
            && s.capture.as_ref() == Some(&c.target)
        {
            col =
                col.push(
                    row![
                    text(crate::tr!(
                        "{k} sert déjà à « {w} » ({o}). Le remplacer désactive ce raccourci-là.",
                        k = pretty(&c.combo),
                        w = c.what.as_str(),
                        o = c.origin.as_str()
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn)
                    .width(Length::Fill),
                    self.focusable(button(
                        text(crate::i18n::tr("Remplacer"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                    )
                    .padding([4, 10])
                    .style(button::primary)
                    .on_press(wrap(Msg::ClashReplace))),
                    self.focusable(button(
                        text(crate::i18n::tr("Annuler"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(wrap(Msg::ClashCancel))),
                ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
        }
        if menu_open && let Some(r) = &s.row {
            let mut m = row![].spacing(8).align_y(Alignment::Center);
            if let Some(t) = &s.capture {
                m = m.push(
                    self.focusable_when(
                        button(
                            text(crate::i18n::tr("Capturer une combinaison"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Capture(t.clone()))),
                        !self
                            .panel
                            .as_ref()
                            .is_some_and(|p| p.keys.capture.is_some()),
                    ),
                );
            }
            m = m.push(
                self.focusable(
                    button(
                        text(crate::i18n::tr(if s.on {
                            "Désactiver"
                        } else {
                            "Activer"
                        }))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(wrap(Msg::Toggle(r.clone(), !s.on))),
                ),
            );
            if s.deletable {
                m = m.push(
                    self.focusable(
                        button(
                            text(crate::i18n::tr("Supprimer…"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::danger)
                        .on_press(wrap(Msg::AskDelete(Some(r.clone())))),
                    ),
                );
            } else {
                let raison = match s.origin == crate::declarations::raccourcis::ORIGINE {
                    true => {
                        "Ce raccourci est celui de Kinesis : il se coupe, il ne se supprime pas."
                    }
                    false => {
                        "Posé par hyprdesk, pas dans binds.lua : on le désactive au lieu de le supprimer."
                    }
                };
                m = m.push(
                    text(crate::i18n::tr(raison))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(11.0))
                        .color(dim)
                        .width(Length::Fill),
                );
            }
            col = col.push(container(m).padding([0, 52]));
        }
        if s.row.is_some() && p.keys.confirm == s.row {
            let question = match &s.row {
                Some(Row::File(..)) if crate::declarations::ici() => crate::tr!(
                    "Supprimer « {w} » ({k}). « Annuler » le remet ensuite.",
                    w = s.what.as_str(),
                    k = s.combo.as_str()
                ),
                Some(Row::File(n, _)) => crate::tr!(
                    "Supprimer « {w} » ({k}) : la ligne {n} de binds.lua est retirée et Hyprland délie la touche. « Annuler » la remet ensuite.",
                    w = s.what.as_str(),
                    k = s.combo.as_str(),
                    n = n
                ),
                Some(Row::Custom(_)) => crate::tr!(
                    "Supprimer le raccourci personnel « {w} » ({k}) : il est retiré de la configuration de hyprdesk et la touche est libérée.",
                    w = s.what.as_str(),
                    k = s.combo.as_str()
                ),
                _ => return col.into(),
            };
            let r = s.row.clone().unwrap_or(Row::Hyprdesk(0));
            let mut c = row![
                text(question)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .width(Length::Fill),
                self.focusable(
                    button(
                        text(crate::i18n::tr(if matches!(r, Row::Custom(_)) {
                            "Supprimer"
                        } else {
                            "Supprimer la ligne"
                        }))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                    )
                    .padding([4, 10])
                    .style(button::danger)
                    .on_press(wrap(Msg::Delete(r.clone())))
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if s.on {
                c = c.push(
                    self.focusable(
                        button(
                            text(crate::i18n::tr("Désactiver le raccourci"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Toggle(r, false))),
                    ),
                );
            }
            c = c.push(
                self.focusable(
                    button(
                        text(crate::i18n::tr("Annuler"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::text)
                    .on_press(wrap(Msg::AskDelete(None))),
                ),
            );
            col = col.push(container(c).padding([8, 12]).style(move |_| {
                container::Style {
                    border: Border::default()
                        .rounded(8)
                        .width(1)
                        .color(crate::ui::tone::danger()),
                    ..Default::default()
                }
            }));
        }
        if let Some(n) = &s.note
            && (menu_open || matches!(s.row, Some(Row::Custom(_))))
        {
            col = col.push(
                text(n.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(11.0))
                    .color(if matches!(s.row, Some(Row::Custom(_))) {
                        warn
                    } else {
                        dim
                    }),
            );
        }
        col.into()
    }

    /// Les raccourcis personnels (MLG-445), tirés de la configuration :
    /// posés, désactivés ou en conflit.
    fn shown_custom(&self) -> Vec<Shown> {
        let keys = &self.cfg.general.keys;
        keys.custom
            .iter()
            .enumerate()
            .map(|(i, c)| Shown {
                row: Some(Row::Custom(i)),
                combo: pretty(&c.combo),
                what: self.custom_what(c),
                origin: crate::i18n::tr("personnel").to_string(),
                on: !c.off,
                hyprdesk: true,
                capture: None,
                deletable: true,
                note: (!c.off)
                    .then(|| self.key_report.custom_issue(keys, i))
                    .flatten(),
            })
            .collect()
    }

    /// « Ajouter un raccourci », en tête de la page (MLG-445).
    pub(in crate::ui) fn add_key_bar(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let open = self.panel.as_ref().is_some_and(|p| p.keys.draft.is_some());
        row![
            self.focusable_when(
                button(
                    text("Ajouter un raccourci")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0)),
                )
                .padding([6, 14])
                .style(button::primary)
                .on_press(wrap(Msg::Add)),
                !open,
            ),
            text("Une combinaison à vous : ouvrir une application, lancer une commande, ouvrir un fichier, un dossier ou une adresse, ou une action de hyprdesk. Tenu par hyprdesk, à part des raccourcis du compositeur.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
                .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    }

    /// Conflit d'une combinaison capturée : « Remplacer » ou « Annuler ».
    fn clash_line<'a>(&self, c: &Clash) -> Element<'a, UiMsg> {
        let warn = crate::ui::tone::warning();
        let stuck = c.hyprdesk && c.other.is_none();
        let say = if stuck {
            crate::tr!(
                "{k} sert déjà à « {w} » ({o}), qui ne se désactive pas d'ici : capturez une autre combinaison.",
                k = pretty(&c.combo),
                w = c.what.as_str(),
                o = c.origin.as_str()
            )
        } else if c.other.is_none() {
            crate::tr!(
                "{k} sert déjà à « {w} » ({o}). Le remplacer : hyprdesk prend la touche à Hyprland (keys.take), la ligne reste dans son fichier.",
                k = pretty(&c.combo),
                w = c.what.as_str(),
                o = c.origin.as_str()
            )
        } else {
            crate::tr!(
                "{k} sert déjà à « {w} » ({o}). Le remplacer désactive ce raccourci-là.",
                k = pretty(&c.combo),
                w = c.what.as_str(),
                o = c.origin.as_str()
            )
        };
        let mut r = row![
            text(say)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(warn)
                .width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if !stuck {
            r = r.push(
                self.focusable(
                    button(
                        text(crate::i18n::tr("Remplacer"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::primary)
                    .on_press(wrap(Msg::ClashReplace)),
                ),
            );
        }
        r.push(
            self.focusable(
                button(
                    text(crate::i18n::tr("Annuler"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 10])
                .style(button::secondary)
                .on_press(wrap(Msg::ClashCancel)),
            ),
        )
        .into()
    }

    /// Éditeur d'un raccourci personnel (MLG-445) : la combinaison (capturée),
    /// ce qu'il fait, sa cible ; « Enregistrer » ou « Annuler ».
    fn custom_editor(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return Space::new().into();
        };
        let Some(d) = &p.keys.draft else {
            return Space::new().into();
        };
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = color(g.theme.accent, 1.0);
        let warn = crate::ui::tone::warning();
        let font = self.font;
        let small = move |s: String, c: Color| {
            text(s)
                .font(font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
        };
        let choice = |label: String, on: bool, m: Msg| {
            self.focusable(
                button(text(label).font(font).size(crate::ui::tokens::ts(12.0)))
                    .padding([4, 10])
                    .style(if on {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .on_press(wrap(m)),
            )
        };
        let label_w = Length::Fixed(130.0);
        let mut col = column![
            text(crate::i18n::tr(if d.editing.is_some() {
                "Modifier le raccourci personnel"
            } else {
                "Nouveau raccourci personnel"
            }))
            .font(font)
            .size(crate::ui::tokens::ts(13.0))
            .color(accent),
        ]
        .spacing(10);
        // 1. La combinaison.
        let combo: Element<'_, UiMsg> = if d.combo.is_empty() {
            small(crate::i18n::tr("aucune").to_string(), dim).into()
        } else {
            self.key_chip(pretty(&d.combo), accent)
        };
        col = col.push(
            row![
                small(crate::i18n::tr("Combinaison").to_string(), fg).width(label_w),
                combo,
                self.capture_button(Target::New),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        if p.keys.capture == Some(Target::New) {
            col = col.push(self.capture_prompt());
        }
        if let Some(c) = &p.keys.clash
            && c.target == Target::New
        {
            col = col.push(self.clash_line(c));
        }
        if d.replace.is_some() {
            col = col.push(small(
                crate::i18n::tr("Remplacement accepté : appliqué à l'enregistrement.").to_string(),
                dim,
            ));
        }
        // 2. Ce qu'il fait.
        let kinds = ck::Kind::ALL.iter().fold(row![].spacing(6), |r, k| {
            r.push(choice(
                crate::i18n::tr(k.label()).to_string(),
                d.kind == *k,
                Msg::DraftKind(*k),
            ))
        });
        col = col.push(
            row![
                small(crate::i18n::tr("Action").to_string(), fg).width(label_w),
                kinds.wrap(),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        // 3. Sa cible.
        let target: Element<'_, UiMsg> = match d.kind {
            ck::Kind::App => {
                let mut c = column![
                    text_input(
                        crate::i18n::tr("Chercher une application : nom, mot-clé, commande…"),
                        &d.query
                    )
                    .font(font)
                    .on_input(|v| wrap(Msg::DraftQuery(v)))
                    .padding(8),
                ]
                .spacing(6);
                if let Some(a) = self.apps.iter().find(|a| a.id == d.app) {
                    c = c.push(small(
                        crate::tr!(
                            "Choisie : {n} ({id})",
                            n = a.name.as_str(),
                            id = a.id.as_str()
                        ),
                        accent,
                    ));
                }
                let q = d.query.trim();
                if !q.is_empty() {
                    let found = self.search_rank_in(q, None, 6);
                    if found.is_empty() {
                        c = c.push(small(
                            crate::i18n::tr("Aucune application ne correspond.").to_string(),
                            dim,
                        ));
                    }
                    for i in found {
                        let a = &self.apps[i];
                        let mut l = column![
                            text(a.name.clone())
                                .font(font)
                                .size(crate::ui::tokens::ts(12.0)),
                        ];
                        if let Some(by) = self.app_found_by(i, q) {
                            l = l.push(
                                text(by)
                                    .font(font)
                                    .size(crate::ui::tokens::ts(11.0))
                                    .color(dim),
                            );
                        }
                        c = c.push(
                            self.focusable(
                                button(l)
                                    .padding([4, 10])
                                    .width(Length::Fill)
                                    .style(if a.id == d.app {
                                        button::primary
                                    } else {
                                        button::text
                                    })
                                    .on_press(wrap(Msg::DraftTarget(a.id.clone()))),
                            ),
                        );
                    }
                }
                c.into()
            }
            ck::Kind::Command => {
                text_input(crate::i18n::tr("Commande, ex. kitty -e htop"), &d.command)
                    .font(font)
                    .on_input(|v| wrap(Msg::DraftTarget(v)))
                    .on_submit(wrap(Msg::DraftSave))
                    .padding(8)
                    .into()
            }
            ck::Kind::Open => column![
                text_input(
                    crate::i18n::tr("~/Documents, ~/notes.md ou https://…"),
                    &d.open
                )
                .font(font)
                .on_input(|v| wrap(Msg::DraftTarget(v)))
                .on_submit(wrap(Msg::DraftSave))
                .padding(8),
                small(
                    crate::i18n::tr("Ouvert par l'application par défaut de son type (xdg-open).")
                        .to_string(),
                    dim
                ),
            ]
            .spacing(4)
            .into(),
            ck::Kind::Hyprdesk => ck::ACTIONS
                .iter()
                .fold(row![].spacing(6), |r, a| {
                    r.push(choice(
                        crate::i18n::tr(a.label).to_string(),
                        d.action == a.args,
                        Msg::DraftTarget(a.args.to_string()),
                    ))
                })
                .wrap()
                .into(),
        };
        col = col.push(
            row![
                small(crate::i18n::tr(d.kind.label()).to_string(), fg).width(label_w),
                container(target).width(Length::Fill),
            ]
            .spacing(10),
        );
        if let Some(e) = &d.error {
            col = col.push(small(e.clone(), warn));
        }
        let ready = !d.combo.is_empty() && d.custom().check().is_ok();
        col = col.push(
            row![
                Space::new().width(label_w),
                self.focusable_when(
                    button(
                        text(crate::i18n::tr("Enregistrer"))
                            .font(font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 12])
                    .style(button::primary)
                    .on_press_maybe(ready.then(|| wrap(Msg::DraftSave))),
                    ready,
                ),
                self.focusable(
                    button(
                        text(crate::i18n::tr("Annuler"))
                            .font(font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 12])
                    .style(button::secondary)
                    .on_press(wrap(Msg::DraftCancel)),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        container(col)
            .padding([12, 14])
            .style(move |_| container::Style {
                border: Border::default().rounded(10).width(1).color(accent),
                ..Default::default()
            })
            .into()
    }

    /// Vue d'ensemble : les raccourcis actifs dans un mode, par rubrique,
    /// puis les désactivés ; chacun s'active, se désactive, se capture, et
    /// se supprime s'il est dans binds.lua (MLG-116).
    fn keys_overview(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return Space::new().into();
        };
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let desktop = p.keys.desktop_view;
        let mode = |label: &'static str, on: bool, v: bool| {
            self.focusable(
                button(
                    text(crate::i18n::tr(label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0)),
                )
                .padding([6, 14])
                .style(if on {
                    button::primary
                } else {
                    button::secondary
                })
                .on_press(wrap(Msg::View(v))),
            )
        };
        let mut col = column![
            self.section("Vue d'ensemble"),
            text(crate::i18n::tr(match crate::declarations::ici() {
                true => "Les raccourcis actifs en ce moment : ceux de Kinesis, ceux que vous lui avez déclarés, et ceux que pose hyprdesk. Chacun s'active ou se désactive. « Capturer » change la combinaison ; ceux de Kinesis ne changent pas de touches.",
                false => "Les raccourcis actifs en ce moment, lus dans Hyprland : ceux de binds.lua (avec leur ligne) et ceux que pose hyprdesk. Chacun s'active ou se désactive ; « Capturer » change sa combinaison ; « Actions » propose aussi de supprimer une ligne de binds.lua. Désactiver garde la ligne, mise en commentaire ; hyprland.lua n'est jamais touché.",
            }))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            self.add_key_bar(),
        ]
        .spacing(10);
        if p.keys.draft.is_some() {
            col = col.push(self.custom_editor());
        }
        col = col.push(
            row![
                mode(
                    "Hors plein bureau (no-desktop, launcher-only)",
                    !desktop,
                    false
                ),
                mode("Bureau affiché (full-desktop)", desktop, true),
            ]
            .spacing(8),
        );
        // Ce qui vient d'être fait, avec de quoi l'annuler.
        if let Some(n) = &p.keys.notice {
            let mut r = row![
                text(n.text.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(if n.error { warn } else { fg })
                    .width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if n.undo.is_some() {
                r = r.push(
                    self.focusable(
                        button(
                            text(crate::i18n::tr("Annuler"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Undo)),
                    ),
                );
            }
            r = r.push(
                self.focusable(
                    button(
                        text(crate::i18n::tr("Fermer"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::text)
                    .on_press(wrap(Msg::CloseNotice)),
                ),
            );
            let edge = if n.error {
                warn
            } else {
                color(g.theme.accent, 1.0)
            };
            col = col.push(
                container(r)
                    .padding([8, 12])
                    .style(move |_| container::Style {
                        border: Border::default().rounded(8).width(1).color(edge),
                        ..Default::default()
                    }),
            );
        }
        let q = p.keys.query.trim().to_lowercase();
        let hit = |s: &Shown| {
            q.is_empty()
                || format!("{} {} {}", s.combo, s.what, s.origin)
                    .to_lowercase()
                    .contains(&q)
        };
        let list = &self.key_report.hyprland;
        // Les raccourcis personnels ont leur rubrique, tirée de la
        // configuration (désactivés et en conflit compris).
        let active: Vec<(Category, Shown)> = list
            .iter()
            .filter(|l| if desktop { l.desktop } else { l.outside })
            .filter(|l| !(l.origin == Origin::Hyprdesk && l.what.starts_with(ck::MARK)))
            .map(|l| (l.category, self.shown_active(l)))
            .collect();
        let off = self.shown_disabled();
        let personal: Vec<Shown> = self.shown_custom();
        let filter = p.keys.filter;
        let tab = |label: &'static str, n: usize, f: Filter| {
            self.focusable(
                button(
                    text(crate::tr!("{l} ({n})", l = crate::i18n::tr(label), n = n))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 12])
                .style(if filter == f {
                    button::primary
                } else {
                    button::secondary
                })
                .on_press(wrap(Msg::Filter(f))),
            )
        };
        col = col.push(
            row![
                text_input(
                    crate::i18n::tr("Chercher : touche, action, fichier…"),
                    &p.keys.query
                )
                .font(self.font)
                .on_input(|v| wrap(Msg::Query(v)))
                .padding(8)
                .width(Length::Fill),
                tab(
                    "Tous",
                    active.len() + off.len() + personal.len(),
                    Filter::All
                ),
                tab(
                    "Actifs",
                    active.len() + personal.iter().filter(|s| s.on).count(),
                    Filter::On
                ),
                tab(
                    "Désactivés",
                    off.len() + personal.iter().filter(|s| !s.on).count(),
                    Filter::Off
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        if list.is_empty() {
            col = col.push(
                text("Aucun raccourci lu (Hyprland injoignable, ou relevé en cours).")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        let mut shown_any = false;
        // Raccourcis personnels (MLG-445), en tête.
        let mine: Vec<Shown> = personal
            .into_iter()
            .filter(|s| hit(s))
            .filter(|s| match filter {
                Filter::All => true,
                Filter::On => s.on,
                Filter::Off => !s.on,
            })
            .collect();
        if !mine.is_empty() {
            shown_any = true;
            col = col.push(
                text(crate::tr!(
                    "{c} ({n})",
                    c = crate::i18n::tr("Raccourcis personnels"),
                    n = mine.len()
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(fg),
            );
            for s in mine {
                col = col.push(self.bind_row(s));
            }
        }
        if filter != Filter::Off {
            for cat in Category::ALL {
                let lines: Vec<Shown> = active
                    .iter()
                    .filter(|(c, s)| *c == cat && hit(s))
                    .map(|(_, s)| s.clone())
                    .collect();
                if lines.is_empty() {
                    continue;
                }
                shown_any = true;
                col = col.push(
                    text(crate::tr!(
                        "{c} ({n})",
                        c = crate::i18n::tr(cat.label()),
                        n = lines.len()
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                );
                for s in lines {
                    col = col.push(self.bind_row(s));
                }
            }
        }
        if filter != Filter::On {
            let lines: Vec<Shown> = off.into_iter().filter(|s| hit(s)).collect();
            if !lines.is_empty() {
                shown_any = true;
                col = col.push(
                    text(crate::tr!(
                        "{c} ({n})",
                        c = crate::i18n::tr("Désactivés"),
                        n = lines.len()
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                );
                for s in lines {
                    col = col.push(self.bind_row(s));
                }
            }
        }
        if !shown_any && !list.is_empty() {
            col = col.push(
                text(crate::i18n::tr(
                    "Aucun raccourci ne correspond : effacez la recherche ou changez de filtre.",
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        }
        // Essentiels non posés : la raison est dans l'onglet voisin.
        let held = self
            .key_report
            .essentials
            .iter()
            .filter(|l| matches!(l.state, Ess::Taken { .. }))
            .count();
        if held > 0 {
            col = col.push(
                text(crate::tr!(
                    "{n} raccourci(s) essentiel(s) non posé(s), combinaison prise : onglet Fenêtres et workspaces.",
                    n = held
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        }
        col.into()
    }

    /// Essentiels de fenêtres, de workspaces et d'écrans.
    fn essentials_section(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = color(g.theme.accent, 1.0);
        let warn = crate::ui::tone::warning();
        let mut col = column![
            self.section("Fenêtres, workspaces, écrans"),
            text("hyprdesk pose ces raccourcis là où hyprland.lua n'en a pas, et seulement sur une combinaison libre : hyprland.lua n'est pas modifié. Les combinaisons suivent celles de hyprland.lua (modificateur des workspaces, touches du focus). Une combinaison prise par hyprland.lua se pose une fois prise par hyprdesk.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            self.field(
                "Poser les raccourcis essentiels",
                "keys.essentials",
                self.focusable(self.toggle(g.keys.essentials).on_toggle(|v| wrap(Msg::Essentials(v)))),
            ),
        ]
        .spacing(10);
        let report = &self.key_report.essentials;
        let p_capture = self.panel.as_ref().and_then(|p| p.keys.capture.clone());
        if report.is_empty() {
            col = col.push(
                text("Relevé en cours (ou Hyprland injoignable).")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        for group in Group::ALL {
            col = col.push(
                text(crate::i18n::tr(group.label()))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
            );
            for e in CATALOGUE.iter().filter(|e| e.group == group) {
                let lines: Vec<&Line> = report.iter().filter(|l| l.id == e.id).collect();
                let on = g.keys.essentials && !g.keys.essentials_off.iter().any(|o| o == e.id);
                let id = e.id;
                let mut head = row![
                    text(crate::i18n::tr(e.label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center);
                if e.desktop {
                    head = head.push(
                        text(crate::i18n::tr("bureau affiché aussi"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(11.0))
                            .color(dim),
                    );
                }
                head = head.push(
                    self.focusable_when(
                        self.toggle(on)
                            .named(crate::i18n::tr(e.label))
                            .on_toggle_maybe(
                                g.keys
                                    .essentials
                                    .then_some(move |v| wrap(Msg::Essential(id, v))),
                            ),
                        (g.keys
                            .essentials
                            .then_some(move |v| wrap(Msg::Essential(id, v))))
                        .is_some(),
                    ),
                );
                col = col.push(head);
                let numbered = lines.len() > 4;
                if numbered {
                    // Rangée des chiffres : regroupé par état.
                    let mut parts: Vec<String> = Vec::new();
                    let kinds: [(&str, StateTest); 4] = [
                        ("dans hyprland.lua", |s| matches!(s, Ess::Present { .. })),
                        ("posés par hyprdesk", |s| s.installs()),
                        ("combinaison prise", |s| matches!(s, Ess::Taken { .. })),
                        ("coupés", |s| matches!(s, Ess::Off)),
                    ];
                    for (label, f) in kinds {
                        let d: Vec<&str> = lines
                            .iter()
                            .filter(|l| f(&l.state))
                            .map(|l| l.detail.as_str())
                            .collect();
                        if !d.is_empty() {
                            parts.push(format!("{} : {}", crate::i18n::tr(label), ranges(&d)));
                        }
                    }
                    let combo = lines
                        .iter()
                        .find(|l| l.state.installs())
                        .map(|l| pretty(&l.combo))
                        .unwrap_or_default();
                    let mut r = row![
                        text(parts.join(" · "))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                            .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);
                    if !combo.is_empty() {
                        r = r.push(self.key_chip(crate::tr!("{c} …", c = combo), accent));
                    }
                    col = col.push(r);
                    continue;
                }
                for l in lines {
                    let (shown, c) = match &l.state {
                        Ess::Present { combo, .. } => (pretty(combo), fg),
                        Ess::Installed | Ess::TakenOver => (pretty(&l.combo), accent),
                        Ess::Taken { .. } => (pretty(&l.combo), warn),
                        Ess::Off => (pretty(&l.combo), dim),
                    };
                    let target = Target::Essential(l.slot.clone());
                    if !l.slot.is_empty() && p_capture.as_ref() == Some(&target) {
                        col = col.push(
                            row![
                                text(if l.detail.is_empty() {
                                    String::new()
                                } else {
                                    crate::i18n::tr(&l.detail).to_string()
                                })
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(dim),
                                self.capture_prompt(),
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        );
                        continue;
                    }
                    let state = l.state.describe();
                    let what = if l.detail.is_empty() {
                        state
                    } else {
                        format!("{} — {state}", crate::i18n::tr(&l.detail))
                    };
                    let mut r = row![
                        container(self.key_chip(shown, c)).width(Length::FillPortion(4)),
                        text(what)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(if matches!(&l.state, Ess::Taken { .. }) {
                                warn
                            } else {
                                dim
                            })
                            .width(Length::FillPortion(8)),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center);
                    match &l.state {
                        Ess::Taken { by, .. } if !by.starts_with("hyprdesk") => {
                            r = r.push(
                                self.focusable(
                                    button(
                                        text(crate::i18n::tr("Donner à hyprdesk"))
                                            .font(self.font)
                                            .size(crate::ui::tokens::ts(12.0)),
                                    )
                                    .padding([4, 10])
                                    .style(button::secondary)
                                    .on_press(wrap(Msg::TakeKey(l.combo.clone()))),
                                ),
                            );
                        }
                        Ess::TakenOver => {
                            r = r.push(
                                self.focusable(
                                    button(
                                        text(crate::i18n::tr("Rendre la combinaison"))
                                            .font(self.font)
                                            .size(crate::ui::tokens::ts(12.0)),
                                    )
                                    .padding([4, 10])
                                    .style(button::secondary)
                                    .on_press(wrap(Msg::ReleaseKey(l.combo.clone()))),
                                ),
                            );
                        }
                        _ => {}
                    }
                    // Réglable : capturer une autre combinaison, revenir à la déduite.
                    if !l.slot.is_empty() && !matches!(l.state, Ess::Present { .. }) {
                        r = r.push(self.capture_button(target.clone()));
                        if l.combo != l.default {
                            r = r.push(self.reset_button(target, l.default.clone()));
                        }
                    }
                    col = col.push(r);
                    if let Some(n) = &l.note {
                        col = col.push(
                            text(n.clone())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(11.0))
                                .color(warn),
                        );
                    }
                }
            }
        }
        col.into()
    }

    pub(in crate::ui) fn hyprdesk_keys_section(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return Space::new().into();
        };
        let g = &self.cfg.general;
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let key_field = |i: usize, label: &'static str, cfg_key: &'static str| {
            let target = Target::Hyprdesk(i);
            let control: Element<'_, UiMsg> = if p.keys.capture.as_ref() == Some(&target) {
                self.capture_prompt()
            } else {
                let mut r = row![
                    text_input(crate::i18n::tr("aucun"), &p.keys.keys[i])
                        .font(self.font)
                        .on_input(move |v| wrap(Msg::KeyInput(i, v)))
                        .on_submit(wrap(Msg::KeySubmit(i)))
                        .padding(8)
                        .width(260),
                    self.capture_button(target.clone()),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if p.keys.keys[i].trim() != default_key(i) {
                    r = r.push(self.reset_button(target, default_key(i)));
                }
                r.into()
            };
            self.field(label, cfg_key, control)
        };
        let mut col = column![
            self.section("Raccourcis"),
            self.add_key_bar(),
            self.key_conflicts_view(),
            key_field(
                0,
                "Changer de mode (no-desktop → launcher-only → full-desktop)",
                "keys.toggle"
            ),
            key_field(3, "launcher-only (lanceur seul)", "keys.launcher"),
            key_field(4, "no-desktop (masquer)", "keys.hide"),
            key_field(1, crate::i18n::tr("Ouvrir les réglages"), "keys.settings"),
            key_field(
                6,
                crate::i18n::tr("Lanceur d'applications (tous les modes)"),
                "keys.search"
            ),
            key_field(
                7,
                crate::i18n::tr("Fenêtres (SUPER + Tab ; avec Maj : en arrière)"),
                "keys.switch"
            ),
            key_field(
                8,
                crate::i18n::tr("Vue d'ensemble des fenêtres"),
                "keys.overview"
            ),
            key_field(
                17,
                crate::i18n::tr(crate::keymap::EXPOSE_LABEL),
                "keys.expose"
            ),
            key_field(
                18,
                crate::i18n::tr(crate::keymap::CHARACTERS_LABEL),
                "keys.characters",
            ),
            key_field(
                19,
                crate::i18n::tr(crate::keymap::FILES_LABEL),
                "keys.files",
            ),
            key_field(
                20,
                crate::i18n::tr(crate::keymap::TERMINAL_LABEL),
                "keys.terminal",
            ),
            key_field(
                21,
                crate::i18n::tr(crate::keymap::PERFMON_LABEL),
                "keys.perfmon",
            ),
            key_field(
                10,
                crate::i18n::tr("Ouvrir LYRA (assistant IA)"),
                "keys.assistant"
            ),
            key_field(5, crate::i18n::tr("Verrouiller la session"), "keys.lock"),
            text(
                "Vide : celui de hyprland.lua (SUPER + L, posé à l'installation). \
                 Réglé ici, hyprdesk le remplace."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            // La boîte de dialogue « Forcer à quitter » (HIG ENT-10).
            key_field(
                15,
                crate::i18n::tr(crate::keymap::DIALOG_LABELS[0]),
                "keys.force_quit"
            ),
            // Accès clavier complet (HIG ENT-01) : Tab atteint chaque commande.
            key_field(
                16,
                crate::i18n::tr(crate::keymap::ACCESS_LABEL),
                "keys.keyboard_access"
            ),
            text("Valider avec Entrée. Vide = aucun raccourci.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        ]
        .spacing(10);
        if let Some(e) = &p.keys.key_error {
            col = col.push(
                text(e.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn),
            );
        }
        col = col.push(
            text("Tous les raccourcis actifs, hors plein bureau et bureau affiché : onglet Vue d'ensemble.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        // Le reste est affaire de réglage fin : un seul repli (MLG-620).
        col = col.push(self.adv("Clavier vers chaque surface, suspension et sortie de secours", || column![
            key_field(9, crate::i18n::tr("Lanceur d'applications en plein bureau (vide : le même)"), "keys.search_desktop"),
            // Le clavier va à chaque surface du shell (HIG ENT-02) : aucun de
            // ces raccourcis ne referme ni ne bascule de mode.
            key_field(11, crate::i18n::tr(crate::keymap::FOCUS_LABELS[0]), "keys.focus_bar"),
            key_field(12, crate::i18n::tr(crate::keymap::FOCUS_LABELS[1]), "keys.focus_dock"),
            key_field(13, crate::i18n::tr(crate::keymap::FOCUS_LABELS[2]), "keys.focus_notifications"),
            key_field(14, crate::i18n::tr(crate::keymap::FOCUS_LABELS[3]), "keys.focus_settings"),
            crate::compositeur::actuel().greffons().then(|| self.field(
                "Vue d'ensemble par un plugin de Hyprland",
                "overview_command",
                text_input(
                    crate::i18n::tr("vide : le sélecteur de hyprdesk"),
                    p.keys
                        .overview_cmd
                        .as_deref()
                        .unwrap_or(&g.overview_command),
                )
                .font(self.font)
                .on_input(|v| wrap(Msg::OverviewCmd(v)))
                .on_submit(wrap(Msg::OverviewCmdSubmit))
                .padding(8)
                .width(260),
            )),
            self.field(
                        "Bureau affiché : suspendre les raccourcis de Hyprland",
                        "suspend_binds",
                        self.focusable(self.toggle(g.suspend_binds).on_toggle(|v| wrap(Msg::SuspendBinds(v)))),
                    ),
                    text("Les raccourcis de Hyprland n'agissent plus sur les fenêtres cachées derrière le bureau. Seuls restent actifs ceux de hyprdesk et ceux marqués { submap_universal = true } dans hyprland.lua.")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
            key_field(2, "Sortie de secours (bureau affiché)", "keys.leave"),
        ]
        .spacing(10)));
        col.into()
    }

    /// Conflits de raccourcis (`crate::keymap`) : chacun avec ses issues —
    /// hyprdesk le prend, LYRA ; puis ceux que hyprdesk a pris à hyprland.lua.
    pub(in crate::ui) fn key_conflicts_view(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let r = &self.key_report;
        let mut col = column![].spacing(10);
        if !r.issues.is_empty() {
            col = col.push(
                row![
                    text(crate::tr!(
                        "Conflits de raccourcis : {n}",
                        n = r.issues.len()
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(warn)
                    .width(Length::Fill),
                    self.lyra_button(crate::i18n::tr("Raccourcis"), crate::keymap::lyra_prompt(r)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        for i in &r.issues {
            let mut line = row![
                text(i.message())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn)
                    .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if i.holder().is_some() {
                line = line.push(
                    self.focusable(
                        button(
                            text(crate::i18n::tr("Donner à hyprdesk"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::TakeKey(i.action.combo.clone()))),
                    ),
                );
            }
            col = col.push(line);
        }
        if !r.taken.is_empty() {
            col = col.push(
                text(crate::i18n::tr("Pris à hyprland.lua par hyprdesk"))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
            );
        }
        for h in &r.taken {
            let mut line = row![
                text(crate::tr!(
                    "{k} : « {label} », à la place de {h}",
                    k = h.action.combo,
                    label = crate::i18n::tr(h.action.label),
                    h = h.holder.describe()
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            // Rendu ici seulement s'il a été pris ici (keys.take) ; le
            // lanceur unifié se règle dans Lanceur, le verrouillage plus haut.
            if g.keys
                .take
                .iter()
                .any(|t| crate::keymap::norm(t) == crate::keymap::norm(&h.action.combo))
            {
                line = line.push(
                    self.focusable(
                        button(
                            text(crate::i18n::tr("Rendre la combinaison"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::ReleaseKey(h.action.combo.clone()))),
                    ),
                );
            }
            col = col.push(line);
        }
        for h in &r.left {
            col = col.push(
                text(crate::tr!(
                    "{k} : {h} hors plein bureau, « {label} » bureau affiché (lanceur non unifié).",
                    k = h.action.combo,
                    h = h.holder.describe(),
                    label = crate::i18n::tr(h.action.label)
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        }
        col.into()
    }

    pub(in crate::ui) fn keys_update(&mut self, msg: Msg) -> Task<UiMsg> {
        let Some(panel) = self.panel.as_mut() else {
            return Task::none();
        };
        match msg {
            Msg::View(v) => {
                panel.keys.desktop_view = v;
                Task::none()
            }
            Msg::Report(r) => {
                match r {
                    Ok(r) => self.key_report = r,
                    Err(e) => tracing::warn!("{}", crate::tr!("raccourcis : {e}", e = e)),
                }
                Task::none()
            }
            Msg::Capture(t) => {
                panel.keys.capture = Some(t);
                panel.keys.capture_seq += 1;
                panel.keys.key_error = None;
                let seq = panel.keys.capture_seq;
                Task::batch([
                    submap_task(Some(crate::hypr::CAPTURE_SUBMAP)),
                    Task::perform(
                        async move {
                            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                            seq
                        },
                        |s| wrap(Msg::CaptureTimeout(s)),
                    ),
                ])
            }
            Msg::CaptureCancel => {
                panel.keys.key_error = None;
                self.keys_capture_end()
            }
            Msg::CaptureTimeout(seq) => {
                if panel.keys.capture.is_some() && panel.keys.capture_seq == seq {
                    self.keys_capture_end()
                } else {
                    Task::none()
                }
            }
            Msg::CaptureKey(key, physical, mods) => {
                let Some(target) = panel.keys.capture.clone() else {
                    return Task::none();
                };
                let plain = !(mods.logo() || mods.alt() || mods.control() || mods.shift());
                if key == Key::Named(Named::Escape) && plain {
                    panel.keys.key_error = None;
                    return self.keys_capture_end();
                }
                match combo_of(&key, &physical, mods) {
                    Ok(None) => Task::none(),
                    Err(e) => {
                        panel.keys.key_error = Some(e);
                        Task::none()
                    }
                    Ok(Some(c)) => {
                        panel.keys.key_error = None;
                        let end = self.keys_capture_end();
                        Task::batch([end, self.keys_apply(target, c)])
                    }
                }
            }
            Msg::Reset(t) => match t {
                Target::Hyprdesk(i) => {
                    if let Some(slot) = panel.keys.keys.get_mut(i) {
                        *slot = default_key(i);
                    }
                    panel.keys.key_error = None;
                    let s = &mut self.settings;
                    match i {
                        0 => s.key_toggle = None,
                        1 => s.key_settings = None,
                        2 => s.key_leave = None,
                        3 => s.key_launcher = None,
                        4 => s.key_hide = None,
                        5 => s.key_lock = None,
                        6 => s.key_search = None,
                        7 => s.key_switch = None,
                        8 => s.key_overview = None,
                        10 => s.key_assistant = None,
                        11 => s.key_focus_bar = None,
                        12 => s.key_focus_dock = None,
                        13 => s.key_focus_notifications = None,
                        14 => s.key_focus_settings = None,
                        15 => s.key_force_quit = None,
                        16 => s.key_keyboard_access = None,
                        17 => s.key_expose = None,
                        18 => s.key_characters = None,
                        19 => s.key_files = None,
                        20 => s.key_terminal = None,
                        21 => s.key_perfmon = None,
                        _ => s.key_search_desktop = None,
                    }
                    self.commit()
                }
                Target::Essential(slot) => {
                    let mut map = self.cfg.general.keys.essential_keys.clone();
                    map.remove(&slot);
                    self.settings.key_essential_keys = Some(map);
                    self.commit()
                }
                // Une ligne de binds.lua, un raccourci d'application : pas
                // de valeur par défaut.
                Target::Bind(..) | Target::Application(..) | Target::New => Task::none(),
            },
            Msg::Filter(f) => {
                panel.keys.filter = f;
                Task::none()
            }
            Msg::Query(q) => {
                panel.keys.query = q;
                Task::none()
            }
            Msg::Menu(r) => {
                panel.keys.menu = r;
                panel.keys.confirm = None;
                Task::none()
            }
            Msg::Toggle(r, on) => self.keys_toggle(r, on),
            Msg::AskDelete(r) => {
                panel.keys.confirm = r;
                panel.keys.menu = None;
                Task::none()
            }
            Msg::Delete(r) => {
                panel.keys.confirm = None;
                if let Row::Custom(i) = r {
                    let what = self.row_label(&r);
                    let mut list = self.cfg.general.keys.custom.clone();
                    if i < list.len() {
                        list.remove(i);
                    }
                    self.set_custom(list);
                    self.keys_notice(crate::tr!("« {w} » supprimé.", w = what));
                    return self.commit();
                }
                let Row::File(n, c) = r else {
                    return Task::none();
                };
                let what = self.row_label(&Row::File(n, c.clone()));
                let done = match crate::declarations::ici() {
                    true => crate::tr!("« {w} » supprimé.", w = what),
                    false => crate::tr!(
                        "« {w} » supprimé : ligne {n} retirée de binds.lua.",
                        w = what,
                        n = n
                    ),
                };
                self.bind_edit(None, n, c, crate::binds_file::Edit::Delete, done)
            }
            Msg::Edited(r) => {
                panel.keys.notice = Some(match r {
                    Ok((text, d)) => Notice {
                        text,
                        error: false,
                        undo: Some(d),
                    },
                    Err(e) => Notice {
                        text: e,
                        error: true,
                        undo: None,
                    },
                });
                self.keys_load()
            }
            Msg::Undo => {
                let Some(d) = panel.keys.notice.take().and_then(|n| n.undo) else {
                    return Task::none();
                };
                let cp = self.config_path.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::binds_file::undo(&cp, &d))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::Undone(r)),
                )
            }
            Msg::Undone(r) => {
                panel.keys.notice = Some(match r {
                    Ok(()) => Notice {
                        text: crate::i18n::tr(match crate::declarations::ici() {
                            true => "Raccourcis remis comme avant.",
                            false => "binds.lua remis comme avant.",
                        })
                        .to_string(),
                        error: false,
                        undo: None,
                    },
                    Err(e) => Notice {
                        text: e,
                        error: true,
                        undo: None,
                    },
                });
                self.keys_load()
            }
            Msg::CloseNotice => {
                panel.keys.notice = None;
                Task::none()
            }
            Msg::Disabled(d) => {
                panel.keys.disabled = d;
                Task::none()
            }
            Msg::ClashCancel => {
                panel.keys.clash = None;
                Task::none()
            }
            Msg::ClashReplace => {
                let Some(cl) = panel.keys.clash.take() else {
                    return Task::none();
                };
                if cl.target == Target::New {
                    // Accepté : fait à l'enregistrement.
                    if let Some(d) = panel.keys.draft.as_mut() {
                        d.combo = cl.combo;
                        d.replace = Some(cl.other);
                        d.error = None;
                    }
                    return Task::none();
                }
                let Target::Bind(n, c) = cl.target else {
                    return Task::none();
                };
                let what = self.row_label(&Row::File(n, c.clone()));
                let done = crate::tr!(
                    "« {w} » prend {k} ; « {o} » est désactivé.",
                    w = what,
                    k = pretty(&cl.combo),
                    o = cl.what.as_str()
                );
                let rebind = crate::binds_file::Edit::Rebind(cl.combo);
                match cl.other {
                    // L'autre est aussi dans binds.lua : les deux d'un coup.
                    Some(Row::File(on, oc)) => self.bind_edit(Some((on, oc)), n, c, rebind, done),
                    Some(Row::Hyprdesk(i)) => {
                        self.set_key(i, Some(String::new()));
                        Task::batch([self.commit(), self.bind_edit(None, n, c, rebind, done)])
                    }
                    Some(Row::Essential(id)) => {
                        self.set_essential(id, false);
                        Task::batch([self.commit(), self.bind_edit(None, n, c, rebind, done)])
                    }
                    Some(Row::Custom(j)) => {
                        let mut list = self.cfg.general.keys.custom.clone();
                        if let Some(o) = list.get_mut(j) {
                            o.off = true;
                        }
                        self.set_custom(list);
                        Task::batch([self.commit(), self.bind_edit(None, n, c, rebind, done)])
                    }
                    // Tenu par un raccourci qu'on ne désactive pas d'ici.
                    None => self.bind_edit(None, n, c, rebind, done),
                }
            }
            Msg::Add => {
                panel.keys.draft = Some(Draft::default());
                panel.keys.clash = None;
                panel.keys.menu = None;
                self.subtabs.insert(INFO.id, "ensemble");
                // La combinaison d'abord : la capture part tout de suite.
                self.keys_update(Msg::Capture(Target::New))
            }
            Msg::Edit(i) => {
                let Some(c) = self.cfg.general.keys.custom.get(i) else {
                    return Task::none();
                };
                panel.keys.draft = Some(Draft::of(i, c));
                panel.keys.clash = None;
                panel.keys.menu = None;
                Task::none()
            }
            Msg::DraftKind(k) => {
                if let Some(d) = panel.keys.draft.as_mut() {
                    d.kind = k;
                    d.error = None;
                }
                Task::none()
            }
            Msg::DraftTarget(v) => {
                if let Some(d) = panel.keys.draft.as_mut() {
                    *d.target_mut() = v;
                    d.error = None;
                }
                Task::none()
            }
            Msg::DraftQuery(v) => {
                if let Some(d) = panel.keys.draft.as_mut() {
                    d.query = v;
                }
                Task::none()
            }
            Msg::DraftCancel => {
                panel.keys.draft = None;
                if panel
                    .keys
                    .clash
                    .as_ref()
                    .is_some_and(|c| c.target == Target::New)
                {
                    panel.keys.clash = None;
                }
                if panel.keys.capture == Some(Target::New) {
                    return self.keys_capture_end();
                }
                Task::none()
            }
            Msg::DraftSave => self.draft_save(),
            Msg::Essentials(v) => {
                self.settings.key_essentials = Some(v);
                self.commit()
            }
            Msg::Essential(id, on) => {
                let mut off = self.cfg.general.keys.essentials_off.clone();
                off.retain(|o| o != id);
                if !on {
                    off.push(id.to_string());
                }
                self.settings.key_essentials_off = Some(off);
                self.commit()
            }
            Msg::SuspendBinds(v) => {
                self.settings.suspend_binds = Some(v);
                self.commit()
            }
            Msg::KeyInput(i, v) => {
                if let Some(slot) = panel.keys.keys.get_mut(i) {
                    *slot = v;
                }
                panel.keys.key_error = None;
                Task::none()
            }
            Msg::KeySubmit(i) => {
                let v = panel
                    .keys
                    .keys
                    .get(i)
                    .cloned()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if !v.is_empty() && crate::hypr::parse_combo(&v).is_none() {
                    panel.keys.key_error = Some(crate::tr!(
                        "« {v} » : raccourci illisible (ex. SHIFT + SUPER + D)",
                        v = v
                    ));
                    return Task::none();
                }
                // Déjà la combinaison d'une autre action de hyprdesk : refusée.
                let mut keys = self.cfg.general.keys.clone();
                let (edited, target) = match i {
                    0 => ("keys.toggle", &mut keys.toggle),
                    1 => ("keys.settings", &mut keys.settings),
                    3 => ("keys.launcher", &mut keys.launcher),
                    4 => ("keys.hide", &mut keys.hide),
                    5 => ("keys.lock", &mut keys.lock),
                    6 => ("keys.search", &mut keys.search),
                    7 => ("keys.switch", &mut keys.switch),
                    8 => ("keys.overview", &mut keys.overview),
                    9 => ("keys.search_desktop", &mut keys.search_desktop),
                    10 => ("keys.assistant", &mut keys.assistant),
                    11 => ("keys.focus_bar", &mut keys.focus_bar),
                    12 => ("keys.focus_dock", &mut keys.focus_dock),
                    13 => ("keys.focus_notifications", &mut keys.focus_notifications),
                    14 => ("keys.focus_settings", &mut keys.focus_settings),
                    15 => ("keys.force_quit", &mut keys.force_quit),
                    16 => ("keys.keyboard_access", &mut keys.keyboard_access),
                    17 => ("keys.expose", &mut keys.expose),
                    18 => ("keys.characters", &mut keys.characters),
                    19 => ("keys.files", &mut keys.files),
                    20 => ("keys.terminal", &mut keys.terminal),
                    21 => ("keys.perfmon", &mut keys.perfmon),
                    _ => ("keys.leave", &mut keys.leave),
                };
                *target = v.clone();
                if let Some(other) = crate::keymap::duplicate_of(
                    &keys,
                    self.cfg.general.apps_launcher.unified,
                    edited,
                ) {
                    panel.keys.key_error = Some(crate::tr!(
                        "« {v} » sert déjà à « {other} » : choisissez une autre combinaison.",
                        v = v,
                        other = crate::i18n::tr(other)
                    ));
                    return Task::none();
                }
                match i {
                    0 => self.settings.key_toggle = Some(v),
                    1 => self.settings.key_settings = Some(v),
                    3 => self.settings.key_launcher = Some(v),
                    4 => self.settings.key_hide = Some(v),
                    5 => self.settings.key_lock = Some(v),
                    6 => self.settings.key_search = Some(v),
                    7 => self.settings.key_switch = Some(v),
                    8 => self.settings.key_overview = Some(v),
                    9 => self.settings.key_search_desktop = Some(v),
                    10 => self.settings.key_assistant = Some(v),
                    11 => self.settings.key_focus_bar = Some(v),
                    12 => self.settings.key_focus_dock = Some(v),
                    13 => self.settings.key_focus_notifications = Some(v),
                    14 => self.settings.key_focus_settings = Some(v),
                    15 => self.settings.key_force_quit = Some(v),
                    16 => self.settings.key_keyboard_access = Some(v),
                    17 => self.settings.key_expose = Some(v),
                    18 => self.settings.key_characters = Some(v),
                    19 => self.settings.key_files = Some(v),
                    20 => self.settings.key_terminal = Some(v),
                    21 => self.settings.key_perfmon = Some(v),
                    _ => self.settings.key_leave = Some(v),
                }
                self.commit()
            }
            Msg::TakeKey(k) => {
                let mut list = self.cfg.general.keys.take.clone();
                if !list.contains(&k) {
                    list.push(k);
                }
                self.settings.key_take = Some(list);
                self.commit()
            }
            Msg::ReleaseKey(k) => {
                let mut list = self.cfg.general.keys.take.clone();
                list.retain(|t| {
                    !crate::keymap::norm(t).is_some_and(|n| Some(n) == crate::keymap::norm(&k))
                });
                self.settings.key_take = Some(list);
                self.commit()
            }
            Msg::OverviewCmd(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.keys.overview_cmd = Some(v);
                }
                Task::none()
            }
            Msg::OverviewCmdSubmit => {
                let Some(v) = self.panel.as_mut().and_then(|p| p.keys.overview_cmd.take()) else {
                    return Task::none();
                };
                self.settings.overview_command = Some(v.trim().to_string());
                self.commit()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> Key {
        Key::Character(s.into())
    }

    #[test]
    fn capture() {
        let sup = Modifiers::LOGO;
        let none = Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified);
        // Lettre : en minuscules, avec SUPER ; CTRL, ALT, SHIFT, SUPER dans cet ordre (HIG ENT-04).
        assert_eq!(
            combo_of(&ch("d"), &none, sup | Modifiers::SHIFT),
            Ok(Some("SHIFT + SUPER + d".into()))
        );
        assert_eq!(
            combo_of(
                &ch("d"),
                &none,
                sup | Modifiers::SHIFT | Modifiers::ALT | Modifiers::CTRL
            ),
            Ok(Some("CTRL + ALT + SHIFT + SUPER + d".into()))
        );
        // Rangée des chiffres (AZERTY : « & ») : par code physique.
        assert_eq!(
            combo_of(
                &ch("&"),
                &Physical::Code(Code::Digit1),
                sup | Modifiers::ALT
            ),
            Ok(Some("ALT + SUPER + code:10".into()))
        );
        // Ponctuation : son keysym.
        assert_eq!(
            combo_of(&ch(","), &none, sup),
            Ok(Some("SUPER + comma".into()))
        );
        assert_eq!(
            combo_of(&ch("é"), &none, sup),
            Ok(Some("SUPER + eacute".into()))
        );
        // Flèches, F5 seul, Impr. écran seul.
        assert_eq!(
            combo_of(&Key::Named(Named::ArrowLeft), &none, sup | Modifiers::CTRL),
            Ok(Some("CTRL + SUPER + left".into()))
        );
        assert_eq!(
            combo_of(&Key::Named(Named::F5), &none, Modifiers::empty()),
            Ok(Some("F5".into()))
        );
        assert_eq!(
            combo_of(&Key::Named(Named::PrintScreen), &none, Modifiers::empty()),
            Ok(Some("Print".into()))
        );
        // Modificateur seul : on attend.
        assert_eq!(combo_of(&Key::Named(Named::Super), &none, sup), Ok(None));
        // Lettre sans SUPER, ALT ni CTRL : refusée.
        assert!(combo_of(&ch("a"), &none, Modifiers::SHIFT).is_err());
        // Ce qui sort se relit.
        for c in ["SUPER + SHIFT + d", "SUPER + ALT + code:10", "F5", "Print"] {
            assert!(crate::hypr::parse_combo(c).is_some(), "{c}");
        }
    }

    #[test]
    fn brouillon_de_raccourci() {
        // MLG-445 : chaque sorte garde sa cible ; un raccourci se rouvre tel
        // qu'il est.
        let mut d = Draft {
            combo: "SUPER + T".into(),
            ..Default::default()
        };
        *d.target_mut() = "firefox".into();
        d.kind = ck::Kind::Command;
        *d.target_mut() = "kitty".into();
        d.kind = ck::Kind::App;
        assert_eq!(
            d.custom(),
            Custom::new("SUPER + T", ck::Kind::App, "firefox")
        );
        let c = Custom::new("SUPER + X", ck::Kind::Hyprdesk, "capture zone");
        let d = Draft::of(2, &c);
        assert_eq!((d.editing, d.custom()), (Some(2), c));
    }

    #[test]
    fn defauts() {
        assert_eq!(default_key(0), "SUPER + D");
        assert_eq!(default_key(3), "SUPER + ALT + D");
        assert_eq!(default_key(9), "");
    }

    #[test]
    fn plages() {
        assert_eq!(ranges(&["8", "9", "10"]), "8 à 10");
        assert_eq!(ranges(&["1", "2", "4"]), "1, 2, 4");
        assert_eq!(ranges(&["gauche"]), "gauche");
    }
}
