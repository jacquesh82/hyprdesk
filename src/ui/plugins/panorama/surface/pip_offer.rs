//! Incrustation (PiP) non reconnue : le Panorama propose de l'accueillir.
//!
//! La surveillance de la capture (`crate::panorama::capture`) reconnaît les
//! PiP des navigateurs à leur titre. Une page peut choisir le sien (API
//! Document Picture-in-Picture : CANAL+ ouvre « Mode PIP
//! (Picture-in-Picture) ») : quand une fenêtre de navigateur en a l'air sans
//! être reconnue (`Watch::suspect`), une carte s'affiche sur son écran :
//!
//! - « Accueillir dans le Panorama » : son titre rejoint `pip_titles`, la
//!   fenêtre est capturée au relevé suivant, et toutes celles qui le portent ;
//! - « Ignorer ce titre » : il rejoint `pip_ignored`, plus jamais proposé ;
//! - « Plus tard » : rien n'est retenu, la carte ne revient pas avant le
//!   prochain démarrage de hyprdesk.
//!
//! Les deux listes se suivent et se défont dans Réglages → Panorama → Vidéo.

use iced::widget::{Space, button, column, container, row, text};
use iced::window::Id;
use iced::{Border, Color, Element, Length, Task};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::{App, Msg, PMsg, wrap};
use crate::ui::color;

/// Fenêtre proposée.
#[derive(Debug, Clone)]
pub struct PipOffer {
    pub address: String,
    pub title: String,
    pub class: String,
}

impl App {
    /// Relevé des fenêtres (le même que la capture) : propose les
    /// incrustations non reconnues, retire les cartes devenues sans objet.
    pub(super) fn panorama_pip_offers(&mut self, clients: &serde_json::Value) -> Task<Msg> {
        let mut c = self.panorama_cfg();
        self.panorama.capture_watch.learn(&c.pip_titles);
        // Rien n'est relocalisé dans le lecteur : rien à proposer non plus.
        c.pip_offer &= crate::panorama::capture::relocate(&self.cfg);
        let list = clients.as_array().cloned().unwrap_or_default();
        let mut tasks = Vec::new();
        // Carte sans objet : fenêtre fermée, reconnue, ou propositions coupées.
        let stale: Vec<Id> = self
            .panorama
            .pip_offers
            .iter()
            .filter(|(_, o)| {
                !c.pip_offer
                    || !list.iter().any(|w| {
                        w["address"].as_str() == Some(&o.address)
                            && self.panorama.capture_watch.suspect(w, &c.pip_ignored)
                    })
            })
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            self.panorama.pip_offers.remove(&id);
            tasks.push(iced::window::close(id));
        }
        if !c.pip_offer {
            return Task::batch(tasks);
        }
        for w in &list {
            if !self.panorama.capture_watch.suspect(w, &c.pip_ignored) {
                continue;
            }
            let title = w["title"].as_str().unwrap_or("").trim().to_string();
            if !self.panorama.pip_offered.insert(title.to_lowercase()) {
                continue;
            }
            let Some(address) = w["address"].as_str() else {
                continue;
            };
            // L'écran de la fenêtre : celui qui montre son workspace, sinon
            // l'écran actif.
            let ws = w["workspace"]["name"].as_str().unwrap_or("");
            let Some(m) = self
                .monitors
                .iter()
                .find(|m| !ws.is_empty() && (m.workspace == ws || m.base == ws))
                .or_else(|| self.monitors.iter().find(|m| m.focused))
                .or(self.monitors.first())
            else {
                continue;
            };
            tracing::info!("Panorama : incrustation non reconnue proposée : « {title} »");
            let id = Id::unique();
            tasks.push(Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((m.width.saturating_sub(32).min(620), 210)),
                    layer: Layer::Overlay,
                    anchor: LsAnchor::Top,
                    margin: Some((48, 0, 0, 0)),
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::OutputName(m.name.clone()),
                    namespace: Some(crate::panorama::NAMESPACE.into()),
                    ..Default::default()
                },
                id,
            }));
            self.panorama.pip_offers.insert(
                id,
                PipOffer {
                    address: address.into(),
                    title,
                    class: w["class"].as_str().unwrap_or("").into(),
                },
            );
        }
        Task::batch(tasks)
    }

    pub(super) fn panorama_pip_offer_update(&mut self, m: PMsg) -> Task<Msg> {
        let (id, keep) = match m {
            PMsg::PipAccept(id) => (id, Some(true)),
            PMsg::PipIgnore(id) => (id, Some(false)),
            PMsg::PipLater(id) => (id, None),
            _ => return Task::none(),
        };
        let Some(o) = self.panorama.pip_offers.remove(&id) else {
            return Task::none();
        };
        let close = iced::window::close(id);
        let Some(accept) = keep else {
            return close;
        };
        let mut c = self.panorama_cfg();
        let list = if accept {
            &mut c.pip_titles
        } else {
            &mut c.pip_ignored
        };
        if !list.iter().any(|t| t.eq_ignore_ascii_case(&o.title)) {
            list.push(o.title.clone());
        }
        if accept {
            tracing::info!("Panorama : « {} » accueillie comme incrustation", o.title);
            self.panorama.capture_watch.learn(&c.pip_titles);
        }
        Task::batch([close, self.panorama_save(c)])
    }

    pub(super) fn view_panorama_pip_offer(&self, id: Id, o: &PipOffer) -> Element<'_, Msg> {
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, 1.0);
        let accent = self.panorama_palette().2;
        let bg = color(th.bg, 0.97);
        let dim = Color { a: 0.7, ..fg };
        let app = crate::ui::force_quit::app_name(&o.class, &self.apps);
        let btn = |label: &'static str, primary: bool, msg: Msg| -> Element<'_, Msg> {
            button(
                text(crate::i18n::tr(label))
                    .size(crate::ui::tokens::ts(15.0))
                    .font(self.panorama_font())
                    .color(if primary {
                        crate::ui::design::on_accent(accent, fg, color(th.bg, 1.0))
                    } else {
                        fg
                    }),
            )
            .padding([10, 20])
            .on_press(msg)
            .style(move |_, st| button::Style {
                background: Some(
                    if primary {
                        accent
                    } else {
                        Color {
                            a: if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                                0.18
                            } else {
                                0.08
                            },
                            ..fg
                        }
                    }
                    .into(),
                ),
                border: Border::default().rounded(999),
                ..Default::default()
            })
            .into()
        };
        container(
            column![
                text(crate::i18n::tr("Incrustation vidéo non reconnue"))
                    .size(crate::ui::tokens::ts(22.0))
                    .font(self.panorama_font())
                    .color(fg),
                text(crate::tr!(
                    "{app} a ouvert « {title} », qui ressemble à une incrustation (PiP). L'accueillir dans le Panorama, elle et toutes celles qui porteront ce titre ?",
                    app = app,
                    title = o.title.clone()
                ))
                .size(crate::ui::tokens::ts(15.0))
                .font(self.panorama_font())
                .color(dim),
                Space::new().height(Length::Fill),
                row![
                    btn(
                        "Accueillir dans le Panorama",
                        true,
                        wrap(PMsg::PipAccept(id))
                    ),
                    btn("Plus tard", false, wrap(PMsg::PipLater(id))),
                    btn("Ignorer ce titre", false, wrap(PMsg::PipIgnore(id))),
                ]
                .spacing(10),
            ]
            .spacing(8),
        )
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(bg.into()),
            border: Border::default()
                .rounded(20)
                .width(1)
                .color(Color { a: 0.15, ..fg }),
            ..Default::default()
        })
        .into()
    }
}
