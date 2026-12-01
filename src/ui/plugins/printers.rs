//! Paquet intégré « Imprimantes et scanners » (MLG-488) : le volet des
//! Réglages Système de macOS. Les imprimantes de CUPS, leurs encres et
//! leurs travaux ; l'ajout sans pilote ; les scanners de SANE.
//!
//! Aligné sur ce que consomme le bureau (`crate::printers`, `crate::cups`) :
//! CUPS et IPP pour les files, IPP Everywhere et DNS-SD (Avahi) pour
//! l'ajout, l'imprimante par défaut de l'utilisateur dans
//! `~/.cups/lpoptions` (celle de la boîte d'impression et des
//! applications), SANE pour les scanners. Les gestes d'administration
//! passent par pkexec, donc par l'agent polkit de hyprdesk.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::path::PathBuf;

use iced::widget::{Space, button, column, container, pick_list, row, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::cups::{Encre, Imprimante};
use crate::printers::{self as pr, Etat, Mode, Scanners, Trouvée};

pub const INFO: PluginInfo = PluginInfo {
    id: "printers",
    label: "Imprimantes et scanners",
    icon: "printer",
    summary: "Imprimantes de CUPS (encres, travaux, ajout sans pilote) et scanners de SANE.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Printers(m)))
}

/// Résolutions proposées.
pub const RÉSOLUTIONS: [u32; 3] = [150, 300, 600];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dpi(pub u32);

impl std::fmt::Display for Dpi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ppp", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeChoix(pub Mode);

impl std::fmt::Display for ModeChoix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(match self.0 {
            Mode::Couleur => "Couleur",
            Mode::Gris => "Niveaux de gris",
        }))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub loaded: bool,
    pub etat: Option<Etat>,
    pub scanners: Scanners,
    /// Recherche sur le réseau : en cours, ou son résultat.
    pub searching: bool,
    pub found: Option<Result<Vec<Trouvée>, String>>,
    /// Ajout à la main.
    pub uri: String,
    pub name: String,
    /// Retrait armé : la file.
    pub confirm_remove: Option<String>,
    pub dpi: u32,
    pub mode: Mode,
    /// Numérisation en cours sur ce scanner.
    pub scanning: Option<String>,
    pub last_scan: Option<PathBuf>,
    pub busy: bool,
    pub issue: Option<(bool, String)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            loaded: false,
            etat: None,
            scanners: Scanners::Inconnu,
            searching: false,
            found: None,
            uri: String::new(),
            name: String::new(),
            confirm_remove: None,
            dpi: 300,
            mode: Mode::Couleur,
            scanning: None,
            last_scan: None,
            busy: false,
            issue: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<Etat>),
    ScannersLoaded(Scanners),
    Refresh,
    Default(String),
    TestPage(String),
    TestSent(Result<String, String>),
    Enable(String, bool),
    RemoveAsk(Option<String>),
    Remove(String),
    CancelJob(String),
    Search,
    Found(Result<Vec<Trouvée>, String>),
    Install(String, String, String),
    Uri(String),
    Name(String),
    AddManual,
    AvahiOn,
    Dpi(Dpi),
    Mode(ModeChoix),
    Scan(String),
    Scanned(Result<PathBuf, String>),
    OpenScan,
    Done(Result<(), String>, &'static str),
}

fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
    m: impl Fn(T) -> Msg + Send + 'static,
) -> Task<UiMsg> {
    Task::perform(
        async move { tokio::task::spawn_blocking(f).await.ok() },
        move |r| match r {
            Some(v) => wrap(m(v)),
            None => UiMsg::Noop,
        },
    )
}

/// Files et travaux, puis scanners (plus lents) à part.
pub fn load() -> Task<UiMsg> {
    Task::batch([load_cups(), blocking(pr::scanners, Msg::ScannersLoaded)])
}

fn load_cups() -> Task<UiMsg> {
    blocking(pr::lire, |e| Msg::Loaded(Box::new(e)))
}

fn run(f: impl FnOnce() -> Result<(), String> + Send + 'static, ok: &'static str) -> Task<UiMsg> {
    blocking(f, move |r| Msg::Done(r, ok))
}

/// Une couleur `#RRGGBB`.
fn couleur(hex: &str) -> Option<Color> {
    let h = hex.strip_prefix('#')?;
    let v = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some(Color::from_rgb8(v(0)?, v(2)?, v(4)?))
}

impl App {
    /// La jauge d'un consommable.
    fn printers_ink<'a>(&self, e: &'a Encre) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let fill = e.couleur.as_deref().and_then(couleur).unwrap_or(ink.accent);
        let empty = Color { a: 0.18, ..ink.dim };
        let level = e.niveau.unwrap_or(0) as u16;
        let bar = |w: u16, c: Color| {
            container(Space::new().height(6))
                .width(Length::FillPortion(w.max(1)))
                .style(move |_| container::Style {
                    background: Some(c.into()),
                    border: Border::default().rounded(3.0),
                    ..Default::default()
                })
        };
        let gauge: Element<'a, UiMsg> = match e.niveau {
            Some(_) => row![bar(level.max(1), fill), bar(100 - level.min(99), empty)]
                .width(Length::Fixed(120.0))
                .into(),
            None => row![bar(1, empty)].width(Length::Fixed(120.0)).into(),
        };
        row![
            text(e.nom.clone())
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fixed(200.0)),
            gauge,
            text(match e.niveau {
                Some(n) => format!("{n} %"),
                None => crate::i18n::tr("niveau inconnu").to_string(),
            })
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(ink.dim),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    pub(in crate::ui) fn printers_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self
            .panel
            .as_ref()
            .map(|p| &p.printers)
            .filter(|s| s.loaded)
        else {
            return crate::i18n::text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let warn = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning())
                .width(Length::Fill)
        };
        let btn = |label: &str,
                   m: Option<UiMsg>,
                   style: fn(&iced::Theme, button::Status) -> button::Style| {
            self.focusable(
                button(
                    text(crate::i18n::tr(label).to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 12])
                .style(style)
                .on_press_maybe(m),
            )
        };
        let idle = !s.busy;
        let mut col = column![].spacing(10);
        if s.busy {
            col = col.push(small(tr("En cours : une autorisation peut être demandée.")));
        }
        if let Some((ok, m)) = &s.issue {
            col = col.push(if *ok {
                small(m.clone())
            } else {
                warn(m.clone())
            });
        }
        let Some(e) = &s.etat else {
            return col.into();
        };

        // Imprimantes.
        col = col.push(self.section("Imprimantes"));
        let prêt = e.cups.état == crate::cups::État::Prêt;
        if e.cups.état != crate::cups::État::Prêt
            && e.cups.état != crate::cups::État::SansImprimante
        {
            col = col.push(warn(e.cups.état.texte()));
        }
        if prêt {
            for i in &e.cups.imprimantes {
                col = col.push(self.printers_row(s, e, i, idle));
            }
        } else if e.cups.état == crate::cups::État::SansImprimante {
            col = col.push(small(tr("Aucune imprimante : ajoutez-en une ci-dessous.")));
        }
        col = col.push(btn(
            "Actualiser",
            Some(wrap(Msg::Refresh)),
            button::secondary,
        ));

        // Travaux.
        if !e.travaux.is_empty() {
            col = col.push(self.section("Travaux en attente"));
            for t in &e.travaux {
                col = col.push(
                    row![
                        column![
                            text(t.id.clone())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(ink.fg),
                            small(crate::tr!(
                                "{qui} · {taille} · {date}",
                                qui = t.propriétaire.clone(),
                                taille = format!("{} Ko", t.octets.div_ceil(1024)),
                                date = t.date.clone()
                            )),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        btn(
                            "Annuler",
                            idle.then(|| wrap(Msg::CancelJob(t.id.clone()))),
                            button::secondary
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
        }

        // Ajouter.
        if e.cups.état == crate::cups::État::Prêt
            || e.cups.état == crate::cups::État::SansImprimante
        {
            col = col.push(self.section("Ajouter une imprimante"));
            match e.avahi {
                Some(true) if e.ippfind => {
                    col = col.push(btn(
                        if s.searching {
                            "Recherche…"
                        } else {
                            "Chercher sur le réseau"
                        },
                        (idle && !s.searching).then(|| wrap(Msg::Search)),
                        button::secondary,
                    ));
                }
                Some(true) => col = col.push(warn(tr(
                    "ippfind manque (outils IPP de CUPS) : la recherche sur le réseau est indisponible.",
                ))),
                Some(false) => {
                    col = col.push(
                        row![
                            warn(tr(
                                "La découverte des imprimantes du réseau (DNS-SD) est coupée : Avahi est arrêté.",
                            )),
                            btn(
                                "Allumer la découverte",
                                idle.then(|| wrap(Msg::AvahiOn)),
                                button::secondary
                            ),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    );
                }
                None => col = col.push(warn(tr(
                    "Avahi n'est pas installé : les imprimantes du réseau ne se découvrent pas (paquet avahi). L'adresse se saisit à la main.",
                ))),
            }
            match &s.found {
                Some(Err(er)) => col = col.push(warn(er.clone())),
                Some(Ok(v)) if v.is_empty() => {
                    col = col.push(small(tr("Aucune imprimante IPP trouvée sur le réseau.")))
                }
                Some(Ok(v)) => {
                    for t in v {
                        let installed = e.cups.imprimantes.iter().any(|i| i.adresse == t.uri);
                        let titre = if t.nom.is_empty() {
                            t.uri.clone()
                        } else {
                            t.nom.clone()
                        };
                        let mut info = column![
                            text(titre.clone())
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(ink.fg)
                        ]
                        .spacing(2);
                        info = info.push(small(if t.modèle.is_empty() {
                            t.uri.clone()
                        } else {
                            format!("{} · {}", t.modèle, t.uri)
                        }));
                        let file = pr::nom_de_file(&titre);
                        col = col.push(
                            row![
                                info.width(Length::Fill),
                                if installed {
                                    Element::from(small(tr("installée")).width(Length::Shrink))
                                } else {
                                    btn(
                                        "Ajouter",
                                        idle.then(|| {
                                            wrap(Msg::Install(file, t.uri.clone(), titre.clone()))
                                        }),
                                        button::primary,
                                    )
                                },
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        );
                    }
                }
                None => {}
            }
            let uri_ok = pr::adresse_ipp(&s.uri).is_some();
            col = col.push(
                self.field(
                    "Adresse",
                    "",
                    row![
                        self.focusable(
                            text_input(crate::i18n::tr("ipp://imprimante.local/ipp/print"), &s.uri)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .padding(6)
                                .width(Length::Fixed(300.0))
                                .on_input(|v| wrap(Msg::Uri(v))),
                        ),
                        self.focusable(
                            text_input(crate::i18n::tr("nom (facultatif)"), &s.name)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .padding(6)
                                .width(Length::Fixed(180.0))
                                .on_input(|v| wrap(Msg::Name(v))),
                        ),
                        btn(
                            "Ajouter",
                            (uri_ok && idle).then(|| wrap(Msg::AddManual)),
                            button::secondary
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ),
            );
            col = col.push(small(tr(
                "L'ajout se fait sans pilote, en IPP Everywhere : le standard des imprimantes AirPrint et Mopria, soit presque toutes celles vendues depuis 2010. Une imprimante qui ne le parle pas demande son pilote (gutenprint, hplip…) et system-config-printer.",
            )));
        }

        // Scanners.
        col = col.push(self.section("Scanners"));
        match &s.scanners {
            Scanners::Inconnu => col = col.push(small(tr("Recherche des scanners…"))),
            Scanners::Absent => col = col.push(warn(tr(
                "SANE n'est pas installé : les scanners ne se voient pas (paquet sane ; sane-airscan pour les scanners réseau eSCL et WSD).",
            ))),
            Scanners::Liste(v) if v.is_empty() => col = col.push(small(tr(
                "Aucun scanner trouvé. Un scanner réseau demande sane-airscan ; un scanner USB, son pilote SANE.",
            ))),
            Scanners::Liste(v) => {
                let dpis: Vec<Dpi> = RÉSOLUTIONS.iter().map(|d| Dpi(*d)).collect();
                let modes = vec![ModeChoix(Mode::Couleur), ModeChoix(Mode::Gris)];
                col = col.push(
                    row![
                        self.choosable(
                            pick_list(dpis, Some(Dpi(s.dpi)), |d| wrap(Msg::Dpi(d)))
                                .font(self.font)
                                .width(Length::Fixed(110.0)),
                        ),
                        self.choosable(
                            pick_list(modes, Some(ModeChoix(s.mode)), |m| wrap(Msg::Mode(m)))
                                .font(self.font)
                                .width(Length::Fixed(170.0)),
                        ),
                    ]
                    .spacing(10),
                );
                for sc in v {
                    let busy_here = s.scanning.as_deref() == Some(sc.id.as_str());
                    col = col.push(
                        row![
                            column![
                                text(sc.description.clone())
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(13.0))
                                    .color(ink.fg),
                                small(sc.id.clone()),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            btn(
                                if busy_here {
                                    "Numérisation…"
                                } else {
                                    "Numériser"
                                },
                                (s.scanning.is_none()).then(|| wrap(Msg::Scan(sc.id.clone()))),
                                button::secondary
                            ),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    );
                }
                if let Some(f) = &s.last_scan {
                    col = col.push(
                        row![
                            small(crate::tr!(
                                "Enregistrée : {f}",
                                f = f.display().to_string()
                            )),
                            btn("Ouvrir", Some(wrap(Msg::OpenScan)), button::secondary),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
        col = col.push(small(tr(
            "Les imprimantes sont celles de CUPS : la boîte d'impression de hyprdesk et les applications les lisent. L'imprimante par défaut choisie ici est la vôtre (~/.cups/lpoptions). Ajouter, retirer, suspendre ou reprendre une imprimante demande une autorisation d'administration.",
        )));
        col.into()
    }

    fn printers_row<'a>(
        &'a self,
        s: &'a State,
        e: &'a Etat,
        i: &'a Imprimante,
        idle: bool,
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let btn = |label: &str,
                   m: Option<UiMsg>,
                   style: fn(&iced::Theme, button::Status) -> button::Style| {
            self.focusable(
                button(
                    text(crate::i18n::tr(label).to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 12])
                .style(style)
                .on_press_maybe(m),
            )
        };
        let permanent = e.permanentes.contains(&i.nom);
        let défaut = e.cups.défaut.as_deref() == Some(i.nom.as_str());
        let mut détails: Vec<String> = vec![i.état_en_clair()];
        if défaut {
            détails.push(tr("par défaut"));
        }
        if !permanent {
            détails.push(tr("découverte sur le réseau, sans installation"));
        }
        if !i.modèle.is_empty() {
            détails.push(i.modèle.clone());
        }
        let mut c = column![
            text(i.description.clone())
                .font(self.title_font())
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.fg),
            small(détails.join(" · ")),
        ]
        .spacing(4);
        if !i.lieu.is_empty() {
            c = c.push(small(i.lieu.clone()));
        }
        for en in &i.encres {
            c = c.push(self.printers_ink(en));
        }
        if i.encres.is_empty() && permanent {
            c = c.push(small(tr(
                "Niveaux d'encre : pas encore donnés par l'imprimante (certains pilotes ne les donnent qu'après une impression).",
            )));
        }
        let mut actions = row![].spacing(8);
        if !défaut {
            actions = actions.push(btn(
                "Par défaut",
                idle.then(|| wrap(Msg::Default(i.nom.clone()))),
                button::secondary,
            ));
        }
        actions = actions.push(btn(
            "Page de test",
            idle.then(|| wrap(Msg::TestPage(i.nom.clone()))),
            button::secondary,
        ));
        if permanent {
            let stopped = i.état == crate::cups::ÉtatFile::Arrêtée;
            actions = actions.push(btn(
                if stopped { "Reprendre" } else { "Suspendre" },
                idle.then(|| wrap(Msg::Enable(i.nom.clone(), stopped))),
                button::secondary,
            ));
            if s.confirm_remove.as_deref() == Some(i.nom.as_str()) {
                actions = actions
                    .push(btn(
                        "Retirer vraiment",
                        idle.then(|| wrap(Msg::Remove(i.nom.clone()))),
                        button::danger,
                    ))
                    .push(btn(
                        "Annuler",
                        Some(wrap(Msg::RemoveAsk(None))),
                        button::secondary,
                    ));
            } else {
                actions = actions.push(btn(
                    "Retirer…",
                    idle.then(|| wrap(Msg::RemoveAsk(Some(i.nom.clone())))),
                    button::secondary,
                ));
            }
        } else if pr::adresse_ipp(&i.adresse).is_some() {
            actions = actions.push(btn(
                "Installer",
                idle.then(|| {
                    wrap(Msg::Install(
                        pr::nom_de_file(&i.nom),
                        i.adresse.clone(),
                        i.description.clone(),
                    ))
                }),
                button::secondary,
            ));
        }
        c = c.push(actions);
        container(c).padding([4, 0]).width(Length::Fill).into()
    }

    pub(in crate::ui) fn printers_update(&mut self, m: Msg) -> Task<UiMsg> {
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let s = &mut p.printers;
        match m {
            Msg::Loaded(e) => {
                s.loaded = true;
                s.etat = Some(*e);
                s.busy = false;
                Task::none()
            }
            Msg::ScannersLoaded(v) => {
                s.scanners = v;
                Task::none()
            }
            Msg::Refresh => {
                s.issue = None;
                load_cups()
            }
            Msg::Default(f) => {
                s.busy = true;
                run(move || pr::par_défaut(&f), "Imprimante par défaut changée.")
            }
            Msg::TestPage(f) => {
                s.busy = true;
                blocking(move || pr::page_de_test(&f), Msg::TestSent)
            }
            Msg::TestSent(r) => {
                s.issue = Some(match r {
                    Ok(id) => (true, crate::tr!("Page de test envoyée ({id}).", id = id)),
                    Err(e) => (false, e),
                });
                load_cups()
            }
            Msg::Enable(f, on) => {
                s.busy = true;
                run(
                    move || pr::activer(&f, on),
                    if on {
                        "Imprimante reprise."
                    } else {
                        "Imprimante suspendue."
                    },
                )
            }
            Msg::RemoveAsk(f) => {
                s.confirm_remove = f;
                Task::none()
            }
            Msg::Remove(f) => {
                s.confirm_remove = None;
                s.busy = true;
                run(move || pr::retirer(&f), "Imprimante retirée.")
            }
            Msg::CancelJob(id) => {
                s.busy = true;
                run(move || pr::annuler(&id), "Travail annulé.")
            }
            Msg::Search => {
                s.searching = true;
                s.found = None;
                blocking(pr::chercher, Msg::Found)
            }
            Msg::Found(r) => {
                s.searching = false;
                s.found = Some(r);
                Task::none()
            }
            Msg::Install(file, uri, desc) => {
                s.busy = true;
                run(
                    move || pr::ajouter(&file, &uri, &desc),
                    "Imprimante ajoutée.",
                )
            }
            Msg::Uri(v) => {
                s.uri = v;
                Task::none()
            }
            Msg::Name(v) => {
                s.name = v;
                Task::none()
            }
            Msg::AddManual => {
                let Some(uri) = pr::adresse_ipp(&s.uri) else {
                    return Task::none();
                };
                let desc = s.name.trim().to_string();
                let host = uri
                    .split("://")
                    .nth(1)
                    .and_then(|r| r.split(['/', ':']).next())
                    .unwrap_or("")
                    .to_string();
                let file = pr::nom_de_file(if desc.is_empty() { &host } else { &desc });
                s.uri.clear();
                s.name.clear();
                s.busy = true;
                run(
                    move || pr::ajouter(&file, &uri, &desc),
                    "Imprimante ajoutée.",
                )
            }
            Msg::AvahiOn => {
                s.busy = true;
                run(pr::allumer_avahi, "Découverte du réseau allumée (Avahi).")
            }
            Msg::Dpi(d) => {
                s.dpi = d.0;
                Task::none()
            }
            Msg::Mode(m) => {
                s.mode = m.0;
                Task::none()
            }
            Msg::Scan(id) => {
                s.scanning = Some(id.clone());
                s.issue = None;
                let (dpi, mode) = (s.dpi, s.mode);
                blocking(move || pr::numériser(&id, dpi, mode), Msg::Scanned)
            }
            Msg::Scanned(r) => {
                s.scanning = None;
                match r {
                    Ok(f) => s.last_scan = Some(f),
                    Err(e) => s.issue = Some((false, crate::tr!("numérisation : {e}", e = e))),
                }
                Task::none()
            }
            Msg::OpenScan => {
                if let Some(f) = &s.last_scan {
                    let _ = crate::launch::open_path(f);
                }
                Task::none()
            }
            Msg::Done(r, ok) => {
                s.issue = Some(match r {
                    Ok(()) => (true, crate::i18n::tr(ok).to_string()),
                    Err(e) => (false, e),
                });
                load_cups()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn couleurs_des_encres() {
        assert_eq!(couleur("#FF0000"), Some(Color::from_rgb8(255, 0, 0)));
        assert_eq!(couleur("none"), None);
        assert_eq!(couleur("#12"), None);
    }
}
