//! Relevé du système entier : processeur (total et par cœur), mémoire,
//! disques, réseau, charge, pression. Les taux (CPU, octets/s) se calculent
//! entre deux relevés du même [`Echantillonneur`].

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use crate::capteurs::{self, Gpu};
use crate::psi::Pression;

/// Processeur.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cpu {
    /// Charge totale (%).
    pub total: f32,
    /// Charge de chaque cœur logique (%).
    pub coeurs: Vec<f32>,
    /// Fréquence moyenne (MHz), si le pilote la publie.
    pub frequence: Option<f32>,
    /// Modèle (`/proc/cpuinfo`).
    pub modele: String,
}

/// Mémoire (octets).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Memoire {
    pub totale: u64,
    pub disponible: u64,
    /// Cache de pages et tampons (récupérables).
    pub cache: u64,
    pub swap_total: u64,
    pub swap_libre: u64,
    /// Pages compressées en mémoire (zswap), si actif.
    pub zswap: u64,
}

impl Memoire {
    pub fn utilisee(&self) -> u64 {
        self.totale.saturating_sub(self.disponible)
    }

    pub fn swap_utilise(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_libre)
    }
}

/// Un disque (bloc entier) : débits de lecture et d'écriture (octets/s).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disque {
    pub nom: String,
    pub lecture: f64,
    pub ecriture: f64,
    /// Part du temps où le disque travaillait (%).
    pub occupation: f32,
}

/// Une interface réseau : débits reçus et envoyés (octets/s).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Interface {
    pub nom: String,
    pub recu: f64,
    pub envoye: f64,
}

/// Un système de fichiers monté.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Montage {
    pub point: String,
    pub source: String,
    pub total: u64,
    pub libre: u64,
}

/// Relevé complet.
#[derive(Debug, Clone, Default)]
pub struct Releve {
    pub cpu: Cpu,
    pub memoire: Memoire,
    /// Charge moyenne sur 1, 5, 15 minutes.
    pub charge: (f32, f32, f32),
    /// Secondes depuis l'allumage.
    pub allume: u64,
    pub disques: Vec<Disque>,
    pub interfaces: Vec<Interface>,
    pub montages: Vec<Montage>,
    pub pression: Pression,
    pub temperature_cpu: Option<f32>,
    pub gpu: Option<Gpu>,
    /// Processus et fils en cours (`/proc/loadavg`).
    pub processus: u32,
}

/// Compteurs précédents.
#[derive(Debug, Default)]
pub struct Echantillonneur {
    cpu: Vec<(u64, u64)>,
    disques: HashMap<String, (u64, u64, u64)>,
    reseau: HashMap<String, (u64, u64)>,
    quand: Option<Instant>,
    modele: Option<String>,
}

impl Echantillonneur {
    /// Relève le système ; `gpu` : interroge aussi la carte graphique.
    pub fn relever(&mut self, gpu: bool) -> Releve {
        let maintenant = Instant::now();
        let dt = self
            .quand
            .map(|t| maintenant.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
        let lire = |p: &str| std::fs::read_to_string(p).unwrap_or_default();

        let ticks = lire_stat(&lire("/proc/stat"));
        let charges: Vec<f32> = ticks
            .iter()
            .enumerate()
            .map(|(i, &(t, idle))| match self.cpu.get(i) {
                Some(&(t0, i0)) if t > t0 => {
                    let dt = (t - t0) as f32;
                    ((dt - idle.saturating_sub(i0) as f32) / dt * 100.0).clamp(0.0, 100.0)
                }
                _ => 0.0,
            })
            .collect();
        self.cpu = ticks;
        let modele = self
            .modele
            .get_or_insert_with(|| modele_cpu(&lire("/proc/cpuinfo")))
            .clone();
        let cpu = Cpu {
            total: charges.first().copied().unwrap_or(0.0),
            coeurs: charges.get(1..).map(<[f32]>::to_vec).unwrap_or_default(),
            frequence: frequence(),
            modele,
        };

        let (charge, processus) = lire_loadavg(&lire("/proc/loadavg"));
        let allume = lire("/proc/uptime")
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0) as u64;

        let mut disques = Vec::new();
        let mut suivants = HashMap::new();
        for (nom, (lu, ecrit, ms)) in lire_diskstats(&lire("/proc/diskstats")) {
            if let Some(&(l0, e0, m0)) = self.disques.get(&nom)
                && dt > 0.05
            {
                disques.push(Disque {
                    nom: nom.clone(),
                    lecture: lu.saturating_sub(l0) as f64 / dt,
                    ecriture: ecrit.saturating_sub(e0) as f64 / dt,
                    occupation: (ms.saturating_sub(m0) as f64 / (dt * 10.0)).min(100.0) as f32,
                });
            } else {
                disques.push(Disque {
                    nom: nom.clone(),
                    ..Default::default()
                });
            }
            suivants.insert(nom, (lu, ecrit, ms));
        }
        self.disques = suivants;

        let mut interfaces = Vec::new();
        let mut suivants = HashMap::new();
        for (nom, (rx, tx)) in lire_net_dev(&lire("/proc/net/dev")) {
            let (recu, envoye) = match self.reseau.get(&nom) {
                Some(&(r0, t0)) if dt > 0.05 => (
                    rx.saturating_sub(r0) as f64 / dt,
                    tx.saturating_sub(t0) as f64 / dt,
                ),
                _ => (0.0, 0.0),
            };
            interfaces.push(Interface {
                nom: nom.clone(),
                recu,
                envoye,
            });
            suivants.insert(nom, (rx, tx));
        }
        self.reseau = suivants;
        self.quand = Some(maintenant);

        Releve {
            cpu,
            memoire: lire_meminfo(&lire("/proc/meminfo")),
            charge,
            allume,
            disques,
            interfaces,
            montages: montages(&lire("/proc/mounts")),
            pression: Pression::systeme(),
            temperature_cpu: capteurs::temperature(false),
            gpu: gpu.then(capteurs::gpu).flatten(),
            processus,
        }
    }
}

/// `/proc/stat` : (total, inactif) en tops, l'ensemble d'abord puis chaque cœur.
pub fn lire_stat(s: &str) -> Vec<(u64, u64)> {
    s.lines()
        .take_while(|l| l.starts_with("cpu"))
        .filter_map(|l| {
            let v: Vec<u64> = l
                .split_whitespace()
                .skip(1)
                .filter_map(|x| x.parse().ok())
                .collect();
            // user nice system idle iowait irq softirq steal (guest inclus dans user).
            let total: u64 = v.iter().take(8).sum();
            let inactif = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
            (v.len() >= 4).then_some((total, inactif))
        })
        .collect()
}

/// `/proc/meminfo` (valeurs en kio).
pub fn lire_meminfo(s: &str) -> Memoire {
    let mut m: HashMap<&str, u64> = HashMap::new();
    for l in s.lines() {
        let mut it = l.split_whitespace();
        if let (Some(k), Some(v)) = (it.next(), it.next())
            && let Ok(v) = v.parse::<u64>()
        {
            m.insert(k.trim_end_matches(':'), v * 1024);
        }
    }
    let g = |k| m.get(k).copied().unwrap_or(0);
    Memoire {
        totale: g("MemTotal"),
        disponible: g("MemAvailable"),
        cache: g("Cached") + g("Buffers") + g("SReclaimable"),
        swap_total: g("SwapTotal"),
        swap_libre: g("SwapFree"),
        zswap: g("Zswap"),
    }
}

/// `/proc/loadavg` : charges 1/5/15 min et nombre de tâches.
pub fn lire_loadavg(s: &str) -> ((f32, f32, f32), u32) {
    let f: Vec<&str> = s.split_whitespace().collect();
    let p = |i: usize| f.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    let taches = f
        .get(3)
        .and_then(|v| v.split('/').nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    ((p(0), p(1), p(2)), taches)
}

/// Disques entiers de `/proc/diskstats` : (octets lus, octets écrits,
/// ms d'activité). Sans boucles, disques mémoire ni partitions.
pub fn lire_diskstats(s: &str) -> BTreeMap<String, (u64, u64, u64)> {
    let bloc_entier = |nom: &str| {
        let sys = std::path::Path::new("/sys/block").join(nom);
        // Hors du poste réel (tests), on garde les noms plausibles.
        !sys.parent().is_some_and(|p| p.exists()) || sys.exists()
    };
    s.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let nom = *f.get(2)?;
            if nom.starts_with("loop")
                || nom.starts_with("ram")
                || nom.starts_with("zram")
                || !bloc_entier(nom)
            {
                return None;
            }
            let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            Some((nom.to_string(), (n(5) * 512, n(9) * 512, n(12))))
        })
        .collect()
}

/// Interface montrée : une carte réelle (`/sys/class/net/<nom>/device`) ou
/// un tunnel (WireGuard, VPN) ; ni ponts Docker, ni veth, ni boucle.
pub fn interface_utile(nom: &str) -> bool {
    if nom == "lo" {
        return false;
    }
    if ["wg", "tun", "tap", "tailscale", "ppp", "wwan"]
        .iter()
        .any(|p| nom.starts_with(p))
    {
        return true;
    }
    let sys = std::path::Path::new("/sys/class/net");
    // Hors du poste réel (tests), tout nom sauf les virtuels connus.
    if !sys.exists() {
        return !["br-", "veth", "docker", "virbr"]
            .iter()
            .any(|p| nom.starts_with(p));
    }
    sys.join(nom).join("device").exists()
}

/// `/proc/net/dev` : (octets reçus, octets envoyés) par interface utile.
pub fn lire_net_dev(s: &str) -> BTreeMap<String, (u64, u64)> {
    s.lines()
        .skip(2)
        .filter_map(|l| {
            let (nom, reste) = l.split_once(':')?;
            let nom = nom.trim();
            if !interface_utile(nom) {
                return None;
            }
            let f: Vec<u64> = reste
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            Some((nom.to_string(), (*f.first()?, *f.get(8)?)))
        })
        .collect()
}

fn modele_cpu(s: &str) -> String {
    s.lines()
        .find_map(|l| l.strip_prefix("model name")?.split_once(':'))
        .map(|(_, m)| m.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

/// Fréquence moyenne des cœurs (MHz), d'après cpufreq.
fn frequence() -> Option<f32> {
    let mut somme = 0.0;
    let mut n = 0;
    for e in std::fs::read_dir("/sys/devices/system/cpu").ok()?.flatten() {
        let nom = e.file_name();
        let nom = nom.to_string_lossy();
        if !nom.starts_with("cpu") || !nom[3..].chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Some(khz) = std::fs::read_to_string(e.path().join("cpufreq/scaling_cur_freq"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
        {
            somme += khz / 1000.0;
            n += 1;
        }
    }
    (n > 0).then(|| somme / n as f32)
}

/// Systèmes de fichiers réels de `/proc/mounts` (un par source : les
/// sous-volumes btrfs ne comptent qu'une fois), occupation par statvfs.
pub fn montages(s: &str) -> Vec<Montage> {
    const TYPES: [&str; 11] = [
        "ext4", "ext3", "btrfs", "xfs", "f2fs", "vfat", "exfat", "ntfs3", "ntfs", "zfs", "bcachefs",
    ];
    let mut vus = std::collections::HashSet::new();
    let mut out = Vec::new();
    for l in s.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        let (Some(source), Some(point), Some(genre)) = (f.first(), f.get(1), f.get(2)) else {
            continue;
        };
        if !TYPES.contains(genre) || !vus.insert(source.to_string()) {
            continue;
        }
        // Les espaces des points de montage sont écrits « \040 ».
        let point = point.replace("\\040", " ");
        let Some((total, libre)) = statvfs(&point) else {
            continue;
        };
        out.push(Montage {
            point,
            source: source.to_string(),
            total,
            libre,
        });
    }
    out
}

fn statvfs(point: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(point).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY : chemin terminé par NUL, structure allouée par nous.
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let bloc = st.f_frsize as u64;
    Some((st.f_blocks as u64 * bloc, st.f_bavail as u64 * bloc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_lu() {
        let s = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\nintr 1 2\n";
        assert_eq!(lire_stat(s), vec![(1000, 850), (500, 425)]);
    }

    #[test]
    fn meminfo_lu() {
        let m = lire_meminfo(
            "MemTotal: 1000 kB\nMemAvailable: 400 kB\nCached: 100 kB\nBuffers: 10 kB\n\
             SReclaimable: 5 kB\nSwapTotal: 200 kB\nSwapFree: 150 kB\n",
        );
        assert_eq!(m.totale, 1000 * 1024);
        assert_eq!(m.utilisee(), 600 * 1024);
        assert_eq!(m.cache, 115 * 1024);
        assert_eq!(m.swap_utilise(), 50 * 1024);
    }

    #[test]
    fn loadavg_lu() {
        assert_eq!(
            lire_loadavg("0.52 0.61 0.70 3/1234 98765\n"),
            ((0.52, 0.61, 0.70), 1234)
        );
    }

    #[test]
    fn reseau_lu() {
        let s = "Inter-|   Receive |  Transmit\n face |bytes packets|bytes\n\
                 lo: 10 1 0 0 0 0 0 0 10 1 0 0 0 0 0 0\n\
                 wg0: 2000 5 0 0 0 0 0 0 700 3 0 0 0 0 0 0\n\
                 vethab12: 9 1 0 0 0 0 0 0 9 1 0 0 0 0 0 0\n";
        let n = lire_net_dev(s);
        assert_eq!(n.len(), 1);
        assert_eq!(n["wg0"], (2000, 700));
    }

    #[test]
    fn releve_reel_sans_planter() {
        let mut e = Echantillonneur::default();
        let a = e.relever(false);
        let b = e.relever(false);
        assert!(a.memoire.totale > 0);
        assert_eq!(a.cpu.coeurs.len(), b.cpu.coeurs.len());
        assert!(b.cpu.total <= 100.0);
    }
}
