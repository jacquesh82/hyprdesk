//! Le sélecteur (MLG-453) : une liste qu'on filtre en tapant. Palette de
//! commandes, profils, sessions et connexions offertes par les plugins,
//! entrées du trousseau.

use crate::app::{App, Chrome, Message};
use crate::composition::{self, Composition};
use crate::config;
use crate::request::Request;
use crate::secrets::{self, Secret};
use crate::shortcuts::{ACTIONS, Action, Bound};
use crate::term::TermId;
use hyprdesk_i18n::tr;
use hyprterm_plugin::Event;
use hyprterm_plugin::host::Open;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, opaque, row, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Padding, Task, window};
use std::collections::BTreeMap;

const INPUT: &str = "hyprterm-selecteur";
const NAME: &str = "hyprterm-secret-nom";
const SECRET: &str = "hyprterm-secret";

/// Entrées montrées à la fois.
const ROWS: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Palette,
    Profiles,
    /// Profils offerts par ce plugin.
    Offers(String),
    /// Entrées du trousseau, à écrire dans le terminal.
    Secrets,
    /// Nouvelle entrée du trousseau.
    NewSecret,
    /// Compositions enregistrées.
    Layouts,
    /// Nom sous lequel enregistrer celle de la fenêtre.
    NewLayout,
}

impl Kind {
    /// Un champ à remplir plutôt qu'une liste à filtrer.
    fn form(&self) -> bool {
        matches!(self, Kind::NewSecret | Kind::NewLayout)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Action(Action),
    Plugin(String, String),
    /// Onglet, ou panneau avec Maj.
    Open(Open),
    Secret(String),
    NewSecret,
    Layout(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    pub detail: String,
    pub target: Target,
}

#[derive(Debug, Clone)]
pub struct Picker {
    pub kind: Kind,
    /// Terminal qui avait la main à l'ouverture.
    pub term: Option<TermId>,
    pub query: String,
    pub entries: Vec<Entry>,
    /// Rang dans la liste filtrée.
    pub selected: usize,
    /// Les entrées arrivent.
    pub loading: bool,
    pub error: Option<String>,
    /// Nouvelle entrée : son mot de passe.
    secret: String,
    /// Nom du plugin dont viennent les entrées.
    title: Option<String>,
    /// Composition à supprimer, si on le redit.
    forgetting: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Pick {
    Query(String),
    Secret(String),
    Up,
    Down,
    /// Entrée (`None` : la ligne choisie), ou clic sur une ligne ; `true` :
    /// avec Maj, dans un panneau.
    Accept(Option<usize>, bool),
    Close,
    Entries(Result<Vec<String>, String>),
    Stored(Result<(), String>),
    /// Supprimer cette composition : une fois pour demander, une fois pour
    /// le faire.
    Forget(String),
}

impl Picker {
    fn new(kind: Kind, term: Option<TermId>, entries: Vec<Entry>) -> Picker {
        Picker {
            kind,
            term,
            query: String::new(),
            entries,
            selected: 0,
            loading: false,
            error: None,
            secret: String::new(),
            title: None,
            forgetting: None,
        }
    }

    /// Entrées qui contiennent chaque mot tapé.
    pub fn shown(&self) -> Vec<&Entry> {
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.entries
            .iter()
            .filter(|e| {
                let l = e.label.to_lowercase();
                words.iter().all(|w| l.contains(w))
            })
            .collect()
    }

    /// Peut s'ouvrir dans un panneau (Maj+Entrée).
    fn splits(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e.target, Target::Open(_)))
    }
}

fn offers(app: &App, plugin: &str) -> Vec<Entry> {
    app.plugins
        .offers
        .get(plugin)
        .into_iter()
        .flatten()
        .map(|o| Entry {
            label: o.name.clone(),
            detail: String::new(),
            target: Target::Open(o.open.clone()),
        })
        .collect()
}

fn layouts(all: BTreeMap<String, Composition>) -> Vec<Entry> {
    all.into_iter()
        .map(|(name, c)| Entry {
            detail: c.summary(),
            target: Target::Layout(name.clone()),
            label: name,
        })
        .collect()
}

fn profiles(app: &App) -> Vec<Entry> {
    let mut v: Vec<Entry> = app
        .config
        .profiles
        .keys()
        .map(|name| Entry {
            label: config::profile_label(name).to_owned(),
            detail: tr("Profil").to_owned(),
            target: Target::Open(Open {
                profile: Some(name.clone()),
                ..Open::default()
            }),
        })
        .collect();
    for id in app.plugins.offers.keys() {
        v.extend(offers(app, id));
    }
    v
}

fn palette(app: &App) -> Vec<Entry> {
    let key = |b: Bound| app.keymap.label(&b).unwrap_or_default();
    let mut v: Vec<Entry> = ACTIONS
        .iter()
        .filter(|(a, ..)| *a != Action::Palette)
        .map(|(a, _, label)| Entry {
            label: tr(label).to_owned(),
            detail: key(Bound::Action(*a)),
            target: Target::Action(*a),
        })
        .collect();
    let actions = app.plugins.actions();
    v.splice(
        0..0,
        actions.into_iter().map(|(p, a, label, _)| Entry {
            label,
            detail: key(Bound::Plugin(p.clone(), a.clone())),
            target: Target::Plugin(p, a),
        }),
    );
    v.extend(profiles(app));
    v
}

impl App {
    fn show_picker(&mut self, w: window::Id, p: Picker) -> Task<Message> {
        let form = p.kind.form();
        self.popup = None;
        if let Some(win) = self.windows.get_mut(&w) {
            win.menu = None;
            win.picker = Some(p);
        }
        iced::widget::operation::focus(if form { NAME } else { INPUT })
    }

    pub fn open_save_layout(&mut self, w: window::Id) -> Task<Message> {
        let mut p = Picker::new(Kind::NewLayout, None, Vec::new());
        p.query = self
            .windows
            .get(&w)
            .and_then(|w| w.layout.clone())
            .unwrap_or_default();
        // Les noms déjà pris, pour prévenir de ce qui sera remplacé.
        match composition::load() {
            Ok(all) => p.entries = layouts(all),
            Err(e) => p.error = Some(e),
        }
        self.show_picker(w, p)
            .chain(iced::widget::operation::select_all(NAME))
    }

    pub fn open_layouts(&mut self, w: window::Id) -> Task<Message> {
        let mut p = Picker::new(Kind::Layouts, None, Vec::new());
        match composition::load() {
            Ok(all) => p.entries = layouts(all),
            Err(e) => p.error = Some(e),
        }
        self.show_picker(w, p)
    }

    /// Enregistre la composition de la fenêtre sous le nom tapé.
    fn save_layout(&mut self, w: window::Id, name: String) -> Task<Message> {
        let saved = self
            .composition(w)
            .ok_or_else(|| tr("aucun terminal ouvert").to_owned())
            .and_then(|c| composition::store(&name, c));
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        match saved {
            Ok(()) => {
                win.picker = None;
                win.layout = Some(name.clone());
                self.notice(
                    w,
                    hyprdesk_i18n::tr!("Composition « {n} » enregistrée", n = name),
                )
            }
            Err(e) => {
                if let Some(p) = &mut win.picker {
                    p.error = Some(e);
                }
                Task::none()
            }
        }
    }

    fn ask_offers(&self, only: Option<&str>) {
        for id in self.plugins.having(|m| m.profiles) {
            if only.is_none_or(|o| o == id) {
                self.plugins.send(&id, Event::Profiles);
            }
        }
    }

    pub fn open_palette(&mut self, w: window::Id) -> Task<Message> {
        self.ask_offers(None);
        let p = Picker::new(Kind::Palette, self.focused_term(w), palette(self));
        self.show_picker(w, p)
    }

    pub fn open_profiles(&mut self, w: window::Id) -> Task<Message> {
        self.ask_offers(None);
        let p = Picker::new(Kind::Profiles, self.focused_term(w), profiles(self));
        self.show_picker(w, p)
    }

    pub fn open_offers(&mut self, w: window::Id, plugin: &str) -> Task<Message> {
        // La liste d'avant ne vaut plus : une session peut avoir fini.
        self.plugins.offers.remove(plugin);
        self.ask_offers(Some(plugin));
        let mut p = Picker::new(
            Kind::Offers(plugin.to_owned()),
            self.focused_term(w),
            Vec::new(),
        );
        p.loading = true;
        p.title = self
            .plugins
            .registry
            .running()
            .iter()
            .find(|f| f.id == plugin)
            .and_then(|f| Some(f.manifest.as_ref().ok()?.name.clone()));
        self.show_picker(w, p)
    }

    /// Un plugin vient de rendre ses profils : les sélecteurs ouverts les
    /// montrent, l'entrée choisie le reste.
    pub fn refresh_picker(&mut self) -> Task<Message> {
        let ids: Vec<window::Id> = self
            .windows
            .iter()
            .filter(|(_, w)| w.picker.is_some())
            .map(|(id, _)| *id)
            .collect();
        for w in ids {
            let Some(kind) = self.windows[&w].picker.as_ref().map(|p| p.kind.clone()) else {
                continue;
            };
            let entries = match &kind {
                Kind::Palette => palette(self),
                Kind::Profiles => profiles(self),
                Kind::Offers(p) if self.plugins.offers.contains_key(p) => offers(self, p),
                _ => continue,
            };
            let p = self
                .windows
                .get_mut(&w)
                .and_then(|w| w.picker.as_mut())
                .expect("sélecteur");
            let chosen = p.shown().get(p.selected).map(|e| (*e).clone());
            p.entries = entries;
            p.loading = false;
            p.selected = chosen
                .and_then(|c| p.shown().iter().position(|e| **e == c))
                .unwrap_or(0);
        }
        Task::none()
    }

    /// Remplit un mot de passe : l'entrée dite, sinon celle que
    /// l'utilisateur choisit.
    pub fn fill_secret(&mut self, id: TermId, entry: Option<String>) -> Task<Message> {
        if let Some(entry) = entry {
            return Task::perform(secrets::read(entry), move |r| Message::Secret(id, r));
        }
        let Some((w, ..)) = self.locate(id) else {
            return Task::none();
        };
        let mut p = Picker::new(Kind::Secrets, Some(id), Vec::new());
        p.loading = true;
        Task::batch([
            self.show_picker(w, p),
            Task::perform(secrets::entries(), move |r| {
                Message::Picker(w, Pick::Entries(r))
            }),
        ])
    }

    pub fn picker(&mut self, w: window::Id, m: Pick) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        let Some(p) = &mut win.picker else {
            return Task::none();
        };
        match m {
            Pick::Query(q) => {
                p.query = q;
                p.selected = 0;
                p.forgetting = None;
            }
            Pick::Secret(s) => p.secret = s,
            Pick::Up | Pick::Down if p.kind.form() => {
                return iced::widget::operation::focus_next();
            }
            Pick::Up => {
                let n = p.shown().len().max(1);
                p.selected = (p.selected + n - 1) % n;
            }
            Pick::Down => {
                let n = p.shown().len().max(1);
                p.selected = (p.selected + 1) % n;
            }
            Pick::Close => win.picker = None,
            Pick::Entries(Ok(names)) => {
                p.loading = false;
                p.entries = names
                    .into_iter()
                    .map(|n| Entry {
                        label: n.clone(),
                        detail: String::new(),
                        target: Target::Secret(n),
                    })
                    .chain([Entry {
                        label: tr("Enregistrer un mot de passe…").to_owned(),
                        detail: String::new(),
                        target: Target::NewSecret,
                    }])
                    .collect();
            }
            Pick::Entries(Err(e)) => {
                p.loading = false;
                p.error = Some(e);
            }
            Pick::Stored(Ok(())) => {
                let term = p.term;
                win.picker = None;
                if let Some(id) = term {
                    return self.fill_secret(id, None);
                }
            }
            Pick::Stored(Err(e)) => {
                p.loading = false;
                p.error = Some(e);
            }
            Pick::Forget(name) if p.forgetting.as_ref() != Some(&name) => {
                p.forgetting = Some(name);
            }
            Pick::Forget(name) => {
                p.forgetting = None;
                match composition::forget(&name) {
                    Ok(()) => p.entries.retain(|e| e.label != name),
                    Err(e) => p.error = Some(e),
                }
                p.selected = p.selected.min(p.shown().len().saturating_sub(1));
            }
            Pick::Accept(None, _) if p.kind == Kind::NewLayout => {
                let name = p.query.trim().to_owned();
                if name.is_empty() {
                    return iced::widget::operation::focus(NAME);
                }
                return self.save_layout(w, name);
            }
            Pick::Accept(None, _) if p.kind == Kind::NewSecret => {
                let name = p.query.trim().to_owned();
                if name.is_empty() || name == secrets::REMOTE || p.loading {
                    return iced::widget::operation::focus(NAME);
                }
                if p.secret.is_empty() {
                    return iced::widget::operation::focus(SECRET);
                }
                p.loading = true;
                p.error = None;
                let secret = Secret::new(std::mem::take(&mut p.secret));
                return Task::perform(secrets::store(name, secret), move |r| {
                    Message::Picker(w, Pick::Stored(r))
                });
            }
            Pick::Accept(i, split) => {
                let split = split || (i.is_some() && crate::app::shift());
                let i = i.unwrap_or(p.selected);
                let Some(target) = p.shown().get(i).map(|e| e.target.clone()) else {
                    return Task::none();
                };
                let term = p.term;
                win.picker = None;
                return match target {
                    Target::Action(a) => self.act(w, a),
                    Target::Plugin(p, a) => self.plugin_action(w, &p, &a),
                    Target::Open(o) => {
                        let r = self.open_request(&o);
                        if split {
                            self.split(w, None, &r)
                        } else {
                            self.add_tab(w, &r)
                        }
                    }
                    Target::Secret(entry) => match term {
                        Some(id) => self.fill_secret(id, Some(entry)),
                        None => Task::none(),
                    },
                    Target::Layout(name) => {
                        let into = split.then_some(w);
                        self.open_layout(&name, into, &Request::default())
                    }
                    Target::NewSecret => {
                        let p = Picker::new(Kind::NewSecret, term, Vec::new());
                        self.show_picker(w, p)
                    }
                };
            }
        }
        Task::none()
    }
}

/// Le bouton qui supprime une composition : « × », puis « Supprimer ? ».
fn forget<'a>(c: Chrome, chosen: bool, asked: bool, m: Message) -> Element<'a, Message> {
    let label = if asked { tr("Supprimer ?") } else { "×" };
    button(text(label).size(12))
        .padding(Padding::from([1, 6]))
        .on_press(m)
        .style(move |_, s| {
            let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: (asked || hover).then(|| c.danger.into()),
                text_color: if asked || hover || chosen {
                    c.accent_fg
                } else {
                    c.muted
                },
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
        .into()
}

pub fn view<'a>(c: Chrome, w: window::Id, p: &'a Picker, height: f32) -> Element<'a, Message> {
    let msg = move |m: Pick| Message::Picker(w, m);
    let title = match &p.kind {
        Kind::Palette => tr("Palette de commandes"),
        Kind::Profiles => tr("Ouvrir avec un profil"),
        Kind::Offers(_) => p.title.as_deref().unwrap_or(tr("Ouvrir")),
        Kind::Secrets => tr("Remplir un mot de passe du trousseau"),
        Kind::NewSecret => tr("Ranger un mot de passe dans le trousseau"),
        Kind::Layouts => tr("Ouvrir une composition"),
        Kind::NewLayout => tr("Enregistrer la composition de la fenêtre"),
    };
    let form = p.kind.form();
    let mut col = column![
        text(title).size(13).color(c.muted),
        text_input(if form { tr("Nom") } else { tr("Filtrer") }, &p.query)
            .id(if form { NAME } else { INPUT })
            .on_input(move |q| msg(Pick::Query(q)))
            .size(14)
            .padding(Padding::from([7, 10]))
            .style(move |_, _| crate::ui::input(c)),
    ]
    .spacing(8);
    if p.kind == Kind::NewSecret {
        col = col.push(
            text_input(tr("Mot de passe"), &p.secret)
                .id(SECRET)
                .secure(true)
                .on_input(move |q| msg(Pick::Secret(q)))
                .size(14)
                .padding(Padding::from([7, 10]))
                .style(move |_, _| crate::ui::input(c)),
        );
    }
    let shown = p.shown();
    let rows = (((height - 150.0) / 28.0) as usize).clamp(3, ROWS);
    let first = (p.selected + 1)
        .saturating_sub(rows)
        .min(shown.len().saturating_sub(rows));
    let mut list = column![];
    for (i, e) in shown.iter().enumerate().skip(first).take(rows) {
        let chosen = i == p.selected;
        let mut line = row![
            container(text(e.label.clone()).size(13).wrapping(Wrapping::None))
                .width(Length::Fill)
                .clip(true),
            text(e.detail.clone())
                .size(12)
                .color(if chosen { c.accent_fg } else { c.muted }),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Target::Layout(name) = &e.target {
            line = line.push(forget(c, chosen, p.forgetting.as_ref() == Some(name), {
                msg(Pick::Forget(name.clone()))
            }));
        }
        list = list.push(
            button(container(line).center_y(Length::Fill))
                .width(Length::Fill)
                .height(28)
                .padding(Padding::from([0, 10]))
                .on_press(msg(Pick::Accept(Some(i), false)))
                .style(move |_, s| {
                    let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: if chosen {
                            Some(c.accent.into())
                        } else {
                            hover.then(|| c.hover.into())
                        },
                        text_color: if chosen { c.accent_fg } else { c.fg },
                        border: Border {
                            radius: 5.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
        );
    }
    if !form {
        col = col.push(list);
    }
    let note = if let Some(e) = &p.error {
        text(e.clone()).color(c.danger)
    } else if p.loading {
        text(tr("Un instant…")).color(c.muted)
    } else if p.kind == Kind::NewLayout {
        if p.entries.iter().any(|e| e.label == p.query.trim()) {
            text(tr(
                "Entrée : remplacer celle qui porte ce nom · Échap : annuler",
            ))
            .color(c.accent)
        } else {
            text(tr("Entrée : enregistrer · Échap : annuler")).color(c.muted)
        }
    } else if form {
        text(tr(
            "Tab : champ suivant · Entrée : ranger · Échap : annuler",
        ))
        .color(c.muted)
    } else if p.kind == Kind::Layouts && p.entries.is_empty() {
        text(tr(
            "Aucune composition : ≡ › Enregistrer la composition en garde une",
        ))
        .color(c.muted)
    } else if shown.is_empty() {
        text(tr("Rien à proposer")).color(c.muted)
    } else if p.kind == Kind::Layouts {
        text(tr(
            "Entrée : dans une fenêtre · Maj+Entrée : en onglets ici",
        ))
        .color(c.muted)
    } else if p.splits() {
        text(tr("Entrée : dans un onglet · Maj+Entrée : dans un panneau")).color(c.muted)
    } else {
        text(tr("Entrée : choisir · Échap : fermer")).color(c.muted)
    };
    let count = if shown.len() > rows {
        format!("{}/{}", p.selected + 1, shown.len())
    } else {
        String::new()
    };
    col = col.push(
        row![
            container(note.size(12)).width(Length::Fill),
            text(count).size(12).color(c.muted)
        ]
        .spacing(8),
    );
    let card = container(col)
        .width(520)
        .padding(14)
        .style(move |_| crate::ui::card(c));
    opaque(
        iced::widget::mouse_area(
            container(column![Space::new().height(24), opaque(card)])
                .center_x(Length::Fill)
                .height(Length::Fill)
                .padding(Padding::from([0, 12]))
                .style(|_| container::Style {
                    background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.35).into()),
                    ..Default::default()
                }),
        )
        .on_press(msg(Pick::Close)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtre_par_mots() {
        let e = |l: &str| Entry {
            label: l.into(),
            detail: String::new(),
            target: Target::NewSecret,
        };
        let mut p = Picker::new(
            Kind::Palette,
            None,
            vec![e("Nouvel onglet"), e("Fermer l'onglet"), e("Plein écran")],
        );
        assert_eq!(p.shown().len(), 3);
        p.query = "ONGLET fer".into();
        assert_eq!(p.shown()[0].label, "Fermer l'onglet");
        assert_eq!(p.shown().len(), 1);
        p.query = "rien".into();
        assert!(p.shown().is_empty());
    }
}
