//! Carte des workspaces, au centre de l'écran quand il en change : tous les
//! siens à leur place dans son univers, leurs fenêtres, et un cadre qui va de
//! celui qu'on quitte à celui où l'on arrive. Elle s'efface d'elle-même, et
//! laisse passer la souris et le clavier.

use std::time::{Duration, Instant};

use iced::widget::{canvas, container};
use iced::window::Id;
use iced::{Border, Color, Element, Font, Point, Rectangle, Shadow, Size, Task, Vector, mouse};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::{App, Fade, Msg, color};
use crate::config::Transition;
use crate::hypr::Monitor;
use crate::ui::tokens::{self, Shown as _};
use crate::univers::Shape;

pub const NAMESPACE: &str = "hyprdesk-space-map";

/// Ouvrir la surface prend quelques trames : le cadre ne part qu'ensuite,
/// sinon on manquerait le début du trajet.
const OPENING: Duration = Duration::from_millis(120);
const APPEAR: u64 = 120;
const SLIDE: u64 = 340;
/// Une fois le cadre arrivé.
const HOLD: Duration = Duration::from_millis(700);
const LEAVE: u64 = 180;

/// Le plus grand côté d'une case ; moins si l'univers en a beaucoup.
const CELL: f32 = 120.0;
const GAP: f32 = 10.0;
/// Le cadre déborde de sa case.
const OUTSET: f32 = 2.0;
/// Autour des cases, la place du cadre et de son trait.
const EDGE: f32 = 5.0;
const PADDING: f32 = 15.0;
/// Marge transparente pour l'ombre.
const SHADOW: f32 = 30.0;

/// Un workspace sur la carte.
#[derive(Debug, Clone, PartialEq)]
struct Cell {
    name: String,
    label: String,
}

/// Les workspaces d'un écran, à leur place.
#[derive(Debug, Clone, PartialEq)]
struct Plan {
    shape: Shape,
    columns: u32,
    cells: Vec<Cell>,
    /// L'écran : les cases en ont les proportions.
    screen: Size,
}

impl Plan {
    fn rows(&self) -> u32 {
        (self.cells.len() as u32).div_ceil(self.columns)
    }

    /// Colonne et ligne d'un rang, à partir de 0.
    fn place(&self, rank: usize) -> Point {
        let rank = rank as u32;
        Point::new((rank % self.columns) as f32, (rank / self.columns) as f32)
    }

    /// Où mène le trajet depuis `here` : sur le globe, par le plus court, et
    /// donc parfois au-delà du bord.
    fn toward(&self, here: Point, rank: usize) -> Point {
        let to = self.place(rank);
        if self.shape != Shape::Globe {
            return to;
        }
        let short = |to: f32, here: f32, turn: f32| {
            let d = (to - here).rem_euclid(turn);
            here + if d * 2.0 > turn { d - turn } else { d }
        };
        Point::new(
            short(to.x, here.x, self.columns as f32),
            short(to.y, here.y, self.rows() as f32),
        )
    }

    /// Ramené dans la carte : passé un bord du globe, on est à l'autre.
    fn inside(&self, p: Point) -> Point {
        if self.shape != Shape::Globe {
            return p;
        }
        Point::new(
            p.x.rem_euclid(self.columns as f32),
            p.y.rem_euclid(self.rows() as f32),
        )
    }

    fn cell(&self) -> Size {
        let (columns, rows) = (self.columns as f32, self.rows() as f32);
        let (w, h) = (self.screen.width.max(1.0), self.screen.height.max(1.0));
        let room_w = (w * 0.6).min(880.0) - GAP * (columns - 1.0);
        let room_h = (h * 0.45).min(420.0) - GAP * (rows - 1.0);
        let scale = (CELL / w.max(h))
            .min(room_w / (columns * w))
            .min(room_h / (rows * h))
            .max(0.001);
        Size::new(w * scale, h * scale)
    }

    /// Les cases et la place du cadre autour.
    fn map(&self) -> Size {
        let (cell, columns, rows) = (self.cell(), self.columns as f32, self.rows() as f32);
        Size::new(
            columns * (cell.width + GAP) - GAP + 2.0 * EDGE,
            rows * (cell.height + GAP) - GAP + 2.0 * EDGE,
        )
    }

    fn surface(&self) -> (u32, u32) {
        let map = self.map();
        let around = 2.0 * (PADDING + SHADOW);
        (
            (map.width + around).ceil() as u32,
            (map.height + around).ceil() as u32,
        )
    }
}

/// La carte affichée.
pub struct SpaceMap {
    pub win: Id,
    pub monitor: String,
    plan: Plan,
    /// Départ et arrivée du cadre, en cases.
    from: Point,
    to: Point,
    /// Le trajet, de 0 à 1.
    slide: Fade,
    visibility: Fade,
    /// Le dernier changement : l'échéance d'un plus ancien ne compte plus.
    turn: u64,
}

impl SpaceMap {
    fn at(&self, now: Instant) -> Point {
        let k = self.slide.value(now);
        Point::new(
            self.from.x + (self.to.x - self.from.x) * k,
            self.from.y + (self.to.y - self.from.y) * k,
        )
    }

    fn leaving(&self) -> bool {
        self.visibility.to == 0.0
    }

    /// Jusqu'à ce qu'une trame la ferme.
    pub(super) fn animating(&self, now: Instant) -> bool {
        !self.slide.done(now) || !self.visibility.done(now) || self.leaving()
    }

    pub(super) fn moved_since(&self, last: Option<Instant>) -> bool {
        self.slide.moved_since(last) || self.visibility.moved_since(last)
    }

    pub(super) fn is_turn(&self, turn: u64) -> bool {
        self.turn == turn
    }
}

/// Un écran et le workspace qu'il montrait, celui qu'il montre.
struct Move {
    monitor: String,
    from: String,
    to: String,
}

impl App {
    /// Un écran vient de changer de workspace : sa carte le montre. Un
    /// workspace spécial ouvert par-dessus n'en est pas un.
    pub(super) fn space_map_follow(&mut self, old: &[Monitor]) -> Task<Msg> {
        if self.locked || self.overview.is_some() {
            return Task::none();
        }
        let moved = self
            .monitors
            .iter()
            .filter(|m| !m.dpms_off)
            .filter_map(|m| {
                let from = old.iter().find(|o| o.name == m.name)?.mode_workspace();
                let to = m.mode_workspace();
                let changed = !from.is_empty() && !to.is_empty() && from != to;
                changed.then_some((m.focused, from, to, &m.name))
            })
            .max_by_key(|(focused, ..)| *focused)
            .map(|(_, from, to, monitor)| Move {
                monitor: monitor.clone(),
                from: from.to_string(),
                to: to.to_string(),
            });
        match moved {
            Some(m) => self.space_map_show(m),
            None => Task::none(),
        }
    }

    /// Les workspaces de cet écran, et le rang de celui qu'on quitte et de
    /// celui où l'on va.
    fn space_plan(&self, m: &Move) -> Option<(Plan, Option<usize>, usize)> {
        let monitor = self.monitors.iter().find(|o| o.name == m.monitor)?;
        let own = || self.workspaces.iter().filter(|w| w.monitor == m.monitor);
        let (shape, columns, cells) = match monitor.universe {
            Some(space) => {
                let cells: Vec<Cell> = (1..=space.count())
                    .map(|n| Cell {
                        name: own()
                            .find(|w| w.local == Some(n))
                            .map_or_else(String::new, |w| w.name.clone()),
                        label: n.to_string(),
                    })
                    .collect();
                (space.shape(), space.columns(), cells)
            }
            // Hyprland n'a pas d'univers : ceux qui existent, à la suite.
            None => {
                let mut cells: Vec<(i64, Cell)> = own()
                    .map(|w| {
                        let label = w.number().to_string();
                        let name = w.name.clone();
                        (w.id, Cell { name, label })
                    })
                    .collect();
                // Créé à l'instant : la liste ne l'a pas encore.
                if !cells.iter().any(|(_, c)| c.name == m.to) {
                    let id = m.to.parse().unwrap_or(i64::MAX);
                    let (name, label) = (m.to.clone(), m.to.clone());
                    cells.push((id, Cell { name, label }));
                }
                cells.sort_by_key(|(id, _)| *id);
                let cells: Vec<Cell> = cells.into_iter().map(|(_, c)| c).collect();
                (Shape::Row, cells.len() as u32, cells)
            }
        };
        let rank = |name: &str| cells.iter().position(|c| c.name == name);
        let (from, to) = (rank(&m.from), rank(&m.to)?);
        let plan = Plan {
            shape,
            columns: columns.max(1),
            screen: Size::new(monitor.width as f32, monitor.height as f32),
            cells,
        };
        (plan.cells.len() > 1 && from != Some(to)).then_some((plan, from, to))
    }

    fn space_map_show(&mut self, m: Move) -> Task<Msg> {
        let Some((plan, from, to)) = self.space_plan(&m) else {
            return Task::none();
        };
        let now = Instant::now();
        let still = self.cfg.general.transition == Transition::None;
        let millis = |ms| {
            if still {
                Duration::ZERO
            } else {
                tokens::duration(ms)
            }
        };
        // Mouvement réduit : le cadre est déjà arrivé.
        let slides = !still && !tokens::motion().reduced;
        let appear = |from| Fade {
            from,
            to: 1.0,
            start: now,
            dur: millis(APPEAR),
        };
        let slide = |start| Fade {
            from: 0.0,
            to: 1.0,
            start,
            dur: if slides {
                millis(SLIDE)
            } else {
                Duration::ZERO
            },
        };
        let turn = self.space_map.as_ref().map_or(0, |c| c.turn + 1);
        let mut tasks = Vec::new();
        let same = |c: &&mut SpaceMap| c.monitor == m.monitor && c.plan == plan;
        let arrives = if let Some(c) = self.space_map.as_mut().filter(same) {
            // Encore là : le cadre repart d'où il est.
            let here = plan.inside(c.at(now));
            c.from = here;
            c.to = plan.toward(here, to);
            c.slide = slide(now);
            c.visibility = appear(c.visibility.value(now));
            c.turn = turn;
            c.slide.dur
        } else {
            tasks.extend(self.space_map.take().map(|c| iced::window::close(c.win)));
            let here = plan.place(from.unwrap_or(to));
            let win = Id::unique();
            tasks.push(Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some(plan.surface()),
                    layer: Layer::Overlay,
                    // Sans bord où s'ancrer : au centre de l'écran.
                    anchor: LsAnchor::empty(),
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::OutputName(m.monitor.clone()),
                    events_transparent: true,
                    namespace: Some(NAMESPACE.into()),
                    ..Default::default()
                },
                id: win,
            }));
            let card = SpaceMap {
                win,
                monitor: m.monitor,
                from: here,
                to: plan.toward(here, to),
                plan,
                slide: slide(now + OPENING),
                visibility: appear(0.0),
                turn,
            };
            let arrives = OPENING + card.slide.dur;
            self.space_map = Some(card);
            arrives
        };
        tasks.push(Task::perform(
            async move { tokio::time::sleep(arrives + HOLD).await },
            move |()| Msg::SpaceMapEnd(turn),
        ));
        Task::batch(tasks)
    }

    /// Le temps de la carte est passé : elle s'efface.
    pub(super) fn space_map_end(&mut self, turn: u64) -> Task<Msg> {
        let dur = if self.cfg.general.transition == Transition::None {
            Duration::ZERO
        } else {
            tokens::duration(LEAVE)
        };
        let Some(c) = self.space_map.as_mut().filter(|c| c.turn == turn) else {
            return Task::none();
        };
        let now = Instant::now();
        c.visibility = Fade {
            from: c.visibility.value(now),
            to: 0.0,
            start: now,
            dur,
        };
        self.space_map_frame()
    }

    /// Effacée : sa surface se ferme.
    pub(super) fn space_map_frame(&mut self) -> Task<Msg> {
        let gone = |c: &mut SpaceMap| c.leaving() && c.visibility.done(Instant::now());
        match self.space_map.take_if(gone) {
            Some(c) => iced::window::close(c.win),
            None => Task::none(),
        }
    }

    /// Aperçu : la carte figée à `progress` du trajet.
    pub(super) fn space_map_pose(&mut self, monitor: &str, from: &str, to: &str, progress: f32) {
        let _ = self.space_map_show(Move {
            monitor: monitor.into(),
            from: from.into(),
            to: to.into(),
        });
        if let Some(c) = self.space_map.as_mut() {
            let fixed = |v| Fade {
                from: v,
                to: v,
                start: Instant::now(),
                dur: Duration::ZERO,
            };
            (c.slide, c.visibility) = (fixed(progress), fixed(1.0));
        }
    }

    /// Fenêtres de ce workspace, en fractions de l'écran.
    fn space_map_windows(&self, monitor: &Monitor, name: &str) -> Vec<Rectangle> {
        let (w, h) = (monitor.width.max(1) as f32, monitor.height.max(1) as f32);
        self.window_geos
            .iter()
            .filter(|g| !name.is_empty() && g.workspace == name)
            .filter_map(|g| {
                let (x, y, gw, gh) = g.rect;
                let (x, y) = ((x as f32 - monitor.x) / w, (y as f32 - monitor.y) / h);
                let window =
                    Rectangle::new(Point::new(x, y), Size::new(gw as f32 / w, gh as f32 / h));
                // Une bande qui défile dépasse de l'écran.
                window.intersection(&Rectangle::with_size(Size::UNIT))
            })
            .collect()
    }

    pub(super) fn view_space_map(&self) -> Element<'_, Msg> {
        let shown = self.space_map.as_ref().and_then(|c| {
            let m = self.monitors.iter().find(|m| m.name == c.monitor)?;
            Some((c, m))
        });
        let Some((c, monitor)) = shown else {
            return iced::widget::Space::new().into();
        };
        let now = Instant::now();
        let k = c.visibility.value(now);
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, k);
        let opacity = th.shown(crate::config::Place::Menus).opacity;
        let bg = color(th.bg, opacity * k);
        let map = c.plan.map();
        let drawing = Drawing {
            at: c.plan.inside(c.at(now)),
            left: c.plan.inside(c.from),
            progress: c.slide.value(now),
            windows: c
                .plan
                .cells
                .iter()
                .map(|cell| self.space_map_windows(monitor, &cell.name))
                .collect(),
            plan: c.plan.clone(),
            fg,
            accent: color(th.accent, k),
            font: self.ui_font(iced::font::Weight::Semibold),
            size: tokens::ts(13.0),
        };
        let card = container(canvas(drawing).width(map.width).height(map.height))
            .padding(PADDING)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(super::design::RADIUS)
                    .width(1)
                    .color(fg.scale_alpha(0.12)),
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.45 * k),
                    offset: Vector::new(0.0, 8.0),
                    blur_radius: 22.0,
                },
                ..Default::default()
            });
        container(card).padding(SHADOW).into()
    }
}

/// Le dessin de la carte.
struct Drawing {
    plan: Plan,
    /// Par case, ses fenêtres en fractions de l'écran.
    windows: Vec<Vec<Rectangle>>,
    at: Point,
    left: Point,
    progress: f32,
    fg: Color,
    accent: Color,
    font: Font,
    size: f32,
}

impl Drawing {
    /// La case à cette place, même entre deux.
    fn cell(&self, at: Point) -> Rectangle {
        let size = self.plan.cell();
        Rectangle::new(
            Point::new(
                EDGE + at.x * (size.width + GAP),
                EDGE + at.y * (size.height + GAP),
            ),
            size,
        )
    }

    /// Le cadre, et sur le globe ce qui en dépasse de l'autre côté.
    fn marker(&self, frame: &mut canvas::Frame, at: Point, fill: f32, line: f32) {
        let turn = Vector::new(self.plan.columns as f32, self.plan.rows() as f32);
        let back: &[f32] = if self.plan.shape == Shape::Globe {
            &[0.0, 1.0]
        } else {
            &[0.0]
        };
        for (bx, by) in back.iter().flat_map(|x| back.iter().map(move |y| (x, y))) {
            let cell = self.cell(Point::new(at.x - bx * turn.x, at.y - by * turn.y));
            let path = rounded(cell.expand(OUTSET), 7.0);
            frame.fill(&path, self.accent.scale_alpha(fill));
            frame.stroke(
                &path,
                canvas::Stroke::default()
                    .with_width(2.0)
                    .with_color(self.accent.scale_alpha(line)),
            );
        }
    }
}

fn rounded(r: Rectangle, radius: f32) -> canvas::Path {
    let radius = radius.min(r.width / 2.0).min(r.height / 2.0);
    canvas::Path::rounded_rectangle(r.position(), r.size(), radius.into())
}

impl canvas::Program<Msg> for Drawing {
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
        // Le plan infini n'a pas de cases : ses numéros sont des lieux.
        let boxes = if self.plan.shape.arranged() {
            self.windows.as_slice()
        } else {
            &[]
        };
        for (rank, windows) in boxes.iter().enumerate() {
            let cell = self.cell(self.plan.place(rank));
            frame.fill(&rounded(cell, 5.0), self.fg.scale_alpha(0.08));
            for w in windows {
                let window = Rectangle::new(
                    Point::new(cell.x + w.x * cell.width, cell.y + w.y * cell.height),
                    Size::new(w.width * cell.width, w.height * cell.height),
                )
                .shrink(0.5);
                if window.width > 0.0 && window.height > 0.0 {
                    frame.fill(&rounded(window, 3.0), self.fg.scale_alpha(0.2));
                }
            }
        }
        // Celui qu'on quitte s'éteint pendant que le cadre s'en va.
        if self.progress < 1.0 {
            self.marker(&mut frame, self.left, 0.0, 0.35 * (1.0 - self.progress));
        }
        self.marker(&mut frame, self.at, 0.22, 1.0);
        for (rank, cell) in self.plan.cells.iter().enumerate() {
            let place = self.plan.place(rank);
            let here = (place.x - self.at.x).abs() < 0.5 && (place.y - self.at.y).abs() < 0.5;
            frame.fill_text(canvas::Text {
                content: cell.label.clone(),
                position: self.cell(place).center(),
                color: self.fg.scale_alpha(if here { 1.0 } else { 0.6 }),
                size: self.size.into(),
                font: self.font,
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hypr;
    use crate::univers::Space;

    fn app(shape: Shape, count: u32) -> App {
        let path = std::path::PathBuf::from("/tmp/hyprdesk-space-map-tests/config.lua");
        let mut app = App::boot_with(path, true).0;
        let list: Vec<_> = (1..=count)
            .map(|n| serde_json::json!({"id": 100 + n, "name": (100 + n).to_string(), "monitor": "A", "localId": n}))
            .collect();
        app.workspaces = hypr::parse_workspaces(&serde_json::json!(list));
        app.monitors = vec![screen("101", Some((shape, count)))];
        app
    }

    fn screen(workspace: &str, space: Option<(Shape, u32)>) -> Monitor {
        Monitor {
            dpms_off: false,
            name: "A".into(),
            width: 1920,
            height: 1080,
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            workspace: workspace.into(),
            base: workspace.into(),
            focused: true,
            reserved: (0.0, 0.0, 0.0, 0.0),
            universe: space.map(|(shape, count)| Space {
                shape: Some(shape),
                count: Some(count),
            }),
        }
    }

    fn go(app: &mut App, to: &str) {
        let mut next = app.monitors.clone();
        next[0].workspace = to.into();
        if !to.starts_with("special:") {
            next[0].base = to.into();
        }
        let _ = app.update_inner(Msg::Hypr(hypr::Update::Monitors(next)));
    }

    /// Changer de workspace montre la carte, du départ à l'arrivée ; un
    /// second changement la garde, et le cadre repart d'où il est. Elle
    /// s'efface à l'échéance du dernier, pas du premier.
    #[test]
    fn la_carte_suit_le_changement() {
        let mut app = app(Shape::Grid, 4);
        assert!(app.space_map.is_none());
        go(&mut app, "104");
        let c = app.space_map.as_ref().expect("la carte");
        assert_eq!((c.from, c.to), (Point::new(0.0, 0.0), Point::new(1.0, 1.0)));
        let (win, first) = (c.win, c.turn);
        assert!(app.animating());
        // Ses trames ne redessinent qu'elle.
        let _ = app.damage_of(&Msg::Frame);
        let crate::ui::Damage::Only(ids) = app.damage_of(&Msg::Frame) else {
            panic!("tout l'écran est redessiné");
        };
        assert_eq!(ids, [win]);

        go(&mut app, "102");
        let c = app.space_map.as_ref().expect("la même");
        assert_eq!((c.win, c.to), (win, Point::new(1.0, 0.0)));
        let second = c.turn;
        let _ = app.update_inner(Msg::SpaceMapEnd(first));
        assert!(!app.space_map.as_ref().unwrap().leaving());
        let _ = app.update_inner(Msg::SpaceMapEnd(second));
        assert!(app.space_map.as_ref().is_none_or(SpaceMap::leaving));
        if let Some(c) = app.space_map.as_mut() {
            c.visibility.dur = Duration::ZERO;
        }
        let _ = app.update_inner(Msg::Frame);
        assert!(app.space_map.is_none());
    }

    /// Rien pour un écran qui reste où il est, un workspace spécial ouvert
    /// par-dessus, une session verrouillée ou un écran d'un seul workspace.
    #[test]
    fn la_carte_ne_vient_pas_pour_rien() {
        let mut app = app(Shape::Row, 4);
        go(&mut app, "101");
        go(&mut app, "special:magic");
        assert!(app.space_map.is_none());
        app.locked = true;
        go(&mut app, "102");
        assert!(app.space_map.is_none());

        let mut seul = self::app(Shape::Row, 1);
        go(&mut seul, "102");
        assert!(seul.space_map.is_none());
    }

    /// Sur le globe, le cadre prend le plus court, quitte à passer le bord.
    #[test]
    fn le_globe_se_fait_par_le_plus_court() {
        let plan = |shape| Plan {
            shape,
            columns: 6,
            cells: vec![
                Cell {
                    name: String::new(),
                    label: String::new()
                };
                6
            ],
            screen: Size::new(1920.0, 1080.0),
        };
        let (globe, row) = (plan(Shape::Globe), plan(Shape::Row));
        let last = Point::new(5.0, 0.0);
        assert_eq!(globe.toward(last, 0), Point::new(6.0, 0.0));
        assert_eq!(globe.inside(Point::new(6.0, 0.0)), Point::ORIGIN);
        assert_eq!(globe.toward(Point::ORIGIN, 5), Point::new(-1.0, 0.0));
        assert_eq!(row.toward(last, 0), Point::ORIGIN);
    }

    /// Sans univers (Hyprland) : les workspaces de l'écran à la suite, celui
    /// qui vient de naître compris.
    #[test]
    fn sans_univers_ceux_qui_existent() {
        let mut app = app(Shape::Row, 1);
        app.workspaces = hypr::parse_workspaces(&serde_json::json!([
            {"id": 1, "name": "1", "monitor": "A"},
            {"id": 5, "name": "5", "monitor": "A"},
            {"id": 2, "name": "2", "monitor": "B"},
        ]));
        app.monitors = vec![screen("1", None)];
        go(&mut app, "3");
        let c = app.space_map.as_ref().expect("la carte");
        let labels: Vec<&str> = c.plan.cells.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["1", "3", "5"]);
        assert_eq!(c.to, Point::new(1.0, 0.0));
    }

    /// Dix workspaces sur un petit écran : la carte y tient.
    #[test]
    fn la_carte_tient_dans_l_ecran() {
        for (w, h) in [(1280.0, 720.0), (2560.0, 720.0), (1440.0, 2560.0)] {
            for columns in [10, 4, 1] {
                let cell = Cell {
                    name: String::new(),
                    label: String::new(),
                };
                let plan = Plan {
                    shape: Shape::Grid,
                    columns,
                    cells: vec![cell; 10],
                    screen: Size::new(w, h),
                };
                let (sw, sh) = plan.surface();
                assert!((sw as f32) < w && (sh as f32) < h, "{w}x{h} {columns}");
            }
        }
    }
}
