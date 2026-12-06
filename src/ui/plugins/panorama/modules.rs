//! Réglages → Panorama → Modules (et Plugins → Modules) : les modules de
//! la bande du profil Raccourcis (ajouter, retirer), puis les réglages de
//! ceux qui en ont : Météo (ville), Hue (pont, appairage, pièces montrées),
//! Notes (commande, écran) et StreamDeck (ses touches).
//!
//! Logique des modules : `crate::panorama::modules`.

use crate::i18n::text;
use crate::panorama::modules::{self, hue, hue::Bridge, hue::Room, meteo, news, notes, streamdeck};
use iced::widget::{button, column, pick_list, row, text_input};
use iced::{Alignment, Element, Length, Task};

use super::super::super::{App, Msg as UiMsg, color};

/// Choix « Ajouter un module… » : un module pas encore dans la bande.
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleChoice {
    pub id: &'static str,
    pub label: String,
}

impl std::fmt::Display for ModuleChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

pub fn wrap(m: Msg) -> UiMsg {
    super::wrap(super::Msg::Module(m))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub hue_loaded: bool,
    pub bridge: Option<Bridge>,
    pub rooms: Vec<Room>,
    /// Ponts trouvés sur le réseau.
    pub found: Vec<String>,
    /// Adresse saisie à la main.
    pub ip: String,
    pub busy: bool,
    pub hue_status: Option<Result<String, String>>,
    /// Commande Notes en cours de saisie (aucune : celle de la config).
    pub notes_draft: Option<String>,
    pub notes_status: Option<String>,
    /// Ville Météo en cours de saisie (aucune : celle de la config) ; lieu
    /// vérifié ou erreur de lecture ; lecture en cours.
    pub meteo_draft: Option<String>,
    pub meteo_status: Option<Result<String, String>>,
    pub meteo_busy: bool,
    /// Actualités : adresse de flux en cours de saisie ; flux ajouté (ou
    /// raison du refus) ; lecture du flux saisi en cours.
    pub news_draft: String,
    pub news_status: Option<Result<String, String>>,
    pub news_busy: bool,
    /// Touche du Stream Deck en cours d'ajout (aucune : vide).
    pub streamdeck_draft: streamdeck::Key,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Module ajouté à la bande ou retiré.
    Toggle(String),
    HueLoaded(Option<Bridge>, Result<Vec<Room>, String>),
    HueDiscover,
    HueFound(Result<Vec<String>, String>),
    HueIp(String),
    HuePair(String),
    HuePaired(Result<Bridge, String>),
    HueForget,
    /// Pièce montrée (ou non) dans la tuile Hue.
    HueShow(String, bool),
    NotesDraft(String),
    NotesSubmit,
    NotesMonitor(String),
    NotesOpen,
    NotesOpened(Result<(), String>),
    /// Météo : ville saisie, enregistrée ; bulletin lu pour la ville
    /// enregistrée : (ville, bulletin ou erreur).
    MeteoDraft(String),
    MeteoSubmit,
    MeteoChecked(String, Result<meteo::Weather, String>),
    /// Actualités : adresse saisie ; ajout (le flux est lu d'abord) ; flux
    /// lu : (adresse, flux ou erreur) ; flux n° retiré ; flux par défaut.
    NewsDraft(String),
    NewsAdd,
    NewsChecked(String, Result<news::Feed, String>),
    NewsRemove(usize),
    NewsDefaults,
    /// Cast vers la zone vidéo (page du téléphone, récepteur YouTube).
    Cast(bool),
    /// Case « Ne pas relocaliser une vidéo PiP ou plein écran ici ».
    NoRelocate(bool),
    /// Stream Deck : un champ de la touche à ajouter (nom, icône, commande).
    DeckDraft(usize, String),
    /// Stream Deck : la touche saisie se pose en première case libre.
    DeckAdd,
    /// Stream Deck : une touche de la bibliothèque se pose en première case libre.
    DeckPreset(usize),
    /// Stream Deck : la case de la touche est libérée.
    DeckRemove(usize),
}

/// Pont enregistré et ses pièces.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| {
                let b = hue::load();
                let rooms = match &b {
                    Some(b) => hue::rooms(b),
                    None => Ok(Vec::new()),
                };
                (b, rooms)
            })
            .await
            .unwrap_or((None, Ok(Vec::new())))
        },
        |(b, r)| wrap(Msg::HueLoaded(b, r)),
    )
}

impl App {
    fn modules_state(&self) -> Option<&State> {
        self.panel.as_ref().map(|p| &p.panorama_modules)
    }

    /// Enregistre une option de module (`plugin_options.panorama`) : les
    /// Réglages comme le panneau des réglages du Panorama.
    pub(in crate::ui) fn module_option(
        &mut self,
        module: &str,
        key: &str,
        value: &str,
    ) -> Task<UiMsg> {
        let all = self
            .settings
            .plugin_options
            .clone()
            .unwrap_or_else(|| self.cfg.general.plugin_options.clone());
        self.settings.plugin_options = Some(modules::with_option(all, module, key, value));
        self.commit()
    }

    /// Pose une touche du Stream Deck en première case libre de son pavé ;
    /// pavé plein : rien.
    fn streamdeck_add(&mut self, k: streamdeck::Key) -> Task<UiMsg> {
        let mut keys = streamdeck::keys(&self.cfg);
        let Some(slot) = streamdeck::free(&keys) else {
            return Task::none();
        };
        streamdeck::put(&mut keys, slot, k.clone());
        let icon = (!k.icon.is_empty()).then(|| self.want_icon(&k.icon));
        let save = self.module_option(streamdeck::ID, streamdeck::KEYS, &streamdeck::encode(&keys));
        Task::batch([save, icon.unwrap_or_else(Task::none)])
    }

    pub(in crate::ui) fn panorama_modules_tab(&self) -> Element<'_, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let c = self.panorama_cfg();
        let current = c.design.modules();
        let mut col = column![
            text(
                "Le profil Raccourcis montre ces modules côte à côte, dans une bande qui défile \
                 de côté ; la tuile « + » de la bande les ajoute ou les retire aussi.",
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.section("Modules de la bande"),
        ]
        .spacing(10);
        // Les modules posés, dans l'ordre de la bande, puis « Ajouter un
        // module… » avec seulement ceux qui n'y sont pas.
        let label_of = |id: &str| {
            modules::CATALOGUE
                .iter()
                .find(|(m, _, _)| *m == id)
                .map_or_else(
                    || id.to_string(),
                    |(_, l, _)| crate::i18n::tr(l).to_string(),
                )
        };
        if current.is_empty() {
            col = col.push(
                text("Aucun module dans la bande.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(dim),
            );
        }
        for id in &current {
            let id = id.clone();
            col = col.push(
                row![
                    text(label_of(&id))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg)
                        .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([3, 8])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Toggle(id))),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let free: Vec<ModuleChoice> = modules::CATALOGUE
            .iter()
            .filter(|(id, _, _)| !current.iter().any(|m| m == id))
            .map(|(id, label, _)| ModuleChoice {
                id,
                label: crate::i18n::tr(label).to_string(),
            })
            .collect();
        if !free.is_empty() {
            col = col.push(
                pick_list(free, None::<ModuleChoice>, |c| {
                    wrap(Msg::Toggle(c.id.to_string()))
                })
                .font(self.font)
                .placeholder(crate::i18n::tr("Ajouter un module…"))
                .width(260),
            );
        }

        // Zone vidéo : cast depuis le téléphone (MLG-217, MLG-218).
        let cast = crate::panorama::cast::enabled(&self.cfg);
        col = col
            .push(self.section("Zone vidéo"))
            .push(
                row![
                    text("Recevoir depuis le téléphone (Partager, cast YouTube)")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg)
                        .width(Length::Fill),
                    self.toggle(cast)
                        .named(crate::i18n::tr(
                            "Recevoir depuis le téléphone (Partager, cast YouTube)",
                        ))
                        .on_toggle(|v| wrap(Msg::Cast(v))),
                ]
                .align_y(Alignment::Center),
            )
            .push(
                text(crate::tr!(
                    "Un petit serveur du réseau local (port {port}) : la tuile « Téléphone » de la \
                     zone vidéo montre le code à scanner ; les liens partagés depuis Disney+, HBO \
                     Max… s'y ouvrent, et l'application YouTube y voit « {name} » sous son icône cast.",
                    port = crate::panorama::cast::PORT,
                    name = crate::panorama::cast::device_name()
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        // Capture des vidéos PiP et plein écran dans le lecteur (MLG-557).
        let relocate = crate::panorama::capture::relocate(&self.cfg);
        col = col
            .push(
                row![
                    text("Ne pas relocaliser une vidéo PiP ou plein écran ici")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg)
                        .width(Length::Fill),
                    self.toggle(!relocate)
                        .named(crate::i18n::tr(
                            "Ne pas relocaliser une vidéo PiP ou plein écran ici",
                        ))
                        .on_toggle(|v| wrap(Msg::NoRelocate(v))),
                ]
                .align_y(Alignment::Center),
            )
            .push(
                text(
                    "Activé : une vidéo passée en Picture-in-Picture ou en plein écran dans un \
                     navigateur reste dans le navigateur, au lieu de venir dans le lecteur du \
                     Panorama. La même case est dans le lecteur.",
                )
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        if let Some(p) = cast.then(crate::panorama::cast::problem).flatten() {
            col = col.push(
                text(p)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn),
            );
        }

        // Météo : la ville du bulletin.
        let city = meteo::city(&self.cfg);
        col = col.push(self.section("Météo")).push(
            text(
                "La ville : un nom (« Paris, France »), un code postal, des coordonnées \
                 (« 45.76,4.83 »). Vide : la position déduite de l'adresse IP. Le bulletin vient \
                 de wttr.in, ou d'Open-Meteo quand wttr.in ne répond pas (avec une ville réglée), \
                 sans compte ni clé ; la tuile le relit toutes les quinze minutes, ou d'un appui.",
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        );
        let m = self.modules_state();
        let shown = m.and_then(|s| s.meteo_draft.clone()).unwrap_or(city);
        let busy = m.is_some_and(|s| s.meteo_busy);
        col = col.push(
            row![
                text_input("Paris", &shown)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(Length::Fill)
                    .on_input(|v| wrap(Msg::MeteoDraft(v)))
                    .on_submit(wrap(Msg::MeteoSubmit)),
                button(
                    text("Enregistrer")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 10])
                .on_press_maybe((!busy).then(|| wrap(Msg::MeteoSubmit))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        // Le lieu trouvé (ou la raison de l'échec) dit si la ville convient.
        if busy {
            col = col.push(
                text("Lecture…")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        if let Some(st) = m.and_then(|s| s.meteo_status.as_ref()) {
            let (msg, c) = match st {
                Ok(m) => (m.clone(), dim),
                Err(e) => (e.clone(), warn),
            };
            col = col.push(
                text(msg)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(c),
            );
        }

        // Actualités : les flux de la page de la zone centrale (MLG-558).
        col = col.push(self.section("Actualités")).push(
            text(
                "La seconde page de la zone centrale du Panorama (glisser le lecteur vidéo de \
                 côté, ou toucher ses points) : les derniers titres de ces flux RSS ou Atom, du \
                 plus récent au plus ancien, relus toutes les dix minutes ; un titre touché \
                 ouvre l'article dans le navigateur. Aussi module de la bande et de la zone \
                 d'accueil.",
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        );
        let feeds = news::feeds(&self.cfg);
        if feeds.is_empty() {
            col = col.push(
                text("Aucun flux.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(dim),
            );
        }
        for (i, url) in feeds.iter().enumerate() {
            col = col.push(
                row![
                    column![
                        text(news::host(url))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                        text(url.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(11.0))
                            .color(dim),
                    ]
                    .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([3, 8])
                        .style(button::secondary)
                        .on_press(wrap(Msg::NewsRemove(i))),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let m = self.modules_state();
        let draft = m.map(|s| s.news_draft.clone()).unwrap_or_default();
        let busy = m.is_some_and(|s| s.news_busy);
        let defaults = news::DEFAULT_FEEDS
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>();
        col = col.push(
            row![
                text_input("https://www.lemonde.fr/rss/une.xml", &draft)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(Length::Fill)
                    .on_input(|v| wrap(Msg::NewsDraft(v)))
                    .on_submit(wrap(Msg::NewsAdd)),
                button(
                    text("Ajouter")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 10])
                .on_press_maybe((!busy && !draft.trim().is_empty()).then(|| wrap(Msg::NewsAdd))),
                button(
                    text("Flux par défaut")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 10])
                .style(button::secondary)
                .on_press_maybe((feeds != defaults).then(|| wrap(Msg::NewsDefaults))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        if busy {
            col = col.push(
                text("Lecture…")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        if let Some(st) = m.and_then(|s| s.news_status.as_ref()) {
            let (msg, c) = match st {
                Ok(m) => (m.clone(), dim),
                Err(e) => (e.clone(), warn),
            };
            col = col.push(
                text(msg)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(c),
            );
        }

        // Hue
        col = col.push(self.section("Hue"));
        let Some(s) = self.modules_state().filter(|s| s.hue_loaded) else {
            return col
                .push(
                    text("Lecture…")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(dim),
                )
                .into();
        };
        match &s.bridge {
            Some(b) => {
                col = col.push(
                    row![
                        text(crate::tr!("Pont appairé : {ip}", ip = b.ip.clone()))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg)
                            .width(Length::Fill),
                        button(
                            text("Oublier ce pont")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press(wrap(Msg::HueForget)),
                    ]
                    .align_y(Alignment::Center),
                );
            }
            None => {
                col = col.push(
                    text(
                        "Appuyez sur le bouton rond du pont Hue, puis touchez « Appairer » dans les \
                         30 secondes.",
                    )
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
                );
                for ip in &s.found {
                    col = col.push(
                        row![
                            text(ip.clone())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(fg)
                                .width(Length::Fill),
                            button(
                                text("Appairer")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0))
                            )
                            .padding([4, 10])
                            .on_press_maybe((!s.busy).then(|| wrap(Msg::HuePair(ip.clone()))),),
                        ]
                        .align_y(Alignment::Center),
                    );
                }
                col = col.push(
                    row![
                        button(
                            text("Chercher le pont")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press_maybe((!s.busy).then(|| wrap(Msg::HueDiscover))),
                        text_input("192.168.1.20", &s.ip)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .padding(6)
                            .width(180)
                            .on_input(|v| wrap(Msg::HueIp(v)))
                            .on_submit(wrap(Msg::HuePair(s.ip.trim().to_string()))),
                        button(
                            text("Appairer cette adresse")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press_maybe(
                            (!s.busy && !s.ip.trim().is_empty())
                                .then(|| wrap(Msg::HuePair(s.ip.trim().to_string()))),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
        }
        if s.busy {
            col = col.push(
                text("…")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        if let Some(st) = &s.hue_status {
            let (msg, c) = match st {
                Ok(m) => (m.clone(), dim),
                Err(e) => (e.clone(), warn),
            };
            col = col.push(
                text(msg)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(c),
            );
        }
        if s.bridge.is_some() {
            col = col.push(
                text("Pièces montrées dans la tuile Hue du Panorama.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
            let hidden = hue::hidden(&self.cfg);
            for r in &s.rooms {
                let id = r.id.clone();
                col = col.push(
                    row![
                        text(r.name.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg)
                            .width(Length::Fill),
                        text(crate::tr!("{n} lampe(s)", n = r.lights.len()))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim),
                        self.toggle(!hidden.contains(&r.id))
                            .named(&r.name)
                            .on_toggle(move |v| wrap(Msg::HueShow(id.clone(), v))),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
        }

        // Notes
        let (command, monitor) = notes::options(&self.cfg);
        let shown = s.notes_draft.clone().unwrap_or(command);
        col = col.push(self.section("Notes")).push(
            text(
                "La commande lancée par la tuile Notes : un éditeur de texte, une application de \
                 notes, un script… Elle s'ouvre sur le workspace actif de l'écran choisi.",
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        );
        // La commande lancée : avancé (par défaut, un éditeur détecté).
        col = col.push(self.adv("Commande de la tuile Notes", || {
            row![
                text_input("gnome-text-editor", &shown)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(Length::Fill)
                    .on_input(|v| wrap(Msg::NotesDraft(v)))
                    .on_submit(wrap(Msg::NotesSubmit)),
                button(
                    text("Enregistrer")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                )
                .padding([4, 10])
                .on_press(wrap(Msg::NotesSubmit)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        }));
        let mut screens = row![].spacing(8);
        let mut names: Vec<&str> = vec![""];
        names.extend(self.monitors.iter().map(|m| m.name.as_str()));
        for name in names {
            let on = monitor == name;
            let label = if name.is_empty() {
                crate::i18n::tr("Écran actif").to_string()
            } else {
                name.to_string()
            };
            screens = screens.push(
                button(
                    text(label)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(fg),
                )
                .padding([4, 10])
                .style(move |t, st| {
                    if on {
                        button::primary(t, st)
                    } else {
                        button::secondary(t, st)
                    }
                })
                .on_press(wrap(Msg::NotesMonitor(name.to_string()))),
            );
        }
        col = col.push(screens).push(
            button(
                text("Ouvrir maintenant")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0)),
            )
            .padding([4, 10])
            .on_press(wrap(Msg::NotesOpen)),
        );
        if let Some(e) = &s.notes_status {
            col = col.push(
                text(e.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn),
            );
        }

        // StreamDeck : ses touches. Le pavé se règle aussi au doigt, d'un
        // appui long sur une de ses cases.
        let keys = streamdeck::keys(&self.cfg);
        let draft = &s.streamdeck_draft;
        col = col.push(self.section("StreamDeck")).push(
            text(
                "Un pavé de touches carrées pour l'écran tactile : la zone d'accueil du côte \
                     à côte, la bande du profil Raccourcis. Un appui lance la commande de la \
                     touche ; sur le bandeau, un appui long sur une touche la règle. Quinze \
                     touches par page, quatre pages au plus.",
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        );
        if keys.iter().all(streamdeck::Key::is_empty) {
            col = col.push(
                text("Aucune touche.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(dim),
            );
        }
        for (i, k) in keys.iter().enumerate().filter(|(_, k)| !k.is_empty()) {
            let name = if k.name.trim().is_empty() {
                "—"
            } else {
                k.name.as_str()
            };
            col = col.push(
                row![
                    text(crate::tr!("Case {n}", n = i + 1))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(11.0))
                        .color(dim),
                    self.panorama_icon_thumb(k.icon(), 22.0),
                    text(name.to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg),
                    text(k.command.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(11.0))
                        .color(dim)
                        .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([3, 8])
                        .style(button::secondary)
                        .on_press(wrap(Msg::DeckRemove(i))),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        // Une touche au clavier : elle se pose en première case libre.
        for (i, label, v) in [
            (0, "Nom de la touche", &draft.name),
            (1, "Nom de l'icône", &draft.icon),
            (2, "Commande à lancer", &draft.command),
        ] {
            col = col.push(
                column![
                    text(label)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                    text_input("", v)
                        .on_input(move |v| wrap(Msg::DeckDraft(i, v)))
                        .on_submit(wrap(Msg::DeckAdd))
                        .size(crate::ui::tokens::ts(13.0)),
                ]
                .spacing(5),
            );
        }
        col = col.push(
            button(text("Ajouter la touche").size(crate::ui::tokens::ts(13.0))).on_press_maybe(
                (!draft.command.trim().is_empty() && streamdeck::free(&keys).is_some())
                    .then(|| wrap(Msg::DeckAdd)),
            ),
        );
        col = col.push(text("Ou une touche prête :").size(crate::ui::tokens::ts(12.0)));
        let mut chips = row![].spacing(6);
        for (i, (name, icon, _)) in streamdeck::GALLERY.iter().enumerate() {
            chips = chips.push(
                button(
                    row![
                        self.panorama_icon_thumb(icon, 16.0),
                        text(crate::i18n::tr(name)).size(crate::ui::tokens::ts(12.0))
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .style(button::secondary)
                .on_press(wrap(Msg::DeckPreset(i))),
            );
        }
        col = col.push(chips.wrap());
        col.into()
    }

    pub(in crate::ui) fn panorama_modules_settings_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Toggle(id) => {
                let mut c = self.panorama_cfg();
                c.design.toggle_module(&id);
                self.settings.panorama = Some(c);
                self.commit()
            }
            Msg::HueShow(id, shown) => {
                let mut list = hue::hidden(&self.cfg);
                list.retain(|h| *h != id);
                if !shown {
                    list.push(id);
                }
                self.module_option("hue", "hidden", &list.join(","))
            }
            Msg::NotesSubmit => {
                let Some(v) = self
                    .panel
                    .as_mut()
                    .and_then(|p| p.panorama_modules.notes_draft.take())
                else {
                    return Task::none();
                };
                self.module_option("notes", "command", &v)
            }
            Msg::NotesMonitor(name) => self.module_option("notes", "monitor", &name),
            Msg::DeckDraft(i, v) => {
                if let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) {
                    let d = &mut s.streamdeck_draft;
                    match i {
                        0 => d.name = v,
                        1 => d.icon = v,
                        _ => d.command = v,
                    }
                }
                Task::none()
            }
            Msg::DeckAdd => {
                let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) else {
                    return Task::none();
                };
                let k = s.streamdeck_draft.clone();
                if k.is_empty() {
                    return Task::none();
                }
                s.streamdeck_draft = Default::default();
                self.streamdeck_add(k)
            }
            // Touche pleine : la touche de la bibliothèque attend une case libre.
            Msg::DeckPreset(i) => match streamdeck::preset(i) {
                Some(k) => self.streamdeck_add(k),
                None => Task::none(),
            },
            Msg::DeckRemove(slot) => {
                let mut keys = streamdeck::keys(&self.cfg);
                if streamdeck::put(&mut keys, slot, Default::default()) {
                    return self.module_option(
                        streamdeck::ID,
                        streamdeck::KEYS,
                        &streamdeck::encode(&keys),
                    );
                }
                Task::none()
            }
            Msg::Cast(on) => self.module_option("video", "cast", if on { "" } else { "off" }),
            Msg::NoRelocate(off) => {
                self.module_option("video", "relocate", if off { "off" } else { "" })
            }
            Msg::MeteoDraft(v) => {
                if let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) {
                    s.meteo_draft = Some(v);
                }
                Task::none()
            }
            // La ville s'enregistre, et son bulletin se lit tout de suite :
            // pour dire ici le lieu trouvé, et pour la tuile.
            Msg::MeteoSubmit => {
                let Some(v) = self
                    .panel
                    .as_mut()
                    .and_then(|p| p.panorama_modules.meteo_draft.take())
                else {
                    return Task::none();
                };
                let v = v.trim().to_string();
                if let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) {
                    s.meteo_busy = true;
                    s.meteo_status = None;
                }
                let save = self.module_option("meteo", "city", &v);
                let (checked, city) = (v.clone(), v);
                let check = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || meteo::fetch(&checked))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| wrap(Msg::MeteoChecked(city, r)),
                );
                Task::batch([save, check])
            }
            Msg::MeteoChecked(city, r) => {
                if let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) {
                    s.meteo_busy = false;
                    s.meteo_status = Some(match &r {
                        Ok(w) => Ok(meteo::summary(w)),
                        Err(e) => Err(e.clone()),
                    });
                }
                // La tuile montre ce bulletin, s'il est celui de la ville
                // réglée (la personne a pu en enregistrer une autre depuis).
                if meteo::city(&self.cfg) != city {
                    return Task::none();
                }
                self.panorama.meteo_at = Some(std::time::Instant::now());
                self.panorama_update(crate::ui::plugins::panorama::surface::PMsg::MeteoRead(r))
            }
            Msg::NewsDraft(v) => {
                if let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) {
                    s.news_draft = v;
                    s.news_status = None;
                }
                Task::none()
            }
            // Le flux est lu avant d'être ajouté : une adresse qui n'en est
            // pas un est refusée, avec la raison.
            Msg::NewsAdd => {
                let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) else {
                    return Task::none();
                };
                let Some(url) = news::normalize(&s.news_draft) else {
                    s.news_status = Some(Err(crate::i18n::tr(
                        "Adresse invalide : celle d'un flux, https://…",
                    )
                    .to_string()));
                    return Task::none();
                };
                if news::feeds(&self.cfg).contains(&url) {
                    s.news_status = Some(Err(
                        crate::i18n::tr("Ce flux est déjà dans la liste.").to_string()
                    ));
                    return Task::none();
                }
                s.news_busy = true;
                s.news_status = None;
                let read = url.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || news::fetch(&read))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| wrap(Msg::NewsChecked(url.clone(), r)),
                )
            }
            Msg::NewsChecked(url, r) => {
                let Some(s) = self.panel.as_mut().map(|p| &mut p.panorama_modules) else {
                    return Task::none();
                };
                s.news_busy = false;
                match r {
                    Ok(f) => {
                        s.news_status = Some(Ok(crate::tr!(
                            "« {title} » ajouté : {n} titres.",
                            title = f.title,
                            n = f.items.len()
                        )));
                        s.news_draft.clear();
                        let mut l = news::feeds(&self.cfg);
                        if !l.contains(&url) {
                            l.push(url);
                        }
                        self.module_option(news::ID, news::FEEDS, &news::encode(&l))
                    }
                    Err(e) => {
                        s.news_status = Some(Err(e));
                        Task::none()
                    }
                }
            }
            Msg::NewsRemove(i) => {
                let mut l = news::feeds(&self.cfg);
                if i >= l.len() {
                    return Task::none();
                }
                l.remove(i);
                self.module_option(news::ID, news::FEEDS, &news::encode(&l))
            }
            // Option retirée : les flux par défaut reviennent.
            Msg::NewsDefaults => self.module_option(news::ID, news::FEEDS, ""),
            Msg::NotesOpen => {
                let (command, monitor) = notes::options(&self.cfg);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || notes::open(&command, &monitor))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(Msg::NotesOpened(r)),
                )
            }
            m => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                let s = &mut p.panorama_modules;
                match m {
                    Msg::HueLoaded(b, rooms) => {
                        s.hue_loaded = true;
                        s.busy = false;
                        s.bridge = b;
                        match rooms {
                            Ok(r) => s.rooms = r,
                            Err(e) => s.hue_status = Some(Err(e)),
                        }
                        Task::none()
                    }
                    Msg::HueDiscover => {
                        s.busy = true;
                        s.hue_status = None;
                        Task::perform(
                            async {
                                tokio::task::spawn_blocking(hue::discover)
                                    .await
                                    .unwrap_or_else(|e| Err(e.to_string()))
                            },
                            |r| wrap(Msg::HueFound(r)),
                        )
                    }
                    Msg::HueFound(r) => {
                        s.busy = false;
                        match r {
                            Ok(list) if list.is_empty() => {
                                s.hue_status = Some(Err(crate::i18n::tr(
                                    "Aucun pont trouvé : saisissez son adresse (application Hue → Réglages → Ponts).",
                                )
                                .to_string()))
                            }
                            Ok(list) => s.found = list,
                            Err(e) => s.hue_status = Some(Err(e)),
                        }
                        Task::none()
                    }
                    Msg::HueIp(v) => {
                        s.ip = v;
                        Task::none()
                    }
                    Msg::HuePair(ip) if !ip.is_empty() => {
                        s.busy = true;
                        s.hue_status = None;
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    let user = hue::pair(&ip)?;
                                    let b = Bridge { ip, user };
                                    hue::save(&b)?;
                                    Ok(b)
                                })
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()))
                            },
                            |r| wrap(Msg::HuePaired(r)),
                        )
                    }
                    Msg::HuePaired(Ok(_)) => {
                        s.hue_status = Some(Ok(crate::i18n::tr("Pont appairé.").to_string()));
                        Task::batch([load(), self.panorama_hue_refresh()])
                    }
                    Msg::HuePaired(Err(e)) => {
                        s.busy = false;
                        s.hue_status = Some(Err(e));
                        Task::none()
                    }
                    Msg::HueForget => {
                        hue::forget();
                        s.bridge = None;
                        s.rooms.clear();
                        s.found.clear();
                        s.hue_status = None;
                        self.panorama_hue_refresh()
                    }
                    Msg::NotesDraft(v) => {
                        s.notes_draft = Some(v);
                        Task::none()
                    }
                    Msg::NotesOpened(r) => {
                        s.notes_status = r.err();
                        Task::none()
                    }
                    _ => Task::none(),
                }
            }
        }
    }
}
