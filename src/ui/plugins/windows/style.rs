//! Réglages → Fenêtres → Style (MLG-631) : le profil de fenêtres (Hyprland,
//! Windows 11, macOS), le style du plein bureau et ce qu'il pose. Les valeurs
//! viennent de `crate::window_profile` ; le focus et les barres de titre se
//! retouchent aussi dans Réglages → Bureau, qui écrit dans le même style.

use iced::mouse;
use iced::widget::{button, canvas, column, radio, row};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Size, Task};

use crate::config::{FocusMode, FocusOnClose};
use crate::essentials::{self, State};
use crate::i18n::text;
use crate::ui::panel::PanelMsg;
use crate::ui::plugins::{PluginMsg, keys};
use crate::ui::{App, Msg as UiMsg, color};
use crate::window_profile::{self as wp, Prefs, Profile, Style};

#[derive(Debug, Clone)]
pub enum Msg {
    Profile(Profile),
    /// Style du plein bureau sous le profil Hyprland.
    Style(Style),
    Bars(bool),
    Edges(bool),
    /// Barre de titre d'une application (classe) : gardée ou retirée.
    BarOf(String, bool),
    /// Préréglages rendus au style en vigueur.
    Reset,
    /// Raccourcis → Fenêtres et workspaces.
    Touches,
    /// Assistant en quatre étapes.
    Assistant(super::assistant::Msg),
}

pub(super) fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Windows(m)))
}

const CARD_PADDING: f32 = 12.0;
const CARD_SPACING: f32 = 8.0;
/// Hauteur du dessin d'une carte.
const SKETCH: f32 = 84.0;

/// Hauteur de `n` lignes de texte à la taille `size` du thème.
fn lines_height(size: f32, n: f32) -> f32 {
    crate::ui::tokens::ts(size) * 1.3 * n
}

/// Ce que dit la carte d'un profil.
fn summary(p: Profile) -> &'static str {
    match p {
        Profile::Hyprland => "Fenêtres en mosaïque, côte à côte. Le plein bureau à la demande.",
        Profile::Windows => {
            "Fenêtres flottantes. Un clic met devant et agit aussitôt, boutons à droite."
        }
        Profile::Macos => "Fenêtres flottantes. Le premier clic met devant, pastilles à gauche.",
    }
}

/// Dessin d'un profil : des fenêtres, et rien d'autre (la barre, le dock et le
/// fond ne dépendent pas du profil).
struct Sketch {
    profile: Profile,
    line: Color,
    fill: Color,
    accent: Color,
}

impl Sketch {
    fn window(&self, frame: &mut canvas::Frame, r: Rectangle, front: bool) {
        let shape = canvas::Path::rounded_rectangle(
            Point::new(r.x, r.y),
            Size::new(r.width, r.height),
            4.0.into(),
        );
        frame.fill(&shape, self.fill);
        frame.stroke(
            &shape,
            canvas::Stroke::default()
                .with_width(if front { 1.5 } else { 1.0 })
                .with_color(if front { self.accent } else { self.line }),
        );
        if self.profile == Profile::Hyprland {
            return;
        }
        // Barre de titre : trois boutons, à droite ou à gauche.
        let y = r.y + 7.0;
        frame.stroke(
            &canvas::Path::line(
                Point::new(r.x, r.y + 14.0),
                Point::new(r.x + r.width, r.y + 14.0),
            ),
            canvas::Stroke::default()
                .with_width(1.0)
                .with_color(self.line),
        );
        for i in 0..3 {
            let i = i as f32;
            if self.profile == Profile::Macos {
                let c = [
                    Color::from_rgb8(0xff, 0x5f, 0x57),
                    Color::from_rgb8(0xfe, 0xbc, 0x2e),
                    Color::from_rgb8(0x28, 0xc8, 0x40),
                ][i as usize];
                frame.fill(
                    &canvas::Path::circle(Point::new(r.x + 8.0 + i * 8.0, y), 2.5),
                    if front { c } else { self.line },
                );
            } else {
                frame.fill(
                    &canvas::Path::rectangle(
                        Point::new(r.x + r.width - 12.0 - i * 9.0, y - 2.0),
                        Size::new(5.0, 4.0),
                    ),
                    if front && i == 0.0 {
                        self.accent
                    } else {
                        self.line
                    },
                );
            }
        }
    }
}

impl canvas::Program<UiMsg> for Sketch {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        // Cadre de 4 × 2,2, centré : le dessin garde ses proportions.
        let w = bounds.width.min(150.0);
        let h = bounds.height;
        let x0 = (bounds.width - w) / 2.0;
        let at = |x: f32, y: f32, l: f32, t: f32| Rectangle {
            x: x0 + x * w,
            y: y * h,
            width: l * w,
            height: t * h,
        };
        if self.profile == Profile::Hyprland {
            self.window(&mut frame, at(0.03, 0.06, 0.45, 0.88), true);
            self.window(&mut frame, at(0.52, 0.06, 0.45, 0.41), false);
            self.window(&mut frame, at(0.52, 0.53, 0.45, 0.41), false);
        } else {
            self.window(&mut frame, at(0.03, 0.06, 0.62, 0.66), false);
            self.window(&mut frame, at(0.33, 0.28, 0.62, 0.66), true);
        }
        vec![frame.into_geometry()]
    }
}

/// Ce que pose un style, une ligne par réglage : (libellé, valeur).
fn lines(p: &Prefs) -> Vec<(&'static str, &'static str)> {
    let mut l = vec![(
        "Passer au premier plan",
        match p.focus.mode {
            FocusMode::Click => "au clic",
            FocusMode::Mouse => "au survol de la souris",
            FocusMode::Hyprland => "comme hors du bureau",
        },
    )];
    if p.focus.mode == FocusMode::Click {
        l.push((
            "Le clic qui met une fenêtre devant",
            if p.focus.swallow_click {
                "ne fait que la mettre devant"
            } else {
                "agit aussi dans la fenêtre"
            },
        ));
    }
    if p.focus.mode != FocusMode::Hyprland {
        l.push((
            "Quand une fenêtre se ferme",
            match p.focus.on_close {
                FocusOnClose::Next => "la fenêtre suivante prend le clavier",
                FocusOnClose::Cursor => "celle sous le pointeur prend le clavier",
                FocusOnClose::Recent => "la dernière utilisée prend le clavier",
            },
        ));
    }
    l
}

impl App {
    fn profile_card(&self, p: Profile, on: bool, choisir: UiMsg) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let fg = ink.fg;
        self.focusable(
            button(
                column![
                    canvas(Sketch {
                        profile: p,
                        line: Color { a: 0.45, ..fg },
                        fill: Color {
                            a: 1.0,
                            ..color(self.cfg.general.theme.bg, 1.0)
                        },
                        accent,
                    })
                    .width(Length::Fill)
                    .height(SKETCH),
                    text(p.label())
                        .font(self.title_font())
                        .size(crate::ui::tokens::ts(15.0))
                        .color(if on { ink.accent } else { fg }),
                    text(crate::i18n::tr(summary(p)))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(ink.dim),
                ]
                .spacing(CARD_SPACING),
            )
            .padding(CARD_PADDING)
            .width(Length::FillPortion(1))
            // Les trois de même hauteur : celle de la rangée.
            .height(Length::Fill)
            .on_press(choisir)
            .style(move |_, status| button::Style {
                background: Some(
                    if on {
                        Color { a: 0.16, ..accent }
                    } else if matches!(status, button::Status::Hovered) {
                        Color { a: 0.06, ..fg }
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                text_color: fg,
                border: iced::Border::default()
                    .rounded(12)
                    .width(if on { 2 } else { 1 })
                    .color(if on { accent } else { Color { a: 0.15, ..fg } }),
                ..Default::default()
            }),
        )
    }

    /// Les trois profils côte à côte ; la page et l'assistant les montrent.
    pub(super) fn profile_cards(
        &self,
        choisi: Profile,
        choisir: impl Fn(Profile) -> UiMsg,
    ) -> Element<'_, UiMsg> {
        // Le résumé d'une carte passe à la ligne dans un volet étroit.
        let text_lines = if self.panel_width() < 760.0 { 7.0 } else { 3.0 };
        row(Profile::ALL.map(|p| self.profile_card(p, p == choisi, choisir(p))))
            .spacing(12)
            .height(
                CARD_PADDING * 2.0
                    + SKETCH
                    + lines_height(15.0, 1.0)
                    + lines_height(12.0, text_lines)
                    + 2.0 * CARD_SPACING,
            )
            .into()
    }

    /// Applications ouvertes ou déjà écartées : lesquelles gardent une barre
    /// de titre. Certaines dessinent la leur, le titre serait alors doublé.
    fn bars_list(&self) -> Element<'_, UiMsg> {
        let out = &self.cfg.general.hyprbars_exclude;
        let mut classes: Vec<&String> = self
            .clients
            .iter()
            .map(|c| &c.class)
            .filter(|c| !c.is_empty())
            .chain(out)
            .collect();
        classes.sort_by_key(|c| c.to_lowercase());
        classes.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let mut list = column![].spacing(6);
        for class in classes {
            let on = !out.iter().any(|x| x.eq_ignore_ascii_case(class));
            let name = crate::ui::force_quit::app_name(class, &self.apps);
            list = list.push(
                row![
                    self.focusable(
                        self.toggle(on)
                            .on_toggle(move |v| wrap(Msg::BarOf(class.clone(), v)))
                    ),
                    text(name)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(self.ink().fg),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        self.field(
            "Applications avec une barre de titre (à couper pour celles qui dessinent la leur)",
            "hyprbars_exclude",
            list,
        )
    }

    /// Raccourcis du style : ce qui est posé, ce qui est déjà pris et peut
    /// être donné à hyprdesk. hyprland.lua n'est pas modifié.
    fn style_keys(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let warn = crate::ui::tone::warning();
        let small = |s: String, c: Color| {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(c)
        };
        let mut list = column![].spacing(8);
        for l in self
            .key_report
            .essentials
            .iter()
            .filter(|l| essentials::OF_STYLE.contains(&l.id))
        {
            let (combo, c) = match &l.state {
                State::Present { combo, .. } => (combo, ink.fg),
                State::Taken { .. } => (&l.combo, warn),
                State::Off => (&l.combo, ink.dim),
                State::Installed | State::TakenOver => (&l.combo, ink.accent),
            };
            let mut r = row![
                small(essentials::pretty(combo), c).width(130),
                column![
                    small(essentials::line_label(l), ink.fg),
                    small(
                        l.state.describe(),
                        if matches!(l.state, State::Taken { .. }) {
                            warn
                        } else {
                            ink.dim
                        }
                    ),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            let give = match &l.state {
                State::Taken { by, .. } if !by.starts_with("hyprdesk") => {
                    Some(("Prendre", keys::Msg::TakeKey(l.combo.clone())))
                }
                State::TakenOver => Some((
                    "Rendre la combinaison",
                    keys::Msg::ReleaseKey(l.combo.clone()),
                )),
                _ => None,
            };
            if let Some((label, m)) = give {
                r = r.push(
                    self.focusable(
                        button(small(crate::i18n::tr(label).to_string(), ink.fg))
                            .padding([4, 10])
                            .style(button::secondary)
                            .on_press(UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Keys(m)))),
                    ),
                );
            }
            list = list.push(r);
        }
        self.field("Raccourcis du style", "keys.essentials", list)
    }

    pub(in crate::ui) fn window_style_page(&self) -> Element<'_, UiMsg> {
        if let Some(a) = &self.fenetres_assistant {
            return self.style_assistant_page(a);
        }
        let g = &self.cfg.general;
        let ink = self.ink();
        let dim = ink.dim;
        let help = |s: String| {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
        };
        let style = wp::style(&self.cfg);
        let prefs = wp::prefs(&self.cfg);
        let mut col = column![
            self.style_assistant_entree(),
            self.field(
                "Se comporter comme",
                "window_profile",
                self.profile_cards(g.window_profile, |p| wrap(Msg::Profile(p))),
            ),
            help(
                crate::i18n::tr(
                    "Seules les fenêtres changent : la barre, le dock, le thème et le fond \
                     d'écran restent les vôtres. Un workspace en mosaïque garde toujours le \
                     comportement de Hyprland."
                )
                .into()
            ),
        ]
        .spacing(14);
        col = col.push(self.section("En plein bureau"));
        // Le style retouché se dit, et se rend d'un clic.
        if wp::modified(&self.cfg, style) {
            col = col.push(
                row![
                    text(crate::tr!(
                        "{s} : modifié par vous.",
                        s = crate::i18n::tr(style.label())
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(ink.accent)
                    .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Rétablir")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press(wrap(Msg::Reset))
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        let mut list = column![].spacing(6);
        for (label, value) in lines(&prefs) {
            list = list.push(
                row![
                    text(crate::i18n::tr(label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(dim)
                        .width(Length::FillPortion(2)),
                    text(crate::i18n::tr(value))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(ink.fg)
                        .width(Length::FillPortion(3)),
                ]
                .spacing(12),
            );
        }
        col.push(self.field("", "focus", list))
            .push(self.gestes_de_base())
            .push(self.style_a_la_main())
            .into()
    }

    /// Le réglage à la main de ce que pose le style : sections avancées,
    /// repliées.
    fn style_a_la_main(&self) -> Element<'_, UiMsg> {
        let style = wp::style(&self.cfg);
        let mut col = column![].spacing(14);
        if self.cfg.general.window_profile == Profile::Hyprland {
            col = col.push(self.adv("Style du plein bureau", || {
                self.field(
                    "Workspace en plein bureau",
                    "full_desktop_style",
                    row(Style::ALL.map(|s| {
                        self.focusable(
                            radio(crate::i18n::tr(s.label()), s, Some(style), |v| {
                                wrap(Msg::Style(v))
                            })
                            .font(self.font),
                        )
                    }))
                    .spacing(16),
                )
            }));
        }
        col = col
            .push(self.adv("Focus et premier plan", || self.focus_fields()))
            .push(self.adv("Barres de titre et bords", || self.barres_et_bords()));
        if style != Style::Custom && !self.key_report.essentials.is_empty() {
            col = col.push(self.adv("Touches du style et conflits", || {
                column![
                    self.style_keys(),
                    self.aide(
                        "Posés là où votre configuration n'a rien. En mosaïque, les touches \
                         d'ancrage passent à la fenêtre voisine ou l'échangent.",
                    ),
                ]
                .spacing(14)
            }));
        }
        col.into()
    }

    fn aide(&self, s: &'static str) -> Element<'_, UiMsg> {
        text(crate::i18n::tr(s))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(self.ink().dim)
            .into()
    }

    fn barres_et_bords(&self) -> Element<'_, UiMsg> {
        let style = wp::style(&self.cfg);
        let prefs = wp::prefs(&self.cfg);
        let mut col = column![].spacing(14);
        // Dessinées par le compositeur, ou par le greffon Hyprbars.
        let ici = crate::compositeur::actuel();
        let greffons = ici.greffons();
        let possibles = greffons || ici.barres_de_titre();
        if possibles {
            col = col.push(self.field(
                if greffons {
                    "Barres de titre (plugin Hyprbars)"
                } else {
                    "Barres de titre"
                },
                "hyprbars",
                self.focusable(self.toggle(prefs.bars).on_toggle(|v| wrap(Msg::Bars(v)))),
            ));
        }
        let missing = self
            .panel
            .as_ref()
            .is_some_and(|p| p.desktop.hyprbars == Some(None));
        if greffons && prefs.bars && missing {
            col = col.push(self.aide(
                "Hyprbars n'est pas encore compilé : hyprdesk le fait au premier plein \
                 bureau (il faut git, make, g++ et les en-têtes de Hyprland). Le reste du \
                 style s'applique sans lui.",
            ));
        }
        if possibles && prefs.bars {
            col = col.push(self.bars_list());
        }
        if style != Style::Custom {
            col = col.push(self.field(
                "Bords : redimensionner, aimanter, ancrer à la souris",
                "window_edges",
                self.focusable(self.toggle(prefs.edges).on_toggle(|v| wrap(Msg::Edges(v)))),
            ));
        }
        col.push(self.aide(
            "Posé en entrant en plein bureau, rendu en sortant. Le focus et les bords sont \
             des options globales de Hyprland : tant qu'un écran est en plein bureau, ils \
             valent aussi pour un écran voisin en mosaïque.",
        ))
        .into()
    }

    pub(in crate::ui) fn windows_update(&mut self, m: Msg) -> Task<UiMsg> {
        let cfg = self.cfg.clone();
        match m {
            Msg::Profile(p) => self.settings.window_profile = Some(p),
            Msg::Style(s) => self.settings.full_desktop_style = Some(s),
            Msg::Bars(v) => wp::set_bars(&mut self.settings, &cfg, v),
            Msg::Edges(v) => wp::set_edges(&mut self.settings, &cfg, v),
            Msg::BarOf(class, on) => {
                let mut l = cfg.general.hyprbars_exclude.clone();
                l.retain(|x| !x.eq_ignore_ascii_case(&class));
                if !on {
                    l.push(class);
                }
                self.settings.hyprbars_exclude = (!l.is_empty()).then_some(l);
            }
            Msg::Touches => {
                self.subtabs.insert("keys", "essentiels");
                return self.panel_update(PanelMsg::Tab("keys"));
            }
            Msg::Assistant(m) => return self.style_assistant_update(m),
            Msg::Reset => wp::reset(&mut self.settings, &cfg, wp::style(&cfg)),
        }
        self.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Textes choisis à l'affichage : le test du catalogue ne les voit pas.
    #[test]
    fn textes_traduits() {
        let mut all: Vec<&str> = Profile::ALL.into_iter().map(summary).collect();
        all.extend(
            Style::ALL
                .iter()
                .filter(|s| **s == Style::Custom)
                .map(|s| s.label()),
        );
        for mode in [FocusMode::Click, FocusMode::Mouse, FocusMode::Hyprland] {
            for on_close in [
                FocusOnClose::Next,
                FocusOnClose::Cursor,
                FocusOnClose::Recent,
            ] {
                for swallow_click in [false, true] {
                    let mut p = Style::Windows.preset();
                    p.focus = crate::config::DesktopFocus {
                        mode,
                        on_close,
                        swallow_click,
                        ..p.focus
                    };
                    all.extend(lines(&p).into_iter().flat_map(|(l, v)| [l, v]));
                }
            }
        }
        let missing: Vec<&str> = all
            .into_iter()
            .filter(|t| !crate::i18n::has_english(t))
            .collect();
        assert!(missing.is_empty(), "sans traduction : {missing:#?}");
    }
}
