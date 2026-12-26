//! État et mises à jour de la fenêtre HyprDisk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use hyprdesk_disk::analyse::{Analyse, CATEGORIES, Mesure, Poids, Suivi};
use hyprdesk_disk::geste;
use hyprdesk_disk::graphe::{ANNEAUX_MAX, Forme};
use hyprdesk_disk::lieux::{self, Lieu};
use hyprdesk_i18n::tr;
use hyprdesk_partitions::panneau::{self, Cible as Volume, Panneau, Suite};
use hyprdesk_preview::dirstats::Arbre;
use hyprdesk_theme_client::{Palette, ThemeClient};
use iced::futures::{SinkExt, Stream};
use iced::widget::operation;
use iced::{Subscription, Task, Theme, stream};

use crate::etat::{self, Etat, tilde};
use crate::portail;
use crate::ui::style::Design;

/// Le champ du dossier.
pub const CHAMP: &str = "dossier";
/// Lignes montrées au plus dans chaque liste.
pub const LIGNES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Onglet {
    #[default]
    Dossiers,
    Fichiers,
}

/// Ce qu'un clic met à la corbeille.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cible {
    pub chemin: PathBuf,
    pub dossier: bool,
}

/// Le résultat d'un parcours, pris une fois par la fenêtre.
type Resultat = Arc<Mutex<Option<Result<Option<Analyse>, String>>>>;

#[derive(Debug, Clone)]
pub enum Message {
    Palette(Box<Palette>),
    Lieux(Vec<Lieu>),
    Saisie(String),
    Valider,
    Choisir,
    Choisi(Result<Option<PathBuf>, String>),
    /// Montre ce dossier : sans relecture s'il est déjà analysé.
    Analyser(PathBuf),
    Rafraichir,
    Arreter,
    /// L'avancement est à redessiner.
    Battement,
    Fini(u64, Resultat),
    Entrer(u32),
    /// Les noms cliqués dans le graphique, depuis le dossier montré.
    Suivre(Vec<String>),
    Remonter,
    Forme(Forme),
    Mesure(Mesure),
    Onglet(Onglet),
    /// Ne montrer que les gros fichiers de ce type, ou tous à nouveau.
    Genre(u8),
    Ouvrir(PathBuf),
    /// Premier clic sur « Corbeille… » ; le second confirme.
    Demander(Cible),
    Annuler,
    Confirmer,
    Jete(Cible, Result<(), String>),
    FermerNote,
    ViserChamp,
    /// Les partitions, sur le volume montré ; ou retour à l'analyse.
    Partitions,
    Panneau(panneau::Message),
    Echap,
    Fermer,
}

/// Un parcours en cours.
pub struct Parcours {
    n: u64,
    pub racine: PathBuf,
    pub suivi: Arc<Suivi>,
    /// Place occupée du volume, quand la racine en est un : de quoi situer
    /// l'avancement.
    pub attendu: Option<u64>,
    /// Le dossier à montrer à la fin.
    vers: PathBuf,
}

impl Drop for Parcours {
    fn drop(&mut self) {
        self.suivi.annuler();
    }
}

pub struct LigneDossier {
    pub id: u32,
    pub nom: String,
    pub chemin: PathBuf,
    pub taille: u64,
    pub jetable: bool,
}

pub struct LigneFichier {
    pub nom: String,
    pub chemin: PathBuf,
    /// Son dossier, depuis celui qui est montré.
    pub ou: String,
    pub genre: u8,
    pub taille: u64,
    pub jetable: bool,
}

/// Le dossier montré, calculé une fois par changement.
pub struct Vue {
    pub id: u32,
    pub chemin: PathBuf,
    pub total: Poids,
    pub arbre: Arc<Arbre>,
    pub types: [Poids; CATEGORIES.len()],
    pub dossiers: Vec<LigneDossier>,
    /// Les sous-dossiers au-delà de [`LIGNES`] : nombre et taille.
    pub autres: (usize, u64),
    pub fichiers: Vec<LigneFichier>,
}

pub struct App {
    pub design: Design,
    pub maison: PathBuf,
    pub lieux: Vec<Lieu>,
    pub saisie: String,
    pub analyse: Option<Analyse>,
    pub vue: Option<Vue>,
    pub parcours: Option<Parcours>,
    n: u64,
    pub forme: Forme,
    pub mesure: Mesure,
    pub onglet: Onglet,
    pub genre: Option<u8>,
    pub confirmer: Option<Cible>,
    /// Ce qui part à la corbeille en ce moment.
    pub en_cours: Option<Cible>,
    pub note: Option<Result<String, String>>,
    /// Le panneau des partitions, à la place de l'analyse.
    pub partitions: Option<Panneau>,
}

impl App {
    pub fn ouvrir(dossier: PathBuf, mesure: Option<Mesure>) -> (Self, Task<Message>) {
        let palette = ThemeClient::new().palette().ok();
        let mut app = Self::new(Design::new(palette.as_ref()), etat::maison(), etat::lire());
        if let Some(m) = mesure {
            app.mesure = m;
        }
        let t = app.montrer(dossier);
        (app, Task::batch([t, relire_lieux(etat::maison())]))
    }

    fn new(design: Design, maison: PathBuf, e: Etat) -> Self {
        Self {
            design,
            maison,
            lieux: Vec::new(),
            saisie: String::new(),
            analyse: None,
            vue: None,
            parcours: None,
            n: 0,
            forme: if e.carte {
                Forme::Carte
            } else {
                Forme::Anneaux
            },
            mesure: if e.apparente {
                Mesure::Apparente
            } else {
                Mesure::Disque
            },
            onglet: Onglet::default(),
            genre: None,
            confirmer: None,
            en_cours: None,
            note: None,
            partitions: None,
        }
    }

    pub fn titre(&self) -> String {
        match &self.vue {
            Some(v) => format!("HyprDisk · {}", tilde(&v.chemin, &self.maison)),
            None => "HyprDisk".into(),
        }
    }

    pub fn theme(&self) -> Theme {
        self.design.theme()
    }

    fn retenir(&self) {
        let e = Etat {
            carte: self.forme == Forme::Carte,
            apparente: self.mesure == Mesure::Apparente,
        };
        if let Err(e) = etat::ecrire(&e) {
            eprintln!("hyprdisk : {e}");
        }
    }

    /// Montre `dossier` : tout de suite s'il est dans l'analyse, sinon après
    /// un parcours.
    fn montrer(&mut self, dossier: PathBuf) -> Task<Message> {
        if let Some(i) = self.analyse.as_ref().and_then(|a| a.trouver(&dossier)) {
            self.parcours = None;
            self.entrer(i);
            return Task::none();
        }
        self.parcourir(dossier.clone(), dossier)
    }

    fn parcourir(&mut self, racine: PathBuf, vers: PathBuf) -> Task<Message> {
        self.n += 1;
        let n = self.n;
        self.note = None;
        self.confirmer = None;
        self.saisie = tilde(&vers, &self.maison);
        let suivi = Arc::new(Suivi::default());
        self.parcours = Some(Parcours {
            n,
            racine: racine.clone(),
            suivi: suivi.clone(),
            attendu: None,
            vers,
        });
        self.situer();
        Task::perform(
            async move {
                let r = tokio::task::spawn_blocking(move || Analyse::parcourir(&racine, &suivi))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.to_string()));
                Arc::new(Mutex::new(Some(r)))
            },
            move |r| Message::Fini(n, r),
        )
    }

    /// La place à parcourir, connue seulement pour un volume entier.
    fn situer(&mut self) {
        if let Some(p) = &mut self.parcours {
            p.attendu = self
                .lieux
                .iter()
                .find(|l| l.chemin == p.racine && l.chemin != self.maison)
                .and_then(|l| l.espace)
                .map(|e| e.occupe);
        }
    }

    fn entrer(&mut self, i: u32) {
        self.confirmer = None;
        self.note = None;
        self.calculer(i);
        if let Some(v) = &self.vue {
            self.saisie = tilde(&v.chemin, &self.maison);
        }
    }

    /// Refait la vue du dossier `i`.
    fn calculer(&mut self, i: u32) {
        let Some(a) = &self.analyse else {
            self.vue = None;
            return;
        };
        let m = self.mesure;
        let chemin = a.chemin(i);
        let enfants: Vec<u32> = a
            .enfants(i, m)
            .into_iter()
            .filter(|&e| a.dossier(e).total.taille(m) > 0)
            .collect();
        let (montres, reste) = enfants.split_at(enfants.len().min(LIGNES));
        let dossiers = montres
            .iter()
            .map(|&e| {
                let d = a.dossier(e);
                let chemin = chemin.join(&*d.nom);
                LigneDossier {
                    id: e,
                    nom: d.nom.to_string_lossy().into_owned(),
                    jetable: geste::jetable(&chemin, &self.maison),
                    chemin,
                    taille: d.total.taille(m),
                }
            })
            .collect();
        let fichiers = a
            .gros(i, self.genre, m, LIGNES)
            .into_iter()
            .map(|f| {
                let complet = a.chemin_fichier(f);
                let ou = complet
                    .parent()
                    .and_then(|p| p.strip_prefix(&chemin).ok())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                LigneFichier {
                    nom: f.nom.to_string_lossy().into_owned(),
                    jetable: geste::jetable(&complet, &self.maison),
                    chemin: complet,
                    ou,
                    genre: f.genre,
                    taille: f.taille(m),
                }
            })
            .collect();
        self.vue = Some(Vue {
            id: i,
            total: a.dossier(i).total,
            arbre: Arc::new(a.arbre(i, ANNEAUX_MAX, m)),
            types: a.types(i),
            dossiers,
            autres: (
                reste.len(),
                reste.iter().map(|&e| a.dossier(e).total.taille(m)).sum(),
            ),
            fichiers,
            chemin,
        });
    }

    fn recalculer(&mut self) {
        if let Some(i) = self.vue.as_ref().map(|v| v.id) {
            self.calculer(i);
        }
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Palette(p) => self.design = Design::new(Some(&p)),
            Message::Lieux(l) => {
                self.lieux = l;
                self.situer();
            }
            Message::Saisie(s) => self.saisie = s,
            Message::Valider => {
                return match etat::chemin_saisi(&self.saisie, &self.maison)
                    .and_then(|p| std::fs::canonicalize(p).ok())
                    .filter(|p| p.is_dir())
                {
                    Some(p) => self.montrer(p),
                    None => {
                        self.note = Some(Err(tr!(
                            "Dossier introuvable : {p}",
                            p = self.saisie.clone()
                        )));
                        Task::none()
                    }
                };
            }
            Message::Choisir => {
                let depart = self
                    .vue
                    .as_ref()
                    .map_or_else(|| self.maison.clone(), |v| v.chemin.clone());
                return Task::perform(
                    portail::choisir(tr("Dossier à analyser").to_string(), depart),
                    Message::Choisi,
                );
            }
            Message::Choisi(Ok(Some(p))) => return self.montrer(p),
            Message::Choisi(Ok(None)) => {}
            Message::Choisi(Err(e)) => {
                eprintln!("hyprdisk : {e}");
                self.note = Some(Err(tr(
                    "Sélecteur de dossiers indisponible : écrivez le chemin dans le champ.",
                )
                .to_string()));
            }
            Message::Analyser(p) => {
                self.fermer_partitions();
                return self.montrer(p);
            }
            Message::Rafraichir => {
                if let (Some(a), Some(v)) = (&self.analyse, &self.vue) {
                    let (racine, vers) = (a.racine().to_path_buf(), v.chemin.clone());
                    return Task::batch([
                        self.parcourir(racine, vers),
                        relire_lieux(self.maison.clone()),
                    ]);
                }
            }
            Message::Arreter => {
                self.parcours = None;
                if let Some(v) = &self.vue {
                    self.saisie = tilde(&v.chemin, &self.maison);
                }
            }
            Message::Battement => {}
            Message::Fini(n, r) => {
                if self.parcours.as_ref().is_none_or(|p| p.n != n) {
                    return Task::none();
                }
                let Some(p) = self.parcours.take() else {
                    return Task::none();
                };
                match r.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    Some(Ok(Some(a))) => {
                        // Le dossier montré a pu disparaître : le plus proche.
                        let i = p.vers.ancestors().find_map(|d| a.trouver(d)).unwrap_or(0);
                        self.analyse = Some(a);
                        self.entrer(i);
                    }
                    Some(Err(e)) => {
                        self.note = Some(Err(tr!(
                            "Lecture impossible de {p} : {e}",
                            p = tilde(&p.racine, &self.maison),
                            e = e
                        )));
                    }
                    Some(Ok(None)) | None => {}
                }
            }
            Message::Entrer(i) => self.entrer(i),
            Message::Suivre(noms) => {
                if let (Some(a), Some(v)) = (&self.analyse, &self.vue)
                    && let Some(i) = a.suivre(v.id, &noms, self.mesure)
                {
                    self.entrer(i);
                }
            }
            Message::Remonter => {
                if let (Some(a), Some(v)) = (&self.analyse, &self.vue)
                    && let Some(i) = a.parent(v.id)
                {
                    self.entrer(i);
                }
            }
            Message::Forme(f) => {
                self.forme = f;
                self.retenir();
            }
            Message::Mesure(m) => {
                self.mesure = m;
                self.recalculer();
                self.retenir();
            }
            Message::Onglet(o) => {
                self.onglet = o;
                self.confirmer = None;
            }
            Message::Genre(g) => {
                self.genre = (self.genre != Some(g)).then_some(g);
                self.onglet = Onglet::Fichiers;
                self.confirmer = None;
                self.recalculer();
            }
            Message::Ouvrir(p) => {
                if let Err(e) = ouvrir_avec_le_bureau(&p) {
                    self.note = Some(Err(format!("xdg-open : {e}")));
                }
            }
            Message::Demander(c) => {
                self.note = None;
                self.confirmer = Some(c);
            }
            Message::Annuler => self.confirmer = None,
            Message::Confirmer => {
                let Some(c) = self.confirmer.take() else {
                    return Task::none();
                };
                // Revérifié au moment du geste : le disque a pu changer.
                if self.en_cours.is_some() || !geste::jetable(&c.chemin, &self.maison) {
                    return Task::none();
                }
                self.en_cours = Some(c.clone());
                return Task::perform(
                    async move {
                        let p = c.chemin.clone();
                        let r = tokio::task::spawn_blocking(move || trash::delete(&p))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()));
                        (c, r)
                    },
                    |(c, r)| Message::Jete(c, r),
                );
            }
            Message::Jete(c, r) => {
                self.en_cours = None;
                let nom = c
                    .chemin
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match r {
                    Ok(()) => {
                        self.enlever(&c);
                        self.note = Some(Ok(tr!(
                            "« {nom} » est à la corbeille : la place revient quand elle est vidée.",
                            nom = nom
                        )));
                    }
                    Err(e) => {
                        self.note = Some(Err(tr!(
                            "« {nom} » n'a pas pu aller à la corbeille : {e}",
                            nom = nom,
                            e = e
                        )));
                    }
                }
            }
            Message::FermerNote => self.note = None,
            Message::ViserChamp => {
                return Task::batch([operation::focus(CHAMP), operation::select_all(CHAMP)]);
            }
            Message::Partitions => {
                if self.partitions.is_some() {
                    self.fermer_partitions();
                } else {
                    let volume = self
                        .lieu_courant()
                        .map(|l| Volume::Montage(l.to_path_buf()));
                    let (p, t) = Panneau::ouvrir(volume, None);
                    self.partitions = Some(p);
                    return t.map(Message::Panneau);
                }
            }
            Message::Panneau(m) => {
                if let Some(p) = &mut self.partitions {
                    let (suite, t) = p.update(m);
                    let t = t.map(Message::Panneau);
                    return match suite {
                        Suite::Change => Task::batch([t, relire_lieux(self.maison.clone())]),
                        Suite::Rien => t,
                    };
                }
            }
            Message::Echap if self.partitions.is_some() => {
                if !self.partitions.as_mut().is_some_and(Panneau::reculer) {
                    self.fermer_partitions();
                }
            }
            Message::Echap => {
                if self.confirmer.take().is_none() {
                    self.note = None;
                }
            }
            // Un formatage en cours se finit fenêtre ouverte.
            Message::Fermer if self.partitions.as_ref().is_some_and(Panneau::occupe) => {}
            Message::Fermer => {
                self.parcours = None;
                return iced::exit();
            }
        }
        Task::none()
    }

    fn fermer_partitions(&mut self) {
        if !self.partitions.as_ref().is_some_and(Panneau::occupe) {
            self.partitions = None;
        }
    }

    /// Le lieu que montre la fenêtre : le volume ou le dossier le plus
    /// proche.
    pub fn lieu_courant(&self) -> Option<&Path> {
        let chemin = match (&self.parcours, &self.vue) {
            (Some(p), _) => &p.racine,
            (None, Some(v)) => &v.chemin,
            (None, None) => return None,
        };
        self.lieux
            .iter()
            .map(|l| l.chemin.as_path())
            .filter(|l| chemin.starts_with(l))
            .max_by_key(|l| l.as_os_str().len())
    }

    /// Retire de l'analyse ce qui est parti, et remonte si l'on y était.
    fn enlever(&mut self, c: &Cible) {
        let Some(a) = &mut self.analyse else { return };
        if c.dossier {
            if let Some(i) = a.trouver(&c.chemin) {
                a.retirer(i);
            }
        } else {
            a.retirer_fichier(&c.chemin);
        }
        let i = self
            .vue
            .as_ref()
            .and_then(|v| v.chemin.ancestors().find_map(|d| a.trouver(d)))
            .unwrap_or(0);
        if self.vue.as_ref().is_some_and(|v| v.id == i) {
            self.calculer(i);
        } else {
            self.entrer(i);
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut v = vec![
            Subscription::run(palette),
            iced::window::close_requests().map(|_| Message::Fermer),
            iced::event::listen_with(clavier),
        ];
        if self.parcours.is_some() {
            v.push(
                iced::time::every(std::time::Duration::from_millis(150))
                    .map(|_| Message::Battement),
            );
        }
        if self.partitions.is_some() {
            v.push(Panneau::subscription().map(Message::Panneau));
        }
        Subscription::batch(v)
    }
}

fn clavier(e: iced::Event, statut: iced::event::Status, _: iced::window::Id) -> Option<Message> {
    use iced::keyboard::{Event, Key, key::Named};
    let iced::Event::Keyboard(Event::KeyPressed { key, modifiers, .. }) = e else {
        return None;
    };
    let libre = statut == iced::event::Status::Ignored;
    match key.as_ref() {
        Key::Named(Named::Escape) => Some(Message::Echap),
        Key::Named(Named::F5) => Some(Message::Rafraichir),
        Key::Character("r") if modifiers.command() => Some(Message::Rafraichir),
        Key::Character("l") if modifiers.command() => Some(Message::ViserChamp),
        Key::Named(Named::ArrowUp) if modifiers.alt() => Some(Message::Remonter),
        Key::Named(Named::Backspace) if libre => Some(Message::Remonter),
        _ => None,
    }
}

fn relire_lieux(maison: PathBuf) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || lieux::lire(&maison))
                .await
                .unwrap_or_default()
        },
        Message::Lieux,
    )
}

/// Ouvre un dossier dans le gestionnaire de fichiers du bureau.
fn ouvrir_avec_le_bureau(p: &Path) -> std::io::Result<()> {
    let mut enfant = std::process::Command::new("xdg-open")
        .arg(p)
        .stdin(std::process::Stdio::null())
        .spawn()?;
    // Attendu à part : pas de processus zombie.
    std::thread::spawn(move || enfant.wait());
    Ok(())
}

/// Suit la palette publiée par le moteur de thème.
fn palette() -> impl Stream<Item = Message> {
    stream::channel(4, async |mut out| {
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _veilleur = ThemeClient::new().subscribe(move |p| {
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

    /// Une fenêtre sur `moi/` : `films/` (2 Mio, 1 Mio), `notes/`.
    fn app() -> (tempfile::TempDir, App) {
        let t = tempfile::tempdir().unwrap();
        let moi = t.path().join("moi");
        for d in ["films/vieux", "notes"] {
            std::fs::create_dir_all(moi.join(d)).unwrap();
        }
        std::fs::write(moi.join("films/a.mkv"), vec![1u8; 2 << 20]).unwrap();
        std::fs::write(moi.join("films/vieux/b.zip"), vec![1u8; 1 << 20]).unwrap();
        std::fs::write(moi.join("notes/n.md"), vec![1u8; 9000]).unwrap();
        let e = Etat {
            apparente: true,
            ..Default::default()
        };
        let mut a = App::new(Design::new(None), moi.clone(), e);
        let _ = a.montrer(moi.clone());
        fini(&mut a, &moi);
        (t, a)
    }

    /// Le parcours lancé se termine.
    fn fini(a: &mut App, racine: &Path) {
        let r = Analyse::parcourir(racine, &Suivi::default()).map_err(|e| e.to_string());
        let _ = a.update(Message::Fini(a.n, Arc::new(Mutex::new(Some(r)))));
    }

    fn noms(a: &App) -> Vec<&str> {
        let v = a.vue.as_ref().unwrap();
        v.dossiers.iter().map(|d| d.nom.as_str()).collect()
    }

    /// Entrer et remonter ne relisent pas le disque.
    #[test]
    fn navigation_sans_relecture() {
        let (_t, mut a) = app();
        assert!(a.parcours.is_none());
        assert_eq!(noms(&a), ["films", "notes"]);
        assert_eq!(a.saisie, "~");
        let _ = a.update(Message::Suivre(vec!["films".into(), "vieux".into()]));
        assert_eq!(a.saisie, "~/films/vieux");
        let _ = a.update(Message::Remonter);
        assert_eq!(noms(&a), ["vieux"]);
        let _ = a.update(Message::Analyser(a.maison.join("notes")));
        assert_eq!(a.saisie, "~/notes");
        assert!(a.parcours.is_none());
        let _ = a.update(Message::Remonter);
        let _ = a.update(Message::Remonter);
        assert_eq!(a.vue.as_ref().unwrap().id, 0, "la racine n'a pas de parent");
    }

    /// Rafraîchir revient au dossier montré, ou au plus proche s'il a disparu.
    #[test]
    fn rafraichir_garde_la_place() {
        let (_t, mut a) = app();
        let moi = a.maison.clone();
        let _ = a.update(Message::Analyser(moi.join("films/vieux")));
        let _ = a.update(Message::Rafraichir);
        assert!(a.vue.is_some(), "l'ancien chiffre reste montré");
        fini(&mut a, &moi);
        assert_eq!(a.saisie, "~/films/vieux");
        std::fs::remove_dir_all(moi.join("films/vieux")).unwrap();
        let _ = a.update(Message::Rafraichir);
        fini(&mut a, &moi);
        assert_eq!(a.saisie, "~/films");
    }

    /// Un parcours remplacé ou arrêté ne change plus rien.
    #[test]
    fn resultat_perime_ignore() {
        let (t, mut a) = app();
        let _ = a.update(Message::Analyser(t.path().into()));
        let (n, suivi) = {
            let p = a.parcours.as_ref().unwrap();
            (p.n, p.suivi.clone())
        };
        let _ = a.update(Message::Arreter);
        assert!(suivi.annule());
        assert_eq!(a.saisie, "~");
        let r = Analyse::parcourir(t.path(), &Suivi::default()).map_err(|e| e.to_string());
        let _ = a.update(Message::Fini(n, Arc::new(Mutex::new(Some(r)))));
        assert_eq!(noms(&a), ["films", "notes"]);
    }

    #[test]
    fn gros_fichiers_par_type() {
        let (_t, mut a) = app();
        let f = |a: &App| -> Vec<String> {
            let v = a.vue.as_ref().unwrap();
            v.fichiers.iter().map(|f| f.nom.clone()).collect()
        };
        assert_eq!(f(&a), ["a.mkv", "b.zip"]);
        let archives = CATEGORIES
            .iter()
            .position(|c| c.label() == "Archives")
            .unwrap() as u8;
        let _ = a.update(Message::Genre(archives));
        assert_eq!(a.onglet, Onglet::Fichiers);
        assert_eq!(f(&a), ["b.zip"]);
        assert_eq!(a.vue.as_ref().unwrap().fichiers[0].ou, "films/vieux");
        let _ = a.update(Message::Genre(archives));
        assert_eq!(f(&a).len(), 2);
    }

    /// La corbeille demande deux clics, et les chiffres suivent.
    #[test]
    fn corbeille_confirmee() {
        let (_t, mut a) = app();
        let films = Cible {
            chemin: a.maison.join("films"),
            dossier: true,
        };
        assert!(a.vue.as_ref().unwrap().dossiers[0].jetable);
        let _ = a.update(Message::Confirmer);
        assert!(a.en_cours.is_none(), "rien sans demande");
        let _ = a.update(Message::Demander(films.clone()));
        let _ = a.update(Message::Echap);
        assert!(a.confirmer.is_none());
        let _ = a.update(Message::Demander(films.clone()));
        // La tâche rendue n'est pas exécutée : rien ne part vraiment.
        let _ = a.update(Message::Confirmer);
        assert_eq!(a.en_cours, Some(films.clone()));
        let _ = a.update(Message::Analyser(films.chemin.join("vieux")));
        let _ = a.update(Message::Jete(films.clone(), Err("plein".into())));
        assert!(matches!(a.note, Some(Err(_))));
        assert_eq!(a.saisie, "~/films/vieux");
        let _ = a.update(Message::Jete(films, Ok(())));
        assert_eq!(noms(&a), ["notes"]);
        assert_eq!(a.saisie, "~");
        assert!(a.vue.as_ref().unwrap().fichiers.is_empty());
    }

    #[test]
    fn dossier_saisi_introuvable() {
        let (_t, mut a) = app();
        let _ = a.update(Message::Saisie("/absent/ici".into()));
        let _ = a.update(Message::Valider);
        assert!(matches!(a.note, Some(Err(_))));
        assert!(a.parcours.is_none());
    }
}
