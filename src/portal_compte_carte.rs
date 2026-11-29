//! Carte du portail Account (FDO.29, MLG-426) : une application demande le
//! nom et l'avatar de l'utilisateur ; la carte montre qui demande, la raison
//! qu'elle donne, ce qui serait partagé (l'avatar, le nom complet,
//! l'identifiant), et « Refuser » ou « Partager ».
//!
//! Une vraie fenêtre de dialogue ([`crate::portal_fenetre`]), rattachée à
//! l'application. Entrée ne partage pas : la demande ne suit pas toujours un
//! geste de l'utilisateur, et ce sont des données personnelles (comme la
//! carte Access). Échap, « Refuser » ou la fenêtre fermée ne partagent rien.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::{button, column, container, image as image_widget, row, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::compte::Compte;
use crate::config::Rgba;
use crate::portal_carte::{Look, MARGE, NAMESPACE, Touche, look, préparer, touche};
use crate::portal_compte as pc;
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_socle::Fermeture;

/// Cadence à laquelle la carte regarde si la demande a été abandonnée.
const VEILLE: Duration = Duration::from_millis(150);
/// Côté de l'avatar montré (logique), et de sa vignette (pixels, assez pour
/// un écran à 200 %).
const AVATAR: f32 = 64.0;
const VIGNETTE: u32 = 160;

fn titre() -> String {
    crate::i18n::tr("Informations personnelles").to_string()
}

/// Ce que reçoit la carte.
pub struct Entrée {
    /// Le nom de l'application qui demande.
    pub app: String,
    /// La raison qu'elle donne, nettoyée ([`pc::raison`]).
    pub raison: Option<String>,
    pub compte: Compte,
    pub qui: Demandeur,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub(crate) enum MCompte {
    Partager,
    Refuser,
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

/// La carte (sa vue sert aussi à la scène `compte` de `hyprdesk preview`).
pub(crate) struct Carte {
    look: Look,
    app: String,
    raison: Option<String>,
    nom: String,
    identifiant: String,
    /// La vignette de l'avatar ; sans, un disque à l'initiale du nom.
    avatar: Option<iced::widget::image::Handle>,
    décision: Arc<Mutex<Option<bool>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Carte {
    fn décider(&mut self, partager: bool) -> Task<MCompte> {
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(partager);
        iced::exit()
    }

    fn update(&mut self, msg: MCompte) -> Task<MCompte> {
        match msg {
            MCompte::Partager => self.décider(true),
            MCompte::Refuser | MCompte::Touche(Touche::Échap) => self.décider(false),
            // Entrée ne partage pas (voir l'en-tête du module).
            MCompte::Touche(Touche::Entrée | Touche::Haut | Touche::Bas) => Task::none(),
            MCompte::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            MCompte::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : refusé.
                    self.décider(false)
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MCompte> {
        if self.win != Some(id) {
            return iced::widget::Space::new().into();
        }
        self.vue()
    }

    /// Le contenu de la carte, hors de sa fenêtre.
    pub(crate) fn vue(&self) -> Element<'_, MCompte> {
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
        let avatar: Element<'_, MCompte> = match &self.avatar {
            Some(h) => image_widget(h.clone())
                .width(AVATAR)
                .height(AVATAR)
                .content_fit(iced::ContentFit::Cover)
                .border_radius(AVATAR / 2.0)
                .into(),
            None => container(
                text(crate::compte::initiale(&self.nom))
                    .font(l.title_font)
                    .size(26)
                    .color(c(texte_b, 1.0)),
            )
            .center(AVATAR)
            .style(move |_| iced::widget::container::Style {
                background: Some(c(fond_b, 1.0).into()),
                border: Border::default().rounded(AVATAR / 2.0),
                ..Default::default()
            })
            .into(),
        };
        let mut qui = column![
            text(self.nom.clone())
                .font(l.title_font)
                .size(16)
                .color(c(r.fg, 1.0)),
        ]
        .spacing(2);
        if self.identifiant != self.nom {
            qui = qui.push(
                text(self.identifiant.clone())
                    .font(l.font)
                    .size(13)
                    .color(c(r.dim, 1.0)),
            );
        }
        let mut corps = column![
            text(crate::tr!(
                "{app} demande votre nom et votre photo",
                app = self.app.as_str()
            ))
            .font(l.title_font)
            .size(17)
            .color(c(r.fg, 1.0)),
        ]
        .spacing(12);
        corps = corps.push(match &self.raison {
            Some(raison) => column![
                text(crate::i18n::tr("Raison donnée par l'application"))
                    .font(l.font)
                    .size(12)
                    .color(c(r.dim, 1.0)),
                text(raison.clone())
                    .font(l.font)
                    .size(13)
                    .color(c(r.fg, 1.0)),
            ]
            .spacing(2),
            None => column![
                text(crate::i18n::tr("L'application ne dit pas pourquoi."))
                    .font(l.font)
                    .size(12)
                    .color(c(r.dim, 1.0)),
            ],
        });
        corps = corps.push(
            row![avatar, qui.width(Length::Fill)]
                .spacing(14)
                .align_y(Alignment::Center),
        );
        corps = corps.push(
            text(if self.avatar.is_some() {
                crate::i18n::tr(
                    "Partager lui donne votre nom complet, votre identifiant et votre photo.",
                )
            } else {
                crate::i18n::tr("Partager lui donne votre nom complet et votre identifiant.")
            })
            .font(l.font)
            .size(12)
            .color(c(r.dim, 1.0)),
        );
        corps = corps.push(iced::widget::Space::new().height(Length::Fill));
        corps = corps.push(
            row![
                iced::widget::Space::new().width(Length::Fill),
                button(
                    text(crate::i18n::tr("Refuser"))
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
                .on_press(MCompte::Refuser),
                button(
                    text(crate::i18n::tr("Partager"))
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
                .on_press(MCompte::Partager),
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

/// Un avatar d'exemple (la scène `compte`) : un dégradé de deux teintes,
/// sans photo de personne.
fn avatar_d_exemple() -> iced::widget::image::Handle {
    let côté = 128u32;
    let mut px = Vec::with_capacity((côté * côté * 4) as usize);
    for y in 0..côté {
        for x in 0..côté {
            let t = (x + y) as f32 / (2 * côté) as f32;
            let mêler = |a: f32, b: f32| (a + (b - a) * t) as u8;
            px.extend([
                mêler(94.0, 236.0),
                mêler(129.0, 112.0),
                mêler(244.0, 160.0),
                255,
            ]);
        }
    }
    iced::widget::image::Handle::from_rgba(côté, côté, px)
}

/// Une carte d'exemple (la scène `compte` de `hyprdesk preview`) : un
/// logiciel de recettes demande le compte factice `identifiant`, avec sa
/// raison.
pub(crate) fn exemple(look: Look, identifiant: &str) -> Carte {
    Carte {
        look,
        app: "Recettes".into(),
        raison: Some(
            "Pour signer de votre nom les recettes que vous partagez avec vos amis.".into(),
        ),
        nom: "Camille Martin".into(),
        identifiant: identifiant.into(),
        avatar: Some(avatar_d_exemple()),
        décision: Default::default(),
        abandon: Default::default(),
        win: None,
    }
}

/// La carte bloquante : `Some(true)` partagé, `Some(false)` refusé, `None`
/// si elle n'a pas pu s'ouvrir ou que la demande a été abandonnée.
fn bloquant(e: Entrée, abandon: Arc<AtomicBool>) -> Option<bool> {
    let décision: Arc<Mutex<Option<bool>>> = Default::default();
    let d = décision.clone();
    let taille = pc::taille(e.raison.as_deref());
    préparer(&titre(), taille, &e.qui);
    let avatar = e
        .compte
        .avatar
        .as_deref()
        .and_then(|p| crate::compte::vignette(p, VIGNETTE));
    let Entrée {
        app,
        raison,
        compte,
        qui,
    } = e;
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let carte = Carte {
                look: look(),
                app: app.clone(),
                raison: raison.clone(),
                nom: compte.nom.clone(),
                identifiant: compte.identifiant.clone(),
                avatar: avatar.clone(),
                décision: décision.clone(),
                abandon: abandon.clone(),
                win: Some(win),
            };
            (
                carte,
                Task::done(MCompte::NewBaseWindow {
                    settings: portal_fenetre::réglages(&titre(), taille, &qui.parent),
                    id: win,
                }),
            )
        },
        || NAMESPACE.to_string(),
        Carte::update,
        Carte::view,
    )
    .title(|c: &Carte, id| (c.win == Some(id)).then(titre))
    .subscription(|_c| {
        iced::Subscription::batch([
            iced::window::close_events().map(MCompte::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MCompte::Touche)),
            iced::time::every(VEILLE).map(|_| MCompte::Veille),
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
    if let Err(e) = r.run() {
        tracing::warn!("portail compte : carte non ouverte : {e}");
    }
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre la carte et attend : `Some(true)` partagé, `Some(false)` refusé
/// (bouton, Échap, fenêtre fermée), `None` la demande abandonnée (`fini`)
/// ou la carte impossible à ouvrir.
pub async fn demander(e: Entrée, fini: Fermeture) -> Option<bool> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let abandon = Arc::new(AtomicBool::new(false));
    let a = abandon.clone();
    std::thread::spawn(move || {
        let _ = tx.send(bloquant(e, a));
    });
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
