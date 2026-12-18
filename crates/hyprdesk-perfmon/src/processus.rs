//! Gestionnaire de tâches : les programmes en cours, triés sur une mesure
//! (CPU, mémoire, GPU, VRAM, disque), et les gestes sur eux (signaux,
//! priorité). CPU et disque se calculent entre deux relevés de `/proc` ; GPU
//! et VRAM viennent de `nvidia-smi pmon` (carte NVIDIA).
//!
//! Repris du gestionnaire des tâches du Panorama de hyprdesk (MLG-172,
//! `src/panorama/tasks.rs`), qui le lit désormais ici.

use std::collections::HashMap;
use std::time::Instant;

/// Un programme en cours.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Proc {
    pub pid: i32,
    /// Parent.
    pub ppid: i32,
    pub name: String,
    /// % d'un cœur (comme `top`).
    pub cpu: f32,
    /// Mémoire résidente (octets).
    pub mem: u64,
    /// Mémoire partie dans l'échange (octets, `VmSwap`).
    pub swap: u64,
    /// % du GPU (NVIDIA), s'il est connu.
    pub gpu: Option<f32>,
    /// Mémoire vidéo (Mio), si elle est connue.
    pub vram: Option<u64>,
    /// Lectures et écritures disque (octets/s).
    pub io: f64,
    /// Programme de la personne (peut être terminé).
    pub own: bool,
    /// Propriétaire (uid) et son nom.
    pub uid: u32,
    pub user: String,
    /// État du noyau : R (en cours), S (en attente), D (disque), T (arrêté), Z (zombie)…
    pub state: char,
    /// Priorité (`nice`, −20 … 19).
    pub nice: i32,
    pub threads: u32,
    /// Chemin du cgroup (v2), relatif à `/sys/fs/cgroup`.
    pub cgroup: String,
}

impl Proc {
    /// Unité systemd du cgroup (dernier élément du chemin) : `app-firefox-1234.scope`.
    /// Vide tant que les groupes ne sont pas activés sans systemd : un chemin
    /// d'elogind (`2`) ne nomme aucune unité.
    pub fn unit(&self) -> &str {
        if !self.cgroup.contains('.') {
            return "";
        }
        self.cgroup.rsplit('/').next().unwrap_or_default()
    }

    /// Suspendu (SIGSTOP) ou arrêté par un débogueur.
    pub fn stopped(&self) -> bool {
        matches!(self.state, 'T' | 't')
    }
}

/// Critère de tri d'une mesure de tuile du Panorama.
pub fn sort_key(metric: &str) -> &'static str {
    match metric {
        "ram" => "mem",
        "gpu" | "gpu_temp" => "gpu",
        "vram" => "vram",
        "disk" => "io",
        _ => "cpu",
    }
}

/// Relevés précédents (temps CPU et octets disque par programme), noms des
/// utilisateurs déjà résolus.
#[derive(Debug, Default)]
pub struct Sampler {
    prev: HashMap<i32, (u64, u64)>,
    at: Option<Instant>,
    users: HashMap<u32, String>,
}

/// Champs de `/proc/<pid>/stat` après le nom (le nom, champ 2, peut contenir
/// des espaces et des parenthèses : on coupe après la dernière « ) »).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stat {
    pub state: char,
    pub ppid: i32,
    /// utime + stime, en tops.
    pub ticks: u64,
    pub nice: i32,
    pub threads: u32,
}

pub fn parse_stat(stat: &str) -> Option<Stat> {
    let rest = stat.get(stat.rfind(')')? + 2..)?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<i64>().ok());
    Some(Stat {
        state: f.first()?.chars().next()?,
        ppid: n(1)? as i32,
        // Champs 14 et 15 du fichier : 12e et 13e après l'état.
        ticks: n(11)? as u64 + n(12)? as u64,
        nice: n(16).unwrap_or(0) as i32,
        threads: n(17).unwrap_or(1) as u32,
    })
}

/// Temps CPU (utime + stime, en tops) d'après `/proc/<pid>/stat`.
pub fn cpu_ticks(stat: &str) -> Option<u64> {
    parse_stat(stat).map(|s| s.ticks)
}

/// GPU et VRAM par programme (`nvidia-smi pmon`), s'il y a une carte NVIDIA.
fn nvidia() -> HashMap<i32, (Option<f32>, Option<u64>)> {
    let Ok(out) = std::process::Command::new("nvidia-smi")
        .args(["pmon", "-c", "1", "-s", "um"])
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return HashMap::new();
    };
    parse_pmon(&String::from_utf8_lossy(&out.stdout))
}

/// Lignes de `nvidia-smi pmon -s um` : gpu, pid, type, sm, mem, enc, dec,
/// jpg, ofa, fb (Mio)… ; « - » : inconnu.
pub fn parse_pmon(s: &str) -> HashMap<i32, (Option<f32>, Option<u64>)> {
    let mut out = HashMap::new();
    for l in s.lines().filter(|l| !l.trim_start().starts_with('#')) {
        let f: Vec<&str> = l.split_whitespace().collect();
        let Some(pid) = f.get(1).and_then(|p| p.parse::<i32>().ok()) else {
            continue;
        };
        let sm = f.get(3).and_then(|v| v.parse::<f32>().ok());
        let fb = f.get(9).and_then(|v| v.parse::<u64>().ok());
        out.insert(pid, (sm, fb));
    }
    out
}

/// Nom d'un utilisateur (`getpwuid_r`), sinon son numéro.
fn user_name(uid: u32) -> String {
    let mut buf = vec![0 as libc::c_char; 1024];
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out = std::ptr::null_mut();
    // SAFETY : tampons à nous, taille passée ; le résultat pointe dans `buf`.
    let r = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if r == 0 && !out.is_null() {
        // SAFETY : pw_name est une chaîne terminée par NUL dans `buf`.
        let name = unsafe { std::ffi::CStr::from_ptr(pw.pw_name) };
        return name.to_string_lossy().into_owned();
    }
    uid.to_string()
}

/// Chemin du cgroup v2 d'après `/proc/<pid>/cgroup` (ligne `0::/…`).
pub fn parse_cgroup(s: &str) -> String {
    s.lines()
        .find_map(|l| l.strip_prefix("0::"))
        .map(|p| p.trim_start_matches('/').to_string())
        .unwrap_or_default()
}

/// Programmes en cours ; `gpu` : interroge aussi la carte NVIDIA (lent :
/// environ une seconde). Bloquant.
pub fn sample(s: &mut Sampler, gpu: bool) -> Vec<Proc> {
    let now = Instant::now();
    let dt =
        s.at.map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
    let (tck, page) = (crate::clk_tck(), crate::page_size());
    // SAFETY : getuid ne peut pas échouer.
    let me = unsafe { libc::getuid() };
    let gpus = if gpu { nvidia() } else { HashMap::new() };
    let mut next = HashMap::new();
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return out;
    };
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else {
            continue;
        };
        let p = e.path();
        let Some(st) = std::fs::read_to_string(p.join("stat"))
            .ok()
            .and_then(|s| parse_stat(&s))
        else {
            continue;
        };
        let name = std::fs::read_to_string(p.join("comm"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let mem = std::fs::read_to_string(p.join("statm"))
            .ok()
            .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
            .unwrap_or(0)
            * page;
        let swap = std::fs::read_to_string(p.join("status"))
            .ok()
            .and_then(|s| vm_swap(&s))
            .unwrap_or(0);
        let io = std::fs::read_to_string(p.join("io"))
            .ok()
            .map(|s| {
                s.lines()
                    .filter(|l| l.starts_with("read_bytes") || l.starts_with("write_bytes"))
                    .filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
                    .sum::<u64>()
            })
            .unwrap_or(0);
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata(&p).map(|m| m.uid()).unwrap_or(u32::MAX);
        let user = s.users.entry(uid).or_insert_with(|| user_name(uid)).clone();
        let cgroup = std::fs::read_to_string(p.join("cgroup"))
            .map(|s| parse_cgroup(&s))
            .unwrap_or_default();
        let (cpu, io_rate) = match s.prev.get(&pid) {
            Some((t0, i0)) if dt > 0.05 => (
                (st.ticks.saturating_sub(*t0) as f64 / tck / dt * 100.0) as f32,
                io.saturating_sub(*i0) as f64 / dt,
            ),
            _ => (0.0, 0.0),
        };
        next.insert(pid, (st.ticks, io));
        let (g, v) = gpus.get(&pid).copied().unwrap_or((None, None));
        out.push(Proc {
            pid,
            ppid: st.ppid,
            name,
            cpu,
            mem,
            swap,
            gpu: g,
            vram: v,
            io: io_rate,
            own: uid == me,
            uid,
            user,
            state: st.state,
            nice: st.nice,
            threads: st.threads,
            cgroup,
        });
    }
    s.prev = next;
    s.at = Some(now);
    out
}

/// `VmSwap` de `/proc/<pid>/status`, en octets.
pub fn vm_swap(status: &str) -> Option<u64> {
    let v = status.lines().find_map(|l| l.strip_prefix("VmSwap:"))?;
    let kio: u64 = v.split_whitespace().next()?.parse().ok()?;
    Some(kio * 1024)
}

/// Trie sur le critère (`sort_key`), le plus gourmand d'abord.
pub fn sort(list: &mut [Proc], key: &str) {
    let v = |p: &Proc| -> f64 {
        match key {
            "mem" => p.mem as f64,
            "gpu" => p.gpu.unwrap_or(-1.0) as f64,
            "vram" => p.vram.map_or(-1.0, |v| v as f64),
            "io" => p.io,
            _ => p.cpu as f64,
        }
    };
    list.sort_by(|a, b| v(b).total_cmp(&v(a)).then(b.mem.cmp(&a.mem)));
}

/// Signal envoyé à un programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Demande d'arrêt (SIGTERM) : le programme peut enregistrer.
    Terminate,
    /// Arrêt immédiat (SIGKILL).
    Kill,
    /// Suspension (SIGSTOP).
    Stop,
    /// Reprise (SIGCONT).
    Continue,
}

impl Signal {
    fn raw(self) -> libc::c_int {
        match self {
            Signal::Terminate => libc::SIGTERM,
            Signal::Kill => libc::SIGKILL,
            Signal::Stop => libc::SIGSTOP,
            Signal::Continue => libc::SIGCONT,
        }
    }
}

/// Envoie `sig` au programme `pid`. Le noyau refuse ce qui n'est pas à nous.
pub fn signal(pid: i32, sig: Signal) -> Result<(), String> {
    if pid <= 1 {
        return Err("pid invalide".into());
    }
    // SAFETY : simple envoi de signal.
    let r = unsafe { libc::kill(pid, sig.raw()) };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

/// Demande l'arrêt d'un programme de la personne (SIGTERM).
pub fn terminate(pid: i32) -> Result<(), String> {
    signal(pid, Signal::Terminate)
}

/// Pose la priorité (`nice`) d'un programme. Sans droits, on ne peut que la
/// baisser (augmenter `nice`).
pub fn renice(pid: i32, nice: i32) -> Result<(), String> {
    if pid <= 0 {
        return Err("pid invalide".into());
    }
    // SAFETY : appel système sans pointeur.
    let r =
        unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, nice.clamp(-20, 19)) };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

/// Ligne de commande d'un programme (arguments séparés par des espaces).
pub fn cmdline(pid: i32) -> Option<String> {
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let s: Vec<String> = raw
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    (!s.is_empty()).then(|| s.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echange_lu() {
        assert_eq!(
            vm_swap("Name:\tchromium\nVmRSS:\t  1000 kB\nVmSwap:\t  2048 kB\n"),
            Some(2 << 20)
        );
        assert_eq!(vm_swap("Name:\tkthreadd\n"), None);
    }

    #[test]
    fn releves_lus() {
        let stat = "1234 (Web (Content)) S 1 2 3 4 5 6 7 8 9 10 150 50 0 0 20 5 12 0 99";
        assert_eq!(cpu_ticks(stat), Some(200));
        let st = parse_stat(stat).unwrap();
        assert_eq!((st.state, st.ppid, st.nice, st.threads), ('S', 1, 5, 12));
        let m = parse_pmon(
            "# gpu pid type sm mem enc dec jpg ofa fb ccpm command\n\
             # Idx # C/G % % % % % % MB MB name\n\
             0 904541 G 32 6 - - - - 289 0 Hyprland\n\
             0 909427 G - - - - - - 123 0 kitty\n",
        );
        assert_eq!(m[&904541], (Some(32.0), Some(289)));
        assert_eq!(m[&909427], (None, Some(123)));
        let mut l = vec![
            Proc {
                pid: 1,
                cpu: 5.0,
                mem: 10,
                ..Default::default()
            },
            Proc {
                pid: 2,
                cpu: 50.0,
                mem: 1,
                ..Default::default()
            },
        ];
        sort(&mut l, "cpu");
        assert_eq!(l[0].pid, 2);
        sort(&mut l, "mem");
        assert_eq!(l[0].pid, 1);
        assert_eq!(sort_key("gpu_temp"), "gpu");
        assert!(terminate(1).is_err());
        assert!(renice(0, 5).is_err());
    }

    #[test]
    fn cgroup_lu() {
        let p = Proc {
            cgroup: parse_cgroup(
                "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-kitty-12.scope\n",
            ),
            ..Default::default()
        };
        assert_eq!(p.unit(), "app-kitty-12.scope");
        assert_eq!(parse_cgroup("1:name=systemd:/x\n"), "");
    }

    #[test]
    fn soi_meme_dans_la_liste() {
        let mut s = Sampler::default();
        let l = sample(&mut s, false);
        let me = std::process::id() as i32;
        let p = l.iter().find(|p| p.pid == me).expect("ce processus");
        assert!(p.own);
        assert!(!p.user.is_empty());
        assert!(cmdline(me).is_some());
    }
}
