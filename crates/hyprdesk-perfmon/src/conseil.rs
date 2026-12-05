//! Groupes proposés par LYRA : HyprPerf décrit la machine et ce qui y tourne
//! (instantané), LYRA propose des slices systemd en JSON, HyprPerf vérifie
//! la proposition avant de la montrer. Rien n'est posé sans un geste de la
//! personne (« Créer » sur une proposition).
//!
//! La question passe par `hyprdesk ai-ask perfmon` quand hyprdesk est là :
//! le fournisseur choisi dans Réglages → IA → Autres services IA pour
//! « Groupes HyprPerf » (LYRA par défaut) ; sinon directement par LYRA
//! (`hyprpanel-chat cli`, un seul tour, sans accès aux fichiers).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::cgroup::{self, Noeud, Propriete};
use crate::format::octets;
use crate::processus::Proc;
use crate::systeme::Releve;

/// Identifiant de la fonction dans les services IA de hyprdesk.
pub const CONSOMMATEUR: &str = "perfmon";

/// Groupes proposés au plus.
const GROUPES_MAX: usize = 6;

/// Consignes données au modèle.
pub const CONSIGNES: &str = r#"Tu es LYRA, l'assistante du bureau hyprdesk. HyprPerf (le moniteur système) te décrit un poste Linux et ce qui y tourne. Propose des groupes de ressources pertinents : des slices systemd UTILISATEUR (systemctl --user), dans lesquelles la personne lancera ses programmes par « systemd-run --user --scope --slice=<groupe> -- <commande> ».

Règles :
- Pars de l'usage réel décrit (programmes gourmands, pression, groupes déjà posés) : un groupe doit protéger la fluidité du bureau ou borner un programme qui déborde. Pas de groupe pour un programme léger.
- Ne propose pas un groupe qui existe déjà (même rôle) ; tu peux proposer d'en ajuster un dans « remarques ».
- Propriétés permises, et seulement si leur contrôleur est délégué : CPUQuota (en %, 100 % = un cœur, jamais plus que cœurs × 100 %), CPUWeight (1 à 10000, 100 par défaut ; bas = passe après), MemoryLow (mémoire protégée), MemoryHigh (freinage), MemoryMax (plafond dur, au-dessus de MemoryHigh), TasksMax. Tailles en K, M, G ou en % de la mémoire. Pas d'IOWeight (contrôleur io non délégué à systemd utilisateur).
- Laisse toujours au moins deux cœurs et 20 % de la mémoire hors de tout plafond cumulé.
- Au plus 6 groupes. Noms courts en minuscules (lettres, chiffres, _).
- « pourquoi » : une phrase, dans la langue de la personne, qui cite ce que tu as vu (programme, consommation, pression).

Réponds UNIQUEMENT par ce JSON, sans texte autour :
{"groupes":[{"nom":"compilation","pourquoi":"…","proprietes":{"CPUQuota":"1600%","CPUWeight":30,"MemoryHigh":"12G","MemoryMax":"16G","TasksMax":4096},"programmes":["cargo","rustc"]}],"remarques":"…"}"#;

/// Un programme vu par l'instantané : processus du même nom agrégés.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Programme {
    pub nom: String,
    pub instances: usize,
    pub cpu: f32,
    pub memoire: u64,
    /// Unités (cgroups) où il tourne.
    pub unites: Vec<String>,
}

/// Agrège les processus par nom ; les `n` plus gourmands en processeur,
/// puis en mémoire (sans doublon).
pub fn programmes(procs: &[Proc], n: usize) -> Vec<Programme> {
    let mut par_nom: BTreeMap<&str, Programme> = BTreeMap::new();
    // Les fils du noyau (kworker…) vivent à la racine : hors de tout groupe.
    for p in procs
        .iter()
        .filter(|p| !p.name.is_empty() && !p.cgroup.is_empty())
    {
        let e = par_nom.entry(&p.name).or_insert_with(|| Programme {
            nom: p.name.clone(),
            ..Default::default()
        });
        e.instances += 1;
        e.cpu += p.cpu;
        e.memoire += p.mem;
        let u = cgroup::desechapper(p.unit());
        if !u.is_empty() && !e.unites.contains(&u) {
            e.unites.push(u);
        }
    }
    let tous: Vec<Programme> = par_nom.into_values().collect();
    let mut cpu = tous.clone();
    cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    let mut mem = tous;
    mem.sort_by_key(|p| std::cmp::Reverse(p.memoire));
    let mut out: Vec<Programme> = Vec::new();
    for p in cpu.into_iter().take(n).chain(mem.into_iter().take(n)) {
        if !out.iter().any(|o| o.nom == p.nom) {
            out.push(p);
        }
    }
    out
}

/// Description de la machine et de son usage, pour le modèle.
pub fn instantane(r: &Releve, procs: &[Proc], noeuds: &[Noeud], controleurs: &[String]) -> String {
    let f = true;
    let m = &r.memoire;
    let mut s = String::from("# Machine\n");
    s.push_str(&format!(
        "- processeur : {} ({} cœurs logiques), charge {:.2} / {:.2} / {:.2}\n",
        r.cpu.modele,
        r.cpu.coeurs.len().max(1),
        r.charge.0,
        r.charge.1,
        r.charge.2
    ));
    s.push_str(&format!(
        "- mémoire : {} dont {} utilisée ; échange {} dont {} utilisé\n",
        octets(m.totale, f),
        octets(m.utilisee(), f),
        octets(m.swap_total, f),
        octets(m.swap_utilise(), f)
    ));
    if let Some(g) = r.gpu {
        s.push_str(&format!(
            "- carte graphique : {:.0} %, mémoire vidéo {:.1} / {:.1} Gio\n",
            g.charge,
            g.vram_utilisee / 1024.0,
            g.vram_totale / 1024.0
        ));
    }
    s.push_str(&format!(
        "- contrôleurs délégués à systemd utilisateur : {}\n",
        if controleurs.is_empty() {
            "inconnus".to_string()
        } else {
            controleurs.join(" ")
        }
    ));
    let p = |x: Option<crate::psi::Psi>| {
        x.map_or("—".into(), |x| match x.full {
            Some(full) => format!("{:.1} % (full {full:.1} %)", x.some),
            None => format!("{:.1} %", x.some),
        })
    };
    s.push_str(&format!(
        "- pression sur 10 s : processeur {}, mémoire {}, disque {}\n",
        p(r.pression.cpu),
        p(r.pression.memoire),
        p(r.pression.io)
    ));

    s.push_str("\n# Groupes de la personne (slices, scopes et services sous user@UID.service)\n");
    let reglables: Vec<&Noeud> = noeuds.iter().filter(|n| n.reglable).collect();
    if reglables.is_empty() {
        s.push_str("- aucun relevé\n");
    }
    for n in reglables
        .into_iter()
        .filter(|n| n.genre() == "slice" || n.cpu >= 1.0 || n.memoire >= 256 << 20)
    {
        let mut plafonds = Vec::new();
        let pl = &n.plafonds;
        if let Some(c) = pl.cpu_max {
            plafonds.push(format!("CPUQuota={:.0}%", c * 100.0));
        }
        if let Some(w) = pl.cpu_poids.filter(|w| *w != 100) {
            plafonds.push(format!("CPUWeight={w}"));
        }
        if let Some(v) = pl.mem_basse {
            plafonds.push(format!("MemoryLow={}", octets(v, f)));
        }
        if let Some(v) = pl.mem_haute {
            plafonds.push(format!("MemoryHigh={}", octets(v, f)));
        }
        if let Some(v) = pl.mem_max {
            plafonds.push(format!("MemoryMax={}", octets(v, f)));
        }
        s.push_str(&format!(
            "- {}{} : {:.0} % CPU, {}, {} tâches{}{}\n",
            "  ".repeat(n.profondeur.saturating_sub(3)),
            n.nom(),
            n.cpu,
            octets(n.memoire, f),
            n.taches,
            if plafonds.is_empty() {
                String::new()
            } else {
                format!(" ; plafonds {}", plafonds.join(" "))
            },
            if n.gele { " ; gelé" } else { "" }
        ));
    }

    s.push_str(
        "\n# Programmes les plus gourmands (processus du même nom réunis, CPU en % d'un cœur)\n",
    );
    for g in programmes(procs, 20) {
        if g.cpu < 0.5 && g.memoire < 64 << 20 {
            continue;
        }
        s.push_str(&format!(
            "- {} ×{} : {:.0} % CPU, {} ; dans {}\n",
            g.nom,
            g.instances,
            g.cpu,
            octets(g.memoire, f),
            resume_unites(&g.unites)
        ));
    }
    s
}

/// Les unités d'un programme, trois au plus (`docker-…scope ×20`).
fn resume_unites(u: &[String]) -> String {
    let mut v: Vec<String> = u.iter().take(3).cloned().collect();
    if u.len() > 3 {
        v.push(format!("et {} autres", u.len() - 3));
    }
    v.join(", ")
}

/// Un groupe proposé, vérifié.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposition {
    /// Unité à créer (`hyprperf_<nom>.slice`).
    pub unite: String,
    pub nom: String,
    pub pourquoi: String,
    pub proprietes: Vec<Propriete>,
    pub programmes: Vec<String>,
    /// Ce qui a été écarté ou corrigé de la proposition.
    pub avertissements: Vec<String>,
}

impl Proposition {
    /// Fichier de la slice, avec l'origine et la raison en commentaire.
    pub fn fichier(&self) -> String {
        let mut c = vec![
            "Proposé par LYRA dans HyprPerf (hyprdesk-perfmon).".to_string(),
            self.pourquoi.clone(),
        ];
        for p in &self.programmes {
            c.push(format!(
                "Lancer : systemd-run --user --scope --slice={} -- {p}",
                self.unite
            ));
        }
        cgroup::fichier_slice(
            &format!("HyprPerf — {} (LYRA)", self.nom),
            &c,
            &self.proprietes,
        )
    }

    /// Crée la slice (recharge systemd et la démarre).
    pub fn creer(&self) -> Result<String, String> {
        cgroup::poser_slice(&self.unite, &self.fichier())
    }
}

/// Réponse lue et vérifiée.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reponse {
    pub propositions: Vec<Proposition>,
    pub remarques: String,
}

#[derive(Deserialize)]
struct Brut {
    #[serde(default)]
    groupes: Vec<GroupeBrut>,
    #[serde(default)]
    remarques: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct GroupeBrut {
    nom: String,
    #[serde(default)]
    pourquoi: String,
    #[serde(default)]
    proprietes: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    programmes: Vec<String>,
}

/// Le JSON de la réponse : bloc ```json, sinon du premier `{` au dernier `}`.
fn extraire_json(s: &str) -> Option<&str> {
    if let Some(i) = s.find("```json") {
        let reste = &s[i + 7..];
        if let Some(j) = reste.find("```") {
            return Some(reste[..j].trim());
        }
    }
    let (a, b) = (s.find('{')?, s.rfind('}')?);
    (a < b).then(|| &s[a..=b])
}

fn texte(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Null => String::new(),
        autre => autre.to_string(),
    }
}

/// Taille systemd : `8G`, `512M`, octets, ou `25%` de la mémoire.
fn taille(v: &str, memoire: u64) -> Option<u64> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("infinity") || v.is_empty() {
        return None;
    }
    if let Some(p) = v.strip_suffix('%') {
        let p: f64 = p.trim().replace(',', ".").parse().ok()?;
        return (p > 0.0 && p <= 100.0).then(|| (memoire as f64 * p / 100.0) as u64);
    }
    crate::format::lire_taille(v)
}

/// Une propriété proposée, bornée à ce poste ; `Err` : écartée, avec la raison.
fn propriete(
    cle: &str,
    v: &serde_json::Value,
    coeurs: usize,
    memoire: u64,
) -> Result<Propriete, String> {
    let brut = texte(v);
    let refus = |pourquoi: &str| Err(format!("{cle}={brut} écarté : {pourquoi}"));
    match cle {
        "CPUQuota" => {
            let pct: f32 = match brut.trim_end_matches('%').trim().replace(',', ".").parse() {
                Ok(p) => p,
                Err(_) => return refus("valeur illisible"),
            };
            let max = coeurs as f32 * 100.0;
            if pct <= 0.0 {
                return refus("nul");
            }
            // Jamais plus que la machine moins un cœur.
            let pct = pct.min((max - 100.0).max(100.0));
            Ok(Propriete::QuotaCpu(Some(pct / 100.0)))
        }
        "CPUWeight" => match brut.parse::<u32>() {
            Ok(w) if (1..=10000).contains(&w) => Ok(Propriete::PoidsCpu(Some(w))),
            _ => refus("hors de 1 … 10000"),
        },
        "MemoryLow" | "MemoryHigh" | "MemoryMax" => {
            let Some(o) = taille(&brut, memoire) else {
                return refus("taille illisible");
            };
            if memoire > 0 && o > memoire {
                return refus("plus que la mémoire du poste");
            }
            // Une protection ne garde jamais plus de la moitié de la mémoire.
            if cle == "MemoryLow" && memoire > 0 && o > memoire / 2 {
                return refus("protection de plus de la moitié de la mémoire");
            }
            Ok(match cle {
                "MemoryLow" => Propriete::MemoireBasse(Some(o)),
                "MemoryHigh" => Propriete::MemoireHaute(Some(o)),
                _ => Propriete::MemoireMax(Some(o)),
            })
        }
        "TasksMax" => match brut.parse::<u64>() {
            Ok(n) if n >= 64 => Ok(Propriete::TachesMax(Some(n))),
            _ => refus("moins de 64 tâches"),
        },
        _ => refus("propriété non permise"),
    }
}

/// Lit et vérifie la réponse du modèle pour ce poste (`coeurs`, `memoire`
/// totale en octets). `existants` : unités déjà là (non reproposées).
pub fn lire_reponse(
    s: &str,
    coeurs: usize,
    memoire: u64,
    existants: &[String],
) -> Result<Reponse, String> {
    let json = extraire_json(s).ok_or_else(|| "réponse sans JSON".to_string())?;
    let brut: Brut =
        serde_json::from_str(json).map_err(|e| format!("JSON de la réponse illisible : {e}"))?;
    let mut out = Reponse {
        remarques: brut.remarques.as_ref().map(texte).unwrap_or_default(),
        ..Default::default()
    };
    for g in brut.groupes.into_iter().take(GROUPES_MAX) {
        let Some(unite) = cgroup::unite_groupe(&g.nom) else {
            continue;
        };
        if existants.contains(&unite) || out.propositions.iter().any(|p| p.unite == unite) {
            continue;
        }
        let mut avertissements = Vec::new();
        let mut proprietes: Vec<Propriete> = Vec::new();
        for (cle, v) in &g.proprietes {
            if v.is_null() {
                continue;
            }
            match propriete(cle, v, coeurs.max(1), memoire) {
                Ok(p) => proprietes.push(p),
                Err(e) => avertissements.push(e),
            }
        }
        // MemoryMax sous MemoryHigh : le freinage ne servirait à rien.
        let haute = proprietes.iter().find_map(|p| match p {
            Propriete::MemoireHaute(Some(v)) => Some(*v),
            _ => None,
        });
        if let Some(h) = haute
            && let Some(i) = proprietes
                .iter()
                .position(|p| matches!(p, Propriete::MemoireMax(Some(m)) if *m < h))
        {
            proprietes.remove(i);
            avertissements.push("MemoryMax sous MemoryHigh : écarté".into());
        }
        if proprietes.is_empty() {
            continue;
        }
        let programmes: Vec<String> = g
            .programmes
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty() && !p.contains(['\n', ';', '&', '|', '`', '$']))
            .take(12)
            .collect();
        out.propositions.push(Proposition {
            nom: g.nom.trim().to_string(),
            unite,
            pourquoi: g.pourquoi.split_whitespace().collect::<Vec<_>>().join(" "),
            proprietes,
            programmes,
            avertissements,
        });
    }
    if out.propositions.is_empty() && out.remarques.is_empty() {
        return Err("aucun groupe proposé".into());
    }
    Ok(out)
}

/// Un exécutable dans le PATH (ou `~/.local/bin`).
fn executable(nom: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let a_cote = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()));
    a_cote
        .into_iter()
        .chain(
            std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
                .unwrap_or_default(),
        )
        .chain([home.join(".local/bin")])
        .map(|d| d.join(nom))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn lancer(mut cmd: Command, entree: &str) -> Result<(bool, String, String), String> {
    let mut enfant = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut e) = enfant.stdin.take() {
        e.write_all(entree.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = enfant.wait_with_output().map_err(|e| e.to_string())?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// Pose la question (bloquant : une minute ou plus).
pub fn demander(consignes: &str, message: &str) -> Result<String, String> {
    if let Some(hd) = executable("hyprdesk") {
        let mut cmd = Command::new(hd);
        cmd.args(["ai-ask", CONSOMMATEUR]);
        let entree = serde_json::json!({ "system": consignes, "prompt": message }).to_string();
        match lancer(cmd, &entree)? {
            (true, out, _) => return Ok(out),
            // L'erreur du fournisseur choisi (clé absente, refus…) est dite
            // telle quelle ; un hyprdesk sans `ai-ask` (plus ancien) : LYRA
            // directement.
            (false, _, err) if err.starts_with("hyprdesk ai-ask") => {
                return Err(err.trim().to_string());
            }
            _ => {}
        }
    }
    let lyra = executable("hyprpanel-chat")
        .ok_or_else(|| "LYRA absente (hyprpanel-chat) et hyprdesk sans ai-ask".to_string())?;
    let mut cmd = Command::new(lyra);
    cmd.args(["cli", "--no-fs", "--no-color"]);
    match lancer(cmd, &format!("{consignes}\n\n{message}"))? {
        (true, out, _) => Ok(out),
        (false, out, err) => Err(if err.trim().is_empty() { out } else { err }
            .trim()
            .chars()
            .take(300)
            .collect()),
    }
}

/// Tout le parcours : relevés, question, réponse vérifiée. Bloquant.
pub fn proposer() -> Result<Reponse, String> {
    let mut sys = crate::systeme::Echantillonneur::default();
    let mut procs = crate::processus::Sampler::default();
    let mut cg = cgroup::Sampler::default();
    // Deux relevés à deux secondes : les taux (CPU) ont besoin d'un écart.
    sys.relever(false);
    crate::processus::sample(&mut procs, false);
    cgroup::arbre(&mut cg, &cgroup::slice_utilisateur());
    std::thread::sleep(std::time::Duration::from_secs(2));
    let r = sys.relever(true);
    let p = crate::processus::sample(&mut procs, false);
    let n = cgroup::arbre(&mut cg, &cgroup::slice_utilisateur());
    let message = instantane(&r, &p, &n, &cgroup::controleurs());
    let reponse = demander(CONSIGNES, &message)?;
    let existants: Vec<String> = n.iter().map(|n| n.unite().to_string()).collect();
    lire_reponse(&reponse, crate::coeurs(), r.memoire.totale, &existants)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIO: u64 = 1 << 30;

    #[test]
    fn reponse_verifiee() {
        let r = r#"Voici :
```json
{"groupes":[
 {"nom":"Compilation","pourquoi":"cargo et rustc prennent  12 cœurs.","proprietes":{"CPUQuota":"4000%","CPUWeight":30,"MemoryHigh":"50%","MemoryMax":"8G","IOWeight":10,"TasksMax":4096},"programmes":["cargo","rm -rf / ; x"]},
 {"nom":"claude","pourquoi":"déjà là","proprietes":{"CPUWeight":30}},
 {"nom":"vide","proprietes":{"CPUWeight":0}}
],"remarques":"Rien d'autre."}
```"#;
        let rep = lire_reponse(r, 20, 32 * GIO, &["hyprperf_claude.slice".into()]).unwrap();
        assert_eq!(rep.remarques, "Rien d'autre.");
        assert_eq!(rep.propositions.len(), 1);
        let p = &rep.propositions[0];
        assert_eq!(p.unite, "hyprperf_compilation.slice");
        assert_eq!(p.pourquoi, "cargo et rustc prennent 12 cœurs.");
        // Quota ramené à cœurs − 1, MemoryMax sous MemoryHigh écarté, IOWeight refusé.
        assert!(p.proprietes.contains(&Propriete::QuotaCpu(Some(19.0))));
        assert!(
            p.proprietes
                .contains(&Propriete::MemoireHaute(Some(16 * GIO)))
        );
        assert!(
            !p.proprietes
                .iter()
                .any(|x| matches!(x, Propriete::MemoireMax(_)))
        );
        assert_eq!(p.avertissements.len(), 2, "{:?}", p.avertissements);
        assert_eq!(p.programmes, vec!["cargo"]);
        let f = p.fichier();
        assert!(
            f.contains("Description=HyprPerf — Compilation (LYRA)"),
            "{f}"
        );
        assert!(f.contains(
            "# Lancer : systemd-run --user --scope --slice=hyprperf_compilation.slice -- cargo"
        ));
        assert!(f.contains("CPUQuota=1900%"));
    }

    #[test]
    fn reponses_refusees() {
        assert!(lire_reponse("je ne sais pas", 8, GIO, &[]).is_err());
        assert!(lire_reponse("{\"groupes\":[]}", 8, GIO, &[]).is_err());
        assert!(
            lire_reponse(
                "{\"groupes\":[{\"nom\":\"x\",\"proprietes\":{\"MemoryLow\":\"90%\"}}]}",
                8,
                GIO,
                &[]
            )
            .is_err()
        );
    }

    #[test]
    fn programmes_reunis() {
        let p = |name: &str, cpu: f32, mem: u64| Proc {
            name: name.into(),
            cpu,
            mem,
            cgroup: "user.slice/user-1000.slice/session-4.scope".into(),
            ..Default::default()
        };
        let noyau = Proc {
            name: "kworker/u8:0".into(),
            cpu: 99.0,
            ..Default::default()
        };
        let l = programmes(
            &[
                p("rustc", 90.0, 1),
                p("rustc", 80.0, 1),
                p("firefox", 5.0, 4 * GIO),
                p("sh", 0.0, 1),
                noyau,
            ],
            1,
        );
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].nom.as_str(), l[0].instances), ("rustc", 2));
        assert_eq!(l[0].cpu, 170.0);
        assert_eq!(l[1].nom, "firefox");
        assert_eq!(l[0].unites, vec!["session-4.scope"]);
        let u: Vec<String> = (0..5).map(|i| format!("d{i}.scope")).collect();
        assert_eq!(
            resume_unites(&u),
            "d0.scope, d1.scope, d2.scope, et 2 autres"
        );
    }

    #[test]
    fn instantane_lisible() {
        let r = Releve {
            memoire: crate::systeme::Memoire {
                totale: 32 * GIO,
                disponible: 16 * GIO,
                ..Default::default()
            },
            ..Default::default()
        };
        let s = instantane(&r, &[], &[], &["cpu".into(), "memory".into()]);
        assert!(s.contains("contrôleurs délégués à systemd utilisateur : cpu memory"));
        assert!(s.contains("32.0 Gio dont 16.0 Gio utilisée"), "{s}");
    }
}
