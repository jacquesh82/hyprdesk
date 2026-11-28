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
//!
//! Chaque carte est une vraie fenêtre de dialogue (`portal_fenetre`,
//! MLG-434) : flottante, centrée sur l'application, déplaçable par Hyprland
//! (Alt + glisser), rattachée à la fenêtre de l'application quand le portail
//! la donne. Échap ou la fermeture de la fenêtre annulent ; l'abandon de la
//! demande (`Request.Close`, départ de l'application du bus) la ferme.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::{button, column, container, image as image_widget, radio, row, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_socle::{Fermeture, SetOn};

const NAMESPACE: &str = "hyprdesk-portail";
/// Taille des fenêtres (logique) : la carte Wallpaper, la carte Background.
const TAILLE_FOND_D_ÉCRAN: (u32, u32) = (560, 400);
const TAILLE_ARRIÈRE_PLAN: (u32, u32) = (560, 200);
/// Marge intérieure de la carte (la bordure, les coins et l'ombre sont ceux
/// de Hyprland, comme pour toute fenêtre).
const MARGE: u16 = 20;
/// Cadence à laquelle la carte regarde si la demande a été abandonnée.
const VEILLE: Duration = Duration::from_millis(150);

/// Titres des fenêtres (leur classe commune est `portal_fenetre::CLASSE`).
fn titre_fond_d_écran() -> String {
    crate::i18n::tr("Fond d'écran").to_string()
}

fn titre_arrière_plan() -> String {
    crate::i18n::tr("Application en arrière-plan").to_string()
}

/// Échap annule, Entrée confirme (quand la carte le permet), comme la carte
/// polkit (HIG PRES-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Touche {
    Échap,
    Entrée,
}

fn touche(e: iced::Event) -> Option<Touche> {
    use iced::keyboard::{Event, Key, key::Named};
    match e {
        iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(Named::Escape),
            ..
        }) => Some(Touche::Échap),
        iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(Named::Enter),
            ..
        }) => Some(Touche::Entrée),
        _ => None,
    }
}

/// Attend la décision de la carte, ou l'abandon de la demande : la carte est
/// alors fermée (drapeau relu à chaque [`VEILLE`]) et la demande n'aboutit
/// pas.
async fn attendre<T>(
    rx: tokio::sync::oneshot::Receiver<Option<T>>,
    fini: Fermeture,
    abandon: Arc<AtomicBool>,
) -> Option<T> {
    let mut rx = rx;
    tokio::select! {
        r = &mut rx => r.ok().flatten(),
        () = fini => {
            abandon.store(true, Ordering::SeqCst);
            let _ = rx.await;
            None
        }
    }
}

/// Avant la fenêtre : la règle des dialogues posée, et le centrage sur
/// l'application lancé (il attend que la fenêtre paraisse).
fn préparer(titre: &str, taille: (u32, u32), qui: &Demandeur) {
    portal_fenetre::poser_règle();
    let (titre, qui) = (titre.to_string(), qui.clone());
    std::thread::spawn(move || portal_fenetre::centrer(&titre, taille, &qui));
}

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
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

struct Carte {
    look: Look,
    image: iced::widget::image::Handle,
    set_on: SetOn,
    décision: Arc<Mutex<Option<SetOn>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Carte {
    fn boot(
        image: iced::widget::image::Handle,
        défaut: SetOn,
        décision: Arc<Mutex<Option<SetOn>>>,
        abandon: Arc<AtomicBool>,
        qui: &Demandeur,
    ) -> (Carte, Task<MCarte>) {
        let mut c = Carte {
            look: look(),
            image,
            set_on: défaut,
            décision,
            abandon,
            win: None,
        };
        let win = iced::window::Id::unique();
        c.win = Some(win);
        (
            c,
            Task::done(MCarte::NewBaseWindow {
                settings: portal_fenetre::réglages(
                    &titre_fond_d_écran(),
                    TAILLE_FOND_D_ÉCRAN,
                    &qui.parent,
                ),
                id: win,
            }),
        )
    }

    fn update(&mut self, msg: MCarte) -> Task<MCarte> {
        match msg {
            MCarte::Posé | MCarte::Touche(Touche::Entrée) => {
                *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.set_on);
                iced::exit()
            }
            MCarte::Annulé | MCarte::Touche(Touche::Échap) => iced::exit(),
            MCarte::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            MCarte::Choix(s) => {
                self.set_on = s;
                Task::none()
            }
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
        let (fond_b, texte_b) = (r.button, r.on_button);
        let choix = |s: SetOn, label: &'static str| {
            radio(label, s, Some(self.set_on), MCarte::Choix)
                .font(l.font)
                .size(14)
                .width(Length::Shrink)
        };
        container(
            column![
                text(crate::i18n::tr("Poser comme fond d'écran ?"))
                    .font(l.title_font)
                    .size(17)
                    .color(c(r.fg, 1.0)),
                text(crate::i18n::tr(
                    "Cette application propose cette image comme fond."
                ))
                .font(l.font)
                .size(12)
                .color(c(r.dim, 1.0)),
                image_widget(self.image.clone())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(iced::ContentFit::Contain),
                row![
                    choix(SetOn::Background, crate::i18n::tr("Bureau")),
                    choix(SetOn::LockScreen, crate::i18n::tr("Verrouillage")),
                    choix(SetOn::Both, crate::i18n::tr("Les deux")),
                ]
                .spacing(14)
                .align_y(Alignment::Center),
                row![
                    button(
                        text(crate::i18n::tr("Annuler"))
                            .font(l.font)
                            .size(14)
                            .color(c(r.fg, 1.0)),
                    )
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
                    button(
                        text(crate::i18n::tr("Poser"))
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
                    .on_press(MCarte::Posé),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
            .spacing(12)
            .align_x(Alignment::Center),
        )
        .padding(MARGE)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t| iced::widget::container::Style {
            background: Some(c(l.bg, 1.0).into()),
            ..iced::widget::container::Style::default()
        })
        .into()
    }
}

/// La carte, bloquante : lancée dans un fil par [`ouvrir`], elle rend la
/// décision (`Some(set_on)` pour poser, rien pour annuler).
fn carte_bloquante(
    image: iced::widget::image::Handle,
    défaut: SetOn,
    qui: Demandeur,
    abandon: Arc<AtomicBool>,
) -> Option<SetOn> {
    let décision: Arc<Mutex<Option<SetOn>>> = Default::default();
    let d = décision.clone();
    let décision2 = décision.clone();
    préparer(&titre_fond_d_écran(), TAILLE_FOND_D_ÉCRAN, &qui);
    let r = daemon(
        move || {
            Carte::boot(
                image.clone(),
                défaut,
                décision2.clone(),
                abandon.clone(),
                &qui,
            )
        },
        || NAMESPACE.to_string(),
        Carte::update,
        Carte::view,
    )
    // Titre de la fenêtre (iced le repose après sa création).
    .title(|c: &Carte, id| (c.win == Some(id)).then(titre_fond_d_écran))
    .subscription(|_c| {
        iced::Subscription::batch([
            iced::window::close_events().map(MCarte::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MCarte::Touche)),
            iced::time::every(VEILLE).map(|_| MCarte::Veille),
        ])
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
/// pour annuler, ou quand la demande est abandonnée (`fini`). La carte tourne
/// dans son fil : le service reste sur le bus.
pub async fn ouvrir(
    image: &std::path::Path,
    défaut: SetOn,
    qui: Demandeur,
    fini: Fermeture,
) -> Option<SetOn> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let image = image.to_owned();
    let abandon = Arc::new(AtomicBool::new(false));
    let a = abandon.clone();
    std::thread::spawn(move || {
        let _ = tx.send(carte_bloquante(
            iced::widget::image::Handle::from_path(image),
            défaut,
            qui,
            a,
        ));
    });
    attendre(rx, fini, abandon).await
}

// --- Carte du portail Background (FDO.7, MLG-387) ----------------------------

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MFond {
    Autorisé,
    Refusé,
    Touche(Touche),
    Veille,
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
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Fond {
    fn boot(
        application: String,
        nom: String,
        décision: Arc<Mutex<Option<bool>>>,
        abandon: Arc<AtomicBool>,
        qui: &Demandeur,
    ) -> (Fond, Task<MFond>) {
        let mut f = Fond {
            look: look(),
            application,
            nom,
            décision,
            abandon,
            win: None,
        };
        let win = iced::window::Id::unique();
        f.win = Some(win);
        (
            f,
            Task::done(MFond::NewBaseWindow {
                settings: portal_fenetre::réglages(
                    &titre_arrière_plan(),
                    TAILLE_ARRIÈRE_PLAN,
                    &qui.parent,
                ),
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
            // Entrée n'autorise pas : la demande ne vient pas d'un geste de
            // l'utilisateur, une frappe destinée à une autre fenêtre ne doit
            // pas laisser une application en arrière-plan.
            MFond::Touche(Touche::Entrée) => Task::none(),
            MFond::Refusé | MFond::Touche(Touche::Échap) => iced::exit(),
            MFond::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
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
        let (fond_b, texte_b) = (r.button, r.on_button);
        container(
            column![
                text(crate::i18n::tr("Laisser en arrière-plan ?"))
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
                    button(
                        text(crate::i18n::tr("Fermer"))
                            .font(l.font)
                            .size(14)
                            .color(c(r.fg, 1.0)),
                    )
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
                        text(crate::i18n::tr("Autoriser"))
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
        .padding(MARGE)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t| iced::widget::container::Style {
            background: Some(c(l.bg, 1.0).into()),
            ..iced::widget::container::Style::default()
        })
        .into()
    }
}

/// La carte bloquante du portail Background : `Some(true)` l'application est
/// laissée en arrière-plan (autostart demandé), `None` refusée.
fn fond_bloquant(
    application: String,
    nom: String,
    qui: Demandeur,
    abandon: Arc<AtomicBool>,
) -> Option<bool> {
    let décision: Arc<Mutex<Option<bool>>> = Default::default();
    let d = décision.clone();
    let décision2 = décision.clone();
    préparer(&titre_arrière_plan(), TAILLE_ARRIÈRE_PLAN, &qui);
    let r = daemon(
        move || {
            Fond::boot(
                application.clone(),
                nom.clone(),
                décision2.clone(),
                abandon.clone(),
                &qui,
            )
        },
        || NAMESPACE.to_string(),
        Fond::update,
        Fond::view,
    )
    .title(|f: &Fond, id| (f.win == Some(id)).then(titre_arrière_plan))
    .subscription(|_c| {
        iced::Subscription::batch([
            iced::window::close_events().map(MFond::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MFond::Touche)),
            iced::time::every(VEILLE).map(|_| MFond::Veille),
        ])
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

/// Ouvre la carte du portail Background et attend la décision :
/// `Some(autostart)` si laissée en arrière-plan, `None` refusée (ou la
/// demande abandonnée, `fini`).
pub async fn arrière_plan(
    application: &str,
    nom: &str,
    qui: Demandeur,
    fini: Fermeture,
) -> Option<bool> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let application = application.to_owned();
    let nom = nom.to_owned();
    let abandon = Arc::new(AtomicBool::new(false));
    let a = abandon.clone();
    std::thread::spawn(move || {
        let _ = tx.send(fond_bloquant(application, nom, qui, a));
    });
    attendre(rx, fini, abandon).await
}
