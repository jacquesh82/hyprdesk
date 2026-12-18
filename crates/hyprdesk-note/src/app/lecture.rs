//! Gros fichiers en lecture dans l'application (MLG-711) : la fenêtre de
//! segments à l'écran, le défilement, la sélection de lignes et sa copie,
//! la recherche en flux, l'accès à une ligne. Le fichier lui-même est lu
//! par `hyprdesk_note::gros`, jamais en entier.

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::Task;
use iced::widget::operation;

use super::{App, Message};
use crate::langue::{t, tf};
use hyprdesk_note::gros::{Change, Index, Lecteur, Segment};

pub const CHAMP_MOTIF: &str = "lecture-motif";
pub const CHAMP_LIGNE: &str = "lecture-ligne";

/// Segments gardés sous la main : plus qu'un écran n'en montre.
const FENETRE: usize = 200;
/// Une copie plus grosse est refusée (le presse-papiers la tiendrait en
/// mémoire).
const COPIE_MAX: usize = 64 << 20;

#[derive(Debug, Clone)]
pub enum Geste {
    /// Lignes à défiler (négatif : vers le haut).
    Defiler(f32),
    /// Le premier segment montré (barre de défilement).
    Aller(u64),
    Page(bool),
    /// Début (faux) ou fin (vrai) du fichier.
    Bout(bool),
    /// Clic sur un segment ; avec Maj, étend la sélection.
    Clic(u64),
    Maj(bool),
    Copier,
    /// Ouvre la barre de recherche (Ctrl+F).
    Chercher,
    Motif(String),
    /// Occurrence suivante (vrai) ou précédente.
    Occurrence(bool),
    Trouve(u64, Result<Option<u64>, Change>),
    /// Champ « aller à la ligne ».
    Ligne(String),
    AllerLigne,
    /// Ctrl+G : le champ de ligne.
    VersLigne,
    /// Avancement de l'index.
    Avance,
    /// Le fichier a changé : le relire.
    Relire,
}

/// Le lecteur ouvert dans l'onglet courant.
pub struct Lecture {
    pub lecteur: Arc<Lecteur>,
    pub premier: u64,
    /// Défilement fin (pavé tactile) pas encore d'une ligne entière.
    reste: f32,
    pub fenetre: Vec<Segment>,
    pub etat: Index,
    /// Segments sélectionnés (bornes incluses).
    pub selection: Option<(u64, u64)>,
    ancre: Option<u64>,
    maj: bool,
    pub cherche: bool,
    pub motif: String,
    /// Dernière occurrence : décalage et longueur.
    pub trouve: Option<(u64, usize)>,
    /// Une occurrence à montrer quand l'index l'aura atteinte.
    attente: Option<u64>,
    pub en_cours: bool,
    generation: u64,
    arret: Arc<AtomicBool>,
    pub ligne: String,
    pub change: bool,
    pub message: Option<String>,
    /// Segments que l'écran montre (mesuré par la vue).
    pub visibles: Cell<usize>,
}

impl Lecture {
    pub fn ouvrir(p: &Path) -> std::io::Result<Lecture> {
        let lecteur = Arc::new(Lecteur::ouvrir(p)?);
        let mut l = Lecture {
            etat: lecteur.etat(),
            lecteur,
            premier: 0,
            reste: 0.0,
            fenetre: Vec::new(),
            selection: None,
            ancre: None,
            maj: false,
            cherche: false,
            motif: String::new(),
            trouve: None,
            attente: None,
            en_cours: false,
            generation: 0,
            arret: Arc::new(AtomicBool::new(false)),
            ligne: String::new(),
            change: false,
            message: None,
            visibles: Cell::new(40),
        };
        l.charger();
        Ok(l)
    }

    /// Le dernier segment où l'on peut se placer.
    pub fn dernier(&self) -> u64 {
        // Au moins un segment montré, même quand un seul remplit l'écran.
        let moitie = (self.visibles.get() as u64 / 2).max(1);
        self.etat.segments.saturating_sub(moitie)
    }

    /// Relit la fenêtre à partir de `premier`.
    fn charger(&mut self) {
        match self.lecteur.segments(self.premier, FENETRE) {
            Ok(v) => self.fenetre = v,
            Err(Change) => self.change = true,
        }
    }

    fn placer(&mut self, s: u64) {
        let s = s.min(self.dernier());
        if s != self.premier || self.fenetre.is_empty() {
            self.premier = s;
            self.charger();
        }
    }

    /// Montre le segment `s` (sans bouger s'il est déjà à l'écran).
    fn montrer(&mut self, s: u64) {
        let v = self.visibles.get().max(1) as u64;
        if s < self.premier || s >= self.premier + v.saturating_sub(1) {
            self.placer(s.saturating_sub(v / 3));
        }
    }

    /// Octet où reprendre la recherche.
    fn depuis(&self, suivante: bool) -> u64 {
        match (self.trouve, suivante) {
            (Some((o, _)), true) => o + 1,
            (Some((o, _)), false) => o,
            (None, true) => self.fenetre.first().map_or(0, |s| s.decalage),
            (None, false) => self
                .fenetre
                .get(
                    self.visibles
                        .get()
                        .min(self.fenetre.len())
                        .saturating_sub(1),
                )
                .map_or(self.lecteur.taille, |s| s.decalage + s.longueur as u64),
        }
    }
}

impl App {
    /// Ouvre un fichier trop gros pour l'éditeur, en lecture.
    pub(super) fn ouvrir_lecture(&mut self, p: &Path) -> bool {
        match Lecture::ouvrir(p) {
            Ok(l) => {
                self.lecture = Some(l);
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                self.erreur = Some(format!(
                    "{} — {}",
                    p.display(),
                    t("ce fichier n'est pas du texte UTF-8")
                ));
                false
            }
            Err(e) => {
                self.erreur = Some(format!("{} — {e}", p.display()));
                false
            }
        }
    }

    /// Sous-abonnement : l'avancement de l'index, tant qu'il court.
    pub fn indexe(&self) -> bool {
        self.lecture
            .as_ref()
            .is_some_and(|l| !l.etat.fini || l.attente.is_some())
    }

    pub(super) fn geste_lecture(&mut self, g: Geste) -> Task<Message> {
        let Some(l) = &mut self.lecture else {
            return Task::none();
        };
        match g {
            Geste::Defiler(n) => {
                l.reste += n;
                let k = l.reste.trunc();
                l.reste -= k;
                let s = if k < 0.0 {
                    l.premier.saturating_sub(-k as u64)
                } else {
                    l.premier + k as u64
                };
                l.placer(s);
            }
            Geste::Aller(s) => l.placer(s),
            Geste::Page(bas) => {
                let v = l.visibles.get().saturating_sub(2).max(1) as u64;
                let s = if bas {
                    l.premier + v
                } else {
                    l.premier.saturating_sub(v)
                };
                l.placer(s);
            }
            Geste::Bout(fin) => l.placer(if fin { u64::MAX } else { 0 }),
            Geste::Maj(m) => l.maj = m,
            Geste::Clic(s) => {
                l.selection = match (l.maj, l.ancre) {
                    (true, Some(a)) => Some((a.min(s), a.max(s))),
                    _ => {
                        l.ancre = Some(s);
                        Some((s, s))
                    }
                };
            }
            Geste::Copier => {
                let Some((de, a)) = l.selection else {
                    return Task::none();
                };
                match l.lecteur.texte(de, a, COPIE_MAX) {
                    Ok(Some(texte)) => {
                        let n = a - de + 1;
                        l.message = Some(tf("{} ligne(s) copiée(s)", &[&n]));
                        return iced::clipboard::write(texte);
                    }
                    Ok(None) => {
                        l.message = Some(
                            t("Sélection trop grosse pour être copiée (64 Mio au plus)").into(),
                        )
                    }
                    Err(Change) => l.change = true,
                }
            }
            Geste::Chercher => {
                l.cherche = true;
                return Task::batch([
                    operation::focus(CHAMP_MOTIF),
                    operation::select_all(CHAMP_MOTIF),
                ]);
            }
            Geste::Motif(m) => {
                l.motif = m;
                l.trouve = None;
                l.message = None;
            }
            Geste::Occurrence(suivante) => {
                if l.motif.is_empty() {
                    return Task::none();
                }
                l.arret.store(true, Ordering::Relaxed);
                l.arret = Arc::new(AtomicBool::new(false));
                l.generation += 1;
                l.en_cours = true;
                l.message = None;
                let (lecteur, motif, depuis, arret, g) = (
                    l.lecteur.clone(),
                    l.motif.clone(),
                    l.depuis(suivante),
                    l.arret.clone(),
                    l.generation,
                );
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            lecteur.chercher(&motif, depuis, !suivante, &arret)
                        })
                        .await
                        .unwrap_or(Ok(None))
                    },
                    move |r| Message::Lecture(Geste::Trouve(g, r)),
                );
            }
            Geste::Trouve(g, r) if g == l.generation => {
                l.en_cours = false;
                match r {
                    Ok(Some(o)) => {
                        l.trouve = Some((o, l.motif.len()));
                        l.attente = Some(o);
                        self.resoudre_attente();
                    }
                    Ok(None) => l.message = Some(t("Plus d'occurrence dans ce sens").into()),
                    Err(Change) => l.change = true,
                }
            }
            Geste::Trouve(..) => {}
            Geste::Ligne(s) => l.ligne = s.chars().filter(char::is_ascii_digit).collect(),
            Geste::VersLigne => {
                l.cherche = true;
                return Task::batch([
                    operation::focus(CHAMP_LIGNE),
                    operation::select_all(CHAMP_LIGNE),
                ]);
            }
            Geste::AllerLigne => {
                let Ok(n) = l.ligne.parse::<u64>() else {
                    return Task::none();
                };
                match l.lecteur.segment_de_ligne(n.saturating_sub(1)) {
                    Ok(Some(s)) => {
                        l.message = None;
                        l.selection = Some((s, s));
                        l.ancre = Some(s);
                        l.montrer(s);
                    }
                    Ok(None) if !l.etat.fini => {
                        l.message = Some(t("Ligne pas encore indexée : un instant").into());
                    }
                    Ok(None) => {
                        l.message = Some(tf("Le fichier a {} lignes", &[&l.etat.lignes]));
                    }
                    Err(Change) => l.change = true,
                }
            }
            Geste::Avance => {
                l.etat = l.lecteur.etat();
                if l.lecteur.change() {
                    l.change = true;
                }
                if l.fenetre.len() < FENETRE {
                    l.charger();
                }
                // Plus court qu'avant « Relire » : revenir à la fin.
                if l.fenetre.is_empty() && l.etat.fini && l.premier > l.dernier() {
                    l.placer(l.dernier());
                }
                self.resoudre_attente();
            }
            Geste::Relire => {
                let p = l.lecteur.chemin.clone();
                if let Ok(mut n) = Lecture::ouvrir(&p) {
                    // Rester où l'on lisait (un journal qui grossit) : la
                    // fenêtre se remplit quand l'index y arrive.
                    n.premier = l.premier;
                    n.fenetre.clear();
                    n.visibles.set(l.visibles.get());
                    *l = n;
                }
            }
        }
        Task::none()
    }

    /// Une occurrence trouvée : la montrer dès que l'index la situe.
    fn resoudre_attente(&mut self) {
        let Some(l) = &mut self.lecture else { return };
        let Some(o) = l.attente else { return };
        match l.lecteur.segment_de(o) {
            Ok(Some(s)) => {
                l.attente = None;
                l.message = None;
                l.montrer(s);
            }
            Ok(None) => {
                l.message = Some(t("Trouvé plus loin que l'index : un instant").into());
            }
            Err(Change) => {
                l.attente = None;
                l.change = true;
            }
        }
    }
}
