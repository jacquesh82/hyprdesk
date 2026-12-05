//! Paquet intégré « Index de fichiers » : la recherche `:f` du lanceur
//! (`crate::fileindex`) — racines (éditeur graphique), exclusions par nom et
//! par expression régulière, type de fichiers (extensions, taille max),
//! rescan de sûreté, état du démon et emplacement/taille du snapshot.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::futures::{SinkExt, Stream};
use iced::widget::{button, column, radio, row, text_input};
use iced::{Alignment, Element, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "index",
    label: "Index de fichiers",
    icon: "system-search",
    summary: "Recherche :f du lanceur : racines, exclusions, type de fichiers, état du démon.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Index(m)))
}

/// L'état du démon, relu du JSON de `hyprdesk index status`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusView {
    /// "scan" (premier parcours ou rescan), "chargement" (snapshot), "pret",
    /// "decharge" (en veille après inactivité, `files` = dernier compte),
    /// "attente".
    pub phase: String,
    /// Fichiers indexés (index chargé).
    pub files: u64,
    /// Entrées vues pendant le scan en cours.
    pub progression: u64,
    /// Racines et leur type de FS.
    pub volumes: Vec<(String, String)>,
    /// Racines effectivement sous veille inotify.
    pub watched: usize,
    /// Emplacement du snapshot.
    pub snapshot: String,
    /// Taille du snapshot sur disque (octets).
    pub snapshot_size: u64,
    /// Dossiers sous watch inotify et leur plafond (0 : démon antérieur
    /// qui ne les annonce pas).
    pub watches: u64,
    pub watch_cap: u64,
    /// Profil de ressources du démon (vide : démon antérieur à MLG-465).
    pub ressources: String,
    /// Où vit l'index chargé : « ram », « disk » (vide : démon antérieur à
    /// MLG-501).
    pub stockage: String,
    /// Cgroup du démon (`None` : démon antérieur à MLG-522, ou hors cgroup
    /// v2) ; en boîte, le message qui porte l'état reste petit.
    pub cgroup: Option<Box<CgroupView>>,
}

/// Plafonds du cgroup du démon (MLG-522).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CgroupView {
    /// Unité systemd du cgroup.
    pub unite: String,
    /// Le cgroup est une unité au démon (sa scope), pas celle de la session.
    pub a_lui: bool,
    /// Plafond processeur, en % d'un cœur.
    pub quota_cpu: Option<u64>,
    /// Seuil mémoire haut, en octets.
    pub memoire_haute: Option<u64>,
}

pub fn parse_status(json: &str) -> Option<StatusView> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    Some(StatusView {
        phase: v["phase"].as_str().unwrap_or("?").to_string(),
        files: v["fichiers"].as_u64().unwrap_or(0),
        progression: v["progression"].as_u64().unwrap_or(0),
        volumes: v["volumes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| {
                        Some((
                            x["root"].as_str()?.to_string(),
                            x["fs"].as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        watched: v["veilles"].as_array().map(|a| a.len()).unwrap_or(0),
        snapshot: v["snapshot"].as_str().unwrap_or_default().to_string(),
        snapshot_size: v["snapshot_size"].as_u64().unwrap_or(0),
        watches: v["surveillances"].as_u64().unwrap_or(0),
        watch_cap: v["plafond_surveillances"].as_u64().unwrap_or(0),
        ressources: v["ressources"].as_str().unwrap_or_default().to_string(),
        stockage: v["stockage"].as_str().unwrap_or_default().to_string(),
        cgroup: v["cgroup"]["unite"].as_str().map(|u| {
            Box::new(CgroupView {
                unite: u.to_string(),
                a_lui: v["cgroup"]["a_lui"].as_bool().unwrap_or(false),
                quota_cpu: v["cgroup"]["quota_cpu"].as_u64(),
                memoire_haute: v["cgroup"]["memoire_haute"].as_u64(),
            })
        }),
    })
}

/// L'indicateur porté par la loupe du dock : prêt (pastille d'accent) ou
/// scan en cours (pastille ambrée) ; démon arrêté = pas de pastille.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) enum IndexInk {
    Ready,
    Scan,
}

/// Flux de l'état du démon : la loupe du dock porte l'indicateur, la page
/// Réglages se met à jour au passage. Relu toutes les 5 s pendant un scan,
/// 10 s sinon ; envoyé seulement quand il change (MLG-136).
pub fn status_stream() -> impl Stream<Item = UiMsg> {
    iced::stream::channel(
        4,
        async move |mut out: iced::futures::channel::mpsc::Sender<UiMsg>| {
            let mut last: Option<Option<StatusView>> = None;
            loop {
                let rep = tokio::task::spawn_blocking(|| {
                    crate::fileindex::proto::request(&crate::fileindex::proto::Request::Status)
                })
                .await
                .unwrap_or_else(|e| Err(format!("{e}")));
                let st = match rep {
                    Ok(crate::fileindex::proto::Reply::Status(j)) => parse_status(&j),
                    _ => None,
                };
                let scanning = st.as_ref().is_some_and(|s| s.phase == "scan");
                if last.as_ref() != Some(&st) {
                    last = Some(st.clone());
                    let _ = out.send(UiMsg::IndexStatus(st)).await;
                }
                let wait = if scanning { 5 } else { 10 };
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            }
        },
    )
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Réponse du démon ; None : injoignable (pas encore démarré).
    pub status: Option<StatusView>,
    /// Racines indexées en cours d'édition (éditeur graphique).
    pub roots: Vec<String>,
    pub root_draft: String,
    /// Exclusions par nom (texte, valeurs séparées par des virgules).
    pub exclude_text: String,
    /// Exclusions par expression régulière (éditeur, validées à l'ajout).
    pub regexes: Vec<String>,
    pub regex_draft: String,
    /// Type de fichiers : extensions exclues (texte), catégories exclues
    /// (noms) et taille max (Mio).
    pub ext_text: String,
    pub cats_excl: Vec<String>,
    pub max_text: String,
    /// Rescan de sûreté (secondes).
    pub interval_text: String,
    /// Retour inline : info (accent) et erreur (ambre).
    pub info: Option<String>,
    pub erreur: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// État du démon lu (None : pas de démon).
    Loaded(Option<StatusView>),
    RootDraft(String),
    RootAdd,
    RootRemove(usize),
    Exclude(String),
    RegexDraft(String),
    RegexAdd,
    RegexRemove(usize),
    ExtText(String),
    /// Bascule une catégorie exclue de l'indexation.
    CatToggle(String),
    MaxText(String),
    Interval(String),
    /// Démon lancé avec hyprdesk (`index_autostart`), appliqué aussitôt.
    Autostart(bool),
    /// Profil de consommation (`index_resources`) : enregistré, et le
    /// démon en route est relancé avec lui.
    Ressources(crate::fileindex::Ressources),
    /// Où vit l'index (`index_storage`) : enregistré, et le démon en route
    /// est relancé avec lui.
    Stockage(crate::fileindex::Stockage),
    /// Applique tous les champs aux réglages ; le démon reprendra les
    /// réglages à son prochain démarrage (il est arrêté au passage).
    Appliquer,
    /// Rescan complet demandé au démon en place.
    Reindexer,
    /// Démarre le démon maintenant (réglages résolus, comme au premier :f).
    Demarrer,
    /// Relit l'état après une action.
    Refresh,
}

/// Valeurs séparées par des virgules, sans vides.
fn liste(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}

/// Lit l'état du démon, hors du thread UI.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| {
                crate::fileindex::proto::request(&crate::fileindex::proto::Request::Status)
            })
            .await
            .unwrap_or_else(|e| Err(format!("{e}")))
        },
        |rep| {
            let st = match rep {
                Ok(crate::fileindex::proto::Reply::Status(j)) => parse_status(&j),
                Ok(crate::fileindex::proto::Reply::Err(m)) => {
                    tracing::warn!("{}", crate::tr!("index : {m}", m = m));
                    None
                }
                Err(_) => None,
                Ok(_) => None,
            };
            wrap(Msg::Loaded(st))
        },
    )
}

/// Champs remplis depuis les réglages à l'entrée sur la page.
pub(in crate::ui) fn init_fields(app: &mut App) {
    let Some(p) = app.panel.as_mut() else {
        return;
    };
    let s = &mut p.index;
    s.roots = app.settings.index_paths.clone().unwrap_or_default();
    s.root_draft = String::new();
    s.exclude_text = app
        .settings
        .index_exclude
        .as_ref()
        .map(|l| l.join(", "))
        .unwrap_or_default();
    s.regexes = app.settings.index_exclude_regex.clone().unwrap_or_default();
    s.regex_draft = String::new();
    s.ext_text = app
        .settings
        .index_exclude_ext
        .as_ref()
        .map(|l| l.join(", "))
        .unwrap_or_default();
    s.cats_excl = app.settings.index_exclude_cat.clone().unwrap_or_default();
    s.max_text = app
        .settings
        .index_max_size
        .filter(|v| *v > 0)
        .map(|v| v.to_string())
        .unwrap_or_default();
    s.interval_text = app
        .settings
        .index_interval
        .map(|v| v.to_string())
        .unwrap_or_default();
    s.info = None;
    s.erreur = None;
}

impl App {
    pub(in crate::ui) fn index_page(&self) -> Element<'_, UiMsg> {
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let ambre = crate::ui::tone::warning();
        let Some(s) = self.panel.as_ref().map(|p| &p.index) else {
            return text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim)
                .into();
        };
        let mut col = column![self.section("Recherche de fichiers (:f)")].spacing(10);
        col = col.push(
            text("Le lanceur indexe vos fichiers (nom, type, chemin, taille) pour répondre dès la première lettre : « :f » puis un mot. Un démon tourne en arrière-plan, tenu à jour par inotify et un rescan périodique.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );

        // — État —
        col = col.push(self.section("État"));
        match &s.status {
            None => {
                col = col.push(
                    text("Démon d'index arrêté : il démarre avec hyprdesk (réglage ci-dessous) ou au premier « :f » dans le lanceur, ou maintenant :")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
                col = col.push(
                    self.focusable(
                        button(
                            text("Démarrer l'indexation")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0)),
                        )
                        .padding([6, 14])
                        .on_press(wrap(Msg::Demarrer)),
                    ),
                );
            }
            Some(st) if st.phase == "chargement" => {
                col = col.push(
                    text("Chargement de l'index…")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg),
                );
            }
            Some(st) if st.phase == "scan" => {
                col = col.push(
                    text(crate::tr!(
                        "Indexation en cours… ({n} fichiers vus)",
                        n = st.progression
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                );
            }
            Some(st) => {
                if st.phase == "pret" {
                    col = col.push(
                        text(crate::tr!("Index prêt : {n} fichiers", n = st.files))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                    );
                } else if st.phase == "decharge" {
                    col = col.push(
                        text(crate::tr!(
                            "Index en veille : {n} fichiers, rechargé à la prochaine recherche",
                            n = st.files
                        ))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg),
                    );
                }
                for (racine, fs) in &st.volumes {
                    col = col.push(
                        text(format!("{racine} ({fs})"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim),
                    );
                }
                if st.watched < st.volumes.len() {
                    col = col.push(
                        text(crate::tr!(
                            "Sans veille inotify sur {n} racine(s) : le rescan périodique les couvre.",
                            n = st.volumes.len() - st.watched
                        ))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                    );
                }
                // Coût de la veille : les surveillances inotify sont
                // partagées avec toute la session (MLG-377).
                if st.watch_cap > 0 {
                    col = col.push(
                        text(crate::tr!(
                            "Veille inotify : {n} dossiers sur {m} au plus (index.max_watches)",
                            n = crate::fileindex::processus::fmt_nombre(st.watches as usize),
                            m = crate::fileindex::processus::fmt_nombre(st.watch_cap as usize)
                        ))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                    );
                }
                if let Some(r) = crate::fileindex::Ressources::parse(&st.ressources) {
                    col = col.push(
                        text(crate::tr!(
                            "Consommation : {r} (index.resources)",
                            r = crate::i18n::tr(libelle_ressources(r))
                        ))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                    );
                }
                // Plafonds tenus par le noyau sur le cgroup du démon (MLG-522).
                if let Some(l) = ligne_cgroup(st) {
                    col = col.push(
                        text(l)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim),
                    );
                }
                // Localisation et taille de l'index.
                let ligne = if st.stockage == "disk" {
                    crate::tr!(
                        "Index sur fichier, interrogé en place : {p0} ({taille})",
                        p0 = st.snapshot,
                        taille = crate::fileindex::fmt_taille(st.snapshot_size)
                    )
                } else {
                    crate::tr!(
                        "Snapshot : {p0} ({taille})",
                        p0 = st.snapshot,
                        taille = crate::fileindex::fmt_taille(st.snapshot_size)
                    )
                };
                col = col.push(
                    text(ligne)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
                col = col.push(
                    self.focusable(
                        button(
                            text("Réindexer maintenant")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0)),
                        )
                        .padding([6, 14])
                        .on_press(wrap(Msg::Reindexer)),
                    ),
                );
            }
        }

        // — Racines indexées : éditeur graphique —
        col = col.push(self.section("Racines indexées"));
        for (i, racine) in s.roots.iter().enumerate() {
            col = col.push(
                row![
                    text(racine.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg),
                    iced::widget::Space::new().width(iced::Length::Fill),
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press(wrap(Msg::RootRemove(i)))
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if s.roots.is_empty() {
            col = col.push(
                text("Aucune racine : défaut = home et volumes montés (/media, /run/media/$USER).")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }
        col = col.push(
            row![
                text_input(
                    "ajouter une racine (ex. ~/Documents, /media/cle)",
                    &s.root_draft
                )
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .padding(8)
                .width(iced::Length::Fill)
                .on_input(|v| wrap(Msg::RootDraft(v)))
                .on_submit(wrap(Msg::RootAdd)),
                self.focusable_when(
                    button(
                        text("Ajouter")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                    )
                    .padding([6, 14])
                    .on_press_maybe((!s.root_draft.trim().is_empty()).then(|| wrap(Msg::RootAdd)),),
                    !s.root_draft.trim().is_empty()
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        col = col.push(
            text("Une racine = un volume : les montages ne sont pas traversés. Vide : défaut.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );

        // — Exclusions —
        // Réglages fins : configuration avancée.
        let mut fine = column![].spacing(10);
        fine = fine.push(self.section("Exclusions"));
        fine = fine.push(
            self.field(
                "Noms de dossiers",
                "index_exclude",
                text_input("ex. musiques, dist", &s.exclude_text)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(8)
                    .width(iced::Length::Fill)
                    .on_input(|v| wrap(Msg::Exclude(v))),
            ),
        );
        fine = fine.push(
            text("En plus des défauts : .git, node_modules, target, .cache, __pycache__…")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        for (i, motif) in s.regexes.iter().enumerate() {
            fine = fine.push(
                row![
                    text(motif.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .color(fg),
                    iced::widget::Space::new().width(iced::Length::Fill),
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([4, 10])
                        .on_press(wrap(Msg::RegexRemove(i)))
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        fine = fine.push(
            row![
                text_input(
                    "exclusion par expression régulière (ex. \\.iso$)",
                    &s.regex_draft
                )
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .padding(8)
                .width(iced::Length::Fill)
                .on_input(|v| wrap(Msg::RegexDraft(v)))
                .on_submit(wrap(Msg::RegexAdd)),
                self.focusable_when(
                    button(
                        text("Ajouter")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                    )
                    .padding([6, 14])
                    .on_press_maybe(
                        (!s.regex_draft.trim().is_empty()).then(|| wrap(Msg::RegexAdd)),
                    ),
                    !s.regex_draft.trim().is_empty()
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        fine = fine.push(
            text("Appliquée au chemin complet ; une regex invalide est refusée à l'ajout.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );

        // — Type de fichiers —
        fine = fine.push(self.section("Type de fichiers"));
        fine = fine.push(
            text("Catégories exclues de l'indexation :")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(fg),
        );
        let mut cats = row![].spacing(6);
        for (_code, label) in crate::fileindex::index::CATEGORIES {
            let nom = (*label).to_lowercase();
            let actif = s.cats_excl.iter().any(|c| c == &nom);
            cats = cats.push(
                self.focusable(
                    button(
                        text(*label)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(fg),
                    )
                    .padding([4, 10])
                    .style(move |_, status| button::Style {
                        background: (actif || matches!(status, button::Status::Hovered)).then(
                            || {
                                iced::Color {
                                    a: if actif { 0.4 } else { 0.12 },
                                    ..ambre
                                }
                                .into()
                            },
                        ),
                        border: iced::Border::default().rounded(999),
                        text_color: fg,
                        ..Default::default()
                    })
                    .on_press(wrap(Msg::CatToggle(nom))),
                ),
            );
        }
        fine = fine.push(cats.wrap());
        fine = fine.push(
            text("Une catégorie exclue n'est pas indexée (ex. toutes les vidéos), quelle que soit son extension.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        fine = fine.push(
            self.field(
                "Extensions exclues",
                "index_exclude_ext",
                text_input("ex. iso, vdi, img", &s.ext_text)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(8)
                    .width(iced::Length::Fill)
                    .on_input(|v| wrap(Msg::ExtText(v))),
            ),
        );
        fine = fine.push(
            self.field(
                "Taille maximale indexée",
                "index_max_size",
                text_input("Mio, vide : illimitée", &s.max_text)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(8)
                    .width(iced::Length::Fill)
                    .on_input(|v| wrap(Msg::MaxText(v))),
            ),
        );
        col = col.push(self.adv("Exclusions et taille maximale", || fine));

        // — Consommation (MLG-465) —
        col = col.push(self.section("Consommation"));
        {
            use crate::fileindex::Ressources;
            let actuel = self.cfg.general.index_resources;
            let choix = |r: Ressources| {
                self.focusable(
                    radio(
                        crate::i18n::tr(libelle_ressources(r)),
                        r,
                        Some(actuel),
                        |v| wrap(Msg::Ressources(v)),
                    )
                    .font(self.font),
                )
            };
            col = col.push(
                self.field(
                    "",
                    "index_resources",
                    column![
                        choix(Ressources::Minimal),
                        choix(Ressources::Low),
                        choix(Ressources::Normal),
                    ]
                    .spacing(6),
                ),
            );
            col = col.push(
                text(crate::i18n::tr(detail_ressources(actuel)))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }

        // — Stockage (MLG-501) —
        col = col.push(self.section("Stockage"));
        {
            use crate::fileindex::Stockage;
            let actuel = self.cfg.general.index_storage;
            let choix = |r: Stockage| {
                self.focusable(
                    radio(crate::i18n::tr(libelle_stockage(r)), r, Some(actuel), |v| {
                        wrap(Msg::Stockage(v))
                    })
                    .font(self.font),
                )
            };
            col = col.push(
                self.field(
                    "",
                    "index_storage",
                    column![
                        choix(Stockage::Auto),
                        choix(Stockage::Ram),
                        choix(Stockage::Disque),
                    ]
                    .spacing(6),
                ),
            );
            col = col.push(
                text(crate::i18n::tr(detail_stockage(actuel)))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
        }

        // — Démarrage —
        // Quand démarre le démon d'index : avancé.
        col = col.push(self.adv("Lancer l'index avec hyprdesk", || {
            column![
                self.field(
                    "",
                    "index_autostart",
                    self.focusable(
                        self.toggle(self.cfg.general.index_autostart)
                            .on_toggle(|v| wrap(Msg::Autostart(v)))
                    ),
                ),
                text("Désactivé : le démon démarre à la première recherche « :f ».")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            ]
            .spacing(8)
        }));

        // — Rescan —
        // Réglages fins : configuration avancée.
        let mut rescan = column![].spacing(10);
        rescan = rescan.push(
            self.field(
                "",
                "index_interval",
                text_input("secondes (défaut 21600)", &s.interval_text)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(8)
                    .width(iced::Length::Fill)
                    .on_input(|v| wrap(Msg::Interval(v))),
            ),
        );
        rescan = rescan.push(
            text("Réindexation complète à cet intervalle ; inotify couvre le reste.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col = col.push(self.adv("Rescan de sûreté", || rescan));

        // — retour inline + Appliquer —
        if let Some(m) = &s.info {
            col = col.push(
                text(m.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(accent),
            );
        }
        if let Some(e) = &s.erreur {
            col = col.push(
                text(e.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(ambre),
            );
        }
        col = col.push(
            self.focusable(
                button(
                    text("Appliquer")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0)),
                )
                .padding([6, 14])
                .on_press(wrap(Msg::Appliquer)),
            ),
        );
        col = col.push(
            text("Appliqué au prochain démarrage du démon (premier « :f » ou bouton « Démarrer ») : il est arrêté au passage pour reprendre les réglages.")
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
        );
        col.into()
    }

    pub(in crate::ui) fn index_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Loaded(st) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.status = st;
                }
                Task::none()
            }
            Msg::RootDraft(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.root_draft = v;
                }
                Task::none()
            }
            Msg::RootAdd => {
                let (brouillon, deja) = {
                    let Some(p) = self.panel.as_ref() else {
                        return Task::none();
                    };
                    (p.index.root_draft.trim().to_string(), p.index.roots.clone())
                };
                if brouillon.is_empty() {
                    return Task::none();
                }
                let mut info = None;
                let erreur = None;
                let mut racines = deja;
                let ecrase = crate::fileindex::expand_root(&brouillon);
                if racines
                    .iter()
                    .any(|r| crate::fileindex::expand_root(r) == ecrase)
                {
                    info =
                        Some(crate::tr!("racine déjà indexée : {p0}", p0 = brouillon).to_string());
                } else {
                    if !ecrase.exists() {
                        info = Some(
                            crate::tr!(
                                "ajoutée — absente du disque pour l'instant : {p0}",
                                p0 = ecrase.display()
                            )
                            .to_string(),
                        );
                    }
                    racines.push(brouillon);
                }
                if let Some(p) = self.panel.as_mut() {
                    p.index.roots = racines;
                    p.index.root_draft = String::new();
                    p.index.info = info;
                    p.index.erreur = erreur;
                }
                Task::none()
            }
            Msg::RootRemove(i) => {
                if let Some(p) = self.panel.as_mut()
                    && i < p.index.roots.len()
                {
                    p.index.roots.remove(i);
                    p.index.info = None;
                }
                Task::none()
            }
            Msg::Exclude(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.exclude_text = v;
                }
                Task::none()
            }
            Msg::RegexDraft(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.regex_draft = v;
                }
                Task::none()
            }
            Msg::RegexAdd => {
                let (brouillon, deja) = {
                    let Some(p) = self.panel.as_ref() else {
                        return Task::none();
                    };
                    (
                        p.index.regex_draft.trim().to_string(),
                        p.index.regexes.clone(),
                    )
                };
                if brouillon.is_empty() {
                    return Task::none();
                }
                let mut info = None;
                let mut erreur = None;
                let mut regexes = deja;
                if regexes.iter().any(|r| r == &brouillon) {
                    info = Some(
                        crate::tr!("exclusion déjà présente : {m}", m = brouillon).to_string(),
                    );
                } else if let Err(e) = regex::Regex::new(&brouillon) {
                    erreur = Some(
                        crate::tr!(
                            "expression régulière invalide : {m} ({e})",
                            m = brouillon,
                            e = e
                        )
                        .to_string(),
                    );
                } else {
                    regexes.push(brouillon);
                }
                if let Some(p) = self.panel.as_mut() {
                    p.index.regexes = regexes;
                    p.index.regex_draft = String::new();
                    p.index.info = info;
                    p.index.erreur = erreur;
                }
                Task::none()
            }
            Msg::RegexRemove(i) => {
                if let Some(p) = self.panel.as_mut()
                    && i < p.index.regexes.len()
                {
                    p.index.regexes.remove(i);
                    p.index.erreur = None;
                }
                Task::none()
            }
            Msg::ExtText(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.ext_text = v;
                }
                Task::none()
            }
            Msg::CatToggle(nom) => {
                if let Some(p) = self.panel.as_mut() {
                    if let Some(i) = p.index.cats_excl.iter().position(|c| c == &nom) {
                        p.index.cats_excl.remove(i);
                    } else {
                        p.index.cats_excl.push(nom);
                    }
                }
                Task::none()
            }
            Msg::MaxText(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.max_text = v;
                }
                Task::none()
            }
            Msg::Interval(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.index.interval_text = v;
                }
                Task::none()
            }
            Msg::Autostart(v) => {
                self.settings.index_autostart = Some(v);
                self.commit()
            }
            Msg::Ressources(r) => {
                self.settings.index_resources = Some(r);
                let reglage = self.reglage_index();
                let relance = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::fileindex::proto::relancer(&reglage)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::warn!("{}", crate::tr!("index : {m}", m = e));
                        }
                        wrap(Msg::Refresh)
                    },
                );
                self.commit().chain(relance)
            }
            Msg::Stockage(r) => {
                self.settings.index_storage = Some(r);
                let reglage = self.reglage_index();
                let relance = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::fileindex::proto::relancer(&reglage)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::warn!("{}", crate::tr!("index : {m}", m = e));
                        }
                        wrap(Msg::Refresh)
                    },
                );
                self.commit().chain(relance)
            }
            Msg::Appliquer => {
                let champs = {
                    let Some(p) = self.panel.as_ref() else {
                        return Task::none();
                    };
                    (
                        p.index.roots.clone(),
                        p.index.exclude_text.clone(),
                        p.index.regexes.clone(),
                        p.index.ext_text.clone(),
                        p.index.max_text.clone(),
                        p.index.interval_text.clone(),
                    )
                };
                let (racines, exclus, regexes, exts, max, interval) = champs;
                let cats = {
                    let Some(p) = self.panel.as_ref() else {
                        return Task::none();
                    };
                    p.index.cats_excl.clone()
                };
                self.settings.index_paths = Some(racines);
                self.settings.index_exclude = Some(liste(&exclus));
                self.settings.index_exclude_regex = Some(regexes);
                self.settings.index_exclude_cat = Some(cats);
                self.settings.index_exclude_ext = Some(
                    liste(&exts)
                        .into_iter()
                        .map(|x| x.trim_start_matches('.').to_lowercase())
                        .collect(),
                );
                if let Ok(v) = max.trim().parse::<u64>() {
                    self.settings.index_max_size = Some(v);
                }
                if let Ok(v) = interval.trim().parse::<u64>() {
                    self.settings.index_interval = Some(v);
                }
                // le démon en place garde ses anciens réglages : on l'arrête,
                // le lanceur le redémarrera avec les réglages frais
                let arret = Task::perform(
                    async {
                        tokio::task::spawn_blocking(crate::fileindex::proto::stop)
                            .await
                            .unwrap_or(Ok(()))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::debug!("{}", crate::tr!("index : {m}", m = e));
                        }
                        wrap(Msg::Refresh)
                    },
                );
                self.commit().chain(arret)
            }
            Msg::Reindexer => {
                let demande = Task::perform(
                    async {
                        tokio::task::spawn_blocking(|| {
                            crate::fileindex::proto::request(
                                &crate::fileindex::proto::Request::Rebuild,
                            )
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::warn!("{}", crate::tr!("index : {m}", m = e));
                        }
                        wrap(Msg::Refresh)
                    },
                );
                demande.chain(load())
            }
            Msg::Demarrer => {
                let reglage = self.reglage_index();
                let demarre = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::fileindex::proto::ensure_daemon(&reglage)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::warn!("{}", crate::tr!("index : {m}", m = e));
                        }
                        wrap(Msg::Refresh)
                    },
                );
                demarre.chain(load())
            }
            Msg::Refresh => load(),
        }
    }

    /// Réglages résolus du démon, identiques à ceux du premier « :f ».
    fn reglage_index(&self) -> crate::fileindex::IndexConfig {
        let s = &self.settings;
        let mut reglage = crate::fileindex::IndexConfig::default();
        if let Some(l) = &s.index_paths
            && !l.is_empty()
        {
            reglage.roots = l.iter().map(|p| crate::fileindex::expand_root(p)).collect();
            reglage.racines_choisies = true;
        }
        reglage.extra_excludes = s.index_exclude.clone().unwrap_or_default();
        reglage.exclude_regex = s.index_exclude_regex.clone().unwrap_or_default();
        reglage.exclude_ext = s.index_exclude_ext.clone().unwrap_or_default();
        reglage.exclude_cat = s.index_exclude_cat.clone().unwrap_or_default();
        reglage.max_size = s.index_max_size.unwrap_or(0);
        reglage.interval = s
            .index_interval
            .unwrap_or(crate::fileindex::DEFAULT_INTERVAL_SECS);
        reglage.max_watches = s.index_max_watches.unwrap_or(0);
        reglage.ressources = s.index_resources.unwrap_or_default();
        reglage.stockage = s.index_storage.unwrap_or_default();
        reglage
    }
}

/// Plafonds du cgroup du démon, en une ligne ; `None` pour un démon
/// antérieur qui ne les annonce pas.
fn ligne_cgroup(st: &StatusView) -> Option<String> {
    let c = st.cgroup.as_deref()?;
    if !c.a_lui {
        return Some(
            crate::tr!(
                "Sans cgroup à lui ({u}) : priorité processeur et disque seulement",
                u = c.unite
            )
            .to_string(),
        );
    }
    let memoire = c.memoire_haute.map(crate::fileindex::fmt_taille);
    Some(match (c.quota_cpu, memoire) {
        (Some(q), Some(m)) => crate::tr!(
            "Plafonds du cgroup : {q} % d'un cœur, mémoire reprise au-delà de {m}",
            q = q,
            m = m
        ),
        (Some(q), None) => crate::tr!("Plafond du cgroup : {q} % d'un cœur", q = q),
        (None, Some(m)) => crate::tr!(
            "Cgroup sans plafond processeur, mémoire reprise au-delà de {m}",
            m = m
        ),
        (None, None) => crate::tr!("Cgroup à lui, sans plafond").to_string(),
    })
}

/// Nom d'un profil de ressources dans Réglages (clé du catalogue).
fn libelle_ressources(r: crate::fileindex::Ressources) -> &'static str {
    use crate::fileindex::Ressources;
    match r {
        Ressources::Minimal => "Minimale : discrète, indexation plus lente",
        Ressources::Low => "Réduite (recommandée)",
        Ressources::Normal => "Normale : indexation la plus rapide",
    }
}

/// Nom d'un mode de stockage dans Réglages (clé du catalogue).
fn libelle_stockage(r: crate::fileindex::Stockage) -> &'static str {
    use crate::fileindex::Stockage;
    match r {
        Stockage::Auto => "Automatique (recommandé)",
        Stockage::Ram => "En mémoire : recherches les plus rapides",
        Stockage::Disque => "Sur fichier : le moins de mémoire",
    }
}

/// Ce que fait le mode de stockage choisi (clé du catalogue).
fn detail_stockage(r: crate::fileindex::Stockage) -> &'static str {
    use crate::fileindex::Stockage;
    match r {
        Stockage::Auto => {
            "L'index reste en mémoire tant qu'il tient dans la moitié de ce que le démon peut prendre et de la mémoire libre ; au-delà, il passe sur un fichier interrogé en place, dont le système garde en cache ce qui sert. Changer de mode relance le démon."
        }
        Stockage::Ram => {
            "Tout l'index en mémoire, quelle que soit sa taille : chaque recherche ne lit que la mémoire. Sur un très gros volume, le démon peut prendre plusieurs centaines de Mo. Changer de mode relance le démon."
        }
        Stockage::Disque => {
            "L'index vit dans un fichier projeté en mémoire : seules les pages lues par les recherches sont chargées, et le système les reprend quand il manque de place. Les changements récents restent en mémoire jusqu'à leur fusion dans le fichier. Changer de mode relance le démon."
        }
    }
}

/// Ce que fait le profil choisi (clé du catalogue).
fn detail_ressources(r: crate::fileindex::Ressources) -> &'static str {
    use crate::fileindex::Ressources;
    match r {
        Ressources::Minimal => {
            "Un seul fil, priorité la plus basse, disque seulement quand il est libre, et des pauses ; le noyau plafonne le démon entier à un quart d'un cœur. Changer de profil relance le démon."
        }
        Ressources::Low => {
            "La moitié des cœurs (4 au plus), plafonnée par le noyau, priorité processeur et disque basse : le reste de la session passe devant. Changer de profil relance le démon."
        }
        Ressources::Normal => {
            "Tous les fils du moteur, priorité normale : le scan le plus court, au prix de la machine pendant qu'il tourne. Changer de profil relance le démon."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statut_json_lu() {
        let j = r#"{"phase":"pret","progression":0,"fichiers":1234,"volumes":[{"root":"/home/x","fs":"ext4"},{"root":"/media/cle","fs":"vfat"}],"veilles":["/home/x"],"dernier_scan":1,"interval_s":1,"snapshot":"/cache/hyprdesk/index/snapshot.bin","snapshot_size":4321,"pid":1}"#;
        let st = parse_status(j).expect("statut");
        assert_eq!(st.phase, "pret");
        assert_eq!(st.files, 1234);
        assert_eq!(st.volumes.len(), 2);
        assert_eq!(st.volumes[0], ("/home/x".to_string(), "ext4".to_string()));
        assert_eq!(st.watched, 1);
        assert_eq!(st.snapshot, "/cache/hyprdesk/index/snapshot.bin");
        assert_eq!(st.snapshot_size, 4321);
        // démon antérieur : pas de compte de veille annoncé
        assert_eq!((st.watches, st.watch_cap), (0, 0));
        let j2 = r#"{"phase":"pret","surveillances":1200,"plafond_surveillances":262144}"#;
        let st2 = parse_status(j2).expect("statut");
        assert_eq!((st2.watches, st2.watch_cap), (1200, 262_144));
        // démon antérieur à MLG-522 : pas de ligne de cgroup
        assert_eq!(ligne_cgroup(&st2), None);
    }

    #[test]
    fn plafonds_du_cgroup_lus() {
        let j = r#"{"phase":"scan","cgroup":{"unite":"hyprdesk-index-1-2.scope","a_lui":true,"quota_cpu":25,"poids_cpu":1,"memoire_haute":536870912}}"#;
        let st = parse_status(j).expect("statut");
        let c = st.cgroup.as_deref().expect("cgroup");
        assert_eq!(c.unite, "hyprdesk-index-1-2.scope");
        assert!(c.a_lui);
        assert_eq!(
            (c.quota_cpu, c.memoire_haute),
            (Some(25), Some(536_870_912))
        );
        assert!(ligne_cgroup(&st).is_some_and(|l| l.contains("25")));
        let session = r#"{"phase":"pret","cgroup":{"unite":"session-4.scope","a_lui":false,"quota_cpu":null,"poids_cpu":100,"memoire_haute":null}}"#;
        let st = parse_status(session).expect("statut");
        assert!(ligne_cgroup(&st).is_some_and(|l| l.contains("session-4.scope")));
    }

    #[test]
    fn statut_illisible() {
        assert!(parse_status("pas du json").is_none());
    }

    #[test]
    fn liste_de_valeurs() {
        assert_eq!(
            liste(" ~/Docs, /media/cle ,, "),
            vec!["~/Docs", "/media/cle"]
        );
        assert!(liste("").is_empty());
    }

    #[test]
    fn regex_ajout_valide() {
        // la validation passe par regex::Regex::new, le motif est gardé tel quel
        assert!(regex::Regex::new("\\.iso$").is_ok());
        // construit à l'exécution : un motif cassé doit être refusé
        let casse = concat!("([(", ")]").to_string();
        assert!(regex::Regex::new(&casse).is_err());
    }
}
