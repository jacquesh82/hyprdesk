//! Bureau à distance (MLG-607) : la prise en main du bureau depuis une
//! autre machine du réseau local, par RustDesk.
//!
//! RustDesk sert de serveur : il écoute (IP directe, 21118/tcp), et prend
//! l'écran, le clavier et le pointeur par le portail RemoteDesktop que
//! hyprdesk sert déjà (MLG-429). Chaque session passe donc par la carte
//! « Contrôle à distance » (rien sans « Autoriser », « Se souvenir » pour
//! l'accès sans surveillance) et se voit dans le module de barre du même
//! nom, avec **Arrêter**.
//!
//! Ce module lit l'état sans root (service, options et présence du mot de
//! passe dans la configuration de l'utilisateur, adresse du réseau local) et
//! passe les gestes à `hyprdesk-helper` (famille `remote` : options du
//! réseau local seul, accord, service, mot de passe lu sur l'entrée). Les
//! options et leurs valeurs : [`hyprdesk_helper::remote`].

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub use hyprdesk_helper::remote::{Approve, LAN, LOOPBACK, PORT, PROGRAM, SERVICE};
use hyprdesk_helper::{Verb, client};

/// État du service `rustdesk.service`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Service {
    #[default]
    Inconnu,
    Actif,
    Arrêté,
}

/// Ce que la page de Réglages montre.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct État {
    /// `rustdesk` installé.
    pub installé: bool,
    pub service: Service,
    /// Allumé au démarrage (`systemctl is-enabled`).
    pub au_démarrage: bool,
    /// `[options]` de la configuration de l'utilisateur.
    pub options: BTreeMap<String, String>,
    /// Un mot de passe permanent est posé (son contenu n'est jamais lu).
    pub mot_de_passe: bool,
    /// Adresse de la machine sur le réseau local.
    pub adresse: Option<String>,
    /// Pare-feu actif (`ufw`, `firewalld`) : le port est peut-être fermé.
    pub pare_feu: Option<&'static str>,
}

impl État {
    /// La prise en main est permise : service actif et IP directe ouverte.
    pub fn autorisée(&self) -> bool {
        self.service == Service::Actif && self.ip_directe()
    }

    pub fn ip_directe(&self) -> bool {
        self.options.get("direct-server").map(String::as_str) == Some("Y")
    }

    /// Aucun serveur d'ID ni de relais public : le réseau local seul.
    pub fn réseau_local_seul(&self) -> bool {
        réseau_local_seul(&self.options)
    }

    /// L'accord demandé (`approve-mode` ; absent : celui de RustDesk par
    /// défaut, mot de passe puis accord).
    pub fn accord(&self) -> Approve {
        self.options
            .get("approve-mode")
            .and_then(|m| Approve::from_word(m))
            .unwrap_or_default()
    }

    /// L'accord choisi demande un mot de passe qui n'est pas posé : aucune
    /// connexion ne peut aboutir.
    pub fn mot_de_passe_manquant(&self) -> bool {
        self.accord().needs_password() && !self.mot_de_passe
    }

    /// `adresse:port` à taper dans RustDesk sur l'autre machine.
    pub fn à_taper(&self) -> Option<String> {
        let port = self
            .options
            .get("direct-access-port")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(PORT);
        self.adresse.as_ref().map(|a| {
            if port == PORT {
                a.clone()
            } else {
                format!("{a}:{port}")
            }
        })
    }
}

/// Les serveurs d'ID et de relais pointent sur la machine.
pub fn réseau_local_seul(options: &BTreeMap<String, String>) -> bool {
    ["custom-rendezvous-server", "relay-server"]
        .iter()
        .all(|k| options.get(*k).map(String::as_str) == Some(LOOPBACK))
}

/// Dossier de configuration de RustDesk pour l'utilisateur.
fn dossier() -> PathBuf {
    crate::apptheme::config_dir("rustdesk")
}

/// `[options]` de `RustDesk2.toml` (valeurs en texte).
pub fn options_de(texte: &str) -> BTreeMap<String, String> {
    let Ok(v) = texte.parse::<toml::Table>() else {
        return BTreeMap::new();
    };
    v.get("options")
        .and_then(toml::Value::as_table)
        .map(|t| {
            t.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// `RustDesk.toml` porte un mot de passe permanent (champ `password` non
/// vide ; le contenu, chiffré par RustDesk, n'est pas gardé).
pub fn mot_de_passe_posé(texte: &str) -> bool {
    texte
        .parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("password")?.as_str().map(|p| !p.is_empty()))
        .unwrap_or(false)
}

/// L'adresse source de la route par défaut (`ip -j route get`), celle que
/// l'autre machine du réseau local joint.
pub fn adresse_de_route(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.as_array()?
        .iter()
        .find_map(|r| r["prefsrc"].as_str())
        .filter(|a| !a.is_empty())
        .map(str::to_string)
}

/// L'adresse de la machine sur le réseau local (bloquant, court) : celle
/// que l'autre machine tape, pour RustDesk comme pour VNC.
pub fn adresse_locale() -> Option<String> {
    sortie("ip", &["-j", "route", "get", "1.1.1.1"]).and_then(|j| adresse_de_route(&j))
}

fn sortie(prog: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn installé() -> bool {
    ["/usr/bin", "/usr/local/bin", "/bin"]
        .iter()
        .any(|d| std::path::Path::new(d).join(PROGRAM).is_file())
}

fn unité_active(unité: &str) -> bool {
    sortie("systemctl", &["is-active", unité]).as_deref() == Some("active")
}

/// Lit l'état (bloquant, court : à lancer hors du fil de l'interface).
pub fn lire() -> État {
    let installé = installé();
    let service = match sortie("systemctl", &["is-active", SERVICE]).as_deref() {
        Some("active") => Service::Actif,
        Some(_) => Service::Arrêté,
        None => Service::Inconnu,
    };
    let au_démarrage = sortie("systemctl", &["is-enabled", SERVICE]).as_deref() == Some("enabled");
    let d = dossier();
    let options = std::fs::read_to_string(d.join("RustDesk2.toml"))
        .map(|t| options_de(&t))
        .unwrap_or_default();
    let mot_de_passe = std::fs::read_to_string(d.join("RustDesk.toml"))
        .map(|t| mot_de_passe_posé(&t))
        .unwrap_or(false);
    let adresse = adresse_locale().or_else(|| options.get("local-ip-addr").cloned());
    let pare_feu = [("ufw", "ufw.service"), ("firewalld", "firewalld.service")]
        .into_iter()
        .find(|(_, u)| unité_active(u))
        .map(|(n, _)| n);
    État {
        installé,
        service,
        au_démarrage,
        options,
        mot_de_passe,
        adresse,
        pare_feu,
    }
}

fn helper(v: &Verb, input: Option<&[u8]>) -> Result<(), String> {
    client::run_input(v, input).map_err(|e| e.to_string())
}

/// Allume la prise en main : réseau local seul, accord demandé, service
/// allumé (et au démarrage).
pub fn allumer(approve: Approve) -> Result<(), String> {
    helper(&Verb::RemoteOn { approve }, None)
}

/// Change l'accord demandé.
pub fn régler_accord(approve: Approve) -> Result<(), String> {
    helper(&Verb::RemoteApprove { approve }, None)
}

/// Éteint le service (et au démarrage).
pub fn éteindre() -> Result<(), String> {
    helper(&Verb::RemoteOff, None)
}

/// Pose le mot de passe permanent (vide : l'efface). Vérifié avant pkexec,
/// passé sur l'entrée du helper, effacé de la mémoire ensuite.
pub fn poser_mot_de_passe(mot: zeroize::Zeroizing<String>) -> Result<(), String> {
    hyprdesk_helper::remote::check_password(&mot)?;
    let mut ligne = zeroize::Zeroizing::new(Vec::with_capacity(mot.len() + 1));
    ligne.extend_from_slice(mot.as_bytes());
    ligne.push(b'\n');
    helper(&Verb::RemotePassword, Some(&ligne))
}

/// Une ligne pour `hyprdesk doctor` et la barre.
pub fn résumé(é: &État) -> String {
    if !é.installé {
        return crate::i18n::tr(
            "serveur RustDesk absent (paquet rustdesk) : Réglages → Bureau à distance",
        )
        .to_string();
    }
    if !é.autorisée() {
        return crate::i18n::tr("prise en main depuis le réseau : coupée (RustDesk)").to_string();
    }
    let mut s = crate::tr!(
        "prise en main autorisée par RustDesk sur {a}",
        a = é
            .à_taper()
            .unwrap_or_else(|| crate::i18n::tr("le réseau local").to_string())
    );
    if !é.réseau_local_seul() {
        s.push_str(crate::i18n::tr(
            " ; serveur d'ID public actif : joignable hors du réseau local",
        ));
    }
    if é.mot_de_passe_manquant() {
        s.push_str(crate::i18n::tr(
            " ; aucun mot de passe permanent : les connexions échouent",
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUSTDESK2: &str = "rendezvous_server = 'rs-ny.rustdesk.com:21116'\n\
        nat_type = 1\nserial = 0\nunlock_pin = ''\n\n[options]\n\
        av1-test = 'Y'\nlocal-ip-addr = '192.168.1.170'\ndirect-server = 'Y'\n\
        custom-rendezvous-server = '127.0.0.1'\nrelay-server = '127.0.0.1'\n";

    fn état(options: &str, mot_de_passe: bool) -> État {
        État {
            installé: true,
            service: Service::Actif,
            au_démarrage: true,
            options: options_de(options),
            mot_de_passe,
            adresse: Some("192.168.1.170".into()),
            pare_feu: None,
        }
    }

    #[test]
    fn options_lues() {
        let o = options_de(RUSTDESK2);
        assert_eq!(o.get("direct-server").map(String::as_str), Some("Y"));
        assert_eq!(o.len(), 5);
        assert!(réseau_local_seul(&o));
        assert!(options_de("pas du toml [").is_empty());
        assert!(options_de("a = 1").is_empty());
    }

    #[test]
    fn mot_de_passe_present() {
        assert!(mot_de_passe_posé(
            "enc_id = ''\npassword = '00abc'\nsalt = 'x'"
        ));
        assert!(!mot_de_passe_posé("password = ''\nsalt = 'x'"));
        assert!(!mot_de_passe_posé(""));
    }

    #[test]
    fn adresse() {
        let j = r#"[{"dst":"1.1.1.1","gateway":"192.168.1.1","dev":"enp6s0","prefsrc":"192.168.1.170","flags":[],"uid":1000,"cache":[]}]"#;
        assert_eq!(adresse_de_route(j).as_deref(), Some("192.168.1.170"));
        assert_eq!(adresse_de_route("[]"), None);
        assert_eq!(adresse_de_route("Error"), None);
    }

    #[test]
    fn accord_et_etat() {
        let é = état(RUSTDESK2, false);
        assert!(é.autorisée() && é.réseau_local_seul());
        // approve-mode absent : celui de RustDesk, qui veut un mot de passe.
        assert_eq!(é.accord(), Approve::PasswordClick);
        assert!(é.mot_de_passe_manquant());
        assert!(résumé(&é).contains("192.168.1.170"));
        let é = état(&format!("{RUSTDESK2}approve-mode = 'click'\n"), false);
        assert_eq!(é.accord(), Approve::Click);
        assert!(!é.mot_de_passe_manquant());
        let mut é = état(
            "[options]\ndirect-server = 'Y'\ndirect-access-port = '21200'\n",
            true,
        );
        assert!(!é.réseau_local_seul());
        assert_eq!(é.à_taper().as_deref(), Some("192.168.1.170:21200"));
        é.service = Service::Arrêté;
        assert!(!é.autorisée());
        é.installé = false;
        assert!(résumé(&é).contains("absent"));
    }
}
