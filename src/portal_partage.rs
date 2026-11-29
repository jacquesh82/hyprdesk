//! Sélecteur du partage d'écran (FDO.31, MLG-428) : la carte au thème que
//! xdg-desktop-portal-hyprland ouvre quand une application demande à
//! partager l'écran (`hyprdesk-portal --selecteur-partage`, nommé dans
//! `xdph.conf` par le lanceur de [`crate::portal_screencast`]).
//!
//! xdph lance ce sélecteur et attend sa sortie : la carte montre les écrans
//! et les fenêtres en vignettes (grim, comme l'Exposé) et une zone à tracer
//! (slurp) ; « Partager » écrit le choix sur la sortie standard au format de
//! xdph, « Annuler », Échap ou la fenêtre fermée n'écrivent rien (le partage
//! est refusé). La case « Permettre à … de reprendre ce partage » rend le
//! drapeau `r` : xdph donne alors à l'application un jeton que le frontend
//! garde, et la demande suivante ne repasse pas par la carte.
//!
//! La carte est une vraie fenêtre de dialogue ([`crate::portal_fenetre`]),
//! centrée sur l'application qui demande, retrouvée par les objets du
//! frontend ([`crate::portal_screencast::demandeurs`]) : xdph ne passe au
//! sélecteur ni l'`app_id` ni la fenêtre de l'application.

use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use iced::widget::{
    button, checkbox, column, container, image as image_widget, row, scrollable, text,
};
use iced::{Alignment, Border, Color, ContentFit, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::portal_carte::{Look, MARGE, NAMESPACE, Touche, look, préparer, touche};
use crate::portal_fenetre::{self, Demandeur};
use crate::portal_screencast::{self as sc, Choix, Fenêtre, Écran};

/// Taille de la fenêtre (logique).
const TAILLE: (u32, u32) = (720, 540);
/// Taille d'une vignette (points) et tuiles par rangée.
const VIGNETTE: (f32, f32) = (196.0, 118.0);
const PAR_RANGÉE: usize = 3;
/// Outil de tracé de la zone.
const SLURP: &str = "slurp";

fn titre() -> String {
    crate::i18n::tr("Partager l'écran").to_string()
}

/// Ce que la carte propose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Onglet {
    Écrans,
    Fenêtres,
    Zone,
}

/// Une tuile : ce qu'elle choisit, son nom, sa ligne d'aide, sa vignette.
#[derive(Clone)]
struct Tuile {
    choix: Choix,
    nom: String,
    aide: String,
    vignette: Option<iced::widget::image::Handle>,
}

/// Ce que reçoit la carte.
struct Entrée {
    application: String,
    écrans: Vec<Écran>,
    tuiles_écrans: Vec<Tuile>,
    tuiles_fenêtres: Vec<Tuile>,
    reprise: bool,
    qui: Demandeur,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MPartage {
    Onglet(Onglet),
    Choisir(Choix),
    Tracer,
    Tracée(Option<Choix>),
    Reprise(bool),
    Partager,
    Annuler,
    Touche(Touche),
    Closed(iced::window::Id),
}

struct Partage {
    look: Look,
    application: String,
    écrans: Vec<Écran>,
    tuiles_écrans: Vec<Tuile>,
    tuiles_fenêtres: Vec<Tuile>,
    onglet: Onglet,
    choix: Option<Choix>,
    zone: Option<Choix>,
    slurp: bool,
    en_tracé: bool,
    reprise: bool,
    décision: Arc<Mutex<Option<(Choix, bool)>>>,
    win: Option<iced::window::Id>,
}

/// Trace la zone avec slurp (bloquant) : la zone dans l'écran, ou rien
/// (Échap, slurp en échec).
fn tracer(écrans: &[Écran]) -> Option<Choix> {
    let out = std::process::Command::new(SLURP)
        .args(["-f", sc::FORMAT_SLURP])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    sc::zone_de_slurp(&String::from_utf8_lossy(&out.stdout), écrans)
}

impl Partage {
    fn partager(&mut self) -> Task<MPartage> {
        match self.choix.clone() {
            Some(c) => {
                *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some((c, self.reprise));
                iced::exit()
            }
            None => Task::none(),
        }
    }

    fn update(&mut self, msg: MPartage) -> Task<MPartage> {
        match msg {
            MPartage::Onglet(o) => {
                self.onglet = o;
                Task::none()
            }
            MPartage::Choisir(c) => {
                self.choix = Some(c);
                Task::none()
            }
            MPartage::Tracer => {
                if !self.slurp || self.en_tracé {
                    return Task::none();
                }
                self.en_tracé = true;
                let écrans = self.écrans.clone();
                Task::perform(
                    async move {
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(tracer(&écrans));
                        });
                        rx.await.ok().flatten()
                    },
                    MPartage::Tracée,
                )
            }
            MPartage::Tracée(z) => {
                self.en_tracé = false;
                if z.is_some() {
                    self.zone = z.clone();
                    self.choix = z;
                }
                Task::none()
            }
            MPartage::Reprise(on) => {
                self.reprise = on;
                Task::none()
            }
            // Entrée partage le choix fait (une tuile choisie à la souris ou
            // une zone tracée), rien sans choix.
            MPartage::Partager | MPartage::Touche(Touche::Entrée) => self.partager(),
            // Flèches : la tuile suivante ou précédente de la page.
            MPartage::Touche(t @ (Touche::Haut | Touche::Bas)) => {
                let tuiles = match self.onglet {
                    Onglet::Écrans => &self.tuiles_écrans,
                    Onglet::Fenêtres => &self.tuiles_fenêtres,
                    Onglet::Zone => return Task::none(),
                };
                let ici = tuiles
                    .iter()
                    .position(|x| Some(&x.choix) == self.choix.as_ref());
                if let Some(i) = sc::voisine(ici, tuiles.len(), t == Touche::Bas) {
                    self.choix = Some(tuiles[i].choix.clone());
                }
                Task::none()
            }
            MPartage::Annuler | MPartage::Touche(Touche::Échap) => iced::exit(),
            MPartage::Closed(id) => {
                if self.win == Some(id) {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MPartage> {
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
        let accent = c(r.button, 1.0);
        let sous_titre = crate::tr!(
            "{a} demande à voir votre écran. Choisissez ce qu'il verra.",
            a = self.application.clone()
        )
        .to_string();
        let tête = column![
            text(titre())
                .font(l.title_font)
                .size(17)
                .color(c(r.fg, 1.0)),
            text(sous_titre).font(l.font).size(13).color(c(r.fg, 0.9)),
        ]
        .spacing(4);

        // Onglets : segments, celui de la page à l'accent.
        let onglet = |o: Onglet, libellé: &str| {
            let actif = self.onglet == o;
            let fg = if actif {
                c(r.on_button, 1.0)
            } else {
                c(r.fg, 1.0)
            };
            button(
                text(crate::i18n::tr(libellé).to_string())
                    .font(l.font)
                    .size(13)
                    .color(fg),
            )
            .padding([6, 16])
            .style(move |_t, _s| iced::widget::button::Style {
                background: Some(if actif { accent } else { Color::TRANSPARENT }.into()),
                border: Border {
                    radius: 8.0.into(),
                    width: if actif { 0.0 } else { 1.0 },
                    color: c(r.edge, 1.0),
                },
                ..iced::widget::button::Style::default()
            })
            .on_press(MPartage::Onglet(o))
        };
        let onglets = row![
            onglet(Onglet::Écrans, "Écrans"),
            onglet(Onglet::Fenêtres, "Fenêtres"),
            onglet(Onglet::Zone, "Zone"),
        ]
        .spacing(8);

        let tuile = |t: &Tuile| -> Element<'_, MPartage> {
            let choisie = self.choix.as_ref() == Some(&t.choix);
            let vignette: Element<'_, MPartage> = match &t.vignette {
                Some(h) => image_widget(h.clone())
                    .width(VIGNETTE.0)
                    .height(VIGNETTE.1)
                    .content_fit(ContentFit::Contain)
                    .into(),
                None => container(
                    text(t.nom.chars().take(1).collect::<String>())
                        .size(28)
                        .color(c(r.dim, 1.0)),
                )
                .width(VIGNETTE.0)
                .height(VIGNETTE.1)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_t| iced::widget::container::Style {
                    background: Some(c(r.edge, 0.25).into()),
                    border: Border {
                        radius: 6.0.into(),
                        ..Border::default()
                    },
                    ..iced::widget::container::Style::default()
                })
                .into(),
            };
            button(
                column![
                    vignette,
                    text(t.nom.clone())
                        .font(l.font)
                        .size(12)
                        .color(c(r.fg, 1.0))
                        .wrapping(iced::widget::text::Wrapping::None),
                    text(t.aide.clone())
                        .font(l.font)
                        .size(11)
                        .color(c(r.dim, 1.0))
                        .wrapping(iced::widget::text::Wrapping::None),
                ]
                .spacing(4)
                .width(VIGNETTE.0),
            )
            .padding(6)
            .clip(true)
            .style(move |_t, _s| iced::widget::button::Style {
                background: Some(
                    if choisie {
                        c(r.button, 0.18)
                    } else {
                        Color::TRANSPARENT
                    }
                    .into(),
                ),
                border: Border {
                    radius: 10.0.into(),
                    width: 2.0,
                    color: if choisie { accent } else { Color::TRANSPARENT },
                },
                ..iced::widget::button::Style::default()
            })
            .on_press(MPartage::Choisir(t.choix.clone()))
            .into()
        };
        let grille = |tuiles: &[Tuile], vide: &str| -> Element<'_, MPartage> {
            if tuiles.is_empty() {
                return text(crate::i18n::tr(vide).to_string())
                    .font(l.font)
                    .size(13)
                    .color(c(r.dim, 1.0))
                    .into();
            }
            let mut g = column![].spacing(10);
            for rangée in tuiles.chunks(PAR_RANGÉE) {
                let mut ligne = row![].spacing(10);
                for t in rangée {
                    ligne = ligne.push(tuile(t));
                }
                g = g.push(ligne);
            }
            scrollable(g).height(Length::Fill).into()
        };
        let page: Element<'_, MPartage> = match self.onglet {
            Onglet::Écrans => grille(&self.tuiles_écrans, "Aucun écran à partager."),
            Onglet::Fenêtres => grille(&self.tuiles_fenêtres, "Aucune fenêtre à partager."),
            Onglet::Zone => {
                let mut p = column![
                    text(crate::i18n::tr("Tracez la zone à partager sur l'écran : l'application ne verra qu'elle.").to_string())
                        .font(l.font)
                        .size(13)
                        .color(c(r.fg, 1.0)),
                ]
                .spacing(12);
                if self.slurp {
                    let libellé = if self.zone.is_some() {
                        "Tracer une autre zone…"
                    } else {
                        "Tracer la zone…"
                    };
                    let mut b = button(
                        text(crate::i18n::tr(libellé).to_string())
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
                    });
                    if !self.en_tracé {
                        b = b.on_press(MPartage::Tracer);
                    }
                    p = p.push(b);
                } else {
                    p = p.push(
                        text(crate::tr!("{o} n'est pas installé", o = SLURP).to_string())
                            .font(l.font)
                            .size(13)
                            .color(c(r.warning, 1.0)),
                    );
                }
                if let Some(Choix::Zone {
                    écran,
                    x,
                    y,
                    largeur,
                    hauteur,
                }) = &self.zone
                {
                    let choisie = self.choix == self.zone;
                    let ligne = crate::tr!(
                        "{e} : {l} × {h} à ({x}, {y})",
                        e = écran.clone(),
                        l = largeur.to_string(),
                        h = hauteur.to_string(),
                        x = x.to_string(),
                        y = y.to_string()
                    )
                    .to_string();
                    let z = self.zone.clone();
                    p = p.push(
                        button(text(ligne).font(l.font).size(13).color(c(r.fg, 1.0)))
                            .padding([8, 12])
                            .style(move |_t, _s| iced::widget::button::Style {
                                background: Some(
                                    if choisie {
                                        c(r.button, 0.18)
                                    } else {
                                        Color::TRANSPARENT
                                    }
                                    .into(),
                                ),
                                border: Border {
                                    radius: 10.0.into(),
                                    width: 2.0,
                                    color: if choisie { accent } else { c(r.edge, 1.0) },
                                },
                                ..iced::widget::button::Style::default()
                            })
                            .on_press_maybe(z.map(MPartage::Choisir)),
                    );
                }
                p.height(Length::Fill).into()
            }
        };

        let case = checkbox(self.reprise)
            .label(
                crate::tr!(
                    "Permettre à {a} de reprendre ce partage sans redemander",
                    a = self.application.clone()
                )
                .to_string(),
            )
            .font(l.font)
            .text_size(13)
            .on_toggle(MPartage::Reprise);
        let mut partager = button(
            text(crate::i18n::tr("Partager").to_string())
                .font(l.font)
                .size(13)
                .color(c(r.on_button, 1.0)),
        )
        .padding([8, 18])
        .style(move |_t, s| iced::widget::button::Style {
            background: Some(
                c(
                    r.button,
                    if s == iced::widget::button::Status::Disabled {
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
        });
        if self.choix.is_some() {
            partager = partager.on_press(MPartage::Partager);
        }
        let pied = row![
            case,
            iced::widget::Space::new().width(Length::Fill),
            button(
                text(crate::i18n::tr("Annuler").to_string())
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
            .on_press(MPartage::Annuler),
            partager,
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        container(column![tête, onglets, page, pied].spacing(14))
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

/// La carte (bloquante) : `Some((choix, reprise))` partagé, `None` refusé.
fn carte(e: Entrée) -> Option<(Choix, bool)> {
    let décision: Arc<Mutex<Option<(Choix, bool)>>> = Default::default();
    let d = décision.clone();
    préparer(&titre(), TAILLE, &e.qui);
    let slurp = crate::launch::executable(SLURP);
    let e = Arc::new(Mutex::new(Some(e)));
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let e = e.lock().unwrap_or_else(|p| p.into_inner()).take();
            let (application, écrans, tuiles_écrans, tuiles_fenêtres, reprise, parent) = match e {
                Some(e) => (
                    e.application,
                    e.écrans,
                    e.tuiles_écrans,
                    e.tuiles_fenêtres,
                    e.reprise,
                    e.qui.parent,
                ),
                None => Default::default(),
            };
            let p = Partage {
                look: look(),
                application,
                écrans,
                onglet: if tuiles_écrans.len() == 1 && !tuiles_fenêtres.is_empty() {
                    Onglet::Fenêtres
                } else {
                    Onglet::Écrans
                },
                tuiles_écrans,
                tuiles_fenêtres,
                choix: None,
                zone: None,
                slurp,
                en_tracé: false,
                reprise,
                décision: décision.clone(),
                win: Some(win),
            };
            (
                p,
                Task::done(MPartage::NewBaseWindow {
                    settings: portal_fenetre::réglages(&titre(), TAILLE, &parent),
                    id: win,
                }),
            )
        },
        || NAMESPACE.to_string(),
        Partage::update,
        Partage::view,
    )
    .title(|p: &Partage, id| (p.win == Some(id)).then(titre))
    .subscription(|_p| {
        iced::Subscription::batch([
            iced::window::close_events().map(MPartage::Closed),
            iced::event::listen_with(|e, _, _| touche(e).map(MPartage::Touche)),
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
    d.lock().unwrap_or_else(|p| p.into_inner()).take()
}

// --- Relevé avant la carte --------------------------------------------------

/// L'application qui demande, d'après l'arbre du frontend : son nom et de
/// quoi centrer la carte sur sa fenêtre. Inconnue : « Une application ».
fn qui_demande(clients: &serde_json::Value) -> (String, Demandeur) {
    let inconnue = || {
        (
            crate::i18n::tr("Une application").to_string(),
            Demandeur::default(),
        )
    };
    let Some(arbre) =
        crate::portal_relance::busctl(&["tree", "--list", "org.freedesktop.portal.Desktop"])
    else {
        return inconnue();
    };
    let [nom] = &sc::demandeurs(&arbre)[..] else {
        return inconnue();
    };
    let pid = crate::portal_relance::busctl(&[
        "call",
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetConnectionUnixProcessID",
        "s",
        nom,
    ])
    .and_then(|s| s.trim().strip_prefix("u ")?.trim().parse::<u32>().ok());
    let Some(pid) = pid else { return inconnue() };
    let classe = clients.as_array().and_then(|a| {
        a.iter()
            .filter(|c| c["pid"].as_i64() == Some(i64::from(pid)))
            .min_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX))
            .and_then(|c| c["class"].as_str().map(str::to_string))
    });
    let app_id = classe.clone().unwrap_or_else(|| {
        std::fs::read_to_string(format!("/proc/{pid}/comm"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    });
    let nom = crate::portal_access::nom_de_l_application(&app_id, &crate::launch::installed_apps());
    (
        nom,
        Demandeur {
            parent: portal_fenetre::Parent::Aucun,
            app_id,
            pid: Some(pid),
        },
    )
}

/// PNG de grim (bloquant) avec ces arguments, en image pour la carte.
fn grim(args: &[String]) -> Option<iced::widget::image::Handle> {
    let out = std::process::Command::new("grim")
        .args(args)
        .output()
        .ok()?;
    (out.status.success() && out.stdout.starts_with(b"\x89PNG"))
        .then(|| iced::widget::image::Handle::from_bytes(out.stdout))
}

/// Les tuiles des écrans et des fenêtres, vignettes prises en parallèle
/// (une capture : quelques dizaines de millisecondes). grim absent : tuiles
/// sans vignette.
fn tuiles(
    écrans: &[Écran],
    fenêtres: &[Fenêtre],
    clients: &serde_json::Value,
) -> (Vec<Tuile>, Vec<Tuile>) {
    let grim_là = crate::launch::executable("grim");
    let (lv, hv) = VIGNETTE;
    let fils_écrans: Vec<_> = écrans
        .iter()
        .map(|é| {
            let args = vec![
                "-s".to_string(),
                format!("{:.3}", sc::échelle_vignette(é.largeur, é.hauteur, lv, hv)),
                "-o".to_string(),
                é.nom.clone(),
                "-".to_string(),
            ];
            grim_là.then(|| std::thread::spawn(move || grim(&args)))
        })
        .collect();
    let fils_fenêtres: Vec<_> = fenêtres
        .iter()
        .map(|f| {
            let client = sc::client_de(f, clients);
            let taille = client.and_then(|c| {
                let s = c["size"].as_array()?;
                Some((s.first()?.as_i64()? as i32, s.get(1)?.as_i64()? as i32))
            });
            let args = client
                .and_then(|c| c["stableId"].as_str())
                .zip(taille)
                .and_then(|(id, (l, h))| {
                    crate::expose::capture_args(id, sc::échelle_vignette(l, h, lv, hv))
                });
            args.filter(|_| grim_là)
                .map(|a| std::thread::spawn(move || grim(&a)))
        })
        .collect();
    let joindre = |f: Option<std::thread::JoinHandle<Option<iced::widget::image::Handle>>>| {
        f.and_then(|f| f.join().ok().flatten())
    };
    let te = écrans
        .iter()
        .zip(fils_écrans)
        .map(|(é, f)| Tuile {
            choix: Choix::Écran(é.nom.clone()),
            nom: é.nom.clone(),
            aide: format!("{} × {}", é.largeur, é.hauteur),
            vignette: joindre(f),
        })
        .collect();
    let apps = crate::launch::installed_apps();
    let tf = fenêtres
        .iter()
        .zip(fils_fenêtres)
        .map(|(f, fil)| Tuile {
            choix: Choix::Fenêtre(f.handle),
            nom: f.nom().to_string(),
            aide: crate::portal_access::nom_de_l_application(&f.classe, &apps),
            vignette: joindre(fil),
        })
        .collect();
    (te, tf)
}

/// Le mode sélecteur de `hyprdesk-portal` : lit les listes de xdph, ouvre la
/// carte, écrit le choix sur la sortie standard. Toujours un succès pour
/// xdph : une sortie vide vaut refus.
pub fn sélecteur(args: &[String]) -> ExitCode {
    let var = |n: &str| std::env::var(n).unwrap_or_default();
    let écrans = sc::écrans(&var(sc::VAR_ÉCRANS));
    // Les dialogues de hyprdesk ne se partagent pas.
    let fenêtres: Vec<Fenêtre> = sc::fenêtres(&var(sc::VAR_FENÊTRES))
        .into_iter()
        .filter(|f| f.classe != portal_fenetre::CLASSE)
        .collect();
    let clients = hyprpanel_core::ipc::query_json("clients").unwrap_or_default();
    let (application, qui) = qui_demande(&clients);
    let (tuiles_écrans, tuiles_fenêtres) = tuiles(&écrans, &fenêtres, &clients);
    let entrée = Entrée {
        application,
        écrans,
        tuiles_écrans,
        tuiles_fenêtres,
        reprise: sc::reprise_par_défaut(args),
        qui,
    };
    let choix = carte(entrée);
    print!(
        "{}",
        sc::sortie(
            choix.as_ref().map(|(c, _)| c),
            choix.as_ref().is_some_and(|(_, r)| *r)
        )
    );
    ExitCode::SUCCESS
}
