//! Le dialogue de fichiers servi par le socle `hyprdesk-portal` lui-même
//! (MLG-462) : plus de relais vers le démon. Le service FileChooser du
//! socle (`filechooser::bus`, son `Broker`) confie chaque demande à l'hôte
//! de ce module, qui dessine la carte (`ui::filechooser::Dialogue`) et son
//! Coup d'œil (`ui::quicklook::QuickLook`) dans de vraies fenêtres de
//! dialogue, au thème du démon (`ui::portail_apparence`).
//!
//! L'hôte est un démon iced_layershell dans un fil, lancé à la première
//! demande et gardé tant qu'une carte, une demande en attente ou un Coup
//! d'œil vit : une fois le dialogue au repos depuis [`REPOS`], son lien est
//! rendu (une demande suivante lance un nouvel hôte), les demandes déjà
//! envoyées sont encore servies, puis il s'arrête. Une carte à la fois
//! (MLG-424) : la même application remplace la sienne, une autre passe à la
//! suite. `Request.Close` et le départ de l'application du bus ferment la
//! carte (`Event::Close`, venu du service) ; une carte qui ne s'ouvre pas
//! dans les `SHOWN_TIMEOUT` part à gtk, comme avant.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use iced::futures::SinkExt;
use iced::keyboard::{Key, Modifiers};
use iced::window::Id;
use iced::{Color, Element, Size, Subscription, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use tokio::sync::mpsc;

use crate::filechooser::bus::Event;
use crate::ui::filechooser::{self as fc, Dialogue, FcMsg, Sortie};
use crate::ui::portail_apparence::{ApparenceSocle, Icône, résoudre};
use crate::ui::quicklook::{self as ql, QlMsg, QuickLook};

/// Au repos (ni carte, ni attente, ni Coup d'œil) depuis ce délai, l'hôte
/// rend son lien et s'arrête.
pub const REPOS: Duration = Duration::from_secs(20);

/// L'émetteur de l'hôte qui tourne ; `None` : aucun, la prochaine demande
/// en lance un.
/// Le numéro de l'hôte l'accompagne : l'hôte qui s'arrête ne rend que le
/// sien (il ne garde aucun émetteur, sans quoi son flux ne finirait pas).
static LIEN: Mutex<Option<(u64, mpsc::UnboundedSender<Event>)>> = Mutex::new(None);
static HÔTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Le récepteur que l'hôte qui démarre prend (son flux d'événements).
static RÉCEPTEUR: Mutex<Option<mpsc::UnboundedReceiver<Event>>> = Mutex::new(None);
/// Le fichier de configuration du socle (`--config`), pour le thème.
static CONFIG: OnceLock<PathBuf> = OnceLock::new();

/// Le fichier de configuration dont le dialogue prend le thème (le
/// `--config` du socle) ; sinon celui par défaut.
pub fn configurer(config: PathBuf) {
    let _ = CONFIG.set(config);
}

/// Sert `org.freedesktop.impl.portal.FileChooser` sur `conn` : chaque
/// demande est confiée à l'hôte du dialogue.
pub async fn servir(conn: &zbus::Connection) -> zbus::Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Event>();
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            distribuer(ev);
        }
    });
    crate::filechooser::bus::servir_au_socle(conn, tx).await
}

/// Passe un événement du service à l'hôte qui tourne, ou en lance un pour
/// une demande. Un `Close` sans hôte ne concerne plus aucune carte.
fn distribuer(ev: Event) {
    let mut lien = LIEN.lock().unwrap_or_else(|e| e.into_inner());
    let ev = match lien.as_ref() {
        Some((_, tx)) => match tx.send(ev) {
            Ok(()) => return,
            Err(e) => e.0,
        },
        None => ev,
    };
    if !matches!(ev, Event::Ask { .. }) {
        return;
    }
    let (tx, rx) = mpsc::unbounded_channel();
    let _ = tx.send(ev);
    *RÉCEPTEUR.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
    let n = HÔTES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    *lien = Some((n, tx));
    let fil = std::thread::Builder::new()
        .name("hyprdesk-dialogue".into())
        .spawn(move || héberger(n));
    if let Err(e) = fil {
        // La demande, lâchée sans être dite ouverte, part à gtk.
        tracing::warn!("dialogue de fichiers : fil de l'hôte : {e}");
        *lien = None;
        RÉCEPTEUR.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Le fil de l'hôte : le démon iced jusqu'à son arrêt. S'il n'a pas pu
/// démarrer, ses demandes (lâchées sans être dites ouvertes) partent à gtk
/// et le lien est rendu.
fn héberger(n: u64) {
    tracing::info!("dialogue de fichiers : hôte lancé dans le socle");
    match lancer() {
        Ok(()) => tracing::info!("dialogue de fichiers : hôte arrêté (au repos)"),
        Err(e) => tracing::warn!("dialogue de fichiers : hôte non lancé : {e}"),
    }
    let mut lien = LIEN.lock().unwrap_or_else(|e| e.into_inner());
    if lien.as_ref().is_some_and(|(m, _)| *m == n) {
        *lien = None;
        // Aucun autre hôte n'a pu démarrer depuis le nôtre : un récepteur
        // encore là est le nôtre, jamais pris.
        RÉCEPTEUR.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub(crate) enum MF {
    Fc(FcMsg),
    Ql(QlMsg),
    /// Le flux du service est fini (lien rendu, tout reçu).
    FluxFini,
    Icônes(Vec<(String, Option<Icône>)>),
    Apps(Arc<Vec<crate::launch::AppInfo>>),
    Touche(Id, Key),
    Mods(Modifiers),
    Focus(Id),
    Fermée(Id),
    Taille(Id, Size),
    /// Le délai de repos est passé.
    Repos,
    Rien,
}

/// Le flux des événements du service, pris une fois par hôte.
fn flux() -> impl iced::futures::Stream<Item = MF> {
    iced::stream::channel(
        16,
        async move |mut out: iced::futures::channel::mpsc::Sender<MF>| {
            let rx = RÉCEPTEUR.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(mut rx) = rx {
                while let Some(ev) = rx.recv().await {
                    if out.send(MF::Fc(FcMsg::Bus(ev))).await.is_err() {
                        return;
                    }
                }
            }
            let _ = out.send(MF::FluxFini).await;
            // Le flux reste ouvert : iced ne le relance pas.
            std::future::pending::<()>().await;
        },
    )
}

struct Hôte {
    dialogue: Dialogue,
    ql: Option<QuickLook>,
    look: ApparenceSocle,
    thème: iced::Theme,
    apps: Arc<Vec<crate::launch::AppInfo>>,
    tailles: HashMap<Id, Size>,
    mods: Modifiers,
    échelle: f32,
    /// Lien rendu : les demandes déjà envoyées arrivent encore.
    rendu: bool,
    /// L'arrêt au repos est attendu (`MF::Repos`).
    repos_prévu: bool,
    flux_fini: bool,
}

/// La plus haute échelle des écrans, lue de Hyprland (1 sans réponse).
fn échelle_des_écrans() -> f32 {
    let Ok(v) = hyprpanel_core::ipc::query_json("monitors") else {
        return 1.0;
    };
    ql::plus_haute_échelle(
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["scale"].as_f64().map(|s| s as f32)),
    )
}

impl Hôte {
    fn boot() -> (Self, Task<MF>) {
        let config = CONFIG
            .get()
            .cloned()
            .unwrap_or_else(crate::config::default_path);
        let look = ApparenceSocle::charger(&config);
        let thème = look.thème_iced();
        let apps = Task::perform(
            async {
                tokio::task::spawn_blocking(crate::launch::installed_apps)
                    .await
                    .unwrap_or_default()
            },
            |v| MF::Apps(Arc::new(v)),
        );
        (
            Hôte {
                dialogue: Dialogue::default(),
                ql: None,
                look,
                thème,
                apps: Arc::default(),
                tailles: HashMap::new(),
                mods: Modifiers::default(),
                échelle: échelle_des_écrans(),
                rendu: false,
                repos_prévu: false,
                flux_fini: false,
            },
            apps,
        )
    }

    fn largeur(&self) -> Option<f32> {
        let win = self.dialogue.fenêtre()?;
        self.tailles.get(&win).map(|s| s.width)
    }

    fn ctx(&self) -> fc::Contexte {
        let g = &self.look.cfg.general;
        fc::Contexte {
            icon_theme: g.icon_theme.clone(),
            index: crate::fileindex::IndexConfig::depuis_general(g),
            mods: self.mods,
            largeur: self.largeur(),
            coup_d_oeil: self.ql.is_some(),
        }
    }

    fn ql_ctx(&self) -> ql::Contexte<'_> {
        let g = &self.look.cfg.general;
        ql::Contexte {
            icon_theme: g.icon_theme.as_deref(),
            apps: &self.apps,
            échelle: self.échelle,
            veille: crate::idle_video::coup_d_oeil_retient(&g.idle, crate::policy::get()),
        }
    }

    fn au_repos(&self) -> bool {
        self.dialogue.carte.is_none() && self.dialogue.file.is_empty() && self.ql.is_none()
    }

    /// Les icônes nommées qui manquent, résolues hors du fil.
    fn icônes<'n>(&self, noms: impl IntoIterator<Item = &'n str>) -> Task<MF> {
        let manquantes = self.look.manquantes(noms);
        if manquantes.is_empty() {
            return Task::none();
        }
        let thème = self.look.cfg.general.icon_theme.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || résoudre(manquantes, thème))
                    .await
                    .unwrap_or_default()
            },
            MF::Icônes,
        )
    }

    /// Ce que la carte rend à l'hôte, après sa tâche.
    fn suite(&mut self, t: Task<FcMsg>) -> Task<MF> {
        let mut out = vec![t.map(MF::Fc)];
        for s in self.dialogue.sorties() {
            out.push(match s {
                Sortie::Ouvrir { settings, id } => Task::done(MF::NewBaseWindow { settings, id }),
                Sortie::CoupDOeil { paths, at, ancre } => self.ql_ouvrir(paths, at, ancre),
                Sortie::FermerCoupDOeil => self.ql_fermer(),
                Sortie::Icônes(noms) => self.icônes(noms.iter().copied()),
            });
        }
        Task::batch(out)
    }

    fn ql_ouvrir(
        &mut self,
        paths: Vec<PathBuf>,
        at: usize,
        ancre: crate::portal_fenetre::Ancre,
    ) -> Task<MF> {
        if paths.is_empty() {
            return Task::none();
        }
        if let Some(mut q) = self.ql.take() {
            let t = q.reprendre(paths, at, &self.ql_ctx()).map(MF::Ql);
            self.ql = Some(q);
            return t;
        }
        let mut q = QuickLook::nouveau(paths, at, true);
        let win = q.win;
        let ouvrir = match q.surface(ancre) {
            ql::Surface::Fenêtre(settings) => Task::done(MF::NewBaseWindow { settings, id: win }),
            ql::Surface::Calque(settings) => Task::done(MF::NewLayerShell { settings, id: win }),
        };
        let charger = q.charger(&self.ql_ctx()).map(MF::Ql);
        self.ql = Some(q);
        Task::batch([ouvrir, charger])
    }

    /// Le dialogue reprend le clavier de Hyprland et son champ celui de la
    /// carte (le Coup d'œil fermé).
    fn rendre_clavier(&self) -> Task<MF> {
        let Some(f) = self.dialogue.carte.as_ref() else {
            return Task::none();
        };
        let titre = fc::window_title(&f.req);
        std::thread::spawn(move || crate::portal_fenetre::focaliser(&titre));
        iced::widget::operation::focus(fc::INPUT_ID)
    }

    fn ql_fermer(&mut self) -> Task<MF> {
        let Some(q) = self.ql.take() else {
            return Task::none();
        };
        let win = q.fermer();
        Task::batch([iced::window::close(win), self.rendre_clavier()])
    }

    fn ql_update(&mut self, m: QlMsg) -> Task<MF> {
        // La commande d'une application choisie arrive carte fermée.
        if let QlMsg::Run(cmd) = m {
            return lancer_commande(cmd);
        }
        let Some(mut q) = self.ql.take() else {
            return Task::none();
        };
        let (t, sortie) = q.update(m, &self.ql_ctx());
        self.ql = Some(q);
        let t = t.map(MF::Ql);
        match sortie {
            None => t,
            Some(ql::Sortie::Fermer) => Task::batch([t, self.ql_fermer()]),
            Some(ql::Sortie::Révéler(p)) => {
                let apps = self.look.cfg.general.apps.clone();
                std::thread::spawn(move || {
                    if let Err(e) = crate::filemanager::reveal(&apps, &p) {
                        tracing::warn!("{}", crate::tr!("afficher dans le dossier : {e}", e = e));
                    }
                });
                Task::batch([t, self.ql_fermer()])
            }
            Some(ql::Sortie::Lancer(cmd)) => Task::batch([t, lancer_commande(cmd)]),
            Some(ql::Sortie::Icônes(noms)) => {
                Task::batch([t, self.icônes(noms.iter().map(String::as_str))])
            }
        }
    }

    fn update(&mut self, m: MF) -> Task<MF> {
        let t = self.étape(m);
        // Au repos : l'arrêt après le délai (annulé par une demande d'ici là).
        if !self.au_repos() {
            self.repos_prévu = false;
            return t;
        }
        if self.flux_fini {
            return iced::exit();
        }
        if self.rendu || self.repos_prévu {
            return t;
        }
        self.repos_prévu = true;
        Task::batch([t, Task::perform(tokio::time::sleep(REPOS), |_| MF::Repos)])
    }

    fn étape(&mut self, m: MF) -> Task<MF> {
        match m {
            MF::Fc(m) => {
                let ctx = self.ctx();
                let t = self.dialogue.update(m, ctx);
                self.suite(t)
            }
            MF::Ql(m) => self.ql_update(m),
            MF::FluxFini => {
                self.flux_fini = true;
                Task::none()
            }
            MF::Icônes(v) => {
                self.look.ajouter(v);
                Task::none()
            }
            MF::Apps(v) => {
                self.apps = v;
                Task::none()
            }
            MF::Touche(id, key) => {
                if self.dialogue.fenêtre() == Some(id) {
                    let ctx = self.ctx();
                    let t = self.dialogue.touche(&key, ctx);
                    return self.suite(t);
                }
                match self
                    .ql
                    .as_ref()
                    .filter(|q| q.win == id)
                    .and_then(|q| q.touche(&key, self.mods.control()))
                {
                    Some(m) => self.ql_update(m),
                    None => Task::none(),
                }
            }
            MF::Mods(m) => {
                self.mods = m;
                Task::none()
            }
            // La fenêtre de la carte reçoit le clavier pour la première fois
            // (MLG-434) : son champ le prend.
            MF::Focus(id) => match self
                .dialogue
                .carte
                .as_mut()
                .filter(|f| f.win == id && !f.field_ready)
            {
                Some(f) => {
                    f.field_ready = true;
                    iced::widget::operation::focus(fc::INPUT_ID)
                }
                None => Task::none(),
            },
            MF::Fermée(id) => {
                self.tailles.remove(&id);
                if self.ql.as_ref().is_some_and(|q| q.win == id) {
                    // Fermé par Hyprland : comme Échap.
                    if let Some(q) = self.ql.take() {
                        q.fermer();
                    }
                    return self.rendre_clavier();
                }
                let ctx = self.ctx();
                match self.dialogue.fermée(id, ctx) {
                    Some(t) => self.suite(t),
                    None => Task::none(),
                }
            }
            MF::Taille(id, size) => {
                self.tailles.insert(id, size);
                let échelle = self.échelle;
                if let Some(q) = self.ql.as_mut().filter(|q| q.win == id) {
                    q.redimensionner((size.width, size.height), échelle);
                }
                let ctx = self.ctx();
                let t = self.dialogue.suivre(ctx);
                self.suite(t)
            }
            MF::Repos => {
                self.repos_prévu = false;
                if self.au_repos() && !self.rendu {
                    // Le lien rendu : la demande suivante lance un autre
                    // hôte ; celles déjà envoyées arrivent par le flux.
                    self.rendu = true;
                    LIEN.lock().unwrap_or_else(|e| e.into_inner()).take();
                }
                Task::none()
            }
            MF::Rien => Task::none(),
            _ => Task::none(),
        }
    }

    fn view(&self, id: Id) -> Element<'_, MF> {
        if self.dialogue.fenêtre() == Some(id) {
            return self
                .dialogue
                .vue(&self.look, self.largeur(), false)
                .map(MF::Fc);
        }
        match self.ql.as_ref().filter(|q| q.win == id) {
            Some(q) => q.view(&self.look, &self.apps).map(MF::Ql),
            None => iced::widget::Space::new().into(),
        }
    }

    fn title(&self, id: Id) -> Option<String> {
        self.dialogue.titre(id).or_else(|| {
            self.ql
                .as_ref()
                .filter(|q| q.win == id)
                .map(|_| ql::window_title())
        })
    }

    fn subscription(&self) -> Subscription<MF> {
        let mut subs = vec![
            Subscription::run(flux),
            iced::window::close_events().map(MF::Fermée),
            iced::window::resize_events().map(|(id, s)| MF::Taille(id, s)),
            iced::event::listen_with(écoute),
        ];
        if let Some(q) = &self.ql {
            subs.push(q.abonnement().map(MF::Ql));
        }
        // Panneau d'aperçu (MLG-415) : indicateur, délai du rendu, fondu.
        if self.dialogue.animé(self.largeur()) {
            subs.push(iced::time::every(ql::ANIM_TICK).map(|_| MF::Fc(FcMsg::PanelTick)));
        }
        Subscription::batch(subs)
    }
}

fn écoute(e: iced::Event, _status: iced::event::Status, id: Id) -> Option<MF> {
    use iced::keyboard::Event as K;
    match e {
        iced::Event::Keyboard(K::KeyPressed { key, .. }) => Some(MF::Touche(id, key)),
        iced::Event::Keyboard(K::ModifiersChanged(m)) => Some(MF::Mods(m)),
        iced::Event::Window(iced::window::Event::Focused) => Some(MF::Focus(id)),
        _ => None,
    }
}

/// Lance la commande d'une application (« Ouvrir avec… »).
fn lancer_commande(cmd: String) -> Task<MF> {
    tracing::info!("{}", crate::tr!("lancement : {cmd}", cmd = cmd));
    Task::perform(
        async move {
            match tokio::task::spawn_blocking(move || crate::hypr::exec(&cmd)).await {
                Ok(Err(e)) => tracing::warn!("{}", crate::tr!("lancement : {e}", e = e)),
                Err(e) => tracing::warn!("{}", crate::tr!("lancement : {e}", e = e)),
                Ok(Ok(())) => {}
            }
        },
        |_| MF::Rien,
    )
}

/// Le démon iced de l'hôte, jusqu'à son arrêt (au repos, flux fini).
fn lancer() -> Result<(), iced_layershell::Error> {
    daemon(
        Hôte::boot,
        || crate::portal_carte::NAMESPACE.to_string(),
        Hôte::update,
        Hôte::view,
    )
    .title(Hôte::title)
    .theme(|h: &Hôte, _| Some(h.thème.clone()))
    .subscription(Hôte::subscription)
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .settings(Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
}
