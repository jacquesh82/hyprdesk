//! Le panneau des partitions : le disque dessiné en une barre, ce qui y est
//! choisi, et les gestes. HyprFiles et HyprDisk l'affichent tel quel, à leurs
//! couleurs.

use std::path::PathBuf;

use hyprdesk_i18n::tr;
use hyprdesk_preview::dirstats::short_size;
use iced::futures::{SinkExt, Stream};
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, row, slider, text, text_input};
use iced::{Alignment, Border, Color, Element, Fill, Font, Length, Subscription, Task, stream};

use crate::modele::{
    Disque, Fs, Geste, Libre, MIO, PARTITION_MIN, Partition, Refus, Segment, Table,
    etiquette_valide,
};
use crate::udisks::{self, Capacites, Releve};

/// Les couleurs et les polices de l'application qui montre le panneau.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub surface: Color,
    pub releve: Color,
    pub encre: Color,
    pub discret: Color,
    pub trait_: Color,
    pub accent: Color,
    pub alerte: Color,
    pub danger: Color,
    pub succes: Color,
    pub police: Font,
    pub gras: Font,
    pub taille: f32,
}

/// Le volume dont on part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cible {
    Appareil(PathBuf),
    Montage(PathBuf),
}

impl Cible {
    fn est(&self, p: &Partition) -> bool {
        match self {
            Self::Appareil(a) => p.appareil == *a,
            Self::Montage(m) => p.montages.contains(m),
        }
    }
}

/// Ce qui est choisi dans la barre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choix {
    Partition(usize),
    Libre(Libre),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Formulaire {
    Formater,
    Creer,
    Supprimer,
    Redimensionner,
    Renommer,
    Table,
}

#[derive(Debug, Clone)]
pub enum Message {
    Lu(Result<Releve, String>),
    Relire,
    Disque(String),
    Choisir(Choix),
    Ouvrir(Formulaire),
    Annuler,
    Fs(Fs),
    Table(Table),
    Etiquette(String),
    /// Taille tapée, en Go.
    Taille(String),
    /// Taille glissée, en Mio.
    Curseur(f64),
    Confirmation(String),
    Valider,
    /// Un geste sans formulaire : monter, démonter, éjecter.
    Faire(Geste),
    Fait(Result<String, String>),
}

/// Ce que l'application fait du message traité.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suite {
    Rien,
    /// Un geste a fini : montages et espaces sont à relire.
    Change,
}

#[derive(Debug)]
pub struct Panneau {
    cible: Option<Cible>,
    /// Le formulaire à ouvrir dès que les disques sont lus.
    attendu: Option<Formulaire>,
    disques: Vec<Disque>,
    capacites: Capacites,
    lu: bool,
    erreur: Option<String>,
    /// Objet UDisks2 du disque montré.
    disque: Option<String>,
    choix: Option<Choix>,
    formulaire: Option<Formulaire>,
    fs: Fs,
    table: Table,
    etiquette: String,
    taille: String,
    confirmation: String,
    en_cours: Option<&'static str>,
    note: Option<Result<String, String>>,
}

impl Panneau {
    /// Ouvre le panneau sur `cible`, avec un formulaire ou non.
    pub fn ouvrir(cible: Option<Cible>, formulaire: Option<Formulaire>) -> (Self, Task<Message>) {
        let p = Self {
            cible,
            attendu: formulaire,
            disques: Vec::new(),
            capacites: Capacites::default(),
            lu: false,
            erreur: None,
            disque: None,
            choix: None,
            formulaire: None,
            fs: Fs::Ext4,
            table: Table::Gpt,
            etiquette: String::new(),
            taille: String::new(),
            confirmation: String::new(),
            en_cours: None,
            note: None,
        };
        (p, relire())
    }

    /// Un geste est en cours : le panneau ne se ferme pas.
    pub fn occupe(&self) -> bool {
        self.en_cours.is_some()
    }

    /// Ferme le formulaire ouvert ; `false` s'il n'y en avait pas.
    pub fn reculer(&mut self) -> bool {
        !self.occupe() && self.formulaire.take().is_some()
    }

    /// Suit les branchements et les montages faits ailleurs.
    pub fn subscription() -> Subscription<Message> {
        Subscription::run(changements)
    }

    fn courant(&self) -> Option<&Disque> {
        let o = self.disque.as_deref()?;
        self.disques.iter().find(|d| d.cle.objet == o)
    }

    fn choisie(&self) -> Option<(&Disque, &Partition)> {
        let d = self.courant()?;
        match self.choix? {
            Choix::Partition(i) => Some((d, d.partitions.get(i)?)),
            Choix::Libre(_) => None,
        }
    }

    pub fn update(&mut self, m: Message) -> (Suite, Task<Message>) {
        let mut tache = Task::none();
        match m {
            Message::Lu(r) => self.recevoir(r),
            Message::Relire => tache = relire(),
            // Rien ne bouge sous un geste en cours.
            _ if self.occupe() && !matches!(m, Message::Fait(_)) => {}
            Message::Disque(o) => {
                self.disque = Some(o);
                self.choix = None;
                self.fermer();
                self.choisir_d_office();
            }
            Message::Choisir(c) => {
                self.choix = Some(c);
                self.fermer();
            }
            Message::Ouvrir(f) => self.preparer(f),
            Message::Annuler => self.fermer(),
            Message::Fs(f) => self.fs = f,
            Message::Table(t) => self.table = t,
            Message::Etiquette(e) => self.etiquette = e,
            Message::Taille(t) => self.taille = t,
            Message::Curseur(m) => self.taille = en_go(m as u64 * MIO),
            Message::Confirmation(c) => self.confirmation = c,
            Message::Valider => {
                if let Ok(g) = self.geste() {
                    tache = self.lancer(g);
                }
            }
            Message::Faire(g) => tache = self.lancer(g),
            Message::Fait(r) => {
                self.en_cours = None;
                if r.is_ok() {
                    self.formulaire = None;
                }
                self.note = Some(r);
                return (Suite::Change, relire());
            }
        }
        (Suite::Rien, tache)
    }

    fn lancer(&mut self, g: Geste) -> Task<Message> {
        self.note = None;
        self.en_cours = Some(match &g {
            Geste::Monter(_) => tr("Montage…"),
            Geste::Demonter(_) | Geste::Ejecter(_) => tr("Démontage…"),
            Geste::Renommer { .. } => tr("Changement de nom…"),
            Geste::Formater { .. } => tr("Formatage… Ne débranchez pas le disque."),
            Geste::Creer { .. } => tr("Création de la partition… Ne débranchez pas le disque."),
            Geste::Supprimer(_) => tr("Suppression…"),
            Geste::Redimensionner { .. } => {
                tr("Redimensionnement… Ne débranchez pas le disque, même si c'est long.")
            }
            Geste::Table { .. } => tr("Nouvelle table de partitions…"),
        });
        Task::perform(udisks::executer(g), Message::Fait)
    }

    fn fermer(&mut self) {
        self.formulaire = None;
        self.note = None;
    }

    fn recevoir(&mut self, r: Result<Releve, String>) {
        let premiere = !std::mem::replace(&mut self.lu, true);
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                self.erreur = Some(e);
                return;
            }
        };
        self.erreur = None;
        // La partition choisie reste choisie, où qu'elle soit à présent.
        let choisie = self.choisie().map(|(_, p)| p.cle.clone());
        let avant = choisie.clone();
        self.disques = r.disques;
        self.capacites = r.capacites;
        if premiere && let Some(c) = &self.cible {
            let trouve = self
                .disques
                .iter()
                .find_map(|d| Some((d, d.partitions.iter().position(|p| c.est(p))?)));
            if let Some((d, i)) = trouve {
                self.disque = Some(d.cle.objet.clone());
                self.choix = Some(Choix::Partition(i));
            } else {
                self.note = Some(Err(
                    tr("Ce volume n'est pas une partition de ce poste.").into()
                ));
            }
        }
        if self.courant().is_none() {
            self.disque = self.disques.first().map(|d| d.cle.objet.clone());
            self.choix = None;
        }
        if let (Some(c), Some(d)) = (choisie, self.courant()) {
            self.choix = d
                .partitions
                .iter()
                .position(|p| p.cle.objet == c.objet)
                .map(Choix::Partition);
        }
        self.choisir_d_office();
        // Le formulaire parlait d'une partition qui n'est plus la même.
        let maintenant = self.choisie().map(|(_, p)| p.cle.clone());
        if !premiere && !self.occupe() && avant != maintenant {
            self.formulaire = None;
        }
        if let Some(f) = self.attendu.take() {
            self.preparer(f);
        }
    }

    /// Sans choix valable : le premier morceau du disque.
    fn choisir_d_office(&mut self) {
        let Some(d) = self.courant() else { return };
        let s = d.segments();
        let valable = match self.choix {
            Some(Choix::Partition(i)) => s.contains(&Segment::Partition(i)),
            Some(Choix::Libre(l)) => s.contains(&Segment::Libre(l)),
            None => false,
        };
        if !valable {
            self.choix = s.first().map(|s| match *s {
                Segment::Partition(i) => Choix::Partition(i),
                Segment::Libre(l) => Choix::Libre(l),
            });
        }
    }

    /// Ouvre `f`, rempli de ce qui convient.
    fn preparer(&mut self, f: Formulaire) {
        if self.refus(&f).is_some() {
            return;
        }
        self.note = None;
        self.confirmation.clear();
        let choisie = self
            .choisie()
            .map(|(_, p)| (p.etiquette.clone(), p.genre.clone(), p.taille()));
        self.etiquette = match (&f, &choisie) {
            (Formulaire::Renommer | Formulaire::Formater, Some((e, _, _))) => e.clone(),
            _ => String::new(),
        };
        self.taille = match (&f, self.choix, &choisie) {
            (Formulaire::Creer, Some(Choix::Libre(l)), _) => en_go(l.taille),
            (_, _, Some((_, _, t))) => en_go(*t),
            _ => String::new(),
        };
        // Une clé partagée avec d'autres systèmes : exFAT. Sinon, le système
        // de fichiers qui s'y trouve.
        let amovible = self.courant().is_some_and(|d| d.amovible);
        let actuel = choisie
            .and_then(|(_, g, _)| Fs::TOUS.into_iter().find(|f| f.code() == g))
            .filter(|f| self.manque(*f).is_none());
        self.fs = actuel.unwrap_or(if amovible { Fs::Exfat } else { Fs::Ext4 });
        self.table = Table::Gpt;
        self.formulaire = Some(f);
    }

    /// Le programme qui manque pour formater en `fs`.
    fn manque(&self, fs: Fs) -> Option<&str> {
        self.capacites
            .formats
            .iter()
            .find(|(f, _)| *f == fs)
            .and_then(|(_, m)| m.as_deref())
    }

    fn refus(&self, f: &Formulaire) -> Option<Refus> {
        let Some(d) = self.courant() else {
            return Some(Refus::TableInconnue);
        };
        match (f, self.choix) {
            (Formulaire::Table, _) => d.refus_table(),
            (Formulaire::Creer, Some(Choix::Libre(l))) => d.refus_creation(&l),
            (Formulaire::Creer, _) | (_, Some(Choix::Libre(_)) | None) => {
                Some(Refus::TableInconnue)
            }
            (_, Some(Choix::Partition(i))) => d.refus_partition(d.partitions.get(i)?),
        }
    }

    /// Les bornes de la taille, pour créer ou redimensionner.
    fn bornes(&self) -> Option<(u64, u64)> {
        match (self.formulaire.as_ref()?, self.choix?) {
            (Formulaire::Creer, Choix::Libre(l)) => Some((PARTITION_MIN, l.taille)),
            (Formulaire::Redimensionner, Choix::Partition(_)) => {
                let (d, p) = self.choisie()?;
                let r = self.capacites.retailles.get(&p.genre);
                let peut = |agrandir| r.is_some_and(|r| r.etat(agrandir, p.montee()).is_some());
                let min = if peut(false) && p.espace.is_some() {
                    d.taille_min(p)
                } else {
                    p.taille()
                };
                let max = if peut(true) || p.genre.is_empty() {
                    d.taille_max(p)
                } else {
                    p.taille()
                };
                Some((min, max))
            }
            _ => None,
        }
    }

    /// La taille demandée, ramenée aux bornes quand l'arrondi seul l'en sort.
    fn octets(&self) -> Result<u64, String> {
        let (min, max) = self.bornes().ok_or_else(String::new)?;
        let t = de_go(&self.taille).ok_or_else(|| tr("Taille illisible.").to_string())?;
        let marge = MIO * 6;
        if t + marge < min || t > max + marge {
            return Err(hyprdesk_i18n::tr!(
                "Taille entre {min} et {max}.",
                min = short_size(min),
                max = short_size(max)
            ));
        }
        // Le texte n'a que deux décimales : sa plus grande valeur est `max`.
        Ok(if t + marge >= max {
            max
        } else {
            (t / MIO * MIO).max(min)
        })
    }

    /// Ce qu'il faut retaper pour confirmer un geste qui efface.
    fn a_retaper(&self) -> Option<String> {
        match self.formulaire.as_ref()? {
            Formulaire::Formater => {
                let (_, p) = self.choisie()?;
                (!p.genre.is_empty()).then(|| p.titre().to_string())
            }
            Formulaire::Supprimer => Some(self.choisie()?.1.titre().to_string()),
            Formulaire::Table => Some(self.courant()?.nom.clone()),
            _ => None,
        }
    }

    /// Le geste du formulaire ouvert, ou ce qui l'empêche encore.
    fn geste(&self) -> Result<Geste, String> {
        let f = self.formulaire.as_ref().ok_or_else(String::new)?;
        if let Some(r) = self.refus(f) {
            return Err(r.texte().into());
        }
        let d = self.courant().ok_or_else(String::new)?;
        let choisie = || self.choisie().map(|(_, p)| p).ok_or_else(String::new);
        let etiquette = self.etiquette.trim().to_string();
        let convient = |taille| {
            if let Some(m) = self.manque(self.fs) {
                return Err(hyprdesk_i18n::tr!("Il manque « {m} » sur ce poste.", m = m));
            }
            self.fs.convient(taille)?;
            self.fs.etiquette(&etiquette)
        };
        let g = match f {
            Formulaire::Formater => {
                let p = choisie()?;
                convient(p.taille())?;
                Geste::Formater {
                    cle: p.cle.clone(),
                    fs: self.fs,
                    etiquette,
                }
            }
            Formulaire::Creer => {
                let Some(Choix::Libre(libre)) = self.choix else {
                    return Err(String::new());
                };
                let taille = self.octets()?;
                convient(taille)?;
                Geste::Creer {
                    disque: d.cle.clone(),
                    libre,
                    taille,
                    fs: self.fs,
                    etiquette,
                }
            }
            Formulaire::Supprimer => Geste::Supprimer(choisie()?.cle.clone()),
            Formulaire::Redimensionner => {
                let (p, taille) = (choisie()?, self.octets()?);
                if taille / MIO == p.taille() / MIO {
                    return Err(String::new());
                }
                Geste::Redimensionner {
                    cle: p.cle.clone(),
                    taille,
                }
            }
            Formulaire::Renommer => {
                let p = choisie()?;
                etiquette_valide(&p.genre, &etiquette)?;
                if etiquette == p.etiquette {
                    return Err(String::new());
                }
                Geste::Renommer {
                    cle: p.cle.clone(),
                    etiquette,
                }
            }
            Formulaire::Table => Geste::Table {
                disque: d.cle.clone(),
                table: self.table,
            },
        };
        match self.a_retaper() {
            Some(n) if n.trim() != self.confirmation.trim() => Err(String::new()),
            _ => Ok(g),
        }
    }

    // --- Vue ---------------------------------------------------------------

    pub fn vue<'a>(&'a self, s: Style) -> Element<'a, Message> {
        let v = Vue { p: self, s };
        if !self.lu {
            return v.discret(tr("Lecture des disques…")).into();
        }
        let mut c = column![].spacing(12).width(Fill);
        if let Some(e) = &self.erreur {
            return c.push(v.corps(e.as_str()).color(s.danger)).into();
        }
        let Some(d) = self.courant() else {
            return c.push(v.discret(tr("Aucun disque trouvé."))).into();
        };
        if self.disques.len() > 1 {
            c = c.push(v.disques());
        }
        c = c.push(v.entete(d)).push(v.barre(d));
        if d.systeme() {
            c = c.push(v.discret(Refus::Systeme.texte()));
        } else if d.lecture_seule {
            c = c.push(v.discret(Refus::LectureSeule.texte()));
        }
        // Le formulaire prend la place des détails : ce qu'il demande et ce
        // qu'il efface se voient sans défiler.
        c = match (self.choix, self.choisie()) {
            _ if self.formulaire.is_some() => c,
            (_, Some((_, p))) => c.push(v.partition(d, p)),
            (Some(Choix::Libre(l)), _) => c.push(v.libre(d, &l)),
            _ => c.push(v.discret(tr(
                "Ce disque n'a pas de table de partitions : créez-en une pour l'utiliser.",
            ))),
        };
        if let Some(f) = &self.formulaire {
            c = c.push(v.formulaire(f));
        }
        if let Some(e) = self.en_cours {
            c = c.push(v.corps(e).color(s.accent));
        } else if let Some(n) = &self.note {
            c = c.push(match n {
                Ok(t) => v.corps(t.as_str()).color(s.succes),
                Err(t) => v.corps(t.as_str()).color(s.danger),
            });
        }
        c.into()
    }
}

/// « 931,51 » : la taille en Go (1024³), à deux décimales.
fn en_go(o: u64) -> String {
    format!("{:.2}", o as f64 / (1024.0 * MIO as f64)).replace('.', tr(","))
}

fn de_go(s: &str) -> Option<u64> {
    let v: f64 = s.trim().replace(',', ".").parse().ok()?;
    (v.is_finite() && (0.0..1e9).contains(&v)).then_some((v * 1024.0 * MIO as f64) as u64)
}

fn relire() -> Task<Message> {
    Task::perform(udisks::lire(), Message::Lu)
}

fn changements() -> impl Stream<Item = Message> {
    stream::channel(1, async |mut sortie| {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        tokio::spawn(udisks::suivre(tx));
        while rx.recv().await.is_some() {
            if sortie.send(Message::Relire).await.is_err() {
                return;
            }
        }
    })
}

type El<'a> = Element<'a, Message>;

#[derive(Clone, Copy)]
struct Vue<'a> {
    p: &'a Panneau,
    s: Style,
}

impl<'a> Vue<'a> {
    fn corps(self, t: impl text::IntoFragment<'a>) -> text::Text<'a> {
        text(t)
            .size(self.s.taille)
            .font(self.s.police)
            .color(self.s.encre)
    }

    fn discret(self, t: impl text::IntoFragment<'a>) -> text::Text<'a> {
        text(t)
            .size(self.s.taille - 2.0)
            .font(self.s.police)
            .color(self.s.discret)
    }

    fn titre(self, t: impl text::IntoFragment<'a>) -> text::Text<'a> {
        self.corps(t).size(self.s.taille + 2.0).font(self.s.gras)
    }

    fn bouton(
        self,
        t: impl text::IntoFragment<'a>,
        m: Option<Message>,
        ton: Color,
        choisi: bool,
    ) -> El<'a> {
        let s = self.s;
        let m = m.filter(|_| !self.p.occupe());
        button(
            text(t)
                .size(s.taille - 1.0)
                .font(s.police)
                .wrapping(Wrapping::None),
        )
        .padding([5, 10])
        .on_press_maybe(m)
        .style(move |_, etat| {
            let a = match etat {
                button::Status::Hovered | button::Status::Pressed => 0.26,
                _ if choisi => 0.2,
                _ => 0.0,
            };
            let ferme = etat == button::Status::Disabled;
            button::Style {
                background: Some(
                    if a > 0.0 {
                        Color { a, ..s.accent }
                    } else {
                        s.surface
                    }
                    .into(),
                ),
                text_color: if ferme {
                    Color {
                        a: 0.45,
                        ..s.discret
                    }
                } else {
                    ton
                },
                border: Border {
                    color: if choisi { s.accent } else { s.trait_ },
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
    }

    fn geste(self, t: &'a str, m: Option<Message>) -> El<'a> {
        self.bouton(t, m, self.s.encre, false)
    }

    fn champ(self, indice: &str, valeur: &str, m: fn(String) -> Message) -> El<'a> {
        let s = self.s;
        text_input(indice, valeur)
            .on_input_maybe((!self.p.occupe()).then_some(m))
            .on_submit(Message::Valider)
            .size(s.taille)
            .font(s.police)
            .padding([6, 10])
            .style(move |_, etat| text_input::Style {
                background: s.surface.into(),
                border: Border {
                    color: if matches!(etat, text_input::Status::Focused { .. }) {
                        s.accent
                    } else {
                        s.trait_
                    },
                    width: 1.0,
                    radius: 8.0.into(),
                },
                icon: s.discret,
                placeholder: Color {
                    a: 0.7,
                    ..s.discret
                },
                value: s.encre,
                selection: Color {
                    a: 0.35,
                    ..s.accent
                },
            })
            .into()
    }

    fn disques(self) -> El<'a> {
        row(self.p.disques.iter().map(|d| {
            let choisi = self.p.disque.as_deref() == Some(&d.cle.objet);
            let m = Message::Disque(d.cle.objet.clone());
            // Deux disques du même modèle se distinguent par leur nom.
            let double = self.p.disques.iter().filter(|e| e.titre() == d.titre());
            let titre = if double.count() > 1 {
                format!("{} ({})", d.titre(), d.nom)
            } else {
                d.titre().to_string()
            };
            self.bouton(titre, Some(m), self.s.encre, choisi)
        }))
        .spacing(6)
        .wrap()
        .into()
    }

    fn entete(self, d: &'a Disque) -> El<'a> {
        let table = match (d.table, d.entier) {
            (Some(t), _) => t.nom(),
            (None, true) => tr("sans partitions"),
            (None, false) => tr("vierge"),
        };
        let mut gestes = row![].spacing(6);
        if !d.systeme() {
            if d.amovible && (d.lecteur.is_some() || d.partitions.iter().any(Partition::montee)) {
                let m = Message::Faire(Geste::Ejecter(d.cle.clone()));
                gestes = gestes.push(self.geste(tr("Éjecter"), Some(m)));
            }
            gestes = gestes.push(
                self.bouton(
                    tr("Effacer le disque…"),
                    d.refus_table()
                        .is_none()
                        .then_some(Message::Ouvrir(Formulaire::Table)),
                    self.s.danger,
                    false,
                ),
            );
        }
        row![
            column![
                self.titre(d.titre()),
                self.discret(format!(
                    "{} · {} · {table}",
                    d.appareil.display(),
                    short_size(d.taille())
                )),
            ]
            .spacing(2)
            .width(Fill),
            gestes,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    /// Le disque, chaque morceau à sa mesure ; les plus petits restent assez
    /// larges pour être cliqués.
    fn barre(self, d: &'a Disque) -> El<'a> {
        let s = self.s;
        let total = d.taille().max(1);
        let mut r = row![].spacing(3).height(52).width(Fill);
        for (rang, seg) in d.segments().into_iter().enumerate() {
            let (choix, taille, nom, pris) = match seg {
                Segment::Partition(i) => {
                    let p = &d.partitions[i];
                    let pris = p.espace.map(|e| e.part());
                    (Choix::Partition(i), p.taille(), p.titre(), pris)
                }
                Segment::Libre(l) => (Choix::Libre(l), l.taille, tr("Libre"), None),
            };
            let libre = matches!(seg, Segment::Libre(_));
            let part = ((taille as f64 / total as f64 * 1000.0) as u16).max(70);
            let choisi = self.p.choix == Some(choix);
            let teinte = if libre {
                s.discret
            } else {
                teinte(s.accent, rang)
            };
            let mut c = column![
                self.discret(nom)
                    .color(if libre { s.discret } else { s.encre })
                    .wrapping(Wrapping::None),
                self.discret(short_size(taille)).wrapping(Wrapping::None),
            ]
            .spacing(1);
            if let Some(p) = pris {
                c = c.push(self.jauge(p));
            }
            r = r.push(
                button(container(c).clip(true).center_y(Fill))
                    .padding([3, 8])
                    .width(Length::FillPortion(part))
                    .height(Fill)
                    .on_press_maybe((!self.p.occupe()).then_some(Message::Choisir(choix)))
                    .style(move |_, etat| {
                        let survol =
                            matches!(etat, button::Status::Hovered | button::Status::Pressed);
                        let a = if libre { 0.06 } else { 0.24 };
                        button::Style {
                            background: Some(
                                Color {
                                    a: a + if survol { 0.1 } else { 0.0 },
                                    ..teinte
                                }
                                .into(),
                            ),
                            text_color: s.encre,
                            border: Border {
                                color: if choisi { s.accent } else { s.trait_ },
                                width: if choisi { 2.0 } else { 1.0 },
                                radius: 8.0.into(),
                            },
                            ..Default::default()
                        }
                    }),
            );
        }
        r.into()
    }

    fn jauge(self, part: f32) -> El<'a> {
        jauge(self.s, part)
    }

    fn ligne(self, nom: &'a str, valeur: String) -> El<'a> {
        row![
            self.discret(nom).width(130),
            self.corps(valeur)
                .size(self.s.taille - 1.0)
                .width(Fill)
                .wrapping(Wrapping::WordOrGlyph)
        ]
        .into()
    }

    fn partition(self, d: &'a Disque, p: &'a Partition) -> El<'a> {
        let genre = match p.genre.as_str() {
            "" => tr("Non formatée").to_string(),
            "crypto_LUKS" => tr("Volume chiffré (LUKS)").into(),
            g => Fs::TOUS
                .into_iter()
                .find(|f| f.code() == g)
                .map_or_else(|| g.to_string(), |f| f.nom().to_string()),
        };
        let mut c = column![self.titre(p.titre())].spacing(6);
        if let Some(e) = p.espace {
            c = c
                .push(self.jauge(e.part()))
                .push(self.corps(hyprdesk_i18n::tr!(
                    "{libre} libres sur {total} · {pris} occupés",
                    libre = short_size(e.libre),
                    total = short_size(e.total),
                    pris = short_size(e.occupe)
                )));
        }
        c = c
            .push(self.ligne(tr("Système de fichiers"), genre))
            .push(self.ligne(tr("Périphérique"), p.appareil.display().to_string()))
            .push(self.ligne(tr("Taille"), short_size(p.taille())));
        c = c.push(self.ligne(
            tr("Monté dans"),
            if p.montee() {
                p.montages
                    .iter()
                    .map(|m| m.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                tr("Non monté").into()
            },
        ));
        let mut g = Vec::new();
        if p.fichiers() && !p.occupee {
            if !p.montee() {
                let m = Message::Faire(Geste::Monter(p.cle.clone()));
                g.push(self.geste(tr("Monter"), Some(m)));
            } else if !p.systeme {
                let m = Message::Faire(Geste::Demonter(p.cle.clone()));
                g.push(self.geste(tr("Démonter"), Some(m)));
            }
        }
        let refus = d.refus_partition(p);
        if !d.systeme() {
            let ouvrir = |f: Formulaire| refus.is_none().then_some(Message::Ouvrir(f));
            if p.fichiers() {
                g.push(self.geste(tr("Renommer…"), ouvrir(Formulaire::Renommer)));
            }
            if !d.entier && (p.fichiers() || p.genre.is_empty()) {
                g.push(self.geste(tr("Redimensionner…"), ouvrir(Formulaire::Redimensionner)));
            }
            g.push(self.bouton(
                tr("Formater…"),
                ouvrir(Formulaire::Formater),
                self.s.danger,
                false,
            ));
            if !d.entier {
                g.push(self.bouton(
                    tr("Supprimer…"),
                    ouvrir(Formulaire::Supprimer),
                    self.s.danger,
                    false,
                ));
            }
            if let Some(r) = refus.filter(|r| *r != Refus::LectureSeule) {
                c = c.push(self.discret(r.texte()));
            }
        }
        c.push(row(g).spacing(6).wrap()).into()
    }

    fn libre(self, d: &'a Disque, l: &Libre) -> El<'a> {
        let refus = d.refus_creation(l);
        let mut c = column![
            self.titre(tr("Espace libre")),
            self.corps(short_size(l.taille)),
        ]
        .spacing(6);
        if d.systeme() {
            return c.into();
        }
        if let Some(r) = refus {
            c = c.push(self.discret(r.texte()));
        }
        c.push(
            self.geste(
                tr("Créer une partition…"),
                refus
                    .is_none()
                    .then_some(Message::Ouvrir(Formulaire::Creer)),
            ),
        )
        .into()
    }

    fn systemes(self) -> El<'a> {
        let mut c = column![
            row(Fs::TOUS.into_iter().map(|f| {
                let m = self.p.manque(f).is_none().then_some(Message::Fs(f));
                self.bouton(f.nom(), m, self.s.encre, self.p.fs == f)
            }))
            .spacing(6)
            .wrap(),
            self.discret(self.p.fs.usage()),
        ]
        .spacing(6);
        let absents: Vec<String> = Fs::TOUS
            .into_iter()
            .filter_map(|f| Some(format!("{} ({})", f.nom(), self.p.manque(f)?)))
            .collect();
        if !absents.is_empty() {
            c = c.push(self.discret(hyprdesk_i18n::tr!(
                "À installer pour les autres : {v}.",
                v = absents.join(", ")
            )));
        }
        c.into()
    }

    fn tailles(self) -> Option<El<'a>> {
        let (min, max) = self.p.bornes()?;
        if min >= max {
            return Some(
                self.discret(tr(
                    "Cette partition ne peut pas changer de taille : pas de place libre juste après elle, et la réduction demande qu'elle soit montée et que son système de fichiers la permette.",
                ))
                .into(),
            );
        }
        let ici = de_go(&self.p.taille).unwrap_or(max).clamp(min, max);
        let (min_m, max_m) = ((min / MIO) as f64, (max / MIO) as f64);
        let s = self.s;
        Some(
            column![
                row![
                    self.discret(tr("Taille")).width(130),
                    container(self.champ("", &self.p.taille, Message::Taille)).width(130),
                    self.corps(tr("Go")),
                    Space::new().width(Fill),
                    self.discret(hyprdesk_i18n::tr!(
                        "de {min} à {max}",
                        min = short_size(min),
                        max = short_size(max)
                    )),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                slider(min_m..=max_m, (ici / MIO) as f64, Message::Curseur).style(move |_, _| {
                    slider::Style {
                        rail: slider::Rail {
                            backgrounds: (s.accent.into(), s.trait_.into()),
                            width: 4.0,
                            border: Border::default().rounded(2),
                        },
                        handle: slider::Handle {
                            shape: slider::HandleShape::Circle { radius: 8.0 },
                            background: s.accent.into(),
                            border_width: 0.0,
                            border_color: Color::TRANSPARENT,
                        },
                    }
                }),
            ]
            .spacing(8)
            .into(),
        )
    }

    fn formulaire(self, f: &Formulaire) -> El<'a> {
        let (s, p) = (self.s, self.p);
        let nom = |t| {
            row![
                self.discret(t).width(130),
                self.champ(tr("Sans nom"), &p.etiquette, Message::Etiquette)
            ]
            .align_y(Alignment::Center)
        };
        let (titre, valider) = match f {
            Formulaire::Formater => (tr("Formater"), tr("Tout effacer et formater")),
            Formulaire::Creer => (tr("Nouvelle partition"), tr("Créer")),
            Formulaire::Supprimer => (tr("Supprimer la partition"), tr("Supprimer")),
            Formulaire::Redimensionner => (tr("Redimensionner"), tr("Redimensionner")),
            Formulaire::Renommer => (tr("Renommer"), tr("Renommer")),
            Formulaire::Table => (tr("Effacer le disque"), tr("Tout effacer")),
        };
        let mut c = column![self.titre(titre)].spacing(10).width(Fill);
        match f {
            Formulaire::Formater => c = c.push(self.systemes()).push(nom(tr("Nom"))),
            Formulaire::Creer => {
                c = c
                    .extend(self.tailles())
                    .push(self.systemes())
                    .push(nom(tr("Nom")));
            }
            Formulaire::Redimensionner => {
                c = c.extend(self.tailles()).push(self.discret(tr(
                    "Les fichiers restent en place. Une sauvegarde avant est plus sûre, et le volume peut être démonté le temps du geste.",
                )));
            }
            Formulaire::Renommer => c = c.push(nom(tr("Nom"))),
            Formulaire::Supprimer => {}
            Formulaire::Table => {
                c = c
                    .push(
                        row(Table::TOUTES.into_iter().map(|t| {
                            self.bouton(t.nom(), Some(Message::Table(t)), s.encre, p.table == t)
                        }))
                        .spacing(6),
                    )
                    .push(self.discret(match p.table {
                        Table::Gpt => tr("Le choix courant, sans limite de taille utile."),
                        Table::Mbr => {
                            tr("Pour un appareil ancien : quatre partitions principales, 2 To au plus.")
                        }
                    }));
            }
        }
        // Ce qui sera perdu, en toutes lettres.
        let perdu = match (f, p.choisie(), p.courant()) {
            (Formulaire::Formater | Formulaire::Supprimer, Some((_, q)), _) => {
                Some(match q.espace {
                    Some(e) => hyprdesk_i18n::tr!(
                        "Tout le contenu de « {nom} » ({appareil}) sera perdu : {pris}.",
                        nom = q.titre(),
                        appareil = q.appareil.display(),
                        pris = short_size(e.occupe)
                    ),
                    None => hyprdesk_i18n::tr!(
                        "Tout le contenu de « {nom} » ({appareil}) sera perdu.",
                        nom = q.titre(),
                        appareil = q.appareil.display()
                    ),
                })
            }
            (Formulaire::Table, _, Some(d)) => Some(hyprdesk_i18n::tr!(
                "Toutes les partitions de {disque} seront perdues : {noms}.",
                disque = d.titre(),
                noms = if d.partitions.is_empty() {
                    tr("aucune").to_string()
                } else {
                    d.partitions
                        .iter()
                        .map(Partition::titre)
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            )),
            _ => None,
        };
        c = c.extend(perdu.map(|t| self.corps(t).color(s.danger).into()));
        let declaree = match f {
            Formulaire::Formater | Formulaire::Supprimer => {
                p.choisie().is_some_and(|(_, q)| q.declaree)
            }
            Formulaire::Table => p
                .courant()
                .is_some_and(|d| d.partitions.iter().any(|q| q.declaree)),
            _ => false,
        };
        if declaree {
            c = c.push(self.corps(tr(
                "Ce volume est monté au démarrage par /etc/fstab : sa ligne sera à corriger, sinon le prochain démarrage peut l'attendre ou s'arrêter.",
            )).color(s.alerte));
        }
        if let Some(n) = p.a_retaper() {
            c = c.push(
                column![
                    self.discret(hyprdesk_i18n::tr!(
                        "Tapez « {nom} » pour confirmer.",
                        nom = n
                    )),
                    self.champ("", &p.confirmation, Message::Confirmation),
                ]
                .spacing(4),
            );
        }
        let pret = p.geste();
        if let Err(e) = &pret
            && !e.is_empty()
        {
            c = c.push(self.corps(e.clone()).color(s.alerte));
        }
        let ton = match f {
            Formulaire::Formater | Formulaire::Supprimer | Formulaire::Table => s.danger,
            _ => s.accent,
        };
        c = c.push(
            row![
                Space::new().width(Fill),
                self.geste(tr("Annuler"), Some(Message::Annuler)),
                self.bouton(
                    valider,
                    pret.is_ok().then_some(Message::Valider),
                    ton,
                    false
                ),
            ]
            .spacing(6),
        );
        container(c)
            .padding(14)
            .style(move |_| container::Style {
                background: Some(s.releve.into()),
                border: Border {
                    color: s.trait_,
                    width: 1.0,
                    radius: 12.0.into(),
                },
                ..Default::default()
            })
            .into()
    }
}

/// Des partitions voisines se distinguent : la teinte tourne un peu.
fn teinte(c: Color, rang: usize) -> Color {
    match rang % 3 {
        1 => Color {
            r: c.g,
            g: c.b,
            b: c.r,
            ..c
        },
        2 => Color {
            r: c.b,
            g: c.r,
            b: c.g,
            ..c
        },
        _ => c,
    }
}

/// Une barre remplie à `part` (0 à 1), qui prévient quand le volume se
/// remplit.
pub fn jauge<'a, M: 'a>(s: Style, part: f32) -> Element<'a, M> {
    let c = match part {
        p if p >= 0.95 => s.danger,
        p if p >= 0.85 => s.alerte,
        _ => s.accent,
    };
    let plein = ((part.clamp(0.0, 1.0) * 1000.0) as u16).clamp(1, 1000);
    let bloc = move |c: Color| {
        move |_: &iced::Theme| container::Style {
            background: Some(c.into()),
            border: Border::default().rounded(2.5),
            ..Default::default()
        }
    };
    let mut r = row![
        container(Space::new())
            .width(Length::FillPortion(plein))
            .height(5)
            .style(bloc(c))
    ];
    if plein < 1000 {
        r = r.push(Space::new().width(Length::FillPortion(1000 - plein)));
    }
    container(r).width(Fill).style(bloc(s.trait_)).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::espace::Espace;
    use crate::modele::essais::{disque, partition};

    const GIO: u64 = 1024 * MIO;

    fn releve() -> Releve {
        let mut p = partition("sdx1", MIO, 10 * GIO);
        p.etiquette = "Photos".into();
        p.montages = vec!["/run/media/moi/Photos".into()];
        p.espace = Some(Espace {
            total: 10 * GIO,
            occupe: 2 * GIO,
            libre: 8 * GIO,
        });
        let retaille = crate::modele::Retaille {
            drapeaux: 22,
            manque: None,
        };
        Releve {
            disques: vec![disque(vec![p])],
            capacites: Capacites {
                formats: vec![(Fs::Ext4, None), (Fs::Ntfs, Some("mkfs.ntfs".into()))],
                retailles: [("ext4".to_string(), retaille)].into(),
            },
        }
    }

    fn ouvert(f: Option<Formulaire>) -> Panneau {
        let cible = Cible::Montage("/run/media/moi/Photos".into());
        let (mut p, _) = Panneau::ouvrir(Some(cible), f);
        let _ = p.update(Message::Lu(Ok(releve())));
        p
    }

    /// Formater demande de retaper le nom du volume, exactement.
    #[test]
    fn formater_se_confirme() {
        let mut p = ouvert(Some(Formulaire::Formater));
        assert_eq!(p.formulaire, Some(Formulaire::Formater));
        assert_eq!(p.etiquette, "Photos");
        assert!(p.geste().is_err());
        let _ = p.update(Message::Valider);
        assert!(!p.occupe(), "sans confirmation, rien ne part");
        let _ = p.update(Message::Confirmation("photos".into()));
        assert!(p.geste().is_err());
        let _ = p.update(Message::Confirmation("Photos".into()));
        assert!(matches!(
            p.geste(),
            Ok(Geste::Formater { fs: Fs::Ext4, .. })
        ));
        let _ = p.update(Message::Fs(Fs::Ntfs));
        assert!(p.geste().unwrap_err().contains("mkfs.ntfs"));
    }

    /// Un disque relu autrement referme le formulaire ouvert sur l'ancien.
    #[test]
    fn cible_changee() {
        let mut p = ouvert(Some(Formulaire::Supprimer));
        let _ = p.update(Message::Lu(Ok(releve())));
        assert!(p.formulaire.is_some(), "rien n'a changé");
        let mut r = releve();
        r.disques[0].partitions[0].cle.uuid = "autre".into();
        let _ = p.update(Message::Lu(Ok(r)));
        assert_eq!(p.formulaire, None);
    }

    /// Le disque du système n'ouvre aucun formulaire.
    #[test]
    fn systeme_protege() {
        let mut r = releve();
        r.disques[0].partitions[0].systeme = true;
        for f in [
            Formulaire::Formater,
            Formulaire::Supprimer,
            Formulaire::Redimensionner,
            Formulaire::Renommer,
            Formulaire::Table,
            Formulaire::Creer,
        ] {
            let (mut p, _) = Panneau::ouvrir(None, Some(f.clone()));
            let _ = p.update(Message::Lu(Ok(r.clone())));
            assert_eq!(p.formulaire, None);
            let _ = p.update(Message::Ouvrir(f));
            assert_eq!(p.formulaire, None);
        }
    }

    #[test]
    fn tailles_tapees() {
        assert_eq!(de_go("1,5"), Some(1536 * MIO));
        assert_eq!(de_go(" 2.0 "), Some(2 * GIO));
        for faux in ["", "abc", "-1", "NaN", "inf"] {
            assert_eq!(de_go(faux), None, "{faux}");
        }
        let mut p = ouvert(Some(Formulaire::Redimensionner));
        assert!(p.geste().is_err(), "même taille : rien à faire");
        let _ = p.update(Message::Taille("20".into()));
        assert!(
            matches!(p.geste(), Ok(Geste::Redimensionner { taille, .. }) if taille == 20 * GIO)
        );
        let _ = p.update(Message::Taille("1".into()));
        assert!(p.geste().is_err(), "2 Go sont occupés");
        // Toute la place, malgré l'arrondi du texte.
        let (_, max) = p.bornes().unwrap();
        let _ = p.update(Message::Taille(en_go(max)));
        assert_eq!(p.octets(), Ok(max));
    }

    #[test]
    fn creer_dans_le_vide() {
        let mut p = ouvert(None);
        let Some(Segment::Libre(l)) = p.courant().unwrap().segments().last().copied() else {
            panic!()
        };
        let _ = p.update(Message::Choisir(Choix::Libre(l)));
        let _ = p.update(Message::Ouvrir(Formulaire::Creer));
        let _ = p.update(Message::Fs(Fs::Ext4));
        assert!(matches!(p.geste(), Ok(Geste::Creer { taille, .. }) if taille == l.taille));
    }
}
