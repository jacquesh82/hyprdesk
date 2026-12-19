//! Paquet intégré « Stockage » (MLG-467) : le réglage de Général des
//! Réglages Système de macOS.
//!
//! - Onglet Disques : tous les volumes du poste (`crate::volumes`, lus par
//!   `lsblk`), montés ou non, leur occupation ; monter, démonter, éjecter
//!   (udisksctl) ; « Analyser » ouvre l'occupation d'un volume monté.
//! - Onglet Occupation : la répartition d'un dossier par type de fichiers
//!   (barre empilée et légende du Coup d'œil, `ui::dirstats`) puis ses plus
//!   gros sous-dossiers, où l'on descend ; fil d'Ariane pour remonter ;
//!   ouvrir ou mettre à la corbeille un sous-dossier. Le calcul vient du
//!   service du cœur (`crate::dirstats`, cache daté partagé) : le chiffre
//!   gardé d'abord, un parcours s'il manque ou s'il est périmé.
//! - Onglet Ménage : ce qui se reprend sans toucher aux documents
//!   (`crate::menage`) — corbeille, vignettes, caches des applications un
//!   par un (dépôts Git écartés), cache des paquets et journaux (pkexec) ;
//!   ce que gardent les agents de code (Claude Code, Codex, Zcode) et les
//!   zones de compilation (`CACHEDIR.TAG` : cibles cargo, `debug` seul)
//!   (MLG-478).
//!
//! Chaque geste qui efface se confirme d'un second clic.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use crate::i18n::text;
use iced::widget::{Space, button, column, container, progress_bar, row};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::super::occupation_graphe::{self as graphe, Forme};
use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::dirstats::{self as ds, Arbre, Stats};
use crate::menage::agents::{Agent, Part};
use crate::menage::zones::{Sorte, Zone, Zones};
use crate::menage::{self, Genre, Relevé};
use crate::volumes::{self, Disque, Volume};

pub const INFO: PluginInfo = PluginInfo {
    id: "storage",
    label: "Stockage",
    icon: "drive-harddisk",
    summary: "Disques et volumes, ce qui prend la place par type et par dossier, ménage.",
    builtin: true,
};

pub const TABS: &[super::SubTab] = &[
    ("disques", "Disques"),
    ("occupation", "Occupation"),
    ("menage", "Ménage"),
];

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Storage(m)))
}

/// Sous-dossiers montrés au plus dans l'occupation.
const LIGNES: usize = 24;

/// Un geste qui change les disques ou efface : confirmé d'un second clic
/// pour ceux qui effacent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geste {
    Monter(String),
    Démonter(String),
    /// Un disque amovible, par son chemin (`/dev/sdb`).
    Éjecter(String),
    /// Un sous-dossier de l'occupation, mis à la corbeille.
    Corbeille(PathBuf),
    Nettoyer(Genre),
    /// Tout le ménage proposé (« Tout nettoyer ») : les éléments et zones
    /// affichés au moment du clic, l'un après l'autre.
    ToutNettoyer(Vec<Genre>),
}

impl Geste {
    /// Le geste efface : un second clic le confirme.
    fn à_confirmer(&self) -> bool {
        matches!(
            self,
            Geste::Corbeille(_) | Geste::Nettoyer(_) | Geste::ToutNettoyer(_)
        )
    }
}

/// Tout ce que le ménage propose : éléments du relevé et zones de
/// compilation entières, sans ceux dont le geste est empêché (dépôt Git,
/// outil absent, zone en service…).
fn tout_le_ménage(r: &Relevé, zones: Option<&Zones>) -> Vec<Genre> {
    let mut v: Vec<Genre> = r
        .éléments
        .iter()
        .filter(|e| e.empêché.is_none())
        .map(|e| e.genre.clone())
        .collect();
    if let Some(z) = zones {
        v.extend(
            z.zones
                .iter()
                .filter(|z| z.empêché.is_none())
                .map(|z| Genre::Zone {
                    chemin: z.chemin.clone(),
                    debug_seul: false,
                }),
        );
    }
    v
}

/// Nettoie chaque élément à la suite ; un échec n'arrête pas les autres.
fn nettoyer_tout(genres: &[Genre]) -> Result<String, String> {
    let mut faits = 0usize;
    let mut échecs: Vec<String> = Vec::new();
    for g in genres {
        match menage::nettoyer(g) {
            Ok(_) => faits += 1,
            Err(e) => échecs.push(e),
        }
    }
    if échecs.is_empty() {
        Ok(crate::tr!(
            "Ménage fait : {n} élément(s) nettoyé(s).",
            n = faits
        ))
    } else {
        Err(crate::tr!(
            "Ménage : {n} élément(s) nettoyé(s), {e} échec(s) — {m}",
            n = faits,
            e = échecs.len(),
            m = échecs.join(" ; ")
        ))
    }
}

/// L'occupation analysée d'un dossier.
#[derive(Debug, Clone)]
pub struct Analyse {
    pub root: PathBuf,
    pub stats: Option<Arc<Stats>>,
    /// L'arbre des sous-dossiers du même calcul (graphiques).
    pub arbre: Option<Arc<Arbre>>,
    /// Le chiffre montré est périmé : un calcul le remplace.
    pub périmé: bool,
    pub en_cours: bool,
    /// Le dernier calcul n'a rien rendu : dossier illisible.
    pub échec: bool,
    /// Numéro du calcul attendu (un résultat d'un autre est ignoré).
    pub n: u64,
    /// Tenu tant que l'analyse est montrée : un parcours abandonne quand
    /// elle est remplacée ou que les Réglages se ferment.
    jeton: Arc<()>,
}

#[derive(Debug, Default)]
pub struct State {
    pub disques: Option<Result<Vec<Disque>, String>>,
    pub analyse: Option<Analyse>,
    /// Numéro du dernier calcul lancé.
    pub n: u64,
    pub relevé: Option<Relevé>,
    pub relevé_en_cours: bool,
    /// Les zones de compilation, relevées à part (parcours plus long).
    pub zones: Option<Zones>,
    pub zones_en_cours: bool,
    /// Geste qui attend son second clic.
    pub confirmer: Option<Geste>,
    /// Geste en cours.
    pub en_cours: Option<Geste>,
    /// Compte rendu du dernier geste.
    pub compte_rendu: Option<Result<String, String>>,
    /// Le dossier saisi (onglet Occupation).
    pub saisie: String,
    /// Le graphique de « Par dossier ».
    pub forme: Forme,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Disques(Result<Vec<Disque>, String>),
    RelireDisques,
    /// Ouvre l'occupation de ce dossier (onglet Occupation).
    Analyser(PathBuf),
    /// Descend dans un sous-dossier du dossier analysé.
    Entrer(String),
    /// Le chiffre gardé : (dossier, calcul, chiffre, périmé, arbre du même
    /// calcul).
    Gardé(PathBuf, u64, Option<(Arc<Stats>, bool, Option<Arc<Arbre>>)>),
    Calculé(PathBuf, u64, Option<(Arc<Stats>, Option<Arc<Arbre>>)>),
    /// Le dossier saisi change.
    Saisie(String),
    /// Analyser le dossier saisi.
    Valider,
    /// Choisir le dossier dans le sélecteur de dossiers.
    Choisir,
    Choisi(Option<PathBuf>),
    Forme(Forme),
    Rafraîchir,
    Ouvrir(PathBuf),
    Relevé(Relevé),
    Zones(Zones),
    RelireMénage,
    /// Premier clic d'un geste (le second confirme).
    Demander(Geste),
    Annuler,
    Fait(Geste, Result<String, String>),
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// Chemin affiché, le dossier personnel abrégé en `~`.
fn tilde(p: &Path) -> String {
    let h = home();
    if h.as_os_str().is_empty() {
        return p.display().to_string();
    }
    match p.strip_prefix(&h) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}

/// Le fil d'Ariane de `p` : (nom montré, chemin), depuis « Dossier
/// personnel » sous le dossier personnel, depuis `/` ailleurs.
pub fn ariane(p: &Path, home: &Path) -> Vec<(String, PathBuf)> {
    let (mut acc, base, rest) = match p.strip_prefix(home) {
        Ok(r) if !home.as_os_str().is_empty() => (
            home.to_path_buf(),
            crate::i18n::tr("Dossier personnel").to_string(),
            r,
        ),
        _ => (
            PathBuf::from("/"),
            "/".to_string(),
            p.strip_prefix("/").unwrap_or(p),
        ),
    };
    let mut out = vec![(base, acc.clone())];
    for c in rest.components() {
        acc.push(c);
        out.push((c.as_os_str().to_string_lossy().into_owned(), acc.clone()));
    }
    out
}

/// Un geste en cours de route, hors du fil de l'interface.
fn faire(g: Geste, disques: Option<Vec<Disque>>) -> Task<UiMsg> {
    Task::perform(
        async move {
            let g2 = g.clone();
            let r = tokio::task::spawn_blocking(move || match &g2 {
                Geste::Monter(d) => volumes::monter(d)
                    .map(|p| crate::tr!("Monté sur {p}.", p = p.display().to_string())),
                Geste::Démonter(d) => {
                    volumes::démonter(d).map(|()| crate::i18n::tr("Démonté.").to_string())
                }
                Geste::Éjecter(path) => {
                    let Some(d) = disques.iter().flatten().find(|d| &d.path == path).cloned()
                    else {
                        return Err(crate::i18n::tr("Disque introuvable.").to_string());
                    };
                    volumes::éjecter(&d).map(|()| {
                        crate::i18n::tr("Éjecté : le disque peut être débranché.").to_string()
                    })
                }
                Geste::Corbeille(p) => menage::à_la_corbeille(p).map(|()| {
                    crate::i18n::tr(
                        "Mis à la corbeille : videz-la dans Ménage pour reprendre la place.",
                    )
                    .to_string()
                }),
                Geste::Nettoyer(genre) => menage::nettoyer(genre),
                Geste::ToutNettoyer(genres) => nettoyer_tout(genres),
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            (g, r)
        },
        |(g, r)| wrap(Msg::Fait(g, r)),
    )
}

fn lire_disques() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(volumes::lire)
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        |r| wrap(Msg::Disques(r)),
    )
}

fn relever(refresh: bool) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let mounts: Vec<PathBuf> = volumes::lire()
                    .unwrap_or_default()
                    .iter()
                    .flat_map(|d| d.volumes.iter())
                    .filter_map(|v| v.monté().filter(|m| m.starts_with('/')))
                    .map(PathBuf::from)
                    .collect();
                menage::relever(&mounts, refresh)
            })
            .await
            .unwrap_or_default()
        },
        |r| wrap(Msg::Relevé(r)),
    )
}

fn relever_zones(refresh: bool) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || menage::relever_zones(refresh))
                .await
                .unwrap_or_default()
        },
        |z| wrap(Msg::Zones(z)),
    )
}

/// Lance le relevé du ménage et celui des zones, s'ils ne sont pas déjà
/// en route.
fn relever_tout(s: &mut State, refresh: bool, zones_refresh: bool) -> Vec<Task<UiMsg>> {
    let mut t = Vec::new();
    if !s.relevé_en_cours {
        s.relevé_en_cours = true;
        t.push(relever(refresh));
    }
    if !s.zones_en_cours {
        s.zones_en_cours = true;
        t.push(relever_zones(zones_refresh));
    }
    t
}

/// Niveaux de sous-dossiers de l'arbre calculé (anneaux et carte).
const PROFONDEUR: u32 = graphe::ANNEAUX_MAX as u32;

/// Révision du format des arbres gardés.
const ARBRE_REV: u32 = 1;

/// Arbres gardés au plus.
const ARBRES_MAX: usize = 128;

/// Un arbre gardé, daté comme le chiffre du même calcul.
#[derive(serde::Serialize, serde::Deserialize)]
struct ArbreGardé {
    rev: u32,
    root: String,
    computed: i64,
    arbre: Arbre,
}

/// Les arbres sont gardés à côté du cache d'occupation.
fn dossier_arbres() -> PathBuf {
    let c = ds::cache_dir();
    c.parent().unwrap_or(&c).join("arbres")
}

fn fichier_arbre(root: &Path) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    dossier_arbres().join(format!(
        "{:016x}.json",
        ds::fnv1a(root.as_os_str().as_bytes())
    ))
}

/// L'arbre de `root` gardé du calcul daté `computed`.
fn lire_arbre(root: &Path, computed: i64) -> Option<Arbre> {
    let g: ArbreGardé = serde_json::from_slice(&std::fs::read(fichier_arbre(root)).ok()?).ok()?;
    (g.rev == ARBRE_REV && g.computed == computed && Path::new(&g.root) == root).then_some(g.arbre)
}

fn garder_arbre(st: &Stats, arbre: &Arbre) {
    let root = Path::new(&st.root);
    let f = fichier_arbre(root);
    let corps = serde_json::to_vec(&ArbreGardé {
        rev: ARBRE_REV,
        root: st.root.clone(),
        computed: st.computed,
        arbre: arbre.clone(),
    });
    let r = corps.map_err(std::io::Error::other).and_then(|b| {
        std::fs::create_dir_all(dossier_arbres())?;
        let tmp = f.with_extension(format!("json.{}", std::process::id()));
        std::fs::write(&tmp, b)?;
        std::fs::rename(&tmp, &f)
    });
    match r {
        Ok(()) => ds::prune(&dossier_arbres(), ARBRES_MAX),
        Err(e) => tracing::warn!("stockage : arbre non gardé : {e}"),
    }
}

/// Un chemin saisi : `~` développé ; absolu seulement.
pub fn chemin_saisi(s: &str, home: &Path) -> Option<PathBuf> {
    let s = s.trim();
    let p = if s == "~" {
        home.to_path_buf()
    } else if let Some(r) = s.strip_prefix("~/") {
        home.join(r)
    } else {
        PathBuf::from(s)
    };
    p.is_absolute().then_some(p)
}

/// Le chiffre gardé de `root` (une lecture de fichier).
fn lire_gardé(root: PathBuf, n: u64) -> Task<UiMsg> {
    Task::perform(
        async move {
            let r = root.clone();
            let g = tokio::task::spawn_blocking(move || {
                ds::lire_gardé(&ds::cache_dir(), &r).map(|g| {
                    let arbre = lire_arbre(&r, g.stats.computed).map(Arc::new);
                    (g.stats, g.périmé.is_some(), arbre)
                })
            })
            .await
            .ok()
            .flatten();
            (root, n, g)
        },
        |(root, n, g)| wrap(Msg::Gardé(root, n, g)),
    )
}

/// Le parcours de `root`, gardé ensuite ; abandonné quand `jeton` n'est
/// plus tenu (rien n'est alors envoyé).
fn calculer(root: PathBuf, n: u64, jeton: Weak<()>) -> Task<UiMsg> {
    Task::perform(
        async move {
            let r = root.clone();
            let st = tokio::task::spawn_blocking(move || {
                let garder = || jeton.strong_count() > 0;
                let st = ds::scan_arbre(&r, &ds::Limits::default(), &garder, PROFONDEUR).map(
                    |(st, arbre)| {
                        if let Err(e) = ds::write_cache(&ds::cache_dir(), &st) {
                            tracing::warn!("stockage : occupation non gardée : {e}");
                        }
                        if let Some(a) = &arbre {
                            garder_arbre(&st, a);
                        }
                        (Arc::new(st), arbre.map(Arc::new))
                    },
                );
                garder().then_some(st)
            })
            .await
            .ok()
            .flatten();
            st.map(|st| (root, n, st))
        },
        |r| r.map(|(root, n, st)| wrap(Msg::Calculé(root, n, st))),
    )
    .and_then(Task::done)
}

/// Le paquet devient visible : disques, occupation du dossier personnel
/// (sauf une analyse déjà ouverte), relevé du ménage.
pub(in crate::ui) fn on_show(app: &mut App) -> Task<UiMsg> {
    let Some(p) = app.panel.as_mut() else {
        return Task::none();
    };
    let s = &mut p.storage;
    let mut t = vec![lire_disques()];
    if s.analyse.is_none() {
        t.push(ouvrir(s, home()));
    }
    t.extend(relever_tout(s, false, false));
    Task::batch(t)
}

/// Ouvre l'analyse de `root` : le chiffre gardé d'abord.
fn ouvrir(s: &mut State, root: PathBuf) -> Task<UiMsg> {
    s.n += 1;
    s.confirmer = None;
    s.saisie = tilde(&root);
    s.analyse = Some(Analyse {
        root: root.clone(),
        stats: None,
        arbre: None,
        périmé: false,
        en_cours: true,
        échec: false,
        n: s.n,
        jeton: Arc::new(()),
    });
    lire_gardé(root, s.n)
}

/// Relance le calcul de l'analyse ouverte.
fn recalculer(s: &mut State) -> Task<UiMsg> {
    s.n += 1;
    let n = s.n;
    let Some(a) = s.analyse.as_mut() else {
        return Task::none();
    };
    // Un nouveau jeton : le parcours d'avant s'arrête.
    a.jeton = Arc::new(());
    a.n = n;
    a.en_cours = true;
    a.échec = false;
    calculer(a.root.clone(), n, Arc::downgrade(&a.jeton))
}

impl App {
    pub(in crate::ui) fn storage_update(&mut self, msg: Msg) -> Task<UiMsg> {
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let s = &mut p.storage;
        match msg {
            Msg::Disques(r) => {
                s.disques = Some(r);
                Task::none()
            }
            Msg::RelireDisques => lire_disques(),
            Msg::Analyser(root) => {
                let t = ouvrir(s, root);
                Task::batch([
                    t,
                    self.panel_update(PanelMsg::SubTab(INFO.id, "occupation")),
                ])
            }
            Msg::Entrer(name) => match s.analyse.as_ref() {
                Some(a) => {
                    let root = a.root.join(name);
                    ouvrir(s, root)
                }
                None => Task::none(),
            },
            Msg::Gardé(root, n, g) => {
                let Some(a) = s.analyse.as_mut().filter(|a| a.n == n && a.root == root) else {
                    return Task::none();
                };
                match g {
                    Some((st, périmé, arbre)) => {
                        a.stats = Some(st);
                        // Un chiffre gardé par le Coup d'œil n'a pas d'arbre :
                        // il se recalcule pour les graphiques.
                        let sans_arbre = arbre.is_none();
                        a.arbre = arbre;
                        a.périmé = périmé;
                        if périmé || sans_arbre {
                            recalculer(s)
                        } else {
                            a.en_cours = false;
                            Task::none()
                        }
                    }
                    None => recalculer(s),
                }
            }
            Msg::Calculé(root, n, st) => {
                if let Some(a) = s.analyse.as_mut().filter(|a| a.n == n && a.root == root) {
                    a.en_cours = false;
                    match st {
                        Some((st, arbre)) => {
                            a.stats = Some(st);
                            a.arbre = arbre;
                            a.périmé = false;
                        }
                        None => a.échec = true,
                    }
                }
                Task::none()
            }
            Msg::Rafraîchir => recalculer(s),
            Msg::Saisie(t) => {
                s.saisie = t;
                Task::none()
            }
            Msg::Valider => match chemin_saisi(&s.saisie, &home()) {
                Some(p) if p.is_dir() => ouvrir(s, p),
                _ => {
                    s.compte_rendu = Some(Err(crate::tr!(
                        "Dossier introuvable : {p}",
                        p = s.saisie.clone()
                    )));
                    Task::none()
                }
            },
            Msg::Choisir => {
                let départ = s.analyse.as_ref().map(|a| a.root.clone());
                let titre = crate::i18n::tr("Dossier à analyser").to_string();
                Task::perform(crate::portal::pick_folder(titre, départ), |d| {
                    wrap(Msg::Choisi(d))
                })
            }
            Msg::Choisi(None) => Task::none(),
            Msg::Choisi(Some(p)) => ouvrir(s, p),
            Msg::Forme(f) => {
                s.forme = f;
                Task::none()
            }
            Msg::Ouvrir(p) => {
                if let Err(e) = crate::launch::open_path(&p) {
                    s.compte_rendu = Some(Err(e));
                }
                Task::none()
            }
            Msg::Relevé(r) => {
                s.relevé = Some(r);
                s.relevé_en_cours = false;
                Task::none()
            }
            Msg::Zones(z) => {
                s.zones = Some(z);
                s.zones_en_cours = false;
                Task::none()
            }
            Msg::RelireMénage => Task::batch(relever_tout(s, true, true)),
            Msg::Demander(g) => {
                if s.en_cours.is_some() {
                    return Task::none();
                }
                if g.à_confirmer() && s.confirmer.as_ref() != Some(&g) {
                    s.confirmer = Some(g);
                    s.compte_rendu = None;
                    return Task::none();
                }
                s.confirmer = None;
                s.compte_rendu = None;
                s.en_cours = Some(g.clone());
                let disques = s.disques.clone().and_then(Result::ok);
                faire(g, disques)
            }
            Msg::Annuler => {
                s.confirmer = None;
                Task::none()
            }
            Msg::Fait(g, r) => {
                s.en_cours = None;
                let ok = r.is_ok();
                s.compte_rendu = Some(r);
                let mut t = Vec::new();
                match g {
                    Geste::Monter(_) | Geste::Démonter(_) | Geste::Éjecter(_) => {
                        t.push(lire_disques());
                    }
                    Geste::Corbeille(_) => {
                        if ok {
                            t.push(recalculer(s));
                        }
                        if !s.relevé_en_cours {
                            s.relevé_en_cours = true;
                            t.push(relever(false));
                        }
                    }
                    Geste::Nettoyer(genre) => {
                        // une zone retirée se repèse ; les autres gardent
                        // leur chiffre daté
                        let zone = matches!(genre, Genre::Zone { .. });
                        t.extend(relever_tout(s, true, zone));
                        t.push(lire_disques());
                    }
                    Geste::ToutNettoyer(_) => {
                        t.extend(relever_tout(s, true, true));
                        t.push(lire_disques());
                    }
                }
                Task::batch(t)
            }
        }
    }

    pub(in crate::ui) fn storage_page(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return text("").into();
        };
        let s = &p.storage;
        let corps = match self.subtab(INFO.id) {
            "occupation" => self.storage_occupation(s),
            "menage" => self.storage_menage(s),
            _ => self.storage_disques(s),
        };
        let mut col = column![corps].spacing(14);
        match &s.compte_rendu {
            Some(Ok(m)) => col = col.push(self.storage_note(m.clone(), self.ink().accent)),
            Some(Err(e)) => {
                col = col.push(self.storage_note(e.clone(), crate::ui::tone::warning()))
            }
            None => {}
        }
        col.into()
    }

    fn storage_note<'a>(&self, m: String, c: Color) -> Element<'a, UiMsg> {
        iced::widget::text(m)
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(c)
            .width(Length::Fill)
            .into()
    }

    /// Un petit bouton secondaire, inactif sans message.
    fn storage_bouton<'a>(&self, label: &str, msg: Option<UiMsg>) -> Element<'a, UiMsg> {
        let on = msg.is_some();
        self.focusable_when(
            button(
                iced::widget::text(crate::i18n::tr(label).to_string())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0)),
            )
            .padding([4, 12])
            .style(button::secondary)
            .on_press_maybe(msg),
            on,
        )
    }

    /// Le bouton d'un geste qui efface : « Libellé… », puis « Confirmer » et
    /// « Annuler » au premier clic ; inactif pendant un autre geste.
    fn storage_geste<'a>(&self, s: &State, label: &str, g: Geste) -> Element<'a, UiMsg> {
        if s.en_cours.as_ref() == Some(&g) {
            return text("En cours…")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(self.ink().dim)
                .into();
        }
        if s.confirmer.as_ref() == Some(&g) {
            return row![
                self.focusable(
                    button(
                        text("Confirmer")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                    )
                    .padding([4, 12])
                    .style(button::danger)
                    .on_press(wrap(Msg::Demander(g))),
                ),
                self.storage_bouton("Annuler", Some(wrap(Msg::Annuler))),
            ]
            .spacing(6)
            .into();
        }
        let libre = s.en_cours.is_none();
        self.storage_bouton(label, libre.then(|| wrap(Msg::Demander(g))))
    }

    /// Jauge d'occupation : accent, avertissement au-delà de 90 %.
    fn storage_jauge<'a>(&self, part: f32, girth: f32) -> Element<'a, UiMsg> {
        let th = &self.cfg.general.theme;
        let track = super::super::color(th.fg, 0.15);
        let bar = if part > 0.9 {
            crate::ui::tone::warning()
        } else {
            self.ink().accent
        };
        progress_bar(0.0..=1.0, part.clamp(0.0, 1.0))
            .girth(girth)
            .length(Length::Fill)
            .style(move |_| progress_bar::Style {
                background: track.into(),
                bar: bar.into(),
                border: Border::default().rounded(3),
            })
            .into()
    }

    // --- Disques -------------------------------------------------------------

    fn storage_disques<'a>(&'a self, s: &'a State) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let disques = match &s.disques {
            None => {
                return text("Lecture des disques…")
                    .font(self.font)
                    .size(ts(13.0))
                    .color(ink.dim)
                    .into();
            }
            Some(Err(e)) => return self.storage_note(e.clone(), crate::ui::tone::warning()),
            Some(Ok(d)) => d,
        };
        let mut col = column![
            text("Tous les volumes du poste, montés ou non. « Analyser » montre ce qui prend la place sur un volume monté.")
                .font(self.font)
                .size(ts(12.0))
                .color(ink.dim)
                .width(Length::Fill),
        ]
        .spacing(14);
        if disques.is_empty() {
            col = col.push(
                text("Aucun disque trouvé.")
                    .font(self.font)
                    .size(ts(13.0))
                    .color(ink.dim),
            );
        }
        for d in disques {
            col = col.push(self.storage_disque(s, d));
        }
        col = col.push(row![
            Space::new().width(Length::Fill),
            self.storage_bouton("Relire", Some(wrap(Msg::RelireDisques))),
        ]);
        col.into()
    }

    fn storage_disque<'a>(&'a self, s: &'a State, d: &'a Disque) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let mut titre = vec![ds::short_size(d.size)];
        if let Some(t) = &d.transport {
            titre.push(t.to_uppercase());
        }
        if d.amovible {
            titre.push(crate::i18n::tr("amovible").to_string());
        }
        let nom = d.model.clone().unwrap_or_else(|| d.name.clone());
        let mut tête = row![
            column![
                iced::widget::text(nom)
                    .font(self.title_font())
                    .size(ts(15.0))
                    .color(ink.fg),
                iced::widget::text(format!("{} · {}", d.path, titre.join(" · ")))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if d.amovible && d.volumes.iter().any(Volume::démontable) {
            tête = tête.push(self.storage_geste(s, "Éjecter", Geste::Éjecter(d.path.clone())));
        }
        let mut col = column![tête].spacing(10);
        if d.volumes.is_empty() {
            col = col.push(
                text("Aucun système de fichiers.")
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim),
            );
        }
        for v in &d.volumes {
            col = col.push(self.storage_volume(s, v));
        }
        let th = &self.cfg.general.theme;
        let bord = super::super::color(th.fg, 0.12);
        container(col)
            .padding(14)
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: Border {
                    color: bord,
                    width: 1.0,
                    radius: 10.0.into(),
                },
                ..Default::default()
            })
            .into()
    }

    fn storage_volume<'a>(&'a self, s: &'a State, v: &'a Volume) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let mut détail = Vec::new();
        if let Some(f) = &v.fstype {
            détail.push(f.clone());
        }
        match v.monté() {
            Some(m) if m.starts_with('/') => détail.push(tilde(Path::new(m))),
            Some(_) => {}
            None if v.contenant() => détail.push(crate::i18n::tr("chiffré, fermé").to_string()),
            None => détail.push(crate::i18n::tr("non monté").to_string()),
        }
        if v.mounts.len() > 1 {
            détail.push(crate::tr!("{n} autres montages", n = v.mounts.len() - 1));
        }
        let mut actions = row![].spacing(6).align_y(Alignment::Center);
        if let Some(m) = v.monté().filter(|m| m.starts_with('/')) {
            let m = PathBuf::from(m);
            actions =
                actions.push(self.storage_bouton("Analyser", Some(wrap(Msg::Analyser(m.clone())))));
            actions = actions.push(self.storage_bouton("Ouvrir", Some(wrap(Msg::Ouvrir(m)))));
        }
        let libre = s.en_cours.is_none();
        if v.démontable() {
            actions = actions.push(
                if s.en_cours.as_ref() == Some(&Geste::Démonter(v.device.clone())) {
                    Element::from(
                        text("En cours…")
                            .font(self.font)
                            .size(ts(12.0))
                            .color(ink.dim),
                    )
                } else {
                    self.storage_bouton(
                        "Démonter",
                        libre.then(|| wrap(Msg::Demander(Geste::Démonter(v.device.clone())))),
                    )
                },
            );
        }
        if v.montable() {
            actions = actions.push(
                if s.en_cours.as_ref() == Some(&Geste::Monter(v.device.clone())) {
                    Element::from(
                        text("En cours…")
                            .font(self.font)
                            .size(ts(12.0))
                            .color(ink.dim),
                    )
                } else {
                    self.storage_bouton(
                        "Monter le volume",
                        libre.then(|| wrap(Msg::Demander(Geste::Monter(v.device.clone())))),
                    )
                },
            );
        }
        let tête = row![
            column![
                iced::widget::text(v.nom())
                    .font(self.font)
                    .size(ts(13.0))
                    .color(ink.fg),
                iced::widget::text(détail.join(" · "))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim),
            ]
            .spacing(2)
            .width(Length::Fill),
            actions,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let mut col = column![tête].spacing(6);
        match v.espace {
            Some(e) if e.total > 0 => {
                col = col.push(self.storage_jauge(e.part(), 6.0));
                col = col.push(
                    iced::widget::text(crate::tr!(
                        "{libre} libres sur {total} · {occ} occupés",
                        libre = ds::short_size(e.avail),
                        total = ds::short_size(e.total),
                        occ = ds::short_size(e.used)
                    ))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim),
                );
            }
            _ => {
                col = col.push(
                    iced::widget::text(ds::short_size(v.size))
                        .font(self.font)
                        .size(ts(12.0))
                        .color(ink.dim),
                );
            }
        }
        col.into()
    }

    // --- Occupation ----------------------------------------------------------

    fn storage_occupation<'a>(&'a self, s: &'a State) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let Some(a) = &s.analyse else {
            return text("Lecture…")
                .font(self.font)
                .size(ts(13.0))
                .color(ink.dim)
                .into();
        };
        // Fil d'Ariane : chaque étage ramène à son dossier.
        let étapes = ariane(&a.root, &home());
        let dernier = étapes.len().saturating_sub(1);
        let mut fil = row![].spacing(2).align_y(Alignment::Center);
        for (i, (nom, chemin)) in étapes.into_iter().enumerate() {
            if i > 0 {
                fil = fil.push(
                    iced::widget::text("›")
                        .font(self.font)
                        .size(ts(13.0))
                        .color(ink.dim),
                );
            }
            let t = iced::widget::text(nom).font(self.font).size(ts(13.0));
            fil = fil.push(if i == dernier {
                Element::from(t.color(ink.fg))
            } else {
                self.focusable(
                    button(t.color(ink.accent))
                        .padding([2, 4])
                        .style(button::text)
                        .on_press(wrap(Msg::Analyser(chemin))),
                )
            });
        }
        let mut col = column![
            self.storage_choix(s),
            row![
                container(fil).width(Length::Fill).clip(true),
                self.storage_bouton("Ouvrir", Some(wrap(Msg::Ouvrir(a.root.clone())))),
                self.storage_bouton("Rafraîchir", (!a.en_cours).then(|| wrap(Msg::Rafraîchir))),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(12);
        let Some(st) = a.stats.as_deref() else {
            col = col.push(if a.échec {
                self.storage_note(
                    crate::i18n::tr("Occupation indisponible : dossier illisible.").to_string(),
                    crate::ui::tone::warning(),
                )
            } else {
                text("Calcul de l'occupation…")
                    .font(self.font)
                    .size(ts(13.0))
                    .color(ink.dim)
                    .into()
            });
            return col.into();
        };
        col = col.push(
            row![
                iced::widget::text(ds::total_line(st))
                    .font(self.title_font())
                    .size(ts(15.0))
                    .color(ink.fg)
                    .width(Length::Fill),
                iced::widget::text(if a.en_cours {
                    crate::i18n::tr("Mise à jour de l'occupation…").to_string()
                } else {
                    ds::age(ds::now(), st.computed)
                })
                .font(self.font)
                .size(ts(12.0))
                .color(ink.dim),
            ]
            .align_y(Alignment::Center),
        );
        col = col.push(self.section("Par type de fichiers"));
        col = col.push(super::super::dirstats::vue_barre(self, st, false, 1.0));
        col = col.push(super::super::dirstats::vue_légende(self, st, false, 1.0));
        col = col.push(
            row![
                container(self.section("Par dossier")).width(Length::Fill),
                self.storage_forme(s, Forme::Anneaux, "Anneaux"),
                self.storage_forme(s, Forme::Carte, "Carte"),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        if let Some(arbre) = a.arbre.as_ref().filter(|t| !t.enfants.is_empty()) {
            let th = &self.cfg.general.theme;
            let root = a.root.clone();
            col = col.push(graphe::vue(graphe::Graphe {
                arbre: arbre.clone(),
                forme: s.forme,
                accent: super::super::color(th.accent, 1.0),
                bg: super::super::color(th.bg, 1.0),
                fg: ink.fg,
                dim: ink.dim,
                font: self.font,
                ouvrir: Box::new(move |noms| {
                    wrap(Msg::Analyser(
                        noms.iter().fold(root.clone(), |p, n| p.join(n)),
                    ))
                }),
            }));
            col = col.push(
                text("Survolez pour lire un dossier, cliquez pour y entrer.")
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim),
            );
        }
        col = col.push(self.storage_dossiers(s, a, st));
        for n in ds::notes(st) {
            col = col.push(self.storage_note(n, ink.dim));
        }
        col.into()
    }

    /// Choisir le dossier analysé : le chemin saisi, le sélecteur de
    /// dossiers, et les raccourcis (dossier personnel, volumes montés).
    fn storage_choix<'a>(&'a self, s: &'a State) -> Element<'a, UiMsg> {
        let ts = crate::ui::tokens::ts;
        let champ = iced::widget::text_input(crate::i18n::tr("Dossier à analyser"), &s.saisie)
            .on_input(|t| wrap(Msg::Saisie(t)))
            .on_submit(wrap(Msg::Valider))
            .font(self.font)
            .size(ts(13.0))
            .padding([5, 10])
            .width(Length::Fill);
        let mut lieux = row![].spacing(6).align_y(Alignment::Center);
        let mut vus: Vec<PathBuf> = vec![home()];
        lieux =
            lieux.push(self.storage_bouton("Dossier personnel", Some(wrap(Msg::Analyser(home())))));
        for v in s
            .disques
            .iter()
            .flatten()
            .flatten()
            .flat_map(|d| d.volumes.iter())
        {
            let Some(m) = v.monté().filter(|m| m.starts_with('/')) else {
                continue;
            };
            let m = PathBuf::from(m);
            if vus.contains(&m) || m.starts_with("/boot") || m.as_os_str() == "/efi" {
                continue;
            }
            vus.push(m.clone());
            lieux = lieux.push(
                self.focusable(
                    button(iced::widget::text(v.nom()).font(self.font).size(ts(12.0)))
                        .padding([4, 12])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Analyser(m))),
                ),
            );
        }
        column![
            row![
                champ,
                self.storage_bouton("Analyser", Some(wrap(Msg::Valider))),
                self.storage_bouton("Choisir…", Some(wrap(Msg::Choisir))),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            lieux,
        ]
        .spacing(8)
        .into()
    }

    /// Un bouton du choix du graphique : plein quand il est choisi.
    fn storage_forme<'a>(&self, s: &State, f: Forme, label: &str) -> Element<'a, UiMsg> {
        let b = button(
            iced::widget::text(crate::i18n::tr(label).to_string())
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0)),
        )
        .padding([4, 12])
        .on_press(wrap(Msg::Forme(f)));
        self.focusable(if s.forme == f {
            b.style(button::primary)
        } else {
            b.style(button::secondary)
        })
    }

    fn storage_dossiers<'a>(
        &'a self,
        s: &'a State,
        a: &'a Analyse,
        st: &'a Stats,
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let total = st.size.max(1) as f32;
        let mut col = column![].spacing(6);
        let sous_maison = a.root.starts_with(home()) && a.root != home();
        let th = &self.cfg.general.theme;
        let neutre = super::super::color(th.fg, 0.25);
        let mut montrés = 0;
        for c in st.children.iter().filter(|c| c.tally.size > 0).take(LIGNES) {
            montrés += 1;
            let chemin = a.root.join(&c.name);
            let nom = self.focusable(
                button(
                    iced::widget::text(c.name.clone())
                        .font(self.font)
                        .size(ts(13.0))
                        .color(ink.fg)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding([2, 4])
                .style(button::text)
                .on_press(wrap(Msg::Entrer(c.name.clone()))),
            );
            // Corbeille : sous le dossier personnel seulement (le reste n'est
            // pas à l'utilisateur).
            let corbeille: Element<'a, UiMsg> = if sous_maison || a.root == home() {
                self.storage_geste(s, "Corbeille…", Geste::Corbeille(chemin.clone()))
            } else {
                Space::new().into()
            };
            // La couleur de sa branche dans le graphique.
            let teinte = a
                .arbre
                .as_ref()
                .and_then(|t| t.enfants.iter().position(|e| e.name == c.name))
                .map_or(neutre, |i| graphe::couleur_branche(i, 1, th.accent, th.bg));
            let pastille =
                container(Space::new().width(10).height(10)).style(move |_| container::Style {
                    background: Some(teinte.into()),
                    border: Border::default().rounded(3),
                    ..Default::default()
                });
            col = col.push(
                row![
                    pastille,
                    container(nom).width(Length::FillPortion(3)).clip(true),
                    container(self.storage_jauge(c.tally.size as f32 / total, 6.0))
                        .width(Length::FillPortion(3)),
                    iced::widget::text(ds::short_size(c.tally.size))
                        .font(self.font)
                        .size(ts(13.0))
                        .color(ink.fg)
                        .width(80)
                        .align_x(iced::alignment::Horizontal::Right),
                    iced::widget::text(ds::percent(c.tally.size, st.size))
                        .font(self.font)
                        .size(ts(12.0))
                        .color(ink.dim)
                        .width(44)
                        .align_x(iced::alignment::Horizontal::Right),
                    self.storage_bouton("Ouvrir", Some(wrap(Msg::Ouvrir(chemin)))),
                    corbeille,
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        // Le reste en une ligne : sous-dossiers au-delà, fichiers posés là.
        let (mut n, mut t) = (0u64, 0u64);
        for c in st
            .children
            .iter()
            .filter(|c| c.tally.size > 0)
            .skip(montrés)
        {
            n += 1;
            t += c.tally.size;
        }
        if let Some((k, tally)) = st.other_children {
            n += k;
            t += tally.size;
        }
        let mut reste = Vec::new();
        if n > 0 {
            reste.push(crate::tr!(
                "{n} autres dossiers : {size}",
                n = n,
                size = ds::short_size(t)
            ));
        }
        if st.loose.size > 0 {
            reste.push(crate::tr!(
                "Fichiers de ce dossier : {size}",
                size = ds::short_size(st.loose.size)
            ));
        }
        if montrés == 0 && reste.is_empty() {
            col = col.push(
                text("Aucun sous-dossier.")
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim),
            );
        }
        if !reste.is_empty() {
            col = col.push(self.storage_note(reste.join(" · "), ink.dim));
        }
        col.into()
    }

    // --- Ménage --------------------------------------------------------------

    fn storage_menage<'a>(&'a self, s: &'a State) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let Some(r) = &s.relevé else {
            return text("Relevé de ce qui peut être repris…")
                .font(self.font)
                .size(ts(13.0))
                .color(ink.dim)
                .into();
        };
        let mut col = column![
            row![
                iced::widget::text(crate::tr!(
                    "Place à reprendre : {size}",
                    size = ds::short_size(
                        r.total() + s.zones.as_ref().map_or(0, Zones::total)
                    )
                ))
                .font(self.title_font())
                .size(ts(15.0))
                .color(ink.fg)
                .width(Length::Fill),
                if s.relevé_en_cours || s.zones_en_cours {
                    Element::from(
                        text("Relevé…")
                            .font(self.font)
                            .size(ts(12.0))
                            .color(ink.dim),
                    )
                } else {
                    let tout = tout_le_ménage(r, s.zones.as_ref());
                    let mut boutons = row![].spacing(6).align_y(Alignment::Center);
                    if tout.is_empty() {
                        boutons = boutons.push(self.storage_bouton("Tout nettoyer…", None));
                    } else {
                        boutons = boutons.push(self.storage_geste(
                            s,
                            "Tout nettoyer…",
                            Geste::ToutNettoyer(tout),
                        ));
                    }
                    // pendant la confirmation, « Relire » changerait la
                    // liste à nettoyer
                    let relire = (s.en_cours.is_none()
                        && !matches!(s.confirmer, Some(Geste::ToutNettoyer(_))))
                    .then(|| wrap(Msg::RelireMénage));
                    boutons
                        .push(self.storage_bouton("Relire", relire))
                        .into()
                },
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text("Rien ici ne touche à vos documents : ce sont des copies que les applications et le système refont au besoin. Chaque geste se confirme.")
                .font(self.font)
                .size(ts(12.0))
                .color(ink.dim)
                .width(Length::Fill),
        ]
        .spacing(12);
        let (agents, autres): (Vec<_>, Vec<_>) = r
            .éléments
            .iter()
            .partition(|e| matches!(e.genre, Genre::Agent(..)));
        let (système, caches): (Vec<_>, Vec<_>) = autres
            .into_iter()
            .partition(|e| !matches!(e.genre, Genre::Cache(_)));
        col = col.push(self.section("Corbeille, vignettes et système"));
        for e in système {
            col = col.push(self.storage_élément(s, e));
        }
        if !caches.is_empty() {
            col = col.push(self.section("Caches des applications"));
            for e in caches {
                col = col.push(self.storage_élément(s, e));
            }
            let (n, t) = r.autres_caches;
            if n > 0 {
                col = col.push(self.storage_note(
                    crate::tr!(
                        "{n} autres caches, plus petits : {size}",
                        n = n,
                        size = ds::short_size(t)
                    ),
                    ink.dim,
                ));
            }
        }
        col = col.push(self.section("Zones de compilation"));
        col = col.push(self.storage_note(
            crate::i18n::tr("Ce que les outils de construction refont à la demande (dossiers marqués CACHEDIR.TAG : cibles cargo, caches d'outils). Vider debug garde les binaires release.").to_string(),
            ink.dim,
        ));
        match &s.zones {
            None => {
                col = col.push(self.storage_note(
                    crate::i18n::tr("Recherche des zones de compilation…").to_string(),
                    ink.dim,
                ));
            }
            Some(z) => {
                if z.zones.is_empty() {
                    col = col.push(
                        self.storage_note(
                            crate::i18n::tr(
                                "Aucune zone de compilation dans le dossier personnel.",
                            )
                            .to_string(),
                            ink.dim,
                        ),
                    );
                }
                for zone in &z.zones {
                    col = col.push(self.storage_zone(s, zone));
                }
                let (n, t) = z.autres;
                if n > 0 {
                    col = col.push(self.storage_note(
                        crate::tr!(
                            "{n} autres zones, plus petites : {size}",
                            n = n,
                            size = ds::short_size(t)
                        ),
                        ink.dim,
                    ));
                }
                if !z.complet {
                    col = col.push(self.storage_note(
                        crate::i18n::tr("Recherche arrêtée au bout de 30 s : d'autres zones peuvent exister.")
                            .to_string(),
                        crate::ui::tone::warning(),
                    ));
                }
            }
        }
        if !agents.is_empty() {
            col = col.push(self.section("Agents de code"));
            for e in agents {
                col = col.push(self.storage_élément(s, e));
            }
        }
        col.into()
    }

    /// Une zone de compilation : chemin, sorte, dernière utilisation,
    /// poids (dont `debug`) et ses gestes.
    fn storage_zone<'a>(&'a self, s: &'a State, z: &'a Zone) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let sorte = match z.sorte {
            Sorte::Cargo => crate::i18n::tr("Cible cargo"),
            Sorte::Autre => crate::i18n::tr("Cache d'outil"),
        };
        let mut aides = vec![sorte.to_string()];
        if let Some(t) = z.utilisée {
            aides.push(crate::tr!(
                "écrite {ago}",
                ago = crate::backup::ago_text(ds::now() - t)
            ));
        }
        let mut gauche = column![
            iced::widget::text(tilde(&z.chemin))
                .font(self.font)
                .size(ts(13.0))
                .color(ink.fg),
            iced::widget::text(aides.join(" · "))
                .font(self.font)
                .size(ts(12.0))
                .color(ink.dim),
        ]
        .spacing(2)
        .width(Length::Fill);
        if let Some(why) = &z.empêché {
            gauche = gauche.push(
                iced::widget::text(why.clone())
                    .font(self.font)
                    .size(ts(12.0))
                    .color(crate::ui::tone::warning()),
            );
        }
        let taille = if z.minimum {
            crate::tr!("au moins {size}", size = ds::short_size(z.taille))
        } else {
            ds::short_size(z.taille)
        };
        let mut tailles = column![
            iced::widget::text(taille)
                .font(self.font)
                .size(ts(13.0))
                .color(ink.fg)
        ]
        .align_x(Alignment::End);
        // « Vider debug » quand debug n'est pas toute la zone
        let debug = z.debug.filter(|d| *d > 0 && *d < z.taille);
        if let Some(d) = debug {
            tailles = tailles.push(
                iced::widget::text(crate::tr!("dont debug {size}", size = ds::short_size(d)))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.accent),
            );
        }
        let tout = Geste::Nettoyer(Genre::Zone {
            chemin: z.chemin.clone(),
            debug_seul: false,
        });
        let actions: Element<'a, UiMsg> = if z.empêché.is_some() {
            Space::new().into()
        } else if debug.is_some() {
            let dbg = Geste::Nettoyer(Genre::Zone {
                chemin: z.chemin.clone(),
                debug_seul: true,
            });
            // une confirmation à la fois : l'autre bouton s'efface
            if s.confirmer.as_ref() == Some(&dbg) || s.en_cours.as_ref() == Some(&dbg) {
                self.storage_geste(s, "Vider debug…", dbg)
            } else if s.confirmer.as_ref() == Some(&tout) || s.en_cours.as_ref() == Some(&tout) {
                self.storage_geste(s, "Tout retirer…", tout)
            } else {
                row![
                    self.storage_geste(s, "Vider debug…", dbg),
                    self.storage_geste(s, "Tout retirer…", tout),
                ]
                .spacing(6)
                .into()
            }
        } else {
            self.storage_geste(s, "Retirer…", tout)
        };
        row![gauche, tailles, actions]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
    }

    fn storage_élément<'a>(
        &'a self, s: &'a State, e: &'a menage::Élément
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let ts = crate::ui::tokens::ts;
        let (titre, aide, geste): (String, String, &str) = match &e.genre {
            Genre::Corbeille => (
                crate::i18n::tr("Corbeille").to_string(),
                crate::i18n::tr("Ce qui a été mis à la corbeille, sur tous les disques montés.")
                    .to_string(),
                "Vider…",
            ),
            Genre::Vignettes => (
                crate::i18n::tr("Vignettes").to_string(),
                crate::i18n::tr("Aperçus des images et des vidéos, refaits à l'affichage.")
                    .to_string(),
                "Effacer…",
            ),
            Genre::Cache(nom) => (
                nom.clone(),
                e.chemin.as_deref().map(tilde).unwrap_or_default(),
                "Effacer…",
            ),
            Genre::Paquets => (
                crate::i18n::tr("Cache des paquets").to_string(),
                crate::tr!(
                    "Paquets téléchargés par pacman : les {k} dernières versions de chaque paquet sont gardées.",
                    k = menage::PAQUETS_GARDÉS
                ),
                "Nettoyer…",
            ),
            Genre::Journaux => (
                crate::i18n::tr("Journaux du système").to_string(),
                crate::i18n::tr("Journaux de systemd : les 500 Mo les plus récents sont gardés.")
                    .to_string(),
                "Réduire…",
            ),
            Genre::Agent(a, p) => agent_textes(*a, *p),
            // rendues par storage_zone
            Genre::Zone { chemin, .. } => (tilde(chemin), String::new(), "Retirer…"),
        };
        let mut aides = vec![aide];
        if e.root {
            aides.push(crate::i18n::tr("demande le mot de passe administrateur").to_string());
        }
        let taille = if e.minimum {
            crate::tr!("au moins {size}", size = ds::short_size(e.taille))
        } else {
            ds::short_size(e.taille)
        };
        let repris = e
            .repris
            .filter(|r| *r != e.taille)
            .map(|r| crate::tr!("{size} à reprendre", size = ds::short_size(r)));
        let action: Element<'a, UiMsg> = match &e.empêché {
            Some(_) => Space::new().into(),
            None if e.repris == Some(0) || (e.repris.is_none() && e.taille == 0) => {
                text("Rien à reprendre")
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.dim)
                    .into()
            }
            None => self.storage_geste(s, geste, Geste::Nettoyer(e.genre.clone())),
        };
        let mut gauche = column![
            iced::widget::text(titre)
                .font(self.font)
                .size(ts(13.0))
                .color(ink.fg),
            iced::widget::text(aides.join(" · "))
                .font(self.font)
                .size(ts(12.0))
                .color(ink.dim),
        ]
        .spacing(2)
        .width(Length::Fill);
        if let Some(why) = &e.empêché {
            gauche = gauche.push(
                iced::widget::text(why.clone())
                    .font(self.font)
                    .size(ts(12.0))
                    .color(crate::ui::tone::warning()),
            );
        }
        let mut tailles = column![
            iced::widget::text(taille)
                .font(self.font)
                .size(ts(13.0))
                .color(ink.fg)
        ]
        .align_x(Alignment::End);
        if let Some(r) = repris {
            tailles = tailles.push(
                iced::widget::text(r)
                    .font(self.font)
                    .size(ts(12.0))
                    .color(ink.accent),
            );
        }
        row![gauche, tailles, action]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
    }
}

/// Titre, aide et geste d'une part d'agent de code.
fn agent_textes(a: Agent, p: Part) -> (String, String, &'static str) {
    use crate::menage::agents as ag;
    let tr = |m: &str| crate::i18n::tr(m).to_string();
    match p {
        Part::Versions => (
            crate::tr!("{agent} : anciennes versions", agent = a.nom()),
            tr("La version en service et celles des sessions ouvertes restent."),
            "Retirer…",
        ),
        Part::Conversations => (
            crate::tr!(
                "{agent} : conversations de plus de {n} jours",
                agent = a.nom(),
                n = ag::CONVERSATIONS_JOURS
            ),
            tr(
                "Historique des sessions, qu'on ne pourra plus reprendre ; la mémoire des projets et les réglages restent.",
            ),
            "Retirer…",
        ),
        Part::Temporaires => (
            crate::tr!("{agent} : fichiers des sessions finies", agent = a.nom()),
            crate::tr!(
                "Dossiers de travail des sessions inactives depuis {n} jours (dans /tmp, en mémoire vive).",
                n = ag::TEMPORAIRES_JOURS
            ),
            "Retirer…",
        ),
        Part::Journaux => (
            crate::tr!(
                "{agent} : journaux de plus de {n} jours",
                agent = a.nom(),
                n = ag::JOURNAUX_JOURS
            ),
            tr("Journaux de fonctionnement et traces des échanges avec le modèle."),
            "Retirer…",
        ),
    }
}

/// Un état d'exemple pour l'aperçu (`hyprdesk preview`, scènes
/// `stockage*`) : deux disques neutres, un dossier personnel et un ménage
/// inventés — rien du poste dans une capture.
pub(in crate::ui) fn demo(s: &mut State) {
    use crate::volumes::Espace;
    const G: u64 = 1 << 30;
    let vol = |device: &str,
               name: &str,
               label: Option<&str>,
               fstype: &str,
               size: u64,
               mounts: &[&str],
               used: u64| Volume {
        device: device.into(),
        name: name.into(),
        label: label.map(Into::into),
        fstype: Some(fstype.into()),
        size,
        mounts: mounts.iter().map(|m| m.to_string()).collect(),
        espace: (!mounts.is_empty()).then_some(Espace {
            total: size,
            used,
            avail: size - used,
        }),
    };
    s.disques = Some(Ok(vec![
        Disque {
            name: "nvme0n1".into(),
            path: "/dev/nvme0n1".into(),
            model: Some("NVMe SSD 2TB".into()),
            size: 2000 * G,
            transport: Some("nvme".into()),
            amovible: false,
            volumes: vec![
                vol(
                    "/dev/nvme0n1p1",
                    "nvme0n1p1",
                    None,
                    "vfat",
                    G,
                    &["/boot"],
                    G / 5,
                ),
                vol(
                    "/dev/nvme0n1p2",
                    "nvme0n1p2",
                    None,
                    "btrfs",
                    1860 * G,
                    &["/", "/home"],
                    1240 * G,
                ),
            ],
        },
        Disque {
            name: "sda".into(),
            path: "/dev/sda".into(),
            model: Some("SATA HDD 8TB".into()),
            size: 8000 * G,
            transport: Some("sata".into()),
            amovible: false,
            volumes: vec![vol(
                "/dev/sda1",
                "sda1",
                Some("Archives"),
                "ext4",
                8000 * G,
                &[],
                0,
            )],
        },
        Disque {
            name: "sdb".into(),
            path: "/dev/sdb".into(),
            model: Some("USB Flash Drive".into()),
            size: 128 * G,
            transport: Some("usb".into()),
            amovible: true,
            volumes: vec![vol(
                "/dev/sdb1",
                "sdb1",
                Some("KEY"),
                "exfat",
                128 * G,
                &["/run/media/demo/KEY"],
                118 * G,
            )],
        },
    ]));
    let t = |size: u64, files: u64| ds::Tally { size, files };
    let child = |name: &str, size: u64, files: u64| ds::Child {
        name: name.into(),
        tally: t(size, files),
    };
    let parts = [
        (ds::Category::Images, 92 * G, 48_210),
        (ds::Category::Videos, 310 * G, 1_204),
        (ds::Category::Audio, 41 * G, 9_870),
        (ds::Category::Documents, 18 * G, 12_455),
        (ds::Category::Code, 64 * G, 402_118),
        (ds::Category::Archives, 57 * G, 931),
        (ds::Category::Other, 160 * G, 210_330),
    ];
    let size: u64 = parts.iter().map(|p| p.1).sum();
    let files: u64 = parts.iter().map(|p| p.2).sum();
    let st = Stats {
        root: home().to_string_lossy().into_owned(),
        computed: ds::now() - 600,
        took_ms: 4200,
        root_mtime: 0,
        files,
        dirs: 61_402,
        size,
        disk: size,
        categories: parts
            .iter()
            .map(|&(category, s, f)| ds::Share {
                category,
                tally: t(s, f),
            })
            .collect(),
        children: vec![
            child("Vidéos", 318 * G, 1_310),
            child(".cache", 152 * G, 218_000),
            child("Projets", 98 * G, 410_220),
            child("Images", 90 * G, 47_800),
            child("Téléchargements", 61 * G, 2_104),
            child("Musique", 42 * G, 9_900),
            child("Documents", 19 * G, 12_400),
            child(".local", 12 * G, 18_000),
        ],
        other_children: Some((14, t(2 * G, 3_000))),
        loose: t(G / 3, 24),
        stop: None,
        too_deep: 0,
        other_fs: 1,
        unreadable: 0,
        links: 120,
    };
    // L'arbre des graphiques : les mêmes dossiers, quelques niveaux
    // dessous (tailles en Go, le reste en fichiers posés là).
    fn n(name: &str, go: f64, enfants: Vec<Arbre>) -> Arbre {
        Arbre {
            name: name.into(),
            size: (go * (1u64 << 30) as f64) as u64,
            enfants,
        }
    }
    let série = |préfixe: &str, tailles: &[f64]| -> Vec<Arbre> {
        tailles
            .iter()
            .enumerate()
            .map(|(i, &t)| n(&format!("{préfixe} {}", i + 1), t, vec![]))
            .collect()
    };
    let arbre = n(
        &st.root,
        size as f64 / G as f64,
        vec![
            n(
                "Vidéos",
                318.0,
                vec![
                    n(
                        "Films",
                        160.0,
                        série("Film", &[38.0, 31.0, 27.0, 22.0, 18.0]),
                    ),
                    n(
                        "Séries",
                        104.0,
                        vec![
                            n(
                                "Saison 1",
                                52.0,
                                série("Épisode", &[9.0, 9.0, 8.0, 8.0, 7.0]),
                            ),
                            n("Saison 2", 44.0, série("Épisode", &[8.0, 8.0, 7.0, 7.0])),
                        ],
                    ),
                    n("Montages", 40.0, série("Projet", &[18.0, 12.0, 6.0])),
                ],
            ),
            n(
                ".cache",
                152.0,
                vec![
                    n(
                        "cargo-target",
                        64.0,
                        vec![n("debug", 41.0, vec![]), n("release", 22.0, vec![])],
                    ),
                    n("yay", 12.0, série("paquet", &[4.0, 3.0, 2.0])),
                    n("mozilla", 2.0, vec![]),
                ],
            ),
            n(
                "Projets",
                98.0,
                vec![
                    n(
                        "site",
                        34.0,
                        vec![n("node_modules", 22.0, vec![]), n("public", 9.0, vec![])],
                    ),
                    n(
                        "appli",
                        30.0,
                        vec![n("target", 24.0, vec![]), n("assets", 4.0, vec![])],
                    ),
                    n("notes", 6.0, vec![]),
                ],
            ),
            n(
                "Images",
                90.0,
                série("Album", &[30.0, 22.0, 18.0, 11.0, 6.0]),
            ),
            n("Téléchargements", 61.0, série("iso", &[24.0, 16.0, 9.0])),
            n(
                "Musique",
                42.0,
                série("Artiste", &[12.0, 10.0, 8.0, 6.0, 4.0]),
            ),
            n("Documents", 19.0, série("Classeur", &[8.0, 5.0, 3.0])),
            n(".local", 12.0, vec![n("share", 10.0, vec![])]),
        ],
    );
    s.n += 1;
    s.analyse = Some(Analyse {
        root: home(),
        arbre: Some(Arc::new(arbre)),
        stats: Some(Arc::new(st)),
        périmé: false,
        en_cours: false,
        échec: false,
        n: s.n,
        jeton: Arc::new(()),
    });
    let cache = menage::dossier_cache();
    let élément =
        |genre: Genre, taille: u64, repris: Option<u64>, root: bool, empêché: Option<&str>| {
            menage::Élément {
                chemin: match &genre {
                    Genre::Cache(n) => Some(cache.join(n)),
                    _ => None,
                },
                genre,
                taille,
                repris,
                empêché: empêché.map(|e| crate::i18n::tr(e).to_string()),
                root,
                minimum: false,
            }
        };
    s.relevé = Some(Relevé {
        éléments: vec![
            élément(Genre::Corbeille, 3 * G + G / 2, None, false, None),
            élément(Genre::Vignettes, G + G / 4, None, false, None),
            élément(Genre::Paquets, 21 * G, Some(14 * G), true, None),
            élément(Genre::Journaux, 4 * G, Some(3 * G + G / 2), true, None),
            élément(
                Genre::Cache("cargo-target".into()),
                64 * G,
                None,
                false,
                None,
            ),
            élément(Genre::Cache("yay".into()), 12 * G, None, false, None),
            élément(
                Genre::Cache("projet-worktree".into()),
                9 * G,
                None,
                false,
                Some("Dépôt Git : il peut porter du travail, à retirer à la main."),
            ),
            élément(Genre::Cache("mozilla".into()), 2 * G, None, false, None),
            élément(Genre::Cache("pip".into()), G / 2, None, false, None),
            élément(
                Genre::Agent(Agent::ClaudeCode, Part::Versions),
                3 * G / 4,
                None,
                false,
                None,
            ),
            élément(
                Genre::Agent(Agent::ClaudeCode, Part::Conversations),
                G / 3,
                None,
                false,
                None,
            ),
            élément(
                Genre::Agent(Agent::ClaudeCode, Part::Temporaires),
                G + G / 2,
                None,
                false,
                None,
            ),
            élément(
                Genre::Agent(Agent::Codex, Part::Versions),
                G,
                None,
                false,
                None,
            ),
            élément(
                Genre::Agent(Agent::Codex, Part::Conversations),
                G / 4,
                None,
                false,
                None,
            ),
        ],
        autres_caches: (23, G / 3),
    });
    s.relevé_en_cours = false;
    let maintenant = ds::now();
    let zone = |chemin: &str, sorte, taille, debug, jours: i64, empêché: Option<&str>| Zone {
        chemin: PathBuf::from(chemin),
        sorte,
        taille,
        debug,
        minimum: false,
        utilisée: Some(maintenant - jours * 86_400),
        empêché: empêché.map(|e| crate::i18n::tr(e).to_string()),
    };
    s.zones = Some(Zones {
        zones: vec![
            zone(
                "/home/alex/dev/atelier/target",
                Sorte::Cargo,
                212 * G,
                Some(204 * G),
                0,
                Some("Compilation en cours : à reprendre une fois finie."),
            ),
            zone(
                "/home/alex/dev/ancien-projet/target",
                Sorte::Cargo,
                96 * G,
                Some(91 * G),
                63,
                None,
            ),
            zone(
                "/home/alex/dev/jeu/target",
                Sorte::Cargo,
                31 * G,
                Some(29 * G),
                4,
                None,
            ),
            zone(
                "/home/alex/.npm/_cacache",
                Sorte::Autre,
                18 * G,
                None,
                2,
                None,
            ),
            zone(
                "/home/alex/.cargo/registry",
                Sorte::Autre,
                2 * G,
                None,
                1,
                None,
            ),
        ],
        autres: (41, 3 * G),
        complet: true,
    });
    s.zones_en_cours = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fil_d_ariane() {
        let h = Path::new("/home/u");
        let f = |p: &str| -> Vec<String> {
            ariane(Path::new(p), h)
                .into_iter()
                .map(|(n, _)| n)
                .collect()
        };
        assert_eq!(f("/home/u"), ["Dossier personnel"]);
        assert_eq!(
            f("/home/u/Images/2026"),
            ["Dossier personnel", "Images", "2026"]
        );
        assert_eq!(f("/run/media/u/T7"), ["/", "run", "media", "u", "T7"]);
        assert_eq!(f("/"), ["/"]);
        let a = ariane(Path::new("/home/u/Images/2026"), h);
        assert_eq!(a[1].1, PathBuf::from("/home/u/Images"));
        // Un dossier qui commence comme le dossier personnel n'y est pas.
        assert_eq!(f("/home/uu"), ["/", "home", "uu"]);
    }

    #[test]
    fn gestes_a_confirmer() {
        assert!(Geste::Nettoyer(Genre::Corbeille).à_confirmer());
        assert!(Geste::Corbeille(PathBuf::from("/x")).à_confirmer());
        assert!(!Geste::Monter("/dev/sdb1".into()).à_confirmer());
        assert!(!Geste::Démonter("/dev/sdb1".into()).à_confirmer());
    }
}
