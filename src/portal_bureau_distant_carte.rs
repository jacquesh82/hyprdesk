//! Carte du portail RemoteDesktop (FDO.32, MLG-429) : une application
//! demande à contrôler le bureau ; la carte la nomme, dit clairement ce
//! qu'elle pourra faire (taper et cliquer à la place de l'utilisateur),
//! propose une case par type demandé (Clavier, Pointeur, cochées), nomme
//! l'écran choisi au sélecteur de partage s'il y en a un, propose « Se
//! souvenir de ce choix » quand l'application le demande (`persist_mode`),
//! et « Refuser » ou « Autoriser ».
//!
//! Une vraie fenêtre de dialogue ([`crate::portal_fenetre`]), rattachée à
//! l'application. Entrée n'autorise pas : prendre la main sur le bureau ne
//! se donne pas d'une touche. Échap, « Refuser » ou la fenêtre fermée
//! n'autorisent rien.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::{button, checkbox, column, container, row, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_bureau_distant::{self as bd, CLAVIER, POINTEUR};
use crate::portal_bureau_distant_bus::Choix;
use crate::portal_carte::{Look, MARGE, NAMESPACE, Touche, look, préparer, touche};
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_socle::Fermeture;

/// Cadence à laquelle la carte regarde si la demande a été abandonnée.
const VEILLE: Duration = Duration::from_millis(150);

fn titre() -> String {
    crate::i18n::tr("Contrôle à distance").to_string()
}

/// Ce que reçoit la carte.
pub struct Entrée {
    /// Le nom de l'application qui demande.
    pub app: String,
    /// Les types proposés (ceux demandés, réduits aux disponibles).
    pub types: u32,
    /// L'écran choisi au sélecteur de partage, s'il y en a un.
    pub écran: Option<String>,
    /// « Se souvenir de ce choix » proposé (`persist_mode` non nul).
    pub retenable: bool,
    pub qui: Demandeur,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub(crate) enum MDistant {
    Autoriser,
    Refuser,
    Case(u32, bool),
    Retenir(bool),
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

/// La carte (sa vue sert aussi à la scène `bureau-distant` de
/// `hyprdesk preview`).
pub(crate) struct Carte {
    look: Look,
    app: String,
    /// Les types proposés.
    types: u32,
    /// Les types cochés.
    cochés: u32,
    écran: Option<String>,
    retenable: bool,
    retenir: bool,
    décision: Arc<Mutex<Option<Option<Choix>>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Carte {
    fn nouvelle(look: Look, e: &Entrée, décision: Arc<Mutex<Option<Option<Choix>>>>) -> Self {
        Carte {
            look,
            app: e.app.clone(),
            types: e.types,
            cochés: e.types,
            écran: e.écran.clone(),
            retenable: e.retenable,
            retenir: false,
            décision,
            abandon: Default::default(),
            win: None,
        }
    }

    fn décider(&mut self, c: Option<Choix>) -> Task<MDistant> {
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        iced::exit()
    }

    fn update(&mut self, msg: MDistant) -> Task<MDistant> {
        match msg {
            MDistant::Autoriser => {
                let types = self.cochés & self.types;
                if types == 0 {
                    return Task::none();
                }
                let retenir = self.retenable && self.retenir;
                self.décider(Some(Choix { types, retenir }))
            }
            MDistant::Refuser | MDistant::Touche(Touche::Échap) => self.décider(None),
            MDistant::Case(t, on) => {
                if self.types & t != 0 {
                    if on {
                        self.cochés |= t;
                    } else {
                        self.cochés &= !t;
                    }
                }
                Task::none()
            }
            MDistant::Retenir(on) => {
                self.retenir = on;
                Task::none()
            }
            // Entrée n'autorise pas (voir l'en-tête du module).
            MDistant::Touche(Touche::Entrée | Touche::Haut | Touche::Bas) => Task::none(),
            MDistant::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            MDistant::Closed(id) => {
                if self.win == Some(id) {
                    // Fermée par le compositeur : refusé.
                    self.décider(None)
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MDistant> {
        if self.win != Some(id) {
            return iced::widget::Space::new().into();
        }
        self.vue()
    }

    /// Le contenu de la carte, hors de sa fenêtre.
    pub(crate) fn vue(&self) -> Element<'_, MDistant> {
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
        let tête = crate::tr!("{app} veut contrôler ce bureau", app = self.app.as_str());
        let note = crate::tr!(
            "{app} pourra taper et cliquer à votre place tant que la session dure. N'autorisez qu'une application en qui vous avez confiance.",
            app = self.app.as_str()
        );
        let mut liste = column![].spacing(10);
        for t in bd::liste(self.types) {
            let (nom, détail) = match t {
                CLAVIER => (
                    crate::i18n::tr("Clavier"),
                    crate::i18n::tr("Taper du texte et des raccourcis"),
                ),
                POINTEUR => (
                    crate::i18n::tr("Pointeur"),
                    crate::i18n::tr("Déplacer le pointeur, cliquer et faire défiler"),
                ),
                _ => continue,
            };
            liste = liste.push(
                row![
                    checkbox(self.cochés & t != 0).on_toggle(move |on| MDistant::Case(t, on)),
                    column![
                        text(nom).font(l.title_font).size(15).color(c(r.fg, 1.0)),
                        text(détail).font(l.font).size(12).color(c(r.dim, 1.0)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        let mut corps = column![
            text(tête).font(l.title_font).size(17).color(c(r.fg, 1.0)),
            text(note).font(l.font).size(12).color(c(r.dim, 1.0)),
            liste,
        ]
        .spacing(12);
        if let Some(é) = &self.écran {
            corps = corps.push(
                text(crate::tr!("Écran montré : {ecran}", ecran = é.as_str()))
                    .font(l.font)
                    .size(13)
                    .color(c(r.fg, 1.0)),
            );
        }
        corps = corps.push(iced::widget::Space::new().height(Length::Fill));
        if self.retenable {
            corps = corps.push(
                checkbox(self.retenir)
                    .label(crate::tr!(
                        "Se souvenir de ce choix pour {app}",
                        app = self.app.as_str()
                    ))
                    .font(l.font)
                    .text_size(13)
                    .on_toggle(MDistant::Retenir),
            );
        }
        let peut = self.cochés & self.types != 0;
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
                .on_press(MDistant::Refuser),
                button(
                    text(crate::i18n::tr("Autoriser"))
                        .font(l.font)
                        .size(13)
                        .color(c(texte_b, if peut { 1.0 } else { 0.5 })),
                )
                .padding([8, 18])
                .style(move |_t, _s| iced::widget::button::Style {
                    background: Some(c(fond_b, if peut { 1.0 } else { 0.4 }).into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: 0.0,
                        color: Color::TRANSPARENT,
                    },
                    ..iced::widget::button::Style::default()
                })
                .on_press_maybe(peut.then_some(MDistant::Autoriser)),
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

/// L'entrée d'exemple (la scène `bureau-distant`) : un logiciel
/// d'assistance demande clavier et pointeur, avec l'écran DP-1.
fn entrée_d_exemple() -> Entrée {
    Entrée {
        app: "Assistance à distance".into(),
        types: bd::DISPONIBLES,
        écran: Some("DP-1".into()),
        retenable: true,
        qui: Demandeur::default(),
    }
}

/// La taille de la carte d'exemple.
pub(crate) fn taille_d_exemple() -> (u32, u32) {
    let e = entrée_d_exemple();
    bd::taille(e.types, e.écran.is_some(), e.retenable)
}

/// Une carte d'exemple (la scène `bureau-distant` de `hyprdesk preview`).
pub(crate) fn exemple(look: Look) -> Carte {
    Carte::nouvelle(look, &entrée_d_exemple(), Default::default())
}

/// La carte bloquante : `Some(Some(choix))` autorisé, `Some(None)` refusé,
/// `None` si elle n'a pas pu s'ouvrir ou que la demande a été abandonnée.
fn bloquant(e: Entrée, abandon: Arc<AtomicBool>) -> Option<Option<Choix>> {
    let décision: Arc<Mutex<Option<Option<Choix>>>> = Default::default();
    let d = décision.clone();
    let taille = bd::taille(e.types, e.écran.is_some(), e.retenable);
    préparer(&titre(), taille, &e.qui);
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let mut carte = Carte::nouvelle(look(), &e, décision.clone());
            carte.abandon = abandon.clone();
            carte.win = Some(win);
            (
                carte,
                Task::done(MDistant::NewBaseWindow {
                    settings: portal_fenetre::réglages(&titre(), taille, &e.qui.parent),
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
            iced::window::close_events().map(MDistant::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MDistant::Touche)),
            iced::time::every(VEILLE).map(|_| MDistant::Veille),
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
        tracing::warn!("portail bureau distant : carte non ouverte : {e}");
    }
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre la carte et attend : `Some(Some(choix))` autorisé, `Some(None)`
/// refusé (bouton, Échap, fenêtre fermée), `None` la demande abandonnée
/// (`fini`) ou la carte impossible à ouvrir.
pub async fn demander(e: Entrée, fini: Fermeture) -> Option<Option<Choix>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn carte(types: u32, retenable: bool) -> Carte {
        let e = Entrée {
            app: "Assistance".into(),
            types,
            écran: None,
            retenable,
            qui: Demandeur::default(),
        };
        Carte::nouvelle(
            Look {
                fg: Rgba(255, 255, 255, 255),
                bg: Rgba(20, 20, 20, 255),
                accent: Rgba(90, 140, 255, 255),
                font: iced::Font::DEFAULT,
                title_font: iced::Font::DEFAULT,
            },
            &e,
            Default::default(),
        )
    }

    fn décision(c: &Carte) -> Option<Option<Choix>> {
        c.décision.lock().unwrap().clone()
    }

    #[test]
    fn autoriser_rend_les_cases_cochées() {
        let mut c = carte(CLAVIER | POINTEUR, true);
        let _ = c.update(MDistant::Case(CLAVIER, false));
        let _ = c.update(MDistant::Retenir(true));
        let _ = c.update(MDistant::Autoriser);
        assert_eq!(
            décision(&c),
            Some(Some(Choix {
                types: POINTEUR,
                retenir: true
            }))
        );
    }

    #[test]
    fn rien_de_coché_n_autorise_rien() {
        let mut c = carte(CLAVIER | POINTEUR, false);
        let _ = c.update(MDistant::Case(CLAVIER, false));
        let _ = c.update(MDistant::Case(POINTEUR, false));
        let _ = c.update(MDistant::Autoriser);
        assert_eq!(décision(&c), None);
    }

    #[test]
    fn case_d_un_type_non_proposé_ignorée() {
        let mut c = carte(POINTEUR, false);
        let _ = c.update(MDistant::Case(CLAVIER, true));
        let _ = c.update(MDistant::Autoriser);
        assert_eq!(
            décision(&c),
            Some(Some(Choix {
                types: POINTEUR,
                retenir: false
            }))
        );
    }

    #[test]
    fn entrée_n_autorise_pas_échap_refuse() {
        let mut c = carte(CLAVIER, true);
        let _ = c.update(MDistant::Touche(Touche::Entrée));
        assert_eq!(décision(&c), None);
        let _ = c.update(MDistant::Touche(Touche::Échap));
        assert_eq!(décision(&c), Some(None));
    }

    #[test]
    fn retenir_seulement_si_proposé() {
        let mut c = carte(CLAVIER, false);
        let _ = c.update(MDistant::Retenir(true));
        let _ = c.update(MDistant::Autoriser);
        assert_eq!(
            décision(&c),
            Some(Some(Choix {
                types: CLAVIER,
                retenir: false
            }))
        );
    }

    /// Banc manuel (jamais dans verify.sh) : la carte en vraie fenêtre dans
    /// un Hyprland imbriqué jetable (`HYPRDESK_ESSAI_CARTE=1`, sinon rien ;
    /// `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY` et `HYPRLAND_INSTANCE_SIGNATURE`
    /// de l'imbriqué, jamais ceux de la session), abandonnée au bout de
    /// `HYPRDESK_ESSAI_CARTE_MS` (6000 par défaut) : la capture se prend
    /// pendant ce temps. Rien n'est cliqué : la réponse est l'abandon.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "banc : Hyprland imbriqué jetable"]
    async fn carte_en_vraie_fenetre() {
        if std::env::var("HYPRDESK_ESSAI_CARTE").as_deref() != Ok("1") {
            return;
        }
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        assert!(
            !rt.is_empty() && !rt.starts_with("/run/user/"),
            "XDG_RUNTIME_DIR de la session : banc refusé"
        );
        let ms = std::env::var("HYPRDESK_ESSAI_CARTE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(6000);
        let fini: Fermeture = Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        });
        let r = demander(entrée_d_exemple(), fini).await;
        println!("réponse de la carte : {r:?}");
        assert_eq!(r, None);
    }

    #[test]
    fn taille_d_exemple_avec_écran_et_reprise() {
        assert_eq!(taille_d_exemple(), bd::taille(bd::DISPONIBLES, true, true));
    }
}
