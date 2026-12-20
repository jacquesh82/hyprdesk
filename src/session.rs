//! hyprdesk, racine de session : il lance et supervise des composants
//! (`hd.component`) — démarrage avec le démon, relance après un plantage
//! (délai croissant), arrêt avec le démon. Les composants sont ses enfants.
//!
//! [`supervise`] sert aussi à `hyprdesk start`, qui tient le démon lui-même
//! avec une autre [`Politique`] ([`crate::superviseur`]).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::config::ComponentDef;

/// État d'un composant, lu par l'écran Réglages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub pid: Option<u32>,
    pub restarts: u32,
    pub last_exit: Option<String>,
    /// Supervision abandonnée (trop de plantages rapprochés).
    pub given_up: bool,
}

struct Handle {
    task: tokio::task::JoinHandle<Fin>,
    def: ComponentDef,
    stop: watch::Sender<bool>,
    status: Arc<Mutex<Status>>,
}

static COMPONENTS: LazyLock<Mutex<HashMap<String, Handle>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static OPERATIONS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Comment un programme supervisé est relancé et arrêté.
#[derive(Clone, Copy)]
pub struct Politique {
    /// Plus de `essais` arrêts en moins de `fenêtre` : on abandonne.
    pub essais: usize,
    pub fenêtre: Duration,
    /// Attente avant la n-ième relance (à partir de 0).
    pub attente: fn(u32) -> Duration,
    /// Délai laissé après SIGTERM avant de tuer.
    pub arrêt: Duration,
    /// Que faire après la sortie du programme (son code, `None` : signal).
    pub suite: fn(Option<i32>) -> Suite,
    /// Fichier où noter ses pid, pour arrêter après un arrêt brutal de
    /// hyprdesk ceux qui lui ont survécu ([`arrêter_orphelins`]).
    pub registre: Option<&'static str>,
}

/// Ce qui suit la sortie d'un programme supervisé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suite {
    /// Arrêt inattendu : compté, relancé après une attente.
    Relancer,
    /// Relance demandée par le programme : tout de suite, sans la compter.
    Aussitôt,
    /// Arrêt voulu.
    Finir,
}

/// Comment une supervision s'est terminée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fin {
    /// hyprdesk a demandé l'arrêt.
    Demandée,
    /// Le programme s'est arrêté, et n'est pas à relancer.
    Voulue,
    /// Trop de plantages rapprochés, ou lancement impossible.
    Abandon,
}

/// Registre des composants du démon.
pub const COMPOSANTS: &str = "hyprdesk.composants";

fn composant(restart: bool) -> Politique {
    Politique {
        essais: 5,
        fenêtre: Duration::from_secs(60),
        attente: backoff,
        arrêt: Duration::from_secs(3),
        suite: if restart {
            |_| Suite::Relancer
        } else {
            |_| Suite::Finir
        },
        registre: Some(COMPOSANTS),
    }
}

fn backoff(n: u32) -> Duration {
    Duration::from_secs([1, 2, 5, 10, 30][(n as usize).min(4)])
}

fn signal_group(pid: u32, signal: &str) {
    let _ = std::process::Command::new("kill")
        .args([signal, "--", &format!("-{pid}")])
        .stderr(std::process::Stdio::null())
        .status();
}

fn terminate(pid: u32) {
    signal_group(pid, "-TERM");
}

/// Les programmes en vie, par registre et par nom.
static REGISTRES: Mutex<BTreeMap<(&'static str, String), u32>> = Mutex::new(BTreeMap::new());

/// Dossier des registres : celui du verrou, propre à la session.
fn dossier_des_registres() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("hyprdesk-registres-{}", std::process::id()));
    }
    crate::single::lock_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Démarrage du processus, en tics : avec le pid, il désigne un processus
/// et un seul.
fn tics(pid: u32) -> Option<u64> {
    crate::procfs::tics_de_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// Note (ou oublie, `None`) le pid d'un programme dans son registre.
fn noter(registre: Option<&'static str>, nom: &str, pid: Option<u32>) {
    let Some(registre) = registre else { return };
    let mut tous = REGISTRES.lock().unwrap_or_else(|e| e.into_inner());
    let clé = (registre, nom.to_string());
    match pid {
        Some(p) => tous.insert(clé, p),
        None => tous.remove(&clé),
    };
    let texte: String = tous
        .iter()
        .filter(|((r, _), _)| *r == registre)
        .filter_map(|((_, n), p)| Some(format!("{p} {} {n}\n", tics(*p)?)))
        .collect();
    let _ = std::fs::write(dossier_des_registres().join(registre), texte);
}

/// Arrête les programmes d'un registre qui ont survécu à un hyprdesk tué net
/// (hypridle, agent polkit…) : leurs remplaçants feraient double emploi. Un
/// pid repris depuis par un autre programme est laissé. Bloquant, court.
pub fn arrêter_orphelins(registre: &str) {
    let chemin = dossier_des_registres().join(registre);
    let Ok(texte) = std::fs::read_to_string(&chemin) else {
        return;
    };
    let _ = std::fs::remove_file(&chemin);
    let survivants: Vec<(u32, u64, &str)> = texte
        .lines()
        .filter_map(|l| {
            let mut mots = l.splitn(3, ' ');
            let (pid, début) = (mots.next()?.parse().ok()?, mots.next()?.parse().ok()?);
            (tics(pid) == Some(début)).then_some((pid, début, mots.next().unwrap_or_default()))
        })
        .collect();
    for (pid, _, nom) in &survivants {
        tracing::info!("{nom} (pid {pid}) : resté d'un arrêt brutal, arrêté");
        terminate(*pid);
    }
    let fin = Instant::now() + Duration::from_secs(2);
    while survivants.iter().any(|(p, d, _)| tics(*p) == Some(*d)) && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(50));
    }
    for (pid, début, _) in &survivants {
        if tics(*pid) == Some(*début) {
            signal_group(*pid, "-KILL");
        }
    }
}

/// Lance `def` et le garde en vie selon `politique`, jusqu'à `stop`.
pub async fn supervise(
    def: ComponentDef,
    politique: Politique,
    mut stop: watch::Receiver<bool>,
    status: Arc<Mutex<Status>>,
) -> Fin {
    let mut fails: Vec<Instant> = Vec::new();
    loop {
        if *stop.borrow() {
            return Fin::Demandée;
        }
        // `exec` : le shell laisse la place au programme, qu'on arrête directement.
        let child = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(format!("exec {p0}", p0 = def.exec))
            .kill_on_drop(true)
            .process_group(0)
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(
                    "{}",
                    crate::tr!("composant {p0} : {e}", p0 = def.name, e = e)
                );
                if let Ok(mut s) = status.lock() {
                    s.last_exit = Some(e.to_string());
                    s.given_up = true;
                }
                return Fin::Abandon;
            }
        };
        let pid = child.id();
        let mut code = None;
        noter(politique.registre, &def.name, pid);
        tracing::info!(
            "{}",
            crate::tr!(
                "composant {p0} lancé (pid {p1})",
                p0 = def.name,
                p1 = pid.unwrap_or(0)
            )
        );
        if let Ok(mut s) = status.lock() {
            s.pid = pid;
        }
        tokio::select! {
            r = child.wait() => {
                noter(politique.registre, &def.name, None);
                let why = match r {
                    Ok(st) => {
                        code = st.code();
                        st.to_string()
                    }
                    Err(e) => e.to_string(),
                };
                tracing::warn!("{}", crate::tr!("composant {p0} arrêté : {why}", p0 = def.name, why = why));
                if let Ok(mut s) = status.lock() {
                    s.pid = None;
                    s.last_exit = Some(why);
                }
            }
            _ = stop.changed() => {
                if let Some(p) = pid {
                    terminate(p);
                }
                let how = match tokio::time::timeout(politique.arrêt, child.wait()).await {
                    Ok(Ok(st)) => st.to_string(),
                    Ok(Err(e)) => e.to_string(),
                    Err(_) => {
                        let _ = child.kill().await;
                        crate::tr!("tué après {n} s", n = politique.arrêt.as_secs())
                    }
                };
                noter(politique.registre, &def.name, None);
                if let Ok(mut s) = status.lock() {
                    s.pid = None;
                    s.last_exit = Some(how.clone());
                }
                if let Some(p) = pid { signal_group(p,"-KILL"); }
                tracing::info!(
                    "{}",
                    crate::tr!("composant {p0} arrêté à la demande de hyprdesk : {how}", p0 = def.name, how = how)
                );
                return Fin::Demandée;
            }
        }
        if let Some(p) = pid {
            signal_group(p, "-KILL");
        }
        if *stop.borrow() {
            return Fin::Demandée;
        }
        match (politique.suite)(code) {
            Suite::Finir => return Fin::Voulue,
            Suite::Aussitôt => continue,
            Suite::Relancer => {}
        }
        let now = Instant::now();
        fails.retain(|t| now.duration_since(*t) < politique.fenêtre);
        fails.push(now);
        if fails.len() > politique.essais {
            tracing::error!(
                "{}",
                crate::tr!(
                    "composant {p0} : trop de plantages, supervision abandonnée",
                    p0 = def.name
                )
            );
            crate::hypr::notify(
                4,
                10000,
                &crate::tr!(
                    "hyprdesk : le composant « {p0} » plante en boucle, il n'est plus relancé",
                    p0 = def.name
                ),
            );
            if let Ok(mut s) = status.lock() {
                s.given_up = true;
            }
            return Fin::Abandon;
        }
        let n = status.lock().map(|mut s| {
            s.restarts += 1;
            s.restarts
        });
        tokio::select! {
            _ = tokio::time::sleep((politique.attente)(n.unwrap_or(1).saturating_sub(1))) => {}
            _ = stop.changed() => return Fin::Demandée,
        }
    }
}

/// Aligne les composants lancés sur la config : arrête les retirés ou
/// modifiés, lance les nouveaux. À appeler dans le runtime tokio.
pub async fn sync(defs: &[ComponentDef]) {
    let _operation = OPERATIONS.lock().await;
    let stale = {
        let mut map = COMPONENTS.lock().unwrap_or_else(|e| e.into_inner());
        let names: Vec<_> = map
            .iter()
            .filter(|(n, h)| !defs.iter().any(|d| &d.name == *n && *d == h.def))
            .map(|(n, _)| n.clone())
            .collect();
        names
            .into_iter()
            .filter_map(|n| map.remove(&n))
            .collect::<Vec<_>>()
    };
    for h in &stale {
        let _ = h.stop.send(true);
    }
    for h in stale {
        let _ = h.task.await;
    }
    for d in defs {
        sync_one(d.clone());
    }
}

/// Le remplaçant démarre seulement après l'arrêt confirmé de son prédécesseur.
pub async fn restart(name: &str) {
    let _operation = OPERATIONS.lock().await;
    let handle = COMPONENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(name);
    if let Some(h) = handle {
        let _ = h.stop.send(true);
        let _ = h.task.await;
        sync_one(h.def);
    }
}

fn sync_one(def: ComponentDef) {
    let mut map = COMPONENTS.lock().unwrap_or_else(|e| e.into_inner());
    if map.contains_key(&def.name) {
        return;
    }
    let (tx, rx) = watch::channel(false);
    let status = Arc::new(Mutex::new(Status::default()));
    let task = tokio::spawn(supervise(
        def.clone(),
        composant(def.restart),
        rx,
        status.clone(),
    ));
    map.insert(
        def.name.clone(),
        Handle {
            task,
            def,
            stop: tx,
            status,
        },
    );
}

pub async fn stop_all() {
    let _operation = OPERATIONS.lock().await;
    let handles: Vec<_> = COMPONENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain()
        .map(|(_, h)| h)
        .collect();
    for h in &handles {
        let _ = h.stop.send(true);
    }
    for h in handles {
        let _ = h.task.await;
    }
}

/// État de tous les composants, triés par nom.
pub fn snapshot() -> Vec<(ComponentDef, Status)> {
    let Ok(map) = COMPONENTS.lock() else {
        return Vec::new();
    };
    let mut v: Vec<_> = map
        .values()
        .map(|h| {
            (
                h.def.clone(),
                h.status.lock().map(|s| s.clone()).unwrap_or_default(),
            )
        })
        .collect();
    v.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un programme resté d'un arrêt brutal est arrêté ; un pid repris par un
    /// autre ne l'est pas.
    #[test]
    fn orphelins_arretes() {
        use std::os::unix::process::CommandExt;
        let dormir = || {
            std::process::Command::new("sleep")
                .arg("30")
                .process_group(0)
                .spawn()
                .unwrap()
        };
        let (mut resté, mut autre) = (dormir(), dormir());
        std::fs::create_dir_all(dossier_des_registres()).unwrap();
        let f = dossier_des_registres().join("essai.orphelins");
        std::fs::write(
            &f,
            format!(
                "{} {} hypridle\n{} 1 repris\nabîmé\n",
                resté.id(),
                tics(resté.id()).unwrap(),
                autre.id()
            ),
        )
        .unwrap();
        // Le parent est ici l'essai : il doit recueillir la sortie.
        let recueil = std::thread::spawn(move || resté.wait().unwrap());
        arrêter_orphelins("essai.orphelins");
        assert!(!recueil.join().unwrap().success());
        assert!(autre.try_wait().unwrap().is_none(), "autre programme tué");
        let _ = autre.kill();
        let _ = autre.wait();
        assert!(!f.exists());
    }

    /// Codes de sortie : relance demandée aussitôt, arrêt voulu sans relance.
    #[tokio::test]
    async fn suites_du_code_de_sortie() {
        let dossier = std::env::temp_dir().join(format!("hyprdesk-suites-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        let témoin = dossier.join("passages");
        // Premier passage : relance demandée (76) ; second : arrêt voulu (75).
        let def = ComponentDef {
            name: "codes".into(),
            exec: format!(
                "sh -c 'echo x >> {0}; [ $(wc -l < {0}) = 1 ] && exit 76; exit 75'",
                témoin.display()
            ),
            restart: true,
        };
        let politique = Politique {
            attente: |_| Duration::from_secs(60),
            suite: |c| match c {
                Some(75) => Suite::Finir,
                Some(76) => Suite::Aussitôt,
                _ => Suite::Relancer,
            },
            registre: None,
            ..composant(true)
        };
        let (_tx, rx) = watch::channel(false);
        let fin = tokio::time::timeout(
            Duration::from_secs(10),
            supervise(def, politique, rx, Arc::default()),
        )
        .await
        .expect("sans attente");
        assert_eq!(fin, Fin::Voulue);
        assert_eq!(std::fs::read_to_string(&témoin).unwrap(), "x\nx\n");
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[tokio::test]
    async fn supervision_relance_et_arret() {
        let defs = vec![ComponentDef {
            name: "test-sleep".into(),
            exec: "sleep 30".into(),
            restart: true,
        }];
        sync(&defs).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let snap = snapshot();
        let pid = snap
            .iter()
            .find(|(d, _)| d.name == "test-sleep")
            .and_then(|(_, s)| s.pid)
            .expect("lancé");
        // Tué de l'extérieur : relancé avec un autre PID.
        terminate(pid);
        tokio::time::sleep(Duration::from_millis(1600)).await;
        let snap = snapshot();
        let (_, st) = snap.iter().find(|(d, _)| d.name == "test-sleep").unwrap();
        assert_eq!(st.restarts, 1);
        assert!(st.pid.is_some_and(|p| p != pid));
        // Retiré de la config : arrêté.
        sync(&[]).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(snapshot().is_empty());
        // Un composant qui ignore TERM ne doit jamais chevaucher son remplaçant.
        let slow = ComponentDef {
            name: "slow-stop".into(),
            exec: r#"sh -c 'trap "" TERM; exec sleep 30'"#.into(),
            restart: false,
        };
        sync(&[slow]).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let old = snapshot()[0].1.pid.unwrap();
        restart("slow-stop").await;
        assert!(!std::path::Path::new(&format!("/proc/{old}")).exists());
        stop_all().await;
        assert!(snapshot().is_empty());
    }
}
