//! Gestes d'édition hors du widget : menu contextuel et presse-papiers
//! (NOTE.24, MLG-728), chemin sous le curseur (NOTE.25, MLG-729), format
//! automatique (NOTE.26, MLG-730), sélection verticale (NOTE.27, MLG-731).

use std::sync::Arc;

use iced::{Point, Task};

use super::{App, Copie, Message, position};
use crate::langue::{t, tf};
use crate::ui::editeur::{Action, Cursor, Edit, GesteBloc, LineEnding, Motion};
use hyprdesk_note::annuler::Genre;
use hyprdesk_note::chemin;
use hyprdesk_note::colonne::{self, Bloc, Op};
use hyprdesk_note::format::{self, Echec, Raison};
use hyprdesk_note::syntaxe::Langage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sens {
    Haut,
    Bas,
    Gauche,
    Droite,
}

#[derive(Debug, Clone)]
pub enum Commande {
    /// Clic droit dans l'éditeur, au point de la fenêtre.
    Menu(Point),
    FermerMenu,
    Copier,
    Couper,
    Coller,
    Colle(Option<String>),
    ToutSelectionner,
    CopierChemin,
    Reformater,
    /// Un bloc, une section, le document (MLG-741).
    CopierPartie(Copie),
    ToutSelectionnerApercu,
    Bloc(GesteBloc),
    BlocClavier(Sens),
}

/// Ce que le menu sait faire du format courant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chemin {
    Json,
    Xpath,
}

pub fn chemin_de(l: Langage) -> Option<Chemin> {
    match l {
        Langage::Json | Langage::Yaml => Some(Chemin::Json),
        Langage::Xml => Some(Chemin::Xpath),
        _ => None,
    }
}

pub fn formatable(l: Langage) -> bool {
    matches!(l, Langage::Json | Langage::Xml)
}

impl App {
    pub(super) fn commande(&mut self, c: Commande) -> Task<Message> {
        if !matches!(c, Commande::Menu(_) | Commande::Colle(_)) {
            self.menu_editeur = None;
            self.menu_apercu = None;
        }
        match c {
            Commande::Menu(p) => self.menu_editeur = Some(p),
            Commande::FermerMenu => {}
            Commande::Copier => return self.copier(false),
            Commande::Couper => return self.copier(true),
            Commande::Coller => {
                self.menu_editeur = None;
                return iced::clipboard::read().map(|s| Message::Commande(Commande::Colle(s)));
            }
            Commande::Colle(Some(s)) => {
                return self.traiter(Message::Edition(Action::Edit(Edit::Paste(Arc::new(s)))));
            }
            Commande::Colle(None) => {}
            Commande::ToutSelectionner => {
                self.bloc = None;
                self.contenu.perform(Action::SelectAll);
            }
            Commande::CopierChemin => return self.copier_chemin(),
            Commande::Reformater => return self.reformater(),
            Commande::CopierPartie(c) => return self.copier_partie(c),
            Commande::ToutSelectionnerApercu => self.tout_choisir_apercu(),
            Commande::Bloc(g) => self.geste_bloc(g),
            Commande::BlocClavier(s) => self.bloc_clavier(s),
        }
        Task::none()
    }

    /// Y a-t-il quelque chose à couper ou copier ?
    pub fn selection_non_vide(&self) -> bool {
        match &self.bloc {
            Some(b) => !b.vide(),
            None => self.contenu.selection().is_some_and(|s| !s.is_empty()),
        }
    }

    fn copier(&mut self, couper: bool) -> Task<Message> {
        let texte = match self.bloc {
            Some(b) => {
                let lignes = self.lignes(*b.lignes().start(), b.hauteur());
                colonne::copier(&lignes, &b)
            }
            None => self.contenu.selection().unwrap_or_default(),
        };
        if texte.is_empty() && !self.selection_non_vide() {
            return Task::none();
        }
        let ecrire = iced::clipboard::write(texte);
        if !couper || self.lecture.is_some() {
            return ecrire;
        }
        let couper = match self.bloc {
            Some(b) => self.appliquer_bloc(b, Op::Supprimer),
            None => {
                self.noter(Genre::Autre);
                self.contenu.perform(Action::Edit(Edit::Delete));
                self.touchee()
            }
        };
        Task::batch([ecrire, couper])
    }

    /// Les lignes `n` lignes à partir de `premiere`, dans le document.
    fn lignes(&self, premiere: usize, n: usize) -> Vec<String> {
        (premiere..premiere + n)
            .map_while(|i| self.contenu.line(i).map(|l| l.text.into_owned()))
            .collect()
    }

    /// Octet du document où est le curseur (fins de ligne comprises, comme
    /// `Content::text`).
    fn octet_curseur(&self) -> usize {
        let p = self.contenu.cursor().position;
        let mut o = 0;
        for i in 0..p.line {
            let Some(l) = self.contenu.line(i) else {
                break;
            };
            o += l.text.len();
            o += if l.ending == LineEnding::None {
                LineEnding::default().as_str().len()
            } else {
                l.ending.as_str().len()
            };
        }
        o + p.column
    }

    fn copier_chemin(&mut self) -> Task<Message> {
        let texte = self.contenu.text();
        let p = self.contenu.cursor().position;
        let chemin = match chemin_de(self.langage()) {
            Some(Chemin::Json) if self.langage() == Langage::Yaml => {
                let col = self
                    .contenu
                    .line(p.line)
                    .map_or(0, |l| colonne::colonne(&l.text, p.column));
                Some(chemin::chemin_json(&chemin::yaml(&texte, p.line, col)))
            }
            Some(Chemin::Json) => Some(chemin::chemin_json(&chemin::json(
                &texte,
                self.octet_curseur(),
            ))),
            Some(Chemin::Xpath) => chemin::xpath(&texte, self.octet_curseur()),
            None => None,
        };
        match chemin {
            Some(c) => {
                self.info = Some(tf("Copié : {}", &[&c]));
                iced::clipboard::write(c)
            }
            None => {
                self.info = Some(t("Aucun élément sous le curseur").into());
                Task::none()
            }
        }
    }

    fn reformater(&mut self) -> Task<Message> {
        let langage = self.langage();
        if !formatable(langage) || self.lecture.is_some() {
            return Task::none();
        }
        self.bloc = None;
        let selection = self.contenu.selection().filter(|s| !s.is_empty());
        let source = selection.clone().unwrap_or_else(|| self.contenu.text());
        let resultat = match langage {
            Langage::Json => format::json(&source),
            _ => format::xml(&source),
        };
        let mis = match resultat {
            Ok(s) => s,
            Err(e) => {
                self.info = Some(echec(&e));
                return Task::none();
            }
        };
        if mis == source {
            self.info = Some(t("Déjà en forme").into());
            return Task::none();
        }
        let ligne = self.contenu.cursor().position.line;
        self.noter(Genre::Autre);
        if selection.is_none() {
            self.contenu.perform(Action::SelectAll);
        }
        self.contenu
            .perform(Action::Edit(Edit::Paste(Arc::new(mis))));
        if selection.is_none() {
            let l = ligne.min(self.contenu.line_count().saturating_sub(1));
            self.contenu.move_to(Cursor {
                position: position(l, 0),
                selection: None,
            });
        }
        let tache = self.touchee();
        self.info = Some(t("Mis en forme").into());
        tache
    }

    /// Le curseur ordinaire en (ligne, octet), sans sélection.
    pub(super) fn placer(&mut self, ligne: usize, octet: usize) {
        if self.contenu.selection().is_some_and(|s| !s.is_empty()) {
            self.contenu.perform(Action::Move(Motion::Left));
        }
        self.contenu.move_to(Cursor {
            position: position(ligne, octet),
            selection: None,
        });
    }

    /// Met le curseur ordinaire sur la tête du bloc : la vue la suit.
    fn suivre_bloc(&mut self) {
        if let Some(b) = self.bloc {
            let (l, c) = b.tete;
            let o = self
                .contenu
                .line(l)
                .map_or(0, |x| colonne::octet(&x.text, c));
            self.placer(l, o);
        }
    }

    fn geste_bloc(&mut self, g: GesteBloc) {
        match g {
            GesteBloc::Debut(l, c) => self.bloc = Some(Bloc::en(l, c)),
            GesteBloc::Etendre(l, c) => {
                let b = self.bloc.get_or_insert(Bloc::en(l, c));
                b.tete = (l, c);
            }
        }
        self.suivre_bloc();
    }

    fn bloc_clavier(&mut self, s: Sens) {
        let b = *self.bloc.get_or_insert_with(|| {
            let p = self.contenu.cursor().position;
            let c = self
                .contenu
                .line(p.line)
                .map_or(0, |l| colonne::colonne(&l.text, p.column));
            Bloc::en(p.line, c)
        });
        let derniere = self.contenu.line_count().saturating_sub(1);
        let (l, c) = b.tete;
        let tete = match s {
            Sens::Haut => (l.saturating_sub(1), c),
            Sens::Bas => ((l + 1).min(derniere), c),
            Sens::Gauche => (l, c.saturating_sub(1)),
            Sens::Droite => (l, c + 1),
        };
        self.bloc = Some(Bloc { tete, ..b });
        self.suivre_bloc();
    }

    /// Une modification venue du widget, bloc tenu : sur chaque ligne.
    /// `None` : ce n'est pas l'affaire du bloc, il est quitté.
    pub(super) fn edition_bloc(&mut self, e: &Edit) -> Option<Task<Message>> {
        let b = self.bloc?;
        let op = match e {
            Edit::Insert(c) => Op::Inserer(c.to_string()),
            Edit::Paste(s) => Op::Coller(s.to_string()),
            Edit::Backspace => Op::Effacer,
            Edit::Delete => Op::Supprimer,
            _ => {
                self.bloc = None;
                return None;
            }
        };
        Some(self.appliquer_bloc(b, op))
    }

    fn appliquer_bloc(&mut self, b: Bloc, op: Op) -> Task<Message> {
        let genre = match op {
            Op::Inserer(_) => Genre::Frappe,
            Op::Effacer | Op::Supprimer => Genre::Effacement,
            Op::Coller(_) => Genre::Autre,
        };
        let premiere = *b.lignes().start();
        let lignes = self.lignes(premiere, colonne::portee(&b, &op));
        if lignes.is_empty() {
            self.bloc = None;
            return Task::none();
        }
        let r = colonne::appliquer(&lignes, &b, &op);
        if r.lignes == lignes {
            self.bloc = r.bloc;
            return Task::none();
        }
        self.noter(genre);
        let fin = premiere + lignes.len() - 1;
        let fin_octet = lignes.last().map_or(0, String::len);
        let saut = self
            .contenu
            .line(premiere)
            .map(|l| l.ending)
            .filter(|e| *e != LineEnding::None)
            .unwrap_or_default();
        self.contenu.move_to(Cursor {
            position: position(fin, fin_octet),
            selection: Some(position(premiere, 0)),
        });
        self.contenu.perform(Action::Edit(Edit::Paste(Arc::new(
            r.lignes.join(saut.as_str()),
        ))));
        let (l, c) = r.curseur;
        let o = self
            .contenu
            .line(l)
            .map_or(0, |x| colonne::octet(&x.text, c));
        self.contenu.move_to(Cursor {
            position: position(l, o),
            selection: None,
        });
        self.bloc = r.bloc;
        self.touchee()
    }
}

fn echec(e: &Echec) -> String {
    let raison = match &e.raison {
        Raison::Json(m) => m.clone(),
        Raison::ChaineOuverte => t("chaîne non fermée").into(),
        Raison::FermetureEnTrop => t("fermeture en trop").into(),
        Raison::BaliseCroisee { attendue, trouvee } => {
            tf("</{}> attendue, </{}> trouvée", &[attendue, trouvee])
        }
        Raison::NonFerme(n) => tf("« {} » jamais fermé", &[n]),
    };
    tf("Pas de mise en forme, ligne {} : {}", &[&e.ligne, &raison])
}
