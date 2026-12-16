//! Cgroups (v2) de la session : arbre, consommation, plafonds, gel.
//!
//! La lecture est la même partout : `/sys/fs/cgroup`. Pour régler, il y a un
//! [`Moteur`] par système, car le noyau veut un seul rédacteur par cgroup :
//!
//! - **natif** (OpenRC, runit, s6…) : HyprPerf tient les cgroups de la
//!   session lui-même, voir [`crate::natif`] ;
//! - **systemd**, là où il tourne : l'arbre est à lui. On ne règle une unité
//!   que par son gestionnaire (`systemctl --user set-property`, `freeze`,
//!   `thaw`, `stop`) : il réécrirait nos valeurs au prochain rechargement, et
//!   ses propres états (gel, plafonds de `systemctl status`) seraient faux.
//!
//! Avec systemd, seul le sous-arbre délégué à la personne, `user@UID.service`, se règle
//! ainsi. La scope de la session (`session-N.scope`, où Hyprland lance tout)
//! appartient au gestionnaire système : elle se lit, elle ne se règle pas, et
//! le noyau interdit d'en sortir un processus vers `user@UID.service` sans
//! droits sur leur ancêtre commun. D'où les scopes par application posées
//! au lancement (lot 2, `design-plans/perfmon/CONCEPTION.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::natif;
use crate::psi::{self, Psi};

/// Racine du système de fichiers cgroup v2.
pub const RACINE: &str = "/sys/fs/cgroup";

pub(crate) fn uid() -> u32 {
    // SAFETY : getuid ne peut pas échouer.
    unsafe { libc::getuid() }
}

/// Qui tient les cgroups de la personne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moteur {
    Systemd,
    Natif,
}

/// Le moteur de ce poste, détecté une fois.
pub fn moteur() -> Moteur {
    static M: std::sync::OnceLock<Moteur> = std::sync::OnceLock::new();
    *M.get_or_init(|| {
        if Path::new("/run/systemd/system").is_dir() {
            Moteur::Systemd
        } else {
            Moteur::Natif
        }
    })
}

fn slice_systemd() -> String {
    format!("user.slice/user-{0}.slice", uid())
}

fn gestionnaire_systemd() -> String {
    format!("{}/user@{}.service", slice_systemd(), uid())
}

/// Tout ce qui est à la personne : `user.slice/user-UID.slice` avec systemd,
/// sa session sinon.
pub fn slice_utilisateur() -> String {
    match moteur() {
        Moteur::Systemd => slice_systemd(),
        Moteur::Natif => gestionnaire(),
    }
}

/// Sous-arbre délégué à la personne, où ses groupes se règlent :
/// `user.slice/user-UID.slice/user@UID.service` avec systemd, sa session
/// sinon (`1`). Avant l'activation des groupes, un chemin qui n'existe pas.
pub fn gestionnaire() -> String {
    match moteur() {
        Moteur::Systemd => gestionnaire_systemd(),
        Moteur::Natif => natif::base().unwrap_or_else(|| "hyprperf-inactif".into()),
    }
}

/// Les groupes de la personne existent-ils ? Sinon, toute la session vit dans
/// un seul cgroup : plafonds, gel et règles n'ont rien sur quoi agir. Sans
/// systemd, la réponse change à l'activation ([`natif::activer`]).
pub fn groupes_disponibles() -> bool {
    match moteur() {
        Moteur::Systemd => {
            static OUI: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *OUI.get_or_init(|| Path::new(RACINE).join(gestionnaire_systemd()).is_dir())
        }
        Moteur::Natif => natif::base().is_some(),
    }
}

/// La feuille qui tient la session (`session-N.scope` : Hyprland, le bureau).
/// Elle se lit ; la geler ou l'arrêter fermerait tout.
pub fn de_session(unite: &str) -> bool {
    unite.starts_with("session-") && unite.ends_with(".scope")
}

/// Se règle d'ici : sous `gestionnaire`, hors de la session.
pub fn reglable(chemin: &str, gestionnaire: &str) -> bool {
    chemin
        .strip_prefix(gestionnaire)
        .is_some_and(|r| r.starts_with('/'))
        && !de_session(chemin.rsplit('/').next().unwrap_or_default())
}

/// Plafonds en place sur un cgroup ; `None` : pas de plafond.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Plafonds {
    /// `cpu.max`, en cœurs (1.5 = un cœur et demi).
    pub cpu_max: Option<f32>,
    /// `cpu.weight` (1 … 10000, 100 par défaut).
    pub cpu_poids: Option<u32>,
    /// `memory.low` (protection), `memory.high` (freinage), `memory.max` (plafond dur), octets.
    pub mem_basse: Option<u64>,
    pub mem_haute: Option<u64>,
    pub mem_max: Option<u64>,
    /// `pids.max`.
    pub taches_max: Option<u64>,
}

/// Un cgroup de l'arbre.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Noeud {
    /// Chemin relatif à `/sys/fs/cgroup` (`user.slice/…/app.slice`).
    pub chemin: String,
    /// Profondeur sous la racine demandée (0 pour la racine).
    pub profondeur: usize,
    /// Processeur, % d'un cœur (somme du sous-arbre).
    pub cpu: f32,
    /// Mémoire (octets, sous-arbre).
    pub memoire: u64,
    /// Tâches (sous-arbre).
    pub taches: u64,
    pub plafonds: Plafonds,
    pub pression_cpu: Option<Psi>,
    pub pression_memoire: Option<Psi>,
    /// Gelé (`cgroup.events` : `frozen 1`).
    pub gele: bool,
    /// Se règle d'ici (voir [`reglable`]).
    pub reglable: bool,
    /// A des sous-groupes.
    pub enfants: bool,
}

impl Noeud {
    /// Nom de l'unité systemd (`app.slice`, `app-kitty-12.scope`), tel que
    /// `systemctl` l'attend (échappements `\x2d` compris).
    pub fn unite(&self) -> &str {
        self.chemin.rsplit('/').next().unwrap_or_default()
    }

    /// Nom à afficher : échappements systemd décodés (`\x2d` → `-`).
    pub fn nom(&self) -> String {
        desechapper(self.unite())
    }

    /// Genre d'unité : `slice`, `scope`, `service`…
    pub fn genre(&self) -> &str {
        self.unite().rsplit('.').next().unwrap_or_default()
    }
}

/// Décode les échappements `\xNN` des noms d'unités systemd.
pub fn desechapper(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && b.get(i + 1) == Some(&b'x')
            && let Some(h) = s.get(i + 2..i + 4)
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 4;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Consommations précédentes (µs de processeur par cgroup).
#[derive(Debug, Default)]
pub struct Sampler {
    prev: HashMap<String, u64>,
    at: Option<Instant>,
}

fn lire(dir: &Path, f: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(f)).ok()
}

fn nombre(dir: &Path, f: &str) -> Option<u64> {
    lire(dir, f)?.trim().parse().ok()
}

/// Valeur d'un fichier `memory.high`, `pids.max`… : « max » : pas de plafond.
fn plafond(dir: &Path, f: &str) -> Option<u64> {
    let s = lire(dir, f)?;
    let s = s.trim();
    if s == "max" { None } else { s.parse().ok() }
}

/// `cpu.max` : « quota période » (µs) ou « max période ».
pub fn lire_cpu_max(s: &str) -> Option<f32> {
    let mut it = s.split_whitespace();
    let quota = it.next()?;
    let periode: f32 = it.next()?.parse().ok()?;
    if quota == "max" || periode <= 0.0 {
        return None;
    }
    Some(quota.parse::<f32>().ok()? / periode)
}

/// `usage_usec` de `cpu.stat`.
pub fn lire_usage(s: &str) -> Option<u64> {
    s.lines()
        .find_map(|l| l.strip_prefix("usage_usec "))
        .and_then(|v| v.trim().parse().ok())
}

/// L'arbre des cgroups sous `racine` (chemin relatif à `/sys/fs/cgroup`),
/// à plat, en profondeur d'abord, les enfants par ordre alphabétique.
pub fn arbre(s: &mut Sampler, racine: &str) -> Vec<Noeud> {
    // systemd retire seul les scopes finies ; sans lui, c'est à nous.
    if moteur() == Moteur::Natif
        && let Some(b) = natif::base()
    {
        natif::menage(&b);
    }
    arbre_sous(s, Path::new(RACINE), racine, &gestionnaire())
}

/// Comme [`arbre`], sous un autre point de montage (essais).
pub fn arbre_sous(s: &mut Sampler, montage: &Path, racine: &str, gestionnaire: &str) -> Vec<Noeud> {
    let now = Instant::now();
    let dt =
        s.at.map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
    let mut out = Vec::new();
    let mut next = HashMap::new();
    let mut pile = vec![(racine.trim_matches('/').to_string(), 0usize)];
    while let Some((chemin, profondeur)) = pile.pop() {
        let dir = montage.join(&chemin);
        let mut enfants: Vec<String> = std::fs::read_dir(&dir)
            .map(|d| {
                d.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        enfants.sort();
        let usage = lire(&dir, "cpu.stat").and_then(|s| lire_usage(&s));
        let cpu = match (usage, s.prev.get(&chemin)) {
            (Some(u), Some(&u0)) if dt > 0.05 => {
                (u.saturating_sub(u0) as f64 / 1e6 / dt * 100.0) as f32
            }
            _ => 0.0,
        };
        if let Some(u) = usage {
            next.insert(chemin.clone(), u);
        }
        let gele =
            lire(&dir, "cgroup.events").is_some_and(|e| e.lines().any(|l| l.trim() == "frozen 1"));
        out.push(Noeud {
            reglable: reglable(&chemin, gestionnaire),
            cpu,
            memoire: nombre(&dir, "memory.current").unwrap_or(0),
            taches: nombre(&dir, "pids.current").unwrap_or(0),
            plafonds: Plafonds {
                cpu_max: lire(&dir, "cpu.max").and_then(|s| lire_cpu_max(&s)),
                cpu_poids: nombre(&dir, "cpu.weight").map(|w| w as u32),
                mem_basse: plafond(&dir, "memory.low").filter(|v| *v > 0),
                mem_haute: plafond(&dir, "memory.high"),
                mem_max: plafond(&dir, "memory.max"),
                taches_max: plafond(&dir, "pids.max"),
            },
            pression_cpu: psi::fichier(&dir.join("cpu.pressure")),
            pression_memoire: psi::fichier(&dir.join("memory.pressure")),
            gele,
            enfants: !enfants.is_empty(),
            profondeur,
            chemin: chemin.clone(),
        });
        // Pile : le premier enfant (alphabétique) sort d'abord.
        for e in enfants.into_iter().rev() {
            let c = if chemin.is_empty() {
                e
            } else {
                format!("{chemin}/{e}")
            };
            pile.push((c, profondeur + 1));
        }
    }
    s.prev = next;
    s.at = Some(now);
    out
}

/// Un réglage d'une unité, sous son nom de systemd.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Propriete {
    /// `CPUQuota`, en cœurs ; `None` : sans plafond.
    QuotaCpu(Option<f32>),
    /// `CPUWeight` (1 … 10000) ; `None` : défaut (100).
    PoidsCpu(Option<u32>),
    /// `MemoryLow` : mémoire protégée de la récupération.
    MemoireBasse(Option<u64>),
    /// `MemoryHigh` : au-delà, le noyau freine et récupère.
    MemoireHaute(Option<u64>),
    /// `MemoryMax` : plafond dur (le noyau tue au-delà).
    MemoireMax(Option<u64>),
    /// `TasksMax`.
    TachesMax(Option<u64>),
}

impl Propriete {
    /// Affectation systemd : `CPUQuota=150%`, `MemoryHigh=infinity`…
    pub fn systemd(&self) -> String {
        let taille = |v: &Option<u64>| v.map_or("infinity".to_string(), |v| v.to_string());
        match self {
            Propriete::QuotaCpu(c) => format!(
                "CPUQuota={}",
                c.map(|c| format!("{}%", (c * 100.0).round().max(1.0) as u32))
                    .unwrap_or_default()
            ),
            Propriete::PoidsCpu(w) => format!(
                "CPUWeight={}",
                w.map(|w| w.clamp(1, 10000).to_string()).unwrap_or_default()
            ),
            Propriete::MemoireBasse(v) => format!("MemoryLow={}", v.unwrap_or(0)),
            Propriete::MemoireHaute(v) => format!("MemoryHigh={}", taille(v)),
            Propriete::MemoireMax(v) => format!("MemoryMax={}", taille(v)),
            Propriete::TachesMax(v) => format!("TasksMax={}", taille(v)),
        }
    }
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("systemctl : {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("systemctl {} : {}", args.join(" "), out.status)
        } else {
            err
        })
    }
}

/// Propriétés que HyprPerf règle (noms de systemd, et de leurs fichiers de
/// dépôt `50-<nom>.conf`).
pub const PROPRIETES: [&str; 6] = [
    "CPUQuota",
    "CPUWeight",
    "MemoryLow",
    "MemoryHigh",
    "MemoryMax",
    "TasksMax",
];

/// Dossier des réglages gardés. Avec systemd, celui de `systemctl --user
/// set-property` (`~/.config/systemd/user.control`) ; ceux de `--runtime` vont
/// sous `$XDG_RUNTIME_DIR/systemd/user.control`, effacé au redémarrage. Sinon,
/// `~/.config/hyprperf/reglages`, aux mêmes noms et au même format.
pub fn dossier_reglages() -> Option<PathBuf> {
    Some(dossier_unites()?.with_file_name(match moteur() {
        Moteur::Systemd => "user.control",
        Moteur::Natif => "reglages",
    }))
}

/// Propriétés gardées après redémarrage pour `unite` (fichiers de dépôt
/// `50-<nom>.conf` du dossier des réglages gardés).
pub fn gardees(unite: &str) -> Vec<&'static str> {
    let Some(d) = dossier_reglages() else {
        return Vec::new();
    };
    gardees_sous(&d, unite)
}

fn gardees_sous(dossier: &Path, unite: &str) -> Vec<&'static str> {
    let d = dossier.join(format!("{unite}.d"));
    PROPRIETES
        .into_iter()
        .filter(|p| d.join(format!("50-{p}.conf")).is_file())
        .collect()
}

/// Unité transitoire (scope d'un programme, `systemd-run`) : systemd range
/// ses réglages sous `/run`, gardés ou non, et elle disparaît avec son
/// programme ; rien ne passe le redémarrage.
pub fn transitoire(unite: &str) -> bool {
    if unite.ends_with(".scope") {
        return true;
    }
    if moteur() == Moteur::Natif {
        return false;
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .is_some_and(|r| r.join("systemd/transient").join(unite).exists())
}

/// Retire les réglages gardés de `unite` : ils ne repasseront pas le
/// redémarrage ; les valeurs en place ne changent pas (pas de rechargement).
pub fn oublier(unite: &str) -> Result<(), String> {
    let Some(d) = dossier_reglages() else {
        return Ok(());
    };
    oublier_sous(&d, unite)
}

fn oublier_sous(dossier: &Path, unite: &str) -> Result<(), String> {
    let d = dossier.join(format!("{unite}.d"));
    for p in PROPRIETES {
        match std::fs::remove_file(d.join(format!("50-{p}.conf"))) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{} : {e}", d.display())),
        }
    }
    let _ = std::fs::remove_dir(&d);
    Ok(())
}

/// Garde des réglages de `unite` : ils reviendront au redémarrage.
fn garder_sous(dossier: &Path, unite: &str, proprietes: &[Propriete]) -> Result<(), String> {
    let d = dossier.join(format!("{unite}.d"));
    let err = |e: std::io::Error| format!("{} : {e}", d.display());
    std::fs::create_dir_all(&d).map_err(err)?;
    for p in proprietes {
        let ligne = p.systemd();
        let nom = ligne.split('=').next().unwrap_or_default();
        std::fs::write(
            d.join(format!("50-{nom}.conf")),
            format!("[Slice]\n{ligne}\n"),
        )
        .map_err(err)?;
    }
    Ok(())
}

/// Pose un réglage pour cette session, sans toucher à ceux que la personne
/// garde (gestes automatiques du démon hyprdesk).
pub fn poser(unite: &str, propriete: Propriete) -> Result<(), String> {
    match moteur() {
        Moteur::Natif => natif::regler(unite, &[propriete]),
        Moteur::Systemd => systemctl(&[
            "set-property",
            "--runtime",
            "--",
            unite,
            &propriete.systemd(),
        ]),
    }
}

/// Règle une unité de la personne. `garder` : réglage gardé après
/// redémarrage (fichier de dépôt sous [`dossier_reglages`]) ; sinon pour cette session seulement
/// (`--runtime`), et les réglages gardés de l'unité sont retirés d'abord —
/// sans quoi ils reprendraient la main au prochain rechargement de systemd,
/// car ils passent avant ceux de la session.
pub fn regler(unite: &str, proprietes: &[Propriete], garder: bool) -> Result<(), String> {
    if !garder && !transitoire(unite) {
        oublier(unite)?;
    }
    if proprietes.is_empty() {
        return Ok(());
    }
    if moteur() == Moteur::Natif {
        natif::regler(unite, proprietes)?;
        if garder && !transitoire(unite) {
            let d = dossier_reglages().ok_or("HOME inconnu")?;
            garder_sous(&d, unite, proprietes)?;
        }
        return Ok(());
    }
    let props: Vec<String> = proprietes.iter().map(Propriete::systemd).collect();
    let mut args = vec!["set-property"];
    if !garder {
        args.push("--runtime");
    }
    args.push("--");
    args.push(unite);
    args.extend(props.iter().map(String::as_str));
    systemctl(&args)
}

/// Gèle (`true`) ou dégèle une unité : ses processus sont mis en pause par
/// le noyau, sans signal, et repartent tels quels.
pub fn geler(unite: &str, gel: bool) -> Result<(), String> {
    match moteur() {
        Moteur::Natif => natif::geler(unite, gel),
        Moteur::Systemd => systemctl(&[if gel { "freeze" } else { "thaw" }, "--", unite]),
    }
}

/// Arrête une unité (scope ou service) : tous ses processus.
pub fn arreter(unite: &str) -> Result<(), String> {
    match moteur() {
        Moteur::Natif => natif::arreter(unite),
        Moteur::Systemd => systemctl(&["stop", "--", unite]),
    }
}

/// Groupes préréglés (slices posées par HyprPerf).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prereglage {
    /// Indexeurs, synchronisations, sauvegardes : passent après tout.
    ArrierePlan,
    /// Agents, IDE lourds : la moitié de la machine au plus.
    Plafonne,
    /// Ce qui doit rester fluide.
    Interactif,
    /// cargo, make : tous les cœurs sauf deux, en priorité basse.
    Compilation,
}

impl Prereglage {
    pub const TOUS: [Prereglage; 4] = [
        Prereglage::ArrierePlan,
        Prereglage::Plafonne,
        Prereglage::Interactif,
        Prereglage::Compilation,
    ];

    /// Identifiant stable (fichiers, ligne de commande).
    pub fn id(self) -> &'static str {
        match self {
            Prereglage::ArrierePlan => "background",
            Prereglage::Plafonne => "capped",
            Prereglage::Interactif => "interactive",
            Prereglage::Compilation => "build",
        }
    }

    /// Propriétés pour ce poste (`coeurs` logiques, `memoire` totale en octets).
    pub fn proprietes(self, coeurs: usize, memoire: u64) -> Vec<Propriete> {
        let part = |p: u64| Some(memoire / 100 * p);
        let c = coeurs.max(1) as f32;
        match self {
            Prereglage::ArrierePlan => vec![
                Propriete::PoidsCpu(Some(20)),
                Propriete::MemoireHaute(part(25)),
            ],
            Prereglage::Plafonne => vec![
                Propriete::QuotaCpu(Some((c / 2.0).max(1.0))),
                Propriete::PoidsCpu(Some(50)),
                Propriete::MemoireHaute(part(40)),
                Propriete::MemoireMax(part(60)),
            ],
            Prereglage::Interactif => vec![
                Propriete::PoidsCpu(Some(200)),
                Propriete::MemoireBasse(Some(1 << 30)),
            ],
            Prereglage::Compilation => vec![
                Propriete::QuotaCpu(Some((c - 2.0).max(1.0))),
                Propriete::PoidsCpu(Some(30)),
                Propriete::TachesMax(Some(4096)),
            ],
        }
    }
}

/// Nom d'unité d'un groupe de HyprPerf : `hyprperf-<nom>.slice`, nom réduit
/// aux minuscules, chiffres et tirets (`-` est le séparateur de hiérarchie
/// des slices : il est remplacé par `_`).
pub fn unite_groupe(nom: &str) -> Option<String> {
    let slug: String = nom
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let slug = slug.trim_matches('_');
    (!slug.is_empty()).then(|| format!("hyprperf_{slug}.slice"))
}

/// Dossier des groupes de la personne : `~/.config/systemd/user`, ou
/// `~/.config/hyprperf/groupes` sans systemd. Le format est le même.
pub fn dossier_unites() -> Option<PathBuf> {
    if moteur() == Moteur::Natif {
        return Some(crate::regles::dossier()?.join("groupes"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("systemd/user"))
}

/// Contenu du fichier de slice d'un groupe.
pub fn fichier_groupe(nom: &str, p: Prereglage, coeurs: usize, memoire: u64) -> String {
    let mut s = format!(
        "# Posé par HyprPerf (hyprdesk-perfmon), préréglage « {} ».\n\
         # Lancer un programme dedans : hyprperf run <cette unité> -- <commande>\n\
         [Unit]\nDescription=HyprPerf — {}\n\n[Slice]\n",
        p.id(),
        nom.trim()
    );
    for prop in p.proprietes(coeurs, memoire) {
        s.push_str(&prop.systemd());
        s.push('\n');
    }
    s
}

/// Crée un groupe (slice) depuis un préréglage, le charge et le démarre.
/// Rend le nom de l'unité.
pub fn creer_groupe(nom: &str, p: Prereglage, memoire: u64) -> Result<String, String> {
    let unite = unite_groupe(nom).ok_or_else(|| "nom vide".to_string())?;
    poser_slice(&unite, &fichier_groupe(nom, p, crate::coeurs(), memoire))
}

/// Contenu d'un fichier de slice : description, commentaires (une ligne
/// chacun) et propriétés.
pub fn fichier_slice(
    description: &str,
    commentaires: &[String],
    proprietes: &[Propriete],
) -> String {
    let mut s = String::new();
    for c in commentaires {
        for l in c.lines() {
            s.push_str("# ");
            s.push_str(l);
            s.push('\n');
        }
    }
    // Une description sur une ligne (systemd n'en lit qu'une).
    let description: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    s.push_str(&format!("[Unit]\nDescription={description}\n\n[Slice]\n"));
    for p in proprietes {
        s.push_str(&p.systemd());
        s.push('\n');
    }
    s
}

/// Écrit `<unite>` dans [`dossier_unites`] (jamais par-dessus un fichier
/// existant) et crée le groupe. Rend le nom de l'unité.
pub fn poser_slice(unite: &str, contenu: &str) -> Result<String, String> {
    if !unite.ends_with(".slice") || unite.contains('/') {
        return Err(format!("nom d'unité refusé : {unite}"));
    }
    let dossier = dossier_unites().ok_or_else(|| "HOME inconnu".to_string())?;
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    let chemin = dossier.join(unite);
    if chemin.exists() {
        return Err(format!("{} existe déjà", chemin.display()));
    }
    std::fs::write(&chemin, contenu).map_err(|e| e.to_string())?;
    match moteur() {
        // Sans groupe, son fichier ne doit pas rester.
        Moteur::Natif => natif::creer(unite, contenu).inspect_err(|_| {
            let _ = std::fs::remove_file(&chemin);
        })?,
        Moteur::Systemd => {
            systemctl(&["daemon-reload"])?;
            systemctl(&["start", "--", unite])?;
        }
    }
    Ok(unite.to_string())
}

/// Contrôleurs délégués à la personne (`cpu memory pids` en général avec
/// systemd : pas `io`, d'où l'absence d'`IOWeight` dans les groupes).
pub fn controleurs() -> Vec<String> {
    std::fs::read_to_string(
        Path::new(RACINE)
            .join(gestionnaire())
            .join("cgroup.subtree_control"),
    )
    .map(|s| s.split_whitespace().map(str::to_string).collect())
    .unwrap_or_default()
}

/// Devient `commande`, dans une scope neuve du groupe `slice` (`hyprperf
/// run`). Ne rend la main que sur une erreur. Sans groupe où entrer, le
/// programme part quand même, là où l'on est.
pub fn lancer_dans(slice: &str, commande: &[String]) -> String {
    use std::os::unix::process::CommandExt;
    let mut a = commande.to_vec();
    match moteur() {
        Moteur::Systemd if groupes_disponibles() => a = commande_scope(slice, None, commande),
        Moteur::Systemd => eprintln!("hyprperf run : pas de groupes ici, lancé sans"),
        Moteur::Natif => {
            let nom = crate::regles::nom_scope(&commande[0], std::process::id() as u64);
            if let Err(e) = natif::entrer(slice, &nom) {
                eprintln!("hyprperf run : {e}, lancé sans groupe");
            }
        }
    }
    let e = Command::new(&a[0]).args(&a[1..]).exec();
    format!("{} : {e}", a[0])
}

/// Arguments de `systemd-run` pour lancer `commande` dans une scope de la
/// slice `groupe` (règles d'affectation, `hyprperf run`).
fn commande_scope(groupe: &str, unite: Option<&str>, commande: &[String]) -> Vec<String> {
    let mut a = vec![
        "systemd-run".to_string(),
        "--user".into(),
        "--scope".into(),
        "--quiet".into(),
        "--collect".into(),
        format!("--slice={groupe}"),
    ];
    if let Some(u) = unite {
        a.push(format!("--unit={u}"));
    }
    a.push("--".into());
    a.extend(commande.iter().cloned());
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_d_unites() {
        assert_eq!(
            desechapper(r"app-dbus\x2d:1.30\x2dorg.a11y.atspi.Registry.slice"),
            "app-dbus-:1.30-org.a11y.atspi.Registry.slice"
        );
        let n = Noeud {
            chemin: "user.slice/user-1000.slice/user@1000.service/app.slice/app-kitty-1.scope"
                .into(),
            ..Default::default()
        };
        assert_eq!(n.unite(), "app-kitty-1.scope");
        assert_eq!(n.genre(), "scope");
        assert_eq!(
            unite_groupe("Agents IA").as_deref(),
            Some("hyprperf_agents_ia.slice")
        );
        assert_eq!(unite_groupe(" -- "), None);
    }

    #[test]
    fn fichiers_lus() {
        assert_eq!(lire_cpu_max("150000 100000\n"), Some(1.5));
        assert_eq!(lire_cpu_max("max 100000\n"), None);
        assert_eq!(lire_usage("usage_usec 1234\nuser_usec 1\n"), Some(1234));
    }

    #[test]
    fn proprietes_systemd() {
        assert_eq!(Propriete::QuotaCpu(Some(1.5)).systemd(), "CPUQuota=150%");
        assert_eq!(Propriete::QuotaCpu(None).systemd(), "CPUQuota=");
        assert_eq!(Propriete::PoidsCpu(Some(0)).systemd(), "CPUWeight=1");
        assert_eq!(
            Propriete::MemoireHaute(None).systemd(),
            "MemoryHigh=infinity"
        );
        assert_eq!(
            Propriete::MemoireMax(Some(1024)).systemd(),
            "MemoryMax=1024"
        );
        let f = fichier_groupe("Agents", Prereglage::Plafonne, 20, 100 << 30);
        assert!(f.contains("CPUQuota=1000%"), "{f}");
        assert!(f.contains("[Slice]"));
        let c = commande_scope("hyprperf_agents.slice", None, &["claude".into()]);
        assert_eq!(c[5], "--slice=hyprperf_agents.slice");
        assert_eq!(c.last().map(String::as_str), Some("claude"));
    }

    #[test]
    fn arbre_d_essai() {
        let t = std::env::temp_dir().join(format!("hyprperf-cg-{}", std::process::id()));
        let g = gestionnaire_systemd();
        let app = t.join(&g).join("app.slice");
        std::fs::create_dir_all(app.join("b.scope")).unwrap();
        std::fs::create_dir_all(app.join("a.scope")).unwrap();
        std::fs::write(app.join("cpu.max"), "200000 100000\n").unwrap();
        std::fs::write(app.join("memory.high"), "max\n").unwrap();
        std::fs::write(app.join("cgroup.events"), "populated 1\nfrozen 1\n").unwrap();
        let mut s = Sampler::default();
        let a = arbre_sous(&mut s, &t, &g, &g);
        let _ = std::fs::remove_dir_all(&t);
        let noms: Vec<_> = a
            .iter()
            .map(|n| (n.unite().to_string(), n.profondeur))
            .collect();
        assert_eq!(noms[1], ("app.slice".into(), 1));
        assert_eq!(noms[2], ("a.scope".into(), 2));
        assert_eq!(noms[3], ("b.scope".into(), 2));
        assert!(!a[0].reglable && a[1].reglable);
        assert_eq!(a[1].plafonds.cpu_max, Some(2.0));
        assert_eq!(a[1].plafonds.mem_haute, None);
        assert!(a[1].gele && a[1].enfants && !a[2].enfants);
    }

    #[test]
    fn reglages_gardes_lus_et_oublies() {
        let racine = std::env::temp_dir().join(format!("hyprperf-garde-{}", std::process::id()));
        let d = racine.join("essai.slice.d");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("50-CPUQuota.conf"), "[Slice]\nCPUQuota=150%\n").unwrap();
        std::fs::write(d.join("50-TasksMax.conf"), "[Slice]\nTasksMax=512\n").unwrap();
        // Un fichier qui n'est pas de HyprPerf reste.
        std::fs::write(d.join("10-perso.conf"), "[Slice]\n").unwrap();
        assert_eq!(
            gardees_sous(&racine, "essai.slice"),
            ["CPUQuota", "TasksMax"]
        );
        assert!(gardees_sous(&racine, "autre.slice").is_empty());
        oublier_sous(&racine, "essai.slice").unwrap();
        assert!(gardees_sous(&racine, "essai.slice").is_empty());
        assert!(d.join("10-perso.conf").is_file());
        oublier_sous(&racine, "absente.slice").unwrap();
        assert!(transitoire("app-kitty-12.scope"));

        // Ce que le moteur natif garde se relit, et s'oublie pareil.
        let p = [
            Propriete::QuotaCpu(Some(2.0)),
            Propriete::MemoireHaute(None),
        ];
        garder_sous(&racine, "g.slice", &p).unwrap();
        assert_eq!(gardees_sous(&racine, "g.slice"), ["CPUQuota", "MemoryHigh"]);
        let s = std::fs::read_to_string(racine.join("g.slice.d/50-CPUQuota.conf")).unwrap();
        assert_eq!(natif::lire_proprietes(&s), p[..1]);
        std::fs::remove_dir_all(&racine).unwrap();
    }

    #[test]
    fn la_session_ne_se_regle_pas() {
        assert!(reglable("1/app.slice/app-x-1.scope", "1"));
        assert!(reglable("1/hyprperf_x.slice", "1"));
        assert!(!reglable("1/session-1.scope", "1"));
        assert!(!reglable("1", "1"));
        // Une autre session au nom voisin.
        assert!(!reglable("12/app.slice", "1"));
    }
}
