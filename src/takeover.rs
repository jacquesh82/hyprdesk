//! Services que la configuration locale empêche hyprdesk de prendre en
//! charge : un autre programme les tient déjà (démon de notifications,
//! agent polkit, éclairage nocturne, veille, presse-papiers). Chacun vient
//! avec une demande toute prête pour LYRA, qui trouve d'où il est lancé et
//! propose de laisser la main à hyprdesk (en demandant avant d'agir).

/// Un service tenu par un autre programme.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// Fonction concernée (clé de traduction).
    pub feature: &'static str,
    /// Programme en place.
    pub holder: String,
    pub pid: u32,
}

impl Conflict {
    /// Demande à LYRA, dans la langue de l'interface.
    pub fn prompt(&self) -> String {
        ask_prompt(
            crate::i18n::tr(self.feature),
            &format!("{} (pid {})", self.holder, self.pid),
        )
    }
}

/// Demande type : laisser hyprdesk prendre en charge `feature`, tenue par `holder`.
pub fn ask_prompt(feature: &str, holder: &str) -> String {
    crate::tr!(
        "Dans ma session Hyprland, hyprdesk ne peut pas prendre en charge « {feature} » : {holder} le fait déjà. Trouve d'où il est lancé (hyprland.lua, exec-once, services systemd --user, ~/.config/autostart…), explique-moi, puis propose la modification qui laisse hyprdesk s'en charger sans rien casser. Demande-moi avant de modifier quoi que ce soit, et ne touche jamais à inputs.lua ni à monitors.lua.",
        feature = feature,
        holder = holder
    )
}

/// Agents polkit que celui de hyprdesk remplace (noms des programmes).
pub const POLKIT_AGENTS: &[&str] = &[
    "polkit-kde-authentication-agent-1",
    "polkit-gnome-authentication-agent-1",
    "hyprpolkitagent",
    "lxpolkit",
    "polkit-mate-authentication-agent-1",
];

/// Programmes qui tiennent chaque service (noms de processus).
const HOLDERS: &[(&str, &[&str])] = &[
    (
        "Notifications",
        &[
            "wayle",
            "mako",
            "dunst",
            "swaync",
            "fnott",
            "notification-daemon",
            "xfce4-notifyd",
        ],
    ),
    (
        "Authentification administrateur (agent polkit)",
        &[
            POLKIT_AGENTS[0],
            POLKIT_AGENTS[1],
            POLKIT_AGENTS[2],
            POLKIT_AGENTS[3],
            POLKIT_AGENTS[4],
            "polkit-agent-helper",
        ],
    ),
    ("Éclairage nocturne", &["wlsunset", "gammastep", "redshift"]),
];

/// Fonction que hyprdesk sert lui-même et que `program` servirait à sa
/// place : agent polkit (`hyprdesk-polkit`) ou démon de notifications.
/// Une entrée de démarrage XDG de ces programmes est sautée (MLG-422).
pub fn hyprdesk_serves(program: &str) -> Option<&'static str> {
    HOLDERS
        .iter()
        .filter(|(f, _)| *f == "Notifications" || f.starts_with("Authentification administrateur"))
        .find(|(_, names)| names.contains(&program))
        .map(|(f, _)| *f)
}

/// Agent polkit en place d'après les processus (pour « occupé par … »).
pub fn polkit_holder() -> Option<String> {
    let names = HOLDERS
        .iter()
        .find(|(f, _)| f.starts_with("Authentification administrateur"))
        .map(|(_, n)| *n)?;
    processes()
        .into_iter()
        .find(|(c, _)| {
            names
                .iter()
                .any(|n| c == n || (c.len() == 15 && n.starts_with(c.as_str())))
        })
        .map(|(c, _)| {
            // Le nom complet (le nom court de /proc est tronqué à 15).
            names
                .iter()
                .find(|n| **n == c || n.starts_with(c.as_str()))
                .map(|n| n.to_string())
                .unwrap_or(c)
        })
}

/// Processus de l'utilisateur, `name` → pid (nom court du processus) : le
/// waybar ou le mako d'un autre compte ne tiennent rien dans cette session
/// (MLG-379).
fn processes() -> Vec<(String, u32)> {
    comm_pids(&crate::procfs::mine())
}

fn comm_pids(procs: &[crate::procfs::Proc]) -> Vec<(String, u32)> {
    procs
        .iter()
        .map(|p| (p.comm(), p.pid))
        .filter(|(c, _)| !c.is_empty())
        .collect()
}

/// Conflits d'après la liste des processus. `notifications_ours` : hyprdesk
/// tient déjà le service de notifications.
pub fn detect(
    procs: &[(String, u32)],
    notifications_ours: bool,
    polkit_ours: bool,
) -> Vec<Conflict> {
    let mut out = Vec::new();
    for (feature, names) in HOLDERS {
        if (*feature == "Notifications" && notifications_ours)
            || (feature.starts_with("Authentification administrateur") && polkit_ours)
        {
            continue;
        }
        // Les noms courts de /proc sont tronqués à 15 caractères.
        if let Some((name, pid)) = procs.iter().find(|(c, _)| {
            names
                .iter()
                .any(|n| c == n || (c.len() == 15 && n.starts_with(c.as_str())))
        }) {
            out.push(Conflict {
                feature,
                holder: name.clone(),
                pid: *pid,
            });
        }
    }
    out
}

/// Relevé complet (processus, veille, presse-papiers), récent : l'écran
/// Réglages se redessine souvent.
pub fn cached(notifications_ours: bool, clipboard_on: bool) -> Vec<Conflict> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    type Cached = (Instant, bool, bool, Vec<Conflict>);
    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, n, cl, list)) = &*c
        && at.elapsed() < Duration::from_secs(3)
        && *n == notifications_ours
        && *cl == clipboard_on
    {
        return list.clone();
    }
    // L'agent de hyprdesk tient la session : un autre agent lancé ne la tient pas.
    let polkit_ours = matches!(crate::polkit::state(), crate::polkit::AgentState::Active(_));
    let mut list = detect(&processes(), notifications_ours, polkit_ours);
    if let Some(pid) = crate::idle::foreign_cached() {
        list.push(Conflict {
            feature: "Veille et verrouillage automatique",
            holder: "hypridle".into(),
            pid,
        });
    }
    if clipboard_on && let Some(pid) = crate::clipboard::foreign_watcher() {
        list.push(Conflict {
            feature: "Historique du presse-papiers",
            holder: "wl-paste --watch cliphist".into(),
            pid,
        });
    }
    *c = Some((
        Instant::now(),
        notifications_ours,
        clipboard_on,
        list.clone(),
    ));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_que_hyprdesk_sert() {
        assert_eq!(hyprdesk_serves("mako"), Some("Notifications"));
        assert!(
            hyprdesk_serves("polkit-gnome-authentication-agent-1")
                .is_some_and(|f| f.starts_with("Authentification administrateur"))
        );
        // L'éclairage nocturne n'est pas servi d'office par hyprdesk.
        assert_eq!(hyprdesk_serves("wlsunset"), None);
        assert_eq!(hyprdesk_serves("nm-applet"), None);
    }

    #[test]
    fn services_d_un_autre_compte_ignores() {
        use crate::procfs::{fake::FakeProc, of_user_in};
        let f = FakeProc::new("takeover");
        f.add(50, 1001, &["/usr/bin/waybar"])
            .add(51, 1001, &["mako"])
            .add(52, 1000, &["kitty"]);
        let a = comm_pids(&of_user_in(f.path(), 1000));
        assert_eq!(a, vec![("kitty".to_string(), 52)]);
        assert!(detect(&a, false, false).is_empty());
        let b = comm_pids(&of_user_in(f.path(), 1001));
        assert!(!detect(&b, false, false).is_empty());
    }

    #[test]
    fn services_tenus() {
        let procs = vec![
            ("wayle".to_string(), 10),
            ("polkit-kde-auth".to_string(), 11),
            ("wlsunset".to_string(), 12),
            ("kitty".to_string(), 13),
        ];
        let c = detect(&procs, false, false);
        let f: Vec<&str> = c.iter().map(|c| c.feature).collect();
        assert_eq!(
            f,
            [
                "Notifications",
                "Authentification administrateur (agent polkit)",
                "Éclairage nocturne"
            ]
        );
        assert_eq!(c[1].pid, 11);
        // Notifications tenues par hyprdesk : pas de conflit.
        assert_eq!(detect(&procs, true, false).len(), 2);
        // Agent de hyprdesk actif : l'autre agent n'est pas un conflit.
        assert_eq!(detect(&procs, true, true).len(), 1);
        assert!(c[2].prompt().contains("wlsunset (pid 12)"));
    }
}
