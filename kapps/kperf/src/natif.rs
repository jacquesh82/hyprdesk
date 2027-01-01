//! Les groupes sans systemd : cgroups v2 tenus par HyprPerf lui-même.
//!
//! Avec elogind, toute une session vit dans un seul cgroup de root,
//! `/sys/fs/cgroup/<session>`. Un geste de root suffit : le donner à la
//! personne (délégation, voir « Delegation » dans la documentation du noyau),
//! ce que fait `hyprdesk-helper cgroup delegate`. polkit l'accorde sans mot
//! de passe à la session active : un compte sans droits d'administration a
//! donc ses groupes. Le reste se fait ici, sans droits :
//!
//! ```text
//! /sys/fs/cgroup/1/                     la session, déléguée
//!   session-1.scope/                    ce qui tournait déjà (Hyprland, bureau)
//!   app.slice/app-hyprdesk-…-7.scope/   une application lancée par hyprdesk
//!   hyprperf_compilation.slice/         un groupe de HyprPerf
//! ```
//!
//! Les noms sont ceux de systemd, pour que tout le reste de HyprPerf lise les
//! deux arbres de la même façon. La session doit descendre dans sa feuille :
//! le noyau refuse d'ouvrir des contrôleurs aux enfants d'un cgroup qui a des
//! processus à lui. elogind et polkit s'y retrouvent : ils ne lisent que le
//! premier élément du chemin.

use std::io::Write as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::cgroup::{self, PROPRIETES, Propriete, RACINE};

/// Fichiers d'état des sessions, écrits par elogind.
const SESSIONS: &str = "/run/systemd/sessions";
/// Contrôleurs ouverts aux groupes, s'ils existent.
const CONTROLEURS: [&str; 4] = ["cpu", "memory", "pids", "io"];
/// Laissé à un programme pour se fermer avant d'être tué (celui de systemd).
const DELAI_ARRET: Duration = Duration::from_secs(90);
/// Une scope vide plus jeune attend peut-être encore son programme.
const AGE_MENAGE: Duration = Duration::from_secs(10);
/// Où le helper de hyprdesk est posé, et son action polkit.
const HELPERS: [(&str, &str); 3] = [
    (
        "/usr/bin/hyprdesk-helper",
        "io.github.jacquesh82.hyprdesk.helper.cgroup",
    ),
    (
        "/usr/local/bin/hyprdesk-helper",
        "io.github.jacquesh82.hyprdesk.helper-local.cgroup",
    ),
    (
        "/usr/lib/kinesis_desktop/hyprdesk-helper",
        "io.github.jacquesh82.kinesis-desktop.helper.cgroup",
    ),
];

/// Pourquoi les groupes manquent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manque {
    /// Pas de hiérarchie v2 sur `/sys/fs/cgroup`.
    CgroupV2,
    /// Aucune session d'elogind autour de ce processus.
    Session,
    /// Le helper root de hyprdesk n'est pas installé.
    Helper,
    /// Il ne reste qu'à les activer.
    Activation,
}

/// La session de ce processus : premier élément de son cgroup.
fn session_de(proc_cgroup: &str) -> Option<String> {
    let c = crate::processus::parse_cgroup(proc_cgroup);
    let s = c.split('/').next()?;
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| s.to_string())
}

fn ma_session() -> Option<String> {
    let s = session_de(&std::fs::read_to_string("/proc/self/cgroup").ok()?)?;
    Path::new(SESSIONS).join(&s).is_file().then_some(s)
}

fn a_moi(dir: &Path) -> bool {
    std::fs::metadata(dir).is_ok_and(|m| m.uid() == cgroup::uid())
}

/// Déléguée à la personne, et rangée par [`preparer`].
fn prete(dir: &Path) -> bool {
    a_moi(dir) && dir.join("app.slice").is_dir()
}

/// Dernière recherche : la session déléguée, ou rien à cet instant.
static BASE: Mutex<Option<(Option<String>, Instant)>> = Mutex::new(None);

/// La session déléguée (chemin relatif à `/sys/fs/cgroup`) : celle de ce
/// processus, sinon une autre de la personne (HyprPerf ouvert par SSH).
pub fn base() -> Option<String> {
    let racine = Path::new(RACINE);
    let mut garde = BASE.lock().unwrap_or_else(|p| p.into_inner());
    match garde.as_ref() {
        Some((Some(b), _)) if prete(&racine.join(b)) => return Some(b.clone()),
        Some((None, t)) if t.elapsed() < Duration::from_secs(1) => return None,
        _ => {}
    }
    let trouvee = ma_session().filter(|s| prete(&racine.join(s))).or_else(|| {
        std::fs::read_dir(SESSIONS)
            .ok()?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .find(|s| prete(&racine.join(s)))
    });
    *garde = Some((trouvee.clone(), Instant::now()));
    trouvee
}

fn helper() -> Option<(&'static str, &'static str)> {
    HELPERS.into_iter().find(|(p, _)| Path::new(p).is_file())
}

/// Ce qui manque aux groupes ; `None` : rien, ils sont là.
pub fn manque() -> Option<Manque> {
    if base().is_some() {
        return None;
    }
    if !Path::new(RACINE).join("cgroup.controllers").is_file() {
        return Some(Manque::CgroupV2);
    }
    let Some(s) = ma_session() else {
        return Some(Manque::Session);
    };
    if helper().is_none() && !a_moi(&Path::new(RACINE).join(s)) {
        return Some(Manque::Helper);
    }
    Some(Manque::Activation)
}

/// Donne ses groupes à la session. `interactif` : polkit peut demander un mot
/// de passe ; sinon, rien ne se fait s'il le faudrait.
pub fn activer(interactif: bool) -> Result<(), String> {
    if base().is_some() {
        return Ok(());
    }
    let session = ma_session().ok_or("aucune session d'elogind ici")?;
    let dir = Path::new(RACINE).join(&session);
    if !a_moi(&dir) {
        let (programme, action) = helper().ok_or("hyprdesk-helper absent")?;
        if !interactif && !accorde(action) {
            return Err("polkit demanderait un mot de passe".into());
        }
        let out = Command::new("pkexec")
            .args([programme, "cgroup", "delegate"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("pkexec : {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("pkexec : {}", out.status)
            } else {
                err
            });
        }
    }
    preparer(&dir, &session)?;
    if let Some(d) = cgroup::dossier_unites() {
        restaurer(&dir, &d);
    }
    *BASE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    Ok(())
}

/// polkit accorde cette action à ce processus sans rien demander.
fn accorde(action: &str) -> bool {
    Command::new("pkcheck")
        .args(["--action-id", action, "--process"])
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Écrit dans un fichier de cgroup, qui doit exister.
fn ecrire(dir: &Path, fichier: &str, valeur: &str) -> Result<(), String> {
    let p = dir.join(fichier);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&p)
        .and_then(|mut f| f.write_all(valeur.as_bytes()))
        .map_err(|e| format!("{} : {e}", p.display()))
}

fn procs(dir: &Path) -> Vec<i32> {
    std::fs::read_to_string(dir.join("cgroup.procs"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

/// Ouvre aux enfants de `dir` les contrôleurs qu'il a.
fn ouvrir_controleurs(dir: &Path) -> Result<(), String> {
    let la = std::fs::read_to_string(dir.join("cgroup.controllers")).unwrap_or_default();
    for c in CONTROLEURS {
        if la.split_whitespace().any(|x| x == c) {
            ecrire(dir, "cgroup.subtree_control", &format!("+{c}"))?;
        }
    }
    Ok(())
}

/// Crée `dir` s'il manque et ouvre ses contrôleurs.
fn creer_slice(dir: &Path) -> Result<(), String> {
    match std::fs::create_dir(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            return Err(format!("{} : {e}", dir.display()));
        }
        _ => {}
    }
    ouvrir_controleurs(dir)
}

/// Range la session déléguée : ses processus dans leur feuille, puis
/// `app.slice`, créée en dernier (elle dit que tout est prêt).
fn preparer(dir: &Path, session: &str) -> Result<(), String> {
    let feuille = dir.join(format!("session-{session}.scope"));
    if let Err(e) = std::fs::create_dir(&feuille)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("{} : {e}", feuille.display()));
    }
    // Un processus né pendant le déplacement reste au tour suivant.
    for _ in 0..50 {
        let restants = procs(dir);
        if restants.is_empty() {
            break;
        }
        for p in restants {
            // Fini entre-temps : rien à déplacer.
            let _ = ecrire(&feuille, "cgroup.procs", &p.to_string());
        }
    }
    ouvrir_controleurs(dir)?;
    creer_slice(&dir.join("app.slice"))
}

/// Remet les groupes gardés (`<nom>.slice`) et les réglages gardés
/// (`<unité>.d/50-<propriété>.conf`). Un fichier fautif n'arrête pas les autres.
fn restaurer(dir: &Path, unites: &Path) {
    let lister = |d: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    let poser = |fichier: &Path, cible: &Path| {
        let s = std::fs::read_to_string(fichier).unwrap_or_default();
        for p in lire_proprietes(&s) {
            if let Err(e) = regler_dir(cible, &[p]) {
                eprintln!("hyprperf : {} : {e}", fichier.display());
            }
        }
    };
    for f in lister(unites) {
        let Some(nom) = f.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if nom.ends_with(".slice") && f.is_file() {
            match creer_slice(&dir.join(nom)) {
                Ok(()) => poser(&f, &dir.join(nom)),
                Err(e) => eprintln!("hyprperf : {e}"),
            }
        }
    }
    if let Some(reglages) = cgroup::dossier_reglages() {
        for d in lister(&reglages) {
            let cible = d
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".d"))
                .map(|n| dir.join(n));
            if let Some(cible) = cible.filter(|c| c.is_dir()) {
                for f in lister(&d) {
                    poser(&f, &cible);
                }
            }
        }
    }
}

/// Les propriétés d'un fichier de groupe (`CPUQuota=150%`) ; les autres
/// lignes, et les valeurs illisibles, sont passées.
pub fn lire_proprietes(s: &str) -> Vec<Propriete> {
    let taille = |v: &str| match v {
        "" | "infinity" => Some(None),
        v => crate::format::lire_taille(v).map(Some),
    };
    s.lines()
        .filter_map(|l| {
            let (cle, v) = l.trim().split_once('=')?;
            let v = v.trim();
            Some(match *PROPRIETES.iter().find(|p| **p == cle.trim())? {
                "CPUQuota" if v.is_empty() => Propriete::QuotaCpu(None),
                "CPUQuota" => {
                    Propriete::QuotaCpu(Some(v.trim_end_matches('%').parse::<f32>().ok()? / 100.0))
                }
                "CPUWeight" if v.is_empty() => Propriete::PoidsCpu(None),
                "CPUWeight" => Propriete::PoidsCpu(Some(v.parse().ok()?)),
                "MemoryLow" => Propriete::MemoireBasse(taille(v)?),
                "MemoryHigh" => Propriete::MemoireHaute(taille(v)?),
                "MemoryMax" => Propriete::MemoireMax(taille(v)?),
                _ => Propriete::TachesMax(match v {
                    "" | "infinity" => None,
                    v => Some(v.parse().ok()?),
                }),
            })
        })
        .collect()
}

/// Le fichier du noyau d'une propriété, et ce qu'on y écrit.
fn fichier(p: &Propriete) -> (&'static str, String) {
    let max = |v: &Option<u64>| v.map_or("max".to_string(), |v| v.to_string());
    match p {
        // Période de 100 ms ; le noyau refuse un quota sous 1 ms.
        Propriete::QuotaCpu(c) => (
            "cpu.max",
            match c {
                Some(c) => format!("{} 100000", (c * 100_000.0).round().max(1000.0) as u64),
                None => "max 100000".into(),
            },
        ),
        Propriete::PoidsCpu(w) => ("cpu.weight", w.unwrap_or(100).clamp(1, 10000).to_string()),
        Propriete::MemoireBasse(v) => ("memory.low", v.unwrap_or(0).to_string()),
        Propriete::MemoireHaute(v) => ("memory.high", max(v)),
        Propriete::MemoireMax(v) => ("memory.max", max(v)),
        Propriete::TachesMax(v) => ("pids.max", max(v)),
    }
}

fn regler_dir(dir: &Path, proprietes: &[Propriete]) -> Result<(), String> {
    proprietes.iter().try_for_each(|p| {
        let (f, v) = fichier(p);
        ecrire(dir, f, &v)
    })
}

/// Le cgroup d'une unité : sous la session, ou sous l'une de ses slices.
fn trouver(base: &Path, unite: &str) -> Option<PathBuf> {
    if unite.is_empty() || unite.contains('/') || cgroup::de_session(unite) {
        return None;
    }
    let direct = base.join(unite);
    if direct.is_dir() {
        return Some(direct);
    }
    std::fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|e| e.path().join(unite))
        .find(|p| p.is_dir())
}

fn dir_de(unite: &str) -> Result<PathBuf, String> {
    base()
        .and_then(|b| trouver(&Path::new(RACINE).join(b), unite))
        .ok_or_else(|| format!("{unite} : groupe introuvable"))
}

/// Pose des plafonds, jusqu'à la fin de la session.
pub fn regler(unite: &str, proprietes: &[Propriete]) -> Result<(), String> {
    regler_dir(&dir_de(unite)?, proprietes)
}

pub fn geler(unite: &str, gel: bool) -> Result<(), String> {
    ecrire(
        &dir_de(unite)?,
        "cgroup.freeze",
        if gel { "1" } else { "0" },
    )
}

/// `cgroup.events` : un processus vit encore ici ou plus bas.
fn peuple(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("cgroup.events"))
        .is_ok_and(|s| s.lines().any(|l| l.trim() == "populated 1"))
}

fn enfants(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

fn tous_les_procs(dir: &Path) -> Vec<i32> {
    let mut v = procs(dir);
    for e in enfants(dir) {
        v.extend(tous_les_procs(&e));
    }
    v
}

/// Retire un cgroup vide et ses descendants (le noyau refuse s'il vit).
fn retirer(dir: &Path) {
    for e in enfants(dir) {
        retirer(&e);
    }
    let _ = std::fs::remove_dir(dir);
}

/// Arrête une application : SIGTERM à tous ses processus, puis le noyau tue
/// ce qui reste après [`DELAI_ARRET`].
pub fn arreter(unite: &str) -> Result<(), String> {
    let dir = dir_de(unite)?;
    // Gelé, il n'entendrait pas le signal.
    let _ = ecrire(&dir, "cgroup.freeze", "0");
    for p in tous_les_procs(&dir) {
        // SAFETY : kill ne touche pas à la mémoire ; les pids viennent du
        // cgroup de la personne.
        unsafe {
            libc::kill(p, libc::SIGTERM);
            libc::kill(p, libc::SIGCONT);
        }
    }
    let attendre = |d: Duration| {
        let debut = Instant::now();
        while peuple(&dir) && debut.elapsed() < d {
            std::thread::sleep(Duration::from_millis(100));
        }
        !peuple(&dir)
    };
    if !attendre(DELAI_ARRET) {
        ecrire(&dir, "cgroup.kill", "1")?;
        if !attendre(Duration::from_secs(5)) {
            return Err(format!("{unite} : des processus ne s'arrêtent pas"));
        }
    }
    retirer(&dir);
    Ok(())
}

/// Retire les scopes dont le programme est fini.
pub fn menage(base: &str) {
    let dir = Path::new(RACINE).join(base);
    for e in enfants(&dir) {
        for s in std::iter::once(e.clone()).chain(enfants(&e)) {
            let finie = s
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".scope") && !cgroup::de_session(n))
                && !peuple(&s)
                && std::fs::metadata(&s)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > AGE_MENAGE));
            if finie {
                retirer(&s);
            }
        }
    }
}

/// Crée un groupe et pose les plafonds de son fichier.
pub fn creer(unite: &str, contenu: &str) -> Result<(), String> {
    let dir = Path::new(RACINE)
        .join(base().ok_or("groupes non activés")?)
        .join(unite);
    creer_slice(&dir)?;
    regler_dir(&dir, &lire_proprietes(contenu))
}

/// Cgroup où placer un programme du groupe `slice` : `app.slice` si ce groupe
/// n'existe pas.
fn scope(base: &Path, slice: Option<&str>, nom: &str) -> PathBuf {
    slice
        .and_then(|s| trouver(base, s))
        .unwrap_or_else(|| base.join("app.slice"))
        .join(format!("{nom}.scope"))
}

/// Ligne de shell qui lance `commande` dans sa scope. Le shell s'y place
/// lui-même, puis devient le programme ; si le placement échoue, le programme
/// part quand même.
pub fn ligne(base: &str, slice: Option<&str>, nom: &str, commande: &str) -> String {
    let dir = scope(&Path::new(RACINE).join(base), slice, nom);
    format!(
        "sh -c '{{ mkdir \"$0\" && echo $$ >\"$0/cgroup.procs\"; }} 2>/dev/null; exec sh -c \"$1\"' {} {}",
        crate::sh_quote(&dir.to_string_lossy()),
        crate::sh_quote(commande)
    )
}

/// Place ce processus dans une scope neuve du groupe `slice`.
pub fn entrer(slice: &str, nom: &str) -> Result<(), String> {
    let base = Path::new(RACINE).join(base().ok_or("groupes non activés")?);
    if trouver(&base, slice).is_none() {
        return Err(format!("{slice} : groupe introuvable"));
    }
    let dir = scope(&base, Some(slice), nom);
    std::fs::create_dir(&dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    ecrire(&dir, "cgroup.procs", "0").inspect_err(|_| retirer(&dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_lue() {
        assert_eq!(session_de("0::/1\n").as_deref(), Some("1"));
        assert_eq!(
            session_de("0::/c2/app.slice/app-x-1.scope\n").as_deref(),
            Some("c2")
        );
        // Ni un service d'OpenRC, ni l'arbre de systemd, ni la racine.
        assert_eq!(session_de("0::/openrc.sshd\n"), None);
        assert_eq!(session_de("0::/user.slice/user-1000.slice\n"), None);
        assert_eq!(session_de("0::/\n"), None);
    }

    #[test]
    fn valeurs_du_noyau() {
        let f = |p| fichier(&p);
        assert_eq!(
            f(Propriete::QuotaCpu(Some(1.5))),
            ("cpu.max", "150000 100000".into())
        );
        assert_eq!(
            f(Propriete::QuotaCpu(Some(0.001))),
            ("cpu.max", "1000 100000".into())
        );
        assert_eq!(f(Propriete::QuotaCpu(None)).1, "max 100000");
        assert_eq!(f(Propriete::PoidsCpu(None)), ("cpu.weight", "100".into()));
        assert_eq!(f(Propriete::MemoireBasse(None)).1, "0");
        assert_eq!(
            f(Propriete::MemoireHaute(None)),
            ("memory.high", "max".into())
        );
        assert_eq!(f(Propriete::TachesMax(Some(9))), ("pids.max", "9".into()));
    }

    /// Ce que HyprPerf écrit se relit à l'identique.
    #[test]
    fn fichier_relu() {
        for p in crate::cgroup::Prereglage::TOUS {
            let voulu = p.proprietes(8, 16 << 30);
            let s = cgroup::fichier_groupe("Essai", p, 8, 16 << 30);
            assert_eq!(lire_proprietes(&s), voulu, "{s}");
        }
        assert_eq!(
            lire_proprietes(
                "[Slice]\nCPUQuota=\nMemoryHigh=8G\nTasksMax=infinity\nCPUWeight=x\nAutre=1\n"
            ),
            [
                Propriete::QuotaCpu(None),
                Propriete::MemoireHaute(Some(8 << 30)),
                Propriete::TachesMax(None),
            ]
        );
    }

    /// Un faux arbre : la session rangée, un groupe remis, une unité trouvée.
    #[test]
    fn session_rangee() {
        let t = std::env::temp_dir().join(format!("hyprperf-natif-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let dir = t.join("1");
        std::fs::create_dir_all(dir.join("app.slice")).unwrap();
        for d in [dir.clone(), dir.join("app.slice")] {
            std::fs::write(d.join("cgroup.controllers"), "cpuset cpu memory\n").unwrap();
            std::fs::write(d.join("cgroup.subtree_control"), "").unwrap();
        }
        preparer(&dir, "1").unwrap();
        assert!(dir.join("session-1.scope").is_dir() && prete(&dir));
        let ouverts = std::fs::read_to_string(dir.join("cgroup.subtree_control")).unwrap();
        assert!(
            ouverts.contains("+memory") && !ouverts.contains("pids"),
            "{ouverts}"
        );

        let scope_x = dir.join("app.slice/app-x-1.scope");
        std::fs::create_dir(&scope_x).unwrap();
        assert_eq!(trouver(&dir, "app-x-1.scope"), Some(scope_x));
        // La session ne se trouve pas : on ne la gèle ni ne l'arrête.
        assert_eq!(trouver(&dir, "session-1.scope"), None);
        assert_eq!(trouver(&dir, "../1"), None);

        // Un fichier absent n'est jamais créé (contrôleur non ouvert).
        assert!(regler_dir(&dir, &[Propriete::PoidsCpu(Some(5))]).is_err());
        assert!(!dir.join("cpu.weight").exists());

        // Groupe absent : app.slice.
        assert_eq!(
            scope(&dir, Some("rien.slice"), "app-y-2"),
            dir.join("app.slice/app-y-2.scope")
        );
        std::fs::create_dir(dir.join("g.slice")).unwrap();
        assert_eq!(
            scope(&dir, Some("g.slice"), "a"),
            dir.join("g.slice/a.scope")
        );
        std::fs::remove_dir_all(&t).unwrap();
    }

    /// La ligne de lancement passe par `sh` sans abîmer la commande, même
    /// quand le placement échoue.
    #[test]
    fn ligne_lancee() {
        let l = ligne(
            "absente",
            None,
            "app-x-1",
            r#"printf '%s|' "a b" 'c'"'"'d'"#,
        );
        let out = Command::new("sh").arg("-c").arg(&l).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "a b|c'd|", "{l}");
        assert!(out.stderr.is_empty());
    }
}
