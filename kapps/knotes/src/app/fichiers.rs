//! L'explorateur dans l'application (MLG-720 à 722) : gestes de l'arbre,
//! lecture des dossiers et des icônes hors du fil de l'interface, glisser
//! Wayland de HyprFiles (hyprdesk-dnd).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::futures::{SinkExt, StreamExt};

use iced::widget::{image, operation, svg};
use iced::{Point, Task, window};

use super::{App, Message};
use crate::config::Vue;
use crate::explorateur::{self, Arbre, Edition, Entree, Lu, nom_valide, suivre};
use crate::fouille::{self, Bilan, Trouve};
use crate::langue::{t, tf};
use hyprdesk_theme_client::desktop::Preferences;

pub const CHAMP_FICHIER: &str = "nom-fichier";
pub const CHAMP_RECHERCHE: &str = "chercher-fichiers";

/// Silence avant de lancer la recherche pendant la frappe.
const ATTENTE_RECHERCHE: Duration = Duration::from_millis(300);

/// Un appui qui ne bouge pas plus que ça reste un clic.
const SEUIL_GLISSER: f32 = 6.0;

#[derive(Debug, Clone)]
pub enum Geste {
    /// Ce que montre le volet : notes, fichiers ou recherche.
    Vue(Vue),
    /// Plugin intégré activé ou coupé.
    Activer(bool),
    Lu(PathBuf, Lu),
    Icones(Vec<(String, Option<PathBuf>)>),
    Appui(PathBuf),
    Bouge(PathBuf, Point),
    Relache(PathBuf),
    Survol(Option<PathBuf>),
    Menu(Option<PathBuf>),
    Monter,
    /// Dossier personnel.
    Accueil,
    Precedent,
    Suivant,
    Actualiser,
    Suivre,
    Racine(PathBuf),
    Caches,
    Nouveau {
        dans: PathBuf,
        dossier: bool,
    },
    Renommer(PathBuf),
    Saisie(String),
    Valider,
    Corbeille(PathBuf),
    CopierChemin(PathBuf),
    Montrer(PathBuf),
    Fenetre(window::Id),
    Poignees(window::Id, Option<hyprdesk_dnd::Handles>),
    Dnd(hyprdesk_dnd::Event),
    /// Recherche dans les fichiers (MLG-724).
    /// Un raccourci de navigation : sans effet si l'explorateur est caché.
    Clavier(Box<Geste>),
    Requete(String),
    Lancer(u64),
    Trouves(u64, Vec<Trouve>),
    Fin(u64, Bilan),
    /// Un résultat : le fichier, à la ligne et la colonne trouvées.
    Resultat(PathBuf, Option<(usize, usize)>),
}

/// Ce que le fil de recherche envoie.
enum Envoi {
    Lot(Vec<Trouve>),
    Fin(Bilan),
}

#[derive(Default)]
pub struct Recherche {
    pub requete: String,
    pub trouves: Vec<Trouve>,
    /// `None` : en cours (ou jamais lancée).
    pub bilan: Option<Bilan>,
    /// Racine de la dernière recherche.
    pub racine: Option<PathBuf>,
    generation: u64,
    arret: Arc<AtomicBool>,
}

#[derive(Debug, Clone)]
pub enum Icone {
    Svg(svg::Handle),
    Image(image::Handle),
}

impl Icone {
    fn du_fichier(p: &Path) -> Self {
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
            Self::Svg(svg::Handle::from_path(p))
        } else {
            Self::Image(image::Handle::from_path(p))
        }
    }
}

pub struct Fichiers {
    pub arbre: Arbre,
    /// Icônes cherchées, par nom : trouvée, ou absente (`None`).
    icones: HashMap<String, Option<Icone>>,
    demandees: HashSet<String>,
    /// Images intégrées de hyprdesk-files, par icône grossière.
    integrees: HashMap<&'static str, Icone>,
    /// Icône de chaque élément lu.
    par_chemin: HashMap<PathBuf, Icone>,
    preferences: Option<Preferences>,
    apps: PathBuf,
    appui: Option<(PathBuf, Option<Point>)>,
    /// Ligne sous le pointeur.
    pub survol: Option<PathBuf>,
    fenetre: Option<window::Id>,
    /// Racine et fichier courant au dernier passage : un changement les
    /// fait relire et montrer.
    vu: Option<(PathBuf, Option<PathBuf>)>,
    /// HyprFiles est là : « Montrer dans HyprFiles ».
    pub hyprfiles: bool,
    /// Racines quittées (Précédent) et à retrouver (Suivant).
    pub arriere: Vec<PathBuf>,
    pub avant: Vec<PathBuf>,
    pub recherche: Recherche,
}

impl Fichiers {
    pub fn new() -> Self {
        let donnees = explorateur::donnees().unwrap_or_default();
        Self {
            arbre: Arbre::default(),
            icones: HashMap::new(),
            demandees: HashSet::new(),
            integrees: HashMap::new(),
            par_chemin: HashMap::new(),
            preferences: Preferences::read(&hyprdesk_theme_client::desktop::published_path()),
            apps: hyprdesk_theme_client::desktop::smartui_apps(&donnees),
            appui: None,
            survol: None,
            fenetre: None,
            vu: None,
            hyprfiles: dans_path("hyprfiles"),
            arriere: Vec::new(),
            avant: Vec::new(),
            recherche: Recherche::default(),
        }
    }

    pub fn icone(&self, p: &Path) -> Option<&Icone> {
        self.par_chemin.get(p)
    }

    /// L'icône d'un élément : la première de ses noms trouvée, sinon
    /// l'image intégrée ; et les noms encore à chercher.
    fn poser_icone(&mut self, e: &Entree, a_chercher: &mut Vec<String>) {
        let noms = explorateur::noms_icone(e);
        let trouvee = noms
            .iter()
            .find_map(|n| self.icones.get(n).and_then(Option::as_ref));
        if let Some(i) = trouvee {
            self.par_chemin.insert(e.chemin.clone(), i.clone());
            return;
        }
        a_chercher.extend(
            noms.into_iter()
                .filter(|n| !self.icones.contains_key(n) && self.demandees.insert(n.clone())),
        );
        let grossiere = hyprdesk_files::icons::coarse(&e.chemin, e.dossier);
        let i = self
            .integrees
            .entry(grossiere)
            .or_insert_with(|| {
                Icone::Svg(svg::Handle::from_memory(hyprdesk_files::icons::bundled(
                    &e.chemin, e.dossier,
                )))
            })
            .clone();
        self.par_chemin.insert(e.chemin.clone(), i);
    }

    /// Cherche des noms d'icône hors du fil de l'interface.
    fn chercher(&self, noms: Vec<String>) -> Task<Message> {
        if noms.is_empty() {
            return Task::none();
        }
        let (prefs, apps) = (self.preferences.clone(), self.apps.clone());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    noms.into_iter()
                        .map(|n| {
                            let p = hyprdesk_files::icons::find(&n, prefs.as_ref(), &apps, 32);
                            (n, p)
                        })
                        .collect()
                })
                .await
                .unwrap_or_default()
            },
            |v| Message::Fichiers(Geste::Icones(v)),
        )
    }
}

fn dans_path(nom: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(nom).is_file()))
}

fn lire(dir: PathBuf, caches: bool) -> Task<Message> {
    Task::perform(
        async move {
            let d = dir.clone();
            let lu = tokio::task::spawn_blocking(move || match explorateur::lister(&d, caches) {
                Ok((l, n)) => Lu::Entrees(l, n),
                Err(e) => Lu::Erreur(e),
            })
            .await
            .unwrap_or_else(|e| Lu::Erreur(e.to_string()));
            (dir, lu)
        },
        |(d, lu)| Message::Fichiers(Geste::Lu(d, lu)),
    )
}

impl App {
    /// Racine de l'explorateur : celle fixée, sinon le dossier du fichier
    /// courant, sinon le dossier des notes.
    pub fn racine_fichiers(&self) -> PathBuf {
        self.config
            .racine_fichiers
            .clone()
            .filter(|p| p.is_dir())
            .or_else(|| {
                self.note
                    .chemin
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| self.racine.clone())
    }

    /// L'explorateur se voit.
    pub fn voit_fichiers(&self) -> bool {
        self.config.explorateur && self.config.vue == Vue::Fichiers && self.config.volet
    }

    /// La recherche dans les fichiers se voit.
    pub fn voit_recherche(&self) -> bool {
        self.config.explorateur && self.config.vue == Vue::Recherche && self.config.volet
    }

    /// Change de racine en gardant d'où l'on vient (Précédent).
    fn naviguer(&mut self, p: PathBuf) {
        let ici = self.racine_fichiers();
        if ici == p {
            return;
        }
        self.fichiers.arriere.push(ici);
        self.fichiers.avant.clear();
        self.config.racine_fichiers = Some(p);
        self.garder_reglages();
    }

    /// Lance la recherche de la requête sous la racine, l'ancienne arrêtée.
    fn lancer_recherche(&mut self) -> Task<Message> {
        let racine = self.racine_fichiers();
        let caches = self.config.caches;
        let r = &mut self.fichiers.recherche;
        r.arret.store(true, Ordering::Relaxed);
        r.generation += 1;
        r.trouves.clear();
        let motif = r.requete.trim().to_owned();
        r.racine = Some(racine.clone());
        if motif.is_empty() {
            r.bilan = Some(Bilan::default());
            return Task::none();
        }
        r.bilan = None;
        let arret = Arc::new(AtomicBool::new(false));
        r.arret = arret.clone();
        let g = r.generation;
        let flot = iced::stream::channel(16, async move |mut out| {
            let (envoi, mut recu) = iced::futures::channel::mpsc::unbounded();
            std::thread::spawn(move || {
                let mut lot = Vec::new();
                let mut depuis = Instant::now();
                let bilan = fouille::chercher(&racine, &motif, caches, &arret, |t| {
                    lot.push(t);
                    if lot.len() >= 20 || depuis.elapsed() > Duration::from_millis(120) {
                        let _ = envoi.unbounded_send(Envoi::Lot(std::mem::take(&mut lot)));
                        depuis = Instant::now();
                    }
                });
                if !lot.is_empty() {
                    let _ = envoi.unbounded_send(Envoi::Lot(lot));
                }
                let _ = envoi.unbounded_send(Envoi::Fin(bilan));
            });
            while let Some(e) = recu.next().await {
                if out.send(e).await.is_err() {
                    return;
                }
            }
        });
        Task::run(flot, move |e| {
            Message::Fichiers(match e {
                Envoi::Lot(v) => Geste::Trouves(g, v),
                Envoi::Fin(b) => Geste::Fin(g, b),
            })
        })
    }

    /// Relit les dossiers visibles.
    pub(super) fn relire_fichiers(&self) -> Task<Message> {
        if !self.voit_fichiers() {
            return Task::none();
        }
        let caches = self.config.caches;
        Task::batch(
            self.fichiers
                .arbre
                .a_lire(&self.racine_fichiers())
                .into_iter()
                .map(|d| lire(d, caches)),
        )
    }

    /// Après chaque message : la racine ou le fichier courant ont changé,
    /// l'arbre suit et montre le fichier.
    pub(super) fn suivre_fichiers(&mut self) -> Task<Message> {
        if !self.voit_fichiers() {
            self.fichiers.vu = None;
            return Task::none();
        }
        let vu = (self.racine_fichiers(), self.note.chemin.clone());
        if self.fichiers.vu.as_ref() == Some(&vu) {
            return Task::none();
        }
        if let Some(c) = &vu.1 {
            self.fichiers.arbre.reveler(&vu.0, c);
        }
        self.fichiers.vu = Some(vu);
        self.relire_fichiers()
    }

    /// Un élément renommé : les onglets qui le tiennent (lui ou ce qu'il
    /// contient) suivent.
    fn deplacer_onglets(&mut self, de: &Path, vers: &Path) {
        let suivi = |c: &mut Option<PathBuf>| match c.as_deref().and_then(|p| suivre(p, de, vers)) {
            Some(n) => {
                *c = Some(n);
                true
            }
            None => false,
        };
        if suivi(&mut self.note.chemin) {
            self.nom = hyprdesk_note::depot::nom(self.note.chemin.as_deref().unwrap_or(vers));
        }
        for o in &mut self.onglets {
            if suivi(&mut o.note.chemin) {
                o.nom = hyprdesk_note::depot::nom(o.note.chemin.as_deref().unwrap_or(vers));
            }
        }
        suivi(&mut self.config.derniere);
        suivi(&mut self.config.racine_fichiers);
        self.fichiers.arbre.deplace(de, vers);
    }

    pub(super) fn geste_fichiers(&mut self, g: Geste) -> Task<Message> {
        let f = &mut self.fichiers;
        match g {
            Geste::Vue(v) => {
                self.config.vue = v;
                self.config.volet = true;
                self.garder_reglages();
                self.fichiers.vu = None;
                if v == Vue::Recherche {
                    // La racine a changé depuis la dernière recherche : on la
                    // refait là.
                    let r = &self.fichiers.recherche;
                    let relancer = !r.requete.trim().is_empty()
                        && r.racine.as_ref() != Some(&self.racine_fichiers());
                    let t = if relancer {
                        self.lancer_recherche()
                    } else {
                        Task::none()
                    };
                    return Task::batch([
                        t,
                        operation::focus(CHAMP_RECHERCHE),
                        operation::select_all(CHAMP_RECHERCHE),
                    ]);
                }
                return self.suivre_fichiers();
            }
            Geste::Activer(a) => {
                self.config.explorateur = a;
                if !a {
                    self.config.vue = Vue::Notes;
                }
                self.garder_reglages();
            }
            Geste::Lu(d, lu) => {
                let mut a_chercher = Vec::new();
                if let Lu::Entrees(l, _) = &lu {
                    for e in l {
                        f.poser_icone(e, &mut a_chercher);
                    }
                }
                if f.arbre.lus.get(&d) != Some(&lu) {
                    f.arbre.lus.insert(d, lu);
                }
                return f.chercher(a_chercher);
            }
            Geste::Icones(v) => {
                for (n, p) in v {
                    f.demandees.remove(&n);
                    f.icones.insert(n, p.as_deref().map(Icone::du_fichier));
                }
                let entrees: Vec<Entree> = f
                    .arbre
                    .lus
                    .values()
                    .filter_map(|l| match l {
                        Lu::Entrees(l, _) => Some(l.clone()),
                        Lu::Erreur(_) => None,
                    })
                    .flatten()
                    .collect();
                let mut reste = Vec::new();
                for e in &entrees {
                    f.poser_icone(e, &mut reste);
                }
                return f.chercher(reste);
            }
            Geste::Appui(p) => {
                f.arbre.menu = None;
                f.appui = Some((p, None));
            }
            Geste::Bouge(p, pt) => {
                let Some((q, depart)) = &mut f.appui else {
                    return Task::none();
                };
                if *q != p {
                    return Task::none();
                }
                match depart {
                    None => *depart = Some(pt),
                    Some(d) if d.distance(pt) > SEUIL_GLISSER => {
                        // Le glisser de HyprFiles : vers lui, le bureau, une
                        // autre application.
                        if let Some(id) = f.fenetre
                            && hyprdesk_dnd::start(id, std::slice::from_ref(&p))
                        {
                            f.appui = None;
                        }
                    }
                    Some(_) => {}
                }
            }
            Geste::Relache(p) => {
                if f.appui.take().is_none_or(|(q, _)| q != p) {
                    return Task::none();
                }
                if p.is_dir() {
                    if !f.arbre.ouverts.remove(&p) {
                        f.arbre.ouverts.insert(p.clone());
                        return lire(p, self.config.caches);
                    }
                } else {
                    return self.ouvrir_onglet(Some(p), true);
                }
            }
            Geste::Survol(p) => f.survol = p,
            Geste::Menu(p) => {
                f.arbre.menu = if f.arbre.menu == p { None } else { p };
            }
            Geste::Monter => {
                let r = self.racine_fichiers();
                if let Some(parent) = r.parent() {
                    self.fichiers.arbre.ouverts.insert(r.clone());
                    self.naviguer(parent.to_path_buf());
                }
            }
            Geste::Accueil => {
                if let Some(h) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
                    self.naviguer(PathBuf::from(h));
                }
            }
            Geste::Precedent => {
                if let Some(p) = self.fichiers.arriere.pop() {
                    let ici = self.racine_fichiers();
                    self.fichiers.avant.push(ici);
                    self.config.racine_fichiers = Some(p);
                    self.garder_reglages();
                }
            }
            Geste::Suivant => {
                if let Some(p) = self.fichiers.avant.pop() {
                    let ici = self.racine_fichiers();
                    self.fichiers.arriere.push(ici);
                    self.config.racine_fichiers = Some(p);
                    self.garder_reglages();
                }
            }
            Geste::Clavier(g) => {
                if self.voit_fichiers() {
                    return self.geste_fichiers(*g);
                }
            }
            Geste::Actualiser => {
                self.fichiers.arbre.lus.clear();
                return self.relire_fichiers();
            }
            Geste::Requete(q) => {
                let r = &mut self.fichiers.recherche;
                r.requete = q;
                r.generation += 1;
                let g = r.generation;
                return Task::perform(tokio::time::sleep(ATTENTE_RECHERCHE), move |()| {
                    Message::Fichiers(Geste::Lancer(g))
                });
            }
            Geste::Lancer(g) => {
                if g == self.fichiers.recherche.generation || g == 0 {
                    return self.lancer_recherche();
                }
            }
            Geste::Trouves(g, v) => {
                if g != f.recherche.generation {
                    return Task::none();
                }
                let mut a_chercher = Vec::new();
                for t in &v {
                    let e = Entree {
                        chemin: t.chemin.clone(),
                        nom: String::new(),
                        dossier: t.dossier,
                    };
                    f.poser_icone(&e, &mut a_chercher);
                }
                f.recherche.trouves.extend(v);
                return f.chercher(a_chercher);
            }
            Geste::Fin(g, b) => {
                if g == f.recherche.generation {
                    f.recherche.bilan = Some(b);
                }
            }
            // Un dossier trouvé : l'explorateur s'y place.
            Geste::Resultat(p, _) if p.is_dir() => {
                self.naviguer(p);
                self.config.vue = Vue::Fichiers;
                self.garder_reglages();
                self.fichiers.vu = None;
                return self.suivre_fichiers();
            }
            Geste::Resultat(p, ou) => {
                let t = self.ouvrir_onglet(Some(p), true);
                if let Some((l, c)) = ou {
                    self.aller_a(l, c);
                }
                return t;
            }
            // La racine suit le fichier courant, ou reste où elle est.
            Geste::Suivre => {
                self.config.racine_fichiers = match self.config.racine_fichiers {
                    Some(_) => None,
                    None => Some(self.racine_fichiers()),
                };
                self.garder_reglages();
            }
            Geste::Racine(p) => {
                f.arbre.menu = None;
                self.naviguer(p);
            }
            Geste::Caches => {
                self.config.caches = !self.config.caches;
                self.fichiers.arbre.lus.clear();
                self.garder_reglages();
                return self.relire_fichiers();
            }
            Geste::Nouveau { dans, dossier } => {
                f.arbre.menu = None;
                f.arbre.ouverts.insert(dans.clone());
                f.arbre.edition = Some(Edition::Creer {
                    dans: dans.clone(),
                    dossier,
                    nom: String::new(),
                });
                return Task::batch([
                    lire(dans, self.config.caches),
                    operation::focus(CHAMP_FICHIER),
                ]);
            }
            Geste::Renommer(p) => {
                f.arbre.menu = None;
                let nom = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                f.arbre.edition = Some(Edition::Renommer { chemin: p, nom });
                return Task::batch([
                    operation::focus(CHAMP_FICHIER),
                    operation::select_all(CHAMP_FICHIER),
                ]);
            }
            Geste::Saisie(s) => {
                if let Some(e) = &mut f.arbre.edition {
                    *e.nom_mut() = s;
                }
            }
            Geste::Valider => return self.valider_fichier(),
            Geste::Corbeille(p) => {
                f.arbre.menu = None;
                let nom = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match trash::delete(&p) {
                    Ok(()) => {
                        self.info = Some(tf("« {} » mis à la corbeille", &[&nom]));
                        f.arbre.ouverts.retain(|d| !d.starts_with(&p));
                    }
                    Err(e) => self.erreur = Some(tf("Erreur : {}", &[&e.to_string()])),
                }
                return self.relire_fichiers();
            }
            Geste::CopierChemin(p) => {
                f.arbre.menu = None;
                return iced::clipboard::write(p.to_string_lossy().into_owned());
            }
            Geste::Montrer(p) => {
                f.arbre.menu = None;
                montrer(p);
            }
            Geste::Fenetre(id) => {
                f.fenetre = Some(id);
                // Dès l'ouverture : le pointeur Wayland doit avoir vu l'appui
                // qui lancera un glissé (comme HyprFiles, MLG-561).
                return window::run(id, |w| hyprdesk_dnd::handles(w))
                    .map(move |h| Message::Fichiers(Geste::Poignees(id, h)));
            }
            Geste::Poignees(id, h) => {
                if let Some(h) = h {
                    hyprdesk_dnd::register(id, h);
                }
            }
            Geste::Dnd(hyprdesk_dnd::Event::Received { paths, .. }) => {
                // Des fichiers déposés : un onglet chacun ; un dossier devient
                // la racine de l'explorateur.
                let mut taches = Vec::new();
                for p in paths {
                    if p.is_dir() {
                        if self.config.explorateur {
                            self.naviguer(p);
                            self.config.vue = Vue::Fichiers;
                            self.config.volet = true;
                            self.garder_reglages();
                        }
                    } else {
                        taches.push(self.ouvrir_onglet(Some(p), true));
                    }
                }
                return Task::batch(taches);
            }
            Geste::Dnd(_) => {}
        }
        Task::none()
    }

    fn valider_fichier(&mut self) -> Task<Message> {
        let Some(e) = self.fichiers.arbre.edition.take() else {
            return Task::none();
        };
        let Some(nom) = nom_valide(e.nom()).map(str::to_owned) else {
            // Rien de valable : on laisse tomber, sans bruit pour un nom vide.
            if !e.nom().trim().is_empty() {
                self.erreur = Some(tf("Erreur : {}", &[&t("ce nom ne convient pas")]));
            }
            return Task::none();
        };
        let caches = self.config.caches;
        match e {
            Edition::Creer { dans, dossier, .. } => {
                let p = dans.join(&nom);
                if p.exists() {
                    self.erreur = Some(tf("Erreur : {}", &[&t("ce nom est déjà pris")]));
                    return Task::none();
                }
                let fait = if dossier {
                    std::fs::create_dir(&p)
                } else {
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&p)
                        .map(drop)
                };
                if let Err(err) = fait {
                    self.erreur = Some(tf("Erreur : {}", &[&err.to_string()]));
                    return Task::none();
                }
                let relu = lire(dans, caches);
                if dossier {
                    self.fichiers.arbre.ouverts.insert(p.clone());
                    Task::batch([relu, lire(p, caches)])
                } else {
                    Task::batch([relu, self.ouvrir_onglet(Some(p), true)])
                }
            }
            Edition::Renommer { chemin, .. } => {
                let Some(parent) = chemin.parent() else {
                    return Task::none();
                };
                let vers = parent.join(&nom);
                if vers == chemin {
                    return Task::none();
                }
                if vers.exists() {
                    self.erreur = Some(tf("Erreur : {}", &[&t("ce nom est déjà pris")]));
                    return Task::none();
                }
                if let Err(err) = std::fs::rename(&chemin, &vers) {
                    self.erreur = Some(tf("Erreur : {}", &[&err.to_string()]));
                    return Task::none();
                }
                self.deplacer_onglets(&chemin, &vers);
                self.garder_reglages();
                self.relire_fichiers()
            }
        }
    }

    /// Curseur sur l'occurrence trouvée, la requête sélectionnée.
    fn aller_a(&mut self, l: usize, c: usize) {
        let texte = self.contenu.text();
        let Some(ligne) = texte.lines().nth(l) else {
            return;
        };
        if !ligne.is_char_boundary(c.min(ligne.len())) {
            return;
        }
        let c = c.min(ligne.len());
        // Le texte que `content:` cherchait, là où il a été trouvé.
        let requete = &self.fichiers.recherche.requete;
        let n = hyprdesk_files::search::Query::parse(requete)
            .ok()
            .and_then(|q| {
                q.contents()
                    .into_iter()
                    .find(|m| fouille::position(&ligne[c..], m) == Some(0))
                    .map(|m| m.chars().count())
            })
            .unwrap_or(0);
        let fin = ligne[c..]
            .char_indices()
            .nth(n)
            .map_or(ligne.len(), |(i, _)| c + i);
        self.contenu.move_to(super::Cursor {
            position: super::position(l, fin),
            selection: Some(super::position(l, c)),
        });
    }

    /// Échap : la saisie ou le menu de l'explorateur d'abord.
    pub(super) fn echap_fichiers(&mut self) -> bool {
        self.fichiers.arbre.edition.take().is_some() || self.fichiers.arbre.menu.take().is_some()
    }
}

/// Montre l'élément dans le gestionnaire de fichiers (FileManager1, que
/// HyprFiles sert), sinon ouvre son dossier.
fn montrer(p: PathBuf) {
    std::thread::spawn(move || {
        let uri = hyprdesk_files::uri::from_path(&p);
        let fait = uri.is_some_and(|u| {
            // Chaîne GVariant entre apostrophes.
            let u = u.replace('\\', "\\\\").replace('\'', "\\'");
            std::process::Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    "org.freedesktop.FileManager1",
                    "--object-path",
                    "/org/freedesktop/FileManager1",
                    "--method",
                    "org.freedesktop.FileManager1.ShowItems",
                    &format!("['{u}']"),
                    "",
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        });
        if !fait && let Some(d) = p.parent() {
            super::ouvrir_dehors(d);
        }
    });
}

impl Default for Fichiers {
    fn default() -> Self {
        Self::new()
    }
}
