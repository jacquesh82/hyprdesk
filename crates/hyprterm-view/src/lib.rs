//! Widget iced d'un terminal.
//!
//! [`TerminalView`] dessine un [`Screen`] de `hyprterm-vt` (grille, styles,
//! curseur, historique quand la vue remonte) et transforme le clavier en
//! octets pour le programme (encodage de kitty). Il ne possède rien :
//! l'application garde l'écran et le pseudo-terminal, et reçoit des messages
//! (entrée, nouvelle taille, défilement).
//!
//! Le texte passe par le rendu de texte d'iced, par suites de cellules de
//! même style ; un caractère large est dessiné seul, à sa cellule.

mod images;
mod keys;
mod pointer;
pub mod search;

use hyprterm_vt::cell::{Cell, CellStyle};
use hyprterm_vt::colors::Dynamic;
use hyprterm_vt::line::cell_text;
use hyprterm_vt::screen::{CursorShape, MouseTracking, Screen};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Widget};
use iced::font::{Style as FontStyle, Weight};
use iced::{Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, keyboard, mouse};
use std::borrow::Cow;

/// Taille d'une cellule en pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Largeur de cellule, en pixels entiers.
    pub cell_width: f32,
    /// Hauteur de cellule, en pixels entiers.
    pub cell_height: f32,
    /// Taille de police de rendu : la taille demandée, ajustée pour que
    /// l'avance d'un caractère tombe sur un nombre entier de pixels.
    pub font_size: f32,
}

/// Nouvelle taille de la grille, à passer à l'écran et au pseudo-terminal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSize {
    pub columns: u16,
    pub lines: u16,
    pub metrics: Metrics,
}

/// Apparence.
#[derive(Debug, Clone, Copy)]
pub struct Appearance {
    pub font: Font,
    pub size: f32,
    /// Hauteur de ligne en multiple de la taille.
    pub line_height: f32,
    /// Marge autour de la grille, en pixels.
    pub padding: f32,
    /// Opacité du fond (fond translucide du thème).
    pub background_opacity: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            font: Font::MONOSPACE,
            // 12 pt à 96 ppp, comme le font_size 12 de kitty.
            size: 16.0,
            line_height: 1.25,
            padding: 6.0,
            background_opacity: 1.0,
        }
    }
}

type Callback<'a, T, Message> = Box<dyn Fn(T) -> Message + 'a>;

/// Raccourci de l'application : vu avant que la touche parte au programme.
/// Reçoit la touche sans modificateurs, sa position physique (chiffres et
/// crochets, quelle que soit la disposition) et les modificateurs.
type KeyHook<'a, Message> = Box<
    dyn Fn(&keyboard::Key, keyboard::key::Physical, keyboard::Modifiers) -> Option<Message> + 'a,
>;

/// Ce que le menu contextuel (clic droit) doit savoir.
#[derive(Debug, Clone, PartialEq)]
pub struct Context {
    /// Position du clic dans la fenêtre.
    pub position: Point,
    /// Cellule cliquée.
    pub cell: hyprterm_vt::selection::Point,
    /// Lien sous le clic (OSC 8 ou adresse reconnue).
    pub link: Option<String>,
    /// Chemins possibles sous le clic, du plus long recollé au plus court
    /// (MLG-598) ; l'application garde celui qui existe.
    pub paths: Vec<String>,
    /// Texte sélectionné.
    pub selection: Option<String>,
}

/// Le widget.
pub struct TerminalView<'a, Message> {
    screen: &'a Screen,
    appearance: Appearance,
    focused: bool,
    active: bool,
    /// Terminal montré : l'état du widget (taille annoncée, sélection) lui
    /// est propre.
    id: u64,
    on_key: Option<KeyHook<'a, Message>>,
    on_context: Option<Callback<'a, Context, Message>>,
    on_input: Option<Callback<'a, Vec<u8>, Message>>,
    on_resize: Option<Callback<'a, GridSize, Message>>,
    on_scroll: Option<Callback<'a, i32, Message>>,
    on_open: Option<Callback<'a, String, Message>>,
    on_word: Option<Callback<'a, String, Message>>,
    on_path: Option<Callback<'a, Vec<String>, Option<Message>>>,
    on_hint: Option<HintHook<'a, Message>>,
    on_select: Option<Callback<'a, Option<String>, Message>>,
    on_animate: Option<Box<dyn Fn() -> Message + 'a>>,
    /// Texte fantôme à montrer après le curseur.
    ghost: Option<&'a str>,
    /// Résultats de recherche, celui choisi, et sa couleur.
    matches: &'a [search::Match],
    current: Option<usize>,
    highlight: Color,
    /// Forme du curseur quand le programme n'en demande pas.
    cursor_shape: CursorShape,
}

/// Motif d'un plugin sous la cellule cliquée : le message, s'il y en a un.
type HintHook<'a, Message> = Box<dyn Fn(hyprterm_vt::selection::Point) -> Option<Message> + 'a>;

impl<'a, Message> TerminalView<'a, Message> {
    pub fn new(screen: &'a Screen) -> Self {
        TerminalView {
            screen,
            appearance: Appearance::default(),
            focused: true,
            active: true,
            id: 0,
            on_key: None,
            on_context: None,
            on_input: None,
            on_resize: None,
            on_scroll: None,
            on_open: None,
            on_word: None,
            on_path: None,
            on_hint: None,
            on_select: None,
            on_animate: None,
            ghost: None,
            matches: &[],
            current: None,
            highlight: Color::from_rgb8(0xff, 0xc1, 0x45),
            cursor_shape: CursorShape::Block,
        }
    }

    pub fn appearance(mut self, a: Appearance) -> Self {
        self.appearance = a;
        self
    }

    /// La fenêtre a le focus (curseur plein, sinon creux).
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Identité du terminal montré. Des onglets passent d'un terminal à
    /// l'autre à la même place de l'arbre : sans elle, le nouveau hériterait
    /// de la taille annoncée (et ne recevrait jamais la sienne) et de la
    /// sélection de l'ancien.
    pub fn id(mut self, id: u64) -> Self {
        self.id = id;
        self
    }

    /// Le panneau a le clavier (un seul par onglet) : les autres ignorent
    /// les touches et montrent un curseur creux.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Raccourcis de l'application, essayés avant d'encoder la touche.
    pub fn on_key(
        mut self,
        f: impl Fn(&keyboard::Key, keyboard::key::Physical, keyboard::Modifiers) -> Option<Message> + 'a,
    ) -> Self {
        self.on_key = Some(Box::new(f));
        self
    }

    /// Clic droit (quand le programme ne prend pas la souris) : menu.
    pub fn on_context(mut self, f: impl Fn(Context) -> Message + 'a) -> Self {
        self.on_context = Some(Box::new(f));
        self
    }

    /// Octets à écrire au programme (frappes, collage).
    pub fn on_input(mut self, f: impl Fn(Vec<u8>) -> Message + 'a) -> Self {
        self.on_input = Some(Box::new(f));
        self
    }

    /// La grille change de taille.
    pub fn on_resize(mut self, f: impl Fn(GridSize) -> Message + 'a) -> Self {
        self.on_resize = Some(Box::new(f));
        self
    }

    /// Ouverture d'un lien (Ctrl + clic).
    pub fn on_open(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_open = Some(Box::new(f));
        self
    }

    /// Ctrl + clic sur un chemin (MLG-598) : ses formes possibles, de la
    /// plus longue recollée à travers les fins de ligne au mot seul.
    /// `None` : aucune n'existe ; si le programme a pris la souris, le clic
    /// lui revient (MLG-738).
    pub fn on_path(mut self, f: impl Fn(Vec<String>) -> Option<Message> + 'a) -> Self {
        self.on_path = Some(Box::new(f));
        self
    }

    /// Ctrl + clic sur un mot qui n'est pas un lien : le mot, à insérer à
    /// l'invite (MLG-573).
    pub fn on_word(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_word = Some(Box::new(f));
        self
    }

    /// Texte fantôme : une suite proposée, dessinée en gris à partir du
    /// curseur, sans rien écrire dans le terminal (MLG-575).
    pub fn ghost(mut self, text: Option<&'a str>) -> Self {
        self.ghost = text.filter(|t| !t.is_empty());
        self
    }

    /// Ctrl + clic : un motif des plugins est-il sous la cellule ? Vu après
    /// les liens, avant les chemins et les mots.
    pub fn on_hint(
        mut self,
        f: impl Fn(hyprterm_vt::selection::Point) -> Option<Message> + 'a,
    ) -> Self {
        self.on_hint = Some(Box::new(f));
        self
    }

    /// La sélection à la souris est finie : son texte (`None` : défaite).
    pub fn on_select(mut self, f: impl Fn(Option<String>) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }

    /// Résultats de recherche à surligner, dans l'ordre de l'écran.
    pub fn matches(
        mut self,
        matches: &'a [search::Match],
        current: Option<usize>,
        color: Color,
    ) -> Self {
        self.matches = matches;
        self.current = current;
        self.highlight = color;
        self
    }

    /// Forme du curseur tant que le programme n'en choisit pas.
    pub fn cursor_shape(mut self, shape: CursorShape) -> Self {
        self.cursor_shape = shape;
        self
    }

    /// Une image animée visible doit passer à la suivante : l'application
    /// appelle `Screen::tick_animations`.
    pub fn on_animate(mut self, f: impl Fn() -> Message + 'a) -> Self {
        self.on_animate = Some(Box::new(f));
        self
    }

    /// Défilement de la vue dans l'historique (lignes, positif vers le haut).
    pub fn on_scroll(mut self, f: impl Fn(i32) -> Message + 'a) -> Self {
        self.on_scroll = Some(Box::new(f));
        self
    }
}

#[derive(Default)]
struct State {
    /// Terminal à qui cet état appartient (`TerminalView::id`).
    owner: u64,
    metrics: Option<((Font, u32, u32), Metrics)>,
    reported: Option<((u16, u16), Metrics)>,
    wheel: f32,
    /// Sélection en cours ou finie.
    selection: Option<hyprterm_vt::selection::Selection>,
    /// Bouton tenu (numérotation de `hyprterm_vt::mouse`), et s'il est
    /// rapporté au programme ou sert à sélectionner.
    pressed: Option<(u32, bool)>,
    /// Dernier clic : instant, cellule, nombre de clics (double, triple).
    last_click: Option<(std::time::Instant, (usize, i64), u8)>,
    /// Dernière cellule rapportée au programme (pas de doublon).
    last_cell: Option<(u32, u32)>,
    modifiers: keyboard::Modifiers,
    /// Textures des images montrées (remplies au dessin).
    textures: std::cell::RefCell<images::Textures>,
}

/// Mesure d'une cellule pour une police et une taille.
pub fn measure(font: Font, size: f32, line_height: f32) -> Metrics {
    // Comme kitty, la cellule tombe sur des pixels entiers : chaque glyphe
    // se pose sur la grille, sans flou ni espacement inégal. kitty recentre
    // chaque glyphe dans sa cellule arrondie ; ici le texte passe par suites,
    // donc la taille est ajustée pour que l'avance soit entière.
    let advance = |size: f32| {
        let sample = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
        let p = <iced::Renderer as text::Renderer>::Paragraph::with_text(text::Text {
            content: sample,
            bounds: Size::new(f32::INFINITY, f32::INFINITY),
            size: Pixels(size),
            line_height: text::LineHeight::Relative(1.0),
            font,
            align_x: text::Alignment::Left,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Basic,
            wrapping: text::Wrapping::None,
        });
        (p.min_width() / sample.len() as f32).max(0.1)
    };
    let w = advance(size);
    let cell_width = w.round().max(1.0);
    let font_size = size * cell_width / w;
    Metrics {
        cell_width,
        cell_height: (font_size * line_height).round().max(1.0),
        font_size,
    }
}

fn rgb(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a,
    }
}

/// Couleurs de texte et de fond d'une cellule.
fn cell_colors(screen: &Screen, st: &CellStyle) -> (Color, Option<Color>) {
    let p = &screen.colors;
    let (mut dfg, mut dbg) = (p.foreground(), p.background());
    if screen.modes.decscnm {
        std::mem::swap(&mut dfg, &mut dbg);
    }
    let mut fg = p.resolve(st.fg, dfg);
    let mut bg = p.resolve(st.bg, dbg);
    let mut has_bg = st.bg != 0;
    if st.attrs.reverse() {
        std::mem::swap(&mut fg, &mut bg);
        has_bg = true;
    }
    let mut fgc = rgb(fg);
    if st.attrs.dim() {
        fgc = mix(fgc, rgb(bg), 0.4);
    }
    (fgc, has_bg.then(|| rgb(bg)))
}

impl<'a, Message> TerminalView<'a, Message> {
    fn metrics(&self, state: &mut State) -> Metrics {
        let a = &self.appearance;
        let key = (
            a.font,
            (a.size * 100.0) as u32,
            (a.line_height * 1000.0) as u32,
        );
        match state.metrics {
            Some((k, m)) if k == key => m,
            _ => {
                let m = measure(
                    self.appearance.font,
                    self.appearance.size,
                    self.appearance.line_height,
                );
                state.metrics = Some((key, m));
                m
            }
        }
    }

    fn grid_size(&self, bounds: Rectangle, m: Metrics) -> (u16, u16) {
        let p = self.appearance.padding;
        let cols = ((bounds.width - 2.0 * p) / m.cell_width).floor().max(1.0) as u16;
        let lines = ((bounds.height - 2.0 * p) / m.cell_height).floor().max(1.0) as u16;
        (cols, lines)
    }

    /// Cellules de la ligne visible `y`, en tenant compte du défilement.
    fn row(&self, y: usize) -> Option<Cow<'a, [Cell]>> {
        let s = self.screen;
        let off = s.scrolled_by.min(s.history.count());
        if y < off {
            let lnum = off - 1 - y;
            (lnum < s.history.count()).then(|| s.history.line(lnum))
        } else if y - off < s.lines() {
            Some(Cow::Borrowed(s.linebuf().line(y - off)))
        } else {
            None
        }
    }
}

impl<'a, Message> Widget<Message, iced::Theme, iced::Renderer> for TerminalView<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            owner: self.id,
            ..State::default()
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.owner != self.id {
            *state = State {
                owner: self.id,
                ..State::default()
            };
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let m = self.metrics(state);
        let size = self.grid_size(layout.bounds(), m);
        if state.reported != Some((size, m)) {
            state.reported = Some((size, m));
            if let Some(f) = &self.on_resize {
                shell.publish(f(GridSize {
                    columns: size.0,
                    lines: size.1,
                    metrics: m,
                }));
            }
        }
        if state
            .selection
            .is_some_and(|sel| !sel.is_valid(self.screen))
        {
            state.selection = None;
        }
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(mods)) = event {
            state.modifiers = *mods;
        }
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event
            && let Some(f) = &self.on_animate
            && let Some(due) = self.screen.next_animation_deadline()
        {
            if due <= *now {
                shell.publish(f());
            } else {
                shell.request_redraw_at(due);
            }
        }
        if let Event::Mouse(e) = event
            && self.handle_mouse(state, e, cursor, layout.bounds(), m, clipboard, shell)
        {
            shell.capture_event();
            return;
        }
        if matches!(event, Event::Keyboard(_)) && !self.active {
            return;
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) = event
            && let Some(m) = self
                .on_key
                .as_ref()
                .and_then(|f| f(key, *physical_key, *modifiers))
        {
            shell.publish(m);
            shell.capture_event();
            return;
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            && self.handle_clipboard_keys(state, key, *modifiers, clipboard, shell)
        {
            shell.capture_event();
            return;
        }
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                modifiers,
                text,
                location,
                repeat,
                ..
            }) => {
                if modifiers.control()
                    && modifiers.shift()
                    && matches!(key.as_ref(), keyboard::Key::Character("v"))
                {
                    if let (Some(t), Some(f)) = (
                        clipboard.read(iced::advanced::clipboard::Kind::Standard),
                        &self.on_input,
                    ) {
                        shell.publish(f(paste_bytes(&t, self.screen.modes.bracketed_paste)));
                    }
                    shell.capture_event();
                    return;
                }
                let action = if *repeat {
                    keys::Action::Repeat
                } else {
                    keys::Action::Press
                };
                if let Some(bytes) = keys::encode(
                    self.screen,
                    key,
                    modified_key,
                    *modifiers,
                    text.as_deref(),
                    *location,
                    action,
                ) && let Some(f) = &self.on_input
                {
                    shell.publish(f(bytes));
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyReleased {
                key,
                modified_key,
                modifiers,
                location,
                ..
            }) => {
                if let Some(bytes) = keys::encode(
                    self.screen,
                    key,
                    modified_key,
                    *modifiers,
                    None,
                    *location,
                    keys::Action::Release,
                ) && let Some(f) = &self.on_input
                {
                    shell.publish(f(bytes));
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if cursor.is_over(layout.bounds()) =>
            {
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * 3.0,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / m.cell_height,
                };
                state.wheel += lines;
                let whole = state.wheel.trunc();
                state.wheel -= whole;
                let n = whole as i32;
                if n != 0 {
                    let s = self.screen;
                    if s.is_main_screen() && s.modes.mouse_tracking == MouseTracking::None {
                        if let Some(f) = &self.on_scroll {
                            shell.publish(f(n));
                        }
                    } else if !s.is_main_screen() && s.modes.mouse_tracking == MouseTracking::None {
                        // Écran alternatif sans souris : flèches, comme xterm (mode 1007).
                        let arrow: &[u8] = match (n > 0, s.modes.decckm) {
                            (true, true) => b"\x1bOA",
                            (true, false) => b"\x1b[A",
                            (false, true) => b"\x1bOB",
                            (false, false) => b"\x1b[B",
                        };
                        if let Some(f) = &self.on_input {
                            shell.publish(f(arrow.repeat(n.unsigned_abs() as usize)));
                        }
                    }
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if state.modifiers.control() && self.target_under(state, cursor, layout.bounds()) {
            mouse::Interaction::Pointer
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let m = state.metrics.map(|(_, m)| m).unwrap_or_else(|| {
            measure(
                self.appearance.font,
                self.appearance.size,
                self.appearance.line_height,
            )
        });
        let bounds = layout.bounds();
        let s = self.screen;
        let (cw, ch) = (m.cell_width, m.cell_height);
        let pad = self.appearance.padding;
        let origin = Point::new(bounds.x + pad, bounds.y + pad);
        let mut default_bg = rgb(if s.modes.decscnm {
            s.colors.foreground()
        } else {
            s.colors.background()
        });
        default_bg.a = self.appearance.background_opacity;
        renderer.fill_quad(
            Quad {
                bounds,
                ..Quad::default()
            },
            default_bg,
        );

        // Images : sous les fonds, sous le texte, par-dessus.
        let shown = s.image_placements(s.scrolled_by);
        let mut textures = state.textures.borrow_mut();
        textures.keep(&shown);
        let images =
            |textures: &mut images::Textures, renderer: &mut iced::Renderer, from: i32, to: i32| {
                let l = shown.iter().filter(|p| (from..=to).contains(&p.z));
                self.draw_images(textures, renderer, origin, bounds, l);
            };
        const BEHIND: i32 = i32::MIN / 2;
        // Dans une couche d'iced, une image est toujours par-dessus les
        // fonds : celles qui passent dessous ont leur couche.
        let behind = shown.iter().any(|p| p.z < BEHIND);
        if behind {
            images(&mut textures, renderer, i32::MIN, BEHIND - 1);
            renderer.start_layer(bounds);
        }
        images(&mut textures, renderer, BEHIND, -1);

        let blocks = s.text_blocks(s.scrolled_by);
        let styles = &s.store.styles;
        let mut lc = Vec::new();
        let mut run = String::new();
        let selection = state
            .selection
            .filter(|sel| sel.is_valid(s) && !sel.is_empty());
        let sel_bg = s
            .colors
            .dynamic(Dynamic::SelectionBackground)
            .map(rgb)
            .unwrap_or_else(|| rgb(s.colors.foreground()));
        let sel_fg = s
            .colors
            .dynamic(Dynamic::SelectionForeground)
            .map(rgb)
            .unwrap_or_else(|| rgb(s.colors.background()));
        for y in 0..s.lines() {
            let Some(cells) = self.row(y) else { continue };
            let top = origin.y + y as f32 * ch;
            let sel_cols =
                selection.and_then(|sel| sel.columns_in(s, s.absolute_line_of_visible(y)));
            let in_sel = |x: usize| sel_cols.is_some_and(|(a, b)| x >= a && x < b);
            // Fonds.
            let mut x = 0;
            while x < cells.len() {
                let (_, bg) = cell_colors(s, styles.get(cells[x].style));
                let start = x;
                x += 1;
                while x < cells.len() && cell_colors(s, styles.get(cells[x].style)).1 == bg {
                    x += 1;
                }
                if let Some(bg) = bg {
                    let r = Rectangle::new(
                        Point::new(origin.x + start as f32 * cw, top),
                        Size::new((x - start) as f32 * cw, ch),
                    );
                    renderer.fill_quad(
                        Quad {
                            bounds: r,
                            ..Quad::default()
                        },
                        bg,
                    );
                }
            }
            if let Some((a, b)) = sel_cols {
                let r = Rectangle::new(
                    Point::new(origin.x + a as f32 * cw, top),
                    Size::new(b.saturating_sub(a) as f32 * cw, ch),
                );
                renderer.fill_quad(
                    Quad {
                        bounds: r,
                        ..Quad::default()
                    },
                    sel_bg,
                );
            }
            // Résultats de recherche : un voile, plus franc sur celui choisi.
            let abs = s.absolute_line_of_visible(y);
            let from = self.matches.partition_point(|m| m.end.y < abs);
            for (i, found) in self.matches.iter().enumerate().skip(from) {
                let Some((a, b)) = found.columns_in(abs, s.columns()) else {
                    break;
                };
                let chosen = self.current == Some(i);
                let r = Rectangle::new(
                    Point::new(origin.x + a as f32 * cw, top),
                    Size::new(b.saturating_sub(a) as f32 * cw, ch),
                );
                renderer.fill_quad(
                    Quad {
                        bounds: r,
                        border: iced::Border {
                            color: if chosen {
                                self.highlight
                            } else {
                                Color::TRANSPARENT
                            },
                            width: if chosen { 1.0 } else { 0.0 },
                            radius: 2.0.into(),
                        },
                        ..Quad::default()
                    },
                    Color {
                        a: if chosen { 0.55 } else { 0.25 },
                        ..self.highlight
                    },
                );
            }
            // Texte, par suites de même style.
            let mut x = 0;
            while x < cells.len() {
                let c = &cells[x];
                if !c.is_char_start() || c.is_sized_text() {
                    x += 1;
                    continue;
                }
                let st = *styles.get(c.style);
                let (fg, _) = cell_colors(s, &st);
                let selected = in_sel(x);
                let fg = if selected { sel_fg } else { fg };
                let font = Font {
                    weight: if st.attrs.bold() {
                        Weight::Bold
                    } else {
                        self.appearance.font.weight
                    },
                    style: if st.attrs.italic() {
                        FontStyle::Italic
                    } else {
                        self.appearance.font.style
                    },
                    ..self.appearance.font
                };
                let wide = c.is_multicell();
                let start = x;
                run.clear();
                let mut ascii = true;
                loop {
                    let cc = &cells[x];
                    cell_text(cc, &s.store.text, &mut lc);
                    match lc.first() {
                        None | Some(9) => run.push(' '),
                        Some(_) => {
                            for &cp in &lc {
                                ascii &= cp < 0x80;
                                run.extend(char::from_u32(cp));
                            }
                        }
                    }
                    x += if cc.is_multicell() {
                        (cc.width as usize).max(1)
                    } else {
                        1
                    };
                    if wide || x >= cells.len() {
                        break;
                    }
                    let n = &cells[x];
                    if n.is_multicell()
                        || n.is_sized_text()
                        || n.style != c.style
                        || in_sel(x) != selected
                    {
                        break;
                    }
                }
                let decoration = st.attrs.decoration();
                let width = (x - start) as f32 * cw;
                let pos = Point::new(origin.x + start as f32 * cw, top);
                if run.trim_end().is_empty() && decoration == 0 && !st.attrs.strike() {
                    continue;
                }
                renderer.fill_text(
                    text::Text {
                        content: run.clone(),
                        bounds: Size::new(width + cw, ch),
                        size: Pixels(m.font_size),
                        line_height: text::LineHeight::Absolute(Pixels(ch)),
                        font,
                        align_x: text::Alignment::Left,
                        align_y: iced::alignment::Vertical::Top,
                        shaping: if ascii {
                            text::Shaping::Basic
                        } else {
                            text::Shaping::Advanced
                        },
                        wrapping: text::Wrapping::None,
                    },
                    pos,
                    fg,
                    bounds,
                );
                let line = |renderer: &mut iced::Renderer, yy: f32, color: Color| {
                    let r = Rectangle::new(
                        Point::new(pos.x, yy),
                        Size::new(width, 1.0_f32.max(ch / 16.0).round()),
                    );
                    renderer.fill_quad(
                        Quad {
                            bounds: r,
                            ..Quad::default()
                        },
                        color,
                    );
                };
                if decoration > 0 {
                    let dc = if st.decoration_fg != 0 {
                        rgb(s.colors.resolve(st.decoration_fg, 0))
                    } else {
                        fg
                    };
                    line(renderer, top + ch - 2.0, dc);
                    if decoration == 2 {
                        line(renderer, top + ch - 4.0, dc);
                    }
                }
                if st.attrs.strike() {
                    line(renderer, top + ch / 2.0, fg);
                }
            }
        }
        if !blocks.is_empty() {
            let selected = |y: usize, x: usize| {
                selection
                    .and_then(|sel| sel.columns_in(s, s.absolute_line_of_visible(y)))
                    .is_some_and(|(a, b)| x >= a && x < b)
            };
            self.draw_blocks(renderer, origin, m, &blocks, selected, sel_fg);
        }
        if behind {
            renderer.end_layer();
        }
        if !shown.is_empty() {
            renderer.with_layer(bounds, |r| {
                images(&mut textures, r, 0, i32::MAX);
            });
            // Le curseur reste visible sur une image.
            renderer.with_layer(bounds, |r| {
                self.draw_cursor(r, origin, m);
                self.draw_ghost(r, origin, m);
            });
        } else {
            self.draw_cursor(renderer, origin, m);
            self.draw_ghost(renderer, origin, m);
        }
    }
}

/// Ce qui se montre d'un texte fantôme dans `room` cellules : coupé avec
/// « … » s'il ne tient pas (les caractères larges comptent pour un : c'est
/// la zone de dessin qui coupe).
fn ghost_text(suffix: &str, room: usize) -> String {
    if suffix.chars().count() <= room {
        return suffix.to_owned();
    }
    let mut t: String = suffix.chars().take(room.saturating_sub(1)).collect();
    if room > 0 {
        t.push('…');
    }
    t
}

impl<'a, Message> TerminalView<'a, Message> {
    /// Texte fantôme, du curseur au bord droit de sa rangée. Rien si la vue
    /// est remontée, le curseur caché, ou s'il reste du texte à partir du
    /// curseur.
    fn draw_ghost(&self, renderer: &mut iced::Renderer, origin: Point, m: Metrics) {
        let s = self.screen;
        let Some(ghost) = self.ghost else { return };
        if !s.modes.dectcem || s.scrolled_by > 0 || s.cursor.x >= s.columns() {
            return;
        }
        let (cw, ch) = (m.cell_width, m.cell_height);
        let (x, y) = (s.cursor.x, s.cursor.y);
        let row = s.linebuf().line(y);
        if row[x..]
            .iter()
            .any(|c| !matches!(hyprterm_vt::line::cell_char(c, &s.store.text), 0 | 0x20))
        {
            return;
        }
        let shown = ghost_text(ghost, s.columns() - x);
        let (fg, bg) = (rgb(s.colors.foreground()), rgb(s.colors.background()));
        let block = self.focused
            && self.active
            && match s.cursor.shape {
                CursorShape::Default => self.cursor_shape == CursorShape::Block,
                shape => shape == CursorShape::Block,
            };
        let mut draw = |content: String, at: usize, cells: usize, color: Color| {
            let pos = Point::new(origin.x + at as f32 * cw, origin.y + y as f32 * ch);
            let width = cells as f32 * cw;
            renderer.fill_text(
                text::Text {
                    shaping: if content.is_ascii() {
                        text::Shaping::Basic
                    } else {
                        text::Shaping::Advanced
                    },
                    content,
                    bounds: Size::new(width + cw, ch),
                    size: Pixels(m.font_size),
                    line_height: text::LineHeight::Absolute(Pixels(ch)),
                    font: self.appearance.font,
                    align_x: text::Alignment::Left,
                    align_y: iced::alignment::Vertical::Top,
                    wrapping: text::Wrapping::None,
                },
                pos,
                color,
                Rectangle::new(pos, Size::new(width, ch)),
            );
        };
        let gray = mix(bg, fg, 0.45);
        let mut chars = shown.chars();
        // Sous un curseur plein, la première lettre se lit sur sa couleur.
        if block && let Some(first) = chars.next() {
            let cursor = s.colors.dynamic(Dynamic::Cursor).map(rgb).unwrap_or(fg);
            draw(first.to_string(), x, 1, mix(cursor, bg, 0.6));
            let rest: String = chars.collect();
            if !rest.is_empty() {
                draw(rest, x + 1, s.columns() - x - 1, gray);
            }
        } else {
            draw(shown, x, s.columns() - x, gray);
        }
    }

    fn draw_cursor(&self, renderer: &mut iced::Renderer, origin: Point, m: Metrics) {
        let s = self.screen;
        if !s.modes.dectcem || s.scrolled_by > 0 {
            return;
        }
        let (cw, ch) = (m.cell_width, m.cell_height);
        let x = s.cursor.x.min(s.columns() - 1);
        let y = s.cursor.y;
        let cell = s.linebuf().line(y)[x];
        let width = if cell.is_multicell() && cell.x == 0 {
            cell.width.max(1) as f32
        } else {
            1.0
        };
        // Sur du texte agrandi, le curseur en fait le tour.
        let block = if cell.is_sized_text() {
            s.text_block_at(0, y, x)
        } else {
            None
        };
        let (x, y, cw, ch, width) = match &block {
            Some(b) => (
                b.columns.start,
                b.rows.start,
                cw,
                ch * b.rows.len() as f32,
                b.columns.len() as f32,
            ),
            None => (x, y, cw, ch, width),
        };
        let pos = Point::new(
            origin.x + x as f32 * cw,
            origin.y + y as f32 * m.cell_height,
        );
        let color = s
            .colors
            .dynamic(Dynamic::Cursor)
            .map(rgb)
            .unwrap_or_else(|| rgb(s.colors.foreground()));
        let quad = |renderer: &mut iced::Renderer, r: Rectangle| {
            renderer.fill_quad(
                Quad {
                    bounds: r,
                    ..Quad::default()
                },
                color,
            )
        };
        let shape = match s.cursor.shape {
            CursorShape::Default => self.cursor_shape,
            other => other,
        };
        let thick = (m.cell_height / 12.0).round().max(1.0);
        match (shape, self.focused && self.active) {
            (CursorShape::Beam, _) => {
                quad(renderer, Rectangle::new(pos, Size::new(thick.max(2.0), ch)))
            }
            (CursorShape::Underline, _) => quad(
                renderer,
                Rectangle::new(
                    Point::new(pos.x, pos.y + ch - thick),
                    Size::new(width * cw, thick),
                ),
            ),
            (CursorShape::Block, true) if block.is_none() => {
                quad(renderer, Rectangle::new(pos, Size::new(width * cw, ch)));
                let mut lc = Vec::new();
                cell_text(&cell, &s.store.text, &mut lc);
                let t: String = lc.iter().filter_map(|&c| char::from_u32(c)).collect();
                if !t.trim().is_empty() {
                    let text_color = s
                        .colors
                        .dynamic(Dynamic::CursorText)
                        .map(rgb)
                        .unwrap_or_else(|| rgb(s.colors.background()));
                    renderer.fill_text(
                        text::Text {
                            content: t,
                            bounds: Size::new(width * cw + cw, ch),
                            size: Pixels(m.font_size),
                            line_height: text::LineHeight::Absolute(Pixels(ch)),
                            font: self.appearance.font,
                            align_x: text::Alignment::Left,
                            align_y: iced::alignment::Vertical::Top,
                            shaping: text::Shaping::Advanced,
                            wrapping: text::Wrapping::None,
                        },
                        pos,
                        text_color,
                        Rectangle::new(pos, Size::new(width * cw, ch)),
                    );
                }
            }
            (CursorShape::Block | CursorShape::Hollow, _) => {
                let w = width * cw;
                quad(renderer, Rectangle::new(pos, Size::new(w, thick)));
                quad(
                    renderer,
                    Rectangle::new(Point::new(pos.x, pos.y + ch - thick), Size::new(w, thick)),
                );
                quad(renderer, Rectangle::new(pos, Size::new(thick, ch)));
                quad(
                    renderer,
                    Rectangle::new(Point::new(pos.x + w - thick, pos.y), Size::new(thick, ch)),
                );
            }
            (CursorShape::Default, _) => {}
        }
    }
}

/// Octets d'un collage : encadré (mode 2004) si le programme le demande,
/// sans les séquences qui en sortiraient ; fins de ligne en CR.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let t = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let clean = t.replace("\x1b[201~", "").replace("\x1b[200~", "");
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        t.into_bytes()
    }
}

impl<'a, Message: 'a> From<TerminalView<'a, Message>> for Element<'a, Message> {
    fn from(v: TerminalView<'a, Message>) -> Self {
        Element::new(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texte_fantôme_coupé_au_bord() {
        assert_eq!(ghost_text("it status", 20), "it status");
        assert_eq!(ghost_text("it status", 9), "it status");
        assert_eq!(ghost_text("it status", 4), "it …");
        assert_eq!(ghost_text("été", 2), "é…");
        assert_eq!(ghost_text("abc", 1), "…");
        assert_eq!(ghost_text("abc", 0), "");
    }

    #[test]
    fn paste() {
        assert_eq!(paste_bytes("a\nb", false), b"a\rb");
        assert_eq!(
            paste_bytes("a\x1b[201~b\r\n", true),
            b"\x1b[200~ab\r\x1b[201~"
        );
    }

    #[test]
    fn colors() {
        let mut s = Screen::new(2, 4, 0);
        let mut st = CellStyle::default();
        assert_eq!(cell_colors(&s, &st), (rgb(0xdddddd), None));
        st.attrs.set_reverse(true);
        assert_eq!(cell_colors(&s, &st), (rgb(0), Some(rgb(0xdddddd))));
        st.attrs.set_reverse(false);
        st.bg = hyprterm_vt::cell::color::indexed(1);
        assert_eq!(cell_colors(&s, &st).1, Some(rgb(0xcc0403)));
        s.modes.decscnm = true;
        assert_eq!(cell_colors(&s, &CellStyle::default()).0, rgb(0));
    }
}
