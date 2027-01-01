//! Historique de 24 h (MLG-529) : un relevé par minute, écrit par le démon
//! hyprdesk (`$XDG_STATE_HOME/hyprperf/historique.jsonl`, une ligne JSON par
//! minute), lu par HyprPerf pour « qu'est-ce qui a chauffé cette nuit ? ».

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Minutes gardées (24 h).
pub const MINUTES: usize = 24 * 60;

/// Un relevé de la minute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Secondes depuis l'époque Unix.
    pub t: u64,
    /// Processeur, % de la machine.
    pub cpu: f32,
    /// Mémoire utilisée, % de la machine.
    pub mem: f32,
    /// Groupes les plus gourmands : (nom, % d'un cœur, octets).
    #[serde(default)]
    pub groupes: Vec<(String, f32, u64)>,
}

/// `$XDG_STATE_HOME/hyprperf/historique.jsonl`.
pub fn chemin() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("hyprperf/historique.jsonl"))
}

/// Ajoute un relevé ; au-delà de 24 h et demie de lignes, le fichier est
/// réécrit avec les 24 dernières heures.
pub fn ajouter(p: &Point) -> std::io::Result<()> {
    let Some(f) = chemin() else {
        return Ok(());
    };
    ajouter_dans(&f, p)
}

fn ajouter_dans(f: &Path, p: &Point) -> std::io::Result<()> {
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    let ligne = serde_json::to_string(p).map_err(std::io::Error::other)? + "\n";
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(f)?
        .write_all(ligne.as_bytes())?;
    let texte = std::fs::read_to_string(f)?;
    let n = texte.lines().count();
    if n > MINUTES + MINUTES / 48 {
        let garde: Vec<&str> = texte.lines().skip(n - MINUTES).collect();
        let tmp = f.with_extension("jsonl.tmp");
        std::fs::write(&tmp, garde.join("\n") + "\n")?;
        std::fs::rename(tmp, f)?;
    }
    Ok(())
}

/// Les relevés des dernières 24 h, du plus ancien au plus récent.
pub fn lire() -> Vec<Point> {
    let Some(f) = chemin() else {
        return Vec::new();
    };
    lire_dans(&f, maintenant())
}

fn lire_dans(f: &Path, maintenant: u64) -> Vec<Point> {
    let Ok(texte) = std::fs::read_to_string(f) else {
        return Vec::new();
    };
    let depuis = maintenant.saturating_sub(24 * 3600);
    texte
        .lines()
        .filter_map(|l| serde_json::from_str::<Point>(l).ok())
        .filter(|p| p.t >= depuis)
        .collect()
}

pub fn maintenant() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Les groupes qui ont le plus consommé sur la période : (nom, moyenne en %
/// d'un cœur, mémoire maximale), les `n` premiers.
pub fn plus_gourmands(points: &[Point], n: usize) -> Vec<(String, f32, u64)> {
    let mut somme: std::collections::HashMap<&str, (f32, u64)> = Default::default();
    for p in points {
        for (g, c, m) in &p.groupes {
            let e = somme.entry(g).or_default();
            e.0 += c;
            e.1 = e.1.max(*m);
        }
    }
    let total = points.len().max(1) as f32;
    let mut v: Vec<(String, f32, u64)> = somme
        .into_iter()
        .map(|(g, (c, m))| (g.to_string(), c / total, m))
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(n);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ajoute_lit_et_borne() {
        let d = std::env::temp_dir().join(format!("hyprperf-journal-{}", std::process::id()));
        let f = d.join("historique.jsonl");
        let t0 = 1_000_000;
        for i in 0..(MINUTES + MINUTES / 48 + 2) as u64 {
            let p = Point {
                t: t0 + i * 60,
                cpu: 10.0,
                mem: 50.0,
                groupes: vec![("a.slice".into(), (i % 3) as f32 * 100.0, 1 << 20)],
            };
            ajouter_dans(&f, &p).unwrap();
        }
        let n = std::fs::read_to_string(&f).unwrap().lines().count();
        assert!(n <= MINUTES + MINUTES / 48, "{n}");
        let fin = t0 + (MINUTES + MINUTES / 48 + 1) as u64 * 60;
        let lus = lire_dans(&f, fin);
        assert!(
            lus.len() <= MINUTES + 1 && lus.len() > MINUTES - 2,
            "{}",
            lus.len()
        );
        let top = plus_gourmands(&lus, 3);
        assert_eq!(top[0].0, "a.slice");
        assert!((top[0].1 - 100.0).abs() < 1.0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
