//! Les services de la machine vus de hyprdesk (MLG-628) : les questions et les
//! gestes de [`hyprdesk_hote`], exécutés.

use hyprdesk_hote::{Service, hote};

/// Le service tourne-t-il ? `None` : le système ne permet pas de le savoir.
pub fn actif(s: Service) -> Option<bool> {
    Some(hote().services()?.actif(s).réussit())
}

/// Part-il au démarrage de la machine ?
pub fn au_démarrage(s: Service) -> bool {
    hote()
        .services()
        .is_some_and(|h| h.au_demarrage(s).réussit())
}

/// Est-il installé ?
pub fn installé(s: Service) -> bool {
    hote().services().is_some_and(|h| h.installe(s).réussit())
}

/// Allume le service par pkexec, sans le helper (ancien chemin).
pub fn activer_par_pkexec(s: Service) -> Result<(), String> {
    let h = hote().services().ok_or_else(|| {
        crate::i18n::tr("ce système ne laisse pas hyprdesk piloter ses services").to_string()
    })?;
    for c in h.activer(s) {
        let a: Vec<&str> = c.arguments.iter().map(String::as_str).collect();
        crate::users::pkexec(c.programme, &a)?;
    }
    Ok(())
}

/// Ce que le système hôte offre à hyprdesk.
#[derive(Debug, Clone, Copy)]
pub struct Constat {
    /// `systemd`, `openrc`, `aucun`.
    pub hôte: &'static str,
    /// `org.freedesktop.login1` répond : logind ou elogind.
    pub logind: bool,
    /// Le bus de session répond.
    pub bus: bool,
    /// Chaque application a son cgroup (HyprPerf).
    pub groupes: bool,
}

/// Relève l'état (bloquant, court).
pub fn constat() -> Constat {
    Constat {
        hôte: hote().id(),
        logind: crate::logind::réglage("HandleLidSwitch").is_some(),
        bus: crate::bus::a_un_propriétaire("org.freedesktop.DBus"),
        groupes: hyprdesk_perfmon::cgroup::groupes_disponibles(),
    }
}

/// Section « Système hôte » de `hyprdesk doctor`.
pub fn rapport(c: &Constat) -> String {
    use crate::i18n::tr;
    let services = match c.hôte {
        "systemd" => ('✓', tr("services de la machine : systemd")),
        "openrc" => ('✓', tr("services de la machine : OpenRC")),
        _ => (
            '·',
            tr("services de la machine : système inconnu, hyprdesk ne les pilote pas"),
        ),
    };
    let logind = if c.logind {
        ('✓', tr("logind répond : veille, extinction et inhibiteurs"))
    } else {
        (
            '✗',
            tr(
                "logind ne répond pas : ni veille ni extinction depuis hyprdesk (sans systemd, installer et démarrer elogind)",
            ),
        )
    };
    let bus = if c.bus {
        ('✓', tr("bus de session présent"))
    } else {
        (
            '✗',
            if crate::compositeur::kinesis() {
                tr(
                    "pas de bus de session : ni portails ni notifications ; lancer Kinesis par « dbus-run-session »",
                )
            } else {
                tr(
                    "pas de bus de session : ni portails ni notifications ; lancer Hyprland par « dbus-run-session start-hyprland »",
                )
            },
        )
    };
    let groupes = if c.groupes {
        ('✓', tr("groupes de HyprPerf : plafonds, gel et règles"))
    } else {
        (
            '·',
            tr("groupes de HyprPerf inactifs : HyprPerf, onglet Groupes, dit pourquoi"),
        )
    };
    let mut s = tr("Système hôte :").to_string();
    for (marque, ligne) in [services, logind, bus, groupes] {
        s += &format!("\n  {marque} {ligne}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constats() {
        let bon = Constat {
            hôte: "systemd",
            logind: true,
            bus: true,
            groupes: true,
        };
        assert_eq!(rapport(&bon).matches('✓').count(), 4);
        // Les groupes inactifs ne sont pas un défaut de la machine.
        let openrc = Constat {
            hôte: "openrc",
            groupes: false,
            ..bon
        };
        assert!(!rapport(&openrc).contains('✗'));
        let nu = Constat {
            hôte: "aucun",
            logind: false,
            bus: false,
            groupes: false,
        };
        assert!(rapport(&nu).contains("dbus-run-session start-hyprland"));
    }
}
