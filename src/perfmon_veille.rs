//! Veille de HyprPerf dans le démon hyprdesk (MLG-528, MLG-529) : ce que les
//! groupes font seuls, d'après `~/.config/hyprperf/config.json` (onglet
//! Règles de HyprPerf).
//!
//! - **Premier plan** : la scope de la fenêtre active passe à
//!   `CPUWeight=300` pour la session, la précédente revient (idée de
//!   `uresourced`) ; seulement sur une scope restée au poids par défaut.
//! - **Emballement** : une application qui tient plus de N cœurs pendant
//!   M minutes hors premier plan est annoncée, avec Plafonner, Geler,
//!   Terminer, Ignorer.
//! - **Sommeil** (coupé par défaut) : une application d'`app.slice` sans
//!   fenêtre visible qui calcule depuis N minutes passe à `CPUWeight=10`.
//! - **Protection** : `app.slice` reçoit un `MemoryHigh` qui laisse de la
//!   mémoire au bureau. (`MemoryLow` sur la session ne protégerait rien :
//!   la protection est bornée par celle des parents, à 0 et tenus par root.)
//! - **Économie** : en profil d'énergie « économie », les groupes du
//!   préréglage Arrière-plan sont plafonnés à un cœur.
//! - **Historique** : un relevé par minute, 24 h (`hyprdesk_perfmon::journal`).
//!
//! Tout passe par `systemctl --user set-property --runtime` : rien ne
//! survit au redémarrage, et une valeur réglée par la personne n'est jamais
//! écrasée (on ne touche qu'aux unités restées aux valeurs par défaut).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hyprdesk_perfmon::cgroup::{self, Noeud};
use hyprdesk_perfmon::regles::Config;
use hyprdesk_perfmon::{journal, systeme};

/// Poids processeur du premier plan, du sommeil, et celui de systemd.
const POIDS_PREMIER: u32 = 300;
const POIDS_SOMMEIL: u32 = 10;
const POIDS_DEFAUT: u32 = 100;
/// Période de la veille.
pub const PERIODE: Duration = Duration::from_secs(30);

fn systemctl(args: &[&str]) -> bool {
    std::process::Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn poser(unite: &str, propriete: &str) -> bool {
    systemctl(&["set-property", "--runtime", "--", unite, propriete])
}

/// Chemin du cgroup d'un processus (`/proc/<pid>/cgroup`, ligne `0::`).
fn cgroup_du_pid(pid: u32) -> Option<String> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    s.lines()
        .find_map(|l| l.strip_prefix("0::/"))
        .map(str::to_string)
}

/// Unité réglable d'un chemin de cgroup : une scope ou un service sous le
/// gestionnaire de la personne (pas le gestionnaire lui-même).
fn unite_reglable(chemin: &str, gestionnaire: &str) -> Option<String> {
    let reste = chemin.strip_prefix(gestionnaire)?.strip_prefix('/')?;
    let unite = reste.rsplit('/').next()?;
    (unite.ends_with(".scope") || unite.ends_with(".service"))
        .then(|| unite.to_string())
        .filter(|u| u != "init.scope")
}

fn lire_u64(chemin: &str, fichier: &str) -> Option<u64> {
    std::fs::read_to_string(format!("{}/{chemin}/{fichier}", cgroup::RACINE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// L'unité qui a reçu le coup de pouce, et son chemin de cgroup.
static PREMIER: Mutex<Option<(String, String)>> = Mutex::new(None);

/// La fenêtre active a changé (`pid` de son processus) : coup de pouce à sa
/// scope, la précédente revient. Bloquant (systemctl) : hors du fil de
/// l'interface.
pub fn premier_plan(pid: Option<u32>) {
    let cfg = Config::lire();
    let mut garde = PREMIER.lock().unwrap_or_else(|p| p.into_inner());
    let gestionnaire = cgroup::gestionnaire();
    let nouveau = cfg
        .premier_plan
        .then_some(pid)
        .flatten()
        .and_then(cgroup_du_pid)
        .and_then(|c| unite_reglable(&c, &gestionnaire).map(|u| (u, c)));
    if garde.as_ref().map(|g| &g.0) == nouveau.as_ref().map(|n| &n.0) {
        return;
    }
    if let Some((u, c)) = garde.take()
        && lire_u64(&c, "cpu.weight") == Some(POIDS_PREMIER as u64)
    {
        poser(&u, "CPUWeight=");
    }
    if let Some((u, c)) = nouveau
        // Seulement une unité restée au poids par défaut : un réglage de la
        // personne (ou le sommeil) ne s'écrase pas.
        && lire_u64(&c, "cpu.weight") == Some(POIDS_DEFAUT as u64)
        && poser(&u, &format!("CPUWeight={POIDS_PREMIER}"))
    {
        *garde = Some((u, c));
    }
}

/// Unité au premier plan (exclue de l'emballement et du sommeil).
fn au_premier_plan() -> Option<String> {
    PREMIER
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|g| g.0.clone()))
}

/// Une alerte d'emballement à montrer.
#[derive(Debug, Clone)]
pub struct Alerte {
    pub unite: String,
    pub programme: String,
    pub coeurs: f32,
    pub minutes: u32,
}

/// État de la veille entre deux tours.
#[derive(Default)]
pub struct Veille {
    cgroups: cgroup::Sampler,
    systeme: systeme::Echantillonneur,
    /// Depuis quand chaque unité dépasse le seuil d'emballement.
    chaudes: HashMap<String, Instant>,
    /// Unités déjà annoncées (une fois par emballement).
    annoncees: HashSet<String>,
    /// Depuis quand chaque application calcule sans fenêtre visible.
    oubliees: HashMap<String, Instant>,
    endormies: HashMap<String, String>,
    /// Plafond de mémoire posé sur app.slice par la protection.
    protege: bool,
    /// Groupes Arrière-plan plafonnés par l'économie d'énergie.
    economises: Vec<String>,
    dernier_journal: Option<Instant>,
}

/// Programme d'une unité : son premier processus.
fn programme_de(n: &Noeud) -> String {
    let procs = std::fs::read_to_string(format!("{}/{}/cgroup.procs", cgroup::RACINE, n.chemin))
        .unwrap_or_default();
    procs
        .lines()
        .next()
        .and_then(|p| std::fs::read_to_string(format!("/proc/{p}/comm")).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| n.nom())
}

/// Les unités « application » : scopes et services feuilles sous le
/// gestionnaire, sauf la session (bureau, son, bus).
fn applications(arbre: &[Noeud]) -> impl Iterator<Item = &Noeud> {
    arbre.iter().filter(|n| {
        n.reglable
            && !n.enfants
            && matches!(n.genre(), "scope" | "service")
            && !n.chemin.contains("/session.slice/")
            && n.unite() != "init.scope"
    })
}

impl Veille {
    /// Un tour : relevé, puis ce que les réglages demandent. `profil` :
    /// profil d'énergie actif ; `visibles` : pids des fenêtres visibles.
    /// Rend les emballements à annoncer.
    pub fn tour(&mut self, profil: Option<&str>, visibles: &HashSet<u32>) -> Vec<Alerte> {
        let cfg = Config::lire();
        let gestionnaire = cgroup::gestionnaire();
        let arbre = cgroup::arbre(&mut self.cgroups, &gestionnaire);
        let releve = self.systeme.relever(false);
        let maintenant = Instant::now();
        let premier = au_premier_plan();

        // Historique, une fois par minute.
        if cfg.historique
            && self
                .dernier_journal
                .is_none_or(|t| maintenant.duration_since(t) >= Duration::from_secs(59))
            && !arbre.is_empty()
        {
            self.dernier_journal = Some(maintenant);
            let mut groupes: Vec<(String, f32, u64)> = arbre
                .iter()
                // Les groupes (slices, services), et les applications
                // d'app.slice une à une.
                .filter(|n| {
                    (n.profondeur == 1 && n.unite() != "app.slice")
                        || (n.profondeur == 2 && n.chemin.contains("/app.slice/"))
                })
                .map(|n| (n.nom(), n.cpu, n.memoire))
                .collect();
            groupes.sort_by(|a, b| b.1.total_cmp(&a.1));
            groupes.truncate(5);
            let m = &releve.memoire;
            let _ = journal::ajouter(&journal::Point {
                t: journal::maintenant(),
                cpu: releve.cpu.total,
                mem: m.utilisee() as f32 / m.totale.max(1) as f32 * 100.0,
                groupes,
            });
        }

        // Emballement.
        let mut alertes = Vec::new();
        let seuil = cfg.emballement_coeurs.max(0.5) * 100.0;
        let duree = Duration::from_secs(cfg.emballement_minutes.max(1) as u64 * 60);
        let mut vues = HashSet::new();
        for n in applications(&arbre) {
            let u = n.unite().to_string();
            if !cfg.emballement || premier.as_deref() == Some(u.as_str()) || n.cpu < seuil {
                continue;
            }
            vues.insert(u.clone());
            let depuis = *self.chaudes.entry(u.clone()).or_insert(maintenant);
            if maintenant.duration_since(depuis) >= duree && !self.annoncees.contains(&u) {
                let programme = programme_de(n);
                if cfg
                    .emballement_ignores
                    .iter()
                    .any(|i| i.eq_ignore_ascii_case(&programme))
                {
                    continue;
                }
                self.annoncees.insert(u.clone());
                alertes.push(Alerte {
                    unite: u,
                    programme,
                    coeurs: n.cpu / 100.0,
                    minutes: cfg.emballement_minutes,
                });
            }
        }
        self.chaudes.retain(|u, _| vues.contains(u));
        self.annoncees.retain(|u| vues.contains(u));

        // Sommeil des applications oubliées.
        let mut calculent = HashSet::new();
        for n in applications(&arbre).filter(|n| n.chemin.contains("/app.slice/")) {
            let u = n.unite().to_string();
            let visible =
                std::fs::read_to_string(format!("{}/{}/cgroup.procs", cgroup::RACINE, n.chemin))
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|p| p.parse::<u32>().ok())
                    .any(|p| visibles.contains(&p));
            if cfg.sommeil && !visible && n.cpu >= 5.0 && premier.as_deref() != Some(u.as_str()) {
                calculent.insert(u.clone());
                let depuis = *self.oubliees.entry(u.clone()).or_insert(maintenant);
                if maintenant.duration_since(depuis)
                    >= Duration::from_secs(cfg.sommeil_minutes.max(1) as u64 * 60)
                    && !self.endormies.contains_key(&u)
                    && n.plafonds.cpu_poids == Some(POIDS_DEFAUT)
                    && poser(&u, &format!("CPUWeight={POIDS_SOMMEIL}"))
                {
                    self.endormies.insert(u.clone(), n.chemin.clone());
                }
            } else if visible || !cfg.sommeil {
                // Revenue (ou sommeil coupé) : son poids revient.
                if let Some(c) = self.endormies.remove(&u)
                    && lire_u64(&c, "cpu.weight") == Some(POIDS_SOMMEIL as u64)
                {
                    poser(&u, "CPUWeight=");
                }
            }
        }
        self.oubliees.retain(|u, _| calculent.contains(u));
        let presentes: HashSet<String> = arbre.iter().map(|n| n.unite().to_string()).collect();
        self.endormies.retain(|u, _| presentes.contains(u));

        // Protection du bureau : les applications freinées avant d'occuper
        // toute la mémoire.
        let app = arbre.iter().find(|n| n.unite() == "app.slice");
        let totale = releve.memoire.totale;
        if let Some(app) = app
            && totale > 0
        {
            let reserve = (totale / 8).max(2 << 30).min(totale / 2);
            let plafond = totale - reserve;
            if cfg.protection && !self.protege && app.plafonds.mem_haute.is_none() {
                self.protege = poser("app.slice", &format!("MemoryHigh={plafond}"));
            } else if !cfg.protection && self.protege {
                if app.plafonds.mem_haute == Some(plafond) {
                    poser("app.slice", "MemoryHigh=");
                }
                self.protege = false;
            }
        }

        // Économie d'énergie : l'arrière-plan plafonné à un cœur.
        let economie = cfg.economie && profil == Some("power-saver");
        if economie && self.economises.is_empty() {
            for n in arbre.iter().filter(|n| n.genre() == "slice" && n.reglable) {
                let u = n.unite();
                let arriere_plan = cgroup::dossier_unites()
                    .and_then(|d| std::fs::read_to_string(d.join(u)).ok())
                    .is_some_and(|s| s.contains("préréglage « background »"));
                if arriere_plan && n.plafonds.cpu_max.is_none() && poser(u, "CPUQuota=100%") {
                    self.economises.push(u.to_string());
                }
            }
        } else if !economie && !self.economises.is_empty() {
            for u in self.economises.drain(..) {
                poser(&u, "CPUQuota=");
            }
        }
        alertes
    }
}

/// Profil d'énergie actif (power-profiles-daemon), s'il y en a un.
async fn profil_energie() -> Option<String> {
    let conn = zbus::Connection::system().await.ok()?;
    for (service, chemin) in [
        (
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
        ),
        ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ] {
        let Ok(p) = zbus::Proxy::new(&conn, service, chemin, service).await else {
            continue;
        };
        if let Ok(v) = p.get_property::<String>("ActiveProfile").await {
            return Some(v);
        }
    }
    None
}

/// Pids des fenêtres sur un workspace affiché (un par écran, plus les
/// workspaces spéciaux ouverts).
fn pids_visibles() -> HashSet<u32> {
    let mut actifs = HashSet::new();
    if let Ok(m) = hyprpanel_core::ipc::query_json("monitors")
        && let Some(m) = m.as_array()
    {
        for e in m {
            for k in ["activeWorkspace", "specialWorkspace"] {
                if let Some(id) = e[k]["id"].as_i64()
                    && id != 0
                {
                    actifs.insert(id);
                }
            }
        }
    }
    let mut pids = HashSet::new();
    if let Ok(c) = hyprpanel_core::ipc::query_json("clients")
        && let Some(c) = c.as_array()
    {
        for w in c {
            let visible = w["workspace"]["id"]
                .as_i64()
                .is_some_and(|id| actifs.contains(&id))
                && !w["hidden"].as_bool().unwrap_or(false);
            if visible && let Some(p) = w["pid"].as_u64() {
                pids.insert(p as u32);
            }
        }
    }
    pids
}

/// Annonce un emballement ; l'action choisie s'applique ici.
async fn annoncer(a: Alerte) {
    use iced::futures::StreamExt;
    let Ok(conn) = zbus::Connection::session().await else {
        return;
    };
    let Ok(proxy) = zbus::Proxy::new(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    else {
        return;
    };
    let (Ok(mut invoked), Ok(mut closed)) = (
        proxy.receive_signal("ActionInvoked").await,
        proxy.receive_signal("NotificationClosed").await,
    ) else {
        return;
    };
    let resume = crate::tr!("{programme} s'emballe", programme = a.programme.as_str());
    let corps = crate::tr!(
        "{coeurs} cœurs depuis plus de {minutes} min, sans être au premier plan.",
        coeurs = format!("{:.1}", a.coeurs).as_str(),
        minutes = a.minutes
    );
    let plafond = Config::lire().emballement_coeurs.max(0.5);
    let actions: Vec<String> = [
        ("plafonner", crate::i18n::tr("Plafonner")),
        ("geler", crate::i18n::tr("Geler")),
        ("terminer", crate::i18n::tr("Terminer")),
        ("ignorer", crate::i18n::tr("Ignorer")),
    ]
    .iter()
    .flat_map(|(k, l)| [k.to_string(), l.to_string()])
    .collect();
    let mut hints: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    hints.insert(
        "category",
        zbus::zvariant::Value::from("x-hyprdesk.perfmon"),
    );
    hints.insert(
        "desktop-entry",
        zbus::zvariant::Value::from("io.github.jacquesh82.HyprPerf"),
    );
    let titre = crate::i18n::tr("HyprPerf").to_string();
    let r: zbus::Result<u32> = proxy
        .call(
            "Notify",
            &(
                titre.as_str(),
                0u32,
                "io.github.jacquesh82.HyprPerf",
                resume.as_str(),
                corps.as_str(),
                actions.iter().map(String::as_str).collect::<Vec<_>>(),
                hints,
                0i32,
            ),
        )
        .await;
    let Ok(id) = r else {
        return;
    };
    let suivre = async {
        loop {
            tokio::select! {
                Some(m) = invoked.next() => {
                    if let Ok((nid, cle)) = m.body().deserialize::<(u32, String)>()
                        && nid == id
                    {
                        return Some(cle);
                    }
                }
                Some(m) = closed.next() => {
                    if let Ok((nid, _)) = m.body().deserialize::<(u32, u32)>()
                        && nid == id
                    {
                        return None;
                    }
                }
                else => return None,
            }
        }
    };
    let Ok(Some(cle)) = tokio::time::timeout(Duration::from_secs(3600), suivre).await else {
        return;
    };
    let (u, prog) = (a.unite, a.programme);
    let _ = tokio::task::spawn_blocking(move || match cle.as_str() {
        "plafonner" => {
            poser(
                &u,
                &format!("CPUQuota={}%", (plafond * 100.0).round() as u32),
            );
        }
        "geler" => {
            systemctl(&["freeze", "--", &u]);
        }
        "terminer" => {
            systemctl(&["stop", "--", &u]);
        }
        "ignorer" => {
            let mut c = Config::lire();
            if !c
                .emballement_ignores
                .iter()
                .any(|i| i.eq_ignore_ascii_case(&prog))
            {
                c.emballement_ignores.push(prog);
                let _ = c.ecrire();
            }
        }
        _ => {}
    })
    .await;
}

/// La veille, pour `Subscription::run` : tourne tant que le démon vit,
/// n'émet rien.
pub fn boucle() -> impl iced::futures::Stream<Item = ()> {
    iced::stream::channel(1, async |_out| {
        let veille = std::sync::Arc::new(Mutex::new(Veille::default()));
        let mut t = tokio::time::interval(PERIODE);
        loop {
            t.tick().await;
            let profil = profil_energie().await;
            let v = veille.clone();
            let alertes = tokio::task::spawn_blocking(move || {
                let visibles = pids_visibles();
                v.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .tour(profil.as_deref(), &visibles)
            })
            .await
            .unwrap_or_default();
            for a in alertes {
                tokio::spawn(annoncer(a));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unite_d_un_cgroup() {
        let g = "user.slice/user-1000.slice/user@1000.service";
        assert_eq!(
            unite_reglable(
                "user.slice/user-1000.slice/user@1000.service/app.slice/app-hyprdesk-firefox-1.scope",
                g
            )
            .as_deref(),
            Some("app-hyprdesk-firefox-1.scope")
        );
        assert_eq!(
            unite_reglable("user.slice/user-1000.slice/user@1000.service/init.scope", g),
            None
        );
        // La scope de la session (gestionnaire système) : pas réglable.
        assert_eq!(
            unite_reglable("user.slice/user-1000.slice/session-2.scope", g),
            None
        );
        assert_eq!(
            unite_reglable("user.slice/user-1000.slice/user@1000.service/app.slice", g),
            None
        );
    }
}
