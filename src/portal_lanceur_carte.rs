//! Carte du portail DynamicLauncher (FDO.33, MLG-430) : une application
//! propose d'ajouter un lanceur ; la carte montre son icône, le nom à
//! modifier (si l'application le permet), l'adresse d'une application web,
//! et « Annuler » ou « Ajouter ».
//!
//! Une vraie fenêtre de dialogue ([`crate::portal_fenetre`]), rattachée à
//! l'application. Le champ du nom a le focus à l'ouverture ; Entrée dans le
//! champ ajoute (la demande suit toujours un geste de l'utilisateur dans
//! l'application : « Installer comme application »…), un nom vide grise
//! « Ajouter ». Échap, « Annuler » ou la fenêtre fermée n'ajoutent rien.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::{button, column, container, image as image_widget, row, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_carte::{Look, MARGE, NAMESPACE, Touche, look, préparer, touche};
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_lanceur::{self as pl, Format, Icône, Options};
use crate::portal_socle::Fermeture;

/// Cadence à laquelle la carte regarde si la demande a été abandonnée.
const VEILLE: Duration = Duration::from_millis(150);
/// Taille de l'icône montrée (logique).
const TAILLE_ICÔNE: f32 = 64.0;

const CHAMP: &str = "hyprdesk-portail-lanceur-nom";

fn titre() -> String {
    crate::i18n::tr("Ajouter un lanceur").to_string()
}

/// Ce que reçoit la carte.
pub struct Entrée {
    /// Le nom de l'application qui demande.
    pub app: String,
    /// Le nom proposé pour le lanceur.
    pub nom: String,
    pub options: Options,
    /// L'icône reçue, si elle est montrable.
    pub icône: Option<Icône>,
    /// L'icône de repli (celle de l'application, ou une icône générique).
    pub repli: Option<std::path::PathBuf>,
    pub qui: Demandeur,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub(crate) enum MLanceur {
    Nom(String),
    Ajouter,
    Annuler,
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

#[derive(Clone)]
enum Image {
    Svg(iced::widget::svg::Handle),
    Bitmap(iced::widget::image::Handle),
}

fn image_de(i: &Icône) -> Image {
    match i.format {
        Format::Svg => Image::Svg(iced::widget::svg::Handle::from_memory(i.octets.clone())),
        Format::Png | Format::Jpeg => {
            Image::Bitmap(iced::widget::image::Handle::from_bytes(i.octets.clone()))
        }
    }
}

fn image_du_fichier(p: &std::path::Path) -> Image {
    if p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
    {
        Image::Svg(iced::widget::svg::Handle::from_path(p))
    } else {
        Image::Bitmap(iced::widget::image::Handle::from_path(p))
    }
}

/// La carte (sa vue sert aussi à la scène `lanceur` de `hyprdesk preview`).
pub(crate) struct Carte {
    look: Look,
    app: String,
    proposé: String,
    nom: String,
    options: Options,
    image: Option<Image>,
    décision: Arc<Mutex<Option<Option<String>>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Carte {
    fn nom_final(&self) -> Option<String> {
        pl::nom_final(&self.proposé, Some(&self.nom), self.options.nom_modifiable)
    }

    fn décider(&mut self, d: Option<String>) -> Task<MLanceur> {
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
        iced::exit()
    }

    fn update(&mut self, msg: MLanceur) -> Task<MLanceur> {
        match msg {
            MLanceur::Nom(n) => {
                if self.options.nom_modifiable {
                    self.nom = n;
                }
                Task::none()
            }
            MLanceur::Ajouter => match self.nom_final() {
                Some(n) => self.décider(Some(n)),
                None => Task::none(),
            },
            // Entrée hors du champ (nom fixe) : n'ajoute pas, comme la
            // carte Access ; dans le champ, `on_submit` ajoute.
            MLanceur::Touche(Touche::Entrée | Touche::Haut | Touche::Bas) => Task::none(),
            MLanceur::Annuler | MLanceur::Touche(Touche::Échap) => self.décider(None),
            MLanceur::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            MLanceur::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : annulée.
                    self.décider(None)
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MLanceur> {
        if self.win != Some(id) {
            return iced::widget::Space::new().into();
        }
        self.vue()
    }

    /// Le contenu de la carte, hors de sa fenêtre.
    pub(crate) fn vue(&self) -> Element<'_, MLanceur> {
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
        let icône: Element<'_, MLanceur> = match &self.image {
            Some(Image::Svg(h)) => iced::widget::svg(h.clone())
                .width(TAILLE_ICÔNE)
                .height(TAILLE_ICÔNE)
                .into(),
            Some(Image::Bitmap(h)) => image_widget(h.clone())
                .width(TAILLE_ICÔNE)
                .height(TAILLE_ICÔNE)
                .content_fit(iced::ContentFit::Contain)
                .into(),
            None => iced::widget::Space::new()
                .width(TAILLE_ICÔNE)
                .height(TAILLE_ICÔNE)
                .into(),
        };
        let nom: Element<'_, MLanceur> = if self.options.nom_modifiable {
            let vide = self.nom_final().is_none();
            text_input(&self.proposé, &self.nom)
                .id(CHAMP)
                .font(l.font)
                .size(15)
                .padding([7, 10])
                .on_input(MLanceur::Nom)
                .on_submit(MLanceur::Ajouter)
                .style(move |_, s| iced::widget::text_input::Style {
                    background: c(l.bg, 1.0).into(),
                    border: Border::default().rounded(8).width(1).color(
                        if matches!(s, iced::widget::text_input::Status::Focused { .. }) {
                            c(r.focus, 1.0)
                        } else if vide {
                            c(r.error, 1.0)
                        } else {
                            c(r.edge, 1.0)
                        },
                    ),
                    icon: c(r.fg, 1.0),
                    placeholder: c(r.dim, 1.0),
                    value: c(r.fg, 1.0),
                    selection: c(r.focus, 0.4),
                })
                .into()
        } else {
            text(self.proposé.clone())
                .font(l.title_font)
                .size(16)
                .color(c(r.fg, 1.0))
                .into()
        };
        let mut tête = column![
            text(crate::i18n::tr("Nom du lanceur"))
                .font(l.font)
                .size(12)
                .color(c(r.dim, 1.0)),
            nom,
        ]
        .spacing(4);
        if self.options.nom_modifiable && self.nom_final().is_none() {
            tête = tête.push(
                text(crate::i18n::tr("Donnez-lui un nom."))
                    .font(l.font)
                    .size(12)
                    .color(c(r.error, 1.0)),
            );
        }
        let mut corps = column![
            text(crate::tr!(
                "{app} propose d'ajouter ce lanceur",
                app = self.app.as_str()
            ))
            .font(l.title_font)
            .size(17)
            .color(c(r.fg, 1.0)),
            row![icône, tête.width(Length::Fill)]
                .spacing(14)
                .align_y(Alignment::Center),
        ]
        .spacing(12);
        if let Some(cible) = &self.options.cible {
            let qui = pl::hôte(cible).unwrap_or_else(|| cible.clone());
            corps = corps.push(
                column![
                    text(crate::tr!("Application web : {site}", site = qui.as_str()))
                        .font(l.font)
                        .size(13)
                        .color(c(r.fg, 1.0)),
                    text(cible.clone())
                        .font(l.font)
                        .size(12)
                        .color(c(r.dim, 1.0)),
                ]
                .spacing(2),
            );
        }
        corps = corps.push(
            text(crate::i18n::tr(
                "Il paraîtra aussitôt dans le Lanceur, d'où vous pourrez l'épingler au dock.",
            ))
            .font(l.font)
            .size(12)
            .color(c(r.dim, 1.0)),
        );
        corps = corps.push(iced::widget::Space::new().height(Length::Fill));
        let permis = self.nom_final().is_some();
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
                .on_press(MLanceur::Annuler),
                button(
                    text(crate::i18n::tr("Ajouter"))
                        .font(l.font)
                        .size(13)
                        .color(c(texte_b, if permis { 1.0 } else { 0.5 })),
                )
                .padding([8, 18])
                .style(move |_t, _s| iced::widget::button::Style {
                    background: Some(c(fond_b, if permis { 1.0 } else { 0.4 }).into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: 0.0,
                        color: Color::TRANSPARENT,
                    },
                    ..iced::widget::button::Style::default()
                })
                .on_press_maybe(permis.then_some(MLanceur::Ajouter)),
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

/// Une carte d'exemple (la scène `lanceur` de `hyprdesk preview`) : une
/// application web proposée par un navigateur, le nom à modifier.
pub(crate) fn exemple(look: Look) -> Carte {
    let options = Options {
        type_: pl::Type::Webapp,
        cible: Some("https://video.exemple.org/accueil".into()),
        ..Options::default()
    };
    // L'icône reçue d'une application web : un SVG en mémoire, comme le
    // portail la passe (les scènes d'aperçu ne chargent pas le thème).
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="4" y="4" width="56" height="56" rx="14" fill="#e5484d"/><path d="M26 20 L46 32 L26 44 Z" fill="#fff"/></svg>"##;
    let image = Some(image_de(&Icône {
        format: Format::Svg,
        octets: svg.to_vec(),
        taille: None,
    }));
    Carte {
        look,
        app: "Navigateur".into(),
        proposé: "Vidéo".into(),
        nom: "Vidéo".into(),
        options,
        image,
        décision: Default::default(),
        abandon: Default::default(),
        win: None,
    }
}

/// La carte bloquante : `Some(Some(nom))` ajouté, `Some(None)` annulé,
/// `None` si elle n'a pas pu s'ouvrir ou que la demande a été abandonnée.
fn bloquant(e: Entrée, abandon: Arc<AtomicBool>) -> Option<Option<String>> {
    let décision: Arc<Mutex<Option<Option<String>>>> = Default::default();
    let d = décision.clone();
    let taille = pl::taille(&e.options);
    préparer(&titre(), taille, &e.qui);
    let image = e
        .icône
        .as_ref()
        .map(image_de)
        .or_else(|| e.repli.as_deref().map(image_du_fichier));
    let Entrée {
        app,
        nom,
        options,
        qui,
        ..
    } = e;
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let carte = Carte {
                look: look(),
                app: app.clone(),
                proposé: nom.clone(),
                nom: nom.clone(),
                options: options.clone(),
                image: image.clone(),
                décision: décision.clone(),
                abandon: abandon.clone(),
                win: Some(win),
            };
            let focus = if options.nom_modifiable {
                iced::widget::operation::focus(CHAMP)
            } else {
                Task::none()
            };
            (
                carte,
                Task::batch([
                    Task::done(MLanceur::NewBaseWindow {
                        settings: portal_fenetre::réglages(&titre(), taille, &qui.parent),
                        id: win,
                    }),
                    focus,
                ]),
            )
        },
        || NAMESPACE.to_string(),
        Carte::update,
        Carte::view,
    )
    .title(|c: &Carte, id| (c.win == Some(id)).then(titre))
    .subscription(|_c| {
        iced::Subscription::batch([
            iced::window::close_events().map(MLanceur::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MLanceur::Touche)),
            iced::time::every(VEILLE).map(|_| MLanceur::Veille),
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
        tracing::warn!("portail lanceur : carte non ouverte : {e}");
    }
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre la carte et attend : `Some(Some(nom))` ajouté, `Some(None)` annulé
/// (bouton, Échap, fenêtre fermée), `None` la demande abandonnée (`fini`)
/// ou la carte impossible à ouvrir.
pub async fn confirmer(e: Entrée, fini: Fermeture) -> Option<Option<String>> {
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
