//! Fenêtre des préférences (MLG-453) : profils, comportement, raccourcis,
//! plugins, mots de passe. Elle se construit d'après le schéma des réglages
//! ([`config::GLOBAL`], [`config::PROFILE`]) ; chaque changement s'écrit dans
//! `settings.lua` et vaut aussitôt, dans tous les terminaux.

use crate::app::{App, Chrome, Message};
use crate::config::{self, Key, Kind, Origin, Setting};
use crate::secrets::{self, Secret};
use crate::shortcuts::{ACTIONS, Bound, Combo};
use hyprdesk_i18n::tr;
use hyprterm_plugin::registry::Found;
use iced::widget::{
    Space, button, column, container, pick_list, row, scrollable, text, text_input, toggler,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, Size, Task, event, window};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Profiles,
    Behavior,
    Shortcuts,
    Plugins,
    Secrets,
}

pub const SECTIONS: &[(Section, &str)] = &[
    (Section::Profiles, "Profils"),
    (Section::Behavior, "Comportement"),
    (Section::Shortcuts, "Raccourcis"),
    (Section::Plugins, "Plugins"),
    (Section::Secrets, "Mots de passe"),
];

pub struct Prefs {
    pub window: window::Id,
    pub section: Section,
    /// Profil montré.
    profile: String,
    /// Textes en cours de saisie, par réglage : gardés tels quels même quand
    /// ils ne valent pas encore.
    drafts: HashMap<String, String>,
    /// Raccourci qu'on enregistre (nom de l'action).
    pub recording: Option<String>,
    error: Option<String>,
    new_profile: String,
    /// Polices à chasse fixe installées.
    fonts: Vec<String>,
    entries: Option<Result<Vec<String>, String>>,
    secret_name: String,
    secret: String,
    remote: String,
}

#[derive(Debug, Clone)]
pub enum Pref {
    Section(Section),
    Profile(String),
    Set(Setting, Value),
    /// Texte tapé : appliqué dès qu'il a une valeur.
    Draft(Setting, Option<Kind>, String),
    Unset(Setting),
    Record(Option<String>),
    Recorded(Combo),
    Plugin(String, bool, bool),
    NewProfile(String),
    AddProfile,
    RemoveProfile,
    OpenFolder(bool),
    Fonts(Vec<String>),
    Entries(Result<Vec<String>, String>),
    SecretName(String),
    Secret(String),
    Remote(String),
    Store,
    StoreRemote,
    Forget(String),
    Stored(Result<(), String>),
}

impl App {
    pub fn open_prefs(&mut self) -> Task<Message> {
        if let Some(p) = &self.prefs {
            return window::gain_focus(p.window);
        }
        let mut settings = crate::app::window_settings(false);
        settings.size = Size::new(820.0, 620.0);
        // Taille fixe : Hyprland la laisse flotter au lieu de la ranger en
        // mosaïque.
        settings.min_size = Some(settings.size);
        settings.resizable = false;
        let (id, opened) = window::open(settings);
        let profile = self
            .last
            .and_then(|w| self.focused_term(w))
            .and_then(|t| self.terms.get(&t))
            .map_or(self.config.default_profile.as_str(), |t| &t.profile);
        self.prefs = Some(Prefs {
            window: id,
            section: Section::Profiles,
            profile: self.config.profile(Some(profile)).name.clone(),
            drafts: HashMap::new(),
            recording: None,
            error: None,
            new_profile: String::new(),
            fonts: Vec::new(),
            entries: None,
            secret_name: String::new(),
            secret: String::new(),
            remote: String::new(),
        });
        Task::batch([
            opened.discard(),
            Task::perform(fonts(), |f| Message::Prefs(Pref::Fonts(f))),
        ])
    }

    pub fn pref(&mut self, m: Pref) -> Task<Message> {
        let Some(p) = &mut self.prefs else {
            return Task::none();
        };
        p.error = None;
        let read = || Task::perform(secrets::entries(), |r| Message::Prefs(Pref::Entries(r)));
        match m {
            Pref::Section(s) => {
                p.section = s;
                p.recording = None;
                p.drafts.clear();
                if s == Section::Secrets {
                    return read();
                }
            }
            Pref::Profile(name) => {
                p.profile = name;
                p.drafts.clear();
            }
            Pref::Set(s, v) => {
                p.drafts.remove(&format!("{s:?}"));
                self.store.set(&s, v);
                self.save_settings();
            }
            Pref::Draft(s, kind, t) => {
                let value = config::parse_value(kind, &t);
                p.drafts.insert(format!("{s:?}"), t);
                if let Ok(v) = value {
                    self.store.set(&s, v);
                    self.save_settings();
                }
            }
            Pref::Unset(s) => {
                p.drafts.remove(&format!("{s:?}"));
                self.store.unset(&s);
                self.save_settings();
            }
            Pref::Record(action) => p.recording = action,
            Pref::Recorded(combo) => {
                let Some(name) = p.recording.take() else {
                    return Task::none();
                };
                let taken = self.keymap.taken(&combo).filter(|b| bound_name(b) != name);
                if let Some(b) = taken {
                    let other = bound_label(self, &b);
                    let p = self.prefs.as_mut().expect("préférences");
                    p.error = Some(hyprdesk_i18n::tr!(
                        "{k} sert déjà à « {a} »",
                        k = combo.label(),
                        a = other
                    ));
                    return Task::none();
                }
                self.store
                    .set(&Setting::Shortcut(name), json!([combo.text()]));
                self.save_settings();
            }
            Pref::Plugin(id, builtin, on) => {
                let options = self.config.plugins.clone();
                self.plugins.set_enabled(&id, builtin, on, &options);
                self.configure();
            }
            Pref::NewProfile(n) => p.new_profile = n,
            Pref::AddProfile => {
                let name = p.new_profile.trim().to_owned();
                if name.is_empty() || name.contains(['\0', '\n']) {
                    return Task::none();
                }
                if self.config.profiles.contains_key(&name) {
                    p.error = Some(tr("Ce profil existe déjà").into());
                    return Task::none();
                }
                let from = std::mem::replace(&mut p.profile, name.clone());
                p.new_profile.clear();
                p.drafts.clear();
                self.store.add_profile(&name, Some(&from));
                self.save_settings();
            }
            Pref::RemoveProfile => {
                let name = p.profile.clone();
                if self.store.remove_profile(&name) {
                    p.profile = config::DEFAULT.into();
                    p.drafts.clear();
                    self.save_settings();
                } else {
                    p.error =
                        Some(tr("Ce profil est écrit dans hyprterm.lua : il s'y retire").into());
                }
            }
            Pref::OpenFolder(plugins) => {
                if let Some(d) = config::dir() {
                    let d = if plugins { d.join("plugins") } else { d };
                    match std::fs::create_dir_all(&d) {
                        Ok(()) => return self.update(Message::ShowPath(d)),
                        Err(e) => p.error = Some(e.to_string()),
                    }
                }
            }
            Pref::Fonts(f) => p.fonts = f,
            Pref::Entries(r) => p.entries = Some(r),
            Pref::SecretName(n) => p.secret_name = n,
            Pref::Secret(s) => p.secret = s,
            Pref::Remote(s) => p.remote = s,
            Pref::Store => {
                let name = p.secret_name.trim().to_owned();
                if name.is_empty() || name == secrets::REMOTE || p.secret.is_empty() {
                    return Task::none();
                }
                p.secret_name.clear();
                let s = Secret::new(std::mem::take(&mut p.secret));
                return Task::perform(secrets::store(name, s), |r| Message::Prefs(Pref::Stored(r)));
            }
            Pref::StoreRemote => {
                if p.remote.is_empty() {
                    return Task::none();
                }
                let s = Secret::new(std::mem::take(&mut p.remote));
                return Task::perform(secrets::store(secrets::REMOTE.into(), s), |r| {
                    Message::Prefs(Pref::Stored(r))
                });
            }
            Pref::Forget(name) => {
                return Task::perform(secrets::forget(name), |r| Message::Prefs(Pref::Stored(r)));
            }
            Pref::Stored(Ok(())) => return read(),
            Pref::Stored(Err(e)) => p.error = Some(e),
        }
        Task::none()
    }
}

/// Polices à chasse fixe du système, par fontconfig.
async fn fonts() -> Vec<String> {
    tokio::task::spawn_blocking(|| {
        let out = std::process::Command::new("fc-list")
            .args([":spacing=100", "family"])
            .stdin(std::process::Stdio::null())
            .output();
        let text = out.map(|o| o.stdout).unwrap_or_default();
        let mut v: Vec<String> = String::from_utf8_lossy(&text)
            .lines()
            .filter_map(|l| l.split(',').next())
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect();
        if !v.is_empty() {
            v.push(crate::app::DEFAULT_FONT.into());
        }
        v.sort_by_key(|f| f.to_lowercase());
        v.dedup();
        v
    })
    .await
    .unwrap_or_default()
}

/// Touches vues pendant l'enregistrement d'un raccourci.
pub fn record(e: iced::Event, _: event::Status, _: window::Id) -> Option<Message> {
    use iced::keyboard::{self, Key as K, key::Named};
    let iced::Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        physical_key,
        modifiers,
        ..
    }) = e
    else {
        return None;
    };
    if key == K::Named(Named::Escape) && modifiers.is_empty() {
        return Some(Message::Prefs(Pref::Record(None)));
    }
    Combo::pressed(&key, physical_key, modifiers).map(|c| Message::Prefs(Pref::Recorded(c)))
}

fn bound_name(b: &Bound) -> String {
    match b {
        Bound::Action(a) => a.name().unwrap_or_default().to_owned(),
        Bound::Plugin(p, a) => format!("{p}.{a}"),
    }
}

fn bound_label(app: &App, b: &Bound) -> String {
    match b {
        Bound::Action(a) => ACTIONS
            .iter()
            .find(|(x, ..)| x == a)
            .map(|(_, _, l)| tr(l).to_owned())
            .unwrap_or_default(),
        Bound::Plugin(p, a) => app
            .plugins
            .actions()
            .into_iter()
            .find(|(x, y, ..)| x == p && y == a)
            .map(|(_, _, l, _)| l)
            .unwrap_or_default(),
    }
}

/// Profil dans une liste déroulante : le nom montré n'est pas toujours celui
/// des réglages.
#[derive(Debug, Clone, PartialEq)]
struct Named(String);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(config::profile_label(&self.0))
    }
}

fn msg(p: Pref) -> Message {
    Message::Prefs(p)
}

pub fn view<'a>(app: &'a App, p: &'a Prefs) -> Element<'a, Message> {
    let c = app.chrome;
    let mut side = column![].spacing(2).width(170).padding(10);
    for (s, label) in SECTIONS {
        let on = *s == p.section;
        side = side.push(
            button(text(tr(label)).size(14))
                .width(Length::Fill)
                .padding(Padding::from([8, 12]))
                .on_press(msg(Pref::Section(*s)))
                .style(move |_, st| flat(c, st, on)),
        );
    }
    side = side.push(Space::new().height(Length::Fill)).push(
        button(text(tr("Ouvrir le dossier des réglages")).size(12))
            .padding(Padding::from([6, 8]))
            .on_press(msg(Pref::OpenFolder(false)))
            .style(move |_, st| flat(c, st, false)),
    );
    let mut body = column![].spacing(10).padding(Padding::from([16, 22]));
    for e in p.error.iter().chain(&app.config_errors) {
        body = body.push(text(e.clone()).size(13).color(c.danger));
    }
    for e in &app.keymap.errors {
        body = body.push(text(e.clone()).size(13).color(c.danger));
    }
    body = match p.section {
        Section::Profiles => profiles(app, p, body),
        Section::Behavior => {
            for k in config::GLOBAL {
                body = body.push(setting(app, p, Setting::Global(k.name.into()), k));
            }
            body.push(note(
                c,
                tr(
                    "Commande à distance : « hyprterm @ » agit sur cette fenêtre depuis un script, ou depuis LYRA.",
                ),
            ))
        }
        Section::Shortcuts => shortcuts(app, p, body),
        Section::Plugins => plugins(app, p, body),
        Section::Secrets => passwords(app, p, body),
    };
    let sheet = container(
        scrollable(container(body).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .style(move |_| container::Style {
        background: Some(c.tab_active.into()),
        ..Default::default()
    });
    let bar = iced::widget::mouse_area(
        container(
            row![
                text(tr("Préférences")).size(14).width(Length::Fill),
                button(text("×").size(16).line_height(1.0))
                    .padding(Padding::from([4, 10]))
                    .on_press(Message::CloseRequested(p.window))
                    .style(move |_, st| flat(c, st, false)),
            ]
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([4, 8]).left(14)),
    )
    .on_press(Message::Drag(p.window));
    container(column![bar, row![side, sheet]])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(c.bar.into()),
            text_color: Some(c.fg),
            ..Default::default()
        })
        .into()
}

type Body<'a> = iced::widget::Column<'a, Message>;

fn profiles<'a>(app: &'a App, p: &'a Prefs, mut body: Body<'a>) -> Body<'a> {
    let c = app.chrome;
    let names: Vec<Named> = app.config.profiles.keys().cloned().map(Named).collect();
    body = body.push(
        row![
            drop_down(c, names, Some(Named(p.profile.clone())), |n| msg(
                Pref::Profile(n.0)
            ))
            .width(200),
            Space::new().width(Length::Fill),
            field(c, tr("Nom du nouveau profil"), &p.new_profile)
                .on_input(|n| msg(Pref::NewProfile(n)))
                .on_submit(msg(Pref::AddProfile))
                .width(190),
            small(c, tr("Ajouter"), Some(Pref::AddProfile)),
            small(
                c,
                tr("Supprimer"),
                (p.profile != config::DEFAULT).then_some(Pref::RemoveProfile)
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    body = body.push(note(
        c,
        if p.profile == config::DEFAULT {
            tr("Les autres profils reprennent d'ici ce qu'ils ne disent pas.")
        } else {
            tr("Ce qui n'est pas réglé ici vient du profil par défaut.")
        },
    ));
    for k in config::PROFILE {
        body = body.push(setting(
            app,
            p,
            Setting::Profile(p.profile.clone(), k.name.into()),
            k,
        ));
    }
    body
}

/// Une ligne : libellé, commande, retour à la valeur de départ.
fn setting<'a>(app: &'a App, p: &'a Prefs, s: Setting, k: &'static Key) -> Element<'a, Message> {
    let c = app.chrome;
    let v = app.store.get(&s).unwrap_or(Value::Null);
    let draft = p.drafts.get(&format!("{s:?}"));
    let control: Element<'a, Message> = match k.kind {
        Kind::Bool => {
            let set = s.clone();
            switch(c, v == true, move |on| {
                msg(Pref::Set(set.clone(), json!(on)))
            })
        }
        Kind::Choice(list) => {
            let mut r = row![].spacing(4);
            for (value, label) in list {
                let on = v == *value;
                r = r.push(
                    button(text(tr(label)).size(13))
                        .padding(Padding::from([6, 10]))
                        .on_press(msg(Pref::Set(s.clone(), json!(value))))
                        .style(move |_, st| flat(c, st, on)),
                );
            }
            r.into()
        }
        Kind::Number(min, max, step) => {
            let n = v.as_f64().unwrap_or(min);
            let to = |n: f64| {
                let n = config::number(n.clamp(min, max));
                Some(Pref::Set(s.clone(), n))
            };
            // Taille 0 : celle du thème.
            let themed = k.name == "size" && n == 0.0;
            let n = if themed {
                crate::app::DEFAULT_SIZE.into()
            } else {
                n
            };
            let shown = draft
                .cloned()
                .unwrap_or_else(|| if themed { String::new() } else { v.to_string() });
            let (set, kind) = (s.clone(), k.kind);
            row![
                small(c, "−", to(n - step)),
                field(c, if themed { tr("thème") } else { "" }, &shown)
                    .on_input(move |t| msg(Pref::Draft(set.clone(), Some(kind), t)))
                    .align_x(Alignment::Center)
                    .width(76),
                small(c, "+", to(n + step)),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into()
        }
        Kind::Text if k.name == "default_profile" => {
            let names: Vec<Named> = app.config.profiles.keys().cloned().map(Named).collect();
            let set = s.clone();
            drop_down(
                c,
                names,
                Some(Named(app.config.default_profile.clone())),
                move |n| msg(Pref::Set(set.clone(), json!(n.0))),
            )
            .width(220)
            .into()
        }
        Kind::Text if k.name == "font" && !p.fonts.is_empty() => {
            let now = v
                .as_str()
                .filter(|f| !f.is_empty())
                .unwrap_or(crate::app::DEFAULT_FONT);
            let set = s.clone();
            drop_down(c, p.fonts.clone(), Some(now.to_owned()), move |f| {
                msg(Pref::Set(set.clone(), json!(f)))
            })
            .width(260)
            .into()
        }
        Kind::Text | Kind::Color | Kind::Command => {
            let shown = draft.cloned().unwrap_or_else(|| match &v {
                Value::String(s) => s.clone(),
                Value::Array(a) => config::join_words(
                    &a.iter()
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect::<Vec<_>>(),
                ),
                _ => String::new(),
            });
            let hint = match k.kind {
                Kind::Color => tr("celle du thème"),
                Kind::Command => tr("le shell"),
                _ => "",
            };
            let swatch = (k.kind == Kind::Color)
                .then(|| config::color(&shown))
                .flatten();
            let (set, kind) = (s.clone(), k.kind);
            let input = field(c, hint, &shown)
                .on_input(move |t| msg(Pref::Draft(set.clone(), Some(kind), t)))
                .width(if k.kind == Kind::Color { 130 } else { 260 });
            match swatch {
                Some(rgb) => row![
                    container(Space::new().width(20).height(20)).style(move |_| {
                        container::Style {
                            background: Some(
                                Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
                                    .into(),
                            ),
                            border: Border {
                                color: c.border,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    }),
                    input
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                None => input.into(),
            }
        }
    };
    let wrong = draft.is_some_and(|d| config::parse_value(Some(k.kind), d).is_err());
    let label = text(tr(k.label))
        .size(13)
        .color(if wrong { c.danger } else { c.fg });
    let origin = app.store.origin(&s);
    let back: Element<'a, Message> = match origin {
        Origin::Settings => small(c, "↺", Some(Pref::Unset(s))),
        Origin::File => text(config::USER_FILE).size(11).color(c.muted).into(),
        Origin::Default => Space::new().into(),
    };
    row![
        container(label).width(Length::Fill),
        control,
        container(back).width(74),
    ]
    .spacing(10)
    .height(34)
    .align_y(Alignment::Center)
    .into()
}

fn shortcuts<'a>(app: &'a App, p: &'a Prefs, mut body: Body<'a>) -> Body<'a> {
    let c = app.chrome;
    body = body.push(note(
        c,
        tr(
            "Ctrl+Maj+C et Ctrl+Maj+V copient et collent. Une combinaison retirée revient au programme du terminal.",
        ),
    ));
    let rows = ACTIONS.iter().map(|(a, ..)| Bound::Action(*a)).chain(
        app.plugins
            .actions()
            .into_iter()
            .map(|(p, a, ..)| Bound::Plugin(p, a)),
    );
    for b in rows {
        let name = bound_name(&b);
        let s = Setting::Shortcut(name.clone());
        let recording = p.recording.as_deref() == Some(name.as_str());
        let keys = app.keymap.label(&b);
        let shown: Element<'a, Message> = if recording {
            text(tr("Tapez la combinaison… (Échap : annuler)"))
                .size(13)
                .color(c.accent)
                .into()
        } else {
            text(keys.clone().unwrap_or_else(|| "—".into()))
                .size(13)
                .color(c.muted)
                .into()
        };
        let label = bound_label(app, &b);
        let back = match app.store.origin(&s) {
            Origin::Settings => small(c, "↺", Some(Pref::Unset(s.clone()))),
            _ => Space::new().into(),
        };
        body = body.push(
            row![
                container(text(label).size(13)).width(Length::Fill),
                shown,
                small(
                    c,
                    tr("Changer"),
                    Some(Pref::Record((!recording).then_some(name)))
                ),
                small(
                    c,
                    tr("Retirer"),
                    keys.is_some().then_some(Pref::Set(s, json!([])))
                ),
                container(back).width(34),
            ]
            .spacing(8)
            .height(32)
            .align_y(Alignment::Center),
        );
    }
    body
}

fn plugins<'a>(app: &'a App, p: &'a Prefs, mut body: Body<'a>) -> Body<'a> {
    let c = app.chrome;
    body = body.push(note(
        c,
        tr(
            "Un plugin est un fichier Lua. Chacun tourne à part, sans accès au disque ni au réseau, et ne peut que ce que ses permissions disent.",
        ),
    ));
    for f in &app.plugins.registry.plugins {
        // Remplacé par un plugin de l'utilisateur du même nom.
        if f.builtin()
            && app
                .plugins
                .registry
                .plugins
                .iter()
                .any(|o| !o.builtin() && o.id == f.id && app.plugins.registry.enabled(o))
        {
            continue;
        }
        body = body.push(plugin(app, p, f));
    }
    body.push(small(
        c,
        tr("Ouvrir le dossier des plugins"),
        Some(Pref::OpenFolder(true)),
    ))
}

fn plugin<'a>(app: &'a App, p: &'a Prefs, f: &'a Found) -> Element<'a, Message> {
    let c = app.chrome;
    let on = app.plugins.registry.enabled(f);
    let (id, builtin) = (f.id.clone(), f.builtin());
    let m = match &f.manifest {
        Ok(m) => m,
        Err(e) => {
            return card(
                c,
                column![
                    text(f.id.as_str()).size(14),
                    text(e.as_str()).size(12).color(c.danger),
                ]
                .spacing(4),
            );
        }
    };
    let mut col = column![
        row![
            text(m.name.as_str()).size(14),
            text(if builtin { "" } else { tr("personnel") })
                .size(11)
                .color(c.muted),
            Space::new().width(Length::Fill),
            switch(c, on, move |v| msg(Pref::Plugin(id.clone(), builtin, v))),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text(m.description.as_str()).size(12).color(c.muted),
    ]
    .spacing(6);
    if !m.permissions.is_empty() {
        let l: Vec<&str> = m.permissions.iter().map(|p| tr(p.label())).collect();
        col = col.push(
            text(hyprdesk_i18n::tr!("Peut : {l}", l = l.join(" · ")))
                .size(12)
                .color(c.muted),
        );
    }
    if app.plugins.registry.wants_more(f) {
        col = col.push(
            row![
                text(tr("Ce plugin demande plus de permissions qu'avant."))
                    .size(12)
                    .color(c.danger),
                small(
                    c,
                    tr("Accorder"),
                    Some(Pref::Plugin(f.id.clone(), builtin, true))
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    if let Some(e) = app.plugins.errors.get(&f.id) {
        col = col.push(text(e.as_str()).size(12).color(c.danger));
    }
    if on {
        for (k, start) in &m.options {
            let s = Setting::Plugin(f.id.clone(), k.clone());
            let v = app.store.get(&s).unwrap_or_else(|| start.clone());
            let label = m.labels.get(k).map_or(k.as_str(), String::as_str);
            let set = s.clone();
            let control: Element<'a, Message> = match start {
                Value::Bool(_) => switch(c, v == true, move |on| {
                    msg(Pref::Set(set.clone(), json!(on)))
                }),
                Value::Number(_) => {
                    let shown = p
                        .drafts
                        .get(&format!("{s:?}"))
                        .cloned()
                        .unwrap_or_else(|| v.to_string());
                    field(c, "", &shown)
                        .on_input(move |t| {
                            let kind = Kind::Number(0.0, 1e9, 1.0);
                            msg(Pref::Draft(set.clone(), Some(kind), t))
                        })
                        .align_x(Alignment::Center)
                        .width(90)
                        .into()
                }
                Value::String(_) => field(c, "", v.as_str().unwrap_or_default())
                    .on_input(move |t| msg(Pref::Set(set.clone(), json!(t))))
                    .width(260)
                    .into(),
                // Une liste s'écrit dans hyprterm.lua.
                _ => text(config::USER_FILE).size(11).color(c.muted).into(),
            };
            col = col.push(
                row![container(text(label).size(13)).width(Length::Fill), control]
                    .spacing(10)
                    .align_y(Alignment::Center),
            );
        }
    }
    card(c, col)
}

fn passwords<'a>(app: &'a App, p: &'a Prefs, mut body: Body<'a>) -> Body<'a> {
    let c = app.chrome;
    body = body.push(note(
        c,
        tr(
            "Rangés dans le trousseau de la session, jamais dans les réglages. Ctrl+Maj+K les écrit quand un programme attend un mot de passe.",
        ),
    ));
    match &p.entries {
        None => body = body.push(note(c, tr("Un instant…"))),
        Some(Err(e)) => body = body.push(text(e.as_str()).size(13).color(c.danger)),
        Some(Ok(l)) => {
            if l.is_empty() {
                body = body.push(note(c, tr("Aucun mot de passe rangé.")));
            }
            for e in l {
                body = body.push(
                    row![
                        container(text(e.as_str()).size(13)).width(Length::Fill),
                        small(c, tr("Oublier"), Some(Pref::Forget(e.clone()))),
                    ]
                    .align_y(Alignment::Center),
                );
            }
        }
    }
    body = body.push(
        row![
            field(c, tr("Nom"), &p.secret_name)
                .on_input(|t| msg(Pref::SecretName(t)))
                .width(Length::Fill),
            field(c, tr("Mot de passe"), &p.secret)
                .secure(true)
                .on_input(|t| msg(Pref::Secret(t)))
                .on_submit(msg(Pref::Store))
                .width(Length::Fill),
            small(c, tr("Ranger"), Some(Pref::Store)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    if app.config.remote_control == config::Remote::Password {
        body = body.push(Space::new().height(10)).push(
            row![
                container(text(tr("Mot de passe de la commande à distance")).size(13))
                    .width(Length::Fill),
                field(c, "", &p.remote)
                    .secure(true)
                    .on_input(|t| msg(Pref::Remote(t)))
                    .on_submit(msg(Pref::StoreRemote))
                    .width(220),
                small(c, tr("Ranger"), Some(Pref::StoreRemote)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    body
}

fn note<'a>(c: Chrome, s: &'a str) -> Element<'a, Message> {
    text(s).size(12).color(c.muted).into()
}

fn card<'a>(c: Chrome, col: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    container(col)
        .width(Length::Fill)
        .padding(12)
        .style(move |_| container::Style {
            background: Some(c.bar.into()),
            border: Border {
                color: c.border,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn field<'a>(c: Chrome, hint: &str, v: &str) -> text_input::TextInput<'a, Message> {
    text_input(hint, v)
        .size(13)
        .padding(Padding::from([6, 8]))
        .style(move |_, _| crate::ui::input(c))
}

fn small<'a>(c: Chrome, label: &'a str, m: Option<Pref>) -> Element<'a, Message> {
    let enabled = m.is_some();
    button(text(label).size(13))
        .padding(Padding::from([6, 10]))
        .on_press_maybe(m.map(msg))
        .style(move |_, st| {
            let mut s = flat(c, st, false);
            s.border.color = c.border;
            s.border.width = 1.0;
            if !enabled {
                s.text_color = Color { a: 0.4, ..c.fg };
            }
            s
        })
        .into()
}

fn flat(c: Chrome, s: button::Status, on: bool) -> button::Style {
    let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: if on {
            Some(c.accent.into())
        } else {
            hover.then(|| c.hover.into())
        },
        text_color: if on { c.accent_fg } else { c.fg },
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn switch<'a>(c: Chrome, on: bool, f: impl Fn(bool) -> Message + 'a) -> Element<'a, Message> {
    toggler(on)
        .on_toggle(f)
        .size(20)
        .style(move |_, _| toggler::Style {
            background: if on { c.accent } else { c.hover }.into(),
            background_border_width: 1.0,
            background_border_color: if on { c.accent } else { c.border },
            foreground: if on { c.accent_fg } else { c.fg }.into(),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: None,
            border_radius: None,
            padding_ratio: 0.15,
        })
        .into()
}

fn drop_down<'a, T>(
    c: Chrome,
    options: Vec<T>,
    chosen: Option<T>,
    f: impl Fn(T) -> Message + 'a,
) -> pick_list::PickList<'a, T, Vec<T>, T, Message>
where
    T: ToString + PartialEq + Clone + 'a,
{
    pick_list(options, chosen, f)
        .text_size(13)
        .padding(Padding::from([6, 10]))
        .style(move |_, _| pick_list::Style {
            text_color: c.fg,
            placeholder_color: c.muted,
            handle_color: c.muted,
            background: c.hover.into(),
            border: Border {
                color: c.border,
                width: 1.0,
                radius: 6.0.into(),
            },
        })
        .menu_style(move |_| iced::overlay::menu::Style {
            background: c.menu.into(),
            border: Border {
                color: c.border,
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: c.fg,
            selected_text_color: c.accent_fg,
            selected_background: c.accent.into(),
            shadow: Default::default(),
        })
}
