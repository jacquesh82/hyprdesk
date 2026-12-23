//! Journal de HyprTerm : ce qui précède un gel ou un arrêt brutal.
//!
//! Lancé du lanceur, HyprTerm n'a pas de sortie d'erreur lisible, et une
//! panique finit le processus sans vidage mémoire : rien ne restait d'un
//! plantage au réveil d'une veille. Ce journal garde, dans
//! `$XDG_STATE_HOME/hyprterm/hyprterm.log` :
//!
//! - les avertissements et erreurs d'iced et de wgpu (surface perdue,
//!   présentation en attente, périphérique graphique perdu) ;
//! - toute panique, avec son lieu et sa pile ;
//! - les réveils de veille (saut de l'horloge), pour dater le reste ;
//! - un traitement de message qui bloque le serveur plus de deux secondes ;
//! - une étape de dessin qui dure autant (MLG-739) : laquelle, pour quelle
//!   fenêtre, même si l'appel au pilote graphique ne revient jamais ;
//! - la carte, le pilote et le mode de présentation retenus.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use iced::advanced::graphics::gpu;

/// Taille à laquelle le journal est mis de côté au démarrage (`.1`).
const ROTATE: u64 = 1024 * 1024;
/// Plafond d'écriture d'une session : un défaut qui se répète à chaque
/// image ne remplit pas le disque.
const CAP: u64 = 4 * 1024 * 1024;
/// Durée d'un traitement de message à partir de laquelle il est signalé.
const STUCK: Duration = Duration::from_secs(2);
/// Écart d'horloge qui trahit une veille.
const SLEPT: Duration = Duration::from_secs(20);

struct Sink {
    file: File,
    written: u64,
    /// Dernière ligne écrite (sans sa date) et nombre de redites tues.
    last: String,
    repeats: u32,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);
/// Début du traitement de message en cours, en millisecondes depuis
/// [`origin`] plus un ; zéro : aucun traitement en cours.
static BUSY_SINCE: AtomicU64 = AtomicU64::new(0);

fn origin() -> Instant {
    static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *T.get_or_init(Instant::now)
}

/// Fichier du journal.
pub fn path() -> PathBuf {
    let abs = |v: &str| {
        std::env::var_os(v)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    abs("XDG_STATE_HOME")
        .or_else(|| abs("HOME").map(|h| h.join(".local/state")))
        .or_else(|| abs("LOCALAPPDATA"))
        .unwrap_or_else(std::env::temp_dir)
        .join("hyprterm")
        .join("hyprterm.log")
}

fn stamp() -> String {
    chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S%.3f")
        .to_string()
}

fn put(sink: &mut Sink, line: &str) {
    if sink.written > CAP {
        return;
    }
    let text = format!("{} {line}\n", stamp());
    if sink.file.write_all(text.as_bytes()).is_ok() {
        sink.written += text.len() as u64;
    }
}

/// Écrit une ligne ; une ligne identique à la précédente est comptée, pas
/// réécrite.
fn write(line: &str) {
    let mut guard = SINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sink) = guard.as_mut() else { return };
    if sink.last == line {
        sink.repeats += 1;
        return;
    }
    flush_repeats(sink);
    put(sink, line);
    sink.last = line.to_string();
}

fn flush_repeats(sink: &mut Sink) {
    if sink.repeats > 0 {
        let n = sink.repeats;
        sink.repeats = 0;
        put(sink, &format!("  (ligne précédente répétée {n} fois)"));
    }
}

/// Écrit sans attendre : la panique, la fin du processus.
fn write_now(line: &str) {
    let mut guard = SINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sink) = guard.as_mut() else { return };
    flush_repeats(sink);
    put(sink, line);
    sink.last.clear();
    let _ = sink.file.sync_data();
}

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::Level::Warn
    }

    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            write(&format!("[{}] {} : {}", r.level(), r.target(), r.args()));
        }
    }

    fn flush(&self) {}
}

/// Ouvre le journal, y branche les messages d'iced et de wgpu, les
/// paniques, et lance la veille du serveur. Sans effet si le fichier ne
/// peut pas être ouvert : HyprTerm démarre quand même.
pub fn init() {
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > ROTATE) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Sink {
        file,
        written: 0,
        last: String::new(),
        repeats: 0,
    });
    origin();
    write_now(&format!(
        "démarrage : hyprterm {}, processus {}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    ));
    if log::set_logger(&Logger).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        write_now(&format!(
            "PANIQUE (fil « {} ») : {info}\n{}",
            thread.name().unwrap_or("?"),
            std::backtrace::Backtrace::force_capture()
        ));
        previous(info);
    }));
    let _ = std::thread::Builder::new()
        .name("journal".into())
        .spawn(watch);
}

/// Fin ordinaire du serveur : sans cette ligne, le journal s'arrête sur un
/// arrêt brutal (signal, panique ailleurs que dans Rust).
pub fn stopped(how: &str) {
    write_now(&format!("arrêt : {how}"));
}

/// Consigne un événement daté.
pub fn note(line: &str) {
    write_now(line);
}

/// Encadre le traitement d'un message : le fil de veille signale celui qui
/// dure.
pub fn busy<T>(f: impl FnOnce() -> T) -> T {
    let start = origin().elapsed();
    BUSY_SINCE.store(start.as_millis() as u64 + 1, Ordering::Relaxed);
    let out = f();
    BUSY_SINCE.store(0, Ordering::Relaxed);
    let took = origin().elapsed().saturating_sub(start);
    if took >= STUCK {
        write_now(&format!(
            "[WARN] traitement d'un message : {:.1} s, serveur figé pendant ce temps",
            took.as_secs_f32()
        ));
    }
    out
}

/// Fil de veille : réveils de veille et traitement bloqué, y compris celui
/// qui ne finit jamais.
fn watch() {
    let step = Duration::from_secs(2);
    let (mut mono, mut wall) = (Instant::now(), SystemTime::now());
    let mut reported = 0u64;
    let mut drawing = Drawing::default();
    loop {
        std::thread::sleep(step);
        let (m, w) = (Instant::now(), SystemTime::now());
        // L'horloge monotone ne compte pas la veille ; celle du mur, si.
        let ran = m.duration_since(mono);
        let passed = w.duration_since(wall).unwrap_or(ran);
        if passed > ran + SLEPT {
            write_now(&format!(
                "réveil : horloge avancée de {} s (veille de la machine)",
                (passed - ran).as_secs()
            ));
        }
        (mono, wall) = (m, w);
        if let Some(info) = gpu::take_information() {
            write_now(&format!("moteur graphique : {info}"));
        }
        if let Some(line) = drawing.line(gpu::running()) {
            write_now(&line);
        }
        let since = BUSY_SINCE.load(Ordering::Relaxed);
        if since == 0 {
            reported = 0;
            continue;
        }
        let now = origin().elapsed().as_millis() as u64 + 1;
        let stuck = Duration::from_millis(now.saturating_sub(since));
        // Une ligne par traitement, puis une toutes les trente secondes.
        if stuck >= STUCK && (reported != since || stuck.as_secs() % 30 < 2) {
            reported = since;
            write_now(&format!(
                "[WARN] traitement d'un message en cours depuis {} s : serveur figé",
                stuck.as_secs()
            ));
        }
    }
}

/// Étape de dessin déjà signalée : une ligne par appel bloqué, puis une
/// toutes les trente secondes.
#[derive(Default)]
struct Drawing {
    call: u64,
    next: Duration,
}

impl Drawing {
    fn line(&mut self, running: Option<gpu::Running>) -> Option<String> {
        let r = running.filter(|r| r.elapsed >= STUCK)?;
        if r.call == self.call && r.elapsed < self.next {
            return None;
        }
        self.call = r.call;
        self.next = r.elapsed + Duration::from_secs(30);
        Some(format!(
            "[WARN] dessin bloqué depuis {} s : {}, fenêtre {}",
            r.elapsed.as_secs(),
            r.stage.name(),
            r.window
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(call: u64, secs: u64) -> Option<gpu::Running> {
        Some(gpu::Running {
            stage: gpu::Stage::Configure,
            window: 3,
            call,
            elapsed: Duration::from_secs(secs),
        })
    }

    #[test]
    fn une_etape_bloquee_est_signalee_sans_inonder() {
        let mut d = Drawing::default();
        assert_eq!(d.line(None), None);
        assert_eq!(d.line(running(1, 1)), None, "un dessin ordinaire");
        assert_eq!(
            d.line(running(1, 2)).as_deref(),
            Some("[WARN] dessin bloqué depuis 2 s : configuration de la surface, fenêtre 3")
        );
        assert!((3..32).all(|s| d.line(running(1, s)).is_none()));
        assert!(d.line(running(1, 32)).is_some(), "rappel");
        assert!(d.line(running(2, 2)).is_some(), "un autre appel");
    }
}
