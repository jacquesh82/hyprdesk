//! Mise à jour de hyprdesk lui-même (MLG-506), quand il est installé depuis
//! un dépôt cloné (`git clone …` puis `scripts/install.sh`, ou
//! `install_nightly_build.sh`).
//!
//! Le démon relève à intervalle régulier (`self_update_hours`, 24 h par
//! défaut) la dernière release publiée sur GitHub (`releases/latest`, sans
//! brouillon ni préversion) et la compare à sa propre version. Selon
//! `self_update` :
//!
//! - `notify` (défaut) : une notification, une fois par version, avec
//!   « Mettre à jour » (la fenêtre de mise à jour, `hyprdesk install-wizard
//!   --update`, MLG-554 : avancement, bilan, mot de passe dans son terminal ;
//!   le terminal réglé sur `scripts/update.sh` si Hyprland ne la lance pas)
//!   et « Nouveautés » (la page de la release, navigateur par défaut) ;
//! - `install` : `scripts/update.sh --yes --optional-deps none --release X`
//!   lancé seul, une fois par version, par Hyprland (hors du cgroup de
//!   hyprdesk.service, qu'install.sh relance à la fin), les gestes root par
//!   pkexec ; le compte rendu est notifié par le démon suivant
//!   (`self-update-result`). Rien n'est tiré ni installé si la release n'est
//!   pas signée pour le commit de son tag, ce que vérifie cosign (MLG-804) :
//!   sans cosign, la version est proposée comme avec `notify` ;
//! - `off` : aucun relevé.
//!
//! Le dépôt est celui que `scripts/install.sh` a noté
//! (`~/.local/state/hyprdesk/install-root`), sinon celui de la compilation
//! (`CARGO_MANIFEST_DIR`, s'il existe encore) ; il doit avoir `.git` et
//! `scripts/update.sh`. Sans dépôt, rien n'est relevé : un hyprdesk installé
//! par un paquet de la distribution suit les mises à jour du système.
//!
//! État (`~/.local/state/hyprdesk/self-update`, lignes `clé=valeur`) :
//! `checked` (dernier relevé réussi, secondes Unix), `latest`, `url`,
//! `notified` et `launched` (dernière version notifiée, lancée), `error`.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Intervalle par défaut entre deux relevés, en heures.
pub const DEFAULT_HOURS: u32 = 24;
pub const MIN_HOURS: u32 = 1;
pub const MAX_HOURS: u32 = 720;

/// Attente après le démarrage du démon avant le premier relevé : la session
/// s'installe d'abord (réseau, agent polkit, serveur de notifications).
const STARTUP_DELAY: Duration = Duration::from_secs(90);
/// Plus longue attente d'une boucle : l'heure d'échéance est relue.
const MAX_SLEEP: Duration = Duration::from_secs(30 * 60);
/// Nouvel essai après un relevé en échec (réseau absent, GitHub injoignable).
const RETRY: Duration = Duration::from_secs(60 * 60);
/// Notification « disponible » suivie au plus ce temps (ses boutons).
const LISTEN: Duration = Duration::from_secs(7 * 24 * 3600);

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const ICON: &str = "system-software-update";

/// Ce que fait le démon d'une release plus récente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    Off,
    #[default]
    Notify,
    Install,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "off" | "false" | "no" | "non" | "aucun" => Mode::Off,
            "notify" | "on" | "true" | "notifier" => Mode::Notify,
            "install" | "auto" | "installer" => Mode::Install,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Notify => "notify",
            Mode::Install => "install",
        }
    }

    pub const ALL: [Mode; 3] = [Mode::Notify, Mode::Install, Mode::Off];
}

/// Heures bornées (`self_update_hours`).
pub fn clamp_hours(v: f64) -> u32 {
    if v.is_nan() {
        return DEFAULT_HOURS;
    }
    (v.round() as i64).clamp(MIN_HOURS as i64, MAX_HOURS as i64) as u32
}

/// Version de ce binaire.
pub fn installed() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `propriétaire/dépôt` sur GitHub, d'après `repository` de Cargo.toml.
fn repo() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git")
}

fn state_dir() -> PathBuf {
    crate::layout::state_dir()
}

fn state_path() -> PathBuf {
    state_dir().join("self-update")
}

/// Compte rendu d'une mise à jour lancée seule : `code=<n>` et `version=<v>`.
fn result_path() -> PathBuf {
    state_dir().join("self-update-result")
}

/// Journal de la dernière mise à jour lancée seule.
pub fn log_path() -> PathBuf {
    state_dir().join("self-update.log")
}

/// Un dossier est un dépôt cloné de hyprdesk qui sait se mettre à jour.
pub fn is_clone(dir: &Path) -> bool {
    dir.is_absolute() && dir.join(".git").exists() && dir.join("scripts/update.sh").is_file()
}

/// Le dépôt cloné d'où hyprdesk a été installé, s'il existe encore. Jamais
/// pour kinesis_desktop : `scripts/update.sh` poserait hyprdesk à sa place.
pub fn clone_dir() -> Option<PathBuf> {
    if hyprdesk_compositeur::bureau::paquet_kinesis() {
        return None;
    }
    let noted = std::fs::read_to_string(state_dir().join("install-root"))
        .ok()
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| !p.as_os_str().is_empty());
    noted
        .into_iter()
        .chain(std::iter::once(PathBuf::from(env!("CARGO_MANIFEST_DIR"))))
        .find(|d| is_clone(d))
}

/// Version `x.y.z[-pré][+build]` : nombres du cœur et préversion.
fn parse_version(v: &str) -> Option<(Vec<u64>, Option<&str>)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?;
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let nums: Option<Vec<u64>> = core.split('.').map(|n| n.parse().ok()).collect();
    let nums = nums.filter(|n| !n.is_empty())?;
    Some((nums, pre))
}

/// `latest` est plus récente que `current` (versions illisibles : non).
pub fn newer(latest: &str, current: &str) -> bool {
    let (Some((a, pa)), Some((b, pb))) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    let n = a.len().max(b.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    for i in 0..n {
        match at(&a, i).cmp(&at(&b, i)) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    match (pa, pb) {
        (None, Some(_)) => true,
        (Some(x), Some(y)) => x > y,
        _ => false,
    }
}

/// État mémorisé entre deux relevés (et deux démarrages du démon).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub checked: u64,
    pub latest: Option<String>,
    pub url: Option<String>,
    pub notified: Option<String>,
    pub launched: Option<String>,
    pub error: Option<String>,
}

impl State {
    pub fn parse(s: &str) -> Self {
        let mut st = State::default();
        for l in s.lines() {
            let Some((k, v)) = l.split_once('=') else {
                continue;
            };
            let v = v.trim();
            let some = || (!v.is_empty()).then(|| v.to_string());
            match k.trim() {
                "checked" => st.checked = v.parse().unwrap_or(0),
                "latest" => st.latest = some(),
                "url" => st.url = some(),
                "notified" => st.notified = some(),
                "launched" => st.launched = some(),
                "error" => st.error = some(),
                _ => {}
            }
        }
        st
    }

    pub fn render(&self) -> String {
        let clean = |s: &str| s.replace(['\n', '\r'], " ");
        let mut out = format!("checked={}\n", self.checked);
        for (k, v) in [
            ("latest", &self.latest),
            ("url", &self.url),
            ("notified", &self.notified),
            ("launched", &self.launched),
            ("error", &self.error),
        ] {
            if let Some(v) = v {
                out += &format!("{k}={}\n", clean(v));
            }
        }
        out
    }

    pub fn read() -> Self {
        Self::parse(&std::fs::read_to_string(state_path()).unwrap_or_default())
    }

    fn write(&self) {
        let dir = state_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = crate::policy::write_private(&state_path(), self.render().as_bytes()) {
            tracing::warn!(
                "{}",
                crate::tr!("mise à jour de hyprdesk : état : {e}", e = e)
            );
        }
    }

    /// Une release plus récente que ce binaire a été relevée.
    pub fn available(&self) -> Option<&str> {
        self.latest.as_deref().filter(|l| newer(l, installed()))
    }
}

/// Ce que montrent les Réglages (À propos).
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// Dépôt cloné ; `None` : installé autrement, rien n'est relevé.
    pub dir: Option<PathBuf>,
    pub state: State,
}

pub fn status() -> Status {
    Status {
        dir: clone_dir(),
        state: State::read(),
    }
}

/// Dernière release publiée.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// Lit la réponse de `releases/latest`.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| crate::tr!("réponse illisible : {e}", e = e))?;
    let tag = v["tag_name"]
        .as_str()
        .ok_or_else(|| crate::i18n::tr("aucune release publiée").to_string())?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if parse_version(&version).is_none() {
        return Err(crate::tr!("version de release illisible : {t}", t = tag));
    }
    let url = v["html_url"]
        .as_str()
        .filter(|u| u.starts_with("https://github.com/"))
        .map(String::from)
        .unwrap_or_else(|| format!("https://github.com/{}/releases/tag/{tag}", repo()));
    Ok(Release { version, url })
}

/// Relève la dernière release sur GitHub (curl, HTTPS seul, 20 s au plus).
pub async fn fetch_latest() -> Result<Release, String> {
    if !crate::launch::executable("curl") {
        return Err(crate::i18n::tr("curl absent : relevé impossible").to_string());
    }
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo());
    let mut cmd = tokio::process::Command::new("curl");
    cmd.args([
        "-fsSL",
        "--proto",
        "=https",
        "--max-time",
        "20",
        "-H",
        "Accept: application/vnd.github+json",
        "-A",
        concat!("hyprdesk/", env!("CARGO_PKG_VERSION")),
        &url,
    ]);
    let out = crate::processes::output(&mut cmd, Duration::from_secs(30))
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            crate::i18n::tr("GitHub injoignable").to_string()
        } else {
            err
        });
    }
    parse_release(&String::from_utf8_lossy(&out.stdout))
}

/// Relève maintenant et retient le résultat (Réglages, `hyprdesk
/// self-update`, boucle du démon).
pub async fn check_now() -> Status {
    let mut st = State::read();
    match fetch_latest().await {
        Ok(r) => {
            st.checked = unix_now();
            st.latest = Some(r.version);
            st.url = Some(r.url);
            st.error = None;
        }
        Err(e) => st.error = Some(e),
    }
    st.write();
    Status {
        dir: clone_dir(),
        state: st,
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Commande shell : `scripts/update.sh` dans un terminal, qui reste ouvert
/// sur le bilan.
pub fn terminal_command(terminal: &str, dir: &Path) -> String {
    let close = crate::i18n::tr("Entrée pour fermer…");
    let script = format!(
        "cd {} && ./scripts/update.sh; printf '\\n%s ' {}; read -r _",
        crate::launch::sh_quote(&dir.display().to_string()),
        crate::launch::sh_quote(close)
    );
    crate::launch::in_terminal(
        &crate::apps::terminal_command(terminal),
        &format!("sh -c {}", crate::launch::sh_quote(&script)),
    )
}

/// Ouvre `scripts/update.sh` dans un terminal (par Hyprland).
pub fn open_in_terminal(terminal: &str, dir: &Path) -> Result<(), String> {
    crate::hypr::exec(&terminal_command(terminal, dir)).map_err(|e| e.to_string())
}

/// Ce binaire, pour une commande lancée par Hyprland : son chemin sans le
/// « (deleted) » d'un binaire remplacé depuis son démarrage.
fn own_exe() -> String {
    std::env::current_exe()
        .map(|p| {
            let s = p.to_string_lossy();
            s.strip_suffix(" (deleted)").unwrap_or(&s).to_string()
        })
        .unwrap_or_else(|_| "hyprdesk".into())
}

/// Commande de la fenêtre de mise à jour (MLG-554) : update.sh conduit par
/// l'assistant d'installation, son avancement montré.
pub fn window_command(exe: &str, dir: &Path, version: Option<&str>) -> String {
    let q = |s: &str| crate::launch::sh_quote(s);
    let target = version
        .map(|v| format!(" --target {}", q(v)))
        .unwrap_or_default();
    format!(
        "{} install-wizard --update{target} --script-dir {}",
        q(exe),
        q(&dir.display().to_string())
    )
}

/// « Mettre à jour » (notification, À propos) : la fenêtre de mise à jour,
/// lancée par Hyprland (hors du cgroup de hyprdesk.service, qu'install.sh
/// relance en route) ; si Hyprland ne la lance pas, update.sh dans le
/// terminal réglé.
pub fn run_update(dir: &Path, version: Option<&str>, terminal: &str) -> Result<(), String> {
    crate::hypr::exec(&window_command(&own_exe(), dir, version))
        .map_err(|e| e.to_string())
        .or_else(|e| {
            tracing::warn!(
                "{}",
                crate::tr!("mise à jour de hyprdesk : fenêtre : {e}", e = e)
            );
            open_in_terminal(terminal, dir)
        })
}

/// Commande shell de la mise à jour lancée seule : journal, puis compte
/// rendu écrit d'un coup (renommage) pour le démon suivant.
pub fn background_command(dir: &Path, version: &str) -> String {
    let q = |p: &Path| crate::launch::sh_quote(&p.display().to_string());
    let result = result_path();
    let tmp = result.with_extension("tmp");
    let script = format!(
        "cd {dir} && HYPRDESK_ROOT_VIA=pkexec ./scripts/update.sh --yes --optional-deps none --release {v} </dev/null >{log} 2>&1; \
         printf 'code=%s\\nversion=%s\\n' \"$?\" {v} >{tmp} && mv -f {tmp} {result}",
        dir = q(dir),
        log = q(&log_path()),
        v = crate::launch::sh_quote(version),
        tmp = q(&tmp),
        result = q(&result),
    );
    format!("sh -c {}", crate::launch::sh_quote(&script))
}

/// Le programme qui vérifie la signature d'une release.
pub const VERIFIER: &str = "cosign";

/// La signature d'une release peut être vérifiée ici.
pub fn can_verify() -> bool {
    crate::apptheme::in_path(VERIFIER)
}

/// Ce que le démon fait vraiment : sans de quoi vérifier la signature, rien
/// ne s'installe seul, la version est proposée.
fn applied(mode: Mode, can_verify: bool) -> Mode {
    match mode {
        Mode::Install if !can_verify => Mode::Notify,
        m => m,
    }
}

/// Lance la mise à jour seule, hors du service (Hyprland l'exécute).
fn launch_background(dir: &Path, version: &str) -> Result<(), String> {
    let _ = std::fs::remove_file(result_path());
    crate::hypr::exec(&background_command(dir, version)).map_err(|e| e.to_string())
}

/// Compte rendu d'une mise à jour lancée seule : (code de sortie, version).
fn parse_result(s: &str) -> Option<(i32, String)> {
    let mut code = None;
    let mut version = String::new();
    for l in s.lines() {
        match l.split_once('=') {
            Some(("code", v)) => code = v.trim().parse().ok(),
            Some(("version", v)) => version = v.trim().to_string(),
            _ => {}
        }
    }
    Some((code?, version))
}

/// Notification par `org.freedesktop.Notifications` ; renvoie son
/// identifiant. `actions` : paires (clé, libellé).
async fn notify(
    proxy: &zbus::Proxy<'_>,
    summary: &str,
    body: &str,
    actions: &[(&str, &str)],
    timeout: i32,
) -> Option<u32> {
    let acts: Vec<&str> = actions.iter().flat_map(|(k, l)| [*k, *l]).collect();
    let mut hints: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> =
        std::collections::HashMap::new();
    hints.insert("category", zbus::zvariant::Value::from("x-hyprdesk.update"));
    hints.insert("desktop-entry", zbus::zvariant::Value::from("hyprdesk"));
    let r: zbus::Result<u32> = proxy
        .call(
            "Notify",
            &("hyprdesk", 0u32, ICON, summary, body, acts, hints, timeout),
        )
        .await;
    match r {
        Ok(id) => Some(id),
        Err(e) => {
            tracing::warn!(
                "{}",
                crate::tr!("mise à jour de hyprdesk : notification : {e}", e = e)
            );
            None
        }
    }
}

async fn proxy() -> Option<zbus::Proxy<'static>> {
    let conn = zbus::Connection::session().await.ok()?;
    zbus::Proxy::new(&conn, NOTIFICATIONS, NOTIFICATIONS_PATH, NOTIFICATIONS)
        .await
        .ok()
}

/// Ouvre une adresse ou un fichier (xdg-open).
fn open(target: &str) {
    let _ = std::process::Command::new("xdg-open")
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Notifie une notification à boutons et suit ses actions (tâche à part :
/// la boucle continue). `on_action` reçoit la clé choisie.
async fn notify_and_follow(
    summary: String,
    body: String,
    actions: Vec<(&'static str, String)>,
    on_action: impl Fn(&str) + Send + Sync + 'static,
) {
    use iced::futures::StreamExt;
    let Some(proxy) = proxy().await else {
        return;
    };
    // Abonnés avant l'envoi : aucun clic ne passe entre les deux.
    let (Ok(mut invoked), Ok(mut closed)) = (
        proxy.receive_signal("ActionInvoked").await,
        proxy.receive_signal("NotificationClosed").await,
    ) else {
        return;
    };
    let pairs: Vec<(&str, &str)> = actions.iter().map(|(k, l)| (*k, l.as_str())).collect();
    let Some(id) = notify(&proxy, &summary, &body, &pairs, 0).await else {
        return;
    };
    let follow = async {
        loop {
            tokio::select! {
                Some(m) = invoked.next() => {
                    if let Ok((nid, key)) = m.body().deserialize::<(u32, String)>()
                        && nid == id
                    {
                        on_action(&key);
                        return;
                    }
                }
                Some(m) = closed.next() => {
                    if let Ok((nid, _)) = m.body().deserialize::<(u32, u32)>()
                        && nid == id
                    {
                        return;
                    }
                }
                else => return,
            }
        }
    };
    let _ = tokio::time::timeout(LISTEN, follow).await;
}

/// Terminal réglé (rôle « terminal », sinon `terminal`).
fn terminal(config_path: &Path) -> String {
    crate::config::lua::load_settings_only(config_path)
        .ok()
        .map(|c| {
            c.general
                .apps
                .get("terminal")
                .cloned()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(c.general.terminal)
        })
        .unwrap_or_else(|| "kitty".into())
}

/// « hyprdesk X est disponible » avec « Mettre à jour » et « Nouveautés ».
/// `note` : pourquoi elle n'est pas installée d'elle-même.
fn announce(rel: Release, dir: PathBuf, config_path: PathBuf, note: Option<&str>) {
    let summary = crate::tr!("hyprdesk {v} est disponible", v = rel.version.as_str());
    let mut body = crate::tr!(
        "Version installée : {i}. « Mettre à jour » ouvre la fenêtre de la mise à jour.",
        i = installed()
    );
    if let Some(n) = note {
        body.push(' ');
        body.push_str(n);
    }
    let actions = vec![
        ("update", crate::i18n::tr("Mettre à jour").to_string()),
        ("notes", crate::i18n::tr("Nouveautés").to_string()),
    ];
    let url = rel.url.clone();
    let version = rel.version.clone();
    tokio::spawn(notify_and_follow(
        summary,
        body,
        actions,
        move |key| match key {
            "update" => {
                if let Err(e) = run_update(&dir, Some(&version), &terminal(&config_path)) {
                    tracing::warn!(
                        "{}",
                        crate::tr!("mise à jour de hyprdesk : terminal : {e}", e = e)
                    );
                }
            }
            "notes" => open(&url),
            _ => {}
        },
    ));
}

/// Compte rendu d'une mise à jour lancée seule, notifié une fois.
async fn report_result() {
    let path = result_path();
    let Ok(s) = std::fs::read_to_string(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let Some((code, version)) = parse_result(&s) else {
        return;
    };
    let log = log_path();
    if code == 0 && !newer(&version, installed()) {
        let Some(p) = proxy().await else {
            return;
        };
        notify(
            &p,
            &crate::tr!("hyprdesk {v} est installé", v = installed()),
            crate::i18n::tr("La mise à jour s'est terminée sans erreur."),
            &[],
            -1,
        )
        .await;
    } else {
        let summary = crate::i18n::tr("La mise à jour de hyprdesk a échoué").to_string();
        let body = crate::tr!(
            "Vers {v}, code {c}. Journal : {log}",
            v = version.as_str(),
            c = code.to_string(),
            log = log.display().to_string()
        );
        let actions = vec![("log", crate::i18n::tr("Voir le journal").to_string())];
        let target = log.display().to_string();
        tokio::spawn(notify_and_follow(summary, body, actions, move |key| {
            if key == "log" {
                open(&target);
            }
        }));
    }
}

/// Pourquoi `install` se contente de prévenir (clé du catalogue).
pub const NO_VERIFIER: &str = "Pour l'installer d'elle-même, il faut cosign, qui vérifie sa signature : installez le paquet cosign.";

/// Un tour de la boucle : relève si l'échéance est passée, puis agit.
/// Renvoie l'attente avant le tour suivant.
async fn tick(config_path: &Path, mode: Mode, hours: u32) -> Duration {
    report_result().await;
    let Some(dir) = clone_dir() else {
        return MAX_SLEEP;
    };
    let st = State::read();
    let every = u64::from(hours.clamp(MIN_HOURS, MAX_HOURS)) * 3600;
    let now = unix_now();
    let due = st.checked.saturating_add(every);
    if st.checked > 0 && st.checked <= now && now < due {
        return Duration::from_secs(due - now).min(MAX_SLEEP);
    }
    let status = check_now().await;
    let mut st = status.state;
    if st.error.is_some() {
        return RETRY;
    }
    let (Some(latest), Some(url)) = (st.available().map(String::from), st.url.clone()) else {
        return MAX_SLEEP;
    };
    tracing::info!(
        "{}",
        crate::tr!(
            "hyprdesk {v} disponible (installé : {i})",
            v = latest.as_str(),
            i = installed()
        )
    );
    let rel = Release {
        version: latest.clone(),
        url,
    };
    let note = (mode == Mode::Install).then(|| crate::i18n::tr(NO_VERIFIER));
    match applied(mode, can_verify()) {
        Mode::Off => {}
        Mode::Notify => {
            if st.notified.as_deref() != Some(latest.as_str()) {
                st.notified = Some(latest);
                st.write();
                announce(rel, dir, config_path.to_path_buf(), note);
            }
        }
        Mode::Install => {
            if st.launched.as_deref() != Some(latest.as_str()) {
                st.launched = Some(latest.clone());
                st.write();
                match launch_background(&dir, &latest) {
                    Ok(()) => {
                        if let Some(p) = proxy().await {
                            notify(
                                &p,
                                &crate::tr!("Mise à jour de hyprdesk vers {v}", v = latest.as_str()),
                                crate::i18n::tr(
                                    "Lancée en arrière-plan : hyprdesk redémarre à la fin. Le mot de passe peut être demandé.",
                                ),
                                &[],
                                -1,
                            )
                            .await;
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            "{}",
                            crate::tr!("mise à jour de hyprdesk : lancement : {e}", e = e)
                        );
                        // Proposée à la main, faute de mieux.
                        announce(rel, dir, config_path.to_path_buf(), None);
                    }
                }
            }
        }
    }
    MAX_SLEEP
}

/// Boucle du démon (abonnement, relancée quand le réglage change).
pub fn stream(key: &(PathBuf, Mode, u32)) -> impl iced::futures::Stream<Item = ()> + use<> {
    let (config_path, mode, hours) = key.clone();
    iced::stream::channel(
        1,
        async move |_out: iced::futures::channel::mpsc::Sender<()>| {
            tokio::time::sleep(STARTUP_DELAY).await;
            loop {
                let wait = tick(&config_path, mode, hours).await;
                tokio::time::sleep(wait).await;
            }
        },
    )
}

/// `hyprdesk self-update [--install]`.
pub fn cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    let install = args.iter().any(|a| a == "--install");
    if let Some(a) = args.iter().find(|a| *a != "--install" && *a != "--check") {
        eprintln!("{}", crate::tr!("argument inconnu : {a}", a = a.as_str()));
        return ExitCode::from(2);
    }
    let Some(dir) = clone_dir() else {
        println!(
            "{}",
            crate::i18n::tr(
                "hyprdesk n'est pas installé depuis un dépôt cloné : ses mises à jour passent par celles du système."
            )
        );
        return ExitCode::SUCCESS;
    };
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let st = rt.block_on(check_now()).state;
    println!("{} : {}", crate::i18n::tr("Dépôt"), dir.display());
    println!("{} : {}", crate::i18n::tr("Installée"), installed());
    if let Some(e) = &st.error {
        eprintln!("{}", crate::tr!("relevé impossible : {e}", e = e.as_str()));
        return ExitCode::FAILURE;
    }
    println!(
        "{} : {}",
        crate::i18n::tr("Dernière release"),
        st.latest.as_deref().unwrap_or("?")
    );
    let Some(latest) = st.available() else {
        println!("{}", crate::i18n::tr("hyprdesk est à jour."));
        return ExitCode::SUCCESS;
    };
    println!("{}", crate::tr!("Mise à jour disponible : {v}", v = latest));
    if !install {
        println!(
            "{}",
            crate::i18n::tr("hyprdesk self-update --install (ou ./scripts/update.sh) l'installe.")
        );
        return ExitCode::from(10);
    }
    match std::process::Command::new("./scripts/update.sh")
        .current_dir(&dir)
        .status()
    {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(s) => ExitCode::from(s.code().unwrap_or(1).clamp(1, 255) as u8),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.3.3", "0.3.2"));
        assert!(newer("v0.4.0", "0.3.9"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(newer("0.3.2", "0.3.2-rc1"));
        assert!(newer("0.3.2-rc2", "0.3.2-rc1"));
        assert!(newer("0.3.10", "0.3.9"));
        assert!(!newer("0.3.2", "0.3.2"));
        assert!(!newer("0.3.1", "0.3.2"));
        assert!(!newer("0.3.2-rc1", "0.3.2"));
        assert!(!newer("0.3.2+build5", "0.3.2"));
        assert!(!newer("n'importe quoi", "0.3.2"));
        assert!(!newer("0.4.0", ""));
    }

    #[test]
    fn modes() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.as_str()), Some(m));
        }
        assert_eq!(Mode::parse("Auto"), Some(Mode::Install));
        assert_eq!(Mode::parse("?"), None);
        assert_eq!(clamp_hours(0.0), MIN_HOURS);
        assert_eq!(clamp_hours(1e9), MAX_HOURS);
        assert_eq!(clamp_hours(f64::NAN), DEFAULT_HOURS);
        assert_eq!(clamp_hours(12.4), 12);
    }

    #[test]
    fn rien_ne_s_installe_seul_sans_signature_verifiable() {
        assert_eq!(applied(Mode::Install, true), Mode::Install);
        assert_eq!(applied(Mode::Install, false), Mode::Notify);
        for m in [Mode::Off, Mode::Notify] {
            assert_eq!(applied(m, false), m);
            assert_eq!(applied(m, true), m);
        }
        // La commande lancée seule vise la release, donc sa signature.
        let c = background_command(Path::new("/d"), "0.6.0");
        assert!(c.contains("--release") && c.contains("0.6.0"), "{c}");
        assert!(crate::i18n::has_english(NO_VERIFIER));
    }

    #[test]
    fn state_round_trip() {
        let st = State {
            checked: 42,
            latest: Some("0.3.3".into()),
            url: Some("https://github.com/x/y/releases/tag/v0.3.3".into()),
            notified: Some("0.3.3".into()),
            launched: None,
            error: Some("ligne\ncoupée".into()),
        };
        let back = State::parse(&st.render());
        assert_eq!(back.checked, 42);
        assert_eq!(back.latest, st.latest);
        assert_eq!(back.url, st.url);
        assert_eq!(back.notified, st.notified);
        assert_eq!(back.launched, None);
        assert_eq!(back.error.as_deref(), Some("ligne coupée"));
        assert_eq!(State::parse("n'importe quoi\nchecked=x"), State::default());
    }

    #[test]
    fn release() {
        let r = parse_release(
            r#"{"tag_name":"v0.3.3","html_url":"https://github.com/jacquesh82/hyprdesk/releases/tag/v0.3.3","draft":false}"#,
        )
        .unwrap();
        assert_eq!(r.version, "0.3.3");
        assert!(r.url.ends_with("/v0.3.3"));
        // Adresse hors de GitHub : refaite d'après le dépôt.
        let r = parse_release(r#"{"tag_name":"v1.0.0","html_url":"https://ailleurs.example/x"}"#)
            .unwrap();
        assert!(r.url.starts_with("https://github.com/"));
        assert!(parse_release(r#"{"message":"Not Found"}"#).is_err());
        assert!(parse_release(r#"{"tag_name":"latest"}"#).is_err());
        assert!(parse_release("<html>").is_err());
    }

    #[test]
    fn result_file() {
        assert_eq!(
            parse_result("code=0\nversion=0.3.3\n"),
            Some((0, "0.3.3".into()))
        );
        assert_eq!(parse_result("code=3\n"), Some((3, String::new())));
        assert_eq!(parse_result("version=0.3.3\n"), None);
    }

    #[test]
    fn commands_quote_paths() {
        let dir = Path::new("/home/x/dépôt d'essai");
        let t = terminal_command("kitty", dir);
        assert!(t.starts_with("kitty -e sh -c "), "{t}");
        assert!(t.contains("./scripts/update.sh"));
        let w = window_command(
            "/usr/bin/hyprdesk",
            Path::new("/home/a b/hd"),
            Some("0.3.3"),
        );
        assert_eq!(
            w,
            "'/usr/bin/hyprdesk' install-wizard --update --target '0.3.3' --script-dir '/home/a b/hd'"
        );
        let w = window_command("hyprdesk", Path::new("/hd"), None);
        assert_eq!(w, "'hyprdesk' install-wizard --update --script-dir '/hd'");
        let b = background_command(dir, "0.3.3");
        assert!(b.starts_with("sh -c "));
        assert!(b.contains("--yes --optional-deps none"));
        assert!(b.contains("HYPRDESK_ROOT_VIA=pkexec"));
        // Tout le script passe en un seul argument de sh -c.
        let words = shlex::split(&b).unwrap();
        assert_eq!(words.len(), 3, "{words:?}");
        assert!(words[2].contains("dépôt d"));
    }

    #[test]
    fn clone_detection() {
        let tmp = std::env::temp_dir().join(format!("hyprdesk-selfupdate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("scripts")).unwrap();
        assert!(!is_clone(&tmp));
        std::fs::create_dir_all(tmp.join(".git")).unwrap();
        assert!(!is_clone(&tmp));
        std::fs::write(tmp.join("scripts/update.sh"), "#!/bin/sh\n").unwrap();
        assert!(is_clone(&tmp));
        assert!(!is_clone(Path::new("relatif")));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
