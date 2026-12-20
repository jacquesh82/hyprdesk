//! `hyprdesk start` : hyprdesk se supervise lui-même (MLG-626).
//!
//! Une seule ligne dans hyprland.lua démarre tout, avec systemd, OpenRC ou
//! autre chose. Ce processus transmet les variables de la session à D-Bus,
//! lance le démon, le relance après un plantage, et tient wayvnc quand la
//! prise en main par VNC est allumée : relancer le démon ne coupe pas une
//! connexion.
//!
//! Le démon dit la suite par son code de sortie : [`QUIT_EXIT`] (`hyprdesk
//! quit`), il n'est pas relancé ; [`RESTART_EXIT`] (`hyprdesk restart`), il
//! l'est aussitôt ; tout le reste est un plantage. Dans l'autre sens, deux
//! signaux au pid du verrou : SIGUSR1 relit les réglages de wayvnc, SIGUSR2
//! relance un démon arrêté. Le superviseur finit quand il ne tient plus rien
//! ou quand Hyprland est parti.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

use crate::config::ComponentDef;
use crate::control::{QUIT_EXIT, RESTART_EXIT};
use crate::session::{Fin, Politique, Suite, supervise};

/// Pid du superviseur, donné au démon.
const VARIABLE: &str = "HYPRDESK_SUPERVISEUR";

/// Programmes tenus par le superviseur, en plus du démon.
const REGISTRE: &str = "hyprdesk.superviseur";

/// Variables de la session données aux programmes que D-Bus démarre.
pub const SESSION: [&str; 4] = [
    "WAYLAND_DISPLAY",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
];

/// Le journal est coupé au-delà ; la partie d'avant est gardée à côté.
const TAILLE_MAX: u64 = 5 * 1024 * 1024;
const PASSAGE_JOURNAL: Duration = Duration::from_secs(600);

/// Hyprland a répondu au moins une fois.
static HYPRLAND_VU: AtomicBool = AtomicBool::new(false);

/// Hyprland a répondu puis ne répond plus : la session est finie. Au tout
/// début, il peut ne pas être encore là.
fn hyprland_parti() -> bool {
    if crate::hypr::running_version().is_some() {
        HYPRLAND_VU.store(true, Ordering::Relaxed);
        return false;
    }
    HYPRLAND_VU.load(Ordering::Relaxed)
}

fn suite_du_démon(code: Option<i32>) -> Suite {
    match code {
        Some(c) if c == i32::from(QUIT_EXIT) => Suite::Finir,
        Some(c) if c == i32::from(RESTART_EXIT) => Suite::Aussitôt,
        _ => suite_si_hyprland(),
    }
}

fn suite_si_hyprland() -> Suite {
    if hyprland_parti() {
        Suite::Finir
    } else {
        Suite::Relancer
    }
}

/// Environ une minute de tentatives avant d'abandonner.
const DÉMON: Politique = Politique {
    essais: 20,
    fenêtre: Duration::from_secs(120),
    attente: |_| Duration::from_secs(3),
    arrêt: Duration::from_secs(10),
    suite: suite_du_démon,
    registre: None,
};

const VNC: Politique = Politique {
    arrêt: Duration::from_secs(3),
    suite: |_| suite_si_hyprland(),
    registre: Some(REGISTRE),
    ..DÉMON
};

/// Verrou du superviseur, à côté de celui du démon.
fn verrou() -> PathBuf {
    crate::single::lock_path().with_file_name("hyprdesk-start.lock")
}

/// Pid du superviseur de cette session, s'il tourne : celui du verrou, si
/// c'est bien un `hyprdesk start`. Le verrou n'est pas essayé, un superviseur
/// qui démarre au même instant le croirait pris.
fn pid() -> Option<u32> {
    let pid = crate::single::holder_pid(&verrou())?;
    let ligne = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    ligne
        .split(|c| *c == 0)
        .any(|a| a == b"start")
        .then_some(pid)
}

fn prévenir(signal: libc::c_int) -> bool {
    // SAFETY : signal à un processus de l'utilisateur, celui qui tient le verrou.
    pid().is_some_and(|p| unsafe { libc::kill(p as libc::pid_t, signal) } == 0)
}

/// Dit au superviseur que les réglages de wayvnc ont changé. Faux si aucun
/// superviseur ne tourne dans cette session.
pub fn relire_vnc() -> bool {
    prévenir(libc::SIGUSR1)
}

/// Quelqu'un relancera-t-il le démon courant s'il s'arrête ? Le superviseur,
/// ou l'ancienne unité `hyprdesk.service` qui lançait le démon directement.
pub fn présent() -> bool {
    // SAFETY : getppid n'a pas de précondition.
    let parent = unsafe { libc::getppid() } as u32;
    std::env::var(VARIABLE).is_ok_and(|p| p.parse() == Ok(parent))
        || std::fs::read_to_string("/proc/self/cgroup")
            .is_ok_and(|c| c.trim_end().ends_with("/hyprdesk.service"))
}

/// Le journal de hyprdesk et de ce qu'il lance.
pub fn journal() -> PathBuf {
    crate::layout::state_dir().join("hyprdesk.log")
}

/// Vide le journal trop long, après en avoir gardé la copie en `.1`. Les
/// programmes y écrivent en ajout : ils continuent au début du fichier.
fn raccourcir(chemin: &Path, max: u64) -> std::io::Result<()> {
    if std::fs::metadata(chemin)?.len() <= max {
        return Ok(());
    }
    std::fs::copy(chemin, ancien(chemin))?;
    OpenOptions::new().write(true).open(chemin)?.set_len(0)
}

fn ancien(chemin: &Path) -> PathBuf {
    chemin.with_extension("log.1")
}

/// Envoie les sorties de ce processus, et de ceux qu'il lancera, au journal.
fn écrire_au_journal() -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let chemin = journal();
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d)?;
    }
    let _ = raccourcir(&chemin, TAILLE_MAX);
    let f: File = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&chemin)?;
    for sortie in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // SAFETY : deux descripteurs ouverts ; dup2 remplace la sortie.
        if unsafe { libc::dup2(f.as_raw_fd(), sortie) } == -1 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// `hyprdesk logs [-f] [-n <lignes>]`, par `tail`.
pub fn logs(args: &[String]) -> Result<std::convert::Infallible, String> {
    use std::os::unix::process::CommandExt;
    let usage = || "hyprdesk logs [-f] [-n <lignes>]".to_string();
    let (mut suivre, mut lignes) = (false, 200u32);
    let mut a = args.iter();
    while let Some(x) = a.next() {
        match x.as_str() {
            "-f" | "--follow" => suivre = true,
            "-n" => {
                lignes = a.next().and_then(|n| n.parse().ok()).ok_or_else(usage)?;
            }
            _ => return Err(usage()),
        }
    }
    let chemin = journal();
    if !chemin.is_file() {
        return Err(crate::tr!(
            "pas encore de journal ({p}) : hyprdesk start le crée",
            p = chemin.display()
        ));
    }
    let mut c = std::process::Command::new("tail");
    c.arg("-n").arg(lignes.to_string());
    if suivre {
        c.arg("-F");
    }
    Err(format!("tail : {}", c.arg(&chemin).exec()))
}

/// Le programme hyprdesk, même remplacé pendant qu'il tourne (le noyau
/// ajoute alors « (deleted) » à son chemin).
pub fn programme() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hyprdesk".into());
    exe.strip_suffix(" (deleted)").unwrap_or(&exe).to_string()
}

/// Un programme tenu : son arrêt, et la fin de sa supervision.
struct Enfant {
    stop: watch::Sender<bool>,
    tâche: tokio::task::JoinHandle<Fin>,
}

impl Enfant {
    fn lancer(nom: &str, exec: String, politique: Politique) -> Enfant {
        let def = ComponentDef {
            name: nom.into(),
            exec,
            restart: true,
        };
        let (stop, rx) = watch::channel(false);
        let tâche = tokio::spawn(supervise(def, politique, rx, Arc::<Mutex<_>>::default()));
        Enfant { stop, tâche }
    }

    async fn arrêter(self) {
        let _ = self.stop.send(true);
        let _ = self.tâche.await;
    }
}

/// La fin de cet enfant ; jamais s'il n'y en a pas.
async fn fin(e: &mut Option<Enfant>) -> Fin {
    match e {
        Some(e) => (&mut e.tâche).await.unwrap_or(Fin::Abandon),
        None => std::future::pending().await,
    }
}

/// `hyprdesk start`. `préparer` ouvre la journalisation, une fois les
/// sorties tournées vers le journal.
pub fn run(config: &Path, préparer: fn()) -> ExitCode {
    // L'arrêt d'un superviseur est toujours voulu : l'unité de transition ne
    // doit pas le relancer.
    let voulu = ExitCode::from(QUIT_EXIT);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("hyprdesk start : {e}");
            return ExitCode::FAILURE;
        }
    };
    // Les signaux d'abord : sans eux, un SIGUSR envoyé au pid du verrou tuerait.
    let signaux = rt.block_on(async {
        Ok::<_, std::io::Error>([
            signal(SignalKind::user_defined1())?,
            signal(SignalKind::user_defined2())?,
            signal(SignalKind::terminate())?,
            signal(SignalKind::interrupt())?,
            signal(SignalKind::hangup())?,
        ])
    });
    let signaux = match signaux {
        Ok(s) => s,
        Err(e) => {
            eprintln!("hyprdesk start : {e}");
            return ExitCode::FAILURE;
        }
    };
    let _garde = match crate::single::acquire(&verrou()) {
        Ok(g) => g,
        Err(Some(p)) => {
            // Déjà là : il relance le démon s'il est arrêté.
            prévenir(libc::SIGUSR2);
            println!("{}", crate::tr!("hyprdesk : déjà lancé (pid {p})", p = p));
            return voulu;
        }
        Err(None) => {
            eprintln!(
                "{}",
                crate::i18n::tr(
                    "hyprdesk : verrou indisponible — vérifier le dossier de session et ses permissions"
                )
            );
            return ExitCode::FAILURE;
        }
    };
    println!(
        "{}",
        crate::i18n::tr("hyprdesk lancé ; son journal : hyprdesk logs")
    );
    if let Err(e) = écrire_au_journal() {
        eprintln!("{} : {e}", journal().display());
    }
    préparer();
    transmettre();
    crate::session::arrêter_orphelins(REGISTRE);
    crate::wayvnc::migrer();
    rt.block_on(tenir(config, signaux));
    tracing::info!("superviseur : terminé");
    voulu
}

/// Donne les variables de la session à D-Bus (et à systemd s'il est là).
fn transmettre() {
    let posées: Vec<&str> = SESSION
        .into_iter()
        .filter(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()))
        .collect();
    let commande = hyprdesk_hote::hote().transmettre(&posées);
    match commande.préparer().status() {
        Ok(s) if s.success() => {}
        Ok(s) => tracing::warn!("{} : {s}", commande.programme),
        Err(e) => tracing::warn!("{} : {e}", commande.programme),
    }
}

async fn tenir(
    config: &Path,
    [mut usr1, mut usr2, mut term, mut int, mut hup]: [tokio::signal::unix::Signal; 5],
) {
    let exec_démon = format!(
        "env {VARIABLE}={} {} --config {} daemon --replace",
        std::process::id(),
        crate::launch::sh_quote(&programme()),
        crate::launch::sh_quote(&config.to_string_lossy()),
    );
    let lancer_démon = || Some(Enfant::lancer("hyprdesk", exec_démon.clone(), DÉMON));
    let lancer_vnc =
        || crate::wayvnc::commande().map(|c| Enfant::lancer(crate::wayvnc::PROGRAM, c, VNC));
    hyprland_parti();
    let mut démon = lancer_démon();
    let mut vnc = lancer_vnc();
    let mut passage = tokio::time::interval(PASSAGE_JOURNAL);
    while démon.is_some() || vnc.is_some() {
        tokio::select! {
            f = fin(&mut démon) => {
                démon = None;
                tracing::info!("superviseur : démon arrêté ({f:?})");
            }
            f = fin(&mut vnc) => {
                vnc = None;
                tracing::info!("superviseur : wayvnc arrêté ({f:?})");
            }
            _ = usr1.recv() => {
                if let Some(e) = vnc.take() {
                    e.arrêter().await;
                }
                vnc = lancer_vnc();
            }
            _ = usr2.recv() => {
                if démon.is_none() {
                    démon = lancer_démon();
                }
            }
            _ = passage.tick() => {
                let _ = raccourcir(&journal(), TAILLE_MAX);
            }
            _ = term.recv() => break,
            _ = int.recv() => break,
            _ = hup.recv() => break,
        }
    }
    for e in [démon, vnc].into_iter().flatten() {
        e.arrêter().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suites_du_démon() {
        assert_eq!(suite_du_démon(Some(75)), Suite::Finir);
        assert_eq!(suite_du_démon(Some(76)), Suite::Aussitôt);
    }

    #[test]
    fn journal_borné() {
        let d = std::env::temp_dir().join(format!("hyprdesk-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let j = d.join("hyprdesk.log");
        assert!(raccourcir(&j, 10).is_err(), "absent");
        let mut écrit = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&j)
            .unwrap();
        use std::io::Write;
        écrit.write_all(b"court\n").unwrap();
        raccourcir(&j, 10).unwrap();
        assert!(!ancien(&j).exists());
        écrit.write_all(b"une ligne bien plus longue\n").unwrap();
        raccourcir(&j, 10).unwrap();
        // Le fichier ouvert continue au début du journal vidé.
        écrit.write_all(b"suite\n").unwrap();
        assert_eq!(std::fs::read_to_string(&j).unwrap(), "suite\n");
        assert_eq!(
            std::fs::read_to_string(ancien(&j)).unwrap(),
            "court\nune ligne bien plus longue\n"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn usage_de_logs() {
        assert!(logs(&["-n".into()]).is_err());
        assert!(logs(&["-n".into(), "x".into()]).is_err());
        assert!(logs(&["--tout".into()]).is_err());
    }
}
