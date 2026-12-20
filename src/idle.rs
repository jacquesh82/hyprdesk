//! Inactivité et veille (paquet Verrouillage → Veille) : hyprdesk orchestre
//! hypridle plutôt que de le refaire.
//!
//! Réglage activé (`idle_manage`), hyprdesk écrit la configuration de
//! hypridle d'après les délais choisis, puis le lance comme composant de
//! session supervisé (`hypridle -c <fichier>`), relancé quand les délais
//! changent. Le verrouillage passe par logind (`loginctl lock-session`) vers
//! `hyprdesk lock`, y compris avant une mise en veille. Réglage coupé : rien
//! n'est lancé, un hypridle configuré à la main reste maître.
//!
//! Chaque étape porte un `condition_cmd` (`idle_video::condition`) tant que
//! le réglage `idle_video` est en place : une vidéo qui joue (lecteurs et
//! navigateurs, repérés par MPRIS) reporte le déclenchement et la lecture
//! reprend à sa fin — y compris pour les lecteurs qui ne se signalent pas
//! d'eux-mêmes (`crate::idle_video`). La politique du poste, quand elle
//! impose le verrouillage (`policy::idle_lock_max`), exempte le verrou de
//! cette retenue : une machine administrée se verrouille, film ou pas.
//!
//! Activé par défaut (verrouillage après 5 min). Un hypridle lancé hors de
//! hyprdesk reste maître : celui de hyprdesk ne démarre pas à côté. La
//! politique du poste (`policy::idle_lock_max`) impose la gestion et borne
//! le délai de verrouillage (« jamais » compris).

use std::path::PathBuf;

use crate::config::{ComponentDef, IdleCfg};

/// Nom du composant de session.
pub const COMPONENT: &str = "hypridle";

/// Secondes entre deux reprises d'un `condition_cmd` reporté (hypridle :
/// `condition_retry`) : à la fin d'une vidéo, la veille repart dans ce délai.
const REPRISE: u32 = 5;

/// Fichier de configuration généré (dossier de l'instance Hyprland : il
/// disparaît avec la session, il est réécrit à chaque démarrage). Sans
/// dossier d'instance : le dossier d'exécution vérifié, jamais `/tmp`.
pub fn conf_path() -> Result<PathBuf, String> {
    hyprpanel_core::ipc::instance_dir()
        .map_err(|e| e.to_string())
        .or_else(|_| crate::policy::runtime_dir())
        .map(|d| d.join("hyprdesk-hypridle.conf"))
}

/// Réglages effectifs : ceux de l'utilisateur, bornés par la politique du
/// poste (gestion imposée, délai de verrouillage au plus `idle_lock_max`).
pub fn effective(c: &IdleCfg) -> IdleCfg {
    effective_with(c, crate::policy::get())
}

fn effective_with(c: &IdleCfg, p: &crate::policy::Policy) -> IdleCfg {
    let mut e = c.clone();
    if p.idle_lock_max.is_some() {
        e.manage = true;
        e.lock = p.clamp_idle_lock(c.lock);
    }
    e
}

fn dpms(action: &str) -> String {
    format!("hyprctl dispatch 'hl.dsp.dpms({{ action = \"{action}\" }})'")
}

/// L'économiseur d'écran a un délai, mais le verrouillage arrive avant (ou en
/// même temps) : il ne démarrerait jamais (MLG-490).
pub fn screensaver_late(c: &IdleCfg) -> bool {
    c.screensaver > 0 && c.lock > 0 && c.screensaver >= c.lock
}

/// Configuration hypridle pour ces délais (secondes, 0 = étape coupée) ;
/// `lock` : commande shell du verrouillage (voir `companion::command`) ;
/// `video` : la retenue « une vidéo joue » pour les étapes de veille
/// (`idle_video::condition`), `video_lock` : la même pour le verrou
/// (aucune quand la politique du poste impose le verrouillage) ; `saver` :
/// le binaire `hyprdesk-screensaver` (chemin cité), s'il est installé, et
/// la commande qui dit si un écran est allumé (`hyprdesk idle screens-on`).
///
/// L'économiseur (MLG-490) démarre à son délai s'il précède le verrou et
/// qu'un écran est allumé (pas sur des écrans éteints à la main, MLG-493), et
/// s'arrête à la reprise ; le verrouillage (`lock_cmd`, donc aussi avant une
/// mise en veille) et l'extinction des écrans l'arrêtent d'abord : il ne
/// tourne ni sous le verrou ni sur des écrans éteints.
///
/// Écrans rallumés par une règle sœur de l'extinction, même délai, qui
/// ignore les inhibiteurs (MLG-493) : Hyprland lui annonce la reprise sur
/// une vraie saisie seulement. Les règles qui obéissent aux inhibiteurs
/// reçoivent aussi une « reprise » à chaque changement de focus, fenêtre
/// ouverte ou fermée, plein écran (`recheckIdleInhibitorStatus` puis
/// `setInhibit`, Hyprland 0.57) : l'économiseur qui rend le focus, une
/// fenêtre qui s'ouvre la nuit rallumaient les écrans. L'extinction, elle,
/// reste retenue par les inhibiteurs et la vidéo.
pub fn conf(
    c: &IdleCfg,
    lock: &str,
    video: Option<&str>,
    video_lock: Option<&str>,
    saver: Option<(&str, &str)>,
) -> String {
    let saver = saver.filter(|_| c.screensaver > 0 && !screensaver_late(c));
    let (saver, screens_on) = (saver.map(|(b, _)| b), saver.map(|(_, on)| on));
    let stop = saver.map(|b| format!("{b} stop; ")).unwrap_or_default();
    let mut out = format!(
        "# Généré par hyprdesk (Réglages → Verrouillage → Veille) : ne pas éditer.\n\
         general {{\n    \
         lock_cmd = {stop}{lock}\n    \
         before_sleep_cmd = loginctl lock-session\n    \
         after_sleep_cmd = {on}\n    \
         inhibit_sleep = 3\n    \
         ignore_dbus_inhibit = false\n    \
         ignore_systemd_inhibit = false\n\
         }}\n",
        on = dpms("enable"),
    );
    // `retien` : la retenue vidéo (`condition_cmd`) ; `input` : la règle
    // ignore les inhibiteurs (notification « input » de Hyprland).
    let mut rule = |retien: Option<&str>,
                    input: bool,
                    timeout: u32,
                    on_timeout: String,
                    on_resume: Option<String>| {
        if timeout == 0 {
            return;
        }
        out.push_str(&format!("\nlistener {{\n    timeout = {timeout}\n"));
        if input {
            out.push_str("    ignore_inhibit = true\n");
        }
        if let Some(condition) = retien {
            out.push_str(&format!(
                "    condition_cmd = {condition}\n    condition_retry = {REPRISE}\n"
            ));
        }
        out.push_str(&format!("    on-timeout = {on_timeout}\n"));
        if let Some(r) = on_resume {
            out.push_str(&format!("    on-resume = {r}\n"));
        }
        out.push_str("}\n");
    };
    // Assombrir : rétroéclairage de l'écran réduit (brightnessctl), puis
    // rendu ; sans rétroéclairage (poste fixe), rien — pas la première LED
    // venue (MLG-495).
    rule(
        video,
        false,
        c.dim,
        "brightnessctl -c backlight -s set 10%".into(),
        Some("brightnessctl -c backlight -r".into()),
    );
    if let (Some(b), Some(on)) = (saver, screens_on) {
        rule(
            video,
            false,
            c.screensaver,
            format!(
                "{on} && {b} run {}",
                crate::launch::sh_quote(&c.screensaver_scene)
            ),
            Some(format!("{b} stop")),
        );
    }
    rule(
        video_lock,
        false,
        c.lock,
        "loginctl lock-session".into(),
        None,
    );
    // Éteindre, retenu comme les autres étapes ; rallumer, à la seule
    // reprise réelle : règle sœur sans retenue, même délai (MLG-493).
    rule(
        video,
        false,
        c.dpms,
        format!("{stop}{}", dpms("disable")),
        None,
    );
    rule(None, true, c.dpms, "true".into(), Some(dpms("enable")));
    rule(
        video,
        false,
        c.suspend,
        crate::logind::commande(crate::logind::Énergie::Veille),
        None,
    );
    out
}

/// Composant hypridle à superviser, si hyprdesk gère la veille. Un hypridle
/// étranger déjà lancé garde la main (deux verrouilleraient deux fois), sauf
/// si la politique du poste impose la gestion par hyprdesk.
pub fn component(c: &IdleCfg) -> Option<ComponentDef> {
    let imposed = crate::policy::get().idle_lock_max.is_some();
    let c = effective(c);
    if !c.manage || (!imposed && foreign_hypridle().is_some()) {
        return None;
    }
    component_at(&conf_path().map_err(|e| tracing::warn!("{e}")).ok()?)
}

/// Les écrans rallumés avant chaque lancement de hypridle : celui qui les a
/// éteints (`dpms disable`) est seul à les rallumer à la reprise. Remplacé
/// pendant la veille (redémarrage du service, mise à jour, nouveaux délais),
/// il laissait les écrans éteints pour de bon, verrou compris (MLG-420).
/// `exec` : le shell laisse la place à hypridle, qu'on arrête directement.
fn component_at(path: &std::path::Path) -> Option<ComponentDef> {
    let script = format!(
        "{} >/dev/null 2>&1; exec hypridle -c {}",
        dpms("enable"),
        crate::launch::sh_quote(&path.display().to_string())
    );
    Some(ComponentDef {
        name: COMPONENT.into(),
        exec: format!("sh -c {}", crate::launch::sh_quote(&script)),
        restart: true,
    })
}

/// Écrit la configuration (si hyprdesk gère la veille). Le composant est
/// relancé par `session::sync` quand sa définition change ; un changement de
/// délais seul change le fichier, d'où le `restart` explicite de l'appelant.
pub fn write(c: &IdleCfg) -> std::io::Result<()> {
    // Les tests passent par `install_config` : ils réécrivaient le fichier
    // de la session avec leur propre binaire en `lock_cmd` (MLG-494).
    if cfg!(test) {
        return Ok(());
    }
    let c = effective(c);
    if !c.manage {
        return Ok(());
    }
    // `hyprdesk-lock` s'il est installé à côté, sinon `hyprdesk lock`.
    let lock = crate::companion::command(crate::companion::LOCK, "lock");
    // Une vidéo qui joue retient la veille (`idle_video`), le verrou aussi
    // sauf quand la politique du poste impose le verrouillage.
    let video = c.video.then(crate::idle_video::condition);
    let video_lock = video
        .as_deref()
        .filter(|_| crate::policy::get().idle_lock_max.is_none());
    let path = conf_path().map_err(std::io::Error::other)?;
    // Économiseur d'écran : le binaire autonome posé à côté (MLG-490).
    let saver = crate::companion::path(crate::companion::SCREENSAVER)
        .map(|p| crate::launch::sh_quote(&p.display().to_string()));
    let screens_on = screens_on_command();
    std::fs::write(
        path,
        conf(
            &c,
            &lock,
            video.as_deref(),
            video_lock,
            saver.as_deref().map(|b| (b, screens_on.as_str())),
        ),
    )
}

/// `hyprdesk idle screens-on` avec l'exécutable courant : sortie 0 si un
/// écran au moins est allumé (MLG-493).
fn screens_on_command() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hyprdesk".into());
    format!("{} idle screens-on", crate::launch::sh_quote(&exe))
}

/// Un écran au moins est-il allumé ? Sans réponse de Hyprland : oui (rien
/// n'est retenu sur un doute).
pub fn screens_on() -> bool {
    match crate::hypr::monitors() {
        Ok(m) if !m.is_empty() => m.iter().any(|m| !m.dpms_off),
        _ => true,
    }
}

/// `foreign_hypridle`, relevé récent (l'écran Réglages se redessine souvent).
pub fn foreign_cached() -> Option<u32> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, Option<u32>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match *c {
        Some((at, pid)) if at.elapsed() < Duration::from_secs(3) => pid,
        _ => {
            let pid = foreign_hypridle();
            *c = Some((Instant::now(), pid));
            pid
        }
    }
}

/// PID d'un hypridle qui n'est pas celui de hyprdesk (lancé par
/// hyprland.lua, par exemple) : deux hypridle verrouilleraient deux fois.
pub fn foreign_hypridle() -> Option<u32> {
    let ours = crate::session::snapshot()
        .into_iter()
        .find(|(d, _)| d.name == COMPONENT)
        .and_then(|(_, s)| s.pid);
    foreign_hypridle_in(&crate::procfs::mine(), ours)
}

/// Le hypridle étranger parmi `procs` — ceux de l'utilisateur : celui d'un
/// autre compte ne verrouille pas cette session (MLG-379).
fn foreign_hypridle_in(procs: &[crate::procfs::Proc], ours: Option<u32>) -> Option<u32> {
    procs
        .iter()
        .filter(|p| Some(p.pid) != ours)
        .find(|p| {
            p.comm() == "hypridle"
                // Celui de hyprdesk se reconnaît aussi à sa configuration.
                && !p.cmdline().is_some_and(|c| {
                    String::from_utf8_lossy(&c).contains("hyprdesk-hypridle")
                })
        })
        .map(|p| p.pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypridle_d_un_autre_compte_ignore() {
        use crate::procfs::{fake::FakeProc, of_user_in};
        let f = FakeProc::new("hypridle");
        // compte 1001 : son hypridle ; compte 1000 : celui de hyprdesk
        f.add(20, 1001, &["/usr/bin/hypridle"]).add(
            21,
            1000,
            &[
                "/usr/bin/hypridle",
                "-c",
                "/run/user/1000/hyprdesk-hypridle.conf",
            ],
        );
        assert_eq!(foreign_hypridle_in(&of_user_in(f.path(), 1000), None), None);
        // un hypridle lancé par hyprland.lua du même compte compte, lui
        f.add(22, 1000, &["hypridle"]);
        assert_eq!(
            foreign_hypridle_in(&of_user_in(f.path(), 1000), None),
            Some(22)
        );
        assert_eq!(
            foreign_hypridle_in(&of_user_in(f.path(), 1000), Some(22)),
            None
        );
        assert_eq!(
            foreign_hypridle_in(&of_user_in(f.path(), 1001), None),
            Some(20)
        );
    }

    #[test]
    fn economiseur_avant_le_verrou() {
        let c = IdleCfg {
            manage: true,
            dim: 0,
            lock: 300,
            dpms: 360,
            suspend: 0,
            screensaver: 120,
            screensaver_scene: "nuit-orange".into(),
            ..Default::default()
        };
        let b = "'/opt/hd bin/hyprdesk-screensaver'";
        let on = "'/opt/hd bin/hyprdesk' idle screens-on";
        let s = conf(&c, "'lock'", None, None, Some((b, on)));
        // Pas sur des écrans éteints à la main (MLG-493).
        assert!(s.contains(&format!(
            "timeout = 120\n    on-timeout = {on} && {b} run 'nuit-orange'\n    on-resume = {b} stop\n"
        )));
        // Arrêté avant le verrou (lock_cmd : aussi avant une mise en veille)
        // et avant l'extinction des écrans.
        assert!(s.contains(&format!("lock_cmd = {b} stop; 'lock'\n")));
        assert!(s.contains(&format!(
            "on-timeout = {b} stop; hyprctl dispatch 'hl.dsp.dpms({{ action = \"disable\" }})'"
        )));
        // Retenu par une vidéo comme les autres étapes.
        let v = conf(&c, "'lock'", Some("! vid"), None, Some((b, on)));
        assert!(v.contains("timeout = 120\n    condition_cmd = ! vid\n"));
        // Binaire absent, délai nul ou verrou d'abord : aucune trace.
        for (cfg, saver) in [
            (c.clone(), None),
            (
                IdleCfg {
                    screensaver: 0,
                    ..c.clone()
                },
                Some((b, on)),
            ),
            (
                IdleCfg {
                    screensaver: 300,
                    ..c.clone()
                },
                Some((b, on)),
            ),
        ] {
            let s = conf(&cfg, "'lock'", None, None, saver);
            assert!(!s.contains("hyprdesk-screensaver"), "{s}");
            assert!(s.contains("lock_cmd = 'lock'\n"));
        }
        assert!(screensaver_late(&IdleCfg {
            screensaver: 300,
            ..c.clone()
        }));
        assert!(!screensaver_late(&IdleCfg {
            lock: 0,
            ..c.clone()
        }));
        // Sans verrou du tout, l'économiseur garde sa place.
        let s = conf(
            &IdleCfg { lock: 0, ..c },
            "'lock'",
            None,
            None,
            Some((b, on)),
        );
        assert!(s.contains("run 'nuit-orange'"));
    }

    #[test]
    fn configuration_generee() {
        let c = IdleCfg {
            manage: true,
            dim: 240,
            lock: 300,
            dpms: 360,
            suspend: 0,
            ..Default::default()
        };
        let video = "! '/opt/hyprdesk bin/hyprdesk-idle-video'";
        let s = conf(
            &c,
            "'/opt/hyprdesk bin/hyprdesk-lock'",
            Some(video),
            Some(video),
            None,
        );
        assert!(s.contains("lock_cmd = '/opt/hyprdesk bin/hyprdesk-lock'\n"));
        assert!(s.contains("before_sleep_cmd = loginctl lock-session"));
        // La veille attend que le verrou soit affiché sur chaque écran.
        assert!(s.contains("inhibit_sleep = 3"));
        assert!(s.contains(
            r#"after_sleep_cmd = hyprctl dispatch 'hl.dsp.dpms({ action = "enable" })'"#
        ));
        // Assombrir, verrouiller, éteindre, rallumer ; veille coupée.
        assert_eq!(s.matches("listener {").count(), 4, "{s}");
        // Une vidéo qui joue reporte chaque étape (verrou compris, la
        // politique ne parlant pas ici), et la reprend à sa fin.
        assert_eq!(
            s.matches("condition_cmd = ").count(),
            3,
            "une retenue par étape tenue : {s}"
        );
        assert_eq!(s.matches("condition_retry = 5").count(), 3);
        assert!(s.contains(&format!(
            "timeout = 240\n    condition_cmd = {video}\n    condition_retry = 5\n    \
             on-timeout = brightnessctl -c backlight -s set 10%"
        )));
        assert!(s.contains(&format!(
            "timeout = 300\n    condition_cmd = {video}\n    condition_retry = 5\n    \
             on-timeout = loginctl lock-session"
        )));
        // L'extinction, retenue par la vidéo, ne rallume pas : un
        // changement de focus lui vaut une « reprise » (MLG-493).
        assert!(s.contains(&format!(
            "timeout = 360\n    condition_cmd = {video}\n    condition_retry = 5\n    \
             on-timeout = hyprctl dispatch 'hl.dsp.dpms({{ action = \"disable\" }})'\n}}\n"
        )));
        // La règle sœur rallume, sur une vraie saisie seulement.
        assert!(s.contains(
            "timeout = 360\n    ignore_inhibit = true\n    on-timeout = true\n    \
             on-resume = hyprctl dispatch 'hl.dsp.dpms({ action = \"enable\" })'\n}\n"
        ));
        assert_eq!(s.matches("on-resume = hyprctl").count(), 1, "{s}");
        assert!(!s.contains(" power suspend"));
        let all = conf(
            &IdleCfg {
                suspend: 1800,
                ..c.clone()
            },
            "hyprdesk",
            Some(video),
            Some(video),
            None,
        );
        assert!(all.contains(&format!(
            "timeout = 1800\n    condition_cmd = {video}\n    condition_retry = 5\n    \
             on-timeout = {}",
            crate::logind::commande(crate::logind::Énergie::Veille)
        )));
        assert_eq!(all.matches("condition_cmd = ").count(), 4);
    }

    /// Le verrou n'attend pas la fin du film quand la politique du poste
    /// impose le verrouillage ; sans retenue du tout, aucun `condition_cmd`.
    #[test]
    fn retenue_de_verrou_selon_politique() {
        let c = IdleCfg {
            manage: true,
            dim: 240,
            lock: 300,
            dpms: 360,
            suspend: 0,
            ..Default::default()
        };
        let video = "! '/opt/hyprdesk bin/hyprdesk-idle-video'";
        let s = conf(&c, "'lock'", Some(video), None, None);
        assert_eq!(s.matches("condition_cmd = ").count(), 2, "{s}");
        assert!(
            !s.contains("timeout = 300\n    condition_cmd"),
            "le verrou est exempt : {s}"
        );
        assert!(
            s.contains("timeout = 300\n    on-timeout = loginctl lock-session"),
            "{s}"
        );
        let sans = conf(&c, "'lock'", None, None, None);
        assert!(!sans.contains("condition_cmd"), "réglage coupé : {sans}");
    }

    #[test]
    fn composant_seulement_si_gere() {
        let off = IdleCfg {
            manage: false,
            ..Default::default()
        };
        assert!(component(&off).is_none() || crate::policy::get().idle_lock_max.is_some());
        let d = component_at(std::path::Path::new(
            "/run/user/1000/hyprdesk-hypridle.conf",
        ))
        .unwrap();
        assert_eq!(d.name, COMPONENT);
        assert!(d.exec.starts_with("sh -c '"));
        assert!(d.restart);
        // Écrans rallumés, puis hypridle à la place du shell (MLG-420).
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("echo {}", d.exec.trim_start_matches("sh -c ")))
            .output()
            .unwrap();
        let script = String::from_utf8(out.stdout).unwrap();
        assert!(
            script.starts_with(&format!(
                "{} >/dev/null 2>&1; exec hypridle -c ",
                dpms("enable")
            )),
            "{script}"
        );
        assert!(
            script
                .trim_end()
                .ends_with("'/run/user/1000/hyprdesk-hypridle.conf'")
        );
    }

    /// Verrouillage actif par défaut ; la politique impose la gestion et
    /// borne le délai, « jamais » compris.
    #[test]
    fn defaut_et_politique() {
        let d = IdleCfg::default();
        assert!(d.manage && d.lock == 300);
        let p = crate::policy::Policy {
            idle_lock_max: Some(600),
            ..Default::default()
        };
        let off = IdleCfg {
            manage: false,
            lock: 0,
            ..Default::default()
        };
        let e = effective_with(&off, &p);
        assert!(e.manage);
        assert_eq!(e.lock, 600);
        let long = IdleCfg {
            lock: 3600,
            ..Default::default()
        };
        assert_eq!(effective_with(&long, &p).lock, 600);
        assert_eq!(
            effective_with(&off, &crate::policy::Policy::default()),
            off,
            "sans politique : réglages de l'utilisateur"
        );
    }
}

/// Avertissement quand l'écran s'éteint avant le verrouillage (MLG-140) :
/// la session reste ouverte, écran noir, jusqu'au verrouillage (ou toujours
/// s'il est coupé). Les délais sont ceux de l'utilisateur : hyprdesk avertit,
/// il ne les change pas.
pub fn exposure(c: &crate::config::IdleCfg) -> Option<String> {
    if !c.manage || c.dpms == 0 {
        return None;
    }
    let min = |s: u64| s.div_ceil(60);
    if c.lock == 0 {
        return Some(crate::tr!(
            "Les écrans s'éteignent après {d} min mais la session ne se verrouille jamais : un simple mouvement de souris la rouvre.",
            d = min(c.dpms as u64)
        ));
    }
    (c.lock > c.dpms).then(|| {
        crate::tr!(
            "Les écrans s'éteignent après {d} min, la session ne se verrouille qu'après {l} min : {n} min déverrouillée, écran noir.",
            d = min(c.dpms as u64),
            l = min(c.lock as u64),
            n = min((c.lock - c.dpms) as u64)
        )
    })
}

#[cfg(test)]
mod exposure_tests {
    use super::*;

    #[test]
    fn verrouillage_apres_extinction() {
        let mut c = crate::config::IdleCfg {
            manage: true,
            ..Default::default()
        };
        c.dpms = 1200;
        c.lock = 3600;
        assert!(exposure(&c).unwrap().contains("40 min"));
        c.lock = 600;
        assert!(exposure(&c).is_none());
        c.lock = 0;
        assert!(exposure(&c).is_some());
        c.manage = false;
        assert!(exposure(&c).is_none());
    }
}
