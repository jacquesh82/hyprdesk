//! Carte du portail Usb (FDO.36, MLG-433) : une application demande à
//! ouvrir un ou plusieurs périphériques USB ; la carte nomme l'application
//! et chaque périphérique (fabricant et produit d'après udev, identifiants,
//! accès demandé), propose « Se souvenir de ce choix », et « Refuser » ou
//! « Autoriser ». Plusieurs périphériques : une case chacun, tous cochés.
//!
//! Une vraie fenêtre de dialogue ([`crate::portal_fenetre`]), rattachée à
//! l'application. Entrée n'autorise pas : un accès direct au matériel ne se
//! donne pas d'une touche (comme la carte Access). Échap, « Refuser » ou la
//! fenêtre fermée n'autorisent rien.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::{button, checkbox, column, container, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_carte::{Look, MARGE, NAMESPACE, Touche, look, préparer, touche};
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_socle::Fermeture;
use crate::portal_usb::{self as pu, Périphérique};
use crate::portal_usb_bus::Choix;

/// Cadence à laquelle la carte regarde si la demande a été abandonnée.
const VEILLE: Duration = Duration::from_millis(150);

fn titre() -> String {
    crate::i18n::tr("Accès à un périphérique USB").to_string()
}

/// Ce que reçoit la carte.
pub struct Entrée {
    /// Le nom de l'application qui demande.
    pub app: String,
    /// « Se souvenir de ce choix » proposé (une application avec un
    /// identifiant, un périphérique que udev nomme).
    pub retenable: bool,
    pub périphériques: Vec<Périphérique>,
    pub qui: Demandeur,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub(crate) enum MUsb {
    Autoriser,
    Refuser,
    Case(usize, bool),
    Retenir(bool),
    Touche(Touche),
    Veille,
    Closed(iced::window::Id),
}

/// La carte (sa vue sert aussi à la scène `usb` de `hyprdesk preview`).
pub(crate) struct Carte {
    look: Look,
    app: String,
    retenable: bool,
    périphériques: Vec<Périphérique>,
    /// Les cases cochées, une par périphérique.
    cochés: Vec<bool>,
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
            retenable: e.retenable,
            cochés: vec![true; e.périphériques.len()],
            périphériques: e.périphériques.clone(),
            retenir: false,
            décision,
            abandon: Default::default(),
            win: None,
        }
    }

    fn décider(&mut self, c: Option<Choix>) -> Task<MUsb> {
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        iced::exit()
    }

    fn autorisés(&self) -> Vec<usize> {
        self.cochés
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| c.then_some(i))
            .collect()
    }

    fn update(&mut self, msg: MUsb) -> Task<MUsb> {
        match msg {
            MUsb::Autoriser => {
                let autorisés = self.autorisés();
                if autorisés.is_empty() {
                    return Task::none();
                }
                let retenir = self.retenable && self.retenir;
                self.décider(Some(Choix {
                    autorisés, retenir
                }))
            }
            MUsb::Refuser | MUsb::Touche(Touche::Échap) => self.décider(None),
            MUsb::Case(i, on) => {
                if let Some(c) = self.cochés.get_mut(i) {
                    *c = on;
                }
                Task::none()
            }
            MUsb::Retenir(on) => {
                self.retenir = on;
                Task::none()
            }
            // Entrée n'autorise pas (voir l'en-tête du module).
            MUsb::Touche(Touche::Entrée | Touche::Haut | Touche::Bas) => Task::none(),
            MUsb::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            MUsb::Closed(id) => {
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

    fn view(&self, id: iced::window::Id) -> Element<'_, MUsb> {
        if self.win != Some(id) {
            return iced::widget::Space::new().into();
        }
        self.vue()
    }

    /// Le contenu de la carte, hors de sa fenêtre.
    pub(crate) fn vue(&self) -> Element<'_, MUsb> {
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
        let plusieurs = self.périphériques.len() > 1;
        let tête = match self.périphériques.as_slice() {
            [p] => crate::tr!(
                "{app} veut utiliser « {nom} »",
                app = self.app.as_str(),
                nom = p.nom()
            ),
            v => crate::tr!(
                "{app} veut utiliser {n} périphériques USB",
                app = self.app.as_str(),
                n = v.len()
            ),
        };
        let écriture = self.périphériques.iter().any(|p| p.écriture);
        let note = if écriture {
            crate::i18n::tr(
                "L'application pourra lire et écrire directement sur le périphérique tant qu'il reste branché.",
            )
        } else {
            crate::i18n::tr(
                "L'application pourra lire directement le périphérique tant qu'il reste branché.",
            )
        };
        let mut liste = column![].spacing(10);
        for (i, p) in self.périphériques.iter().enumerate() {
            let accès = if p.écriture {
                crate::i18n::tr("lecture et écriture")
            } else {
                crate::i18n::tr("lecture seule")
            };
            let détail: Vec<String> = [p.ids(), Some(accès.to_string()), p.fichier.clone()]
                .into_iter()
                .flatten()
                .collect();
            let fiche = column![
                text(p.nom())
                    .font(l.title_font)
                    .size(15)
                    .color(c(r.fg, 1.0)),
                text(détail.join(" · "))
                    .font(l.font)
                    .size(12)
                    .color(c(r.dim, 1.0)),
            ]
            .spacing(2)
            .width(Length::Fill);
            let ligne: Element<'_, MUsb> = if plusieurs {
                row![
                    checkbox(self.cochés.get(i).copied().unwrap_or(false))
                        .on_toggle(move |on| MUsb::Case(i, on)),
                    fiche,
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            } else {
                fiche.into()
            };
            liste = liste.push(ligne);
        }
        let mut corps = column![
            text(tête).font(l.title_font).size(17).color(c(r.fg, 1.0)),
            text(note).font(l.font).size(12).color(c(r.dim, 1.0)),
            scrollable(liste).height(Length::Fill),
        ]
        .spacing(12);
        if self.retenable {
            corps = corps.push(
                checkbox(self.retenir)
                    .label(crate::tr!(
                        "Se souvenir de ce choix pour {app}",
                        app = self.app.as_str()
                    ))
                    .font(l.font)
                    .text_size(13)
                    .on_toggle(MUsb::Retenir),
            );
        }
        let peut = self.cochés.iter().any(|&c| c);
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
                .on_press(MUsb::Refuser),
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
                .on_press_maybe(peut.then_some(MUsb::Autoriser)),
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

/// Les périphériques d'exemple (la scène `usb`) : une carte de
/// développement en écriture et une clé de sécurité en lecture.
pub(crate) fn périphériques_d_exemple() -> Vec<Périphérique> {
    vec![
        Périphérique {
            id: "e1".into(),
            fabricant: Some("Arduino SA".into()),
            produit: Some("Uno R3 (CDC ACM)".into()),
            vid: Some("2341".into()),
            pid: Some("0043".into()),
            série: Some("exemple".into()),
            fichier: Some("/dev/bus/usb/003/007".into()),
            écriture: true,
        },
        Périphérique {
            id: "e2".into(),
            fabricant: Some("Yubico.com".into()),
            produit: Some("Yubikey 4/5 OTP+U2F+CCID".into()),
            vid: Some("1050".into()),
            pid: Some("0407".into()),
            série: None,
            fichier: Some("/dev/bus/usb/003/009".into()),
            écriture: false,
        },
    ]
}

/// Une carte d'exemple (la scène `usb` de `hyprdesk preview`) : un
/// logiciel de cartes électroniques demande deux périphériques factices.
pub(crate) fn exemple(look: Look) -> Carte {
    let e = Entrée {
        app: "Atelier de cartes".into(),
        retenable: true,
        périphériques: périphériques_d_exemple(),
        qui: Demandeur::default(),
    };
    Carte::nouvelle(look, &e, Default::default())
}

/// La carte bloquante : `Some(Some(choix))` autorisé, `Some(None)` refusé,
/// `None` si elle n'a pas pu s'ouvrir ou que la demande a été abandonnée.
fn bloquant(e: Entrée, abandon: Arc<AtomicBool>) -> Option<Option<Choix>> {
    let décision: Arc<Mutex<Option<Option<Choix>>>> = Default::default();
    let d = décision.clone();
    let taille = pu::taille(e.périphériques.len(), e.retenable);
    préparer(&titre(), taille, &e.qui);
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let mut carte = Carte::nouvelle(look(), &e, décision.clone());
            carte.abandon = abandon.clone();
            carte.win = Some(win);
            (
                carte,
                Task::done(MUsb::NewBaseWindow {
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
            iced::window::close_events().map(MUsb::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MUsb::Touche)),
            iced::time::every(VEILLE).map(|_| MUsb::Veille),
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
        tracing::warn!("portail usb : carte non ouverte : {e}");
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

    fn carte(n: usize, retenable: bool) -> Carte {
        let mut v = périphériques_d_exemple();
        v.truncate(n);
        let e = Entrée {
            app: "Atelier".into(),
            retenable,
            périphériques: v,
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
        let mut c = carte(2, true);
        let _ = c.update(MUsb::Case(0, false));
        let _ = c.update(MUsb::Retenir(true));
        let _ = c.update(MUsb::Autoriser);
        assert_eq!(
            décision(&c),
            Some(Some(Choix {
                autorisés: vec![1],
                retenir: true
            }))
        );
    }

    #[test]
    fn rien_de_coché_n_autorise_rien() {
        let mut c = carte(2, true);
        let _ = c.update(MUsb::Case(0, false));
        let _ = c.update(MUsb::Case(1, false));
        let _ = c.update(MUsb::Autoriser);
        assert_eq!(décision(&c), None);
    }

    #[test]
    fn entrée_n_autorise_pas_échap_refuse() {
        let mut c = carte(1, true);
        let _ = c.update(MUsb::Touche(Touche::Entrée));
        assert_eq!(décision(&c), None);
        let _ = c.update(MUsb::Touche(Touche::Échap));
        assert_eq!(décision(&c), Some(None));
    }

    #[test]
    fn retenir_seulement_si_proposé() {
        let mut c = carte(1, false);
        let _ = c.update(MUsb::Retenir(true));
        let _ = c.update(MUsb::Autoriser);
        assert_eq!(
            décision(&c),
            Some(Some(Choix {
                autorisés: vec![0],
                retenir: false
            }))
        );
    }
}
