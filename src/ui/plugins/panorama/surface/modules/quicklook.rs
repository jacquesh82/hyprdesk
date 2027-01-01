//! Tuile Coup d'œil (MLG-735) : l'aperçu des fichiers choisis dans HyprFiles
//! ou sur le bureau (`crate::panorama::modules::quicklook`). Un fichier est
//! montré en grand, plusieurs en mosaïque ; une vignette touchée passe en
//! grand. Les rendus sont ceux du Coup d'œil (même cache), lus hors du fil
//! de l'interface et seulement quand la tuile est à l'écran.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

use iced::widget::{Space, button, column, container, image, row, scrollable, svg, text};
use iced::{Alignment, Border, Color, ContentFit, Element, Length, Size, Task};

use super::super::{App, Msg, PMsg, fx, wrap};
use crate::panorama::modules::quicklook::{self as look, ID, Source};
use crate::ui::quicklook::{self as ql, Body, Content};

/// La sélection se pose : une flèche tenue dans HyprFiles ne lance pas un
/// rendu par fichier traversé.
const SETTLE: Duration = Duration::from_millis(150);
/// Vignettes lues en même temps.
const LANES: usize = 3;
/// Lignes d'un texte, en vignette et en grand.
const LINES_TILE: usize = 24;
const LINES_BIG: usize = 200;

/// Lecture en cours : une autre sélection, ou la tuile qui s'en va, rend les
/// précédentes caduques (leurs conversions sont tuées).
static READING: AtomicU64 = AtomicU64::new(0);

/// Aperçus de la sélection.
#[derive(Debug, Default)]
pub struct Look {
    pub selection: look::Selection,
    /// Lecture à laquelle appartiennent les aperçus ; `None` : à lire.
    reading: Option<u64>,
    /// Aperçu de chaque fichier, une fois lu (réduit s'ils sont plusieurs).
    tiles: Vec<Option<Box<Content>>>,
    /// Prochain fichier à lire.
    next: usize,
    /// Fichier montré en grand depuis la mosaïque, et son aperçu entier.
    focus: Option<usize>,
    big: Option<Box<Content>>,
    /// Icônes choisies sur le bureau, déjà dites.
    desk_seen: Option<(Option<iced::window::Id>, std::collections::HashSet<usize>)>,
}

impl Look {
    /// Rien de lu : les images sont rendues, une conversion est abandonnée.
    fn forget(&mut self) {
        if self.reading.take().is_some() {
            READING.fetch_add(1, SeqCst);
        }
        self.tiles.clear();
        self.next = 0;
        self.focus = None;
        self.big = None;
    }

    /// Scène de démonstration (`hyprdesk preview`) : ces fichiers, lus tout
    /// de suite.
    pub(in crate::ui) fn sample(paths: Vec<PathBuf>, theme: Option<&str>) -> Look {
        let side = (paths.len() > 1).then_some(look::TILE_PX);
        let tiles = paths
            .iter()
            .map(|p| Some(Box::new(ql::load_réduit(p, theme, true, &|| true, side))))
            .collect();
        let mut selection = look::Selection::default();
        selection.take(Source::Files, paths.len(), paths);
        Look {
            selection,
            reading: Some(READING.fetch_add(1, SeqCst) + 1),
            tiles,
            ..Default::default()
        }
    }

    /// Fichier montré en grand.
    fn shown(&self) -> Option<usize> {
        if self.selection.total == 1 {
            Some(0)
        } else {
            self.focus
        }
    }
}

/// Lit l'aperçu du fichier `i` ; `side` : images réduites à ce côté.
fn read(
    path: PathBuf,
    i: usize,
    reading: u64,
    side: Option<u32>,
    theme: Option<String>,
    wait: Duration,
) -> Task<Msg> {
    let current = move || READING.load(SeqCst) == reading;
    Task::perform(
        async move {
            tokio::time::sleep(wait).await;
            if !current() {
                return None;
            }
            tokio::task::spawn_blocking(move || {
                ql::load_réduit(&path, theme.as_deref(), true, &current, side)
            })
            .await
            .ok()
        },
        move |c| c.map(|c| wrap(PMsg::LookRead(reading, i, side.is_none(), Box::new(c)))),
    )
    .and_then(Task::done)
}

impl App {
    /// La tuile est-elle à l'écran ? Zone d'une composition, bande des
    /// modules ou zone d'accueil.
    fn panorama_look_shown(&self) -> bool {
        self.panorama_surfs().iter().any(|s| {
            !self.panorama.hidden.contains(&s.key)
                && self
                    .panorama_geo(s)
                    .panes
                    .iter()
                    .any(|p| p.widget == ID || self.panorama_pane_module(p, ID))
        })
    }

    /// `files-selection …` reçue de HyprFiles.
    pub(in crate::ui) fn panorama_look_files(&mut self, rest: &str) -> Task<Msg> {
        match hyprdesk_files::bridge::parse_selection(rest) {
            Some((total, paths)) => self.panorama_look_take(Source::Files, total, paths),
            None => Task::none(),
        }
    }

    /// Les fichiers choisis sur le bureau, s'ils ont changé.
    pub(in crate::ui) fn panorama_look_desk(&mut self) -> Task<Msg> {
        let win = self.desk.selected.map(|(w, _)| w);
        match &self.panorama.look.desk_seen {
            Some((w, picked)) if *w == win && *picked == self.desk.picked => return Task::none(),
            None if win.is_none() && self.desk.picked.is_empty() => return Task::none(),
            _ => {}
        }
        self.panorama.look.desk_seen = Some((win, self.desk.picked.clone()));
        let paths: Vec<PathBuf> = win
            .map(|w| self.picked_icons(w))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| match &self.cfg.icons.get(i)?.kind {
                crate::config::IconKind::Path(p) => Some(p.clone()),
                _ => None,
            })
            .collect();
        self.panorama_look_take(Source::Desk, paths.len(), paths)
    }

    fn panorama_look_take(
        &mut self,
        source: Source,
        total: usize,
        paths: Vec<PathBuf>,
    ) -> Task<Msg> {
        if !self.panorama.look.selection.take(source, total, paths) {
            return Task::none();
        }
        self.panorama.look.forget();
        // Choisir un fichier à voir réveille un Panorama en veille.
        if self
            .panorama
            .split
            .as_ref()
            .is_some_and(|sp| sp.modules.iter().any(|m| m == ID))
        {
            self.panorama.last_press = Some(Instant::now());
        }
        self.panorama_look_tick()
    }

    /// À chaque battement, et dès que la sélection change : lit les aperçus
    /// quand la tuile est là, les rend quand elle s'en va.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_look_tick(&mut self) -> Task<Msg> {
        if self.panorama.look.selection.paths.is_empty() {
            return Task::none();
        }
        if !self.panorama_look_shown() {
            self.panorama.look.forget();
            return Task::none();
        }
        if self.panorama.look.reading.is_some() {
            return Task::none();
        }
        let reading = READING.fetch_add(1, SeqCst) + 1;
        let look = &mut self.panorama.look;
        look.reading = Some(reading);
        look.tiles = vec![None; look.selection.paths.len()];
        look.next = 0;
        Task::batch(
            (0..LANES)
                .map(|_| self.panorama_look_next(SETTLE))
                .collect::<Vec<_>>(),
        )
    }

    /// Lit le fichier suivant de la sélection, s'il en reste.
    fn panorama_look_next(&mut self, wait: Duration) -> Task<Msg> {
        let theme = self.cfg.general.icon_theme.clone();
        let look = &mut self.panorama.look;
        let i = look.next;
        let (Some(reading), Some(path)) = (look.reading, look.selection.paths.get(i)) else {
            return Task::none();
        };
        look.next += 1;
        let side = (look.selection.total > 1).then_some(look::TILE_PX);
        read(path.clone(), i, reading, side, theme, wait)
    }

    pub(in crate::ui::plugins::panorama::surface) fn panorama_look_update(
        &mut self,
        m: PMsg,
    ) -> Task<Msg> {
        match m {
            PMsg::LookRead(reading, i, whole, content) => {
                let look = &mut self.panorama.look;
                if look.reading != Some(reading) {
                    return Task::none();
                }
                // L'aperçu entier d'une vignette passée en grand.
                if whole && look.selection.total > 1 {
                    if look.focus == Some(i) {
                        look.big = Some(content);
                    }
                    return Task::none();
                }
                if let Some(t) = look.tiles.get_mut(i) {
                    *t = Some(content);
                }
                self.panorama_look_next(Duration::ZERO)
            }
            PMsg::LookFocus(i) => {
                self.panorama.last_press = Some(Instant::now());
                let theme = self.cfg.general.icon_theme.clone();
                let look = &mut self.panorama.look;
                look.focus = i;
                look.big = None;
                match (look.reading, i.and_then(|i| look.selection.paths.get(i))) {
                    (Some(reading), Some(path)) => read(
                        path.clone(),
                        i.unwrap_or_default(),
                        reading,
                        None,
                        theme,
                        Duration::ZERO,
                    ),
                    _ => Task::none(),
                }
            }
            PMsg::LookOpen => {
                self.panorama.last_press = Some(Instant::now());
                let look = &self.panorama.look;
                let index = look.shown().unwrap_or(0);
                let paths = look.selection.paths.clone();
                self.quicklook_open(paths, index, crate::portal_fenetre::Ancre::Écran)
            }
            _ => Task::none(),
        }
    }

    /// La tuile : une invitation sans sélection, un fichier en grand, ou la
    /// mosaïque.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_quicklook(
        &self,
        size: Size,
    ) -> Element<'_, Msg> {
        let (_, fg, _) = self.panorama_palette();
        let dim = Color { a: 0.65, ..fg };
        let d = &self.cfg.general.panorama.design;
        let ts = |v: f32| crate::ui::tokens::ts(v) * d.text_scale;
        let font = self.panorama_font();
        let semibold = iced::Font {
            weight: iced::font::Weight::Semibold,
            ..font
        };
        let look = &self.panorama.look;
        let pad = if size.height < 220.0 || size.width < 260.0 {
            8.0
        } else {
            14.0
        };
        let sel = &look.selection;
        if sel.paths.is_empty() {
            let side = (size.width.min(size.height) * 0.26).clamp(32.0, 80.0);
            let glyph: Element<'_, Msg> = match crate::ui::icons::get("hyprdesk-quicklook") {
                Some(h) => svg(h)
                    .width(side)
                    .height(side)
                    .style(move |_, _| svg::Style { color: Some(dim) })
                    .into(),
                None => Space::new().into(),
            };
            return container(
                column![
                    glyph,
                    text(crate::i18n::tr("Aucun fichier choisi"))
                        .size(ts(17.0))
                        .font(semibold)
                        .color(fg),
                    text(crate::i18n::tr(
                        "Choisissez des fichiers dans KFiles ou sur le bureau."
                    ))
                    .size(ts(12.0))
                    .font(font)
                    .color(dim)
                    .align_x(Alignment::Center),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .padding(pad)
            .center(Length::Fill)
            .into();
        }
        let action = |label: &'static str, m: PMsg| -> Element<'_, Msg> {
            self.panorama_feedback(
                button(
                    text(crate::i18n::tr(label))
                        .size(ts(13.0))
                        .font(font)
                        .color(fg)
                        .wrapping(text::Wrapping::None),
                )
                .padding([8, 14])
                .on_press(wrap(m))
                .style(move |_, st| button::Style {
                    background: Some(
                        fx::alpha(
                            fg,
                            if matches!(st, button::Status::Pressed) {
                                0.25
                            } else {
                                0.1
                            },
                        )
                        .into(),
                    ),
                    border: Border::default().rounded(12),
                    text_color: fg,
                    ..Default::default()
                }),
            )
        };
        let name_of = |i: usize| -> String {
            sel.paths
                .get(i)
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        if let Some(i) = look.shown() {
            // En grand : l'aperçu entier, la vignette en l'attendant.
            let c = look
                .big
                .as_deref()
                .or_else(|| look.tiles.get(i).and_then(|t| t.as_deref()));
            let body = match c {
                Some(c) => self.panorama_look_body(c, false),
                None => self.panorama_look_wait(),
            };
            let mut facts = column![
                text(name_of(i))
                    .size(ts(13.0))
                    .font(semibold)
                    .color(fg)
                    .wrapping(text::Wrapping::None)
            ]
            .spacing(2)
            .width(Length::Fill);
            if let Some(c) = c {
                let line = match &c.body {
                    Body::Dir(st) => ql::dir_line(st),
                    _ => ql::facts_line(c),
                };
                facts = facts.push(
                    text(c.note.clone().unwrap_or(line))
                        .size(ts(11.0))
                        .font(font)
                        .color(dim)
                        .wrapping(text::Wrapping::None),
                );
            }
            let mut foot = row![container(facts).width(Length::Fill).clip(true)]
                .spacing(8)
                .align_y(Alignment::Center);
            if sel.total > 1 {
                foot = foot.push(action("Mosaïque", PMsg::LookFocus(None)));
            }
            foot = foot.push(action("Coup d'œil", PMsg::LookOpen));
            return container(column![container(body).height(Length::Fill), foot].spacing(8))
                .padding(pad)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }
        // La mosaïque, sous le nombre de fichiers.
        let gap = 8.0;
        let head_h = ts(13.0) * 1.4;
        let (cols, w, h) = look::grid(
            sel.paths.len(),
            (size.width - 2.0 * pad).max(1.0),
            (size.height - 2.0 * pad - head_h - gap).max(1.0),
            gap,
        );
        let label_h = ts(11.0) * 1.5;
        let mut grid = column![].spacing(gap);
        for (r, chunk) in sel.paths.chunks(cols).enumerate() {
            let mut line = row![].spacing(gap);
            for k in 0..chunk.len() {
                let i = r * cols + k;
                let body = match look.tiles.get(i).and_then(|t| t.as_deref()) {
                    Some(c) => self.panorama_look_body(c, true),
                    None => self.panorama_look_wait(),
                };
                line = line.push(
                    self.panorama_feedback(
                        button(column![
                            container(body).height(Length::Fill).clip(true),
                            container(
                                text(name_of(i))
                                    .size(ts(11.0))
                                    .font(font)
                                    .color(fg)
                                    .wrapping(text::Wrapping::None),
                            )
                            .height(label_h)
                            .width(Length::Fill)
                            .clip(true),
                        ])
                        .width(w)
                        .height(h)
                        .padding(5)
                        .on_press(wrap(PMsg::LookFocus(Some(i))))
                        .style(move |_, st| button::Style {
                            background: Some(
                                fx::alpha(
                                    fg,
                                    match st {
                                        button::Status::Pressed => 0.18,
                                        button::Status::Hovered => 0.1,
                                        _ => 0.05,
                                    },
                                )
                                .into(),
                            ),
                            border: Border::default().rounded(10),
                            text_color: fg,
                            ..Default::default()
                        }),
                    ),
                );
            }
            grid = grid.push(line);
        }
        let more = sel.total.saturating_sub(sel.paths.len());
        let head = if more > 0 {
            crate::tr!(
                "{n} éléments choisis, les {k} premiers montrés",
                n = sel.total,
                k = sel.paths.len()
            )
        } else {
            crate::tr!("{n} éléments choisis", n = sel.total)
        };
        container(
            column![
                text(head)
                    .size(ts(13.0))
                    .font(semibold)
                    .color(dim)
                    .height(head_h)
                    .wrapping(text::Wrapping::None),
                scrollable(grid)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    )),
            ]
            .spacing(gap),
        )
        .padding(pad)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// Un aperçu pas encore lu.
    fn panorama_look_wait(&self) -> Element<'_, Msg> {
        let (_, fg, _) = self.panorama_palette();
        container(
            text("…")
                .size(crate::ui::tokens::ts(22.0))
                .color(fx::alpha(fg, 0.4)),
        )
        .center(Length::Fill)
        .into()
    }

    /// Ce qu'un aperçu montre ; `tile` : en vignette, sans défilement.
    fn panorama_look_body<'a>(&'a self, c: &'a Content, tile: bool) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let picture = |h: &image::Handle| -> Element<'a, Msg> {
            container(
                image(h.clone())
                    .content_fit(if tile {
                        ContentFit::Contain
                    } else {
                        ContentFit::ScaleDown
                    })
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .border_radius(6),
            )
            .center(Length::Fill)
            .into()
        };
        // Pages à la largeur de la zone, qui défilent.
        let pages = |list: &[image::Handle]| -> Element<'a, Msg> {
            scrollable(
                column(list.iter().map(|h| {
                    image(h.clone())
                        .content_fit(ContentFit::Contain)
                        .width(Length::Fill)
                        .border_radius(6)
                        .into()
                }))
                .spacing(10),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        };
        let icon = || -> Element<'a, Msg> {
            container(ql::file_icon(
                self,
                c,
                if tile { 56.0 } else { 112.0 },
                fg,
                1.0,
            ))
            .center(Length::Fill)
            .into()
        };
        if let Some(p) = &c.page {
            return if tile {
                picture(&p.image)
            } else {
                pages(std::slice::from_ref(&p.image))
            };
        }
        match &c.body {
            Body::Image(h) | Body::Audio(Some(h)) | Body::Modèle(_, h) => picture(h),
            Body::Frames(f) if !f.is_empty() => picture(&f[0].0),
            Body::Pages(p) if !p.is_empty() => {
                if tile {
                    picture(&p[0])
                } else {
                    pages(p)
                }
            }
            Body::Vector(h) => container(
                svg(h.clone())
                    .content_fit(ContentFit::Contain)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .center(Length::Fill)
            .into(),
            Body::Text { lines, .. } => {
                let size = crate::ui::tokens::ts(if tile { 8.0 } else { 12.0 });
                let col = column(
                    lines
                        .iter()
                        .take(if tile { LINES_TILE } else { LINES_BIG })
                        .map(|l| {
                            let s: String = l.iter().map(|(_, s)| s.as_str()).collect();
                            text(s)
                                .font(iced::Font::MONOSPACE)
                                .size(size)
                                .color(fg)
                                .wrapping(text::Wrapping::None)
                                .into()
                        }),
                )
                .spacing(1);
                if tile {
                    container(col)
                        .padding(4)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .clip(true)
                        .into()
                } else {
                    scrollable(container(col).padding([4, 6]))
                        .direction(scrollable::Direction::Both {
                            vertical: scrollable::Scrollbar::default(),
                            horizontal: scrollable::Scrollbar::default(),
                        })
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into()
                }
            }
            Body::Audio(None) if c.onde.is_some() && !tile => {
                let peaks = c.onde.clone().unwrap_or_default();
                container(ql::onde_vue(&peaks, 0.0, None, fg, accent, 1.0))
                    .center(Length::Fill)
                    .into()
            }
            _ => icon(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::plugins::panorama::surface::{Preview, side::SideBySide};

    fn app(modules: &[&str]) -> App {
        let mut app = App::boot_with("/tmp/hyprdesk-module-quicklook-test.lua".into(), true).0;
        {
            let c = &mut std::sync::Arc::make_mut(&mut app.cfg).general.panorama;
            c.layout = crate::panorama::config::Layout::Dashboard;
            c.sleep_minutes = 0;
            c.design.set("shortcut_profile", "video").unwrap();
        }
        app.panorama.preview = Some(Preview {
            win: iced::window::Id::unique(),
            virtual_size: (1600, 450),
            scale: 1.0,
        });
        let mut sp = SideBySide::default();
        sp.modules = modules.iter().map(|m| m.to_string()).collect();
        app.panorama.split = Some(sp);
        app
    }

    fn content(path: &str) -> Box<Content> {
        Box::new(ql::fiche(
            std::path::Path::new(path),
            None,
            "essai".to_string(),
        ))
    }

    #[test]
    fn la_selection_se_lit_quand_la_tuile_est_la() {
        let mut app = app(&["clock"]);
        let _ = app.panorama_look_files("2 file:///tmp/a.txt file:///tmp/b.txt");
        assert_eq!(app.panorama.look.selection.total, 2);
        assert!(app.panorama.look.reading.is_none(), "tuile absente");
        // Le module arrive après la sélection : le battement la lit.
        app.panorama.split.as_mut().unwrap().modules = vec![ID.into()];
        let _ = app.panorama_look_tick();
        let first = app.panorama.look.reading.expect("lecture partie");
        assert_eq!(app.panorama.look.tiles.len(), 2);
        let _ = app.panorama_update(PMsg::LookRead(first, 1, false, content("/tmp/b.txt")));
        assert!(app.panorama.look.tiles[1].is_some());
        // Vignette touchée : en grand, puis retour à la mosaïque.
        let _ = app.panorama_update(PMsg::LookFocus(Some(1)));
        assert_eq!(app.panorama.look.shown(), Some(1));
        let _ = app.panorama_update(PMsg::LookRead(first, 1, true, content("/tmp/b.txt")));
        assert!(app.panorama.look.big.is_some());
        let _ = app.panorama_update(PMsg::LookFocus(None));
        assert_eq!(app.panorama.look.shown(), None);
        // Autre sélection : les anciens aperçus ne reviennent pas.
        let _ = app.panorama_look_files("1 file:///tmp/c.txt");
        let _ = app.panorama_update(PMsg::LookRead(first, 0, false, content("/tmp/a.txt")));
        assert!(app.panorama.look.tiles[0].is_none());
        assert_eq!(app.panorama.look.shown(), Some(0), "un seul : en grand");
        // Tuile retirée : les images sont rendues.
        app.panorama.split.as_mut().unwrap().modules.clear();
        let _ = app.panorama_look_tick();
        assert!(app.panorama.look.tiles.is_empty());
        // Demande illisible : rien ne change.
        let _ = app.panorama_look_files("n'importe quoi");
        assert_eq!(app.panorama.look.selection.total, 1);
    }
}
