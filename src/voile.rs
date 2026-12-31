//! Le voile posé derrière les dialogues du portail (Ouvrir, Enregistrer…) :
//! une fenêtre qui couvre l'écran, transparente, sans focus ni bordure,
//! que Hyprland floute (`blur`) ou laisse nette mais assombrie (`dim`).
//! Le dialogue s'ouvre ensuite par-dessus ; le voile part avec lui.
//!
//! Réglage `dialog_backdrop` (`blur` par défaut, `dim`, `none`).
//!
//! Le voile est un client Wayland à part (sa connexion, son fil) : une
//! surface xdg d'un seul pixel noir semi-transparent, étirée à la taille de
//! l'écran par `wp_viewporter`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

/// Classe du voile flouté.
pub const CLASSE_FLOU: &str = "io.github.jacquesh82.hyprdesk.Voile";
/// Classe du voile assombri (sans flou).
pub const CLASSE_SOMBRE: &str = "io.github.jacquesh82.hyprdesk.VoileSombre";

/// La classe d'un voile : ni le Dock, ni Alt-Tab, ni « Forcer à quitter »
/// ne le montrent.
pub fn est_voile(classe: &str) -> bool {
    classe == CLASSE_FLOU || classe == CLASSE_SOMBRE
}

/// L'arrière-plan des dialogues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fond {
    /// Rien : le bureau reste tel quel.
    Aucun,
    /// Assombri, net.
    Sombre,
    /// Flouté (et à peine assombri).
    Flou,
}

impl Fond {
    pub const ALL: [Fond; 3] = [Fond::Flou, Fond::Sombre, Fond::Aucun];

    /// La valeur du réglage (`blur`, `dim`, `none`).
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "blur" => Some(Self::Flou),
            "dim" => Some(Self::Sombre),
            "none" => Some(Self::Aucun),
            _ => None,
        }
    }

    /// Le réglage `dialog_backdrop`, flouté s'il est vide ou inconnu.
    pub fn of(s: &str) -> Self {
        Self::parse(s.trim()).unwrap_or(Self::Flou)
    }

    pub fn value(self) -> &'static str {
        match self {
            Self::Flou => "blur",
            Self::Sombre => "dim",
            Self::Aucun => "none",
        }
    }

    /// Libellé (français, traduit par `i18n`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Flou => "Flouté",
            Self::Sombre => "Assombri",
            Self::Aucun => "Inchangé",
        }
    }

    fn classe(self) -> Option<&'static str> {
        match self {
            Self::Flou => Some(CLASSE_FLOU),
            Self::Sombre => Some(CLASSE_SOMBRE),
            Self::Aucun => None,
        }
    }

    /// Opacité du noir du voile.
    fn alpha(self) -> u8 {
        match self {
            Self::Flou => 0x2e,
            Self::Sombre => 0x80,
            Self::Aucun => 0,
        }
    }
}

impl std::fmt::Display for Fond {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(self.label()))
    }
}

/// Le réglage du fichier de configuration `config` (flouté sans réglage).
pub fn courant(config: &Path) -> Fond {
    crate::config::lua::load_settings_only(config)
        .map(|c| Fond::of(&c.general.dialog_backdrop))
        .unwrap_or(Fond::Flou)
}

/// Un voile ouvert : il se retire quand on le lâche.
pub struct Voile {
    stop: Arc<AtomicBool>,
}

impl Drop for Voile {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Ouvre le voile `fond` sur l'écran actif et attend qu'il soit à l'écran
/// (1 s au plus), pour que le dialogue s'ouvre par-dessus. Bloquant.
pub fn ouvrir(fond: Fond) -> Option<Voile> {
    let classe = fond.classe()?;
    let écran = écran_actif()?;
    poser_règles();
    let stop = Arc::new(AtomicBool::new(false));
    let (prêt, attendu) = std::sync::mpsc::channel();
    let arrêt = stop.clone();
    std::thread::Builder::new()
        .name("hyprdesk-voile".into())
        .spawn(move || {
            if let Err(e) = tenir(classe, fond.alpha(), écran, &arrêt, &prêt) {
                tracing::debug!("voile des dialogues : {e}");
            }
        })
        .ok()?;
    match attendu.recv_timeout(Duration::from_secs(1)) {
        Ok(()) => Some(Voile { stop }),
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            None
        }
    }
}

/// L'écran qui a le focus : origine et taille logiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Écran {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

fn écran_actif() -> Option<Écran> {
    let monitors = hyprpanel_core::ipc::query_json("monitors").ok()?;
    écran_de(&monitors)
}

/// L'écran actif de `monitors` (`hyprctl -j monitors`), en coordonnées
/// logiques (échelle et rotation comptées).
pub fn écran_de(monitors: &serde_json::Value) -> Option<Écran> {
    let m = monitors
        .as_array()?
        .iter()
        .find(|m| m["focused"].as_bool() == Some(true))?;
    let scale = m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
    let (mut w, mut h) = (m["width"].as_f64()?, m["height"].as_f64()?);
    if m["transform"].as_i64().unwrap_or(0) % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    Some(Écran {
        x: m["x"].as_i64()? as i32,
        y: m["y"].as_i64()? as i32,
        w: (w / scale).round() as i32,
        h: (h / scale).round() as i32,
    })
}

/// Les règles Hyprland des deux voiles : flottants, sans focus, sans
/// bordure, ombre, arrondi ni animation ; le voile assombri sans flou. Devant
/// une fenêtre épinglée qui demande le dialogue, le voile l'est aussi.
fn poser_règles() {
    let lua = règles_lua(crate::portal_fenetre::demandeur_épinglé());
    match hyprpanel_core::ipc::eval(&lua) {
        // Un champ inconnu fait refuser la règle entière, avec une réponse
        // et non une erreur.
        Ok(r) if r.trim() != "ok" => tracing::warn!("règles du voile refusées : {}", r.trim()),
        Ok(_) => {}
        Err(e) => tracing::debug!("règles du voile non posées : {e}"),
    }
}

fn règles_lua(épinglé: bool) -> String {
    let règle = |nom: &str, classe: &str, flou: bool| {
        let classe = classe.replace('.', "\\\\.");
        let var = format!("__hyprdesk_{}", nom.replace('-', "_"));
        format!(
            "if {var} then pcall(function() {var}:set_enabled(false) end) end\n\
             {var} = hl.window_rule({{ name = \"{nom}\", match = {{ class = \"^({classe})$\" }}, \
             float = true, pin = {épinglé}, no_focus = true, no_initial_focus = true, border_size = 0, \
             no_shadow = true, no_anim = true, no_dim = true, rounding = 0{} }})\n",
            if flou { "" } else { ", no_blur = true" }
        )
    };
    règle("hyprdesk-voile", CLASSE_FLOU, true)
        + &règle("hyprdesk-voile-sombre", CLASSE_SOMBRE, false)
}

#[derive(Default)]
struct État {
    configuré: bool,
    fermé: bool,
}

fn tenir(
    classe: &str,
    alpha: u8,
    écran: Écran,
    stop: &AtomicBool,
    prêt: &std::sync::mpsc::Sender<()>,
) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<État>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let lier = |e: wayland_client::globals::BindError| e.to_string();
    let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 4..=6, ()).map_err(lier)?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).map_err(lier)?;
    let base: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=6, ()).map_err(lier)?;
    let viewporter: wp_viewporter::WpViewporter = globals.bind(&qh, 1..=1, ()).map_err(lier)?;

    // Un pixel noir d'opacité `alpha` (ARGB8888 prémultiplié).
    let fd = memfd()?;
    let file = std::fs::File::from(fd);
    std::io::Write::write_all(&mut &file, &[0, 0, 0, alpha]).map_err(|e| e.to_string())?;
    let pool = shm.create_pool(std::os::fd::AsFd::as_fd(&file), 4, &qh, ());
    let buffer = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Argb8888, &qh, ());

    let surface = compositor.create_surface(&qh, ());
    let viewport = viewporter.get_viewport(&surface, &qh, ());
    viewport.set_destination(écran.w, écran.h);
    let xdg = base.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_app_id(classe.to_string());
    toplevel.set_title(String::from("hyprdesk"));
    toplevel.set_min_size(écran.w, écran.h);
    toplevel.set_max_size(écran.w, écran.h);
    surface.commit();

    let mut état = État::default();
    while !état.configuré {
        queue
            .blocking_dispatch(&mut état)
            .map_err(|e| e.to_string())?;
    }
    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, i32::MAX, i32::MAX);
    surface.commit();
    queue.roundtrip(&mut état).map_err(|e| e.to_string())?;

    // Calé sur l'écran (la règle le fait flotter ; Hyprland le centrerait
    // dans la zone utile, sous la barre).
    let pid = std::process::id();
    let début = Instant::now();
    while début.elapsed() < Duration::from_millis(800) {
        if let Ok(clients) = hyprpanel_core::ipc::query_json("clients")
            && let Some(adresse) = clients.as_array().and_then(|cs| {
                cs.iter()
                    .find(|c| {
                        c["class"].as_str() == Some(classe)
                            && c["pid"].as_u64() == Some(u64::from(pid))
                    })
                    .and_then(|c| c["address"].as_str().map(str::to_owned))
            })
        {
            let _ = hyprpanel_core::ipc::dispatch(&crate::portal_fenetre::déplacer_lua(
                &adresse,
                (écran.x, écran.y),
            ));
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = prêt.send(());

    // Ping du compositeur servi jusqu'au départ.
    while !stop.load(Ordering::Relaxed) && !état.fermé {
        conn.flush().map_err(|e| e.to_string())?;
        if let Some(guard) = queue.prepare_read() {
            let mut fds = [libc::pollfd {
                fd: std::os::fd::AsRawFd::as_raw_fd(&guard.connection_fd()),
                events: libc::POLLIN,
                revents: 0,
            }];
            // SAFETY: un tableau d'un pollfd valide, attente bornée.
            let n = unsafe { libc::poll(fds.as_mut_ptr(), 1, 100) };
            if n > 0 {
                guard.read().map_err(|e| e.to_string())?;
            }
        }
        queue
            .dispatch_pending(&mut état)
            .map_err(|e| e.to_string())?;
    }
    toplevel.destroy();
    xdg.destroy();
    viewport.destroy();
    surface.destroy();
    buffer.destroy();
    pool.destroy();
    let _ = conn.flush();
    Ok(())
}

fn memfd() -> Result<std::os::fd::OwnedFd, String> {
    // SAFETY: nom terminé par NUL ; le descripteur rendu est à nous.
    let fd = unsafe { libc::memfd_create(c"hyprdesk-voile".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // SAFETY: descripteur valide, ouvert ci-dessus, possédé une seule fois.
    Ok(unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) })
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for État {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for État {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for État {
    fn event(
        état: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            état.configuré = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for État {
    fn event(
        état: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Close = event {
            état.fermé = true;
        }
    }
}

macro_rules! sans_évènement {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for État {
            fn event(_: &mut Self, _: &$t, _: <$t as wayland_client::Proxy>::Event, _: &(),
                     _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
sans_évènement!(
    wl_compositor::WlCompositor,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_buffer::WlBuffer,
    wl_surface::WlSurface,
    wl_region::WlRegion,
    wp_viewporter::WpViewporter,
    wp_viewport::WpViewport
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglage() {
        assert_eq!(Fond::of(""), Fond::Flou);
        assert_eq!(Fond::of(" dim "), Fond::Sombre);
        assert_eq!(Fond::parse("none"), Some(Fond::Aucun));
        assert_eq!(Fond::parse("flou"), None);
        assert!(Fond::ALL.iter().all(|f| Fond::parse(f.value()) == Some(*f)));
    }

    #[test]
    fn regles_du_voile() {
        let lua = règles_lua(true);
        assert_eq!(lua.matches("pin = true").count(), 2);
        assert!(règles_lua(false).contains("pin = false"));
        // `no_border` n'est pas un champ d'une règle de fenêtre : Hyprland et
        // Kinesis refusaient la règle entière.
        assert!(!lua.contains("no_border"), "{lua}");
        assert_eq!(lua.matches("border_size = 0").count(), 2);
    }

    #[test]
    fn ecran_logique() {
        let m = serde_json::json!([
            {"focused": false, "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": 0},
            {"focused": true, "x": 1920, "y": 0, "width": 3840, "height": 2160, "scale": 1.5, "transform": 1}
        ]);
        assert_eq!(
            écran_de(&m),
            Some(Écran {
                x: 1920,
                y: 0,
                w: 1440,
                h: 2560
            })
        );
    }
}
