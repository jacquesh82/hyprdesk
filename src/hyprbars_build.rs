//! Hyprbars compilé par hyprdesk, sans root ni hyprpm.
//!
//! Hyprland refuse un plugin compilé pour une autre ABI que la sienne : son
//! commit et les versions de ses bibliothèques. Un paquet recompilé peut donc
//! l'écarter sans changer de version. Tant que l'option `hyprbars` est
//! active, un fil surveille les en-têtes installés avec Hyprland : dès que
//! leur ABI n'a pas de plugin, il compile Hyprbars (révision que hyprwm
//! associe à ce commit dans `hyprpm.toml`, sinon la dernière). La
//! compilation part donc à la mise à jour du paquet, et le plugin attend la
//! session suivante, celle du nouveau Hyprland.
//!
//! Un exemplaire par ABI, `$XDG_DATA_HOME/hyprdesk/hyprbars/<abi>/hyprbars.so` :
//! celui de la session en cours reste en place pendant une mise à jour.
//!
//! Le source reçoit un ajout (`EDITS`) : la barre de titre annonce le début et
//! la fin d'un glissé sur le socket d'événements de Hyprland, qui n'en dit
//! rien lui-même. C'est ce qui permet d'ancrer une fenêtre à la souris
//! (MLG-634). Un source qui a changé est compilé tel quel.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

const REPO: &str = "https://github.com/hyprwm/hyprland-plugins";
/// Racines où un paquet pose les en-têtes de Hyprland.
const ROOTS: [&str; 2] = ["/usr/include", "/usr/local/include"];
/// Rythme de la surveillance ; c'est aussi le calme attendu après la pose
/// des en-têtes, le temps que la mise à jour des paquets se termine.
const TICK: Duration = Duration::from_secs(60);

/// Événement ajouté : `hyprdeskdrag>>move,<adresse>,<x>,<y>` au début d'un
/// glissé par la barre de titre, `drop,…` à la fin (pointeur compris).
pub const DRAG_EVENT: &str = "hyprdeskdrag";

/// Version de l'ajout, notée à côté du plugin : une autre le fait recompiler.
const REVISION: &str = "1";

/// Ce que `barDeco.cpp` reçoit en tête.
const DRAG_CPP: &str = r#"#include "barDeco.hpp"
#include <format>
extern "C" {
#include <lua.h>
}
#include <hyprland/src/ipc/s2/S2.hpp>
#include <hyprland/src/config/shared/actions/ConfigActions.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/layout/LayoutManager.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include "globals.hpp"

// hyprdesk : fenêtre glissée par sa barre de titre.
static PHLWINDOWREF hyprdeskDragged;

static void hyprdeskDrag(const char* what, PHLWINDOW w) {
    if (!w)
        return;
    const auto AT = g_pInputManager->getMouseCoordsInternal();
    IPC::Socket2::sock()->postEvent({.event = "hyprdeskdrag", .data = std::format("{},{:x},{},{}", what, (uintptr_t)w.get(), (int)AT.x, (int)AT.y)});
}

// Donne cette taille à la fenêtre glissée, sa barre de titre sous le pointeur
// (fx : où, de 0 à 1), et reprend le glissé de là.
static void hyprdeskRegrab(PHLWINDOW w, const Vector2D& size, double fx) {
    const auto   AT  = g_pInputManager->getMouseCoordsInternal();
    const double BAR = g_pGlobalState->config.barHeight->value();
    g_layoutManager->endDragTarget();
    (void)Config::Actions::resize(size, false, w);
    (void)Config::Actions::move(Vector2D{AT.x - size.x * fx, AT.y + BAR / 2.0}, false, w);
    g_layoutManager->beginDragTarget(w->layoutTarget(), MBIND_MOVE);
}

int hyprdeskGrab(lua_State* L) {
    const auto   W  = hyprdeskDragged.lock();
    const double SX = lua_tonumber(L, 1), SY = lua_tonumber(L, 2), FX = lua_tonumber(L, 3);
    if (W && W->layoutTarget() && SX >= 1 && SY >= 1 && FX >= 0 && FX <= 1)
        hyprdeskRegrab(W, {SX, SY}, FX);
    return 0;
}
"#;

/// Début d'un glissé. Une fenêtre maximisée reprend sa taille : Hyprland la
/// centre sur le pointeur, qui tiendrait son milieu et non sa barre.
const MOVE_CPP: &str = r#"void CHyprBar::handleMovement() {
    const auto HDW    = m_pWindow.lock();
    const auto HDFROM = HDW->layoutTarget()->position();
    const auto HDAT   = g_pInputManager->getMouseCoordsInternal();
    hyprdeskDragged   = HDW;
    Hyprutils::Utils::CScopeGuard hyprdeskThen([&] {
        const auto HDNOW = HDW->layoutTarget()->position();
        if (HDW->layoutTarget()->floating() && HDFROM.w >= 1 && (HDNOW.w != HDFROM.w || HDNOW.h != HDFROM.h))
            hyprdeskRegrab(HDW, {HDNOW.w, HDNOW.h}, std::clamp((HDAT.x - HDFROM.x) / HDFROM.w, 0.0, 1.0));
        hyprdeskDrag("move", HDW);
    });
"#;

/// Ajouts : (fichier, repère présent une seule fois, remplacement).
const EDITS: [(&str, &str, &str); 6] = [
    ("barDeco.cpp", "#include \"barDeco.hpp\"\n", DRAG_CPP),
    // Relâchée au-dessus d'une barre ou d'un dock, la fenêtre glissée l'est
    // quand même.
    (
        "barDeco.cpp",
        "IPointer::SButtonEvent e) {\n    if (!inputIsValid())\n        return;\n",
        r#"IPointer::SButtonEvent e) {
    if (m_bDraggingThis && e.state != WL_POINTER_BUTTON_STATE_PRESSED) {
        handleUpEvent(info);
        return;
    }

    if (!inputIsValid())
        return;
"#,
    ),
    (
        "barDeco.cpp",
        "void CHyprBar::handleMovement() {\n",
        MOVE_CPP,
    ),
    (
        "barDeco.cpp",
        "        g_layoutManager->endDragTarget();\n        m_bDraggingThis = false;\n        if (m_bTouchEv)\n",
        r#"        g_layoutManager->endDragTarget();
        m_bDraggingThis = false;
        // Pas un bord tiré pour redimensionner.
        if (hyprdeskDragged.lock() == m_pWindow.lock())
            hyprdeskDrag("drop", m_pWindow.lock());
        hyprdeskDragged.reset();
        if (m_bTouchEv)
"#,
    ),
    (
        "main.cpp",
        "int setLuaTitle(lua_State* L) {\n",
        "int hyprdeskGrab(lua_State* L);\n\nint setLuaTitle(lua_State* L) {\n",
    ),
    (
        "main.cpp",
        "    HyprlandAPI::addLuaFunction(PHANDLE, \"hyprbars\", \"set_title\", ::setLuaTitle);\n",
        "    HyprlandAPI::addLuaFunction(PHANDLE, \"hyprbars\", \"set_title\", ::setLuaTitle);\n    \
         HyprlandAPI::addLuaFunction(PHANDLE, \"hyprbars\", \"hyprdesk_grab\", ::hyprdeskGrab);\n",
    ),
];

/// Un source avec ses ajouts, ou `None` si un repère manque.
fn edited(file: &str, source: &str) -> Option<String> {
    EDITS
        .iter()
        .filter(|(f, ..)| *f == file)
        .try_fold(source.to_string(), |s, (_, from, to)| {
            (s.matches(from).count() == 1).then(|| s.replacen(from, to, 1))
        })
}

/// Les sources ajoutés, tous ou aucun.
fn add_edits(dir: &Path) -> std::io::Result<bool> {
    let mut out = Vec::new();
    for file in ["barDeco.cpp", "main.cpp"] {
        let path = dir.join(file);
        let Some(s) = edited(file, &std::fs::read_to_string(&path)?) else {
            return Ok(false);
        };
        out.push((path, s));
    }
    for (path, s) in out {
        std::fs::write(path, s)?;
    }
    Ok(true)
}

fn base(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback)
        })
        .join("hyprdesk/hyprbars")
}

fn data_dir() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share")
}

/// ABI telle que Hyprland la compose (`__hyprland_api_get_client_hash`),
/// d'après son `version.h` : commit, puis version sans correctif de chaque
/// bibliothèque.
fn abi_of_header(text: &str) -> Option<String> {
    let value = |name: &str| {
        text.lines().find_map(|l| {
            let mut w = l.split_whitespace();
            (w.next() == Some("#define") && w.next() == Some(name))
                .then(|| w.next().map(|v| v.trim_matches('"').to_string()))
                .flatten()
        })
    };
    let short = |name: &str| {
        value(name).map(|v| match v.rsplit_once('.') {
            Some((head, _)) => head.to_string(),
            None => v,
        })
    };
    Some(format!(
        "{}_aq_{}_hu_{}_hg_{}_hc_{}_hlg_{}",
        value("GIT_COMMIT_HASH").filter(|c| !c.is_empty())?,
        short("AQUAMARINE_VERSION")?,
        short("HYPRUTILS_VERSION")?,
        short("HYPRGRAPHICS_VERSION")?,
        short("HYPRCURSOR_VERSION")?,
        short("HYPRLANG_VERSION")?,
    ))
    .filter(|a| safe(a))
}

/// L'ABI devient un nom de dossier.
fn safe(abi: &str) -> bool {
    !abi.is_empty()
        && !abi.starts_with('.')
        && abi
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// ABI du Hyprland qui tourne (`None` : version trop ancienne pour la dire).
pub fn running_abi() -> Option<String> {
    let o = crate::compositeur::hyprctl::commande()
        .args(["-j", "version"])
        .output()
        .ok()?;
    serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()?["abiHash"]
        .as_str()
        .filter(|a| safe(a))
        .map(str::to_string)
}

/// En-têtes installés : leur racine et leur ABI.
fn headers() -> Option<(PathBuf, String)> {
    ROOTS.iter().find_map(|r| {
        let root = PathBuf::from(r);
        let text = std::fs::read_to_string(version_h(&root)).ok()?;
        Some((root, abi_of_header(&text)?))
    })
}

fn version_h(root: &Path) -> PathBuf {
    root.join("hyprland/src/version.h")
}

/// En-têtes posés depuis assez longtemps (date d'inode : celle du fichier
/// vient du paquet).
fn settled(root: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    std::fs::metadata(version_h(root)).is_ok_and(|m| now - m.ctime() >= TICK.as_secs() as i64)
}

/// Plugin déjà compilé pour cette ABI.
pub fn built(abi: &str) -> Option<PathBuf> {
    let p = data_dir().join(abi).join("hyprbars.so");
    (safe(abi) && p.is_file()).then_some(p)
}

/// Ce plugin a les ajouts de cette version de hyprdesk.
fn current(plugin: &Path) -> bool {
    std::fs::read_to_string(plugin.with_file_name("revision")).is_ok_and(|r| r.trim() == REVISION)
}

/// Révision du dépôt associée à ce commit de Hyprland.
fn pin(manifest: &str, commit: &str) -> Option<String> {
    let v: toml::Value = toml::from_str(manifest).ok()?;
    v.get("repository")?
        .get("commit_pins")?
        .as_array()?
        .iter()
        .find_map(|p| {
            let p = p.as_array()?;
            (p.first()?.as_str()? == commit).then(|| p.get(1)?.as_str().map(str::to_string))?
        })
        .filter(|r| r.len() >= 7 && r.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Lance une commande ; en échec, la ligne d'erreur la plus parlante.
fn run(cmd: &mut Command) -> Result<String, String> {
    let name = cmd.get_program().to_string_lossy().to_string();
    let o = cmd
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{name} : {e}"))?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).to_string());
    }
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    let line = err
        .lines()
        .find(|l| l.contains("error:") || l.contains("fatal:"))
        .or_else(|| err.lines().rfind(|l| !l.trim().is_empty()))
        .unwrap_or_default();
    Err(format!("{name} : {}", line.trim()))
}

fn git(dir: &Path) -> Command {
    let mut c = Command::new("git");
    // Un réseau muet ne doit pas retenir le fil.
    c.args([
        "-c",
        "http.lowSpeedLimit=1000",
        "-c",
        "http.lowSpeedTime=20",
    ])
    .arg("-C")
    .arg(dir)
    .env("GIT_TERMINAL_PROMPT", "0");
    c
}

/// Compile le plugin contre les en-têtes de `root`.
fn build(root: &Path, abi: &str) -> Result<PathBuf, String> {
    let work = base("XDG_CACHE_HOME", ".cache");
    let src = work.join("src");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    if src.join(".git").is_dir() {
        // Hors ligne : le dépôt déjà là suffit souvent.
        if let Err(e) = run(git(&src).args(["fetch", "-q", "origin"])) {
            tracing::debug!("Hyprbars : {e}");
        }
    } else {
        let _ = std::fs::remove_dir_all(&src);
        run(git(&work).args(["clone", "-q", "--no-checkout", REPO, "src"]))?;
    }
    let commit = abi.split('_').next().unwrap_or_default();
    let manifest = run(git(&src).args(["show", "origin/HEAD:hyprpm.toml"]))?;
    let rev = pin(&manifest, commit).unwrap_or_else(|| "origin/HEAD".into());
    run(git(&src).args(["checkout", "-q", "-f", "--detach", &rev]))?;
    run(git(&src).args(["clean", "-q", "-fdx"]))?;

    // `hyprpm update` réécrit le hyprland.pc du système pour viser ses
    // propres en-têtes : un .pc à part garde ceux du paquet.
    let pc = run(Command::new("pkg-config")
        .env_remove("PKG_CONFIG_PATH")
        .args(["--variable=pcfiledir", "hyprland"]))?;
    let pc = std::fs::read_to_string(Path::new(pc.trim()).join("hyprland.pc"))
        .map_err(|e| e.to_string())?;
    let pc_dir = work.join("pkgconfig");
    std::fs::create_dir_all(&pc_dir).map_err(|e| e.to_string())?;
    std::fs::write(pc_dir.join("hyprland.pc"), private_pc(&pc, root)).map_err(|e| e.to_string())?;

    let dir = src.join("hyprbars");
    let make = || {
        run(Command::new("nice")
            .args(["-n", "19", "make", "-C"])
            .arg(&dir)
            .arg("all")
            .env("PKG_CONFIG_PATH", &pc_dir)
            .env("LC_ALL", "C"))
    };
    // Source changé, ou ajouts qui ne compilent plus avec ce Hyprland : les
    // barres de titre comptent plus que l'ancrage à la souris.
    let added = match add_edits(&dir) {
        Ok(true) => make().map(|_| ()),
        Ok(false) => Err("barDeco.cpp".to_string()),
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = added {
        tracing::warn!(
            "{}",
            crate::tr!(
                "Hyprbars compilé tel quel, sans l'ancrage des fenêtres à la souris : {e}",
                e = e
            )
        );
        run(git(&src).args(["checkout", "-q", "-f", "--detach", &rev]))?;
        make()?;
    }

    let dir = data_dir().join(abi);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (tmp, out) = (dir.join(".hyprbars.so.new"), dir.join("hyprbars.so"));
    std::fs::copy(src.join("hyprbars/hyprbars.so"), &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("revision"), REVISION).map_err(|e| e.to_string())?;
    Ok(out)
}

/// `hyprland.pc` aux mêmes dépendances, dont les en-têtes sont sous `root`.
fn private_pc(system: &str, root: &Path) -> String {
    let kept: String = system
        .lines()
        .filter(|l| {
            ["Name:", "Description:", "Version:", "Requires:"]
                .iter()
                .any(|k| l.starts_with(k))
        })
        .map(|l| format!("{l}\n"))
        .collect();
    let r = root.display();
    format!("{kept}Cflags: -I{r} -I{r}/hyprland/protocols -I{r}/hyprland -I{r}/hyprland/src\n")
}

/// Exemplaires d'autres ABI que celles de la session et des en-têtes.
fn prune(keep: &[&str]) {
    let Ok(rd) = std::fs::read_dir(data_dir()) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.contains("_aq_") && !keep.contains(&name.as_str()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Une seule compilation à la fois.
static BUILDING: Mutex<()> = Mutex::new(());

/// Le plugin pour l'ABI des en-têtes installés, compilé s'il manque
/// (bloquant, une dizaine de secondes). `true` : il vient de l'être.
fn ensure() -> Result<(PathBuf, String, bool), String> {
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let Some((root, abi)) = headers() else {
        return Err(crate::i18n::tr("en-têtes de Hyprland introuvables").to_string());
    };
    if let Some(p) = built(&abi).filter(|p| current(p)) {
        return Ok((p, abi, false));
    }
    tracing::info!("Hyprbars : compilation pour {abi}");
    let p = build(&root, &abi)?;
    let running = running_abi();
    // ABI en cours inconnue : rien n'est retiré.
    if let Some(r) = &running {
        prune(&[&abi, r]);
    }
    tracing::info!("Hyprbars : {}", p.display());
    Ok((p, abi, true))
}

/// Compile pour le Hyprland qui tourne (bloquant). En-têtes d'une autre ABI
/// (mise à jour faite, session pas encore relancée) : rien à faire ici.
pub fn for_running() -> Result<PathBuf, String> {
    let running = running_abi();
    match headers() {
        Some((_, abi)) if running.as_ref().is_some_and(|r| *r != abi) => Err(crate::i18n::tr(
            "Hyprland a été mis à jour : les barres de titre reviennent à la prochaine session",
        )
        .to_string()),
        _ => ensure().map(|(p, ..)| p),
    }
}

/// Surveille les en-têtes tant que `on` (appelé à chaque passage : ne coûte
/// qu'une écriture atomique).
pub fn watch(on: bool) {
    static ON: AtomicBool = AtomicBool::new(false);
    static THREAD: Once = Once::new();
    if cfg!(test) {
        return;
    }
    ON.store(on, Ordering::Relaxed);
    if !on {
        return;
    }
    THREAD.call_once(|| {
        let r = std::thread::Builder::new()
            .name("hyprdesk-hyprbars".into())
            .spawn(|| {
                let mut retry = Retry::default();
                loop {
                    if ON.load(Ordering::Relaxed) {
                        tick(&mut retry);
                    }
                    std::thread::sleep(TICK);
                }
            });
        if let Err(e) = r {
            tracing::warn!("Hyprbars : {e}");
        }
    });
}

/// Essais ratés pour une ABI : espacés de 1 à 60 minutes (réseau absent à
/// l'ouverture de la session, révision pas encore publiée par hyprwm).
#[derive(Default)]
struct Retry {
    abi: String,
    failures: u32,
    next: Option<Instant>,
}

impl Retry {
    /// Faut-il essayer maintenant pour cette ABI ?
    fn due(&mut self, abi: &str, now: Instant) -> bool {
        if self.abi != abi {
            *self = Self {
                abi: abi.to_string(),
                ..Self::default()
            };
        }
        self.next.is_none_or(|t| now >= t)
    }

    /// Un échec de plus ; `true` s'il faut l'annoncer (le troisième).
    fn failed(&mut self, now: Instant) -> bool {
        let minutes = 1u64 << self.failures.min(6);
        self.next = Some(now + Duration::from_secs(60 * minutes.min(60)));
        self.failures += 1;
        self.failures == 3
    }
}

fn tick(retry: &mut Retry) {
    let Some((root, abi)) = headers() else {
        return;
    };
    let old = built(&abi);
    if old.as_deref().is_some_and(current) || !settled(&root) || !retry.due(&abi, Instant::now()) {
        return;
    }
    // Une mise à jour, pas la première compilation.
    let update = std::fs::read_dir(data_dir()).is_ok_and(|mut d| d.next().is_some());
    match ensure() {
        Ok((_, _, true)) if update && old.is_none() => crate::hypr::notify(
            3,
            6000,
            crate::i18n::tr("Hyprland mis à jour : barres de titre Hyprbars recompilées"),
        ),
        Ok(_) => {}
        Err(e) => {
            tracing::warn!("{}", crate::tr!("Hyprbars : {r}", r = e));
            // Un exemplaire d'avant sert encore : rien à signaler.
            if retry.failed(Instant::now()) && old.is_none() {
                crate::hypr::notify(
                    0,
                    10000,
                    &crate::tr!("Hyprbars n'a pas pu être recompilé : {e}", e = e),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION_H: &str = r#"#pragma once
#define GIT_COMMIT_HASH    "11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947"
#define GIT_TAG            "v0.57.2"
#define AQUAMARINE_VERSION "0.16.0"
#define AQUAMARINE_VERSION_MAJOR 0
#define HYPRLANG_VERSION     "0.6.8"
#define HYPRUTILS_VERSION    "0.14.5"
#define HYPRCURSOR_VERSION   "0.1.14"
#define HYPRGRAPHICS_VERSION "0.8.0"
"#;

    #[test]
    fn abi_comme_hyprland() {
        // Valeur relevée par `hyprctl -j version` avec ce version.h.
        assert_eq!(
            abi_of_header(VERSION_H).as_deref(),
            Some("11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947_aq_0.16_hu_0.14_hg_0.8_hc_0.1_hlg_0.6")
        );
        assert_eq!(abi_of_header("#define GIT_COMMIT_HASH \"abc\""), None);
        // Un nom de dossier, jamais un chemin.
        assert!(!safe("../x") && !safe("a/b") && !safe(""));
    }

    #[test]
    fn revision_epinglee() {
        let m = r#"
[repository]
name = "hyprland-plugins"
commit_pins = [
    ["acc1aa0b", "1111111111"], # 0.57.1
    ["11cbc6c5", "2e03a09a92ba"], # 0.57.2
    ["deadbeef", "--upload-pack=x"]
]
"#;
        assert_eq!(pin(m, "11cbc6c5").as_deref(), Some("2e03a09a92ba"));
        assert_eq!(pin(m, "inconnu"), None);
        assert_eq!(pin(m, "deadbeef"), None, "jamais une option de git");
    }

    #[test]
    fn pc_prive_vise_les_en_tetes_du_paquet() {
        let pc = private_pc(
            "prefix=/var/cache/hyprpm/u/headersRoot/include\nName: Hyprland\nVersion: 0.57.2\nRequires: egl, cairo\nCflags: -I${prefix}\n",
            Path::new("/usr/include"),
        );
        assert!(!pc.contains("hyprpm") && pc.contains("Requires: egl, cairo"));
        assert!(pc.contains("Cflags: -I/usr/include "), "{pc}");
    }

    /// Les ajouts visent des lignes uniques ; un source changé n'est pas
    /// modifié à moitié.
    #[test]
    fn ajouts_au_source() {
        for file in ["barDeco.cpp", "main.cpp"] {
            let edits = EDITS.iter().filter(|(f, ..)| *f == file);
            let src: String = edits.clone().map(|(_, from, _)| *from).collect();
            let out = edited(file, &src).expect("repères uniques");
            for (_, _, to) in edits {
                assert!(out.contains(to));
            }
            assert_eq!(
                edited(file, &src.replace("void", "int").replace("lua_State", "x")),
                None
            );
            assert_eq!(edited(file, &format!("{src}{src}")), None);
        }
        assert!(DRAG_CPP.contains(&format!("\"{DRAG_EVENT}\"")));
    }

    #[test]
    fn essais_espaces_puis_remis_a_zero() {
        let (mut r, t) = (Retry::default(), Instant::now());
        assert!(r.due("a", t));
        assert!(!r.failed(t));
        assert!(!r.due("a", t) && r.due("a", t + Duration::from_secs(60)));
        assert!(!r.failed(t) && r.failed(t), "annoncé au troisième échec");
        assert!(!r.failed(t), "une seule fois");
        // Nouvelle mise à jour : essai immédiat.
        assert!(r.due("b", t));
    }

    /// Vraie compilation : `cargo test hyprbars_compile -- --ignored`.
    #[test]
    #[ignore = "réseau, g++ et en-têtes de Hyprland"]
    fn hyprbars_compile() {
        let tmp = std::env::temp_dir().join(format!("hyprbars-{}", std::process::id()));
        // SAFETY : test lancé seul (ignoré par défaut).
        unsafe {
            std::env::set_var("XDG_DATA_HOME", tmp.join("data"));
            std::env::set_var("XDG_CACHE_HOME", tmp.join("cache"));
        }
        let (p, abi, fresh) = ensure().unwrap();
        assert!(fresh && p.is_file() && built(&abi) == Some(p));
        // Les ajouts y sont : sinon le source d'hyprwm a changé.
        let bar = tmp.join("cache/hyprdesk/hyprbars/src/hyprbars/barDeco.cpp");
        assert!(std::fs::read_to_string(bar).unwrap().contains(DRAG_EVENT));
        // Un nom C++ à la place d'une fonction C de Lua : Hyprland quitterait
        // au premier appel.
        let names = run(Command::new("nm")
            .args(["-D", "--undefined-only"])
            .arg(built(&abi).unwrap()))
        .unwrap();
        assert!(names.contains("lua_tonumberx"));
        assert!(
            !names
                .lines()
                .any(|l| l.contains("_Z") && l.contains("9lua_State") && l.contains("lua_to"))
        );
        assert!(!ensure().unwrap().2, "déjà là");
        let _ = std::fs::remove_dir_all(tmp);
    }
}
