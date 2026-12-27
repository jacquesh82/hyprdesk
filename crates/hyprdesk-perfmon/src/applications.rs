//! Vue Applications, arbre et détail des processus (MLG-527).
//!
//! Une application est une fenêtre Hyprland (son processus et ses
//! descendants) ; le reste se range par unité systemd, en arrière-plan,
//! comme le font les gestionnaires de tâches de GNOME et de Windows.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::processus::Proc;

/// Une fenêtre de Hyprland (`hyprctl -j clients`).
#[derive(Debug, Clone, PartialEq)]
pub struct Fenetre {
    pub pid: i32,
    pub adresse: String,
    pub classe: String,
    pub titre: String,
}

/// Fenêtres de la session Hyprland ; vide hors Hyprland.
pub fn fenetres() -> Vec<Fenetre> {
    let Ok(out) = hyprdesk_compositeur::hyprctl::commande()
        .args(["-j", "clients"])
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    lire_fenetres(&String::from_utf8_lossy(&out.stdout))
}

pub fn lire_fenetres(json: &str) -> Vec<Fenetre> {
    let Ok(serde_json::Value::Array(v)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    v.iter()
        .filter_map(|w| {
            Some(Fenetre {
                pid: w["pid"].as_i64().filter(|p| *p > 0)? as i32,
                adresse: w["address"].as_str()?.to_string(),
                classe: w["class"].as_str().unwrap_or_default().to_string(),
                titre: w["title"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// Donne le focus à une fenêtre (Hyprland, configuration Lua).
pub fn aller_a(adresse: &str) -> Result<(), String> {
    if !adresse.starts_with("0x") || !adresse[2..].chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("adresse de fenêtre invalide : {adresse}"));
    }
    let out = hyprdesk_compositeur::hyprctl::commande()
        .arg("dispatch")
        .arg(hyprdesk_compositeur::hyprctl::focus(&format!(
            "address:{adresse}"
        )))
        .output()
        .map_err(|e| format!("hyprctl : {e}"))?;
    let r = String::from_utf8_lossy(&out.stdout);
    if r.trim() == "ok" {
        Ok(())
    } else {
        Err(format!("hyprctl : {}", r.trim()))
    }
}

/// Une application : ses fenêtres et ses processus.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Application {
    pub nom: String,
    pub fenetres: Vec<Fenetre>,
    /// Processus de l'application, la racine d'abord.
    pub pids: Vec<i32>,
    pub cpu: f32,
    pub mem: u64,
    pub io: f64,
    /// Unité systemd de la racine.
    pub unite: String,
    /// Chemin du cgroup de la racine.
    pub cgroup: String,
}

impl Application {
    pub fn racine(&self) -> i32 {
        self.pids.first().copied().unwrap_or_default()
    }
}

fn enfants(procs: &[Proc]) -> HashMap<i32, Vec<usize>> {
    let mut e: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, p) in procs.iter().enumerate() {
        e.entry(p.ppid).or_default().push(i);
    }
    e
}

/// Applications à fenêtres, puis processus d'arrière-plan réunis par unité
/// systemd, ou par programme sans elle. Chaque liste est triée par processeur décroissant.
pub fn regrouper(procs: &[Proc], fenetres: &[Fenetre]) -> (Vec<Application>, Vec<Application>) {
    let index: HashMap<i32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let enfants = enfants(procs);
    let mut pris: HashSet<i32> = HashSet::new();
    // Une application par processus de fenêtre (plusieurs fenêtres d'un
    // même processus la partagent).
    let mut par_pid: BTreeMap<i32, Vec<Fenetre>> = BTreeMap::new();
    for f in fenetres {
        if index.contains_key(&f.pid) {
            par_pid.entry(f.pid).or_default().push(f.clone());
        }
    }
    let racines: HashSet<i32> = par_pid.keys().copied().collect();
    let mut apps = Vec::new();
    for (pid, fen) in par_pid {
        let mut a = Application {
            nom: fen
                .first()
                .map(|f| f.classe.clone())
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| procs[index[&pid]].name.clone()),
            fenetres: fen,
            unite: procs[index[&pid]].unit().to_string(),
            cgroup: procs[index[&pid]].cgroup.clone(),
            ..Default::default()
        };
        // Le processus et ses descendants, sauf ceux qui ont leur fenêtre.
        let mut pile = vec![pid];
        while let Some(x) = pile.pop() {
            if !pris.insert(x) {
                continue;
            }
            let p = &procs[index[&x]];
            a.pids.push(x);
            a.cpu += p.cpu;
            a.mem += p.mem;
            a.io += p.io;
            for &i in enfants.get(&x).map(Vec::as_slice).unwrap_or_default() {
                let c = procs[i].pid;
                if !racines.contains(&c) {
                    pile.push(c);
                }
            }
        }
        apps.push(a);
    }
    let mut fond: BTreeMap<String, Application> = BTreeMap::new();
    for p in procs.iter().filter(|p| !pris.contains(&p.pid)) {
        // Sans unité (OpenRC), le cgroup est celui de toute la session :
        // réunir d'après lui mettrait Hyprland et le reste ensemble.
        let (cle, nom) = match p.unit() {
            "" => (p.name.clone(), p.name.clone()),
            u => (p.cgroup.clone(), crate::cgroup::desechapper(u)),
        };
        let a = fond.entry(cle).or_insert_with(|| Application {
            nom,
            unite: p.unit().to_string(),
            cgroup: p.cgroup.clone(),
            ..Default::default()
        });
        a.pids.push(p.pid);
        a.cpu += p.cpu;
        a.mem += p.mem;
        a.io += p.io;
    }
    let mut fond: Vec<Application> = fond.into_values().collect();
    // Une unité d'un seul programme prend son nom.
    for a in &mut fond {
        if a.pids.len() == 1
            && !a.unite.is_empty()
            && let Some(&i) = index.get(&a.pids[0])
        {
            a.nom = format!("{} ({})", procs[i].name, a.nom);
        }
    }
    let tri = |v: &mut Vec<Application>| v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    tri(&mut apps);
    tri(&mut fond);
    (apps, fond)
}

/// Ordre d'affichage en arbre : (profondeur, indice dans `procs`). Les
/// frères suivent l'ordre de `procs` (déjà trié).
pub fn arbre(procs: &[Proc]) -> Vec<(usize, usize)> {
    let pids: HashSet<i32> = procs.iter().map(|p| p.pid).collect();
    let enfants = enfants(procs);
    let mut out = Vec::with_capacity(procs.len());
    let mut vus = HashSet::new();
    let mut pile: Vec<(usize, usize)> = procs
        .iter()
        .enumerate()
        .filter(|(_, p)| !pids.contains(&p.ppid) || p.ppid == p.pid)
        .map(|(i, _)| (0, i))
        .collect();
    pile.reverse();
    while let Some((d, i)) = pile.pop() {
        if !vus.insert(i) {
            continue;
        }
        out.push((d, i));
        if let Some(e) = enfants.get(&procs[i].pid) {
            for &c in e.iter().rev() {
                if c != i {
                    pile.push((d + 1, c));
                }
            }
        }
    }
    out
}

/// Détail d'un processus.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Detail {
    pub exe: String,
    pub dossier: String,
    /// Depuis combien de secondes il tourne.
    pub age: u64,
    /// Fichiers ouverts (descripteurs).
    pub fichiers: Option<usize>,
}

pub fn detail(pid: i32) -> Detail {
    let lien = |f: &str| {
        std::fs::read_link(format!("/proc/{pid}/{f}"))
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    };
    let age = (|| {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let apres = &stat[stat.rfind(')')? + 2..];
        // Champ 22 (starttime) : 20e après l'état.
        let debut: u64 = apres.split_whitespace().nth(19)?.parse().ok()?;
        let allume: f64 = std::fs::read_to_string("/proc/uptime")
            .ok()?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        Some((allume - debut as f64 / crate::clk_tck()).max(0.0) as u64)
    })()
    .unwrap_or_default();
    Detail {
        exe: lien("exe"),
        dossier: lien("cwd"),
        age,
        fichiers: std::fs::read_dir(format!("/proc/{pid}/fd"))
            .ok()
            .map(|d| d.count()),
    }
}

/// Variables d'environnement d'un processus de la personne, triées.
pub fn environnement(pid: i32) -> Option<Vec<String>> {
    let b = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let mut v: Vec<String> = b
        .split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    v.sort();
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: i32, ppid: i32, name: &str, cpu: f32, cgroup: &str) -> Proc {
        Proc {
            pid,
            ppid,
            name: name.into(),
            cpu,
            cgroup: cgroup.into(),
            ..Default::default()
        }
    }

    #[test]
    fn regroupe_par_fenetre_puis_par_unite() {
        let s = "user.slice/user-1000.slice/session-2.scope";
        let procs = vec![
            p(1, 0, "Hyprland", 5.0, s),
            p(10, 1, "firefox", 20.0, s),
            p(11, 10, "Web Content", 30.0, s),
            p(12, 10, "Web Content", 10.0, s),
            p(20, 1, "kitty", 1.0, s),
            p(21, 20, "zsh", 0.0, s),
            p(
                30,
                1,
                "pipewire",
                2.0,
                "user.slice/user-1000.slice/user@1000.service/session.slice/pipewire.service",
            ),
        ];
        let f = lire_fenetres(
            r#"[{"pid":10,"address":"0xa","class":"firefox","title":"A"},
                {"pid":10,"address":"0xb","class":"firefox","title":"B"},
                {"pid":20,"address":"0xc","class":"kitty","title":"~"},
                {"pid":-1,"address":"0xd","class":"x","title":""}]"#,
        );
        assert_eq!(f.len(), 3);
        let (apps, fond) = regrouper(&procs, &f);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].nom, "firefox");
        assert_eq!(apps[0].fenetres.len(), 2);
        assert_eq!(apps[0].racine(), 10);
        let mut pids = apps[0].pids.clone();
        pids.sort();
        assert_eq!(pids, [10, 11, 12]);
        assert!((apps[0].cpu - 60.0).abs() < 0.01);
        assert_eq!(apps[1].pids.len(), 2);
        assert_eq!(fond.len(), 2);
        assert_eq!(fond[0].nom, "Hyprland (session-2.scope)");
        assert!(fond.iter().any(|a| a.nom == "pipewire (pipewire.service)"));
    }

    /// MLG-628 : sous elogind, la session entière est dans le cgroup `2`.
    #[test]
    fn sans_systemd_regroupe_par_programme() {
        let procs = vec![
            p(1, 0, "Hyprland", 5.0, "2"),
            p(10, 1, "pipewire", 2.0, "2"),
            p(11, 1, "hypridle", 1.0, "2"),
            p(12, 1, "hypridle", 1.0, "2"),
        ];
        let (apps, fond) = regrouper(&procs, &[]);
        assert!(apps.is_empty());
        let noms: Vec<(&str, usize)> = fond
            .iter()
            .map(|a| (a.nom.as_str(), a.pids.len()))
            .collect();
        assert_eq!(noms, [("Hyprland", 1), ("hypridle", 2), ("pipewire", 1)]);
        assert!(fond.iter().all(|a| a.unite.is_empty()));
    }

    #[test]
    fn arbre_en_profondeur() {
        let procs = vec![
            p(1, 0, "init", 0.0, ""),
            p(3, 1, "b", 0.0, ""),
            p(2, 1, "a", 0.0, ""),
            p(4, 2, "a1", 0.0, ""),
            p(9, 77, "orphelin", 0.0, ""),
        ];
        let a: Vec<(usize, i32)> = arbre(&procs)
            .into_iter()
            .map(|(d, i)| (d, procs[i].pid))
            .collect();
        assert_eq!(a, [(0, 1), (1, 3), (1, 2), (2, 4), (0, 9)]);
    }

    #[test]
    fn adresse_verifiee() {
        assert!(aller_a("0x12; rm").is_err());
    }
}
