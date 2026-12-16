//! Focus et bords des fenêtres en plein bureau, d'après le style en vigueur
//! (`crate::window_profile`) : au clic ou en suivant la souris, ce qui passe
//! au premier plan, les bords qu'on tire et les fenêtres aimantées.
//!
//! Hyprland n'a pas de réglage « premier plan » à part : un clic fait passer
//! la fenêtre devant, le survol qui donne le focus non — hyprdesk la met
//! alors devant lui-même (`raise_active`). Le choix porte donc sur ce qui
//! donne le focus — le clic, ou le survol — et sur ce qui l'entoure
//! (le clic qui met au premier plan est-il transmis, une application
//! peut-elle se mettre devant d'elle-même, où va le focus quand une fenêtre se
//! ferme).
//!
//! Ces options de Hyprland sont globales : hyprdesk les pose tant qu'un écran
//! est en plein bureau, après en avoir relevé les valeurs en vigueur, et les
//! rend en sortant. Une relecture de la config de Hyprland les remet à
//! celles des fichiers : l'instantané est alors oublié et repris.

use std::sync::Mutex;

use crate::config::{FocusMode, FocusOnClose};
use crate::window_profile::Prefs;
use hyprpanel_core::ipc;

/// Options touchées : clé de `hyprctl getoption` et défaut de Hyprland, pour
/// une option qui ne répond pas.
const OPTIONS: &[(&str, &str)] = &[
    ("input:follow_mouse", "1"),
    ("input:float_switch_override_focus", "1"),
    ("input:follow_mouse_threshold", "0"),
    ("input:swallow_focus_click", "false"),
    ("input:focus_on_close", "0"),
    ("misc:focus_on_activate", "false"),
    ("general:resize_on_border", "false"),
    ("general:hover_icon_on_border", "true"),
    ("general:snap:enabled", "false"),
];

/// Valeurs posées ou à poser, par option ; vide : Hyprland garde les siennes.
pub type Values = Vec<(&'static str, String)>;

/// Poses et restitutions, dans l'ordre demandé.
pub static ORDER: crate::in_order::Queue = crate::in_order::Queue::new();

/// Valeurs relevées avant la première pose, rendues en sortant.
static SAVED: Mutex<Option<Values>> = Mutex::new(None);

/// Valeurs à poser pour `p`. Le focus reste celui de Hyprland en mode
/// `hyprland`, et les bords ceux de sa config quand le style n'y touche pas.
pub fn values(p: &Prefs) -> Values {
    let f = &p.focus;
    let mut v: Values = Vec::new();
    let pointer = match f.mode {
        FocusMode::Hyprland => None,
        // Le survol désigne la fenêtre pour le pointeur (défilement), le clic
        // lui donne le clavier et la met au premier plan.
        FocusMode::Click => Some((2, 0)),
        // La fenêtre survolée prend le clavier, et passe donc devant ; aussi
        // d'une fenêtre flottante à l'autre (le plein bureau les fait flotter).
        FocusMode::Mouse => Some((1, 2)),
    };
    if let Some((follow, switch)) = pointer {
        let on_close = match f.on_close {
            FocusOnClose::Next => 0,
            FocusOnClose::Cursor => 1,
            FocusOnClose::Recent => 2,
        };
        v.extend([
            ("input:follow_mouse", follow.to_string()),
            ("input:float_switch_override_focus", switch.to_string()),
            ("input:follow_mouse_threshold", f.threshold.to_string()),
            ("input:swallow_focus_click", f.swallow_click.to_string()),
            ("input:focus_on_close", on_close.to_string()),
            ("misc:focus_on_activate", f.on_activate.to_string()),
        ]);
    }
    if p.edges {
        v.extend([
            ("general:resize_on_border", "true".to_string()),
            ("general:hover_icon_on_border", "true".to_string()),
            ("general:snap:enabled", "true".to_string()),
        ]);
    }
    v
}

/// `hl.config` qui pose `values`, une table par option.
fn lua(values: &Values) -> String {
    values
        .iter()
        .map(|(key, v)| {
            let path: Vec<&str> = key.split(':').collect();
            let open: String = path.iter().map(|k| format!("{{ {k} = ")).collect();
            format!("pcall(hl.config, {open}{v}{})", " }".repeat(path.len()))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Valeurs en vigueur des options touchées ; une option qui ne répond pas
/// garde le défaut de Hyprland.
fn snapshot() -> Values {
    OPTIONS
        .iter()
        .map(|(key, default)| {
            let v = crate::inputs::option(key)
                .and_then(|v| match v {
                    serde_json::Value::Bool(b) => Some(b.to_string()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| default.to_string());
            (*key, v)
        })
        .collect()
}

/// `saved`, où les valeurs de `values` prennent la place de celles relevées :
/// d'un style à l'autre, ce que le nouveau ne pose pas est rendu.
fn over(saved: &Values, values: &Values) -> Values {
    saved
        .iter()
        .map(|(k, v)| {
            let v = values.iter().find(|(x, _)| x == k).map_or(v, |(_, n)| n);
            (*k, v.clone())
        })
        .collect()
}

/// Pose `values` ; la première fois, relève d'abord ce qu'elles remplacent.
pub fn apply(values: &Values) -> Result<(), String> {
    let all = {
        let mut saved = SAVED.lock().map_err(|e| e.to_string())?;
        over(saved.get_or_insert_with(snapshot), values)
    };
    ipc::eval(&lua(&all)).map(|_| ()).map_err(|e| e.to_string())
}

/// Rend les valeurs relevées avant la première pose.
pub fn restore() -> Result<(), String> {
    let saved = SAVED.lock().map_err(|e| e.to_string())?.take();
    match saved {
        Some(v) => ipc::eval(&lua(&v)).map(|_| ()).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// Valeur d'une option avant la pose du style : celle de la config de
/// l'utilisateur. `None` : rien n'est posé, celle en vigueur est la sienne.
pub fn replaced(key: &str) -> Option<String> {
    of(SAVED.lock().ok()?.as_ref()?, key)
}

fn of(values: &Values, key: &str) -> Option<String> {
    values
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.clone())
}

/// Met la fenêtre active au premier plan. Le focus qui suit la souris ne le
/// fait pas dans Hyprland : seul un clic fait passer une fenêtre devant.
pub fn raise_active() {
    if let Err(e) = ipc::dispatch("hl.dsp.window.bring_to_top()") {
        tracing::warn!("{}", crate::tr!("focus du bureau : {e}", e = e));
    }
}

/// Après une relecture de Hyprland : les options sont celles des fichiers,
/// l'instantané ne vaut plus.
pub fn forget() {
    if let Ok(mut saved) = SAVED.lock() {
        *saved = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_profile::Style;

    fn get<'a>(v: &'a Values, key: &str) -> Option<&'a str> {
        v.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str())
    }

    #[test]
    fn au_clic_ou_en_suivant_la_souris() {
        let mut p = Style::Custom.preset();
        assert!(values(&p).is_empty(), "Hyprland : rien n'est touché");
        p.focus.mode = FocusMode::Click;
        p.focus.swallow_click = true;
        p.focus.on_close = FocusOnClose::Recent;
        let v = values(&p);
        assert_eq!(get(&v, "input:follow_mouse"), Some("2"));
        assert_eq!(get(&v, "input:float_switch_override_focus"), Some("0"));
        assert_eq!(get(&v, "input:swallow_focus_click"), Some("true"));
        assert_eq!(get(&v, "input:focus_on_close"), Some("2"));
        assert_eq!(get(&v, "general:resize_on_border"), None);
        p.focus.mode = FocusMode::Mouse;
        p.focus.threshold = 12;
        p.focus.on_activate = true;
        let v = values(&p);
        assert_eq!(get(&v, "input:follow_mouse"), Some("1"));
        assert_eq!(get(&v, "input:float_switch_override_focus"), Some("2"));
        assert_eq!(get(&v, "input:follow_mouse_threshold"), Some("12"));
        assert_eq!(get(&v, "misc:focus_on_activate"), Some("true"));
    }

    #[test]
    fn bords_du_style() {
        for s in [Style::Windows, Style::Macos] {
            let v = values(&s.preset());
            assert_eq!(v.len(), OPTIONS.len(), "toutes les options sont tenues");
            assert!(v.iter().all(|(k, _)| OPTIONS.iter().any(|(o, _)| o == k)));
            assert_eq!(get(&v, "general:snap:enabled"), Some("true"));
        }
        assert_eq!(
            lua(&vec![
                ("general:snap:enabled", "true".into()),
                ("misc:focus_on_activate", "false".into()),
            ]),
            "pcall(hl.config, { general = { snap = { enabled = true } } }); \
             pcall(hl.config, { misc = { focus_on_activate = false } })"
        );
    }

    /// Passer à un style qui ne touche pas aux bords rend ceux d'avant.
    #[test]
    fn d_un_style_a_l_autre() {
        let saved: Values = OPTIONS.iter().map(|(k, d)| (*k, d.to_string())).collect();
        // Le menu global de la barre suit la config, pas le style.
        assert_eq!(of(&saved, "input:follow_mouse").as_deref(), Some("1"));
        assert_eq!(of(&saved, "input:autre"), None);
        let mut p = Style::Windows.preset();
        assert_eq!(
            get(&over(&saved, &values(&p)), "general:resize_on_border"),
            Some("true")
        );
        p.edges = false;
        let v = over(&saved, &values(&p));
        assert_eq!(get(&v, "general:resize_on_border"), Some("false"));
        assert_eq!(get(&v, "input:follow_mouse"), Some("2"));
    }
}
