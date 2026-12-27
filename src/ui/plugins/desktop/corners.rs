//! Coins actifs (MLG-364) : une action par coin d'écran — Exposé, plein
//! bureau, Lanceur, centre de notifications, verrouillage, extinction des
//! écrans, Panorama — déclenchée quand le pointeur y reste le temps réglé.
//!
//! Chaque coin réglé de chaque écran a sa surface : un carré de
//! [`SIZE`] px au calque `Overlay`, sans zone réservée ni clavier, comme la
//! bande de rappel de la barre par-dessus un plein écran. Un écran qui
//! affiche une fenêtre en plein écran n'en a pas ; un coin collé à un autre
//! écran non plus (le pointeur y passe au voisin, il ne s'y arrête pas).
//!
//! Déclenché, le coin s'allume brièvement (quart de disque à l'accent du
//! thème) puis reste éteint tant que le pointeur ne l'a pas quitté : une
//! surface ouverte par-dessus (Exposé) ne le relance pas en se refermant.
//!
//! Un coin peut demander une touche de modification tenue enfoncée
//! (MLG-412, `corners.<coin>_modifier`), au survol comme au clic : il ne
//! part plus par mégarde. Un coin n'a jamais le clavier ; l'état des
//! touches est lu au cœur ([`crate::modkeys`]) au moment où le délai est
//! écoulé, puis relu tant que le pointeur reste au coin sans la touche.
//! Sans touche choisie, rien ne change.
//!
//! Réglages : `ui.corners` (`corners.top_left`… `corners.delay`), page
//! Réglages → Bureau → Coins actifs ; `hyprdesk config set corners.<coin>`.

use std::collections::HashMap;
use std::time::Duration;

use iced::widget::{Space, container, mouse_area};
use iced::window::Id;
use iced::{Border, Element, Length, Task};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use crate::config::General;
use crate::control::Command;
use crate::modkeys::{Held, Modifier};
use crate::ui::{App, Msg, color};

/// Côté de la surface d'un coin au repos (px logiques).
pub const SIZE: u32 = 2;
/// Côté du retour visuel au déclenchement.
pub const FLASH: u32 = 44;
/// Durée du retour visuel.
const FLASH_MS: u64 = 420;
/// Le pointeur a quitté un coin déclenché quand il en est à plus de tant de px.
const AWAY: f32 = 12.0;
/// Rythme du relevé du pointeur, le temps qu'il quitte un coin déclenché.
const WATCH_MS: u64 = 300;
/// Rythme de la relecture des touches, le pointeur au coin sans la touche
/// demandée.
const KEYS_MS: u64 = 150;
const NAMESPACE: &str = "hyprdesk-corner";

/// Un coin d'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    /// Clé de l'option (`corners.<clé>`).
    pub fn key(self) -> &'static str {
        match self {
            Corner::TopLeft => "top_left",
            Corner::TopRight => "top_right",
            Corner::BottomLeft => "bottom_left",
            Corner::BottomRight => "bottom_right",
        }
    }

    fn top(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::TopRight)
    }

    fn left(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::BottomLeft)
    }

    /// Point du coin, en coordonnées globales, pour un écran `(x, y, l, h)`.
    fn point(self, r: Rect) -> (f32, f32) {
        (
            if self.left() { r.0 } else { r.0 + r.2 },
            if self.top() { r.1 } else { r.1 + r.3 },
        )
    }
}

/// Libellé d'une action des coins (Réglages).
pub fn label(action: &str) -> &'static str {
    match action {
        "expose" => "Exposé",
        "desktop" => "Plein bureau",
        "launcher" => "Lanceur",
        "notifications" => "Centre de notifications",
        "lock" => "Verrouiller l'écran",
        "screens-off" => "Éteindre les écrans",
        "panorama" => "Panorama",
        _ => "Aucune",
    }
}

/// Ce que fait une action : une commande du bureau, ou le verrouillage
/// (`None` pour celui-ci comme pour « aucune » : voir [`App::corner_fire`]).
pub fn command(action: &str) -> Option<Command> {
    Some(match action {
        "expose" => Command::Expose(false),
        "desktop" => Command::Toggle,
        "launcher" => Command::Search,
        "notifications" => Command::Focus("notifications".into()),
        "screens-off" => Command::ScreensOff,
        "panorama" => Command::Panorama("toggle".into()),
        _ => return None,
    })
}

/// Action réglée d'un coin (`none` si aucune ou inconnue).
pub fn action(g: &General, corner: Corner) -> String {
    let a = crate::design_options::choice(g, &format!("corners.{}", corner.key()));
    if crate::design_options::CORNER_ACTIONS.contains(&a.as_str()) {
        a
    } else {
        "none".into()
    }
}

/// Touche demandée par un coin (`None` : aucune, ou réglage inconnu).
pub fn modifier(g: &General, corner: Corner) -> Option<Modifier> {
    Modifier::parse(&crate::design_options::choice(
        g,
        &format!("corners.{}_modifier", corner.key()),
    ))
}

/// Libellé du choix de touche d'un coin (Réglages).
pub fn modifier_label(m: Option<Modifier>) -> &'static str {
    match m {
        None => "Sans touche",
        Some(Modifier::Super) => "Avec ⌘ Super",
        Some(Modifier::Alt) => "Avec ⌥ Alt",
        Some(Modifier::Ctrl) => "Avec ⌃ Ctrl",
        Some(Modifier::Shift) => "Avec ⇧ Maj",
    }
}

/// Délai avant déclenchement.
pub fn delay(g: &General) -> Duration {
    Duration::from_millis(crate::design_options::num(g, "corners.delay").max(0.0) as u64)
}

/// Rectangle d'un écran dans l'espace global : `(x, y, largeur, hauteur)`.
pub type Rect = (f32, f32, f32, f32);

/// Le coin `corner` de l'écran `r` est-il un vrai coin, où le pointeur
/// s'arrête ? Non si un autre écran touche l'un de ses deux bords à cet
/// endroit (`others` : les autres écrans, `(x, y, l, h)`).
pub fn free(r: Rect, corner: Corner, others: &[Rect]) -> bool {
    let (cx, cy) = corner.point(r);
    // Juste au-delà du coin, le long de chaque bord et en diagonale.
    let dx = if corner.left() { -0.5 } else { 0.5 };
    let dy = if corner.top() { -0.5 } else { 0.5 };
    // Juste en deçà du coin, à l'intérieur de l'écran.
    let ix = cx - dx;
    let iy = cy - dy;
    let inside =
        |(x, y): (f32, f32), o: &Rect| x >= o.0 && x < o.0 + o.2 && y >= o.1 && y < o.1 + o.3;
    ![(cx + dx, iy), (ix, cy + dy), (cx + dx, cy + dy)]
        .iter()
        .any(|p| others.iter().any(|o| inside(*p, o)))
}

/// Le pointeur `(x, y)` est-il encore au coin `corner` de l'écran `r` ?
pub fn near(r: Rect, corner: Corner, (x, y): (f32, f32)) -> bool {
    let (cx, cy) = corner.point(r);
    (x - cx).abs() <= AWAY && (y - cy).abs() <= AWAY
}

/// Coins voulus : `(écran, coin)` pour chaque coin réglé d'un écran allumé
/// sans plein écran, et qui est un vrai coin.
pub fn wanted(
    screens: &[(String, Rect, bool)],
    actions: &[(Corner, String)],
) -> Vec<(String, Corner)> {
    let mut out = Vec::new();
    for (name, r, active) in screens {
        if !active {
            continue;
        }
        let others: Vec<_> = screens
            .iter()
            .filter(|(n, ..)| n != name)
            .map(|(_, o, _)| *o)
            .collect();
        for (c, a) in actions {
            if a != "none" && free(*r, *c, &others) {
                out.push((name.clone(), *c));
            }
        }
    }
    out
}

/// Contour du quart de disque du retour visuel, centré au coin de l'écran,
/// dans une surface `w` × `h` : le coin, puis l'arc tourné vers l'intérieur.
fn sector(corner: Corner, w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let (cx, sx) = if corner.left() { (0.0, 1.0) } else { (w, -1.0) };
    let (cy, sy) = if corner.top() { (0.0, 1.0) } else { (h, -1.0) };
    let mut out = vec![(cx, cy)];
    for i in 0..=24 {
        let t = std::f32::consts::FRAC_PI_2 * i as f32 / 24.0;
        out.push((cx + sx * r * t.cos(), cy + sy * r * t.sin()));
    }
    out
}

/// Le retour visuel dessiné (un quart de disque à l'accent).
struct Flash {
    corner: Corner,
    color: iced::Color,
}

impl iced::widget::canvas::Program<Msg> for Flash {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let r = bounds.width.min(bounds.height);
        let points = sector(self.corner, bounds.width, bounds.height, r);
        let path = canvas::Path::new(|p| {
            for (i, (x, y)) in points.iter().enumerate() {
                let pt = iced::Point::new(*x, *y);
                if i == 0 { p.move_to(pt) } else { p.line_to(pt) }
            }
            p.close();
        });
        frame.fill(&path, self.color);
        vec![frame.into_geometry()]
    }
}

/// Message des coins actifs.
#[derive(Debug, Clone)]
pub enum CMsg {
    /// Pointeur entré sur un coin, ou sorti.
    Hover(Id, bool),
    /// Délai écoulé depuis l'entrée (génération du survol).
    Arm(Id, u64),
    /// Clic dans le coin : l'action tout de suite.
    Press(Id),
    /// Relevé du pointeur : a-t-il quitté le coin déclenché ?
    Watch(Id),
    /// Pointeur relevé (`None` : inconnu).
    Seen(Id, Option<(f32, f32)>),
    /// Fin du retour visuel.
    FlashEnd(Id, u64),
    /// Touches relues pour un coin qui en demande une : après le délai
    /// (génération du survol) ou après un clic (`None`).
    Keys(Id, Option<u64>, Option<Held>),
    /// Hyprland sait-il dire l'état des touches (`None` : injoignable) ?
    KeysKnown(Option<bool>),
}

/// État des coins actifs.
#[derive(Default)]
pub struct Corners {
    surfaces: HashMap<Id, (String, Corner)>,
    hover: Option<(Id, u64)>,
    generation: u64,
    /// Coin déclenché que le pointeur n'a pas encore quitté.
    spent: Option<Id>,
    flash: Option<(Id, u64)>,
    /// `hl.is_key_down` présent dans ce Hyprland, relevé une fois qu'un
    /// coin demande une touche (`None` : pas encore su).
    keys_known: Option<bool>,
    keys_asked: bool,
}

impl Corners {
    pub fn owns(&self, id: Id) -> bool {
        self.surfaces.contains_key(&id)
    }

    /// Surface fermée par le compositeur (écran parti) : oubliée, le
    /// prochain relevé des écrans la recrée s'il le faut.
    pub fn forget(&mut self, id: Id) {
        self.surfaces.remove(&id);
        if self.hover.is_some_and(|(h, _)| h == id) {
            self.hover = None;
        }
        if self.spent == Some(id) {
            self.spent = None;
        }
    }
}

fn wrap(m: CMsg) -> Msg {
    Msg::Corner(m)
}

impl App {
    fn screen_rect(&self, monitor: &str) -> Option<Rect> {
        self.monitors
            .iter()
            .find(|m| m.name == monitor)
            .map(|m| (m.x, m.y, m.width as f32, m.height as f32))
    }

    /// Crée ou retire les surfaces des coins : écrans, plein écran, réglages.
    pub(in crate::ui) fn sync_corners(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        let g = &self.cfg.general;
        let actions: Vec<(Corner, String)> =
            Corner::ALL.iter().map(|c| (*c, action(g, *c))).collect();
        let screens: Vec<_> = self
            .monitors
            .iter()
            .map(|m| {
                (
                    m.name.clone(),
                    (m.x, m.y, m.width as f32, m.height as f32),
                    !m.dpms_off && !self.fullscreen_on(&m.name),
                )
            })
            .collect();
        let want = wanted(&screens, &actions);
        let mut tasks = Vec::new();
        if !self.corners.keys_asked && Corner::ALL.iter().any(|c| modifier(g, *c).is_some()) {
            self.corners.keys_asked = true;
            tasks.push(Task::perform(
                async {
                    tokio::task::spawn_blocking(crate::modkeys::available)
                        .await
                        .ok()
                        .flatten()
                },
                |k| wrap(CMsg::KeysKnown(k)),
            ));
        }
        let gone: Vec<Id> = self
            .corners
            .surfaces
            .iter()
            .filter(|(_, s)| !want.contains(s))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.corners.forget(id);
            tasks.push(iced::window::close(id));
        }
        for (monitor, corner) in want {
            if self
                .corners
                .surfaces
                .values()
                .any(|s| s.0 == monitor && s.1 == corner)
            {
                continue;
            }
            let id = Id::unique();
            let vertical = if corner.top() {
                LsAnchor::Top
            } else {
                LsAnchor::Bottom
            };
            let side = if corner.left() {
                LsAnchor::Left
            } else {
                LsAnchor::Right
            };
            self.corners.surfaces.insert(id, (monitor.clone(), corner));
            tasks.push(Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((SIZE, SIZE)),
                    layer: Layer::Overlay,
                    anchor: vertical | side,
                    // Au coin même, par-dessus la zone réservée de la barre.
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::OutputName(monitor),
                    namespace: Some(NAMESPACE.into()),
                    ..Default::default()
                },
                id,
            }));
        }
        Task::batch(tasks)
    }

    pub(in crate::ui) fn corners_update(&mut self, msg: CMsg) -> Task<Msg> {
        match msg {
            CMsg::Hover(id, true) => {
                if !self.corners.owns(id) || self.corners.spent == Some(id) || self.locked {
                    return Task::none();
                }
                self.corners.generation += 1;
                let generation = self.corners.generation;
                self.corners.hover = Some((id, generation));
                Task::perform(tokio::time::sleep(delay(&self.cfg.general)), move |_| {
                    wrap(CMsg::Arm(id, generation))
                })
            }
            CMsg::Hover(id, false) => {
                if self.corners.hover.is_some_and(|(h, _)| h == id) {
                    self.corners.hover = None;
                }
                Task::none()
            }
            CMsg::Arm(id, generation) => {
                if self.corners.hover != Some((id, generation)) {
                    return Task::none();
                }
                if self.corner_modifier(id).is_some() {
                    return read_keys(id, Some(generation));
                }
                self.corner_fire(id)
            }
            CMsg::Press(id) => {
                if self.corners.spent == Some(id) {
                    return Task::none();
                }
                if self.corner_modifier(id).is_some() {
                    return read_keys(id, None);
                }
                self.corner_fire(id)
            }
            CMsg::Keys(id, generation, held) => {
                let current = match generation {
                    Some(g) => self.corners.hover == Some((id, g)),
                    None => self.corners.spent != Some(id) && !self.locked,
                };
                if !current {
                    return Task::none();
                }
                if crate::modkeys::allows(self.corner_modifier(id), held) {
                    return self.corner_fire(id);
                }
                match generation {
                    // Toujours au coin : relire, la touche peut venir.
                    Some(g) => Task::perform(
                        tokio::time::sleep(Duration::from_millis(KEYS_MS)),
                        move |_| wrap(CMsg::Arm(id, g)),
                    ),
                    None => Task::none(),
                }
            }
            CMsg::KeysKnown(k) => {
                self.corners.keys_known = k;
                Task::none()
            }
            CMsg::Watch(id) => Task::perform(
                async {
                    tokio::task::spawn_blocking(crate::hypr::cursor_pos)
                        .await
                        .ok()
                        .flatten()
                },
                move |pos| wrap(CMsg::Seen(id, pos)),
            ),
            CMsg::Seen(id, pos) => {
                if self.corners.spent != Some(id) {
                    return Task::none();
                }
                if self.corner_away(id, pos) {
                    self.corners.spent = None;
                    return Task::none();
                }
                Task::perform(
                    tokio::time::sleep(Duration::from_millis(WATCH_MS)),
                    move |_| wrap(CMsg::Watch(id)),
                )
            }
            CMsg::FlashEnd(id, generation) => {
                if self.corners.flash != Some((id, generation)) {
                    return Task::none();
                }
                self.corners.flash = None;
                if !self.corners.owns(id) {
                    return Task::none();
                }
                Task::done(Msg::SizeChange {
                    id,
                    size: (SIZE, SIZE),
                })
            }
        }
    }

    /// Touche demandée par le coin `id`.
    fn corner_modifier(&self, id: Id) -> Option<Modifier> {
        let (_, corner) = self.corners.surfaces.get(&id)?;
        modifier(&self.cfg.general, *corner)
    }

    /// Le pointeur relevé est-il loin du coin `id` ? Position inconnue :
    /// oui, le coin se réarme (mieux vaut un coin de trop qu'un coin mort).
    fn corner_away(&self, id: Id, pos: Option<(f32, f32)>) -> bool {
        let Some(pos) = pos else { return true };
        let Some((monitor, corner)) = self.corners.surfaces.get(&id) else {
            return true;
        };
        self.screen_rect(monitor)
            .is_none_or(|r| !near(r, *corner, pos))
    }

    /// L'action du coin `id`, son retour visuel, puis le coin attend que le
    /// pointeur le quitte.
    fn corner_fire(&mut self, id: Id) -> Task<Msg> {
        let Some((_, corner)) = self.corners.surfaces.get(&id).cloned() else {
            return Task::none();
        };
        let a = action(&self.cfg.general, corner);
        let act = match (a.as_str(), command(&a)) {
            ("lock", _) => self.run_from_desktop("hyprdesk lock".into(), false),
            (_, Some(c)) => Task::done(Msg::Control(c)),
            _ => return Task::none(),
        };
        self.corners.hover = None;
        self.corners.spent = Some(id);
        self.corners.generation += 1;
        let generation = self.corners.generation;
        self.corners.flash = Some((id, generation));
        Task::batch([
            act,
            Task::done(Msg::SizeChange {
                id,
                size: (FLASH, FLASH),
            }),
            Task::perform(
                tokio::time::sleep(Duration::from_millis(FLASH_MS)),
                move |_| wrap(CMsg::FlashEnd(id, generation)),
            ),
            Task::perform(
                tokio::time::sleep(Duration::from_millis(WATCH_MS)),
                move |_| wrap(CMsg::Watch(id)),
            ),
        ])
    }

    /// Surface d'un coin : zone de survol, ou le retour visuel allumé.
    pub(in crate::ui) fn view_corner(&self, id: Id) -> Element<'_, Msg> {
        let flashing = self.corners.flash.is_some_and(|(f, _)| f == id);
        let corner = self.corners.surfaces.get(&id).map(|s| s.1);
        let body: Element<'_, Msg> = match corner {
            Some(corner) if flashing => {
                // Transparence réduite : l'accent presque plein.
                let alpha = if crate::ui::tokens::reduced_transparency() {
                    0.9
                } else {
                    0.38
                };
                let accent = color(self.cfg.general.theme.accent, alpha);
                iced::widget::canvas(Flash {
                    corner,
                    color: accent,
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }
            _ => Space::new().width(Length::Fill).height(Length::Fill).into(),
        };
        mouse_area(body)
            .on_enter(wrap(CMsg::Hover(id, true)))
            .on_exit(wrap(CMsg::Hover(id, false)))
            .on_press(wrap(CMsg::Press(id)))
            .into()
    }
}

/// Relit les touches enfoncées (hors du fil de l'interface).
fn read_keys(id: Id, generation: Option<u64>) -> Task<Msg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(crate::modkeys::held)
                .await
                .ok()
                .flatten()
        },
        move |held| wrap(CMsg::Keys(id, generation, held)),
    )
}

/// Choix d'une touche dans la liste d'un coin (Réglages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChoice(pub Option<Modifier>);

impl std::fmt::Display for KeyChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(modifier_label(self.0)))
    }
}

/// Choix d'une action dans la liste d'un coin (Réglages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice(pub &'static str);

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(label(self.0)))
    }
}

fn design_opt(name: String, value: String, commit: bool) -> Msg {
    crate::ui::plugins::theme::wrap(crate::ui::plugins::theme::Msg::DesignOpt(
        name, value, commit,
    ))
}

impl App {
    /// Réglages → Bureau → Coins actifs : le schéma de l'écran, une liste
    /// par coin, le délai.
    pub(in crate::ui) fn corners_section(&self) -> Element<'_, Msg> {
        use crate::i18n::text;
        use crate::ui::panel::{SliderLook, SliderSpec};
        use iced::widget::{column, pick_list, row};
        use iced::{Alignment, Color};
        let g = &self.cfg.general;
        let dim = self.ink().dim;
        let fg = color(g.theme.fg, 1.0);
        let accent = color(g.theme.accent, 1.0);
        let choices: Vec<Choice> = crate::design_options::CORNER_ACTIONS
            .iter()
            .map(|a| Choice(a))
            .collect();
        let keys: Vec<KeyChoice> = std::iter::once(KeyChoice(None))
            .chain(Modifier::ALL.into_iter().map(|m| KeyChoice(Some(m))))
            .collect();
        let pick = |corner: Corner| -> Element<'_, Msg> {
            let chosen = action(g, corner);
            let current = choices.iter().copied().find(|c| c.0 == chosen);
            let actions = self.choosable(
                pick_list(choices.clone(), current, move |c: Choice| {
                    design_opt(format!("corners.{}", corner.key()), c.0.to_string(), true)
                })
                .font(self.font)
                .text_size(13)
                .width(200),
            );
            if chosen == "none" {
                return actions;
            }
            // La touche à tenir, sous l'action (MLG-412).
            let key = self.choosable(
                pick_list(
                    keys.clone(),
                    Some(KeyChoice(modifier(g, corner))),
                    move |k: KeyChoice| {
                        design_opt(
                            format!("corners.{}_modifier", corner.key()),
                            k.0.map_or("none", Modifier::key).to_string(),
                            true,
                        )
                    },
                )
                .font(self.font)
                .text_size(13)
                .width(200),
            );
            column![actions, key].spacing(6).into()
        };
        let radius = crate::ui::design::RADIUS;
        let screen = container(
            column![
                row![
                    pick(Corner::TopLeft),
                    Space::new().width(Length::Fill),
                    pick(Corner::TopRight)
                ],
                container(
                    text("Écran")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim)
                )
                .center_x(Length::Fill)
                .center_y(Length::Fill),
                row![
                    pick(Corner::BottomLeft),
                    Space::new().width(Length::Fill),
                    pick(Corner::BottomRight)
                ],
            ]
            .height(Length::Fill),
        )
        .padding(10)
        .width(Length::Fixed(520.0))
        .height(Length::Fixed(260.0))
        .style(move |_| container::Style {
            background: Some(Color { a: 0.06, ..accent }.into()),
            border: Border {
                color: Color { a: 0.45, ..fg },
                width: 1.0,
                radius: radius.into(),
            },
            ..container::Style::default()
        });
        let active = self.corners.surfaces.len();
        let state = match active {
            0 => crate::i18n::tr("Aucun coin actif en ce moment.").to_string(),
            n => crate::tr!(
                "{n} coin(s) actif(s) en ce moment, tous écrans compris.",
                n = n
            ),
        };
        let delay_ms = crate::design_options::num(g, "corners.delay");
        let with_keys = Corner::ALL
            .iter()
            .any(|c| action(g, *c) != "none" && modifier(g, *c).is_some());
        let keys_note = match self.corners.keys_known {
            Some(false) if with_keys => Some(
                "Ce Hyprland ne dit pas quelles touches sont enfoncées (hl.is_key_down, \
                 Hyprland 0.57 ou plus) : un coin qui demande une touche ne part pas.",
            ),
            _ => None,
        };
        let page = column![
            self.section("Coins actifs"),
            text(
                "Amenez le pointeur dans un coin de l'écran et laissez-le le temps du délai : \
                 l'action choisie part, le coin s'allume brièvement. Il se réarme quand le \
                 pointeur l'a quitté. Un clic dans le coin la lance aussi tout de suite."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            screen,
            self.field(
                "Délai avant déclenchement",
                "corners.delay",
                self.slider(
                    &SliderSpec::new(
                        "corners_delay",
                        (0.0, 2000.0),
                        50.0,
                        |v| design_opt("corners.delay".into(), format!("{}", v.round()), false),
                        crate::ui::plugins::theme::wrap(crate::ui::plugins::theme::Msg::Commit),
                    ),
                    delay_ms,
                    |v| format!("{:.0} ms", v),
                    SliderLook::fixed(13.0, 260, Alignment::Start),
                ),
            ),
            text(
                "Une touche choisie sous un coin doit être tenue enfoncée pour qu'il parte, \
                 au survol comme au clic : le coin ne part plus par mégarde."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            text(
                "Les coins sont inactifs sur un écran qui affiche une fenêtre en plein écran, \
                 et là où un autre écran touche le coin : le pointeur y passe au voisin."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(14);
        let ink = self.ink().fg;
        let page = match keys_note {
            Some(n) => page.push(
                text(n)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(ink),
            ),
            None => page,
        };
        page.push(
            text(state)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        )
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = (0.0, 0.0, 1920.0, 1080.0);
    /// Un second écran à droite de A, plus haut que lui.
    const B: Rect = (1920.0, -200.0, 2560.0, 1440.0);

    #[test]
    fn un_ecran_seul_a_quatre_coins() {
        for c in Corner::ALL {
            assert!(free(A, c, &[]), "{c:?}");
        }
    }

    #[test]
    fn un_coin_colle_au_voisin_n_est_pas_actif() {
        // A : ses coins de droite touchent B (le pointeur passe à B).
        assert!(free(A, Corner::TopLeft, &[B]));
        assert!(free(A, Corner::BottomLeft, &[B]));
        assert!(!free(A, Corner::TopRight, &[B]));
        assert!(!free(A, Corner::BottomRight, &[B]));
        // B : plus haut que A, ses coins gauches dépassent A, restent des coins.
        assert!(free(B, Corner::TopLeft, &[A]));
        assert!(free(B, Corner::BottomLeft, &[A]));
        assert!(free(B, Corner::TopRight, &[A]));
    }

    #[test]
    fn un_voisin_en_diagonale_retire_le_coin() {
        let d = (1920.0, 1080.0, 1920.0, 1080.0);
        assert!(!free(A, Corner::BottomRight, &[d]));
        assert!(free(A, Corner::TopRight, &[d]));
    }

    #[test]
    fn coins_voulus() {
        let screens = vec![("A".to_string(), A, true), ("B".to_string(), B, false)];
        let actions = vec![
            (Corner::TopLeft, "none".to_string()),
            (Corner::TopRight, "expose".to_string()),
            (Corner::BottomLeft, "lock".to_string()),
            (Corner::BottomRight, "none".to_string()),
        ];
        // B en plein écran : aucun coin ; A : son coin haut-droit touche B.
        assert_eq!(
            wanted(&screens, &actions),
            vec![("A".to_string(), Corner::BottomLeft)]
        );
    }

    #[test]
    fn le_quart_de_disque_part_du_coin() {
        let w = FLASH as f32;
        for c in Corner::ALL {
            let pts = sector(c, w, w, w);
            let corner = pts[0];
            assert_eq!(corner.0 == 0.0, c.left(), "{c:?}");
            assert_eq!(corner.1 == 0.0, c.top(), "{c:?}");
            // Tout le contour tient dans la surface, à un rayon du coin.
            for (x, y) in &pts {
                assert!((-0.01..=w + 0.01).contains(x) && (-0.01..=w + 0.01).contains(y));
                let d = ((x - corner.0).powi(2) + (y - corner.1).powi(2)).sqrt();
                assert!(d <= w + 0.01);
            }
        }
    }

    #[test]
    fn pointeur_au_coin() {
        assert!(near(A, Corner::BottomRight, (1919.0, 1079.0)));
        assert!(near(A, Corner::TopLeft, (5.0, 3.0)));
        assert!(!near(A, Corner::TopLeft, (40.0, 0.0)));
    }

    #[test]
    fn chaque_action_a_son_effet() {
        for a in crate::design_options::CORNER_ACTIONS {
            match *a {
                "none" | "lock" => assert!(command(a).is_none()),
                _ => assert!(command(a).is_some(), "{a}"),
            }
            if *a != "none" {
                assert_ne!(label(a), "Aucune", "{a}");
            }
        }
    }

    #[test]
    fn reglages_par_defaut() {
        let g = General::default();
        assert_eq!(action(&g, Corner::BottomLeft), "expose");
        assert_eq!(action(&g, Corner::TopLeft), "none");
        assert_eq!(delay(&g), Duration::from_millis(250));
        // Sans touche par défaut (MLG-412) : le comportement de MLG-364.
        for c in Corner::ALL {
            assert_eq!(modifier(&g, c), None, "{c:?}");
        }
    }

    #[test]
    fn touche_reglee_par_coin() {
        use crate::config::Config;
        use crate::design_options::{set, unset};
        let cfg = Config::default();
        let mut s = crate::settings::Settings::default();
        set(&mut s, &cfg, "corners.bottom_left_modifier", "ctrl").unwrap();
        set(&mut s, &cfg, "corners.top_right_modifier", "super").unwrap();
        // Hors de la liste : refusé.
        assert!(set(&mut s, &cfg, "corners.top_left_modifier", "hyper").is_err());
        let mut g = cfg.general.clone();
        g.plugin_options = s.plugin_options.clone().unwrap();
        assert_eq!(modifier(&g, Corner::BottomLeft), Some(Modifier::Ctrl));
        assert_eq!(modifier(&g, Corner::TopRight), Some(Modifier::Super));
        assert_eq!(modifier(&g, Corner::TopLeft), None);
        assert_eq!(modifier(&g, Corner::BottomRight), None);
        unset(&mut s, &cfg, "corners.bottom_left_modifier");
        g.plugin_options = s.plugin_options.clone().unwrap();
        assert_eq!(modifier(&g, Corner::BottomLeft), None);
    }

    /// Une `App` d'essai avec le coin bas-gauche (Exposé) sur `DP-1`,
    /// `modifier` réglé ou non.
    fn app_au_coin(modifier: Option<&str>) -> (App, Id) {
        use crate::config::Config;
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-ui-test/config.lua"),
            true,
        )
        .0;
        if let Some(m) = modifier {
            let cfg = Config::default();
            let mut s = crate::settings::Settings::default();
            crate::design_options::set(&mut s, &cfg, "corners.bottom_left_modifier", m).unwrap();
            std::sync::Arc::make_mut(&mut app.cfg)
                .general
                .plugin_options = s.plugin_options.clone().unwrap();
        }
        let id = Id::unique();
        app.corners
            .surfaces
            .insert(id, ("DP-1".into(), Corner::BottomLeft));
        (app, id)
    }

    fn survol(app: &mut App, id: Id) -> u64 {
        let _ = app.corners_update(CMsg::Hover(id, true));
        app.corners.hover.unwrap().1
    }

    #[tokio::test]
    async fn coin_sans_touche_inchange() {
        let (mut app, id) = app_au_coin(None);
        let g = survol(&mut app, id);
        let _ = app.corners_update(CMsg::Arm(id, g));
        assert_eq!(app.corners.spent, Some(id));
    }

    #[tokio::test]
    async fn coin_avec_touche_au_survol() {
        let (mut app, id) = app_au_coin(Some("ctrl"));
        let g = survol(&mut app, id);
        // Le délai écoulé : rien ne part avant la relecture des touches.
        let _ = app.corners_update(CMsg::Arm(id, g));
        assert_eq!(app.corners.spent, None);
        // Aucune touche, une autre touche, un état inconnu : le coin attend.
        for held in [
            Some(Held::default()),
            Some(Held::of(&[Modifier::Super])),
            None,
        ] {
            let _ = app.corners_update(CMsg::Keys(id, Some(g), held));
            assert_eq!(app.corners.spent, None);
            assert_eq!(app.corners.hover, Some((id, g)));
        }
        // La touche vient, le pointeur toujours au coin : il part.
        let _ = app.corners_update(CMsg::Keys(id, Some(g), Some(Held::of(&[Modifier::Ctrl]))));
        assert_eq!(app.corners.spent, Some(id));
    }

    #[tokio::test]
    async fn touche_venue_apres_le_depart_du_pointeur() {
        let (mut app, id) = app_au_coin(Some("alt"));
        let g = survol(&mut app, id);
        let _ = app.corners_update(CMsg::Hover(id, false));
        let _ = app.corners_update(CMsg::Keys(id, Some(g), Some(Held::of(&[Modifier::Alt]))));
        assert_eq!(app.corners.spent, None);
    }

    #[tokio::test]
    async fn clic_avec_touche() {
        let (mut app, id) = app_au_coin(Some("shift"));
        let _ = app.corners_update(CMsg::Press(id));
        assert_eq!(app.corners.spent, None);
        let _ = app.corners_update(CMsg::Keys(id, None, Some(Held::default())));
        assert_eq!(app.corners.spent, None);
        let _ = app.corners_update(CMsg::Keys(id, None, Some(Held::of(&[Modifier::Shift]))));
        assert_eq!(app.corners.spent, Some(id));
        // Déclenché, il ne repart pas tant que le pointeur ne l'a pas quitté.
        let _ = app.corners_update(CMsg::Keys(id, None, Some(Held::of(&[Modifier::Shift]))));
        assert_eq!(app.corners.spent, Some(id));
    }

    #[test]
    fn chaque_touche_a_son_libelle_et_son_reglage() {
        assert_eq!(modifier_label(None), "Sans touche");
        let mut seen = Vec::new();
        for m in Modifier::ALL {
            assert!(crate::design_options::CORNER_MODIFIERS.contains(&m.key()));
            let l = modifier_label(Some(m));
            assert!(l.starts_with("Avec ") && !seen.contains(&l));
            seen.push(l);
        }
        assert_eq!(
            crate::design_options::CORNER_MODIFIERS.len(),
            Modifier::ALL.len() + 1
        );
    }
}
