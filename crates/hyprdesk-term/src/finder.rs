//! Barre de recherche d'un terminal (MLG-453), ouverte par le plugin
//! `search` : texte ou expression régulière, dans l'écran et l'historique.

use crate::app::{App, Chrome, Message};
use crate::term::TermId;
use hyprdesk_i18n::tr;
use hyprterm_view::search::{self, Match};
use iced::widget::{Space, button, container, opaque, row, text, text_input};
use iced::{Alignment, Border, Element, Length, Padding, Task, window};
use regex::Regex;

const INPUT: &str = "hyprterm-recherche";

#[derive(Debug, Clone)]
pub struct Finder {
    pub term: TermId,
    pub query: String,
    pub regex: bool,
    pub case: bool,
    pattern: Option<Regex>,
    pub error: Option<String>,
    pub matches: Vec<Match>,
    pub current: Option<usize>,
    generation: u64,
    /// Le clavier est dans la barre, pas dans le terminal.
    pub typing: bool,
}

#[derive(Debug, Clone)]
pub enum Find {
    Query(String),
    ToggleRegex,
    ToggleCase,
    /// Résultat plus ancien (vers le haut) ou plus récent.
    Older,
    Newer,
    /// Entrée : plus ancien, plus récent avec Maj.
    Submit,
    Close,
}

impl Finder {
    fn new(term: TermId) -> Finder {
        Finder {
            term,
            query: String::new(),
            regex: false,
            case: false,
            pattern: None,
            error: None,
            matches: Vec::new(),
            current: None,
            generation: 0,
            typing: true,
        }
    }

    fn compile(&mut self) {
        self.error = None;
        self.pattern = None;
        if !self.query.is_empty() {
            match search::pattern(&self.query, self.regex, self.case) {
                Ok(p) => self.pattern = Some(p),
                Err(e) => self.error = Some(e),
            }
        }
    }

    /// Cherche de nouveau ; le résultat choisi le reste s'il est encore là,
    /// sinon le plus récent l'est (`pick`) ou aucun.
    fn run(&mut self, screen: &hyprterm_vt::Screen, pick: bool) {
        let old = self
            .current
            .and_then(|i| self.matches.get(i).copied())
            .filter(|_| self.generation == screen.generation());
        self.generation = screen.generation();
        self.matches = self
            .pattern
            .as_ref()
            .map(|p| search::find_all(screen, p))
            .unwrap_or_default();
        self.current = old
            .and_then(|m| self.matches.iter().position(|x| *x == m))
            .or_else(|| (pick && !self.matches.is_empty()).then(|| self.matches.len() - 1));
    }

    fn step(&mut self, newer: bool) {
        let n = self.matches.len();
        if n > 0 {
            self.current = Some(match self.current {
                Some(i) if newer => (i + 1) % n,
                Some(i) => (i + n - 1) % n,
                None => n - 1,
            });
        }
    }
}

impl App {
    pub fn open_search(&mut self, w: window::Id, query: Option<String>) -> Task<Message> {
        let Some(term) = self.focused_term(w) else {
            return Task::none();
        };
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        win.menu = None;
        let f = match &mut win.find {
            Some(f) if f.term == term => f,
            other => other.insert(Finder::new(term)),
        };
        // Une sélection d'une ligne devient le texte cherché.
        if let Some(q) = query.filter(|q| !q.trim().is_empty() && !q.contains('\n')) {
            f.query = q;
            f.regex = false;
        }
        f.typing = true;
        f.compile();
        if let Some(t) = self.terms.get(&term) {
            f.run(&t.screen, true);
        }
        self.popup = None;
        self.reveal_match(w);
        Task::batch([
            iced::widget::operation::focus(INPUT),
            iced::widget::operation::select_all(INPUT),
        ])
    }

    /// Amène la vue sur le résultat choisi.
    fn reveal_match(&mut self, w: window::Id) {
        if let Some(f) = self.windows.get(&w).and_then(|w| w.find.as_ref())
            && let Some(m) = f.current.and_then(|i| f.matches.get(i))
            && let Some(t) = self.terms.get_mut(&f.term)
        {
            t.screen.scrolled_by = search::scroll_to(&t.screen, m.start.y);
        }
    }

    /// L'écran d'un terminal a changé : ses résultats aussi.
    pub fn refresh_search(&mut self, id: TermId) {
        let Some(t) = self.terms.get(&id) else { return };
        for w in self.windows.values_mut() {
            if let Some(f) = w.find.as_mut().filter(|f| f.term == id) {
                f.run(&t.screen, false);
            }
        }
    }

    pub fn find(&mut self, w: window::Id, m: Find) -> Task<Message> {
        let newer = crate::app::shift();
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        let Some(f) = &mut win.find else {
            return Task::none();
        };
        f.typing = true;
        let mut again = true;
        match m {
            Find::Query(q) => f.query = q,
            Find::ToggleRegex => f.regex = !f.regex,
            Find::ToggleCase => f.case = !f.case,
            Find::Older | Find::Newer | Find::Submit => {
                let newer = match m {
                    Find::Older => false,
                    Find::Newer => true,
                    _ => newer,
                };
                f.step(newer);
                again = false;
            }
            Find::Close => {
                win.find = None;
                return Task::none();
            }
        }
        if again {
            f.compile();
            f.current = None;
            if let Some(t) = self.terms.get(&f.term) {
                f.run(&t.screen, true);
            }
        }
        self.reveal_match(w);
        Task::none()
    }
}

/// La barre, en haut à droite du terminal.
pub fn view<'a>(c: Chrome, w: window::Id, f: &'a Finder) -> Element<'a, Message> {
    let msg = move |m: Find| Message::Find(w, m);
    let toggle = |label: &'static str, on: bool, m: Find| {
        button(text(label).size(12).line_height(1.0))
            .padding(Padding::from([5, 8]))
            .on_press(msg(m))
            .style(move |_, s| {
                let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: if on {
                        Some(c.accent.into())
                    } else {
                        hover.then(|| c.hover.into())
                    },
                    text_color: if on { c.accent_fg } else { c.fg },
                    border: Border {
                        radius: 5.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
    };
    let state = match (&f.error, f.current, f.matches.len()) {
        (Some(_), ..) => text(tr("Motif invalide")).color(c.danger),
        (None, _, 0) if f.query.is_empty() => text(""),
        (None, _, 0) => text(tr("Aucun résultat")).color(c.danger),
        (None, i, n) => {
            let plus = if n >= search::MAX_MATCHES { "+" } else { "" };
            text(match i {
                Some(i) => format!("{}/{n}{plus}", i + 1),
                None => format!("{n}{plus}"),
            })
            .color(c.muted)
        }
    };
    let bar = row![
        text_input(tr("Rechercher"), &f.query)
            .id(INPUT)
            .on_input(move |q| msg(Find::Query(q)))
            .on_submit(msg(Find::Submit))
            .size(13)
            .width(Length::Fill)
            .padding(Padding::from([5, 8]))
            .style(move |_, _| crate::ui::input(c)),
        container(state.size(12)).width(88).align_x(Alignment::Center),
        toggle("▲", false, Find::Older),
        toggle("▼", false, Find::Newer),
        toggle("Aa", f.case, Find::ToggleCase),
        toggle(".*", f.regex, Find::ToggleRegex),
        toggle("×", false, Find::Close),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let card = container(bar)
        .width(460)
        .padding(6)
        .style(move |_| crate::ui::card(c));
    row![
        Space::new().width(Length::Fill),
        container(opaque(card)).padding(Padding::from([8, 12]))
    ]
    .into()
}


#[cfg(test)]
mod tests {
    use super::*;
    use hyprterm_vt::{Parser, Screen};

    #[test]
    fn resultats_suivis_quand_l_ecran_avance() {
        let mut s = Screen::new(3, 20, 100);
        let mut p = Parser::new();
        p.feed(b"un mot\r\nrien\r\nmot deux\r\n", &mut s);
        let mut f = Finder::new(1);
        f.query = "mot".into();
        f.compile();
        f.run(&s, true);
        assert_eq!((f.matches.len(), f.current), (2, Some(1)));
        f.step(false);
        assert_eq!(f.current, Some(0));
        f.step(false);
        assert_eq!(f.current, Some(1));
        // Une sortie ajoute un résultat : celui choisi le reste.
        p.feed(b"encore mot\r\n", &mut s);
        f.run(&s, false);
        assert_eq!((f.matches.len(), f.current), (3, Some(1)));
        f.query = "(".into();
        f.regex = true;
        f.compile();
        f.run(&s, true);
        assert!(f.error.is_some() && f.matches.is_empty());
    }
}
