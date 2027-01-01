//! Une question à LYRA (`hn.ai.ask`, MLG-715), hors du fil du plugin.
//!
//! Par `hyprdesk ai-ask note` quand hyprdesk est là : le fournisseur choisi
//! dans Réglages → IA → Autres services IA pour « HyprNote » (LYRA par
//! défaut). Sinon, ou devant un hyprdesk qui ne connaît pas encore cette
//! fonction, directement par LYRA (`hyprpanel-chat cli`, un seul tour, sans
//! accès aux fichiers). Même chemin que les groupes de HyprPerf.

use std::io::{Read, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Identifiant de la fonction dans les services IA de hyprdesk.
pub const CONSOMMATEUR: &str = "note";
/// Au-delà, la demande est abandonnée.
const DUREE_MAX: Duration = Duration::from_secs(300);
/// Réponse gardée au plus.
const SORTIE_MAX: u64 = 1 << 20;

/// Une demande en cours ; [`Demande::annuler`] arrête le programme.
#[derive(Clone, Default)]
pub struct Demande {
    enfant: Arc<Mutex<Option<Child>>>,
    annulee: Arc<AtomicBool>,
}

impl Demande {
    pub fn annuler(&self) {
        self.annulee.store(true, Ordering::SeqCst);
        if let Some(c) = self
            .enfant
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            tuer(c);
        }
    }
}

/// Pose la question dans un fil ; `fin` reçoit la réponse, ou l'erreur.
pub fn poser(
    systeme: String,
    message: String,
    fr: bool,
    fin: impl FnOnce(Result<String, String>) + Send + 'static,
) -> Demande {
    let d = Demande::default();
    let d2 = d.clone();
    let lance = std::thread::Builder::new()
        .name("hyprnote ia".into())
        .spawn(move || fin(demander(&d2, &systeme, &message, fr)));
    if let Err(e) = lance {
        log::warn!("hyprnote ia : {e}");
    }
    d
}

fn demander(d: &Demande, systeme: &str, message: &str, fr: bool) -> Result<String, String> {
    if let Some(hd) = executable("hyprdesk") {
        let entree = serde_json::json!({ "system": systeme, "prompt": message }).to_string();
        match lancer(
            d,
            Command::new(hd).args(["ai-ask", CONSOMMATEUR]),
            &entree,
            fr,
        )? {
            (true, out, _) => return Ok(out.trim().to_owned()),
            // Un hyprdesk plus ancien, qui ne connaît pas « note » : LYRA
            // directement. Toute autre erreur du fournisseur choisi (clé
            // absente, refus…) est dite telle quelle.
            (false, _, err) if err.contains("ai-ask <") => {}
            (false, _, err) if err.starts_with("hyprdesk ai-ask") => {
                return Err(err.trim().to_owned());
            }
            _ => {}
        }
    }
    let lyra = executable("hyprpanel-chat").ok_or_else(|| {
        if fr {
            "LYRA est absente (KChat, hyprpanel-chat introuvable)".to_owned()
        } else {
            "LYRA is missing (KChat, hyprpanel-chat not found)".to_owned()
        }
    })?;
    let mut cmd = Command::new(lyra);
    cmd.args(["cli", "--no-fs", "--no-color"]);
    match lancer(d, &mut cmd, &format!("{systeme}\n\n{message}"), fr)? {
        (true, out, _) => Ok(out.trim().to_owned()),
        (false, out, err) => Err(if err.trim().is_empty() { out } else { err }
            .trim()
            .chars()
            .take(400)
            .collect()),
    }
}

/// Programme de PATH, ou de `~/.local/bin`.
fn executable(nom: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .chain([home.join(".local/bin")])
        .map(|d| d.join(nom))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn tuer(c: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = rustix::process::Pid::from_raw(c.id() as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = c.kill();
}

/// Lance, écrit l'entrée, attend : (réussi, sortie, erreurs). Annulable,
/// borné dans le temps.
fn lancer(
    d: &Demande,
    cmd: &mut Command,
    entree: &str,
    fr: bool,
) -> Result<(bool, String, String), String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut enfant = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    fn vider(r: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
        let (tx, rx) = sync_channel(1);
        std::thread::spawn(move || {
            let mut r = r;
            let mut v = Vec::new();
            let _ = (&mut r).take(SORTIE_MAX).read_to_end(&mut v);
            let _ = tx.send(v);
            let _ = std::io::copy(&mut r, &mut std::io::sink());
        });
        rx
    }
    let sortie = enfant.stdout.take().map(vider);
    let erreurs = enfant.stderr.take().map(vider);
    if let Some(mut e) = enfant.stdin.take() {
        let texte = entree.to_owned();
        // Écrit à part : une entrée plus grosse que le tube ne bloque pas
        // l'attente (ni l'annulation).
        std::thread::spawn(move || {
            let _ = e.write_all(texte.as_bytes());
        });
    }
    *d.enfant.lock().unwrap_or_else(|e| e.into_inner()) = Some(enfant);
    let fin = Instant::now() + DUREE_MAX;
    let etat = loop {
        if d.annulee.load(Ordering::SeqCst) {
            break None;
        }
        let mut g = d.enfant.lock().unwrap_or_else(|e| e.into_inner());
        let Some(c) = g.as_mut() else { break None };
        match c.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < fin => {}
            _ => {
                tuer(c);
                let _ = c.wait();
                return Err(if fr {
                    "LYRA n'a pas répondu à temps".to_owned()
                } else {
                    "LYRA did not answer in time".to_owned()
                });
            }
        }
        drop(g);
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Some(mut c) = d.enfant.lock().unwrap_or_else(|e| e.into_inner()).take() {
        if etat.is_none() {
            tuer(&mut c);
        }
        let _ = c.wait();
    }
    let Some(etat) = etat else {
        return Err(if fr {
            "annulé".to_owned()
        } else {
            "cancelled".to_owned()
        });
    };
    let lire = |rx: Option<Receiver<Vec<u8>>>| {
        rx.and_then(|rx| rx.recv_timeout(Duration::from_secs(2)).ok())
            .map(|v| String::from_utf8_lossy(&v).into_owned())
            .unwrap_or_default()
    };
    Ok((etat.success(), lire(sortie), lire(erreurs)))
}
