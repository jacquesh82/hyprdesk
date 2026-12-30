//! Fenêtre de dialogue du portail (MLG-434) : le mécanisme commun à tous les
//! dialogues que hyprdesk sert pour xdg-desktop-portal (FileChooser,
//! Wallpaper, Background, et ceux à venir : Access, AppChooser, Print…).
//!
//! Un dialogue est une vraie fenêtre `xdg_toplevel`, pas un calque
//! wlr-layer-shell : Hyprland la déplace (Alt + glisser, `movewindow`), elle
//! flotte, centrée sur l'application. Elle est rattachée à la fenêtre de
//! l'application (`parent_window` du portail : `wayland:<handle>` importé par
//! xdg-foreign v2) et modale pour elle seule (xdg-dialog v1) ; les autres
//! fenêtres restent utilisables.
//!
//! Un dialogue naît ainsi, dans le démon comme dans le socle
//! `hyprdesk-portal` (iced_layershell ouvre ses fenêtres xdg à côté de ses
//! calques) :
//!
//! ```ignore
//! poser_règle();
//! Task::done(Msg::NewBaseWindow { settings: réglages(titre, taille, &parent), id })
//! ```
//!
//! Sans parent `wayland:` (`x11:`, rien, ou un portail sans `parent_window`
//! comme Background), [`centre_sur`] et [`déplacer_lua`] placent la fenêtre
//! au centre de celle de l'application, trouvée par [`géométrie_de`].

use iced_layershell::actions::IcedXdgWindowSettings;
use serde_json::Value;

/// Classe (`app_id`) de toutes les fenêtres de dialogue : une seule règle de
/// fenêtre de Hyprland les tient.
pub const CLASSE: &str = "hyprdesk-dialog";

/// La fenêtre de l'application qui demande, telle que le portail la décrit
/// (`parent_window`, spec « Window Identifiers »).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Parent {
    /// Aucune fenêtre donnée (chaîne vide, ou forme inconnue).
    #[default]
    Aucun,
    /// `wayland:<handle>` : handle exporté par l'application (xdg-foreign v2).
    Wayland(String),
    /// `x11:<XID en hexadécimal>` : fenêtre XWayland.
    X11(u32),
}

impl Parent {
    pub fn parse(parent_window: &str) -> Parent {
        let s = parent_window.trim();
        if let Some(h) = s.strip_prefix("wayland:") {
            let h = h.trim();
            if h.is_empty() {
                Parent::Aucun
            } else {
                Parent::Wayland(h.to_string())
            }
        } else if let Some(x) = s.strip_prefix("x11:") {
            let x = x.trim();
            let x = x
                .strip_prefix("0x")
                .or_else(|| x.strip_prefix("0X"))
                .unwrap_or(x);
            match u32::from_str_radix(x, 16) {
                Ok(id) if id != 0 => Parent::X11(id),
                _ => Parent::Aucun,
            }
        } else {
            Parent::Aucun
        }
    }

    /// Le handle xdg-foreign à importer, pour un parent `wayland:`.
    pub fn handle(&self) -> Option<&str> {
        match self {
            Parent::Wayland(h) => Some(h),
            _ => None,
        }
    }
}

/// Les réglages de la fenêtre d'un dialogue : classe commune, titre propre,
/// taille de la carte, décorations du serveur (bordure, coins et ombre de
/// Hyprland, comme toute fenêtre), parent importé et modalité. Modale
/// seulement avec un parent : sans lui, rien à bloquer.
pub fn réglages(titre: &str, taille: (u32, u32), parent: &Parent) -> IcedXdgWindowSettings {
    let parent_handle = parent.handle().map(str::to_string);
    IcedXdgWindowSettings {
        title: Some(titre.to_string()),
        app_id: Some(CLASSE.to_string()),
        size: Some(taille),
        client_side_decorations: false,
        modal: parent_handle.is_some(),
        parent_handle,
    }
}

/// La règle de fenêtre des dialogues : flottants, centrés (Hyprland centre
/// sur l'écran ; [`déplacer_lua`] recentre sur l'application au besoin).
/// Idempotente : l'ancienne règle est retirée avant d'être reposée (un
/// rechargement de la configuration de Hyprland l'efface).
///
/// `épinglé` : le dialogue l'est aussi, voir [`demandeur_épinglé`].
pub fn règle_lua(épinglé: bool) -> String {
    format!(
        "if __hyprdesk_dialog then pcall(function() __hyprdesk_dialog:set_enabled(false) end) end\n\
         __hyprdesk_dialog = hl.window_rule({{ name = \"hyprdesk-dialog\", \
         match = {{ class = \"^({CLASSE})$\" }}, float = true, pin = {épinglé}, center = true }})\n"
    )
}

/// La fenêtre active, d'où vient la demande, est épinglée (les Réglages) :
/// elle passe devant les autres, son dialogue doit l'être aussi pour ne pas
/// s'ouvrir dessous.
pub fn demandeur_épinglé() -> bool {
    hyprpanel_core::ipc::query_json("activewindow")
        .is_ok_and(|w| w["pinned"].as_bool() == Some(true))
}

/// Pose la règle (bloquant, court) : à appeler avant d'ouvrir un dialogue.
/// Hors Hyprland, rien : la fenêtre s'ouvre là où le compositeur la met.
pub fn poser_règle() {
    if let Err(e) = hyprpanel_core::ipc::eval(&règle_lua(demandeur_épinglé())) {
        tracing::debug!("règle des dialogues non posée : {e}");
    }
}

/// Position et taille (logiques) d'une fenêtre de `hyprctl clients -j`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Géométrie {
    pub x: i32,
    pub y: i32,
    pub largeur: i32,
    pub hauteur: i32,
}

/// La fenêtre de l'application : par son pid d'abord (appelant du bus), puis
/// par sa classe (`app_id`, ou son dernier segment, casse ignorée, comme
/// `filechooser::screen_of`). La plus récemment focalisée l'emporte ; les
/// dialogues de hyprdesk eux-mêmes sont écartés.
pub fn géométrie_de(clients: &Value, app_id: &str, pid: Option<u32>) -> Option<Géométrie> {
    let list = clients.as_array()?;
    let id = app_id.trim().trim_end_matches(".desktop").to_lowercase();
    let last = id.rsplit('.').next().unwrap_or(&id).to_string();
    let visibles = list.iter().filter(|c| {
        c["mapped"].as_bool().unwrap_or(true)
            && !c["hidden"].as_bool().unwrap_or(false)
            && c["class"].as_str() != Some(CLASSE)
    });
    let par_pid = |c: &&Value| pid.is_some_and(|p| c["pid"].as_i64() == Some(i64::from(p)));
    let par_classe = |c: &&Value| {
        !id.is_empty()
            && c["class"]
                .as_str()
                .or(c["initialClass"].as_str())
                .map(str::to_lowercase)
                .is_some_and(|k| k == id || k == last)
    };
    let récente = |c: &&Value| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX);
    let choisie = visibles
        .clone()
        .filter(par_pid)
        .min_by_key(récente)
        .or_else(|| visibles.filter(par_classe).min_by_key(récente))?;
    let pair = |k: &str| -> Option<(i32, i32)> {
        let a = choisie[k].as_array()?;
        Some((a.first()?.as_i64()? as i32, a.get(1)?.as_i64()? as i32))
    };
    let (x, y) = pair("at")?;
    let (largeur, hauteur) = pair("size")?;
    Some(Géométrie {
        x,
        y,
        largeur,
        hauteur,
    })
}

/// Coin haut-gauche d'une fenêtre de `taille` centrée sur `parent`.
pub fn centre_sur(parent: Géométrie, taille: (u32, u32)) -> (i32, i32) {
    let (w, h) = (taille.0 as i32, taille.1 as i32);
    (
        parent.x + (parent.largeur - w) / 2,
        parent.y + (parent.hauteur - h) / 2,
    )
}

/// Le dispatcher qui pose la fenêtre `adresse` en `(x, y)` (coordonnées
/// globales de Hyprland), à passer à `hyprpanel_core::ipc::dispatch`.
/// Syntaxe mesurée sur Hyprland 0.57.2 (MLG-434, étape 3) : `x` et `y` sans
/// `relative` posent le coin haut-gauche.
pub fn déplacer_lua(adresse: &str, (x, y): (i32, i32)) -> String {
    format!(
        "hl.dsp.window.move({{ x = {x}, y = {y}, window = \"address:{}\" }})",
        hyprpanel_core::ipc::lua_escape(adresse)
    )
}

/// Ce que le dialogue sait de l'application qui demande : sa fenêtre
/// (`parent_window`), son `app_id` et le pid de sa connexion au bus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Demandeur {
    pub parent: Parent,
    pub app_id: String,
    pub pid: Option<u32>,
}

/// L'adresse de la fenêtre de dialogue `titre` ouverte par le processus
/// `pid` (la plus récente s'il y en a plusieurs).
pub fn adresse_du_dialogue(clients: &Value, pid: u32, titre: &str) -> Option<String> {
    clients
        .as_array()?
        .iter()
        .filter(|c| {
            c["class"].as_str() == Some(CLASSE)
                && c["pid"].as_i64() == Some(i64::from(pid))
                && c["title"].as_str() == Some(titre)
        })
        .min_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX))
        .and_then(|c| c["address"].as_str().map(str::to_string))
}

/// L'adresse et la taille de la fenêtre la plus récente de classe
/// `classe` (et de titre `titre`, s'il est donné), quel que soit son
/// processus : une fenêtre de HyprFiles qui sert un dialogue (MLG-600).
pub fn fenêtre_de_classe(
    clients: &Value,
    classe: &str,
    titre: Option<&str>,
) -> Option<(String, (u32, u32))> {
    let c = clients
        .as_array()?
        .iter()
        .filter(|c| {
            c["class"].as_str() == Some(classe)
                && titre.is_none_or(|t| c["title"].as_str() == Some(t))
        })
        .min_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX))?;
    let adresse = c["address"].as_str()?.to_string();
    let w = c["size"][0].as_u64()? as u32;
    let h = c["size"][1].as_u64()? as u32;
    Some((adresse, (w, h)))
}

/// Centre sur l'application la fenêtre de classe `classe` (et de titre
/// `titre`) et lui donne le clavier, comme [`centrer`] pour les dialogues de
/// ce processus (bloquant, à lancer dans un fil ; 2 s d'attente au plus).
pub fn centrer_classe(classe: &str, titre: Option<&str>, demandeur: &Demandeur) {
    use hyprpanel_core::ipc;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let Ok(clients) = ipc::query_json("clients") else {
            return;
        };
        let Some((adresse, taille)) = fenêtre_de_classe(&clients, classe, titre) else {
            continue;
        };
        if let Some(coin) = place(&clients, &adresse, taille, demandeur)
            && let Err(e) = ipc::dispatch(&déplacer_lua(&adresse, coin))
        {
            tracing::debug!("fenêtre {classe} : non déplacée : {e}");
        }
        if let Err(e) = ipc::dispatch(&focaliser_lua(&adresse)) {
            tracing::debug!("fenêtre {classe} : clavier non donné : {e}");
        }
        return;
    }
}

/// Le dispatcher qui donne le clavier à la fenêtre `adresse`.
pub fn focaliser_lua(adresse: &str) -> String {
    format!(
        "hl.dsp.focus({{ window = \"address:{}\" }})",
        hyprpanel_core::ipc::lua_escape(adresse)
    )
}

/// Rend le clavier au dialogue `titre` de ce processus (bloquant, court : à
/// lancer dans un fil), après une surface qui l'avait pris, comme le Coup
/// d'œil. Un court délai laisse le calque se retirer : tant qu'un calque
/// exclusif est là, Hyprland ne donne le clavier à aucune fenêtre, et après
/// lui il le donne à la fenêtre sous la souris (`follow_mouse`).
pub fn focaliser(titre: &str) {
    use hyprpanel_core::ipc;
    std::thread::sleep(std::time::Duration::from_millis(120));
    let Ok(clients) = ipc::query_json("clients") else {
        return;
    };
    if let Some(adresse) = adresse_du_dialogue(&clients, std::process::id(), titre)
        && let Err(e) = ipc::dispatch(&focaliser_lua(&adresse))
    {
        tracing::debug!("dialogue {titre} : clavier non rendu : {e}");
    }
}

/// Centre le dialogue `titre` de ce processus sur la fenêtre de
/// l'application et lui donne le clavier (bloquant, à lancer dans un fil) :
/// attend que la fenêtre paraisse (2 s au plus), puis la déplace. Sans
/// fenêtre de l'application trouvée, le dialogue reste où la règle l'a mis
/// (centré sur l'écran). Le clavier lui est donné dans les deux cas : sans
/// cela, il restait parfois à la fenêtre sous la souris (`follow_mouse`),
/// Échap et la saisie allaient ailleurs (mesuré à l'étape 3).
pub fn centrer(titre: &str, taille: (u32, u32), demandeur: &Demandeur) {
    use hyprpanel_core::ipc;
    let pid = std::process::id();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let Ok(clients) = ipc::query_json("clients") else {
            return;
        };
        let Some(adresse) = adresse_du_dialogue(&clients, pid, titre) else {
            continue;
        };
        match place(&clients, &adresse, taille, demandeur) {
            Some(coin) => {
                if let Err(e) = ipc::dispatch(&déplacer_lua(&adresse, coin)) {
                    tracing::debug!("dialogue {titre} : non déplacé : {e}");
                }
            }
            None => tracing::debug!(
                "dialogue {titre} : fenêtre de {} introuvable sur son espace de travail, \
                 laissé au centre de l'écran",
                demandeur.app_id
            ),
        }
        if let Err(e) = ipc::dispatch(&focaliser_lua(&adresse)) {
            tracing::debug!("dialogue {titre} : clavier non donné : {e}");
        }
        return;
    }
}

/// Où poser le dialogue `adresse` : au centre de la fenêtre de
/// l'application, cherchée parmi celles de l'espace de travail où le
/// dialogue s'est ouvert seulement (une fenêtre d'un autre espace l'enverrait
/// hors de son écran). `None` : rien à faire.
pub fn place(
    clients: &Value,
    adresse: &str,
    taille: (u32, u32),
    demandeur: &Demandeur,
) -> Option<(i32, i32)> {
    let list = clients.as_array()?;
    let espace = |c: &Value| c["workspace"]["id"].as_i64();
    let ici = espace(
        list.iter()
            .find(|c| c["address"].as_str() == Some(adresse))?,
    )?;
    let voisines = Value::Array(
        list.iter()
            .filter(|c| espace(c) == Some(ici))
            .cloned()
            .collect(),
    );
    géométrie_de(&voisines, &demandeur.app_id, demandeur.pid).map(|g| centre_sur(g, taille))
}

/// Sur quoi centrer une fenêtre de hyprdesk qui ne sert pas une demande du
/// portail, comme le Coup d'œil (MLG-435).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ancre {
    /// L'écran actif, celui du pointeur : la règle des dialogues y centre la
    /// fenêtre, rien à déplacer (icônes du bureau, Exposé).
    Écran,
    /// Le dialogue de ce processus qui porte ce titre (dialogue de fichiers).
    Dialogue(String),
    /// La fenêtre focalisée juste avant elle sur son espace de travail :
    /// celle qui l'a demandée (gestionnaire de fichiers, terminal).
    Précédente,
}

/// Coin haut-gauche de la fenêtre `adresse` (de `taille`) centrée sur son
/// ancre, gardée dans l'écran de l'ancre. L'ancre est cherchée sur l'espace
/// de travail de la fenêtre seulement. `None` : rien à déplacer (ancre
/// [`Ancre::Écran`], ou introuvable).
pub fn place_sur_ancre(
    clients: &Value,
    monitors: &Value,
    adresse: &str,
    taille: (u32, u32),
    ancre: &Ancre,
    pid: u32,
) -> Option<(i32, i32)> {
    let list = clients.as_array()?;
    let espace = |c: &Value| c["workspace"]["id"].as_i64();
    let ici = espace(
        list.iter()
            .find(|c| c["address"].as_str() == Some(adresse))?,
    )?;
    let visibles = list.iter().filter(|c| {
        espace(c) == Some(ici)
            && c["address"].as_str() != Some(adresse)
            && c["mapped"].as_bool().unwrap_or(true)
            && !c["hidden"].as_bool().unwrap_or(false)
    });
    let récente = |c: &&Value| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX);
    let choisie = match ancre {
        Ancre::Écran => return None,
        Ancre::Dialogue(titre) => visibles
            .filter(|c| {
                c["class"].as_str() == Some(CLASSE)
                    && c["pid"].as_i64() == Some(i64::from(pid))
                    && c["title"].as_str() == Some(titre.as_str())
            })
            .min_by_key(récente)?,
        Ancre::Précédente => visibles.min_by_key(récente)?,
    };
    let pair = |k: &str| -> Option<(i32, i32)> {
        let a = choisie[k].as_array()?;
        Some((a.first()?.as_i64()? as i32, a.get(1)?.as_i64()? as i32))
    };
    let (x, y) = pair("at")?;
    let (largeur, hauteur) = pair("size")?;
    let coin = centre_sur(
        Géométrie {
            x,
            y,
            largeur,
            hauteur,
        },
        taille,
    );
    Some(
        match choisie["monitor"]
            .as_i64()
            .and_then(|id| écran_de(monitors, id))
        {
            Some(é) => dans_l_écran(coin, taille, é),
            None => coin,
        },
    )
}

/// La zone (logique) de l'écran `id` de `hyprctl monitors -j` : taille en
/// pixels divisée par l'échelle, côtés échangés quand il est tourné d'un
/// quart de tour.
pub fn écran_de(monitors: &Value, id: i64) -> Option<Géométrie> {
    let m = monitors
        .as_array()?
        .iter()
        .find(|m| m["id"].as_i64() == Some(id))?;
    let scale = m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
    let (mut w, mut h) = (m["width"].as_f64()?, m["height"].as_f64()?);
    if m["transform"].as_i64().unwrap_or(0) % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    Some(Géométrie {
        x: m["x"].as_i64()? as i32,
        y: m["y"].as_i64()? as i32,
        largeur: (w / scale).round() as i32,
        hauteur: (h / scale).round() as i32,
    })
}

/// Le coin ramené pour que la fenêtre tienne dans l'écran ; plus grande que
/// lui, elle part de son bord haut-gauche.
pub fn dans_l_écran((x, y): (i32, i32), taille: (u32, u32), écran: Géométrie) -> (i32, i32) {
    let borne = |v: i32, début: i32, côté: i32, t: u32| {
        let fin = début + côté - t as i32;
        if fin < début {
            début
        } else {
            v.clamp(début, fin)
        }
    };
    (
        borne(x, écran.x, écran.largeur, taille.0),
        borne(y, écran.y, écran.hauteur, taille.1),
    )
}

/// Centre la fenêtre `titre` de ce processus sur son ancre et lui donne le
/// clavier (bloquant, à lancer dans un fil) : attend qu'elle paraisse (2 s
/// au plus), comme [`centrer`] pour les dialogues.
pub fn placer(titre: &str, taille: (u32, u32), ancre: &Ancre) {
    use hyprpanel_core::ipc;
    let pid = std::process::id();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let Ok(clients) = ipc::query_json("clients") else {
            return;
        };
        let Some(adresse) = adresse_du_dialogue(&clients, pid, titre) else {
            continue;
        };
        let monitors = ipc::query_json("monitors").unwrap_or(Value::Null);
        if let Some(coin) = place_sur_ancre(&clients, &monitors, &adresse, taille, ancre, pid)
            && let Err(e) = ipc::dispatch(&déplacer_lua(&adresse, coin))
        {
            tracing::debug!("fenêtre {titre} : non déplacée : {e}");
        }
        if let Err(e) = ipc::dispatch(&focaliser_lua(&adresse)) {
            tracing::debug!("fenêtre {titre} : clavier non donné : {e}");
        }
        return;
    }
}

/// Les protocoles du compositeur dont un dialogue a besoin : sans le premier,
/// il n'est pas rattaché à la fenêtre de l'application ; sans le second, il
/// n'est pas modal pour elle. Il s'ouvre dans les deux cas.
pub const PROTOCOLES: [&str; 2] = ["zxdg_importer_v2", "xdg_wm_dialog_v1"];

/// Les lignes de la section de `hyprdesk doctor`, d'après les interfaces
/// que le compositeur annonce (`Err` : compositeur injoignable).
pub fn lignes(globaux: Result<&[String], &str>) -> Vec<(bool, String)> {
    let globaux = match globaux {
        Ok(g) => g,
        Err(e) => {
            return vec![(
                false,
                crate::tr!("compositeur Wayland injoignable : {e}", e = e),
            )];
        }
    };
    let a = |i: &str| globaux.iter().any(|g| g == i);
    let mut v = vec![if a(PROTOCOLES[0]) {
        (
            true,
            crate::i18n::tr(
                "rattachés à la fenêtre de l'application (xdg-foreign v2, zxdg_importer_v2)",
            )
            .to_string(),
        )
    } else {
        (
            false,
            crate::i18n::tr(
                "xdg-foreign v2 absent du compositeur : dialogues sans parent, centrés sur l'application par hyprdesk",
            )
            .to_string(),
        )
    }];
    v.push(if a(PROTOCOLES[1]) {
        (
            true,
            crate::i18n::tr("modaux pour l'application seule (xdg-dialog v1, xdg_wm_dialog_v1)")
                .to_string(),
        )
    } else {
        (
            false,
            crate::i18n::tr(
                "xdg-dialog v1 absent du compositeur : dialogues non modaux, l'application reste cliquable",
            )
            .to_string(),
        )
    });
    v
}

/// Les interfaces que le compositeur annonce (registre Wayland).
pub fn globaux_du_compositeur() -> Result<Vec<String>, String> {
    use wayland_client::protocol::wl_registry;
    use wayland_client::{Connection, Dispatch, QueueHandle};
    struct Globaux(Vec<String>);
    impl Dispatch<wl_registry::WlRegistry, ()> for Globaux {
        fn event(
            state: &mut Self,
            _: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global { interface, .. } = event {
                state.0.push(interface);
            }
        }
    }
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let mut queue = conn.new_event_queue::<Globaux>();
    conn.display().get_registry(&queue.handle(), ());
    let mut st = Globaux(Vec::new());
    queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
    Ok(st.0)
}

/// Section « Dialogues du portail » de `hyprdesk doctor`.
pub fn rapport() -> String {
    let globaux = globaux_du_compositeur();
    let mut s = crate::i18n::tr("Dialogues du portail (fenêtres) :").to_string();
    for (ok, l) in lignes(globaux.as_deref().map_err(String::as_str)) {
        s += &format!("\n  {} {l}", if ok { "✓" } else { "✗" });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fenetre_de_classe_la_plus_recente() {
        let clients = serde_json::json!([
            {"class": "io.github.jacquesh82.HyprFiles.Chooser", "title": "Ouvrir", "address": "0xa",
             "size": [960, 640], "focusHistoryID": 3},
            {"class": "io.github.jacquesh82.HyprFiles.Chooser", "title": "Ouvrir", "address": "0xb",
             "size": [900, 600], "focusHistoryID": 0},
            {"class": "io.github.jacquesh82.HyprFiles", "title": "Ouvrir", "address": "0xc",
             "size": [10, 10], "focusHistoryID": 1}
        ]);
        let c = "io.github.jacquesh82.HyprFiles.Chooser";
        assert_eq!(
            fenêtre_de_classe(&clients, c, Some("Ouvrir")),
            Some(("0xb".into(), (900, 600)))
        );
        assert_eq!(fenêtre_de_classe(&clients, c, Some("Autre")), None);
        assert_eq!(
            fenêtre_de_classe(&clients, c, None).map(|f| f.0),
            Some("0xb".into())
        );
    }

    #[test]
    fn doctor_des_dialogues() {
        let tous: Vec<String> = ["wl_compositor", "zxdg_importer_v2", "xdg_wm_dialog_v1"]
            .map(String::from)
            .to_vec();
        let l = lignes(Ok(&tous));
        assert_eq!(l.len(), 2);
        assert!(l.iter().all(|(ok, _)| *ok));
        // Un seul des deux : l'autre dit ce qui manque et ce qu'il en coûte.
        let sans_dialog: Vec<String> = vec!["zxdg_importer_v2".into()];
        let l = lignes(Ok(&sans_dialog));
        assert!(l[0].0 && !l[1].0);
        assert!(l[1].1.contains("xdg-dialog v1"));
        let l = lignes(Ok(&[]));
        assert!(!l[0].0 && l[0].1.contains("xdg-foreign v2"));
        // Injoignable : une ligne, la raison.
        let l = lignes(Err("pas de WAYLAND_DISPLAY"));
        assert_eq!(l.len(), 1);
        assert!(!l[0].0 && l[0].1.contains("pas de WAYLAND_DISPLAY"));
    }

    #[test]
    fn parent_du_portail() {
        assert_eq!(Parent::parse(""), Parent::Aucun);
        assert_eq!(
            Parent::parse("wayland:7f3a-handle"),
            Parent::Wayland("7f3a-handle".into())
        );
        assert_eq!(Parent::parse("wayland:"), Parent::Aucun);
        assert_eq!(Parent::parse("x11:3a00004"), Parent::X11(0x3a0_0004));
        assert_eq!(Parent::parse("x11:0x3a00004"), Parent::X11(0x3a0_0004));
        assert_eq!(Parent::parse("x11:zz"), Parent::Aucun);
        assert_eq!(Parent::parse("x11:0"), Parent::Aucun);
        assert_eq!(Parent::parse("mir:1"), Parent::Aucun);
        assert_eq!(Parent::Wayland("h".into()).handle(), Some("h"));
        assert_eq!(Parent::X11(1).handle(), None);
    }

    #[test]
    fn réglages_d_un_dialogue() {
        let r = réglages("Ouvrir", (900, 600), &Parent::parse("wayland:abc"));
        assert_eq!(r.app_id.as_deref(), Some(CLASSE));
        assert_eq!(r.title.as_deref(), Some("Ouvrir"));
        assert_eq!(r.size, Some((900, 600)));
        assert_eq!(r.parent_handle.as_deref(), Some("abc"));
        assert!(r.modal && !r.client_side_decorations);
        // Sans parent wayland : ni import, ni modalité.
        for p in ["", "x11:3a00004"] {
            let r = réglages("Fond", (560, 400), &Parent::parse(p));
            assert_eq!(r.parent_handle, None);
            assert!(!r.modal);
        }
    }

    #[test]
    fn règle_des_dialogues() {
        let l = règle_lua(false);
        assert!(l.contains("class = \"^(hyprdesk-dialog)$\""));
        assert!(l.contains("float = true") && l.contains("center = true"));
        assert!(l.contains("pin = false") && règle_lua(true).contains("pin = true"));
        // Reposée sans s'empiler : l'ancienne est retirée d'abord.
        assert!(l.find("set_enabled(false)") < l.find("hl.window_rule"));
    }

    fn clients() -> Value {
        serde_json::json!([
            {"class": "kitty", "pid": 10, "at": [0, 0], "size": [800, 600],
             "focusHistoryID": 0, "mapped": true, "hidden": false},
            {"class": "org.mozilla.firefox", "pid": 20, "at": [1920, 40], "size": [1600, 1000],
             "focusHistoryID": 3, "mapped": true, "hidden": false},
            {"class": "org.mozilla.firefox", "pid": 20, "at": [100, 100], "size": [1000, 800],
             "focusHistoryID": 1, "mapped": true, "hidden": false},
            {"class": "brave-browser", "pid": 30, "at": [5, 5], "size": [10, 10],
             "focusHistoryID": 2, "mapped": true, "hidden": true},
            {"class": "hyprdesk-dialog", "pid": 40, "at": [0, 0], "size": [10, 10],
             "focusHistoryID": 0, "mapped": true, "hidden": false}
        ])
    }

    #[test]
    fn fenêtre_de_l_application() {
        let c = clients();
        // Par la classe (dernier segment aussi), la plus récente d'abord.
        let g = géométrie_de(&c, "org.mozilla.firefox", None).unwrap();
        assert_eq!((g.x, g.y, g.largeur, g.hauteur), (100, 100, 1000, 800));
        assert_eq!(géométrie_de(&c, "Firefox.desktop", None), None);
        assert_eq!(
            géométrie_de(&c, "kitty.desktop", None).map(|g| g.largeur),
            Some(800)
        );
        // Par le pid avant la classe.
        assert_eq!(géométrie_de(&c, "kitty", Some(20)).map(|g| g.x), Some(100));
        // Masquée, inconnue, ou un dialogue de hyprdesk : rien.
        assert_eq!(géométrie_de(&c, "brave-browser", None), None);
        assert_eq!(géométrie_de(&c, "", None), None);
        assert_eq!(géométrie_de(&c, CLASSE, Some(40)), None);
        assert_eq!(géométrie_de(&Value::Null, "kitty", None), None);
    }

    #[test]
    fn centrée_sur_l_application() {
        let p = Géométrie {
            x: 100,
            y: 100,
            largeur: 1000,
            hauteur: 800,
        };
        assert_eq!(centre_sur(p, (600, 400)), (300, 300));
        // Plus grande que l'application : déborde également des deux côtés.
        assert_eq!(centre_sur(p, (1200, 800)), (0, 100));
        assert_eq!(
            déplacer_lua("0xabc", (300, 300)),
            "hl.dsp.window.move({ x = 300, y = 300, window = \"address:0xabc\" })"
        );
        assert_eq!(
            focaliser_lua("0xabc"),
            "hl.dsp.focus({ window = \"address:0xabc\" })"
        );
    }

    #[test]
    fn adresse_du_dialogue_ouvert() {
        let c = serde_json::json!([
            {"class": "hyprdesk-dialog", "pid": 7, "title": "Fond", "address": "0xa",
             "focusHistoryID": 4},
            {"class": "hyprdesk-dialog", "pid": 7, "title": "Fond", "address": "0xb",
             "focusHistoryID": 1},
            {"class": "hyprdesk-dialog", "pid": 8, "title": "Fond", "address": "0xc",
             "focusHistoryID": 0},
            {"class": "kitty", "pid": 7, "title": "Fond", "address": "0xd",
             "focusHistoryID": 0}
        ]);
        // Le plus récent de ce processus, de cette classe, de ce titre.
        assert_eq!(adresse_du_dialogue(&c, 7, "Fond").as_deref(), Some("0xb"));
        assert_eq!(adresse_du_dialogue(&c, 8, "Fond").as_deref(), Some("0xc"));
        assert_eq!(adresse_du_dialogue(&c, 7, "Autre"), None);
        assert_eq!(adresse_du_dialogue(&c, 9, "Fond"), None);
        assert_eq!(Demandeur::default().parent, Parent::Aucun);
    }

    #[test]
    fn place_sur_l_espace_du_dialogue() {
        let c = serde_json::json!([
            {"class": "hyprdesk-dialog", "pid": 7, "address": "0xd", "at": [1000, 600],
             "size": [560, 200], "workspace": {"id": 1}, "focusHistoryID": 0},
            {"class": "brave-browser", "pid": 9, "address": "0x1", "at": [20, 60],
             "size": [1160, 680], "workspace": {"id": 1}, "focusHistoryID": 3},
            {"class": "brave-browser", "pid": 9, "address": "0x2", "at": [2580, 20],
             "size": [1400, 1440], "workspace": {"id": 7}, "focusHistoryID": 1}
        ]);
        let qui = |app_id: &str| Demandeur {
            app_id: app_id.into(),
            ..Default::default()
        };
        // La plus récente est sur un autre espace : celle d'ici l'emporte.
        assert_eq!(
            place(&c, "0xd", (560, 200), &qui("brave-browser")),
            Some((320, 300))
        );
        // Aucune fenêtre de l'application ici, ou dialogue inconnu : rien.
        assert_eq!(place(&c, "0xd", (560, 200), &qui("kitty")), None);
        assert_eq!(place(&c, "0xz", (560, 200), &qui("brave-browser")), None);
    }

    /// MLG-435 : le Coup d'œil se centre sur le dialogue qui l'a ouvert, ou
    /// sur la fenêtre focalisée avant lui, sur son espace de travail, gardé
    /// dans l'écran ; sur l'écran seul, rien à déplacer.
    #[test]
    fn place_sur_son_ancre() {
        let c = serde_json::json!([
            {"class": CLASSE, "pid": 7, "title": "Coup d'œil", "address": "0xq",
             "at": [900, 400], "size": [820, 620], "workspace": {"id": 1},
             "monitor": 0, "focusHistoryID": 0},
            {"class": CLASSE, "pid": 7, "title": "Ouvrir", "address": "0xd",
             "at": [200, 100], "size": [1000, 700], "workspace": {"id": 1},
             "monitor": 0, "focusHistoryID": 1},
            {"class": "thunar", "pid": 9, "title": "Images", "address": "0xt",
             "at": [2000, 900], "size": [500, 500], "workspace": {"id": 1},
             "monitor": 0, "focusHistoryID": 2},
            {"class": "kitty", "pid": 3, "title": "~", "address": "0xk",
             "at": [2600, 0], "size": [800, 600], "workspace": {"id": 4},
             "monitor": 2, "focusHistoryID": 1}
        ]);
        let m = serde_json::json!([
            {"id": 0, "x": 0, "y": 0, "width": 2560, "height": 1440, "scale": 1.0, "transform": 0},
            {"id": 2, "x": 2560, "y": 0, "width": 2560, "height": 1440, "scale": 1.0, "transform": 1}
        ]);
        let t = (820, 620);
        let sur = |a: &Ancre| place_sur_ancre(&c, &m, "0xq", t, a, 7);
        // Le dialogue de fichiers : centré sur lui.
        assert_eq!(sur(&Ancre::Dialogue("Ouvrir".into())), Some((290, 140)));
        assert_eq!(sur(&Ancre::Dialogue("Autre".into())), None);
        assert_eq!(
            place_sur_ancre(&c, &m, "0xq", t, &Ancre::Dialogue("Ouvrir".into()), 8),
            None
        );
        // La précédente sur l'espace (le dialogue ici, la kitty est ailleurs).
        assert_eq!(sur(&Ancre::Précédente), Some((290, 140)));
        assert_eq!(sur(&Ancre::Écran), None);
        assert_eq!(
            place_sur_ancre(&c, &m, "0xz", t, &Ancre::Précédente, 7),
            None
        );
        // Une petite fenêtre au bord : le Coup d'œil reste dans l'écran.
        let mut c2 = c.clone();
        c2[1]["workspace"]["id"] = 2.into();
        let p = place_sur_ancre(&c2, &m, "0xq", t, &Ancre::Précédente, 7);
        // (centrée sur la thunar : (1840, 840), ramenée à (1740, 820)).
        assert_eq!(p, Some((2560 - 820, 1440 - 620)));
        // Écran tourné et mis à l'échelle : côtés échangés, divisés.
        let é = écran_de(&m, 2).unwrap();
        assert_eq!((é.x, é.largeur, é.hauteur), (2560, 1440, 2560));
        let m3 = serde_json::json!([{"id": 1, "x": 960, "y": 1440, "width": 2560,
            "height": 720, "scale": 1.6, "transform": 0}]);
        let é = écran_de(&m3, 1).unwrap();
        assert_eq!((é.largeur, é.hauteur), (1600, 450));
        assert_eq!(écran_de(&m3, 5), None);
        // Plus grande que l'écran : depuis son bord.
        assert_eq!(dans_l_écran((1000, 1500), (2000, 600), é), (960, 1440));
    }
}
