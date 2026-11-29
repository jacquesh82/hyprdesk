//! Dialogue de liaison du portail GlobalShortcuts (FDO.34, MLG-431, étape 3) :
//! une application demande des raccourcis globaux jamais vus, hyprdesk
//! propose une touche pour chacun (la préférence de l'application si elle
//! est libre, sinon une voisine libre) et dit en clair ce qui tient déjà une
//! combinaison — un raccourci de hyprdesk, de Hyprland, ou d'une autre
//! application.
//!
//! Une vraie fenêtre de dialogue ([`crate::portal_fenetre`]), rattachée à
//! l'application. « Changer » saisit une autre touche : le temps de la
//! saisie, Hyprland passe dans la submap vide `hyprdesk-capture` (comme
//! Réglages → Raccourcis), pour que la combinaison arrive au dialogue au lieu
//! de déclencher l'action en place ; la submap d'avant est rendue à la fin de
//! la saisie, à la fermeture et à l'abandon. « Lier » n'est permis que sans
//! conflit ; « Ne pas lier » retient les raccourcis sans touche (rien n'est
//! redemandé) ; « Annuler », Échap ou la fenêtre fermée ne retiennent rien.
//! Entrée ne lie pas : la demande ne suit pas toujours un geste de
//! l'utilisateur (comme la carte Access).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_carte::{Look, MARGE, NAMESPACE, look, préparer};
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_raccourcis::{self as gs, Choix, Ligne, Occupé};
use crate::portal_socle::Fermeture;

/// Cadence à laquelle le dialogue regarde si la demande a été abandonnée.
const VEILLE: Duration = Duration::from_millis(150);
/// Une saisie sans touche rend la main après ce délai (comme Réglages).
const SAISIE_MAX: Duration = Duration::from_secs(15);

fn titre() -> String {
    crate::i18n::tr("Raccourcis globaux").to_string()
}

/// Ce que reçoit le dialogue.
pub struct Entrée {
    /// Identité de l'application (`app_id`, ou `programme:<nom>`).
    pub app: String,
    /// Son nom à montrer.
    pub nom: String,
    pub lignes: Vec<Ligne>,
    pub occupés: Vec<Occupé>,
    pub qui: Demandeur,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MLiaison {
    Changer(usize),
    SansTouche(usize),
    Clé(Key, Physical, Modifiers),
    Lier,
    NePasLier,
    Annuler,
    Veille,
    Closed(iced::window::Id),
}

/// La submap de Hyprland le temps d'une saisie.
trait Submap {
    fn courante(&self) -> String;
    fn poser(&self, nom: Option<&str>);
}

struct Hyprland;

impl Submap for Hyprland {
    fn courante(&self) -> String {
        crate::hypr::current_submap()
    }
    fn poser(&self, nom: Option<&str>) {
        crate::hypr::set_submap(nom);
    }
}

/// La saisie d'une touche : la ligne visée, la submap à rendre, l'heure de
/// début. Rendre la submap est garanti à la fin de la saisie comme à la
/// fermeture du dialogue (`Drop`).
struct Saisie<S: Submap> {
    hypr: S,
    ligne: Option<usize>,
    retour: Option<String>,
    début: Instant,
}

impl<S: Submap> Saisie<S> {
    fn new(hypr: S) -> Self {
        Saisie {
            hypr,
            ligne: None,
            retour: None,
            début: Instant::now(),
        }
    }

    fn commencer(&mut self, i: usize) {
        if self.ligne.is_none() {
            self.retour = gs::submap_de_retour(&self.hypr.courante());
            self.hypr.poser(Some(crate::hypr::CAPTURE_SUBMAP));
        }
        self.ligne = Some(i);
        self.début = Instant::now();
    }

    fn finir(&mut self) {
        if self.ligne.take().is_some() {
            self.hypr.poser(self.retour.as_deref());
        }
    }

    fn expirée(&self) -> bool {
        self.ligne.is_some() && self.début.elapsed() > SAISIE_MAX
    }
}

impl<S: Submap> Drop for Saisie<S> {
    fn drop(&mut self) {
        self.finir();
    }
}

struct Dialogue {
    look: Look,
    app: String,
    nom: String,
    lignes: Vec<Ligne>,
    occupés: Vec<Occupé>,
    saisie: Saisie<Hyprland>,
    erreur: Option<String>,
    décision: Arc<Mutex<Option<Option<Choix>>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Dialogue {
    fn liable(&self) -> bool {
        gs::liable(&self.lignes, &self.app, &self.occupés)
    }

    fn décider(&mut self, d: Option<Choix>) -> Task<MLiaison> {
        self.saisie.finir();
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
        iced::exit()
    }

    fn update(&mut self, msg: MLiaison) -> Task<MLiaison> {
        match msg {
            MLiaison::Changer(i) => {
                self.erreur = None;
                self.saisie.commencer(i);
                Task::none()
            }
            MLiaison::SansTouche(i) => {
                self.saisie.finir();
                if let Some(l) = self.lignes.get_mut(i) {
                    l.combo.clear();
                }
                Task::none()
            }
            MLiaison::Clé(key, physical, mods) => {
                let plain = !(mods.logo() || mods.alt() || mods.control() || mods.shift());
                let échap = key == Key::Named(Named::Escape) && plain;
                let Some(i) = self.saisie.ligne else {
                    // Hors saisie : Échap annule, Entrée ne lie pas.
                    return if échap {
                        self.décider(None)
                    } else {
                        Task::none()
                    };
                };
                if échap {
                    self.erreur = None;
                    self.saisie.finir();
                    return Task::none();
                }
                match crate::ui::plugins::keys::combo_of(&key, &physical, mods) {
                    Ok(None) => Task::none(),
                    Err(e) => {
                        self.erreur = Some(e);
                        Task::none()
                    }
                    Ok(Some(c)) => {
                        self.erreur = None;
                        if let Some(l) = self.lignes.get_mut(i) {
                            l.combo = c;
                        }
                        self.saisie.finir();
                        Task::none()
                    }
                }
            }
            MLiaison::Lier => {
                if self.liable() {
                    let lignes = self.lignes.clone();
                    self.décider(Some(Choix::Lier(lignes)))
                } else {
                    Task::none()
                }
            }
            MLiaison::NePasLier => self.décider(Some(Choix::NePasLier)),
            MLiaison::Annuler => self.décider(None),
            MLiaison::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    self.saisie.finir();
                    iced::exit()
                } else {
                    if self.saisie.expirée() {
                        self.saisie.finir();
                    }
                    Task::none()
                }
            }
            MLiaison::Closed(id) => {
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

    fn view(&self, id: iced::window::Id) -> Element<'_, MLiaison> {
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
        let secondaire = move |label: String, msg: Option<MLiaison>| {
            button(text(label).font(l.font).size(13).color(c(r.fg, 1.0)))
                .padding([6, 14])
                .style(move |_t, _s| iced::widget::button::Style {
                    background: Some(Color::TRANSPARENT.into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: c(r.edge, 1.0),
                    },
                    ..iced::widget::button::Style::default()
                })
                .on_press_maybe(msg)
        };
        let mut liste = column![].spacing(10);
        for (i, ligne) in self.lignes.iter().enumerate() {
            let quoi = if ligne.description.is_empty() {
                ligne.id.clone()
            } else {
                ligne.description.clone()
            };
            let en_saisie = self.saisie.ligne == Some(i);
            let touche: String = if en_saisie {
                crate::i18n::tr("Tapez la combinaison… (Échap : garder l'ancienne)").to_string()
            } else if ligne.combo.is_empty() {
                crate::i18n::tr("Sans touche").to_string()
            } else {
                gs::description_de_touche(&ligne.combo)
            };
            let conflits = gs::conflits_de_ligne(&self.lignes, i, &self.app, &self.occupés);
            let mut infos = column![
                text(quoi).font(l.font).size(14).color(c(r.fg, 1.0)),
                text(touche)
                    .font(if en_saisie { l.font } else { l.title_font })
                    .size(13)
                    .color(c(if en_saisie { r.focus } else { r.fg }, 1.0)),
            ]
            .spacing(3);
            if en_saisie && let Some(e) = &self.erreur {
                infos = infos.push(text(e.clone()).font(l.font).size(12).color(c(r.error, 1.0)));
            }
            for p in &conflits {
                infos = infos.push(
                    text(gs::texte_conflit(p))
                        .font(l.font)
                        .size(12)
                        .color(c(r.warning, 1.0)),
                );
            }
            // La préférence de l'application était prise : le dire.
            if conflits.is_empty()
                && !en_saisie
                && let Some(p) = &ligne.préférée
                && !ligne.combo.is_empty()
                && !crate::keymap::norm(p)
                    .zip(crate::keymap::norm(&ligne.combo))
                    .is_some_and(|(a, b)| crate::binds_file::same_combo(&a, &b))
            {
                infos = infos.push(
                    text(crate::tr!(
                        "{touche} demandée, déjà prise : une voisine libre est proposée",
                        touche = gs::description_de_touche(p)
                    ))
                    .font(l.font)
                    .size(12)
                    .color(c(r.dim, 1.0)),
                );
            }
            let changer = secondaire(
                crate::i18n::tr("Changer").to_string(),
                (!en_saisie).then_some(MLiaison::Changer(i)),
            );
            let sans = secondaire(
                crate::i18n::tr("Sans touche").to_string(),
                (en_saisie || !ligne.combo.is_empty()).then_some(MLiaison::SansTouche(i)),
            );
            liste = liste.push(
                row![infos.width(Length::Fill), changer, sans]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
        }
        let liable = self.liable();
        let corps = column![
            text(crate::tr!(
                "{nom} demande des raccourcis globaux",
                nom = self.nom.as_str()
            ))
            .font(l.title_font)
            .size(17)
            .color(c(r.fg, 1.0)),
            text(crate::i18n::tr(
                "Ils marcheront partout, même quand l'application n'a pas le focus. Vous pourrez les changer dans Réglages → Clavier et souris → Clavier."
            ))
            .font(l.font)
            .size(12)
            .color(c(r.dim, 1.0)),
            scrollable(liste).height(Length::Fill),
            row![
                secondaire(
                    crate::i18n::tr("Annuler").to_string(),
                    Some(MLiaison::Annuler)
                ),
                iced::widget::Space::new().width(Length::Fill),
                secondaire(
                    crate::i18n::tr("Ne pas lier").to_string(),
                    Some(MLiaison::NePasLier)
                ),
                button(
                    text(crate::i18n::tr("Lier"))
                        .font(l.font)
                        .size(13)
                        .color(c(texte_b, if liable { 1.0 } else { 0.5 })),
                )
                .padding([8, 18])
                .style(move |_t, _s| iced::widget::button::Style {
                    background: Some(c(fond_b, if liable { 1.0 } else { 0.4 }).into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: 0.0,
                        color: Color::TRANSPARENT,
                    },
                    ..iced::widget::button::Style::default()
                })
                .on_press_maybe(liable.then_some(MLiaison::Lier)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(12);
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

/// Le dialogue bloquant : `Some(Some(choix))`, `Some(None)` annulé, `None`
/// s'il n'a pas pu s'ouvrir ou que la demande a été abandonnée.
fn bloquant(e: Entrée, abandon: Arc<AtomicBool>) -> Option<Option<Choix>> {
    let décision: Arc<Mutex<Option<Option<Choix>>>> = Default::default();
    let d = décision.clone();
    let taille = gs::taille_du_dialogue(e.lignes.len());
    préparer(&titre(), taille, &e.qui);
    let Entrée {
        app,
        nom,
        lignes,
        occupés,
        qui,
    } = e;
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let dlg = Dialogue {
                look: look(),
                app: app.clone(),
                nom: nom.clone(),
                lignes: lignes.clone(),
                occupés: occupés.clone(),
                saisie: Saisie::new(Hyprland),
                erreur: None,
                décision: décision.clone(),
                abandon: abandon.clone(),
                win: Some(win),
            };
            (
                dlg,
                Task::done(MLiaison::NewBaseWindow {
                    settings: portal_fenetre::réglages(&titre(), taille, &qui.parent),
                    id: win,
                }),
            )
        },
        || NAMESPACE.to_string(),
        Dialogue::update,
        Dialogue::view,
    )
    .title(|d: &Dialogue, id| (d.win == Some(id)).then(titre))
    .subscription(|_d| {
        iced::Subscription::batch([
            iced::window::close_events().map(MLiaison::Closed),
            iced::event::listen_with(|e, _, _| match e {
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    ..
                }) => Some(MLiaison::Clé(key, physical_key, modifiers)),
                _ => None,
            }),
            iced::time::every(VEILLE).map(|_| MLiaison::Veille),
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
        tracing::warn!("portail raccourcis : dialogue non ouvert : {e}");
    }
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre le dialogue de liaison et attend : `Some(Some(choix))` lié ou « Ne
/// pas lier », `Some(None)` annulé (bouton, Échap, fenêtre fermée), `None`
/// la demande abandonnée (`fini`) ou le dialogue impossible à ouvrir.
pub async fn lier(e: Entrée, fini: Fermeture) -> Option<Option<Choix>> {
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
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Une submap d'essai : ce qui a été posé, dans l'ordre.
    #[derive(Clone, Default)]
    struct Banc {
        courante: Rc<RefCell<String>>,
        posées: Rc<RefCell<Vec<Option<String>>>>,
    }

    impl Submap for Banc {
        fn courante(&self) -> String {
            self.courante.borrow().clone()
        }
        fn poser(&self, nom: Option<&str>) {
            *self.courante.borrow_mut() = nom.unwrap_or("").to_string();
            self.posées.borrow_mut().push(nom.map(str::to_string));
        }
    }

    /// La submap de capture le temps de la saisie, celle d'avant rendue à la
    /// fin, et à la fermeture du dialogue en pleine saisie.
    #[test]
    fn submap_tenue_pendant_la_saisie() {
        let banc = Banc::default();
        *banc.courante.borrow_mut() = crate::hypr::SUBMAP.into();
        let mut s = Saisie::new(banc.clone());
        s.commencer(0);
        // Une autre ligne en pleine saisie : la submap n'est pas reposée.
        s.commencer(1);
        assert_eq!(s.ligne, Some(1));
        assert_eq!(banc.courante(), crate::hypr::CAPTURE_SUBMAP);
        s.finir();
        s.finir();
        assert_eq!(banc.courante(), crate::hypr::SUBMAP);
        assert_eq!(
            *banc.posées.borrow(),
            vec![
                Some(crate::hypr::CAPTURE_SUBMAP.to_string()),
                Some(crate::hypr::SUBMAP.to_string())
            ]
        );
        assert!(!s.expirée());
        // Hors bureau (aucune submap) : rendue à rien ; fermé en pleine
        // saisie : rendue quand même.
        let banc = Banc::default();
        {
            let mut s = Saisie::new(banc.clone());
            s.commencer(0);
            assert_eq!(banc.courante(), crate::hypr::CAPTURE_SUBMAP);
        }
        assert_eq!(*banc.posées.borrow().last().unwrap(), None);
        // Jamais commencée : rien posé.
        let banc = Banc::default();
        drop(Saisie::new(banc.clone()));
        assert!(banc.posées.borrow().is_empty());
    }
}
