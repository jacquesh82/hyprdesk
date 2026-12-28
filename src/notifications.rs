//! Démon de notifications freedesktop (`org.freedesktop.Notifications`,
//! spécification 1.2) : les applications envoient leurs notifications à
//! hyprdesk, qui les affiche (bulles, centre de notifications) et renvoie
//! les actions choisies et les fermetures.
//!
//! Le nom n'est pris que s'il est libre (`DoNotQueue`) : un démon déjà en
//! place (wayle, mako, dunst, swaync…) reste maître, hyprdesk n'insiste pas.
//!
//! Affichage : bulles (`ui::toasts`). Historique, module de la barre et « Ne
//! pas déranger » liront aussi `Store` et les champs gardés ici (icône,
//! transient, desktop-entry, catégorie).
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

pub const NAME: &str = "org.freedesktop.Notifications";
pub const PATH: &str = "/org/freedesktop/Notifications";
/// hyprdesk tient le nom du service dans ce processus : l'état publié
/// (`state_path`) est alors le bon, lu sans processus par `hd.notifications()`.
pub static SERVED: AtomicBool = AtomicBool::new(false);
/// Notifications gardées pour l'historique.
pub const HISTORY: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Raison de fermeture (spécification) : expirée, fermée par l'utilisateur,
/// par `CloseNotification`, autre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
    Undefined = 4,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    /// Icône : nom du thème ou chemin (`app_icon`, sinon les hints image).
    pub icon: String,
    pub summary: String,
    pub body: String,
    /// (clé, libellé) ; `default` : action d'un clic sur la notification.
    pub actions: Vec<(String, String)>,
    /// Icône de chaque action (hint `action-icons`), dans le même ordre que
    /// `actions` : nom du thème d'icônes ou chemin d'image ; rien si l'action
    /// n'en a pas.
    pub action_icons: Vec<Option<String>>,
    pub urgency: Urgency,
    /// Délai demandé (ms) : -1 au choix du serveur, 0 jamais.
    pub timeout_ms: i32,
    /// Reste après une action (`resident`).
    pub resident: bool,
    /// Pas d'historique (`transient`).
    pub transient: bool,
    /// Application d'origine (`desktop-entry`).
    pub desktop_entry: Option<String>,
    pub category: Option<String>,
    /// Non lue (HIG SYS-02) : depuis son entrée dans l'historique, un
    /// remplacement compris, jusqu'à l'ouverture d'une liste de l'historique.
    pub unread: bool,
}

/// Ce que le serveur signale à l'interface.
#[derive(Debug, Clone, PartialEq)]
// La notification dépasse 200 octets depuis ses icônes d'actions : l'événement
// ne circule qu'une fois par notification, sur le canal du serveur.
#[allow(clippy::large_enum_variant)]
pub enum Event {
    /// Nouvelle notification, ou remplacement (même id).
    Shown(Notification),
    /// Fermée par l'application (`CloseNotification`).
    Closed(u32),
    /// hyprdesk tient le nom du service : c'est lui qui affiche.
    Active,
    /// Les applications qui demandent le silence (`Inhibit`, MLG-479) :
    /// (application, raison), dans l'ordre des demandes.
    Inhibitors(Vec<(String, String)>),
}

/// Une demande de silence d'une application (`Inhibit`, extension de KDE au
/// service `org.freedesktop.Notifications`) : tenue jusqu'à `UnInhibit` ou
/// jusqu'au départ de son demandeur du bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inhibitor {
    pub cookie: u32,
    /// Nom unique du demandeur sur le bus.
    pub sender: String,
    pub app: String,
    pub reason: String,
}

/// Demandes de silence en cours, et le Silence de l'interface : ensemble, la
/// propriété `Inhibited`.
#[derive(Debug, Default)]
pub struct Inhibitors {
    next: u32,
    pub list: Vec<Inhibitor>,
    /// Le Silence (ou un mode Concentration) est allumé dans l'interface.
    pub silence: bool,
}

impl Inhibitors {
    /// Inscrit une demande : son jeton, jamais 0.
    pub fn add(&mut self, sender: &str, app: &str, reason: &str) -> u32 {
        self.next = self.next.wrapping_add(1).max(1);
        let cookie = self.next;
        self.list.push(Inhibitor {
            cookie,
            sender: sender.to_string(),
            app: app.replace(['\n', '\r', '\t'], " "),
            reason: reason.replace(['\n', '\r', '\t'], " "),
        });
        cookie
    }

    /// Retire les demandes qui répondent à `gone` : vrai si une est partie.
    pub fn remove(&mut self, gone: impl Fn(&Inhibitor) -> bool) -> bool {
        let before = self.list.len();
        self.list.retain(|i| !gone(i));
        self.list.len() != before
    }

    /// Ce que voit l'interface : (application, raison).
    pub fn snapshot(&self) -> Vec<(String, String)> {
        self.list
            .iter()
            .map(|i| (i.app.clone(), i.reason.clone()))
            .collect()
    }

    pub fn inhibited(&self) -> bool {
        self.silence || !self.list.is_empty()
    }
}

/// État pour le module de barre et `hyprdesk notifications` :
/// `$XDG_RUNTIME_DIR/hyprdesk-notifications.txt` — `dnd=0|1`, `count=N`,
/// `unread=N` (non lues, HIG SYS-02), `dnd_until=<échéance>` (Silence à fin
/// programmée, HIG PAT-04), puis `n=<app>\t<titre>\t<texte>` (les plus
/// récentes d'abord).
pub fn state_path() -> std::path::PathBuf {
    crate::policy::private_runtime_or_unusable().join("hyprdesk-notifications.txt")
}

/// « Ne pas déranger » gardé d'une session à l'autre.
pub fn dnd_path() -> std::path::PathBuf {
    crate::layout::state_dir().join("dnd")
}

/// L'heure de « ce soir » : la HIG ne la chiffre pas (managing-notifications
/// › Integrating with Focus).
pub const EVENING_HOUR: u32 = 18;

/// Fin du Silence (HIG PAT-04), par le mot de la commande de contrôle : `1h`,
/// « une heure » ; `soir`, « jusqu'à ce soir ». Sans mot : jusqu'à
/// désactivation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SilenceEnd {
    Hour,
    Evening,
}

impl SilenceEnd {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "1h" => Some(Self::Hour),
            "soir" => Some(Self::Evening),
            _ => None,
        }
    }

    /// Échéance, en secondes depuis l'époque ; `None` quand la fin est déjà
    /// passée : « ce soir », le soir.
    pub fn deadline(self, now: chrono::DateTime<chrono::Local>) -> Option<i64> {
        match self {
            Self::Hour => Some(now.timestamp() + 3600),
            Self::Evening => {
                let evening = now
                    .date_naive()
                    .and_hms_opt(EVENING_HOUR, 0, 0)?
                    .and_local_timezone(chrono::Local)
                    .single()?;
                (now < evening).then_some(evening.timestamp())
            }
        }
    }
}

/// Le Silence gardé d'une session à l'autre et sa fin facultative : échéance
/// en secondes depuis l'époque, à l'horloge murale (HIG PAT-04). `mode` : le
/// mode Concentration en service (`focus::Modes`, MLG-479) ; `None`, le
/// « Ne pas déranger » ordinaire.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Silence {
    pub until: Option<i64>,
    pub mode: Option<String>,
    /// Allumé par un partage d'écran (MLG-479) : il s'éteint à sa fin.
    pub share: bool,
}

/// L'heure courante, en secondes depuis l'époque.
pub fn unix_now() -> i64 {
    chrono::Local::now().timestamp()
}

/// L'échéance du Silence en toutes lettres, heure locale : « 18:00 ».
pub fn silence_end_label(until: i64) -> String {
    chrono::DateTime::from_timestamp(until, 0)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

impl Silence {
    /// Relit le fichier gardé : `None`, le Silence est coupé. Une échéance
    /// passée n'est plus du Silence (redémarrage, reprise de veille) : le
    /// fichier est retiré. Un fichier sans `until=` date d'avant les fins.
    pub fn load() -> Option<Self> {
        let text = std::fs::read_to_string(dnd_path()).ok()?;
        let (silence, expired) = Self::read(&text, unix_now());
        if expired {
            Self::off();
        }
        silence
    }

    /// Lit le contenu du fichier à l'heure dite : (`None`, vrai) quand son
    /// échéance est passée.
    fn read(text: &str, now: i64) -> (Option<Self>, bool) {
        let until = text
            .lines()
            .find_map(|l| l.strip_prefix("until="))
            .and_then(|u| u.trim().parse().ok());
        let mode = text
            .lines()
            .find_map(|l| l.strip_prefix("mode="))
            .map(str::trim)
            .filter(|m| !m.is_empty() && *m != crate::focus::DND)
            .map(str::to_string);
        let share = text.lines().any(|l| l.trim() == "share=1");
        match until {
            Some(t) if t <= now => (None, true),
            _ => (Some(Self { until, mode, share }), false),
        }
    }

    /// Allume le Silence, jusqu'à son échéance ou jusqu'à désactivation.
    pub fn save(&self) {
        let p = dnd_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&p, self.render());
    }

    /// Le contenu du fichier gardé.
    fn render(&self) -> String {
        let mut out = match self.until {
            Some(t) => format!("until={t}\n"),
            None => "1\n".to_string(),
        };
        if let Some(m) = &self.mode {
            out.push_str(&format!("mode={m}\n"));
        }
        if self.share {
            out.push_str("share=1\n");
        }
        out
    }

    /// Éteint le Silence.
    pub fn off() {
        let _ = std::fs::remove_file(dnd_path());
    }
}

/// Passage du Silence, application par application (HIG PAT-05) : ce que
/// hyprdesk sait d'une application depuis sa première notification critique.
/// Accordé, ses critiques traversent le Silence ; refusé, elles vont à
/// l'historique seules, comme les autres. Une application absente n'a encore
/// jamais envoyé de critique : son passage est accordé, et c'est la première
/// fois — sa bulle l'explique et permet de le refuser.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Passage {
    /// (clé d'application, passage accordé), dans l'ordre de leur inscription.
    pub apps: Vec<(String, bool)>,
}

/// Fichier du passage du Silence : une ligne par application, `clé=1` (accordé)
/// ou `clé=0` (refusé).
pub fn passage_path() -> std::path::PathBuf {
    crate::layout::state_dir().join("passage-silence")
}

impl Passage {
    /// Relit le fichier gardé : rien, s'il manque ou s'il est illisible.
    pub fn load() -> Self {
        std::fs::read_to_string(passage_path())
            .map(|t| Self::read(&t))
            .unwrap_or_default()
    }

    /// Les lignes `clé=0|1` ; les autres sont ignorées.
    fn read(text: &str) -> Self {
        Self {
            apps: text
                .lines()
                .filter_map(|l| {
                    let (key, value) = l.rsplit_once('=')?;
                    matches!(value.trim(), "0" | "1")
                        .then(|| (key.trim().to_string(), value.trim() == "1"))
                })
                .collect(),
        }
    }

    /// Décision d'une application ; `None` : elle n'a encore jamais envoyé de
    /// notification critique.
    pub fn granted(&self, key: &str) -> Option<bool> {
        self.apps
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, granted)| *granted)
    }

    /// Inscrit ou remplace la décision d'une application.
    pub fn set(mut self, key: &str, granted: bool) -> Self {
        self.apps.retain(|(k, _)| k != key);
        self.apps.push((key.to_string(), granted));
        self
    }

    /// Garde l'état d'une session à l'autre.
    pub fn save(&self) {
        let p = passage_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&p, self.render());
    }

    /// Le contenu du fichier gardé.
    fn render(&self) -> String {
        self.apps
            .iter()
            .map(|(k, g)| format!("{k}={}\n", u8::from(*g)))
            .collect()
    }
}

/// Style de remise d'une application (HIG SYS-03) : ce que devient une
/// notification ordinaire de cette application.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Delivery {
    /// La bulle s'efface après son délai : le style par défaut.
    #[default]
    Banner,
    /// La bulle reste jusqu'à sa fermeture, comme une critique.
    Alert,
    /// L'historique seul, sans bulle, comme une basse urgence.
    Silent,
}

impl Delivery {
    /// Le mot du fichier gardé.
    const fn word(self) -> &'static str {
        match self {
            Self::Banner => "banniere",
            Self::Alert => "alerte",
            Self::Silent => "silencieux",
        }
    }

    /// Le mot du fichier gardé ; `None` s'il n'en est pas un.
    fn parse(word: &str) -> Option<Self> {
        match word {
            "banniere" => Some(Self::Banner),
            "alerte" => Some(Self::Alert),
            "silencieux" => Some(Self::Silent),
            _ => None,
        }
    }
}

/// Autorisation d'une application (HIG PAT-02) : ce qu'hyprdesk sait d'elle
/// depuis qu'elle a demandé à envoyer des notifications. Refusée, ses
/// notifications ne sont ni montrées ni gardées ; accordée, elles lui sont
/// remises dans son style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authorization {
    pub granted: bool,
    /// Sans objet pour une application refusée : le style par défaut.
    pub delivery: Delivery,
}

/// Autorisations, application par application (HIG PAT-02, PAT-07). Une
/// application absente n'a encore jamais demandé : sa première notification
/// porte la demande.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Authorizations {
    /// (clé d'application, décision), dans l'ordre de leur inscription.
    pub apps: Vec<(String, Authorization)>,
}

/// Fichier des autorisations : une ligne par application — `clé=0` (refusée),
/// `clé=1` (accordée, bannières), `clé=1:alerte`, `clé=1:silencieux`.
pub fn authorizations_path() -> std::path::PathBuf {
    crate::layout::state_dir().join("notifications-apps")
}

impl Authorizations {
    /// Relit le fichier gardé : rien, s'il manque ou s'il est illisible.
    pub fn load() -> Self {
        std::fs::read_to_string(authorizations_path())
            .map(|t| Self::read(&t))
            .unwrap_or_default()
    }

    /// Les lignes `clé=0|1[:style]` ; les autres sont ignorées.
    fn read(text: &str) -> Self {
        Self {
            apps: text
                .lines()
                .filter_map(|l| {
                    let (key, value) = l.rsplit_once('=')?;
                    let value = value.trim();
                    let (flag, word) = value
                        .split_once(':')
                        .map_or((value, None), |(f, w)| (f, Some(w)));
                    // Refusée, une application n'a pas de style : `0:…` ne
                    // se lit pas.
                    let (granted, delivery) = match (flag, word) {
                        ("0", None) => (false, Delivery::default()),
                        ("1", None) => (true, Delivery::default()),
                        ("1", Some(w)) => (true, Delivery::parse(w)?),
                        _ => return None,
                    };
                    Some((key.trim().to_string(), Authorization { granted, delivery }))
                })
                .collect(),
        }
    }

    /// Décision d'une application ; `None` : elle n'a encore jamais demandé.
    pub fn get(&self, key: &str) -> Option<Authorization> {
        self.apps
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, a)| *a)
    }

    /// L'application est-elle autorisée ; `None` : elle n'a encore jamais
    /// demandé.
    pub fn granted(&self, key: &str) -> Option<bool> {
        self.get(key).map(|a| a.granted)
    }

    /// Inscrit ou remplace la décision d'une application.
    pub fn set(mut self, key: &str, decision: Authorization) -> Self {
        self.apps.retain(|(k, _)| k != key);
        self.apps.push((
            key.to_string(),
            Authorization {
                delivery: if decision.granted {
                    decision.delivery
                } else {
                    Delivery::default()
                },
                ..decision
            },
        ));
        self
    }

    /// Garde l'état d'une session à l'autre.
    pub fn save(&self) {
        let p = authorizations_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&p, self.render());
    }

    /// Le contenu du fichier gardé.
    fn render(&self) -> String {
        self.apps
            .iter()
            .map(|(k, a)| match (a.granted, a.delivery) {
                (false, _) => format!("{k}=0\n"),
                (true, Delivery::Banner) => format!("{k}=1\n"),
                (true, style) => format!("{k}=1:{}\n", style.word()),
            })
            .collect()
    }
}

/// Texte de l'état : un champ par ligne, tabulations et sauts de ligne remplacés.
pub fn render_state(dnd: bool, until: Option<i64>, history: &[Notification]) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let unread = history.iter().filter(|n| n.unread).count();
    let mut out = format!(
        "dnd={}\ncount={}\nunread={unread}\n",
        u8::from(dnd),
        history.len()
    );
    if dnd && let Some(t) = until {
        out.push_str(&format!("dnd_until={t}\n"));
    }
    for n in history.iter().take(30) {
        out.push_str(&format!(
            "n={}\t{}\t{}\n",
            clean(&n.app),
            clean(&n.summary),
            clean(&n.body)
        ));
    }
    out
}

fn hint_str(h: &HashMap<String, OwnedValue>, k: &str) -> Option<String> {
    h.get(k)
        .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
        .filter(|s| !s.is_empty())
}

fn hint_bool(h: &HashMap<String, OwnedValue>, k: &str) -> bool {
    h.get(k)
        .and_then(|v| bool::try_from(v.try_clone().ok()?).ok())
        .unwrap_or(false)
}

/// Urgence : octet 0, 1, 2 (certaines applications envoient un autre entier).
fn hint_urgency(h: &HashMap<String, OwnedValue>) -> Urgency {
    let n = h
        .get("urgency")
        .and_then(|v| {
            let byte = u8::try_from(v.try_clone().ok()?).ok().map(i64::from);
            byte.or_else(|| i32::try_from(v.try_clone().ok()?).ok().map(i64::from))
        })
        .unwrap_or(1);
    match n {
        0 => Urgency::Low,
        2 => Urgency::Critical,
        _ => Urgency::Normal,
    }
}

/// Liste plate [clé, libellé, clé, libellé…] → paires (une clé sans libellé
/// en fin de liste est ignorée).
pub fn parse_actions(list: &[String]) -> Vec<(String, String)> {
    list.as_chunks::<2>()
        .0
        .iter()
        .map(|[k, l]| (k.clone(), l.clone()))
        .collect()
}

/// Préfixe de la clé d'une action destructrice (HIG SYS-17).
pub const DESTRUCTIVE_PREFIX: &str = "destructive:";

/// Action destructrice (HIG SYS-17). La spécification freedesktop 1.2 n'en
/// définit pas : convention de hyprdesk, documentée dans le guide — la clé de
/// l'action commence par `destructive:`. Elle est renvoyée telle quelle à
/// l'application quand on l'appelle.
pub fn is_destructive(key: &str) -> bool {
    key.starts_with(DESTRUCTIVE_PREFIX)
}

impl Notification {
    /// L'action d'indice `index` est destructrice (HIG SYS-17).
    pub fn is_destructive(&self, index: usize) -> bool {
        self.actions
            .get(index)
            .is_some_and(|(k, _)| is_destructive(k))
    }
}

/// Hint `action-icons` : une icône par action, dans le même ordre ; `-` ou
/// vide : aucune. Le préfixe `image://` introduit le chemin (ou l'adresse)
/// d'une image : il est retiré, la résolution des icônes lit les chemins.
/// Rien si le hint n'est pas un tableau.
pub fn parse_action_icons(h: &HashMap<String, OwnedValue>) -> Vec<Option<String>> {
    let Some(v) = h.get("action-icons") else {
        return Vec::new();
    };
    let Some(items) = v
        .try_clone()
        .ok()
        .and_then(|v| match zbus::zvariant::Value::from(v) {
            zbus::zvariant::Value::Array(items) => Some(items),
            _ => None,
        })
    else {
        return Vec::new();
    };
    items
        .iter()
        .map(|v| match v {
            zbus::zvariant::Value::Str(s) => {
                let s = s.as_str();
                let s = s.strip_prefix("image://").unwrap_or(s);
                (!s.is_empty() && s != "-").then(|| s.to_string())
            }
            _ => None,
        })
        .collect()
}

/// Construit la notification reçue par `Notify`.
#[allow(clippy::too_many_arguments)]
pub fn build(
    id: u32,
    app: &str,
    app_icon: &str,
    summary: &str,
    body: &str,
    actions: &[String],
    hints: &HashMap<String, OwnedValue>,
    timeout_ms: i32,
) -> Notification {
    let icon = Some(app_icon.to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| hint_str(hints, "image-path"))
        .or_else(|| hint_str(hints, "image_path"))
        .unwrap_or_default();
    Notification {
        id,
        app: app.to_string(),
        icon,
        summary: summary.to_string(),
        body: body.to_string(),
        actions: parse_actions(actions),
        action_icons: parse_action_icons(hints),
        urgency: hint_urgency(hints),
        timeout_ms,
        resident: hint_bool(hints, "resident"),
        transient: hint_bool(hints, "transient"),
        desktop_entry: hint_str(hints, "desktop-entry"),
        category: hint_str(hints, "category"),
        unread: true,
    }
}

/// Notifications ouvertes et historique, partagés avec l'interface.
#[derive(Debug, Default)]
pub struct Store {
    /// Les plus récentes en dernier.
    pub list: Vec<Notification>,
}

impl Store {
    /// Ajoute ou remplace (même id), en gardant au plus `HISTORY`.
    pub fn put(&mut self, n: Notification) {
        if let Some(old) = self.list.iter_mut().find(|o| o.id == n.id) {
            *old = n;
            return;
        }
        self.list.push(n);
        let extra = self.list.len().saturating_sub(HISTORY);
        self.list.drain(..extra);
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.list.len();
        self.list.retain(|n| n.id != id);
        before != self.list.len()
    }
}

/// Le serveur publié sur le bus de session.
pub struct Server {
    next: AtomicU32,
    pub store: Arc<Mutex<Store>>,
    pub inhibitors: Arc<Mutex<Inhibitors>>,
    tx: tokio::sync::mpsc::UnboundedSender<Event>,
}

impl Server {
    pub fn new(tx: tokio::sync::mpsc::UnboundedSender<Event>) -> Server {
        Server {
            next: AtomicU32::new(1),
            store: Default::default(),
            inhibitors: Default::default(),
            tx,
        }
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn inhibitors(&self) -> std::sync::MutexGuard<'_, Inhibitors> {
        self.inhibitors.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        // Remplacement seulement d'une notification connue ; sinon, nouvel id.
        let id = if replaces_id != 0 && self.store().list.iter().any(|n| n.id == replaces_id) {
            replaces_id
        } else {
            self.next.fetch_add(1, Ordering::Relaxed)
        };
        let n = build(
            id,
            &app_name,
            &app_icon,
            &summary,
            &body,
            &actions,
            &hints,
            expire_timeout,
        );
        self.store().put(n.clone());
        let _ = self.tx.send(Event::Shown(n));
        id
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        if self.store().remove(id) {
            let _ = self.tx.send(Event::Closed(id));
            Self::notification_closed(&emitter, id, Reason::Closed as u32).await?;
        }
        Ok(())
    }

    fn get_capabilities(&self) -> Vec<String> {
        [
            "actions",
            "action-icons",
            "body",
            "icon-static",
            "persistence",
        ]
        .map(String::from)
        .to_vec()
    }

    /// Demande de silence d'une application (extension de KDE, MLG-479) :
    /// présentation, partage d'écran… Tenue jusqu'à `UnInhibit` ou jusqu'au
    /// départ du demandeur du bus ; les alertes critiques passent comme sous
    /// le Silence. Rend le jeton à rendre à `UnInhibit`.
    async fn inhibit(
        &self,
        desktop_entry: String,
        reason: String,
        _hints: HashMap<String, OwnedValue>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> u32 {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let app = Some(desktop_entry.trim())
            .filter(|s| !s.is_empty())
            .map_or_else(
                || sender.clone(),
                |s| s.trim_end_matches(".desktop").to_string(),
            );
        let (cookie, list) = {
            let mut i = self.inhibitors();
            (i.add(&sender, &app, reason.trim()), i.snapshot())
        };
        let _ = self.tx.send(Event::Inhibitors(list));
        let _ = self.inhibited_changed(&emitter).await;
        cookie
    }

    /// Fin d'une demande de silence : seul son demandeur peut la rendre.
    async fn un_inhibit(
        &self,
        cookie: u32,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let (gone, list) = {
            let mut i = self.inhibitors();
            (
                i.remove(|x| x.cookie == cookie && x.sender == sender),
                i.snapshot(),
            )
        };
        if gone {
            let _ = self.tx.send(Event::Inhibitors(list));
            let _ = self.inhibited_changed(&emitter).await;
        }
    }

    /// Les notifications sont retenues : Silence, mode Concentration ou
    /// demande d'une application.
    #[zbus(property)]
    fn inhibited(&self) -> bool {
        self.inhibitors().inhibited()
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "hyprdesk".into(),
            "hyprdesk".into(),
            env!("CARGO_PKG_VERSION").into(),
            "1.2".into(),
        )
    }

    #[zbus(signal)]
    pub async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

/// Serveur en place : connexion, état partagé, événements pour l'interface.
pub struct Handle {
    pub conn: zbus::Connection,
    pub store: Arc<Mutex<Store>>,
    pub inhibitors: Arc<Mutex<Inhibitors>>,
    pub events: tokio::sync::mpsc::UnboundedReceiver<Event>,
}

/// Publie le serveur et prend le nom s'il est libre ; `Ok(None)` si un autre
/// démon de notifications est déjà en place.
pub async fn start(conn: zbus::Connection) -> zbus::Result<Option<Handle>> {
    let (tx, events) = tokio::sync::mpsc::unbounded_channel();
    let server = Server::new(tx);
    let store = server.store.clone();
    let inhibitors = server.inhibitors.clone();
    conn.object_server().at(PATH, server).await?;
    let r = conn
        .request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::DoNotQueue.into())
        .await;
    match r {
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner)
        | Ok(zbus::fdo::RequestNameReply::AlreadyOwner) => Ok(Some(Handle {
            conn,
            store,
            inhibitors,
            events,
        })),
        Ok(_) | Err(zbus::Error::NameTaken) => {
            let _ = conn.object_server().remove::<Server, _>(PATH).await;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

impl Handle {
    fn emitter(&self) -> zbus::Result<SignalEmitter<'_>> {
        SignalEmitter::new(&self.conn, PATH)
    }

    /// Annonce un changement de la propriété `Inhibited`.
    async fn inhibited_changed(&self) -> zbus::Result<()> {
        let iface = self
            .conn
            .object_server()
            .interface::<_, Server>(PATH)
            .await?;
        iface
            .get()
            .await
            .inhibited_changed(iface.signal_emitter())
            .await
    }

    /// Le Silence de l'interface s'allume ou s'éteint : `Inhibited` suit.
    pub async fn set_silence(&self, on: bool) -> zbus::Result<()> {
        let changed = {
            let mut i = self.inhibitors.lock().unwrap_or_else(|e| e.into_inner());
            let before = i.inhibited();
            i.silence = on;
            before != i.inhibited()
        };
        if changed {
            self.inhibited_changed().await?;
        }
        Ok(())
    }

    /// Un nom quitte le bus : ses demandes de silence tombent. Rend la liste
    /// restante quand une est partie.
    pub async fn release(&self, name: &str) -> zbus::Result<Option<Vec<(String, String)>>> {
        let list = {
            let mut i = self.inhibitors.lock().unwrap_or_else(|e| e.into_inner());
            if !i.remove(|x| x.sender == name) {
                return Ok(None);
            }
            i.snapshot()
        };
        self.inhibited_changed().await?;
        Ok(Some(list))
    }

    /// L'utilisateur choisit une action ; la notification se ferme sauf
    /// si elle est `resident`.
    pub async fn invoke(&self, id: u32, key: &str) -> zbus::Result<()> {
        let e = self.emitter()?;
        Server::action_invoked(&e, id, key).await?;
        let resident = self
            .store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list
            .iter()
            .any(|n| n.id == id && n.resident);
        if !resident {
            self.dismiss(id, Reason::Dismissed).await?;
        }
        Ok(())
    }

    /// Ferme une notification (expirée, ou par l'utilisateur).
    pub async fn dismiss(&self, id: u32, reason: Reason) -> zbus::Result<()> {
        let known = self
            .store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if known {
            let e = self.emitter()?;
            Server::notification_closed(&e, id, reason as u32).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hints(pairs: &[(&str, OwnedValue)]) -> HashMap<String, OwnedValue> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.try_clone().unwrap()))
            .collect()
    }

    /// Icônes des actions (HIG SYS-18) : une par action, `-` pour aucune,
    /// `image://` devant un chemin.
    #[test]
    fn icones_des_actions() {
        assert_eq!(
            parse_action_icons(&HashMap::new()),
            Vec::<Option<String>>::new()
        );
        let h = hints(&[(
            "action-icons",
            OwnedValue::try_from(zbus::zvariant::Value::from(vec![
                "mail-reply-sender",
                "-",
                "image:///tmp/a.png",
                "",
            ]))
            .unwrap(),
        )]);
        assert_eq!(
            parse_action_icons(&h),
            vec![
                Some("mail-reply-sender".to_string()),
                None,
                Some("/tmp/a.png".to_string()),
                None,
            ]
        );
        // Hint d'un autre type : rien, la notification garde ses actions.
        let h = hints(&[(
            "action-icons",
            OwnedValue::try_from(zbus::zvariant::Value::from("x")).unwrap(),
        )]);
        assert!(parse_action_icons(&h).is_empty());
        let n = build(
            1,
            "a",
            "i",
            "t",
            "b",
            &["k".into(), "Libellé".into()],
            &h,
            -1,
        );
        assert_eq!(n.actions, vec![("k".to_string(), "Libellé".to_string())]);
        assert!(n.action_icons.is_empty());
    }

    #[test]
    fn notification_construite() {
        let h = hints(&[
            ("urgency", OwnedValue::from(2u8)),
            ("resident", OwnedValue::from(true)),
            (
                "desktop-entry",
                OwnedValue::try_from(zbus::zvariant::Value::from("firefox")).unwrap(),
            ),
            (
                "image-path",
                OwnedValue::try_from(zbus::zvariant::Value::from("/tmp/a.png")).unwrap(),
            ),
        ]);
        let acts = [
            "default".to_string(),
            "Ouvrir".into(),
            "reply".into(),
            "Répondre".into(),
            "orphelin".into(),
        ];
        let n = build(7, "Firefox", "", "Titre", "Corps", &acts, &h, -1);
        assert_eq!(n.urgency, Urgency::Critical);
        assert!(n.resident && !n.transient);
        assert_eq!(n.icon, "/tmp/a.png");
        assert_eq!(n.desktop_entry.as_deref(), Some("firefox"));
        assert_eq!(
            n.actions,
            vec![
                ("default".into(), "Ouvrir".into()),
                ("reply".into(), "Répondre".into())
            ]
        );
        let n = build(
            8,
            "x",
            "dialog-information",
            "s",
            "b",
            &[],
            &HashMap::new(),
            0,
        );
        assert_eq!(
            (n.urgency, n.icon.as_str()),
            (Urgency::Normal, "dialog-information")
        );
    }

    #[test]
    fn historique_borne_et_remplacement() {
        let mut s = Store::default();
        for id in 1..=(HISTORY as u32 + 5) {
            s.put(build(id, "a", "", "s", "b", &[], &HashMap::new(), -1));
        }
        assert_eq!(s.list.len(), HISTORY);
        assert_eq!(s.list.first().unwrap().id, 6);
        let last = s.list.last().unwrap().id;
        s.put(build(
            last,
            "a",
            "",
            "remplacée",
            "b",
            &[],
            &HashMap::new(),
            -1,
        ));
        assert_eq!(s.list.len(), HISTORY);
        assert_eq!(s.list.last().unwrap().summary, "remplacée");
        assert!(s.remove(last) && !s.remove(last));
    }

    async fn notify(app: &zbus::Connection, replaces: u32, summary: &str) -> u32 {
        let body = (
            "essai",
            replaces,
            "",
            summary,
            "corps",
            vec!["default", "Ouvrir"],
            HashMap::<&str, zbus::zvariant::Value>::new(),
            -1i32,
        );
        app.call_method(Some(NAME), PATH, Some(NAME), "Notify", &body)
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    #[tokio::test]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn serveur_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let mut h = start(conn).await.unwrap().expect("nom libre");
        let app = zbus::Connection::session().await.unwrap();
        let call = |m: &'static str| app.call_method(Some(NAME), PATH, Some(NAME), m, &());
        let info: (String, String, String, String) = call("GetServerInformation")
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert_eq!(info.0, "hyprdesk");
        let caps: Vec<String> = call("GetCapabilities")
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert!(caps.contains(&"actions".to_string()));
        let id: u32 = notify(&app, 0, "un").await;
        let Some(Event::Shown(n)) = h.events.recv().await else {
            panic!()
        };
        assert_eq!((n.id, n.summary.as_str()), (id, "un"));
        let again: u32 = notify(&app, id, "deux").await;
        assert_eq!(again, id, "remplacement");
        let Some(Event::Shown(n)) = h.events.recv().await else {
            panic!()
        };
        assert_eq!(n.summary, "deux");
        app.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &(id,))
            .await
            .unwrap();
        assert_eq!(h.events.recv().await, Some(Event::Closed(id)));
        assert!(h.store.lock().unwrap().list.is_empty());
        // Un second serveur trouve le nom pris : il s'efface.
        let other = zbus::Connection::session().await.unwrap();
        assert!(start(other).await.unwrap().is_none());
        // Action puis fermeture (non résidente).
        let id: u32 = notify(&app, 0, "trois").await;
        let _ = h.events.recv().await;
        h.invoke(id, "default").await.unwrap();
        assert!(h.store.lock().unwrap().list.is_empty());
    }

    #[test]
    fn etat_pour_la_barre() {
        let n = |id: u32, app: &str, s: &str, b: &str| Notification {
            id,
            app: app.into(),
            icon: String::new(),
            summary: s.into(),
            body: b.into(),
            actions: Vec::new(),
            action_icons: Vec::new(),
            urgency: Urgency::Normal,
            timeout_ms: -1,
            resident: false,
            transient: false,
            desktop_entry: None,
            category: None,
            unread: false,
        };
        let out = render_state(
            true,
            None,
            &[
                n(2, "kitty", "Fini", "cargo\ttest\nok"),
                n(1, "hyprdesk", "Capture", ""),
            ],
        );
        assert_eq!(
            out,
            "dnd=1\ncount=2\nunread=0\nn=kitty\tFini\tcargo test ok\nn=hyprdesk\tCapture\t\n"
        );
    }

    /// HIG SYS-02 : l'état compte les non lues à part de la longueur de
    /// l'historique ; une notification reçue est non lue.
    #[test]
    fn l_etat_compte_les_non_lues() {
        let mut a = build(1, "kitty", "", "Fini", "", &[], &HashMap::new(), -1);
        let mut b = build(2, "signal", "", "Message", "", &[], &HashMap::new(), -1);
        let c = build(3, "hyprdesk", "", "Capture", "", &[], &HashMap::new(), -1);
        assert!(a.unread && b.unread && c.unread);
        a.unread = false;
        b.unread = false;
        let out = render_state(false, None, &[a, b, c]);
        assert!(out.starts_with("dnd=0\ncount=3\nunread=1\n"), "{out}");
    }

    #[test]
    fn fin_du_silence() {
        use chrono::TimeZone;
        let at = |h: u32, m: u32| {
            chrono::Local
                .with_ymd_and_hms(2026, 11, 24, h, m, 0)
                .unwrap()
        };
        let morning = at(9, 15);
        assert_eq!(
            SilenceEnd::Hour.deadline(morning),
            Some(morning.timestamp() + 3600)
        );
        assert_eq!(
            SilenceEnd::Evening.deadline(morning),
            Some(at(EVENING_HOUR, 0).timestamp())
        );
        // Le soir, « jusqu'à ce soir » est déjà passé.
        assert_eq!(SilenceEnd::Evening.deadline(at(18, 0)), None);
        assert_eq!(SilenceEnd::Evening.deadline(at(23, 30)), None);
        assert_eq!(SilenceEnd::parse("1h"), Some(SilenceEnd::Hour));
        assert_eq!(SilenceEnd::parse("soir"), Some(SilenceEnd::Evening));
        assert_eq!(SilenceEnd::parse("nuit"), None);
    }

    /// Demande de silence d'une application (MLG-479) : `Inhibit` tient,
    /// `Inhibited` suit ; seul le demandeur rend son jeton ; le Silence de
    /// l'interface compte aussi ; un demandeur parti du bus perd sa demande.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn demande_de_silence_sur_le_bus() {
        use iced::futures::StreamExt;
        let mut h = start(zbus::Connection::session().await.unwrap())
            .await
            .unwrap()
            .expect("nom libre sur un bus d'essai");
        let client = zbus::Connection::session().await.unwrap();
        let other = zbus::Connection::session().await.unwrap();
        let proxy = |c: &zbus::Connection| zbus::Proxy::new_owned(c.clone(), NAME, PATH, NAME);
        let (p, q) = (proxy(&client).await.unwrap(), proxy(&other).await.unwrap());
        let inhibited = |p: &zbus::Proxy<'static>| {
            let p = p.clone();
            async move {
                p.get_property::<bool>("Inhibited")
                    .await
                    .unwrap_or_else(|e| panic!("{e}"))
            }
        };
        assert!(!inhibited(&p).await);
        let hints: HashMap<String, zbus::zvariant::Value<'_>> = HashMap::new();
        let cookie: u32 = p
            .call(
                "Inhibit",
                &("org.kde.okular.desktop", "Présentation", &hints),
            )
            .await
            .unwrap();
        assert_ne!(cookie, 0);
        match h.events.recv().await {
            Some(Event::Inhibitors(l)) => {
                assert_eq!(l, [("org.kde.okular".into(), "Présentation".into())])
            }
            e => panic!("{e:?}"),
        }
        // Lecture directe : le cache du proxy suivrait PropertiesChanged.
        let direct = zbus::fdo::PropertiesProxy::builder(&other)
            .destination(NAME)
            .unwrap()
            .path(PATH)
            .unwrap()
            .build()
            .await
            .unwrap();
        let iface = zbus::names::InterfaceName::from_static_str(NAME).unwrap();
        let read = || async {
            bool::try_from(direct.get(iface.clone(), "Inhibited").await.unwrap()).unwrap()
        };
        assert!(read().await);
        // Un autre que le demandeur ne rend pas le jeton.
        let () = q.call("UnInhibit", &(cookie,)).await.unwrap();
        assert!(read().await);
        let () = p.call("UnInhibit", &(cookie,)).await.unwrap();
        assert!(matches!(h.events.recv().await, Some(Event::Inhibitors(l)) if l.is_empty()));
        assert!(!read().await);
        // Le Silence de l'interface compte.
        h.set_silence(true).await.unwrap();
        assert!(read().await);
        h.set_silence(false).await.unwrap();
        // Le demandeur quitte le bus : sa demande tombe.
        let name = client.unique_name().unwrap().to_string();
        let _: u32 = p.call("Inhibit", &("", "", &hints)).await.unwrap();
        assert!(
            matches!(h.events.recv().await, Some(Event::Inhibitors(l)) if l == [(name.clone(), String::new())])
        );
        let dbus = zbus::fdo::DBusProxy::new(&h.conn).await.unwrap();
        let mut gone = dbus.receive_name_owner_changed().await.unwrap();
        drop(p);
        drop(client);
        loop {
            let sig = gone.next().await.unwrap();
            let a = sig.args().unwrap();
            if a.name().as_str() == name && a.new_owner().is_none() {
                break;
            }
        }
        assert_eq!(h.release(&name).await.unwrap(), Some(vec![]));
        assert!(!read().await);
    }

    #[test]
    fn silence_garde_d_une_session_a_l_autre() {
        let now = 1_000_000;
        // Fichier d'avant les fins : allumé sans échéance.
        assert_eq!(Silence::read("1\n", now), (Some(Silence::default()), false));
        let t = (now + 600).to_string();
        assert_eq!(
            Silence::read(&format!("until={t}\n"), now),
            (
                Some(Silence {
                    until: Some(now + 600),
                    ..Silence::default()
                }),
                false
            )
        );
        // Échéance passée (reprise de veille, redémarrage) : plus de Silence.
        assert_eq!(
            Silence::read(&format!("until={t}\n"), now + 600),
            (None, true)
        );
        assert_eq!(
            Silence::read("until=rien\n", now),
            (Some(Silence::default()), false)
        );
        // Mode Concentration en service (MLG-479) ; `dnd`, le Silence ordinaire.
        let travail = Silence {
            until: Some(now + 600),
            mode: Some("travail".into()),
            share: true,
        };
        assert_eq!(
            Silence::read(&travail.render(), now),
            (Some(travail), false)
        );
        assert_eq!(
            Silence::read("1\nmode=dnd\n", now),
            (Some(Silence::default()), false)
        );
    }

    #[test]
    fn etat_avec_la_fin_du_silence() {
        let out = render_state(true, Some(1_000_600), &[]);
        assert_eq!(out, "dnd=1\ncount=0\nunread=0\ndnd_until=1000600\n");
        assert_eq!(render_state(false, None, &[]), "dnd=0\ncount=0\nunread=0\n");
    }

    /// HIG PAT-05 : le passage du Silence se décide application par
    /// application, à la première notification critique. Une application
    /// absente n'a pas de décision ; un refus remplace un accord et survit à
    /// une relecture.
    #[test]
    fn passage_du_silence_par_application() {
        let mut passage = Passage::default();
        assert_eq!(passage.granted("kitty"), None, "jamais vue : première fois");
        assert_eq!(Passage::read(""), Passage::default());
        passage = passage.set("kitty", true).set("org.example.Chat", true);
        assert_eq!(passage.granted("kitty"), Some(true));
        passage = passage.set("kitty", false);
        assert_eq!(passage.render(), "org.example.Chat=1\nkitty=0\n");
        let relu = Passage::read(&format!("{}\nbruit\ncassé=2\n\n", passage.render()));
        assert_eq!(relu, passage, "une ligne par application, dans l'ordre");
        assert_eq!(
            relu.granted("cassé"),
            None,
            "une ligne illisible ne décide rien"
        );
    }

    /// HIG PAT-02 et SYS-03 : une décision par application — accordée, avec
    /// son style de remise, ou refusée — gardée d'une session à l'autre ; une
    /// application absente n'a encore jamais demandé.
    #[test]
    fn autorisations_par_application() {
        let refusee = Authorization {
            granted: false,
            delivery: Delivery::Silent,
        };
        let mut actuelles = Authorizations::default();
        assert_eq!(actuelles.granted("kitty"), None, "jamais demandé");
        assert_eq!(Authorizations::read(""), Authorizations::default());
        actuelles = actuelles
            .set(
                "kitty",
                Authorization {
                    granted: true,
                    delivery: Delivery::Alert,
                },
            )
            .set("org.example.Chat", refusee)
            .set(
                "firefox",
                Authorization {
                    granted: true,
                    delivery: Delivery::default(),
                },
            );
        assert_eq!(actuelles.granted("kitty"), Some(true));
        assert_eq!(
            actuelles.get("kitty").map(|a| a.delivery),
            Some(Delivery::Alert)
        );
        assert_eq!(
            actuelles.render(),
            "kitty=1:alerte\norg.example.Chat=0\nfirefox=1\n",
            "refusée : pas de style"
        );
        let relues = Authorizations::read(&format!(
            "{}\nbruit\na=2\nc=1:inconnu\nd=0:alerte\n",
            actuelles.render()
        ));
        assert_eq!(relues, actuelles, "une ligne par application, dans l'ordre");
        for illisible in ["a", "c", "d"] {
            assert_eq!(relues.get(illisible), None, "{illisible} ne décide rien");
        }
        assert_eq!(
            Authorizations::read("b=0\nb=1:banniere\n").get("b"),
            Some(Authorization {
                granted: true,
                delivery: Delivery::Banner
            }),
            "la dernière ligne d'une application décide ; bannières sans style"
        );
        let remplacee = relues.set("kitty", refusee);
        assert_eq!(
            remplacee.render(),
            "org.example.Chat=0\nfirefox=1\nkitty=0\n",
            "remplacée, en fin de liste"
        );
        for style in [Delivery::Banner, Delivery::Alert, Delivery::Silent] {
            let une = Authorizations::default().set(
                "a",
                Authorization {
                    granted: true,
                    delivery: style,
                },
            );
            assert_eq!(Authorizations::read(&une.render()), une, "{style:?}");
        }
    }

    /// HIG SYS-17 : une action est destructrice par sa clé, préfixée
    /// `destructive:` ; la clé est gardée telle quelle pour l'application.
    #[test]
    fn une_action_destructive_est_marquee_par_sa_cle() {
        let actions = [
            "default",
            "Ouvrir",
            "destructive:erase",
            "Tout effacer",
            "later",
            "Plus tard",
        ]
        .map(String::from);
        let n = build(1, "a", "", "s", "b", &actions, &HashMap::new(), -1);
        // Liste plate [clé, libellé] : paires (défaut, destructive, autre).
        assert_eq!(
            n.actions[1],
            ("destructive:erase".into(), "Tout effacer".into())
        );
        assert!(n.is_destructive(1));
        assert!(!n.is_destructive(0), "`default` n'est pas destructive");
        assert!(!n.is_destructive(2));
        assert!(!n.is_destructive(4));
        assert!(!n.is_destructive(9));
        assert!(is_destructive("destructive:default"), "le préfixe suffit");
        assert!(!is_destructive("default"));
        assert!(
            !is_destructive("Destructive:erase"),
            "la convention est exacte"
        );
    }
}
