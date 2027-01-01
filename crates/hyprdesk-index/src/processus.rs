//! Le démon d'index parmi les processus : qui le tient, s'il est seul, et
//! ce qu'il coûte en surveillances inotify.
//!
//! Le 2026-11-28, trois `hyprdesk index daemon` d'une session du 25/11
//! tournaient encore, rattachés à init, sur un binaire supprimé : ils
//! avaient survécu à `daemon --replace` et aux réinstallations, et tenaient
//! avec l'index courant presque toute la limite `max_user_watches` (MLG-377).
//! D'où trois garde-fous, tous ici :
//!
//! - **propriétaire** : le démon lancé par hyprdesk reçoit `--owner <pid>`
//!   et sort (snapshot sauvegardé) quand ce processus meurt — suivi par un
//!   `pidfd`, sans réveil périodique utile ; le hyprdesk suivant le reprend
//!   (`Adopt`) s'il le trouve encore en route ;
//! - **unicité** : au démarrage, les vrais doublons du même utilisateur
//!   sont arrêtés ([`doublon`]) : un orphelin (propriétaire mort, binaire
//!   supprimé) ou un démon qui sert la même session. Celui d'une autre
//!   session Hyprland vivante — une session imbriquée, ou la vraie vue
//!   depuis l'imbriquée — n'est pas touché (MLG-378) ;
//! - **budget** : les surveillances sont plafonnées ([`plafond`]) et
//!   comptées par `hyprdesk doctor`.

use std::path::Path;
use std::time::{Duration, Instant};

use hyprdesk_compositeur::bureau::{KGREETER, PROGRAMME};
use hyprdesk_compositeur::session;

/// Plafond de surveillances quand la limite du noyau est illisible.
const PLAFOND_SANS_LIMITE: usize = 65_536;
/// Plancher du plafond automatique (petites limites de noyau).
const PLAFOND_MIN: usize = 8_192;

/// La ligne de commande (`/proc/<pid>/cmdline`, arguments séparés par des
/// zéros) est-elle celle d'un démon d'index hyprdesk ? Le binaire dédié
/// `hyprdesk-index` (MLG-465), ou un programme `hyprdesk…` suivi (options
/// globales `--config <f>` et `--replace` mises à part) de `index daemon`.
pub fn est_demon_index(cmdline: &[u8]) -> bool {
    let mut args = cmdline.split(|b| *b == 0).filter(|a| !a.is_empty());
    let Some(prog) = args.next() else {
        return false;
    };
    let nom = prog.rsplit(|b| *b == b'/').next().unwrap_or(prog);
    if nom == crate::BINAIRE.as_bytes() {
        return true;
    }
    if !nom.starts_with(b"hyprdesk") && nom != PROGRAMME.as_bytes() {
        return false;
    }
    loop {
        match args.next() {
            Some(b"--config" | b"-c") => {
                args.next();
            }
            Some(b"--replace") => {}
            Some(b"index") => return args.next() == Some(b"daemon".as_slice()),
            _ => return false,
        }
    }
}

/// Programme de la ligne de commande : un processus hyprdesk (bureau,
/// index, polkit…) ?
pub fn est_hyprdesk(cmdline: &[u8]) -> bool {
    let prog = cmdline.split(|b| *b == 0).next().unwrap_or_default();
    let nom = prog.rsplit(|b| *b == b'/').next().unwrap_or(prog);
    nom.starts_with(b"hyprdesk") || nom == PROGRAMME.as_bytes() || nom == KGREETER.as_bytes()
}

/// Propriétaire déclaré en ligne de commande (`--owner <pid>`).
pub fn proprietaire_de(cmdline: &[u8]) -> Option<u32> {
    let mut args = cmdline.split(|b| *b == 0);
    while let Some(a) = args.next() {
        if a == b"--owner" {
            return std::str::from_utf8(args.next()?).ok()?.parse().ok();
        }
    }
    None
}

/// Surveillances d'un descripteur inotify : une ligne `inotify wd:` par
/// surveillance dans son `/proc/<pid>/fdinfo/<fd>`.
pub fn compte_surveillances(fdinfo: &str) -> usize {
    fdinfo
        .lines()
        .filter(|l| l.starts_with("inotify wd:"))
        .count()
}

/// Plafond de surveillances du démon : le réglage `index.max_watches` s'il
/// est posé, sinon la moitié de la limite du noyau — l'autre moitié reste
/// aux éditeurs, compilateurs et outils de la session.
pub fn plafond(reglage: u64, limite_noyau: Option<u64>) -> usize {
    if reglage > 0 {
        return reglage.min(usize::MAX as u64) as usize;
    }
    match limite_noyau {
        Some(l) => ((l / 2) as usize).max(PLAFOND_MIN),
        None => PLAFOND_SANS_LIMITE,
    }
}

/// `fs.inotify.max_user_watches`.
pub fn limite_noyau() -> Option<u64> {
    std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Lien `exe` d'un processus dont le binaire a été remplacé ou supprimé.
pub fn exe_supprime_lien(lien: &str) -> bool {
    lien.ends_with(" (deleted)")
}

/// Le binaire du processus `pid` a-t-il été supprimé (réinstallé depuis) ?
pub fn exe_supprime(pid: u32) -> bool {
    std::fs::read_link(format!("/proc/{pid}/exe"))
        .is_ok_and(|l| exe_supprime_lien(&l.to_string_lossy()))
}

/// Un processus vu dans `/proc`.
#[derive(Debug, Clone, PartialEq)]
pub struct Processus {
    pub pid: u32,
    pub ppid: u32,
    pub cmdline: Vec<u8>,
}

/// Processus de l'utilisateur courant (parcours commun : [`crate::systeme`]).
fn processus_a_moi() -> Vec<Processus> {
    crate::systeme::mine()
        .into_iter()
        .filter_map(|p| {
            let cmdline = p.cmdline()?;
            let ppid = p.stat().and_then(|s| ppid_de_stat(&s)).unwrap_or(0);
            Some(Processus {
                pid: p.pid,
                ppid,
                cmdline,
            })
        })
        .collect()
}

/// Parent dans `/proc/<pid>/stat` : le nom (entre parenthèses) peut
/// contenir des espaces, on lit après la dernière parenthèse.
pub fn ppid_de_stat(stat: &str) -> Option<u32> {
    let reste = &stat[stat.rfind(')')? + 1..];
    reste.split_whitespace().nth(1)?.parse().ok()
}

/// Démons d'index de l'utilisateur courant.
pub fn demons_index() -> Vec<Processus> {
    processus_a_moi()
        .into_iter()
        .filter(|p| est_demon_index(&p.cmdline))
        .collect()
}

/// Surveillances inotify tenues par le processus `pid`.
pub fn surveillances_de(pid: u32) -> usize {
    let dir = format!("/proc/{pid}/fd");
    let Ok(fds) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut n = 0;
    for fd in fds.flatten() {
        if std::fs::read_link(fd.path()).is_ok_and(|l| l == Path::new("anon_inode:inotify")) {
            let info = format!("/proc/{pid}/fdinfo/{}", fd.file_name().to_string_lossy());
            n += std::fs::read_to_string(info)
                .map(|s| compte_surveillances(&s))
                .unwrap_or(0);
        }
    }
    n
}

/// Session que sert un démon d'index, c'est-à-dire sa socket : fixée par
/// `HYPRDESK_INDEX_SOCK`, sinon celle du répertoire de l'instance Hyprland
/// ([`crate::proto::socket_path`]). Aucune des deux : la socket
/// de repli, commune à tout ce qui tourne hors de Hyprland.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lieu {
    Socket(String),
    Instance(String),
}

/// Variable `nom` d'un environnement (`/proc/<pid>/environ` : `NOM=valeur`
/// séparés par des zéros) ; vide comptée comme absente.
pub fn var_de(environ: &[u8], nom: &str) -> Option<String> {
    environ
        .split(|b| *b == 0)
        .filter_map(|e| e.strip_prefix(nom.as_bytes())?.strip_prefix(b"="))
        .find(|v| !v.is_empty())
        .map(|v| String::from_utf8_lossy(v).into_owned())
}

/// Lieu d'un démon d'après son environnement.
pub fn lieu_de_environ(environ: &[u8]) -> Option<Lieu> {
    if let Some(s) = var_de(environ, "HYPRDESK_INDEX_SOCK") {
        return Some(Lieu::Socket(s));
    }
    var_de(environ, session::VARIABLE).map(Lieu::Instance)
}

/// Lieu du processus courant.
pub fn mon_lieu() -> Option<Lieu> {
    let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    var("HYPRDESK_INDEX_SOCK")
        .map(Lieu::Socket)
        .or_else(|| session::signature().map(Lieu::Instance))
}

/// Pid du compositeur : première ligne de `hyprland.lock` dans le
/// répertoire de l'instance.
pub fn pid_de_verrou_hyprland(contenu: &str) -> Option<u32> {
    contenu.lines().next()?.trim().parse().ok()
}

/// L'instance Hyprland `sig` tourne-t-elle encore ? Son répertoire sous
/// `runtime/hypr/` donne le pid du compositeur, qui doit vivre.
pub fn instance_vivante(runtime: &Path, sig: &str) -> bool {
    std::fs::read_to_string(session::dossier_de(runtime.into(), sig).join("hyprland.lock"))
        .ok()
        .and_then(|c| pid_de_verrou_hyprland(&c))
        .is_some_and(|pid| Path::new(&format!("/proc/{pid}")).exists())
}

/// Le pid est-il un processus hyprdesk vivant de notre utilisateur ?
fn hyprdesk_vivant(pid: u32) -> bool {
    let dir = Path::new("/proc").join(pid.to_string());
    let a_moi = std::fs::read_to_string(dir.join("status"))
        .ok()
        .and_then(|s| crate::systeme::uid_de_status(&s))
        == Some(crate::systeme::my_uid());
    a_moi && std::fs::read(dir.join("cmdline")).is_ok_and(|c| est_hyprdesk(&c))
}

/// Ce que l'on sait d'un autre démon d'index pour décider de son sort.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidat {
    pub exe_supprime: bool,
    /// Propriétaire déclaré (`--owner`), et s'il vit encore (hyprdesk de
    /// notre utilisateur).
    pub proprietaire: Option<u32>,
    pub proprietaire_vivant: bool,
    /// Session servie ; illisible ou hors de Hyprland : `None`.
    pub lieu: Option<Lieu>,
    /// Pour une instance Hyprland : son compositeur tourne encore.
    pub lieu_vivant: bool,
}

/// Pourquoi un démon d'index est un vrai doublon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motif {
    /// Binaire supprimé (réinstallé depuis).
    BinaireSupprime,
    /// Le hyprdesk qui l'a lancé est mort.
    ProprietaireMort,
    /// Il sert la même session que nous.
    MemeSession,
    /// Lancé à la main dans une session Hyprland fermée depuis.
    SessionFermee,
}

/// Règle d'unicité (MLG-378) : `Some(motif)` si le démon `c` est un vrai
/// doublon de celui qui sert `moi`, `None` s'il faut le laisser. Un démon
/// d'une autre session vivante n'est jamais un doublon : c'est l'index de
/// cette session-là (la vraie, vue d'une session imbriquée, ou l'inverse).
pub fn doublon(c: &Candidat, moi: Option<&Lieu>) -> Option<Motif> {
    if c.exe_supprime {
        return Some(Motif::BinaireSupprime);
    }
    if c.proprietaire.is_some() && !c.proprietaire_vivant {
        return Some(Motif::ProprietaireMort);
    }
    if c.lieu.as_ref() == moi {
        return Some(Motif::MemeSession);
    }
    if c.proprietaire.is_none() && matches!(c.lieu, Some(Lieu::Instance(_))) && !c.lieu_vivant {
        return Some(Motif::SessionFermee);
    }
    None
}

impl Motif {
    pub fn texte(self) -> &'static str {
        hyprdesk_i18n::tr(match self {
            Motif::BinaireSupprime => "binaire supprimé",
            Motif::ProprietaireMort => "lanceur disparu",
            Motif::MemeSession => "même session",
            Motif::SessionFermee => "session Hyprland fermée",
        })
    }
}

/// Session Hyprland imbriquée, lancée dans une fenêtre d'un autre Wayland
/// ou d'X11 : tous ses écrans sont des sorties de ces backends
/// d'aquamarine (`WAYLAND-1`, `X11-1`). Une vraie session a au moins un
/// écran physique (`DP-1`, `eDP-1`, `HDMI-A-1`…).
pub fn sorties_imbriquees<S: AsRef<str>>(noms: &[S]) -> bool {
    !noms.is_empty()
        && noms.iter().all(|n| {
            let n = n.as_ref();
            n.starts_with("WAYLAND-") || n.starts_with("X11-")
        })
}

/// La session Hyprland courante est-elle imbriquée ? Hors de Hyprland
/// (IPC injoignable) : non.
pub fn session_imbriquee() -> bool {
    hyprpanel_core::ipc::query_json("monitors").is_ok_and(|v| {
        let noms: Vec<&str> = v
            .as_array()
            .map(|a| a.iter().filter_map(|m| m["name"].as_str()).collect())
            .unwrap_or_default();
        sorties_imbriquees(&noms)
    })
}

/// Relève les faits d'un démon d'index vu dans `/proc`.
pub fn candidat(p: &Processus) -> Candidat {
    let environ = std::fs::read(format!("/proc/{}/environ", p.pid)).unwrap_or_default();
    let lieu = lieu_de_environ(&environ);
    let runtime = var_de(&environ, "XDG_RUNTIME_DIR")
        .or_else(|| std::env::var("XDG_RUNTIME_DIR").ok())
        .map(std::path::PathBuf::from);
    let lieu_vivant = match (&lieu, &runtime) {
        (Some(Lieu::Instance(sig)), Some(r)) => instance_vivante(r, sig),
        (Some(Lieu::Instance(_)), None) => false,
        _ => true,
    };
    let proprietaire = proprietaire_de(&p.cmdline);
    Candidat {
        exe_supprime: exe_supprime(p.pid),
        proprietaire,
        proprietaire_vivant: proprietaire.is_some_and(hyprdesk_vivant),
        lieu,
        lieu_vivant,
    }
}

/// Arrête les vrais doublons parmi les autres démons d'index de
/// l'utilisateur ([`doublon`]) : SIGTERM (ils sauvegardent leur snapshot),
/// puis SIGKILL après `delai`. Ceux des autres sessions vivantes restent.
/// Renvoie le nombre de démons arrêtés.
pub fn ecarter_doublons(moi: u32, delai: Duration) -> usize {
    let lieu = mon_lieu();
    let mut autres: Vec<u32> = Vec::new();
    for p in demons_index().into_iter().filter(|p| p.pid != moi) {
        let Some(motif) = doublon(&candidat(&p), lieu.as_ref()) else {
            tracing::info!(
                "{}",
                crate::tr!(
                    "démon d'index d'une autre session (pid {pid}) : laissé",
                    pid = p.pid
                )
            );
            continue;
        };
        tracing::info!(
            "{}",
            crate::tr!(
                "autre démon d'index (pid {pid}, {motif}) : arrêté, un seul index par session",
                pid = p.pid,
                motif = motif.texte()
            )
        );
        // SAFETY : signal à un pid relevé à l'instant, de notre utilisateur.
        unsafe { libc::kill(p.pid as libc::pid_t, libc::SIGTERM) };
        autres.push(p.pid);
    }
    let fin = Instant::now() + delai;
    let vivant = |pid: &u32| Path::new(&format!("/proc/{pid}")).exists() && encore_index(*pid);
    while autres.iter().any(vivant) && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(100));
    }
    for pid in autres.iter().filter(|p| vivant(p)) {
        // SAFETY : comme au-dessus ; le processus n'a pas cédé au SIGTERM.
        unsafe { libc::kill(*pid as libc::pid_t, libc::SIGKILL) };
    }
    autres.len()
}

/// Attente d'un démon d'index arrêté (SIGTERM) avant SIGKILL : il écrit sa
/// sauvegarde, ou le point de reprise d'un scan en cours (MLG-551).
pub const DELAI_ARRET: Duration = Duration::from_secs(30);

/// Arrête le démon d'index `pid` (SIGTERM : sauvegarde puis sortie) et
/// attend sa fin au plus `delai`. Faux si `pid` n'est pas un démon d'index
/// de l'utilisateur (rien n'est envoyé).
pub fn arreter_demon(pid: u32, delai: Duration) -> bool {
    if pid == std::process::id() || !demons_index().iter().any(|p| p.pid == pid) {
        return false;
    }
    // SAFETY : signal à un démon d'index de notre utilisateur, vérifié.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    let _ = attendre_fin(pid, delai);
    true
}

/// Le pid est-il toujours celui d'un démon d'index (pas réattribué) ?
fn encore_index(pid: u32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| est_demon_index(&c))
}

/// Issue de l'attente d'un processus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fin {
    /// Le processus est mort (ou n'existe plus).
    Morte,
    /// Toujours vivant au bout du délai.
    Vivante,
}

/// Attend au plus `delai` la mort du processus `pid` : `pidfd` lisible à
/// sa sortie (Linux 5.3+), sinon sondage `kill(pid, 0)` au bout du délai.
pub fn attendre_fin(pid: u32, delai: Duration) -> Fin {
    // SAFETY : appel système sans pointeur.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) } as i32;
    if fd < 0 {
        if std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            return Fin::Morte;
        }
        std::thread::sleep(delai);
        // SAFETY : signal 0 : test d'existence seulement.
        let vit = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        return if vit { Fin::Vivante } else { Fin::Morte };
    }
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = delai.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY : un pollfd valide, descripteur fermé juste après.
    let r = unsafe { libc::poll(&mut pfd, 1, ms) };
    unsafe { libc::close(fd) };
    if r > 0 { Fin::Morte } else { Fin::Vivante }
}

/// Usage des surveillances inotify de l'utilisateur.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    /// Tenues par les processus hyprdesk.
    pub hyprdesk: usize,
    /// Tenues par tous les processus de l'utilisateur.
    pub total: usize,
    pub limite: Option<u64>,
}

/// Relève l'usage inotify de l'utilisateur courant.
pub fn usage_inotify() -> Usage {
    let mut u = Usage {
        limite: limite_noyau(),
        ..Default::default()
    };
    for p in processus_a_moi() {
        let n = surveillances_de(p.pid);
        u.total += n;
        if est_hyprdesk(&p.cmdline) {
            u.hyprdesk += n;
        }
    }
    u
}

/// Part en pour cent (arrondie) de `n` sur `limite`.
pub fn part(n: usize, limite: u64) -> u64 {
    if limite == 0 {
        return 0;
    }
    ((n as u64).saturating_mul(100) + limite / 2) / limite
}

/// Un démon d'index vu par `hyprdesk doctor`.
#[derive(Debug, Clone, PartialEq)]
pub struct Constat {
    pub pid: u32,
    pub surveillances: usize,
    /// Celui qui répond sur la socket de cette session.
    pub servi: bool,
    pub exe_supprime: bool,
    /// Rattaché à init ou à un sous-faucheur : son lanceur est mort.
    pub sans_parent: bool,
    /// Index d'une autre session Hyprland vivante (imbriquée, ou la vraie
    /// vue d'une imbriquée) : ni orphelin ni doublon ([`doublon`]).
    pub autre_session: bool,
}

impl Constat {
    /// Orphelin : ne sert ni cette session ni une autre session vivante,
    /// ou tourne sur un binaire supprimé.
    pub fn orphelin(&self) -> bool {
        (!self.servi && !self.autre_session) || self.exe_supprime
    }
}

/// Section « index des fichiers » du rapport `hyprdesk doctor`.
/// `imbrique` : session Hyprland imbriquée, où rien n'est indexé sans
/// `index.paths` (MLG-378).
pub fn rapport(constats: &[Constat], usage: &Usage, imbrique: bool) -> String {
    let mut out = format!(
        "{}\n\n",
        hyprdesk_i18n::tr("Index des fichiers (recherche :f)")
    );
    if imbrique && !constats.iter().any(|c| c.servi) {
        out.push_str(&format!(
            "  · {}\n",
            hyprdesk_i18n::tr(
                "session Hyprland imbriquée : pas d'index des fichiers (index.paths pour en lancer un, à part de la vraie session)"
            )
        ));
    } else if constats.is_empty() {
        out.push_str(&format!(
            "  · {}\n",
            hyprdesk_i18n::tr("démon d'index arrêté (lancé au premier :f ou avec hyprdesk)")
        ));
    }
    for c in constats {
        let n = fmt_nombre(c.surveillances);
        if c.orphelin() {
            let mut pourquoi = Vec::new();
            if !c.servi {
                pourquoi.push(hyprdesk_i18n::tr("ne sert pas cette session"));
            }
            if c.exe_supprime {
                pourquoi.push(hyprdesk_i18n::tr("binaire supprimé"));
            }
            if c.sans_parent {
                pourquoi.push(hyprdesk_i18n::tr("lanceur disparu"));
            }
            out.push_str(&format!(
                "  ✗ {}\n",
                crate::tr!(
                    "index orphelin : pid {pid}, {n} surveillances inotify ({pourquoi}) — « kill {pid} »",
                    pid = c.pid,
                    n = n,
                    pourquoi = pourquoi.join(", ")
                )
            ));
        } else if !c.servi {
            out.push_str(&format!(
                "  · {}\n",
                crate::tr!(
                    "index d'une autre session Hyprland : pid {pid}, {n} surveillances inotify (laissé)",
                    pid = c.pid,
                    n = n
                )
            ));
        } else {
            out.push_str(&format!(
                "  ✓ {}\n",
                crate::tr!(
                    "démon d'index : pid {pid}, {n} surveillances inotify",
                    pid = c.pid,
                    n = n
                )
            ));
        }
    }
    match usage.limite {
        Some(l) => {
            out.push_str(&format!(
                "  {} {}\n",
                if part(usage.hyprdesk, l) >= 60 { "✗" } else { "✓" },
                crate::tr!(
                    "surveillances inotify : hyprdesk {h} sur {l} ({p} %), tous programmes {t} ({q} %)",
                    h = fmt_nombre(usage.hyprdesk),
                    l = fmt_nombre(l as usize),
                    p = part(usage.hyprdesk, l),
                    t = fmt_nombre(usage.total),
                    q = part(usage.total, l)
                )
            ));
        }
        None => out.push_str(&format!(
            "  · {}\n",
            crate::tr!(
                "surveillances inotify : hyprdesk {h}, limite du noyau illisible",
                h = fmt_nombre(usage.hyprdesk)
            )
        )),
    }
    out
}

/// Relevé complet pour `hyprdesk doctor`.
pub fn constater() -> (Vec<Constat>, Usage) {
    use crate::proto::{Reply, Request, request};
    let servi: Option<u32> = match request(&Request::Status) {
        Ok(Reply::Status(j)) => serde_json::from_str::<serde_json::Value>(&j)
            .ok()
            .and_then(|v| v["pid"].as_u64())
            .map(|p| p as u32),
        _ => None,
    };
    let lieu = mon_lieu();
    let constats = demons_index()
        .into_iter()
        .map(|p| {
            let servi = servi == Some(p.pid);
            Constat {
                pid: p.pid,
                surveillances: surveillances_de(p.pid),
                servi,
                exe_supprime: exe_supprime(p.pid),
                sans_parent: p.ppid <= 1 && proprietaire_de(&p.cmdline).is_some(),
                autre_session: !servi && doublon(&candidat(&p), lieu.as_ref()).is_none(),
            }
        })
        .collect();
    (constats, usage_inotify())
}

/// « 380727 » → « 380 727 ».
pub fn fmt_nombre(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnait_le_demon_d_index() {
        assert!(est_demon_index(
            b"/home/j/.local/bin/hyprdesk\0index\0daemon\0--paths\0/home/j\0"
        ));
        assert!(est_demon_index(
            b"hyprdesk\0--config\0/x.lua\0index\0daemon\0"
        ));
        assert!(!est_demon_index(b"hyprdesk\0daemon\0--replace\0"));
        assert!(!est_demon_index(b"hyprdesk\0index\0status\0"));
        assert!(!est_demon_index(b"vim\0index\0daemon\0"));
        assert!(!est_demon_index(b"bash\0-c\0hyprdesk index daemon\0"));
        assert!(!est_demon_index(b""));
        // le binaire dédié, avec ou sans réglages
        assert!(est_demon_index(
            b"/home/j/.local/bin/hyprdesk-index\0--paths\0/home/j\0--resources\0low\0"
        ));
        assert!(est_demon_index(b"hyprdesk-index\0"));
        assert!(!est_demon_index(b"/usr/bin/hyprdesk-indexer\0"));
        assert!(est_hyprdesk(b"/usr/bin/hyprdesk-index\0"));
        assert!(est_hyprdesk(b"/usr/bin/hyprdesk-polkit\0"));
        let kinesis = b"/usr/lib/kinesis_desktop/kinesis_desktop\0index\0daemon\0";
        assert!(est_hyprdesk(kinesis) && est_demon_index(kinesis));
        assert!(!est_hyprdesk(b"/usr/bin/hypridle\0-c\0"));
    }

    /// `/proc/<pid>/cmdline` : arguments terminés par un zéro.
    fn cmd(args: &[&str]) -> Vec<u8> {
        args.iter().flat_map(|a| a.bytes().chain([0])).collect()
    }

    #[test]
    fn proprietaire_en_ligne_de_commande() {
        assert_eq!(
            proprietaire_de(&cmd(&[
                "hyprdesk",
                "index",
                "daemon",
                "--owner",
                "348650",
                "--interval",
                "60"
            ])),
            Some(348650)
        );
        assert_eq!(
            proprietaire_de(&cmd(&[
                "hyprdesk-index",
                "--owner",
                "7",
                "--resources",
                "minimal"
            ])),
            Some(7)
        );
        assert_eq!(proprietaire_de(b"hyprdesk\0index\0daemon\0"), None);
        assert_eq!(proprietaire_de(b"hyprdesk\0index\0daemon\0--owner\0"), None);
    }

    #[test]
    fn surveillances_comptees_dans_fdinfo() {
        let info = "pos:\t0\nflags:\t02004000\nmnt_id:\t16\nino:\t1057\n\
inotify wd:2 ino:2a sdev:23 mask:fc6 ignored_mask:0 fhandle-bytes:8 fhandle-type:1 f_handle:2a00\n\
inotify wd:1 ino:2 sdev:23 mask:fc6 ignored_mask:0 fhandle-bytes:8 fhandle-type:1 f_handle:0200\n";
        assert_eq!(compte_surveillances(info), 2);
        assert_eq!(compte_surveillances("pos:\t0\n"), 0);
    }

    #[test]
    fn plafond_reglage_ou_moitie_de_la_limite() {
        assert_eq!(plafond(100_000, Some(524_288)), 100_000);
        assert_eq!(plafond(0, Some(524_288)), 262_144);
        assert_eq!(plafond(0, Some(8_192)), PLAFOND_MIN);
        assert_eq!(plafond(0, None), PLAFOND_SANS_LIMITE);
    }

    #[test]
    fn parent_lu_apres_le_nom() {
        assert_eq!(
            ppid_de_stat("349661 (hyprdesk) S 348650 349661 1015 0"),
            Some(348650)
        );
        assert_eq!(ppid_de_stat("12 (a b) c) S 1 12 12"), Some(1));
        assert_eq!(ppid_de_stat("illisible"), None);
    }

    #[test]
    fn binaire_supprime_et_parts() {
        assert!(exe_supprime_lien("/home/j/.local/bin/hyprdesk (deleted)"));
        assert!(!exe_supprime_lien("/home/j/.local/bin/hyprdesk"));
        assert_eq!(part(262_144, 524_288), 50);
        assert_eq!(part(1, 0), 0);
        assert_eq!(fmt_nombre(380_727), "380 727");
        assert_eq!(fmt_nombre(524_288), "524 288");
        assert_eq!(fmt_nombre(12), "12");
        assert_eq!(fmt_nombre(1_000), "1 000");
    }

    #[test]
    fn rapport_signale_l_orphelin_et_la_part() {
        let constats = [
            Constat {
                pid: 10,
                surveillances: 300_000,
                servi: true,
                exe_supprime: false,
                sans_parent: false,
                autre_session: false,
            },
            Constat {
                pid: 20,
                surveillances: 205_000,
                servi: false,
                exe_supprime: true,
                sans_parent: true,
                autre_session: false,
            },
        ];
        let usage = Usage {
            hyprdesk: 505_000,
            total: 509_000,
            limite: Some(524_288),
        };
        let r = rapport(&constats, &usage, false);
        assert!(r.contains("✓"), "{r}");
        assert!(r.contains("kill 20"), "{r}");
        assert!(!r.contains("kill 10"), "{r}");
        assert!(r.contains("96 %"), "{r}");
        assert!(!constats[0].orphelin());
        assert!(constats[1].orphelin());
        let vide = rapport(&[], &Usage::default(), false);
        assert!(vide.contains("·"), "{vide}");
    }

    #[test]
    fn rapport_laisse_l_index_d_une_autre_session() {
        let autre = Constat {
            pid: 30,
            surveillances: 218_000,
            servi: false,
            exe_supprime: false,
            sans_parent: false,
            autre_session: true,
        };
        assert!(!autre.orphelin());
        let r = rapport(std::slice::from_ref(&autre), &Usage::default(), false);
        assert!(!r.contains("kill 30"), "{r}");
        assert!(r.contains("30"), "{r}");
        // sur un binaire supprimé, il redevient orphelin
        let perime = Constat {
            exe_supprime: true,
            ..autre.clone()
        };
        assert!(perime.orphelin());
        // session imbriquée sans index servi : dit, pas « arrêté »
        let imb = rapport(std::slice::from_ref(&autre), &Usage::default(), true);
        assert!(imb.contains("index.paths"), "{imb}");
        let vide = rapport(&[], &Usage::default(), true);
        assert!(vide.contains("index.paths"), "{vide}");
        assert!(!vide.contains(":f ou"), "{vide}");
    }

    fn vraie() -> Lieu {
        Lieu::Instance("vraie".into())
    }

    fn imbriquee() -> Lieu {
        Lieu::Instance("imbriquee".into())
    }

    /// Un démon sain : lancé par un hyprdesk vivant, dans `lieu`.
    fn sain(lieu: Lieu) -> Candidat {
        Candidat {
            exe_supprime: false,
            proprietaire: Some(100),
            proprietaire_vivant: true,
            lieu: Some(lieu),
            lieu_vivant: true,
        }
    }

    #[test]
    fn l_index_d_une_autre_session_vivante_est_laisse() {
        // l'index de la vraie session vu depuis l'imbriquée, et l'inverse
        assert_eq!(doublon(&sain(vraie()), Some(&imbriquee())), None);
        assert_eq!(doublon(&sain(imbriquee()), Some(&vraie())), None);
        // lancé à la main dans une autre session encore ouverte
        let main = Candidat {
            proprietaire: None,
            proprietaire_vivant: false,
            ..sain(vraie())
        };
        assert_eq!(doublon(&main, Some(&imbriquee())), None);
        // lancé hors de Hyprland (unité systemd, TTY) : socket de repli à part
        let hors = Candidat {
            lieu: None,
            ..main.clone()
        };
        assert_eq!(doublon(&hors, Some(&vraie())), None);
    }

    #[test]
    fn meme_session_et_orphelins_arretes() {
        assert_eq!(
            doublon(&sain(vraie()), Some(&vraie())),
            Some(Motif::MemeSession)
        );
        // deux démons hors de Hyprland : même socket de repli
        let hors = Candidat {
            lieu: None,
            ..sain(vraie())
        };
        assert_eq!(doublon(&hors, None), Some(Motif::MemeSession));
        // même socket fixée par HYPRDESK_INDEX_SOCK ; une autre : laissé
        let sock = Candidat {
            lieu: Some(Lieu::Socket("/r/a.sock".into())),
            ..sain(vraie())
        };
        assert_eq!(
            doublon(&sock, Some(&Lieu::Socket("/r/a.sock".into()))),
            Some(Motif::MemeSession)
        );
        assert_eq!(doublon(&sock, Some(&vraie())), None);
        // propriétaire mort, même dans une autre session
        let orphelin = Candidat {
            proprietaire_vivant: false,
            ..sain(vraie())
        };
        assert_eq!(
            doublon(&orphelin, Some(&imbriquee())),
            Some(Motif::ProprietaireMort)
        );
        // binaire supprimé : arrêté où qu'il soit
        let ancien = Candidat {
            exe_supprime: true,
            ..sain(vraie())
        };
        assert_eq!(
            doublon(&ancien, Some(&imbriquee())),
            Some(Motif::BinaireSupprime)
        );
        // lancé à la main dans une session fermée depuis
        let ferme = Candidat {
            proprietaire: None,
            proprietaire_vivant: false,
            lieu_vivant: false,
            ..sain(imbriquee())
        };
        assert_eq!(doublon(&ferme, Some(&vraie())), Some(Motif::SessionFermee));
        // session fermée mais lanceur vivant : il s'arrêtera avec lui
        let suivi = Candidat {
            lieu_vivant: false,
            ..sain(imbriquee())
        };
        assert_eq!(doublon(&suivi, Some(&vraie())), None);
    }

    #[test]
    fn lieu_lu_dans_l_environnement() {
        let env = cmd(&[
            "HOME=/home/j",
            "HYPRLAND_INSTANCE_SIGNATURE=abc_123",
            "XDG_RUNTIME_DIR=/run/user/1000",
        ]);
        assert_eq!(
            lieu_de_environ(&env),
            Some(Lieu::Instance("abc_123".into()))
        );
        assert_eq!(
            var_de(&env, "XDG_RUNTIME_DIR").as_deref(),
            Some("/run/user/1000")
        );
        // préfixe d'un autre nom : pas confondu
        assert_eq!(var_de(&cmd(&["HOMEX=1"]), "HOME"), None);
        // la socket fixée l'emporte ; vide : absente
        let sock = cmd(&[
            "HYPRLAND_INSTANCE_SIGNATURE=abc",
            "HYPRDESK_INDEX_SOCK=/t/i.sock",
        ]);
        assert_eq!(
            lieu_de_environ(&sock),
            Some(Lieu::Socket("/t/i.sock".into()))
        );
        let vide = cmd(&["HYPRDESK_INDEX_SOCK=", "HYPRLAND_INSTANCE_SIGNATURE="]);
        assert_eq!(lieu_de_environ(&vide), None);
        assert_eq!(lieu_de_environ(b""), None);
    }

    #[test]
    fn instance_vivante_par_son_verrou() {
        assert_eq!(pid_de_verrou_hyprland("8480\nwayland-1\n"), Some(8480));
        assert_eq!(pid_de_verrou_hyprland(""), None);
        let dir = std::env::temp_dir().join(format!("hd-instance-{}", std::process::id()));
        let inst = session::dossier_de(dir.clone(), "sig");
        std::fs::create_dir_all(&inst).expect("dossier");
        // nous-mêmes en guise de compositeur : vivant
        std::fs::write(
            inst.join("hyprland.lock"),
            format!("{}\nwayland-9\n", std::process::id()),
        )
        .expect("verrou");
        assert!(instance_vivante(&dir, "sig"));
        assert!(!instance_vivante(&dir, "autre"));
        // compositeur mort
        let mut enfant = std::process::Command::new("true").spawn().expect("true");
        let mort = enfant.id();
        let _ = enfant.wait();
        std::fs::write(inst.join("hyprland.lock"), format!("{mort}\nwayland-9\n")).expect("verrou");
        assert!(!instance_vivante(&dir, "sig"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sorties_d_une_session_imbriquee() {
        assert!(sorties_imbriquees(&["WAYLAND-1"]));
        assert!(sorties_imbriquees(&["X11-1", "WAYLAND-2"]));
        assert!(!sorties_imbriquees(&["DP-1", "HDMI-A-1"]));
        // un écran physique de plus : vraie session
        assert!(!sorties_imbriquees(&["WAYLAND-1", "eDP-1"]));
        // aucun écran relevé : rien ne permet de dire imbriquée
        assert!(!sorties_imbriquees::<&str>(&[]));
        assert!(!sorties_imbriquees(&["HEADLESS-1"]));
    }

    #[test]
    fn attente_d_un_processus_mort() {
        // un enfant qui sort tout de suite : mort au plus tard au délai
        let mut enfant = std::process::Command::new("true").spawn().expect("true");
        let pid = enfant.id();
        let _ = enfant.wait();
        assert_eq!(attendre_fin(pid, Duration::from_secs(5)), Fin::Morte);
        // nous-mêmes : vivants
        assert_eq!(
            attendre_fin(std::process::id(), Duration::from_millis(50)),
            Fin::Vivante
        );
    }
}
