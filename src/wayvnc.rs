//! Bureau à distance par VNC (MLG-607) : wayvnc, l'autre serveur que
//! Réglages → Bureau à distance propose à côté de RustDesk ([`crate::rustdesk`]).
//!
//! wayvnc (licence ISC) ne passe pas par le portail : il prend l'écran et
//! injecte clavier et pointeur par les protocoles wlroots de Hyprland
//! (capture d'écran, clavier et pointeur virtuels). La carte « Contrôle à
//! distance » ne le voit donc pas : l'accord est son authentification,
//! toujours chiffrée.
//!
//! hyprdesk tient tout, sans root, sous le compte de la session :
//! - `~/.config/hyprdesk/wayvnc/` : `config` (clés de wayvnc), les clés TLS
//!   (`tls_key.pem`, `tls_cert.pem`, certificat auto-signé) et RSA-AES
//!   (`rsa_key.pem`, PEM PKCS#1), créées par openssl au premier allumage,
//!   mode 0600 ;
//! - `lancement`, au même endroit : allumé ou non, lecture seule
//!   (`--disable-input`), écran (`--output`). Le superviseur
//!   ([`crate::superviseur`]) le lit et tient wayvnc, qui écoute sur le réseau
//!   local (`0.0.0.0:5900`).
//!
//! L'accord : le mot de passe du compte (PAM, `enable_pam`), ou un mot de
//! passe VNC propre (`username`, `password` : en clair dans `config`, 0600 ;
//! wayvnc n'a pas d'autre moyen). Les clients VNC à jour (TigerVNC,
//! RealVNC, Remmina) parlent TLS (VeNCrypt) ou RSA-AES.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Le programme et le port.
pub const PROGRAM: &str = "wayvnc";
pub const PORT: u16 = 5900;
/// Écoute : toutes les interfaces (le réseau local ; Internet seulement si
/// la box redirige le port).
pub const ADDRESS: &str = "0.0.0.0";

/// Comment un client VNC s'authentifie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Auth {
    /// Le compte et le mot de passe de la session Linux (PAM).
    #[default]
    Compte,
    /// Un mot de passe VNC propre à hyprdesk.
    MotDePasse,
}

/// Les choix de la page, et ce que les fichiers en disent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Réglages {
    pub auth: Auth,
    /// Lecture seule : le client voit, ne tape ni ne clique.
    pub lecture_seule: bool,
    /// Écran partagé (`None` : celui que wayvnc choisit, le premier).
    pub écran: Option<String>,
    /// Compatibilité avec les clients qui ne savent ni VeNCrypt ni RSA-AES
    /// (VNC Viewer, VLC…) : Apple DH et, avec un mot de passe VNC,
    /// l'authentification VNC classique (DES). Image et frappes en clair.
    pub compatible: bool,
}

/// État du serveur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Service {
    #[default]
    Inconnu,
    Actif,
    Arrêté,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct État {
    pub installé: bool,
    pub service: Service,
    /// Réglages relus des fichiers (défauts s'ils n'existent pas).
    pub réglages: Réglages,
    /// Un mot de passe VNC est posé dans `config`.
    pub mot_de_passe: bool,
    /// Empreinte SHA-256 du certificat TLS, à comparer depuis le client.
    pub empreinte: Option<String>,
    /// Clients connectés (adresse, ou identifiant si wayvnc ne la donne pas).
    pub clients: Vec<Client>,
}

/// Un client VNC connecté (`wayvncctl client-list`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub adresse: Option<String>,
    pub utilisateur: Option<String>,
}

impl État {
    pub fn autorisée(&self) -> bool {
        self.service == Service::Actif
    }

    /// L'accord choisi demande un mot de passe VNC qui n'est pas posé.
    pub fn mot_de_passe_manquant(&self) -> bool {
        self.réglages.auth == Auth::MotDePasse && !self.mot_de_passe
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

/// Dossier de hyprdesk pour wayvnc.
pub fn dossier() -> PathBuf {
    config_home().join("hyprdesk/wayvnc")
}

fn fichier_lancement() -> PathBuf {
    dossier().join("lancement")
}

/// Le fichier `config` de wayvnc pour ces réglages. `mot` : le mot de
/// passe VNC (seulement avec [`Auth::MotDePasse`]).
/// Marque le mot de passe tiré au hasard quand l'accord passe au mot de
/// passe VNC sans en avoir : wayvnc refuse de démarrer sans mot de passe,
/// celui-ci le fait tourner sans qu'aucune connexion n'aboutisse.
pub const PROVISOIRE: &str =
    "# Mot de passe provisoire tiré au hasard : aucune connexion avant d'en poser un.";

/// Disposition du clavier de la session (`input:kb_*` de Hyprland), donnée
/// au clavier virtuel de wayvnc : sans elle il tape en US. Sur un poste
/// AZERTY, ses touches tombaient à côté, et des relâchements perdus
/// laissaient des touches enfoncées sur le vrai clavier (essai du
/// 2026-12-14 : « a » et Retour arrière muets).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Xkb {
    pub layout: String,
    pub variant: String,
    pub options: String,
}

impl Xkb {
    /// Celle de la session en cours.
    pub fn session() -> Self {
        let i = crate::inputs::read();
        Self {
            layout: i.kb_layout,
            variant: i.kb_variant,
            options: i.kb_options,
        }
    }
}

/// Valeur xkb sûre pour une ligne de config (noms, virgules, deux-points).
fn xkb_valable(v: &str) -> bool {
    v.len() <= 256
        && v.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, ',' | ':' | '_' | '-' | '+' | '(' | ')')
        })
}

/// `provisoire` : `mot` est le mot de passe tiré au hasard (marqué).
pub fn config_texte(
    r: &Réglages,
    utilisateur: &str,
    mot: Option<&str>,
    provisoire: bool,
    xkb: &Xkb,
) -> String {
    let mut s = format!(
        "# Écrit par hyprdesk (Réglages → Bureau à distance) : refait à chaque\n\
         # changement. Clés et certificat à côté de ce fichier.\n\
         use_relative_paths=true\n\
         address={ADDRESS}\n\
         port={PORT}\n\
         enable_auth=true\n\
         private_key_file=tls_key.pem\n\
         certificate_file=tls_cert.pem\n\
         rsa_private_key_file=rsa_key.pem\n"
    );
    match (r.auth, mot) {
        (Auth::Compte, _) => s.push_str("enable_pam=true\n"),
        (Auth::MotDePasse, Some(m)) => {
            if provisoire {
                s.push_str(PROVISOIRE);
                s.push('\n');
            }
            s.push_str(&format!("username={utilisateur}\npassword={m}\n"));
        }
        // Pas encore de mot de passe : authentification demandée, aucun
        // compte valable, aucune connexion n'aboutit.
        (Auth::MotDePasse, None) => s.push_str(&format!("username={utilisateur}\n")),
    }
    if r.compatible {
        s.push_str("relax_encryption=true\nallow_broken_crypto=true\n");
    }
    for (clé, v) in [
        ("xkb_layout", &xkb.layout),
        ("xkb_variant", &xkb.variant),
        ("xkb_options", &xkb.options),
    ] {
        if !v.is_empty() && xkb_valable(v) {
            s.push_str(&format!("{clé}={v}\n"));
        }
    }
    s
}

/// Le mode compatible est-il posé dans `config` ?
pub fn lire_compatible(texte: &str) -> bool {
    texte.lines().any(|l| {
        l.split_once('=')
            .is_some_and(|(a, b)| a.trim() == "allow_broken_crypto" && b.trim() == "true")
    })
}

/// Relit les réglages d'un `config` écrit par hyprdesk (et dit si un mot de
/// passe y est).
pub fn lire_config(texte: &str) -> (Auth, bool) {
    let val = |k: &str| {
        texte.lines().find_map(|l| {
            let (a, b) = l.split_once('=')?;
            (a.trim() == k).then(|| b.trim().to_string())
        })
    };
    let pam = val("enable_pam").as_deref() == Some("true");
    let mot = val("password").is_some_and(|p| !p.is_empty()) && !texte.contains(PROVISOIRE);
    (if pam { Auth::Compte } else { Auth::MotDePasse }, mot)
}

/// Le mot de passe VNC posé dans `config` (pour le garder quand un autre
/// réglage change).
fn mot_de_config(texte: &str) -> Option<String> {
    if texte.contains(PROVISOIRE) {
        return None;
    }
    mot_brut(texte)
}

/// Le mot de passe tiré au hasard déjà posé (gardé : la config ne change
/// pas d'une écriture à l'autre).
fn mot_provisoire(texte: &str) -> Option<String> {
    texte
        .contains(PROVISOIRE)
        .then(|| mot_brut(texte))
        .flatten()
}

fn mot_brut(texte: &str) -> Option<String> {
    texte.lines().find_map(|l| {
        let (a, b) = l.split_once('=')?;
        (a.trim() == "password" && !b.trim().is_empty()).then(|| b.trim().to_string())
    })
}

/// Ce que dit le fichier `lancement`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lancement {
    /// wayvnc est voulu, maintenant et à chaque session.
    pub allumé: bool,
    pub lecture_seule: bool,
    pub écran: Option<String>,
}

impl Lancement {
    pub fn texte(&self) -> String {
        let oui = |b| if b { "oui" } else { "non" };
        let mut s = format!(
            "# Écrit par hyprdesk (Réglages → Bureau à distance) : refait à chaque changement.\n\
             allume={}\nlecture_seule={}\n",
            oui(self.allumé),
            oui(self.lecture_seule)
        );
        if let Some(é) = &self.écran {
            s.push_str(&format!("ecran={é}\n"));
        }
        s
    }

    pub fn lire(texte: &str) -> Lancement {
        let val = |k: &str| {
            texte
                .lines()
                .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
        };
        Lancement {
            allumé: val("allume") == Some("oui"),
            lecture_seule: val("lecture_seule") == Some("oui"),
            écran: val("ecran").filter(|é| écran_valable(é)).map(Into::into),
        }
    }

    /// La commande shell de wayvnc pour ces choix.
    fn commande(&self, exe: &str, config: &str) -> String {
        use crate::launch::sh_quote;
        // `info` : connexions, comptes authentifiés et erreurs des clients
        // entrent au journal (`warning`, le défaut, n'en dit rien).
        let mut c = format!(
            "{} {} --log-level=info",
            sh_quote(exe),
            sh_quote(&format!("--config={config}"))
        );
        if self.lecture_seule {
            c.push_str(" --disable-input");
        }
        if let Some(é) = &self.écran {
            c.push_str(&format!(" --output={é}"));
        }
        c
    }
}

/// La commande que le superviseur doit tenir (`None` : VNC éteint, ou wayvnc
/// absent).
pub fn commande() -> Option<String> {
    let l = Lancement::lire(&std::fs::read_to_string(fichier_lancement()).ok()?);
    let exe = programme()?;
    l.allumé.then(|| {
        l.commande(
            &exe.to_string_lossy(),
            &dossier().join("config").to_string_lossy(),
        )
    })
}

/// Le wayvnc de hyprdesk (celui qui lit son `config`), s'il tourne.
fn pid() -> Option<u32> {
    let config = format!("--config={}", dossier().join("config").display());
    crate::procfs::mine()
        .into_iter()
        .find(|p| {
            p.comm() == PROGRAM
                && p.cmdline()
                    .is_some_and(|c| c.split(|o| *o == 0).any(|a| a == config.as_bytes()))
        })
        .map(|p| p.pid)
}

/// Le superviseur relit `lancement` ; attend que `fini` soit vrai, 5 s au
/// plus.
fn relancer(fini: impl Fn() -> bool) -> Result<(), String> {
    if !crate::superviseur::relire_vnc() {
        return Err(crate::i18n::tr(
            "enregistré ; pris en compte au prochain démarrage de hyprdesk (hyprdesk start)",
        )
        .into());
    }
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !fini() {
        if std::time::Instant::now() >= limite {
            return Err(crate::i18n::tr("wayvnc ne répond pas : hyprdesk logs").into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}

/// Reprend l'unité systemd des versions d'avant (MLG-626) : ses choix passent
/// dans `lancement`, et elle est retirée.
pub fn migrer() {
    const UNITÉ: &str = "hyprdesk-wayvnc.service";
    let unités = config_home().join("systemd/user");
    let unité = unités.join(UNITÉ);
    let Ok(texte) = std::fs::read_to_string(&unité) else {
        return;
    };
    if !fichier_lancement().exists() {
        let allumé = unités
            .join("graphical-session.target.wants")
            .join(UNITÉ)
            .is_symlink();
        let l = lancement_de_l_unité(&texte, allumé);
        if let Err(e) = écrire_privé(&fichier_lancement(), &l.texte()) {
            tracing::warn!("wayvnc : reprise de {UNITÉ} : {e}");
            return;
        }
    }
    if let Some(s) = hyprdesk_hote::hote().service_utilisateur() {
        let _ = s.couper(UNITÉ).préparer().status();
    }
    let _ = std::fs::remove_file(&unité);
    tracing::info!("wayvnc : {UNITÉ} reprise par hyprdesk start");
}

fn lancement_de_l_unité(texte: &str, allumé: bool) -> Lancement {
    let exec = texte
        .lines()
        .find_map(|l| l.strip_prefix("ExecStart="))
        .unwrap_or("");
    Lancement {
        allumé,
        lecture_seule: exec.split_whitespace().any(|a| a == "--disable-input"),
        écran: exec
            .split_whitespace()
            .find_map(|a| a.strip_prefix("--output="))
            .filter(|é| écran_valable(é))
            .map(str::to_string),
    }
}

/// Écran valable pour `--output` (nom de connecteur de Hyprland).
pub fn écran_valable(é: &str) -> bool {
    !é.is_empty()
        && é.len() <= 64
        && é
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Mot de passe VNC : 6 à 128 caractères, une ligne, sans blanc autour
/// (il s'écrit tel quel dans `config`).
pub fn mot_valable(p: &str) -> Result<(), String> {
    let n = p.chars().count();
    if (6..=128).contains(&n) && p == p.trim() && !p.chars().any(char::is_control) {
        Ok(())
    } else {
        Err(crate::i18n::tr("mot de passe invalide : 6 à 128 caractères, sans blanc autour").into())
    }
}

/// Clients de `wayvncctl --json client-list`.
pub fn clients_de(json: &str) -> Vec<Client> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let liste = v.as_array().or_else(|| v["clients"].as_array());
    liste
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let id = match &c["id"] {
                        serde_json::Value::String(s) => s.clone(),
                        serde_json::Value::Number(n) => n.to_string(),
                        _ => return None,
                    };
                    let s = |k: &str| c[k].as_str().filter(|x| !x.is_empty()).map(str::to_string);
                    Some(Client {
                        id,
                        adresse: s("address"),
                        utilisateur: s("username"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Empreinte SHA-256 lue de `openssl x509 -fingerprint` (`sha256
/// Fingerprint=AB:CD:…`).
pub fn empreinte_de(sortie: &str) -> Option<String> {
    sortie
        .lines()
        .find_map(|l| {
            l.split_once("Fingerprint=")
                .map(|(_, f)| f.trim().to_string())
        })
        .filter(|f| !f.is_empty())
}

fn sortie(prog: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn programme() -> Option<PathBuf> {
    ["/usr/bin", "/usr/local/bin", "/bin"]
        .iter()
        .map(|d| Path::new(d).join(PROGRAM))
        .find(|p| p.is_file())
}

/// Lit l'état (bloquant, court).
pub fn lire() -> État {
    let d = dossier();
    let config = std::fs::read_to_string(d.join("config")).ok();
    let (auth, mot_de_passe) = config.as_deref().map(lire_config).unwrap_or_default();
    let compatible = config.as_deref().is_some_and(lire_compatible);
    let Lancement {
        lecture_seule,
        écran,
        ..
    } = std::fs::read_to_string(fichier_lancement())
        .map(|t| Lancement::lire(&t))
        .unwrap_or_default();
    let service = match pid() {
        Some(_) => Service::Actif,
        _ if programme().is_some() => Service::Arrêté,
        _ => Service::Inconnu,
    };
    let cert = d.join("tls_cert.pem");
    let empreinte = cert
        .is_file()
        .then(|| {
            sortie(
                "openssl",
                &[
                    "x509",
                    "-noout",
                    "-fingerprint",
                    "-sha256",
                    "-in",
                    &cert.to_string_lossy(),
                ],
            )
        })
        .flatten()
        .and_then(|s| empreinte_de(&s));
    let clients = if service == Service::Actif {
        sortie("wayvncctl", &["--json", "client-list"])
            .map(|j| clients_de(&j))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    État {
        installé: programme().is_some(),
        service,
        réglages: Réglages {
            auth,
            lecture_seule,
            écran,
            compatible,
        },
        mot_de_passe,
        empreinte,
        clients,
    }
}

/// Écrit un fichier d'un coup, mode 0600.
fn écrire_privé(p: &Path, texte: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let err = |e: std::io::Error| format!("{} : {e}", p.display());
    let tmp = p.with_extension("hyprdesk.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(err)?;
    f.write_all(texte.as_bytes()).map_err(err)?;
    std::fs::rename(&tmp, p).map_err(err)
}

/// 32 caractères hexadécimaux tirés de /dev/urandom.
fn tirer() -> Result<String, String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| format!("/dev/urandom : {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Crée les clés TLS et RSA-AES si elles manquent (openssl ; la clé RSA en
/// PEM PKCS#1, `-traditional`, celle que `ssh-keygen -m pem` donnerait).
fn clés(d: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let lancer = |prog: &str, args: &[&str]| -> Result<(), String> {
        let o = Command::new(prog)
            .args(args)
            .current_dir(d)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| crate::tr!("{p} : {e}", p = prog, e = e.to_string()))?;
        if o.status.success() {
            Ok(())
        } else {
            Err(crate::tr!(
                "{p} a échoué : {e}",
                p = prog,
                e = String::from_utf8_lossy(&o.stderr).trim().to_string()
            ))
        }
    };
    if !(d.join("tls_key.pem").is_file() && d.join("tls_cert.pem").is_file()) {
        let hôte = sortie("uname", &["-n"]).unwrap_or_else(|| "hyprdesk".into());
        lancer(
            "openssl",
            &[
                "req",
                "-x509",
                "-newkey",
                "ec",
                "-pkeyopt",
                "ec_paramgen_curve:secp384r1",
                "-sha384",
                "-days",
                "3650",
                "-nodes",
                "-keyout",
                "tls_key.pem",
                "-out",
                "tls_cert.pem",
                "-subj",
                &format!("/CN={hôte}"),
            ],
        )?;
    }
    if !d.join("rsa_key.pem").is_file() {
        lancer(
            "openssl",
            &["genrsa", "-traditional", "-out", "rsa_key.pem", "4096"],
        )?;
    }
    for f in ["tls_key.pem", "rsa_key.pem"] {
        let _ = std::fs::set_permissions(d.join(f), std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Écrit `config` et `lancement` pour ces réglages. `mot` : nouveau mot de
/// passe VNC (`None` : celui déjà posé est gardé).
fn écrire(r: &Réglages, mot: Option<&str>, allumé: bool) -> Result<bool, String> {
    use std::os::unix::fs::PermissionsExt;
    if programme().is_none() {
        return Err(crate::i18n::tr("wayvnc n'est pas installé (paquet wayvnc).").into());
    }
    if let Some(é) = &r.écran
        && !écran_valable(é)
    {
        return Err(crate::tr!("écran inconnu : {e}", e = é.clone()));
    }
    let d = dossier();
    std::fs::create_dir_all(&d).map_err(|e| format!("{} : {e}", d.display()))?;
    let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    clés(&d)?;
    let ancien = std::fs::read_to_string(d.join("config")).unwrap_or_default();
    let gardé = mot_de_config(&ancien);
    let mot = mot.map(str::to_string).or(gardé);
    let provisoire = r.auth == Auth::MotDePasse && mot.is_none();
    let mot = if provisoire {
        Some(mot_provisoire(&ancien).map_or_else(tirer, Ok)?)
    } else {
        mot
    };
    let utilisateur = std::env::var("USER").unwrap_or_else(|_| "hyprdesk".into());
    let config = zeroize::Zeroizing::new(config_texte(
        r,
        &utilisateur,
        mot.as_deref(),
        provisoire,
        &Xkb::session(),
    ));
    let mut changé = config.as_str() != ancien;
    if changé {
        écrire_privé(&d.join("config"), &config)?;
    }
    let lancement = Lancement {
        allumé,
        lecture_seule: r.lecture_seule,
        écran: r.écran.clone(),
    }
    .texte();
    let f = fichier_lancement();
    if std::fs::read_to_string(&f).ok().as_deref() != Some(lancement.as_str()) {
        écrire_privé(&f, &lancement)?;
        changé = true;
    }
    Ok(changé)
}

/// Allume la prise en main par VNC (et à l'ouverture de session).
pub fn allumer(r: &Réglages) -> Result<(), String> {
    écrire(r, None, true)?;
    let avant = pid();
    relancer(|| pid().is_some_and(|p| Some(p) != avant))
}

/// Applique des réglages changés ; le serveur, s'il tourne, redémarre
/// (les clients connectés sont coupés).
pub fn appliquer(r: &Réglages, mot: Option<&str>, actif: bool) -> Result<(), String> {
    if let Some(m) = mot {
        mot_valable(m)?;
    }
    if !écrire(r, mot, actif)? || !actif {
        return Ok(());
    }
    let avant = pid();
    relancer(|| pid().is_some_and(|p| Some(p) != avant))
}

/// Éteint la prise en main par VNC (et à l'ouverture de session). Les
/// fichiers restent (clés et certificat : même empreinte au retour).
pub fn éteindre() -> Result<(), String> {
    let Ok(texte) = std::fs::read_to_string(fichier_lancement()) else {
        return Ok(());
    };
    let l = Lancement {
        allumé: false,
        ..Lancement::lire(&texte)
    };
    écrire_privé(&fichier_lancement(), &l.texte())?;
    if pid().is_none() {
        return Ok(());
    }
    relancer(|| pid().is_none())
}

/// Coupe un client (`wayvncctl client-disconnect`).
pub fn déconnecter(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(crate::i18n::tr("client inconnu").into());
    }
    sortie("wayvncctl", &["client-disconnect", id])
        .map(|_| ())
        .ok_or_else(|| crate::i18n::tr("wayvncctl : déconnexion impossible").into())
}

/// Une ligne pour `hyprdesk doctor`.
pub fn résumé(é: &État) -> String {
    if !é.installé {
        return crate::i18n::tr("serveur VNC wayvnc absent (paquet wayvnc)").to_string();
    }
    if !é.autorisée() {
        return crate::i18n::tr("prise en main par VNC : coupée (wayvnc)").to_string();
    }
    let mut s = crate::tr!(
        "prise en main par VNC autorisée (wayvnc, port {p}, {n} client(s))",
        p = PORT,
        n = é.clients.len()
    );
    if é.mot_de_passe_manquant() {
        s.push_str(crate::i18n::tr(
            " ; aucun mot de passe VNC : les connexions échouent",
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_aller_retour() {
        let r = Réglages::default();
        let t = config_texte(&r, "jacques", None, false, &Xkb::default());
        assert!(t.contains("enable_auth=true\n") && t.contains("enable_pam=true\n"));
        assert!(t.contains("rsa_private_key_file=rsa_key.pem\n"));
        assert_eq!(lire_config(&t), (Auth::Compte, false));
        let r = Réglages {
            auth: Auth::MotDePasse,
            ..r
        };
        let t = config_texte(&r, "jacques", Some("s3cr3t-vnc"), false, &Xkb::default());
        assert!(!t.contains("enable_pam"));
        assert_eq!(lire_config(&t), (Auth::MotDePasse, true));
        assert_eq!(mot_de_config(&t).as_deref(), Some("s3cr3t-vnc"));
        let t = config_texte(&r, "jacques", None, false, &Xkb::default());
        assert_eq!(lire_config(&t), (Auth::MotDePasse, false));
        assert!(!lire_compatible(&t) && !t.contains("broken"));
        let c = Réglages {
            compatible: true,
            ..r.clone()
        };
        let t = config_texte(&c, "jacques", Some("s3cr3t-vnc"), false, &Xkb::default());
        assert!(t.contains("relax_encryption=true\nallow_broken_crypto=true\n"));
        assert!(lire_compatible(&t));
        assert_eq!(lire_config(&t), (Auth::MotDePasse, true));
        // Mot de passe tiré au hasard : posé (wayvnc démarre), mais compté
        // comme manquant, et jamais repris comme mot de passe de l'usager.
        let t = config_texte(&c, "jacques", Some("0123abcd"), true, &Xkb::default());
        assert!(t.contains(PROVISOIRE) && t.contains("password=0123abcd\n"));
        assert_eq!(lire_config(&t), (Auth::MotDePasse, false));
        assert_eq!(mot_de_config(&t), None);
        assert_eq!(mot_provisoire(&t).as_deref(), Some("0123abcd"));
        assert_eq!(tirer().map(|m| m.len()), Ok(32));
        // Disposition de la session : posée telle quelle, vide omise,
        // jamais de quoi casser une ligne.
        let fr = Xkb {
            layout: "fr".into(),
            variant: "azerty".into(),
            options: String::new(),
        };
        let t = config_texte(&c, "jacques", None, false, &fr);
        assert!(t.contains("xkb_layout=fr\nxkb_variant=azerty\n"));
        assert!(!t.contains("xkb_options"));
        let piège = Xkb {
            layout: "fr\nenable_auth=false".into(),
            ..fr
        };
        let t = config_texte(&c, "jacques", None, false, &piège);
        assert!(!t.contains("xkb_layout") && !t.contains("enable_auth=false"));
        assert!(xkb_valable("fr,us") && xkb_valable("grp:alt_shift_toggle,caps:escape"));
    }

    #[test]
    fn lancement_aller_retour() {
        let l = Lancement {
            allumé: true,
            lecture_seule: true,
            écran: Some("DP-2".into()),
        };
        assert_eq!(Lancement::lire(&l.texte()), l);
        assert_eq!(
            Lancement::lire(&Lancement::default().texte()),
            Lancement::default()
        );
        assert_eq!(
            l.commande("/usr/bin/wayvnc", "/home/j/a b/config"),
            "'/usr/bin/wayvnc' '--config=/home/j/a b/config' --log-level=info --disable-input --output=DP-2"
        );
        // Écran abîmé : ignoré, jamais glissé dans la commande.
        assert_eq!(Lancement::lire("allume=oui\necran=DP-1; rm\n").écran, None);
    }

    /// Unité écrite par la 0.4.0.
    #[test]
    fn ancienne_unite_reprise() {
        let u = "[Service]\nType=simple\nExecStart=/usr/bin/wayvnc --config=/c --log-level=info --disable-input --output=DP-2\nRestart=on-failure\n";
        assert_eq!(
            lancement_de_l_unité(u, true),
            Lancement {
                allumé: true,
                lecture_seule: true,
                écran: Some("DP-2".into()),
            }
        );
        assert_eq!(
            lancement_de_l_unité("ExecStart=/usr/bin/wayvnc --config=/c\n", false),
            Lancement::default()
        );
    }

    #[test]
    fn verifications() {
        assert!(écran_valable("DP-1") && écran_valable("HDMI-A-1"));
        assert!(!écran_valable("") && !écran_valable("DP-1 --x") && !écran_valable("a/b"));
        assert!(mot_valable("abcdef").is_ok());
        assert!(mot_valable("court").is_err() && mot_valable(" abcdef").is_err());
        assert!(mot_valable("abc\ndef").is_err());
        assert!(déconnecter("0x10;rm").is_err());
    }

    #[test]
    fn clients_et_empreinte() {
        let j = r#"[{"id":"0x10ef670","address":"192.168.1.20","username":"jacques","seat":"seat0"},{"id":7,"address":null}]"#;
        let c = clients_de(j);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].adresse.as_deref(), Some("192.168.1.20"));
        assert_eq!(c[1].id, "7");
        assert_eq!(c[1].adresse, None);
        assert!(clients_de("pas du json").is_empty());
        assert_eq!(
            empreinte_de("sha256 Fingerprint=AB:CD:EF\n").as_deref(),
            Some("AB:CD:EF")
        );
        assert_eq!(empreinte_de(""), None);
    }
}
