//! GPU NVIDIA réservé aux VM (vfio-pci) : bascule à chaud vers `nvidia` et
//! retour, sans redémarrer (MLG-162, widget « gpu » de la barre).
//!
//! L'état se lit dans sysfs et /proc, sans lancer de processus : le widget le
//! relit souvent. Seuls comptent les GPU NVIDIA d'une machine de passthrough
//! (sur vfio-pci, ou réservés à vfio au démarrage, ou gardés sur nvidia par
//! hyprdesk) ; une carte NVIDIA qui affiche le bureau hors passthrough n'est
//! jamais proposée.
//!
//! Trois cibles :
//! - `vfio` : la carte est réservée aux VM (vfio-pci).
//! - `nvidia` : calcul seul. `nvidia_drm` reste déchargé : aucune carte DRM
//!   n'apparaît, Hyprland n'ouvre pas le GPU et ne retient pas le pilote, donc
//!   le retour à vfio-pci se fait à chaud. CUDA, NVENC, nvidia-smi et les
//!   conteneurs marchent ; pas les écrans branchés sur la carte.
//! - `display` : `nvidia` plus `nvidia_drm` (modeset, sans fbdev) : les écrans
//!   branchés sur la carte s'allument, Hyprland les prend à chaud. Hyprland
//!   tient alors la carte : en sortir (vers `vfio` ou `nvidia`) n'aboutit
//!   qu'hors session, d'où le choix « au prochain démarrage » seul (`next`).
//!
//! Choix qui protègent la session en cours (repris de `gpu-switch`) :
//! - La fonction audio de la carte reste sur vfio-pci.
//! - `nvidia` est libéré par `rmmod`, jamais en détachant le pilote dans
//!   sysfs : `rmmod` échoue proprement si le pilote sert, le détachement peut
//!   bloquer dans le noyau.
//!
//! Prochains démarrages : à chaque bascule, l'utilisateur choisit « cette
//! session » (le démarrage reste tel quel), « aussi au démarrage », ou
//! « au prochain démarrage » sans rien basculer maintenant. Le choix
//! est gardé dans `/etc/hyprdesk/gpu-boot` et appliqué tôt par le service
//! système `hyprdesk-gpu` (systemd ou OpenRC), avant le gestionnaire de connexion ; la
//! ligne de démarrage (`vfio-pci.ids`) n'est jamais modifiée. Revenir au
//! pilote d'origine efface le choix (et le service, s'il ne sert plus).
//!
//!
//! La lecture de l'état et toute la partie root sont dans le helper
//! (`hyprdesk_helper::gpu`, MLG-507) : hyprdesk demande la bascule par
//! `pkexec hyprdesk-helper gpu apply …`, et le service du démarrage lance
//! `hyprdesk-helper gpu boot`. Sans helper root qui connaisse `gpu`, l'ancien
//! chemin reste : `pkexec <hyprdesk de root> gpu apply …`, jamais le hyprdesk
//! de l'utilisateur (`greeter_setup::root_bin`).

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Mutex;

pub use hyprdesk_helper::gpu::{Gpu, Persist, Target, list};
use hyprdesk_helper::{Family, Verb, client};

const NO_ROOT_BIN: &str = "aucun hyprdesk root ne sait encore basculer le GPU (/usr/bin/hyprdesk est antérieur) : mettre à jour le paquet, ou poser ce build en root (sudo install -m755 target/release/kinesis_desktop /usr/local/bin/hyprdesk)";

/// hyprdesk root qui sait basculer le GPU : le premier des binaires root
/// (paquet, puis compilation) qui connaît `gpu`. Sondé une fois par binaire
/// et par date de modification (le widget le consulte à chaque rendu).
pub fn switch_bin() -> Option<&'static str> {
    type Probe = Vec<(&'static str, std::time::SystemTime, bool)>;
    static CACHE: Mutex<Probe> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    crate::greeter_setup::root_bins().into_iter().find(|bin| {
        let Ok(mtime) = std::fs::metadata(bin).and_then(|m| m.modified()) else {
            return false;
        };
        if let Some((_, _, ok)) = cache.iter().find(|(b, t, _)| b == bin && *t == mtime) {
            return *ok;
        }
        let ok = Command::new(bin)
            .args(["gpu", "status"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        cache.retain(|(b, _, _)| b != bin);
        cache.push((bin, mtime, ok));
        ok
    })
}

/// Marqueur « bascule en cours » (dossier d'exécution de l'utilisateur).
fn busy_path() -> Option<PathBuf> {
    crate::policy::runtime_dir()
        .ok()
        .map(|d| d.join("hyprdesk-gpu-busy"))
}

/// Une bascule lancée par `hyprdesk gpu` est-elle en cours ?
pub fn busy() -> bool {
    let Some(p) = busy_path() else { return false };
    let pid = std::fs::read_to_string(&p).unwrap_or_default();
    let pid = pid.trim();
    !pid.is_empty() && Path::new("/proc").join(pid).exists()
}

/// Une bascule est possible : un helper root qui connaît `gpu`, sinon un
/// hyprdesk root qui la sait (ancien chemin).
pub fn can_switch() -> bool {
    client::helper_for(Family::Gpu).is_some() || switch_bin().is_some()
}

/// Ancien chemin : `pkexec <hyprdesk de root> gpu apply …`.
fn apply_legacy(target: Target, address: &str, persist: Persist) -> Result<(), String> {
    // Un hyprdesk root plus ancien ne connaît pas `gpu` : le dire avant de
    // demander le mot de passe pour rien.
    let bin = switch_bin().ok_or_else(|| crate::i18n::tr(NO_ROOT_BIN).to_string())?;
    let out = Command::new("pkexec")
        .args([bin, "gpu", "apply", target.as_str(), address])
        .arg(persist.as_str())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(crate::polkit::pkexec_failure(
            crate::i18n::tr("Changement de pilote graphique"),
            out.status.code(),
            err.trim().trim_start_matches("hyprdesk gpu : "),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------- utilisateur

fn notify(ok: bool, msg: &str) {
    // Envoi direct (la commande se termine aussitôt) : 1 info, 0 avertissement.
    let _ = hyprpanel_core::ipc::notify(u8::from(ok), if ok { 5000 } else { 10000 }, "0", msg);
}

/// `hyprdesk gpu <nvidia|display|vfio|toggle> [--boot | --next-boot] [--device ADRESSE]` :
/// bascule par le helper root (pkexec), notification du résultat.
fn request(target: &str, persist: Persist, device: Option<&str>) -> Result<String, String> {
    let gpus = list();
    let gpu = match device {
        Some(a) => gpus
            .iter()
            .find(|g| g.address == a || g.address.ends_with(a)),
        None if gpus.len() > 1 => {
            return Err(
                crate::i18n::tr("plusieurs GPU basculables : préciser --device <adresse>")
                    .to_string(),
            );
        }
        None => gpus.first(),
    }
    .ok_or_else(|| crate::i18n::tr("aucun GPU NVIDIA basculable").to_string())?;
    let target = match target {
        "toggle" => match gpu.current() {
            Some(Target::Vfio) => Target::Nvidia,
            _ => Target::Vfio,
        },
        t => Target::parse(t).ok_or_else(|| crate::tr!("cible inconnue : {t}", t = t))?,
    };
    if target != Target::Vfio && !gpu.nvidia_module {
        return Err(crate::i18n::tr("pilote nvidia absent pour ce noyau").to_string());
    }
    let marker = busy_path();
    if let Some(p) = &marker {
        let _ = std::fs::write(p, std::process::id().to_string());
    }
    let res = client::run_or(
        &Verb::GpuApply {
            target,
            address: gpu.address.clone(),
            persist,
        },
        || apply_legacy(target, &gpu.address, persist),
    );
    if let Some(p) = &marker {
        let _ = std::fs::remove_file(p);
    }
    res.map_err(|e| e.trim_start_matches("hyprdesk-helper : ").to_string())?;
    Ok(match persist {
        Persist::Boot => crate::tr!(
            "{n} : pilote {d}, aussi aux prochains démarrages",
            n = gpu.name,
            d = target.label()
        ),
        Persist::Session => crate::tr!(
            "{n} : pilote {d} jusqu'au prochain démarrage (démarrage : {b})",
            n = gpu.name,
            d = target.label(),
            b = gpu.boot().label()
        ),
        Persist::Next => crate::tr!(
            "{n} : pilote {d} aux prochains démarrages, rien ne change maintenant",
            n = gpu.name,
            d = target.label()
        ),
    })
}

fn status() {
    let gpus = list();
    if gpus.is_empty() {
        println!("{}", crate::i18n::tr("aucun GPU NVIDIA basculable"));
    }
    for g in gpus {
        println!(
            "{}  {}  {}  {}",
            g.address,
            g.name,
            g.state(),
            crate::tr!(
                "démarrage : {b}{s}",
                b = g.boot().label(),
                s = if g.boot_saved.is_some() {
                    crate::i18n::tr(" (choix hyprdesk)")
                } else {
                    ""
                }
            )
        );
    }
}

/// `hyprdesk gpu …`
pub fn cli(args: &[String]) -> ExitCode {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let res = match a.as_slice() {
        [] | ["status"] => {
            status();
            return ExitCode::SUCCESS;
        }
        ["apply", t, address, persist] => match (Target::parse(t), Persist::parse(persist)) {
            // Un hyprdesk root d'avant le helper (ancien chemin).
            (Some(t), Some(p)) => hyprdesk_helper::gpu::apply(t, address, p),
            (None, _) => Err(crate::tr!("cible inconnue : {t}", t = t)),
            (_, None) => Err(crate::tr!("cible inconnue : {t}", t = persist)),
        },
        // Service écrit par un hyprdesk d'avant le helper
        // (ExecStart=… hyprdesk gpu boot) : même travail.
        ["boot"] => hyprdesk_helper::gpu::boot(),
        [t @ ("nvidia" | "display" | "vfio" | "toggle"), rest @ ..] => {
            let persist = if rest.contains(&"--next-boot") {
                Persist::Next
            } else if rest.contains(&"--boot") {
                Persist::Boot
            } else {
                Persist::Session
            };
            let device = rest
                .iter()
                .position(|x| *x == "--device")
                .and_then(|i| rest.get(i + 1).copied());
            match request(t, persist, device) {
                Ok(msg) => {
                    notify(true, &msg);
                    println!("{msg}");
                    return ExitCode::SUCCESS;
                }
                Err(e) => {
                    notify(false, &crate::tr!("Bascule du GPU refusée : {e}", e = e));
                    Err(e)
                }
            }
        }
        _ => {
            eprintln!(
                "{}",
                crate::i18n::tr(
                    "usage : hyprdesk gpu [status | nvidia | display | vfio | toggle] [--boot | --next-boot] [--device <adresse>]"
                )
            );
            return ExitCode::from(2);
        }
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", crate::tr!("hyprdesk gpu : {e}", e = e));
            ExitCode::FAILURE
        }
    }
}
