//! Écran de connexion (MLG-42, MLG-43) : greetd avec `hyprdesk greeter` à la
//! place du gestionnaire de connexion en service. Partie commune à hyprdesk
//! (lecture, Réglages → Écran de connexion) et au helper root, qui fait les
//! gestes système (MLG-507) :
//!
//! - `greeter packages` : installe greetd et cage (pacman, apt, dnf, zypper) ;
//! - `greeter install [profil.json]` : fait lancer le hyprdesk de root par
//!   greetd, installe le profil et les fonds, écrit `/etc/greetd/config.toml`
//!   (l'ancien, d'un autre outil, gardé une fois en `.bak`), les lignes PAM de
//!   hyprdesk dans `/etc/pam.d/greetd` et le dossier d'état du greeter ;
//! - `greeter enable` : désactive le gestionnaire en service, active greetd
//!   (au prochain démarrage) ; refusé tant qu'il manque une pièce ;
//! - `greeter restore` : revient au gestionnaire d'avant, activé avant que
//!   greetd soit coupé, et seulement s'il est installé.
//!
//! Les fichiers de l'utilisateur (profil préparé, fonds) sont lus avec ses
//! droits (`PKEXEC_UID`, `SUDO_UID`), jamais avec ceux de root ; aucune
//! image n'est décodée en root : hyprdesk prépare le JPEG du fond, le helper
//! le copie après en avoir vérifié l'en-tête. Les fichiers de `/etc` sont
//! réécrits d'un coup (temporaire, fsync, renommage).

use crate::trust::root_owned;
use hyprdesk_hote::{COURANTS, Commande, Connexion, GREETD, hote_de_la_machine, nom_court};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use hyprdesk_compositeur::bureau::{self, Bureau, bureau};

pub const CONFIG: &str = "/etc/greetd/config.toml";
/// Profil de l'écran (lisible par l'utilisateur `greeter`).
pub const PROFILE: &str = "/etc/greetd/hyprdesk.json";
pub const PAM: &str = "/etc/pam.d/greetd";
/// Fond de l'écran, copié (et réduit) depuis la bibliothèque de l'utilisateur.
pub const WALLPAPER: &str = "/etc/greetd/hyprdesk-fond.jpg";
/// Fond vidéo (MP4, WebM…), copié tel quel : joué en boucle par le greeter.
pub const WALLPAPER_VIDEO: &str = "/etc/greetd/hyprdesk-fond.mp4";
/// Fond pour un écran de connexion vertical (écran pivoté).
pub const WALLPAPER_VERTICAL: &str = "/etc/greetd/hyprdesk-fond-vertical.jpg";
/// Fond vidéo pour un écran de connexion vertical.
pub const WALLPAPER_VIDEO_VERTICAL: &str = "/etc/greetd/hyprdesk-fond-vertical.mp4";
/// Configuration du Hyprland réduit qui porte l'écran de connexion.
pub const HYPRLAND_CONFIG: &str = "/etc/greetd/hyprdesk-hyprland.lua";
/// Dossiers où Kinesis et son `hyprctl` sont posés en root : le paquet
/// kinesis_desktop, ou son propre installateur. Il lit la même configuration
/// que le Hyprland réduit.
const KINESIS: [&str; 2] = [bureau::DOSSIER, "/usr/lib/kinesis"];
/// Dossier d'état du greeter (à l'utilisateur `greeter`) : dernier
/// utilisateur et dernière session.
pub const STATE_DIR: &str = "/var/lib/hyprdesk-greeter";
/// hyprdesk posé en root par `scripts/install.sh --from-source` (sans paquet).
pub const SYSTEM_BIN: &str = "/usr/local/bin/hyprdesk";
/// Binaire installé par le paquet (nfpm), lisible par tous.
pub const PACKAGED_BIN: &str = "/usr/bin/hyprdesk";
/// Celui du paquet kinesis_desktop.
pub const KINESIS_BIN: &str = "/usr/lib/kinesis_desktop/kinesis_desktop";
/// Gestionnaire de connexion d'avant la bascule (`restore` y revient).
pub const PREVIOUS: &str = "/etc/greetd/hyprdesk-precedent";
/// Ce que [`PREVIOUS`] garde quand il n'y en avait pas : connexion en console.
pub const CONSOLE: &str = "console";
/// Repère de l'en-tête du fichier écrit par hyprdesk.
pub const HEADER: &str = "# Écrit par hyprdesk (Réglages → Écran de connexion).";
/// Repère des lignes PAM de hyprdesk : la ligne qui le suit est à lui.
pub const PAM_MARK: &str = "# hyprdesk (Réglages → Écran de connexion) :";
/// Module PAM du trousseau myMFA (client Linux, ticket MFA LIN-03).
pub const MYMFA_PAM: [&str; 7] = [
    "/usr/lib/security/pam_mymfa.so",
    "/lib/security/pam_mymfa.so",
    "/usr/lib64/security/pam_mymfa.so",
    // Debian, Ubuntu (multiarch).
    "/usr/lib/x86_64-linux-gnu/security/pam_mymfa.so",
    "/lib/x86_64-linux-gnu/security/pam_mymfa.so",
    "/usr/lib/aarch64-linux-gnu/security/pam_mymfa.so",
    "/lib/aarch64-linux-gnu/security/pam_mymfa.so",
];
/// KGreeter, l'écran de connexion, posé à côté du bureau.
pub const GREETER_BIN: &str = bureau::KGREETER;
/// Extensions de vidéo acceptées comme fond (celles des fonds de hyprdesk).
pub const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "m4v", "mkv", "webm", "mov", "avi"];
/// Tailles lues au plus chez l'utilisateur.
pub const PROFILE_MAX: u64 = 1 << 20;
pub const IMAGE_MAX: u64 = 64 << 20;
pub const VIDEO_MAX: u64 = 1 << 30;

/// Le fichier est une vidéo (d'après son extension).
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Profil de l'écran de connexion, repris des réglages de l'utilisateur.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Disposition xkb (« fr », « fr,us »), variante, options.
    pub layout: String,
    pub variant: String,
    pub options: String,
    /// Nom du thème et ses couleurs (RGBA).
    pub theme: String,
    pub fg: [u8; 4],
    pub bg: [u8; 4],
    pub accent: [u8; 4],
    /// Empreinte digitale à la connexion (pam_fprintd).
    pub fingerprint: bool,
    /// Image ou vidéo choisie par l'utilisateur (son chemin, souvent dans
    /// son dossier, que l'utilisateur greeter ne lit pas).
    pub wallpaper_source: String,
    /// Sa copie lisible par le greeter (posée par `install`), vide : aucun
    /// fond. Image (jpg) ou vidéo (mp4), d'après la source.
    pub wallpaper: String,
    /// Même chose pour un écran de connexion vertical.
    pub wallpaper_vertical_source: String,
    pub wallpaper_vertical: String,
    /// Emplacement du formulaire : 0 (haut-gauche) … 8 (bas-droite), rangée
    /// par rangée ; absent : bas-droite (comme depuis le début).
    pub anchor: Option<u8>,
    /// Langue de l'écran (LANG de la session, « fr_FR.UTF-8 »).
    pub lang: String,
    /// Disposition des écrans de la session, reprise telle quelle.
    pub monitors: Vec<MonitorRule>,
    /// Écran qui porte la connexion (les autres restent noirs) ; vide : le
    /// premier.
    pub login_monitor: String,
    /// gnome-keyring sert encore (pas remplacé par myMFA) : déverrouillé à
    /// la connexion.
    pub gnome_keyring: bool,
    /// Échelle du texte de l'interface de la session (`general.text_scale`) ;
    /// absent : 1, telle quelle (HIG ACC-06).
    pub text_scale: Option<f32>,
    /// Mouvement réduit dans la session (`general.reduced_motion`) : rien ne
    /// s'anime non plus à la connexion.
    pub reduced_motion: bool,
}

/// Un écran de la disposition (mêmes valeurs que monitors.lua).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MonitorRule {
    pub name: String,
    pub enabled: bool,
    pub width: u32,
    pub height: u32,
    pub refresh: f32,
    pub x: i32,
    pub y: i32,
    pub scale: f32,
    pub transform: u8,
}
impl MonitorRule {
    pub fn vertical(&self) -> bool {
        self.transform % 2 == 1
    }

    /// Ligne `hl.monitor` (nom déjà vérifié par `name_ok`).
    pub fn lua(&self) -> String {
        if !self.enabled {
            return format!(
                "hl.monitor({{ output = \"{}\", disabled = true }})",
                self.name
            );
        }
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        format!(
            "hl.monitor({{ output = \"{}\", mode = \"{}x{}@{:.2}\", position = \"{}x{}\", \
             scale = {}, transform = {} }})",
            self.name,
            self.width,
            self.height,
            self.refresh,
            self.x,
            self.y,
            (scale * 1000.0).round() / 1000.0,
            self.transform % 8
        )
    }
}

/// Nom d'écran sûr (connecteur : `DP-1`, `HDMI-A-2`, `eDP-1`).
pub fn name_ok(v: &str) -> bool {
    !v.is_empty()
        && v.len() < 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Langue sûre (`fr_FR.UTF-8`, `C.UTF-8`).
pub fn lang_ok(v: &str) -> bool {
    v.len() < 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.@-".contains(c))
}

/// Écran qui porte la connexion : celui choisi s'il est allumé, sinon le
/// premier allumé.
pub fn login_monitor(p: &Profile) -> Option<&MonitorRule> {
    p.monitors
        .iter()
        .find(|m| m.enabled && m.name == p.login_monitor)
        .or_else(|| p.monitors.iter().find(|m| m.enabled))
}

/// Nom de l'écran qui porte la connexion, dans le profil installé. C'est
/// l'écran visé par la surface du greeter et par les fenêtres qui l'accompagnent (le mpv
/// d'un fond vidéo) ; vide : à la charge du compositeur.
pub fn login_screen() -> Option<String> {
    Profile::installed()
        .as_ref()
        .and_then(login_monitor)
        .map(|m| m.name.clone())
}

impl Profile {
    /// Mêmes réglages, au chemin de la copie du fond près.
    pub fn same_settings(&self, other: &Profile) -> bool {
        let strip = |p: &Profile| Profile {
            wallpaper: String::new(),
            wallpaper_vertical: String::new(),
            ..p.clone()
        };
        strip(self) == strip(other)
    }

    /// Profil installé (absent ou illisible : aucun).
    pub fn installed() -> Option<Profile> {
        serde_json::from_str(&std::fs::read_to_string(PROFILE).ok()?).ok()
    }
}

/// Valeur xkb sûre dans une commande (lettres, chiffres, `_,:+-().`).
pub fn xkb_ok(v: &str) -> bool {
    v.len() < 200
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_,:+-().".contains(c))
}

/// `[default_session] command` et `[terminal] vt` d'un config.toml de greetd.
pub fn parse_config(src: &str) -> (Option<String>, Option<i64>) {
    let Ok(v) = src.parse::<toml::Table>() else {
        return (None, None);
    };
    let command = v
        .get("default_session")
        .and_then(|s| s.get("command"))
        .and_then(|c| c.as_str())
        .map(str::to_string);
    let vt = v
        .get("terminal")
        .and_then(|t| t.get("vt"))
        .and_then(|n| n.as_integer());
    (command, vt)
}

/// La commande lance l'écran de hyprdesk.
pub fn is_ours(command: &str) -> bool {
    command.contains("hyprdesk greeter")
        || command.contains("kinesis_desktop greeter")
        || command.contains(GREETER_BIN)
        || command.contains(bureau::KGREETER_AVANT)
        || command.contains(HYPRLAND_CONFIG)
}

/// Commande de l'écran de connexion pour le binaire root `bin` : le binaire
/// dédié posé à côté (`kgreeter`), sinon `hyprdesk greeter`. Le
/// binaire dédié passe le même contrôle que `bin` (à root, ni lui ni son
/// dossier modifiables par d'autres) : greetd le lance avant toute connexion.
pub fn greeter_run(bin: &str) -> String {
    match Some(Path::new(bin).with_file_name(GREETER_BIN)).filter(|p| root_owned(p)) {
        Some(p) => p.display().to_string(),
        None => format!("{bin} greeter"),
    }
}

/// Compositeur qui porte l'écran de connexion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Compositor {
    /// Hyprland réduit (configuration HYPRLAND_CONFIG), lancé par ce
    /// programme (`start-hyprland`, ou `Hyprland`).
    Hyprland(&'static str),
    /// Kinesis, posé dans ce dossier : celui du paquet kinesis_desktop, ou
    /// sans Hyprland sur la machine.
    Kinesis(&'static str),
    /// cage, en secours sans l'un ni l'autre : pas de layer-shell (fenêtre
    /// ordinaire) et tous les écrans à la fois.
    Cage,
}

/// Commande de greetd. Environnement : `HOME` sur le dossier d'état du
/// greeter (le sien, « / », n'est pas inscriptible), la langue de la
/// session ; sous cage, la disposition du clavier (XKB_DEFAULT_*), sous
/// Hyprland elle est dans sa configuration.
/// `run` : commande de l'écran de connexion (voir [`greeter_run`]).
pub fn greeter_command(run: &str, p: &Profile, comp: Compositor) -> String {
    let mut env = vec![format!("HOME={STATE_DIR}")];
    if !p.lang.is_empty() && lang_ok(&p.lang) {
        env.push(format!("LANG={}", p.lang));
    }
    let run = match comp {
        Compositor::Hyprland(launcher) => {
            let sep = if launcher == "start-hyprland" {
                " --"
            } else {
                ""
            };
            format!("{launcher}{sep} --config {HYPRLAND_CONFIG}")
        }
        Compositor::Kinesis(dossier) => {
            env.push(format!("KINESIS_CONFIG={HYPRLAND_CONFIG}"));
            format!("{dossier}/kinesis --session")
        }
        Compositor::Cage => {
            for (k, v) in [
                ("XKB_DEFAULT_LAYOUT", &p.layout),
                ("XKB_DEFAULT_VARIANT", &p.variant),
                ("XKB_DEFAULT_OPTIONS", &p.options),
            ] {
                if !v.is_empty() && xkb_ok(v) {
                    env.push(format!("{k}={v}"));
                }
            }
            // cage n'offre pas layer-shell : fenêtre ordinaire, qu'il met en plein écran.
            format!("cage -s -- {run} --window")
        }
    };
    format!("env {} {run}", env.join(" "))
}

/// Configuration du compositeur de connexion, Hyprland ou Kinesis : disposition des écrans de la
/// session, clavier, rien d'animé, fond noir (les écrans sans connexion
/// restent noirs) ; au démarrage, focus sur l'écran de connexion puis
/// l'écran lui-même ; quand il se ferme (session ouverte), le compositeur
/// quitte et greetd lance la session.
pub fn hyprland_lua(run: &str, p: &Profile, comp: Compositor) -> String {
    let (nom, hyprctl) = match comp {
        Compositor::Kinesis(dossier) => ("Kinesis", format!("{dossier}/hyprctl")),
        _ => ("Hyprland", "hyprctl".to_string()),
    };
    let q = |v: &str, ok: bool| if ok { v.to_string() } else { String::new() };
    let mut out = format!(
        "-- {}\n-- {nom} de l'écran de connexion (greetd) ; réécrit à chaque enregistrement.\n\n",
        HEADER.trim_start_matches("# ")
    );
    for m in p.monitors.iter().filter(|m| name_ok(&m.name)) {
        out.push_str(&m.lua());
        out.push('\n');
    }
    out.push_str("hl.monitor({ output = \"\", mode = \"preferred\", position = \"auto\", scale = \"auto\" })\n\n");
    out.push_str(&format!(
        "hl.config({{\n    input = {{ kb_layout = \"{}\", kb_variant = \"{}\", kb_options = \"{}\" }},\n\
         \x20   general = {{ border_size = 0, gaps_in = 0, gaps_out = 0 }},\n\
         \x20   animations = {{ enabled = false }},\n\
         \x20   misc = {{ disable_hyprland_logo = true, disable_splash_rendering = true, background_color = \"rgb(000000)\" }},\n\
         \x20   ecosystem = {{ no_update_news = true, no_donation_nag = true }},\n}})\n\n",
        q(&p.layout, xkb_ok(&p.layout)),
        q(&p.variant, xkb_ok(&p.variant)),
        q(&p.options, xkb_ok(&p.options)),
    ));
    out.push_str("hl.on(\"hyprland.start\", function()\n");
    if let Some(m) = login_monitor(p).filter(|m| name_ok(&m.name)) {
        out.push_str(&format!(
            "    hl.dispatch(hl.dsp.focus({{ monitor = \"{}\" }}))\n",
            m.name
        ));
    }
    out.push_str(&format!(
        "    hl.exec_cmd(\"sh -c '{run}; {hyprctl} dispatch \\\"hl.dsp.exit()\\\"'\")\n"
    ));
    out.push_str("end)\n");
    out
}

/// /etc/greetd/config.toml de hyprdesk (`vt` repris de l'ancien fichier).
pub fn config_toml(run: &str, vt: i64, compte: &str, p: &Profile, comp: Compositor) -> String {
    format!(
        "{HEADER}\n# Revenir en arrière : sudo hyprdesk greeter setup restore\n\n\
         [terminal]\nvt = {vt}\n\n\
         [default_session]\ncommand = \"{}\"\nuser = \"{compte}\"\n",
        greeter_command(run, p, comp)
    )
}

/// Ligne PAM effective (commentaires et espaces retirés) : type de module.
fn pam_kind(line: &str) -> Option<&str> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    t.split_whitespace()
        .next()
        .map(|k| k.trim_start_matches('-'))
}

/// /etc/pam.d/greetd avec les lignes de hyprdesk : empreinte avant la pile
/// d'authentification (`sufficient`, un essai, 10 s : le mot de passe est
/// demandé ensuite), trousseau myMFA après l'authentification et après
/// l'ouverture de session (`optional` : il ne bloque jamais la connexion).
/// Les anciennes lignes de hyprdesk (repère + ligne suivante) sont retirées.
pub fn pam_with(src: &str, fingerprint: bool, mymfa: bool, keyring: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut skip = false;
    for l in src.lines() {
        if skip {
            skip = false;
            continue;
        }
        if l.trim_start().starts_with(PAM_MARK) {
            skip = true;
            continue;
        }
        lines.push(l.to_string());
    }
    let mark = |what: &str| format!("{PAM_MARK} {what}");
    if fingerprint && let Some(i) = lines.iter().position(|l| pam_kind(l) == Some("auth")) {
        // Après pam_securetty / pam_nologin s'ils sont en tête : avant la
        // première ligne qui vérifie vraiment (include, substack, pam_unix…).
        let j = lines[i..]
            .iter()
            .position(|l| {
                pam_kind(l) == Some("auth")
                    && !l.contains("pam_securetty")
                    && !l.contains("pam_nologin")
            })
            .map(|k| i + k)
            .unwrap_or(i);
        lines.insert(
            j,
            "auth       sufficient   pam_fprintd.so max-tries=1 timeout=10".into(),
        );
        lines.insert(j, mark("empreinte digitale"));
    }
    // Trousseaux ouverts par le mot de passe de connexion : gnome-keyring
    // (comme sous GDM) tant qu'il sert, myMFA s'il est installé ; les deux
    // pendant la transition.
    let modules = [
        keyring.then_some((
            "pam_gnome_keyring.so",
            " auto_start",
            "trousseau gnome-keyring",
        )),
        mymfa.then_some(("pam_mymfa.so", "", "trousseau myMFA")),
    ];
    for (module, session_arg, what) in modules.into_iter().flatten() {
        for kind in ["auth", "session"] {
            if let Some(i) = lines.iter().rposition(|l| pam_kind(l) == Some(kind)) {
                let arg = if kind == "session" { session_arg } else { "" };
                lines.insert(i + 1, format!("{kind:<10} optional     {module}{arg}"));
                lines.insert(i + 1, mark(what));
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Lignes de hyprdesk présentes : (empreinte, myMFA, gnome-keyring).
pub fn pam_state(src: &str) -> (bool, bool, bool) {
    let mut it = src.lines().peekable();
    let (mut f, mut m, mut k) = (false, false, false);
    while let Some(l) = it.next() {
        if l.trim_start().starts_with(PAM_MARK)
            && let Some(next) = it.peek()
        {
            f |= next.contains("pam_fprintd");
            m |= next.contains("pam_mymfa");
            k |= next.contains("pam_gnome_keyring");
        }
    }
    (f, m, k)
}

/// uid et gid d'un utilisateur (/etc/passwd).
pub fn user_ids(name: &str) -> Option<(u32, u32)> {
    std::fs::read_to_string("/etc/passwd")
        .ok()?
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.first() == Some(&name))
        .and_then(|f| Some((f.get(2)?.parse().ok()?, f.get(3)?.parse().ok()?)))
}

/// Comptes sous lesquels greetd lance son écran, selon qui l'empaquette :
/// Arch, Gentoo et Fedora, Debian.
const COMPTES: [&str; 3] = ["greeter", "greetd", "_greetd"];

/// Le compte de l'écran de connexion sur cette machine, avec ses numéros.
pub fn greeter_account() -> Option<(&'static str, u32, u32)> {
    COMPTES
        .into_iter()
        .find_map(|c| user_ids(c).map(|(uid, gid)| (c, uid, gid)))
}

pub fn mymfa_module() -> bool {
    MYMFA_PAM.iter().any(|p| Path::new(p).is_file())
}

/// Module PAM de gnome-keyring installé.
pub fn keyring_module() -> bool {
    MYMFA_PAM
        .iter()
        .map(|p| p.replace("pam_mymfa.so", "pam_gnome_keyring.so"))
        .any(|p| Path::new(&p).is_file())
}

/// Compositeur disponible pour l'écran de connexion : Hyprland d'abord, puis
/// Kinesis ; l'inverse chez kinesis_desktop.
pub fn compositor() -> Option<Compositor> {
    compositor_in(has_program, kinesis(), bureau())
}

/// Le dossier de Kinesis. greetd le lance avant toute connexion : il doit
/// être à root.
fn kinesis() -> Option<&'static str> {
    KINESIS
        .into_iter()
        .find(|d| root_owned(&Path::new(d).join("kinesis")))
}

fn compositor_in(
    has: impl Fn(&str) -> bool,
    kinesis: Option<&'static str>,
    bureau: Bureau,
) -> Option<Compositor> {
    let kinesis = kinesis.map(Compositor::Kinesis);
    if bureau == Bureau::Kinesis && kinesis.is_some() {
        kinesis
    } else if has("start-hyprland") {
        Some(Compositor::Hyprland("start-hyprland"))
    } else if has("Hyprland") {
        Some(Compositor::Hyprland("Hyprland"))
    } else if kinesis.is_some() {
        kinesis
    } else if has("cage") {
        Some(Compositor::Cage)
    } else {
        None
    }
}

/// Programme du système (dossiers du système et /usr/local, jamais le PATH
/// de l'appelant). Kinesis a son dossier à lui.
pub fn has_program(name: &str) -> bool {
    if name == "kinesis" {
        return kinesis().is_some();
    }
    crate::plan::SYSTEM_DIRS
        .iter()
        .chain(&["/usr/local/bin", "/usr/local/sbin"])
        .any(|d| Path::new(d).join(name).is_file())
}

/// hyprdesk à lancer en root : celui du paquet, sinon celui posé en root par
/// `scripts/install.sh --from-source` ; jamais celui de l'utilisateur.
/// kinesis_desktop prend d'abord le sien.
pub fn pick_root_bin(trusted: impl Fn(&Path) -> bool) -> Result<&'static str, String> {
    bins(bureau())
        .into_iter()
        .find(|p| trusted(Path::new(p)))
        .ok_or_else(|| {
            hyprdesk_i18n::tr!(
                "Aucun hyprdesk installé en root ({a} ou {b}) : installez le paquet hyprdesk ou lancez scripts/install.sh --from-source. Le hyprdesk de l'utilisateur n'est jamais lancé en root.",
                a = PACKAGED_BIN,
                b = SYSTEM_BIN
            )
        })
}

fn bins(b: Bureau) -> [&'static str; 3] {
    match b {
        Bureau::Hyprdesk => [PACKAGED_BIN, SYSTEM_BIN, KINESIS_BIN],
        Bureau::Kinesis => [KINESIS_BIN, PACKAGED_BIN, SYSTEM_BIN],
    }
}

/// hyprdesk installés en root, dans l'ordre de préférence (paquet, puis
/// compilation) ; jamais celui de l'utilisateur.
pub fn root_bins() -> Vec<&'static str> {
    bins(bureau())
        .into_iter()
        .filter(|p| root_owned(Path::new(p)))
        .collect()
}

/// hyprdesk à lancer en root (pkexec, écran de connexion).
pub fn root_bin() -> Result<&'static str, String> {
    pick_root_bin(root_owned)
}

/// Commande d'installation de greetd selon la distribution, et de cage si
/// aucun compositeur n'est là pour porter l'écran.
pub fn packages_argv(has: impl Fn(&str) -> bool) -> Option<Vec<&'static str>> {
    let mut v = if has("pacman") {
        vec!["pacman", "-S", "--needed", "--noconfirm", "greetd"]
    } else if has("apt-get") {
        vec!["apt-get", "install", "-y", "greetd"]
    } else if has("dnf") {
        vec!["dnf", "install", "-y", "greetd"]
    } else if has("zypper") {
        vec!["zypper", "--non-interactive", "install", "greetd"]
    } else {
        return None;
    };
    if compositor_in(&has, has("kinesis").then_some(KINESIS[0]), bureau()).is_none() {
        v.push("cage");
    }
    Some(v)
}

/// Copie de la copie posée pour le greeter, d'après la source et l'écran
/// (horizontal ou pivoté) : image en JPEG, vidéo copiée telle quelle.
pub fn dest_of(vertical: bool, video: bool) -> &'static str {
    match (vertical, video) {
        (false, false) => WALLPAPER,
        (true, false) => WALLPAPER_VERTICAL,
        (false, true) => WALLPAPER_VIDEO,
        (true, true) => WALLPAPER_VIDEO_VERTICAL,
    }
}

/// Écrit `data` dans `path` sans fenêtre où le fichier serait vide ou
/// tronqué : fichier temporaire du même dossier (mode et propriétaire de
/// l'ancien, 0644 root sinon), fsync, puis renommage.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let old = std::fs::metadata(path).ok();
    let mode = old.as_ref().map_or(0o644, |m| m.mode() & 0o7777);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.hyprdesk-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)?;
    let res = (|| {
        f.write_all(data)?;
        if let Some(m) = &old {
            // Propriétaire d'origine (root en pratique) ; sans droit, on garde le nôtre.
            let _ = std::os::unix::fs::fchown(&f, Some(m.uid()), Some(m.gid()));
        }
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        // Le renommage lui-même, sur disque.
        if let Some(dir) = path.parent() {
            let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
        }
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Gestionnaire à rétablir : celui retenu à la bascule, sinon le premier
/// installé des courants, au nom que l'hôte leur donne ; aucun : `None` (rien
/// n'est changé).
pub fn previous_dm(
    saved: Option<String>,
    nom: impl Fn(&str) -> String,
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    saved
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && nom_court(s) != GREETD)
        .into_iter()
        .chain(COURANTS.into_iter().map(nom))
        .find(|u| exists(u))
}

// ------------------------------------------- fichiers de l'utilisateur

/// Utilisateur pour qui root agit : `PKEXEC_UID` (posé par pkexec, qui vide
/// le reste de l'environnement), sinon `SUDO_UID` ; aucun hors de root, ou
/// lancé par root lui-même.
pub fn caller() -> Option<(u32, u32)> {
    if !crate::is_root() {
        return None;
    }
    let uid: u32 = ["PKEXEC_UID", "SUDO_UID"]
        .iter()
        .find_map(|k| std::env::var(k).ok()?.trim().parse().ok())?;
    if uid == 0 {
        return None;
    }
    let gid = std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|s| {
            s.lines()
                .map(|l| l.split(':').collect::<Vec<_>>())
                .find(|f| f.get(2).and_then(|u| u.parse::<u32>().ok()) == Some(uid))
                .and_then(|f| f.get(3)?.parse().ok())
        })
        .unwrap_or(uid);
    Some((uid, gid))
}

/// `cat` lancé avec les droits de l'utilisateur (groupes de root retirés).
fn cat_as(path: &str, uid: u32, gid: u32) -> Result<std::process::Child, String> {
    use std::os::unix::process::CommandExt;
    let cat = crate::plan::SYSTEM_DIRS
        .iter()
        .map(|d| Path::new(d).join("cat"))
        .find(|p| p.is_file())
        .ok_or_else(|| hyprdesk_i18n::tr!("{o} introuvable", o = "cat".to_string()))?;
    Command::new(cat)
        .arg("--")
        .arg(path)
        .env_clear()
        .uid(uid)
        .gid(gid)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{path} : {e}"))
}

/// Recopie au plus `max` octets de `from` dans `to` ; trop gros : erreur.
fn copy_capped(
    path: &str,
    from: impl Read,
    to: &mut impl std::io::Write,
    max: u64,
) -> Result<(), String> {
    let n = std::io::copy(&mut from.take(max + 1), to).map_err(|e| format!("{path} : {e}"))?;
    if n > max {
        return Err(hyprdesk_i18n::tr!(
            "{p} : fichier trop gros (au plus {m} Mio)",
            p = path.to_string(),
            m = (max >> 20).to_string()
        ));
    }
    Ok(())
}

/// Contenu d'un fichier de l'utilisateur, lu avec ses droits.
pub fn read_as_caller(path: &str, max: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    match caller() {
        Some((uid, gid)) => {
            let mut child = cat_as(path, uid, gid)?;
            let stdout = child.stdout.take().expect("sortie du processus");
            let copied = copy_capped(path, stdout, &mut out, max);
            if copied.is_err() {
                let _ = child.kill();
            }
            let ok = child.wait().is_ok_and(|s| s.success());
            copied?;
            if !ok {
                return Err(hyprdesk_i18n::tr!("{p} : illisible", p = path.to_string()));
            }
        }
        None => {
            let f = std::fs::File::open(path).map_err(|e| format!("{path} : {e}"))?;
            copy_capped(path, f, &mut out, max)?;
        }
    }
    Ok(out)
}

/// Le fichier existe pour l'utilisateur (lisible avec ses droits).
pub fn exists_as_caller(path: &str) -> bool {
    match caller() {
        Some((uid, gid)) => cat_as(path, uid, gid).is_ok_and(|mut c| {
            drop(c.stdout.take());
            c.wait().is_ok_and(|s| s.success())
        }),
        None => Path::new(path).is_file(),
    }
}

/// Copie d'un fichier de l'utilisateur, lu avec ses droits, posée d'un coup
/// (lisible par tous : le greeter la lit).
pub fn copy_as_caller(src: &str, dest: &str, max: u64) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = format!("{dest}.nouveau");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("{tmp} : {e}"))?;
    let res = (|| {
        match caller() {
            Some((uid, gid)) => {
                let mut child = cat_as(src, uid, gid)?;
                let stdout = child.stdout.take().expect("sortie du processus");
                let copied = copy_capped(src, stdout, &mut f, max);
                if copied.is_err() {
                    let _ = child.kill();
                }
                let ok = child.wait().is_ok_and(|s| s.success());
                copied?;
                if !ok {
                    return Err(hyprdesk_i18n::tr!("{p} : illisible", p = src.to_string()));
                }
            }
            None => {
                let from = std::fs::File::open(src).map_err(|e| format!("{src} : {e}"))?;
                copy_capped(src, from, &mut f, max)?;
            }
        }
        f.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dest).map_err(|e| format!("{dest} : {e}"))
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Un JPEG (en-tête `FF D8 FF`).
pub fn is_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
}

// ------------------------------------------------------------- root

/// Un fond à poser : l'image ou la vidéo choisie (`source`), le JPEG préparé
/// par hyprdesk pour une image (`staged`, vide sinon), l'écran pivoté ou non.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backdrop {
    pub source: String,
    pub staged: String,
    pub vertical: bool,
}

/// Source du JPEG d'une image de fond (voir [`staged_jpeg`]) ; `None` :
/// aucun, la copie déjà posée reste.
pub type Images = dyn Fn(&Backdrop) -> Result<Option<Vec<u8>>, String>;

/// JPEG d'une image de fond : celui que hyprdesk a préparé (lu avec les
/// droits de l'utilisateur, en-tête vérifié) ; aucun : `None`.
pub fn staged_jpeg(b: &Backdrop) -> Result<Option<Vec<u8>>, String> {
    if b.staged.is_empty() {
        return Ok(None);
    }
    let data = read_as_caller(&b.staged, IMAGE_MAX)?;
    if !is_jpeg(&data) {
        return Err(hyprdesk_i18n::tr!(
            "{p} : pas une image JPEG",
            p = b.staged.clone()
        ));
    }
    Ok(Some(data))
}

/// Chemin absolu, sans `..` ni caractère de contrôle.
pub fn path_ok(p: &str) -> bool {
    p.starts_with('/')
        && p.len() < 4096
        && !p.split('/').any(|c| c == "..")
        && !p.chars().any(char::is_control)
}

/// Profil lu (fichier préparé par hyprdesk, lu avec les droits de
/// l'utilisateur) et assaini, avec les JPEG préparés des fonds (champs
/// `wallpaper` du fichier préparé) ; sans fichier : le profil installé.
pub fn read_profile(path: Option<&str>) -> Result<(Profile, [String; 2]), String> {
    let Some(path) = path else {
        return Ok((Profile::installed().unwrap_or_default(), Default::default()));
    };
    let data = read_as_caller(path, PROFILE_MAX)?;
    let mut p: Profile = serde_json::from_slice(&data).map_err(|e| format!("{path} : {e}"))?;
    let staged = [p.wallpaper.clone(), p.wallpaper_vertical.clone()]
        .map(|s| if path_ok(&s) { s } else { String::new() });
    p.sanitize();
    Ok((p, staged))
}

impl Profile {
    /// Valeurs douteuses écartées (jamais recopiées dans une commande ou une
    /// configuration), chemins des copies vidés (posés par `install`).
    pub fn sanitize(&mut self) {
        for v in [&mut self.layout, &mut self.variant, &mut self.options] {
            if !xkb_ok(v) {
                v.clear();
            }
        }
        self.theme = self
            .theme
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        for w in [
            &mut self.wallpaper_source,
            &mut self.wallpaper_vertical_source,
        ] {
            if !path_ok(w) {
                w.clear();
            }
        }
        self.wallpaper.clear();
        self.wallpaper_vertical.clear();
        if self.anchor.is_some_and(|a| a > 8) {
            self.anchor = None;
        }
        if !lang_ok(&self.lang) {
            self.lang.clear();
        }
        self.monitors.retain(|m| name_ok(&m.name));
        if !name_ok(&self.login_monitor) {
            self.login_monitor.clear();
        }
    }
}

/// Commande d'installation de greetd et de ce qu'il lui faut, puis son
/// exécution.
pub fn packages() -> Result<(), String> {
    let argv = packages_argv(has_program).ok_or_else(|| {
        hyprdesk_i18n::tr("Gestionnaire de paquets inconnu : installez greetd et cage à la main.")
            .to_string()
    })?;
    run(&argv)
}

/// Outil du système, environnement réduit.
fn run(argv: &[&str]) -> Result<(), String> {
    let st = Command::new(argv[0])
        .args(&argv[1..])
        .env_clear()
        .env("PATH", crate::plan::SYSTEM_PATH)
        .status()
        .map_err(|e| format!("{} : {e}", argv[0]))?;
    if st.success() {
        Ok(())
    } else {
        Err(hyprdesk_i18n::tr!("échec de « {c} »", c = argv.join(" ")))
    }
}

/// Pose des fonds du profil. `images` donne le JPEG d'une image de fond
/// (le helper : celui préparé par hyprdesk, [`staged_jpeg`]) ; une vidéo est
/// copiée telle quelle, lue avec les droits de l'utilisateur.
fn install_backdrops(p: &mut Profile, staged: &[String; 2], images: &Images) -> Result<(), String> {
    for (vertical, staged) in [(false, &staged[0]), (true, &staged[1])] {
        let src = if vertical {
            p.wallpaper_vertical_source.clone()
        } else {
            p.wallpaper_source.clone()
        };
        let field = if vertical {
            &mut p.wallpaper_vertical
        } else {
            &mut p.wallpaper
        };
        if src.is_empty() {
            // Plus de fond : les copies image et vidéo s'en vont.
            for d in [dest_of(vertical, false), dest_of(vertical, true)] {
                let _ = std::fs::remove_file(d);
            }
            continue;
        }
        let video = is_video(Path::new(&src));
        let dest = dest_of(vertical, video);
        let posed = if video {
            if !exists_as_caller(&src) && Path::new(dest).is_file() {
                false
            } else {
                copy_as_caller(&src, dest, VIDEO_MAX)?;
                true
            }
        } else {
            match images(&Backdrop {
                source: src.clone(),
                staged: staged.clone(),
                vertical,
            })? {
                Some(jpeg) => {
                    write_atomic(Path::new(dest), &jpeg).map_err(|e| format!("{dest} : {e}"))?;
                    true
                }
                None if Path::new(dest).is_file() => false,
                None => {
                    return Err(hyprdesk_i18n::tr!(
                        "{p} : fond non préparé (enregistrez de nouveau depuis Réglages → Écran de connexion)",
                        p = src
                    ));
                }
            }
        };
        // Fond d'origine retiré depuis (mise à jour, autre machine) : la
        // copie déjà installée reste ; posé : l'ancienne copie de l'autre
        // type (image remplacée par vidéo, ou l'inverse) ne sert plus.
        *field = dest.into();
        if posed {
            let _ = std::fs::remove_file(dest_of(vertical, !video));
        }
    }
    Ok(())
}

/// Fait lancer par greetd le hyprdesk installé en root (paquet, sinon
/// /usr/local/bin posé par les scripts : jamais une copie du binaire de
/// l'utilisateur), installe le profil et les fonds, écrit la configuration
/// de greetd et ses lignes PAM, prépare le dossier d'état du greeter.
pub fn install(profile: Option<&str>, images: &Images) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let (mut p, staged) = read_profile(profile)?;
    let bin = root_bin()?;
    std::fs::create_dir_all("/etc/greetd").map_err(io)?;
    install_backdrops(&mut p, &staged, images)?;
    let comp = compositor().ok_or_else(|| {
        hyprdesk_i18n::tr(
            "Ni Hyprland, ni Kinesis, ni cage : rien pour afficher l'écran de connexion.",
        )
        .to_string()
    })?;
    let run = greeter_run(bin);
    if comp != Compositor::Cage {
        write_atomic(
            Path::new(HYPRLAND_CONFIG),
            hyprland_lua(&run, &p, comp).as_bytes(),
        )
        .map_err(io)?;
    }
    write_atomic(
        Path::new(PROFILE),
        serde_json::to_string_pretty(&p)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(io)?;
    let old = std::fs::read_to_string(CONFIG).unwrap_or_default();
    let bak = format!("{CONFIG}.bak");
    if !old.is_empty() && !old.starts_with(HEADER) && !Path::new(&bak).exists() {
        std::fs::write(&bak, &old).map_err(io)?;
    }
    let vt = connexion()?.terminal(Path::new("/"), parse_config(&old).1);
    let compte = greeter_account();
    write_atomic(
        Path::new(CONFIG),
        config_toml(&run, vt, compte.map_or(COMPTES[0], |c| c.0), &p, comp).as_bytes(),
    )
    .map_err(io)?;
    // PAM : seulement si le paquet greetd a posé son fichier (sinon greetd
    // n'est pas installé, et un fichier inventé ici serait faux).
    if let Ok(src) = std::fs::read_to_string(PAM) {
        let new = pam_with(
            &src,
            p.fingerprint && has_program("fprintd"),
            mymfa_module(),
            keyring_module() && p.gnome_keyring,
        );
        if new != src {
            write_atomic(Path::new(PAM), new.as_bytes()).map_err(io)?;
        }
    }
    // Dossier d'état, au compte de l'écran seul.
    if let Some((_, uid, gid)) = compte {
        std::fs::create_dir_all(STATE_DIR).map_err(io)?;
        std::os::unix::fs::chown(STATE_DIR, Some(uid), Some(gid)).map_err(io)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(STATE_DIR, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
    }
    Ok(())
}

/// Gestionnaire de connexion qui part au démarrage (« gdm.service », « gdm »
/// sous OpenRC).
pub fn display_manager() -> Option<String> {
    hote_de_la_machine().connexion()?.en_place(Path::new("/"))
}

/// Ce qui pilote le gestionnaire de connexion de cette machine.
fn connexion() -> Result<&'static dyn Connexion, String> {
    hote_de_la_machine().connexion().ok_or_else(|| {
        hyprdesk_i18n::tr("ce système ne laisse pas hyprdesk piloter ses services").to_string()
    })
}

fn lancer(c: &Commande) -> Result<(), String> {
    let argv: Vec<&str> = std::iter::once(c.programme)
        .chain(c.arguments.iter().map(String::as_str))
        .collect();
    run(&argv)
}

/// Tout est en place pour basculer sur greetd sans risque : greetd, un
/// compositeur, l'utilisateur greeter, un hyprdesk de root, notre
/// configuration.
pub fn ready() -> bool {
    has_program("greetd")
        && compositor().is_some()
        && greeter_account().is_some()
        && root_bin().is_ok()
        && parse_config(&std::fs::read_to_string(CONFIG).unwrap_or_default())
            .0
            .as_deref()
            .is_some_and(is_ours)
}

/// Bascule sur greetd (au prochain démarrage).
pub fn enable() -> Result<(), String> {
    if !ready() {
        return Err(hyprdesk_i18n::tr(
            "Il manque une pièce (greetd, Hyprland, Kinesis ou cage, utilisateur greeter, \
             hyprdesk dans /usr, configuration) : rien n'a été changé.",
        )
        .to_string());
    }
    let c = connexion()?;
    let en_place = display_manager();
    let ancien = en_place.as_deref().filter(|d| nom_court(d) != GREETD);
    let commandes = c.prendre(ancien);
    if let Some(f) = c.service_de_greetd(Path::new("/")) {
        use std::os::unix::fs::PermissionsExt;
        let chemin = Path::new(&f.chemin);
        write_atomic(chemin, f.contenu.as_bytes())
            .and_then(|()| {
                std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(f.mode))
            })
            .map_err(|e| format!("{} : {e}", f.chemin))?;
    }
    // greetd déjà là : ce qui est retenu le reste.
    let retenu = match en_place {
        None => c.rendre_la_console(Path::new("/")).map(|_| CONSOLE),
        Some(_) => ancien,
    };
    if let Some(dm) = retenu {
        std::fs::write(PREVIOUS, format!("{dm}\n")).map_err(|e| e.to_string())?;
    }
    commandes.iter().try_for_each(lancer)
}

/// Revient au gestionnaire d'avant : il est activé d'abord, greetd n'est
/// coupé qu'ensuite. Sans gestionnaire installé, ou s'il n'y en avait pas, la
/// connexion se fait en console si la machine en a une ; sinon rien ne change
/// (le poste ne doit jamais rester sans moyen d'ouvrir une session).
pub fn restore() -> Result<(), String> {
    let c = connexion()?;
    let retenu = std::fs::read_to_string(PREVIOUS).ok();
    let console = c.rendre_la_console(Path::new("/"));
    let prev = if console.is_some() && retenu.as_deref().map(str::trim) == Some(CONSOLE) {
        None
    } else {
        previous_dm(retenu, |court| c.nom(court), |dm| c.installe(dm).réussit())
    };
    let commandes = prev.map(|dm| c.rendre(&dm)).or(console).ok_or_else(|| {
        hyprdesk_i18n::tr(
            "Aucun autre gestionnaire de connexion installé (GDM, SDDM, LightDM, ly) : greetd reste en place.",
        )
        .to_string()
    })?;
    // La première pose l'ancien ; retirer greetd ensuite ne peut rien casser.
    if let Some((pose, retrait)) = commandes.split_first() {
        lancer(pose)?;
        for c in retrait {
            let _ = lancer(c);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Profil posé avant l'échelle du texte : l'échelle neutre (HIG ACC-06).
    #[test]
    fn profil_sans_echelle_du_texte() {
        let p: Profile = serde_json::from_str(r#"{"theme":"Ardoise"}"#).unwrap();
        assert_eq!(p.text_scale, None);
        let q: Profile = serde_json::from_str(r#"{"theme":"Ardoise","text_scale":1.25}"#).unwrap();
        assert_eq!(q.text_scale, Some(1.25));
        // Une échelle changée : des réglages à réinstaller.
        assert!(!p.same_settings(&q));
        // De même pour le mouvement réduit, absent des anciens profils.
        assert!(!p.reduced_motion);
        let calme: Profile =
            serde_json::from_str(r#"{"theme":"Ardoise","reduced_motion":true}"#).unwrap();
        assert!(calme.reduced_motion && !p.same_settings(&calme));
    }

    /// En root, seul un hyprdesk installé en root est lancé, paquet d'abord ;
    /// le binaire de l'utilisateur jamais.
    #[test]
    fn binaire_lance_en_root() {
        assert_eq!(pick_root_bin(|_| true), Ok(PACKAGED_BIN));
        assert_eq!(
            pick_root_bin(|p| p == Path::new(SYSTEM_BIN)),
            Ok(SYSTEM_BIN)
        );
        let e = pick_root_bin(|_| false).unwrap_err();
        assert!(e.contains("install.sh --from-source"), "{e}");
        assert!(!root_owned(Path::new("/nexiste/pas/hyprdesk")));
    }
    /// Restauration : l'unité retenue si elle existe, sinon un gestionnaire
    /// installé ; aucun : rien.
    #[test]
    fn gestionnaire_a_retablir() {
        let only = |names: &'static [&'static str]| move |u: &str| names.contains(&u);
        let nom = |court: &str| format!("{court}.service");
        assert_eq!(
            previous_dm(Some("sddm.service\n".into()), nom, only(&["sddm.service"])).as_deref(),
            Some("sddm.service")
        );
        assert_eq!(
            previous_dm(Some("sddm.service".into()), nom, only(&["lightdm.service"])).as_deref(),
            Some("lightdm.service"),
            "unité retenue absente : une autre installée"
        );
        assert_eq!(
            previous_dm(
                Some("greetd.service".into()),
                nom,
                only(&["greetd.service"])
            ),
            None
        );
        assert_eq!(
            previous_dm(None, nom, only(&[])),
            None,
            "rien : greetd reste"
        );
        // OpenRC : des noms sans suffixe.
        assert_eq!(
            previous_dm(
                Some("greetd".into()),
                str::to_string,
                only(&["greetd", "ly"])
            )
            .as_deref(),
            Some("ly")
        );
    }

    /// Écriture atomique : contenu remplacé, mode d'origine gardé, pas de
    /// fichier temporaire laissé.
    #[test]
    fn ecriture_atomique() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("hyprdesk-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("greetd");
        std::fs::write(&p, b"ancien").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&p, b"nouveau").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"nouveau");
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
        write_atomic(&dir.join("neuf.toml"), b"x").unwrap();
        let mode = std::fs::metadata(dir.join("neuf.toml"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o644);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const ARCH_PAM: &str = "#%PAM-1.0\n\nauth       required     pam_securetty.so\nauth       requisite    pam_nologin.so\nauth       include      system-local-login\naccount    include      system-local-login\nsession    include      system-local-login\n";

    fn fr() -> Profile {
        Profile {
            layout: "fr".into(),
            variant: "azerty".into(),
            ..Default::default()
        }
    }

    #[test]
    fn config_de_greetd_lue() {
        let src = "[terminal]\nvt = 2\n\n[default_session]\ncommand = \"agreety --cmd /bin/sh\"\nuser = \"greeter\"\n";
        assert_eq!(
            parse_config(src),
            (Some("agreety --cmd /bin/sh".into()), Some(2))
        );
        assert_eq!(parse_config("pas du toml = ["), (None, None));
    }

    #[test]
    fn config_ecrite_relue() {
        let p = Profile {
            lang: "fr_FR.UTF-8".into(),
            ..Default::default()
        };
        let src = config_toml(
            &format!("{SYSTEM_BIN} greeter"),
            1,
            "_greetd",
            &p,
            Compositor::Hyprland("start-hyprland"),
        );
        assert!(src.starts_with(HEADER));
        assert!(src.contains("\nuser = \"_greetd\"\n"));
        let (cmd, vt) = parse_config(&src);
        assert_eq!(
            cmd.as_deref(),
            Some(
                "env HOME=/var/lib/hyprdesk-greeter LANG=fr_FR.UTF-8 \
                 start-hyprland -- --config /etc/greetd/hyprdesk-hyprland.lua"
            )
        );
        assert_eq!(vt, Some(1));
        assert!(is_ours(&cmd.unwrap()));
        assert!(!is_ours("tuigreet --cmd Hyprland"));
    }

    #[test]
    fn clavier_passe_a_cage() {
        let (cmd, _) = parse_config(&config_toml(
            &format!("{SYSTEM_BIN} greeter"),
            1,
            "greeter",
            &fr(),
            Compositor::Cage,
        ));
        assert_eq!(
            cmd.as_deref(),
            Some(
                "env HOME=/var/lib/hyprdesk-greeter XKB_DEFAULT_LAYOUT=fr XKB_DEFAULT_VARIANT=azerty \
                 cage -s -- /usr/local/bin/hyprdesk greeter --window"
            )
        );
        // Valeur douteuse : écartée, jamais recopiée dans la commande.
        let p = Profile {
            layout: "fr; rm -rf /".into(),
            ..Default::default()
        };
        assert!(
            !greeter_command(&format!("{SYSTEM_BIN} greeter"), &p, Compositor::Cage).contains("rm")
        );
        let p = Profile {
            lang: "fr; rm".into(),
            ..Default::default()
        };
        assert!(
            !greeter_command(
                &format!("{SYSTEM_BIN} greeter"),
                &p,
                Compositor::Hyprland("Hyprland")
            )
            .contains("rm")
        );
        assert!(xkb_ok("grp:alt_shift_toggle,caps:escape"));
    }

    #[test]
    fn lignes_pam_posees_et_retirees() {
        let both = pam_with(ARCH_PAM, true, true, true);
        let lines: Vec<&str> = both.lines().collect();
        let fp = lines
            .iter()
            .position(|l| l.contains("pam_fprintd"))
            .unwrap();
        let inc = lines
            .iter()
            .position(|l| l.starts_with("auth") && l.contains("system-local-login"))
            .unwrap();
        let nologin = lines
            .iter()
            .position(|l| l.contains("pam_nologin"))
            .unwrap();
        assert!(nologin < fp && fp < inc, "empreinte avant la pile : {both}");
        let auth_m = lines
            .iter()
            .position(|l| l.starts_with("auth") && l.contains("pam_mymfa"))
            .unwrap();
        assert!(auth_m > inc);
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("session") && l.contains("pam_mymfa"))
        );
        // Pendant la transition, les deux trousseaux s'ouvrent.
        assert_eq!(pam_state(&both), (true, true, true));
        // Rejouable, puis retirable sans trace.
        assert_eq!(pam_with(&both, true, true, true), both);
        assert_eq!(pam_with(&both, false, false, false), ARCH_PAM);
        assert_eq!(pam_state(ARCH_PAM), (false, false, false));
    }

    #[test]
    fn gnome_keyring_sans_mymfa() {
        let k = pam_with(ARCH_PAM, false, false, true);
        assert_eq!(pam_state(&k), (false, false, true));
        let lines: Vec<&str> = k.lines().collect();
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("auth") && l.ends_with("pam_gnome_keyring.so"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("session") && l.ends_with("pam_gnome_keyring.so auto_start"))
        );
        // La ligne de session vient après la pile (pam_systemd y crée /run/user).
        let inc = lines
            .iter()
            .position(|l| l.starts_with("session") && l.contains("include"))
            .unwrap();
        let kr = lines
            .iter()
            .position(|l| l.starts_with("session") && l.contains("gnome_keyring"))
            .unwrap();
        assert!(kr > inc);
        assert_eq!(pam_with(&k, false, false, false), ARCH_PAM);
    }

    #[test]
    fn hyprland_de_connexion() {
        let ecran = |name: &str, x: i32, y: i32, transform: u8| MonitorRule {
            name: name.into(),
            enabled: true,
            width: 2560,
            height: 1440,
            refresh: 144.0,
            x,
            y,
            scale: 1.0,
            transform,
        };
        let mut p = Profile {
            monitors: vec![ecran("DP-1", 0, 0, 0), ecran("HDMI-A-2", 2560, -560, 1)],
            login_monitor: "HDMI-A-2".into(),
            ..fr()
        };
        let hyprland = Compositor::Hyprland("start-hyprland");
        let lua = hyprland_lua(&format!("{SYSTEM_BIN} greeter"), &p, hyprland);
        assert!(lua.contains(
            "hl.monitor({ output = \"HDMI-A-2\", mode = \"2560x1440@144.00\", position = \"2560x-560\", scale = 1, transform = 1 })"
        ));
        assert!(lua.contains("kb_layout = \"fr\", kb_variant = \"azerty\""));
        assert!(lua.contains("hl.dsp.focus({ monitor = \"HDMI-A-2\" })"));
        assert!(lua.contains(
            "hl.exec_cmd(\"sh -c '/usr/local/bin/hyprdesk greeter; hyprctl dispatch \\\"hl.dsp.exit()\\\"'\")"
        ));
        assert!(login_monitor(&p).unwrap().vertical());
        // Écran choisi absent ou éteint : le premier allumé.
        p.login_monitor = "eDP-1".into();
        assert_eq!(login_monitor(&p).unwrap().name, "DP-1");
        // Nom douteux : écarté de la configuration.
        p.monitors.push(ecran("X\"); os.exit(", 0, 0, 0));
        assert!(!hyprland_lua(&format!("{SYSTEM_BIN} greeter"), &p, hyprland).contains("os.exit"));
    }

    /// QUO-18 : sans Hyprland, Kinesis porte l'écran, avec la même
    /// configuration et rien d'Hyprland à lancer.
    #[test]
    fn kinesis_de_connexion() {
        const POSE: Compositor = Compositor::Kinesis("/usr/lib/kinesis");
        let seul = |p: &str| p == "cage";
        let ici = Some("/usr/lib/kinesis");
        assert_eq!(compositor_in(seul, ici, Bureau::Hyprdesk), Some(POSE));
        // Les deux sont là : chaque bureau garde le sien.
        let hyprland = |p: &str| p == "Hyprland";
        assert_eq!(
            compositor_in(hyprland, ici, Bureau::Hyprdesk),
            Some(Compositor::Hyprland("Hyprland"))
        );
        assert_eq!(compositor_in(hyprland, ici, Bureau::Kinesis), Some(POSE));
        assert_eq!(
            compositor_in(hyprland, None, Bureau::Kinesis),
            Some(Compositor::Hyprland("Hyprland"))
        );
        assert_eq!(bins(Bureau::Hyprdesk)[0], PACKAGED_BIN);
        assert_eq!(bins(Bureau::Kinesis)[0], KINESIS_BIN);
        let run = format!("{SYSTEM_BIN} greeter");
        let cmd = greeter_command(&run, &fr(), POSE);
        assert_eq!(
            cmd,
            "env HOME=/var/lib/hyprdesk-greeter KINESIS_CONFIG=/etc/greetd/hyprdesk-hyprland.lua \
             /usr/lib/kinesis/kinesis --session"
        );
        assert!(is_ours(&cmd));
        let lua = hyprland_lua(&run, &fr(), POSE);
        assert!(
            lua.contains("; /usr/lib/kinesis/hyprctl dispatch "),
            "{lua}"
        );
        assert!(lua.contains("-- Kinesis de l'écran de connexion"));
        // Kinesis porte l'écran : pas de cage à installer.
        let arch = packages_argv(|p| p == "pacman" || p == "kinesis");
        assert_eq!(arch.unwrap()[4..], ["greetd"]);
    }

    #[test]
    fn fonds_videos_poses() {
        assert_eq!(dest_of(false, false), WALLPAPER);
        assert_eq!(dest_of(true, false), WALLPAPER_VERTICAL);
        assert_eq!(dest_of(false, true), WALLPAPER_VIDEO);
        assert_eq!(dest_of(true, true), WALLPAPER_VIDEO_VERTICAL);
        assert!(is_video(Path::new("/murs/fond.MP4")));
        assert!(!is_video(Path::new("/murs/fond.jpg")));
        // Copie de la vidéo telle quelle, lisible par tous ; trop grosse : refusée.
        let dir = std::env::temp_dir().join(format!("hyprdesk-greeter-v{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("fond.mp4");
        std::fs::write(&src, b"donnees").unwrap();
        let dest = dir.join("copie.mp4");
        copy_as_caller(src.to_str().unwrap(), dest.to_str().unwrap(), 64).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"donnees");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
        assert!(copy_as_caller(src.to_str().unwrap(), dest.to_str().unwrap(), 3).is_err());
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            b"donnees",
            "copie d'avant gardée"
        );
        assert!(read_as_caller(src.to_str().unwrap(), 3).is_err());
        assert!(exists_as_caller(src.to_str().unwrap()));
        assert!(!exists_as_caller(dir.join("absent.mp4").to_str().unwrap()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Profil préparé : JPEG préparés relevés, valeurs douteuses écartées.
    #[test]
    fn profil_prepare_lu() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-greeter-p{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("profil.json");
        std::fs::write(
            &f,
            r#"{"layout":"fr; rm","wallpaper_source":"/murs/a.png","wallpaper":"/run/user/1000/hyprdesk/greeter-fond.jpg",
                "wallpaper_vertical_source":"murs/relatif.png","wallpaper_vertical":"/x/../etc/shadow","anchor":12,"lang":"fr_FR.UTF-8"}"#,
        )
        .unwrap();
        let (p, staged) = read_profile(f.to_str()).unwrap();
        assert_eq!(staged[0], "/run/user/1000/hyprdesk/greeter-fond.jpg");
        assert_eq!(staged[1], "", "chemin avec .. écarté");
        assert_eq!(p.layout, "");
        assert_eq!(p.wallpaper_source, "/murs/a.png");
        assert_eq!(p.wallpaper_vertical_source, "");
        assert!(p.wallpaper.is_empty() && p.anchor.is_none());
        assert_eq!(p.lang, "fr_FR.UTF-8");
        // JPEG préparé : en-tête vérifié.
        let j = dir.join("fond.jpg");
        std::fs::write(&j, [0xFF, 0xD8, 0xFF, 0xE0, 0]).unwrap();
        let b = |s: &Path| Backdrop {
            source: "/murs/a.png".into(),
            staged: s.to_string_lossy().into_owned(),
            vertical: false,
        };
        assert!(staged_jpeg(&b(&j)).unwrap().is_some());
        assert!(staged_jpeg(&b(&f)).is_err(), "pas un JPEG");
        assert_eq!(staged_jpeg(&b(Path::new(""))), Ok(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn paquets_selon_la_distribution() {
        let arch = packages_argv(|p| p == "pacman").unwrap();
        assert_eq!(arch[0], "pacman");
        assert_eq!(arch[4..], ["greetd", "cage"]);
        // Hyprland porte l'écran : pas de cage (absent des dépôts d'Artix).
        let artix = packages_argv(|p| p == "pacman" || p == "start-hyprland");
        assert_eq!(artix.unwrap()[4..], ["greetd"]);
        let deb = packages_argv(|p| p == "apt-get").unwrap();
        assert_eq!(deb, ["apt-get", "install", "-y", "greetd", "cage"]);
        assert!(packages_argv(|_| false).is_none());
    }
}
