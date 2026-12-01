//! Paquet intégré « Accessibilité » (MLG-483) : le volet des Réglages
//! Système de macOS. Tout ce qui rend le bureau accessible, au même
//! endroit : lecteur d'écran, affichage (contraste, transparence, mouvement,
//! taille du texte), loupe, pointeur et clavier.
//!
//! Aligné sur freedesktop : le lecteur d'écran est Orca, que hyprdesk lance
//! et supervise, annoncé aux applications par `org.a11y.Status` (AT-SPI) ;
//! les surfaces de hyprdesk se décrivent par le pont AT-SPI (`crate::a11y`).
//! Contraste, mouvement et taille du texte passent aux applications par les
//! clés GSettings que lisent le portail Settings et les boîtes à outils
//! (`a11y::desktop`). Les réglages sont ceux du Thème et de Clavier et
//! souris, repris ici : un seul réglage, deux chemins pour le trouver.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::widget::{button, column, row, text};
use iced::{Alignment, Element, Length, Task};

use super::super::hyprset::Store;
use super::super::panel::{PanelMsg, SliderLook, SliderSpec};
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::a11y::desktop::Status;

pub const INFO: PluginInfo = PluginInfo {
    id: "accessibility",
    label: "Accessibilité",
    icon: "preferences-desktop-accessibility",
    summary: "Lecteur d'écran, contraste, mouvement, taille du texte, loupe et pointeur.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Accessibility(m)))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// État du lecteur d'écran (`None` : pas encore lu).
    pub status: Option<Status>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Status),
    ScreenReader(bool),
}

/// Lit l'état du lecteur d'écran hors du fil de l'interface.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(crate::a11y::desktop::status)
                .await
                .unwrap_or_default()
        },
        |s| wrap(Msg::Loaded(s)),
    )
}

/// Relu un peu plus tard : le temps qu'Orca démarre ou s'arrête.
fn reload_later() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            tokio::task::spawn_blocking(crate::a11y::desktop::status)
                .await
                .unwrap_or_default()
        },
        |s| wrap(Msg::Loaded(s)),
    )
}

/// La ligne d'état du lecteur d'écran (clé de traduction), et si c'est un
/// avertissement.
pub fn reader_line(on: bool, s: &Status) -> (&'static str, bool) {
    match (on, s.orca, s.running) {
        (_, false, _) => (
            "Orca n'est pas installé : installez le paquet « orca » de votre distribution, puis rouvrez ce volet.",
            true,
        ),
        (true, true, true) => (
            "Orca lit l'écran. Les applications et les surfaces de hyprdesk se décrivent à lui par AT-SPI.",
            false,
        ),
        (true, true, false) => ("Orca démarre…", false),
        (false, true, true) => (
            "Un Orca lancé hors de hyprdesk tourne : hyprdesk le laisse en place.",
            false,
        ),
        (false, true, false) => (
            "Coupé. Orca est installé ; hyprdesk le lance et le relance s'il s'arrête.",
            false,
        ),
    }
}

impl App {
    /// Porte aux applications les réglages d'accessibilité d'une
    /// configuration chargée (GSettings), hors du fil de l'interface.
    pub(in crate::ui) fn sync_a11y_desktop(&self, cfg: &crate::config::Config) -> Task<UiMsg> {
        if self.preview {
            return Task::none();
        }
        let prefs = crate::a11y::desktop::Prefs::of(&cfg.general);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::a11y::desktop::sync(prefs))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            |r| {
                match r {
                    Ok(done) if !done.is_empty() => {
                        tracing::info!("accessibilité : {}", done.join(", "));
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("accessibilité : {e}"),
                }
                UiMsg::Noop
            },
        )
    }

    pub(in crate::ui) fn accessibility_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let g = &self.cfg.general;
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let theme = super::theme::wrap;
        use super::theme::Msg as T;

        let mut col = column![small(tr(
            "Ces réglages valent pour hyprdesk et pour les applications : hyprdesk les écrit dans GSettings, où le portail Settings (xdg-desktop-portal) et les boîtes à outils (GTK, Qt, Electron) les lisent."
        ))]
        .spacing(10);

        // Lecteur d'écran.
        col = col.push(self.section("Lecteur d'écran"));
        col = col.push(
            self.field(
                "Lecteur d'écran (Orca)",
                "screen_reader",
                self.focusable(
                    self.toggle(g.screen_reader)
                        .on_toggle(|v| wrap(Msg::ScreenReader(v))),
                ),
            ),
        );
        let status = self
            .panel
            .as_ref()
            .and_then(|p| p.accessibility.status.as_ref());
        if let Some(s) = status {
            let (line, warn) = reader_line(g.screen_reader, s);
            let color = if warn {
                crate::ui::tone::warning()
            } else {
                ink.dim
            };
            col = col.push(
                text(tr(line))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(color)
                    .width(Length::Fill),
            );
        }
        col = col.push(small(tr(
            "Allumé, les applications ouvrent leur arbre d'accessibilité (toolkit-accessibility) et org.a11y.Status leur annonce le lecteur d'écran.",
        )));

        // Affichage : les réglages du Thème.
        col = col.push(self.section("Affichage"));
        col = col.push(
            self.field(
                "Contraste renforcé",
                "increase_contrast",
                self.focusable(
                    self.toggle(g.increase_contrast)
                        .on_toggle(move |v| theme(T::IncreaseContrast(v))),
                ),
            ),
        );
        col = col.push(
            self.field(
                "Transparence réduite",
                "reduced_transparency",
                self.focusable(
                    self.toggle(g.reduced_transparency)
                        .on_toggle(move |v| theme(T::ReducedTransparency(v))),
                ),
            ),
        );
        col = col.push(
            self.field(
                "Mouvement réduit",
                "reduced_motion",
                self.focusable(
                    self.toggle(g.reduced_motion)
                        .on_toggle(move |v| theme(T::ReducedMotion(v))),
                ),
            ),
        );
        let text_scale = SliderSpec::new(
            "text_scale",
            (75.0, 200.0),
            1.0,
            move |v| theme(T::TextScale(v.round() as f32 / 100.0)),
            theme(T::Commit),
        );
        col = col.push(self.field(
            "Taille du texte",
            "text_scale",
            self.slider(
                &text_scale,
                f64::from((g.text_scale * 100.0).round()),
                |v| format!("{} %", v.round() as i32),
                SliderLook::fixed(13.0, 240, Alignment::Center),
            ),
        ));
        col = col.push(small(tr(
            "Le contraste passe aux applications par le portail Settings (org.freedesktop.appearance contrast), le mouvement réduit par enable-animations, la taille du texte par text-scaling-factor (GTK, Firefox, Chromium).",
        )));

        // Loupe : celle de Hyprland.
        col = col.push(self.section("Loupe"));
        col = col.push(self.opt_field(Store::Hypr, "cursor.zoom_factor"));
        col = col.push(small(tr(
            "Agrandit l'écran autour du pointeur, qui le fait défiler en bougeant (Hyprland, cursor:zoom_factor) ; à 1, la loupe est coupée.",
        )));

        // Pointeur : la taille du curseur (env.lua, gsettings cursor-size).
        col = col.push(self.section("Pointeur"));
        let size: f64 = self
            .settings
            .hypr
            .as_ref()
            .unwrap_or(&g.hypr)
            .env
            .iter()
            .find(|(k, _)| k == "XCURSOR_SIZE")
            .and_then(|(_, v)| v.parse().ok())
            .or_else(|| {
                std::env::var("XCURSOR_SIZE")
                    .ok()
                    .and_then(|v| v.parse().ok())
            })
            .unwrap_or(24.0);
        let hs = super::super::hyprset::wrap;
        use super::super::hyprset::Msg as H;
        col = col.push(self.field(
            "Taille du pointeur",
            "",
            self.slider(
                &SliderSpec::new(
                    "a11y_cursor_size",
                    (16.0, 96.0),
                    2.0,
                    move |x| hs(H::CursorSize(x)),
                    hs(H::CursorCommit),
                ),
                size,
                |x| format!("{x:.0}"),
                SliderLook::fixed(13.0, 240, Alignment::Center),
            ),
        ));
        col = col.push(small(tr(
            "Appliqué aussitôt et gardé dans env.lua (XCURSOR_SIZE) ; GTK sous Wayland suit gsettings cursor-size quand la mise à l'échelle des applications est automatique (Écrans).",
        )));

        // Clavier.
        col = col.push(self.keyboard_access_field());
        col = col.push(
            row![
                small(tr(
                    "Répétition des touches, dispositions et souris : Clavier et souris."
                )),
                self.focusable(
                    button(
                        crate::i18n::text("Ouvrir")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 12])
                    .style(button::secondary)
                    .on_press(UiMsg::Panel(PanelMsg::Tab("input"))),
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        col.into()
    }

    pub(in crate::ui) fn accessibility_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Loaded(s) => {
                if let Some(p) = self.panel.as_mut() {
                    p.accessibility.status = Some(s);
                }
                Task::none()
            }
            Msg::ScreenReader(v) => {
                self.settings.screen_reader = Some(v);
                Task::batch([self.commit(), reload_later()])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lignes_du_lecteur() {
        let absent = Status::default();
        assert!(reader_line(true, &absent).1, "Orca absent : avertir");
        let s = Status {
            orca: true,
            running: true,
            ..Status::default()
        };
        assert!(!reader_line(true, &s).1);
        assert_ne!(reader_line(true, &s).0, reader_line(false, &s).0);
    }
}
