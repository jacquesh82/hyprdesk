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

/// Le fichier de configuration du socle (`--config`, sinon celui par défaut).
pub fn config() -> PathBuf {
    CONFIG
        .get()
        .cloned()
        .unwrap_or_else(crate::config::default_path)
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
    // HyprFiles tient le dialogue quand il est là (MLG-597) ; la carte du
    // socle reprend une demande qu'il ne prend pas.
    match ev {
        Event::Ask { id, req, reply } => match crate::portal_hyprfiles::programme() {
            Some(programme) => crate::portal_hyprfiles::confier(programme, id, req, reply, carte),
            None => carte(Event::Ask { id, req, reply }),
        },
        Event::Close { id } if crate::portal_hyprfiles::fermer(id) => {}
        ev => carte(ev),
    }
}

/// Passe un événement à la carte du socle (son hôte iced).
fn carte(ev: Event) {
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
            index: crate::fileindex::depuis_general(g),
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
        if !cfg!(test) {
            std::thread::spawn(move || crate::portal_fenetre::focaliser(&titre));
        }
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
        Task::batch([
            t,
            Task::perform(async { tokio::time::sleep(REPOS).await }, |()| MF::Repos),
        ])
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Un hôte sans fenêtre ni bus : la configuration par défaut, le thème
    /// iced sombre, une échelle de 1.
    fn hôte() -> Hôte {
        Hôte {
            dialogue: Dialogue::default(),
            ql: None,
            look: ApparenceSocle::de_config(crate::config::Config::default()),
            thème: iced::Theme::Dark,
            apps: Arc::default(),
            tailles: HashMap::new(),
            mods: Modifiers::default(),
            échelle: 1.0,
            rendu: false,
            repos_prévu: false,
            flux_fini: false,
        }
    }

    /// Le panneau d'aperçu est-il montré (voulu, fenêtre assez large) ?
    fn panneau_montré(h: &Hôte) -> bool {
        h.dialogue
            .carte
            .as_ref()
            .is_some_and(|f| fc::panel_shown(f.panel.wanted, h.largeur()))
    }

    /// MLG-380 : une demande du portail ouvre la carte (et le dit au
    /// service) ; une seconde, d'une autre application, passe à la suite
    /// (MLG-424) ; Entrée entre dans un dossier puis choisit un fichier, la frappe
    /// choisit la ligne ; l'enregistrement demande avant d'écraser, Échap
    /// revient puis annule ; `Close` du service ferme sans réponse.
    #[test]
    fn dialogue_de_fichiers() {
        use crate::filechooser::bus::{Answer, Event, Responder};
        use crate::filechooser::{Method, Request};
        use crate::ui::filechooser::{FcMsg, Location};
        use tokio::sync::oneshot::error::TryRecvError;
        let dir = std::env::temp_dir().join(format!("hyprdesk-fc-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("sous/b.txt"), "b").unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let req = |method, name: Option<&str>| {
            let mut r = Request::parse(method, "app", "", "Titre", &HashMap::new());
            r.current_folder = Some(dir.clone());
            r.current_name = name.map(String::from);
            Box::new(r)
        };
        let mut app = hôte();
        let named = |n| iced::keyboard::Key::Named(n);
        use iced::keyboard::key::Named;
        let listed = |app: &mut Hôte, d: &std::path::Path| {
            let l = fc::list(&Location::Dir(d.to_path_buf()));
            let _ = app.update(MF::Fc(FcMsg::Listed(Box::new(l))));
        };
        let ask = |app: &mut Hôte, id, r| {
            let (reply, shown, answer) = Responder::channel();
            let _ = app.update(MF::Fc(FcMsg::Bus(Event::Ask { id, req: r, reply })));
            (shown, answer)
        };

        // Ouvrir.
        let (mut shown, mut answer) = ask(&mut app, 1, req(Method::Open, None));
        assert!(shown.try_recv().is_ok(), "la carte se dit ouverte");
        let win = app.dialogue.carte.as_ref().unwrap().win;
        // Une autre application pendant la carte : à la suite, gardée par
        // hyprdesk (dite ouverte au service, pas relayée à gtk ; MLG-424).
        let mut autre = req(Method::Open, None);
        autre.app_id = "autre".into();
        let (mut shown2, mut answer2) = ask(&mut app, 2, autre);
        assert!(shown2.try_recv().is_ok(), "gardée par hyprdesk");
        assert_eq!(app.dialogue.carte.as_ref().unwrap().id, 1);
        assert_eq!(app.dialogue.file.len(), 1);
        listed(&mut app, &dir);
        let names = |app: &Hôte| -> Vec<String> {
            let f = app.dialogue.carte.as_ref().unwrap();
            f.shown().iter().map(|e| e.name.clone()).collect()
        };
        assert_eq!(names(&app), ["sous", "a.txt"]);
        let _ = app.update(MF::Fc(FcMsg::Field("a".into())));
        assert_eq!(app.dialogue.carte.as_ref().unwrap().cursor, Some(1));
        let _ = app.update(MF::Touche(win, named(Named::ArrowUp)));
        assert_eq!(app.dialogue.carte.as_ref().unwrap().cursor, Some(0));
        let _ = app.update(MF::Touche(win, named(Named::Enter)));
        assert_eq!(
            app.dialogue.carte.as_ref().unwrap().at,
            Location::Dir(dir.join("sous"))
        );
        listed(&mut app, &dir.join("sous"));
        let _ = app.update(MF::Touche(win, named(Named::ArrowDown)));
        let _ = app.update(MF::Touche(win, named(Named::Enter)));
        match answer.try_recv() {
            Ok(Answer::Chosen { paths, .. }) => assert_eq!(paths, vec![dir.join("sous/b.txt")]),
            other => panic!("{other:?}"),
        }
        // La demande en attente s'ouvre alors ; Échap l'annule.
        assert_eq!(app.dialogue.carte.as_ref().map(|f| f.id), Some(2));
        assert!(app.dialogue.file.is_empty());
        let win = app.dialogue.carte.as_ref().unwrap().win;
        let _ = app.update(MF::Touche(win, named(Named::Escape)));
        assert!(app.dialogue.carte.is_none());
        assert!(matches!(answer2.try_recv(), Ok(Answer::Cancelled)));

        // Enregistrer sur un fichier qui existe : confirmation d'abord.
        let (_s, mut answer) = ask(&mut app, 3, req(Method::Save, Some("a.txt")));
        let win = app.dialogue.carte.as_ref().unwrap().win;
        listed(&mut app, &dir);
        assert_eq!(app.dialogue.carte.as_ref().unwrap().cursor, Some(1));
        let _ = app.update(MF::Touche(win, named(Named::Enter)));
        assert!(app.dialogue.carte.as_ref().unwrap().confirm.is_some());
        let _ = app.update(MF::Touche(win, named(Named::Escape)));
        assert!(
            app.dialogue
                .carte
                .as_ref()
                .is_some_and(|f| f.confirm.is_none())
        );
        // Un nom vide est refusé, la carte le dit.
        let _ = app.update(MF::Fc(FcMsg::Field(" ".into())));
        let _ = app.update(MF::Touche(win, named(Named::Enter)));
        assert!(app.dialogue.carte.as_ref().unwrap().notice.is_some());
        let _ = app.update(MF::Fc(FcMsg::Field("a.txt".into())));
        let _ = app.update(MF::Touche(win, named(Named::Enter)));
        let _ = app.update(MF::Touche(win, named(Named::Enter)));
        match answer.try_recv() {
            Ok(Answer::Chosen { paths, .. }) => assert_eq!(paths, vec![dir.join("a.txt")]),
            other => panic!("{other:?}"),
        }

        // Un nom neuf part aussitôt ; Échap annule.
        let (_s, mut answer) = ask(&mut app, 4, req(Method::Save, Some("neuf.txt")));
        listed(&mut app, &dir);
        let _ = app.update(MF::Fc(FcMsg::Accept));
        match answer.try_recv() {
            Ok(Answer::Chosen { paths, .. }) => assert_eq!(paths, vec![dir.join("neuf.txt")]),
            other => panic!("{other:?}"),
        }
        let (_s, mut answer) = ask(&mut app, 5, req(Method::Open, None));
        let win = app.dialogue.carte.as_ref().unwrap().win;
        let _ = app.update(MF::Touche(win, named(Named::Escape)));
        assert!(matches!(answer.try_recv(), Ok(Answer::Cancelled)));

        // Espace dans le champ vide : le Coup d'œil, sur la ligne choisie ;
        // le champ reprend le clavier à sa fermeture. Ctrl + F cherche dans
        // l'index, Échap en revient.
        let (_s, mut answer) = ask(&mut app, 8, req(Method::Open, None));
        let win = app.dialogue.carte.as_ref().unwrap().win;
        listed(&mut app, &dir);
        let _ = app.update(MF::Touche(win, named(Named::ArrowDown)));
        let _ = app.update(MF::Touche(win, named(Named::ArrowDown)));
        // Le champ focalisé reçoit l'espace et la fenêtre la touche : il ne
        // la garde pas, la touche ouvre le Coup d'œil (MLG-434).
        let _ = app.update(MF::Fc(FcMsg::Field(" ".into())));
        assert_eq!(app.dialogue.carte.as_ref().unwrap().field, "");
        let _ = app.update(MF::Touche(win, named(Named::Space)));
        assert_eq!(
            app.ql.as_ref().map(|q| (q.paths.len(), q.index)),
            Some((2, 1))
        );
        let _ = app.ql_fermer();
        assert!(app.dialogue.carte.is_some());
        // Après un clic sur une ligne, le champ n'a plus le focus : la
        // touche seule suffit (signalé par Jacques, MLG-434).
        let _ = app.update(MF::Touche(win, named(Named::Space)));
        assert_eq!(
            app.ql.as_ref().map(|q| (q.paths.len(), q.index)),
            Some((2, 1))
        );
        // Le Coup d'œil est une fenêtre (MLG-435) : le dialogue peut
        // reprendre le clavier ; ses flèches font suivre la même fenêtre,
        // son Espace la referme.
        let ql = app.ql.as_ref().map(|q| (q.win, q.fenetre)).unwrap();
        assert!(ql.1);
        let _ = app.update(MF::Touche(win, named(Named::ArrowUp)));
        assert_eq!(app.ql.as_ref().map(|q| (q.win, q.index)), Some((ql.0, 0)));
        let _ = app.update(MF::Touche(win, named(Named::Space)));
        assert!(app.ql.is_none());
        let _ = app.update(MF::Touche(win, named(Named::ArrowDown)));
        let _ = app.update(MF::Touche(win, named(Named::Space)));
        assert_eq!(app.ql.as_ref().map(|q| q.index), Some(1));
        // Fermée par Hyprland : l'état suit.
        let ql = app.ql.as_ref().map(|q| q.win).unwrap();
        let _ = app.update(MF::Fermée(ql));
        assert!(app.ql.is_none());
        let _ = app.update(MF::Touche(win, named(Named::Space)));
        let _ = app.ql_fermer();
        // Un nom tapé : Espace s'écrit, pas de Coup d'œil.
        let _ = app.update(MF::Fc(FcMsg::Field("zz".into())));
        let _ = app.update(MF::Touche(win, named(Named::Space)));
        assert!(app.ql.is_none());
        let _ = app.update(MF::Fc(FcMsg::Field(String::new())));
        let _ = app.update(MF::Mods(iced::keyboard::Modifiers::CTRL));
        let _ = app.update(MF::Touche(win, iced::keyboard::Key::Character("f".into())));
        let _ = app.update(MF::Mods(iced::keyboard::Modifiers::default()));
        assert_eq!(
            app.dialogue.carte.as_ref().unwrap().at,
            Location::Search(String::new())
        );
        let _ = app.update(MF::Fc(FcMsg::Field("b.t".into())));
        let at = Location::Search("b.t".into());
        assert_eq!(app.dialogue.carte.as_ref().unwrap().at, at);
        let hit = crate::fileindex::index::Hit {
            path: dir.join("sous/b.txt").display().to_string(),
            name: "b.txt".into(),
            kind: crate::fileindex::index::KIND_FILE,
            size: 1,
            mtime: 0,
            fs: "ext4".into(),
        };
        let l = fc::Listing {
            at,
            entries: fc::entries_of_hits("b.t", &[hit]),
            error: None,
        };
        let _ = app.update(MF::Fc(FcMsg::Listed(Box::new(l))));
        assert_eq!(app.dialogue.carte.as_ref().unwrap().cursor, Some(0));
        let _ = app.update(MF::Touche(win, named(Named::Escape)));
        assert_eq!(
            app.dialogue.carte.as_ref().unwrap().at,
            Location::Dir(dir.clone())
        );
        let _ = app.update(MF::Touche(win, named(Named::Escape)));
        assert!(matches!(answer.try_recv(), Ok(Answer::Cancelled)));

        // L'application renonce : fermée sans réponse.
        let (_s, mut answer) = ask(&mut app, 6, req(Method::Open, None));
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Close { id: 7 })));
        assert!(app.dialogue.carte.is_some());
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Close { id: 6 })));
        assert!(app.dialogue.carte.is_none());
        assert!(matches!(answer.try_recv(), Err(TryRecvError::Closed)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// MLG-417 : un dossier choisi dans le dialogue de fichiers montre son
    /// occupation dans le panneau : calculée faute de cache (un calcul à la
    /// fois, résultat périmé ignoré), « Rafraîchir » la recalcule ; une autre
    /// ligne l'abandonne, son résultat tardif est ignoré.
    #[test]
    fn dialogue_de_fichiers_panneau_occupation() {
        use crate::filechooser::bus::{Event, Responder};
        use crate::filechooser::{Method, Request};
        use crate::ui::filechooser::{FcMsg, Location};
        use std::sync::Arc;
        let dir = std::env::temp_dir().join(format!("hyprdesk-fc-occ-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("sous/photo.png"), vec![0u8; 2048]).unwrap();
        std::fs::write(dir.join("z.txt"), "z").unwrap();
        let sous = dir.join("sous");
        let mut app = hôte();
        let mut r = Request::parse(Method::Open, "app", "", "Titre", &HashMap::new());
        r.current_folder = Some(dir.clone());
        let (reply, _shown, _answer) = Responder::channel();
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Ask {
            id: 1,
            req: Box::new(r),
            reply,
        })));
        let l = fc::list(&Location::Dir(dir.clone()));
        let _ = app.update(MF::Fc(FcMsg::Listed(Box::new(l))));
        let rang = |app: &Hôte, p: &std::path::Path| {
            app.dialogue
                .carte
                .as_ref()
                .unwrap()
                .shown()
                .iter()
                .position(|e| e.path == p)
                .unwrap()
        };
        let i = rang(&app, &sous);
        let _ = app.update(MF::Fc(FcMsg::Click(i)));
        let f = |app: &Hôte| {
            app.dialogue
                .carte
                .as_ref()
                .unwrap()
                .panel
                .occupation
                .clone()
        };
        let calcul = |app: &Hôte| f(app).and_then(|o| o.calcul.en_cours).map(|r| r.numéro);
        let n = app
            .dialogue
            .carte
            .as_ref()
            .and_then(|f| f.panel.rendus.en_cours)
            .map(|r| r.numéro)
            .unwrap();
        // Rien de gardé : le calcul part dès l'aperçu lu ; un seul à la fois.
        let c = ql::load(&sous, None, true);
        assert!(c.gardé.is_none());
        let _ = app.update(MF::Fc(FcMsg::PanelLoaded(n, Box::new(c))));
        let m = calcul(&app).expect("calcul lancé");
        assert!(f(&app).unwrap().stats.is_none());
        assert!(app.dialogue.animé(app.largeur()));
        let _ = app.update(MF::Fc(FcMsg::PanelRafraîchir));
        assert_eq!(calcul(&app), Some(m));
        // Périmé ignoré ; le bon montré, l'horloge s'arrête.
        let st = crate::dirstats::scan(&sous, &Default::default(), &|| true).unwrap();
        let _ = app.update(MF::Fc(FcMsg::PanelOccupation(
            m + 3,
            Some(Arc::new(st.clone())),
        )));
        assert!(f(&app).unwrap().stats.is_none());
        let _ = app.update(MF::Fc(FcMsg::PanelOccupation(
            m,
            Some(Arc::new(st.clone())),
        )));
        assert_eq!(f(&app).unwrap().stats.as_deref(), Some(&st));
        assert!(!app.dialogue.animé(app.largeur()));
        // Rafraîchir : un nouveau calcul, le chiffre gardé montré en attendant.
        let _ = app.update(MF::Fc(FcMsg::PanelRafraîchir));
        let m2 = calcul(&app).expect("recalcul");
        assert!(m2 > m && f(&app).unwrap().stats.is_some());
        // Une autre ligne : l'occupation tombe, son résultat tardif aussi.
        let j = rang(&app, &dir.join("z.txt"));
        let _ = app.update(MF::Fc(FcMsg::Click(j)));
        assert!(f(&app).is_none());
        let _ = app.update(MF::Fc(FcMsg::PanelOccupation(m2, Some(Arc::new(st)))));
        assert!(f(&app).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// MLG-415 : le panneau d'aperçu du dialogue suit la ligne choisie (au
    /// clavier, au clic, à la frappe), avec un rendu numéroté (périmé
    /// ignoré, fiche passé le délai) ; il se replie et se déplie par Ctrl +
    /// Maj + P, état retenu ; la fenêtre trop étroite le replie sans changer
    /// ce choix ; Espace ouvre toujours le Coup d'œil, la frappe reste au champ.
    #[test]
    fn dialogue_de_fichiers_panneau_d_apercu() {
        use crate::filechooser::bus::{Event, Responder};
        use crate::filechooser::{Method, Request};
        use crate::ui::filechooser::{FcMsg, Location};
        let dir = std::env::temp_dir().join(format!("hyprdesk-fc-panel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "ligne un\nligne deux\n").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        let mut app = hôte();
        let mut r = Request::parse(Method::Open, "app", "", "Titre", &HashMap::new());
        r.current_folder = Some(dir.clone());
        let (reply, _shown, _answer) = Responder::channel();
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Ask {
            id: 1,
            req: Box::new(r),
            reply,
        })));
        let l = fc::list(&Location::Dir(dir.clone()));
        let _ = app.update(MF::Fc(FcMsg::Listed(Box::new(l))));
        let win = app.dialogue.carte.as_ref().unwrap().win;
        let panel = |app: &Hôte| {
            let f = app.dialogue.carte.as_ref().unwrap();
            (f.panel.wanted, f.panel.asked.clone())
        };
        // Déplié par défaut (visible sans réglage) ; aucune ligne : rien.
        assert_eq!(panel(&app), (true, None));
        assert!(panneau_montré(&app));
        assert!(!app.dialogue.animé(app.largeur()));

        // Une flèche : le rendu de la ligne commence, l'horloge tourne.
        use iced::keyboard::key::Named;
        let _ = app.update(MF::Touche(
            win,
            iced::keyboard::Key::Named(Named::ArrowDown),
        ));
        assert_eq!(panel(&app).1, Some(dir.join("a.txt")));
        let n = app
            .dialogue
            .carte
            .as_ref()
            .and_then(|f| f.panel.rendus.en_cours)
            .map(|r| r.numéro)
            .unwrap();
        assert!(app.dialogue.animé(app.largeur()));
        // Un rendu périmé est ignoré ; le bon est montré.
        let a = ql::load(&dir.join("a.txt"), None, true);
        let _ = app.update(MF::Fc(FcMsg::PanelLoaded(n + 7, Box::new(a.clone()))));
        assert!(app.dialogue.carte.as_ref().unwrap().panel.content.is_none());
        let _ = app.update(MF::Fc(FcMsg::PanelLoaded(n, Box::new(a))));
        assert!(
            app.dialogue
                .carte
                .as_ref()
                .unwrap()
                .panel
                .content
                .as_ref()
                .is_some_and(|c| c.path == dir.join("a.txt"))
        );
        assert!(!app.dialogue.animé(app.largeur()));

        // Le clic suit aussi ; un rendu trop long laisse la fiche, avec la raison.
        let _ = app.update(MF::Fc(FcMsg::Click(1)));
        assert_eq!(panel(&app).1, Some(dir.join("b.txt")));
        if let Some(r) = app
            .dialogue
            .carte
            .as_mut()
            .and_then(|f| f.panel.rendus.en_cours.as_mut())
        {
            r.début = Instant::now() - Duration::from_secs(120);
        }
        let _ = app.update(MF::Fc(FcMsg::PanelTick));
        let c = app.dialogue.carte.as_ref().unwrap().panel.content.clone();
        assert!(c.as_ref().is_some_and(
            |c| c.path == dir.join("b.txt") && c.note.as_deref().is_some_and(|n| !n.is_empty())
        ));
        assert!(
            app.dialogue
                .carte
                .as_ref()
                .unwrap()
                .panel
                .rendus
                .en_cours
                .is_none()
        );

        // La frappe garde le champ et le panneau suit la ligne qu'elle choisit.
        let _ = app.update(MF::Fc(FcMsg::Field("a".into())));
        assert_eq!(app.dialogue.carte.as_ref().unwrap().field, "a");
        assert_eq!(panel(&app).1, Some(dir.join("a.txt")));
        let _ = app.update(MF::Fc(FcMsg::Field(String::new())));

        // Espace : le Coup d'œil, sur la ligne choisie ; le panneau reste.
        let _ = app.update(MF::Touche(win, iced::keyboard::Key::Named(Named::Space)));
        assert!(app.ql.is_some());
        assert_eq!(panel(&app).1, Some(dir.join("a.txt")));
        let _ = app.ql_fermer();

        // Ctrl + Maj + P replie (rendu abandonné, état retenu), puis déplie.
        let ctrl_maj_p = |app: &mut Hôte| {
            let _ = app.update(MF::Mods(
                iced::keyboard::Modifiers::CTRL | iced::keyboard::Modifiers::SHIFT,
            ));
            let _ = app.update(MF::Touche(win, iced::keyboard::Key::Character("P".into())));
            let _ = app.update(MF::Mods(iced::keyboard::Modifiers::default()));
        };
        ctrl_maj_p(&mut app);
        assert_eq!(panel(&app), (false, None));
        assert!(!panneau_montré(&app));
        assert_eq!(
            std::fs::read_to_string(fc::panel_state_path()).unwrap(),
            "hidden\n"
        );
        // Replié, il ne suit plus rien.
        let _ = app.update(MF::Touche(
            win,
            iced::keyboard::Key::Named(Named::ArrowDown),
        ));
        assert_eq!(panel(&app).1, None);
        ctrl_maj_p(&mut app);
        assert_eq!(panel(&app), (true, Some(dir.join("b.txt"))));
        assert_eq!(
            std::fs::read_to_string(fc::panel_state_path()).unwrap(),
            "shown\n"
        );

        // Fenêtre trop étroite : replié par elle, le choix reste ; le
        // raccourci n'y change rien ; élargie, il reparaît.
        let _ = app.update(MF::Taille(win, iced::Size::new(900.0, 560.0)));
        assert!(!panneau_montré(&app));
        ctrl_maj_p(&mut app);
        assert!(app.dialogue.carte.as_ref().unwrap().panel.wanted);
        let _ = app.update(MF::Touche(win, iced::keyboard::Key::Named(Named::ArrowUp)));
        assert_eq!(panel(&app).1, Some(dir.join("b.txt")));
        let _ = app.update(MF::Taille(win, iced::Size::new(1200.0, 560.0)));
        assert!(panneau_montré(&app));
        assert_eq!(panel(&app).1, Some(dir.join("a.txt")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// MLG-424 : deux demandes à la suite. Celle d'une autre application
    /// attend (dite ouverte au service : pas de relais à gtk) ; celle de la
    /// même application remplace la sienne (l'ancienne finit sans réponse,
    /// « autre ») ; une demande abandonnée en attente est retirée ; la
    /// carte abandonnée se ferme et la suivante s'ouvre, comme à la
    /// fermeture de sa surface.
    #[test]
    fn dialogue_de_fichiers_a_la_suite() {
        use crate::filechooser::bus::{Answer, Event, Responder};
        use crate::filechooser::{Method, Request};
        use crate::ui::filechooser::FcMsg;
        use tokio::sync::oneshot::error::TryRecvError;
        let req = |app: &str, caller: &str| {
            let mut r = Request::parse(Method::Open, app, "", "Titre", &HashMap::new());
            r.caller = Some(caller.into());
            Box::new(r)
        };
        let mut app = hôte();
        let ask = |app: &mut Hôte, id, r| {
            let (reply, shown, answer) = Responder::channel();
            let _ = app.update(MF::Fc(FcMsg::Bus(Event::Ask { id, req: r, reply })));
            (shown, answer)
        };
        let open_id = |app: &Hôte| app.dialogue.carte.as_ref().map(|f| f.id);
        let queued = |app: &Hôte| -> Vec<u64> { app.dialogue.file.iter().map(|p| p.id).collect() };

        let (mut s1, mut a1) = ask(&mut app, 1, req("", ":1.10"));
        assert!(s1.try_recv().is_ok());
        // Deux autres applications : à la suite, dans l'ordre.
        let (mut s2, mut a2) = ask(&mut app, 2, req("", ":1.20"));
        let (mut s3, mut a3) = ask(&mut app, 3, req("", ":1.30"));
        assert!(s2.try_recv().is_ok() && s3.try_recv().is_ok());
        assert_eq!((open_id(&app), queued(&app)), (Some(1), vec![2, 3]));
        // La même application que la carte : elle la remplace.
        let win1 = app.dialogue.carte.as_ref().unwrap().win;
        let (mut s4, mut a4) = ask(&mut app, 4, req("", ":1.10"));
        assert!(s4.try_recv().is_ok());
        assert_eq!((open_id(&app), queued(&app)), (Some(4), vec![2, 3]));
        assert!(matches!(a1.try_recv(), Err(TryRecvError::Closed)));
        assert_ne!(app.dialogue.carte.as_ref().unwrap().win, win1);
        // La surface remplacée se ferme : rien ne change.
        let _ = app.update(MF::Fermée(win1));
        assert_eq!(open_id(&app), Some(4));
        // La même application qu'une demande en attente : elle la remplace,
        // à sa place.
        let (_s5, mut a5) = ask(&mut app, 5, req("", ":1.20"));
        assert_eq!(queued(&app), vec![5, 3]);
        assert!(matches!(a2.try_recv(), Err(TryRecvError::Closed)));
        // Une demande en attente abandonnée : retirée.
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Close { id: 3 })));
        assert_eq!(queued(&app), vec![5]);
        assert!(matches!(a3.try_recv(), Err(TryRecvError::Closed)));
        // La carte abandonnée : fermée sans réponse, la suivante s'ouvre.
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Close { id: 4 })));
        assert!(matches!(a4.try_recv(), Err(TryRecvError::Closed)));
        assert_eq!((open_id(&app), queued(&app)), (Some(5), vec![]));
        // Sa surface fermée sans réponse : annulée, plus rien n'attend.
        let win5 = app.dialogue.carte.as_ref().unwrap().win;
        let _ = app.update(MF::Fermée(win5));
        assert!(matches!(a5.try_recv(), Ok(Answer::Cancelled)));
        assert!(app.dialogue.carte.is_none());
    }

    /// MLG-414 : sans filtre de l'application, la carte offre « Tous les
    /// fichiers » (choisi d'office) et les types ; « Images » ne montre plus
    /// que les images (dossiers gardés), et la réponse porte ce filtre.
    #[test]
    fn dialogue_de_fichiers_filtre_par_type() {
        use crate::filechooser::bus::{Answer, Event, Responder};
        use crate::filechooser::{Method, Request};
        use crate::ui::filechooser::{FcMsg, FilterItem, Location};
        use iced::keyboard::key::Named;
        let dir = std::env::temp_dir().join(format!("hyprdesk-fc-filtre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.png"), "b").unwrap();
        let mut r = Request::parse(Method::Open, "app", "", "Titre", &HashMap::new());
        r.current_folder = Some(dir.clone());
        let mut app = hôte();
        let (reply, _shown, mut answer) = Responder::channel();
        let _ = app.update(MF::Fc(FcMsg::Bus(Event::Ask {
            id: 1,
            req: Box::new(r),
            reply,
        })));
        let l = fc::list(&Location::Dir(dir.clone()));
        let _ = app.update(MF::Fc(FcMsg::Listed(Box::new(l))));
        let names = |app: &Hôte| -> Vec<String> {
            let f = app.dialogue.carte.as_ref().unwrap();
            f.shown().iter().map(|e| e.name.clone()).collect()
        };
        let f = app.dialogue.carte.as_ref().unwrap();
        let offered: Vec<&str> = f.filters.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(offered.len(), 6, "{offered:?}");
        assert_eq!(offered[0], crate::i18n::tr("Tous les fichiers"));
        assert_eq!(f.filter, Some(0));
        let win = f.win;
        let images = crate::i18n::tr("Images").to_string();
        let i = offered.iter().position(|n| *n == images).unwrap();
        assert_eq!(names(&app), ["sous", "a.txt", "b.png"]);
        let _ = app.update(MF::Fc(FcMsg::Filter(FilterItem(i, images.clone()))));
        assert_eq!(names(&app), ["sous", "b.png"]);
        let down = iced::keyboard::Key::Named(Named::ArrowDown);
        let _ = app.update(MF::Touche(win, down.clone()));
        let _ = app.update(MF::Touche(win, down));
        let _ = app.update(MF::Touche(win, iced::keyboard::Key::Named(Named::Enter)));
        assert!(app.dialogue.carte.is_none());
        match answer.try_recv() {
            Ok(Answer::Chosen { paths, filter, .. }) => {
                assert_eq!(paths, vec![dir.join("b.png")]);
                assert_eq!(filter.map(|f| f.name), Some(images));
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// MLG-462 : sur un bus où aucun démon ne tourne (l'ancien nom privé de
    /// la carte n'est tenu par personne), le FileChooser du socle répond
    /// lui-même : la demande va à la carte du socle (`Dialogue`, dite
    /// ouverte au service, sa fenêtre demandée), `Request.Close` la ferme et
    /// l'application reçoit 2. Rien ne part à gtk.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn filechooser_sans_le_demon() {
        use crate::filechooser::{BUS_NAME, OBJECT_PATH, RESPONSE_OTHER, bus::Reply};
        use zbus::zvariant::OwnedObjectPath;
        let socle = zbus::Connection::session().await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        crate::filechooser::bus::servir_au_socle(&socle, tx)
            .await
            .unwrap();
        assert_eq!(
            crate::portal_socle::prendre_le_nom(&socle).await.unwrap(),
            zbus::fdo::RequestNameReply::PrimaryOwner
        );
        let tenu: bool = socle
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(crate::filedialog::ANCIEN_NOM_DE_LA_CARTE,),
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert!(!tenu, "aucun démon sur ce bus");
        // L'hôte : la carte du socle, en composant, dans son fil.
        let (ouverte_tx, mut ouverte) = mpsc::unbounded_channel();
        let (fermée_tx, mut fermée) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            let mut d = Dialogue::default();
            while let Some(ev) = rx.blocking_recv() {
                let _ = d.update(FcMsg::Bus(ev), fc::Contexte::default());
                for s in d.sorties() {
                    if let Sortie::Ouvrir { .. } = s {
                        let _ = ouverte_tx.send(());
                    }
                }
                if d.carte.is_none() {
                    let _ = fermée_tx.send(());
                }
            }
        });
        let portal = zbus::Connection::session().await.unwrap();
        // Le handle nomme une application présente (le portail lui-même).
        let nom = portal
            .unique_name()
            .unwrap()
            .trim_start_matches(':')
            .replace('.', "_");
        let handle =
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{nom}/t"))
                .unwrap();
        let appel = {
            let (portal, handle) = (portal.clone(), handle.clone());
            tokio::spawn(async move {
                let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
                portal
                    .call_method(
                        Some(BUS_NAME),
                        OBJECT_PATH,
                        Some(crate::filedialog::FILECHOOSER),
                        "OpenFile",
                        &(&handle, "org.essai.App", "", "Ouvrir", opts),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize::<Reply>()
                    .unwrap()
            })
        };
        let dans = Duration::from_secs(5);
        tokio::time::timeout(dans, ouverte.recv())
            .await
            .expect("la carte du socle s'ouvre")
            .unwrap();
        portal
            .call_method(
                Some(BUS_NAME),
                &handle,
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .await
            .unwrap();
        tokio::time::timeout(dans, fermée.recv())
            .await
            .expect("la carte se ferme")
            .unwrap();
        let r = tokio::time::timeout(dans, appel).await.unwrap().unwrap();
        assert_eq!(r.0, RESPONSE_OTHER);
    }
}
