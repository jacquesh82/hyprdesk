//! Protocole lanceur ↔ démon d'index et client de service.
//!
//! Une ligne JSON par requête sur le socket unix, une ligne JSON en
//! réponse (même gabarit que la socket de commande de hyprdesk). Le
//! lanceur (mode `:f`) et la CLI (`hyprdesk index query|status|rebuild`)
//! passent tous deux par `request`.

use std::io::{BufRead, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::index::Hit;

/// Préfixe court du mode fichiers dans le lanceur.
pub const PREFIX: &str = ":f";
/// Préfixe long, plus lisible dans les raccourcis documentés.
pub const PREFIX_LONG: &str = ":fichiers";

/// Plafond servi au lanceur : au-delà, le classement du lanceur suffira.
pub const LIMIT_DEFAULT: usize = 100;

/// Requête envoyée au démon.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", content = "arg")]
pub enum Request {
    /// Recherche par sous-chaîne (nom, ou chemin si « / ») ; `kinds`
    /// restreint la nature des résultats ([`KIND_FILE`], [`KIND_DIR`],
    /// [`KIND_LINK`]) — absent : toutes.
    Query {
        q: String,
        limit: usize,
        kinds: Option<Vec<u8>>,
        /// Catégorie demandée (code [`categorie_de`]) — absent : toutes.
        cat: Option<u8>,
        /// Chemin canonique pour restreindre la recherche avant classement.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        root: Option<PathBuf>,
    },
    /// État du démon (JSON libre).
    Status,
    /// Rescan complet demandé.
    Rebuild,
    /// Arrêt propre (sauvegarde puis sortie).
    Stop,
    /// Le démon suit désormais la vie de ce processus hyprdesk (reprise
    /// après `daemon --replace`) ; sans effet sur un démon lancé à la main.
    Adopt { owner: u32 },
}

/// Réponse du démon.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "rep", content = "data")]
pub enum Reply {
    /// Résultats ; `scanning` présent tant que le premier scan n'a pas fini
    /// (progression en entrées vues).
    Hits {
        hits: Vec<Hit>,
        total: usize,
        elapsed_ms: u64,
        scanning: Option<u64>,
        /// Index en cours de chargement depuis son snapshot (démarrage du
        /// démon, ou reprise après déchargement) : aucun résultat servi,
        /// redemander dans un instant. Absent des réponses d'un démon
        /// antérieur : faux.
        #[serde(default)]
        loading: bool,
    },
    /// État (chaîne JSON, affichée ou analysée telle quelle).
    Status(String),
    /// Acquiescement simple.
    Ok,
    /// Erreur côté démon.
    Err(String),
}

/// Chemin du socket : sous le répertoire d'instance Hyprland (comme
/// `hyprdesk.sock`), avec repli hors session pour la CLI.
pub fn socket_path() -> PathBuf {
    if let Ok(p) = std::env::var("HYPRDESK_INDEX_SOCK")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    if let Ok(d) = hyprpanel_core::ipc::instance_dir() {
        return d.join("hyprdesk-index.sock");
    }
    crate::systeme::private_runtime_or_unusable().join("hyprdesk-index.sock")
}

/// Le lanceur demande-t-il une recherche de fichiers ?
/// « :f mot », « :fichiers docs/mot » → « mot », « docs/mot ».
pub fn query(q: &str) -> Option<&str> {
    let rest = q.trim_start();
    let rest = rest
        .strip_prefix(PREFIX_LONG)
        .or_else(|| rest.strip_prefix(PREFIX))?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

/// Client bloquant : une requête, une réponse.
pub fn request(req: &Request) -> Result<Reply, String> {
    let path = socket_path();
    let s = UnixStream::connect(&path).map_err(|e| format!("{} : {e}", path.display()))?;
    s.set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let ligne = serde_json::to_string(req).map_err(|e| e.to_string())?;
    (&s).write_all(ligne.as_bytes())
        .and_then(|_| (&s).write_all(b"\n"))
        .map_err(|e| e.to_string())?;
    let mut lecteur = std::io::BufReader::new(&s);
    let mut rep = String::new();
    lecteur.read_line(&mut rep).map_err(|e| e.to_string())?;
    serde_json::from_str(rep.trim()).map_err(|e| format!("réponse illisible : {e}"))
}

impl Reply {
    /// Réponse de recherche qui n'a pas cherché (MLG-477) : index en
    /// chargement, ou en construction sans index servi (premier parcours,
    /// rescan après un snapshot périmé). Sa liste vide ne dit rien des
    /// fichiers : la lire comme « aucun résultat » serait faux. `None` pour
    /// une recherche faite (même sans résultat) ou une autre réponse.
    pub fn pas_prete(&self) -> Option<String> {
        match self {
            Reply::Hits { loading: true, .. } => Some(
                crate::tr!(
                    "l'index se charge en mémoire : recherche non faite, réessayer dans un instant"
                )
                .to_string(),
            ),
            // un démon qui sert son index pendant un rescan donne total > 0
            Reply::Hits {
                scanning: Some(n),
                total: 0,
                ..
            } => Some(
                crate::tr!(
                    "l'index se construit ({n} entrées vues) : recherche non faite, réessayer plus tard",
                    n = n
                )
                .to_string(),
            ),
            _ => None,
        }
    }
}

/// Échec de [`request_prete`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Echec {
    /// Démon injoignable (socket absente, réponse illisible).
    Injoignable(String),
    /// Démon joint, mais son index n'était pas prêt dans le délai : la
    /// recherche n'a pas été faite (raison lisible).
    PasPrete(String),
}

impl std::fmt::Display for Echec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Echec::Injoignable(m) | Echec::PasPrete(m) => f.write_str(m),
        }
    }
}

/// Recherche qui ne renvoie jamais de faux « aucun résultat » (MLG-477) :
/// tant que le démon répond qu'il charge ou construit son index, la
/// requête est reposée (le démon se met au travail dès la première) ;
/// passé `delai`, [`Echec::PasPrete`] dit pourquoi la recherche n'a pas
/// été faite. Bloquant : hors d'un fil d'interface.
pub fn request_prete(req: &Request, delai: Duration) -> Result<Reply, Echec> {
    let fin = std::time::Instant::now() + delai;
    loop {
        let rep = request(req).map_err(Echec::Injoignable)?;
        let Some(raison) = rep.pas_prete() else {
            return Ok(rep);
        };
        if std::time::Instant::now() >= fin {
            return Err(Echec::PasPrete(raison));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Délai d'attente d'un index pas prêt pour une recherche en ligne de
/// commande : un rechargement prend quelques secondes ; un premier
/// parcours peut prendre bien plus, la commande le dit alors.
pub const ATTENTE_CLI: Duration = Duration::from_secs(60);

/// Code de sortie d'une recherche en ligne de commande non faite, l'index
/// n'étant pas prêt (EX_TEMPFAIL : réessayer plus tard).
pub const SORTIE_PAS_PRETE: u8 = 75;

/// Un seul lancement à la fois dans ce processus : des frappes rapprochées
/// dans `:f` (et le démarrage avec hyprdesk) ne lancent pas chacune leur
/// démon — le second appel trouve la socket du premier.
static LANCEMENT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Le démon tourne-t-il ? Sinon, le lance en arrière-plan (`hyprdesk-index`)
/// et attend la socket, avec les réglages résolus par hyprdesk (`index.*` —
/// racines vides : défauts du démon). Utilisé au démarrage de hyprdesk
/// (`index.autostart`), par le lanceur au premier `:f` et par la page
/// Réglages.
///
/// Le démon lie sa socket avant de charger son snapshot : il répond en
/// quelques millisecondes, puis annonce le chargement (`loading`) tant
/// que l'index n'est pas en mémoire.
pub fn ensure_daemon(config: &crate::IndexConfig) -> Result<(), String> {
    let r = lancer_si_besoin(config);
    if r.is_ok() {
        armer_veille();
    }
    r
}

fn lancer_si_besoin(config: &crate::IndexConfig) -> Result<(), String> {
    use crate::processus;
    if let Ok(rep) = request(&Request::Status)
        && reprendre(&rep)
    {
        return Ok(());
    }
    let _verrou = LANCEMENT.lock().unwrap_or_else(|e| e.into_inner());
    // lancé (ou remplacé) entre-temps par un autre appel
    if let Ok(rep) = request(&Request::Status)
        && reprendre(&rep)
    {
        return Ok(());
    }
    // Session imbriquée (MLG-378) : sans racines choisies, pas d'index —
    // celui de la vraie session couvre déjà le home ; avec, un état à part.
    let imbrique = processus::session_imbriquee();
    if imbrique && !config.racines_choisies {
        return Err(crate::tr!(
            "session Hyprland imbriquée : pas d'index des fichiers (index.paths pour en lancer un, à part de la vraie session)"
        )
        .to_string());
    }
    let _ = std::fs::remove_file(marque_arret());
    let mut enfant = commande(config, imbrique)
        .spawn()
        .map_err(|e| format!("{} : {e}", crate::tr!("lancement du démon d'index")))?;
    // Groupe à lui (un Ctrl+C ne le touche pas) ; il suit la vie de ce
    // processus (`--owner`). Sa fin est recueillie ici plutôt que de
    // laisser un zombie.
    let pid = enfant.id();
    let attente = std::thread::Builder::new()
        .name("fileindex-reap".into())
        .spawn(move || {
            let _ = enfant.wait();
        });
    if let Err(e) = attente {
        tracing::warn!(
            "{}",
            crate::tr!("démon d'index (pid {pid}) : {e}", pid = pid, e = e)
        );
    }
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if request(&Request::Status).is_ok() {
            return Ok(());
        }
    }
    Err(crate::tr!("le démon d'index ne répond pas").to_string())
}

/// Ce que fait hyprdesk d'un démon d'index déjà en route.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reprise {
    /// Il sert tel quel (le nôtre, ou lancé à la main).
    Garder,
    /// Lancé par un autre hyprdesk (redémarré depuis) : il suivra le nôtre.
    Adopter,
    /// Ancien binaire (supprimé par une réinstallation) ou démon antérieur
    /// au suivi du propriétaire : arrêté puis relancé.
    Remplacer,
}

/// Décision d'après le statut du démon : `proprietaire` absent = démon
/// antérieur au suivi (il survivrait à hyprdesk) ; `null` = lancé à la
/// main. Un hyprdesk dont le propre binaire a été supprimé ne remplace
/// rien (il ne saurait pas relancer le démon).
pub fn reprise(
    statut: &serde_json::Value,
    moi: u32,
    exe_perime: bool,
    moi_perime: bool,
) -> Reprise {
    if !moi_perime && (exe_perime || statut.get("proprietaire").is_none()) {
        return Reprise::Remplacer;
    }
    match statut["proprietaire"].as_u64() {
        Some(p) if p != u64::from(moi) => Reprise::Adopter,
        _ => Reprise::Garder,
    }
}

/// Reprend le démon qui a répondu, ou l'arrête s'il faut le remplacer.
/// Vrai : il sert ; faux : à relancer.
fn reprendre(rep: &Reply) -> bool {
    use crate::processus;
    let Reply::Status(j) = rep else {
        return true;
    };
    let Ok(statut) = serde_json::from_str::<serde_json::Value>(j) else {
        return true;
    };
    let moi = std::process::id();
    let pid = statut["pid"].as_u64().map(|p| p as u32);
    let exe_perime = pid.is_some_and(processus::exe_supprime);
    match reprise(&statut, moi, exe_perime, processus::exe_supprime(moi)) {
        Reprise::Garder => true,
        Reprise::Adopter => {
            let _ = request(&Request::Adopt { owner: moi });
            true
        }
        Reprise::Remplacer => {
            tracing::info!(
                "{}",
                crate::tr!("démon d'index d'un ancien binaire : remplacé")
            );
            // SIGTERM plutôt que `Stop` : il sauvegarde et sort aussitôt,
            // même au milieu d'un scan (`Stop` attendrait la fin du scan)
            match pid {
                Some(p) if processus::arreter_demon(p, Duration::from_secs(10)) => false,
                // pas un démon d'index de notre utilisateur : on le garde
                _ => true,
            }
        }
    }
}

/// Ligne de commande du démon : le binaire dédié `hyprdesk-index` posé à
/// côté de hyprdesk (MLG-465), sinon `hyprdesk index daemon` ; réglages en
/// arguments, sorties fermées, groupe de processus à lui. La priorité
/// processeur et disque (`index.resources`) est posée par le démon
/// lui-même, avant ses fils ([`crate::ressources`]).
///
/// Avec un gestionnaire systemd utilisateur, le démon part dans son propre
/// cgroup (MLG-500) : `systemd-run --scope` crée l'unité puis exécute le
/// démon à sa place (même pid, suivi inchangé), `MemoryHigh` au budget du
/// démon ([`crate::memoire::budget`]). Sa mémoire n'est plus comptée avec
/// celle du bureau, et c'est la sienne que le noyau reprend d'abord. Le
/// profil `index.resources` y ajoute un plafond et un poids processeur
/// (MLG-522, [`crate::cgroup`]).
fn commande(config: &crate::IndexConfig, imbrique: bool) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let (prog, avant): (PathBuf, &[&str]) = match crate::binaire_dedie() {
        Some(dedie) => (dedie, &[]),
        None => (
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hyprdesk")),
            &["index", "daemon"],
        ),
    };
    let mut cmd = match systemd_run() {
        Some(run) => {
            let mut c = Command::new(run);
            c.args(args_scope(
                &format!("hyprdesk-index-{}", std::process::id()),
                &crate::cgroup::proprietes_ici(config.ressources),
            ));
            c.arg(&prog);
            c
        }
        None => Command::new(&prog),
    };
    cmd.args(avant);
    cmd.args(config.vers_args());
    // le démon sort avec ce processus (sauf reprise par le hyprdesk suivant)
    cmd.arg("--owner").arg(std::process::id().to_string());
    if imbrique {
        // snapshot à part : jamais celui de la vraie session
        cmd.env("HYPRDESK_INDEX_DIR", crate::store::dossier_imbrique());
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    cmd
}

/// `systemd-run`, si un gestionnaire systemd utilisateur tourne (sa
/// socket privée existe) ; sinon le démon est lancé directement, dans le
/// cgroup de hyprdesk. `HYPRDESK_INDEX_SANS_SCOPE` force le lancement
/// direct.
fn systemd_run() -> Option<PathBuf> {
    if std::env::var_os("HYPRDESK_INDEX_SANS_SCOPE").is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    if !Path::new(&runtime).join("systemd/private").exists() {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join("systemd-run"))
        .find(|p| p.is_file())
}

/// Arguments de `systemd-run` avant le programme : unité transitoire
/// `<nom>-<horodatage>.scope` (deux lancements successifs ne se gênent
/// pas), effacée même en échec, plafonds du profil ([`crate::cgroup`]).
fn args_scope(nom: &str, proprietes: &[String]) -> Vec<String> {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut a: Vec<String> = vec![
        "--user".into(),
        "--scope".into(),
        "--quiet".into(),
        "--collect".into(),
        format!("--unit={nom}-{t}"),
        "--description=HyprIndex".into(),
    ];
    for p in proprietes {
        a.push("-p".into());
        a.push(p.clone());
    }
    a.push("--".into());
    a
}

/// Marque posée par le démon arrêté à la demande (`Stop` : `hyprdesk index
/// stop`, Réglages), à côté de sa socket : sa fin est voulue, hyprdesk ne
/// le relance pas. Retirée au lancement suivant.
pub fn marque_arret() -> PathBuf {
    socket_path().with_extension("arret")
}

/// Une mort de moins de tant après le début de la veille compte comme
/// rapide ; au-delà de [`MAX_MORTS_RAPIDES`] d'affilée, plus de relance.
const VIE_COURTE: Duration = Duration::from_secs(60);
const MAX_MORTS_RAPIDES: u32 = 5;

/// Décision de relance quand le démon d'index qui sert la session meurt :
/// délai avant de le relancer (ou `None`), et nouveau compte de morts
/// rapides d'affilée. Pas de relance d'un arrêt voulu, ni si hyprdesk ne
/// tient pas l'index (`index.autostart` coupé). 2 s pour une mort isolée,
/// puis 4, 8, 16, 32 s si elles s'enchaînent, et abandon après cinq.
pub fn relance(voulu: bool, tenu: bool, vie: Duration, rapides: u32) -> (Option<Duration>, u32) {
    if voulu || !tenu {
        return (None, 0);
    }
    let rapides = if vie < VIE_COURTE { rapides + 1 } else { 0 };
    if rapides > MAX_MORTS_RAPIDES {
        return (None, rapides);
    }
    (
        Some(Duration::from_secs(2 << rapides.saturating_sub(1).min(4))),
        rapides,
    )
}

/// Veille du démon d'index par hyprdesk : réglages de relance (posés par
/// [`tenir`]), fil en route, morts rapides d'affilée.
struct Veille {
    reglage: Option<crate::IndexConfig>,
    en_route: bool,
    rapides: u32,
}

static VEILLE: std::sync::Mutex<Veille> = std::sync::Mutex::new(Veille {
    reglage: None,
    en_route: false,
    rapides: 0,
});

/// hyprdesk tient l'index (`index.autostart`) avec ces réglages : il le
/// relance dès qu'il meurt, sans attendre le prochain `:f` (MLG-378) ;
/// `None` : plus de relance. Appelé à chaque chargement de la
/// configuration, les réglages restent frais.
pub fn tenir(reglage: Option<crate::IndexConfig>) {
    VEILLE.lock().unwrap_or_else(|e| e.into_inner()).reglage = reglage;
}

/// Lance le fil de veille s'il n'est pas en route et que hyprdesk tient
/// l'index : il dort sur un `pidfd` du démon, sans réveil périodique utile.
fn armer_veille() {
    let mut v = VEILLE.lock().unwrap_or_else(|e| e.into_inner());
    if v.en_route || v.reglage.is_none() {
        return;
    }
    v.en_route = true;
    drop(v);
    let lance = std::thread::Builder::new()
        .name("fileindex-relance".into())
        .spawn(boucle_veille);
    if lance.is_err() {
        VEILLE.lock().unwrap_or_else(|e| e.into_inner()).en_route = false;
    }
}

/// Remplace le démon en route par un neuf avec ces réglages (profil de
/// ressources choisi dans Réglages, MLG-465) : SIGTERM — il sauvegarde son
/// index et sort, même au milieu d'un scan — puis relance. Sans démon en
/// route : rien (`Ok(false)`), il prendra les réglages à son démarrage.
pub fn relancer(config: &crate::IndexConfig) -> Result<bool, String> {
    let Some(pid) = pid_servi() else {
        return Ok(false);
    };
    if !crate::processus::arreter_demon(pid, Duration::from_secs(10)) {
        return Err(crate::tr!(
            "démon d'index (pid {pid}) : arrêt impossible, réglages pris au prochain démarrage",
            pid = pid
        )
        .to_string());
    }
    ensure_daemon(config).map(|()| true)
}

/// Pid du démon qui répond sur la socket de la session.
pub fn pid_servi() -> Option<u32> {
    match request(&Request::Status) {
        Ok(Reply::Status(j)) => serde_json::from_str::<serde_json::Value>(&j)
            .ok()?
            .get("pid")?
            .as_u64()
            .map(|p| p as u32),
        _ => None,
    }
}

fn boucle_veille() {
    use crate::processus::{Fin, attendre_fin};
    while let Some(pid) = pid_servi() {
        let debut = std::time::Instant::now();
        while attendre_fin(pid, Duration::from_secs(3600)) == Fin::Vivante {}
        let vie = debut.elapsed();
        let voulu = marque_arret().exists();
        let (delai, reglage) = {
            let mut v = VEILLE.lock().unwrap_or_else(|e| e.into_inner());
            let (delai, rapides) = relance(voulu, v.reglage.is_some(), vie, v.rapides);
            v.rapides = rapides;
            if delai.is_none() {
                v.en_route = false;
            }
            (delai, v.reglage.clone())
        };
        let (Some(delai), Some(reglage)) = (delai, reglage) else {
            return;
        };
        tracing::info!(
            "{}",
            crate::tr!(
                "démon d'index (pid {pid}) arrêté : relancé dans {s} s",
                pid = pid,
                s = delai.as_secs()
            )
        );
        std::thread::sleep(delai);
        if let Err(e) = lancer_si_besoin(&reglage) {
            tracing::warn!("{}", crate::tr!("index : {m}", m = e));
            break;
        }
    }
    VEILLE.lock().unwrap_or_else(|e| e.into_inner()).en_route = false;
}

/// Arrête proprement le démon s'il tourne (sauvegarde du snapshot).
pub fn stop() -> Result<(), String> {
    request(&Request::Stop).map(|_| ()).map_err(|e| {
        if e.contains("Connexion refusée") || e.contains("No such file") {
            crate::tr!("le démon d'index n'est pas lancé").to_string()
        } else {
            e
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lancement_dans_un_scope_a_lui() {
        let props = crate::cgroup::proprietes(crate::Ressources::Minimal, 8, 512 * 1024 * 1024);
        let a = args_scope("hyprdesk-index-42", &props);
        assert_eq!(&a[..4], ["--user", "--scope", "--quiet", "--collect"]);
        assert!(a[4].starts_with("--unit=hyprdesk-index-42-"));
        for p in ["MemoryHigh=536870912", "CPUQuota=25%", "CPUWeight=1"] {
            let i = a.iter().position(|x| x == p).expect(p);
            assert_eq!(a[i - 1], "-p", "{p} passé par -p");
        }
        // le programme suit « -- » : ses propres options ne sont pas lues
        // par systemd-run
        assert_eq!(a.last().map(String::as_str), Some("--"));
    }

    #[test]
    fn reponse_qui_n_a_pas_cherche() {
        let hits = |total, scanning, loading| Reply::Hits {
            hits: Vec::new(),
            total,
            elapsed_ms: 0,
            scanning,
            loading,
        };
        // recherche faite, sans résultat : une vraie réponse
        assert!(hits(9_000_000, None, false).pas_prete().is_none());
        // index servi pendant un rescan : une vraie réponse aussi
        assert!(hits(9_000_000, Some(12), false).pas_prete().is_none());
        // chargement, ou construction sans index servi : pas une réponse
        assert!(hits(0, None, true).pas_prete().is_some());
        assert!(hits(0, Some(12), false).pas_prete().is_some());
        assert!(Reply::Ok.pas_prete().is_none());
    }

    #[test]
    fn prefixes_du_mode_fichiers() {
        assert_eq!(query(":f hypr"), Some("hypr"));
        assert_eq!(query(":fichiers docs/lisez"), Some("docs/lisez"));
        assert_eq!(query(":f"), Some(""));
        assert_eq!(query(":f   "), Some(""));
        assert_eq!(query(":fils de discussion"), None); // « :fils » ≠ « :f » seul
        assert_eq!(query("hypr"), None);
        assert_eq!(query(":clip x"), None);
    }

    #[test]
    fn reprise_d_un_demon_en_route() {
        use serde_json::json;
        // le nôtre
        let s = json!({"pid": 9, "proprietaire": 100});
        assert_eq!(reprise(&s, 100, false, false), Reprise::Garder);
        // celui d'un hyprdesk précédent
        assert_eq!(reprise(&s, 200, false, false), Reprise::Adopter);
        // lancé à la main : gardé tel quel
        let main = json!({"pid": 9, "proprietaire": null});
        assert_eq!(reprise(&main, 200, false, false), Reprise::Garder);
        // binaire supprimé par une réinstallation, ou démon sans suivi
        assert_eq!(reprise(&s, 100, true, false), Reprise::Remplacer);
        let ancien = json!({"pid": 9});
        assert_eq!(reprise(&ancien, 100, false, false), Reprise::Remplacer);
        // nous-mêmes périmés : on ne saurait pas le relancer
        assert_eq!(reprise(&ancien, 100, false, true), Reprise::Garder);
        assert_eq!(reprise(&s, 200, true, true), Reprise::Adopter);
    }

    #[test]
    fn ligne_de_commande_porte_le_proprietaire() {
        let c = commande(
            &crate::IndexConfig {
                roots: vec![PathBuf::from("/home/j")],
                max_watches: 1000,
                ..Default::default()
            },
            false,
        );
        let args: Vec<String> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let owner = args.iter().position(|a| a == "--owner").expect("--owner");
        assert_eq!(args[owner + 1], std::process::id().to_string());
        let mw = args
            .iter()
            .position(|a| a == "--max-watches")
            .expect("--max-watches");
        assert_eq!(args[mw + 1], "1000");
        // état à part seulement dans une session imbriquée
        let a_part = |c: &std::process::Command| {
            c.get_envs()
                .any(|(k, v)| k == "HYPRDESK_INDEX_DIR" && v.is_some())
        };
        assert!(!a_part(&c));
        let imb = commande(&crate::IndexConfig::default(), true);
        assert!(a_part(&imb));
        let dir = imb
            .get_envs()
            .find(|(k, _)| *k == "HYPRDESK_INDEX_DIR")
            .and_then(|(_, v)| v)
            .map(PathBuf::from)
            .expect("HYPRDESK_INDEX_DIR");
        assert_ne!(dir, crate::store::snapshot_dir());
    }

    #[test]
    fn relance_du_demon_mort() {
        let longue = Duration::from_secs(3600);
        let courte = Duration::from_secs(3);
        // mort isolée (arrêté par un autre, tué) : relancé dans 2 s
        assert_eq!(
            relance(false, true, longue, 0),
            (Some(Duration::from_secs(2)), 0)
        );
        assert_eq!(
            relance(false, true, longue, 4),
            (Some(Duration::from_secs(2)), 0)
        );
        // arrêt voulu, ou index plus tenu par hyprdesk : pas de relance
        assert_eq!(relance(true, true, longue, 0), (None, 0));
        assert_eq!(relance(false, false, longue, 0), (None, 0));
        // morts rapides d'affilée : 2, 4, 8, 16, 32 s puis abandon
        let mut rapides = 0;
        let mut delais = Vec::new();
        loop {
            let (d, r) = relance(false, true, courte, rapides);
            rapides = r;
            match d {
                Some(d) => delais.push(d.as_secs()),
                None => break,
            }
        }
        assert_eq!(delais, [2, 4, 8, 16, 32]);
        assert_eq!(rapides, MAX_MORTS_RAPIDES + 1);
    }

    #[test]
    fn marque_d_arret_a_cote_de_la_socket() {
        let m = marque_arret();
        assert_eq!(m.parent(), socket_path().parent());
        assert_eq!(m.extension().and_then(|e| e.to_str()), Some("arret"));
    }

    #[test]
    fn aller_retour_serde_des_requetes() {
        for req in [
            Request::Query {
                q: "hypr".into(),
                limit: 10,
                kinds: None,
                cat: None,
                root: None,
            },
            Request::Query {
                q: "hypr".into(),
                limit: 10,
                kinds: Some(vec![crate::index::KIND_DIR]),
                cat: Some(crate::index::CAT_IMAGES),
                root: Some("/home/test".into()),
            },
            Request::Status,
            Request::Rebuild,
            Request::Stop,
            Request::Adopt { owner: 42 },
        ] {
            let s = serde_json::to_string(&req).expect("serde");
            let r: Request = serde_json::from_str(&s).expect("serde");
            assert_eq!(format!("{r:?}"), format!("{req:?}"));
        }
    }
}
