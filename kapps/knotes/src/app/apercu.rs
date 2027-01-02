//! L'aperçu Markdown bloc par bloc, sa sélection (NOTE.28, MLG-740), la
//! copie d'un bloc, d'une section ou du document (NOTE.29, MLG-741) et le
//! plan des titres (NOTE.30, MLG-742).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use iced::widget::scrollable::AbsoluteOffset;
use iced::widget::{markdown, operation};
use iced::{Point, Task};

use super::{App, DEFILE_APERCU, EDITEUR, Message, VUE_APERCU, position};
use crate::config::{Affichage, Vue};
use crate::langue::t;
use crate::ui::editeur::{Action, Cursor};
use hyprdesk_note::blocs::{self, Document};
use hyprdesk_note::syntaxe::Langage;
use hyprdesk_selection::{Geste, Ordre};

/// Ce que l'aperçu montre : un `markdown::Content` par bloc. Un bloc dont
/// le texte n'a pas changé garde le sien.
#[derive(Debug, Default)]
pub struct Apercu {
    texte: String,
    pub doc: Document,
    pub blocs: Vec<markdown::Content>,
    sources: Vec<String>,
    /// Change avec le texte, et n'est jamais la même d'un onglet à l'autre.
    pub version: u64,
}

impl Apercu {
    pub fn lire(&mut self, texte: &str) {
        static VERSION: AtomicU64 = AtomicU64::new(1);
        if self.version != 0 && self.texte == texte {
            return;
        }
        self.version = VERSION.fetch_add(1, Ordering::Relaxed);
        self.texte = texte.to_owned();
        self.doc = Document::lire(texte);
        let mut anciens: HashMap<String, Vec<markdown::Content>> = HashMap::new();
        for (s, c) in self.sources.drain(..).zip(self.blocs.drain(..)) {
            anciens.entry(s).or_default().push(c);
        }
        for b in &self.doc.blocs {
            let mut s = texte[b.octets.clone()].to_owned();
            // Un bloc de code les montrerait, s'il n'est pas fermé.
            if b.genre != blocs::Genre::Code && !self.doc.definitions.is_empty() && s.contains('[')
            {
                s.push_str("\n\n");
                s.push_str(&self.doc.definitions);
            }
            let c = anciens
                .get_mut(&s)
                .and_then(Vec::pop)
                .unwrap_or_else(|| markdown::Content::parse(&s));
            self.blocs.push(c);
            self.sources.push(s);
        }
    }
}

/// Ce qu'on copie d'un coup. `None` : au curseur de l'éditeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copie {
    Bloc(Option<usize>),
    Section(Option<usize>),
    Document,
}

impl App {
    /// Où va le clavier : l'éditeur, ou l'aperçu quand il est seul.
    pub(super) fn foyer(&self) -> Task<Message> {
        let seul = self.note.markdown
            && self.lecture.is_none()
            && self.config.affichage == Affichage::Lecture;
        operation::focus(if seul { VUE_APERCU } else { EDITEUR })
    }

    fn ordonner(&mut self, o: Ordre) {
        self.ordre_apercu = (self.ordre_apercu.0 + 1, o);
    }

    /// Échap : rend la sélection de l'aperçu. Faux s'il n'y en a pas.
    pub(super) fn effacer_choix(&mut self) -> bool {
        let choisi = self.choix_apercu.take().is_some();
        if choisi {
            self.ordonner(Ordre::Effacer);
        }
        choisi
    }

    pub(super) fn geste_apercu(&mut self, g: Geste) -> Task<Message> {
        match g {
            Geste::Choix(s) => self.choix_apercu = s,
            Geste::Copier => {
                self.menu_apercu = None;
                if let Some(s) = &self.choix_apercu {
                    self.info = Some(t("Sélection copiée").into());
                    return iced::clipboard::write(s.clone());
                }
            }
            Geste::Menu(p, bloc) => {
                self.menu_editeur = None;
                self.menu_apercu = Some((p, bloc));
            }
            Geste::Lien(u) => return self.traiter(Message::Lien(u)),
            Geste::Defiler(y) => {
                return operation::scroll_by(DEFILE_APERCU, AbsoluteOffset { x: 0.0, y });
            }
            Geste::Placer(y) => {
                return operation::scroll_to(DEFILE_APERCU, AbsoluteOffset { x: 0.0, y });
            }
            Geste::Vus(a, b) => self.vus = Some((a, b)),
        }
        Task::none()
    }

    pub(super) fn tout_choisir_apercu(&mut self) {
        self.menu_apercu = None;
        self.ordonner(Ordre::ToutChoisir);
    }

    pub fn menu_apercu(&self) -> Option<(Point, Option<usize>)> {
        self.menu_apercu
    }

    /// Un bloc se copie dans du Markdown et du texte ; un format de données
    /// n'en a pas.
    pub fn a_des_blocs(&self) -> bool {
        matches!(self.langage(), Langage::Markdown | Langage::Texte)
    }

    pub(super) fn copier_partie(&mut self, c: Copie) -> Task<Message> {
        self.menu_apercu = None;
        if self.lecture.as_ref().is_some_and(|l| l.edition.is_none()) {
            self.info = Some(t("Fichier trop gros pour être copié en entier").into());
            return Task::none();
        }
        let (texte, dit) = match self.partie(c) {
            Some((s, d)) if !s.trim().is_empty() => (s, d),
            _ => {
                self.info = Some(t("Rien à copier ici").into());
                return Task::none();
            }
        };
        self.info = Some(dit.into());
        iced::clipboard::write(texte)
    }

    /// Le texte à copier, et ce qu'on en dit.
    pub(super) fn partie(&self, c: Copie) -> Option<(String, &'static str)> {
        let ligne = self.contenu.cursor().position.line;
        // Un bloc désigné dans l'aperçu se compte dans le texte qu'il
        // montre ; au curseur, dans celui de l'éditeur.
        let lu;
        let (texte, doc) = match c {
            Copie::Document => return Some((self.contenu.text(), t("Document copié"))),
            Copie::Bloc(Some(_)) | Copie::Section(Some(_)) => {
                (self.apercu.texte.clone(), &self.apercu.doc)
            }
            _ => {
                let s = self.contenu.text();
                if self.langage() != Langage::Markdown {
                    let p = blocs::paragraphe(&s, ligne)?.to_owned();
                    return Some((p, t("Bloc copié")));
                }
                lu = Document::lire(&s);
                (s, &lu)
            }
        };
        match c {
            Copie::Bloc(i) => {
                let i = i.or_else(|| doc.a_la_ligne(ligne))?;
                Some((doc.copie(&texte, i)?.to_owned(), t("Bloc copié")))
            }
            Copie::Section(i) => {
                let r = doc.section(i.or_else(|| doc.a_la_ligne(ligne))?)?;
                Some((texte[r].to_owned(), t("Section copiée")))
            }
            Copie::Document => None,
        }
    }

    // ---- Plan ----

    /// Change la façon de voir la note. La lecture ouvre le plan dans le
    /// volet ; la quitter rend le volet d'avant, s'il n'a pas été changé
    /// entre-temps.
    pub(super) fn passer_en(&mut self, a: Affichage) {
        let avant = std::mem::replace(&mut self.config.affichage, a);
        let c = &mut self.config;
        match (avant == Affichage::Lecture, a == Affichage::Lecture) {
            (false, true) => {
                self.volet_avant_lecture = Some((c.vue, c.volet));
                (c.vue, c.volet) = (Vue::Plan, true);
            }
            (true, false) => {
                if let Some(v) = self.volet_avant_lecture.take()
                    && (c.vue, c.volet) == (Vue::Plan, true)
                {
                    (c.vue, c.volet) = v;
                }
            }
            _ => {}
        }
    }

    /// Lancé en lecture, le volet montre le plan de la note ; fermé, il le
    /// reste.
    pub(super) fn plan_au_lancement(&mut self) {
        if self.config.affichage == Affichage::Lecture && self.note.markdown {
            self.config.vue = Vue::Plan;
        }
    }

    pub fn voit_plan(&self) -> bool {
        self.config.vue == Vue::Plan && self.config.volet
    }

    /// Le titre de la section où l'on est : celle du curseur, ou en lecture
    /// celle qu'on voit en haut.
    pub fn titre_courant(&self) -> Option<usize> {
        let doc = &self.apercu.doc;
        if self.config.affichage != Affichage::Lecture {
            return doc.titre_a_la_ligne(self.contenu.cursor().position.line);
        }
        let (a, b) = self.vus?;
        // En fin de note, le titre visé ne peut pas monter jusqu'en haut :
        // il reste le courant tant qu'on le voit.
        self.titre_vise
            .filter(|&i| doc.titres.get(i).is_some_and(|t| (a..=b).contains(&t.bloc)))
            .or_else(|| doc.titre_au_bloc(a))
    }

    /// Un clic dans le plan : l'éditeur et l'aperçu y vont tous les deux.
    pub(super) fn aller_titre(&mut self, i: usize) -> Task<Message> {
        let Some(titre) = self.apercu.doc.titres.get(i) else {
            return Task::none();
        };
        let (bloc, ligne) = (titre.bloc, titre.ligne);
        self.bloc = None;
        self.titre_vise = Some(i);
        self.ordonner(Ordre::Montrer(bloc));
        let l = ligne.min(self.contenu.line_count().saturating_sub(1));
        // Une sélection tenue resterait accrochée au curseur déplacé.
        self.placer(l, 0);
        // La vue de l'éditeur ne suit le curseur qu'au dessin suivant : le
        // titre remonte ensuite en haut.
        Task::batch([
            self.foyer(),
            Task::perform(
                async { tokio::time::sleep(std::time::Duration::from_millis(40)).await },
                move |()| Message::TitreEnHaut(l),
            ),
        ])
    }

    pub(super) fn titre_en_haut(&mut self, ligne: usize) {
        let c: Cursor = self.contenu.cursor();
        if c.position != position(ligne, 0) {
            return;
        }
        if let Some(lines) = self.contenu.rangees_au_dessus(ligne)
            && lines > 0
        {
            self.contenu.perform(Action::Scroll { lines });
        }
    }
}
