//! Protocole lanceur ↔ démon d'index et client de service.
//!
//! Une ligne JSON par requête sur le socket unix, une ligne JSON en
//! réponse (même gabarit que la socket de commande de hyprdesk). Le
//! lanceur (mode `:f`) et la CLI (`hyprdesk index query|status|rebuild`)
//! passent tous deux par `request`.

use std::io::{BufRead, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::fileindex::index::Hit;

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
    crate::policy::private_runtime_or_unusable().join("hyprdesk-index.sock")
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

/// Un seul lancement à la fois dans ce processus : des frappes rapprochées
/// dans `:f` (et le démarrage avec hyprdesk) ne lancent pas chacune leur
/// démon — le second appel trouve la socket du premier.
static LANCEMENT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Le démon tourne-t-il ? Sinon, le lance en arrière-plan (même binaire)
/// et attend la socket, avec les réglages résolus par hyprdesk (`index.*` —
/// racines vides : défauts du démon). Utilisé au démarrage de hyprdesk
/// (`index.autostart`), par le lanceur au premier `:f` et par la page
/// Réglages.
///
/// Le démon lie sa socket avant de charger son snapshot : il répond en
/// quelques millisecondes, puis annonce le chargement (`loading`) tant
/// que l'index n'est pas en mémoire.
pub fn ensure_daemon(config: &crate::fileindex::IndexConfig) -> Result<(), String> {
    let r = lancer_si_besoin(config);
    if r.is_ok() {
        armer_veille();
    }
    r
}

fn lancer_si_besoin(config: &crate::fileindex::IndexConfig) -> Result<(), String> {
    use crate::fileindex::processus;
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
    use crate::fileindex::processus;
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

/// Ligne de commande du démon : réglages en arguments, sorties fermées,
/// groupe de processus à lui, priorité basse (processeur et disque) — un
/// scan complet ne dispute pas la machine à la session.
fn commande(config: &crate::fileindex::IndexConfig, imbrique: bool) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hyprdesk"));
    let mut cmd = Command::new(exe);
    cmd.args(["index", "daemon"]);
    if !config.roots.is_empty() {
        cmd.arg("--paths").arg(
            config
                .roots
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    if !config.extra_excludes.is_empty() {
        cmd.arg("--exclude").arg(config.extra_excludes.join(","));
    }
    if !config.exclude_regex.is_empty() {
        cmd.arg("--exclude-regex")
            .arg(config.exclude_regex.join(","));
    }
    if !config.exclude_ext.is_empty() {
        cmd.arg("--exclude-ext").arg(config.exclude_ext.join(","));
    }
    if !config.exclude_cat.is_empty() {
        cmd.arg("--exclude-cat").arg(config.exclude_cat.join(","));
    }
    if config.max_size > 0 {
        cmd.arg("--max-size").arg(config.max_size.to_string());
    }
    cmd.arg("--interval").arg(config.interval.to_string());
    if config.max_watches > 0 {
        cmd.arg("--max-watches").arg(config.max_watches.to_string());
    }
    // le démon sort avec ce processus (sauf reprise par le hyprdesk suivant)
    cmd.arg("--owner").arg(std::process::id().to_string());
    if imbrique {
        // snapshot à part : jamais celui de la vraie session
        cmd.env(
            "HYPRDESK_INDEX_DIR",
            crate::fileindex::store::dossier_imbrique(),
        );
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    // SAFETY : entre fork et exec, seulement deux appels système sans
    // allocation ; un échec laisse la priorité normale.
    unsafe {
        cmd.pre_exec(|| {
            priorite_basse();
            Ok(())
        });
    }
    cmd
}

/// nice 10 et classe d'E/S « best effort » au plus bas (7) : le démon
/// reste servi sans attendre, mais cède au reste de la session.
fn priorite_basse() {
    // ioprio : classe << 13 | niveau ; IOPRIO_CLASS_BE = 2, qui = processus.
    const IOPRIO_WHO_PROCESS: libc::c_long = 1;
    const IOPRIO_BE_BAS: libc::c_long = (2 << 13) | 7;
    // SAFETY : appels sans pointeur, sur le processus courant.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
        libc::syscall(
            libc::SYS_ioprio_set,
            IOPRIO_WHO_PROCESS,
            0 as libc::c_long,
            IOPRIO_BE_BAS,
        );
    }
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
    reglage: Option<crate::fileindex::IndexConfig>,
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
pub fn tenir(reglage: Option<crate::fileindex::IndexConfig>) {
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
    use crate::fileindex::processus::{Fin, attendre_fin};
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
            &crate::fileindex::IndexConfig {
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
        let imb = commande(&crate::fileindex::IndexConfig::default(), true);
        assert!(a_part(&imb));
        let dir = imb
            .get_envs()
            .find(|(k, _)| *k == "HYPRDESK_INDEX_DIR")
            .and_then(|(_, v)| v)
            .map(PathBuf::from)
            .expect("HYPRDESK_INDEX_DIR");
        assert_ne!(dir, crate::fileindex::store::snapshot_dir());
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
                kinds: Some(vec![crate::fileindex::index::KIND_DIR]),
                cat: Some(crate::fileindex::index::CAT_IMAGES),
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
