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

/// La carte graphique du poste : NVIDIA d'abord, AMD sinon.
pub fn gpu() -> Option<Gpu> {
    nvidia().or_else(amdgpu)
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
}
