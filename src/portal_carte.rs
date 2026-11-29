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

pub(crate) const NAMESPACE: &str = "hyprdesk-portail";
/// Taille des fenêtres (logique) : la carte Wallpaper, la carte Background.
const TAILLE_FOND_D_ÉCRAN: (u32, u32) = (560, 400);
const TAILLE_ARRIÈRE_PLAN: (u32, u32) = (560, 200);
/// Marge intérieure de la carte (la bordure, les coins et l'ombre sont ceux
/// de Hyprland, comme pour toute fenêtre).
pub(crate) const MARGE: u16 = 20;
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
pub(crate) enum Touche {
    Échap,
    Entrée,
    /// Flèches haut et bas (la liste « Ouvrir avec »).
    Haut,
    Bas,
}

pub(crate) fn touche(e: iced::Event) -> Option<Touche> {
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
        iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(Named::ArrowUp),
            ..
        }) => Some(Touche::Haut),
        iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(Named::ArrowDown),
            ..
        }) => Some(Touche::Bas),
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
pub(crate) fn préparer(titre: &str, taille: (u32, u32), qui: &Demandeur) {
    portal_fenetre::poser_règle();
    let (titre, qui) = (titre.to_string(), qui.clone());
    std::thread::spawn(move || portal_fenetre::centrer(&titre, taille, &qui));
}

/// Le thème de la carte, comme la carte polkit le fait du sien.
pub(crate) struct Look {
    pub(crate) fg: Rgba,
    pub(crate) bg: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) font: iced::Font,
    pub(crate) title_font: iced::Font,
}

pub(crate) fn look() -> Look {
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

// --- Carte du portail Access (FDO.8, MLG-388) --------------------------------

/// Titre de la fenêtre de permission (sa taille suit la demande :
/// `portal_access::taille`).
fn titre_accès() -> String {
    crate::i18n::tr("Autorisation").to_string()
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MAccès {
    Accordé,
    Refusé,
    /// Case à cocher `i` cochée ou non.
    Case(usize, bool),
    /// Option `j` de la liste `i`.
    Option(usize, usize),
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

/// L'icône de la carte : une image du thème d'icônes (SVG ou bitmap).
#[derive(Clone)]
enum Icône {
    Svg(iced::widget::svg::Handle),
    Image(iced::widget::image::Handle),
}

fn icône_de(chemin: &std::path::Path) -> Icône {
    if chemin
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
    {
        Icône::Svg(iced::widget::svg::Handle::from_path(chemin))
    } else {
        Icône::Image(iced::widget::image::Handle::from_path(chemin))
    }
}

/// La carte de permission : l'icône et le nom de l'application, le titre, le
/// sous-titre et le corps de la demande, ses choix, « Refuser » et le bouton
/// d'accord (libellés de l'application).
struct Accès {
    look: Look,
    demande: crate::portal_access::Demande,
    nom: String,
    icône: Option<Icône>,
    valeurs: Vec<String>,
    décision: Arc<Mutex<Option<Vec<String>>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Accès {
    fn update(&mut self, msg: MAccès) -> Task<MAccès> {
        match msg {
            MAccès::Accordé => {
                *self.décision.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(self.valeurs.clone());
                iced::exit()
            }
            // Entrée n'accorde pas : la demande ne vient pas toujours d'un
            // geste de l'utilisateur (comme la carte Background).
            MAccès::Touche(Touche::Entrée) => Task::none(),
            MAccès::Refusé | MAccès::Touche(Touche::Échap) => iced::exit(),
            MAccès::Case(i, on) => {
                if let Some(v) = self.valeurs.get_mut(i) {
                    *v = if on { "true" } else { "false" }.into();
                }
                Task::none()
            }
            MAccès::Option(i, j) => {
                if let (Some(v), Some((id, _))) = (
                    self.valeurs.get_mut(i),
                    self.demande.choix.get(i).and_then(|c| c.options.get(j)),
                ) {
                    *v = id.clone();
                }
                Task::none()
            }
            MAccès::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            MAccès::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : refusée.
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MAccès> {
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
        let d = &self.demande;
        const ICÔNE: f32 = 48.0;
        // Sans icône trouvée (ni celle de la demande, ni celle de
        // l'application), pas de place vide : le titre part du bord.
        let icône: Option<Element<'_, MAccès>> = match &self.icône {
            Some(Icône::Svg(h)) => Some(
                iced::widget::svg(h.clone())
                    .width(ICÔNE)
                    .height(ICÔNE)
                    .into(),
            ),
            Some(Icône::Image(h)) => {
                Some(image_widget(h.clone()).width(ICÔNE).height(ICÔNE).into())
            }
            None => None,
        };
        let mut tête = column![
            text(d.titre.clone())
                .font(l.title_font)
                .size(17)
                .color(c(r.fg, 1.0)),
        ]
        .spacing(4);
        let sous_titre = if d.sous_titre.is_empty() {
            self.nom.clone()
        } else {
            d.sous_titre.clone()
        };
        tête = tête.push(text(sous_titre).font(l.font).size(13).color(c(r.fg, 0.9)));
        let mut en_tête = row![].spacing(14).align_y(Alignment::Center);
        if let Some(icône) = icône {
            en_tête = en_tête.push(icône);
        }
        let mut corps = column![en_tête.push(tête.width(Length::Fill))].spacing(12);
        if !d.corps.is_empty() {
            corps = corps.push(
                text(d.corps.clone())
                    .font(l.font)
                    .size(12)
                    .color(c(r.dim, 1.0)),
            );
        }
        for (i, ch) in d.choix.iter().enumerate() {
            let valeur = self.valeurs.get(i).cloned().unwrap_or_default();
            if ch.est_une_case() {
                corps = corps.push(
                    iced::widget::checkbox(valeur == "true")
                        .label(ch.libellé.clone())
                        .font(l.font)
                        .text_size(13)
                        .on_toggle(move |on| MAccès::Case(i, on)),
                );
            } else {
                let choisie = ch.options.iter().position(|(id, _)| *id == valeur);
                let mut liste = column![
                    text(ch.libellé.clone())
                        .font(l.font)
                        .size(13)
                        .color(c(r.fg, 1.0)),
                ]
                .spacing(6);
                for (j, (_, libellé)) in ch.options.iter().enumerate() {
                    liste = liste.push(
                        radio(libellé.clone(), j, choisie, move |j| MAccès::Option(i, j))
                            .font(l.font)
                            .size(14)
                            .text_size(13),
                    );
                }
                corps = corps.push(liste);
            }
        }
        corps = corps.push(iced::widget::Space::new().height(Length::Fill));
        corps = corps.push(
            row![
                iced::widget::Space::new().width(Length::Fill),
                button(
                    text(d.refuser.clone())
                        .font(l.font)
                        .size(13)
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
                .on_press(MAccès::Refusé),
                button(
                    text(d.accorder.clone())
                        .font(l.font)
                        .size(13)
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
                .on_press(MAccès::Accordé),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        container(corps)
            .padding(MARGE)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(c(l.bg, 1.0).into()),
                ..iced::widget::container::Style::default()
            })
            .into()
    }
}

/// La carte bloquante du portail Access : `Some(valeurs)` accordée (une
/// valeur par choix), `None` refusée.
fn accès_bloquant(
    demande: crate::portal_access::Demande,
    nom: String,
    icône: Option<std::path::PathBuf>,
    qui: Demandeur,
    abandon: Arc<AtomicBool>,
) -> Option<Vec<String>> {
    let décision: Arc<Mutex<Option<Vec<String>>>> = Default::default();
    let d = décision.clone();
    let taille = crate::portal_access::taille(&demande);
    préparer(&titre_accès(), taille, &qui);
    let icône = icône.as_deref().map(icône_de);
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let a = Accès {
                look: look(),
                valeurs: crate::portal_access::valeurs_de_départ(&demande.choix),
                demande: demande.clone(),
                nom: nom.clone(),
                icône: icône.clone(),
                décision: décision.clone(),
                abandon: abandon.clone(),
                win: Some(win),
            };
            (
                a,
                Task::done(MAccès::NewBaseWindow {
                    settings: portal_fenetre::réglages(&titre_accès(), taille, &qui.parent),
                    id: win,
                }),
            )
        },
        || NAMESPACE.to_string(),
        Accès::update,
        Accès::view,
    )
    .title(|a: &Accès, id| (a.win == Some(id)).then(titre_accès))
    .subscription(|_c| {
        iced::Subscription::batch([
            iced::window::close_events().map(MAccès::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MAccès::Touche)),
            iced::time::every(VEILLE).map(|_| MAccès::Veille),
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
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre la carte de permission et attend : `Some(Some(valeurs))` accordée,
/// `Some(None)` refusée (bouton, Échap, fenêtre fermée), `None` la demande
/// abandonnée (`fini` : `Request.Close` ou départ de l'application).
pub async fn accès(
    demande: crate::portal_access::Demande,
    nom: &str,
    icône: Option<std::path::PathBuf>,
    qui: Demandeur,
    fini: Fermeture,
) -> Option<Option<Vec<String>>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let nom = nom.to_owned();
    let abandon = Arc::new(AtomicBool::new(false));
    let a = abandon.clone();
    std::thread::spawn(move || {
        let _ = tx.send(Some(accès_bloquant(demande, nom, icône, qui, a)));
    });
    attendre(rx, fini, abandon).await
}

// --- Carte du portail AppChooser (FDO.8, MLG-388) ----------------------------

/// Titre de la fenêtre « Ouvrir avec ».
fn titre_ouvrir_avec() -> String {
    crate::i18n::tr("Ouvrir avec").to_string()
}

/// Identifiant de la liste (défilée pour garder la sélection en vue).
const LISTE_OUVRIR_AVEC: &str = "hyprdesk-portail-ouvrir-avec";

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MOuvrir {
    /// Un clic : la ligne choisie.
    Choisir(usize),
    /// Un double clic : la ligne ouverte.
    OuvrirLigne(usize),
    Ouvrir,
    Annulé,
    Toujours(bool),
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

/// Une application de la liste : son identifiant, son nom, son icône.
struct Ligne {
    id: String,
    nom: String,
    icône: Option<Icône>,
}

/// Les lignes de la carte, dans l'ordre de `portal_appchooser::liste`, et
/// leurs icônes (lues du thème d'icônes : hors du fil de l'interface du
/// socle, dans celui de la carte).
fn lignes(
    choices: &[String],
    demande: &crate::portal_appchooser::Demande,
    apps: &[crate::launch::AppInfo],
    défaut: Option<&str>,
) -> Vec<Ligne> {
    crate::portal_appchooser::liste(choices, demande, apps, défaut)
        .into_iter()
        .map(|a| Ligne {
            id: a.id.clone(),
            nom: a.name.clone(),
            icône: a
                .icon
                .as_deref()
                .and_then(|i| crate::launch::lookup_icon(i, None, 32))
                .as_deref()
                .map(icône_de),
        })
        .collect()
}

/// La carte « Ouvrir avec » : ce qui est ouvert, la liste des applications
/// (icône, nom ; la dernière choisie d'abord), « Toujours ouvrir avec » pour
/// un type connu, « Annuler » et « Ouvrir ».
struct OuvrirAvec {
    look: Look,
    demande: crate::portal_appchooser::Demande,
    apps: Vec<crate::launch::AppInfo>,
    défaut: Option<String>,
    lignes: Vec<Ligne>,
    sélection: Option<usize>,
    toujours: bool,
    maj: tokio::sync::watch::Receiver<Vec<String>>,
    décision: Arc<Mutex<Option<(String, bool)>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl OuvrirAvec {
    fn ouvrir(&mut self, i: Option<usize>) -> Task<MOuvrir> {
        let Some(l) = i.and_then(|i| self.lignes.get(i)) else {
            return Task::none();
        };
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((l.id.clone(), self.toujours));
        iced::exit()
    }

    fn sélectionner(&mut self, i: Option<usize>) -> Task<MOuvrir> {
        self.sélection = i;
        match i {
            Some(i) => iced::widget::operation::snap_to(
                LISTE_OUVRIR_AVEC,
                iced::widget::operation::RelativeOffset {
                    x: None,
                    y: Some(crate::portal_appchooser::défilement(i, self.lignes.len())),
                },
            ),
            None => Task::none(),
        }
    }

    fn update(&mut self, msg: MOuvrir) -> Task<MOuvrir> {
        use crate::portal_appchooser as pa;
        match msg {
            MOuvrir::Choisir(i) => {
                self.sélection = Some(i);
                Task::none()
            }
            MOuvrir::OuvrirLigne(i) => self.ouvrir(Some(i)),
            // Entrée ouvre : la carte vient du geste « Ouvrir avec » de
            // l'utilisateur, et ne lance que l'application choisie.
            MOuvrir::Ouvrir | MOuvrir::Touche(Touche::Entrée) => self.ouvrir(self.sélection),
            MOuvrir::Annulé | MOuvrir::Touche(Touche::Échap) => iced::exit(),
            MOuvrir::Touche(Touche::Haut) => {
                self.sélectionner(pa::déplacer(self.sélection, -1, self.lignes.len()))
            }
            MOuvrir::Touche(Touche::Bas) => {
                self.sélectionner(pa::déplacer(self.sélection, 1, self.lignes.len()))
            }
            MOuvrir::Toujours(on) => {
                self.toujours = on;
                Task::none()
            }
            MOuvrir::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    return iced::exit();
                }
                // `UpdateChoices` : la liste reprise, la sélection gardée.
                if self.maj.has_changed().unwrap_or(false) {
                    let choices = self.maj.borrow_and_update().clone();
                    let avant = self
                        .sélection
                        .and_then(|i| self.lignes.get(i))
                        .map(|l| l.id.clone());
                    self.lignes =
                        lignes(&choices, &self.demande, &self.apps, self.défaut.as_deref());
                    let ids: Vec<&str> = self.lignes.iter().map(|l| l.id.as_str()).collect();
                    self.sélection = pa::garder_sélection_parmi(avant.as_deref(), &ids);
                }
                Task::none()
            }
            MOuvrir::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : annulée.
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MOuvrir> {
        use crate::portal_appchooser as pa;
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
        let titre = match pa::sujet(&self.demande) {
            Some(s) => crate::tr!("Ouvrir « {s} » avec", s = s).to_string(),
            None => titre_ouvrir_avec(),
        };
        let mut tête = column![
            text(titre)
                .font(l.title_font)
                .size(17)
                .color(c(r.fg, 1.0))
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(4);
        if let Some(t) = &self.demande.type_contenu {
            tête = tête.push(text(t.clone()).font(l.font).size(12).color(c(r.dim, 1.0)));
        }
        const ICÔNE: f32 = 28.0;
        let mut liste = column![].spacing(2);
        for (i, ligne) in self.lignes.iter().enumerate() {
            let choisie = self.sélection == Some(i);
            let icône: Element<'_, MOuvrir> = match &ligne.icône {
                Some(Icône::Svg(h)) => iced::widget::svg(h.clone())
                    .width(ICÔNE)
                    .height(ICÔNE)
                    .into(),
                Some(Icône::Image(h)) => image_widget(h.clone()).width(ICÔNE).height(ICÔNE).into(),
                None => iced::widget::Space::new().width(ICÔNE).height(ICÔNE).into(),
            };
            let couleur = if choisie { texte_b } else { r.fg };
            liste = liste.push(
                iced::widget::mouse_area(
                    container(
                        row![
                            icône,
                            text(ligne.nom.clone())
                                .font(l.font)
                                .size(14)
                                .color(c(couleur, 1.0))
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .padding([0, 10])
                    .height(pa::HAUTEUR_LIGNE as f32 - 2.0)
                    .width(Length::Fill)
                    .align_y(Alignment::Center)
                    .style(move |_t| iced::widget::container::Style {
                        background: choisie.then(|| c(fond_b, 1.0).into()),
                        border: Border {
                            radius: 8.0.into(),
                            width: 0.0,
                            color: Color::TRANSPARENT,
                        },
                        ..iced::widget::container::Style::default()
                    }),
                )
                .on_press(MOuvrir::Choisir(i))
                .on_double_click(MOuvrir::OuvrirLigne(i))
                .interaction(iced::mouse::Interaction::Pointer),
            );
        }
        let vues = self.lignes.len().clamp(1, pa::VISIBLES) as f32;
        let zone: Element<'_, MOuvrir> = if self.lignes.is_empty() {
            container(
                text(crate::i18n::tr(
                    "Aucune application installée n'ouvre ce contenu.",
                ))
                .font(l.font)
                .size(13)
                .color(c(r.dim, 1.0)),
            )
            .height(pa::HAUTEUR_LIGNE as f32)
            .align_y(Alignment::Center)
            .into()
        } else {
            iced::widget::scrollable(liste)
                .id(LISTE_OUVRIR_AVEC)
                .height(vues * pa::HAUTEUR_LIGNE as f32)
                .into()
        };
        let mut corps = column![tête, zone].spacing(12);
        if pa::toujours_possible(&self.demande) {
            corps = corps.push(
                iced::widget::checkbox(self.toujours)
                    .label(crate::i18n::tr(
                        "Toujours ouvrir ce type avec cette application",
                    ))
                    .font(l.font)
                    .text_size(13)
                    .on_toggle(MOuvrir::Toujours),
            );
        }
        corps = corps.push(iced::widget::Space::new().height(Length::Fill));
        let ouvrir = button(
            text(crate::i18n::tr("Ouvrir"))
                .font(l.font)
                .size(13)
                .color(c(texte_b, 1.0)),
        )
        .padding([8, 18])
        .style(move |_t, s| iced::widget::button::Style {
            background: Some(
                c(
                    fond_b,
                    if matches!(s, iced::widget::button::Status::Disabled) {
                        0.4
                    } else {
                        1.0
                    },
                )
                .into(),
            ),
            border: Border {
                radius: 10.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
            ..iced::widget::button::Style::default()
        })
        .on_press_maybe(self.sélection.map(|_| MOuvrir::Ouvrir));
        corps = corps.push(
            row![
                iced::widget::Space::new().width(Length::Fill),
                button(
                    text(crate::i18n::tr("Annuler"))
                        .font(l.font)
                        .size(13)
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
                .on_press(MOuvrir::Annulé),
                ouvrir,
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        container(corps)
            .padding(MARGE)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(c(l.bg, 1.0).into()),
                ..iced::widget::container::Style::default()
            })
            .into()
    }
}

/// La carte bloquante « Ouvrir avec » : `Some((id, toujours))` l'application
/// choisie (et la case « Toujours ouvrir avec »), `None` annulée.
fn ouvrir_avec_bloquant(
    demande: crate::portal_appchooser::Demande,
    choices: Vec<String>,
    maj: tokio::sync::watch::Receiver<Vec<String>>,
    qui: Demandeur,
    abandon: Arc<AtomicBool>,
) -> Option<(String, bool)> {
    use crate::portal_appchooser as pa;
    let décision: Arc<Mutex<Option<(String, bool)>>> = Default::default();
    let d = décision.clone();
    let apps = crate::launch::installed_apps();
    let défaut = demande
        .type_contenu
        .as_deref()
        .and_then(crate::launch::default_app);
    let départ = lignes(&choices, &demande, &apps, défaut.as_deref());
    let taille = pa::taille(départ.len(), pa::toujours_possible(&demande));
    préparer(&titre_ouvrir_avec(), taille, &qui);
    // `modal` de la spec : une demande non modale laisse l'application
    // utilisable (la fenêtre reste rattachée).
    let mut réglages = portal_fenetre::réglages(&titre_ouvrir_avec(), taille, &qui.parent);
    réglages.modal &= demande.modal;
    let départ = std::sync::Mutex::new(Some(départ));
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let lignes = départ
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .unwrap_or_default();
            let o = OuvrirAvec {
                look: look(),
                sélection: None,
                demande: demande.clone(),
                apps: apps.clone(),
                défaut: défaut.clone(),
                lignes,
                toujours: false,
                maj: maj.clone(),
                décision: décision.clone(),
                abandon: abandon.clone(),
                win: Some(win),
            };
            let sélection = o.lignes.first().map(|_| 0);
            (
                OuvrirAvec { sélection, ..o },
                Task::done(MOuvrir::NewBaseWindow {
                    settings: réglages.clone(),
                    id: win,
                }),
            )
        },
        || NAMESPACE.to_string(),
        OuvrirAvec::update,
        OuvrirAvec::view,
    )
    .title(|o: &OuvrirAvec, id| (o.win == Some(id)).then(titre_ouvrir_avec))
    .subscription(|_c| {
        iced::Subscription::batch([
            iced::window::close_events().map(MOuvrir::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MOuvrir::Touche)),
            iced::time::every(VEILLE).map(|_| MOuvrir::Veille),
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
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre la carte « Ouvrir avec » et attend : `Some(Some((id, toujours)))`
/// choisie, `Some(None)` annulée (bouton, Échap, fenêtre fermée), `None` la
/// demande abandonnée (`fini`). `maj` porte les listes d'`UpdateChoices`.
pub async fn ouvrir_avec(
    demande: crate::portal_appchooser::Demande,
    choices: Vec<String>,
    maj: tokio::sync::watch::Receiver<Vec<String>>,
    qui: Demandeur,
    fini: Fermeture,
) -> Option<Option<(String, bool)>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let abandon = Arc::new(AtomicBool::new(false));
    let a = abandon.clone();
    std::thread::spawn(move || {
        let _ = tx.send(Some(ouvrir_avec_bloquant(demande, choices, maj, qui, a)));
    });
    attendre(rx, fini, abandon).await
}
