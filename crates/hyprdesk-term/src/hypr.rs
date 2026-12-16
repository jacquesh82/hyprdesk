//! Hyprland vu de HyprTerm (MLG-496), pour le glisser d'un onglet d'une
//! fenêtre à l'autre. Sous Wayland, la fenêtre où le bouton a été pressé
//! garde le pointeur jusqu'au relâchement : les autres fenêtres ne voient
//! rien passer. La position du curseur et les fenêtres qu'il survole
//! viennent donc de l'IPC de Hyprland. Sans Hyprland, tout répond `None` et
//! le glisser retombe sur « détacher dans une nouvelle fenêtre ».

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
pub struct Workspace {
    /// Absent quand rien n'est affiché (`specialWorkspace` de Hyprland
    /// 0.57 : adresse, type et nom vides, pas d'`id`) : 0, aucun bureau.
    #[serde(default)]
    pub id: i64,
}

/// Une fenêtre telle que la décrit `hyprctl clients -j` (coordonnées
/// logiques, celles d'iced).
#[derive(Debug, Clone, Deserialize)]
pub struct Client {
    pub address: String,
    #[serde(default = "yes")]
    pub mapped: bool,
    #[serde(default)]
    pub hidden: bool,
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub workspace: Workspace,
    #[serde(default)]
    pub floating: bool,
    /// Entier (mode) depuis Hyprland 0.42, booléen avant.
    #[serde(default)]
    pub fullscreen: Value,
    #[serde(default)]
    pub pid: i64,
    #[serde(default)]
    pub class: String,
    /// 0 : la fenêtre active, puis dans l'ordre où elles ont eu la main.
    #[serde(rename = "focusHistoryID", default)]
    pub focus_history: i64,
}

fn yes() -> bool {
    true
}

impl Client {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.at[0]
            && y >= self.at[1]
            && x < self.at[0] + self.size[0]
            && y < self.at[1] + self.size[1]
    }

    fn fullscreen(&self) -> bool {
        match &self.fullscreen {
            Value::Bool(b) => *b,
            v => v.as_i64().is_some_and(|n| n != 0),
        }
    }

    /// Rang d'empilement (le plus petit est dessus) : espace spécial, plein
    /// écran, flottante, puis la plus récemment active.
    fn stacking(&self) -> (bool, bool, bool, i64) {
        (
            self.workspace.id >= 0,
            !self.fullscreen(),
            !self.floating,
            self.focus_history,
        )
    }

    /// Une fenêtre de ce processus-ci.
    pub fn ours(&self, class: &str) -> bool {
        self.pid == std::process::id() as i64 && self.class == class
    }
}

#[derive(Debug, Deserialize)]
struct Monitor {
    #[serde(rename = "activeWorkspace")]
    active: Workspace,
    #[serde(rename = "specialWorkspace")]
    special: Option<Workspace>,
}

#[derive(Debug, Deserialize)]
struct Cursor {
    x: f32,
    y: f32,
}

/// Les fenêtres et les bureaux affichés, relevés quand l'onglet quitte sa
/// barre (ils ne bougent pas pendant le glisser).
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub clients: Vec<Client>,
    /// Bureaux affichés sur un écran (spéciaux compris).
    pub visible: Vec<i64>,
}

impl Scene {
    /// La fenêtre du dessus sous un point, quelle que soit son application.
    pub fn top_at(&self, x: f32, y: f32) -> Option<&Client> {
        self.clients
            .iter()
            .filter(|c| c.mapped && !c.hidden && self.visible.contains(&c.workspace.id))
            .filter(|c| c.contains(x, y))
            .min_by_key(|c| c.stacking())
    }
}

#[cfg(unix)]
fn socket() -> Option<std::path::PathBuf> {
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let run = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(
        std::path::PathBuf::from(run)
            .join("hypr")
            .join(sig)
            .join(".socket.sock"),
    )
}

/// Une requête JSON (`j/<commande>`) sur la socket de commande.
#[cfg(unix)]
async fn ask(command: &str) -> Option<Vec<u8>> {
    request(format!("j/{command}")).await
}

/// Amène une fenêtre devant, avec le clavier : sous Wayland, une
/// application ne se le donne pas elle-même. Écrit pour la configuration
/// Lua de Hyprland, sinon pour l'ancienne, qui refuse la première.
pub async fn focus(address: String) {
    #[cfg(unix)]
    if address
        .strip_prefix("0x")
        .is_some_and(|a| a.chars().all(|c| c.is_ascii_hexdigit()))
    {
        let sent = request(format!(
            "/dispatch hl.dsp.focus({{ window = \"address:{address}\" }})"
        ));
        if sent.await.is_none_or(|r| r.trim_ascii() != b"ok") {
            request(format!("/dispatch focuswindow address:{address}")).await;
        }
    }
    #[cfg(windows)]
    let _ = address;
}

#[cfg(unix)]
async fn request(command: String) -> Option<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let path = socket()?;
    let exchange = async {
        let mut s = tokio::net::UnixStream::connect(path).await.ok()?;
        s.write_all(command.as_bytes()).await.ok()?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.ok()?;
        Some(buf)
    };
    tokio::time::timeout(std::time::Duration::from_millis(250), exchange)
        .await
        .ok()?
}

#[cfg(windows)]
async fn ask(_: &str) -> Option<Vec<u8>> {
    None
}

pub async fn scene() -> Option<Scene> {
    let (clients, monitors) = tokio::join!(ask("clients"), ask("monitors"));
    let clients: Vec<Client> = serde_json::from_slice(&clients?).ok()?;
    let monitors: Vec<Monitor> = serde_json::from_slice(&monitors?).ok()?;
    let visible = monitors
        .iter()
        .flat_map(|m| [Some(m.active.id), m.special.as_ref().map(|s| s.id)])
        .flatten()
        .filter(|id| *id != 0)
        .collect();
    Some(Scene { clients, visible })
}

/// Position du curseur, en coordonnées logiques du bureau.
pub async fn cursor() -> Option<(f32, f32)> {
    let c: Cursor = serde_json::from_slice(&ask("cursorpos").await?).ok()?;
    Some((c.x, c.y))
}

/// La fenêtre active (`{}` quand aucune ne l'est : `None`).
pub async fn active() -> Option<Client> {
    serde_json::from_slice(&ask("activewindow").await?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(
        addr: &str,
        at: [f32; 2],
        size: [f32; 2],
        ws: i64,
        floating: bool,
        focus: i64,
    ) -> Client {
        Client {
            address: addr.into(),
            mapped: true,
            hidden: false,
            at,
            size,
            workspace: Workspace { id: ws },
            floating,
            fullscreen: Value::from(0),
            pid: 1,
            class: "x".into(),
            focus_history: focus,
        }
    }

    #[test]
    fn reads_hyprctl_json() {
        let json = br#"[{"address":"0x1","mapped":true,"hidden":false,"at":[21,57],
            "size":[973,1264],"workspace":{"id":4,"name":"4"},"floating":false,
            "fullscreen":0,"pid":42,"class":"io.github.jacquesh82.HyprTerm",
            "focusHistoryID":3}]"#;
        let v: Vec<Client> = serde_json::from_slice(json).unwrap();
        assert_eq!(v[0].size, [973.0, 1264.0]);
        assert_eq!(v[0].focus_history, 3);
        let m: Vec<Monitor> = serde_json::from_slice(
            br#"[{"activeWorkspace":{"address":"5","id":5,"type":"normal","name":"5"},
                "specialWorkspace":{"address":"","type":"","name":""}}]"#,
        )
        .unwrap();
        assert_eq!(m[0].active.id, 5);
    }

    #[test]
    fn picks_the_window_on_top() {
        let scene = Scene {
            clients: vec![
                client("tiled", [0.0, 0.0], [1000.0, 800.0], 1, false, 0),
                client("float", [100.0, 100.0], [300.0, 200.0], 1, true, 4),
                client("hidden-ws", [0.0, 0.0], [1000.0, 800.0], 2, true, 1),
                client("special", [600.0, 0.0], [400.0, 400.0], -98, false, 9),
            ],
            visible: vec![1, -98],
        };
        assert_eq!(scene.top_at(150.0, 150.0).unwrap().address, "float");
        assert_eq!(scene.top_at(50.0, 700.0).unwrap().address, "tiled");
        assert_eq!(scene.top_at(700.0, 100.0).unwrap().address, "special");
        assert!(scene.top_at(2000.0, 100.0).is_none());
    }
}
