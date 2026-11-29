//! Relance du portail (MLG-439) : le socle `hyprdesk-portal` d'abord, puis
//! le frontend `xdg-desktop-portal`, et seulement quand aucune demande ne
//! passe par eux.
//!
//! Le frontend lit les propriétés des implémentations à son démarrage : sa
//! version de Screenshot est fixée une fois (`screenshot.c`, 1.22). Relancé
//! avant un socle remplacé (installation, mise à jour), il garde la vue de
//! l'ancien socle. Le démon, à son démarrage, relance donc un socle dont le
//! programme a été remplacé, puis le frontend ; le frontend aussi quand sa
//! vue ne concorde pas avec le socle. Une demande en cours (un dialogue
//! ouvert, une inhibition tenue), une session de raccourcis globaux (MLG-431),
//! une impression en cours d'envoi (MLG-425) ou ce que tient xdph font
//! attendre : relancer les couperait.
//!
//! `hyprdesk doctor` compare la version que voit le frontend à celle du
//! socle ([`rapport`]).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::portal_socle::{VERSIONS, version_de};

/// Le nom du frontend sur le bus de session.
pub const FRONTEND: &str = "org.freedesktop.portal.Desktop";
/// Le chemin des objets du portail, frontend et implémentations.
pub const CHEMIN: &str = "/org/freedesktop/portal/desktop";
/// L'unité systemd du socle.
pub const UNITÉ_SOCLE: &str = "hyprdesk-portal.service";
/// L'unité systemd du frontend.
pub const UNITÉ_FRONTEND: &str = "xdg-desktop-portal.service";

/// Préfixe des objets `Request` (frontend comme implémentation :
/// `request/<envoyeur>/<jeton>`).
const PRÉFIXE_DEMANDE: &str = "/org/freedesktop/portal/desktop/request/";

/// Nombre de demandes en cours dans une liste d'objets (sortie de
/// `busctl tree --list <nom>`) : les objets `request/<envoyeur>/<jeton>`.
/// Les sessions ne comptent pas : elles durent autant que l'application qui
/// les tient, et une relance les ferme sans rien perdre d'une demande.
pub fn demandes(liste: &str) -> usize {
    liste
        .lines()
        .filter_map(|l| l.trim().strip_prefix(PRÉFIXE_DEMANDE))
        .filter(|suite| {
            let mut parts = suite.split('/');
            matches!(
                (parts.next(), parts.next(), parts.next()),
                (Some(a), Some(b), None) if !a.is_empty() && !b.is_empty()
            )
        })
        .count()
}

/// Le programme d'un lien `/proc/<pid>/exe` : son chemin, et s'il a été
/// retiré depuis le démarrage du processus (« (deleted) » : remplacé par une
/// installation).
pub fn programme_du_lien(lien: &str) -> (PathBuf, bool) {
    match lien.strip_suffix(" (deleted)") {
        Some(p) => (PathBuf::from(p), true),
        None => (PathBuf::from(lien), false),
    }
}

/// Le socle tourne-t-il un programme d'avant ? Son fichier a été retiré, ou
/// le fichier à son chemin n'est plus le même (périphérique, inode). Rien à
/// son chemin : rien de plus neuf à lancer.
pub fn périmé(
    retiré: bool, en_cours: Option<(u64, u64)>, installé: Option<(u64, u64)>
) -> bool {
    match installé {
        None => false,
        Some(i) => retiré || en_cours != Some(i),
    }
}

/// La version de son interface que le frontend publie quand le socle sert
/// l'implémentation en version `socle`, pour les interfaces dont le
/// frontend lit la version (`None` : il ne la lit pas). Screenshot
/// (`screenshot.c`, 1.22) : `MIN (MAX (version, 2), 3)`. GlobalShortcuts
/// (MLG-431) : 1 pour une implémentation sans `version` (xdph 1.5.0, mesuré),
/// 2 au plus (`ConfigureShortcuts`). DynamicLauncher (MLG-430) : le
/// frontend publie toujours 1, mais seulement s'il a trouvé une
/// implémentation à son démarrage (sinon l'interface lui manque).
/// RemoteDesktop (MLG-429) : de même, le frontend 1.22 publie toujours 2
/// (mesuré sur banc), seulement s'il en a trouvé une implémentation.
pub fn vue_attendue(iface: &str, socle: u32) -> Option<u32> {
    if iface == crate::portal_screenshot::SCREENSHOT {
        Some(socle.clamp(2, 3))
    } else if iface == crate::portal_raccourcis::GLOBAL_SHORTCUTS {
        Some(socle.clamp(1, 2))
    } else if iface == crate::portal_lanceur::DYNAMIC_LAUNCHER {
        Some(1)
    } else if iface == crate::portal_bureau_distant::REMOTE_DESKTOP {
        Some(2)
    } else {
        None
    }
}

/// L'interface du frontend qui lit l'implémentation `iface`, pour celles
/// dont il lit la version.
pub fn interface_du_frontend(iface: &str) -> Option<&'static str> {
    if iface == crate::portal_screenshot::SCREENSHOT {
        Some("org.freedesktop.portal.Screenshot")
    } else if iface == crate::portal_raccourcis::GLOBAL_SHORTCUTS {
        Some("org.freedesktop.portal.GlobalShortcuts")
    } else if iface == crate::portal_lanceur::DYNAMIC_LAUNCHER {
        Some("org.freedesktop.portal.DynamicLauncher")
    } else if iface == crate::portal_bureau_distant::REMOTE_DESKTOP {
        Some("org.freedesktop.portal.RemoteDesktop")
    } else {
        None
    }
}

/// Le relevé d'une interface du socle.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Vue {
    pub iface: String,
    /// La propriété `version` au socle (`None` : absente).
    pub socle: Option<u32>,
    /// La propriété `Version` (mal nommée) au socle : un ancien programme.
    pub ancienne: bool,
    /// hyprdesk répond pour cette interface (préférences du portail).
    pub répond: bool,
    /// Le frontend tourne (il tient son nom).
    pub frontend: bool,
    /// La version que publie le frontend (`None` : il ne tourne pas, ne la
    /// lit pas, ou n'a pas l'interface).
    pub vue: Option<u32>,
    /// `AvailableTargets` au socle et au frontend (Screenshot).
    pub cibles_socle: Option<u32>,
    pub cibles_vues: Option<u32>,
}

impl Vue {
    /// Le frontend garde une vue qui ne concorde pas avec le socle (il a lu
    /// un socle d'avant, ou n'en avait pas l'interface) : seulement là où
    /// hyprdesk répond et où le frontend lit la version, frontend en marche.
    pub fn frontend_en_retard(&self) -> bool {
        let Some(s) = self.socle else {
            return false;
        };
        let Some(attendue) = vue_attendue(&self.iface, s) else {
            return false;
        };
        if !self.répond || !self.frontend {
            return false;
        }
        self.vue != Some(attendue) || (attendue >= 3 && self.cibles_vues != self.cibles_socle)
    }
}

/// Nom court d'une interface (`org.freedesktop.impl.portal.Screenshot` →
/// `Screenshot`).
fn court(iface: &str) -> &str {
    iface.rsplit('.').next().unwrap_or(iface)
}

/// Les lignes de la section de doctor : `socle` répond-il, puis une ligne
/// par interface.
pub fn lignes(socle: bool, vues: &[Vue]) -> Vec<(bool, String)> {
    if !socle {
        return vec![(
            false,
            crate::i18n::tr("socle injoignable : versions non lues").to_string(),
        )];
    }
    vues.iter()
        .map(|v| {
            let nom = court(&v.iface).to_string();
            let voulue = version_de(&v.iface);
            match v.socle {
                None if v.ancienne => (
                    false,
                    crate::tr!(
                        "{i} : le socle publie « Version » au lieu de « version », que lit le portail (ancien hyprdesk-portal : systemctl --user restart hyprdesk-portal xdg-desktop-portal, sans demande en cours)",
                        i = nom
                    )
                    .to_string(),
                ),
                None => (
                    false,
                    crate::tr!(
                        "{i} : pas de « version » au socle (ancien hyprdesk-portal ?)",
                        i = nom
                    )
                    .to_string(),
                ),
                Some(s) if s != voulue => (
                    false,
                    crate::tr!(
                        "{i} : version {s} au socle, {v} attendue (ancien hyprdesk-portal ?)",
                        i = nom,
                        s = s,
                        v = voulue
                    )
                    .to_string(),
                ),
                Some(s) if v.frontend_en_retard() && v.vue.is_none() => (
                    false,
                    crate::tr!(
                        "{i} : absente du portail, le socle la sert en version {s} : il a démarré avant elle — systemctl --user restart xdg-desktop-portal, sans demande en cours",
                        i = nom,
                        s = s
                    )
                    .to_string(),
                ),
                Some(s) if v.frontend_en_retard() && v.cibles_socle.is_none() => (
                    false,
                    crate::tr!(
                        "{i} : le portail voit la version {vu}, le socle sert la {s} : il a lu un socle d'avant ou une autre implémentation — systemctl --user restart xdg-desktop-portal, sans demande ni session en cours",
                        i = nom,
                        vu = v.vue.unwrap_or(0),
                        s = s
                    )
                    .to_string(),
                ),
                Some(s) if v.frontend_en_retard() => (
                    false,
                    crate::tr!(
                        "{i} : le portail voit la version {vu} ({cv} cibles), le socle sert la {s} ({cs} cibles) : il a lu un socle d'avant — systemctl --user restart xdg-desktop-portal, sans demande en cours",
                        i = nom,
                        vu = v.vue.unwrap_or(0),
                        cv = v.cibles_vues.unwrap_or(0),
                        s = s,
                        cs = v.cibles_socle.unwrap_or(0)
                    )
                    .to_string(),
                ),
                Some(s) => match (v.vue, vue_attendue(&v.iface, s), v.répond) {
                    (Some(vu), Some(_), true) => (
                        true,
                        crate::tr!(
                            "{i} : version {s} au socle, {vu} vue par le portail",
                            i = nom,
                            s = s,
                            vu = vu
                        )
                        .to_string(),
                    ),
                    _ => (
                        true,
                        crate::tr!("{i} : version {s} au socle", i = nom, s = s).to_string(),
                    ),
                },
            }
        })
        .collect()
}

// --- Relevé de la session ------------------------------------------------------

/// `busctl --user` sans démarrer personne (`--auto-start=no`) : la sortie,
/// ou `None` en échec.
pub(crate) fn busctl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("busctl")
        .args(["--user", "--timeout=3", "--auto-start=no"])
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Une propriété `u` d'un objet du portail.
fn propriété(dest: &str, iface: &str, nom: &str) -> Option<u32> {
    busctl(&["get-property", dest, CHEMIN, iface, nom])
        .as_deref()
        .and_then(crate::filedialog::parse_version)
}

/// Le nom `nom` a-t-il un propriétaire sur le bus ? (`NameHasOwner` : sans
/// activation.)
fn a_un_propriétaire(nom: &str) -> bool {
    busctl(&[
        "call",
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        "s",
        nom,
    ])
    .is_some_and(|s| s.trim() == "b true")
}

/// Les objets d'un nom tenu (`busctl tree --list`). `busctl tree` active un
/// service qui ne tourne pas, même avec `--auto-start=no` (mesuré, MLG-428) :
/// un nom sans propriétaire n'est donc pas interrogé.
fn objets(nom: &str) -> Option<String> {
    a_un_propriétaire(nom)
        .then(|| busctl(&["tree", "--list", nom]))
        .flatten()
}

/// Les demandes en cours au frontend et au socle.
pub fn demandes_en_cours() -> usize {
    [FRONTEND, crate::portal_socle::BUS_NAME]
        .iter()
        .filter_map(|n| objets(n))
        .map(|l| demandes(&l))
        .sum()
}

/// Le relevé des interfaces du socle, et de ce qu'en voit le frontend.
pub fn relevé() -> Vec<Vue> {
    let socle = crate::portal_socle::BUS_NAME;
    let ifaces: Vec<&str> = VERSIONS
        .iter()
        .map(|(i, _)| *i)
        .filter(|i| *i != crate::portal_socle::SESSION)
        .collect();
    let qui = crate::fdo_services::qui_répond(&ifaces);
    let tourne = busctl(&["status", FRONTEND]).is_some();
    ifaces
        .iter()
        .zip(qui)
        .map(|(iface, qui)| {
            let socle_v = propriété(socle, iface, "version");
            let frontend = interface_du_frontend(iface);
            let cibles = |dest: &str, i: &str| propriété(dest, i, "AvailableTargets");
            Vue {
                iface: iface.to_string(),
                socle: socle_v,
                ancienne: socle_v.is_none() && propriété(socle, iface, "Version").is_some(),
                répond: qui.as_deref() == Some(crate::filechooser::PORTAL_ID),
                frontend: tourne,
                vue: frontend.and_then(|f| propriété(FRONTEND, f, "version")),
                cibles_socle: frontend.and_then(|_| cibles(socle, iface)),
                cibles_vues: frontend.and_then(|f| cibles(FRONTEND, f)),
            }
        })
        .collect()
}

/// Section « Portail : versions du socle » de `hyprdesk doctor`.
pub fn rapport() -> String {
    let socle = crate::filedialog::socle_responds();
    let vues = if socle { relevé() } else { Vec::new() };
    let mut s = crate::i18n::tr("Portail : versions du socle et vue du frontend :").to_string();
    for (ok, l) in lignes(socle, &vues) {
        s += &format!("\n  {} {l}", if ok { "✓" } else { "✗" });
    }
    s
}

// --- Relance -------------------------------------------------------------------

/// PID principal d'une unité systemd utilisateur.
fn pid_de(unité: &str) -> Option<u32> {
    let out = std::process::Command::new("systemctl")
        .args(["--user", "show", "-p", "MainPID", "--value", unité])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .ok()
        .filter(|p| *p > 0)
}

/// (périphérique, inode) d'un fichier.
fn inode(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
}

/// Le socle en cours tourne-t-il un programme remplacé depuis ?
pub fn socle_périmé() -> bool {
    let Some(pid) = pid_de(UNITÉ_SOCLE) else {
        return false;
    };
    let exe = PathBuf::from(format!("/proc/{pid}/exe"));
    let Ok(lien) = std::fs::read_link(&exe) else {
        return false;
    };
    let (chemin, retiré) = programme_du_lien(&lien.to_string_lossy());
    périmé(retiré, inode(&exe), inode(&chemin))
}

fn systemctl_try_restart(unité: &str) {
    let r = std::process::Command::new("systemctl")
        .args(["--user", "try-restart", unité])
        .status();
    if let Err(e) = r {
        tracing::warn!("portail : relance de {unité} : {e}");
    }
}

/// Ce qu'une relance couperait : les demandes au frontend et au socle, les
/// sessions de raccourcis globaux du socle (MLG-431 : l'application les
/// garde le temps de sa vie et ne les rouvre pas), les impressions en cours
/// d'envoi (MLG-425), et ce que tient xdph (partage d'écran, raccourcis
/// globaux servis en repli).
fn en_cours() -> usize {
    demandes_en_cours()
        + sessions_de_raccourcis(crate::portal_socle::BUS_NAME)
        + impressions_en_cours()
        + usize::from(xdph_tient_quelque_chose())
}

/// Impressions en cours d'envoi au socle (MLG-425), d'après les noms des
/// fichiers du dossier d'envoi : `Print` y copie le fichier reçu sous
/// `<pid>-<n>` et l'efface quand CUPS a pris le travail (l'aperçu de sa
/// première page, `<pid>-<n>-apercu.png`, ne vit que pendant la copie et ne
/// compte pas). Avec un jeton, aucun objet `Request` ne dit cet envoi : seule
/// la copie le montre. Une copie laissée par un processus mort ne compte pas.
pub fn impressions<'a>(
    noms: impl IntoIterator<Item = &'a str>,
    vivant: impl Fn(u32) -> bool,
) -> usize {
    noms.into_iter()
        .filter(|nom| match nom.split_once('-') {
            Some((pid, n)) => n.parse::<u64>().is_ok() && pid.parse::<u32>().is_ok_and(&vivant),
            None => false,
        })
        .count()
}

/// [`impressions`] du dossier d'envoi de la session.
fn impressions_en_cours() -> usize {
    let Ok(d) = std::fs::read_dir(crate::portal_impression_bus::dossier_d_envoi()) else {
        return 0;
    };
    let noms: Vec<String> = d
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    impressions(noms.iter().map(String::as_str), |pid| {
        Path::new(&format!("/proc/{pid}")).exists()
    })
}

/// Attend que rien ne soit en cours ([`en_cours`]), `attente` au plus ;
/// rend faux si une demande ou une session tient encore.
fn attendre_sans_demande(attente: Duration) -> bool {
    let fin = Instant::now() + attente;
    loop {
        let n = en_cours();
        if n == 0 {
            return true;
        }
        if Instant::now() >= fin {
            tracing::warn!(
                "portail : relance remise, {n} demande(s) ou session(s) en cours (doctor le dira si le frontend garde une vue d'avant)"
            );
            return false;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Une passe : sans demande en cours, le socle remplacé relancé d'abord,
/// puis le frontend si on le veut (préférences changées), si le socle vient
/// d'être relancé, ou si sa vue ne concorde pas avec le socle.
fn passe(voulue: bool, attente: Duration) -> bool {
    if !attendre_sans_demande(attente) {
        return false;
    }
    let mut frontend = voulue;
    if socle_périmé() {
        tracing::info!(
            "portail : hyprdesk-portal remplacé depuis son démarrage : relancé avant le frontend"
        );
        systemctl_try_restart(UNITÉ_SOCLE);
        let fin = Instant::now() + Duration::from_secs(5);
        while !crate::filedialog::socle_responds() && Instant::now() < fin {
            std::thread::sleep(Duration::from_millis(200));
        }
        frontend = true;
    }
    if !frontend && relevé().iter().any(Vue::frontend_en_retard) {
        tracing::info!("portail : le frontend garde la vue d'un socle d'avant : relancé");
        frontend = true;
    }
    if frontend && attendre_sans_demande(attente) {
        systemctl_try_restart(UNITÉ_FRONTEND);
        return true;
    }
    !frontend
}

// --- xdg-desktop-portal-hyprland (MLG-428) ------------------------------------

/// L'unité systemd de xdph.
pub const UNITÉ_XDPH: &str = "xdg-desktop-portal-hyprland.service";
/// Le nom de xdph sur le bus de session.
pub const XDPH: &str = "org.freedesktop.impl.portal.desktop.hyprland";
/// Le programme de xdph.
pub const PROGRAMME_XDPH: &str = "/usr/lib/xdg-desktop-portal-hyprland";
/// Le `node.name` du flux que xdph publie dans PipeWire.
const NŒUD_XDPH: &str = "xdg-desktop-portal-hyprland";
/// Préfixe des objets `Session` (`session/<envoyeur>/<jeton>`).
const PRÉFIXE_SESSION: &str = "/org/freedesktop/portal/desktop/session/";

/// Sessions ouvertes chez une implémentation (sortie de `busctl tree
/// --list`) : chez xdph, un partage d'écran, ou des raccourcis globaux
/// qu'une application tient. Une relance les fermerait.
pub fn sessions(liste: &str) -> usize {
    chemins_de_session(liste).len()
}

/// Les chemins des sessions ouvertes (`session/<envoyeur>/<jeton>`) d'une
/// liste d'objets.
pub fn chemins_de_session(liste: &str) -> Vec<&str> {
    liste
        .lines()
        .map(str::trim)
        .filter(|l| {
            l.strip_prefix(PRÉFIXE_SESSION).is_some_and(|suite| {
                let mut parts = suite.split('/');
                matches!(
                    (parts.next(), parts.next(), parts.next()),
                    (Some(a), Some(b), None) if !a.is_empty() && !b.is_empty()
                )
            })
        })
        .collect()
}

/// Une session du socle (sortie de `busctl introspect` de son chemin) est-
/// elle celle de raccourcis globaux ? Le socle publie aussi les sessions de
/// l'écoute de fin de session (Inhibit, qui porte cette interface à son
/// chemin) : celles-là ne retiennent pas la relance. Introspection
/// illisible : comptée, par prudence.
pub fn session_de_raccourcis(introspection: Option<&str>) -> bool {
    introspection.is_none_or(|t| {
        !t.lines()
            .any(|l| l.split_whitespace().next() == Some(crate::portal_socle::INHIBIT))
    })
}

/// Sessions de raccourcis globaux tenues par le socle `nom` (MLG-431). Sans
/// propriétaire : aucune, et personne n'est activé.
pub fn sessions_de_raccourcis(nom: &str) -> usize {
    let Some(liste) = objets(nom) else {
        return 0;
    };
    chemins_de_session(&liste)
        .into_iter()
        .filter(|c| session_de_raccourcis(busctl(&["introspect", nom, c]).as_deref()))
        .count()
}

/// Flux de xdph dans la sortie de `pw-cli ls Node` (un nœud par partage
/// démarré, tant que la session vit).
pub fn flux_xdph(pw: &str) -> usize {
    pw.lines()
        .filter_map(|l| l.trim().strip_prefix("node.name"))
        .filter_map(|l| l.trim().strip_prefix('='))
        .filter(|v| v.trim().trim_matches('"') == NŒUD_XDPH)
        .count()
}

/// Un partage d'écran est-il en cours, ou xdph tient-il quelque chose
/// qu'une relance couperait (dialogue ouvert, session ouverte, flux) ?
/// xdph absent du bus : rien en cours.
pub fn partage_en_cours() -> bool {
    xdph_tient_quelque_chose() || flux_en_cours()
}

/// xdph tient-il une demande (sélecteur ouvert) ou une session sur le bus ?
pub fn xdph_tient_quelque_chose() -> bool {
    tient_quelque_chose(XDPH)
}

/// L'implémentation `nom` tient-elle une demande ou une session ? Sans
/// propriétaire : rien, et personne n'est activé.
pub fn tient_quelque_chose(nom: &str) -> bool {
    objets(nom).is_some_and(|l| demandes(&l) + sessions(&l) > 0)
}

/// Un flux de xdph est-il publié dans PipeWire ?
fn flux_en_cours() -> bool {
    std::process::Command::new("pw-cli")
        .args(["ls", "Node"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| flux_xdph(&String::from_utf8_lossy(&o.stdout)) > 0)
}

/// Démarrage de xdph en cours (secondes depuis l'époque), s'il tourne.
pub fn xdph_démarré() -> Option<u64> {
    pid_de(UNITÉ_XDPH)?;
    let out = std::process::Command::new("systemctl")
        .args([
            "--user",
            "show",
            "-p",
            "ExecMainStartTimestamp",
            "--timestamp=unix",
            "--value",
            UNITÉ_XDPH,
        ])
        .output()
        .ok()?;
    crate::portal_screencast::horodatage_systemd(&String::from_utf8_lossy(&out.stdout))
}

fn écrit_à(p: &Path) -> Option<u64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    t.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// xdph tourne depuis avant la dernière écriture de `xdph.conf`.
pub fn xdph_à_relire() -> bool {
    crate::portal_screencast::à_relire(
        xdph_démarré(),
        écrit_à(&crate::portal_screencast::chemin_conf()),
    )
}

/// Le relevé de la ligne « Partage d'écran » de doctor.
pub fn état_du_partage() -> crate::portal_screencast::État {
    use crate::portal_screencast as sc;
    let conf = std::fs::read_to_string(sc::chemin_conf()).ok();
    let sélecteur = sc::sélecteur(conf.as_deref());
    let lanceur = match &sélecteur {
        sc::Sélecteur::Hyprdesk(l) => {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(l).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }
        _ => false,
    };
    let xdph = std::process::Command::new(PROGRAMME_XDPH)
        .arg("--version")
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .and_then(|o| sc::version_xdph(&String::from_utf8_lossy(&o.stdout)));
    sc::État {
        xdph,
        sélecteur,
        lanceur,
        à_relire: xdph_à_relire(),
        grim: crate::apptheme::in_path("grim"),
        slurp: crate::apptheme::in_path("slurp"),
    }
}

/// Une passe de xdph : relancé pour lire `xdph.conf`, seulement s'il l'a
/// démarré avant la pose et qu'aucun partage n'est en cours (attendu
/// `attente` au plus ; sinon remis : il lira le fichier à son prochain
/// démarrage, et le démon réessaie au sien).
fn passe_xdph(attente: Duration) {
    let fin = Instant::now() + attente;
    loop {
        if !xdph_à_relire() {
            return;
        }
        if !partage_en_cours() {
            break;
        }
        if Instant::now() >= fin {
            tracing::info!(
                "partage d'écran : xdph relu plus tard (partage ou session en cours) ; il lira xdph.conf à son prochain démarrage"
            );
            return;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    tracing::info!("partage d'écran : xdph relancé pour lire le sélecteur de hyprdesk");
    systemctl_try_restart(UNITÉ_XDPH);
}

/// Pose du sélecteur du partage d'écran (MLG-428), au démarrage du démon :
/// lanceur et bloc de `xdph.conf` ([`crate::portal_screencast::poser`]),
/// puis xdph relancé par le fil des relances s'il doit relire le fichier,
/// sans partage en cours. `socle` : le binaire `hyprdesk-portal`.
pub fn poser_le_sélecteur(socle: &Path) -> Option<String> {
    use crate::portal_screencast as sc;
    if cfg!(test) {
        return None;
    }
    let conf = sc::chemin_conf();
    let message = match sc::poser(&conf, &sc::chemin_lanceur(), socle) {
        Ok(p) => {
            if let Some(v) = &p.autre {
                tracing::info!(
                    "partage d'écran : xdph.conf nomme un autre sélecteur ({v}) : gardé"
                );
            }
            if let Some(c) = &p.copie {
                tracing::info!("partage d'écran : copie de xdph.conf : {}", c.display());
            }
            p.conf.then(|| {
                crate::tr!(
                    "partage d'écran au thème de hyprdesk : sélecteur posé dans {f}",
                    f = conf.display()
                )
                .to_string()
            })
        }
        Err(e) => {
            tracing::warn!("partage d'écran : pose du sélecteur : {e}");
            None
        }
    };
    if xdph_à_relire() {
        XDPH_VOULU.store(true, Ordering::SeqCst);
        lancer_le_fil();
    }
    message
}

/// Une relance de xdph est voulue (sélecteur posé depuis son démarrage).
static XDPH_VOULU: AtomicBool = AtomicBool::new(false);

/// Le démon tient les relances : elles passent par son fil.
static PAR_LE_DÉMON: AtomicBool = AtomicBool::new(false);
/// Une relance du frontend est voulue (préférences changées).
static VOULUE: AtomicBool = AtomicBool::new(false);
/// Le fil des relances tourne.
static FIL: Mutex<bool> = Mutex::new(false);

/// Attente d'une demande en cours dans le fil du démon.
const ATTENTE_DU_DÉMON: Duration = Duration::from_secs(600);
/// Attente d'une commande (`hyprdesk config set`…) : courte, elle bloque.
const ATTENTE_D_UNE_COMMANDE: Duration = Duration::from_secs(5);

/// Le portail doit relire ses préférences : relancé, socle d'abord. Dans le
/// démon, par son fil (sans bloquer) ; dans une commande, sur place, une
/// demande en cours attendue 5 s au plus.
pub fn relancer_le_portail() {
    if cfg!(test) {
        return;
    }
    if PAR_LE_DÉMON.load(Ordering::SeqCst) {
        VOULUE.store(true, Ordering::SeqCst);
        lancer_le_fil();
    } else {
        let _ = passe(true, ATTENTE_D_UNE_COMMANDE);
    }
}

/// Relance sur place, hors du démon (`hyprdesk-portal relancer`, lancé par
/// `packaging/portal/install.sh`, MLG-462) : le socle s'il a été remplacé,
/// puis le frontend, pour qu'il relise les `.portal` et ses préférences.
/// Une demande en cours est attendue 5 s au plus ; faux si elle tient
/// encore : rien n'est relancé, la prochaine connexion s'en charge.
pub fn relancer_maintenant() -> bool {
    passe(true, ATTENTE_D_UNE_COMMANDE)
}

/// Le démon démarre : les relances demandées d'ici là passent par son fil
/// ([`au_démarrage`]), pour que le socle passe avant le frontend.
pub fn différer() {
    PAR_LE_DÉMON.store(true, Ordering::SeqCst);
}

/// Le démon a fini de démarrer : une passe dans son fil — socle remplacé,
/// préférences changées, vue d'avant.
pub fn au_démarrage() {
    if cfg!(test) {
        return;
    }
    différer();
    lancer_le_fil();
}

fn lancer_le_fil() {
    let mut tourne = FIL.lock().unwrap_or_else(|e| e.into_inner());
    if *tourne {
        return;
    }
    *tourne = true;
    let r = std::thread::Builder::new()
        .name("portail-relance".into())
        .spawn(|| {
            loop {
                let voulue = VOULUE.swap(false, Ordering::SeqCst);
                let _ = passe(voulue, ATTENTE_DU_DÉMON);
                if XDPH_VOULU.swap(false, Ordering::SeqCst) {
                    passe_xdph(ATTENTE_DU_DÉMON);
                }
                let mut tourne = FIL.lock().unwrap_or_else(|e| e.into_inner());
                if !VOULUE.load(Ordering::SeqCst) && !XDPH_VOULU.load(Ordering::SeqCst) {
                    *tourne = false;
                    break;
                }
            }
        });
    if let Err(e) = r {
        *tourne = false;
        tracing::warn!("portail : fil de relance : {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal_screenshot::SCREENSHOT;

    #[test]
    fn impressions_comptées() {
        let vivant = |pid: u32| pid == 4242;
        // La copie d'un socle vivant compte ; son aperçu non.
        assert_eq!(impressions(["4242-1", "4242-1-apercu.png"], vivant), 1);
        assert_eq!(impressions(["4242-1", "4242-2"], vivant), 2);
        // Laissée par un socle mort, ou autre chose dans le dossier : rien.
        assert_eq!(impressions(["17-3"], vivant), 0);
        assert_eq!(impressions(["x-1", "4242", "4242-", "4242-a"], vivant), 0);
        assert_eq!(impressions([], vivant), 0);
    }

    #[test]
    fn demandes_comptées() {
        let liste = "/\n/org\n/org/freedesktop\n/org/freedesktop/portal\n/org/freedesktop/portal/desktop\n\
/org/freedesktop/portal/desktop/request\n/org/freedesktop/portal/desktop/request/1_42\n\
/org/freedesktop/portal/desktop/request/1_42/gtk1\n/org/freedesktop/portal/desktop/request/1_7/t\n\
/org/freedesktop/portal/desktop/session\n/org/freedesktop/portal/desktop/session/1_42/s1\n";
        assert_eq!(demandes(liste), 2);
        assert_eq!(demandes(""), 0);
        // Les nœuds intermédiaires et les sessions ne comptent pas.
        assert_eq!(
            demandes(
                "/org/freedesktop/portal/desktop/request/1_42\n/org/freedesktop/portal/desktop/session/1_42/s1"
            ),
            0
        );
        // L'arbre de busctl (indentation) se lit aussi.
        assert_eq!(
            demandes("  └─ /org/freedesktop/portal/desktop/request/1_42/t"),
            0,
            "l'arbre dessiné n'est pas la liste"
        );
        assert_eq!(
            demandes("  /org/freedesktop/portal/desktop/request/1_42/t"),
            1
        );
    }

    #[test]
    fn socle_remplacé() {
        assert_eq!(
            programme_du_lien("/home/u/.local/bin/hyprdesk-portal (deleted)"),
            (PathBuf::from("/home/u/.local/bin/hyprdesk-portal"), true)
        );
        assert_eq!(
            programme_du_lien("/usr/bin/hyprdesk-portal"),
            (PathBuf::from("/usr/bin/hyprdesk-portal"), false)
        );
        // Retiré et remplacé ; autre inode au chemin ; le même ; rien au chemin.
        assert!(périmé(true, Some((1, 2)), Some((1, 3))));
        assert!(périmé(false, Some((1, 2)), Some((1, 3))));
        assert!(!périmé(false, Some((1, 2)), Some((1, 2))));
        assert!(!périmé(true, Some((1, 2)), None));
    }

    #[test]
    fn vue_du_frontend() {
        // Screenshot : la version du frontend suit celle de l'implémentation.
        assert_eq!(vue_attendue(SCREENSHOT, 0), Some(2));
        assert_eq!(vue_attendue(SCREENSHOT, 3), Some(3));
        assert_eq!(vue_attendue(SCREENSHOT, 5), Some(3));
        // GlobalShortcuts (MLG-431) : 1 sans `version` (xdph), 2 au plus.
        let gs = crate::portal_raccourcis::GLOBAL_SHORTCUTS;
        assert_eq!(vue_attendue(gs, 0), Some(1));
        assert_eq!(vue_attendue(gs, 2), Some(2));
        assert_eq!(vue_attendue(gs, 3), Some(2));
        assert_eq!(
            interface_du_frontend(gs),
            Some("org.freedesktop.portal.GlobalShortcuts")
        );
        let raccourcis = Vue {
            iface: gs.into(),
            socle: Some(2),
            répond: true,
            frontend: true,
            vue: Some(1),
            ..Vue::default()
        };
        // Le frontend a lu xdph (ou un socle d'avant) : en retard ; à jour
        // en version 2, sans cibles à comparer.
        assert!(raccourcis.frontend_en_retard());
        assert!(
            !Vue {
                vue: Some(2),
                ..raccourcis.clone()
            }
            .frontend_en_retard()
        );
        // DynamicLauncher (MLG-430) : 1 au frontend ; absente (le frontend
        // a démarré sans implémentation) : en retard.
        let dl = crate::portal_lanceur::DYNAMIC_LAUNCHER;
        assert_eq!(vue_attendue(dl, 1), Some(1));
        assert_eq!(
            interface_du_frontend(dl),
            Some("org.freedesktop.portal.DynamicLauncher")
        );
        let lanceur = Vue {
            iface: dl.into(),
            socle: Some(1),
            répond: true,
            frontend: true,
            vue: Some(1),
            ..Vue::default()
        };
        assert!(!lanceur.frontend_en_retard());
        assert!(
            Vue {
                vue: None,
                ..lanceur.clone()
            }
            .frontend_en_retard()
        );
        // RemoteDesktop (MLG-429) : 2 au frontend, que le socle publie 1 ou
        // 2 ; absente (frontend démarré sans implémentation) : en retard.
        let rd = crate::portal_bureau_distant::REMOTE_DESKTOP;
        assert_eq!(vue_attendue(rd, 1), Some(2));
        assert_eq!(vue_attendue(rd, 2), Some(2));
        assert_eq!(
            interface_du_frontend(rd),
            Some("org.freedesktop.portal.RemoteDesktop")
        );
        let distant = Vue {
            iface: rd.into(),
            socle: Some(2),
            répond: true,
            frontend: true,
            vue: Some(2),
            ..Vue::default()
        };
        assert!(!distant.frontend_en_retard());
        assert!(
            Vue {
                vue: None,
                ..distant.clone()
            }
            .frontend_en_retard()
        );
        // Le relais ScreenCast : le frontend publie sa propre version.
        assert_eq!(vue_attendue(crate::portal_screencast::SCREENCAST, 6), None);
        // Les autres : le frontend ne lit pas leur version.
        assert_eq!(vue_attendue(crate::portal_socle::WALLPAPER, 1), None);
        assert_eq!(interface_du_frontend(crate::portal_socle::INHIBIT), None);
        let bonne = Vue {
            iface: SCREENSHOT.into(),
            socle: Some(3),
            répond: true,
            frontend: true,
            vue: Some(3),
            cibles_socle: Some(15),
            cibles_vues: Some(15),
            ..Vue::default()
        };
        assert!(!bonne.frontend_en_retard());
        // Le cas de MLG-427 : vue en version 2, aucune cible.
        let d_avant = Vue {
            vue: Some(2),
            cibles_vues: Some(0),
            ..bonne.clone()
        };
        assert!(d_avant.frontend_en_retard());
        assert!(
            Vue {
                cibles_vues: Some(0),
                ..bonne.clone()
            }
            .frontend_en_retard()
        );
        // Frontend démarré quand le socle n'avait pas l'interface : il ne la
        // publie pas.
        assert!(
            Vue {
                vue: None,
                cibles_vues: None,
                ..bonne.clone()
            }
            .frontend_en_retard()
        );
        // Frontend arrêté, autre implémentation choisie, interface dont le
        // frontend ne lit pas la version : rien à dire.
        assert!(
            !Vue {
                frontend: false,
                vue: None,
                ..d_avant.clone()
            }
            .frontend_en_retard()
        );
        assert!(
            !Vue {
                iface: crate::portal_socle::WALLPAPER.into(),
                socle: Some(1),
                vue: None,
                ..bonne.clone()
            }
            .frontend_en_retard()
        );
        assert!(
            !Vue {
                répond: false,
                ..d_avant.clone()
            }
            .frontend_en_retard()
        );
    }

    #[test]
    fn lignes_de_doctor() {
        let l = lignes(false, &[]);
        assert_eq!(l.len(), 1);
        assert!(!l[0].0);
        let vues = vec![
            Vue {
                iface: crate::portal_socle::WALLPAPER.into(),
                socle: Some(1),
                répond: true,
                ..Vue::default()
            },
            Vue {
                iface: crate::portal_socle::INHIBIT.into(),
                ancienne: true,
                ..Vue::default()
            },
            Vue {
                iface: crate::portal_socle::BACKGROUND.into(),
                ..Vue::default()
            },
            Vue {
                iface: crate::filedialog::FILECHOOSER.into(),
                socle: Some(4),
                ..Vue::default()
            },
            Vue {
                iface: SCREENSHOT.into(),
                socle: Some(3),
                répond: true,
                frontend: true,
                vue: Some(2),
                cibles_socle: Some(15),
                cibles_vues: Some(0),
                ..Vue::default()
            },
            Vue {
                iface: SCREENSHOT.into(),
                socle: Some(3),
                répond: true,
                frontend: true,
                vue: Some(3),
                cibles_socle: Some(15),
                cibles_vues: Some(15),
                ..Vue::default()
            },
            // GlobalShortcuts (MLG-431) : vue de xdph, puis à jour.
            Vue {
                iface: crate::portal_raccourcis::GLOBAL_SHORTCUTS.into(),
                socle: Some(2),
                répond: true,
                frontend: true,
                vue: Some(1),
                ..Vue::default()
            },
            Vue {
                iface: crate::portal_raccourcis::GLOBAL_SHORTCUTS.into(),
                socle: Some(2),
                répond: true,
                frontend: true,
                vue: Some(2),
                ..Vue::default()
            },
        ];
        let l = lignes(true, &vues);
        assert_eq!(l.len(), 8);
        assert!(l[0].0 && l[0].1.starts_with("Wallpaper"), "{l:?}");
        assert!(!l[1].0 && l[1].1.contains("« Version »"), "{l:?}");
        assert!(!l[2].0 && l[2].1.contains("pas de « version »"), "{l:?}");
        assert!(!l[3].0 && l[3].1.contains("version 4"), "{l:?}");
        assert!(!l[4].0 && l[4].1.contains("version 2"), "{l:?}");
        assert!(l[5].0 && l[5].1.contains("3 vue par le portail"), "{l:?}");
        assert!(
            !l[6].0
                && l[6].1.contains("version 1, le socle sert la 2")
                && !l[6].1.contains("cibles"),
            "{l:?}"
        );
        assert!(l[7].0 && l[7].1.contains("2 vue par le portail"), "{l:?}");
    }

    #[test]
    fn sessions_et_flux_de_xdph() {
        let liste = "/\n/org/freedesktop/portal/desktop\n\
/org/freedesktop/portal/desktop/session\n\
/org/freedesktop/portal/desktop/session/1_42\n\
/org/freedesktop/portal/desktop/session/1_42/brave1\n\
/org/freedesktop/portal/desktop/session/1_43/obs/x\n\
/org/freedesktop/portal/desktop/request/1_42/t1\n";
        // Une session complète ; ni ses parents ni un chemin trop long.
        assert_eq!(sessions(liste), 1);
        assert_eq!(demandes(liste), 1);
        assert_eq!(sessions("/\n/org\n"), 0);
        assert_eq!(
            chemins_de_session(liste),
            vec!["/org/freedesktop/portal/desktop/session/1_42/brave1"]
        );
        // Une session du socle : raccourcis globaux, sauf l'écoute de fin de
        // session (Inhibit à son chemin) ; illisible, comptée.
        let gs = "NAME TYPE SIGNATURE RESULT/VALUE FLAGS\n\
org.freedesktop.DBus.Introspectable interface - - -\n\
org.freedesktop.impl.portal.Session interface - - -\n\
.Close method - - -\n";
        assert!(session_de_raccourcis(Some(gs)));
        let monitor = format!("{gs}org.freedesktop.impl.portal.Inhibit interface - - -\n");
        assert!(!session_de_raccourcis(Some(&monitor)));
        assert!(session_de_raccourcis(None));
        // Relevé de `pw-cli ls Node` : le nœud de xdph compté, les autres non.
        let pw = "\tid 29, type PipeWire:Interface:Node/3\n \t\tnode.name = \"Dummy-Driver\"\n\
\tid 97, type PipeWire:Interface:Node/3\n \t\tmedia.class = \"Video/Source\"\n \t\tnode.name = \"xdg-desktop-portal-hyprland\"\n";
        assert_eq!(flux_xdph(pw), 1);
        assert_eq!(flux_xdph(&pw.replace("hyprland\"", "hyprland-x\"")), 0);
        assert_eq!(flux_xdph(""), 0);
    }

    /// Le relevé de xdph sur le bus (MLG-428) : rien tenu, puis une session
    /// ouverte (un partage), puis une demande (le sélecteur ouvert) ; la
    /// relance attend tant que l'une ou l'autre est là.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn xdph_sur_le_bus() {
        struct Faux;
        #[zbus::interface(name = "org.freedesktop.impl.portal.Session")]
        impl Faux {
            fn close(&self) {}
        }
        // Un nom d'essai : celui de xdph est activable sur le bus de
        // dbus-run-session, et `busctl tree` l'activerait.
        const NOM: &str = "org.exemple.XdphEssai";
        let conn = zbus::Connection::session().await.unwrap();
        // Personne ne tient le nom : rien en cours.
        assert!(
            !tokio::task::spawn_blocking(|| tient_quelque_chose(NOM))
                .await
                .unwrap()
        );
        conn.request_name(NOM).await.unwrap();
        assert!(
            !tokio::task::spawn_blocking(|| tient_quelque_chose(NOM))
                .await
                .unwrap()
        );
        let session = "/org/freedesktop/portal/desktop/session/1_42/brave1";
        conn.object_server().at(session, Faux).await.unwrap();
        assert!(
            tokio::task::spawn_blocking(|| tient_quelque_chose(NOM))
                .await
                .unwrap()
        );
        // Session seule : celle de raccourcis globaux (MLG-431), qui retient
        // la relance ; avec Inhibit à son chemin, une écoute de fin de
        // session, qui ne la retient pas.
        assert_eq!(
            tokio::task::spawn_blocking(|| sessions_de_raccourcis(NOM))
                .await
                .unwrap(),
            1
        );
        struct FauxInhibit;
        #[zbus::interface(name = "org.freedesktop.impl.portal.Inhibit")]
        impl FauxInhibit {
            fn query_end_response(&self) {}
        }
        conn.object_server().at(session, FauxInhibit).await.unwrap();
        assert_eq!(
            tokio::task::spawn_blocking(|| sessions_de_raccourcis(NOM))
                .await
                .unwrap(),
            0
        );
        conn.object_server()
            .remove::<FauxInhibit, _>(session)
            .await
            .unwrap();
        conn.object_server()
            .remove::<Faux, _>(session)
            .await
            .unwrap();
        assert_eq!(
            tokio::task::spawn_blocking(|| sessions_de_raccourcis(NOM))
                .await
                .unwrap(),
            0
        );
        assert!(
            !tokio::task::spawn_blocking(|| tient_quelque_chose(NOM))
                .await
                .unwrap()
        );
        let demande = "/org/freedesktop/portal/desktop/request/1_42/t1";
        conn.object_server().at(demande, Faux).await.unwrap();
        assert!(
            tokio::task::spawn_blocking(|| tient_quelque_chose(NOM))
                .await
                .unwrap()
        );
        conn.object_server()
            .remove::<Faux, _>(demande)
            .await
            .unwrap();
        assert!(
            !tokio::task::spawn_blocking(|| tient_quelque_chose(NOM))
                .await
                .unwrap()
        );
        conn.release_name(NOM).await.unwrap();
    }
}
