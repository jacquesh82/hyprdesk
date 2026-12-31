//! Gros fichiers dans l'application (MLG-711, MLG-712) : la fenêtre de
//! segments à l'écran, le défilement, la sélection de lignes et sa copie,
//! la recherche en flux, l'accès à une ligne. Le fichier lui-même est lu
//! par `hyprdesk_note::gros`, jamais en entier.
//!
//! Modifier : le passage à l'écran (ou la sélection) passe dans l'éditeur ;
//! « Terminer » le rend au document (`hyprdesk_note::morceaux`), qui garde
//! les modifications en mémoire jusqu'à Ctrl+S. L'enregistrement réécrit
//! le fichier en flux, dans un fil, avec avancement.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use iced::Task;
use iced::widget::operation;

use super::{App, EDITEUR, Message};
use crate::langue::{t, tf};
use hyprdesk_note::gros::{Change, Index, Segment};
use hyprdesk_note::morceaux::{Document, Passage, Refus};
use hyprdesk_note::texte;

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
    /// Le passage à l'écran, ou la sélection, dans l'éditeur.
    Modifier,
    /// Rend le passage modifié au document.
    Terminer,
    /// Laisse le passage tel qu'il était.
    Abandonner,
    Annuler,
    Refaire,
    /// Fin de l'écriture d'un fichier.
    Ecrit(PathBuf, Result<(), String>),
}

/// Un passage dans l'éditeur.
pub struct Edition {
    pub passage: Passage,
    /// Où revenir.
    retour: u64,
}

/// Une écriture du fichier en cours.
pub struct Ecriture {
    pub ecrits: Arc<AtomicU64>,
    pub total: u64,
}

/// Le lecteur ouvert dans l'onglet courant.
pub struct Lecture {
    pub doc: Document,
    pub edition: Option<Edition>,
    pub ecriture: Option<Ecriture>,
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
        let doc = Document::ouvrir(p)?;
        let mut l = Lecture {
            etat: doc.etat(),
            doc,
            edition: None,
            ecriture: None,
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
        match self.doc.segments(self.premier, FENETRE) {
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
                .map_or(self.doc.taille(), |s| s.decalage + s.longueur as u64),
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

    /// Sous-abonnement : l'avancement de l'index ou de l'écriture.
    pub fn indexe(&self) -> bool {
        self.lecture
            .as_ref()
            .is_some_and(|l| !l.etat.fini || l.attente.is_some() || l.ecriture.is_some())
    }

    /// Des modifications du gros fichier seraient perdues.
    pub(super) fn lecture_a_perdre(l: &Lecture, contenu: &str) -> bool {
        l.doc.modifie()
            || l.ecriture.is_some()
            || l.edition.as_ref().is_some_and(|e| {
                e.passage.texte.replace("\r\n", "\n") != contenu.replace("\r\n", "\n")
            })
    }

    /// Le passage dans l'éditeur, rendu au document. Faux s'il ne peut
    /// pas l'être (il reste alors dans l'éditeur).
    pub(super) fn terminer_passage(&mut self) -> bool {
        let nouveau = self.texte();
        let Some(l) = &mut self.lecture else {
            return true;
        };
        let Some(e) = l.edition.take() else {
            return true;
        };
        match l.doc.remplacer(&e.passage, nouveau.as_bytes()) {
            Ok(_) => {
                l.premier = e.retour;
                l.fenetre.clear();
                l.selection = None;
                l.trouve = None;
                l.etat = l.doc.etat();
                let p = e.retour.min(l.dernier());
                l.placer(p);
                self.note.modifiee = l.doc.modifie();
                self.note.crlf = false;
                self.poser("");
                true
            }
            Err(r) => {
                l.message = Some(refus(&r));
                l.edition = Some(e);
                false
            }
        }
    }

    /// Lance l'écriture du gros fichier, dans un fil.
    pub(super) fn enregistrer_gros(&mut self) -> Task<Message> {
        if !self.terminer_passage() {
            return Task::none();
        }
        let Some(l) = &mut self.lecture else {
            return Task::none();
        };
        if !l.doc.modifie() || l.ecriture.is_some() {
            return Task::none();
        }
        let ecrits = Arc::new(AtomicU64::new(0));
        l.ecriture = Some(Ecriture {
            ecrits: ecrits.clone(),
            total: l.doc.taille(),
        });
        l.message = None;
        let doc = l.doc.instantane();
        let chemin = l.doc.lecteur.chemin.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    doc.enregistrer(&ecrits, &AtomicBool::new(false))
                        .map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |r| Message::Lecture(Geste::Ecrit(chemin.clone(), r)),
        )
    }

    /// Écriture sans fil (avant de quitter) : l'interface attend.
    pub(super) fn enregistrer_gros_maintenant(&mut self) -> Result<(), String> {
        if !self.terminer_passage() {
            return Err(t("Ce passage ne peut pas être rendu au fichier").into());
        }
        let Some(l) = &mut self.lecture else {
            return Ok(());
        };
        if !l.doc.modifie() {
            return Ok(());
        }
        l.doc
            .enregistrer(&AtomicU64::new(0), &AtomicBool::new(false))
            .map_err(|e| e.to_string())?;
        rouvrir(l, &mut self.note);
        Ok(())
    }

    /// Fin d'une écriture : dans l'onglet de son fichier, où qu'il soit.
    fn ecrit(&mut self, p: PathBuf, r: Result<(), String>) -> Task<Message> {
        let ici = self
            .lecture
            .as_ref()
            .is_some_and(|l| l.doc.lecteur.chemin == p);
        let (l, note) = if ici {
            (self.lecture.as_mut(), &mut self.note)
        } else {
            match self.onglets.iter_mut().find(|o| {
                o.lecture
                    .as_ref()
                    .is_some_and(|l| l.doc.lecteur.chemin == p)
            }) {
                Some(o) => (o.lecture.as_mut(), &mut o.note),
                None => return Task::none(),
            }
        };
        let Some(l) = l else { return Task::none() };
        match r {
            Ok(()) => {
                rouvrir(l, note);
                if ici {
                    self.info = Some(t("Enregistré").into());
                }
            }
            Err(e) => {
                l.ecriture = None;
                l.message = Some(tf("Pas enregistré : {}", &[&e]));
            }
        }
        Task::none()
    }

    pub(super) fn geste_lecture(&mut self, g: Geste) -> Task<Message> {
        if let Geste::Ecrit(p, r) = g {
            return self.ecrit(p, r);
        }
        let Some(l) = &mut self.lecture else {
            return Task::none();
        };
        // Pendant qu'un passage est dans l'éditeur, le lecteur attend : ses
        // touches (pages, copie, recherche) sont à l'éditeur.
        if l.edition.is_some()
            && !matches!(
                g,
                Geste::Terminer
                    | Geste::Abandonner
                    | Geste::Avance
                    | Geste::Maj(_)
                    | Geste::Trouve(..)
            )
        {
            return Task::none();
        }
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
                match l.doc.texte(de, a, COPIE_MAX) {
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
                let (doc, motif, depuis, arret, g) = (
                    l.doc.instantane(),
                    l.motif.clone(),
                    l.depuis(suivante),
                    l.arret.clone(),
                    l.generation,
                );
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            doc.chercher(&motif, depuis, !suivante, &arret)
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
                match l.doc.segment_de_ligne(n.saturating_sub(1)) {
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
                l.etat = l.doc.etat();
                // Pendant sa propre écriture, le fichier change : normal.
                if l.ecriture.is_none() && l.doc.lecteur.change() {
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
            Geste::Relire if l.ecriture.is_some() => {}
            Geste::Relire => {
                let p = l.doc.lecteur.chemin.clone();
                if let Ok(mut n) = Lecture::ouvrir(&p) {
                    // Rester où l'on lisait (un journal qui grossit) : la
                    // fenêtre se remplit quand l'index y arrive.
                    n.premier = l.premier;
                    n.fenetre.clear();
                    n.visibles.set(l.visibles.get());
                    *l = n;
                    self.note.modifiee = false;
                }
            }
            Geste::Modifier | Geste::Annuler | Geste::Refaire if l.ecriture.is_some() => {
                l.message = Some(t("Enregistrement en cours : un instant").into());
            }
            Geste::Modifier if l.edition.is_some() => {}
            Geste::Modifier => return self.modifier_passage(),
            Geste::Terminer => {
                self.terminer_passage();
            }
            Geste::Abandonner => {
                if let Some(e) = l.edition.take() {
                    l.premier = e.retour;
                    l.fenetre.clear();
                    l.charger();
                    self.note.modifiee = l.doc.modifie();
                    self.note.crlf = false;
                    self.poser("");
                }
            }
            Geste::Annuler | Geste::Refaire if l.edition.is_some() => {}
            Geste::Annuler | Geste::Refaire => {
                let fait = if matches!(g, Geste::Annuler) {
                    l.doc.annuler()
                } else {
                    l.doc.refaire()
                };
                if fait {
                    l.etat = l.doc.etat();
                    l.fenetre.clear();
                    l.selection = None;
                    l.trouve = None;
                    let p = l.premier.min(l.dernier());
                    l.placer(p);
                    self.note.modifiee = l.doc.modifie();
                }
            }
            Geste::Ecrit(..) => {}
        }
        Task::none()
    }

    /// Met le passage à l'écran (ou la sélection) dans l'éditeur.
    fn modifier_passage(&mut self) -> Task<Message> {
        let Some(l) = &mut self.lecture else {
            return Task::none();
        };
        let (mut va, mut vb) = match l.selection {
            Some(s) => s,
            None => {
                let n = l.visibles.get().max(1) as u64;
                let fin = (l.premier + n - 1).min(l.etat.segments.saturating_sub(1));
                (l.premier, fin)
            }
        };
        // Lignes entières, si elles ne sont pas trop longues.
        if l.selection.is_none() {
            let debut = l.fenetre.iter().find(|s| s.numero == va);
            if let Some(s) = debut.filter(|s| s.suite)
                && let Ok(Some(d)) = l.doc.segment_de_ligne(s.ligne)
                && va - d <= 64
            {
                va = d;
            }
            if let Ok(v) = l.doc.segments(vb + 1, 64) {
                vb += v.iter().take_while(|s| s.suite).count() as u64;
            }
        }
        match l.doc.passage(va, vb) {
            Ok(p) => {
                let crlf = texte::en_crlf(&p.texte);
                let montre = if crlf {
                    p.texte.replace("\r\n", "\n")
                } else {
                    p.texte.clone()
                };
                l.edition = Some(Edition {
                    passage: p,
                    retour: l.premier,
                });
                l.selection = None;
                l.message = None;
                l.cherche = false;
                self.note.crlf = crlf;
                self.poser(&montre);
                self.historique = Default::default();
                operation::focus(EDITEUR)
            }
            Err(r) => {
                l.message = Some(refus(&r));
                Task::none()
            }
        }
    }

    /// Une occurrence trouvée : la montrer dès que l'index la situe.
    fn resoudre_attente(&mut self) {
        let Some(l) = &mut self.lecture else { return };
        let Some(o) = l.attente else { return };
        match l.doc.segment_de(o) {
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

/// Le fichier vient d'être écrit : le rouvrir, à la même place.
fn rouvrir(l: &mut Lecture, note: &mut super::Ouverte) {
    let p = l.doc.lecteur.chemin.clone();
    match Lecture::ouvrir(&p) {
        Ok(mut n) => {
            n.premier = l.premier;
            n.fenetre.clear();
            n.visibles.set(l.visibles.get());
            n.cherche = l.cherche;
            n.motif = std::mem::take(&mut l.motif);
            *l = n;
            note.modifiee = false;
            note.signature = super::signer(&p);
        }
        Err(e) => {
            l.ecriture = None;
            l.message = Some(e.to_string());
        }
    }
}

fn refus(r: &Refus) -> String {
    match r {
        Refus::TropGros => {
            t("Passage trop gros pour l'éditeur (4 Mio au plus) : sélectionnez moins de lignes")
                .into()
        }
        Refus::PasUtf8 => t("Ce passage n'est pas du texte UTF-8 : il n'est pas modifiable").into(),
        Refus::Plein => {
            t("Trop de modifications en attente : enregistrez (Ctrl+S) avant de continuer").into()
        }
        Refus::Change => t("Ce fichier a changé sur le disque depuis son ouverture.").into(),
    }
}
