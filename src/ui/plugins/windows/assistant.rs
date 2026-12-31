//! Réglages → Fenêtres → Style → Assistant : se comporter comme Hyprland,
//! Windows 11 ou macOS, en quatre étapes. Le modèle propose, chaque étape
//! laisse changer, le résumé dit ce qui changera. Rien n'est écrit avant
//! « Appliquer » ; « Revenir à avant » rend les réglages tels qu'ils étaient.
//!
//! L'assistant n'a pas de réglage à lui : il écrit dans ceux des pages Style,
//! Rangements, Icônes, et Clavier et souris.

use iced::widget::{Space, button, column, radio, row};
use iced::{Alignment, Element, Length, Task};

use crate::config::{Config, DesktopFocus, FocusMode, FocusOnClose};
use crate::control::Command;
use crate::essentials;
use crate::i18n::{text, tr};
use crate::inputs::Inputs;
use crate::settings::Settings;
use crate::ui::plugins::bar::surface::PLANS;
use crate::ui::plugins::input;
use crate::ui::{App, Msg as UiMsg};
use crate::window_profile::{self as wp, Profile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etape {
    Modele,
    Fenetres,
    Gestes,
    Resume,
    Fait,
}

/// Étapes numérotées, dans l'ordre.
const ETAPES: [(Etape, &str); 4] = [
    (Etape::Modele, "Modèle"),
    (Etape::Fenetres, "Fenêtres"),
    (Etape::Gestes, "Souris et clavier"),
    (Etape::Resume, "Résumé"),
];

#[derive(Debug, Clone)]
pub enum Msg {
    Ouvrir,
    Fermer,
    Aller(Etape),
    Modele(Profile),
    Changer(Changement),
    Appliquer,
    Annuler,
    /// Mode du bureau de l'écran actif, à la manière du modèle appliqué.
    Ici,
}

/// Une réponse de l'utilisateur.
#[derive(Debug, Clone)]
pub enum Changement {
    Devant(FocusMode),
    PremierClic(bool),
    Fermeture(FocusOnClose),
    Bords(bool),
    Barres(bool),
    Rangement(Option<&'static str>),
    Survol(i64),
    Molette(bool),
    Pave(bool),
    DoubleClic(bool),
}

/// Ce que l'assistant prend dans Clavier et souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entrees {
    /// `input:follow_mouse`.
    survol: i64,
    molette: bool,
    pave: bool,
}

impl Entrees {
    fn de(i: &Inputs) -> Self {
        Self {
            survol: i.follow_mouse,
            molette: i.natural_scroll,
            pave: i.tp_natural_scroll,
        }
    }

    /// Celles d'un modèle : le sens du défilement est ce qui surprend le plus
    /// d'un système à l'autre.
    fn du_modele(self, p: Profile) -> Self {
        let (molette, pave) = match p {
            Profile::Hyprland => (false, false),
            Profile::Windows => (false, true),
            Profile::Macos => (true, true),
        };
        Self {
            survol: if p == Profile::Hyprland {
                1
            } else {
                self.survol
            },
            molette,
            pave,
        }
    }

    fn poser(self, i: &Inputs) -> Inputs {
        Inputs {
            follow_mouse: self.survol,
            natural_scroll: self.molette,
            tp_natural_scroll: self.pave,
            ..i.clone()
        }
    }
}

/// Les réponses, ou les réglages en vigueur sous la même forme.
#[derive(Debug, Clone, PartialEq)]
pub struct Choix {
    profil: Profile,
    focus: DesktopFocus,
    barres: bool,
    bords: bool,
    rangement: Option<String>,
    double_clic: bool,
    /// Absentes tant que Hyprland n'a pas répondu.
    entrees: Option<Entrees>,
}

impl Choix {
    fn actuel(c: &Config, i: Option<&Inputs>) -> Self {
        let p = wp::prefs(c);
        Self {
            profil: c.general.window_profile,
            focus: p.focus,
            barres: p.bars,
            bords: p.edges,
            rangement: c.general.tiling.layout.clone(),
            double_clic: c.general.icon_double_click,
            entrees: i.map(Entrees::de),
        }
    }

    /// Ce que propose un modèle. Celui en vigueur : les réglages tels quels ;
    /// un autre : son style, retouches gardées comprises.
    fn propose(p: Profile, c: &Config, i: Option<&Inputs>) -> Self {
        let ici = Self::actuel(c, i);
        if p == ici.profil {
            return ici;
        }
        let style = wp::style_of(p, c.general.full_desktop_style);
        let prefs = c.general.desktop_styles.get(style).copied();
        Self {
            profil: p,
            focus: prefs.map_or(ici.focus, |s| s.focus),
            barres: prefs.map_or(ici.barres, |s| s.bars),
            bords: prefs.map_or(ici.bords, |s| s.edges),
            entrees: ici.entrees.map(|e| e.du_modele(p)),
            ..ici
        }
    }

    fn changer(&mut self, c: Changement) {
        let e = self.entrees.as_mut();
        match (c, e) {
            (Changement::Devant(m), _) => self.focus.mode = m,
            (Changement::PremierClic(v), _) => self.focus.swallow_click = v,
            (Changement::Fermeture(v), _) => self.focus.on_close = v,
            (Changement::Bords(v), _) => self.bords = v,
            (Changement::Barres(v), _) => self.barres = v,
            (Changement::Rangement(v), _) => self.rangement = v.map(str::to_string),
            (Changement::DoubleClic(v), _) => self.double_clic = v,
            (Changement::Survol(v), Some(e)) => e.survol = v,
            (Changement::Molette(v), Some(e)) => e.molette = v,
            (Changement::Pave(v), Some(e)) => e.pave = v,
            (Changement::Survol(_) | Changement::Molette(_) | Changement::Pave(_), None) => {}
        }
    }

    /// Écrit dans les réglages ce qui diffère de `avant`.
    fn ecrire(&self, avant: &Choix, s: &mut Settings, c: &Config) {
        if self.profil != avant.profil {
            s.window_profile = Some(self.profil);
        }
        // Sous Hyprland, le style du plein bureau se règle à sa page.
        if self.profil != Profile::Hyprland {
            let f = self.focus;
            wp::edit_focus(s, c, |x| *x = f);
            wp::set_bars(s, c, self.barres);
            wp::set_edges(s, c, self.bords);
        } else if self.rangement != avant.rangement {
            let mut t = s.tiling.clone().unwrap_or_else(|| c.general.tiling.clone());
            t.layout = self.rangement.clone();
            s.tiling = Some(t);
        }
        if self.double_clic != avant.double_clic {
            s.icon_double_click = Some(self.double_clic);
        }
    }

    /// Ce qui change depuis `avant` : (réglage, avant, après), en français.
    fn ecarts(&self, avant: &Choix, barres: bool) -> Vec<[&'static str; 3]> {
        let mut l = Vec::new();
        let mut dire = |nom, a: &'static str, b: &'static str| {
            if a != b {
                l.push([nom, a, b]);
            }
        };
        let oui = |v| if v { "oui" } else { "non" };
        dire(PROFIL, avant.profil.label(), self.profil.label());
        if self.profil == Profile::Hyprland {
            dire(
                RANGEMENT,
                nom_rangement(avant.rangement.as_deref()),
                nom_rangement(self.rangement.as_deref()),
            );
        } else {
            dire(DEVANT, devant(avant.focus.mode), devant(self.focus.mode));
            if self.focus.mode == FocusMode::Click {
                dire(
                    PREMIER_CLIC,
                    premier_clic(avant.focus.swallow_click),
                    premier_clic(self.focus.swallow_click),
                );
            }
            dire(
                FERMETURE,
                fermeture(avant.focus.on_close),
                fermeture(self.focus.on_close),
            );
            dire(BORDS, oui(avant.bords), oui(self.bords));
            if barres {
                dire(BARRES, oui(avant.barres), oui(self.barres));
            }
        }
        if let (Some(a), Some(b)) = (avant.entrees, self.entrees) {
            dire(SURVOL, survol(a.survol), survol(b.survol));
            dire(MOLETTE, sens(a.molette), sens(b.molette));
            dire(PAVE, sens(a.pave), sens(b.pave));
        }
        dire(ICONES, icones(avant.double_clic), icones(self.double_clic));
        l
    }
}

const PROFIL: &str = "Se comporter comme";
const DEVANT: &str = "Passer au premier plan";
const PREMIER_CLIC: &str = "Le clic qui met une fenêtre devant";
const FERMETURE: &str = "Quand une fenêtre se ferme";
const BORDS: &str = "Bords : redimensionner, aimanter, ancrer à la souris";
const BARRES: &str = "Barres de titre (plugin Hyprbars)";
const RANGEMENT: &str = "Ranger les fenêtres";
const SURVOL: &str = "Fenêtre active en mosaïque";
const MOLETTE: &str = "Défilement à la souris";
const PAVE: &str = "Défilement au pavé tactile";
const ICONES: &str = "Icônes du bureau";
/// Rangement que l'assistant laisse tel quel.
const TEL_QUEL: &str = "comme aujourd'hui";

fn devant(m: FocusMode) -> &'static str {
    match m {
        FocusMode::Click => "au clic",
        FocusMode::Mouse => "au survol de la souris",
        FocusMode::Hyprland => "comme hors du bureau",
    }
}

fn premier_clic(avale: bool) -> &'static str {
    if avale {
        "ne fait que la mettre devant"
    } else {
        "agit aussi dans la fenêtre"
    }
}

fn fermeture(f: FocusOnClose) -> &'static str {
    match f {
        FocusOnClose::Recent => "la dernière utilisée prend le clavier",
        FocusOnClose::Cursor => "celle sous le pointeur prend le clavier",
        FocusOnClose::Next => "la fenêtre suivante prend le clavier",
    }
}

fn survol(v: i64) -> &'static str {
    match v {
        0 => "celle où l'on clique",
        1 => "celle que la souris survole",
        2 => "Clavier au clic, survol sans focus",
        _ => "Totalement séparés",
    }
}

fn sens(naturel: bool) -> &'static str {
    if naturel {
        "naturel : la page suit les doigts, comme sur macOS"
    } else {
        "classique : vers le bas, la page descend"
    }
}

fn icones(double: bool) -> &'static str {
    if double {
        "s'ouvrent d'un double clic"
    } else {
        "s'ouvrent d'un clic"
    }
}

fn nom_rangement(l: Option<&str>) -> &'static str {
    let Some(l) = l else {
        return TEL_QUEL;
    };
    PLANS
        .iter()
        .find(|p| p.name == l)
        .map_or("rangement personnalisé", |p| p.label)
}

/// Réglages rendus par « Revenir à avant ».
#[derive(Debug, Clone)]
struct Avant {
    settings: Settings,
    entrees: Option<Entrees>,
}

#[derive(Debug, Clone)]
pub struct Assistant {
    pub etape: Etape,
    /// Réglages à l'ouverture.
    avant: Choix,
    pub choix: Choix,
    rendre: Option<Avant>,
}

fn wrap(m: Msg) -> UiMsg {
    super::style::wrap(super::style::Msg::Assistant(m))
}

impl App {
    fn entrees_lues(&self) -> Option<&Inputs> {
        self.panel.as_ref().and_then(|p| p.input.cur.as_ref())
    }

    /// Clavier et souris viennent d'être lus : l'assistant les attendait.
    pub(in crate::ui) fn style_assistant_entrees(&mut self) {
        let Some(lues) = self.entrees_lues().map(Entrees::de) else {
            return;
        };
        if let Some(a) = self.fenetres_assistant.as_mut()
            && a.avant.entrees.is_none()
        {
            a.avant.entrees = Some(lues);
            a.choix.entrees = Some(if a.choix.profil == a.avant.profil {
                lues
            } else {
                lues.du_modele(a.choix.profil)
            });
        }
    }

    pub(in crate::ui) fn style_assistant_update(&mut self, m: Msg) -> Task<UiMsg> {
        if matches!(m, Msg::Ouvrir) {
            let ici = Choix::actuel(&self.cfg, self.entrees_lues());
            let lire = ici.entrees.is_none();
            self.fenetres_assistant = Some(Assistant {
                etape: Etape::Modele,
                avant: ici.clone(),
                choix: ici,
                rendre: None,
            });
            return if lire { input::load() } else { Task::none() };
        }
        let Some(mut a) = self.fenetres_assistant.take() else {
            return Task::none();
        };
        let mut faire = Task::none();
        match m {
            Msg::Ouvrir => {}
            Msg::Fermer => return Task::none(),
            Msg::Aller(e) => a.etape = e,
            Msg::Modele(p) => {
                a.choix = Choix::propose(p, &self.cfg, self.entrees_lues());
            }
            Msg::Changer(c) => a.choix.changer(c),
            Msg::Appliquer => {
                a.rendre = Some(Avant {
                    settings: self.settings.clone(),
                    entrees: a.avant.entrees,
                });
                let cfg = self.cfg.clone();
                a.choix.ecrire(&a.avant, &mut self.settings, &cfg);
                faire = Task::batch([self.commit(), self.poser_entrees(a.choix.entrees)]);
                a.etape = Etape::Fait;
            }
            Msg::Annuler => {
                if let Some(r) = a.rendre.take() {
                    // Ceux de l'assistant seulement : le reste a pu changer.
                    let s = &mut self.settings;
                    s.window_profile = r.settings.window_profile;
                    s.desktop_styles = r.settings.desktop_styles;
                    s.focus = r.settings.focus;
                    s.hyprbars = r.settings.hyprbars;
                    s.tiling = r.settings.tiling;
                    s.icon_double_click = r.settings.icon_double_click;
                    // Relus : une clé retirée revient à sa valeur par défaut.
                    faire = Task::batch([self.commit_reload(), self.poser_entrees(r.entrees)]);
                }
                a.etape = Etape::Resume;
            }
            Msg::Ici => {
                faire = crate::ui::reglages::au_bureau(if a.choix.profil.full_desktop() {
                    Command::Show
                } else {
                    Command::Hide
                });
            }
        }
        self.fenetres_assistant = Some(a);
        faire
    }

    /// Pose la part de Clavier et souris, si elle change.
    fn poser_entrees(&mut self, e: Option<Entrees>) -> Task<UiMsg> {
        let (Some(e), Some(i)) = (e, self.entrees_lues()) else {
            return Task::none();
        };
        if Entrees::de(i) == e {
            return Task::none();
        }
        let i = e.poser(i);
        self.input_update(input::Msg::Set(Box::new(i)))
    }

    /// Des réponses attendent « Appliquer » : la page n'enregistre pas seule.
    pub(in crate::ui) fn style_assistant_attend(&self) -> bool {
        self.fenetres_assistant
            .as_ref()
            .is_some_and(|a| a.etape != Etape::Fait)
            && self.on_subtab("windows", "style")
    }

    /// Une question, ses réponses en boutons radio.
    fn question<'a, T: Copy + Eq + 'static>(
        &self,
        titre: &'a str,
        reponses: impl IntoIterator<Item = (T, &'static str)>,
        choisie: Option<T>,
        f: impl Fn(T) -> Changement + Copy + 'static,
    ) -> Element<'a, UiMsg> {
        let mut l = column![].spacing(8);
        for (v, nom) in reponses {
            l = l.push(self.focusable(
                radio(tr(nom), v, choisie, move |v| wrap(Msg::Changer(f(v)))).font(self.font),
            ));
        }
        self.field(titre, "", l)
    }

    /// L'entrée de l'assistant, en tête de la page Style.
    pub(super) fn style_assistant_entree(&self) -> Element<'_, UiMsg> {
        row![
            text("Quatre étapes pour choisir comment les fenêtres, la souris et le clavier répondent.")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(self.ink().dim)
                .width(Length::Fill),
            self.focusable(
                button(
                    text("Choisir pas à pas…")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                )
                .padding([6, 14])
                .on_press(wrap(Msg::Ouvrir)),
            ),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
    }

    pub(super) fn style_assistant_page<'a>(&'a self, a: &'a Assistant) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ligne = |s: &str, taille: f32, c| {
            iced::widget::text(s.to_string())
                .font(self.font)
                .size(crate::ui::tokens::ts(taille))
                .color(c)
        };
        let bouton = |s: &'static str, m: Option<Msg>, principal: bool| {
            self.focusable(
                button(text(s).font(self.font).size(crate::ui::tokens::ts(13.0)))
                    .padding([7, 16])
                    .style(if principal {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .on_press_maybe(m.map(wrap)),
            )
        };
        let rang = ETAPES.iter().position(|(e, _)| *e == a.etape);
        let mut col = column![].spacing(16);
        if let Some(rang) = rang {
            col = col.push(
                row(ETAPES.iter().enumerate().map(|(i, (_, nom))| {
                    ligne(
                        &format!("{} · {}", i + 1, tr(nom)),
                        12.0,
                        if i == rang { ink.accent } else { ink.dim },
                    )
                    .into()
                }))
                .spacing(18)
                .wrap(),
            );
        }
        let c = &a.choix;
        let barres = crate::compositeur::actuel().greffons();
        match a.etape {
            Etape::Modele => {
                col = col
                    .push(self.section("À quoi êtes-vous habitué ?"))
                    .push(self.profile_cards(c.profil, |p| wrap(Msg::Modele(p))))
                    .push(ligne(
                        tr("Le modèle remplit les étapes suivantes. Rien ne change avant « Appliquer »."),
                        12.0,
                        ink.dim,
                    ));
            }
            Etape::Fenetres if c.profil == Profile::Hyprland => {
                col = col.push(self.section("Comment les fenêtres se rangent-elles ?"));
                let connus = self.bar_layouts();
                if connus.is_empty() {
                    col = col.push(ligne(
                        tr("Le paquet « Rangements » est coupé : Hyprland garde le sien."),
                        13.0,
                        ink.fg,
                    ));
                } else {
                    let garde = c.rangement.as_deref();
                    let choisi = PLANS.iter().map(|p| p.name).find(|n| Some(*n) == garde);
                    // Un rangement d'ailleurs, ou aucun : le garder est un choix.
                    let libre = a.avant.rangement.as_deref();
                    let tel_quel = !PLANS.iter().any(|p| Some(p.name) == libre);
                    let mut l = column![].spacing(8);
                    if tel_quel {
                        l = l.push(
                            self.focusable(
                                radio(tr(TEL_QUEL), None, Some(choisi), |v| {
                                    wrap(Msg::Changer(Changement::Rangement(v)))
                                })
                                .font(self.font),
                            ),
                        );
                    }
                    for p in PLANS
                        .iter()
                        .filter(|p| connus.contains(&p.name) && crate::tiling::valid_name(p.name))
                    {
                        l = l.push(
                            self.focusable(
                                radio(
                                    format!("{} — {}", tr(p.label), tr(p.detail)),
                                    Some(p.name),
                                    Some(choisi),
                                    |v| wrap(Msg::Changer(Changement::Rangement(v))),
                                )
                                .font(self.font),
                            ),
                        );
                    }
                    col = col.push(self.field(RANGEMENT, "tiling.layout", l));
                }
                col = col.push(self.question_survol(c));
            }
            Etape::Fenetres => {
                col = col
                    .push(self.section("Comment les fenêtres répondent-elles ?"))
                    .push(self.question(
                        DEVANT,
                        [FocusMode::Click, FocusMode::Mouse].map(|m| (m, devant(m))),
                        Some(c.focus.mode),
                        Changement::Devant,
                    ));
                if c.focus.mode == FocusMode::Click {
                    col = col.push(self.question(
                        PREMIER_CLIC,
                        [false, true].map(|v| (v, premier_clic(v))),
                        Some(c.focus.swallow_click),
                        Changement::PremierClic,
                    ));
                }
                col = col
                    .push(
                        self.question(
                            FERMETURE,
                            [
                                FocusOnClose::Recent,
                                FocusOnClose::Cursor,
                                FocusOnClose::Next,
                            ]
                            .map(|v| (v, fermeture(v))),
                            Some(c.focus.on_close),
                            Changement::Fermeture,
                        ),
                    )
                    .push(
                        self.field(
                            BORDS,
                            "",
                            self.focusable(
                                self.toggle(c.bords)
                                    .on_toggle(|v| wrap(Msg::Changer(Changement::Bords(v)))),
                            ),
                        ),
                    );
                if barres {
                    col = col.push(
                        self.field(
                            BARRES,
                            "",
                            self.focusable(
                                self.toggle(c.barres)
                                    .on_toggle(|v| wrap(Msg::Changer(Changement::Barres(v)))),
                            ),
                        ),
                    );
                }
            }
            Etape::Gestes => {
                col = col.push(self.section("Et la souris, et le clavier ?"));
                if let Some(e) = c.entrees {
                    col = col.push(self.question(
                        MOLETTE,
                        [false, true].map(|v| (v, sens(v))),
                        Some(e.molette),
                        Changement::Molette,
                    ));
                    if self.panel.as_ref().is_some_and(|p| p.input.touchpad) {
                        col = col.push(self.question(
                            PAVE,
                            [false, true].map(|v| (v, sens(v))),
                            Some(e.pave),
                            Changement::Pave,
                        ));
                    }
                } else {
                    col = col.push(ligne(
                        tr("Lecture des réglages de la souris…"),
                        13.0,
                        ink.dim,
                    ));
                }
                col = col
                    .push(self.question(
                        ICONES,
                        [true, false].map(|v| (v, icones(v))),
                        Some(c.double_clic),
                        Changement::DoubleClic,
                    ))
                    .push(self.assistant_raccourcis(c.profil));
            }
            Etape::Resume => {
                col = col.push(self.section("Ce qui va changer"));
                let ecarts = c.ecarts(&a.avant, barres);
                if ecarts.is_empty() {
                    col = col.push(ligne(
                        tr("Rien : vos réglages sont déjà ceux-là."),
                        13.0,
                        ink.fg,
                    ));
                }
                for [nom, avant, apres] in &ecarts {
                    col = col.push(
                        column![
                            ligne(tr(nom), 13.0, ink.fg),
                            ligne(&format!("{} → {}", tr(avant), tr(apres)), 12.0, ink.accent),
                        ]
                        .spacing(3),
                    );
                }
                // hyprdesk.lua garde le dernier mot : le dire avant.
                let mut tenues: Vec<&str> = ecarts
                    .iter()
                    .filter_map(|[nom, ..]| cle(nom))
                    .filter(|k| self.cfg.keys_user.contains(*k))
                    .collect();
                tenues.dedup();
                if !tenues.is_empty() {
                    col = col.push(
                        iced::widget::text(crate::tr!(
                            "Écrits dans hyprdesk.lua, qui garde le dernier mot : {l}.",
                            l = tenues.join(", ")
                        ))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(crate::ui::tone::warning()),
                    );
                }
            }
            Etape::Fait => {
                col = col.push(self.section("C'est réglé"));
                col = col.push(ligne(
                    &crate::tr!(
                        "Les fenêtres se comportent maintenant comme {s}.",
                        s = c.profil.label()
                    ),
                    13.0,
                    ink.fg,
                ));
                if c.profil != a.avant.profil {
                    col = col
                        .push(ligne(
                            tr("Un workspace dont vous avez déjà choisi le mode le garde. Ce bouton change celui de l'écran actif."),
                            12.0,
                            ink.dim,
                        ))
                        .push(bouton(
                            if c.profil.full_desktop() {
                                "Passer cet écran en plein bureau"
                            } else {
                                "Repasser cet écran en mosaïque"
                            },
                            Some(Msg::Ici),
                            false,
                        ));
                }
            }
        }
        let mut pied = row![].spacing(10).align_y(Alignment::Center);
        match rang {
            Some(rang) => {
                pied = pied
                    .push(bouton("Annuler", Some(Msg::Fermer), false))
                    .push(Space::new().width(Length::Fill));
                if rang > 0 {
                    pied = pied.push(bouton(
                        "Précédent",
                        Some(Msg::Aller(ETAPES[rang - 1].0)),
                        false,
                    ));
                }
                pied = pied.push(match ETAPES.get(rang + 1) {
                    Some((e, _)) => bouton("Suivant", Some(Msg::Aller(*e)), true),
                    None => bouton(
                        "Appliquer",
                        (!c.ecarts(&a.avant, barres).is_empty()).then_some(Msg::Appliquer),
                        true,
                    ),
                });
            }
            None => {
                pied = pied
                    .push(bouton("Revenir à avant", Some(Msg::Annuler), false))
                    .push(Space::new().width(Length::Fill))
                    .push(bouton("Terminer", Some(Msg::Fermer), true));
            }
        }
        col.push(Space::new().height(4)).push(pied).into()
    }

    fn question_survol(&self, c: &Choix) -> Element<'_, UiMsg> {
        let Some(e) = c.entrees else {
            return Space::new().into();
        };
        let mut l = vec![1, 0];
        // Un autre réglage de Hyprland est montré, pas remplacé en silence.
        if !l.contains(&e.survol) {
            l.push(e.survol);
        }
        self.question(
            SURVOL,
            l.into_iter().map(|v| (v, survol(v))),
            Some(e.survol),
            Changement::Survol,
        )
    }

    /// Les raccourcis que donnera ce modèle ; la page Style dit ensuite ceux
    /// que la configuration tient déjà.
    fn assistant_raccourcis(&self, p: Profile) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let g = &self.cfg.general;
        let style = wp::style_of(p, g.full_desktop_style);
        let mut l = column![].spacing(6);
        for r in essentials::plan(&g.keys, &serde_json::json!([]), &[], &[], style)
            .iter()
            .filter(|r| essentials::OF_STYLE.contains(&r.id) && r.state.installs())
        {
            let t = |s: String, c| {
                iced::widget::text(s)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(c)
            };
            l = l.push(
                row![
                    t(essentials::pretty(&r.combo), ink.accent).width(150),
                    t(essentials::line_label(r), ink.fg),
                ]
                .spacing(12),
            );
        }
        self.field(
            "Raccourcis du style",
            "",
            column![
                l,
                text("Posés là où votre configuration n'a rien. En mosaïque, les touches d'ancrage passent à la fenêtre voisine ou l'échangent.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(ink.dim),
            ]
            .spacing(10),
        )
    }
}

/// Clé de hyprdesk.lua qui tient un réglage du résumé.
fn cle(nom: &str) -> Option<&'static str> {
    Some(match nom {
        PROFIL => "window_profile",
        DEVANT | PREMIER_CLIC | FERMETURE => "focus",
        BARRES => "hyprbars",
        RANGEMENT => "tiling.layout",
        ICONES => "icon_double_click",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_profile::Style;

    fn cfg() -> (Config, Inputs) {
        (Config::default(), Inputs::default())
    }

    #[test]
    fn le_modele_en_vigueur_ne_change_rien() {
        let (c, i) = cfg();
        let ici = Choix::actuel(&c, Some(&i));
        let meme = Choix::propose(Profile::Hyprland, &c, Some(&i));
        assert!(meme.ecarts(&ici, true).is_empty());
        let mut s = Settings::default();
        meme.ecrire(&ici, &mut s, &c);
        assert_eq!((s.window_profile, s.desktop_styles), (None, None));
        assert!(s.tiling.is_none() && s.icon_double_click.is_none());
    }

    #[test]
    fn macos_ecrit_son_style_et_le_defilement() {
        let (c, i) = cfg();
        let ici = Choix::actuel(&c, Some(&i));
        let mut m = Choix::propose(Profile::Macos, &c, Some(&i));
        assert!(m.focus.swallow_click);
        m.changer(Changement::Bords(false));
        let mut s = Settings::default();
        m.ecrire(&ici, &mut s, &c);
        assert_eq!(s.window_profile, Some(Profile::Macos));
        let styles = s.desktop_styles.unwrap();
        assert!(!styles.macos.edges, "la retouche va au style macOS");
        assert_eq!(styles.windows, Style::Windows.preset());
        assert_eq!((s.focus, s.hyprbars), (None, None));
        let pose = m.entrees.unwrap().poser(&i);
        assert!(pose.natural_scroll && pose.tp_natural_scroll);
        assert_eq!((pose.follow_mouse, pose.kb_layout), (1, i.kb_layout));
    }

    #[test]
    fn un_style_deja_retouche_est_propose_tel_quel() {
        let (mut c, i) = cfg();
        c.general.desktop_styles.windows.focus.mode = FocusMode::Mouse;
        let m = Choix::propose(Profile::Windows, &c, Some(&i));
        assert_eq!(m.focus.mode, FocusMode::Mouse);
    }

    #[test]
    fn hyprland_choisit_un_rangement_sans_toucher_au_plein_bureau() {
        let (c, i) = cfg();
        let ici = Choix::actuel(&c, Some(&i));
        let mut m = ici.clone();
        m.changer(Changement::Rangement(Some("master")));
        m.changer(Changement::Survol(0));
        let mut s = Settings::default();
        m.ecrire(&ici, &mut s, &c);
        assert_eq!(s.tiling.unwrap().layout.as_deref(), Some("master"));
        assert_eq!((s.desktop_styles, s.focus), (None, None));
        assert_eq!(m.ecarts(&ici, true).len(), 2);
    }

    /// Textes choisis à l'affichage : le test du catalogue ne les voit pas.
    #[test]
    fn textes_traduits() {
        let mut l = vec![
            DEVANT,
            PREMIER_CLIC,
            FERMETURE,
            BORDS,
            BARRES,
            RANGEMENT,
            SURVOL,
            MOLETTE,
            PAVE,
            ICONES,
            TEL_QUEL,
            "oui",
            "non",
            "rangement personnalisé",
            "Passer cet écran en plein bureau",
            "Repasser cet écran en mosaïque",
        ];
        l.extend(ETAPES.iter().map(|(_, n)| *n));
        l.extend([false, true].iter().flat_map(|v| [sens(*v), icones(*v)]));
        l.extend((0..4).map(survol));
        let manque: Vec<_> = l
            .into_iter()
            .filter(|t| !crate::i18n::has_english(t))
            .collect();
        assert!(manque.is_empty(), "sans traduction : {manque:#?}");
    }
}
