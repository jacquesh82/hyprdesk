//! Plugin « Bureau » : la page de réglages du bureau — où et comment il
//! s'affiche, modes imposés, session — et ce qui l'entoure à l'écran.
//! Un plugin du cœur (`CORE_PLUGINS`) : le shell n'existe pas sans lui.
//!
//! - `corners` : les coins actifs ;
//! - `snap_preview` : la zone où se posera une fenêtre glissée ;
//! - ce fichier : manifeste et page de Réglages.
//!
//! La surface du bureau (fond, icônes, widgets) est dans `ui/desktop/`.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

pub(in crate::ui) mod corners;
mod snap_preview;

pub(in crate::ui) use snap_preview::SnapDrag;

use crate::i18n::text;
use iced::widget::{Space, button, column, container, pick_list, radio, row};
use iced::{Alignment, Element, Length, Task};

use super::super::etats::Etat;
use super::super::panel::{PanelMsg, SliderLook, SliderSpec};
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};
use crate::config::{DesktopFocus, FocusMode, FocusOnClose, Mode, ShowOn};
use crate::textrender::{self, Hinting, Order, Preset, Rendering, Setting, Smoothing, Weight};

pub const INFO: PluginInfo = PluginInfo {
    id: "desktop",
    label: "Bureau",
    icon: "user-desktop",
    summary: "Où et comment le bureau s'affiche, typographie, session.",
    builtin: true,
};

/// Message de ce paquet, enveloppé pour l'application.
/// Onglets du paquet (police et taille : Thème → Texte).
pub const TABS: &[super::SubTab] = &[
    ("affichage", "Affichage"),
    ("modules", "Modules"),
    ("modes", "Modes imposés"),
    ("coins", "Coins actifs"),
    ("session", "Session"),
    ("dependances", "Dépendances"),
];

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Desktop(m)))
}

/// État propre à ce paquet, porté par le tiroir des réglages.
#[derive(Default)]
pub struct State {
    pub fonts: Vec<String>,
    /// « Prendre la main » cliqué une fois : le pid à arrêter, à confirmer.
    pub takeover: Option<u32>,
    /// Places de fenêtres choisies par l'utilisateur en plein bureau.
    pub window_places: usize,
    /// Hyprbars : chemin trouvé (relevé à l'arrivée sur la page).
    pub hyprbars: Option<Option<std::path::PathBuf>>,
    /// Compte rendu du dernier « Vider l'historique du presse-papiers ».
    pub clip_report: Option<String>,
    /// Rendu du texte (Thème → Texte) : écrans, conflits, aperçu.
    pub render: Option<RenderInfo>,
}

/// Ce que la section « Rendu du texte » relève hors du fil de l'interface.
#[derive(Debug, Clone, Default)]
pub struct RenderInfo {
    pub screens: Vec<textrender::Screen>,
    /// Fichiers fontconfig qui passent après celui de hyprdesk.
    pub overrides: Vec<(std::path::PathBuf, Vec<&'static str>)>,
    /// Aperçu rendu par `pango-view`, ou la raison de son absence.
    pub preview: Option<Result<std::path::PathBuf, String>>,
}

/// Relève les écrans et les conflits, puis rend l'aperçu de `value`.
pub fn load_text_render(value: String, fg: String, bg: String, size: f32) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let screens = textrender::screens();
                let roots = textrender::Roots::from_env();
                let preview = textrender::setting(&value)
                    .resolve(&screens)
                    .map(|r| textrender::preview(&r, "sans-serif", size, &fg, &bg, 440));
                RenderInfo {
                    overrides: textrender::overriding_files(&roots),
                    screens,
                    preview,
                }
            })
            .await
            .unwrap_or_default()
        },
        |i| wrap(Msg::TextRenderLoaded(i)),
    )
}

/// Pose le réglage partout, puis relève la section de nouveau.
fn apply_text_render(
    s: textrender::Setting,
    screens: Vec<textrender::Screen>,
    reload: Task<UiMsg>,
) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                textrender::apply(&textrender::Roots::from_env(), s, &screens)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r)
        },
        |res| {
            if let Err(e) = res {
                tracing::warn!("{}", crate::tr!("rendu du texte : {e}", e = e));
                crate::hypr::notify(3, 5000, &format!("hyprdesk : {e}"));
            }
            UiMsg::Noop
        },
    )
    .chain(reload)
}

/// Hyprbars installé ? (relevé hors du fil de l'interface)
pub fn load_hyprbars(custom: String) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || crate::hyprbars::find(&custom))
                .await
                .unwrap_or(None)
        },
        |p| wrap(Msg::HyprbarsFound(p)),
    )
}

/// Nombre de places de fenêtres choisies (lu hors du fil de l'interface).
pub fn load_places() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(crate::windows::places_count)
                .await
                .unwrap_or(0)
        },
        |n| wrap(Msg::WindowPlaces(n)),
    )
}

#[derive(Debug, Clone)]
pub enum Msg {
    WindowPlaces(usize),
    Hyprbars(bool),
    HyprbarsFound(Option<std::path::PathBuf>),
    /// Oublier les places de fenêtres choisies.
    ForgetWindowPlaces,
    WindowPlacesForgotten(Result<(), String>),
    /// Langue de l'interface : `auto`, `fr`, `en`.
    Language(&'static str),
    ShowOn(ShowOn),
    Mode(Mode),
    GlassOpacity(f32),
    WorkspaceMode(WsMode),
    Font(String),
    FontSize(f32),
    /// Rendu du texte de toutes les applications (MLG-371).
    TextRendering(Setting),
    TextRenderLoaded(RenderInfo),
    Fonts(Vec<String>),
    ClipboardHistory(bool),
    /// Vider l'historique du presse-papiers, puis son compte rendu.
    ClipboardWipe,
    ClipboardWiped(Result<(), String>),
    Autostart(bool),
    AutostartEntry(String, bool),
    DesktopFiles(bool),
    SettingsWindow(bool),
    ComponentRestart(String),
    FloatLaunched(bool),
    /// Focus en plein bureau, enregistré ; `FocusLive` : appliqué pendant le
    /// glissé d'un curseur, enregistré au relâché.
    Focus(DesktopFocus),
    FocusLive(DesktopFocus),
    /// Agent polkit concurrent : « Prendre la main » (pid), puis confirmation.
    TakeOver(u32),
    /// Mode imposé : écran (`DP-1`) ou workspace (`ws:5`) → mode, ou libre.
    Forced(String, Option<&'static str>),
}

/// Choix d'un mode imposé (`None` : libre).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForcedChoice(pub Option<&'static str>);

impl std::fmt::Display for ForcedChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            None => crate::i18n::tr("Libre (mode global)"),
            Some(m) => m,
        })
    }
}

const FORCED_CHOICES: [ForcedChoice; 4] = [
    ForcedChoice(None),
    ForcedChoice(Some("no-desktop")),
    ForcedChoice(Some("launcher-only")),
    ForcedChoice(Some("full-desktop")),
];

/// Choix « Ajouter un widget… » du bureau : un type pas encore posé.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetChoice {
    pub type_id: String,
    pub label: String,
}

impl std::fmt::Display for WidgetChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Mode d'un workspace : par défaut, ou imposé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsMode {
    Default,
    Opaque,
    Glass,
}

impl App {
    pub(in crate::ui) fn tab_desktop(&self, ws: &str) -> Element<'_, UiMsg> {
        let p_places = self.panel.as_ref().map_or(0, |p| p.desktop.window_places);
        let greffons = crate::compositeur::actuel().greffons();
        let hyprbars_found = self.panel.as_ref().and_then(|p| p.desktop.hyprbars.clone());
        let g = &self.cfg.general;
        // Aides, états et comptes : la couleur secondaire du thème (HIG LAY-08).
        let dim = self.ink().dim;
        let ws_mode = match self.settings.workspace_mode(ws) {
            None => WsMode::Default,
            Some(Mode::Opaque) => WsMode::Opaque,
            Some(Mode::Glass) => WsMode::Glass,
        };
        if self.on_subtab(INFO.id, "session") {
            return self.session_section();
        }
        if self.on_subtab(INFO.id, "modes") {
            return self.forced_section();
        }
        if self.on_subtab(INFO.id, "coins") {
            return self.corners_section();
        }
        if self.on_subtab(INFO.id, "modules") {
            return self.desktop_modules();
        }
        if self.on_subtab(INFO.id, "dependances") {
            return self.deps_section();
        }
        let lang: &'static str = match g.language.as_str() {
            "fr" => "fr",
            "en" => "en",
            _ => "auto",
        };
        column![
            self.section("Langue"),
            self.field(
                "Langue de l'interface",
                "language",
                row![
                    self.focusable(radio(
                        crate::i18n::tr("Celle du système"),
                        "auto",
                        Some(lang),
                        |v| wrap(Msg::Language(v))
                    )
                    .font(self.font)),
                    self.focusable(radio("Français", "fr", Some(lang), |v| wrap(
                        Msg::Language(v)
                    ))
                    .font(self.font)),
                    self.focusable(radio("English", "en", Some(lang), |v| wrap(
                        Msg::Language(v)
                    ))
                    .font(self.font)),
                ]
                .spacing(16),
            ),
            self.section("Affichage"),
            self.field(
                "Afficher le bureau sur",
                "show_on",
                column![
                    self.focusable(radio(crate::i18n::tr("Tous les écrans"), ShowOn::All, Some(g.show_on), |v| wrap(Msg::ShowOn(v))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("L'écran actif seulement"), ShowOn::Focused, Some(g.show_on), |v| wrap(Msg::ShowOn(v))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("L'écran principal seulement"), ShowOn::Primary, Some(g.show_on), |v| wrap(Msg::ShowOn(v))).font(self.font)),
                ]
                .spacing(8),
            ),
            self.field(
                "Fichiers du dossier Bureau et Corbeille",
                "desktop_files",
                self.focusable(self.toggle(g.desktop_files).on_toggle(|v| wrap(Msg::DesktopFiles(v)))),
            ),
            self.field(
                "Réglages dans leur propre fenêtre (sinon dans un tiroir du bureau)",
                "settings_window",
                self.focusable(self.toggle(g.settings_window).on_toggle(|v| wrap(Msg::SettingsWindow(v)))),
            ),
            self.field(
                "Bureau resté affiché : fenêtres ouvertes flottantes et centrées",
                "float_launched",
                self.focusable(self.toggle(g.float_launched).on_toggle(|v| wrap(Msg::FloatLaunched(v)))),
            ),
            text("Bureau affiché, les fenêtres du workspace flottent, organisées sur l'écran ; une fenêtre que vous déplacez garde sa place (par workspace et par application) et n'est plus réorganisée. Elles reprennent leur disposition quand on masque le bureau.").font(self.font).size(crate::ui::tokens::ts(12.0)).color(dim),
            row![
                text(match p_places {
                    0 => crate::i18n::tr("Aucune place de fenêtre choisie pour l'instant.").to_string(),
                    n => crate::tr!("{n} place(s) de fenêtre choisie(s) par vous.", n = n),
                })
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
                .width(Length::Fill),
                self.focusable_when(button(text("Oublier ces places").font(self.font).size(crate::ui::tokens::ts(12.0)))
                    .padding([4, 10])
                    .on_press_maybe((p_places > 0).then(|| wrap(Msg::ForgetWindowPlaces))), p_places > 0),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            self.section("Mode"),
            self.field(
                "Mode par défaut",
                "mode",
                column![
                    self.focusable(radio(crate::i18n::tr("Opaque — le fond d'écran net"), Mode::Opaque, Some(g.mode), |v| wrap(Msg::Mode(v))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("Verre — fond d'écran flouté et teinté"), Mode::Glass, Some(g.mode), |v| wrap(Msg::Mode(v))).font(self.font)),
                ]
                .spacing(8),
            ),
            self.field(
                "Mode de ce workspace",
                "",
                row![
                    self.focusable(radio(crate::i18n::tr("Par défaut"), WsMode::Default, Some(ws_mode), |v| wrap(Msg::WorkspaceMode(v))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("Opaque"), WsMode::Opaque, Some(ws_mode), |v| wrap(Msg::WorkspaceMode(v))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("Verre"), WsMode::Glass, Some(ws_mode), |v| wrap(Msg::WorkspaceMode(v))).font(self.font)),
                ]
                .spacing(16),
            ),
            // Focus, barres de titre et opacité du voile : un seul repli, au
            // bas de l'onglet (MLG-620).
            self.adv("Focus, barres de titre et voile du mode verre", || column![
            // Dessinées par le compositeur, ou par le greffon Hyprbars.
            (greffons || crate::compositeur::actuel().barres_de_titre()).then(|| self.field(
                if greffons {
                    "Barres de titre Hyprbars en plein bureau (plugin Hyprland)"
                } else {
                    "Barres de titre en plein bureau"
                },
                "hyprbars",
                self.focusable(self.toggle(crate::window_profile::prefs(&self.cfg).bars).on_toggle(|v| wrap(Msg::Hyprbars(v)))),
            )),
            // Chemin, commande, URL : à sélectionner et à copier (HIG LAY-05).
            greffons.then(|| crate::ui::selectable::selectable(match hyprbars_found {
                None => crate::i18n::tr("Recherche du plugin…").to_string(),
                Some(Some(p)) if g.hyprbars_path.trim().is_empty() => crate::tr!("Chargé en entrant en plein bureau, déchargé en sortant ({p}). Recompilé tout seul quand Hyprland est mis à jour.", p = p.display()),
                Some(Some(p)) => crate::tr!("Chargé en entrant en plein bureau, déchargé en sortant ({p}).", p = p.display()),
                Some(None) => crate::i18n::tr("Hyprbars n'est pas encore compilé : hyprdesk le fait en plein bureau, l'option active (il faut git, make, g++ et les en-têtes de Hyprland).").to_string(),
            })
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim)),
            self.focus_section(),
            self.section("Mode verre"),
            self.field(
                "Opacité du voile (verre)",
                "glass_opacity",
                self.slider(
                    &SliderSpec::new(
                        "desktop_glass_opacity",
                        (0.0, 100.0),
                        5.0,
                        |v| wrap(Msg::GlassOpacity((v / 100.0) as f32)),
                        UiMsg::Panel(PanelMsg::Commit),
                    ),
                    (f64::from(g.glass_opacity) * 100.0).round(),
                    |v| format!("{:.0} %", v),
                    SliderLook::fixed(13.0, 260, Alignment::Start),
                ),
            ),
            ]
            .spacing(14)),
        ]
        .spacing(14)
        .into()
    }
    /// Focus en plein bureau : ce qui donne le focus — et met au premier plan —
    /// tant qu'un écran est en plein bureau ; les autres réglages n'ont de
    /// sens qu'hors du mode de Hyprland.
    fn focus_section(&self) -> Element<'_, UiMsg> {
        column![
            self.section("Focus en plein bureau"),
            text(crate::tr!(
                "Style en vigueur : {s} (Réglages → Fenêtres → Style). Ce que vous changez ici \
                 vaut pour ce style.",
                s = crate::i18n::tr(crate::window_profile::style(&self.cfg).label())
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(self.ink().dim),
            self.focus_fields(),
        ]
        .spacing(14)
        .into()
    }

    /// Les réglages du focus, montrés aussi dans Fenêtres → Style.
    pub(in crate::ui) fn focus_fields(&self) -> Element<'_, UiMsg> {
        let f = crate::window_profile::prefs(&self.cfg).focus;
        let dim = self.ink().dim;
        let mode = |m: FocusMode| DesktopFocus { mode: m, ..f };
        let help = |s: &'static str| {
            text(crate::i18n::tr(s))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
        };
        let mut col = column![
            self.field(
                "Une fenêtre prend le focus",
                "focus.mode",
                column![
                    self.focusable(radio(crate::i18n::tr("Au clic"), FocusMode::Click, Some(f.mode), move |m| wrap(Msg::Focus(mode(m)))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("En la survolant avec la souris"), FocusMode::Mouse, Some(f.mode), move |m| wrap(Msg::Focus(mode(m)))).font(self.font)),
                    self.focusable(radio(crate::i18n::tr("Comme hors du bureau (Clavier et souris)"), FocusMode::Hyprland, Some(f.mode), move |m| wrap(Msg::Focus(mode(m)))).font(self.font)),
                ]
                .spacing(8),
            ),
            help(match f.mode {
                FocusMode::Click => "La fenêtre cliquée prend le clavier et passe au premier plan. Le survol ne change rien ; la molette défile sous le pointeur.",
                FocusMode::Mouse => "La fenêtre sous la souris prend le clavier et passe au premier plan dès qu'on la survole.",
                FocusMode::Hyprland => "hyprdesk ne touche pas au focus : celui de Réglages → Clavier et souris s'applique aussi en plein bureau.",
            }),
        ]
        .spacing(14);
        if f.mode == FocusMode::Hyprland {
            return col.into();
        }
        match f.mode {
            FocusMode::Click => {
                col = col.push(self.field(
                    "Le clic qui met une fenêtre au premier plan ne lui est pas transmis",
                    "focus.swallow_click",
                    self.focusable(self.toggle(f.swallow_click).on_toggle(move |v| {
                        wrap(Msg::Focus(DesktopFocus {
                            swallow_click: v,
                            ..f
                        }))
                    })),
                ));
            }
            FocusMode::Mouse => {
                col = col.push(self.field(
                    "Distance à parcourir avant de changer de fenêtre",
                    "focus.threshold",
                    self.slider(
                        &SliderSpec::new(
                            "desktop_focus_threshold",
                            (0.0, 100.0),
                            5.0,
                            move |v| {
                                wrap(Msg::FocusLive(DesktopFocus {
                                    threshold: v.round() as u16,
                                    ..f
                                }))
                            },
                            UiMsg::Panel(PanelMsg::Commit),
                        ),
                        f64::from(f.threshold),
                        |v| format!("{v:.0} px"),
                        SliderLook::fixed(13.0, 260, Alignment::Start),
                    ),
                ));
            }
            FocusMode::Hyprland => {}
        }
        let on_close = |c: FocusOnClose| DesktopFocus { on_close: c, ..f };
        col.push(self.field(
            "Une application peut passer au premier plan d'elle-même",
            "focus.on_activate",
            self.focusable(self.toggle(f.on_activate).on_toggle(move |v| {
                wrap(Msg::Focus(DesktopFocus {
                    on_activate: v,
                    ..f
                }))
            })),
        ))
        .push(
            self.field(
                "Quand une fenêtre se ferme, le focus va à",
                "focus.on_close",
                column![
                    self.focusable(
                        radio(
                            crate::i18n::tr("La fenêtre suivante"),
                            FocusOnClose::Next,
                            Some(f.on_close),
                            move |c| wrap(Msg::Focus(on_close(c)))
                        )
                        .font(self.font)
                    ),
                    self.focusable(
                        radio(
                            crate::i18n::tr("Celle sous le pointeur"),
                            FocusOnClose::Cursor,
                            Some(f.on_close),
                            move |c| wrap(Msg::Focus(on_close(c)))
                        )
                        .font(self.font)
                    ),
                    self.focusable(
                        radio(
                            crate::i18n::tr("La dernière utilisée"),
                            FocusOnClose::Recent,
                            Some(f.on_close),
                            move |c| wrap(Msg::Focus(on_close(c)))
                        )
                        .font(self.font)
                    ),
                ]
                .spacing(8),
            ),
        )
        .into()
    }

    /// Police et taille du texte de l'interface (affichées dans Thème → Texte).
    pub(in crate::ui) fn typography(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        column![
            self.section("Typographie"),
            self.field(
                "Police de l’interface",
                "font",
                self.choosable(
                    pick_list(
                        self.panel
                            .as_ref()
                            .map(|p| p.desktop.fonts.clone())
                            .unwrap_or_default(),
                        g.font.clone().or_else(|| Some(crate::fonts::FAMILY.into())),
                        |f| wrap(Msg::Font(f)),
                    )
                    .font(self.font)
                    .width(Length::Fill)
                )
            ),
            container(
                column![
                    text("Le bureau, à votre rythme.")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(22.0))
                        .font(self.title_font()),
                    text("Aa Bb Cc · 0123456789 · Éàçœ")
                        .font(self.font)
                        .size(g.font_size)
                        .font(self.font),
                ]
                .spacing(8)
            )
            .padding(16)
            .width(Length::Fill)
            .style(|theme| super::super::design::surface(
                theme,
                super::super::design::Surface::Inset
            )),
            self.field(
                "Taille du texte",
                "font_size",
                self.slider(
                    &SliderSpec::new(
                        "font_size",
                        (11.0, 22.0),
                        0.5,
                        |v| wrap(Msg::FontSize(v as f32)),
                        UiMsg::Panel(PanelMsg::Commit),
                    ),
                    f64::from(g.font_size),
                    |v| format!("{} px", v),
                    SliderLook::fixed(13.0, 260, Alignment::Start),
                ),
            ),
        ]
        .spacing(14)
        .into()
    }

    /// Relevé de la section « Rendu du texte », aux couleurs du thème.
    pub(in crate::ui) fn text_render_load(&self) -> Task<UiMsg> {
        let g = &self.cfg.general;
        load_text_render(
            g.font_rendering.clone(),
            g.theme.fg.to_hex(),
            g.theme.bg.to_hex(),
            g.font_size.max(13.0),
        )
    }

    /// Rendu du texte de toutes les applications (MLG-371) : préréglages,
    /// les quatre réglages, aperçu de `pango-view` et conflits.
    pub(in crate::ui) fn text_rendering(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let info = self.panel.as_ref().and_then(|p| p.desktop.render.as_ref());
        let screens = info.map(|i| i.screens.clone()).unwrap_or_default();
        let current = textrender::setting(&self.cfg.general.font_rendering);
        let note = |s: String| {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
        };
        let mut col = column![
            self.section("Rendu du texte"),
            note(
                crate::i18n::tr(
                    "Lissage, hinting et épaisseur du texte de toutes les applications : \
                     fontconfig (Qt, Electron, Firefox…), GTK aussitôt, les autres à leur relance."
                )
                .to_string()
            ),
        ]
        .spacing(10);
        let mut choices = vec![Setting::Auto];
        choices.extend(Preset::ALL.iter().map(|p| Setting::Preset(*p)));
        if matches!(current, Setting::Custom(_)) {
            choices.push(current);
        }
        choices.push(Setting::System);
        let mut radios = column![].spacing(6);
        for c in choices {
            let label = textrender::choice_label(c, &screens);
            let summary = match c {
                Setting::Auto => Some(textrender::auto_preset(&screens).summary()),
                Setting::Preset(p) => Some(p.summary()),
                Setting::System => Some("hyprdesk ne pose rien ; les réglages d'avant sont remis."),
                Setting::Custom(_) => None,
            };
            let mut line = column![self.focusable(
                radio(label, c, Some(current), |s| wrap(Msg::TextRendering(s))).font(self.font)
            )]
            .spacing(2);
            if let Some(s) = summary {
                line = line.push(container(note(crate::i18n::tr(s).to_string())).padding([0, 28]));
            }
            radios = radios.push(line);
        }
        col = col.push(radios);
        let Some(r) = current.resolve(&screens) else {
            return col.into();
        };
        col = col
            .push(
                self.field(
                    "Lissage",
                    "font_rendering",
                    self.choosable(
                        pick_list(Smoothing::ALL, Some(r.smoothing), move |v| {
                            wrap(Msg::TextRendering(Setting::of(Rendering {
                                smoothing: v,
                                ..r
                            })))
                        })
                        .font(self.font)
                        .width(220),
                    ),
                ),
            )
            .push(self.field(
                "Ordre des sous-pixels",
                "font_rendering",
                if r.smoothing == Smoothing::Subpixel {
                    Element::from(
                        self.choosable(
                            pick_list(Order::ALL, Some(r.order), move |v| {
                                wrap(Msg::TextRendering(Setting::of(Rendering { order: v, ..r })))
                            })
                            .font(self.font)
                            .width(220),
                        ),
                    )
                } else {
                    note(crate::i18n::tr("sans objet hors du lissage sous-pixel").to_string())
                        .into()
                },
            ))
            .push(
                self.field(
                    "Hinting",
                    "font_rendering",
                    self.choosable(
                        pick_list(Hinting::ALL, Some(r.hinting), move |v| {
                            wrap(Msg::TextRendering(Setting::of(Rendering {
                                hinting: v,
                                ..r
                            })))
                        })
                        .font(self.font)
                        .width(220),
                    ),
                ),
            )
            .push(
                self.field(
                    "Épaisseur",
                    "font_rendering",
                    self.choosable(
                        pick_list(Weight::ALL, Some(r.weight), move |v| {
                            wrap(Msg::TextRendering(Setting::of(Rendering {
                                weight: v,
                                ..r
                            })))
                        })
                        .font(self.font)
                        .width(220),
                    ),
                ),
            );
        let preview: Element<'_, UiMsg> = match info.and_then(|i| i.preview.as_ref()) {
            Some(Ok(path)) => iced::widget::image(iced::widget::image::Handle::from_path(path))
                .content_fit(iced::ContentFit::None)
                .into(),
            Some(Err(e)) => note(e.clone()).into(),
            None => note(crate::i18n::tr("Aperçu en cours…").to_string()).into(),
        };
        col = col.push(
            container(
                column![
                    note(crate::i18n::tr("Aperçu, rendu comme dans les applications").to_string()),
                    preview,
                ]
                .spacing(8),
            )
            .padding(16)
            .width(Length::Fill)
            .style(|theme| {
                super::super::design::surface(theme, super::super::design::Surface::Inset)
            }),
        );
        if r.weight == Weight::Stronger {
            col = col.push(note(
                crate::i18n::tr(
                    "Trait renforcé : pris par les applications lancées après ce choix ; \
                     l'interface de hyprdesk passe à la graisse au-dessus.",
                )
                .to_string(),
            ));
        }
        for (path, props) in info.map(|i| i.overrides.as_slice()).unwrap_or_default() {
            col = col.push(
                text(crate::tr!(
                    "{f} règle aussi {p} : il passe après hyprdesk et l'emporte",
                    f = path.display().to_string(),
                    p = props.join(", ")
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning()),
            );
        }
        col.into()
    }

    /// Composants de session supervisés par hyprdesk.
    /// Modes imposés : par écran, puis par workspace.
    pub(in crate::ui) fn forced_section(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let dim = self.ink().dim;
        let current = |key: &str| {
            let v = g.forced_modes.get(key).map(String::as_str);
            FORCED_CHOICES
                .iter()
                .copied()
                .find(|c| c.0 == v)
                .unwrap_or(ForcedChoice(None))
        };
        let pick = |key: String| {
            let k2 = key.clone();
            self.choosable(
                pick_list(
                    FORCED_CHOICES,
                    Some(current(&key)),
                    move |c: ForcedChoice| wrap(Msg::Forced(k2.clone(), c.0)),
                )
                .font(self.font)
                .text_size(13)
                .width(220),
            )
        };
        let mut col = column![
            self.section("Modes imposés"),
            text(
                "Un écran ou un workspace peut garder son propre mode. no-desktop : le bureau \
                 n'y apparaît jamais. launcher-only ou full-desktop : en y arrivant, le bureau \
                 passe dans ce mode, et reprend le précédent en le quittant. La règle d'un \
                 workspace l'emporte sur celle de l'écran."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.section("Écrans"),
        ]
        .spacing(10);
        let mut screens: Vec<String> = self.monitors.iter().map(|m| m.name.clone()).collect();
        screens.extend(
            g.forced_modes
                .keys()
                .filter(|k| !k.starts_with("ws:") && !screens.contains(k))
                .cloned()
                .collect::<Vec<_>>(),
        );
        for name in screens {
            col = col.push(
                row![
                    text(name.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(Length::Fill),
                    pick(name)
                ]
                .align_y(Alignment::Center),
            );
        }
        col = col.push(self.section("Workspaces"));
        let n = g.workspaces.unwrap_or(10).max(1);
        let mut ws: Vec<String> = (1..=n).map(|w| w.to_string()).collect();
        for k in g.forced_modes.keys().filter_map(|k| k.strip_prefix("ws:")) {
            if !ws.iter().any(|w| w == k) {
                ws.push(k.to_string());
            }
        }
        for w in ws {
            col = col.push(
                row![
                    text(crate::tr!("Workspace {w}", w = w))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(Length::Fill),
                    pick(format!("ws:{w}"))
                ]
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    /// Démarrage automatique XDG (Réglages → Démarrage automatique → Applications).
    pub(in crate::ui) fn xdg_autostart_section(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = self.ink().fg;
        let dim = self.ink().dim;
        let mut col = column![].spacing(10);
        col = col.push(
            self.field(
                "Démarrage automatique des applications (XDG)",
                "autostart",
                self.focusable(
                    self.toggle(g.autostart)
                        .on_toggle(|v| wrap(Msg::Autostart(v))),
                ),
            ),
        );
        col = col.push(
            text("Lance une fois par session les applications de ~/.config/autostart et /etc/xdg/autostart, sauf celles qui tournent déjà. Celles que hyprland.lua, hyprdesk ou un service systemd lancent déjà sont sautées, avec la raison.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        if self.advanced() || g.autostart {
            for e in crate::autostart::entries_cached() {
                use crate::autostart::Status;
                // Sautée (MLG-422) : un autre lanceur la tient, la raison le dit.
                let toggle = match e.status {
                    Status::Run | Status::Running => Some(false),
                    Status::Disabled => Some(true),
                    Status::OtherDesktop | Status::Missing | Status::Skipped(_) => None,
                };
                let state = crate::autostart::state_label(&e.status, g.autostart);
                let mut line = row![
                    column![
                        text(e.name.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                        text(format!("{state} — {}", e.exec))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                    ]
                    .width(Length::Fill),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if let Some(enable) = toggle {
                    line = line.push(
                        self.focusable(
                            button(
                                text(if enable { "Activer" } else { "Désactiver" })
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 10])
                            .on_press(wrap(Msg::AutostartEntry(e.id.clone(), enable))),
                        ),
                    );
                }
                col = col.push(line);
            }
        }
        col.into()
    }

    pub(in crate::ui) fn session_section(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let mut col = column![self.section("Session")].spacing(10);
        col = col.push(
            text("Composants lancés et supervisés par hyprdesk (relancés s'ils s'arrêtent, arrêtés avec lui). À déclarer dans hyprdesk.lua : hd.component(\"nom\", { exec = \"commande\" }).").font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col = col.push(
            self.field(
                "Historique du presse-papiers (cliphist)",
                "clipboard_history",
                self.focusable(
                    self.toggle(g.clipboard_history)
                        .on_toggle(|v| wrap(Msg::ClipboardHistory(v))),
                ),
            ),
        );
        col = col.push(
            text(if crate::clipboard::available() {
                "Le texte copié est gardé par cliphist (100 éléments au plus, sans les images ni ce qu'une application marque comme sensible) : pensez-y avant de copier un mot de passe. Dans la recherche, tapez « :clip » puis quelques lettres, et Entrée remet l'élément dans le presse-papiers."
            } else {
                "cliphist et wl-clipboard ne sont pas installés (voir Dépendances)."
            })
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        );
        if crate::clipboard::available() {
            col = col.push(
                self.focusable(
                    button(
                        text("Vider l'historique du presse-papiers")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(wrap(Msg::ClipboardWipe)),
                ),
            );
            if let Some(r) = self
                .panel
                .as_ref()
                .and_then(|p| p.desktop.clip_report.as_ref())
            {
                col = col.push(
                    text(r.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
            }
        }
        col = col.push(
            text("Démarrage automatique (hyprland.lua, applications XDG) : Réglages → Démarrage automatique.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        let comps = crate::session::snapshot();
        if comps.is_empty() {
            col = col.push(
                text("Aucun composant.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        for (d, st) in comps {
            let state = match (st.pid, st.given_up) {
                (Some(pid), _) => Etat::en_marche(pid),
                (None, true) => Etat::Abandonne.libelle().to_string(),
                (None, false) => Etat::Arrete.libelle().to_string(),
            };
            let extra = if st.restarts > 0 {
                crate::tr!(" · {n} relance(s)", n = st.restarts)
            } else {
                String::new()
            };
            col = col.push(
                row![
                    column![
                        text(d.name.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                        text(format!("{} — {state}{extra}", d.exec))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                    ]
                    .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Relancer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press(wrap(Msg::ComponentRestart(d.name.clone())))
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    /// Dépendances externes (même relevé que `hyprdesk doctor`).
    pub(in crate::ui) fn deps_section(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let list = crate::doctor::cached();
        let present = list.iter().filter(|s| s.found.is_some()).count();
        let mut col = column![].spacing(10);
        // Services qu'un autre programme tient déjà : LYRA peut aider à
        // laisser la main à hyprdesk.
        let conflicts =
            crate::takeover::cached(self.toasts.active || self.sans_bureau, g.clipboard_history);
        if !conflicts.is_empty() {
            col = col.push(self.section("Tenu par un autre programme"));
            col = col.push(
                text("Ces fonctions restent assurées par un programme lancé par votre configuration ; hyprdesk ne prend pas sa place sans vous. Le bouton IA demande à LYRA de trouver d'où il est lancé et de proposer la modification.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
            for c in conflicts {
                let origin = crate::i18n::tr(c.feature).to_string();
                // Agent polkit : il peut être arrêté d'ici ; hyprdesk
                // s'enregistre alors dans les 5 s (nouvel essai périodique).
                let take: Element<'_, UiMsg> =
                    if c.feature.starts_with("Authentification administrateur") {
                        let confirm =
                            self.panel.as_ref().and_then(|p| p.desktop.takeover) == Some(c.pid);
                        self.focusable(
                            button(
                                text(if confirm {
                                    crate::tr!("Confirmer : arrêter {h}", h = c.holder)
                                } else {
                                    crate::i18n::tr("Prendre la main").to_string()
                                })
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([4, 10])
                            .style(if confirm {
                                button::danger
                            } else {
                                button::secondary
                            })
                            .on_press(wrap(Msg::TakeOver(c.pid))),
                        )
                    } else {
                        Space::new().into()
                    };
                col = col.push(
                    row![
                        column![
                            text(origin.clone())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(fg),
                            text(crate::tr!(
                                "tenu par {h} (pid {pid})",
                                h = c.holder,
                                pid = c.pid
                            ))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim),
                        ]
                        .width(Length::Fill),
                        take,
                        self.lyra_button(&origin, c.prompt()),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
        }
        col = col.push(self.section("Dépendances"));
        col = col.push(
            text("Outils auxquels hyprdesk confie ce qui ne se voit pas. Un outil absent rend seulement sa fonction inopérante ; hyprdesk doctor donne le même relevé.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col = col.push(
            text(crate::tr!("{n}/{m} présentes", n = present, m = list.len()))
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(fg),
        );
        for s in list {
            let (mark, mark_color) = match (&s.found, s.dep.essential) {
                (Some(_), _) => ("✓", fg),
                (None, true) => ("✗", color(g.theme.accent, 1.0)),
                (None, false) => ("✗", dim),
            };
            let detail = match &s.found {
                Some(found) => found.clone(),
                None => crate::tr!("absent — paquet : {p}", p = s.dep.package),
            };
            col = col.push(
                row![
                    text(mark)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(mark_color),
                    column![
                        text(s.dep.name)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                        text(format!("{} · {detail}", crate::i18n::tr(s.dep.feature)))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim),
                    ]
                    .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    /// Onglet Modules : les widgets posés sur ce bureau, et « Ajouter un
    /// widget… » avec seulement les types qui n'y sont pas encore (le
    /// placement fin reste dans Réglages → Widgets).
    fn desktop_modules(&self) -> Element<'_, UiMsg> {
        use super::widgets::{Msg as WMsg, wrap as wwrap};
        let dim = self.ink().dim;
        let (mon, ws) = self.panel_ctx().unwrap_or_default();
        let pending = self
            .panel
            .as_ref()
            .and_then(|p| p.widgets.pending_delete.clone());
        let name_of = |type_id: &str| {
            self.cfg
                .catalog
                .iter()
                .find(|t| t.id == type_id)
                .map_or_else(|| type_id.to_string(), |t| t.name.clone())
        };
        let mut desk = crate::config::resolve::resolve(&self.cfg, &mon, &ws);
        self.keep_widgets_of(&mon, &mut desk);
        let mut list = column![].spacing(6);
        if desk.widgets.is_empty() {
            list = list.push(
                text("Aucun widget sur ce bureau.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(dim),
            );
        }
        for w in &desk.widgets {
            let armed = pending.as_deref() == Some(w.id.as_str());
            list = list.push(
                row![
                    text(name_of(&w.type_id))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(Length::Fill),
                    self.delete_button(armed, wwrap(WMsg::DeleteWidget(w.id.clone()))),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        // Types qui s'allument d'un clic et ne sont pas encore sur le bureau.
        let free: Vec<WidgetChoice> = self
            .cfg
            .catalog
            .iter()
            .filter(|t| t.toggleable && t.error.is_none())
            .filter(|t| {
                !desk.widgets.iter().any(|w| w.type_id == t.id)
                    && !self
                        .cfg
                        .widgets
                        .iter()
                        .any(|w| w.type_id == t.id && !w.in_bar)
            })
            .map(|t| WidgetChoice {
                type_id: t.id.clone(),
                label: t.name.clone(),
            })
            .collect();
        let mut col = column![
            self.section("Modules du bureau"),
            text("Les widgets posés sur ce bureau ; leur place et leur taille se règlent dans Réglages → Widgets.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            list,
        ]
        .spacing(14);
        if !free.is_empty() {
            col = col.push(
                pick_list(free, None::<WidgetChoice>, |c| {
                    wwrap(WMsg::WidgetToggle(c.type_id, true))
                })
                .font(self.font)
                .placeholder(crate::i18n::tr("Ajouter un widget…"))
                .width(260),
            );
        }
        col.into()
    }

    pub(in crate::ui) fn desktop_update(&mut self, msg: Msg) -> Task<UiMsg> {
        let Some(panel) = self.panel.as_mut() else {
            return Task::none();
        };
        match msg {
            Msg::ShowOn(v) => {
                self.settings.show_on = Some(v);
                self.commit()
            }
            Msg::Mode(v) => {
                self.settings.mode = Some(v);
                self.commit()
            }
            Msg::GlassOpacity(v) => {
                self.settings.glass_opacity = Some(v);
                self.apply()
            }
            Msg::Hyprbars(v) => {
                crate::window_profile::set_bars(&mut self.settings, &self.cfg, v);
                self.commit()
            }
            Msg::HyprbarsFound(p) => {
                if let Some(panel) = self.panel.as_mut() {
                    panel.desktop.hyprbars = Some(p);
                }
                Task::none()
            }
            Msg::WindowPlaces(n) => {
                if let Some(p) = self.panel.as_mut() {
                    p.desktop.window_places = n;
                }
                Task::none()
            }
            Msg::ForgetWindowPlaces if self.fenetre => {
                crate::ui::reglages::au_bureau(crate::control::Command::ForgetWindowPlaces)
                    .chain(Task::done(wrap(Msg::WindowPlacesForgotten(Ok(())))))
            }
            Msg::ForgetWindowPlaces => {
                let reply = self.windows.forget();
                Task::perform(
                    async move {
                        reply.await.unwrap_or_else(|_| {
                            Err(crate::i18n::tr("gestionnaire de fenêtres arrêté").into())
                        })
                    },
                    |r| wrap(Msg::WindowPlacesForgotten(r)),
                )
            }
            Msg::WindowPlacesForgotten(r) => {
                if let Err(e) = r {
                    tracing::warn!("{}", crate::tr!("fenêtres : {e}", e = e));
                }
                load_places()
            }
            Msg::Language(l) => {
                self.settings.language = Some(l.to_string());
                self.commit()
            }
            Msg::WorkspaceMode(v) => {
                let (_, ws) = self.panel_ctx().unwrap_or_default();
                let mode = match v {
                    WsMode::Default => None,
                    WsMode::Opaque => Some(Mode::Opaque),
                    WsMode::Glass => Some(Mode::Glass),
                };
                self.settings.set_workspace_mode(&ws, mode);
                self.commit()
            }
            Msg::Font(f) => {
                self.settings.font = Some(f);
                self.commit()
            }
            Msg::FontSize(size) => {
                self.settings.font_size = Some(size);
                self.apply()
            }
            Msg::Fonts(f) => {
                panel.desktop.fonts = f;
                Task::none()
            }
            Msg::TextRenderLoaded(i) => {
                panel.desktop.render = Some(i);
                Task::none()
            }
            Msg::TextRendering(s) => {
                let screens = panel
                    .desktop
                    .render
                    .as_ref()
                    .map(|i| i.screens.clone())
                    .unwrap_or_default();
                self.settings.font_rendering = Some(s.value());
                let saved = self.commit();
                let reload = self.text_render_load();
                Task::batch([saved, apply_text_render(s, screens, reload)])
            }
            Msg::ClipboardHistory(v) => {
                self.settings.clipboard_history = Some(v);
                self.commit()
            }
            Msg::ClipboardWipe => Task::perform(
                async {
                    tokio::task::spawn_blocking(crate::clipboard::wipe)
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                },
                |r| wrap(Msg::ClipboardWiped(r)),
            ),
            Msg::ClipboardWiped(r) => {
                panel.desktop.clip_report = Some(match r {
                    Ok(()) => crate::i18n::tr("Historique du presse-papiers vidé.").to_string(),
                    Err(e) => e,
                });
                Task::none()
            }
            Msg::Autostart(v) => {
                self.settings.autostart = Some(v);
                self.commit()
            }
            Msg::SettingsWindow(v) => {
                self.settings.settings_window = Some(v);
                self.commit()
            }
            Msg::DesktopFiles(v) => {
                // Les icônes du dossier sont ajoutées au chargement : on recharge.
                self.settings.desktop_files = Some(v);
                self.commit_reload()
            }
            Msg::AutostartEntry(id, enabled) => {
                if let Some(e) = crate::autostart::entries().into_iter().find(|e| e.id == id)
                    && let Err(err) = crate::autostart::set_enabled(&e, enabled)
                {
                    tracing::warn!("{}", crate::tr!("démarrage automatique : {e}", e = err));
                }
                Task::none()
            }
            Msg::ComponentRestart(name) => {
                Task::perform(async move { crate::session::restart(&name).await }, |_| {
                    UiMsg::Noop
                })
            }
            Msg::FloatLaunched(v) => {
                self.settings.float_launched = Some(v);
                self.commit()
            }
            Msg::Focus(f) => {
                crate::window_profile::edit_focus(&mut self.settings, &self.cfg, |v| *v = f);
                self.commit()
            }
            Msg::FocusLive(f) => {
                crate::window_profile::edit_focus(&mut self.settings, &self.cfg, |v| *v = f);
                self.apply()
            }
            Msg::TakeOver(pid) => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                if p.desktop.takeover != Some(pid) {
                    p.desktop.takeover = Some(pid);
                    return Task::none();
                }
                p.desktop.takeover = None;
                tracing::warn!(
                    "{}",
                    crate::tr!(
                        "agent polkit concurrent arrêté à la demande (pid {pid})",
                        pid = pid
                    )
                );
                // SAFETY : simple signal à un processus de l'utilisateur.
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
                Task::none()
            }
            Msg::Forced(key, mode) => {
                let mut m = self
                    .settings
                    .forced_modes
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.forced_modes.clone());
                match mode {
                    Some(v) => {
                        m.insert(key, v.to_string());
                    }
                    None => {
                        m.remove(&key);
                    }
                }
                self.settings.forced_modes = Some(m);
                self.commit()
            }
        }
    }
}
