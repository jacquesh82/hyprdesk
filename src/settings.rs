//! Réglages faits à la souris (écran ⚙), enregistrés en Lua GÉNÉRÉ dans
//! `~/.config/hypr/hyprdesk/settings.lua` — comme hyprdmc avec monitors.lua.
//!
//! Ce module est chargé AVANT `hyprdesk.lua` : ce que l'utilisateur écrit à la
//! main garde le dernier mot, et son fichier n'est jamais réécrit. Le Lua
//! généré est la seule source de vérité : l'écran le relit en l'exécutant.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use hyprpanel_core::ipc::lua_escape;

use std::collections::BTreeMap;

use crate::config::{
    Anchor, AppMatch, AssignRule, BarItem, BarPosition, Config, DesktopRule, Effect, Fit, IconDef,
    IconKind, Mode, Origin, Place, Placement, Rgba, RunningApps, Selector, ShowOn, SysItem,
    Transition, WallSource, WallpaperRule, WidgetDef, WidgetKind,
};

/// Module de la barre tel qu'écrit dans settings.lua : son type et ses options.
#[derive(Debug, Clone, PartialEq)]
pub struct BarEntry {
    pub type_id: String,
    /// Options en Lua (`format = "%H:%M"`).
    pub fields: Vec<String>,
}

impl BarEntry {
    pub fn new(type_id: &str) -> Self {
        BarEntry {
            type_id: type_id.to_string(),
            fields: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BarSettings {
    pub enabled: bool,
    pub monitors: Option<Vec<String>>,
    pub position: BarPosition,
    pub height: u16,
    /// Marge au bord de l'écran (0 = collée).
    pub margin: u16,
    /// Gauche, centre, droite.
    pub zones: [Vec<BarEntry>; 3],
    /// Zones des écrans verticaux, si elles diffèrent.
    pub portrait: Option<[Vec<BarEntry>; 3]>,
    pub compact: crate::config::BarCompact,
    pub style: crate::config::BarStyle,
    pub colors: crate::config::BarColors,
    pub convex: crate::config::ConvexDef,
    /// Forme de la barre (MLG-277).
    pub shape: crate::config::BarShape,
    /// Menu global (MLG-367) : hyprdesk tient le registrar, la barre montre
    /// les menus exportés par l'application active ; automatique par défaut
    /// (MLG-418).
    pub global_menu: crate::config::GlobalMenu,
}

impl crate::config::BarStyle {
    /// Le préréglage du style en entrées des réglages : choisir un style pose
    /// sa composition (les modules restent ajustables ensuite).
    pub fn preset_settings(self) -> [Vec<BarEntry>; 3] {
        self.preset().map(|zone| {
            zone.into_iter()
                .map(|e| BarEntry {
                    type_id: e.type_id.into(),
                    fields: e
                        .options
                        .iter()
                        .map(|(k, v)| format!("{k} = {}", q(v)))
                        .collect(),
                })
                .collect()
        })
    }
}

impl Default for BarSettings {
    /// Barre proposée à la première activation : celle du style par défaut.
    fn default() -> Self {
        BarSettings {
            enabled: true,
            monitors: None,
            position: BarPosition::Top,
            height: 36,
            margin: 0,
            zones: crate::config::BarStyle::default().preset_settings(),
            portrait: None,
            compact: Default::default(),
            style: Default::default(),
            colors: Default::default(),
            convex: Default::default(),
            shape: Default::default(),
            global_menu: Default::default(),
        }
    }
}

/// `launcher_shape = { … }` (MLG-278).
fn launcher_shape_lua(s: &crate::config::LauncherShape) -> String {
    use crate::config::{EffectsQuality, EmptyView, OpenEffect};
    let mut f = vec![
        format!("width = {}", s.width),
        format!("max_height = {}", num(s.max_height)),
        format!("radius = {}", s.radius),
        format!("padding = {}", s.padding),
        format!("columns = {}", s.columns),
        format!("row_height = {}", s.row_height),
        format!("max_results = {}", s.max_results),
        format!("backdrop_dim = {}", num(s.backdrop_dim)),
        format!("open_duration = {}", s.open_duration),
        format!("offset = {}", s.offset),
        format!("selection_radius = {}", s.selection_radius),
        format!("border = {}", num(s.border)),
        format!("shadow = {}", num(s.shadow)),
        format!("close_on_outside_click = {}", s.close_on_outside_click),
    ];
    f.push(format!(
        "empty_view = {}",
        q(match s.empty_view {
            EmptyView::Suggestions => "suggestions",
            EmptyView::Favorites => "favorites",
            EmptyView::Field => "field",
        })
    ));
    f.push(format!(
        "open_effect = {}",
        q(match s.open_effect {
            OpenEffect::Fade => "fade",
            OpenEffect::Scale => "scale",
            OpenEffect::Slide => "slide",
            OpenEffect::None => "none",
        })
    ));
    f.push(format!(
        "anchor = {}",
        q(if s.top { "top" } else { "center" })
    ));
    f.push(format!(
        "effects_quality = {}",
        q(match s.quality {
            EffectsQuality::Low => "low",
            EffectsQuality::Medium => "medium",
            EffectsQuality::High => "high",
        })
    ));
    format!("launcher_shape = {{ {} }}", f.join(", "))
}

/// `shape = { … }` d'une barre : les champs qui diffèrent du défaut.
fn shape_lua(s: &crate::config::BarShape) -> Option<String> {
    use crate::config::{BarAlign, BarLayer, BarShape, BarVisibility};
    let d = BarShape::default();
    let mut f = Vec::new();
    if s.length != d.length {
        f.push(format!("length = {}", q(&s.length.as_text())));
    }
    for (k, v, dv) in [
        ("min_length", s.min_length, d.min_length),
        ("max_length", s.max_length, d.max_length),
        ("side_margin", s.side_margin, d.side_margin),
        ("show_delay", s.show_delay, d.show_delay),
        ("hide_delay", s.hide_delay, d.hide_delay),
        ("reveal_zone", s.reveal_zone, d.reveal_zone),
    ] {
        if v != dv {
            f.push(format!("{k} = {v}"));
        }
    }
    if s.alignment != d.alignment {
        f.push(format!(
            "alignment = {}",
            q(match s.alignment {
                BarAlign::Start => "start",
                BarAlign::Center => "center",
                BarAlign::End => "end",
            })
        ));
    }
    if s.groups {
        f.push(format!("layout = {}", q("groups")));
    }
    for (k, v) in [
        ("radius", s.radius),
        ("padding", s.padding),
        ("item_gap", s.item_gap),
        ("icon_size", s.icon_size),
    ] {
        if let Some(v) = v {
            f.push(format!("{k} = {v}"));
        }
    }
    if let Some(v) = s.font_size {
        f.push(format!("font_size = {}", num(v)));
    }
    if s.visibility == BarVisibility::AutoHide {
        f.push(format!("visibility = {}", q("autohide")));
    }
    if !s.reserve_space {
        f.push("reserve_space = false".to_string());
    }
    if s.layer != d.layer {
        f.push(format!(
            "layer = {}",
            q(match s.layer {
                BarLayer::Top => "top",
                BarLayer::Overlay => "overlay",
                BarLayer::Bottom => "bottom",
            })
        ));
    }
    (!f.is_empty()).then(|| format!("shape = {{ {} }}", f.join(", ")))
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    /// Barre native, si réglée depuis l'écran ⚙.
    pub bar: Option<BarSettings>,
    pub key_toggle: Option<String>,
    pub key_launcher: Option<String>,
    pub key_hide: Option<String>,
    pub key_settings: Option<String>,
    pub key_lock: Option<String>,
    pub key_switch: Option<String>,
    pub key_search: Option<String>,
    pub key_search_desktop: Option<String>,
    pub key_overview: Option<String>,
    /// Exposé (MLG-363).
    pub key_expose: Option<String>,
    /// Visualiseur de caractères (MLG-365).
    pub key_characters: Option<String>,
    /// Ouvrir les fichiers : HyprFiles (MLG-441).
    pub key_files: Option<String>,
    /// Ouvrir un terminal (MLG-454).
    pub key_terminal: Option<String>,
    /// Ouvrir HyprPerf, le moniteur système (MLG-524).
    pub key_perfmon: Option<String>,
    pub key_assistant: Option<String>,
    /// Un raccourci par surface du shell (HIG ENT-02).
    pub key_focus_bar: Option<String>,
    pub key_focus_dock: Option<String>,
    pub key_focus_notifications: Option<String>,
    pub key_focus_settings: Option<String>,
    /// Forcer une application à quitter (HIG ENT-10).
    pub key_force_quit: Option<String>,
    /// Basculer l'accès clavier complet (HIG ENT-01).
    pub key_keyboard_access: Option<String>,
    pub key_take: Option<Vec<String>>,
    pub overview_command: Option<String>,
    pub key_leave: Option<String>,
    pub key_media: Option<bool>,
    pub key_essentials: Option<bool>,
    pub key_essentials_off: Option<Vec<String>>,
    pub key_essential_keys: Option<std::collections::BTreeMap<String, String>>,
    /// Raccourcis personnels (MLG-445).
    pub key_custom: Option<Vec<crate::custom_keys::Custom>>,
    pub suspend_binds: Option<bool>,
    pub clipboard_history: Option<bool>,
    /// Index de fichiers (recherche `:f`).
    pub index_paths: Option<Vec<String>>,
    pub index_exclude: Option<Vec<String>>,
    pub index_exclude_regex: Option<Vec<String>>,
    pub index_exclude_ext: Option<Vec<String>>,
    pub hyprbars_exclude: Option<Vec<String>>,
    pub index_exclude_cat: Option<Vec<String>>,
    pub index_max_size: Option<u64>,
    pub index_interval: Option<u64>,
    pub index_max_watches: Option<u64>,
    pub index_resources: Option<crate::fileindex::Ressources>,
    pub index_storage: Option<crate::fileindex::Stockage>,
    pub index_autostart: Option<bool>,
    pub autostart: Option<bool>,
    pub desktop_files: Option<bool>,
    pub settings_window: Option<bool>,
    pub float_launched: Option<bool>,
    /// Focus en plein bureau (`focus`).
    pub focus: Option<crate::config::DesktopFocus>,
    pub window_profile: Option<crate::window_profile::Profile>,
    pub full_desktop_style: Option<crate::window_profile::Style>,
    pub desktop_styles: Option<crate::window_profile::Styles>,
    pub hyprbars: Option<bool>,
    pub hyprbars_path: Option<String>,
    pub show_on: Option<ShowOn>,
    pub mode: Option<Mode>,
    pub glass_opacity: Option<f32>,
    pub close_on_launch: Option<bool>,
    pub icon_scope: Option<crate::config::IconScope>,
    pub workspace_selector: Option<crate::config::WsSelector>,
    pub icon_double_click: Option<bool>,
    pub reduced_transparency: Option<bool>,
    pub reduced_motion: Option<bool>,
    pub keyboard_access: Option<bool>,
    pub increase_contrast: Option<bool>,
    pub text_scale: Option<f32>,
    pub screen_reader: Option<bool>,
    pub advanced_settings: Option<bool>,
    pub tour_seen: Option<bool>,
    pub app_themes: Option<std::collections::BTreeSet<String>>,
    pub fade_ms: Option<u64>,
    pub transition: Option<Transition>,
    pub crossfade_ms: Option<u64>,
    pub running_apps: Option<RunningApps>,
    pub launcher_group: Option<crate::config::LauncherGroup>,
    pub launcher_position: Option<crate::config::LauncherPosition>,
    pub launcher_size: Option<u16>,
    pub launcher_pinned: Option<Vec<String>>,
    pub launcher_show_settings: Option<bool>,
    pub launcher_show_assistant: Option<bool>,
    pub apps_style: Option<crate::config::AppsStyle>,
    pub apps_suggestions: Option<u8>,
    /// Forme du lanceur (MLG-278).
    pub launcher_shape: Option<crate::config::LauncherShape>,
    pub apps_categories: Option<bool>,
    pub apps_unified: Option<bool>,
    pub lock_blur: Option<bool>,
    pub lock_dim: Option<f32>,
    pub lock_image: Option<PathBuf>,
    pub lock_show_user: Option<bool>,
    pub lock_show_battery: Option<bool>,
    pub lock_show_media: Option<bool>,
    pub lock_fingerprint: Option<bool>,
    pub idle_manage: Option<bool>,
    pub idle_dim: Option<u32>,
    pub idle_lock: Option<u32>,
    pub idle_dpms: Option<u32>,
    pub idle_suspend: Option<u32>,
    pub idle_screensaver: Option<u32>,
    pub idle_screensaver_scene: Option<String>,
    pub idle_video: Option<bool>,
    pub idle_wake_volume: Option<bool>,
    pub idle_lid_battery: Option<crate::config::LidAction>,
    pub idle_lid_ac: Option<crate::config::LidAction>,
    pub idle_lid_docked: Option<crate::config::LidAction>,
    pub icon_theme: Option<String>,
    /// Pack d'icônes SmartUI des fichiers (MLG-519) et sa couleur propre.
    pub icon_pack: Option<bool>,
    pub icon_pack_accent: Option<Rgba>,
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub icon_size: Option<u16>,
    pub cell: Option<u16>,
    pub accent: Option<Rgba>,
    /// Thème : nom, couleurs du texte et des surfaces, fond sans image.
    pub theme_name: Option<String>,
    pub fg: Option<Rgba>,
    pub bg: Option<Rgba>,
    pub background: Option<Rgba>,
    /// Effets de surface réglés ici, par endroit.
    pub effects: BTreeMap<Place, Effect>,
    /// Workspaces permanents (`hd.config({ workspaces = N })`).
    pub workspaces: Option<u8>,
    /// Workspaces de chaque écran.
    pub workspace_monitors: Option<BTreeMap<String, Vec<String>>>,
    pub forced_modes: Option<BTreeMap<String, String>>,
    /// Écrans découpés en zones.
    pub screen_zones: Option<BTreeMap<String, crate::zones::Split>>,
    /// Couleurs de chaque écran.
    pub screen_colors: Option<BTreeMap<String, crate::colors::Adjust>>,
    /// Panorama (écrans bandeau tactiles).
    pub panorama: Option<crate::panorama::Config>,
    pub plugin_options: Option<BTreeMap<String, BTreeMap<String, crate::tiling::OptValue>>>,
    pub update_commands: Option<BTreeMap<String, (String, String)>>,
    /// Mise à jour de hyprdesk depuis le dépôt cloné (MLG-506).
    pub self_update: Option<crate::self_update::Mode>,
    pub self_update_hours: Option<u32>,
    /// Écrans dédiés.
    pub workspace_dedicated: Option<std::collections::BTreeSet<String>>,
    /// Écran principal (`hd.config({ primary = "DP-1" })`).
    pub primary: Option<String>,
    pub assistant_mode: Option<crate::assistant::AssistantMode>,
    /// Autres services IA : fournisseurs (la clé : trousseau), fonction → fournisseur.
    pub ai_services: Option<Vec<crate::ai_services::Service>>,
    pub ai_use: BTreeMap<String, String>,
    /// SmartUI design : icônes validées dans le lanceur, et leur style.
    pub launcher_smartui: Option<bool>,
    pub smartui_style: Option<String>,
    pub smartui_auto: Option<bool>,
    pub language: Option<String>,
    /// Moteur de rendu (`renderer = "hardware" | "software"`).
    pub renderer: Option<crate::render::Renderer>,
    /// Carte graphique (`gpu = "low" | "high"`).
    pub gpu: Option<crate::render::Gpu>,
    /// Carte de rendu de Hyprland (`hyprland_gpu = "0000:01:00.0"`).
    pub hyprland_gpu: Option<String>,
    /// Dialogue de fichiers (`file_dialog = "gtk" | "gnome" | "hyprdesk"`).
    pub file_dialog: Option<String>,
    /// Arrière-plan des dialogues (`dialog_backdrop = "blur" | "dim" | "none"`).
    pub dialog_backdrop: Option<String>,
    /// Disposition des Réglages (`settings_layout = "accueil"…`, MLG-616).
    pub settings_layout: Option<String>,
    /// Langue et région (`crate::region`, MLG-469) : `LANG`, région des
    /// formats, premier jour de la semaine, heure sur 24 ou 12 heures.
    pub locale_apps: Option<String>,
    pub locale_formats: Option<String>,
    pub locale_first_weekday: Option<String>,
    pub locale_hours: Option<String>,
    /// Mode d'installation (`install_mode = "full" | "hyprland"`).
    pub install_mode: Option<String>,
    /// Rendu du texte (`font_rendering = "doux"`, `crate::textrender`).
    pub font_rendering: Option<String>,
    /// Mise à l'échelle des applications (`app_scaling = "system"`, `crate::scaling`).
    pub app_scaling: Option<String>,
    /// Fils d'exécution (`worker_threads = 4`, 0 : un par cœur).
    pub worker_threads: Option<u16>,
    /// Layouts (`layout`, `layout_workspaces`, `dwindle`, `master`, `scrolling`).
    pub tiling: Option<crate::tiling::Tiling>,
    /// Animations et effets de Hyprland (paquet « Animations »).
    pub fx: Option<crate::fx::Fx>,
    /// Autres options de Hyprland (`hypr = { ["general.gaps_in"] = … }`).
    pub hypr: Option<crate::hyprset::Hypr>,
    /// Paquets intégrés désactivés.
    pub disabled_plugins: Option<std::collections::BTreeSet<String>>,
    /// Applications par défaut réglées ici, par rôle.
    pub apps: BTreeMap<String, String>,
    /// Affectations d'applications réglées ici (`hd.assign`).
    pub assigns: Vec<AssignRule>,
    pub wallpapers: Vec<WallpaperRule>,
    pub desktops: Vec<DesktopRule>,
    pub icons: Vec<IconDef>,
    /// Widgets activés depuis les réglages.
    pub widgets: Vec<WidgetDef>,
    /// Positions imposées aux widgets déclarés dans hyprdesk.lua (`hd.place`).
    pub placements: BTreeMap<String, Placement>,
    /// Widgets de hyprdesk.lua désactivés depuis les réglages : id → type.
    pub disabled: BTreeMap<String, String>,
}

impl BarSettings {
    pub fn from_config(c: &Config) -> Self {
        // Modules d'une config chargée → entrées des réglages (type et options).
        let entries = |zones: &[Vec<BarItem>; 3]| -> [Vec<BarEntry>; 3] {
            std::array::from_fn(|z| {
                zones[z]
                    .iter()
                    .map(|it| match it {
                        BarItem::Menus => BarEntry::new("menus"),
                        BarItem::Workspaces => BarEntry::new("workspaces"),
                        BarItem::Window => BarEntry::new("window"),
                        BarItem::Desktop => BarEntry::new("desktop"),
                        BarItem::Volume => BarEntry::new("volume"),
                        BarItem::Tray => BarEntry::new("tray"),
                        BarItem::Brightness => BarEntry::new("brightness"),
                        BarItem::Widget(id) => match c.widgets.iter().find(|w| &w.id == id) {
                            Some(w) => BarEntry {
                                type_id: w.type_id.clone(),
                                fields: widget_fields(&w.kind),
                            },
                            None => BarEntry::new("clock"),
                        },
                    })
                    .collect()
            })
        };
        match &c.bar {
            None => BarSettings {
                enabled: false,
                ..BarSettings::default()
            },
            Some(b) => BarSettings {
                enabled: true,
                monitors: b.monitors.clone(),
                position: b.position,
                height: b.height,
                margin: b.margin,
                zones: entries(&b.zones),
                portrait: b.portrait.as_ref().map(entries),
                compact: b.compact,
                style: b.style,
                colors: b.colors.clone(),
                convex: b.convex,
                shape: b.shape,
                global_menu: b.global_menu,
            },
        }
    }

    /// Zone éditée : 0..=2 la barre ordinaire, 3..=5 celle des écrans
    /// verticaux (créée à partir de l'ordinaire au premier changement).
    pub fn zone_mut(&mut self, z: usize) -> &mut Vec<BarEntry> {
        if z < 3 {
            return &mut self.zones[z];
        }
        let base = self.zones.clone();
        &mut self.portrait.get_or_insert(base)[(z - 3).min(2)]
    }

    fn zone(&self, z: usize) -> Option<&[BarEntry]> {
        match z {
            0..=2 => Some(&self.zones[z]),
            3..=5 => Some(&self.portrait.as_ref().unwrap_or(&self.zones)[z - 3]),
            _ => None,
        }
    }

    pub fn can_drag_entry(&self, from: (usize, usize)) -> bool {
        self.zone(from.0)
            .and_then(|z| z.get(from.1))
            .is_some_and(|entry| {
                self.style != crate::config::BarStyle::Graphite || entry.type_id != "launcher"
            })
    }

    pub fn can_drop_entry(&self, from: (usize, usize), to: (usize, usize)) -> bool {
        self.can_drag_entry(from)
            && from.0 / 3 == to.0 / 3
            && self.zone(to.0).is_some_and(|z| to.1 <= z.len())
    }

    /// Déplace le module `from` (zone, rang) pour qu'il occupe la place
    /// `to` (zone, rang d'insertion, compté avant le retrait). Faux si rien
    /// ne bouge.
    pub fn move_entry(&mut self, from: (usize, usize), to: (usize, usize)) -> bool {
        let (fz, fi) = from;
        let (tz, mut ti) = to;
        if !self.can_drop_entry(from, to) {
            return false;
        }
        if fz == tz && (ti == fi || ti == fi + 1) {
            return false;
        }
        let e = self.zone_mut(fz).remove(fi);
        if fz == tz && ti > fi {
            ti -= 1;
        }
        self.zone_mut(tz).insert(ti, e);
        true
    }
}

impl Settings {
    /// Reconstruit les réglages depuis la config chargée à partir du SEUL settings.lua.
    pub fn from_config(c: &Config) -> Self {
        let g = &c.general;
        let has = |k: &str| c.keys_settings.contains(k);
        let bar = c
            .keys_settings
            .contains("bar")
            .then(|| BarSettings::from_config(c));
        Settings {
            bar,
            key_toggle: has("keys.toggle").then(|| g.keys.toggle.clone()),
            key_launcher: has("keys.launcher").then(|| g.keys.launcher.clone()),
            key_hide: has("keys.hide").then(|| g.keys.hide.clone()),
            key_settings: has("keys.settings").then(|| g.keys.settings.clone()),
            key_lock: has("keys.lock").then(|| g.keys.lock.clone()),
            key_switch: has("keys.switch").then(|| g.keys.switch.clone()),
            key_search: has("keys.search").then(|| g.keys.search.clone()),
            key_search_desktop: has("keys.search_desktop").then(|| g.keys.search_desktop.clone()),
            key_overview: has("keys.overview").then(|| g.keys.overview.clone()),
            key_expose: has("keys.expose").then(|| g.keys.expose.clone()),
            key_characters: has("keys.characters").then(|| g.keys.characters.clone()),
            key_files: has("keys.files").then(|| g.keys.files.clone()),
            key_terminal: has("keys.terminal").then(|| g.keys.terminal.clone()),
            key_perfmon: has("keys.perfmon").then(|| g.keys.perfmon.clone()),
            key_assistant: has("keys.assistant").then(|| g.keys.assistant.clone()),
            key_focus_bar: has("keys.focus_bar").then(|| g.keys.focus_bar.clone()),
            key_focus_dock: has("keys.focus_dock").then(|| g.keys.focus_dock.clone()),
            key_focus_notifications: has("keys.focus_notifications")
                .then(|| g.keys.focus_notifications.clone()),
            key_focus_settings: has("keys.focus_settings").then(|| g.keys.focus_settings.clone()),
            key_force_quit: has("keys.force_quit").then(|| g.keys.force_quit.clone()),
            key_keyboard_access: has("keys.keyboard_access")
                .then(|| g.keys.keyboard_access.clone()),
            key_take: has("keys.take").then(|| g.keys.take.clone()),
            overview_command: has("overview_command").then(|| g.overview_command.clone()),
            key_leave: has("keys.leave").then(|| g.keys.leave.clone()),
            key_media: has("keys.media").then_some(g.keys.media),
            key_essentials: has("keys.essentials").then_some(g.keys.essentials),
            key_essentials_off: has("keys.essentials_off").then(|| g.keys.essentials_off.clone()),
            key_essential_keys: has("keys.essential_keys").then(|| g.keys.essential_keys.clone()),
            key_custom: has("keys.custom").then(|| g.keys.custom.clone()),
            suspend_binds: has("suspend_binds").then_some(g.suspend_binds),
            clipboard_history: has("clipboard_history").then_some(g.clipboard_history),
            index_paths: has("index_paths").then(|| g.index_paths.clone()),
            index_exclude: has("index_exclude").then(|| g.index_exclude.clone()),
            index_exclude_regex: has("index_exclude_regex").then(|| g.index_exclude_regex.clone()),
            index_exclude_ext: has("index_exclude_ext").then(|| g.index_exclude_ext.clone()),
            index_exclude_cat: has("index_exclude_cat").then(|| g.index_exclude_cat.clone()),
            index_max_size: has("index_max_size").then_some(g.index_max_size),
            index_interval: has("index_interval").then_some(g.index_interval),
            index_max_watches: has("index_max_watches").then_some(g.index_max_watches),
            index_resources: has("index_resources").then_some(g.index_resources),
            index_storage: has("index_storage").then_some(g.index_storage),
            index_autostart: has("index_autostart").then_some(g.index_autostart),
            autostart: has("autostart").then_some(g.autostart),
            desktop_files: has("desktop_files").then_some(g.desktop_files),
            settings_window: has("settings_window").then_some(g.settings_window),
            float_launched: has("float_launched").then_some(g.float_launched),
            focus: has("focus").then_some(g.desktop_focus),
            window_profile: has("window_profile").then_some(g.window_profile),
            full_desktop_style: has("full_desktop_style").then_some(g.full_desktop_style),
            desktop_styles: has("desktop_styles").then_some(g.desktop_styles),
            hyprbars: has("hyprbars").then_some(g.hyprbars),
            hyprbars_exclude: has("hyprbars_exclude").then(|| g.hyprbars_exclude.clone()),
            hyprbars_path: has("hyprbars_path").then(|| g.hyprbars_path.clone()),
            show_on: has("show_on").then_some(g.show_on),
            mode: has("mode").then_some(g.mode),
            glass_opacity: has("glass_opacity").then_some(g.glass_opacity),
            close_on_launch: has("close_on_launch").then_some(g.close_on_launch),
            icon_scope: has("icon_scope").then_some(g.icon_scope),
            workspace_selector: has("workspace_selector").then_some(g.workspace_selector),
            icon_double_click: has("icon_double_click").then_some(g.icon_double_click),
            reduced_transparency: has("reduced_transparency").then_some(g.reduced_transparency),
            reduced_motion: has("reduced_motion").then_some(g.reduced_motion),
            keyboard_access: has("keyboard_access").then_some(g.keyboard_access),
            increase_contrast: has("increase_contrast").then_some(g.increase_contrast),
            text_scale: has("text_scale").then_some(g.text_scale),
            screen_reader: has("screen_reader").then_some(g.screen_reader),
            advanced_settings: has("advanced_settings").then_some(g.advanced_settings),
            tour_seen: has("tour_seen").then_some(g.tour_seen),
            app_themes: has("app_themes").then(|| g.app_themes.clone()),
            fade_ms: has("fade_ms").then_some(g.fade_ms),
            transition: has("transition").then_some(g.transition),
            crossfade_ms: has("crossfade_ms").then_some(g.crossfade_ms),
            running_apps: has("running_apps").then_some(g.running_apps),
            launcher_group: has("launcher_group").then_some(g.launcher_group),
            launcher_position: has("launcher_position").then_some(g.launcher.position),
            launcher_size: has("launcher_size").then_some(g.launcher.size),
            launcher_pinned: has("launcher_pinned").then(|| g.launcher.pinned.clone()),
            launcher_show_settings: has("launcher_show_settings")
                .then_some(g.launcher.show_settings),
            lock_blur: has("lock_blur").then_some(g.lock.blur),
            lock_dim: has("lock_dim").then_some(g.lock.dim),
            lock_image: if has("lock_image") {
                g.lock.image.clone()
            } else {
                None
            },
            lock_show_user: has("lock_show_user").then_some(g.lock.show_user),
            lock_show_battery: has("lock_show_battery").then_some(g.lock.show_battery),
            lock_show_media: has("lock_show_media").then_some(g.lock.show_media),
            lock_fingerprint: has("lock_fingerprint").then_some(g.lock.fingerprint),
            idle_manage: has("idle_manage").then_some(g.idle.manage),
            idle_dim: has("idle_dim").then_some(g.idle.dim),
            idle_lock: has("idle_lock").then_some(g.idle.lock),
            idle_dpms: has("idle_dpms").then_some(g.idle.dpms),
            idle_suspend: has("idle_suspend").then_some(g.idle.suspend),
            idle_screensaver: has("idle_screensaver").then_some(g.idle.screensaver),
            idle_screensaver_scene: has("idle_screensaver_scene")
                .then(|| g.idle.screensaver_scene.clone()),
            idle_video: has("idle_video").then_some(g.idle.video),
            idle_wake_volume: has("idle_wake_volume").then_some(g.idle.wake_volume),
            idle_lid_battery: has("idle_lid_battery").then_some(g.idle.lid_battery),
            idle_lid_ac: has("idle_lid_ac").then_some(g.idle.lid_ac),
            idle_lid_docked: has("idle_lid_docked").then_some(g.idle.lid_docked),
            launcher_show_assistant: has("launcher_show_assistant")
                .then_some(g.launcher.show_assistant),
            apps_style: has("apps_style").then_some(g.apps_launcher.style),
            apps_suggestions: has("apps_suggestions").then_some(g.apps_launcher.suggestions),
            launcher_shape: has("launcher_shape").then_some(g.apps_launcher.shape),
            apps_categories: has("apps_categories").then_some(g.apps_launcher.categories),
            apps_unified: has("apps_unified").then_some(g.apps_launcher.unified),
            icon_theme: if has("icon_theme") {
                g.icon_theme.clone()
            } else {
                None
            },
            icon_pack: has("icon_pack").then_some(g.icon_pack),
            icon_pack_accent: if has("icon_pack_accent") {
                g.icon_pack_accent
            } else {
                None
            },
            font: if has("font") { g.font.clone() } else { None },
            font_size: has("font_size").then_some(g.font_size),
            icon_size: has("grid.icon_size").then_some(g.grid.icon_size),
            cell: has("grid.cell").then_some(g.grid.cell),
            accent: has("theme.accent").then_some(g.theme.accent),
            theme_name: has("theme.name").then(|| g.theme.name.clone()),
            fg: has("theme.fg").then_some(g.theme.fg),
            bg: has("theme.bg").then_some(g.theme.bg),
            background: has("background").then_some(g.background),
            effects: Place::ALL
                .iter()
                .filter(|p| has(&format!("theme.effects.{}", p.as_str())))
                .map(|p| (*p, g.theme.effect(*p)))
                .collect(),
            workspace_monitors: has("workspace_monitors")
                .then(|| g.workspace_monitors_declared.clone()),
            forced_modes: has("forced_modes").then(|| g.forced_modes.clone()),
            screen_zones: has("screen_zones").then(|| g.screen_zones.clone()),
            screen_colors: has("screen_colors").then(|| g.screen_colors.clone()),
            panorama: has("panorama").then(|| g.panorama.clone()),
            plugin_options: has("plugin_options").then(|| g.plugin_options.clone()),
            update_commands: has("update_commands").then(|| g.update_commands.clone()),
            self_update: has("self_update").then_some(g.self_update),
            self_update_hours: has("self_update_hours").then_some(g.self_update_hours),
            workspace_dedicated: has("workspace_dedicated").then(|| g.workspace_dedicated.clone()),
            workspaces: if has("workspaces") {
                g.workspaces
            } else {
                None
            },
            assistant_mode: has("assistant_mode").then_some(g.assistant_mode),
            // L'ancienne forme (`ai_provider`) est réécrite en ai_services / ai_use.
            ai_services: (has("ai_services") || has("ai_provider")).then(|| g.ai.services.clone()),
            ai_use: g
                .ai
                .uses
                .iter()
                .filter(|(c, _)| has(&format!("ai_use.{c}")) || has("ai_provider"))
                .map(|(c, v)| (c.clone(), v.clone()))
                .collect(),
            launcher_smartui: has("launcher_smartui").then_some(g.launcher.smartui),
            smartui_style: has("smartui_style").then(|| g.launcher.smartui_style.clone()),
            smartui_auto: if has("smartui_auto") {
                g.launcher.smartui_auto
            } else {
                None
            },
            language: has("language").then(|| g.language.clone()),
            renderer: has("renderer").then_some(g.renderer),
            gpu: has("gpu").then_some(g.gpu),
            hyprland_gpu: has("hyprland_gpu").then(|| g.hyprland_gpu.clone()),
            file_dialog: has("file_dialog").then(|| g.file_dialog.clone()),
            dialog_backdrop: has("dialog_backdrop").then(|| g.dialog_backdrop.clone()),
            settings_layout: has("settings_layout").then(|| g.settings_layout.clone()),
            locale_apps: has("locale_apps").then(|| g.locale_apps.clone()),
            locale_formats: has("locale_formats").then(|| g.locale_formats.clone()),
            locale_first_weekday: has("locale_first_weekday")
                .then(|| g.locale_first_weekday.clone()),
            locale_hours: has("locale_hours").then(|| g.locale_hours.clone()),
            install_mode: has("install_mode").then(|| g.install_mode.clone()),
            font_rendering: has("font_rendering").then(|| g.font_rendering.clone()),
            app_scaling: has("app_scaling").then(|| g.app_scaling.clone()),
            worker_threads: has("worker_threads").then_some(g.worker_threads),
            tiling: [
                "layout",
                "layout_workspaces",
                "screen_workspaces",
                "dwindle",
                "master",
                "scrolling",
            ]
            .iter()
            .any(|k| has(k))
            .then(|| g.tiling.clone()),
            disabled_plugins: has("disabled_plugins").then(|| g.disabled_plugins.clone()),
            fx: has("fx").then(|| g.fx.clone()),
            hypr: has("hypr").then(|| g.hypr.clone()),
            apps: g
                .apps
                .iter()
                .filter(|(r, _)| has(&format!("apps.{r}")))
                .map(|(r, v)| (r.clone(), v.clone()))
                .collect(),
            primary: if has("primary") {
                g.primary.clone()
            } else {
                None
            },
            assigns: c
                .assigns
                .iter()
                .filter(|a| a.origin == Origin::Settings)
                .cloned()
                .collect(),
            wallpapers: c
                .wallpapers
                .iter()
                .filter(|w| w.origin == Origin::Settings)
                .cloned()
                .collect(),
            desktops: c
                .desktops
                .iter()
                .filter(|d| d.origin == Origin::Settings)
                .cloned()
                .collect(),
            icons: c
                .icons
                .iter()
                .filter(|i| i.origin == Origin::Settings)
                .cloned()
                .collect(),
            widgets: c
                .widgets
                .iter()
                .filter(|w| w.origin == Origin::Settings && !w.in_bar && !w.id.starts_with("bar:"))
                .cloned()
                .collect(),
            placements: c
                .placements
                .iter()
                .filter(|(id, _)| {
                    !c.widgets
                        .iter()
                        .any(|w| &w.id == *id && w.origin == Origin::Settings)
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            disabled: c.disabled.clone(),
        }
    }

    /// Active ou désactive un type de widget, quelle que soit l'origine de ses
    /// instances. `user_ids` : les widgets de ce type déclarés dans hyprdesk.lua.
    pub fn set_widget_type(
        &mut self,
        type_id: &str,
        on: bool,
        anchor: Anchor,
        user_ids: &[String],
        taken: &[String],
    ) -> Option<String> {
        if on {
            let was_disabled: Vec<String> = self
                .disabled
                .iter()
                .filter(|(_, t)| *t == type_id)
                .map(|(id, _)| id.clone())
                .collect();
            if !was_disabled.is_empty() {
                for id in was_disabled {
                    self.disabled.remove(&id);
                }
                return None;
            }
            Some(self.add_widget(type_id, anchor, taken))
        } else {
            self.widgets.retain(|w| w.type_id != type_id);
            for id in user_ids {
                self.disabled.insert(id.clone(), type_id.to_string());
            }
            None
        }
    }

    /// Active un type de widget (une instance, sur tous les bureaux). Rend son id.
    pub fn add_widget(&mut self, type_id: &str, anchor: Anchor, taken: &[String]) -> String {
        let mut id = type_id.to_string();
        let mut n = 2;
        while taken.contains(&id) || self.widgets.iter().any(|w| w.id == id) {
            id = format!("{type_id}-{n}");
            n += 1;
        }
        self.widgets.push(WidgetDef {
            family: Default::default(),
            origin: Origin::Settings,
            sel: Selector::default(),
            id: id.clone(),
            type_id: type_id.to_string(),
            // Le contenu réel vient du rechargement : seul le type est écrit.
            kind: WidgetKind::Calendar,
            anchor,
            x: 0.0,
            y: 0.0,
            size: 0.0,
            interval: std::time::Duration::from_secs(60),
            card: true,
            in_bar: false,
            screen: Default::default(),
            if_missing: Default::default(),
        });
        id
    }

    /// Retire un widget déclaré dans les réglages.
    pub fn remove_widget(&mut self, id: &str) {
        self.widgets.retain(|w| w.id != id);
    }

    /// Nouveau placement d'un widget : dans sa déclaration s'il vient des
    /// réglages, sinon en `hd.place` (le fichier de l'utilisateur n'est pas touché).
    pub fn place_widget(&mut self, id: &str, p: Placement) {
        if let Some(w) = self.widgets.iter_mut().find(|w| w.id == id) {
            w.set_placement(&p);
        } else {
            self.placements.insert(id.to_string(), p);
        }
    }

    /// Config effective avec ces réglages, sans repasser par Lua : les règles
    /// des réglages remplacent celles de l'ancien settings.lua (toujours en
    /// tête, comme au chargement), et une clé posée par l'utilisateur dans
    /// hyprdesk.lua garde sa valeur.
    pub fn apply_to(&self, cfg: &Config) -> Config {
        let mut c = cfg.clone();
        let free = |k: &str| !cfg.keys_user.contains(k);
        let g = &mut c.general;
        macro_rules! set {
            ($field:ident, $key:literal, $target:expr) => {
                if let Some(v) = self.$field.clone()
                    && free($key)
                {
                    $target = v;
                }
            };
        }
        set!(key_toggle, "keys.toggle", g.keys.toggle);
        set!(key_launcher, "keys.launcher", g.keys.launcher);
        set!(key_hide, "keys.hide", g.keys.hide);
        set!(key_settings, "keys.settings", g.keys.settings);
        set!(key_lock, "keys.lock", g.keys.lock);
        set!(key_switch, "keys.switch", g.keys.switch);
        set!(key_search, "keys.search", g.keys.search);
        set!(
            key_search_desktop,
            "keys.search_desktop",
            g.keys.search_desktop
        );
        set!(key_overview, "keys.overview", g.keys.overview);
        set!(key_expose, "keys.expose", g.keys.expose);
        set!(key_characters, "keys.characters", g.keys.characters);
        set!(key_files, "keys.files", g.keys.files);
        set!(key_terminal, "keys.terminal", g.keys.terminal);
        set!(key_perfmon, "keys.perfmon", g.keys.perfmon);
        set!(key_assistant, "keys.assistant", g.keys.assistant);
        set!(key_focus_bar, "keys.focus_bar", g.keys.focus_bar);
        set!(key_focus_dock, "keys.focus_dock", g.keys.focus_dock);
        set!(
            key_focus_notifications,
            "keys.focus_notifications",
            g.keys.focus_notifications
        );
        set!(
            key_focus_settings,
            "keys.focus_settings",
            g.keys.focus_settings
        );
        set!(key_force_quit, "keys.force_quit", g.keys.force_quit);
        set!(
            key_keyboard_access,
            "keys.keyboard_access",
            g.keys.keyboard_access
        );
        set!(key_take, "keys.take", g.keys.take);
        set!(overview_command, "overview_command", g.overview_command);
        set!(key_leave, "keys.leave", g.keys.leave);
        set!(key_media, "keys.media", g.keys.media);
        set!(key_essentials, "keys.essentials", g.keys.essentials);
        set!(
            key_essentials_off,
            "keys.essentials_off",
            g.keys.essentials_off
        );
        set!(
            key_essential_keys,
            "keys.essential_keys",
            g.keys.essential_keys
        );
        set!(key_custom, "keys.custom", g.keys.custom);
        set!(suspend_binds, "suspend_binds", g.suspend_binds);
        set!(clipboard_history, "clipboard_history", g.clipboard_history);
        set!(index_paths, "index_paths", g.index_paths);
        set!(index_exclude, "index_exclude", g.index_exclude);
        set!(
            index_exclude_regex,
            "index_exclude_regex",
            g.index_exclude_regex
        );
        set!(index_exclude_ext, "index_exclude_ext", g.index_exclude_ext);
        set!(index_exclude_cat, "index_exclude_cat", g.index_exclude_cat);
        set!(index_max_size, "index_max_size", g.index_max_size);
        set!(index_interval, "index_interval", g.index_interval);
        set!(index_max_watches, "index_max_watches", g.index_max_watches);
        set!(index_resources, "index_resources", g.index_resources);
        set!(index_storage, "index_storage", g.index_storage);
        set!(self_update, "self_update", g.self_update);
        set!(self_update_hours, "self_update_hours", g.self_update_hours);
        set!(index_autostart, "index_autostart", g.index_autostart);
        set!(autostart, "autostart", g.autostart);
        set!(desktop_files, "desktop_files", g.desktop_files);
        set!(settings_window, "settings_window", g.settings_window);
        set!(float_launched, "float_launched", g.float_launched);
        set!(focus, "focus", g.desktop_focus);
        set!(window_profile, "window_profile", g.window_profile);
        set!(
            full_desktop_style,
            "full_desktop_style",
            g.full_desktop_style
        );
        // Plus aucune retouche : les préréglages, pas les retouches d'avant.
        if free("desktop_styles") {
            g.desktop_styles = self.desktop_styles.unwrap_or_default();
        }
        set!(hyprbars, "hyprbars", g.hyprbars);
        if free("hyprbars_exclude") {
            g.hyprbars_exclude = self.hyprbars_exclude.clone().unwrap_or_default();
        }
        if free("hyprbars_path")
            && let Some(v) = &self.hyprbars_path
        {
            g.hyprbars_path = v.clone();
        }
        set!(show_on, "show_on", g.show_on);
        set!(mode, "mode", g.mode);
        set!(glass_opacity, "glass_opacity", g.glass_opacity);
        set!(close_on_launch, "close_on_launch", g.close_on_launch);
        set!(icon_scope, "icon_scope", g.icon_scope);
        set!(
            workspace_selector,
            "workspace_selector",
            g.workspace_selector
        );
        set!(icon_double_click, "icon_double_click", g.icon_double_click);
        set!(
            reduced_transparency,
            "reduced_transparency",
            g.reduced_transparency
        );
        set!(reduced_motion, "reduced_motion", g.reduced_motion);
        set!(keyboard_access, "keyboard_access", g.keyboard_access);
        set!(increase_contrast, "increase_contrast", g.increase_contrast);
        set!(text_scale, "text_scale", g.text_scale);
        set!(screen_reader, "screen_reader", g.screen_reader);
        set!(advanced_settings, "advanced_settings", g.advanced_settings);
        set!(tour_seen, "tour_seen", g.tour_seen);
        set!(app_themes, "app_themes", g.app_themes);
        set!(fade_ms, "fade_ms", g.fade_ms);
        set!(transition, "transition", g.transition);
        set!(crossfade_ms, "crossfade_ms", g.crossfade_ms);
        set!(running_apps, "running_apps", g.running_apps);
        set!(launcher_group, "launcher_group", g.launcher_group);
        set!(launcher_position, "launcher_position", g.launcher.position);
        set!(launcher_size, "launcher_size", g.launcher.size);
        set!(apps_style, "apps_style", g.apps_launcher.style);
        set!(launcher_shape, "launcher_shape", g.apps_launcher.shape);
        set!(
            apps_suggestions,
            "apps_suggestions",
            g.apps_launcher.suggestions
        );
        set!(
            apps_categories,
            "apps_categories",
            g.apps_launcher.categories
        );
        set!(apps_unified, "apps_unified", g.apps_launcher.unified);
        set!(launcher_pinned, "launcher_pinned", g.launcher.pinned);
        set!(
            launcher_show_settings,
            "launcher_show_settings",
            g.launcher.show_settings
        );
        set!(
            launcher_show_assistant,
            "launcher_show_assistant",
            g.launcher.show_assistant
        );
        set!(assistant_mode, "assistant_mode", g.assistant_mode);
        set!(ai_services, "ai_services", g.ai.services);
        for (c, v) in &self.ai_use {
            if free(&format!("ai_use.{c}")) {
                g.ai.uses.insert(c.clone(), v.clone());
            }
        }
        set!(launcher_smartui, "launcher_smartui", g.launcher.smartui);
        set!(smartui_style, "smartui_style", g.launcher.smartui_style);
        if let Some(v) = self.smartui_auto
            && free("smartui_auto")
        {
            g.launcher.smartui_auto = Some(v);
        }
        set!(language, "language", g.language);
        set!(renderer, "renderer", g.renderer);
        set!(gpu, "gpu", g.gpu);
        set!(hyprland_gpu, "hyprland_gpu", g.hyprland_gpu);
        set!(file_dialog, "file_dialog", g.file_dialog);
        set!(dialog_backdrop, "dialog_backdrop", g.dialog_backdrop);
        set!(settings_layout, "settings_layout", g.settings_layout);
        set!(locale_apps, "locale_apps", g.locale_apps);
        set!(locale_formats, "locale_formats", g.locale_formats);
        set!(
            locale_first_weekday,
            "locale_first_weekday",
            g.locale_first_weekday
        );
        set!(locale_hours, "locale_hours", g.locale_hours);
        set!(install_mode, "install_mode", g.install_mode);
        set!(font_rendering, "font_rendering", g.font_rendering);
        set!(app_scaling, "app_scaling", g.app_scaling);
        set!(worker_threads, "worker_threads", g.worker_threads);
        set!(fx, "fx", g.fx);
        set!(hypr, "hypr", g.hypr);
        if let Some(t) = &self.tiling {
            if free("layout") {
                g.tiling.layout = t.layout.clone();
            }
            if free("layout_workspaces") {
                g.tiling.workspaces = t.workspaces.clone();
            }
            if free("screen_workspaces") {
                g.tiling.screens.clone_from(&t.screens);
            }
            for section in crate::tiling::SECTIONS {
                if free(section) {
                    let prefix = format!("{section}.");
                    g.tiling.options.retain(|k, _| !k.starts_with(&prefix));
                    g.tiling.options.extend(
                        t.options
                            .iter()
                            .filter(|(k, _)| k.starts_with(&prefix))
                            .map(|(k, v)| (k.clone(), v.clone())),
                    );
                }
            }
        }
        set!(lock_blur, "lock_blur", g.lock.blur);
        set!(lock_dim, "lock_dim", g.lock.dim);
        set!(lock_show_user, "lock_show_user", g.lock.show_user);
        set!(lock_show_battery, "lock_show_battery", g.lock.show_battery);
        set!(lock_show_media, "lock_show_media", g.lock.show_media);
        set!(lock_fingerprint, "lock_fingerprint", g.lock.fingerprint);
        set!(idle_manage, "idle_manage", g.idle.manage);
        set!(idle_dim, "idle_dim", g.idle.dim);
        set!(idle_lock, "idle_lock", g.idle.lock);
        set!(idle_dpms, "idle_dpms", g.idle.dpms);
        set!(idle_suspend, "idle_suspend", g.idle.suspend);
        set!(idle_screensaver, "idle_screensaver", g.idle.screensaver);
        set!(
            idle_screensaver_scene,
            "idle_screensaver_scene",
            g.idle.screensaver_scene
        );
        set!(idle_video, "idle_video", g.idle.video);
        set!(idle_wake_volume, "idle_wake_volume", g.idle.wake_volume);
        set!(idle_lid_battery, "idle_lid_battery", g.idle.lid_battery);
        set!(idle_lid_ac, "idle_lid_ac", g.idle.lid_ac);
        set!(idle_lid_docked, "idle_lid_docked", g.idle.lid_docked);
        if free("lock_image") {
            g.lock.image = self.lock_image.clone();
        }
        set!(icon_size, "grid.icon_size", g.grid.icon_size);
        set!(cell, "grid.cell", g.grid.cell);
        set!(accent, "theme.accent", g.theme.accent);
        set!(theme_name, "theme.name", g.theme.name);
        set!(fg, "theme.fg", g.theme.fg);
        set!(bg, "theme.bg", g.theme.bg);
        set!(background, "background", g.background);
        for (p, e) in &self.effects {
            if free(&format!("theme.effects.{}", p.as_str())) {
                g.theme.effects.insert(*p, *e);
            }
        }
        set!(font_size, "font_size", g.font_size);
        if let Some(font) = &self.font
            && free("font")
        {
            g.font = Some(font.clone());
        }
        if let Some(t) = &self.icon_theme
            && free("icon_theme")
        {
            g.icon_theme = Some(t.clone());
        }
        set!(icon_pack, "icon_pack", g.icon_pack);
        if let Some(c) = self.icon_pack_accent
            && free("icon_pack_accent")
        {
            g.icon_pack_accent = Some(c);
        }
        // Retirer le réglage rend la main à Hyprland : pas de valeur par défaut à garder.
        if free("workspaces") {
            g.workspaces = self.workspaces;
        }
        if free("workspace_monitors") {
            g.workspace_monitors_declared = self.workspace_monitors.clone().unwrap_or_default();
        }
        if free("forced_modes") {
            g.forced_modes = self.forced_modes.clone().unwrap_or_default();
        }
        if free("screen_zones") {
            g.screen_zones = self.screen_zones.clone().unwrap_or_default();
        }
        if free("screen_colors") {
            g.screen_colors = self.screen_colors.clone().unwrap_or_default();
        }
        if free("panorama") {
            g.panorama = self.panorama.clone().unwrap_or_default();
        }
        if free("plugin_options") {
            g.plugin_options = self.plugin_options.clone().unwrap_or_default();
        }
        if free("update_commands") {
            g.update_commands = self.update_commands.clone().unwrap_or_default();
        }
        if free("workspace_dedicated") {
            g.workspace_dedicated = self.workspace_dedicated.clone().unwrap_or_default();
        }
        g.expand_workspace_monitors();
        if free("primary") {
            g.primary = self.primary.clone();
        }
        if free("disabled_plugins") {
            g.disabled_plugins = self.disabled_plugins.clone().unwrap_or_default();
        }
        // Rôles : ceux de hyprdesk.lua, puis ceux des réglages (un rôle retiré
        // des réglages disparaît de la config effective).
        g.apps
            .retain(|r, _| cfg.keys_user.contains(&format!("apps.{r}")));
        for (r, v) in &self.apps {
            if free(&format!("apps.{r}")) {
                if r == "terminal" {
                    g.terminal = crate::apps::terminal_command(v);
                }
                g.apps.insert(r.clone(), v.clone());
            }
        }
        let user = |o: Origin| o == Origin::User;
        c.wallpapers = self
            .wallpapers
            .iter()
            .cloned()
            .chain(cfg.wallpapers.iter().filter(|w| user(w.origin)).cloned())
            .collect();
        c.desktops = self
            .desktops
            .iter()
            .cloned()
            .chain(cfg.desktops.iter().filter(|d| user(d.origin)).cloned())
            .collect();
        c.icons = self
            .icons
            .iter()
            .cloned()
            .chain(cfg.icons.iter().filter(|i| user(i.origin)).cloned())
            .collect();
        // Comme au chargement : une affectation de hyprdesk.lua remplace celle
        // des réglages pour la même application.
        c.assigns = self
            .assigns
            .iter()
            .filter(|a| !cfg.assigns.iter().any(|u| user(u.origin) && u.app == a.app))
            .cloned()
            .chain(cfg.assigns.iter().filter(|a| user(a.origin)).cloned())
            .collect();
        // Les widgets des réglages gardent leur contenu chargé (fonctions Lua des
        // plugins) : seul le placement vient des réglages. Les activations et
        // retraits passent par un rechargement.
        for w in c.widgets.iter_mut() {
            let p = match w.origin {
                Origin::Settings => self
                    .widgets
                    .iter()
                    .find(|s| s.id == w.id)
                    .map(|s| s.placement()),
                Origin::User => self.placements.get(&w.id).cloned(),
            };
            if let Some(p) = p {
                w.set_placement(&p);
            }
        }
        c.placements = self.placements.clone();
        c.widgets.retain(|w| !self.disabled.contains_key(&w.id));
        c.disabled = self.disabled.clone();
        c
    }

    /// Fond d'une portée. Une scène étalée le reste si la source est une image
    /// ou un diaporama.
    pub fn set_wallpaper(&mut self, sel: Selector, source: WallSource, fit: Fit) {
        let color = matches!(source, WallSource::Color(_));
        let span = self.wallpaper(&sel).is_some_and(|w| w.span) && !color;
        let span_lock = self.wallpaper(&sel).is_some_and(|w| w.span_lock) && !color;
        self.wallpapers.retain(|w| w.sel != sel);
        self.wallpapers.push(WallpaperRule {
            origin: Origin::Settings,
            sel,
            source,
            fit,
            span,
            span_lock,
        });
    }

    /// Étale (ou non) le fond d'une portée sur tous les écrans : au bureau
    /// (`span`) et au verrouillage (`span_lock`).
    pub fn set_wallpaper_span(&mut self, sel: &Selector, span: bool, span_lock: bool) {
        if let Some(w) = self.wallpapers.iter_mut().find(|w| &w.sel == sel)
            && !matches!(w.source, WallSource::Color(_))
        {
            w.span = span;
            w.span_lock = span_lock;
        }
    }

    pub fn remove_wallpaper(&mut self, sel: &Selector) {
        self.wallpapers.retain(|w| &w.sel != sel);
    }

    pub fn wallpaper(&self, sel: &Selector) -> Option<&WallpaperRule> {
        self.wallpapers.iter().find(|w| &w.sel == sel)
    }

    /// Mode d'un workspace ; `None` le rend au mode par défaut.
    pub fn set_workspace_mode(&mut self, workspace: &str, mode: Option<Mode>) {
        let sel = Selector {
            workspaces: Some(vec![workspace.to_string()]),
            monitors: None,
        };
        self.desktops.retain(|d| d.sel != sel);
        if let Some(m) = mode {
            self.desktops.push(DesktopRule {
                origin: Origin::Settings,
                sel,
                mode: Some(m),
                inherit: true,
            });
        }
    }

    pub fn workspace_mode(&self, workspace: &str) -> Option<Mode> {
        let sel = Selector {
            workspaces: Some(vec![workspace.to_string()]),
            monitors: None,
        };
        self.desktops
            .iter()
            .find(|d| d.sel == sel)
            .and_then(|d| d.mode)
    }

    /// Affecte une application à un workspace (remplace son affectation précédente).
    pub fn set_assign(&mut self, app: AppMatch, workspace: &str, silent: bool) {
        if let Some(a) = self.assigns.iter_mut().find(|a| a.app == app) {
            a.workspace = workspace.to_string();
            a.silent = silent;
            return;
        }
        self.assigns.push(AssignRule {
            origin: Origin::Settings,
            app,
            workspace: workspace.to_string(),
            silent,
        });
    }

    pub fn remove_assign(&mut self, idx: usize) {
        if idx < self.assigns.len() {
            self.assigns.remove(idx);
        }
    }

    /// Icône d'application ; `sel` : selon la portée des icônes (écran,
    /// workspace, ou partout).
    pub fn add_app(&mut self, app: &str, sel: Selector) {
        let id = format!("app:{app}");
        if self.icons.iter().any(|i| i.id == id && i.sel == sel) {
            return;
        }
        self.icons.push(IconDef {
            origin: Origin::Settings,
            sel,
            id,
            label: None,
            kind: IconKind::App(app.to_string()),
            icon: None,
            pos: None,
        });
    }

    /// Icône d'un fichier ou d'un dossier déposé sur le bureau ; une
    /// application (`.desktop` des dossiers d'applications) devient une icône
    /// d'application. Rend son identifiant (pour la placer), ou `None` si elle
    /// existe déjà.
    pub fn add_dropped(&mut self, path: &std::path::Path, sel: Selector) -> Option<String> {
        let app = path
            .extension()
            .is_some_and(|e| e == "desktop")
            .then(|| path.file_stem().map(|s| s.to_string_lossy().to_string()))
            .flatten()
            .filter(|_| {
                path.parent().is_some_and(|d| {
                    d.ends_with("applications") || d.to_string_lossy().contains("/applications")
                })
            });
        let (id, kind, icon, label) = match app {
            Some(a) => (format!("app:{a}"), IconKind::App(a), None, None),
            None => {
                let label = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                let icon = if path.is_dir() {
                    "folder"
                } else {
                    match path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .as_deref()
                    {
                        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg") => "image-x-generic",
                        Some("pdf") => "application-pdf",
                        Some("mp4" | "mkv" | "webm" | "avi" | "mov") => "video-x-generic",
                        Some("mp3" | "flac" | "ogg" | "wav" | "opus") => "audio-x-generic",
                        Some("zip" | "tar" | "gz" | "xz" | "7z" | "rar") => "package-x-generic",
                        Some("sh" | "py" | "rs" | "lua" | "js" | "ts") => "text-x-script",
                        _ => "text-x-generic",
                    }
                };
                (
                    // Même règle que hd.icon : `path:` suivi du chemin tel qu'écrit.
                    format!("path:{}", tilde(path)),
                    IconKind::Path(path.to_path_buf()),
                    Some(icon.to_string()),
                    Some(label),
                )
            }
        };
        if self.icons.iter().any(|i| i.id == id && i.sel == sel) {
            return None;
        }
        self.icons.push(IconDef {
            origin: Origin::Settings,
            sel,
            id: id.clone(),
            label,
            kind,
            icon,
            pos: None,
        });
        Some(id)
    }

    pub fn remove_icon(&mut self, idx: usize) {
        if idx < self.icons.len() {
            self.icons.remove(idx);
        }
    }

    pub fn to_lua(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(
            o,
            "-- Généré par hyprdesk (écran Réglages ⚙) — NE PAS ÉDITER : réécrit à chaque enregistrement."
        );
        let _ = writeln!(
            o,
            "-- Chargé AVANT ~/.config/hypr/hyprdesk.lua, qui garde le dernier mot."
        );
        let _ = writeln!(o);

        let mut cfg: Vec<String> = Vec::new();
        let mut grid: Vec<String> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        for (name, v) in [
            ("toggle", &self.key_toggle),
            ("launcher", &self.key_launcher),
            ("hide", &self.key_hide),
            ("settings", &self.key_settings),
            ("lock", &self.key_lock),
            ("switch", &self.key_switch),
            ("search", &self.key_search),
            ("search_desktop", &self.key_search_desktop),
            ("overview", &self.key_overview),
            ("expose", &self.key_expose),
            ("characters", &self.key_characters),
            ("files", &self.key_files),
            ("terminal", &self.key_terminal),
            ("perfmon", &self.key_perfmon),
            ("assistant", &self.key_assistant),
            ("focus_bar", &self.key_focus_bar),
            ("focus_dock", &self.key_focus_dock),
            ("focus_notifications", &self.key_focus_notifications),
            ("focus_settings", &self.key_focus_settings),
            ("force_quit", &self.key_force_quit),
            ("keyboard_access", &self.key_keyboard_access),
            ("leave", &self.key_leave),
        ] {
            if let Some(k) = v {
                keys.push(if k.is_empty() {
                    format!("{name} = false")
                } else {
                    format!("{name} = {}", q(k))
                });
            }
        }
        if let Some(v) = self.key_media {
            keys.push(format!("media = {v}"));
        }
        if let Some(list) = &self.key_take {
            let items: Vec<String> = list.iter().map(|k| q(k)).collect();
            keys.push(format!("take = {{ {} }}", items.join(", ")));
        }
        if let Some(v) = self.key_essentials {
            keys.push(format!("essentials = {v}"));
        }
        if let Some(list) = &self.key_essentials_off {
            let items: Vec<String> = list.iter().map(|k| q(k)).collect();
            keys.push(format!("essentials_off = {{ {} }}", items.join(", ")));
        }
        if let Some(map) = &self.key_essential_keys {
            let items: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("[{}] = {}", q(k), q(v)))
                .collect();
            keys.push(format!("essential_keys = {{ {} }}", items.join(", ")));
        }
        // Raccourcis personnels (MLG-445) : une table par raccourci.
        if let Some(list) = &self.key_custom {
            let items: Vec<String> = list.iter().map(|c| c.to_lua(q)).collect();
            keys.push(format!("custom = {{ {} }}", items.join(", ")));
        }
        if !keys.is_empty() {
            cfg.push(format!("keys = {{ {} }}", keys.join(", ")));
        }
        if let Some(v) = self.suspend_binds {
            cfg.push(format!("suspend_binds = {v}"));
        }
        if let Some(v) = self.clipboard_history {
            cfg.push(format!("clipboard_history = {v}"));
        }
        if let Some(l) = &self.index_paths {
            let l: Vec<String> = l.iter().map(|p| q(p)).collect();
            cfg.push(format!("index_paths = {{ {} }}", l.join(", ")));
        }
        if let Some(l) = &self.index_exclude {
            let l: Vec<String> = l.iter().map(|p| q(p)).collect();
            cfg.push(format!("index_exclude = {{ {} }}", l.join(", ")));
        }
        if let Some(l) = &self.index_exclude_regex {
            let l: Vec<String> = l.iter().map(|p| q(p)).collect();
            cfg.push(format!("index_exclude_regex = {{ {} }}", l.join(", ")));
        }
        if let Some(l) = &self.index_exclude_ext {
            let l: Vec<String> = l.iter().map(|p| q(p)).collect();
            cfg.push(format!("index_exclude_ext = {{ {} }}", l.join(", ")));
        }
        if let Some(l) = &self.index_exclude_cat {
            let l: Vec<String> = l.iter().map(|p| q(p)).collect();
            cfg.push(format!("index_exclude_cat = {{ {} }}", l.join(", ")));
        }
        if let Some(v) = self.index_max_size {
            cfg.push(format!("index_max_size = {v}"));
        }
        if let Some(v) = self.index_interval {
            cfg.push(format!("index_interval = {v}"));
        }
        if let Some(v) = self.index_max_watches {
            cfg.push(format!("index_max_watches = {v}"));
        }
        if let Some(v) = self.index_resources {
            cfg.push(format!("index_resources = {}", q(v.as_str())));
        }
        if let Some(v) = self.index_storage {
            cfg.push(format!("index_storage = {}", q(v.as_str())));
        }
        if let Some(v) = self.index_autostart {
            cfg.push(format!("index_autostart = {v}"));
        }
        if let Some(v) = self.autostart {
            cfg.push(format!("autostart = {v}"));
        }
        if let Some(v) = self.desktop_files {
            cfg.push(format!("desktop_files = {v}"));
        }
        if let Some(v) = self.settings_window {
            cfg.push(format!("settings_window = {v}"));
        }
        if let Some(v) = self.hyprbars {
            cfg.push(format!("hyprbars = {v}"));
        }
        if let Some(v) = self.hyprbars_path.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("hyprbars_path = {}", q(v)));
        }
        if let Some(v) = self.float_launched {
            cfg.push(format!("float_launched = {v}"));
        }
        if let Some(f) = &self.focus {
            cfg.push(format!("focus = {}", crate::window_profile::focus_lua(f)));
        }
        if let Some(l) = self.hyprbars_exclude.as_ref().filter(|l| !l.is_empty()) {
            let l: Vec<String> = l.iter().map(|s| q(s)).collect();
            cfg.push(format!("hyprbars_exclude = {{ {} }}", l.join(", ")));
        }
        if let Some(v) = self.window_profile {
            cfg.push(format!("window_profile = {}", q(v.as_str())));
        }
        if let Some(v) = self.full_desktop_style {
            cfg.push(format!("full_desktop_style = {}", q(v.as_str())));
        }
        if let Some(l) = self
            .desktop_styles
            .as_ref()
            .and_then(crate::window_profile::styles_lua)
        {
            cfg.push(format!("desktop_styles = {l}"));
        }
        if let Some(v) = self.show_on {
            cfg.push(format!("show_on = {}", q(v.as_str())));
        }
        if let Some(v) = self.mode {
            cfg.push(format!("mode = {}", q(mode_str(v))));
        }
        if let Some(v) = self.glass_opacity {
            cfg.push(format!("glass_opacity = {}", num(v)));
        }
        if let Some(v) = self.icon_scope {
            cfg.push(format!("icon_scope = {}", q(v.as_str())));
        }
        if let Some(v) = self.workspace_selector {
            cfg.push(format!("workspace_selector = {}", q(v.as_str())));
        }
        if let Some(v) = self.icon_double_click {
            cfg.push(format!("icon_double_click = {v}"));
        }
        if let Some(v) = self.reduced_transparency {
            cfg.push(format!("reduced_transparency = {v}"));
        }
        if let Some(v) = self.reduced_motion {
            cfg.push(format!("reduced_motion = {v}"));
        }
        if let Some(v) = self.keyboard_access {
            cfg.push(format!("keyboard_access = {v}"));
        }
        if let Some(v) = self.increase_contrast {
            cfg.push(format!("increase_contrast = {v}"));
        }
        if let Some(v) = self.text_scale {
            cfg.push(format!("text_scale = {}", num(v)));
        }
        if let Some(v) = self.screen_reader {
            cfg.push(format!("screen_reader = {v}"));
        }
        if let Some(v) = self.close_on_launch {
            cfg.push(format!("close_on_launch = {v}"));
        }
        if let Some(v) = self.advanced_settings {
            cfg.push(format!("advanced_settings = {v}"));
        }
        if let Some(v) = self.tour_seen {
            cfg.push(format!("tour_seen = {v}"));
        }
        if let Some(v) = &self.app_themes {
            let l: Vec<String> = v.iter().map(|x| q(x)).collect();
            cfg.push(format!("app_themes = {{ {} }}", l.join(", ")));
        }
        if let Some(v) = self.transition {
            cfg.push(format!("transition = {}", q(v.as_str())));
        }
        if let Some(v) = self.fade_ms {
            cfg.push(format!("fade_ms = {v}"));
        }
        if let Some(v) = self.crossfade_ms {
            cfg.push(format!("crossfade_ms = {v}"));
        }
        if let Some(v) = self.running_apps {
            cfg.push(format!("running_apps = {}", q(v.as_str())));
        }
        if let Some(v) = self.assistant_mode {
            cfg.push(format!("assistant_mode = {}", q(v.as_str())));
        }
        if let Some(list) = &self.ai_services {
            let items: Vec<String> = list
                .iter()
                .map(|s| {
                    format!(
                        "{{ id = {}, kind = {}, name = {}, endpoint = {}, model = {} }}",
                        q(&s.id),
                        q(s.kind.as_str()),
                        q(&s.name),
                        q(&s.endpoint),
                        q(&s.model)
                    )
                })
                .collect();
            cfg.push(format!("ai_services = {{ {} }}", items.join(", ")));
        }
        if !self.ai_use.is_empty() {
            let f: Vec<String> = self
                .ai_use
                .iter()
                .map(|(c, v)| format!("{c} = {}", q(v)))
                .collect();
            cfg.push(format!("ai_use = {{ {} }}", f.join(", ")));
        }
        if let Some(v) = self.launcher_smartui {
            cfg.push(format!("launcher_smartui = {v}"));
        }
        if let Some(v) = &self.smartui_style {
            cfg.push(format!("smartui_style = {}", q(v)));
        }
        if let Some(v) = self.smartui_auto {
            cfg.push(format!("smartui_auto = {v}"));
        }
        if let Some(v) = &self.language {
            cfg.push(format!("language = {}", q(v)));
        }
        if let Some(v) = self.renderer {
            cfg.push(format!("renderer = {}", q(v.id())));
        }
        if let Some(v) = self.gpu {
            cfg.push(format!("gpu = {}", q(v.id())));
        }
        if let Some(v) = self.hyprland_gpu.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("hyprland_gpu = {}", q(v)));
        }
        if let Some(v) = self.file_dialog.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("file_dialog = {}", q(v)));
        }
        if let Some(v) = self.dialog_backdrop.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("dialog_backdrop = {}", q(v)));
        }
        if let Some(v) = self.settings_layout.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("settings_layout = {}", q(v)));
        }
        for (k, v) in [
            ("locale_apps", &self.locale_apps),
            ("locale_formats", &self.locale_formats),
            ("locale_first_weekday", &self.locale_first_weekday),
            ("locale_hours", &self.locale_hours),
        ] {
            if let Some(v) = v.as_ref().filter(|v| !v.is_empty()) {
                cfg.push(format!("{k} = {}", q(v)));
            }
        }
        if let Some(v) = self.install_mode.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("install_mode = {}", q(v)));
        }
        if let Some(v) = self.font_rendering.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("font_rendering = {}", q(v)));
        }
        if let Some(v) = self.app_scaling.as_ref().filter(|v| !v.is_empty()) {
            cfg.push(format!("app_scaling = {}", q(v)));
        }
        if let Some(v) = self.worker_threads {
            cfg.push(format!("worker_threads = {v}"));
        }
        if let Some(fx) = self.fx.as_ref().filter(|f| !f.is_empty()) {
            cfg.push(format!("fx = {}", fx.to_lua()));
        }
        if let Some(h) = self.hypr.as_ref().filter(|h| !h.is_empty()) {
            cfg.push(format!("hypr = {}", h.to_lua()));
        }
        if let Some(t) = &self.tiling {
            if let Some(l) = &t.layout {
                cfg.push(format!("layout = {}", q(l)));
            }
            if !t.workspaces.is_empty() {
                let f: Vec<String> = t
                    .workspaces
                    .iter()
                    .map(|(w, l)| format!("[{}] = {}", q(w), q(l)))
                    .collect();
                cfg.push(format!("layout_workspaces = {{ {} }}", f.join(", ")));
            }
            if !t.screens.is_empty() {
                let f: Vec<String> = t
                    .screens
                    .iter()
                    .map(|(screen, s)| {
                        let shape = s.shape.map(|u| format!("universe = {}", q(u.name())));
                        let count = s.count.map(|n| format!("count = {n}"));
                        let own: Vec<String> = shape.into_iter().chain(count).collect();
                        format!("[{}] = {{ {} }}", q(screen), own.join(", "))
                    })
                    .collect();
                cfg.push(format!("screen_workspaces = {{ {} }}", f.join(", ")));
            }
            for section in crate::tiling::SECTIONS {
                let prefix = format!("{section}.");
                let f: Vec<String> = t
                    .options
                    .iter()
                    .filter_map(|(k, v)| {
                        Some(format!("{} = {}", k.strip_prefix(&prefix)?, v.lua()))
                    })
                    .collect();
                if !f.is_empty() {
                    cfg.push(format!("{section} = {{ {} }}", f.join(", ")));
                }
            }
        }
        if let Some(v) = self.launcher_position {
            cfg.push(format!("launcher_position = {}", q(v.as_str())));
        }
        if let Some(v) = self.launcher_size {
            cfg.push(format!("launcher_size = {v}"));
        }
        if let Some(l) = &self.launcher_pinned {
            let l: Vec<String> = l.iter().map(|a| q(a)).collect();
            cfg.push(format!("launcher_pinned = {{ {} }}", l.join(", ")));
        }
        if let Some(v) = self.launcher_show_settings {
            cfg.push(format!("launcher_show_settings = {v}"));
        }
        if let Some(v) = self.launcher_show_assistant {
            cfg.push(format!("launcher_show_assistant = {v}"));
        }
        if let Some(v) = self.apps_style {
            cfg.push(format!("apps_style = {}", q(v.as_str())));
        }
        if let Some(v) = self.apps_suggestions {
            cfg.push(format!("apps_suggestions = {v}"));
        }
        if let Some(v) = &self.launcher_shape {
            cfg.push(launcher_shape_lua(v));
        }
        if let Some(v) = self.apps_categories {
            cfg.push(format!("apps_categories = {v}"));
        }
        if let Some(v) = self.apps_unified {
            cfg.push(format!("apps_unified = {v}"));
        }
        if let Some(v) = self.lock_blur {
            cfg.push(format!("lock_blur = {v}"));
        }
        if let Some(v) = self.lock_dim {
            cfg.push(format!("lock_dim = {}", num(v)));
        }
        if let Some(p) = &self.lock_image {
            cfg.push(format!("lock_image = {}", q(&tilde(p))));
        }
        for (k, v) in [
            ("lock_show_user", self.lock_show_user),
            ("lock_show_battery", self.lock_show_battery),
            ("lock_show_media", self.lock_show_media),
            ("lock_fingerprint", self.lock_fingerprint),
            ("idle_manage", self.idle_manage),
            ("idle_video", self.idle_video),
            ("idle_wake_volume", self.idle_wake_volume),
        ] {
            if let Some(v) = v {
                cfg.push(format!("{k} = {v}"));
            }
        }
        for (k, v) in [
            ("idle_dim", self.idle_dim),
            ("idle_lock", self.idle_lock),
            ("idle_dpms", self.idle_dpms),
            ("idle_suspend", self.idle_suspend),
            ("idle_screensaver", self.idle_screensaver),
        ] {
            if let Some(v) = v {
                cfg.push(format!("{k} = {v}"));
            }
        }
        if let Some(v) = &self.idle_screensaver_scene {
            cfg.push(format!("idle_screensaver_scene = {}", q(v)));
        }
        for (k, v) in [
            ("idle_lid_battery", self.idle_lid_battery),
            ("idle_lid_ac", self.idle_lid_ac),
            ("idle_lid_docked", self.idle_lid_docked),
        ] {
            if let Some(v) = v {
                cfg.push(format!("{k} = {}", q(v.as_str())));
            }
        }
        if let Some(v) = self.launcher_group {
            cfg.push(format!("launcher_group = {}", q(v.as_str())));
        }
        if let Some(v) = &self.icon_theme {
            cfg.push(format!("icon_theme = {}", q(v)));
        }
        if let Some(v) = self.icon_pack {
            cfg.push(format!("icon_pack = {v}"));
        }
        if let Some(c) = self.icon_pack_accent {
            cfg.push(format!("icon_pack_accent = {}", q(&hex(c))));
        }
        if let Some(v) = &self.font {
            cfg.push(format!("font = {}", q(v)));
        }
        if let Some(v) = self.font_size {
            cfg.push(format!("font_size = {}", num(v)));
        }
        if let Some(v) = self.icon_size {
            grid.push(format!("icon_size = {v}"));
        }
        if let Some(v) = self.cell {
            grid.push(format!("cell = {v}"));
        }
        if !grid.is_empty() {
            cfg.push(format!("grid = {{ {} }}", grid.join(", ")));
        }
        let mut theme: Vec<String> = Vec::new();
        if let Some(n) = &self.theme_name {
            theme.push(format!("name = {}", q(n)));
        }
        for (k, c) in [("fg", self.fg), ("bg", self.bg), ("accent", self.accent)] {
            if let Some(c) = c {
                theme.push(format!("{k} = {}", q(&hex(c))));
            }
        }
        if !self.effects.is_empty() {
            let fx: Vec<String> = self
                .effects
                .iter()
                .map(|(p, e)| {
                    // `adaptive` s'écrit dès qu'il diffère du défaut : un
                    // plafond, ou `false` là où le défaut en a un (barre et
                    // widgets, HIG FON-01) — absent, il serait hérité.
                    let adaptive = match e.adaptive {
                        m if m == p.default_effect().adaptive => String::new(),
                        Some(m) => format!(", adaptive = {}", num(m)),
                        None => ", adaptive = false".to_string(),
                    };
                    let material = e
                        .material
                        .map(|m| format!(", material = {}", q(m.as_str())))
                        .unwrap_or_default();
                    format!(
                        "{} = {{ opacity = {}, blur = {}{}{} }}",
                        p.as_str(),
                        num(e.opacity),
                        e.blur,
                        adaptive,
                        material
                    )
                })
                .collect();
            theme.push(format!("effects = {{ {} }}", fx.join(", ")));
        }
        if !theme.is_empty() {
            cfg.push(format!("theme = {{ {} }}", theme.join(", ")));
        }
        if let Some(c) = self.background {
            cfg.push(format!("background = {}", q(&hex(c))));
        }
        if let Some(n) = self.workspaces {
            cfg.push(format!("workspaces = {n}"));
        }
        if let Some(m) = self.plugin_options.as_ref().filter(|m| !m.is_empty()) {
            let f: Vec<String> = m
                .iter()
                .filter(|(_, o)| !o.is_empty())
                .map(|(p, o)| {
                    let o: Vec<String> = o
                        .iter()
                        .map(|(k, v)| format!("[{}] = {}", q(k), v.lua()))
                        .collect();
                    format!("[{}] = {{ {} }}", q(p), o.join(", "))
                })
                .collect();
            if !f.is_empty() {
                cfg.push(format!("plugin_options = {{ {} }}", f.join(", ")));
            }
        }
        if let Some(m) = self.update_commands.as_ref().filter(|m| !m.is_empty()) {
            let f: Vec<String> = m
                .iter()
                .map(|(src, (c, u))| {
                    format!("[{}] = {{ check = {}, upgrade = {} }}", q(src), q(c), q(u))
                })
                .collect();
            cfg.push(format!("update_commands = {{ {} }}", f.join(", ")));
        }
        if let Some(v) = self.self_update {
            cfg.push(format!("self_update = {}", q(v.as_str())));
        }
        if let Some(v) = self.self_update_hours {
            cfg.push(format!("self_update_hours = {v}"));
        }
        if let Some(m) = self.screen_colors.as_ref() {
            let f: Vec<String> = m
                .iter()
                .filter(|(_, a)| !a.is_default())
                .map(|(k, a)| {
                    let mut v: Vec<String> = crate::colors::FIELDS
                        .iter()
                        .filter_map(|(key, _, _, _, n)| {
                            let x = a.get(key)?;
                            ((x - n).abs() >= 1e-3)
                                .then(|| format!("{key} = {}", (x * 1000.0).round() / 1000.0))
                        })
                        .collect();
                    if !a.calibration.trim().is_empty() {
                        v.push(format!("calibration = {}", q(a.calibration.trim())));
                    }
                    format!("[{}] = {{ {} }}", q(k), v.join(", "))
                })
                .collect();
            if !f.is_empty() {
                cfg.push(format!("screen_colors = {{ {} }}", f.join(", ")));
            }
        }
        if let Some(p) = self.panorama.as_ref() {
            cfg.push(format!("panorama = {}", p.to_lua()));
        }
        if let Some(m) = self.forced_modes.as_ref().filter(|m| !m.is_empty()) {
            let f: Vec<String> = m
                .iter()
                .map(|(k, v)| format!("[{}] = {}", q(k), q(v)))
                .collect();
            cfg.push(format!("forced_modes = {{ {} }}", f.join(", ")));
        }
        if let Some(m) = self.screen_zones.as_ref().filter(|m| !m.is_empty()) {
            let f: Vec<String> = m
                .iter()
                .map(|(k, v)| format!("[{}] = {}", q(k), q(&v.id())))
                .collect();
            cfg.push(format!("screen_zones = {{ {} }}", f.join(", ")));
        }
        if let Some(m) = self.workspace_monitors.as_ref().filter(|m| !m.is_empty()) {
            let f: Vec<String> = m
                .iter()
                .map(|(mon, l)| {
                    let l: Vec<String> = l.iter().map(|w| q(w)).collect();
                    format!("[{}] = {{ {} }}", q(mon), l.join(", "))
                })
                .collect();
            cfg.push(format!("workspace_monitors = {{ {} }}", f.join(", ")));
        }
        if let Some(d) = self.workspace_dedicated.as_ref().filter(|d| !d.is_empty()) {
            let l: Vec<String> = d.iter().map(|m| q(m)).collect();
            cfg.push(format!("workspace_dedicated = {{ {} }}", l.join(", ")));
        }
        if let Some(p) = &self.primary {
            cfg.push(format!("primary = {}", q(p)));
        }
        if let Some(d) = self.disabled_plugins.as_ref().filter(|d| !d.is_empty()) {
            let l: Vec<String> = d.iter().map(|p| q(p)).collect();
            cfg.push(format!("disabled_plugins = {{ {} }}", l.join(", ")));
        }
        if !self.apps.is_empty() {
            let f: Vec<String> = self
                .apps
                .iter()
                .map(|(r, v)| format!("{r} = {}", q(v)))
                .collect();
            cfg.push(format!("apps = {{ {} }}", f.join(", ")));
        }
        if !cfg.is_empty() {
            // Présentation lisible (MLG-146) : réglages rangés en sections
            // commentées, tables longues sur plusieurs lignes. Une clé simple
            // reste sur sa ligne (lecture précoce, `i18n::setting_line`).
            let mut lines: Vec<(usize, usize, String)> = cfg
                .into_iter()
                .enumerate()
                .map(|(i, l)| (section_of(l.split(" =").next().unwrap_or("")), i, l))
                .collect();
            lines.sort_by_key(|(s, i, _)| (*s, *i));
            let _ = writeln!(o, "hd.config({{");
            let mut current = usize::MAX;
            for (s, _, line) in lines {
                if s != current {
                    if current != usize::MAX {
                        let _ = writeln!(o);
                    }
                    let _ = writeln!(o, "    -- {}", crate::i18n::tr(SECTIONS[s]));
                    current = s;
                }
                let _ = writeln!(o, "    {},", pretty_entry(&line, 4));
            }
            let _ = writeln!(o, "}})\n");
        }

        for w in &self.wallpapers {
            let mut f = selector_fields(&w.sel);
            match &w.source {
                WallSource::Path(p) => f.push(format!("path = {}", q(&tilde(p)))),
                WallSource::Color(c) => f.push(format!("color = {}", q(&hex(*c)))),
                WallSource::Rotate {
                    dir,
                    interval,
                    shuffle,
                } => f.push(format!(
                    "rotate = {{ dir = {}, interval = {}, shuffle = {shuffle} }}",
                    q(&tilde(dir)),
                    interval.as_secs()
                )),
            }
            match (w.span, w.span_lock) {
                (true, true) => f.push("span = true".into()),
                (false, true) => f.push("span = \"lock\"".into()),
                (true, false) => f.push("span = \"desktop\"".into()),
                (false, false) => {}
            }
            // Le bureau garde son ajustement s'il n'est pas étalé.
            if !w.span && w.fit != Fit::Cover && !matches!(w.source, WallSource::Color(_)) {
                f.push(format!("fit = {}", q(fit_str(w.fit))));
            }
            let _ = writeln!(o, "hd.wallpaper({{ {} }})", f.join(", "));
        }
        for a in &self.assigns {
            let mut f = vec![match &a.app {
                AppMatch::App(id) => format!("app = {}", q(id)),
                AppMatch::Class(re) => format!("class = {}", q(re)),
            }];
            f.push(format!("workspace = {}", q(&a.workspace)));
            if a.silent {
                f.push("silent = true".into());
            }
            let _ = writeln!(o, "hd.assign({{ {} }})", f.join(", "));
        }
        for d in &self.desktops {
            let mut f = selector_fields(&d.sel);
            if let Some(m) = d.mode {
                f.push(format!("mode = {}", q(mode_str(m))));
            }
            if !d.inherit {
                f.push("inherit = false".into());
            }
            let _ = writeln!(o, "hd.desktop({{ {} }})", f.join(", "));
        }
        if let Some(b) = &self.bar {
            if b.enabled {
                let mut f = Vec::new();
                if let Some(m) = &b.monitors {
                    f.push(format!("monitor = {}", list(m)));
                }
                f.push(format!("position = {}", q(b.position.as_str())));
                f.push(format!("height = {}", b.height));
                f.push(format!("margin = {}", b.margin));
                if b.style != crate::config::BarStyle::default() {
                    f.push(format!("style = {}", q(b.style.as_str())));
                }
                if let Some(shape) = shape_lua(&b.shape) {
                    f.push(shape);
                }
                if b.convex != crate::config::ConvexDef::default() {
                    let c = b.convex;
                    f.push(format!("convex = {{ frame_width = {}, radius = {}, duration = {}, attached_panels = {}, auto_hide = {} }}", c.frame_width, c.radius, c.duration, c.attached_panels, c.auto_hide));
                }
                let zone = |l: &[BarEntry]| -> String {
                    l.iter()
                        .map(|e| {
                            if e.fields.is_empty() {
                                q(&e.type_id)
                            } else {
                                format!("{{ {}, {} }}", q(&e.type_id), e.fields.join(", "))
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                for (zi, name) in ["left", "center", "right"].iter().enumerate() {
                    f.push(format!("{name} = {{ {} }}", zone(&b.zones[zi])));
                }
                if let Some(p) = &b.portrait {
                    f.push(format!(
                        "portrait = {{ left = {{ {} }}, center = {{ {} }}, right = {{ {} }} }}",
                        zone(&p[0]),
                        zone(&p[1]),
                        zone(&p[2])
                    ));
                }
                if b.compact != crate::config::BarCompact::Auto {
                    f.push(format!("compact = {}", q(b.compact.as_str())));
                }
                match b.global_menu {
                    crate::config::GlobalMenu::Auto => {}
                    crate::config::GlobalMenu::On => f.push("global_menu = true".into()),
                    crate::config::GlobalMenu::Off => f.push("global_menu = false".into()),
                }
                let slots: Vec<String> = crate::config::BAR_COLOR_SLOTS
                    .iter()
                    .filter_map(|(k, _)| Some(format!("{k} = {}", q(&b.colors.slot(k)?.to_text()))))
                    .collect();
                if !slots.is_empty() {
                    f.push(format!("colors = {{ {} }}", slots.join(", ")));
                }
                if let Some(o) = b.colors.opacity {
                    f.push(format!("opacity = {:.2}", o.clamp(0.0, 1.0)));
                }
                if !b.colors.modules.is_empty() {
                    let m: Vec<String> = b
                        .colors
                        .modules
                        .iter()
                        .map(|(k, c)| format!("[{}] = {}", q(k), q(&c.to_text())))
                        .collect();
                    f.push(format!("module_colors = {{ {} }}", m.join(", ")));
                }
                let _ = writeln!(o, "hd.bar({{\n    {},\n}})\n", f.join(",\n    "));
            } else {
                let _ = writeln!(o, "hd.bar(false)\n");
            }
        }
        for w in self
            .widgets
            .iter()
            .filter(|w| !w.in_bar && !w.id.starts_with("bar:"))
        {
            let mut f = selector_fields(&w.sel);
            f.insert(0, format!("id = {}", q(&w.id)));
            f.extend(widget_fields(&w.kind));
            f.extend(placement_fields(&w.placement()));
            let _ = writeln!(o, "hd.widget({}, {{ {} }})", q(&w.type_id), f.join(", "));
        }
        for (id, p) in &self.placements {
            let _ = writeln!(
                o,
                "hd.place({}, {{ {} }})",
                q(id),
                placement_fields(p).join(", ")
            );
        }
        for id in self.disabled.keys() {
            let _ = writeln!(o, "hd.disable({})", q(id));
        }
        for i in &self.icons {
            let mut f = selector_fields(&i.sel);
            match &i.kind {
                IconKind::App(a) => f.push(format!("app = {}", q(a))),
                IconKind::Path(p) => f.push(format!("path = {}", q(&tilde(p)))),
                IconKind::Exec { cmd, terminal } => {
                    f.push(format!("exec = {}", q(cmd)));
                    if *terminal {
                        f.push("terminal = true".into());
                    }
                }
            }
            if let Some(l) = &i.label {
                f.push(format!("label = {}", q(l)));
            }
            if let Some(ic) = &i.icon {
                f.push(format!("icon = {}", q(ic)));
            }
            if let Some((c, r)) = i.pos {
                f.push(format!("pos = {{ {c}, {r} }}"));
            }
            let _ = writeln!(o, "hd.icon({{ {} }})", f.join(", "));
        }
        #[cfg(test)]
        crate::config::valeurs::verifier_aller_retour(&o);
        o
    }

    /// Dans `kinesis.db` chez kinesis_desktop, sinon dans `settings.lua` :
    /// écriture atomique (fichier temporaire + renommage) : la surveillance de
    /// la config ne voit jamais un fichier à moitié écrit.
    /// Enregistrement simple ; l'écran Réglages passe par `save_versioned`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn save(&self, config_path: &Path) -> std::io::Result<PathBuf> {
        self.save_versioned(config_path, crate::storage::revision())
    }

    pub fn save_versioned(&self, config_path: &Path, revision: u64) -> std::io::Result<PathBuf> {
        let p = crate::config::lua::settings_path(config_path);
        crate::storage::write(&p, self.to_lua().as_bytes(), revision)?;
        Ok(p)
    }
}

/// Options propres d'un widget intégré, quand elles diffèrent des valeurs par défaut.
fn widget_fields(k: &WidgetKind) -> Vec<String> {
    match k {
        WidgetKind::Clock { format } if format != "%H:%M" => {
            vec![format!("format = {}", q(format))]
        }
        WidgetKind::Media { player } if player != "*" => vec![format!("player = {}", q(player))],
        WidgetKind::System { show } if !is_default_show(show) => {
            vec![format!(
                "show = {{ {} }}",
                show.iter()
                    .map(|i| q(&sys_item_str(i)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )]
        }
        _ => Vec::new(),
    }
}

fn placement_fields(p: &Placement) -> Vec<String> {
    let mut f = vec![
        format!("anchor = {}", q(anchor_str(p.anchor))),
        format!("x = {}", num(p.x)),
        format!("y = {}", num(p.y)),
        format!("size = {}", num(p.size)),
        format!("card = {}", p.card),
    ];
    // Écran : écrit seulement s'il diffère du défaut (l'écran principal).
    if p.screen != crate::config::WidgetScreen::Primary {
        f.push(format!("screen = {}", q(p.screen.as_str())));
    }
    if p.if_missing != crate::config::IfMissing::Primary {
        f.push(format!("if_missing = {}", q(p.if_missing.as_str())));
    }
    // Taille : écrite seulement si elle n'est pas la moyenne (HIG SYS-15).
    if p.family != crate::config::WidgetFamily::Medium {
        f.push(format!("family = {}", q(p.family.as_str())));
    }
    f
}

pub fn anchor_str(a: Anchor) -> &'static str {
    match a {
        Anchor::TopLeft => "top-left",
        Anchor::Top => "top",
        Anchor::TopRight => "top-right",
        Anchor::Left => "left",
        Anchor::Center => "center",
        Anchor::Right => "right",
        Anchor::BottomLeft => "bottom-left",
        Anchor::Bottom => "bottom",
        Anchor::BottomRight => "bottom-right",
    }
}

fn sys_item_str(i: &SysItem) -> String {
    match i {
        SysItem::Cpu => "cpu".into(),
        SysItem::Ram => "ram".into(),
        SysItem::Load => "load".into(),
        SysItem::Uptime => "uptime".into(),
        SysItem::Disk(m) => format!("disk:{m}"),
    }
}

fn is_default_show(s: &[SysItem]) -> bool {
    s == [SysItem::Cpu, SysItem::Ram, SysItem::Disk("/".into())]
}

fn q(s: &str) -> String {
    format!("\"{}\"", lua_escape(s))
}

fn num(v: f32) -> String {
    format!("{}", (v * 100.0).round() / 100.0)
}

pub fn hex(c: Rgba) -> String {
    if c.3 == 255 {
        format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c.0, c.1, c.2, c.3)
    }
}

fn mode_str(m: Mode) -> &'static str {
    match m {
        Mode::Opaque => "opaque",
        Mode::Glass => "glass",
    }
}

pub fn fit_str(f: Fit) -> &'static str {
    match f {
        Fit::Cover => "cover",
        Fit::Contain => "contain",
        Fit::Fill => "fill",
        Fit::Center => "center",
    }
}

/// `$HOME/x` → `~/x`, plus lisible dans le fichier généré.
pub(crate) fn tilde(p: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    p.display().to_string()
}

fn list(v: &[String]) -> String {
    if v.len() == 1 {
        q(&v[0])
    } else {
        format!(
            "{{ {} }}",
            v.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ")
        )
    }
}

fn selector_fields(s: &Selector) -> Vec<String> {
    let mut f = Vec::new();
    if let Some(w) = &s.workspaces {
        f.push(format!("workspace = {}", list(w)));
    }
    if let Some(m) = &s.monitors {
        f.push(format!("monitor = {}", list(m)));
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::lua::load_chunks;
    use std::time::Duration;

    #[test]
    fn controls_widget_round_trips_on_desktop_and_in_bar() {
        let config = load_chunks(&[(
            "hd.widget('controls',{id='center',anchor='bottom-left',x=18,screen='all'}) hd.bar({right={'controls'}})".into(),
            "settings.lua".into(), Origin::Settings,
        )], Path::new("/cfg")).unwrap().config;
        let settings = Settings::from_config(&config);
        assert_eq!(settings.widgets.len(), 1);
        assert_eq!(settings.widgets[0].id, "center");
        let generated = settings.to_lua();
        assert!(
            !generated.contains("bar:controls:"),
            "internal dependencies must not be persisted"
        );
        let again = load_chunks(
            &[(generated, "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        let center = again.widgets.iter().find(|w| w.id == "center").unwrap();
        assert!(matches!(center.kind, WidgetKind::Controls));
        assert_eq!(center.anchor, Anchor::BottomLeft);
        assert_eq!(center.x, 18.0);
        assert_eq!(center.screen, crate::config::WidgetScreen::All);
        assert!(!center.in_bar);
        assert_eq!(
            BarSettings::from_config(&again).zones[2][0].type_id,
            "controls"
        );
        assert_eq!(
            again
                .widgets
                .iter()
                .filter(|w| matches!(w.kind, WidgetKind::Controls))
                .count(),
            2
        );
    }

    #[test]
    fn standalone_settings_keep_user_widget_placements() {
        let source = "hd.place('calendar#0',{anchor='right',x=16,y=-416,size=0,card=true})";
        let loaded = load_chunks(
            &[(source.into(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        let settings = Settings::from_config(&loaded);
        assert_eq!(settings.placements["calendar#0"].y, -416.0);
        let again = load_chunks(
            &[(settings.to_lua(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(again.placements, loaded.placements);
    }

    #[test]
    fn bar_modules_are_never_reserialized_as_desktop_widgets() {
        let legacy = r#"hd.bar({ center={ 'clock' }, right={ 'media','volume' } })
            hd.widget('clock',{ id='bar:center:1' })
            hd.widget('media',{ id='bar:right:1' })
            hd.widget('calendar',{ id='calendar' })"#;
        let config = load_chunks(
            &[(legacy.into(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(config.widgets.iter().filter(|w| w.in_bar).count(), 2);
        let mut settings = Settings::from_config(&config);
        assert_eq!(
            settings
                .widgets
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["calendar"]
        );
        // Même un état mémoire pollué par l'ancienne version est assaini à l'écriture.
        settings
            .widgets
            .extend(config.widgets.iter().filter(|w| w.in_bar).cloned());
        let generated = settings.to_lua();
        assert!(!generated.contains("id = \"bar:"));
        let reloaded = load_chunks(
            &[(generated, "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(reloaded.widgets.len(), 3);
        assert_eq!(reloaded.widgets.iter().filter(|w| w.in_bar).count(), 2);
    }

    #[test]
    fn font_selection_survives_save_and_respects_user_overrides() {
        let settings = Settings {
            font: Some("Adwaita Sans".into()),
            font_size: Some(15.5),
            ..Settings::default()
        };
        let loaded = load_chunks(
            &[(settings.to_lua(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(Settings::from_config(&loaded), settings);
        assert_eq!(
            settings.apply_to(&Config::default()).general.font_size,
            15.5
        );
        let user = load_chunks(
            &[(
                "hd.config({ font='Noto Sans', font_size=18 })".into(),
                "config.lua".into(),
                Origin::User,
            )],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(
            settings.apply_to(&user).general.font.as_deref(),
            Some("Noto Sans")
        );
        assert_eq!(settings.apply_to(&user).general.font_size, 18.0);
    }

    /// Fournisseurs IA et fonction → fournisseur ; l'ancienne forme à un
    /// seul fournisseur (`ai_provider`) est reprise, puis réécrite.
    #[test]
    fn fournisseurs_ia_aller_retour() {
        use crate::ai_services::{Provider, Service};
        let mut ai_use = BTreeMap::new();
        ai_use.insert("smartui".to_string(), "claude-perso".to_string());
        let settings = Settings {
            ai_services: Some(vec![Service {
                id: "claude-perso".into(),
                name: "Claude \"perso\"".into(),
                kind: Provider::Anthropic,
                endpoint: String::new(),
                model: "claude-sonnet-5-5".into(),
            }]),
            ai_use,
            ..Settings::default()
        };
        let load = |lua: String| {
            load_chunks(
                &[(lua, "settings.lua".into(), Origin::Settings)],
                Path::new("/cfg"),
            )
            .unwrap()
            .config
        };
        let loaded = load(settings.to_lua());
        assert_eq!(Settings::from_config(&loaded), settings);
        let ai = &loaded.general.ai;
        assert_eq!(ai.for_consumer("smartui").model(), "claude-sonnet-5-5");
        assert_eq!(ai.for_consumer("smartui").label(), "Claude \"perso\"");
        // Ancienne forme.
        let old = load("hd.config({ ai_provider = \"zai\", ai_model = \"glm-4.5v\" })".into());
        assert_eq!(old.general.ai.for_consumer("smartui").id, "zai");
        assert_eq!(old.general.ai.for_consumer("smartui").model(), "glm-4.5v");
        let rewritten = Settings::from_config(&old).to_lua();
        assert!(rewritten.contains("ai_services") && !rewritten.contains("ai_provider"));
        assert_eq!(load(rewritten).general.ai, old.general.ai);
        let lyra = load("hd.config({ ai_provider = \"lyra\" })".into());
        assert_eq!(lyra.general.ai.for_consumer("smartui").id, "lyra");
        // Identifiant réservé ou invalide : refusé.
        for bad in ["lyra", "Majuscule", ""] {
            let lua = format!(
                "hd.config({{ ai_services = {{ {{ id = \"{bad}\", kind = \"openai\" }} }} }})"
            );
            assert!(
                load_chunks(
                    &[(lua, "settings.lua".into(), Origin::Settings)],
                    Path::new("/cfg")
                )
                .is_err(),
                "{bad}"
            );
        }
    }

    /// Écran des widgets : principal par défaut, un écran nommé, tous ;
    /// écran débranché → principal ou masqué. Aller-retour par settings.lua,
    /// widget des réglages comme widget de hyprdesk.lua (hd.place).
    #[test]
    fn ecran_des_widgets() {
        use crate::config::{IfMissing, WidgetScreen};
        let load = |chunks: &[(String, &str, Origin)]| {
            let c: Vec<(String, String, Origin)> = chunks
                .iter()
                .map(|(l, n, o)| (l.clone(), n.to_string(), *o))
                .collect();
            load_chunks(&c, Path::new("/cfg")).unwrap().config
        };
        let user =
            r#"hd.widget("clock") hd.widget("calendar", { screen = "DP-2", if_missing = "hide" })"#;
        let cfg = load(&[(user.into(), "hyprdesk.lua", Origin::User)]);
        let clock = cfg.widgets.iter().find(|w| w.type_id == "clock").unwrap();
        let cal = cfg
            .widgets
            .iter()
            .find(|w| w.type_id == "calendar")
            .unwrap();
        assert_eq!(clock.screen, WidgetScreen::Primary);
        assert_eq!(
            (cal.screen.clone(), cal.if_missing),
            (WidgetScreen::Named("DP-2".into()), IfMissing::Hide)
        );
        let both = ["DP-1", "DP-2"];
        assert!(
            clock.on_screen("DP-1", Some("DP-1"), &both)
                && !clock.on_screen("DP-2", Some("DP-1"), &both)
        );
        assert!(
            cal.on_screen("DP-2", Some("DP-1"), &both)
                && !cal.on_screen("DP-1", Some("DP-1"), &both)
        );
        // DP-2 débranché : masqué ; avec if_missing = primary, sur l'écran principal.
        assert!(!cal.on_screen("DP-1", Some("DP-1"), &["DP-1"]));
        let mut c2 = cal.clone();
        c2.if_missing = IfMissing::Primary;
        assert!(c2.on_screen("DP-1", Some("DP-1"), &["DP-1"]));
        c2.screen = WidgetScreen::All;
        assert!(c2.on_screen("DP-2", Some("DP-1"), &both));
        // Réglages : l'horloge (hyprdesk.lua) passe sur tous les écrans → hd.place.
        let mut s = Settings::from_config(&cfg);
        let mut p = clock.placement();
        p.screen = WidgetScreen::All;
        s.place_widget(&clock.id, p);
        let lua = s.to_lua();
        assert!(lua.contains("screen = \"all\""), "{lua}");
        let again = load(&[
            (lua, "settings.lua", Origin::Settings),
            (user.into(), "hyprdesk.lua", Origin::User),
        ]);
        let clock2 = again.widgets.iter().find(|w| w.type_id == "clock").unwrap();
        assert_eq!(clock2.screen, WidgetScreen::All);
    }

    /// Taille d'un widget (`family`) : moyenne par défaut, lue dans
    /// hyprdesk.lua, refusée si inconnue, refusée hors des widgets qui
    /// l'admettent, et posée par les réglages (hd.place) (HIG SYS-15).
    #[test]
    fn taille_des_widgets() {
        use crate::config::WidgetFamily;
        let load = |chunks: &[(String, &str, Origin)]| {
            let c: Vec<(String, String, Origin)> = chunks
                .iter()
                .map(|(l, n, o)| (l.clone(), n.to_string(), *o))
                .collect();
            load_chunks(&c, Path::new("/cfg"))
        };
        let user = r#"hd.widget("clock") hd.widget("system", { family = "large" })"#;
        let cfg = load(&[(user.into(), "hyprdesk.lua", Origin::User)])
            .unwrap()
            .config;
        let clock = cfg.widgets.iter().find(|w| w.type_id == "clock").unwrap();
        let system = cfg.widgets.iter().find(|w| w.type_id == "system").unwrap();
        assert_eq!(
            clock.family,
            WidgetFamily::Medium,
            "défaut : l'affichage actuel"
        );
        assert_eq!(system.family, WidgetFamily::Large);
        assert!(
            load(&[(
                r#"hd.widget("clock", { family = "géant" })"#.into(),
                "hyprdesk.lua",
                Origin::User
            )])
            .is_err(),
            "taille inconnue"
        );
        assert!(
            load(&[(
                r#"hd.widget("command", { exec = "true", family = "large" })"#.into(),
                "hyprdesk.lua",
                Origin::User
            )])
            .is_err(),
            "le widget commande n'a qu'une taille"
        );
        // Réglages : l'horloge passe en petit → hd.place, relu.
        let mut s = Settings::from_config(&cfg);
        let mut p = clock.placement();
        p.family = WidgetFamily::Small;
        s.place_widget(&clock.id, p);
        let lua = s.to_lua();
        assert!(lua.contains("family = \"small\""), "{lua}");
        let again = load(&[
            (lua, "settings.lua", Origin::Settings),
            (user.into(), "hyprdesk.lua", Origin::User),
        ])
        .unwrap()
        .config;
        let clock2 = again.widgets.iter().find(|w| w.type_id == "clock").unwrap();
        assert_eq!(clock2.family, WidgetFamily::Small);
        // Taille moyenne : rien d'écrit.
        let mut s = Settings::from_config(&cfg);
        s.place_widget(&clock.id, clock.placement());
        assert!(!s.to_lua().contains("family"), "{}", s.to_lua());
        // Widget des réglages : la taille fait l'aller-retour par hd.widget.
        let mine = r#"hd.widget("calendar", { family = "xlarge" })"#;
        let cfg = load(&[(mine.into(), "settings.lua", Origin::Settings)])
            .unwrap()
            .config;
        let lua = Settings::from_config(&cfg).to_lua();
        assert!(lua.contains("family = \"xlarge\""), "{lua}");
        let back = load(&[(lua, "settings.lua", Origin::Settings)])
            .unwrap()
            .config;
        assert_eq!(back.widgets[0].family, WidgetFamily::XLarge);
        // hd.place ne pose pas de taille sur un widget qui n'en a qu'une.
        let cmd = r#"hd.widget("command", { id = "c", exec = "true" }) hd.place("c", { family = "large" })"#;
        let cfg = load(&[(cmd.into(), "hyprdesk.lua", Origin::User)])
            .unwrap()
            .config;
        assert_eq!(cfg.widgets[0].family, WidgetFamily::Medium);
    }

    #[test]
    fn aller_retour_lua() {
        let mut s = Settings {
            key_toggle: Some("SUPER + SHIFT + D".into()),
            key_launcher: Some("SUPER + ALT + L".into()),
            key_hide: Some(String::new()),
            key_settings: Some(String::new()),
            suspend_binds: Some(false),
            float_launched: Some(false),
            hyprbars_exclude: Some(vec!["org.gnome.Nautilus".into()]),
            window_profile: Some(crate::window_profile::Profile::Macos),
            full_desktop_style: Some(crate::window_profile::Style::Custom),
            desktop_styles: Some({
                let mut all = crate::window_profile::Styles::default();
                all.windows.edges = false;
                all.macos.focus.mode = crate::config::FocusMode::Mouse;
                all
            }),
            focus: Some(crate::config::DesktopFocus {
                mode: crate::config::FocusMode::Mouse,
                threshold: 20,
                swallow_click: true,
                on_activate: true,
                on_close: crate::config::FocusOnClose::Cursor,
            }),
            show_on: Some(ShowOn::Focused),
            mode: Some(Mode::Glass),
            glass_opacity: Some(0.5),
            close_on_launch: Some(false),
            advanced_settings: Some(true),
            tour_seen: Some(true),
            app_themes: Some(["kitty".to_string()].into()),
            fade_ms: Some(300),
            transition: Some(Transition::Slide),
            crossfade_ms: Some(1200),
            running_apps: Some(RunningApps::Workspace),
            launcher_group: Some(crate::config::LauncherGroup::App),
            launcher_position: Some(crate::config::LauncherPosition::Left),
            launcher_size: Some(56),
            launcher_pinned: Some(vec!["firefox".into(), "kitty".into()]),
            launcher_show_settings: Some(false),
            lock_blur: Some(false),
            lock_dim: Some(0.5),
            lock_image: Some("/img/verrou.png".into()),
            lock_show_media: Some(false),
            idle_manage: Some(true),
            idle_suspend: Some(1800),
            icon_theme: Some("Papirus-Dark".into()),
            icon_size: Some(64),
            cell: Some(112),
            accent: Some(Rgba(0xff, 0x80, 0xbf, 0xff)),
            ..Default::default()
        };
        s.set_wallpaper(
            Selector::default(),
            WallSource::Path("/img/l'été \"a\".jpg".into()),
            Fit::Contain,
        );
        s.set_wallpaper(
            Selector {
                workspaces: Some(vec!["3".into()]),
                monitors: None,
            },
            WallSource::Rotate {
                dir: "/img".into(),
                interval: Duration::from_secs(600),
                shuffle: true,
            },
            Fit::Cover,
        );
        s.set_wallpaper(
            Selector {
                workspaces: None,
                monitors: Some(vec!["DP-1".into()]),
            },
            WallSource::Color(Rgba(1, 2, 3, 255)),
            Fit::Cover,
        );
        s.set_workspace_mode("4", Some(Mode::Opaque));
        s.add_app("firefox", Selector::default());
        s.add_app(
            "code",
            Selector {
                workspaces: Some(vec!["2".into()]),
                monitors: None,
            },
        );
        s.add_app("firefox", Selector::default()); // doublon ignoré
        s.workspaces = Some(7);
        s.workspace_monitors = Some(BTreeMap::from([
            ("HDMI-A-2".to_string(), vec!["1".into(), "2".into()]),
            ("primary".to_string(), vec!["6".into()]),
        ]));
        s.workspace_dedicated = Some(["HDMI-A-2".to_string()].into());
        let mut t = crate::tiling::Tiling {
            layout: Some("centered".into()),
            ..Default::default()
        };
        t.workspaces.insert("3".into(), "monocle".into());
        t.workspaces.insert("name:web".into(), "lua:mien".into());
        t.screens.insert(
            "DP-4".into(),
            crate::univers::Space {
                shape: Some(crate::univers::Shape::Globe),
                count: Some(6),
            },
        );
        t.options.insert(
            "dwindle.preserve_split".into(),
            crate::tiling::OptValue::Bool(true),
        );
        t.options.insert(
            "master.orientation".into(),
            crate::tiling::OptValue::Str("center".into()),
        );
        t.options
            .insert("master.mfact".into(), crate::tiling::OptValue::Num(0.6));
        t.options.insert(
            "dwindle.force_split".into(),
            crate::tiling::OptValue::Num(2.0),
        );
        s.tiling = Some(t);
        s.primary = Some("DP-1".into());
        s.apps.insert("ai".into(), "claude".into());
        s.apps.insert("browser".into(), "brave-browser".into());
        s.show_on = Some(ShowOn::Primary);
        s.set_assign(AppMatch::App("firefox".into()), "2", false);
        s.set_assign(AppMatch::Class(r"^(org\.telegram\..*)$".into()), "5", true);
        s.set_assign(AppMatch::App("firefox".into()), "3", true); // remplace
        assert_eq!(s.assigns.len(), 2);

        let lua = s.to_lua();
        let cfg = load_chunks(
            &[(lua.clone(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap_or_else(|e| panic!("{e}\n{lua}"))
        .config;
        assert_eq!(Settings::from_config(&cfg), s, "\n{lua}");
    }

    /// Couleurs et transparence de la barre : aller-retour par settings.lua.
    #[test]
    fn couleurs_de_la_barre() {
        let mut s = Settings::default();
        let b = s.bar.get_or_insert_with(BarSettings::default);
        b.colors.text = Some(crate::config::ColorRef::Fixed(Rgba(0x80, 0xff, 0xea, 0xff)));
        b.colors.critical = Some(crate::config::ColorRef::Fixed(Rgba(0xff, 0, 0, 0xff)));
        b.colors.opacity = Some(0.35);
        b.colors.modules.insert(
            "clock".into(),
            crate::config::ColorRef::Fixed(Rgba(0xff, 0x80, 0xbf, 0xff)),
        );
        // Couleurs qui suivent le mode (MLG-263) : slot du pack, paire.
        b.colors.accent = Some(crate::config::ColorRef::Slot("active".into()));
        b.colors.background = Some(crate::config::ColorRef::Pair {
            dark: Rgba(0x1c, 0x20, 0x28, 0xff),
            light: Rgba(0xf5, 0xf7, 0xfa, 0xff),
        });
        b.colors.modules.insert(
            "volume".into(),
            crate::config::ColorRef::Slot("focus".into()),
        );
        s.effects.insert(
            crate::config::Place::Bar,
            crate::config::Effect {
                opacity: 0.58,
                blur: true,
                adaptive: Some(0.92),
                material: None,
            },
        );
        let lua = s.to_lua();
        assert!(lua.contains("adaptive = 0.92"), "{lua}");
        // Un plafond coupé là où le défaut en a un s'écrit `false` : absent,
        // il serait hérité (HIG FON-01).
        s.effects.insert(
            crate::config::Place::Widgets,
            crate::config::Effect {
                opacity: 0.8,
                blur: false,
                adaptive: None,
                material: None,
            },
        );
        let lua = s.to_lua();
        assert!(
            lua.contains("widgets = { opacity = 0.8, blur = false, adaptive = false }"),
            "{lua}"
        );
        // Matériau d'une surface (MLG-336) : écrit, puis relu tel quel.
        s.effects.insert(
            crate::config::Place::Dock,
            crate::config::Material::GlassClear.effect(),
        );
        let lua = s.to_lua();
        assert!(lua.contains(r#"material = "glass_clear""#), "{lua}");
        let back = s.apply_to(&crate::config::Config::default());
        assert_eq!(
            back.general
                .theme
                .effect(crate::config::Place::Dock)
                .material,
            Some(crate::config::Material::GlassClear)
        );
        assert!(lua.contains("adaptive = 0.92"), "{lua}");
        assert!(lua.contains("accent = \"active\""), "{lua}");
        assert!(lua.contains("\"#1c2028/#f5f7fa\""), "{lua}");
        assert!(lua.contains("opacity = 0.35"), "{lua}");
        let cfg = load_chunks(
            &[(lua.clone(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap_or_else(|e| panic!("{e}\n{lua}"))
        .config;
        assert_eq!(
            cfg.general.theme.effect(crate::config::Place::Bar).adaptive,
            Some(0.92),
            "\n{lua}"
        );
        let back = Settings::from_config(&cfg).bar.unwrap().colors;
        assert_eq!(back, s.bar.unwrap().colors, "\n{lua}");
        // Clé inconnue refusée.
        let bad = "hd.bar({ colors = { texte = '#ffffff' } })";
        assert!(
            load_chunks(
                &[(bad.into(), "x.lua".into(), Origin::User)],
                Path::new("/cfg")
            )
            .is_err()
        );
    }

    /// Fichier, dossier ou application déposés : l'icône qui convient, pas de doublon.
    #[test]
    fn icones_deposees() {
        let mut s = Settings::default();
        let dir = std::env::temp_dir();
        assert_eq!(
            s.add_dropped(&dir, Selector::default()).as_deref(),
            Some(format!("path:{}", tilde(&dir)).as_str())
        );
        assert_eq!(s.icons[0].icon.as_deref(), Some("folder"));
        assert_eq!(
            s.add_dropped(&dir, Selector::default()),
            None,
            "pas de doublon"
        );
        let id = s
            .add_dropped(
                std::path::Path::new("/home/moi/photo.JPG"),
                Selector::default(),
            )
            .unwrap();
        let i = s.icons.iter().find(|i| i.id == id).unwrap();
        assert_eq!(i.icon.as_deref(), Some("image-x-generic"));
        assert_eq!(i.label.as_deref(), Some("photo.JPG"));
        let id = s
            .add_dropped(
                std::path::Path::new("/usr/share/applications/firefox.desktop"),
                Selector::default(),
            )
            .unwrap();
        assert_eq!(id, "app:firefox");
        assert!(matches!(&s.icons.last().unwrap().kind, IconKind::App(a) if a == "firefox"));
        // Un .desktop hors des dossiers d'applications reste un fichier.
        let id = s
            .add_dropped(
                std::path::Path::new("/tmp/lanceur.desktop"),
                Selector::default(),
            )
            .unwrap();
        assert!(id.starts_with("path:"));
        // Aller-retour par settings.lua.
        let lua = s.to_lua();
        let cfg = load_chunks(
            &[(lua.clone(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap_or_else(|e| panic!("{e}\n{lua}"))
        .config;
        assert_eq!(Settings::from_config(&cfg).icons, s.icons, "\n{lua}");
    }

    #[test]
    fn widgets_et_placements_aller_retour() {
        let user = r#"hd.widget("clock", { format = "%H:%M:%S" })"#;
        let mut s = Settings::default();
        let id = s.add_widget("calendar", Anchor::Right, &[]);
        assert_eq!(id, "calendar");
        assert_eq!(s.add_widget("calendar", Anchor::Right, &[]), "calendar-2");
        s.remove_widget("calendar-2");
        s.place_widget(
            "calendar",
            Placement {
                family: Default::default(),
                anchor: Anchor::Center,
                x: 12.0,
                y: -40.0,
                size: 18.0,
                card: false,
                screen: Default::default(),
                if_missing: Default::default(),
            },
        );
        s.place_widget(
            "clock#0",
            Placement {
                family: Default::default(),
                anchor: Anchor::Top,
                x: 0.0,
                y: 8.0,
                size: 0.0,
                card: true,
                screen: Default::default(),
                if_missing: Default::default(),
            },
        );
        let lua = s.to_lua();
        let chunks = |l: String| {
            vec![
                (l, "settings.lua".to_string(), Origin::Settings),
                (user.to_string(), "u.lua".to_string(), Origin::User),
            ]
        };
        let cfg = load_chunks(&chunks(lua.clone()), Path::new("/cfg"))
            .unwrap_or_else(|e| panic!("{e}\n{lua}"))
            .config;
        let cal = cfg.widgets.iter().find(|w| w.id == "calendar").unwrap();
        assert_eq!(
            (cal.anchor, cal.x, cal.y, cal.card),
            (Anchor::Center, 12.0, -40.0, false)
        );
        let clock = cfg.widgets.iter().find(|w| w.id == "clock#0").unwrap();
        assert_eq!((clock.anchor, clock.y), (Anchor::Top, 8.0));
        let back = Settings::from_config(&cfg);
        assert_eq!(back.widgets.len(), 1);
        assert_eq!(back.placements, s.placements);
        // Déplacement en direct, identique au rechargement.
        let mut moved = back.clone();
        moved.place_widget(
            "clock#0",
            Placement {
                family: Default::default(),
                anchor: Anchor::BottomLeft,
                x: 4.0,
                y: 4.0,
                size: 30.0,
                card: false,
                screen: Default::default(),
                if_missing: Default::default(),
            },
        );
        let live = moved.apply_to(&cfg);
        let reloaded = load_chunks(&chunks(moved.to_lua()), Path::new("/cfg"))
            .unwrap()
            .config;
        assert_eq!(live.widgets, reloaded.widgets);
    }

    #[test]
    fn desactiver_un_widget_de_l_utilisateur() {
        let user = r#"hd.widget("clock") hd.widget("calendar")"#;
        let chunks = |l: String| {
            vec![
                (l, "settings.lua".to_string(), Origin::Settings),
                (user.to_string(), "u.lua".to_string(), Origin::User),
            ]
        };
        let base = load_chunks(&chunks(String::new()), Path::new("/cfg"))
            .unwrap()
            .config;
        let mut s = Settings::from_config(&base);
        // Éteindre l'horloge (déclarée dans hyprdesk.lua) : elle disparaît, en direct comme au rechargement.
        s.set_widget_type(
            "clock",
            false,
            Anchor::TopRight,
            &["clock#0".to_string()],
            &[],
        );
        let live = s.apply_to(&base);
        let reloaded = load_chunks(&chunks(s.to_lua()), Path::new("/cfg"))
            .unwrap()
            .config;
        assert!(!live.widgets.iter().any(|w| w.type_id == "clock"));
        assert_eq!(live.widgets, reloaded.widgets);
        assert_eq!(
            reloaded.disabled.get("clock#0").map(String::as_str),
            Some("clock")
        );
        // La rallumer réactive celle de l'utilisateur, sans en créer une seconde.
        let mut s2 = Settings::from_config(
            &load_chunks(&chunks(s.to_lua()), Path::new("/cfg"))
                .unwrap()
                .config,
        );
        assert_eq!(
            s2.set_widget_type("clock", true, Anchor::TopRight, &[], &[]),
            None
        );
        let back = load_chunks(&chunks(s2.to_lua()), Path::new("/cfg"))
            .unwrap()
            .config;
        assert_eq!(
            back.widgets.iter().filter(|w| w.type_id == "clock").count(),
            1
        );
        assert!(back.disabled.is_empty());
    }

    /// Bug relevé : éteindre « Lecteur média » rallumait « Système » (et
    /// inversement). settings.lua est relu SEUL pour l'état de l'écran ; la
    /// désactivation d'un widget de hyprdesk.lua s'y perdait.
    #[test]
    fn eteindre_deux_widgets_de_l_utilisateur_l_un_apres_l_autre() {
        let user = r#"hd.widget("system", { anchor = "bottom-right" }) hd.widget("media", { anchor = "bottom-left" })"#;
        let full = |l: &str| {
            load_chunks(
                &[
                    (l.to_string(), "settings.lua".to_string(), Origin::Settings),
                    (user.to_string(), "u.lua".to_string(), Origin::User),
                ],
                Path::new("/cfg"),
            )
            .unwrap()
            .config
        };
        // État de l'écran Réglages : settings.lua relu seul.
        let alone = |l: &str| {
            Settings::from_config(
                &load_chunks(
                    &[(l.to_string(), "settings.lua".to_string(), Origin::Settings)],
                    Path::new("/cfg"),
                )
                .unwrap()
                .config,
            )
        };
        let mut s = alone("");
        s.set_widget_type(
            "system",
            false,
            Anchor::BottomRight,
            &["system#0".into()],
            &[],
        );
        let lua = s.to_lua();
        // Puis on éteint le lecteur média, à partir de l'état relu.
        let mut s = alone(&lua);
        assert_eq!(
            s.disabled.get("system#0").map(String::as_str),
            Some("system")
        );
        s.set_widget_type("media", false, Anchor::BottomLeft, &["media#0".into()], &[]);
        let cfg = full(&s.to_lua());
        assert!(
            !cfg.widgets
                .iter()
                .any(|w| w.type_id == "system" || w.type_id == "media"),
            "les deux restent éteints : {:?}",
            cfg.widgets.iter().map(|w| &w.id).collect::<Vec<_>>()
        );
        // Rallumer le système ne touche pas au lecteur média.
        let mut s = alone(&s.to_lua());
        assert_eq!(
            s.set_widget_type("system", true, Anchor::BottomRight, &[], &[]),
            None
        );
        let cfg = full(&s.to_lua());
        assert!(cfg.widgets.iter().any(|w| w.type_id == "system"));
        assert!(!cfg.widgets.iter().any(|w| w.type_id == "media"));
    }

    #[test]
    fn style_et_marge_de_la_barre_aller_retour() {
        let mut s = Settings {
            bar: Some(BarSettings::default()),
            ..Default::default()
        };
        let b = s.bar.as_mut().unwrap();
        b.style = crate::config::BarStyle::Graphite;
        b.zones = b.style.preset_settings();
        b.margin = 12;
        let lua = s.to_lua();
        let cfg = load_chunks(
            &[(lua.clone(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap_or_else(|e| panic!("{e}\n{lua}"))
        .config;
        assert_eq!(Settings::from_config(&cfg).bar, s.bar, "\n{lua}");
    }

    #[test]
    fn barre_aller_retour() {
        let mut s = Settings {
            bar: Some(BarSettings::default()),
            ..Default::default()
        };
        s.bar.as_mut().unwrap().position = BarPosition::Bottom;
        s.bar.as_mut().unwrap().compact = crate::config::BarCompact::Always;
        s.bar.as_mut().unwrap().global_menu = crate::config::GlobalMenu::On;
        s.bar
            .as_mut()
            .unwrap()
            .zone_mut(5)
            .retain(|e| e.type_id != "media");
        s.bar.as_mut().unwrap().zone_mut(4).clear();
        s.bar.as_mut().unwrap().zones[2].push(BarEntry {
            type_id: "system".into(),
            fields: vec![r#"show = { "cpu" }"#.into()],
        });
        let lua = s.to_lua();
        let cfg = load_chunks(
            &[(lua.clone(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap_or_else(|e| panic!("{e}\n{lua}"))
        .config;
        assert_eq!(Settings::from_config(&cfg).bar, s.bar, "\n{lua}");
        let off = Settings {
            bar: Some(BarSettings {
                enabled: false,
                ..Default::default()
            }),
            ..Default::default()
        };
        let cfg = load_chunks(
            &[(off.to_lua(), "s.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert!(cfg.bar.is_none());
        assert_eq!(
            Settings::from_config(&cfg).bar.map(|b| b.enabled),
            Some(false)
        );
    }

    #[test]
    fn defauts_freedesktop_et_choix_gardes() {
        // MLG-418 : sans valeur, menu global automatique et dialogue de
        // hyprdesk ; un choix explicite (off, none) s'écrit et revient.
        let load = |s: &Settings| {
            let lua = s.to_lua();
            load_chunks(
                &[(lua.clone(), "settings.lua".into(), Origin::Settings)],
                Path::new("/cfg"),
            )
            .unwrap_or_else(|e| panic!("{e}\n{lua}"))
            .config
        };
        let neuf = Settings {
            bar: Some(BarSettings::default()),
            ..Default::default()
        };
        let cfg = load(&neuf);
        assert_eq!(
            cfg.bar.as_ref().map(|b| b.global_menu),
            Some(crate::config::GlobalMenu::Auto)
        );
        assert!(!neuf.to_lua().contains("global_menu"));
        assert_eq!(
            crate::filedialog::choice(&cfg.general.file_dialog),
            Some(crate::filedialog::Backend::Hyprdesk)
        );
        for (menu, ecrit) in [
            (crate::config::GlobalMenu::Off, "global_menu = false"),
            (crate::config::GlobalMenu::On, "global_menu = true"),
        ] {
            let mut s = neuf.clone();
            s.bar.as_mut().unwrap().global_menu = menu;
            s.file_dialog = Some(crate::filedialog::value_of(None));
            assert!(s.to_lua().contains(ecrit), "{}", s.to_lua());
            let cfg = load(&s);
            assert_eq!(cfg.bar.as_ref().map(|b| b.global_menu), Some(menu));
            assert_eq!(cfg.general.file_dialog, "none");
            assert_eq!(crate::filedialog::choice(&cfg.general.file_dialog), None);
            assert_eq!(
                Settings::from_config(&cfg).file_dialog.as_deref(),
                Some("none")
            );
        }
        // valeurs de texte acceptées dans la configuration écrite à la main
        let cfg = load_chunks(
            &[(
                "hd.bar({ global_menu = \"auto\" })".into(),
                "settings.lua".into(),
                Origin::Settings,
            )],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(
            cfg.bar.map(|b| b.global_menu),
            Some(crate::config::GlobalMenu::Auto)
        );
    }

    #[test]
    fn workspace_selector_va_et_vient() {
        let s = Settings {
            workspace_selector: Some(crate::config::WsSelector::Miniatures),
            ..Settings::default()
        };
        let lua = s.to_lua();
        assert!(lua.contains("workspace_selector = \"thumbnails\""));
        let config = load_chunks(
            &[(lua, "s.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(
            config.general.workspace_selector,
            crate::config::WsSelector::Miniatures
        );
        assert_eq!(
            Settings::from_config(&config).workspace_selector,
            Some(crate::config::WsSelector::Miniatures)
        );
        // Défaut : rien d'écrit pour cette clé, le rail du style s'applique.
        assert!(!Settings::default().to_lua().contains("workspace_selector"));
    }

    #[test]
    fn remplacer_et_retirer() {
        let mut s = Settings::default();
        let all = Selector::default();
        s.set_wallpaper(
            all.clone(),
            WallSource::Color(Rgba(0, 0, 0, 255)),
            Fit::Cover,
        );
        s.set_wallpaper(
            all.clone(),
            WallSource::Color(Rgba(9, 9, 9, 255)),
            Fit::Cover,
        );
        assert_eq!(s.wallpapers.len(), 1);
        assert_eq!(
            s.wallpaper(&all).unwrap().source,
            WallSource::Color(Rgba(9, 9, 9, 255))
        );
        s.remove_wallpaper(&all);
        assert!(s.wallpapers.is_empty());
        s.set_workspace_mode("4", Some(Mode::Glass));
        assert_eq!(s.workspace_mode("4"), Some(Mode::Glass));
        s.set_workspace_mode("4", None);
        assert_eq!(s.workspace_mode("4"), None);
    }

    #[test]
    fn enregistrer_puis_charger_avec_la_config_utilisateur() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("hyprdesk.lua");
        std::fs::write(
            &cfg_path,
            r#"hd.config({ fade_ms = 50 }) hd.icon({ app = "kitty" })"#,
        )
        .unwrap();
        let s = Settings {
            fade_ms: Some(400),
            running_apps: Some(RunningApps::All),
            ..Default::default()
        };
        let written = s.save(&cfg_path).unwrap();
        assert_eq!(written, dir.join("hyprdesk/settings.lua"));
        assert!(!dir.join("hyprdesk/settings.lua.tmp").exists());
        let c = crate::config::lua::load_file(&cfg_path).unwrap().config;
        // Le Lua de l'utilisateur garde le dernier mot ; le reste vient des réglages.
        assert_eq!(c.general.fade_ms, 50);
        assert_eq!(c.general.running_apps, RunningApps::All);
        assert_eq!(c.icons.len(), 1);
        assert_eq!(
            Settings::from_config(&crate::config::lua::load_settings_only(&cfg_path).unwrap()),
            s
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn application_en_direct_identique_au_rechargement() {
        let user_src = r##"hd.config({ fade_ms = 50 }) hd.wallpaper({ color = "#222222" }) hd.icon({ app = "kitty" })"##;
        let old = Settings {
            show_on: Some(ShowOn::Focused),
            ..Default::default()
        };
        let base = load_chunks(
            &[
                (old.to_lua(), "settings.lua".into(), Origin::Settings),
                (user_src.into(), "user.lua".into(), Origin::User),
            ],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        let mut new = old.clone();
        new.show_on = Some(ShowOn::All);
        new.fade_ms = Some(900); // surchargé par l'utilisateur : sans effet
        new.running_apps = Some(RunningApps::Workspace);
        new.set_wallpaper(
            Selector::default(),
            WallSource::Color(Rgba(1, 1, 1, 255)),
            Fit::Cover,
        );
        new.add_app("firefox", Selector::default());
        let live = new.apply_to(&base);
        let reloaded = load_chunks(
            &[
                (new.to_lua(), "settings.lua".into(), Origin::Settings),
                (user_src.into(), "user.lua".into(), Origin::User),
            ],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        assert_eq!(live.general, reloaded.general);
        assert_eq!(live.wallpapers, reloaded.wallpapers);
        assert_eq!(live.icons, reloaded.icons);
        assert_eq!(live.general.fade_ms, 50);
        assert_eq!(live.general.show_on, ShowOn::All);
    }

    #[test]
    fn affectations_de_l_utilisateur_l_emportent() {
        let user = r#"hd.config({ workspaces = 4 }) hd.assign({ app = "firefox", workspace = 9 })"#;
        let chunks = |l: String| {
            vec![
                (l, "settings.lua".to_string(), Origin::Settings),
                (user.to_string(), "u.lua".to_string(), Origin::User),
            ]
        };
        let mut s = Settings {
            workspaces: Some(6),
            ..Default::default()
        };
        s.set_assign(AppMatch::App("firefox".into()), "2", false);
        s.set_assign(AppMatch::App("kitty".into()), "1", true);
        let base = load_chunks(&chunks(String::new()), Path::new("/cfg"))
            .unwrap()
            .config;
        let live = s.apply_to(&base);
        let reloaded = load_chunks(&chunks(s.to_lua()), Path::new("/cfg"))
            .unwrap()
            .config;
        assert_eq!(live.assigns, reloaded.assigns);
        assert_eq!(live.general.workspaces, Some(4));
        assert_eq!(reloaded.general.workspaces, Some(4));
        let firefox: Vec<_> = live
            .assigns
            .iter()
            .filter(|a| a.app == AppMatch::App("firefox".into()))
            .collect();
        assert_eq!(firefox.len(), 1);
        assert_eq!(firefox[0].workspace, "9");
        // Retirer le réglage rend la main à Hyprland.
        let only = load_chunks(
            &[(s.to_lua(), "settings.lua".into(), Origin::Settings)],
            Path::new("/cfg"),
        )
        .unwrap()
        .config;
        let off = Settings {
            workspaces: None,
            ..s.clone()
        };
        assert_eq!(off.apply_to(&only).general.workspaces, None);
    }

    #[test]
    fn vide_ne_produit_que_l_entete() {
        let lua = Settings::default().to_lua();
        assert!(
            lua.lines().all(|l| l.starts_with("--") || l.is_empty()),
            "{lua}"
        );
    }

    #[test]
    fn forme_de_barre_aller_retour() {
        use crate::config::{BarAlign, BarLayer, BarLength, BarShape, BarVisibility};
        let b = BarSettings {
            position: BarPosition::Left,
            shape: BarShape {
                length: BarLength::Percent(0.6),
                min_length: 300,
                alignment: BarAlign::End,
                side_margin: 12,
                groups: true,
                radius: Some(18),
                padding: Some(10),
                item_gap: Some(6),
                icon_size: Some(20),
                font_size: Some(14.5),
                visibility: BarVisibility::AutoHide,
                hide_delay: 900,
                reveal_zone: 6,
                reserve_space: false,
                layer: BarLayer::Overlay,
                ..Default::default()
            },
            ..Default::default()
        };
        let settings = Settings {
            bar: Some(b.clone()),
            ..Default::default()
        };
        let loaded = crate::config::lua::load_chunks(
            &[(settings.to_lua(), "settings.lua".into(), Origin::Settings)],
            Path::new("/tmp/hyprdesk-shape-roundtrip"),
        )
        .unwrap();
        let again = BarSettings::from_config(&loaded.config);
        assert_eq!(again.shape, b.shape);
        assert_eq!(again.position, BarPosition::Left);
    }

    #[test]
    fn convex_options_survive_settings_lua_roundtrip() {
        let b = BarSettings {
            style: crate::config::BarStyle::Convexe,
            convex: crate::config::ConvexDef {
                frame_width: 9,
                radius: 60,
                duration: 250,
                attached_panels: false,
                auto_hide: true,
            },
            ..Default::default()
        };
        let settings = Settings {
            bar: Some(b.clone()),
            ..Default::default()
        };
        let loaded = crate::config::lua::load_chunks(
            &[(settings.to_lua(), "settings.lua".into(), Origin::Settings)],
            Path::new("/tmp/hyprdesk-convex-roundtrip"),
        )
        .unwrap();
        let again = BarSettings::from_config(&loaded.config);
        assert_eq!(again.convex, b.convex);
        assert_eq!(again.style, b.style);
    }

    #[test]
    fn graphite_drag_persists_order_and_options_without_moving_launcher() {
        let mut b = BarSettings {
            style: crate::config::BarStyle::Graphite,
            zones: [
                vec![],
                vec![BarEntry::new("launcher")],
                vec![
                    BarEntry::new("volume"),
                    BarEntry {
                        type_id: "clock".into(),
                        fields: vec!["format = \"%H:%M %Z\"".into()],
                    },
                    BarEntry::new("desktop"),
                ],
            ],
            ..Default::default()
        };
        assert!(!b.move_entry((1, 0), (2, 0)));
        assert!(b.move_entry((2, 0), (0, 0)));
        assert!(b.move_entry((0, 0), (1, 1)));
        assert!(b.move_entry((1, 1), (2, 0)));
        assert!(b.move_entry((2, 0), (2, 3)));
        let s = Settings {
            bar: Some(b.clone()),
            ..Default::default()
        };
        let again = BarSettings::from_config(
            &crate::config::lua::load_chunks(
                &[(s.to_lua(), "settings.lua".into(), Origin::Settings)],
                Path::new("/tmp/hyprdesk-bar-drag-test"),
            )
            .unwrap()
            .config,
        );
        assert_eq!(again.zones, b.zones);
        assert_eq!(again.zones[2][0].type_id, "clock");
        assert_eq!(again.zones[2][0].fields, ["format = \"%H:%M %Z\""]);
        assert_eq!(again.zones[1][0].type_id, "launcher");
    }

    #[test]
    fn portrait_drag_copies_inherited_zones_and_preserves_horizontal_order() {
        let mut b = BarSettings {
            zones: [
                vec![BarEntry::new("desktop")],
                vec![],
                vec![BarEntry::new("volume"), BarEntry::new("clock")],
            ],
            ..Default::default()
        };
        let horizontal = b.zones.clone();
        assert!(!b.move_entry((2, 0), (5, 0)));
        assert!(!b.move_entry((6, 0), (5, 0)));
        assert!(b.portrait.is_none());
        assert!(b.move_entry((5, 0), (5, 2)));
        assert_eq!(b.zones, horizontal);
        assert_eq!(b.portrait.as_ref().unwrap()[2][0].type_id, "clock");
        assert!(b.move_entry((3, 0), (4, 0)));
        let s = Settings {
            bar: Some(b.clone()),
            ..Default::default()
        };
        let again = BarSettings::from_config(
            &crate::config::lua::load_chunks(
                &[(s.to_lua(), "settings.lua".into(), Origin::Settings)],
                Path::new("/tmp/hyprdesk-bar-drag-test"),
            )
            .unwrap()
            .config,
        );
        assert_eq!(again.portrait, b.portrait);
        assert_eq!(again.zones, horizontal);
    }

    #[test]
    fn deplacer_un_module_de_barre() {
        let ids = |b: &BarSettings, z: usize| -> Vec<String> {
            b.zones[z].iter().map(|e| e.type_id.clone()).collect()
        };
        let mut b = BarSettings {
            zones: [
                vec![BarEntry::new("a"), BarEntry::new("b"), BarEntry::new("c")],
                vec![],
                vec![BarEntry::new("x")],
            ],
            ..Default::default()
        };
        // Sur place : rien.
        assert!(!b.move_entry((0, 1), (0, 1)) && !b.move_entry((0, 1), (0, 2)));
        // Vers la droite dans la même zone : avant « c » … puis en bout.
        assert!(b.move_entry((0, 0), (0, 2)));
        assert_eq!(ids(&b, 0), ["b", "a", "c"]);
        assert!(b.move_entry((0, 0), (0, 3)));
        assert_eq!(ids(&b, 0), ["a", "c", "b"]);
        // Vers une zone vide, puis avant « x ».
        assert!(b.move_entry((0, 2), (1, 0)));
        assert!(b.move_entry((0, 0), (2, 0)));
        assert_eq!(
            (ids(&b, 0), ids(&b, 1), ids(&b, 2)),
            (
                vec!["c".to_string()],
                vec!["b".to_string()],
                vec!["a".to_string(), "x".to_string()]
            )
        );
        assert!(!b.move_entry((0, 5), (1, 0)));
    }
}

/// Sections de `hd.config` dans settings.lua, dans l'ordre.
const SECTIONS: &[&str] = &[
    "Bureau",
    "Apparence",
    "Raccourcis",
    "Lanceur",
    "Hyprland",
    "Performance",
    "Verrouillage et veille",
    "Applications et IA",
    "Index de fichiers",
    "Session",
];

/// Section d'une clé de `hd.config`.
fn section_of(key: &str) -> usize {
    let k = key.trim();
    let starts = |p: &[&str]| p.iter().any(|x| k.starts_with(x));
    if starts(&["launcher", "apps_", "smartui"]) {
        3
    } else if starts(&["lock_", "idle_"]) {
        6
    } else if starts(&["index_"]) {
        8
    } else if starts(&["locale_"]) {
        1
    } else {
        match k {
            "theme" | "background" | "font" | "font_size" | "font_rendering" | "icon_theme"
            | "icon_pack" | "icon_pack_accent" | "app_themes" | "screen_colors" | "language" => 1,
            "keys" | "suspend_binds" => 2,
            "fx" | "hypr" | "layout" | "layout_workspaces" | "screen_workspaces" | "dwindle"
            | "master" | "scrolling" | "hyprbars" | "hyprbars_path" => 4,
            "renderer" | "gpu" | "hyprland_gpu" | "worker_threads" => 5,
            "app_scaling" => 7,
            "apps" | "file_dialog" | "dialog_backdrop" | "autostart" | "assistant_mode"
            | "ai_services" | "ai_use" => 7,
            "clipboard_history" | "advanced_settings" | "settings_layout" | "tour_seen"
            | "plugin_options" | "update_commands" | "disabled_plugins" | "install_mode"
            | "self_update" | "self_update_hours" => 9,
            _ => 0,
        }
    }
}

/// Largeur au-delà de laquelle une table passe sur plusieurs lignes.
const WIDTH: usize = 96;

/// `clé = valeur` avec la valeur présentée par `pretty`.
fn pretty_entry(entry: &str, indent: usize) -> String {
    match split_key(entry) {
        Some((k, v)) if v.starts_with('{') => format!("{k} = {}", pretty(v, indent)),
        _ => entry.to_string(),
    }
}

/// Coupe `clé = valeur` au premier `=` de premier niveau (hors chaînes).
fn split_key(entry: &str) -> Option<(&str, &str)> {
    let mut quote: Option<char> = None;
    let mut depth = 0i32;
    let mut esc = false;
    for (i, c) in entry.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        match (quote, c) {
            (Some(_), '\\') => esc = true,
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{' | '[' | '(') => depth += 1,
            (None, '}' | ']' | ')') => depth -= 1,
            (None, '=') if depth == 0 => {
                return Some((entry[..i].trim_end(), entry[i + 1..].trim_start()));
            }
            _ => {}
        }
    }
    None
}

/// Table Lua sur une ligne si elle tient, sinon une entrée par ligne
/// (récursivement), indentée à partir de `indent`.
fn pretty(table: &str, indent: usize) -> String {
    let t = table.trim();
    if indent + t.len() <= WIDTH || !(t.starts_with('{') && t.ends_with('}')) {
        return t.to_string();
    }
    let inner = &t[1..t.len() - 1];
    let mut parts: Vec<String> = Vec::new();
    let (mut quote, mut depth, mut esc, mut start) = (None::<char>, 0i32, false, 0usize);
    for (i, c) in inner.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        match (quote, c) {
            (Some(_), '\\') => esc = true,
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{' | '[' | '(') => depth += 1,
            (None, '}' | ']' | ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = inner[start..].trim();
    if !last.is_empty() {
        parts.push(last.to_string());
    }
    if parts.is_empty() {
        return "{}".into();
    }
    let pad = " ".repeat(indent + 4);
    let mut out = String::from("{\n");
    for p in parts {
        let shown = match split_key(&p) {
            Some((k, v)) if v.starts_with('{') => format!("{k} = {}", pretty(v, indent + 4)),
            _ if p.starts_with('{') => pretty(&p, indent + 4),
            _ => p,
        };
        out.push_str(&format!("{pad}{shown},\n"));
    }
    out.push_str(&" ".repeat(indent));
    out.push('}');
    out
}

#[cfg(test)]
mod pretty_tests {
    use super::*;

    #[test]
    fn tables_longues_sur_plusieurs_lignes() {
        let fx = "fx = { [\"animations.enabled\"] = false, [\"debug.vfr\"] = true, animations = { windows = { enabled = true, speed = 3.5, curve = \"default\", style = \"popin\" } }, note = \"a, b = { c }\" }";
        let out = pretty_entry(fx, 4);
        assert!(out.starts_with("fx = {\n"));
        assert!(out.contains("        [\"debug.vfr\"] = true,\n"));
        assert!(
            out.contains("note = \"a, b = { c }\","),
            "chaîne intacte : {out}"
        );
        // Reste du Lua valide, de même contenu.
        let lua = mlua::Lua::new();
        let a: mlua::Table = lua.load(format!("return {{ {fx} }}")).eval().unwrap();
        let b: mlua::Table = lua.load(format!("return {{ {out} }}")).eval().unwrap();
        let fa: mlua::Table = a.get("fx").unwrap();
        let fb: mlua::Table = b.get("fx").unwrap();
        assert_eq!(
            fa.get::<bool>("debug.vfr").unwrap(),
            fb.get::<bool>("debug.vfr").unwrap()
        );
        assert_eq!(pretty_entry("mode = \"opaque\"", 4), "mode = \"opaque\"");
        assert_eq!(section_of("renderer"), 5);
        assert_eq!(section_of("launcher_size"), 3);
    }
}
