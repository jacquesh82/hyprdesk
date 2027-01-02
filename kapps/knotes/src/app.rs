//! État et mises à jour de la fenêtre HyprNote.
//!
//! Dans le dossier de notes, l'enregistrement est automatique (une seconde
//! après la dernière frappe, et avant de quitter une note). Ailleurs, un
//! fichier n'est écrit que par Ctrl+S.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crate::ui::editeur::{Action, Content, Cursor, Edit, Position};
use hyprdesk_note::annuler::{self, Genre, Historique};
use hyprdesk_note::depot::{self, Erreur, Note};
use hyprdesk_note::recherche::{self, Trouvee};
use hyprdesk_note::syntaxe::Langage;
use hyprdesk_note::texte::{self, Compte, Entree, Prefixe};
use iced::futures::{SinkExt, Stream};
use iced::widget::operation;
use iced::{Element, Subscription, Task, Theme, stream};
use kthemes::{Palette, ThemeClient};
use serde::{Deserialize, Serialize};

use crate::config::{self, Affichage, Config, TAILLES};
use crate::langue::{t, tf};
use crate::plugins::{Effet, GESTION, Plugins};
use crate::ui::style::Design;
use hyprnote_plugin::{Document, Event as PluginEvent, Portee};

mod apercu;
mod edition;
mod fichiers;
mod lecture;
pub use apercu::{Apercu, Copie};
pub use edition::{Chemin, Commande, Sens, chemin_de, formatable};
pub use fichiers::{CHAMP_FICHIER, CHAMP_RECHERCHE, Geste, Icone};
pub use lecture::{CHAMP_LIGNE, CHAMP_MOTIF, Geste as GesteLecture, Lecture};

pub const EDITEUR: &str = "editeur";
/// L'aperçu (clavier), et sa zone défilante.
pub const VUE_APERCU: &str = "apercu";
pub const DEFILE_APERCU: &str = "defile-apercu";
pub const CHAMP_NOTES: &str = "chercher-notes";
pub const CHAMP_NOTE: &str = "chercher-note";

/// Silence avant l'enregistrement automatique, et avant l'aperçu.
const REPOS: Duration = Duration::from_millis(1000);
const APERCU: Duration = Duration::from_millis(150);
/// Frappe sans pause : on enregistre quand même, à ce rythme.
const SANS_PAUSE: Duration = Duration::from_secs(10);

/// Ce qu'une ouverture demande.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Demande {
    pub fichier: Option<PathBuf>,
    pub nouvelle: bool,
}

/// Ce qu'on fera une fois la note courante mise à l'abri.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suite {
    Ouvrir(PathBuf),
    Nouvelle,
    /// Ferme l'onglet courant.
    Fermer,
    Quitter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reponse {
    Enregistrer,
    Abandonner,
    Revenir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflit {
    Garder,
    Prendre,
    Copie,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Explorateur de fichiers (MLG-720).
    Fichiers(Geste),
    /// Gros fichier en lecture (MLG-711).
    Lecture(GesteLecture),
    Edition(Action),
    /// Sélection et gestes de l'aperçu (MLG-740).
    GesteApercu(hyprdesk_selection::Geste),
    /// Un titre du plan (MLG-742), puis sa remontée en haut de l'éditeur.
    Titre(usize),
    TitreEnHaut(usize),
    /// Menu contextuel, presse-papiers, chemin, format, sélection
    /// verticale (MLG-728 à MLG-731).
    Commande(Commande),
    /// Entrée dans l'éditeur : continue les listes.
    Entree,
    Annuler,
    Retablir,
    Entourer(&'static str),
    Prefixer(Prefixe),
    InsererLien,
    /// Plus de frappe depuis la modification de ce numéro.
    Repos(u64),
    Apercu(u64),
    Enregistrer,
    Aller(Suite),
    Repondre(Reponse),
    Conflit(Conflit),
    Nom(String),
    NomValide,
    /// `.md` ↔ `.txt`.
    Format,
    Corbeille,
    Requete(String),
    Liste(u64, Vec<Note>, Option<Vec<Trouvee>>),
    Tic,
    ChercherNote,
    Motif(String),
    /// Occurrence suivante (vrai) ou précédente.
    Occurrence(bool),
    Echap,
    ChercherNotes,
    Affichage(Affichage),
    Volet,
    ChasseFixe,
    Numeros,
    RetourLigne,
    Taille(f32),
    Lien(String),
    OuvrirDossier,
    /// Une fenêtre de plus (Ctrl+Maj+N).
    NouvelleFenetre,
    /// Une ouverture passée par une autre (instance.rs) : un onglet.
    Demande(Demande),
    NouvelOnglet,
    Onglet(usize),
    /// Onglet suivant (+1) ou précédent (-1).
    OngletVoisin(i64),
    FermerOnglet(usize),
    Palette(Box<Palette>),
    /// Appel d'un plugin (MLG-713).
    Plugin(Box<hyprnote_plugin::Call>),
    /// Panneau à ouvrir (un plugin, ou la liste), ou à fermer.
    Panneau(Option<String>),
    /// Bouton (valeur `None`) ou champ validé dans le panneau d'un plugin.
    PluginGeste(String, String, Option<String>),
    /// Saisie dans un champ du panneau d'un plugin.
    PluginChamp(String, String, String),
    PluginAction(String, String),
    /// Proposition appliquée (`true`) ou écartée.
    Proposition(usize, bool),
    PluginActiver(String, bool),
    PluginsRelire,
    PluginsDossier,
    /// Ctrl + touche sans usage dans HyprNote : peut-être un plugin.
    Raccourci(String),
}

/// La note dans l'éditeur.
#[derive(Debug, Default)]
pub struct Ouverte {
    /// `None` : nouvelle note, pas encore de fichier.
    pub chemin: Option<PathBuf>,
    /// Ce que le disque contenait à la dernière lecture ou écriture.
    connu: Option<String>,
    /// Date et taille du fichier à ce moment.
    signature: Option<(SystemTime, u64)>,
    /// Dans le dossier de notes : enregistrement automatique.
    pub interne: bool,
    /// Le nom suit la première ligne, tant que la personne n'en choisit pas.
    nom_auto: bool,
    pub markdown: bool,
    crlf: bool,
    pub modifiee: bool,
}

/// Une note dans un onglet qu'on ne voit pas : ce que l'onglet courant
/// tient dans `App`, mis de côté.
pub struct Onglet {
    note: Ouverte,
    contenu: Content,
    apercu: Apercu,
    compte: Compte,
    historique: Historique,
    enregistree: Instant,
    pub nom: String,
    recherche: Option<Recherche>,
    conflit: Option<Erreur>,
    lecture: Option<Lecture>,
}

impl Onglet {
    fn vide() -> Self {
        Self {
            note: Ouverte::default(),
            contenu: Content::new(),
            apercu: Apercu::default(),
            compte: Compte::default(),
            historique: Historique::default(),
            enregistree: Instant::now(),
            nom: String::new(),
            recherche: None,
            conflit: None,
            lecture: None,
        }
    }
}

/// Du texte que le disque n'a pas.
fn perdrait(note: &Ouverte, contenu: &Content, lecture: Option<&Lecture>) -> bool {
    if let Some(l) = lecture {
        return App::lecture_a_perdre(l, &contenu.text());
    }
    if !note.modifiee {
        return false;
    }
    let t = contenu.text();
    let t = if note.crlf { texte::vers_crlf(&t) } else { t };
    match &note.connu {
        Some(c) => *c != t,
        None => !t.trim().is_empty(),
    }
}

#[derive(Debug, Default)]
pub struct Recherche {
    pub motif: String,
    pub trouvees: Vec<(usize, Range<usize>)>,
    pub i: usize,
}

pub struct App {
    pub design: Design,
    pub config: Config,
    fichier_config: Option<PathBuf>,
    /// Le volet d'avant la lecture (ce qu'il montrait, ouvert ou non),
    /// rendu quand on la quitte.
    volet_avant_lecture: Option<(config::Vue, bool)>,
    pub racine: PathBuf,
    pub note: Ouverte,
    pub contenu: Content,
    pub apercu: Apercu,
    pub compte: Compte,
    pub historique: Historique,
    /// Numéro de la dernière modification.
    generation: u64,
    enregistree: Instant,
    pub nom: String,
    pub notes: Vec<Note>,
    pub trouvees: Option<Vec<Trouvee>>,
    pub requete: String,
    demande_liste: u64,
    pub recherche: Option<Recherche>,
    pub conflit: Option<Erreur>,
    /// Un fichier trop gros pour l'éditeur, lu par morceaux (MLG-711) :
    /// l'éditeur ne sert pas, rien ne s'enregistre.
    pub lecture: Option<Lecture>,
    pub dialogue: Option<Suite>,
    pub erreur: Option<String>,
    pub info: Option<String>,
    /// Menu contextuel de l'éditeur ouvert, au point de la fenêtre
    /// (MLG-728).
    pub menu_editeur: Option<iced::Point>,
    /// Sélection verticale en cours (MLG-731).
    pub bloc: Option<hyprdesk_note::colonne::Bloc>,
    /// Texte choisi dans l'aperçu (MLG-740), et menu ouvert : son point, et
    /// le bloc visé (MLG-741).
    pub choix_apercu: Option<String>,
    menu_apercu: Option<(iced::Point, Option<usize>)>,
    /// Dernier ordre donné à l'aperçu, numéroté.
    pub ordre_apercu: (u64, hyprdesk_selection::Ordre),
    /// Blocs de l'aperçu à l'écran, et titre demandé dans le plan (MLG-742).
    vus: Option<(usize, usize)>,
    titre_vise: Option<usize>,
    pub plugins: Plugins,
    /// Tous les onglets ; celui d'indice `actif` est vide, sa note est
    /// dans les champs ci-dessus.
    pub onglets: Vec<Onglet>,
    pub actif: usize,
    /// Ouvertures arrivées pendant une question.
    attente: Vec<Demande>,
    pub fichiers: fichiers::Fichiers,
}

fn dire(e: &Erreur) -> String {
    let s = match e {
        Erreur::Io(s) => return tf("Erreur : {}", &[s]),
        Erreur::TropGros => t("fichier trop gros (4 Mio au plus)"),
        Erreur::PasDuTexte => t("ce fichier n'est pas du texte UTF-8"),
        Erreur::PasUnFichier => t("ce n'est pas un fichier"),
        Erreur::Existe => t("ce nom est déjà pris"),
        Erreur::NomInvalide => t("ce nom ne convient pas"),
        Erreur::Change => t("le fichier a changé sur le disque"),
        Erreur::Disparu => t("le fichier n'est plus là"),
    };
    tf("Erreur : {}", &[&s])
}

fn signer(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn position(line: usize, column: usize) -> Position {
    Position { line, column }
}

/// Un remplacement garde la fin de ligne finale du texte remplacé : une
/// réponse d'IA arrive rognée, le fichier ne doit pas perdre son dernier
/// saut de ligne.
fn garder_fin(avant: &str, mut apres: String) -> String {
    if avant.ends_with('\n') && !apres.is_empty() && !apres.ends_with('\n') {
        apres.push('\n');
    }
    apres
}

/// Position (ligne, octet dans la ligne) d'un décalage dans le texte.
fn vers_position(texte: &str, o: usize) -> Position {
    let avant = &texte[..o];
    let line = avant.matches('\n').count();
    let column = o - avant.rfind('\n').map_or(0, |i| i + 1);
    position(line, column)
}

/// Décalage dans le texte d'une position (bornée au texte).
fn vers_decalage(texte: &str, p: Position) -> usize {
    let mut o = 0;
    for (i, l) in texte.split('\n').enumerate() {
        if i == p.line {
            return o + p.column.min(l.len());
        }
        o += l.len() + 1;
    }
    texte.len()
}

impl App {
    pub fn ouvrir(d: Demande, dossier: Option<PathBuf>) -> (Self, Task<Message>) {
        let fichier = config::fichier();
        let (config, reecrire) = fichier
            .as_deref()
            .map_or((Config::default(), false), config::lire);
        let racine = dossier
            .or_else(|| config.dossier.clone())
            .or_else(depot::dossier_defaut)
            .unwrap_or_else(|| PathBuf::from("Notes"));
        let design = Design::new(ThemeClient::new().palette().ok().as_ref());
        let mut app = Self::new(config, racine, design);
        app.fichier_config = fichier.filter(|_| reecrire);
        app.plugins = Plugins::demarrer(crate::langue::fr());
        app.premiere(d);
        crate::instance::tenir(app.chemins());
        app.plan_au_lancement();
        let liste = app.rafraichir();
        let foyer = app.foyer();
        (app, Task::batch([liste, foyer]))
    }

    fn new(config: Config, racine: PathBuf, design: Design) -> Self {
        Self {
            design,
            config,
            fichier_config: None,
            volet_avant_lecture: None,
            racine,
            note: Ouverte {
                interne: true,
                markdown: true,
                ..Default::default()
            },
            contenu: Content::new(),
            apercu: Apercu::default(),
            compte: Compte::default(),
            historique: Historique::default(),
            generation: 0,
            enregistree: Instant::now(),
            nom: String::new(),
            notes: Vec::new(),
            trouvees: None,
            requete: String::new(),
            demande_liste: 0,
            recherche: None,
            conflit: None,
            dialogue: None,
            erreur: None,
            info: None,
            menu_editeur: None,
            bloc: None,
            choix_apercu: None,
            menu_apercu: None,
            ordre_apercu: Default::default(),
            vus: None,
            titre_vise: None,
            plugins: Plugins::aucun(crate::langue::fr()),
            onglets: vec![Onglet::vide()],
            actif: 0,
            attente: Vec::new(),
            lecture: None,
            fichiers: fichiers::Fichiers::new(),
        }
    }

    /// Première note : celle qu'on demande, sinon la dernière ouverte, sinon
    /// la plus récente, sinon une page blanche.
    fn premiere(&mut self, d: Demande) {
        if let Some(f) = d.fichier {
            self.charger(&f);
        } else if !d.nouvelle {
            let derniere = self
                .config
                .derniere
                .clone()
                .filter(|p| depot::dans(&self.racine, p));
            let note = derniere.or_else(|| {
                let l = depot::lister(&self.racine);
                l.into_iter().next().map(|n| n.chemin)
            });
            if let Some(p) = note {
                self.charger(&p);
            }
        }
    }

    pub fn titre(&self) -> String {
        let point = if self.note.modifiee { "● " } else { "" };
        let nom = if self.nom.is_empty() {
            t("Nouvelle note")
        } else {
            &self.nom
        };
        format!("{point}{nom} — KNotes")
    }

    pub fn theme(&self) -> Theme {
        self.design.theme()
    }

    /// Langage de la note : Markdown, texte, ou format de données d'après
    /// l'extension du fichier.
    pub fn langage(&self) -> Langage {
        if self.note.markdown {
            return Langage::Markdown;
        }
        self.note
            .chemin
            .as_deref()
            .map_or(Langage::Texte, Langage::du_chemin)
    }

    /// Le bouton `.md` ↔ `.txt` : pour une note, jamais pour un autre
    /// fichier (`config.yml` ne devient pas `config.md`).
    pub fn note_convertible(&self) -> bool {
        self.lecture.is_none() && self.note.chemin.as_deref().is_none_or(depot::est_note)
    }

    /// Chasse fixe : demandée, ou un format de données.
    pub fn chasse_fixe(&self) -> bool {
        self.config.chasse_fixe || self.langage().structure()
    }

    pub fn view(&self) -> Element<'_, Message> {
        crate::ui::vue(self)
    }

    // ---- Texte ----

    /// Le texte tel qu'il s'écrira.
    fn texte(&self) -> String {
        let t = self.contenu.text();
        if self.note.crlf {
            texte::vers_crlf(&t)
        } else {
            t
        }
    }

    fn poser(&mut self, t: &str) {
        self.contenu = Content::with_text(t);
        self.relire();
    }

    /// Recalcule ce qui dépend du texte.
    fn relire(&mut self) {
        let t = self.contenu.text();
        self.compte = texte::compter(&t);
        let avant = self.apercu.version;
        self.apercu.lire(if self.note.markdown { &t } else { "" });
        if self.apercu.version != avant {
            self.oublier_apercu();
        }
    }

    /// Sélection, menu et place dans l'aperçu : ceux d'un autre texte.
    fn oublier_apercu(&mut self) {
        self.choix_apercu = None;
        self.menu_apercu = None;
        self.vus = None;
        self.titre_vise = None;
    }

    fn copie(contenu: &Content) -> annuler::Copie {
        let p = contenu.cursor().position;
        annuler::Copie {
            texte: contenu.text(),
            curseur: (p.line, p.column),
        }
    }

    fn noter(&mut self, g: Genre) {
        let contenu = &self.contenu;
        self.historique
            .avant(g, Instant::now(), || Self::copie(contenu));
    }

    fn revenir(&mut self, c: annuler::Copie) -> Task<Message> {
        self.bloc = None;
        self.contenu = Content::with_text(&c.texte);
        self.contenu.move_to(Cursor {
            position: position(c.curseur.0, c.curseur.1),
            selection: None,
        });
        self.touchee()
    }

    /// Après chaque modification : aperçu et enregistrement différés.
    fn touchee(&mut self) -> Task<Message> {
        // Un gros fichier : le passage modifié attend « Terminer » ; rien
        // ne s'enregistre tout seul.
        if let Some(l) = &self.lecture {
            if l.edition.is_some() {
                self.note.modifiee = true;
            }
            return Task::none();
        }
        if !self.note.modifiee {
            self.note.modifiee = true;
            self.enregistree = Instant::now();
        }
        self.info = None;
        self.generation += 1;
        let g = self.generation;
        self.chercher_note(false);
        if self.enregistree.elapsed() > SANS_PAUSE {
            self.enregistrer_seul();
        }
        let apres = |d, m: fn(u64) -> Message| {
            Task::perform(
                async move {
                    tokio::time::sleep(d).await;
                    g
                },
                m,
            )
        };
        Task::batch([apres(APERCU, Message::Apercu), apres(REPOS, Message::Repos)])
    }

    /// Remplace une étendue ; un seul pas d'annulation.
    fn remplacer(&mut self, de: Position, a: Position, par: String) -> Task<Message> {
        self.noter(Genre::Autre);
        self.contenu.move_to(Cursor {
            position: a,
            selection: Some(de),
        });
        self.contenu
            .perform(Action::Edit(Edit::Paste(Arc::new(par))));
        self.touchee()
    }

    /// Début et fin de la sélection (confondus sans sélection).
    fn selection(&self) -> (Position, Position) {
        let c = self.contenu.cursor();
        let (a, b) = (c.position, c.selection.unwrap_or(c.position));
        if (a.line, a.column) <= (b.line, b.column) {
            (a, b)
        } else {
            (b, a)
        }
    }

    fn ligne(&self, i: usize) -> String {
        self.contenu
            .line(i)
            .map(|l| l.text.into_owned())
            .unwrap_or_default()
    }

    fn entourer(&mut self, marque: &str) -> Task<Message> {
        let (de, a) = self.selection();
        let choisi = self.contenu.selection().unwrap_or_default();
        let par = texte::entourer(&choisi, marque);
        let longueur = par.len();
        let tache = self.remplacer(de, a, par);
        if choisi.is_empty() {
            self.contenu.move_to(Cursor {
                position: position(de.line, de.column + marque.len()),
                selection: None,
            });
        } else if de.line == a.line {
            // Reste choisi : le même bouton défait.
            self.contenu.move_to(Cursor {
                position: position(de.line, de.column + longueur),
                selection: Some(de),
            });
        }
        tache
    }

    fn prefixer(&mut self, p: Prefixe) -> Task<Message> {
        let (de, a) = self.selection();
        let lignes: Vec<String> = (de.line..=a.line).map(|i| self.ligne(i)).collect();
        let refs: Vec<&str> = lignes.iter().map(String::as_str).collect();
        let fin = position(a.line, refs.last().map_or(0, |l| l.len()));
        let par = texte::prefixer(&refs, p).join("\n");
        self.remplacer(position(de.line, 0), fin, par)
    }

    fn entree(&mut self) -> Task<Message> {
        let (de, a) = self.selection();
        if self.note.markdown && de == a {
            let l = self.ligne(de.line);
            match texte::entree(&l, de.column) {
                Entree::Simple => {}
                Entree::Suite(s) => return self.remplacer(de, a, format!("\n{s}")),
                Entree::Fin => {
                    return self.remplacer(
                        position(de.line, 0),
                        position(de.line, l.len()),
                        String::new(),
                    );
                }
            }
        }
        self.noter(Genre::Autre);
        self.contenu.perform(Action::Edit(Edit::Enter));
        self.touchee()
    }

    fn lien(&mut self) -> Task<Message> {
        let (de, a) = self.selection();
        let choisi = self.contenu.selection().unwrap_or_default();
        let tache = self.remplacer(de, a, format!("[{choisi}](https://)"));
        if de.line == a.line {
            let c = if choisi.is_empty() {
                de.column + 1
            } else {
                de.column + choisi.len() + "[](https://".len()
            };
            self.contenu.move_to(Cursor {
                position: position(de.line, c),
                selection: None,
            });
        }
        tache
    }

    // ---- Fichiers ----

    /// Il y a du texte que le disque n'a pas.
    fn a_perdre(&self) -> bool {
        perdrait(&self.note, &self.contenu, self.lecture.as_ref())
    }

    // ---- Onglets ----

    /// Fichiers ouverts dans cette fenêtre, tous onglets.
    pub fn chemins(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self
            .onglets
            .iter()
            .filter_map(|o| o.note.chemin.clone())
            .collect();
        v.extend(self.note.chemin.clone());
        v
    }

    /// Nom et état de chaque onglet, pour la barre.
    pub fn titres(&self) -> Vec<(String, bool)> {
        let titre = |nom: &str| {
            if nom.is_empty() {
                t("Nouvelle note").to_owned()
            } else {
                nom.to_owned()
            }
        };
        self.onglets
            .iter()
            .enumerate()
            .map(|(i, o)| {
                if i == self.actif {
                    (titre(&self.nom), self.note.modifiee)
                } else {
                    (titre(&o.nom), o.note.modifiee)
                }
            })
            .collect()
    }

    fn onglet_de(&self, p: &Path) -> Option<usize> {
        (0..self.onglets.len()).find(|&i| {
            let c = if i == self.actif {
                self.note.chemin.as_deref()
            } else {
                self.onglets[i].note.chemin.as_deref()
            };
            c.is_some_and(|c| crate::instance::meme(c, p))
        })
    }

    /// Met la note courante de côté, dans son onglet.
    fn ranger(&mut self) -> Onglet {
        Onglet {
            note: std::mem::take(&mut self.note),
            contenu: std::mem::take(&mut self.contenu),
            apercu: std::mem::take(&mut self.apercu),
            compte: std::mem::take(&mut self.compte),
            historique: std::mem::take(&mut self.historique),
            enregistree: self.enregistree,
            nom: std::mem::take(&mut self.nom),
            recherche: self.recherche.take(),
            conflit: self.conflit.take(),
            lecture: self.lecture.take(),
        }
    }

    fn reprendre(&mut self, o: Onglet) {
        self.note = o.note;
        self.contenu = o.contenu;
        self.apercu = o.apercu;
        self.compte = o.compte;
        self.historique = o.historique;
        self.enregistree = o.enregistree;
        self.nom = o.nom;
        self.recherche = o.recherche;
        self.conflit = o.conflit;
        self.lecture = o.lecture;
        // Les attentes (aperçu, enregistrement) de l'onglet quitté tombent.
        self.generation += 1;
        self.erreur = None;
        self.info = None;
        if let Some(p) = &self.note.chemin {
            self.config.derniere = Some(p.clone());
        }
        self.autre_document();
    }

    /// Passe à l'onglet `i` ; la note quittée s'enregistre si elle peut.
    fn montrer(&mut self, i: usize) -> Task<Message> {
        if i == self.actif || i >= self.onglets.len() {
            return Task::none();
        }
        self.enregistrer_seul();
        let o = self.ranger();
        self.onglets[self.actif] = o;
        let n = std::mem::replace(&mut self.onglets[i], Onglet::vide());
        self.actif = i;
        self.reprendre(n);
        Task::batch([self.rafraichir(), self.foyer()])
    }

    /// Un onglet de plus, à droite du courant, sur ce fichier ou sur une
    /// nouvelle note. Un fichier déjà ouvert : son onglet. `reprendre_vide` :
    /// une page blanche intacte sert d'onglet plutôt que d'en garder une.
    fn ouvrir_onglet(&mut self, f: Option<PathBuf>, reprendre_vide: bool) -> Task<Message> {
        if let Some(i) = f.as_deref().and_then(|p| self.onglet_de(p)) {
            return self.montrer(i);
        }
        let vide = self.note.chemin.is_none() && self.contenu.text().trim().is_empty();
        if !(reprendre_vide && vide) {
            self.enregistrer_seul();
            let o = self.ranger();
            self.onglets[self.actif] = o;
            self.actif += 1;
            self.onglets.insert(self.actif, Onglet::vide());
        }
        self.vider();
        if let Some(p) = f {
            self.charger(&p);
        }
        Task::batch([self.rafraichir(), self.foyer()])
    }

    /// Retire l'onglet courant, déjà mis à l'abri ; le dernier laisse une
    /// page blanche.
    fn retirer(&mut self) {
        if self.onglets.len() <= 1 {
            self.vider();
            return;
        }
        self.onglets.remove(self.actif);
        self.actif = self.actif.min(self.onglets.len() - 1);
        let n = std::mem::replace(&mut self.onglets[self.actif], Onglet::vide());
        self.reprendre(n);
    }

    fn enregistrer(&mut self) -> Result<(), Erreur> {
        // Un gros fichier s'écrit en flux (MLG-712).
        if self.lecture.is_some() {
            return self.enregistrer_gros_maintenant().map_err(Erreur::Io);
        }
        let texte = self.texte();
        let chemin = match (self.note.chemin.clone(), &self.note.connu) {
            (None, _) if texte.trim().is_empty() => return Ok(()),
            (None, _) => {
                let nom = depot::nom_depuis_texte(&texte).unwrap_or_else(|| t("Note").into());
                self.note.nom_auto = true;
                let ext = if self.note.markdown { "md" } else { "txt" };
                depot::creer_libre(&self.racine, &nom, ext, &texte)?
            }
            (Some(p), None) => {
                depot::creer(&p, &texte).map_err(|e| match e {
                    Erreur::Existe => Erreur::Change,
                    e => e,
                })?;
                p
            }
            (Some(p), Some(connu)) => {
                if *connu != texte {
                    depot::ecrire(&p, &texte, connu)?;
                }
                p
            }
        };
        self.note.chemin = Some(chemin.clone());
        self.note.connu = Some(texte.clone());
        self.note.modifiee = false;
        self.enregistree = Instant::now();
        self.conflit = None;
        self.erreur = None;
        let chemin = self.suivre_le_titre(chemin, &texte);
        self.note.signature = signer(&chemin);
        self.note.interne = depot::dans(&self.racine, &chemin);
        self.nom = depot::nom(&chemin);
        self.config.derniere = Some(chemin);
        Ok(())
    }

    /// Une note sans nom choisi prend celui de sa première ligne.
    fn suivre_le_titre(&mut self, chemin: PathBuf, texte: &str) -> PathBuf {
        if !self.note.nom_auto {
            return chemin;
        }
        let Some(nom) = depot::nom_depuis_texte(texte) else {
            return chemin;
        };
        let actuel = depot::nom(&chemin);
        let pareil = actuel.strip_prefix(&nom).is_some_and(|r| {
            r.is_empty()
                || r.strip_prefix(' ')
                    .is_some_and(|n| n.parse::<u32>().is_ok())
        });
        if pareil {
            return chemin;
        }
        match depot::renommer_libre(&chemin, &nom) {
            Ok(p) => {
                self.note.chemin = Some(p.clone());
                p
            }
            Err(_) => chemin,
        }
    }

    /// Enregistre et montre ce qui n'a pas marché. Vrai si tout est écrit.
    fn tenter(&mut self) -> bool {
        match self.enregistrer() {
            Ok(()) => true,
            Err(e @ (Erreur::Change | Erreur::Disparu)) => {
                self.conflit = Some(e);
                false
            }
            Err(e) => {
                self.erreur = Some(dire(&e));
                false
            }
        }
    }

    /// Enregistrement automatique : le dossier de notes seulement, et jamais
    /// par-dessus un conflit à trancher.
    fn enregistrer_seul(&mut self) -> bool {
        self.note.interne && self.conflit.is_none() && self.a_perdre() && self.tenter()
    }

    fn charger(&mut self, p: &Path) {
        let (texte, connu) = match depot::lire(p) {
            Ok(t) => (t.clone(), Some(t)),
            // Un nom donné en ligne de commande : créé à l'enregistrement.
            Err(Erreur::Disparu) => (String::new(), None),
            // Trop gros pour l'éditeur : en lecture, par morceaux (MLG-711).
            Err(Erreur::TropGros) => {
                self.vider();
                if !self.ouvrir_lecture(p) {
                    return;
                }
                self.note = Ouverte {
                    interne: false,
                    markdown: false,
                    signature: signer(p),
                    chemin: Some(p.to_path_buf()),
                    ..Default::default()
                };
                self.nom = depot::nom(p);
                self.config.derniere = Some(p.to_path_buf());
                self.autre_document();
                return;
            }
            Err(e) => {
                self.erreur = Some(format!("{} — {}", p.display(), dire(&e)));
                return;
            }
        };
        self.vider();
        self.note = Ouverte {
            interne: depot::dans(&self.racine, p),
            markdown: depot::est_markdown(p),
            crlf: texte::en_crlf(&texte),
            signature: signer(p),
            chemin: Some(p.to_path_buf()),
            connu,
            nom_auto: false,
            modifiee: false,
        };
        self.nom = depot::nom(p);
        self.config.derniere = Some(p.to_path_buf());
        self.poser(&texte);
        self.autre_document();
    }

    /// Page blanche ; ne touche à aucun fichier.
    fn vider(&mut self) {
        self.note = Ouverte {
            interne: true,
            markdown: true,
            ..Default::default()
        };
        self.generation += 1;
        self.historique = Historique::default();
        self.nom.clear();
        self.recherche = None;
        self.conflit = None;
        self.lecture = None;
        self.erreur = None;
        self.info = None;
        self.poser("");
        self.autre_document();
    }

    /// Quitte la note courante sans rien perdre : elle s'enregistre, ou la
    /// question est posée.
    fn partir(&mut self, s: Suite) -> Task<Message> {
        if self.a_perdre() && !self.enregistrer_seul() {
            self.dialogue = Some(s);
            return Task::none();
        }
        self.aller(s)
    }

    fn aller(&mut self, s: Suite) -> Task<Message> {
        self.dialogue = None;
        match s {
            Suite::Ouvrir(p) => self.charger(&p),
            Suite::Nouvelle => self.vider(),
            Suite::Fermer => self.retirer(),
            Suite::Quitter => {
                // Un autre onglet a du texte à mettre à l'abri : on y passe,
                // celui-ci (déjà à l'abri) fermé, et la question revient.
                let autre = (0..self.onglets.len()).find(|&j| {
                    j != self.actif
                        && perdrait(
                            &self.onglets[j].note,
                            &self.onglets[j].contenu,
                            self.onglets[j].lecture.as_ref(),
                        )
                });
                let Some(j) = autre else {
                    self.garder_reglages();
                    return iced::exit();
                };
                self.onglets.remove(self.actif);
                self.actif = if j > self.actif { j - 1 } else { j };
                let n = std::mem::replace(&mut self.onglets[self.actif], Onglet::vide());
                self.reprendre(n);
                return Task::batch([self.partir(Suite::Quitter), self.foyer()]);
            }
        }
        Task::batch([self.rafraichir(), self.foyer()])
    }

    fn trancher(&mut self, c: Conflit) -> Task<Message> {
        let Some(p) = self.note.chemin.clone() else {
            return Task::none();
        };
        let disparu = self.conflit == Some(Erreur::Disparu);
        match c {
            Conflit::Garder if disparu => {
                self.note.connu = None;
                self.tenter();
            }
            Conflit::Garder => match depot::lire(&p) {
                // Ce que la personne accepte de remplacer ; un changement de
                // plus, d'ici l'écriture, serait encore vu.
                Ok(t) => {
                    self.note.connu = Some(t);
                    self.tenter();
                }
                Err(e) => self.erreur = Some(dire(&e)),
            },
            Conflit::Prendre if disparu => self.vider(),
            Conflit::Prendre => match depot::lire(&p) {
                Ok(t) => {
                    // Sa version reste à un Ctrl+Z.
                    self.noter(Genre::Autre);
                    self.adopter(t);
                }
                Err(e) => self.erreur = Some(dire(&e)),
            },
            Conflit::Copie => {
                let nom = tf("{} (copie)", &[&depot::nom(&p)]);
                let ext = p.extension().map(|e| e.to_string_lossy().into_owned());
                let dossier = p.parent().unwrap_or(&self.racine).to_path_buf();
                match depot::creer_libre(&dossier, &nom, &ext.unwrap_or_default(), &self.texte()) {
                    Ok(copie) => self.charger(&copie),
                    Err(e) => self.erreur = Some(dire(&e)),
                }
            }
        }
        self.rafraichir()
    }

    /// Prend le contenu du disque, curseur gardé à sa ligne.
    fn adopter(&mut self, t: String) {
        let c = self.contenu.cursor().position;
        self.note.crlf = texte::en_crlf(&t);
        self.poser(&t);
        let ligne = c.line.min(self.contenu.line_count().saturating_sub(1));
        let texte = self.ligne(ligne);
        let colonne = (0..=c.column.min(texte.len()))
            .rev()
            .find(|i| texte.is_char_boundary(*i))
            .unwrap_or(0);
        self.contenu.move_to(Cursor {
            position: position(ligne, colonne),
            selection: None,
        });
        self.note.signature = self.note.chemin.as_deref().and_then(signer);
        self.note.connu = Some(t);
        self.note.modifiee = false;
        self.conflit = None;
    }

    /// Le fichier ouvert a-t-il changé ailleurs ? Sans modification ici, la
    /// nouvelle version est prise ; sinon, la question est posée.
    fn surveiller(&mut self) {
        let (Some(p), Some(connu)) = (self.note.chemin.clone(), self.note.connu.clone()) else {
            return;
        };
        if self.conflit.is_some() {
            return;
        }
        let s = signer(&p);
        if s.is_some() && s == self.note.signature {
            return;
        }
        let perdre = self.a_perdre();
        match depot::lire(&p) {
            Ok(t) if t == connu => self.note.signature = s,
            Ok(t) if !perdre => {
                self.noter(Genre::Autre);
                self.adopter(t);
            }
            Ok(_) | Err(Erreur::PasDuTexte | Erreur::TropGros) => {
                self.conflit = Some(Erreur::Change);
            }
            Err(Erreur::Disparu) => self.conflit = Some(Erreur::Disparu),
            Err(_) => {}
        }
    }

    fn renommer(&mut self) -> Task<Message> {
        if self.lecture.is_some() {
            return Task::none();
        }
        let nom = self.nom.clone();
        let r = match self.note.chemin.clone() {
            // Pas encore de fichier : le nom le crée.
            None => {
                let ext = if self.note.markdown { "md" } else { "txt" };
                let r = depot::creer_libre(&self.racine, &nom, ext, &self.texte());
                if r.is_ok() {
                    self.note.connu = Some(self.texte());
                    self.note.modifiee = false;
                }
                r
            }
            Some(p) if self.note.connu.is_none() => {
                depot::nom_valide(&nom).map(|n| match p.extension() {
                    Some(e) => p.with_file_name(format!("{n}.{}", e.to_string_lossy())),
                    None => p.with_file_name(n),
                })
            }
            Some(p) => depot::renommer(&p, &nom),
        };
        self.place(r)
    }

    /// Suites d'un changement de nom.
    fn place(&mut self, r: Result<PathBuf, Erreur>) -> Task<Message> {
        match r {
            Ok(p) => {
                self.note.nom_auto = false;
                self.note.markdown = depot::est_markdown(&p);
                self.note.signature = signer(&p);
                self.note.interne = depot::dans(&self.racine, &p);
                self.nom = depot::nom(&p);
                self.config.derniere = Some(p.clone());
                self.note.chemin = Some(p);
                self.erreur = None;
                self.relire();
                Task::batch([self.rafraichir(), self.foyer()])
            }
            Err(e) => {
                self.erreur = Some(dire(&e));
                if let Some(p) = &self.note.chemin {
                    self.nom = depot::nom(p);
                }
                Task::none()
            }
        }
    }

    fn format(&mut self) -> Task<Message> {
        if !self.note_convertible() {
            return Task::none();
        }
        let ext = if self.note.markdown { "txt" } else { "md" };
        match self.note.chemin.clone() {
            Some(p) if self.note.connu.is_some() => {
                let auto = self.note.nom_auto;
                let r = depot::renommer(&p, &format!("{}.{ext}", depot::nom(&p)));
                let tache = self.place(r);
                self.note.nom_auto = auto;
                tache
            }
            _ => {
                self.note.markdown = !self.note.markdown;
                if let Some(p) = &mut self.note.chemin {
                    p.set_extension(ext);
                }
                self.relire();
                Task::none()
            }
        }
    }

    fn corbeille(&mut self) -> Task<Message> {
        let Some(p) = self
            .note
            .chemin
            .clone()
            .filter(|_| self.note.connu.is_some())
        else {
            self.vider();
            return Task::none();
        };
        // Ce qui vient d'être tapé part avec la note.
        if self.a_perdre() && self.conflit.is_none() && !self.tenter() {
            return Task::none();
        }
        let p = self.note.chemin.clone().unwrap_or(p);
        match depot::corbeille(&p) {
            Ok(()) => {
                let nom = depot::nom(&p);
                self.vider();
                self.info = Some(tf("Mise à la corbeille : {}", &[&nom]));
            }
            Err(e) => self.erreur = Some(dire(&e)),
        }
        self.rafraichir()
    }

    // ---- Listes et recherche ----

    /// Relit le dossier (et refait la recherche) hors du fil de l'interface.
    fn rafraichir(&mut self) -> Task<Message> {
        self.demande_liste += 1;
        let (n, racine, requete) = (
            self.demande_liste,
            self.racine.clone(),
            self.requete.clone(),
        );
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let notes = depot::lister(&racine);
                    let t =
                        (!requete.trim().is_empty()).then(|| recherche::chercher(&notes, &requete));
                    (notes, t)
                })
                .await
                .unwrap_or_default()
            },
            move |(notes, t)| Message::Liste(n, notes, t),
        )
    }

    /// Refait la liste des occurrences ; `viser` va à la première après le
    /// curseur.
    fn chercher_note(&mut self, viser: bool) {
        let Some(r) = &mut self.recherche else { return };
        r.trouvees = (0..self.contenu.line_count())
            .filter_map(|i| Some((i, self.contenu.line(i)?)))
            .flat_map(|(i, l)| {
                recherche::occurrences(&l.text, &r.motif)
                    .into_iter()
                    .map(move |o| (i, o))
            })
            .collect();
        r.i = r.i.min(r.trouvees.len().saturating_sub(1));
        if viser {
            let (de, _) = self.selection();
            if let Some(r) = &mut self.recherche {
                r.i = r
                    .trouvees
                    .iter()
                    .position(|(l, o)| (*l, o.start) >= (de.line, de.column))
                    .unwrap_or(0);
            }
            self.viser();
        }
    }

    fn viser(&mut self) {
        let cible = self
            .recherche
            .as_ref()
            .and_then(|r| r.trouvees.get(r.i).cloned());
        if let Some((l, o)) = cible {
            self.contenu.move_to(Cursor {
                position: position(l, o.end),
                selection: Some(position(l, o.start)),
            });
        }
    }

    // ---- Plugins ----

    /// Le document tel que les plugins le voient ; l'hôte retire ce que
    /// leurs permissions ne couvrent pas.
    pub fn document_plugin(&self) -> Document {
        let p = self.contenu.cursor().position;
        Document {
            chemin: self.note.chemin.as_ref().map(|c| c.display().to_string()),
            nom: if self.nom.is_empty() {
                t("Sans titre").to_owned()
            } else {
                self.nom.clone()
            },
            langage: match self.langage() {
                Langage::Texte => "text",
                Langage::Markdown => "markdown",
                Langage::Json => "json",
                Langage::Yaml => "yaml",
                Langage::Xml => "xml",
                Langage::Ini => "ini",
                Langage::Toml => "toml",
            }
            .to_owned(),
            texte: self.contenu.text().into(),
            selection: self.contenu.selection(),
            ligne: p.line + 1,
        }
    }

    fn autre_document(&mut self) {
        self.oublier_apercu();
        self.bloc = None;
        self.menu_editeur = None;
        // Les propositions portaient sur l'ancien document.
        while !self.plugins.propositions.is_empty() {
            self.plugins.trancher(0, false);
        }
        let d = self.document_plugin();
        self.plugins.a_tous(&PluginEvent::Document(d));
    }

    fn action_plugin(&mut self, plugin: String, action: String) {
        if self
            .plugins
            .avec_panneau()
            .iter()
            .any(|(id, _)| *id == plugin)
        {
            self.config.panneau = Some(plugin.clone());
        }
        let d = self.document_plugin();
        self.plugins
            .envoyer(&plugin, PluginEvent::Action(action, d));
    }

    /// Applique une proposition, en un pas d'annulation. Le texte qu'elle
    /// remplace doit être toujours là : sinon elle reste, avec un mot.
    fn appliquer(&mut self, i: usize) -> Task<Message> {
        let Some(pr) = self.plugins.propositions.get(i) else {
            return Task::none();
        };
        let texte = self.contenu.text();
        let (de, a) = match pr.p.portee {
            Portee::Curseur => {
                let (d, _) = self.selection();
                (d, d)
            }
            Portee::Document if texte == pr.p.avant => {
                (position(0, 0), vers_position(&texte, texte.len()))
            }
            Portee::Document => {
                self.erreur = Some(t("le document a changé depuis la proposition").to_owned());
                return Task::none();
            }
            Portee::Selection => {
                // Le texte visé, cherché dans le document : celui qui
                // contient le curseur, sinon le plus proche. La sélection
                // ne suffit pas : une ligne ou un mot choisis d'un double
                // ou triple clic ne sont pas rendus comme une étendue par
                // `Content::cursor`, et la personne a pu bouger depuis.
                let ici = vers_decalage(&texte, self.contenu.cursor().position);
                let n = pr.p.avant.len();
                let Some(o) = texte
                    .match_indices(pr.p.avant.as_str())
                    .map(|(o, _)| o)
                    .min_by_key(|o| {
                        if (*o..=o + n).contains(&ici) {
                            0
                        } else {
                            o.abs_diff(ici).min((o + n).abs_diff(ici))
                        }
                    })
                else {
                    self.erreur =
                        Some(t("le texte visé a changé depuis la proposition").to_owned());
                    return Task::none();
                };
                (
                    vers_position(&texte, o),
                    vers_position(&texte, o + pr.p.avant.len()),
                )
            }
        };
        let Some(pr) = self.plugins.trancher(i, true) else {
            return Task::none();
        };
        self.erreur = None;
        let apres = garder_fin(&pr.p.avant, pr.p.apres);
        Task::batch([self.remplacer(de, a, apres), self.foyer()])
    }

    fn garder_reglages(&self) {
        if let Some(f) = &self.fichier_config
            && let Err(e) = config::ecrire(f, &self.config)
        {
            eprintln!("kinesis-note : {} : {e}", f.display());
        }
    }

    // ---- Messages ----

    pub fn update(&mut self, m: Message) -> Task<Message> {
        let mut taches = vec![match m {
            // Une ouverture attend la fin de la question posée.
            Message::Demande(d) if self.dialogue.is_some() => {
                self.attente.push(d);
                Task::none()
            }
            m => self.traiter(m),
        }];
        while self.dialogue.is_none() && !self.attente.is_empty() {
            let d = self.attente.remove(0);
            taches.push(self.ouvrir_onglet(d.fichier, true));
        }
        taches.push(self.suivre_fichiers());
        // Les autres fenêtres demandent quels fichiers celle-ci tient.
        crate::instance::tenir(self.chemins());
        Task::batch(taches)
    }

    fn traiter(&mut self, m: Message) -> Task<Message> {
        // Une question est posée : seule la réponse compte.
        if self.dialogue.is_some()
            && !matches!(
                m,
                Message::Repondre(_)
                    | Message::Palette(_)
                    | Message::Plugin(_)
                    | Message::Liste(..)
                    | Message::Apercu(_)
                    | Message::Fichiers(
                        Geste::Lu(..)
                            | Geste::Icones(_)
                            | Geste::Fenetre(_)
                            | Geste::Poignees(..)
                            | Geste::Trouves(..)
                            | Geste::Fin(..)
                    )
                    | Message::Echap
            )
        {
            return Task::none();
        }
        match m {
            Message::Edition(a) => {
                self.menu_editeur = None;
                if let Action::Edit(e) = &a
                    && let Some(tache) = self.edition_bloc(e)
                {
                    return tache;
                }
                if !matches!(a, Action::Scroll { .. } | Action::Edit(_)) {
                    self.bloc = None;
                }
                let genre = match &a {
                    Action::Edit(Edit::Insert(_)) => Genre::Frappe,
                    Action::Edit(Edit::Backspace | Edit::Delete) => Genre::Effacement,
                    Action::Edit(_) => Genre::Autre,
                    _ => {
                        self.contenu.perform(a);
                        return Task::none();
                    }
                };
                self.noter(genre);
                self.contenu.perform(a);
                return self.touchee();
            }
            Message::Commande(c) => return self.commande(c),
            Message::GesteApercu(g) => return self.geste_apercu(g),
            Message::Titre(i) => return self.aller_titre(i),
            Message::TitreEnHaut(l) => self.titre_en_haut(l),
            Message::Entree => {
                self.bloc = None;
                return self.entree();
            }
            Message::Annuler => {
                let c = &self.contenu;
                if let Some(c) = self.historique.annuler(|| Self::copie(c)) {
                    return self.revenir(c);
                }
            }
            Message::Retablir => {
                let c = &self.contenu;
                if let Some(c) = self.historique.retablir(|| Self::copie(c)) {
                    return self.revenir(c);
                }
            }
            Message::Entourer(m) if self.note.markdown => {
                return Task::batch([self.entourer(m), self.foyer()]);
            }
            Message::Prefixer(p) if self.note.markdown => {
                return Task::batch([self.prefixer(p), self.foyer()]);
            }
            Message::InsererLien if self.note.markdown => {
                return Task::batch([self.lien(), self.foyer()]);
            }
            Message::Entourer(_) | Message::Prefixer(_) | Message::InsererLien => {}
            Message::Apercu(g) if g == self.generation => self.relire(),
            Message::Repos(g) if g == self.generation => {
                if self.enregistrer_seul() {
                    return self.rafraichir();
                }
            }
            Message::Apercu(_) | Message::Repos(_) => {}
            Message::Enregistrer if self.lecture.is_some() => return self.enregistrer_gros(),
            Message::Enregistrer => {
                if self.tenter() {
                    return self.rafraichir();
                }
            }
            Message::Aller(Suite::Ouvrir(p)) if self.note.chemin.as_ref() == Some(&p) => {}
            // Déjà ouvert dans un autre onglet : on y va.
            Message::Aller(Suite::Ouvrir(p)) if self.onglet_de(&p).is_some() => {
                return self
                    .onglet_de(&p)
                    .map_or_else(Task::none, |i| self.montrer(i));
            }
            Message::Aller(s) => return self.partir(s),
            Message::Repondre(r) => {
                let Some(s) = self.dialogue.take() else {
                    return Task::none();
                };
                match r {
                    Reponse::Revenir => {}
                    Reponse::Abandonner => return self.aller(s),
                    Reponse::Enregistrer => {
                        if self.tenter() {
                            return self.aller(s);
                        }
                    }
                }
            }
            Message::Conflit(c) => return self.trancher(c),
            Message::Nom(n) => self.nom = n,
            Message::NomValide => return self.renommer(),
            Message::Format => return self.format(),
            Message::Corbeille => return self.corbeille(),
            Message::Requete(r) => {
                self.requete = r;
                return self.rafraichir();
            }
            Message::Liste(n, notes, t) if n == self.demande_liste => {
                self.notes = notes;
                self.trouvees = t;
            }
            Message::Liste(..) => {}
            Message::Tic => {
                if self.lecture.is_some() {
                    let _ = self.geste_lecture(GesteLecture::Avance);
                }
                self.surveiller();
                return Task::batch([self.rafraichir(), self.relire_fichiers()]);
            }
            Message::Fichiers(g) => return self.geste_fichiers(g),
            Message::Lecture(g) => return self.geste_lecture(g),
            Message::ChercherNote if self.lecture.is_some() => {
                return self.geste_lecture(GesteLecture::Chercher);
            }
            Message::ChercherNote => {
                if self.config.affichage == Affichage::Lecture {
                    self.passer_en(Affichage::Edition);
                }
                let r = self.recherche.get_or_insert_default();
                // La sélection courte devient le motif.
                if let Some(s) = self.contenu.selection()
                    && !s.is_empty()
                    && !s.contains('\n')
                    && s.len() < 100
                {
                    r.motif = s;
                }
                self.chercher_note(true);
                return Task::batch([
                    operation::focus(CHAMP_NOTE),
                    operation::select_all(CHAMP_NOTE),
                ]);
            }
            Message::Motif(m) => {
                if let Some(r) = &mut self.recherche {
                    r.motif = m;
                }
                self.chercher_note(true);
            }
            Message::Occurrence(suivante) => {
                if let Some(r) = &mut self.recherche
                    && !r.trouvees.is_empty()
                {
                    let n = r.trouvees.len();
                    r.i = (r.i + if suivante { 1 } else { n - 1 }) % n;
                    self.viser();
                }
            }
            Message::Echap => {
                if self.menu_editeur.take().is_some()
                    || self.menu_apercu.take().is_some()
                    || self.bloc.take().is_some()
                    || self.effacer_choix()
                {
                    return Task::none();
                }
                if self.echap_fichiers() {
                    return Task::none();
                }
                if self.lecture.as_ref().is_some_and(|l| l.edition.is_some()) {
                    return self.geste_lecture(GesteLecture::Terminer);
                }
                if let Some(l) = &mut self.lecture
                    && (l.cherche || l.selection.is_some())
                {
                    if l.cherche {
                        l.cherche = false;
                    } else {
                        l.selection = None;
                    }
                    return Task::none();
                }
                if self.dialogue.take().is_some() {
                    return Task::none();
                }
                if self.recherche.take().is_some() {
                    return self.foyer();
                }
                if !self.requete.is_empty() {
                    self.requete.clear();
                    return Task::batch([self.rafraichir(), self.foyer()]);
                }
            }
            Message::ChercherNotes => {
                self.config.volet = true;
                self.config.vue = config::Vue::Notes;
                return operation::focus(CHAMP_NOTES);
            }
            Message::Affichage(a) => {
                self.passer_en(a);
                self.garder_reglages();
                return self.foyer();
            }
            Message::Volet => {
                self.config.volet = !self.config.volet;
                self.garder_reglages();
            }
            Message::ChasseFixe => {
                self.config.chasse_fixe = !self.config.chasse_fixe;
                self.garder_reglages();
            }
            Message::Numeros => {
                self.config.numeros = !self.config.numeros;
                self.garder_reglages();
            }
            Message::RetourLigne => {
                self.config.retour = !self.config.retour;
                self.garder_reglages();
            }
            Message::Taille(d) => {
                let v = if d == 0.0 {
                    Config::default().taille
                } else {
                    self.config.taille + d
                };
                self.config.taille = v.clamp(*TAILLES.start(), *TAILLES.end());
                self.garder_reglages();
            }
            Message::Lien(u) => {
                if texte::lien_sur(&u) {
                    ouvrir_dehors(u.trim());
                } else {
                    self.erreur = Some(tf("Lien non ouvert : {}", &[&u]));
                }
            }
            Message::OuvrirDossier => {
                if std::fs::create_dir_all(&self.racine).is_ok() {
                    ouvrir_dehors(&self.racine);
                }
            }
            Message::NouvelleFenetre => crate::instance::nouvelle_fenetre(),
            Message::Demande(d) => return self.ouvrir_onglet(d.fichier, true),
            Message::NouvelOnglet => return self.ouvrir_onglet(None, false),
            Message::Onglet(i) => return self.montrer(i),
            Message::OngletVoisin(pas) => {
                let n = self.onglets.len() as i64;
                let i = (self.actif as i64 + pas).rem_euclid(n) as usize;
                return self.montrer(i);
            }
            Message::FermerOnglet(i) => {
                let t = self.montrer(i);
                return Task::batch([t, self.partir(Suite::Fermer)]);
            }
            Message::Palette(p) => self.design = Design::new(Some(&p)),
            Message::Plugin(c) => match self.plugins.recevoir(*c) {
                Effet::Rien => {}
                Effet::Notifier(m) => self.info = Some(m),
                Effet::PressePapiers(m) => return iced::clipboard::write(m),
                Effet::Montrer(id) => self.config.panneau = Some(id),
            },
            Message::Panneau(id) => {
                self.config.panneau = id.clone();
                self.garder_reglages();
                if let Some(id) = id
                    && id != GESTION
                {
                    let d = self.document_plugin();
                    self.plugins.envoyer(&id, PluginEvent::Panneau(d));
                }
            }
            Message::PluginGeste(p, id, valeur) => {
                if valeur.is_some()
                    && let Some(x) = self.plugins.panneaux.get_mut(&p)
                {
                    x.champs.remove(&id);
                }
                let doc = self.document_plugin();
                self.plugins
                    .envoyer(&p, PluginEvent::Geste { id, valeur, doc });
            }
            Message::PluginChamp(p, id, v) => {
                self.plugins
                    .panneaux
                    .entry(p)
                    .or_default()
                    .champs
                    .insert(id, v);
            }
            Message::PluginAction(p, a) => self.action_plugin(p, a),
            Message::Raccourci(k) => {
                if let Some((p, a)) = self.plugins.raccourci(&k) {
                    self.action_plugin(p, a);
                }
            }
            Message::Proposition(i, true) => return self.appliquer(i),
            Message::Proposition(i, false) => {
                self.plugins.trancher(i, false);
            }
            Message::PluginActiver(id, on) => {
                self.plugins.activer(&id, on);
                if !on && self.config.panneau.as_deref() == Some(&id) {
                    self.config.panneau = Some(GESTION.to_owned());
                }
            }
            Message::PluginsRelire => self.plugins.relire(),
            Message::PluginsDossier => match Plugins::dossier() {
                Ok(d) => ouvrir_dehors(d),
                Err(e) => self.erreur = Some(tf("Erreur : {}", &[&e.to_string()])),
            },
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(palette),
            Subscription::run(crate::plugins::appels),
            iced::time::every(Duration::from_secs(3)).map(|_| Message::Tic),
            if self.indexe() {
                iced::time::every(Duration::from_millis(250))
                    .map(|_| Message::Lecture(GesteLecture::Avance))
            } else {
                Subscription::none()
            },
            Subscription::run(crate::instance::demandes),
            iced::window::open_events().map(|id| Message::Fichiers(Geste::Fenetre(id))),
            Subscription::run(hyprdesk_dnd::events).map(|e| Message::Fichiers(Geste::Dnd(e))),
            iced::window::close_requests().map(|_| Message::Aller(Suite::Quitter)),
            iced::event::listen_with(|e, _, _| {
                use iced::keyboard::{Event, Key, key::Named};
                let lecture = |g| Some(Message::Lecture(g));
                let (key, physical_key, modifiers) = match e {
                    iced::Event::Keyboard(Event::KeyPressed {
                        key,
                        physical_key,
                        modifiers,
                        ..
                    }) => (key, physical_key, modifiers),
                    // Maj tenue : un clic étend la sélection du lecteur.
                    iced::Event::Keyboard(Event::ModifiersChanged(m)) => {
                        return lecture(GesteLecture::Maj(m.shift()));
                    }
                    _ => return None,
                };
                // Gros fichier en lecture (sans effet sinon).
                match (&key, modifiers.control(), modifiers.alt()) {
                    (Key::Named(Named::PageDown), false, false) => {
                        return lecture(GesteLecture::Page(true));
                    }
                    (Key::Named(Named::PageUp), false, false) => {
                        return lecture(GesteLecture::Page(false));
                    }
                    (Key::Named(Named::Home), true, false) => {
                        return lecture(GesteLecture::Bout(false));
                    }
                    (Key::Named(Named::End), true, false) => {
                        return lecture(GesteLecture::Bout(true));
                    }
                    _ => {}
                }
                if key == Key::Named(Named::Escape) {
                    return Some(Message::Echap);
                }
                // Navigation de l'explorateur (MLG-723), quand il est montré.
                let nav = |g| Some(Message::Fichiers(Geste::Clavier(Box::new(g))));
                if modifiers.alt() && !modifiers.control() && !modifiers.shift() {
                    match key {
                        Key::Named(Named::ArrowLeft) => return nav(Geste::Precedent),
                        Key::Named(Named::ArrowRight) => return nav(Geste::Suivant),
                        Key::Named(Named::ArrowUp) => return nav(Geste::Monter),
                        Key::Named(Named::Home) => return nav(Geste::Accueil),
                        _ => {}
                    }
                }
                if key == Key::Named(Named::F5) && modifiers.is_empty() {
                    return nav(Geste::Actualiser);
                }
                if !modifiers.control() || modifiers.alt() {
                    return None;
                }
                match key {
                    Key::Named(Named::Tab) => {
                        return Some(Message::OngletVoisin(if modifiers.shift() {
                            -1
                        } else {
                            1
                        }));
                    }
                    Key::Named(Named::PageDown) => return Some(Message::OngletVoisin(1)),
                    Key::Named(Named::PageUp) => return Some(Message::OngletVoisin(-1)),
                    _ => {}
                }
                if let Key::Character(c) = &key {
                    match c.as_str() {
                        "+" | "=" => return Some(Message::Taille(1.0)),
                        "-" => return Some(Message::Taille(-1.0)),
                        "0" => return Some(Message::Taille(0.0)),
                        _ => {}
                    }
                }
                match (key.to_latin(physical_key)?, modifiers.shift()) {
                    ('s', false) => Some(Message::Enregistrer),
                    ('n', false) => Some(Message::Aller(Suite::Nouvelle)),
                    ('c', true) => Some(Message::Commande(Commande::CopierPartie(Copie::Document))),
                    ('n', true) => Some(Message::NouvelleFenetre),
                    ('e', true) => {
                        Some(Message::Fichiers(Geste::Vue(crate::config::Vue::Fichiers)))
                    }
                    ('h', true) => {
                        Some(Message::Fichiers(Geste::Vue(crate::config::Vue::Recherche)))
                    }
                    ('t', false) => Some(Message::NouvelOnglet),
                    ('w', false) => Some(Message::FermerOnglet(usize::MAX)),
                    ('f', false) => Some(Message::ChercherNote),
                    ('c', false) => lecture(GesteLecture::Copier),
                    // Gros fichier : annuler et refaire ses modifications
                    // (l'éditeur garde les siennes).
                    ('z', false) => lecture(GesteLecture::Annuler),
                    ('z', true) | ('y', false) => lecture(GesteLecture::Refaire),
                    ('g', false) => lecture(GesteLecture::VersLigne),
                    ('f', true) => Some(Message::ChercherNotes),
                    ('q', false) => Some(Message::Aller(Suite::Quitter)),
                    (c, shift) => Some(Message::Raccourci(format!(
                        "ctrl{}+{}",
                        if shift { "+shift" } else { "" },
                        c.to_ascii_lowercase()
                    ))),
                }
            }),
        ])
    }
}

/// Ouvre dans l'application du système, sans l'attendre.
fn ouvrir_dehors(quoi: impl AsRef<std::ffi::OsStr>) {
    let enfant = std::process::Command::new("xdg-open")
        .arg(quoi)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match enfant {
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
        }
        Err(e) => eprintln!("kinesis-note : xdg-open : {e}"),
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
    use iced::widget::markdown;

    struct Banc {
        app: App,
        d: tempfile::TempDir,
    }

    impl Banc {
        fn new() -> Self {
            let d = tempfile::tempdir().unwrap();
            let app = App::new(Config::default(), d.path().join("Notes"), Design::new(None));
            Self { app, d }
        }

        fn fichier(&self, n: &str, t: &str) -> PathBuf {
            let p = self.d.path().join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, t).unwrap();
            p
        }

        fn msg(&mut self, m: Message) {
            let _ = self.app.update(m);
        }

        fn ouvrir(&mut self, p: &Path) {
            self.msg(Message::Aller(Suite::Ouvrir(p.into())));
        }

        fn taper(&mut self, s: &str) {
            for c in s.chars() {
                self.msg(if c == '\n' {
                    Message::Entree
                } else {
                    Message::Edition(Action::Edit(Edit::Insert(c)))
                });
            }
        }

        fn repos(&mut self) {
            self.msg(Message::Repos(self.app.generation));
        }

        fn choisir(&mut self, de: (usize, usize), a: (usize, usize)) {
            self.app.contenu.move_to(Cursor {
                position: position(a.0, a.1),
                selection: Some(position(de.0, de.1)),
            });
        }

        fn noms(&self) -> Vec<String> {
            let mut v: Vec<String> = depot::lister(&self.app.racine)
                .iter()
                .map(|n| n.chemin.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
    }

    fn lu(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// Ouvrir puis réenregistrer ne change pas un octet.
    #[test]
    fn le_texte_revient_tel_quel() {
        let mut b = Banc::new();
        for s in [
            "",
            "a",
            "a\n",
            "a\n\n",
            "\n",
            "a\r\nb\r\n",
            "a\r\nb\n",
            "a\tb  \n é🦀\n",
            "\u{feff}bom\n",
            "a\rb\n",
            "a\u{2028}b\u{85}c\n",
            "a\n\rb",
        ] {
            let p = b.fichier("Notes/x.md", s);
            b.app.vider();
            b.ouvrir(&p);
            assert_eq!(b.app.texte(), s, "{s:?}");
        }
    }

    #[test]
    fn une_note_nait_de_sa_premiere_ligne() {
        let mut b = Banc::new();
        b.repos();
        assert!(!b.app.racine.exists());
        b.taper("Cour");
        b.repos();
        assert_eq!(b.noms(), ["Cour.md"]);
        b.taper("ses du mardi\nlait");
        b.repos();
        assert_eq!(b.noms(), ["Courses du mardi.md"]);
        // Un nom choisi ne bouge plus.
        b.msg(Message::Nom("Liste".into()));
        b.msg(Message::NomValide);
        b.taper(" et pain");
        b.repos();
        assert_eq!(b.noms(), ["Liste.md"]);
        b.msg(Message::Format);
        assert_eq!(b.noms(), ["Liste.txt"]);
        assert!(!b.app.note.markdown);
        // Une autre note, même titre : rien n'est écrasé.
        b.msg(Message::Aller(Suite::Nouvelle));
        b.taper("Liste");
        b.msg(Message::Aller(Suite::Nouvelle));
        b.taper("Liste");
        b.repos();
        b.repos();
        assert_eq!(b.noms(), ["Liste 2.md", "Liste.md", "Liste.txt"]);
    }

    #[test]
    fn copies_d_un_bloc_d_une_section_du_document() {
        let mut b = Banc::new();
        let md = "# Un\ntexte\n\n```sh\nls\n```\n\n## Deux\n- [ ] x\n\n# Trois\n";
        let f = b.fichier("Notes/x.md", md);
        b.ouvrir(&f);
        let copie = |b: &Banc, c| b.app.partie(c).map(|(s, _)| s);
        b.choisir((4, 1), (4, 1));
        assert_eq!(copie(&b, Copie::Bloc(None)).as_deref(), Some("ls"));
        assert_eq!(
            copie(&b, Copie::Section(None)).as_deref(),
            Some("# Un\ntexte\n\n```sh\nls\n```\n\n## Deux\n- [ ] x")
        );
        assert_eq!(copie(&b, Copie::Document).as_deref(), Some(md));
        assert_eq!(copie(&b, Copie::Bloc(Some(4))).as_deref(), Some("- [ ] x"));
        assert_eq!(copie(&b, Copie::Bloc(Some(99))), None);
        // Texte brut : le paragraphe, et pas de section à part.
        let f = b.fichier("Notes/y.txt", "a\nb\n\n# c\n");
        b.ouvrir(&f);
        assert_eq!(copie(&b, Copie::Bloc(None)).as_deref(), Some("a\nb"));
        assert!(b.app.a_des_blocs());
        let f = b.fichier("Notes/z.json", "{}");
        b.ouvrir(&f);
        assert!(!b.app.a_des_blocs());
        assert_eq!(copie(&b, Copie::Document).as_deref(), Some("{}"));
        // Une note vide : rien au presse-papiers, un mot.
        b.app.vider();
        b.msg(Message::Commande(Commande::CopierPartie(Copie::Document)));
        assert_eq!(b.app.info.as_deref(), Some("Rien à copier ici"));
    }

    #[test]
    fn le_plan_suit_le_curseur_et_la_lecture() {
        use hyprdesk_selection::Geste as G;
        let mut b = Banc::new();
        let f = b.fichier("Notes/x.md", "intro\n\n# Un\na\n\n## Deux\nb\n");
        b.ouvrir(&f);
        assert_eq!(b.app.titre_courant(), None);
        b.msg(Message::Titre(1));
        assert_eq!(b.app.contenu.cursor().position, position(5, 0));
        assert_eq!(b.app.titre_courant(), Some(1));
        // En lecture : ce qu'on voit en haut, ou le titre visé tant qu'il
        // est à l'écran.
        b.msg(Message::Affichage(Affichage::Lecture));
        b.msg(Message::GesteApercu(G::Vus(0, 1)));
        assert_eq!(b.app.titre_courant(), None);
        b.msg(Message::GesteApercu(G::Vus(1, 4)));
        assert_eq!(b.app.titre_courant(), Some(1));
        b.msg(Message::GesteApercu(G::Vus(1, 2)));
        assert_eq!(b.app.titre_courant(), Some(0));
        // Un plan périmé ne fait rien tomber.
        b.msg(Message::Titre(9));
        // Un autre document oublie tout.
        b.msg(Message::GesteApercu(G::Choix(Some("a".into()))));
        let g = b.fichier("Notes/y.md", "y");
        b.ouvrir(&g);
        assert_eq!((b.app.titre_courant(), &b.app.choix_apercu), (None, &None));
    }

    #[test]
    fn la_lecture_ouvre_le_plan_et_rend_le_volet() {
        use crate::config::Vue;
        let mut b = Banc::new();
        let f = b.fichier("Notes/x.md", "# Un\n");
        b.ouvrir(&f);
        let volet = |b: &Banc| (b.app.config.vue, b.app.config.volet);
        b.app.config.vue = Vue::Fichiers;
        b.app.config.volet = false;
        b.msg(Message::Affichage(Affichage::Lecture));
        assert_eq!(volet(&b), (Vue::Plan, true));
        // « Lire » une seconde fois n'oublie pas le volet d'avant.
        b.msg(Message::Affichage(Affichage::Lecture));
        b.msg(Message::Affichage(Affichage::Edition));
        assert_eq!(volet(&b), (Vue::Fichiers, false));
        // Changé pendant la lecture, le volet reste comme on l'a mis.
        b.msg(Message::Affichage(Affichage::Lecture));
        b.msg(Message::Volet);
        assert_eq!(volet(&b), (Vue::Plan, false));
        b.msg(Message::Affichage(Affichage::Double));
        assert_eq!(volet(&b), (Vue::Plan, false));
        // Chercher dans la note quitte aussi la lecture.
        b.app.config.vue = Vue::Notes;
        b.msg(Message::Affichage(Affichage::Lecture));
        assert_eq!(volet(&b), (Vue::Plan, true));
        b.msg(Message::ChercherNote);
        assert_eq!(volet(&b), (Vue::Notes, false));
    }

    #[test]
    fn au_lancement_en_lecture_le_volet_montre_le_plan() {
        use crate::config::Vue;
        let mut b = Banc::new();
        b.app.config.vue = Vue::Fichiers;
        b.app.plan_au_lancement();
        assert_eq!(b.app.config.vue, Vue::Fichiers, "pas en lecture");
        b.app.config.affichage = Affichage::Lecture;
        // Fermé, il le reste.
        b.app.config.volet = false;
        b.app.plan_au_lancement();
        assert_eq!((b.app.config.vue, b.app.config.volet), (Vue::Plan, false));
        // Un fichier qui n'est pas du Markdown n'a pas de plan.
        b.app.config.vue = Vue::Fichiers;
        b.app.note.markdown = false;
        b.app.plan_au_lancement();
        assert_eq!(b.app.config.vue, Vue::Fichiers);
    }

    #[test]
    fn echap_rend_la_selection_de_l_apercu() {
        use hyprdesk_selection::Geste as G;
        let mut b = Banc::new();
        b.app.recherche = Some(Recherche::default());
        b.msg(Message::GesteApercu(G::Choix(Some("a".into()))));
        b.msg(Message::Echap);
        assert!(b.app.choix_apercu.is_none() && b.app.recherche.is_some());
        b.msg(Message::Echap);
        assert!(b.app.recherche.is_none());
    }

    #[test]
    fn apercu_par_blocs() {
        let mut a = Apercu::default();
        a.lire("[l][r]\n\nb\n\n[r]: https://x.org\n");
        assert_eq!((a.blocs.len(), a.doc.blocs.len()), (2, 2));
        // Le lien trouve sa définition, écrite dans un autre bloc.
        let markdown::Item::Paragraph(p) = &a.blocs[0].items()[0] else {
            panic!("{:?}", a.blocs[0].items());
        };
        let style = markdown::Style::from_palette(iced::theme::Palette::DARK);
        assert_eq!(p.spans(style)[0].link.as_deref(), Some("https://x.org"));
        assert_eq!(a.blocs[0].items().len(), 1);
        let v = a.version;
        a.lire("[l][r]\n\nb\n\n[r]: https://x.org\n");
        assert_eq!(a.version, v);
        a.lire("");
        assert!(a.blocs.is_empty() && a.version != v);
    }

    #[test]
    fn changer_de_note_enregistre() {
        let mut b = Banc::new();
        let (x, y) = (b.fichier("Notes/x.md", "x"), b.fichier("Notes/y.md", "y"));
        b.ouvrir(&x);
        b.taper("1");
        b.ouvrir(&y);
        assert!(b.app.dialogue.is_none());
        assert_eq!(lu(&x), "1x");
        assert_eq!(b.app.texte(), "y");
    }

    #[test]
    fn un_fichier_d_ailleurs_attend_ctrl_s() {
        let mut b = Banc::new();
        let f = b.fichier("ailleurs.txt", "a");
        b.ouvrir(&f);
        b.taper("1");
        b.repos();
        assert_eq!(lu(&f), "a");
        b.msg(Message::Aller(Suite::Nouvelle));
        assert_eq!(b.app.dialogue, Some(Suite::Nouvelle));
        // La question bloque le reste.
        b.taper("zzz");
        b.msg(Message::Repondre(Reponse::Revenir));
        assert_eq!(b.app.texte(), "1a");
        b.msg(Message::Enregistrer);
        assert_eq!(lu(&f), "1a");
        b.taper("2");
        b.msg(Message::Aller(Suite::Nouvelle));
        b.msg(Message::Repondre(Reponse::Abandonner));
        assert_eq!((lu(&f).as_str(), b.app.texte().as_str()), ("1a", ""));
    }

    #[test]
    fn onglets() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.md", "un");
        let y = b.fichier("y.txt", "deux");
        let demande = |f: &Path| {
            Message::Demande(Demande {
                fichier: Some(f.into()),
                nouvelle: false,
            })
        };
        b.ouvrir(&x);
        b.msg(demande(&y));
        assert_eq!((b.app.onglets.len(), b.app.actif), (2, 1));
        assert_eq!(b.app.texte(), "deux");
        // Le même fichier : son onglet, pas un troisième.
        b.msg(demande(&x));
        assert_eq!((b.app.onglets.len(), b.app.actif), (2, 0));
        assert_eq!(b.app.texte(), "un");
        assert_eq!(b.app.chemins().len(), 2);
        // Chaque onglet garde son texte et son historique.
        b.msg(Message::Onglet(1));
        b.taper("!");
        b.msg(Message::OngletVoisin(1));
        assert_eq!(b.app.texte(), "un");
        b.msg(Message::OngletVoisin(-1));
        assert_eq!(b.app.texte(), "!deux");
        assert!(b.app.historique.peut_annuler());
        // Hors du dossier de notes, rien d'écrit : la fermeture demande.
        b.msg(Message::FermerOnglet(1));
        assert!(b.app.dialogue.is_some());
        // Une ouverture pendant la question attend sa réponse.
        let z = b.fichier("z.txt", "trois");
        b.msg(demande(&z));
        assert_eq!(b.app.onglets.len(), 2);
        b.msg(Message::Repondre(Reponse::Enregistrer));
        assert_eq!(lu(&y), "!deux");
        let noms: Vec<String> = b.app.titres().into_iter().map(|t| t.0).collect();
        assert_eq!(noms, ["x", "z"]);
        assert_eq!(b.app.texte(), "trois");
        // Quitter passe par l'onglet qui a du texte à perdre.
        b.taper("?");
        b.msg(Message::Onglet(0));
        b.msg(Message::Aller(Suite::Quitter));
        assert!(b.app.dialogue.is_some());
        assert_eq!((b.app.onglets.len(), b.app.texte().as_str()), (1, "?trois"));
        // Une page blanche intacte sert d'onglet.
        b.msg(Message::Repondre(Reponse::Revenir));
        b.msg(Message::Aller(Suite::Nouvelle));
        b.msg(Message::Repondre(Reponse::Abandonner));
        b.msg(demande(&x));
        assert_eq!((b.app.onglets.len(), b.app.texte().as_str()), (1, "un"));
        b.msg(Message::NouvelOnglet);
        assert_eq!((b.app.onglets.len(), b.app.actif), (2, 1));
    }

    #[test]
    fn explorateur_creer_et_renommer() {
        let mut b = Banc::new();
        let y = b.fichier("projet/y.txt", "deux");
        let dir = y.parent().unwrap().to_path_buf();
        let g = |g| Message::Fichiers(g);
        b.ouvrir(&y);
        b.msg(g(Geste::Vue(crate::config::Vue::Fichiers)));
        assert!(b.app.voit_fichiers());
        // La racine suit le fichier courant.
        assert_eq!(b.app.racine_fichiers(), dir);
        // Nouveau fichier : créé, ouvert dans un onglet.
        b.msg(g(Geste::Nouveau {
            dans: dir.clone(),
            dossier: false,
        }));
        b.msg(g(Geste::Saisie("n.md".into())));
        b.msg(g(Geste::Valider));
        assert!(dir.join("n.md").is_file());
        assert_eq!(b.app.onglets.len(), 2);
        // Un nom déjà pris : rien ne change.
        b.msg(g(Geste::Renommer(dir.join("n.md"))));
        b.msg(g(Geste::Saisie("y.txt".into())));
        b.msg(g(Geste::Valider));
        assert!(b.app.erreur.is_some() && dir.join("n.md").is_file());
        // Renommer un fichier ouvert dans l'autre onglet : l'onglet suit.
        b.msg(g(Geste::Renommer(y.clone())));
        b.msg(g(Geste::Saisie("z.txt".into())));
        b.msg(g(Geste::Valider));
        assert!(!y.exists() && dir.join("z.txt").is_file());
        assert!(b.app.chemins().contains(&dir.join("z.txt")));
        let noms: Vec<String> = b.app.titres().into_iter().map(|t| t.0).collect();
        assert_eq!(noms, ["z", "n"]);
        // Le dossier renommé emporte ce qu'il contient.
        b.msg(g(Geste::Racine(b.d.path().to_path_buf())));
        b.msg(g(Geste::Renommer(dir.clone())));
        b.msg(g(Geste::Saisie("travail".into())));
        b.msg(g(Geste::Valider));
        assert_eq!(
            b.app.note.chemin.as_deref(),
            Some(b.d.path().join("travail/n.md").as_path())
        );
        b.msg(g(Geste::Activer(false)));
        assert!(!b.app.voit_fichiers());
    }

    #[test]
    fn un_fichier_a_creer() {
        let mut b = Banc::new();
        let f = b.d.path().join("neuf.txt");
        b.ouvrir(&f);
        b.taper("bonjour");
        b.repos();
        assert!(!f.exists());
        b.msg(Message::Enregistrer);
        assert_eq!(lu(&f), "bonjour");
    }

    #[test]
    fn gros_fichier_en_lecture() {
        // Au-delà de 4 Mio : ouvert en lecture, jamais réécrit (MLG-711).
        let mut b = Banc::new();
        let ligne = "{\"n\": 1, \"ok\": true}\n";
        let x = b.fichier("d/gros.json", &ligne.repeat(5 << 20 >> 4));
        let avant = std::fs::metadata(&x).unwrap().len();
        assert!(avant > 4 << 20);
        b.ouvrir(&x);
        assert!(b.app.lecture.is_some(), "{:?}", b.app.erreur);
        assert_eq!(b.app.nom, "gros");
        assert!(!b.app.note_convertible());
        b.msg(Message::Nom("autre".into()));
        b.msg(Message::Enregistrer);
        b.msg(Message::Tic);
        assert_eq!(std::fs::metadata(&x).unwrap().len(), avant);
        assert!(x.exists());
        // Un petit fichier ensuite : retour à l'éditeur.
        let y = b.fichier("d/petit.txt", "petit");
        b.ouvrir(&y);
        assert!(b.app.lecture.is_none());
        assert_eq!(b.app.texte(), "petit");
    }

    #[test]
    fn gros_fichier_modifie() {
        // MLG-712 : un passage dans l'éditeur, rendu au document, annulé,
        // refait, puis le fichier réécrit.
        let mut b = Banc::new();
        let t: String = (0..400_000).map(|i| format!("ligne {i}\n")).collect();
        let x = b.fichier("d/gros.log", &t);
        b.ouvrir(&x);
        for _ in 0..1000 {
            b.msg(Message::Lecture(GesteLecture::Avance));
            if b.app.lecture.as_ref().is_some_and(|l| l.etat.fini) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        fn l(b: &Banc) -> &Lecture {
            b.app.lecture.as_ref().unwrap()
        }
        // Lignes 3 et 4 (segments 2 et 3), choisies au clic puis Maj+clic.
        b.msg(Message::Lecture(GesteLecture::Clic(2)));
        b.msg(Message::Lecture(GesteLecture::Maj(true)));
        b.msg(Message::Lecture(GesteLecture::Clic(3)));
        b.msg(Message::Lecture(GesteLecture::Maj(false)));
        b.msg(Message::Lecture(GesteLecture::Modifier));
        assert!(l(&b).edition.is_some());
        assert_eq!(b.app.texte(), "ligne 2\nligne 3");
        b.app.contenu.perform(Action::SelectAll);
        b.taper("UN\nDEUX\nTROIS");
        assert!(b.app.a_perdre());
        // Échap : rendu au document, rien encore sur le disque.
        b.msg(Message::Echap);
        assert!(l(&b).edition.is_none());
        assert!(l(&b).doc.modifie() && b.app.note.modifiee);
        let textes: Vec<&str> = l(&b).fenetre[..6]
            .iter()
            .map(|s| s.texte.as_str())
            .collect();
        assert_eq!(
            textes,
            ["ligne 0", "ligne 1", "UN", "DEUX", "TROIS", "ligne 4"]
        );
        assert!(l(&b).fenetre[2].modifie && !l(&b).fenetre[5].modifie);
        assert_eq!(l(&b).etat.lignes, 400_001);
        assert_eq!(std::fs::read_to_string(&x).unwrap(), t);
        // Partir demande ; annuler et refaire suivent le document.
        b.msg(Message::Aller(Suite::Nouvelle));
        assert!(b.app.dialogue.is_some());
        b.msg(Message::Repondre(Reponse::Revenir));
        b.msg(Message::Lecture(GesteLecture::Annuler));
        assert!(!l(&b).doc.modifie() && !b.app.note.modifiee);
        assert_eq!(l(&b).fenetre[2].texte, "ligne 2");
        b.msg(Message::Lecture(GesteLecture::Refaire));
        assert_eq!(l(&b).fenetre[2].texte, "UN");
        // Enregistré : le fichier est le document, rouvert à la même place.
        b.app.enregistrer_gros_maintenant().unwrap();
        let ecrit = std::fs::read_to_string(&x).unwrap();
        assert!(ecrit.starts_with("ligne 0\nligne 1\nUN\nDEUX\nTROIS\nligne 4\n"));
        assert_eq!(
            ecrit.len(),
            t.len() + "UN\nDEUX\nTROIS".len() - "ligne 2\nligne 3".len()
        );
        assert!(!b.app.note.modifiee && !l(&b).doc.modifie());
        assert!(!b.app.a_perdre());
    }

    #[test]
    fn conflits() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.md", "un");
        b.ouvrir(&x);
        // Sans rien de tapé ici, la version du disque est prise.
        std::fs::write(&x, "un deux").unwrap();
        b.msg(Message::Tic);
        assert_eq!(b.app.texte(), "un deux");
        assert!(b.app.conflit.is_none());
        // Avec : ni écrasée, ni perdue.
        b.taper("A");
        std::fs::write(&x, "ailleurs").unwrap();
        b.repos();
        assert_eq!(b.app.conflit, Some(Erreur::Change));
        assert_eq!(lu(&x), "ailleurs");
        b.repos();
        assert_eq!(lu(&x), "ailleurs");
        b.msg(Message::Aller(Suite::Nouvelle));
        assert!(b.app.dialogue.is_some());
        b.msg(Message::Echap);
        b.msg(Message::Conflit(Conflit::Copie));
        assert_eq!(b.noms(), ["x (copie).md", "x.md"]);
        assert!(b.app.texte().contains('A') && b.app.conflit.is_none());
        // Garder la mienne, puis prendre celle du disque (annulable).
        b.ouvrir(&x);
        b.taper("B");
        std::fs::write(&x, "encore").unwrap();
        b.repos();
        b.msg(Message::Conflit(Conflit::Garder));
        assert_eq!(lu(&x), "Bailleurs");
        b.taper("C");
        std::fs::write(&x, "final").unwrap();
        b.repos();
        b.msg(Message::Conflit(Conflit::Prendre));
        assert_eq!(b.app.texte(), "final");
        b.msg(Message::Annuler);
        assert!(b.app.texte().contains('C'));
    }

    #[test]
    fn fichier_supprime_ailleurs() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.md", "un");
        b.ouvrir(&x);
        b.taper("A");
        std::fs::remove_file(&x).unwrap();
        b.msg(Message::Tic);
        assert_eq!(b.app.conflit, Some(Erreur::Disparu));
        b.repos();
        assert!(!x.exists());
        b.msg(Message::Conflit(Conflit::Garder));
        assert_eq!(lu(&x), "Aun");
    }

    #[test]
    fn fichier_illisible_laisse_la_note_en_place() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.md", "un");
        let bin = b.fichier("b.txt", "a\0b");
        b.ouvrir(&x);
        b.ouvrir(&bin);
        assert!(b.app.erreur.is_some());
        assert_eq!(b.app.note.chemin, Some(x));
    }

    #[test]
    fn annulation() {
        let mut b = Banc::new();
        b.taper("mot");
        b.msg(Message::Entree);
        b.taper("suite");
        b.msg(Message::Annuler);
        assert_eq!(b.app.texte(), "mot\n");
        b.msg(Message::Annuler);
        assert_eq!(b.app.texte(), "mot");
        b.msg(Message::Annuler);
        assert_eq!(b.app.texte(), "");
        b.msg(Message::Annuler);
        for _ in 0..3 {
            b.msg(Message::Retablir);
        }
        assert_eq!(b.app.texte(), "mot\nsuite");
        // Le curseur est revenu à la fin de la suite.
        b.taper("!");
        assert!(b.app.texte().ends_with("suit!e") || b.app.texte().ends_with("suite!"));
    }

    #[test]
    fn mise_en_forme() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.md", "un été\ndeux\n\ntrois");
        b.ouvrir(&x);
        b.choisir((0, 3), (0, 8));
        b.msg(Message::Entourer("**"));
        assert_eq!(b.app.ligne(0), "un **été**");
        b.msg(Message::Entourer("**"));
        assert_eq!(b.app.ligne(0), "un été");
        // Sélection à rebours, plusieurs lignes.
        b.choisir((3, 2), (0, 1));
        b.msg(Message::Prefixer(Prefixe::Liste));
        assert_eq!(b.app.texte(), "- un été\n- deux\n\n- trois");
        b.msg(Message::Annuler);
        assert_eq!(b.app.texte(), "un été\ndeux\n\ntrois");
        b.app.vider();
        b.msg(Message::Entourer("*"));
        b.taper("a");
        assert_eq!(b.app.texte(), "*a*");
        b.app.vider();
        b.msg(Message::InsererLien);
        b.taper("ici");
        assert_eq!(b.app.texte(), "[ici](https://)");
    }

    #[test]
    fn listes_a_l_entree() {
        let mut b = Banc::new();
        b.taper("- [x] a\nb\n\nfin");
        assert_eq!(b.app.texte(), "- [x] a\n- [ ] b\nfin");
        b.app.vider();
        b.msg(Message::Format);
        b.taper("- a\nb");
        assert_eq!(b.app.texte(), "- a\nb");
    }

    #[test]
    fn crlf_garde() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.txt", "a\r\nb\r\n");
        b.ouvrir(&x);
        b.taper("1\n2");
        b.repos();
        assert_eq!(lu(&x), "1\r\n2a\r\nb\r\n");
    }

    #[test]
    fn chercher_dans_la_note() {
        let mut b = Banc::new();
        let x = b.fichier("Notes/x.md", "Été\nrien\nl'ete\n");
        b.ouvrir(&x);
        b.msg(Message::ChercherNote);
        b.msg(Message::Motif("ete".into()));
        let r = b.app.recherche.as_ref().unwrap();
        assert_eq!((r.trouvees.len(), r.i), (2, 0));
        assert_eq!(b.app.contenu.selection().unwrap(), "Été");
        b.msg(Message::Occurrence(true));
        assert_eq!(b.app.contenu.selection().unwrap(), "ete");
        b.msg(Message::Occurrence(true));
        b.msg(Message::Occurrence(false));
        assert_eq!(b.app.recherche.as_ref().unwrap().i, 1);
        b.msg(Message::Motif("absent".into()));
        b.msg(Message::Occurrence(true));
        b.msg(Message::Echap);
        assert!(b.app.recherche.is_none());
    }

    #[test]
    fn proposition_sur_une_ligne_choisie_au_triple_clic() {
        use hyprnote_plugin::Proposition;
        let mut b = Banc::new();
        b.app
            .poser("titre\nUne erreur ici et la\nfin\nUne erreur ici et la\n");
        // Triple clic sur la 4e ligne : sélection de ligne, curseur au
        // milieu.
        b.app.contenu.move_to(Cursor {
            position: position(3, 7),
            selection: None,
        });
        b.app.contenu.perform(Action::SelectLine);
        let avant = b.app.contenu.selection().unwrap();
        assert_eq!(avant, "Une erreur ici et la");
        b.app.plugins.propositions.push(crate::plugins::Proposee {
            plugin: "essai".into(),
            ecarts: Vec::new(),
            p: Proposition {
                id: "p1".into(),
                titre: String::new(),
                portee: Portee::Selection,
                avant,
                apres: "Une faute ici et là".into(),
            },
        });
        b.msg(Message::Proposition(0, true));
        assert_eq!(
            b.app.contenu.text(),
            "titre\nUne erreur ici et la\nfin\nUne faute ici et là\n"
        );
        // Un pas d'annulation.
        b.msg(Message::Annuler);
        assert_eq!(
            b.app.contenu.text(),
            "titre\nUne erreur ici et la\nfin\nUne erreur ici et la\n"
        );
    }
}
