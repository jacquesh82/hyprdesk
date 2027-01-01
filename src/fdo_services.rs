//! Services freedesktop (MLG-419) : pour chaque interface que hyprdesk sert,
//! ou qu'il côtoie, qui la tient dans la session. Section « Services
//! freedesktop » de `hyprdesk doctor`.
//!
//! Règle de Jacques (2026-11-28) : là où hyprdesk sert une interface
//! freedesktop, il en est le choix par défaut. Un service tenu par un autre
//! programme se reprend par `takeover.rs` (bouton LYRA de Réglages) ; un
//! choix explicite n'est jamais touché. Le relevé du poste et les écarts
//! sont dans le plan du ticket.

use crate::filedialog::{self, FILECHOOSER, Roots};
use crate::portal_socle::{INHIBIT, WALLPAPER};

/// Qui tient un service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    /// hyprdesk (le démon, ou un de ses programmes : `hyprdesk-polkit`,
    /// `hyprdesk-portal`…), avec ce qui le sert.
    Hyprdesk(String),
    /// Un autre programme.
    Other(String),
    /// Personne.
    Free,
}

/// Propriétaire d'un nom du bus d'après son processus (`/proc/<pid>/comm`).
pub fn holder_from(pid: Option<u32>, comm: Option<String>) -> Holder {
    match (pid, comm) {
        (None, _) => Holder::Free,
        (Some(_), Some(c)) if hyprdesk_compositeur::bureau::est_du_bureau(&c) => {
            Holder::Hyprdesk(c)
        }
        (Some(p), c) => Holder::Other(c.unwrap_or_else(|| format!("pid {p}"))),
    }
}

/// Une ligne du relevé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// Nom du service (clé de traduction).
    pub label: &'static str,
    /// L'interface, le nom du bus ou le fichier.
    pub what: String,
    /// hyprdesk sait le servir.
    pub ours: bool,
    /// Personne ne le tient, et c'est voulu (réglage coupé, automatique
    /// inactif) : ce n'est pas un défaut.
    pub off: bool,
    pub holder: Holder,
    /// Précision ajoutée à la ligne (fichier lu, réglage…).
    pub note: Option<String>,
}

/// Verdict d'une ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// hyprdesk le tient.
    Ours,
    /// hyprdesk le sert, un autre programme le tient.
    Foreign,
    /// hyprdesk le sert, personne ne le tient.
    Free,
    /// Coupé ou inactif par choix.
    Off,
    /// Hors de hyprdesk : un autre programme le sert, comme prévu.
    Outside,
}

pub fn verdict(s: &Service) -> Verdict {
    match (&s.holder, s.ours) {
        (Holder::Hyprdesk(_), _) => Verdict::Ours,
        (_, false) => Verdict::Outside,
        (Holder::Free, true) if s.off => Verdict::Off,
        (Holder::Free, true) => Verdict::Free,
        (Holder::Other(_), true) => Verdict::Foreign,
    }
}

/// La précision de la ligne « Impression » : les préférences lues, puis
/// l'état de CUPS.
pub fn print_note(préférences: Option<&str>, cups: &str) -> String {
    match préférences {
        Some(p) => format!("{p}{}{cups}", crate::i18n::tr(" ; ")),
        None => cups.to_string(),
    }
}

/// Texte de la section pour un relevé.
pub fn render(list: &[Service]) -> String {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    let mut out = vec![tr(
        "Services freedesktop (hyprdesk par défaut là où il les sert) :",
    )];
    for s in list {
        let v = verdict(s);
        let mark = match v {
            Verdict::Ours => "✓",
            Verdict::Foreign | Verdict::Free => "✗",
            Verdict::Off | Verdict::Outside => "·",
        };
        let state = match (&s.holder, v) {
            (Holder::Hyprdesk(by), _) if hyprdesk_compositeur::bureau::est_le_bureau(by) => {
                "hyprdesk".to_string()
            }
            (Holder::Hyprdesk(by), _) => crate::tr!("hyprdesk ({by})", by = by.clone()).to_string(),
            // L'agent polkit : une commande le rend, sans LYRA (MLG-703).
            (Holder::Other(by), Verdict::Foreign)
                if s.note.is_none() && s.label.starts_with("Authentification administrateur") =>
            {
                crate::tr!(
                    "tenu par {by} : hyprdesk polkit-take le rend à hyprdesk",
                    by = by.clone()
                )
                .to_string()
            }
            (Holder::Other(by), Verdict::Foreign) if s.note.is_none() => crate::tr!(
                "tenu par {by} : Réglages propose de le rendre à hyprdesk (LYRA)",
                by = by.clone()
            )
            .to_string(),
            (Holder::Other(by), _) => crate::tr!("tenu par {by}", by = by.clone()).to_string(),
            (Holder::Free, Verdict::Off) => tr("inactif"),
            (Holder::Free, Verdict::Outside) => tr("personne"),
            (Holder::Free, _) => tr("libre : le démon hyprdesk ne le tient pas (arrêté ?)"),
        };
        let mut line = format!(
            "  {mark} {}",
            crate::tr!(
                "{label} ({what}) : {state}",
                label = crate::i18n::tr(s.label),
                what = s.what.clone(),
                state = state
            )
        );
        if let Some(n) = &s.note {
            line += &format!(" — {n}");
        }
        out.push(line);
    }
    out.join("\n")
}

/// Nom du programme `pid` : celui de sa commande (`comm` est tronqué à 15
/// caractères : « at-spi-bus-laun »), sinon `comm`.
fn process_name(pid: u32) -> Option<String> {
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok();
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok();
    program_name(cmd.as_deref(), comm.as_deref())
}

/// [`process_name`] d'après la ligne de commande (`cmdline`) et `comm`.
pub fn program_name(cmdline: Option<&[u8]>, comm: Option<&str>) -> Option<String> {
    cmdline
        .and_then(|c| c.split(|b| *b == 0).next())
        .map(|a| String::from_utf8_lossy(a).to_string())
        .and_then(|a| a.rsplit('/').next().map(str::to_string))
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .or_else(|| comm.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()))
}

/// Qui tient le nom `name` sur le bus `conn`.
pub async fn bus_holder(dbus: Option<&zbus::fdo::DBusProxy<'_>>, name: &str) -> Holder {
    let Some(dbus) = dbus else {
        return Holder::Free;
    };
    let Ok(n) = zbus::names::BusName::try_from(name) else {
        return Holder::Free;
    };
    let pid = dbus.get_connection_unix_process_id(n).await.ok();
    holder_from(pid, pid.and_then(process_name))
}

/// Ce que le relevé ne lit pas lui-même : les réglages.
#[derive(Debug, Clone, Copy, Default)]
pub struct Settings {
    /// Démarrage automatique XDG (`autostart`).
    pub autostart: bool,
    /// Le menu global est actif (réglage et suivi du focus, MLG-418).
    pub global_menu: bool,
    /// `env.lua` porte la ligne XDG_CURRENT_DESKTOP de hyprdesk (MLG-421).
    pub env_lua: bool,
}

/// Qui répond pour chaque interface du portail donnée : le nom de
/// l'implémentation que le portail choisira (`hyprdesk`, `gtk`…), d'après les
/// préférences qu'il lit pour ses bureaux ; `None` : personne. Pour
/// Réglages → Applications (MLG-388). Lit des fichiers : hors du fil de
/// l'interface.
pub fn qui_répond(ifaces: &[&str]) -> Vec<Option<String>> {
    let roots = Roots::from_env();
    let (proots, desktops, _) = filedialog::contexte_du_portail(&roots);
    let lu = filedialog::conf_lu(&proots, &desktops);
    let texte = lu.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let portails = filedialog::portails(&proots);
    ifaces
        .iter()
        .map(|iface| {
            filedialog::implementation_du_portail(texte.as_deref(), &portails, &desktops, iface)
                .map(|p| p.nom.clone())
        })
        .collect()
}

/// Relevé de la session.
pub async fn collect(settings: Settings) -> Vec<Service> {
    let conn = zbus::Connection::session().await.ok();
    let dbus = match &conn {
        Some(c) => zbus::fdo::DBusProxy::new(c).await.ok(),
        None => None,
    };
    let dbus = dbus.as_ref();
    let mut out = Vec::new();
    let named = |label, name: &str, ours, holder| Service {
        label,
        what: name.to_string(),
        ours,
        off: false,
        holder,
        note: None,
    };
    out.push(named(
        "Notifications",
        crate::notifications::NAME,
        true,
        bus_holder(dbus, crate::notifications::NAME).await,
    ));
    out.push(named(
        "Zone de notification",
        "org.kde.StatusNotifierWatcher",
        true,
        bus_holder(dbus, "org.kde.StatusNotifierWatcher").await,
    ));
    // L'agent polkit s'inscrit auprès de polkitd : pas de nom sur le bus.
    let polkit = match crate::polkit::state() {
        crate::polkit::AgentState::Active(_) => Holder::Hyprdesk("hyprdesk-polkit".into()),
        _ => crate::takeover::polkit_holder()
            .map(Holder::Other)
            .unwrap_or(Holder::Free),
    };
    out.push(Service {
        label: "Authentification administrateur (agent polkit)",
        what: "org.freedesktop.PolicyKit1.AuthenticationAgent".into(),
        ours: true,
        off: false,
        holder: polkit,
        note: None,
    });
    out.push(named(
        "Secret Service",
        "org.freedesktop.secrets",
        false,
        bus_holder(dbus, "org.freedesktop.secrets").await,
    ));
    // Le portail : l'implémentation qu'il choisira, d'après le fichier de
    // préférences qu'il lit pour ses propres bureaux.
    let roots = Roots::from_env();
    let (proots, desktops, _) = filedialog::contexte_du_portail(&roots);
    let lu = filedialog::conf_lu(&proots, &desktops);
    let texte = lu.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let portails = filedialog::portails(&proots);
    let note = Some(match &lu {
        Some(f) => crate::tr!("préférences lues : {f}", f = f.display()).to_string(),
        None => crate::i18n::tr("aucun fichier de préférences").to_string(),
    });
    for (label, iface) in [
        ("Dialogue de fichiers", FILECHOOSER),
        ("Fond d'écran", WALLPAPER),
        ("Inhibition de veille", INHIBIT),
        (
            "Permissions (caméra, position…)",
            crate::portal_access::ACCESS,
        ),
        (
            "Ouvrir avec (choix d'application)",
            crate::portal_appchooser::APP_CHOOSER,
        ),
        (
            "Capture d'écran et pipette",
            crate::portal_screenshot::SCREENSHOT,
        ),
        (
            "Raccourcis globaux des applications",
            crate::portal_raccourcis::GLOBAL_SHORTCUTS,
        ),
        (
            "Impression des applications",
            crate::portal_impression::PRINT,
        ),
        (
            "Ajout de lanceurs d'applications",
            crate::portal_lanceur::DYNAMIC_LAUNCHER,
        ),
        (
            "Nom et avatar donnés aux applications",
            crate::portal_compte::ACCOUNT,
        ),
        (
            "Accès des applications aux périphériques USB",
            crate::portal_usb::USB,
        ),
        (
            "Contrôle à distance (clavier et pointeur)",
            crate::portal_bureau_distant::REMOTE_DESKTOP,
        ),
    ] {
        let holder = match filedialog::implementation_du_portail(
            texte.as_deref(),
            &portails,
            &desktops,
            iface,
        ) {
            Some(p) if p.nom == crate::filechooser::portal_name() => {
                Holder::Hyprdesk("hyprdesk-portal".into())
            }
            Some(p) => Holder::Other(p.nom.clone()),
            None => Holder::Free,
        };
        // L'impression (MLG-425) : l'état de CUPS, que la boîte dit aussi.
        let note = if iface == crate::portal_impression::PRINT {
            let (é, files) = crate::cups::lire_état();
            Some(print_note(
                note.as_deref(),
                &crate::cups::résumé(&é, &files),
            ))
        } else if iface == crate::portal_bureau_distant::REMOTE_DESKTOP {
            Some(print_note(
                note.as_deref(),
                &remote_note(
                    crate::portal_eis::disponible(),
                    &[
                        crate::wayvnc::résumé(&crate::wayvnc::lire()),
                        crate::rustdesk::résumé(&crate::rustdesk::lire()),
                    ],
                ),
            ))
        } else {
            note.clone()
        };
        out.push(Service {
            label,
            what: iface.into(),
            // Kinesis confie la capture au portail wlr, avec le partage.
            ours: !(!crate::compositeur::actuel().partage_par_xdph()
                && iface == crate::portal_screenshot::SCREENSHOT
                && matches!(&holder, Holder::Other(qui) if qui == "wlr")),
            off: false,
            holder,
            note,
        });
    }
    // Le partage d'écran : relayé par le socle quand ScreenCast lui revient
    // (MLG-429).
    let relayé = filedialog::implementation_du_portail(
        texte.as_deref(),
        &portails,
        &desktops,
        crate::portal_screencast::SCREENCAST,
    )
    .is_some_and(|p| p.nom == crate::filechooser::portal_name());
    out.push(if crate::compositeur::actuel().partage_par_xdph() {
        avec_relais(
            screencast_service(&crate::portal_relance::état_du_partage()),
            relayé,
        )
    } else {
        partage_kinesis(portails.iter().any(|p| p.nom == "wlr"), relayé)
    });
    out.push(Service {
        off: !settings.global_menu,
        ..named(
            "Menu global",
            crate::globalmenu::NAME,
            true,
            bus_holder(dbus, crate::globalmenu::NAME).await,
        )
    });
    out.push(named(
        "Accessibilité (AT-SPI)",
        "org.a11y.Bus",
        false,
        bus_holder(dbus, "org.a11y.Bus").await,
    ));
    // Bureau XDG (MLG-421) : la valeur que reçoivent les services et les
    // applications activés, d'où elle vient, si le démon l'a
    // réparée. Les applications par défaut se jugent sur la même.
    let transmise = crate::xdg_desktop::systemd_value()
        .or_else(|| std::env::var(crate::xdg_desktop::VAR).ok())
        .filter(|v| !v.is_empty());
    out.push(crate::xdg_desktop::service(
        crate::xdg_desktop::read_record().as_ref(),
        transmise.as_deref(),
        settings.env_lua,
        std::env::var("XDG_SESSION_DESKTOP").ok().as_deref(),
    ));
    let desktops = match &transmise {
        Some(v) => v
            .split(':')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        None => crate::autostart::current_desktops(),
    };
    out.push(mime_service(&desktops));
    out.push(autostart_service(settings.autostart));
    out
}

/// Applications par défaut : `hyprdesk-mimeapps.list` n'est lu que des
/// sessions dont XDG_CURRENT_DESKTOP nomme « hyprdesk ».
pub fn mime_service(desktops: &[String]) -> Service {
    let read = desktops.iter().any(|d| d.eq_ignore_ascii_case("hyprdesk"));
    Service {
        label: "Applications par défaut",
        what: "hyprdesk-mimeapps.list".into(),
        ours: true,
        off: false,
        holder: if read {
            Holder::Hyprdesk(crate::i18n::tr("Réglages → Applications").to_string())
        } else {
            Holder::Other("mimeapps.list".into())
        },
        note: (!read).then(|| {
            crate::tr!(
                "XDG_CURRENT_DESKTOP={d} : les applications ne lisent pas hyprdesk-mimeapps.list (voir « Bureau XDG »)",
                d = desktops.join(":")
            )
            .to_string()
        }),
    }
}

/// Partage d'écran sur Kinesis : le portail wlr, sans passer par hyprdesk, qui
/// ne sait que relayer vers le portail d'Hyprland.
fn partage_kinesis(wlr: bool, relayé: bool) -> Service {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    let (holder, note) = match (wlr, relayé) {
        (false, _) => (
            Holder::Free,
            Some(tr(
                "xdg-desktop-portal-wlr absent : aucune application ne peut partager l'écran",
            )),
        ),
        (true, true) => (
            Holder::Other("hyprdesk".into()),
            Some(tr(
                "kinesis-portals.conf n'est pas lu : le partage part vers le portail d'Hyprland",
            )),
        ),
        (true, false) => (Holder::Other("xdg-desktop-portal-wlr".into()), None),
    };
    Service {
        label: "Partage d'écran (choix de l'écran ou de la fenêtre)",
        what: crate::portal_screencast::SCREENCAST.into(),
        ours: false,
        off: false,
        holder,
        note,
    }
}

/// Partage d'écran (MLG-428) : xdg-desktop-portal-hyprland sert ScreenCast
/// et produit le flux ; hyprdesk en sert le dialogue, par le sélecteur que
/// `xdph.conf` nomme. La ligne dit qui choisit l'écran ou la fenêtre, la
/// version de xdph et les outils des vignettes et de la zone.
pub fn screencast_service(e: &crate::portal_screencast::État) -> Service {
    use crate::portal_screencast::{LANCEUR, POSÉ_AU_DÉMARRAGE, Sélecteur};
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    let qt = || Holder::Other("hyprland-share-picker".into());
    let mut notes = Vec::new();
    let (ours, holder) = match (&e.xdph, &e.sélecteur) {
        (None, _) => {
            notes.push(tr(
                "xdg-desktop-portal-hyprland absent : aucune application ne peut partager l'écran",
            ));
            (false, Holder::Free)
        }
        (Some(_), Sélecteur::Autre(v)) => {
            notes.push(tr("choisi dans xdph.conf : gardé tel quel"));
            (false, Holder::Other(v.clone()))
        }
        (Some(_), Sélecteur::Xdph) => {
            notes.push(if POSÉ_AU_DÉMARRAGE {
                tr("le sélecteur de hyprdesk est posé dans xdph.conf au démarrage du démon")
            } else {
                tr("le sélecteur de hyprdesk n'est pas encore posé dans xdph.conf")
            });
            (true, qt())
        }
        (Some(_), Sélecteur::Hyprdesk(l)) if !e.lanceur => {
            notes.push(
                crate::tr!(
                    "lanceur absent : {l} (le démon le repose à son démarrage)",
                    l = l.clone()
                )
                .to_string(),
            );
            (true, Holder::Free)
        }
        (Some(_), Sélecteur::Hyprdesk(_)) if e.à_relire => {
            notes.push(tr(
                "posé dans xdph.conf, lu au prochain démarrage de xdph (relancé seulement sans partage en cours)",
            ));
            (true, qt())
        }
        (Some(_), Sélecteur::Hyprdesk(_)) => (true, Holder::Hyprdesk(LANCEUR.into())),
    };
    if let Some(v) = &e.xdph {
        notes.push(crate::tr!("flux : xdg-desktop-portal-hyprland {v}", v = v.clone()).to_string());
    }
    if !e.grim {
        notes.push(tr("grim absent : fenêtres et écrans sans vignette"));
    }
    if !e.slurp {
        notes.push(tr("slurp absent : pas de zone à partager"));
    }
    Service {
        label: "Partage d'écran (choix de l'écran ou de la fenêtre)",
        what: crate::portal_screencast::SCREENCAST.into(),
        ours,
        off: false,
        holder,
        note: Some(notes.join(crate::i18n::tr(" ; "))),
    }
}

/// Contrôle à distance (MLG-429) : comment les gestes arrivent, EIS, le
/// tactile ; puis l'état des serveurs de prise en main (MLG-607 : wayvnc,
/// RustDesk).
pub fn remote_note(eis: bool, serveurs: &[String]) -> String {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    let mut v = vec![
        if crate::compositeur::kinesis() {
            tr("injection : clavier et pointeur virtuels de Kinesis")
        } else {
            tr("injection : clavier et pointeur virtuels de Hyprland")
        },
        if eis {
            tr("EIS servi (libeis)")
        } else {
            tr("libeis absente : pas d'EIS pour les applications qui passent par libei")
        },
        if crate::compositeur::kinesis() {
            tr("écran tactile non proposé (Kinesis n'en a pas de virtuel)")
        } else {
            tr("écran tactile non proposé (Hyprland n'en a pas de virtuel)")
        },
    ];
    v.extend(serveurs.iter().cloned());
    v.join(crate::i18n::tr(" ; "))
}

/// La ligne du partage d'écran, avec le relais du socle (MLG-429) quand
/// ScreenCast revient à hyprdesk.
pub fn avec_relais(mut s: Service, relayé: bool) -> Service {
    let relais = crate::i18n::tr(if relayé {
        "relayé par hyprdesk-portal vers xdph (écran du contrôle à distance)"
    } else {
        "xdph en direct : le contrôle à distance n'a pas d'écran"
    })
    .to_string();
    s.note = Some(match s.note.take() {
        Some(n) if !n.is_empty() => format!("{relais}{}{n}", crate::i18n::tr(" ; ")),
        _ => relais,
    });
    s
}

/// Démarrage XDG : servi par hyprdesk quand le réglage `autostart` est actif.
pub fn autostart_service(on: bool) -> Service {
    Service {
        label: "Démarrage automatique XDG",
        what: "~/.config/autostart".into(),
        ours: true,
        off: !on,
        holder: if on {
            Holder::Hyprdesk("autostart".into())
        } else {
            Holder::Free
        },
        note: (!on)
            .then(|| crate::i18n::tr("coupé : hyprdesk config set autostart on").to_string()),
    }
}

/// Section « Services freedesktop » de `hyprdesk doctor`.
pub async fn rapport(settings: Settings) -> String {
    render(&collect(settings).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proprietaire_d_un_nom() {
        assert_eq!(holder_from(None, None), Holder::Free);
        assert_eq!(
            holder_from(Some(3), Some("hyprdesk".into())),
            Holder::Hyprdesk("hyprdesk".into())
        );
        assert_eq!(
            holder_from(Some(3), Some("hyprdesk-portal".into())),
            Holder::Hyprdesk("hyprdesk-portal".into())
        );
        assert_eq!(
            holder_from(Some(4), Some("mako".into())),
            Holder::Other("mako".into())
        );
        // Processus disparu entre deux lectures : son pid.
        assert_eq!(holder_from(Some(5), None), Holder::Other("pid 5".into()));
        // Le nom de la commande plutôt que `comm`, tronqué.
        assert_eq!(
            program_name(
                Some(b"/usr/lib/at-spi-bus-launcher\0--launch-immediately\0"),
                Some("at-spi-bus-laun\n")
            )
            .as_deref(),
            Some("at-spi-bus-launcher")
        );
        assert_eq!(
            program_name(Some(b""), Some("mymfa\n")).as_deref(),
            Some("mymfa")
        );
        assert_eq!(program_name(None, None), None);
    }

    fn service(ours: bool, off: bool, holder: Holder) -> Service {
        Service {
            label: "Notifications",
            what: "org.freedesktop.Notifications".into(),
            ours,
            off,
            holder,
            note: None,
        }
    }

    #[test]
    fn verdicts() {
        let h = Holder::Hyprdesk("hyprdesk".into());
        let o = Holder::Other("mako".into());
        assert_eq!(verdict(&service(true, false, h.clone())), Verdict::Ours);
        assert_eq!(verdict(&service(true, false, o.clone())), Verdict::Foreign);
        assert_eq!(verdict(&service(true, false, Holder::Free)), Verdict::Free);
        assert_eq!(verdict(&service(true, true, Holder::Free)), Verdict::Off);
        // Coupé mais tenu par un autre : c'est lui qui sert.
        assert_eq!(verdict(&service(true, true, o.clone())), Verdict::Foreign);
        assert_eq!(verdict(&service(false, false, o)), Verdict::Outside);
        assert_eq!(
            verdict(&service(false, false, Holder::Free)),
            Verdict::Outside
        );
    }

    #[test]
    fn précision_de_l_impression() {
        assert_eq!(
            print_note(
                Some("préférences lues : x"),
                "CUPS prêt : 1 imprimante(s) (A)"
            ),
            format!(
                "préférences lues : x{}CUPS prêt : 1 imprimante(s) (A)",
                crate::i18n::tr(" ; ")
            )
        );
        assert_eq!(print_note(None, "arrêté"), "arrêté");
    }

    #[test]
    fn section_du_doctor() {
        let list = [
            service(true, false, Holder::Hyprdesk("hyprdesk".into())),
            service(true, false, Holder::Other("mako".into())),
            service(true, false, Holder::Free),
            autostart_service(false),
            Service {
                note: Some("préférences lues : x".into()),
                ..service(false, false, Holder::Other("mymfa".into()))
            },
        ];
        let r = render(&list);
        let l: Vec<&str> = r.lines().collect();
        assert_eq!(l.len(), 6, "{r}");
        assert!(
            l[1].starts_with("  ✓ ") && l[1].ends_with(" : hyprdesk"),
            "{r}"
        );
        assert!(
            l[2].starts_with("  ✗ ") && l[2].contains("mako") && l[2].contains("LYRA"),
            "{r}"
        );
        assert!(l[3].starts_with("  ✗ ") && l[3].contains("libre"), "{r}");
        assert!(
            l[4].starts_with("  · ") && l[4].contains("autostart on"),
            "{r}"
        );
        assert!(
            l[5].starts_with("  · ") && l[5].ends_with("tenu par mymfa — préférences lues : x"),
            "{r}"
        );
    }

    #[test]
    fn applications_par_defaut_et_demarrage() {
        let d = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            verdict(&mime_service(&d(&["hyprdesk", "Hyprland"]))),
            Verdict::Ours
        );
        let hors = mime_service(&d(&["Hyprland"]));
        assert_eq!(verdict(&hors), Verdict::Foreign);
        assert!(hors.note.unwrap().contains("XDG_CURRENT_DESKTOP=Hyprland"));
        assert_eq!(verdict(&autostart_service(true)), Verdict::Ours);
        assert_eq!(verdict(&autostart_service(false)), Verdict::Off);
    }

    #[test]
    fn contrôle_à_distance_et_relais() {
        let n = remote_note(true, &["prise en main par VNC : coupée (wayvnc)".into()]);
        assert!(n.contains("clavier et pointeur virtuels"), "{n}");
        assert!(n.ends_with("coupée (wayvnc)"), "{n}");
        assert!(n.contains("EIS servi"), "{n}");
        assert!(n.contains("tactile non proposé"), "{n}");
        assert!(remote_note(false, &[]).contains("libeis absente"));
        let s = |note: Option<&str>| Service {
            note: note.map(String::from),
            ..service(true, false, Holder::Hyprdesk("x".into()))
        };
        let r = avec_relais(s(Some("flux : xdph 1.5.0")), true);
        let note = r.note.unwrap();
        assert!(note.starts_with("relayé par hyprdesk-portal"), "{note}");
        assert!(note.ends_with("flux : xdph 1.5.0"), "{note}");
        let d = avec_relais(s(None), false).note.unwrap();
        assert!(d.contains("xdph en direct"), "{d}");
    }

    #[test]
    fn partage_d_écran() {
        use crate::portal_screencast::{Sélecteur, État};
        let e = |sélecteur, lanceur, à_relire| État {
            xdph: Some("1.5.0".into()),
            sélecteur,
            lanceur,
            à_relire,
            grim: true,
            slurp: true,
        };
        let l = || Sélecteur::Hyprdesk("/d/hyprdesk-share-picker".into());
        // Le sélecteur de hyprdesk posé et lu par xdph.
        let s = screencast_service(&e(l(), true, false));
        assert_eq!(verdict(&s), Verdict::Ours);
        assert!(s.note.as_deref().unwrap().contains("1.5.0"), "{s:?}");
        // Posé, xdph pas encore relancé : encore le sélecteur Qt, dit.
        let s = screencast_service(&e(l(), true, true));
        assert_eq!(verdict(&s), Verdict::Foreign);
        assert!(
            s.note.as_deref().unwrap().contains("prochain démarrage"),
            "{s:?}"
        );
        // Lanceur disparu : libre, le démon le repose.
        let s = screencast_service(&e(l(), false, false));
        assert_eq!(verdict(&s), Verdict::Free);
        assert!(
            s.note.as_deref().unwrap().contains("lanceur absent"),
            "{s:?}"
        );
        // Rien de posé : le sélecteur Qt de xdph tient le dialogue.
        let s = screencast_service(&e(Sélecteur::Xdph, false, false));
        assert_eq!(s.holder, Holder::Other("hyprland-share-picker".into()));
        assert_eq!(verdict(&s), Verdict::Foreign);
        // Un sélecteur choisi par l'utilisateur : hors de hyprdesk, gardé.
        let s = screencast_service(&e(Sélecteur::Autre("/usr/bin/mien".into()), false, false));
        assert_eq!(verdict(&s), Verdict::Outside);
        assert!(s.note.as_deref().unwrap().contains("gardé"), "{s:?}");
        // xdph absent, grim et slurp absents : dit dans la ligne.
        let s = screencast_service(&État {
            xdph: None,
            grim: false,
            slurp: false,
            ..e(Sélecteur::Xdph, false, false)
        });
        let n = s.note.clone().unwrap();
        assert!(n.contains("xdg-desktop-portal-hyprland absent"), "{n}");
        assert!(
            n.contains("grim absent") && n.contains("slurp absent"),
            "{n}"
        );
        assert!(render(&[s]).contains("org.freedesktop.impl.portal.ScreenCast"));
    }
}
