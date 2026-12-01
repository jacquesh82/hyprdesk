//! Temps d'écran (MLG-482) : le temps passé dans chaque application, des
//! rappels de pause et une limite du jour, comme le volet de macOS et celui
//! de GNOME 48.
//!
//! Aligné sur freedesktop :
//!
//! - **l'application** est celle de la fenêtre active, nommée par sa classe
//!   Hyprland, qui est son `app_id` Wayland, c'est-à-dire l'identifiant de
//!   son entrée de bureau (spec Desktop Entry) : les Réglages en tirent nom
//!   et icône ;
//! - **le temps actif** s'arrête quand la session est inactive, d'après le
//!   protocole Wayland `ext-idle-notify-v1` ([`idle_stream`]), qui respecte
//!   les inhibiteurs (une vidéo qui joue compte), et quand elle est
//!   verrouillée ;
//! - **l'enregistrement** suit `org.gnome.desktop.privacy remember-app-usage`,
//!   la clé qui dit au bureau de retenir l'usage des applications ;
//! - **les données** restent sur la machine, dans `$XDG_STATE_HOME`
//!   (`hyprdesk/temps-ecran/AAAA-MM-JJ`, une ligne `heure⇥application⇥
//!   secondes`), 30 jours ;
//! - **les rappels** passent par `org.freedesktop.Notifications`, quel que
//!   soit le démon qui le tient.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use chrono::{NaiveDate, NaiveDateTime, Timelike};

/// Délai d'inactivité demandé au compositeur (ms).
pub const IDLE_MS: u32 = 60_000;
/// Une absence de cette durée (s) compte comme une pause.
pub const BREAK_RESET: u64 = 300;
/// Au plus ce temps (s) entre deux relevés : un démon endormi (veille de la
/// machine) ne compte pas sa nuit.
const MAX_STEP: u64 = 120;
/// Jours gardés.
pub const KEEP_DAYS: i64 = 30;

/// Les secondes d'un jour, par heure et par application (`""` : le bureau,
/// aucune fenêtre active).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Day {
    pub entries: BTreeMap<(u8, String), u64>,
}

impl Day {
    pub fn parse(s: &str) -> Self {
        let mut d = Day::default();
        for l in s.lines() {
            let mut f = l.splitn(3, '\t');
            let (Some(h), Some(app), Some(secs)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            let (Ok(h), Ok(secs)) = (h.trim().parse::<u8>(), secs.trim().parse::<u64>()) else {
                continue;
            };
            if h < 24 {
                d.add(h, app, secs);
            }
        }
        d
    }

    pub fn render(&self) -> String {
        self.entries
            .iter()
            .filter(|(_, s)| **s > 0)
            .map(|((h, app), s)| format!("{h:02}\t{app}\t{s}\n"))
            .collect()
    }

    pub fn add(&mut self, hour: u8, app: &str, secs: u64) {
        let app = app.replace(['\t', '\n', '\r'], " ");
        *self.entries.entry((hour.min(23), app)).or_insert(0) += secs;
    }

    pub fn total(&self) -> u64 {
        self.entries.values().sum()
    }

    /// Par application, de la plus utilisée à la moins utilisée.
    pub fn by_app(&self) -> Vec<(String, u64)> {
        let mut m: BTreeMap<&str, u64> = BTreeMap::new();
        for ((_, app), s) in &self.entries {
            *m.entry(app.as_str()).or_insert(0) += s;
        }
        let mut v: Vec<(String, u64)> = m.into_iter().map(|(a, s)| (a.to_string(), s)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v
    }

    pub fn by_hour(&self) -> [u64; 24] {
        let mut h = [0u64; 24];
        for ((hour, _), s) in &self.entries {
            h[usize::from(*hour).min(23)] += s;
        }
        h
    }
}

pub fn dir() -> PathBuf {
    crate::layout::state_dir().join("temps-ecran")
}

fn day_name(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn load_day(d: NaiveDate) -> Day {
    std::fs::read_to_string(dir().join(day_name(d)))
        .map(|s| Day::parse(&s))
        .unwrap_or_default()
}

pub fn save_day(d: NaiveDate, day: &Day) -> std::io::Result<()> {
    let dir = dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(day_name(d));
    let tmp = dir.join(format!(".{}.tmp", day_name(d)));
    std::fs::write(&tmp, day.render())?;
    std::fs::rename(tmp, path)
}

/// Les totaux des 7 derniers jours, du plus ancien à `today`.
pub fn week(today: NaiveDate) -> Vec<(NaiveDate, u64)> {
    (0..7)
        .rev()
        .map(|i| {
            let d = today - chrono::Duration::days(i);
            (d, load_day(d).total())
        })
        .collect()
}

/// Les fichiers de jours du dossier, avec leur date.
fn day_files() -> Vec<(NaiveDate, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let d = NaiveDate::parse_from_str(&name, "%Y-%m-%d").ok()?;
            Some((d, e.path()))
        })
        .collect()
}

/// Retire les jours de plus de `KEEP_DAYS` jours.
pub fn purge(today: NaiveDate) -> usize {
    let limit = today - chrono::Duration::days(KEEP_DAYS);
    day_files()
        .into_iter()
        .filter(|(d, _)| *d < limit)
        .filter(|(_, p)| std::fs::remove_file(p).is_ok())
        .count()
}

/// Efface tout l'historique.
pub fn clear() -> usize {
    day_files()
        .into_iter()
        .filter(|(_, p)| std::fs::remove_file(p).is_ok())
        .count()
}

/// Rappels : pause toutes les `pause` minutes d'activité continue, limite du
/// jour en minutes (0 : coupé).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Prefs {
    pub pause: u32,
    pub limit: u32,
}

impl Prefs {
    pub fn path() -> PathBuf {
        dir().join("reglages")
    }

    pub fn parse(s: &str) -> Self {
        let mut p = Prefs::default();
        for l in s.lines() {
            match l.split_once('=') {
                Some(("pause", v)) => p.pause = v.trim().parse().unwrap_or(0),
                Some(("limite", v)) => p.limit = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        p
    }

    pub fn render(&self) -> String {
        format!("pause={}\nlimite={}\n", self.pause, self.limit)
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(dir())?;
        std::fs::write(Self::path(), self.render())
    }
}

pub const PRIVACY: &str = "org.gnome.desktop.privacy";
pub const RECORD_KEY: &str = "remember-app-usage";

/// L'usage des applications est enregistré (clé absente : oui).
pub fn recording() -> bool {
    crate::gsettings::get_bool(PRIVACY, RECORD_KEY) != Some(false)
}

/// Un rappel à montrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    /// Minutes d'activité sans pause.
    Break(u64),
    /// Secondes d'écran du jour, et la limite (minutes).
    Limit(u64, u32),
}

/// Le relevé du démon : fenêtre active, inactivité, verrouillage.
#[derive(Debug, Clone, Default)]
pub struct Tracker {
    /// L'application en cours (`""` : le bureau).
    pub app: String,
    idle: bool,
    /// Début de l'absence (inactivité ou verrouillage).
    away_since: Option<Instant>,
    last: Option<Instant>,
    pub date: Option<NaiveDate>,
    pub day: Day,
    dirty: bool,
    /// Le jour d'avant, à enregistrer (passage de minuit).
    finished: Option<(NaiveDate, Day)>,
    /// Secondes d'activité depuis la dernière pause.
    pub streak: u64,
    break_sent: bool,
    limit_sent: Option<NaiveDate>,
    pub prefs: Prefs,
    pub recording: bool,
}

impl Tracker {
    pub fn new(prefs: Prefs, recording: bool) -> Self {
        Self {
            prefs,
            recording,
            ..Self::default()
        }
    }

    /// Compte le temps depuis le dernier relevé, dans l'état d'avant.
    fn account(&mut self, now: Instant, local: NaiveDateTime, locked: bool) {
        let step = self
            .last
            .map(|l| now.saturating_duration_since(l).as_secs())
            .unwrap_or(0)
            .min(MAX_STEP);
        let date = local.date();
        match self.date {
            None => self.date = Some(date),
            Some(d) if d != date => {
                let old = std::mem::take(&mut self.day);
                if self.dirty {
                    self.finished = Some((d, old));
                }
                self.dirty = false;
                self.date = Some(date);
            }
            Some(_) => {}
        }
        let away = self.idle || locked;
        match (away, self.away_since) {
            (true, None) => self.away_since = Some(now),
            (false, Some(at)) => {
                // L'inactivité n'est signalée qu'après IDLE_MS.
                let gap = now.saturating_duration_since(at).as_secs() + u64::from(IDLE_MS / 1000);
                if gap >= BREAK_RESET {
                    self.streak = 0;
                    self.break_sent = false;
                }
                self.away_since = None;
            }
            _ => {}
        }
        // L'intervalle écoulé est compté si la session était active à son
        // début (`last` posé dans cet état).
        if step > 0 && !away && self.last.is_some() {
            if self.recording {
                self.day.add(local.hour() as u8, &self.app, step);
                self.dirty = true;
            }
            self.streak += step;
        }
        self.last = Some(now);
    }

    /// La fenêtre active a changé (`None` : aucune).
    pub fn focus(&mut self, app: Option<&str>, now: Instant, local: NaiveDateTime, locked: bool) {
        self.account(now, local, locked);
        self.app = app.unwrap_or("").to_string();
    }

    /// La session devient inactive ou reprend.
    pub fn set_idle(&mut self, idle: bool, now: Instant, local: NaiveDateTime, locked: bool) {
        self.account(now, local, locked);
        self.idle = idle;
        self.account(now, local, locked);
    }

    /// Relevé régulier : compte, et rend les rappels dus.
    pub fn tick(&mut self, now: Instant, local: NaiveDateTime, locked: bool) -> Vec<Alert> {
        self.account(now, local, locked);
        let mut out = Vec::new();
        if self.prefs.pause > 0
            && !self.break_sent
            && self.streak >= u64::from(self.prefs.pause) * 60
        {
            self.break_sent = true;
            out.push(Alert::Break(self.streak / 60));
        }
        let total = self.day.total();
        if self.prefs.limit > 0
            && self.recording
            && self.limit_sent != self.date
            && total >= u64::from(self.prefs.limit) * 60
        {
            self.limit_sent = self.date;
            out.push(Alert::Limit(total, self.prefs.limit));
        }
        out
    }

    /// Ce qui est à enregistrer depuis la dernière fois : le jour fini à
    /// minuit, puis le jour en cours s'il a changé.
    pub fn take_dirty(&mut self) -> Vec<(NaiveDate, Day)> {
        let mut out: Vec<(NaiveDate, Day)> = self.finished.take().into_iter().collect();
        if self.dirty
            && let Some(d) = self.date
        {
            out.push((d, self.day.clone()));
            self.dirty = false;
        }
        out
    }

    /// Repart d'un jour lu sur le disque (démarrage, ou historique effacé).
    pub fn resume(&mut self, date: NaiveDate, day: Day) {
        self.date = Some(date);
        self.day = day;
        self.dirty = false;
    }
}

/// « 2 h 05 », « 45 min », « moins d'une minute ».
pub fn duration(secs: u64) -> String {
    let m = secs / 60;
    match (m / 60, m % 60) {
        (0, 0) => crate::i18n::tr("moins d'une minute").to_string(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

/// Le titre et le texte d'un rappel.
pub fn alert_text(a: &Alert) -> (String, String) {
    match a {
        Alert::Break(m) => (
            crate::i18n::tr("Temps de faire une pause").to_string(),
            crate::tr!(
                "Vous êtes devant l'écran depuis {d}. Levez les yeux au loin, étirez-vous un moment.",
                d = duration(m * 60)
            ),
        ),
        Alert::Limit(total, limit) => (
            crate::i18n::tr("Limite du jour atteinte").to_string(),
            crate::tr!(
                "{t} d'écran aujourd'hui, pour une limite de {l}.",
                t = duration(*total),
                l = duration(u64::from(*limit) * 60)
            ),
        ),
    }
}

/// Montre un rappel par `org.freedesktop.Notifications`.
pub async fn notify(a: Alert) {
    let (summary, body) = alert_text(&a);
    let Ok(conn) = zbus::Connection::session().await else {
        return;
    };
    let mut hints: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> =
        std::collections::HashMap::new();
    hints.insert(
        "category",
        zbus::zvariant::Value::from("x-hyprdesk.screen-time"),
    );
    let app = crate::i18n::tr("Temps d'écran").to_string();
    let r = conn
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                app.as_str(),
                0u32,
                "hyprdesk-screen-time",
                summary.as_str(),
                body.as_str(),
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )
        .await;
    if let Err(e) = r {
        tracing::warn!("temps d'écran : notification : {e}");
    }
}

/// L'inactivité de la session (`true` : inactive), d'après le compositeur
/// (`ext-idle-notify-v1`). Sans le protocole : rien n'est émis, la session
/// passe pour active.
pub fn idle_stream() -> impl iced::futures::Stream<Item = bool> {
    use iced::futures::SinkExt;
    iced::stream::channel(
        4,
        async move |mut out: iced::futures::channel::mpsc::Sender<bool>| {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            std::thread::spawn(move || {
                if let Err(e) = idle::run(tx, IDLE_MS) {
                    tracing::info!("temps d'écran : inactivité non suivie : {e}");
                }
            });
            while let Some(v) = rx.recv().await {
                if out.send(v).await.is_err() {
                    break;
                }
            }
        },
    )
}

mod idle {
    use tokio::sync::mpsc::UnboundedSender;
    use wayland_client::protocol::{wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols::ext::idle_notify::v1::client::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::ExtIdleNotifierV1,
    };

    struct State {
        seat: Option<wl_seat::WlSeat>,
        notifier: Option<ExtIdleNotifierV1>,
        tx: UnboundedSender<bool>,
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for State {
        fn event(
            state: &mut Self,
            registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            qh: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name, interface, ..
            } = event
            {
                match interface.as_str() {
                    "wl_seat" if state.seat.is_none() => {
                        state.seat = Some(registry.bind(name, 1, qh, ()));
                    }
                    "ext_idle_notifier_v1" => {
                        state.notifier = Some(registry.bind(name, 1, qh, ()));
                    }
                    _ => {}
                }
            }
        }
    }

    impl Dispatch<wl_seat::WlSeat, ()> for State {
        fn event(
            _: &mut Self,
            _: &wl_seat::WlSeat,
            _: wl_seat::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ExtIdleNotifierV1, ()> for State {
        fn event(
            _: &mut Self,
            _: &ExtIdleNotifierV1,
            _: <ExtIdleNotifierV1 as wayland_client::Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ExtIdleNotificationV1, ()> for State {
        fn event(
            state: &mut Self,
            _: &ExtIdleNotificationV1,
            event: ext_idle_notification_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            let v = match event {
                ext_idle_notification_v1::Event::Idled => true,
                ext_idle_notification_v1::Event::Resumed => false,
                _ => return,
            };
            let _ = state.tx.send(v);
        }
    }

    pub fn run(tx: UnboundedSender<bool>, timeout_ms: u32) -> Result<(), String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let _registry = conn.display().get_registry(&qh, ());
        let mut st = State {
            seat: None,
            notifier: None,
            tx,
        };
        queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
        let (Some(seat), Some(notifier)) = (st.seat.clone(), st.notifier.clone()) else {
            return Err("ext-idle-notify-v1 absent".into());
        };
        let _notification = notifier.get_idle_notification(timeout_ms, &seat, &qh, ());
        loop {
            queue
                .blocking_dispatch(&mut st)
                .map_err(|e| e.to_string())?;
            if st.tx.is_closed() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(h: u32, m: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 1)
            .unwrap()
            .and_hms_opt(h, m, s)
            .unwrap()
    }

    #[test]
    fn jour_lu_et_ecrit() {
        let mut d = Day::default();
        d.add(9, "kitty", 120);
        d.add(9, "org.mozilla.firefox", 600);
        d.add(10, "kitty", 60);
        let s = d.render();
        assert_eq!(Day::parse(&s), d);
        assert_eq!(d.total(), 780);
        assert_eq!(d.by_app()[0], ("org.mozilla.firefox".to_string(), 600));
        assert_eq!(d.by_hour()[9], 720);
        assert_eq!(Day::parse("xx\nzz\tkitty\t1\n30\tk\t2\n"), Day::default());
    }

    #[test]
    fn reglages() {
        let p = Prefs {
            pause: 30,
            limit: 240,
        };
        assert_eq!(Prefs::parse(&p.render()), p);
        assert_eq!(Prefs::parse(""), Prefs::default());
    }

    #[test]
    fn temps_actif_par_application() {
        let t0 = Instant::now();
        let mut t = Tracker::new(Prefs::default(), true);
        t.focus(Some("kitty"), t0, at(9, 0, 0), false);
        t.focus(
            Some("firefox"),
            t0 + Duration::from_secs(60),
            at(9, 1, 0),
            false,
        );
        t.tick(t0 + Duration::from_secs(90), at(9, 1, 30), false);
        assert_eq!(
            t.day.by_app(),
            [("kitty".into(), 60), ("firefox".into(), 30)]
        );
        // Inactif : rien ne compte jusqu'à la reprise.
        t.set_idle(true, t0 + Duration::from_secs(100), at(9, 1, 40), false);
        t.tick(t0 + Duration::from_secs(200), at(9, 3, 20), false);
        t.set_idle(false, t0 + Duration::from_secs(220), at(9, 3, 40), false);
        t.tick(t0 + Duration::from_secs(250), at(9, 4, 10), false);
        assert_eq!(t.day.total(), 60 + 40 + 30);
        // Verrouillé : rien non plus.
        t.tick(t0 + Duration::from_secs(300), at(9, 5, 0), true);
        t.tick(t0 + Duration::from_secs(350), at(9, 5, 50), true);
        assert_eq!(t.day.total(), 130);
    }

    #[test]
    fn rien_sans_enregistrement() {
        let t0 = Instant::now();
        let mut t = Tracker::new(Prefs::default(), false);
        t.focus(Some("kitty"), t0, at(9, 0, 0), false);
        t.tick(t0 + Duration::from_secs(60), at(9, 1, 0), false);
        assert_eq!(t.day.total(), 0);
        assert!(t.take_dirty().is_empty());
        assert_eq!(t.streak, 60, "la pause est rappelée quand même");
    }

    #[test]
    fn pause_rappelee_une_fois_puis_remise_a_zero() {
        let t0 = Instant::now();
        let mut t = Tracker::new(Prefs { pause: 2, limit: 0 }, true);
        t.focus(Some("kitty"), t0, at(9, 0, 0), false);
        assert!(
            t.tick(t0 + Duration::from_secs(60), at(9, 1, 0), false)
                .is_empty()
        );
        assert_eq!(
            t.tick(t0 + Duration::from_secs(120), at(9, 2, 0), false),
            [Alert::Break(2)]
        );
        assert!(
            t.tick(t0 + Duration::from_secs(180), at(9, 3, 0), false)
                .is_empty()
        );
        // Une absence de 5 minutes est une pause.
        t.set_idle(true, t0 + Duration::from_secs(181), at(9, 3, 1), false);
        t.set_idle(
            false,
            t0 + Duration::from_secs(181 + 250),
            at(9, 7, 11),
            false,
        );
        assert_eq!(t.streak, 0);
        let a = t.tick(
            t0 + Duration::from_secs(181 + 250 + 120),
            at(9, 9, 11),
            false,
        );
        assert_eq!(a, [Alert::Break(2)]);
    }

    #[test]
    fn limite_une_fois_par_jour_et_minuit() {
        let t0 = Instant::now();
        let mut t = Tracker::new(Prefs { pause: 0, limit: 1 }, true);
        t.focus(Some("kitty"), t0, at(23, 58, 0), false);
        let a = t.tick(t0 + Duration::from_secs(60), at(23, 59, 0), false);
        assert_eq!(a, [Alert::Limit(60, 1)]);
        assert!(
            t.tick(t0 + Duration::from_secs(90), at(23, 59, 30), false)
                .is_empty()
        );
        // Minuit : le jour d'avant part à l'enregistrement, le nouveau repart.
        let next = NaiveDate::from_ymd_opt(2026, 12, 2)
            .unwrap()
            .and_hms_opt(0, 0, 30)
            .unwrap();
        t.tick(t0 + Duration::from_secs(150), next, false);
        let saved = t.take_dirty();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].0, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(saved[0].1.total(), 90);
        assert_eq!(saved[1].1.total(), 60);
    }

    #[test]
    fn durees() {
        assert_eq!(duration(45 * 60), "45 min");
        assert_eq!(duration(125 * 60), "2 h 05");
        assert_eq!(duration(120 * 60), "2 h");
    }
}
