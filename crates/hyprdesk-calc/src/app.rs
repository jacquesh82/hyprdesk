//! État et mises à jour de la fenêtre HyprCalc.

use hyprdesk_calc::courbe::Vue;
use hyprdesk_calc::{Angle, Contexte, Expr, Genre, Syntaxe, analyser, evaluer, format};
use hyprdesk_theme_client::{Palette, ThemeClient};
use iced::futures::{SinkExt, Stream};
use iced::widget::{canvas, operation};
use iced::{Element, Subscription, Task, Theme, stream};

use crate::etat::{self, Etat};
use crate::langue::{fr, t};
use crate::ui::style::Design;

/// Champ de l'expression : il garde le clavier.
pub const CHAMP: &str = "expression";
/// Fonctions tracées au plus.
pub const FONCTIONS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Standard,
    /// Avec le graphe, en volet.
    Scientifique,
}

impl Mode {
    pub const TOUS: [Mode; 2] = [Mode::Standard, Mode::Scientifique];

    pub fn titre(self) -> &'static str {
        match self {
            Mode::Standard => t("Standard"),
            Mode::Scientifique => t("Scientifique"),
        }
    }

    pub fn lire(s: &str) -> Option<Self> {
        Some(match s {
            "standard" | "basic" | "simple" => Mode::Standard,
            "scientifique" | "scientific" | "sci" => Mode::Scientifique,
            _ if Self::graphe(s) => Mode::Scientifique,
            _ => return None,
        })
    }

    /// Le graphe, un mode à part dans les premières versions : le mode
    /// scientifique, courbes devant.
    pub fn graphe(s: &str) -> bool {
        matches!(s, "graphique" | "graphe" | "graph")
    }

    fn id(self) -> &'static str {
        match self {
            Mode::Standard => "standard",
            Mode::Scientifique => "scientifique",
        }
    }
}

/// Ce que la ligne de commande demande à l'ouverture.
#[derive(Debug, Clone, Default)]
pub struct Demande {
    pub mode: Option<Mode>,
    /// Les courbes devant, même dans une petite fenêtre.
    pub graphe: bool,
    pub radians: bool,
    pub fonctions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Memoire {
    Vider,
    Rappeler,
    Ajouter,
    Retirer,
}

/// Une fonction de x et ce que son analyse a donné.
#[derive(Debug, Clone)]
pub struct Trace {
    pub source: String,
    pub visible: bool,
    pub expr: Option<Expr>,
    pub erreur: Option<String>,
}

impl Trace {
    fn new(source: String) -> Self {
        let mut f = Self {
            source,
            visible: true,
            expr: None,
            erreur: None,
        };
        f.analyser();
        f
    }

    fn analyser(&mut self) {
        (self.expr, self.erreur) = match analyser(&self.source, syntaxe()) {
            Ok(e) => (Some(e), None),
            // En cours de frappe : rien à signaler.
            Err(e) if matches!(e.genre, Genre::Vide | Genre::Incomplete) => (None, None),
            Err(e) => (None, Some(e.message(fr()))),
        };
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Saisie(String),
    /// Touche du pavé : texte ajouté à l'expression.
    Touche(&'static str),
    /// Caractère tapé alors qu'aucun champ n'a le clavier.
    Frappe(String),
    Effacer,
    Echap,
    Retour,
    Egal,
    Memoire(Memoire),
    Mode(Mode),
    Angle(Angle),
    BasculerHistorique,
    /// Montre ou cache le graphe ; `true` : la fenêtre est trop petite pour
    /// lui et les touches ensemble, l'un remplace l'autre.
    BasculerGraphe(bool),
    ViderHistorique,
    /// Reprend l'expression, ou le résultat, d'un calcul passé.
    Reprendre(usize, bool),
    Copier,
    Fonction(usize, String),
    AjouterFonction,
    RetirerFonction(usize),
    BasculerFonction(usize),
    Vue(Vue),
    Palette(Box<Palette>),
    Fermer,
}

pub struct App {
    pub design: Design,
    pub mode: Mode,
    pub angle: Angle,
    pub saisie: String,
    /// Résultat de ce qui est écrit, pendant la frappe.
    pub apercu: Option<f64>,
    pub erreur: Option<String>,
    pub ans: Option<f64>,
    pub memoire: Option<f64>,
    /// L'expression affichée est un résultat : un chiffre en commence une
    /// autre, un opérateur la continue.
    pub fraiche: bool,
    pub copie: bool,
    pub historique: Vec<(String, f64)>,
    pub historique_visible: bool,
    /// Le graphe, à côté ou au-dessus des touches.
    pub graphe_visible: bool,
    /// Le graphe à la place des touches (petite fenêtre).
    pub graphe_seul: bool,
    /// La dernière frappe allait à une fonction, pas à l'expression.
    dans_une_fonction: bool,
    pub fonctions: Vec<Trace>,
    pub vue: Vue,
    pub dessin: canvas::Cache,
}

pub fn syntaxe() -> Syntaxe {
    Syntaxe { virgule: fr() }
}

impl App {
    pub fn ouvrir(d: Demande) -> (Self, Task<Message>) {
        let design = Design::new(ThemeClient::new().palette().ok().as_ref());
        (Self::new(d, etat::lire(), design), focus())
    }

    fn new(d: Demande, e: Etat, design: Design) -> Self {
        let sources = if d.fonctions.is_empty() {
            e.fonctions
        } else {
            d.fonctions.clone()
        };
        let mut fonctions: Vec<Trace> = sources
            .into_iter()
            .take(FONCTIONS)
            .map(Trace::new)
            .collect();
        if fonctions.is_empty() {
            fonctions.push(Trace::new(String::new()));
        }
        let mode = d.mode.unwrap_or(if d.fonctions.is_empty() {
            Mode::lire(&e.mode).unwrap_or(Mode::Standard)
        } else {
            Mode::Scientifique
        });
        let graphe = d.graphe || !d.fonctions.is_empty();
        Self {
            design,
            mode,
            angle: if d.radians || e.radians {
                Angle::Radians
            } else {
                Angle::Degres
            },
            saisie: String::new(),
            apercu: None,
            erreur: None,
            ans: e.historique.last().map(|(_, v)| *v),
            memoire: None,
            fraiche: false,
            copie: false,
            historique: e.historique,
            historique_visible: e.historique_visible,
            graphe_visible: graphe || e.graphe_visible,
            graphe_seul: graphe,
            dans_une_fonction: false,
            fonctions,
            vue: Vue::default(),
            dessin: canvas::Cache::default(),
        }
    }

    /// Une application d'essai, sans lire ni l'état ni le thème.
    #[cfg(test)]
    pub fn essai(d: Demande) -> Self {
        Self::new(d, Etat::default(), Design::new(None))
    }

    fn etat(&self) -> Etat {
        Etat {
            mode: self.mode.id().into(),
            radians: self.angle == Angle::Radians,
            historique_visible: self.historique_visible,
            graphe_visible: self.graphe_visible,
            historique: self.historique.clone(),
            fonctions: self
                .fonctions
                .iter()
                .map(|f| f.source.clone())
                .filter(|s| !s.trim().is_empty())
                .collect(),
        }
    }

    pub fn titre(&self) -> String {
        format!("HyprCalc — {}", self.mode.titre())
    }

    pub fn theme(&self) -> Theme {
        self.design.theme()
    }

    pub fn view(&self) -> Element<'_, Message> {
        crate::ui::vue(self)
    }

    /// Contexte d'un calcul.
    pub fn contexte(&self) -> Contexte {
        Contexte {
            angle: self.angle,
            ans: self.ans,
            x: None,
        }
    }

    /// Contexte d'un graphe : toujours en radians, l'usage pour tracer.
    pub fn contexte_graphe(&self) -> Contexte {
        Contexte {
            angle: Angle::Radians,
            ans: self.ans,
            x: None,
        }
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        if !matches!(m, Message::Palette(_)) {
            self.copie = false;
        }
        match m {
            Message::Saisie(v) => {
                self.dans_une_fonction = false;
                // Après un résultat, un seul caractère ajouté à la fin.
                let ajout = v
                    .strip_prefix(self.saisie.as_str())
                    .filter(|a| self.fraiche && a.chars().count() == 1)
                    .map(str::to_string);
                match ajout {
                    Some(a) => return self.ajouter(&a),
                    None => self.poser(v),
                }
            }
            Message::Touche(s) => return self.ajouter(s),
            Message::Frappe(s) => return self.ajouter(&s),
            // Quitte la fonction, sans effacer l'expression d'à côté.
            Message::Echap if self.dans_une_fonction => {
                self.dans_une_fonction = false;
                return focus();
            }
            Message::Effacer | Message::Echap => {
                self.poser(String::new());
                return focus();
            }
            Message::Retour => {
                let mut s = std::mem::take(&mut self.saisie);
                reculer(&mut s);
                self.poser(s);
                return focus();
            }
            Message::Egal => {
                self.egal();
                return focus();
            }
            Message::Memoire(m) => return self.memoriser(m),
            Message::Mode(m) => {
                self.mode = m;
                self.graphe_seul = false;
                return focus();
            }
            Message::Angle(a) => {
                self.angle = a;
                self.calculer_apercu();
                return focus();
            }
            Message::BasculerHistorique => self.historique_visible = !self.historique_visible,
            Message::BasculerGraphe(seul) => {
                if seul {
                    self.graphe_seul = !self.graphe_seul;
                } else {
                    self.graphe_visible = !self.graphe_visible;
                }
            }
            Message::ViderHistorique => {
                self.historique.clear();
                self.garder();
            }
            Message::Reprendre(i, resultat) => {
                if let Some((e, v)) = self.historique.get(i).cloned() {
                    self.poser(if resultat { format::nombre(v, fr()) } else { e });
                    return focus();
                }
            }
            Message::Copier => {
                let v = self.apercu.or(if self.fraiche { self.ans } else { None });
                if let Some(v) = v {
                    self.copie = true;
                    return Task::batch([iced::clipboard::write(format::nombre(v, fr())), focus()]);
                }
            }
            Message::Fonction(i, s) => {
                if let Some(f) = self.fonctions.get_mut(i) {
                    f.source = s;
                    f.analyser();
                    self.dessin.clear();
                }
                self.dans_une_fonction = true;
            }
            Message::AjouterFonction if self.fonctions.len() < FONCTIONS => {
                self.dans_une_fonction = true;
                self.fonctions.push(Trace::new(String::new()));
                return operation::focus(champ_fonction(self.fonctions.len() - 1));
            }
            Message::AjouterFonction => {}
            Message::RetirerFonction(i) => {
                if i < self.fonctions.len() {
                    self.fonctions.remove(i);
                }
                if self.fonctions.is_empty() {
                    self.fonctions.push(Trace::new(String::new()));
                }
                self.dessin.clear();
            }
            Message::BasculerFonction(i) => {
                if let Some(f) = self.fonctions.get_mut(i) {
                    f.visible = !f.visible;
                    self.dessin.clear();
                }
            }
            Message::Vue(v) => {
                self.vue = v;
                self.dessin.clear();
            }
            Message::Palette(p) => {
                self.design = Design::new(Some(&p));
                self.dessin.clear();
            }
            Message::Fermer => {
                self.garder();
                return iced::exit();
            }
        }
        Task::none()
    }

    fn garder(&self) {
        // Les essais ne touchent pas au fichier de la personne.
        if cfg!(test) {
            return;
        }
        if let Err(e) = etat::ecrire(&self.etat()) {
            eprintln!("hyprdesk-calc : état non gardé : {e}");
        }
    }

    /// L'expression dépend de x : `=` la trace au lieu de la calculer.
    pub fn tracable(&self) -> bool {
        self.mode == Mode::Scientifique
            && matches!(
                evaluer(&self.saisie, syntaxe(), &self.contexte()),
                Err(e) if e.genre == Genre::SansValeur("x".into())
            )
    }

    /// Met l'expression au graphe : dans la première ligne vide, sinon à la
    /// suite. Déjà tracée, elle redevient seulement visible.
    fn tracer(&mut self) {
        let vide = |f: &Trace| f.source.trim().is_empty();
        let i = self
            .fonctions
            .iter()
            .position(|f| f.source == self.saisie)
            .or_else(|| self.fonctions.iter().position(vide))
            .unwrap_or(self.fonctions.len());
        if i >= FONCTIONS {
            self.erreur = Some(t("Six fonctions au plus : retirez-en une").into());
            return;
        }
        let f = Trace::new(std::mem::take(&mut self.saisie));
        if i == self.fonctions.len() {
            self.fonctions.push(f);
        } else {
            self.fonctions[i] = f;
        }
        self.poser(String::new());
        self.graphe_visible = true;
        self.graphe_seul = true;
        self.dessin.clear();
        self.garder();
    }

    /// Remplace l'expression.
    fn poser(&mut self, s: String) {
        self.saisie = s;
        self.fraiche = false;
        self.erreur = None;
        self.calculer_apercu();
    }

    fn calculer_apercu(&mut self) {
        self.apercu = evaluer(&self.saisie, syntaxe(), &self.contexte()).ok();
    }

    /// Ajoute à la fin de l'expression. Juste après un résultat, un nombre
    /// ou une fonction repart de zéro ; un opérateur continue le calcul.
    fn ajouter(&mut self, s: &str) -> Task<Message> {
        let mut v = std::mem::take(&mut self.saisie);
        if self.fraiche {
            let continue_ = s.starts_with([
                '+', '-', '−', '*', '×', '/', '÷', '^', '!', '%', '²', '³', ')',
            ]) || s.trim_start().starts_with("mod");
            if !continue_ {
                v.clear();
            } else if let Some(a) = self.ans
                && evaluer(&v, syntaxe(), &self.contexte())
                    .map_or(true, |w| (w - a).abs() > 1e-14 * a.abs())
            {
                // L'affichage est arrondi (`1÷3`) : `ans` garde toute la
                // précision. Sinon, le nombre se lit mieux.
                v = "ans".into();
            }
        }
        v.push_str(s);
        self.poser(v);
        focus()
    }

    fn egal(&mut self) {
        if self.saisie.trim().is_empty() {
            return;
        }
        if self.tracable() {
            return self.tracer();
        }
        match evaluer(&self.saisie, syntaxe(), &self.contexte()) {
            Ok(v) => {
                let e = std::mem::take(&mut self.saisie);
                // Entrée répétée : le même calcul n'est noté qu'une fois.
                if !self.fraiche {
                    self.historique.push((e, v));
                    let trop = self.historique.len().saturating_sub(etat::HISTORIQUE);
                    self.historique.drain(..trop);
                }
                self.ans = Some(v);
                self.poser(format::nombre(v, fr()));
                self.fraiche = true;
                self.garder();
            }
            Err(e) => self.erreur = Some(e.message(fr())),
        }
    }

    fn memoriser(&mut self, m: Memoire) -> Task<Message> {
        match m {
            Memoire::Vider => self.memoire = None,
            Memoire::Rappeler => {
                if let Some(v) = self.memoire {
                    return self.ajouter(&format::nombre(v, fr()));
                }
            }
            Memoire::Ajouter | Memoire::Retirer => {
                let v = if self.fraiche { self.ans } else { self.apercu };
                if let Some(v) = v {
                    let v = if m == Memoire::Ajouter { v } else { -v };
                    self.memoire = Some(self.memoire.unwrap_or(0.0) + v).filter(|v| v.is_finite());
                }
            }
        }
        focus()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(palette),
            iced::window::close_requests().map(|_| Message::Fermer),
            // Le clavier compte même quand aucun champ ne l'a.
            iced::event::listen_with(|e, statut, _| {
                use iced::keyboard::{Event, Key, key::Named};
                let iced::Event::Keyboard(Event::KeyPressed {
                    key,
                    text,
                    modifiers,
                    ..
                }) = e
                else {
                    return None;
                };
                if let Key::Named(Named::Escape) = key {
                    return Some(Message::Echap);
                }
                if statut == iced::event::Status::Captured || modifiers.control() {
                    return None;
                }
                match key {
                    Key::Named(Named::Enter) => Some(Message::Egal),
                    Key::Named(Named::Backspace) => Some(Message::Retour),
                    _ => text
                        .filter(|t| !t.chars().any(char::is_control))
                        .map(|t| Message::Frappe(t.to_string())),
                }
            }),
        ])
    }
}

pub fn champ_fonction(i: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("fonction-{i}"))
}

/// Le clavier au champ de l'expression, curseur à la fin.
fn focus() -> Task<Message> {
    Task::batch([
        operation::focus(CHAMP),
        operation::move_cursor_to_end(CHAMP),
    ])
}

/// Retire le dernier caractère, ou toute une fonction (`sin(`).
fn reculer(s: &mut String) {
    let Some(c) = s.pop() else { return };
    if c == '(' {
        while s.ends_with(|c: char| c.is_alphabetic() || c == '√' || c == '∛') {
            s.pop();
        }
    }
}

/// Suit la palette publiée par le moteur de thème.
fn palette() -> impl Stream<Item = Message> {
    stream::channel(4, async |mut out| {
        let client = ThemeClient::new();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _veilleur = client.subscribe(move |p| {
            let _ = tx.send(Some(p.clone()));
        });
        while rx.changed().await.is_ok() {
            let p = rx.borrow_and_update().clone();
            if let Some(p) = p
                && out.send(Message::Palette(Box::new(p))).await.is_err()
            {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(Demande::default(), Etat::default(), Design::new(None))
    }

    fn taper(a: &mut App, touches: &[&'static str]) {
        for k in touches {
            let _ = a.update(match *k {
                "=" => Message::Egal,
                "C" => Message::Effacer,
                "<" => Message::Retour,
                k => Message::Touche(k),
            });
        }
    }

    #[test]
    fn pave_et_egal() {
        let mut a = app();
        taper(&mut a, &["1", "2", "×", "3"]);
        assert_eq!(a.apercu, Some(36.0));
        taper(&mut a, &["="]);
        assert_eq!(a.saisie, "36");
        assert_eq!(a.historique, [("12×3".to_string(), 36.0)]);
        // Un opérateur continue, un chiffre recommence.
        taper(&mut a, &["+", "4", "="]);
        assert_eq!(a.saisie, "40");
        taper(&mut a, &["7"]);
        assert_eq!(a.saisie, "7");
        // Entrée répétée ne remplit pas l'historique.
        taper(&mut a, &["=", "=", "="]);
        assert_eq!(a.historique.len(), 3);
    }

    #[test]
    fn la_suite_garde_toute_la_precision() {
        let mut a = app();
        taper(&mut a, &["1", "÷", "3", "=", "×", "3", "="]);
        assert_eq!(a.saisie, "1");
        assert_eq!(a.historique[1].0, "ans×3");
    }

    #[test]
    fn frappe_dans_le_champ_apres_un_resultat() {
        let mut a = app();
        taper(&mut a, &["6", "×", "7", "="]);
        let _ = a.update(Message::Saisie("425".into()));
        assert_eq!(a.saisie, "5");
        taper(&mut a, &["="]);
        let _ = a.update(Message::Saisie("5+".into()));
        assert_eq!(a.saisie, "5+");
        // Collage ou correction au milieu : pris tel quel.
        taper(&mut a, &["C", "6", "="]);
        let _ = a.update(Message::Saisie("16".into()));
        assert_eq!(a.saisie, "16");
    }

    #[test]
    fn erreur_et_retour() {
        let mut a = app();
        taper(&mut a, &["1", "÷", "0"]);
        assert!(a.erreur.is_none() && a.apercu.is_none());
        taper(&mut a, &["="]);
        assert!(a.erreur.is_some() && a.saisie == "1÷0" && a.historique.is_empty());
        taper(&mut a, &["<"]);
        assert!(a.erreur.is_none() && a.saisie == "1÷");
        taper(&mut a, &["sin(", "<"]);
        assert_eq!(a.saisie, "1÷");
    }

    #[test]
    fn memoire() {
        let mut a = app();
        taper(&mut a, &["5"]);
        let _ = a.update(Message::Memoire(Memoire::Ajouter));
        taper(&mut a, &["C", "2"]);
        let _ = a.update(Message::Memoire(Memoire::Retirer));
        assert_eq!(a.memoire, Some(3.0));
        taper(&mut a, &["C", "1", "+"]);
        let _ = a.update(Message::Memoire(Memoire::Rappeler));
        assert_eq!(a.apercu, Some(4.0));
        let _ = a.update(Message::Memoire(Memoire::Vider));
        assert_eq!(a.memoire, None);
    }

    #[test]
    fn fonctions_tracees() {
        let d = Demande {
            fonctions: vec!["x^2".into()],
            ..Default::default()
        };
        let mut a = App::new(d, Etat::default(), Design::new(None));
        assert_eq!(a.mode, Mode::Scientifique);
        assert!(a.graphe_visible && a.graphe_seul);
        let _ = a.update(Message::AjouterFonction);
        let _ = a.update(Message::Fonction(1, "sin(x".into()));
        assert!(a.fonctions[1].expr.is_some());
        let _ = a.update(Message::Fonction(1, "sin(x)+".into()));
        assert!(a.fonctions[1].expr.is_none() && a.fonctions[1].erreur.is_none());
        let _ = a.update(Message::Fonction(1, "foo(x)".into()));
        assert!(a.fonctions[1].erreur.is_some());
        for _ in 0..20 {
            let _ = a.update(Message::AjouterFonction);
        }
        assert_eq!(a.fonctions.len(), FONCTIONS);
        for _ in 0..20 {
            let _ = a.update(Message::RetirerFonction(0));
        }
        assert_eq!(a.fonctions.len(), 1);
        assert!(a.etat().fonctions.is_empty());
    }

    #[test]
    fn egal_trace_une_expression_en_x() {
        let mut a = app();
        // En standard, x n'a pas de sens : une erreur, rien de tracé.
        taper(&mut a, &["x", "="]);
        assert!(a.erreur.is_some() && a.fonctions[0].source.is_empty());
        let _ = a.update(Message::Mode(Mode::Scientifique));
        taper(&mut a, &["C", "x", "²", "="]);
        assert_eq!(a.fonctions[0].source, "x²");
        assert!(a.fonctions[0].expr.is_some() && a.saisie.is_empty());
        assert!(a.historique.is_empty() && a.graphe_visible);
        // La même : pas de doublon. D'autres : jusqu'à six.
        taper(&mut a, &["x", "²", "="]);
        assert_eq!(a.fonctions.len(), 1);
        for s in ["x+1", "x+2", "x+3", "x+4", "x+5"] {
            taper(&mut a, &[s, "="]);
        }
        assert_eq!(a.fonctions.len(), FONCTIONS);
        taper(&mut a, &["x+6", "="]);
        assert!(a.erreur.is_some() && a.saisie == "x+6");
        assert_eq!(a.fonctions.len(), FONCTIONS);
    }

    #[test]
    fn echap_quitte_la_fonction_avant_d_effacer() {
        let mut a = app();
        taper(&mut a, &["1", "2"]);
        let _ = a.update(Message::Fonction(0, "x".into()));
        let _ = a.update(Message::Echap);
        assert_eq!(a.saisie, "12");
        let _ = a.update(Message::Echap);
        assert!(a.saisie.is_empty());
    }

    #[test]
    fn ancien_mode_graphique() {
        let e = Etat {
            mode: "graphique".into(),
            ..Default::default()
        };
        let a = App::new(Demande::default(), e, Design::new(None));
        assert_eq!(a.mode, Mode::Scientifique);
        assert!(a.graphe_visible && !a.graphe_seul);
    }
}
