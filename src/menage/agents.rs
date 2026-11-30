//! Ménage des agents de code (MLG-478) : Claude Code, Codex et Zcode
//! gardent leurs anciennes versions, leurs conversations, des fichiers de
//! session et des journaux — plusieurs Go à la longue.
//!
//! Chaque part se décrit par une règle (où, quoi, à partir de quel âge) ;
//! le relevé pèse ce que la règle retirerait, le geste la réapplique au
//! moment du clic (rien d'une liste périmée). Ce qui tient les réglages,
//! la mémoire des projets, les bases et les compétences n'est jamais
//! visé : seulement ce que l'outil refait (versions), ce qui a vieilli
//! (conversations, journaux) et ce qu'une session finie a laissé.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Un agent de code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Agent {
    ClaudeCode,
    Codex,
    Zcode,
}

pub const AGENTS: [Agent; 3] = [Agent::ClaudeCode, Agent::Codex, Agent::Zcode];

impl Agent {
    pub fn nom(self) -> &'static str {
        match self {
            Agent::ClaudeCode => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Zcode => "Zcode",
        }
    }
}

/// Ce qui se reprend chez un agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Versions installées, hors celle en service et celles des processus
    /// en route.
    Versions,
    /// Conversations plus vieilles que [`CONVERSATIONS_JOURS`].
    Conversations,
    /// Fichiers des sessions inactives depuis [`TEMPORAIRES_JOURS`].
    Temporaires,
    /// Journaux plus vieux que [`JOURNAUX_JOURS`].
    Journaux,
}

/// Âge d'une conversation retirée (jours) : la durée que Claude Code garde
/// lui-même par défaut (`cleanupPeriodDays`).
pub const CONVERSATIONS_JOURS: u64 = 30;
/// Âge d'une session finie dont les fichiers temporaires partent.
pub const TEMPORAIRES_JOURS: u64 = 2;
/// Âge d'un journal retiré.
pub const JOURNAUX_JOURS: u64 = 7;

const JOUR: u64 = 86_400;

/// Les dossiers d'un agent, résolus une fois (variables d'environnement
/// comprises) ; les tests en fabriquent sous un dossier jetable.
#[derive(Debug, Clone)]
pub struct Racines {
    pub home: PathBuf,
    /// `$CLAUDE_CONFIG_DIR`, sinon `~/.claude`.
    pub claude: PathBuf,
    /// `$XDG_DATA_HOME/claude/versions`.
    pub claude_versions: PathBuf,
    /// Le lanceur `claude` (lien vers la version en service).
    pub claude_lanceur: PathBuf,
    /// `/tmp/claude-<uid>` : dossiers de travail des sessions.
    pub claude_tmp: PathBuf,
    /// `$CODEX_HOME`, sinon `~/.codex`.
    pub codex: PathBuf,
    pub zcode: PathBuf,
    /// Racines des chemins tenus par un processus en route (`/proc`).
    pub proc: PathBuf,
}

impl Racines {
    pub fn du_poste() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let env = |k: &str| {
            std::env::var_os(k)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let data = env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let uid = unsafe { libc::getuid() };
        Self {
            claude: env("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            claude_versions: data.join("claude/versions"),
            claude_lanceur: home.join(".local/bin/claude"),
            claude_tmp: std::env::temp_dir().join(format!("claude-{uid}")),
            codex: env("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            zcode: home.join(".zcode"),
            proc: PathBuf::from("/proc"),
            home,
        }
    }

    /// L'agent est-il installé (ses dossiers existent) ?
    pub fn présent(&self, a: Agent) -> bool {
        match a {
            Agent::ClaudeCode => self.claude.is_dir() || self.claude_versions.is_dir(),
            Agent::Codex => self.codex.is_dir(),
            Agent::Zcode => self.zcode.is_dir(),
        }
    }
}

/// Les parts proposées pour un agent.
pub fn parts(a: Agent) -> &'static [Part] {
    match a {
        Agent::ClaudeCode => &[Part::Versions, Part::Conversations, Part::Temporaires],
        Agent::Codex => &[Part::Versions, Part::Conversations],
        Agent::Zcode => &[Part::Versions, Part::Journaux],
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(p).and_then(|m| m.modified()).ok()
}

/// La plus récente des dates de `p` et de ses entrées jusqu'à
/// `profondeur` niveaux (sans suivre de lien) : un dossier dont un fichier
/// vient de changer n'est pas vieux.
fn récent(p: &Path, profondeur: u32) -> Option<SystemTime> {
    let mut t = mtime(p)?;
    if profondeur > 0
        && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
        && let Ok(rd) = std::fs::read_dir(p)
    {
        for e in rd.flatten() {
            if let Some(u) = récent(&e.path(), profondeur - 1) {
                t = t.max(u);
            }
        }
    }
    Some(t)
}

fn plus_vieux(p: &Path, profondeur: u32, maintenant: SystemTime, jours: u64) -> bool {
    récent(p, profondeur).is_some_and(|t| {
        maintenant
            .duration_since(t)
            .is_ok_and(|d| d >= Duration::from_secs(jours * JOUR))
    })
}

/// Un nom de session : un UUID (8-4-4-4-12 hexadécimaux) en tête.
fn uuid_en_tête(nom: &str) -> Option<&str> {
    let u = nom.get(..36)?;
    let ok = u.char_indices().all(|(i, c)| match i {
        8 | 13 | 18 | 23 => c == '-',
        _ => c.is_ascii_hexdigit(),
    });
    ok.then_some(u)
}

fn entrées(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn nom(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Les noms des entrées directes de `racine` que tient un processus en
/// route : son exécutable ou un argument de sa ligne de commande y mène.
fn en_service(proc: &Path, racine: &Path) -> HashSet<OsString> {
    let mut tenus = HashSet::new();
    let racine = racine
        .canonicalize()
        .unwrap_or_else(|_| racine.to_path_buf());
    let mut garder = |p: &Path| {
        if let Ok(r) = p.strip_prefix(&racine)
            && let Some(c) = r.components().next()
        {
            tenus.insert(c.as_os_str().to_os_string());
        }
    };
    for pid in entrées(proc) {
        if !nom(&pid).bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(exe) = std::fs::read_link(pid.join("exe")) {
            garder(&exe);
        }
        if let Ok(cmd) = std::fs::read(pid.join("cmdline")) {
            for arg in cmd.split(|b| *b == 0).filter(|a| a.first() == Some(&b'/')) {
                use std::os::unix::ffi::OsStrExt;
                garder(Path::new(std::ffi::OsStr::from_bytes(arg)));
            }
        }
    }
    tenus
}

/// Versions de `releases` à retirer : toutes sauf `garder` et celles d'un
/// processus en route ; sans version en service connue, la plus récente
/// reste.
fn versions_hors(releases: &Path, garder: Option<OsString>, proc: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = entrées(releases)
        .into_iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        .collect();
    if v.len() < 2 {
        return Vec::new();
    }
    let garder = garder.or_else(|| {
        v.iter()
            .max_by_key(|p| mtime(p))
            .and_then(|p| p.file_name().map(|n| n.to_os_string()))
    });
    let tenus = en_service(proc, releases);
    v.retain(|p| {
        let n = p.file_name().map(|n| n.to_os_string());
        n != garder && !n.is_some_and(|n| tenus.contains(&n))
    });
    v
}

/// La version qu'un lien `current` (ou le lanceur) désigne sous `releases`.
fn désignée(lien: &Path, releases: &Path) -> Option<OsString> {
    let cible = lien.canonicalize().ok()?;
    let releases = releases.canonicalize().ok()?;
    cible
        .strip_prefix(&releases)
        .ok()?
        .components()
        .next()
        .map(|c| c.as_os_str().to_os_string())
}

/// Ce que la règle (`a`, `p`) retirerait aujourd'hui.
pub fn cibles(r: &Racines, a: Agent, p: Part, maintenant: SystemTime) -> Vec<PathBuf> {
    let mut out = Vec::new();
    match (a, p) {
        (Agent::ClaudeCode, Part::Versions) => {
            let garder = désignée(&r.claude_lanceur, &r.claude_versions);
            out = versions_hors(&r.claude_versions, garder, &r.proc);
        }
        (Agent::ClaudeCode, Part::Conversations) => {
            // projets/<projet>/<uuid>.jsonl (+ .stopoffset) et <uuid>/ :
            // retirés ensemble quand tout a vieilli ; `memory/` et le reste
            // ne portent pas d'UUID, jamais visés
            for projet in entrées(&r.claude.join("projects")) {
                let mut sessions: std::collections::HashMap<String, Vec<PathBuf>> =
                    Default::default();
                for e in entrées(&projet) {
                    if let Some(u) = uuid_en_tête(&nom(&e)) {
                        sessions.entry(u.to_string()).or_default().push(e);
                    }
                }
                for (_, ens) in sessions {
                    if ens
                        .iter()
                        .all(|e| plus_vieux(e, 2, maintenant, CONVERSATIONS_JOURS))
                    {
                        out.extend(ens);
                    }
                }
            }
            // points de reprise des fichiers (file-history/<uuid>)
            for e in entrées(&r.claude.join("file-history")) {
                if uuid_en_tête(&nom(&e)).is_some()
                    && plus_vieux(&e, 1, maintenant, CONVERSATIONS_JOURS)
                {
                    out.push(e);
                }
            }
        }
        (Agent::ClaudeCode, Part::Temporaires) => {
            // /tmp/claude-<uid>/<projet>/<session> ; à la racine, les
            // fichiers isolés
            for e in entrées(&r.claude_tmp) {
                let projet = nom(&e).starts_with('-')
                    && std::fs::symlink_metadata(&e).is_ok_and(|m| m.is_dir());
                if projet {
                    for s in entrées(&e) {
                        if plus_vieux(&s, 2, maintenant, TEMPORAIRES_JOURS) {
                            out.push(s);
                        }
                    }
                } else if plus_vieux(&e, 2, maintenant, TEMPORAIRES_JOURS) {
                    out.push(e);
                }
            }
        }
        (Agent::Codex, Part::Versions) => {
            for pkg in entrées(&r.codex.join("packages")) {
                let releases = pkg.join("releases");
                let garder = désignée(&pkg.join("current"), &releases);
                out.extend(versions_hors(&releases, garder, &r.proc));
            }
        }
        (Agent::Codex, Part::Conversations) => {
            for base in ["sessions", "archived_sessions"] {
                fichiers_vieux(
                    &r.codex.join(base),
                    4,
                    &|n| n.ends_with(".jsonl"),
                    maintenant,
                    CONVERSATIONS_JOURS,
                    &mut out,
                );
            }
        }
        (Agent::Zcode, Part::Versions) => {
            let releases = r.zcode.join("server/releases");
            let garder = std::fs::read_to_string(r.zcode.join("server/current.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| v["releaseId"].as_str().map(OsString::from));
            out = versions_hors(&releases, garder, &r.proc);
        }
        (Agent::Zcode, Part::Journaux) => {
            fichiers_vieux(
                &r.zcode.join("cli/log"),
                1,
                &|n| n.ends_with(".jsonl") || n.ends_with(".log"),
                maintenant,
                JOURNAUX_JOURS,
                &mut out,
            );
            fichiers_vieux(
                &r.zcode.join("cli/rollout"),
                1,
                &|n| n.starts_with("model-io-") && n.ends_with(".jsonl"),
                maintenant,
                JOURNAUX_JOURS,
                &mut out,
            );
        }
        _ => {}
    }
    out.sort();
    out
}

/// Les fichiers de `d` (jusqu'à `profondeur` niveaux) que `garder` retient
/// et qui ont vieilli de `jours`.
fn fichiers_vieux(
    d: &Path,
    profondeur: u32,
    filtre: &dyn Fn(&str) -> bool,
    maintenant: SystemTime,
    jours: u64,
    out: &mut Vec<PathBuf>,
) {
    for e in entrées(d) {
        let Ok(m) = std::fs::symlink_metadata(&e) else {
            continue;
        };
        if m.is_dir() {
            if profondeur > 1 {
                fichiers_vieux(&e, profondeur - 1, filtre, maintenant, jours, out);
            }
        } else if m.is_file() && filtre(&nom(&e)) && plus_vieux(&e, 0, maintenant, jours) {
            out.push(e);
        }
    }
}

/// Poids de `p` (taille apparente, sans suivre de lien).
pub fn poids(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return 0;
    };
    if !m.is_dir() {
        return m.len();
    }
    entrées(p).iter().map(|e| poids(e)).sum()
}

/// La racine sous laquelle une cible de l'agent doit se trouver.
fn racines_de(r: &Racines, a: Agent) -> Vec<&Path> {
    match a {
        Agent::ClaudeCode => vec![&r.claude, &r.claude_versions, &r.claude_tmp],
        Agent::Codex => vec![&r.codex],
        Agent::Zcode => vec![&r.zcode],
    }
}

/// Applique la règle : retire ce qu'elle vise au moment du clic. Renvoie
/// (entrées retirées, octets repris).
pub fn appliquer(r: &Racines, a: Agent, p: Part) -> Result<(usize, u64), String> {
    let racines = racines_de(r, a);
    let mut n = 0;
    let mut octets = 0;
    let mut erreurs = Vec::new();
    for c in cibles(r, a, p, SystemTime::now()) {
        // garde-fou : jamais hors des dossiers de l'agent
        if !racines.iter().any(|base| c.starts_with(base) && c != *base) {
            continue;
        }
        let poids = poids(&c);
        let fait = match std::fs::symlink_metadata(&c) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&c),
            Ok(_) => std::fs::remove_file(&c),
            Err(e) => Err(e),
        };
        match fait {
            Ok(()) => {
                n += 1;
                octets += poids;
            }
            Err(e) => erreurs.push(format!("{} : {e}", c.display())),
        }
    }
    // les jours de Codex vidés ne laissent pas de dossiers vides
    if (a, p) == (Agent::Codex, Part::Conversations) {
        for base in ["sessions", "archived_sessions"] {
            retirer_vides(&r.codex.join(base));
        }
    }
    match erreurs.first() {
        Some(e) if n == 0 => Err(e.clone()),
        _ => Ok((n, octets)),
    }
}

/// Retire les dossiers vides sous `d` (sans `d`).
fn retirer_vides(d: &Path) {
    for e in entrées(d) {
        if std::fs::symlink_metadata(&e).is_ok_and(|m| m.is_dir()) {
            retirer_vides(&e);
            let _ = std::fs::remove_dir(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jetable(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hyprdesk-agents-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn racines(d: &Path) -> Racines {
        Racines {
            home: d.to_path_buf(),
            claude: d.join(".claude"),
            claude_versions: d.join("share/claude/versions"),
            claude_lanceur: d.join("bin/claude"),
            claude_tmp: d.join("tmp/claude-1000"),
            codex: d.join(".codex"),
            zcode: d.join(".zcode"),
            proc: d.join("proc"),
        }
    }

    fn écrire(p: &Path, octets: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'x'; octets]).unwrap();
    }

    /// Recule la date de `p` (et de son contenu) de `jours`.
    fn vieillir(p: &Path, jours: u64) {
        let t = SystemTime::now() - Duration::from_secs(jours * JOUR);
        if p.is_dir() {
            for e in entrées(p) {
                vieillir(&e, jours);
            }
        }
        let f = std::fs::File::options()
            .read(true)
            .open(p)
            .or_else(|_| std::fs::File::open(p))
            .unwrap();
        f.set_modified(t).unwrap();
    }

    const U1: &str = "0628f309-9129-4be3-810b-4661277af4cd";
    const U2: &str = "06692b2c-af1f-414b-bc38-9c7fb5713511";

    #[test]
    fn uuid_reconnu() {
        assert_eq!(uuid_en_tête(&format!("{U1}.jsonl")), Some(U1));
        assert_eq!(uuid_en_tête(U1), Some(U1));
        assert_eq!(uuid_en_tête("memory"), None);
        assert_eq!(uuid_en_tête("0628f309-9129-4be3-810b-4661277af4cZ"), None);
    }

    #[test]
    fn claude_versions_gardent_la_courante() {
        let d = jetable("cv");
        let r = racines(&d);
        for v in ["2.1.330", "2.1.331", "2.1.332"] {
            écrire(&r.claude_versions.join(v).join("claude"), 10);
        }
        std::fs::create_dir_all(r.claude_lanceur.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(r.claude_versions.join("2.1.331"), &r.claude_lanceur).unwrap();
        // un processus en route sur 2.1.330 : gardée aussi
        std::fs::create_dir_all(r.proc.join("42")).unwrap();
        std::os::unix::fs::symlink(
            r.claude_versions.join("2.1.330/claude"),
            r.proc.join("42/exe"),
        )
        .unwrap();
        let c = cibles(&r, Agent::ClaudeCode, Part::Versions, SystemTime::now());
        assert_eq!(c, vec![r.claude_versions.join("2.1.332")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn claude_conversations_vieilles_seulement_et_jamais_la_memoire() {
        let d = jetable("cc");
        let r = racines(&d);
        let projet = r.claude.join("projects/-home-u-p");
        écrire(&projet.join(format!("{U1}.jsonl")), 100);
        écrire(&projet.join(format!("{U1}.jsonl.stopoffset")), 1);
        écrire(&projet.join(U1).join("tool-results/a.txt"), 5);
        écrire(&projet.join(format!("{U2}.jsonl")), 100);
        écrire(&projet.join("memory/MEMORY.md"), 10);
        for p in [
            projet.join(format!("{U1}.jsonl")),
            projet.join(format!("{U1}.jsonl.stopoffset")),
            projet.join(U1),
            projet.join("memory"),
        ] {
            vieillir(&p, 40);
        }
        let c = cibles(
            &r,
            Agent::ClaudeCode,
            Part::Conversations,
            SystemTime::now(),
        );
        assert_eq!(c.len(), 3, "{c:?}");
        assert!(c.iter().all(|p| nom(p).starts_with(U1)));
        let (n, octets) = appliquer(&r, Agent::ClaudeCode, Part::Conversations).unwrap();
        assert_eq!((n, octets), (3, 106));
        assert!(projet.join("memory/MEMORY.md").exists());
        assert!(projet.join(format!("{U2}.jsonl")).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn claude_temporaires_des_sessions_inactives() {
        let d = jetable("ct");
        let r = racines(&d);
        let vieille = r.claude_tmp.join("-home-u-p").join(U1);
        let active = r.claude_tmp.join("-home-u-p").join(U2);
        écrire(&vieille.join("tasks/x.output"), 7);
        écrire(&active.join("tasks/y.output"), 7);
        écrire(&r.claude_tmp.join("bash-edit-diff"), 3);
        vieillir(&vieille, 3);
        vieillir(&active, 3);
        // un fichier récent dans la session active la garde
        écrire(&active.join("scratchpad/note"), 1);
        vieillir(&r.claude_tmp.join("bash-edit-diff"), 3);
        let c = cibles(&r, Agent::ClaudeCode, Part::Temporaires, SystemTime::now());
        // tri par chemin : « -home-… » avant « bash-… »
        assert_eq!(c, vec![vieille, r.claude_tmp.join("bash-edit-diff")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn codex_versions_et_conversations() {
        let d = jetable("cx");
        let r = racines(&d);
        let rel = r.codex.join("packages/standalone/releases");
        écrire(&rel.join("0.171.0/codex"), 10);
        écrire(&rel.join("0.172.0/codex"), 10);
        std::os::unix::fs::symlink(
            rel.join("0.172.0"),
            r.codex.join("packages/standalone/current"),
        )
        .unwrap();
        let c = cibles(&r, Agent::Codex, Part::Versions, SystemTime::now());
        assert_eq!(c, vec![rel.join("0.171.0")]);
        let vieux = r.codex.join("sessions/2026/01/05/rollout-a.jsonl");
        let neuf = r.codex.join("sessions/2026/11/30/rollout-b.jsonl");
        écrire(&vieux, 50);
        écrire(&neuf, 50);
        vieillir(&vieux, 90);
        let c = cibles(&r, Agent::Codex, Part::Conversations, SystemTime::now());
        assert_eq!(c, vec![vieux.clone()]);
        assert_eq!(
            appliquer(&r, Agent::Codex, Part::Conversations).unwrap(),
            (1, 50)
        );
        // le jour vidé ne reste pas en dossier vide
        assert!(!r.codex.join("sessions/2026/01").exists());
        assert!(neuf.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn zcode_version_courante_et_journaux() {
        let d = jetable("zc");
        let r = racines(&d);
        let rel = r.zcode.join("server/releases");
        écrire(&rel.join("3.17.1-linux-x64-a/x"), 1);
        écrire(&rel.join("3.17.2-linux-x64-b/x"), 1);
        std::fs::write(
            r.zcode.join("server/current.json"),
            r#"{"releaseId":"3.17.1-linux-x64-a"}"#,
        )
        .unwrap();
        let c = cibles(&r, Agent::Zcode, Part::Versions, SystemTime::now());
        assert_eq!(c, vec![rel.join("3.17.2-linux-x64-b")]);
        let vieux = r.zcode.join("cli/log/zcode-2026-11-01.jsonl");
        écrire(&vieux, 5);
        écrire(&r.zcode.join("cli/log/zcode-2026-11-30.jsonl"), 5);
        écrire(&r.zcode.join("cli/rollout/model-io-sess_a.jsonl"), 5);
        écrire(&r.zcode.join("cli/rollout/sess_b/state.json"), 5);
        vieillir(&vieux, 20);
        vieillir(&r.zcode.join("cli/rollout/model-io-sess_a.jsonl"), 20);
        vieillir(&r.zcode.join("cli/rollout/sess_b"), 20);
        let c = cibles(&r, Agent::Zcode, Part::Journaux, SystemTime::now());
        assert_eq!(
            c,
            vec![vieux, r.zcode.join("cli/rollout/model-io-sess_a.jsonl")]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn une_seule_version_n_est_jamais_retiree() {
        let d = jetable("une");
        let r = racines(&d);
        écrire(&r.claude_versions.join("2.1.332/claude"), 1);
        assert!(cibles(&r, Agent::ClaudeCode, Part::Versions, SystemTime::now()).is_empty());
        // sans lanceur, la plus récente reste
        écrire(&r.claude_versions.join("2.1.331/claude"), 1);
        vieillir(&r.claude_versions.join("2.1.331"), 5);
        let c = cibles(&r, Agent::ClaudeCode, Part::Versions, SystemTime::now());
        assert_eq!(c, vec![r.claude_versions.join("2.1.331")]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
