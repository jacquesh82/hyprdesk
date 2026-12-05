//! Capteurs locaux : températures (hwmon) et carte graphique. Aucune valeur
//! simulée lorsqu'un capteur est absent.
//!
//! Repris des jauges du Panorama de hyprdesk (`src/panorama/telemetry.rs`),
//! qui les lit désormais ici.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Relevé d'une carte graphique.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Gpu {
    /// Température (°C).
    pub temperature: Option<f32>,
    /// Charge (%).
    pub charge: f32,
    /// Mémoire vidéo utilisée et totale (Mio).
    pub vram_utilisee: f32,
    pub vram_totale: f32,
}

/// Carte NVIDIA (pilote propriétaire, absent de hwmon), par `nvidia-smi`,
/// relue au plus toutes les 2 s (le programme coûte ~0,1 s de processeur).
pub fn nvidia() -> Option<Gpu> {
    type Releve = Option<Gpu>;
    static DERNIER: Mutex<Option<(Instant, Releve)>> = Mutex::new(None);
    let mut dernier = DERNIER.lock().ok()?;
    if let Some((quand, v)) = *dernier
        && quand.elapsed() < Duration::from_secs(2)
    {
        return v;
    }
    let v = (|| {
        let out = std::process::Command::new("nvidia-smi")
            .args([
                "--query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total",
                "--format=csv,noheader,nounits",
            ])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        lire_nvidia(&String::from_utf8_lossy(&out.stdout))
    })();
    *dernier = Some((Instant::now(), v));
    v
}

/// Première ligne de `nvidia-smi --format=csv,noheader,nounits`.
pub fn lire_nvidia(s: &str) -> Option<Gpu> {
    let f: Vec<f32> = s
        .lines()
        .next()?
        .split(',')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    (f.len() >= 4).then(|| Gpu {
        temperature: Some(f[0]),
        charge: f[1],
        vram_utilisee: f[2],
        vram_totale: f[3],
    })
}

/// Carte AMD (pilote `amdgpu`) : `gpu_busy_percent` et `mem_info_vram_*`
/// de la première carte qui les publie.
pub fn amdgpu() -> Option<Gpu> {
    for e in std::fs::read_dir("/sys/class/drm").ok()?.flatten() {
        let nom = e.file_name();
        let nom = nom.to_string_lossy();
        if !nom.starts_with("card") || nom.contains('-') {
            continue;
        }
        let dev = e.path().join("device");
        let lire = |f: &str| -> Option<f64> {
            std::fs::read_to_string(dev.join(f))
                .ok()?
                .trim()
                .parse()
                .ok()
        };
        let Some(charge) = lire("gpu_busy_percent") else {
            continue;
        };
        let mio = 1024.0 * 1024.0;
        return Some(Gpu {
            temperature: temperature(true),
            charge: charge as f32,
            vram_utilisee: (lire("mem_info_vram_used").unwrap_or(0.0) / mio) as f32,
            vram_totale: (lire("mem_info_vram_total").unwrap_or(0.0) / mio) as f32,
        });
    }
    None
}

/// Carte Intel (i915 ou xe, MLG-529). Le noyau ne publie pas d'occupation
/// sans droits (compteurs perf) : la charge est estimée par la fréquence
/// active rapportée à la fréquence maximale ; la mémoire est celle du
/// système (pas de VRAM à part).
pub fn intel() -> Option<Gpu> {
    intel_sous(std::path::Path::new("/sys/class/drm"))
}

fn intel_sous(drm: &std::path::Path) -> Option<Gpu> {
    let mut cartes: Vec<_> = std::fs::read_dir(drm).ok()?.flatten().collect();
    cartes.sort_by_key(|e| e.file_name());
    for e in cartes {
        let nom = e.file_name();
        let nom = nom.to_string_lossy();
        if !nom.starts_with("card") || nom.contains('-') {
            continue;
        }
        let carte = e.path();
        let vendeur = std::fs::read_to_string(carte.join("device/vendor")).unwrap_or_default();
        if vendeur.trim() != "0x8086" {
            continue;
        }
        let lire = |f: &str| -> Option<f32> {
            std::fs::read_to_string(carte.join(f))
                .ok()?
                .trim()
                .parse()
                .ok()
        };
        // i915, puis xe (tuile 0, gt 0).
        let (act, max) = match (lire("gt_act_freq_mhz"), lire("gt_RP0_freq_mhz")) {
            (Some(a), Some(m)) => (a, m),
            _ => match (
                lire("device/tile0/gt0/freq0/act_freq"),
                lire("device/tile0/gt0/freq0/max_freq"),
            ) {
                (Some(a), Some(m)) => (a, m),
                _ => continue,
            },
        };
        return Some(Gpu {
            temperature: temperature(true),
            charge: if max > 0.0 {
                (act / max * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            },
            vram_utilisee: 0.0,
            vram_totale: 0.0,
        });
    }
    None
}

/// La carte graphique du poste : NVIDIA d'abord, AMD, puis Intel.
pub fn gpu() -> Option<Gpu> {
    nvidia().or_else(amdgpu).or_else(intel)
}

/// Température la plus haute du processeur (`gpu = false`) ou de la carte
/// graphique (`gpu = true`) d'après hwmon, en °C.
pub fn temperature(gpu: bool) -> Option<f32> {
    let devices = std::fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in devices.flatten() {
        let dir = entry.path();
        let name = std::fs::read_to_string(dir.join("name")).unwrap_or_default();
        let relevant = if gpu {
            ["amdgpu", "nouveau", "nvidia"].contains(&name.trim())
        } else {
            ["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&name.trim())
        };
        if !relevant {
            continue;
        }
        let mut values: Vec<_> = std::fs::read_dir(&dir)
            .ok()?
            .flatten()
            .filter(|e| {
                e.file_name().to_string_lossy().starts_with("temp")
                    && e.file_name().to_string_lossy().ends_with("_input")
            })
            .filter_map(|e| {
                std::fs::read_to_string(e.path())
                    .ok()?
                    .trim()
                    .parse::<f32>()
                    .ok()
            })
            .map(|n| n / 1000.0)
            .filter(|n| n.is_finite() && (-20.0..=150.0).contains(n))
            .collect();
        values.sort_by(f32::total_cmp);
        if let Some(v) = values.last() {
            return Some(*v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_smi_lu() {
        assert_eq!(
            lire_nvidia("61.12, 38, 1118, 8192\n"),
            Some(Gpu {
                temperature: Some(61.12),
                charge: 38.0,
                vram_utilisee: 1118.0,
                vram_totale: 8192.0
            })
        );
        assert_eq!(lire_nvidia("[N/A], 3, 1, 2"), None);
        assert_eq!(lire_nvidia(""), None);
    }

    #[test]
    fn intel_par_la_frequence() {
        let d = std::env::temp_dir().join(format!("hyprperf-drm-{}", std::process::id()));
        let c = d.join("card0");
        std::fs::create_dir_all(c.join("device")).unwrap();
        std::fs::write(c.join("device/vendor"), "0x8086\n").unwrap();
        std::fs::write(c.join("gt_act_freq_mhz"), "600\n").unwrap();
        std::fs::write(c.join("gt_RP0_freq_mhz"), "1200\n").unwrap();
        std::fs::create_dir_all(d.join("card0-DP-1")).unwrap();
        let g = intel_sous(&d).unwrap();
        assert!((g.charge - 50.0).abs() < 0.01);
        std::fs::write(c.join("device/vendor"), "0x10de\n").unwrap();
        assert!(intel_sous(&d).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
