//! Mise en place de l'écran de connexion (MLG-42, MLG-43) : greetd avec
//! `hyprdesk greeter` à la place du gestionnaire de connexion en service
//! (GDM, SDDM, LightDM…).
//!
//! Lecture sans droits (`status`) pour Réglages → Écran de connexion. Les
//! gestes système (`packages`, `install`, `enable`, `restore`) et ce qu'ils
//! écrivent sont dans `hyprdesk_helper::greeter` (MLG-507) : hyprdesk les
//! demande par `pkexec hyprdesk-helper greeter <action>`, après avoir
//! préparé, avec les droits de l'utilisateur, le profil et le JPEG du fond
//! (`stage_profile`) ; aucune image n'est décodée en root. Sans helper root
//! qui connaisse `greeter`, ancien chemin : `pkexec <hyprdesk de root>
//! greeter setup <action>`. Seul un hyprdesk installé en root est lancé ainsi
//! (`/usr/bin/hyprdesk` du paquet, sinon `/usr/local/bin/hyprdesk` posé en
//! root par `scripts/install.sh --from-source`) : jamais celui de
//! `~/.local/bin` (MLG-152). `hyprdesk greeter setup <action>` en root (les
//! scripts) fait le même travail que le helper.

use std::path::{Path, PathBuf};
use std::process::Command;

pub use hyprdesk_helper::greeter::*;
use hyprdesk_helper::{Verb, client};

/// Règle d'écran de la session, pour le profil.
pub fn monitor_rule(s: &crate::screens::Screen) -> MonitorRule {
    MonitorRule {
        name: s.name.clone(),
        enabled: s.enabled,
        width: s.width,
        height: s.height,
        refresh: s.refresh,
        x: s.x,
        y: s.y,
        scale: s.scale,
        transform: s.transform,
    }
}

/// Thème de l'écran (thème par défaut si le profil n'en a pas).
pub fn theme_of(p: &Profile) -> crate::config::Theme {
    let mut t = crate::config::Theme::default();
    if p.bg[3] != 0 {
        let c = |v: [u8; 4]| crate::config::Rgba(v[0], v[1], v[2], v[3]);
        t.name = p.theme.clone();
        t.fg = c(p.fg);
        t.bg = c(p.bg);
        t.accent = c(p.accent);
    }
    t
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// Gestionnaire de connexion qui part au démarrage, au nom que l'hôte lui
    /// donne (« gdm.service », « gdm »), s'il y en a.
    pub dm: Option<String>,
    /// Il tourne en ce moment (sinon : au prochain démarrage).
    pub dm_active: bool,
    pub greetd: bool,
    pub cage: bool,
    /// Utilisateur système `greeter` (créé par le paquet greetd).
    pub greeter_user: bool,
    /// hyprdesk lisible par greetd (/usr/bin ou /usr/local/bin).
    pub binary: Option<String>,
    /// La copie de /usr/local/bin est plus ancienne que le hyprdesk lancé.
    pub binary_stale: bool,
    /// `default_session.command` de /etc/greetd/config.toml.
    pub command: Option<String>,
    /// La commande lance `hyprdesk greeter`.
    pub ours: bool,
    /// Gestionnaire d'avant la bascule.
    pub previous: Option<String>,
    /// Profil installé dans /etc/greetd.
    pub profile: Option<Profile>,
    /// Lignes PAM de hyprdesk présentes dans /etc/pam.d/greetd.
    pub pam_fingerprint: bool,
    pub pam_mymfa: bool,
    /// Module pam_mymfa.so installé (client Linux de myMFA).
    pub mymfa_module: bool,
    /// gnome-keyring : ligne posée, module installé.
    pub pam_keyring: bool,
    pub keyring_module: bool,
    /// Hyprland disponible pour porter l'écran (sinon Kinesis, sinon cage).
    pub hyprland: bool,
    pub kinesis: bool,
    /// ffmpeg présent : les fonds vidéo de l'écran jouent (sinon le fond
    /// livré s'affiche).
    pub ffmpeg: bool,
    /// mpv présent : les fonds vidéo sont portés par mpv en GPU (rendu
    /// vsyncé), à la place du décodage trame par trame.
    pub mpv: bool,
    /// gnome-keyring sert encore dans la session (pas remplacé par myMFA).
    pub gnome_keyring: bool,
    pub fprintd: bool,
    pub loaded: bool,
}

impl Status {
    /// Tout est en place pour basculer sur greetd sans risque.
    pub fn ready(&self) -> bool {
        self.greetd
            && (self.hyprland || self.kinesis || self.cage)
            && self.greeter_user
            && self.binary.is_some()
            && self.ours
    }

    /// greetd tient (ou tiendra) l'écran de connexion.
    pub fn on_greetd(&self) -> bool {
        self.dm
            .as_deref()
            .is_some_and(|d| hyprdesk_hote::nom_court(d) == hyprdesk_hote::GREETD)
    }
}

/// Nom lisible d'un gestionnaire de connexion.
pub fn dm_label(unit: &str) -> String {
    match hyprdesk_hote::nom_court(unit) {
        "gdm" | "gdm3" => "GDM".into(),
        "sddm" => "SDDM".into(),
        "lightdm" => "LightDM".into(),
        "lxdm" => "LXDM".into(),
        "ly" => "Ly".into(),
        "greetd" => "greetd".into(),
        CONSOLE => crate::i18n::tr("la connexion en console").into(),
        other => other.to_string(),
    }
}

fn is_active(dm: &str) -> bool {
    hyprdesk_hote::hote()
        .connexion()
        .is_some_and(|c| c.actif(dm).réussit())
}

/// hyprdesk lancé, en suivant les liens.
fn current_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// La copie système est plus ancienne que `exe` (taille différente, ou
/// fichier lancé modifié après la copie).
fn stale(system: &Path, exe: &Path) -> bool {
    let (Ok(s), Ok(e)) = (std::fs::metadata(system), std::fs::metadata(exe)) else {
        return false;
    };
    if s.len() != e.len() {
        return true;
    }
    matches!((s.modified(), e.modified()), (Ok(a), Ok(b)) if b > a)
}

pub fn status() -> Status {
    let dm = display_manager();
    let exe = current_exe();
    // Seul un hyprdesk installé en root compte (voir `root_bin`).
    let binary = root_bin().ok().map(str::to_string);
    let binary_stale = binary.as_deref() == Some(SYSTEM_BIN)
        && exe
            .as_deref()
            .is_some_and(|e| e != Path::new(SYSTEM_BIN) && stale(Path::new(SYSTEM_BIN), e));
    let (command, _) = parse_config(&std::fs::read_to_string(CONFIG).unwrap_or_default());
    let (pam_fingerprint, pam_mymfa, pam_keyring) =
        pam_state(&std::fs::read_to_string(PAM).unwrap_or_default());
    Status {
        dm_active: dm.as_deref().is_some_and(is_active),
        dm,
        greetd: crate::doctor::has("greetd"),
        cage: crate::doctor::has("cage"),
        greeter_user: greeter_account().is_some(),
        binary,
        binary_stale,
        ours: command.as_deref().is_some_and(is_ours),
        command,
        previous: std::fs::read_to_string(PREVIOUS)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        profile: Profile::installed(),
        pam_fingerprint,
        pam_mymfa,
        pam_keyring,
        mymfa_module: mymfa_module(),
        keyring_module: keyring_module(),
        hyprland: matches!(compositor(), Some(Compositor::Hyprland(_))),
        kinesis: matches!(compositor(), Some(Compositor::Kinesis(_))),
        ffmpeg: crate::doctor::has("ffmpeg"),
        mpv: crate::doctor::has("mpv"),
        gnome_keyring: crate::mymfa::gnome_keyring_in_use(),
        fprintd: crate::doctor::has("fprintd"),
        loaded: true,
    }
}

/// Arguments de `pkexec` pour une action (`hyprdesk greeter setup <action>`) :
/// ancien chemin, sans helper.
pub fn pkexec_argv(action: &str, extra: &[String]) -> Result<Vec<String>, String> {
    let mut v = vec![
        "pkexec".into(),
        root_bin()?.into(),
        "greeter".into(),
        "setup".into(),
        action.into(),
    ];
    v.extend(extra.iter().cloned());
    Ok(v)
}

/// Profil à installer, écrit pour root dans le dossier d'exécution de
/// l'utilisateur (vérifié, jamais `/tmp`), avec le JPEG de chaque image de
/// fond, préparé ici avec les droits de l'utilisateur (champs `wallpaper` du
/// profil préparé) ; une vidéo est vérifiée (ffprobe). Renvoie son chemin.
pub fn stage_profile(p: &Profile) -> Result<String, String> {
    let dir = crate::policy::runtime_dir()?.join("hyprdesk");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut p = p.clone();
    for vertical in [false, true] {
        let src = if vertical {
            p.wallpaper_vertical_source.clone()
        } else {
            p.wallpaper_source.clone()
        };
        let jpeg = dir.join(if vertical {
            "greeter-fond-vertical.jpg"
        } else {
            "greeter-fond.jpg"
        });
        let _ = std::fs::remove_file(&jpeg);
        let staged = if src.is_empty() || !Path::new(&src).is_file() {
            // Pas de fond, ou source retirée : la copie installée reste.
            String::new()
        } else if crate::video::is_video(Path::new(&src)) {
            probe_video(&src)?;
            String::new()
        } else {
            let data = std::fs::read(&src).map_err(|e| format!("{src} : {e}"))?;
            crate::policy::write_private(&jpeg, &wallpaper_jpeg(&src, &data)?)
                .map_err(|e| e.to_string())?;
            jpeg.to_string_lossy().into_owned()
        };
        if vertical {
            p.wallpaper_vertical = staged;
        } else {
            p.wallpaper = staged;
        }
    }
    let path = dir.join("greeter-profile.json");
    let body = serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?;
    crate::policy::write_private(&path, body.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// Verbe du helper pour une action de Réglages → Écran de connexion.
fn verb(action: &str, extra: &[String]) -> Option<Verb> {
    Some(match action {
        "packages" => Verb::GreeterPackages,
        "install" => Verb::GreeterInstall {
            profile: extra.first().cloned(),
        },
        "enable" => Verb::GreeterEnable,
        "restore" => Verb::GreeterRestore,
        _ => return None,
    })
}

/// Lance l'action en root (bloquant) : par le helper, sinon par le hyprdesk
/// de root (ancien chemin) ; `Err` : le message à montrer.
pub fn run_privileged(action: &str, extra: &[String]) -> Result<(), String> {
    match verb(action, extra) {
        Some(v) => client::run_or(&v, || run_privileged_legacy(action, extra))
            .map_err(|e| e.trim_start_matches("hyprdesk-helper : ").to_string()),
        None => run_privileged_legacy(action, extra),
    }
}

/// Ancien chemin de [`run_privileged`] : `pkexec <hyprdesk de root> greeter setup …`.
fn run_privileged_legacy(action: &str, extra: &[String]) -> Result<(), String> {
    let argv = pkexec_argv(action, extra)?;
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    // pkexec : authentification refusée ou fenêtre fermée (126, 127).
    Err(crate::polkit::pkexec_failure(
        &crate::tr!("Écran de connexion ({a})", a = action),
        out.status.code(),
        &String::from_utf8_lossy(&out.stderr),
    ))
}

/// JPEG du fond de l'écran : image décodée (seuls les formats connus
/// passent), réduite à 3840 × 2160 au plus. Avec les droits de
/// l'utilisateur : le helper ne fait que la copier.
pub fn wallpaper_jpeg(src: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    let img = ::image::load_from_memory(data).map_err(|e| format!("{src} : {e}"))?;
    let img = if img.width() > 3840 || img.height() > 2160 {
        img.resize(3840, 2160, ::image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Vec::new();
    ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&img.to_rgb8())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Vidéo lisible ? ffprobe s'il est là (sinon : le greeter fera le tri).
fn probe_video(src: &str) -> Result<(), String> {
    if !crate::launch::executable("ffprobe") {
        return Ok(());
    }
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
            src,
        ])
        .output()
        .map_err(|e| format!("{src} : {e}"))?;
    let ok = out.status.success()
        && String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == "video");
    if ok {
        Ok(())
    } else {
        Err(crate::tr!("{src} : vidéo illisible (ffprobe)", src = src))
    }
}

/// Profil de l'écran de connexion d'après la session, comme Réglages →
/// Écran de connexion : clavier (inputs.lua), thème, écrans, langue.
pub fn session_profile(config_path: &Path) -> Profile {
    let cfg = crate::theme::effective(config_path).unwrap_or_default();
    let th = &cfg.general.theme;
    let c = |v: crate::config::Rgba| [v.0, v.1, v.2, v.3];
    let i = crate::inputs::read();
    let monitors: Vec<MonitorRule> = crate::screens::detect()
        .map(|l| l.iter().map(monitor_rule).collect())
        .unwrap_or_default();
    Profile {
        layout: i.kb_layout,
        variant: i.kb_variant,
        options: i.kb_options,
        theme: th.name.clone(),
        fg: c(th.fg),
        bg: c(th.bg),
        accent: c(th.accent),
        lang: std::env::var("LANG").unwrap_or_default(),
        monitors,
        gnome_keyring: status().gnome_keyring,
        text_scale: (cfg.general.text_scale != 1.0).then_some(cfg.general.text_scale),
        reduced_motion: cfg.general.reduced_motion,
        ..Default::default()
    }
}

/// `hyprdesk greeter setup <action> [arg]` (en root, sauf `profile`).
pub fn cli(action: Option<&str>, arg: Option<&str>) -> Result<(), String> {
    match action {
        // En utilisateur : le profil de la session, écrit pour `install`.
        Some("profile") => {
            let p = session_profile(&crate::config::default_path());
            let json = serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?;
            return match arg {
                Some(path) => std::fs::write(path, json).map_err(|e| format!("{path} : {e}")),
                None => {
                    println!("{json}");
                    Ok(())
                }
            };
        }
        Some("packages" | "install" | "enable" | "restore") => {}
        Some("status") | None => {
            let s = status();
            println!(
                "{}",
                crate::tr!(
                    "gestionnaire : {dm}\ngreetd : {g}\ncage : {c}\nutilisateur greeter : {u}\n\
                     hyprdesk système : {b}\ncommande : {cmd}",
                    dm = s.dm.as_deref().unwrap_or("—"),
                    g = s.greetd,
                    c = s.cage,
                    u = s.greeter_user,
                    b = s.binary.as_deref().unwrap_or("—"),
                    cmd = s.command.as_deref().unwrap_or("—")
                )
            );
            return Ok(());
        }
        Some(other) => {
            return Err(crate::tr!(
                "action inconnue : {a} (profile, packages, install, enable, restore, status)",
                a = other
            ));
        }
    }
    if !hyprdesk_helper::is_root() {
        return Err(crate::i18n::tr(
            "à lancer en root (pkexec ou sudo) : l'action touche /etc et les services de la machine.",
        )
        .to_string());
    }
    // Même travail que le helper (`hyprdesk_helper::greeter`).
    match action {
        Some("packages") => packages(),
        Some("install") => install(arg, &staged_jpeg),
        Some("enable") => enable(),
        _ => restore(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profil_et_theme() {
        assert_eq!(
            theme_of(&Profile::default()),
            crate::config::Theme::default()
        );
        let p = Profile {
            theme: "Nuit".into(),
            bg: [1, 2, 3, 255],
            ..Default::default()
        };
        assert_eq!(theme_of(&p).bg, crate::config::Rgba(1, 2, 3, 255));
        assert_eq!(theme_of(&p).name, "Nuit");
        // Profil sans couleurs : le thème par défaut, nom compris.
        let q: Profile = serde_json::from_str(r#"{"theme":"Ardoise"}"#).unwrap();
        assert_eq!(theme_of(&q), crate::config::Theme::default());
    }

    #[test]
    fn noms_des_gestionnaires() {
        assert_eq!(dm_label("gdm.service"), "GDM");
        assert_eq!(dm_label("sddm.service"), "SDDM");
        assert_eq!(dm_label("autre.service"), "autre");
    }

    #[test]
    fn pret_seulement_complet() {
        let mut s = Status {
            greetd: true,
            cage: true,
            greeter_user: true,
            binary: Some(SYSTEM_BIN.into()),
            ours: true,
            ..Default::default()
        };
        assert!(s.ready());
        s.ours = false;
        assert!(!s.ready());
    }

    /// Le fond préparé pour le helper est un JPEG, réduit au besoin.
    #[test]
    fn fond_prepare_en_jpeg() {
        let mut png = Vec::new();
        ::image::DynamicImage::new_rgb8(8, 4)
            .write_to(
                &mut std::io::Cursor::new(&mut png),
                ::image::ImageFormat::Png,
            )
            .unwrap();
        let j = wallpaper_jpeg("x.png", &png).unwrap();
        assert!(is_jpeg(&j));
        assert!(wallpaper_jpeg("x.png", b"pas une image").is_err());
    }

    #[test]
    fn actions_vers_le_helper() {
        assert_eq!(
            verb("install", &["/run/user/1000/hyprdesk/p.json".into()]),
            Some(Verb::GreeterInstall {
                profile: Some("/run/user/1000/hyprdesk/p.json".into())
            })
        );
        assert_eq!(verb("restore", &[]), Some(Verb::GreeterRestore));
        assert_eq!(verb("status", &[]), None);
    }
}
