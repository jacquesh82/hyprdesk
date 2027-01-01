//! Qui met la pression (MLG-589) : quand la machine attend la mémoire, le
//! processeur ou le disque, les applications (cgroups feuilles) et les
//! processus qui pèsent le plus sur cette ressource, et ce qu'on peut en
//! terminer sans casser la session.
//!
//! Le poids : mémoire vive + échange (ce que rend un arrêt), % d'un cœur,
//! octets lus et écrits par seconde. La pression propre d'un groupe
//! (`memory.pressure`…) dit qui *attend* ; le poids dit qui *occupe*.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::cgroup::{self, RACINE};
use crate::processus::Proc;
use crate::psi::{self, Psi, Ressource};

/// Groupes gardés par ressource avant de lire leurs fichiers.
const CANDIDATS: usize = 8;

/// Poids d'un processus sur la ressource.
pub fn poids(p: &Proc, r: Ressource) -> f64 {
    match r {
        Ressource::Memoire => (p.mem + p.swap) as f64,
        Ressource::Processeur => p.cpu as f64,
        Ressource::Disque => p.io,
    }
}

/// Processus qu'on ne propose pas de terminer : HyprPerf lui-même et ce
/// qui tient la session (compositeur, gestionnaire systemd, bureau).
pub fn protege(p: &Proc) -> bool {
    p.pid <= 1
        || p.pid as u32 == std::process::id()
        || matches!(p.name.as_str(), "Hyprland" | "systemd")
        || hyprdesk_compositeur::bureau::est_le_bureau(&p.name)
        || p.cgroup.ends_with("/init.scope")
}

/// Les `n` processus qui pèsent le plus sur `r` (les nuls écartés).
pub fn processus(procs: &[Proc], r: Ressource, n: usize) -> Vec<&Proc> {
    let mut v: Vec<&Proc> = procs.iter().filter(|p| poids(p, r) > 0.0).collect();
    v.sort_by(|a, b| poids(b, r).total_cmp(&poids(a, r)).then(a.pid.cmp(&b.pid)));
    v.truncate(n);
    v
}

/// Une application (cgroup feuille) et ce qu'elle pèse.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Groupe {
    /// Chemin relatif à `/sys/fs/cgroup`.
    pub chemin: String,
    /// Processus de la personne, hors protégés (ceux que « Terminer » vise).
    pub pids: Vec<i32>,
    /// Processus du groupe, tous propriétaires confondus.
    pub processus: usize,
    /// % d'un cœur, octets/s (somme des processus).
    pub cpu: f32,
    pub io: f64,
    /// `memory.current` et `memory.swap.current` (à défaut, somme des processus).
    pub memoire: u64,
    pub swap: u64,
    /// Attente propre du groupe : mémoire, processeur, disque.
    pub attente: [Option<Psi>; 3],
    /// Contient un processus protégé (voir [`protege`]).
    pub protege: bool,
    /// Se règle et s'arrête d'un bloc (voir [`cgroup::reglable`]).
    pub reglable: bool,
    /// Application lancée (`app-*.scope`, `app-*.service`), toute à la
    /// personne, sans processus protégé : se termine d'un geste.
    pub terminable: bool,
}

impl Groupe {
    /// Unité systemd (`app-firefox-1234.scope`).
    pub fn unite(&self) -> &str {
        self.chemin.rsplit('/').next().unwrap_or_default()
    }

    /// Nom à lire (voir [`nom_unite`]).
    pub fn nom(&self) -> String {
        nom_unite(self.unite())
    }

    /// Tient la session (`session-N.scope`, où Hyprland lance tout).
    pub fn session(&self) -> bool {
        cgroup::de_session(self.unite())
    }

    pub fn poids(&self, r: Ressource) -> f64 {
        match r {
            Ressource::Memoire => (self.memoire + self.swap) as f64,
            Ressource::Processeur => self.cpu as f64,
            Ressource::Disque => self.io,
        }
    }

    pub fn attente(&self, r: Ressource) -> Option<Psi> {
        self.attente[r as usize]
    }
}

/// Nom d'unité à lire : `app-org.chromium.Chromium-1973176.scope` →
/// `org.chromium.Chromium` ; `docker-<empreinte>.scope` → `docker <12 car.>`.
pub fn nom_unite(unite: &str) -> String {
    let u = cgroup::desechapper(unite);
    let u = u
        .strip_suffix(".scope")
        .or_else(|| u.strip_suffix(".service"))
        .unwrap_or(&u);
    if let Some(id) = u.strip_prefix("docker-") {
        return format!("docker {}", id.get(..12).unwrap_or(id));
    }
    let u = u.strip_prefix("app-").unwrap_or(u);
    // Numéro d'instance ajouté par le lanceur.
    let u = match u.rsplit_once('-') {
        Some((tete, n)) if !tete.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => tete,
        _ => u,
    };
    u.to_string()
}

/// Les groupes qui pèsent le plus sur l'une des ressources, d'après les
/// processus relevés, plus ceux de `garder` encore en vie (lignes d'un
/// classement figé).
pub fn groupes(procs: &[Proc], garder: &[String]) -> Vec<Groupe> {
    groupes_sous(Path::new(RACINE), procs, &cgroup::gestionnaire(), garder)
}

/// Comme [`groupes`], sous un autre point de montage (essais).
pub fn groupes_sous(
    montage: &Path,
    procs: &[Proc],
    gestionnaire: &str,
    garder: &[String],
) -> Vec<Groupe> {
    let mut par: HashMap<&str, Groupe> = HashMap::new();
    let mut bloques: HashSet<&str> = HashSet::new();
    for p in procs.iter().filter(|p| !p.cgroup.is_empty()) {
        let g = par.entry(&p.cgroup).or_insert_with(|| Groupe {
            chemin: p.cgroup.clone(),
            ..Default::default()
        });
        g.processus += 1;
        g.cpu += p.cpu;
        g.io += p.io;
        g.memoire += p.mem;
        g.swap += p.swap;
        if p.own && !protege(p) {
            g.pids.push(p.pid);
        } else {
            g.protege |= p.own;
            bloques.insert(&p.cgroup);
        }
    }
    let mut tous: Vec<Groupe> = par.into_values().collect();
    let mut garder: HashSet<String> = garder.iter().cloned().collect();
    for r in Ressource::TOUTES {
        tous.sort_by(|a, b| b.poids(r).total_cmp(&a.poids(r)));
        garder.extend(
            tous.iter()
                .take(CANDIDATS)
                .filter(|g| g.poids(r) > 0.0)
                .map(|g| g.chemin.clone()),
        );
    }
    tous.retain(|g| garder.contains(&g.chemin));
    for g in &mut tous {
        let dir = montage.join(&g.chemin);
        let nombre = |f: &str| {
            std::fs::read_to_string(dir.join(f))
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        };
        if let Some(m) = nombre("memory.current") {
            g.memoire = m;
        }
        if let Some(s) = nombre("memory.swap.current") {
            g.swap = s;
        }
        g.attente = Ressource::TOUTES.map(|r| psi::fichier(&dir.join(r.fichier())));
        g.reglable = cgroup::reglable(&g.chemin, gestionnaire);
        let u = g.unite();
        g.terminable = !bloques.contains(g.chemin.as_str())
            && !g.pids.is_empty()
            && u.starts_with("app-")
            && (u.ends_with(".scope") || u.ends_with(".service"));
    }
    tous
}

/// Les `n` groupes qui pèsent le plus sur `r` (les nuls écartés).
pub fn classer(groupes: &[Groupe], r: Ressource, n: usize) -> Vec<&Groupe> {
    let mut v: Vec<&Groupe> = groupes.iter().filter(|g| g.poids(r) > 0.0).collect();
    v.sort_by(|a, b| {
        b.poids(r)
            .total_cmp(&a.poids(r))
            .then(a.chemin.cmp(&b.chemin))
    });
    v.truncate(n);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const GEST: &str = "user.slice/user-1000.slice/user@1000.service";

    fn p(pid: i32, name: &str, mem_mio: u64, cpu: f32, cgroup: &str, own: bool) -> Proc {
        Proc {
            pid,
            name: name.into(),
            mem: mem_mio << 20,
            cpu,
            cgroup: cgroup.into(),
            own,
            ..Default::default()
        }
    }

    #[test]
    fn processus_classes_sur_la_ressource() {
        let mut gros = p(10, "chromium", 900, 1.0, "a", true);
        gros.swap = 600 << 20;
        let procs = vec![
            gros,
            p(11, "kitty", 1200, 0.0, "b", true),
            p(12, "cargo", 100, 300.0, "c", true),
        ];
        let m: Vec<i32> = processus(&procs, Ressource::Memoire, 5)
            .iter()
            .map(|p| p.pid)
            .collect();
        // L'échange compte : 900 + 600 Mio passent devant 1200 Mio.
        assert_eq!(m, vec![10, 11, 12]);
        let c: Vec<i32> = processus(&procs, Ressource::Processeur, 2)
            .iter()
            .map(|p| p.pid)
            .collect();
        assert_eq!(c, vec![12, 10]);
        assert!(processus(&procs, Ressource::Disque, 5).is_empty());
    }

    #[test]
    fn noms_et_protection() {
        let g = |c: &str| Groupe {
            chemin: c.into(),
            ..Default::default()
        };
        assert_eq!(
            g("x/app-org.chromium.Chromium-1973176.scope").nom(),
            "org.chromium.Chromium"
        );
        assert_eq!(g("x/app-zcode-2916177.scope").nom(), "zcode");
        assert_eq!(g("x/claude.slice").nom(), "claude.slice");
        assert_eq!(g("x/app-foo\\x2dbar.service").nom(), "foo-bar");
        assert_eq!(
            g("system.slice/docker-fc34d639e3b95428ef1c23d2.scope").nom(),
            "docker fc34d639e3b9"
        );
        assert!(g("u/session-2.scope").session());
        assert!(protege(&p(42, "Hyprland", 1, 0.0, "s", true)));
        assert!(protege(&p(
            std::process::id() as i32,
            "hyprdesk-perfmo",
            1,
            0.0,
            "s",
            true
        )));
        assert!(!protege(&p(42, "chromium", 1, 0.0, "s", true)));
    }

    #[test]
    fn groupes_lus_et_terminables() {
        let t = std::env::temp_dir().join(format!("hyprperf-coupables-{}", std::process::id()));
        let app = format!("{GEST}/app.slice/app-chromium-12.scope");
        let session = "user.slice/user-1000.slice/session-2.scope";
        let d = t.join(&app);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("memory.current"), format!("{}\n", 3u64 << 30)).unwrap();
        std::fs::write(d.join("memory.swap.current"), format!("{}\n", 1u64 << 30)).unwrap();
        std::fs::write(
            d.join("memory.pressure"),
            "some avg10=30.00 avg60=1.00 avg300=0.00 total=1\nfull avg10=5.00 avg60=0 avg300=0 total=1\n",
        )
        .unwrap();
        let procs = vec![
            p(10, "chromium", 500, 1.0, &app, true),
            p(11, "chromium", 500, 1.0, &app, true),
            p(20, "Hyprland", 300, 5.0, session, true),
            p(21, "kitty", 200, 0.0, session, true),
        ];
        let gs = groupes_sous(&t, &procs, GEST, &[]);
        let _ = std::fs::remove_dir_all(&t);
        let m = classer(&gs, Ressource::Memoire, 5);
        assert_eq!(m.len(), 2);
        let chromium = m[0];
        assert_eq!(chromium.chemin, app);
        // Les fichiers du groupe priment sur la somme des processus.
        assert_eq!(chromium.memoire, 3 << 30);
        assert_eq!(chromium.swap, 1 << 30);
        assert_eq!(chromium.processus, 2);
        assert_eq!(chromium.pids, vec![10, 11]);
        assert!(chromium.reglable && chromium.terminable);
        assert_eq!(chromium.attente(Ressource::Memoire).unwrap().some, 30.0);
        // La session tient Hyprland : jamais terminable d'un geste.
        let s = m[1];
        assert_eq!(s.chemin, session);
        assert!(!s.reglable && !s.terminable);
        assert_eq!(s.pids, vec![21]);
        assert!(s.protege && !chromium.protege);
        assert_eq!(
            classer(&gs, Ressource::Processeur, 1)[0].chemin,
            session.to_string()
        );
    }

    #[test]
    fn un_groupe_garde_reste_hors_des_candidats() {
        // Dix groupes plus lourds que « petit » : il sort des candidats,
        // sauf s'il est gardé (ligne d'un classement figé).
        let mut procs: Vec<Proc> = (0..10)
            .map(|i| p(100 + i, "gros", 500, 50.0, &format!("g{i}"), true))
            .collect();
        procs.push(p(9, "petit", 1, 0.0, "petit", true));
        let chemins = |gs: Vec<Groupe>| gs.into_iter().map(|g| g.chemin).collect::<Vec<_>>();
        let vide = std::path::Path::new("/nonexistent");
        assert!(!chemins(groupes_sous(vide, &procs, GEST, &[])).contains(&"petit".into()));
        let gardes = chemins(groupes_sous(
            vide,
            &procs,
            GEST,
            &["petit".into(), "parti".into()],
        ));
        assert!(gardes.contains(&"petit".into()));
        // Un groupe sans processus n'existe plus : pas de ligne inventée.
        assert!(!gardes.contains(&"parti".into()));
    }
}
