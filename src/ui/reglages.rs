//! Les Réglages dans leur propre programme (MLG-797) : `hyprdesk-settings` sur
//! Hyprland, `kinesis-settings` sur Kinesis.
//!
//! Les pages sont celles du tiroir (`panel.rs`, `plugins/`), dans une fenêtre
//! ordinaire. L'[`App`] qui les porte ne tient que les Réglages
//! (`App::fenetre`) : ni bureau, ni barre, ni raccourcis, ni veille. Un
//! réglage changé est écrit dans `settings.lua` ; le bureau, qui surveille ce
//! fichier, l'applique. Bureau arrêté, la fenêtre s'ouvre quand même et le dit.
//!
//! Une seule fenêtre par session : un second lancement montre la première, sur
//! la page demandée.

use std::io::Write as _;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use iced::futures::{SinkExt as _, Stream};
use iced::widget::{Space, button, column, container, mouse_area, row};
use iced::window::Id;
use iced::{Alignment, Element, Length, Size, Subscription, Task, keyboard};

use super::panel::PanelMsg;
use super::{App, Msg, color, engine, hypr, listen, watch_stream};
use crate::control::{self, Command};
use crate::i18n::text;

/// Taille d'ouverture : la navigation et une page y tiennent côte à côte.
const TAILLE: Size = Size::new(1080.0, 780.0);
/// En dessous, la navigation passe en icônes seules, puis plus rien ne tient.
const TAILLE_MIN: Size = Size::new(420.0, 480.0);
/// Relevé du bureau : en marche ou arrêté, et ce que les pages en montrent.
const PRESENCE: Duration = Duration::from_secs(3);
/// La fenêtre attend sa configuration et son thème pour s'afficher, pas plus.
const ATTENTE: Duration = Duration::from_millis(1500);

/// Nom du programme, qui est aussi sa classe de fenêtre et sa commande.
pub fn nom() -> &'static str {
    match hyprdesk_compositeur::bureau::bureau() {
        hyprdesk_compositeur::bureau::Bureau::Hyprdesk => "hyprdesk-settings",
        hyprdesk_compositeur::bureau::Bureau::Kinesis => "kinesis-settings",
    }
}

/// Le programme a été lancé sous le nom des Réglages (lien vers `hyprdesk`).
pub fn appele_par_son_nom(argv0: Option<&std::ffi::OsStr>) -> bool {
    argv0
        .and_then(|a| std::path::Path::new(a).file_name())
        .is_some_and(|n| n == "hyprdesk-settings" || n == "kinesis-settings")
}

/// Ce que les pages montrent du bureau en marche et que lui seul connaît
/// (commande `settings-state`). Un champ inconnu ou absent garde son défaut :
/// la fenêtre et le bureau peuvent être de versions voisines.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Etat {
    /// hyprdesk affiche les notifications (sinon wayle, mako…).
    notifications: bool,
    silence: bool,
    silence_fin: Option<i64>,
    silence_mode: Option<String>,
    silence_nom: Option<String>,
    /// Applications qui demandent le silence, et leur raison.
    silence_demandes: Vec<(String, String)>,
    silence_partage: bool,
    partage_ecran: bool,
    /// Les raccourcis du bureau affiché sont en place : la capture d'une
    /// combinaison les rend.
    raccourcis_bureau: bool,
    historique: Vec<crate::notifications::Notification>,
    coffre: crate::mymfa::State,
    /// Écrans dont le Panorama est escamoté.
    panorama_caches: std::collections::BTreeSet<String>,
    /// Écrans dont les couleurs n'ont pas pu être posées, et pourquoi.
    couleurs: std::collections::BTreeMap<String, String>,
}

impl App {
    /// Côté bureau : les Réglages s'ouvrent dans leur programme.
    pub(super) fn reglages_en_fenetre(&self) -> bool {
        self.cfg.general.settings_window && !self.fenetre && !self.preview
    }

    /// Côté bureau : lance le programme des Réglages sur `page`. Déjà ouvert,
    /// il se montre sur cette page ; [`BASCULE`] le ferme s'il a le focus.
    pub(super) fn ouvrir_reglages(&mut self, page: &str) -> Task<Msg> {
        // Un tiroir resté ouvert (réglage changé entre-temps) laisse la place.
        let fermer = if self.panel_open() {
            let fermer = self.close_panel();
            if page == BASCULE {
                return fermer;
            }
            fermer
        } else {
            Task::none()
        };
        let commande = commande(&self.config_path, page);
        let page = page.to_string();
        let lancer = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    // Déjà ouverte : elle répond aussitôt, sans rien lancer.
                    if demander(&page).is_ok() {
                        return Ok(());
                    }
                    hypr::exec(&commande).map_err(|e| format!("{commande} : {e}"))
                })
                .await
            },
            |r| {
                if let Ok(Err(e)) = r {
                    tracing::warn!("{e}");
                }
                Msg::Noop
            },
        );
        Task::batch([fermer, lancer])
    }

    /// Côté bureau : la réponse à `settings-state`.
    pub(super) fn etat_reglages(&self) -> Etat {
        let t = &self.toasts;
        Etat {
            notifications: t.active,
            silence: t.dnd,
            silence_fin: t.dnd_until,
            silence_mode: t.dnd_mode.clone(),
            silence_nom: t.dnd_label.clone(),
            silence_demandes: t.inhibitors.clone(),
            silence_partage: t.share_auto,
            partage_ecran: t.share_on,
            raccourcis_bureau: self.in_submap,
            historique: t.history.clone(),
            coffre: self.mfa.clone(),
            panorama_caches: self.panorama.hidden.iter().cloned().collect(),
            couleurs: self.gamma.status().into_iter().collect(),
        }
    }

    /// Côté fenêtre : l'état reçu, rangé là où les pages le lisent. L'historique
    /// changé, la page qui en tire sa liste d'applications se relit.
    fn recevoir_etat(&mut self, e: Etat) -> Task<Msg> {
        let relire = self.toasts.history != e.historique;
        let t = &mut self.toasts;
        t.copie = true;
        t.active = e.notifications;
        t.dnd = e.silence;
        t.dnd_until = e.silence_fin;
        t.dnd_mode = e.silence_mode;
        t.dnd_label = e.silence_nom;
        t.inhibitors = e.silence_demandes;
        t.share_auto = e.silence_partage;
        t.share_on = e.partage_ecran;
        t.history = e.historique;
        self.in_submap = e.raccourcis_bureau;
        self.mfa = e.coffre;
        self.panorama.hidden = e.panorama_caches.into_iter().collect();
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        p.colors.status = e.couleurs.into_iter().collect();
        let tab = p.tab;
        if relire && matches!(tab, "notifications" | "focus") {
            super::plugins::on_show(self, tab)
        } else {
            Task::none()
        }
    }
}

/// Un relevé du bureau : arrêté, ou en marche avec ce qu'il a répondu (rien
/// d'un hyprdesk plus ancien, qui ne connaît pas la commande).
#[derive(Debug, Clone, PartialEq)]
enum Bureau {
    Arrete,
    EnMarche(Option<Box<Etat>>),
}

fn relever() -> Bureau {
    match control::send(Command::SettingsState) {
        Err(_) => Bureau::Arrete,
        Ok(r) => Bureau::EnMarche(serde_json::from_str(&r).ok().map(Box::new)),
    }
}

#[derive(Debug, Clone)]
enum Message {
    Ui(Box<Msg>),
    /// Affiche la fenêtre : la configuration est lue, ou elle tarde trop.
    Ouvrir,
    Bureau(Bureau),
    /// Une autre commande demande une page à cette fenêtre.
    Demande(String),
    /// Bouton ou raccourci des Réglages, la fenêtre étant ouverte : elle a le
    /// focus (`true`), elle se ferme ; sinon elle se montre.
    Bascule(bool),
    /// Lance le bureau arrêté.
    Lancer,
}

/// « Page » demandée par le bouton et le raccourci des Réglages : ouvrir, ou
/// fermer la fenêtre qui a déjà le focus.
pub const BASCULE: &str = "--toggle";

/// Commande qui ouvre les Réglages sur `page` : ce binaire, sans dépendre du
/// lien `hyprdesk-settings`.
fn commande(config: &std::path::Path, page: &str) -> String {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| hyprdesk_compositeur::bureau::bureau().nom().into());
    let mut c = format!(
        "{} --config {} settings window",
        crate::launch::sh_quote(&exe),
        crate::launch::sh_quote(&config.to_string_lossy())
    );
    if !page.is_empty() {
        c.push(' ');
        c.push_str(&crate::launch::sh_quote(page));
    }
    c
}

fn ui(m: Msg) -> Message {
    Message::Ui(Box::new(m))
}

struct Reglages {
    app: App,
    win: Id,
    /// L'ouverture, tant qu'elle n'a pas eu lieu.
    ouvrir: Option<Task<Message>>,
    /// `None` : pas encore relevé, la fenêtre n'en dit rien.
    bureau: Option<bool>,
}

impl Reglages {
    fn boot(config_path: PathBuf, page: String) -> (Self, Task<Message>) {
        let (win, ouvrir) = iced::window::open(iced::window::Settings {
            size: TAILLE,
            min_size: Some(TAILLE_MIN),
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: nom().into(),
                ..Default::default()
            },
            ..Default::default()
        });
        let (mut app, charger) = App::boot_fenetre(config_path);
        // La fenêtre tient la place d'un écran : les pages demandent l'écran
        // qu'elles règlent, connu dès la première réponse du compositeur.
        app.surfaces.insert(win, String::new());
        app.sizes.insert(win, TAILLE);
        let montrer = app.update_inner(Msg::Control(Command::Settings(page)));
        (
            Self {
                app,
                win,
                ouvrir: Some(ouvrir.discard()),
                bureau: None,
            },
            Task::batch([
                charger.map(ui).chain(Task::done(Message::Ouvrir)),
                Task::perform(async { tokio::time::sleep(ATTENTE).await }, |()| {
                    Message::Ouvrir
                }),
                App::applications().map(ui),
                montrer.map(ui),
                Task::perform(releve(), Message::Bureau),
            ]),
        )
    }

    fn update(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Ui(m) => self.ui(*m).map(ui),
            Message::Ouvrir => self.ouvrir.take().unwrap_or_else(Task::none),
            Message::Bureau(b) => {
                // Le thème choisi pendant l'arrêt est posé par la fenêtre.
                self.app.sans_bureau = b == Bureau::Arrete;
                self.bureau = Some(b != Bureau::Arrete);
                match b {
                    Bureau::EnMarche(Some(e)) => self.app.recevoir_etat(*e).map(ui),
                    // Rien de ce qu'il tenait n'est plus vrai.
                    _ => self.app.recevoir_etat(Etat::default()).map(ui),
                }
            }
            Message::Demande(page) if page == BASCULE => Task::perform(
                async {
                    tokio::task::spawn_blocking(a_le_focus)
                        .await
                        .unwrap_or(false)
                },
                Message::Bascule,
            ),
            Message::Bascule(true) => self.app.close_panel().map(ui),
            Message::Bascule(false) => {
                premier_plan();
                Task::none()
            }
            Message::Demande(page) => {
                premier_plan();
                if page.is_empty() {
                    return Task::none();
                }
                self.ui(Msg::Control(Command::Settings(page))).map(ui)
            }
            Message::Lancer => {
                let exe = std::env::current_exe()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| hyprdesk_compositeur::bureau::bureau().nom().into());
                let commande = format!(
                    "{} --config {} start",
                    crate::launch::sh_quote(&exe),
                    crate::launch::sh_quote(&self.app.config_path.to_string_lossy())
                );
                if let Err(e) = hypr::exec(&commande) {
                    tracing::warn!("{commande} : {e}");
                }
                Task::none()
            }
        }
    }

    fn ui(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Closed(id) if id == self.win => self.app.close_panel(),
            Msg::Panel(PanelMsg::Deplacer) => iced::window::drag(self.win),
            // L'état du compositeur sert aux pages ; ce que le bureau en fait
            // (surfaces, règles, fenêtres) reste au bureau.
            Msg::Hypr(hypr::Update::Monitors(liste)) => self.ecrans(liste),
            Msg::Hypr(hypr::Update::Workspaces(liste)) => {
                self.app.workspaces = liste;
                Task::none()
            }
            Msg::Hypr(hypr::Update::Clients(liste, _)) => {
                self.app.clients = liste;
                Task::none()
            }
            Msg::Hypr(_) => Task::none(),
            // Une page ouverte par la recherche ou par une autre page.
            Msg::Control(Command::Settings(_)) => self.app.update_inner(m),
            // Le reste s'adresse au bureau : mire, assistant, visite…
            Msg::Control(c) => au_bureau(c),
            Msg::OpenAssistant => au_bureau(Command::Assistant),
            Msg::AskLyra(origine, texte) => au_bureau(Command::Ask(origine, texte)),
            Msg::Panel(PanelMsg::Tour(super::tour::TourMsg::Start)) => au_bureau(Command::Tour),
            // Le menu d'édition du bureau est une surface à lui.
            Msg::EditMenu(..) => Task::none(),
            // Échap ne ferme pas une fenêtre : il vide la recherche.
            Msg::Key(_, keyboard::Key::Named(keyboard::key::Named::Escape))
                if self.echap_libre() =>
            {
                if self
                    .app
                    .panel
                    .as_ref()
                    .is_some_and(|p| !p.search.is_empty())
                {
                    self.app.update_inner(Msg::Panel(PanelMsg::SearchClear))
                } else {
                    Task::none()
                }
            }
            m => self.app.update_inner(m),
        }
    }

    /// Échap n'est attendu par rien dans la page : ni capture d'un raccourci,
    /// ni valeur d'un curseur en cours de saisie.
    fn echap_libre(&self) -> bool {
        self.app
            .panel
            .as_ref()
            .is_some_and(|p| p.keys.capture.is_none() && p.slider.is_none())
    }

    /// Écrans relus : la fenêtre règle celui qui a le focus.
    fn ecrans(&mut self, liste: Vec<hypr::Monitor>) -> Task<Msg> {
        let Some(m) = liste.iter().find(|m| m.focused).or_else(|| liste.first()) else {
            return Task::none();
        };
        self.app.surfaces.insert(self.win, m.name.clone());
        self.app.monitors = liste;
        App::detect_screens()
    }

    fn view(&self, id: Id) -> Element<'_, Message> {
        if id != self.win {
            return Space::new().into();
        }
        let page = self.app.view_surface(id).map(ui);
        match self.bandeau() {
            Some(b) => column![b, page].into(),
            None => page,
        }
    }

    /// Bureau arrêté : ce que deviennent les changements, et de quoi le lancer.
    fn bandeau(&self) -> Option<Element<'_, Message>> {
        if self.bureau != Some(false) {
            return None;
        }
        let th = &self.app.cfg.general.theme;
        let (fg, accent) = (color(th.fg, 1.0), color(th.accent, 0.18));
        let taille = super::tokens::ts(13.0);
        // Il tient le haut de la fenêtre : on la prend aussi par lui.
        let bandeau =
            container(
                row![
                    text("hyprdesk est arrêté : vos changements sont enregistrés, il les appliquera à son prochain démarrage.")
                        .font(self.app.font)
                        .size(taille)
                        .color(fg)
                        .width(Length::Fill),
                    button(text("Démarrer").font(self.app.font).size(taille))
                        .padding([6, 14])
                        .on_press(Message::Lancer),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            )
            .padding([10, 24])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(accent.into()),
                ..Default::default()
            });
        Some(
            mouse_area(bandeau)
                .on_press(ui(Msg::Panel(PanelMsg::Deplacer)))
                .interaction(iced::mouse::Interaction::Grab)
                .into(),
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(hypr::stream).map(Msg::Hypr),
            Subscription::run_with(self.app.config_path.clone(), |p: &PathBuf| {
                watch_stream(p.as_path())
            })
            .map(|_| Msg::ConfigChanged),
            Subscription::run(engine::stream).map(|_| Msg::ThemeEngineChanged),
            Subscription::run(super::plugins::index::status_stream),
            Subscription::run(crate::launch::apps_changes).map(Msg::Apps),
            iced::window::resize_events().map(|(id, s)| Msg::Resized(id, s)),
            iced::window::close_events().map(Msg::Closed),
            iced::event::listen_with(listen),
        ];
        subs.extend(self.app.abonnements_reglages());
        if self.app.animating() {
            subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Msg::Frame));
        }
        Subscription::batch([
            Subscription::batch(subs).map(ui),
            Subscription::run(demandes),
            Subscription::run(presence),
        ])
    }
}

/// Confie une commande au bureau ; arrêté, elle est sans objet.
pub(super) fn au_bureau(c: Command) -> Task<Msg> {
    Task::perform(
        async move { tokio::task::spawn_blocking(move || control::send(c)).await },
        |r| {
            if let Ok(Err(e)) = r {
                tracing::warn!("{e}");
            }
            Msg::Noop
        },
    )
}

async fn releve() -> Bureau {
    tokio::task::spawn_blocking(relever)
        .await
        .unwrap_or(Bureau::Arrete)
}

/// L'état du bureau, dit quand il change.
fn presence() -> impl Stream<Item = Message> {
    iced::stream::channel(
        1,
        async |mut out: iced::futures::channel::mpsc::Sender<Message>| {
            let mut vu = None;
            loop {
                tokio::time::sleep(PRESENCE).await;
                let b = releve().await;
                if vu.as_ref() != Some(&b) {
                    vu = Some(b.clone());
                    let _ = out.send(Message::Bureau(b)).await;
                }
            }
        },
    )
}

// -- Une seule fenêtre par session -------------------------------------------

/// À côté du verrou du bureau. Pas plus longue que `hyprdesk.sock` : le
/// dossier porte la signature de la session, et un chemin de socket n'a que
/// 107 caractères.
fn socket() -> PathBuf {
    crate::single::lock_path().with_file_name("reglages.sock")
}

/// Demande la page à la fenêtre déjà ouverte.
fn demander(page: &str) -> std::io::Result<()> {
    let mut s = UnixStream::connect(socket())?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    s.write_all(format!("{page}\n").as_bytes())
}

/// Les pages demandées par les lancements suivants.
fn demandes() -> impl Stream<Item = Message> {
    iced::stream::channel(
        4,
        async |mut out: iced::futures::channel::mpsc::Sender<Message>| {
            use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader};
            let chemin = socket();
            // Le verrou est tenu : une socket restée là est celle d'une
            // fenêtre qui n'est plus.
            let _ = std::fs::remove_file(&chemin);
            let ecoute = match tokio::net::UnixListener::bind(&chemin) {
                Ok(l) => l,
                Err(e) => {
                    tracing::warn!("{} : {e}", chemin.display());
                    return;
                }
            };
            while let Ok((s, _)) = ecoute.accept().await {
                let mut ligne = String::new();
                let lu = tokio::time::timeout(
                    Duration::from_secs(2),
                    BufReader::new(s.take(4096)).read_line(&mut ligne),
                )
                .await;
                if matches!(lu, Ok(Ok(_))) {
                    let _ = out.send(Message::Demande(ligne.trim().to_string())).await;
                }
            }
        },
    )
}

/// La fenêtre des Réglages est la fenêtre active.
fn a_le_focus() -> bool {
    hyprpanel_core::ipc::query_json("activewindow")
        .is_ok_and(|w| w["class"].as_str() == Some(nom()))
}

/// Amène la fenêtre au premier plan : sous Wayland, le compositeur seul le peut.
fn premier_plan() {
    std::thread::spawn(|| {
        let adresse = hyprpanel_core::ipc::query_json("clients")
            .ok()
            .and_then(|v| {
                v.as_array()?.iter().find_map(|c| {
                    (c["class"].as_str() == Some(nom()))
                        .then(|| c["address"].as_str().map(str::to_string))
                        .flatten()
                })
            });
        if let Some(a) = adresse
            && let Err(e) = hypr::focus_window(&a)
        {
            tracing::warn!("{e}");
        }
    });
}

/// La règle de la fenêtre : flottante et centrée à sa taille, épinglée, donc
/// au-dessus des autres et sur l'espace affiché. `ecran` : ce que l'écran
/// offre ; plus petit que la fenêtre, elle s'y tient. Reposée sans s'empiler.
fn règle_lua(ecran: Option<Size>) -> String {
    let taille = ecran.map_or(TAILLE, |e| {
        Size::new(
            TAILLE.width.min(e.width * 0.94),
            TAILLE.height.min(e.height * 0.94),
        )
    });
    format!(
        "if __hyprdesk_reglages then pcall(function() __hyprdesk_reglages:set_enabled(false) end) end\n\
         __hyprdesk_reglages = hl.window_rule({{ name = \"hyprdesk-settings\", \
         match = {{ class = \"^({})$\" }}, float = true, pin = true, size = \"{:.0} {:.0}\", center = true }})\n",
        nom(),
        taille.width,
        taille.height
    )
}

/// Pose la règle (bloquant, court), avant que la fenêtre s'ouvre.
fn poser_règle() {
    let ecran = hypr::monitors().ok().and_then(|liste| {
        let m = liste.iter().find(|m| m.focused).or(liste.first())?;
        let (g, h, d, b) = m.reserved;
        Some(Size::new(m.width as f32 - g - d, m.height as f32 - h - b))
    });
    if let Err(e) = hyprpanel_core::ipc::eval(&règle_lua(ecran)) {
        tracing::debug!("règle des Réglages non posée : {e}");
    }
}

/// Ouvre la fenêtre sur `page` (`screens`, `screens/ecran`, `?mots`), ou la
/// montre si elle est déjà ouverte.
pub fn run(config_path: PathBuf, page: Option<String>) -> Result<(), String> {
    let verrou = socket().with_extension("lock");
    let _garde = match crate::single::acquire(&verrou) {
        Ok(g) => g,
        Err(_) => return demander(page.as_deref().unwrap_or("")).map_err(|e| e.to_string()),
    };
    // Ouverte avant tout premier lancement du bureau : lui laisser son bureau
    // de départ, que des réglages déjà enregistrés empêcheraient.
    if let Err(e) = crate::config::ensure_exists(&config_path) {
        tracing::warn!("{} : {e}", config_path.display());
    }
    let page = page
        .filter(|p| p != BASCULE)
        .unwrap_or_else(|| super::plugins::desktop::INFO.id.to_string());
    poser_règle();
    let fin = iced::daemon(
        move || Reglages::boot(config_path.clone(), page.clone()),
        Reglages::update,
        Reglages::view,
    )
    .settings(iced::Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        ..Default::default()
    })
    .title(|_: &Reglages, _| crate::i18n::tr("Réglages").to_string())
    .theme(|r: &Reglages, _| r.app.theme.clone())
    .subscription(Reglages::subscription)
    .run()
    .map_err(|e| e.to_string());
    // Les repères d'« Identifier » ne survivent pas aux Réglages.
    let _ = control::send(Command::Identify(false));
    fin
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reglages() -> Reglages {
        let (r, _) = Reglages::boot(
            PathBuf::from("/tmp/hyprdesk-reglages-essai/hyprdesk.lua"),
            "screens".into(),
        );
        r
    }

    /// Au premier plan et à sa taille, sauf sur un écran plus petit qu'elle.
    #[test]
    fn regle_de_la_fenetre() {
        let l = règle_lua(Some(Size::new(1920.0, 1040.0)));
        assert!(l.contains("float = true, pin = true"));
        assert!(l.contains("size = \"1080 780\""));
        assert!(l.find("set_enabled(false)") < l.find("hl.window_rule"));
        let l = règle_lua(Some(Size::new(1000.0, 700.0)));
        assert!(l.contains("size = \"940 658\""));
    }

    #[test]
    fn nom_du_lien() {
        let par = |s: &str| appele_par_son_nom(Some(std::ffi::OsStr::new(s)));
        assert!(par("/usr/bin/hyprdesk-settings"));
        assert!(par("kinesis-settings"));
        assert!(!par("/usr/bin/hyprdesk"));
        assert!(!appele_par_son_nom(None));
    }

    /// Un affichage essayé et pas encore gardé est rétabli quand la fenêtre se
    /// ferme, d'où que vienne la fermeture : le délai partirait avec elle.
    #[test]
    fn fermer_retablit_l_affichage_pas_encore_garde() {
        let ecran = |nom: &str| crate::screens::Screen {
            name: nom.into(),
            description: String::new(),
            enabled: true,
            width: 1600,
            height: 900,
            refresh: 60.0,
            modes: Vec::new(),
            x: 0,
            y: 0,
            scale: 1.0,
            transform: 0,
            mirror: String::new(),
            vrr: false,
            color: Default::default(),
        };
        for fermeture in [
            |r: &Reglages| Message::Ui(Box::new(Msg::Closed(r.win))),
            |_: &Reglages| Message::Bascule(true),
        ] {
            let mut r = reglages();
            r.app.screens = vec![ecran("essai")];
            let echeance = std::time::Instant::now() + Duration::from_secs(15);
            r.app.screens_pending = Some((vec![ecran("avant")], echeance));
            let m = fermeture(&r);
            let _ = r.update(m);
            assert!(r.app.screens_pending.is_none());
            assert_eq!(r.app.screens[0].name, "avant");
        }
    }

    /// Le bureau ouvre la fenêtre par sa propre commande ; la page, que le
    /// lanceur compose avec les mots cherchés, reste un seul argument.
    #[test]
    fn commande_d_ouverture() {
        let config = std::path::Path::new("/tmp/mon dossier/hyprdesk.lua");
        let c = commande(config, "screens/ecran?la nuit");
        assert!(
            c.ends_with(
                " --config '/tmp/mon dossier/hyprdesk.lua' settings window 'screens/ecran?la nuit'"
            ),
            "{c}"
        );
        assert!(commande(config, "").ends_with(" settings window"));
        assert!(socket().file_name().unwrap().len() <= "hyprdesk.sock".len());
    }

    /// Un aperçu, un essai ou la fenêtre elle-même n'en lance pas une autre ;
    /// le réglage coupé, les Réglages restent dans le tiroir.
    #[test]
    fn qui_ouvre_la_fenetre() {
        let mut bureau = App::boot_with(PathBuf::from("/tmp/hyprdesk-ui-test/config.lua"), true).0;
        assert!(bureau.cfg.general.settings_window);
        assert!(!bureau.reglages_en_fenetre(), "aperçu");
        assert!(!reglages().app.reglages_en_fenetre(), "la fenêtre");
        bureau.preview = false;
        assert!(bureau.reglages_en_fenetre());
        std::sync::Arc::make_mut(&mut bureau.cfg)
            .general
            .settings_window = false;
        assert!(!bureau.reglages_en_fenetre());
    }

    /// La fenêtre s'ouvre sur la page demandée, sans attendre le compositeur,
    /// et la page prend toute sa largeur.
    #[test]
    fn ouverte_sur_la_page_demandee() {
        let r = reglages();
        let p = r.app.panel.as_ref().expect("les Réglages sont ouverts");
        assert_eq!((p.win, p.surface), (r.win, r.win));
        assert_eq!(r.app.size_of(r.win), TAILLE);
        assert!(r.app.panel_width() > TAILLE.width);
    }

    /// `settings.lua` illisible : la fenêtre s'ouvre, mais n'écrit rien par
    /// dessus. Corrigé, il redevient modifiable.
    #[test]
    fn un_fichier_illisible_n_est_pas_recrit() {
        let d = std::env::temp_dir().join(format!("hyprdesk-reglages-{}", std::process::id()));
        let config = d.join("hyprdesk.lua");
        let fichier = crate::config::lua::settings_path(&config);
        std::fs::create_dir_all(fichier.parent().unwrap()).unwrap();
        std::fs::write(&fichier, "ceci n'est pas du Lua (").unwrap();
        let ouvrir = || Reglages::boot(config.clone(), "desktop".into()).0;
        assert!(!ouvrir().app.reglages_lus);
        std::fs::remove_file(&fichier).unwrap();
        assert!(
            ouvrir().app.reglages_lus,
            "pas encore de réglages : rien à perdre"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Ce que le bureau répond se retrouve dans les pages ; arrêté, plus rien
    /// n'en reste.
    #[test]
    fn l_etat_du_bureau_arrive_aux_pages() {
        let mut bureau = App::boot_with(PathBuf::from("/tmp/hyprdesk-ui-test/config.lua"), true).0;
        bureau.toasts.active = true;
        bureau.toasts.dnd = true;
        bureau.toasts.dnd_until = Some(42);
        bureau.mfa.installed = true;
        bureau.panorama.hidden.insert("DP-3".into());
        let ligne = serde_json::to_string(&bureau.etat_reglages()).unwrap();
        assert!(!ligne.contains('\n'));

        let mut r = reglages();
        let recu = Bureau::EnMarche(serde_json::from_str(&ligne).ok());
        let _ = r.update(Message::Bureau(recu));
        assert!(!r.app.sans_bureau && r.bandeau().is_none());
        assert!(r.app.toasts.active && r.app.toasts.dnd && r.app.mfa.installed);
        assert_eq!(r.app.toasts.dnd_until, Some(42));
        assert!(r.app.panorama.hidden.contains("DP-3"));

        let _ = r.update(Message::Bureau(Bureau::Arrete));
        assert!(r.app.sans_bureau && r.bandeau().is_some());
        assert!(!r.app.toasts.active && !r.app.toasts.dnd && !r.app.mfa.installed);
        // Un hyprdesk plus ancien répond autre chose : il est là quand même.
        let _ = r.update(Message::Bureau(Bureau::EnMarche(None)));
        assert!(r.bandeau().is_none());
    }

    /// Un écran annoncé ne crée ni bureau ni barre : la fenêtre note le sien.
    #[test]
    fn un_ecran_ne_cree_aucune_surface() {
        let mut r = reglages();
        let ecran = |nom: &str, focused| hypr::Monitor {
            name: nom.into(),
            dpms_off: false,
            width: 1920,
            height: 1080,
            workspace: "1".into(),
            base: String::new(),
            focused,
            reserved: (0.0, 40.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
            scale: 1.0,
        };
        let _ = r.ui(Msg::Hypr(hypr::Update::Monitors(vec![
            ecran("DP-1", false),
            ecran("DP-2", true),
        ])));
        assert_eq!(r.app.surfaces.len(), 1);
        assert_eq!(r.app.surfaces[&r.win], "DP-2");
        assert!(r.app.bar_surfaces.is_empty());
        // La place réservée à la barre ne rogne pas la fenêtre.
        assert_eq!(r.app.size_of(r.win), TAILLE);
    }

    /// Une page demandée à la fenêtre se montre, même après une recherche.
    #[test]
    fn une_page_demandee_efface_la_recherche() {
        let mut r = reglages();
        let _ = r.ui(Msg::Panel(PanelMsg::Search("écran".into())));
        let _ = r.ui(Msg::Control(Command::Settings("theme".into())));
        assert_eq!(r.app.panel.as_ref().map(|p| p.search.as_str()), Some(""));
    }

    /// Échap vide la recherche et laisse la fenêtre ouverte.
    #[test]
    fn echap_ne_ferme_pas() {
        let mut r = reglages();
        let echap = || {
            Msg::Key(
                Id::unique(),
                keyboard::Key::Named(keyboard::key::Named::Escape),
            )
        };
        let _ = r.ui(Msg::Panel(PanelMsg::Search("écran".into())));
        let _ = r.ui(echap());
        assert_eq!(r.app.panel.as_ref().map(|p| p.search.as_str()), Some(""));
        let _ = r.ui(echap());
        assert!(r.app.panel.is_some() && r.app.panel_fade.is_none());
    }
}
