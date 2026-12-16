//! Souris : sélection, liens, rapports au programme ; raccourcis de copie.

use crate::{Metrics, State, TerminalView, paste_bytes};
use hyprterm_vt::keys::mods;
use hyprterm_vt::mouse::{self as vtmouse, Action};
use hyprterm_vt::screen::MouseTracking;
use hyprterm_vt::selection::{Mode, Point, Selection};
use iced::advanced::Shell;
use iced::advanced::clipboard::{Clipboard, Kind};
use iced::{Rectangle, keyboard, mouse};
use std::time::{Duration, Instant};

/// Délai entre deux clics d'un double ou triple clic.
const MULTI_CLICK: Duration = Duration::from_millis(400);

fn button_number(b: mouse::Button) -> Option<u32> {
    Some(match b {
        mouse::Button::Left => vtmouse::LEFT,
        mouse::Button::Middle => vtmouse::MIDDLE,
        mouse::Button::Right => vtmouse::RIGHT,
        mouse::Button::Back => 8,
        mouse::Button::Forward => 9,
        mouse::Button::Other(n) if (10..=11).contains(&n) => n as u32,
        _ => return None,
    })
}

fn vt_mods(m: keyboard::Modifiers) -> u32 {
    let mut out = 0;
    if m.shift() {
        out |= mods::SHIFT;
    }
    if m.alt() {
        out |= mods::ALT;
    }
    if m.control() {
        out |= mods::CONTROL;
    }
    out
}

impl<'a, Message> TerminalView<'a, Message> {
    /// Cellule (colonne, ligne visible) sous un point, bornée à la grille.
    fn cell_at(&self, bounds: Rectangle, m: Metrics, p: iced::Point) -> (usize, usize) {
        let pad = self.appearance.padding;
        let s = self.screen;
        let x = ((p.x - bounds.x - pad) / m.cell_width).floor().max(0.0) as usize;
        let y = ((p.y - bounds.y - pad) / m.cell_height).floor().max(0.0) as usize;
        (x.min(s.columns() - 1), y.min(s.lines() - 1))
    }

    /// Le programme veut la souris (et Maj ne force pas la sélection).
    fn reporting(&self, state: &State) -> bool {
        self.screen.modes.mouse_tracking != MouseTracking::None && !state.modifiers.shift()
    }

    fn send(&self, shell: &mut Shell<'_, Message>, bytes: Vec<u8>) {
        if let Some(f) = &self.on_input {
            shell.publish(f(bytes));
        }
    }

    fn report(
        &self,
        state: &mut State,
        shell: &mut Shell<'_, Message>,
        button: u32,
        action: Action,
        cell: (usize, usize),
        pixel: (u32, u32),
    ) {
        let s = self.screen;
        if !vtmouse::wanted(s.modes.mouse_tracking, action) {
            return;
        }
        let cell = (cell.0 as u32, cell.1 as u32);
        if matches!(action, Action::Drag | Action::Move) && state.last_cell == Some(cell) {
            return;
        }
        state.last_cell = Some(cell);
        if let Some(bytes) = vtmouse::encode(
            s.modes.mouse_protocol,
            button,
            action,
            vt_mods(state.modifiers),
            cell,
            pixel,
        ) {
            self.send(shell, bytes);
        }
    }

    /// Évènement souris ; `true` s'il est pris.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_mouse(
        &self,
        state: &mut State,
        event: &mouse::Event,
        cursor: mouse::Cursor,
        bounds: Rectangle,
        m: Metrics,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        let s = self.screen;
        let Some(pos) = cursor.position() else {
            return false;
        };
        let over = bounds.contains(pos);
        let cell = self.cell_at(bounds, m, pos);
        let pixel = (
            (pos.x - bounds.x).max(0.0) as u32,
            (pos.y - bounds.y).max(0.0) as u32,
        );
        let abs = s.absolute_line_of_visible(cell.1);
        match event {
            mouse::Event::ButtonPressed(b) if over => {
                let Some(button) = button_number(*b) else {
                    return false;
                };
                if self.reporting(state) {
                    state.pressed = Some((button, true));
                    self.report(state, shell, button, Action::Press, cell, pixel);
                    return true;
                }
                match button {
                    vtmouse::LEFT => {
                        if state.modifiers.control()
                            && !state.modifiers.alt()
                            && let Some(url) = hyprterm_vt::links::link_at(s, abs, cell.0)
                        {
                            if let Some(f) = &self.on_open {
                                shell.publish(f(url));
                            }
                            return true;
                        }
                        if state.modifiers.control()
                            && !state.modifiers.alt()
                            && let Some(m) = self
                                .on_hint
                                .as_ref()
                                .and_then(|f| f(Point { y: abs, x: cell.0 }))
                        {
                            shell.publish(m);
                            return true;
                        }
                        if state.modifiers.control()
                            && !state.modifiers.alt()
                            && let Some(f) = &self.on_path
                        {
                            let paths = hyprterm_vt::paths::path_candidates(s, abs, cell.0);
                            if !paths.is_empty() {
                                shell.publish(f(paths));
                                return true;
                            }
                        }
                        if state.modifiers.control()
                            && !state.modifiers.alt()
                            && !state.modifiers.shift()
                            && let Some(f) = &self.on_word
                            && let Some(word) = hyprterm_vt::words::word_at(s, abs, cell.0)
                        {
                            shell.publish(f(word));
                            return true;
                        }
                        let now = Instant::now();
                        let count = match state.last_click {
                            Some((t, c, n)) if now - t < MULTI_CLICK && c == (cell.0, abs) => {
                                n % 3 + 1
                            }
                            _ => 1,
                        };
                        state.last_click = Some((now, (cell.0, abs), count));
                        let mode = if state.modifiers.control() && state.modifiers.alt() {
                            Mode::Rect
                        } else {
                            match count {
                                2 => Mode::Word,
                                3 => Mode::Line,
                                _ => Mode::Char,
                            }
                        };
                        state.selection =
                            Some(Selection::new(Point { y: abs, x: cell.0 }, mode, s));
                        state.pressed = Some((button, false));
                        if mode != Mode::Char {
                            self.copy_primary(state, clipboard);
                        }
                        true
                    }
                    vtmouse::MIDDLE => {
                        if let Some(t) = clipboard.read(Kind::Primary) {
                            self.send(shell, paste_bytes(&t, s.modes.bracketed_paste));
                        }
                        true
                    }
                    vtmouse::RIGHT => {
                        let Some(f) = &self.on_context else {
                            return false;
                        };
                        let selection = state
                            .selection
                            .filter(|sel| sel.is_valid(s) && !sel.is_empty())
                            .map(|sel| sel.text(s))
                            .filter(|t| !t.is_empty());
                        shell.publish(f(crate::Context {
                            position: pos,
                            cell: Point { y: abs, x: cell.0 },
                            link: hyprterm_vt::links::link_at(s, abs, cell.0),
                            paths: hyprterm_vt::paths::path_candidates(s, abs, cell.0),
                            selection,
                        }));
                        true
                    }
                    _ => false,
                }
            }
            mouse::Event::ButtonReleased(b) => {
                let Some(button) = button_number(*b) else {
                    return false;
                };
                match state.pressed.take() {
                    Some((held, true)) if held == button => {
                        self.report(state, shell, button, Action::Release, cell, pixel);
                        true
                    }
                    Some((_, false)) => {
                        if state.selection.is_some_and(|sel| sel.is_empty()) {
                            state.selection = None;
                        } else {
                            self.copy_primary(state, clipboard);
                        }
                        if let Some(f) = &self.on_select {
                            let text = state
                                .selection
                                .map(|sel| sel.text(s))
                                .filter(|t| !t.is_empty());
                            shell.publish(f(text));
                        }
                        true
                    }
                    _ => false,
                }
            }
            mouse::Event::CursorMoved { .. } => match state.pressed {
                Some((button, true)) => {
                    self.report(state, shell, button, Action::Drag, cell, pixel);
                    true
                }
                Some((_, false)) => {
                    if let Some(sel) = &mut state.selection {
                        let p = Point { y: abs, x: cell.0 };
                        if sel.cursor != p {
                            sel.cursor = p;
                            shell.request_redraw();
                        }
                    }
                    true
                }
                None if over && self.reporting(state) => {
                    self.report(state, shell, 0, Action::Move, cell, pixel);
                    false
                }
                None => false,
            },
            mouse::Event::WheelScrolled { delta } if over && self.reporting(state) => {
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / m.cell_height,
                };
                state.wheel += lines;
                let whole = state.wheel.trunc();
                state.wheel -= whole;
                let button = if whole > 0.0 {
                    vtmouse::WHEEL_UP
                } else {
                    vtmouse::WHEEL_DOWN
                };
                for _ in 0..(whole.abs() as usize).min(20) {
                    state.last_cell = None;
                    self.report(state, shell, button, Action::Press, cell, pixel);
                }
                true
            }
            _ => false,
        }
    }

    fn copy_primary(&self, state: &State, clipboard: &mut dyn Clipboard) {
        if let Some(sel) = state.selection {
            let t = sel.text(self.screen);
            if !t.is_empty() {
                clipboard.write(Kind::Primary, t);
            }
        }
    }

    /// Ctrl+Maj+C copie la sélection, Maj+Inser colle la sélection
    /// primaire ; `true` si la touche est prise.
    pub(crate) fn handle_clipboard_keys(
        &self,
        state: &State,
        key: &keyboard::Key,
        m: keyboard::Modifiers,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        use keyboard::{Key, key::Named};
        match key.as_ref() {
            Key::Character("c") if m.control() && m.shift() => {
                if let Some(sel) = state.selection {
                    let t = sel.text(self.screen);
                    if !t.is_empty() {
                        clipboard.write(Kind::Standard, t);
                    }
                }
                true
            }
            Key::Named(Named::Insert) if m.shift() && !m.control() => {
                if let Some(t) = clipboard.read(Kind::Primary) {
                    self.send(shell, paste_bytes(&t, self.screen.modes.bracketed_paste));
                }
                true
            }
            _ => false,
        }
    }

    /// Un lien, ou un mot à insérer, est-il sous la souris (pour la main
    /// avec Ctrl) ?
    pub(crate) fn target_under(
        &self,
        state: &State,
        cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> bool {
        let Some((_, m)) = state.metrics else {
            return false;
        };
        let Some(pos) = cursor.position_over(bounds) else {
            return false;
        };
        let (x, y) = self.cell_at(bounds, m, pos);
        let abs = self.screen.absolute_line_of_visible(y);
        hyprterm_vt::links::link_at(self.screen, abs, x).is_some()
            || self
                .on_hint
                .as_ref()
                .is_some_and(|f| f(Point { y: abs, x }).is_some())
            || (self.on_path.is_some()
                && !hyprterm_vt::paths::path_candidates(self.screen, abs, x).is_empty())
            || (self.on_word.is_some()
                && !self.reporting(state)
                && hyprterm_vt::words::word_at(self.screen, abs, x).is_some())
    }
}
