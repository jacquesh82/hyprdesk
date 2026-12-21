//! hyprdesk (MLG-739) : une carte graphique qui ne répond plus ne fige pas
//! la boucle d'événements.
//!
//! Au réveil d'une veille, le pilote NVIDIA peut perdre un travail. wgpu
//! attend pourtant sans limite la fin de tous les travaux avant de configurer
//! ou de détruire une surface : le fil d'affichage ne revient jamais. Ce
//! module tient ce qu'il faut pour l'éviter et pour le raconter :
//!
//! - **la garde** ([`ready`], [`drawable`]) : le moteur de rendu fournit une
//!   sonde à durée bornée ([`Probe`]) ; la boucle ne fait un appel qui attend
//!   sans limite qu'après une réponse de la carte, et ne dessine plus tant
//!   qu'elle se tait ;
//! - **la pause** ([`hold`], [`drain`], [`release`]) : plus de dessin et file
//!   vidée avant une veille ;
//! - **les étapes** ([`stage`], [`running`]) : l'appel en cours, sa fenêtre et
//!   son début, lisibles d'un autre fil même si l'appel ne finit jamais.
//!
//! Sans sonde (rendu par le processeur), tout est toujours permis.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Attente accordée à une carte qui répondait jusque-là.
const PATIENCE: Duration = Duration::from_secs(1);
/// Premier et dernier écart entre deux essais sur une carte muette.
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(5);
/// Durée d'éveil au-delà de laquelle une pause est levée d'office : le signal
/// de réveil s'est perdu (l'horloge monotone ne compte pas la veille).
const HOLD_LIMIT: Duration = Duration::from_secs(10);

// --- Étapes ---------------------------------------------------------------

/// Étape d'un dessin, chacune un ou plusieurs appels au pilote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Attente bornée de la fin des travaux.
    Wait = 1,
    /// Surface configurée (chaîne d'échange refaite).
    Configure,
    /// Surface créée.
    Create,
    /// Surface détruite.
    Destroy,
    /// Image suivante demandée.
    Acquire,
    /// Commandes préparées et envoyées.
    Render,
    /// Image présentée.
    Present,
}

impl Stage {
    const ALL: [Stage; 7] = [
        Stage::Wait,
        Stage::Configure,
        Stage::Create,
        Stage::Destroy,
        Stage::Acquire,
        Stage::Render,
        Stage::Present,
    ];

    /// Nom pour un journal.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Wait => "attente de la carte",
            Stage::Configure => "configuration de la surface",
            Stage::Create => "création de la surface",
            Stage::Destroy => "destruction de la surface",
            Stage::Acquire => "acquisition d'une image",
            Stage::Render => "rendu et envoi",
            Stage::Present => "présentation",
        }
    }
}

/// Une étape en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Running {
    /// L'étape.
    pub stage: Stage,
    /// Numéro de la fenêtre dessinée (celui de `window::Id`) ; zéro : aucune.
    pub window: u64,
    /// Numéro de l'appel : le même, relu plus tard, est le même appel.
    pub call: u64,
    /// Temps passé dans l'étape.
    pub elapsed: Duration,
}

/// L'étape en cours, dans trois mots sans verrou : le fil qui dessine n'attend
/// ni n'alloue rien, celui qui lit ne dépend pas de lui.
struct Track {
    /// Numéro de l'appel × 8 + étape ; étape zéro : rien en cours.
    call: AtomicU64,
    /// Début, en millisecondes depuis [`origin`].
    since: AtomicU64,
    window: AtomicU64,
}

impl Track {
    const fn new() -> Self {
        Track {
            call: AtomicU64::new(0),
            since: AtomicU64::new(0),
            window: AtomicU64::new(0),
        }
    }

    fn run<R>(&self, stage: Stage, f: impl FnOnce() -> R) -> R {
        // Repos à la sortie, même par une panique.
        struct End<'a>(&'a AtomicU64);
        impl Drop for End<'_> {
            fn drop(&mut self) {
                let _ = self.0.fetch_and(!7, Ordering::Release);
            }
        }
        let number = (self.call.load(Ordering::Relaxed) >> 3) + 1;
        self.since.store(now_ms(), Ordering::Relaxed);
        self.call.store(number << 3 | stage as u64, Ordering::Release);
        let _end = End(&self.call);
        f()
    }

    fn running(&self) -> Option<Running> {
        let call = self.call.load(Ordering::Acquire);
        let stage = Stage::ALL
            .into_iter()
            .find(|s| *s as u64 == call & 7)?;
        let since = self.since.load(Ordering::Acquire);
        let window = self.window.load(Ordering::Relaxed);
        // L'étape a changé pendant la lecture : elle n'est pas bloquée.
        if self.call.load(Ordering::Relaxed) != call {
            return None;
        }
        Some(Running {
            stage,
            window,
            call: call >> 3,
            elapsed: Duration::from_millis(now_ms().saturating_sub(since)),
        })
    }
}

static TRACK: Track = Track::new();

fn now_ms() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Exécute une étape. Un seul fil dessine : pas d'étapes imbriquées.
pub fn stage<R>(stage: Stage, f: impl FnOnce() -> R) -> R {
    TRACK.run(stage, f)
}

/// Fenêtre dont les étapes suivantes s'occupent.
pub fn window(id: crate::core::window::Id) {
    // Le numéro n'est lisible que par `Display` : chiffres relus au passage,
    // sans chaîne intermédiaire.
    struct Digits(u64);
    impl std::fmt::Write for Digits {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            for b in s.bytes().filter(u8::is_ascii_digit) {
                self.0 =
                    self.0.wrapping_mul(10).wrapping_add(u64::from(b - b'0'));
            }
            Ok(())
        }
    }
    let mut digits = Digits(0);
    let _ = std::fmt::Write::write_fmt(&mut digits, format_args!("{id}"));
    TRACK.window.store(digits.0, Ordering::Relaxed);
}

/// L'étape en cours, s'il y en a une.
pub fn running() -> Option<Running> {
    TRACK.running()
}

// --- Garde et pause -------------------------------------------------------

/// Réponse de la carte à une sonde : tous ses travaux sont-ils finis, en
/// attendant au plus la durée donnée ?
type Ask = dyn Fn(Duration) -> bool + Send + Sync;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Silence {
    since: Instant,
    next: Instant,
    step: Duration,
}

/// Ce que la garde sait de la carte. L'heure et la sonde viennent de
/// l'appelant : les essais n'attendent pas.
#[derive(Debug, Default)]
struct Guard {
    silence: Option<Silence>,
    held: Option<Instant>,
}

/// Ce qu'un essai vient d'apprendre, à journaliser.
#[derive(Debug, PartialEq, Eq)]
enum News {
    Silent,
    Back(Duration),
}

impl Guard {
    /// Pause en cours ; levée d'office passé [`HOLD_LIMIT`].
    fn held(&mut self, now: Instant) -> bool {
        if self
            .held
            .is_some_and(|h| now.saturating_duration_since(h) >= HOLD_LIMIT)
        {
            self.held = None;
        }
        self.held.is_some()
    }

    /// Durée de la sonde à poser maintenant ; `None` : ne pas la poser. Une
    /// carte muette n'est plus attendue, seulement interrogée.
    fn ask(&mut self, now: Instant) -> Option<Duration> {
        if self.held(now) {
            return None;
        }
        match self.silence {
            Some(s) if now < s.next => None,
            _ => Some(self.patience()),
        }
    }

    fn patience(&self) -> Duration {
        if self.silence.is_some() {
            Duration::ZERO
        } else {
            PATIENCE
        }
    }

    fn answer(&mut self, now: Instant, idle: bool) -> Option<News> {
        match (idle, self.silence) {
            (true, None) => None,
            (true, Some(s)) => {
                self.silence = None;
                Some(News::Back(now.saturating_duration_since(s.since)))
            }
            (false, None) => {
                self.silence = Some(Silence {
                    since: now,
                    next: now + FIRST_RETRY,
                    step: FIRST_RETRY,
                });
                Some(News::Silent)
            }
            (false, Some(s)) => {
                let step = (s.step * 2).min(LAST_RETRY);
                self.silence = Some(Silence {
                    next: now + step,
                    step,
                    ..s
                });
                None
            }
        }
    }

    fn next_try(&self) -> Option<Instant> {
        let hold = self.held.map(|h| h + HOLD_LIMIT);
        hold.max(self.silence.map(|s| s.next))
    }
}

struct Shared {
    guard: Guard,
    ask: Option<(u64, Arc<Ask>)>,
    information: Option<String>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    guard: Guard {
        silence: None,
        held: None,
    },
    ask: None,
    information: None,
});
/// Vrai quand la carte est muette ou en pause : le cas ordinaire se lit sans
/// verrou.
static CLOSED: AtomicBool = AtomicBool::new(false);

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

fn refresh(guard: &Guard) {
    CLOSED.store(
        guard.silence.is_some() || guard.held.is_some(),
        Ordering::Release,
    );
}

/// Sonde posée par un moteur de rendu ; retirée avec lui.
#[derive(Debug)]
pub struct Probe(u64);

impl Probe {
    /// Pose la sonde d'un nouveau contexte graphique, à la place de celle du
    /// précédent. `information` décrit ce contexte, pour un journal.
    pub fn new(
        information: String,
        ask: impl Fn(Duration) -> bool + Send + Sync + 'static,
    ) -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let old = {
            let mut shared = shared();
            shared.guard.silence = None;
            shared.information = Some(information);
            refresh(&shared.guard);
            shared.ask.replace((number, Arc::new(ask)))
        };
        // Hors du verrou : la sonde peut tenir le dernier lien au contexte.
        drop(old);
        Probe(number)
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let old = {
            let mut shared = shared();
            if shared.ask.as_ref().is_some_and(|(n, _)| *n == self.0) {
                shared.guard.silence = None;
                refresh(&shared.guard);
                shared.ask.take()
            } else {
                None
            }
        };
        drop(old);
    }
}

/// Description d'un nouveau contexte graphique, une seule fois.
pub fn take_information() -> Option<String> {
    shared().information.take()
}

/// La carte a fini tous ses travaux : configurer ou détruire une surface
/// n'attendra pas. À demander juste avant. Attend une seconde au plus la
/// première fois, plus du tout tant que la carte reste muette.
pub fn ready() -> bool {
    let (wait, ask) = {
        let mut shared = shared();
        let Some(ask) = shared.ask.as_ref().map(|(_, a)| a.clone()) else {
            return !shared.guard.held(Instant::now());
        };
        let wait = shared.guard.ask(Instant::now());
        refresh(&shared.guard);
        let Some(wait) = wait else { return false };
        (wait, ask)
    };
    question(wait, &*ask)
}

/// Comme [`ready`], même pendant une pause : une fenêtre peut se fermer
/// pendant une veille annoncée. Faux : abandonner ce qui devait être
/// détruit, sa destruction attendrait la carte sans limite.
pub fn settled() -> bool {
    let (wait, ask) = {
        let shared = shared();
        let Some(ask) = shared.ask.as_ref().map(|(_, a)| a.clone()) else {
            return true;
        };
        (shared.guard.patience(), ask)
    };
    question(wait, &*ask)
}

fn question(wait: Duration, ask: &Ask) -> bool {
    // Hors du verrou : `hold` et `running` restent possibles pendant l'attente.
    let idle = stage(Stage::Wait, || ask(wait));
    let news = {
        let mut shared = shared();
        let news = shared.guard.answer(Instant::now(), idle);
        refresh(&shared.guard);
        news
    };
    match news {
        Some(News::Silent) => log::warn!(
            "la carte graphique ne répond plus : dessin suspendu, le reste \
             continue"
        ),
        Some(News::Back(after)) => log::warn!(
            "la carte graphique répond de nouveau après {} s : dessin repris",
            after.as_secs()
        ),
        None => {}
    }
    idle
}

/// Un dessin peut être tenté. N'interroge la carte que si elle est muette et
/// que l'heure d'un nouvel essai est venue.
pub fn drawable() -> bool {
    !CLOSED.load(Ordering::Acquire) || ready()
}

/// Le dessin est suspendu ; lecture seule, sans interroger la carte.
pub fn closed() -> bool {
    CLOSED.load(Ordering::Acquire)
}

/// La carte est muette : ne rien détruire qui l'attende.
pub fn silent() -> bool {
    CLOSED.load(Ordering::Acquire) && shared().guard.silence.is_some()
}

/// Quand retenter un dessin refusé.
pub fn next_try() -> Option<Instant> {
    shared().guard.next_try()
}

/// Suspend le dessin (veille annoncée), dix secondes d'éveil au plus.
pub fn hold() {
    let mut shared = shared();
    shared.guard.held = Some(Instant::now());
    refresh(&shared.guard);
}

/// Lève la pause.
pub fn release() {
    let mut shared = shared();
    shared.guard.held = None;
    refresh(&shared.guard);
}

/// Après [`hold`], d'un autre fil que celui qui dessine : attend la fin du
/// dessin en cours puis celle des travaux de la carte, au plus `limit` en
/// tout. Faux si le temps a manqué.
pub fn drain(limit: Duration) -> bool {
    let start = Instant::now();
    while running().is_some() {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let ask = shared().ask.as_ref().map(|(_, a)| a.clone());
    ask.is_none_or(|ask| ask(limit.saturating_sub(start.elapsed())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn une_carte_muette_n_est_plus_attendue() {
        let mut g = Guard::default();
        let t = Instant::now();
        assert_eq!(g.ask(t), Some(PATIENCE));
        assert_eq!(g.answer(t, false), Some(News::Silent));
        // Avant l'heure : pas de sonde. À l'heure : une sonde sans attente.
        assert_eq!(g.ask(t), None);
        assert_eq!(g.ask(t + S), Some(Duration::ZERO));
        // Essais espacés de 2, 4 puis 5 s, sans une ligne de plus.
        let mut at = t + S;
        for step in [2, 4, 5, 5] {
            assert_eq!(g.answer(at, false), None);
            assert_eq!(g.next_try(), Some(at + S * step));
            at += S * step;
        }
        assert_eq!(g.answer(at, true), Some(News::Back(at - t)));
        assert_eq!(g.ask(at), Some(PATIENCE));
        assert_eq!(g.next_try(), None);
    }

    #[test]
    fn la_pause_ferme_puis_se_leve_seule() {
        let mut g = Guard::default();
        let t = Instant::now();
        g.held = Some(t);
        assert_eq!(g.ask(t + S), None);
        assert_eq!(g.next_try(), Some(t + HOLD_LIMIT));
        assert_eq!(g.ask(t + HOLD_LIMIT), Some(PATIENCE));
    }

    #[test]
    fn une_etape_bloquee_se_voit_d_un_autre_fil() {
        static T: Track = Track::new();
        assert_eq!(T.running(), None);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (started, is_started) = std::sync::mpsc::channel();
        let blocked = std::thread::spawn(move || {
            T.window.store(7, Ordering::Relaxed);
            T.run(Stage::Configure, || {
                started.send(()).unwrap();
                let _ = wait.recv();
            });
        });
        is_started.recv().unwrap();
        let first = T.running().expect("étape en cours");
        assert_eq!((first.stage, first.window), (Stage::Configure, 7));
        std::thread::sleep(Duration::from_millis(20));
        let later = T.running().expect("toujours en cours");
        assert_eq!(later.call, first.call);
        assert!(later.elapsed >= Duration::from_millis(15));
        go.send(()).unwrap();
        blocked.join().unwrap();
        assert_eq!(T.running(), None);
        // Un autre appel porte un autre numéro ; une panique le termine.
        let next = T.run(Stage::Present, || T.running()).unwrap();
        assert_ne!(next.call, first.call);
        let panicked = std::panic::catch_unwind(|| {
            T.run(Stage::Acquire, || panic!("pilote"))
        });
        assert!(panicked.is_err());
        assert_eq!(T.running(), None);
    }

    /// Seul essai à toucher l'état commun du processus.
    #[test]
    fn la_garde_du_processus() {
        assert!(ready() && drawable(), "sans sonde, tout est permis");
        let answers = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let probe = Probe::new("essai".into(), {
            let (answers, asked) = (answers.clone(), asked.clone());
            move |wait| {
                assert_eq!(running().unwrap().stage, Stage::Wait);
                asked.lock().unwrap().push(wait);
                answers.load(Ordering::Relaxed)
            }
        });
        assert_eq!(take_information().as_deref(), Some("essai"));
        assert_eq!(take_information(), None);
        assert!(drawable(), "un dessin ordinaire n'interroge pas la carte");
        assert!(asked.lock().unwrap().is_empty());
        // Muette : une seule attente, puis des refus immédiats.
        assert!(!ready());
        assert!((0..1000).all(|_| !ready() && !drawable()));
        assert_eq!(*asked.lock().unwrap(), [PATIENCE]);
        assert!(silent() && next_try().is_some());
        // Un nouveau contexte repart de zéro ; l'ancien n'y touche plus.
        let other = Probe::new("autre".into(), |_| true);
        drop(probe);
        assert!(!closed() && ready());
        // Pause : ni dessin ni sonde, sauf pour vider la file.
        hold();
        assert!(!drawable() && !silent());
        assert!(settled(), "détruire reste permis si la carte a fini");
        assert!(drain(S));
        release();
        assert!(drawable());
        drop(other);
        assert!(ready() && settled());
        // Fenêtre fermée pendant une pause, carte jamais interrogée avant.
        let mute = Probe::new("muette".into(), |_| false);
        hold();
        assert!(!silent() && !settled() && silent());
        release();
        drop(mute);
    }
}
