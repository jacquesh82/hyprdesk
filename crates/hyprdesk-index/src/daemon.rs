//! Le démon d'indexation : `hyprdesk-index` (MLG-465 ; `hyprdesk index
//! daemon` lui passe la main).
//!
//! Trois fils d'exécution autour d'un état partagé : le serveur de socket
//! (tokio), la veille inotify (lots appliqués au fil des événements) et la
//! maintenance (rescan périodique et demandé, sauvegarde du snapshot,
//! déchargement après 10 minutes d'inactivité — rechargé depuis le
//! snapshot en moins de deux secondes à la requête suivante).
//!
//! Pendant un scan sans index en mémoire (premier parcours, snapshot
//! périmé), les requêtes renvoient la progression au lieu de résultats ;
//! un index chargé reste servi pendant le rescan, qui ne le remplace qu'à
//! la fin (MLG-477). Un client ne lit jamais une réponse « chargement » ou
//! « scan » sans index comme « aucun résultat » : voir
//! [`crate::proto::Reply::pas_prete`]. SIGTERM/SIGINT sauvegardent avant de sortir
//! (unité systemd, Ctrl+C).
//!
//! Lancé par hyprdesk, le démon suit son propriétaire (`--owner <pid>`) et
//! sort avec lui, snapshot sauvegardé ; le hyprdesk suivant le reprend
//! (`Adopt`) s'il le trouve encore en route. Au démarrage, les vrais
//! doublons sont arrêtés : un seul index par session (MLG-377) ; celui
//! d'une autre session vivante reste (MLG-378,
//! [`crate::processus::doublon`]).
//!
//! Au repos, aucun fil ne se réveille pour rien : la veille dort sur son
//! canal d'événements, la maintenance sur une `Condvar` jusqu'à sa
//! prochaine échéance (sauvegarde, déchargement, rescan périodique) ou
//! jusqu'à ce qu'on la sonne (Rebuild, Stop, index rechargé, changements
//! à sauvegarder).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::index::{EntryMeta, Index, KIND_DIR, KIND_FILE, KIND_LINK, Volume};
use crate::proto::{Reply, Request, socket_path};
use crate::{IndexConfig, processus, scan, store, watch};

/// Déchargement de l'index après autant de secondes sans requête.
const IDLE_UNLOAD_SECS: i64 = 600;
/// Sauvegarde du snapshot au plus souvent toutes ces secondes.
const SAVE_DEBOUNCE_SECS: i64 = 60;
/// Plafond de résultats par requête (le lanceur classe ensuite).
const MAX_HITS: usize = 200;
/// Plafond d'une ligne de requête (localement suffisant).
const MAX_LINE: usize = 64 * 1024;
/// Connexions servies en même temps, et délai de lecture d'une requête.
const MAX_CONNEXIONS: usize = 32;
const DELAI_REQUETE: Duration = Duration::from_secs(2);
/// Plancher du rescan périodique : `index.interval = 0` ne doit pas
/// enchaîner les scans complets.
const MIN_INTERVAL_SECS: u64 = 60;
/// Attente maximale de la maintenance : l'horloge monotone de la `Condvar`
/// s'arrête pendant une mise en veille, l'échéance (en temps réel) est
/// donc revérifiée au moins aussi souvent.
const MAX_ATTENTE_SECS: u64 = 900;
/// Actions distinctes gardées pendant le déchargement ; au-delà, un rescan
/// complet coûte moins que de les rejouer.
const MAX_EN_ATTENTE: usize = 20_000;
/// Attente d'un autre démon d'index arrêté au démarrage (il sauvegarde
/// son snapshot) avant SIGKILL.
const DELAI_DOUBLON: Duration = Duration::from_secs(10);
/// Relecture du propriétaire suivi (reprise par un autre hyprdesk).
const SUIVI_PROPRIETAIRE: Duration = Duration::from_secs(30);

/// État partagé du démon.
struct Etat {
    config: IndexConfig,
    /// Filtres d'indexation compilés une fois pour toutes (noms, regex,
    /// extensions, taille max, dossier du snapshot), partagés par le scan
    /// et la veille.
    filtres: Arc<scan::Filtres>,
    index: RwLock<Option<Index>>,
    /// Scan complet en cours (les requêtes annoncent la progression).
    scanning: AtomicBool,
    /// Snapshot à charger (démarrage, requête après déchargement) : la
    /// maintenance s'en charge, la socket répond pendant ce temps.
    a_charger: AtomicBool,
    /// Snapshot en cours de chargement (les requêtes l'annoncent).
    chargement: AtomicBool,
    /// Entrées vues par le scan en cours.
    progress: Arc<AtomicUsize>,
    /// Époques (s) : dernier scan fini, dernière requête, dernière tentative
    /// de sauvegarde (réussie ou non : un échec réessaie au délai suivant).
    dernier_scan: AtomicI64,
    dernier_usage: AtomicI64,
    derniere_sauvegarde: AtomicI64,
    /// Rescan complet demandé (Rebuild, snapshot absent, événements perdus).
    rescan: AtomicBool,
    /// Changements non encore sauvegardés (veille incrémentale).
    dirty: AtomicBool,
    /// Changements perdus (débordement inotify, file d'attente pleine,
    /// snapshot non écrit au déchargement) : le snapshot est périmé, le
    /// chargement réclamera un rescan.
    perte_evenements: AtomicBool,
    /// Actions de la veille arrivées pendant le déchargement (sans
    /// doublons), rejouées au rechargement du snapshot. Verrou pris avant
    /// celui de l'index, des deux côtés : aucune action ne se glisse entre
    /// le rechargement et la reprise de la file.
    attente: Mutex<HashSet<watch::Action>>,
    /// Arrêt propre demandé (`Stop`).
    stop: AtomicBool,
    /// Racines entièrement sous veille inotify (les autres en rescan
    /// périodique).
    veilles: Mutex<HashSet<PathBuf>>,
    /// Sonnette de la maintenance : vrai si elle a été sonnée depuis sa
    /// dernière attente.
    sonnette: Mutex<bool>,
    reveil: Condvar,
    /// Processus hyprdesk dont le démon suit la vie (`--owner`, `Adopt`) ;
    /// 0 : aucun (lancé à la main, unité systemd).
    proprietaire: AtomicU32,
    /// Dossiers sous watch inotify, et leur plafond.
    nb_veilles: AtomicUsize,
    plafond_veilles: AtomicUsize,
    /// Fichiers et volumes du dernier index chargé ou construit : ce que
    /// `status` annonce pendant le déchargement, plutôt qu'un index vide
    /// (MLG-477).
    connus: Mutex<(usize, Vec<Volume>)>,
    /// Le dernier index chargé ou construit est servi depuis un fichier
    /// (MLG-501).
    sur_disque: AtomicBool,
    /// Premier scan sur un index vide (hors mode RAM) : l'index partiel
    /// n'est pas servi, les requêtes répondent « en construction »
    /// (MLG-477).
    premier_scan: AtomicBool,
}

impl Etat {
    fn new(config: IndexConfig) -> Self {
        let filtres = Arc::new(scan::Filtres::depuis_config(&config));
        let maintenant = epoque();
        Self {
            config,
            filtres,
            index: RwLock::new(None),
            scanning: AtomicBool::new(false),
            a_charger: AtomicBool::new(false),
            chargement: AtomicBool::new(false),
            progress: Arc::new(AtomicUsize::new(0)),
            dernier_scan: AtomicI64::new(0),
            dernier_usage: AtomicI64::new(maintenant),
            derniere_sauvegarde: AtomicI64::new(maintenant),
            rescan: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            perte_evenements: AtomicBool::new(false),
            attente: Mutex::new(HashSet::new()),
            stop: AtomicBool::new(false),
            veilles: Mutex::new(HashSet::new()),
            sonnette: Mutex::new(false),
            reveil: Condvar::new(),
            proprietaire: AtomicU32::new(0),
            nb_veilles: AtomicUsize::new(0),
            plafond_veilles: AtomicUsize::new(0),
            connus: Mutex::new((0, Vec::new())),
            sur_disque: AtomicBool::new(false),
            premier_scan: AtomicBool::new(false),
        }
    }

    /// Retient la taille et les volumes de `idx` pour `status`.
    fn retenir(&self, idx: &Index) {
        *self.connus.lock().unwrap_or_else(|e| e.into_inner()) =
            (idx.len(), idx.volumes().to_vec());
        self.sur_disque.store(idx.sur_disque(), Ordering::Relaxed);
    }

    /// Réveille la maintenance (demande à traiter, échéance changée).
    fn reveiller(&self) {
        *self.sonnette.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.reveil.notify_one();
    }

    /// Attend d'être sonné, ou au plus `delai`.
    fn attendre(&self, delai: Duration) {
        let fin = Instant::now() + delai;
        let mut sonne = self.sonnette.lock().unwrap_or_else(|e| e.into_inner());
        while !*sonne {
            let reste = fin.saturating_duration_since(Instant::now());
            if reste.is_zero() {
                break;
            }
            sonne = self
                .reveil
                .wait_timeout(sonne, reste)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        *sonne = false;
    }

    /// Secondes entre deux rescans de sûreté.
    fn intervalle(&self) -> i64 {
        self.config.interval.max(MIN_INTERVAL_SECS) as i64
    }

    fn index_charge(&self) -> bool {
        self.index
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
}

fn epoque() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Point d'entrée de `hyprdesk-index` : bloque jusqu'à l'arrêt.
///
/// La priorité du profil `index.resources` est posée d'abord, sur le seul
/// fil du processus : tous les fils lancés ensuite (veille, maintenance,
/// parcours, service) en héritent.
///
/// La socket est liée avant tout le reste : le lanceur qui vient de
/// démarrer le démon a sa réponse en quelques millisecondes, même quand
/// le snapshot (plusieurs centaines de Mo en mémoire) met des secondes à
/// se charger sous pression mémoire ; il reçoit `loading` en attendant.
pub fn run(config: IndexConfig, proprietaire: Option<u32>) -> anyhow::Result<()> {
    // avant tout autre fil : arènes et seuil mmap de glibc (MLG-497)
    crate::memoire::regler();
    crate::memoire::ceder_en_oom();
    let ressources = config.ressources;
    ressources.appliquer_priorite();
    tracing::info!(
        "{}",
        crate::tr!(
            "index : profil de ressources {r} ({n} fils de parcours, nice {nice})",
            r = ressources.as_str(),
            n = match ressources.fils_ici() {
                0 => crate::tr!("auto").to_string(),
                n => n.to_string(),
            },
            nice = ressources.nice()
        )
    );
    let (socket, _verrou) = lier_socket()?;
    // plafonds du profil sur une unité à lui qui ne les porte pas encore
    // (unité posée à la main, scope d'un ancien lanceur) : MLG-522
    crate::cgroup::completer_le_mien(ressources);
    // seule instance désormais : les demi-snapshots des démons morts partent
    let n = store::nettoyer_temporaires();
    if n > 0 {
        tracing::info!(
            "{}",
            crate::tr!("{n} snapshot(s) à demi écrit(s) retiré(s)", n = n)
        );
    }
    // nouvelle vie : un arrêt voulu d'avant ne compte plus
    let _ = std::fs::remove_file(crate::proto::marque_arret());
    let etat = Arc::new(Etat::new(config));
    // chargement du snapshot (ou premier scan) par la maintenance
    etat.a_charger.store(true, Ordering::SeqCst);

    if let Some(pid) = proprietaire.filter(|p| *p > 1) {
        etat.proprietaire.store(pid, Ordering::SeqCst);
        let suivi_etat = etat.clone();
        std::thread::Builder::new()
            .name("fileindex-owner".into())
            .spawn(move || suivre_proprietaire(&suivi_etat))?;
    }

    let veille_etat = etat.clone();
    std::thread::Builder::new()
        .name("fileindex-watch".into())
        .spawn(move || boucle_veille(&veille_etat))?;

    let maint_etat = etat.clone();
    std::thread::Builder::new()
        .name("fileindex-maint".into())
        .spawn(move || boucle_maintenance(&maint_etat))?;

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(ressources.fils_service())
        .enable_all()
        .build()?;
    rt.block_on(async move {
        let listener = UnixListener::from_std(socket)?;
        servir(etat, listener).await
    })
}

/// Une seule instance par session : verrou exclusif à côté de la socket,
/// pris avant d'y toucher (deux démons lancés au même instant ne se
/// volent pas la socket), puis socket liée en 0600.
fn lier_socket() -> anyhow::Result<(std::os::unix::net::UnixListener, std::fs::File)> {
    use std::os::fd::AsRawFd;
    let path = socket_path();
    let verrou = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    // SAFETY : descripteur valide, tenu jusqu'à la sortie du processus.
    if unsafe { libc::flock(verrou.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        anyhow::bail!(
            "{}",
            crate::tr!("un démon d'index tourne déjà ({p0})", p0 = path.display())
        );
    }
    // un démon antérieur sans verrou ? on sonne avant de toucher à sa socket
    if std::os::unix::net::UnixStream::connect(&path).is_ok() {
        anyhow::bail!(
            "{}",
            crate::tr!("un démon d'index tourne déjà ({p0})", p0 = path.display())
        );
    }
    let _ = std::fs::remove_file(&path);
    // Socket créée d'emblée en 0600 (umask 077 le temps du bind), pas
    // refermée après coup ; son dossier est le dossier d'exécution privé.
    // SAFETY : umask n'échoue pas ; rétabli aussitôt.
    let old = unsafe { libc::umask(0o077) };
    let bound = std::os::unix::net::UnixListener::bind(&path);
    unsafe { libc::umask(old) };
    let listener = bound?;
    listener.set_nonblocking(true)?;
    tracing::info!(
        "{}",
        crate::tr!("index en écoute sur {p0}", p0 = path.display())
    );
    Ok((listener, verrou))
}

// ——————————————————————— chargement / scan ———————————————————————

/// Charge le snapshot s'il existe et couvre les racines configurées.
/// Renvoie vrai si un index est chargé.
fn charger_snapshot(etat: &Arc<Etat>) -> bool {
    match store::load() {
        Ok(idx) => {
            if racines_compatibles(&idx, &etat.config.roots) {
                let mut idx = idx;
                if regler_stockage(etat, &mut idx) {
                    etat.dirty.store(true, Ordering::SeqCst);
                }
                let n = idx.len();
                etat.retenir(&idx);
                let attente = {
                    let mut file = etat.attente.lock().unwrap_or_else(|e| e.into_inner());
                    *etat.index.write().unwrap_or_else(|e| e.into_inner()) = Some(idx);
                    std::mem::take(&mut *file)
                };
                etat.dernier_scan.store(epoque(), Ordering::SeqCst);
                etat.derniere_sauvegarde.store(epoque(), Ordering::SeqCst);
                // tampons de décompression et de construction rendus
                crate::memoire::rendre();
                tracing::info!("{}", crate::tr!("index rechargé : {n} fichiers", n = n));
                // ce qui a changé pendant le déchargement
                appliquer_lot(etat, attente.into_iter().collect());
                // nouvelle échéance : le déchargement après inactivité
                etat.reveiller();
                true
            } else {
                // racines configurées ≠ snapshot : périmé, on reprend tout
                tracing::info!(
                    "{}",
                    crate::tr!("racines de l'index changées : rescan complet")
                );
                false
            }
        }
        Err(e) => {
            if !e.is_absent() {
                tracing::warn!("{}", crate::tr!("snapshot illisible : {e}", e = e));
            }
            false
        }
    }
}

/// Le snapshot couvre-t-il exactement les racines configurées ?
fn racines_compatibles(idx: &Index, racines: &[PathBuf]) -> bool {
    let a: HashSet<&str> = idx.volumes().iter().map(|v| v.root.as_str()).collect();
    let b: HashSet<&str> = racines.iter().map(|r| r.to_str().unwrap_or("")).collect();
    a == b
}

/// Rescan complet. Index en mémoire : relevé sur place (MLG-498) — chaque
/// lot du parcours est appliqué à l'index vivant dès qu'il est plein, sous
/// le verrou d'écriture le temps du lot, et ce que le parcours n'a pas revu
/// est retiré à la fin. L'index reste servi pendant tout le scan, et le
/// volume n'est jamais en mémoire deux fois. Sans index (premier scan,
/// index déchargé) : construit d'un coup depuis les lots.
fn scan_complet(etat: &Arc<Etat>) {
    if etat.scanning.swap(true, Ordering::SeqCst) {
        return; // un scan est déjà en route
    }
    let t0 = Instant::now();
    etat.progress.store(0, Ordering::Relaxed);
    // seule la maintenance (ce fil) charge et décharge : l'index présent
    // ici le reste jusqu'à la fin du scan
    // Hors mode RAM, le premier scan passe aussi par le relevé, sur un
    // index vide : il peut basculer sur fichier en cours de route (la taille
    // n'est connue qu'au fil du parcours) au lieu de tout tenir en mémoire.
    let sur_place = {
        let mut g = etat.index.write().unwrap_or_else(|e| e.into_inner());
        if g.is_none() && etat.config.stockage != crate::Stockage::Ram {
            *g = Some(Index::new());
            etat.premier_scan.store(true, Ordering::SeqCst);
        }
        match g.as_mut() {
            Some(idx) => {
                idx.debut_releve();
                true
            }
            None => false,
        }
    };
    let appliquer = |lot: scan::Lot| {
        if let Some(idx) = etat
            .index
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            idx.pousser_lot(&lot);
            // bascule sur fichier, ou fusion du recouvrement, au fil du
            // parcours : la mémoire reste bornée pendant le scan
            regler_stockage(etat, idx);
        }
    };
    let mut lots: Vec<scan::Lot> = Vec::new();
    let mut vols: Vec<Volume> = Vec::new();
    for (i, racine) in etat.config.roots.iter().enumerate() {
        if !racine.exists() {
            tracing::warn!(
                "{}",
                crate::tr!(
                    "racine d'index absente, ignorée : {p0}",
                    p0 = racine.display()
                )
            );
            continue;
        }
        let fs = scan::fs_type(racine);
        let vol = i.min(255) as u8;
        let progres = Some(etat.progress.clone());
        let st = if sur_place {
            scan::scan_volume(racine, &etat.filtres, vol, progres, &appliquer)
        } else {
            let (l, st) = scan::scan_lots(racine, &etat.filtres, vol, progres);
            lots.extend(l);
            st
        };
        tracing::info!(
            "{}",
            crate::tr!(
                "volume {p0} ({fs}) : {n} entrées, {e} erreurs",
                p0 = racine.display(),
                fs = fs,
                n = st.retenues,
                e = st.errors
            )
        );
        vols.push(Volume {
            root: racine.to_string_lossy().into_owned(),
            fs,
        });
    }
    let n = {
        // l'index couvre tout ce qui attendait (même ordre de verrous que la
        // veille : file, puis index)
        let mut file = etat.attente.lock().unwrap_or_else(|e| e.into_inner());
        let mut g = etat.index.write().unwrap_or_else(|e| e.into_inner());
        match g.as_mut().filter(|_| sur_place) {
            Some(idx) => {
                let retirees = idx.fin_releve(vols);
                if retirees > 0 {
                    tracing::debug!(
                        "{}",
                        crate::tr!("{n} entrées disparues retirées", n = retirees)
                    );
                }
                idx.compact();
                if idx.fusion_utile() {
                    // le recouvrement d'un scan rendu à la base : la mémoire
                    // retombe au minimum
                    if let Err(e) = idx.fusionner() {
                        tracing::warn!("{}", crate::tr!("index sur fichier : {e}", e = e));
                    }
                }
                if !regler_stockage(etat, idx) && !idx.sur_disque() {
                    // listes de postings grandies par doublement
                    idx.ajuster();
                }
            }
            None => *g = Some(Index::depuis_lots(lots, vols)),
        }
        let idx = g.as_ref().expect("index posé ci-dessus");
        etat.retenir(idx);
        file.clear();
        idx.len()
    };
    crate::memoire::rendre();
    etat.premier_scan.store(false, Ordering::SeqCst);
    etat.scanning.store(false, Ordering::SeqCst);
    etat.dernier_scan.store(epoque(), Ordering::SeqCst);
    etat.rescan.store(false, Ordering::SeqCst);
    etat.perte_evenements.store(false, Ordering::SeqCst);
    // à sauvegarder ; si l'écriture échoue, la maintenance réessaiera
    etat.dirty.store(true, Ordering::SeqCst);
    sauvegarder(etat);
    tracing::info!(
        "{}",
        crate::tr!(
            "index prêt : {n} fichiers en {s} s",
            n = n,
            s = format!("{:.1}", t0.elapsed().as_secs_f32())
        )
    );
}

/// Mémoire au-delà de laquelle l'index passe sur fichier en mode `auto` :
/// la moitié du budget du démon (son plafond de cgroup, MLG-500) ou de la
/// mémoire disponible, la plus petite des deux.
fn seuil_ram() -> u64 {
    let budget = crate::memoire::budget();
    let dispo = crate::memoire::ram_disponible().unwrap_or(budget);
    budget.min(dispo) / 2
}

/// Met l'index dans le mode voulu (`index.storage`, MLG-501) : sur fichier
/// quand il est trop gros pour la mémoire (ou toujours, en mode `disk`), en
/// mémoire quand il est redevenu petit (hystérésis : le quart du seuil) ;
/// fusionne le recouvrement d'un index sur fichier quand il a grossi.
/// Renvoie vrai si l'index a changé de forme (à sauvegarder).
fn regler_stockage(etat: &Etat, idx: &mut Index) -> bool {
    use crate::Stockage;
    let estime = idx.octets_ram_estimes();
    let seuil = || seuil_ram();
    let vers_disque = match etat.config.stockage {
        Stockage::Ram => false,
        Stockage::Disque => true,
        Stockage::Auto if idx.sur_disque() => estime > seuil() / 4,
        Stockage::Auto => estime > seuil(),
    };
    let r = match (idx.sur_disque(), vers_disque) {
        (false, true) => {
            let r = store::preparer_dossier()
                .and_then(|()| idx.passer_sur_disque(store::chemin_base()));
            if r.is_ok() {
                tracing::info!(
                    "{}",
                    crate::tr!(
                        "index sur fichier : {n} entrées (~{m} Mo en mémoire sinon)",
                        n = idx.len(),
                        m = estime >> 20
                    )
                );
            }
            r.map(|()| true)
        }
        (true, false) if !idx.en_releve() => {
            idx.passer_en_ram();
            tracing::info!(
                "{}",
                crate::tr!("index en mémoire : {n} entrées", n = idx.len())
            );
            Ok(true)
        }
        (true, _) if idx.besoin_de_fusion() => idx.fusionner().map(|()| true),
        _ => Ok(false),
    };
    match r {
        Ok(true) => {
            crate::memoire::rendre();
            etat.dirty.store(true, Ordering::SeqCst);
            true
        }
        Ok(false) => false,
        Err(e) => {
            tracing::warn!("{}", crate::tr!("index sur fichier : {e}", e = e));
            false
        }
    }
}

/// Sauvegarde l'index chargé ; vrai si le snapshot est à jour (écrit, ou
/// rien à écrire faute d'index).
fn sauvegarder(etat: &Arc<Etat>) -> bool {
    let g = etat.index.read().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = g.as_ref() else { return true };
    sauvegarder_index(etat, idx)
}

/// Écrit `idx` (verrou tenu par l'appelant : la veille ne peut rien y
/// changer pendant l'écriture, `dirty` reste juste).
fn sauvegarder_index(etat: &Etat, idx: &Index) -> bool {
    // tentative datée même en échec : nouvel essai au délai suivant, pas
    // en boucle
    etat.derniere_sauvegarde.store(epoque(), Ordering::SeqCst);
    let r = store::save(idx);
    // tampons de compression rendus, réussite ou non
    crate::memoire::rendre();
    match r {
        Ok(()) => {
            etat.dirty.store(false, Ordering::SeqCst);
            true
        }
        Err(e) => {
            tracing::warn!("{}", crate::tr!("sauvegarde de l'index : {e}", e = e));
            false
        }
    }
}

// ——————————————————————— veille incrémentale ———————————————————————

fn boucle_veille(etat: &Arc<Etat>) {
    let perimetre = watch::Perimetre::new(etat.config.roots.clone(), etat.filtres.clone());
    let plafond = processus::plafond(etat.config.max_watches, processus::limite_noyau());
    etat.plafond_veilles.store(plafond, Ordering::Relaxed);
    let mut veilleur = match watch::Veilleur::surveille(perimetre, plafond) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                "{}",
                crate::tr!("veille filesystem indisponible : {e}", e = e)
            );
            return;
        }
    };
    publier_veilles(etat, &veilleur);
    let n = veilleur.incompletes().len();
    if n > 0 {
        tracing::info!(
            "{}",
            crate::tr!(
                "{n} racine(s) sans veille inotify : rescan périodique",
                n = n
            )
        );
    }

    // attente bloquante : aucun réveil sans événement. Le canal ne se ferme
    // qu'avec le veilleur, c'est-à-dire jamais avant la sortie du processus
    // (Stop et les signaux passent par `process::exit`).
    while let Ok(premier) = veilleur.rx.recv() {
        let mut lot = Vec::new();
        let mut recu = Some(premier);
        while let Some(r) = recu {
            match r {
                // seuls les chemins indexables comptent : le reste n'agit
                // ni sur l'index, ni sur `dirty`, ni sur `perte_evenements`
                Ok(e) => lot.extend(veilleur.perimetre().filtrer(watch::actions(&e))),
                // erreur ponctuelle du veilleur : notée, le rescan
                // périodique couvrira
                Err(e) => tracing::warn!("{}", crate::tr!("veille filesystem : {e}", e = e)),
            }
            recu = veilleur.rx.try_recv().ok();
        }
        // file pleine : des événements ont été jetés, comme un débordement
        // du noyau
        if veilleur.a_deborde() {
            tracing::warn!(
                "{}",
                crate::tr!("veille débordée : événements perdus, rescan complet")
            );
            lot.push(watch::Action::Rescan);
        }
        if lot.is_empty() {
            continue;
        }
        let lot = watch::dedoublonner(lot);
        // watches d'abord (dossiers apparus, disparus), sous-scan ensuite
        if veilleur.entretenir(&lot) {
            publier_veilles(etat, &veilleur);
        }
        etat.nb_veilles
            .store(veilleur.nb_veilles(), Ordering::Relaxed);
        appliquer_lot(etat, lot);
    }
}

/// Publie dans l'état (statut) les racines entièrement veillées.
fn publier_veilles(etat: &Etat, veilleur: &watch::Veilleur) {
    let veillees: HashSet<PathBuf> = etat
        .config
        .roots
        .iter()
        .filter(|r| !veilleur.incompletes().contains(*r))
        .cloned()
        .collect();
    *etat.veilles.lock().unwrap_or_else(|e| e.into_inner()) = veillees;
    etat.nb_veilles
        .store(veilleur.nb_veilles(), Ordering::Relaxed);
}

/// Suit la vie du propriétaire : à sa mort (et sans reprise par un autre
/// hyprdesk entre-temps), sauvegarde puis sortie — l'index ne survit pas à
/// la session qui l'a lancé.
fn suivre_proprietaire(etat: &Arc<Etat>) {
    loop {
        let pid = etat.proprietaire.load(Ordering::SeqCst);
        if pid == 0 {
            return;
        }
        if processus::attendre_fin(pid, SUIVI_PROPRIETAIRE) == processus::Fin::Vivante {
            continue;
        }
        // repris entre-temps : on suit le nouveau
        if etat.proprietaire.load(Ordering::SeqCst) != pid {
            continue;
        }
        tracing::info!(
            "{}",
            crate::tr!(
                "hyprdesk (pid {pid}) arrêté : sauvegarde de l'index et sortie",
                pid = pid
            )
        );
        sauvegarder(etat);
        std::process::exit(0);
    }
}

/// Index déchargé (inactivité) : garde les actions pour le rechargement
/// plutôt que de condamner le snapshot à un rescan complet. Renvoie vrai si
/// les actions sont prises en charge ici (file d'attente ou perte).
fn mettre_en_attente(etat: &Etat, actions: &[watch::Action]) -> bool {
    let mut file = etat.attente.lock().unwrap_or_else(|e| e.into_inner());
    if etat.index_charge() {
        return false;
    }
    if !etat.perte_evenements.load(Ordering::SeqCst) {
        file.extend(actions.iter().cloned());
        if file.len() > MAX_EN_ATTENTE {
            // trop de changements : le rescan les couvrira tous
            file.clear();
            etat.perte_evenements.store(true, Ordering::SeqCst);
        }
    }
    true
}

fn appliquer_lot(etat: &Arc<Etat>, actions: Vec<watch::Action>) {
    if actions.is_empty() {
        return;
    }
    if actions.iter().any(|a| matches!(a, watch::Action::Rescan)) {
        // le noyau a jeté des événements : des changements ont pu échapper
        etat.perte_evenements.store(true, Ordering::SeqCst);
        etat.rescan.store(true, Ordering::SeqCst);
        etat.reveiller();
        return;
    }
    if mettre_en_attente(etat, &actions) {
        return;
    }

    // hors verrou : stat des chemins et scans de sous-arbres (peut prendre
    // quelques secondes sur un gros déplacement) ; les requêtes continuent
    // d'être servies entre-temps
    let mut maj: Vec<(String, EntryMeta)> = Vec::new();
    let mut sous_arbres: Vec<scan::Lot> = Vec::new();
    let mut supprime: Vec<PathBuf> = Vec::new();
    for a in actions {
        match a {
            watch::Action::Maj(p) => match meta_de(&etat.config, &p) {
                // devenu trop gros : sort de l'index, comme au scan
                Some((_, meta)) if etat.filtres.trop_gros(meta.kind, meta.size) => supprime.push(p),
                Some(entree) => maj.push(entree),
                None => {}
            },
            watch::Action::Supprime(p) => supprime.push(p),
            watch::Action::SousArbre(p) => {
                if let Some(vol) = vol_de(&etat.config, &p) {
                    let (lots, _) = scan::scan_lots(&p, &etat.filtres, vol, None);
                    sous_arbres.extend(lots);
                }
            }
            watch::Action::Rescan => unreachable!("traité au-dessus"),
        }
    }

    let mut g = etat.index.write().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = g.as_mut() else {
        // déchargé entre-temps
        etat.perte_evenements.store(true, Ordering::SeqCst);
        return;
    };
    let mut change = false;
    // suppressions d'abord : un chemin supprimé puis recréé dans le même
    // lot a été stat-isé après coup, son ajout doit passer en dernier
    for p in supprime {
        let p = p.to_string_lossy();
        // fichier : une recherche ; dossier : ses descendants avec lui
        let n = idx.remove(&p);
        if n > 1 {
            tracing::debug!(
                "{}",
                crate::tr!("{n} entrées purgées sous {p0}", n = n - 1, p0 = p)
            );
        }
        change |= n > 0;
    }
    for lot in &sous_arbres {
        idx.pousser_lot(lot);
        change |= !lot.is_empty();
    }
    for (path, meta) in maj {
        idx.push(&path, meta);
        change = true;
    }
    if change {
        if idx.compact() {
            crate::memoire::rendre();
        }
        regler_stockage(etat, idx);
        // sous le verrou : une sauvegarde concurrente ne peut pas effacer
        // ce `dirty` sans avoir écrit ces changements
        if !etat.dirty.swap(true, Ordering::SeqCst) {
            etat.reveiller(); // nouvelle échéance : la sauvegarde
        }
    }
}

/// (chemin, méta) d'un chemin actuel, avec son volume.
fn meta_de(config: &IndexConfig, p: &Path) -> Option<(String, EntryMeta)> {
    let m = std::fs::symlink_metadata(p).ok()?;
    let kind = if m.is_dir() {
        KIND_DIR
    } else if m.is_symlink() {
        KIND_LINK
    } else {
        KIND_FILE
    };
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let vol = vol_de(config, p)?;
    Some((
        p.to_string_lossy().into_owned(),
        EntryMeta {
            kind,
            size: m.len(),
            mtime,
            vol,
        },
    ))
}

/// Volume d'un chemin : position de la racine qui le contient (l'ordre des
/// racines définit les identifiants de volume au scan).
fn vol_de(config: &IndexConfig, p: &Path) -> Option<u8> {
    config
        .roots
        .iter()
        .position(|r| p.starts_with(r))
        .map(|i| i.min(255) as u8)
}

// ——————————————————————— maintenance ———————————————————————

fn boucle_maintenance(etat: &Arc<Etat>) {
    // un seul index par session : les vrais doublons (orphelin, ancien
    // binaire, même session) s'arrêtent, snapshot sauvegardé, avant que
    // celui-ci ne charge le sien ; ceux des autres sessions restent
    let n = processus::ecarter_doublons(std::process::id(), DELAI_DOUBLON);
    if n > 0 {
        tracing::info!(
            "{}",
            crate::tr!("{n} autre(s) démon(s) d'index arrêté(s)", n = n)
        );
    }
    while !etat.stop.load(Ordering::SeqCst) {
        // snapshot à charger : démarrage, ou requête après déchargement
        if etat.a_charger.swap(false, Ordering::SeqCst) {
            if !etat.index_charge() && !etat.scanning.load(Ordering::SeqCst) {
                etat.chargement.store(true, Ordering::SeqCst);
                let charge =
                    !etat.perte_evenements.load(Ordering::SeqCst) && charger_snapshot(etat);
                etat.chargement.store(false, Ordering::SeqCst);
                if !charge {
                    etat.rescan.store(true, Ordering::SeqCst);
                }
            }
            continue;
        }
        let maintenant = epoque();

        // rescan demandé ou requis (premier lancement sans snapshot)
        if etat.rescan.load(Ordering::SeqCst) {
            scan_complet(etat);
            continue;
        }
        // rescan périodique de sûreté (inotify a pu rater des choses)
        let dernier = etat.dernier_scan.load(Ordering::SeqCst);
        if dernier > 0 && maintenant - dernier >= etat.intervalle() {
            tracing::info!("{}", crate::tr!("rescan périodique de l'index"));
            scan_complet(etat);
            continue;
        }
        // sauvegarde débordée des changements incrémentaux
        if etat.dirty.load(Ordering::SeqCst)
            && maintenant - etat.derniere_sauvegarde.load(Ordering::SeqCst) >= SAVE_DEBOUNCE_SECS
        {
            sauvegarder(etat);
        }
        // déchargement après inactivité : la RAM redevient libre, la
        // requête suivante rechargera le snapshot en moins de deux secondes
        if maintenant - etat.dernier_usage.load(Ordering::SeqCst) >= IDLE_UNLOAD_SECS {
            decharger(etat);
        }

        etat.attendre(prochaine_echeance(etat, epoque()));
    }
    // arrêt propre (Stop) : dernière sauvegarde ; la marque dit à
    // hyprdesk que cette fin est voulue (pas de relance)
    sauvegarder(etat);
    let _ = std::fs::write(crate::proto::marque_arret(), b"");
    std::process::exit(0);
}

/// Décharge l'index, sauvegardé d'abord s'il a changé. Tout se passe sous
/// le verrou d'écriture : aucun lot de la veille ne peut se glisser entre
/// l'écriture du snapshot et le déchargement.
fn decharger(etat: &Etat) {
    let mut g = etat.index.write().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = g.as_ref() else { return };
    // la veille a pu le faire grandir depuis le chargement
    etat.retenir(idx);
    let a_jour = !etat.dirty.load(Ordering::SeqCst) || sauvegarder_index(etat, idx);
    *g = None;
    drop(g);
    // sans ça, glibc garde l'index libéré : le déchargement ne rendait
    // presque rien (MLG-497)
    crate::memoire::rendre();
    if !a_jour {
        // snapshot périmé : le prochain chargement repartira d'un rescan
        etat.perte_evenements.store(true, Ordering::SeqCst);
    }
    etat.dirty.store(false, Ordering::SeqCst);
    tracing::info!(
        "{}",
        crate::tr!("index déchargé (inactivité) — rechargement à la prochaine requête")
    );
}

/// Délai jusqu'à la prochaine échéance réelle : rescan périodique,
/// sauvegarde de changements en attente, déchargement d'un index chargé.
/// Plafonné à [`MAX_ATTENTE_SECS`] (l'attente suit l'horloge monotone,
/// arrêtée pendant une mise en veille de la machine).
fn prochaine_echeance(etat: &Etat, maintenant: i64) -> Duration {
    let mut echeance = maintenant + MAX_ATTENTE_SECS as i64;
    let dernier = etat.dernier_scan.load(Ordering::SeqCst);
    if dernier > 0 {
        echeance = echeance.min(dernier + etat.intervalle());
    }
    if etat.index_charge() {
        if etat.dirty.load(Ordering::SeqCst) {
            echeance =
                echeance.min(etat.derniere_sauvegarde.load(Ordering::SeqCst) + SAVE_DEBOUNCE_SECS);
        }
        echeance = echeance.min(etat.dernier_usage.load(Ordering::SeqCst) + IDLE_UNLOAD_SECS);
    }
    Duration::from_secs(echeance.saturating_sub(maintenant).max(0) as u64)
}

// ——————————————————————— serveur de socket ———————————————————————

async fn servir(etat: Arc<Etat>, listener: UnixListener) -> anyhow::Result<()> {
    // SIGTERM (systemd) / SIGINT (Ctrl+C) : sauvegarde puis sortie
    let sig_etat = etat.clone();
    tokio::spawn(async move {
        use tokio::signal::unix::{SignalKind, signal};
        let Ok(mut term) = signal(SignalKind::terminate()) else {
            return;
        };
        let Ok(mut int) = signal(SignalKind::interrupt()) else {
            return;
        };
        tokio::select! {
            _ = term.recv() => {},
            _ = int.recv() => {},
        }
        tracing::info!("{}", crate::tr!("signal reçu : sauvegarde de l'index"));
        sauvegarder(&sig_etat);
        std::process::exit(0);
    });

    let places = Arc::new(tokio::sync::Semaphore::new(MAX_CONNEXIONS));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        // Au-delà du plafond, la connexion est refermée aussitôt.
        let Ok(place) = places.clone().try_acquire_owned() else {
            drop(stream);
            continue;
        };
        let etat = etat.clone();
        tokio::spawn(async move {
            let _place = place;
            let _ = gerer(stream, &etat).await;
        });
    }
}

async fn gerer(stream: UnixStream, etat: &Arc<Etat>) -> std::io::Result<()> {
    use tokio::io::AsyncReadExt;
    let (r, mut w) = tokio::io::split(stream);
    // Lecture bornée en taille et en temps : une ligne sans fin n'épuise
    // pas la mémoire du démon.
    let mut lecteur = BufReader::new(r.take(MAX_LINE as u64 + 1));
    let mut ligne = String::new();
    match tokio::time::timeout(DELAI_REQUETE, lecteur.read_line(&mut ligne)).await {
        Ok(Ok(n)) if n > 0 && ligne.len() <= MAX_LINE => {}
        _ => return Ok(()),
    }
    let rep = match serde_json::from_str::<Request>(ligne.trim()) {
        Ok(req) => traiter(etat, req),
        Err(e) => Reply::Err(format!("{} : {e}", crate::tr!("requête illisible"))),
    };
    let mut out = serde_json::to_string(&rep).unwrap_or_default();
    out.push('\n');
    w.write_all(out.as_bytes()).await?;
    w.flush().await?;
    Ok(())
}

/// Traite une requête — tout est rapide sauf un premier scan, annoncé
/// plutôt que bloquant.
fn traiter(etat: &Arc<Etat>, req: Request) -> Reply {
    match req {
        Request::Query {
            q,
            limit,
            kinds,
            cat,
            root,
        } => {
            etat.dernier_usage.store(epoque(), Ordering::SeqCst);
            // Pendant un rescan, l'index en mémoire reste servi (le scan ne
            // le remplace qu'à la fin) : répondre « scan » avec une liste
            // vide le ferait passer pour vide (MLG-477). Seul un scan sans
            // index (premier parcours, snapshot périmé) n'a rien à servir.
            let scanning = etat.scanning.load(Ordering::SeqCst);
            if !scanning
                && (etat.chargement.load(Ordering::SeqCst) || etat.a_charger.load(Ordering::SeqCst))
            {
                return en_chargement();
            }
            if scanning && etat.premier_scan.load(Ordering::SeqCst) {
                return en_scan(etat);
            }
            let t0 = Instant::now();
            let g = etat.index.read().unwrap_or_else(|e| e.into_inner());
            let Some(idx) = g.as_ref() else {
                drop(g);
                if scanning {
                    return en_scan(etat);
                }
                // index déchargé par l'inactivité : rechargé par la
                // maintenance, hors du fil de la requête (snapshot illisible
                // ou périmé : rescan complet)
                etat.a_charger.store(true, Ordering::SeqCst);
                etat.reveiller();
                return en_chargement();
            };
            let limit = limit.clamp(1, MAX_HITS);
            let hits = if let Some(root) = &root {
                if !root.is_absolute() || root.as_os_str().as_encoded_bytes().contains(&0) {
                    return Reply::Err("Invalid index search root".into());
                }
                idx.search_in(&q, limit, kinds.as_deref(), cat, root)
            } else {
                idx.search(&q, limit, kinds.as_deref(), cat)
            };
            Reply::Hits {
                hits,
                total: idx.len(),
                elapsed_ms: t0.elapsed().as_millis() as u64,
                scanning: scanning.then(|| etat.progress.load(Ordering::Relaxed) as u64),
                loading: false,
            }
        }
        Request::Status => Reply::Status(statut_json(etat)),
        Request::Rebuild => {
            etat.rescan.store(true, Ordering::SeqCst);
            etat.reveiller();
            Reply::Ok
        }
        Request::Stop => {
            etat.stop.store(true, Ordering::SeqCst);
            etat.reveiller();
            Reply::Ok
        }
        Request::Adopt { owner } => {
            // un démon sans propriétaire (lancé à la main, systemd) le reste
            if owner > 1 && etat.proprietaire.load(Ordering::SeqCst) != 0 {
                etat.proprietaire.store(owner, Ordering::SeqCst);
            }
            Reply::Ok
        }
    }
}

/// Réponse « scan en cours » avec la progression.
fn en_scan(etat: &Arc<Etat>) -> Reply {
    Reply::Hits {
        hits: Vec::new(),
        total: 0,
        elapsed_ms: 0,
        scanning: Some(etat.progress.load(Ordering::Relaxed) as u64),
        loading: false,
    }
}

/// Réponse « snapshot en cours de chargement » : redemander dans un instant.
fn en_chargement() -> Reply {
    Reply::Hits {
        hits: Vec::new(),
        total: 0,
        elapsed_ms: 0,
        scanning: None,
        loading: true,
    }
}

/// État du démon en JSON libre (CLI `hyprdesk index status`, widget Lua).
fn statut_json(etat: &Arc<Etat>) -> String {
    let g = etat.index.read().unwrap_or_else(|e| e.into_inner());
    let charge = g.is_some();
    // index déchargé : ce qu'il contenait, pas un index vide (MLG-477)
    let (fichiers, volumes): (usize, Vec<Volume>) = match g.as_ref() {
        Some(i) => (i.len(), i.volumes().to_vec()),
        None => etat
            .connus
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
    };
    drop(g);
    let phase = if etat.scanning.load(Ordering::Relaxed) {
        "scan"
    } else if etat.chargement.load(Ordering::Relaxed) || etat.a_charger.load(Ordering::Relaxed) {
        "chargement"
    } else if charge && fichiers > 0 {
        "pret"
    } else if !charge && fichiers > 0 {
        // en veille : rechargé depuis le snapshot à la prochaine requête
        "decharge"
    } else {
        "attente"
    };
    let veilles: Vec<String> = etat
        .veilles
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    let sur_disque = etat.sur_disque.load(Ordering::Relaxed);
    let fichier = if sur_disque {
        store::chemin_base()
    } else {
        store::snapshot_path()
    };
    let taille_snapshot = std::fs::metadata(&fichier).map(|m| m.len()).unwrap_or(0);
    json!({
        "phase": phase,
        "charge": charge,
        "progression": etat.progress.load(Ordering::Relaxed),
        "fichiers": fichiers,
        "volumes": volumes,
        "veilles": veilles,
        "dernier_scan": etat.dernier_scan.load(Ordering::Relaxed),
        "interval_s": etat.config.interval,
        "ressources": etat.config.ressources.as_str(),
        "stockage": if sur_disque { "disk" } else { "ram" },
        "reglage_stockage": etat.config.stockage.as_str(),
        "snapshot": fichier.display().to_string(),
        "snapshot_size": taille_snapshot,
        "pid": std::process::id(),
        "proprietaire": match etat.proprietaire.load(Ordering::Relaxed) {
            0 => serde_json::Value::Null,
            p => json!(p),
        },
        "surveillances": etat.nb_veilles.load(Ordering::Relaxed),
        "plafond_surveillances": etat.plafond_veilles.load(Ordering::Relaxed),
        "cgroup": crate::cgroup::json(crate::cgroup::les_miens().as_ref()),
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat_test() -> Etat {
        Etat::new(IndexConfig {
            roots: vec![PathBuf::from("/tmp/hyprdesk-demon-test")],
            ..Default::default()
        })
    }

    fn maj(i: usize) -> watch::Action {
        watch::Action::Maj(PathBuf::from(format!("/tmp/hyprdesk-demon-test/f{i}")))
    }

    #[test]
    fn dechargement_met_en_attente_sans_perte() {
        let etat = etat_test();
        // index déchargé : gardé pour le rechargement, pas de rescan
        assert!(mettre_en_attente(&etat, &[maj(1), maj(2), maj(1)]));
        assert_eq!(etat.attente.lock().unwrap().len(), 2);
        assert!(!etat.perte_evenements.load(Ordering::SeqCst));
        // index chargé : rien à mettre de côté
        *etat.index.write().unwrap() = Some(Index::new());
        assert!(!mettre_en_attente(&etat, &[maj(3)]));
        assert_eq!(etat.attente.lock().unwrap().len(), 2);
    }

    #[test]
    fn file_d_attente_pleine_reclame_un_rescan() {
        let etat = etat_test();
        let lot: Vec<watch::Action> = (0..=MAX_EN_ATTENTE).map(maj).collect();
        assert!(mettre_en_attente(&etat, &lot));
        assert!(etat.perte_evenements.load(Ordering::SeqCst));
        assert!(etat.attente.lock().unwrap().is_empty());
    }

    #[test]
    fn echeances_sans_reveil_inutile() {
        let etat = etat_test();
        let t = epoque();
        // rien de prévu (ni scan fini, ni index chargé) : attente plafonnée,
        // même avec `dirty` (rien à écrire sans index)
        etat.dirty.store(true, Ordering::SeqCst);
        assert_eq!(
            prochaine_echeance(&etat, t),
            Duration::from_secs(MAX_ATTENTE_SECS)
        );
        // index chargé, changements en attente : la sauvegarde d'abord
        *etat.index.write().unwrap() = Some(Index::new());
        etat.derniere_sauvegarde.store(t, Ordering::SeqCst);
        etat.dernier_usage.store(t, Ordering::SeqCst);
        assert_eq!(
            prochaine_echeance(&etat, t),
            Duration::from_secs(SAVE_DEBOUNCE_SECS as u64)
        );
        // propre : le déchargement après inactivité
        etat.dirty.store(false, Ordering::SeqCst);
        assert_eq!(
            prochaine_echeance(&etat, t),
            Duration::from_secs(IDLE_UNLOAD_SECS as u64)
        );
        // échéance dépassée : tout de suite
        etat.dernier_usage
            .store(t - 2 * IDLE_UNLOAD_SECS, Ordering::SeqCst);
        assert_eq!(prochaine_echeance(&etat, t), Duration::ZERO);
    }

    #[test]
    fn requete_sans_index_annonce_le_chargement() {
        let etat = Arc::new(etat_test());
        let req = || Request::Query {
            q: "x".into(),
            limit: 10,
            kinds: None,
            cat: None,
            root: None,
        };
        // index absent : chargement confié à la maintenance, pas fait ici
        assert!(matches!(
            traiter(&etat, req()),
            Reply::Hits { loading: true, .. }
        ));
        assert!(etat.a_charger.load(Ordering::SeqCst));
        assert!(!etat.index_charge());
        assert!(statut_json(&etat).contains("\"chargement\""));
        // index en mémoire : résultats servis
        etat.a_charger.store(false, Ordering::SeqCst);
        *etat.index.write().unwrap() = Some(Index::new());
        assert!(matches!(
            traiter(&etat, req()),
            Reply::Hits {
                loading: false,
                scanning: None,
                ..
            }
        ));
    }

    fn index_video() -> Index {
        Index::build(
            vec![(
                "/tmp/hyprdesk-demon-test/hyprdesk-not-a-shell-92s.mp4".into(),
                crate::index::EntryMeta {
                    kind: crate::index::KIND_FILE,
                    size: 34_282_975,
                    mtime: 0,
                    vol: 0,
                },
            )],
            vec![Volume {
                root: "/tmp/hyprdesk-demon-test".into(),
                fs: "ext4".into(),
            }],
        )
    }

    fn requete(q: &str) -> Request {
        Request::Query {
            q: q.into(),
            limit: 10,
            kinds: None,
            cat: None,
            root: None,
        }
    }

    /// MLG-477 : un rescan ne fait pas passer l'index pour vide ; seul un
    /// scan sans index à servir annonce sa progression sans résultats.
    #[test]
    fn index_servi_pendant_un_rescan() {
        let etat = Arc::new(etat_test());
        *etat.index.write().unwrap() = Some(index_video());
        etat.scanning.store(true, Ordering::SeqCst);
        etat.progress.store(42, Ordering::SeqCst);
        let rep = traiter(&etat, requete("not-a-shell"));
        assert!(rep.pas_prete().is_none());
        match rep {
            Reply::Hits {
                hits,
                total,
                scanning,
                loading,
                ..
            } => {
                assert_eq!(hits.len(), 1);
                assert_eq!(total, 1);
                assert_eq!(scanning, Some(42));
                assert!(!loading);
            }
            r => panic!("{r:?}"),
        }
        // une requête pendant le scan ne demande pas de rechargement
        assert!(!etat.a_charger.load(Ordering::SeqCst));
        // scan sans index : rien à servir, et la réponse le dit
        *etat.index.write().unwrap() = None;
        let rep = traiter(&etat, requete("not-a-shell"));
        assert!(rep.pas_prete().is_some());
        assert!(matches!(
            rep,
            Reply::Hits {
                scanning: Some(42),
                total: 0,
                ..
            }
        ));
    }

    /// MLG-477 : déchargé, l'index n'est pas annoncé vide.
    #[test]
    fn statut_d_un_index_decharge() {
        let etat = Arc::new(etat_test());
        // jamais chargé : rien à annoncer
        assert!(statut_json(&etat).contains("\"phase\":\"attente\""));
        etat.retenir(&index_video());
        *etat.index.write().unwrap() = Some(index_video());
        let v: serde_json::Value = serde_json::from_str(&statut_json(&etat)).unwrap();
        assert_eq!(v["phase"], "pret");
        assert_eq!(v["charge"], true);
        decharger(&etat);
        assert!(!etat.index_charge());
        let v: serde_json::Value = serde_json::from_str(&statut_json(&etat)).unwrap();
        assert_eq!(v["phase"], "decharge");
        assert_eq!(v["charge"], false);
        assert_eq!(v["fichiers"], 1);
        assert_eq!(v["volumes"][0]["root"], "/tmp/hyprdesk-demon-test");
        // et la requête suivante annonce le rechargement, pas « aucun résultat »
        let rep = traiter(&etat, requete("not-a-shell"));
        assert!(rep.pas_prete().is_some());
        assert!(etat.a_charger.load(Ordering::SeqCst));
    }

    #[test]
    fn reprise_par_un_autre_hyprdesk() {
        let etat = Arc::new(etat_test());
        // sans propriétaire (lancé à la main) : le reste
        assert!(matches!(
            traiter(&etat, Request::Adopt { owner: 42 }),
            Reply::Ok
        ));
        assert_eq!(etat.proprietaire.load(Ordering::SeqCst), 0);
        assert!(statut_json(&etat).contains("\"proprietaire\":null"));
        // lancé par hyprdesk : suit le nouveau
        etat.proprietaire.store(7, Ordering::SeqCst);
        traiter(&etat, Request::Adopt { owner: 42 });
        assert_eq!(etat.proprietaire.load(Ordering::SeqCst), 42);
        // init n'est pas un propriétaire
        traiter(&etat, Request::Adopt { owner: 1 });
        assert_eq!(etat.proprietaire.load(Ordering::SeqCst), 42);
        let v: serde_json::Value = serde_json::from_str(&statut_json(&etat)).expect("json");
        assert_eq!(v["proprietaire"], 42);
        assert!(v["surveillances"].is_u64());
    }

    #[test]
    fn intervalle_nul_borne() {
        let etat = Etat::new(IndexConfig {
            roots: vec![],
            interval: 0,
            ..Default::default()
        });
        assert_eq!(etat.intervalle(), MIN_INTERVAL_SECS as i64);
    }

    #[test]
    fn sonnette_reveille_l_attente() {
        let etat = Arc::new(etat_test());
        let e2 = etat.clone();
        let t0 = Instant::now();
        let fil = std::thread::spawn(move || e2.attendre(Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(50));
        etat.reveiller();
        fil.join().expect("fil");
        assert!(t0.elapsed() < Duration::from_secs(10));
        // sonnée avant l'attente : rendue tout de suite
        etat.reveiller();
        let t1 = Instant::now();
        etat.attendre(Duration::from_secs(30));
        assert!(t1.elapsed() < Duration::from_secs(10));
    }
}
