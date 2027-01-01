//! Fenêtre de HyprStore : état, messages, chargement des données des
//! back-ends (hors du fil de l'interface), raccourcis. Les vues sont dans
//! [`vues`].
//!
//! Cette coquille ne lance aucune opération : les cartes disent l'état
//! (installée, mise à jour, disponible), les actions viennent avec le
//! centre des opérations.

pub mod grille;
pub mod icones;
pub mod instance;
pub mod style;
mod vues;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use hyprdesk_store::backend::Backend;
use hyprdesk_store::chemins::Chemins;
use hyprdesk_store::config::Config;
use hyprdesk_store::detection::Detection;
use hyprdesk_store::diagnostics::Rapport;
use hyprdesk_store::langue::t;
use hyprdesk_store::modele::{PackageCandidate, Source, UpdateCandidate};
use hyprdesk_store::{BackendId, Registre};
use hyprdesk_theme_client::{Palette, ThemeClient};
use iced::futures::{SinkExt, Stream};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::operation;
use iced::{Element, Event, Size, Subscription, Task, Theme, event, window};

use style::Design;

/// Identifiant du champ de recherche (Ctrl+K).
pub const RECHERCHE: &str = "recherche";

/// Pages de la navigation latérale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Accueil,
    Applications,
    Categories,
    Installees,
    MisesAJour,
    Operations,
    Paquets,
    Sources,
    Parametres,
    Diagnostics,
}

/// Rubrique de la navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rubrique {
    Decouvrir,
    Bibliotheque,
    Avance,
}

impl Rubrique {
    pub fn nom(self) -> &'static str {
        t(match self {
            Self::Decouvrir => "DÉCOUVRIR",
            Self::Bibliotheque => "MA BIBLIOTHÈQUE",
            Self::Avance => "AVANCÉ",
        })
    }
}

impl Page {
    pub const TOUTES: [Self; 10] = [
        Self::Accueil,
        Self::Applications,
        Self::Categories,
        Self::Installees,
        Self::MisesAJour,
        Self::Operations,
        Self::Paquets,
        Self::Sources,
        Self::Parametres,
        Self::Diagnostics,
    ];

    /// Identifiant de `--page` et du protocole d'instance.
    pub fn id(self) -> &'static str {
        match self {
            Self::Accueil => "accueil",
            Self::Applications => "applications",
            Self::Categories => "categories",
            Self::Installees => "installees",
            Self::MisesAJour => "mises-a-jour",
            Self::Operations => "operations",
            Self::Paquets => "paquets",
            Self::Sources => "sources",
            Self::Parametres => "parametres",
            Self::Diagnostics => "diagnostics",
        }
    }

    /// Accepte aussi les noms anglais (`home`, `updates`, `settings`…).
    pub fn lire(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        Self::TOUTES
            .into_iter()
            .find(|p| p.id() == s)
            .or(match s.as_str() {
                "home" | "discover" => Some(Self::Accueil),
                "apps" => Some(Self::Applications),
                "installed" => Some(Self::Installees),
                "updates" => Some(Self::MisesAJour),
                "packages" => Some(Self::Paquets),
                "settings" => Some(Self::Parametres),
                _ => None,
            })
    }

    pub fn nom(self) -> &'static str {
        t(match self {
            Self::Accueil => "Accueil",
            Self::Applications => "Applications",
            Self::Categories => "Catégories",
            Self::Installees => "Installées",
            Self::MisesAJour => "Mises à jour",
            Self::Operations => "Opérations",
            Self::Paquets => "Paquets",
            Self::Sources => "Sources",
            Self::Parametres => "Paramètres",
            Self::Diagnostics => "Diagnostics",
        })
    }

    /// Signe de la navigation réduite (toujours accompagné du nom).
    pub fn symbole(self) -> &'static str {
        match self {
            Self::Accueil => "⌂",
            Self::Applications => "▦",
            Self::Categories => "☰",
            Self::Installees => "✓",
            Self::MisesAJour => "↻",
            Self::Operations => "⧗",
            Self::Paquets => "▤",
            Self::Sources => "⛁",
            Self::Parametres => "⚙",
            Self::Diagnostics => "ⓘ",
        }
    }

    pub fn rubrique(self) -> Rubrique {
        match self {
            Self::Accueil | Self::Applications | Self::Categories => Rubrique::Decouvrir,
            Self::Installees | Self::MisesAJour | Self::Operations => Rubrique::Bibliotheque,
            _ => Rubrique::Avance,
        }
    }

    fn rang(self) -> usize {
        Self::TOUTES.iter().position(|p| *p == self).unwrap_or(0)
    }
}

/// Ce qu'une ouverture demande : une vue, jamais une installation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Demande {
    pub page: Option<Page>,
    pub recherche: Option<String>,
    pub app: Option<String>,
    /// Ajoute le back-end de démonstration (première ouverture seulement).
    pub demo: bool,
}

/// État d'une carte, dit en texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtatCarte {
    Disponible,
    Installee,
    MiseAJour,
}

impl EtatCarte {
    pub fn nom(self) -> &'static str {
        t(match self {
            Self::Disponible => "Disponible",
            Self::Installee => "Installée",
            Self::MiseAJour => "Mise à jour disponible",
        })
    }

    /// Libellé court des cartes.
    pub fn court(self) -> &'static str {
        match self {
            Self::MiseAJour => t("Mise à jour"),
            autre => autre.nom(),
        }
    }
}

/// Une entrée du catalogue telle que la fenêtre la montre.
#[derive(Debug, Clone, PartialEq)]
pub struct Carte {
    pub cle: String,
    pub id_natif: String,
    pub nom: String,
    pub resume: String,
    pub version: String,
    pub categories: Vec<String>,
    pub backend: BackendId,
    pub source: String,
    pub icone: Option<PathBuf>,
    pub etat: EtatCarte,
    /// Paquet sans application (bibliothèque) : tableau des paquets seul.
    pub technique: bool,
    /// Application du catalogue portée par ce paquet.
    pub app_id: Option<String>,
    /// Nom, résumé et identifiant pliés (recherche sans casse ni accents).
    plie: String,
}

impl Carte {
    fn depuis(c: &PackageCandidate, installes: &HashSet<String>, maj: &HashSet<String>) -> Self {
        let cle = c.package.cle();
        let etat = if maj.contains(&cle) {
            EtatCarte::MiseAJour
        } else if installes.contains(&cle) {
            EtatCarte::Installee
        } else {
            EtatCarte::Disponible
        };
        Self {
            cle,
            id_natif: c.package.native_id.clone(),
            nom: c.metadata.name.clone(),
            resume: c.metadata.summary.clone(),
            version: c.version.clone(),
            categories: c.metadata.categories.clone(),
            backend: c.package.backend,
            source: c.package.source_id.clone(),
            icone: None,
            etat,
            technique: c.metadata.categories.is_empty(),
            app_id: None,
            plie: plier(&format!(
                "{} {} {}",
                c.metadata.name, c.metadata.summary, c.package.native_id
            )),
        }
    }

    /// Correspond à une recherche (sans casse ni accents).
    pub fn correspond(&self, q: &str) -> bool {
        plier(q)
            .split_whitespace()
            .all(|mot| self.plie.contains(mot))
    }
}

/// Minuscules sans accents, pour comparer.
pub fn plier(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// Données lues chez les back-ends.
#[derive(Debug, Clone, Default)]
pub struct Donnees {
    /// Une carte par paquet (tableau des paquets).
    pub cartes: Vec<Carte>,
    /// Une carte par application (grille), triée par nom.
    pub apps: Vec<Carte>,
    pub mises_a_jour: Vec<(UpdateCandidate, String)>,
    pub sources: Vec<Source>,
    /// Back-end → erreur de lecture (affichée, jamais tue).
    pub erreurs: Vec<(BackendId, String)>,
    pub operations: u64,
}

impl Donnees {
    pub fn applications(&self) -> impl Iterator<Item = &Carte> {
        self.apps.iter()
    }

    pub fn categories(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .applications()
            .flat_map(|c| c.categories.iter().cloned())
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

/// Cartes des applications (STORE.4) : une par application du catalogue,
/// sur le premier de ses paquets connu, avec son nom, son résumé, ses
/// catégories et son icône. Un paquet qui porte plusieurs applications
/// (réglages de Xfce…) en donne plusieurs ; il quitte la liste des paquets
/// techniques. Les cartes que le back-end donne déjà pour des applications
/// (catégories connues) et qu'aucune fiche ne couvre restent.
fn cartes_applications(
    d: &mut Donnees,
    chemins: &Chemins,
    icones: &mut icones::Icones,
) -> Vec<Carte> {
    let mut out = Vec::new();
    let mut portes = HashSet::new();
    if let Ok(cat) = hyprdesk_store::stockage::Catalogue::ouvrir(&chemins.base_catalogue()) {
        enrichir(d, &cat, icones, &mut out, &mut portes);
    }
    out.extend(
        d.cartes
            .iter()
            .enumerate()
            .filter(|(i, c)| !c.technique && !portes.contains(i))
            .map(|(_, c)| c.clone()),
    );
    out.sort_by_key(|c| plier(&c.nom));
    out
}

fn enrichir(
    d: &mut Donnees,
    cat: &hyprdesk_store::stockage::Catalogue,
    icones: &mut icones::Icones,
    out: &mut Vec<Carte>,
    portes: &mut HashSet<usize>,
) {
    let apps = cat.applications().unwrap_or_default();
    let index: HashMap<String, usize> = d
        .cartes
        .iter()
        .enumerate()
        .map(|(i, c)| (c.cle.clone(), i))
        .collect();
    for a in apps.iter().filter(|a| a.est_application()) {
        let Some(i) = a
            .identite
            .variants
            .iter()
            .find_map(|(p, _)| index.get(&p.cle()).copied())
        else {
            continue;
        };
        portes.insert(i);
        d.cartes[i].technique = false;
        let mut c = d.cartes[i].clone();
        c.app_id = Some(a.identite.id.clone());
        c.nom = a.metadata.name.clone();
        c.resume = a.metadata.summary.clone();
        if !a.metadata.categories.is_empty() {
            c.categories = a.metadata.categories.clone();
        }
        if let Some(n) = &a.metadata.icon {
            let p = std::path::Path::new(n);
            c.icone = if p.is_absolute() {
                p.is_file().then(|| p.to_path_buf())
            } else {
                icones.resoudre(n)
            }
            .or(c.icone.take());
        }
        c.technique = false;
        c.plie = plier(&format!(
            "{} {} {} {} {} {}",
            c.nom,
            c.resume,
            c.id_natif,
            a.identite.appstream_ids.join(" "),
            a.mots_cles.join(" "),
            c.categories.join(" ")
        ));
        out.push(c);
    }
}

/// Lecture de tous les back-ends (bloquante).
fn lire(registre: &Registre, chemins: &Chemins) -> Donnees {
    let mut d = Donnees::default();
    let mut icones = icones::Icones::nouveau();
    for b in registre.tous() {
        let b: &Arc<dyn Backend> = b;
        let id = b.id();
        let installes = b.installed().unwrap_or_else(|e| {
            d.erreurs.push((id, e.to_string()));
            Vec::new()
        });
        let maj = b.updates().unwrap_or_default();
        let cles_installes: HashSet<String> = installes.iter().map(|i| i.package.cle()).collect();
        let cles_maj: HashSet<String> = maj.iter().map(|u| u.package.cle()).collect();
        match b.search(&hyprdesk_store::backend::SearchQuery::texte("")) {
            Ok(cands) => d.cartes.extend(cands.iter().map(|c| {
                let mut carte = Carte::depuis(c, &cles_installes, &cles_maj);
                carte.icone = c.metadata.icon.as_deref().and_then(|n| icones.resoudre(n));
                carte
            })),
            Err(e) => d.erreurs.push((id, e.to_string())),
        }
        let noms: HashMap<&str, &str> = d
            .cartes
            .iter()
            .map(|c| (c.cle.as_str(), c.nom.as_str()))
            .collect();
        let maj: Vec<(UpdateCandidate, String)> = maj
            .into_iter()
            .map(|u| {
                let nom = noms
                    .get(u.package.cle().as_str())
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| u.package.native_id.clone());
                (u, nom)
            })
            .collect();
        d.mises_a_jour.extend(maj);
        if let Ok(s) = b.sources() {
            d.sources.extend(s);
        }
    }
    d.apps = cartes_applications(&mut d, chemins, &mut icones);
    d.cartes.sort_by_key(|c| plier(&c.nom));
    d.operations = hyprdesk_store::stockage::Historique::ouvrir(&chemins.base_historique())
        .and_then(|h| h.nombre_operations())
        .unwrap_or(0);
    d
}

/// Position du défilement de la page.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Defilement {
    pub offset: f32,
    pub hauteur: f32,
}

#[derive(Debug, Clone)]
pub enum Message {
    Page(Page),
    Retour,
    Recherche(String),
    Effacer,
    Categorie(Option<String>),
    Actualiser,
    Donnees(Arc<Donnees>),
    /// Index du catalogue vérifié ; `true` s'il a été refait.
    Indexe(bool),
    Detection(Arc<Detection>),
    Diagnostic(Arc<String>),
    Palette(Box<Palette>),
    Demande(Demande),
    Touche(Key, keyboard::Modifiers),
    Ouverte(window::Id, Size),
    /// Échelle de l'écran.
    Echelle(f32),
    Taille(Size),
    Defile(Defilement),
    Rien,
}

/// Entrée des cartes, jouée une fois par fenêtre. Ensuite la grille montre ses
/// cartes telles quelles : défiler en construit sans cesse de nouvelles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrivee {
    Attendue,
    EnCours,
    Passee,
}

pub struct App {
    pub chemins: Chemins,
    pub registre: Registre,
    pub config: Config,
    pub config_avis: Option<String>,
    pub palette: Option<Palette>,
    pub design: Design,
    pub page: Page,
    pub precedentes: Vec<Page>,
    pub recherche: String,
    pub categorie: Option<String>,
    /// `None` : chargement en cours (squelettes).
    pub donnees: Option<Arc<Donnees>>,
    pub detection: Option<Arc<Detection>>,
    pub diagnostic: Option<Arc<String>>,
    pub taille: Size,
    pub defilement: Defilement,
    generation: u64,
    /// Première arrivée des applications : les cartes entrent en cascade.
    pub arrivee: Arrivee,
    /// Indexation du catalogue lancée pour cette lecture.
    indexation: bool,
}

impl App {
    pub fn boot(chemins: Chemins, d: Demande) -> (Self, Task<Message>) {
        let lecture = Config::lire(&chemins.fichier_config());
        let palette = ThemeClient::new().palette().ok();
        let registre = if d.demo {
            Registre::avec_demo()
        } else {
            Registre::systeme()
        };
        let mut app = App {
            design: Design::new(palette.as_ref(), lecture.config.ui.theme),
            config: lecture.config,
            config_avis: lecture.avertissement,
            palette,
            chemins,
            registre,
            page: Page::Accueil,
            precedentes: Vec::new(),
            recherche: String::new(),
            categorie: None,
            donnees: None,
            detection: None,
            diagnostic: None,
            taille: Size::new(1200.0, 800.0),
            defilement: Defilement::default(),
            generation: 0,
            arrivee: Arrivee::Attendue,
            indexation: false,
        };
        let demande = app.appliquer(d);
        let detection = detecter(app.chemins.clone());
        (
            app,
            Task::batch([Task::done(Message::Actualiser), demande, detection]),
        )
    }

    pub fn title(&self) -> String {
        format!("{} — {}", hyprdesk_store::NOM, self.page.nom())
    }

    pub fn theme(&self) -> Theme {
        self.design.theme()
    }

    pub fn view(&self) -> Element<'_, Message> {
        vues::vue(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(palette),
            Subscription::run(instance::demandes),
            event::listen_with(evenements),
        ])
    }

    /// Navigation réduite à des icônes étiquetées sous 900 px.
    pub fn compacte(&self) -> bool {
        self.taille.width < 900.0
    }

    /// La démonstration est-elle chargée ?
    pub fn demo(&self) -> bool {
        self.registre.contient_demo()
    }

    fn aller(&mut self, p: Page) -> Task<Message> {
        if p != self.page {
            self.precedentes.push(self.page);
            if self.precedentes.len() > 32 {
                self.precedentes.remove(0);
            }
            self.page = p;
            self.defilement.offset = 0.0;
        }
        if p == Page::Diagnostics && self.diagnostic.is_none() {
            return self.diagnostiquer();
        }
        Task::none()
    }

    fn appliquer(&mut self, d: Demande) -> Task<Message> {
        let mut t = Task::none();
        if let Some(p) = d.page {
            // Une page demandée s'affiche : la recherche ouverte se ferme.
            self.recherche.clear();
            t = self.aller(p);
        }
        // `--app` : la fiche vient avec le catalogue ; d'ici là, la recherche
        // de l'identifiant.
        if let Some(q) = d.recherche.or(d.app) {
            self.recherche = q;
            self.defilement.offset = 0.0;
        }
        t
    }

    fn actualiser(&mut self) -> Task<Message> {
        self.generation += 1;
        self.donnees = None;
        let (r, c) = (self.registre.clone(), self.chemins.clone());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || lire(&r, &c))
                    .await
                    .unwrap_or_default()
            },
            |d| Message::Donnees(Arc::new(d)),
        )
    }

    fn diagnostiquer(&mut self) -> Task<Message> {
        let (r, c) = (self.registre.clone(), self.chemins.clone());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || Rapport::rassembler(&c, &r).texte())
                    .await
                    .unwrap_or_default()
            },
            |s| Message::Diagnostic(Arc::new(s)),
        )
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        self.arrivee = match (&m, self.arrivee) {
            (Message::Donnees(d), Arrivee::Attendue) if d.applications().next().is_some() => {
                Arrivee::EnCours
            }
            // Autre page, autre liste ou défilement : d'autres cartes.
            (
                Message::Page(_)
                | Message::Retour
                | Message::Recherche(_)
                | Message::Effacer
                | Message::Categorie(_)
                | Message::Actualiser
                | Message::Donnees(_)
                | Message::Demande(_),
                Arrivee::EnCours,
            ) => Arrivee::Passee,
            (Message::Defile(d), Arrivee::EnCours) if d.offset != self.defilement.offset => {
                Arrivee::Passee
            }
            (_, a) => a,
        };
        match m {
            Message::Page(p) => {
                self.recherche.clear();
                return self.aller(p);
            }
            Message::Retour => {
                if !self.recherche.is_empty() {
                    self.recherche.clear();
                } else if let Some(p) = self.precedentes.pop() {
                    self.page = p;
                    self.defilement.offset = 0.0;
                }
            }
            Message::Recherche(q) => {
                self.recherche = q;
                self.defilement.offset = 0.0;
            }
            Message::Effacer => self.recherche.clear(),
            Message::Categorie(c) => {
                self.categorie = c;
                self.defilement.offset = 0.0;
            }
            Message::Actualiser => {
                self.diagnostic = None;
                self.indexation = false;
                let mut t = vec![self.actualiser()];
                if self.page == Page::Diagnostics {
                    t.push(self.diagnostiquer());
                }
                return Task::batch(t);
            }
            Message::Donnees(d) => {
                self.donnees = Some(d);
                // L'index en place sert aussitôt ; vérifié (et refait si
                // ses entrées ont changé) ensuite, sans bloquer la fenêtre.
                if !self.indexation && !self.registre.contient_demo() {
                    self.indexation = true;
                    return indexer(self.registre.clone(), self.chemins.clone());
                }
            }
            Message::Indexe(refait) => {
                if refait {
                    return self.actualiser();
                }
            }
            Message::Detection(d) => self.detection = Some(d),
            Message::Diagnostic(s) => self.diagnostic = Some(s),
            Message::Palette(p) => {
                self.design = Design::new(Some(&p), self.config.ui.theme);
                self.palette = Some(*p);
            }
            Message::Demande(d) => return self.appliquer(d),
            Message::Ouverte(id, s) => {
                self.taille = s;
                return window::scale_factor(id).map(Message::Echelle);
            }
            Message::Echelle(e) => wonderful_iced::capture::set_scale(e),
            Message::Taille(s) => self.taille = s,
            Message::Defile(d) => self.defilement = d,
            Message::Touche(k, mods) => return self.touche(k, mods),
            Message::Rien => {}
        }
        Task::none()
    }

    /// Raccourcis (§4.6).
    fn touche(&mut self, k: Key, mods: keyboard::Modifiers) -> Task<Message> {
        match k.as_ref() {
            Key::Character("k") if mods.control() => {
                operation::focus(RECHERCHE).chain(operation::select_all(RECHERCHE))
            }
            Key::Character("r") if mods.control() => self.update(Message::Actualiser),
            Key::Named(Named::ArrowLeft) if mods.alt() => self.update(Message::Retour),
            Key::Named(Named::Escape) => {
                self.recherche.clear();
                operation::focus_next()
            }
            // Pages au clavier : Alt+↑/↓, ou Ctrl+1…9 et Ctrl+0.
            Key::Named(Named::ArrowUp | Named::ArrowDown) if mods.alt() => {
                let n = Page::TOUTES.len();
                let i = self.page.rang();
                let j = if k == Key::Named(Named::ArrowUp) {
                    (i + n - 1) % n
                } else {
                    (i + 1) % n
                };
                self.update(Message::Page(Page::TOUTES[j]))
            }
            Key::Character(c) if mods.control() => {
                match c
                    .parse::<usize>()
                    .ok()
                    .map(|d| if d == 0 { 9 } else { d - 1 })
                {
                    Some(i) if i < Page::TOUTES.len() => {
                        self.update(Message::Page(Page::TOUTES[i]))
                    }
                    _ => Task::none(),
                }
            }
            _ => Task::none(),
        }
    }
}

/// Vérifie l'index du catalogue, le refait si besoin.
fn indexer(r: Registre, c: Chemins) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let cat = hyprdesk_store::stockage::Catalogue::ouvrir(&c.base_catalogue()).ok()?;
                hyprdesk_store::catalogue::indexer(
                    &cat,
                    &r,
                    &hyprdesk_store::catalogue::Racines::systeme(),
                )
                .ok()
            })
            .await
            .ok()
            .flatten()
        },
        |r| Message::Indexe(r.is_some_and(|r| r.refait)),
    )
}

/// Détection du système, une fois au lancement (bandeau d'état).
fn detecter(c: Chemins) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || Detection::lancer(&c))
                .await
                .ok()
        },
        |d| match d {
            Some(d) => Message::Detection(Arc::new(d)),
            None => Message::Rien,
        },
    )
}

fn evenements(e: Event, statut: event::Status, id: window::Id) -> Option<Message> {
    match e {
        Event::Window(window::Event::Resized(s)) => Some(Message::Taille(s)),
        Event::Window(window::Event::Opened { size, .. }) => Some(Message::Ouverte(id, size)),
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            // Échap et les raccourcis à modificateur passent même quand le
            // champ de recherche a le focus ; le reste lui appartient.
            let a_modificateur = modifiers.control() || modifiers.alt();
            let echap = key == Key::Named(Named::Escape);
            (statut == event::Status::Ignored || a_modificateur || echap)
                .then_some(Message::Touche(key, modifiers))
        }
        _ => None,
    }
}

fn palette() -> impl Stream<Item = Message> {
    iced::stream::channel(4, async |mut out| {
        let client = ThemeClient::new();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _veille = client.subscribe(move |p| {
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

    #[test]
    fn pages_et_identifiants() {
        for p in Page::TOUTES {
            assert_eq!(Page::lire(p.id()), Some(p));
            assert!(!p.nom().is_empty());
        }
        assert_eq!(Page::lire("updates"), Some(Page::MisesAJour));
        assert_eq!(Page::lire(" Paquets "), Some(Page::Paquets));
        assert_eq!(Page::lire("x"), None);
    }

    #[test]
    fn recherche_sans_casse_ni_accents() {
        let r = Registre::demo_seule();
        let c = Chemins::sous(tempfile::tempdir().unwrap().path());
        let d = lire(&r, &c);
        let editeur = d
            .cartes
            .iter()
            .find(|c| c.id_natif == "demo-editor")
            .unwrap();
        assert!(editeur.correspond("EDITEUR"));
        assert!(editeur.correspond("demo texte"));
        assert!(!editeur.correspond("dessin"));
        assert_eq!(editeur.etat, EtatCarte::MiseAJour);
        let codecs = d
            .cartes
            .iter()
            .find(|c| c.id_natif == "demo-codecs")
            .unwrap();
        assert!(codecs.technique, "bibliothèque : tableau des paquets seul");
        assert_eq!(d.applications().count(), 3);
        assert_eq!(d.mises_a_jour.len(), 1);
        assert_eq!(d.mises_a_jour[0].1, "Demo Editor");
        assert_eq!(d.categories(), ["AudioVideo", "Development", "Graphics"]);
        assert!(d.erreurs.is_empty());
    }

    #[test]
    fn catalogue_promeut_le_paquet_de_l_application() {
        use hyprdesk_store::catalogue::AppCatalogue;
        use hyprdesk_store::modele::{AppIdentity, AppMetadata, LienProvenance};
        let r = Registre::demo_seule();
        let dir = tempfile::tempdir().unwrap();
        let c = Chemins::sous(dir.path());
        let paquet = lire(&r, &c)
            .cartes
            .into_iter()
            .find(|c| c.id_natif == "demo-codecs")
            .unwrap();
        let fixture = r.tous().next().unwrap();
        let cand = fixture
            .search(&hyprdesk_store::backend::SearchQuery::texte(""))
            .unwrap()
            .into_iter()
            .find(|x| x.package.cle() == paquet.cle)
            .unwrap();
        let app = AppCatalogue {
            identite: AppIdentity {
                id: "org.exemple.Codecs".into(),
                appstream_ids: vec!["org.exemple.Codecs".into()],
                aliases: vec![],
                variants: vec![(
                    cand.package,
                    LienProvenance::AppStream {
                        source_id: "demo".into(),
                    },
                )],
            },
            kind: "desktop-application".into(),
            metadata: AppMetadata {
                name: "Lecteur de codecs".into(),
                summary: "Lit tout".into(),
                categories: vec!["AudioVideo".into()],
                ..Default::default()
            },
            developpeur: None,
            icone_distante: None,
            mots_cles: vec!["multimédia".into()],
            lanceurs: vec![],
        };
        std::fs::create_dir_all(c.base_catalogue().parent().unwrap()).unwrap();
        hyprdesk_store::stockage::Catalogue::ouvrir(&c.base_catalogue())
            .unwrap()
            .ecrire_index(&[app], &[], "essai")
            .unwrap();
        let d = lire(&r, &c);
        assert!(
            !d.cartes
                .iter()
                .find(|c| c.cle == paquet.cle)
                .unwrap()
                .technique,
            "porte une application : hors des paquets techniques"
        );
        let codecs = d.applications().find(|c| c.cle == paquet.cle).unwrap();
        assert_eq!(codecs.nom, "Lecteur de codecs");
        assert_eq!(codecs.app_id.as_deref(), Some("org.exemple.Codecs"));
        assert!(
            codecs.correspond("multimedia"),
            "mots-clés AppStream cherchés"
        );
        assert_eq!(d.applications().count(), 4);
    }

    #[test]
    fn les_cartes_n_entrent_en_cascade_qu_une_fois() {
        let dir = tempfile::tempdir().unwrap();
        let c = Chemins::sous(dir.path());
        let pleines = Arc::new(lire(&Registre::demo_seule(), &c));
        let (mut app, _) = App::boot(c, Demande::default());
        let _ = app.update(Message::Donnees(Arc::default()));
        assert_eq!(app.arrivee, Arrivee::Attendue, "rien à faire entrer");
        let _ = app.update(Message::Donnees(pleines.clone()));
        assert_eq!(app.arrivee, Arrivee::EnCours);
        // La page se mesure : elle n'a pas défilé.
        let mesure = Defilement {
            offset: 0.0,
            hauteur: 600.0,
        };
        let _ = app.update(Message::Defile(mesure));
        assert_eq!(app.arrivee, Arrivee::EnCours);
        let _ = app.update(Message::Defile(Defilement {
            offset: 40.0,
            ..mesure
        }));
        assert_eq!(app.arrivee, Arrivee::Passee);
        let _ = app.update(Message::Actualiser);
        let _ = app.update(Message::Donnees(pleines));
        assert_eq!(app.arrivee, Arrivee::Passee);
    }

    #[test]
    fn navigation_et_retour() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = App::boot(Chemins::sous(dir.path()), Demande::default());
        let _ = app.update(Message::Page(Page::Paquets));
        let _ = app.update(Message::Page(Page::Sources));
        let _ = app.update(Message::Retour);
        assert_eq!(app.page, Page::Paquets);
        let _ = app.update(Message::Recherche("vlc".into()));
        let _ = app.update(Message::Retour);
        assert!(
            app.recherche.is_empty(),
            "le retour efface d'abord la recherche"
        );
        assert_eq!(app.page, Page::Paquets);
        let _ = app.update(Message::Touche(
            Key::Character("2".into()),
            keyboard::Modifiers::CTRL,
        ));
        assert_eq!(app.page, Page::Applications);
        let _ = app.update(Message::Touche(
            Key::Character("0".into()),
            keyboard::Modifiers::CTRL,
        ));
        assert_eq!(app.page, Page::Diagnostics);
        let _ = app.update(Message::Touche(
            Key::Named(Named::ArrowDown),
            keyboard::Modifiers::ALT,
        ));
        assert_eq!(app.page, Page::Accueil, "Alt+↓ boucle");
        // Toutes les pages au clavier seul.
        let mut vues = std::collections::HashSet::new();
        for _ in 0..Page::TOUTES.len() {
            vues.insert(app.page);
            let _ = app.update(Message::Touche(
                Key::Named(Named::ArrowDown),
                keyboard::Modifiers::ALT,
            ));
        }
        assert_eq!(vues.len(), Page::TOUTES.len());
    }

    #[test]
    fn demande_ouvre_une_vue() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = App::boot(Chemins::sous(dir.path()), Demande::default());
        let _ = app.update(Message::Demande(Demande {
            page: Some(Page::Installees),
            recherche: Some("vlc".into()),
            ..Demande::default()
        }));
        assert_eq!(app.page, Page::Installees);
        assert_eq!(app.recherche, "vlc");
        let _ = app.update(Message::Demande(Demande {
            app: Some("org.videolan.VLC".into()),
            ..Demande::default()
        }));
        assert_eq!(app.recherche, "org.videolan.VLC");
        // Une page seule ferme la recherche ouverte.
        let _ = app.update(Message::Demande(Demande {
            page: Some(Page::Parametres),
            ..Demande::default()
        }));
        assert_eq!(app.page, Page::Parametres);
        assert!(app.recherche.is_empty());
    }
}
