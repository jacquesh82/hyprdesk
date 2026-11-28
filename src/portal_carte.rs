//! Carte du portail Wallpaper (MLG-385) : l'aperçu de l'image proposée et la
//! confirmation au thème, dans le compagnon `hyprdesk-portal`. Une
//! application ne pose jamais un fond sans accord : la carte s'ouvre pour
//! chaque demande — « Poser », « Annuler » ou Échap — et le choix bureau /
//! écran de verrouillage / les deux peut changer la destination proposée par
//! l'application (`set-on`).
//!
//! Le thème vient de l'état du verrouillage préparé par le démon (comme la
//! carte polkit) ; les contrastes sont relus par `theme::readable`, sur un
//! fond opaque. La carte tourne dans son fil : une instance par demande.

use std::sync::{Arc, Mutex};

use iced::widget::{button, column, container, image as image_widget, radio, row, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_socle::SetOn;

const NAMESPACE: &str = "hyprdesk-portail";
const LARGEUR: f32 = 560.0;
const HAUTEUR: f32 = 400.0;
const OMBRE: f32 = 18.0;

/// Le thème de la carte, comme la carte polkit le fait du sien.
struct Look {
    fg: Rgba,
    bg: Rgba,
    accent: Rgba,
    font: iced::Font,
    title_font: iced::Font,
}

fn look() -> Look {
    let st = crate::lock::state::read();
    let rgba = |c: [u8; 4]| Rgba(c[0], c[1], c[2], c[3]);
    let font = match &st.font {
        Some(f) if !f.is_empty() => iced::Font::with_name(Box::leak(f.clone().into_boxed_str())),
        _ => crate::fonts::DEFAULT,
    };
    Look {
        fg: rgba(st.fg),
        bg: rgba(st.background),
        accent: rgba(st.accent),
        font,
        title_font: iced::Font {
            weight: iced::font::Weight::Bold,
            ..font
        },
    }
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MCarte {
    Posé,
    Annulé,
    Choix(SetOn),
    Closed(iced::window::Id),
}

struct Carte {
    look: Look,
    image: iced::widget::image::Handle,
    set_on: SetOn,
    décision: Arc<Mutex<Option<SetOn>>>,
    win: Option<iced::window::Id>,
}

impl Carte {
    fn boot(
        image: iced::widget::image::Handle,
        défaut: SetOn,
        décision: Arc<Mutex<Option<SetOn>>>,
    ) -> (Carte, Task<MCarte>) {
        let mut c = Carte {
            look: look(),
            image,
            set_on: défaut,
            décision,
            win: None,
        };
        let win = iced::window::Id::unique();
        c.win = Some(win);
        (
            c,
            Task::done(MCarte::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((
                        (LARGEUR + 2.0 * OMBRE) as u32,
                        (HAUTEUR + 2.0 * OMBRE) as u32,
                    )),
                    layer: Layer::Overlay,
                    // Sans ancre : centrée par le compositeur.
                    anchor: LsAnchor::empty(),
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    output_option: OutputOption::Active,
                    namespace: Some(NAMESPACE.into()),
                    ..Default::default()
                },
                id: win,
            }),
        )
    }

    fn update(&mut self, msg: MCarte) -> Task<MCarte> {
        match msg {
            MCarte::Posé => {
                *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.set_on);
                iced::exit()
            }
            MCarte::Annulé => iced::exit(),
            MCarte::Choix(s) => {
                self.set_on = s;
                Task::none()
            }
            MCarte::NewLayerShell { .. } => Task::none(),
            MCarte::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : annulée.
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            // Les autres messages des couches (ancre, taille, région…) : rien.
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MCarte> {
        if self.win != Some(id) {
            return iced::widget::Space::new().into();
        }
        let l = &self.look;
        let r = crate::theme::readable(l.fg, l.bg, l.accent);
        let c = |rgba: Rgba, a: f32| {
            Color::from_rgba(
                rgba.0 as f32 / 255.0,
                rgba.1 as f32 / 255.0,
                rgba.2 as f32 / 255.0,
                a,
            )
        };
        let bord = Border {
            radius: 24.0.into(),
            width: 1.0,
            color: c(r.edge, 1.0),
        };
        let (fond_b, texte_b) = (r.button, r.on_button);
        let choix = |s: SetOn, label: &'static str| {
            radio(label, s, Some(self.set_on), MCarte::Choix)
                .font(l.font)
                .size(14)
                .width(Length::Shrink)
        };
        container(
            column![
                text("Poser comme fond d'écran ?")
                    .font(l.title_font)
                    .size(17)
                    .color(c(r.fg, 1.0)),
                text("Cette application propose cette image comme fond.")
                    .font(l.font)
                    .size(12)
                    .color(c(r.dim, 1.0)),
                image_widget(self.image.clone())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(iced::ContentFit::Contain),
                row![
                    choix(SetOn::Background, "Bureau"),
                    choix(SetOn::LockScreen, "Verrouillage"),
                    choix(SetOn::Both, "Les deux"),
                ]
                .spacing(14)
                .align_y(Alignment::Center),
                row![
                    button(text("Annuler").font(l.font).size(14).color(c(r.fg, 1.0)),)
                        .padding([8, 18])
                        .style(move |_t, _s| iced::widget::button::Style {
                            background: Some(Color::TRANSPARENT.into()),
                            border: Border {
                                radius: 10.0.into(),
                                width: 1.0,
                                color: c(r.edge, 1.0),
                            },
                            ..iced::widget::button::Style::default()
                        })
                        .on_press(MCarte::Annulé),
                    button(text("Poser").font(l.font).size(14).color(c(texte_b, 1.0)),)
                        .padding([8, 18])
                        .style(move |_t, _s| iced::widget::button::Style {
                            background: Some(c(fond_b, 1.0).into()),
                            border: Border {
                                radius: 10.0.into(),
                                width: 0.0,
                                color: Color::TRANSPARENT,
                            },
                            ..iced::widget::button::Style::default()
                        })
                        .on_press(MCarte::Posé),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
            .spacing(12)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t| iced::widget::container::Style {
            background: Some(c(l.bg, 1.0).into()),
            border: bord,
            ..iced::widget::container::Style::default()
        })
        .into()
    }
}

/// La carte, bloquante : lancée dans un fil par [`ouvrir`], elle rend la
/// décision (`Some(set_on)` pour poser, rien pour annuler).
fn carte_bloquante(image: iced::widget::image::Handle, défaut: SetOn) -> Option<SetOn> {
    let décision: Arc<Mutex<Option<SetOn>>> = Default::default();
    let d = décision.clone();
    let décision2 = décision.clone();
    let r = daemon(
        move || Carte::boot(image.clone(), défaut, décision2.clone()),
        || NAMESPACE.to_string(),
        Carte::update,
        Carte::view,
    )
    .subscription(|_c| {
        iced::Subscription::batch([iced::window::close_events().map(MCarte::Closed)])
    })
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .settings(Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..Default::default()
        },
        ..Default::default()
    });
    let _ = r.run();
    *d.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ouvre la carte et attend la décision : `Some(set_on)` pour poser, rien
/// pour annuler. La carte tourne dans son fil : le service reste sur le bus.
pub async fn ouvrir(image: &std::path::Path, défaut: SetOn) -> Option<SetOn> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let image = image.to_owned();
    std::thread::spawn(move || {
        let _ = tx.send(carte_bloquante(
            iced::widget::image::Handle::from_path(image),
            défaut,
        ));
    });
    rx.await.ok().flatten()
}

// --- Carte du portail Background (FDO.7, MLG-387) ----------------------------

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MFond {
    Autorisé,
    Refusé,
    Closed(iced::window::Id),
}

/// La carte « une application tourne en arrière-plan » : l'application et ce
/// qu'elle est, « Autoriser » et « Fermer » (le ticket MLG-387), et la case
/// de démarrage automatique de la spec.
struct Fond {
    look: Look,
    application: String,
    nom: String,
    décision: Arc<Mutex<Option<bool>>>,
    win: Option<iced::window::Id>,
}

impl Fond {
    fn boot(
        application: String,
        nom: String,
        décision: Arc<Mutex<Option<bool>>>,
    ) -> (Fond, Task<MFond>) {
        let mut f = Fond {
            look: look(),
            application,
            nom,
            décision,
            win: None,
        };
        let win = iced::window::Id::unique();
        f.win = Some(win);
        (
            f,
            Task::done(MFond::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some(((LARGEUR + 2.0 * OMBRE) as u32, (260.0 + 2.0 * OMBRE) as u32)),
                    layer: Layer::Overlay,
                    // Sans ancre : centrée par le compositeur.
                    anchor: LsAnchor::empty(),
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    output_option: OutputOption::Active,
                    namespace: Some(NAMESPACE.into()),
                    ..Default::default()
                },
                id: win,
            }),
        )
    }

    fn update(&mut self, msg: MFond) -> Task<MFond> {
        match msg {
            MFond::Autorisé => {
                *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(true);
                iced::exit()
            }
            MFond::Refusé => iced::exit(),
            MFond::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : refusée.
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            // Les autres messages des couches (ancre, taille, région…) : rien.
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MFond> {
        if self.win != Some(id) {
            return iced::widget::Space::new().into();
        }
        let l = &self.look;
        let r = crate::theme::readable(l.fg, l.bg, l.accent);
        let c = |rgba: Rgba, a: f32| {
            Color::from_rgba(
                rgba.0 as f32 / 255.0,
                rgba.1 as f32 / 255.0,
                rgba.2 as f32 / 255.0,
                a,
            )
        };
        let bord = Border {
            radius: 24.0.into(),
            width: 1.0,
            color: c(r.edge, 1.0),
        };
        let (fond_b, texte_b) = (r.button, r.on_button);
        container(
            column![
                text("Laisser en arrière-plan ?")
                    .font(l.title_font)
                    .size(17)
                    .color(c(r.fg, 1.0)),
                text(crate::tr!(
                    "{n} ({a}) tourne en arrière-plan.",
                    n = self.nom,
                    a = self.application
                ))
                .font(l.font)
                .size(12)
                .color(c(r.dim, 1.0)),
                row![
                    button(text("Fermer").font(l.font).size(14).color(c(r.fg, 1.0)),)
                        .padding([8, 18])
                        .style(move |_t, _s| iced::widget::button::Style {
                            background: Some(Color::TRANSPARENT.into()),
                            border: Border {
                                radius: 10.0.into(),
                                width: 1.0,
                                color: c(r.edge, 1.0),
                            },
                            ..iced::widget::button::Style::default()
                        })
                        .on_press(MFond::Refusé),
                    button(
                        text("Autoriser")
                            .font(l.font)
                            .size(14)
                            .color(c(texte_b, 1.0)),
                    )
                    .padding([8, 18])
                    .style(move |_t, _s| iced::widget::button::Style {
                        background: Some(c(fond_b, 1.0).into()),
                        border: Border {
                            radius: 10.0.into(),
                            width: 0.0,
                            color: Color::TRANSPARENT,
                        },
                        ..iced::widget::button::Style::default()
                    })
                    .on_press(MFond::Autorisé),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
            .spacing(12)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t| iced::widget::container::Style {
            background: Some(c(l.bg, 1.0).into()),
            border: bord,
            ..iced::widget::container::Style::default()
        })
        .into()
    }
}

/// La carte bloquante du portail Background : `Some(true)` l'application est
/// laissée en arrière-plan (autostart demandé), `None` refusée.
fn fond_bloquant(application: String, nom: String) -> Option<bool> {
    let décision: Arc<Mutex<Option<bool>>> = Default::default();
    let d = décision.clone();
    let décision2 = décision.clone();
    let r = daemon(
        move || Fond::boot(application.clone(), nom.clone(), décision2.clone()),
        || NAMESPACE.to_string(),
        Fond::update,
        Fond::view,
    )
    .subscription(|_c| iced::Subscription::batch([iced::window::close_events().map(MFond::Closed)]))
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .settings(Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..Default::default()
        },
        ..Default::default()
    });
    let _ = r.run();
    *d.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ouvre la carte du portail Background et attend la décision :
/// `Some(autostart)` si laissée en arrière-plan, `None` refusée.
pub async fn arrière_plan(application: &str, nom: &str) -> Option<bool> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let application = application.to_owned();
    let nom = nom.to_owned();
    std::thread::spawn(move || {
        let _ = tx.send(fond_bloquant(application, nom));
    });
    rx.await.ok().flatten()
}
