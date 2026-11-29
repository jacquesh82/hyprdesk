//! Suivi en direct de la sauvegarde (MLG-460) : progression d'une copie lue
//! dans le flux `--json` de restic, arrêt propre, historique, prochaine copie,
//! vérification du dépôt, liste effective des dossiers sauvegardés (réglage
//! `backup.sources` et sélections de HyprFiles), diagnostic du trousseau.
//!
//! Tout passe par l'état partagé (`state.json`) que lisent la page Réglages →
//! Sauvegarde, le module de barre et `hyprdesk backup status` : une copie
//! lancée par le minuteur, la barre, la page ou HyprFiles se voit et s'arrête
//! de la même façon.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::i18n::tr;

use super::{
    PHASE_CHECK, PHASE_FORGET, RESULT_INTERRUPTED, RESULT_OK, RESULT_PARTIAL, Record, Running,
};

/// Durée lisible : « 42 s », « 3 min 05 s », « 1 h 07 min ».
pub fn duration_text(seconds: u64) -> String {
    if seconds < 60 {
        crate::tr!("{n} s", n = seconds)
    } else if seconds < 3600 {
        crate::tr!(
            "{m} min {s} s",
            m = seconds / 60,
            s = format!("{:02}", seconds % 60)
        )
    } else {
        crate::tr!(
            "{h} h {m} min",
            h = seconds / 3600,
            m = format!("{:02}", (seconds % 3600) / 60)
        )
    }
}

/// Débit moyen (octets par seconde) depuis le début.
pub fn rate(bytes_done: u64, elapsed: i64) -> Option<u64> {
    (elapsed > 0 && bytes_done > 0).then(|| bytes_done / elapsed as u64)
}

/// Ce que fait la copie en cours.
pub fn phase_text(phase: &str) -> &'static str {
    match phase {
        PHASE_FORGET => tr("Nettoyage des anciennes copies"),
        PHASE_CHECK => tr("Vérification du dépôt"),
        _ => tr("Copie en cours"),
    }
}

/// Qui a lancé la copie.
pub fn origin_text(origin: &str) -> &'static str {
    match origin {
        "timer" => tr("minuteur"),
        "settings" => tr("Réglages"),
        "bar" => tr("barre"),
        "hyprfiles" => tr("HyprFiles"),
        _ => tr("ligne de commande"),
    }
}

/// Lignes de la progression d'une copie en cours, à l'instant `now` :
/// phase, fichiers et octets, débit et temps, fichier en cours.
pub fn progress_lines(r: &Running, now: i64) -> Vec<String> {
    let elapsed = (now - r.started).max(0);
    let mut out = vec![crate::tr!(
        "{p} : {n} % (lancée par {o})",
        p = phase_text(&r.phase),
        n = (r.percent.clamp(0.0, 1.0) * 100.0).round() as i64,
        o = origin_text(&r.origin)
    )];
    if r.phase != PHASE_CHECK && (r.total_files > 0 || r.total_bytes > 0) {
        out.push(crate::tr!(
            "{f} / {tf} fichiers · {b} / {tb}",
            f = r.files_done,
            tf = r.total_files,
            b = super::size_text(r.bytes_done),
            tb = super::size_text(r.total_bytes)
        ));
    }
    let mut times = crate::tr!("{t} écoulées", t = duration_text(elapsed as u64));
    if let Some(left) = r.seconds_remaining {
        times += &crate::tr!(", encore {t}", t = duration_text(left));
    }
    if let Some(v) = rate(r.bytes_done, elapsed) {
        times += &crate::tr!(" · {v}/s", v = super::size_text(v));
    }
    out.push(times);
    if let Some(c) = &r.current {
        out.push(crate::tr!("Fichier : {f}", f = c));
    }
    out
}

/// Libellé du résultat d'une copie de l'historique.
pub fn result_text(r: &Record) -> &'static str {
    match (r.kind.as_str(), r.result.as_str()) {
        (PHASE_CHECK, RESULT_OK) => tr("dépôt sain"),
        (PHASE_CHECK, RESULT_INTERRUPTED) => tr("vérification interrompue"),
        (PHASE_CHECK, _) => tr("vérification en échec"),
        (_, RESULT_OK) => tr("réussie"),
        (_, RESULT_PARTIAL) => tr("réussie, fichiers illisibles"),
        (_, RESULT_INTERRUPTED) => tr("interrompue"),
        _ => tr("échec"),
    }
}

/// Une ligne de l'historique : date locale, durée, ajouté, résultat.
pub fn record_line(r: &Record) -> String {
    let date = chrono::DateTime::from_timestamp(r.started, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let mut s = format!(
        "{date} · {} · {}",
        duration_text((r.ended - r.started).max(0) as u64),
        result_text(r)
    );
    if r.kind != PHASE_CHECK && r.added > 0 {
        s += &crate::tr!(" · {a} ajoutés", a = super::size_text(r.added));
    }
    s
}

// ---------------------------------------------------------------------------
// Trousseau : présence du mot de passe, ou la vraie cause de son absence

/// Ce que le trousseau répond pour le mot de passe d'un dépôt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keyring {
    Present,
    /// Aucune entrée pour ce dépôt (jamais créé ni relié, ou effacé).
    Missing,
    /// L'entrée existe mais le trousseau est verrouillé.
    Locked,
    /// Aucun Secret Service ne répond sur le bus de la session.
    Unreachable(String),
    /// `secret-tool` absent (paquet libsecret).
    NoTool,
    /// L'entrée existe, déverrouillée, mais son secret n'a pas pu être lu.
    Unreadable(String),
}

/// Réponse de `busctl … SearchItems` : `aoao 1 "/org/…/1" 0` donne
/// (déverrouillés, verrouillés).
pub fn parse_search_items(out: &str) -> Option<(usize, usize)> {
    let mut it = out.split_whitespace();
    if it.next()? != "aoao" {
        return None;
    }
    let unlocked: usize = it.next()?.parse().ok()?;
    for _ in 0..unlocked {
        it.next()?;
    }
    let locked: usize = it.next()?.parse().ok()?;
    Some((unlocked, locked))
}

/// Cause d'un `secret-tool lookup` sans réponse, d'après son message
/// d'erreur et la recherche des entrées sur le bus (`None` : busctl absent).
pub fn classify(stderr: &str, search: Option<Result<(usize, usize), String>>) -> Keyring {
    let first = stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .trim_start_matches("secret-tool:")
        .trim()
        .to_string();
    match search {
        Some(Ok((0, 0))) => Keyring::Missing,
        Some(Ok((0, _))) => Keyring::Locked,
        Some(Ok(_)) => Keyring::Unreadable(first),
        Some(Err(e)) => Keyring::Unreachable(e),
        None if first.is_empty() => Keyring::Missing,
        None => Keyring::Unreachable(first),
    }
}

fn search_items(attrs: &[String]) -> Option<Result<(usize, usize), String>> {
    let out = Command::new("busctl")
        .args([
            "--user",
            "call",
            "org.freedesktop.secrets",
            "/org/freedesktop/secrets",
            "org.freedesktop.Secret.Service",
            "SearchItems",
            "a{ss}",
            "2",
        ])
        .args(attrs)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    Some(if out.status.success() {
        parse_search_items(&text(&out.stdout)).ok_or_else(|| text(&out.stdout))
    } else {
        Err(text(&out.stderr))
    })
}

/// Le mot de passe du dépôt est-il lisible, et sinon pourquoi ? Le secret
/// lui-même n'est jamais gardé ni montré.
pub fn keyring(repo: &str) -> Keyring {
    let attrs = super::keyring_attrs(repo);
    let out = match Command::new("secret-tool")
        .arg("lookup")
        .args(&attrs)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(_) => return Keyring::NoTool,
    };
    if out.status.success() && !out.stdout.trim_ascii().is_empty() {
        return Keyring::Present;
    }
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    drop(out);
    classify(&stderr, search_items(&attrs))
}

/// Programme qui tient le Secret Service (`mymfa`, `gnome-keyring-d`…).
pub fn keyring_owner() -> Option<String> {
    let out = Command::new("busctl")
        .args(["--user", "status", "org.freedesktop.secrets"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse_comm(&String::from_utf8_lossy(&out.stdout))
}

/// `Comm=` de `busctl status`.
pub fn parse_comm(status: &str) -> Option<String> {
    status
        .lines()
        .find_map(|l| l.strip_prefix("Comm="))
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
}

impl Keyring {
    /// La vraie cause et quoi faire (`None` : le mot de passe est là).
    /// `owner` : programme qui tient le Secret Service, s'il est connu.
    pub fn problem(&self, repo: &str, owner: Option<&str>) -> Option<String> {
        let owner = owner.unwrap_or("Secret Service");
        Some(match self {
            Keyring::Present => return None,
            Keyring::Missing => crate::tr!(
                "Aucun mot de passe au trousseau pour le dépôt {r} : dans Réglages → Sauvegarde, « Créer le dépôt » ou « Relier » avec son mot de passe ; le minuteur reprend ensuite de lui-même",
                r = repo
            ),
            Keyring::Locked => crate::tr!(
                "Trousseau verrouillé ({o}) : déverrouillez-le, puis Réessayer ; les copies suivantes passeront d'elles-mêmes",
                o = owner
            ),
            Keyring::Unreachable(e) => crate::tr!(
                "Trousseau injoignable : aucun Secret Service ne répond sur le bus de la session ({e}) ; démarrez-le (myMFA, gnome-keyring, KeePassXC), puis Réessayer",
                e = e
            ),
            Keyring::NoTool => tr(
                "secret-tool absent (paquet libsecret) : le mot de passe du dépôt ne peut pas être lu",
            )
            .to_string(),
            Keyring::Unreadable(e) => crate::tr!(
                "Mot de passe du dépôt illisible dans le trousseau ({o} : {e}) : reliez de nouveau la destination dans Réglages → Sauvegarde",
                o = owner,
                e = e
            ),
        })
    }

    /// Cause définitive : rien ne changera sans un geste de l'utilisateur
    /// (le minuteur attend alors que le dépôt soit relié).
    pub fn missing(&self) -> bool {
        matches!(self, Keyring::Missing)
    }
}

// ---------------------------------------------------------------------------
// Dossiers sauvegardés : réglage `backup.sources` et sélections de HyprFiles

/// D'où vient un dossier sauvegardé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceOrigin {
    /// `backup.sources` (Réglages → Sauvegarde).
    Settings,
    /// Ajouté depuis HyprFiles (`selected-sources.json`).
    HyprFiles,
}

/// Un dossier (ou fichier) de la liste effective.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub path: PathBuf,
    pub origin: SourceOrigin,
    /// Déjà compris dans ce dossier, sauvegardé lui aussi.
    pub covered_by: Option<PathBuf>,
    /// N'existe plus sur le disque.
    pub missing: bool,
    /// Sous un dossier marqué `.nobackup`.
    pub excluded: bool,
}

impl Source {
    /// Passé tel quel à restic (une sélection de HyprFiles déjà couverte,
    /// absente ou exclue ne l'est pas).
    pub fn passed(&self) -> bool {
        self.origin == SourceOrigin::Settings
            || (self.covered_by.is_none() && !self.missing && !self.excluded)
    }
}

/// Liste effective : les dossiers du réglage puis les sélections de
/// HyprFiles (sans doublon), chacun avec le dossier qui le couvre déjà.
pub fn effective_sources(
    settings: &[PathBuf],
    selections: &[PathBuf],
    exists: impl Fn(&Path) -> bool,
    nobackup: impl Fn(&Path) -> bool,
) -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    let entries = settings
        .iter()
        .map(|p| (p, SourceOrigin::Settings))
        .chain(selections.iter().map(|p| (p, SourceOrigin::HyprFiles)));
    for (p, origin) in entries {
        if out.iter().any(|s| &s.path == p) {
            continue;
        }
        out.push(Source {
            path: p.clone(),
            origin,
            covered_by: None,
            missing: !exists(p),
            excluded: nobackup(p),
        });
    }
    let paths: Vec<PathBuf> = out.iter().map(|s| s.path.clone()).collect();
    for s in &mut out {
        s.covered_by = paths
            .iter()
            .filter(|o| *o != &s.path && s.path.starts_with(o))
            .min_by_key(|o| o.components().count())
            .cloned();
    }
    out
}

/// Un dossier est-il sous un dossier marqué `.nobackup` ?
pub fn under_nobackup(p: &Path) -> bool {
    p.ancestors().any(|a| a.join(super::NOBACKUP).exists())
}

/// Liste effective pour ces réglages, et l'erreur de lecture du registre de
/// HyprFiles s'il y en a une.
pub fn sources(o: &super::Options) -> (Vec<Source>, Option<String>) {
    let home = super::home();
    let (selected, error) = match super::selections::list(o) {
        Ok(v) => (v, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    (
        effective_sources(
            &o.source_paths(&home),
            &selected,
            |p| std::fs::symlink_metadata(p).is_ok(),
            under_nobackup,
        ),
        error,
    )
}

/// Chemin montré : `~/…` sous le dossier personnel.
pub fn tilde(p: &Path, home: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => p.display().to_string(),
    }
}

/// D'où vient un dossier, en clair.
pub fn source_origin_text(o: SourceOrigin) -> &'static str {
    match o {
        SourceOrigin::Settings => tr("Réglages"),
        SourceOrigin::HyprFiles => tr("HyprFiles"),
    }
}

/// Ce qu'on dit d'un dossier au-delà de son chemin (`None` : rien à dire).
pub fn source_note(s: &Source, home: &Path) -> Option<String> {
    if let Some(c) = &s.covered_by {
        return Some(crate::tr!("déjà couvert par {p}", p = tilde(c, home)));
    }
    if s.missing {
        return Some(tr("introuvable : ignoré à la copie").to_string());
    }
    if s.excluded {
        return Some(crate::tr!(
            "exclu : un dossier parent contient {f}",
            f = super::NOBACKUP
        ));
    }
    None
}

/// Une ligne de la liste pour `hyprdesk backup status`.
pub fn source_line(s: &Source, home: &Path) -> String {
    let mut l = format!(
        "  {} ({})",
        tilde(&s.path, home),
        source_origin_text(s.origin)
    );
    if let Some(n) = source_note(s, home) {
        l += &format!(" — {n}");
    }
    l
}

// ---------------------------------------------------------------------------
// Minuteur : prochaine copie

/// `@1795946515` de `systemctl show --timestamp=unix`.
pub fn parse_unix_timestamp(s: &str) -> Option<i64> {
    s.trim().strip_prefix('@')?.parse().ok().filter(|t| *t > 0)
}

/// Prochaine copie prévue par le minuteur (horodatage Unix).
pub fn next_run() -> Option<i64> {
    let out = Command::new("systemctl")
        .args([
            "--user",
            "show",
            "--timestamp=unix",
            "-p",
            "NextElapseUSecRealtime",
            "--value",
            &format!("{}.timer", super::UNIT),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse_unix_timestamp(&String::from_utf8_lossy(&out.stdout))
}

/// « Prochaine copie : 2026-11-29 11:01 (dans 42 min) ».
pub fn next_text(next: i64, now: i64) -> String {
    let date = chrono::DateTime::from_timestamp(next, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    crate::tr!(
        "Prochaine copie : {d} (dans {t})",
        d = date,
        t = duration_text((next - now).max(0) as u64)
    )
}

// ---------------------------------------------------------------------------
// Arrêt propre

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CHILD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// SIGTERM ou SIGINT reçu par la copie : restic reçoit SIGINT, qui le fait
/// finir proprement (verrou du dépôt retiré, code 130).
extern "C" fn on_stop(_: libc::c_int) {
    use std::sync::atomic::Ordering::SeqCst;
    STOP.store(true, SeqCst);
    let c = CHILD.load(SeqCst);
    if c != 0 {
        // SAFETY: kill est sûr dans un gestionnaire de signal.
        unsafe {
            libc::kill(c as libc::pid_t, libc::SIGINT);
        }
    }
}

/// La copie de ce processus attrape SIGTERM (`hyprdesk backup stop`, arrêt
/// du service par systemd) et SIGINT au lieu de mourir sur-le-champ.
pub(super) fn catch_stop() {
    let h = on_stop as extern "C" fn(libc::c_int) as libc::sighandler_t;
    // SAFETY: gestionnaire réduit à des opérations atomiques et kill(2).
    unsafe {
        libc::signal(libc::SIGTERM, h);
        libc::signal(libc::SIGINT, h);
    }
}

/// Processus restic suivi (0 : aucun). Arrêt déjà demandé : il le reçoit.
pub(super) fn track(pid: Option<u32>) {
    use std::sync::atomic::Ordering::SeqCst;
    let pid = pid.unwrap_or(0);
    CHILD.store(pid, SeqCst);
    if pid != 0 && STOP.load(SeqCst) {
        // SAFETY: simple envoi de signal à notre enfant.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGINT);
        }
    }
}

/// Un arrêt a été demandé à ce processus.
pub(super) fn stop_requested() -> bool {
    STOP.load(std::sync::atomic::Ordering::SeqCst)
}

/// Arrête la copie (ou la vérification) en cours, d'où qu'elle vienne :
/// SIGTERM à son processus, qui arrête restic proprement et note la copie
/// « interrompue ». Attend sa fin (2 min au plus).
pub fn stop(o: &super::Options) -> Result<String, String> {
    let st = super::load_state(o);
    let Some(r) = st.running.clone() else {
        return Ok(tr("Aucune copie en cours").into());
    };
    if !super::copy_alive(r.pid) {
        // Processus disparu sans finir d'écrire l'état : noté interrompu.
        super::update_state(o, |s| {
            if s.running.as_ref().is_some_and(|x| x.pid == r.pid) {
                interrupted(s, &r, tr("processus de la copie disparu"));
            }
        });
        return Ok(tr(
            "Aucune copie en cours (la précédente, arrêtée sans finir, est notée interrompue)",
        )
        .into());
    }
    // SAFETY: le pid est vérifié comme une copie de hyprdesk (copy_alive).
    if unsafe { libc::kill(r.pid as libc::pid_t, libc::SIGTERM) } != 0 {
        return Err(crate::tr!(
            "arrêt impossible : {e}",
            e = std::io::Error::last_os_error().to_string()
        ));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while super::copy_alive(r.pid) {
        if std::time::Instant::now() > deadline {
            return Err(crate::tr!(
                "la copie (pid {p}) ne s'arrête pas après 2 min",
                p = r.pid
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(tr("Copie arrêtée proprement : dépôt déverrouillé, copie notée « interrompue »").into())
}

/// Note `r` comme interrompue dans l'état.
pub(super) fn interrupted(s: &mut super::State, r: &Running, message: &str) {
    let now = chrono::Utc::now().timestamp();
    s.running = None;
    s.last_interrupted = Some(now);
    s.record(Record {
        started: r.started,
        ended: now,
        kind: if r.phase == PHASE_CHECK {
            PHASE_CHECK.into()
        } else {
            super::PHASE_BACKUP.into()
        },
        origin: r.origin.clone(),
        result: RESULT_INTERRUPTED.into(),
        added: 0,
        files: r.files_done,
        message: message.to_string(),
    });
}

/// Origine d'une copie d'après les arguments (`--scheduled`, `--origin x`).
pub fn origin_arg(args: &[String]) -> String {
    if args.iter().any(|a| a == "--scheduled") {
        return "timer".into();
    }
    args.iter()
        .position(|a| a == "--origin")
        .and_then(|i| args.get(i + 1))
        .filter(|o| ["settings", "bar", "hyprfiles", "cli", "timer"].contains(&o.as_str()))
        .cloned()
        .unwrap_or_else(|| "cli".into())
}

/// Binaire que lance le service du minuteur : celui qui tourne, sauf s'il
/// a été remplacé depuis (« … (deleted) ») ou mis de côté sous un autre nom
/// pendant une installation (`.hyprdesk-…`) ; alors `~/.local/bin/hyprdesk`.
pub fn service_exe(current: &Path, home: &Path, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let name = current
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name == "hyprdesk" && exists(current) {
        return current.to_path_buf();
    }
    let installed = home.join(".local/bin/hyprdesk");
    if exists(&installed) {
        return installed;
    }
    let sibling = current.with_file_name("hyprdesk");
    if exists(&sibling) {
        sibling
    } else {
        current.to_path_buf()
    }
}

// ---------------------------------------------------------------------------
// Une copie, une vérification

/// Lit la sortie `--json` d'un processus restic suivi, ligne par ligne.
fn spawn_tracked(mut c: Command) -> Result<std::process::Child, String> {
    let child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    track(Some(child.id()));
    Ok(child)
}

/// Lit stderr en entier à côté (sinon restic peut bloquer sur un tube plein).
fn drain(child: &mut std::process::Child) -> Option<std::thread::JoinHandle<String>> {
    use std::io::Read;
    child.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            s
        })
    })
}

/// restic retire son verrou en s'arrêtant ; `unlock` ôte celui d'un restic
/// tué sans pouvoir le faire (verrous périmés seulement, jamais ceux d'un
/// restic vivant).
fn unlock(repo: &str) {
    let _ = super::restic(repo, &["unlock".into()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn last_line(s: &str) -> String {
    s.lines()
        .rfind(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .to_string()
}

fn lock_operation(o: &super::Options) -> Result<std::fs::File, String> {
    let dir = o.repository_state_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("operation.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => tr("Une sauvegarde est déjà en cours").into(),
        std::fs::TryLockError::Error(e) => e.to_string(),
    })?;
    Ok(lock)
}

/// Une copie : `backup` puis `forget --prune`. Progression, arrêt et
/// résultat dans l'état partagé ; un échec prévient aussi par une
/// notification, une copie arrêtée est notée « interrompue ».
pub fn run(o: &super::Options, origin: &str) -> Result<String, String> {
    use super::{
        Availability, Event, Exit, Failure, KIND_PASSWORD, PHASE_BACKUP, RESULT_FAILED, State,
        update_state,
    };
    use std::io::BufRead;
    let _operation = lock_operation(o)?;
    catch_stop();
    let me = std::process::id();
    let st = super::load_state(o);
    if let Some(r) = &st.running
        && r.pid != me
        && super::copy_alive(r.pid)
    {
        return Err(tr("Une sauvegarde est déjà en cours").into());
    }
    // Copie précédente disparue sans finir d'écrire l'état : interrompue.
    if let Some(r) = st.running.clone() {
        update_state(o, |s| {
            if s.running.as_ref().is_some_and(|x| x.pid == r.pid) {
                interrupted(s, &r, tr("processus de la copie disparu"));
            }
        });
    }
    let d = match o.destination(&super::home()) {
        Some(d) => d,
        None => return Err(super::ready(o).err().unwrap_or_default()),
    };
    if d.availability(&super::mounts()) == Availability::DiskAbsent {
        update_state(o, |s| s.waiting = Some(super::now()));
        return Ok(tr("Disque de sauvegarde absent : la copie attend son retour").into());
    }
    let repo = d.repository();
    let started = super::now();
    let fail = |message: String, kind: Option<&str>| -> Result<String, String> {
        update_state(o, |s: &mut State| {
            s.running = None;
            s.last_failure = Some(Failure {
                at: super::now(),
                message: message.clone(),
                repo: Some(repo.clone()),
                kind: kind.map(String::from),
            });
            s.record(Record {
                started,
                ended: super::now(),
                kind: PHASE_BACKUP.into(),
                origin: origin.into(),
                result: RESULT_FAILED.into(),
                message: message.clone(),
                ..Default::default()
            });
        });
        super::notify_failure(&message);
        Err(message)
    };
    let (list, selection_error) = sources(o);
    if let Some(e) = selection_error {
        return fail(e, None);
    }
    let mut paths = list
        .iter()
        .filter(|s| s.passed())
        .map(|s| &s.path)
        .peekable();
    if paths.peek().is_none() {
        return Ok(tr("Aucune source de sauvegarde disponible.").into());
    }
    if let Err(e) = super::ready(o) {
        return fail(e, None);
    }
    if let Some(p) = keyring(&repo).problem(&repo, keyring_owner().as_deref()) {
        return fail(p, Some(KIND_PASSWORD));
    }
    // Aucune autre copie ne tourne : le verrou d'un restic tué (arrêt brutal,
    // coupure) est ôté, sinon le nettoyage des anciennes copies échouerait.
    unlock(&repo);
    let skipped = list
        .iter()
        .filter(|s| s.origin == SourceOrigin::HyprFiles && s.covered_by.is_none() && s.missing)
        .count() as u64;
    let dir = o.repository_state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let exclude = dir.join("exclude.txt");
    if let Err(e) = std::fs::write(&exclude, o.exclude_file(&super::home())) {
        return fail(format!("{} : {e}", exclude.display()), None);
    }
    let mut r = Running {
        pid: me,
        started,
        phase: PHASE_BACKUP.into(),
        origin: origin.into(),
        ..Default::default()
    };
    let mut cmd = super::restic(&repo, &super::backup_args(&exclude));
    cmd.args(paths);
    let mut child = match spawn_tracked(cmd) {
        Ok(c) => c,
        Err(e) => return fail(e, None),
    };
    r.restic_pid = Some(child.id());
    update_state(o, |s| s.running = Some(r.clone()));
    let stderr = drain(&mut child);
    let mut summary = None;
    let mut exit_message = String::new();
    let mut unreadable = skipped;
    let mut saved_at = std::time::Instant::now();
    if let Some(out) = child.stdout.take() {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            match super::parse_event(&line) {
                Some(Event::Status {
                    percent,
                    files_done,
                    total_files,
                    bytes_done,
                    total_bytes,
                    seconds_remaining,
                    current,
                }) => {
                    r.percent = percent;
                    r.files_done = files_done;
                    r.total_files = total_files;
                    r.bytes_done = bytes_done;
                    r.total_bytes = total_bytes;
                    r.seconds_remaining = seconds_remaining;
                    if current.is_some() {
                        r.current = current;
                    }
                    if saved_at.elapsed() >= std::time::Duration::from_millis(900) {
                        update_state(o, |s| s.running = Some(r.clone()));
                        saved_at = std::time::Instant::now();
                    }
                }
                Some(Event::Error { .. }) => unreadable += 1,
                Some(Event::Summary(s)) => summary = Some(s),
                Some(Event::Exit { message, .. }) => exit_message = message,
                _ => {}
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string());
    track(None);
    let err_text = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
    let exit = Exit::of(status.ok().and_then(|s| s.code()));
    if stop_requested() || exit == Exit::Interrupted {
        unlock(&repo);
        update_state(o, |s| interrupted(s, &r, tr("arrêt demandé")));
        return Ok(tr("Sauvegarde interrompue : arrêtée proprement, dépôt déverrouillé").into());
    }
    if !exit.saved() {
        if exit_message.is_empty() {
            exit_message = last_line(&err_text);
        }
        let kind = (exit == Exit::WrongPassword).then_some(KIND_PASSWORD);
        return fail(exit.message(&exit_message), kind);
    }
    let mut msg = exit.message("");
    if let Some(s) = &summary {
        msg = crate::tr!(
            "{m} : {n} fichiers, {a} ajoutés",
            m = msg,
            n = s.total_files,
            a = super::size_text(s.data_added)
        );
    }
    if skipped != 0 {
        msg = crate::tr!(
            "{m} ({n} élément(s) sélectionné(s) indisponible(s))",
            m = msg,
            n = skipped
        );
    }
    // Rétention : un échec ou un arrêt ici ne défait pas la copie.
    r.phase = PHASE_FORGET.into();
    r.current = None;
    r.seconds_remaining = None;
    let forget = spawn_tracked(super::restic(&repo, &super::forget_args(o.keep)));
    r.restic_pid = forget.as_ref().ok().map(|c| c.id());
    update_state(o, |s| s.running = Some(r.clone()));
    let forget = forget.and_then(|c| c.wait_with_output().map_err(|e| e.to_string()));
    track(None);
    match forget {
        Ok(_) if stop_requested() => {
            msg = crate::tr!("{m} (nettoyage des anciennes copies interrompu)", m = msg)
        }
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            msg = crate::tr!(
                "{m} (nettoyage des anciennes copies : {e})",
                m = msg,
                e = super::failure(&out)
            )
        }
        Err(e) => msg = crate::tr!("{m} (nettoyage des anciennes copies : {e})", m = msg, e = e),
    }
    let ended = super::now();
    update_state(o, |s| {
        s.running = None;
        s.last_success = Some(ended);
        s.last_unreadable = unreadable;
        if let Some(sum) = &summary {
            s.last_snapshot = Some(sum.snapshot_id.clone());
            s.last_added = sum.data_added;
        }
        s.record(Record {
            started,
            ended,
            kind: PHASE_BACKUP.into(),
            origin: origin.into(),
            result: if exit == Exit::Partial {
                RESULT_PARTIAL.into()
            } else {
                RESULT_OK.into()
            },
            added: summary.as_ref().map_or(0, |s| s.data_added),
            files: summary.as_ref().map_or(0, |s| s.total_files),
            message: msg.clone(),
        });
    });
    Ok(msg)
}

/// `restic check` : le dépôt est-il sain ? Suivi et arrêtable comme une
/// copie, résultat dans l'historique.
pub fn check(o: &super::Options, origin: &str) -> Result<String, String> {
    use super::{Exit, RESULT_FAILED, update_state};
    let _operation = lock_operation(o)?;
    catch_stop();
    let st = super::load_state(o);
    if let Some(r) = &st.running
        && super::copy_alive(r.pid)
    {
        return Err(tr("Une sauvegarde est déjà en cours").into());
    }
    let d = super::ready(o)?;
    let repo = d.repository();
    if let Some(p) = keyring(&repo).problem(&repo, keyring_owner().as_deref()) {
        return Err(p);
    }
    let started = super::now();
    let mut r = Running {
        pid: std::process::id(),
        started,
        phase: PHASE_CHECK.into(),
        origin: origin.into(),
        ..Default::default()
    };
    let child = spawn_tracked(super::restic(&repo, &["check".into()]))?;
    r.restic_pid = Some(child.id());
    update_state(o, |s| s.running = Some(r.clone()));
    let out = child.wait_with_output().map_err(|e| e.to_string());
    track(None);
    let exit = Exit::of(out.as_ref().ok().and_then(|o| o.status.code()));
    if stop_requested() || exit == Exit::Interrupted {
        unlock(&repo);
        update_state(o, |s| interrupted(s, &r, tr("arrêt demandé")));
        return Ok(tr("Vérification interrompue").into());
    }
    let (ok, message) = match &out {
        Ok(o) if o.status.success() => (true, tr("Dépôt vérifié : aucune erreur").to_string()),
        Ok(o) => (false, super::failure(o)),
        Err(e) => (false, e.clone()),
    };
    update_state(o, |s| {
        s.running = None;
        s.record(Record {
            started,
            ended: super::now(),
            kind: PHASE_CHECK.into(),
            origin: origin.into(),
            result: if ok { RESULT_OK } else { RESULT_FAILED }.into(),
            message: message.clone(),
            ..Default::default()
        });
    });
    if ok { Ok(message) } else { Err(message) }
}

/// `hyprdesk backup status --follow` : la progression, une ligne par
/// changement, jusqu'à la fin de la copie ; puis le résumé.
pub fn follow(o: &super::Options) {
    let mut last = String::new();
    // Copie lancée à l'instant : on lui laisse 5 s pour apparaître.
    let wait = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let st = super::load_state(o);
        let now = super::now();
        match st.running.as_ref().filter(|r| super::copy_alive(r.pid)) {
            Some(r) => {
                let line = progress_lines(r, now).join(" · ");
                if line != last {
                    println!("{line}");
                    last = line;
                }
            }
            None if last.is_empty() && std::time::Instant::now() < wait => {}
            None => {
                println!("{}", super::summary_text(&super::summary(o), now));
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Lignes ajoutées à `hyprdesk backup status` : copie en cours, prochaine
/// copie, dossiers sauvegardés (avec leur origine), dernières copies.
pub fn status_lines(o: &super::Options) -> Vec<String> {
    let st = super::load_state(o);
    let now = super::now();
    let home = super::home();
    let mut out = Vec::new();
    if let Some(r) = st.running.as_ref().filter(|r| super::copy_alive(r.pid)) {
        out.extend(progress_lines(r, now));
        out.push(tr("Arrêter : hyprdesk backup stop").to_string());
    }
    if super::timer_active()
        && let Some(n) = next_run()
    {
        out.push(next_text(n, now));
    }
    let (list, error) = sources(o);
    out.push(tr("Dossiers sauvegardés :").to_string());
    out.extend(list.iter().map(|s| source_line(s, &home)));
    if let Some(e) = error {
        out.push(crate::tr!(
            "  sélections de HyprFiles illisibles : {e}",
            e = e
        ));
    } else if !list.iter().any(Source::passed) {
        out.push(format!(
            "  {}",
            tr("Aucune source de sauvegarde disponible.")
        ));
    }
    if !st.history.is_empty() {
        out.push(tr("Dernières copies :").to_string());
        for r in st.recent(5) {
            out.push(format!("  {}", record_line(r)));
            if matches!(r.result.as_str(), "failed" | "interrupted") && !r.message.is_empty() {
                out.push(format!("    {}", r.message));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recherche_du_trousseau_sur_le_bus() {
        assert_eq!(
            parse_search_items(r#"aoao 1 "/org/freedesktop/secrets/collection/login/fe24" 0"#),
            Some((1, 0))
        );
        assert_eq!(parse_search_items("aoao 0 0"), Some((0, 0)));
        assert_eq!(parse_search_items(r#"aoao 0 2 "/a" "/b""#), Some((0, 2)));
        assert_eq!(parse_search_items("Call failed: x"), None);
        assert_eq!(parse_search_items(""), None);
    }

    /// MLG-460 : le trousseau dit la vraie cause d'un mot de passe illisible,
    /// au lieu de « absent » pour tout.
    #[test]
    fn cause_d_un_mot_de_passe_illisible() {
        assert_eq!(classify("", Some(Ok((0, 0)))), Keyring::Missing);
        assert_eq!(classify("", Some(Ok((0, 1)))), Keyring::Locked);
        assert_eq!(
            classify("secret-tool: Prompt dismissed\n", Some(Ok((1, 0)))),
            Keyring::Unreadable("Prompt dismissed".into())
        );
        assert_eq!(
            classify(
                "",
                Some(Err("Call failed: The name is not activatable".into()))
            ),
            Keyring::Unreachable("Call failed: The name is not activatable".into())
        );
        // busctl absent : d'après le message de secret-tool seul.
        assert_eq!(classify("", None), Keyring::Missing);
        assert_eq!(
            classify(
                "secret-tool: Cannot autolaunch D-Bus without X11 $DISPLAY",
                None
            ),
            Keyring::Unreachable("Cannot autolaunch D-Bus without X11 $DISPLAY".into())
        );
        let repo = "/run/media/u/T7/hyprdesk-sauvegarde";
        assert_eq!(Keyring::Present.problem(repo, None), None);
        assert!(Keyring::Missing.problem(repo, None).unwrap().contains(repo));
        assert!(
            Keyring::Locked
                .problem(repo, Some("mymfa"))
                .unwrap()
                .contains("mymfa")
        );
        let u = Keyring::Unreachable("nope".into())
            .problem(repo, None)
            .unwrap();
        assert!(u.contains("nope"), "{u}");
        assert!(Keyring::Missing.missing());
        assert!(!Keyring::Locked.missing());
        assert_eq!(
            parse_comm("PID=1112\nComm=mymfa\nCommandLine=x\n").as_deref(),
            Some("mymfa")
        );
        assert_eq!(parse_comm("PID=1\n"), None);
    }

    /// MLG-460 : la liste effective dit d'où vient chaque dossier, et ce
    /// qu'un autre couvre déjà (~/Pictures sous ~), sans erreur.
    #[test]
    fn dossiers_effectifs() {
        let home = PathBuf::from("/home/u");
        let pics = home.join("Pictures");
        let gone = PathBuf::from("/srv/parti");
        let hidden = home.join("tmp/x");
        let srv = PathBuf::from("/srv/photos");
        let list = effective_sources(
            std::slice::from_ref(&home),
            &[
                pics.clone(),
                home.clone(),
                srv.clone(),
                gone.clone(),
                hidden.clone(),
                srv.join("2026"),
            ],
            |p| p != gone,
            |p| p == hidden,
        );
        let paths: Vec<&Path> = list.iter().map(|s| s.path.as_path()).collect();
        // Doublon du réglage écarté ; l'ordre est gardé.
        assert_eq!(
            paths,
            [
                home.as_path(),
                pics.as_path(),
                srv.as_path(),
                gone.as_path(),
                hidden.as_path(),
                srv.join("2026").as_path()
            ]
        );
        assert_eq!(list[0].origin, SourceOrigin::Settings);
        assert_eq!(list[0].covered_by, None);
        assert_eq!(list[1].origin, SourceOrigin::HyprFiles);
        assert_eq!(list[1].covered_by.as_deref(), Some(home.as_path()));
        assert!(!list[1].passed(), "déjà dans ~");
        assert!(list[2].passed());
        assert!(list[3].missing && !list[3].passed());
        assert_eq!(list[4].covered_by.as_deref(), Some(home.as_path()));
        assert!(list[4].excluded);
        // Couvert par une autre sélection de HyprFiles.
        assert_eq!(list[5].covered_by.as_deref(), Some(srv.as_path()));
        assert_eq!(
            source_note(&list[1], &home).as_deref(),
            Some(crate::tr!("déjà couvert par {p}", p = "~").as_str())
        );
        assert_eq!(source_note(&list[2], &home), None);
        assert!(source_line(&list[1], &home).contains("~/Pictures"));
        assert_eq!(tilde(&home, &home), "~");
        assert_eq!(tilde(&srv, &home), "/srv/photos");
        // Sans réglage ni sélection : rien (le réglage par défaut est ~).
        assert!(effective_sources(&[], &[], |_| true, |_| false).is_empty());
    }

    #[test]
    fn prochaine_copie_et_binaire_du_service() {
        assert_eq!(parse_unix_timestamp("@1795946515\n"), Some(1_795_946_515));
        assert_eq!(parse_unix_timestamp("n/a"), None);
        assert_eq!(parse_unix_timestamp("@0"), None);
        assert!(next_text(1_000 + 125, 1_000).contains('2'));
        let home = Path::new("/home/u");
        let installed = home.join(".local/bin/hyprdesk");
        let all = |_: &Path| true;
        let cur = Path::new("/opt/x/hyprdesk");
        assert_eq!(service_exe(cur, home, all), cur);
        // Binaire mis de côté pendant une installation : celui installé.
        let aside = Path::new("/home/u/.local/bin/.hyprdesk-running.aWSZJ1");
        assert_eq!(service_exe(aside, home, all), installed);
        let deleted = Path::new("/home/u/.local/bin/hyprdesk (deleted)");
        assert_eq!(service_exe(deleted, home, all), installed);
        let none = |_: &Path| false;
        assert_eq!(service_exe(aside, home, none), aside);
    }

    #[test]
    fn origine_d_une_copie() {
        let a = |v: &[&str]| origin_arg(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(a(&["run", "--scheduled"]), "timer");
        assert_eq!(a(&["run", "--origin", "hyprfiles"]), "hyprfiles");
        assert_eq!(a(&["run", "--origin", "n'importe"]), "cli");
        assert_eq!(a(&["run"]), "cli");
        assert_eq!(origin_text("timer"), tr("minuteur"));
    }

    #[test]
    fn progression_lisible() {
        assert_eq!(duration_text(42), crate::tr!("{n} s", n = 42));
        assert_eq!(
            duration_text(185),
            crate::tr!("{m} min {s} s", m = 3, s = "05")
        );
        assert_eq!(
            duration_text(3600 + 7 * 60),
            crate::tr!("{h} h {m} min", h = 1, m = "07")
        );
        assert_eq!(rate(1000, 10), Some(100));
        assert_eq!(rate(1000, 0), None);
        assert_eq!(rate(0, 10), None);
        let r = Running {
            pid: 1,
            started: 100,
            percent: 0.42,
            phase: super::super::PHASE_BACKUP.into(),
            origin: "timer".into(),
            files_done: 10,
            total_files: 40,
            bytes_done: 2048,
            total_bytes: 8192,
            seconds_remaining: Some(30),
            current: Some("/home/u/a.iso".into()),
            ..Default::default()
        };
        let l = progress_lines(&r, 110);
        assert_eq!(l.len(), 4, "{l:?}");
        assert!(l[0].contains("42"), "{}", l[0]);
        assert!(l[1].contains("10") && l[1].contains("40"), "{}", l[1]);
        assert!(l[3].contains("/home/u/a.iso"));
        // Vérification : ni fichiers ni octets.
        let c = Running {
            phase: PHASE_CHECK.into(),
            ..r.clone()
        };
        assert_eq!(progress_lines(&c, 110).len(), 3);
        let rec = Record {
            started: 0,
            ended: 95,
            kind: super::super::PHASE_BACKUP.into(),
            result: RESULT_INTERRUPTED.into(),
            ..Default::default()
        };
        assert!(record_line(&rec).contains(tr("interrompue")));
        assert_eq!(
            result_text(&Record {
                kind: PHASE_CHECK.into(),
                result: RESULT_OK.into(),
                ..Default::default()
            }),
            tr("dépôt sain")
        );
    }
}
