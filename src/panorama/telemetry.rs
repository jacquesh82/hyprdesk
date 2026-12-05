//! Jauges du Panorama : aucune valeur simulée lorsqu'un capteur est absent.
//! Les capteurs (hwmon, `nvidia-smi`) sont ceux de HyprPerf.
use crate::widgets::SysLine;

// Capteurs communs avec HyprPerf (crates/hyprdesk-perfmon, module capteurs).
use hyprdesk_perfmon::capteurs::{nvidia, temperature};

/// Relevé de chaque mesure demandée : (identifiant, ligne).
pub fn sample_ids(ids: &[String]) -> Vec<(String, SysLine)> {
    ids.iter()
        .filter_map(|id| sample(id).pop().map(|l| (id.clone(), l)))
        .collect()
}

pub fn sample(metrics: &str) -> Vec<SysLine> {
    metrics
        .split(',')
        .filter_map(|id| {
            use crate::config::SysItem;
            let item = match id.trim() {
                "cpu" => SysItem::Cpu,
                "ram" => SysItem::Ram,
                "disk" => SysItem::Disk("/".into()),
                "load" => SysItem::Load,
                "uptime" => SysItem::Uptime,
                "gpu" => {
                    let g = nvidia();
                    return Some(SysLine {
                        label: "GPU".into(),
                        value: g.map_or_else(|| "—".into(), |g| format!("{:.0} %", g.charge)),
                        ratio: g.map(|g| (g.charge / 100.0).clamp(0.0, 1.0)),
                    });
                }
                "vram" => {
                    let g = nvidia().filter(|g| g.vram_totale > 0.0);
                    return Some(SysLine {
                        label: "VRAM".into(),
                        value: g.map_or_else(
                            || "—".into(),
                            |g| {
                                format!(
                                    "{:.1} GiB / {:.1} GiB",
                                    g.vram_utilisee / 1024.0,
                                    g.vram_totale / 1024.0
                                )
                            },
                        ),
                        ratio: g.map(|g| (g.vram_utilisee / g.vram_totale).clamp(0.0, 1.0)),
                    });
                }
                "cpu_temp" | "gpu_temp" => {
                    let gpu = id.trim() == "gpu_temp";
                    let temp = temperature(gpu)
                        .or_else(|| gpu.then(nvidia).flatten().and_then(|g| g.temperature));
                    return Some(SysLine {
                        label: if id.trim() == "gpu_temp" {
                            "GPU °C"
                        } else {
                            "CPU °C"
                        }
                        .into(),
                        value: temp.map_or_else(|| "—".into(), |n| format!("{n:.1} °C")),
                        ratio: temp.map(|n| (n / 100.0).clamp(0.0, 1.0)),
                    });
                }
                _ => return None,
            };
            crate::widgets::sample_system(&[item]).pop()
        })
        .collect()
}
