//! État et mises à jour de la fenêtre HyprPerf.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyprdesk_perfmon::applications::{self, Detail, Fenetre};
use hyprdesk_perfmon::cgroup::{self, Noeud, Prereglage, Propriete};
use hyprdesk_perfmon::conseil::{self, Reponse};
use hyprdesk_perfmon::coupables::{self, Groupe};
use hyprdesk_perfmon::format;
use hyprdesk_perfmon::historique::Anneau;
use hyprdesk_perfmon::natif;
use hyprdesk_perfmon::processus::{self, Proc, Signal};
use hyprdesk_perfmon::psi::Ressource;
use hyprdesk_perfmon::regles::Config;
use hyprdesk_perfmon::systeme::{self, Releve};
use hyprdesk_theme_client::{Palette, ThemeClient};
use iced::futures::{SinkExt, Stream};
use iced::{Element, Subscription, Task, Theme, stream};

use crate::colonnes::{Largeurs, Saisie};
use crate::langue::t;
use crate::ui::style::Design;

/// Points gardés par courbe (deux minutes à une mesure par seconde).
pub const POINTS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Onglet {
    Performances,
    Processus,
    Groupes,
    Regles,
}

impl Onglet {
    pub const TOUS: [Onglet; 4] = [
        Onglet::Performances,
        Onglet::Processus,
        Onglet::Groupes,
        Onglet::Regles,
    ];

    pub fn titre(self) -> &'static str {
        match self {
            Onglet::Performances => t("Performances"),
            Onglet::Processus => t("Processus"),
            Onglet::Groupes => t("Groupes"),
            Onglet::Regles => t("Règles"),
        }
    }

    pub fn lire(s: &str) -> Option<Self> {
        Some(match s {
            "performances" | "performance" | "perf" => Onglet::Performances,
            "processus" | "processes" | "tasks" | "taches" => Onglet::Processus,
            "groupes" | "groups" | "cgroups" => Onglet::Groupes,
            "regles" | "règles" | "rules" => Onglet::Regles,
            _ => return None,
        })
    }

    /// Nom lu par [`Onglet::lire`].
    pub fn id(self) -> &'static str {
        match self {
            Onglet::Performances => "performances",
            Onglet::Processus => "processus",
            Onglet::Groupes => "groupes",
            Onglet::Regles => "regles",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capteur {
    Cpu,
    Memoire,
    Disque(String),
    Reseau(String),
    Gpu,
}

/// Présentation de l'onglet Processus (MLG-527).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VueProcs {
    /// Applications à fenêtres, puis arrière-plan par unité.
    #[default]
    Applications,
    Liste,
    Arbre,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tri {
    Nom,
    Pid,
    Utilisateur,
    Cpu,
    Memoire,
    Disque,
    Gpu,
    Priorite,
}

impl Tri {
    pub fn lire(s: &str) -> Option<Self> {
        Some(match processus::sort_key(s) {
            "mem" => Tri::Memoire,
            "io" => Tri::Disque,
            "gpu" | "vram" => Tri::Gpu,
            _ if s == "cpu" => Tri::Cpu,
            _ => return None,
        })
    }

    /// Nom lu par [`Tri::lire`] ; vide pour un tri sans nom.
    pub fn id(self) -> &'static str {
        match self {
            Tri::Cpu => "cpu",
            Tri::Memoire => "ram",
            Tri::Disque => "disk",
            Tri::Gpu => "gpu",
            _ => "",
        }
    }
}

/// Champs du formulaire des plafonds d'un groupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Champ {
    Quota,
    Poids,
    Basse,
    Haute,
    Max,
    Taches,
}

#[derive(Debug, Clone, Default)]
pub struct Edition {
    pub quota: String,
    pub poids: String,
    pub basse: String,
    pub haute: String,
    pub max: String,
    pub taches: String,
    /// Case « Garder après redémarrage ».
    pub garder: bool,
    /// Réglages déjà gardés pour cette unité (état de la case à l'ouverture).
    pub deja_garde: bool,
    /// Unité transitoire : rien ne passe le redémarrage, pas de case.
    pub transitoire: bool,
}

/// Ordre des lignes de « Qui met la pression ? » : figé tant que le
/// pointeur est sur le panneau, pour qu'un bouton ne fuie pas sous le clic.
#[derive(Debug, Clone, Default)]
pub struct Classement {
    pub ressource: Option<Ressource>,
    /// Chemins des groupes.
    pub groupes: Vec<String>,
    /// Processus : pid, nom, cgroup (pour nommer une ligne terminée).
    pub procs: Vec<(i32, String, String)>,
}

/// Propositions de groupes de LYRA.
#[derive(Debug, Clone, Default)]
pub enum Lyra {
    #[default]
    Repos,
    EnCours,
    Pret(Reponse),
    Erreur(String),
}

#[derive(Debug, Default)]
pub struct Historiques {
    pub cpu: Anneau,
    pub coeurs: Vec<Anneau>,
    pub memoire: Anneau,
    pub swap: Anneau,
    pub disques: BTreeMap<String, (Anneau, Anneau)>,
    pub reseau: BTreeMap<String, (Anneau, Anneau)>,
    pub gpu: Anneau,
    pub vram: Anneau,
    /// Pression processeur, mémoire, disque.
    pub psi: [Anneau; 3],
}

impl Historiques {
    fn pousser(&mut self, r: &Releve) {
        let a = || Anneau::new(POINTS);
        if self.cpu.capacite() != POINTS {
            *self = Historiques {
                cpu: a(),
                memoire: a(),
                swap: a(),
                gpu: a(),
                vram: a(),
                psi: [a(), a(), a()],
                ..Default::default()
            };
        }
        self.cpu.pousser(r.cpu.total);
        self.coeurs.resize_with(r.cpu.coeurs.len(), a);
        for (h, v) in self.coeurs.iter_mut().zip(&r.cpu.coeurs) {
            h.pousser(*v);
        }
        let m = &r.memoire;
        self.memoire
            .pousser(m.utilisee() as f32 / m.totale.max(1) as f32 * 100.0);
        self.swap
            .pousser(m.swap_utilise() as f32 / m.swap_total.max(1) as f32 * 100.0);
        for d in &r.disques {
            let h = self
                .disques
                .entry(d.nom.clone())
                .or_insert_with(|| (a(), a()));
            h.0.pousser(d.lecture as f32);
            h.1.pousser(d.ecriture as f32);
        }
        for i in &r.interfaces {
            let h = self
                .reseau
                .entry(i.nom.clone())
                .or_insert_with(|| (a(), a()));
            h.0.pousser(i.recu as f32);
            h.1.pousser(i.envoye as f32);
        }
        if let Some(g) = r.gpu {
            self.gpu.pousser(g.charge);
            self.vram
                .pousser(g.vram_utilisee / g.vram_totale.max(1.0) * 100.0);
        }
        let p = &r.pression;
        for (h, v) in self.psi.iter_mut().zip([p.cpu, p.memoire, p.io]) {
            h.pousser(v.map_or(0.0, |v| v.some));
        }
    }
}

/// Les dernières 24 h, relevées par le démon hyprdesk (MLG-529).
#[derive(Debug, Clone)]
pub struct Jour {
    pub cpu: Anneau,
    pub memoire: Anneau,
    /// Groupes les plus gourmands : (nom, moyenne en % d'un cœur, mémoire max).
    pub gourmands: Vec<(String, f32, u64)>,
    /// Minutes relevées.
    pub minutes: usize,
}

impl Jour {
    fn lire() -> Jour {
        let points = hyprdesk_perfmon::journal::lire();
        let mut cpu = Anneau::new(hyprdesk_perfmon::journal::MINUTES);
        let mut memoire = Anneau::new(hyprdesk_perfmon::journal::MINUTES);
        for p in &points {
            cpu.pousser(p.cpu);
            memoire.pousser(p.mem);
        }
        Jour {
            cpu,
            memoire,
            gourmands: hyprdesk_perfmon::journal::plus_gourmands(&points, 6),
            minutes: points.len(),
        }
    }
}

/// Ce que rend un relevé fait hors du fil de l'interface.
#[derive(Debug)]
pub struct Lot {
    releve: Releve,
    procs: Option<Vec<Proc>>,
    noeuds: Option<Vec<Noeud>>,
    fenetres: Option<Vec<Fenetre>>,
    jour: Option<Jour>,
    groupes: Option<Vec<Groupe>>,
}

#[derive(Default)]
struct Echantillons {
    systeme: systeme::Echantillonneur,
    processus: processus::Sampler,
    cgroups: cgroup::Sampler,
}

#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    Lot(Arc<Mutex<Option<Lot>>>),
    Palette(Box<Palette>),
    Onglet(Onglet),
    Capteur(Capteur),
    Tri(Tri),
    /// Poignée de colonne appuyée (onglet Processus).
    SaisirColonne(usize),
    /// Pointeur pendant le glissé d'une poignée (abscisse dans la fenêtre).
    GlisserColonne(f32),
    LacherColonne,
    /// Double-clic sur une poignée : largeur d'origine.
    ColonneDefaut(usize),
    Filtre(String),
    Tous(bool),
    ChoisirPid(i32),
    VueProcs(VueProcs),
    /// Focus à une fenêtre (adresse Hyprland).
    AllerFenetre(String),
    /// Terminer une application : SIGTERM à chacun de ses processus.
    TerminerApp(Vec<i32>),
    Environnement(bool),
    /// Une autre ouverture de HyprPerf passe sa demande (instance unique).
    Demande(Demande),
    Signal(i32, Signal),
    DemanderKill(i32),
    AnnulerKill,
    Nice(i32, i32),
    VoirGroupe(String),
    SystemeEntier(bool),
    ChoisirGroupe(String),
    Champ(Champ, String),
    Garder(bool),
    Appliquer,
    Geler(String, bool),
    Arreter(String),
    NomGroupe(String),
    Prereglage(Prereglage),
    Creer,
    Resultat(Result<String, String>),
    DemanderLyra,
    ReponseLyra(Result<Reponse, String>),
    CreerProposition(usize),
    IgnorerProposition(usize),
    FermerLyra,
    /// Réglages de HyprPerf modifiés depuis l'onglet Règles (écrits aussitôt).
    Reglages(Box<Config>),
    RegleProgramme(String),
    RegleGroupe(String),
    AjouterRegle,
    RetirerRegle(usize),
    /// « Qui met la pression ? » (MLG-589) : ouvert sur la ressource la
    /// plus attendue, puis sur celle choisie ; `None` le ferme.
    OuvrirCoupables,
    Coupables(Option<Ressource>),
    /// Donner ses groupes à la session, sans systemd.
    ActiverGroupes,
    /// Pointeur sur le panneau : le classement se fige.
    SurvolCoupables(bool),
    /// Terminer une application : son groupe d'un bloc s'il est à la
    /// personne, sinon SIGTERM à ses processus.
    TerminerGroupe {
        unite: String,
        reglable: bool,
        pids: Vec<i32>,
    },
}

pub struct App {
    pub onglet: Onglet,
    pub design: Design,
    pub releve: Option<Releve>,
    pub hist: Historiques,
    pub capteur: Capteur,
    pub procs: Vec<Proc>,
    pub tri: Tri,
    pub descendant: bool,
    pub filtre: String,
    pub tous: bool,
    pub pid: Option<i32>,
    pub kill: Option<i32>,
    pub vue_procs: VueProcs,
    /// Largeurs des colonnes de l'onglet Processus, et la poignée tenue.
    pub colonnes: Largeurs,
    pub saisie: Option<Saisie>,
    /// Fenêtres de Hyprland (vue Applications, « Aller à la fenêtre »).
    pub fenetres: Vec<Fenetre>,
    /// Détail du processus choisi, et son environnement s'il est déplié.
    pub detail: Option<(i32, Detail)>,
    pub environnement: Option<Vec<String>>,
    pub jour: Option<Jour>,
    jour_lu: Option<std::time::Instant>,
    pub noeuds: Vec<Noeud>,
    pub systeme_entier: bool,
    pub groupe: Option<String>,
    pub edition: Edition,
    pub nom_groupe: String,
    pub prereglage: Prereglage,
    /// Dernier geste : réussi ou non, et son message.
    pub message: Option<(bool, String)>,
    pub lyra: Lyra,
    /// Réglages de HyprPerf (`~/.config/hyprperf/config.json`).
    pub config: Config,
    /// Règle en cours d'écriture : programme, groupe.
    pub regle_programme: String,
    pub regle_groupe: Option<String>,
    /// Panneau « Qui met la pression ? » ouvert, sur cette ressource.
    pub coupables: Option<Ressource>,
    /// Applications qui pèsent le plus (relevées tant que le panneau est ouvert).
    pub groupes_pression: Vec<Groupe>,
    pub classement: Classement,
    pub survol_coupables: bool,
    echantillons: Arc<Mutex<Echantillons>>,
    en_cours: bool,
}

/// Options de la ligne de commande.
#[derive(Debug, Clone, Default)]
pub struct Demande {
    pub onglet: Option<Onglet>,
    pub tri: Option<Tri>,
    /// Ouvrir « Qui met la pression ? » (`--pressure`).
    pub pression: bool,
}

impl App {
    pub fn boot(d: Demande) -> (Self, Task<Message>) {
        let palette = ThemeClient::new().palette().ok();
        let app = App {
            onglet: d.onglet.unwrap_or(Onglet::Performances),
            design: Design::new(palette.as_ref()),
            releve: None,
            hist: Historiques::default(),
            capteur: Capteur::Cpu,
            procs: Vec::new(),
            tri: d.tri.unwrap_or(Tri::Cpu),
            descendant: true,
            filtre: String::new(),
            tous: false,
            pid: None,
            kill: None,
            // Hors Hyprland, pas de fenêtres à réunir : la liste d'abord.
            vue_procs: if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
                VueProcs::Applications
            } else {
                VueProcs::Liste
            },
            colonnes: Largeurs::lire(),
            saisie: None,
            fenetres: Vec::new(),
            detail: None,
            environnement: None,
            jour: None,
            jour_lu: None,
            noeuds: Vec::new(),
            systeme_entier: false,
            groupe: None,
            edition: Edition::default(),
            nom_groupe: String::new(),
            prereglage: Prereglage::ArrierePlan,
            message: None,
            lyra: Lyra::Repos,
            config: Config::lire(),
            regle_programme: String::new(),
            regle_groupe: None,
            coupables: None,
            groupes_pression: Vec::new(),
            classement: Classement::default(),
            survol_coupables: false,
            echantillons: Arc::default(),
            en_cours: false,
        };
        let debut = if d.pression {
            Message::OuvrirCoupables
        } else {
            Message::Tick
        };
        (app, Task::done(debut))
    }

    pub fn title(&self) -> String {
        format!("HyprPerf — {}", self.onglet.titre())
    }

    pub fn theme(&self) -> Theme {
        self.design.theme()
    }

    pub fn view(&self) -> Element<'_, Message> {
        crate::ui::vue(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut s = vec![
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            Subscription::run(palette),
            Subscription::run(crate::instance::demandes),
        ];
        if self.saisie.is_some() {
            // Glissé d'une poignée de colonne : le pointeur partout dans la
            // fenêtre, jusqu'au relâchement.
            s.push(iced::event::listen_with(|e, _, _| match e {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::GlisserColonne(position.x))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::LacherColonne),
                _ => None,
            }));
        }
        if self.coupables.is_some() {
            // Échap ferme « Qui met la pression ? ».
            s.push(iced::event::listen_with(|e, _, _| match e {
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::Coupables(None)),
                _ => None,
            }));
        }
        Subscription::batch(s)
    }

    fn ecrire_colonnes(&mut self) {
        if let Err(e) = self.colonnes.ecrire() {
            self.message = Some((false, e));
        }
    }

    /// Le relevé : système toujours (barre de santé), processus et groupes
    /// selon l'onglet ; la carte graphique seulement là où elle se montre.
    fn relever(&mut self) -> Task<Message> {
        if self.en_cours {
            return Task::none();
        }
        self.en_cours = true;
        let e = self.echantillons.clone();
        let onglet = self.onglet;
        // L'historique de 24 h se relit une fois par minute.
        let lire_jour = onglet == Onglet::Performances
            && self
                .jour_lu
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
        if lire_jour {
            self.jour_lu = Some(std::time::Instant::now());
        }
        let gpu_par_processus = onglet == Onglet::Processus && self.tri == Tri::Gpu;
        let coupables = self.coupables.is_some();
        let garder = self.classement.groupes.clone();
        let racine = if self.systeme_entier {
            String::new()
        } else {
            cgroup::slice_utilisateur()
        };
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut e = e.lock().unwrap_or_else(|p| p.into_inner());
                    let releve = e.systeme.relever(onglet == Onglet::Performances);
                    let procs = (onglet == Onglet::Processus || coupables)
                        .then(|| processus::sample(&mut e.processus, gpu_par_processus));
                    let groupes = (coupables && cgroup::groupes_disponibles())
                        .then(|| procs.as_deref().map(|p| coupables::groupes(p, &garder)))
                        .flatten();
                    let noeuds = (matches!(onglet, Onglet::Groupes | Onglet::Regles)
                        && cgroup::groupes_disponibles())
                    .then(|| cgroup::arbre(&mut e.cgroups, &racine));
                    let fenetres = (onglet == Onglet::Processus).then(applications::fenetres);
                    let jour = lire_jour.then(Jour::lire);
                    Lot {
                        releve,
                        procs,
                        noeuds,
                        fenetres,
                        jour,
                        groupes,
                    }
                })
                .await
                .ok()
            },
            |lot| Message::Lot(Arc::new(Mutex::new(lot))),
        )
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Tick => return self.relever(),
            Message::Lot(lot) => {
                self.en_cours = false;
                let Some(lot) = lot.lock().ok().and_then(|mut l| l.take()) else {
                    return Task::none();
                };
                self.hist.pousser(&lot.releve);
                self.releve = Some(lot.releve);
                if let Some(p) = lot.procs {
                    self.procs = p;
                    self.trier();
                    if self
                        .pid
                        .is_some_and(|pid| !self.procs.iter().any(|p| p.pid == pid))
                    {
                        self.pid = None;
                    }
                }
                if let Some(n) = lot.noeuds {
                    self.noeuds = n;
                }
                if let Some(f) = lot.fenetres {
                    self.fenetres = f;
                }
                if let Some(j) = lot.jour {
                    self.jour = Some(j);
                }
                if let Some(g) = lot.groupes {
                    self.groupes_pression = g;
                }
                // Sous le pointeur, l'ordre ne bouge plus ; vide (premier
                // relevé), il se remplit quand même.
                let vide = self.classement.groupes.is_empty() && self.classement.procs.is_empty();
                if self.coupables.is_some()
                    && (!self.survol_coupables
                        || vide
                        || self.classement.ressource != self.coupables)
                {
                    self.reclasser();
                }
            }
            Message::Palette(p) => self.design = Design::new(Some(&p)),
            Message::Onglet(o) => {
                self.onglet = o;
                self.message = None;
                return self.relever();
            }
            Message::Capteur(c) => self.capteur = c,
            Message::SaisirColonne(i) => {
                self.saisie = self.colonnes.0.get(i).map(|&depart| Saisie {
                    colonne: i,
                    depart,
                    origine: None,
                });
            }
            Message::GlisserColonne(x) => {
                if let Some(s) = &mut self.saisie {
                    if s.origine.is_none() {
                        s.origine = Some(x);
                    }
                    let (i, l) = (s.colonne, s.largeur_a(x));
                    self.colonnes.poser(i, l);
                }
            }
            Message::LacherColonne => {
                if let Some(s) = self.saisie.take()
                    && self.colonnes.0[s.colonne] != s.depart
                {
                    self.ecrire_colonnes();
                }
            }
            Message::ColonneDefaut(i) => {
                self.saisie = None;
                self.colonnes.remettre(i);
                self.ecrire_colonnes();
            }
            Message::Tri(t) => {
                if self.tri == t {
                    self.descendant = !self.descendant;
                } else {
                    self.tri = t;
                    self.descendant = !matches!(t, Tri::Nom | Tri::Pid | Tri::Utilisateur);
                }
                self.trier();
            }
            Message::Filtre(f) => self.filtre = f,
            Message::Tous(b) => self.tous = b,
            Message::ChoisirPid(pid) => {
                self.pid = Some(pid);
                self.kill = None;
                self.detail = Some((pid, applications::detail(pid)));
                self.environnement = None;
            }
            Message::VueProcs(v) => self.vue_procs = v,
            Message::Demande(d) => {
                if let Some(t) = d.tri {
                    self.tri = t;
                    self.descendant = true;
                    self.trier();
                }
                let mut taches = Vec::new();
                if let Some(o) = d.onglet {
                    taches.push(self.update(Message::Onglet(o)));
                }
                if d.pression {
                    taches.push(self.update(Message::OuvrirCoupables));
                }
                return Task::batch(taches);
            }
            Message::AllerFenetre(a) => {
                if let Err(e) = applications::aller_a(&a) {
                    self.message = Some((false, e));
                }
            }
            Message::TerminerApp(pids) => {
                let echecs: Vec<String> = pids
                    .iter()
                    .filter_map(|p| processus::signal(*p, Signal::Terminate).err())
                    .collect();
                self.message = Some(match echecs.first() {
                    None => (true, t("Fait.").into()),
                    Some(e) => (false, e.clone()),
                });
                return self.relever();
            }
            Message::Environnement(b) => {
                self.environnement = b
                    .then(|| self.pid.and_then(applications::environnement))
                    .flatten();
            }
            Message::DemanderKill(pid) => self.kill = Some(pid),
            Message::AnnulerKill => self.kill = None,
            Message::Signal(pid, s) => {
                self.kill = None;
                self.message = Some(match processus::signal(pid, s) {
                    Ok(()) => (true, t("Fait.").into()),
                    Err(e) => (false, e),
                });
                return self.relever();
            }
            Message::Nice(pid, n) => {
                self.message = Some(match processus::renice(pid, n) {
                    Ok(()) => (true, t("Fait.").into()),
                    Err(e) => (false, e),
                });
                return self.relever();
            }
            Message::VoirGroupe(chemin) => {
                self.systeme_entier = !chemin.starts_with(&cgroup::slice_utilisateur());
                self.onglet = Onglet::Groupes;
                self.choisir_groupe(chemin);
                return self.relever();
            }
            Message::SystemeEntier(b) => {
                self.systeme_entier = b;
                return self.relever();
            }
            Message::ChoisirGroupe(c) => self.choisir_groupe(c),
            Message::Champ(c, v) => {
                let e = &mut self.edition;
                *match c {
                    Champ::Quota => &mut e.quota,
                    Champ::Poids => &mut e.poids,
                    Champ::Basse => &mut e.basse,
                    Champ::Haute => &mut e.haute,
                    Champ::Max => &mut e.max,
                    Champ::Taches => &mut e.taches,
                } = v;
            }
            Message::Garder(b) => self.edition.garder = b,
            Message::Appliquer => {
                let Some(n) = self.groupe_choisi() else {
                    return Task::none();
                };
                match changements(&self.edition, n) {
                    Err(e) => self.message = Some((false, e)),
                    Ok(props) if props.is_empty() && !self.bascule() => {}
                    Ok(props) => {
                        let unite = n.unite().to_string();
                        let garder = self.edition.garder && !self.edition.transitoire;
                        return geste(move || cgroup::regler(&unite, &props, garder));
                    }
                }
            }
            Message::Geler(u, g) => return geste(move || cgroup::geler(&u, g)),
            Message::ActiverGroupes => return geste(|| natif::activer(true)),
            Message::Arreter(u) => return geste(move || cgroup::arreter(&u)),
            Message::NomGroupe(n) => self.nom_groupe = n,
            Message::Prereglage(p) => self.prereglage = p,
            Message::Creer => {
                let (nom, p) = (self.nom_groupe.clone(), self.prereglage);
                let memoire = self.releve.as_ref().map_or(0, |r| r.memoire.totale);
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || cgroup::creer_groupe(&nom, p, memoire))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::Resultat,
                );
            }
            Message::DemanderLyra => {
                self.lyra = Lyra::EnCours;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(conseil::proposer)
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::ReponseLyra,
                );
            }
            Message::ReponseLyra(r) => {
                self.lyra = match r {
                    Ok(r) => Lyra::Pret(r),
                    Err(e) => Lyra::Erreur(e),
                }
            }
            Message::CreerProposition(i) => {
                if let Lyra::Pret(r) = &mut self.lyra
                    && i < r.propositions.len()
                {
                    let p = r.propositions.remove(i);
                    return Task::perform(
                        async move {
                            // Le groupe, puis ses programmes en règles : hyprdesk
                            // les y lancera (MLG-526).
                            tokio::task::spawn_blocking(move || {
                                let s = p.creer()?;
                                if !p.programmes.is_empty() {
                                    let mut c = Config::lire();
                                    for prog in &p.programmes {
                                        c.poser_regle(prog, &p.unite);
                                    }
                                    c.ecrire()?;
                                }
                                Ok(s)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                        },
                        Message::Resultat,
                    );
                }
            }
            Message::IgnorerProposition(i) => {
                if let Lyra::Pret(r) = &mut self.lyra
                    && i < r.propositions.len()
                {
                    r.propositions.remove(i);
                }
            }
            Message::FermerLyra => self.lyra = Lyra::Repos,
            Message::Reglages(c) => {
                self.config = *c;
                if let Err(e) = self.config.ecrire() {
                    self.message = Some((false, e));
                }
            }
            Message::RegleProgramme(p) => self.regle_programme = p,
            Message::RegleGroupe(g) => self.regle_groupe = Some(g),
            Message::AjouterRegle => {
                if let Some(g) = self.regle_groupe.clone() {
                    let mut c = self.config.clone();
                    c.poser_regle(&self.regle_programme, &g);
                    self.regle_programme.clear();
                    return self.update(Message::Reglages(Box::new(c)));
                }
            }
            Message::RetirerRegle(i) => {
                let mut c = self.config.clone();
                if i < c.regles.len() {
                    c.regles.remove(i);
                    return self.update(Message::Reglages(Box::new(c)));
                }
            }
            Message::OuvrirCoupables => {
                let r = self
                    .releve
                    .as_ref()
                    .map_or(Ressource::Memoire, |r| r.pression.dominante());
                return self.update(Message::Coupables(Some(r)));
            }
            Message::SurvolCoupables(b) => self.survol_coupables = b,
            Message::Coupables(r) => {
                let ouverture = self.coupables.is_none() && r.is_some();
                self.coupables = r;
                self.kill = None;
                // Ressource choisie : classée aussitôt, même sous le pointeur.
                self.reclasser();
                if r.is_none() {
                    self.groupes_pression.clear();
                    self.survol_coupables = false;
                } else if ouverture {
                    self.message = None;
                    return self.relever();
                }
            }
            Message::TerminerGroupe {
                unite,
                reglable,
                pids,
            } => {
                if reglable {
                    return geste(move || cgroup::arreter(&unite));
                }
                return self.update(Message::TerminerApp(pids));
            }
            Message::Resultat(r) => {
                self.config = Config::lire();
                if r.is_ok() {
                    self.edition.deja_garde = self.edition.garder && !self.edition.transitoire;
                }
                self.message = Some(match r {
                    Ok(s) if s.is_empty() => (true, t("Fait.").into()),
                    Ok(s) => {
                        // Un groupe créé : on le choisit.
                        let chemin = format!("{}/{s}", cgroup::gestionnaire());
                        self.nom_groupe.clear();
                        self.choisir_groupe(chemin);
                        (true, format!("{} {s}", t("Fait.")))
                    }
                    Err(e) => (false, e),
                });
                return self.relever();
            }
        }
        Task::none()
    }

    /// Lignes de « Qui met la pression ? » d'après le dernier relevé.
    fn reclasser(&mut self) {
        /// Lignes par section.
        const APPLICATIONS: usize = 6;
        const PROCESSUS: usize = 12;
        let Some(r) = self.coupables else {
            self.classement = Classement::default();
            return;
        };
        self.classement = Classement {
            ressource: Some(r),
            groupes: coupables::classer(&self.groupes_pression, r, APPLICATIONS)
                .into_iter()
                .map(|g| g.chemin.clone())
                .collect(),
            procs: coupables::processus(&self.procs, r, PROCESSUS)
                .into_iter()
                .map(|p| (p.pid, p.name.clone(), p.cgroup.clone()))
                .collect(),
        };
    }

    fn trier(&mut self) {
        let k = |p: &Proc| -> f64 {
            match self.tri {
                Tri::Pid => p.pid as f64,
                Tri::Cpu => p.cpu as f64,
                Tri::Memoire => p.mem as f64,
                Tri::Disque => p.io,
                Tri::Gpu => p.gpu.unwrap_or(-1.0) as f64 + p.vram.unwrap_or(0) as f64 / 1e6,
                Tri::Priorite => p.nice as f64,
                Tri::Nom | Tri::Utilisateur => 0.0,
            }
        };
        let tri = self.tri;
        self.procs.sort_by(|a, b| {
            let o = match tri {
                Tri::Nom => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                Tri::Utilisateur => a.user.cmp(&b.user),
                _ => k(a).total_cmp(&k(b)),
            };
            o.then(a.pid.cmp(&b.pid))
        });
        if self.descendant {
            self.procs.reverse();
        }
    }

    /// Processus montrés : filtre et propriétaire.
    pub fn procs_visibles(&self) -> impl Iterator<Item = &Proc> {
        let f = self.filtre.to_lowercase();
        self.procs.iter().filter(move |p| {
            (self.tous || p.own)
                && (f.is_empty()
                    || p.name.to_lowercase().contains(&f)
                    || p.pid.to_string() == f
                    || p.unit().to_lowercase().contains(&f))
        })
    }

    pub fn groupe_choisi(&self) -> Option<&Noeud> {
        let c = self.groupe.as_ref()?;
        self.noeuds.iter().find(|n| &n.chemin == c)
    }

    fn choisir_groupe(&mut self, chemin: String) {
        self.groupe = Some(chemin);
        self.message = None;
        self.edition = match self.groupe_choisi() {
            Some(n) => {
                let unite = n.unite().to_string();
                let mut e = edition_de(n);
                e.transitoire = cgroup::transitoire(&unite);
                e.deja_garde = !e.transitoire && !cgroup::gardees(&unite).is_empty();
                e.garder = e.deja_garde;
                e
            }
            None => Edition::default(),
        };
    }

    /// La case a changé depuis l'ouverture : les valeurs affichées passent
    /// toutes, même inchangées (gardées, ou rendues à la seule session).
    fn bascule(&self) -> bool {
        !self.edition.transitoire && self.edition.garder != self.edition.deja_garde
    }
}

/// Formulaire rempli d'après les plafonds en place.
fn edition_de(n: &Noeud) -> Edition {
    let p = &n.plafonds;
    let taille = |v: Option<u64>| {
        v.map(|v| format::octets(v, crate::langue::fr()))
            .unwrap_or_default()
    };
    Edition {
        quota: p.cpu_max.map(|c| format!("{c:.2}")).unwrap_or_default(),
        poids: p
            .cpu_poids
            .filter(|w| *w != 100)
            .map(|w| w.to_string())
            .unwrap_or_default(),
        basse: taille(p.mem_basse),
        haute: taille(p.mem_haute),
        max: taille(p.mem_max),
        taches: p.taches_max.map(|v| v.to_string()).unwrap_or_default(),
        ..Default::default()
    }
}

/// Propriétés à poser : celles que le formulaire change.
fn changements(e: &Edition, n: &Noeud) -> Result<Vec<Propriete>, String> {
    let illisible = |s: &str| format!("{} : « {s} »", t("valeur illisible"));
    let avant = edition_de(n);
    // Case basculée : chaque valeur affichée part, même inchangée.
    let bascule = !e.transitoire && e.garder != e.deja_garde;
    let part = |v: &str, a: &str| v.trim() != a.trim() || (bascule && !v.trim().is_empty());
    let mut out = Vec::new();
    if part(&e.quota, &avant.quota) {
        let v = e.quota.trim().replace(',', ".");
        out.push(Propriete::QuotaCpu(if v.is_empty() {
            None
        } else {
            Some(
                v.parse::<f32>()
                    .ok()
                    .filter(|c| *c > 0.0)
                    .ok_or_else(|| illisible(&e.quota))?,
            )
        }));
    }
    if part(&e.poids, &avant.poids) {
        let v = e.poids.trim();
        out.push(Propriete::PoidsCpu(if v.is_empty() {
            None
        } else {
            Some(v.parse::<u32>().map_err(|_| illisible(v))?)
        }));
    }
    let taille = |s: &str| -> Result<Option<u64>, String> {
        if s.trim().is_empty() {
            Ok(None)
        } else {
            format::lire_taille(s).map(Some).ok_or_else(|| illisible(s))
        }
    };
    if part(&e.basse, &avant.basse) {
        out.push(Propriete::MemoireBasse(taille(&e.basse)?));
    }
    if part(&e.haute, &avant.haute) {
        out.push(Propriete::MemoireHaute(taille(&e.haute)?));
    }
    if part(&e.max, &avant.max) {
        out.push(Propriete::MemoireMax(taille(&e.max)?));
    }
    if part(&e.taches, &avant.taches) {
        let v = e.taches.trim();
        out.push(Propriete::TachesMax(if v.is_empty() {
            None
        } else {
            Some(v.parse::<u64>().map_err(|_| illisible(v))?)
        }));
    }
    Ok(out)
}

/// Un geste sur un groupe, hors du fil de l'interface.
fn geste(f: impl FnOnce() -> Result<(), String> + Send + 'static) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(f)
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
                .map(|()| String::new())
        },
        Message::Resultat,
    )
}

/// Suit la palette publiée par le moteur de thème.
fn palette() -> impl Stream<Item = Message> {
    stream::channel(4, async |mut out| {
        let client = ThemeClient::new();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _watcher = client.subscribe(move |p| {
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
    fn seuls_les_champs_changes_partent() {
        let n = Noeud {
            plafonds: cgroup::Plafonds {
                cpu_max: Some(2.0),
                cpu_poids: Some(100),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut e = edition_de(&n);
        assert_eq!(e.quota, "2.00");
        assert!(changements(&e, &n).unwrap().is_empty());
        e.quota = "1,5".into();
        e.haute = "2G".into();
        assert_eq!(
            changements(&e, &n).unwrap(),
            vec![
                Propriete::QuotaCpu(Some(1.5)),
                Propriete::MemoireHaute(Some(2 << 30))
            ]
        );
        e.quota = String::new();
        assert_eq!(changements(&e, &n).unwrap()[0], Propriete::QuotaCpu(None));
        e.poids = "beaucoup".into();
        assert!(changements(&e, &n).is_err());
    }

    #[test]
    fn case_basculee_toutes_les_valeurs_partent() {
        let n = Noeud {
            plafonds: cgroup::Plafonds {
                cpu_max: Some(2.0),
                taches_max: Some(512),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut e = edition_de(&n);
        // Cochée sans rien changer : les deux valeurs en place partent.
        e.garder = true;
        assert_eq!(
            changements(&e, &n).unwrap(),
            vec![
                Propriete::QuotaCpu(Some(2.0)),
                Propriete::TachesMax(Some(512))
            ]
        );
        // Déjà gardée, laissée cochée : rien.
        e.deja_garde = true;
        assert!(changements(&e, &n).unwrap().is_empty());
        // Décochée : les valeurs repartent pour la session.
        e.garder = false;
        assert_eq!(changements(&e, &n).unwrap().len(), 2);
        // Scope : la case ne compte pas.
        e.transitoire = true;
        assert!(changements(&e, &n).unwrap().is_empty());
    }

    #[test]
    fn options_lues() {
        assert_eq!(Onglet::lire("groupes"), Some(Onglet::Groupes));
        assert_eq!(Onglet::lire("x"), None);
        assert_eq!(Tri::lire("ram"), Some(Tri::Memoire));
        assert_eq!(Tri::lire("cpu"), Some(Tri::Cpu));
        assert_eq!(Tri::lire("disk"), Some(Tri::Disque));
    }
}
